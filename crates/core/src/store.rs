//! Append-only reading log.
//!
//! One line per change: `unix_seconds,state,level,mouse`. A line is written when the state,
//! level or mouse changes, and at least every 30 minutes otherwise, so a state is known to hold
//! from its line until the next one. A torn last line (power loss) is ignored on load.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

pub const HEARTBEAT_SECS: i64 = 30 * 60;
const HEADER: &str = "# SteelMouse readings v1: unix_seconds,state,level,mouse";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Mouse answered, not charging.
    Discharging,
    /// Mouse answered, charging.
    Charging,
    /// Receiver present, mouse silent.
    Asleep,
    /// No supported mouse connected.
    NoMouse,
    /// SteelMouse stopped; nothing is known until the next line.
    Quit,
}

impl State {
    fn code(self) -> char {
        match self {
            State::Discharging => 'd',
            State::Charging => 'c',
            State::Asleep => 's',
            State::NoMouse => 'n',
            State::Quit => 'q',
        }
    }
    fn from_code(c: &str) -> Option<Self> {
        Some(match c {
            "d" => State::Discharging,
            "c" => State::Charging,
            "s" => State::Asleep,
            "n" => State::NoMouse,
            "q" => State::Quit,
            _ => return None,
        })
    }
    /// The mouse is connected (answering or asleep).
    pub fn present(self) -> bool {
        matches!(self, State::Discharging | State::Charging | State::Asleep)
    }
    /// The mouse is awake and answering.
    pub fn awake(self) -> bool {
        matches!(self, State::Discharging | State::Charging)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub t: i64,
    pub state: State,
    /// Only for `Discharging` and `Charging`.
    pub level: Option<u8>,
    /// Display name; empty for `NoMouse` and `Quit`.
    pub mouse: String,
}

impl Record {
    pub fn new(t: i64, state: State, level: Option<u8>, mouse: &str) -> Self {
        let level = if state.awake() { level.map(|l| l.min(100)) } else { None };
        let mouse = if state.present() { mouse.replace([',', '\n', '\r'], " ") } else { String::new() };
        Record { t, state, level, mouse }
    }

    fn line(&self) -> String {
        let level = self.level.map(|l| l.to_string()).unwrap_or_default();
        format!("{},{},{},{}\n", self.t, self.state.code(), level, self.mouse)
    }

    fn parse(line: &str) -> Option<Self> {
        let mut parts = line.splitn(4, ',');
        let t = parts.next()?.parse().ok()?;
        let state = State::from_code(parts.next()?)?;
        let level = match parts.next()? {
            "" => None,
            s => Some(s.parse::<u8>().ok()?),
        };
        let mouse = parts.next()?;
        if state.awake() && level.is_none() {
            return None;
        }
        Some(Record::new(t, state, level, mouse))
    }
}

pub struct Store {
    path: PathBuf,
    records: Vec<Record>,
}

impl Store {
    /// Open or create the log. Malformed or out-of-order lines are skipped.
    pub fn open(path: impl Into<PathBuf>) -> io::Result<Self> {
        let path = path.into();
        let mut records: Vec<Record> = Vec::new();
        match File::open(&path) {
            Ok(f) => {
                for line in BufReader::new(f).lines() {
                    let line = match line {
                        Ok(l) => l,
                        Err(_) => break,
                    };
                    if line.starts_with('#') {
                        continue;
                    }
                    if let Some(r) = Record::parse(line.trim_end())
                        && records.last().is_none_or(|l| r.t >= l.t)
                    {
                        records.push(r);
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        let store = Store { path, records };
        if !store.path.exists() {
            store.write_header()?;
        } else {
            store.repair_tail()?;
        }
        Ok(store)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn records(&self) -> &[Record] {
        &self.records
    }

    /// Whether `r` adds information: a change, or the heartbeat is due.
    pub fn should_write(&self, r: &Record) -> bool {
        match self.records.last() {
            None => true,
            Some(last) => {
                r.t >= last.t && (last.state != r.state || last.level != r.level || last.mouse != r.mouse || r.t - last.t >= HEARTBEAT_SECS)
            }
        }
    }

    /// Append when `should_write`; returns whether a line was written.
    pub fn record(&mut self, r: Record) -> io::Result<bool> {
        if !self.should_write(&r) {
            return Ok(false);
        }
        let mut f = OpenOptions::new().create(true).append(true).open(&self.path)?;
        f.write_all(r.line().as_bytes())?;
        f.flush()?;
        self.records.push(r);
        Ok(true)
    }

    /// Delete all history.
    pub fn reset(&mut self) -> io::Result<()> {
        self.records.clear();
        self.write_header()
    }

    /// Write every reading as CSV with ISO 8601 UTC times.
    pub fn export_csv(&self, out: &Path) -> io::Result<usize> {
        let mut s = String::from("time_utc,state,battery_percent,mouse\n");
        for r in &self.records {
            let time = chrono::DateTime::from_timestamp(r.t, 0).map(|d| d.to_rfc3339()).unwrap_or_default();
            let state = match r.state {
                State::Discharging => "discharging",
                State::Charging => "charging",
                State::Asleep => "asleep",
                State::NoMouse => "no_mouse",
                State::Quit => "app_closed",
            };
            let level = r.level.map(|l| l.to_string()).unwrap_or_default();
            s.push_str(&format!("{time},{state},{level},{}\n", r.mouse));
        }
        let tmp = out.with_extension("csv.part");
        fs::write(&tmp, s)?;
        fs::rename(&tmp, out)?;
        Ok(self.records.len())
    }

    fn write_header(&self) -> io::Result<()> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(&self.path, format!("{HEADER}\n"))
    }

    /// Make sure the file ends with a newline so a torn line never merges with the next append.
    fn repair_tail(&self) -> io::Result<()> {
        let bytes = fs::read(&self.path)?;
        if bytes.last().is_some_and(|&b| b != b'\n') {
            OpenOptions::new().append(true).open(&self.path)?.write_all(b"\n")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("steelmouse-store-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir.join("readings.csv")
    }

    #[test]
    fn writes_changes_and_heartbeats_only() {
        let p = tmp("dedupe");
        let mut s = Store::open(&p).unwrap();
        assert!(s.record(Record::new(0, State::Discharging, Some(80), "Aerox 5")).unwrap());
        assert!(!s.record(Record::new(300, State::Discharging, Some(80), "Aerox 5")).unwrap());
        assert!(s.record(Record::new(600, State::Discharging, Some(79), "Aerox 5")).unwrap());
        assert!(s.record(Record::new(900, State::Asleep, None, "Aerox 5")).unwrap());
        assert!(!s.record(Record::new(1200, State::Asleep, None, "Aerox 5")).unwrap());
        assert!(s.record(Record::new(900 + HEARTBEAT_SECS, State::Asleep, None, "Aerox 5")).unwrap());
        assert!(!s.record(Record::new(100, State::Charging, Some(50), "Aerox 5")).unwrap(), "time went backwards");
        assert_eq!(s.records().len(), 4);
        let again = Store::open(&p).unwrap();
        assert_eq!(again.records(), s.records());
        let _ = fs::remove_dir_all(p.parent().unwrap());
    }

    #[test]
    fn survives_a_torn_last_line() {
        let p = tmp("torn");
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, "# header\n10,d,80,Aerox 5\n20,c,8").unwrap();
        let mut s = Store::open(&p).unwrap();
        assert_eq!(s.records().len(), 1, "the torn line lacks its mouse field");
        s.record(Record::new(30, State::Charging, Some(81), "Aerox 5")).unwrap();
        let s = Store::open(&p).unwrap();
        assert_eq!(s.records().iter().map(|r| r.t).collect::<Vec<_>>(), vec![10, 30]);
        let _ = fs::remove_dir_all(p.parent().unwrap());
    }

    #[test]
    fn rejects_garbage_and_sanitizes_names() {
        assert_eq!(Record::parse("x,d,80,A"), None);
        assert_eq!(Record::parse("10,z,80,A"), None);
        assert_eq!(Record::parse("10,d,,A"), None);
        assert_eq!(Record::parse("10,d,300,A"), None);
        let r = Record::new(1, State::NoMouse, Some(5), "ignored");
        assert_eq!((r.level, r.mouse.as_str()), (None, ""));
        assert_eq!(Record::new(1, State::Charging, Some(5), "A,B").mouse, "A B");
    }

    #[test]
    fn reset_and_export() {
        let p = tmp("export");
        let mut s = Store::open(&p).unwrap();
        s.record(Record::new(1_800_000_000, State::Charging, Some(50), "Aerox 5")).unwrap();
        s.record(Record::new(1_800_000_600, State::Quit, None, "")).unwrap();
        let out = p.with_file_name("out.csv");
        assert_eq!(s.export_csv(&out).unwrap(), 2);
        let text = fs::read_to_string(&out).unwrap();
        assert_eq!(
            text,
            "time_utc,state,battery_percent,mouse\n2027-01-15T08:00:00+00:00,charging,50,Aerox 5\n2027-01-15T08:10:00+00:00,app_closed,,\n"
        );
        s.reset().unwrap();
        assert!(Store::open(&p).unwrap().records().is_empty());
        let _ = fs::remove_dir_all(p.parent().unwrap());
    }
}

//! The running app without its window: reading log, settings, alerts and the polling thread.
//! It implements [`Backend`] for the flyout and tells the shell when the tray must change.

use crate::backend::{Backend, Exported, View};
use crate::{icon, platform};
use ab_glyph::FontVec;
use chrono::Local;
use lastclick_core::alerts::{Action, AlertState, Input, Notice};
use lastclick_core::reader::{Poll, Reader};
use lastclick_core::settings::{Settings, TrayStyle};
use lastclick_core::snapshot::{self, Live, Status};
use lastclick_core::store::{Record, State, Store};
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Messages for the UI thread.
#[cfg_attr(not(windows), allow(dead_code, reason = "the tray exists on Windows only"))]
pub enum Ui {
    /// State changed: redraw the tray and, if open, the flyout.
    Changed(Box<Tray>, Box<View>),
    /// Open the flyout on a tab ("now", "settings").
    Open(&'static str),
    Close,
    /// Left click on the tray icon; its rectangle in physical pixels.
    TrayClick {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    },
    /// A tray menu item by id.
    Menu(String),
}

/// A rendered tray icon.
#[cfg_attr(not(windows), allow(dead_code, reason = "the tray exists on Windows only"))]
pub struct Tray {
    pub rgba: Vec<u8>,
    pub size: u32,
    pub tooltip: String,
}

struct Core {
    store: Store,
    settings: Settings,
    alerts: AlertState,
    live: Live,
    dir: PathBuf,
    font: Option<FontVec>,
}

enum Cmd {
    Refresh(mpsc::Sender<()>),
    Diagnose(mpsc::Sender<serde_json::Value>),
    Wake,
}

pub struct Service {
    core: Mutex<Core>,
    poll: Mutex<mpsc::Sender<Cmd>>,
    ui: async_channel::Sender<Ui>,
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn tray_spec(settings: &Settings, v: &View) -> icon::Spec {
    let s = &v.snap;
    let look = match (s.status, s.level) {
        (Status::None, _) | (_, None) => icon::Look::NoMouse,
        (status, Some(level)) => icon::Look::Level { level, charging: s.charging, asleep: status != Status::Reading },
    };
    icon::Spec {
        style: settings.tray_style,
        look,
        low: settings.low,
        critical: settings.critical,
        color: settings.color_by_level,
        light_taskbar: v.light,
    }
}

impl Core {
    fn view(&self, now: i64) -> View {
        let snap =
            snapshot::build(self.store.records(), &self.live, &self.settings, platform::autostart(), self.alerts.paused_until, now, &Local);
        View { snap, light: platform::light_taskbar() }
    }

    fn save_settings(&self) {
        if let Err(e) = self.settings.save(&self.dir.join("settings.json")) {
            eprintln!("could not save settings: {e}");
        }
    }

    fn save_alerts(&self) {
        if let Ok(json) = serde_json::to_vec(&self.alerts) {
            let _ = std::fs::write(self.dir.join("alerts.json"), json);
        }
    }

    fn tray(&self, v: &View) -> Tray {
        let size = platform::small_icon_size();
        let pm = icon::render(&tray_spec(&self.settings, v), size, self.font.as_ref());
        Tray { rgba: icon::rgba(&pm), size, tooltip: snapshot::tooltip(&v.snap, &Local) }
    }
}

/// Where settings and the reading log live: `%LOCALAPPDATA%\Lastclick`.
pub fn data_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share")))
        .unwrap_or_else(std::env::temp_dir)
        .join("Lastclick")
}

pub struct Started {
    pub service: &'static Service,
    pub first_run: bool,
    pub start_in_tray: bool,
}

impl Service {
    /// Open the data folder, then start polling on its own thread.
    pub fn start(dir: PathBuf, ui: async_channel::Sender<Ui>) -> std::io::Result<Started> {
        std::fs::create_dir_all(&dir)?;
        let loaded = Settings::load(&dir.join("settings.json"));
        let first_run = loaded.is_none();
        let settings = loaded.unwrap_or_default();
        let alerts = std::fs::read(dir.join("alerts.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let store = Store::open(dir.join("readings.csv"))?;
        let start_in_tray = settings.start_in_tray;
        let core = Core { store, settings, alerts, live: Live::default(), dir, font: icon::load_font() };
        if first_run {
            core.save_settings();
            if let Err(e) = platform::set_autostart(true) {
                eprintln!("could not turn on Start with Windows: {e}");
            }
        } else {
            platform::repair_autostart();
        }
        let (tx, rx) = mpsc::channel();
        // The service lives as long as the process.
        let service: &'static Service = Box::leak(Box::new(Service { core: Mutex::new(core), poll: Mutex::new(tx), ui }));
        service.publish();
        std::thread::Builder::new().name("poll".into()).spawn(move || service.poll_loop(rx))?;
        Ok(Started { service, first_run, start_in_tray })
    }

    fn view_now(&self) -> View {
        lock(&self.core).view(now())
    }

    /// Send the current state to the UI thread and return it.
    fn publish(&self) -> View {
        let (tray, view) = {
            let core = lock(&self.core);
            let view = core.view(now());
            (core.tray(&view), view)
        };
        let _ = self.ui.try_send(Ui::Changed(Box::new(tray), Box::new(view.clone())));
        view
    }

    pub fn wake(&self) {
        let _ = lock(&self.poll).send(Cmd::Wake);
    }

    pub fn toggle_pause(&self) {
        {
            let mut core = lock(&self.core);
            core.alerts.toggle_pause(now());
            core.save_alerts();
        }
        self.publish();
    }

    pub fn record_quit(&self) {
        let _ = lock(&self.core).store.record(Record::new(now(), State::Quit, None, ""));
    }

    fn show_notice(&'static self, n: &Notice, sound: bool) {
        let result = platform::notify(n, sound, move |action| match action {
            Action::Snooze => {
                let mut core = lock(&self.core);
                core.alerts.snooze(now());
                core.save_alerts();
            }
            Action::Open => {
                let _ = self.ui.try_send(Ui::Open("now"));
            }
            Action::Dismiss => {}
        });
        if let Err(e) = result {
            eprintln!("notification failed: {e}");
        }
    }

    fn on_poll(&'static self, poll: Poll) {
        let t = now();
        let (notices, sound) = {
            let mut guard = lock(&self.core);
            let core = &mut *guard;
            let record = match &poll {
                Poll::Reading { mouse, level, charging } => {
                    core.live = Live {
                        status: Status::Reading,
                        mouse: Some(mouse.name.clone()),
                        connection: Some(mouse.connection),
                        level: Some(*level),
                        charging: *charging,
                        read_at: Some(t),
                        checked_at: Some(t),
                    };
                    Record::new(t, if *charging { State::Charging } else { State::Discharging }, Some(*level), &mouse.name)
                }
                Poll::Asleep { mouse } => {
                    core.live.status = Status::Asleep;
                    core.live.mouse = Some(mouse.name.clone());
                    core.live.connection = Some(mouse.connection);
                    core.live.level = None;
                    core.live.charging = false;
                    core.live.checked_at = Some(t);
                    Record::new(t, State::Asleep, None, &mouse.name)
                }
                Poll::NoMouse { .. } => {
                    core.live = Live { status: Status::None, checked_at: Some(t), ..Live::default() };
                    Record::new(t, State::NoMouse, None, "")
                }
            };
            if let Err(e) = core.store.record(record) {
                eprintln!("could not write the reading log: {e}");
            }
            let view = core.view(t);
            let before = core.alerts.clone();
            let input = Input {
                now: t,
                mouse: view.snap.mouse.as_deref().unwrap_or("Mouse"),
                level: view.snap.level.unwrap_or(0),
                charging: view.snap.charging,
                live: core.live.status == Status::Reading,
                forecast: view.snap.forecast.as_deref(),
                fullscreen: platform::fullscreen(),
            };
            let notices = core.alerts.evaluate(&core.settings, &input, &Local);
            if core.alerts != before {
                core.save_alerts();
            }
            (notices, core.settings.sound)
        };
        self.publish();
        for n in &notices {
            self.show_notice(n, sound);
        }
    }

    fn poll_loop(&'static self, rx: mpsc::Receiver<Cmd>) {
        let mut reader = Reader::new();
        let mut waiting: Vec<mpsc::Sender<()>> = Vec::new();
        loop {
            let poll = reader.poll();
            self.on_poll(poll);
            for w in waiting.drain(..) {
                let _ = w.send(());
            }
            let minutes = lock(&self.core).settings.poll_minutes as u64;
            let deadline = Instant::now() + Duration::from_secs(minutes * 60);
            loop {
                match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                    Ok(Cmd::Refresh(ack)) => {
                        waiting.push(ack);
                        break;
                    }
                    Ok(Cmd::Diagnose(reply)) => {
                        let _ = reply.send(reader.diagnose());
                    }
                    Ok(Cmd::Wake) | Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        }
    }
}

/// `lastclick-history-2026-12-31.csv`, then `-2`, `-3` … if that name is taken.
fn free_name(dir: &std::path::Path, stem: &str) -> PathBuf {
    let mut path = dir.join(format!("{stem}.csv"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{stem}-{n}.csv"));
        n += 1;
    }
    path
}

impl Backend for &'static Service {
    fn view(&self) -> View {
        self.view_now()
    }

    fn refresh(&self) -> View {
        let (tx, rx) = mpsc::channel();
        if lock(&self.poll).send(Cmd::Refresh(tx)).is_ok() {
            let _ = rx.recv_timeout(Duration::from_secs(10));
        }
        self.view_now()
    }

    fn save_settings(&self, settings: Settings) -> View {
        let interval_changed = {
            let mut core = lock(&self.core);
            let new = settings.sanitized();
            let changed = new.poll_minutes != core.settings.poll_minutes;
            core.settings = new;
            core.save_settings();
            changed
        };
        if interval_changed {
            self.wake();
        }
        self.publish()
    }

    fn set_autostart(&self, on: bool) -> Result<View, String> {
        platform::set_autostart(on).map_err(|e| e.to_string())?;
        Ok(self.publish())
    }

    fn open_startup_settings(&self) {
        platform::open_startup_settings();
    }

    fn test_notification(&self) {
        let (notice, sound) = {
            let core = lock(&self.core);
            let view = core.view(now());
            let n = core.alerts.test_notice(&core.settings, view.snap.mouse.as_deref(), view.snap.forecast.as_deref(), now(), &Local);
            (n, core.settings.sound)
        };
        self.show_notice(&notice, sound);
    }

    fn export_history(&self) -> Result<Exported, String> {
        let dir = platform::downloads_dir();
        let path = free_name(&dir, &format!("lastclick-history-{}", Local::now().format("%Y-%m-%d")));
        let rows = lock(&self.core).store.export_csv(&path).map_err(|e| e.to_string())?;
        platform::reveal(&path);
        Ok(Exported { path: path.display().to_string(), rows })
    }

    fn reset_history(&self) -> Result<View, String> {
        {
            let mut core = lock(&self.core);
            core.store.reset().map_err(|e| e.to_string())?;
            core.alerts = AlertState { paused_until: core.alerts.paused_until, ..AlertState::default() };
            core.save_alerts();
        }
        Ok(self.publish())
    }

    fn resume_notifications(&self) -> View {
        {
            let mut core = lock(&self.core);
            core.alerts.paused_until = None;
            core.save_alerts();
        }
        self.publish()
    }

    fn analyze(&self) -> Result<String, String> {
        let (tx, rx) = mpsc::channel();
        lock(&self.poll).send(Cmd::Diagnose(tx)).map_err(|e| e.to_string())?;
        let mut report = rx.recv_timeout(Duration::from_secs(60)).map_err(|_| "The scan did not finish in time.".to_string())?;
        report["app_version"] = env!("CARGO_PKG_VERSION").into();
        report["created_utc"] = chrono::Utc::now().to_rfc3339().into();
        let dir = lock(&self.core).dir.join("diagnostics");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join(format!("diagnostic-{}.json", Local::now().format("%Y%m%d-%H%M%S")));
        std::fs::write(&path, serde_json::to_vec_pretty(&report).unwrap_or_default()).map_err(|e| e.to_string())?;
        platform::reveal(&path);
        Ok(path.display().to_string())
    }

    fn tray_preview(&self, style: TrayStyle) -> Vec<Vec<u8>> {
        let core = lock(&self.core);
        let view = core.view(now());
        let spec = icon::Spec { style, ..tray_spec(&core.settings, &view) };
        [16, 20, 24, 32].iter().map(|&size| icon::render(&spec, size, core.font.as_ref()).encode_png().unwrap_or_default()).collect()
    }

    fn close_flyout(&self) {
        let _ = self.ui.try_send(Ui::Close);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_names_do_not_overwrite() {
        let dir = std::env::temp_dir().join(format!("lastclick-free-name-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = free_name(&dir, "h");
        assert_eq!(first.file_name().unwrap(), "h.csv");
        std::fs::write(&first, "").unwrap();
        assert_eq!(free_name(&dir, "h").file_name().unwrap(), "h-2.csv");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

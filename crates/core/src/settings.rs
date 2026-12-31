use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum TrayStyle {
    #[default]
    Mouse,
    Number,
    Ring,
}

/// User settings. Unknown or missing fields fall back to defaults; values are clamped to the
/// choices the UI offers. Start with Windows lives in the registry, not here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub low: u8,
    pub critical: u8,
    pub evening_reminder: bool,
    pub reminder_hour: u8,
    pub notify_full: bool,
    pub hold_fullscreen: bool,
    pub sound: bool,
    pub tray_style: TrayStyle,
    pub color_by_level: bool,
    pub poll_minutes: u32,
    pub lookback_days: u32,
    pub follow_rhythm: bool,
    pub start_in_tray: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            low: 20,
            critical: 10,
            evening_reminder: true,
            reminder_hour: 21,
            notify_full: true,
            hold_fullscreen: true,
            sound: false,
            tray_style: TrayStyle::Mouse,
            color_by_level: true,
            poll_minutes: 5,
            lookback_days: 14,
            follow_rhythm: true,
            start_in_tray: true,
        }
    }
}

pub const POLL_CHOICES: [u32; 5] = [1, 5, 10, 30, 60];
pub const LOOKBACK_CHOICES: [u32; 3] = [7, 14, 30];

fn nearest(choices: &[u32], v: u32) -> u32 {
    *choices.iter().min_by_key(|&&c| c.abs_diff(v)).unwrap()
}

impl Settings {
    pub fn sanitized(mut self) -> Self {
        let step5 = |v: u8, lo: u8, hi: u8| ((v.clamp(lo, hi) as u16 + 2) / 5 * 5) as u8;
        self.low = step5(self.low, 10, 50);
        self.critical = step5(self.critical, 5, 25);
        if self.critical >= self.low {
            self.critical = self.low - 5;
        }
        self.reminder_hour = self.reminder_hour.clamp(19, 22);
        self.poll_minutes = nearest(&POLL_CHOICES, self.poll_minutes);
        self.lookback_days = nearest(&LOOKBACK_CHOICES, self.lookback_days);
        self
    }

    /// How long a logged state is trusted without a newer line.
    pub fn cover_secs(&self) -> i64 {
        (self.poll_minutes as i64 * 90).max(45 * 60)
    }

    pub fn load(path: &Path) -> Option<Self> {
        let text = fs::read_to_string(path).ok()?;
        Some(serde_json::from_str::<Settings>(&text).unwrap_or_default().sanitized())
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.part");
        fs::write(&tmp, serde_json::to_vec_pretty(self).map_err(io::Error::other)?)?;
        fs::rename(tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_json_keeps_defaults_and_clamps() {
        let s: Settings = serde_json::from_str(r#"{"low":33,"critical":40,"pollMinutes":7,"trayStyle":"ring","x":1}"#).unwrap();
        let s = s.sanitized();
        assert_eq!((s.low, s.critical, s.poll_minutes), (35, 25, 5));
        assert_eq!(s.tray_style, TrayStyle::Ring);
        assert_eq!(s.lookback_days, 14);
        let s = Settings { low: 10, critical: 25, ..Settings::default() }.sanitized();
        assert_eq!((s.low, s.critical), (10, 5));
    }

    #[test]
    fn round_trip_and_corrupt_file() {
        let dir = std::env::temp_dir().join(format!("steelmouse-settings-{}", std::process::id()));
        let p = dir.join("settings.json");
        assert_eq!(Settings::load(&p), None);
        let s = Settings { sound: true, poll_minutes: 60, ..Settings::default() };
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p), Some(s));
        fs::write(&p, "{not json").unwrap();
        assert_eq!(Settings::load(&p), Some(Settings::default()));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn cover_tracks_poll_interval() {
        assert_eq!(Settings::default().cover_secs(), 45 * 60);
        assert_eq!(Settings { poll_minutes: 60, ..Settings::default() }.cover_secs(), 90 * 60);
    }
}

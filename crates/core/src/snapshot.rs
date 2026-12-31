//! Everything the flyout and tray need, computed in one pass. Times are unix seconds.

use crate::analysis::{self, ChargeSession, Clock, ForecastPoint, Health, HourBin, Rates, crossing};
use crate::protocol::Connection;
use crate::settings::Settings;
use crate::store::Record;
use crate::text::{at_hours, dur, when};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Before the first poll finishes.
    Starting,
    Reading,
    Asleep,
    None,
}

/// The latest poll, kept by the app.
#[derive(Debug, Clone, PartialEq)]
pub struct Live {
    pub status: Status,
    pub mouse: Option<String>,
    pub connection: Option<Connection>,
    pub level: Option<u8>,
    pub charging: bool,
    /// Last time the mouse answered.
    pub read_at: Option<i64>,
    /// Last poll, answered or not.
    pub checked_at: Option<i64>,
}

impl Default for Live {
    fn default() -> Self {
        Live { status: Status::Starting, mouse: None, connection: None, level: None, charging: false, read_at: None, checked_at: None }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Autostart {
    pub enabled: bool,
    /// Turned off in Windows Settings > Apps > Startup.
    pub blocked: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Learning {
    pub hours: f64,
    pub needed: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Lifetime {
    pub since: Option<i64>,
    pub use_hours: f64,
    pub charges: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub now: i64,
    pub status: Status,
    pub mouse: Option<String>,
    pub connection: Option<Connection>,
    /// Live level, or the last reading while asleep.
    pub level: Option<u8>,
    pub charging: bool,
    pub read_at: Option<i64>,
    pub checked_at: Option<i64>,
    pub hours: Vec<HourBin>,
    pub forecast: Option<Vec<ForecastPoint>>,
    pub rates: Option<Rates>,
    pub learning: Option<Learning>,
    pub charges: Vec<ChargeSession>,
    pub health: Health,
    pub lifetime: Lifetime,
    pub used_today_hours: f64,
    pub last_charge: Option<i64>,
    pub settings: Settings,
    pub autostart: Autostart,
    pub paused_until: Option<i64>,
    pub records: usize,
}

/// The mouse the history is about: the live one, else the most recent in the log.
pub fn current_mouse(live: &Live, records: &[Record]) -> Option<String> {
    live.mouse.clone().or_else(|| records.iter().rev().find(|r| !r.mouse.is_empty()).map(|r| r.mouse.clone()))
}

pub fn build(
    records: &[Record],
    live: &Live,
    settings: &Settings,
    autostart: Autostart,
    paused_until: Option<i64>,
    now: i64,
    clock: &dyn Clock,
) -> Snapshot {
    let mouse = current_mouse(live, records);
    let a = analysis::analyze(records, mouse.as_deref().unwrap_or(""), now, settings.lookback_days, settings.cover_secs(), clock);
    let level = match live.status {
        Status::Reading => live.level,
        Status::Asleep | Status::Starting => a.last_level,
        Status::None => None,
    };
    let charging = live.status == Status::Reading && live.charging;
    let forecast = level.and_then(|l| analysis::forecast(&a, l, charging, settings.follow_rhythm, clock));
    let learning = a.rates.is_none().then_some(Learning { hours: a.learned_hours, needed: analysis::LEARN_HOURS });
    let last_charge = a.charges.last().map(|c| c.end);
    let health = analysis::health(&a);
    Snapshot {
        now,
        status: live.status,
        mouse,
        connection: live.connection,
        level,
        charging,
        read_at: live.read_at.or(a.last_level_at),
        checked_at: live.checked_at,
        lifetime: Lifetime { since: a.since, use_hours: a.use_hours_total, charges: a.charges.len() },
        used_today_hours: a.used_today_hours,
        last_charge,
        charges: a.charges,
        hours: a.hours,
        forecast,
        rates: a.rates,
        learning,
        health,
        settings: settings.clone(),
        autostart,
        paused_until: paused_until.filter(|&t| t > now),
        records: records.len(),
    }
}

/// Tray tooltip, at most 127 characters (the Windows limit).
pub fn tooltip(s: &Snapshot, clock: &dyn Clock) -> String {
    let name = s.mouse.as_deref().unwrap_or("Mouse");
    let text = match (s.status, s.level) {
        (Status::None, _) => "SteelMouse · no mouse found".to_string(),
        (Status::Starting, None) => "SteelMouse · looking for your mouse".to_string(),
        (Status::Asleep, Some(l)) => format!("{name} · asleep · last reading {l}%"),
        (Status::Asleep, None) => format!("{name} · asleep"),
        (_, None) => format!("{name} · no reading yet"),
        (_, Some(l)) if s.charging => match s.rates.as_ref().and_then(|r| r.charge) {
            Some(rate) if rate > 0.0 && l < 100 => format!("{name} · {l}% charging · full in {}", dur((100 - l) as f64 / rate)),
            _ => format!("{name} · {l}% charging"),
        },
        (_, Some(l)) if s.learning.is_some() => format!("{name} · {l}% · learning your usage"),
        (_, Some(l)) if l <= s.settings.low => format!("{name} · {l}% · charge soon"),
        (_, Some(l)) => match s.forecast.as_deref().and_then(|f| crossing(f, 0.0)) {
            Some(h) => format!("{name} · {l}% · lasts until ~{}", when(at_hours(s.now, h), s.now, clock)),
            None => format!("{name} · {l}% · lasts 14+ days"),
        },
    };
    text.chars().take(127).collect()
}

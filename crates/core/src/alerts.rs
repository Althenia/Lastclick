//! Decides which notifications to show. Pure: the app feeds it each poll and shows the result.

use crate::analysis::{Clock, ForecastPoint, crossing};
use crate::settings::Settings;
use crate::text::{at_hours, dur, short_name, when};
use serde::{Deserialize, Serialize};

const CRITICAL_REPEAT: i64 = 30 * 60;
pub const SNOOZE_SECS: i64 = 3600;
pub const PAUSE_SECS: i64 = 3600;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AlertState {
    pub low_sent: bool,
    pub critical_at: Option<i64>,
    pub full_sent: bool,
    /// Local day (days since the epoch) the evening reminder last ran.
    pub reminder_day: Option<i64>,
    pub snooze_until: Option<i64>,
    pub paused_until: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Low,
    Critical,
    Full,
    Reminder,
    Test,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Snooze,
    Open,
    Dismiss,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Notice {
    pub kind: Kind,
    pub title: String,
    pub body: String,
    pub actions: Vec<Action>,
}

/// What the latest poll saw. Only a live reading moves battery alerts.
pub struct Input<'a> {
    pub now: i64,
    pub mouse: &'a str,
    pub level: u8,
    pub charging: bool,
    pub live: bool,
    pub forecast: Option<&'a [ForecastPoint]>,
    /// A full-screen app or presentation is running.
    pub fullscreen: bool,
}

impl AlertState {
    pub fn paused(&self, now: i64) -> bool {
        self.paused_until.is_some_and(|t| now < t)
    }

    pub fn toggle_pause(&mut self, now: i64) {
        self.paused_until = if self.paused(now) { None } else { Some(now + PAUSE_SECS) };
    }

    /// Snooze low and critical alerts; they come back after an hour if still true.
    pub fn snooze(&mut self, now: i64) {
        self.snooze_until = Some(now + SNOOZE_SECS);
        self.low_sent = false;
        self.critical_at = None;
    }

    pub fn evaluate(&mut self, s: &Settings, i: &Input, clock: &dyn Clock) -> Vec<Notice> {
        let mut out = Vec::new();
        let held = self.paused(i.now) || (s.hold_fullscreen && i.fullscreen);
        let snoozed = self.snooze_until.is_some_and(|t| i.now < t);
        let name = short_name(i.mouse);

        if i.live {
            if i.charging {
                self.low_sent = false;
                self.critical_at = None;
                self.snooze_until = None;
                if i.level >= 100 && s.notify_full && !self.full_sent && !held {
                    out.push(full_notice(name, i));
                    self.full_sent = true;
                }
            } else {
                self.full_sent = false;
                if i.level <= s.critical {
                    let due = self.critical_at.is_none_or(|t| i.now - t >= CRITICAL_REPEAT);
                    if due && !held && !snoozed {
                        out.push(battery_notice(Kind::Critical, name, i, clock));
                        self.critical_at = Some(i.now);
                        self.low_sent = true;
                    }
                } else if i.level <= s.low {
                    if !self.low_sent && !held && !snoozed {
                        out.push(battery_notice(Kind::Low, name, i, clock));
                        self.low_sent = true;
                    }
                } else {
                    self.low_sent = false;
                    self.critical_at = None;
                }
            }
        }

        // Evening reminder: once a day in the chosen hour, if tomorrow's usual use crosses the alert.
        let local = clock.local(i.now);
        let today = local.date().signed_duration_since(chrono::NaiveDate::default()).num_days();
        use chrono::Timelike;
        if s.evening_reminder && local.hour() == s.reminder_hour as u32 && self.reminder_day != Some(today) && !held && !i.charging {
            self.reminder_day = Some(today);
            if let Some(fc) = i.forecast {
                let end_of_tomorrow = clock.day_start(i.now) + 2 * 86_400;
                let horizon = (end_of_tomorrow - i.now) as f64 / 3600.0;
                if let Some(h) = crossing(fc, s.low as f64).filter(|&h| h <= horizon) {
                    let body = if h <= 0.0 {
                        format!("It is already below your {}% alert.", s.low)
                    } else {
                        format!("At your usual pace it drops below {}% around {}.", s.low, when(at_hours(i.now, h), i.now, clock))
                    };
                    out.push(Notice {
                        kind: Kind::Reminder,
                        title: format!("Charge {name} tonight"),
                        body,
                        actions: vec![Action::Dismiss],
                    });
                }
            }
        }
        out
    }

    /// The Settings button. Shown even while paused, because the person asked for it.
    pub fn test_notice(
        &self,
        s: &Settings,
        mouse: Option<&str>,
        forecast: Option<&[ForecastPoint]>,
        now: i64,
        clock: &dyn Clock,
    ) -> Notice {
        let mut body = String::from("This is how SteelMouse alerts look.");
        if let Some(h) = forecast.and_then(|f| crossing(f, s.low as f64)).filter(|&h| h > 0.0) {
            body.push_str(&format!(" Next real alert around {}.", when(at_hours(now, h), now, clock)));
        } else if mouse.is_none() {
            body.push_str(" No mouse is connected right now.");
        }
        Notice { kind: Kind::Test, title: "Test notification".into(), body, actions: vec![Action::Dismiss] }
    }
}

fn battery_notice(kind: Kind, name: &str, i: &Input, clock: &dyn Clock) -> Notice {
    let mut body = String::new();
    if let Some(h) = i.forecast.and_then(|f| crossing(f, 0.0)).filter(|&h| h > 0.0) {
        body.push_str(&format!("Empty in about {}, around {}. ", dur(h), when(at_hours(i.now, h), i.now, clock)));
    }
    body.push_str(if kind == Kind::Critical { "Plug in now." } else { "Plug in when you can." });
    Notice { kind, title: format!("{name} at {}%", i.level), body, actions: vec![Action::Snooze, Action::Dismiss] }
}

fn full_notice(name: &str, i: &Input) -> Notice {
    let mut body = String::from("Safe to unplug.");
    if let Some(h) = i.forecast.and_then(|f| crossing(f, 0.0)) {
        body.push_str(&format!(" At your usual pace it lasts about {}.", dur(h)));
    }
    Notice { kind: Kind::Full, title: format!("{name} is fully charged"), body, actions: vec![Action::Dismiss] }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;

    const NOW: i64 = 1_798_700_400; // Thu 2026-12-31 14:00 +07:00

    fn tz() -> FixedOffset {
        FixedOffset::east_opt(7 * 3600).unwrap()
    }

    fn input(now: i64, level: u8, charging: bool) -> Input<'static> {
        Input { now, mouse: "Aerox 5 Wireless", level, charging, live: true, forecast: None, fullscreen: false }
    }

    fn kinds(n: &[Notice]) -> Vec<Kind> {
        n.iter().map(|n| n.kind).collect()
    }

    fn line(now_level: f64, per_hour: f64) -> Vec<ForecastPoint> {
        (0..=48)
            .map(|f| {
                let v = (now_level - per_hour * f as f64).max(0.0);
                ForecastPoint { f, v, lo: v, hi: v, ch: false }
            })
            .collect()
    }

    #[test]
    fn low_alert_fires_once_and_rearms_after_charging() {
        let (s, c) = (Settings::default(), tz());
        let mut a = AlertState::default();
        assert!(a.evaluate(&s, &input(NOW, 21, false), &c).is_empty());
        let n = a.evaluate(&s, &input(NOW + 60, 20, false), &c);
        assert_eq!(kinds(&n), vec![Kind::Low]);
        assert_eq!(n[0].title, "Aerox 5 at 20%");
        assert_eq!(n[0].actions, vec![Action::Snooze, Action::Dismiss]);
        assert!(a.evaluate(&s, &input(NOW + 120, 19, false), &c).is_empty());
        assert!(a.evaluate(&s, &input(NOW + 180, 40, true), &c).is_empty());
        assert!(a.evaluate(&s, &input(NOW + 240, 20, false), &c).len() == 1, "rearmed by charging");
    }

    #[test]
    fn critical_repeats_every_30_minutes_until_plugged_in() {
        let (s, c) = (Settings::default(), tz());
        let mut a = AlertState::default();
        assert_eq!(kinds(&a.evaluate(&s, &input(NOW, 10, false), &c)), vec![Kind::Critical]);
        assert!(a.evaluate(&s, &input(NOW + 29 * 60, 9, false), &c).is_empty());
        assert_eq!(kinds(&a.evaluate(&s, &input(NOW + 30 * 60, 8, false), &c)), vec![Kind::Critical]);
        assert!(a.evaluate(&s, &input(NOW + 31 * 60, 9, true), &c).is_empty());
        assert!(a.critical_at.is_none());
    }

    #[test]
    fn snooze_silences_for_an_hour_then_reminds_again() {
        let (s, c) = (Settings::default(), tz());
        let mut a = AlertState::default();
        assert_eq!(a.evaluate(&s, &input(NOW, 18, false), &c).len(), 1);
        a.snooze(NOW + 10);
        assert!(a.evaluate(&s, &input(NOW + 1800, 17, false), &c).is_empty());
        assert_eq!(kinds(&a.evaluate(&s, &input(NOW + 10 + 3600, 16, false), &c)), vec![Kind::Low]);
    }

    #[test]
    fn pause_and_full_screen_hold_alerts_until_they_end() {
        let (s, c) = (Settings::default(), tz());
        let mut a = AlertState::default();
        a.toggle_pause(NOW);
        assert!(a.paused(NOW + 10));
        assert!(a.evaluate(&s, &input(NOW + 60, 15, false), &c).is_empty());
        assert_eq!(a.evaluate(&s, &input(NOW + 3600, 15, false), &c).len(), 1, "delivered after the pause");

        let mut b = AlertState::default();
        let mut i = input(NOW, 15, false);
        i.fullscreen = true;
        assert!(b.evaluate(&s, &i, &c).is_empty());
        i.fullscreen = false;
        assert_eq!(b.evaluate(&s, &i, &c).len(), 1);

        let lax = Settings { hold_fullscreen: false, ..Settings::default() };
        let mut d = AlertState::default();
        i.fullscreen = true;
        assert_eq!(d.evaluate(&lax, &i, &c).len(), 1);

        a.toggle_pause(NOW + 4000);
        a.toggle_pause(NOW + 4001);
        assert!(!a.paused(NOW + 4002), "second toggle resumes");
    }

    #[test]
    fn full_charge_once_per_session_and_only_when_enabled() {
        let (s, c) = (Settings::default(), tz());
        let mut a = AlertState::default();
        assert!(a.evaluate(&s, &input(NOW, 99, true), &c).is_empty());
        let n = a.evaluate(&s, &input(NOW + 60, 100, true), &c);
        assert_eq!(n[0].title, "Aerox 5 is fully charged");
        assert!(a.evaluate(&s, &input(NOW + 120, 100, true), &c).is_empty());
        a.evaluate(&s, &input(NOW + 180, 99, false), &c);
        assert_eq!(a.evaluate(&s, &input(NOW + 240, 100, true), &c).len(), 1);
        let off = Settings { notify_full: false, ..Settings::default() };
        assert!(AlertState::default().evaluate(&off, &input(NOW, 100, true), &c).is_empty());
    }

    #[test]
    fn stale_readings_do_not_alert() {
        let (s, c) = (Settings::default(), tz());
        let mut a = AlertState::default();
        let mut i = input(NOW, 5, false);
        i.live = false;
        assert!(a.evaluate(&s, &i, &c).is_empty());
    }

    #[test]
    fn evening_reminder_once_a_day_when_tomorrow_would_cross_the_alert() {
        let (s, c) = (Settings::default(), tz());
        let at21 = NOW + 7 * 3600; // 21:00
        let fc = line(60.0, 2.0); // crosses 20% after 20 h: tomorrow 17:00
        let mut a = AlertState::default();
        let mut i = input(at21, 60, false);
        i.forecast = Some(&fc);
        let n = a.evaluate(&s, &i, &c);
        assert_eq!(kinds(&n), vec![Kind::Reminder]);
        assert_eq!(n[0].title, "Charge Aerox 5 tonight");
        assert_eq!(n[0].body, "At your usual pace it drops below 20% around tomorrow 17:00.");
        i.now += 600;
        assert!(a.evaluate(&s, &i, &c).is_empty(), "once a day");

        let slow = line(60.0, 0.5);
        let mut b = AlertState::default();
        let mut j = input(at21, 60, false);
        j.forecast = Some(&slow);
        assert!(b.evaluate(&s, &j, &c).is_empty(), "lasts past tomorrow");
        j.now = NOW;
        let mut e = AlertState::default();
        j.forecast = Some(&fc);
        assert!(e.evaluate(&s, &j, &c).is_empty(), "not the reminder hour");
        j.now = at21;
        j.charging = true;
        assert!(e.evaluate(&s, &j, &c).iter().all(|n| n.kind != Kind::Reminder), "charging already");
    }

    #[test]
    fn low_alert_body_uses_the_forecast() {
        let (s, c) = (Settings::default(), tz());
        let fc = line(18.0, 2.0);
        let mut i = input(NOW, 18, false);
        i.forecast = Some(&fc);
        let n = AlertState::default().evaluate(&s, &i, &c);
        assert_eq!(n[0].body, "Empty in about 9 h, around today 23:00. Plug in when you can.");
        let t = AlertState::default().test_notice(&s, Some("Aerox 5 Wireless"), Some(&line(60.0, 2.0)), NOW, &c);
        assert_eq!(t.body, "This is how SteelMouse alerts look. Next real alert around tomorrow 10:00.");
    }
}

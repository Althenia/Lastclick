//! Wording shared by notifications and the tray tooltip. Matches the flyout's formatting.

use crate::analysis::Clock;
use chrono::{Datelike, Timelike};

const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// "45 min", "7 h", "2 d 3 h".
pub fn dur(hours: f64) -> String {
    if hours <= 0.0 {
        return "0 min".into();
    }
    if hours < 1.0 {
        return format!("{} min", ((hours * 60.0).round() as i64).max(1));
    }
    let t = hours.round() as i64;
    if t < 36 {
        return format!("{t} h");
    }
    let (d, r) = (t / 24, t % 24);
    if r == 0 { format!("{d} d") } else { format!("{d} d {r} h") }
}

/// "today", "tomorrow", "Wed", or "Wed 6 Jan" a week or more away.
pub fn day_name(t: i64, now: i64, clock: &dyn Clock) -> String {
    let (a, b) = (clock.local(t).date(), clock.local(now).date());
    let n = (a - b).num_days();
    match n {
        0 => "today".into(),
        1 => "tomorrow".into(),
        -1 => "yesterday".into(),
        _ => {
            let wd = DAYS[a.weekday().num_days_from_monday() as usize];
            if n.abs() >= 7 { format!("{wd} {} {}", a.day(), MONTHS[a.month0() as usize]) } else { wd.into() }
        }
    }
}

/// "tomorrow 15:00".
pub fn when(t: i64, now: i64, clock: &dyn Clock) -> String {
    let l = clock.local(t);
    format!("{} {:02}:{:02}", day_name(t, now, clock), l.hour(), l.minute())
}

/// Round a time `hours` from `now` to the nearest hour, like the flyout does.
pub fn at_hours(now: i64, hours: f64) -> i64 {
    now + (hours.round() as i64) * 3600
}

/// "Aerox 5 Wireless" → "Aerox 5" for notification titles.
pub fn short_name(name: &str) -> &str {
    name.strip_suffix(" Wireless").unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;

    #[test]
    fn durations() {
        assert_eq!(dur(0.0), "0 min");
        assert_eq!(dur(0.004), "1 min");
        assert_eq!(dur(0.5), "30 min");
        assert_eq!(dur(7.4), "7 h");
        assert_eq!(dur(35.4), "35 h");
        assert_eq!(dur(48.0), "2 d");
        assert_eq!(dur(51.0), "2 d 3 h");
    }

    #[test]
    fn day_names_follow_local_dates() {
        let tz = FixedOffset::east_opt(7 * 3600).unwrap();
        // 2026-12-31 14:00 +07:00, a Thursday.
        let now = 1_798_700_400;
        assert_eq!(when(now, now, &tz), "today 14:00");
        assert_eq!(when(now + 10 * 3600, now, &tz), "tomorrow 00:00");
        assert_eq!(day_name(now - 86_400, now, &tz), "yesterday");
        assert_eq!(day_name(now + 6 * 86_400, now, &tz), "Wed");
        assert_eq!(day_name(now + 7 * 86_400, now, &tz), "Thu 7 Jan");
        assert_eq!(short_name("Aerox 5 Wireless"), "Aerox 5");
    }
}

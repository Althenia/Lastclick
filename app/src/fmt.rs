//! Flyout wording and chart geometry that does not need a window. Times are unix seconds.

use chrono::{Datelike, Timelike};
use lastclick_core::analysis::Clock;
use lastclick_core::text::{day_name, dur};

pub const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

pub fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

pub fn hm(t: i64, clock: &dyn Clock) -> String {
    let l = clock.local(t);
    format!("{:02}:{:02}", l.hour(), l.minute())
}

/// "12 Sep 2026".
pub fn date(t: i64, clock: &dyn Clock) -> String {
    let d = clock.local(t).date();
    format!("{} {} {}", d.day(), MONTHS[d.month0() as usize], d.year())
}

/// "Feb 2027".
pub fn month_year(t: i64, clock: &dyn Clock) -> String {
    let d = clock.local(t).date();
    format!("{} {}", MONTHS[d.month0() as usize], d.year())
}

/// "just now", "4 min ago", "3 h ago".
pub fn ago(t: i64, now: i64) -> String {
    let m = ((now - t) as f64 / 60.0).round() as i64;
    if m < 1 {
        "just now".into()
    } else if m < 60 {
        format!("{m} min ago")
    } else {
        let h = (m as f64 / 60.0).round();
        if h < 36.0 { format!("{h} h ago") } else { format!("{} ago", dur(h)) }
    }
}

/// Days between two times, by local calendar date.
fn day_diff(t: i64, now: i64, clock: &dyn Clock) -> i64 {
    (clock.local(t).date() - clock.local(now).date()).num_days()
}

/// Quick picks for the forecast: 23:00 on each of the next three nights, as (hours from now, label).
pub fn next_nights(now: i64, clock: &dyn Clock) -> Vec<(u32, String)> {
    (1..=72u32)
        .filter_map(|f| {
            let t = now + f as i64 * 3600;
            (clock.hour(t) == 23).then(|| {
                let day = day_name(t, now, clock);
                (f, format!("{} 23:00", if day == "today" { "Tonight".into() } else { cap(&day) }))
            })
        })
        .collect()
}

/// X-axis labels for the hour range `x0..x1` around now: hours for a day, weekdays for a week, dates beyond.
pub fn ticks(x0: f64, x1: f64, now: i64, clock: &dyn Clock) -> Vec<(f64, String)> {
    let span = x1 - x0;
    let mut out = Vec::new();
    let mut h = x0.ceil();
    while h <= x1 {
        let t = now + h as i64 * 3600;
        let fr = (h - x0) / span;
        if (0.03..=0.92).contains(&fr) {
            let l = clock.local(t);
            if span <= 30.0 {
                if l.hour().is_multiple_of(6) {
                    out.push((h, format!("{:02}:00", l.hour())));
                }
            } else if l.hour() == 0 {
                if span <= 200.0 {
                    out.push((h, DAYS[l.weekday().num_days_from_monday() as usize].to_string()));
                } else if day_diff(t, now, clock).rem_euclid(7) == 0 {
                    out.push((h, format!("{} {}", l.day(), MONTHS[l.month0() as usize])));
                }
            }
        }
        h += 1.0;
    }
    out
}

/// Split a series at unknown points so a gap is drawn as a gap.
pub fn runs<T: Copy>(points: &[(T, Option<f64>)]) -> Vec<Vec<(T, f64)>> {
    let mut out = Vec::new();
    let mut cur = Vec::new();
    for &(x, v) in points {
        match v {
            Some(v) => cur.push((x, v)),
            None if !cur.is_empty() => out.push(std::mem::take(&mut cur)),
            None => {}
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Y domain for the health bars: round steps that fit every bar and the baseline.
pub fn bar_domain(hours: &[f64], base: f64) -> (f64, f64) {
    let max = hours.iter().copied().fold(base, f64::max);
    let min = hours.iter().copied().fold(base, f64::min);
    let step = if max > 60.0 {
        20.0
    } else if max > 24.0 {
        10.0
    } else {
        5.0
    };
    let lo = ((min * 0.8 / step).floor() * step).max(0.0);
    let hi = ((max * 1.08 / step).ceil() * step).max(lo + step);
    (lo, hi)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;

    // Thu 2026-12-31 14:00 +07:00.
    const NOW: i64 = 1_798_700_400;
    fn tz() -> FixedOffset {
        FixedOffset::east_opt(7 * 3600).unwrap()
    }

    #[test]
    fn ago_wording() {
        assert_eq!(ago(NOW, NOW + 20), "just now");
        assert_eq!(ago(NOW, NOW + 4 * 60), "4 min ago");
        assert_eq!(ago(NOW, NOW + 3 * 3600), "3 h ago");
        assert_eq!(ago(NOW, NOW + 43 * 3600), "1 d 19 h ago");
    }

    #[test]
    fn three_nights_at_23() {
        let n = next_nights(NOW, &tz());
        assert_eq!(n.iter().map(|x| x.1.as_str()).collect::<Vec<_>>(), ["Tonight 23:00", "Tomorrow 23:00", "Sat 23:00"]);
        assert_eq!(n[0].0, 9);
    }

    #[test]
    fn ticks_hours_for_a_day_weekdays_for_a_week() {
        let day: Vec<_> = ticks(-24.0, 0.0, NOW, &tz()).into_iter().map(|t| t.1).collect();
        assert_eq!(day, ["18:00", "00:00", "06:00", "12:00"]);
        let week: Vec<_> = ticks(-168.0, 0.0, NOW, &tz()).into_iter().map(|t| t.1).collect();
        assert_eq!(week, ["Fri", "Sat", "Sun", "Mon", "Tue", "Wed", "Thu"]);
        let month: Vec<_> = ticks(-720.0, 0.0, NOW, &tz()).into_iter().map(|t| t.1).collect();
        assert_eq!(month, ["3 Dec", "10 Dec", "17 Dec", "24 Dec"]);
    }

    #[test]
    fn runs_split_at_gaps() {
        let r = runs(&[(0, Some(1.0)), (1, None), (2, Some(2.0)), (3, Some(3.0)), (4, None)]);
        assert_eq!(r.iter().map(Vec::len).collect::<Vec<_>>(), [1, 2]);
    }

    #[test]
    fn bar_domain_fits_short_and_long_batteries() {
        assert_eq!(bar_domain(&[16.0, 15.0, 14.0], 16.0), (10.0, 20.0));
        assert_eq!(bar_domain(&[88.0, 80.0, 72.0], 88.0), (40.0, 100.0));
    }

    #[test]
    fn dates() {
        assert_eq!(date(NOW, &tz()), "31 Dec 2026");
        assert_eq!(month_year(NOW, &tz()), "Dec 2026");
        assert_eq!(hm(NOW, &tz()), "14:00");
        assert_eq!(cap("tomorrow 13:20"), "Tomorrow 13:20");
    }
}

//! Turns the reading log into history, drain rates, a forecast and a health estimate.
//!
//! The mice report only a percentage and a charging flag. "Use" is time the mouse answers
//! (it sleeps when idle), so drain is measured per hour awake. Time between log lines that
//! are further apart than the trusted cover (app closed, PC off) is unknown and never counted.

use crate::store::{Record, State};
use chrono::{DateTime, NaiveDateTime, TimeZone, Timelike};
use serde::Serialize;

pub const HOUR: i64 = 3600;
pub const HISTORY_HOURS: usize = 720;
pub const FORECAST_HOURS: u32 = 336;
/// Valid discharging time needed before a forecast is shown.
pub const LEARN_HOURS: f64 = 24.0;
/// Complete discharges needed before health is shown.
pub const CYCLES_NEEDED: usize = 3;
/// A discharge must span at least this many points to count as a cycle.
const MIN_CYCLE_DROP: f64 = 30.0;
/// z for an ~80% two-sided range.
const BAND_Z: f64 = 1.28;
/// Range used until three days of history exist: share of the expected drain.
const EARLY_BAND: f64 = 0.3;

/// Local wall-clock conversion; `chrono::Local` in the app, a fixed offset in tests.
pub trait Clock {
    fn local(&self, t: i64) -> NaiveDateTime;
    fn hour(&self, t: i64) -> usize {
        self.local(t).hour() as usize
    }
    fn day_start(&self, t: i64) -> i64 {
        t - self.local(t).num_seconds_from_midnight() as i64
    }
}

impl<Tz: TimeZone> Clock for Tz {
    fn local(&self, t: i64) -> NaiveDateTime {
        DateTime::from_timestamp(t, 0).unwrap_or_default().with_timezone(self).naive_local()
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct HourBin {
    /// End of the hour, unix seconds.
    pub t: i64,
    /// Level at the end of the hour; `None` when nothing was observed.
    pub v: Option<f64>,
    pub ch: bool,
    /// Share of the hour the mouse was awake.
    #[serde(rename = "use")]
    pub use_: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ChargeSession {
    pub start: i64,
    pub end: i64,
    pub from: u8,
    pub to: u8,
    pub ongoing: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Cycle {
    pub t: i64,
    /// Hours awake per 100 points of discharge.
    pub h: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Rates {
    /// Points per awake hour.
    pub active: f64,
    /// Points per wall-clock hour, averaged over the day.
    pub wall: f64,
    /// Points gained per hour on the charger.
    pub charge: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct Analysis {
    pub now: i64,
    pub hours: Vec<HourBin>,
    /// `None` while learning.
    pub rates: Option<Rates>,
    pub charge_rate: Option<f64>,
    /// Valid discharging hours in the lookback window.
    pub learned_hours: f64,
    /// Expected awake share for each local hour of the day.
    pub profile: [f64; 24],
    /// Standard deviation of awake hours per day, when 3+ days exist.
    pub daily_use_sd: Option<f64>,
    pub charges: Vec<ChargeSession>,
    pub cycles: Vec<Cycle>,
    pub since: Option<i64>,
    pub use_hours_total: f64,
    pub used_today_hours: f64,
    pub last_level: Option<u8>,
    pub last_level_at: Option<i64>,
}

#[derive(Debug, Clone, Copy)]
struct Span {
    start: i64,
    end: i64,
    state: State,
    level: Option<u8>,
    /// The next record starts after this span ends.
    gap_after: bool,
}

#[derive(Debug, Clone, Copy)]
struct Interval {
    end: i64,
    drop: f64,
    awake: f64,
    total: f64,
    cycle: usize,
}

fn spans(records: &[Record], mouse: &str, now: i64, cover: i64) -> Vec<Span> {
    let mut out = Vec::with_capacity(records.len());
    for (i, r) in records.iter().enumerate() {
        if r.t > now {
            break;
        }
        // Another mouse's readings say nothing about this one.
        let foreign = r.state.present() && r.mouse != mouse;
        let (state, level) = if foreign { (State::Quit, None) } else { (r.state, r.level) };
        let next = records.get(i + 1).map(|n| n.t).filter(|&t| t <= now).unwrap_or(now);
        let end = next.min(r.t + cover);
        out.push(Span { start: r.t, end, state, level, gap_after: next > end });
    }
    out
}

fn overlap(a0: i64, a1: i64, b0: i64, b1: i64) -> f64 {
    (a1.min(b1) - a0.max(b0)).max(0) as f64
}

pub fn analyze(records: &[Record], mouse: &str, now: i64, lookback_days: u32, cover: i64, clock: &dyn Clock) -> Analysis {
    let sp = spans(records, mouse, now, cover);
    let window = now - lookback_days as i64 * 86_400;

    // Discharge and charge intervals between consecutive readings with no unknown time between.
    let mut intervals = Vec::new();
    let mut charge_gain = (0.0, 0.0);
    let mut dis: Option<(i64, u8, f64)> = None;
    let mut chg: Option<(i64, u8)> = None;
    let mut sessions: Vec<ChargeSession> = Vec::new();
    let mut last_dis_level: Option<u8> = None;
    // A new charge session starts only after the mouse discharged; charging, closing the app and
    // charging again is one session.
    let mut discharged = true;
    let mut open = false;
    for s in &sp {
        if open && s.state != State::Charging {
            if let Some(cur) = sessions.last_mut() {
                cur.end = s.start;
            }
            open = false;
        }
        match (s.state, s.level) {
            (State::Discharging, Some(l)) => {
                if let Some((t0, l0, awake)) = dis {
                    intervals.push(Interval {
                        end: s.start,
                        drop: l0 as f64 - l as f64,
                        awake,
                        total: (s.start - t0) as f64,
                        cycle: sessions.len(),
                    });
                }
                dis = Some((s.start, l, (s.end - s.start) as f64));
                chg = None;
                last_dis_level = Some(l);
                discharged = true;
            }
            (State::Charging, Some(l)) => {
                if let Some((t0, l0)) = chg
                    && s.start >= now - 30 * 86_400
                {
                    charge_gain.0 += l as f64 - l0 as f64;
                    charge_gain.1 += (s.start - t0) as f64;
                }
                if discharged {
                    let from = last_dis_level.unwrap_or(l).min(l);
                    sessions.push(ChargeSession { start: s.start, end: s.start, from, to: l, ongoing: false });
                    discharged = false;
                }
                if let Some(cur) = sessions.last_mut() {
                    cur.to = cur.to.max(l);
                }
                open = true;
                chg = Some((s.start, l));
                dis = None;
            }
            (State::Asleep, _) => {}
            _ => {
                dis = None;
                chg = None;
            }
        }
        if s.gap_after {
            dis = None;
            chg = None;
        }
    }
    if open && let Some(cur) = sessions.last_mut() {
        cur.ongoing = true;
        cur.end = now;
    }

    // Hour bins ending at `now`.
    let first = now - HISTORY_HOURS as i64 * HOUR;
    let mut hours: Vec<HourBin> =
        (0..HISTORY_HOURS).map(|k| HourBin { t: first + (k as i64 + 1) * HOUR, v: None, ch: false, use_: 0.0 }).collect();
    let mut known: Option<u8> = None;
    let (mut lo, mut started) = (0, 0);
    for bin in hours.iter_mut() {
        let b0 = bin.t - HOUR;
        while started < sp.len() && sp[started].start <= bin.t {
            if let Some(l) = sp[started].level {
                known = Some(l);
            }
            started += 1;
        }
        // Spans are ordered and disjoint, so their ends are ordered too.
        while lo < sp.len() && sp[lo].end <= b0 {
            lo += 1;
        }
        let mut observed = 0.0;
        for s in sp[lo..started.max(lo)].iter() {
            let o = overlap(s.start, s.end, b0, bin.t);
            if o > 0.0 && s.state.present() {
                observed += o;
                if s.state.awake() {
                    bin.use_ += o / HOUR as f64;
                }
                bin.ch |= s.state == State::Charging;
            }
        }
        if observed > 0.0 {
            bin.v = known.map(|l| l as f64);
        }
        bin.use_ = bin.use_.min(1.0);
    }

    // Lifetime and today.
    let since = sp.iter().find(|s| s.state.present()).map(|s| s.start);
    let day0 = clock.day_start(now);
    let (mut use_total, mut today) = (0.0, 0.0);
    for s in sp.iter().filter(|s| s.state.awake()) {
        use_total += (s.end - s.start) as f64;
        today += overlap(s.start, s.end, day0, now);
    }

    // Rhythm: share of each local hour spent awake on battery, over wall time since tracking
    // began in the window. Unknown time (PC off) counts as no use; time on the charger is left
    // out, because a cabled mouse answers whether or not it is used.
    let start = since.map_or(now, |s| s.max(window));
    let mut awake_h = [0.0f64; 24];
    let mut wall_h = [0.0f64; 24];
    let per_hour = |from: i64, to: i64, f: &mut dyn FnMut(usize, f64)| {
        let mut t = from;
        while t < to {
            let e = (((t / HOUR) + 1) * HOUR).min(to);
            f(clock.hour(t), (e - t) as f64);
            t = e;
        }
    };
    per_hour(start, now, &mut |h, d| wall_h[h] += d);
    for s in sp.iter().filter(|s| s.end > start) {
        match s.state {
            State::Discharging => per_hour(s.start.max(start), s.end, &mut |h, d| awake_h[h] += d),
            State::Charging => per_hour(s.start.max(start), s.end, &mut |h, d| wall_h[h] -= d),
            _ => {}
        }
    }
    let share = |h: usize| (wall_h[h] > HOUR as f64 / 4.0).then(|| (awake_h[h] / wall_h[h]).min(1.0));
    let seen: Vec<f64> = (0..24).filter_map(share).collect();
    let mean_share = if seen.is_empty() { 0.0 } else { seen.iter().sum::<f64>() / seen.len() as f64 };
    let mut profile = [mean_share; 24];
    for (h, p) in profile.iter_mut().enumerate() {
        if let Some(v) = share(h) {
            *p = v;
        }
    }

    // Day-to-day variation in use, from whole 24 h chunks inside the window.
    let mut per_day = Vec::new();
    let mut c1 = now;
    while c1 - 86_400 >= start {
        let c0 = c1 - 86_400;
        let a: f64 = sp.iter().filter(|s| s.state.awake()).map(|s| overlap(s.start, s.end, c0, c1)).sum();
        per_day.push(a / HOUR as f64);
        c1 = c0;
    }
    let daily_use_sd = (per_day.len() >= 3).then(|| {
        let m = per_day.iter().sum::<f64>() / per_day.len() as f64;
        (per_day.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (per_day.len() - 1) as f64).sqrt()
    });

    // Rates over the window.
    let recent: Vec<&Interval> = intervals.iter().filter(|i| i.end > window).collect();
    let drop: f64 = recent.iter().map(|i| i.drop).sum();
    let awake: f64 = recent.iter().map(|i| i.awake).sum::<f64>() / HOUR as f64;
    let total: f64 = recent.iter().map(|i| i.total).sum::<f64>() / HOUR as f64;
    let charge_rate = (charge_gain.1 >= 900.0 && charge_gain.0 >= 3.0).then_some(charge_gain.0 / (charge_gain.1 / HOUR as f64));
    let ready = total >= LEARN_HOURS && (drop >= 5.0 || total >= 3.0 * LEARN_HOURS);
    let rates = ready.then(|| {
        let drop = drop.max(0.0);
        if awake >= 1.0 {
            let active = drop / awake;
            Rates { active, wall: active * profile.iter().sum::<f64>() / 24.0, charge: charge_rate }
        } else {
            Rates { active: 0.0, wall: drop / total, charge: charge_rate }
        }
    });

    // Complete discharges: intervals grouped by the charge session that ends them.
    let mut cycles = Vec::new();
    let mut ci = 0;
    while ci < intervals.len() {
        let id = intervals[ci].cycle;
        let (mut d, mut a, mut t0) = (0.0, 0.0, intervals[ci].end - intervals[ci].total as i64);
        let mut cj = ci;
        while cj < intervals.len() && intervals[cj].cycle == id {
            d += intervals[cj].drop;
            a += intervals[cj].awake;
            t0 = t0.min(intervals[cj].end - intervals[cj].total as i64);
            cj += 1;
        }
        let complete = id < sessions.len();
        if complete && d >= MIN_CYCLE_DROP && a >= HOUR as f64 {
            cycles.push(Cycle { t: t0, h: a / HOUR as f64 / d * 100.0 });
        }
        ci = cj;
    }

    let last = sp.iter().rev().find(|s| s.level.is_some());
    Analysis {
        now,
        hours,
        rates,
        charge_rate,
        learned_hours: total,
        profile,
        daily_use_sd,
        charges: sessions,
        cycles,
        since,
        use_hours_total: use_total / HOUR as f64,
        used_today_hours: today / HOUR as f64,
        last_level: last.and_then(|s| s.level),
        last_level_at: last.map(|s| s.start),
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ForecastPoint {
    pub f: u32,
    pub v: f64,
    pub lo: f64,
    pub hi: f64,
    pub ch: bool,
}

/// Hour-by-hour projection from `level`. Returns `None` while learning, or when charging
/// without a measured charge rate.
pub fn forecast(a: &Analysis, level: u8, charging: bool, rhythm: bool, clock: &dyn Clock) -> Option<Vec<ForecastPoint>> {
    let rates = a.rates.as_ref()?;
    if charging && rates.charge.is_none() {
        return None;
    }
    let mut v = level as f64;
    let mut ch = charging;
    let mut drained = 0.0;
    let mut dis_hours = 0.0;
    let mut out = vec![ForecastPoint { f: 0, v, lo: v, hi: v, ch }];
    for f in 1..=FORECAST_HOURS {
        let mid = a.now + (f as i64 - 1) * HOUR + HOUR / 2;
        if ch {
            v = (v + rates.charge.unwrap_or(0.0)).min(100.0);
            if v >= 100.0 {
                ch = false;
            }
        } else {
            let d = if rhythm { a.profile[clock.hour(mid)] * rates.active } else { rates.wall };
            v -= d;
            drained += d;
            dis_hours += 1.0;
        }
        let spread = match a.daily_use_sd {
            Some(sd) => BAND_Z * sd * rates.active * (dis_hours / 24.0f64).sqrt(),
            None => EARLY_BAND * drained,
        }
        .min(30.0);
        out.push(ForecastPoint { f, v: v.max(0.0), lo: (v - spread).max(0.0), hi: (v + spread).min(100.0), ch });
        if v <= 0.0 {
            break;
        }
    }
    Some(out)
}

/// First hour (fractional) at which a discharging forecast reaches `threshold`.
pub fn crossing(points: &[ForecastPoint], threshold: f64) -> Option<f64> {
    let first = points.first()?;
    if !first.ch && first.v <= threshold {
        return Some(0.0);
    }
    points.windows(2).find_map(|w| {
        let (a, b) = (&w[0], &w[1]);
        (!b.ch && a.v > threshold && b.v <= threshold).then_some(a.f as f64 + (a.v - threshold) / (a.v - b.v))
    })
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Health {
    pub needed: usize,
    pub cycles: Vec<Cycle>,
    pub baseline: Option<f64>,
    pub recent: Option<f64>,
    pub pct: Option<u32>,
    /// Projected date of 80% health, when the trend is falling.
    pub t80: Option<i64>,
}

pub fn health(a: &Analysis) -> Health {
    let c = &a.cycles;
    let mut h = Health { needed: CYCLES_NEEDED, cycles: c.clone(), baseline: None, recent: None, pct: None, t80: None };
    if c.len() < CYCLES_NEEDED {
        return h;
    }
    let k = c.len().min(5);
    let mean = |s: &[Cycle]| s.iter().map(|x| x.h).sum::<f64>() / s.len() as f64;
    let base = mean(&c[..k]);
    let recent = mean(&c[c.len() - k..]);
    h.baseline = Some(base);
    h.recent = Some(recent);
    h.pct = Some((recent / base * 100.0).round() as u32);
    if c.len() >= 6 {
        let n = c.len() as f64;
        let (sx, sy) = c.iter().enumerate().fold((0.0, 0.0), |(sx, sy), (i, x)| (sx + i as f64, sy + x.h));
        let sxx: f64 = (0..c.len()).map(|i| (i * i) as f64).sum();
        let sxy: f64 = c.iter().enumerate().map(|(i, x)| i as f64 * x.h).sum();
        let m = (n * sxy - sx * sy) / (n * sxx - sx * sx);
        let b = (sy - m * sx) / n;
        if m < 0.0 {
            let k80 = (0.8 * base - b) / m;
            let period = (c[c.len() - 1].t - c[0].t) as f64 / (n - 1.0);
            let t80 = c[0].t + (k80 * period) as i64;
            if t80 > a.now && t80 < a.now + 20 * 365 * 86_400 {
                h.t80 = Some(t80);
            }
        }
    }
    h
}

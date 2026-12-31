//! End-to-end checks of the analysis against a simulated mouse with known behaviour:
//! it drains `rate` points per awake hour, sleeps when idle, the PC is off from 01:00 to
//! 08:00, and it is charged at 40 points per hour whenever it drops to 15%.

use chrono::FixedOffset;
use steelmouse_core::analysis::{self, Clock, HOUR, crossing};
use steelmouse_core::settings::Settings;
use steelmouse_core::snapshot::{self, Autostart, Live, Status};
use steelmouse_core::store::{Record, State, Store};

const MOUSE: &str = "Aerox 5 Wireless";
const POLL: i64 = 300;

fn tz() -> FixedOffset {
    FixedOffset::east_opt(7 * 3600).unwrap()
}

/// Minutes awake in each local hour.
fn awake_minutes(hour: usize) -> i64 {
    match hour {
        9..=11 => 60,
        12 => 20,
        13..=17 => 45,
        20..=22 => 60,
        _ => 0,
    }
}

struct Sim {
    level: f64,
    rate: f64,
    /// Added to `rate` after each charge, to model wear.
    wear: f64,
    charging: bool,
    step5: bool,
    charges: usize,
    /// True drain rate of each discharge that ended in a charge.
    cycle_rates: Vec<f64>,
    records: Vec<Record>,
}

impl Sim {
    fn new(level: f64, rate: f64) -> Self {
        Sim { level, rate, wear: 0.0, charging: false, step5: false, charges: 0, cycle_rates: Vec::new(), records: Vec::new() }
    }

    fn reported(&self) -> u8 {
        let l = self.level.clamp(1.0, 100.0);
        if self.step5 { ((l / 5.0).ceil() * 5.0).min(100.0) as u8 } else { l.ceil() as u8 }
    }

    fn push(&mut self, r: Record) {
        let keep = match self.records.last() {
            None => true,
            Some(last) => last.state != r.state || last.level != r.level || r.t - last.t >= 1800,
        };
        if keep {
            self.records.push(r);
        }
    }

    /// Advance from `t0` to `t1`, polling every 5 minutes.
    fn run(&mut self, t0: i64, t1: i64, clock: &dyn Clock) {
        let mut t = t0;
        let mut pc_on = false;
        while t < t1 {
            let local = clock.local(t);
            use chrono::Timelike;
            let hour = local.hour() as usize;
            let minute = local.minute() as i64;
            let on = !(1..8).contains(&hour);
            if !on {
                if pc_on {
                    self.push(Record::new(t, State::Quit, None, ""));
                }
                pc_on = false;
                t += POLL;
                continue;
            }
            pc_on = true;
            let awake = minute < awake_minutes(hour);
            if self.charging {
                self.level = (self.level + 40.0 * POLL as f64 / 3600.0).min(100.0);
            } else if awake {
                self.level -= self.rate * POLL as f64 / 3600.0;
            }
            if !self.charging && self.level <= 15.0 && awake {
                self.charging = true;
                self.charges += 1;
                self.cycle_rates.push(self.rate);
            }
            let state = if self.charging {
                State::Charging
            } else if awake {
                State::Discharging
            } else {
                State::Asleep
            };
            let r = Record::new(t, state, Some(self.reported()), MOUSE);
            self.push(r);
            if self.charging && self.level >= 100.0 {
                self.charging = false;
                self.rate += self.wear;
            }
            t += POLL;
        }
    }
}

/// 2026-12-01 00:00 +07:00.
const START: i64 = 1_796_058_000;

#[test]
fn drain_rate_rhythm_and_forecast_match_the_simulated_mouse() {
    let clock = tz();
    let mut sim = Sim::new(100.0, 6.0);
    let now = START + 20 * 86_400 + 10 * HOUR;
    sim.run(START, now, &clock);

    let a = analysis::analyze(&sim.records, MOUSE, now, 14, Settings::default().cover_secs(), &clock);
    let rates = a.rates.clone().expect("20 days is enough to forecast");
    assert!((rates.active - 6.0).abs() < 0.4, "active rate {}", rates.active);
    assert!((a.profile[10] - 1.0).abs() < 0.05, "profile at 10:00 {}", a.profile[10]);
    assert!(a.profile[3] < 0.01 && a.profile[19] < 0.01, "PC-off and idle hours show no use");
    assert!((a.profile[14] - 0.75).abs() < 0.05, "profile at 14:00 {}", a.profile[14]);
    let charge = rates.charge.expect("charge rate measured");
    assert!((charge - 40.0).abs() < 4.0, "charge rate {charge}");

    // The true time to empty: continue the simulation without charging.
    let level = sim.reported();
    let mut truth = Sim::new(sim.level, 6.0);
    truth.charging = false;
    let mut t = now;
    while truth.level > 0.0 {
        let hour = clock.hour(t);
        let on = !(1..8).contains(&hour);
        if on {
            let minute = chrono::Timelike::minute(&clock.local(t)) as i64;
            if minute < awake_minutes(hour) {
                truth.level -= 6.0 * POLL as f64 / 3600.0;
            }
        }
        t += POLL;
    }
    let true_hours = (t - now) as f64 / 3600.0;
    let fc = analysis::forecast(&a, level, false, true, &clock).unwrap();
    let est = crossing(&fc, 0.0).unwrap();
    assert!((est - true_hours).abs() <= 3.0, "forecast empty in {est:.1} h, truth {true_hours:.1} h");
    // A straight line ignores the rhythm but keeps the daily average.
    let flat = analysis::forecast(&a, level, false, false, &clock).unwrap();
    let flat_est = crossing(&flat, 0.0).unwrap();
    assert!((flat_est - true_hours).abs() < 24.0, "flat {flat_est:.1} vs {true_hours:.1}");
    // The likely range brackets the central estimate.
    assert!(fc.iter().all(|p| p.lo <= p.v && p.v <= p.hi));
    assert!(a.daily_use_sd.is_some());

    // History bins: the PC-off hours are unknown, the last bin holds the live level.
    let last = a.hours.last().unwrap();
    assert_eq!(last.t, now);
    assert_eq!(last.v, Some(level as f64));
    let off = a.hours.iter().find(|b| clock.hour(b.t - 1) == 4).unwrap();
    assert_eq!(off.v, None);
    assert_eq!(off.use_, 0.0);

    // Charge sessions match the simulation and run from ~15% to 100%.
    assert_eq!(a.charges.len(), sim.charges);
    assert!(a.charges.iter().all(|c| c.to == 100 && c.from <= 16 && !c.ongoing));
}

#[test]
fn health_tracks_wear_and_needs_three_complete_discharges() {
    let clock = tz();
    let mut sim = Sim::new(100.0, 6.0);
    sim.wear = 0.015;
    let mut now = START;
    let mut seen_ready = false;
    for day in 1..=90 {
        let next = START + day * 86_400;
        sim.run(now, next, &clock);
        now = next;
        let a = analysis::analyze(&sim.records, MOUSE, now, 14, Settings::default().cover_secs(), &clock);
        let h = analysis::health(&a);
        let complete = sim.cycle_rates.len();
        if h.pct.is_some() {
            assert!(a.cycles.len() >= 3);
            seen_ready = true;
        } else {
            assert!(complete < 4, "{complete} discharges but no health yet");
        }
    }
    assert!(seen_ready);
    let a = analysis::analyze(&sim.records, MOUSE, now, 14, Settings::default().cover_secs(), &clock);
    let h = analysis::health(&a);
    let truth: Vec<f64> = sim.cycle_rates.iter().map(|r| 100.0 / r).collect();
    assert_eq!(a.cycles.len(), truth.len(), "every complete discharge is a cycle");
    for (c, t) in a.cycles.iter().zip(&truth) {
        assert!((c.h - t).abs() / t < 0.08, "cycle {:.2} h vs true {t:.2} h", c.h);
    }
    let mean = |s: &[f64]| s.iter().sum::<f64>() / s.len() as f64;
    let want = (mean(&truth[truth.len() - 5..]) / mean(&truth[..5]) * 100.0).round() as i64;
    let pct = h.pct.unwrap() as i64;
    assert!((pct - want).abs() <= 3, "health {pct}% vs true {want}%");
    assert!(pct < 95, "wear should show, got {pct}%");
    let t80 = h.t80.expect("falling trend projects an 80% date");
    assert!(t80 > now);
}

#[test]
fn learning_until_a_day_of_discharge_is_logged() {
    let clock = tz();
    let mut sim = Sim::new(90.0, 6.0);
    let now = START + 14 * HOUR;
    sim.run(START + 8 * HOUR, now, &clock);
    let a = analysis::analyze(&sim.records, MOUSE, now, 14, Settings::default().cover_secs(), &clock);
    assert!(a.rates.is_none());
    // 09:00 to 14:00 minus the first five-minute poll: the mouse slept until 09:00.
    assert!((a.learned_hours - 4.58).abs() < 0.1, "{}", a.learned_hours);
    assert!(analysis::forecast(&a, 80, false, true, &clock).is_none());
    assert!(analysis::health(&a).pct.is_none());
}

#[test]
fn five_percent_steps_still_give_the_rate() {
    let clock = tz();
    let mut sim = Sim::new(100.0, 6.0);
    sim.step5 = true;
    let now = START + 14 * 86_400 + 11 * HOUR;
    sim.run(START, now, &clock);
    let a = analysis::analyze(&sim.records, MOUSE, now, 14, Settings::default().cover_secs(), &clock);
    let r = a.rates.unwrap();
    assert!((r.active - 6.0).abs() < 0.6, "active rate {}", r.active);
}

#[test]
fn unknown_time_is_not_counted_as_use() {
    // The app is closed for 3 days while the mouse is used elsewhere: the drop across the gap
    // must not inflate the rate.
    let clock = tz();
    let mut sim = Sim::new(100.0, 6.0);
    let mid = START + 10 * 86_400;
    sim.run(START, mid, &clock);
    let mut other = Sim::new(sim.level, 6.0);
    other.run(mid, mid + 3 * 86_400, &clock);
    sim.level = other.level.max(20.0);
    let now = mid + 6 * 86_400;
    sim.run(mid + 3 * 86_400, now, &clock);
    let a = analysis::analyze(&sim.records, MOUSE, now, 14, Settings::default().cover_secs(), &clock);
    let r = a.rates.unwrap();
    assert!((r.active - 6.0).abs() < 0.5, "active rate {}", r.active);
}

#[test]
fn other_mice_do_not_mix_into_history() {
    let clock = tz();
    let mut sim = Sim::new(100.0, 6.0);
    let now = START + 5 * 86_400;
    sim.run(START, now, &clock);
    let mut records = sim.records.clone();
    records.push(Record::new(now + 60, State::Discharging, Some(3), "Prime Mini Wireless"));
    let later = now + 3600;
    let a = analysis::analyze(&records, MOUSE, later, 14, Settings::default().cover_secs(), &clock);
    assert_ne!(a.last_level, Some(3));
    let b = analysis::analyze(&records, "Prime Mini Wireless", later, 14, Settings::default().cover_secs(), &clock);
    assert!(b.rates.is_none());
    assert_eq!(b.last_level, Some(3));
}

#[test]
fn snapshot_and_tooltip_for_each_status() {
    let clock = tz();
    let mut sim = Sim::new(100.0, 6.0);
    let now = START + 6 * 86_400 + 10 * HOUR;
    sim.run(START, now, &clock);
    let s = Settings::default();
    let reading = Live {
        status: Status::Reading,
        mouse: Some(MOUSE.into()),
        connection: Some(steelmouse_core::protocol::Connection::Wireless),
        level: Some(sim.reported()),
        charging: false,
        read_at: Some(now),
        checked_at: Some(now),
    };
    let snap = snapshot::build(&sim.records, &reading, &s, Autostart::default(), None, now, &clock);
    assert!(snap.forecast.is_some() && snap.learning.is_none());
    let tip = snapshot::tooltip(&snap, &clock);
    assert!(tip.starts_with("Aerox 5 Wireless · ") && tip.len() < 128, "{tip}");
    let json = serde_json::to_value(&snap).unwrap();
    assert_eq!(json["hours"].as_array().unwrap().len(), 720);
    assert!(json["hours"][719]["use"].is_number());
    assert_eq!(json["settings"]["low"], 20);

    let asleep = Live { status: Status::Asleep, level: None, ..reading.clone() };
    let snap = snapshot::build(&sim.records, &asleep, &s, Autostart::default(), None, now, &clock);
    assert_eq!(snap.level, sim.records.iter().rev().find_map(|r| r.level));
    assert!(snapshot::tooltip(&snap, &clock).contains("asleep · last reading"));

    let none = Live { status: Status::None, mouse: None, connection: None, level: None, ..reading };
    let snap = snapshot::build(&sim.records, &none, &s, Autostart::default(), Some(now - 5), now, &clock);
    assert_eq!(snapshot::tooltip(&snap, &clock), "SteelMouse · no mouse found");
    assert_eq!(snap.mouse.as_deref(), Some(MOUSE), "history stays attached to the last mouse");
    assert!(snap.forecast.is_none() && snap.paused_until.is_none());

    let empty = snapshot::build(&[], &Live::default(), &s, Autostart::default(), None, now, &clock);
    assert_eq!(snapshot::tooltip(&empty, &clock), "SteelMouse · looking for your mouse");
    assert!(empty.hours.iter().all(|b| b.v.is_none()));
}

#[test]
fn store_round_trip_feeds_the_same_analysis() {
    let clock = tz();
    let mut sim = Sim::new(100.0, 6.0);
    let now = START + 3 * 86_400;
    sim.run(START, now, &clock);
    let dir = std::env::temp_dir().join(format!("steelmouse-sim-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut store = Store::open(dir.join("readings.csv")).unwrap();
    for r in &sim.records {
        store.record(r.clone()).unwrap();
    }
    let reopened = Store::open(dir.join("readings.csv")).unwrap();
    assert_eq!(reopened.records(), &sim.records[..]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_mouse_that_never_sleeps_still_gets_the_daily_average() {
    // Some receivers answer for an idle mouse. Then every PC-on hour looks like use, the rate per
    // awake hour drops, and the forecast falls back to the average day instead of going wrong.
    let clock = tz();
    let mut sim = Sim::new(100.0, 6.0);
    let now = START + 14 * 86_400 + 10 * HOUR;
    sim.run(START, now, &clock);
    let awake: Vec<Record> = sim
        .records
        .iter()
        .map(|r| if r.state == State::Asleep { Record { state: State::Discharging, level: None, ..r.clone() } } else { r.clone() })
        .scan(None, |last: &mut Option<u8>, mut r| {
            if r.state == State::Discharging {
                r.level = r.level.or(*last);
            }
            *last = r.level.or(*last);
            Some(r)
        })
        .collect();
    let a = analysis::analyze(&awake, MOUSE, now, 14, Settings::default().cover_secs(), &clock);
    let r = a.rates.unwrap();
    let per_day = 6.0 * (3.0 + 20.0 / 60.0 + 5.0 * 0.75 + 3.0);
    assert!((r.wall * 24.0 - per_day).abs() / per_day < 0.1, "wall {:.1}/day vs {per_day:.1}", r.wall * 24.0);
}

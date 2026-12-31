//! Renders the flyout in every state to PNG for review, with simulated readings.
//!
//! `cargo test -p lastclick --test screens` checks that the simulated cases cover every state.
//! On a Mac, pass an output folder to also render them (both themes):
//! `cargo test -p lastclick --test screens --features gpui_platform/font-kit,gpui_platform/runtime_shaders,gpui_platform/test-support -- <folder>`.

use chrono::{FixedOffset, Timelike};
use lastclick::backend::View;
use lastclick::flyout::Tab;
use lastclick_core::analysis::Clock;
use lastclick_core::protocol::Connection;
use lastclick_core::settings::Settings;
use lastclick_core::snapshot::{self, Autostart, Live, Status};
use lastclick_core::store::{Record, State};

const MOUSE: &str = "Aerox 5 Wireless";
// Thu 2026-12-31 14:00 +07:00.
const NOW: i64 = 1_798_700_400;

fn tz() -> FixedOffset {
    FixedOffset::east_opt(7 * 3600).unwrap()
}

/// `days` of simulated use ending at `NOW`: awake in working hours, PC off at night,
/// charged at 40 points per hour from 15%. Returns the records and the final level.
fn simulate(days: i64, start_level: f64, rate: f64) -> (Vec<Record>, f64, bool) {
    let mut out: Vec<Record> = Vec::new();
    let mut level = start_level;
    let mut charging = false;
    let mut on_before = false;
    let mut t = NOW - days * 86_400;
    let mut wear = rate;
    let push = |out: &mut Vec<Record>, r: Record| {
        let keep = out.last().is_none_or(|l: &Record| l.state != r.state || l.level != r.level || r.t - l.t >= 1800);
        if keep {
            out.push(r);
        }
    };
    while t <= NOW {
        let l = tz().local(t);
        let (h, m) = (l.hour(), l.minute());
        let on = !(1..8).contains(&h);
        if !on {
            if on_before {
                push(&mut out, Record::new(t, State::Quit, None, ""));
            }
            on_before = false;
            t += 300;
            continue;
        }
        on_before = true;
        let awake_mins = match h {
            9..=11 | 20..=22 => 60,
            12 => 20,
            13..=17 => 45,
            _ => 0,
        };
        let awake = m < awake_mins;
        if charging {
            level = (level + 40.0 / 12.0).min(100.0);
            charging = level < 100.0;
        } else if awake {
            level -= wear / 12.0;
        }
        if !charging && level <= 15.0 && awake {
            charging = true;
            wear *= 1.01;
        }
        let state = if charging {
            State::Charging
        } else if awake {
            State::Discharging
        } else {
            State::Asleep
        };
        let lv = (state != State::Asleep).then_some(level.clamp(1.0, 100.0).ceil() as u8);
        push(&mut out, Record::new(t, state, lv, MOUSE));
        t += 300;
    }
    (out, level, charging)
}

fn view(records: &[Record], live: Live, settings: &Settings, light: bool, paused: Option<i64>) -> View {
    let snap = snapshot::build(records, &live, settings, Autostart { enabled: true, blocked: false }, paused, NOW, &tz());
    View { snap, light }
}

fn reading(level: f64, charging: bool) -> Live {
    Live {
        status: Status::Reading,
        mouse: Some(MOUSE.into()),
        connection: Some(Connection::Wireless),
        level: Some(level.clamp(1.0, 100.0).ceil() as u8),
        charging,
        read_at: Some(NOW - 180),
        checked_at: Some(NOW - 180),
    }
}

fn cases(light: bool) -> Vec<(String, View, Tab)> {
    let s = Settings::default();
    let mut out = Vec::new();
    // Drain rates are picked so the month ends mid-discharge at a typical and at a low level.
    let ending = |lo: f64, hi: f64| {
        (30..=60)
            .map(|tenths| simulate(30, 90.0, tenths as f64 / 10.0))
            .find(|(_, lv, ch)| !ch && (lo..=hi).contains(lv))
            .expect("a drain rate that ends in range")
    };
    let (rec, lv, ch) = ending(55.0, 70.0);
    let normal = view(&rec, reading(lv, ch), &s, light, None);
    for tab in [Tab::Now, Tab::History, Tab::Health, Tab::Settings] {
        out.push((format!("normal-{tab:?}"), normal.clone(), tab));
    }
    let (rec_low, lv_low, _) = ending(15.5, 19.0);
    out.push(("low-Now".into(), view(&rec_low, reading(lv_low, false), &s, light, Some(NOW + 2400)), Tab::Now));
    // Charging: plugged in 30 minutes ago.
    let mut rec_c: Vec<Record> = rec.iter().filter(|r| r.t < NOW - 1800).cloned().collect();
    let from = rec_c.iter().rev().find_map(|r| r.level).unwrap_or(40) as f64;
    for k in 0..=6 {
        let l = (from + k as f64 * 40.0 / 12.0).min(100.0);
        rec_c.push(Record::new(NOW - 1800 + k * 300, State::Charging, Some(l.ceil() as u8), MOUSE));
    }
    let lv_c = rec_c.last().and_then(|r| r.level).unwrap_or(60) as f64;
    out.push(("charging-Now".into(), view(&rec_c, reading(lv_c, true), &s, light, None), Tab::Now));
    let asleep = Live { status: Status::Asleep, read_at: None, level: None, ..reading(lv, false) };
    out.push(("asleep-Now".into(), view(&rec, asleep, &s, light, None), Tab::Now));
    let (rec_l, lv_l, _) = simulate(1, 96.0, 4.2);
    let short: Vec<Record> = rec_l.into_iter().filter(|r| r.t > NOW - 5 * 3600).collect();
    out.push(("learning-Now".into(), view(&short, reading(lv_l, false), &s, light, None), Tab::Now));
    out.push(("learning-Health".into(), view(&short, reading(lv_l, false), &s, light, None), Tab::Health));
    // Found but never read: a receiver whose mouse sleeps, and a Bluetooth mouse.
    let asleep_new = Live { status: Status::Asleep, read_at: None, level: None, checked_at: Some(NOW), ..reading(50.0, false) };
    out.push(("asleep-new-Now".into(), view(&[], asleep_new, &s, light, None), Tab::Now));
    let ble = Live { connection: Some(Connection::Bluetooth), ..reading(lv, false) };
    out.push(("bluetooth-Now".into(), view(&rec, ble, &s, light, None), Tab::Now));
    let none = Live { status: Status::None, checked_at: Some(NOW), ..Live::default() };
    out.push(("none-Now".into(), view(&[], none, &s, light, None), Tab::Now));
    out
}

fn cases_cover_every_state() {
    let c = cases(false);
    let status: Vec<_> = c.iter().map(|(_, v, _)| v.snap.status).collect();
    for s in [Status::Reading, Status::Asleep, Status::None] {
        assert!(status.contains(&s), "{s:?} missing");
    }
    let normal = &c[0].1.snap;
    assert!(normal.forecast.as_ref().is_some_and(|f| f.len() > 1), "normal case has a forecast");
    assert!(normal.health.pct.is_some(), "30 simulated days give a health estimate");
    assert!(c.iter().any(|(_, v, _)| v.snap.charging), "a charging case");
    assert!(c.iter().any(|(_, v, _)| v.snap.learning.is_some()), "a learning case");
    assert!(c.iter().any(|(_, v, _)| v.snap.status == Status::Asleep && v.snap.level.is_none()), "an asleep mouse never read");
    assert!(c.iter().any(|(_, v, _)| v.snap.connection == Some(Connection::Bluetooth)), "a Bluetooth case");
}

#[cfg(target_os = "macos")]
mod render {
    use super::*;
    use gpui::{AppContext, VisualTestAppContext, px, size};
    use lastclick::backend::{Backend, Exported};
    use lastclick::flyout::{Flyout, HEIGHT, WIDTH};
    use lastclick::icon;
    use lastclick::service::tray_spec;
    use lastclick_core::settings::TrayStyle;
    use std::sync::{Arc, Mutex};

    struct Fake {
        view: Mutex<View>,
    }

    impl Backend for Fake {
        fn view(&self) -> View {
            self.view.lock().unwrap().clone()
        }
        fn refresh(&self) -> View {
            self.view()
        }
        fn save_settings(&self, settings: Settings) -> View {
            let mut v = self.view.lock().unwrap();
            v.snap.settings = settings.sanitized();
            v.clone()
        }
        fn set_autostart(&self, _on: bool) -> Result<View, String> {
            Ok(self.view())
        }
        fn open_startup_settings(&self) {}
        fn test_notification(&self) {}
        fn export_history(&self) -> Result<Exported, String> {
            Ok(Exported { path: "lastclick-history.csv".into(), rows: 1234 })
        }
        fn reset_history(&self) -> Result<View, String> {
            Ok(self.view())
        }
        fn resume_notifications(&self) -> View {
            self.view()
        }
        fn analyze(&self) -> Result<String, String> {
            Ok("diagnostic.json".into())
        }
        fn tray_preview(&self, style: TrayStyle) -> Vec<Vec<u8>> {
            let v = self.view();
            let spec = icon::Spec { style, ..tray_spec(&v.snap.settings, &v) };
            [16, 20, 24, 32].iter().map(|&s| icon::render(&spec, s, None).encode_png().unwrap()).collect()
        }
        fn close_flyout(&self) {}
    }

    pub fn render(dir: &std::path::Path) {
        std::fs::create_dir_all(dir).unwrap();
        let mut cx = VisualTestAppContext::new(gpui_platform::current_platform(false));
        cx.update(lastclick::flyout::bind_keys);
        let mut failures = Vec::new();
        let mut count = 0;
        for light in [false, true] {
            for (name, v, tab) in cases(light) {
                let backend: Arc<dyn Backend> = Arc::new(Fake { view: Mutex::new(v.clone()) });
                let win = cx
                    .open_offscreen_window(size(px(WIDTH), px(HEIGHT)), |_, cx| {
                        cx.new(|cx| Flyout::new(backend, v, tab, Box::new(tz()), true, cx))
                    })
                    .unwrap();
                cx.run_until_parked();
                // A second frame picks up the tray preview, which loads off the UI thread.
                let _ = win.update(&mut cx, |_, w, _| w.refresh());
                cx.run_until_parked();
                let theme = if light { "light" } else { "dark" };
                match cx.capture_screenshot(win.into()) {
                    Ok(img) => {
                        img.save(dir.join(format!("{name}-{theme}.png"))).unwrap();
                        count += 1;
                    }
                    Err(e) => failures.push(format!("{name}-{theme}: {e}")),
                }
                let _ = win.update(&mut cx, |_, w, _| w.remove_window());
                cx.run_until_parked();
            }
        }
        assert!(failures.is_empty(), "{failures:?}");
        println!("screens: {count} images in {}", dir.display());
    }
}

fn main() {
    cases_cover_every_state();
    println!("screens: cases cover every state");
    let dir = std::env::args().skip(1).find(|a| !a.starts_with('-'));
    match dir {
        #[cfg(target_os = "macos")]
        Some(d) => render::render(std::path::Path::new(&d)),
        #[cfg(not(target_os = "macos"))]
        Some(_) => println!("screens: rendering runs on macOS only"),
        None => {}
    }
}

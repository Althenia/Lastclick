#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod icon;
mod platform;

use ab_glyph::FontVec;
use chrono::Local;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use steelmouse_core::alerts::{Action, AlertState, Input, Notice};
use steelmouse_core::reader::{Poll, Reader};
use steelmouse_core::settings::{Settings, TrayStyle};
use steelmouse_core::snapshot::{self, Live, Snapshot, Status};
use steelmouse_core::store::{Record, State, Store};
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::window::Color;
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, RunEvent, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent, Wry,
};

const TRAY: &str = "main";
const FLYOUT: &str = "flyout";
const WIDTH: f64 = 388.0;
/// A click on the tray icon that closed the flyout (by taking focus) must not reopen it.
const REOPEN_GUARD: Duration = Duration::from_millis(300);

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

#[derive(Default)]
struct Fly {
    closed_at: Option<Instant>,
    anchor: Option<PhysicalPosition<f64>>,
}

struct Shared {
    core: Mutex<Core>,
    poll: Mutex<mpsc::Sender<Cmd>>,
    fly: Mutex<Fly>,
    pause: Mutex<Option<CheckMenuItem<Wry>>>,
}

/// What the flyout renders: the snapshot plus display facts only the shell knows.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct View {
    #[serde(flatten)]
    snap: Snapshot,
    light: bool,
    version: &'static str,
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Core {
    fn view(&self, now: i64) -> View {
        let snap =
            snapshot::build(self.store.records(), &self.live, &self.settings, platform::autostart(), self.alerts.paused_until, now, &Local);
        View { snap, light: platform::light_taskbar(), version: env!("CARGO_PKG_VERSION") }
    }

    fn save_settings(&self) {
        let _ = self.settings.save(&self.dir.join("settings.json"));
    }

    fn save_alerts(&self) {
        if let Ok(json) = serde_json::to_vec(&self.alerts) {
            let _ = std::fs::write(self.dir.join("alerts.json"), json);
        }
    }

    fn tray_spec(&self, v: &View) -> icon::Spec {
        let s = &v.snap;
        let look = match (s.status, s.level) {
            (Status::None, _) | (_, None) => icon::Look::NoMouse,
            (status, Some(level)) => icon::Look::Level { level, charging: s.charging, asleep: status != Status::Reading },
        };
        icon::Spec {
            style: self.settings.tray_style,
            look,
            low: self.settings.low,
            critical: self.settings.critical,
            color: self.settings.color_by_level,
            light_taskbar: v.light,
        }
    }
}

fn shared(app: &AppHandle) -> &Shared {
    app.state::<Shared>().inner()
}

/// Push the current state to the tray and, if open, the flyout.
fn publish(app: &AppHandle, view: &View) {
    let sh = shared(app);
    let (spec, font_icon) = {
        let core = lock(&sh.core);
        let spec = core.tray_spec(view);
        let size = platform::small_icon_size();
        let pm = icon::render(&spec, size, core.font.as_ref());
        (spec, (icon::rgba(&pm), size))
    };
    let _ = spec;
    if let Some(tray) = app.tray_by_id(TRAY) {
        let (rgba, size) = font_icon;
        let _ = tray.set_icon(Some(Image::new_owned(rgba, size, size)));
        let _ = tray.set_tooltip(Some(snapshot::tooltip(&view.snap, &Local)));
    }
    if let Some(item) = lock(&sh.pause).as_ref() {
        let _ = item.set_checked(view.snap.paused_until.is_some());
    }
    let _ = app.emit_to(FLYOUT, "snapshot", view);
}

fn refresh_all(app: &AppHandle) -> View {
    let view = lock(&shared(app).core).view(now());
    publish(app, &view);
    view
}

fn show_notice(app: &AppHandle, n: &Notice, sound: bool) {
    let handle = app.clone();
    let result = platform::notify(n, sound, move |action| {
        let app = handle.clone();
        let _ = handle.run_on_main_thread(move || match action {
            Action::Snooze => {
                let sh = shared(&app);
                let mut core = lock(&sh.core);
                core.alerts.snooze(now());
                core.save_alerts();
            }
            Action::Open => open_flyout(&app, Some("now"), None),
            Action::Dismiss => {}
        });
    });
    if let Err(e) = result {
        eprintln!("notification failed: {e}");
    }
}

fn on_poll(app: &AppHandle, poll: Poll) {
    let t = now();
    let sh = shared(app);
    let (view, notices, sound) = {
        let mut guard = lock(&sh.core);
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
        (view, notices, core.settings.sound)
    };
    publish(app, &view);
    for n in &notices {
        show_notice(app, n, sound);
    }
}

fn poll_loop(app: AppHandle, rx: mpsc::Receiver<Cmd>) {
    let mut reader = Reader::new();
    let mut waiting: Vec<mpsc::Sender<()>> = Vec::new();
    loop {
        let poll = reader.poll();
        on_poll(&app, poll);
        for w in waiting.drain(..) {
            let _ = w.send(());
        }
        let minutes = lock(&shared(&app).core).settings.poll_minutes as u64;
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

// ---- Flyout window -------------------------------------------------------------------------

fn place(win: &WebviewWindow, anchor: Option<PhysicalPosition<f64>>) {
    let monitor = anchor.and_then(|p| win.monitor_from_point(p.x, p.y).ok().flatten()).or_else(|| win.primary_monitor().ok().flatten());
    let (Some(m), Ok(size), Ok(sf)) = (monitor, win.outer_size(), win.scale_factor()) else { return };
    let wa = m.work_area();
    let (mx, my) = (m.position().x, m.position().y);
    let margin = (12.0 * sf) as i32;
    let (w, h) = (size.width as i32, size.height as i32);
    let right = wa.position.x + wa.size.width as i32 - w - margin;
    let bottom = wa.position.y + wa.size.height as i32 - h - margin;
    let (x, y) = if wa.position.y > my {
        (right, wa.position.y + margin) // taskbar at the top
    } else if wa.position.x > mx {
        (wa.position.x + margin, bottom) // taskbar on the left
    } else {
        (right, bottom)
    };
    let _ = win.set_position(PhysicalPosition::new(x, y));
}

fn open_flyout(app: &AppHandle, tab: Option<&str>, anchor: Option<PhysicalPosition<f64>>) {
    if let Some(win) = app.get_webview_window(FLYOUT) {
        if let Some(tab) = tab {
            let _ = win.emit("tab", tab);
        }
        let _ = win.show();
        let _ = win.set_focus();
        return;
    }
    let sh = shared(app);
    lock(&sh.fly).anchor = anchor;
    let light = platform::light_taskbar();
    let bg = if light { Color(250, 250, 252, 255) } else { Color(31, 32, 40, 255) };
    let tab = tab.unwrap_or("now");
    let built = WebviewWindowBuilder::new(app, FLYOUT, WebviewUrl::App("index.html".into()))
        .title("SteelMouse")
        .inner_size(WIDTH, 560.0)
        .decorations(false)
        .resizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .shadow(true)
        .visible(false)
        .focused(false)
        .background_color(bg)
        .initialization_script(format!("window.__SM_TAB = {};", serde_json::to_string(tab).unwrap_or_default()))
        .build();
    let win = match built {
        Ok(w) => w,
        Err(e) => {
            eprintln!("could not open the flyout: {e}");
            return;
        }
    };
    place(&win, anchor);
    let handle = app.clone();
    let seen_focus = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    win.on_window_event(move |ev| match ev {
        WindowEvent::Focused(true) => seen_focus.store(true, std::sync::atomic::Ordering::Relaxed),
        WindowEvent::Focused(false) if seen_focus.load(std::sync::atomic::Ordering::Relaxed) => close_flyout(&handle),
        _ => {}
    });
    // Show even if the page never reports its height.
    let handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1500));
        let _ = handle.clone().run_on_main_thread(move || {
            if let Some(w) = handle.get_webview_window(FLYOUT)
                && !w.is_visible().unwrap_or(true)
            {
                let _ = w.show();
                let _ = w.set_focus();
            }
        });
    });
}

/// The webview is destroyed, not hidden: an idle tray app should not keep a browser alive.
fn close_flyout(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(FLYOUT) {
        lock(&shared(app).fly).closed_at = Some(Instant::now());
        let _ = win.destroy();
    }
}

fn toggle_flyout(app: &AppHandle, anchor: PhysicalPosition<f64>) {
    if app.get_webview_window(FLYOUT).is_some() {
        close_flyout(app);
        return;
    }
    let recently = lock(&shared(app).fly).closed_at.is_some_and(|t| t.elapsed() < REOPEN_GUARD);
    if !recently {
        open_flyout(app, None, Some(anchor));
    }
}

// ---- Commands ------------------------------------------------------------------------------

#[tauri::command]
fn snapshot(app: AppHandle) -> View {
    lock(&shared(&app).core).view(now())
}

#[tauri::command(async)]
fn refresh(app: AppHandle) -> View {
    let (tx, rx) = mpsc::channel();
    let sent = lock(&shared(&app).poll).send(Cmd::Refresh(tx)).is_ok();
    if sent {
        let _ = rx.recv_timeout(Duration::from_secs(10));
    }
    lock(&shared(&app).core).view(now())
}

#[tauri::command]
fn save_settings(app: AppHandle, settings: Settings) -> View {
    let sh = shared(&app);
    let interval_changed = {
        let mut core = lock(&sh.core);
        let new = settings.sanitized();
        let changed = new.poll_minutes != core.settings.poll_minutes;
        core.settings = new;
        core.save_settings();
        changed
    };
    if interval_changed {
        let _ = lock(&sh.poll).send(Cmd::Wake);
    }
    refresh_all(&app)
}

#[tauri::command]
fn set_autostart(app: AppHandle, enabled: bool) -> Result<View, String> {
    platform::set_autostart(enabled).map_err(|e| e.to_string())?;
    Ok(refresh_all(&app))
}

#[tauri::command]
fn open_startup_settings() {
    platform::open_startup_settings();
}

#[tauri::command]
fn test_notification(app: AppHandle) {
    let (notice, sound) = {
        let core = lock(&shared(&app).core);
        let view = core.view(now());
        let n = core.alerts.test_notice(&core.settings, view.snap.mouse.as_deref(), view.snap.forecast.as_deref(), now(), &Local);
        (n, core.settings.sound)
    };
    show_notice(&app, &notice, sound);
}

#[derive(Serialize)]
struct Exported {
    path: String,
    rows: usize,
}

#[tauri::command(async)]
fn export_history(app: AppHandle) -> Result<Exported, String> {
    let dir = app.path().download_dir().map_err(|e| e.to_string())?;
    let stem = format!("steelmouse-history-{}", Local::now().format("%Y-%m-%d"));
    let mut path = dir.join(format!("{stem}.csv"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{stem}-{n}.csv"));
        n += 1;
    }
    let rows = lock(&shared(&app).core).store.export_csv(&path).map_err(|e| e.to_string())?;
    platform::reveal(&path);
    Ok(Exported { path: path.display().to_string(), rows })
}

#[tauri::command]
fn reset_history(app: AppHandle) -> Result<View, String> {
    {
        let mut core = lock(&shared(&app).core);
        core.store.reset().map_err(|e| e.to_string())?;
        core.alerts = AlertState { paused_until: core.alerts.paused_until, ..AlertState::default() };
        core.save_alerts();
    }
    Ok(refresh_all(&app))
}

#[tauri::command]
fn resume_notifications(app: AppHandle) -> View {
    {
        let mut core = lock(&shared(&app).core);
        core.alerts.paused_until = None;
        core.save_alerts();
    }
    refresh_all(&app)
}

#[tauri::command(async)]
fn analyze(app: AppHandle) -> Result<String, String> {
    let (tx, rx) = mpsc::channel();
    lock(&shared(&app).poll).send(Cmd::Diagnose(tx)).map_err(|e| e.to_string())?;
    let mut report = rx.recv_timeout(Duration::from_secs(60)).map_err(|_| "The scan did not finish in time.".to_string())?;
    report["app_version"] = env!("CARGO_PKG_VERSION").into();
    report["created_utc"] = chrono::Utc::now().to_rfc3339().into();
    let dir = lock(&shared(&app).core).dir.join("diagnostics");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("diagnostic-{}.json", Local::now().format("%Y%m%d-%H%M%S")));
    std::fs::write(&path, serde_json::to_vec_pretty(&report).unwrap_or_default()).map_err(|e| e.to_string())?;
    platform::reveal(&path);
    Ok(path.display().to_string())
}

/// PNG data URLs of the real tray icon at 100, 125, 150 and 200% scaling.
#[tauri::command]
fn tray_preview(app: AppHandle, style: TrayStyle) -> Vec<String> {
    let core = lock(&shared(&app).core);
    let view = core.view(now());
    let spec = icon::Spec { style, ..core.tray_spec(&view) };
    [16, 20, 24, 32]
        .iter()
        .map(|&size| {
            let png = icon::render(&spec, size, core.font.as_ref()).encode_png().unwrap_or_default();
            format!("data:image/png;base64,{}", base64(&png))
        })
        .collect()
}

/// Size the flyout to its content (CSS px), anchor it, then show it.
#[tauri::command]
fn fit(app: AppHandle, window: WebviewWindow, height: f64) {
    let (Ok(sf), Ok(Some(m))) = (window.scale_factor(), window.current_monitor()) else { return };
    let max = m.work_area().size.height as f64 / sf - 24.0;
    let _ = window.set_size(LogicalSize::new(WIDTH, height.clamp(200.0, max.max(200.0))));
    let anchor = lock(&shared(&app).fly).anchor;
    place(&window, anchor);
    if !window.is_visible().unwrap_or(false) {
        let _ = window.show();
        let _ = window.set_focus();
    }
}

#[tauri::command]
fn hide(app: AppHandle) {
    close_flyout(&app);
}

fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

// ---- Startup -------------------------------------------------------------------------------

fn data_dir(app: &AppHandle) -> PathBuf {
    app.path().app_local_data_dir().unwrap_or_else(|_| std::env::temp_dir().join("SteelMouse"))
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open SteelMouse", true, None::<&str>)?;
    let refresh = MenuItem::with_id(app, "refresh", "Refresh now", true, None::<&str>)?;
    let pause = CheckMenuItem::with_id(app, "pause", "Pause notifications for 1 hour", true, false, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "Settings", true, None::<&str>)?;
    let diagnose = MenuItem::with_id(app, "analyze", "Analyze or report a mouse…", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit SteelMouse", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &refresh, &pause, &settings, &sep, &diagnose, &quit])?;
    *lock(&shared(app).pause) = Some(pause);

    let first = icon::render(
        &icon::Spec {
            style: TrayStyle::Mouse,
            look: icon::Look::NoMouse,
            low: 20,
            critical: 10,
            color: true,
            light_taskbar: platform::light_taskbar(),
        },
        platform::small_icon_size(),
        None,
    );
    let size = first.width();
    TrayIconBuilder::with_id(TRAY)
        .icon(Image::new_owned(icon::rgba(&first), size, size))
        .tooltip("SteelMouse")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, ev| match ev.id().as_ref() {
            "open" => open_flyout(app, Some("now"), None),
            "settings" => open_flyout(app, Some("settings"), None),
            "refresh" => {
                let _ = lock(&shared(app).poll).send(Cmd::Wake);
            }
            "pause" => {
                {
                    let mut core = lock(&shared(app).core);
                    core.alerts.toggle_pause(now());
                    core.save_alerts();
                }
                refresh_all(app);
            }
            "analyze" => {
                let app = app.clone();
                std::thread::spawn(move || {
                    if let Err(e) = analyze(app.clone()) {
                        eprintln!("diagnostic failed: {e}");
                    }
                });
            }
            "quit" => {
                record_quit(app);
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, ev| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, rect, .. } = ev {
                let p = rect.position.to_physical::<f64>(1.0);
                toggle_flyout(tray.app_handle(), p);
            }
        })
        .build(app)?;
    Ok(())
}

fn record_quit(app: &AppHandle) {
    if let Some(sh) = app.try_state::<Shared>() {
        let mut core = lock(&sh.core);
        let _ = core.store.record(Record::new(now(), State::Quit, None, ""));
    }
}

fn main() {
    let autostarted = std::env::args().any(|a| a == platform::AUTOSTART_ARG);
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| open_flyout(app, Some("now"), None)))
        .invoke_handler(tauri::generate_handler![
            snapshot,
            refresh,
            save_settings,
            set_autostart,
            open_startup_settings,
            test_notification,
            export_history,
            reset_history,
            resume_notifications,
            analyze,
            tray_preview,
            fit,
            hide
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            let dir = data_dir(&handle);
            std::fs::create_dir_all(&dir)?;
            let first_run = Settings::load(&dir.join("settings.json")).is_none();
            let settings = Settings::load(&dir.join("settings.json")).unwrap_or_default();
            let alerts = std::fs::read(dir.join("alerts.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
            let store = Store::open(dir.join("readings.csv"))?;
            let (tx, rx) = mpsc::channel();
            let core = Core { store, settings, alerts, live: Live::default(), dir, font: icon::load_font() };
            if first_run {
                core.save_settings();
                let _ = platform::set_autostart(true);
            } else {
                platform::repair_autostart();
            }
            let open_now = !autostarted || !core.settings.start_in_tray;
            app.manage(Shared { core: Mutex::new(core), poll: Mutex::new(tx), fly: Mutex::new(Fly::default()), pause: Mutex::new(None) });
            build_tray(&handle)?;
            refresh_all(&handle);
            let poller = handle.clone();
            std::thread::Builder::new().name("poll".into()).spawn(move || poll_loop(poller, rx))?;
            if open_now {
                open_flyout(&handle, Some("now"), None);
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("SteelMouse failed to start")
        .run(|app, event| match event {
            // Closing the flyout must not end a tray app.
            RunEvent::ExitRequested { api, code: None, .. } => api.prevent_exit(),
            RunEvent::Exit => record_quit(app),
            _ => {}
        });
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_matches_rfc4648() {
        assert_eq!(super::base64(b""), "");
        assert_eq!(super::base64(b"f"), "Zg==");
        assert_eq!(super::base64(b"fo"), "Zm8=");
        assert_eq!(super::base64(b"foo"), "Zm9v");
        assert_eq!(super::base64(b"foobar"), "Zm9vYmFy");
    }
}

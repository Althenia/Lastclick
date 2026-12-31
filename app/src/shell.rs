//! Process startup, the tray icon and the flyout window.

use crate::backend::{Backend, View};
use crate::flyout::{self, Flyout, HEIGHT, Tab, WIDTH};
use crate::platform;
use crate::service::{self, Service, Ui};
use gpui::{
    App, AppContext, Bounds, DisplayId, Global, Pixels, Point, QuitMode, WindowBounds, WindowHandle, WindowKind, WindowOptions, point, px,
    size,
};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A click on the tray icon that closed the flyout (by taking focus) must not reopen it.
const REOPEN_GUARD: Duration = Duration::from_millis(300);
const MARGIN: f32 = 12.0;

struct Shell {
    service: &'static Service,
    view: View,
    flyout: Option<WindowHandle<Flyout>>,
    opening: bool,
    closed_at: Option<Instant>,
    #[cfg(windows)]
    tray: Option<tray::Tray>,
}

impl Global for Shell {}

pub fn run() {
    let (tx, rx) = async_channel::unbounded::<Ui>();
    let opener = tx.clone();
    if !platform::single_instance(move || {
        let _ = opener.try_send(Ui::Open("now"));
    }) {
        return;
    }
    platform::register_app_id();
    let autostarted = std::env::args().any(|a| a == platform::AUTOSTART_ARG);
    let started = match Service::start(service::data_dir(), tx.clone()) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Lastclick could not open its data folder: {e}");
            std::process::exit(1);
        }
    };
    let open_now = started.first_run || !autostarted || !started.start_in_tray;
    let service = started.service;

    gpui_platform::application().run(move |cx: &mut App| {
        // Closing the flyout must not end a tray app. Without a tray (development on a Mac),
        // closing the window quits.
        cx.set_quit_mode(if cfg!(windows) { QuitMode::Explicit } else { QuitMode::LastWindowClosed });
        flyout::bind_keys(cx);
        cx.set_global(Shell {
            service,
            view: (&service).view(),
            flyout: None,
            opening: false,
            closed_at: None,
            #[cfg(windows)]
            tray: tray::Tray::new(tx.clone()),
        });
        cx.on_app_quit(move |cx| {
            service.record_quit();
            // Remove the icon now rather than leave a ghost in the tray until the mouse passes over it.
            #[cfg(windows)]
            {
                cx.global_mut::<Shell>().tray = None;
            }
            #[cfg(not(windows))]
            let _ = cx;
            async {}
        })
        .detach();
        cx.spawn(async move |cx| {
            while let Ok(msg) = rx.recv().await {
                cx.update(|cx| handle(msg, cx));
            }
        })
        .detach();
        if open_now {
            open(Tab::Now, None, cx);
        }
    });
}

fn handle(msg: Ui, cx: &mut App) {
    match msg {
        Ui::Changed(tray, view) => {
            #[cfg(windows)]
            if let Some(t) = &cx.global::<Shell>().tray {
                t.update(&tray, view.snap.paused_until.is_some());
            }
            #[cfg(not(windows))]
            let _ = tray;
            let view = *view;
            cx.global_mut::<Shell>().view = view.clone();
            if let Some(h) = cx.global::<Shell>().flyout {
                let _ = h.update(cx, |f, _, cx| f.set_view(view, cx));
            }
        }
        Ui::Open(tab) => open(Tab::parse(tab), None, cx),
        Ui::Close => close(cx),
        Ui::TrayClick { x, y, w, h } => {
            let sh = cx.global::<Shell>();
            if sh.flyout.is_some() {
                close(cx);
            } else if !sh.closed_at.is_some_and(|t| t.elapsed() < REOPEN_GUARD) {
                open(Tab::Now, Some((x, y, w, h)), cx);
            }
        }
        Ui::Menu(id) => {
            let service = cx.global::<Shell>().service;
            match id.as_str() {
                "open" => open(Tab::Now, None, cx),
                "settings" => open(Tab::Settings, None, cx),
                "refresh" => service.wake(),
                "pause" => service.toggle_pause(),
                "analyze" => {
                    std::thread::spawn(move || {
                        if let Err(e) = (&service).analyze() {
                            eprintln!("diagnostic failed: {e}");
                        }
                    });
                }
                "quit" => cx.quit(),
                _ => {}
            }
        }
    }
}

/// Where the flyout goes: above the tray on the display holding the icon, inside its work area.
/// `anchor` is the tray icon rectangle in physical pixels; without one the primary display is used.
fn placement(anchor: Option<(f64, f64, f64, f64)>, cx: &App) -> Option<(DisplayId, Bounds<Pixels>)> {
    let display = anchor
        .and_then(|(x, y, w, h)| {
            let (cx_, cy) = (x + w / 2.0, y + h / 2.0);
            let scale = platform::scale_at(cx_ as i32, cy as i32) as f64;
            let p: Point<Pixels> = point(px((cx_ / scale) as f32), px((cy / scale) as f32));
            cx.displays().into_iter().find(|d| d.bounds().contains(&p))
        })
        .or_else(|| cx.primary_display())?;
    let full = display.bounds();
    let wa = display.visible_bounds();
    let height = HEIGHT.min(f32::from(wa.size.height) - 2.0 * MARGIN).max(320.0);
    let right = f32::from(wa.origin.x + wa.size.width) - WIDTH - MARGIN;
    let bottom = f32::from(wa.origin.y + wa.size.height) - height - MARGIN;
    let (x, y) = if wa.origin.y > full.origin.y {
        (right, f32::from(wa.origin.y) + MARGIN) // taskbar at the top
    } else if wa.origin.x > full.origin.x {
        (f32::from(wa.origin.x) + MARGIN, bottom) // taskbar on the left
    } else {
        (right, bottom)
    };
    Some((display.id(), Bounds { origin: point(px(x), px(y)), size: size(px(WIDTH), px(height)) }))
}

fn open(tab: Tab, anchor: Option<(f64, f64, f64, f64)>, cx: &mut App) {
    if let Some(h) = cx.global::<Shell>().flyout {
        let _ = h.update(cx, |f, window, cx| {
            f.set_tab(tab, cx);
            window.activate_window();
        });
        return;
    }
    if cx.global::<Shell>().opening {
        return;
    }
    let Some((display, bounds)) = placement(anchor, cx) else { return };
    let sh = cx.global_mut::<Shell>();
    sh.opening = true;
    let backend: Arc<dyn Backend> = Arc::new(sh.service);
    let view = sh.view.clone();
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: true,
        show: true,
        kind: if cfg!(windows) { WindowKind::PopUp } else { WindowKind::Normal },
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        display_id: Some(display),
        app_id: Some("com.althenia.lastclick".into()),
        ..Default::default()
    };
    let task = cx.open_window(options, move |window, cx| {
        let flyout = cx.new(|cx| {
            // Close when focus moves elsewhere, but only after the window has had it once.
            let mut seen = false;
            cx.observe_window_activation(window, move |me: &mut Flyout, window, _| {
                if window.is_window_active() {
                    seen = true;
                } else if seen {
                    me.close();
                }
            })
            .detach();
            Flyout::new(backend, view, tab, Box::new(chrono::Local), false, cx)
        });
        let focus = flyout.read(cx).focus_handle().clone();
        window.focus(&focus, cx);
        platform::round_corners(window);
        flyout
    });
    cx.spawn(async move |cx| {
        let handle = task.await;
        cx.update(|cx| {
            let sh = cx.global_mut::<Shell>();
            sh.opening = false;
            match handle {
                Ok(h) => sh.flyout = Some(h),
                Err(e) => eprintln!("could not open the flyout: {e}"),
            }
        });
    })
    .detach();
}

/// The window is destroyed, not hidden: an idle tray app keeps no renderer alive.
fn close(cx: &mut App) {
    let sh = cx.global_mut::<Shell>();
    let Some(h) = sh.flyout.take() else { return };
    sh.closed_at = Some(Instant::now());
    let _ = h.update(cx, |_, window, _| window.remove_window());
}

#[cfg(windows)]
mod tray {
    use crate::icon;
    use crate::service::{Tray as Rendered, Ui};
    use lastclick_core::settings::TrayStyle;
    use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

    pub struct Tray {
        icon: TrayIcon,
        pause: CheckMenuItem,
    }

    impl Tray {
        pub fn new(ui: async_channel::Sender<Ui>) -> Option<Tray> {
            let open = MenuItem::with_id("open", "Open Lastclick", true, None);
            let refresh = MenuItem::with_id("refresh", "Refresh now", true, None);
            let pause = CheckMenuItem::with_id("pause", "Pause notifications for 1 hour", true, false, None);
            let settings = MenuItem::with_id("settings", "Settings", true, None);
            let analyze = MenuItem::with_id("analyze", "Analyze or report a mouse…", true, None);
            let quit = MenuItem::with_id("quit", "Quit Lastclick", true, None);
            let menu = Menu::new();
            let sep = PredefinedMenuItem::separator();
            if let Err(e) = menu.append_items(&[&open, &refresh, &pause, &settings, &sep, &analyze, &quit]) {
                eprintln!("tray menu failed: {e}");
            }
            let size = crate::platform::small_icon_size();
            let first = icon::render(
                &icon::Spec {
                    style: TrayStyle::Mouse,
                    look: icon::Look::NoMouse,
                    low: 20,
                    critical: 10,
                    color: true,
                    light_taskbar: crate::platform::light_taskbar(),
                },
                size,
                None,
            );
            let menu_ui = ui.clone();
            MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
                let _ = menu_ui.try_send(Ui::Menu(e.id().0.clone()));
            })));
            TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
                if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, rect, .. } = e {
                    let _ = ui.try_send(Ui::TrayClick {
                        x: rect.position.x,
                        y: rect.position.y,
                        w: rect.size.width as f64,
                        h: rect.size.height as f64,
                    });
                }
            }));
            let built = TrayIconBuilder::new()
                .with_id("main")
                .with_icon(Icon::from_rgba(icon::rgba(&first), size, size).ok()?)
                .with_tooltip("Lastclick")
                .with_menu(Box::new(menu))
                .with_menu_on_left_click(false)
                .build();
            match built {
                Ok(icon) => Some(Tray { icon, pause }),
                Err(e) => {
                    eprintln!("could not create the tray icon: {e}");
                    None
                }
            }
        }

        pub fn update(&self, t: &Rendered, paused: bool) {
            if let Ok(i) = Icon::from_rgba(t.rgba.clone(), t.size, t.size) {
                let _ = self.icon.set_icon(Some(i));
            }
            let _ = self.icon.set_tooltip(Some(&t.tooltip));
            self.pause.set_checked(paused);
        }
    }
}

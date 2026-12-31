//! Windows integration: startup entry, notifications, taskbar theme, DPI and full-screen state.
//! Lastclick ships for Windows only; the non-Windows stubs exist so the shared code can be
//! compiled and unit-tested on a development Mac.

use lastclick_core::alerts::{Action, Notice};
use lastclick_core::snapshot::Autostart;

#[cfg(windows)]
const APP_ID: &str = "com.althenia.lastclick";
#[cfg(windows)]
const RUN_VALUE: &str = "Lastclick";
pub const AUTOSTART_ARG: &str = "--autostart";

#[cfg(windows)]
mod imp {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
    const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

    fn command_line() -> Option<String> {
        let exe = std::env::current_exe().ok()?;
        Some(format!("\"{}\" {AUTOSTART_ARG}", exe.display()))
    }

    pub fn autostart() -> Autostart {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let enabled = hkcu.open_subkey_with_flags(RUN, KEY_READ).and_then(|k| k.get_value::<String, _>(RUN_VALUE)).is_ok();
        // Task Manager and Settings > Apps > Startup store an odd first byte when disabled.
        let blocked = hkcu
            .open_subkey_with_flags(APPROVED, KEY_READ)
            .and_then(|k| k.get_raw_value(RUN_VALUE))
            .map(|v| v.bytes.first().is_some_and(|b| b & 1 == 1))
            .unwrap_or(false);
        Autostart { enabled, blocked }
    }

    pub fn set_autostart(on: bool) -> std::io::Result<()> {
        let (run, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN)?;
        if on {
            let cmd = command_line().ok_or_else(|| std::io::Error::other("no executable path"))?;
            run.set_value(RUN_VALUE, &cmd)
        } else {
            match run.delete_value(RUN_VALUE) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }
        }
    }

    /// Keep an existing entry pointing at this executable after an update or move.
    pub fn repair_autostart() {
        let Ok(run) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN, KEY_READ | KEY_SET_VALUE) else { return };
        if let (Ok(current), Some(want)) = (run.get_value::<String, _>(RUN_VALUE), command_line())
            && current != want
        {
            let _ = run.set_value(RUN_VALUE, &want);
        }
    }

    pub fn light_taskbar() -> bool {
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(PERSONALIZE, KEY_READ)
            .and_then(|k| k.get_value::<u32, _>("SystemUsesLightTheme"))
            .is_ok_and(|v| v == 1)
    }

    pub fn small_icon_size() -> u32 {
        use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetSystemMetricsForDpi};
        use windows_sys::Win32::UI::WindowsAndMessaging::SM_CXSMICON;
        let size = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem()) };
        if size > 0 { size as u32 } else { 16 }
    }

    /// A full-screen game, video or presentation is in front.
    pub fn fullscreen() -> bool {
        use windows_sys::Win32::UI::Shell::{
            QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
        };
        let mut state = 0;
        let hr = unsafe { SHQueryUserNotificationState(&mut state) };
        hr == 0 && matches!(state, QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE)
    }

    /// Toasts from a desktop app need a registered AppUserModelID. Registering it per user
    /// lets the installed and the portable exe show notifications under the app's own name.
    pub fn register_app_id() {
        let Ok((key, _)) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(format!(r"Software\Classes\AppUserModelId\{APP_ID}")) else {
            return;
        };
        let _ = key.set_value("DisplayName", &"Lastclick");
        if let Ok(exe) = std::env::current_exe() {
            let _ = key.set_value("IconUri", &exe.display().to_string());
        }
        let id: Vec<u16> = APP_ID.encode_utf16().chain([0]).collect();
        unsafe { windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(id.as_ptr()) };
    }

    fn app_id() -> &'static str {
        APP_ID
    }

    pub fn notify(n: &Notice, sound: bool, on_action: impl Fn(Action) + Send + 'static) -> Result<(), String> {
        use tauri_winrt_notification::{Sound, Toast};
        let mut toast =
            Toast::new(app_id()).title(&n.title).text1(&n.body).launch("open").sound(if sound { Some(Sound::Default) } else { None });
        for a in &n.actions {
            toast = match a {
                Action::Snooze => toast.add_button("Snooze 1 hour", "snooze"),
                Action::Open => toast.add_button("Open Lastclick", "open"),
                Action::Dismiss => toast.add_button("Dismiss", "dismiss"),
            };
        }
        toast
            .on_activated(move |arg| {
                match arg.as_deref() {
                    Some("snooze") => on_action(Action::Snooze),
                    Some("dismiss") => on_action(Action::Dismiss),
                    _ => on_action(Action::Open),
                }
                Ok(())
            })
            .show()
            .map_err(|e| e.to_string())
    }

    pub fn reveal(path: &Path) {
        let _ = Command::new("explorer.exe").arg(format!("/select,{}", path.display())).spawn();
    }

    pub fn open_startup_settings() {
        let _ = Command::new("explorer.exe").arg("ms-settings:startupapps").spawn();
    }

    pub fn downloads_dir() -> PathBuf {
        use windows_sys::Win32::System::Com::CoTaskMemFree;
        use windows_sys::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath};
        let mut raw = std::ptr::null_mut();
        let hr = unsafe { SHGetKnownFolderPath(&FOLDERID_Downloads, 0, std::ptr::null_mut(), &mut raw) };
        let found = (hr == 0 && !raw.is_null()).then(|| {
            let len = (0..).take_while(|&i| unsafe { *raw.add(i) } != 0).count();
            PathBuf::from(String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(raw, len) }))
        });
        unsafe { CoTaskMemFree(raw as _) };
        found.unwrap_or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join("Downloads"))
    }

    /// Windows 11 rounds the flyout like its own tray flyouts; earlier versions ignore this.
    pub fn round_corners(window: &gpui::Window) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows_sys::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute};
        let Ok(handle) = HasWindowHandle::window_handle(window) else { return };
        let RawWindowHandle::Win32(h) = handle.as_raw() else { return };
        let pref = DWMWCP_ROUND;
        unsafe {
            DwmSetWindowAttribute(
                h.hwnd.get() as _,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                &pref as *const _ as _,
                std::mem::size_of_val(&pref) as u32,
            )
        };
    }

    /// Scale factor of the monitor under a physical screen point (1.0 at 96 DPI).
    pub fn scale_at(x: i32, y: i32) -> f32 {
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
        use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
        let monitor = unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) };
        let (mut dx, mut dy) = (96u32, 96u32);
        if unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) } != 0 {
            return 1.0;
        }
        dx as f32 / 96.0
    }

    /// One Lastclick per user. Returns false when another copy is running; that copy is asked
    /// to open its flyout. `on_open` runs on a helper thread each time a later launch asks.
    pub fn single_instance(on_open: impl Fn() + Send + 'static) -> bool {
        use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
        use windows_sys::Win32::System::Threading::{CreateEventW, CreateMutexW, INFINITE, SetEvent, WaitForSingleObject};
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (mutex_name, event_name) = (wide(r"Local\Lastclick.Instance"), wide(r"Local\Lastclick.Open"));
        let event = unsafe { CreateEventW(std::ptr::null(), 0, 0, event_name.as_ptr()) };
        let mutex = unsafe { CreateMutexW(std::ptr::null(), 0, mutex_name.as_ptr()) };
        // A failed mutex is treated as no other copy: better two icons than none.
        if !mutex.is_null() && unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            if !event.is_null() {
                unsafe { SetEvent(event) };
            }
            return false;
        }
        if !event.is_null() {
            // Handles are process-wide and stay open for the life of the process.
            let event = event as usize;
            std::thread::spawn(move || {
                loop {
                    if unsafe { WaitForSingleObject(event as _, INFINITE) } != 0 {
                        return;
                    }
                    on_open();
                }
            });
        }
        true
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    use std::path::{Path, PathBuf};

    pub fn autostart() -> Autostart {
        Autostart::default()
    }
    pub fn set_autostart(_on: bool) -> std::io::Result<()> {
        Err(std::io::Error::other("Start with Windows is only available on Windows"))
    }
    pub fn repair_autostart() {}
    pub fn light_taskbar() -> bool {
        false
    }
    pub fn small_icon_size() -> u32 {
        32
    }
    pub fn fullscreen() -> bool {
        false
    }
    pub fn notify(n: &Notice, _sound: bool, _on_action: impl Fn(Action) + Send + 'static) -> Result<(), String> {
        eprintln!("[notification] {}: {}", n.title, n.body);
        Ok(())
    }
    pub fn reveal(path: &Path) {
        eprintln!("[reveal] {}", path.display());
    }
    pub fn open_startup_settings() {}
    pub fn register_app_id() {}
    pub fn round_corners(_window: &gpui::Window) {}
    pub fn downloads_dir() -> PathBuf {
        std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Downloads")
    }
    pub fn scale_at(_x: i32, _y: i32) -> f32 {
        1.0
    }
    pub fn single_instance(_on_open: impl Fn() + Send + 'static) -> bool {
        true
    }
}

pub use imp::*;

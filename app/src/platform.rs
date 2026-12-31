//! Windows integration: startup entry, notifications, taskbar theme, DPI and full-screen state.
//! SteelMouse ships for Windows only; the non-Windows stubs exist so the shared code can be
//! compiled and unit-tested on a development Mac.

use steelmouse_core::alerts::{Action, Notice};
use steelmouse_core::snapshot::Autostart;

#[cfg(windows)]
const APP_ID: &str = "com.althenia.steelmouse";
#[cfg(windows)]
const RUN_VALUE: &str = "SteelMouse";
pub const AUTOSTART_ARG: &str = "--autostart";

#[cfg(windows)]
mod imp {
    use super::*;
    use std::path::Path;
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
        if let (Ok(current), Some(want)) = (run.get_value::<String, _>(RUN_VALUE), command_line()) {
            if current != want {
                let _ = run.set_value(RUN_VALUE, &want);
            }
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

    /// Toasts need the AppUserModelID the installer puts on the Start menu shortcut.
    /// A development build has no shortcut, so it borrows PowerShell's.
    fn app_id() -> &'static str {
        let dev = std::env::current_exe()
            .ok()
            .and_then(|e| {
                e.parent().map(|p| p.ends_with(Path::new("target").join("debug")) || p.ends_with(Path::new("target").join("release")))
            })
            .unwrap_or(false);
        if dev { tauri_winrt_notification::Toast::POWERSHELL_APP_ID } else { APP_ID }
    }

    pub fn notify(n: &Notice, sound: bool, on_action: impl Fn(Action) + Send + 'static) -> Result<(), String> {
        use tauri_winrt_notification::{Sound, Toast};
        let mut toast =
            Toast::new(app_id()).title(&n.title).text1(&n.body).launch("open").sound(if sound { Some(Sound::Default) } else { None });
        for a in &n.actions {
            toast = match a {
                Action::Snooze => toast.add_button("Snooze 1 hour", "snooze"),
                Action::Open => toast.add_button("Open SteelMouse", "open"),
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
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    use std::path::Path;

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
}

pub use imp::*;

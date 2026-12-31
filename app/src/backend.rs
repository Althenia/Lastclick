//! What the flyout shows and what it can ask the app to do. The Windows shell implements
//! [`Backend`]; the screen harness uses a fake one.

use lastclick_core::settings::{Settings, TrayStyle};
use lastclick_core::snapshot::Snapshot;

/// The snapshot plus display facts only the shell knows.
#[derive(Debug, Clone)]
pub struct View {
    pub snap: Snapshot,
    /// The taskbar uses the light theme.
    pub light: bool,
}

pub struct Exported {
    pub path: String,
    pub rows: usize,
}

/// Calls may block (a refresh waits for the next reading); the flyout runs them off the UI thread.
pub trait Backend: Send + Sync + 'static {
    fn view(&self) -> View;
    /// Read the mouse now and return once the reading is recorded.
    fn refresh(&self) -> View;
    fn save_settings(&self, settings: Settings) -> View;
    fn set_autostart(&self, on: bool) -> Result<View, String>;
    fn open_startup_settings(&self);
    fn test_notification(&self);
    /// Write the reading log as CSV to Downloads and show it in Explorer.
    fn export_history(&self) -> Result<Exported, String>;
    fn reset_history(&self) -> Result<View, String>;
    fn resume_notifications(&self) -> View;
    /// Scan SteelSeries devices and save a diagnostic report; returns its path.
    fn analyze(&self) -> Result<String, String>;
    /// PNGs of the real tray icon at 16, 20, 24 and 32 px for the current state.
    fn tray_preview(&self, style: TrayStyle) -> Vec<Vec<u8>>;
    /// The flyout lost focus or the person pressed Esc.
    fn close_flyout(&self);
}

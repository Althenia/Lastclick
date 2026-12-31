//! Lastclick: SteelSeries mouse battery in the Windows tray. The binary calls [`shell::run`];
//! the modules are public so the screen harness in `tests/screens.rs` can render the flyout.

pub mod backend;
mod charts;
pub mod flyout;
mod fmt;
pub mod icon;
pub mod platform;
pub mod service;
pub mod shell;
mod theme;

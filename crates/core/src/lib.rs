//! SteelMouse core: everything that does not need a window.

pub mod alerts;
pub mod analysis;
pub mod protocol;
#[cfg(feature = "hid")]
pub mod reader;
pub mod settings;
pub mod snapshot;
pub mod store;
pub mod text;

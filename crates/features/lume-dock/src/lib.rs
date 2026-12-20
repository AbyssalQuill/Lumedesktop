//! Lume's dock, ported from the original C++ shell.
//!
//! * [`prefs`]: the settings file, compatible with existing installs.
//! * [`items`]: which items show, in which order, and which are running.
//! * [`metrics`]: every size from the original and the layout math.
//! * [`preview`]: the window preview gallery.
//! * [`Dock`]: the feature itself, an [`lume_platform::App`].
//!
//! Start with `README.md` in this crate; the original's behavior is written
//! down in `docs/reference/original-dock.md` at the repository root.

mod dock;
mod draw;
pub mod items;
mod menu;
pub mod metrics;
pub mod prefs;
pub mod preview;

pub use dock::{Dock, DockConfig, DockRequest, TaskbarChoice};
pub use items::{Item, Kind};
pub use prefs::{PlateMaterial, Preferences, SummonMode};

#[cfg(test)]
mod tests;

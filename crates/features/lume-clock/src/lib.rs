//! The time widget (`core/clock`, `platform/windows/clock`).
//!
//! - [`style`]: the ten faces and the two retired ones.
//! - [`prefs`]: `ui-preferences.json`, one profile per face.
//! - [`draw`]: the faces as scenes.
//! - [`clock`]: one widget on the desktop: its menu, dragging, resizing.

pub mod clock;
pub mod draw;
pub mod prefs;
pub mod style;

pub use clock::Clock;
pub use prefs::ClockPrefs;
pub use style::Style;

#[cfg(test)]
mod tests;

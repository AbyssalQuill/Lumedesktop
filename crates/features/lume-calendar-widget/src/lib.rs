//! The calendar widget (`core/calendar`, `platform/windows/calendar`).
//!
//! - [`theme`]: the eight themes and their limits.
//! - [`prefs`]: `calendar-preferences.json`, one profile per theme.
//! - [`model`]: the month shown and the day chosen.
//! - [`layout`]: where everything goes, at every size.
//! - [`draw`]: the themes as scenes, and the day tooltip's text.
//! - [`board`]: the to-do board (样式三) and the items in day cells.
//! - [`picker`]: the month picker.
//! - [`calendar`]: one calendar on the desktop.

pub mod board;
pub mod calendar;
pub mod draw;
pub mod layout;
pub mod model;
mod paint;
pub mod picker;
pub mod prefs;
pub mod theme;

pub use calendar::Calendar;
pub use prefs::Prefs;
pub use theme::Theme;

#[cfg(test)]
mod tests;

//! The launchpad: the desktop's items in a paged glass panel above the
//! dock, with search and drag-to-arrange. Ported from the original's
//! `launchpad_window.cpp`; see `docs/reference/original-launchpad.md`.
//!
//! * [`Launchpad`]: state and motion (`launchpad`), input, menus and
//!   renaming (`input`), drawing (`draw`).
//! * [`layout`]: the panel's geometry and where it goes on screen.
//!
//! The search field's editing is `lume-field`'s, shared with the control
//! center's password field.
//!
//! What it lists and in which order lives in `lume-shelf`, shared with the
//! dock. The launchpad asks the shell, through [`LaunchpadRequest`], to
//! save the shelf when the user arranges, adds or removes items.

mod draw;
mod input;
mod launchpad;
pub mod layout;

pub use launchpad::{Anchor, Launchpad, LaunchpadConfig, LaunchpadRequest, MARGIN};

#[cfg(test)]
mod tests;

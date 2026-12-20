//! The tomato timer widget (`core/pomodoro`, `platform/windows/pomodoro`,
//! `apps/shell/pomodoro_session.cpp`).
//!
//! - [`timer`]: focus, breaks and rounds, pure.
//! - [`pomodoro`]: its file, its two styles and buttons, in a panel.

pub mod pomodoro;
pub mod timer;

pub use pomodoro::{Pomodoro, PomodoroWidget};

#[cfg(test)]
mod tests;

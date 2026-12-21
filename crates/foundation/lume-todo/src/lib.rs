//! To-do data, ported from the original's `core/todo`.
//!
//! - [`time`]: local time from the zone's rules; schedules; repeats.
//! - [`model`]: tasks and the rules for changing them.
//! - [`codec`]: `todo-data.json`, unknown keys kept.
//! - [`store`]: the list on disk and the commands that change it.
//! - [`sheet`]: the task editor's form and what saving it does.
//! - [`view`]: what the calendar and the to-do widget list for a day.
//!
//! The original kept a list per signed-in account; with sign-in removed
//! there is the `local` one, as the original used when signed out.

pub mod codec;
pub mod model;
pub mod sheet;
pub mod store;
pub mod time;
pub mod view;

pub use lume_calendar::zone::ZoneClock;
pub use model::{Color, Error, Patch, Reminder, Subtask, Task};
pub use store::{Command, Source, Store, new_id};
pub use time::{Clock, LocalDateTime, Millis, Recurrence, Schedule};

#[cfg(test)]
mod tests;

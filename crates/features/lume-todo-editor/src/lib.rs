//! The to-do editor, 添加任务 / 编辑任务 (`platform/windows/calendar/
//! todo_sheet_window.cpp`): the one task sheet the calendar, the to-do
//! widgets and the island open. Title, status, colour label, an all-day
//! or timed schedule over one or more days, reminder, repeat, sub-steps
//! and notes; saved through the shared list in `todo-data/local`.
//!
//! - [`layout`]: where everything goes.
//! - [`editor`]: the sheet's state; clicks, keys and saving.
//! - [`draw`]: the sheet's look; [`pop`]: its date, time and choice cards.
//! - [`text`]: text boxes, one line or the wrapping notes.
//!
//! The form's rules (what a task shows as, what saving sends) are
//! [`lume_todo::sheet`]'s, so they are tested without a window.

mod draw;
pub mod editor;
pub mod layout;
mod paint;
pub mod pop;
pub mod text;

pub use editor::Editor;

#[cfg(test)]
mod tests;

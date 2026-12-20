//! Dates for the calendar, countdown and almanac widgets.
//!
//! - [`date`]: Gregorian dates in years 1–9999 and the month grid
//!   (`core/calendar/calendar_date.*`).
//! - [`lunar`]: the lunar date, festivals, solar term and published holiday
//!   schedule of every day from 1900 to 2100 (`core/calendar/lunar_calendar.*`),
//!   from the original's tables (lunar-javascript 1.7.7, MIT, 6tail).

pub mod date;
pub mod lunar;

pub use date::{Date, DayCell};
pub use lunar::{Holiday, Lunar};

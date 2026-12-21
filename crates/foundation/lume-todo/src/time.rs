//! Schedules and repeats on local time (`core/todo/todo_time.cpp`).
//! Local time itself comes from [`lume_calendar::zone`].

use lume_calendar::Date;
pub use lume_calendar::zone::{Clock, LocalDateTime, Millis, resolve};

const DAY: Millis = 86_400_000;

pub fn valid_timestamp(ms: Millis, clock: &dyn Clock) -> bool {
    clock.local(ms).is_some_and(|l| l.valid())
}

/// A block on the calendar: from `start` until `end`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Schedule {
    pub start: Millis,
    pub end: Millis,
}

pub fn valid_schedule(s: Schedule, clock: &dyn Clock) -> bool {
    if s.end <= s.start {
        return false;
    }
    let (Some(start), Some(end)) = (clock.local(s.start), clock.local(s.end)) else {
        return false;
    };
    let last = Date::new(9999, 12, 30);
    // A date-time field has minute precision at its maximum.
    let past = |l: &LocalDateTime, day: Date| {
        l.date == day && l.hour == 23 && l.minute == 59 && (l.second != 0 || l.millis != 0)
    };
    start.valid()
        && end.valid()
        && start.date <= last
        && !past(&start, last)
        && !past(&end, Date::new(9999, 12, 31))
}

/// A new item's hour on `date`: 9:00, or a quarter of an hour from now on
/// today.
pub fn default_schedule(date: Date, now: Millis, clock: &dyn Clock) -> Option<Schedule> {
    let today = clock.local(now).filter(LocalDateTime::valid)?;
    let mut v = LocalDateTime::at(date, 9, 0);
    if date == today.date {
        let minutes = (today.hour * 60 + today.minute + 15).min(1439);
        (v.hour, v.minute) = (minutes / 60, minutes % 60);
    }
    let start = resolve(&v, clock)?;
    let s = Schedule {
        start,
        end: start.checked_add(3_600_000)?,
    };
    valid_schedule(s, clock).then_some(s)
}

pub fn move_start(s: Schedule, start: Millis, clock: &dyn Clock) -> Option<Schedule> {
    if !valid_schedule(s, clock) {
        return None;
    }
    let moved = Schedule {
        start,
        end: start.checked_add(s.end - s.start)?,
    };
    valid_schedule(moved, clock).then_some(moved)
}

/// How a task repeats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Frequency {
    Daily,
    Weekdays,
    Weekly,
    Monthly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Recurrence {
    pub frequency: Frequency,
    /// 1–365.
    pub interval: i32,
}

/// The next time after `at` by `r`. Days and weeks are fixed lengths of
/// time, as the original kept them; months and weekdays follow the local
/// calendar.
pub fn next_occurrence(at: Millis, r: Recurrence, clock: &dyn Clock) -> Option<Millis> {
    if !(1..=365).contains(&r.interval) || !valid_timestamp(at, clock) {
        return None;
    }
    match r.frequency {
        Frequency::Daily | Frequency::Weekly => {
            let days = i64::from(r.interval)
                * if r.frequency == Frequency::Weekly {
                    7
                } else {
                    1
                };
            let next = at.checked_add(DAY * days)?;
            valid_timestamp(next, clock).then_some(next)
        }
        Frequency::Monthly => {
            let mut l = clock.local(at)?;
            let month = (l.date.year - 1) * 12 + l.date.month - 1 + r.interval;
            if month >= 9999 * 12 {
                return None;
            }
            let (year, month) = (month / 12 + 1, month % 12 + 1);
            let day = l
                .date
                .day
                .min(lume_calendar::date::days_in_month(year, month));
            l.date = Date::new(year, month, day);
            resolve(&l, clock)
        }
        Frequency::Weekdays => {
            let mut l = clock.local(at)?;
            let mut left = r.interval;
            while left > 0 {
                l.date = l.date.add_days(1)?;
                if !matches!(l.date.weekday(), Some(0 | 6)) {
                    left -= 1;
                }
            }
            resolve(&l, clock)
        }
    }
}

/// Midnight at the start of a day counts as the day before (a due time of
/// 24:00), for items without a schedule.
pub(crate) fn group_day(
    schedule: Option<Schedule>,
    due: Option<Millis>,
    clock: &dyn Clock,
) -> Option<Date> {
    let at = schedule.map(|s| s.start).or(due)?;
    let local = clock.local(at).filter(LocalDateTime::valid)?;
    if schedule.is_none() && local.midnight() {
        local.date.add_days(-1)
    } else {
        Some(local.date)
    }
}

pub(crate) fn is_midnight(at: Millis, clock: &dyn Clock) -> Option<bool> {
    clock.local(at).map(|l| l.midnight())
}

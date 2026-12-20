//! Local civil time for saved instants (`core/todo/todo_time.cpp`,
//! `platform/windows/todo/windows_local_time.cpp`). Timestamps are
//! milliseconds since 1970 UTC; what the user sees is local time in their
//! zone, with its daylight-saving rules year by year. An ambiguous local
//! minute (clocks going back) takes the earlier instant; a skipped one
//! (clocks going forward) is refused.

use std::cell::RefCell;
use std::collections::HashMap;

use lume_calendar::Date;

pub type Millis = i64;
const DAY: Millis = 86_400_000;
/// Days from 0001-01-01 to 1970-01-01.
const EPOCH_DAYS: i64 = 719_162;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalDateTime {
    pub date: Date,
    pub hour: i32,
    pub minute: i32,
    pub second: i32,
    pub millis: i32,
}

impl LocalDateTime {
    pub const fn at(date: Date, hour: i32, minute: i32) -> Self {
        Self {
            date,
            hour,
            minute,
            second: 0,
            millis: 0,
        }
    }

    pub fn valid(&self) -> bool {
        self.date.is_valid()
            && (0..24).contains(&self.hour)
            && (0..60).contains(&self.minute)
            && (0..60).contains(&self.second)
            && (0..1000).contains(&self.millis)
    }

    fn midnight(&self) -> bool {
        self.hour == 0 && self.minute == 0 && self.second == 0 && self.millis == 0
    }
}

/// Converts between instants and local time.
pub trait Clock {
    fn local(&self, at: Millis) -> Option<LocalDateTime>;
    /// Must refuse a local time that does not exist; callers check the
    /// round trip.
    fn instant(&self, local: &LocalDateTime) -> Option<Millis>;
}

/// A daylight-saving switch, as Windows keeps it (`SYSTEMTIME`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Switch {
    /// 0: yearly, `day` being the week (1–5, 5 = last) of `weekday`.
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub weekday: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub millis: u16,
}

/// One year's zone rules; UTC = local + bias (minutes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rules {
    pub bias: i32,
    pub standard_bias: i32,
    pub daylight_bias: i32,
    pub standard: Option<Switch>,
    pub daylight: Option<Switch>,
}

fn days_before(year: i32) -> i64 {
    let y = i64::from(year) - 1;
    365 * y + y / 4 - y / 100 + y / 400
}

fn civil(v: &LocalDateTime) -> Millis {
    let day =
        days_before(v.date.year) + i64::from(v.date.day_of_year().unwrap_or(1)) - 1 - EPOCH_DAYS;
    day * DAY
        + i64::from(v.hour) * 3_600_000
        + i64::from(v.minute) * 60_000
        + i64::from(v.second) * 1000
        + i64::from(v.millis)
}

/// The UTC (or bias-shifted) calendar time of `ms`, in years 1–9999.
fn decode(ms: Millis) -> Option<LocalDateTime> {
    let days = ms.div_euclid(DAY);
    let rest = ms.rem_euclid(DAY);
    let date = Date::from_epoch_days(i32::try_from(days).ok()?)?;
    Some(LocalDateTime {
        date,
        hour: (rest / 3_600_000) as i32,
        minute: (rest / 60_000 % 60) as i32,
        second: (rest / 1000 % 60) as i32,
        millis: (rest % 1000) as i32,
    })
}

fn transition(s: Switch, year: i32) -> Option<Millis> {
    if s.month == 0 || s.month > 12 || (s.year != 0 && i32::from(s.year) != year) {
        return None;
    }
    let month = i32::from(s.month);
    let mut day = i32::from(s.day);
    if s.year == 0 {
        if !(1..=5).contains(&day) || s.weekday > 6 {
            return None;
        }
        let first = Date::new(year, month, 1).weekday()?;
        day = 1 + (i32::from(s.weekday) - first + 7) % 7 + (day - 1) * 7;
        if day > lume_calendar::date::days_in_month(year, month) {
            day -= 7;
        }
    }
    let v = LocalDateTime {
        date: Date::new(year, month, day),
        hour: i32::from(s.hour),
        minute: i32::from(s.minute),
        second: i32::from(s.second),
        millis: i32::from(s.millis),
    };
    v.valid().then(|| civil(&v))
}

impl Rules {
    fn standard(&self) -> i64 {
        i64::from(self.bias)
            + if self.standard.is_some() {
                i64::from(self.standard_bias)
            } else {
                0
            }
    }

    fn daylight(&self) -> i64 {
        i64::from(self.bias)
            + if self.daylight.is_some() {
                i64::from(self.daylight_bias)
            } else {
                0
            }
    }

    fn valid(&self) -> bool {
        self.standard.is_some() == self.daylight.is_some()
            && (-1440..=1440).contains(&self.standard())
            && (-1440..=1440).contains(&self.daylight())
    }

    /// The bias in force at the instant `ms`, by `year`'s rules.
    fn bias_at(&self, ms: Millis, year: i32) -> i64 {
        let (standard, daylight) = (self.standard(), self.daylight());
        let summer = self.daylight.and_then(|s| transition(s, year));
        let winter = self.standard.and_then(|s| transition(s, year));
        let (Some(summer), Some(winter)) = (summer, winter) else {
            return standard;
        };
        let begin = summer + standard * 60_000;
        let end = winter + daylight * 60_000;
        let dst = if begin < end {
            ms >= begin && ms < end
        } else {
            ms >= begin || ms < end
        };
        if dst { daylight } else { standard }
    }
}

/// A [`Clock`] over a zone's yearly rules (from the platform), keeping a
/// few years' rules at hand.
#[allow(missing_debug_implementations)]
pub struct ZoneClock<F: Fn(i32) -> Option<Rules>> {
    rules: F,
    cache: RefCell<HashMap<i32, Option<Rules>>>,
}

impl<F: Fn(i32) -> Option<Rules>> ZoneClock<F> {
    pub fn new(rules: F) -> Self {
        Self {
            rules,
            cache: RefCell::new(HashMap::new()),
        }
    }

    fn rules(&self, year: i32) -> Option<Rules> {
        if !(1..=9999).contains(&year) {
            return None;
        }
        let mut cache = self.cache.borrow_mut();
        if cache.len() >= 8 && !cache.contains_key(&year) {
            cache.clear();
        }
        *cache
            .entry(year)
            .or_insert_with(|| (self.rules)(year).filter(Rules::valid))
    }
}

impl<F: Fn(i32) -> Option<Rules>> Clock for ZoneClock<F> {
    fn local(&self, ms: Millis) -> Option<LocalDateTime> {
        let approximate = decode(ms).map_or(if ms < 0 { 1 } else { 9999 }, |d| d.date.year);
        // The local year can differ from the UTC one at New Year: use the
        // rules of the year the local time falls in.
        [approximate, approximate - 1, approximate + 1]
            .into_iter()
            .find_map(|year| {
                let r = self.rules(year)?;
                decode(ms - r.bias_at(ms, year) * 60_000).filter(|l| l.date.year == year)
            })
    }

    fn instant(&self, v: &LocalDateTime) -> Option<Millis> {
        if !v.valid() {
            return None;
        }
        let r = self.rules(v.date.year)?;
        let base = civil(v);
        [r.standard(), r.daylight()]
            .into_iter()
            .map(|bias| base + bias * 60_000)
            .filter(|at| self.local(*at) == Some(*v))
            .min()
    }
}

/// The instant of a local time that exists exactly once or, when clocks go
/// back, its first.
pub fn resolve(v: &LocalDateTime, clock: &dyn Clock) -> Option<Millis> {
    if !v.valid() {
        return None;
    }
    let at = clock.instant(v)?;
    (clock.local(at) == Some(*v)).then_some(at)
}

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

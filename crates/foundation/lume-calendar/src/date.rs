//! Gregorian dates in years 1–9999 (`core/calendar/calendar_date.cpp`).

/// A day. Ordered by time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Date {
    pub year: i32,
    pub month: i32,
    pub day: i32,
}

const MONTH_LENGTHS: [i32; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
const MONTH_OFFSETS: [i32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];

pub fn is_leap_year(year: i32) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

fn days_before_year(year: i32) -> i32 {
    let p = year - 1;
    365 * p + p / 4 - p / 100 + p / 400
}

/// 0 for an invalid year or month.
pub fn days_in_month(year: i32, month: i32) -> i32 {
    if !(1..=9999).contains(&year) || !(1..=12).contains(&month) {
        return 0;
    }
    MONTH_LENGTHS[(month - 1) as usize] + i32::from(month == 2 && is_leap_year(year))
}

const LAST_ORDINAL: i32 = 3_652_058; // 9999-12-31, with 0001-01-01 as 0.

impl Date {
    pub const fn new(year: i32, month: i32, day: i32) -> Self {
        Self { year, month, day }
    }

    pub fn is_valid(self) -> bool {
        (1..=days_in_month(self.year, self.month)).contains(&self.day)
    }

    /// Days since 0001-01-01; the date must be valid.
    fn ordinal(self) -> i32 {
        days_before_year(self.year) + MONTH_OFFSETS[(self.month - 1) as usize] + self.day - 1
            + i32::from(self.month > 2 && is_leap_year(self.year))
    }

    /// Grid padding may reach into December of year 0 and January of 10000.
    fn from_ordinal(ordinal: i32) -> Self {
        if ordinal < 0 {
            return Self::new(0, 12, 32 + ordinal);
        }
        if ordinal > LAST_ORDINAL {
            return Self::new(10000, 1, ordinal - LAST_ORDINAL);
        }
        // Close guess, then correct: at most one step either way.
        let mut year = (i64::from(ordinal) * 400 / 146_097) as i32 + 1;
        while days_before_year(year) > ordinal {
            year -= 1;
        }
        while days_before_year(year + 1) <= ordinal {
            year += 1;
        }
        let mut rest = ordinal - days_before_year(year);
        let mut month = 1;
        while rest >= days_in_month(year, month) {
            rest -= days_in_month(year, month);
            month += 1;
        }
        Self::new(year, month, rest + 1)
    }

    /// 0 for Sunday; `None` when invalid.
    pub fn weekday(self) -> Option<i32> {
        self.is_valid().then(|| (self.ordinal() + 1) % 7)
    }

    /// January 1 is 1; `None` when invalid.
    pub fn day_of_year(self) -> Option<i32> {
        self.is_valid()
            .then(|| self.ordinal() - days_before_year(self.year) + 1)
    }

    /// Days since 1970-01-01; `None` when invalid.
    pub fn days_since_epoch(self) -> Option<i32> {
        self.is_valid()
            .then(|| self.ordinal() - days_before_year(1970))
    }

    /// The date `days` since 1970-01-01, if it is in years 1–9999.
    pub fn from_epoch_days(days: i32) -> Option<Self> {
        Self::new(1970, 1, 1).add_days(days)
    }

    pub fn add_days(self, offset: i32) -> Option<Self> {
        if !self.is_valid() {
            return None;
        }
        let ordinal = i64::from(self.ordinal()) + i64::from(offset);
        (0..=i64::from(LAST_ORDINAL))
            .contains(&ordinal)
            .then(|| Self::from_ordinal(ordinal as i32))
    }

    /// Days from `self` to `other` (positive when `other` is later).
    pub fn days_until(self, other: Self) -> Option<i32> {
        (self.is_valid() && other.is_valid()).then(|| other.ordinal() - self.ordinal())
    }
}

/// One cell of a month grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DayCell {
    pub date: Date,
    pub current_month: bool,
    pub today: bool,
    /// False for the padding before year 1 or after 9999.
    pub selectable: bool,
}

/// Six weeks from the week holding the 1st, weeks starting on
/// `week_starts_on` (0 Sunday … 6). Inactive cells for invalid input.
pub fn month_grid(year: i32, month: i32, today: Date, week_starts_on: i32) -> [DayCell; 42] {
    let blank = DayCell {
        date: Date::new(1, 1, 1),
        current_month: false,
        today: false,
        selectable: false,
    };
    let mut cells = [blank; 42];
    let first = Date::new(year, month, 1);
    let Some(weekday) = first.weekday() else {
        return cells;
    };
    if !(0..=6).contains(&week_starts_on) {
        return cells;
    }
    let start = first.ordinal() - (weekday - week_starts_on + 7) % 7;
    for (i, cell) in cells.iter_mut().enumerate() {
        let date = Date::from_ordinal(start + i as i32);
        *cell = DayCell {
            date,
            current_month: date.year == year && date.month == month,
            today: today.is_valid() && date == today,
            selectable: date.is_valid(),
        };
    }
    cells
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic() {
        let d = Date::new(2026, 12, 20);
        assert_eq!(d.weekday(), Some(0));
        assert_eq!(d.day_of_year(), Some(354));
        assert_eq!(Date::new(1970, 1, 1).days_since_epoch(), Some(0));
        assert_eq!(d.add_days(12), Some(Date::new(2027, 1, 1)));
        assert_eq!(
            Date::new(2024, 2, 28).add_days(1),
            Some(Date::new(2024, 2, 29))
        );
        assert_eq!(Date::new(9999, 12, 31).add_days(1), None);
        assert_eq!(Date::new(1, 1, 1).add_days(-1), None);
        assert_eq!(Date::new(2023, 2, 29).weekday(), None);
        assert_eq!(d.days_until(Date::new(2027, 2, 6)), Some(48));
        // Every ordinal round-trips, at the edges and across leap rules.
        for o in [0, 58, 59, 365, 146_096, 146_097, 730_000, LAST_ORDINAL] {
            assert_eq!(Date::from_ordinal(o).ordinal(), o);
        }
    }

    #[test]
    fn month_grid_starts_on_the_chosen_weekday() {
        let today = Date::new(2026, 12, 20);
        let grid = month_grid(2026, 12, today, 1);
        // 2026-12-01 is a Tuesday: Monday 30 November comes first.
        assert_eq!(grid[0].date, Date::new(2026, 11, 30));
        assert!(!grid[0].current_month && grid[1].current_month);
        assert!(grid.iter().any(|c| c.today && c.date == today));
        let edge = month_grid(1, 1, today, 0);
        assert!(!edge[0].selectable || edge[0].date == Date::new(1, 1, 1));
        assert!(!month_grid(2026, 13, today, 0)[0].selectable);
    }
}

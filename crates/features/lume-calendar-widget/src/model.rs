//! Which month is shown and which day is chosen
//! (`core/calendar/calendar_model.cpp`).

use lume_calendar::{Date, DayCell, date::month_grid};

use crate::theme::Theme;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    today: Date,
    /// The month shown, by any day of it.
    anchor: Date,
    selected: Date,
    theme: Theme,
    grid: [DayCell; 42],
}

fn same_month(a: Date, b: Date) -> bool {
    a.year == b.year && a.month == b.month
}

impl Model {
    pub fn new(today: Date, theme: Theme) -> Self {
        let today = if today.is_valid() {
            today
        } else {
            Date::new(1970, 1, 1)
        };
        let mut m = Self {
            today,
            anchor: today,
            selected: today,
            theme,
            grid: month_grid(today.year, today.month, today, theme.week_starts_on()),
        };
        m.refresh();
        m
    }

    pub fn today(&self) -> Date {
        self.today
    }

    pub fn selected(&self) -> Date {
        self.selected
    }

    pub fn anchor(&self) -> Date {
        self.anchor
    }

    pub fn grid(&self) -> &[DayCell; 42] {
        &self.grid
    }

    /// The day the split theme's summary shows: today in its own month,
    /// else the 1st of the month shown.
    pub fn summary_date(&self) -> Date {
        if same_month(self.anchor, self.today) {
            self.today
        } else {
            self.anchor
        }
    }

    /// The week rows the month needs (themes that hide other months' days).
    pub fn rows(&self) -> usize {
        if self.theme == Theme::Spacious {
            return 6;
        }
        self.grid
            .iter()
            .rposition(|c| c.current_month)
            .map_or(6, |last| last / 7 + 1)
    }

    fn refresh(&mut self) {
        self.grid = month_grid(
            self.anchor.year,
            self.anchor.month,
            self.today,
            self.theme.week_starts_on(),
        );
        // The island keeps its chosen day while browsing; the others choose
        // within the month shown.
        if self.theme != Theme::Island
            && !self.theme.is_square()
            && !same_month(self.selected, self.anchor)
        {
            self.selected = if same_month(self.anchor, self.today) {
                self.today
            } else {
                Date::new(self.anchor.year, self.anchor.month, 1)
            };
        }
    }

    pub fn set_month(&mut self, year: i32, month: i32) -> bool {
        if !Date::new(year, month, 1).is_valid() {
            return false;
        }
        self.anchor = Date::new(year, month, 1);
        self.refresh();
        true
    }

    pub fn step_month(&mut self, offset: i32) -> bool {
        let month = i64::from(self.anchor.year - 1) * 12
            + i64::from(self.anchor.month - 1)
            + i64::from(offset);
        if !(0..9999 * 12).contains(&month) {
            return false;
        }
        self.set_month((month / 12) as i32 + 1, (month % 12) as i32 + 1)
    }

    pub fn select(&mut self, date: Date) -> bool {
        let ok = self.grid.iter().any(|c| c.selectable && c.date == date);
        if ok {
            self.selected = date;
        }
        ok
    }

    pub fn set_theme(&mut self, theme: Theme) {
        if theme != self.theme {
            self.theme = theme;
            self.refresh();
        }
    }

    /// The date changed (midnight, or the clock was set).
    pub fn set_today(&mut self, today: Date) -> bool {
        if !today.is_valid() || today == self.today {
            return false;
        }
        let follow = self.theme == Theme::Island && self.selected == self.today;
        if same_month(self.anchor, self.today) {
            self.anchor = today;
        }
        self.today = today;
        if follow {
            self.selected = today;
        }
        self.refresh();
        true
    }

    pub fn return_to_today(&mut self) {
        self.set_month(self.today.year, self.today.month);
        if self.theme == Theme::Island {
            self.selected = self.today;
        }
    }

    /// Back to this month (the widget was shown again, or the theme changed).
    pub fn reset(&mut self) {
        self.anchor = self.today;
        self.selected = self.today;
        self.refresh();
    }
}

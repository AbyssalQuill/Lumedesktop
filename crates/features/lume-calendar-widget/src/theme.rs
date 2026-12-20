//! The eight themes (`core/calendar/calendar_types.h`). The file lists
//! their profiles in another order than the menu: see [`Theme::slot`].

/// In the menu's order: 样式一 … 样式八.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Theme {
    /// Monday first, every day captioned with its lunar date.
    Spacious,
    /// Sunday first, beside a big summary of the day.
    Split,
    /// The to-do board: the chosen day, the next item, the month and
    /// what is coming, or a day, week or month of items ([`BoardView`]).
    Todo,
    /// The day on the left, the month on the right.
    Island,
    /// Squares that only show today: weekday, month and a large day …
    Tile,
    /// … the month …
    Grid,
    /// … the days left until the Spring Festival …
    Countdown,
    /// … and how much of today is left.
    Remaining,
}

pub const COUNT: usize = 8;

impl Theme {
    pub const ALL: [Self; COUNT] = [
        Self::Spacious,
        Self::Split,
        Self::Todo,
        Self::Island,
        Self::Tile,
        Self::Grid,
        Self::Countdown,
        Self::Remaining,
    ];
    /// The file's profile order.
    const SLOTS: [Self; COUNT] = [
        Self::Spacious,
        Self::Split,
        Self::Island,
        Self::Todo,
        Self::Tile,
        Self::Grid,
        Self::Countdown,
        Self::Remaining,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    /// Where its profile sits in the file (and in [`crate::Prefs`]).
    pub fn slot(self) -> usize {
        Self::SLOTS.iter().position(|t| *t == self).unwrap_or(0)
    }

    pub fn at_slot(slot: usize) -> Self {
        Self::SLOTS[slot.min(COUNT - 1)]
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Spacious => "spacious",
            Self::Split => "split",
            Self::Todo => "todo",
            Self::Island => "island",
            Self::Tile => "tile",
            Self::Grid => "grid",
            Self::Countdown => "countdown",
            Self::Remaining => "remaining",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.name() == name)
    }

    pub fn is_square(self) -> bool {
        matches!(
            self,
            Self::Tile | Self::Grid | Self::Countdown | Self::Remaining
        )
    }

    /// 0 Sunday, 1 Monday.
    pub fn week_starts_on(self) -> i32 {
        i32::from(matches!(self, Self::Spacious | Self::Island))
    }

    pub fn min_width(self) -> f32 {
        if self.is_square() { 152.0 } else { 320.0 }
    }

    pub fn min_height(self) -> f32 {
        if self == Self::Todo { 240.0 } else { 152.0 }
    }
}

pub const MAX_WIDTH: f32 = 1440.0;
pub const MAX_HEIGHT: f32 = 720.0;

/// The to-do board's views: 全 / 日 / 周 / 月.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BoardView {
    #[default]
    All,
    Day,
    Week,
    Month,
}

impl BoardView {
    pub const ALL: [Self; 4] = [Self::All, Self::Day, Self::Week, Self::Month];

    pub fn name(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Day => "day",
            Self::Week => "week",
            Self::Month => "month",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.name() == name)
    }

    pub fn label(self) -> &'static str {
        ["全", "日", "周", "月"][self as usize]
    }

    /// 日 and 周 draw an hour grid.
    pub fn timed(self) -> bool {
        matches!(self, Self::Day | Self::Week)
    }
}

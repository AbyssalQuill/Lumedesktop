//! The faces (`core/clock/clock_types.h`). Their order is the saved
//! profile order and the menu's command order (15 + index).

/// A face. From [`Style::AnalogClassic`] on they are square cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub enum Style {
    /// Rainmeter skin: time, date, and the weekday large behind them.
    #[default]
    Welfare,
    /// Rainmeter skin: the weekday spaced wide, then date and time.
    Mond,
    /// Rainmeter skin: the weekday in script, date and 12-hour time.
    InsideDream,
    /// Retired: shows [`Style::Simple`]; its profile is kept.
    SevenSegment,
    /// Retired: shows [`Style::Simple`]; its profile is kept.
    Pixel,
    /// Date over the time with seconds.
    Simple,
    /// The time with seconds over the full date.
    LargeDate,
    AnalogClassic,
    DigitalCard,
    AnalogMinimal,
    AnalogSquare,
    /// The time, the time zone's city and the date.
    CityCard,
}

pub const COUNT: usize = 12;

impl Style {
    pub const ALL: [Self; COUNT] = [
        Self::Welfare,
        Self::Mond,
        Self::InsideDream,
        Self::SevenSegment,
        Self::Pixel,
        Self::Simple,
        Self::LargeDate,
        Self::AnalogClassic,
        Self::DigitalCard,
        Self::AnalogMinimal,
        Self::AnalogSquare,
        Self::CityCard,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Welfare => "welfare",
            Self::Mond => "mond",
            Self::InsideDream => "insideDream",
            Self::SevenSegment => "sevenSegment",
            Self::Pixel => "pixel",
            Self::Simple => "simple",
            Self::LargeDate => "largeDate",
            Self::AnalogClassic => "analogClassic",
            Self::DigitalCard => "digitalCard",
            Self::AnalogMinimal => "analogMinimal",
            Self::AnalogSquare => "analogSquare",
            Self::CityCard => "cityCard",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }

    pub fn is_card(self) -> bool {
        self >= Self::AnalogClassic
    }

    /// What a saved face shows: the retired ones show [`Style::Simple`].
    pub fn shown(self) -> Self {
        match self {
            Self::SevenSegment | Self::Pixel => Self::Simple,
            s => s,
        }
    }

    pub fn shows_seconds(self) -> bool {
        matches!(
            self,
            Self::Simple
                | Self::LargeDate
                | Self::AnalogClassic
                | Self::AnalogMinimal
                | Self::AnalogSquare
        )
    }

    /// The menu's 时间样式 entries, in order (the retired faces are not listed).
    pub fn menu() -> [(Self, &'static str); 10] {
        [
            (Self::Welfare, "样式一"),
            (Self::Mond, "样式二"),
            (Self::InsideDream, "样式三"),
            (Self::Simple, "样式四"),
            (Self::LargeDate, "样式五"),
            (Self::AnalogClassic, "时钟·经典"),
            (Self::DigitalCard, "时钟·数字"),
            (Self::AnalogMinimal, "时钟·简约"),
            (Self::AnalogSquare, "时钟·方形"),
            (Self::CityCard, "时钟·城市"),
        ]
    }
}

//! The day counted to (`core/countdown/countdown_event.h`).

use lume_calendar::{Date, lunar};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Preset {
    /// The user's own title and date.
    Custom,
    NewYear,
    /// The next one, found again every year.
    #[default]
    SpringFestival,
    LabourDay,
    DragonBoat,
    MidAutumn,
    NationalDay,
    Christmas,
}

impl Preset {
    pub const ALL: [Self; 8] = [
        Self::Custom,
        Self::NewYear,
        Self::SpringFestival,
        Self::LabourDay,
        Self::DragonBoat,
        Self::MidAutumn,
        Self::NationalDay,
        Self::Christmas,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Custom => "custom",
            Self::NewYear => "newYear",
            Self::SpringFestival => "springFestival",
            Self::LabourDay => "labourDay",
            Self::DragonBoat => "dragonBoat",
            Self::MidAutumn => "midAutumn",
            Self::NationalDay => "nationalDay",
            Self::Christmas => "christmas",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == name)
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::NewYear => "元旦",
            Self::SpringFestival => "春节",
            Self::LabourDay => "劳动节",
            Self::DragonBoat => "端午节",
            Self::MidAutumn => "中秋节",
            Self::NationalDay => "国庆节",
            Self::Christmas => "圣诞节",
            Self::Custom => "倒数日",
        }
    }
}

pub const TITLE_LIMIT: usize = 120;
/// 9999-12-31 in days since 1970-01-01.
pub const LATEST: i32 = 2_932_896;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Event {
    pub preset: Preset,
    /// Custom only; at most [`TITLE_LIMIT`] bytes.
    pub title: String,
    /// Custom only: days since 1970-01-01, 0 when unset.
    pub date: i32,
    /// Custom only: the same month and day every year.
    pub yearly: bool,
    /// Custom only: count the days since the date (an anniversary).
    pub count_up: bool,
}

impl Event {
    pub fn valid(&self) -> bool {
        self.title.len() <= TITLE_LIMIT && (0..=LATEST).contains(&self.date)
    }
}

/// What the widget shows today.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Reading {
    pub title: String,
    pub target: Option<Date>,
    /// target − today: positive ahead, 0 today, negative past.
    pub days: i32,
    /// How far through the wait, 0–1: over the year before a recurring
    /// day, the 100 days before a single one.
    pub progress: f64,
    /// Counting up: the next round hundred of days and how far off it is.
    pub count_up: bool,
    pub milestone: i32,
    pub to_milestone: i32,
}

/// The next `month`-`day` from `today` on (today included); the 29th of
/// February falls back to the 28th in other years.
fn fixed(today: Date, month: i32, day: i32) -> Option<Date> {
    let on = |year: i32| {
        let last = lume_calendar::date::days_in_month(year, month);
        Date::new(year, month, day.min(last))
    };
    let this = on(today.year);
    let next = if this < today {
        on(today.year + 1)
    } else {
        this
    };
    next.is_valid().then_some(next)
}

/// The next day (today included) whose lunar date is `lunar`.
fn lunar_day(today: Date, lunar: &str) -> Option<Date> {
    (0..400)
        .map_while(|offset| today.add_days(offset))
        .find(|d| lunar::lookup(*d).date == lunar)
}

pub fn target(event: &Event, today: Date) -> Option<Date> {
    match event.preset {
        Preset::NewYear => fixed(today, 1, 1),
        Preset::SpringFestival => lunar_day(today, "正月初一"),
        Preset::LabourDay => fixed(today, 5, 1),
        Preset::DragonBoat => lunar_day(today, "五月初五"),
        Preset::MidAutumn => lunar_day(today, "八月十五"),
        Preset::NationalDay => fixed(today, 10, 1),
        Preset::Christmas => fixed(today, 12, 25),
        Preset::Custom => {
            if event.date <= 0 || event.date > LATEST {
                return None;
            }
            let chosen = Date::from_epoch_days(event.date)?;
            if event.yearly && !event.count_up {
                fixed(today, chosen.month, chosen.day)
            } else {
                Some(chosen)
            }
        }
    }
}

pub fn read(event: &Event, today: Date) -> Reading {
    let title = match event.preset {
        Preset::Custom if !event.title.is_empty() => event.title.clone(),
        p => p.title().to_owned(),
    };
    let mut r = Reading {
        title,
        ..Reading::default()
    };
    let Some(target) = target(event, today).filter(|_| today.is_valid()) else {
        return r;
    };
    r.target = Some(target);
    r.days = today.days_until(target).unwrap_or(0);
    if event.preset == Preset::Custom && event.count_up && r.days <= 0 {
        let elapsed = -r.days;
        r.count_up = true;
        r.milestone = (elapsed / 100 + 1) * 100;
        r.to_milestone = r.milestone - elapsed;
        r.progress = f64::from(elapsed % 100) / 100.0;
        return r;
    }
    let span = if event.preset != Preset::Custom || event.yearly {
        365.0
    } else {
        100.0
    };
    let days = f64::from(r.days);
    r.progress = if r.days <= 0 {
        1.0
    } else if days >= span {
        0.0
    } else {
        1.0 - days / span
    };
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holidays_come_round() {
        let today = Date::new(2026, 12, 20);
        let spring = read(&Event::default(), today);
        assert_eq!(spring.title, "春节");
        assert_eq!(spring.target, Some(Date::new(2027, 2, 6)));
        assert_eq!(spring.days, 48);
        let christmas = Event {
            preset: Preset::Christmas,
            ..Event::default()
        };
        assert_eq!(
            read(&christmas, Date::new(2026, 12, 26)).target,
            Some(Date::new(2027, 12, 25))
        );
        assert_eq!(read(&christmas, Date::new(2026, 12, 25)).days, 0);
    }

    #[test]
    fn own_dates_counted_down_and_up() {
        let today = Date::new(2026, 12, 20);
        let unset = read(
            &Event {
                preset: Preset::Custom,
                ..Event::default()
            },
            today,
        );
        assert_eq!((unset.title.as_str(), unset.target), ("倒数日", None));
        let exam = Event {
            preset: Preset::Custom,
            title: "期末考试".into(),
            date: Date::new(2027, 1, 9).days_since_epoch().unwrap(),
            ..Event::default()
        };
        let r = read(&exam, today);
        assert_eq!((r.days, (r.progress * 100.0).round()), (20, 80.0));
        let together = Event {
            preset: Preset::Custom,
            date: Date::new(2026, 3, 1).days_since_epoch().unwrap(),
            count_up: true,
            yearly: true,
            ..Event::default()
        };
        let r = read(&together, today);
        assert!(r.count_up);
        assert_eq!((r.days, r.milestone, r.to_milestone), (-294, 300, 6));
        let leap = Event {
            preset: Preset::Custom,
            date: Date::new(2024, 2, 29).days_since_epoch().unwrap(),
            yearly: true,
            ..Event::default()
        };
        assert_eq!(read(&leap, today).target, Some(Date::new(2027, 2, 28)));
    }
}

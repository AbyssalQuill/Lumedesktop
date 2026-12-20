//! The lunar calendar (`core/calendar/lunar_calendar.cpp`), read from the
//! original's tables packed by `tools/lunar-data.py`.

use std::sync::OnceLock;

use crate::date::Date;

static DATA: &[u8] = include_bytes!("../data/lunar.bin");

/// A day of an official holiday schedule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Holiday {
    pub name: &'static str,
    /// A make-up working day (调休上班) rather than a day off.
    pub work: bool,
}

/// What the lunar calendar says about one day.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Lunar {
    /// The short label a calendar cell shows (a festival, a solar term,
    /// the lunar month on its first day, else the lunar day).
    pub label: &'static str,
    /// "腊月初一".
    pub date: &'static str,
    pub festivals: Vec<&'static str>,
    pub solar_term: &'static str,
    /// Only schedules the source published, never predictions.
    pub holiday: Option<Holiday>,
}

struct Tables {
    strings: &'static [u8],
    offsets: usize,
    items: usize,
    lists: usize,
    holidays: usize,
    details: usize,
    days: usize,
    day_count: usize,
}

fn u16_at(at: usize) -> u16 {
    u16::from_le_bytes([DATA[at], DATA[at + 1]])
}

fn u32_at(at: usize) -> u32 {
    u32::from_le_bytes([DATA[at], DATA[at + 1], DATA[at + 2], DATA[at + 3]])
}

fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| {
        assert_eq!(&DATA[..4], b"LUNR", "lunar data");
        let count = |n: usize| u32_at(8 + 4 * n) as usize;
        let start = 36;
        let offsets = start + count(0);
        let items = offsets + 4 * count(1);
        let lists = items + 2 * count(2);
        let holidays = lists + 4 * count(3);
        let details = holidays + 4 * count(4);
        let days = details + 10 * count(5);
        assert_eq!(days + 2 * count(6), DATA.len(), "lunar data size");
        Tables {
            strings: &DATA[start..offsets],
            offsets,
            items,
            lists,
            holidays,
            details,
            days,
            day_count: count(6),
        }
    })
}

fn string(t: &Tables, index: u16) -> &'static str {
    let from = u32_at(t.offsets + 4 * usize::from(index)) as usize;
    let rest = &t.strings[from..];
    let end = rest.iter().position(|b| *b == 0).unwrap_or(rest.len());
    std::str::from_utf8(&rest[..end]).unwrap_or("")
}

/// The lunar details of `date`; empty outside 1900-01-01 … 2100-12-31.
pub fn lookup(date: Date) -> Lunar {
    let t = tables();
    let Some(index) = Date::new(1900, 1, 1).days_until(date) else {
        return Lunar::default();
    };
    let Ok(index) = usize::try_from(index) else {
        return Lunar::default();
    };
    if index >= t.day_count {
        return Lunar::default();
    }
    let d = t.details + 10 * usize::from(u16_at(t.days + 2 * index));
    let field = |n: usize| u16_at(d + 2 * n);
    let list = t.lists + 4 * usize::from(field(2));
    let (first, count) = (usize::from(u16_at(list)), usize::from(u16_at(list + 2)));
    let festivals = (first..first + count)
        .map(|i| string(t, u16_at(t.items + 2 * i)))
        .collect();
    let holiday = match field(4) {
        0 => None,
        h => {
            let at = t.holidays + 4 * usize::from(h);
            Some(Holiday {
                name: string(t, u16_at(at)),
                work: u16_at(at + 2) != 0,
            })
        }
    };
    Lunar {
        label: string(t, field(0)),
        date: string(t, field(1)),
        festivals,
        solar_term: string(t, field(3)),
        holiday,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_days() {
        let first = lookup(Date::new(1900, 1, 1));
        assert_eq!((first.label, first.date), ("元旦节", "腊月初一"));
        let spring = lookup(Date::new(2026, 2, 17));
        assert_eq!(spring.date, "正月初一");
        assert!(spring.festivals.contains(&"春节"), "{spring:?}");
        let winter = lookup(Date::new(2026, 12, 22));
        assert_eq!(winter.solar_term, "冬至");
        assert!(lookup(Date::new(2101, 1, 1)).label.is_empty());
        assert!(lookup(Date::new(1899, 12, 31)).label.is_empty());
        let last = lookup(Date::new(2100, 12, 31));
        assert!(!last.date.is_empty());
    }

    #[test]
    fn holiday_schedules() {
        // The 2025 National Day break, and its make-up working day.
        let off = lookup(Date::new(2025, 10, 1)).holiday.expect("holiday");
        assert!(!off.work);
        let work = lookup(Date::new(2025, 9, 28)).holiday.expect("make-up day");
        assert!(work.work);
    }
}

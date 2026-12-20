//! The almanac (黄历): each day's year, month and day cycles, what it suits
//! (宜) and what it doesn't (忌), and the lucky directions
//! (`core/almanac/almanac.cpp`). The original's tables, packed by
//! `tools/almanac-data.py`: exact lunar-javascript 1.7.7 results for
//! 1900–2100, no predictions and no substitutes.

use std::sync::OnceLock;

use crate::date::Date;

static DATA: &[u8] = include_bytes!("../data/almanac.bin");

/// Where the day's gods are: 财神, 喜神, 福神, 阳贵人.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Directions {
    pub wealth: &'static str,
    pub joy: &'static str,
    pub fortune: &'static str,
    pub yang_noble: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Day {
    /// "冬月十二".
    pub lunar_date: &'static str,
    /// "丙午年(马)".
    pub year: &'static str,
    /// "庚子月 丁巳日 周日".
    pub cycle: String,
    pub yi: Vec<&'static str>,
    pub ji: Vec<&'static str>,
    pub directions: Directions,
}

/// By the day's heavenly stem, as the original's table.
const DIRECTIONS: [(&str, [&str; 4]); 10] = [
    ("甲", ["东北", "东北", "正北", "西南"]),
    ("乙", ["东北", "西北", "西南", "西南"]),
    ("丙", ["西南", "西南", "西北", "正西"]),
    ("丁", ["西南", "正南", "东南", "西北"]),
    ("戊", ["正北", "东南", "东北", "东北"]),
    ("己", ["正北", "东北", "正北", "正北"]),
    ("庚", ["正东", "西北", "西南", "正南"]),
    ("辛", ["正东", "西南", "西北", "东北"]),
    ("壬", ["正南", "正南", "东南", "正东"]),
    ("癸", ["正南", "东南", "东北", "东南"]),
];
const WEEK: [&str; 7] = ["日", "一", "二", "三", "四", "五", "六"];

struct Tables {
    strings: &'static [u8],
    offsets: usize,
    years: usize,
    cycles: usize,
    items: usize,
    lists: usize,
    day_cycles: usize,
    day_lists: usize,
    days: usize,
}

fn u16_at(at: usize) -> usize {
    usize::from(u16::from_le_bytes([DATA[at], DATA[at + 1]]))
}

fn u32_at(at: usize) -> usize {
    u32::from_le_bytes([DATA[at], DATA[at + 1], DATA[at + 2], DATA[at + 3]]) as usize
}

fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| {
        assert_eq!(&DATA[..4], b"ALMN", "almanac data");
        let count = |n: usize| u32_at(8 + 4 * n);
        let start = 36;
        let offsets = start + count(0);
        let years = offsets + 4 * count(1);
        let cycles = years + 2 * count(2);
        let items = cycles + 2 * count(3);
        let lists = items + 2 * count(4);
        let day_cycles = lists + 8 * count(5);
        let day_lists = day_cycles + 3 * count(6);
        assert_eq!(day_lists + 4 * count(6), DATA.len(), "almanac data size");
        Tables {
            strings: &DATA[start..offsets],
            offsets,
            years,
            cycles,
            items,
            lists,
            day_cycles,
            day_lists,
            days: count(6),
        }
    })
}

fn string(t: &Tables, index: usize) -> &'static str {
    let from = u32_at(t.offsets + 4 * index);
    let len = t.strings[from..].iter().position(|b| *b == 0).unwrap_or(0);
    std::str::from_utf8(&t.strings[from..from + len]).unwrap_or("")
}

fn activities(t: &Tables, list: usize) -> Vec<&'static str> {
    let at = t.lists + 8 * list;
    let (first, count) = (u32_at(at), u32_at(at + 4));
    (first..first + count)
        .map(|i| string(t, u16_at(t.items + 2 * i)))
        .collect()
}

/// The day's almanac, `None` outside 1900–2100.
pub fn lookup(date: Date) -> Option<Day> {
    let t = tables();
    let index = usize::try_from(Date::new(1900, 1, 1).days_until(date)?).ok()?;
    if index >= t.days {
        return None;
    }
    let cycle = |n: usize| {
        string(
            t,
            u16_at(t.cycles + 2 * usize::from(DATA[t.day_cycles + 3 * index + n])),
        )
    };
    let year_at = usize::from(DATA[t.day_cycles + 3 * index]);
    let day_cycle = cycle(2);
    let directions = DIRECTIONS
        .iter()
        .find(|(stem, _)| day_cycle.starts_with(stem))
        .map(|(_, d)| Directions {
            wealth: d[0],
            joy: d[1],
            fortune: d[2],
            yang_noble: d[3],
        })
        .unwrap_or_default();
    Some(Day {
        lunar_date: crate::lunar::lookup(date).date,
        year: string(t, u16_at(t.years + 2 * year_at)),
        cycle: format!(
            "{}月 {}日 周{}",
            cycle(1),
            day_cycle,
            WEEK[date.weekday()? as usize]
        ),
        yi: activities(t, u16_at(t.day_lists + 4 * index)),
        ji: activities(t, u16_at(t.day_lists + 4 * index + 2)),
        directions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_days() {
        let first = lookup(Date::new(1900, 1, 1)).unwrap();
        assert_eq!(first.year, "己亥年(猪)");
        assert!(first.cycle.ends_with("周一"), "{}", first.cycle);
        let today = lookup(Date::new(2026, 12, 20)).unwrap();
        assert_eq!(today.lunar_date, "冬月十二");
        assert!(today.year.starts_with("丙午年"), "{}", today.year);
        assert!(today.cycle.ends_with("周日"), "{}", today.cycle);
        assert!(!today.yi.is_empty() && !today.ji.is_empty());
        assert!(!today.directions.wealth.is_empty());
        assert!(lookup(Date::new(2100, 12, 31)).is_some());
        assert!(lookup(Date::new(2101, 1, 1)).is_none());
        assert!(lookup(Date::new(1899, 12, 31)).is_none());
    }
}

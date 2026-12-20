//! What a calendar or the to-do widget lists (`calendar_todo_view.cpp`):
//! the stored tasks plus the occurrences of repeating ones on the days
//! shown, grouped by day; time blocks laid out in lanes; and the texts
//! the original showed.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};

use lume_calendar::Date;

use crate::model::{Error, Task, project_days};
use crate::time::{Clock, Frequency, LocalDateTime, Millis, Recurrence};

/// A scheduled item placed on a day's hours (minutes from midnight).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Block {
    /// The row in [`Days::rows`].
    pub row: usize,
    pub start: f32,
    pub end: f32,
    /// Side by side with overlapping items: its lane of `lanes`.
    pub lane: usize,
    pub lanes: usize,
}

/// The tasks for a set of days.
#[derive(Debug, Clone, Default)]
pub struct Days {
    /// Stored tasks first, then the projected occurrences.
    pub rows: Vec<Task>,
    /// For each projected row (after the stored ones): its stored task.
    stored: Vec<usize>,
    stored_count: usize,
    groups: BTreeMap<Date, Vec<usize>>,
}

impl Days {
    /// The `tasks` (as stored) on `days`, repeats included.
    pub fn new(tasks: &[Task], days: &[Date], clock: &dyn Clock) -> Self {
        let mut rows = tasks.to_vec();
        let mut stored = Vec::new();
        for (i, t) in tasks.iter().enumerate() {
            for p in project_days(t, days, clock) {
                rows.push(p);
                stored.push(i);
            }
        }
        let mut groups: BTreeMap<Date, Vec<usize>> = BTreeMap::new();
        for (i, t) in rows.iter().enumerate() {
            if let (None, Some(day)) = (t.deleted, t.day) {
                groups.entry(day).or_default().push(i);
            }
        }
        // Open first; otherwise as stored.
        for list in groups.values_mut() {
            list.sort_by_key(|i| rows[*i].completed);
        }
        Self {
            stored_count: tasks.len(),
            rows,
            stored,
            groups,
        }
    }

    /// The stored task a row stands for.
    pub fn stored(&self, row: usize) -> usize {
        row.checked_sub(self.stored_count)
            .and_then(|p| self.stored.get(p).copied())
            .unwrap_or(row)
    }

    /// The day's rows, open ones first.
    pub fn day(&self, date: Date) -> &[usize] {
        self.groups.get(&date).map_or(&[], Vec::as_slice)
    }

    /// The day's rows, open first, then by start time.
    pub fn sorted(&self, date: Date) -> Vec<usize> {
        let mut list = self.day(date).to_vec();
        list.sort_by_key(|i| {
            let t = &self.rows[*i];
            (t.completed, t.schedule.map_or(Millis::MAX, |s| s.start))
        });
        list
    }

    /// The day's scheduled items on its hours, overlapping ones in lanes
    /// (each cluster of overlaps shares one lane count).
    pub fn blocks(&self, date: Date, clock: &dyn Clock) -> Vec<Block> {
        let mut blocks: Vec<Block> = self
            .sorted(date)
            .into_iter()
            .filter_map(|row| {
                let s = self.rows[row].schedule?;
                let start = clock.local(s.start)?;
                let end = clock.local(s.end);
                let minutes = |l: &LocalDateTime| (l.hour * 60 + l.minute) as f32;
                let first = if start.date == date {
                    minutes(&start)
                } else {
                    0.0
                };
                let last = end
                    .filter(|e| e.date == date)
                    .map_or(1440.0, |e| minutes(&e));
                Some(Block {
                    row,
                    start: first,
                    end: last.max(first + 15.0),
                    lane: 0,
                    lanes: 1,
                })
            })
            .collect();
        blocks.sort_by(|a, b| a.start.total_cmp(&b.start));
        let mut b = 0;
        while b < blocks.len() {
            let mut e = b;
            let mut end = blocks[b].end;
            let mut lanes = 0;
            // (end, lane) of items still running; lanes freed for reuse.
            let mut active: BinaryHeap<Reverse<(u32, usize)>> = BinaryHeap::new();
            let mut free: BinaryHeap<Reverse<usize>> = BinaryHeap::new();
            while e < blocks.len() && (e == b || blocks[e].start < end) {
                let start = blocks[e].start;
                while let Some(Reverse((until, lane))) = active.peek().copied() {
                    if until as f32 > start {
                        break;
                    }
                    active.pop();
                    free.push(Reverse(lane));
                }
                let lane = free.pop().map_or_else(
                    || {
                        lanes += 1;
                        lanes - 1
                    },
                    |Reverse(l)| l,
                );
                blocks[e].lane = lane;
                active.push(Reverse((blocks[e].end as u32, lane)));
                end = end.max(blocks[e].end);
                e += 1;
            }
            for block in &mut blocks[b..e] {
                block.lanes = lanes;
            }
            b = e;
        }
        blocks
    }
}

/// "2026-12-20 09:00", or "09:00".
pub fn date_text(t: &LocalDateTime, with_date: bool) -> String {
    if with_date {
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            t.date.year, t.date.month, t.date.day, t.hour, t.minute
        )
    } else {
        format!("{:02}:{:02}", t.hour, t.minute)
    }
}

pub fn repeat_text(r: Option<Recurrence>) -> String {
    let Some(r) = r else {
        return "不重复".into();
    };
    let n = r.interval;
    match (r.frequency, n) {
        (Frequency::Daily, 1) => "每天".into(),
        (Frequency::Weekly, 1) => "每周".into(),
        (Frequency::Monthly, 1) => "每月".into(),
        (Frequency::Weekdays, 1) => "工作日".into(),
        (Frequency::Daily, _) => format!("每 {n} 天"),
        (Frequency::Weekly, _) => format!("每 {n} 周"),
        (Frequency::Monthly, _) => format!("每 {n} 个月"),
        (Frequency::Weekdays, _) => format!("每 {n} 个工作日"),
    }
}

/// "09:00 - 10:00 · 15 分钟后开始 · 每天".
pub fn schedule_text(t: &Task, clock: &dyn Clock, now: Millis) -> String {
    let Some(s) = t.schedule else {
        return String::new();
    };
    let (Some(start), Some(end)) = (clock.local(s.start), clock.local(s.end)) else {
        return "时间不可用".into();
    };
    let status = if t.completed {
        "已完成".to_owned()
    } else if now >= s.end {
        "已结束".to_owned()
    } else if now >= s.start {
        "进行中".to_owned()
    } else {
        let minutes = (s.start - now + 59_999) / 60_000;
        if minutes <= 60 {
            format!("{minutes} 分钟后开始")
        } else {
            String::new()
        }
    };
    let mut out = format!(
        "{} - {}",
        date_text(&start, false),
        date_text(&end, start.date != end.date)
    );
    if !status.is_empty() {
        out.push_str(" · ");
        out.push_str(&status);
    }
    if t.recurrence.is_some() {
        out.push_str(" · ");
        out.push_str(&repeat_text(t.recurrence));
    }
    out
}

/// What to tell the user when a change was refused.
pub fn error_text(e: Error) -> &'static str {
    match e {
        Error::InvalidTask => "请填写 1～500 字符的标题，备注不超过 10000 字符",
        Error::InvalidTime => "时间无效、超过范围或位于夏令时跳时，请调整",
        Error::InvalidReminder => "提前分钟数需为 0～525600 的整数",
        Error::ReadOnly | Error::UnsupportedVersion => "日程数据暂不可写，请检查本地文件并重新打开",
        Error::NotFound | Error::Deleted => "日程已不存在，请重新打开清单",
        Error::LimitExceeded => "日程数据已达安全上限，未保存更改",
        Error::InvalidJson | Error::WriteFailed => "保存失败，请重试；输入已保留",
    }
}

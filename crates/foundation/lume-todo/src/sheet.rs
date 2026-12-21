//! The task editor's form (`core/todo/todo_sheet.cpp` and the native
//! sheet's `Submit`): a task as the editor shows it, and the commands that
//! save what changed.

use lume_calendar::Date;

use crate::model::{Color, Error, Patch, Reminder, Subtask, Task};
use crate::store::Command;
use crate::time::{
    Clock, Frequency, LocalDateTime, Millis, Recurrence, Schedule, resolve, valid_schedule,
};

/// The reminder choices, in minutes before the start (`kReminders`).
pub const LEADS: [i64; 7] = [0, 5, 10, 15, 30, 60, 1440];

/// The longest lead, a year in minutes.
const MAX_LEAD: i64 = 525_600;

/// The editor's reminder field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lead {
    None,
    /// Minutes before the start.
    Before(i64),
    /// An old fixed-time reminder, kept as it is ("保留原提醒").
    Keep,
}

/// A day the editor offers with one click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quick {
    Today,
    Tomorrow,
    /// The coming Saturday (today when it is Sunday, as the original did).
    Weekend,
    /// Next Monday.
    Monday,
}

impl Quick {
    pub const ALL: [Self; 4] = [Self::Today, Self::Tomorrow, Self::Weekend, Self::Monday];

    pub fn label(self) -> &'static str {
        match self {
            Self::Today => "今天",
            Self::Tomorrow => "明天",
            Self::Weekend => "本周末",
            Self::Monday => "下周一",
        }
    }

    pub fn date(self, today: Date) -> Option<Date> {
        let weekday = today.weekday()?;
        let count = match self {
            Self::Today => 0,
            Self::Tomorrow => 1,
            Self::Weekend if weekday == 0 => 0,
            Self::Weekend => 6 - weekday,
            Self::Monday => match (8 - weekday) % 7 {
                0 => 7,
                n => n,
            },
        };
        today.add_days(count)
    }
}

/// A task as the editor holds it while it is being changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub title: String,
    pub notes: String,
    pub completed: bool,
    pub color: Color,
    /// The first day.
    pub date: Date,
    pub all_day: bool,
    /// 1–366.
    pub days: i32,
    /// Hour and minute; used when not all day.
    pub start: (i32, i32),
    pub end: (i32, i32),
    pub lead: Lead,
    pub repeat: Option<Frequency>,
    pub subtasks: Vec<Subtask>,
}

fn clock_of(t: &LocalDateTime) -> (i32, i32) {
    (t.hour, t.minute)
}

impl Draft {
    /// A new task on `day`: all day, no reminder (`MakeDraft`).
    pub fn fresh(day: Date) -> Self {
        Self {
            title: String::new(),
            notes: String::new(),
            completed: false,
            color: Color::None,
            date: day,
            all_day: true,
            days: 1,
            start: (9, 0),
            end: (10, 0),
            lead: Lead::None,
            repeat: None,
            subtasks: Vec::new(),
        }
    }

    /// `task` as the editor shows it (`SheetRow`); `day` stands in for a
    /// task with no date.
    pub fn of(task: &Task, day: Date, clock: &dyn Clock) -> Self {
        let mut d = Self::fresh(task.day.unwrap_or(day));
        d.title.clone_from(&task.title);
        d.notes.clone_from(&task.notes);
        d.completed = task.completed;
        d.color = task.color;
        d.repeat = task.recurrence.map(|r| r.frequency);
        d.subtasks.clone_from(&task.subtasks);
        d.lead = match task.reminder() {
            Reminder::None => Lead::None,
            Reminder::Before(ms) => Lead::Before(ms / 60_000),
            Reminder::At(_) => Lead::Keep,
        };
        if let Some(s) = task.schedule
            && let (Some(a), Some(b)) = (clock.local(s.start), clock.local(s.end))
        {
            let span = a.date.days_until(b.date).unwrap_or(0);
            d.date = a.date;
            d.all_day = a.midnight() && b.midnight() && span > 0;
            d.days = if d.all_day {
                span
            } else {
                span + i32::from(!(b.midnight() && span > 0))
            }
            .clamp(1, 366);
            if !d.all_day {
                d.start = clock_of(&a);
                d.end = clock_of(&b);
            }
        }
        d
    }

    /// The span from the form (`FullSchedule`): whole days, or a start
    /// and end time over one or more days. On one day an end not after
    /// the start rolls over to the next morning.
    pub fn schedule(&self, clock: &dyn Clock) -> Option<Schedule> {
        if !(1..=366).contains(&self.days) {
            return None;
        }
        let (from, to) = if self.all_day {
            (
                LocalDateTime::at(self.date, 0, 0),
                LocalDateTime::at(self.date.add_days(self.days)?, 0, 0),
            )
        } else {
            let extra = i32::from(self.days == 1 && self.end <= self.start);
            let last = self.date.add_days(self.days - 1 + extra)?;
            (
                LocalDateTime::at(self.date, self.start.0, self.start.1),
                LocalDateTime::at(last, self.end.0, self.end.1),
            )
        };
        let s = Schedule {
            start: resolve(&from, clock)?,
            end: resolve(&to, clock)?,
        };
        valid_schedule(s, clock).then_some(s)
    }

    fn moved(&self, from: &Self) -> bool {
        self.date != from.date
            || self.all_day != from.all_day
            || self.days != from.days
            || (!self.all_day && (self.start != from.start || self.end != from.end))
    }

    /// What saving does (`Submit`): an add, or an update of the changed
    /// fields followed by a tick or untick. Empty when nothing changed.
    pub fn commands(
        &self,
        original: &Self,
        id: Option<&str>,
        clock: &dyn Clock,
    ) -> Result<Vec<Command>, Error> {
        let new = id.is_none();
        let mut p = Patch::default();
        if crate::model::trim(&self.title).is_empty() {
            return Err(Error::InvalidTask);
        }
        if new || self.title != original.title {
            p.title = Some(self.title.clone());
        }
        if new || self.notes != original.notes {
            p.notes = Some(self.notes.clone());
        }
        if new || self.color != original.color {
            p.color = Some(self.color);
        }
        if new || self.repeat != original.repeat {
            p.recurrence = Some(self.repeat.map(|frequency| Recurrence {
                frequency,
                interval: 1,
            }));
        }
        if new || self.subtasks != original.subtasks {
            p.subtasks = Some(self.subtasks.clone());
        }
        if new || self.lead != original.lead {
            p.reminder = match self.lead {
                Lead::None => Some(Reminder::None),
                Lead::Before(m) if (0..=MAX_LEAD).contains(&m) => {
                    Some(Reminder::Before(m * 60_000))
                }
                Lead::Before(_) => return Err(Error::InvalidReminder),
                Lead::Keep => None,
            };
        }
        if new || self.moved(original) {
            p.schedule = Some(self.schedule(clock).ok_or(Error::InvalidTime)?);
        }
        let Some(id) = id else {
            return Ok(vec![Command::Add(p)]);
        };
        let mut out = Vec::new();
        if p != Patch::default() {
            out.push(Command::Update(id.to_owned(), p));
        }
        if self.completed != original.completed {
            out.push(if self.completed {
                Command::Complete(id.to_owned())
            } else {
                Command::Restore(id.to_owned())
            });
        }
        Ok(out)
    }

    /// The line under the schedule (`ScheduleHint`).
    pub fn hint(&self, today: Date) -> String {
        let day = |d: Date| {
            if d == today {
                "今天".to_owned()
            } else {
                format!("{}月{}日", d.month, d.day)
            }
        };
        let last = self.date.add_days(self.days - 1).unwrap_or(self.date);
        if self.all_day {
            return if self.days == 1 {
                format!("全天 · 结束于 {}", day(last))
            } else {
                format!(
                    "全天 · {} 至 {}，共 {} 天",
                    day(self.date),
                    day(last),
                    self.days
                )
            };
        }
        let end_day = if self.days == 1 && self.end <= self.start {
            self.date.add_days(1).unwrap_or(last)
        } else {
            last
        };
        let clock = |(h, m): (i32, i32)| format!("{h:02}:{m:02}");
        let ends = if end_day == self.date {
            clock(self.end)
        } else {
            format!("{} {}", day(end_day), clock(self.end))
        };
        format!("{} {} – {}", day(self.date), clock(self.start), ends)
    }
}

/// A reminder choice's words.
pub fn lead_text(lead: Lead) -> String {
    match lead {
        Lead::None => "不提醒".into(),
        Lead::Before(0) => "开始时".into(),
        Lead::Before(60) => "提前 1 小时".into(),
        Lead::Before(1440) => "提前 1 天".into(),
        Lead::Before(m) => format!("提前 {m} 分钟"),
        Lead::Keep => "保留原提醒".into(),
    }
}

/// A repeat choice's words (the editor's short ones).
pub fn repeat_choice(f: Option<Frequency>) -> &'static str {
    match f {
        None => "不重复",
        Some(Frequency::Daily) => "每天",
        Some(Frequency::Weekdays) => "工作日",
        Some(Frequency::Weekly) => "每周",
        Some(Frequency::Monthly) => "每月",
    }
}

/// The repeat choices in the editor's order.
pub const REPEATS: [Option<Frequency>; 5] = [
    None,
    Some(Frequency::Daily),
    Some(Frequency::Weekdays),
    Some(Frequency::Weekly),
    Some(Frequency::Monthly),
];

/// The reminder choices for `current` (`CreateControls`): the fixed list,
/// plus the task's own lead when it is not on it, plus "keep" for an old
/// fixed-time reminder.
pub fn leads(current: Lead) -> Vec<Lead> {
    let mut out = vec![Lead::None];
    out.extend(LEADS.iter().map(|&m| Lead::Before(m)));
    if let Lead::Before(m) = current
        && !LEADS.contains(&m)
    {
        out.push(current);
    }
    if current == Lead::Keep {
        out.push(Lead::Keep);
    }
    out
}

/// A new step's id (`"s" + ticks + "-" + n`).
pub fn step_id(now: Millis, n: u64) -> String {
    format!("s{now}-{n}")
}

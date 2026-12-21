//! Tasks and the rules for changing them (`core/todo/todo_model.cpp`,
//! `todo_types.h`, `todo_state.h`).

use lume_calendar::Date;
use serde_json::{Map, Value};

use crate::time::{
    self, Clock, Millis, Recurrence, Schedule, is_midnight, next_occurrence, valid_schedule,
    valid_timestamp,
};

/// The calendar's colour labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Color {
    #[default]
    None,
    Red,
    Orange,
    Yellow,
    Green,
    Blue,
}

impl Color {
    pub const ALL: [Self; 6] = [
        Self::None,
        Self::Red,
        Self::Orange,
        Self::Yellow,
        Self::Green,
        Self::Blue,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Red => "red",
            Self::Orange => "orange",
            Self::Yellow => "yellow",
            Self::Green => "green",
            Self::Blue => "blue",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.name() == name)
    }

    /// The label's colour (`0xRRGGBB`), none for [`Color::None`].
    pub fn rgb(self) -> Option<u32> {
        match self {
            Self::None => None,
            Self::Red => Some(0x00ff_6961),
            Self::Orange => Some(0x00ff_a348),
            Self::Yellow => Some(0x00f5_d65c),
            Self::Green => Some(0x006b_d89b),
            Self::Blue => Some(0x0065_b4ff),
        }
    }
}

/// When a task reminds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Reminder {
    #[default]
    None,
    /// This long before the schedule's start; moves with it.
    Before(Millis),
    /// At a fixed time, from files of an older kind; kept, not offered.
    At(Millis),
}

/// One small step of a task.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Subtask {
    pub id: String,
    pub title: String,
    pub completed: bool,
}

pub(crate) const SCHEDULE_TAG: &str = "lume:calendar-schedule:";
pub(crate) const COLOR_TAG: &str = "lume:calendar-color:";
/// A minute short of a year: the longest a reminder can lead.
pub const MAX_LEAD: Millis = 525_600 * 60_000;

#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub notes: String,
    pub completed: bool,
    pub due: Option<Millis>,
    pub reminder_at: Option<Millis>,
    pub deleted: Option<Millis>,
    pub completed_at: Option<Millis>,
    pub schedule: Option<Schedule>,
    pub color: Color,
    pub recurrence: Option<Recurrence>,
    pub subtasks: Vec<Subtask>,
    pub created: Millis,
    pub updated: Millis,
    pub revision: i64,
    /// The local day it is listed under.
    pub day: Option<Date>,
    /// A later occurrence of a repeating task, computed, never stored. Its
    /// id is the stored task's, so commands act on the whole series.
    pub projected: bool,
    pub(crate) tags: Vec<String>,
    pub(crate) sort_key: f64,
    /// Everything else the file had for it, kept as it was.
    pub(crate) rest: Map<String, Value>,
    pub(crate) recurrence_changed: bool,
    pub(crate) subtasks_changed: bool,
    pub(crate) reset_subtasks: bool,
}

impl Task {
    pub(crate) fn blank(id: String) -> Self {
        Self {
            id,
            title: String::new(),
            notes: String::new(),
            completed: false,
            due: None,
            reminder_at: None,
            deleted: None,
            completed_at: None,
            schedule: None,
            color: Color::None,
            recurrence: None,
            subtasks: Vec::new(),
            created: 0,
            updated: 0,
            revision: 0,
            day: None,
            projected: false,
            tags: Vec::new(),
            sort_key: 0.0,
            rest: Map::new(),
            recurrence_changed: false,
            subtasks_changed: false,
            reset_subtasks: false,
        }
    }

    /// The reminder, read from its time and the schedule.
    pub fn reminder(&self) -> Reminder {
        match (self.reminder_at, self.schedule) {
            (None, _) => Reminder::None,
            (Some(at), Some(s)) if at <= s.start => Reminder::Before(s.start - at),
            (Some(at), _) => Reminder::At(at),
        }
    }

    pub(crate) fn refresh(&mut self, clock: &dyn Clock) {
        self.day = if self.deleted.is_some() {
            None
        } else {
            time::group_day(self.schedule, self.due, clock)
        };
    }

    /// Open, dated and repeating: has later occurrences.
    pub fn repeating(&self) -> bool {
        self.recurrence.is_some()
            && self.due.is_some()
            && !self.completed
            && self.deleted.is_none()
            && !self.projected
    }

    fn replace_tag(&mut self, prefix: &str, value: Option<String>) {
        self.tags.retain(|t| !t.starts_with(prefix));
        if let Some(v) = value {
            self.tags.push(format!("{prefix}{v}"));
        }
    }

    pub(crate) fn tag_schedule(&mut self) {
        if let Some(s) = self.schedule {
            self.replace_tag(SCHEDULE_TAG, Some(format!("[{},{}]", s.start, s.end)));
        }
    }
}

/// Unicode white space, as JavaScript's `trim` (the original's data came
/// from a web page).
fn space(c: char) -> bool {
    matches!(c, '\u{9}'..='\u{d}' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}'
        | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
}

pub fn trim(text: &str) -> String {
    text.trim_matches(space).to_owned()
}

/// Whether `text` fits in `max` UTF-16 units (the original's web limits).
pub fn fits(text: &str, max: usize) -> bool {
    text.encode_utf16().count() <= max
}

/// A change to a task; `None` fields stay as they are.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Patch {
    pub title: Option<String>,
    pub notes: Option<String>,
    pub schedule: Option<Schedule>,
    pub color: Option<Color>,
    /// [`Reminder::None`] clears it; [`Reminder::Before`] needs whole
    /// minutes up to a year; [`Reminder::At`] only keeps an old one.
    pub reminder: Option<Reminder>,
    /// `Some(None)` stops repeating.
    pub recurrence: Option<Option<Recurrence>>,
    /// At most 100, titles 1–500, ids unique.
    pub subtasks: Option<Vec<Subtask>>,
}

/// Why a command was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Error {
    InvalidTask,
    InvalidTime,
    InvalidReminder,
    NotFound,
    Deleted,
    LimitExceeded,
    ReadOnly,
    InvalidJson,
    UnsupportedVersion,
    WriteFailed,
}

pub(crate) fn apply(
    target: &mut Task,
    patch: &Patch,
    creating: bool,
    clock: &dyn Clock,
) -> Result<(), Error> {
    let mut task = target.clone();
    let old = task.reminder();
    if let Some(title) = &patch.title {
        task.title = trim(title);
    }
    if let Some(notes) = &patch.notes {
        if !fits(notes, 10_000) {
            return Err(Error::InvalidTask);
        }
        task.notes = trim(notes);
    }
    if task.title.is_empty() || !fits(&task.title, 500) {
        return Err(Error::InvalidTask);
    }
    if let Some(s) = patch.schedule {
        if !valid_schedule(s, clock) {
            return Err(Error::InvalidTime);
        }
        task.schedule = Some(s);
        task.due = Some(s.end);
        task.tag_schedule();
        if let (None, Reminder::Before(lead)) = (patch.reminder, old) {
            let at = s
                .start
                .checked_sub(lead)
                .filter(|at| valid_timestamp(*at, clock));
            task.reminder_at = Some(at.ok_or(Error::InvalidTime)?);
        }
    }
    if creating && task.schedule.is_none() {
        return Err(Error::InvalidTime);
    }
    if let Some(color) = patch.color {
        task.color = color;
        task.replace_tag(
            COLOR_TAG,
            (color != Color::None).then(|| color.name().to_owned()),
        );
    }
    match patch.reminder {
        // An old fixed reminder can only be kept, never set.
        Some(Reminder::At(at)) if creating || old != Reminder::At(at) => {
            return Err(Error::InvalidReminder);
        }
        None | Some(Reminder::At(_)) => {}
        Some(Reminder::None) => task.reminder_at = None,
        Some(Reminder::Before(lead)) => {
            let Some(s) = task.schedule else {
                return Err(Error::InvalidReminder);
            };
            if !(0..=MAX_LEAD).contains(&lead) || lead % 60_000 != 0 {
                return Err(Error::InvalidReminder);
            }
            let at = s
                .start
                .checked_sub(lead)
                .filter(|at| valid_timestamp(*at, clock));
            task.reminder_at = Some(at.ok_or(Error::InvalidTime)?);
        }
    }
    if let Some(r) = patch.recurrence {
        if r.is_some_and(|r| !(1..=365).contains(&r.interval) || task.schedule.is_none()) {
            return Err(Error::InvalidTask);
        }
        task.recurrence = r;
        task.recurrence_changed = true;
    }
    if let Some(steps) = &patch.subtasks {
        if steps.len() > 100 {
            return Err(Error::LimitExceeded);
        }
        let mut out: Vec<Subtask> = Vec::with_capacity(steps.len());
        for step in steps {
            let title = trim(&step.title);
            if step.id.is_empty()
                || !fits(&step.id, 200)
                || title.is_empty()
                || !fits(&title, 500)
                || out.iter().any(|o| o.id == step.id)
            {
                return Err(Error::InvalidTask);
            }
            out.push(Subtask {
                id: step.id.clone(),
                title,
                completed: step.completed,
            });
        }
        task.subtasks = out;
        task.subtasks_changed = true;
    }
    if task.tags.len() > 30 {
        return Err(Error::LimitExceeded);
    }
    task.refresh(clock);
    *target = task;
    Ok(())
}

/// The occurrence after `task` by `r`: due, reminder and schedule moved.
/// A due time at midnight (24:00 of the day before) stays at midnight.
pub fn next_instance(task: &Task, r: Recurrence, clock: &dyn Clock) -> Option<Task> {
    let due = task.due?;
    let midnight = is_midnight(due, clock)?;
    let plan = if midnight { due.checked_sub(1)? } else { due };
    let next_due = next_occurrence(plan, r, clock)?.checked_add(i64::from(midnight))?;
    if !valid_timestamp(next_due, clock) {
        return None;
    }
    let mut next = task.clone();
    next.due = Some(next_due);
    if let Some(at) = task.reminder_at {
        next.reminder_at = Some(next_occurrence(at, r, clock)?);
    }
    if let Some(s) = task.schedule {
        let delta = next_due - due;
        let moved = Schedule {
            start: s.start.checked_add(delta)?,
            end: s.end.checked_add(delta)?,
        };
        if !valid_schedule(moved, clock) {
            return None;
        }
        next.schedule = Some(moved);
    }
    next.day = time::group_day(next.schedule, next.due, clock);
    Some(next)
}

/// Later occurrences of an open repeating task starting no later than
/// `until`, at most `limit`.
pub fn project(task: &Task, until: Millis, limit: usize, clock: &dyn Clock) -> Vec<Task> {
    let mut out = Vec::new();
    let Some(r) = task.recurrence.filter(|_| task.repeating()) else {
        return out;
    };
    let mut current = task.clone();
    while out.len() < limit {
        let Some(mut next) = next_instance(&current, r, clock) else {
            break;
        };
        if next
            .schedule
            .map_or(next.due.unwrap_or(Millis::MAX), |s| s.start)
            > until
        {
            break;
        }
        next.projected = true;
        out.push(next.clone());
        current = next;
    }
    out
}

/// The occurrences falling on the given days only. Daily and weekly series
/// jump close to the first day in large steps, so old series stay cheap.
pub fn project_days(task: &Task, days: &[Date], clock: &dyn Clock) -> Vec<Task> {
    let mut out = Vec::new();
    let Some(r) = task.recurrence.filter(|_| task.repeating()) else {
        return out;
    };
    let mut wanted: Vec<Date> = days.iter().copied().filter(|d| d.is_valid()).collect();
    wanted.sort_unstable();
    wanted.dedup();
    let (Some(&first), Some(&last)) = (wanted.first(), wanted.last()) else {
        return out;
    };
    let mut cursor = task.clone();
    if matches!(
        r.frequency,
        time::Frequency::Daily | time::Frequency::Weekly
    ) {
        let step = 86_400_000
            * i64::from(r.interval)
            * if r.frequency == time::Frequency::Weekly {
                7
            } else {
                1
            };
        let start = cursor.schedule.map_or(cursor.due.unwrap_or(0), |s| s.start);
        let from = time::resolve(&time::LocalDateTime::at(first, 0, 0), clock);
        let mut skip = from
            .filter(|f| *f > start)
            .map_or(0, |f| ((f - start) / step - 2).max(0));
        while skip > 0 {
            let count = skip.min(i64::from(365 / r.interval));
            let chunk = Recurrence {
                frequency: r.frequency,
                interval: r.interval * count as i32,
            };
            let Some(next) = next_instance(&cursor, chunk, clock) else {
                break;
            };
            cursor = next;
            skip -= count;
        }
    }
    while let Some(next) = next_instance(&cursor, r, clock) {
        let (Some(day), Some(due)) = (next.day, next.due) else {
            break;
        };
        if due <= cursor.due.unwrap_or(Millis::MIN) || day > last {
            break;
        }
        if wanted.binary_search(&day).is_ok() {
            let mut row = next.clone();
            row.projected = true;
            out.push(row);
        }
        cursor = next;
    }
    out
}

/// Adds the occurrences of repeating tasks whose reminder fell in the last
/// day, and each one's next reminder.
pub fn add_reminder_occurrences(tasks: &mut Vec<Task>, now: Millis, clock: &dyn Clock) {
    for i in 0..tasks.len() {
        let task = &tasks[i];
        let (Some(r), Some(at)) = (task.recurrence, task.reminder_at) else {
            continue;
        };
        if !task.repeating() || at > now {
            continue;
        }
        let mut cursor = task.clone();
        for _ in 0..40_000 {
            let Some(next) = next_instance(&cursor, r, clock) else {
                break;
            };
            let Some(at) = next.reminder_at else { break };
            if at >= now - 86_400_000 {
                let mut row = next.clone();
                row.projected = true;
                tasks.push(row);
                if at > now {
                    break;
                }
            }
            cursor = next;
        }
    }
}

/// Marks a task done. A repeating one leaves its next occurrence, under
/// `next_id`: for a schedule completed late, the first that has not ended.
pub(crate) fn complete(
    target: &mut Task,
    now: Millis,
    next_id: &str,
    clock: &dyn Clock,
) -> Result<Option<Task>, Error> {
    if target.completed {
        return Ok(None);
    }
    let mut following = None;
    if let (Some(r), Some(_)) = (target.recurrence, target.due) {
        let mut view = next_instance(target, r, clock);
        let mut steps = 0;
        while let Some(v) = &view {
            if target.schedule.is_none() || v.due.is_none_or(|d| d > now) || steps >= 40_000 {
                break;
            }
            view = next_instance(v, r, clock);
            steps += 1;
        }
        let view = view.ok_or(Error::InvalidTime)?;
        let mut next = target.clone();
        next_id.clone_into(&mut next.id);
        next.due = view.due;
        next.reminder_at = view.reminder_at;
        next.schedule = view.schedule;
        next.created = now;
        next.updated = now;
        next.revision = 0;
        next.completed = false;
        next.completed_at = None;
        next.deleted = None;
        next.reset_subtasks = true;
        for step in &mut next.subtasks {
            step.completed = false;
        }
        next.tag_schedule();
        next.refresh(clock);
        following = Some(next);
    }
    target.completed = true;
    target.updated = now;
    target.completed_at = Some(now);
    target.refresh(clock);
    Ok(following)
}

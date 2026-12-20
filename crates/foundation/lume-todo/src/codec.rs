//! `todo-data.json`, the original's file (`core/todo/todo_json_codec.cpp`):
//!
//! ```json
//! {"version":1,"revision":0,"tasks":[{"id":"…","title":"…","notes":"",
//!   "status":"open","dueAt":…,"reminderAt":null,"deletedAt":null,
//!   "completedAt":null,"createdAt":…,"updatedAt":…,"revision":0,
//!   "tags":["lume:calendar-schedule:[start,end]","lume:calendar-color:red"],
//!   "sortKey":…,"priority":"none","listId":"default","recurrence":null,
//!   "subtasks":[]}],"outbox":[]}
//! ```
//!
//! The schedule and colour ride in tags, as the original kept them. Every
//! key Lume does not know, in the file or in a task, is written back as it
//! was. A file that breaks the rules is not read (and not overwritten).

use std::collections::HashSet;

use serde_json::{Map, Value, json};

use crate::model::{COLOR_TAG, Color, Error, SCHEDULE_TAG, Subtask, Task, fits, trim};
use crate::time::{
    Clock, Frequency, Millis, Recurrence, Schedule, valid_schedule, valid_timestamp,
};

pub const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_DEPTH: usize = 48;

/// The whole file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct State {
    pub revision: i64,
    pub tasks: Vec<Task>,
    /// Sync operations of the original's account sync, kept as they were.
    pub(crate) outbox: Vec<Value>,
    pub(crate) rest: Map<String, Value>,
    /// The file had the outbox inside (else it may be in `todo-outbox.json`).
    pub(crate) inline_outbox: bool,
}

fn depth_ok(text: &str) -> bool {
    let (mut depth, mut quoted, mut escape) = (0usize, false, false);
    for c in text.bytes() {
        if quoted {
            match (escape, c) {
                (true, _) => escape = false,
                (false, b'\\') => escape = true,
                (false, b'"') => quoted = false,
                _ => {}
            }
        } else {
            match c {
                b'"' => quoted = true,
                b'{' | b'[' => {
                    depth += 1;
                    if depth > MAX_DEPTH {
                        return false;
                    }
                }
                b'}' | b']' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
    }
    true
}

/// A whole number, from an integer or an integral float.
fn integer(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| {
        let f = v.as_f64()?;
        (f.is_finite() && f.trunc() == f && f >= i64::MIN as f64 && f <= i64::MAX as f64)
            .then_some(f as i64)
    })
}

fn stamp(o: &Map<String, Value>, key: &str, clock: &dyn Clock) -> Result<Option<Millis>, Error> {
    match o.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => integer(v)
            .filter(|ms| valid_timestamp(*ms, clock))
            .map(Some)
            .ok_or(Error::InvalidTime),
    }
}

fn text(o: &Map<String, Value>, key: &str, fallback: &str) -> Result<String, Error> {
    match o.get(key) {
        None => Ok(fallback.to_owned()),
        Some(Value::String(s)) => Ok(s.clone()),
        _ => Err(Error::InvalidTask),
    }
}

fn read_schedule(tags: &[String], clock: &dyn Clock) -> Option<Schedule> {
    let tag = tags.iter().find_map(|t| t.strip_prefix(SCHEDULE_TAG))?;
    let pair: Value = serde_json::from_str(tag).ok()?;
    let [start, end] = pair.as_array()?.as_slice() else {
        return None;
    };
    let s = Schedule {
        start: integer(start)?,
        end: integer(end)?,
    };
    valid_schedule(s, clock).then_some(s)
}

fn read_recurrence(o: &Map<String, Value>) -> Option<Recurrence> {
    let r = o.get("recurrence")?.as_object()?;
    let frequency = match r.get("frequency")?.as_str()? {
        "daily" => Frequency::Daily,
        "weekly" => Frequency::Weekly,
        "weekdays" => Frequency::Weekdays,
        "monthly" => Frequency::Monthly,
        _ => return None,
    };
    let interval = r
        .get("interval")
        .and_then(Value::as_f64)
        .filter(|f| f.is_finite())
        .map_or(1, |f| f.trunc().clamp(1.0, 365.0) as i32);
    Some(Recurrence {
        frequency,
        interval,
    })
}

fn frequency_name(f: Frequency) -> &'static str {
    match f {
        Frequency::Daily => "daily",
        Frequency::Weekly => "weekly",
        Frequency::Weekdays => "weekdays",
        Frequency::Monthly => "monthly",
    }
}

const KNOWN: [&str; 13] = [
    "id",
    "title",
    "notes",
    "status",
    "dueAt",
    "reminderAt",
    "deletedAt",
    "completedAt",
    "createdAt",
    "updatedAt",
    "revision",
    "tags",
    "sortKey",
];

fn read_task(v: &Value, clock: &dyn Clock) -> Result<Task, Error> {
    let o = v.as_object().ok_or(Error::InvalidTask)?;
    let id = text(o, "id", "")?;
    if id.is_empty() || !fits(&id, 500) {
        return Err(Error::InvalidTask);
    }
    let mut t = Task::blank(id);
    t.title = trim(&text(o, "title", "")?);
    t.notes = text(o, "notes", "")?;
    if !fits(&t.notes, 10_000) {
        return Err(Error::InvalidTask);
    }
    t.notes = trim(&t.notes);
    if t.title.is_empty() || !fits(&t.title, 500) {
        return Err(Error::InvalidTask);
    }
    t.completed = text(o, "status", "open")? == "completed";
    t.due = stamp(o, "dueAt", clock)?;
    t.reminder_at = stamp(o, "reminderAt", clock)?;
    t.deleted = stamp(o, "deletedAt", clock)?;
    t.completed_at = stamp(o, "completedAt", clock)?;
    t.created = stamp(o, "createdAt", clock)?.unwrap_or(0);
    t.updated = stamp(o, "updatedAt", clock)?.unwrap_or(t.created);
    if let Some(r) = o.get("revision") {
        t.revision = integer(r).filter(|r| *r >= 0).ok_or(Error::InvalidTask)?;
    }
    if let Some(tags) = o.get("tags") {
        let tags = tags.as_array().ok_or(Error::LimitExceeded)?;
        if tags.len() > 30 {
            return Err(Error::LimitExceeded);
        }
        for tag in tags {
            let tag = tag.as_str().ok_or(Error::InvalidTask)?;
            if !fits(tag, 10_000) {
                return Err(Error::InvalidTask);
            }
            if tag
                .strip_prefix(SCHEDULE_TAG)
                .is_some_and(|rest| !depth_ok(rest))
            {
                return Err(Error::LimitExceeded);
            }
            t.tags.push(tag.to_owned());
        }
    }
    if o.get("subtasks")
        .is_some_and(|s| s.as_array().is_none_or(|a| a.len() > 100))
    {
        return Err(Error::LimitExceeded);
    }
    t.sort_key = o
        .get("sortKey")
        .and_then(Value::as_f64)
        .unwrap_or(t.created as f64);
    if !t.sort_key.is_finite() {
        return Err(Error::InvalidTask);
    }
    t.schedule = read_schedule(&t.tags, clock);
    t.color = t
        .tags
        .iter()
        .find_map(|tag| tag.strip_prefix(COLOR_TAG).and_then(Color::parse))
        .unwrap_or_default();
    t.recurrence = read_recurrence(o);
    // Steps Lume cannot read stay in the kept JSON.
    t.subtasks = o
        .get("subtasks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|s| {
            Some(Subtask {
                id: s.get("id")?.as_str()?.to_owned(),
                title: s.get("title")?.as_str()?.to_owned(),
                completed: s.get("completed").and_then(Value::as_bool).unwrap_or(false),
            })
        })
        .collect();
    t.rest.clone_from(o);
    for key in KNOWN {
        t.rest.remove(key);
    }
    t.refresh(clock);
    Ok(t)
}

fn optional(v: Option<Millis>) -> Value {
    v.map_or(Value::Null, Value::from)
}

pub(crate) fn write_task(t: &Task) -> Value {
    let mut v = t.rest.clone();
    let mut set = |k: &str, value: Value| {
        v.insert(k.into(), value);
    };
    set("id", t.id.clone().into());
    set("title", t.title.clone().into());
    set("notes", t.notes.clone().into());
    set(
        "status",
        if t.completed { "completed" } else { "open" }.into(),
    );
    set("dueAt", optional(t.due));
    set("reminderAt", optional(t.reminder_at));
    set("deletedAt", optional(t.deleted));
    set("completedAt", optional(t.completed_at));
    set("createdAt", t.created.into());
    set("updatedAt", t.updated.into());
    set("revision", t.revision.into());
    set("tags", t.tags.clone().into());
    v.entry("sortKey").or_insert_with(|| json!(t.sort_key));
    v.entry("priority").or_insert_with(|| json!("none"));
    v.entry("listId").or_insert_with(|| json!("default"));
    if t.recurrence_changed {
        let r = t.recurrence.map_or(
            Value::Null,
            |r| json!({"frequency": frequency_name(r.frequency), "interval": r.interval}),
        );
        v.insert("recurrence".into(), r);
    } else {
        v.entry("recurrence").or_insert(Value::Null);
    }
    let steps = v.entry("subtasks").or_insert_with(|| json!([]));
    if t.subtasks_changed {
        // Surviving steps keep their unknown fields; removed ones go.
        let old = steps.as_array().cloned().unwrap_or_default();
        *steps = t
            .subtasks
            .iter()
            .map(|s| {
                let mut item = old
                    .iter()
                    .find(|o| o.get("id").and_then(Value::as_str) == Some(&s.id))
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                item.insert("id".into(), s.id.clone().into());
                item.insert("title".into(), s.title.clone().into());
                item.insert("completed".into(), s.completed.into());
                Value::Object(item)
            })
            .collect();
    }
    if t.reset_subtasks {
        for s in steps.as_array_mut().into_iter().flatten() {
            if let Some(o) = s.as_object_mut() {
                o.insert("completed".into(), false.into());
            }
        }
    }
    Value::Object(v)
}

pub fn decode(text: &str, clock: &dyn Clock) -> Result<State, Error> {
    if text.len() > MAX_BYTES || !depth_ok(text) {
        return Err(Error::LimitExceeded);
    }
    let root: Value = serde_json::from_str(text).map_err(|_| Error::InvalidJson)?;
    let o = root.as_object().ok_or(Error::InvalidJson)?;
    match o.get("version").map(integer) {
        Some(Some(1)) => {}
        Some(Some(_)) => return Err(Error::UnsupportedVersion),
        _ => return Err(Error::InvalidJson),
    }
    let mut state = State::default();
    if let Some(r) = o.get("revision") {
        state.revision = integer(r).filter(|r| *r >= 0).ok_or(Error::InvalidJson)?;
    }
    let mut ids = HashSet::new();
    for t in o
        .get("tasks")
        .and_then(Value::as_array)
        .ok_or(Error::InvalidJson)?
    {
        let task = read_task(t, clock)?;
        if !ids.insert(task.id.clone()) {
            return Err(Error::InvalidTask);
        }
        state.tasks.push(task);
    }
    state.inline_outbox = o.contains_key("outbox");
    if let Some(outbox) = o.get("outbox") {
        state
            .outbox
            .clone_from(outbox.as_array().ok_or(Error::InvalidJson)?);
    }
    state.rest.clone_from(o);
    for key in ["tasks", "outbox", "version", "revision"] {
        state.rest.remove(key);
    }
    Ok(state)
}

/// The original's separate outbox file (`todo-outbox.json`).
pub fn decode_outbox(text: &str) -> Result<Vec<Value>, Error> {
    if text.len() > MAX_BYTES || !depth_ok(text) {
        return Err(Error::LimitExceeded);
    }
    let root: Value = serde_json::from_str(text).map_err(|_| Error::InvalidJson)?;
    if root.get("version").is_some_and(|v| v != &json!(1)) {
        return Err(Error::UnsupportedVersion);
    }
    root.get("operations")
        .and_then(Value::as_array)
        .cloned()
        .ok_or(Error::InvalidJson)
}

pub fn encode(state: &State) -> Result<String, Error> {
    let mut root = state.rest.clone();
    root.insert("version".into(), 1.into());
    root.insert("revision".into(), state.revision.into());
    root.insert("tasks".into(), state.tasks.iter().map(write_task).collect());
    root.insert("outbox".into(), state.outbox.clone().into());
    let text = serde_json::to_string(&root).map_err(|_| Error::InvalidJson)?;
    if text.len() > MAX_BYTES || !depth_ok(&text) {
        return Err(Error::LimitExceeded);
    }
    Ok(text)
}

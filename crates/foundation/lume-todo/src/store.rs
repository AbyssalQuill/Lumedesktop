//! The to-do list on disk (`core/todo/todo_repository.cpp`):
//! `<data>/todo-data/local/todo-data.json`, with a `.bak` copy. Every change
//! writes a temporary file and renames it over the old one, then refreshes
//! the backup. A file that cannot be read is set aside (`.corrupt`) and the
//! backup used; if the backup cannot be written over safely the list stays
//! read-only rather than lose anything.

use std::path::{Path, PathBuf};

use crate::codec::{self, State};
use crate::model::{self, Error, Patch, Task};
use crate::time::{Clock, Millis, valid_timestamp};

/// Where the list came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// No file yet: an empty list.
    Fresh,
    Primary,
    /// The main file was unreadable: shown from its backup.
    Backup,
    /// Neither could be read: empty and read-only.
    Unavailable,
}

/// What a command does.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Add(Patch),
    Update(String, Patch),
    Complete(String),
    Restore(String),
    Delete(String),
}

#[derive(Debug)]
pub struct Store {
    dir: PathBuf,
    /// When the file was last written, as read or written here: another
    /// widget's change shows as a newer time.
    stamp: Option<std::time::SystemTime>,
    path: PathBuf,
    state: State,
    writable: bool,
    source: Source,
    /// The newest change time, so stamps keep increasing.
    last: Millis,
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(suffix);
    PathBuf::from(p)
}

impl Store {
    /// The list in `dir` (`…/todo-data/local`).
    pub fn open(dir: &Path, clock: &dyn Clock) -> Self {
        let path = dir.join("todo-data.json");
        let mut store = Self {
            dir: dir.to_path_buf(),
            stamp: modified(&path),
            path: path.clone(),
            state: State::default(),
            writable: false,
            source: Source::Unavailable,
            last: Millis::MIN,
        };
        let read = |p: &Path| -> Result<State, Error> {
            let text = std::fs::read_to_string(p).map_err(|_| Error::InvalidJson)?;
            codec::decode(&text, clock)
        };
        let backup = sibling(&path, ".bak");
        let (has_primary, has_backup) = (path.exists(), backup.exists());
        let mut unreadable = false;
        if has_primary {
            match read(&path) {
                Ok(s) => {
                    store.state = s;
                    store.source = Source::Primary;
                }
                // A newer format: leave it alone, read-only.
                Err(Error::UnsupportedVersion) => return store,
                Err(_) => {
                    if std::fs::metadata(&path).is_ok() && std::fs::read(&path).is_err() {
                        unreadable = true;
                    } else if !set_aside(&path) {
                        return store;
                    }
                }
            }
        }
        if store.source == Source::Unavailable && has_backup {
            match read(&backup) {
                Ok(s) => {
                    store.state = s;
                    store.source = Source::Backup;
                }
                Err(_) => return store,
            }
        }
        // A run that set aside the only file keeps the list read-only after.
        if !has_primary && !has_backup && !sibling(&path, ".corrupt").exists() {
            store.source = Source::Fresh;
        }
        if store.source == Source::Unavailable {
            return store;
        }
        if !store.state.inline_outbox || store.source == Source::Fresh {
            let side = dir.join("todo-outbox.json");
            if side.exists() {
                match std::fs::read_to_string(&side)
                    .map_err(|_| Error::InvalidJson)
                    .and_then(|t| codec::decode_outbox(&t))
                {
                    Ok(ops) => store.state.outbox = ops,
                    Err(_) => return store,
                }
            }
        }
        store.last = store
            .state
            .tasks
            .iter()
            .map(|t| t.updated)
            .max()
            .unwrap_or(Millis::MIN);
        // An unreadable main file may hold newer data than its backup.
        store.writable = !unreadable;
        store
    }

    /// Reads the file again if someone else changed it; `true` if so.
    pub fn refresh(&mut self, clock: &dyn Clock) -> bool {
        if modified(&self.path) == self.stamp {
            return false;
        }
        *self = Self::open(&self.dir.clone(), clock);
        true
    }

    pub fn source(&self) -> Source {
        self.source
    }

    pub fn writable(&self) -> bool {
        self.writable
    }

    /// Every stored task, deleted ones included.
    pub fn tasks(&self) -> &[Task] {
        &self.state.tasks
    }

    /// Applies `command` at `now`; `new_id` makes ids for new tasks. On
    /// success the file is written; on failure nothing changes.
    pub fn dispatch(
        &mut self,
        command: &Command,
        now: Millis,
        clock: &dyn Clock,
        new_id: &mut dyn FnMut() -> String,
    ) -> Result<bool, Error> {
        self.refresh(clock);
        if !self.writable {
            return Err(Error::ReadOnly);
        }
        let target = match command {
            Command::Add(_) => None,
            Command::Update(id, _)
            | Command::Complete(id)
            | Command::Restore(id)
            | Command::Delete(id) => {
                let i = self
                    .state
                    .tasks
                    .iter()
                    .position(|t| &t.id == id)
                    .ok_or(Error::NotFound)?;
                let t = &self.state.tasks[i];
                if t.deleted.is_some() {
                    return Err(Error::Deleted);
                }
                match command {
                    Command::Complete(_) if t.completed => return Ok(false),
                    Command::Restore(_) if !t.completed => return Ok(false),
                    _ => {}
                }
                Some(i)
            }
        };
        if !valid_timestamp(now, clock) {
            return Err(Error::InvalidTime);
        }
        let stamp = now.max(self.last.checked_add(1).ok_or(Error::InvalidTime)?);
        let mut state = self.state.clone();
        let mut fresh_id = || {
            let id = new_id();
            let taken = id.is_empty() || !model::fits(&id, 500) || state_has(&self.state, &id);
            (!taken).then_some(id).ok_or(Error::InvalidTask)
        };
        match (command, target) {
            (Command::Add(patch), _) => {
                let mut t = Task::blank(fresh_id()?);
                t.created = stamp;
                t.updated = stamp;
                t.sort_key = stamp as f64;
                model::apply(&mut t, patch, true, clock)?;
                state.tasks.push(t);
            }
            (Command::Update(_, patch), Some(i)) => {
                model::apply(&mut state.tasks[i], patch, false, clock)?;
                state.tasks[i].updated = stamp;
            }
            (Command::Complete(_), Some(i)) => {
                let id = if state.tasks[i].recurrence.is_some() && state.tasks[i].due.is_some() {
                    fresh_id()?
                } else {
                    String::new()
                };
                if let Some(next) = model::complete(&mut state.tasks[i], stamp, &id, clock)? {
                    state.tasks.push(next);
                }
            }
            (Command::Restore(_), Some(i)) => {
                let t = &mut state.tasks[i];
                t.completed = false;
                t.completed_at = None;
                t.updated = stamp;
            }
            (Command::Delete(_), Some(i)) => {
                let t = &mut state.tasks[i];
                t.deleted = Some(stamp);
                t.updated = stamp;
                t.refresh(clock);
            }
            _ => return Err(Error::NotFound),
        }
        state.inline_outbox = true;
        let text = codec::encode(&state)?;
        let pending = sibling(&self.path, ".tmp");
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(|_| Error::WriteFailed)?;
        }
        if std::fs::write(&pending, &text).is_err()
            || std::fs::rename(&pending, &self.path).is_err()
        {
            let _ = std::fs::remove_file(&pending);
            return Err(Error::WriteFailed);
        }
        // Committed: the backup is best effort.
        self.state = state;
        self.stamp = modified(&self.path);
        self.last = stamp;
        self.source = Source::Primary;
        let backup = sibling(&self.path, ".bak.tmp");
        if std::fs::write(&backup, &text).is_err()
            || std::fs::rename(&backup, sibling(&self.path, ".bak")).is_err()
        {
            let _ = std::fs::remove_file(&backup);
        }
        Ok(true)
    }
}

fn modified(path: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn state_has(state: &State, id: &str) -> bool {
    state.tasks.iter().any(|t| t.id == id)
        || state
            .outbox
            .iter()
            .any(|op| op.get("id").and_then(serde_json::Value::as_str) == Some(id))
}

/// Moves an unreadable file aside as `.corrupt`, `.corrupt.1`, ….
fn set_aside(path: &Path) -> bool {
    let mut target = sibling(path, ".corrupt");
    let mut n = 1;
    while target.exists() {
        if n == 10_000 {
            return false;
        }
        target = sibling(path, &format!(".corrupt.{n}"));
        n += 1;
    }
    std::fs::rename(path, target).is_ok()
}

/// A new task id: random, like the original's GUIDs.
pub fn new_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
    );
    let a = h.finish();
    h.write_u64(a);
    format!("{a:016X}{:016X}", h.finish())
}

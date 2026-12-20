//! The desktop arrangement the dock and the launchpad share.
//!
//! Ported from `core/dock/dock_model.cpp` (**M**). The launchpad lists the
//! desktop plus what the user added, minus what they removed; collections
//! ("收纳") gather paths into one tile, which the dock can also show.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

pub const MAX_ADDED: usize = 200;
pub const MAX_ORDER: usize = 1000;
pub const MAX_COLLECTIONS: usize = 32;
/// The prefix of a collection's key in [`Shelf::order`].
const COLLECTION: &str = "collection:";

/// Case-insensitive identity of a Windows path.
pub fn path_key(p: &Path) -> String {
    p.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

/// What search compares: NFKC-normalized, lower case (full-width letters
/// match their ASCII forms).
pub fn search_key(text: &str) -> String {
    text.nfkc().collect::<String>().to_lowercase()
}

/// Whether `name` matches `query`: every whitespace-separated term occurs
/// in it (M:463). An empty query matches everything.
pub fn matches(name: &str, query: &str) -> bool {
    let name = search_key(name);
    search_key(query)
        .split_whitespace()
        .all(|term| name.contains(term))
}

/// A launchpad folder, optionally kept on the dock.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Collection {
    pub id: String,
    pub title: String,
    pub paths: Vec<PathBuf>,
}

/// The launchpad's part of the settings file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Shelf {
    /// Paths dropped onto the launchpad from elsewhere.
    pub added: Vec<PathBuf>,
    /// Desktop items hidden from the launchpad.
    pub removed: Vec<PathBuf>,
    /// Saved arrangement: path keys and `collection:<id>` keys.
    pub order: Vec<String>,
    pub collections: Vec<Collection>,
}

/// One launchpad tile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryKind {
    Item(PathBuf),
    /// A collection's id; `preview` holds its first four members.
    Collection {
        id: String,
        preview: Vec<PathBuf>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub kind: EntryKind,
    pub name: String,
    /// Added by the user rather than found on the desktop.
    pub added: bool,
}

impl Entry {
    /// The entry's key in [`Shelf::order`].
    pub fn key(&self) -> String {
        match &self.kind {
            EntryKind::Item(path) => path_key(path),
            EntryKind::Collection { id, .. } => collection_key(id),
        }
    }

    pub fn path(&self) -> Option<&Path> {
        match &self.kind {
            EntryKind::Item(path) => Some(path),
            EntryKind::Collection { .. } => None,
        }
    }
}

pub fn collection_key(id: &str) -> String {
    format!("{COLLECTION}{id}")
}

/// A collection id: 1–64 ASCII letters, digits, `_` or `-`.
pub fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Drops empty and repeated paths (by [`path_key`]) and keeps at most `max`.
pub fn dedupe(paths: &mut Vec<PathBuf>, max: usize) {
    let mut seen = HashSet::with_capacity(paths.len());
    paths.retain(|p| {
        let k = path_key(p);
        !k.is_empty() && seen.insert(k)
    });
    paths.truncate(max);
}

impl Shelf {
    /// Clamps lists and drops duplicates and invalid collections.
    pub fn normalize(&mut self) {
        dedupe(&mut self.added, MAX_ADDED);
        dedupe(&mut self.removed, MAX_ORDER);
        self.order.truncate(MAX_ORDER);
        self.collections
            .retain(|c| valid_id(&c.id) && !c.title.trim().is_empty());
        let mut ids = HashSet::new();
        self.collections.retain(|c| ids.insert(c.id.clone()));
        self.collections.truncate(MAX_COLLECTIONS);
        for c in &mut self.collections {
            dedupe(&mut c.paths, MAX_ADDED);
        }
    }

    pub fn collection(&self, id: &str) -> Option<&Collection> {
        self.collections.iter().find(|c| c.id == id)
    }

    /// Takes `path` out of every collection.
    pub fn uncollect(&mut self, path: &Path) -> bool {
        let k = path_key(path);
        let mut changed = false;
        for c in &mut self.collections {
            let before = c.paths.len();
            c.paths.retain(|p| path_key(p) != k);
            changed |= c.paths.len() != before;
        }
        changed
    }

    /// Moves `paths` into collection `id`, out of any other collection (a
    /// path lives in one place). They are also remembered as added, so
    /// taking one out of the collection later returns it to the grid
    /// (M:775).
    pub fn collect(&mut self, id: &str, paths: &[PathBuf]) -> bool {
        if self.collection(id).is_none() || paths.is_empty() {
            return false;
        }
        for path in paths {
            self.uncollect(path);
        }
        self.added.extend(paths.iter().cloned());
        dedupe(&mut self.added, MAX_ADDED);
        let c = self
            .collections
            .iter_mut()
            .find(|c| c.id == id)
            .expect("checked above");
        c.paths.extend(paths.iter().cloned());
        dedupe(&mut c.paths, MAX_ADDED);
        true
    }

    /// Takes `path` out of collection `id`; it shows in the grid again.
    pub fn take_out(&mut self, id: &str, path: &Path) -> bool {
        let k = path_key(path);
        let Some(c) = self.collections.iter_mut().find(|c| c.id == id) else {
            return false;
        };
        let before = c.paths.len();
        c.paths.retain(|p| path_key(p) != k);
        if c.paths.len() == before {
            return false;
        }
        // Make sure it has somewhere to show (older files did not always
        // list members as added).
        self.added.push(path.to_owned());
        dedupe(&mut self.added, MAX_ADDED);
        true
    }

    /// A new empty collection, first in the grid (M:740; the session put
    /// it at the front). `false` at the limit or for a taken id.
    pub fn create_collection(&mut self, id: &str, title: &str) -> bool {
        if !valid_id(id)
            || title.trim().is_empty()
            || self.collections.len() >= MAX_COLLECTIONS
            || self.collection(id).is_some()
        {
            return false;
        }
        self.collections.push(Collection {
            id: id.to_owned(),
            title: title.to_owned(),
            paths: Vec::new(),
        });
        self.order.insert(0, collection_key(id));
        self.order.truncate(MAX_ORDER);
        true
    }

    pub fn rename_collection(&mut self, id: &str, title: &str) -> bool {
        let title = title.trim();
        match self.collections.iter_mut().find(|c| c.id == id) {
            Some(c) if !title.is_empty() && c.title != title => {
                title.clone_into(&mut c.title);
                true
            }
            _ => false,
        }
    }

    /// Deletes collection `id`; its members go back to the grid (M:759).
    /// Returns the members.
    pub fn delete_collection(&mut self, id: &str) -> Option<Vec<PathBuf>> {
        let i = self.collections.iter().position(|c| c.id == id)?;
        let c = self.collections.remove(i);
        self.added.extend(c.paths.iter().cloned());
        dedupe(&mut self.added, MAX_ADDED);
        let key = collection_key(id);
        self.order.retain(|k| *k != key);
        Some(c.paths)
    }

    /// Saves a collection's own order.
    pub fn arrange_collection(&mut self, id: &str, paths: Vec<PathBuf>) -> bool {
        match self.collections.iter_mut().find(|c| c.id == id) {
            Some(c) if c.paths != paths => {
                c.paths = paths;
                dedupe(&mut c.paths, MAX_ADDED);
                true
            }
            _ => false,
        }
    }

    /// A collection's members as entries, in its own order.
    pub fn collection_entries(&self, id: &str, name: impl Fn(&Path) -> String) -> Vec<Entry> {
        self.collection(id).map_or_else(Vec::new, |c| {
            c.paths
                .iter()
                .map(|p| Entry {
                    kind: EntryKind::Item(p.clone()),
                    name: name(p),
                    added: true,
                })
                .collect()
        })
    }

    /// Hides `path` from the launchpad: an added path is forgotten, a
    /// desktop one remembered as removed. Returns whether anything changed.
    pub fn remove(&mut self, path: &Path, on_desktop: bool) -> bool {
        let k = path_key(path);
        let before = self.added.len();
        self.added.retain(|p| path_key(p) != k);
        let mut changed = self.added.len() != before;
        if on_desktop && !self.removed.iter().any(|p| path_key(p) == k) {
            self.removed.push(path.to_owned());
            changed = true;
        }
        if changed {
            // M:868: its saved slot goes too.
            self.order
                .retain(|o| o.starts_with(COLLECTION) || path_key(Path::new(o)) != k);
        }
        changed | self.uncollect(path)
    }

    /// Adds paths dropped onto the launchpad (and shows hidden desktop
    /// items again).
    pub fn add(&mut self, paths: &[PathBuf]) -> bool {
        let before = (self.added.len(), self.removed.len());
        for path in paths {
            let k = path_key(path);
            self.removed.retain(|p| path_key(p) != k);
            self.added.push(path.clone());
        }
        dedupe(&mut self.added, MAX_ADDED);
        (self.added.len(), self.removed.len()) != before
    }

    /// What the launchpad lists, in order (M:395-449): desktop items and
    /// added paths that are not removed or collected, then one tile per
    /// collection; saved keys first in their saved order, the rest by
    /// search key and name. `name` gives a path's display name.
    pub fn entries(&self, desktop: &[PathBuf], name: impl Fn(&Path) -> String) -> Vec<Entry> {
        let dismissed: HashSet<String> = self.removed.iter().map(|p| path_key(p)).collect();
        let hidden: HashSet<String> = self
            .collections
            .iter()
            .flat_map(|c| c.paths.iter().map(|p| path_key(p)))
            .collect();
        let mut seen: HashMap<String, usize> = HashMap::new();
        let mut items: Vec<Entry> = Vec::new();
        let mut append = |path: &Path, added: bool| {
            let k = path_key(path);
            if k.is_empty() || hidden.contains(&k) {
                return;
            }
            if let Some(&i) = seen.get(&k) {
                items[i].added |= added;
                return;
            }
            seen.insert(k, items.len());
            items.push(Entry {
                kind: EntryKind::Item(path.to_owned()),
                name: name(path),
                added,
            });
        };
        // Desktop first, so a shared path keeps the file's own casing.
        for path in desktop {
            if !dismissed.contains(&path_key(path)) {
                append(path, false);
            }
        }
        for path in &self.added {
            append(path, true);
        }
        for c in &self.collections {
            items.push(Entry {
                kind: EntryKind::Collection {
                    id: c.id.clone(),
                    preview: c.paths.iter().take(4).cloned().collect(),
                },
                name: c.title.clone(),
                added: true,
            });
        }
        let rank: HashMap<String, usize> = self
            .order
            .iter()
            .enumerate()
            .rev()
            .map(|(i, key)| {
                let key = if key.starts_with(COLLECTION) {
                    key.clone()
                } else {
                    path_key(Path::new(key))
                };
                (key, i)
            })
            .collect();
        let mut keyed: Vec<(usize, String, Entry)> = items
            .into_iter()
            .map(|e| {
                let r = rank.get(&e.key()).copied().unwrap_or(self.order.len());
                (r, search_key(&e.name), e)
            })
            .collect();
        keyed.sort_by(|a, b| (a.0, &a.1, &a.2.name).cmp(&(b.0, &b.1, &b.2.name)));
        keyed.into_iter().map(|(_, _, e)| e).collect()
    }

    /// Saves `entries`' order with the one at `from` moved to `to` (M:451).
    pub fn arrange(&mut self, entries: &[Entry], from: usize, to: usize) {
        let mut keys: Vec<String> = entries.iter().map(Entry::key).collect();
        if from < keys.len() {
            let moving = keys.remove(from);
            keys.insert(to.min(keys.len()), moving);
        }
        keys.truncate(MAX_ORDER);
        self.order = keys;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The file name without `.lnk` (tests run on any OS, so split by hand).
    fn name(p: &Path) -> String {
        let s = p.to_string_lossy();
        let file = s.rsplit(['\\', '/']).next().unwrap_or_default();
        file.trim_end_matches(".lnk").to_owned()
    }

    fn paths(entries: &[Entry]) -> Vec<String> {
        entries.iter().map(|e| e.name.clone()).collect()
    }

    #[test]
    fn lists_desktop_and_added_minus_removed_and_collected() {
        let shelf = Shelf {
            added: vec!["D:\\Tools\\zed.lnk".into(), "C:\\Desk\\b.lnk".into()],
            removed: vec!["c:\\desk\\C.LNK".into()],
            order: vec![],
            collections: vec![Collection {
                id: "games".into(),
                title: "游戏".into(),
                paths: vec!["C:\\Desk\\d.lnk".into()],
            }],
        };
        let desktop: Vec<PathBuf> = ["a", "b", "c", "d"]
            .iter()
            .map(|n| PathBuf::from(format!("C:\\Desk\\{n}.lnk")))
            .collect();
        let entries = shelf.entries(&desktop, name);
        assert_eq!(paths(&entries), ["a", "b", "zed", "游戏"]);
        assert!(entries[1].added, "an added desktop path counts as added");
        assert!(matches!(
            &entries[3].kind,
            EntryKind::Collection { preview, .. } if preview.len() == 1
        ));
    }

    #[test]
    fn saved_order_first_then_by_name() {
        let mut shelf = Shelf {
            order: vec!["collection:x".into(), "C:\\Desk\\C.lnk".into()],
            collections: vec![Collection {
                id: "x".into(),
                title: "X".into(),
                paths: vec![],
            }],
            ..Shelf::default()
        };
        let desktop: Vec<PathBuf> = ["b", "c", "a"]
            .iter()
            .map(|n| PathBuf::from(format!("C:\\Desk\\{n}.lnk")))
            .collect();
        let entries = shelf.entries(&desktop, name);
        assert_eq!(paths(&entries), ["X", "c", "a", "b"]);
        shelf.arrange(&entries, 3, 0);
        assert_eq!(paths(&shelf.entries(&desktop, name)), ["b", "X", "c", "a"]);
    }

    #[test]
    fn search_needs_every_term_and_folds_width_and_case() {
        assert!(matches("Visual Studio Code", "code vis"));
        assert!(matches("ＡＢＣ 工具", "abc"));
        assert!(!matches("Visual Studio", "code"));
        assert!(matches("anything", "  "));
    }

    #[test]
    fn collections_keep_members_findable() {
        let mut shelf = Shelf::default();
        let desktop = [PathBuf::from("C:\\Desk\\a.lnk")];
        assert!(shelf.create_collection("g", "游戏"));
        assert!(!shelf.create_collection("g", "again"));
        assert!(shelf.collect("g", &desktop));
        assert_eq!(paths(&shelf.entries(&desktop, name)), ["游戏"]);
        assert!(shelf.take_out("g", &desktop[0]));
        assert_eq!(paths(&shelf.entries(&desktop, name)), ["游戏", "a"]);
        shelf.collect("g", &desktop);
        assert!(shelf.rename_collection("g", " 玩 "));
        assert_eq!(shelf.collections[0].title, "玩");
        assert_eq!(shelf.delete_collection("g").unwrap(), desktop);
        assert_eq!(paths(&shelf.entries(&desktop, name)), ["a"]);
        assert!(shelf.order.is_empty());
    }

    #[test]
    fn remove_and_add_round_trip() {
        let mut shelf = Shelf::default();
        let p = PathBuf::from("C:\\Desk\\a.lnk");
        assert!(shelf.remove(&p, true));
        assert!(!shelf.remove(&p, true));
        assert!(shelf.add(std::slice::from_ref(&p)));
        assert!(shelf.removed.is_empty());
        assert_eq!(shelf.added, [p]);
    }
}

//! What the dock shows, in order (`core/dock/dock_model.cpp:487-652`).
//!
//! Order: launchpad, Start, docked collections, pinned apps with the Lume
//! item at its saved slot, a separator and the running apps, then the
//! notification area and the control center after another separator.
//!
//! One deliberate change: a running program that belongs to a pinned item
//! is shown only once, on the pinned item, instead of a second time in the
//! running section (#12, #92, #134).

use std::path::{Path, PathBuf};

use lume_platform::{Program, TargetInfo, WindowId};

use crate::prefs::{Preferences, path_key};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Launchpad,
    StartMenu,
    Collection,
    Lume,
    Pinned,
    Separator,
    Running,
    ControlCenter,
    NotificationArea,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub kind: Kind,
    /// Pinned: the pinned path. Running: the executable. Collection: its id.
    /// Lume: Lume's executable.
    pub path: PathBuf,
    pub name: String,
    pub running: bool,
    /// Front to back.
    pub windows: Vec<WindowId>,
    /// One of `windows` is in the foreground.
    pub foreground: bool,
    /// A pinned Recycle Bin.
    pub recycle_bin: bool,
    /// The pinned target can open dropped files.
    pub opens_files: bool,
    /// Collection: up to four member paths for the mini icons.
    pub preview: Vec<PathBuf>,
}

impl Item {
    fn new(kind: Kind, path: PathBuf, name: impl Into<String>) -> Self {
        Self {
            kind,
            path,
            name: name.into(),
            running: false,
            windows: Vec::new(),
            foreground: false,
            recycle_bin: false,
            opens_files: false,
            preview: Vec::new(),
        }
    }

    /// Identity across refreshes, for animation state (`MotionKey`).
    pub fn key(&self) -> (Kind, String) {
        (self.kind, path_key(&self.path))
    }

    pub fn is_separator(&self) -> bool {
        self.kind == Kind::Separator
    }

    /// Can be dragged (reordered or dragged off).
    pub fn movable(&self) -> bool {
        matches!(
            self.kind,
            Kind::StartMenu | Kind::Lume | Kind::Pinned | Kind::Running
        )
    }

    /// Pinned apps and the Lume item reorder among themselves.
    pub fn primary(&self) -> bool {
        matches!(self.kind, Kind::Lume | Kind::Pinned)
    }

    /// Draws an application bitmap (with reflection and a running dot).
    pub fn has_bitmap(&self) -> bool {
        matches!(self.kind, Kind::Lume | Kind::Pinned | Kind::Running) && !self.recycle_bin
    }
}

/// Everything the item list depends on besides the preferences.
#[derive(Clone, Copy)]
pub struct Sources<'a> {
    pub programs: &'a [Program],
    pub describe: &'a dyn Fn(&Path) -> Option<TargetInfo>,
    pub lume_exe: &'a Path,
    /// Lume's own manager window is open.
    pub lume_open: bool,
    /// Session order of running programs (path keys), from drags.
    pub running_order: &'a [String],
}

impl std::fmt::Debug for Sources<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sources")
            .field("programs", &self.programs.len())
            .finish_non_exhaustive()
    }
}

pub fn build(prefs: &Preferences, src: Sources<'_>) -> Vec<Item> {
    let mut items = Vec::new();
    if prefs.launchpad_enabled {
        items.push(Item::new(Kind::Launchpad, PathBuf::new(), "启动台"));
    }
    if prefs.show_start_menu {
        items.push(Item::new(Kind::StartMenu, PathBuf::new(), "开始菜单"));
    }
    for id in &prefs.dock_collections {
        if let Some(c) = prefs.collection(id) {
            let mut item = Item::new(Kind::Collection, PathBuf::from(&c.id), c.title.clone());
            item.preview = c.paths.iter().take(4).cloned().collect();
            items.push(item);
        }
    }

    let mut claimed = vec![false; src.programs.len()];
    let mut pinned: Vec<Item> = prefs
        .pinned
        .iter()
        .map(|path| {
            let info = (src.describe)(path);
            let name = info
                .as_ref()
                .map_or_else(|| file_stem(path), |i| i.name.clone());
            let mut item = Item::new(Kind::Pinned, path.clone(), name);
            if let Some(info) = &info {
                item.recycle_bin = info.recycle_bin;
                item.opens_files = info.opens_files;
            }
            let exe = info
                .as_ref()
                .and_then(|i| i.exe.clone())
                .or_else(|| is_exe(path).then(|| path.clone()));
            if let Some(n) = exe.and_then(|exe| {
                owner(
                    &exe,
                    info.as_ref().map(|i| i.name.as_str()),
                    src.programs,
                    &claimed,
                )
            }) {
                claimed[n] = true;
                attach(&mut item, &src.programs[n]);
            }
            item
        })
        .collect();
    if prefs.lume_visible {
        let mut lume = Item::new(Kind::Lume, src.lume_exe.to_owned(), "Lume");
        lume.running = src.lume_open;
        pinned.insert(prefs.lume_position.min(pinned.len()), lume);
    }
    items.extend(pinned);

    if prefs.show_running {
        let mut running: Vec<Item> = src
            .programs
            .iter()
            .zip(&claimed)
            .filter(|(p, claimed)| !**claimed && !p.windows.is_empty())
            .map(|(p, _)| {
                let mut item = Item::new(Kind::Running, p.exe.clone(), p.name.clone());
                attach(&mut item, p);
                item
            })
            .collect();
        if src.lume_open && !prefs.lume_visible {
            let mut lume = Item::new(Kind::Running, src.lume_exe.to_owned(), "Lume");
            lume.running = true;
            running.push(lume);
        }
        let rank = |item: &Item| {
            let k = path_key(&item.path);
            src.running_order
                .iter()
                .position(|o| *o == k)
                .unwrap_or(usize::MAX)
        };
        running.sort_by_key(rank); // stable: unranked keep first-seen order
        if !running.is_empty() {
            items.push(Item::new(Kind::Separator, PathBuf::new(), ""));
            items.extend(running);
        }
    }

    if prefs.control_center || prefs.show_notification_area {
        if items.last().is_some_and(|i| !i.is_separator()) {
            items.push(Item::new(Kind::Separator, PathBuf::from("system"), ""));
        }
        if prefs.show_notification_area {
            items.push(Item::new(
                Kind::NotificationArea,
                PathBuf::new(),
                "系统托盘",
            ));
        }
        if prefs.control_center {
            items.push(Item::new(Kind::ControlCenter, PathBuf::new(), "控制中心"));
        }
    }
    if items.first().is_some_and(Item::is_separator) {
        items.remove(0);
    }
    items
}

fn attach(item: &mut Item, p: &Program) {
    item.running = !p.windows.is_empty();
    item.windows = p.windows.iter().map(|w| w.id).collect();
    item.foreground = p.foreground;
}

/// Which unclaimed program a pinned target is running as
/// (`dock_model.cpp:497-543`): the same executable; else a program in a
/// deeper folder of the target's install folder; else the only program
/// with the same file stem (for launcher wrappers, the same display name).
fn owner(exe: &Path, name: Option<&str>, programs: &[Program], claimed: &[bool]) -> Option<usize> {
    let free = |n: &usize| !claimed[*n] && !programs[*n].windows.is_empty();
    let key = path_key(exe);
    if let Some(n) = (0..programs.len())
        .filter(free)
        .find(|&n| path_key(&programs[n].exe) == key)
    {
        return Some(n);
    }
    if let Some(dir) = install_dir(exe) {
        let prefix = format!("{dir}\\");
        if let Some(n) = (0..programs.len()).filter(free).find(|&n| {
            let p = path_key(&programs[n].exe);
            p.starts_with(&prefix) && p[prefix.len()..].contains('\\')
        }) {
            return Some(n);
        }
    }
    let stem = stem_key(exe);
    let wrapper = WRAPPERS.contains(&stem.as_str());
    let matches: Vec<usize> = (0..programs.len())
        .filter(free)
        .filter(|&n| match (wrapper, name) {
            (true, Some(name)) => programs[n].name.eq_ignore_ascii_case(name),
            (true, None) => false,
            (false, _) => stem_key(&programs[n].exe) == stem,
        })
        .collect();
    (matches.len() == 1).then(|| matches[0])
}

/// Executables that only launch something else, so their stem says nothing.
const WRAPPERS: &[&str] = &[
    "cmd",
    "powershell",
    "pwsh",
    "explorer",
    "rundll32",
    "wscript",
    "cscript",
    "conhost",
    "wt",
];

/// The folder an app is installed in, when it is specific enough to own
/// subfolders: at least two levels deep and not under `\Windows`.
fn install_dir(exe: &Path) -> Option<String> {
    let key = path_key(exe);
    let dir = &key[..key.rfind('\\')?];
    let depth = dir.matches('\\').count();
    let windows = dir
        .get(2..)
        .is_some_and(|rest| rest == "\\windows" || rest.starts_with("\\windows\\"));
    (depth >= 2 && !windows).then(|| dir.to_owned())
}

fn stem_key(p: &Path) -> String {
    file_stem(p).to_lowercase()
}

/// File name without extension. Splits on both separators so the logic is
/// the same in Windows builds and in tests on other hosts.
fn file_stem(p: &Path) -> String {
    let s = p.to_string_lossy();
    let name = s.rsplit(['\\', '/']).next().unwrap_or(&s);
    name.rsplit_once('.')
        .map_or(name, |(stem, _)| stem)
        .to_owned()
}

fn is_exe(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))
}

/// Files the dock pins rather than opens when dropped on an app.
pub fn is_launchable(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["lnk", "exe", "url", "com", "bat", "cmd", "appref-ms"]
            .iter()
            .any(|x| x.eq_ignore_ascii_case(e))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use lume_platform::AppWindow;

    fn program(exe: &str, windows: u64) -> Program {
        Program {
            exe: exe.into(),
            name: file_stem(Path::new(exe)),
            windows: (0..windows)
                .map(|i| AppWindow {
                    id: WindowId(i + 1),
                    title: String::new(),
                    minimized: false,
                })
                .collect(),
            foreground: false,
        }
    }

    fn kinds(items: &[Item]) -> Vec<Kind> {
        items.iter().map(|i| i.kind).collect()
    }

    fn build_with(
        prefs: &Preferences,
        programs: &[Program],
        describe: &dyn Fn(&Path) -> Option<TargetInfo>,
    ) -> Vec<Item> {
        build(
            prefs,
            Sources {
                programs,
                describe,
                lume_exe: Path::new(r"C:\Lume\Lume.exe"),
                lume_open: false,
                running_order: &[],
            },
        )
    }

    #[test]
    fn default_order() {
        use Kind::*;
        let prefs = Preferences {
            pinned: vec![r"C:\x\a.lnk".into()],
            ..Default::default()
        };
        let items = build_with(&prefs, &[program(r"C:\b\b.exe", 1)], &|_| None);
        assert_eq!(
            kinds(&items),
            [
                Launchpad,
                StartMenu,
                Lume,
                Pinned,
                Separator,
                Running,
                Separator,
                NotificationArea,
                ControlCenter
            ]
        );
    }

    #[test]
    fn pinned_running_app_appears_once() {
        let prefs = Preferences {
            pinned: vec![r"C:\links\code.lnk".into()],
            lume_visible: false,
            ..Default::default()
        };
        let describe = |_: &Path| {
            Some(TargetInfo {
                name: "Code".into(),
                exe: Some(r"C:\Apps\Code\Code.exe".into()),
                recycle_bin: false,
                recyclable: true,
                opens_files: true,
            })
        };
        let items = build_with(&prefs, &[program(r"c:\apps\code\code.exe", 2)], &describe);
        assert_eq!(items.iter().filter(|i| i.kind == Kind::Running).count(), 0);
        let pinned = items.iter().find(|i| i.kind == Kind::Pinned).unwrap();
        assert!(pinned.running && pinned.windows.len() == 2);
    }

    #[test]
    fn deeper_subfolder_and_unique_stem_claim_programs() {
        let programs = [
            program(r"C:\Apps\Game\bin\x64\game-win64.exe", 1),
            program(r"D:\tools\notes.exe", 1),
        ];
        let a = owner(
            Path::new(r"C:\Apps\Game\launcher.exe"),
            None,
            &programs,
            &[false, false],
        );
        assert_eq!(a, Some(0));
        let b = owner(
            Path::new(r"E:\portable\Notes.exe"),
            None,
            &programs,
            &[false, false],
        );
        assert_eq!(b, Some(1));
        let root = owner(
            Path::new(r"C:\Apps\launcher.exe"),
            None,
            &programs,
            &[false, false],
        );
        assert_eq!(root, None, "C:\\Apps is too shallow to own subfolders");
    }

    #[test]
    fn leading_separator_is_dropped() {
        let prefs = Preferences {
            launchpad_enabled: false,
            show_start_menu: false,
            lume_visible: false,
            show_running: false,
            ..Default::default()
        };
        assert_eq!(
            kinds(&build_with(&prefs, &[], &|_| None)),
            [Kind::NotificationArea, Kind::ControlCenter]
        );
    }
}

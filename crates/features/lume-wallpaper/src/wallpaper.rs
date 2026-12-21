//! Keeps every monitor showing its chosen wallpaper as monitors come and
//! go, and pauses moving ones under fullscreen apps when asked to.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use lume_platform::{Event, Host, WallpaperSpec};

use crate::library::{Library, kind_of};
use crate::playback::Playback;

#[derive(Debug)]
pub struct Wallpaper {
    pub library: Library,
    pub playback: Playback,
    /// Monitors paused because a fullscreen app covers them.
    covered: BTreeSet<String>,
    /// What each monitor was last given.
    applied: BTreeMap<String, Option<WallpaperSpec>>,
}

impl Wallpaper {
    pub fn new(root: PathBuf) -> Self {
        Self {
            library: Library::new(root),
            playback: Playback::default(),
            covered: BTreeSet::new(),
            applied: BTreeMap::new(),
        }
    }

    fn prefs_path(&self) -> PathBuf {
        self.library.root().join("preferences.json")
    }

    pub fn start(&mut self, host: &mut dyn Host) {
        self.library.load();
        self.playback = lume_config::load(&self.prefs_path()).value();
        self.apply(host);
    }

    fn save(&self) {
        if let Err(e) = lume_config::save(&self.prefs_path(), &self.playback) {
            eprintln!("[lume] saving wallpaper settings: {e}");
        }
    }

    /// What `display` should show now.
    pub fn spec(&self, display: &str) -> Option<WallpaperSpec> {
        let pref = self.playback.get(display)?;
        if pref.wallpaper_id.is_empty() {
            return None;
        }
        let path = self.library.playable(&pref.wallpaper_id)?;
        Some(WallpaperSpec {
            kind: kind_of(&path),
            path,
            cover: pref.fit != "contain",
            volume: pref.volume.min(100),
            paused: pref.paused || self.covered.contains(display),
        })
    }

    /// Gives every monitor what it should show, touching only those that
    /// changed. Monitors that left are forgotten (the system restores
    /// nothing for a monitor that is gone).
    pub fn apply(&mut self, host: &mut dyn Host) {
        let monitors = host.monitors();
        self.applied
            .retain(|id, _| monitors.iter().any(|m| m.identity == *id));
        for m in &monitors {
            let next = self.spec(&m.identity);
            let last = self.applied.get(&m.identity).cloned().flatten();
            let paused_only = matches!((&last, &next), (Some(a), Some(b))
                if a.path == b.path && a.cover == b.cover && a.volume == b.volume && a.paused != b.paused);
            if paused_only {
                let paused = next.as_ref().is_some_and(|s| s.paused);
                host.wallpapers().set_paused(&m.identity, paused);
            } else if (last != next || !self.applied.contains_key(&m.identity))
                && (next.is_some() || last.is_some())
            {
                host.wallpapers().show(m, next.clone());
            }
            self.applied.insert(m.identity.clone(), next);
        }
    }

    /// Shows library item `id` on `display` (`None`: the system's own).
    pub fn set(&mut self, host: &mut dyn Host, display: &str, id: Option<&str>) {
        let pref = self.playback.entry(display);
        id.unwrap_or_default().clone_into(&mut pref.wallpaper_id);
        pref.paused = false;
        self.save();
        self.apply(host);
    }

    /// Imports `file` and shows it on `display`.
    pub fn import_and_set(
        &mut self,
        host: &mut dyn Host,
        display: &str,
        file: &Path,
    ) -> Result<String, String> {
        let id = self.library.import(file)?;
        self.set(host, display, Some(&id));
        Ok(id)
    }

    pub fn event(&mut self, host: &mut dyn Host, event: &Event) {
        match event {
            Event::MonitorsChanged => self.apply(host),
            Event::Fullscreen { monitor, active } if self.playback.pause_fullscreen => {
                let Some(identity) = host
                    .monitors()
                    .into_iter()
                    .find(|m| m.id == *monitor)
                    .map(|m| m.identity)
                else {
                    return;
                };
                if *active {
                    self.covered.insert(identity);
                } else {
                    self.covered.remove(&identity);
                }
                self.apply(host);
            }
            _ => {}
        }
    }
}

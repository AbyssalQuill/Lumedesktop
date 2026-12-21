//! The island's place in the shell: its three settings files, one island
//! per chosen monitor, and the media and notice feeds they share.

use std::path::{Path, PathBuf};

use lume_island::{Display, Island, IslandRequest, Messages, Switch};
use lume_platform::{Event, Host, Monitor};

/// The monitors that get an island (`screen`: −1 primary, 0 every monitor,
/// n > 0 the one in `screenIdentity`, else the primary).
pub fn island_monitors(display: &Display, monitors: &[Monitor]) -> Vec<Monitor> {
    let primary = || monitors.iter().find(|m| m.primary).or(monitors.first());
    match display.screen {
        0 => monitors.to_vec(),
        n if n > 0 => monitors
            .iter()
            .find(|m| m.identity == display.screen_identity)
            .or_else(primary)
            .cloned()
            .into_iter()
            .collect(),
        _ => primary().cloned().into_iter().collect(),
    }
}

#[derive(Debug)]
pub struct Islands {
    switch: Switch,
    display: Display,
    messages: Messages,
    shown: Vec<Island>,
    switch_path: PathBuf,
    display_path: PathBuf,
    messages_path: PathBuf,
}

fn save<T: serde::Serialize>(path: &Path, value: &T) {
    if let Err(e) = lume_config::save(path, value) {
        eprintln!("[lume] saving {}: {e}", path.display());
    }
}

impl Islands {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            switch: Switch::default(),
            display: Display::default(),
            messages: Messages::default(),
            shown: Vec::new(),
            switch_path: data_dir.join("dynamic-island-preferences.json"),
            display_path: data_dir.join("dynamic-island-preferences-display.json"),
            messages_path: data_dir.join("dynamic-island-preferences-notifications.json"),
        }
    }

    pub fn is_on(&self) -> bool {
        self.switch.enabled
    }

    pub fn display(&self) -> &Display {
        &self.display
    }

    pub fn messages(&self) -> &Messages {
        &self.messages
    }

    pub fn update_display(&mut self, host: &mut dyn Host, f: impl FnOnce(&mut Display)) {
        f(&mut self.display);
        save(&self.display_path, &self.display);
        for island in &mut self.shown {
            island.set_display(host, self.display.clone());
        }
        self.arrange(host);
    }

    pub fn update_messages(&mut self, host: &mut dyn Host, f: impl FnOnce(&mut Messages)) {
        f(&mut self.messages);
        save(&self.messages_path, &self.messages);
        if !self.shown.is_empty() {
            let sources = self.messages.preferences.sources();
            host.notices().watch(&sources);
        }
    }

    #[cfg(test)]
    pub fn islands(&self) -> &[Island] {
        &self.shown
    }

    pub fn start(&mut self, host: &mut dyn Host) {
        self.switch = lume_config::load(&self.switch_path).value();
        self.display = lume_config::load(&self.display_path).value();
        self.messages = lume_config::load(&self.messages_path).value();
        self.arrange(host);
    }

    /// Matches the islands to the monitors and the switch, and follows the
    /// feeds only while an island is out.
    pub fn arrange(&mut self, host: &mut dyn Host) {
        let wanted = if self.switch.enabled {
            island_monitors(&self.display, &host.monitors())
        } else {
            Vec::new()
        };
        let had = !self.shown.is_empty();
        let mut kept = Vec::with_capacity(wanted.len());
        for mut island in self.shown.drain(..) {
            match wanted
                .iter()
                .find(|m| m.identity == island.monitor().identity)
            {
                Some(m) => {
                    island.set_monitor(host, m.clone());
                    kept.push(island);
                }
                None => island.destroy(host),
            }
        }
        for monitor in wanted {
            if kept
                .iter()
                .any(|i| i.monitor().identity == monitor.identity)
            {
                continue;
            }
            let mut island = Island::new(self.display.clone(), monitor);
            island.start(host);
            kept.push(island);
        }
        self.shown = kept;
        let has = !self.shown.is_empty();
        if has != had {
            host.media().watch(has);
            let sources = if has {
                self.messages.preferences.sources()
            } else {
                Vec::new()
            };
            host.notices().watch(&sources);
        }
    }

    pub fn toggle(&mut self, host: &mut dyn Host) {
        self.switch.enabled = !self.switch.enabled;
        save(&self.switch_path, &self.switch);
        self.arrange(host);
    }

    fn request(&mut self, host: &mut dyn Host, request: IslandRequest) -> bool {
        match request {
            IslandRequest::SetMaterial(m) => {
                self.display.material = m;
                save(&self.display_path, &self.display);
                for island in &mut self.shown {
                    island.set_display(host, self.display.clone());
                }
                false
            }
            IslandRequest::Disable => {
                if self.switch.enabled {
                    self.toggle(host);
                }
                false
            }
            IslandRequest::OpenSettings => true,
        }
    }

    /// Returns `true` when the island asked to open settings.
    pub fn event(&mut self, host: &mut dyn Host, event: &Event) -> bool {
        if *event == Event::MonitorsChanged {
            self.arrange(host);
        }
        if *event == Event::NoticesArrived {
            for notice in host.notices().take() {
                for island in &mut self.shown {
                    island.show_notice(host, notice.clone());
                }
            }
        }
        let mut requests = Vec::new();
        for island in &mut self.shown {
            requests.extend(island.event(host, event));
        }
        let mut open_settings = false;
        for r in requests {
            open_settings |= self.request(host, r);
        }
        open_settings
    }
}

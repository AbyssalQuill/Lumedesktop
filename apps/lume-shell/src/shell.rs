//! The composition root: owns the features, forwards events to them and
//! routes what they ask of each other. Platform-independent, so it is
//! tested on the headless host like the features.

use std::path::PathBuf;

use lume_config::Loaded;
use lume_dock::{Dock, DockConfig, DockRequest, Preferences};
use lume_platform::{App, Event, Host};

/// Where settings live: `%LOCALAPPDATA%\Lume`, the original's data root, so
/// an existing install keeps its dock.
pub fn data_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map_or_else(|| PathBuf::from("."), PathBuf::from)
        .join("Lume")
}

#[derive(Debug)]
pub struct Shell {
    dock: Option<Dock>,
    prefs_path: PathBuf,
    lume_exe: PathBuf,
}

impl Shell {
    pub fn new(data_dir: &std::path::Path, lume_exe: PathBuf) -> Self {
        Self {
            dock: None,
            prefs_path: data_dir.join("dock-preferences.json"),
            lume_exe,
        }
    }

    fn handle(&mut self, host: &mut dyn Host, requests: Vec<DockRequest>) {
        for request in requests {
            match request {
                DockRequest::PrefsChanged => {
                    let Some(dock) = &self.dock else { continue };
                    let prefs = dock.prefs().clone();
                    if let Err(e) = lume_config::save(&self.prefs_path, &prefs) {
                        eprintln!("[lume] saving dock settings failed: {e}");
                    }
                    if !prefs.enabled {
                        // "关闭 Dock": nothing else runs yet, so the shell ends.
                        self.dock = None;
                        host.quit();
                    }
                }
                // Launchpad, collections, control center and the manager
                // window are later roadmap steps.
                other => eprintln!("[lume] not available yet: {other:?}"),
            }
        }
    }
}

impl App for Shell {
    fn start(&mut self, host: &mut dyn Host) {
        let mut prefs = match lume_config::load::<Preferences>(&self.prefs_path) {
            // First run: the dock is what this build is for, so turn it on.
            Loaded::Fresh => Preferences {
                enabled: true,
                ..Preferences::default()
            },
            Loaded::Failed(e) => {
                eprintln!("[lume] dock settings unreadable, starting fresh: {e}");
                Preferences {
                    enabled: true,
                    ..Preferences::default()
                }
            }
            loaded => loaded.value(),
        };
        if !prefs.enabled {
            eprintln!(
                "[lume] the dock is switched off in {}",
                self.prefs_path.display()
            );
            host.quit();
            return;
        }
        prefs.enabled = true;
        let mut dock = Dock::new(
            prefs,
            DockConfig {
                lume_exe: self.lume_exe.clone(),
                monitor: None,
            },
        );
        dock.start(host);
        self.dock = Some(dock);
    }

    fn event(&mut self, host: &mut dyn Host, event: &Event) {
        if let Some(dock) = &mut self.dock {
            dock.event(host, event);
            let requests = dock.take_requests();
            self.handle(host, requests);
        }
        if *event == Event::Exit {
            if let Some(dock) = &self.dock {
                let _ = lume_config::save(&self.prefs_path, dock.prefs());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lume_platform::headless::HeadlessHost;

    #[test]
    fn first_run_shows_the_dock() {
        let dir = std::env::temp_dir().join(format!("lume-shell-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut host = HeadlessHost::new();
        let mut shell = Shell::new(&dir, "lume.exe".into());
        shell.start(&mut host);
        assert!(host.surface("dock").is_some_and(|(_, s)| s.visible));
        assert!(!host.quit);
    }
}

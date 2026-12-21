//! 图标隐藏 (`core/desktop_icons`, `platform/windows/desktop_icons`,
//! `apps/shell/desktop_icons_session.cpp`): a double-click on the bare
//! desktop hides its icons or brings them back, and that choice is kept;
//! optionally the icons also go after a few idle seconds and come back at
//! the next input. Only a change Explorer confirmed counts, a show by
//! anyone else ends an automatic hide, and icons hidden by Lume come back
//! when the feature stops.
//!
//! The settings stay in the original's `desktop-icons-preferences.json`.

use std::path::{Path, PathBuf};

use lume_geometry::Point;
use lume_platform::desktop_icons::DesktopInput;
use lume_platform::{Event, Host, TimerId};
use serde_json::{Value, json};

/// The original's file, all six keys required.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Prefs {
    pub enabled: bool,
    pub auto_hide: bool,
    /// Seconds, 3 to 60.
    pub delay: u8,
    pub show_on_input: bool,
    pub manually_hidden: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            enabled: false,
            auto_hide: false,
            delay: 5,
            show_on_input: true,
            manually_hidden: false,
        }
    }
}

impl Prefs {
    pub fn read(v: &Value) -> Option<Self> {
        let o = v.as_object()?;
        if o.len() != 6 || o.get("version")?.as_i64()? != 1 {
            return None;
        }
        let flag = |k: &str| o.get(k)?.as_bool();
        let delay = o
            .get("autoHideDelay")?
            .as_i64()
            .filter(|d| (3..=60).contains(d))?;
        Some(Self {
            enabled: flag("enabled")?,
            auto_hide: flag("enableAutoHide")?,
            delay: delay as u8,
            show_on_input: flag("showIconsOnAnyInput")?,
            manually_hidden: flag("manuallyHidden")?,
        })
    }

    pub fn write(&self) -> Value {
        json!({
            "version": 1, "enabled": self.enabled, "enableAutoHide": self.auto_hide,
            "autoHideDelay": self.delay, "showIconsOnAnyInput": self.show_on_input,
            "manuallyHidden": self.manually_hidden,
        })
    }

    pub fn load(path: &Path) -> Self {
        let read = |p: &Path| {
            std::fs::read_to_string(p)
                .ok()
                .filter(|t| t.len() <= 4096)
                .and_then(|t| serde_json::from_str::<Value>(&t).ok())
                .and_then(|v| Self::read(&v))
        };
        let mut backup = path.as_os_str().to_owned();
        backup.push(".bak");
        read(path)
            .or_else(|| read(Path::new(&backup)))
            .unwrap_or_default()
    }
}

/// Two presses on the same bare desktop, within the system's time and
/// rectangle (`desktop_icons_input.h`).
#[derive(Debug, Default)]
struct DoubleClick {
    armed: Option<(u64, Point, u32)>,
}

impl DoubleClick {
    fn press(&mut self, desktop: Option<u64>, at: Point, time: u32, rule: (u32, f32, f32)) -> bool {
        let Some(desktop) = desktop else {
            self.armed = None;
            return false;
        };
        let (interval, half_w, half_h) = rule;
        let matched = self.armed.is_some_and(|(d, p, t)| {
            d == desktop
                && time.wrapping_sub(t) <= interval
                && (at.x - p.x).abs() <= half_w
                && (at.y - p.y).abs() <= half_h
        });
        self.armed = if matched {
            None
        } else {
            Some((desktop, at, time))
        };
        matched
    }
}

/// The feature, as the shell drives it.
#[derive(Debug)]
pub struct Hider {
    path: PathBuf,
    prefs: Prefs,
    /// Lume hid the icons for idleness (and brings them back on input).
    auto_hidden: bool,
    /// Lume hid or showed them since it started (it shows them on stop).
    touched: bool,
    clicks: DoubleClick,
    timer: Option<TimerId>,
    watching: Option<bool>,
}

impl Hider {
    pub fn new(path: &Path) -> Self {
        Self {
            path: path.to_path_buf(),
            prefs: Prefs::load(path),
            auto_hidden: false,
            touched: false,
            clicks: DoubleClick::default(),
            timer: None,
            watching: None,
        }
    }

    pub fn prefs(&self) -> Prefs {
        self.prefs
    }

    fn save(&self) -> bool {
        // The last good file stays as `.bak`, as the original kept it.
        let mut backup = self.path.as_os_str().to_owned();
        backup.push(".bak");
        if self.path.is_file() {
            let _ = std::fs::copy(&self.path, PathBuf::from(backup));
        }
        match lume_widget::panel::write_json(&self.path, &self.prefs.write()) {
            Ok(()) => true,
            Err(e) => {
                eprintln!("[lume] desktop icon settings not saved: {e}");
                false
            }
        }
    }

    /// Starts as saved: hides the icons again if they were left hidden.
    pub fn start(&mut self, host: &mut dyn Host) {
        if self.prefs.enabled && self.prefs.manually_hidden {
            self.show(host, false);
        }
        self.arm(host);
    }

    /// New settings (the hidden state is kept); saved.
    pub fn set(&mut self, host: &mut dyn Host, next: Prefs) {
        let was = self.prefs.enabled;
        self.prefs = Prefs {
            manually_hidden: self.prefs.manually_hidden,
            ..next
        };
        if !self.prefs.auto_hide {
            self.restore_auto(host);
        }
        if was && !self.prefs.enabled {
            self.stop(host);
        } else if !was && self.prefs.enabled && self.prefs.manually_hidden {
            self.show(host, false);
        }
        self.save();
        self.arm(host);
    }

    /// Icons Lume hid come back (the feature stops, or Lume quits). The
    /// saved choice stays, for next time.
    pub fn stop(&mut self, host: &mut dyn Host) {
        if self.touched && host.desktop_icons().visible() == Some(false) {
            host.desktop_icons().set_visible(true);
        }
        self.auto_hidden = false;
        self.touched = false;
        if let Some(t) = self.timer.take() {
            host.cancel_timer(t);
        }
        self.listen(host, None);
    }

    fn show(&mut self, host: &mut dyn Host, visible: bool) -> bool {
        let icons = host.desktop_icons();
        if icons.visible() == Some(visible) {
            return true;
        }
        let ok = icons.set_visible(visible) && icons.visible() == Some(visible);
        self.touched |= ok;
        ok
    }

    fn restore_auto(&mut self, host: &mut dyn Host) {
        if self.auto_hidden && self.show(host, true) {
            self.auto_hidden = false;
        }
    }

    fn listen(&mut self, host: &mut dyn Host, want: Option<bool>) {
        if self.watching != want {
            self.watching = want;
            host.desktop_icons()
                .watch(want.is_some(), want.unwrap_or(false));
        }
    }

    /// Sets the next look and what to listen to.
    fn arm(&mut self, host: &mut dyn Host) {
        if let Some(t) = self.timer.take() {
            host.cancel_timer(t);
        }
        if !self.prefs.enabled {
            self.listen(host, None);
            return;
        }
        let all = self.auto_hidden && self.prefs.show_on_input;
        self.listen(host, Some(all));
        if !self.prefs.auto_hide {
            return;
        }
        let icons = host.desktop_icons();
        let after = match (icons.visible(), icons.idle()) {
            (Some(false), _) => return,
            (Some(true), Some(idle)) if !icons.busy() => {
                let threshold = u32::from(self.prefs.delay) * 1000;
                f64::from(threshold.saturating_sub(idle).max(1)) / 1000.0
            }
            // No desktop yet, idleness unknown, or a fullscreen app: look
            // again in a second.
            _ => 1.0,
        };
        self.timer = Some(host.set_timer(after));
    }

    /// Idle long enough: the icons go.
    fn tick(&mut self, host: &mut dyn Host) {
        let icons = host.desktop_icons();
        let visible = icons.visible();
        if visible == Some(true) {
            // Shown by someone else: no longer Lume's to bring back.
            self.auto_hidden = false;
            let idle = icons.idle();
            let busy = icons.busy();
            if self.prefs.auto_hide
                && !busy
                && idle.is_some_and(|i| i >= u32::from(self.prefs.delay) * 1000)
                && self.show(host, false)
            {
                self.auto_hidden = true;
            }
        }
        self.arm(host);
    }

    /// Takes the events that are its own; `true` when it did.
    pub fn event(&mut self, host: &mut dyn Host, event: &Event) -> bool {
        match event {
            Event::Timer(id) if Some(*id) == self.timer => {
                self.timer = None;
                self.tick(host);
                true
            }
            Event::DesktopInput(input) if self.prefs.enabled => {
                if self.auto_hidden && self.prefs.show_on_input {
                    self.restore_auto(host);
                }
                if let DesktopInput::Press { at, desktop, time } = *input {
                    let rule = host.desktop_icons().double_click();
                    if self.clicks.press(desktop, at, time, rule) {
                        self.toggle(host);
                    }
                }
                self.arm(host);
                true
            }
            _ => false,
        }
    }

    /// The double-click: hides the icons, or brings them back; kept.
    fn toggle(&mut self, host: &mut dyn Host) {
        let Some(visible) = host.desktop_icons().visible() else {
            return;
        };
        if self.show(host, !visible) {
            self.auto_hidden = false;
            self.prefs.manually_hidden = visible;
            if !self.save() {
                // Not kept: put them back as they were.
                self.show(host, visible);
                self.prefs.manually_hidden = !visible;
            }
        }
    }
}

#[cfg(test)]
mod tests;

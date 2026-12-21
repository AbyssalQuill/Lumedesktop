//! The Windows taskbar beside the dock (`core/taskbar`), in the original's
//! `taskbar-state.json`: the user's choices and the recovery journal in one
//! file, so a crash never leaves the taskbar hidden (#19, #116, #155).
//!
//! The journal is written before every change to the system and cleared
//! only after the change is undone; [`TaskbarControl::start`] replays it.
//! On exit everything is put back, and the next start applies the choices
//! again.

use std::path::PathBuf;

use lume_platform::{Event, Host};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HideBehavior {
    /// The system's auto-hide: the taskbar slides in at the screen edge.
    #[default]
    AutoHide,
    /// Gone entirely; the dock's Start item and the Windows key remain.
    FullyHidden,
}

/// `taskbar-state.json` (version 2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TaskbarState {
    pub version: u32,
    pub enabled: bool,
    pub transparent_taskbar: bool,
    pub auto_hide_taskbar: bool,
    pub hide_behavior: HideBehavior,
    // ---- the journal ----
    /// Lume turned auto-hide on; `original_auto_hide` is what to put back.
    pub owns_auto_hide: bool,
    pub original_auto_hide: bool,
    /// Lume hid the taskbars (the original kept one entry per window).
    #[serde(
        deserialize_with = "any_hidden",
        serialize_with = "as_journal_array"
    )]
    pub hidden_taskbars: bool,
    /// Lume made the taskbars see-through (the original kept their looks).
    #[serde(
        deserialize_with = "any_hidden",
        serialize_with = "as_journal_array"
    )]
    pub appearances: bool,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

/// The original stored lists; any entry means Lume changed something.
fn any_hidden<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Array(a) => !a.is_empty(),
        Value::Bool(b) => b,
        _ => false,
    })
}

/// Writes an empty JSON array when clean so the C++ shell stays compatible
/// with `taskbar-state.json` if ever launched again.
#[allow(clippy::trivially_copy_pass_by_ref)]
fn as_journal_array<S: serde::Serializer>(v: &bool, s: S) -> Result<S::Ok, S::Error> {
    if *v {
        Serialize::serialize(&[true], s)
    } else {
        Serialize::serialize(&[false; 0], s)
    }
}

impl Default for TaskbarState {
    fn default() -> Self {
        Self {
            version: 2,
            enabled: false,
            transparent_taskbar: true,
            auto_hide_taskbar: false,
            hide_behavior: HideBehavior::AutoHide,
            owns_auto_hide: false,
            original_auto_hide: false,
            hidden_taskbars: false,
            appearances: false,
            rest: Map::new(),
        }
    }
}

/// What the taskbar can do here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Transparency {
    #[default]
    Off,
    On,
    /// Windows 11 draws its taskbar itself (D52).
    Unsupported,
}

#[derive(Debug)]
pub struct TaskbarControl {
    path: PathBuf,
    pub state: TaskbarState,
    pub transparency: Transparency,
}

impl TaskbarControl {
    pub fn new(data_dir: &std::path::Path) -> Self {
        Self {
            path: data_dir.join("taskbar-state.json"),
            state: TaskbarState::default(),
            transparency: Transparency::Off,
        }
    }

    fn save(&self) {
        if let Err(e) = lume_config::save(&self.path, &self.state) {
            eprintln!("[lume] saving taskbar state: {e}");
        }
    }

    /// Reads the file, puts back what an earlier run left changed, then
    /// applies the choices.
    pub fn start(&mut self, host: &mut dyn Host) {
        self.state = lume_config::load(&self.path).value();
        self.restore(host);
        self.apply(host);
    }

    /// Undoes every change the journal records.
    pub fn restore(&mut self, host: &mut dyn Host) {
        let s = &mut self.state;
        if s.hidden_taskbars
            || (s.enabled && s.auto_hide_taskbar && s.hide_behavior == HideBehavior::FullyHidden)
        {
            host.taskbar().set_hidden(false);
            s.hidden_taskbars = false;
        }
        if s.appearances {
            host.taskbar().set_transparent(false);
            s.appearances = false;
            self.transparency = Transparency::Off;
        }
        if s.owns_auto_hide {
            host.taskbar().set_auto_hide(s.original_auto_hide);
            s.owns_auto_hide = false;
        }
        self.save();
    }

    /// Brings the system to the choices, journaling each change first.
    pub fn apply(&mut self, host: &mut dyn Host) {
        let on = self.state.enabled;
        let fully = on
            && self.state.auto_hide_taskbar
            && self.state.hide_behavior == HideBehavior::FullyHidden;
        // Hiding outright also auto-hides, so the work area takes the space.
        let auto = on && self.state.auto_hide_taskbar;
        if auto && !self.state.owns_auto_hide {
            self.state.original_auto_hide = host.taskbar().auto_hide();
            self.state.owns_auto_hide = true;
            self.save();
            host.taskbar().set_auto_hide(true);
        } else if !auto && self.state.owns_auto_hide {
            host.taskbar().set_auto_hide(self.state.original_auto_hide);
            self.state.owns_auto_hide = false;
            self.save();
        }
        if fully != self.state.hidden_taskbars {
            if fully {
                self.state.hidden_taskbars = true;
                self.save();
                host.taskbar().set_hidden(true);
            } else {
                host.taskbar().set_hidden(false);
                self.state.hidden_taskbars = false;
                self.save();
            }
        }
        let clear = on && self.state.transparent_taskbar && !fully;
        if clear && !self.state.appearances {
            self.state.appearances = true;
            self.save();
            if host.taskbar().set_transparent(true) {
                self.transparency = Transparency::On;
            } else {
                self.transparency = Transparency::Unsupported;
                self.state.appearances = false;
                self.save();
            }
        } else if !clear && self.state.appearances {
            host.taskbar().set_transparent(false);
            self.state.appearances = false;
            self.transparency = Transparency::Off;
            self.save();
        }
    }

    pub fn set(&mut self, host: &mut dyn Host, change: impl FnOnce(&mut TaskbarState)) {
        change(&mut self.state);
        self.save();
        self.apply(host);
    }

    pub fn event(&mut self, host: &mut dyn Host, event: &Event) {
        if *event == Event::Exit {
            // Put everything back but keep the choices for the next start.
            self.restore(host);
        }
    }
}

#[cfg(test)]
mod tests;

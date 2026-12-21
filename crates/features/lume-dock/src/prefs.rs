//! `dock-preferences.json`, field for field compatible with the original
//! (`core/dock/dock_model.h:58-98`), so an existing install keeps its dock.
//!
//! Differences, all deliberate:
//! * Unknown keys are ignored instead of rejecting the whole file (#56).
//! * Retired keys (`systemTray`) are dropped on save.
//! * Out-of-range values are clamped instead of failing the load.

use std::path::{Path, PathBuf};

use lume_geometry::Edge;
use lume_platform::{Hotkey, Modifiers};
use serde::{Deserialize, Serialize};

pub use lume_shelf::{Collection, MAX_ADDED, Shelf, path_key};

pub const MAX_PINNED: usize = 32;

/// Win+Insert: modifiers × 256 + virtual key; modifier bits 1 Alt, 2 Ctrl,
/// 4 Shift, 8 Win.
pub const DEFAULT_SUMMON: u32 = 8 * 256 + 0x2D;

/// What fills the dock's plate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlateMaterial {
    LiquidGlass,
    Frosted,
    Acrylic,
    None,
}

/// How the summon brings the dock up (`summonMode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SummonMode {
    /// The summon shortcut.
    #[default]
    Shortcut,
    /// The pointer pushed against the dock's screen edge (#137, #127).
    Edge,
}

/// Reads `summonMode`; anything unknown is the shortcut.
fn summon_mode<'de, D: serde::Deserializer<'de>>(d: D) -> Result<SummonMode, D::Error> {
    Ok(match String::deserialize(d)?.as_str() {
        "edge" => SummonMode::Edge,
        _ => SummonMode::Shortcut,
    })
}

/// Where the plate sits along its edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    Center,
    /// Left for horizontal docks, top for vertical ones.
    Start,
    End,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Preferences {
    pub version: u32,
    pub enabled: bool,
    pub frosted: bool,
    pub acrylic: bool,
    pub transparent: bool,
    pub reflection: bool,
    pub reflection_ratio: u8,
    pub reflection_transparency: u8,
    /// The control center item ("系统托盘" in old builds' protocol).
    pub control_center: bool,
    #[serde(skip_serializing_if = "is_true")]
    pub show_notification_area: bool,
    pub show_running: bool,
    pub running_preview: bool,
    /// The genie minimize effect.
    pub animation: bool,
    pub animate_restore: bool,
    pub animate_launch: bool,
    pub animate_close: bool,
    pub animation_duration: u32,
    pub show_start_menu: bool,
    pub launchpad_enabled: bool,
    /// 0 bottom, 1 top, 2 left, 3 right.
    pub edge: u8,
    /// −1 primary, 0 every monitor, n > 0 the monitor in `screen_identity`.
    pub screen: i32,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub screen_identity: String,
    pub summon_enabled: bool,
    #[serde(deserialize_with = "summon_mode")]
    pub summon_mode: SummonMode,
    pub summon_shortcut_code: u32,
    /// Keeps the dock above other windows (#8, #160). New; written only
    /// when on, so older builds read the file unchanged.
    #[serde(skip_serializing_if = "is_false")]
    pub on_top: bool,
    /// Reserves screen-edge work area via Win32 `AppBar` (macOS-style) so
    /// maximized windows never slide behind the dock.
    #[serde(skip_serializing_if = "is_false")]
    pub reserve_work_area: bool,
    /// Percent, 50–120: zooms the whole dock.
    pub icon_scale: u32,
    /// Stored for compatibility; the layout never used it.
    pub position: u32,
    /// 0 center, 1 start, 2 end.
    pub position_mode: u8,
    /// Percent of the free space, 0–50.
    pub position_offset: u32,
    /// DIPs between the plate and the work-area edge, 0–160.
    pub bottom_offset: u32,
    /// DIPs between icons, 4–24.
    pub icon_spacing: u32,
    pub launchpad_scale: u32,
    pub launchpad_icon_scale: u32,
    pub launchpad_maximized: bool,
    pub lume_visible: bool,
    pub lume_position: usize,
    pub pinned: Vec<PathBuf>,
    /// The launchpad's items, order and collections (shared with it).
    #[serde(flatten)]
    pub shelf: Shelf,
    /// Collections also shown on the dock.
    pub dock_collections: Vec<String>,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde passes a reference
fn is_true(v: &bool) -> bool {
    *v
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde passes a reference
fn is_false(v: &bool) -> bool {
    !*v
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            version: 1,
            enabled: false,
            frosted: false,
            acrylic: false,
            transparent: false,
            reflection: false,
            reflection_ratio: 50,
            reflection_transparency: 50,
            control_center: true,
            show_notification_area: true,
            show_running: true,
            running_preview: false,
            animation: false,
            animate_restore: true,
            animate_launch: true,
            animate_close: true,
            animation_duration: 400,
            show_start_menu: true,
            launchpad_enabled: true,
            edge: 0,
            screen: -1,
            screen_identity: String::new(),
            summon_enabled: false,
            summon_mode: SummonMode::Shortcut,
            summon_shortcut_code: DEFAULT_SUMMON,
            on_top: false,
            reserve_work_area: false,
            icon_scale: 100,
            position: 50,
            position_mode: 0,
            position_offset: 0,
            bottom_offset: 0,
            icon_spacing: 10,
            launchpad_scale: 100,
            launchpad_icon_scale: 100,
            launchpad_maximized: false,
            lume_visible: true,
            lume_position: 0,
            pinned: Vec::new(),
            shelf: Shelf::default(),
            dock_collections: Vec::new(),
        }
    }
}

/// Whether `code` (modifiers·256 + virtual key; modifier bits 1 Alt,
/// 2 Ctrl, 4 Shift, 8 Win) is a usable summon shortcut: 0, or an ordinary
/// key with Ctrl, Alt or Win that Windows does not reserve
/// (`core/dock/dock_model.cpp:165-178`).
pub fn valid_summon(code: u32) -> bool {
    if code == 0 {
        return true;
    }
    if code > 4095 {
        return false;
    }
    let (vk, mods) = (code % 256, code / 256);
    let key = matches!(vk, 8 | 9 | 13 | 19 | 20 | 32 | 44..=46 | 144 | 145 | 226)
        || (33..=40).contains(&vk)
        || (48..=57).contains(&vk)
        || (65..=90).contains(&vk)
        || (96..=135).contains(&vk)
        || (186..=192).contains(&vk)
        || (219..=222).contains(&vk);
    let (alt, ctrl, shift, win) = (mods & 1 != 0, mods & 2 != 0, mods & 4 != 0, mods & 8 != 0);
    if !key || vk == 123 || !(ctrl || alt || win) {
        return false;
    }
    !((vk == 9 && mods & 9 != 0)
        || (vk == 46 && mods & 3 == 3)
        || (vk == 76 && win)
        || (vk == 27 && ctrl && shift)
        || (vk == 115 && alt)
        || (win && matches!(vk, 68 | 69 | 82)))
}

impl Preferences {
    /// The summon shortcut, when summoning is on and a shortcut is set.
    pub fn summon_hotkey(&self) -> Option<Hotkey> {
        let code = self.summon_shortcut_code;
        if !self.enabled
            || !self.summon_enabled
            || self.summon_mode != SummonMode::Shortcut
            || code == 0
            || !valid_summon(code)
        {
            return None;
        }
        let mods = code / 256;
        Some(Hotkey {
            modifiers: Modifiers {
                alt: mods & 1 != 0,
                ctrl: mods & 2 != 0,
                shift: mods & 4 != 0,
                win: mods & 8 != 0,
            },
            key: code % 256,
        })
    }

    /// The screen edge that summons the dock, when summoning is by edge.
    /// The original dropped this mode on load (#137); it is back.
    pub fn summon_edge(&self) -> Option<Edge> {
        (self.enabled && self.summon_enabled && self.summon_mode == SummonMode::Edge)
            .then(|| self.edge())
    }

    /// Clamps every value into its range and drops duplicates, so the rest
    /// of the dock can trust the struct.
    #[must_use]
    pub fn normalized(mut self) -> Self {
        self.version = 1;
        self.reflection_ratio = self.reflection_ratio.min(100);
        self.reflection_transparency = self.reflection_transparency.min(100);
        self.animation_duration = self.animation_duration.clamp(50, 2000);
        self.edge = self.edge.min(3);
        self.screen = self.screen.clamp(-1, 64);
        if self.screen <= 0 {
            self.screen_identity.clear();
        }
        if !valid_summon(self.summon_shortcut_code) {
            self.summon_shortcut_code = DEFAULT_SUMMON;
        }
        self.icon_scale = self.icon_scale.clamp(50, 120);
        self.position = self.position.min(100);
        self.position_mode = self.position_mode.min(2);
        self.position_offset = self.position_offset.min(50);
        self.bottom_offset = self.bottom_offset.min(160);
        self.icon_spacing = self.icon_spacing.clamp(4, 24);
        self.launchpad_scale = self.launchpad_scale.clamp(60, 140);
        self.launchpad_icon_scale = self.launchpad_icon_scale.clamp(50, 120);
        lume_shelf::dedupe(&mut self.pinned, MAX_PINNED);
        self.shelf.normalize();
        let ids: Vec<String> = self
            .shelf
            .collections
            .iter()
            .map(|c| c.id.clone())
            .collect();
        self.dock_collections.retain(|id| ids.contains(id));
        self.dock_collections.dedup();
        self.lume_position = self.lume_position.min(self.pinned.len());
        self
    }

    pub fn edge(&self) -> Edge {
        match self.edge {
            1 => Edge::Top,
            2 => Edge::Left,
            3 => Edge::Right,
            _ => Edge::Bottom,
        }
    }

    pub fn anchor(&self) -> Anchor {
        match self.position_mode {
            1 => Anchor::Start,
            2 => Anchor::End,
            _ => Anchor::Center,
        }
    }

    /// Precedence as in the original: transparent, acrylic, frosted.
    pub fn material(&self) -> PlateMaterial {
        if self.transparent {
            PlateMaterial::None
        } else if self.acrylic {
            PlateMaterial::Acrylic
        } else if self.frosted {
            PlateMaterial::Frosted
        } else {
            PlateMaterial::LiquidGlass
        }
    }

    pub fn set_material(&mut self, m: PlateMaterial) {
        (self.transparent, self.acrylic, self.frosted) = match m {
            PlateMaterial::LiquidGlass => (false, false, false),
            PlateMaterial::Frosted => (false, false, true),
            PlateMaterial::Acrylic => (false, true, false),
            PlateMaterial::None => (true, false, self.frosted),
        };
    }

    pub fn is_pinned(&self, path: &Path) -> bool {
        let k = path_key(path);
        self.pinned.iter().any(|p| path_key(p) == k)
    }

    /// Pins `path` at `slot` of the pinned list (moving it if already
    /// pinned). Returns whether anything changed.
    pub fn pin_at(&mut self, path: &Path, slot: usize) -> bool {
        let k = path_key(path);
        let old = self.pinned.iter().position(|p| path_key(p) == k);
        if old.is_none() && self.pinned.len() >= MAX_PINNED {
            return false;
        }
        let mut slot = slot.min(self.pinned.len());
        if let Some(i) = old {
            if i == slot || i + 1 == slot {
                return false;
            }
            self.pinned.remove(i);
            if i < self.lume_position {
                self.lume_position -= 1;
            }
            if i < slot {
                slot -= 1;
            }
        }
        self.pinned.insert(slot, path.to_owned());
        if slot < self.lume_position {
            self.lume_position += 1;
        }
        true
    }

    pub fn unpin(&mut self, path: &Path) -> bool {
        let k = path_key(path);
        let Some(i) = self.pinned.iter().position(|p| path_key(p) == k) else {
            return false;
        };
        self.pinned.remove(i);
        if i < self.lume_position {
            self.lume_position -= 1;
        }
        true
    }

    /// Replaces the pinned order with `primary`, the pinned paths and the
    /// Lume item (`None`) in their new order.
    pub fn set_primary_order(&mut self, primary: &[Option<PathBuf>]) -> bool {
        let pinned: Vec<PathBuf> = primary.iter().flatten().cloned().collect();
        let lume = primary
            .iter()
            .position(Option::is_none)
            .unwrap_or(self.lume_position);
        let changed = pinned != self.pinned || lume != self.lume_position;
        self.pinned = pinned;
        self.lume_position = lume.min(self.pinned.len());
        changed
    }

    pub fn collection(&self, id: &str) -> Option<&Collection> {
        self.shelf.collection(id)
    }

    /// Moves `paths` into collection `id`, out of the dock and any other
    /// collection (a path lives in one place).
    pub fn collect(&mut self, id: &str, paths: &[PathBuf]) -> bool {
        if self.collection(id).is_none() {
            return false;
        }
        for path in paths {
            self.unpin(path);
        }
        self.shelf.collect(id, paths)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_an_original_file_and_ignores_unknown_keys() {
        let json = r#"{"version":1,"enabled":true,"frosted":false,"pinned":["C:\\a.lnk","c:\\A.LNK"],
            "added":[],"iconScale":140,"summonMode":"edge","futureKey":3,"systemTray":true}"#;
        let p: Preferences = serde_json::from_str::<Preferences>(json)
            .unwrap()
            .normalized();
        assert!(p.enabled);
        assert_eq!(p.pinned.len(), 1);
        assert_eq!(p.icon_scale, 120);
        let out = serde_json::to_string(&p).unwrap();
        assert!(out.contains(r#""summonMode":"edge""#), "kept (#137)");
        assert_eq!(p.summon_edge(), None, "summoning itself is off");
        assert!(
            !out.contains("systemTray") && !out.contains("futureKey") && !out.contains("onTop")
        );
        assert!(
            !out.contains("showNotificationArea"),
            "written only when false, like the original"
        );
    }

    #[test]
    fn material_precedence_and_setters() {
        let mut p = Preferences::default();
        assert_eq!(p.material(), PlateMaterial::LiquidGlass);
        p.set_material(PlateMaterial::Frosted);
        p.set_material(PlateMaterial::None);
        assert_eq!(p.material(), PlateMaterial::None);
        assert!(p.frosted, "none keeps the frosted flag, as before");
        p.set_material(PlateMaterial::Acrylic);
        assert_eq!(p.material(), PlateMaterial::Acrylic);
    }

    #[test]
    fn pinning_keeps_the_lume_item_in_place() {
        let mut p = Preferences {
            pinned: vec!["a".into(), "b".into()],
            lume_position: 1,
            ..Default::default()
        };
        assert!(p.pin_at(Path::new("c"), 0));
        assert_eq!(p.lume_position, 2);
        assert!(p.unpin(Path::new("a")));
        assert_eq!(p.lume_position, 1);
        assert!(p.pin_at(Path::new("c"), 2));
        assert_eq!(p.pinned, [PathBuf::from("b"), PathBuf::from("c")]);
        assert_eq!(p.lume_position, 0);
    }
}

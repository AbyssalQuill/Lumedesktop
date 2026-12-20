//! `calendar-preferences.json`, the original's file (version 6):
//!
//! ```json
//! {"version":6,"enabled":true,"theme":"split","locked":false,"boardView":"all",
//!  "profiles":{"spacious":{"x":0,"y":0,"width":400,"height":190,"hasPosition":false,
//!   "material":"liquid-glass","textColor":"#ffffff","highlightColor":"#0a84ff",
//!   "panelColor":"#2c2c2e"}, …}}
//! ```
//!
//! Every theme keeps its own place, size, material and colours. Positions
//! are physical screen pixels of the top-left corner. Files of versions 1–5
//! read as the original read them (one shared look before version 3, no
//! square themes before 6, and the sizes earlier releases showed). A file
//! that breaks the original's rules is ignored, as there.

use lume_scene::Color;
use lume_widget::WidgetMaterial;
use serde_json::{Map, Value, json};

use crate::theme::{COUNT, MAX_HEIGHT, MAX_WIDTH, Theme};

/// `0xRRGGBB` and its opacity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgba {
    pub rgb: u32,
    pub alpha: u8,
}

impl Rgba {
    pub const fn opaque(rgb: u32) -> Self {
        Self { rgb, alpha: 255 }
    }

    /// `#rrggbb` or `#rrggbbaa`.
    pub fn parse(text: &str) -> Option<Self> {
        let hex = text.strip_prefix('#')?;
        if !(hex.len() == 6 || hex.len() == 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let v = u32::from_str_radix(hex, 16).ok()?;
        Some(if hex.len() == 6 {
            Self::opaque(v)
        } else {
            Self {
                rgb: v >> 8,
                alpha: v as u8,
            }
        })
    }

    pub fn format(self) -> String {
        if self.alpha == 255 {
            format!("#{:06x}", self.rgb)
        } else {
            format!("#{:06x}{:02x}", self.rgb, self.alpha)
        }
    }

    /// As a colour, at `opacity` of its own alpha.
    pub fn color(self, opacity: f32) -> Color {
        Color::rgba(
            (self.rgb >> 16) as u8,
            (self.rgb >> 8) as u8,
            self.rgb as u8,
            self.alpha,
        )
        .with_alpha(opacity)
    }
}

/// Where a theme was and how big.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Profile {
    /// Top-left corner, physical screen pixels.
    pub x: i32,
    pub y: i32,
    /// DIP.
    pub width: i32,
    pub height: i32,
    /// False until the theme was first shown.
    pub placed: bool,
}

impl Profile {
    const fn sized(width: i32, height: i32) -> Self {
        Self {
            x: 0,
            y: 0,
            width,
            height,
            placed: false,
        }
    }

    fn valid(&self, theme: Theme) -> bool {
        let place = |v: i32| (-32768..=32767).contains(&v);
        place(self.x)
            && place(self.y)
            && (theme.min_width() as i32..=MAX_WIDTH as i32).contains(&self.width)
            && (152..=MAX_HEIGHT as i32).contains(&self.height)
    }
}

/// A theme's material and colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub material: WidgetMaterial,
    pub text: Rgba,
    pub highlight: Rgba,
    /// The 普通 (solid) panel.
    pub panel: Rgba,
}

impl Look {
    const WHITE: Rgba = Rgba::opaque(0x00ff_ffff);
    const BLUE: Rgba = Rgba::opaque(0x000a_84ff);
    const RED: Rgba = Rgba::opaque(0x00ff_453a);
    const GREY: Rgba = Rgba::opaque(0x002c_2c2e);

    /// Each theme's defaults: blue, except the island and the squares (red).
    pub fn default_for(theme: Theme) -> Self {
        let red = theme == Theme::Island || theme.is_square();
        Self {
            material: WidgetMaterial::Liquid,
            text: Self::WHITE,
            highlight: if red { Self::RED } else { Self::BLUE },
            panel: if theme == Theme::Island {
                Rgba::opaque(0)
            } else {
                Self::GREY
            },
        }
    }
}

fn material_name(m: WidgetMaterial) -> &'static str {
    match m {
        WidgetMaterial::None => "none",
        WidgetMaterial::Liquid => "liquid-glass",
        WidgetMaterial::Frosted => "frosted-glass",
        WidgetMaterial::Acrylic => "acrylic",
        WidgetMaterial::Solid => "solid",
    }
}

fn parse_material(name: &str) -> Option<WidgetMaterial> {
    Some(match name {
        "none" => WidgetMaterial::None,
        "liquid-glass" => WidgetMaterial::Liquid,
        "frosted-glass" => WidgetMaterial::Frosted,
        "acrylic" => WidgetMaterial::Acrylic,
        "solid" => WidgetMaterial::Solid,
        _ => return None,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prefs {
    pub enabled: bool,
    pub theme: Theme,
    pub locked: bool,
    /// The to-do board's view (all, day, week, month), kept for it.
    pub board_view: String,
    /// In the file's order ([`Theme::slot`]).
    pub profiles: [Profile; COUNT],
    pub looks: [Look; COUNT],
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            enabled: false,
            theme: Theme::Spacious,
            locked: false,
            board_view: "all".into(),
            profiles: std::array::from_fn(|slot| match Theme::at_slot(slot) {
                Theme::Todo => Profile::sized(820, 500),
                t if t.is_square() => Profile::sized(190, 190),
                _ => Profile::sized(400, 190),
            }),
            looks: std::array::from_fn(|slot| Look::default_for(Theme::at_slot(slot))),
        }
    }
}

/// Profiles a file had before version 6 added the squares.
const BEFORE_SQUARES: usize = 4;

impl Prefs {
    pub fn profile(&self) -> &Profile {
        &self.profiles[self.theme.slot()]
    }

    pub fn profile_mut(&mut self) -> &mut Profile {
        &mut self.profiles[self.theme.slot()]
    }

    pub fn look(&self) -> &Look {
        &self.looks[self.theme.slot()]
    }

    pub fn look_mut(&mut self) -> &mut Look {
        &mut self.looks[self.theme.slot()]
    }

    pub fn load(path: &std::path::Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .filter(|t| t.len() <= 8192)
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| Self::read(&v))
            .unwrap_or_default()
    }

    pub fn save(&self, path: &std::path::Path) -> std::io::Result<()> {
        lume_widget::panel::write_json(path, &self.write())
    }

    /// The file's values, `None` when it breaks the original's rules.
    pub fn read(v: &Value) -> Option<Self> {
        let o = v.as_object()?;
        let version = o.get("version")?.as_i64()?;
        if !(1..=6).contains(&version) {
            return None;
        }
        let mut p = Self {
            enabled: o.get("enabled")?.as_bool()?,
            theme: Theme::parse(o.get("theme")?.as_str()?)?,
            locked: o.get("locked")?.as_bool()?,
            ..Self::default()
        };
        if let Some(view) = o.get("boardView") {
            let view = view.as_str()?;
            if !["all", "day", "week", "month"].contains(&view) {
                return None;
            }
            p.board_view = view.into();
        }
        let profiles = o.get("profiles")?.as_object()?;
        let mut seen = [false; COUNT];
        for (name, profile) in profiles {
            let slot = Theme::parse(name)?.slot();
            let full = version >= 3;
            seen[slot] = true;
            Self::read_profile(profile.as_object()?, full, &mut p, slot)?;
        }
        let colour = |k: &str| o.get(k).map(|c| c.as_str().and_then(Rgba::parse));
        if version >= 3 {
            let squares_optional = version < 6;
            if (0..COUNT).any(|s| !seen[s] && (!squares_optional || s < BEFORE_SQUARES)) {
                return None;
            }
        } else {
            // One look for every theme, the island's colours on their own;
            // the split and the to-do board shared one place.
            if seen[BEFORE_SQUARES..].iter().any(|s| *s) || !seen[0] {
                return None;
            }
            let (split, todo) = (Theme::Split.slot(), Theme::Todo.slot());
            if seen[split] == seen[todo] {
                return None;
            }
            let shared_place = p.profiles[if seen[split] { split } else { todo }];
            p.profiles[split] = shared_place;
            p.profiles[todo] = shared_place;
            let mut shared = Look {
                material: parse_material(o.get("material")?.as_str()?)?,
                text: colour("textColor")??,
                highlight: colour("highlightColor")??,
                panel: Look::GREY,
            };
            if let Some(c) = colour("panelColor") {
                shared.panel = c?;
            }
            let mut island = Look {
                material: shared.material,
                ..Look::default_for(Theme::Island)
            };
            for (key, field) in [
                ("islandTextColor", &mut island.text),
                ("islandHighlightColor", &mut island.highlight),
                ("islandPanelColor", &mut island.panel),
            ] {
                if let Some(c) = colour(key) {
                    *field = c?;
                }
            }
            for slot in 0..BEFORE_SQUARES {
                p.looks[slot] = shared;
            }
            p.looks[Theme::Island.slot()] = island;
        }
        // The sizes older files showed (1.1.5); new calendars start larger.
        let island = Theme::Island.slot();
        if !seen[island] {
            p.profiles[island].width = 320;
            p.profiles[island].height = 152;
        }
        for (profile, _) in p.profiles[BEFORE_SQUARES..]
            .iter_mut()
            .zip(&seen[BEFORE_SQUARES..])
            .filter(|(_, seen)| !**seen)
        {
            (profile.width, profile.height) = (152, 152);
        }
        for (slot, profile) in p.profiles.iter_mut().enumerate() {
            let theme = Theme::at_slot(slot);
            let size = (profile.width, profile.height);
            if version == 1 && profile.placed && size == (320, 320) {
                profile.height = 240;
            }
            let strip = matches!(theme, Theme::Spacious | Theme::Split);
            if (version < 4 && strip && size == (820, 500))
                || (version < 5 && (strip || theme == Theme::Island) && size == (480, 260))
            {
                profile.width = 320;
                profile.height = 152;
            }
        }
        p.profiles
            .iter()
            .enumerate()
            .all(|(slot, profile)| profile.valid(Theme::at_slot(slot)))
            .then_some(p)
    }

    fn read_profile(o: &Map<String, Value>, full: bool, p: &mut Self, slot: usize) -> Option<()> {
        let int = |k: &str| o.get(k)?.as_i64().and_then(|n| i32::try_from(n).ok());
        p.profiles[slot] = Profile {
            x: int("x")?,
            y: int("y")?,
            width: int("width")?,
            height: int("height")?,
            placed: o.get("hasPosition")?.as_bool()?,
        };
        if full {
            let colour = |k: &str| o.get(k)?.as_str().and_then(Rgba::parse);
            p.looks[slot] = Look {
                material: parse_material(o.get("material")?.as_str()?)?,
                text: colour("textColor")?,
                highlight: colour("highlightColor")?,
                panel: colour("panelColor")?,
            };
        }
        Some(())
    }

    pub fn write(&self) -> Value {
        let mut profiles = Map::new();
        for (slot, (p, l)) in self.profiles.iter().zip(&self.looks).enumerate() {
            profiles.insert(
                Theme::at_slot(slot).name().into(),
                json!({
                    "x": p.x, "y": p.y, "width": p.width, "height": p.height,
                    "hasPosition": p.placed, "material": material_name(l.material),
                    "textColor": l.text.format(), "highlightColor": l.highlight.format(),
                    "panelColor": l.panel.format(),
                }),
            );
        }
        json!({
            "version": 6, "enabled": self.enabled, "theme": self.theme.name(),
            "locked": self.locked, "boardView": self.board_view, "profiles": profiles,
        })
    }

    /// Back to the theme's own defaults: its colours, material and size.
    pub fn reset_theme(&mut self) {
        let fresh = Self::default();
        let slot = self.theme.slot();
        self.looks[slot] = fresh.looks[slot];
        self.profiles[slot].width = fresh.profiles[slot].width;
        self.profiles[slot].height = fresh.profiles[slot].height;
        if self.theme == Theme::Todo {
            self.board_view = fresh.board_view;
        }
    }
}

//! `ui-preferences.json`, the original's file (schema 3):
//!
//! ```json
//! {"schemaVersion":3,"clock":{"enabled":true,"style":"welfare",
//!  "profiles":{"welfare":{"x":789,"y":348,"scale":100,"color":16777215,
//!   "alpha":255,"customColor":false,"locked":false,"material":1,
//!   "legacySize":false,"width":0,"height":0}, …}}}
//! ```
//!
//! Every face keeps its own profile (place, size, colour, material), so
//! switching faces brings each back where it was. Positions are physical
//! screen pixels of the top-left corner. Files from before profiles (one
//! `x`, `y` and `opacity`) become the active face's profile at the old
//! size. A profile that fails the original's checks keeps its default.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value, json};

use crate::style::{COUNT, Style};
use lume_widget::WidgetMaterial;

pub const MIN_SCALE: i64 = 40;
pub const MAX_SCALE: i64 = 300;
/// A card's side in DIP: a legacy 152 card at 50 % … 720.
pub const CARD_MIN: i64 = 76;
pub const CARD_MAX: i64 = 720;

/// One face's look and place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Appearance {
    /// Top-left corner, physical screen pixels.
    pub x: i32,
    pub y: i32,
    /// Percent, in tens.
    pub scale: i64,
    /// `0xRRGGBB`, used when `custom_color`.
    pub color: u32,
    pub alpha: u8,
    pub custom_color: bool,
    pub locked: bool,
    pub material: WidgetMaterial,
    /// From the first releases: a 320 × 152 strip (152 cards) at 100 %.
    pub legacy_size: bool,
    /// A card's size in DIP once the user resized it; 0 until then.
    pub width: i64,
    pub height: i64,
}

impl Appearance {
    const fn at(x: i32, y: i32) -> Self {
        Self {
            x,
            y,
            scale: 100,
            color: 0x00ff_ffff,
            alpha: 255,
            custom_color: false,
            locked: false,
            material: WidgetMaterial::Liquid,
            legacy_size: false,
            width: 0,
            height: 0,
        }
    }

    fn valid(&self) -> bool {
        let card = |v: i64| (CARD_MIN..=CARD_MAX).contains(&v);
        (MIN_SCALE..=MAX_SCALE).contains(&self.scale)
            && self.scale % 10 == 0
            && self.color <= 0x00ff_ffff
            && ((self.width == 0 && self.height == 0) || (card(self.width) && card(self.height)))
    }

    fn read(v: &Value, base: Self) -> Option<Self> {
        let o = v.as_object()?;
        let int = |k: &str, d: i64| o.get(k).map_or(Some(d), Value::as_i64);
        let flag = |k: &str, d: bool| o.get(k).map_or(Some(d), Value::as_bool);
        let next = Self {
            x: i32::try_from(int("x", i64::from(base.x))?)
                .ok()?
                .clamp(-32768, 32767),
            y: i32::try_from(int("y", i64::from(base.y))?)
                .ok()?
                .clamp(-32768, 32767),
            scale: int("scale", base.scale)?,
            color: u32::try_from(int("color", i64::from(base.color))?).ok()?,
            alpha: u8::try_from(int("alpha", i64::from(base.alpha))?).ok()?,
            custom_color: flag("customColor", base.custom_color)?,
            locked: flag("locked", base.locked)?,
            // Files from before materials keep the default.
            material: WidgetMaterial::from_code(int("material", base.material.code())?)
                .filter(|m| *m != WidgetMaterial::Solid)?,
            legacy_size: flag("legacySize", base.legacy_size)?,
            width: int("width", base.width)?,
            height: int("height", base.height)?,
        };
        next.valid().then_some(next)
    }

    fn write(&self) -> Value {
        json!({
            "x": self.x, "y": self.y, "scale": self.scale, "color": self.color,
            "alpha": self.alpha, "customColor": self.custom_color, "locked": self.locked,
            "material": self.material.code(), "legacySize": self.legacy_size,
            "width": self.width, "height": self.height,
        })
    }

    /// The scale the settings page shows: a legacy strip shows its size on
    /// the new 400-wide base.
    pub fn shown_scale(&self, style: Style) -> i64 {
        let legacy =
            self.legacy_size && (!style.is_card() || (self.width == 0 && self.height == 0));
        if legacy {
            ((self.scale * 8 + 50) / 100) * 10
        } else {
            self.scale
        }
    }
}

fn defaults() -> [Appearance; COUNT] {
    let mut all = [Appearance::at(660, 348); COUNT];
    all[0] = Appearance::at(789, 348);
    all[1] = Appearance::at(532, 288);
    all[2] = Appearance::at(660, 220);
    all
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClockPrefs {
    pub enabled: bool,
    pub style: Style,
    pub profiles: [Appearance; COUNT],
    /// Other keys of the file, kept as they were.
    pub(crate) rest: Map<String, Value>,
}

impl Default for ClockPrefs {
    fn default() -> Self {
        Self {
            enabled: false,
            style: Style::Welfare,
            profiles: defaults(),
            rest: Map::new(),
        }
    }
}

impl ClockPrefs {
    pub fn active(&self) -> &Appearance {
        &self.profiles[self.style.index()]
    }

    pub fn active_mut(&mut self) -> &mut Appearance {
        &mut self.profiles[self.style.index()]
    }

    fn read(file: &Value) -> Self {
        let mut prefs = Self::default();
        let Some(root) = file.as_object() else {
            return prefs;
        };
        prefs.rest.clone_from(root);
        prefs.rest.remove("clock");
        prefs.rest.remove("schemaVersion");
        let Some(clock) = root.get("clock").and_then(Value::as_object) else {
            return prefs;
        };
        if let Some(on) = clock.get("enabled").and_then(Value::as_bool) {
            prefs.enabled = on;
        }
        if let Some(style) = clock
            .get("style")
            .and_then(Value::as_str)
            .and_then(Style::parse)
        {
            prefs.style = style;
        }
        if let Some(profiles) = clock.get("profiles").and_then(Value::as_object) {
            for (name, value) in profiles {
                if let Some(style) = Style::parse(name) {
                    let slot = &mut prefs.profiles[style.index()];
                    if let Some(read) = Appearance::read(value, *slot) {
                        *slot = read;
                    }
                }
            }
        } else if clock.contains_key("x") {
            // Before profiles: one place and an opacity, at the old size.
            let active = prefs.active_mut();
            active.legacy_size = true;
            let int = |k: &str| clock.get(k).and_then(Value::as_i64);
            if let (Some(x), Some(y)) = (int("x"), int("y")) {
                if (x, y) != (1500, 80) {
                    active.x = x.clamp(-32768, 32767) as i32;
                    active.y = y.clamp(-32768, 32767) as i32;
                }
            }
            if let Some(opacity) = int("opacity").filter(|o| *o != 85) {
                active.alpha = ((opacity.clamp(0, 100) * 255 + 50) / 100) as u8;
            }
        }
        prefs
    }

    fn write(&self) -> Value {
        let profiles: Map<String, Value> = Style::ALL
            .iter()
            .map(|s| (s.name().to_owned(), self.profiles[s.index()].write()))
            .collect();
        let mut root = self.rest.clone();
        root.insert("schemaVersion".into(), json!(3));
        root.insert(
            "clock".into(),
            json!({ "enabled": self.enabled, "style": self.style.name(), "profiles": profiles }),
        );
        Value::Object(root)
    }
}

impl Serialize for ClockPrefs {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.write().serialize(s)
    }
}

impl<'de> Deserialize<'de> for ClockPrefs {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Self::read(&Value::deserialize(d)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_originals_file_and_writes_it_back() {
        let file = json!({"schemaVersion":3,"clock":{"enabled":true,"style":"analogSquare","profiles":{
            "analogSquare":{"x":-100,"y":40,"scale":120,"color":255,"alpha":128,"customColor":true,
              "locked":true,"material":3,"legacySize":false,"width":300,"height":240},
            "mond":{"x":1,"y":2,"scale":55}}}, "extra": [1]});
        let p = ClockPrefs::read(&file);
        assert!(p.enabled);
        assert_eq!(p.style, Style::AnalogSquare);
        let a = p.active();
        assert_eq!(
            (a.x, a.width, a.material),
            (-100, 300, WidgetMaterial::Acrylic)
        );
        // 55 % is not a step: the default stays.
        assert_eq!(p.profiles[Style::Mond.index()], defaults()[1]);
        let back = ClockPrefs::read(&p.write());
        assert_eq!(back, p);
        assert_eq!(p.write()["extra"], json!([1]));
        assert_eq!(
            p.write()["clock"]["profiles"].as_object().unwrap().len(),
            COUNT
        );
    }

    #[test]
    fn files_from_before_profiles() {
        let p = ClockPrefs::read(
            &json!({"clock":{"enabled":true,"x":20,"y":30,"opacity":50,"style":"mond"}}),
        );
        let a = p.active();
        assert_eq!(p.style, Style::Mond);
        assert!(a.legacy_size);
        assert_eq!((a.x, a.y, a.alpha), (20, 30, 128));
        assert_eq!(a.shown_scale(Style::Mond), 80);
    }
}

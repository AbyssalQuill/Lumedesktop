//! The island's settings, in the original's three files:
//!
//! * `dynamic-island-preferences.json`: `enabled` (off by default).
//! * `dynamic-island-preferences-display.json`: [`Display`].
//! * `dynamic-island-preferences-notifications.json`: [`Messages`].
//!
//! Keys this build does not use yet (the countdown, the workspace layout,
//! the compact side widgets) are carried through unchanged, so a save never
//! loses them. Unknown values fall back to the default instead of failing
//! the whole file.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

/// Lenient string enums: an unknown string reads as the default.
macro_rules! string_enum {
    ($(#[$m:meta])* $name:ident { $($(#[$vm:meta])* $variant:ident = $text:literal),+ $(,)? } default $default:ident) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
        pub enum $name { $($(#[$vm])* $variant,)+ }
        impl $name {
            pub fn id(self) -> &'static str {
                match self { $(Self::$variant => $text,)+ }
            }
        }
        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str(self.id())
            }
        }
        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let v = Value::deserialize(d)?;
                Ok(match v.as_str() {
                    $(Some($text) => Self::$variant,)+
                    _ => Self::$default,
                })
            }
        }
    };
}

string_enum!(
    /// `small` 0.86×, `standard` 1.2×, `large` 1.4× the design size.
    Size { Small = "small", #[default] Standard = "standard", Large = "large" } default Standard
);
string_enum!(
    /// `standard` hangs from the top edge with concave shoulders; `capsule`
    /// floats 8 DIPs below it.
    Shape { Standard = "standard", #[default] Capsule = "capsule" } default Capsule
);
string_enum!(
    /// `none` is the classic opaque black capsule.
    IslandMaterial {
        #[default] None = "none",
        LiquidGlass = "liquid-glass",
        Frosted = "frosted-glass",
        Acrylic = "acrylic",
    } default None
);
string_enum!(Speed { Slow = "slow", #[default] Normal = "normal", Fast = "fast" } default Normal);
string_enum!(Bounce { Subtle = "subtle", #[default] Normal = "normal", Bouncy = "bouncy" } default Normal);

impl Size {
    pub fn scale(self) -> f32 {
        match self {
            Self::Small => 0.86,
            Self::Standard => 1.2,
            Self::Large => 1.4,
        }
    }
}

impl Speed {
    /// Multiplies every spring's frequency (duration ÷ rate).
    pub fn rate(self) -> f32 {
        match self {
            Self::Slow => 0.55,
            Self::Normal => 1.0,
            Self::Fast => 1.75,
        }
    }
}

impl Bounce {
    /// Multiplies the size springs' damping ratio.
    pub fn damping(self) -> f32 {
        match self {
            Self::Subtle => 1.25,
            Self::Normal => 1.0,
            Self::Bouncy => 0.64,
        }
    }
}

/// `dynamic-island-preferences-display.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Display {
    pub version: u32,
    /// −1 primary, 0 every monitor, n > 0 the one in `screen_identity`.
    pub screen: i32,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub screen_identity: String,
    /// Step aside for fullscreen apps, games and presentations.
    pub hide_fullscreen: bool,
    /// Above ordinary applications (otherwise windows cover it).
    pub topmost: bool,
    pub hover_expand: bool,
    /// 100–1000 ms in 50 ms steps.
    pub hover_delay_ms: u32,
    pub animation_speed: Speed,
    pub bounce: Bounce,
    /// When idle, tuck against the screen top, leaving a sliver to hover.
    pub auto_hide: bool,
    /// Come out on playback changes.
    pub auto_popup_enabled: bool,
    pub size: Size,
    pub material: IslandMaterial,
    pub shape: Shape,
    /// Everything else, kept as read.
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

impl Default for Display {
    fn default() -> Self {
        Self {
            version: 1,
            screen: -1,
            screen_identity: String::new(),
            hide_fullscreen: true,
            topmost: false,
            hover_expand: false,
            hover_delay_ms: 300,
            animation_speed: Speed::Normal,
            bounce: Bounce::Normal,
            auto_hide: true,
            auto_popup_enabled: true,
            size: Size::Standard,
            material: IslandMaterial::None,
            shape: Shape::Capsule,
            rest: Map::new(),
        }
    }
}

impl Display {
    /// The hover delay in seconds, snapped like the original.
    pub fn hover_delay(&self) -> f64 {
        let ms = self.hover_delay_ms.clamp(100, 1000);
        f64::from((ms + 25) / 50 * 50) / 1000.0
    }
}

/// `dynamic-island-preferences.json`: only `enabled` is the island's; the
/// rest belongs to the old widget host and is kept.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Switch {
    pub enabled: bool,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

/// The message part of `dynamic-island-preferences-notifications.json`
/// (`{"version":1,"preferences":{…}}`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Messages {
    pub version: u32,
    pub preferences: MessagePrefs,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MessagePrefs {
    #[serde(rename = "messagesQQ")]
    pub messages_qq: bool,
    #[serde(rename = "messagesWeChat")]
    pub messages_wechat: bool,
    /// Show the message text, not only who sent it.
    pub message_preview: bool,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

impl MessagePrefs {
    /// The programs whose notices reach the island (D48). QQ is read from
    /// its toasts and, failing that, its taskbar flash; `WeChat` sends no
    /// toasts, so only its flash counts.
    pub fn sources(&self) -> Vec<lume_platform::NoticeSource> {
        let mut out = Vec::new();
        if self.messages_qq {
            out.push(lume_platform::NoticeSource {
                key: "qq".into(),
                name: "QQ".into(),
                apps: vec!["QQ".into(), "qq.exe".into()],
                toasts: true,
                text: self.message_preview,
                flashes: true,
            });
        }
        if self.messages_wechat {
            out.push(lume_platform::NoticeSource {
                key: "wechat".into(),
                name: "微信".into(),
                apps: vec!["wechat.exe".into(), "weixin.exe".into()],
                toasts: false,
                text: false,
                flashes: true,
            });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_original_display_file_reads_and_keeps_what_it_does_not_use() {
        let json = r#"{"version":1,"screen":0,"hideFullscreen":false,"topmost":true,
            "size":"large","material":"liquid-glass","shape":"standard","bounce":"bouncy",
            "animationSpeed":"warp","countdownTitle":"考试","expandedLayout":7}"#;
        let d: Display = serde_json::from_str(json).unwrap();
        assert_eq!(d.screen, 0);
        assert!(!d.hide_fullscreen && d.topmost);
        assert_eq!(d.size, Size::Large);
        assert_eq!(d.material, IslandMaterial::LiquidGlass);
        assert_eq!(d.shape, Shape::Standard);
        assert_eq!(d.bounce, Bounce::Bouncy);
        assert_eq!(d.animation_speed, Speed::Normal, "unknown speed");
        let back = serde_json::to_value(&d).unwrap();
        assert_eq!(back["countdownTitle"], "考试");
        assert_eq!(back["expandedLayout"], 7);
        assert_eq!(back["material"], "liquid-glass");
    }

    #[test]
    fn message_switches_choose_the_sources() {
        let m: Messages = serde_json::from_str(
            r#"{"version":1,"preferences":{"messagesQQ":true,"messagesWeChat":false,"waterGoal":8}}"#,
        )
        .unwrap();
        let s = m.preferences.sources();
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].key, "qq");
        assert_eq!(
            serde_json::to_value(&m).unwrap()["preferences"]["waterGoal"],
            8
        );
    }
}

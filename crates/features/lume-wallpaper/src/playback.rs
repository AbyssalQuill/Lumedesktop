//! `Wallpapers\preferences.json`: which wallpaper each monitor shows
//! (`core/wallpaper/playback_preferences.cpp`).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DisplayPref {
    /// The monitor's identity (the original's display id, D50).
    pub display: String,
    pub wallpaper_id: String,
    pub paused: bool,
    /// 0–100.
    pub volume: u8,
    /// `cover` or `contain`.
    pub fit: String,
}

impl Default for DisplayPref {
    fn default() -> Self {
        Self {
            display: String::new(),
            wallpaper_id: String::new(),
            paused: false,
            volume: 0,
            fit: "cover".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Playback {
    pub version: u32,
    /// Pause moving wallpapers under fullscreen apps (opt-in, as before).
    pub pause_fullscreen: bool,
    pub displays: Vec<DisplayPref>,
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            version: 1,
            pause_fullscreen: false,
            displays: Vec::new(),
        }
    }
}

impl Playback {
    pub fn get(&self, display: &str) -> Option<&DisplayPref> {
        self.displays.iter().find(|d| d.display == display)
    }

    pub fn entry(&mut self, display: &str) -> &mut DisplayPref {
        if let Some(i) = self.displays.iter().position(|d| d.display == display) {
            return &mut self.displays[i];
        }
        self.displays.push(DisplayPref {
            display: display.to_owned(),
            ..DisplayPref::default()
        });
        self.displays.last_mut().expect("just pushed")
    }
}

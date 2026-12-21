//! Wallpapers behind the desktop icons, one per monitor (D51).

use std::path::PathBuf;

use crate::Monitor;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WallpaperKind {
    /// A still picture: becomes the monitor's system wallpaper.
    Still,
    /// Video or an animated picture: played behind the icons.
    Moving,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WallpaperSpec {
    pub path: PathBuf,
    pub kind: WallpaperKind,
    /// Fill the screen (cropping) rather than fit inside it.
    pub cover: bool,
    /// 0–100; 0 plays without sound.
    pub volume: u8,
    pub paused: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum WallpaperStatus {
    #[default]
    Off,
    Loading,
    Showing,
    Paused,
    /// Why it could not be shown, in a few words.
    Failed(String),
}

pub trait Wallpapers {
    /// Shows `spec` on `monitor`, or puts back the system's own wallpaper.
    /// Progress arrives as [`crate::Event::WallpaperChanged`].
    fn show(&mut self, monitor: &Monitor, spec: Option<WallpaperSpec>);
    /// Pauses or resumes a moving wallpaper (stills ignore it).
    fn set_paused(&mut self, identity: &str, paused: bool);
    fn status(&self, identity: &str) -> WallpaperStatus;
}

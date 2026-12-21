//! Wallpapers per monitor from the local library (`core/wallpaper`,
//! `apps/shell/wallpaper_session.cpp`), in the original's files under
//! `Wallpapers\`: `library.json` and `preferences.json`.
//!
//! * [`Wallpaper`]: which monitor shows what, fullscreen pausing.
//! * [`library`]: the library and importing.
//! * [`playback`]: the per-monitor choices.
//!
//! Showing is the platform's ([`lume_platform::Wallpapers`], D51): stills
//! become the monitor's system wallpaper, moving ones play behind the
//! icons. Online wallpapers went with the downloads (D49).

pub mod library;
pub mod playback;
mod wallpaper;

pub use wallpaper::Wallpaper;

#[cfg(test)]
mod tests;

//! What other programs are playing and saying: the system media session
//! and app notifications, as the island needs them (D47, D48).

use lume_scene::{Color, ImageId};

/// The system's current media session (another program's player).
#[derive(Debug, Clone, PartialEq)]
pub struct NowPlaying {
    /// The player's `AppUserModelID`.
    pub app: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    /// Seconds into the track at `read_at`. `None` when the player reports
    /// no timeline: the island never invents one (#119).
    pub position: Option<f64>,
    /// Seconds; `0` when unknown.
    pub duration: f64,
    /// [`crate::Host::now`] when `position` was read.
    pub read_at: f64,
    /// The cover, square-cropped, while the player offers one.
    pub artwork: Option<ImageId>,
    /// The cover's dominant vivid colour, for the playback bars.
    pub accent: Option<Color>,
    pub can_previous: bool,
    pub can_next: bool,
}

impl NowPlaying {
    /// The position at `now`, carried forward while playing.
    pub fn position_at(&self, now: f64) -> Option<f64> {
        let at = self.position?;
        let moved = if self.playing {
            now - self.read_at
        } else {
            0.0
        };
        let p = at + moved.max(0.0);
        Some(if self.duration > 0.0 {
            p.min(self.duration)
        } else {
            p
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaCommand {
    Toggle,
    Previous,
    Next,
    /// Brings the player's window forward.
    Open,
}

pub trait Media {
    fn now_playing(&self) -> Option<&NowPlaying>;
    /// Follows the session while `on`; changes arrive as
    /// [`crate::Event::MediaChanged`]. Off releases the session manager.
    fn watch(&mut self, on: bool);
    fn command(&mut self, command: MediaCommand);
}

/// Which programs may surface in the island. A toast matches when its
/// `AppUserModelID` equals one of `apps`, or ends with `!` plus it; a taskbar
/// flash matches when the window's executable file name is one of `apps`.
/// Comparison ignores case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeSource {
    /// Stable key ("qq", "wechat"), carried into [`Notice::source`].
    pub key: String,
    /// Shown as the notice's heading ("QQ", "微信").
    pub name: String,
    pub apps: Vec<String>,
    /// Read toasts through the notification listener (needs the user's
    /// permission once).
    pub toasts: bool,
    /// Pass the toast's text on; off keeps only who sent it.
    pub text: bool,
    /// Treat a taskbar flash as a notice. A flash only says the app wants
    /// attention: such notices carry no text.
    pub flashes: bool,
}

/// One notification from another program.
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub source: String,
    /// The app's display name.
    pub app: String,
    pub title: String,
    pub body: String,
    pub icon: Option<ImageId>,
    /// Opaque; hands the notice back to [`Notices::open`].
    pub token: u64,
}

/// Whether the toast listener may read notifications.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NoticeAccess {
    #[default]
    Unknown,
    Allowed,
    Denied,
}

pub trait Notices {
    /// Listens for `sources`; empty stops and releases everything.
    fn watch(&mut self, sources: &[NoticeSource]);
    fn access(&self) -> NoticeAccess;
    /// Notices received since the last call, oldest first. Each arrival
    /// posts [`crate::Event::NoticesArrived`].
    fn take(&mut self) -> Vec<Notice>;
    /// Activates the program a notice came from.
    fn open(&mut self, token: u64);
}

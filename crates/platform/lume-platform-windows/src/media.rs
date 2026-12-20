//! The system media session (D47): what another program is playing, read
//! from `GlobalSystemMediaTransportControlsSessionManager` on its own MTA
//! worker, because the `WinRT` calls block and must never stall the UI
//! thread (`system_media_session.cpp`).
//!
//! The manager's and the sessions' change events only flag a read; one
//! read runs at a time, and the cover is decoded only when the track
//! changes.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::Instant;

use lume_platform::{Media, MediaCommand, NowPlaying};
use lume_scene::{Color, ImageId};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform,
    ColorManagementMode, ExifOrientationMode,
};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackControls as Controls,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::IRandomAccessStream;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows_core::Interface;

use crate::controls::wait;
use crate::worker::Job;

const DEADLINE: std::time::Duration = std::time::Duration::from_secs(2);
/// Covers are decoded at this size (the expanded card shows 58 DIPs).
const COVER_PX: u32 = 160;

/// A cover read on the worker.
#[derive(Debug)]
pub enum Cover {
    /// Same track as the last read.
    Same,
    None,
    /// Straight BGRA, square, with its accent.
    Pixels(u32, Vec<u8>, Option<Color>),
}

/// One read of the chosen session.
#[derive(Debug)]
#[allow(clippy::struct_field_names)] // `read_at` mirrors `NowPlaying`
pub struct Read {
    pub app: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub position: Option<f64>,
    pub duration: f64,
    pub read_at: f64,
    pub can_previous: bool,
    pub can_next: bool,
    pub cover: Cover,
}

// ---- worker side ------------------------------------------------------------

/// Lives on the media worker while the island watches.
#[derive(Default)]
pub struct Watcher {
    manager: Option<Manager>,
    manager_tokens: Vec<i64>,
    sessions: Vec<(Session, [i64; 3])>,
    chosen: Option<Session>,
    /// The track whose cover the UI has.
    cover_key: Option<String>,
    /// Set by events, cleared by the read they ask for.
    pending: Arc<AtomicBool>,
    requeue: Option<Sender<Job>>,
}

impl std::fmt::Debug for Watcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Watcher")
            .field("on", &self.manager.is_some())
            .field("sessions", &self.sessions.len())
            .finish_non_exhaustive()
    }
}

fn flag(pending: &Arc<AtomicBool>, requeue: &Sender<Job>) -> impl Fn() + Send + 'static {
    let pending = Arc::clone(pending);
    let requeue = requeue.clone();
    move || {
        if !pending.swap(true, Ordering::AcqRel) {
            let _ = requeue.send(Job::MediaRead);
        }
    }
}

impl Watcher {
    /// Starts (with the queue that events re-enter) or stops watching.
    pub fn watch(&mut self, requeue: Option<Sender<Job>>) -> Option<Read> {
        self.stop();
        let requeue = requeue?;
        let manager = Manager::RequestAsync()
            .ok()
            .and_then(|op| wait(&op, Instant::now() + DEADLINE))?;
        let on = flag(&self.pending, &requeue);
        let again = flag(&self.pending, &requeue);
        let resubscribe = {
            let requeue = requeue.clone();
            move || {
                let _ = requeue.send(Job::MediaSessions);
            }
        };
        if let Ok(t) = manager.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
            on();
            Ok(())
        })) {
            self.manager_tokens.push(t);
        }
        if let Ok(t) = manager.SessionsChanged(&TypedEventHandler::new(move |_, _| {
            again();
            resubscribe();
            Ok(())
        })) {
            self.manager_tokens.push(t);
        }
        self.manager = Some(manager);
        self.requeue = Some(requeue);
        self.subscribe();
        self.read()
    }

    fn stop(&mut self) {
        if let Some(m) = self.manager.take() {
            let _ =
                m.RemoveCurrentSessionChanged(self.manager_tokens.first().copied().unwrap_or(0));
            let _ = m.RemoveSessionsChanged(self.manager_tokens.get(1).copied().unwrap_or(0));
        }
        self.manager_tokens.clear();
        self.unsubscribe();
        self.chosen = None;
        self.cover_key = None;
        self.requeue = None;
    }

    fn unsubscribe(&mut self) {
        for (s, [a, b, c]) in self.sessions.drain(..) {
            let _ = s.RemoveMediaPropertiesChanged(a);
            let _ = s.RemovePlaybackInfoChanged(b);
            let _ = s.RemoveTimelinePropertiesChanged(c);
        }
    }

    /// Follows every session: the one shown can change to any of them.
    pub fn subscribe(&mut self) {
        self.unsubscribe();
        let (Some(manager), Some(requeue)) = (&self.manager, &self.requeue) else {
            return;
        };
        let Ok(list) = manager.GetSessions() else {
            return;
        };
        for s in &list {
            let (a, b, c) = (
                flag(&self.pending, requeue),
                flag(&self.pending, requeue),
                flag(&self.pending, requeue),
            );
            let tokens = [
                s.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                    a();
                    Ok(())
                })),
                s.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                    b();
                    Ok(())
                })),
                s.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
                    c();
                    Ok(())
                })),
            ];
            if let [Ok(a), Ok(b), Ok(c)] = tokens {
                self.sessions.push((s, [a, b, c]));
            }
        }
    }

    /// The session to show: the system's current one while it plays, else
    /// any that plays, else the current one. (Upstream #119: a paused
    /// browser tab no longer hides the music app that is playing.)
    fn choose(&self) -> Option<Session> {
        let manager = self.manager.as_ref()?;
        let playing = |s: &Session| {
            s.GetPlaybackInfo()
                .and_then(|i| i.PlaybackStatus())
                .is_ok_and(|st| st == Status::Playing)
        };
        let current = manager.GetCurrentSession().ok();
        if let Some(c) = current.as_ref().filter(|c| playing(c)) {
            return Some(c.clone());
        }
        let list = manager.GetSessions().ok()?;
        list.into_iter().find(playing).or(current)
    }

    pub fn read(&mut self) -> Option<Read> {
        self.pending.store(false, Ordering::Release);
        let session = self.choose();
        self.chosen.clone_from(&session);
        let Some(s) = session else {
            self.cover_key = None;
            return None;
        };
        let props = s
            .TryGetMediaPropertiesAsync()
            .ok()
            .and_then(|op| wait(&op, Instant::now() + DEADLINE))?;
        let title = props.Title().map(|t| t.to_string()).unwrap_or_default();
        let artist = props.Artist().map(|t| t.to_string()).unwrap_or_default();
        let app = s
            .SourceAppUserModelId()
            .map(|t| t.to_string())
            .unwrap_or_default();
        if title.is_empty() && artist.is_empty() {
            return None;
        }
        let info = s.GetPlaybackInfo().ok();
        let playing = info
            .as_ref()
            .and_then(|i| i.PlaybackStatus().ok())
            .is_some_and(|st| st == Status::Playing);
        let controls = info.as_ref().and_then(|i| i.Controls().ok());
        let enabled = |f: fn(&Controls) -> windows_core::Result<bool>| {
            controls.as_ref().and_then(|c| f(c).ok()).unwrap_or(true)
        };
        let (position, duration) = timeline(&s, playing);
        let key = format!("{app}\u{1}{title}\u{1}{artist}");
        let cover = if self.cover_key.as_deref() == Some(&key) {
            Cover::Same
        } else {
            self.cover_key = Some(key);
            props
                .Thumbnail()
                .ok()
                .and_then(|t| decode_cover(&t))
                .map_or(Cover::None, |(px, pixels)| {
                    let accent = accent(&pixels);
                    Cover::Pixels(px, pixels, accent)
                })
        };
        Some(Read {
            app,
            title,
            artist,
            playing,
            position,
            duration,
            read_at: crate::util::now(),
            can_previous: enabled(Controls::IsPreviousEnabled),
            can_next: enabled(Controls::IsNextEnabled),
            cover,
        })
    }

    pub fn command(&self, command: MediaCommand) {
        let Some(s) = &self.chosen else { return };
        let op = match command {
            MediaCommand::Toggle => s.TryTogglePlayPauseAsync(),
            MediaCommand::Previous => s.TrySkipPreviousAsync(),
            MediaCommand::Next => s.TrySkipNextAsync(),
            MediaCommand::Open => return,
        };
        // The session confirms with a change event; nothing to wait for.
        if let Ok(op) = op {
            let _ = wait(&op, Instant::now() + DEADLINE);
        }
    }
}

/// Seconds into the track and its length. A player that reports no
/// timeline gets none (never a clock started by Lume).
fn timeline(s: &Session, playing: bool) -> (Option<f64>, f64) {
    let Ok(t) = s.GetTimelineProperties() else {
        return (None, 0.0);
    };
    let ticks =
        |v: windows_core::Result<windows::Foundation::TimeSpan>| v.map_or(0, |v| v.Duration);
    let (start, end, at) = (
        ticks(t.StartTime()),
        ticks(t.EndTime()),
        ticks(t.Position()),
    );
    if end <= start && at <= 0 {
        return (None, 0.0);
    }
    let mut position = (at - start) as f64 / 1e7;
    // The player stamps the position when it reports it; carry it to now.
    if playing && let Ok(updated) = t.LastUpdatedTime() {
        let now = unsafe { GetSystemTimeAsFileTime() };
        let now = (i64::from(now.dwHighDateTime) << 32) | i64::from(now.dwLowDateTime);
        let moved = (now - updated.UniversalTime) as f64 / 1e7;
        if updated.UniversalTime > 0 && (0.0..86_400.0).contains(&moved) {
            position += moved;
        }
    }
    let duration = ((end - start) as f64 / 1e7).max(0.0);
    if duration > 0.0 {
        position = position.min(duration);
    }
    (Some(position.max(0.0)), duration)
}

/// Decodes a cover to a centred `COVER_PX` square, straight BGRA.
fn decode_cover(
    reference: &windows::Storage::Streams::IRandomAccessStreamReference,
) -> Option<(u32, Vec<u8>)> {
    let deadline = Instant::now() + DEADLINE;
    let stream = wait(&reference.OpenReadAsync().ok()?, deadline)?;
    let stream: IRandomAccessStream = stream.cast().ok()?;
    let decoder = wait(&BitmapDecoder::CreateAsync(&stream).ok()?, deadline)?;
    let (w, h) = (decoder.PixelWidth().ok()?, decoder.PixelHeight().ok()?);
    if w == 0 || h == 0 {
        return None;
    }
    let short = w.min(h);
    let (sw, sh) = (
        (w * COVER_PX).div_ceil(short).max(COVER_PX),
        (h * COVER_PX).div_ceil(short).max(COVER_PX),
    );
    let transform = BitmapTransform::new().ok()?;
    transform.SetScaledWidth(sw).ok()?;
    transform.SetScaledHeight(sh).ok()?;
    transform
        .SetInterpolationMode(BitmapInterpolationMode::Fant)
        .ok()?;
    let provider = wait(
        &decoder
            .GetPixelDataTransformedAsync(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Straight,
                &transform,
                ExifOrientationMode::RespectExifOrientation,
                ColorManagementMode::ColorManageToSRgb,
            )
            .ok()?,
        deadline,
    )?;
    let data = provider.DetachPixelData().ok()?;
    let (x0, y0) = ((sw - COVER_PX) / 2, (sh - COVER_PX) / 2);
    let mut out = Vec::with_capacity((COVER_PX * COVER_PX * 4) as usize);
    for y in y0..y0 + COVER_PX {
        let row = ((y * sw + x0) * 4) as usize;
        out.extend_from_slice(data.get(row..row + (COVER_PX * 4) as usize)?);
    }
    Some((COVER_PX, out))
}

/// The cover's dominant vivid colour, lifted so it reads on black.
fn accent(bgra: &[u8]) -> Option<Color> {
    let (mut r, mut g, mut b, mut n) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for px in bgra.chunks_exact(4).step_by(3) {
        let (pb, pg, pr) = (f32::from(px[0]), f32::from(px[1]), f32::from(px[2]));
        let max = pr.max(pg).max(pb);
        let min = pr.min(pg).min(pb);
        if px[3] < 128 || max < 70.0 || (max - min) / max < 0.35 {
            continue;
        }
        let weight = (max - min) / 255.0;
        r += pr * weight;
        g += pg * weight;
        b += pb * weight;
        n += weight;
    }
    if n < 1.0 {
        return None;
    }
    let (r, g, b) = (r / n, g / n, b / n);
    let lift = 210.0 / r.max(g).max(b).max(1.0);
    let c = |v: f32| (v * lift.max(1.0)).min(255.0) as u8;
    Some(Color::rgb(c(r), c(g), c(b)))
}

// ---- UI side ----------------------------------------------------------------

/// What the island reads; fed by the worker's [`Read`]s.
#[derive(Debug)]
pub struct WinMedia {
    pub(crate) workers: crate::worker::Workers,
    playing: Option<NowPlaying>,
    watching: bool,
    /// The cover's image while the track lasts.
    cover: Option<(ImageId, Option<Color>)>,
}

impl WinMedia {
    pub fn new(workers: crate::worker::Workers) -> Self {
        Self {
            workers,
            playing: None,
            watching: false,
            cover: None,
        }
    }

    /// Applies a worker read. `image` registers cover pixels with the
    /// renderer and returns their id. Returns whether anything changed.
    pub fn apply(
        &mut self,
        read: Option<Read>,
        image: impl FnOnce(u32, Vec<u8>) -> Option<ImageId>,
    ) -> (bool, Option<ImageId>) {
        let mut released = None;
        let next = read.map(|r| {
            match r.cover {
                Cover::Same => {}
                Cover::None => released = self.cover.take().map(|c| c.0),
                Cover::Pixels(px, pixels, accent) => {
                    released = self.cover.take().map(|c| c.0);
                    self.cover = image(px, pixels).map(|id| (id, accent));
                }
            }
            NowPlaying {
                app: r.app,
                title: r.title,
                artist: r.artist,
                playing: r.playing,
                position: r.position,
                duration: r.duration,
                read_at: r.read_at,
                artwork: self.cover.map(|c| c.0),
                accent: self.cover.and_then(|c| c.1),
                can_previous: r.can_previous,
                can_next: r.can_next,
            }
        });
        if next.is_none() {
            released = released.or(self.cover.take().map(|c| c.0));
        }
        let changed = next != self.playing;
        self.playing = next;
        (changed, released)
    }
}

impl Media for WinMedia {
    fn now_playing(&self) -> Option<&NowPlaying> {
        self.playing.as_ref()
    }

    fn watch(&mut self, on: bool) {
        if on != self.watching {
            self.watching = on;
            self.workers.send(Job::MediaWatch(on));
        }
    }

    fn command(&mut self, command: MediaCommand) {
        if command != MediaCommand::Open {
            self.workers.send(Job::MediaCommand(command));
            return;
        }
        // Desktop players report their executable ("Spotify.exe") or its
        // stem; packaged ones a full app id.
        if let Some(app) = self.playing.as_ref().map(|p| p.app.clone()) {
            let exe = if app.to_lowercase().ends_with(".exe") {
                app.clone()
            } else {
                format!("{app}.exe")
            };
            self.workers.send(Job::Activate(vec![app, exe], None));
        }
    }
}

//! An in-memory [`Host`] for tests and offline previews.
//!
//! It records what a feature asked for (surfaces, scenes, launches, menus)
//! and lets tests feed events in. Time only moves when the test sends frames.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use lume_geometry::{Edge, Point, Rect, Scale, Size};
use lume_motion::Motion;
use lume_scene::{ImageId, Scene};

use crate::{
    Apps, DesktopItem, DropEffect, Genie, Host, Hotkey, HotkeyId, Layer, Media, MediaCommand, Menu,
    Monitor, MonitorId, Notice, NoticeAccess, NoticeSource, Notices, NowPlaying, PlatformError,
    Program, SettingsPage, ShellCommand, SurfaceId, SurfaceSpec, System, SystemChange,
    SystemDetail, SystemState, TargetInfo, TimerId, WindowId,
};

/// A computer with every control, recording what was asked of it.
#[derive(Debug, Default)]
pub struct HeadlessSystem {
    pub state: SystemState,
    pub changes: Vec<SystemChange>,
    pub watching: Option<SystemDetail>,
    pub opened: Vec<SettingsPage>,
}

impl System for HeadlessSystem {
    fn state(&self) -> &SystemState {
        &self.state
    }

    fn watch(&mut self, on: bool, detail: SystemDetail) {
        self.watching = on.then_some(detail);
    }

    fn set(&mut self, change: SystemChange) {
        let s = &mut self.state;
        match &change {
            SystemChange::Wifi(on) => s.wifi.on = *on,
            SystemChange::Bluetooth(on) => s.bluetooth.on = *on,
            SystemChange::Hotspot(on) => s.hotspot.on = *on,
            SystemChange::Airplane(on) => s.airplane.on = *on,
            SystemChange::Volume(v) => s.volume = *v,
            SystemChange::Mute(m) => s.muted = *m,
            SystemChange::Output(id) => s.output.clone_from(id),
            SystemChange::Brightness(v) => s.level = *v,
            SystemChange::Display(id) => s.display.clone_from(id),
            _ => {}
        }
        self.changes.push(change);
    }

    fn open_settings(&mut self, page: SettingsPage) -> bool {
        self.opened.push(page);
        true
    }
}

/// A media session a test sets up; commands are recorded.
#[derive(Debug, Default)]
pub struct HeadlessMedia {
    pub playing: Option<NowPlaying>,
    pub watching: bool,
    pub commands: Vec<MediaCommand>,
}

impl Media for HeadlessMedia {
    fn now_playing(&self) -> Option<&NowPlaying> {
        self.playing.as_ref()
    }

    fn watch(&mut self, on: bool) {
        self.watching = on;
    }

    fn command(&mut self, command: MediaCommand) {
        if command == MediaCommand::Toggle
            && let Some(p) = &mut self.playing
        {
            p.playing = !p.playing;
        }
        self.commands.push(command);
    }
}

/// A taskbar a test can inspect.
#[derive(Debug, Default)]
pub struct HeadlessTaskbar {
    pub auto_hide: bool,
    pub hidden: bool,
    pub transparent: bool,
    /// Answer of `set_transparent` (Windows 11 says no).
    pub can_be_transparent: bool,
}

impl crate::Taskbar for HeadlessTaskbar {
    fn auto_hide(&self) -> bool {
        self.auto_hide
    }

    fn set_auto_hide(&mut self, on: bool) {
        self.auto_hide = on;
    }

    fn set_hidden(&mut self, hidden: bool) {
        self.hidden = hidden;
    }

    fn set_transparent(&mut self, on: bool) -> bool {
        if self.can_be_transparent {
            self.transparent = on;
        }
        self.can_be_transparent
    }
}

/// Wallpapers shown, by monitor identity.
#[derive(Debug, Default)]
pub struct HeadlessWallpapers {
    pub shown: BTreeMap<String, crate::WallpaperSpec>,
}

impl crate::Wallpapers for HeadlessWallpapers {
    fn show(&mut self, monitor: &Monitor, spec: Option<crate::WallpaperSpec>) {
        match spec {
            Some(s) => {
                self.shown.insert(monitor.identity.clone(), s);
            }
            None => {
                self.shown.remove(&monitor.identity);
            }
        }
    }

    fn set_paused(&mut self, identity: &str, paused: bool) {
        if let Some(s) = self.shown.get_mut(identity) {
            s.paused = paused;
        }
    }

    fn status(&self, identity: &str) -> crate::WallpaperStatus {
        match self.shown.get(identity) {
            Some(s) if s.paused && s.kind == crate::WallpaperKind::Moving => {
                crate::WallpaperStatus::Paused
            }
            Some(_) => crate::WallpaperStatus::Showing,
            None => crate::WallpaperStatus::Off,
        }
    }
}

/// Notices a test queues; opened tokens are recorded.
#[derive(Debug, Default)]
pub struct HeadlessNotices {
    pub sources: Vec<NoticeSource>,
    pub access: NoticeAccess,
    pub queue: Vec<Notice>,
    pub opened: Vec<u64>,
}

impl Notices for HeadlessNotices {
    fn watch(&mut self, sources: &[NoticeSource]) {
        self.sources = sources.to_vec();
    }

    fn access(&self) -> NoticeAccess {
        self.access
    }

    fn take(&mut self) -> Vec<Notice> {
        std::mem::take(&mut self.queue)
    }

    fn open(&mut self, token: u64) {
        self.opened.push(token);
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct HeadlessSurface {
    pub spec: SurfaceSpec,
    pub visible: bool,
    pub hit_region: Vec<Rect>,
    pub scene: Option<Scene>,
    pub presents: usize,
}

/// Every app-related request, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppCall {
    Launch(PathBuf, Vec<PathBuf>),
    Focus(WindowId),
    Minimize(WindowId),
    Close(WindowId),
    Reveal(PathBuf),
}

#[derive(Debug)]
pub struct HeadlessApps {
    pub programs: Vec<Program>,
    pub targets: BTreeMap<PathBuf, TargetInfo>,
    pub calls: Vec<AppCall>,
    /// Paths with no icon (placeholder drawn).
    pub missing_icons: Vec<PathBuf>,
    /// Size reported for every window (`None`: no thumbnails).
    pub window_size: Option<Size>,
    pub desktop: Vec<DesktopItem>,
    pub desktop_refreshes: usize,
    icons: BTreeMap<PathBuf, ImageId>,
}

impl Default for HeadlessApps {
    fn default() -> Self {
        Self {
            programs: Vec::new(),
            targets: BTreeMap::new(),
            calls: Vec::new(),
            missing_icons: Vec::new(),
            window_size: Some(Size::new(1280.0, 800.0)),
            desktop: Vec::new(),
            desktop_refreshes: 0,
            icons: BTreeMap::new(),
        }
    }
}

impl Apps for HeadlessApps {
    fn programs(&self) -> Vec<Program> {
        self.programs.clone()
    }

    fn describe(&self, target: &Path) -> Option<TargetInfo> {
        self.targets.get(target).cloned()
    }

    fn icon(&mut self, target: &Path, _px: u32) -> Option<ImageId> {
        if self.missing_icons.iter().any(|p| p == target) {
            return None;
        }
        let next = ImageId(self.icons.len() as u64 + 1);
        Some(*self.icons.entry(target.to_owned()).or_insert(next))
    }

    fn launch(&mut self, target: &Path, files: &[PathBuf]) -> Result<(), PlatformError> {
        self.calls
            .push(AppCall::Launch(target.to_owned(), files.to_vec()));
        Ok(())
    }

    fn focus(&mut self, window: WindowId) -> Result<(), PlatformError> {
        self.calls.push(AppCall::Focus(window));
        Ok(())
    }

    fn minimize(&mut self, window: WindowId) {
        self.calls.push(AppCall::Minimize(window));
    }

    fn close(&mut self, window: WindowId) {
        self.calls.push(AppCall::Close(window));
    }

    fn window_size(&self, _window: WindowId) -> Option<Size> {
        self.window_size
    }

    fn desktop_items(&self) -> Vec<DesktopItem> {
        self.desktop.clone()
    }

    fn refresh_desktop(&mut self) {
        self.desktop_refreshes += 1;
    }

    fn reveal(&mut self, path: &Path) {
        self.calls.push(AppCall::Reveal(path.to_owned()));
    }
}

/// A context menu a feature asked to show.
#[derive(Debug, Clone, PartialEq)]
pub struct ShownMenu {
    pub surface: SurfaceId,
    pub at: Point,
    pub menu: Menu,
    pub token: u32,
}

/// The in-memory host. Fields are public so tests can arrange and inspect.
#[derive(Debug)]
pub struct HeadlessHost {
    pub monitors: Vec<Monitor>,
    pub motion: Motion,
    pub surfaces: BTreeMap<SurfaceId, HeadlessSurface>,
    pub apps: HeadlessApps,
    pub menus: Vec<ShownMenu>,
    /// The notification-area icon's menu and token, once shown.
    pub app_icon: Option<(Menu, u32)>,
    pub shell: Vec<ShellCommand>,
    pub recycled: Vec<PathBuf>,
    pub drop_effect: Option<DropEffect>,
    /// Luminance reported for every rect.
    pub luminance: Option<f32>,
    pub hotkeys: Vec<Hotkey>,
    /// Pending timers and the delay each was set with.
    pub timers: BTreeMap<TimerId, f64>,
    pub cursor: Option<Point>,
    pub watching_outside_clicks: bool,
    /// How many `watch_outside_clicks(true)` wait for their `false`.
    pub outside_watchers: u32,
    /// The surface last given keyboard focus.
    pub focused: Option<SurfaceId>,
    /// Where the IME was last pointed (`None`: off).
    pub text_input: Option<Rect>,
    pub clipboard: Option<String>,
    /// File dialogs asked for: (folders, title, token).
    pub pickers: Vec<(bool, String, u32)>,
    /// System drags started: (paths, token).
    pub drags: Vec<(Vec<PathBuf>, u32)>,
    /// Genies played: (window, genie, minimizing).
    pub genies: Vec<(WindowId, Genie, bool)>,
    /// The edge watched for summons.
    pub edge_watch: Option<Edge>,
    pub system: HeadlessSystem,
    pub media: HeadlessMedia,
    pub notices: HeadlessNotices,
    pub wallpapers: HeadlessWallpapers,
    pub taskbar: HeadlessTaskbar,
    pub desktop_icons: crate::desktop_icons::HeadlessDesktopIcons,
    /// What [`Host::now`] answers; tests move it.
    pub clock: f64,
    /// What [`Host::local_time`] answers.
    /// The time zone's rules every year (default UTC+8, no daylight time).
    pub zone: crate::ZoneRules,
    /// What `epoch_millis` answers.
    pub epoch: i64,
    /// What `performance` answers, and how often it was asked.
    pub load: Option<crate::performance::Snapshot>,
    pub load_asks: usize,
    /// What `net` answers.
    pub net: Option<std::sync::Arc<crate::net::ScriptedNet>>,
    pub wall: crate::LocalTime,
    /// How many times [`Host::chime`] sounded.
    pub chimes: usize,
    /// The last cursor each surface asked for.
    pub cursors: BTreeMap<SurfaceId, crate::Cursor>,
    /// Work-area edges reserved via `AppBar`.
    pub reserved_work_areas: BTreeMap<MonitorId, (Edge, f32)>,
    pub quit: bool,
    frame_requested: bool,
    next_surface: u32,
    next_timer: u32,
}

impl Default for HeadlessHost {
    fn default() -> Self {
        Self::new()
    }
}

impl HeadlessHost {
    /// One 1920×1080 monitor at 100 % with a 48 px taskbar at the bottom.
    pub fn new() -> Self {
        let bounds = Rect::new(0.0, 0.0, 1920.0, 1080.0);
        Self {
            monitors: vec![Monitor {
                id: MonitorId(1),
                identity: "headless-1".into(),
                bounds,
                work_area: Rect::new(0.0, 0.0, 1920.0, 1032.0),
                scale: Scale::IDENTITY,
                primary: true,
            }],
            motion: Motion::Full,
            surfaces: BTreeMap::new(),
            apps: HeadlessApps::default(),
            menus: Vec::new(),
            app_icon: None,
            shell: Vec::new(),
            recycled: Vec::new(),
            drop_effect: None,
            luminance: Some(0.25),
            hotkeys: Vec::new(),
            timers: BTreeMap::new(),
            cursor: None,
            watching_outside_clicks: false,
            outside_watchers: 0,
            focused: None,
            text_input: None,
            clipboard: None,
            pickers: Vec::new(),
            drags: Vec::new(),
            genies: Vec::new(),
            edge_watch: None,
            system: HeadlessSystem::default(),
            media: HeadlessMedia::default(),
            notices: HeadlessNotices::default(),
            wallpapers: HeadlessWallpapers::default(),
            taskbar: HeadlessTaskbar::default(),
            desktop_icons: crate::desktop_icons::HeadlessDesktopIcons::default(),
            clock: 0.0,
            zone: crate::ZoneRules {
                bias: -480,
                ..crate::ZoneRules::default()
            },
            epoch: 0,
            load: None,
            load_asks: 0,
            net: None,
            wall: crate::LocalTime::default(),
            chimes: 0,
            cursors: BTreeMap::new(),
            reserved_work_areas: BTreeMap::new(),
            quit: false,
            frame_requested: false,
            next_surface: 1,
            next_timer: 1,
        }
    }

    /// Returns whether a frame was requested since the last call.
    pub fn take_frame_request(&mut self) -> bool {
        std::mem::take(&mut self.frame_requested)
    }

    /// Removes and returns the pending timers, soonest first, so a test can
    /// deliver them as [`crate::Event::Timer`].
    pub fn take_timers(&mut self) -> Vec<TimerId> {
        let mut due: Vec<(TimerId, f64)> = std::mem::take(&mut self.timers).into_iter().collect();
        due.sort_by(|a, b| a.1.total_cmp(&b.1));
        due.into_iter().map(|(id, _)| id).collect()
    }

    /// The surface created with `name`.
    pub fn surface(&self, name: &str) -> Option<(SurfaceId, &HeadlessSurface)> {
        self.surfaces
            .iter()
            .find(|(_, s)| s.spec.name == name)
            .map(|(id, s)| (*id, s))
    }
}

impl Host for HeadlessHost {
    fn monitors(&self) -> Vec<Monitor> {
        self.monitors.clone()
    }

    fn motion(&self) -> Motion {
        self.motion
    }

    fn create_surface(&mut self, spec: SurfaceSpec) -> Result<SurfaceId, PlatformError> {
        let id = SurfaceId(self.next_surface);
        self.next_surface += 1;
        self.surfaces.insert(
            id,
            HeadlessSurface {
                spec,
                visible: false,
                hit_region: Vec::new(),
                scene: None,
                presents: 0,
            },
        );
        Ok(id)
    }

    fn destroy_surface(&mut self, id: SurfaceId) {
        self.surfaces.remove(&id);
    }

    fn set_bounds(&mut self, id: SurfaceId, bounds: Rect) {
        if let Some(s) = self.surfaces.get_mut(&id) {
            s.spec.bounds = bounds;
        }
    }

    fn set_layer(&mut self, id: SurfaceId, layer: Layer) {
        if let Some(s) = self.surfaces.get_mut(&id) {
            s.spec.layer = layer;
        }
    }

    fn set_hit_region(&mut self, id: SurfaceId, region: &[Rect]) {
        if let Some(s) = self.surfaces.get_mut(&id) {
            s.hit_region = region.to_vec();
        }
    }

    fn set_visible(&mut self, id: SurfaceId, visible: bool) {
        if let Some(s) = self.surfaces.get_mut(&id) {
            s.visible = visible;
        }
    }

    fn present(&mut self, id: SurfaceId, scene: &Scene) {
        if let Some(s) = self.surfaces.get_mut(&id) {
            if s.scene.as_ref() != Some(scene) {
                s.scene = Some(scene.clone());
                s.presents += 1;
            }
        }
    }

    fn set_drop_effect(&mut self, _id: SurfaceId, effect: DropEffect) {
        self.drop_effect = Some(effect);
    }

    fn request_frame(&mut self, _surface: SurfaceId) {
        self.frame_requested = true;
    }

    fn measure_text(&self, text: &str, size: f32) -> f32 {
        // Latin glyphs average a little over half an em; CJK is one em.
        text.chars()
            .map(|c| if c.is_ascii() { 0.55 } else { 1.0 })
            .sum::<f32>()
            * size
    }

    fn backdrop_luminance(&self, _rect: Rect) -> Option<f32> {
        self.luminance
    }

    fn set_timer(&mut self, seconds: f64) -> TimerId {
        let id = TimerId(self.next_timer);
        self.next_timer += 1;
        self.timers.insert(id, seconds);
        id
    }

    fn cancel_timer(&mut self, id: TimerId) {
        self.timers.remove(&id);
    }

    fn cursor(&self) -> Option<Point> {
        self.cursor
    }

    fn focus(&mut self, id: SurfaceId) {
        self.focused = Some(id);
    }

    fn watch_screen_edge(&mut self, edge: Option<Edge>) {
        self.edge_watch = edge;
    }

    fn minimize_into(&mut self, window: WindowId, genie: Genie) {
        self.genies.push((window, genie, true));
        self.apps.minimize(window);
    }

    fn restore_from(&mut self, window: WindowId, genie: Genie) -> Result<(), PlatformError> {
        self.genies.push((window, genie, false));
        self.apps.focus(window)
    }

    fn set_text_input(&mut self, _id: SurfaceId, caret: Option<Rect>) {
        self.text_input = caret;
    }

    fn caret_blink(&self) -> Option<f64> {
        Some(0.53)
    }

    fn clipboard_text(&self) -> Option<String> {
        self.clipboard.clone()
    }

    fn set_clipboard_text(&mut self, text: &str) {
        self.clipboard = Some(text.to_owned());
    }

    fn register_hotkey(&mut self, hotkey: Hotkey) -> Result<HotkeyId, PlatformError> {
        self.hotkeys.push(hotkey);
        Ok(HotkeyId(
            u32::try_from(self.hotkeys.len()).unwrap_or(u32::MAX),
        ))
    }

    fn unregister_hotkey(&mut self, _id: HotkeyId) {}

    fn watch_outside_clicks(&mut self, on: bool) {
        self.outside_watchers = if on {
            self.outside_watchers + 1
        } else {
            self.outside_watchers.saturating_sub(1)
        };
        self.watching_outside_clicks = self.outside_watchers > 0;
    }

    fn show_menu(&mut self, surface: SurfaceId, at: Point, menu: &Menu, token: u32) {
        self.menus.push(ShownMenu {
            surface,
            at,
            menu: menu.clone(),
            token,
        });
    }

    fn shell(&mut self, command: ShellCommand) {
        self.shell.push(command);
    }

    fn reserve_work_area(&mut self, monitor: MonitorId, edge: Option<(Edge, f32)>) {
        match edge {
            Some(spec) => {
                self.reserved_work_areas.insert(monitor, spec);
            }
            None => {
                self.reserved_work_areas.remove(&monitor);
            }
        }
    }

    fn show_app_icon(&mut self, menu: &Menu, token: u32) {
        self.app_icon = Some((menu.clone(), token));
    }

    fn pick_files(&mut self, _surface: SurfaceId, folders: bool, title: &str, token: u32) {
        self.pickers.push((folders, title.to_owned(), token));
    }

    fn drag_out(&mut self, _surface: SurfaceId, paths: &[PathBuf], token: u32) {
        self.drags.push((paths.to_vec(), token));
    }

    fn system(&mut self) -> &mut dyn System {
        &mut self.system
    }

    fn apps(&mut self) -> &mut dyn Apps {
        &mut self.apps
    }

    fn media(&mut self) -> &mut dyn Media {
        &mut self.media
    }

    fn notices(&mut self) -> &mut dyn Notices {
        &mut self.notices
    }

    fn now(&self) -> f64 {
        self.clock
    }

    fn text_ink(&self, text: &str, style: &lume_scene::TextStyle) -> lume_scene::TextInk {
        let n = text.chars().count() as f32;
        let width = self.measure_text(text, style.size) + 2.0 * style.spacing * n;
        let height = style.size * 4.0 / 3.0;
        lume_scene::TextInk {
            width,
            height,
            ink: Rect::new(0.0, height * 0.2, width, height * 0.65),
        }
    }

    fn set_cursor(&mut self, surface: SurfaceId, cursor: crate::Cursor) {
        self.cursors.insert(surface, cursor);
    }

    fn local_time(&self) -> crate::LocalTime {
        self.wall
    }

    fn chime(&mut self) {
        self.chimes += 1;
    }

    fn zone_city(&self) -> Option<String> {
        Some("北京".into())
    }

    fn zone_rules(&self, _year: i32) -> Option<crate::ZoneRules> {
        Some(self.zone)
    }

    fn epoch_millis(&self) -> i64 {
        self.epoch
    }

    fn performance(&mut self) -> Option<crate::performance::Snapshot> {
        self.load_asks += 1;
        self.load
    }

    fn net(&self) -> Option<std::sync::Arc<dyn crate::net::Net>> {
        self.net
            .clone()
            .map(|n| n as std::sync::Arc<dyn crate::net::Net>)
    }

    fn wallpapers(&mut self) -> &mut dyn crate::Wallpapers {
        &mut self.wallpapers
    }

    fn taskbar(&mut self) -> &mut dyn crate::Taskbar {
        &mut self.taskbar
    }

    fn desktop_icons(&mut self) -> &mut dyn crate::desktop_icons::DesktopIcons {
        &mut self.desktop_icons
    }

    fn recycle(&mut self, paths: &[PathBuf]) {
        self.recycled.extend_from_slice(paths);
    }

    fn quit(&mut self) {
        self.quit = true;
    }
}

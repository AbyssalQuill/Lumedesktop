//! `Host` on Windows.

use std::collections::HashMap;
use std::path::PathBuf;

use lume_geometry::{Edge, Point, Rect};
use lume_motion::Motion;
use lume_platform::{
    Apps, DropEffect, Genie, Host, Hotkey, HotkeyId, Layer, Menu, Monitor, MonitorId,
    PlatformError, ShellCommand, SurfaceId, SurfaceSpec, TimerId, WindowId,
};
use lume_scene::Scene;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey,
    SetFocus, UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCaretBlinkTime, GetCursorPos, KillTimer, SPI_GETCLIENTAREAANIMATION,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetForegroundWindow, SetTimer, SystemParametersInfoW,
};

use crate::apps::WinApps;
use crate::clock::Clock;
use crate::gfx::Gfx;
use crate::material::Materials;
use crate::monitors::{self, Display};
use crate::surface::Surface;
use crate::util::to_rect;
use crate::worker::Job;

#[derive(Debug)]
pub struct WinHost {
    pub gfx: Gfx,
    pub displays: Vec<Display>,
    pub surfaces: HashMap<SurfaceId, Surface>,
    next_surface: u32,
    pub apps: WinApps,
    pub clock: Clock,
    pub app_icon: crate::app_icon::AppIcon,
    pub owner: HWND,
    pub materials: Materials,
    /// A wallpaper read is under way.
    pub backdrop_pending: bool,
    next_hotkey: u32,
    next_timer: usize,
    /// Fullscreen state per monitor, for change detection.
    pub fullscreen: HashMap<MonitorId, bool>,
    pub genies: crate::genie::Genies,
    pub system: crate::system::WinSystem,
    pub media: crate::media::WinMedia,
    pub notices: crate::notices::WinNotices,
    pub wallpapers: crate::wallpaper::WinWallpapers,
    pub taskbar: crate::taskbar::WinTaskbar,
    pub appbars: crate::appbar::WinAppBars,
    pub performance: crate::performance::Sampler,
    net: std::sync::Arc<crate::net::WinNet>,
    desktop_icons: NoDesktopIcons,
}

impl WinHost {
    pub fn new(gfx: Gfx, apps: WinApps, clock: Clock, owner: HWND) -> Self {
        let system = crate::system::WinSystem::new(apps.workers.clone(), owner);
        let media = crate::media::WinMedia::new(apps.workers.clone());
        let notices = crate::notices::WinNotices::new(apps.workers.clone(), owner);
        let wallpapers = crate::wallpaper::WinWallpapers::new(apps.workers.clone(), owner);
        Self {
            gfx,
            displays: monitors::enumerate(),
            surfaces: HashMap::new(),
            next_surface: 1,
            apps,
            clock,
            app_icon: crate::app_icon::AppIcon::new(owner),
            owner,
            materials: Materials::default(),
            backdrop_pending: false,
            next_hotkey: 1,
            next_timer: crate::FIRST_APP_TIMER,
            fullscreen: HashMap::new(),
            genies: crate::genie::Genies::default(),
            system,
            media,
            notices,
            wallpapers,
            taskbar: crate::taskbar::WinTaskbar::default(),
            appbars: crate::appbar::WinAppBars::default(),
            performance: crate::performance::Sampler::default(),
            net: std::sync::Arc::new(crate::net::WinNet),
            desktop_icons: NoDesktopIcons,
        }
    }

    pub fn refresh_displays(&mut self) {
        self.displays = monitors::enumerate();
        self.appbars.retain_monitors(&self.displays);
        crate::mouse::displays_changed(&self.displays);
        let ids: Vec<SurfaceId> = self.surfaces.keys().copied().collect();
        for id in ids {
            let logical = self.surfaces[&id].spec.bounds;
            self.set_bounds(id, logical);
        }
    }

    /// Moves every genie on (each frame) and puts windows in their new
    /// state when their turn comes.
    pub fn step_genies(&mut self, now: f64) {
        let steps = self.genies.step(now);
        for (window, hwnd, minimize) in steps.place {
            self.apps.workers.send(Job::Place {
                window,
                hwnd,
                minimize,
            });
        }
        if steps.more {
            self.clock.request();
        }
    }

    /// Keeps desktop-layer surfaces just above the desktop.
    pub fn restack(&self) {
        for s in self
            .surfaces
            .values()
            .filter(|s| s.spec.layer == Layer::Desktop && s.visible)
        {
            crate::zorder::above_desktop(s.visual);
        }
    }

    fn physical(&self, r: Rect) -> (Rect, f32) {
        monitors::to_physical(&self.displays, r)
    }

    /// Reads the wallpaper again (it changed, or glass needs the full
    /// images).
    pub fn request_backdrop(&mut self) {
        if !self.backdrop_pending {
            self.backdrop_pending = true;
            let full = self.materials.glass_in_use || self.materials.pipeline.is_none();
            self.apps.workers.send(Job::Backdrop { full });
        }
    }

    /// Redraws every surface's materials after the wallpaper or the
    /// shaders changed.
    pub fn refresh_materials(&mut self) {
        self.materials.generation += 1;
        let ids: Vec<SurfaceId> = self.surfaces.keys().copied().collect();
        for id in ids {
            if let Some(scene) = self.surfaces.get(&id).and_then(|s| s.last.clone()) {
                self.present(id, &scene);
            }
        }
    }
}

impl Host for WinHost {
    fn monitors(&self) -> Vec<Monitor> {
        self.displays.iter().map(|d| d.info.clone()).collect()
    }

    fn motion(&self) -> Motion {
        let mut on = windows_core::BOOL(1);
        unsafe {
            let _ = SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                Some(std::ptr::from_mut(&mut on).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            );
        }
        if on.as_bool() {
            Motion::Full
        } else {
            Motion::Reduced
        }
    }

    fn create_surface(&mut self, spec: SurfaceSpec) -> Result<SurfaceId, PlatformError> {
        let id = SurfaceId(self.next_surface);
        self.next_surface += 1;
        let (physical, k) = self.physical(spec.bounds);
        let layer = spec.layer;
        let accepts_drops = spec.accepts_drops;
        let mut surface = Surface::create(&self.gfx, id, spec, physical, k)
            .map_err(|e| crate::util::os(&e, "create surface"))?;
        surface.set_layer(layer);
        crate::register_windows(&surface, id);
        if accepts_drops {
            if let Some(input) = surface.input {
                let target = crate::drop::DropTarget::create(id, input);
                unsafe {
                    let _ = windows::Win32::System::Ole::RegisterDragDrop(input, &target);
                }
            }
        }
        self.surfaces.insert(id, surface);
        Ok(id)
    }

    fn destroy_surface(&mut self, id: SurfaceId) {
        if let Some(s) = self.surfaces.remove(&id) {
            crate::forget_cursor(id);
            crate::unregister_windows(&s);
            s.destroy();
        }
    }

    fn set_bounds(&mut self, id: SurfaceId, bounds: Rect) {
        let (physical, k) = self.physical(bounds);
        if let Some(s) = self.surfaces.get_mut(&id) {
            s.spec.bounds = bounds;
            s.move_to(physical, k);
            crate::register_windows(s, id);
        }
    }

    fn set_layer(&mut self, id: SurfaceId, layer: Layer) {
        if let Some(s) = self.surfaces.get_mut(&id) {
            s.set_layer(layer);
        }
    }

    fn set_hit_region(&mut self, id: SurfaceId, region: &[Rect]) {
        if let Some(s) = self.surfaces.get_mut(&id) {
            if s.hit != region {
                s.set_region(region);
            }
        }
    }

    fn set_visible(&mut self, id: SurfaceId, visible: bool) {
        if let Some(s) = self.surfaces.get_mut(&id) {
            if s.visible != visible {
                s.show(visible);
                if visible && s.spec.layer == Layer::Desktop {
                    crate::zorder::above_desktop(s.visual);
                }
            }
        }
    }

    fn present(&mut self, id: SurfaceId, scene: &Scene) {
        let Some(s) = self.surfaces.get_mut(&id) else {
            return;
        };
        let scale_changed = s.scene_scale != scene.scale;
        if let Err(e) = s.present(&mut self.gfx, &mut self.materials, scene) {
            crate::log(&format!("present failed: {e}"));
        }
        if scale_changed {
            let hit = s.hit.clone();
            s.set_region(&hit);
            crate::register_windows(s, id);
        }
        if std::mem::take(&mut self.materials.missing_texture) {
            self.request_backdrop();
        }
    }

    fn set_drop_effect(&mut self, _id: SurfaceId, effect: DropEffect) {
        crate::drop::EFFECT.set(effect);
    }

    fn request_frame(&mut self, _surface: SurfaceId) {
        self.clock.request();
    }

    fn measure_text(&self, text: &str, size: f32) -> f32 {
        // DirectWrite layouts are cheap; the format cache needs `&mut`.
        crate::measure(text, size)
    }

    fn text_ink(&self, text: &str, style: &lume_scene::TextStyle) -> lume_scene::TextInk {
        crate::ink(text, style)
    }

    fn set_cursor(&mut self, surface: SurfaceId, cursor: lume_platform::Cursor) {
        let input = self.surfaces.get(&surface).and_then(|s| s.input);
        crate::set_cursor(surface, cursor, input);
    }

    fn chime(&mut self) {
        let _ = unsafe {
            windows::Win32::System::Diagnostics::Debug::MessageBeep(
                windows::Win32::UI::WindowsAndMessaging::MB_ICONINFORMATION,
            )
        };
    }

    fn local_time(&self) -> lume_platform::LocalTime {
        crate::clockwall::now()
    }

    fn zone_city(&self) -> Option<String> {
        crate::clockwall::zone_city()
    }

    fn zone_rules(&self, year: i32) -> Option<lume_platform::ZoneRules> {
        crate::clockwall::zone_rules(year)
    }

    fn epoch_millis(&self) -> i64 {
        crate::clockwall::epoch_millis()
    }

    fn performance(&mut self) -> Option<lume_platform::performance::Snapshot> {
        self.performance.latest()
    }

    fn net(&self) -> Option<std::sync::Arc<dyn lume_platform::net::Net>> {
        Some(self.net.clone())
    }

    fn backdrop_luminance(&self, rect: Rect) -> Option<f32> {
        let (physical, _) = self.physical(rect);
        let c = physical.center();
        self.materials
            .backdrop_at(c.x, c.y)
            .map(|b| b.atlas.luminance(physical))
    }

    fn set_timer(&mut self, seconds: f64) -> TimerId {
        let id = self.next_timer;
        // Ids wrap long before they could collide with a pending timer.
        self.next_timer = if id >= crate::FIRST_APP_TIMER + 0xFFFF {
            crate::FIRST_APP_TIMER
        } else {
            id + 1
        };
        let ms = (seconds * 1000.0).round().clamp(10.0, f64::from(u32::MAX)) as u32;
        unsafe {
            SetTimer(Some(self.owner), id, ms, None);
        }
        TimerId(id as u32)
    }

    fn cancel_timer(&mut self, id: TimerId) {
        unsafe {
            let _ = KillTimer(Some(self.owner), id.0 as usize);
        }
    }

    fn cursor(&self) -> Option<Point> {
        let mut p = POINT::default();
        unsafe { GetCursorPos(&mut p) }.ok()?;
        Some(monitors::to_logical_point(&self.displays, p.x, p.y))
    }

    fn focus(&mut self, id: SurfaceId) {
        let Some(hwnd) = self
            .surfaces
            .get(&id)
            .filter(|s| s.spec.keyboard)
            .and_then(|s| s.input)
        else {
            return;
        };
        unsafe {
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(Some(hwnd));
        }
    }

    fn set_text_input(&mut self, id: SurfaceId, caret: Option<Rect>) {
        let Some(s) = self.surfaces.get(&id) else {
            return;
        };
        let Some(hwnd) = s.input else { return };
        let k = s.pixels_per_unit();
        let caret = caret.map(|c| RECT {
            left: (c.x() * k).round() as i32,
            top: (c.y() * k).round() as i32,
            right: (c.right() * k).round() as i32,
            bottom: (c.bottom() * k).round() as i32,
        });
        crate::text_input::set(hwnd, caret);
    }

    fn caret_blink(&self) -> Option<f64> {
        match unsafe { GetCaretBlinkTime() } {
            0 | u32::MAX => None,
            ms => Some(f64::from(ms) / 1000.0),
        }
    }

    fn clipboard_text(&self) -> Option<String> {
        crate::text_input::clipboard_text(self.owner)
    }

    fn set_clipboard_text(&mut self, text: &str) {
        crate::text_input::set_clipboard_text(self.owner, text);
    }

    fn watch_outside_clicks(&mut self, on: bool) {
        crate::mouse::watch_outside(self.owner, on);
    }

    fn watch_screen_edge(&mut self, edge: Option<Edge>) {
        crate::mouse::watch_edge(self.owner, edge, &self.displays);
    }

    fn register_hotkey(&mut self, hotkey: Hotkey) -> Result<HotkeyId, PlatformError> {
        let id = self.next_hotkey;
        self.next_hotkey += 1;
        let m = hotkey.modifiers;
        let mut mods = MOD_NOREPEAT;
        for (on, flag) in [
            (m.alt, MOD_ALT),
            (m.ctrl, MOD_CONTROL),
            (m.shift, MOD_SHIFT),
            (m.win, MOD_WIN),
        ] {
            if on {
                mods |= flag;
            }
        }
        unsafe {
            RegisterHotKey(
                Some(self.owner),
                id as i32,
                HOT_KEY_MODIFIERS(mods.0),
                hotkey.key,
            )
        }
        .map_err(|e| crate::util::os(&e, "register hotkey"))?;
        Ok(HotkeyId(id))
    }

    fn unregister_hotkey(&mut self, id: HotkeyId) {
        unsafe {
            let _ = UnregisterHotKey(Some(self.owner), id.0 as i32);
        }
    }

    fn show_menu(&mut self, surface: SurfaceId, at: Point, menu: &Menu, token: u32) {
        let Some(s) = self.surfaces.get(&surface) else {
            return;
        };
        let k = s.pixels_per_unit();
        let pt = POINT {
            x: (s.physical.x() + at.x * k).round() as i32,
            y: (s.physical.y() + at.y * k).round() as i32,
        };
        let item = crate::menus::show(self.owner, pt, menu);
        crate::post(lume_platform::Event::Menu { token, item });
    }

    fn show_app_icon(&mut self, menu: &Menu, token: u32) {
        self.app_icon.show(menu, token);
    }

    fn shell(&mut self, command: ShellCommand) {
        match command {
            ShellCommand::StartMenu => crate::menus::start_menu(false),
            ShellCommand::StartContextMenu => crate::menus::start_menu(true),
            ShellCommand::TrayOverflow { anchor, toward } => {
                let (physical, _) = self.physical(anchor);
                crate::menus::tray_overflow(to_rect(physical), toward);
            }
        }
    }

    fn pick_files(&mut self, surface: SurfaceId, folders: bool, title: &str, token: u32) {
        let owner = self
            .surfaces
            .get(&surface)
            .and_then(|s| s.input)
            .unwrap_or(self.owner);
        let paths = crate::shell::pick(owner, folders, title);
        crate::post(lume_platform::Event::Picked { token, paths });
    }

    fn minimize_into(&mut self, window: WindowId, genie: Genie) {
        let Some(hwnd) = self.apps.hwnd(window) else {
            return;
        };
        let icon = self.physical(genie.icon).0;
        let now = crate::util::now();
        if self
            .genies
            .start(window.0, hwnd, icon, genie.edge, genie.seconds, true, now)
        {
            self.clock.request();
        } else {
            self.apps.minimize(window);
        }
    }

    fn restore_from(&mut self, window: WindowId, genie: Genie) -> Result<(), PlatformError> {
        let Some(hwnd) = self.apps.hwnd(window) else {
            return Err(PlatformError::NotFound);
        };
        let icon = self.physical(genie.icon).0;
        let now = crate::util::now();
        if self
            .genies
            .start(window.0, hwnd, icon, genie.edge, genie.seconds, false, now)
        {
            self.clock.request();
            Ok(())
        } else {
            self.apps.focus(window)
        }
    }

    fn drag_out(&mut self, surface: SurfaceId, paths: &[PathBuf], token: u32) {
        let owner = self
            .surfaces
            .get(&surface)
            .and_then(|s| s.input)
            .unwrap_or(self.owner);
        let dropped = crate::shell::drag_out(owner, paths);
        crate::post(lume_platform::Event::DraggedOut { token, dropped });
    }

    fn media(&mut self) -> &mut dyn lume_platform::Media {
        &mut self.media
    }

    fn notices(&mut self) -> &mut dyn lume_platform::Notices {
        &mut self.notices
    }

    fn now(&self) -> f64 {
        crate::util::now()
    }

    fn wallpapers(&mut self) -> &mut dyn lume_platform::Wallpapers {
        &mut self.wallpapers
    }

    fn taskbar(&mut self) -> &mut dyn lume_platform::Taskbar {
        &mut self.taskbar
    }

    fn desktop_icons(&mut self) -> &mut dyn lume_platform::desktop_icons::DesktopIcons {
        &mut self.desktop_icons
    }

    fn system(&mut self) -> &mut dyn lume_platform::System {
        &mut self.system
    }

    fn apps(&mut self) -> &mut dyn Apps {
        &mut self.apps
    }

    fn recycle(&mut self, paths: &[PathBuf]) {
        self.apps.workers.send(Job::Recycle(paths.to_vec()));
    }

    fn reserve_work_area(&mut self, monitor: MonitorId, edge: Option<(Edge, f32)>) {
        if let Some(display) = self.displays.iter().find(|d| d.info.id == monitor).cloned() {
            self.appbars.set(&display, edge);
        }
    }

    fn dock_work_area(&self, monitor: MonitorId) -> Option<Rect> {
        let display = self.displays.iter().find(|d| d.info.id == monitor)?;
        self.appbars.dock_work_area(display)
    }

    fn tray_apps(&self) -> Vec<lume_platform::TrayApp> {
        crate::tray::background_apps()
    }

    fn activate_tray_app(&mut self, exe: &std::path::Path) {
        if let Some(name) = exe.file_name().and_then(|n| n.to_str()) {
            self.apps
                .workers
                .send(Job::Activate(vec![name.to_owned()], None));
        }
    }

    fn quit(&mut self) {
        unsafe { windows::Win32::UI::WindowsAndMessaging::PostQuitMessage(0) };
    }
}

/// 图标隐藏's Windows side is not written yet: no desktop is reported, so
/// the feature does nothing (`lume-desktop-icons` is not wired into the
/// shell either).
#[derive(Debug, Default)]
pub struct NoDesktopIcons;

impl lume_platform::desktop_icons::DesktopIcons for NoDesktopIcons {
    fn visible(&self) -> Option<bool> {
        None
    }

    fn set_visible(&mut self, _visible: bool) -> bool {
        false
    }

    fn watch(&mut self, _on: bool, _all: bool) {}

    fn idle(&self) -> Option<u32> {
        None
    }

    fn busy(&self) -> bool {
        false
    }

    fn double_click(&self) -> (u32, f32, f32) {
        (500, 2.0, 2.0)
    }
}

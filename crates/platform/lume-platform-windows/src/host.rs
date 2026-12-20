//! `Host` on Windows.

use std::collections::HashMap;
use std::path::PathBuf;

use lume_geometry::{Point, Rect};
use lume_motion::Motion;
use lume_platform::{
    Apps, DropEffect, Host, Hotkey, HotkeyId, Layer, Menu, Monitor, MonitorId, PlatformError,
    ShellCommand, SurfaceId, SurfaceSpec, TimerId,
};
use lume_scene::Scene;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey,
    SetFocus, UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCaretBlinkTime, GetCursorPos, HHOOK, KillTimer, SPI_GETCLIENTAREAANIMATION,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetForegroundWindow, SetTimer, SetWindowsHookExW,
    SystemParametersInfoW, UnhookWindowsHookEx, WH_MOUSE_LL,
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
    pub owner: HWND,
    pub materials: Materials,
    /// A wallpaper read is under way.
    pub backdrop_pending: bool,
    next_hotkey: u32,
    next_timer: usize,
    /// The low-level mouse hook while outside clicks are watched.
    mouse_hook: Option<HHOOK>,
    /// Fullscreen state per monitor, for change detection.
    pub fullscreen: HashMap<MonitorId, bool>,
}

impl WinHost {
    pub fn new(gfx: Gfx, apps: WinApps, clock: Clock, owner: HWND) -> Self {
        Self {
            gfx,
            displays: monitors::enumerate(),
            surfaces: HashMap::new(),
            next_surface: 1,
            apps,
            clock,
            owner,
            materials: Materials::default(),
            backdrop_pending: false,
            next_hotkey: 1,
            next_timer: crate::FIRST_APP_TIMER,
            mouse_hook: None,
            fullscreen: HashMap::new(),
        }
    }

    pub fn refresh_displays(&mut self) {
        self.displays = monitors::enumerate();
        let ids: Vec<SurfaceId> = self.surfaces.keys().copied().collect();
        for id in ids {
            let logical = self.surfaces[&id].spec.bounds;
            self.set_bounds(id, logical);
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
        match (on, self.mouse_hook) {
            (true, None) => {
                self.mouse_hook = unsafe {
                    SetWindowsHookExW(
                        WH_MOUSE_LL,
                        Some(crate::outside_click_hook),
                        Some(crate::instance()),
                        0,
                    )
                }
                .map_err(|e| crate::log(&format!("mouse hook failed: {e}")))
                .ok();
            }
            (false, Some(hook)) => {
                unsafe {
                    let _ = UnhookWindowsHookEx(hook);
                }
                self.mouse_hook = None;
            }
            _ => {}
        }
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

    fn drag_out(&mut self, surface: SurfaceId, paths: &[PathBuf], token: u32) {
        let owner = self
            .surfaces
            .get(&surface)
            .and_then(|s| s.input)
            .unwrap_or(self.owner);
        let dropped = crate::shell::drag_out(owner, paths);
        crate::post(lume_platform::Event::DraggedOut { token, dropped });
    }

    fn apps(&mut self) -> &mut dyn Apps {
        &mut self.apps
    }

    fn recycle(&mut self, paths: &[PathBuf]) {
        self.apps.workers.send(Job::Recycle(paths.to_vec()));
    }

    fn quit(&mut self) {
        unsafe { windows::Win32::UI::WindowsAndMessaging::PostQuitMessage(0) };
    }
}

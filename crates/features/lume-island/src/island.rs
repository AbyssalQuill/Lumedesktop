//! State, input and motion (`island_window.cpp`).
//!
//! One `Island` per monitor. Its surface is a fixed stage at the top of the
//! screen that never resizes; the island moves and grows inside it, and only
//! its own rect takes input (upstream: resizing the window every frame made
//! the glass lag behind the shape).

use std::collections::VecDeque;

use lume_geometry::{Point, Rect, Size, Vector};
use lume_motion::{Animate, Motion, Spring, SpringParams};
use lume_platform::{
    Button, Event, Host, Layer, MediaCommand, Menu, MenuItem, Monitor, Notice, NowPlaying,
    PointerEvent, SurfaceId, SurfaceSpec, TimerId,
};
use lume_scene::Scene;

use crate::prefs::{Display, IslandMaterial, Shape};
use crate::shape;

const fn sz(width: f32, height: f32) -> Size {
    Size { width, height }
}

/// The stage the island lives in, design units below the work area's top.
pub const STAGE: Size = sz(420.0, 214.0);
pub const IDLE: Size = sz(120.0, 30.0);
pub const COMPACT: Size = sz(236.0, 34.0);
pub const EXPANDED: Size = sz(372.0, 182.0);
pub const NOTICE: Size = sz(340.0, 62.0);
const HOVER_GROW: Vector = Vector::new(12.0, 3.0);
/// Gap above the floating capsule.
pub const TOP_MARGIN: f32 = 8.0;
/// What stays on screen when tucked away.
pub const SLIVER: f32 = 6.0;

/// Out for this long after something happens, then tucked (auto-hide).
const IDLE_DELAY: f64 = 3.0;
const LEAVE_DELAY: f64 = 1.2;
pub const NOTICE_SECONDS: f64 = 10.0;
/// Playback bars repaint.
const BARS_SECONDS: f64 = 0.08;
const COLLAPSE_AFTER_HOVER: f64 = 0.45;
const COLLAPSE_AFTER_LEAVE: f64 = 3.5;

/// Token for [`Host::show_menu`].
const MENU: u32 = 0x15;
const MENU_MATERIAL: u32 = 1; // + 0..=3
const MENU_SETTINGS: u32 = 10;
const MENU_CLOSE: u32 = 11;
const MATERIALS: [(IslandMaterial, &str); 4] = [
    (IslandMaterial::LiquidGlass, "液态玻璃"),
    (IslandMaterial::Frosted, "磨砂玻璃"),
    (IslandMaterial::Acrylic, "亚克力材质"),
    (IslandMaterial::None, "无材质"),
];

/// What the island asks of the shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IslandRequest {
    SetMaterial(IslandMaterial),
    OpenSettings,
    /// Turn the island off.
    Disable,
}

/// A clickable part of the island.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Previous,
    Toggle,
    Next,
    /// The cover: brings the player forward.
    Cover,
    /// Anywhere else on the island.
    Body,
}

/// The original's spring constants (`MotionParameters`): stiffness and
/// damping per axis, turned into frequency and damping ratio. Speed scales
/// the frequency; bounce scales the size springs' damping ratio.
fn params(axis: usize, display: &Display) -> SpringParams {
    const STIFFNESS: [f32; 5] = [210.0, 260.0, 300.0, 170.0, 230.0];
    const DAMPING: [f32; 5] = [21.0, 24.0, 34.0, 24.0, 30.0];
    let omega = STIFFNESS[axis].sqrt();
    let mut zeta = DAMPING[axis] / (2.0 * omega);
    if axis < 2 {
        zeta *= display.bounce.damping();
    }
    let epsilon = if axis < 2 { 0.05 } else { 0.002 };
    SpringParams::new(omega * display.animation_speed.rate(), zeta, epsilon)
}

#[derive(Debug, Default)]
struct Timers {
    hover: Option<TimerId>,
    collapse: Option<TimerId>,
    idle: Option<TimerId>,
    notice: Option<TimerId>,
    bars: Option<TimerId>,
}

#[derive(Debug)]
pub struct Island {
    pub(crate) display: Display,
    monitor: Monitor,
    surface: Option<SurfaceId>,
    motion: Motion,
    pub(crate) width: Spring,
    pub(crate) height: Spring,
    pub(crate) presence: Spring,
    pub(crate) tuck: Spring,
    pub(crate) shape: Spring,
    /// 0 → 1 as a notice replaces the compact content.
    pub(crate) notice_mix: Spring,
    last_frame: Option<f64>,
    visible: bool,
    /// A fullscreen app covers the monitor.
    suppressed: bool,
    pub(crate) expanded: bool,
    hover_expanded: bool,
    pub(crate) hovered: bool,
    pressed: Option<Hit>,
    pub(crate) hover_hit: Option<Hit>,
    pub(crate) media: Option<NowPlaying>,
    pub(crate) notice: Option<Notice>,
    /// The notice that just ended, drawn while it fades out.
    pub(crate) leaving: Option<Notice>,
    queue: VecDeque<Notice>,
    active_until: f64,
    auto_until: f64,
    timers: Timers,
    layer: Layer,
    pub(crate) now: f64,
    pub(crate) scene: Scene,
    /// Where the island was drawn, scene units.
    pub(crate) rect: Rect,
}

impl Island {
    pub fn new(display: Display, monitor: Monitor) -> Self {
        let spring = |axis, v| Spring::new(v, params(axis, &display));
        Self {
            width: spring(0, IDLE.width),
            height: spring(1, IDLE.height),
            presence: spring(2, 0.0),
            tuck: spring(3, 0.0),
            shape: spring(4, 0.0),
            notice_mix: Spring::new(0.0, params(4, &display)),
            display,
            monitor,
            surface: None,
            motion: Motion::Full,
            last_frame: None,
            visible: false,
            suppressed: false,
            expanded: false,
            hover_expanded: false,
            hovered: false,
            pressed: None,
            hover_hit: None,
            media: None,
            notice: None,
            leaving: None,
            queue: VecDeque::new(),
            active_until: 0.0,
            auto_until: 0.0,
            timers: Timers::default(),
            layer: Layer::Desktop,
            now: 0.0,
            scene: Scene::default(),
            rect: Rect::ZERO,
        }
    }

    pub fn monitor(&self) -> &Monitor {
        &self.monitor
    }

    pub fn surface(&self) -> Option<SurfaceId> {
        self.surface
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    pub fn is_expanded(&self) -> bool {
        self.expanded
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Where the island is on screen, logical pixels.
    pub fn screen_rect(&self) -> Rect {
        let k = self.display.size.scale();
        let origin = self.stage_bounds().origin;
        Rect::new(
            origin.x + self.rect.x() * k,
            origin.y + self.rect.y() * k,
            self.rect.width() * k,
            self.rect.height() * k,
        )
    }

    /// The material the island is drawn with. Glass islands float as
    /// capsules: the glass shaders take rounded rects only (D47).
    pub(crate) fn attached(&self) -> bool {
        self.display.shape == Shape::Standard && self.display.material == IslandMaterial::None
    }

    fn top_inset(&self) -> f32 {
        (self.monitor.work_area.y() - self.monitor.bounds.y()).max(0.0) / self.display.size.scale()
    }

    fn stage_bounds(&self) -> Rect {
        let k = self.display.size.scale();
        let work = self.monitor.work_area;
        let w = STAGE.width * k;
        Rect::new(
            (work.x() + work.width() / 2.0 - w / 2.0).round(),
            self.monitor.bounds.y(),
            w.round(),
            (self.top_inset() * k + STAGE.height * k).round(),
        )
    }

    fn wanted_layer(&self) -> Layer {
        if self.display.topmost || self.notice.is_some() {
            Layer::Overlay
        } else {
            Layer::Desktop
        }
    }

    pub fn start(&mut self, host: &mut dyn Host) {
        self.motion = host.motion();
        self.now = host.now();
        self.media = host.media().now_playing().cloned();
        self.layer = self.wanted_layer();
        let spec = SurfaceSpec {
            name: "island",
            layer: self.layer,
            bounds: self.stage_bounds(),
            input: true,
            accepts_drops: false,
            keyboard: false,
        };
        match host.create_surface(spec) {
            Ok(id) => self.surface = Some(id),
            Err(e) => {
                eprintln!("[lume] island surface: {e}");
                return;
            }
        }
        self.activity(host, IDLE_DELAY);
        self.animate(host);
    }

    pub fn destroy(&mut self, host: &mut dyn Host) {
        for t in [
            self.timers.hover.take(),
            self.timers.collapse.take(),
            self.timers.idle.take(),
            self.timers.notice.take(),
            self.timers.bars.take(),
        ]
        .into_iter()
        .flatten()
        {
            host.cancel_timer(t);
        }
        if let Some(id) = self.surface.take() {
            host.destroy_surface(id);
        }
    }

    pub fn set_display(&mut self, host: &mut dyn Host, display: Display) {
        self.display = display;
        for (axis, s) in [
            &mut self.width,
            &mut self.height,
            &mut self.presence,
            &mut self.tuck,
            &mut self.shape,
        ]
        .into_iter()
        .enumerate()
        {
            s.params = params(axis, &self.display);
        }
        self.notice_mix.params = params(4, &self.display);
        self.place(host);
        self.animate(host);
    }

    pub fn set_monitor(&mut self, host: &mut dyn Host, monitor: Monitor) {
        self.monitor = monitor;
        self.place(host);
        self.redraw(host);
    }

    fn place(&mut self, host: &mut dyn Host) {
        let Some(id) = self.surface else { return };
        host.set_bounds(id, self.stage_bounds());
        let layer = self.wanted_layer();
        if layer != self.layer {
            self.layer = layer;
            host.set_layer(id, layer);
        }
    }

    // ---- what the island shows --------------------------------------------

    /// Shows another program's notice, after the one on screen. A newer
    /// notice from the same source replaces a waiting one instead of
    /// queueing behind it.
    pub fn show_notice(&mut self, host: &mut dyn Host, notice: Notice) {
        if self.suppressed || self.surface.is_none() {
            return;
        }
        if self.notice.is_none() {
            self.start_notice(host, notice);
            return;
        }
        if self
            .notice
            .as_ref()
            .is_some_and(|n| n.source == notice.source)
        {
            self.notice = Some(notice);
            self.restart_notice_timer(host);
            self.redraw(host);
            return;
        }
        if let Some(waiting) = self.queue.iter_mut().find(|n| n.source == notice.source) {
            *waiting = notice;
        } else {
            self.queue.push_back(notice);
        }
    }

    fn start_notice(&mut self, host: &mut dyn Host, notice: Notice) {
        self.notice = Some(notice);
        self.restart_notice_timer(host);
        self.place(host);
        self.activity(host, NOTICE_SECONDS);
        self.animate(host);
    }

    fn restart_notice_timer(&mut self, host: &mut dyn Host) {
        if let Some(t) = self.timers.notice.take() {
            host.cancel_timer(t);
        }
        self.timers.notice = Some(host.set_timer(NOTICE_SECONDS));
    }

    fn end_notice(&mut self, host: &mut dyn Host) {
        if let Some(t) = self.timers.notice.take() {
            host.cancel_timer(t);
        }
        self.leaving = self.notice.take();
        if let Some(next) = self.queue.pop_front() {
            self.start_notice(host, next);
            return;
        }
        self.place(host);
        self.activity(host, LEAVE_DELAY);
        self.animate(host);
    }

    /// Drops the notice on screen and every waiting one.
    pub fn clear_notices(&mut self, host: &mut dyn Host) {
        self.queue.clear();
        if self.notice.is_some() {
            self.end_notice(host);
        }
    }

    fn media_changed(&mut self, host: &mut dyn Host) {
        let next = host.media().now_playing().cloned();
        let key = |m: &Option<NowPlaying>| {
            m.as_ref()
                .map(|m| (m.app.clone(), m.title.clone(), m.artist.clone(), m.playing))
        };
        let news = key(&next) != key(&self.media);
        self.media = next;
        if self.media.is_none() && self.expanded {
            self.expanded = false;
        }
        if news && self.media.is_some() && self.display.auto_popup_enabled {
            self.auto_until = self.auto_until.max(host.now() + IDLE_DELAY);
            self.arm_idle(host);
        }
        self.animate(host);
    }

    pub(crate) fn has_media(&self) -> bool {
        self.media.is_some()
    }

    // ---- motion -----------------------------------------------------------

    fn arm_idle(&mut self, host: &mut dyn Host) {
        if let Some(t) = self.timers.idle.take() {
            host.cancel_timer(t);
        }
        let until = self.active_until.max(self.auto_until);
        let now = host.now();
        if self.display.auto_hide && until > now {
            self.timers.idle = Some(host.set_timer(until - now + 0.02));
        }
    }

    /// Keeps the island out for `hold` seconds.
    fn activity(&mut self, host: &mut dyn Host, hold: f64) {
        self.active_until = self.active_until.max(host.now() + hold);
        self.arm_idle(host);
    }

    fn target_size(&self) -> Size {
        if self.notice.is_some() && !self.expanded {
            return NOTICE;
        }
        if self.expanded {
            return EXPANDED;
        }
        let (base, grow) = if self.has_media() {
            (COMPACT, 1.0)
        } else {
            (IDLE, 0.5)
        };
        if self.hovered {
            Size::new(
                base.width + HOVER_GROW.dx * grow,
                base.height + HOVER_GROW.dy * grow,
            )
        } else {
            base
        }
    }

    fn targets(&mut self) {
        let size = self.target_size();
        self.width.retarget(size.width);
        self.height.retarget(size.height);
        self.presence
            .retarget(if self.suppressed { 0.0 } else { 1.0 });
        self.shape.retarget(if self.attached() { 1.0 } else { 0.0 });
        self.notice_mix
            .retarget(if self.notice.is_some() && !self.expanded {
                1.0
            } else {
                0.0
            });
        let idle = self.display.auto_hide && self.now >= self.active_until.max(self.auto_until);
        let tucked = idle && !self.hovered && !self.expanded && self.notice.is_none();
        self.tuck.retarget(if tucked { 1.0 } else { 0.0 });
    }

    fn springs(&mut self) -> [&mut Spring; 6] {
        [
            &mut self.width,
            &mut self.height,
            &mut self.presence,
            &mut self.tuck,
            &mut self.shape,
            &mut self.notice_mix,
        ]
    }

    /// Moves toward the current targets.
    pub(crate) fn animate(&mut self, host: &mut dyn Host) {
        let Some(id) = self.surface else { return };
        self.now = host.now();
        self.targets();
        if self.presence.target > 0.0 && !self.visible {
            // Appears as a droplet that springs open, like the iPhone's.
            let size = self.target_size();
            self.width.snap(size.width * 0.5);
            self.height.snap(size.height * 0.72);
            self.presence.snap(0.0);
            self.shape.snap(self.shape.target);
            self.targets();
            self.visible = true;
            host.set_visible(id, true);
        }
        if self.motion == Motion::Reduced {
            for s in self.springs() {
                s.snap(s.target);
            }
        }
        self.redraw(host);
        if self.springs().iter().any(|s| !s.is_settled()) {
            host.request_frame(id);
        } else {
            self.settled(host);
        }
    }

    fn frame(&mut self, host: &mut dyn Host, time: f64) {
        let dt = self
            .last_frame
            .map_or(1.0 / 60.0, |t| (time - t) as f32)
            .clamp(0.0, 0.05);
        self.last_frame = Some(time);
        self.now = host.now();
        let motion = self.motion;
        let mut moving = false;
        for s in self.springs() {
            moving |= s.step(dt, motion);
        }
        self.redraw(host);
        match self.surface {
            Some(id) if moving => host.request_frame(id),
            _ => {
                self.last_frame = None;
                self.settled(host);
            }
        }
    }

    fn settled(&mut self, host: &mut dyn Host) {
        if self.notice_mix.value <= 0.0 {
            self.leaving = None;
        }
        if self.presence.value <= 0.0 && self.visible {
            self.visible = false;
            if let Some(id) = self.surface {
                host.set_visible(id, false);
            }
        }
        self.sync_bars(host);
    }

    /// The playback bars move only while they can be seen.
    fn bars_shown(&self) -> bool {
        self.visible
            && self.media.as_ref().is_some_and(|m| m.playing)
            && self.notice.is_none()
            && self.tuck.target < 1.0
    }

    fn sync_bars(&mut self, host: &mut dyn Host) {
        let shown = self.bars_shown();
        match (shown, self.timers.bars) {
            (true, None) => self.timers.bars = Some(host.set_timer(BARS_SECONDS)),
            (false, Some(t)) => {
                host.cancel_timer(t);
                self.timers.bars = None;
            }
            _ => {}
        }
    }

    pub(crate) fn redraw(&mut self, host: &mut dyn Host) {
        let Some(id) = self.surface else { return };
        self.now = host.now();
        let k = self.display.size.scale();
        let (w, h) = (self.width.value.max(1.0), self.height.value.max(1.0));
        let inset = self.top_inset();
        let mix = self.shape.value.clamp(0.0, 1.0);
        let floating = inset + TOP_MARGIN;
        let shown = floating + (0.0 - floating) * mix;
        let tucked = SLIVER - h;
        let y = shown + (tucked - shown) * self.tuck.value.clamp(0.0, 1.2);
        self.rect = Rect::new((STAGE.width - w) / 2.0, y, w, h);
        let size = Size::new(STAGE.width, inset + STAGE.height);
        let mut scene = std::mem::take(&mut self.scene);
        scene.clear(size, k);
        crate::draw::draw(self, &mut scene);
        self.scene = scene;
        host.present(id, &self.scene);
        // At least the sliver stays reachable while tucked.
        let top = self.rect.y().max(0.0);
        let hit = Rect::new(
            self.rect.x(),
            top,
            w,
            (self.rect.bottom() - top).max(SLIVER),
        );
        host.set_hit_region(id, &[hit]);
    }

    // ---- input ------------------------------------------------------------

    /// Island-local point → what is under it.
    pub(crate) fn hit_at(&self, p: Point) -> Option<Hit> {
        let local = Point::new(p.x - self.rect.x(), p.y - self.rect.y());
        let size = self.rect.size;
        let inside = shape::contains(size, self.shape.value, local)
            // The sliver and the top edge stay grabbable while tucked.
            || (self.tuck.value > 0.5 && p.y >= self.rect.y() && p.y <= self.rect.bottom());
        if !inside {
            return None;
        }
        if self.expanded && self.has_media() {
            for (hit, r) in crate::draw::controls(size.width) {
                if r.contains(local) {
                    return Some(hit);
                }
            }
            if crate::draw::cover().contains(local) {
                return Some(Hit::Cover);
            }
        }
        Some(Hit::Body)
    }

    fn hover(&mut self, host: &mut dyn Host, inside: bool) {
        if inside == self.hovered {
            return;
        }
        self.hovered = inside;
        if inside {
            if let Some(t) = self.timers.collapse.take() {
                host.cancel_timer(t);
            }
            if self.display.hover_expand && !self.expanded && self.has_media() && !self.suppressed {
                self.timers.hover = Some(host.set_timer(self.display.hover_delay()));
            }
        } else {
            if let Some(t) = self.timers.hover.take() {
                host.cancel_timer(t);
            }
            self.hover_hit = None;
            if self.expanded {
                let after = if self.hover_expanded {
                    COLLAPSE_AFTER_HOVER
                } else {
                    COLLAPSE_AFTER_LEAVE
                };
                self.timers.collapse = Some(host.set_timer(after));
            }
            self.activity(host, LEAVE_DELAY);
        }
        self.animate(host);
    }

    pub fn expand(&mut self, host: &mut dyn Host, on: bool) {
        // Never opens onto an empty page.
        let on = on && self.has_media();
        if on == self.expanded {
            return;
        }
        self.expanded = on;
        if !on {
            self.hover_expanded = false;
        }
        self.activity(host, IDLE_DELAY);
        self.animate(host);
    }

    fn click(&mut self, host: &mut dyn Host, hit: Hit) {
        if !self.expanded
            && let Some(notice) = self.notice.as_ref()
        {
            host.notices().open(notice.token);
            self.end_notice(host);
            return;
        }
        match hit {
            Hit::Previous => host.media().command(MediaCommand::Previous),
            Hit::Toggle => {
                host.media().command(MediaCommand::Toggle);
                // Shows the new state at once; the session confirms it.
                if let Some(m) = &mut self.media {
                    m.position = m.position_at(host.now());
                    m.read_at = host.now();
                    m.playing = !m.playing;
                }
                self.redraw(host);
                self.sync_bars(host);
            }
            Hit::Next => host.media().command(MediaCommand::Next),
            Hit::Cover => host.media().command(MediaCommand::Open),
            Hit::Body => {
                let open = !self.expanded;
                self.hover_expanded = false;
                self.expand(host, open);
            }
        }
        self.activity(host, IDLE_DELAY);
    }

    fn menu(&mut self, host: &mut dyn Host, at: Point) {
        let Some(id) = self.surface else { return };
        if let Some(t) = self.timers.collapse.take() {
            host.cancel_timer(t);
        }
        let items = vec![
            MenuItem::Submenu {
                label: "材质".into(),
                items: MATERIALS
                    .iter()
                    .enumerate()
                    .map(|(n, (m, label))| MenuItem::Action {
                        id: MENU_MATERIAL + n as u32,
                        label: (*label).into(),
                        checked: *m == self.display.material,
                    })
                    .collect(),
            },
            MenuItem::Action {
                id: MENU_SETTINGS,
                label: "灵动岛设置".into(),
                checked: false,
            },
            MenuItem::Separator,
            MenuItem::Action {
                id: MENU_CLOSE,
                label: "关闭灵动岛".into(),
                checked: false,
            },
        ];
        let menu = Menu {
            shell_item: None,
            items,
        };
        host.show_menu(id, at, &menu, MENU);
    }

    pub fn event(&mut self, host: &mut dyn Host, event: &Event) -> Option<IslandRequest> {
        let own = self.surface?;
        match event {
            Event::Frame { time } if self.last_frame.is_some() || self.moving() => {
                self.frame(host, *time);
            }
            Event::MediaChanged => self.media_changed(host),
            Event::Fullscreen { monitor, active } if *monitor == self.monitor.id => {
                let hide = *active && self.display.hide_fullscreen;
                if hide != self.suppressed {
                    self.suppressed = hide;
                    if hide {
                        self.expanded = false;
                        self.clear_notices(host);
                    }
                    self.animate(host);
                }
            }
            Event::SystemSettingsChanged => self.motion = host.motion(),
            Event::Timer(id) => return self.timer(host, *id),
            Event::Pointer {
                surface,
                position,
                event,
                ..
            } if *surface == own => self.pointer(host, *position, *event),
            Event::Menu { token, item } if *token == MENU => {
                return match *item {
                    Some(MENU_SETTINGS) => Some(IslandRequest::OpenSettings),
                    Some(MENU_CLOSE) => Some(IslandRequest::Disable),
                    Some(n) if (MENU_MATERIAL..MENU_MATERIAL + 4).contains(&n) => Some(
                        IslandRequest::SetMaterial(MATERIALS[(n - MENU_MATERIAL) as usize].0),
                    ),
                    _ => {
                        if self.expanded && !self.hovered {
                            self.timers.collapse = Some(host.set_timer(COLLAPSE_AFTER_LEAVE));
                        }
                        None
                    }
                };
            }
            _ => {}
        }
        None
    }

    fn moving(&mut self) -> bool {
        self.springs().iter().any(|s| !s.is_settled())
    }

    fn timer(&mut self, host: &mut dyn Host, id: TimerId) -> Option<IslandRequest> {
        let t = &mut self.timers;
        if t.hover == Some(id) {
            t.hover = None;
            if self.hovered {
                self.hover_expanded = true;
                self.expand(host, true);
            }
        } else if t.collapse == Some(id) {
            t.collapse = None;
            self.expand(host, false);
        } else if t.idle == Some(id) {
            t.idle = None;
            self.animate(host);
        } else if t.notice == Some(id) {
            t.notice = None;
            self.end_notice(host);
        } else if t.bars == Some(id) {
            t.bars = None;
            if self.bars_shown() {
                self.redraw(host);
            }
            self.sync_bars(host);
        }
        None
    }

    fn pointer(&mut self, host: &mut dyn Host, p: Point, event: PointerEvent) {
        match event {
            PointerEvent::Move => {
                let hit = self.hit_at(p);
                self.hover(host, hit.is_some());
                if hit != self.hover_hit {
                    self.hover_hit = hit;
                    self.redraw(host);
                }
            }
            PointerEvent::Leave | PointerEvent::Cancel => {
                self.pressed = None;
                self.hover(host, false);
            }
            PointerEvent::Down(Button::Primary) => self.pressed = self.hit_at(p),
            PointerEvent::Up(Button::Primary) => {
                let hit = self.hit_at(p);
                if let Some(hit) = self.pressed.take().filter(|h| Some(*h) == hit) {
                    self.click(host, hit);
                }
            }
            PointerEvent::Up(Button::Secondary) if self.hit_at(p).is_some() => self.menu(host, p),
            _ => {}
        }
    }
}

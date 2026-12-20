//! State, input and motion (`control_center_window.cpp:296-660`).

use lume_field::{Clipboard, Field};
use lume_geometry::{Edge, Point, Rect, Size, popup_origin, space_beside};
use lume_motion::{Animate, Motion, Spring, SpringParams};
use lume_platform::{
    Button, Event, Host, Key, Layer, Modifiers, Network, PointerEvent, SettingsPage, SurfaceId,
    SurfaceSpec, SystemChange, SystemDetail, SystemState, TimerId,
};
use lume_scene::{Material, Scene};

/// The panel, DIPs (`kWidth`, `kHeight`).
pub const SIZE: Size = Size {
    width: 372.0,
    height: 380.0,
};
/// Room around the panel for its open spring.
pub const MARGIN: f32 = 24.0;
/// Between the panel and the dock (`kGap`).
const GAP: f32 = 12.0;
/// The spring from the dock (`control-center.css`: .52 s with overshoot).
const OPEN: SpringParams = SpringParams::new(14.0, 0.72, 0.001);
/// A switch flipped here wins over reads until Windows agrees, or this long
/// (`hold`, 2.5 s; the hotspot takes longer to start).
const HOLD: f64 = 2.5;
const HOLD_HOTSPOT: f64 = 8.0;
/// A click on the dock's item this soon after focus loss closed the panel
/// is the same click: it must not open it again (#135).
const REOPEN_GUARD: f64 = 0.35;
/// The longest Wi-Fi password (WPA2/WPA3 personal).
const MAX_PASSWORD: usize = 63;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Main,
    Wifi,
    Bluetooth,
}

/// The four switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tile {
    Wifi,
    Bluetooth,
    Hotspot,
    Airplane,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Volume,
    Brightness,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerKind {
    Output,
    Display,
}

/// What a hit area does.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Action {
    Toggle(Tile),
    Open(Page),
    Settings(SettingsPage),
    Slider(Level),
    Mute,
    Picker(PickerKind),
    Choose(PickerKind, String),
    Network(Network),
    Disconnect,
    Scan,
    RescanDevices,
    PasswordConnect,
    PasswordCancel,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Hit {
    pub rect: Rect,
    pub action: Action,
    pub enabled: bool,
}

/// A value the user just set, shown until a read agrees or it times out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Held {
    Switch(Tile, bool),
    Level(Level, u8),
    Mute(bool),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Password {
    pub ssid: String,
    pub field: Field,
}

/// Where the panel opens: next to the dock item, inside the work area.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Anchor {
    pub work_area: Rect,
    pub item: Rect,
    pub edge: Edge,
}

impl Anchor {
    /// The panel's screen rect (`Place`): beside the dock, else anywhere in
    /// the work area, shrunk to fit.
    pub fn placement(&self) -> Rect {
        let area = self.work_area.inset(lume_geometry::Insets::uniform(8.0));
        let inside = space_beside(area, self.item, self.edge, GAP);
        let size = Size::new(SIZE.width.min(area.width()), SIZE.height.min(area.height()));
        let fits = inside.width() >= size.width && inside.height() >= size.height;
        let at = popup_origin(if fits { inside } else { area }, self.item, self.edge, size);
        Rect::new(at.x, at.y, size.width, size.height)
    }
}

#[derive(Debug, Clone)]
pub struct ControlCenterConfig {
    pub material: Material,
}

impl Default for ControlCenterConfig {
    fn default() -> Self {
        Self {
            material: Material::LiquidGlass,
        }
    }
}

#[derive(Debug)]
pub struct ControlCenter {
    pub(crate) config: ControlCenterConfig,
    pub(crate) surface: Option<SurfaceId>,
    pub(crate) shown: bool,
    pub(crate) edge: Edge,
    pub(crate) size: Size,
    pub(crate) open: Spring,
    last_frame: Option<f64>,
    pub(crate) page: Page,
    pub(crate) picker: Option<PickerKind>,
    pub(crate) picker_scroll: usize,
    pub(crate) scroll: usize,
    pub(crate) hits: Vec<Hit>,
    pressed: Option<usize>,
    pub(crate) focus: Option<usize>,
    dragging: Option<Level>,
    pub(crate) held: Vec<(Held, TimerId)>,
    pub(crate) password: Option<Password>,
    pub(crate) settings_failed: bool,
    pub(crate) focused: bool,
    /// Closed by focus loss a moment ago (the dock click that caused it).
    guard: Option<TimerId>,
    motion: Motion,
    scene: Scene,
}

/// The host's clipboard for the password field.
struct HostClipboard<'a>(&'a mut dyn Host);

impl Clipboard for HostClipboard<'_> {
    fn text(&self) -> Option<String> {
        self.0.clipboard_text()
    }
    fn set_text(&mut self, _text: &str) {
        // A password is never copied out.
    }
}

impl ControlCenter {
    pub fn new(config: ControlCenterConfig) -> Self {
        Self {
            config,
            surface: None,
            shown: false,
            edge: Edge::Bottom,
            size: SIZE,
            open: Spring::new(0.0, OPEN),
            last_frame: None,
            page: Page::Main,
            picker: None,
            picker_scroll: 0,
            scroll: 0,
            hits: Vec::new(),
            pressed: None,
            focus: None,
            dragging: None,
            held: Vec::new(),
            password: None,
            settings_failed: false,
            focused: false,
            guard: None,
            motion: Motion::Full,
            scene: Scene::default(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.shown
    }

    pub fn set_config(&mut self, host: &mut dyn Host, config: ControlCenterConfig) {
        self.config = config;
        self.redraw(host);
    }

    /// The dock's item was clicked: open next to it, or close (#135: the
    /// original raised an open panel again instead).
    pub fn toggle(&mut self, host: &mut dyn Host, anchor: Anchor) {
        if self.shown {
            self.close(host);
            return;
        }
        if let Some(t) = self.guard.take() {
            // This click is what took the focus away and closed it.
            host.cancel_timer(t);
            return;
        }
        self.show(host, anchor);
    }

    fn show(&mut self, host: &mut dyn Host, anchor: Anchor) {
        let bounds = anchor.placement();
        self.size = bounds.size;
        self.edge = anchor.edge;
        let outer = bounds.outset(MARGIN);
        let surface = if let Some(id) = self.surface {
            host.set_bounds(id, outer);
            id
        } else {
            {
                let spec = SurfaceSpec {
                    name: "control-center",
                    layer: Layer::Overlay,
                    bounds: outer,
                    input: true,
                    accepts_drops: false,
                    keyboard: true,
                };
                let Ok(id) = host.create_surface(spec) else {
                    return;
                };
                self.surface = Some(id);
                id
            }
        };
        self.shown = true;
        self.page = Page::Main;
        self.picker = None;
        self.scroll = 0;
        self.focus = None;
        self.pressed = None;
        self.password = None;
        self.settings_failed = false;
        self.motion = host.motion();
        self.open.snap(0.0);
        self.open.retarget(1.0);
        if self.motion == Motion::Reduced {
            self.open.snap(1.0);
        }
        self.last_frame = None;
        host.system().watch(true, SystemDetail::None);
        host.set_hit_region(
            surface,
            &[Rect::new(MARGIN, MARGIN, self.size.width, self.size.height)],
        );
        host.set_visible(surface, true);
        host.focus(surface);
        self.redraw(host);
        host.request_frame(surface);
    }

    /// Hides at once, as the original (`Close`).
    pub fn close(&mut self, host: &mut dyn Host) {
        if !self.shown {
            return;
        }
        self.shown = false;
        self.dragging = None;
        self.password = None;
        for (_, t) in self.held.drain(..) {
            host.cancel_timer(t);
        }
        host.system().watch(false, SystemDetail::None);
        if let Some(id) = self.surface {
            host.set_text_input(id, None);
            host.set_hit_region(id, &[]);
            host.set_visible(id, false);
        }
    }

    /// A switch as shown: what the user just set, else the last read.
    pub(crate) fn switch_on(&self, state: &SystemState, tile: Tile) -> bool {
        self.held
            .iter()
            .find_map(|(h, _)| match h {
                Held::Switch(t, on) if *t == tile => Some(*on),
                _ => None,
            })
            .unwrap_or(match tile {
                Tile::Wifi => state.wifi.on,
                Tile::Bluetooth => state.bluetooth.on,
                Tile::Hotspot => state.hotspot.on,
                Tile::Airplane => state.airplane.on,
            })
    }

    pub(crate) fn level(&self, state: &SystemState, level: Level) -> u8 {
        self.held
            .iter()
            .find_map(|(h, _)| match h {
                Held::Level(l, v) if *l == level => Some(*v),
                _ => None,
            })
            .unwrap_or(match level {
                Level::Volume => state.volume,
                Level::Brightness => state.level,
            })
            .min(100)
    }

    pub(crate) fn muted(&self, state: &SystemState) -> bool {
        self.held
            .iter()
            .find_map(|(h, _)| match h {
                Held::Mute(m) => Some(*m),
                _ => None,
            })
            .unwrap_or(state.muted)
    }

    fn hold(&mut self, host: &mut dyn Host, held: Held) {
        let same = |h: &Held| {
            std::mem::discriminant(h) == std::mem::discriminant(&held)
                && match (h, &held) {
                    (Held::Switch(a, _), Held::Switch(b, _)) => a == b,
                    (Held::Level(a, _), Held::Level(b, _)) => a == b,
                    _ => true,
                }
        };
        if let Some(i) = self.held.iter().position(|(h, _)| same(h)) {
            let (_, t) = self.held.remove(i);
            host.cancel_timer(t);
        }
        let seconds = match held {
            Held::Switch(Tile::Hotspot, _) => HOLD_HOTSPOT,
            _ => HOLD,
        };
        let t = host.set_timer(seconds);
        self.held.push((held, t));
    }

    /// Drops what a read now confirms.
    fn confirm(&mut self, host: &mut dyn Host) {
        let state = host.system().state().clone();
        let mut done = Vec::new();
        self.held.retain(|(h, t)| {
            let agrees = match *h {
                Held::Switch(tile, on) => {
                    on == match tile {
                        Tile::Wifi => state.wifi.on,
                        Tile::Bluetooth => state.bluetooth.on,
                        Tile::Hotspot => state.hotspot.on,
                        Tile::Airplane => state.airplane.on,
                    }
                }
                Held::Level(Level::Volume, v) => v == state.volume,
                Held::Level(Level::Brightness, v) => v == state.level,
                Held::Mute(m) => m == state.muted,
            };
            if agrees {
                done.push(*t);
            }
            !agrees
        });
        for t in done {
            host.cancel_timer(t);
        }
    }

    // ---- actions --------------------------------------------------------

    pub(crate) fn activate(&mut self, host: &mut dyn Host, action: Action) {
        match action {
            Action::Toggle(tile) => {
                let state = host.system().state().clone();
                let on = !self.switch_on(&state, tile);
                self.hold(host, Held::Switch(tile, on));
                if tile == Tile::Airplane {
                    // Airplane mode takes Wi-Fi and Bluetooth with it.
                    self.hold(host, Held::Switch(Tile::Wifi, state.wifi.on && !on));
                    self.hold(
                        host,
                        Held::Switch(Tile::Bluetooth, state.bluetooth.on && !on),
                    );
                }
                host.system().set(match tile {
                    Tile::Wifi => SystemChange::Wifi(on),
                    Tile::Bluetooth => SystemChange::Bluetooth(on),
                    Tile::Hotspot => SystemChange::Hotspot(on),
                    Tile::Airplane => SystemChange::Airplane(on),
                });
            }
            Action::Open(page) => self.go(host, page),
            Action::Settings(page) => {
                if host.system().open_settings(page) {
                    self.close(host);
                    return;
                }
                self.settings_failed = true;
            }
            Action::Slider(_) => {}
            Action::Mute => {
                let state = host.system().state().clone();
                let muted = !self.muted(&state);
                self.hold(host, Held::Mute(muted));
                host.system().set(SystemChange::Mute(muted));
            }
            Action::Picker(kind) => {
                self.picker = (self.picker != Some(kind)).then_some(kind);
                self.picker_scroll = 0;
            }
            Action::Choose(kind, id) => {
                self.picker = None;
                host.system().set(match kind {
                    PickerKind::Output => SystemChange::Output(id),
                    PickerKind::Display => SystemChange::Display(id),
                });
            }
            Action::Network(n) => {
                if n.secured && !n.known {
                    self.password = Some(Password {
                        ssid: n.ssid,
                        field: Field::default(),
                    });
                    // No IME for a password.
                    if let Some(id) = self.surface {
                        host.set_text_input(id, None);
                    }
                } else {
                    host.system().set(SystemChange::Connect {
                        ssid: n.ssid,
                        password: None,
                    });
                }
            }
            Action::Disconnect => host.system().set(SystemChange::Disconnect),
            Action::Scan => host.system().set(SystemChange::Scan),
            Action::RescanDevices => host.system().set(SystemChange::RescanDevices),
            Action::PasswordConnect => {
                if let Some(p) = self.password.take() {
                    host.system().set(SystemChange::Connect {
                        ssid: p.ssid,
                        password: Some(p.field.text().to_owned()),
                    });
                }
            }
            Action::PasswordCancel => self.password = None,
        }
        self.redraw(host);
    }

    fn go(&mut self, host: &mut dyn Host, page: Page) {
        self.page = page;
        self.picker = None;
        self.scroll = 0;
        self.focus = None;
        self.pressed = None;
        self.password = None;
        self.settings_failed = false;
        let detail = match page {
            Page::Main => SystemDetail::None,
            Page::Wifi => SystemDetail::Networks,
            Page::Bluetooth => SystemDetail::Devices,
        };
        host.system().watch(true, detail);
    }

    /// Sets a level from a pointer at `x` on its track (`SetSlider`).
    fn slide(&mut self, host: &mut dyn Host, level: Level, x: f32) {
        let v = (((x - 64.0) * 100.0 / 225.0).round()).clamp(0.0, 100.0) as u8;
        self.set_level(host, level, v);
    }

    fn set_level(&mut self, host: &mut dyn Host, level: Level, v: u8) {
        let state = host.system().state().clone();
        if self.level(&state, level) == v
            && self.held.iter().any(|(h, _)| *h == Held::Level(level, v))
        {
            return;
        }
        self.hold(host, Held::Level(level, v));
        match level {
            Level::Volume => {
                host.system().set(SystemChange::Volume(v));
                if v > 0 && self.muted(&state) {
                    // Raising the volume unmutes, as Windows does.
                    self.hold(host, Held::Mute(false));
                }
            }
            Level::Brightness => host.system().set(SystemChange::Brightness(v)),
        }
        self.redraw(host);
    }

    fn hit_at(&self, p: Point) -> Option<usize> {
        self.hits.iter().rposition(|h| h.rect.contains(p))
    }

    // ---- events ---------------------------------------------------------

    pub fn event(&mut self, host: &mut dyn Host, event: &Event) {
        let Some(own) = self.surface else { return };
        match event {
            Event::Frame { time } => self.frame(host, *time),
            Event::SystemChanged if self.shown => {
                self.confirm(host);
                self.redraw(host);
            }
            Event::Timer(id) if Some(*id) == self.guard => self.guard = None,
            Event::Timer(id) => {
                if let Some(i) = self.held.iter().position(|(_, t)| t == id) {
                    self.held.remove(i);
                    self.redraw(host);
                }
            }
            Event::Pointer {
                surface,
                position,
                event,
                modifiers,
            } if *surface == own && self.shown => {
                let p = Point::new(position.x - MARGIN, position.y - MARGIN);
                self.pointer(host, p, *event, *modifiers);
            }
            Event::Key {
                surface,
                key,
                modifiers,
            } if *surface == own && self.shown => self.key(host, *key, *modifiers),
            Event::Text { surface, text } if *surface == own && self.shown => {
                if let Some(p) = &mut self.password {
                    let room = MAX_PASSWORD.saturating_sub(p.field.text().chars().count());
                    let text: String = text.chars().take(room).collect();
                    if !text.is_empty() {
                        p.field.insert(&text);
                        self.redraw(host);
                    }
                }
            }
            Event::Focus { surface, focused } if *surface == own => {
                self.focused = *focused;
                // Another program took the focus: close, and remember it a
                // moment so the dock click that did it doesn't reopen.
                if !focused && self.shown {
                    self.close(host);
                    self.guard = Some(host.set_timer(REOPEN_GUARD));
                }
            }
            Event::SystemSettingsChanged => self.motion = host.motion(),
            _ => {}
        }
    }

    fn frame(&mut self, host: &mut dyn Host, time: f64) {
        if !self.shown || self.open.is_settled() {
            self.last_frame = None;
            return;
        }
        let dt = self
            .last_frame
            .map_or(1.0 / 60.0, |t| (time - t) as f32)
            .clamp(0.0, 0.05);
        self.last_frame = Some(time);
        let moving = self.open.step(dt, self.motion);
        self.redraw(host);
        if moving {
            if let Some(id) = self.surface {
                host.request_frame(id);
            }
        } else {
            self.last_frame = None;
        }
    }

    fn pointer(&mut self, host: &mut dyn Host, p: Point, event: PointerEvent, _m: Modifiers) {
        match event {
            PointerEvent::Down(Button::Primary) => {
                self.pressed = self.hit_at(p);
                self.focus = self.pressed;
                if let Some(i) = self.pressed {
                    let hit = self.hits[i].clone();
                    if let (Action::Slider(level), true) = (&hit.action, hit.enabled) {
                        self.dragging = Some(*level);
                        self.slide(host, *level, p.x);
                    }
                }
                self.redraw(host);
            }
            PointerEvent::Move => {
                if let Some(level) = self.dragging {
                    self.slide(host, level, p.x);
                }
            }
            PointerEvent::Up(Button::Primary) => {
                if let Some(level) = self.dragging.take() {
                    self.slide(host, level, p.x);
                    self.pressed = None;
                    return;
                }
                let at = self.hit_at(p);
                let pressed = self.pressed.take();
                if let (Some(i), true) = (at, at == pressed) {
                    let hit = self.hits[i].clone();
                    if hit.enabled {
                        self.activate(host, hit.action);
                    }
                }
            }
            PointerEvent::Down(Button::Secondary) => {
                // A tile or slider's own Windows settings page.
                let page = self.hit_at(p).and_then(|i| match self.hits[i].action {
                    Action::Toggle(Tile::Wifi | Tile::Airplane) => Some(SettingsPage::Wifi),
                    Action::Toggle(Tile::Bluetooth) => Some(SettingsPage::Bluetooth),
                    Action::Toggle(Tile::Hotspot) => Some(SettingsPage::Hotspot),
                    Action::Slider(Level::Volume) | Action::Mute => Some(SettingsPage::Sound),
                    Action::Slider(Level::Brightness) => Some(SettingsPage::Display),
                    _ => None,
                });
                if let Some(page) = page.filter(|_| self.page == Page::Main) {
                    self.activate(host, Action::Settings(page));
                }
            }
            PointerEvent::Scroll { dy, .. } => self.wheel(host, p, dy),
            PointerEvent::Cancel => {
                self.dragging = None;
                self.pressed = None;
            }
            _ => {}
        }
    }

    fn wheel(&mut self, host: &mut dyn Host, p: Point, dy: f32) {
        let up = dy > 0.0;
        if self.picker.is_some() {
            self.picker_scroll = if up {
                self.picker_scroll.saturating_sub(1)
            } else {
                self.picker_scroll + 1
            };
        } else if self.page != Page::Main {
            self.scroll = if up {
                self.scroll.saturating_sub(1)
            } else {
                self.scroll + 1
            };
            self.focus = None;
        } else if let Some(Action::Slider(level)) =
            self.hit_at(p).map(|i| self.hits[i].action.clone())
        {
            // Two percent a notch, as the page version did.
            let state = host.system().state().clone();
            let v = i32::from(self.level(&state, level)) + if up { 2 } else { -2 };
            self.set_level(host, level, v.clamp(0, 100) as u8);
            return;
        }
        self.redraw(host);
    }

    fn key(&mut self, host: &mut dyn Host, key: Key, m: Modifiers) {
        if self.password.is_some() {
            match key {
                Key::Enter => self.activate(host, Action::PasswordConnect),
                Key::Escape => self.activate(host, Action::PasswordCancel),
                _ => {
                    let mut field = self
                        .password
                        .as_ref()
                        .map(|p| p.field.clone())
                        .unwrap_or_default();
                    let outcome = field.key(key, m, &mut HostClipboard(host));
                    if let Some(p) = &mut self.password {
                        if field.text().chars().count() <= MAX_PASSWORD {
                            p.field = field;
                        }
                    }
                    if outcome.handled {
                        self.redraw(host);
                    }
                }
            }
            return;
        }
        match key {
            Key::Escape => {
                if self.picker.is_some() {
                    self.picker = None;
                } else if self.page != Page::Main {
                    self.go(host, Page::Main);
                } else {
                    self.close(host);
                    return;
                }
            }
            Key::Tab | Key::Up | Key::Down if key == Key::Tab || self.page != Page::Main => {
                let back = key == Key::Up || (key == Key::Tab && m.shift);
                let n = self.hits.len();
                if n == 0 {
                    return;
                }
                let mut f = self.focus;
                for _ in 0..n {
                    let next = match f {
                        None if back => n - 1,
                        None => 0,
                        Some(i) if back => (i + n - 1) % n,
                        Some(i) => (i + 1) % n,
                    };
                    f = Some(next);
                    if self.hits[next].enabled {
                        break;
                    }
                }
                self.focus = f;
            }
            Key::Left | Key::Right | Key::Up | Key::Down | Key::Home | Key::End => {
                let Some(Action::Slider(level)) = self
                    .focus
                    .and_then(|i| self.hits.get(i))
                    .map(|h| h.action.clone())
                else {
                    return;
                };
                let state = host.system().state().clone();
                let now = i32::from(self.level(&state, level));
                let v = match key {
                    Key::Home => 0,
                    Key::End => 100,
                    Key::Right | Key::Up => now + 1,
                    _ => now - 1,
                };
                self.set_level(host, level, v.clamp(0, 100) as u8);
                return;
            }
            Key::Enter | Key::Char(' ') => {
                if let Some(hit) = self.focus.and_then(|i| self.hits.get(i)).cloned() {
                    if hit.enabled {
                        self.activate(host, hit.action);
                    }
                }
                return;
            }
            _ => return,
        }
        self.redraw(host);
    }

    pub(crate) fn redraw(&mut self, host: &mut dyn Host) {
        let Some(id) = self.surface else { return };
        if !self.shown {
            return;
        }
        let mut scene = std::mem::take(&mut self.scene);
        self.draw(host, &mut scene);
        host.present(id, &scene);
        self.scene = scene;
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }
}

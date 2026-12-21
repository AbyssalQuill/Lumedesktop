//! One-panel widgets (the countdown, the tomato timer, …): the original's
//! `apps/shell/widget_shell.h` and `native_widget_window.cpp`. The panel
//! keeps where it is and its material in the shared widget format; the
//! widget supplies its drawing, its styles and anything it does on a click,
//! through [`Content`], and keeps its own settings beside the panel's file.
//!
//! The panel is a 400 × 190 strip or, for a square style, 190 × 190 by
//! default; it can be resized freely between 152 and 720 DIP.

use std::path::{Path, PathBuf};

use lume_geometry::{Point, Rect, Size};
use lume_platform::{
    Button, Event, Host, Layer, Menu, MenuItem, PointerEvent, SurfaceId, SurfaceSpec, TimerId,
};
use lume_scene::{Color, Op, Scene};
use serde_json::{Value, json};

use crate::frame::{self, Options, Outcome, Resize};
use crate::look::{self, WidgetMaterial};
use crate::menu::{self, Common};
use crate::{Board, Frame, Request, Widget, place};

pub const DEFAULT: Size = Size {
    width: 400.0,
    height: 190.0,
};
pub const SQUARE: f32 = 190.0;
pub const MIN: f32 = 152.0;
pub const MAX: f32 = 720.0;
const SOLID_DEFAULT: u32 = 0x002c_2c2e;
/// Menu ids of a panel's styles: this + the style's index.
const STYLE_FIRST: u32 = 1480;

/// The shared widget file (`core/widget/widget_preferences.cpp`, version 1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelPrefs {
    pub enabled: bool,
    pub locked: bool,
    pub material: WidgetMaterial,
    /// False until the panel was first shown; then `x`, `y` hold its place.
    pub placed: bool,
    /// Top-left, physical screen pixels.
    pub x: i32,
    pub y: i32,
    /// DIP.
    pub width: i32,
    pub height: i32,
    /// RGB of the 普通 panel.
    pub panel_color: u32,
}

impl Default for PanelPrefs {
    fn default() -> Self {
        Self {
            enabled: false,
            locked: false,
            material: WidgetMaterial::Liquid,
            placed: false,
            x: 0,
            y: 0,
            width: DEFAULT.width as i32,
            height: DEFAULT.height as i32,
            panel_color: SOLID_DEFAULT,
        }
    }
}

fn material_name(m: WidgetMaterial) -> &'static str {
    match m {
        WidgetMaterial::None => "none",
        WidgetMaterial::Liquid => "liquid-glass",
        WidgetMaterial::Frosted => "frosted-glass",
        WidgetMaterial::Acrylic => "acrylic",
        WidgetMaterial::Solid => "solid",
    }
}

impl PanelPrefs {
    /// The file's values; `None` when it breaks the original's rules (the
    /// widget then starts from the defaults, as the original did). `min`:
    /// the widget's smallest size (`widget::Limits`).
    pub fn read(v: &Value, min: Size) -> Option<Self> {
        // C++ original nests the panel prefs inside `"window"` for weather/spectrum.
        let o = v
            .get("window")
            .and_then(Value::as_object)
            .or_else(|| v.as_object())?;
        if o.get("version")?.as_i64()? != 1 {
            return None;
        }
        let int = |k: &str| o.get(k)?.as_i64().and_then(|n| i32::try_from(n).ok());
        let material = match o.get("material")?.as_str()? {
            // An earlier name for liquid glass.
            "liquid-glass" | "liquid-glass-studio" => WidgetMaterial::Liquid,
            "frosted-glass" => WidgetMaterial::Frosted,
            "acrylic" => WidgetMaterial::Acrylic,
            "solid" => WidgetMaterial::Solid,
            "none" => WidgetMaterial::None,
            _ => return None,
        };
        let p = Self {
            enabled: o.get("enabled")?.as_bool()?,
            locked: o.get("locked")?.as_bool()?,
            material,
            placed: o.get("placed")?.as_bool()?,
            x: int("x")?,
            y: int("y")?,
            width: int("width")?,
            height: int("height")?,
            panel_color: match o.get("panelColor") {
                Some(c) => u32::try_from(c.as_i64()?)
                    .ok()
                    .filter(|c| *c <= 0x00ff_ffff)?,
                None => SOLID_DEFAULT,
            },
        };
        let size = |v: i32, min: f32| (min as i32..=MAX as i32).contains(&v);
        let place = |v: i32| (-100_000..=100_000).contains(&v);
        (size(p.width, min.width) && size(p.height, min.height) && place(p.x) && place(p.y))
            .then_some(p)
    }

    pub fn write(&self) -> Value {
        let mut v = json!({
            "version": 1, "enabled": self.enabled, "locked": self.locked,
            "material": material_name(self.material), "placed": self.placed,
            "x": self.x, "y": self.y, "width": self.width, "height": self.height,
        });
        if self.panel_color != SOLID_DEFAULT {
            v["panelColor"] = json!(self.panel_color);
        }
        v
    }

    pub fn load(path: &Path, min: Size) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| Self::read(&v, min))
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        write_json(path, &self.write())
    }

    pub fn size(&self) -> Size {
        Size::new(self.width as f32, self.height as f32)
    }
}

/// Writes through a temporary file, so a crash leaves the old file whole.
pub fn write_json(path: &Path, value: &Value) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut pending = path.as_os_str().to_owned();
    pending.push(".tmp");
    let pending = PathBuf::from(pending);
    std::fs::write(&pending, serde_json::to_string(value).unwrap_or_default())?;
    std::fs::rename(&pending, path)
}

/// What a panel widget draws and does.
pub trait Content: std::fmt::Debug {
    /// For diagnostics (the surface's name).
    const NAME: &'static str;
    /// 新建<kind> in its menu, `None` when it cannot be added again.
    const CREATE: Option<&'static str>;
    /// Offers 普通 (the solid panel) in 材质设置.
    const SOLID: bool = false;
    /// The smallest size it can be resized to (the largest is 720 × 720).
    const MIN: Size = Size {
        width: MIN,
        height: MIN,
    };
    /// The menu's style submenu: its title and the styles' names (none: no
    /// submenu).
    fn styles(&self) -> (&'static str, &'static [&'static str]);
    /// The style in use, from 0.
    fn style(&self) -> usize;
    /// Picks a style; saves it.
    fn set_style(&mut self, style: usize);
    /// Square styles default to 190 × 190.
    fn square(&self) -> bool;
    /// Draws into a panel of `size` (the panel's material is drawn already).
    fn draw(&self, host: &dyn Host, scene: &mut Scene, size: Size);
    /// Same as [`Content::draw`], with the panel's active material so widgets
    /// can omit inner glass/card sub-boxes when `material == WidgetMaterial::None`.
    fn draw_with_material(
        &self,
        host: &dyn Host,
        scene: &mut Scene,
        size: Size,
        _material: WidgetMaterial,
    ) {
        self.draw(host, scene, size);
    }
    /// Seconds until it needs drawing again (`None`: only on changes).
    fn next_tick(&self, host: &dyn Host) -> Option<f64>;
    /// Whether a press at `at` belongs to the content (a button), not a drag.
    fn interactive_at(&self, _at: Point, _size: Size) -> bool {
        false
    }
    /// A click on the content; `true` when it needs drawing again.
    fn click(&mut self, _host: &mut dyn Host, _at: Point, _size: Size) -> bool {
        false
    }
    /// The pointer is over `at` (`None`: it left); `true` to draw again.
    fn hover(&mut self, _at: Option<Point>, _size: Size) -> bool {
        false
    }
    /// A press began at `at` on the content (`None`: it ended without a
    /// click); `true` to draw again.
    fn press(&mut self, _at: Option<Point>, _size: Size) -> bool {
        false
    }
    /// Its own items at the top of the menu, for a right-click at `at`.
    fn menu(&self, _at: Point, _size: Size) -> Vec<MenuItem> {
        Vec::new()
    }
    /// Its own items after 材质设置 (the weather's 刷新天气, 手动定位).
    fn menu_tail(&self) -> Vec<MenuItem> {
        Vec::new()
    }
    /// One of its own menu items was chosen; `true` when it was its own.
    fn chose(&mut self, _host: &mut dyn Host, _id: u32) -> bool {
        false
    }
    /// What it asks of the shell ([`Request::EditTodo`]) or the board
    /// ([`Request::DataChanged`]) since last asked.
    fn take_requests(&mut self) -> Vec<Request> {
        Vec::new()
    }
    /// Shared data may have changed: read it again if so.
    fn reread(&mut self, _host: &mut dyn Host) {}
    /// The wheel turned over `at` (lines); `true` to draw again.
    fn scroll(&mut self, _host: &dyn Host, _at: Point, _dx: f32, _dy: f32, _size: Size) -> bool {
        false
    }
    /// Its tick fired; `true` to draw again.
    fn tick(&mut self, _host: &mut dyn Host) -> bool {
        true
    }
    /// The panel came onto the desktop or left it.
    fn shown(&mut self, _host: &mut dyn Host, _on: bool) {}
    /// The panel and its content restored to defaults (the content's part).
    fn reset(&mut self) {}
    /// Optional numeric parameter shown in the settings UI (label, value, unit).
    fn extra_param(&self) -> Option<(&'static str, i32, &'static str)> {
        None
    }
    /// Adjusts the optional numeric parameter by `delta`; `true` to redraw.
    fn adjust_extra(&mut self, _delta: i32) -> bool {
        false
    }
    /// Its own settings, kept beside the panel file `panel`.
    fn open(panel: &Path) -> Self
    where
        Self: Sized;
    /// Its defaults, saved beside `panel` (a reused slot starts afresh).
    fn fresh(panel: &Path) -> Self
    where
        Self: Sized;
}

/// A panel widget on the desktop.
#[derive(Debug)]
pub struct Panel<C: Content> {
    key: u32,
    path: PathBuf,
    prefs: PanelPrefs,
    pub content: C,
    surface: Option<SurfaceId>,
    frame: Frame,
    tick: Option<TimerId>,
    pressed: bool,
    requests: Vec<Request>,
}

impl<C: Content> Panel<C> {
    pub fn new(key: u32, path: &Path, prefs: PanelPrefs, content: C) -> Self {
        Self {
            key,
            path: path.to_path_buf(),
            prefs,
            content,
            surface: None,
            frame: Frame::new(key, Rect::ZERO),
            tick: None,
            pressed: false,
            requests: Vec::new(),
        }
    }

    pub fn prefs(&self) -> &PanelPrefs {
        &self.prefs
    }

    pub fn surface(&self) -> Option<SurfaceId> {
        self.surface
    }

    pub fn bounds(&self) -> Rect {
        self.frame.bounds()
    }

    fn save(&self) {
        if let Err(e) = self.prefs.save(&self.path) {
            eprintln!("[lume] {} not saved: {e}", C::NAME);
        }
    }

    pub fn set_enabled(&mut self, host: &mut dyn Host, board: &mut Board, on: bool) {
        if self.prefs.enabled != on {
            self.prefs.enabled = on;
            self.save();
        }
        self.apply(host, board);
    }

    /// The style changed shape: the panel takes the new shape's size.
    pub fn refit(&mut self, host: &mut dyn Host, board: &mut Board) {
        if self.content.square() {
            self.prefs.width = SQUARE as i32;
            self.prefs.height = SQUARE as i32;
        } else if (self.prefs.width as f32) < DEFAULT.width {
            self.prefs.width = DEFAULT.width as i32;
            self.prefs.height = DEFAULT.height as i32;
        }
        self.save();
        self.apply(host, board);
    }

    fn home(&mut self, host: &dyn Host, board: &Board) -> Rect {
        let monitors = host.monitors();
        let size = self.prefs.size();
        if !self.prefs.placed {
            let work = monitors
                .iter()
                .find(|m| m.primary)
                .or(monitors.first())
                .map_or(Rect::new(0.0, 0.0, 1280.0, 720.0), |m| m.work_area);
            let (_, others) = board.others(self.key);
            let others: Vec<Rect> = others.into_iter().filter(|r| work.intersects(*r)).collect();
            let at = place::free_slot(work, size, &others);
            // The first placement becomes the user's own.
            let (x, y) = place::to_physical(&monitors, at.origin);
            self.prefs.x = x;
            self.prefs.y = y;
            self.prefs.placed = true;
            self.save();
            return at;
        }
        let origin = place::to_logical(
            &monitors,
            Point::new(self.prefs.x as f32, self.prefs.y as f32),
        );
        place::reachable(&monitors, Rect { origin, size })
    }

    pub fn apply(&mut self, host: &mut dyn Host, board: &mut Board) {
        if !self.prefs.enabled {
            self.frame.remove(host, board);
            if let Some(s) = self.surface.take() {
                host.destroy_surface(s);
                self.content.shown(host, false);
                self.drain(board);
            }
            if let Some(t) = self.tick.take() {
                host.cancel_timer(t);
            }
            return;
        }
        let home = self.home(host, board);
        if self.surface.is_none() {
            match host.create_surface(SurfaceSpec {
                name: C::NAME,
                layer: Layer::Desktop,
                bounds: home,
                input: true,
                accepts_drops: false,
                keyboard: false,
            }) {
                Ok(s) => {
                    host.set_visible(s, true);
                    self.surface = Some(s);
                    self.content.shown(host, true);
                    self.drain(board);
                }
                Err(e) => {
                    eprintln!("[lume] {}: {e}", C::NAME);
                    return;
                }
            }
        }
        self.frame.place(host, board, self.surface, home);
        self.draw(host, board);
        self.arm(host);
    }

    /// Draws again and re-arms the content's tick (after it changed).
    pub fn refresh(&mut self, host: &mut dyn Host, board: &Board) {
        self.draw(host, board);
        self.arm(host);
    }

    fn arm(&mut self, host: &mut dyn Host) {
        if let Some(t) = self.tick.take() {
            host.cancel_timer(t);
        }
        if self.surface.is_some() {
            if let Some(after) = self.content.next_tick(host) {
                self.tick = Some(host.set_timer(after.max(0.001)));
            }
        }
    }

    fn radius(size: Size) -> f32 {
        look::panel_radius(size)
    }

    fn draw(&mut self, host: &mut dyn Host, board: &Board) {
        let Some(surface) = self.surface else { return };
        let size = self.frame.bounds().size;
        let radius = Self::radius(size);
        let mut scene = Scene::new(size);
        let body = Rect::new(0.0, 0.0, size.width, size.height);
        match self.prefs.material {
            WidgetMaterial::Solid => scene.push(Op::RoundedRect {
                rect: body,
                radius,
                fill: Color::rgb(
                    (self.prefs.panel_color >> 16) as u8,
                    (self.prefs.panel_color >> 8) as u8,
                    self.prefs.panel_color as u8,
                ),
            }),
            m => look::backdrop(&mut scene, size, m, radius),
        }
        self.content
            .draw_with_material(host, &mut scene, size, self.prefs.material);
        frame::draw_guides(&mut scene, size, self.frame.guides(board));
        host.set_hit_region(surface, &[body]);
        host.present(surface, &scene);
    }

    fn show_menu(&self, host: &mut dyn Host, at: Point) {
        let Some(surface) = self.surface else { return };
        let mut items = self.content.menu(at, self.frame.bounds().size);
        if let Some(label) = C::CREATE {
            items.push(menu::create(label));
        }
        let (title, names) = self.content.styles();
        if !names.is_empty() {
            items.push(MenuItem::Submenu {
                label: title.into(),
                items: names
                    .iter()
                    .enumerate()
                    .map(|(n, name)| MenuItem::Action {
                        id: STYLE_FIRST + n as u32,
                        label: (*name).into(),
                        checked: n == self.content.style(),
                    })
                    .collect(),
            });
        }
        items.push(menu::materials(self.prefs.material, C::SOLID));
        items.extend(self.content.menu_tail());
        items.extend(menu::panel_tail(self.prefs.locked));
        host.show_menu(
            surface,
            at,
            &Menu {
                shell_item: None,
                items,
            },
            self.menu_token(),
        );
    }

    fn menu_token(&self) -> u32 {
        0x0D00_0000 | self.key
    }

    fn chose(&mut self, host: &mut dyn Host, board: &mut Board, id: u32) {
        if let Some(n) = id.checked_sub(STYLE_FIRST).map(|n| n as usize) {
            if n < self.content.styles().1.len() {
                if n != self.content.style() {
                    let square = self.content.square();
                    self.content.set_style(n);
                    if square == self.content.square() {
                        self.refresh(host, board);
                    } else {
                        self.refit(host, board);
                    }
                }
                return;
            }
        }
        if self.content.chose(host, id) {
            self.refresh(host, board);
            self.drain(board);
            return;
        }
        match menu::decode(id) {
            Some(Common::Create) => self.requests.push(Request::Create),
            Some(Common::Settings) => self.requests.push(Request::OpenSettings),
            Some(Common::Close) => {
                self.set_enabled(host, board, false);
                self.requests.push(Request::Closed);
            }
            Some(Common::Lock) => {
                self.prefs.locked = !self.prefs.locked;
                self.save();
            }
            Some(Common::Material(m)) => {
                self.prefs.material = m;
                self.save();
                self.draw(host, board);
            }
            None => {}
        }
    }

    /// Passes on what the content asked for.
    fn drain(&mut self, board: &mut Board) {
        for mut r in self.content.take_requests() {
            if let Request::EditTodo { near, .. } = &mut r {
                *near = self.frame.bounds();
            }
            if r == Request::DataChanged {
                board.data_changed();
            } else if let Request::Weather(w) = r {
                board.offer_weather(self.key, w);
            } else {
                self.requests.push(r);
            }
        }
    }

    fn commit_bounds(&mut self, host: &dyn Host) {
        let b = self.frame.bounds();
        let (x, y) = place::to_physical(&host.monitors(), b.origin);
        self.prefs.x = x;
        self.prefs.y = y;
        self.prefs.width = b.width().round() as i32;
        self.prefs.height = b.height().round() as i32;
        self.save();
    }
}

impl<C: Content> Widget for Panel<C> {
    fn key(&self) -> u32 {
        self.key
    }

    fn event(&mut self, host: &mut dyn Host, board: &mut Board, event: &Event) {
        match event {
            Event::Pointer {
                surface,
                position,
                event,
                ..
            } if Some(*surface) == self.surface => {
                let size = self.frame.bounds().size;
                // Buttons in the content take the press instead of a drag.
                match event {
                    PointerEvent::Down(Button::Primary)
                        if !self.frame.busy() && self.content.interactive_at(*position, size) =>
                    {
                        self.pressed = true;
                        if self.content.press(Some(*position), size) {
                            self.draw(host, board);
                        }
                        return;
                    }
                    PointerEvent::Up(Button::Primary) if self.pressed => {
                        self.pressed = false;
                        let clicked = self.content.click(host, *position, size);
                        let released = self.content.press(None, size);
                        if clicked {
                            self.refresh(host, board);
                        } else if released {
                            self.draw(host, board);
                        }
                        self.drain(board);
                        return;
                    }
                    PointerEvent::Cancel if self.pressed => {
                        self.pressed = false;
                        if self.content.press(None, size) {
                            self.draw(host, board);
                        }
                        return;
                    }
                    PointerEvent::Move
                        if !self.frame.busy() && self.content.hover(Some(*position), size) =>
                    {
                        self.draw(host, board);
                    }
                    PointerEvent::Leave if self.content.hover(None, size) => self.draw(host, board),
                    PointerEvent::Scroll { dx, dy } => {
                        if !self.frame.busy()
                            && self.content.scroll(host, *position, *dx, *dy, size)
                        {
                            self.draw(host, board);
                        }
                        return;
                    }
                    _ => {}
                }
                if self.pressed {
                    return;
                }
                let options = Options {
                    locked: self.prefs.locked,
                    resize: Resize::Free,
                    radius: Self::radius(size),
                };
                match self
                    .frame
                    .pointer(host, board, *surface, *event, *position, options)
                {
                    Outcome::Moved | Outcome::Cancelled => self.draw(host, board),
                    Outcome::Resizing { size: wanted, .. } => {
                        let next = Size::new(
                            wanted.width.round().clamp(C::MIN.width, MAX),
                            wanted.height.round().clamp(C::MIN.height, MAX),
                        );
                        if next != self.frame.bounds().size {
                            self.frame.resize_to(host, board, *surface, next);
                            self.draw(host, board);
                        }
                    }
                    Outcome::Dropped | Outcome::Resized => {
                        self.commit_bounds(host);
                        self.draw(host, board);
                    }
                    Outcome::Menu(at) => self.show_menu(host, at),
                    Outcome::Nothing | Outcome::Pressed | Outcome::Clicked(_) => {}
                }
            }
            Event::Menu {
                token,
                item: Some(id),
            } if *token == self.menu_token() => self.chose(host, board, *id),
            Event::Timer(id) if Some(*id) == self.tick => {
                self.tick = None;
                if self.content.tick(host) {
                    self.draw(host, board);
                }
                self.drain(board);
                self.arm(host);
            }
            Event::Timer(id) => {
                if self.frame.timer(host, board, *id) {
                    self.draw(host, board);
                }
            }
            Event::TimeChanged => self.refresh(host, board),
            Event::MonitorsChanged if self.surface.is_some() && !self.frame.busy() => {
                let home = self.home(host, board);
                self.frame.place(host, board, self.surface, home);
                self.draw(host, board);
            }
            _ => {}
        }
    }

    fn redraw(&mut self, host: &mut dyn Host, board: &Board) {
        self.content.reread(host);
        self.draw(host, board);
    }

    fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }
}

impl<C: Content> crate::Instance for Panel<C> {
    fn open(key: u32, path: &Path) -> Self {
        Panel::new(key, path, PanelPrefs::load(path, C::MIN), C::open(path))
    }

    fn fresh(key: u32, path: &Path) -> Self {
        let prefs = PanelPrefs {
            enabled: true,
            ..PanelPrefs::default()
        };
        if let Err(e) = prefs.save(path) {
            eprintln!("[lume] {} not saved: {e}", C::NAME);
        }
        Panel::new(key, path, prefs, C::fresh(path))
    }

    fn is_on(&self) -> bool {
        self.prefs.enabled
    }

    fn switch(&mut self, host: &mut dyn Host, board: &mut Board, on: bool) {
        self.set_enabled(host, board, on);
    }

    fn start(&mut self, host: &mut dyn Host, board: &mut Board) {
        self.apply(host, board);
    }

    fn info(&self) -> crate::WidgetInfo {
        let (_, styles) = self.content.styles();
        let extra = self.content.extra_param();
        crate::WidgetInfo {
            material: self.prefs.material,
            locked: self.prefs.locked,
            styles,
            style_index: self.content.style(),
            can_create: C::CREATE.is_some(),
            extra_label: extra.map(|(l, _, _)| l),
            extra_value: extra.map(|(_, v, _)| v),
            extra_unit: extra.map_or("", |(_, _, u)| u),
        }
    }

    fn set_material(&mut self, host: &mut dyn Host, board: &mut Board, material: WidgetMaterial) {
        if !C::SOLID && material == WidgetMaterial::Solid {
            return;
        }
        self.prefs.material = material;
        self.save();
        self.draw(host, board);
    }

    fn set_locked(&mut self, locked: bool) {
        self.prefs.locked = locked;
        self.save();
    }

    fn set_style_index(&mut self, host: &mut dyn Host, board: &mut Board, index: usize) {
        let (_, styles) = self.content.styles();
        if index < styles.len() && index != self.content.style() {
            self.content.set_style(index);
            self.refit(host, board);
        }
    }

    fn adjust_extra(&mut self, host: &mut dyn Host, board: &mut Board, delta: i32) {
        if self.content.adjust_extra(delta) {
            self.refresh(host, board);
        }
    }
}

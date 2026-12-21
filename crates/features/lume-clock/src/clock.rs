//! One time widget on the desktop (`native_clock_window.cpp`,
//! `apps/shell/clock_session.h`).

use std::path::{Path, PathBuf};

use lume_geometry::{Point, Rect, Size};
use lume_platform::{Event, Host, Layer, Menu, MenuItem, SurfaceId, SurfaceSpec, TimerId};
use lume_widget::frame::{self, Options, Outcome, Resize};
use lume_widget::menu::{self, Common};
use lume_widget::{Board, Frame, Request, Widget, place};

use crate::draw;
use crate::prefs::{Appearance, CARD_MAX, CARD_MIN, ClockPrefs, MAX_SCALE, MIN_SCALE};
use crate::style::Style;

/// Menu ids of the faces: 15 + the face's index, as in the original.
const STYLE_FIRST: u32 = 15;

#[derive(Debug)]
pub struct Clock {
    key: u32,
    path: PathBuf,
    prefs: ClockPrefs,
    surface: Option<SurfaceId>,
    frame: Frame,
    tick: Option<TimerId>,
    city: String,
    /// The look a resize is showing before it is saved.
    preview: Option<Appearance>,
    requests: Vec<Request>,
}

impl Clock {
    /// The widget saved at `path` (its file is read now).
    pub fn new(key: u32, path: &Path) -> Self {
        let prefs = lume_config::load::<ClockPrefs>(path).value();
        Self::with(key, path, prefs)
    }

    /// A widget with these settings, saved at `path` from now on.
    pub fn with(key: u32, path: &Path, prefs: ClockPrefs) -> Self {
        Self {
            key,
            path: path.to_path_buf(),
            prefs,
            surface: None,
            frame: Frame::new(key, Rect::ZERO),
            tick: None,
            city: String::new(),
            preview: None,
            requests: Vec::new(),
        }
    }

    pub fn prefs(&self) -> &ClockPrefs {
        &self.prefs
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn enabled(&self) -> bool {
        self.prefs.enabled
    }

    pub fn surface(&self) -> Option<SurfaceId> {
        self.surface
    }

    /// Shows or hides the widget, and saves that.
    pub fn set_enabled(&mut self, host: &mut dyn Host, board: &mut Board, on: bool) {
        if self.prefs.enabled != on {
            self.prefs.enabled = on;
            self.save();
        }
        self.apply(host, board);
    }

    /// Shows the widget if it is on. Call once.
    pub fn start(&mut self, host: &mut dyn Host, board: &mut Board) {
        self.city = host.zone_city().unwrap_or_default();
        self.apply(host, board);
    }

    fn save(&self) {
        if let Err(e) = lume_config::save(&self.path, &self.prefs) {
            eprintln!("[lume] time widget not saved: {e}");
        }
    }

    fn look(&self) -> Appearance {
        self.preview.unwrap_or(*self.prefs.active())
    }

    /// Where the active face's profile puts it, kept on a screen.
    fn home(&self, host: &dyn Host) -> Rect {
        let look = self.prefs.active();
        let monitors = host.monitors();
        let origin = place::to_logical(&monitors, Point::new(look.x as f32, look.y as f32));
        let size = draw::size(self.prefs.style.shown(), look);
        place::reachable(&monitors, Rect { origin, size })
    }

    fn apply(&mut self, host: &mut dyn Host, board: &mut Board) {
        if !self.prefs.enabled {
            self.frame.remove(host, board);
            if let Some(s) = self.surface.take() {
                host.destroy_surface(s);
            }
            if let Some(t) = self.tick.take() {
                host.cancel_timer(t);
            }
            return;
        }
        let home = self.home(host);
        if self.surface.is_none() {
            match host.create_surface(SurfaceSpec {
                name: "clock",
                layer: Layer::Desktop,
                bounds: home,
                input: true,
                accepts_drops: false,
                keyboard: false,
            }) {
                Ok(s) => {
                    host.set_visible(s, true);
                    self.surface = Some(s);
                }
                Err(e) => {
                    eprintln!("[lume] time widget: {e}");
                    return;
                }
            }
        }
        self.frame.place(host, board, self.surface, home);
        self.draw(host, board);
        self.arm(host);
    }

    fn arm(&mut self, host: &mut dyn Host) {
        if let Some(t) = self.tick.take() {
            host.cancel_timer(t);
        }
        if self.surface.is_some() {
            let minute = !self.prefs.style.shown().shows_seconds();
            self.tick = Some(host.set_timer(host.local_time().until_next(minute).max(0.001)));
        }
    }

    fn draw(&mut self, host: &mut dyn Host, board: &Board) {
        let Some(surface) = self.surface else { return };
        let look = self.look();
        let pixel = host
            .monitors()
            .iter()
            .find(|m| m.bounds.contains(self.frame.bounds().center()))
            .map_or(1.0, |m| m.scale.0);
        let mut drawn = draw::draw(
            host,
            self.prefs.style,
            &look,
            &host.local_time(),
            &self.city,
            pixel,
        );
        frame::draw_guides(&mut drawn.scene, drawn.size, self.frame.guides(board));
        let body = Rect::new(0.0, 0.0, drawn.size.width, drawn.size.height);
        let region = if drawn.solid { vec![body] } else { Vec::new() };
        host.set_hit_region(surface, &region);
        host.present(surface, &drawn.scene);
    }

    fn options(&self) -> Options {
        let look = self.look();
        let style = self.prefs.style.shown();
        let size = draw::size(style, &look);
        Options {
            locked: look.locked,
            resize: if style.is_card() {
                Resize::Free
            } else {
                Resize::Scale
            },
            radius: if style.is_card() {
                lume_widget::look::panel_radius(size)
            } else {
                lume_widget::look::scaled_radius(look.scale as f32 / 100.0, size)
            },
        }
    }

    /// A resize asks for `factor` of the start or a free `size`: the face's
    /// own steps (10 % for a strip; 76–720 DIP for a card).
    fn resizing(&mut self, host: &mut dyn Host, board: &mut Board, factor: f32, wanted: Size) {
        let Some(surface) = self.surface else { return };
        let active = *self.prefs.active();
        let style = self.prefs.style.shown();
        let mut next = active;
        if style.is_card() {
            let clamp = |v: f32| (v.round() as i64).clamp(CARD_MIN, CARD_MAX);
            next.width = clamp(wanted.width);
            next.height = clamp(wanted.height);
        } else {
            let min = if active.legacy_size { 50 } else { MIN_SCALE };
            let steps = (active.scale as f32 * factor / 10.0).round() as i64;
            next.scale = (steps * 10).clamp(min, MAX_SCALE);
        }
        if Some(next) == self.preview || (self.preview.is_none() && next == active) {
            return;
        }
        self.preview = Some(next);
        self.frame
            .resize_to(host, board, surface, draw::size(style, &next));
        self.draw(host, board);
    }

    fn commit_place(&mut self, host: &dyn Host) {
        let (x, y) = place::to_physical(&host.monitors(), self.frame.bounds().origin);
        let active = self.prefs.active_mut();
        active.x = x;
        active.y = y;
    }

    fn show_menu(&self, host: &mut dyn Host, at: Point) {
        let Some(surface) = self.surface else { return };
        let look = self.prefs.active();
        let shown = self.prefs.style.shown();
        let faces = Style::menu()
            .into_iter()
            .map(|(style, label)| MenuItem::Action {
                id: STYLE_FIRST + style.index() as u32,
                label: label.into(),
                checked: style == shown,
            })
            .collect();
        let mut items = vec![
            menu::create("新建时间"),
            MenuItem::Submenu {
                label: "时间样式".into(),
                items: faces,
            },
            menu::clock_materials(look.material),
        ];
        items.extend(menu::tail(look.locked));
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
        0x0C00_0000 | self.key
    }

    fn chose(&mut self, host: &mut dyn Host, board: &mut Board, id: u32) {
        if let Some(index) = id.checked_sub(STYLE_FIRST) {
            if let Some(style) = Style::ALL.get(index as usize) {
                if *style != self.prefs.style {
                    self.prefs.style = *style;
                    self.save();
                    self.apply(host, board);
                }
                return;
            }
        }
        match menu::decode(id) {
            Some(Common::Create) => self.requests.push(Request::Create),
            Some(Common::Settings) => self.requests.push(Request::OpenSettings),
            Some(Common::Close) => {
                self.set_enabled(host, board, false);
                self.requests.push(Request::Closed);
            }
            Some(Common::Lock) => {
                let active = self.prefs.active_mut();
                active.locked = !active.locked;
                self.save();
            }
            Some(Common::Material(m)) => {
                self.prefs.active_mut().material = m;
                self.save();
                self.draw(host, board);
            }
            None => {}
        }
    }
}

impl Widget for Clock {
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
                let options = self.options();
                match self
                    .frame
                    .pointer(host, board, *surface, *event, *position, options)
                {
                    Outcome::Moved => self.draw(host, board),
                    Outcome::Dropped => {
                        self.commit_place(host);
                        self.save();
                        self.draw(host, board);
                    }
                    Outcome::Resizing { factor, size } => self.resizing(host, board, factor, size),
                    Outcome::Resized => {
                        if let Some(next) = self.preview.take() {
                            *self.prefs.active_mut() = next;
                        }
                        self.commit_place(host);
                        self.save();
                        self.draw(host, board);
                    }
                    Outcome::Cancelled => {
                        self.preview = None;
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
                self.draw(host, board);
                self.arm(host);
            }
            Event::Timer(id) => {
                if self.frame.timer(host, board, *id) {
                    self.draw(host, board);
                }
            }
            Event::TimeChanged => {
                self.city = host.zone_city().unwrap_or_default();
                self.draw(host, board);
                self.arm(host);
            }
            Event::MonitorsChanged if self.surface.is_some() && !self.frame.busy() => {
                let home = self.home(host);
                self.frame.place(host, board, self.surface, home);
                self.draw(host, board);
            }
            _ => {}
        }
    }

    fn redraw(&mut self, host: &mut dyn Host, board: &Board) {
        self.draw(host, board);
    }

    fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }
}

impl lume_widget::Instance for Clock {
    fn open(key: u32, path: &Path) -> Self {
        Self::new(key, path)
    }

    fn fresh(key: u32, path: &Path) -> Self {
        let clock = Self::with(
            key,
            path,
            ClockPrefs {
                enabled: true,
                ..ClockPrefs::default()
            },
        );
        clock.save();
        clock
    }

    fn is_on(&self) -> bool {
        self.prefs.enabled
    }

    fn switch(&mut self, host: &mut dyn Host, board: &mut Board, on: bool) {
        self.set_enabled(host, board, on);
    }

    fn start(&mut self, host: &mut dyn Host, board: &mut Board) {
        Clock::start(self, host, board);
    }

    fn info(&self) -> lume_widget::WidgetInfo {
        const FACES: [&str; 10] = [
            "Welfare",
            "Mond",
            "Inside Dream",
            "极简条形",
            "大字日期",
            "经典表盘",
            "数字卡片",
            "极简表盘",
            "方形表盘",
            "城市卡片",
        ];
        let menu = Style::menu();
        let shown = self.prefs.style.shown();
        let idx = menu.iter().position(|(s, _)| *s == shown).unwrap_or(0);
        let look = self.prefs.active();
        lume_widget::WidgetInfo {
            material: look.material,
            locked: look.locked,
            styles: &FACES,
            style_index: idx,
            can_create: true,
            extra_label: Some("缩放"),
            extra_value: Some(look.scale as i32),
            extra_unit: "%",
        }
    }

    fn set_material(
        &mut self,
        host: &mut dyn Host,
        board: &mut Board,
        material: lume_widget::WidgetMaterial,
    ) {
        if material == lume_widget::WidgetMaterial::Solid {
            return;
        }
        self.prefs.active_mut().material = material;
        self.save();
        self.draw(host, board);
    }

    fn set_locked(&mut self, locked: bool) {
        self.prefs.active_mut().locked = locked;
        self.save();
    }

    fn set_style_index(&mut self, host: &mut dyn Host, board: &mut Board, index: usize) {
        let menu = Style::menu();
        if let Some((style, _)) = menu.get(index)
            && *style != self.prefs.style
        {
            self.prefs.style = *style;
            self.save();
            self.apply(host, board);
        }
    }

    fn adjust_extra(&mut self, host: &mut dyn Host, board: &mut Board, delta: i32) {
        let active = self.prefs.active_mut();
        let next = (active.scale + i64::from(delta) * 10).clamp(MIN_SCALE, MAX_SCALE);
        if next != active.scale {
            active.scale = next;
            self.save();
            self.apply(host, board);
        }
    }
}

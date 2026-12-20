//! One calendar on the desktop (`native_calendar_window.cpp`,
//! `calendar_controller.cpp`): browsing months, choosing days, the month
//! picker, the day tooltip, the menu, dragging and resizing.

use std::path::{Path, PathBuf};

use lume_calendar::Date;
use lume_geometry::{Point, Rect, Size, Vector};
use lume_platform::{
    Button, Event, Host, Layer, LocalTime, Menu, MenuItem, PointerEvent, SurfaceId, SurfaceSpec,
    TimerId,
};
use lume_scene::{Align, Color, Op, Scene, TextStyle};
use lume_widget::frame::{self, Options, Outcome, Resize};
use lume_widget::menu::{self, Common};
use lume_widget::{Board, Frame, Request, Widget, place};

use crate::draw::{self, View};
use crate::layout::{Hit, Layout};
use crate::model::Model;
use crate::picker::{self, Picker};
use crate::prefs::Prefs;
use crate::theme::{MAX_HEIGHT, MAX_WIDTH, Theme};

/// 样式一–四 are 13–16 and 样式五–八 1470–1473, as in the original.
fn theme_id(theme: Theme) -> u32 {
    match theme.index() {
        i @ 0..=3 => 13 + i as u32,
        i => 1470 + i as u32 - 4,
    }
}

const STYLE_NAMES: [&str; 8] = [
    "样式一",
    "样式二",
    "样式三",
    "样式四",
    "样式五",
    "样式六",
    "样式七",
    "样式八",
];
/// How long the pointer rests on a day before its tooltip shows.
const TOOLTIP_DELAY: f64 = 0.5;

fn today(time: &LocalTime) -> Date {
    Date::new(
        i32::from(time.year),
        i32::from(time.month),
        i32::from(time.day),
    )
}

#[derive(Debug)]
struct Popup {
    picker: Picker,
    surface: SurfaceId,
    opaque: bool,
}

#[derive(Debug)]
struct Tooltip {
    cell: usize,
    at: Point,
    timer: Option<TimerId>,
    surface: Option<SurfaceId>,
}

#[derive(Debug)]
pub struct Calendar {
    key: u32,
    path: PathBuf,
    prefs: Prefs,
    model: Model,
    surface: Option<SurfaceId>,
    frame: Frame,
    layout: Layout,
    view: View,
    popup: Option<Popup>,
    tooltip: Option<Tooltip>,
    tick: Option<TimerId>,
    /// Wheel lines not yet a whole month (the island browses by wheel).
    wheel: f32,
    /// A press on a part of the calendar, not a drag.
    pressed: bool,
    requests: Vec<Request>,
}

impl Calendar {
    pub fn with(key: u32, path: &Path, prefs: Prefs) -> Self {
        let model = Model::new(Date::new(1970, 1, 1), prefs.theme.drawn());
        Self {
            key,
            path: path.to_path_buf(),
            prefs,
            model,
            surface: None,
            frame: Frame::new(key, Rect::ZERO),
            layout: Layout::default(),
            view: View::default(),
            popup: None,
            tooltip: None,
            tick: None,
            wheel: 0.0,
            pressed: false,
            requests: Vec::new(),
        }
    }

    pub fn prefs(&self) -> &Prefs {
        &self.prefs
    }

    pub fn model(&self) -> &Model {
        &self.model
    }

    pub fn surface(&self) -> Option<SurfaceId> {
        self.surface
    }

    pub fn picker_surface(&self) -> Option<SurfaceId> {
        self.popup.as_ref().map(|p| p.surface)
    }

    pub fn tooltip_surface(&self) -> Option<SurfaceId> {
        self.tooltip.as_ref().and_then(|t| t.surface)
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    fn save(&self) {
        if let Err(e) = self.prefs.save(&self.path) {
            eprintln!("[lume] calendar not saved: {e}");
        }
    }

    pub fn set_enabled(&mut self, host: &mut dyn Host, board: &mut Board, on: bool) {
        if self.prefs.enabled != on {
            self.prefs.enabled = on;
            self.save();
        }
        self.apply(host, board);
    }

    /// The active theme's size, within its limits.
    fn size(&self) -> Size {
        let theme = self.prefs.theme;
        let p = self.prefs.profile();
        Size::new(
            (p.width as f32).clamp(theme.min_width(), MAX_WIDTH),
            (p.height as f32).clamp(theme.min_height(), MAX_HEIGHT),
        )
    }

    fn home(&mut self, host: &dyn Host, board: &Board) -> Rect {
        let monitors = host.monitors();
        let size = self.size();
        if !self.prefs.profile().placed {
            // First placement: beside the widgets already there.
            let work = monitors
                .iter()
                .find(|m| m.primary)
                .or(monitors.first())
                .map_or(Rect::new(0.0, 0.0, 1280.0, 720.0), |m| m.work_area);
            let size = Size::new(size.width.min(work.width()), size.height.min(work.height()));
            let (_, others) = board.others(self.key);
            let others: Vec<Rect> = others.into_iter().filter(|r| work.intersects(*r)).collect();
            let at = place::free_slot(work, size, &others);
            let (x, y) = place::to_physical(&monitors, at.origin);
            let profile = self.prefs.profile_mut();
            (profile.x, profile.y, profile.placed) = (x, y, true);
            self.save();
            return at;
        }
        let p = self.prefs.profile();
        let origin = place::to_logical(&monitors, Point::new(p.x as f32, p.y as f32));
        place::reachable(&monitors, Rect { origin, size })
    }

    fn apply(&mut self, host: &mut dyn Host, board: &mut Board) {
        self.close_popups(host);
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
        self.model.set_today(today(&host.local_time()));
        let home = self.home(host, board);
        if self.surface.is_none() {
            match host.create_surface(SurfaceSpec {
                name: "calendar",
                layer: Layer::Desktop,
                bounds: home,
                input: true,
                accepts_drops: false,
                keyboard: false,
            }) {
                Ok(s) => self.surface = Some(s),
                Err(e) => {
                    eprintln!("[lume] calendar: {e}");
                    return;
                }
            }
        }
        self.frame.place(host, board, self.surface, home);
        self.draw(host, board);
        self.arm(host);
    }

    /// Wakes at midnight, or every minute for 今日剩余.
    fn arm(&mut self, host: &mut dyn Host) {
        if let Some(t) = self.tick.take() {
            host.cancel_timer(t);
        }
        if self.surface.is_none() {
            return;
        }
        let now = host.local_time();
        let after = if self.prefs.theme == Theme::Remaining {
            now.until_next(true)
        } else {
            let seconds = f64::from(now.hour) * 3600.0
                + f64::from(now.minute) * 60.0
                + f64::from(now.second)
                + f64::from(now.millis) / 1000.0;
            86_400.0 - seconds
        };
        self.tick = Some(host.set_timer(after.max(0.001)));
    }

    fn draw(&mut self, host: &mut dyn Host, board: &Board) {
        let Some(surface) = self.surface else { return };
        let size = self.frame.bounds().size;
        let mut scene = Scene::new(size);
        self.view.picker = self.popup.as_ref().map(|_| self.layout.picker);
        self.layout = draw::draw(
            host,
            &mut scene,
            &self.prefs,
            &self.model,
            size,
            &self.view,
            &host.local_time(),
        );
        frame::draw_guides(&mut scene, size, self.frame.guides(board));
        host.set_hit_region(surface, &[Rect::new(0.0, 0.0, size.width, size.height)]);
        host.present(surface, &scene);
    }

    fn options(&self) -> Options {
        Options {
            locked: self.prefs.locked,
            resize: Resize::Free,
            radius: self.layout.corner_radius,
        }
    }

    /// What a press at `at` lands on, if it is not a drag.
    fn hit(&self, at: Point) -> Option<Hit> {
        let hit = self.layout.hit(at)?;
        if let Hit::Day(i) = hit {
            let cell = self.model.grid()[i];
            let shown = match self.prefs.theme.drawn() {
                Theme::Spacious => cell.selectable,
                Theme::Island | Theme::Split => cell.current_month,
                _ => false,
            };
            let covered = self.popup.is_some() && self.layout.picker.contains(at);
            return (shown && !covered).then_some(hit);
        }
        Some(hit)
    }

    fn activate(&mut self, host: &mut dyn Host, hit: Hit) {
        if hit != Hit::Title {
            self.close_picker(host);
        }
        match hit {
            Hit::Title => self.toggle_picker(host),
            Hit::Today => {
                self.model.return_to_today();
                self.model.select(self.model.today());
            }
            Hit::Previous => {
                self.model.step_month(-1);
            }
            Hit::Next => {
                self.model.step_month(1);
            }
            Hit::Day(i) => {
                let date = self.model.grid()[i].date;
                self.model.select(date);
            }
        }
    }

    fn toggle_picker(&mut self, host: &mut dyn Host) {
        if self.popup.is_some() {
            self.close_picker(host);
            return;
        }
        let bounds = self.frame.bounds();
        let r = self.layout.picker;
        if r.width() <= 0.0 || r.height() <= 0.0 {
            return;
        }
        let at = r.translate(Vector::new(bounds.x(), bounds.y()));
        let Ok(surface) = host.create_surface(SurfaceSpec {
            name: "calendar-picker",
            layer: Layer::Overlay,
            bounds: at,
            input: true,
            accepts_drops: false,
            keyboard: true,
        }) else {
            return;
        };
        host.focus(surface);
        host.watch_outside_clicks(true);
        self.popup = Some(Popup {
            picker: Picker::new(self.model.anchor(), self.model.today(), r.size),
            surface,
            opaque: r.bottom() > bounds.height(),
        });
        self.present_picker(host);
    }

    fn present_picker(&self, host: &mut dyn Host) {
        let Some(popup) = &self.popup else { return };
        let mut scene = Scene::new(popup.picker.size);
        popup
            .picker
            .draw(host, &mut scene, self.prefs.look(), popup.opaque);
        let size = popup.picker.size;
        host.set_hit_region(
            popup.surface,
            &[Rect::new(0.0, 0.0, size.width, size.height)],
        );
        host.present(popup.surface, &scene);
    }

    fn close_picker(&mut self, host: &mut dyn Host) -> bool {
        let Some(popup) = self.popup.take() else {
            return false;
        };
        host.destroy_surface(popup.surface);
        host.watch_outside_clicks(false);
        true
    }

    fn hide_tooltip(&mut self, host: &mut dyn Host) {
        if let Some(t) = self.tooltip.take() {
            if let Some(timer) = t.timer {
                host.cancel_timer(timer);
            }
            if let Some(s) = t.surface {
                host.destroy_surface(s);
            }
        }
    }

    fn close_popups(&mut self, host: &mut dyn Host) {
        self.close_picker(host);
        self.hide_tooltip(host);
    }

    /// The pointer rests at `at`: a day's tooltip waits, then shows.
    fn track_tooltip(&mut self, host: &mut dyn Host, at: Point) {
        let cell = match self.hit(at) {
            Some(Hit::Day(i))
                if self.popup.is_none() && draw::tooltip_cell(self.prefs.theme, &self.model, i) =>
            {
                Some(i)
            }
            _ => None,
        };
        if self.tooltip.as_ref().map(|t| t.cell) == cell {
            return;
        }
        self.hide_tooltip(host);
        if let Some(cell) = cell {
            self.tooltip = Some(Tooltip {
                cell,
                at,
                timer: Some(host.set_timer(TOOLTIP_DELAY)),
                surface: None,
            });
        }
    }

    fn show_tooltip(&mut self, host: &mut dyn Host) {
        let bounds = self.frame.bounds();
        let Some(t) = &mut self.tooltip else { return };
        t.timer = None;
        let text = draw::describe(self.model.grid()[t.cell].date);
        let style = TextStyle {
            size: 12.0,
            color: Color::WHITE,
            align: Align::Start,
            ..TextStyle::default()
        };
        let width = (host.text_ink(&text, &style).width + 18.0).min(480.0);
        let size = Size::new(width, 26.0);
        let origin = Point::new(bounds.x() + t.at.x, bounds.y() + t.at.y + 20.0);
        let Ok(surface) = host.create_surface(SurfaceSpec {
            name: "calendar-tooltip",
            layer: Layer::Overlay,
            bounds: Rect { origin, size },
            input: false,
            accepts_drops: false,
            keyboard: false,
        }) else {
            return;
        };
        let mut scene = Scene::new(size);
        let body = Rect::new(0.0, 0.0, size.width, size.height);
        scene.push(Op::RoundedRect {
            rect: body,
            radius: 6.0,
            fill: Color::rgba(32, 32, 34, 240),
        });
        scene.push(Op::Stroke {
            rect: Rect::new(0.5, 0.5, size.width - 1.0, size.height - 1.0),
            radius: 5.5,
            width: 1.0,
            color: Color::WHITE.with_alpha(0.12),
            dashed: false,
        });
        scene.push(Op::Text {
            rect: Rect::new(9.0, 0.0, size.width - 18.0, size.height),
            text,
            style,
        });
        host.present(surface, &scene);
        t.surface = Some(surface);
    }

    fn picker_outcome(&mut self, host: &mut dyn Host, board: &Board, outcome: picker::Outcome) {
        match outcome {
            picker::Outcome::Nothing => {}
            picker::Outcome::Redraw => self.present_picker(host),
            picker::Outcome::Chosen { year, month } => {
                self.close_picker(host);
                self.model.set_month(year, month);
                self.draw(host, board);
            }
            picker::Outcome::Closed => {
                self.close_picker(host);
                self.draw(host, board);
            }
        }
    }

    fn show_menu(&mut self, host: &mut dyn Host, at: Point) {
        self.close_popups(host);
        let Some(surface) = self.surface else { return };
        let themes = Theme::ALL
            .iter()
            .zip(STYLE_NAMES)
            .map(|(t, label)| MenuItem::Action {
                id: theme_id(*t),
                label: label.into(),
                checked: *t == self.prefs.theme,
            })
            .collect();
        let mut items = vec![
            menu::create("新建日历"),
            MenuItem::Submenu {
                label: "日历样式".into(),
                items: themes,
            },
            menu::materials(self.prefs.look().material, true),
        ];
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
        0x0E00_0000 | self.key
    }

    /// The theme changes in place: the new theme takes the current
    /// position, at its own size.
    pub fn set_theme(&mut self, host: &mut dyn Host, board: &mut Board, theme: Theme) {
        if theme == self.prefs.theme {
            return;
        }
        let current = *self.prefs.profile();
        self.prefs.theme = theme;
        if self.surface.is_some() && current.placed {
            let target = self.prefs.profile_mut();
            (target.x, target.y, target.placed) = (current.x, current.y, true);
        }
        self.model.set_theme(theme.drawn());
        self.wheel = 0.0;
        self.view = View::default();
        self.save();
        self.apply(host, board);
    }

    fn chose(&mut self, host: &mut dyn Host, board: &mut Board, id: u32) {
        if let Some(theme) = Theme::ALL.into_iter().find(|t| theme_id(*t) == id) {
            self.set_theme(host, board, theme);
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
                self.prefs.look_mut().material = m;
                self.save();
                self.draw(host, board);
            }
            None => {}
        }
    }

    fn commit_bounds(&mut self, host: &dyn Host) {
        let b = self.frame.bounds();
        let (x, y) = place::to_physical(&host.monitors(), b.origin);
        let p = self.prefs.profile_mut();
        (p.x, p.y, p.placed) = (x, y, true);
        p.width = b.width().round() as i32;
        p.height = b.height().round() as i32;
        self.save();
    }

    fn pointer(
        &mut self,
        host: &mut dyn Host,
        board: &mut Board,
        surface: SurfaceId,
        event: PointerEvent,
        at: Point,
    ) {
        match event {
            PointerEvent::Down(Button::Primary) if !self.frame.busy() => {
                self.hide_tooltip(host);
                if let Some(hit) = self.hit(at) {
                    self.pressed = true;
                    if matches!(hit, Hit::Previous | Hit::Next) {
                        self.view.pressed = Some(hit);
                    }
                    self.activate(host, hit);
                    self.draw(host, board);
                    return;
                }
                if self.close_picker(host) {
                    self.draw(host, board);
                }
            }
            PointerEvent::Up(Button::Primary) | PointerEvent::Cancel if self.pressed => {
                self.pressed = false;
                self.view.pressed = None;
                self.draw(host, board);
                return;
            }
            PointerEvent::Move if !self.frame.busy() && !self.pressed => {
                let hover = self.hit(at).filter(|h| {
                    !matches!(h, Hit::Day(_)) || self.prefs.theme.drawn() == Theme::Island
                });
                if hover != self.view.hover {
                    self.view.hover = hover;
                    self.draw(host, board);
                }
                self.track_tooltip(host, at);
            }
            PointerEvent::Leave => {
                self.hide_tooltip(host);
                if self.view.hover.is_some() || self.view.pressed.is_some() {
                    self.view.hover = None;
                    self.view.pressed = None;
                    self.draw(host, board);
                }
            }
            PointerEvent::Scroll { dy, .. } if self.prefs.theme == Theme::Island => {
                if self.frame.busy() {
                    return;
                }
                self.wheel += dy;
                let months = -self.wheel.trunc() as i32;
                self.wheel = self.wheel.fract();
                if months != 0 {
                    self.close_popups(host);
                    self.model.step_month(months);
                    self.view.hover = None;
                    self.draw(host, board);
                }
                return;
            }
            _ => {}
        }
        if self.pressed {
            return;
        }
        let options = self.options();
        match self.frame.pointer(host, board, surface, event, at, options) {
            Outcome::Moved | Outcome::Cancelled => self.draw(host, board),
            Outcome::Resizing { size, .. } => {
                let theme = self.prefs.theme;
                let next = Size::new(
                    size.width.round().clamp(theme.min_width(), MAX_WIDTH),
                    size.height.round().clamp(theme.min_height(), MAX_HEIGHT),
                );
                if next != self.frame.bounds().size {
                    self.close_popups(host);
                    self.frame.resize_to(host, board, surface, next);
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
}

impl Widget for Calendar {
    fn key(&self) -> u32 {
        self.key
    }

    fn event(&mut self, host: &mut dyn Host, board: &mut Board, event: &Event) {
        let picker = self.picker_surface();
        match event {
            Event::Pointer {
                surface,
                position,
                event,
                ..
            } if Some(*surface) == self.surface => {
                self.pointer(host, board, *surface, *event, *position);
            }
            Event::Pointer {
                surface,
                position,
                event: PointerEvent::Down(Button::Primary),
                ..
            } if Some(*surface) == picker => {
                if let Some(popup) = &mut self.popup {
                    let outcome = popup.picker.click(*position);
                    self.picker_outcome(host, board, outcome);
                }
            }
            Event::Key {
                surface,
                key,
                modifiers,
            } if Some(*surface) == picker => {
                if let Some(popup) = &mut self.popup {
                    let outcome = popup.picker.key(*key, *modifiers);
                    self.picker_outcome(host, board, outcome);
                }
            }
            Event::Text { surface, text } if Some(*surface) == picker => {
                if let Some(popup) = &mut self.popup {
                    let outcome = popup.picker.text(text);
                    self.picker_outcome(host, board, outcome);
                }
            }
            Event::Focus {
                surface,
                focused: false,
            } if Some(*surface) == picker => {
                self.picker_outcome(host, board, picker::Outcome::Closed);
            }
            Event::OutsideClick if picker.is_some() => {
                self.picker_outcome(host, board, picker::Outcome::Closed);
            }
            Event::Menu {
                token,
                item: Some(id),
            } if *token == self.menu_token() => self.chose(host, board, *id),
            Event::Timer(id) if Some(*id) == self.tick => {
                self.tick = None;
                self.model.set_today(today(&host.local_time()));
                self.draw(host, board);
                self.arm(host);
            }
            Event::Timer(id) if self.tooltip.as_ref().is_some_and(|t| t.timer == Some(*id)) => {
                self.show_tooltip(host);
            }
            Event::Timer(id) => {
                if self.frame.timer(host, board, *id) {
                    self.draw(host, board);
                }
            }
            Event::TimeChanged if self.surface.is_some() => {
                self.model.set_today(today(&host.local_time()));
                self.draw(host, board);
                self.arm(host);
            }
            Event::MonitorsChanged if self.surface.is_some() && !self.frame.busy() => {
                self.close_popups(host);
                let home = self.home(host, board);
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

impl lume_widget::Instance for Calendar {
    fn open(key: u32, path: &Path) -> Self {
        Self::with(key, path, Prefs::load(path))
    }

    fn fresh(key: u32, path: &Path) -> Self {
        let calendar = Self::with(
            key,
            path,
            Prefs {
                enabled: true,
                ..Prefs::default()
            },
        );
        calendar.save();
        calendar
    }

    fn is_on(&self) -> bool {
        self.prefs.enabled
    }

    fn switch(&mut self, host: &mut dyn Host, board: &mut Board, on: bool) {
        self.set_enabled(host, board, on);
    }

    fn start(&mut self, host: &mut dyn Host, board: &mut Board) {
        self.model = Model::new(today(&host.local_time()), self.prefs.theme.drawn());
        self.apply(host, board);
    }
}

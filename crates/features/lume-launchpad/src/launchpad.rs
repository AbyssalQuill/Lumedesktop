//! The launchpad's state and input (`launchpad_window.cpp`, **L**).
//!
//! One overlay surface holds the panel plus a margin for the open spring's
//! overshoot, its sink and the glass shadow. The panel unfolds from a
//! "droplet" (half as wide, 72 % as tall) on springs, its content scaled
//! uniformly with it; everything else is the grid of desktop items, the
//! search field, paging and drag-to-arrange.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use lume_geometry::{Edge, Point, Rect, Vector};
use lume_motion::{Animate, Motion, Spring, SpringParams};
use lume_platform::{
    Button, DropEffect, DropEvent, Event, Host, Key, Layer, Menu, MenuItem, Modifiers,
    PointerEvent, SurfaceId, SurfaceSpec, TimerId,
};
use lume_scene::{Material, Scene};
use lume_shelf::{Entry, EntryKind, Shelf, matches, path_key};

use crate::field::{Clipboard, Field};
use crate::layout::{self, Layout};

/// Room around the panel for the spring's overshoot, the sink and the
/// glass shadow.
pub const MARGIN: f32 = 96.0;

// L:41-49.
const SPREAD: SpringParams = SpringParams::new(17.0, 0.97, 0.001);
const FADE: SpringParams = SpringParams::new(17.32, 0.98, 0.002);
const CLOSE: SpringParams = SpringParams::new(30.0, 0.9, 0.002);
const DROPLET: (f32, f32) = (0.5, 0.72);
const CLOSE_SPREAD: f32 = 0.92;
pub(crate) const MAX_SPREAD: f32 = 1.06;
const SINK: f32 = 12.0;
const DRAG_THRESHOLD: f32 = 6.0;
const EDGE_BAND: f32 = 32.0;
const EDGE_DWELL: f64 = 0.55;
pub(crate) const HOVER_SCALE: f32 = 1.06;
pub(crate) const DRAG_SCALE: f32 = 1.12;
/// A new page's items start this share of the grid width to the side.
const TURN_SHIFT: f32 = 0.35;
const TURN_SCALE: f32 = 0.9;
const MENU_REMOVE: u32 = 1;
/// The token of the item menu.
const MENU_TOKEN: u32 = 0x1a;

/// Settings the launchpad takes from the dock's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LaunchpadConfig {
    /// The dock's material, which the launchpad follows (L:2602).
    pub material: Material,
    /// Panel size, percent (60–140).
    pub scale: u32,
    /// Icon size, percent (50–120).
    pub icon_scale: u32,
}

impl Default for LaunchpadConfig {
    fn default() -> Self {
        Self {
            material: Material::LiquidGlass,
            scale: 100,
            icon_scale: 100,
        }
    }
}

/// The dock the launchpad opens from, in virtual-desktop logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Anchor {
    pub work_area: Rect,
    /// The dock's plate; `None` without a dock.
    pub dock: Option<Rect>,
    pub edge: Edge,
}

/// What the launchpad needs the shell to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchpadRequest {
    /// [`Launchpad::shelf`] changed (arranged, added, removed): save it.
    ShelfChanged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    Closed,
    Open,
    Closing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hit {
    None,
    Panel,
    Field,
    Add,
    Previous,
    Next,
    /// A slot on the current page.
    Item(usize),
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ItemMotion {
    pub x: Spring,
    pub y: Spring,
    pub scale: Spring,
}

impl ItemMotion {
    fn at(cell: Rect) -> Self {
        Self {
            x: Spring::new(cell.x(), SpringParams::SLIDE),
            y: Spring::new(cell.y(), SpringParams::SLIDE),
            scale: Spring::new(1.0, SpringParams::MAGNIFY),
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Drag {
    /// Index into the filtered list.
    pub index: usize,
    /// Where it would land (index into the filtered list).
    pub drop: usize,
    /// Pointer offset from the item's cell origin.
    pub grab: Vector,
    /// The pointer, panel DIPs.
    pub at: Point,
    /// A collection tile under the pointer, which would take the item.
    pub into: Option<String>,
    /// −1 / 1 while resting in an edge band (turns the page), else 0.
    pub edge: i32,
    pub edge_timer: Option<TimerId>,
}

#[derive(Debug)]
pub struct Launchpad {
    pub(crate) config: LaunchpadConfig,
    pub(crate) shelf: Shelf,
    pub(crate) surface: Option<SurfaceId>,
    /// The panel's final bounds on screen.
    pub(crate) bounds: Rect,
    pub(crate) layout: Layout,
    /// Physical pixels per DIP on the panel's monitor (icon sizes).
    pub(crate) pixel_scale: f32,
    pub(crate) phase: Phase,
    pub(crate) spread_x: Spring,
    pub(crate) spread_y: Spring,
    pub(crate) fade: Spring,
    /// The sink follows the spread from where a motion starts (L:705-720).
    sink: (f32, f32, f32, f32),
    pub(crate) entries: Vec<Entry>,
    /// Indices into `entries` that match the query.
    pub(crate) shown: Vec<usize>,
    pub(crate) page: usize,
    pub(crate) field: Field,
    pub(crate) focused: bool,
    pub(crate) caret_on: bool,
    blink: Option<TimerId>,
    /// The field's horizontal scroll, DIPs.
    pub(crate) scroll: f32,
    selecting: bool,
    pub(crate) motion: HashMap<String, ItemMotion>,
    pub(crate) hover: Hit,
    press: Option<(Hit, Point)>,
    pub(crate) drag: Option<Drag>,
    wheel: f32,
    menu: Option<usize>,
    pub(crate) scene: Scene,
    last_frame: Option<f64>,
    frame_pending: bool,
    pub(crate) motion_pref: Motion,
    requests: Vec<LaunchpadRequest>,
}

/// The host's clipboard for [`Field::key`].
struct HostClipboard<'a>(&'a mut dyn Host);

impl Clipboard for HostClipboard<'_> {
    fn text(&self) -> Option<String> {
        self.0.clipboard_text()
    }
    fn set_text(&mut self, text: &str) {
        self.0.set_clipboard_text(text);
    }
}

/// A desktop item's name: the shell's display name, without `.lnk`/`.url`
/// (`dock_model.cpp:369`).
fn display_name(host: &mut dyn Host, path: &Path) -> String {
    let name = host.apps().describe(path).map_or_else(
        || {
            let s = path.to_string_lossy();
            s.rsplit(['\\', '/']).next().unwrap_or(&s).to_owned()
        },
        |info| info.name,
    );
    let cut = name.len().saturating_sub(4);
    let shortcut = name
        .get(cut..)
        .is_some_and(|e| e.eq_ignore_ascii_case(".lnk") || e.eq_ignore_ascii_case(".url"));
    if shortcut && cut > 0 {
        name[..cut].to_owned()
    } else {
        name
    }
}

impl Launchpad {
    pub fn new(config: LaunchpadConfig, shelf: Shelf) -> Self {
        Self {
            config,
            shelf,
            surface: None,
            bounds: Rect::ZERO,
            layout: Layout::new(layout::PANEL, config.icon_scale),
            pixel_scale: 1.0,
            phase: Phase::Closed,
            spread_x: Spring::new(DROPLET.0, SPREAD),
            spread_y: Spring::new(DROPLET.1, SPREAD),
            fade: Spring::new(0.0, FADE),
            sink: (SINK, 0.0, DROPLET.0, 1.0),
            entries: Vec::new(),
            shown: Vec::new(),
            page: 0,
            field: Field::default(),
            focused: false,
            caret_on: true,
            blink: None,
            scroll: 0.0,
            selecting: false,
            motion: HashMap::new(),
            hover: Hit::None,
            press: None,
            drag: None,
            wheel: 0.0,
            menu: None,
            scene: Scene::default(),
            last_frame: None,
            frame_pending: false,
            motion_pref: Motion::Full,
            requests: Vec::new(),
        }
    }

    pub fn shelf(&self) -> &Shelf {
        &self.shelf
    }

    pub fn is_open(&self) -> bool {
        self.phase == Phase::Open
    }

    pub fn take_requests(&mut self) -> Vec<LaunchpadRequest> {
        std::mem::take(&mut self.requests)
    }

    /// New settings or a shelf changed elsewhere (the dock's collections).
    pub fn set_config(&mut self, host: &mut dyn Host, config: LaunchpadConfig, shelf: Shelf) {
        let resized = config.icon_scale != self.config.icon_scale;
        self.config = config;
        self.shelf = shelf;
        if resized {
            self.layout = Layout::new(self.layout.size, config.icon_scale);
        }
        if self.phase != Phase::Closed {
            self.refresh(host);
            self.redraw(host);
        }
    }

    pub fn toggle(&mut self, host: &mut dyn Host, anchor: Anchor) {
        if self.is_open() {
            self.close(host);
        } else {
            self.open(host, anchor);
        }
    }

    /// Opens next to the dock; returns `false` when the panel does not fit
    /// (L:1087, the original stays closed too).
    pub fn open(&mut self, host: &mut dyn Host, anchor: Anchor) -> bool {
        if self.phase == Phase::Open {
            return true;
        }
        let Some(bounds) = layout::placement(
            anchor.work_area,
            anchor.dock,
            anchor.edge,
            self.config.scale,
        ) else {
            return false;
        };
        self.motion_pref = host.motion();
        self.pixel_scale = host
            .monitors()
            .iter()
            .find(|m| m.bounds.contains(bounds.center()))
            .map_or(1.0, |m| m.scale.0);
        self.bounds = bounds;
        self.layout = Layout::new(bounds.size, self.config.icon_scale);
        let canvas = bounds.outset(MARGIN);
        let surface = if let Some(id) = self.surface {
            host.set_bounds(id, canvas);
            id
        } else {
            let Ok(id) = host.create_surface(SurfaceSpec {
                name: "launchpad",
                layer: Layer::Overlay,
                bounds: canvas,
                input: true,
                accepts_drops: true,
                keyboard: true,
            }) else {
                return false;
            };
            self.surface = Some(id);
            id
        };
        if self.phase == Phase::Closed {
            self.spread_x = Spring::new(DROPLET.0, SPREAD);
            self.spread_y = Spring::new(DROPLET.1, SPREAD);
            self.fade = Spring::new(0.0, FADE);
            self.sink = (SINK, 0.0, DROPLET.0, 1.0);
            self.page = 0;
            self.field.clear();
            self.scroll = 0.0;
            self.motion.clear();
        } else {
            // Reopened while closing: grow back from where it is.
            self.aim_sink(false);
        }
        for (spring, params) in [
            (&mut self.spread_x, SPREAD),
            (&mut self.spread_y, SPREAD),
            (&mut self.fade, FADE),
        ] {
            spring.params = params;
            spring.retarget(1.0);
        }
        self.phase = Phase::Open;
        self.hover = Hit::None;
        host.apps().refresh_desktop();
        self.refresh(host);
        host.set_hit_region(surface, &[self.panel_rect()]);
        host.set_visible(surface, true);
        host.focus(surface);
        self.caret(host, true);
        self.redraw(host);
        self.animate(host);
        true
    }

    pub fn close(&mut self, host: &mut dyn Host) {
        if self.phase != Phase::Open {
            return;
        }
        self.end_drag(host, false);
        self.phase = Phase::Closing;
        let shrink = (self.spread_x.value.min(self.spread_y.value) - 0.04).min(CLOSE_SPREAD);
        for (spring, target) in [
            (&mut self.spread_x, shrink),
            (&mut self.spread_y, shrink),
            (&mut self.fade, 0.0),
        ] {
            spring.params = CLOSE;
            spring.velocity = spring.velocity.min(0.0);
            spring.retarget(target);
        }
        self.aim_sink(true);
        self.press = None;
        self.selecting = false;
        if let Some(id) = self.surface {
            host.set_hit_region(id, &[]);
            host.set_text_input(id, None);
        }
        if let Some(t) = self.blink.take() {
            host.cancel_timer(t);
        }
        self.redraw(host);
        self.animate(host);
    }

    fn finish(&mut self, host: &mut dyn Host) {
        self.phase = Phase::Closed;
        self.last_frame = None;
        if let Some(id) = self.surface {
            host.set_visible(id, false);
        }
    }

    /// The panel's rect in surface (scene) units.
    pub(crate) fn panel_rect(&self) -> Rect {
        Rect::new(
            MARGIN,
            MARGIN,
            self.layout.size.width,
            self.layout.size.height,
        )
    }

    /// The sink in DIPs for the current horizontal spread.
    pub(crate) fn sink(&self) -> f32 {
        let (from, to, spread_from, spread_to) = self.sink;
        let span = spread_to - spread_from;
        let t = if span.abs() < 0.001 {
            1.0
        } else {
            ((self.spread_x.value - spread_from) / span).clamp(0.0, 1.0)
        };
        from + (to - from) * t
    }

    fn aim_sink(&mut self, closing: bool) {
        let from = self.sink();
        self.sink = if closing {
            (from, SINK, self.spread_x.value, self.spread_x.target)
        } else {
            (from, 0.0, self.spread_x.value, 1.0)
        };
    }

    // ---- entries ----------------------------------------------------------

    /// Rebuilds the list from the desktop and the shelf, then the filter.
    pub(crate) fn refresh(&mut self, host: &mut dyn Host) {
        let desktop: Vec<PathBuf> = host
            .apps()
            .desktop_items()
            .into_iter()
            .map(|d| d.path)
            .collect();
        let mut names = HashMap::new();
        for path in desktop.iter().chain(&self.shelf.added) {
            names.insert(path_key(path), display_name(host, path));
        }
        self.entries = self.shelf.entries(&desktop, |p| {
            names.get(&path_key(p)).cloned().unwrap_or_default()
        });
        self.filter();
    }

    fn filter(&mut self) {
        let query = self.field.text();
        self.shown = (0..self.entries.len())
            .filter(|&i| matches(&self.entries[i].name, query))
            .collect();
        self.page = self.page.min(self.pages() - 1);
    }

    pub(crate) fn pages(&self) -> usize {
        self.shown.len().div_ceil(self.layout.per_page()).max(1)
    }

    /// The filtered list in display order: while dragging, the dragged
    /// item sits in its drop slot.
    pub(crate) fn order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.shown.len()).collect();
        if let Some(d) = &self.drag {
            if d.into.is_none() && d.index < order.len() {
                let moving = order.remove(d.index);
                order.insert(d.drop.min(order.len()), moving);
            }
        }
        order
    }

    /// The current page as (slot, index into the filtered list).
    pub(crate) fn page_items(&self) -> Vec<(usize, usize)> {
        let per = self.layout.per_page();
        self.order()
            .into_iter()
            .skip(self.page * per)
            .take(per)
            .enumerate()
            .collect()
    }

    pub(crate) fn entry(&self, index: usize) -> &Entry {
        &self.entries[self.shown[index]]
    }

    // ---- motion -----------------------------------------------------------

    fn animate(&mut self, host: &mut dyn Host) {
        if !self.frame_pending {
            if let Some(id) = self.surface {
                self.frame_pending = true;
                host.request_frame(id);
            }
        }
    }

    fn frame(&mut self, host: &mut dyn Host, time: f64) {
        self.frame_pending = false;
        if self.phase == Phase::Closed {
            return;
        }
        let dt = self
            .last_frame
            .map_or(1.0 / 60.0, |t| (time - t).clamp(0.0005, 0.05) as f32);
        self.last_frame = Some(time);
        let m = self.motion_pref;
        let mut moving = false;
        if self.phase == Phase::Closing {
            self.spread_x.step(dt, m);
            self.spread_y.step(dt, m);
            let fading = self.fade.step(dt, m);
            if !fading || self.fade.value < 0.02 {
                self.finish(host);
                return;
            }
            moving = true;
        } else {
            moving |= self.spread_x.step(dt, m);
            moving |= self.spread_y.step(dt, m);
            moving |= self.fade.step(dt, m);
            moving |= self.step_items(dt);
        }
        self.redraw(host);
        if moving {
            self.animate(host);
        } else {
            self.last_frame = None;
        }
    }

    /// Springs every item on the page toward its slot (L:1339).
    fn step_items(&mut self, dt: f32) -> bool {
        let m = self.motion_pref;
        let dragged = self.drag.as_ref().map(|d| d.index);
        let mut moving = false;
        for (slot, index) in self.page_items() {
            let key = self.entry(index).key();
            let cell = self.layout.cell(slot);
            let scale = if dragged == Some(index) {
                DRAG_SCALE
            } else if self.hover == Hit::Item(slot) && dragged.is_none() {
                HOVER_SCALE
            } else {
                1.0
            };
            let item = self
                .motion
                .entry(key)
                .or_insert_with(|| ItemMotion::at(cell));
            item.x.retarget(cell.x());
            item.y.retarget(cell.y());
            item.scale.retarget(scale);
            moving |= item.x.step(dt, m) | item.y.step(dt, m) | item.scale.step(dt, m);
        }
        moving
    }

    fn turn(&mut self, host: &mut dyn Host, delta: i32) {
        let next = (self.page as i32 + delta).clamp(0, self.pages() as i32 - 1) as usize;
        if next == self.page {
            return;
        }
        self.page = next;
        self.hover = Hit::None;
        // The new page slides in from the side it came from (L:1768).
        let dragged = self.drag.as_ref().map(|d| d.index);
        let shift = delta as f32 * self.layout.grid.width() * TURN_SHIFT;
        let reduced = self.motion_pref == Motion::Reduced;
        for (slot, index) in self.page_items() {
            if Some(index) == dragged {
                continue;
            }
            let cell = self.layout.cell(slot);
            let key = self.entry(index).key();
            let mut item = ItemMotion::at(cell.translate(Vector::new(shift, 0.0)));
            item.scale.snap(if reduced { 1.0 } else { TURN_SCALE });
            self.motion.insert(key, item);
        }
        self.redraw(host);
        self.animate(host);
    }

    // ---- input ------------------------------------------------------------

    pub(crate) fn hit(&self, p: Point) -> Hit {
        let l = &self.layout;
        let pages = self.pages();
        if l.add.contains(p) {
            Hit::Add
        } else if pages > 1 && self.page > 0 && l.previous.contains(p) {
            Hit::Previous
        } else if pages > 1 && self.page + 1 < pages && l.next.contains(p) {
            Hit::Next
        } else if l.search.contains(p) {
            Hit::Field
        } else if let Some((slot, _)) = self
            .page_items()
            .into_iter()
            .find(|&(slot, _)| Layout::hit_area(l.cell(slot)).contains(p))
        {
            Hit::Item(slot)
        } else if Rect::new(0.0, 0.0, l.size.width, l.size.height).contains(p) {
            Hit::Panel
        } else {
            Hit::None
        }
    }

    fn slot_index(&self, slot: usize) -> Option<usize> {
        self.page_items()
            .into_iter()
            .find(|&(s, _)| s == slot)
            .map(|(_, i)| i)
    }

    pub fn event(&mut self, host: &mut dyn Host, event: &Event) {
        if self.surface.is_none() {
            return;
        }
        match event {
            Event::Frame { time } => self.frame(host, *time),
            Event::Pointer {
                surface,
                position,
                event,
                modifiers,
            } if Some(*surface) == self.surface && self.phase == Phase::Open => {
                let p = Point::new(position.x - MARGIN, position.y - MARGIN);
                self.pointer(host, p, *event, *modifiers);
            }
            Event::Key {
                surface,
                key,
                modifiers,
            } if Some(*surface) == self.surface && self.phase == Phase::Open => {
                self.key(host, *key, *modifiers);
            }
            Event::Text { surface, text }
                if Some(*surface) == self.surface && self.phase == Phase::Open =>
            {
                if self.field.insert(text) {
                    self.edited(host);
                }
            }
            Event::Composition {
                surface,
                text,
                caret,
            } if Some(*surface) == self.surface && self.phase == Phase::Open => {
                self.field.compose(text, *caret);
                self.caret(host, true);
                self.redraw(host);
            }
            Event::Focus { surface, focused } if Some(*surface) == self.surface => {
                self.focused = *focused;
                // Another program took the focus: close (L:2263). A menu
                // of ours takes it too, briefly.
                if !focused && self.menu.is_none() {
                    self.close(host);
                } else {
                    self.caret(host, true);
                    self.redraw(host);
                }
            }
            Event::Drop { surface, event } if Some(*surface) == self.surface => {
                self.file_drop(host, event);
            }
            Event::Timer(id) => self.timer(host, *id),
            Event::Menu { token, item } if *token == MENU_TOKEN && self.menu.is_some() => {
                let index = self.menu.take();
                if let (Some(index), Some(MENU_REMOVE)) = (index, item) {
                    self.remove(host, index);
                }
                if let Some(id) = self.surface {
                    host.focus(id);
                }
            }
            Event::AppsChanged | Event::BackdropChanged if self.phase != Phase::Closed => {
                self.refresh(host);
                self.redraw(host);
            }
            Event::SystemSettingsChanged => self.motion_pref = host.motion(),
            _ => {}
        }
    }

    fn pointer(&mut self, host: &mut dyn Host, p: Point, event: PointerEvent, m: Modifiers) {
        match event {
            PointerEvent::Move => {
                if self.selecting {
                    let at = self.text_index(host, p.x);
                    self.field.place(at, true);
                    self.caret(host, true);
                    self.redraw(host);
                } else if self.drag.is_some() {
                    self.drag_to(host, p);
                } else if let Some((Hit::Item(slot), from)) = self.press {
                    if p.distance(from) >= DRAG_THRESHOLD && self.field.is_empty() {
                        self.begin_drag(host, slot, from, p);
                    }
                } else {
                    self.set_hover(host, self.hit(p));
                }
            }
            PointerEvent::Down(Button::Primary) => {
                let hit = self.hit(p);
                self.press = Some((hit, p));
                match hit {
                    Hit::Field => {
                        let at = self.text_index(host, p.x);
                        self.field.place(at, m.shift);
                        self.selecting = true;
                        self.caret(host, true);
                        self.redraw(host);
                    }
                    Hit::Previous => self.turn(host, -1),
                    Hit::Next => self.turn(host, 1),
                    _ => {}
                }
            }
            PointerEvent::Up(Button::Primary) => {
                self.selecting = false;
                if self.drag.is_some() {
                    self.end_drag(host, true);
                    return;
                }
                let Some((pressed, _)) = self.press.take() else {
                    return;
                };
                let hit = self.hit(p);
                if hit != pressed {
                    return;
                }
                // The add button's file picker is a later step; files
                // dropped on the panel are added already.
                if let Hit::Item(slot) = hit {
                    if let Some(index) = self.slot_index(slot) {
                        self.activate(host, index);
                    }
                }
            }
            PointerEvent::Down(Button::Secondary) => {
                if let Hit::Item(slot) = self.hit(p) {
                    if let Some(index) = self.slot_index(slot) {
                        self.item_menu(host, index, p);
                    }
                }
            }
            PointerEvent::Scroll { dy, .. } => {
                self.wheel += dy;
                if self.wheel.abs() >= 1.0 {
                    let delta = if self.wheel > 0.0 { -1 } else { 1 };
                    self.wheel = 0.0;
                    self.turn(host, delta);
                }
            }
            PointerEvent::Leave => {
                if self.drag.is_none() {
                    self.set_hover(host, Hit::None);
                }
            }
            PointerEvent::Cancel => {
                self.selecting = false;
                self.press = None;
                self.end_drag(host, false);
            }
            _ => {}
        }
    }

    fn set_hover(&mut self, host: &mut dyn Host, hit: Hit) {
        if hit != self.hover {
            self.hover = hit;
            self.redraw(host);
            self.animate(host);
        }
    }

    fn key(&mut self, host: &mut dyn Host, key: Key, m: Modifiers) {
        let quiet = !(m.ctrl || m.alt || m.win);
        match key {
            Key::Escape if quiet => {
                // Clears a search first, then closes (D33).
                if self.field.clear() {
                    self.edited(host);
                } else {
                    self.close(host);
                }
            }
            Key::Enter if quiet && !self.field.composing() => {
                if let Some(&(_, index)) = self.page_items().first() {
                    self.activate(host, index);
                }
            }
            Key::PageUp => self.turn(host, -1),
            Key::PageDown => self.turn(host, 1),
            Key::Left | Key::Right if self.field.is_empty() && quiet => {
                self.turn(host, if key == Key::Left { -1 } else { 1 });
            }
            _ => {
                let outcome = self.field.key(key, m, &mut HostClipboard(host));
                if outcome.changed {
                    self.edited(host);
                } else if outcome.handled {
                    self.caret(host, true);
                    self.redraw(host);
                }
            }
        }
    }

    /// The query changed: refilter from the first page.
    fn edited(&mut self, host: &mut dyn Host) {
        self.page = 0;
        self.filter();
        self.caret(host, true);
        self.redraw(host);
        self.animate(host);
    }

    /// Shows the caret and restarts its blink; points the IME at it.
    fn caret(&mut self, host: &mut dyn Host, on: bool) {
        self.caret_on = on;
        if let Some(t) = self.blink.take() {
            host.cancel_timer(t);
        }
        if self.phase == Phase::Open && self.focused {
            if let Some(seconds) = host.caret_blink() {
                self.blink = Some(host.set_timer(seconds));
            }
        }
        if let Some(id) = self.surface {
            let caret = self.caret_rect(host);
            host.set_text_input(id, Some(caret.translate(Vector::new(MARGIN, MARGIN))));
        }
    }

    fn timer(&mut self, host: &mut dyn Host, id: TimerId) {
        if self.blink == Some(id) {
            self.blink = None;
            let on = !self.caret_on;
            self.caret(host, on);
            self.redraw(host);
        } else if let Some(d) = &mut self.drag {
            if d.edge_timer == Some(id) {
                d.edge_timer = None;
                let direction = d.edge;
                if direction != 0 {
                    d.edge_timer = Some(host.set_timer(EDGE_DWELL));
                    self.turn(host, direction);
                    let at = self.drag.as_ref().map_or(Point::ZERO, |d| d.at);
                    self.drag_to(host, at);
                }
            }
        }
    }

    fn activate(&mut self, host: &mut dyn Host, index: usize) {
        let entry = self.entry(index).clone();
        match entry.kind {
            EntryKind::Item(path) => {
                if let Err(e) = host.apps().launch(&path, &[]) {
                    eprintln!("[lume] launching {} failed: {e}", path.display());
                }
                self.close(host);
            }
            // The collection view is a later step (ROADMAP 5d).
            EntryKind::Collection { .. } => {}
        }
    }

    fn item_menu(&mut self, host: &mut dyn Host, index: usize, at: Point) {
        let Some(surface) = self.surface else { return };
        let entry = self.entry(index);
        let Some(path) = entry.path() else { return };
        let menu = Menu {
            shell_item: Some(path.to_owned()),
            items: vec![MenuItem::Action {
                id: MENU_REMOVE,
                label: "从启动台移除".into(),
                checked: false,
            }],
        };
        self.menu = Some(index);
        host.show_menu(
            surface,
            Point::new(at.x + MARGIN, at.y + MARGIN),
            &menu,
            MENU_TOKEN,
        );
    }

    fn remove(&mut self, host: &mut dyn Host, index: usize) {
        let Some(path) = self.entry(index).path().map(Path::to_owned) else {
            return;
        };
        let k = path_key(&path);
        let on_desktop = host
            .apps()
            .desktop_items()
            .iter()
            .any(|d| path_key(&d.path) == k);
        if self.shelf.remove(&path, on_desktop) {
            self.requests.push(LaunchpadRequest::ShelfChanged);
            self.refresh(host);
            self.redraw(host);
            self.animate(host);
        }
    }

    fn file_drop(&mut self, host: &mut dyn Host, event: &DropEvent) {
        let Some(id) = self.surface else { return };
        match event {
            DropEvent::Over { .. } => host.set_drop_effect(id, DropEffect::Link),
            DropEvent::Drop { paths, .. } => {
                if self.shelf.add(paths) {
                    self.requests.push(LaunchpadRequest::ShelfChanged);
                    self.refresh(host);
                    self.redraw(host);
                    self.animate(host);
                }
            }
            DropEvent::Leave => {}
        }
    }

    // ---- dragging ---------------------------------------------------------

    fn begin_drag(&mut self, host: &mut dyn Host, slot: usize, from: Point, at: Point) {
        let Some(index) = self.slot_index(slot) else {
            return;
        };
        let cell = self.layout.cell(slot);
        let origin = self
            .motion
            .get(&self.entry(index).key())
            .map_or(Point::new(cell.x(), cell.y()), |m| {
                Point::new(m.x.value, m.y.value)
            });
        self.press = None;
        self.hover = Hit::None;
        self.drag = Some(Drag {
            index,
            drop: index,
            grab: from - origin,
            at,
            into: None,
            edge: 0,
            edge_timer: None,
        });
        self.drag_to(host, at);
    }

    fn drag_to(&mut self, host: &mut dyn Host, at: Point) {
        let grid = self.layout.grid;
        let per = self.layout.per_page();
        let page = self.page;
        let edge = if at.x < grid.x() + EDGE_BAND {
            -1
        } else {
            i32::from(at.x > grid.right() - EDGE_BAND)
        };
        // A collection tile under the pointer takes the item (L:1810).
        let hit = self.hit(at);
        let into = match hit {
            Hit::Item(slot) => self
                .slot_index(slot)
                .and_then(|i| match &self.entry(i).kind {
                    EntryKind::Collection { id, .. } => Some(id.clone()),
                    EntryKind::Item(_) => None,
                }),
            _ => None,
        };
        let nearest = self.layout.nearest(at);
        let shown = self.shown.len();
        let Some(d) = &mut self.drag else { return };
        d.at = at;
        if matches!(
            self.entries[self.shown[d.index]].kind,
            EntryKind::Collection { .. }
        ) {
            d.into = None;
        } else {
            d.into = into;
        }
        if d.into.is_none() {
            d.drop = (page * per + nearest).min(shown.saturating_sub(1));
        }
        if edge != d.edge {
            d.edge = edge;
            if let Some(t) = d.edge_timer.take() {
                host.cancel_timer(t);
            }
            if edge != 0 {
                d.edge_timer = Some(host.set_timer(EDGE_DWELL));
            }
        }
        self.redraw(host);
        self.animate(host);
    }

    fn end_drag(&mut self, host: &mut dyn Host, commit: bool) {
        let Some(d) = self.drag.take() else { return };
        if let Some(t) = d.edge_timer {
            host.cancel_timer(t);
        }
        // Land from where it was let go.
        let key = self.entry(d.index).key();
        if let Some(m) = self.motion.get_mut(&key) {
            m.x.snap(d.at.x - d.grab.dx);
            m.y.snap(d.at.y - d.grab.dy);
        }
        if commit {
            let changed = if let Some(id) = &d.into {
                let paths: Vec<PathBuf> = self
                    .entry(d.index)
                    .path()
                    .map(Path::to_owned)
                    .into_iter()
                    .collect();
                self.shelf.collect(id, &paths)
            } else if d.drop != d.index {
                // Save the whole visible arrangement, as the original does.
                let mut order = self.order_with(d.index, d.drop);
                order.retain(|&i| i < self.shown.len());
                let arranged: Vec<Entry> = order.iter().map(|&i| self.entry(i).clone()).collect();
                self.shelf.arrange(&arranged, 0, 0);
                true
            } else {
                false
            };
            if changed {
                self.requests.push(LaunchpadRequest::ShelfChanged);
                self.refresh(host);
            }
        }
        self.redraw(host);
        self.animate(host);
    }

    fn order_with(&self, from: usize, to: usize) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.shown.len()).collect();
        let moving = order.remove(from);
        order.insert(to.min(order.len()), moving);
        order
    }

    // ---- the search field -------------------------------------------------

    /// Width of `text` as the field draws it. A zero-width space keeps the
    /// renderer on the same font for a prefix as for the whole text (it
    /// picks the CJK font for any text that is not ASCII).
    pub(crate) fn text_width(host: &dyn Host, text: &str, cjk: bool) -> f32 {
        if cjk && text.is_ascii() {
            host.measure_text(&format!("{text}\u{200B}"), FIELD_TEXT)
        } else {
            host.measure_text(text, FIELD_TEXT)
        }
    }

    /// The byte offset in the query nearest to `x` (panel DIPs).
    fn text_index(&self, host: &dyn Host, x: f32) -> usize {
        let text = self.field.text();
        let cjk = !text.is_ascii();
        let want = x - self.layout.text.x() + self.scroll;
        let mut best = (0, f32::MAX);
        for (i, _) in text.char_indices().chain([(text.len(), ' ')]) {
            let d = (Self::text_width(host, &text[..i], cjk) - want).abs();
            if d < best.1 {
                best = (i, d);
            }
        }
        best.0
    }

    /// The caret in panel DIPs; also scrolls the field to keep it in view.
    pub(crate) fn caret_rect(&mut self, host: &dyn Host) -> Rect {
        let (shown, _, caret) = self.field.display();
        let cjk = !shown.is_ascii();
        let box_ = self.layout.text;
        let x = Self::text_width(host, &shown[..caret], cjk);
        let total = Self::text_width(host, &shown, cjk);
        let room = box_.width() - 2.0;
        if total <= room {
            self.scroll = 0.0;
        } else if x - self.scroll > room {
            self.scroll = x - room;
        } else if x < self.scroll {
            self.scroll = x;
        }
        self.scroll = self.scroll.min((total - room).max(0.0));
        Rect::new(box_.x() + x - self.scroll, box_.y(), 1.0, box_.height())
    }

    pub(crate) fn redraw(&mut self, host: &mut dyn Host) {
        let Some(id) = self.surface else { return };
        if self.phase == Phase::Closed {
            return;
        }
        let mut scene = std::mem::take(&mut self.scene);
        self.draw(host, &mut scene);
        host.present(id, &scene);
        self.scene = scene;
    }
}

/// The search text size (L:1494).
pub(crate) const FIELD_TEXT: f32 = 14.0;

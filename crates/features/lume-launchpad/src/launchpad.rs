//! The launchpad's state, motion and list (`launchpad_window.cpp`, **L**).
//!
//! One overlay surface holds the panel plus a margin for the open spring's
//! overshoot, its sink and the glass shadow. The panel unfolds from a
//! "droplet" (half as wide, 72 % as tall) on springs, its content scaled
//! uniformly with it. A collection opens in place: its view grows out of
//! the tile over the dimmed grid. Input is in `input.rs`, drawing in
//! `draw.rs`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use lume_geometry::{Edge, Point, Rect, Vector};
use lume_motion::{Animate, Motion, Spring, SpringParams};
use lume_platform::{Event, Host, Layer, SurfaceId, SurfaceSpec, TimerId};
use lume_scene::{Material, Op, Scene};
use lume_shelf::{Entry, EntryKind, Shelf, matches, path_key};

use crate::field::Field;
use crate::layout::{self, Layout};

/// Room around the panel for the spring's overshoot, the sink and the
/// glass shadow.
pub const MARGIN: f32 = 96.0;

// L:41-49.
const SPREAD: SpringParams = SpringParams::new(17.0, 0.97, 0.001);
const FADE: SpringParams = SpringParams::new(17.32, 0.98, 0.002);
const CLOSE: SpringParams = SpringParams::new(30.0, 0.9, 0.002);
/// The collection view growing out of its tile (L:47 `OpenOmega`).
const EXPAND: SpringParams = SpringParams::new(18.0, 0.8, 0.002);
const DROPLET: (f32, f32) = (0.5, 0.72);
const CLOSE_SPREAD: f32 = 0.92;
pub(crate) const MAX_SPREAD: f32 = 1.06;
const SINK: f32 = 12.0;
pub(crate) const HOVER_SCALE: f32 = 1.06;
pub(crate) const DRAG_SCALE: f32 = 1.12;
/// A new page's items start this share of the grid width to the side.
const TURN_SHIFT: f32 = 0.35;
const TURN_SCALE: f32 = 0.9;

/// Settings the launchpad takes from the dock's.
#[derive(Debug, Clone, PartialEq)]
pub struct LaunchpadConfig {
    /// The dock's material, which the launchpad follows (L:2602).
    pub material: Material,
    /// Panel size, percent (60–140).
    pub scale: u32,
    /// Icon size, percent (50–120).
    pub icon_scale: u32,
    /// Paths pinned to the dock (the item menu offers pin or unpin).
    pub pinned: Vec<PathBuf>,
    /// Collections shown on the dock.
    pub docked: Vec<String>,
}

impl Default for LaunchpadConfig {
    fn default() -> Self {
        Self {
            material: Material::LiquidGlass,
            scale: 100,
            icon_scale: 100,
            pinned: Vec::new(),
            docked: Vec::new(),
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
    /// [`Launchpad::shelf`] changed (arranged, added, removed, collections
    /// edited): save it.
    ShelfChanged,
    /// Pin to the dock: at its end ("固定到 Dock"), or first when it
    /// leaves the dock's collection popup (`dock_model.cpp:900`).
    Pin { path: PathBuf, first: bool },
    /// Unpin from the dock ("移除图标").
    Unpin(PathBuf),
    /// Show or hide a collection on the dock.
    DockCollection { id: String, on: bool },
    /// A collection was deleted (the shelf already has its members back);
    /// a collection that was on the dock gives its members to the dock.
    CollectionDeleted { id: String, members: Vec<PathBuf> },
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
    Back,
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
    pub(crate) fn at(cell: Rect) -> Self {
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

/// An open collection (L:845-940).
#[derive(Debug, Clone)]
pub(crate) struct View {
    pub id: String,
    pub title: String,
    /// The tile it grows from, panel DIPs.
    pub from: Rect,
    pub expand: Spring,
    pub closing: bool,
    /// The main view's page and search, given back on the way out.
    pub main_page: usize,
    pub main_field: Field,
    /// The other side, frozen: the main grid while the collection opens
    /// (the original snapshots its pixels the same way), the collection
    /// while it closes.
    pub frozen: Vec<Op>,
}

/// A collection being renamed at its tile's label.
#[derive(Debug, Clone)]
pub(crate) struct Rename {
    pub id: String,
    pub field: Field,
    pub scroll: f32,
}

/// What a menu or a dialog that took the focus is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Modal {
    Item(usize),
    Collection(String),
    Add,
    Picker,
}

#[derive(Debug)]
pub struct Launchpad {
    pub(crate) config: LaunchpadConfig,
    pub(crate) shelf: Shelf,
    pub(crate) surface: Option<SurfaceId>,
    /// The panel's final bounds on screen.
    pub(crate) bounds: Rect,
    pub(crate) layout: Layout,
    pub(crate) collection_layout: Layout,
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
    pub(crate) blink: Option<TimerId>,
    /// The search field's horizontal scroll, DIPs.
    pub(crate) scroll: f32,
    pub(crate) selecting: bool,
    pub(crate) motion: HashMap<String, ItemMotion>,
    pub(crate) hover: Hit,
    pub(crate) press: Option<(Hit, Point)>,
    pub(crate) drag: Option<Drag>,
    /// An item handed to a system drag, and the collection it came from.
    pub(crate) dragged_out: Option<(PathBuf, Option<String>)>,
    pub(crate) wheel: f32,
    pub(crate) view: Option<View>,
    pub(crate) rename: Option<Rename>,
    pub(crate) modal: Option<Modal>,
    pub(crate) scene: Scene,
    last_frame: Option<f64>,
    frame_pending: bool,
    pub(crate) motion_pref: Motion,
    pub(crate) requests: Vec<LaunchpadRequest>,
    /// Keeps new collection ids unique within a millisecond.
    pub(crate) created: u32,
    /// The dock's collection popup rather than the launchpad (the
    /// original's `Presentation::CollectionPopup`).
    pub(crate) compact: bool,
    /// The collection the popup shows, and its title.
    pub(crate) popup: Option<(String, String)>,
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
        let layout = Layout::new(layout::PANEL, config.icon_scale);
        let collection_layout = Layout::collection(layout::PANEL, config.icon_scale);
        Self {
            config,
            shelf,
            surface: None,
            bounds: Rect::ZERO,
            layout,
            collection_layout,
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
            dragged_out: None,
            wheel: 0.0,
            view: None,
            rename: None,
            modal: None,
            scene: Scene::default(),
            last_frame: None,
            frame_pending: false,
            motion_pref: Motion::Full,
            requests: Vec::new(),
            created: 0,
            compact: false,
            popup: None,
        }
    }

    /// The dock's collection popup: one collection in a small panel next
    /// to its dock item, closing when the focus goes elsewhere.
    pub fn popup(config: LaunchpadConfig, shelf: Shelf) -> Self {
        let mut pad = Self::new(config, shelf);
        pad.compact = true;
        pad.layout = Layout::popup(layout::POPUP);
        pad.collection_layout = pad.layout;
        pad
    }

    /// Opens the popup on collection `id`, or closes it when it already
    /// shows that one; switches when it shows another.
    pub fn toggle_collection(&mut self, host: &mut dyn Host, anchor: Anchor, id: &str) {
        let same = self.popup.as_ref().is_some_and(|(p, _)| p == id);
        if self.is_open() && same {
            self.close(host);
            return;
        }
        self.popup = Some((id.to_owned(), String::new()));
        if self.is_open() {
            self.page = 0;
            self.rename = None;
            self.refresh(host);
            self.redraw(host);
        } else {
            self.open(host, anchor);
        }
    }

    /// The collection shown: the popup's, or the open view's.
    pub(crate) fn collection_id(&self) -> Option<String> {
        if let Some((id, _)) = &self.popup {
            return Some(id.clone());
        }
        self.view
            .as_ref()
            .filter(|v| !v.closing)
            .map(|v| v.id.clone())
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

    /// New settings, or a shelf changed elsewhere (the dock's collections).
    pub fn set_config(&mut self, host: &mut dyn Host, config: LaunchpadConfig, shelf: Shelf) {
        if config.icon_scale != self.config.icon_scale && !self.compact {
            self.layout = Layout::new(self.layout.size, config.icon_scale);
            self.collection_layout = Layout::collection(self.layout.size, config.icon_scale);
        }
        self.config = config;
        self.shelf = shelf;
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
        let bounds = if self.compact {
            anchor
                .dock
                .and_then(|item| layout::popup_placement(anchor.work_area, item, anchor.edge))
        } else {
            layout::placement(
                anchor.work_area,
                anchor.dock,
                anchor.edge,
                self.config.scale,
            )
        };
        let Some(bounds) = bounds else {
            return false;
        };
        self.motion_pref = host.motion();
        self.pixel_scale = host
            .monitors()
            .iter()
            .find(|m| m.bounds.contains(bounds.center()))
            .map_or(1.0, |m| m.scale.0);
        self.bounds = bounds;
        if self.compact {
            self.layout = Layout::popup(bounds.size);
            self.collection_layout = self.layout;
        } else {
            self.layout = Layout::new(bounds.size, self.config.icon_scale);
            self.collection_layout = Layout::collection(bounds.size, self.config.icon_scale);
        }
        let canvas = bounds.outset(MARGIN);
        let surface = if let Some(id) = self.surface {
            host.set_bounds(id, canvas);
            id
        } else {
            let Ok(id) = host.create_surface(SurfaceSpec {
                name: if self.compact {
                    "collection-popup"
                } else {
                    "launchpad"
                },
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
            self.view = None;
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
        self.rename = None;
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

    pub(crate) fn finish(&mut self, host: &mut dyn Host) {
        self.phase = Phase::Closed;
        self.last_frame = None;
        self.view = None;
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

    // ---- the list ---------------------------------------------------------

    /// Whether the collection view takes input (open and not closing).
    pub(crate) fn in_view(&self) -> bool {
        self.view.as_ref().is_some_and(|v| !v.closing)
    }

    /// The layout input and the live content use.
    pub(crate) fn current(&self) -> &Layout {
        if self.in_view() {
            &self.collection_layout
        } else {
            &self.layout
        }
    }

    /// Rebuilds the list (the desktop and the shelf, or the open
    /// collection), then the filter.
    pub(crate) fn refresh(&mut self, host: &mut dyn Host) {
        let desktop: Vec<PathBuf> = host
            .apps()
            .desktop_items()
            .into_iter()
            .map(|d| d.path)
            .collect();
        let mut names = HashMap::new();
        let members = self.shelf.collections.iter().flat_map(|c| &c.paths);
        for path in desktop.iter().chain(&self.shelf.added).chain(members) {
            names.insert(path_key(path), display_name(host, path));
        }
        let name = |p: &Path| names.get(&path_key(p)).cloned().unwrap_or_default();
        if let Some((id, _)) = self.popup.clone() {
            if let Some(title) = self.shelf.collection(&id).map(|c| c.title.clone()) {
                self.entries = self.shelf.collection_entries(&id, name);
                self.popup = Some((id, title));
            } else {
                // Deleted, or no longer on the dock: nothing to show.
                self.entries.clear();
                self.close(host);
            }
            self.filter();
            return;
        }
        let open = self
            .view
            .as_ref()
            .filter(|v| !v.closing)
            .map(|v| v.id.clone());
        match open {
            Some(id) => {
                if let Some(title) = self.shelf.collection(&id).map(|c| c.title.clone()) {
                    self.entries = self.shelf.collection_entries(&id, name);
                    if let Some(v) = &mut self.view {
                        v.title = title;
                    }
                } else {
                    // Deleted meanwhile: back to the grid at once.
                    self.leave_view_now();
                    self.entries = self.shelf.entries(&desktop, name);
                }
            }
            None => self.entries = self.shelf.entries(&desktop, name),
        }
        self.filter();
    }

    pub(crate) fn filter(&mut self) {
        let query = self.field.text();
        self.shown = (0..self.entries.len())
            .filter(|&i| matches(&self.entries[i].name, query))
            .collect();
        self.page = self.page.min(self.pages() - 1);
    }

    pub(crate) fn pages(&self) -> usize {
        self.shown.len().div_ceil(self.current().per_page()).max(1)
    }

    pub(crate) fn is_tile(&self, index: usize) -> bool {
        matches!(self.entry(index).kind, EntryKind::Collection { .. })
    }

    /// The filtered list in display order. While dragging, the dragged
    /// item sits in its drop slot; collection tiles keep their slots, since
    /// they are drop targets rather than gaps (L:686).
    pub(crate) fn order(&self) -> Vec<usize> {
        let n = self.shown.len();
        let mut order: Vec<usize> = (0..n).collect();
        let Some(d) = self
            .drag
            .as_ref()
            .filter(|d| d.into.is_none() && d.index < n)
        else {
            return order;
        };
        let moving = order.remove(d.index);
        order.insert(d.drop.min(order.len()), moving);
        if !self.in_view() && !self.compact && !self.is_tile(d.index) {
            let mut ordinary = order.iter().copied().filter(|&i| !self.is_tile(i));
            order = (0..n)
                .map(|slot| {
                    if self.is_tile(slot) {
                        slot
                    } else {
                        ordinary.next().unwrap_or(slot)
                    }
                })
                .collect();
        }
        order
    }

    /// The current page as (slot, index into the filtered list).
    pub(crate) fn page_items(&self) -> Vec<(usize, usize)> {
        let per = self.current().per_page();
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

    // ---- the collection view ----------------------------------------------

    /// Opens collection `id` over the grid, growing out of its tile.
    pub(crate) fn open_view(&mut self, host: &mut dyn Host, id: &str, slot: usize, index: usize) {
        let Some(title) = self.shelf.collection(id).map(|c| c.title.clone()) else {
            return;
        };
        let from = self.icon_rect(slot, index);
        let frozen = self.content_ops(host);
        let mut expand = Spring::new(0.0, EXPAND);
        expand.retarget(1.0);
        self.view = Some(View {
            id: id.to_owned(),
            title,
            from,
            expand,
            closing: false,
            main_page: self.page,
            main_field: std::mem::take(&mut self.field),
            frozen,
        });
        self.page = 0;
        self.scroll = 0.0;
        self.hover = Hit::None;
        self.refresh(host);
        self.caret(host, true);
        self.redraw(host);
        self.animate(host);
    }

    /// Shrinks the collection back into its tile.
    pub(crate) fn close_view(&mut self, host: &mut dyn Host) {
        if !self.in_view() {
            return;
        }
        let frozen = self.content_ops(host);
        let Some(v) = &mut self.view else { return };
        v.closing = true;
        v.frozen = frozen;
        v.expand.retarget(0.0);
        self.page = v.main_page;
        self.field = std::mem::take(&mut v.main_field);
        self.scroll = 0.0;
        self.hover = Hit::None;
        self.refresh(host);
        self.caret(host, true);
        self.redraw(host);
        self.animate(host);
    }

    /// Leaves the view without its animation (the collection is gone).
    pub(crate) fn leave_view_now(&mut self) {
        if let Some(v) = self.view.take() {
            if !v.closing {
                self.page = v.main_page;
                self.field = v.main_field;
            }
        }
    }

    // ---- motion -----------------------------------------------------------

    pub(crate) fn animate(&mut self, host: &mut dyn Host) {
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
            if let Some(v) = &mut self.view {
                let expanding = v.expand.step(dt, m);
                if v.closing && !expanding {
                    self.view = None;
                } else {
                    moving |= expanding;
                }
            }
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
        let layout = *self.current();
        let mut moving = false;
        for (slot, index) in self.page_items() {
            let key = self.entry(index).key();
            let cell = layout.cell(slot);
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

    /// Whether the panel is still unfolding (hover waits for it, L:2426).
    pub(crate) fn unfolding(&self) -> bool {
        !self.fade.is_settled() || !self.spread_x.is_settled()
    }

    pub(crate) fn turn(&mut self, host: &mut dyn Host, delta: i32) {
        let next = (self.page as i32 + delta).clamp(0, self.pages() as i32 - 1) as usize;
        if next == self.page {
            return;
        }
        self.page = next;
        self.hover = Hit::None;
        // The new page slides in from the side it came from (L:1768).
        let dragged = self.drag.as_ref().map(|d| d.index);
        let layout = *self.current();
        let shift = delta as f32 * layout.grid.width() * TURN_SHIFT;
        let reduced = self.motion_pref == Motion::Reduced;
        for (slot, index) in self.page_items() {
            if Some(index) == dragged {
                continue;
            }
            let cell = layout.cell(slot);
            let key = self.entry(index).key();
            let mut item = ItemMotion::at(cell.translate(Vector::new(shift, 0.0)));
            item.scale.snap(if reduced { 1.0 } else { TURN_SCALE });
            self.motion.insert(key, item);
        }
        self.redraw(host);
        self.animate(host);
    }

    // ---- events -----------------------------------------------------------

    pub fn event(&mut self, host: &mut dyn Host, event: &Event) {
        let Some(own) = self.surface else { return };
        let open = self.phase == Phase::Open;
        match event {
            Event::Frame { time } => self.frame(host, *time),
            Event::Pointer {
                surface,
                position,
                event,
                modifiers,
            } if *surface == own && open => {
                let p = Point::new(position.x - MARGIN, position.y - MARGIN);
                self.pointer(host, p, *event, *modifiers);
            }
            Event::Key {
                surface,
                key,
                modifiers,
            } if *surface == own && open => self.key(host, *key, *modifiers),
            Event::Text { surface, text } if *surface == own && open => self.text(host, text),
            Event::Composition {
                surface,
                text,
                caret,
            } if *surface == own && open => {
                self.editing().compose(text, *caret);
                self.caret(host, true);
                self.redraw(host);
            }
            Event::Focus { surface, focused } if *surface == own => {
                self.focused = *focused;
                // Another program took the focus: close (L:2263). A menu or
                // dialog of ours takes it too, for a while.
                if !focused && self.modal.is_none() {
                    self.close(host);
                } else {
                    self.caret(host, true);
                    self.redraw(host);
                }
            }
            Event::Drop { surface, event } if *surface == own => self.file_drop(host, event),
            Event::Timer(id) => self.timer(host, *id),
            Event::Menu { token, item } if *token == crate::input::MENU_TOKEN => {
                self.menu_chosen(host, *item);
            }
            Event::Picked { token, paths } if *token == crate::input::PICK_TOKEN => {
                self.picked(host, paths);
            }
            Event::DraggedOut { token, dropped } if *token == crate::input::DRAG_TOKEN => {
                self.dragged_out(host, *dropped);
            }
            Event::AppsChanged | Event::BackdropChanged if self.phase != Phase::Closed => {
                self.refresh(host);
                self.redraw(host);
            }
            Event::SystemSettingsChanged => self.motion_pref = host.motion(),
            _ => {}
        }
    }

    /// Draws the scene and presents it.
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

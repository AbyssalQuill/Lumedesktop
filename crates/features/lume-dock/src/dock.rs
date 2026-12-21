//! The dock as an [`App`]: state, input and animation. Drawing lives in
//! `draw.rs`, menus in `menu.rs`.
//!
//! Behavior follows `platform/windows/dock/dock_window.cpp` and
//! `apps/shell/dock_session.cpp` (see `docs/reference/original-dock.md`);
//! each deliberate difference is listed in `docs/DECISIONS.md`.

use std::path::PathBuf;

use lume_geometry::{Edge, Point, Rect, Size};
use lume_motion::{Animate, Curve, Motion, Spring, SpringParams, Tween};
use lume_platform::{
    App, Button, DropEffect, DropEvent, Event, Genie, Host, Layer, Modifiers, Monitor,
    PointerEvent, ShellCommand, Side, SurfaceId, SurfaceSpec, TimerId,
};
use lume_scene::{ImageId, Scene};

use crate::items::{self, Item, Kind, Sources, is_launchable};
use crate::metrics::{self as m, Frame, Placement};
use crate::prefs::{Preferences, path_key};
use crate::preview::Gallery;

/// A timer value meaning "starts at the next frame": `now` is only current
/// inside frames, and the clock may have been idle for minutes.
const NEXT_FRAME: f64 = f64::NAN;
/// Grace period after leaving a summoned dock before it glides back down.
const SUMMON_LEAVE_DELAY: f64 = 0.36;
/// Grace period after an edge summon if the pointer never enters the dock.
const SUMMON_IDLE_DELAY: f64 = 1.0;

/// What the shell must provide besides the preferences.
#[derive(Debug, Clone)]
pub struct DockConfig {
    /// Lume's own executable, for the Lume item's icon.
    pub lume_exe: PathBuf,
    /// The monitor to sit on (its `identity`); `None` for the primary one.
    pub monitor: Option<String>,
}

/// Things the dock cannot do itself; the shell routes them. Anchors are in
/// virtual-desktop logical pixels.
#[derive(Debug, Clone, PartialEq)]
pub enum DockRequest {
    /// [`Dock::prefs`] changed: save it and update other docks.
    PrefsChanged,
    /// Open or close the launchpad next to this dock; `plate` is the
    /// dock's plate on screen.
    ToggleLaunchpad {
        plate: Rect,
    },
    /// An app was activated: close the launchpad and the collection popup.
    HideOverlays,
    /// Pointer left a summoned dock: smoothly retract it when no overlay is open.
    EndSummon,
    ToggleCollection {
        id: String,
        anchor: Rect,
    },
    /// Rename a docked collection: in its popup, opened at `anchor`.
    RenameCollection {
        id: String,
        anchor: Rect,
    },
    ToggleControlCenter {
        anchor: Rect,
    },
    /// Open or close Lume's light-mode tray popup above the dock's tray icon.
    ToggleTray {
        anchor: Rect,
        toward: Side,
    },
    /// Open Lume's manager window (the Lume item).
    OpenManager,
    /// Open the manager on the dock settings page.
    OpenSettings,
    /// Switch the dynamic island on or off.
    ToggleIsland,
    /// Switch a kind of desktop widget on or off (its index in
    /// [`Dock::set_widgets`]).
    ToggleWidget(usize),
    /// Pick a picture or video as this dock's monitor's wallpaper.
    ChooseWallpaper,
    /// Put the system's own wallpaper back on this dock's monitor.
    ClearWallpaper,
    /// Toggle one of the taskbar's choices.
    Taskbar(TaskbarChoice),
}

/// The taskbar choices the dock's menu offers until the settings page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskbarChoice {
    AutoHide,
    FullyHidden,
    Transparent,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ItemMotion {
    pub scale: Spring,
    pub offset: Spring,
    pub lift: Spring,
}

impl ItemMotion {
    fn new(scale: f32) -> Self {
        let mut s = Spring::new(scale, SpringParams::MAGNIFY);
        s.retarget(1.0);
        Self {
            scale: s,
            offset: Spring::new(0.0, SpringParams::SLIDE),
            lift: Spring::new(0.0, SpringParams::SLIDE),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Press {
    index: Option<usize>,
    at: Point,
    button: Button,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Drag {
    pub index: usize,
    /// Pointer offset inside the icon at press, divided by its scale.
    pub grab: Point,
    pub at: Point,
    pub removing: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum DropTarget {
    Recycle(usize),
    Collect(usize),
    OpenWith(usize),
    Pin(usize),
}

#[derive(Debug, Clone)]
struct FileDrag {
    target: Option<DropTarget>,
    count: usize,
    since: f64,
    sprung: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct RecycleFx {
    pub bin: String,
    pub release: Point,
    pub image: Option<ImageId>,
    pub multiple: bool,
    pub started: Option<f64>,
}

/// Where each item was on screen before a change: key, old index, x.
type Positions = Vec<((Kind, String), (usize, f32))>;

/// Per-frame layout in dock DIPs.
#[derive(Debug, Clone, Default)]
pub(crate) struct Layout {
    /// Left of each item (by item index), relative to `bar_left`.
    pub x: Vec<f32>,
    pub bar_left: f32,
    pub bar_width: f32,
}

/// The dock feature. Build it with [`Dock::new`] and let a platform backend
/// drive it as an [`App`].
#[derive(Debug)]
pub struct Dock {
    pub(crate) prefs: Preferences,
    /// Whether the island is on, for the menu's check mark.
    pub(crate) island: bool,
    /// Auto-hidden, fully hidden, transparent: the taskbar menu's marks.
    pub(crate) taskbar: [bool; 3],
    /// The desktop widgets the menu offers, with whether each is on.
    pub(crate) widgets: Vec<(String, bool)>,
    config: DockConfig,
    pub(crate) items: Vec<Item>,
    pub(crate) motion: Vec<ItemMotion>,
    /// Display order (indices into `items`); differs from item order only
    /// while dragging.
    pub(crate) order: Vec<usize>,
    running_order: Vec<String>,
    pub(crate) frame: Frame,
    pub(crate) monitor_scale: f32,
    pub(crate) monitor: Option<Monitor>,
    pub(crate) surface: Option<SurfaceId>,
    pub(crate) ghost: Option<SurfaceId>,
    pub(crate) hover: bool,
    pub(crate) pointer: Option<Point>,
    leave_at: Option<f64>,
    press: Option<Press>,
    pub(crate) drag: Option<Drag>,
    file_drag: Option<FileDrag>,
    pub(crate) gap: Spring,
    gap_slot: usize,
    anchor: Spring,
    pub(crate) layout: Layout,
    pub(crate) recycle: Option<RecycleFx>,
    /// 0 = light glyphs, 1 = dark glyphs; follows the backdrop.
    pub(crate) tone: Tween,
    pub(crate) now: f64,
    last_frame: Option<f64>,
    pub(crate) motion_pref: Motion,
    /// Hidden by a fullscreen app on this monitor.
    fullscreen: bool,
    /// Raised above all windows by the summon shortcut or screen edge.
    summoned: bool,
    /// Timer that auto-retracts a summoned dock after the pointer leaves.
    summon_hide_timer: Option<TimerId>,
    pub(crate) visible: bool,
    pub(crate) gallery: Gallery,
    /// This dock showed the open context menu (several docks share a token).
    pub(crate) menu_open: bool,
    /// A frame was asked for; frames meant for other docks are skipped.
    frame_pending: bool,
    stale: bool,
    started: bool,
    lume_open: bool,
    pub(crate) menu_target: Option<(Kind, String)>,
    pub(crate) requests: Vec<DockRequest>,
    pub(crate) scene: Scene,
    pub(crate) ghost_scene: Scene,
    /// Where the dragged icon's center sits in `ghost_scene`.
    pub(crate) ghost_center: Point,
}

impl Dock {
    pub fn new(prefs: Preferences, config: DockConfig) -> Self {
        Self {
            island: false,
            taskbar: [false; 3],
            widgets: Vec::new(),
            prefs: prefs.normalized(),
            config,
            items: Vec::new(),
            motion: Vec::new(),
            order: Vec::new(),
            running_order: Vec::new(),
            frame: Frame {
                edge: Edge::Bottom,
                zoom: 1.0,
                length: 0.0,
                bounds: Rect::default(),
            },
            monitor_scale: 1.0,
            monitor: None,
            surface: None,
            ghost: None,
            hover: false,
            pointer: None,
            leave_at: None,
            press: None,
            drag: None,
            file_drag: None,
            gap: Spring::new(0.0, SpringParams::GAP),
            gap_slot: 0,
            anchor: Spring::new(0.0, SpringParams::SLIDE),
            layout: Layout::default(),
            recycle: None,
            tone: Tween::settled(0.0),
            now: 0.0,
            last_frame: None,
            motion_pref: Motion::Full,
            fullscreen: false,
            summoned: false,
            summon_hide_timer: None,
            visible: true,
            gallery: Gallery::default(),
            menu_open: false,
            frame_pending: false,
            stale: false,
            started: false,
            lume_open: false,
            menu_target: None,
            requests: Vec::new(),
            scene: Scene::default(),
            ghost_scene: Scene::default(),
            ghost_center: Point::ZERO,
        }
    }

    pub fn prefs(&self) -> &Preferences {
        &self.prefs
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// The last dock frame presented.
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Drains requests for the shell.
    pub fn take_requests(&mut self) -> Vec<DockRequest> {
        std::mem::take(&mut self.requests)
    }

    /// Replaces the preferences (changed in settings or by another dock).
    /// The taskbar marks the menu shows.
    pub fn taskbar_marks(&self) -> [bool; 3] {
        self.taskbar
    }

    /// Tells the dock how the taskbar is set (its menu shows it).
    pub fn set_taskbar(&mut self, marks: [bool; 3]) {
        self.taskbar = marks;
    }

    /// The desktop widgets the menu lists, and which are on.
    pub fn set_widgets(&mut self, marks: Vec<(String, bool)>) {
        self.widgets = marks;
    }

    /// What [`Dock::set_widgets`] last gave.
    pub fn widget_marks(&self) -> &[(String, bool)] {
        &self.widgets
    }

    /// Tells the dock whether the island is on (its menu shows it).
    pub fn set_island(&mut self, on: bool) {
        self.island = on;
    }

    pub fn set_prefs(&mut self, host: &mut dyn Host, prefs: Preferences) {
        self.prefs = prefs.normalized();
        self.place(host);
        if let Some(s) = self.surface {
            host.set_layer(s, self.layer());
        }
        self.rebuild(host);
        self.sample_backdrop(host);
        self.kick(host);
    }

    /// The monitor this dock sits on.
    pub fn surface(&self) -> Option<SurfaceId> {
        self.surface
    }

    pub fn monitor(&self) -> Option<&Monitor> {
        self.monitor.as_ref()
    }

    pub fn is_summoned(&self) -> bool {
        self.summoned
    }

    /// Hidden because its monitor shows a fullscreen app.
    pub fn is_under_fullscreen(&self) -> bool {
        self.fullscreen
    }

    /// Above every window while summoned, kept on top, or reserving work area;
    /// else among the desktop's own layers, where windows cover it.
    pub(crate) fn layer(&self) -> Layer {
        if self.summoned || self.prefs.on_top || self.prefs.reserve_work_area {
            Layer::Overlay
        } else {
            Layer::Desktop
        }
    }

    fn cancel_summon_hide(&mut self, host: &mut dyn Host) {
        if let Some(t) = self.summon_hide_timer.take() {
            host.cancel_timer(t);
        }
    }

    fn arm_summon_hide(&mut self, host: &mut dyn Host, delay: f64) {
        self.cancel_summon_hide(host);
        if self.summoned {
            self.summon_hide_timer = Some(host.set_timer(delay));
        }
    }

    /// Registers or releases the Win32 `AppBar` band for this dock's monitor.
    fn sync_work_area(&self, host: &mut dyn Host) {
        let Some(monitor) = &self.monitor else { return };
        if self.prefs.reserve_work_area && !self.fullscreen {
            let thickness =
                (m::BAR + m::MARGIN) * self.frame.zoom + self.prefs.bottom_offset as f32 + 4.0;
            host.reserve_work_area(monitor.id, Some((self.prefs.edge(), thickness)));
        } else {
            host.reserve_work_area(monitor.id, None);
        }
    }

    /// Raises the dock above every window, fullscreen apps included, or
    /// puts it back on the desktop layer (the summon shortcut / screen edge).
    pub fn set_summoned(&mut self, host: &mut dyn Host, on: bool) {
        self.cancel_summon_hide(host);
        if self.summoned == on {
            return;
        }
        self.summoned = on;
        if let Some(s) = self.surface {
            host.set_layer(s, self.layer());
        }
        self.update_visibility(host);
        if on {
            self.arm_summon_hide(host, SUMMON_IDLE_DELAY);
        }
    }

    /// Returns a summoned dock back to the desktop layer (or hides over fullscreen).
    pub fn retract(&mut self, host: &mut dyn Host) {
        self.hide_preview(host);
        self.hover = false;
        self.pointer = None;
        self.leave_at = None;
        self.set_summoned(host, false);
        self.kick(host);
    }

    /// Removes the dock's surfaces (its monitor went away or the dock was
    /// switched off).
    pub fn close(&mut self, host: &mut dyn Host) {
        self.cancel_summon_hide(host);
        if let Some(monitor) = &self.monitor {
            host.reserve_work_area(monitor.id, None);
        }
        self.cancel(host);
        self.gallery.destroy(host);
        if let Some(s) = self.surface.take() {
            host.destroy_surface(s);
        }
    }

    fn update_visibility(&mut self, host: &mut dyn Host) {
        let visible = !self.fullscreen || self.summoned;
        if visible == self.visible {
            return;
        }
        self.visible = visible;
        if let Some(s) = self.surface {
            host.set_visible(s, visible);
        }
        if !visible {
            self.cancel(host);
        }
    }

    /// Lume's manager window opened or closed (running dot on the Lume item).
    pub fn set_lume_open(&mut self, host: &mut dyn Host, open: bool) {
        self.lume_open = open;
        self.rebuild(host);
        self.kick(host);
    }

    pub(crate) fn spacing(&self) -> f32 {
        self.prefs.icon_spacing as f32
    }

    fn changed(&mut self) {
        self.requests.push(DockRequest::PrefsChanged);
    }

    // ---- layout -------------------------------------------------------

    /// Rest left of every item in display order (no magnification, no gap).
    fn rest_x(&self) -> Vec<f32> {
        let mut x = m::PADDING;
        let mut out = vec![0.0; self.items.len()];
        for &i in &self.order {
            out[i] = x;
            x += m::item_width(self.items[i].is_separator(), 1.0) + self.spacing();
        }
        out
    }

    fn rest_length(&self) -> f32 {
        m::rest_length(self.items.iter().map(Item::is_separator), self.spacing())
    }

    /// Whether the external-drop gap goes before `item` (the pinned item at
    /// the gap slot, or the first item after the pinned area).
    fn gap_before(&self, item: &Item, pinned_seen: usize) -> bool {
        match item.kind {
            Kind::Pinned | Kind::Lume => pinned_seen == self.gap_slot,
            Kind::Launchpad | Kind::StartMenu | Kind::Collection => false,
            _ => true,
        }
    }

    pub(crate) fn compute_layout(&mut self) {
        let spacing = self.spacing();
        let mut x = m::PADDING;
        let mut lx = vec![0.0; self.items.len()];
        let mut gap_placed = self.gap.value <= 0.0;
        let mut pinned_seen = 0;
        for &i in &self.order {
            let item = &self.items[i];
            if !gap_placed && self.gap_before(item, pinned_seen) {
                x += self.gap.value * (m::ICON + spacing);
                gap_placed = true;
            }
            if item.kind == Kind::Pinned {
                pinned_seen += 1;
            }
            lx[i] = x;
            let scale = self.motion[i].scale.value;
            let removing = self.drag.is_some_and(|d| d.index == i && d.removing);
            let gap = if removing {
                spacing * scale.min(1.0)
            } else {
                spacing
            };
            x += m::item_width(item.is_separator(), scale) + gap;
        }
        if !gap_placed {
            x += self.gap.value * (m::ICON + spacing);
        }
        let bar_width = (x - spacing + m::PADDING).max(2.0 * m::PADDING);
        self.anchor.retarget(m::anchor_left(
            self.prefs.anchor(),
            self.prefs.position_offset,
            self.frame.length,
            bar_width,
        ));
        let bar_left = self
            .anchor
            .value
            .clamp(0.0, (self.frame.length - bar_width).max(0.0));
        self.layout = Layout {
            x: lx,
            bar_left,
            bar_width,
        };
    }

    /// Icon rect (dock DIPs) of item `i` as drawn now.
    pub(crate) fn icon_rect(&self, i: usize) -> Rect {
        let mo = &self.motion[i];
        let size = m::item_width(self.items[i].is_separator(), mo.scale.value);
        let left = self.layout.bar_left + self.layout.x[i] + mo.offset.value;
        Rect::new(left, m::BASELINE - size - mo.lift.value, size, size)
    }

    pub(crate) fn plate_rect(&self) -> Rect {
        Rect::new(
            self.layout.bar_left,
            m::HEADROOM,
            self.layout.bar_width,
            m::BAR,
        )
    }

    /// Item under `p` using the generous hit zone (`dock_window.cpp:1396`).
    pub(crate) fn hit(&self, p: Point) -> Option<usize> {
        if p.y < m::HOVER_TOP || p.y > m::PLATE_BOTTOM {
            return None;
        }
        let half = self.spacing() / 2.0;
        (0..self.items.len()).find(|&i| {
            let r = self.icon_rect(i);
            !self.items[i].is_separator() && p.x >= r.x() - half && p.x < r.right() + half
        })
    }

    /// Item whose exact icon rect contains `p` (right-click).
    fn hit_icon(&self, p: Point) -> Option<usize> {
        (0..self.items.len())
            .find(|&i| !self.items[i].is_separator() && self.icon_rect(i).contains(p))
    }

    /// Maps an animated x (relative to `bar_left`) to rest coordinates.
    fn rest_of(&self, x: f32, rest: &[f32]) -> f32 {
        let spacing = self.spacing();
        for &i in &self.order {
            let a = self.layout.x[i];
            let la =
                m::item_width(self.items[i].is_separator(), self.motion[i].scale.value) + spacing;
            if x < a {
                return rest[i] - (a - x).min(rest[i]);
            }
            if x < a + la {
                let lr = m::item_width(self.items[i].is_separator(), 1.0) + spacing;
                return rest[i] + (x - a) / la * lr;
            }
        }
        x
    }

    /// Pinned slot under `x` for drops: pinned items whose rest center,
    /// with the rest row centered on the current plate, lies left of `x`.
    fn drop_slot(&self, x: f32) -> usize {
        let rest = self.rest_x();
        let rest_left = self.layout.bar_left + (self.layout.bar_width - self.rest_length()) / 2.0;
        self.order
            .iter()
            .filter(|&&i| self.items[i].kind == Kind::Pinned)
            .filter(|&&i| rest_left + rest[i] + m::ICON / 2.0 < x)
            .count()
    }

    // ---- items --------------------------------------------------------

    /// Rebuilds the item list, keeping each surviving icon where it is on
    /// screen and popping new ones in.
    fn rebuild(&mut self, host: &mut dyn Host) {
        if self.drag.is_some() {
            self.stale = true;
            return;
        }
        self.stale = false;
        let before = self.screen_x();
        let programs = host.apps().programs();
        let apps = host.apps();
        let describe = |p: &std::path::Path| apps.describe(p);
        let items = items::build(
            &self.prefs,
            Sources {
                programs: &programs,
                describe: &describe,
                lume_exe: &self.config.lume_exe,
                lume_open: self.lume_open,
                running_order: &self.running_order,
            },
        );
        let pop = self.started && self.visible && self.motion_pref == Motion::Full;
        let motion: Vec<ItemMotion> = items
            .iter()
            .map(|item| {
                let key = item.key();
                before.iter().find(|(k, _)| *k == key).map_or_else(
                    || ItemMotion::new(if pop { m::POP_IN } else { 1.0 }),
                    |(_, (old, _))| self.motion[*old],
                )
            })
            .collect();
        self.items = items;
        self.motion = motion;
        self.order = (0..self.items.len()).collect();
        self.restore_positions(&before);
    }

    /// Screen x (dock DIPs) of every item, with its key and old index.
    fn screen_x(&self) -> Positions {
        if self.layout.x.len() != self.items.len() {
            return Vec::new();
        }
        (0..self.items.len())
            .map(|i| (self.items[i].key(), (i, self.icon_rect(i).x())))
            .collect()
    }

    /// FLIP: after a change, start every known item where it was and let
    /// it slide home.
    fn restore_positions(&mut self, before: &Positions) {
        self.compute_layout();
        if !self.started {
            return;
        }
        for i in 0..self.items.len() {
            let key = self.items[i].key();
            if let Some((_, (_, old))) = before.iter().find(|(k, _)| *k == key) {
                let mo = &mut self.motion[i];
                let new = self.layout.bar_left + self.layout.x[i];
                mo.offset.snap(old - new);
                mo.offset.retarget(0.0);
            }
        }
    }

    /// Rebuilds after a preference change made here (menus, drops).
    pub(crate) fn refresh(&mut self, host: &mut dyn Host) {
        self.rebuild(host);
        self.kick(host);
    }

    // ---- placement ----------------------------------------------------

    pub(crate) fn place(&mut self, host: &mut dyn Host) {
        let monitors = host.monitors();
        let wanted = self.config.monitor.as_deref();
        let Some(monitor) = monitors
            .iter()
            .find(|mon| Some(mon.identity.as_str()) == wanted)
            .or_else(|| monitors.iter().find(|mon| mon.primary))
            .or(monitors.first())
            .cloned()
        else {
            return;
        };
        let work_area = host
            .dock_work_area(monitor.id)
            .unwrap_or(monitor.work_area);
        self.frame = Frame::place(Placement {
            edge: self.prefs.edge(),
            work_area,
            monitor_size: monitor.bounds.size,
            icon_scale: self.prefs.icon_scale,
            rest_length: self.rest_length(),
            spacing: self.spacing(),
            anchor: self.prefs.anchor(),
            offset_percent: self.prefs.position_offset,
            edge_offset: self.prefs.bottom_offset as f32,
        });
        self.monitor_scale = monitor.scale.0;
        self.monitor = Some(monitor);
        self.sync_work_area(host);
        let bounds = self.frame.bounds;
        if let Some(id) = self.surface {
            host.set_bounds(id, bounds);
        } else {
            let spec = SurfaceSpec {
                name: "dock",
                layer: self.layer(),
                bounds,
                input: true,
                accepts_drops: true,
                keyboard: false,
            };
            if let Ok(id) = host.create_surface(spec) {
                host.set_visible(id, self.visible);
                self.surface = Some(id);
            }
        }
        // A new position or edge jumps to rest instead of sliding.
        self.compute_layout();
        self.anchor.snap(self.anchor.target);
    }

    /// Picks glyph color from the brightness behind the plate, with
    /// hysteresis so it never flickers near the threshold.
    fn sample_backdrop(&mut self, host: &mut dyn Host) {
        let plate = self.frame.to_screen(self.frame.rect(self.plate_rect()));
        let Some(lum) = host.backdrop_luminance(plate) else {
            return;
        };
        let target = if lum > 0.62 {
            1.0
        } else if lum < 0.52 {
            0.0
        } else {
            self.tone.to
        };
        if target != self.tone.to {
            if self.started {
                self.tone.start(target, 0.18, Curve::STANDARD);
            } else {
                self.tone = Tween::settled(target);
            }
        }
    }

    // ---- animation ----------------------------------------------------

    fn retarget(&mut self) {
        let gap_open = matches!(
            self.file_drag,
            Some(FileDrag {
                target: Some(DropTarget::Pin(_)),
                ..
            })
        );
        self.gap.retarget(if gap_open { 1.0 } else { 0.0 });
        let open = match self.file_drag {
            Some(FileDrag {
                target: Some(DropTarget::OpenWith(i)),
                ..
            }) => Some(i),
            _ => None,
        };
        let magnify = self.hover && self.drag.is_none() && !gap_open && open.is_none();
        let rest = self.rest_x();
        let pointer_rest = self
            .pointer
            .filter(|_| magnify)
            .map(|p| self.rest_of(p.x - self.layout.bar_left, &rest));
        let spacing = self.spacing();
        for (i, &rest_x) in rest.iter().enumerate() {
            let (scale, lift) = match self.drag {
                Some(d) if d.index == i => {
                    (if d.removing { 0.0 } else { m::DRAG_SCALE }, m::DRAG_LIFT)
                }
                _ if open == Some(i) => (m::OPEN_SCALE, m::OPEN_LIFT),
                _ => match pointer_rest {
                    Some(p) if !self.items[i].is_separator() => (
                        m::magnification((p - rest_x - m::ICON / 2.0).abs(), spacing),
                        0.0,
                    ),
                    _ => (1.0, 0.0),
                },
            };
            let mo = &mut self.motion[i];
            mo.scale.retarget(scale);
            mo.lift.retarget(lift);
        }
    }

    fn step(&mut self, dt: f32) -> bool {
        // Timers armed between frames start counting at this frame.
        for t in [
            self.leave_at.as_mut(),
            self.recycle.as_mut().and_then(|fx| fx.started.as_mut()),
        ]
        .into_iter()
        .flatten()
        .chain(self.file_drag.as_mut().map(|fd| &mut fd.since))
        {
            if t.is_nan() {
                *t = self.now;
            }
        }
        if let Some(t) = self.leave_at {
            if self.now - t >= m::LEAVE_GRACE {
                self.leave_at = None;
                self.hover = false;
                self.pointer = None;
            }
        }
        self.retarget();
        let motion = self.motion_pref;
        let mut moving = self.leave_at.is_some();
        for mo in &mut self.motion {
            moving |= mo.scale.step(dt, motion);
            moving |= mo.offset.step(dt, motion);
            moving |= mo.lift.step(dt, motion);
        }
        moving |= self.gap.step(dt, motion);
        moving |= self.tone.step(dt, motion);
        self.compute_layout();
        moving |= self.anchor.step(dt, motion);
        self.compute_layout();
        if let Some(fx) = &self.recycle {
            let total = if motion == Motion::Reduced {
                m::RECYCLE_REDUCED
            } else {
                m::RECYCLE_ABSORB + m::RECYCLE_SETTLE
            };
            match fx.started {
                Some(t) if self.now - t >= total => self.recycle = None,
                Some(_) => moving = true,
                None => {}
            }
        }
        if let Some(fd) = &self.file_drag {
            moving |= !fd.sprung && matches!(fd.target, Some(DropTarget::OpenWith(_)));
        }
        moving
    }

    fn tick(&mut self, host: &mut dyn Host, time: f64) {
        if !std::mem::take(&mut self.frame_pending) {
            return;
        }
        if let Some(last) = self.last_frame {
            if time - last < m::MIN_FRAME {
                self.request_frame(host);
                return;
            }
        }
        let dt = self
            .last_frame
            .map_or(1.0 / 60.0, |last| (time - last).clamp(0.0005, 0.05)) as f32;
        self.last_frame = Some(time);
        self.now = time;
        self.spring_load(host);
        let mut moving = self.step(dt);
        self.present(host);
        self.sync_preview(host);
        moving |= self.preview_frame(host);
        if moving {
            self.request_frame(host);
        } else {
            self.last_frame = None;
        }
    }

    fn request_frame(&mut self, host: &mut dyn Host) {
        if let Some(s) = self.surface {
            self.frame_pending = true;
            host.request_frame(s);
        }
    }

    /// Starts the frame clock after input.
    pub(crate) fn kick(&mut self, host: &mut dyn Host) {
        self.request_frame(host);
    }

    pub(crate) fn present(&mut self, host: &mut dyn Host) {
        self.draw(host);
        if let Some(id) = self.surface {
            let half = self.spacing() / 2.0;
            let zone = Rect::new(
                self.layout.bar_left - half,
                m::HOVER_TOP,
                self.layout.bar_width + 2.0 * half,
                m::PLATE_BOTTOM - m::HOVER_TOP,
            );
            host.set_hit_region(id, &[self.frame.rect(zone)]);
            host.present(id, &self.scene);
        }
        if let (Some(id), Some(d)) = (self.ghost, self.drag) {
            let s = m::ICON * m::DRAG_SCALE;
            let icon_center = Point::new(
                d.at.x - d.grab.x * m::DRAG_SCALE + s / 2.0,
                d.at.y - d.grab.y * m::DRAG_SCALE + s / 2.0,
            );
            let c = self
                .frame
                .to_screen(Rect::new(
                    self.frame.point(icon_center).x,
                    self.frame.point(icon_center).y,
                    0.0,
                    0.0,
                ))
                .origin;
            let k = self.frame.zoom;
            let size = self.ghost_scene.size;
            let at = self.ghost_center;
            host.set_bounds(
                id,
                Rect::new(
                    c.x - at.x * k,
                    c.y - at.y * k,
                    size.width * k,
                    size.height * k,
                ),
            );
            host.present(id, &self.ghost_scene);
        }
    }

    // ---- input --------------------------------------------------------

    fn on_pointer(
        &mut self,
        host: &mut dyn Host,
        scene_pos: Point,
        event: PointerEvent,
        mods: Modifiers,
    ) {
        let p = self.frame.model(scene_pos);
        match event {
            PointerEvent::Move => {
                self.leave_at = None;
                self.cancel_summon_hide(host);
                self.track_hover(p);
                self.drag_move(host, p);
            }
            PointerEvent::Down(button) => {
                self.hide_preview(host);
                self.leave_at = None;
                self.cancel_summon_hide(host);
                self.track_hover(p);
                self.press = Some(Press {
                    index: self.hit(p),
                    at: p,
                    button,
                });
            }
            PointerEvent::Up(button) => self.release(host, p, button, mods),
            PointerEvent::Leave => {
                if self.drag.is_none() && self.press.is_none() {
                    self.leave_at = Some(NEXT_FRAME);
                    if self.summoned && !self.menu_open && !self.preview_open() {
                        self.arm_summon_hide(host, SUMMON_LEAVE_DELAY);
                    }
                }
            }
            PointerEvent::Cancel => self.cancel(host),
            PointerEvent::Scroll { .. } => {}
        }
    }

    fn track_hover(&mut self, p: Point) {
        let half = self.spacing() / 2.0;
        let plate = self.plate_rect();
        let along = p.x >= plate.x() - half && p.x < plate.right() + half;
        self.hover = plate.contains(p) || (self.hover && along && p.y >= m::HOVER_TOP);
        self.pointer = Some(p);
    }

    fn release(&mut self, host: &mut dyn Host, p: Point, button: Button, mods: Modifiers) {
        let press = self.press.take();
        if self.drag.is_some() {
            self.finish_drag(host);
            return;
        }
        let Some(press) = press.filter(|pr| pr.button == button) else {
            return;
        };
        let near = p.distance(press.at) <= m::DRAG_THRESHOLD;
        match button {
            Button::Primary => {
                if let Some(i) = press.index.filter(|&i| near || self.hit(p) == Some(i)) {
                    self.activate(host, i, mods);
                }
            }
            Button::Secondary => {
                let at = self.frame.point(p);
                self.context_menu(host, self.hit_icon(p), at);
            }
            Button::Middle => {
                if let Some(i) = press.index.filter(|&i| near || self.hit(p) == Some(i)) {
                    self.new_instance(host, i);
                }
            }
        }
    }

    /// The anchor rect for popups opened from item `i`: its icon across the
    /// full plate thickness, in screen coordinates.
    pub(crate) fn anchor_of(&self, i: usize) -> Rect {
        let r = self.icon_rect(i);
        self.frame.to_screen(
            self.frame
                .rect(Rect::new(r.x(), m::HEADROOM, r.width(), m::BAR)),
        )
    }

    /// The genie for item `i`'s windows, when the dock animates them (off
    /// by default, as in the original) and motion isn't reduced.
    fn genie(&self, i: usize, restore: bool) -> Option<Genie> {
        let on = self.prefs.animation
            && (!restore || self.prefs.animate_restore)
            && self.motion_pref == Motion::Full;
        on.then(|| Genie {
            icon: self.frame.to_screen(self.frame.rect(self.icon_rect(i))),
            edge: self.frame.edge,
            seconds: self.prefs.animation_duration as f32 / 1000.0,
        })
    }

    /// Focuses a window of item `i`, out of its icon if it was minimized.
    fn bring(&self, host: &mut dyn Host, i: usize, window: lume_platform::WindowId) {
        let _ = match self.genie(i, true) {
            Some(genie) => host.restore_from(window, genie),
            None => host.apps().focus(window),
        };
    }

    pub(crate) fn activate(&mut self, host: &mut dyn Host, i: usize, mods: Modifiers) {
        let item = self.items[i].clone();
        match item.kind {
            Kind::Launchpad => self.requests.push(DockRequest::ToggleLaunchpad {
                plate: self.frame.to_screen(self.frame.rect(self.plate_rect())),
            }),
            Kind::StartMenu => {
                if !(mods.ctrl || mods.alt || mods.shift || mods.win) {
                    self.requests.push(DockRequest::HideOverlays);
                    host.shell(ShellCommand::StartMenu);
                }
            }
            Kind::Collection => self.requests.push(DockRequest::ToggleCollection {
                id: item.path.to_string_lossy().into_owned(),
                anchor: self.anchor_of(i),
            }),
            Kind::ControlCenter => self.requests.push(DockRequest::ToggleControlCenter {
                anchor: self.anchor_of(i),
            }),
            Kind::NotificationArea => {
                // Immediately clear the hover tooltip ("系统托盘") so it never
                // overlaps Windows' native notification overflow flyout.
                self.hover = false;
                self.pointer = None;
                self.leave_at = None;
                self.present(host);
                let toward = match self.frame.edge {
                    Edge::Bottom => Side::Above,
                    Edge::Top => Side::Below,
                    Edge::Left => Side::Right,
                    Edge::Right => Side::Left,
                };
                host.shell(ShellCommand::TrayOverflow {
                    anchor: self.anchor_of(i),
                    toward,
                });
            }
            Kind::Lume => self.requests.push(DockRequest::OpenManager),
            Kind::Pinned | Kind::Running if mods.shift => self.new_instance(host, i),
            Kind::Pinned | Kind::Running => {
                self.requests.push(DockRequest::HideOverlays);
                match (item.windows.as_slice(), item.foreground) {
                    ([], _) if item.kind == Kind::Pinned => {
                        let _ = host.apps().launch(&item.path, &[]);
                    }
                    ([], _) => {}
                    ([only], true) => match self.genie(i, false) {
                        Some(genie) => host.minimize_into(*only, genie),
                        None => host.apps().minimize(*only),
                    },
                    // Several windows and one is in front: cycle to the
                    // back-most, so repeated clicks visit every window.
                    ([.., last], true) => self.bring(host, i, *last),
                    ([front, ..], false) => self.bring(host, i, *front),
                }
            }
            Kind::Separator => {}
        }
    }

    /// Starts another instance (middle click, Shift+click, "新建窗口").
    pub(crate) fn new_instance(&mut self, host: &mut dyn Host, i: usize) {
        let item = &self.items[i];
        if matches!(item.kind, Kind::Pinned | Kind::Running) && !item.recycle_bin {
            self.requests.push(DockRequest::HideOverlays);
            let _ = host.apps().launch(&item.path, &[]);
        }
    }

    // ---- dragging icons -----------------------------------------------

    fn drag_move(&mut self, host: &mut dyn Host, p: Point) {
        if self.drag.is_none() {
            let Some(press) = self.press.filter(|pr| pr.button == Button::Primary) else {
                return;
            };
            let Some(i) = press.index.filter(|&i| self.items[i].movable()) else {
                return;
            };
            if p.distance(press.at) <= m::DRAG_THRESHOLD {
                return;
            }
            let r = self.icon_rect(i);
            let scale = self.motion[i].scale.value.max(0.01);
            let grab = Point::new((press.at.x - r.x()) / scale, (press.at.y - r.y()) / scale);
            self.drag = Some(Drag {
                index: i,
                grab,
                at: p,
                removing: false,
            });
            if self.ghost.is_none() {
                let spec = SurfaceSpec {
                    name: "dock-drag",
                    layer: Layer::Overlay,
                    bounds: Rect::default(),
                    input: false,
                    accepts_drops: false,
                    keyboard: false,
                };
                self.ghost = host.create_surface(spec).ok();
                if let Some(g) = self.ghost {
                    host.set_visible(g, true);
                }
            }
        }
        let Some(mut drag) = self.drag else { return };
        drag.at = p;
        let plate = self.plate_rect();
        let dx = (plate.x() - p.x).max(p.x - plate.right()).max(0.0);
        let dy = (plate.y() - p.y).max(p.y - plate.bottom()).max(0.0);
        drag.removing = dx.max(dy) > m::REMOVE_DISTANCE;
        self.drag = Some(drag);
        if !drag.removing {
            self.reorder_to(drag);
        }
    }

    /// Center x of the dragged icon (dock DIPs).
    fn drag_center(d: Drag) -> f32 {
        d.at.x - d.grab.x * m::DRAG_SCALE + m::ICON * m::DRAG_SCALE / 2.0
    }

    /// Moves the dragged item within the display order: among the primary
    /// items, or within the running section; a running icon dragged left
    /// of the separator previews in the pinned area (pin on release).
    fn reorder_to(&mut self, d: Drag) {
        let kind = self.items[d.index].kind;
        if kind == Kind::StartMenu {
            return;
        }
        let center = Self::drag_center(d);
        let left_of = |dock: &Self, j: usize| dock.icon_rect(j).center().x < center;
        let sep = self.order.iter().copied().find(|&j| {
            self.items[j].kind == Kind::Separator && self.items[j].path.as_os_str().is_empty()
        });
        let into_pinned = kind != Kind::Running
            || sep.is_some_and(|s| center < self.layout.bar_left + self.rest_x()[s]);
        let in_group = |item: &Item| {
            if into_pinned {
                item.primary()
            } else {
                item.kind == Kind::Running
            }
        };
        let group: Vec<usize> = self
            .order
            .iter()
            .copied()
            .filter(|&j| j != d.index && in_group(&self.items[j]))
            .collect();
        let slot = group.iter().filter(|&&j| left_of(self, j)).count();
        let before = self.screen_x();
        let mut order: Vec<usize> = self
            .order
            .iter()
            .copied()
            .filter(|&j| j != d.index)
            .collect();
        let at = match (group.get(slot), group.last()) {
            (Some(&next), _) => order.iter().position(|&j| j == next).unwrap_or(order.len()),
            (None, Some(&last)) => order
                .iter()
                .position(|&j| j == last)
                .map_or(order.len(), |p| p + 1),
            (None, None) => {
                // Empty group: right after the collections / before the separator.
                order
                    .iter()
                    .position(|&j| {
                        !matches!(
                            self.items[j].kind,
                            Kind::Launchpad | Kind::StartMenu | Kind::Collection
                        )
                    })
                    .unwrap_or(order.len())
            }
        };
        order.insert(at, d.index);
        if order != self.order {
            self.order = order;
            self.restore_positions(&before);
        }
    }

    fn finish_drag(&mut self, host: &mut dyn Host) {
        let Some(d) = self.drag.take() else { return };
        if let Some(g) = self.ghost.take() {
            host.destroy_surface(g);
        }
        let item = self.items[d.index].clone();
        let target = self
            .hit(d.at)
            .filter(|&j| j != d.index)
            .map(|j| &self.items[j]);
        let release_x = d.at.x - d.grab.x * m::DRAG_SCALE;
        let release_lift = (m::BASELINE
            - (d.at.y - d.grab.y * m::DRAG_SCALE + m::ICON * m::DRAG_SCALE))
            .clamp(-60.0, 600.0);
        let removed = if d.removing {
            true
        } else if let Some(t) =
            target.filter(|t| t.kind == Kind::Collection && item.kind == Kind::Pinned)
        {
            let id = t.path.to_string_lossy().into_owned();
            self.prefs.collect(&id, std::slice::from_ref(&item.path))
        } else {
            // Dropping an icon on the Recycle Bin removes it from the dock
            // and never touches the file (see DECISIONS.md).
            target.is_some_and(|t| t.recycle_bin) && item.kind != Kind::Running
        };
        if removed {
            self.remove_item(host, &item);
        } else {
            self.commit_order(&item);
        }
        self.order = (0..self.items.len()).collect();
        self.rebuild(host);
        if let Some(i) = self.items.iter().position(|x| x.key() == item.key()) {
            self.compute_layout();
            let mo = &mut self.motion[i];
            mo.offset
                .snap(release_x - (self.layout.bar_left + self.layout.x[i]));
            mo.offset.retarget(0.0);
            mo.lift.snap(release_lift);
            mo.lift.retarget(0.0);
        }
        self.kick(host);
    }

    pub(crate) fn remove_item(&mut self, host: &mut dyn Host, item: &Item) {
        match item.kind {
            Kind::Pinned => {
                self.prefs.unpin(&item.path);
            }
            Kind::Lume => self.prefs.lume_visible = false,
            Kind::StartMenu => self.prefs.show_start_menu = false,
            Kind::Running => {
                for &w in &item.windows {
                    host.apps().close(w);
                }
                return;
            }
            _ => return,
        }
        self.changed();
    }

    fn commit_order(&mut self, item: &Item) {
        let ordered: Vec<&Item> = self.order.iter().map(|&j| &self.items[j]).collect();
        match item.kind {
            Kind::Pinned | Kind::Lume => {
                let primary: Vec<Option<PathBuf>> = ordered
                    .iter()
                    .filter(|x| x.primary())
                    .map(|x| (x.kind == Kind::Pinned).then(|| x.path.clone()))
                    .collect();
                if self.prefs.set_primary_order(&primary) {
                    self.changed();
                }
            }
            Kind::Running => {
                let pos = ordered.iter().position(|x| x.key() == item.key());
                let sep = ordered
                    .iter()
                    .position(|x| x.is_separator() && x.path.as_os_str().is_empty());
                match (pos, sep) {
                    (Some(pos), Some(sep)) if pos < sep => {
                        let slot = ordered[..pos]
                            .iter()
                            .filter(|x| x.kind == Kind::Pinned)
                            .count();
                        if self.prefs.pin_at(&item.path, slot) {
                            self.changed();
                        }
                    }
                    _ => {
                        self.running_order = ordered
                            .iter()
                            .filter(|x| x.kind == Kind::Running)
                            .map(|x| path_key(&x.path))
                            .collect();
                    }
                }
            }
            _ => {}
        }
    }

    fn cancel(&mut self, host: &mut dyn Host) {
        self.hide_preview(host);
        self.press = None;
        if self.drag.take().is_some() {
            if let Some(g) = self.ghost.take() {
                host.destroy_surface(g);
            }
            let before = self.screen_x();
            self.order = (0..self.items.len()).collect();
            self.restore_positions(&before);
        }
        if self.stale {
            self.rebuild(host);
        }
        self.hover = false;
        self.pointer = None;
    }

    // ---- file drops -----------------------------------------------------

    fn drop_target(&self, p: Point, paths: &[PathBuf], mods: Modifiers) -> Option<DropTarget> {
        if paths.is_empty() {
            return None;
        }
        if let Some(i) = self.hit(p) {
            let item = &self.items[i];
            if item.recycle_bin {
                return Some(DropTarget::Recycle(i));
            }
            if item.kind == Kind::Collection {
                return Some(DropTarget::Collect(i));
            }
            let r = self.icon_rect(i);
            let zone = Rect::from_center(r.center(), Size::square(r.width() * m::OPEN_ZONE));
            let openable = item.opens_files && matches!(item.kind, Kind::Pinned | Kind::Running);
            let wants_open = mods.alt || !paths.iter().all(|p| is_launchable(p));
            if openable && zone.contains(p) && wants_open && !mods.shift {
                return Some(DropTarget::OpenWith(i));
            }
        }
        let plate = self.plate_rect();
        let zone = Rect::new(
            plate.x(),
            plate.y() - m::DROP_SLOP,
            plate.width(),
            plate.height() + 2.0 * m::DROP_SLOP,
        );
        zone.contains(p)
            .then(|| DropTarget::Pin(self.drop_slot(p.x)))
    }

    fn on_drop(&mut self, host: &mut dyn Host, event: &DropEvent) {
        match event {
            DropEvent::Over {
                position,
                paths,
                modifiers,
            } => {
                let p = self.frame.model(*position);
                self.pointer = Some(p);
                let target = self.drop_target(p, paths, *modifiers);
                let fd = self.file_drag.get_or_insert(FileDrag {
                    target: None,
                    count: paths.len(),
                    since: NEXT_FRAME,
                    sprung: false,
                });
                if fd.target != target {
                    *fd = FileDrag {
                        target,
                        count: paths.len(),
                        since: NEXT_FRAME,
                        sprung: false,
                    };
                }
                if let Some(DropTarget::Pin(slot)) = target {
                    if slot != self.gap_slot {
                        let before = self.screen_x();
                        self.gap_slot = slot;
                        self.restore_positions(&before);
                    }
                }
                let effect = match target {
                    Some(DropTarget::Recycle(_) | DropTarget::Collect(_)) => DropEffect::Move,
                    Some(DropTarget::OpenWith(_)) => DropEffect::Copy,
                    Some(DropTarget::Pin(_)) => DropEffect::Link,
                    None => DropEffect::None,
                };
                if let Some(s) = self.surface {
                    host.set_drop_effect(s, effect);
                }
            }
            DropEvent::Leave => {
                self.file_drag = None;
                self.pointer = None;
                self.hover = false;
            }
            DropEvent::Drop {
                position,
                paths,
                modifiers,
            } => {
                let p = self.frame.model(*position);
                let target = self.drop_target(p, paths, *modifiers);
                self.file_drag = None;
                self.gap.snap(0.0);
                self.dropped(host, p, target, paths);
            }
        }
    }

    fn dropped(
        &mut self,
        host: &mut dyn Host,
        p: Point,
        target: Option<DropTarget>,
        paths: &[PathBuf],
    ) {
        match target {
            Some(DropTarget::Recycle(i)) => {
                let image = paths
                    .first()
                    .and_then(|f| host.apps().icon(f, self.icon_px()));
                self.recycle = Some(RecycleFx {
                    bin: path_key(&self.items[i].path),
                    release: p,
                    image,
                    multiple: paths.len() > 1,
                    started: None,
                });
                host.recycle(paths);
            }
            Some(DropTarget::Collect(i)) => {
                let id = self.items[i].path.to_string_lossy().into_owned();
                if self.prefs.collect(&id, paths) {
                    self.changed();
                    self.rebuild(host);
                }
            }
            Some(DropTarget::OpenWith(i)) => {
                self.requests.push(DockRequest::HideOverlays);
                let target = self.items[i].path.clone();
                let _ = host.apps().launch(&target, paths);
            }
            Some(DropTarget::Pin(slot)) => {
                let mut changed = false;
                for (n, path) in paths.iter().enumerate() {
                    changed |= self.prefs.pin_at(path, slot + n);
                }
                if changed {
                    self.changed();
                    self.rebuild(host);
                }
            }
            None => {}
        }
    }

    /// Hovering files over a running app for a moment brings it forward.
    fn spring_load(&mut self, host: &mut dyn Host) {
        let Some(fd) = &mut self.file_drag else {
            return;
        };
        let Some(DropTarget::OpenWith(i)) = fd.target else {
            return;
        };
        if fd.sprung || fd.since.is_nan() || self.now - fd.since < m::SPRING_LOAD {
            return;
        }
        fd.sprung = true;
        if let Some(&w) = self.items.get(i).and_then(|item| item.windows.first()) {
            let _ = host.apps().focus(w);
        }
    }

    pub(crate) fn drop_state(&self) -> (Option<DropTarget>, usize) {
        self.file_drag
            .as_ref()
            .map_or((None, 0), |fd| (fd.target, fd.count))
    }

    /// Physical pixel size to request app icons at.
    pub(crate) fn icon_px(&self) -> u32 {
        ((m::ICON * m::MAX_SCALE * self.frame.zoom * self.monitor_scale).ceil() as u32)
            .clamp(128, 256)
    }
}

impl App for Dock {
    fn start(&mut self, host: &mut dyn Host) {
        self.motion_pref = host.motion();
        self.rebuild(host);
        self.place(host);
        self.compute_layout();
        self.sample_backdrop(host);
        self.started = true;
        self.present(host);
    }

    fn event(&mut self, host: &mut dyn Host, event: &Event) {
        match event {
            Event::Pointer {
                surface,
                position,
                event,
                modifiers,
            } if Some(*surface) == self.surface => {
                self.on_pointer(host, *position, *event, *modifiers);
                self.kick(host);
            }
            Event::Pointer {
                surface,
                position,
                event,
                ..
            } if Some(*surface) == self.gallery.surface() => {
                self.preview_pointer(host, *position, *event);
            }
            Event::Timer(id) if self.gallery.owns(*id) => self.preview_timer(host, *id),
            Event::Timer(id) if self.summon_hide_timer == Some(*id) => {
                self.summon_hide_timer = None;
                if self.summoned && !self.menu_open && self.drag.is_none() && !self.preview_open() {
                    let over_dock = host.cursor().is_some_and(|c| {
                        let pad = 6.0;
                        let b = self.frame.bounds;
                        let near_dock = Rect::new(
                            b.x() - pad,
                            b.y() - pad,
                            b.width() + 2.0 * pad,
                            b.height() + 2.0 * pad,
                        )
                        .contains(c);
                        let near_edge = self.monitor.as_ref().is_some_and(|m| match self.frame.edge {
                            Edge::Bottom => c.y >= m.bounds.bottom() - 4.0,
                            Edge::Top => c.y <= m.bounds.y() + 4.0,
                            Edge::Left => c.x <= m.bounds.x() + 4.0,
                            Edge::Right => c.x >= m.bounds.right() - 4.0,
                        });
                        near_dock || near_edge
                    });
                    if over_dock {
                        self.arm_summon_hide(host, SUMMON_LEAVE_DELAY);
                    } else {
                        self.requests.push(DockRequest::EndSummon);
                    }
                }
            }
            Event::Drop { surface, event } if Some(*surface) == self.surface => {
                self.on_drop(host, event);
                self.kick(host);
            }
            Event::Frame { time } => self.tick(host, *time),
            Event::AppsChanged => {
                self.rebuild(host);
                self.refresh_preview(host);
                self.kick(host);
            }
            Event::MonitorsChanged => {
                self.hide_preview(host);
                self.place(host);
                self.sample_backdrop(host);
                self.kick(host);
            }
            Event::SystemSettingsChanged => {
                self.motion_pref = host.motion();
                self.kick(host);
            }
            Event::BackdropChanged => {
                self.sample_backdrop(host);
                self.kick(host);
            }
            Event::Fullscreen { monitor, active }
                if self.monitor.as_ref().is_some_and(|mon| mon.id == *monitor) =>
            {
                self.fullscreen = *active;
                self.update_visibility(host);
                self.sync_work_area(host);
            }
            Event::Exit => {
                if let Some(monitor) = &self.monitor {
                    host.reserve_work_area(monitor.id, None);
                }
            }
            Event::Menu { token, item } if *token == crate::menu::TOKEN && self.menu_open => {
                self.menu_open = false;
                if let Some(id) = item {
                    self.command(host, *id);
                }
                self.menu_target = None;
                self.kick(host);
            }
            Event::Recycled { ok } => {
                match (&mut self.recycle, ok) {
                    (Some(fx), true) => fx.started = Some(NEXT_FRAME),
                    _ => self.recycle = None,
                }
                self.kick(host);
            }
            _ => {}
        }
    }
}

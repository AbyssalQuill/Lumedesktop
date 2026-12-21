//! What every desktop widget shares, so each widget crate keeps only its
//! own drawing and settings:
//!
//! - [`place`]: the original saved positions in physical screen pixels;
//!   converting them, and keeping a widget reachable when screens change.
//! - [`snap`]: the original's snapping between widgets and to the work
//!   area (`core/widget/snap_geometry.h`).
//! - [`frame`]: dragging and resizing one widget, its resize cursors and
//!   snap guides.
//! - [`board`]: where the widgets are, so one can snap to another and
//!   light its edge.
//! - [`menu`]: the right-click items they have in common.
//! - [`look`]: materials and corner radii.
//! - [`instances`]: copies added with 新建 and their files.
//! - [`panel`]: one-panel widgets (countdown, tomato timer) around a
//!   [`panel::Content`].

pub mod board;
pub mod frame;
pub mod instances;
pub mod look;
pub mod menu;
pub mod panel;
pub mod place;
pub mod snap;

pub use board::Board;
pub use frame::{Frame, Options, Outcome, Resize};
pub use look::WidgetMaterial;

/// Sides of a widget, as bits (the original's `widget_snap` flags).
pub mod edges {
    pub const LEFT: u8 = 1;
    pub const RIGHT: u8 = 2;
    pub const TOP: u8 = 4;
    pub const BOTTOM: u8 = 8;
}

/// The weather as other widgets show it (the calendar's 样式四 line):
/// the weather widget's reading, rounded (`dynamic_island::Weather`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Weather {
    pub city: String,
    pub condition: String,
    pub temperature: i32,
    /// Today's low and high, when known.
    pub range: Option<(i32, i32)>,
    /// WMO weather code, for the glyph.
    pub code: u16,
    pub day: bool,
    /// The latest update failed (what is shown may be older).
    pub failed: bool,
}

/// What a widget asks of the shell.
#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    /// 新建: another widget of this kind.
    Create,
    /// 打开设置: the settings page, at this widget.
    OpenSettings,
    /// 关闭组件: this one is off; the shell may drop it.
    Closed,
    /// Shared data changed (the to-do list): the others redraw.
    DataChanged,
    /// The weather this widget shows changed (`None`: it shows none now);
    /// the shell puts it on the board for the others.
    Weather(Option<Weather>),
    /// Open the to-do editor on this task (`None`: a new one on `day`).
    EditTodo {
        task: Option<String>,
        day: lume_calendar::Date,
        /// The asking widget's bounds, screen DIPs: the editor opens
        /// over it. A panel fills this in for its content.
        near: lume_geometry::Rect,
    },
}

/// One desktop widget, as the shell drives it: events in, requests out.
/// Every widget gets the shared [`Board`] so drags can snap to the others.
pub trait Widget: std::fmt::Debug {
    /// Its key on the board.
    fn key(&self) -> u32;
    fn event(
        &mut self,
        host: &mut dyn lume_platform::Host,
        board: &mut Board,
        event: &lume_platform::Event,
    );
    /// Draws again (another widget lit or cleared an edge on it).
    fn redraw(&mut self, host: &mut dyn lume_platform::Host, board: &Board);
    fn take_requests(&mut self) -> Vec<Request>;
}

/// Editable summary of a widget for the settings window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WidgetInfo {
    pub material: WidgetMaterial,
    pub locked: bool,
    pub styles: &'static [&'static str],
    pub style_index: usize,
    pub can_create: bool,
    pub extra_label: Option<&'static str>,
    pub extra_value: Option<i32>,
    pub extra_unit: &'static str,
}

impl Default for WidgetInfo {
    fn default() -> Self {
        Self {
            material: WidgetMaterial::None,
            locked: false,
            styles: &[],
            style_index: 0,
            can_create: false,
            extra_label: None,
            extra_value: None,
            extra_unit: "",
        }
    }
}

/// A widget the shell can keep several of (`instances`): opened from its
/// file, or started fresh (on, at its defaults) in a new slot.
pub trait Instance: Widget + Sized {
    /// The widget saved at `path` (defaults when there is no file).
    fn open(key: u32, path: &std::path::Path) -> Self;
    /// A new widget at its defaults, switched on, saved at `path`.
    fn fresh(key: u32, path: &std::path::Path) -> Self;
    fn is_on(&self) -> bool;
    /// Shows or hides it, and saves that.
    fn switch(&mut self, host: &mut dyn lume_platform::Host, board: &mut Board, on: bool);
    /// Shows it if it is on. Called once, after `open` or `fresh`.
    fn start(&mut self, host: &mut dyn lume_platform::Host, board: &mut Board);
    /// Current editable settings snapshot.
    fn info(&self) -> WidgetInfo {
        WidgetInfo::default()
    }
    /// Sets the widget's backdrop material and redraws.
    fn set_material(
        &mut self,
        _host: &mut dyn lume_platform::Host,
        _board: &mut Board,
        _material: WidgetMaterial,
    ) {
    }
    /// Locks or unlocks dragging/resizing.
    fn set_locked(&mut self, _locked: bool) {}
    /// Switches the widget's style/theme by index.
    fn set_style_index(
        &mut self,
        _host: &mut dyn lume_platform::Host,
        _board: &mut Board,
        _index: usize,
    ) {
    }
    /// Adjusts the widget's optional numeric setting (scale %, focus minutes, etc.).
    fn adjust_extra(
        &mut self,
        _host: &mut dyn lume_platform::Host,
        _board: &mut Board,
        _delta: i32,
    ) {
    }
}

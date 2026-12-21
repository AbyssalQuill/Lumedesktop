//! The platform contract.
//!
//! Features (dock, island, widgets…) are written against the traits in this
//! crate and never call the OS directly. `lume-platform-windows` implements
//! them with Win32 and Direct2D; [`headless`] implements them in memory for
//! tests and previews.
//!
//! Lume targets Windows only. The abstraction exists to keep features
//! testable and free of `unsafe`, not to port to other systems.
//!
//! Threading: everything here runs on one UI thread. Backends deliver
//! [`Event`]s from their message loop. Slow work (shell COM, icon
//! extraction, window enumeration) runs on backend worker threads and shows
//! up as cached data plus a change event, so no call here may block.

pub mod desktop_icons;
pub mod display_id;
pub mod headless;
pub mod media;
pub mod net;
pub mod performance;
pub mod system;
pub mod taskbar;
pub mod time;
pub mod wallpaper;

pub use media::{Media, MediaCommand, Notice, NoticeAccess, NoticeSource, Notices, NowPlaying};

pub use system::{
    Choice, Device, HotspotBlock, JoinStatus, Network, SettingsPage, Switch, System, SystemChange,
    SystemDetail, SystemState,
};
pub use taskbar::Taskbar;
pub use time::{LocalTime, ZoneRules, ZoneSwitch};
pub use wallpaper::{WallpaperKind, WallpaperSpec, WallpaperStatus, Wallpapers};

use std::path::{Path, PathBuf};

use lume_geometry::{Edge, Point, Rect, Scale, Size};
use lume_motion::Motion;
use lume_scene::{ImageId, Scene};

// ---- displays and surfaces ------------------------------------------------

/// Identifies a monitor for as long as it stays connected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MonitorId(pub u64);

#[derive(Debug, Clone, PartialEq)]
pub struct Monitor {
    pub id: MonitorId,
    /// Stable across reconnects and renumbering; stored in settings. The
    /// original's id in decimal ([`display_id`]).
    pub identity: String,
    /// Full bounds in virtual-desktop logical pixels.
    pub bounds: Rect,
    /// Bounds minus the taskbar and other app bars.
    pub work_area: Rect,
    pub scale: Scale,
    pub primary: bool,
}

/// Identifies a surface created by [`Host::create_surface`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SurfaceId(pub u32);

/// Where a surface sits in the z-order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Layer {
    /// Wallpaper level (video wallpaper host).
    Wallpaper,
    /// Just under the lowest normal app window and above the desktop, so
    /// windows cover it and fullscreen apps hide it (dock, widgets).
    Desktop,
    /// Topmost (summoned dock, island, popups, drag ghosts).
    Overlay,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceSpec {
    /// For diagnostics only.
    pub name: &'static str,
    pub layer: Layer,
    /// Position and size in virtual-desktop logical pixels.
    pub bounds: Rect,
    /// Takes pointer input inside its hit region. `false` clicks through.
    pub input: bool,
    /// Accepts files dragged from Explorer.
    pub accepts_drops: bool,
    /// Can take keyboard focus ([`Host::focus`]). Other surfaces never
    /// activate, so clicking them leaves the focused app focused.
    pub keyboard: bool,
}

// ---- input ----------------------------------------------------------------

/// Pointer shapes a surface can ask for ([`Host::set_cursor`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Cursor {
    #[default]
    Arrow,
    /// Resizing up or down.
    ResizeNs,
    /// Resizing left or right.
    ResizeEw,
    /// Resizing toward the top-left or bottom-right corner.
    ResizeNwse,
    /// Resizing toward the top-right or bottom-left corner.
    ResizeNesw,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Button {
    Primary,
    Secondary,
    Middle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub win: bool,
}

/// Pointer input on a surface. Between `Down` and `Up` the backend captures
/// the pointer, so `Move`s keep arriving outside the surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PointerEvent {
    Move,
    Down(Button),
    Up(Button),
    /// The pointer left the hit region.
    Leave,
    /// The gesture was cancelled (Esc during a drag, capture lost).
    Cancel,
    /// Wheel or touchpad scroll, in lines.
    Scroll {
        dx: f32,
        dy: f32,
    },
}

/// A key, as far as features care. Text arrives separately as
/// [`Event::Text`], already through the keyboard layout and the IME.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    Escape,
    Enter,
    Tab,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    /// A letter or digit key (upper case), for shortcuts such as Ctrl+A.
    Char(char),
    /// Any other key, as a Windows virtual-key code.
    Other(u32),
}

#[derive(Debug, Clone, PartialEq)]
pub enum DropEvent {
    /// Files are being dragged over `position`. Answer with
    /// [`Host::set_drop_effect`].
    Over {
        position: Point,
        paths: Vec<PathBuf>,
        modifiers: Modifiers,
    },
    Leave,
    Drop {
        position: Point,
        paths: Vec<PathBuf>,
        modifiers: Modifiers,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DropEffect {
    None,
    Copy,
    Move,
    Link,
}

/// Something the user or the system did.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// `position` is in scene units of the surface (see [`Scene::scale`]).
    Pointer {
        surface: SurfaceId,
        position: Point,
        event: PointerEvent,
        modifiers: Modifiers,
    },
    Drop {
        surface: SurfaceId,
        event: DropEvent,
    },
    /// A key went down (or repeated) on the focused surface. Not sent while
    /// an IME composition is open: the IME owns the keys then.
    Key {
        surface: SurfaceId,
        key: Key,
        modifiers: Modifiers,
    },
    /// Text typed on the focused surface (one character, or an IME result).
    Text {
        surface: SurfaceId,
        text: String,
    },
    /// The IME's text still being composed; `caret` is a char index into
    /// it. An empty `text` ends the composition (a [`Event::Text`] with the
    /// result follows when it was committed).
    Composition {
        surface: SurfaceId,
        text: String,
        caret: usize,
    },
    /// The surface gained or lost keyboard focus (another program was
    /// activated, or the user clicked elsewhere).
    Focus {
        surface: SurfaceId,
        focused: bool,
    },
    /// A refresh of the display the requesting surface is on. Only delivered
    /// after [`Host::request_frame`]. `time` is in seconds.
    Frame {
        time: f64,
    },
    MonitorsChanged,
    /// The program list, a shortcut description or an icon changed.
    AppsChanged,
    /// Theme, animation or accessibility settings changed; re-read them.
    SystemSettingsChanged,
    /// What is behind Lume's surfaces changed (wallpaper, Win+D); re-sample
    /// [`Host::backdrop_luminance`].
    BackdropChanged,
    /// Input anywhere, while [`desktop_icons::DesktopIcons::watch`] is on.
    DesktopInput(desktop_icons::DesktopInput),
    /// A fullscreen app or game covers `monitor` (or stopped covering it).
    Fullscreen {
        monitor: MonitorId,
        active: bool,
    },
    Hotkey(HotkeyId),
    /// A [`Host::set_timer`] timer ran out.
    Timer(TimerId),
    /// While [`Host::watch_outside_clicks`] is on: a mouse button went down
    /// somewhere that is not a Lume window or one of its menus.
    OutsideClick,
    /// The choice from [`Host::show_menu`] with the same token; `None` means
    /// the menu was dismissed.
    Menu {
        token: u32,
        item: Option<u32>,
    },
    /// The files or folders chosen in [`Host::pick_files`] with the same
    /// token; empty when the dialog was cancelled.
    Picked {
        token: u32,
        paths: Vec<PathBuf>,
    },
    /// A [`System`] read finished.
    SystemChanged,
    /// The pointer was pushed against the watched edge of `monitor`
    /// ([`Host::watch_screen_edge`]).
    EdgeTouched {
        monitor: MonitorId,
    },
    /// A [`Host::drag_out`] drag ended; `dropped` when something took it.
    DraggedOut {
        token: u32,
        dropped: bool,
    },
    /// The media session or what it plays changed ([`Host::media`]).
    MediaChanged,
    /// Notices are waiting in [`Notices::take`].
    NoticesArrived,
    /// A wallpaper's [`WallpaperStatus`] changed.
    WallpaperChanged,
    /// The system clock or time zone changed.
    TimeChanged,
    /// Lume's notification-area icon was double-clicked.
    AppIconOpened,
    /// A [`Host::recycle`] call finished.
    Recycled {
        ok: bool,
    },
    /// The session is ending; save and release everything.
    Exit,
}

// ---- programs -------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowId(pub u64);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppWindow {
    pub id: WindowId,
    pub title: String,
    pub minimized: bool,
}

/// The dock icon a window pours into or out of, with the genie (D42).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Genie {
    /// The icon, screen DIPs.
    pub icon: Rect,
    /// The dock's edge: the window pours toward it.
    pub edge: Edge,
    pub seconds: f32,
}

/// A running program with taskbar windows, grouped by executable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    /// Executable path (for packaged apps, the hosted app's executable).
    pub exe: PathBuf,
    /// File description, product name or file name.
    pub name: String,
    /// Front to back. Includes windows hidden to the notification area, so
    /// clicking a pinned app finds a running instance instead of starting a
    /// second one.
    pub windows: Vec<AppWindow>,
    /// One of `windows` is the foreground window.
    pub foreground: bool,
}

/// What the shell knows about a launch target (a shortcut, an executable, a
/// packaged app or a shell location).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetInfo {
    pub name: String,
    /// The executable a shortcut points to, when it has one.
    pub exe: Option<PathBuf>,
    /// The target is the Recycle Bin or a shortcut to it.
    pub recycle_bin: bool,
    /// The target itself may be moved to the Recycle Bin (a real local file,
    /// not a system location).
    pub recyclable: bool,
    /// The target can open files passed to it.
    pub opens_files: bool,
}

/// Starting, finding and controlling programs. Everything here answers from
/// caches the backend keeps current off the UI thread.
pub trait Apps {
    /// Programs in first-seen order.
    fn programs(&self) -> Vec<Program>;
    /// `None` until the backend has resolved it ([`Event::AppsChanged`]).
    fn describe(&self, target: &Path) -> Option<TargetInfo>;
    /// The target's icon at `px` physical pixels; `None` until loaded.
    fn icon(&mut self, target: &Path, px: u32) -> Option<ImageId>;
    /// Starts the target, with `files` as arguments, in its own folder.
    fn launch(&mut self, target: &Path, files: &[PathBuf]) -> Result<(), PlatformError>;
    /// Restores and focuses the window, falling back through every method
    /// Windows allows (elevated and hung windows included).
    fn focus(&mut self, window: WindowId) -> Result<(), PlatformError>;
    fn minimize(&mut self, window: WindowId);
    /// Asks the window to close.
    fn close(&mut self, window: WindowId);
    /// The window's current outer size, in any unit (callers use the aspect
    /// ratio to fit a [`lume_scene::Op::Thumbnail`]). `None` if it is gone.
    fn window_size(&self, window: WindowId) -> Option<Size>;
    /// The files and folders on the desktop (the user's and the public
    /// one), hidden and system files left out, in no particular order.
    /// Empty until the first scan ([`Event::AppsChanged`]).
    fn desktop_items(&self) -> Vec<DesktopItem>;
    /// Rescans the desktop in the background; [`Event::AppsChanged`]
    /// follows if anything changed.
    fn refresh_desktop(&mut self);
    /// Opens the folder holding `path` in Explorer with it selected.
    fn reveal(&mut self, path: &Path);
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DesktopItem {
    pub path: PathBuf,
    pub folder: bool,
}

// ---- menus, hotkeys, shell ------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuItem {
    Action {
        id: u32,
        label: String,
        checked: bool,
    },
    Submenu {
        label: String,
        items: Vec<MenuItem>,
    },
    Separator,
}

/// A context menu. With `shell_item`, Explorer's own menu for that path is
/// shown and `items` follow it after a separator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Menu {
    pub shell_item: Option<PathBuf>,
    pub items: Vec<MenuItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HotkeyId(pub u32);

/// A one-shot timer from [`Host::set_timer`]; unique for the process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TimerId(pub u32);

/// A keyboard shortcut, for example Win+Insert.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Hotkey {
    pub modifiers: Modifiers,
    /// Virtual-key code.
    pub key: u32,
}

/// A background app currently living in the notification area (hidden main window).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayApp {
    pub name: String,
    pub exe: PathBuf,
}

/// Explorer features Lume opens but does not draw.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ShellCommand {
    /// The Start menu (the Win key).
    StartMenu,
    /// The Start button's context menu (Win+X).
    StartContextMenu,
    /// The notification area's overflow flyout, placed next to `anchor`
    /// (virtual-desktop logical pixels) on the side facing `toward`.
    TrayOverflow { anchor: Rect, toward: Side },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    Above,
    Below,
    Left,
    Right,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlatformError {
    NotFound,
    Denied,
    Unsupported(&'static str),
    Os { code: i32, context: &'static str },
}

impl std::fmt::Display for PlatformError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound => f.write_str("not found"),
            Self::Denied => f.write_str("access denied"),
            Self::Unsupported(what) => write!(f, "unsupported: {what}"),
            Self::Os { code, context } => write!(f, "{context} failed (0x{code:08x})"),
        }
    }
}

impl std::error::Error for PlatformError {}

// ---- the host -------------------------------------------------------------

/// Everything a feature may ask of the system. One `Host` per process.
pub trait Host {
    fn monitors(&self) -> Vec<Monitor>;
    /// The system "show animations" setting.
    fn motion(&self) -> Motion;

    fn create_surface(&mut self, spec: SurfaceSpec) -> Result<SurfaceId, PlatformError>;
    fn destroy_surface(&mut self, id: SurfaceId);
    fn set_bounds(&mut self, id: SurfaceId, bounds: Rect);
    fn set_layer(&mut self, id: SurfaceId, layer: Layer);
    /// Input is taken only inside these rects (scene units); the rest clicks
    /// through.
    fn set_hit_region(&mut self, id: SurfaceId, region: &[Rect]);
    fn set_visible(&mut self, id: SurfaceId, visible: bool);
    /// Replaces the surface's content. Backends skip a scene equal to the
    /// last one presented.
    fn present(&mut self, id: SurfaceId, scene: &Scene);
    fn set_drop_effect(&mut self, id: SurfaceId, effect: DropEffect);

    /// Asks for one [`Event::Frame`] at the next refresh of `surface`'s
    /// display. Features ask only while something moves, so an idle shell
    /// draws nothing and wakes for nothing.
    fn request_frame(&mut self, surface: SurfaceId);

    /// Width of `text` in DIPs at `size`, in the UI font.
    fn measure_text(&self, text: &str, size: f32) -> f32;
    /// How `text` sets in `style`: its box and where its glyphs reach.
    fn text_ink(&self, text: &str, style: &lume_scene::TextStyle) -> lume_scene::TextInk;
    /// The pointer's shape over `surface` until it changes again.
    fn set_cursor(&mut self, surface: SurfaceId, cursor: Cursor);
    /// The system's information sound (a timer ran out).
    fn chime(&mut self);
    /// The wall-clock time in the user's time zone.
    fn local_time(&self) -> LocalTime;
    /// The first city the system names for its time zone ("北京"), if any.
    fn zone_city(&self) -> Option<String>;
    /// The user's time zone's rules for `year` (1–9999), as the system
    /// keeps them; `None` when it cannot tell.
    fn zone_rules(&self, year: i32) -> Option<ZoneRules>;
    /// Milliseconds since 1970-01-01 UTC (saved timestamps, as the
    /// original's to-do data).
    fn epoch_millis(&self) -> i64;
    /// The latest load reading (CPU, memory, GPU, network). Asking keeps
    /// the backend sampling about once a second in the background; it
    /// stops a few seconds after the last ask. `None` until the first
    /// reading, or when reading failed.
    fn performance(&mut self) -> Option<performance::Snapshot>;
    /// The network and the computer's position, for a worker thread
    /// (`None`: no network here).
    fn net(&self) -> Option<std::sync::Arc<dyn net::Net>>;
    /// Average luminance (0 black … 1 white) of what is behind `rect`
    /// (virtual-desktop logical pixels), ignoring Lume's own surfaces.
    fn backdrop_luminance(&self, rect: Rect) -> Option<f32>;

    /// Fires [`Event::Timer`] once, about `seconds` from now. Use timers
    /// for waits (hover delays, grace periods) so nothing ticks while idle.
    fn set_timer(&mut self, seconds: f64) -> TimerId;
    /// Stops a timer that has not fired; unknown ids are ignored.
    fn cancel_timer(&mut self, id: TimerId);

    /// The pointer position in virtual-desktop logical pixels.
    fn cursor(&self) -> Option<Point>;

    /// Activates a [`SurfaceSpec::keyboard`] surface and gives it keyboard
    /// focus. Windows allows this right after the user's own input (a
    /// click on the dock, a hotkey), which is when features ask.
    fn focus(&mut self, id: SurfaceId);

    /// Minimizes `window` into its dock icon with the genie, drawn by the
    /// compositor from the live window; where it can't be drawn (a hung or
    /// protected window), as [`Apps::minimize`].
    fn minimize_into(&mut self, window: WindowId, genie: Genie);
    /// Restores a minimized `window` out of its dock icon and focuses it;
    /// a window that isn't minimized is just focused ([`Apps::focus`]).
    fn restore_from(&mut self, window: WindowId, genie: Genie) -> Result<(), PlatformError>;
    /// Turns the IME on for the focused surface, with its candidate list
    /// next to `caret` (scene units), or off with `None`.
    fn set_text_input(&mut self, id: SurfaceId, caret: Option<Rect>);
    /// How long the text caret stays on or off; `None` when it should not
    /// blink (the system setting).
    fn caret_blink(&self) -> Option<f64>;
    fn clipboard_text(&self) -> Option<String>;
    fn set_clipboard_text(&mut self, text: &str);

    fn register_hotkey(&mut self, hotkey: Hotkey) -> Result<HotkeyId, PlatformError>;
    fn unregister_hotkey(&mut self, id: HotkeyId);
    /// Starts or stops [`Event::OutsideClick`] (a summoned dock closes on a
    /// click elsewhere). Off by default; costs a system-wide mouse hook
    /// while on, so features turn it on only for as long as they need it.
    /// Counted: every `true` needs its own `false`, so a summoned dock and
    /// a calendar's month picker can watch at once.
    fn watch_outside_clicks(&mut self, on: bool);
    /// While `Some`, posts [`Event::EdgeTouched`] each time the pointer is
    /// pushed against that edge of a monitor, with no button held and not
    /// over the taskbar. Where the taskbar holds that edge, a thin band
    /// just inside the work area counts, after a short rest, so the
    /// taskbar keeps every pixel of its own. Watching costs nothing on
    /// other moves (`dock_summon_edge.h`).
    fn watch_screen_edge(&mut self, edge: Option<Edge>);

    /// Opens a context menu at `at` (scene units of `surface`). The choice
    /// arrives as [`Event::Menu`] with the same `token`.
    fn show_menu(&mut self, surface: SurfaceId, at: Point, menu: &Menu, token: u32);
    /// Puts Lume's own icon in the notification area, tip "Lume". A right
    /// click opens `menu` at the pointer, answered as [`Event::Menu`] with
    /// `token`; a double click sends [`Event::AppIconOpened`]. Calling again
    /// replaces the menu; the icon stays until the process ends.
    fn show_app_icon(&mut self, menu: &Menu, token: u32);
    fn shell(&mut self, command: ShellCommand);
    /// Asks the user for files (or folders) with the system's open dialog,
    /// owned by `surface`. The answer arrives as [`Event::Picked`].
    fn pick_files(&mut self, surface: SurfaceId, folders: bool, title: &str, token: u32);
    /// Starts a system drag of `paths` from `surface`, as if from Explorer:
    /// the dock, folders, the desktop and other programs can take them,
    /// as a copy or a shortcut, never a move. The outcome arrives as
    /// [`Event::DraggedOut`].
    fn drag_out(&mut self, surface: SurfaceId, paths: &[PathBuf], token: u32);

    fn apps(&mut self) -> &mut dyn Apps;
    /// The system media session.
    fn media(&mut self) -> &mut dyn Media;
    /// Other programs' notifications.
    fn notices(&mut self) -> &mut dyn Notices;
    /// Wallpapers behind the desktop icons.
    fn wallpapers(&mut self) -> &mut dyn Wallpapers;
    /// The Windows taskbar.
    fn taskbar(&mut self) -> &mut dyn Taskbar;
    /// Explorer's desktop icons.
    fn desktop_icons(&mut self) -> &mut dyn desktop_icons::DesktopIcons;
    /// Seconds on the clock that [`Event::Frame`] uses.
    fn now(&self) -> f64;
    /// Radios, sound, brightness and the rest of the control center's.
    fn system(&mut self) -> &mut dyn System;
    /// Moves paths to the Recycle Bin in the background; the outcome arrives
    /// as [`Event::Recycled`].
    fn recycle(&mut self, paths: &[PathBuf]);

    /// Reserves or releases a screen-edge work area (Win32 `AppBar`) on `monitor`
    /// so maximized windows stop at the dock instead of going behind it.
    fn reserve_work_area(&mut self, _monitor: MonitorId, _edge: Option<(Edge, f32)>) {}
    /// Work area used to anchor the dock itself (restoring any band Lume's own
    /// `AppBar` subtracted, avoiding recursive upward drift).
    fn dock_work_area(&self, _monitor: MonitorId) -> Option<Rect> {
        None
    }
    /// Background desktop apps with hidden main windows (e.g. tray-resident apps).
    fn tray_apps(&self) -> Vec<TrayApp> {
        Vec::new()
    }
    /// Raises a tray-resident app by its executable path.
    fn activate_tray_app(&mut self, _exe: &Path) {}

    /// Ends the process after the current event ([`Event::Exit`] follows).
    fn quit(&mut self);
}

/// A feature or the whole shell, driven by a platform backend.
pub trait App {
    /// Called once, after the backend is ready and before any event.
    fn start(&mut self, host: &mut dyn Host);
    fn event(&mut self, host: &mut dyn Host, event: &Event);
}

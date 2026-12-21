//! Explorer's desktop icons, for 图标隐藏 (`platform/windows/desktop_icons`):
//! whether they show, showing or hiding them, and input anywhere while
//! the feature listens (a double-click on the bare desktop toggles them;
//! any input brings back icons hidden for idleness).

use lume_geometry::Point;

/// Input seen anywhere while [`DesktopIcons::watch`] is on, as
/// [`crate::Event::DesktopInput`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DesktopInput {
    /// The left button went down at `at` (physical pixels): `desktop` is
    /// the desktop it is the bare background of, if any; `time` the
    /// system's milliseconds for the press.
    Press {
        at: Point,
        desktop: Option<u64>,
        time: u32,
    },
    /// Another button, a wheel or a key (only while `all` is on).
    Other,
    /// The pointer moved to `at` (only while `all` is on).
    Moved { at: Point },
}

pub trait DesktopIcons {
    /// Whether the icons show; `None` while no desktop is found.
    fn visible(&self) -> Option<bool>;
    /// Shows or hides the icons on every desktop; `true` once Explorer did.
    fn set_visible(&mut self, visible: bool) -> bool;
    /// Listens to input anywhere: presses, and with `all` every key, wheel
    /// and move too.
    fn watch(&mut self, on: bool, all: bool);
    /// Milliseconds since the last keyboard or mouse input.
    fn idle(&self) -> Option<u32>;
    /// A fullscreen app, a presentation, or nobody at the screen.
    fn busy(&self) -> bool;
    /// The system's double-click time (ms) and the half-size of the
    /// rectangle a second press must fall in (physical pixels).
    fn double_click(&self) -> (u32, f32, f32);
}

/// Icons in memory, for tests.
#[derive(Debug, Clone, PartialEq)]
pub struct HeadlessDesktopIcons {
    pub visible: Option<bool>,
    pub watching: Option<bool>,
    pub idle: Option<u32>,
    pub busy: bool,
}

impl Default for HeadlessDesktopIcons {
    fn default() -> Self {
        Self {
            visible: Some(true),
            watching: None,
            idle: Some(0),
            busy: false,
        }
    }
}

impl DesktopIcons for HeadlessDesktopIcons {
    fn visible(&self) -> Option<bool> {
        self.visible
    }

    fn set_visible(&mut self, visible: bool) -> bool {
        if self.visible.is_none() {
            return false;
        }
        self.visible = Some(visible);
        true
    }

    fn watch(&mut self, on: bool, all: bool) {
        self.watching = on.then_some(all);
    }

    fn idle(&self) -> Option<u32> {
        self.idle
    }

    fn busy(&self) -> bool {
        self.busy
    }

    fn double_click(&self) -> (u32, f32, f32) {
        (500, 2.0, 2.0)
    }
}

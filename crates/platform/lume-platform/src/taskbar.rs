//! The Windows taskbar, for docks that replace it (D52).

pub trait Taskbar {
    /// Whether the system's auto-hide setting is on.
    fn auto_hide(&self) -> bool;
    fn set_auto_hide(&mut self, on: bool);
    /// Hides every taskbar window outright (or shows them again).
    fn set_hidden(&mut self, hidden: bool);
    /// Makes the taskbars see-through (or puts their look back). `false`
    /// when this Windows build cannot (Windows 11's taskbar draws itself).
    fn set_transparent(&mut self, on: bool) -> bool;
}

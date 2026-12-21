//! The control center: Wi-Fi, Bluetooth, the mobile hotspot, airplane
//! mode, volume, brightness and the audio output and display pickers, in a
//! glass panel next to the dock's item, with list pages for Wi-Fi networks
//! and Bluetooth devices. Ported from the original's native panel
//! (`control_center_window.cpp`, 372 × 380 DIPs); the system calls are the
//! platform's ([`lume_platform::System`]).
//!
//! * [`ControlCenter`]: state, input and the open spring
//!   (`control_center`).
//! * `draw`: the panel in the original's coordinates.

mod control_center;
mod draw;

pub use control_center::{
    Anchor, ControlCenter, ControlCenterConfig, Level, MARGIN, Page, PickerKind, SIZE, Tile,
};

#[cfg(test)]
mod tests;

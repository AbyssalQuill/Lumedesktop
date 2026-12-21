//! The computer's own switches and levels, for the control center: radios,
//! the hotspot, sound, brightness, battery, Wi-Fi networks and Bluetooth
//! devices (`control_center/system_controls.h`, `network_controls.h`).
//!
//! Every read is slow on some machine (`DDC/CI`, `WinRT` radios, a Bluetooth
//! enumeration that took 30 s, #41 #72), so the backend reads in the
//! background only while someone is looking ([`System::watch`]) and answers
//! from its last read; [`crate::Event::SystemChanged`] says a read finished.

/// A choice in a picker: an audio output or a display.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Choice {
    pub id: String,
    pub name: String,
}

/// A switch this computer may not have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Switch {
    pub available: bool,
    pub on: bool,
}

/// Why the hotspot can't be turned on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotspotBlock {
    NoNetwork,
    Policy,
    Hardware,
}

/// A Wi-Fi network in range, strongest first, one per name.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Network {
    pub ssid: String,
    /// 0–100.
    pub signal: u8,
    pub secured: bool,
    /// A saved profile exists, so no password is needed.
    pub known: bool,
    pub connected: bool,
}

/// A paired Bluetooth device. Only paired ones are listed: finding new
/// ones took the original 30 s a query and froze the list (#41, #72), and
/// pairing is Windows Settings' job.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub connected: bool,
}

/// How joining a Wi-Fi network went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinStatus {
    Started,
    Connected,
    Failed,
    /// The password must be 8 to 63 characters.
    NeedsPassword,
    /// An enterprise network: Windows Settings has to do it.
    Unsupported,
}

/// What the control center shows. `None` lists are still being read.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SystemState {
    /// Nothing has been read yet.
    pub loading: bool,
    pub wifi: Switch,
    /// There is a Wi-Fi adapter, even if its state could not be read.
    pub wifi_adapter: bool,
    pub ssid: Option<String>,
    pub ethernet: bool,
    pub bluetooth: Switch,
    pub hotspot: Switch,
    pub hotspot_block: Option<HotspotBlock>,
    /// Lume's airplane mode: every radio off (Windows has no public switch).
    pub airplane: Switch,
    pub audio: bool,
    pub volume: u8,
    pub muted: bool,
    pub output: String,
    pub outputs: Vec<Choice>,
    pub brightness: bool,
    pub level: u8,
    pub display: String,
    /// Only displays whose brightness can be set.
    pub displays: Vec<Choice>,
    /// Percent and charging, on a computer with a battery.
    pub battery: Option<(u8, bool)>,
    /// The accent color for "on", 0xRRGGBB.
    pub accent: u32,
    pub networks: Option<Vec<Network>>,
    /// The list could not be read (often Windows location access).
    pub networks_denied: bool,
    pub networks_failed: bool,
    pub devices: Option<Vec<Device>>,
    /// Part of the device list timed out (#41).
    pub devices_incomplete: bool,
    pub join: Option<(String, JoinStatus)>,
}

/// A change the user asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SystemChange {
    Wifi(bool),
    Bluetooth(bool),
    Hotspot(bool),
    Airplane(bool),
    Volume(u8),
    Mute(bool),
    Output(String),
    Brightness(u8),
    Display(String),
    /// Joins a network; `password` for a secured one without a profile.
    Connect {
        ssid: String,
        password: Option<String>,
    },
    Disconnect,
    /// Asks the adapter for a fresh scan.
    Scan,
    /// Reads the Bluetooth devices again.
    RescanDevices,
}

/// Which list the control center shows, so only that one is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SystemDetail {
    #[default]
    None,
    Networks,
    Devices,
}

/// A Windows Settings page the control center opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsPage {
    Home,
    Wifi,
    Network,
    Bluetooth,
    Hotspot,
    Sound,
    Display,
}

pub trait System {
    /// The last read.
    fn state(&self) -> &SystemState;
    /// Reads now and every two seconds while `on`, with `detail`'s list.
    fn watch(&mut self, on: bool, detail: SystemDetail);
    fn set(&mut self, change: SystemChange);
    /// Opens a Windows Settings page; `false` if it could not.
    fn open_settings(&mut self, page: SettingsPage) -> bool;
}

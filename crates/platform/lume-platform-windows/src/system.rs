//! [`System`] for Windows: answers from the last read and keeps reading in
//! the background, every two seconds, only while the control center is
//! open. Reads and changes run on the system worker; the Bluetooth device
//! list has a worker of its own, so a slow query never holds up Wi-Fi
//! (#41, #72).

use lume_platform::{SettingsPage, System, SystemChange, SystemDetail, SystemState};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::{
    SEE_MASK_ASYNCOK, SEE_MASK_FLAG_NO_UI, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SW_SHOWNORMAL, SetTimer};
use windows_core::{PCWSTR, w};

use crate::worker::{Job, Workers};

/// The read-again timer on the host window.
pub const TIMER_SYSTEM: usize = 4;
const INTERVAL_MS: u32 = 2000;

#[derive(Debug)]
#[allow(clippy::struct_excessive_bools)] // independent flags of one reader
pub struct WinSystem {
    state: SystemState,
    workers: Workers,
    owner: isize,
    watching: bool,
    detail: SystemDetail,
    reading: bool,
    again: bool,
    /// The displays were read since the panel opened (DDC/CI is slow).
    brightness_read: bool,
    devices_reading: bool,
}

impl WinSystem {
    pub fn new(workers: Workers, owner: HWND) -> Self {
        Self {
            state: SystemState {
                loading: true,
                ..SystemState::default()
            },
            workers,
            owner: owner.0 as isize,
            watching: false,
            detail: SystemDetail::None,
            reading: false,
            again: false,
            brightness_read: false,
            devices_reading: false,
        }
    }

    /// Reads now (or right after the read under way).
    pub fn read(&mut self) {
        if self.reading {
            self.again = true;
            return;
        }
        self.reading = true;
        self.workers.send(Job::SystemRead {
            display: self.state.display.clone(),
            brightness: !self.brightness_read,
            networks: self.detail == SystemDetail::Networks,
        });
        self.brightness_read = true;
    }

    fn read_devices(&mut self) {
        if !self.devices_reading {
            self.devices_reading = true;
            self.workers.send(Job::Devices);
        }
    }

    /// A read (or a change and its read) came back.
    pub fn read_done(&mut self, mut s: SystemState, full: bool) {
        if full {
            self.reading = false;
        }
        // What this read didn't cover stays as it was.
        if s.networks.is_none() && self.detail == SystemDetail::Networks {
            s.networks = self.state.networks.take();
            s.networks_denied = self.state.networks_denied;
            s.networks_failed = self.state.networks_failed;
        }
        if s.join.is_none() {
            s.join = self.state.join.take();
        }
        s.devices = self.state.devices.take();
        s.devices_incomplete = self.state.devices_incomplete;
        if !s.bluetooth.on {
            s.devices = None;
        }
        self.state = s;
        if !self.watching {
            return;
        }
        if self.detail == SystemDetail::Devices
            && self.state.bluetooth.on
            && self.state.devices.is_none()
        {
            self.read_devices();
        }
        if self.again {
            self.again = false;
            self.read();
        } else if full {
            unsafe { SetTimer(Some(HWND(self.owner as _)), TIMER_SYSTEM, INTERVAL_MS, None) };
        }
    }

    pub fn devices_done(&mut self, devices: Vec<lume_platform::Device>, incomplete: bool) {
        self.devices_reading = false;
        if self.detail == SystemDetail::Devices && self.state.bluetooth.on {
            self.state.devices = Some(devices);
            self.state.devices_incomplete = incomplete;
        }
    }

    /// The timer fired.
    pub fn tick(&mut self) {
        if self.watching {
            self.read();
        }
    }
}

impl System for WinSystem {
    fn state(&self) -> &SystemState {
        &self.state
    }

    fn watch(&mut self, on: bool, detail: SystemDetail) {
        unsafe {
            let _ = KillTimer(Some(HWND(self.owner as _)), TIMER_SYSTEM);
        }
        if !on {
            self.watching = false;
            // The next open reads the displays again.
            self.brightness_read = false;
            return;
        }
        let changed = detail != self.detail;
        self.watching = true;
        self.detail = detail;
        if changed {
            match detail {
                SystemDetail::Networks => self.state.networks = None,
                SystemDetail::Devices => self.state.devices = None,
                SystemDetail::None => {}
            }
        }
        if detail == SystemDetail::Devices && self.state.bluetooth.on {
            self.read_devices();
        }
        self.read();
    }

    fn set(&mut self, change: SystemChange) {
        match change {
            SystemChange::Display(id) => {
                self.state.display = id;
                self.brightness_read = false;
                self.read();
            }
            SystemChange::RescanDevices => {
                self.state.devices = None;
                self.read_devices();
            }
            change => {
                if let SystemChange::Connect { ssid, .. } = &change {
                    self.state.join = Some((ssid.clone(), lume_platform::JoinStatus::Started));
                }
                self.workers.send(Job::SystemSet {
                    change,
                    display: self.state.display.clone(),
                    networks: self.detail == SystemDetail::Networks,
                });
            }
        }
    }

    fn open_settings(&mut self, page: SettingsPage) -> bool {
        let uris: &[PCWSTR] = match page {
            SettingsPage::Home => &[w!("ms-settings:")],
            SettingsPage::Wifi if !self.state.wifi.available && !self.state.wifi_adapter => {
                &[w!("ms-settings:network-status"), w!("ms-settings:")]
            }
            SettingsPage::Wifi => &[
                w!("ms-settings:network-wifi"),
                w!("ms-settings:network-status"),
                w!("ms-settings:"),
            ],
            SettingsPage::Network => &[w!("ms-settings:network-status"), w!("ms-settings:")],
            SettingsPage::Bluetooth => &[w!("ms-settings:bluetooth"), w!("ms-settings:")],
            SettingsPage::Hotspot => &[w!("ms-settings:network-mobilehotspot"), w!("ms-settings:")],
            SettingsPage::Sound => &[w!("ms-settings:sound"), w!("ms-settings:")],
            SettingsPage::Display => &[w!("ms-settings:display"), w!("ms-settings:")],
        };
        uris.iter().any(|&uri| {
            let mut info = SHELLEXECUTEINFOW {
                cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
                fMask: SEE_MASK_FLAG_NO_UI | SEE_MASK_ASYNCOK,
                lpVerb: w!("open"),
                lpFile: uri,
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            };
            unsafe { ShellExecuteExW(&mut info) }.is_ok()
        })
    }
}

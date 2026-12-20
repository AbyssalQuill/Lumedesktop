//! Wi-Fi through `wlanapi` (`control_center/network_controls.cpp`): the
//! connected network, networks in range, scanning, joining and leaving.
//! Runs on the system worker only.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use lume_platform::{JoinStatus, Network};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SUCCESS, HANDLE};
use windows::Win32::NetworkManagement::WiFi::{
    DOT11_AUTH_ALGO_RSNA_PSK, DOT11_AUTH_ALGO_WPA_PSK, DOT11_AUTH_ALGORITHM, DOT11_BSS_TYPE,
    DOT11_CIPHER_ALGO_TKIP, DOT11_CIPHER_ALGORITHM, DOT11_SSID, WLAN_AVAILABLE_NETWORK_CONNECTED,
    WLAN_AVAILABLE_NETWORK_HAS_PROFILE, WLAN_AVAILABLE_NETWORK_LIST, WLAN_CONNECTION_ATTRIBUTES,
    WLAN_CONNECTION_PARAMETERS, WLAN_INTERFACE_INFO_LIST, WLAN_PROFILE_USER, WlanCloseHandle,
    WlanConnect, WlanDeleteProfile, WlanDisconnect, WlanEnumInterfaces, WlanFreeMemory,
    WlanGetAvailableNetworkList, WlanOpenHandle, WlanQueryInterface, WlanScan, WlanSetProfile,
    dot11_BSS_type_infrastructure, wlan_connection_mode_profile, wlan_interface_state_connected,
    wlan_intf_opcode_current_connection,
};
use windows_core::{GUID, PCWSTR};

use crate::util::wide;

/// WPA3 personal (SAE), missing from older headers.
const DOT11_AUTH_ALGO_WPA3_SAE: DOT11_AUTH_ALGORITHM = DOT11_AUTH_ALGORITHM(9);
/// How long a new profile has to connect before it is forgotten again, so a
/// wrong password is not remembered.
const JOIN_TIMEOUT: Duration = Duration::from_secs(20);

/// An open `wlanapi` session on the preferred adapter.
struct Wlan {
    handle: HANDLE,
    adapter: Option<GUID>,
    error: u32,
}

impl Wlan {
    fn open() -> Self {
        let mut version = 0;
        let mut handle = HANDLE::default();
        let error = unsafe { WlanOpenHandle(2, None, &mut version, &mut handle) };
        let mut wlan = Self {
            handle,
            adapter: None,
            error,
        };
        if error != ERROR_SUCCESS.0 {
            wlan.handle = HANDLE::default();
            return wlan;
        }
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        wlan.error = unsafe { WlanEnumInterfaces(handle, None, &mut list) };
        if !list.is_null() {
            let list_ref = unsafe { &*list };
            let items = unsafe {
                std::slice::from_raw_parts(
                    list_ref.InterfaceInfo.as_ptr(),
                    list_ref.dwNumberOfItems as usize,
                )
            };
            // The connected adapter, else the first.
            wlan.adapter = items
                .iter()
                .find(|i| i.isState == wlan_interface_state_connected)
                .or(items.first())
                .map(|i| i.InterfaceGuid);
            unsafe { WlanFreeMemory(list.cast()) };
        }
        wlan
    }

    fn ok(&self) -> Option<GUID> {
        self.adapter.filter(|_| !self.handle.is_invalid())
    }
}

impl Drop for Wlan {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            unsafe { WlanCloseHandle(self.handle, None) };
        }
    }
}

/// UTF-8 when it is, else the system code page's bytes as Latin-1.
fn ssid_name(ssid: &DOT11_SSID) -> String {
    let bytes = &ssid.ucSSID[..(ssid.uSSIDLength as usize).min(32)];
    std::str::from_utf8(bytes).map_or_else(
        |_| bytes.iter().map(|&b| char::from(b)).collect(),
        str::to_owned,
    )
}

fn hex(ssid: &DOT11_SSID) -> String {
    use std::fmt::Write as _;
    ssid.ucSSID[..(ssid.uSSIDLength as usize).min(32)]
        .iter()
        .fold(String::new(), |mut out, b| {
            let _ = write!(out, "{b:02X}");
            out
        })
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[derive(Debug, Clone)]
struct Entry {
    network: Network,
    raw: DOT11_SSID,
    bss: DOT11_BSS_TYPE,
    auth: DOT11_AUTH_ALGORITHM,
    cipher: DOT11_CIPHER_ALGORITHM,
    profile: String,
}

/// The connected network's name and signal.
pub fn connected() -> Option<(String, u8)> {
    let wlan = Wlan::open();
    let adapter = wlan.ok()?;
    let mut size = 0u32;
    let mut data: *mut core::ffi::c_void = std::ptr::null_mut();
    let status = unsafe {
        WlanQueryInterface(
            wlan.handle,
            &adapter,
            wlan_intf_opcode_current_connection,
            None,
            &mut size,
            &mut data,
            None,
        )
    };
    if status != ERROR_SUCCESS.0 || data.is_null() {
        return None;
    }
    let attributes = unsafe { &*data.cast::<WLAN_CONNECTION_ATTRIBUTES>() };
    let assoc = &attributes.wlanAssociationAttributes;
    let out = (
        ssid_name(&assoc.dot11Ssid),
        assoc.wlanSignalQuality.min(100) as u8,
    );
    unsafe { WlanFreeMemory(data) };
    (!out.0.is_empty()).then_some(out)
}

/// Networks in range, connected first then strongest, one row per name.
/// `Err` carries the `wlanapi` error (access denied: location access).
fn entries(wlan: &Wlan) -> Result<Vec<Entry>, u32> {
    let Some(adapter) = wlan.ok() else {
        return Err(if wlan.error == 0 { 1168 } else { wlan.error });
    };
    if !crate::privacy::allowed("wiFiControl") {
        return Err(ERROR_ACCESS_DENIED.0);
    }
    let mut list: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
    let status = unsafe { WlanGetAvailableNetworkList(wlan.handle, &adapter, 0, None, &mut list) };
    if status != ERROR_SUCCESS.0 || list.is_null() {
        return Err(if status == 0 { 13 } else { status });
    }
    let list_ref = unsafe { &*list };
    let items = unsafe {
        std::slice::from_raw_parts(list_ref.Network.as_ptr(), list_ref.dwNumberOfItems as usize)
    };
    let mut out: Vec<Entry> = Vec::new();
    let mut by_name: HashMap<String, usize> = HashMap::new();
    for item in items {
        // Hidden and ad hoc networks are left out.
        if item.dot11Ssid.uSSIDLength == 0 || item.dot11BssType != dot11_BSS_type_infrastructure {
            continue;
        }
        let profile = crate::util::from_wide(&item.strProfileName);
        let known = item.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0 && !profile.is_empty();
        let entry = Entry {
            network: Network {
                ssid: ssid_name(&item.dot11Ssid),
                signal: item.wlanSignalQuality.min(100) as u8,
                secured: item.bSecurityEnabled.as_bool(),
                known,
                connected: item.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0,
            },
            raw: item.dot11Ssid,
            bss: item.dot11BssType,
            auth: item.dot11DefaultAuthAlgorithm,
            cipher: item.dot11DefaultCipherAlgorithm,
            profile: if known { profile } else { String::new() },
        };
        match by_name.get(&entry.network.ssid) {
            None => {
                by_name.insert(entry.network.ssid.clone(), out.len());
                out.push(entry);
            }
            Some(&i) => {
                // One row: the profile's, the connection, the best signal.
                let kept = &mut out[i];
                let connected = kept.network.connected || entry.network.connected;
                let signal = kept.network.signal.max(entry.network.signal);
                if entry.network.known && !kept.network.known {
                    *kept = entry;
                }
                kept.network.connected = connected;
                kept.network.signal = signal;
            }
        }
    }
    unsafe { WlanFreeMemory(list.cast()) };
    out.sort_by(|a, b| {
        b.network
            .connected
            .cmp(&a.network.connected)
            .then(b.network.signal.cmp(&a.network.signal))
    });
    out.truncate(40);
    Ok(out)
}

pub fn networks() -> Result<Vec<Network>, u32> {
    let wlan = Wlan::open();
    entries(&wlan).map(|list| list.into_iter().map(|e| e.network).collect())
}

pub fn scan() {
    if !crate::privacy::allowed("wiFiControl") {
        return;
    }
    let wlan = Wlan::open();
    if let Some(adapter) = wlan.ok() {
        unsafe { WlanScan(wlan.handle, &adapter, None, None, None) };
    }
}

pub fn disconnect() -> bool {
    let wlan = Wlan::open();
    wlan.ok()
        .is_some_and(|a| unsafe { WlanDisconnect(wlan.handle, &a, None) } == ERROR_SUCCESS.0)
}

/// Joins: what was joined, profiles Lume created, when.
#[derive(Debug, Default)]
pub struct Joins {
    current: Option<(String, JoinStatus, Instant)>,
    /// Profiles made here that have not connected yet.
    created: HashMap<String, Instant>,
}

impl Joins {
    /// Starts joining `ssid`: with its profile, or a new one (open, or
    /// WPA/WPA2/WPA3 personal with `password`).
    pub fn connect(&mut self, ssid: &str, password: Option<&str>) {
        let status = self.start(ssid, password.unwrap_or(""));
        self.current = Some((ssid.to_owned(), status, Instant::now()));
    }

    fn start(&mut self, ssid: &str, password: &str) -> JoinStatus {
        let wlan = Wlan::open();
        let Some(adapter) = wlan.ok() else {
            return JoinStatus::Failed;
        };
        let Ok(list) = entries(&wlan) else {
            return JoinStatus::Failed;
        };
        let Some(found) = list.into_iter().find(|e| e.network.ssid == ssid) else {
            return JoinStatus::Failed;
        };
        let mut profile = found.profile.clone();
        if profile.is_empty() {
            let secured = found.network.secured;
            let auth = if !secured {
                "open"
            } else if found.auth == DOT11_AUTH_ALGO_RSNA_PSK {
                "WPA2PSK"
            } else if found.auth == DOT11_AUTH_ALGO_WPA_PSK {
                "WPAPSK"
            } else if found.auth == DOT11_AUTH_ALGO_WPA3_SAE {
                "WPA3SAE"
            } else {
                // Enterprise, WEP, OWE: Windows Settings.
                return JoinStatus::Unsupported;
            };
            let cipher = if !secured {
                "none"
            } else if found.cipher == DOT11_CIPHER_ALGO_TKIP {
                "TKIP"
            } else {
                "AES"
            };
            let len = password.chars().count();
            if secured && !(8..=63).contains(&len) {
                return JoinStatus::NeedsPassword;
            }
            let mut doc = format!(
                r#"<?xml version="1.0"?><WLANProfile xmlns="http://www.microsoft.com/networking/WLAN/profile/v1"><name>{}</name><SSIDConfig><SSID><hex>{}</hex></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>auto</connectionMode><MSM><security><authEncryption><authentication>{auth}</authentication><encryption>{cipher}</encryption><useOneX>false</useOneX></authEncryption>"#,
                xml(ssid),
                hex(&found.raw)
            );
            if secured {
                doc.push_str("<sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>");
                doc.push_str(&xml(password));
                doc.push_str("</keyMaterial></sharedKey>");
            }
            doc.push_str("</security></MSM></WLANProfile>");
            let doc = wide(&doc);
            let mut reason = 0u32;
            let mut status = unsafe {
                WlanSetProfile(
                    wlan.handle,
                    &adapter,
                    0,
                    PCWSTR(doc.as_ptr()),
                    PCWSTR::null(),
                    true,
                    None,
                    &mut reason,
                )
            };
            if status == ERROR_ACCESS_DENIED.0 {
                // Policy can forbid all-user profiles: try the user's own.
                status = unsafe {
                    WlanSetProfile(
                        wlan.handle,
                        &adapter,
                        WLAN_PROFILE_USER,
                        PCWSTR(doc.as_ptr()),
                        PCWSTR::null(),
                        true,
                        None,
                        &mut reason,
                    )
                };
            }
            if status != ERROR_SUCCESS.0 {
                return JoinStatus::Failed;
            }
            ssid.clone_into(&mut profile);
            self.created.insert(ssid.to_owned(), Instant::now());
        }
        let name = wide(&profile);
        let params = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: wlan_connection_mode_profile,
            strProfile: PCWSTR(name.as_ptr()),
            dot11BssType: found.bss,
            ..Default::default()
        };
        if unsafe { WlanConnect(wlan.handle, &adapter, &params, None) } == ERROR_SUCCESS.0 {
            JoinStatus::Started
        } else {
            JoinStatus::Failed
        }
    }

    /// Follows a join with the networks just read; a new profile that never
    /// connected is deleted again.
    pub fn update(&mut self, networks: &[Network]) -> Option<(String, JoinStatus)> {
        let connected = |ssid: &str| networks.iter().any(|n| n.connected && n.ssid == ssid);
        let stale: Vec<String> = self
            .created
            .iter()
            .filter(|(ssid, at)| !connected(ssid) && at.elapsed() > JOIN_TIMEOUT)
            .map(|(ssid, _)| ssid.clone())
            .collect();
        self.created.retain(|ssid, _| !connected(ssid));
        for ssid in stale {
            self.created.remove(&ssid);
            let wlan = Wlan::open();
            if let Some(adapter) = wlan.ok() {
                let name = wide(&ssid);
                unsafe { WlanDeleteProfile(wlan.handle, &adapter, PCWSTR(name.as_ptr()), None) };
            }
        }
        if let Some((ssid, status, at)) = &mut self.current {
            if *status == JoinStatus::Started {
                if connected(ssid) {
                    *status = JoinStatus::Connected;
                } else if at.elapsed() > JOIN_TIMEOUT {
                    *status = JoinStatus::Failed;
                }
            }
        }
        self.current.as_ref().map(|(s, st, _)| (s.clone(), *st))
    }
}

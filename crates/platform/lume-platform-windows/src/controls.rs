//! The control center's switches and levels (`control_center/
//! system_controls.cpp`): radios and Lume's airplane mode, the mobile
//! hotspot, Core Audio volume and output, brightness over WMI (built-in
//! screens) and DDC/CI (external ones), the battery and the accent color.
//!
//! Every call here may block (`WinRT` radios, DDC/CI, tethering), so all of
//! it runs on the system worker, never on the UI thread; each `WinRT` wait
//! has a deadline.

use std::time::{Duration, Instant};

use lume_platform::{Choice, Device, HotspotBlock, Switch, SystemChange, SystemState};
use windows::Devices::Bluetooth::{BluetoothDevice, BluetoothLEDevice};
use windows::Devices::Enumeration::{DeviceInformation, DeviceInformationKind};
use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
use windows::Networking::Connectivity::NetworkInformation;
use windows::Networking::NetworkOperators::{
    NetworkOperatorTetheringManager, TetheringCapability, TetheringOperationStatus,
    TetheringOperationalState,
};
use windows::UI::ViewManagement::{UIColorType, UISettings};
use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO,
    DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL,
    DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME, DestroyPhysicalMonitors,
    DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, GetMonitorBrightness,
    GetNumberOfPhysicalMonitorsFromHMONITOR, GetPhysicalMonitorsFromHMONITOR, PHYSICAL_MONITOR,
    QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig, SetMonitorBrightness,
};
use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, LPARAM, PROPERTYKEY, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eMultimedia, eRender,
};
use windows::Win32::NetworkManagement::IpHelper::{
    GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses,
    IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211, IP_ADAPTER_ADDRESSES_LH,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_core::{BOOL, GUID, HSTRING, Interface, PCWSTR};

use crate::util::from_wide;

/// The longest a `WinRT` call may take before its answer is dropped.
const DEADLINE: Duration = Duration::from_secs(2);
/// For the Bluetooth device queries (#41: the original waited 30 s each).
const DEVICES_DEADLINE: Duration = Duration::from_secs(3);

/// Waits for a `WinRT` operation until `deadline`; cancels it after.
pub(crate) fn wait<T: windows_core::RuntimeType + 'static>(
    op: &windows_future::IAsyncOperation<T>,
    deadline: Instant,
) -> Option<T> {
    use windows_future::AsyncStatus;
    loop {
        match op.Status().ok()? {
            AsyncStatus::Completed => return op.GetResults().ok(),
            AsyncStatus::Started if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            AsyncStatus::Started => {
                let _ = op.Cancel();
                return None;
            }
            _ => return None,
        }
    }
}

// ---- radios ---------------------------------------------------------------

fn radios() -> Vec<Radio> {
    Radio::GetRadiosAsync()
        .ok()
        .and_then(|op| wait(&op, Instant::now() + DEADLINE))
        .map(|list| list.into_iter().collect())
        .unwrap_or_default()
}

fn wireless(kind: RadioKind) -> bool {
    matches!(
        kind,
        RadioKind::WiFi | RadioKind::Bluetooth | RadioKind::MobileBroadband
    )
}

fn set_radio(radio: &Radio, on: bool) -> bool {
    radio
        .SetStateAsync(if on { RadioState::On } else { RadioState::Off })
        .ok()
        .and_then(|op| wait(&op, Instant::now() + DEADLINE))
        == Some(RadioAccessStatus::Allowed)
}

// ---- hotspot --------------------------------------------------------------

fn tethering() -> Result<NetworkOperatorTetheringManager, HotspotBlock> {
    let profile =
        NetworkInformation::GetInternetConnectionProfile().map_err(|_| HotspotBlock::NoNetwork)?;
    let capability =
        NetworkOperatorTetheringManager::GetTetheringCapabilityFromConnectionProfile(&profile)
            .map_err(|_| HotspotBlock::Hardware)?;
    if capability != TetheringCapability::Enabled {
        return Err(
            if capability == TetheringCapability::DisabledByGroupPolicy {
                HotspotBlock::Policy
            } else {
                HotspotBlock::Hardware
            },
        );
    }
    NetworkOperatorTetheringManager::CreateFromConnectionProfile(&profile)
        .map_err(|_| HotspotBlock::Hardware)
}

// ---- audio ----------------------------------------------------------------

/// Undocumented but stable since Windows 7, and the only way to change the
/// default output. Only `SetDefaultEndpoint` is called.
mod policy {
    #![allow(non_snake_case, clippy::transmute_ptr_to_ptr)] // a COM vtable
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::Media::Audio::ERole;
    use windows_core::{HRESULT, IUnknown, IUnknown_Vtbl, PCWSTR};

    #[windows_core::interface("f8679f50-850a-41cf-9c72-430f290290c8")]
    pub unsafe trait IPolicyConfig: IUnknown {
        fn GetMixFormat(&self, id: PCWSTR, format: *mut *mut core::ffi::c_void) -> HRESULT;
        fn GetDeviceFormat(
            &self,
            id: PCWSTR,
            default: i32,
            format: *mut *mut core::ffi::c_void,
        ) -> HRESULT;
        fn ResetDeviceFormat(&self, id: PCWSTR) -> HRESULT;
        fn SetDeviceFormat(
            &self,
            id: PCWSTR,
            endpoint: *mut core::ffi::c_void,
            mix: *mut core::ffi::c_void,
        ) -> HRESULT;
        fn GetProcessingPeriod(
            &self,
            id: PCWSTR,
            default: i32,
            a: *mut i64,
            b: *mut i64,
        ) -> HRESULT;
        fn SetProcessingPeriod(&self, id: PCWSTR, period: *mut i64) -> HRESULT;
        fn GetShareMode(&self, id: PCWSTR, mode: *mut core::ffi::c_void) -> HRESULT;
        fn SetShareMode(&self, id: PCWSTR, mode: *mut core::ffi::c_void) -> HRESULT;
        fn GetPropertyValue(
            &self,
            id: PCWSTR,
            key: *const PROPERTYKEY,
            value: *mut core::ffi::c_void,
        ) -> HRESULT;
        fn SetPropertyValue(
            &self,
            id: PCWSTR,
            key: *const PROPERTYKEY,
            value: *mut core::ffi::c_void,
        ) -> HRESULT;
        fn SetDefaultEndpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
        fn SetEndpointVisibility(&self, id: PCWSTR, visible: i32) -> HRESULT;
    }

    /// Makes `id` the default output for `role`.
    pub fn set_default(policy: &IPolicyConfig, id: PCWSTR, role: ERole) {
        unsafe {
            let _ = policy.SetDefaultEndpoint(id, role);
        }
    }
}
use policy::IPolicyConfig;

const POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
/// `PKEY_Device_FriendlyName`.
const FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};

fn devices() -> Option<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok()
}

fn device_id(device: &IMMDevice) -> String {
    unsafe { device.GetId() }.map_or_else(
        |_| String::new(),
        |p| {
            let s = unsafe { p.to_string() }.unwrap_or_default();
            unsafe { CoTaskMemFree(Some(p.0.cast())) };
            s
        },
    )
}

fn endpoint() -> Option<IAudioEndpointVolume> {
    let device = unsafe { devices()?.GetDefaultAudioEndpoint(eRender, eMultimedia) }.ok()?;
    unsafe { device.Activate(CLSCTX_ALL, None) }.ok()
}

fn read_audio(state: &mut SystemState) {
    let Some(devices) = devices() else { return };
    if let Ok(current) = unsafe { devices.GetDefaultAudioEndpoint(eRender, eMultimedia) } {
        state.output = device_id(&current);
    }
    if let Ok(all) = unsafe { devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) } {
        let count = unsafe { all.GetCount() }.unwrap_or(0).min(32);
        for i in 0..count {
            let Ok(device) = (unsafe { all.Item(i) }) else {
                continue;
            };
            let Ok(store) = (unsafe { device.OpenPropertyStore(STGM_READ) }) else {
                continue;
            };
            let Ok(value) = (unsafe { store.GetValue(&FRIENDLY_NAME) }) else {
                continue;
            };
            let name = value.to_string();
            if !name.is_empty() {
                state.outputs.push(Choice {
                    id: device_id(&device),
                    name,
                });
            }
        }
    }
    if let Some(volume) = endpoint() {
        if let (Ok(level), Ok(muted)) =
            unsafe { (volume.GetMasterVolumeLevelScalar(), volume.GetMute()) }
        {
            state.audio = true;
            state.volume = (level * 100.0).round().clamp(0.0, 100.0) as u8;
            state.muted = muted.as_bool();
        }
    }
}

// ---- brightness -----------------------------------------------------------

#[derive(Debug, Clone)]
struct Adjustable {
    device: String,
    name: String,
    wmi: bool,
    level: u8,
}

/// Active displays: GDI device name, friendly name, built in.
fn displays() -> Vec<(String, String, bool)> {
    let (mut paths, mut modes) = (0u32, 0u32);
    if unsafe { GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes) }
        .is_err()
    {
        return Vec::new();
    }
    let mut path_info = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
    let mut mode_info = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
    if unsafe {
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut paths,
            path_info.as_mut_ptr(),
            &mut modes,
            mode_info.as_mut_ptr(),
            None,
        )
    }
    .is_err()
    {
        return Vec::new();
    }
    path_info.truncate(paths as usize);
    let mut out: Vec<(String, String, bool)> = Vec::new();
    for path in &path_info {
        let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                adapterId: path.sourceInfo.adapterId,
                id: path.sourceInfo.id,
            },
            ..Default::default()
        };
        if unsafe { DisplayConfigGetDeviceInfo(&mut source.header) } != 0 {
            continue;
        }
        let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                adapterId: path.targetInfo.adapterId,
                id: path.targetInfo.id,
            },
            ..Default::default()
        };
        let device = from_wide(&source.viewGdiDeviceName);
        let tech = path.targetInfo.outputTechnology;
        let internal = tech == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL
            || tech == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED
            || tech == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED;
        let mut name = if unsafe { DisplayConfigGetDeviceInfo(&mut target.header) } == 0 {
            from_wide(&target.monitorFriendlyDeviceName)
        } else {
            String::new()
        };
        if name.is_empty() {
            name = if internal {
                "内置显示器".into()
            } else {
                device.rsplit('\\').next().unwrap_or(&device).to_owned()
            };
        }
        if !out.iter().any(|(d, _, _)| *d == device) {
            out.push((device, name, internal));
        }
    }
    out
}

fn monitor_for(device: &str) -> Option<HMONITOR> {
    struct Search<'a> {
        device: &'a str,
        found: Option<HMONITOR>,
    }
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        let search = unsafe { &mut *(data.0 as *mut Search<'_>) };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(m, &mut info.monitorInfo) }.as_bool()
            && from_wide(&info.szDevice) == search.device
        {
            search.found = Some(m);
            return BOOL(0);
        }
        BOOL(1)
    }
    let mut search = Search {
        device,
        found: None,
    };
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(each),
            LPARAM(std::ptr::from_mut(&mut search) as isize),
        );
    }
    search.found
}

/// Runs `f` on the first physical monitor behind `device` (DDC/CI).
fn with_physical<T>(device: &str, f: impl FnOnce(&PHYSICAL_MONITOR) -> Option<T>) -> Option<T> {
    let monitor = monitor_for(device)?;
    let mut count = 0u32;
    unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(monitor, &mut count) }.ok()?;
    if count == 0 || count > 8 {
        return None;
    }
    let mut physical = vec![PHYSICAL_MONITOR::default(); count as usize];
    unsafe { GetPhysicalMonitorsFromHMONITOR(monitor, &mut physical) }.ok()?;
    let out = f(&physical[0]);
    unsafe {
        let _ = DestroyPhysicalMonitors(&physical);
    }
    out
}

fn ddc_read(device: &str) -> Option<u8> {
    with_physical(device, |m| {
        let (mut lo, mut now, mut hi) = (0u32, 0u32, 0u32);
        (unsafe { GetMonitorBrightness(m.hPhysicalMonitor, &mut lo, &mut now, &mut hi) } != 0
            && hi > lo)
            .then(|| ((now.saturating_sub(lo)) * 100 / (hi - lo)).min(100) as u8)
    })
}

fn ddc_write(device: &str, percent: u8) -> bool {
    with_physical(device, |m| {
        let (mut lo, mut now, mut hi) = (0u32, 0u32, 0u32);
        if unsafe { GetMonitorBrightness(m.hPhysicalMonitor, &mut lo, &mut now, &mut hi) } == 0
            || hi <= lo
        {
            return None;
        }
        let value = lo + ((hi - lo) as f32 * f32::from(percent) / 100.0).round() as u32;
        (unsafe { SetMonitorBrightness(m.hPhysicalMonitor, value) } != 0).then_some(())
    })
    .is_some()
}

// ---- the controls ---------------------------------------------------------

/// The system worker's controls and what they remember between calls.
#[derive(Debug, Default)]
pub struct Controls {
    adjustable: Vec<Adjustable>,
    /// Radios Lume's airplane mode turned off, turned back on with it.
    airplane_restore: Vec<String>,
    pub joins: crate::wlan::Joins,
}

impl Controls {
    /// Reads everything but the Bluetooth devices. `brightness` reads the
    /// displays again (DDC/CI is slow); `networks` lists Wi-Fi networks.
    pub fn read(&mut self, display: &str, brightness: bool, networks: bool) -> SystemState {
        let mut s = SystemState::default();
        let radios = radios();
        for radio in &radios {
            let (Ok(kind), Ok(on)) = (radio.Kind(), radio.State().map(|r| r == RadioState::On))
            else {
                continue;
            };
            if kind == RadioKind::WiFi && !s.wifi.available {
                s.wifi = Switch {
                    available: true,
                    on,
                };
            }
            if kind == RadioKind::Bluetooth && !s.bluetooth.available {
                s.bluetooth = Switch {
                    available: true,
                    on,
                };
            }
            if wireless(kind) {
                s.airplane.available = true;
            }
        }
        // On only while every wireless radio is off.
        s.airplane.on = s.airplane.available
            && !radios.iter().any(|r| {
                r.Kind().is_ok_and(wireless) && r.State().is_ok_and(|x| x == RadioState::On)
            });
        adapters(&mut s);
        if s.wifi.on || (!s.wifi.available && s.wifi_adapter) {
            if let Some((ssid, _)) = crate::wlan::connected() {
                s.ssid = Some(ssid);
            }
        }
        if networks {
            match crate::wlan::networks() {
                Ok(list) => {
                    s.join = self.joins.update(&list);
                    s.networks = Some(list);
                }
                Err(code) => {
                    s.networks = Some(Vec::new());
                    s.networks_denied = code == 5;
                    s.networks_failed = code != 5;
                }
            }
        }
        match tethering() {
            Ok(manager) => {
                s.hotspot.available = true;
                s.hotspot.on = manager
                    .TetheringOperationalState()
                    .is_ok_and(|t| t == TetheringOperationalState::On);
            }
            Err(block) => s.hotspot_block = Some(block),
        }
        read_audio(&mut s);
        if brightness {
            self.read_brightness();
        }
        s.displays = self
            .adjustable
            .iter()
            .map(|a| Choice {
                id: a.device.clone(),
                name: a.name.clone(),
            })
            .collect();
        if let Some(chosen) = self
            .adjustable
            .iter()
            .find(|a| a.device == display)
            .or(self.adjustable.first())
        {
            s.brightness = true;
            s.display.clone_from(&chosen.device);
            s.level = chosen.level;
        }
        let mut power = SYSTEM_POWER_STATUS::default();
        if unsafe { GetSystemPowerStatus(&mut power) }.is_ok()
            && power.BatteryLifePercent != 255
            && power.BatteryFlag & 128 == 0
        {
            let charging = power.BatteryFlag & 8 != 0 || power.ACLineStatus == 1;
            s.battery = Some((power.BatteryLifePercent.min(100), charging));
        }
        s.accent = accent();
        s
    }

    fn read_brightness(&mut self) {
        self.adjustable.clear();
        let mut wmi_used = false;
        for (device, name, internal) in displays() {
            if internal && !wmi_used {
                if let Some(level) = crate::wmi::brightness() {
                    self.adjustable.push(Adjustable {
                        device,
                        name,
                        wmi: true,
                        level,
                    });
                    wmi_used = true;
                    continue;
                }
            }
            if let Some(level) = ddc_read(&device) {
                self.adjustable.push(Adjustable {
                    device,
                    name,
                    wmi: false,
                    level,
                });
            }
        }
    }

    /// Makes a change; `display` is the brightness picker's choice.
    pub fn set(&mut self, change: &SystemChange, display: &str) {
        match change {
            SystemChange::Wifi(on) | SystemChange::Bluetooth(on) => {
                let kind = if matches!(change, SystemChange::Wifi(_)) {
                    RadioKind::WiFi
                } else {
                    RadioKind::Bluetooth
                };
                for radio in radios()
                    .iter()
                    .filter(|r| r.Kind().is_ok_and(|k| k == kind))
                {
                    set_radio(radio, *on);
                }
                if *on {
                    self.airplane_restore.clear();
                }
            }
            SystemChange::Airplane(on) => {
                let radios = radios();
                if *on {
                    self.airplane_restore.clear();
                    for radio in radios.iter().filter(|r| r.Kind().is_ok_and(wireless)) {
                        if radio.State().is_ok_and(|s| s == RadioState::On) {
                            self.airplane_restore
                                .push(radio.Name().map(|n| n.to_string()).unwrap_or_default());
                        }
                        set_radio(radio, false);
                    }
                } else {
                    // What airplane mode turned off, or every radio when
                    // that is not known.
                    for radio in radios.iter().filter(|r| r.Kind().is_ok_and(wireless)) {
                        let name = radio.Name().map(|n| n.to_string()).unwrap_or_default();
                        if self.airplane_restore.is_empty() || self.airplane_restore.contains(&name)
                        {
                            set_radio(radio, true);
                        }
                    }
                    self.airplane_restore.clear();
                }
            }
            SystemChange::Hotspot(on) => {
                if let Ok(manager) = tethering() {
                    let op = if *on {
                        manager.StartTetheringAsync()
                    } else {
                        manager.StopTetheringAsync()
                    };
                    let done = op
                        .ok()
                        .and_then(|op| wait(&op, Instant::now() + Duration::from_secs(8)))
                        .and_then(|r| r.Status().ok());
                    if done != Some(TetheringOperationStatus::Success) {
                        crate::log("the hotspot did not switch");
                    }
                }
            }
            SystemChange::Volume(v) => {
                if let Some(e) = endpoint() {
                    unsafe {
                        let _ =
                            e.SetMasterVolumeLevelScalar(f32::from(*v) / 100.0, std::ptr::null());
                        if *v > 0 {
                            let _ = e.SetMute(false, std::ptr::null());
                        }
                    }
                }
            }
            SystemChange::Mute(m) => {
                if let Some(e) = endpoint() {
                    unsafe {
                        let _ = e.SetMute(*m, std::ptr::null());
                    }
                }
            }
            SystemChange::Output(id) => {
                let mut known = SystemState::default();
                read_audio(&mut known);
                if !known.outputs.iter().any(|o| &o.id == id) {
                    return;
                }
                let policy: Option<IPolicyConfig> =
                    unsafe { CoCreateInstance(&POLICY_CONFIG_CLIENT, None, CLSCTX_ALL) }.ok();
                if let Some(policy) = policy {
                    let wide = crate::util::wide(id);
                    for role in [
                        windows::Win32::Media::Audio::eConsole,
                        eMultimedia,
                        windows::Win32::Media::Audio::eCommunications,
                    ] {
                        policy::set_default(&policy, PCWSTR(wide.as_ptr()), role);
                    }
                }
            }
            SystemChange::Brightness(v) => {
                let i = self
                    .adjustable
                    .iter()
                    .position(|a| a.device == display)
                    .unwrap_or(0);
                let Some(item) = self.adjustable.get_mut(i) else {
                    return;
                };
                let ok = if item.wmi {
                    crate::wmi::set_brightness(*v)
                } else {
                    ddc_write(&item.device, *v)
                };
                if ok {
                    item.level = *v;
                }
            }
            SystemChange::Connect { ssid, password } => {
                self.joins.connect(ssid, password.as_deref());
            }
            SystemChange::Disconnect => {
                crate::wlan::disconnect();
            }
            SystemChange::Scan => crate::wlan::scan(),
            SystemChange::Display(_) | SystemChange::RescanDevices => {}
        }
    }
}

/// Wired connection up, and whether there is a Wi-Fi adapter at all.
fn adapters(s: &mut SystemState) {
    let mut size = 16 * 1024u32;
    for _ in 0..2 {
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        let first = buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        let result = unsafe {
            GetAdaptersAddresses(
                0,
                GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER,
                None,
                Some(first),
                &mut size,
            )
        };
        if result == ERROR_BUFFER_OVERFLOW.0 {
            continue;
        }
        if result != 0 {
            return;
        }
        let mut at = first;
        while !at.is_null() {
            let a = unsafe { &*at };
            if a.IfType == IF_TYPE_IEEE80211 {
                s.wifi_adapter = true;
            }
            if a.OperStatus == IfOperStatusUp
                && a.IfType == IF_TYPE_ETHERNET_CSMACD
                && !a.FirstUnicastAddress.is_null()
            {
                s.ethernet = true;
            }
            at = a.Next;
        }
        return;
    }
}

/// The accent shade Windows uses for filled controls.
fn accent() -> u32 {
    UISettings::new()
        .and_then(|ui| ui.GetColorValue(UIColorType::AccentDark1))
        .map_or(0x0000_67c0, |c| {
            (u32::from(c.R) << 16) | (u32::from(c.G) << 8) | u32::from(c.B)
        })
}

/// Paired Bluetooth devices, classic and LE, each query with its own
/// deadline so a slow one doesn't hide the other's (#41).
pub fn bluetooth_devices() -> (Vec<Device>, bool) {
    let deadline = Instant::now() + DEVICES_DEADLINE;
    let connected = HSTRING::from("System.Devices.Aep.IsConnected");
    let properties: windows_collections::IIterable<HSTRING> = vec![connected.clone()].into();
    let selectors = [
        BluetoothDevice::GetDeviceSelectorFromPairingState(true),
        BluetoothLEDevice::GetDeviceSelectorFromPairingState(true),
    ];
    let queries: Vec<_> = selectors
        .into_iter()
        .map(|s| {
            s.and_then(|sel| {
                DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
                    &sel,
                    &properties,
                    DeviceInformationKind::AssociationEndpoint,
                )
            })
        })
        .collect();
    let mut incomplete = false;
    let mut out: Vec<Device> = Vec::new();
    for query in queries {
        let Some(list) = query.ok().and_then(|op| wait(&op, deadline)) else {
            incomplete = true;
            continue;
        };
        for info in list {
            let (Ok(name), Ok(id)) = (info.Name(), info.Id()) else {
                continue;
            };
            let (name, id) = (name.to_string(), id.to_string());
            if name.is_empty() || out.iter().any(|d| d.id == id) {
                continue;
            }
            let is_connected = info
                .Properties()
                .and_then(|p| p.Lookup(&connected))
                .and_then(|v| v.cast::<windows::Foundation::IReference<bool>>())
                .and_then(|r| r.Value())
                .unwrap_or(false);
            out.push(Device {
                id,
                name,
                connected: is_connected,
            });
        }
    }
    out.sort_by_key(|d| std::cmp::Reverse(d.connected));
    out.truncate(30);
    (out, incomplete)
}

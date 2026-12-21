//! Monitor enumeration.
//!
//! Coordinates: each monitor keeps its physical origin `(x, y)` in logical
//! space and divides its own size and work-area offset by its scale. Since
//! physical monitor rects are disjoint and `scale >= 1.0`, the resulting
//! logical rects are strictly disjoint even across mixed-DPI monitors.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use lume_geometry::{Rect, Scale};
use lume_platform::{Monitor, MonitorId, display_id};
use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO,
    DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL,
    DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME, DisplayConfigGetDeviceInfo,
    GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    DISPLAY_DEVICEW, EnumDisplayDevicesW, EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR,
    MONITORINFOEXW,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;
use windows_core::BOOL;
use windows_core::PCWSTR;

use crate::util::{from_wide, rect_from, wide};

/// One active path from a GDI source to a monitor.
#[derive(Debug, Clone)]
pub struct Path {
    /// `\\.\DISPLAY1`.
    pub gdi: String,
    /// The monitor's device path (stable across reboots).
    pub target: String,
    pub friendly: String,
    pub internal: bool,
}

/// The active display paths (`QueryDisplayConfig`), retried while the
/// topology changes under the call.
pub fn paths() -> Vec<Path> {
    for _ in 0..3 {
        let (mut paths, mut modes) = (0u32, 0u32);
        if unsafe { GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes) }
            .is_err()
        {
            return Vec::new();
        }
        let mut path_info = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
        let mut mode_info = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
        let status = unsafe {
            QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut paths,
                path_info.as_mut_ptr(),
                &mut modes,
                mode_info.as_mut_ptr(),
                None,
            )
        };
        if status == ERROR_INSUFFICIENT_BUFFER {
            continue;
        }
        if status.is_err() {
            return Vec::new();
        }
        path_info.truncate(paths as usize);
        let mut out = Vec::new();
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
            let named = unsafe { DisplayConfigGetDeviceInfo(&mut target.header) } == 0;
            let tech = path.targetInfo.outputTechnology;
            out.push(Path {
                gdi: from_wide(&source.viewGdiDeviceName),
                target: if named {
                    from_wide(&target.monitorDevicePath)
                } else {
                    String::new()
                },
                friendly: if named {
                    from_wide(&target.monitorFriendlyDeviceName)
                } else {
                    String::new()
                },
                internal: tech == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL
                    || tech == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED
                    || tech == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED,
            });
        }
        return out;
    }
    Vec::new()
}

/// The monitors' interface names under a GDI source (the PnP fallback).
fn pnp_ids(gdi: &str) -> BTreeSet<String> {
    let name = wide(gdi);
    let mut out = BTreeSet::new();
    for index in 0..32 {
        let mut device = DISPLAY_DEVICEW {
            cb: size_of::<DISPLAY_DEVICEW>() as u32,
            ..Default::default()
        };
        // EDD_GET_DEVICE_INTERFACE_NAME
        if !unsafe { EnumDisplayDevicesW(PCWSTR(name.as_ptr()), index, &mut device, 1) }.as_bool() {
            break;
        }
        let id = from_wide(&device.DeviceID);
        if !id.is_empty() {
            out.insert(id.to_uppercase());
        }
    }
    out
}

/// The original's ids (`ConnectedDisplayMonitors`): by monitor device
/// paths, else by PnP ids, else by GDI name; ids that collide fall back
/// to the GDI name.
fn identities(gdi_names: &[String]) -> HashMap<String, u64> {
    let mut by_source: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for p in paths() {
        if !p.target.is_empty() {
            by_source
                .entry(p.gdi.to_uppercase())
                .or_default()
                .insert(p.target.to_uppercase());
        }
    }
    let mut ids: HashMap<String, u64> = gdi_names
        .iter()
        .map(|name| {
            let id = match by_source.get(&name.to_uppercase()) {
                Some(targets) if !targets.is_empty() => {
                    display_id::physical("DISPLAYCONFIG", targets)
                }
                _ => {
                    let pnp = pnp_ids(name);
                    if pnp.is_empty() {
                        display_id::fallback(name)
                    } else {
                        display_id::physical("PNP", &pnp)
                    }
                }
            };
            (name.clone(), id)
        })
        .collect();
    let mut counts: HashMap<u64, usize> = HashMap::new();
    for id in ids.values() {
        *counts.entry(*id).or_default() += 1;
    }
    for (name, id) in &mut ids {
        if counts[id] > 1 {
            *id = display_id::fallback(name);
        }
    }
    ids
}

/// A monitor with its physical geometry.
#[derive(Debug, Clone)]
pub struct Display {
    pub physical: Rect,
    /// The work area, physical pixels.
    pub work: Rect,
    pub info: Monitor,
}

pub fn enumerate() -> Vec<Display> {
    let mut handles: Vec<HMONITOR> = Vec::new();
    unsafe extern "system" fn collect(m: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        let list = unsafe { &mut *(data.0 as *mut Vec<HMONITOR>) };
        list.push(m);
        BOOL(1)
    }
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(collect),
            LPARAM(std::ptr::from_mut(&mut handles) as isize),
        );
    }
    let mut found: Vec<Display> = handles
        .into_iter()
        .filter_map(|h| {
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            unsafe {
                GetMonitorInfoW(h, std::ptr::from_mut(&mut info).cast())
                    .ok()
                    .ok()?;
            };
            let (mut dx, mut dy) = (96u32, 96u32);
            unsafe {
                let _ = GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            }
            let scale = Scale::from_dpi(dx);
            let physical = rect_from(info.monitorInfo.rcMonitor);
            let work_physical = rect_from(info.monitorInfo.rcWork);
            let logical = |r: Rect| {
                Rect::new(
                    physical.x() + (r.x() - physical.x()) / scale.0,
                    physical.y() + (r.y() - physical.y()) / scale.0,
                    r.width() / scale.0,
                    r.height() / scale.0,
                )
            };
            Some(Display {
                physical,
                work: work_physical,
                info: Monitor {
                    id: MonitorId(h.0 as u64),
                    identity: from_wide(&info.szDevice),
                    bounds: logical(physical),
                    work_area: logical(work_physical),
                    scale,
                    primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
                },
            })
        })
        .collect();
    let names: Vec<String> = found.iter().map(|d| d.info.identity.clone()).collect();
    let ids = identities(&names);
    for d in &mut found {
        if let Some(id) = ids.get(&d.info.identity) {
            d.info.identity = id.to_string();
        }
    }
    found
}

/// The display a logical rect lies on (by its center), else the primary.
pub fn display_for(displays: &[Display], r: Rect) -> Option<&Display> {
    let c = r.center();
    displays
        .iter()
        .find(|d| d.info.bounds.contains(c))
        .or_else(|| displays.iter().find(|d| d.info.primary))
        .or(displays.first())
}

/// Logical rect → physical rect on its display.
pub fn to_physical(displays: &[Display], r: Rect) -> (Rect, f32) {
    let Some(d) = display_for(displays, r) else {
        return (r, 1.0);
    };
    let k = d.info.scale.0;
    (
        Rect::new(
            d.physical.x() + (r.x() - d.info.bounds.x()) * k,
            d.physical.y() + (r.y() - d.info.bounds.y()) * k,
            r.width() * k,
            r.height() * k,
        ),
        k,
    )
}

/// Physical screen point → logical point, by the display it is on.
pub fn to_logical_point(displays: &[Display], x: i32, y: i32) -> lume_geometry::Point {
    let (px, py) = (x as f32, y as f32);
    let Some(d) = displays
        .iter()
        .find(|d| d.physical.contains(lume_geometry::Point::new(px, py)))
        .or_else(|| displays.iter().find(|d| d.info.primary))
        .or(displays.first())
    else {
        return lume_geometry::Point::new(px, py);
    };
    let k = d.info.scale.0;
    lume_geometry::Point::new(
        d.info.bounds.x() + (px - d.physical.x()) / k,
        d.info.bounds.y() + (py - d.physical.y()) / k,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_display(id: u64, physical: Rect, scale: f32, primary: bool) -> Display {
        let bounds = Rect::new(
            physical.x(),
            physical.y(),
            physical.width() / scale,
            physical.height() / scale,
        );
        Display {
            physical,
            work: physical,
            info: Monitor {
                id: MonitorId(id),
                identity: id.to_string(),
                bounds,
                work_area: bounds,
                scale: Scale(scale),
                primary,
            },
        }
    }

    #[test]
    fn mixed_dpi_monitors_never_overlap_and_round_trip() {
        // 1080p@100% primary next to 4K@200% secondary.
        let displays = [
            make_display(1, Rect::new(0.0, 0.0, 1920.0, 1080.0), 1.0, true),
            make_display(2, Rect::new(1920.0, 0.0, 3840.0, 2160.0), 2.0, false),
        ];
        // Secondary left half (logical x=2020) must map to secondary, not primary.
        let logical = Rect::new(2020.0, 100.0, 400.0, 60.0);
        let (phys, k) = to_physical(&displays, logical);
        assert_eq!(k, 2.0);
        assert_eq!(phys, Rect::new(2120.0, 200.0, 800.0, 120.0));
        assert_eq!(
            to_logical_point(&displays, 2120, 200),
            lume_geometry::Point::new(2020.0, 100.0)
        );
    }
}

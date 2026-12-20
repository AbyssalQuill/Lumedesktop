//! Monitor enumeration.
//!
//! Coordinates: Lume's logical pixels are a monitor's physical pixels
//! divided by that monitor's scale, including its origin. Conversions pick
//! the monitor a rect lies on, so they are exact inside one monitor.

use lume_geometry::{Rect, Scale};
use lume_platform::{Monitor, MonitorId};
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;
use windows_core::BOOL;

use crate::util::{from_wide, rect_from};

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
    handles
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
                    r.x() / scale.0,
                    r.y() / scale.0,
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
        .collect()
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
    let k = display_for(displays, r).map_or(1.0, |d| d.info.scale.0);
    (
        Rect::new(r.x() * k, r.y() * k, r.width() * k, r.height() * k),
        k,
    )
}

/// Physical screen point → logical point, by the display it is on.
pub fn to_logical_point(displays: &[Display], x: i32, y: i32) -> lume_geometry::Point {
    let (px, py) = (x as f32, y as f32);
    let k = displays
        .iter()
        .find(|d| d.physical.contains(lume_geometry::Point::new(px, py)))
        .or_else(|| displays.iter().find(|d| d.info.primary))
        .map_or(1.0, |d| d.info.scale.0);
    lume_geometry::Point::new(px / k, py / k)
}

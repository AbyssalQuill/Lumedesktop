//! macOS-style Dock work-area reservation via Win32 AppBar (`SHAppBarMessage`).
//!
//! When enabled, Lume registers a hidden AppBar window along the dock's screen
//! edge (`ABM_NEW` / `ABM_QUERYPOS` / `ABM_SETPOS`) so Windows subtracts the
//! dock's band from the monitor's work area. Maximized application windows
//! then stop cleanly above the dock instead of sliding behind it.
//!
//! Recursion guard: `dock_work_area()` restores the band Lume itself reserved
//! so the dock stays anchored to the true screen/taskbar edge instead of
//! climbing upward on every `SPI_SETWORKAREA` notification.

use std::collections::HashMap;
use std::sync::Once;

use lume_geometry::{Edge, Rect};
use lume_platform::MonitorId;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::UI::Shell::{
    ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS,
    APPBARDATA, SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassExW, WINDOW_EX_STYLE,
    WM_APP, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows_core::{PCWSTR, w};

use crate::monitors::Display;
use crate::util::rect_from;

const WM_APPBAR_CALLBACK: u32 = WM_APP + 19;

unsafe extern "system" fn appbar_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn class_name() -> PCWSTR {
    static REG: Once = Once::new();
    let name = w!("LumeDockAppBar");
    REG.call_once(|| unsafe {
        let cls = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(appbar_proc),
            hInstance: crate::instance(),
            lpszClassName: name,
            ..Default::default()
        };
        RegisterClassExW(&cls);
    });
    name
}

fn edge_code(edge: Edge) -> u32 {
    match edge {
        Edge::Bottom => ABE_BOTTOM,
        Edge::Top => ABE_TOP,
        Edge::Left => ABE_LEFT,
        Edge::Right => ABE_RIGHT,
    }
}

#[derive(Debug)]
struct Bar {
    hwnd: HWND,
    edge: Edge,
    thickness_px: i32,
    monitor_physical: Rect,
    /// The actual physical rect reserved by Windows via `ABM_SETPOS`.
    reserved: Rect,
}

impl Bar {
    fn remove(&self) {
        let mut abd = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: self.hwnd,
            ..Default::default()
        };
        unsafe {
            SHAppBarMessage(ABM_REMOVE, &raw mut abd);
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

#[derive(Debug, Default)]
pub struct WinAppBars {
    bars: HashMap<MonitorId, Bar>,
}

impl WinAppBars {
    /// Reserves or releases the dock band on `display`.
    pub fn set(&mut self, display: &Display, spec: Option<(Edge, f32)>) {
        let id = display.info.id;
        let Some((edge, thickness_logical)) = spec.filter(|(_, t)| *t > 1.0) else {
            if let Some(bar) = self.bars.remove(&id) {
                bar.remove();
            }
            return;
        };
        let thickness_px = (thickness_logical * display.info.scale.0).round() as i32;
        if thickness_px <= 1 {
            if let Some(bar) = self.bars.remove(&id) {
                bar.remove();
            }
            return;
        }
        // Skip redundant ABM_SETPOS when monitor geometry and band are unchanged.
        if let Some(existing) = self.bars.get(&id)
            && existing.edge == edge
            && existing.thickness_px == thickness_px
            && existing.monitor_physical == display.physical
        {
            return;
        }
        // Remove previous bar on this monitor first so ABM_QUERYPOS sees clean work area.
        if let Some(old) = self.bars.remove(&id) {
            old.remove();
        }
        let Ok(hwnd) = (unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0),
                class_name(),
                w!("LumeAppBar"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(crate::instance()),
                None,
            )
        }) else {
            return;
        };
        let mut abd = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            uCallbackMessage: WM_APPBAR_CALLBACK,
            uEdge: edge_code(edge),
            ..Default::default()
        };
        if unsafe { SHAppBarMessage(ABM_NEW, &raw mut abd) } == 0 {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            return;
        }
        let p = display.physical;
        let (l, t, r, b) = (
            p.x().round() as i32,
            p.y().round() as i32,
            p.right().round() as i32,
            p.bottom().round() as i32,
        );
        abd.rc = match edge {
            Edge::Bottom => RECT {
                left: l,
                top: (b - thickness_px).max(t),
                right: r,
                bottom: b,
            },
            Edge::Top => RECT {
                left: l,
                top: t,
                right: r,
                bottom: (t + thickness_px).min(b),
            },
            Edge::Left => RECT {
                left: l,
                top: t,
                right: (l + thickness_px).min(r),
                bottom: b,
            },
            Edge::Right => RECT {
                left: (r - thickness_px).max(l),
                top: t,
                right: r,
                bottom: b,
            },
        };
        unsafe {
            SHAppBarMessage(ABM_QUERYPOS, &raw mut abd);
        }
        // Enforce requested thickness on the inward edge after ABM_QUERYPOS adjusted for taskbar.
        match edge {
            Edge::Bottom => abd.rc.top = (abd.rc.bottom - thickness_px).max(t),
            Edge::Top => abd.rc.bottom = (abd.rc.top + thickness_px).min(b),
            Edge::Left => abd.rc.right = (abd.rc.left + thickness_px).min(r),
            Edge::Right => abd.rc.left = (abd.rc.right - thickness_px).max(l),
        }
        unsafe {
            SHAppBarMessage(ABM_SETPOS, &raw mut abd);
        }
        let reserved = rect_from(abd.rc);
        self.bars.insert(
            id,
            Bar {
                hwnd,
                edge,
                thickness_px,
                monitor_physical: display.physical,
                reserved,
            },
        );
    }

    /// Releases bars for monitors that disappeared.
    pub fn retain_monitors(&mut self, live: &[Display]) {
        let stale: Vec<MonitorId> = self
            .bars
            .keys()
            .copied()
            .filter(|id| !live.iter().any(|d| d.info.id == *id))
            .collect();
        for id in stale {
            if let Some(bar) = self.bars.remove(&id) {
                bar.remove();
            }
        }
    }

    /// Logical work area with Lume's own AppBar band restored so the dock anchors
    /// inside its own reserved strip without climbing upward.
    pub fn dock_work_area(&self, display: &Display) -> Option<Rect> {
        let bar = self.bars.get(&display.info.id)?;
        let merged = display.work.union(bar.reserved);
        let k = display.info.scale.0;
        let p = display.physical;
        Some(Rect::new(
            p.x() + (merged.x() - p.x()) / k,
            p.y() + (merged.y() - p.y()) / k,
            merged.width() / k,
            merged.height() / k,
        ))
    }

    pub fn clear(&mut self) {
        for (_, bar) in self.bars.drain() {
            bar.remove();
        }
    }
}

impl Drop for WinAppBars {
    fn drop(&mut self) {
        self.clear();
    }
}

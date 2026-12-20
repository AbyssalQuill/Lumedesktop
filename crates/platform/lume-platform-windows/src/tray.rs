//! Explorer's notification-area overflow ("^"), opened next to the dock.
//! Windows 10 has a real button; Windows 11 needs UI Automation to find the
//! chevron (the leftmost `SystemTray.NormalButton` without an image child).

use std::time::{Duration, Instant};

use lume_platform::Side;
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, CUIAutomation8, IUIAutomation, IUIAutomationElement, IUIAutomationInvokePattern,
    TreeScope_Descendants, UIA_ClassNamePropertyId, UIA_ControlTypePropertyId,
    UIA_ImageControlTypeId, UIA_InvokePatternId,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BM_CLICK, FindWindowExW, FindWindowW, GWL_STYLE, GetWindowLongPtrW, GetWindowRect,
    HWND_TOPMOST, IsWindowVisible, SMTO_ABORTIFHUNG, SWP_NOACTIVATE, SWP_NOSIZE,
    SendMessageTimeoutW, SetForegroundWindow, SetWindowPos, WS_VISIBLE,
};
use windows_core::{BSTR, Interface, w};

fn visible(hwnd: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return false;
        }
        let mut cloaked = 0u32;
        !(DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            std::ptr::from_mut(&mut cloaked).cast(),
            4,
        )
        .is_ok()
            && cloaked != 0)
    }
}

fn overflow() -> Option<HWND> {
    [
        w!("TopLevelWindowForOverflowXamlIsland"),
        w!("NotifyIconOverflowWindow"),
    ]
    .into_iter()
    .filter_map(|c| unsafe { FindWindowW(c, None) }.ok())
    .find(|&h| visible(h))
}

fn win10_chevron() -> Option<HWND> {
    unsafe {
        let tray = FindWindowW(w!("Shell_TrayWnd"), None).ok()?;
        let notify = FindWindowExW(Some(tray), None, w!("TrayNotifyWnd"), None).ok()?;
        let button = FindWindowExW(Some(notify), None, w!("Button"), None).ok()?;
        (GetWindowLongPtrW(button, GWL_STYLE) as u32 & WS_VISIBLE.0 != 0).then_some(button)
    }
}

fn win11_chevron() -> Option<IUIAutomationInvokePattern> {
    unsafe {
        let tray = FindWindowW(w!("Shell_TrayWnd"), None).ok()?;
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)
            .or_else(|_| CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER))
            .ok()?;
        let by_class = uia
            .CreatePropertyCondition(
                UIA_ClassNamePropertyId,
                &VARIANT::from(BSTR::from("SystemTray.NormalButton")),
            )
            .ok()?;
        let image = uia
            .CreatePropertyCondition(
                UIA_ControlTypePropertyId,
                &VARIANT::from(UIA_ImageControlTypeId.0),
            )
            .ok()?;
        let bridge = FindWindowExW(
            Some(tray),
            None,
            w!("Windows.UI.Composition.DesktopWindowContentBridge"),
            None,
        )
        .ok();
        let started = Instant::now();
        for host in [bridge, Some(tray)].into_iter().flatten() {
            if started.elapsed() > Duration::from_millis(700) {
                break;
            }
            let Ok(root) = uia.ElementFromHandle(host) else {
                continue;
            };
            let Ok(buttons) = root.FindAll(TreeScope_Descendants, &by_class) else {
                continue;
            };
            let mut found: Vec<(i32, IUIAutomationElement)> = Vec::new();
            for i in 0..buttons.Length().unwrap_or(0) {
                if let Ok(b) = buttons.GetElement(i) {
                    if let Ok(r) = b.CurrentBoundingRectangle() {
                        if r.right > r.left {
                            found.push((r.left, b));
                        }
                    }
                }
            }
            found.sort_by_key(|(x, _)| *x);
            for (_, b) in found {
                if b.FindFirst(TreeScope_Descendants, &image)
                    .is_ok_and(|c| c.as_raw().is_null())
                    || b.FindFirst(TreeScope_Descendants, &image).is_err()
                {
                    if let Ok(p) =
                        b.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                    {
                        return Some(p);
                    }
                }
            }
        }
        None
    }
}

fn click_chevron() -> bool {
    if let Some(button) = win10_chevron() {
        return unsafe {
            SendMessageTimeoutW(
                button,
                BM_CLICK,
                WPARAM(0),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                500,
                None,
            )
        }
        .0 != 0;
    }
    win11_chevron().is_some_and(|p| unsafe { p.Invoke() }.is_ok())
}

pub fn toggle(anchor: RECT, toward: Side) {
    if overflow().is_some() {
        // Already open: the chevron closes it again.
        click_chevron();
        return;
    }
    if !click_chevron() {
        return;
    }
    let deadline = Instant::now() + Duration::from_millis(1200);
    let window = loop {
        if let Some(w) = overflow() {
            break w;
        }
        if Instant::now() > deadline {
            return;
        }
        std::thread::sleep(Duration::from_millis(12));
    };
    let mut bounds = RECT::default();
    unsafe {
        if GetWindowRect(window, &mut bounds).is_err() {
            return;
        }
    }
    let (w, h) = (bounds.right - bounds.left, bounds.bottom - bounds.top);
    let gap = 6;
    let cx = (anchor.left + anchor.right) / 2;
    let cy = (anchor.top + anchor.bottom) / 2;
    let (x, y) = match toward {
        Side::Above => (cx - w / 2, anchor.top - gap - h),
        Side::Below => (cx - w / 2, anchor.bottom + gap),
        Side::Left => (anchor.left - gap - w, cy - h / 2),
        Side::Right => (anchor.right + gap, cy - h / 2),
    };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let monitor = MonitorFromPoint(
            windows::Win32::Foundation::POINT { x: cx, y: cy },
            MONITOR_DEFAULTTONEAREST,
        );
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return;
        }
        let work = info.rcWork;
        let x = x.clamp(work.left, (work.right - w).max(work.left));
        let y = y.clamp(work.top, (work.bottom - h).max(work.top));
        let _ = SetWindowPos(
            window,
            Some(HWND_TOPMOST),
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOACTIVATE,
        );
        let _ = SetForegroundWindow(window);
    }
}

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
    let gap = 20;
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
        let place = || {
            let _ = SetWindowPos(
                window,
                Some(HWND_TOPMOST),
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE,
            );
        };
        place();
        // Windows 11's XAML overflow island sometimes re-anchors itself once
        // right after becoming visible; re-apply once if it drifted.
        std::thread::sleep(Duration::from_millis(45));
        let mut after = RECT::default();
        if visible(window)
            && GetWindowRect(window, &mut after).is_ok()
            && ((after.left - x).abs() > 4 || (after.top - y).abs() > 4)
        {
            place();
        }
        let _ = SetForegroundWindow(window);
    }
}

/// Scans background desktop apps that currently have a hidden top-level main
/// window (typical apps living in the notification area such as Weixin, QQ,
/// FlClash, etc.) for Lume's own light-mode tray panel.
pub fn background_apps() -> Vec<lume_platform::TrayApp> {
    use std::collections::HashSet;
    use std::path::PathBuf;
    use windows::Win32::Foundation::{CloseHandle, LPARAM};
    use windows::Win32::System::Threading::{
        GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GW_OWNER, GWL_EXSTYLE, GetClassNameW, GetWindow, GetWindowLongPtrW,
        GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible, WS_EX_TOOLWINDOW,
    };
    use windows_core::{BOOL, PWSTR};

    use crate::util::{from_wide, path_from_wide};

    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
        let list = unsafe { &mut *(data.0 as *mut Vec<HWND>) };
        list.push(hwnd);
        BOOL(1)
    }
    let mut windows = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&raw mut windows as isize));
    }
    let me = unsafe { GetCurrentProcessId() };
    let win_dir = std::env::var("WINDIR")
        .unwrap_or_else(|_| "C:\\Windows".into())
        .to_lowercase();
    let mut visible_exes: HashSet<String> = HashSet::new();
    let mut candidates: Vec<(String, PathBuf)> = Vec::new();

    let exe_of_pid = |pid: u32| -> Option<PathBuf> {
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(
                h,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
            )
            .is_ok();
            let _ = CloseHandle(h);
            ok.then(|| path_from_wide(&buf[..len as usize]))
        }
    };

    for &hwnd in &windows {
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid == 0 || pid == me {
            continue;
        }
        let owned = unsafe { GetWindow(hwnd, GW_OWNER) }.is_ok_and(|o| !o.is_invalid());
        if owned {
            continue;
        }
        let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
        if ex & WS_EX_TOOLWINDOW.0 != 0 {
            continue;
        }
        let has_title = unsafe { GetWindowTextLengthW(hwnd) } > 0;
        let vis = unsafe { IsWindowVisible(hwnd) }.as_bool();
        if !has_title {
            continue;
        }
        let mut cls_buf = [0u16; 128];
        let n = unsafe { GetClassNameW(hwnd, &mut cls_buf) };
        let cls = from_wide(&cls_buf[..n.max(0) as usize]).to_lowercase();
        if cls.contains("ime")
            || cls.contains("tsf")
            || cls.contains("hintwnd")
            || cls.contains("tooltip")
            || cls.contains("messagewindow")
            || cls.contains("trayicon")
            || cls.contains("gdi+")
            || cls == "progman"
            || cls == "workerw"
            || cls == "shell_traywnd"
            || cls == "shell_secondarytraywnd"
        {
            continue;
        }
        let Some(exe) = exe_of_pid(pid) else {
            continue;
        };
        let key = exe.to_string_lossy().to_lowercase();
        if key.starts_with(&win_dir) {
            continue;
        }
        if vis {
            visible_exes.insert(key);
        } else {
            candidates.push((key, exe));
        }
    }

    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (key, exe) in candidates {
        if visible_exes.contains(&key) || !seen.insert(key) {
            continue;
        }
        let name = crate::shell::program_name(&exe);
        out.push(lume_platform::TrayApp { name, exe });
        if out.len() >= 20 {
            break;
        }
    }
    out
}

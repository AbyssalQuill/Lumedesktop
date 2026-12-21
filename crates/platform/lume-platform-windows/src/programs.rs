//! Which programs have taskbar windows (`platform/windows/dock/dock_sources.cpp:100-423`).
//!
//! Runs on the shell worker. Uses `InternalGetWindowText`, which never
//! sends a message, so a hung window cannot stall the scan.

use std::collections::HashMap;
use std::path::PathBuf;

use lume_platform::{AppWindow, Program, WindowId};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GW_OWNER, GWL_EXSTYLE, GetClassNameW, GetForegroundWindow,
    GetWindow, GetWindowLongPtrW, GetWindowThreadProcessId, InternalGetWindowText, IsIconic,
    IsWindowVisible, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};
use windows_core::{BOOL, PWSTR};

use crate::util::{from_wide, path_from_wide};

/// Keeps first-seen order across scans, like the original.
#[derive(Debug, Default)]
pub struct Tracker {
    seen: HashMap<String, u64>,
    next: u64,
    names: HashMap<String, String>,
}

impl Tracker {
    /// Programs in first-seen order, and every listed window's handle.
    pub fn scan(&mut self) -> (Vec<Program>, Vec<(u64, isize)>) {
        let mut windows: Vec<HWND> = Vec::new();
        unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
            unsafe { (*(data.0 as *mut Vec<HWND>)).push(hwnd) };
            BOOL(1)
        }
        unsafe {
            let _ = EnumWindows(
                Some(collect),
                LPARAM(std::ptr::from_mut(&mut windows) as isize),
            );
        }
        let me = unsafe { GetCurrentProcessId() };
        let foreground = unsafe { GetForegroundWindow() };
        let mut groups: Vec<(String, Program)> = Vec::new();
        let mut handles = Vec::new();
        for hwnd in windows {
            if !is_taskbar_window(hwnd) {
                continue;
            }
            let Some(exe) = executable(hwnd, me) else {
                continue;
            };
            let key = exe.to_string_lossy().to_lowercase();
            let title = title(hwnd);
            let id = WindowId(hwnd.0 as u64);
            handles.push((id.0, hwnd.0 as isize));
            let window = AppWindow {
                id,
                title,
                minimized: unsafe { IsIconic(hwnd) }.as_bool(),
            };
            if let Some((_, p)) = groups.iter_mut().find(|(k, _)| *k == key) {
                p.foreground |= hwnd == foreground;
                if p.windows.len() < 48 {
                    p.windows.push(window);
                }
                continue;
            }
            let name = self
                .names
                .entry(key.clone())
                .or_insert_with(|| crate::shell::program_name(&exe))
                .clone();
            groups.push((
                key.clone(),
                Program {
                    exe,
                    name,
                    windows: vec![window],
                    foreground: hwnd == foreground,
                },
            ));
            if !self.seen.contains_key(&key) {
                self.seen.insert(key, self.next);
                self.next += 1;
            }
        }
        if self.seen.len() > 512 {
            let live: Vec<String> = groups.iter().map(|(k, _)| k.clone()).collect();
            self.seen.retain(|k, _| live.contains(k));
        }
        groups.sort_by_key(|(k, _)| self.seen.get(k).copied().unwrap_or(u64::MAX));
        (groups.into_iter().map(|(_, p)| p).collect(), handles)
    }
}

fn class(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    from_wide(&buf[..n.max(0) as usize])
}

fn title(hwnd: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { InternalGetWindowText(hwnd, &mut buf) };
    from_wide(&buf[..n.max(0) as usize])
}

/// Visible, unowned (or app-window), not a tool window, not cloaked, has a
/// title and is not part of the shell itself.
fn is_taskbar_window(hwnd: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return false;
        }
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let app = ex & WS_EX_APPWINDOW.0 != 0;
        if !app
            && (GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.is_invalid())
                || ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0)
        {
            return false;
        }
        let mut cloaked = 0u32;
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            std::ptr::from_mut(&mut cloaked).cast(),
            4,
        )
        .is_ok()
            && cloaked != 0
        {
            return false;
        }
    }
    if title(hwnd).is_empty() {
        return false;
    }
    !matches!(
        class(hwnd).as_str(),
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
    )
}

fn process_image(pid: u32) -> Option<PathBuf> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(process);
        ok.then(|| path_from_wide(&buf[..len as usize]))
    }
}

/// The executable behind a window. UWP windows are hosted by
/// `ApplicationFrameHost.exe`; their real process owns the `CoreWindow`
/// child (#136).
fn executable(hwnd: HWND, me: u32) -> Option<PathBuf> {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == me {
        return None;
    }
    let exe = process_image(pid)?;
    if !exe
        .to_string_lossy()
        .to_lowercase()
        .ends_with("\\applicationframehost.exe")
    {
        return Some(exe);
    }
    let mut hosted = (pid, 0u32);
    unsafe extern "system" fn child(hwnd: HWND, data: LPARAM) -> BOOL {
        let state = unsafe { &mut *(data.0 as *mut (u32, u32)) };
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid != state.0 && class(hwnd) == "Windows.UI.Core.CoreWindow" {
            state.1 = pid;
            return BOOL(0);
        }
        BOOL(1)
    }
    unsafe {
        let _ = EnumChildWindows(
            Some(hwnd),
            Some(child),
            LPARAM(std::ptr::from_mut(&mut hosted) as isize),
        );
    }
    if hosted.1 != 0 {
        process_image(hosted.1)
    } else {
        Some(exe)
    }
}

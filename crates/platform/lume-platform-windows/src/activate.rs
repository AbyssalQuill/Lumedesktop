//! Brings another program forward: a notice's sender or the media player.

use std::path::Path;

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GW_OWNER, GWL_EXSTYLE, GetClassNameW, GetWindow,
    GetWindowLongPtrW, GetWindowTextLengthW, IsIconic, IsWindow, IsWindowVisible, SW_RESTORE,
    SW_SHOW, SetForegroundWindow, ShowWindowAsync, SwitchToThisWindow, WS_EX_TOOLWINDOW,
};
use windows_core::BOOL;

use crate::util::from_wide;

/// Attempts to reveal and focus `hwnd`. Returns `false` when a hidden window
/// could not be revealed (e.g. an elevated tray-hidden process like FlClash
/// blocked by UIPI), so callers can fall back to `ShellExecuteExW` single-
/// instance activation. Elevated minimized windows are restored via
/// `SwitchToThisWindow(hwnd, true)`.
fn raise(hwnd: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() && !ShowWindowAsync(hwnd, SW_SHOW).as_bool() {
            return false;
        }
        let restored = if IsIconic(hwnd).as_bool() {
            ShowWindowAsync(hwnd, SW_RESTORE).as_bool()
        } else {
            true
        };
        if !restored || !SetForegroundWindow(hwnd).as_bool() {
            SwitchToThisWindow(hwnd, true);
        }
        let _ = BringWindowToTop(hwnd);
        true
    }
}

/// `window` if it still exists; else a packaged app by its id (one with a
/// `!`); else the main window of a process whose executable is one of
/// `apps`, visible or hidden to the notification area; else the app id
/// through the Start menu's app folder.
pub fn app(apps: &[String], window: Option<isize>) {
    if let Some(h) = window.map(|h| HWND(h as _))
        && unsafe { IsWindow(Some(h)) }.as_bool()
    {
        raise(h);
        return;
    }
    if let Some(aumid) = apps.iter().find(|a| a.contains('!')) {
        crate::shell::launch(
            Path::new(&format!("shell:AppsFolder\\{aumid}")),
            &[],
        );
        return;
    }
    let wanted: Vec<String> = apps.iter().map(|a| a.to_lowercase()).collect();
    let mut found: (Option<HWND>, Option<HWND>) = (None, None);
    let mut search = (wanted, &raw mut found);
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&raw mut search as isize));
    }
    if let Some(h) = found.0.or(found.1) {
        raise(h);
        return;
    }
    match apps.iter().find(|a| !a.to_lowercase().ends_with(".exe")) {
        Some(id) => {
            crate::shell::launch(
                Path::new(&format!("shell:AppsFolder\\{id}")),
                &[],
            );
        }
        None => crate::log(&format!("no window to bring forward for {apps:?}")),
    }
}

/// Brings an already-running instance of `exe` forward, including main windows
/// hidden to the notification area (e.g. logged-in WeChat / Weixin).
/// Returns `true` when an existing window was found and raised.
pub fn try_raise_running_exe(exe: &Path) -> bool {
    let Some(name) = exe.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let lower = name.to_lowercase();
    // Never hijack multi-window shells/launchers or browsers when launching fresh.
    if matches!(
        lower.as_str(),
        "explorer.exe"
            | "cmd.exe"
            | "powershell.exe"
            | "pwsh.exe"
            | "wt.exe"
            | "conhost.exe"
            | "wscript.exe"
            | "cscript.exe"
            | "rundll32.exe"
    ) {
        return false;
    }
    let mut found: (Option<HWND>, Option<HWND>) = (None, None);
    let mut search = (lower, &raw mut found);
    unsafe {
        let _ = EnumWindows(Some(each_main), LPARAM(&raw mut search as isize));
    }
    if let Some(h) = found.0.or(found.1) {
        raise(h)
    } else {
        false
    }
}

fn is_auxiliary_class(cls: &str) -> bool {
    let lower = cls.to_lowercase();
    lower.contains("trayicon")
        || lower.contains("messagewindow")
        || lower.contains("tooltip")
        || lower.contains("hintwnd")
        || lower.contains("tsf")
        || lower == "ime"
        || lower == "msctfime ui"
        || lower == "gdi+ hook window class"
}

unsafe extern "system" fn each_main(hwnd: HWND, lparam: LPARAM) -> BOOL {
    type Search = (String, *mut (Option<HWND>, Option<HWND>));
    let (wanted, found) = unsafe { &mut *(lparam.0 as *mut Search) };
    let owned = unsafe { GetWindow(hwnd, GW_OWNER) }.is_ok_and(|o| !o.is_invalid());
    if owned {
        return true.into();
    }
    let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    if ex & WS_EX_TOOLWINDOW.0 != 0 {
        return true.into();
    }
    if unsafe { GetWindowTextLengthW(hwnd) } <= 0 {
        return true.into();
    }
    if !crate::notices::exe_of(hwnd).is_some_and(|e| e.eq_ignore_ascii_case(wanted)) {
        return true.into();
    }
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    let cls = from_wide(&buf[..n.max(0) as usize]);
    if is_auxiliary_class(&cls) {
        return true.into();
    }
    let found = unsafe { &mut **found };
    if unsafe { IsWindowVisible(hwnd) }.as_bool() {
        found.0 = Some(hwnd);
        return false.into();
    }
    found.1.get_or_insert(hwnd);
    true.into()
}

unsafe extern "system" fn each(hwnd: HWND, lparam: LPARAM) -> BOOL {
    type Search = (Vec<String>, *mut (Option<HWND>, Option<HWND>));
    let (wanted, found) = unsafe { &mut *(lparam.0 as *mut Search) };
    let candidate = unsafe { GetWindow(hwnd, GW_OWNER).is_err() && GetWindowTextLengthW(hwnd) > 0 };
    if candidate
        && crate::notices::exe_of(hwnd).is_some_and(|exe| wanted.contains(&exe.to_lowercase()))
    {
        // A visible window wins; a hidden one is kept in case none is.
        let found = unsafe { &mut **found };
        if unsafe { IsWindowVisible(hwnd) }.as_bool() {
            found.0 = Some(hwnd);
            return false.into();
        }
        found.1.get_or_insert(hwnd);
    }
    true.into()
}

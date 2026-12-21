//! Keeping desktop-layer surfaces just above the desktop, under every
//! application window (`platform/windows/dock/dock_desktop_layer.cpp`).

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GW_HWNDPREV, GW_OWNER, GetWindow, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
};
use windows_core::{BOOL, w};

/// The top-level window that hosts the desktop icons (Progman or a WorkerW).
pub fn desktop_host() -> Option<HWND> {
    unsafe extern "system" fn find(hwnd: HWND, data: LPARAM) -> BOOL {
        let found = unsafe { &mut *(data.0 as *mut Option<HWND>) };
        if unsafe { FindWindowExW(Some(hwnd), None, w!("SHELLDLL_DefView"), None) }
            .is_ok_and(|h| !h.is_invalid())
        {
            *found = Some(hwnd);
            return BOOL(0);
        }
        BOOL(1)
    }
    let mut found = None;
    unsafe {
        let _ = EnumWindows(Some(find), LPARAM(std::ptr::from_mut(&mut found) as isize));
    }
    found.or_else(|| unsafe { FindWindowW(w!("Progman"), None) }.ok())
}

fn is_self_or_owned(candidate: HWND, hwnd: HWND) -> bool {
    candidate == hwnd || unsafe { GetWindow(candidate, GW_OWNER) }.ok() == Some(hwnd)
}

/// Puts `hwnd` directly above the desktop host, strictly below all app windows.
///
/// Never falls back to `HWND_TOP`: when `hwnd` is already sitting directly above
/// the desktop host, returning early prevents promoting a desktop widget (and
/// its transparent `LumeInput` sibling) over foreground application titlebars.
pub fn above_desktop(hwnd: HWND) {
    let Some(host) = desktop_host() else { return };
    let Ok(first_above) = (unsafe { GetWindow(host, GW_HWNDPREV) }) else {
        return;
    };
    if is_self_or_owned(first_above, hwnd) {
        return;
    }
    let mut after = Some(first_above);
    while let Some(p) = after {
        if is_self_or_owned(p, hwnd) {
            after = unsafe { GetWindow(p, GW_HWNDPREV) }.ok();
        } else {
            break;
        }
    }
    let Some(after) = after else { return };
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(after),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

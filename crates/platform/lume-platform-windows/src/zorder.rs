//! Keeping desktop-layer surfaces just above the desktop, under every
//! application window (`platform/windows/dock/dock_desktop_layer.cpp`).

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GW_HWNDPREV, GetWindow, HWND_TOP, SWP_NOACTIVATE,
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

/// Puts `hwnd` directly above the desktop host, below all app windows.
pub fn above_desktop(hwnd: HWND) {
    let Some(host) = desktop_host() else { return };
    let above = unsafe { GetWindow(host, GW_HWNDPREV) }
        .ok()
        .filter(|h| *h != hwnd);
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(above.unwrap_or(HWND_TOP)),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

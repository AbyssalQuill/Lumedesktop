//! The Windows taskbar (D52): auto-hide through the appbar API, hiding the
//! taskbar windows outright, and Windows 10's see-through accent
//! (`taskbar_port.cpp`). Explorer resets a hidden taskbar and its accent on
//! its own; [`WinTaskbar::reassert`] runs after foreground changes and
//! Explorer restarts to put Lume's state back.

use lume_platform::Taskbar;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::UI::Shell::{
    ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowW, GetClassNameW, PostMessageW, SW_HIDE, SW_SHOWNOACTIVATE, ShowWindow,
    WM_DWMCOLORIZATIONCOLORCHANGED,
};
use windows_core::{BOOL, s, w};

use crate::util::from_wide;

/// `ABS_ALWAYSONTOP`, kept when auto-hide changes.
const ABS_ALWAYSONTOP: u32 = 2;
/// `WCA_ACCENT_POLICY` and `ACCENT_ENABLE_TRANSPARENTGRADIENT`.
const WCA_ACCENT_POLICY: u32 = 19;
const ACCENT_DISABLED: u32 = 0;
const ACCENT_TRANSPARENT: u32 = 2;

#[repr(C)]
struct AccentPolicy {
    state: u32,
    flags: u32,
    color: u32,
    animation: u32,
}

#[repr(C)]
struct CompositionData {
    attribute: u32,
    data: *mut core::ffi::c_void,
    size: usize,
}

type SetComposition = unsafe extern "system" fn(HWND, *mut CompositionData) -> BOOL;

/// Every taskbar window: the primary and each secondary monitor's.
fn taskbars() -> Vec<HWND> {
    unsafe extern "system" fn each(hwnd: HWND, data: LPARAM) -> BOOL {
        let list = unsafe { &mut *(data.0 as *mut Vec<HWND>) };
        let mut buf = [0u16; 64];
        let n = unsafe { GetClassNameW(hwnd, &mut buf) };
        let class = from_wide(&buf[..n.max(0) as usize]);
        if class == "Shell_TrayWnd" || class == "Shell_SecondaryTrayWnd" {
            list.push(hwnd);
        }
        BOOL(1)
    }
    let mut list = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&raw mut list as isize));
    }
    list
}

/// Windows 11 (build 22000 and later) draws its taskbar in XAML, which
/// ignores the window's accent.
fn windows_11() -> bool {
    let mut buf = [0u16; 16];
    let mut size = size_of_val(&buf) as u32;
    let ok = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"),
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&raw mut size),
        )
    };
    ok.is_ok() && from_wide(&buf).parse::<u32>().is_ok_and(|b| b >= 22_000)
}

fn set_accent(hwnd: HWND, state: u32) -> bool {
    let Ok(user32) = (unsafe { GetModuleHandleW(w!("user32.dll")) }) else {
        return false;
    };
    let Some(proc) = (unsafe { GetProcAddress(user32, s!("SetWindowCompositionAttribute")) })
    else {
        return false;
    };
    // The export's signature, as every taskbar tool uses it.
    let set: SetComposition = unsafe { std::mem::transmute(proc) };
    let mut policy = AccentPolicy {
        state,
        flags: 2,
        color: 0,
        animation: 0,
    };
    let mut data = CompositionData {
        attribute: WCA_ACCENT_POLICY,
        data: (&raw mut policy).cast(),
        size: size_of::<AccentPolicy>(),
    };
    unsafe { set(hwnd, &raw mut data) }.as_bool()
}

#[derive(Debug, Default)]
pub struct WinTaskbar {
    hidden: bool,
    transparent: bool,
}

impl WinTaskbar {
    /// Puts Lume's state back after Explorer reset it.
    pub fn reassert(&self) {
        if self.hidden {
            for t in taskbars() {
                unsafe {
                    let _ = ShowWindow(t, SW_HIDE);
                }
            }
        }
        if self.transparent {
            for t in taskbars() {
                set_accent(t, ACCENT_TRANSPARENT);
            }
        }
    }
}

impl Taskbar for WinTaskbar {
    fn auto_hide(&self) -> bool {
        let mut data = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            ..Default::default()
        };
        let state = unsafe { SHAppBarMessage(ABM_GETSTATE, &raw mut data) } as u32;
        state & ABS_AUTOHIDE != 0
    }

    fn set_auto_hide(&mut self, on: bool) {
        let mut data = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.unwrap_or_default(),
            ..Default::default()
        };
        let current = unsafe { SHAppBarMessage(ABM_GETSTATE, &raw mut data) } as u32;
        let next = (current & ABS_ALWAYSONTOP) | if on { ABS_AUTOHIDE } else { 0 };
        data.lParam = LPARAM(next as isize);
        unsafe {
            SHAppBarMessage(ABM_SETSTATE, &raw mut data);
        }
    }

    fn set_hidden(&mut self, hidden: bool) {
        self.hidden = hidden;
        let show = if hidden { SW_HIDE } else { SW_SHOWNOACTIVATE };
        for t in taskbars() {
            unsafe {
                let _ = ShowWindow(t, show);
            }
        }
    }

    fn set_transparent(&mut self, on: bool) -> bool {
        if on && windows_11() {
            return false;
        }
        self.transparent = on;
        for t in taskbars() {
            set_accent(
                t,
                if on {
                    ACCENT_TRANSPARENT
                } else {
                    ACCENT_DISABLED
                },
            );
            if !on {
                // Explorer paints its own accent again on a colour change.
                unsafe {
                    let _ = PostMessageW(
                        Some(t),
                        WM_DWMCOLORIZATIONCOLORCHANGED,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        }
        true
    }
}

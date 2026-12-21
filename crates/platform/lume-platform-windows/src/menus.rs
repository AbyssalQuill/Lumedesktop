//! Context menus (with Explorer's own menu for a path) and the Explorer
//! features Lume opens: Start, Win+X and the notification-area overflow.

use std::cell::RefCell;

use lume_platform::{Menu, MenuItem, Side};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Com::{
    COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput,
    VIRTUAL_KEY, VK_LWIN,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    CMF_NORMAL, CMINVOKECOMMANDINFO, IContextMenu, IContextMenu2, IContextMenu3, IShellFolder,
    SHBindToParent, SHParseDisplayName,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, HMENU, MF_CHECKED, MF_POPUP, MF_SEPARATOR,
    MF_STRING, PostMessageW, SW_SHOWNORMAL, SetForegroundWindow, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    TrackPopupMenuEx, WM_NULL,
};
use windows_core::{Interface, PCSTR, PCWSTR};

use crate::util::{wide, wide_path};

/// Our own items start here; Explorer's use 1..OURS.
const OURS: u32 = 0x8000;

thread_local! {
    /// The Explorer menu currently open, for owner-drawn submenus.
    static ACTIVE: RefCell<Option<IContextMenu2>> = const { RefCell::new(None) };
}

/// Lets Explorer draw its submenus ("Open with", "Send to"). Call from the
/// owner window's procedure; returns `Some` when the message was handled.
pub fn forward(msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    ACTIVE.with(|a| {
        let menu = a.borrow().clone()?;
        unsafe {
            if let Ok(m3) = menu.cast::<IContextMenu3>() {
                let mut result = LRESULT(0);
                m3.HandleMenuMsg2(msg, wparam, lparam, Some(&mut result))
                    .ok()?;
                return Some(result);
            }
            menu.HandleMenuMsg(msg, wparam, lparam).ok()?;
        }
        Some(LRESULT(0))
    })
}

fn append(menu: HMENU, items: &[MenuItem]) {
    for item in items {
        unsafe {
            match item {
                MenuItem::Action { id, label, checked } => {
                    let text = wide(label);
                    let flags = if *checked {
                        MF_STRING | MF_CHECKED
                    } else {
                        MF_STRING
                    };
                    let _ = AppendMenuW(menu, flags, (OURS + id) as usize, PCWSTR(text.as_ptr()));
                }
                MenuItem::Submenu { label, items } => {
                    if let Ok(sub) = CreatePopupMenu() {
                        append(sub, items);
                        let text = wide(label);
                        let _ = AppendMenuW(
                            menu,
                            MF_POPUP | MF_STRING,
                            sub.0 as usize,
                            PCWSTR(text.as_ptr()),
                        );
                    }
                }
                MenuItem::Separator => {
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                }
            }
        }
    }
}

fn shell_menu(owner: HWND, path: &std::path::Path) -> Option<IContextMenu> {
    let p = wide_path(path);
    unsafe {
        let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        SHParseDisplayName(PCWSTR(p.as_ptr()), None, &mut pidl, 0, None).ok()?;
        let mut child: *mut ITEMIDLIST = std::ptr::null_mut();
        let folder: Option<IShellFolder> = SHBindToParent(pidl, Some(&mut child)).ok();
        let menu = folder.and_then(|f| {
            f.GetUIObjectOf::<IContextMenu>(owner, &[child.cast_const()], None)
                .ok()
        });
        CoTaskMemFree(Some(pidl.cast()));
        menu
    }
}

/// Shows `menu` at physical screen point `at`. Returns our item's id, or
/// `None` if the menu was dismissed or Explorer handled the choice.
pub fn show(owner: HWND, at: POINT, menu: &Menu) -> Option<u32> {
    let popup = unsafe { CreatePopupMenu() }.ok()?;
    let explorer = menu
        .shell_item
        .as_deref()
        .and_then(|p| shell_menu(owner, p));
    if let Some(cm) = &explorer {
        unsafe {
            let _ = cm.QueryContextMenu(popup, 0, 1, OURS - 1, CMF_NORMAL);
            let _ = AppendMenuW(popup, MF_SEPARATOR, 0, PCWSTR::null());
        }
        ACTIVE.with(|a| *a.borrow_mut() = cm.cast::<IContextMenu2>().ok());
    }
    append(popup, &menu.items);
    let chosen = unsafe {
        // Required for the menu to close when the user clicks elsewhere.
        let _ = SetForegroundWindow(owner);
        let cmd = TrackPopupMenuEx(
            popup,
            (TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
            at.x,
            at.y,
            owner,
            None,
        )
        .0 as u32;
        let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
        cmd
    };
    ACTIVE.with(|a| *a.borrow_mut() = None);
    let result = match chosen {
        0 => None,
        c if c >= OURS => Some(c - OURS),
        c => {
            if let Some(cm) = &explorer {
                let info = CMINVOKECOMMANDINFO {
                    cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32,
                    hwnd: owner,
                    // MAKEINTRESOURCE(c - 1)
                    lpVerb: PCSTR((c - 1) as usize as *const u8),
                    nShow: SW_SHOWNORMAL.0,
                    ..Default::default()
                };
                unsafe {
                    let _ = cm.InvokeCommand(&info);
                }
            }
            None
        }
    };
    unsafe {
        let _ = DestroyMenu(popup);
    }
    result
}

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    KEYBD_EVENT_FLAGS(0)
                },
                ..Default::default()
            },
        },
    }
}

/// Presses Win (Start) or Win+X (the Start button's menu).
pub fn start_menu(context: bool) {
    let x = VIRTUAL_KEY(u16::from(b'X'));
    let inputs: Vec<INPUT> = if context {
        vec![
            key(VK_LWIN, false),
            key(x, false),
            key(x, true),
            key(VK_LWIN, true),
        ]
    } else {
        vec![key(VK_LWIN, false), key(VK_LWIN, true)]
    };
    unsafe {
        SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

/// Opens (or closes, when already open: #135) Explorer's notification-area
/// overflow next to `anchor`, on its own thread because UI Automation can
/// take hundreds of milliseconds (`control_center/system_controls.cpp:537`).
pub fn tray_overflow(anchor: windows::Win32::Foundation::RECT, toward: Side) {
    std::thread::spawn(move || {
        let init = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        crate::tray::toggle(anchor, toward);
        if init.is_ok() {
            unsafe { CoUninitialize() };
        }
    });
}

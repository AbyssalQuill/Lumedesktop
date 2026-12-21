//! Keyboard surfaces: keys, typed text, the IME and the clipboard.
//!
//! Lume draws its own text fields (the launchpad's search), so the IME's
//! own composition window stays hidden: the composition string goes to the
//! feature as [`Event::Composition`] and is drawn inline, and only the
//! candidate list is the IME's, placed under the caret.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use lume_platform::{Event, Key, SurfaceId};
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::UI::Input::Ime::{
    CANDIDATEFORM, CFS_EXCLUDE, CFS_POINT, COMPOSITIONFORM, GCS_COMPSTR, GCS_CURSORPOS,
    GCS_RESULTSTR, HIMC, IACE_DEFAULT, IME_COMPOSITION_STRING, ISC_SHOWUICOMPOSITIONWINDOW,
    ImmAssociateContextEx, ImmGetCompositionStringW, ImmGetContext, ImmReleaseContext,
    ImmSetCandidateWindow, ImmSetCompositionWindow,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, WM_CHAR, WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION, WM_IME_SETCONTEXT,
    WM_IME_STARTCOMPOSITION, WM_KEYDOWN, WM_KILLFOCUS, WM_SETFOCUS,
};

use crate::post;
use crate::util::modifiers;

const CF_UNICODETEXT: u32 = 13;
const VK_PROCESSKEY: u16 = 0xE5;

thread_local! {
    /// The first half of a character outside the BMP, until its second half.
    static HIGH_SURROGATE: Cell<u16> = const { Cell::new(0) };
    /// Per input window: the caret in client pixels, while text input is on.
    static CARETS: RefCell<HashMap<isize, RECT>> = RefCell::new(HashMap::new());
}

fn key(vk: u16) -> Key {
    match vk {
        0x1B => Key::Escape,
        0x0D => Key::Enter,
        0x09 => Key::Tab,
        0x08 => Key::Backspace,
        0x2E => Key::Delete,
        0x25 => Key::Left,
        0x26 => Key::Up,
        0x27 => Key::Right,
        0x28 => Key::Down,
        0x24 => Key::Home,
        0x23 => Key::End,
        0x21 => Key::PageUp,
        0x22 => Key::PageDown,
        0x20 | 0x30..=0x39 | 0x41..=0x5A => Key::Char(char::from(vk as u8)),
        other => Key::Other(u32::from(other)),
    }
}

/// Handles a keyboard message on a keyboard surface's input window;
/// `None` for anything else.
pub(crate) fn handle(
    hwnd: HWND,
    surface: SurfaceId,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> Option<LRESULT> {
    match msg {
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            if vk != VK_PROCESSKEY {
                post(Event::Key {
                    surface,
                    key: key(vk),
                    modifiers: modifiers(),
                });
            }
        }
        WM_CHAR => {
            let unit = wparam.0 as u16;
            let text = if (0xD800..0xDC00).contains(&unit) {
                HIGH_SURROGATE.set(unit);
                None
            } else if (0xDC00..0xE000).contains(&unit) {
                String::from_utf16(&[HIGH_SURROGATE.replace(0), unit]).ok()
            } else {
                char::from_u32(u32::from(unit))
                    .filter(|c| !c.is_control())
                    .map(String::from)
            };
            if let Some(text) = text {
                post(Event::Text { surface, text });
            }
        }
        WM_IME_SETCONTEXT => {
            // Keep the candidate list, hide the IME's composition window.
            let lparam = LPARAM(lparam.0 & !(ISC_SHOWUICOMPOSITIONWINDOW as isize));
            return Some(unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) });
        }
        WM_IME_STARTCOMPOSITION => {
            if let Some(r) = CARETS.with(|c| c.borrow().get(&(hwnd.0 as isize)).copied()) {
                place(hwnd, r);
            }
            return Some(unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) });
        }
        WM_IME_COMPOSITION => {
            let flags = lparam.0 as u32;
            let himc = unsafe { ImmGetContext(hwnd) };
            if !himc.is_invalid() {
                if flags & GCS_RESULTSTR.0 != 0 {
                    let text = read(himc, GCS_RESULTSTR);
                    if !text.is_empty() {
                        post(Event::Text { surface, text });
                    }
                }
                if flags & GCS_COMPSTR.0 != 0 {
                    let units: Vec<u16> = units(himc, GCS_COMPSTR);
                    let cursor = unsafe { ImmGetCompositionStringW(himc, GCS_CURSORPOS, None, 0) };
                    let cursor = usize::try_from(cursor)
                        .unwrap_or(units.len())
                        .min(units.len());
                    let caret = String::from_utf16_lossy(&units[..cursor]).chars().count();
                    post(Event::Composition {
                        surface,
                        text: String::from_utf16_lossy(&units),
                        caret,
                    });
                }
                unsafe {
                    let _ = ImmReleaseContext(hwnd, himc);
                }
            }
            // Strip GCS_RESULTSTR so DefWindowProcW does not synthesize duplicate WM_CHAR,
            // while still letting the IME drive its candidate window.
            let forward = LPARAM(lparam.0 & !(GCS_RESULTSTR.0 as isize));
            return Some(unsafe { DefWindowProcW(hwnd, msg, wparam, forward) });
        }
        WM_IME_ENDCOMPOSITION => post(Event::Composition {
            surface,
            text: String::new(),
            caret: 0,
        }),
        WM_SETFOCUS | WM_KILLFOCUS => post(Event::Focus {
            surface,
            focused: msg == WM_SETFOCUS,
        }),
        _ => return None,
    }
    Some(LRESULT(0))
}

fn units(himc: HIMC, which: IME_COMPOSITION_STRING) -> Vec<u16> {
    let bytes = unsafe { ImmGetCompositionStringW(himc, which, None, 0) };
    let Ok(len) = usize::try_from(bytes) else {
        return Vec::new();
    };
    let mut buf = vec![0u16; len / 2];
    unsafe {
        ImmGetCompositionStringW(himc, which, Some(buf.as_mut_ptr().cast()), bytes as u32);
    }
    buf
}

fn read(himc: HIMC, which: IME_COMPOSITION_STRING) -> String {
    String::from_utf16_lossy(&units(himc, which))
}

/// Puts the IME's candidate list under `caret` (client pixels).
fn place(hwnd: HWND, caret: RECT) {
    let himc = unsafe { ImmGetContext(hwnd) };
    if himc.is_invalid() {
        return;
    }
    let at = POINT {
        x: caret.left,
        y: caret.top,
    };
    unsafe {
        let _ = ImmSetCompositionWindow(
            himc,
            &COMPOSITIONFORM {
                dwStyle: CFS_POINT,
                ptCurrentPos: at,
                rcArea: caret,
            },
        );
        let _ = ImmSetCandidateWindow(
            himc,
            &CANDIDATEFORM {
                dwIndex: 0,
                dwStyle: CFS_EXCLUDE,
                ptCurrentPos: at,
                rcArea: caret,
            },
        );
        let _ = ImmReleaseContext(hwnd, himc);
    }
}

/// Turns the IME on with its candidates at `caret`, or off.
pub(crate) fn set(hwnd: HWND, caret: Option<RECT>) {
    let k = hwnd.0 as isize;
    let was_on = CARETS.with(|c| match caret {
        Some(r) => c.borrow_mut().insert(k, r).is_some(),
        None => c.borrow_mut().remove(&k).is_some(),
    });
    match caret {
        Some(r) => {
            if !was_on {
                unsafe {
                    let _ = ImmAssociateContextEx(hwnd, HIMC::default(), IACE_DEFAULT);
                }
            }
            place(hwnd, r);
        }
        None => unsafe {
            // No context: the IME stays off for this window.
            let _ = ImmAssociateContextEx(hwnd, HIMC::default(), 0);
        },
    }
}

/// Forgets a destroyed window.
pub(crate) fn forget(hwnd: HWND) {
    CARETS.with(|c| c.borrow_mut().remove(&(hwnd.0 as isize)));
}

pub(crate) fn clipboard_text(owner: HWND) -> Option<String> {
    unsafe {
        OpenClipboard(Some(owner)).ok()?;
        let text = GetClipboardData(CF_UNICODETEXT).ok().and_then(|h| {
            let memory = HGLOBAL(h.0);
            let p = GlobalLock(memory).cast::<u16>();
            if p.is_null() {
                return None;
            }
            let mut len = 0;
            while *p.add(len) != 0 {
                len += 1;
            }
            let text = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
            let _ = GlobalUnlock(memory);
            Some(text)
        });
        let _ = CloseClipboard();
        text
    }
}

pub(crate) fn set_clipboard_text(owner: HWND, text: &str) {
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        if OpenClipboard(Some(owner)).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        if let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2) {
            let p = GlobalLock(memory).cast::<u16>();
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
                let _ = GlobalUnlock(memory);
                // The clipboard owns the memory once this succeeds.
                let _ = SetClipboardData(CF_UNICODETEXT, Some(HANDLE(memory.0)));
            }
        }
        let _ = CloseClipboard();
    }
}

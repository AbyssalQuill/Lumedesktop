//! Lume's own icon in the notification area: the way back to Lume and out
//! of it. Same tip, id and callback message as the original's tray; added
//! again when Explorer restarts (`TaskbarCreated`).

use lume_platform::{Event, Menu};
use windows::Win32::Foundation::{HWND, LPARAM, POINT};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconFromResourceEx, DestroyIcon, GetCursorPos, GetSystemMetrics, HICON, IDI_APPLICATION,
    LR_DEFAULTCOLOR, LoadIconW, SM_CXSMICON, WM_APP, WM_CONTEXTMENU, WM_LBUTTONDBLCLK,
    WM_RBUTTONUP,
};

/// The icon's callback message (the original's `WM_APP + 41`).
pub const WM_APP_ICON: u32 = WM_APP + 41;

/// The original's icon file; its entries are PNG, which the system decodes.
const ICO: &[u8] = include_bytes!("../assets/lume.ico");

#[derive(Debug)]
pub struct AppIcon {
    owner: HWND,
    icon: Option<HICON>,
    menu: Option<(Menu, u32)>,
}

impl AppIcon {
    pub fn new(owner: HWND) -> Self {
        Self {
            owner,
            icon: None,
            menu: None,
        }
    }

    pub fn show(&mut self, menu: &Menu, token: u32) {
        let first = self.menu.is_none();
        self.menu = Some((menu.clone(), token));
        if first {
            self.add();
        }
    }

    /// Adds the icon; also after Explorer restarts.
    pub fn add(&mut self) {
        if self.menu.is_none() {
            return;
        }
        let icon = *self.icon.get_or_insert_with(|| {
            let px = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16) as u32;
            pick(ICO, px)
                .and_then(|png| unsafe {
                    CreateIconFromResourceEx(png, true, 0x0003_0000, 0, 0, LR_DEFAULTCOLOR).ok()
                })
                .or_else(|| unsafe { LoadIconW(None, IDI_APPLICATION).ok() })
                .unwrap_or_default()
        });
        let mut data = self.data();
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = WM_APP_ICON;
        data.hIcon = icon;
        for (slot, c) in data.szTip.iter_mut().zip("Lume".encode_utf16()) {
            *slot = c;
        }
        if !unsafe { Shell_NotifyIconW(NIM_ADD, &data) }.as_bool() {
            crate::log("notification-area icon not added");
        }
    }

    /// The callback: `lparam` carries the mouse message.
    pub fn callback(&self, lparam: LPARAM) {
        match lparam.0 as u32 {
            WM_LBUTTONDBLCLK => crate::post(Event::AppIconOpened),
            WM_RBUTTONUP | WM_CONTEXTMENU => {
                let Some((menu, token)) = &self.menu else {
                    return;
                };
                let mut at = POINT::default();
                let _ = unsafe { GetCursorPos(&mut at) };
                let item = crate::menus::show(self.owner, at, menu);
                crate::post(Event::Menu {
                    token: *token,
                    item,
                });
            }
            _ => {}
        }
    }

    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.owner,
            uID: 1,
            ..Default::default()
        }
    }
}

impl Drop for AppIcon {
    fn drop(&mut self) {
        if self.menu.is_some() {
            let data = self.data();
            let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &data) };
        }
        if let Some(icon) = self.icon.take() {
            let _ = unsafe { DestroyIcon(icon) };
        }
    }
}

/// The image of the smallest entry at least `px` wide (else the largest)
/// from an `.ico` file, as `CreateIconFromResourceEx` takes it.
fn pick(ico: &[u8], px: u32) -> Option<&[u8]> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(ico.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(ico.get(at..at + 4)?.try_into().ok()?));
    let count = usize::from(u16_at(4)?);
    let entries = (0..count).filter_map(|i| {
        let at = 6 + 16 * i;
        // 0 means 256.
        let width = match *ico.get(at)? {
            0 => 256,
            w => u32::from(w),
        };
        let size = u32_at(at + 8)? as usize;
        let offset = u32_at(at + 12)? as usize;
        Some((width, ico.get(offset..offset.checked_add(size)?)?))
    });
    let entries: Vec<_> = entries.collect();
    let fits = entries
        .iter()
        .filter(|(w, _)| *w >= px)
        .min_by_key(|(w, _)| *w);
    fits.or_else(|| entries.iter().max_by_key(|(w, _)| *w))
        .map(|(_, bytes)| *bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_entry_that_fits() {
        let at16 = pick(ICO, 16).expect("entry");
        assert_eq!(&at16[1..4], b"PNG");
        assert!(pick(ICO, 20).expect("entry").len() > at16.len());
        assert!(pick(ICO, 1000).is_some(), "falls back to the largest");
        assert!(pick(&[0; 4], 16).is_none());
    }
}

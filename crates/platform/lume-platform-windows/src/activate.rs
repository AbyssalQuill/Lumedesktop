//! Brings another program forward: a notice's sender or the media player.

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GW_OWNER, GetWindow, GetWindowTextLengthW, IsIconic, IsWindow,
    IsWindowVisible, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindowAsync, SwitchToThisWindow,
};
use windows_core::BOOL;

fn raise(hwnd: HWND) {
    unsafe {
        // A main window hidden to the notification area comes back too
        // (upstream #45, #131).
        if !IsWindowVisible(hwnd).as_bool() {
            let _ = ShowWindowAsync(hwnd, SW_SHOW);
        }
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindowAsync(hwnd, SW_RESTORE);
        }
        if !SetForegroundWindow(hwnd).as_bool() {
            SwitchToThisWindow(hwnd, true);
        }
        let _ = BringWindowToTop(hwnd);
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
            std::path::Path::new(&format!("shell:AppsFolder\\{aumid}")),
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
                std::path::Path::new(&format!("shell:AppsFolder\\{id}")),
                &[],
            );
        }
        None => crate::log(&format!("no window to bring forward for {apps:?}")),
    }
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

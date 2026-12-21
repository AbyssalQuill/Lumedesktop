//! `Apps` on Windows: answers from caches the workers fill, and the window
//! activation pipeline.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use lume_geometry::Size;
use lume_platform::{Apps, DesktopItem, PlatformError, Program, TargetInfo, WindowId};
use lume_scene::ImageId;
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, GetWindowPlacement, IsHungAppWindow, IsIconic, IsWindow, PostMessageW,
    SC_MINIMIZE, SW_MINIMIZE, SW_RESTORE, SetForegroundWindow, ShowWindowAsync, SwitchToThisWindow,
    WINDOWPLACEMENT, WM_CLOSE, WM_SYSCOMMAND,
};

use crate::worker::{Job, Workers};

fn key(p: &Path) -> String {
    p.to_string_lossy().to_lowercase()
}

/// Icons are cached per path and a size bucket, so small changes in zoom
/// reuse bitmaps.
fn bucket(px: u32) -> u32 {
    match px {
        0..=128 => 128,
        129..=192 => 192,
        _ => 256,
    }
}

#[derive(Debug)]
pub struct WinApps {
    pub workers: Workers,
    pub programs: Vec<Program>,
    pub windows: HashMap<u64, isize>,
    pub desktop: Vec<DesktopItem>,
    targets: HashMap<String, Option<TargetInfo>>,
    pending_targets: RefCell<HashSet<String>>,
    pub icons: HashMap<(String, u32), Option<ImageId>>,
    pending_icons: HashSet<(String, u32)>,
    pub(crate) next_image: u64,
}

impl WinApps {
    pub fn new(workers: Workers) -> Self {
        Self {
            workers,
            programs: Vec::new(),
            windows: HashMap::new(),
            desktop: Vec::new(),
            targets: HashMap::new(),
            pending_targets: RefCell::new(HashSet::new()),
            icons: HashMap::new(),
            pending_icons: HashSet::new(),
            next_image: 1,
        }
    }

    pub fn described(&mut self, path: &Path, info: Option<TargetInfo>) {
        let k = key(path);
        self.pending_targets.borrow_mut().remove(&k);
        self.targets.insert(k, info);
    }

    /// Registers a loaded icon and returns the id the renderer should map.
    pub fn icon_loaded(&mut self, path: &Path, px: u32, loaded: bool) -> Option<ImageId> {
        let k = (key(path), px);
        self.pending_icons.remove(&k);
        let id = loaded.then(|| {
            let id = ImageId(self.next_image);
            self.next_image += 1;
            id
        });
        self.icons.insert(k, id);
        id
    }

    /// Forgets cached shortcut targets (Explorer restarted, files changed).
    pub fn invalidate(&mut self) {
        self.targets.clear();
    }

    pub fn hwnd(&self, window: WindowId) -> Option<HWND> {
        self.windows
            .get(&window.0)
            .map(|&h| HWND(h as _))
            .filter(|&h| unsafe { IsWindow(Some(h)) }.as_bool())
    }
}

impl Apps for WinApps {
    fn programs(&self) -> Vec<Program> {
        self.programs.clone()
    }

    fn describe(&self, target: &Path) -> Option<TargetInfo> {
        let k = key(target);
        if let Some(info) = self.targets.get(&k) {
            return info.clone();
        }
        if self.pending_targets.borrow_mut().insert(k) {
            self.workers.send(Job::Describe(target.to_owned()));
        }
        None
    }

    fn icon(&mut self, target: &Path, px: u32) -> Option<ImageId> {
        let k = (key(target), bucket(px));
        if let Some(id) = self.icons.get(&k) {
            return *id;
        }
        if self.pending_icons.insert(k.clone()) {
            self.workers.send(Job::Icon(target.to_owned(), k.1));
        }
        None
    }

    fn launch(&mut self, target: &Path, files: &[PathBuf]) -> Result<(), PlatformError> {
        self.workers
            .send(Job::Launch(target.to_owned(), files.to_vec()));
        Ok(())
    }

    /// Restore → foreground → `SwitchToThisWindow`, all asynchronous, so an
    /// elevated or hung window can neither block the dock nor be left
    /// half-restored (#88, #121, #147, #172).
    fn focus(&mut self, window: WindowId) -> Result<(), PlatformError> {
        let hwnd = self.hwnd(window).ok_or(PlatformError::NotFound)?;
        unsafe {
            if IsHungAppWindow(hwnd).as_bool() {
                return Err(PlatformError::Os {
                    code: 0,
                    context: "window is not responding",
                });
            }
            let iconic = IsIconic(hwnd).as_bool();
            let restored = if iconic {
                ShowWindowAsync(hwnd, SW_RESTORE).as_bool()
            } else {
                true
            };
            // Elevated minimized windows reject ShowWindowAsync (UIPI, err=5)
            // yet SetForegroundWindow can still return TRUE without unminimizing;
            // SwitchToThisWindow(hwnd, true) restores and activates across UIPI.
            if !restored || !SetForegroundWindow(hwnd).as_bool() {
                SwitchToThisWindow(hwnd, true);
            }
            let _ = BringWindowToTop(hwnd);
        }
        Ok(())
    }

    fn minimize(&mut self, window: WindowId) {
        let Some(hwnd) = self.hwnd(window) else {
            return;
        };
        unsafe {
            if PostMessageW(
                Some(hwnd),
                WM_SYSCOMMAND,
                WPARAM(SC_MINIMIZE as usize),
                LPARAM(0),
            )
            .is_err()
            {
                let _ = ShowWindowAsync(hwnd, SW_MINIMIZE);
            }
        }
    }

    fn close(&mut self, window: WindowId) {
        if let Some(hwnd) = self.hwnd(window) {
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }

    fn window_size(&self, window: WindowId) -> Option<Size> {
        let hwnd = self.hwnd(window)?;
        let normal_size = || -> Option<Size> {
            let mut wp = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            unsafe { GetWindowPlacement(hwnd, &mut wp) }.ok()?;
            let r = wp.rcNormalPosition;
            let s = Size::new((r.right - r.left) as f32, (r.bottom - r.top) as f32);
            (!s.is_empty()).then_some(s)
        };
        if unsafe { IsIconic(hwnd) }.as_bool() {
            if let Some(s) = normal_size() {
                return Some(s);
            }
        }
        // The visible frame, without the invisible resize borders.
        let mut r = RECT::default();
        if unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                std::ptr::from_mut(&mut r).cast(),
                size_of::<RECT>() as u32,
            )
        }
        .is_ok()
        {
            let size = Size::new((r.right - r.left) as f32, (r.bottom - r.top) as f32);
            if !size.is_empty() {
                return Some(size);
            }
        }
        normal_size()
    }

    fn desktop_items(&self) -> Vec<DesktopItem> {
        self.desktop.clone()
    }

    fn refresh_desktop(&mut self) {
        self.workers.send(Job::Desktop);
    }

    fn reveal(&mut self, path: &Path) {
        self.workers.send(Job::Reveal(path.to_owned()));
    }
}

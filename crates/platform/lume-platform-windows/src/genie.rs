//! The genie (D42): a window pours into its dock icon, or back out.
//!
//! The original injected a hook DLL into every process to snapshot windows
//! and hide their own minimize animation, which crashed unrelated system
//! processes and could not reach elevated windows (#35, #44). Here nothing
//! is injected and no pixels are copied: an overlay of Lume's holds one
//! DWM thumbnail of the live window per row band, and each frame only moves
//! the bands (`lume_motion::genie`). The window itself changes state with
//! `SetWindowPlacement`, which skips the system's own animation, on the
//! action worker so a hung window never stalls the UI thread.

use lume_geometry::{Edge, Rect};
use lume_motion::{Strip, genie};
use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::Graphics::Dwm::{
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_RECTSOURCE,
    DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE, DWMWA_EXTENDED_FRAME_BOUNDS,
    DwmGetWindowAttribute, DwmQueryThumbnailSourceSize, DwmRegisterThumbnail,
    DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect,
};
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GWL_STYLE, GetWindowLongPtrW, GetWindowPlacement,
    GetWindowRect, IsHungAppWindow, IsIconic, IsWindowVisible, IsZoomed, LWA_ALPHA,
    SM_CXPADDEDBORDER, SM_CXSIZEFRAME, SW_MINIMIZE, SW_RESTORE, SW_SHOWMAXIMIZED,
    SW_SHOWNOACTIVATE, SetLayeredWindowAttributes, SetWindowPlacement, ShowWindow, ShowWindowAsync,
    WINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    WS_THICKFRAME,
};
use windows_core::w;

use crate::util::{rect_from, to_rect};

/// Row bands per window: enough that the steps along the neck read as a
/// curve, few enough that moving them costs little.
const BANDS: usize = 64;
/// How long a restore waits for the window to come back before the
/// overlay goes anyway.
const PLACE_TIMEOUT: f64 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Stage {
    /// The overlay covers the window; it minimizes on the next frame.
    Cover,
    Playing,
    /// Restored on screen, waiting for the window to be put back.
    Placing(f64),
    /// The window is back under the overlay: one more frame, then gone.
    Ending,
}

#[derive(Debug)]
struct Play {
    window: u64,
    source: HWND,
    overlay: HWND,
    /// The overlay's top-left, physical screen pixels.
    origin: (f32, f32),
    thumbs: Vec<isize>,
    /// The visible frame and the icon, physical screen pixels.
    frame: Rect,
    icon: Rect,
    edge: Edge,
    /// Where the frame sits in the thumbnail's source, and its scale.
    inset: (f32, f32),
    scale: (f32, f32),
    minimize: bool,
    start: f64,
    seconds: f64,
    stage: Stage,
}

/// What the host must do after a step.
#[derive(Debug, Default)]
pub struct Steps {
    /// Windows to put in their new state now: (window, hwnd, minimize).
    pub place: Vec<(u64, isize, bool)>,
    /// Still playing: ask for another frame.
    pub more: bool,
}

#[derive(Debug, Default)]
pub struct Genies {
    playing: Vec<Play>,
    strips: Vec<Strip>,
}

impl Genies {
    /// Starts pouring `source` into `icon` (or out of it, `minimize` false).
    /// `false` when it can't be drawn: the caller does it plainly.
    pub fn start(
        &mut self,
        window: u64,
        source: HWND,
        icon: Rect,
        edge: Edge,
        seconds: f32,
        minimize: bool,
        now: f64,
    ) -> bool {
        self.stop(window);
        let ok = unsafe {
            IsWindowVisible(source).as_bool()
                && !IsHungAppWindow(source).as_bool()
                && IsIconic(source).as_bool() != minimize
        };
        if !ok || icon.size.is_empty() {
            return false;
        }
        let Some((frame, inset_frac)) = (if minimize {
            visible_frame(source)
        } else {
            restored_frame(source)
        }) else {
            return false;
        };
        let bounds = frame.union(icon).outset(2.0);
        let RECT {
            left,
            top,
            right,
            bottom,
        } = to_rect(bounds);
        let Ok(overlay) = (unsafe {
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP
                    | WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOPMOST,
                w!("LumeSurface"),
                w!("Lume"),
                WS_POPUP,
                left,
                top,
                right - left,
                bottom - top,
                None,
                None,
                Some(crate::instance()),
                None,
            )
        }) else {
            return false;
        };
        let mut thumbs = Vec::with_capacity(BANDS);
        for _ in 0..BANDS {
            match unsafe { DwmRegisterThumbnail(overlay, source) } {
                Ok(t) => thumbs.push(t),
                Err(_) => break,
            }
        }
        let size = thumbs
            .first()
            .and_then(|&t| unsafe { DwmQueryThumbnailSourceSize(t) }.ok());
        let (Some(size), true) = (size, thumbs.len() == BANDS) else {
            release(overlay, &thumbs);
            return false;
        };
        // The frame within the thumbnail: what's left once the invisible
        // borders (as fractions of the source) are taken off.
        let (sw, sh) = (size.cx as f32, size.cy as f32);
        let (l, t, r, b) = inset_frac;
        let inset = (l * sw, t * sh);
        let scale = (
            (sw * (1.0 - l - r)) / frame.width(),
            (sh * (1.0 - t - b)) / frame.height(),
        );
        let mut play = Play {
            window,
            source,
            overlay,
            origin: (left as f32, top as f32),
            thumbs,
            frame,
            icon,
            edge,
            inset,
            scale,
            minimize,
            start: now,
            seconds: f64::from(seconds.max(0.05)),
            stage: if minimize {
                Stage::Cover
            } else {
                Stage::Playing
            },
        };
        unsafe {
            let _ = SetLayeredWindowAttributes(overlay, COLORREF(0), 255, LWA_ALPHA);
        }
        draw(
            &mut play,
            &mut self.strips,
            if minimize { 0.0 } else { 1.0 },
        );
        unsafe {
            let _ = ShowWindow(overlay, SW_SHOWNOACTIVATE);
        }
        self.playing.push(play);
        true
    }

    /// Advances every genie to `now`.
    pub fn step(&mut self, now: f64) -> Steps {
        let mut steps = Steps::default();
        let strips = &mut self.strips;
        self.playing.retain_mut(|play| {
            match play.stage {
                Stage::Cover => {
                    steps
                        .place
                        .push((play.window, play.source.0 as isize, true));
                    play.stage = Stage::Playing;
                    play.start = now;
                }
                Stage::Playing => {
                    let t = ((now - play.start) / play.seconds).clamp(0.0, 1.0) as f32;
                    draw(play, strips, if play.minimize { t } else { 1.0 - t });
                    if t >= 1.0 {
                        if play.minimize {
                            release(play.overlay, &play.thumbs);
                            return false;
                        }
                        steps
                            .place
                            .push((play.window, play.source.0 as isize, false));
                        play.stage = Stage::Placing(now);
                    }
                }
                Stage::Placing(since) if now - since > PLACE_TIMEOUT => {
                    release(play.overlay, &play.thumbs);
                    return false;
                }
                Stage::Placing(_) => {}
                Stage::Ending => {
                    release(play.overlay, &play.thumbs);
                    return false;
                }
            }
            steps.more = true;
            true
        });
        steps
    }

    /// The window was put back on screen: the overlay leaves next frame.
    pub fn placed(&mut self, window: u64) {
        for play in &mut self.playing {
            if play.window == window && matches!(play.stage, Stage::Placing(_)) {
                play.stage = Stage::Ending;
            }
        }
    }

    /// Ends any genie of `window` at once (it is clicked again).
    pub fn stop(&mut self, window: u64) {
        self.playing.retain(|play| {
            if play.window == window {
                release(play.overlay, &play.thumbs);
                false
            } else {
                true
            }
        });
    }
}

impl Drop for Genies {
    fn drop(&mut self) {
        for play in &self.playing {
            release(play.overlay, &play.thumbs);
        }
    }
}

fn release(overlay: HWND, thumbs: &[isize]) {
    unsafe {
        for &t in thumbs {
            let _ = DwmUnregisterThumbnail(t);
        }
        let _ = DestroyWindow(overlay);
    }
}

fn draw(play: &mut Play, strips: &mut Vec<Strip>, progress: f32) {
    let opacity = genie(play.frame, play.icon, play.edge, progress, BANDS, strips);
    let (ox, oy) = play.origin;
    let (ix, iy) = play.inset;
    let (kx, ky) = play.scale;
    for (i, &thumb) in play.thumbs.iter().enumerate() {
        let mut p = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_VISIBLE
                | DWM_TNP_RECTDESTINATION
                | DWM_TNP_RECTSOURCE
                | DWM_TNP_OPACITY
                | DWM_TNP_SOURCECLIENTAREAONLY,
            ..Default::default()
        };
        if let Some(s) = strips.get(i) {
            let src = s.source;
            p.rcSource = to_rect(Rect::new(
                ix + src.x() * kx,
                iy + src.y() * ky,
                src.width() * kx,
                src.height() * ky,
            ));
            p.rcDestination = to_rect(Rect::new(
                s.target.x() - ox,
                s.target.y() - oy,
                s.target.width(),
                s.target.height(),
            ));
            p.opacity = (opacity * 255.0).round() as u8;
            p.fVisible = (opacity > 0.0).into();
        }
        unsafe {
            let _ = DwmUpdateThumbnailProperties(thumb, &p);
        }
    }
}

/// The window's visible frame (physical) and its invisible borders as
/// fractions of the outer rect (left, top, right, bottom).
fn visible_frame(hwnd: HWND) -> Option<(Rect, (f32, f32, f32, f32))> {
    let mut outer = RECT::default();
    let mut frame = RECT::default();
    unsafe {
        GetWindowRect(hwnd, &mut outer).ok()?;
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            std::ptr::from_mut(&mut frame).cast(),
            size_of::<RECT>() as u32,
        )
        .ok()?;
    }
    let (o, f) = (rect_from(outer), rect_from(frame));
    if o.size.is_empty() || f.size.is_empty() {
        return None;
    }
    let fractions = (
        (f.x() - o.x()) / o.width(),
        (f.y() - o.y()) / o.height(),
        (o.right() - f.right()) / o.width(),
        (o.bottom() - f.bottom()) / o.height(),
    );
    Some((f, fractions))
}

/// Where a minimized window will be once restored: its normal rect (or the
/// work area, if it returns maximized), less the invisible borders.
fn restored_frame(hwnd: HWND) -> Option<(Rect, (f32, f32, f32, f32))> {
    let mut placement = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    unsafe { GetWindowPlacement(hwnd, &mut placement).ok()? };
    let normal = placement.rcNormalPosition;
    let monitor = unsafe { MonitorFromRect(&normal, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe { GetMonitorInfoW(monitor, &mut info).ok().ok()? };
    let maximized = placement.flags.0 & WPF_RESTORETOMAXIMIZED.0 != 0;
    let thick = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32 & WS_THICKFRAME.0 != 0;
    let border = if thick {
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        unsafe {
            (GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi)
                + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)) as f32
        }
    } else {
        0.0
    };
    if maximized {
        // A maximized window hangs its borders off every side of the
        // work area.
        let work = rect_from(info.rcWork);
        let outer = work.outset(border);
        let k = (border / outer.width(), border / outer.height());
        return Some((work, (k.0, k.1, k.0, k.1)));
    }
    // Workspace coordinates are relative to the monitor's work area.
    let (dx, dy) = (
        (info.rcWork.left - info.rcMonitor.left) as f32,
        (info.rcWork.top - info.rcMonitor.top) as f32,
    );
    let outer = rect_from(normal);
    let outer = Rect::new(
        outer.x() + dx,
        outer.y() + dy,
        outer.width(),
        outer.height(),
    );
    if outer.width() <= 2.0 * border || outer.height() <= border {
        return None;
    }
    // Windows 10 and 11 keep the top border visible.
    let frame = Rect::new(
        outer.x() + border,
        outer.y(),
        outer.width() - 2.0 * border,
        outer.height() - border,
    );
    let (bx, by) = (border / outer.width(), border / outer.height());
    Some((frame, (bx, 0.0, bx, by)))
}

/// Puts `hwnd` in its new state without the system's own animation (runs
/// on the action worker). Falls back to the animated call where
/// `SetWindowPlacement` is refused (an elevated window).
pub fn place(hwnd: isize, minimize: bool) {
    let hwnd = HWND(hwnd as _);
    let mut placement = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    let placed = unsafe {
        GetWindowPlacement(hwnd, &mut placement).is_ok() && {
            if minimize {
                if IsZoomed(hwnd).as_bool() {
                    placement.flags |= WPF_RESTORETOMAXIMIZED;
                }
                placement.showCmd = SW_MINIMIZE.0 as u32;
            } else if placement.flags.0 & WPF_RESTORETOMAXIMIZED.0 != 0 {
                placement.showCmd = SW_SHOWMAXIMIZED.0 as u32;
            } else {
                placement.showCmd = SW_RESTORE.0 as u32;
            }
            SetWindowPlacement(hwnd, &placement).is_ok()
        }
    };
    if !placed {
        unsafe {
            let _ = ShowWindowAsync(hwnd, if minimize { SW_MINIMIZE } else { SW_RESTORE });
        }
    }
}

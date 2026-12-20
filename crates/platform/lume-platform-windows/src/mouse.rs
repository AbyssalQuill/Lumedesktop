//! The one low-level mouse hook, for two watches: clicks outside Lume
//! while a dock is summoned, and the pointer pushed against the summon
//! edge (`dock_summon_edge.h`). It is installed only while a watch is on,
//! runs on the UI thread between messages and only posts, so it never
//! delays the pointer.

use std::cell::RefCell;

use lume_geometry::{Edge, Point, Rect, edge_band};
use lume_platform::MonitorId;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON, VK_XBUTTON1, VK_XBUTTON2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GA_ROOT, GetAncestor, GetClassNameW, GetCursorPos, GetWindowThreadProcessId,
    HC_ACTION, HHOOK, KillTimer, MSLLHOOKSTRUCT, PostMessageW, SetTimer, SetWindowsHookExW,
    UnhookWindowsHookEx, WH_MOUSE_LL, WM_APP, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEMOVE,
    WM_RBUTTONDOWN, WM_XBUTTONDOWN, WindowFromPoint,
};

use crate::monitors::Display;
use crate::util::from_wide;

/// Posted by the hook: a click outside Lume.
pub const WM_OUTSIDE_CLICK: u32 = WM_APP + 3;
/// Posted by the hook: the summon edge of monitor `wparam` was reached.
pub const WM_EDGE: u32 = WM_APP + 4;
/// The rest before a band beside the taskbar counts.
pub const TIMER_EDGE: usize = 3;
const EDGE_DWELL_MS: u32 = 150;

#[derive(Debug, Default)]
struct State {
    hook: Option<HHOOK>,
    owner: isize,
    /// Features watching for outside clicks (each `on` needs its `off`).
    outside: u32,
    edge: Option<Edge>,
    /// Per monitor: its band and whether the pointer must rest there.
    bands: Vec<(MonitorId, Rect, bool)>,
    /// In a band now: a summon needs the pointer to arrive, not stay.
    touching: bool,
    /// A band waiting out its rest.
    pending: Option<usize>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// Watches for clicks outside Lume ([`WM_OUTSIDE_CLICK`]).
pub fn watch_outside(owner: HWND, on: bool) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.owner = owner.0 as isize;
        s.outside = if on {
            s.outside + 1
        } else {
            s.outside.saturating_sub(1)
        };
        update(&mut s);
    });
}

/// Watches `edge` of every display ([`WM_EDGE`]), or stops.
pub fn watch_edge(owner: HWND, edge: Option<Edge>, displays: &[Display]) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.owner = owner.0 as isize;
        s.edge = edge;
        bands(&mut s, displays);
        update(&mut s);
    });
}

/// The displays changed: the bands follow.
pub fn displays_changed(displays: &[Display]) {
    STATE.with(|s| bands(&mut s.borrow_mut(), displays));
}

fn bands(s: &mut State, displays: &[Display]) {
    s.bands = match s.edge {
        Some(edge) => displays
            .iter()
            .map(|d| {
                let (band, rest) = edge_band(d.physical, d.work, edge);
                (d.info.id, band, rest)
            })
            .collect(),
        None => Vec::new(),
    };
    cancel(s);
    // Already at the edge when the watch starts: wait for it to leave.
    let mut at = POINT::default();
    s.touching = unsafe { GetCursorPos(&mut at) }.is_err() || band_at(s, at).is_some();
}

fn update(s: &mut State) {
    let wanted = s.outside > 0 || s.edge.is_some();
    match (wanted, s.hook) {
        (true, None) => {
            s.hook =
                unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(hook), Some(crate::instance()), 0) }
                    .map_err(|e| crate::log(&format!("mouse hook failed: {e}")))
                    .ok();
        }
        (false, Some(h)) => {
            unsafe {
                let _ = UnhookWindowsHookEx(h);
            }
            s.hook = None;
        }
        _ => {}
    }
}

fn band_at(s: &State, at: POINT) -> Option<usize> {
    let p = Point::new(at.x as f32, at.y as f32);
    s.bands.iter().position(|(_, band, _)| band.contains(p))
}

fn cancel(s: &mut State) {
    if s.pending.take().is_some() {
        unsafe {
            let _ = KillTimer(Some(HWND(s.owner as _)), TIMER_EDGE);
        }
    }
}

fn buttons_down() -> bool {
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2]
        .iter()
        .any(|&k| unsafe { GetAsyncKeyState(i32::from(k.0)) } < 0)
}

/// Whether `at` is on the taskbar (shown or slid out from hiding).
fn over_taskbar(at: POINT) -> bool {
    let root = unsafe { GetAncestor(WindowFromPoint(at), GA_ROOT) };
    let mut buf = [0u16; 32];
    let n = unsafe { GetClassNameW(root, &mut buf) };
    matches!(
        from_wide(&buf[..n.max(0) as usize]).as_str(),
        "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
    )
}

fn post(owner: isize, msg: u32, wparam: usize) {
    unsafe {
        let _ = PostMessageW(Some(HWND(owner as _)), msg, WPARAM(wparam), LPARAM(0));
    }
}

/// The pointer moved to `at` (physical screen pixels).
fn moved(s: &mut State, at: POINT) {
    let target = band_at(s, at);
    let arrived = target.is_some() && !s.touching;
    s.touching = target.is_some();
    if s.pending.is_some() && s.pending != target {
        cancel(s);
    }
    let Some(i) = target.filter(|_| arrived) else {
        return;
    };
    if buttons_down() || over_taskbar(at) {
        return;
    }
    if s.bands[i].2 {
        s.pending = Some(i);
        unsafe { SetTimer(Some(HWND(s.owner as _)), TIMER_EDGE, EDGE_DWELL_MS, None) };
    } else {
        post(s.owner, WM_EDGE, s.bands[i].0.0 as usize);
    }
}

/// The rest beside the taskbar is over: the monitor, if the pointer is
/// still there.
pub fn rested() -> Option<MonitorId> {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let i = s.pending.take()?;
        let mut at = POINT::default();
        unsafe { GetCursorPos(&mut at) }.ok()?;
        (band_at(&s, at) == Some(i) && !buttons_down() && !over_taskbar(at)).then(|| s.bands[i].0)
    })
}

/// Whether a press at `at` landed outside every window of this process.
fn outside(at: POINT) -> bool {
    let root = unsafe { GetAncestor(WindowFromPoint(at), GA_ROOT) };
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(root, Some(&mut pid)) };
    root.is_invalid() || pid != unsafe { GetCurrentProcessId() }
}

unsafe extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for HC_ACTION, lparam points at an MSLLHOOKSTRUCT.
        let at = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) }.pt;
        let msg = wparam.0 as u32;
        // A reentrant call (a message pumped while the state is borrowed)
        // is skipped rather than blocked.
        STATE.with(|s| {
            let Ok(mut s) = s.try_borrow_mut() else {
                return;
            };
            match msg {
                WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN => {
                    cancel(&mut s);
                    if s.outside > 0 && outside(at) {
                        post(s.owner, WM_OUTSIDE_CLICK, 0);
                    }
                }
                WM_MOUSEMOVE if s.edge.is_some() => moved(&mut s, at),
                _ => {}
            }
        });
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

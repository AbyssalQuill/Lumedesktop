//! Lume's Windows backend: runs an [`App`] with real windows.
//!
//! * `surface`: windows + DirectComposition per Lume surface.
//! * `gfx`, `svg`: Direct2D scene renderer and glyph rasterizing.
//! * `clock`: frame pacing that sleeps while idle.
//! * `mouse`: the low-level mouse hook (outside clicks, the summon edge).
//! * `system`, `controls`, `wlan`, `wmi`, `privacy`: the control center's
//!   switches and levels, read on a worker only while it is open.
//! * `performance`: the load reading, sampled on its own thread while asked.
//! * `genie`: windows pouring into and out of dock icons (D42).
//! * `worker`, `programs`, `shell`, `backdrop`: slow work off the UI thread.
//! * `text_input`: keys, typed text, the IME and the clipboard.
//! * `apps`, `menus`, `tray`, `drop`, `zorder`: the rest of `Host`.
//!
//! Event flow: window procedures never call the app. They queue messages;
//! the loop in [`run`] hands them to the app one at a time. The only
//! exception is file dragging, whose `DragOver` needs an answer at once.
#![cfg(windows)]

mod activate;
mod app_icon;
mod appbar;
mod apps;
mod backdrop;
mod clock;
mod clockwall;
mod controls;
mod drop;
mod genie;
mod gfx;
mod host;
mod material;
mod media;
mod menus;
mod monitors;
mod mouse;
mod net;
mod notices;
mod performance;
mod privacy;
mod programs;
mod shell;
mod surface;
mod svg;
mod system;
mod taskbar;
mod text_input;
mod tray;
mod util;
mod wallpaper;
mod wlan;
mod wmi;
mod worker;
mod zorder;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};

use lume_geometry::Point;
use lume_platform::{
    App, Button, Event, HotkeyId, MonitorId, PlatformError, PointerEvent, SurfaceId, TimerId,
};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
    VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DispatchMessageW,
    EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, EVENT_OBJECT_NAMECHANGE, EVENT_SYSTEM_FOREGROUND,
    EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, GWL_EXSTYLE, GetClassNameW,
    GetForegroundWindow, GetMessageW, GetWindowLongPtrW, GetWindowRect, HTCLIENT, HTTRANSPARENT,
    IDC_ARROW, KillTimer, LoadCursorW, MA_ACTIVATE, MA_NOACTIVATE, MSG, PostQuitMessage,
    RegisterClassExW, RegisterShellHookWindow, RegisterWindowMessageW, SetTimer, TranslateMessage,
    WINDOW_EX_STYLE, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_CAPTURECHANGED, WM_CLOSE,
    WM_DISPLAYCHANGE, WM_DRAWITEM, WM_ENDSESSION, WM_HOTKEY, WM_INITMENUPOPUP, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MEASUREITEM, WM_MENUCHAR, WM_MOUSEACTIVATE,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR,
    WM_SETTINGCHANGE, WM_TIMECHANGE, WM_TIMER, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_POPUP,
};
use windows_core::w;

use crate::host::WinHost;
use crate::util::from_wide;
use crate::worker::Done;

/// Internal queue entries: app events, and work the loop does with the host.
#[derive(Debug)]
enum Msg {
    App(Event),
    Worker,
    Programs,
    Foreground,
    Monitors,
    Backdrop,
    /// Explorer restarted: shortcut answers may be stale.
    Explorer,
    /// Read the control center's state again.
    SystemTick,
    /// Read the toast list again.
    NoticeTick,
    /// A window flashed on the taskbar.
    Flash(isize),
    /// Look after the wallpaper players.
    WallpaperCheck,
    /// Lume's notification-area icon was clicked (the mouse message).
    AppIcon(isize),
}

struct Runtime {
    host: WinHost,
    app: Box<dyn App>,
}

thread_local! {
    static QUEUE: RefCell<VecDeque<Msg>> = const { RefCell::new(VecDeque::new()) };
    static RUNTIME: RefCell<Option<Runtime>> = const { RefCell::new(None) };
    /// Window → (surface, physical pixels per scene unit), for input.
    static WINDOWS: RefCell<HashMap<isize, (SurfaceId, f32)>> = RefCell::new(HashMap::new());
    /// Per input window: (tracking leave, releasing capture ourselves).
    static POINTER: RefCell<HashMap<isize, (bool, bool)>> = RefCell::new(HashMap::new());
    static OWNER: Cell<isize> = const { Cell::new(0) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    static SHELL_HOOK: Cell<u32> = const { Cell::new(0) };
    /// The pointer shape each surface asked for ([`Host::set_cursor`]).
    static CURSORS: RefCell<HashMap<SurfaceId, lume_platform::Cursor>> = RefCell::new(HashMap::new());
    static MEASURE: RefCell<Option<*mut gfx::Gfx>> = const { RefCell::new(None) };
}

const TIMER_PROGRAMS: usize = 1;
const TIMER_FOREGROUND: usize = 2;
/// `HSHELL_FLASH`: a window asks for attention.
const HSHELL_FLASH: usize = 0x8006;
/// Timer ids from here up belong to `Host::set_timer`.
pub(crate) const FIRST_APP_TIMER: usize = 0x1000;

fn queue(m: Msg) {
    QUEUE.with(|q| q.borrow_mut().push_back(m));
}

/// Queues an app event.
pub(crate) fn post(event: Event) {
    queue(Msg::App(event));
}

pub(crate) fn log(message: &str) {
    eprintln!("[lume] {message}");
}

pub(crate) fn instance() -> HINSTANCE {
    unsafe { GetModuleHandleW(None) }
        .map(Into::into)
        .unwrap_or_default()
}

pub(crate) fn register_windows(s: &surface::Surface, id: SurfaceId) {
    let k = s.pixels_per_unit();
    WINDOWS.with(|w| {
        let mut w = w.borrow_mut();
        w.insert(s.visual.0 as isize, (id, k));
        if let Some(input) = s.input {
            w.insert(input.0 as isize, (id, k));
        }
    });
}

pub(crate) fn unregister_windows(s: &surface::Surface) {
    WINDOWS.with(|w| {
        let mut w = w.borrow_mut();
        w.remove(&(s.visual.0 as isize));
        if let Some(input) = s.input {
            w.remove(&(input.0 as isize));
        }
    });
}

/// Client pixel → scene point for a surface window.
pub(crate) fn to_scene(hwnd: HWND, x: i32, y: i32) -> Option<Point> {
    WINDOWS.with(|w| {
        w.borrow()
            .get(&(hwnd.0 as isize))
            .map(|&(_, k)| Point::new(x as f32 / k, y as f32 / k))
    })
}

/// Text width through the shared renderer (used from `Host::measure_text`).
pub(crate) fn ink(text: &str, style: &lume_scene::TextStyle) -> lume_scene::TextInk {
    MEASURE.with(|m| match *m.borrow() {
        // SAFETY: as in `measure`.
        Some(gfx) => unsafe { (*gfx).ink(text, style) },
        None => lume_scene::TextInk::default(),
    })
}

/// Shows `cursor` now when the pointer is over `surface`'s input window.
pub(crate) fn set_cursor(surface: SurfaceId, cursor: lume_platform::Cursor, input: Option<HWND>) {
    CURSORS.with(|c| c.borrow_mut().insert(surface, cursor));
    let Some(input) = input else { return };
    let mut at = POINT::default();
    unsafe {
        if windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut at).is_ok()
            && (windows::Win32::UI::WindowsAndMessaging::WindowFromPoint(at) == input
                || windows::Win32::UI::Input::KeyboardAndMouse::GetCapture() == input)
        {
            windows::Win32::UI::WindowsAndMessaging::SetCursor(Some(cursor_handle(cursor)));
        }
    }
}

fn cursor_handle(
    cursor: lume_platform::Cursor,
) -> windows::Win32::UI::WindowsAndMessaging::HCURSOR {
    use lume_platform::Cursor;
    use windows::Win32::UI::WindowsAndMessaging::{
        IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE,
    };
    let id = match cursor {
        Cursor::Arrow => IDC_ARROW,
        Cursor::ResizeNs => IDC_SIZENS,
        Cursor::ResizeEw => IDC_SIZEWE,
        Cursor::ResizeNwse => IDC_SIZENWSE,
        Cursor::ResizeNesw => IDC_SIZENESW,
    };
    unsafe { LoadCursorW(None, id) }.unwrap_or_default()
}

pub(crate) fn forget_cursor(surface: SurfaceId) {
    CURSORS.with(|c| c.borrow_mut().remove(&surface));
}

pub(crate) fn measure(text: &str, size: f32) -> f32 {
    MEASURE.with(|m| match *m.borrow() {
        // SAFETY: points at the host's `Gfx`, alive for the whole run loop,
        // and only used on this thread.
        Some(gfx) => unsafe { (*gfx).measure(text, size) },
        None => text.chars().count() as f32 * size * 0.6,
    })
}

/// Hands `event` to the app right now if it is not already busy (used by
/// file dragging); otherwise queues it.
pub(crate) fn dispatch_now(event: Event) {
    let busy = RUNTIME.with(|r| {
        let Ok(mut guard) = r.try_borrow_mut() else {
            return true;
        };
        let Some(rt) = guard.as_mut() else {
            return true;
        };
        rt.app.event(&mut rt.host, &event);
        false
    });
    if busy {
        post(event);
    }
}

/// Runs `app` until the session ends. Call once, from the main thread.
pub fn run(app: Box<dyn App>) -> Result<(), PlatformError> {
    // One shell per session, shared with the original's name so the C++
    // shell and this one never run side by side (two docks, two
    // taskbar owners). Held until the process ends.
    let _singleton = unsafe {
        windows::Win32::System::Threading::CreateMutexW(
            None,
            true,
            w!("Local\\LumeNativeShell1021"),
        )
    };
    if unsafe { windows::Win32::Foundation::GetLastError() }
        == windows::Win32::Foundation::ERROR_ALREADY_EXISTS
    {
        log("Lume is already running");
        return Ok(());
    }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        OleInitialize(None).map_err(|e| util::os(&e, "OleInitialize"))?;
    }
    register_classes();
    let owner = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("LumeHost"),
            w!("Lume"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance()),
            None,
        )
    }
    .map_err(|e| util::os(&e, "create host window"))?;
    OWNER.set(owner.0 as isize);
    TASKBAR_CREATED.set(unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });
    // Taskbar flashes reach the island as notices (D48).
    unsafe {
        SHELL_HOOK.set(RegisterWindowMessageW(w!("SHELLHOOK")));
        let _ = RegisterShellHookWindow(owner);
    }

    let gfx = gfx::Gfx::new().map_err(|e| util::os(&e, "create graphics devices"))?;
    let workers = worker::Workers::start(owner);
    let clock = clock::Clock::start(owner);
    let mut host = WinHost::new(
        gfx,
        apps::WinApps::new(workers.clone()),
        clock.clone(),
        owner,
    );
    MEASURE.with(|m| *m.borrow_mut() = Some(std::ptr::from_mut(&mut host.gfx)));
    let hooks = install_hooks();
    workers.send(worker::Job::Programs);
    workers.send(worker::Job::Desktop);
    workers.send(worker::Job::Shaders);
    workers.send(worker::Job::Backdrop { full: true });

    let mut app = app;
    app.start(&mut host);
    // Move the host into place only after `start`; re-point the measuring
    // shortcut at its new address.
    RUNTIME.with(|r| *r.borrow_mut() = Some(Runtime { host, app }));
    RUNTIME.with(|r| {
        if let Some(rt) = r.borrow_mut().as_mut() {
            MEASURE.with(|m| *m.borrow_mut() = Some(std::ptr::from_mut(&mut rt.host.gfx)));
        }
    });

    let mut msg = MSG::default();
    loop {
        let got = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if got.0 <= 0 {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        drain();
    }
    post(Event::Exit);
    drain();
    RUNTIME.with(|r| {
        if let Some(rt) = r.borrow_mut().as_mut() {
            rt.host.appbars.clear();
        }
    });
    for hook in hooks {
        unsafe {
            let _ = UnhookWinEvent(hook);
        }
    }
    clock.stop();
    MEASURE.with(|m| *m.borrow_mut() = None);
    RUNTIME.with(|r| *r.borrow_mut() = None);
    Ok(())
}

fn drain() {
    loop {
        let Some(m) = QUEUE.with(|q| q.borrow_mut().pop_front()) else {
            return;
        };
        RUNTIME.with(|r| {
            let mut guard = r.borrow_mut();
            let Some(rt) = guard.as_mut() else { return };
            handle(rt, m);
        });
    }
}

fn handle(rt: &mut Runtime, m: Msg) {
    match m {
        Msg::App(e) => {
            if let Event::Frame { time } = e {
                rt.host.step_genies(time);
            }
            rt.app.event(&mut rt.host, &e);
        }
        Msg::Worker => worker_results(rt),
        Msg::Programs => rt.host.apps.workers.send(worker::Job::Programs),
        Msg::SystemTick => rt.host.system.tick(),
        Msg::NoticeTick => rt.host.notices.tick(),
        Msg::Flash(window) => {
            if rt.host.notices.flash(HWND(window as _), util::now()) {
                rt.app.event(&mut rt.host, &Event::NoticesArrived);
            }
        }
        Msg::Backdrop => rt.host.request_backdrop(),
        Msg::WallpaperCheck => rt.host.wallpapers.check(),
        Msg::AppIcon(mouse) => rt.host.app_icon.callback(LPARAM(mouse)),
        Msg::Explorer => {
            rt.host.app_icon.add();
            rt.host.taskbar.reassert();
            let monitors: Vec<_> = rt.host.displays.iter().map(|d| d.info.clone()).collect();
            rt.host.wallpapers.reattach(&monitors);
            rt.host.apps.invalidate();
            rt.host.apps.workers.send(worker::Job::Desktop);
            rt.app.event(&mut rt.host, &Event::AppsChanged);
        }
        Msg::Monitors => {
            rt.host.refresh_displays();
            let monitors: Vec<_> = rt.host.displays.iter().map(|d| d.info.clone()).collect();
            rt.host.wallpapers.reattach(&monitors);
            rt.host.restack();
            rt.app.event(&mut rt.host, &Event::MonitorsChanged);
        }
        Msg::Foreground => {
            rt.host.restack();
            rt.host.taskbar.reassert();
            for (monitor, active) in fullscreen_changes(&mut rt.host) {
                rt.app
                    .event(&mut rt.host, &Event::Fullscreen { monitor, active });
            }
        }
    }
}

fn worker_results(rt: &mut Runtime) {
    let mut apps_changed = false;
    for done in rt.host.apps.workers.take() {
        match done {
            Done::Described(path, info) => {
                rt.host.apps.described(&path, info);
                apps_changed = true;
            }
            Done::Icon(path, px, pixels) => {
                let bitmap = pixels.and_then(|(w, h, mut p)| rt.host.gfx.bitmap(w, h, &mut p).ok());
                if let Some(id) = rt.host.apps.icon_loaded(&path, px, bitmap.is_some()) {
                    rt.host.gfx.images.insert(id, bitmap.expect("loaded"));
                }
                apps_changed = true;
            }
            Done::Programs(list, windows) => {
                rt.host.apps.windows = windows.into_iter().collect();
                if list != rt.host.apps.programs {
                    rt.host.apps.programs = list;
                    apps_changed = true;
                }
            }
            Done::Backdrop(wallpapers) => {
                rt.host.backdrop_pending = false;
                let device = rt.host.gfx.d3d.clone();
                rt.host.materials.backdrops = wallpapers
                    .into_iter()
                    .map(|w| material::Backdrop {
                        monitor: w.monitor,
                        texture: w.full.and_then(|image| {
                            material::upload(&device, &image)
                                .map_err(|e| log(&format!("wallpaper texture failed: {e}")))
                                .ok()
                        }),
                        atlas: w.atlas,
                    })
                    .collect();
                rt.host.refresh_materials();
                rt.app.event(&mut rt.host, &Event::BackdropChanged);
            }
            Done::Shaders(code) => {
                let pipeline = code.and_then(|code| {
                    material::Pipeline::new(&rt.host.gfx.d3d, &code).map_err(|e| e.to_string())
                });
                match pipeline {
                    Ok(p) => {
                        rt.host.materials.pipeline = Some(p);
                        rt.host.refresh_materials();
                    }
                    Err(e) => log(&format!("glass unavailable, drawing a flat stand-in: {e}")),
                }
            }
            Done::Desktop(items) => {
                if items != rt.host.apps.desktop {
                    rt.host.apps.desktop = items;
                    apps_changed = true;
                }
            }
            Done::Recycled(ok) => rt.app.event(&mut rt.host, &Event::Recycled { ok }),
            Done::System(state, full) => {
                rt.host.system.read_done(*state, full);
                rt.app.event(&mut rt.host, &Event::SystemChanged);
            }
            Done::Media(read) => {
                let gfx = &mut rt.host.gfx;
                let next_image = &mut rt.host.apps.next_image;
                let (changed, released) = rt.host.media.apply(read, |px, mut pixels| {
                    let bitmap = gfx.bitmap(px, px, &mut pixels).ok()?;
                    let id = lume_scene::ImageId(*next_image);
                    *next_image += 1;
                    gfx.images.insert(id, bitmap);
                    Some(id)
                });
                if let Some(id) = released {
                    rt.host.gfx.images.remove(&id);
                }
                if changed {
                    rt.app.event(&mut rt.host, &Event::MediaChanged);
                }
            }
            Done::Wallpaper(identity, result) => {
                rt.host.wallpapers.still_done(&identity, result);
            }
            Done::Toasts(access, toasts) => {
                if rt.host.notices.toasts(access, toasts) {
                    rt.app.event(&mut rt.host, &Event::NoticesArrived);
                }
            }
            Done::Devices(devices, incomplete) => {
                rt.host.system.devices_done(devices, incomplete);
                rt.app.event(&mut rt.host, &Event::SystemChanged);
            }
            Done::Placed(window) => {
                rt.host.genies.placed(window);
                let _ =
                    lume_platform::Apps::focus(&mut rt.host.apps, lume_platform::WindowId(window));
            }
        }
    }
    if apps_changed {
        rt.app.event(&mut rt.host, &Event::AppsChanged);
    }
}

/// Which monitors gained or lost a fullscreen foreground window.
fn fullscreen_changes(host: &mut WinHost) -> Vec<(MonitorId, bool)> {
    let fg = unsafe { GetForegroundWindow() };
    let mut covered = None;
    if !fg.is_invalid() && !WINDOWS.with(|w| w.borrow().contains_key(&(fg.0 as isize))) {
        let mut buf = [0u16; 64];
        let n = unsafe { GetClassNameW(fg, &mut buf) };
        let class = from_wide(&buf[..n.max(0) as usize]);
        let mut r = RECT::default();
        if !matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd")
            && unsafe { GetWindowRect(fg, &mut r) }.is_ok()
        {
            let r = util::rect_from(r);
            covered = host
                .displays
                .iter()
                .find(|d| d.physical == r)
                .map(|d| d.info.id);
            // Exclusive fullscreen games and presentations can run at another
            // resolution, so their window need not match the monitor
            // (#42, #123): ask the shell, and take the monitor under it.
            if covered.is_none() {
                use windows::Win32::UI::Shell::{
                    QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
                    SHQueryUserNotificationState,
                };
                let state = unsafe { SHQueryUserNotificationState() };
                if matches!(state, Ok(s) if s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE)
                {
                    let c = r.center();
                    covered = host
                        .displays
                        .iter()
                        .find(|d| d.physical.contains(c))
                        .map(|d| d.info.id);
                }
            }
        }
    }
    let mut changes = Vec::new();
    for d in &host.displays {
        let active = covered == Some(d.info.id);
        if host.fullscreen.insert(d.info.id, active).unwrap_or(false) != active {
            changes.push((d.info.id, active));
        }
    }
    changes
}

fn register_classes() {
    let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();
    for (name, proc_) in [
        (
            w!("LumeHost"),
            host_proc as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
        ),
        (w!("LumeSurface"), surface_proc),
        (w!("LumeInput"), input_proc),
    ] {
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(proc_),
            hInstance: instance(),
            hCursor: cursor,
            lpszClassName: name,
            ..Default::default()
        };
        unsafe { RegisterClassExW(&class) };
    }
}

fn install_hooks() -> Vec<HWINEVENTHOOK> {
    [
        (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
        (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
        (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
        (EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE),
    ]
    .into_iter()
    .map(|(a, b)| unsafe {
        SetWinEventHook(
            a,
            b,
            None,
            Some(win_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        )
    })
    .filter(|h| !h.is_invalid())
    .collect()
}

unsafe extern "system" fn win_event(
    _: HWINEVENTHOOK,
    event: u32,
    _hwnd: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    // Only whole windows (OBJID_WINDOW, CHILDID_SELF).
    if object != 0 || child != 0 {
        return;
    }
    let owner = HWND(OWNER.get() as _);
    // Debounced like the original: 40 ms around minimize, 250 ms otherwise.
    let delay = if (EVENT_SYSTEM_MINIMIZESTART..=EVENT_SYSTEM_MINIMIZEEND).contains(&event) {
        40
    } else {
        250
    };
    unsafe {
        SetTimer(Some(owner), TIMER_PROGRAMS, delay, None);
        if event == EVENT_SYSTEM_FOREGROUND || event == EVENT_SYSTEM_MINIMIZEEND {
            SetTimer(Some(owner), TIMER_FOREGROUND, 60, None);
        }
    }
}

unsafe extern "system" fn host_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if matches!(
        msg,
        WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR
    ) {
        if let Some(r) = menus::forward(msg, wparam, lparam) {
            return r;
        }
    }
    match msg {
        clock::WM_FRAME => post(Event::Frame { time: util::now() }),
        worker::WM_WORKER => queue(Msg::Worker),
        WM_TIMER => {
            unsafe {
                let _ = KillTimer(Some(hwnd), wparam.0);
            }
            match wparam.0 {
                TIMER_PROGRAMS => queue(Msg::Programs),
                TIMER_FOREGROUND => queue(Msg::Foreground),
                system::TIMER_SYSTEM => queue(Msg::SystemTick),
                notices::TIMER_NOTICES => queue(Msg::NoticeTick),
                wallpaper::TIMER_WALLPAPER => queue(Msg::WallpaperCheck),
                mouse::TIMER_EDGE => {
                    if let Some(monitor) = mouse::rested() {
                        post(Event::EdgeTouched { monitor });
                    }
                }
                id if id >= FIRST_APP_TIMER => post(Event::Timer(TimerId(id as u32))),
                _ => {}
            }
        }
        app_icon::WM_APP_ICON => queue(Msg::AppIcon(lparam.0)),
        WM_HOTKEY => post(Event::Hotkey(HotkeyId(wparam.0 as u32))),
        mouse::WM_OUTSIDE_CLICK => post(Event::OutsideClick),
        mouse::WM_EDGE => post(Event::EdgeTouched {
            monitor: MonitorId(wparam.0 as u64),
        }),
        WM_SETTINGCHANGE => match wparam.0 as u32 {
            0x14 => queue(Msg::Backdrop), // SPI_SETDESKWALLPAPER
            0x2F => queue(Msg::Monitors), // SPI_SETWORKAREA
            _ => post(Event::SystemSettingsChanged),
        },
        WM_DISPLAYCHANGE => queue(Msg::Monitors),
        WM_TIMECHANGE => post(Event::TimeChanged),
        WM_CLOSE | WM_ENDSESSION => unsafe { PostQuitMessage(0) },
        m if m != 0 && m == SHELL_HOOK.get() => {
            if wparam.0 == HSHELL_FLASH {
                queue(Msg::Flash(lparam.0));
            }
        }
        m if m != 0 && m == TASKBAR_CREATED.get() => {
            // Explorer restarted: work areas and the desktop host changed.
            queue(Msg::Monitors);
            queue(Msg::Programs);
            queue(Msg::Explorer);
        }
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}

unsafe extern "system" fn surface_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn signed(lparam: LPARAM) -> (i32, i32) {
    (
        i32::from(lparam.0 as u16 as i16),
        i32::from((lparam.0 >> 16) as u16 as i16),
    )
}

unsafe extern "system" fn input_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let key = hwnd.0 as isize;
    let Some((surface, _)) = WINDOWS.with(|w| w.borrow().get(&key).copied()) else {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    if msg == WM_SETCURSOR && (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
        let cursor = CURSORS.with(|c| c.borrow().get(&surface).copied());
        if let Some(cursor) = cursor.filter(|c| *c != lume_platform::Cursor::Arrow) {
            unsafe {
                windows::Win32::UI::WindowsAndMessaging::SetCursor(Some(cursor_handle(cursor)))
            };
            return LRESULT(1);
        }
    }
    let send = |event: PointerEvent, x: i32, y: i32| {
        let position = to_scene(hwnd, x, y).unwrap_or_default();
        post(Event::Pointer {
            surface,
            position,
            event,
            modifiers: util::modifiers(),
        });
    };
    let (x, y) = signed(lparam);
    let state =
        |f: &dyn Fn(&mut (bool, bool))| POINTER.with(|p| f(p.borrow_mut().entry(key).or_default()));
    if let Some(result) = text_input::handle(hwnd, surface, msg, wparam, lparam) {
        return result;
    }
    match msg {
        WM_MOUSEACTIVATE => {
            // Keyboard surfaces activate on click; the rest never do.
            let style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
            if style & WS_EX_NOACTIVATE.0 as isize != 0 {
                return LRESULT(MA_NOACTIVATE as isize);
            }
            return LRESULT(MA_ACTIVATE as isize);
        }
        WM_MOUSEMOVE => {
            state(&|s| {
                if !s.0 {
                    let mut t = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    s.0 = unsafe { TrackMouseEvent(&mut t) }.is_ok();
                }
            });
            if wparam.0 & 0x13 != 0 && unsafe { GetAsyncKeyState(i32::from(VK_ESCAPE.0)) } < 0 {
                // Esc while dragging cancels, like the original.
                state(&|s| s.1 = true);
                unsafe {
                    let _ = ReleaseCapture();
                }
                send(PointerEvent::Cancel, x, y);
            } else {
                send(PointerEvent::Move, x, y);
            }
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            unsafe { SetCapture(hwnd) };
            let b = match msg {
                WM_LBUTTONDOWN => Button::Primary,
                WM_RBUTTONDOWN => Button::Secondary,
                _ => Button::Middle,
            };
            send(PointerEvent::Down(b), x, y);
        }
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
            state(&|s| s.1 = true);
            unsafe {
                let _ = ReleaseCapture();
            }
            let b = match msg {
                WM_LBUTTONUP => Button::Primary,
                WM_RBUTTONUP => Button::Secondary,
                _ => Button::Middle,
            };
            send(PointerEvent::Up(b), x, y);
        }
        WM_CAPTURECHANGED => {
            let ours =
                POINTER.with(|p| std::mem::take(&mut p.borrow_mut().entry(key).or_default().1));
            if !ours {
                send(PointerEvent::Cancel, x, y);
            }
        }
        WM_MOUSELEAVE => {
            state(&|s| s.0 = false);
            send(PointerEvent::Leave, x, y);
        }
        WM_MOUSEWHEEL => {
            // Wheel messages carry screen coordinates.
            let mut p = POINT { x, y };
            unsafe {
                let _ = ScreenToClient(hwnd, &mut p);
            }
            let delta = f32::from((wparam.0 >> 16) as u16 as i16) / 120.0;
            send(PointerEvent::Scroll { dx: 0.0, dy: delta }, p.x, p.y);
        }
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}

//! Wallpapers (D51).
//!
//! * Stills become the monitor's system wallpaper: fitted to the monitor
//!   over black on a worker, saved as a JPEG under the cache and set with
//!   `IDesktopWallpaper`. Nothing of Lume's runs for them, and the lock
//!   screen, Win+D and Explorer restarts show the same picture (#61). The
//!   system's own wallpaper is remembered before the first change and put
//!   back when Lume's is cleared.
//! * Moving wallpapers play in one `mpv` per monitor (`wallpaper-runtime\
//!   mpv.exe` next to `lume.exe`, as before), drawing into a child window
//!   behind the icons (`mpv_process_controller.cpp`). Players belong to a
//!   job object, so they end with Lume. Each monitor recovers on its own: a
//!   player that exits is restarted up to three times (#31, #58).

use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

use lume_geometry::Rect;
use lume_material::placement::Fit;
use lume_platform::{Monitor, WallpaperKind, WallpaperSpec, WallpaperStatus, Wallpapers};
use windows::Win32::Foundation::{GENERIC_WRITE, HANDLE, HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::MapWindowPoints;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatJpeg, GUID_WICPixelFormat24bppBGR,
    IWICImagingFactory, WICBitmapEncoderNoCache,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CLSCTX_INPROC_SERVER, CoCreateInstance, IStream};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::Shell::{DWPOS_FILL, DesktopWallpaper, IDesktopWallpaper};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, EnumWindows, FindWindowExW, FindWindowW,
    GWL_EXSTYLE, GetSystemMetrics, GetWindowLongPtrW, LWA_ALPHA, RegisterClassExW,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SMTO_ABORTIFHUNG,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SendMessageTimeoutW, SetLayeredWindowAttributes,
    SetTimer, SetWindowPos, WNDCLASSEXW, WS_CHILD, WS_CLIPSIBLINGS, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_VISIBLE,
};
use windows_core::{BOOL, Interface, PCWSTR, w};

use crate::util::wide;
use crate::worker::Job;

pub const TIMER_WALLPAPER: usize = 6;
const CHECK_MS: u32 = 5000;
const MAX_RESTARTS: u8 = 3;

// ---- the desktop behind the icons --------------------------------------------

/// Where wallpaper windows go: Explorer's `WorkerW` behind the icons, or,
/// on builds that raised the desktop into `Progman`, `Progman` itself just
/// under the icons' view.
#[derive(Debug, Clone, Copy)]
struct Desktop {
    parent: HWND,
    view: Option<HWND>,
    raised: bool,
}

fn desktop() -> Option<Desktop> {
    let progman = unsafe { FindWindowW(w!("Progman"), None) }.ok()?;
    let find = || {
        let mut found: (Option<HWND>, Option<HWND>) = (None, None);
        unsafe extern "system" fn each(top: HWND, data: LPARAM) -> BOOL {
            let found = unsafe { &mut *(data.0 as *mut (Option<HWND>, Option<HWND>)) };
            if let Ok(view) =
                unsafe { FindWindowExW(Some(top), None, w!("SHELLDLL_DefView"), None) }
            {
                found.0 = Some(view);
                found.1 = unsafe { FindWindowExW(None, Some(top), w!("WorkerW"), None) }.ok();
            }
            BOOL(1)
        }
        unsafe {
            let _ = EnumWindows(Some(each), LPARAM(&raw mut found as isize));
        }
        let view = found.0.or_else(|| unsafe {
            FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), None).ok()
        });
        let raised = unsafe { GetWindowLongPtrW(progman, GWL_EXSTYLE) } as u32
            & WS_EX_NOREDIRECTIONBITMAP.0
            != 0;
        if raised
            && view.is_some()
            && unsafe { FindWindowExW(Some(progman), None, w!("WorkerW"), None) }.is_ok()
        {
            return Some(Desktop {
                parent: progman,
                view,
                raised: true,
            });
        }
        found.1.map(|worker| Desktop {
            parent: worker,
            view,
            raised: false,
        })
    };
    find().or_else(|| {
        // Ask Explorer to split off the WorkerW, then look again.
        unsafe {
            let _ = SendMessageTimeoutW(
                progman,
                0x052C,
                WPARAM(0xD),
                LPARAM(1),
                SMTO_ABORTIFHUNG,
                1000,
                None,
            );
        }
        find()
    })
}

unsafe extern "system" fn host_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn host_class() -> PCWSTR {
    static REGISTERED: std::sync::Once = std::sync::Once::new();
    let name = w!("LumeWallpaperHost");
    REGISTERED.call_once(|| unsafe {
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(host_proc),
            hInstance: crate::instance(),
            lpszClassName: name,
            ..Default::default()
        };
        RegisterClassExW(&class);
    });
    name
}

/// A child window over `physical` (screen pixels) inside the desktop.
fn host_window(physical: Rect) -> Option<HWND> {
    let d = desktop()?;
    let mut corners = [
        POINT {
            x: physical.x() as i32,
            y: physical.y() as i32,
        },
        POINT {
            x: physical.right() as i32,
            y: physical.bottom() as i32,
        },
    ];
    unsafe { MapWindowPoints(None, Some(d.parent), &mut corners) };
    let ex = if d.raised {
        WS_EX_NOACTIVATE | WS_EX_LAYERED
    } else {
        WS_EX_NOACTIVATE
    };
    let hwnd = unsafe {
        CreateWindowExW(
            ex,
            host_class(),
            w!("Lume Wallpaper"),
            WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
            corners[0].x,
            corners[0].y,
            corners[1].x - corners[0].x,
            corners[1].y - corners[0].y,
            Some(d.parent),
            None,
            Some(crate::instance()),
            None,
        )
    }
    .ok()?;
    unsafe {
        if d.raised {
            let _ = SetLayeredWindowAttributes(hwnd, Default::default(), 255, LWA_ALPHA);
            // Just under the icons' view, above Explorer's own wallpaper.
            if let Some(view) = d.view {
                let _ = SetWindowPos(
                    hwnd,
                    Some(view),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }
    Some(hwnd)
}

// ---- stills (on a worker) -----------------------------------------------------

fn virtual_screen() -> Rect {
    unsafe {
        Rect::new(
            GetSystemMetrics(SM_XVIRTUALSCREEN) as f32,
            GetSystemMetrics(SM_YVIRTUALSCREEN) as f32,
            GetSystemMetrics(SM_CXVIRTUALSCREEN) as f32,
            GetSystemMetrics(SM_CYVIRTUALSCREEN) as f32,
        )
    }
}

/// `IDesktopWallpaper` and the id of the monitor at `physical`.
fn system_monitor(physical: Rect) -> Option<(IDesktopWallpaper, Vec<u16>)> {
    let wallpaper: IDesktopWallpaper =
        unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL) }.ok()?;
    let count = unsafe { wallpaper.GetMonitorDevicePathCount() }.ok()?;
    for i in 0..count {
        let Ok(id) = (unsafe { wallpaper.GetMonitorDevicePathAt(i) }) else {
            continue;
        };
        let text = unsafe { id.to_string() }.unwrap_or_default();
        unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(id.0.cast())) };
        let id = wide(&text);
        if let Ok(r) = unsafe { wallpaper.GetMonitorRECT(PCWSTR(id.as_ptr())) }
            && crate::util::rect_from(r) == physical
        {
            return Some((wallpaper, id));
        }
    }
    None
}

/// Where the system's own wallpapers are remembered, by monitor identity.
fn originals_path(cache: &Path) -> PathBuf {
    cache.join("system-wallpapers.json")
}

fn originals(cache: &Path) -> HashMap<String, String> {
    std::fs::read(originals_path(cache))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save_originals(cache: &Path, map: &HashMap<String, String>) {
    if let Ok(text) = serde_json::to_vec_pretty(map) {
        let _ = std::fs::write(originals_path(cache), text);
    }
}

/// Writes opaque BGRA pixels as a JPEG.
fn write_jpeg(wic: &IWICImagingFactory, path: &Path, w: u32, h: u32, bgra: &[u8]) -> Option<()> {
    let mut bgr = Vec::with_capacity((w * h * 3) as usize);
    for px in bgra.chunks_exact(4) {
        bgr.extend_from_slice(&px[..3]);
    }
    let name = wide(path);
    unsafe {
        let stream = wic.CreateStream().ok()?;
        stream
            .InitializeFromFilename(PCWSTR(name.as_ptr()), GENERIC_WRITE.0)
            .ok()?;
        let encoder = wic
            .CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())
            .ok()?;
        let stream: IStream = stream.cast().ok()?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache).ok()?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, &mut None).ok()?;
        let frame = frame?;
        frame.Initialize(None).ok()?;
        frame.SetSize(w, h).ok()?;
        let mut format = GUID_WICPixelFormat24bppBGR;
        frame.SetPixelFormat(&mut format).ok()?;
        frame.WritePixels(h, w * 3, &bgr).ok()?;
        frame.Commit().ok()?;
        encoder.Commit().ok()?;
    }
    Some(())
}

/// Shows a still on the monitor at `physical` as its system wallpaper.
pub fn set_still(
    identity: &str,
    path: &Path,
    cover: bool,
    physical: Rect,
    cache: &Path,
) -> Result<(), String> {
    let (system, id) = system_monitor(physical).ok_or("找不到这块屏幕")?;
    let frames = cache.join("frames");
    std::fs::create_dir_all(&frames).map_err(|e| e.to_string())?;
    // Remember the system's own picture before the first change.
    let mut saved = originals(cache);
    if !saved.contains_key(identity)
        && let Ok(current) = unsafe { system.GetWallpaper(PCWSTR(id.as_ptr())) }
    {
        let text = unsafe { current.to_string() }.unwrap_or_default();
        unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(current.0.cast())) };
        if !text.starts_with(&*frames.to_string_lossy()) {
            saved.insert(identity.to_owned(), text);
            save_originals(cache, &saved);
        }
    }
    let wic: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
            .map_err(|e| e.to_string())?;
    let fit = if cover { Fit::Fill } else { Fit::Fit };
    let image = crate::backdrop::place(
        &wic,
        &path.to_string_lossy(),
        fit,
        physical,
        virtual_screen(),
        [0, 0, 0],
    )
    .ok_or("读不了这张图片")?;
    // A new name each time: Explorer caches pictures by path.
    let prefix = format!("display-{identity}-");
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let frame = frames.join(format!("{prefix}{stamp}.jpg"));
    write_jpeg(&wic, &frame, image.width, image.height, &image.pixels).ok_or("保存壁纸失败")?;
    let target = wide(&frame);
    unsafe {
        let _ = system.SetPosition(DWPOS_FILL);
        system
            .SetWallpaper(PCWSTR(id.as_ptr()), PCWSTR(target.as_ptr()))
            .map_err(|e| e.to_string())?;
    }
    // Older frames of this monitor are no longer shown.
    if let Ok(dir) = std::fs::read_dir(&frames) {
        for entry in dir.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(&prefix) && entry.path() != frame {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    Ok(())
}

/// Puts the system's own wallpaper back on the monitor at `physical`.
pub fn restore(identity: &str, physical: Rect, cache: &Path) -> Result<(), String> {
    let mut saved = originals(cache);
    let Some(original) = saved.remove(identity) else {
        return Ok(());
    };
    let (system, id) = system_monitor(physical).ok_or("找不到这块屏幕")?;
    let target = wide(&original);
    unsafe { system.SetWallpaper(PCWSTR(id.as_ptr()), PCWSTR(target.as_ptr())) }
        .map_err(|e| e.to_string())?;
    save_originals(cache, &saved);
    Ok(())
}

// ---- the UI side --------------------------------------------------------------

#[derive(Debug)]
struct Player {
    child: Child,
    host: HWND,
    pipe: String,
    restarts: u8,
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.child.kill();
        unsafe {
            let _ = DestroyWindow(self.host);
        }
    }
}

#[derive(Debug, Default)]
struct Entry {
    spec: Option<WallpaperSpec>,
    physical: Rect,
    status: WallpaperStatus,
    player: Option<Player>,
    /// A still of Lume's is the system wallpaper.
    still: bool,
}

#[derive(Debug)]
pub struct WinWallpapers {
    workers: crate::worker::Workers,
    owner: isize,
    entries: HashMap<String, Entry>,
    mpv: PathBuf,
    cache: PathBuf,
    job: Option<HANDLE>,
}

fn physical(m: &Monitor) -> Rect {
    let k = m.scale.0;
    let b = m.bounds;
    Rect::new(
        b.x().round(),
        b.y().round(),
        (b.width() * k).round(),
        (b.height() * k).round(),
    )
}

/// A job whose players die with it (when Lume ends, however it ends).
fn job() -> Option<HANDLE> {
    unsafe {
        let job = CreateJobObjectW(None, PCWSTR::null()).ok()?;
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
        .ok()?;
        Some(job)
    }
}

impl WinWallpapers {
    pub fn new(workers: crate::worker::Workers, owner: HWND) -> Self {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_default();
        let cache = std::env::var_os("LOCALAPPDATA")
            .map_or_else(|| PathBuf::from("."), PathBuf::from)
            .join("Lume")
            .join("cache")
            .join("wallpaper");
        Self {
            workers,
            owner: owner.0 as isize,
            entries: HashMap::new(),
            mpv: exe_dir.join("wallpaper-runtime").join("mpv.exe"),
            cache,
            job: None,
        }
    }

    fn pipe(identity: &str) -> String {
        format!(r"\\.\pipe\lume-mpv-{identity}")
    }

    fn spawn(&mut self, identity: &str, spec: &WallpaperSpec, host: HWND) -> Result<Child, String> {
        if !self.mpv.is_file() {
            return Err("缺少视频播放组件（wallpaper-runtime\\mpv.exe）".into());
        }
        let mut args: Vec<String> = [
            "--no-config",
            "--no-terminal",
            "--title=Lume Wallpaper",
            "--msg-level=all=warn",
            "--loop-file=inf",
            "--keep-open=yes",
            "--image-display-duration=inf",
            "--demuxer-max-bytes=8MiB",
            "--demuxer-max-back-bytes=2MiB",
            "--media-controls=no",
            "--force-window=yes",
            "--no-border",
            "--cursor-autohide=no",
            "--stop-screensaver=no",
            "--input-default-bindings=no",
            "--input-cursor=no",
            "--no-osc",
            "--autoload-files=no",
            "--ytdl=no",
            "--load-scripts=no",
            "--keepaspect=yes",
            "--hwdec=auto-safe",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        args.push(format!(
            "--panscan={}",
            if spec.cover { "1.0" } else { "0.0" }
        ));
        if spec.volume == 0 {
            args.extend(["--audio=no".into(), "--mute=yes".into()]);
        } else {
            args.extend([format!("--volume={}", spec.volume), "--mute=no".into()]);
        }
        if spec.paused {
            args.push("--pause=yes".into());
        }
        args.push(format!("--input-ipc-server={}", Self::pipe(identity)));
        args.push(format!("--wid={}", host.0 as isize));
        args.push("--".into());
        let child = Command::new(&self.mpv)
            .args(&args)
            .arg(&spec.path)
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()
            .map_err(|e| e.to_string())?;
        if self.job.is_none() {
            self.job = job();
        }
        if let Some(job) = self.job {
            use std::os::windows::io::AsRawHandle;
            unsafe {
                let _ = AssignProcessToJobObject(job, HANDLE(child.as_raw_handle()));
            }
        }
        Ok(child)
    }

    fn start_player(&mut self, identity: &str) {
        let Some(entry) = self.entries.get(identity) else {
            return;
        };
        let (Some(spec), rect) = (entry.spec.clone(), entry.physical) else {
            return;
        };
        let restarts = entry.player.as_ref().map_or(0, |p| p.restarts);
        if let Some(e) = self.entries.get_mut(identity) {
            e.player = None;
        }
        let Some(host) = host_window(rect) else {
            self.set_status(identity, WallpaperStatus::Failed("找不到桌面".into()));
            return;
        };
        match self.spawn(identity, &spec, host) {
            Ok(child) => {
                let paused = spec.paused;
                if let Some(e) = self.entries.get_mut(identity) {
                    e.player = Some(Player {
                        child,
                        host,
                        pipe: Self::pipe(identity),
                        restarts,
                    });
                }
                self.set_status(
                    identity,
                    if paused {
                        WallpaperStatus::Paused
                    } else {
                        WallpaperStatus::Showing
                    },
                );
                unsafe { SetTimer(Some(HWND(self.owner as _)), TIMER_WALLPAPER, CHECK_MS, None) };
            }
            Err(e) => {
                unsafe {
                    let _ = DestroyWindow(host);
                }
                self.set_status(identity, WallpaperStatus::Failed(e));
            }
        }
    }

    fn set_status(&mut self, identity: &str, status: WallpaperStatus) {
        if let Some(e) = self.entries.get_mut(identity)
            && e.status != status
        {
            e.status = status;
            crate::post(lume_platform::Event::WallpaperChanged);
        }
    }

    /// A worker finished a still.
    pub fn still_done(&mut self, identity: &str, result: Result<(), String>) {
        let status = match result {
            Ok(()) => {
                if let Some(e) = self.entries.get_mut(identity) {
                    e.still = e.spec.is_some();
                }
                if self.entries.get(identity).is_some_and(|e| e.spec.is_some()) {
                    WallpaperStatus::Showing
                } else {
                    WallpaperStatus::Off
                }
            }
            Err(e) => {
                crate::log(&format!("wallpaper: {e}"));
                WallpaperStatus::Failed(e)
            }
        };
        self.set_status(identity, status);
    }

    /// Every five seconds while players run: restart one that exited.
    pub fn check(&mut self) {
        let mut dead = Vec::new();
        for (id, e) in &mut self.entries {
            if let Some(p) = &mut e.player
                && !matches!(p.child.try_wait(), Ok(None))
            {
                dead.push((id.clone(), p.restarts));
            }
        }
        for (id, restarts) in dead {
            if restarts >= MAX_RESTARTS {
                if let Some(e) = self.entries.get_mut(&id) {
                    e.player = None;
                }
                self.set_status(&id, WallpaperStatus::Failed("视频播放器反复退出".into()));
                continue;
            }
            if let Some(p) = self.entries.get_mut(&id).and_then(|e| e.player.as_mut()) {
                p.restarts += 1;
            }
            self.start_player(&id);
        }
        if self.entries.values().any(|e| e.player.is_some()) {
            unsafe { SetTimer(Some(HWND(self.owner as _)), TIMER_WALLPAPER, CHECK_MS, None) };
        }
    }

    /// Explorer restarted (the desktop windows are new) or monitors moved:
    /// start players again and refit stills.
    pub fn reattach(&mut self, monitors: &[Monitor]) {
        let ids: Vec<String> = self.entries.keys().cloned().collect();
        for id in ids {
            let Some(m) = monitors.iter().find(|m| m.identity == id) else {
                self.entries.remove(&id);
                continue;
            };
            let spec = self.entries[&id].spec.clone();
            if let Some(e) = self.entries.get_mut(&id) {
                e.physical = physical(m);
            }
            match spec {
                Some(s) if s.kind == WallpaperKind::Moving => self.start_player(&id),
                Some(s) => self.send_still(&id, &s),
                None => {}
            }
        }
    }

    fn send_still(&self, identity: &str, spec: &WallpaperSpec) {
        let Some(e) = self.entries.get(identity) else {
            return;
        };
        self.workers.send(Job::WallpaperStill {
            identity: identity.to_owned(),
            path: spec.path.clone(),
            cover: spec.cover,
            physical: e.physical,
            cache: self.cache.clone(),
        });
    }
}

impl Wallpapers for WinWallpapers {
    fn show(&mut self, monitor: &Monitor, spec: Option<WallpaperSpec>) {
        let id = monitor.identity.clone();
        let entry = self.entries.entry(id.clone()).or_default();
        entry.physical = physical(monitor);
        entry.player = None;
        let was_still = entry.still;
        entry.spec.clone_from(&spec);
        match spec {
            None => {
                entry.status = WallpaperStatus::Off;
                if was_still {
                    entry.still = false;
                    self.workers.send(Job::WallpaperRestore {
                        identity: id.clone(),
                        physical: entry.physical,
                        cache: self.cache.clone(),
                    });
                }
                crate::post(lume_platform::Event::WallpaperChanged);
            }
            Some(s) if s.kind == WallpaperKind::Still => {
                self.set_status(&id, WallpaperStatus::Loading);
                self.send_still(&id, &s);
            }
            Some(_) => {
                // Over a still of Lume's the system picture stays as the
                // frame shown until the video draws.
                self.set_status(&id, WallpaperStatus::Loading);
                self.start_player(&id);
            }
        }
    }

    fn set_paused(&mut self, identity: &str, paused: bool) {
        let Some(e) = self.entries.get_mut(identity) else {
            return;
        };
        if let Some(s) = &mut e.spec {
            s.paused = paused;
        }
        let Some(p) = &e.player else { return };
        let line = format!(r#"{{"command":["set_property","pause",{paused}]}}"#);
        self.workers.send(Job::MpvCommand(p.pipe.clone(), line));
        let status = if paused {
            WallpaperStatus::Paused
        } else {
            WallpaperStatus::Showing
        };
        self.set_status(identity, status);
    }

    fn status(&self, identity: &str) -> WallpaperStatus {
        self.entries
            .get(identity)
            .map(|e| e.status.clone())
            .unwrap_or_default()
    }
}

/// Sends one JSON command line to a player's IPC pipe (on a worker: the
/// pipe can be busy for a moment).
pub fn mpv_command(pipe: &str, line: &str) {
    use std::io::Write;
    match std::fs::OpenOptions::new().write(true).open(pipe) {
        Ok(mut p) => {
            let _ = p.write_all(line.as_bytes());
            let _ = p.write_all(b"\n");
        }
        Err(e) => crate::log(&format!("wallpaper player {pipe}: {e}")),
    }
}

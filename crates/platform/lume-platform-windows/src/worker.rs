//! Background workers. Everything here may be slow (shell COM, other
//! processes, the disk), so none of it runs on the UI thread (upstream
//! #168: synchronous `IShellWindows` calls froze the dock for 20–30 s).
//!
//! Two threads in COM STA: `shell` answers questions (describe, icons,
//! window lists, wallpaper brightness) and `action` does things the user
//! asked for (launch, recycle) so a slow launch never delays an icon. Two
//! more in the MTA, for `WinRT`: `system` reads and changes the control
//! center's controls, and `bluetooth` lists devices, apart, so a slow
//! Bluetooth query never holds up the rest (#41, #72).

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use lume_platform::{DesktopItem, Program, TargetInfo};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_WORKER: u32 = WM_APP + 2;

#[derive(Debug)]
pub enum Job {
    Describe(PathBuf),
    Icon(PathBuf, u32),
    Programs,
    /// List the files on the desktop.
    Desktop,
    /// Read the wallpaper; `full` also keeps monitor-sized images for glass.
    Backdrop {
        full: bool,
    },
    /// Load or compile the glass shaders.
    Shaders,
    Launch(PathBuf, Vec<PathBuf>),
    Recycle(Vec<PathBuf>),
    Reveal(PathBuf),
    /// Minimize or restore a window without the system's animation.
    Place {
        window: u64,
        hwnd: isize,
        minimize: bool,
    },
    /// Read the control center's state.
    SystemRead {
        display: String,
        brightness: bool,
        networks: bool,
    },
    /// Make a change, then read.
    SystemSet {
        change: lume_platform::SystemChange,
        display: String,
        networks: bool,
    },
    /// List the paired Bluetooth devices.
    Devices,
    /// Follow the media session or stop (sent by the UI).
    MediaWatch(bool),
    /// The worker's own form of `MediaWatch(true)`: events re-enter here.
    MediaStart(Sender<Job>),
    /// Something in the session changed: read it.
    MediaRead,
    /// Sessions came or went: follow the new list.
    MediaSessions,
    MediaCommand(lume_platform::MediaCommand),
    /// Read new toasts from these sources.
    Toasts(Vec<lume_platform::NoticeSource>),
    /// Bring a program forward: its executables or app id, or a window.
    Activate(Vec<String>, Option<isize>),
    /// Make a still the monitor's system wallpaper.
    WallpaperStill {
        identity: String,
        path: PathBuf,
        cover: bool,
        physical: lume_geometry::Rect,
        cache: PathBuf,
    },
    /// Put the system's own wallpaper back.
    WallpaperRestore {
        identity: String,
        physical: lume_geometry::Rect,
        cache: PathBuf,
    },
    /// One JSON line to a wallpaper player's pipe.
    MpvCommand(String, String),
}

#[derive(Debug)]
pub enum Done {
    Described(PathBuf, Option<TargetInfo>),
    /// Straight-alpha BGRA pixels, or `None` when the shell has no icon.
    Icon(PathBuf, u32, Option<(u32, u32, Vec<u8>)>),
    Programs(Vec<Program>, Vec<(u64, isize)>),
    Desktop(Vec<DesktopItem>),
    Backdrop(Vec<crate::backdrop::Wallpaper>),
    Shaders(Result<crate::material::Bytecode, String>),
    Recycled(bool),
    /// A restored window is back (the genie's overlay can go).
    Placed(u64),
    /// A read: `true` when it was a scheduled read, not a change's.
    System(Box<lume_platform::SystemState>, bool),
    Devices(Vec<lume_platform::Device>, bool),
    /// The media session's state; `None` when nothing plays.
    Media(Option<crate::media::Read>),
    Toasts(lume_platform::NoticeAccess, Vec<crate::notices::Toast>),
    /// A still was set or the system's put back.
    Wallpaper(String, Result<(), String>),
}

#[derive(Debug, Clone)]
pub struct Workers {
    shell: Sender<Job>,
    graphics: Sender<Job>,
    action: Sender<Job>,
    system: Sender<Job>,
    bluetooth: Sender<Job>,
    media: Sender<Job>,
    pub done: Arc<Mutex<Vec<Done>>>,
}

impl Workers {
    pub fn start(notify: HWND) -> Self {
        let done = Arc::new(Mutex::new(Vec::new()));
        let notify = notify.0 as isize;
        let spawn = |name: &str, done: Arc<Mutex<Vec<Done>>>, mta: bool| {
            let (tx, rx) = channel::<Job>();
            std::thread::Builder::new()
                .name(name.into())
                .spawn(move || run(&rx, &done, notify, mta))
                .expect("spawn worker");
            tx
        };
        Self {
            shell: spawn("lume-shell-worker", Arc::clone(&done), false),
            graphics: spawn("lume-graphics-worker", Arc::clone(&done), false),
            action: spawn("lume-action-worker", Arc::clone(&done), false),
            system: spawn("lume-system-worker", Arc::clone(&done), true),
            bluetooth: spawn("lume-bluetooth-worker", Arc::clone(&done), true),
            media: spawn("lume-media-worker", Arc::clone(&done), true),
            done,
        }
    }

    pub fn send(&self, job: Job) {
        let job = match job {
            Job::MediaWatch(true) => Job::MediaStart(self.media.clone()),
            other => other,
        };
        let queue = match job {
            Job::Shaders
            | Job::Backdrop { .. }
            | Job::WallpaperStill { .. }
            | Job::WallpaperRestore { .. } => &self.graphics,
            Job::Launch(..)
            | Job::Recycle(_)
            | Job::Reveal(_)
            | Job::Place { .. }
            | Job::Activate(..)
            | Job::MpvCommand(..) => &self.action,
            Job::MediaWatch(_)
            | Job::MediaStart(_)
            | Job::MediaRead
            | Job::MediaSessions
            | Job::MediaCommand(_)
            | Job::Toasts(_) => &self.media,
            Job::SystemRead { .. } | Job::SystemSet { .. } => &self.system,
            Job::Devices => &self.bluetooth,
            _ => &self.shell,
        };
        let _ = queue.send(job);
    }

    pub fn take(&self) -> Vec<Done> {
        std::mem::take(&mut *self.done.lock().expect("worker results"))
    }
}

fn run(rx: &Receiver<Job>, done: &Mutex<Vec<Done>>, notify: isize, mta: bool) {
    unsafe {
        let _ = CoInitializeEx(
            None,
            if mta {
                COINIT_MULTITHREADED
            } else {
                COINIT_APARTMENTTHREADED
            },
        );
    }
    let mut programs = crate::programs::Tracker::default();
    let mut controls = crate::controls::Controls::default();
    let mut media = crate::media::Watcher::default();
    let mut listener = crate::notices::Listener::default();
    while let Ok(job) = rx.recv() {
        let result = match job {
            Job::Describe(path) => {
                let info = Some(crate::shell::describe(&path));
                Some(Done::Described(path, info))
            }
            Job::Icon(path, px) => {
                let icon = crate::shell::icon(&path, px);
                Some(Done::Icon(path, px, icon))
            }
            Job::Programs => {
                let (list, windows) = programs.scan();
                Some(Done::Programs(list, windows))
            }
            Job::Desktop => Some(Done::Desktop(crate::shell::desktop_items())),
            Job::Backdrop { full } => Some(Done::Backdrop(crate::backdrop::sample(full))),
            Job::Shaders => Some(Done::Shaders(crate::material::load_shaders())),
            Job::Launch(target, files) => {
                crate::shell::launch(&target, &files);
                None
            }
            Job::Recycle(paths) => Some(Done::Recycled(crate::shell::recycle(&paths))),
            Job::Reveal(path) => {
                crate::shell::reveal(&path);
                None
            }
            Job::Place {
                window,
                hwnd,
                minimize,
            } => {
                crate::genie::place(hwnd, minimize);
                (!minimize).then_some(Done::Placed(window))
            }
            Job::SystemRead {
                display,
                brightness,
                networks,
            } => Some(Done::System(
                Box::new(controls.read(&display, brightness, networks)),
                true,
            )),
            Job::SystemSet {
                change,
                display,
                networks,
            } => {
                controls.set(&change, &display);
                let brightness = matches!(change, lume_platform::SystemChange::Brightness(_));
                let networks = networks
                    || matches!(
                        change,
                        lume_platform::SystemChange::Connect { .. }
                            | lume_platform::SystemChange::Disconnect
                    );
                Some(Done::System(
                    Box::new(controls.read(&display, brightness, networks)),
                    false,
                ))
            }
            Job::MediaWatch(_) => Some(Done::Media(media.watch(None))),
            Job::MediaStart(requeue) => Some(Done::Media(media.watch(Some(requeue)))),
            Job::MediaRead => Some(Done::Media(media.read())),
            Job::MediaSessions => {
                media.subscribe();
                None
            }
            Job::MediaCommand(command) => {
                media.command(command);
                None
            }
            Job::Toasts(sources) => {
                let (access, toasts) = listener.poll(&sources);
                Some(Done::Toasts(access, toasts))
            }
            Job::WallpaperStill {
                identity,
                path,
                cover,
                physical,
                cache,
            } => {
                let result = crate::wallpaper::set_still(&identity, &path, cover, physical, &cache);
                Some(Done::Wallpaper(identity, result))
            }
            Job::WallpaperRestore {
                identity,
                physical,
                cache,
            } => {
                let result = crate::wallpaper::restore(&identity, physical, &cache);
                Some(Done::Wallpaper(identity, result))
            }
            Job::MpvCommand(pipe, line) => {
                crate::wallpaper::mpv_command(&pipe, &line);
                None
            }
            Job::Activate(apps, window) => {
                crate::activate::app(&apps, window);
                None
            }
            Job::Devices => {
                let (devices, incomplete) = crate::controls::bluetooth_devices();
                Some(Done::Devices(devices, incomplete))
            }
        };
        if let Some(result) = result {
            done.lock().expect("worker results").push(result);
            unsafe {
                let _ = PostMessageW(Some(HWND(notify as _)), WM_WORKER, WPARAM(0), LPARAM(0));
            }
        }
    }
}

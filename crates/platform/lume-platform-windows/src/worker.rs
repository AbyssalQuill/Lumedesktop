//! Background workers. Everything here may be slow (shell COM, other
//! processes, the disk), so none of it runs on the UI thread (upstream
//! #168: synchronous `IShellWindows` calls froze the dock for 20–30 s).
//!
//! Two threads, both COM STA: `shell` answers questions (describe, icons,
//! window lists, wallpaper brightness) and `action` does things the user
//! asked for (launch, recycle) so a slow launch never delays an icon.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use lume_platform::{DesktopItem, Program, TargetInfo};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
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
}

#[derive(Debug, Clone)]
pub struct Workers {
    shell: Sender<Job>,
    action: Sender<Job>,
    pub done: Arc<Mutex<Vec<Done>>>,
}

impl Workers {
    pub fn start(notify: HWND) -> Self {
        let done = Arc::new(Mutex::new(Vec::new()));
        let notify = notify.0 as isize;
        let spawn = |name: &str, done: Arc<Mutex<Vec<Done>>>| {
            let (tx, rx) = channel::<Job>();
            std::thread::Builder::new()
                .name(name.into())
                .spawn(move || run(&rx, &done, notify))
                .expect("spawn worker");
            tx
        };
        Self {
            shell: spawn("lume-shell-worker", Arc::clone(&done)),
            action: spawn("lume-action-worker", Arc::clone(&done)),
            done,
        }
    }

    pub fn send(&self, job: Job) {
        let queue = match job {
            Job::Launch(..) | Job::Recycle(_) | Job::Reveal(_) | Job::Place { .. } => &self.action,
            _ => &self.shell,
        };
        let _ = queue.send(job);
    }

    pub fn take(&self) -> Vec<Done> {
        std::mem::take(&mut *self.done.lock().expect("worker results"))
    }
}

fn run(rx: &Receiver<Job>, done: &Mutex<Vec<Done>>, notify: isize) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let mut programs = crate::programs::Tracker::default();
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
        };
        if let Some(result) = result {
            done.lock().expect("worker results").push(result);
            unsafe {
                let _ = PostMessageW(Some(HWND(notify as _)), WM_WORKER, WPARAM(0), LPARAM(0));
            }
        }
    }
}

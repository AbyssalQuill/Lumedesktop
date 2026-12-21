//! Other programs' notices (D48), from two channels
//! (`notification_receiver.cpp`):
//!
//! * Toasts, read with `UserNotificationListener` on the media worker every
//!   two seconds while a source wants them. The listener's change event
//!   needs package identity, which Lume has not got, so it polls; the first
//!   read only marks what is already there.
//! * Taskbar flashes (`HSHELL_FLASH`), from the shell hook on the host's
//!   message window. A flash says only that an app wants attention, so its
//!   notice has no text; one per source every 30 s. A source that also
//!   reads toasts uses flashes only while the listener is not allowed.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Instant;

use lume_platform::{Notice, NoticeAccess, NoticeSource, Notices};
use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus as Access,
};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds};
use windows::Win32::Foundation::{CloseHandle, HWND};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{GetWindowThreadProcessId, SetTimer};
use windows_core::PWSTR;

use crate::controls::wait;
use crate::worker::Job;

const DEADLINE: std::time::Duration = std::time::Duration::from_secs(2);
/// Milliseconds between toast reads.
const POLL_MS: u32 = 2000;
pub const TIMER_NOTICES: usize = 5;
const FLASH_GAP: f64 = 30.0;

/// A toast read on the worker: (source key, app name, title, body, app id).
pub type Toast = (String, String, String, String, String);

fn matches(source: &NoticeSource, aumid: &str) -> bool {
    let id = aumid.to_lowercase();
    source.apps.iter().any(|a| {
        let a = a.to_lowercase();
        id == a || id.ends_with(&format!("!{a}"))
    })
}

// ---- worker side ------------------------------------------------------------

/// The listener's state on the media worker.
#[derive(Debug, Default)]
pub struct Listener {
    seen: HashSet<u32>,
    primed: bool,
}

impl Listener {
    /// Reads the toast list; returns the access and the new toasts from
    /// `sources`.
    pub fn poll(&mut self, sources: &[NoticeSource]) -> (NoticeAccess, Vec<Toast>) {
        let Ok(listener) = UserNotificationListener::Current() else {
            return (NoticeAccess::Denied, Vec::new());
        };
        let mut access = listener.GetAccessStatus().unwrap_or(Access::Denied);
        if access == Access::Unspecified {
            // Asks once; Windows remembers the answer.
            access = listener
                .RequestAccessAsync()
                .ok()
                .and_then(|op| wait(&op, Instant::now() + std::time::Duration::from_secs(60)))
                .unwrap_or(Access::Denied);
        }
        if access != Access::Allowed {
            self.primed = false;
            return (NoticeAccess::Denied, Vec::new());
        }
        let Some(list) = listener
            .GetNotificationsAsync(NotificationKinds::Toast)
            .ok()
            .and_then(|op| wait(&op, Instant::now() + DEADLINE))
        else {
            return (NoticeAccess::Allowed, Vec::new());
        };
        let mut out = Vec::new();
        let mut present = HashSet::new();
        for n in &list {
            let Ok(id) = n.Id() else { continue };
            present.insert(id);
            if !self.seen.insert(id) || !self.primed {
                continue;
            }
            let Ok(info) = n.AppInfo() else { continue };
            let aumid = info
                .AppUserModelId()
                .map(|s| s.to_string())
                .unwrap_or_default();
            let Some(source) = sources.iter().find(|s| s.toasts && matches(s, &aumid)) else {
                continue;
            };
            let (mut title, mut body) = (String::new(), String::new());
            if source.text {
                let texts: Vec<String> = n
                    .Notification()
                    .and_then(|n| n.Visual())
                    .and_then(|v| v.GetBinding(&KnownNotificationBindings::ToastGeneric()?))
                    .and_then(|b| b.GetTextElements())
                    .map(|t| {
                        t.into_iter()
                            .filter_map(|e| e.Text().ok())
                            .map(|s| s.to_string())
                            .collect()
                    })
                    .unwrap_or_default();
                title = texts.first().cloned().unwrap_or_default();
                body = texts.get(1..).map(|r| r.join(" ")).unwrap_or_default();
            }
            out.push((source.key.clone(), source.name.clone(), title, body, aumid));
        }
        // Forget dismissed toasts so the set stays small.
        self.seen.retain(|id| present.contains(id));
        self.primed = true;
        (NoticeAccess::Allowed, out)
    }
}

// ---- UI side ----------------------------------------------------------------

/// What to bring forward when a notice is clicked.
#[derive(Debug, Clone)]
struct Target {
    apps: Vec<String>,
    window: Option<isize>,
}

#[derive(Debug)]
pub struct WinNotices {
    pub(crate) workers: crate::worker::Workers,
    owner: isize,
    sources: Vec<NoticeSource>,
    access: NoticeAccess,
    queue: Vec<Notice>,
    targets: HashMap<u64, Target>,
    last_flash: HashMap<String, f64>,
    next: u64,
}

/// The executable's file name of the process that owns `hwnd`.
pub(crate) fn exe_of(hwnd: HWND) -> Option<String> {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
    if pid == 0 || pid == std::process::id() {
        return None;
    }
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &raw mut len,
        )
    };
    unsafe {
        let _ = CloseHandle(process);
    }
    ok.ok()?;
    let path = crate::util::path_from_wide(&buf[..len as usize]);
    Path::new(&path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
}

impl WinNotices {
    pub fn new(workers: crate::worker::Workers, owner: HWND) -> Self {
        Self {
            workers,
            owner: owner.0 as isize,
            sources: Vec::new(),
            access: NoticeAccess::Unknown,
            queue: Vec::new(),
            targets: HashMap::new(),
            last_flash: HashMap::new(),
            next: 1,
        }
    }

    /// Whether any source reads toasts (the host polls only then).
    pub fn wants_toasts(&self) -> bool {
        self.sources.iter().any(|s| s.toasts)
    }

    pub fn wants_flashes(&self) -> bool {
        self.sources.iter().any(|s| s.flashes)
    }

    /// Reads the toasts and schedules the next read.
    pub fn tick(&self) {
        if self.wants_toasts() {
            self.workers.send(Job::Toasts(self.sources.clone()));
            unsafe { SetTimer(Some(HWND(self.owner as _)), TIMER_NOTICES, POLL_MS, None) };
        }
    }

    fn push(&mut self, source: &NoticeSource, title: String, body: String, window: Option<isize>) {
        let token = self.next;
        self.next += 1;
        self.targets.insert(
            token,
            Target {
                apps: source.apps.clone(),
                window,
            },
        );
        // Old targets go once their notices are long gone.
        if self.targets.len() > 64 {
            let oldest = *self.targets.keys().min().expect("non-empty");
            self.targets.remove(&oldest);
        }
        self.queue.push(Notice {
            source: source.key.clone(),
            app: source.name.clone(),
            title,
            body,
            icon: None,
            token,
        });
    }

    /// A worker read. Returns whether notices arrived.
    pub fn toasts(&mut self, access: NoticeAccess, toasts: Vec<Toast>) -> bool {
        self.access = access;
        let mut any = false;
        for (key, _, title, body, _) in toasts {
            if let Some(source) = self.sources.iter().find(|s| s.key == key).cloned() {
                self.push(&source, title, body, None);
                any = true;
            }
        }
        any
    }

    /// A window flashed. Returns whether it became a notice.
    pub fn flash(&mut self, hwnd: HWND, now: f64) -> bool {
        if !self.wants_flashes() {
            return false;
        }
        let Some(exe) = exe_of(hwnd) else {
            return false;
        };
        let exe = exe.to_lowercase();
        let Some(source) = self
            .sources
            .iter()
            .find(|s| s.flashes && s.apps.iter().any(|a| a.to_lowercase() == exe))
            .cloned()
        else {
            return false;
        };
        if source.toasts && self.access == NoticeAccess::Allowed {
            return false;
        }
        if self
            .last_flash
            .get(&source.key)
            .is_some_and(|t| now - t < FLASH_GAP)
        {
            return false;
        }
        self.last_flash.insert(source.key.clone(), now);
        self.push(&source, String::new(), String::new(), Some(hwnd.0 as isize));
        true
    }
}

impl Notices for WinNotices {
    fn watch(&mut self, sources: &[NoticeSource]) {
        self.sources = sources.to_vec();
        if sources.is_empty() {
            self.queue.clear();
            self.targets.clear();
        }
        self.tick();
    }

    fn access(&self) -> NoticeAccess {
        self.access
    }

    fn take(&mut self) -> Vec<Notice> {
        std::mem::take(&mut self.queue)
    }

    fn open(&mut self, token: u64) {
        if let Some(t) = self.targets.get(&token) {
            self.workers.send(Job::Activate(t.apps.clone(), t.window));
        }
    }
}

//! The frame clock: one thread that waits for the next composition pass
//! (`DwmFlush`) only while a frame is wanted, then posts one message.
//! Nothing runs while the shell is idle.

use std::sync::{Arc, Condvar, Mutex};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub const WM_FRAME: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 1;

#[derive(Debug, Default)]
struct State {
    wanted: bool,
    stop: bool,
}

#[derive(Debug, Clone)]
pub struct Clock {
    shared: Arc<(Mutex<State>, Condvar)>,
}

impl Clock {
    pub fn start(target: HWND) -> Self {
        let shared = Arc::new((Mutex::new(State::default()), Condvar::new()));
        let worker = Arc::clone(&shared);
        let target = target.0 as isize;
        std::thread::Builder::new()
            .name("lume-frame-clock".into())
            .spawn(move || {
                let (lock, cv) = &*worker;
                loop {
                    {
                        let mut s = lock.lock().expect("clock lock");
                        while !s.wanted && !s.stop {
                            s = cv.wait(s).expect("clock wait");
                        }
                        if s.stop {
                            return;
                        }
                        s.wanted = false;
                    }
                    // Paced to the compositor; falls back to ~120 Hz.
                    if unsafe { DwmFlush() }.is_err() {
                        std::thread::sleep(std::time::Duration::from_millis(8));
                    }
                    unsafe {
                        let _ =
                            PostMessageW(Some(HWND(target as _)), WM_FRAME, WPARAM(0), LPARAM(0));
                    }
                }
            })
            .expect("spawn frame clock");
        Self { shared }
    }

    pub fn request(&self) {
        let (lock, cv) = &*self.shared;
        lock.lock().expect("clock lock").wanted = true;
        cv.notify_one();
    }

    pub fn stop(&self) {
        let (lock, cv) = &*self.shared;
        lock.lock().expect("clock lock").stop = true;
        cv.notify_one();
    }
}

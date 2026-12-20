//! The network and the computer's position, for work done away from the
//! event loop (the weather). Everything here may block: callers use it on
//! a thread of their own, never from [`crate::App::event`].

use std::collections::VecDeque;
use std::sync::Mutex;

/// One HTTPS `GET`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub url: String,
    /// Extra headers (the backend adds `User-Agent` and accepts gzip).
    pub headers: Vec<(String, String)>,
    pub timeout_ms: u32,
    /// A longer body is no answer.
    pub max_bytes: usize,
    /// Past the system proxy: a location lookup must see the computer's
    /// own address, not a proxy's.
    pub direct: bool,
}

impl Request {
    pub fn get(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            headers: Vec::new(),
            timeout_ms: 10_000,
            max_bytes: 512 * 1024,
            direct: false,
        }
    }
}

/// What came back. Header values are as sent, empty when absent.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Response {
    pub status: u16,
    pub body: String,
    pub retry_after: String,
    pub expires: String,
    pub last_modified: String,
}

/// How the system knew where the computer is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixSource {
    Satellite,
    Wifi,
    Cellular,
    /// The network address, or a default the user set: no better than the
    /// lookups the weather does itself.
    Coarse,
}

/// The computer's position, as the system's location service gave it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fix {
    pub latitude: f64,
    pub longitude: f64,
    pub accuracy_meters: f64,
    pub source: FixSource,
    /// When it was measured, milliseconds since 1970 UTC.
    pub at: i64,
}

/// The network and what the computer says about where it is. Shared with
/// worker threads.
pub trait Net: Send + Sync + std::fmt::Debug {
    /// `None`: no answer (offline, refused, timed out, too long).
    fn get(&self, request: &Request) -> Option<Response>;
    /// The location service's position, when the user lets apps use it.
    fn locate(&self) -> Option<Fix>;
    /// The countries the computer is set to (region, then the language's),
    /// ISO 3166 two letters, upper case.
    fn countries(&self) -> Vec<String>;
    /// The computer's offset from UTC at `at` (milliseconds since 1970),
    /// in minutes.
    fn utc_offset(&self, at: i64) -> Option<i32>;
    /// Milliseconds since 1970 UTC.
    fn now(&self) -> i64;
}

/// A network for tests: answers queued by URL prefix, a fixed position,
/// a clock that tests move.
#[derive(Debug, Default)]
pub struct ScriptedNet {
    pub answers: Mutex<VecDeque<(String, Option<Response>)>>,
    pub asked: Mutex<Vec<Request>>,
    pub fix: Mutex<Option<Fix>>,
    pub countries: Vec<String>,
    pub offset: i32,
    pub clock: Mutex<i64>,
}

impl ScriptedNet {
    /// Queues an answer for the next request whose URL starts with
    /// `prefix` (`None`: no answer).
    pub fn answer(&self, prefix: &str, status: u16, body: &str) {
        self.queue(
            prefix,
            Some(Response {
                status,
                body: body.into(),
                ..Response::default()
            }),
        );
    }

    pub fn queue(&self, prefix: &str, response: Option<Response>) {
        if let Ok(mut a) = self.answers.lock() {
            a.push_back((prefix.into(), response));
        }
    }

    pub fn set_now(&self, millis: i64) {
        if let Ok(mut c) = self.clock.lock() {
            *c = millis;
        }
    }

    /// The URLs asked so far.
    pub fn urls(&self) -> Vec<String> {
        self.asked
            .lock()
            .map(|a| a.iter().map(|r| r.url.clone()).collect())
            .unwrap_or_default()
    }
}

impl Net for ScriptedNet {
    fn get(&self, request: &Request) -> Option<Response> {
        if let Ok(mut asked) = self.asked.lock() {
            asked.push(request.clone());
        }
        let mut answers = self.answers.lock().ok()?;
        let i = answers
            .iter()
            .position(|(p, _)| request.url.starts_with(p.as_str()))?;
        answers.remove(i).and_then(|(_, r)| r)
    }

    fn locate(&self) -> Option<Fix> {
        self.fix.lock().ok().and_then(|f| *f)
    }

    fn countries(&self) -> Vec<String> {
        self.countries.clone()
    }

    fn utc_offset(&self, _at: i64) -> Option<i32> {
        Some(self.offset)
    }

    fn now(&self) -> i64 {
        self.clock.lock().map_or(0, |c| *c)
    }
}

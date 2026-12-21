//! The weather's own thread (`platform/windows/weather/weather_worker.cpp`):
//! it finds the place, asks for the forecast about every ten minutes (with
//! up to a minute's jitter, as the original), keeps its answers in the
//! widget's cache file and leaves the latest reading for the widget to
//! pick up. Nothing here runs on the event loop.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use lume_platform::net::Net;
use serde_json::{Value, json};

use crate::forecast::{Failure, Forecasts};
use crate::locate::Locator;
use crate::met::{DAY, MINUTE, Millis, Snapshot};

const INTERVAL: Millis = 10 * MINUTE;

/// Why the reading is not current.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Miss {
    /// 自动定位 found no place.
    Location,
    /// The forecast could not be had.
    Weather,
}

/// What the widget shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reading {
    pub snapshot: Option<Snapshot>,
    pub loading: bool,
    pub miss: Option<Miss>,
}

#[derive(Debug, Default)]
struct State {
    city: String,
    generation: u64,
    reading: Reading,
    /// Look again now, the place too.
    refresh: bool,
    stop: bool,
}

#[derive(Debug, Default)]
struct Shared {
    state: Mutex<State>,
    wake: Condvar,
}

/// Owns the thread; dropping it stops the thread after the request in
/// flight.
#[derive(Debug)]
pub struct Worker {
    shared: Arc<Shared>,
}

impl Worker {
    pub fn start(net: Arc<dyn Net>, cache: PathBuf, city: &str) -> Self {
        let shared = Arc::new(Shared::default());
        if let Ok(mut s) = shared.state.lock() {
            city.clone_into(&mut s.city);
            s.refresh = true;
            s.reading.loading = true;
        }
        let run = Arc::clone(&shared);
        let spawned = std::thread::Builder::new()
            .name("lume-weather".into())
            .spawn(move || run_worker(&run, net.as_ref(), &cache));
        if let Err(e) = spawned {
            eprintln!("[lume] weather thread not started: {e}");
            if let Ok(mut s) = shared.state.lock() {
                s.reading = Reading {
                    snapshot: None,
                    loading: false,
                    miss: Some(Miss::Weather),
                };
            }
        }
        Self { shared }
    }

    pub fn reading(&self) -> Reading {
        self.shared
            .state
            .lock()
            .map(|s| s.reading.clone())
            .unwrap_or_default()
    }

    /// Another place: what was shown goes at once.
    pub fn set_city(&self, city: &str) {
        if let Ok(mut s) = self.shared.state.lock() {
            if s.city == city {
                return;
            }
            city.clone_into(&mut s.city);
            s.generation += 1;
            s.reading = Reading {
                loading: true,
                ..Reading::default()
            };
            s.refresh = true;
        }
        self.shared.wake.notify_one();
    }

    /// 刷新天气: the place and the forecast again, now.
    pub fn refresh(&self) {
        if let Ok(mut s) = self.shared.state.lock() {
            s.refresh = true;
            s.reading.loading = true;
        }
        self.shared.wake.notify_one();
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        if let Ok(mut s) = self.shared.state.lock() {
            s.stop = true;
        }
        self.shared.wake.notify_one();
    }
}

fn load(cache: &Path, now: Millis) -> (Forecasts, Locator) {
    let v = std::fs::read_to_string(cache)
        .ok()
        .filter(|t| t.len() <= 8 * crate::met::MAX_BYTES)
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .filter(|v| v.get("version").and_then(Value::as_i64) == Some(1))
        .unwrap_or(Value::Null);
    (
        Forecasts::restore(&v["forecasts"], now),
        Locator::restore(&v["location"], now),
    )
}

fn save(cache: &Path, forecasts: &Forecasts, locator: &Locator) {
    let v = json!({ "version": 1, "location": locator.save(), "forecasts": forecasts.save() });
    if let Err(e) = lume_widget::panel::write_json(cache, &v) {
        eprintln!("[lume] weather cache not saved: {e}");
    }
}

/// Up to a minute, from the clock's low digits: enough to keep several
/// widgets from asking together.
fn jitter() -> Millis {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| Millis::from(d.subsec_millis()) * 60)
}

fn run_worker(shared: &Shared, net: &dyn Net, cache: &Path) {
    let (mut forecasts, mut locator) = load(cache, net.now());
    let mut shown_generation = None;
    let mut deadline = Instant::now();
    let mut retried_location = false;
    loop {
        let (city, generation, refresh) = {
            let Ok(mut s) = shared.state.lock() else {
                return;
            };
            while !s.stop && !s.refresh && Instant::now() < deadline {
                let wait = deadline.saturating_duration_since(Instant::now());
                s = match shared.wake.wait_timeout(s, wait) {
                    Ok((s, _)) => s,
                    Err(_) => return,
                };
            }
            if s.stop {
                return;
            }
            let refresh = std::mem::take(&mut s.refresh);
            s.reading.loading = true;
            (s.city.clone(), s.generation, refresh)
        };
        let now = net.now();
        if shown_generation != Some(generation) {
            // What was kept shows while the network answers.
            shown_generation = Some(generation);
            retried_location = false;
            let kept = locator
                .resolve_offline(net, &city)
                .and_then(|place| forecasts.peek(&city, &place, now));
            if let (Some(kept), Ok(mut s)) = (kept, shared.state.lock()) {
                if s.generation == generation {
                    s.reading.snapshot = Some(kept);
                }
            }
        }
        if refresh {
            locator.invalidate();
        }
        let place = locator.resolve(net, &city);
        let result = place.as_ref().map(|p| forecasts.fetch(net, &city, p));
        save(cache, &forecasts, &locator);
        let now = net.now();
        let Ok(mut s) = shared.state.lock() else {
            return;
        };
        if s.generation != generation {
            continue;
        }
        let mut next = INTERVAL + jitter();
        match result {
            Some(Ok(snapshot)) => {
                s.reading.snapshot = Some(snapshot);
                s.reading.miss = None;
                retried_location = false;
            }
            Some(Err(failure)) => {
                s.reading.miss = Some(Miss::Weather);
                if let Failure::Wait(at) = failure {
                    next = next.max(at - now);
                }
            }
            None => {
                s.reading.miss = Some(Miss::Location);
                // One early try after a location miss; then the usual pace.
                if !retried_location {
                    retried_location = true;
                    next = MINUTE;
                }
            }
        }
        if s.reading
            .snapshot
            .as_ref()
            .is_some_and(|k| k.city != city || now < k.fetched || now - k.fetched > DAY)
        {
            s.reading.snapshot = None;
        }
        s.reading.loading = false;
        deadline = Instant::now() + Duration::from_millis(next.clamp(MINUTE, DAY) as u64);
    }
}

//! Asking MET Norway (`core/weather/weather_provider.cpp`) the way its
//! terms ask: an identifying client, no request before the last answer's
//! `Expires`, `If-Modified-Since` on the next one, and the delay a refusal
//! names. Up to four places' answers are kept and read again on use, so a
//! restart shows the weather before the network answers.

use lume_platform::net::{Net, Request};
use serde_json::{Value, json};

use crate::locate::Found;
use crate::met::{self, DAY, MINUTE, Millis, Snapshot};

/// A forecast is asked for again after this, at the latest.
const TTL: Millis = 10 * MINUTE;
const KEEP: usize = 4;
/// The original project's address, so MET can reach the client's makers.
const AGENT: &str = concat!(
    "Lume/",
    env!("CARGO_PKG_VERSION"),
    " (Windows desktop weather; https://github.com/HloongDev/Lumedesktop)"
);

#[derive(Debug, Clone, PartialEq)]
struct Answer {
    /// `lat,lon` to four places.
    key: String,
    body: String,
    modified: String,
    fetched: Millis,
    expires: Millis,
}

/// Why there is no forecast now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// Not before this time (MET asked to wait, or it failed just now).
    Wait(Millis),
    /// MET's answer was no forecast.
    Unavailable,
}

#[derive(Debug, Default)]
pub struct Forecasts {
    answers: Vec<Answer>,
    retry_at: Millis,
    last: Millis,
}

fn key(f: &Found) -> String {
    format!("{:.4},{:.4}", f.location.latitude, f.location.longitude)
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// `Thu, 01 Jan 2026 00:00:00 GMT`.
pub fn http_date(text: &str) -> Option<Millis> {
    let b = text.as_bytes();
    if b.len() != 29 || &text[3..5] != ", " || b[7] != b' ' || b[11] != b' ' || b[16] != b' ' {
        return None;
    }
    if &text[25..] != " GMT" {
        return None;
    }
    let month = MONTHS.iter().position(|m| *m == &text[8..11])? + 1;
    met::parse_utc(&format!(
        "{}-{month:02}-{}T{}Z",
        &text[12..16],
        &text[5..7],
        &text[17..25]
    ))
}

/// `Retry-After`: seconds, or a date.
fn retry_after(value: &str, now: Millis, fallback: Millis) -> Millis {
    if !value.is_empty() && value.len() <= 16 && value.bytes().all(|c| c.is_ascii_digit()) {
        return value
            .parse::<Millis>()
            .map_or(fallback, |s| s.min(DAY / 1000) * 1000);
    }
    http_date(value).map_or(fallback, |d| (d - now).max(0))
}

fn safe(header: &str) -> bool {
    header.len() <= 128 && !header.bytes().any(|c| c < 32 || c == 127)
}

impl Forecasts {
    /// The forecast for `place`, from a kept answer while it is fresh,
    /// else from MET.
    pub fn fetch(&mut self, net: &dyn Net, city: &str, place: &Found) -> Result<Snapshot, Failure> {
        let mut now = net.now();
        if now < self.last {
            // The clock went back: old waits mean nothing.
            self.retry_at = 0;
        }
        self.last = now;
        let key = key(place);
        let parse = |a: &Answer, now| {
            met::parse(&a.body, city, &place.location, place.offset, now, a.fetched).map(|mut s| {
                s.approximate = place.approximate;
                s
            })
        };
        self.answers.retain(|a| a.fetched <= now);
        let kept = self.answers.iter().position(|a| a.key == key);
        if let Some(i) = kept {
            if self.answers[i].expires > now {
                if let Some(s) = parse(&self.answers[i], now) {
                    return Ok(s);
                }
                self.answers.remove(i);
            }
        }
        let kept = self.answers.iter().position(|a| a.key == key);
        if now < self.retry_at {
            return Err(Failure::Wait(self.retry_at));
        }
        let mut request = Request::get(format!(
            "{}?lat={:.4}&lon={:.4}",
            met::MET_URL,
            place.location.latitude,
            place.location.longitude
        ));
        request.timeout_ms = 12_000;
        request.max_bytes = met::MAX_BYTES;
        request.headers = vec![
            ("User-Agent".into(), AGENT.into()),
            ("Accept".into(), "application/json".into()),
        ];
        if let Some(a) = kept.map(|i| &self.answers[i]) {
            if !a.modified.is_empty() {
                request
                    .headers
                    .push(("If-Modified-Since".into(), a.modified.clone()));
            }
        }
        let reply = net.get(&request);
        now = net.now();
        let fail = |s: &mut Self, delay: Millis| {
            s.retry_at = now + delay;
            Failure::Wait(s.retry_at)
        };
        let Some(reply) = reply else {
            return Err(fail(self, MINUTE));
        };
        let body = match (reply.status, kept) {
            (200 | 203, _) => reply.body,
            (304, Some(i)) => self.answers[i].body.clone(),
            (status, _) => {
                let delay = if status == 0 {
                    MINUTE
                } else {
                    retry_after(&reply.retry_after, now, TTL).max(MINUTE)
                };
                return Err(fail(self, delay));
            }
        };
        let expires = http_date(&reply.expires)
            .filter(|e| *e > now)
            .map_or(now + TTL, |e| e.min(now + DAY));
        let mut modified = if safe(&reply.last_modified) {
            reply.last_modified
        } else {
            String::new()
        };
        if modified.is_empty() {
            if let Some(i) = kept {
                modified.clone_from(&self.answers[i].modified);
            }
        }
        let answer = Answer {
            key,
            body,
            modified,
            fetched: now,
            expires,
        };
        let Some(snapshot) = parse(&answer, now) else {
            let _ = fail(self, MINUTE);
            return Err(Failure::Unavailable);
        };
        self.answers.retain(|a| a.key != answer.key);
        if self.answers.len() >= KEEP {
            self.answers.remove(0);
        }
        self.answers.push(answer);
        self.retry_at = 0;
        Ok(snapshot)
    }

    /// A kept answer for `place`, fresh or not, if it still reaches six
    /// hours ahead: shown until the network answers.
    pub fn peek(&self, city: &str, place: &Found, now: Millis) -> Option<Snapshot> {
        let key = key(place);
        let a = self.answers.iter().find(|a| a.key == key)?;
        met::parse(&a.body, city, &place.location, place.offset, now, a.fetched).map(|mut s| {
            s.approximate = place.approximate;
            s
        })
    }

    /// The kept answers, for the cache file.
    pub fn save(&self) -> Value {
        Value::Array(
            self.answers
                .iter()
                .map(|a| {
                    json!({ "key": a.key, "body": a.body, "modified": a.modified,
                            "fetched": a.fetched, "expires": a.expires })
                })
                .collect(),
        )
    }

    /// Answers back from the cache file, those under a day old.
    pub fn restore(v: &Value, now: Millis) -> Self {
        let read = |a: &Value| -> Option<Answer> {
            let s = |k: &str| a.get(k).and_then(Value::as_str).map(str::to_owned);
            let answer = Answer {
                key: s("key")?,
                body: s("body")?,
                modified: s("modified")?,
                fetched: a.get("fetched")?.as_i64()?,
                expires: a.get("expires")?.as_i64()?,
            };
            (answer.fetched <= now
                && now - answer.fetched <= DAY
                && answer.expires <= now + DAY
                && safe(&answer.modified)
                && !answer.body.is_empty()
                && answer.body.len() <= met::MAX_BYTES)
                .then_some(answer)
        };
        let mut answers: Vec<Answer> = v
            .as_array()
            .map(|a| a.iter().filter_map(read).collect())
            .unwrap_or_default();
        let extra = answers.len().saturating_sub(KEEP);
        answers.drain(..extra);
        Self {
            answers,
            retry_at: 0,
            last: 0,
        }
    }
}

//! Where the weather is for (`core/weather/weather_location.cpp`): a
//! chosen place needs no network; 自动定位 trusts a fresh, precise fix
//! from the system's location service first, then two network-address
//! lookups, which must agree with the computer's own country and clock
//! (a VPN's exit does not), and a far move needs both lookups to agree or
//! to be seen twice a minute apart. The trusted place is kept for a day.

use lume_platform::net::{Fix, FixSource, Net, Request};
use serde_json::{Value, json};

use crate::met::{DAY, HOUR, Location, MINUTE, Millis};
use crate::places::{Level, catalog};

const DEVICE_TTL: Millis = 15 * MINUTE;
const IP_TTL: Millis = 30 * MINUTE;
const RETRY_TTL: Millis = 10 * MINUTE;
/// A recent system fix outranks any network-address lookup this long.
const DEVICE_HOLD: Millis = 2 * HOUR;
const PENDING_TTL: Millis = 30 * MINUTE;
/// Results this close are the same place.
const NEAR_KM: f64 = 50.0;
const LOOKUPS: [&str; 2] = ["https://api.ip.sb/geoip", "https://ipinfo.io/json"];
const REVERSE: &str = "https://nominatim.openstreetmap.org/reverse";
const HERE: &str = "当前位置";

/// The place to forecast and its clock.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub location: Location,
    /// Minutes from UTC.
    pub offset: i32,
    /// From the network address alone, while the lookups disagreed.
    pub approximate: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Origin {
    Device,
    Ip,
}

#[derive(Debug, Clone, PartialEq)]
struct Trusted {
    location: Location,
    origin: Origin,
    at: Millis,
}

#[derive(Debug, Clone, PartialEq)]
struct Candidate {
    location: Location,
    verified: bool,
}

/// The automatic place, kept between lookups (and in the cache file).
#[derive(Debug, Default)]
pub struct Locator {
    trusted: Option<Trusted>,
    pending: Option<(Location, Millis)>,
    checked: Millis,
    valid_until: Millis,
}

/// Chinese offset, for the places in the list.
pub const CHINA: i32 = 480;

fn reliable(fix: &Fix, now: Millis) -> bool {
    matches!(
        fix.source,
        FixSource::Satellite | FixSource::Wifi | FixSource::Cellular
    ) && fix.accuracy_meters.is_finite()
        && fix.accuracy_meters > 0.0
        && fix.accuracy_meters <= 10_000.0
        && fix.at > 0
        && now >= fix.at
        && now - fix.at <= DEVICE_TTL
}

fn near(a: &Location, b: &Location) -> bool {
    crate::places::distance_km((a.latitude, a.longitude), (b.latitude, b.longitude)) <= NEAR_KM
}

/// A name of at most 60 characters, trimmed; `chinese`: only one with
/// Chinese in it.
fn name(text: &str, chinese: bool) -> String {
    let t: String = text.trim().chars().take(60).collect();
    if chinese && !t.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)) {
        return String::new();
    }
    t
}

fn ask(net: &dyn Net, url: &str, direct: bool) -> Option<Value> {
    let mut r = Request::get(url);
    r.headers.push(("Accept".into(), "application/json".into()));
    r.timeout_ms = if direct { 4000 } else { 6000 };
    r.max_bytes = 64 * 1024;
    r.direct = direct;
    let reply = net.get(&r)?;
    (reply.status == 200)
        .then(|| serde_json::from_str::<Value>(&reply.body).ok())
        .flatten()
        .filter(Value::is_object)
}

fn field<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

impl Locator {
    pub fn invalidate(&mut self) {
        self.valid_until = 0;
    }

    /// The place as last known, without the network (a chosen place, or
    /// the trusted automatic one): what to show before asking.
    pub fn resolve_offline(&self, net: &dyn Net, city: &str) -> Option<Found> {
        if city != "auto" {
            let c = catalog();
            let i = c.find(city)?;
            return Some(Found {
                location: c.location(i),
                offset: CHINA,
                approximate: false,
            });
        }
        let t = self.trusted.as_ref()?;
        Some(Found {
            location: t.location.clone(),
            offset: net.utc_offset(net.now()).unwrap_or(0),
            approximate: false,
        })
    }

    /// The place for `city` (`auto` or a listed place); `None` when no
    /// place can be had.
    pub fn resolve(&mut self, net: &dyn Net, city: &str) -> Option<Found> {
        if city != "auto" {
            return self.resolve_offline(net, city);
        }
        let now = net.now();
        let offset = net.utc_offset(now).unwrap_or(0);
        let found = |location: Location, approximate| Found {
            location,
            offset,
            approximate,
        };
        if self
            .trusted
            .as_ref()
            .is_some_and(|t| now < t.at || now - t.at >= DAY)
        {
            *self = Self::default();
        }
        if self
            .pending
            .as_ref()
            .is_some_and(|(_, at)| now < *at || now - at > PENDING_TTL)
        {
            self.pending = None;
        }
        if let Some(t) = &self.trusted {
            if now >= self.checked && now < self.valid_until {
                return Some(found(t.location.clone(), false));
            }
        }
        // Keeps what it trusts and looks again a little later.
        let keep = |s: &mut Self| {
            s.checked = now;
            s.valid_until = now + RETRY_TTL;
            s.trusted.as_ref().map(|t| found(t.location.clone(), false))
        };
        if let Some(fix) = net.locate().filter(|f| reliable(f, net.now())) {
            let location = Location {
                latitude: fix.latitude,
                longitude: fix.longitude,
                name: String::new(),
            };
            if location.valid() {
                let location = Self::named(net, location, true);
                self.accept(location.clone(), Origin::Device, net.now());
                return Some(found(location, false));
            }
        }
        if self
            .trusted
            .as_ref()
            .is_some_and(|t| t.origin == Origin::Device && now - t.at < DEVICE_HOLD)
        {
            return keep(self);
        }
        let mut candidates: Vec<Candidate> = LOOKUPS
            .iter()
            .filter_map(|url| Self::candidate(net, &ask(net, url, true)?, now))
            .collect();
        if candidates.is_empty() {
            self.pending = None;
            return keep(self);
        }
        // A result without a city neither confirms nor vetoes one with.
        if candidates.len() == 2
            && candidates[0].location.name.is_empty() != candidates[1].location.name.is_empty()
        {
            candidates.retain(|c| !c.location.name.is_empty());
        }
        let agree = candidates.len() == 2 && near(&candidates[0].location, &candidates[1].location);
        let mut candidate = candidates[0].location.clone();
        if candidates.len() == 2 && !agree {
            // Two lookups that disagree are no evidence of a move.
            let close = candidates.iter().find(|c| {
                self.trusted
                    .as_ref()
                    .is_some_and(|t| near(&t.location, &c.location))
            });
            let Some(c) = close else {
                self.pending = None;
                if self.trusted.is_some() {
                    return keep(self);
                }
                // A first reading may use a verified lookup, but it does
                // not become trusted while they differ.
                let first = candidates.iter().find(|c| c.verified)?.location.clone();
                return Some(found(Self::named(net, first, false), true));
            };
            candidate = c.location.clone();
        }
        let moved = self
            .trusted
            .as_ref()
            .is_some_and(|t| !near(&t.location, &candidate));
        if moved && !agree {
            let seen = self
                .pending
                .as_ref()
                .is_some_and(|(p, at)| near(p, &candidate) && now - at >= MINUTE);
            if !seen {
                if !self
                    .pending
                    .as_ref()
                    .is_some_and(|(p, _)| near(p, &candidate))
                {
                    self.pending = Some((candidate, now));
                }
                return keep(self);
            }
        }
        let location = Self::named(net, candidate, false);
        self.accept(location.clone(), Origin::Ip, net.now());
        Some(found(location, false))
    }

    /// One lookup's answer, if it is a place and fits this computer.
    fn candidate(net: &dyn Net, v: &Value, now: Millis) -> Option<Candidate> {
        if v.get("error")
            .is_some_and(|e| !matches!(e, Value::Null | Value::Bool(false)))
            || v.get("success") == Some(&Value::Bool(false))
        {
            return None;
        }
        let (mut lat, mut lon) = (None, None);
        if let Some((a, b)) = field(v, "loc").split_once(',') {
            lat = a.trim().parse::<f64>().ok();
            lon = b.trim().parse::<f64>().ok();
        }
        lat = v.get("latitude").and_then(Value::as_f64).or(lat);
        lon = v.get("longitude").and_then(Value::as_f64).or(lon);
        let (lat, lon) = (lat?, lon?);
        if lat == 0.0 && lon == 0.0 {
            return None;
        }
        let location = Location {
            latitude: lat,
            longitude: lon,
            name: name(field(v, "city"), false),
        };
        if !location.valid() {
            return None;
        }
        // The computer's own country and clock: a proxy's exit differs.
        let mut country = field(v, "country_code").to_ascii_uppercase();
        if country.is_empty() {
            country = field(v, "country").to_ascii_uppercase();
        }
        let ours = net.countries();
        let check_country = country.len() == 2 && !ours.is_empty();
        if check_country && !ours.contains(&country) {
            return None;
        }
        let mut check_clock = false;
        if let (Some(there), Some(here)) =
            (v.get("offset").and_then(Value::as_i64), net.utc_offset(now))
        {
            if (there / 60 - i64::from(here)).abs() >= 30 {
                return None;
            }
            check_clock = true;
        }
        Some(Candidate {
            location,
            verified: check_country && check_clock,
        })
    }

    /// Names a found position in Chinese: a listed place within 50 km (a
    /// precise fix names its district, a network lookup its city), else
    /// OpenStreetMap's name, else 当前位置.
    fn named(net: &dyn Net, mut location: Location, precise: bool) -> Location {
        let c = catalog();
        if let Some(mut i) = c.nearest(location.latitude, location.longitude, NEAR_KM) {
            if !precise && c.places[i].level == Level::District {
                i = c.places[i].parent.unwrap_or(i);
            }
            location.name = c.title(i);
            return location;
        }
        let url = format!(
            "{REVERSE}?format=jsonv2&lat={:.4}&lon={:.4}&zoom=10&accept-language=zh-CN",
            location.latitude, location.longitude
        );
        let chinese = ask(net, &url, false)
            .and_then(|v| {
                let a = v.get("address")?.clone();
                ["city", "town", "county", "municipality", "village", "state"]
                    .iter()
                    .map(|k| name(field(&a, k), true))
                    .find(|n| !n.is_empty())
            })
            .unwrap_or_default();
        location.name = if chinese.is_empty() {
            HERE.into()
        } else {
            chinese
        };
        location
    }

    fn accept(&mut self, location: Location, origin: Origin, now: Millis) {
        self.trusted = Some(Trusted {
            location,
            origin,
            at: now,
        });
        self.pending = None;
        self.checked = now;
        self.valid_until = now
            + match origin {
                Origin::Device => DEVICE_TTL,
                Origin::Ip => IP_TTL,
            };
    }

    /// What it trusts, for the cache file.
    pub fn save(&self) -> Value {
        let place = |l: &Location, at: Millis| json!({ "latitude": l.latitude, "longitude": l.longitude, "name": l.name, "at": at });
        let mut v = json!({});
        if let Some(t) = &self.trusted {
            v = place(&t.location, t.at);
            v["origin"] = json!(if t.origin == Origin::Device {
                "device"
            } else {
                "ip"
            });
            if let Some((p, at)) = &self.pending {
                v["pending"] = place(p, *at);
            }
        }
        v
    }

    /// Back from the cache file: an anchor and a fallback for up to a day;
    /// it still looks again on first use.
    pub fn restore(v: &Value, now: Millis) -> Self {
        let place = |v: &Value| -> Option<(Location, Millis)> {
            let l = Location {
                latitude: v.get("latitude")?.as_f64()?,
                longitude: v.get("longitude")?.as_f64()?,
                name: name(v.get("name")?.as_str()?, false),
            };
            let at = v.get("at")?.as_i64()?;
            (l.valid() && !l.name.is_empty() && at > 0 && at <= now).then_some((l, at))
        };
        let Some((location, at)) = place(v).filter(|(_, at)| now - at < DAY) else {
            return Self::default();
        };
        let origin = match v.get("origin").and_then(Value::as_str) {
            Some("device") => Origin::Device,
            Some("ip") => Origin::Ip,
            _ => return Self::default(),
        };
        Self {
            trusted: Some(Trusted {
                location,
                origin,
                at,
            }),
            pending: v
                .get("pending")
                .and_then(place)
                .filter(|(_, at)| now - at <= PENDING_TTL),
            checked: 0,
            valid_until: 0,
        }
    }
}

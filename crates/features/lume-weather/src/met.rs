//! MET Norway's forecast (`locationforecast/2.0/compact`) as the widget
//! shows it (`core/weather/weather_codec.cpp`): now, the next six hours
//! and up to three days, in the place's own clock. Conditions are named in
//! the original's WMO terms.

use lume_calendar::Date;
use serde_json::Value;

pub type Millis = i64;
pub const MINUTE: Millis = 60_000;
pub const HOUR: Millis = 60 * MINUTE;
pub const DAY: Millis = 24 * HOUR;
pub const MET_URL: &str = "https://api.met.no/weatherapi/locationforecast/2.0/compact";
/// A longer answer is no forecast.
pub const MAX_BYTES: usize = 512 * 1024;

/// A place to forecast.
#[derive(Debug, Clone, PartialEq)]
pub struct Location {
    pub latitude: f64,
    pub longitude: f64,
    /// As shown (`当前位置` when it has none).
    pub name: String,
}

impl Location {
    pub fn valid(&self) -> bool {
        (-90.0..=90.0).contains(&self.latitude)
            && (-180.0..=180.0).contains(&self.longitude)
            && self.name.chars().count() <= 60
    }
}

/// A WMO weather code and its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Condition {
    pub code: u16,
    pub label: &'static str,
    /// The symbol's own day or night, when it says.
    pub day: Option<bool>,
}

/// The original's names for the WMO codes.
pub fn label(code: u16) -> &'static str {
    match code {
        0 => "晴",
        1 => "晴间多云",
        2 => "多云",
        3 => "阴",
        45 => "雾",
        48 => "雾凇",
        51 => "小毛毛雨",
        53 => "毛毛雨",
        55 => "强毛毛雨",
        56 => "轻冻毛毛雨",
        57 => "冻毛毛雨",
        61 => "小雨",
        63 => "中雨",
        65 => "大雨",
        66 => "轻冻雨",
        67 => "冻雨",
        71 => "小雪",
        73 => "中雪",
        75 => "大雪",
        77 => "米雪",
        80 => "小阵雨",
        81 => "阵雨",
        82 => "强阵雨",
        85 => "小阵雪",
        86 => "强阵雪",
        95 => "雷雨",
        96 => "雷雨伴冰雹",
        99 => "强雷雨伴冰雹",
        _ => "未知天气",
    }
}

/// A MET symbol (`partlycloudy_day`, `lightrainandthunder`, …) as a
/// condition; `None` for one MET does not define.
pub fn condition(symbol: &str) -> Option<Condition> {
    let mut plain = symbol;
    let mut day = None;
    for (suffix, is_day) in [
        ("_day", Some(true)),
        ("_night", Some(false)),
        ("_polartwilight", None),
    ] {
        if let Some(rest) = plain.strip_suffix(suffix) {
            plain = rest;
            day = is_day;
            break;
        }
    }
    let thunder = plain.ends_with("andthunder");
    let plain = plain.strip_suffix("andthunder").unwrap_or(plain);
    // MET spells two light-sleet symbols with a doubled s.
    let plain = plain.replacen("lightss", "lights", 1);
    let code = match plain.as_str() {
        "clearsky" => 0,
        "fair" => 1,
        "partlycloudy" => 2,
        "cloudy" => 3,
        "fog" => 45,
        "lightrain" => 61,
        "rain" => 63,
        "heavyrain" => 65,
        "lightrainshowers" => 80,
        "rainshowers" => 81,
        "heavyrainshowers" => 82,
        "lightsnow" | "lightsleet" => 71,
        "snow" | "sleet" => 73,
        "heavysnow" | "heavysleet" => 75,
        "lightsnowshowers" | "snowshowers" | "lightsleetshowers" | "sleetshowers" => 85,
        "heavysnowshowers" | "heavysleetshowers" => 86,
        _ => return None,
    };
    let label = if thunder {
        "雷阵雨"
    } else if plain.contains("sleet") {
        "雨夹雪"
    } else {
        label(code)
    };
    Some(Condition {
        code: if thunder { 95 } else { code },
        label,
        day,
    })
}

/// A local clock reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Local {
    pub date: Date,
    pub hour: u8,
    pub minute: u8,
}

/// `at` on a clock `offset` minutes from UTC.
pub fn local(at: Millis, offset: i32) -> Option<Local> {
    let t = at.checked_add(Millis::from(offset) * MINUTE)?;
    let days = t.div_euclid(DAY);
    let rest = t.rem_euclid(DAY);
    Some(Local {
        date: Date::from_epoch_days(i32::try_from(days).ok()?)?,
        hour: (rest / HOUR) as u8,
        minute: (rest % HOUR / MINUTE) as u8,
    })
}

/// `2026-12-20T08:00:00Z` (fractions allowed) as milliseconds.
pub fn parse_utc(text: &str) -> Option<Millis> {
    let b = text.as_bytes();
    if !(20..=30).contains(&b.len()) || b[b.len() - 1] != b'Z' {
        return None;
    }
    let num = |from: usize, len: usize| -> Option<i32> {
        let s = text.get(from..from + len)?;
        s.bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| s.parse().ok())?
    };
    if b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let date = Date::new(num(0, 4)?, num(5, 2)?, num(8, 2)?);
    let (hour, minute, second) = (num(11, 2)?, num(14, 2)?, num(17, 2)?);
    if !(0..24).contains(&hour) || !(0..60).contains(&minute) || !(0..60).contains(&second) {
        return None;
    }
    let mut millis = 0;
    if b.len() > 20 {
        let fraction = text.get(20..b.len() - 1)?;
        if b[19] != b'.' || fraction.is_empty() || !fraction.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        millis = format!("{fraction:0<3}")[..3].parse().ok()?;
    }
    Some(
        Millis::from(date.days_since_epoch()?) * DAY
            + Millis::from(hour) * HOUR
            + Millis::from(minute) * MINUTE
            + Millis::from(second) * 1000
            + millis,
    )
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hour {
    pub at: Local,
    pub temperature: f64,
    pub condition: Condition,
    pub day: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Day {
    pub date: Date,
    pub high: f64,
    pub low: f64,
    pub condition: Condition,
}

/// One forecast, as shown.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    /// The choice it answers (`auto` or `geo-…`).
    pub city: String,
    pub location: Location,
    /// The place's offset from UTC, minutes.
    pub offset: i32,
    /// When it was fetched, when MET published it, and the hour it is for.
    pub fetched: Millis,
    pub published: Millis,
    pub valid: Millis,
    pub temperature: f64,
    pub humidity: f64,
    /// km/h.
    pub wind_speed: f64,
    pub wind_direction: Option<f64>,
    pub pressure: Option<f64>,
    pub uv: Option<f64>,
    pub precipitation: Option<f64>,
    pub condition: Condition,
    pub day: bool,
    /// The place came from the network address alone, and the lookups
    /// disagreed: shown with a note.
    pub approximate: bool,
    /// Now and the next five hours.
    pub hours: Vec<Hour>,
    /// Today (what is left of it), tomorrow, the day after.
    pub days: Vec<Day>,
}

fn number(v: &Value, lo: f64, hi: f64) -> Option<f64> {
    v.as_f64()
        .filter(|n| n.is_finite() && (lo..=hi).contains(n))
}

/// A forecast from MET's answer; `None` when it is not one, is stale (over
/// 12 hours old) or does not reach six hours ahead of `now`.
pub fn parse(
    body: &str,
    city: &str,
    location: &Location,
    offset: i32,
    now: Millis,
    fetched: Millis,
) -> Option<Snapshot> {
    if body.is_empty() || body.len() > MAX_BYTES || !location.valid() || fetched > now {
        return None;
    }
    let root: Value = serde_json::from_str(body).ok()?;
    let properties = root.get("properties")?;
    let published = parse_utc(properties.pointer("/meta/updated_at")?.as_str()?)?;
    if published > now + 10 * MINUTE || now - published > 12 * HOUR {
        return None;
    }
    let series = properties.get("timeseries")?.as_array()?;
    if !(6..=300).contains(&series.len()) {
        return None;
    }
    let mut times = Vec::with_capacity(series.len());
    for point in series {
        let t = parse_utc(point.get("time")?.as_str()?)?;
        if times.last().is_some_and(|last| t <= *last) || !point.get("data")?.is_object() {
            return None;
        }
        times.push(t);
    }
    let index = times.partition_point(|t| *t <= now).saturating_sub(1);
    if (times[index] - now).abs() > HOUR || series.len() - index < 6 {
        return None;
    }
    let temperature = |i: usize| {
        number(
            series[i].pointer("/data/instant/details/air_temperature")?,
            -100.0,
            70.0,
        )
    };
    let symbol = |i: usize, period: &str| {
        condition(
            series[i]
                .pointer(&format!("/data/{period}/summary/symbol_code"))?
                .as_str()?,
        )
    };
    let mut hours = Vec::with_capacity(6);
    for i in index..index + 6 {
        if times[i] != times[index] + (i - index) as Millis * HOUR {
            return None;
        }
        let at = local(times[i], offset)?;
        let c = symbol(i, "next_1_hours")?;
        hours.push(Hour {
            at,
            temperature: temperature(i)?,
            condition: c,
            day: c.day.unwrap_or((6..18).contains(&at.hour)),
        });
    }
    let mut days: Vec<Day> = Vec::with_capacity(3);
    for (i, t) in times.iter().enumerate().skip(index) {
        let date = local(*t, offset)?.date;
        let t = temperature(i)?;
        if let Some(day) = days.iter_mut().find(|d| d.date == date) {
            day.high = day.high.max(t);
            day.low = day.low.min(t);
        } else if days.len() == 3 {
            break;
        } else {
            let c = ["next_1_hours", "next_6_hours", "next_12_hours"]
                .iter()
                .find_map(|p| symbol(i, p))?;
            days.push(Day {
                date,
                high: t,
                low: t,
                condition: c,
            });
        }
    }
    let details = series[index].pointer("/data/instant/details")?;
    let optional = |k: &str, lo, hi| details.get(k).and_then(|v| number(v, lo, hi));
    let now_hour = &hours[0];
    Some(Snapshot {
        city: city.to_owned(),
        location: location.clone(),
        offset,
        fetched,
        published,
        valid: times[index],
        temperature: now_hour.temperature,
        humidity: number(details.get("relative_humidity")?, 0.0, 100.0)?,
        wind_speed: number(details.get("wind_speed")?, 0.0, 150.0)? * 3.6,
        wind_direction: optional("wind_from_direction", 0.0, 360.0),
        pressure: optional("air_pressure_at_sea_level", 300.0, 1200.0),
        uv: optional("ultraviolet_index_clear_sky", 0.0, 30.0),
        precipitation: series[index]
            .pointer("/data/next_1_hours/details/probability_of_precipitation")
            .and_then(|v| number(v, 0.0, 100.0)),
        condition: now_hour.condition,
        day: now_hour.day,
        approximate: false,
        hours,
        days,
    })
}

/// A whole number of degrees ("--" for nonsense).
pub fn degrees(v: f64) -> String {
    if v.is_finite() && (-273.0..=1000.0).contains(&v) {
        format!("{}", (v + 0.5).floor() as i32)
    } else {
        "--".into()
    }
}

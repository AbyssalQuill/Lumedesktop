use std::sync::Arc;
use std::time::{Duration, Instant};

use lume_platform::headless::HeadlessHost;
use lume_platform::net::{Net, Response, ScriptedNet};
use lume_platform::{Event, MenuItem};
use lume_scene::Op;
use lume_widget::panel::Content;
use lume_widget::{Board, Instance, Widget};

use crate::forecast::{Failure, Forecasts, http_date};
use crate::locate::{CHINA, Found, Locator};
use crate::met::{self, DAY, HOUR, Location, MINUTE, Millis, parse, parse_utc};
use crate::places::{Level, catalog};
use crate::worker::Miss;
use crate::{WeatherWidget, brief, draw};

/// 2026-12-20 08:00 UTC.
const NOW: Millis = 1_797_753_600_000;

fn iso(t: Millis) -> String {
    let l = met::local(t, 0).unwrap();
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:00Z",
        l.date.year, l.date.month, l.date.day, l.hour, l.minute
    )
}

/// MET's answer from `start`: 60 hourly points, warming then cooling.
fn met_body(start: Millis) -> String {
    let symbols = [
        "clearsky_day",
        "fair_day",
        "partlycloudy_night",
        "rainshowersandthunder_day",
        "lightssleetshowers_night",
        "fog",
    ];
    let points: Vec<String> = (0..60)
        .map(|i| {
            let t = 10.0 + (i % 12) as f64 - if i % 24 >= 12 { 6.0 } else { 0.0 };
            format!(
                r#"{{"time":"{}","data":{{"instant":{{"details":{{"air_temperature":{t},"relative_humidity":61.5,"wind_speed":3.0,"air_pressure_at_sea_level":1012.0}}}},"next_1_hours":{{"summary":{{"symbol_code":"{}"}},"details":{{"probability_of_precipitation":20}}}}}}}}"#,
                iso(start + i * HOUR),
                symbols[i as usize % symbols.len()]
            )
        })
        .collect();
    format!(
        r#"{{"properties":{{"meta":{{"updated_at":"{}"}},"timeseries":[{}]}}}}"#,
        iso(start - HOUR),
        points.join(",")
    )
}

fn here() -> Location {
    Location {
        latitude: 23.117,
        longitude: 113.25,
        name: "广州市".into(),
    }
}

#[test]
fn met_answers_read_as_the_original_shows_them() {
    assert_eq!(parse_utc("2026-12-20T08:00:00Z"), Some(NOW));
    assert_eq!(parse_utc("2026-12-20T08:00:00.25Z"), Some(NOW + 250));
    assert_eq!(parse_utc("2026-12-20 08:00:00Z"), None);
    assert_eq!(http_date("Sun, 20 Dec 2026 08:00:00 GMT"), Some(NOW));
    let c = met::condition("lightssleetshowers_night").unwrap();
    assert_eq!((c.code, c.label, c.day), (85, "雨夹雪", Some(false)));
    assert_eq!(met::condition("rainandthunder").unwrap().label, "雷阵雨");
    assert!(met::condition("sunny").is_none());
    let s = parse(
        &met_body(NOW),
        "auto",
        &here(),
        CHINA,
        NOW + 10 * MINUTE,
        NOW,
    )
    .unwrap();
    assert_eq!(s.hours.len(), 6);
    assert_eq!(s.temperature, 10.0);
    assert_eq!(s.condition.label, "晴");
    assert_eq!(s.wind_speed, 3.0 * 3.6);
    assert_eq!(s.hours[0].at.hour, 16, "Beijing time");
    assert_eq!(draw::hour_label(1, &s.hours[1]), "17时");
    // Today is what is left of it, then two more days.
    assert_eq!(s.days.len(), 3);
    assert_eq!(s.days[0].date, lume_calendar::Date::new(2026, 12, 20));
    assert!(s.days[0].high >= s.days[0].low);
    // Too old, or not reaching six hours ahead: no forecast.
    assert!(parse(&met_body(NOW), "auto", &here(), CHINA, NOW + 13 * HOUR, NOW).is_none());
    assert!(parse(&met_body(NOW - 55 * HOUR), "auto", &here(), CHINA, NOW, NOW).is_none());
    let b = brief(&crate::worker::Reading {
        snapshot: Some(s),
        loading: false,
        miss: None,
    })
    .unwrap();
    assert_eq!((b.temperature, b.code, b.city.as_str()), (10, 0, "广州市"));
}

#[test]
fn the_places_are_the_menu_tree() {
    let c = catalog();
    let gz = c.find("guangzhou").unwrap();
    assert_eq!(c.places[gz].name, "广州市");
    assert_eq!(c.find("geo-1809858"), Some(gz));
    assert_eq!(c.choice(gz).unwrap(), "geo-1809858");
    let tianhe = c.places.iter().position(|p| p.name == "天河区").unwrap();
    assert_eq!(c.title(tianhe), "广州 · 天河区");
    assert_eq!(c.places[c.places[tianhe].parent.unwrap()].name, "广州市");
    // Near Guangzhou's centre: a district, inside the city.
    let near = c.nearest(23.13, 113.26, 50.0).unwrap();
    assert_eq!(c.places[near].level, Level::District);
    assert!(
        c.nearest(48.85, 2.35, 50.0).is_none(),
        "Paris is not listed"
    );
    // Provinces in pinyin order: 安徽 first.
    assert_eq!(c.places[0].name, "安徽");
}

fn net() -> Arc<ScriptedNet> {
    let n = ScriptedNet {
        countries: vec!["CN".into()],
        offset: CHINA,
        ..ScriptedNet::default()
    };
    n.set_now(NOW);
    Arc::new(n)
}

#[test]
fn automatic_places_need_agreeing_lookups_and_fit_the_computer() {
    let n = net();
    let ipsb = r#"{"city":"Guangzhou","country_code":"CN","latitude":23.12,"longitude":113.25,"offset":28800}"#;
    n.answer("https://api.ip.sb/", 200, ipsb);
    n.answer(
        "https://ipinfo.io/",
        200,
        r#"{"city":"Guangzhou","country":"CN","loc":"23.13,113.26"}"#,
    );
    let mut l = Locator::default();
    let f = l.resolve(n.as_ref(), "auto").unwrap();
    assert_eq!(f.location.name, "广州市", "a lookup names its city");
    assert_eq!((f.offset, f.approximate), (CHINA, false));
    // Trusted for half an hour: no more lookups.
    let asked = n.urls().len();
    n.set_now(NOW + 10 * MINUTE);
    assert_eq!(l.resolve(n.as_ref(), "auto"), Some(f.clone()));
    assert_eq!(n.urls().len(), asked);
    // Kept in the cache file, for a day.
    let saved = l.save();
    assert!(
        Locator::restore(&saved, NOW + DAY + 1)
            .resolve_offline(n.as_ref(), "auto")
            .is_none()
    );
    let back = Locator::restore(&saved, NOW + HOUR);
    assert_eq!(
        back.resolve_offline(n.as_ref(), "auto").unwrap().location,
        f.location
    );

    // A VPN's exit in another country is no evidence of where we are.
    let n = net();
    n.answer("https://api.ip.sb/", 200, r#"{"city":"Tokyo","country_code":"JP","latitude":35.68,"longitude":139.69,"offset":32400}"#);
    n.answer(
        "https://ipinfo.io/",
        200,
        r#"{"city":"Tokyo","country":"JP","loc":"35.68,139.69"}"#,
    );
    assert_eq!(Locator::default().resolve(n.as_ref(), "auto"), None);

    // A precise system fix wins and names the district.
    let n = net();
    *n.fix.lock().unwrap() = Some(lume_platform::net::Fix {
        latitude: 23.12,
        longitude: 113.39,
        accuracy_meters: 30.0,
        source: lume_platform::net::FixSource::Wifi,
        at: NOW - MINUTE,
    });
    let f = Locator::default().resolve(n.as_ref(), "auto").unwrap();
    assert_eq!(f.location.name, "广州 · 天河区");
    assert!(n.urls().is_empty(), "no lookups after a precise fix");
}

#[test]
fn met_is_asked_as_its_terms_ask() {
    let n = net();
    let place = Found {
        location: here(),
        offset: CHINA,
        approximate: false,
    };
    let mut f = Forecasts::default();
    n.queue(
        "https://api.met.no/",
        Some(Response {
            status: 200,
            body: met_body(NOW),
            expires: "Sun, 20 Dec 2026 08:30:00 GMT".into(),
            last_modified: "Sun, 20 Dec 2026 07:00:00 GMT".into(),
            ..Response::default()
        }),
    );
    assert!(f.fetch(n.as_ref(), "auto", &place).is_ok());
    let asked = n.asked.lock().unwrap()[0].clone();
    assert!(
        asked.url.ends_with("?lat=23.1170&lon=113.2500"),
        "{}",
        asked.url
    );
    assert!(
        asked
            .headers
            .iter()
            .any(|(k, v)| k == "User-Agent" && v.starts_with("Lume/"))
    );
    // Before Expires the kept answer serves.
    n.set_now(NOW + 20 * MINUTE);
    assert!(f.fetch(n.as_ref(), "auto", &place).is_ok());
    assert_eq!(n.urls().len(), 1);
    // After it, the next ask says what it has; 304 keeps it.
    n.set_now(NOW + 40 * MINUTE);
    n.answer("https://api.met.no/", 304, "");
    assert!(f.fetch(n.as_ref(), "auto", &place).is_ok());
    let second = n.asked.lock().unwrap()[1].clone();
    assert!(second.headers.contains(&(
        "If-Modified-Since".into(),
        "Sun, 20 Dec 2026 07:00:00 GMT".into()
    )));
    // A refusal's Retry-After is honoured.
    n.set_now(NOW + 2 * HOUR);
    n.queue(
        "https://api.met.no/",
        Some(Response {
            status: 429,
            retry_after: "600".into(),
            ..Response::default()
        }),
    );
    assert_eq!(
        f.fetch(n.as_ref(), "auto", &place),
        Err(Failure::Wait(NOW + 2 * HOUR + 10 * MINUTE))
    );
    assert_eq!(
        f.fetch(n.as_ref(), "auto", &place),
        Err(Failure::Wait(NOW + 2 * HOUR + 10 * MINUTE))
    );
    assert_eq!(n.urls().len(), 3, "no ask while told to wait");
    // The kept answers survive a restart.
    let back = Forecasts::restore(&f.save(), NOW + 2 * HOUR);
    assert!(back.peek("auto", &place, NOW + 2 * HOUR).is_some());
}

fn texts(host: &HeadlessHost, w: &WeatherWidget) -> Vec<String> {
    host.surfaces[&w.surface().unwrap()]
        .scene
        .as_ref()
        .unwrap()
        .ops()
        .iter()
        .filter_map(|op| match op {
            Op::Text { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// Ticks until the thread's answer is in (or two seconds pass).
fn settle(w: &mut WeatherWidget, host: &mut HeadlessHost, board: &mut Board) {
    let until = Instant::now() + Duration::from_secs(2);
    while Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
        let id = *host.timers.keys().last().unwrap();
        w.event(host, board, &Event::Timer(id));
        if !w.content.reading.loading {
            return;
        }
    }
}

#[test]
fn the_widget_shows_a_chosen_place_and_tells_the_board() {
    let dir = std::env::temp_dir().join(format!("lume-weather-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("weather-preferences.json");
    std::fs::create_dir_all(&dir).unwrap();
    // The original's nine names still read.
    std::fs::write(
        dir.join("weather-preferences.json.look"),
        r#"{"version":1,"style":2,"city":"guangzhou"}"#,
    )
    .unwrap();
    let n = net();
    n.answer("https://api.met.no/", 200, &met_body(NOW));
    let mut host = HeadlessHost::new();
    host.net = Some(Arc::clone(&n));
    let mut board = Board::default();
    let mut w = WeatherWidget::open(0x800, &path);
    w.switch(&mut host, &mut board, true);
    assert_eq!(w.content.look.city, "geo-1809858");
    assert!(texts(&host, &w).contains(&"正在获取".to_owned()));
    settle(&mut w, &mut host, &mut board);
    let t = texts(&host, &w);
    assert!(
        t.contains(&"广州市".to_owned()) && t.contains(&"10°".to_owned()),
        "{t:?}"
    );
    assert!(t.contains(&"现在".to_owned()));
    assert_eq!(board.weather().map(|b| b.temperature), Some(10));
    assert!(board.take_data_changed());
    // Every style draws it.
    for style in 1..=4 {
        w.content.look.style = style;
        w.redraw(&mut host, &board);
        assert!(texts(&host, &w).iter().any(|s| s == "10°"), "style {style}");
    }
    // 手动定位 lists 自动定位, then the provinces; a pick switches.
    let tail = w.content.menu_tail();
    let MenuItem::Submenu { label, items } = &tail[1] else {
        panic!()
    };
    assert_eq!(label, "手动定位");
    assert!(
        matches!(&items[0], MenuItem::Action { label, checked: false, .. } if label == "自动定位")
    );
    assert!(matches!(&items[2], MenuItem::Submenu { label, .. } if label == "安徽"));
    n.answer("https://api.ip.sb/", 200, r#"{"city":"Guangzhou","country_code":"CN","latitude":23.12,"longitude":113.25,"offset":28800}"#);
    n.answer(
        "https://ipinfo.io/",
        200,
        r#"{"city":"Guangzhou","country":"CN","loc":"23.13,113.26"}"#,
    );
    n.answer("https://api.met.no/", 200, &met_body(NOW));
    w.event(
        &mut host,
        &mut board,
        &Event::Menu {
            token: 0x0D00_0800,
            item: Some(1471),
        },
    );
    assert_eq!(w.content.look.city, "auto");
    assert!(
        board.weather().is_none(),
        "the old place's weather goes at once"
    );
    settle(&mut w, &mut host, &mut board);
    assert!(w.content.reading.snapshot.is_some());
    let saved = std::fs::read_to_string(dir.join("weather-preferences.json.look")).unwrap();
    assert!(saved.contains("\"auto\""), "{saved}");
    // Off the desktop: nothing more on the board.
    w.switch(&mut host, &mut board, false);
    assert!(board.weather().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn without_a_forecast_it_says_why() {
    let reading = crate::worker::Reading {
        snapshot: None,
        loading: false,
        miss: Some(Miss::Location),
    };
    assert_eq!(draw::status(&reading), "IP 定位失败，可重试或右键手动定位");
    let n = net();
    assert!(
        n.get(&lume_platform::net::Request::get(
            "https://example.invalid/"
        ))
        .is_none()
    );
}

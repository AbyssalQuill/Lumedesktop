//! Renders dock and launchpad frames to SVG and PNG without Windows, so layout, sizes and
//! the icon set can be reviewed on any machine:
//!
//! ```text
//! cargo run -p lume-dock-preview -- docs/images
//! ```
//!
//! Platform images (app icons) are drawn as colored placeholders and glass
//! materials as flat translucent fills; everything else is exact.

use std::path::{Path, PathBuf};

use lume_dock::{Dock, DockConfig, Kind, Preferences};
use lume_geometry::{Edge, Point, Rect};
use lume_launchpad::{Anchor, Launchpad, LaunchpadConfig};
use lume_platform::headless::HeadlessHost;
use lume_platform::{
    App, AppWindow, DesktopItem, Event, Modifiers, PointerEvent, Program, TargetInfo, WindowId,
};
use lume_scene::Color;
use lume_shelf::{Collection, Shelf};

fn main() {
    let out = PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "docs/images".into()),
    );
    std::fs::create_dir_all(&out).expect("output folder");
    genie_frames(&out.join("genie"));
    control_center(&out);
    island(&out);
    clocks(&out.join("clock-faces"));
    panels(&out.join("panel-widgets"));
    weather(&out.join("weather"));
    calendars(&out.join("calendar-themes"));
    todo_sheet(&out.join("todo-editor"));
    todo_board(&out.join("calendar-todo"));
    for (name, luminance, wallpaper) in [
        ("dark", 0.2, Color::rgb(0x2b, 0x3a, 0x4a)),
        ("light", 0.9, Color::rgb(0xe9, 0xed, 0xf2)),
    ] {
        let (mut dock, mut host) = sample(luminance);
        write(&out.join(format!("dock-{name}")), dock.scene(), wallpaper);
        hover(&mut dock, &mut host, "Mail");
        write(
            &out.join(format!("dock-{name}-hover")),
            dock.scene(),
            wallpaper,
        );
    }
    // The window gallery over a running app.
    let (mut dock, mut host) = sample(0.2);
    hover(&mut dock, &mut host, "Browser");
    for id in host.take_timers() {
        dock.event(&mut host, &Event::Timer(id));
    }
    settle(&mut dock, &mut host);
    let (_, gallery) = host.surface("dock-preview").expect("gallery");
    let scene = gallery.scene.clone().expect("gallery scene");
    write(
        &out.join("dock-gallery"),
        &scene,
        Color::rgb(0x2b, 0x3a, 0x4a),
    );
    // The launchpad over the dark wallpaper, then searching.
    let (mut pad, mut host) = launchpad();
    write(
        &out.join("launchpad"),
        &surface_scene(&host, "launchpad"),
        Color::rgb(0x2b, 0x3a, 0x4a),
    );
    let surface = host.surface("launchpad").expect("launchpad").0;
    pad.event(
        &mut host,
        &Event::Text {
            surface,
            text: "o".into(),
        },
    );
    write(
        &out.join("launchpad-search"),
        &surface_scene(&host, "launchpad"),
        Color::rgb(0x2b, 0x3a, 0x4a),
    );
    // The collection view, open over the dimmed grid.
    let (mut pad, mut host) = launchpad();
    let tile = lume_launchpad::layout::Layout::new(pad_size(&host), 100)
        .cell(14)
        .center();
    for event in [
        PointerEvent::Move,
        PointerEvent::Down(lume_platform::Button::Primary),
        PointerEvent::Up(lume_platform::Button::Primary),
    ] {
        pad.event(
            &mut host,
            &Event::Pointer {
                surface,
                position: Point::new(
                    tile.x + lume_launchpad::MARGIN,
                    tile.y + lume_launchpad::MARGIN,
                ),
                event,
                modifiers: Modifiers::default(),
            },
        );
    }
    let mut t = 10.0;
    while host.take_frame_request() && t < 13.0 {
        t += 1.0 / 60.0;
        pad.event(&mut host, &Event::Frame { time: t });
    }
    write(
        &out.join("launchpad-collection"),
        &surface_scene(&host, "launchpad"),
        Color::rgb(0x2b, 0x3a, 0x4a),
    );
    // The dock's collection popup next to its item.
    let mut host = HeadlessHost::new();
    let mut popup = Launchpad::popup(
        LaunchpadConfig::default(),
        Shelf {
            collections: vec![Collection {
                id: "games".into(),
                title: "游戏".into(),
                paths: ["Steam", "Maps", "Music", "Photos", "Notes"]
                    .iter()
                    .map(|n| format!(r"C:\Games\{n}.lnk").into())
                    .collect(),
            }],
            ..Shelf::default()
        },
    );
    let anchor = Anchor {
        work_area: host.monitors[0].work_area,
        dock: Some(Rect::new(900.0, 960.0, 56.0, 62.0)),
        edge: Edge::Bottom,
    };
    popup.toggle_collection(&mut host, anchor, "games");
    let mut t = 0.0;
    while host.take_frame_request() && t < 3.0 {
        t += 1.0 / 60.0;
        popup.event(&mut host, &Event::Frame { time: t });
    }
    write(
        &out.join("collection-popup"),
        &surface_scene(&host, "collection-popup"),
        Color::rgb(0x2b, 0x3a, 0x4a),
    );
    println!("wrote previews to {}", out.display());
}

/// The launchpad panel's size on the headless monitor.
fn pad_size(host: &HeadlessHost) -> lume_geometry::Size {
    let (_, s) = host.surface("launchpad").expect("launchpad");
    let m = lume_launchpad::MARGIN;
    lume_geometry::Size::new(
        s.spec.bounds.width() - 2.0 * m,
        s.spec.bounds.height() - 2.0 * m,
    )
}

fn surface_scene(host: &HeadlessHost, name: &str) -> lume_scene::Scene {
    host.surface(name)
        .and_then(|(_, s)| s.scene.clone())
        .expect("scene")
}

/// An open launchpad with a dozen desktop items and one collection.
fn launchpad() -> (Launchpad, HeadlessHost) {
    let mut host = HeadlessHost::new();
    let names = [
        "Browser",
        "Mail",
        "Files",
        "Music",
        "Photos",
        "Notes",
        "Calendar",
        "Terminal",
        "Code",
        "Steam",
        "Maps",
        "Weather",
        "Calculator",
        "Settings",
    ];
    host.apps.desktop = names
        .iter()
        .map(|n| DesktopItem {
            path: format!(r"C:\Users\me\Desktop\{n}.lnk").into(),
            folder: false,
        })
        .collect();
    let shelf = Shelf {
        collections: vec![Collection {
            id: "games".into(),
            title: "游戏".into(),
            paths: vec![r"C:\Games\a.lnk".into(), r"C:\Games\b.lnk".into()],
        }],
        ..Shelf::default()
    };
    let mut pad = Launchpad::new(LaunchpadConfig::default(), shelf);
    let anchor = Anchor {
        work_area: host.monitors[0].work_area,
        dock: Some(Rect::new(700.0, 960.0, 520.0, 62.0)),
        edge: Edge::Bottom,
    };
    pad.open(&mut host, anchor);
    let surface = host.surface("launchpad").expect("launchpad").0;
    pad.event(
        &mut host,
        &Event::Focus {
            surface,
            focused: true,
        },
    );
    let mut t = 0.0;
    while host.take_frame_request() && t < 3.0 {
        t += 1.0 / 60.0;
        pad.event(&mut host, &Event::Frame { time: t });
    }
    (pad, host)
}

fn sample(luminance: f32) -> (Dock, HeadlessHost) {
    let mut host = HeadlessHost::new();
    host.luminance = Some(luminance);
    let pinned = ["Browser", "Mail", "Files", "Music", "Recycle Bin"];
    for name in pinned {
        host.apps.targets.insert(
            format!(r"C:\Links\{name}.lnk").into(),
            TargetInfo {
                name: name.into(),
                exe: Some(format!(r"C:\Apps\{name}\{name}.exe").into()),
                recycle_bin: name == "Recycle Bin",
                recyclable: true,
                opens_files: true,
            },
        );
    }
    host.apps.programs = vec![
        program(
            r"C:\Apps\Browser\Browser.exe",
            &["Lume 重构方案", "Rust 文档", "Pull request #1"],
            true,
        ),
        program(r"C:\Apps\Terminal\Terminal.exe", &["Terminal"], false),
    ];
    let prefs = Preferences {
        enabled: true,
        pinned: pinned
            .iter()
            .map(|n| format!(r"C:\Links\{n}.lnk").into())
            .collect(),
        ..Default::default()
    };
    let mut dock = Dock::new(
        prefs,
        DockConfig {
            lume_exe: r"C:\Lume\Lume.exe".into(),
            monitor: None,
        },
    );
    dock.start(&mut host);
    (dock, host)
}

fn program(exe: &str, titles: &[&str], foreground: bool) -> Program {
    let name = exe
        .rsplit('\\')
        .next()
        .unwrap_or(exe)
        .trim_end_matches(".exe");
    Program {
        exe: exe.into(),
        name: name.into(),
        windows: titles
            .iter()
            .zip(1u64..)
            .map(|(title, n)| AppWindow {
                id: WindowId(n + exe.len() as u64 * 100),
                title: (*title).into(),
                minimized: false,
            })
            .collect(),
        foreground,
    }
}

fn hover(dock: &mut Dock, host: &mut HeadlessHost, name: &str) {
    let surface = host.surface("dock").expect("dock surface").0;
    let i = dock
        .items()
        .iter()
        .position(|i| i.kind == Kind::Pinned && i.name == name)
        .expect("item");
    let at = icon_center(dock, i);
    dock.event(
        host,
        &Event::Pointer {
            surface,
            position: at,
            event: PointerEvent::Move,
            modifiers: Modifiers::default(),
        },
    );
    settle(dock, host);
}

fn settle(dock: &mut Dock, host: &mut HeadlessHost) {
    let mut t = 0.0;
    while host.take_frame_request() && t < 3.0 {
        t += 1.0 / 60.0;
        dock.event(host, &Event::Frame { time: t });
    }
}

/// Center of item `i` in scene units, recovered from the drawn scene.
fn icon_center(dock: &Dock, i: usize) -> Point {
    let x = lume_dock::metrics::PADDING
        + dock.items()[..i]
            .iter()
            .map(|it| {
                lume_dock::metrics::item_width(it.kind == Kind::Separator, 1.0)
                    + dock.prefs().icon_spacing as f32
            })
            .sum::<f32>()
        + lume_dock::metrics::ICON / 2.0;
    let left = (dock.scene().size.width - plate_length(dock)) / 2.0;
    Point::new(
        left + x,
        lume_dock::metrics::BASELINE - lume_dock::metrics::ICON / 2.0,
    )
}

fn plate_length(dock: &Dock) -> f32 {
    lume_dock::metrics::rest_length(
        dock.items().iter().map(|i| i.kind == Kind::Separator),
        dock.prefs().icon_spacing as f32,
    )
}

/// The control center over the dark wallpaper, then its Wi-Fi page.
fn control_center(out: &Path) {
    use lume_platform::{Choice, Network, Switch, SystemState};
    let mut host = HeadlessHost::new();
    let on = |on| Switch {
        available: true,
        on,
    };
    host.system.state = SystemState {
        wifi: on(true),
        wifi_adapter: true,
        ssid: Some("Home-5G".into()),
        bluetooth: on(true),
        hotspot: on(false),
        airplane: on(false),
        audio: true,
        volume: 46,
        output: "spk".into(),
        outputs: vec![Choice {
            id: "spk".into(),
            name: "扬声器 (Realtek Audio)".into(),
        }],
        brightness: true,
        level: 72,
        display: "d1".into(),
        displays: vec![Choice {
            id: "d1".into(),
            name: "内置显示器".into(),
        }],
        battery: Some((86, false)),
        networks: Some(
            [
                ("Home-5G", 92, true, true),
                ("Cafe Guest", 64, false, false),
                ("Office", 41, false, false),
            ]
            .into_iter()
            .map(|(ssid, signal, known, connected)| Network {
                ssid: ssid.into(),
                signal,
                secured: true,
                known,
                connected,
            })
            .collect(),
        ),
        accent: 0x0000_67c0,
        ..SystemState::default()
    };
    let anchor = lume_control_center::Anchor {
        work_area: Rect::new(0.0, 0.0, 1920.0, 1032.0),
        item: Rect::new(1200.0, 960.0, 56.0, 62.0),
        edge: Edge::Bottom,
    };
    let mut cc = lume_control_center::ControlCenter::new(
        lume_control_center::ControlCenterConfig::default(),
    );
    cc.toggle(&mut host, anchor);
    let surface = host.surface("control-center").expect("panel").0;
    let mut t = 0.0;
    while host.take_frame_request() {
        t += 1.0 / 60.0;
        cc.event(&mut host, &Event::Frame { time: t });
    }
    write(
        &out.join("control-center"),
        cc.scene(),
        Color::rgb(0x2b, 0x3a, 0x4a),
    );
    for event in [
        PointerEvent::Down(lume_platform::Button::Primary),
        PointerEvent::Up(lume_platform::Button::Primary),
    ] {
        cc.event(
            &mut host,
            &Event::Pointer {
                surface,
                position: Point::new(
                    160.0 + lume_control_center::MARGIN,
                    96.0 + lume_control_center::MARGIN,
                ),
                event,
                modifiers: Modifiers::default(),
            },
        );
    }
    write(
        &out.join("control-center-wifi"),
        cc.scene(),
        Color::rgb(0x2b, 0x3a, 0x4a),
    );
}

/// The island: playing, opened, and showing a notice (hanging shape).
fn island(out: &Path) {
    use lume_island::{Display, Island, Shape};
    use lume_platform::{Notice, NowPlaying};
    let mut host = HeadlessHost::new();
    host.media.playing = Some(NowPlaying {
        app: "Spotify.exe".into(),
        title: "晴天".into(),
        artist: "周杰伦 · 叶惠美".into(),
        playing: true,
        position: Some(84.0),
        duration: 269.0,
        read_at: 0.0,
        artwork: None,
        accent: None,
        can_previous: true,
        can_next: true,
    });
    let display = Display {
        shape: Shape::Standard,
        auto_hide: false,
        ..Display::default()
    };
    let mut island = Island::new(display, host.monitors[0].clone());
    island.start(&mut host);
    let settle = |island: &mut Island, host: &mut HeadlessHost| {
        while host.take_frame_request() {
            host.clock += 1.0 / 60.0;
            let time = host.clock;
            island.event(host, &Event::Frame { time });
        }
    };
    settle(&mut island, &mut host);
    let wallpaper = Color::rgb(0x2b, 0x3a, 0x4a);
    write(&out.join("island-compact"), island.scene(), wallpaper);
    island.expand(&mut host, true);
    settle(&mut island, &mut host);
    write(&out.join("island-expanded"), island.scene(), wallpaper);
    island.expand(&mut host, false);
    island.show_notice(
        &mut host,
        Notice {
            source: "qq".into(),
            app: "QQ".into(),
            title: "小林：今晚一起吃饭吗？".into(),
            body: String::new(),
            icon: None,
            token: 1,
        },
    );
    settle(&mut island, &mut host);
    write(&out.join("island-notice"), island.scene(), wallpaper);
}

/// The ten time widget faces at 21:07:30 on a Sunday, two to a row.
fn clocks(base: &Path) {
    use lume_clock::{ClockPrefs, Style, draw};
    use std::fmt::Write as _;
    let mut host = HeadlessHost::new();
    let time = lume_platform::LocalTime {
        year: 2026,
        month: 12,
        day: 20,
        hour: 21,
        minute: 7,
        second: 30,
        millis: 0,
    };
    let (cell_w, cell_h) = (460.0, 250.0);
    let faces = Style::menu();
    let rows = faces.len().div_ceil(2);
    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}"><rect width="{w}" height="{h}" fill="#33495e"/>"##,
        w = cell_w * 2.0,
        h = cell_h * rows as f32,
    );
    host.wall = time;
    for (n, (style, label)) in faces.into_iter().enumerate() {
        let prefs = ClockPrefs::default();
        let mut look = prefs.profiles[style.index()];
        // Alternate the panels so both kinds can be checked.
        if n % 2 == 1 {
            look.material = lume_widget::WidgetMaterial::None;
        }
        let drawn = draw::draw(&host, style, &look, &time, "北京", 1.0);
        let inner = lume_scene::svg::to_svg(&drawn.scene, &lume_icons::inner, None);
        let (x, y) = ((n % 2) as f32 * cell_w, (n / 2) as f32 * cell_h);
        let _ = write!(
            svg,
            r##"<g transform="translate({},{})">{inner}</g><text x="{}" y="{}" font-size="13" fill="#ffffff" fill-opacity="0.6">{label}</text>"##,
            x + (cell_w - drawn.size.width) / 2.0,
            y + 12.0,
            x + 14.0,
            y + cell_h - 12.0,
        );
    }
    svg.push_str("</svg>");
    raster(base, &svg);
}

/// The countdown's three styles and the tomato timer's two, on liquid glass.
fn panels(base: &Path) {
    use lume_scene::Scene;
    use lume_widget::look::{WidgetMaterial, backdrop, panel_radius};
    use std::fmt::Write as _;
    let mut host = HeadlessHost::new();
    host.wall = lume_platform::LocalTime {
        year: 2026,
        month: 12,
        day: 20,
        hour: 21,
        minute: 7,
        second: 30,
        millis: 0,
    };
    let reading = lume_countdown::event::read(
        &lume_countdown::event::Event::default(),
        lume_calendar::Date::new(2026, 12, 20),
    );
    let mut timer = lume_pomodoro::timer::Timer::new(lume_pomodoro::timer::Settings::default());
    timer.start(0);
    timer.advance(7 * 60_000 + 30_000);
    let running = timer.state();
    let mut cells: Vec<Scene> = Vec::new();
    let panel = |size: lume_geometry::Size, draw: &dyn Fn(&mut Scene)| {
        let mut scene = Scene::new(size);
        backdrop(&mut scene, size, WidgetMaterial::Liquid, panel_radius(size));
        draw(&mut scene);
        scene
    };
    let strip = lume_geometry::Size::new(400.0, 190.0);
    let square = lume_geometry::Size::square(190.0);
    for style in 1..=3u8 {
        let size = if style == 1 { strip } else { square };
        let look = lume_countdown::countdown::Look {
            style,
            ..Default::default()
        };
        let scene = panel(size, &|s| {
            lume_countdown::countdown::draw(&host, s, size, &reading, &look);
        });
        cells.push(scene);
    }
    for style in 1..=2u8 {
        let size = if style == 1 { strip } else { square };
        let look = lume_pomodoro::pomodoro::Look {
            style,
            ..Default::default()
        };
        let scene = panel(size, &|s| {
            lume_pomodoro::pomodoro::draw(&host, s, size, &running, &look, None, None);
        });
        cells.push(scene);
    }
    let load = lume_platform::performance::Snapshot {
        cpu: Some(23.0),
        memory: Some(61.0),
        gpu: Some(8.0),
        download: Some(1.4 * 1024.0 * 1024.0),
        upload: Some(86.0 * 1024.0),
        used_memory: 10 << 30,
        total_memory: 16 << 30,
    };
    for style in 1..=3u8 {
        let size = if style == 3 { square } else { strip };
        let look = lume_performance::Look {
            style,
            ..Default::default()
        };
        cells.push(panel(size, &|s| {
            lume_performance::draw(s, size, Some(&load), false, look);
        }));
    }
    let mut svg = String::from(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="1100" height="690" viewBox="0 0 1100 690"><rect width="1100" height="690" fill="#33495e"/>"##,
    );
    let places = [
        (20.0, 20.0),
        (440.0, 20.0),
        (650.0, 20.0),
        (20.0, 250.0),
        (440.0, 250.0),
        (20.0, 480.0),
        (440.0, 480.0),
        (860.0, 480.0),
    ];
    for (scene, (x, y)) in cells.iter().zip(places) {
        let inner = lume_scene::svg::to_svg(scene, &lume_icons::inner, None);
        let _ = write!(svg, r#"<g transform="translate({x},{y})">{inner}</g>"#);
    }
    svg.push_str("</svg>");
    raster(base, &svg);
}

/// The weather widget's four styles, from a made-up MET answer.
fn weather(base: &Path) {
    use lume_scene::Scene;
    use lume_weather::met;
    use lume_widget::look::{WidgetMaterial, backdrop, panel_radius};
    use std::fmt::Write as _;
    let host = HeadlessHost::new();
    // 2026-12-20 01:00 UTC: 9 a.m. in Guangzhou.
    let start: met::Millis = 1_797_728_400_000;
    let iso = |t: met::Millis| {
        let l = met::local(t, 0).unwrap();
        format!(
            "{:04}-{:02}-{:02}T{:02}:00:00Z",
            l.date.year, l.date.month, l.date.day, l.hour
        )
    };
    let symbols = [
        "fair_day",
        "partlycloudy_day",
        "partlycloudy_day",
        "cloudy",
        "lightrain",
        "rain",
    ];
    let temps = [14.0, 16.2, 18.4, 19.6, 18.1, 15.7];
    let points: Vec<String> = (0..60)
        .map(|i: usize| {
            let t = temps[i % 6] - if i >= 6 { 3.0 } else { 0.0 } + (i / 24) as f64;
            format!(
                r#"{{"time":"{}","data":{{"instant":{{"details":{{"air_temperature":{t},"relative_humidity":64,"wind_speed":2.5}}}},"next_1_hours":{{"summary":{{"symbol_code":"{}"}}}}}}}}"#,
                iso(start + i as i64 * met::HOUR),
                symbols[i % 6]
            )
        })
        .collect();
    let body = format!(
        r#"{{"properties":{{"meta":{{"updated_at":"{}"}},"timeseries":[{}]}}}}"#,
        iso(start - met::HOUR),
        points.join(",")
    );
    let place = met::Location {
        latitude: 23.117,
        longitude: 113.25,
        name: "广州 · 天河区".into(),
    };
    let snapshot = met::parse(&body, "auto", &place, 480, start, start).expect("forecast");
    let reading = lume_weather::worker::Reading {
        snapshot: Some(snapshot),
        loading: false,
        miss: None,
    };
    let size = lume_geometry::Size::new(400.0, 190.0);
    let mut svg = String::from(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="860" height="420" viewBox="0 0 860 420"><rect width="860" height="420" fill="#33495e"/>"##,
    );
    for style in 1..=4u8 {
        let mut scene = Scene::new(size);
        backdrop(&mut scene, size, WidgetMaterial::Liquid, panel_radius(size));
        lume_weather::draw::draw(&host, &mut scene, size, &reading, "当前位置", true, style);
        let (x, y) = (
            20.0 + 420.0 * f32::from((style - 1) % 2),
            20.0 + 200.0 * f32::from((style - 1) / 2),
        );
        let inner = lume_scene::svg::to_svg(&scene, &lume_icons::inner, None);
        let _ = write!(svg, r#"<g transform="translate({x},{y})">{inner}</g>"#);
    }
    svg.push_str("</svg>");
    raster(base, &svg);
}

/// The calendar's themes at their starting sizes and a few larger, with
/// the month picker open on one.
fn calendars(base: &Path) {
    use lume_calendar_widget::{Prefs, Theme, draw, model::Model, picker::Picker};
    use lume_geometry::Size;
    use lume_scene::Scene;
    use std::fmt::Write as _;
    let mut host = HeadlessHost::new();
    host.wall = lume_platform::LocalTime {
        year: 2026,
        month: 12,
        day: 20,
        hour: 21,
        minute: 0,
        second: 0,
        millis: 0,
    };
    let today = lume_calendar::Date::new(2026, 12, 20);
    let shots = [
        (Theme::Spacious, Size::new(560.0, 330.0), (20.0, 20.0)),
        (Theme::Split, Size::new(560.0, 300.0), (600.0, 20.0)),
        (Theme::Island, Size::new(480.0, 260.0), (1180.0, 20.0)),
        (Theme::Spacious, Size::new(400.0, 190.0), (20.0, 370.0)),
        (Theme::Split, Size::new(400.0, 190.0), (440.0, 370.0)),
        (Theme::Island, Size::new(320.0, 152.0), (860.0, 370.0)),
        (Theme::Tile, Size::square(190.0), (20.0, 600.0)),
        (Theme::Grid, Size::square(190.0), (230.0, 600.0)),
        (Theme::Countdown, Size::square(190.0), (440.0, 600.0)),
        (Theme::Remaining, Size::square(190.0), (650.0, 600.0)),
    ];
    let mut svg = String::from(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="1680" height="820" viewBox="0 0 1680 820"><rect width="1680" height="820" fill="#33495e"/>"##,
    );
    for (n, (theme, size, (x, y))) in shots.into_iter().enumerate() {
        let prefs = Prefs {
            theme,
            ..Prefs::default()
        };
        let model = Model::new(today, theme);
        let mut scene = Scene::new(size);
        let layout = draw::draw(
            &host,
            &mut scene,
            &prefs,
            &model,
            size,
            &draw::View::default(),
            &host.wall,
            None,
        );
        let inner = lume_scene::svg::to_svg(&scene, &lume_icons::inner, None);
        let _ = write!(svg, r#"<g transform="translate({x},{y})">{inner}</g>"#);
        // The month picker, as it opens on the large split.
        if n == 1 {
            let picker = Picker::new(model.anchor(), today, layout.picker.size);
            let mut ps = Scene::new(layout.picker.size);
            picker.draw(&host, &mut ps, prefs.look(), false);
            let inner = lume_scene::svg::to_svg(&ps, &lume_icons::inner, None);
            let (px, py) = (1240.0, 330.0);
            let _ = write!(svg, r#"<g transform="translate({px},{py})">{inner}</g>"#);
        }
    }
    // The almanac, a panel of its own beside the squares.
    let size = Size::new(400.0, 190.0);
    let mut scene = Scene::new(size);
    lume_widget::look::backdrop(
        &mut scene,
        size,
        lume_widget::WidgetMaterial::Liquid,
        lume_widget::look::panel_radius(size),
    );
    let page = lume_almanac::Page::for_date(today);
    lume_almanac::draw(&host, &mut scene, size, &page, [0.0; 2]);
    let inner = lume_scene::svg::to_svg(&scene, &lume_icons::inner, None);
    let _ = write!(svg, r#"<g transform="translate(860,600)">{inner}</g>"#);
    svg.push_str("</svg>");
    raster(base, &svg);
}

/// The to-do editor: adding a task; editing one with the date card open;
/// the same scrolled to its sub-steps and notes.
fn todo_sheet(base: &Path) {
    use lume_calendar::Date;
    use lume_calendar::zone::{Clock as _, LocalDateTime, ZoneClock};
    use lume_platform::{Button, Event, Modifiers, PointerEvent};
    use lume_todo::{Command, Patch, Reminder, Schedule, Store, Subtask};
    use lume_todo_editor::{Editor, layout::Part};
    use std::fmt::Write as _;
    let dir = std::env::temp_dir().join(format!("lume-preview-todo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut host = HeadlessHost::new();
    let zone = host.zone;
    let clock = ZoneClock::new(move |_| Some(zone));
    let today = Date::new(2026, 12, 20);
    host.epoch = clock.instant(&LocalDateTime::at(today, 21, 0)).unwrap_or(0);
    let start = clock
        .instant(&LocalDateTime::at(Date::new(2026, 12, 22), 14, 0))
        .unwrap_or(0);
    let step = |id: &str, title: &str, completed| Subtask {
        id: id.into(),
        title: title.into(),
        completed,
    };
    let task = Patch {
        title: Some("交数据库实验报告".into()),
        notes: Some("第二版要补上索引的对比实验，截图放在附录。".into()),
        schedule: Some(Schedule {
            start,
            end: start + 5_400_000,
        }),
        color: Some(lume_todo::Color::Blue),
        reminder: Some(Reminder::Before(30 * 60_000)),
        subtasks: Some(vec![
            step("s1", "整理实验数据", true),
            step("s2", "画性能对比图", false),
        ]),
        ..Patch::default()
    };
    let mut store = Store::open(&dir, &clock);
    if store
        .dispatch(&Command::Add(task), host.epoch, &clock, &mut || "a".into())
        .is_err()
    {
        return;
    }
    let near = Rect::new(600.0, 300.0, 300.0, 200.0);
    let mut editor = Editor::new(&dir);
    let mut shots = Vec::new();
    let mut shoot = |host: &HeadlessHost, editor: &Editor| {
        if let Some(s) = editor
            .surface()
            .and_then(|id| host.surfaces[&id].scene.clone())
        {
            shots.push(s);
        }
    };
    editor.open(&mut host, None, today, near);
    shoot(&host, &editor);
    editor.close(&mut host);
    editor.open(&mut host, Some("a".into()), today, near);
    let surface = editor.surface().unwrap_or(lume_platform::SurfaceId(0));
    let press = |host: &mut HeadlessHost, editor: &mut Editor, at: Point| {
        for e in [
            PointerEvent::Down(Button::Primary),
            PointerEvent::Up(Button::Primary),
        ] {
            editor.event(
                host,
                &Event::Pointer {
                    surface,
                    position: at,
                    event: e,
                    modifiers: Modifiers::default(),
                },
            );
        }
    };
    if let Some(r) = editor.part(Part::Date) {
        press(&mut host, &mut editor, r.center());
    }
    shoot(&host, &editor);
    if let Some(r) = editor.part(Part::Date) {
        press(&mut host, &mut editor, r.center());
    }
    editor.event(
        &mut host,
        &Event::Pointer {
            surface,
            position: Point::new(280.0, 400.0),
            event: PointerEvent::Scroll { dx: 0.0, dy: -10.0 },
            modifiers: Modifiers::default(),
        },
    );
    shoot(&host, &editor);
    let _ = std::fs::remove_dir_all(&dir);
    let h = shots.iter().map(|s| s.size.height).fold(0.0, f32::max);
    let (w, total_h) = (shots.len() as f32 * 600.0 + 40.0, h + 40.0);
    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{total_h}" viewBox="0 0 {w} {total_h}"><rect width="{w}" height="{total_h}" fill="#33495e"/>"##
    );
    for (i, scene) in shots.iter().enumerate() {
        let inner = lume_scene::svg::to_svg(scene, &lume_icons::inner, None);
        let _ = write!(
            svg,
            r#"<g transform="translate({},20)">{inner}</g>"#,
            20.0 + i as f32 * 600.0
        );
    }
    svg.push_str("</svg>");
    raster(base, &svg);
}

/// The calendar's to-do board (样式三) in its four views, and the split
/// month with items in its days.
fn todo_board(base: &Path) {
    use lume_calendar::Date;
    use lume_calendar::zone::{Clock as _, LocalDateTime, ZoneClock};
    use lume_calendar_widget::board::{Todos, dates};
    use lume_calendar_widget::{Prefs, Theme, draw, model::Model, theme::BoardView};
    use lume_geometry::Size;
    use lume_scene::Scene;
    use lume_todo::{Color as Label, Command, Patch, Schedule, Store};
    use std::fmt::Write as _;
    let dir = std::env::temp_dir().join(format!("lume-preview-board-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut host = HeadlessHost::new();
    host.wall = lume_platform::LocalTime {
        year: 2026,
        month: 12,
        day: 20,
        hour: 9,
        minute: 20,
        second: 0,
        millis: 0,
    };
    let zone = host.zone;
    let clock = ZoneClock::new(move |_| Some(zone));
    let today = Date::new(2026, 12, 20);
    let at = |d: i32, h: i32, m: i32| {
        clock
            .instant(&LocalDateTime::at(Date::new(2026, 12, d), h, m))
            .unwrap_or(0)
    };
    host.epoch = at(20, 9, 20);
    let mut store = Store::open(&dir, &clock);
    let items = [
        ("早读英语", 20, 8, 0, 40, Label::Green),
        ("数据库实验报告", 20, 10, 0, 90, Label::Blue),
        ("小组讨论", 20, 10, 30, 60, Label::Orange),
        ("跑步", 20, 18, 30, 45, Label::None),
        ("高数复习", 21, 14, 0, 120, Label::Red),
        ("取快递", 22, 12, 0, 20, Label::Yellow),
        ("期末考试：操作系统", 24, 9, 0, 120, Label::Red),
        ("寄明信片", 26, 16, 0, 30, Label::None),
    ];
    for (n, (title, d, h, m, minutes, color)) in items.into_iter().enumerate() {
        let start = at(d, h, m);
        let patch = Patch {
            title: Some(title.into()),
            schedule: Some(Schedule {
                start,
                end: start + i64::from(minutes) * 60_000,
            }),
            color: Some(color),
            ..Patch::default()
        };
        let _ = store.dispatch(&Command::Add(patch), host.epoch, &clock, &mut || {
            format!("t{n}")
        });
    }
    let shots = [
        (Theme::Todo, BoardView::All, (20.0, 20.0)),
        (Theme::Todo, BoardView::Day, (880.0, 20.0)),
        (Theme::Todo, BoardView::Week, (20.0, 560.0)),
        (Theme::Todo, BoardView::Month, (880.0, 560.0)),
    ];
    let size = Size::new(820.0, 500.0);
    let mut svg = String::from(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="1720" height="1100" viewBox="0 0 1720 1100"><rect width="1720" height="1100" fill="#33495e"/>"##,
    );
    for (theme, view, (x, y)) in shots {
        let prefs = Prefs {
            theme,
            board_view: view,
            ..Prefs::default()
        };
        let model = Model::new(today, theme);
        let todos = Todos {
            days: lume_todo::view::Days::new(store.tasks(), &dates(&model), &clock),
            now: host.epoch,
            usable: true,
            status: String::new(),
        };
        let mut scene = Scene::new(size);
        draw::draw(
            &host,
            &mut scene,
            &prefs,
            &model,
            size,
            &draw::View::default(),
            &host.wall,
            Some(&todos),
        );
        let inner = lume_scene::svg::to_svg(&scene, &lume_icons::inner, None);
        let _ = write!(svg, r#"<g transform="translate({x},{y})">{inner}</g>"#);
    }
    let _ = std::fs::remove_dir_all(&dir);
    svg.push_str("</svg>");
    raster(base, &svg);
}

/// The genie (D42) as the compositor draws it: each frame's strips of a
/// striped window, at a few points of its way into a dock icon.
fn genie_frames(base: &Path) {
    use std::fmt::Write as _;
    let mut svg = String::from(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="1440" height="400" viewBox="0 0 1440 400"><rect width="1440" height="400" fill="#2b3a4a"/>"##,
    );
    let mut strips = Vec::new();
    for (n, progress) in [0.0, 0.3, 0.55, 0.8].into_iter().enumerate() {
        let x0 = n as f32 * 360.0;
        let window = Rect::new(x0 + 40.0, 24.0, 280.0, 190.0);
        let icon = Rect::new(x0 + 214.0, 338.0, 40.0, 40.0);
        let _ = write!(
            svg,
            r##"<rect x="{}" y="328" width="240" height="60" rx="18" fill="#ffffff" fill-opacity="0.16"/>"##,
            x0 + 60.0
        );
        let opacity = lume_motion::genie(window, icon, Edge::Bottom, progress, 64, &mut strips);
        for s in &strips {
            let light = if (s.source.y() / 24.0) as usize % 2 == 0 {
                64
            } else {
                50
            };
            let t = s.target;
            let _ = write!(
                svg,
                r#"<rect x="{}" y="{}" width="{}" height="{}" fill="hsl(205,70%,{light}%)" fill-opacity="{opacity:.2}"/>"#,
                t.x(),
                t.y(),
                t.width(),
                t.height(),
            );
        }
        let _ = write!(
            svg,
            r##"<rect x="{}" y="338" width="40" height="40" rx="9" fill="none" stroke="#ffffff" stroke-opacity="0.7"/>"##,
            x0 + 214.0
        );
    }
    svg.push_str("</svg>");
    raster(base, &svg);
}

fn write(base: &Path, scene: &lume_scene::Scene, wallpaper: Color) {
    let svg = lume_scene::svg::to_svg(scene, &lume_icons::inner, Some(wallpaper));
    raster(base, &svg);
}

fn raster(base: &Path, svg: &str) {
    std::fs::write(base.with_extension("svg"), svg).expect("write svg");
    let mut options = resvg::usvg::Options::default();
    options.fontdb_mut().load_system_fonts();
    // The clock's own faces, from the original's assets.
    let fonts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../native-rebuild/ui/assets/fonts");
    options.fontdb_mut().load_fonts_dir(fonts);
    let tree = resvg::usvg::Tree::from_str(svg, &options).expect("valid svg");
    let size = tree.size().to_int_size();
    let scale = 2.0;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(
        (size.width() as f32 * scale) as u32,
        (size.height() as f32 * scale) as u32,
    )
    .expect("pixmap");
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    pixmap
        .save_png(base.with_extension("png"))
        .expect("write png");
}

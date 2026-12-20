use std::path::PathBuf;

use lume_geometry::{Point, Rect};
use lume_platform::headless::HeadlessHost;
use lume_platform::{Button, Event, LocalTime, Modifiers, PointerEvent};
use lume_scene::Op;
use lume_widget::{Board, Request, Widget, WidgetMaterial};

use crate::{Clock, ClockPrefs, Style};

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lume-clock-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("ui-preferences.json")
}

fn host() -> HeadlessHost {
    let mut host = HeadlessHost::new();
    host.wall = LocalTime {
        year: 2026,
        month: 12,
        day: 20,
        hour: 21,
        minute: 7,
        second: 30,
        millis: 250,
    };
    host
}

fn pointer(
    clock: &mut Clock,
    host: &mut HeadlessHost,
    board: &mut Board,
    event: PointerEvent,
    at: Point,
) {
    let surface = clock.surface().unwrap();
    clock.event(
        host,
        board,
        &Event::Pointer {
            surface,
            position: at,
            event,
            modifiers: Modifiers::default(),
        },
    );
}

fn texts(host: &HeadlessHost, clock: &Clock) -> Vec<String> {
    let scene = host.surfaces[&clock.surface().unwrap()]
        .scene
        .as_ref()
        .unwrap();
    scene
        .ops()
        .iter()
        .filter_map(|op| match op {
            Op::Text { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn shows_the_welfare_face_where_the_original_put_it_and_ticks() {
    let path = temp("start");
    let mut host = host();
    let mut board = Board::default();
    let mut clock = Clock::new(1, &path);
    clock.start(&mut host, &mut board);
    assert!(clock.surface().is_none(), "off until switched on");
    clock.set_enabled(&mut host, &mut board, true);
    let s = clock.surface().unwrap();
    assert_eq!(
        host.surfaces[&s].spec.bounds,
        Rect::new(789.0, 348.0, 400.0, 190.0)
    );
    assert_eq!(texts(&host, &clock), ["21:07", "20 December", "Sunday"]);
    let scene = host.surfaces[&s].scene.clone().unwrap();
    assert!(
        matches!(scene.ops()[0], Op::Backdrop { .. }),
        "liquid glass by default"
    );
    // Welfare has no seconds: the next draw is at the next minute.
    let (&tick, &after) = host.timers.iter().next_back().unwrap();
    assert!((after - 29.75).abs() < 1e-6);
    host.wall.minute = 8;
    clock.event(&mut host, &mut board, &Event::Timer(tick));
    assert_eq!(texts(&host, &clock)[0], "21:08");
    // The file says it is on.
    assert!(lume_config::load::<ClockPrefs>(&path).value().enabled);
}

#[test]
fn dragging_saves_physical_pixels_and_the_menu_switches_faces() {
    let path = temp("drag");
    let mut host = host();
    let mut board = Board::default();
    let mut clock = Clock::new(1, &path);
    clock.start(&mut host, &mut board);
    clock.set_enabled(&mut host, &mut board, true);
    host.cursor = Some(Point::new(989.0, 443.0));
    pointer(
        &mut clock,
        &mut host,
        &mut board,
        PointerEvent::Down(Button::Primary),
        Point::new(200.0, 95.0),
    );
    host.cursor = Some(Point::new(589.0, 243.0));
    pointer(
        &mut clock,
        &mut host,
        &mut board,
        PointerEvent::Move,
        Point::ZERO,
    );
    pointer(
        &mut clock,
        &mut host,
        &mut board,
        PointerEvent::Up(Button::Primary),
        Point::ZERO,
    );
    let saved = lume_config::load::<ClockPrefs>(&path).value();
    assert_eq!((saved.active().x, saved.active().y), (389, 148));

    // 时钟·方形 has its own profile: a 190 card at its default place.
    pointer(
        &mut clock,
        &mut host,
        &mut board,
        PointerEvent::Up(Button::Secondary),
        Point::new(5.0, 5.0),
    );
    let token = host.menus.last().unwrap().token;
    clock.event(
        &mut host,
        &mut board,
        &Event::Menu {
            token,
            item: Some(25),
        },
    );
    assert_eq!(clock.prefs().style, Style::AnalogSquare);
    let s = clock.surface().unwrap();
    assert_eq!(
        host.surfaces[&s].spec.bounds,
        Rect::new(660.0, 348.0, 190.0, 190.0)
    );
    let hands = host.surfaces[&s]
        .scene
        .as_ref()
        .unwrap()
        .ops()
        .iter()
        .filter(|op| matches!(op, Op::Line { round: true, .. }))
        .count();
    // Three hands and two stems, each with its shadow.
    assert_eq!(hands, 10);
    assert_eq!(
        texts(&host, &clock).len(),
        12,
        "numerals on the square track"
    );

    // Material, lock, then 关闭组件.
    clock.event(
        &mut host,
        &mut board,
        &Event::Menu {
            token,
            item: Some(9),
        },
    );
    clock.event(
        &mut host,
        &mut board,
        &Event::Menu {
            token,
            item: Some(lume_widget::menu::LOCK),
        },
    );
    clock.event(
        &mut host,
        &mut board,
        &Event::Menu {
            token,
            item: Some(lume_widget::menu::CLOSE),
        },
    );
    assert_eq!(clock.take_requests(), [Request::Closed]);
    assert!(clock.surface().is_none());
    let saved = lume_config::load::<ClockPrefs>(&path).value();
    assert!(!saved.enabled);
    assert_eq!(saved.active().material, WidgetMaterial::Frosted);
    assert!(saved.active().locked);
    // The welfare profile kept the drag.
    assert_eq!(saved.profiles[0].x, 389);
}

#[test]
fn strips_resize_in_ten_percent_steps_and_cards_freely() {
    let path = temp("resize");
    let mut host = host();
    let mut board = Board::default();
    let mut clock = Clock::new(1, &path);
    clock.start(&mut host, &mut board);
    clock.set_enabled(&mut host, &mut board, true);
    let s = clock.surface().unwrap();
    // The right edge of the 400 × 190 strip at (789, 348).
    host.cursor = Some(Point::new(1187.0, 443.0));
    pointer(
        &mut clock,
        &mut host,
        &mut board,
        PointerEvent::Move,
        Point::new(398.0, 95.0),
    );
    assert_eq!(host.cursors[&s], lume_platform::Cursor::ResizeEw);
    pointer(
        &mut clock,
        &mut host,
        &mut board,
        PointerEvent::Down(Button::Primary),
        Point::new(398.0, 95.0),
    );
    host.cursor = Some(Point::new(1267.0, 443.0));
    pointer(
        &mut clock,
        &mut host,
        &mut board,
        PointerEvent::Move,
        Point::ZERO,
    );
    assert_eq!(
        host.surfaces[&s].spec.bounds,
        Rect::new(789.0, 348.0, 480.0, 228.0)
    );
    pointer(
        &mut clock,
        &mut host,
        &mut board,
        PointerEvent::Up(Button::Primary),
        Point::ZERO,
    );
    assert_eq!(
        lume_config::load::<ClockPrefs>(&path)
            .value()
            .active()
            .scale,
        120
    );

    // A card's bottom-left corner: width and height on their own.
    let token = 0x0C00_0001;
    clock.event(
        &mut host,
        &mut board,
        &Event::Menu {
            token,
            item: Some(23),
        },
    );
    let s = clock.surface().unwrap();
    assert_eq!(
        host.surfaces[&s].spec.bounds,
        Rect::new(660.0, 348.0, 190.0, 190.0)
    );
    host.cursor = Some(Point::new(662.0, 536.0));
    pointer(
        &mut clock,
        &mut host,
        &mut board,
        PointerEvent::Down(Button::Primary),
        Point::new(2.0, 188.0),
    );
    host.cursor = Some(Point::new(612.0, 556.0));
    pointer(
        &mut clock,
        &mut host,
        &mut board,
        PointerEvent::Move,
        Point::ZERO,
    );
    pointer(
        &mut clock,
        &mut host,
        &mut board,
        PointerEvent::Up(Button::Primary),
        Point::ZERO,
    );
    assert_eq!(
        host.surfaces[&s].spec.bounds,
        Rect::new(610.0, 348.0, 240.0, 210.0)
    );
    let saved = lume_config::load::<ClockPrefs>(&path).value();
    assert_eq!(
        (
            saved.active().width,
            saved.active().height,
            saved.active().x
        ),
        (240, 210, 610)
    );
    assert_eq!(texts(&host, &clock), ["12月20日 周日", "21:07"]);
}

#[test]
fn city_card_and_seconds_faces() {
    let path = temp("faces");
    let mut host = host();
    let mut board = Board::default();
    let prefs = ClockPrefs {
        enabled: true,
        style: Style::CityCard,
        ..ClockPrefs::default()
    };
    let mut clock = Clock::with(1, &path, prefs);
    clock.start(&mut host, &mut board);
    assert_eq!(texts(&host, &clock), ["21:07", "北京", "12月20日 周日"]);
    let token = 0x0C00_0001;
    // 样式五: seconds, so a tick every second.
    clock.event(
        &mut host,
        &mut board,
        &Event::Menu {
            token,
            item: Some(21),
        },
    );
    assert_eq!(texts(&host, &clock), ["21:07:30", "2026.12.20"]);
    let (_, &after) = host.timers.iter().next_back().unwrap();
    assert!((after - 0.75).abs() < 1e-6);
    // A retired face shows 样式四's layout.
    clock.event(
        &mut host,
        &mut board,
        &Event::Menu {
            token,
            item: Some(18),
        },
    );
    assert_eq!(texts(&host, &clock), ["12月20日 周日", "21:07:30"]);
}

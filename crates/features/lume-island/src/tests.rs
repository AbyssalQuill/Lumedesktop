use lume_geometry::Point;
use lume_platform::headless::HeadlessHost;
use lume_platform::{
    Button, Event, Layer, MediaCommand, Modifiers, MonitorId, Notice, NowPlaying, PointerEvent,
};
use lume_scene::{Color, Op};

use crate::{
    COMPACT, Display, EXPANDED, IDLE, Island, IslandMaterial, IslandRequest, NOTICE,
    NOTICE_SECONDS, SLIVER, Shape, TOP_MARGIN,
};

/// Standard size; the stage starts at x = 960 − 420 × 1.2 / 2.
const K: f32 = 1.2;
const STAGE_X: f32 = 708.0;

fn island(host: &mut HeadlessHost, display: Display) -> Island {
    let monitor = host.monitors[0].clone();
    let mut island = Island::new(display, monitor);
    island.start(host);
    settle(host, &mut island);
    island
}

fn steady() -> Display {
    Display {
        auto_hide: false,
        ..Display::default()
    }
}

/// Plays frames until nothing moves.
fn settle(host: &mut HeadlessHost, island: &mut Island) {
    for _ in 0..600 {
        if !host.take_frame_request() {
            return;
        }
        host.clock += 1.0 / 60.0;
        let time = host.clock;
        island.event(host, &Event::Frame { time });
    }
    panic!("the island never settled");
}

/// Fires the pending timer set for about `seconds`, moving the clock past it.
fn fire(host: &mut HeadlessHost, island: &mut Island, seconds: f64) -> Option<IslandRequest> {
    let (&id, &secs) = host
        .timers
        .iter()
        .find(|(_, s)| (**s - seconds).abs() < 0.015)
        .unwrap_or_else(|| panic!("no {seconds} s timer in {:?}", host.timers));
    host.timers.remove(&id);
    host.clock += secs;
    let out = island.event(host, &Event::Timer(id));
    settle(host, island);
    out
}

/// A screen point in the island's scene units.
fn local(p: Point) -> Point {
    Point::new((p.x - STAGE_X) / K, p.y / K)
}

fn middle(island: &Island) -> Point {
    local(island.screen_rect().center())
}

fn pointer(host: &mut HeadlessHost, island: &mut Island, at: Point, event: PointerEvent) {
    let surface = island.surface().unwrap();
    island.event(
        host,
        &Event::Pointer {
            surface,
            position: at,
            event,
            modifiers: Modifiers::default(),
        },
    );
    settle(host, island);
}

fn click(host: &mut HeadlessHost, island: &mut Island, at: Point) {
    pointer(host, island, at, PointerEvent::Move);
    pointer(host, island, at, PointerEvent::Down(Button::Primary));
    pointer(host, island, at, PointerEvent::Up(Button::Primary));
}

fn song(playing: bool) -> NowPlaying {
    NowPlaying {
        app: "Spotify.exe".into(),
        title: "晴天".into(),
        artist: "周杰伦".into(),
        playing,
        position: Some(30.0),
        duration: 269.0,
        read_at: 0.0,
        artwork: None,
        accent: None,
        can_previous: true,
        can_next: true,
    }
}

fn notice(source: &str, title: &str, token: u64) -> Notice {
    Notice {
        source: source.into(),
        app: source.to_uppercase(),
        title: title.into(),
        body: String::new(),
        icon: None,
        token,
    }
}

fn texts(island: &Island) -> Vec<String> {
    island
        .scene()
        .ops()
        .iter()
        .filter_map(|op| match op {
            Op::Text { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn layer(host: &HeadlessHost) -> Layer {
    host.surface("island").unwrap().1.spec.layer
}

#[test]
fn the_idle_pill_floats_under_the_top_and_tucks_away_when_idle() {
    let mut host = HeadlessHost::new();
    let mut island = island(&mut host, Display::default());
    assert_eq!(layer(&host), Layer::Desktop);
    let r = island.screen_rect();
    assert_eq!((r.width(), r.height()), (IDLE.width * K, IDLE.height * K));
    assert!((r.center().x - 960.0).abs() < 1.0, "centred on the screen");
    assert!((r.y() - TOP_MARGIN * K).abs() < 0.5, "8 DIPs below the top");
    // After three idle seconds only a sliver stays on screen.
    fire(&mut host, &mut island, 3.02);
    let r = island.screen_rect();
    assert!((r.bottom() - SLIVER * K).abs() < 0.5, "{r:?}");
    // Pointing at the sliver brings it back.
    pointer(
        &mut host,
        &mut island,
        Point::new(210.0, 2.0),
        PointerEvent::Move,
    );
    assert!(island.screen_rect().y() > 0.0);
}

#[test]
fn the_standard_shape_hangs_from_the_top_edge() {
    let mut host = HeadlessHost::new();
    let display = Display {
        shape: Shape::Standard,
        ..steady()
    };
    let island = island(&mut host, display);
    assert_eq!(island.screen_rect().y(), 0.0);
    let filled = island
        .scene()
        .ops()
        .iter()
        .any(|op| matches!(op, Op::Path { fill, .. } if *fill == Color::BLACK));
    assert!(filled, "the classic black island");
}

#[test]
fn glass_islands_float_as_capsules() {
    let mut host = HeadlessHost::new();
    let display = Display {
        shape: Shape::Standard,
        material: IslandMaterial::LiquidGlass,
        ..steady()
    };
    let island = island(&mut host, display);
    assert!(island.screen_rect().y() > 0.0);
    let glass = island
        .scene()
        .ops()
        .iter()
        .any(|op| matches!(op, Op::Backdrop { .. }));
    assert!(glass);
}

#[test]
fn playback_grows_the_pill_and_a_click_opens_the_controls() {
    let mut host = HeadlessHost::new();
    let mut island = island(&mut host, steady());
    host.media.playing = Some(song(true));
    island.event(&mut host, &Event::MediaChanged);
    settle(&mut host, &mut island);
    assert_eq!(island.screen_rect().width(), COMPACT.width * K);
    assert!(texts(&island).contains(&"晴天".to_owned()));
    let at = middle(&island);
    click(&mut host, &mut island, at);
    assert!(island.is_expanded());
    let r = island.screen_rect();
    assert_eq!(
        (r.width().round(), r.height().round()),
        ((EXPANDED.width * K).round(), (EXPANDED.height * K).round())
    );
    let all = texts(&island);
    assert!(all.contains(&"周杰伦".to_owned()), "{all:?}");
    assert!(all.iter().any(|t| t.starts_with("0:3")), "{all:?}");
    // Play/pause, next and the cover.
    let o = local(r.origin);
    let toggle = Point::new(o.x + EXPANDED.width / 2.0, o.y + 128.0);
    click(&mut host, &mut island, toggle);
    click(
        &mut host,
        &mut island,
        Point::new(toggle.x + 72.0, toggle.y),
    );
    click(&mut host, &mut island, Point::new(o.x + 40.0, o.y + 40.0));
    assert_eq!(
        host.media.commands,
        [MediaCommand::Toggle, MediaCommand::Next, MediaCommand::Open]
    );
    // Clicking the card elsewhere folds it back.
    click(&mut host, &mut island, Point::new(o.x + 300.0, o.y + 30.0));
    assert!(!island.is_expanded());
}

#[test]
fn without_playback_a_click_never_opens_an_empty_page() {
    let mut host = HeadlessHost::new();
    let mut island = island(&mut host, steady());
    let at = middle(&island);
    click(&mut host, &mut island, at);
    assert!(!island.is_expanded());
}

#[test]
fn notices_come_one_at_a_time_above_windows_and_open_their_app() {
    let mut host = HeadlessHost::new();
    let mut island = island(&mut host, Display::default());
    island.show_notice(&mut host, notice("qq", "", 1));
    island.show_notice(&mut host, notice("wechat", "", 2));
    island.show_notice(&mut host, notice("qq", "在吗", 3));
    settle(&mut host, &mut island);
    assert_eq!(layer(&host), Layer::Overlay, "notices show above windows");
    assert_eq!(island.screen_rect().width(), NOTICE.width * K);
    assert!(
        texts(&island).contains(&"在吗".to_owned()),
        "QQ's newer notice replaced its first"
    );
    fire(&mut host, &mut island, NOTICE_SECONDS);
    let all = texts(&island);
    assert!(all.contains(&"WECHAT".to_owned()) && all.contains(&"新消息".to_owned()));
    // A click opens the sender and puts the island back under windows.
    let at = middle(&island);
    click(&mut host, &mut island, at);
    assert_eq!(host.notices.opened, [2]);
    assert_eq!(layer(&host), Layer::Desktop);
}

#[test]
fn fullscreen_apps_hide_the_island_and_its_notices() {
    let mut host = HeadlessHost::new();
    let mut island = island(&mut host, Display::default());
    let covered = |active| Event::Fullscreen {
        monitor: MonitorId(1),
        active,
    };
    island.event(&mut host, &covered(true));
    settle(&mut host, &mut island);
    assert!(!island.is_visible());
    island.show_notice(&mut host, notice("qq", "hi", 9));
    assert!(texts(&island).is_empty());
    island.event(&mut host, &covered(false));
    settle(&mut host, &mut island);
    assert!(island.is_visible());
}

#[test]
fn hover_expands_after_the_delay_and_leaving_folds_it() {
    let mut host = HeadlessHost::new();
    host.media.playing = Some(song(false));
    let display = Display {
        hover_expand: true,
        hover_delay_ms: 420,
        ..steady()
    };
    let mut island = island(&mut host, display);
    let at = middle(&island);
    pointer(&mut host, &mut island, at, PointerEvent::Move);
    fire(&mut host, &mut island, 0.4);
    assert!(island.is_expanded());
    pointer(&mut host, &mut island, at, PointerEvent::Leave);
    fire(&mut host, &mut island, 0.45);
    assert!(!island.is_expanded());
}

#[test]
fn the_menu_changes_material_or_turns_the_island_off() {
    let mut host = HeadlessHost::new();
    let mut island = island(&mut host, steady());
    let at = middle(&island);
    pointer(
        &mut host,
        &mut island,
        at,
        PointerEvent::Up(Button::Secondary),
    );
    assert_eq!(host.menus.len(), 1);
    let pick = |item| Event::Menu {
        token: 0x15,
        item: Some(item),
    };
    assert_eq!(
        island.event(&mut host, &pick(1)),
        Some(IslandRequest::SetMaterial(IslandMaterial::LiquidGlass))
    );
    assert_eq!(
        island.event(&mut host, &pick(11)),
        Some(IslandRequest::Disable)
    );
}

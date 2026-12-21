use std::path::PathBuf;

use lume_calendar::Date;
use lume_geometry::{Point, Rect};
use lume_platform::headless::HeadlessHost;
use lume_platform::{Button, Event, Key, LocalTime, Modifiers, PointerEvent, SurfaceId};
use lume_scene::Op;
use lume_widget::{Board, Instance, Widget, WidgetMaterial};
use serde_json::json;

use crate::draw::{days_to_spring_festival, describe};
use crate::layout::{Hit, Layout};
use crate::model::Model;
use crate::prefs::{Prefs, Rgba};
use crate::{Calendar, Theme};

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lume-calendar-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("calendar-preferences.json")
}

fn host() -> HeadlessHost {
    let mut host = HeadlessHost::new();
    host.wall = LocalTime {
        year: 2026,
        month: 12,
        day: 20,
        hour: 21,
        minute: 0,
        second: 0,
        millis: 0,
    };
    host
}

fn press(
    c: &mut Calendar,
    host: &mut HeadlessHost,
    board: &mut Board,
    surface: SurfaceId,
    at: Point,
) {
    for event in [
        PointerEvent::Down(Button::Primary),
        PointerEvent::Up(Button::Primary),
    ] {
        c.event(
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
}

fn texts(host: &HeadlessHost, surface: SurfaceId) -> Vec<String> {
    host.surfaces[&surface]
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

#[test]
fn colours_read_and_write_as_the_original() {
    assert_eq!(Rgba::parse("#0a84ff"), Some(Rgba::opaque(0x000a_84ff)));
    let half = Rgba::parse("#FF453A80").unwrap();
    assert_eq!((half.rgb, half.alpha), (0x00ff_453a, 0x80));
    assert_eq!(half.format(), "#ff453a80");
    assert_eq!(Rgba::opaque(0x00ff_ffff).format(), "#ffffff");
    for bad in ["0a84ff", "#0a84f", "#0a84fg", "#+a84ff"] {
        assert_eq!(Rgba::parse(bad), None, "{bad}");
    }
}

#[test]
fn files_round_trip_and_old_versions_read_as_before() {
    let mut p = Prefs {
        enabled: true,
        theme: Theme::Island,
        ..Prefs::default()
    };
    p.look_mut().material = WidgetMaterial::Solid;
    p.profile_mut().x = -1200;
    assert_eq!(Prefs::read(&p.write()), Some(p.clone()));
    assert_eq!(p.write()["profiles"]["island"]["highlightColor"], "#ff453a");

    // Version 2: one look for all, the island's colours apart, the split's
    // place shared with the board, no island profile (1.1.5's strip).
    let old = json!({
        "version": 2, "enabled": true, "theme": "split", "locked": true,
        "material": "frosted-glass", "textColor": "#eeeeee", "highlightColor": "#30d158",
        "islandHighlightColor": "#ffd60a",
        "profiles": {
            "spacious": {"x": 10, "y": 20, "width": 820, "height": 500, "hasPosition": true},
            "split": {"x": 30, "y": 40, "width": 480, "height": 260, "hasPosition": true},
        },
    });
    let p = Prefs::read(&old).unwrap();
    let todo = p.profiles[Theme::Todo.slot()];
    assert_eq!((todo.x, todo.y), (30, 40));
    // 820 × 500 and 480 × 260 were the old starts, shown as the strip.
    assert_eq!(p.profiles[Theme::Spacious.slot()].width, 320);
    assert_eq!(p.profiles[Theme::Split.slot()].height, 152);
    assert_eq!(p.profiles[Theme::Island.slot()].width, 320);
    assert_eq!(p.profiles[Theme::Tile.slot()].width, 152);
    assert_eq!(
        p.looks[Theme::Split.slot()].material,
        WidgetMaterial::Frosted
    );
    assert_eq!(p.looks[Theme::Split.slot()].highlight.rgb, 0x0030_d158);
    assert_eq!(p.looks[Theme::Island.slot()].highlight.rgb, 0x00ff_d60a);
    assert_eq!(
        p.looks[Theme::Island.slot()].material,
        WidgetMaterial::Frosted
    );
    assert!(p.locked);

    // Broken files are ignored, as the original ignored them.
    let mut bad = Prefs::default().write();
    bad["profiles"]["grid"]["width"] = json!(100);
    assert_eq!(Prefs::read(&bad), None);
    bad = Prefs::default().write();
    bad["profiles"].as_object_mut().unwrap().remove("tile");
    assert_eq!(Prefs::read(&bad), None, "version 6 lists every theme");
    bad["version"] = json!(5);
    assert_eq!(
        Prefs::read(&bad).unwrap().profiles[Theme::Tile.slot()].width,
        152
    );
}

#[test]
fn the_model_browses_and_chooses_as_the_original() {
    let today = Date::new(2026, 12, 20);
    let mut m = Model::new(today, Theme::Split);
    // December 2026 from Sunday: the 1st is a Tuesday, five weeks.
    assert_eq!(m.rows(), 5);
    assert!(m.step_month(1));
    assert_eq!(m.anchor(), Date::new(2027, 1, 1));
    assert_eq!(m.selected(), Date::new(2027, 1, 1), "the month's first day");
    assert_eq!(m.summary_date(), Date::new(2027, 1, 1));
    m.return_to_today();
    assert_eq!(m.selected(), today);
    assert!(m.set_month(9999, 12) && !m.step_month(1));

    // The island keeps its chosen day while browsing, and follows today.
    let mut island = Model::new(today, Theme::Island);
    island.step_month(-3);
    assert_eq!(island.selected(), today);
    assert!(island.set_today(Date::new(2026, 12, 21)));
    assert_eq!(island.selected(), Date::new(2026, 12, 21));
}

#[test]
fn layouts_follow_the_size_continuously() {
    let strip = Layout::new(Theme::Split, 320.0, 152.0, 0.0, 5);
    assert!(strip.strip && strip.lunar_height == 0.0, "numbers alone");
    assert!(
        strip.picker.bottom() > 152.0,
        "the picker reaches below a strip"
    );
    let large = Layout::new(Theme::Split, 820.0, 500.0, 0.0, 5);
    assert!(!large.strip && large.lunar_height > 6.0);
    assert!(large.day_font > strip.day_font);
    assert!(large.picker.bottom() <= 500.0);
    // Continuous: a pixel more never jumps.
    let a = Layout::new(Theme::Spacious, 600.0, 300.0, 0.0, 6);
    let b = Layout::new(Theme::Spacious, 601.0, 301.0, 0.0, 6);
    assert!((a.day_font - b.day_font).abs() < 0.2);
    // The island switches to its strip below 200 DIP.
    assert!(Layout::new(Theme::Island, 400.0, 190.0, 0.0, 5).strip);
    assert!(!Layout::new(Theme::Island, 480.0, 260.0, 0.0, 5).strip);
    let l = Layout::new(Theme::Island, 480.0, 260.0, 0.0, 5);
    assert_eq!(l.hit(l.previous.center()), Some(Hit::Previous));
    assert_eq!(l.hit(l.cells[8].center()), Some(Hit::Day(8)));
    assert_eq!(l.hit(Point::new(1.0, 1.0)), None);
}

#[test]
fn lunar_details_for_the_tooltip_and_the_squares() {
    assert_eq!(days_to_spring_festival(Date::new(2026, 12, 20)), Some(48));
    assert_eq!(days_to_spring_festival(Date::new(2027, 2, 6)), Some(0));
    let text = describe(Date::new(2026, 12, 22));
    assert!(text.starts_with("2026年12月22日，"), "{text}");
    assert!(text.contains("冬至"), "{text}");
}

#[test]
fn a_new_calendar_browses_picks_months_and_changes_theme_in_place() {
    let path = temp("browse");
    let mut host = host();
    let mut board = Board::default();
    let mut c = Calendar::fresh(1, &path);
    c.start(&mut host, &mut board);
    let s = c.surface().unwrap();
    // Top right of the work area, at the 400 × 190 start.
    assert_eq!(
        host.surfaces[&s].spec.bounds,
        Rect::new(1488.0, 32.0, 400.0, 190.0)
    );
    let saved = Prefs::load(&path);
    assert!(saved.enabled && saved.profile().placed);
    assert!(texts(&host, s).iter().any(|t| t == "12月"));

    let next = c.layout().next.center();
    press(&mut c, &mut host, &mut board, s, next);
    assert_eq!(c.model().anchor(), Date::new(2027, 1, 1));

    // The title opens the picker in its own popup, focused for typing.
    let title = c.layout().title.center();
    press(&mut c, &mut host, &mut board, s, title);
    let picker = c.picker_surface().expect("picker");
    assert_eq!(host.focused, Some(picker));
    assert!(host.watching_outside_clicks);
    for key in [Key::Tab, Key::Enter] {
        c.event(
            &mut host,
            &mut board,
            &Event::Key {
                surface: picker,
                key,
                modifiers: Modifiers::default(),
            },
        );
    }
    // Tab from January's cell goes to 回到本月; Enter goes back to today.
    assert!(c.picker_surface().is_none());
    assert_eq!(c.model().anchor().month, 12);
    assert!(!host.watching_outside_clicks);

    // A typed year, then a month.
    press(&mut c, &mut host, &mut board, s, title);
    let picker = c.picker_surface().unwrap();
    let year = Point::new(150.0, 26.0);
    c.event(
        &mut host,
        &mut board,
        &Event::Pointer {
            surface: picker,
            position: year,
            event: PointerEvent::Down(Button::Primary),
            modifiers: Modifiers::default(),
        },
    );
    c.event(
        &mut host,
        &mut board,
        &Event::Text {
            surface: picker,
            text: "2030".into(),
        },
    );
    let february = Point::new(120.0, 70.0);
    c.event(
        &mut host,
        &mut board,
        &Event::Pointer {
            surface: picker,
            position: february,
            event: PointerEvent::Down(Button::Primary),
            modifiers: Modifiers::default(),
        },
    );
    assert_eq!(c.model().anchor(), Date::new(2030, 2, 1));
    assert!(c.picker_surface().is_none());

    // 样式五 (Tile): the square takes the place the calendar is at.
    c.event(
        &mut host,
        &mut board,
        &Event::Menu {
            token: 0x0E00_0001,
            item: Some(1470),
        },
    );
    let s = c.surface().unwrap();
    assert_eq!(
        host.surfaces[&s].spec.bounds,
        Rect::new(1488.0, 32.0, 190.0, 190.0)
    );
    assert!(texts(&host, s).iter().any(|t| t == "20"));
    assert_eq!(Prefs::load(&path).theme, Theme::Tile);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn the_island_browses_by_wheel_and_days_show_their_tooltip() {
    let path = temp("island");
    let mut host = host();
    let mut board = Board::default();
    let mut c = Calendar::fresh(1, &path);
    c.start(&mut host, &mut board);
    let mut board2 = Board::default();
    c.set_theme(&mut host, &mut board2, Theme::Island);
    let s = c.surface().unwrap();
    let scroll = |c: &mut Calendar, host: &mut HeadlessHost, board: &mut Board, dy: f32| {
        c.event(
            host,
            board,
            &Event::Pointer {
                surface: s,
                position: Point::new(200.0, 100.0),
                event: PointerEvent::Scroll { dx: 0.0, dy },
                modifiers: Modifiers::default(),
            },
        );
    };
    // Today's line shows the weather widget's reading from the board.
    assert!(texts(&host, s).iter().any(|t| t == "天气暂不可用"));
    board2.offer_weather(
        0x800,
        Some(lume_widget::Weather {
            city: "广州市".into(),
            condition: "多云".into(),
            temperature: 10,
            range: Some((6, 12)),
            code: 2,
            day: true,
            failed: false,
        }),
    );
    c.redraw(&mut host, &board2);
    let t = texts(&host, s);
    assert!(
        t.contains(&"10°".to_owned()) && t.contains(&"6° / 12°".to_owned()),
        "{t:?}"
    );
    scroll(&mut c, &mut host, &mut board2, -0.5);
    assert_eq!(c.model().anchor().month, 12, "half a notch waits");
    scroll(&mut c, &mut host, &mut board2, -0.5);
    assert_eq!(c.model().anchor(), Date::new(2027, 1, 1));
    assert!(texts(&host, s).iter().any(|t| t == "一月"));
    assert_eq!(c.model().selected(), Date::new(2026, 12, 20), "still today");

    // Rest on a day: its tooltip comes after a moment.
    let cell = c.layout().cells[10].center();
    c.event(
        &mut host,
        &mut board2,
        &Event::Pointer {
            surface: s,
            position: cell,
            event: PointerEvent::Move,
            modifiers: Modifiers::default(),
        },
    );
    assert!(c.tooltip_surface().is_none());
    for timer in host.take_timers() {
        c.event(&mut host, &mut board2, &Event::Timer(timer));
    }
    let tip = c.tooltip_surface().expect("tooltip");
    assert!(texts(&host, tip)[0].starts_with("2027年1月"));
    c.event(
        &mut host,
        &mut board2,
        &Event::Pointer {
            surface: s,
            position: cell,
            event: PointerEvent::Leave,
            modifiers: Modifiers::default(),
        },
    );
    assert!(c.tooltip_surface().is_none());
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn the_split_summary_counts_the_year() {
    let path = temp("split");
    let mut host = host();
    let mut board = Board::default();
    let mut c = Calendar::fresh(1, &path);
    c.start(&mut host, &mut board);
    c.set_theme(&mut host, &mut board, Theme::Split);
    let t = texts(&host, c.surface().unwrap());
    assert!(t.iter().any(|t| t == "354/365 今年剩余11天"), "{t:?}");
    assert!(t.iter().any(|t| t == "2026年12月"), "{t:?}");
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn the_board_ticks_items_off_switches_views_and_asks_for_the_editor() {
    use lume_calendar::zone::{LocalDateTime, ZoneClock};
    use lume_todo::{Clock, Command, Patch, Schedule, Store};
    use lume_widget::Request;

    use crate::theme::BoardView;

    let path = temp("board");
    let dir = path.parent().unwrap().join("todo-data").join("local");
    let mut host = host();
    let zone = host.zone;
    let clock = ZoneClock::new(move |_| Some(zone));
    host.epoch = clock
        .instant(&LocalDateTime::at(Date::new(2026, 12, 20), 21, 0))
        .unwrap();
    let start = clock
        .instant(&LocalDateTime::at(Date::new(2026, 12, 20), 22, 0))
        .unwrap();
    let mut store = Store::open(&dir, &clock);
    store
        .dispatch(
            &Command::Add(Patch {
                title: Some("背单词".into()),
                schedule: Some(Schedule {
                    start,
                    end: start + 1_800_000,
                }),
                ..Patch::default()
            }),
            host.epoch,
            &clock,
            &mut || "a".into(),
        )
        .unwrap();
    let mut prefs = Prefs {
        enabled: true,
        theme: Theme::Todo,
        ..Prefs::default()
    };
    prefs.profile_mut().placed = true;
    let mut c = Calendar::with(1, &path, prefs);
    let mut board = Board::default();
    c.start(&mut host, &mut board);
    let s = c.surface().unwrap();
    let t = texts(&host, s);
    assert!(
        t.contains(&"背单词".to_owned()) && t.contains(&"下一项".to_owned()),
        "{t:?}"
    );
    // The ring in the day's list ticks it off and tells the others.
    let ring = c.layout().agenda.rows.iter().find_map(|r| r.check).unwrap();
    press(&mut c, &mut host, &mut board, s, ring.center());
    assert!(board.take_data_changed());
    assert!(Store::open(&dir, &clock).tasks()[0].completed);
    // The row itself opens the editor on it; + on a new one.
    let row = c
        .layout()
        .agenda
        .rows
        .iter()
        .find(|r| r.check.is_some())
        .unwrap()
        .rect;
    press(
        &mut c,
        &mut host,
        &mut board,
        s,
        Point::new(row.right() - 40.0, row.center().y),
    );
    let plus = c.layout().create.center();
    press(&mut c, &mut host, &mut board, s, plus);
    let asks = c.take_requests();
    assert!(
        matches!(&asks[..], [Request::EditTodo { task: Some(a), .. }, Request::EditTodo { task: None, .. }] if a == "a"),
        "{asks:?}"
    );
    // 周 is kept in the file and steps a week at a time.
    let week = c.layout().board_views[2].center();
    press(&mut c, &mut host, &mut board, s, week);
    assert_eq!(Prefs::load(&path).board_view, BoardView::Week);
    let next = c.layout().next.center();
    press(&mut c, &mut host, &mut board, s, next);
    assert_eq!(c.model().selected(), Date::new(2026, 12, 27));
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

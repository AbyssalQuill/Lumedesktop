use lume_geometry::{Point, Size};
use lume_platform::headless::HeadlessHost;
use lume_platform::{Button, Event, LocalTime, Modifiers, PointerEvent};
use lume_scene::Op;
use lume_widget::panel::Content;
use lume_widget::{Board, Instance, Widget};

use crate::{AlmanacWidget, Page, rows};

fn host() -> HeadlessHost {
    let mut host = HeadlessHost::new();
    host.wall = LocalTime {
        year: 2026,
        month: 12,
        day: 20,
        hour: 23,
        minute: 59,
        second: 0,
        millis: 0,
    };
    host
}

#[test]
fn pages_read_the_original_tables() {
    let page = Page::for_date(lume_calendar::Date::new(2026, 12, 20));
    assert_eq!(page.lunar, "冬月十二");
    assert!(page.cycle.ends_with("周日"), "{}", page.cycle);
    assert!(!page.rows[0].is_empty() && page.rows[0] != "--");
    let out = Page::for_date(lume_calendar::Date::new(2101, 1, 1));
    assert_eq!(
        (out.lunar.as_str(), out.rows[1].as_str()),
        ("日期超出范围", "--")
    );
}

#[test]
fn shows_today_scrolls_long_rows_and_turns_the_page_at_midnight() {
    let dir = std::env::temp_dir().join(format!("lume-almanac-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("almanac-preferences.json");
    let mut host = host();
    let mut board = Board::default();
    let mut w = AlmanacWidget::fresh(1, &path);
    w.start(&mut host, &mut board);
    let s = w.surface().unwrap();
    assert_eq!(w.bounds().size, Size::new(400.0, 190.0));
    let texts = |host: &HeadlessHost| -> Vec<String> {
        host.surfaces[&s]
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
    };
    assert!(texts(&host).contains(&"冬月十二".to_owned()));
    // The midnight tick is a minute away.
    assert!(host.timers.values().any(|t| (*t - 60.0).abs() < 0.01));

    // Rows take presses and the wheel, not drags.
    let row = rows(w.bounds().size)[0].center();
    assert!(w.content.interactive_at(row, w.bounds().size));
    let before = host.surfaces[&s].presents;
    w.event(
        &mut host,
        &mut board,
        &Event::Pointer {
            surface: s,
            position: row,
            event: PointerEvent::Scroll { dx: 0.0, dy: -1.0 },
            modifiers: Modifiers::default(),
        },
    );
    // The headless host measures 0.5 em a character: long rows overflow.
    assert!(host.surfaces[&s].presents > before, "scrolled");
    let at = w.bounds();
    for (event, p) in [
        (PointerEvent::Down(Button::Primary), row),
        (PointerEvent::Move, Point::new(row.x + 80.0, row.y)),
        (PointerEvent::Up(Button::Primary), row),
    ] {
        w.event(
            &mut host,
            &mut board,
            &Event::Pointer {
                surface: s,
                position: p,
                event,
                modifiers: Modifiers::default(),
            },
        );
    }
    assert_eq!(w.bounds(), at, "no drag from a row");

    host.wall.day = 21;
    host.wall.hour = 0;
    for t in host.take_timers() {
        w.event(&mut host, &mut board, &Event::Timer(t));
    }
    assert!(texts(&host).contains(&"冬月十三".to_owned()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stacked_style_places_lunar_on_top_and_full_width_rows_below() {
    let [r0, r1] = crate::rows_for(Size::new(340.0, 248.0), true);
    assert!(r0.y() > 100.0 && r1.y() > r0.bottom());
    assert!(r0.width() > 280.0, "宜/忌 rows span full width in stacked style");
}

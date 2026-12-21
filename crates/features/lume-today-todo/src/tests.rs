use lume_calendar::Date;
use lume_calendar::zone::LocalDateTime;
use lume_platform::headless::HeadlessHost;
use lume_platform::{Button, Event, LocalTime, Modifiers, PointerEvent};
use lume_scene::Op;
use lume_todo::{Clock, Patch, Schedule, Store, ZoneClock};
use lume_widget::{Board, Instance, Request, Widget};

use crate::TodayTodoWidget;

#[test]
fn lists_today_ticks_items_off_and_tells_the_others() {
    let root = std::env::temp_dir().join(format!("lume-today-todo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dir = root.join("todo-data").join("local");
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
    let zone = host.zone;
    let clock = ZoneClock::new(move |_| Some(zone));
    let now = clock
        .instant(&LocalDateTime::at(Date::new(2026, 12, 20), 21, 0))
        .unwrap();
    host.epoch = now;
    let mut store = Store::open(&dir, &clock);
    for (h, title) in [(22, "交实验报告"), (23, "背单词")] {
        let start = clock
            .instant(&LocalDateTime::at(Date::new(2026, 12, 20), h, 0))
            .unwrap();
        let patch = Patch {
            title: Some(title.into()),
            schedule: Some(Schedule {
                start,
                end: start + 1_800_000,
            }),
            ..Patch::default()
        };
        store
            .dispatch(&lume_todo::Command::Add(patch), now, &clock, &mut || {
                format!("id{h}")
            })
            .unwrap();
    }
    let mut board = Board::default();
    let mut w = TodayTodoWidget::fresh(1, &root.join("today-todo-preferences.json"));
    w.start(&mut host, &mut board);
    let s = w.surface().unwrap();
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
    let t = texts(&host);
    assert!(
        t.contains(&"交实验报告".to_owned()) && t.contains(&"0/2".to_owned()),
        "{t:?}"
    );
    // The first row's ring.
    let ring = lume_geometry::Point::new(31.0, 44.0 + 12.0);
    for event in [
        PointerEvent::Down(Button::Primary),
        PointerEvent::Up(Button::Primary),
    ] {
        w.event(
            &mut host,
            &mut board,
            &Event::Pointer {
                surface: s,
                position: ring,
                event,
                modifiers: Modifiers::default(),
            },
        );
    }
    assert!(texts(&host).contains(&"1/2".to_owned()));
    assert!(board.take_data_changed(), "the other widgets redraw");
    assert!(Store::open(&dir, &clock).tasks()[0].completed);
    // 新建待办 asks the shell for the editor on today.
    w.event(
        &mut host,
        &mut board,
        &Event::Menu {
            token: 0x0D00_0001,
            item: Some(52),
        },
    );
    assert_eq!(
        w.take_requests(),
        [Request::EditTodo {
            task: None,
            day: Date::new(2026, 12, 20),
            near: w.bounds(),
        }]
    );
    let _ = std::fs::remove_dir_all(&root);
}

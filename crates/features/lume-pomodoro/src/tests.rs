use lume_geometry::{Point, Rect, Size};
use lume_platform::headless::HeadlessHost;
use lume_platform::{Button, Event, Modifiers, PointerEvent};
use lume_scene::Op;
use lume_widget::{Board, Instance, Widget};

use crate::PomodoroWidget;
use crate::pomodoro::buttons;

fn pointer(
    w: &mut PomodoroWidget,
    host: &mut HeadlessHost,
    board: &mut Board,
    event: PointerEvent,
    at: Point,
) {
    let surface = w.surface().unwrap();
    w.event(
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

fn texts(host: &HeadlessHost, w: &PomodoroWidget) -> Vec<String> {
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

#[test]
fn first_shown_top_right_then_started_and_finished_with_a_chime() {
    let dir = std::env::temp_dir().join(format!("lume-pomodoro-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("pomodoro-preferences.json");
    let mut host = HeadlessHost::new();
    let mut board = Board::default();
    let mut w = PomodoroWidget::fresh(0x300, &path);
    w.start(&mut host, &mut board);
    // 400 × 190, 32 in from the top-right corner of the work area.
    assert_eq!(w.bounds(), Rect::new(1488.0, 32.0, 400.0, 190.0));
    assert!(w.prefs().placed);
    assert_eq!(
        texts(&host, &w),
        ["专注 · 第 1 / 4 轮", "40:00", "开始", "重置"]
    );
    // The start button takes the click instead of a drag.
    let (_, toggle) = buttons(Size::new(400.0, 190.0), 1)[0];
    pointer(
        &mut w,
        &mut host,
        &mut board,
        PointerEvent::Down(Button::Primary),
        toggle.center(),
    );
    pointer(
        &mut w,
        &mut host,
        &mut board,
        PointerEvent::Up(Button::Primary),
        toggle.center(),
    );
    assert_eq!(w.bounds(), Rect::new(1488.0, 32.0, 400.0, 190.0));
    assert!(w.content.timer.state().running);
    assert_eq!(texts(&host, &w)[2], "暂停");
    // A minute later.
    host.clock = 60.0;
    let (&tick, &after) = host.timers.iter().next_back().unwrap();
    assert_eq!(after, 0.25);
    w.event(&mut host, &mut board, &Event::Timer(tick));
    assert_eq!(texts(&host, &w)[1], "39:00");
    // The focus session ends: a chime, a short break, the count saved.
    host.clock = 40.0 * 60.0;
    let (&tick, _) = host.timers.iter().next_back().unwrap();
    w.event(&mut host, &mut board, &Event::Timer(tick));
    assert_eq!(host.chimes, 1);
    assert_eq!(texts(&host, &w)[0], "短休息 · 第 1 / 4 轮");
    let saved = std::fs::read_to_string(dir.join("pomodoro-preferences.json.timer")).unwrap();
    assert!(saved.contains("\"completed\":1"), "{saved}");
    // 样式二 is square: the panel takes 190 × 190.
    w.event(
        &mut host,
        &mut board,
        &Event::Menu {
            token: 0x0D00_0300,
            item: Some(1481),
        },
    );
    assert_eq!(w.bounds().size, Size::new(190.0, 190.0));
    assert_eq!(texts(&host, &w)[0], "短休息中");
    // Closing it pauses the timer.
    w.event(
        &mut host,
        &mut board,
        &Event::Menu {
            token: 0x0D00_0300,
            item: Some(lume_widget::menu::CLOSE),
        },
    );
    assert!(!w.content.timer.state().running);
    assert!(w.surface().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

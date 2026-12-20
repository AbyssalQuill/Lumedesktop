use lume_calendar::Date;
use lume_calendar::zone::LocalDateTime;
use lume_geometry::{Point, Rect};
use lume_platform::headless::HeadlessHost;
use lume_platform::{Button, Event, Key, Modifiers, PointerEvent};
use lume_scene::Op;
use lume_todo::{Clock, Command, Patch, Store, ZoneClock};

use crate::Editor;
use crate::layout::Part;

struct Rig {
    host: HeadlessHost,
    editor: Editor,
    dir: std::path::PathBuf,
}

impl Rig {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("lume-todo-editor-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut host = HeadlessHost::new();
        let zone = host.zone;
        let clock = ZoneClock::new(move |_| Some(zone));
        host.epoch = clock
            .instant(&LocalDateTime::at(Date::new(2026, 12, 20), 21, 0))
            .unwrap();
        Self {
            editor: Editor::new(&dir),
            host,
            dir,
        }
    }

    fn clock(&self) -> impl Clock + use<> {
        let zone = self.host.zone;
        ZoneClock::new(move |_| Some(zone))
    }

    fn store(&self) -> Store {
        Store::open(&self.dir, &self.clock())
    }

    fn send(&mut self, event: &Event) -> bool {
        self.editor.event(&mut self.host, event)
    }

    fn click_at(&mut self, at: Point) -> bool {
        let surface = self.editor.surface().unwrap();
        let mut changed = false;
        for e in [
            PointerEvent::Down(Button::Primary),
            PointerEvent::Up(Button::Primary),
        ] {
            changed |= self.send(&Event::Pointer {
                surface,
                position: at,
                event: e,
                modifiers: Modifiers::default(),
            });
        }
        changed
    }

    fn click(&mut self, part: Part) -> bool {
        let s = self.editor.sheet.as_ref().unwrap();
        let r = s.layout.rect(part, s.scroll).unwrap();
        self.click_at(r.center())
    }

    fn pop(&self) -> Rect {
        self.editor
            .sheet
            .as_ref()
            .unwrap()
            .pop
            .as_ref()
            .unwrap()
            .1
            .rect
    }

    fn key(&mut self, key: Key, ctrl: bool) -> bool {
        let surface = self.editor.surface().unwrap();
        self.send(&Event::Key {
            surface,
            key,
            modifiers: Modifiers {
                ctrl,
                ..Modifiers::default()
            },
        })
    }

    fn type_text(&mut self, text: &str) {
        let surface = self.editor.surface().unwrap();
        self.send(&Event::Text {
            surface,
            text: text.into(),
        });
    }

    fn texts(&self) -> Vec<String> {
        let s = self.editor.surface().unwrap();
        self.host.surfaces[&s]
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
}

#[test]
fn adds_a_task_with_a_step_from_the_keyboard() {
    let mut rig = Rig::new("add");
    let day = Date::new(2026, 12, 21);
    rig.editor.open(
        &mut rig.host,
        None,
        day,
        Rect::new(100.0, 100.0, 300.0, 200.0),
    );
    let s = rig.editor.surface().unwrap();
    assert_eq!(rig.host.focused, Some(s));
    let t = rig.texts();
    assert!(
        t.contains(&"添加任务".to_owned()) && t.contains(&"全天 · 结束于 12月21日".to_owned()),
        "{t:?}"
    );
    // Nothing to save without a name.
    assert!(!rig.key(Key::Enter, true));
    assert!(rig.editor.is_open());
    rig.type_text("复习高数");
    rig.click(Part::Expand);
    rig.type_text("第三章");
    rig.key(Key::Enter, false);
    assert_eq!(rig.editor.sheet.as_ref().unwrap().steps.len(), 1);
    rig.click(Part::Swatch(5));
    assert!(rig.key(Key::Enter, true), "saving tells the others");
    assert!(!rig.editor.is_open());
    assert!(!rig.host.surfaces.contains_key(&s));
    let store = rig.store();
    let task = &store.tasks()[0];
    assert_eq!(task.title, "复习高数");
    assert_eq!(task.subtasks[0].title, "第三章");
    assert_eq!(task.color, lume_todo::Color::Blue);
    assert_eq!(task.day, Some(day));
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[test]
fn edits_a_tasks_time_reminder_and_status_with_the_cards() {
    let mut rig = Rig::new("edit");
    let clock = rig.clock();
    let now = rig.host.epoch;
    let mut store = rig.store();
    let day = Date::new(2026, 12, 22);
    let start = clock.instant(&LocalDateTime::at(day, 0, 0)).unwrap();
    store
        .dispatch(
            &Command::Add(Patch {
                title: Some("交实验报告".into()),
                notes: Some("第二版".into()),
                schedule: Some(lume_todo::Schedule {
                    start,
                    end: start + 86_400_000,
                }),
                ..Patch::default()
            }),
            now,
            &clock,
            &mut || "a".into(),
        )
        .unwrap();
    rig.editor.open(
        &mut rig.host,
        Some("a".into()),
        day,
        Rect::new(100.0, 100.0, 300.0, 200.0),
    );
    let t = rig.texts();
    assert!(
        t.contains(&"编辑任务".to_owned()) && t.contains(&"交实验报告".to_owned()),
        "{t:?}"
    );
    // Notes open the "more" part.
    assert!(rig.editor.sheet.as_ref().unwrap().more);
    rig.click(Part::Timed);
    rig.click(Part::Start);
    let card = rig.pop();
    // 14:00, then :30 closes the card.
    rig.click_at(Point::new(
        card.x() + 12.0 + 2.5 * 46.67,
        card.y() + 34.0 + 2.5 * 30.0,
    ));
    rig.click_at(Point::new(
        card.x() + 12.0 + 0.5 * 46.67,
        card.y() + 176.0 + 1.5 * 30.0,
    ));
    assert_eq!(rig.editor.sheet.as_ref().unwrap().draft.start, (14, 30));
    rig.click(Part::Reminder);
    let card = rig.pop();
    // "提前 15 分钟" is the fifth choice.
    rig.click_at(Point::new(card.center().x, card.y() + 6.0 + 4.5 * 36.0));
    rig.click(Part::Complete);
    assert!(rig.click(Part::Save));
    let store = rig.store();
    let task = &store.tasks()[0];
    let start = clock.local(task.schedule.unwrap().start).unwrap();
    assert_eq!((start.date, start.hour, start.minute), (day, 14, 30));
    assert_eq!(task.reminder(), lume_todo::Reminder::Before(15 * 60_000));
    assert!(task.completed);
    assert_eq!(task.notes, "第二版");
    let _ = std::fs::remove_dir_all(&rig.dir);
}

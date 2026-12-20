use lume_calendar::Date;

use crate::model::{Patch, Reminder, Subtask};
use crate::store::{Command, Source, Store};
use lume_calendar::zone::{Rules, Switch, ZoneClock};

use crate::time::{Clock, Frequency, LocalDateTime, Recurrence, Schedule};
use crate::view::{Days, schedule_text};

/// Asia/Shanghai: UTC+8 all year.
fn shanghai() -> ZoneClock<impl Fn(i32) -> Option<Rules>> {
    ZoneClock::new(|_| {
        Some(Rules {
            bias: -480,
            ..Rules::default()
        })
    })
}

/// US Eastern: UTC-5, daylight time from the second Sunday of March 2:00
/// to the first Sunday of November 2:00.
fn new_york() -> ZoneClock<impl Fn(i32) -> Option<Rules>> {
    ZoneClock::new(|_| {
        Some(Rules {
            bias: 300,
            standard_bias: 0,
            daylight_bias: -60,
            standard: Some(Switch {
                month: 11,
                day: 1,
                weekday: 0,
                hour: 2,
                ..Switch::default()
            }),
            daylight: Some(Switch {
                month: 3,
                day: 2,
                weekday: 0,
                hour: 2,
                ..Switch::default()
            }),
        })
    })
}

fn at(clock: &dyn Clock, y: i32, m: i32, d: i32, h: i32, min: i32) -> i64 {
    clock
        .instant(&LocalDateTime::at(Date::new(y, m, d), h, min))
        .unwrap()
}

#[test]
fn local_time_follows_the_zone_and_its_daylight_rules() {
    let sh = shanghai();
    let ms = at(&sh, 2026, 12, 20, 21, 0);
    assert_eq!(ms, 1_797_771_600_000);
    assert_eq!(
        sh.local(ms),
        Some(LocalDateTime::at(Date::new(2026, 12, 20), 21, 0))
    );
    let ny = new_york();
    // 2026-03-08 02:30 does not exist; 2026-11-01 01:30 happens twice.
    assert_eq!(
        ny.instant(&LocalDateTime::at(Date::new(2026, 3, 8), 2, 30)),
        None
    );
    let twice = at(&ny, 2026, 11, 1, 1, 30);
    assert_eq!(
        ny.local(twice + 3_600_000),
        ny.local(twice),
        "the second 1:30"
    );
    assert_eq!(twice, 1_793_511_000_000, "the earlier of the two");
    // Summer and winter offsets.
    assert_eq!(at(&ny, 2026, 7, 1, 12, 0) % 86_400_000 / 3_600_000, 16);
    assert_eq!(at(&ny, 2026, 1, 1, 12, 0) % 86_400_000 / 3_600_000, 17);
}

fn dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("lume-todo-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

#[test]
fn the_store_adds_completes_repeats_and_keeps_unknown_keys() {
    let clock = shanghai();
    let d = dir("store");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(
        d.join("todo-data.json"),
        r#"{"version":1,"revision":3,"sync":{"cursor":"x"},"tasks":[{"id":"a","title":" 交作业 ","status":"open","createdAt":1,"updatedAt":1,"tags":["mine"],"mood":"ok","subtasks":[{"id":"s","title":"读题","completed":true,"extra":1}]}],"outbox":[{"id":"op1"}]}"#,
    )
    .unwrap();
    let mut store = Store::open(&d, &clock);
    assert_eq!(store.source(), Source::Primary);
    assert_eq!(store.tasks()[0].title, "交作业");
    let now = at(&clock, 2026, 12, 20, 21, 0);
    let mut n = 0;
    let mut ids = || {
        n += 1;
        format!("id{n}")
    };
    let nine = at(&clock, 2026, 12, 21, 9, 0);
    let patch = Patch {
        title: Some("复习高数".into()),
        schedule: Some(Schedule {
            start: nine,
            end: nine + 3_600_000,
        }),
        reminder: Some(Reminder::Before(15 * 60_000)),
        recurrence: Some(Some(Recurrence {
            frequency: Frequency::Daily,
            interval: 1,
        })),
        ..Patch::default()
    };
    assert_eq!(
        store.dispatch(&Command::Add(patch), now, &clock, &mut ids),
        Ok(true)
    );
    let added = store.tasks()[1].clone();
    assert_eq!(added.day, Some(Date::new(2026, 12, 21)));
    assert_eq!(added.reminder(), Reminder::Before(15 * 60_000));
    // Moving the schedule moves a relative reminder with it.
    let ten = nine + 3_600_000;
    let moved = Patch {
        schedule: Some(Schedule {
            start: ten,
            end: ten + 1_800_000,
        }),
        ..Patch::default()
    };
    store
        .dispatch(
            &Command::Update(added.id.clone(), moved),
            now + 1,
            &clock,
            &mut ids,
        )
        .unwrap();
    assert_eq!(store.tasks()[1].reminder_at, Some(ten - 15 * 60_000));
    // Completing a daily task leaves tomorrow's.
    store
        .dispatch(
            &Command::Complete(added.id.clone()),
            now + 2,
            &clock,
            &mut ids,
        )
        .unwrap();
    assert!(store.tasks()[1].completed);
    assert_eq!(store.tasks()[2].day, Some(Date::new(2026, 12, 22)));
    // Steps keep their unknown fields.
    let steps = Patch {
        subtasks: Some(vec![Subtask {
            id: "s".into(),
            title: "读题".into(),
            completed: false,
        }]),
        ..Patch::default()
    };
    store
        .dispatch(
            &Command::Update("a".into(), steps),
            now + 3,
            &clock,
            &mut ids,
        )
        .unwrap();
    let text = std::fs::read_to_string(d.join("todo-data.json")).unwrap();
    for kept in [
        r#""sync":{"cursor":"x"}"#,
        r#""mood":"ok""#,
        r#""extra":1"#,
        r#""id":"op1""#,
        r#""mine""#,
    ] {
        assert!(text.contains(kept), "{kept} in {text}");
    }
    assert!(d.join("todo-data.json.bak").exists());
    let again = Store::open(&d, &clock);
    assert_eq!(again.tasks().len(), 3);

    // Repeats show on the days asked for, after the open one.
    let days = Days::new(
        again.tasks(),
        &[Date::new(2026, 12, 23), Date::new(2026, 12, 25)],
        &clock,
    );
    let on = days.day(Date::new(2026, 12, 25));
    assert_eq!(on.len(), 1);
    assert!(days.rows[on[0]].projected);
    assert_eq!(days.stored(on[0]), 2);
    let text = schedule_text(&days.rows[on[0]], &clock, now);
    assert_eq!(text, "10:00 - 10:30 · 每天");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn broken_files_are_set_aside_and_newer_ones_left_alone() {
    let clock = shanghai();
    let d = dir("broken");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("todo-data.json"), "{not json").unwrap();
    let store = Store::open(&d, &clock);
    assert!(d.join("todo-data.json.corrupt").exists());
    assert_eq!(
        store.source(),
        Source::Unavailable,
        "read-only after setting aside"
    );
    assert!(!store.writable());
    std::fs::write(d.join("todo-data.json"), r#"{"version":2,"tasks":[]}"#).unwrap();
    let store = Store::open(&d, &clock);
    assert!(!store.writable());
    assert!(
        d.join("todo-data.json").exists(),
        "a newer file stays where it is"
    );
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn overlapping_blocks_share_lanes() {
    let clock = shanghai();
    let d = dir("lanes");
    let mut store = Store::open(&d, &clock);
    assert_eq!(store.source(), Source::Fresh);
    let now = at(&clock, 2026, 12, 20, 8, 0);
    let mut n = 0;
    let mut ids = || {
        n += 1;
        format!("t{n}")
    };
    for (h, len) in [(9, 120), (10, 60), (12, 30)] {
        let start = at(&clock, 2026, 12, 20, h, 0);
        let patch = Patch {
            title: Some(format!("{h}")),
            schedule: Some(Schedule {
                start,
                end: start + len * 60_000,
            }),
            ..Patch::default()
        };
        store
            .dispatch(&Command::Add(patch), now, &clock, &mut ids)
            .unwrap();
    }
    let days = Days::new(store.tasks(), &[], &clock);
    let blocks = days.blocks(Date::new(2026, 12, 20), &clock);
    let lanes: Vec<(usize, usize)> = blocks.iter().map(|b| (b.lane, b.lanes)).collect();
    assert_eq!(lanes, [(0, 2), (1, 2), (0, 1)]);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_editor_form_round_trips_and_saves_only_changes() {
    use crate::sheet::{Draft, Lead, Quick, leads};
    let clock = shanghai();
    let d = dir("sheet");
    let mut store = Store::open(&d, &clock);
    let now = at(&clock, 2026, 12, 20, 21, 0);
    let mut n = 0;
    let mut ids = || {
        n += 1;
        format!("id{n}")
    };
    let day = Date::new(2026, 12, 21);
    // A new task: all day, so the schedule is the whole of the 21st.
    let mut draft = Draft::fresh(day);
    assert_eq!(
        draft.commands(&Draft::fresh(day), None, &clock),
        Err(crate::Error::InvalidTask)
    );
    draft.title = "交实验报告".into();
    draft.lead = Lead::Before(30);
    let add = draft.commands(&Draft::fresh(day), None, &clock).unwrap();
    for c in &add {
        store.dispatch(c, now, &clock, &mut ids).unwrap();
    }
    let task = store.tasks()[0].clone();
    assert_eq!(task.schedule.map(|s| s.end - s.start), Some(86_400_000));
    assert_eq!(Draft::of(&task, day, &clock), draft);
    assert_eq!(
        draft.hint(Date::new(2026, 12, 20)),
        "全天 · 结束于 12月21日"
    );
    // An evening slot that runs past midnight on one day ends the next.
    let original = draft.clone();
    draft.all_day = false;
    draft.start = (22, 0);
    draft.end = (1, 30);
    draft.completed = true;
    assert_eq!(draft.hint(day), "今天 22:00 – 12月22日 01:30");
    let save = draft.commands(&original, Some(&task.id), &clock).unwrap();
    assert_eq!(save.len(), 2);
    let Command::Update(_, patch) = &save[0] else {
        panic!("{save:?}")
    };
    assert!(patch.title.is_none() && patch.reminder.is_none());
    let s = patch.schedule.unwrap();
    assert_eq!(s.end - s.start, 3 * 3_600_000 + 1_800_000);
    assert_eq!(save[1], Command::Complete(task.id.clone()));
    for c in &save {
        store.dispatch(c, now, &clock, &mut ids).unwrap();
    }
    let back = Draft::of(&store.tasks()[0], day, &clock);
    assert_eq!(
        (back.all_day, back.days, back.start, back.end),
        (false, 2, (22, 0), (1, 30))
    );
    assert!(
        draft
            .commands(&draft, Some("x"), &clock)
            .unwrap()
            .is_empty()
    );
    // The quick days, from a Wednesday.
    let wed = Date::new(2026, 12, 23);
    let picks: Vec<_> = Quick::ALL
        .iter()
        .map(|q| q.date(wed).unwrap().day)
        .collect();
    assert_eq!(picks, [23, 24, 26, 28]);
    assert_eq!(
        Quick::Weekend.date(Date::new(2026, 12, 27)),
        Some(Date::new(2026, 12, 27))
    );
    assert_eq!(leads(Lead::Before(45)).len(), 9);
    let _ = std::fs::remove_dir_all(&d);
}

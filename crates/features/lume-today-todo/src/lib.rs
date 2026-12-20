//! The today to-do widget, 今日待办 (`platform/windows/today_todo`,
//! `apps/shell/today_todo_session.cpp`): a panel listing today's items
//! from the shared to-do list (`todo-data/local`), repeats included. The
//! ring ticks an item off or back; the wheel scrolls; the menu edits,
//! deletes or adds one in the to-do editor.

use std::path::{Path, PathBuf};

use lume_calendar::Date;
use lume_calendar::zone::ZoneClock;
use lume_geometry::{Point, Rect, Size};
use lume_platform::{Host, MenuItem};
use lume_scene::{Align, Color, Op, Scene, TextStyle};
use lume_todo::view::Days;
use lume_todo::{Clock, Command, Store, Task};
use lume_widget::Request;
use lume_widget::panel::{Content, Panel};

const ROW: f32 = 28.0;
const TOP: f32 = 44.0;
const DONE: Color = Color::rgb(0x34, 0xc7, 0x59);
const EDIT: u32 = 50;
const DELETE: u32 = 51;
const NEW: u32 = 52;

/// The user's local time, from the host's zone rules.
fn with_clock<R>(host: &dyn Host, f: impl FnOnce(&dyn Clock) -> R) -> R {
    let clock = ZoneClock::new(|year| host.zone_rules(year));
    f(&clock)
}

#[derive(Debug, Default)]
pub struct TodayTodo {
    dir: PathBuf,
    store: Option<Store>,
    date: Option<Date>,
    days: Days,
    /// Today's rows in `days`.
    rows: Vec<usize>,
    scroll: f32,
    hover: Option<usize>,
    error: String,
    /// The row the menu was opened on.
    pick: std::cell::Cell<Option<usize>>,
    requests: Vec<Request>,
}

impl TodayTodo {
    /// Reads the list (again, if it changed) and today's rows.
    fn update(&mut self, host: &dyn Host) {
        let now = host.epoch_millis();
        let dir = self.dir.clone();
        with_clock(host, |clock| {
            let store = self.store.get_or_insert_with(|| Store::open(&dir, clock));
            store.refresh(clock);
            let today = clock.local(now).map(|l| l.date);
            if today != self.date {
                self.scroll = 0.0;
            }
            self.date = today;
            self.days = Days::new(store.tasks(), &today.into_iter().collect::<Vec<_>>(), clock);
            self.rows = today.map_or_else(Vec::new, |d| self.days.day(d).to_vec());
        });
    }

    fn writable(&self) -> bool {
        self.store.as_ref().is_some_and(Store::writable)
    }

    fn visible(size: Size) -> f32 {
        (size.height - 68.0).max(0.0)
    }

    fn max_scroll(&self, size: Size) -> f32 {
        (self.rows.len() as f32 * ROW - Self::visible(size)).max(0.0)
    }

    /// The row under `at`.
    fn hit(&self, at: Point, size: Size) -> Option<usize> {
        if at.x < 23.0
            || at.x >= size.width - 24.0
            || at.y < TOP
            || at.y >= TOP + Self::visible(size)
        {
            return None;
        }
        let i = ((at.y - TOP + self.scroll) / ROW) as usize;
        (i < self.rows.len()).then_some(i)
    }

    fn task(&self, i: usize) -> Option<&Task> {
        self.rows.get(i).map(|r| &self.days.rows[*r])
    }

    fn dispatch(&mut self, host: &dyn Host, command: &Command) {
        let now = host.epoch_millis();
        let Some(store) = self.store.as_mut() else {
            return;
        };
        let result = with_clock(host, |clock| {
            store.dispatch(command, now, clock, &mut new_id)
        });
        self.error = match result {
            Ok(_) => {
                self.requests.push(Request::DataChanged);
                String::new()
            }
            Err(_) => "保存失败，请重试".into(),
        };
        self.update(host);
    }

    fn edit(&mut self, task: Option<String>) {
        if let Some(day) = self.date {
            self.requests.push(Request::EditTodo { task, day });
        }
    }
}

/// A new task id: random, like the original's GUIDs.
fn new_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
    );
    let a = h.finish();
    h.write_u64(a);
    format!("{a:016X}{:016X}", h.finish())
}

fn text(scene: &mut Scene, s: &str, r: Rect, size: f32, color: Color, weight: u16, align: Align) {
    scene.push(Op::Text {
        rect: r,
        text: s.to_owned(),
        style: TextStyle {
            size,
            weight,
            color,
            align,
            ..TextStyle::default()
        },
    });
}

impl Content for TodayTodo {
    const NAME: &'static str = "today-todo";
    const CREATE: Option<&'static str> = None;
    const SOLID: bool = true;
    const MIN: Size = Size {
        width: 220.0,
        height: 152.0,
    };

    fn styles(&self) -> (&'static str, &'static [&'static str]) {
        ("", &[])
    }

    fn style(&self) -> usize {
        0
    }

    fn set_style(&mut self, _style: usize) {}

    fn square(&self) -> bool {
        false
    }

    fn draw(&self, host: &dyn Host, scene: &mut Scene, size: Size) {
        let w = size.width;
        let white = Color::WHITE;
        text(
            scene,
            "今日待办",
            Rect::new(18.0, 10.0, (w - 128.0).max(0.0), 28.0),
            17.0,
            white,
            600,
            Align::Start,
        );
        let done = self
            .rows
            .iter()
            .filter(|r| self.days.rows[**r].completed)
            .count();
        let count = format!("{done}/{}", self.rows.len());
        text(
            scene,
            &count,
            Rect::new(w - 96.0, 12.0, 72.0, 24.0),
            12.0,
            white.with_alpha(0.8),
            400,
            Align::End,
        );
        if self.rows.is_empty() {
            let line = if self.writable() || self.store.is_none() {
                "今天没有待办"
            } else {
                "待办数据暂不可用"
            };
            text(
                scene,
                line,
                Rect::new(24.0, 53.0, w - 48.0, 25.0),
                14.0,
                white.with_alpha(0.85),
                400,
                Align::Start,
            );
            let hint = Rect::new(24.0, 83.0, w - 48.0, 20.0);
            text(
                scene,
                "在日历中添加今天的待办",
                hint,
                11.0,
                white.with_alpha(0.65),
                400,
                Align::Start,
            );
        }
        let scroll = self.scroll.clamp(0.0, self.max_scroll(size));
        scene.push(Op::PushClip(Rect::new(
            20.0,
            TOP,
            w - 40.0,
            Self::visible(size),
        )));
        for (i, row) in self.rows.iter().enumerate() {
            let y = TOP + i as f32 * ROW - scroll;
            if y + ROW < TOP || y > TOP + Self::visible(size) {
                continue;
            }
            let task = &self.days.rows[*row];
            let fade = if task.completed { 0.68 } else { 1.0 };
            // A colour label tints the row and marks it with a bar.
            if let Some(rgb) = task.color.rgb() {
                let tint = Color::rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
                let band = Rect::new(18.0, y, w - 36.0, 25.0);
                scene.push(Op::RoundedRect {
                    rect: band,
                    radius: 7.0,
                    fill: tint.with_alpha(if task.completed { 0.2 } else { 0.34 }),
                });
                let bar = Rect::new(18.0, y + 3.0, 3.0, 19.0);
                scene.push(Op::RoundedRect {
                    rect: bar,
                    radius: 1.5,
                    fill: tint.with_alpha(if task.completed { 0.55 } else { 1.0 }),
                });
            }
            if self.hover == Some(i) {
                scene.push(Op::RoundedRect {
                    rect: Rect::new(18.0, y, w - 36.0, 25.0),
                    radius: 7.0,
                    fill: white.with_alpha(0.1),
                });
            }
            let ring = Rect::new(24.0, y + 5.0, 15.0, 15.0);
            if task.completed {
                scene.push(Op::Ellipse {
                    rect: ring,
                    fill: DONE,
                });
                for (a, b) in [((28.0, 12.0), (30.0, 15.0)), ((30.0, 15.0), (35.0, 9.0))] {
                    scene.push(Op::Line {
                        from: Point::new(a.0, y + a.1),
                        to: Point::new(b.0, y + b.1),
                        width: 1.6,
                        color: white,
                        round: true,
                    });
                }
            } else {
                let alpha = if task.projected { 0.5 } else { 0.9 };
                let r = Rect::new(25.2, y + 6.2, 12.6, 12.6);
                scene.push(Op::Stroke {
                    rect: r,
                    radius: 6.3,
                    width: 1.2,
                    color: white.with_alpha(alpha),
                    dashed: false,
                });
            }
            let title = if task.projected {
                format!("{} ↻", task.title)
            } else {
                task.title.clone()
            };
            let available = w - 76.0;
            text(
                scene,
                &title,
                Rect::new(48.0, y, available, 25.0),
                14.0,
                white.with_alpha(fade),
                400,
                Align::Start,
            );
            if task.completed {
                let width = host
                    .text_ink(
                        &title,
                        &TextStyle {
                            size: 14.0,
                            ..TextStyle::default()
                        },
                    )
                    .width
                    .min(available);
                scene.push(Op::Line {
                    from: Point::new(48.0, y + 13.0),
                    to: Point::new(48.0 + width, y + 13.0),
                    width: 1.0,
                    color: white.with_alpha(0.5),
                    round: false,
                });
            }
        }
        scene.push(Op::PopClip);
        if !self.error.is_empty() {
            let r = Rect::new(24.0, size.height - 20.0, w - 48.0, 16.0);
            text(
                scene,
                &self.error,
                r,
                10.0,
                Color::rgb(0xff, 0xd7, 0xbd),
                400,
                Align::Start,
            );
        }
    }

    /// Wakes at least hourly, and at midnight for the new day.
    fn next_tick(&self, host: &dyn Host) -> Option<f64> {
        let t = host.local_time();
        let seconds = f64::from(t.hour) * 3600.0 + f64::from(t.minute) * 60.0 + f64::from(t.second);
        Some((86_400.0 - seconds).clamp(0.1, 3600.0))
    }

    fn tick(&mut self, host: &mut dyn Host) -> bool {
        self.update(host);
        true
    }

    fn shown(&mut self, host: &mut dyn Host, on: bool) {
        if on {
            self.update(host);
        }
    }

    fn reread(&mut self, host: &mut dyn Host) {
        self.update(host);
    }

    /// The ring takes the press; the rest of a row drags the panel.
    fn interactive_at(&self, at: Point, size: Size) -> bool {
        self.hit(at, size).is_some() && at.x < 44.0
    }

    fn click(&mut self, host: &mut dyn Host, at: Point, size: Size) -> bool {
        let Some(task) = self.hit(at, size).and_then(|i| self.task(i)).cloned() else {
            return false;
        };
        if task.projected {
            self.edit(Some(task.id));
            return false;
        }
        if !self.writable() {
            self.error = "待办暂不可修改".into();
            return true;
        }
        let command = if task.completed {
            Command::Restore(task.id)
        } else {
            Command::Complete(task.id)
        };
        self.dispatch(host, &command);
        true
    }

    fn hover(&mut self, at: Option<Point>, size: Size) -> bool {
        let next = at.and_then(|p| self.hit(p, size));
        std::mem::replace(&mut self.hover, next) != next
    }

    fn scroll(&mut self, _host: &dyn Host, _at: Point, _dx: f32, dy: f32, size: Size) -> bool {
        let next = (self.scroll - dy * 84.0).clamp(0.0, self.max_scroll(size));
        std::mem::replace(&mut self.scroll, next) != next
    }

    fn menu(&self, at: Point, size: Size) -> Vec<MenuItem> {
        let mut items = Vec::new();
        let action = |id, label: &str| MenuItem::Action {
            id,
            label: label.into(),
            checked: false,
        };
        if self.writable() && self.hit(at, size).is_some() {
            self.pick.set(self.hit(at, size));
            items.extend([
                action(EDIT, "编辑待办"),
                action(DELETE, "删除待办"),
                MenuItem::Separator,
            ]);
        }
        if self.writable() {
            items.push(action(NEW, "新建待办"));
        }
        items
    }

    fn chose(&mut self, host: &mut dyn Host, id: u32) -> bool {
        let picked = self.pick.take().and_then(|i| self.task(i)).cloned();
        match (id, picked) {
            (NEW, _) => self.edit(None),
            (EDIT, Some(t)) => self.edit(Some(t.id)),
            (DELETE, Some(t)) => self.dispatch(host, &Command::Delete(t.id)),
            (EDIT | DELETE, None) => {}
            _ => return false,
        }
        true
    }

    fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }

    fn open(panel: &Path) -> Self {
        Self {
            dir: panel
                .parent()
                .unwrap_or(Path::new("."))
                .join("todo-data")
                .join("local"),
            ..Self::default()
        }
    }

    fn fresh(panel: &Path) -> Self {
        Self::open(panel)
    }
}

pub type TodayTodoWidget = Panel<TodayTodo>;

#[cfg(test)]
mod tests;

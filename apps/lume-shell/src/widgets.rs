//! The desktop widgets: every kind with its copies, and the board they
//! snap on. Until the settings page exists, the dock's 桌面组件 submenu
//! switches a kind on and off, like the original's component list.

use std::path::{Path, PathBuf};

use lume_almanac::AlmanacWidget;
use lume_calendar_widget::Calendar;
use lume_clock::Clock;
use lume_countdown::CountdownWidget;
use lume_performance::PerformanceWidget;
use lume_platform::{Event, Host};
use lume_pomodoro::PomodoroWidget;
use lume_today_todo::TodayTodoWidget;
use lume_todo_editor::Editor;
use lume_weather::WeatherWidget;
use lume_widget::{Board, Instance, Request, instances};

/// One kind: the first widget at the kind's file, the copies added with
/// 新建 at theirs (`instances`).
#[derive(Debug)]
struct Kind<W> {
    label: &'static str,
    base: PathBuf,
    /// Board keys are `key_base + slot`.
    key_base: u32,
    items: Vec<(usize, W)>,
    /// Copies the kind's switch took off; they come back with it.
    paused: Vec<usize>,
}

impl<W: Instance> Kind<W> {
    fn new(label: &'static str, base: PathBuf, key_base: u32) -> Self {
        Self {
            label,
            base,
            key_base,
            items: Vec::new(),
            paused: Vec::new(),
        }
    }

    fn open(&self, slot: usize) -> W {
        W::open(
            self.key_base + slot as u32,
            &instances::path(&self.base, slot),
        )
    }

    fn start(&mut self, host: &mut dyn Host, board: &mut Board) {
        self.paused = instances::paused(&self.base);
        let mut items = vec![(0, self.open(0))];
        for slot in instances::existing(&self.base) {
            let w = self.open(slot);
            // A closed copy's file waits for its slot to be reused.
            if w.is_on() {
                items.push((slot, w));
            }
        }
        for (_, w) in &mut items {
            w.start(host, board);
        }
        self.items = items;
    }

    fn is_on(&self) -> bool {
        self.items.first().is_some_and(|(_, w)| w.is_on())
    }

    /// The kind's switch: off takes every copy off the desktop and
    /// remembers them; on brings the first and those back.
    fn toggle(&mut self, host: &mut dyn Host, board: &mut Board) {
        if self.is_on() {
            for (slot, w) in &mut self.items {
                if w.is_on() {
                    w.switch(host, board, false);
                    if *slot > 0 {
                        self.paused.push(*slot);
                    }
                }
            }
            self.items.truncate(1);
        } else {
            if let Some((_, first)) = self.items.first_mut() {
                first.switch(host, board, true);
            }
            for slot in std::mem::take(&mut self.paused) {
                let mut w = self.open(slot);
                w.start(host, board);
                w.switch(host, board, true);
                self.items.push((slot, w));
            }
        }
        self.paused.sort_unstable();
        self.paused.dedup();
        if let Err(e) = instances::save_paused(&self.base, &self.paused) {
            eprintln!("[lume] {}: paused copies not saved: {e}", self.label);
        }
    }

    fn create(&mut self, host: &mut dyn Host, board: &mut Board) {
        let used: Vec<usize> = self.items.iter().map(|(s, _)| *s).collect();
        let Some(slot) = instances::free(&used, &self.paused) else {
            eprintln!("[lume] {}: no room for another", self.label);
            return;
        };
        let mut w = W::fresh(
            self.key_base + slot as u32,
            &instances::path(&self.base, slot),
        );
        w.start(host, board);
        self.items.push((slot, w));
    }

    /// Returns the requests only the shell can answer (the to-do editor / settings).
    fn event(&mut self, host: &mut dyn Host, board: &mut Board, event: &Event) -> Vec<Request> {
        let mut create = false;
        let mut closed = Vec::new();
        let mut out = Vec::new();
        for (slot, w) in &mut self.items {
            w.event(host, board, event);
            for request in w.take_requests() {
                match request {
                    Request::Create => create = true,
                    Request::Closed => closed.push(*slot),
                    Request::OpenSettings => out.push(Request::OpenSettings),
                    // The board carries it (`Board::data_changed`).
                    Request::DataChanged | Request::Weather(_) => {}
                    r @ Request::EditTodo { .. } => out.push(r),
                }
            }
        }
        // A closed copy goes; the first stays, switched off.
        self.items
            .retain(|(slot, _)| *slot == 0 || !closed.contains(slot));
        if create {
            self.create(host, board);
        }
        out
    }

    fn redraw(&mut self, host: &mut dyn Host, board: &Board, keys: &[u32]) {
        for (_, w) in &mut self.items {
            if keys.contains(&w.key()) {
                w.redraw(host, board);
            }
        }
    }
}

/// A kind of widget, whatever its type, as the shell drives it.
trait Kinds: std::fmt::Debug {
    fn label(&self) -> &'static str;
    fn start(&mut self, host: &mut dyn Host, board: &mut Board);
    fn is_on(&self) -> bool;
    fn toggle(&mut self, host: &mut dyn Host, board: &mut Board);
    fn create_copy(&mut self, host: &mut dyn Host, board: &mut Board);
    fn info(&self) -> lume_widget::WidgetInfo;
    fn set_material(
        &mut self,
        host: &mut dyn Host,
        board: &mut Board,
        material: lume_widget::WidgetMaterial,
    );
    fn set_locked(&mut self, locked: bool);
    fn set_style_index(&mut self, host: &mut dyn Host, board: &mut Board, index: usize);
    fn adjust_extra(&mut self, host: &mut dyn Host, board: &mut Board, delta: i32);
    fn event(&mut self, host: &mut dyn Host, board: &mut Board, event: &Event) -> Vec<Request>;
    fn redraw(&mut self, host: &mut dyn Host, board: &Board, keys: &[u32]);
    #[cfg(test)]
    fn count(&self) -> usize;
}

impl<W: Instance> Kinds for Kind<W> {
    fn label(&self) -> &'static str {
        self.label
    }

    fn start(&mut self, host: &mut dyn Host, board: &mut Board) {
        Kind::start(self, host, board);
    }

    fn is_on(&self) -> bool {
        Kind::is_on(self)
    }

    fn toggle(&mut self, host: &mut dyn Host, board: &mut Board) {
        Kind::toggle(self, host, board);
    }

    fn create_copy(&mut self, host: &mut dyn Host, board: &mut Board) {
        Kind::create(self, host, board);
    }

    fn info(&self) -> lume_widget::WidgetInfo {
        self.items
            .first()
            .map_or_else(lume_widget::WidgetInfo::default, |(_, w)| w.info())
    }

    fn set_material(
        &mut self,
        host: &mut dyn Host,
        board: &mut Board,
        material: lume_widget::WidgetMaterial,
    ) {
        if let Some((_, first)) = self.items.first_mut() {
            first.set_material(host, board, material);
        }
    }

    fn set_locked(&mut self, locked: bool) {
        if let Some((_, first)) = self.items.first_mut() {
            first.set_locked(locked);
        }
    }

    fn set_style_index(&mut self, host: &mut dyn Host, board: &mut Board, index: usize) {
        if let Some((_, first)) = self.items.first_mut() {
            first.set_style_index(host, board, index);
        }
    }

    fn adjust_extra(&mut self, host: &mut dyn Host, board: &mut Board, delta: i32) {
        if let Some((_, first)) = self.items.first_mut() {
            first.adjust_extra(host, board, delta);
        }
    }

    fn event(&mut self, host: &mut dyn Host, board: &mut Board, event: &Event) -> Vec<Request> {
        Kind::event(self, host, board, event)
    }

    fn redraw(&mut self, host: &mut dyn Host, board: &Board, keys: &[u32]) {
        Kind::redraw(self, host, board, keys);
    }

    #[cfg(test)]
    fn count(&self) -> usize {
        self.items.len()
    }
}

/// Every kind, in the dock menu's order; the board they snap on.
#[derive(Debug)]
pub struct Widgets {
    board: Board,
    kinds: Vec<Box<dyn Kinds>>,
    /// The task sheet the to-do widgets (and later the calendar and the
    /// island) open.
    editor: Editor,
}

impl Widgets {
    pub fn new(data_dir: &Path) -> Self {
        let kinds: Vec<Box<dyn Kinds>> = vec![
            Box::new(Kind::<Clock>::new(
                "时间",
                data_dir.join("ui-preferences.json"),
                0x100,
            )),
            Box::new(Kind::<Calendar>::new(
                "日历",
                data_dir.join("calendar-preferences.json"),
                0x400,
            )),
            Box::new(Kind::<WeatherWidget>::new(
                "天气",
                data_dir.join("weather-preferences.json"),
                0x800,
            )),
            Box::new(Kind::<TodayTodoWidget>::new(
                "待办清单",
                data_dir.join("today-todo-preferences.json"),
                0x600,
            )),
            Box::new(Kind::<AlmanacWidget>::new(
                "黄历",
                data_dir.join("almanac-preferences.json"),
                0x500,
            )),
            Box::new(Kind::<PerformanceWidget>::new(
                "性能",
                data_dir.join("performance-preferences.json"),
                0x700,
            )),
            Box::new(Kind::<PomodoroWidget>::new(
                "番茄钟",
                data_dir.join("pomodoro-preferences.json"),
                0x300,
            )),
            Box::new(Kind::<CountdownWidget>::new(
                "倒数日",
                data_dir.join("countdown-preferences.json"),
                0x200,
            )),
        ];
        Self {
            board: Board::default(),
            kinds,
            editor: Editor::new(&data_dir.join("todo-data").join("local")),
        }
    }

    pub fn start(&mut self, host: &mut dyn Host) {
        for kind in &mut self.kinds {
            kind.start(host, &mut self.board);
        }
    }

    /// The dock menu's entries: each kind and whether it is on.
    pub fn marks(&self) -> Vec<(String, bool)> {
        self.kinds
            .iter()
            .map(|k| (k.label().to_owned(), k.is_on()))
            .collect()
    }

    /// The dock menu's switch for kind `index`.
    pub fn toggle(&mut self, host: &mut dyn Host, index: usize) {
        if let Some(kind) = self.kinds.get_mut(index) {
            kind.toggle(host, &mut self.board);
        }
    }

    pub fn summaries(&self) -> Vec<(String, bool, lume_widget::WidgetInfo)> {
        self.kinds
            .iter()
            .map(|k| (k.label().to_owned(), k.is_on(), k.info()))
            .collect()
    }

    pub fn create_copy(&mut self, host: &mut dyn Host, index: usize) {
        if let Some(kind) = self.kinds.get_mut(index) {
            kind.create_copy(host, &mut self.board);
        }
    }

    pub fn set_material(
        &mut self,
        host: &mut dyn Host,
        index: usize,
        material: lume_widget::WidgetMaterial,
    ) {
        if let Some(kind) = self.kinds.get_mut(index) {
            kind.set_material(host, &mut self.board, material);
        }
    }

    pub fn set_locked(&mut self, index: usize, locked: bool) {
        if let Some(kind) = self.kinds.get_mut(index) {
            kind.set_locked(locked);
        }
    }

    pub fn set_style_index(&mut self, host: &mut dyn Host, index: usize, style: usize) {
        if let Some(kind) = self.kinds.get_mut(index) {
            kind.set_style_index(host, &mut self.board, style);
        }
    }

    pub fn adjust_extra(&mut self, host: &mut dyn Host, index: usize, delta: i32) {
        if let Some(kind) = self.kinds.get_mut(index) {
            kind.adjust_extra(host, &mut self.board, delta);
        }
    }

    /// Returns `(marks_changed, open_settings_requested)`.
    pub fn event(&mut self, host: &mut dyn Host, event: &Event) -> (bool, bool) {
        let before: Vec<bool> = self.kinds.iter().map(|k| k.is_on()).collect();
        if self.editor.event(host, event) {
            self.board.data_changed();
        }
        let mut asks = Vec::new();
        let mut open_settings = false;
        for kind in &mut self.kinds {
            for r in kind.event(host, &mut self.board, event) {
                match r {
                    Request::OpenSettings => open_settings = true,
                    other => asks.push(other),
                }
            }
        }
        if let Some(Request::EditTodo { task, day, near }) = asks.pop() {
            self.editor.open(host, task, day, near);
        }
        let mut dirty = self.board.take_dirty();
        // The to-do list changed: everyone shows it again.
        if self.board.take_data_changed() {
            dirty = self.board.keys();
        }
        if !dirty.is_empty() {
            for kind in &mut self.kinds {
                kind.redraw(host, &self.board, &dirty);
            }
        }
        let marks_changed = self
            .kinds
            .iter()
            .zip(before)
            .any(|(k, was)| k.is_on() != was);
        (marks_changed, open_settings)
    }

    /// How many widgets of kind `index` are on the desktop or switched off
    /// in place (the first stays).
    #[cfg(test)]
    pub fn count(&self, index: usize) -> usize {
        self.kinds[index].count()
    }
}

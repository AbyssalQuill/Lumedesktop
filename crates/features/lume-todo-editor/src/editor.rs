//! The sheet's state and what clicks and keys do to it
//! (`TodoSheetWindow::Impl`).

use std::path::{Path, PathBuf};

use lume_calendar::Date;
use lume_field::Clipboard;
use lume_geometry::{Point, Rect, Size, Vector};
use lume_platform::time::with_clock;
use lume_platform::{
    Button, Event, Host, Key, Layer, Modifiers, PointerEvent, SurfaceId, SurfaceSpec, TimerId,
};
use lume_scene::Scene;
use lume_todo::sheet::{self, Draft, Quick, REPEATS, lead_text, leads, repeat_choice};
use lume_todo::{Color, Command, Error, Store, Subtask, new_id};

use crate::layout::{HEIGHT, Layout, Part, Shape, WIDTH};
use crate::pop::{self, Kind, Pop};
use crate::text::{self, Input};

/// Clicks above this move the sheet (its header).
const HEADER: f32 = 88.0;
const WHEEL: f32 = 48.0;
const MAX_STEPS: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Focus {
    Title,
    Days,
    Step(usize),
    StepInput,
    Notes,
}

impl Focus {
    pub(crate) fn part(self) -> Part {
        match self {
            Self::Title => Part::Title,
            Self::Days => Part::Days,
            Self::Step(i) => Part::Step(i),
            Self::StepInput => Part::StepInput,
            Self::Notes => Part::Notes,
        }
    }

    pub(crate) fn of(part: Part) -> Option<Self> {
        Some(match part {
            Part::Title => Self::Title,
            Part::Days => Self::Days,
            Part::Step(i) => Self::Step(i),
            Part::StepInput => Self::StepInput,
            Part::Notes => Self::Notes,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Step {
    pub id: String,
    pub done: bool,
    pub input: Input,
}

#[derive(Debug)]
pub(crate) struct Sheet {
    pub surface: SurfaceId,
    /// Screen DIPs.
    pub bounds: Rect,
    store: Store,
    /// The task being edited; `None` adds one.
    pub id: Option<String>,
    original: Draft,
    /// Everything but the text boxes, which hold their own text.
    pub draft: Draft,
    pub title: Input,
    pub days: Input,
    pub step_input: Input,
    pub notes: Input,
    pub steps: Vec<Step>,
    pub focus: Option<Focus>,
    pub focused: bool,
    pub caret_on: bool,
    blink: Option<TimerId>,
    pub more: bool,
    pub scroll: f32,
    pub pop: Option<(Part, Pop)>,
    pub feedback: String,
    pub today: Date,
    serial: u64,
    pub press: Option<Part>,
    selecting: bool,
    /// Where the header was grabbed, sheet coordinates.
    drag: Option<Point>,
    pub layout: Layout,
    scene: Scene,
}

/// The to-do editor: at most one sheet at a time, over the widget that
/// asked for it.
#[derive(Debug)]
pub struct Editor {
    dir: PathBuf,
    pub(crate) sheet: Option<Sheet>,
}

struct HostClipboard<'a>(&'a mut dyn Host);

impl Clipboard for HostClipboard<'_> {
    fn text(&self) -> Option<String> {
        self.0.clipboard_text()
    }
    fn set_text(&mut self, text: &str) {
        self.0.set_clipboard_text(text);
    }
}

/// The sheet's words for a refusal (`Result`).
fn refusal(e: Error) -> &'static str {
    match e {
        Error::InvalidTime => "请检查日期和时间，结束时间需晚于开始。",
        Error::LimitExceeded => "待办或子任务数量已达上限。",
        Error::InvalidTask | Error::InvalidReminder => "请填写任务名称和有效的子任务。",
        _ => "待办暂时无法保存，请稍后再试。",
    }
}

impl Editor {
    /// `dir` holds the list (`<data>/todo-data/local`).
    pub fn new(dir: &Path) -> Self {
        Self {
            dir: dir.to_owned(),
            sheet: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.sheet.is_some()
    }

    pub fn surface(&self) -> Option<SurfaceId> {
        self.sheet.as_ref().map(|s| s.surface)
    }

    /// Where `part` is on the open sheet, in its own coordinates.
    pub fn part(&self, part: Part) -> Option<Rect> {
        let s = self.sheet.as_ref()?;
        s.layout.rect(part, s.scroll)
    }

    /// Opens the sheet on `task` (`None` adds one on `day`) over `near`;
    /// an open sheet is brought forward instead.
    pub fn open(&mut self, host: &mut dyn Host, task: Option<String>, day: Date, near: Rect) {
        if let Some(s) = &self.sheet {
            host.focus(s.surface);
            return;
        }
        let now = host.epoch_millis();
        let (store, draft, today) = with_clock(host, |clock| {
            let store = Store::open(&self.dir, clock);
            let draft = match &task {
                None => Some(Draft::fresh(day)),
                Some(id) => store
                    .tasks()
                    .iter()
                    .find(|t| &t.id == id && t.deleted.is_none())
                    .map(|t| Draft::of(t, day, clock)),
            };
            (store, draft, clock.local(now).map_or(day, |l| l.date))
        });
        let Some(draft) = draft else {
            eprintln!("[lume] to-do editor: the task is gone");
            return;
        };
        if !store.writable() {
            eprintln!("[lume] to-do editor: the list can't be changed now");
            return;
        }
        let monitors = host.monitors();
        let Some(m) = monitors
            .iter()
            .find(|m| m.bounds.contains(near.center()))
            .or_else(|| monitors.iter().find(|m| m.primary))
            .or(monitors.first())
        else {
            return;
        };
        let work = m.work_area;
        let size = Size::new(WIDTH.min(work.width()), HEIGHT.min(work.height() - 32.0));
        let x = (near.center().x - size.width / 2.0).clamp(work.x(), work.right() - size.width);
        let bounds = Rect::new(
            x,
            work.y() + (work.height() - size.height) / 2.0,
            size.width,
            size.height,
        );
        let Ok(surface) = host.create_surface(SurfaceSpec {
            name: "todo-editor",
            layer: Layer::Overlay,
            bounds,
            input: true,
            accepts_drops: false,
            keyboard: true,
        }) else {
            return;
        };
        host.set_visible(surface, true);
        host.focus(surface);
        let steps = draft
            .subtasks
            .iter()
            .map(|s| Step {
                id: s.id.clone(),
                done: s.completed,
                input: Input::new(500, false, &s.title),
            })
            .collect();
        let mut sheet = Sheet {
            surface,
            bounds,
            store,
            id: task,
            title: Input::new(500, false, &draft.title),
            days: Input::new(3, false, &draft.days.to_string()),
            step_input: Input::new(500, false, ""),
            notes: Input::new(10_000, true, &draft.notes),
            steps,
            more: !draft.notes.is_empty() || !draft.subtasks.is_empty(),
            original: draft.clone(),
            draft,
            focus: Some(Focus::Title),
            focused: true,
            caret_on: true,
            blink: None,
            scroll: 0.0,
            pop: None,
            feedback: String::new(),
            today,
            serial: 0,
            press: None,
            selecting: false,
            drag: None,
            layout: Layout::default(),
            scene: Scene::new(size),
        };
        sheet.wake(host);
        sheet.present(host);
        self.sheet = Some(sheet);
    }

    pub fn close(&mut self, host: &mut dyn Host) {
        if let Some(s) = self.sheet.take() {
            if let Some(t) = s.blink {
                host.cancel_timer(t);
            }
            host.set_text_input(s.surface, None);
            host.destroy_surface(s.surface);
        }
    }

    /// Handles `event`; `true` when the list changed (others redraw).
    pub fn event(&mut self, host: &mut dyn Host, event: &Event) -> bool {
        let Some(s) = self.sheet.as_mut() else {
            return false;
        };
        let mine = |id: &SurfaceId| *id == s.surface;
        let done = match event {
            Event::Pointer {
                surface,
                position,
                event,
                modifiers,
            } if mine(surface) => s.pointer(host, *position, *event, *modifiers),
            Event::Key {
                surface,
                key,
                modifiers,
            } if mine(surface) => s.key(host, *key, *modifiers),
            Event::Text { surface, text } if mine(surface) => {
                s.type_text(host, text);
                Done::No
            }
            Event::Composition {
                surface,
                text,
                caret,
            } if mine(surface) => {
                if let Some(input) = s.input(s.focus) {
                    input.field.compose(text, *caret);
                    s.present(host);
                }
                Done::No
            }
            Event::Focus { surface, focused } if mine(surface) => {
                s.focused = *focused;
                if !focused {
                    s.pop = None;
                }
                s.wake(host);
                s.present(host);
                Done::No
            }
            Event::Timer(id) if s.blink == Some(*id) => {
                s.blink = None;
                s.caret_on = !s.caret_on;
                s.arm(host);
                s.present(host);
                Done::No
            }
            Event::Exit => Done::Close,
            _ => Done::No,
        };
        match done {
            Done::No => false,
            Done::Close => {
                self.close(host);
                false
            }
            Done::Saved => {
                self.close(host);
                true
            }
        }
    }
}

enum Done {
    No,
    Close,
    Saved,
}

impl Sheet {
    fn shape(&self) -> Shape {
        Shape {
            width: self.bounds.width(),
            height: self.bounds.height(),
            existing: self.id.is_some(),
            timed: !self.draft.all_day,
            more: self.more,
            steps: self.steps.len(),
        }
    }

    pub(crate) fn input(&mut self, focus: Option<Focus>) -> Option<&mut Input> {
        Some(match focus? {
            Focus::Title => &mut self.title,
            Focus::Days => &mut self.days,
            Focus::Step(i) => &mut self.steps.get_mut(i)?.input,
            Focus::StepInput => &mut self.step_input,
            Focus::Notes => &mut self.notes,
        })
    }

    pub(crate) fn can_save(&self) -> bool {
        !lume_todo::model::trim(self.title.field.text()).is_empty()
    }

    /// Shows the caret and restarts its blink.
    fn wake(&mut self, host: &mut dyn Host) {
        self.caret_on = true;
        self.arm(host);
    }

    fn arm(&mut self, host: &mut dyn Host) {
        if let Some(t) = self.blink.take() {
            host.cancel_timer(t);
        }
        if self.focused
            && self.focus.is_some()
            && let Some(seconds) = host.caret_blink()
        {
            self.blink = Some(host.set_timer(seconds));
        }
    }

    pub(crate) fn present(&mut self, host: &mut dyn Host) {
        self.layout = Layout::new(self.shape());
        self.scroll = self.scroll.clamp(0.0, self.layout.max_scroll());
        let size = self.bounds.size;
        let mut scene = std::mem::take(&mut self.scene);
        scene.clear(size, 1.0);
        let caret = self.paint(host, &mut scene);
        host.set_hit_region(
            self.surface,
            &[Rect::new(0.0, 0.0, size.width, size.height)],
        );
        host.present(self.surface, &scene);
        self.scene = scene;
        let ime = self.focused && self.focus.is_some() && self.pop.is_none();
        host.set_text_input(self.surface, caret.filter(|_| ime));
    }

    /// Scrolls the body so `part` shows.
    fn reveal(&mut self, part: Part) {
        let Some((_, r)) = self.layout.body.iter().find(|(p, _)| *p == part) else {
            return;
        };
        let h = self.layout.viewport.height();
        if r.y() < self.scroll {
            self.scroll = r.y();
        } else if r.bottom() > self.scroll + h {
            self.scroll = r.bottom() - h;
        }
    }

    fn set_focus(&mut self, host: &mut dyn Host, focus: Option<Focus>) {
        self.focus = focus;
        self.layout = Layout::new(self.shape());
        if let Some(f) = focus {
            self.reveal(f.part());
        }
        self.wake(host);
    }

    /// The boxes Tab goes through, in order.
    fn tab_order(&self) -> Vec<Focus> {
        let mut v = vec![Focus::Title, Focus::Days];
        if self.more {
            v.extend((0..self.steps.len()).map(Focus::Step));
            v.extend([Focus::StepInput, Focus::Notes]);
        }
        v
    }

    fn pointer(
        &mut self,
        host: &mut dyn Host,
        at: Point,
        event: PointerEvent,
        m: Modifiers,
    ) -> Done {
        match event {
            PointerEvent::Down(Button::Primary) => {
                if let Some((part, pop)) = &mut self.pop {
                    let part = *part;
                    let outcome = pop.click(at);
                    self.chose(host, part, outcome);
                    self.present(host);
                    return Done::No;
                }
                let hit = self.layout.hit(at, self.scroll);
                match hit {
                    None if at.y < HEADER => self.drag = Some(at),
                    Some(p) if p.is_input() => {
                        self.set_focus(host, Focus::of(p));
                        self.place(host, p, at, m.shift);
                        self.selecting = true;
                    }
                    other => self.press = other,
                }
                self.present(host);
                Done::No
            }
            PointerEvent::Move => {
                if let Some(grab) = self.drag {
                    self.bounds = self
                        .bounds
                        .translate(Vector::new(at.x - grab.x, at.y - grab.y));
                    host.set_bounds(self.surface, self.bounds);
                } else if self.selecting {
                    if let Some(f) = self.focus {
                        self.place(host, f.part(), at, true);
                        self.present(host);
                    }
                } else if let Some((_, pop)) = &mut self.pop
                    && pop.hover(at)
                {
                    self.present(host);
                }
                Done::No
            }
            PointerEvent::Up(Button::Primary) => {
                self.drag = None;
                self.selecting = false;
                let pressed = self.press.take();
                let done = match pressed {
                    Some(p) if self.layout.hit(at, self.scroll) == Some(p) => self.action(host, p),
                    _ => Done::No,
                };
                if matches!(done, Done::No) && pressed.is_some() {
                    self.present(host);
                }
                done
            }
            PointerEvent::Cancel => {
                self.drag = None;
                self.selecting = false;
                self.press = None;
                self.present(host);
                Done::No
            }
            PointerEvent::Scroll { dy, .. } if self.pop.is_none() => {
                self.scroll = (self.scroll - dy * WHEEL).clamp(0.0, self.layout.max_scroll());
                self.present(host);
                Done::No
            }
            _ => Done::No,
        }
    }

    /// Puts the caret of the box `part` at `at`.
    fn place(&mut self, host: &dyn Host, part: Part, at: Point, extend: bool) {
        let Some(frame) = self.layout.rect(part, self.scroll) else {
            return;
        };
        let r = part.text_rect(frame);
        let size = if part == Part::Title { 16.0 } else { 13.0 };
        let Some(input) = self.input(Focus::of(part)) else {
            return;
        };
        let i = if part == Part::Notes {
            text::index_in_lines(host, input, r, size, at)
        } else {
            text::index_in_line(host, input, r, size, part == Part::Days, at)
        };
        input.field.place(i, extend);
    }

    fn key(&mut self, host: &mut dyn Host, key: Key, m: Modifiers) -> Done {
        if let Some((part, pop)) = &mut self.pop {
            let part = *part;
            let outcome = pop.key(key);
            if outcome != pop::Outcome::Nothing {
                self.chose(host, part, outcome);
                self.present(host);
            }
            return Done::No;
        }
        match key {
            Key::Escape => return Done::Close,
            Key::Enter if m.ctrl => return self.submit(host),
            Key::Enter if self.focus == Some(Focus::Title) => return self.submit(host),
            Key::Enter if self.focus == Some(Focus::StepInput) => {
                self.new_step(host);
                self.present(host);
                return Done::No;
            }
            Key::Tab => {
                let order = self.tab_order();
                let n = order.len();
                let at = self.focus.and_then(|f| order.iter().position(|&o| o == f));
                let next = match at {
                    None => 0,
                    Some(i) if m.shift => (i + n - 1) % n,
                    Some(i) => (i + 1) % n,
                };
                self.set_focus(host, Some(order[next]));
                if let Some(input) = self.input(self.focus) {
                    input.field.select_all();
                }
            }
            _ => {
                let focus = self.focus;
                let Some(input) = self.input(focus) else {
                    return Done::No;
                };
                let mut field = input.field.clone();
                let outcome = field.key(key, m, &mut HostClipboard(host));
                if !outcome.handled {
                    return Done::No;
                }
                if let Some(input) = self.input(focus) {
                    input.field = field;
                }
                if focus == Some(Focus::Days) && outcome.changed {
                    self.read_days();
                }
                self.wake(host);
            }
        }
        self.present(host);
        Done::No
    }

    fn type_text(&mut self, host: &mut dyn Host, text: &str) {
        let focus = self.focus;
        let digits = focus == Some(Focus::Days);
        let Some(input) = self.input(focus) else {
            return;
        };
        let text: String = if digits {
            text.chars().filter(char::is_ascii_digit).collect()
        } else {
            text.to_owned()
        };
        input.field.insert(&text);
        if digits {
            self.read_days();
        }
        self.wake(host);
        self.present(host);
    }

    /// The duration box's number, when it is one.
    fn read_days(&mut self) -> bool {
        match self.days.field.text().parse::<i32>() {
            Ok(n) if (1..=366).contains(&n) => {
                self.draft.days = n;
                true
            }
            _ => false,
        }
    }

    fn set_days(&mut self, n: i32) {
        self.draft.days = n.clamp(1, 366);
        self.days.field.set_text(&self.draft.days.to_string());
    }

    fn open_pop(&mut self, part: Part) {
        if self.pop.as_ref().is_some_and(|(p, _)| *p == part) {
            self.pop = None;
            return;
        }
        let Some(trigger) = self.layout.rect(part, self.scroll) else {
            return;
        };
        let d = &self.draft;
        let kind = match part {
            Part::Date => Kind::Date {
                year: d.date.year,
                month: d.date.month,
                value: d.date,
                today: self.today,
            },
            Part::Start => Kind::Time { value: d.start },
            Part::End => Kind::Time { value: d.end },
            Part::Reminder => {
                let options = leads(self.original.lead);
                let chosen = options.iter().position(|&l| l == d.lead).unwrap_or(0);
                Kind::Choice {
                    options: options.into_iter().map(lead_text).collect(),
                    chosen,
                }
            }
            Part::Repeat => Kind::Choice {
                options: REPEATS
                    .iter()
                    .map(|&r| repeat_choice(r).to_owned())
                    .collect(),
                chosen: REPEATS.iter().position(|&r| r == d.repeat).unwrap_or(0),
            },
            _ => return,
        };
        self.pop = Some((part, Pop::new(kind, trigger, self.bounds.size)));
    }

    fn chose(&mut self, host: &mut dyn Host, part: Part, outcome: pop::Outcome) {
        use pop::Outcome as O;
        let close = match outcome {
            O::Changed | O::Nothing => false,
            O::Closed => true,
            O::Date(date) => {
                self.draft.date = date;
                true
            }
            O::Time(h, m) => {
                if part == Part::Start {
                    self.draft.start = (h, m);
                } else {
                    self.draft.end = (h, m);
                }
                true
            }
            O::Choice(i) => {
                if part == Part::Reminder {
                    if let Some(&l) = leads(self.original.lead).get(i) {
                        self.draft.lead = l;
                    }
                } else if let Some(&r) = REPEATS.get(i) {
                    self.draft.repeat = r;
                }
                true
            }
        };
        if close {
            self.pop = None;
            self.wake(host);
        }
    }

    fn action(&mut self, host: &mut dyn Host, part: Part) -> Done {
        match part {
            Part::Close | Part::Cancel => return Done::Close,
            Part::Save => return self.submit(host),
            Part::Delete => return self.delete(host),
            Part::Pending | Part::Complete => self.draft.completed = part == Part::Complete,
            Part::Swatch(i) => self.draft.color = Color::ALL[i.min(5)],
            Part::AllDay | Part::Timed => self.draft.all_day = part == Part::AllDay,
            Part::Date | Part::Start | Part::End | Part::Reminder | Part::Repeat => {
                self.open_pop(part);
            }
            Part::Less | Part::More => {
                let n = if self.read_days() { self.draft.days } else { 1 };
                self.set_days(n + if part == Part::More { 1 } else { -1 });
            }
            Part::Quick(i) => {
                if let Some(d) = Quick::ALL.get(i).and_then(|q| q.date(self.today)) {
                    self.draft.date = d;
                }
            }
            Part::Expand => {
                self.more = !self.more;
                if self.more {
                    self.set_focus(host, Some(Focus::StepInput));
                } else if matches!(
                    self.focus,
                    Some(Focus::Step(_) | Focus::StepInput | Focus::Notes)
                ) {
                    self.set_focus(host, None);
                }
            }
            Part::StepCheck(i) => {
                if let Some(s) = self.steps.get_mut(i) {
                    s.done = !s.done;
                }
            }
            Part::StepRemove(i) => {
                if i < self.steps.len() {
                    self.steps.remove(i);
                    self.set_focus(host, Some(Focus::StepInput));
                }
            }
            Part::AddStep => self.new_step(host),
            Part::Title | Part::Days | Part::Step(_) | Part::StepInput | Part::Notes => {}
        }
        self.present(host);
        Done::No
    }

    fn new_step(&mut self, host: &mut dyn Host) {
        let title = lume_todo::model::trim(self.step_input.field.text());
        if title.is_empty() {
            return;
        }
        if self.steps.len() >= MAX_STEPS {
            self.feedback = refusal(Error::LimitExceeded).into();
            return;
        }
        self.serial += 1;
        self.steps.push(Step {
            id: sheet::step_id(host.epoch_millis(), self.serial),
            done: false,
            input: Input::new(500, false, &title),
        });
        self.step_input.field.clear();
        self.set_focus(host, Some(Focus::StepInput));
    }

    /// The draft with the text boxes read in.
    fn read(&mut self) -> Option<Draft> {
        if !self.read_days() {
            return None;
        }
        let mut d = self.draft.clone();
        self.title.field.text().clone_into(&mut d.title);
        self.notes.field.text().clone_into(&mut d.notes);
        d.subtasks = self
            .steps
            .iter()
            .map(|s| Subtask {
                id: s.id.clone(),
                title: s.input.field.text().to_owned(),
                completed: s.done,
            })
            .collect();
        Some(d)
    }

    fn submit(&mut self, host: &mut dyn Host) -> Done {
        if !self.can_save() {
            return Done::No;
        }
        self.new_step(host);
        let Some(draft) = self.read() else {
            self.feedback = refusal(Error::InvalidTime).into();
            self.present(host);
            return Done::No;
        };
        let now = host.epoch_millis();
        let id = self.id.clone();
        let original = &self.original;
        let store = &mut self.store;
        let result = with_clock(host, |clock| {
            let commands = draft.commands(original, id.as_deref(), clock)?;
            let mut changed = false;
            for c in &commands {
                changed |= store.dispatch(c, now, clock, &mut new_id)?;
            }
            Ok::<_, Error>(changed)
        });
        match result {
            Ok(true) => Done::Saved,
            Ok(false) => Done::Close,
            Err(e) => {
                self.feedback = refusal(e).into();
                self.present(host);
                Done::No
            }
        }
    }

    fn delete(&mut self, host: &mut dyn Host) -> Done {
        let Some(id) = self.id.clone() else {
            return Done::No;
        };
        let now = host.epoch_millis();
        let store = &mut self.store;
        let result = with_clock(host, |clock| {
            store.dispatch(&Command::Delete(id), now, clock, &mut new_id)
        });
        match result {
            Ok(_) => Done::Saved,
            Err(e) => {
                self.feedback = refusal(e).into();
                self.present(host);
                Done::No
            }
        }
    }
}

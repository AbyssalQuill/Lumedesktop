//! Where everything on the sheet goes (`TodoSheetWindow::Layout`). Chrome
//! parts are in sheet coordinates; body parts in content coordinates,
//! which scroll inside [`Layout::viewport`].

use lume_geometry::{Point, Rect};

/// The sheet's design size; it shrinks to fit the work area.
pub const WIDTH: f32 = 560.0;
pub const HEIGHT: f32 = 820.0;
const PAD: f32 = 24.0;
const BODY_TOP: f32 = 103.0;
pub const NOTES_HEIGHT: f32 = 100.0;

/// Something on the sheet that takes a click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Close,
    Delete,
    Cancel,
    Save,
    Title,
    Pending,
    Complete,
    Swatch(usize),
    AllDay,
    Timed,
    Date,
    Less,
    Days,
    More,
    Quick(usize),
    Start,
    End,
    Reminder,
    Repeat,
    Expand,
    StepCheck(usize),
    Step(usize),
    StepRemove(usize),
    StepInput,
    AddStep,
    Notes,
}

impl Part {
    /// A text box (drawn as a frame with a field in it).
    pub fn is_input(self) -> bool {
        matches!(
            self,
            Self::Title | Self::Days | Self::Step(_) | Self::StepInput | Self::Notes
        )
    }

    /// The field's box inside its frame.
    pub fn text_rect(self, frame: Rect) -> Rect {
        let (x, y) = match self {
            Self::Title => (16.0, 10.0),
            Self::Days => (2.0, 0.0),
            _ => (12.0, 8.0),
        };
        Rect::new(
            frame.x() + x,
            frame.y() + y,
            (frame.width() - 2.0 * x).max(0.0),
            (frame.height() - 2.0 * y).max(0.0),
        )
    }
}

/// What the layout depends on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    pub width: f32,
    pub height: f32,
    pub existing: bool,
    pub timed: bool,
    pub more: bool,
    pub steps: usize,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Layout {
    pub width: f32,
    pub height: f32,
    pub inner: f32,
    /// Where the body shows, sheet coordinates.
    pub viewport: Rect,
    /// The body's full height.
    pub content: f32,
    pub chrome: Vec<(Part, Rect)>,
    pub body: Vec<(Part, Rect)>,
    /// Section labels, content coordinates.
    pub labels: Vec<(&'static str, Rect)>,
    pub status: Option<Rect>,
    pub schedule: Rect,
    pub duration: Rect,
    pub hint: Rect,
    /// The dashed line over "more options", content y.
    pub more_line: f32,
    /// Where the colour's name goes, beside its label.
    pub color_name: Rect,
}

impl Layout {
    pub fn new(s: Shape) -> Self {
        let (width, height) = (s.width, s.height);
        let inner = (width - 2.0 * PAD).max(160.0);
        let half = (inner - 14.0) / 2.0;
        let viewport = Rect::new(PAD, BODY_TOP, inner, (height - 196.0).max(40.0));
        let mut l = Self {
            width,
            height,
            inner,
            viewport,
            ..Self::default()
        };
        let save = if s.existing { 118.0 } else { 144.0 };
        let foot = height - 58.0;
        l.chrome
            .push((Part::Close, Rect::new(width - 52.0, 22.0, 28.0, 28.0)));
        if s.existing {
            l.chrome
                .push((Part::Delete, Rect::new(PAD, foot, 64.0, 40.0)));
        }
        l.chrome.push((
            Part::Cancel,
            Rect::new(width - 94.0 - save, foot, 62.0, 40.0),
        ));
        l.chrome
            .push((Part::Save, Rect::new(width - PAD - save, foot, save, 40.0)));

        let mut y = 0.0;
        let mut put = |part, r| l.body.push((part, r));
        put(Part::Title, Rect::new(0.0, y, inner, 52.0));
        y += 68.0;
        let color_left = if s.existing { half + 14.0 } else { 0.0 };
        let mut labels = Vec::new();
        if s.existing {
            labels.push(("状态", Rect::new(0.0, y, half, 16.0)));
            l.status = Some(Rect::new(0.0, y + 24.0, half, 42.0));
            let w = (half - 8.0) / 2.0;
            put(Part::Pending, Rect::new(4.0, y + 28.0, w, 34.0));
            put(Part::Complete, Rect::new(half / 2.0, y + 28.0, w, 34.0));
        }
        labels.push(("颜色标签", Rect::new(color_left, y, half, 16.0)));
        l.color_name = Rect::new(color_left + 56.0, y, 64.0, 16.0);
        y += 24.0;
        for i in 0..6 {
            put(
                Part::Swatch(i),
                Rect::new(color_left + i as f32 * 36.0, y, 36.0, 42.0),
            );
        }
        y += 58.0;
        labels.push(("排期", Rect::new(0.0, y, inner, 16.0)));
        y += 24.0;
        l.schedule = Rect::new(0.0, y, inner, 42.0);
        let w = (inner - 8.0) / 2.0;
        put(Part::AllDay, Rect::new(4.0, y + 4.0, w, 34.0));
        put(Part::Timed, Rect::new(inner / 2.0, y + 4.0, w, 34.0));
        y += 58.0;
        labels.push(("日期", Rect::new(0.0, y, half, 16.0)));
        labels.push(("持续天数", Rect::new(half + 14.0, y, half, 16.0)));
        y += 24.0;
        put(Part::Date, Rect::new(0.0, y, half, 42.0));
        l.duration = Rect::new(half + 14.0, y, half, 42.0);
        put(Part::Less, Rect::new(half + 16.0, y + 4.0, 34.0, 34.0));
        put(
            Part::Days,
            Rect::new(half + 54.0, y + 8.0, (half - 116.0).max(30.0), 26.0),
        );
        put(Part::More, Rect::new(inner - 36.0, y + 4.0, 34.0, 34.0));
        y += 54.0;
        let mut x = 0.0;
        for (i, w) in [54.0, 54.0, 66.0, 66.0].into_iter().enumerate() {
            put(Part::Quick(i), Rect::new(x, y, w, 30.0));
            x += w + 8.0;
        }
        y += 42.0;
        if s.timed {
            labels.push(("开始", Rect::new(0.0, y, half, 16.0)));
            labels.push(("结束", Rect::new(half + 14.0, y, half, 16.0)));
            y += 24.0;
            put(Part::Start, Rect::new(0.0, y, half, 42.0));
            put(Part::End, Rect::new(half + 14.0, y, half, 42.0));
            y += 58.0;
        }
        l.hint = Rect::new(0.0, y, inner, 34.0);
        y += 50.0;
        labels.push(("提醒", Rect::new(0.0, y, half, 16.0)));
        labels.push(("重复", Rect::new(half + 14.0, y, half, 16.0)));
        y += 24.0;
        put(Part::Reminder, Rect::new(0.0, y, half, 42.0));
        put(Part::Repeat, Rect::new(half + 14.0, y, half, 42.0));
        y += 58.0;
        l.more_line = y;
        put(Part::Expand, Rect::new(-8.0, y + 15.0, inner + 16.0, 36.0));
        y += 65.0;
        if s.more {
            labels.push(("子任务", Rect::new(0.0, y, inner, 16.0)));
            y += 24.0;
            for i in 0..s.steps {
                put(Part::StepCheck(i), Rect::new(0.0, y, 28.0, 34.0));
                put(Part::Step(i), Rect::new(36.0, y, inner - 72.0, 34.0));
                put(Part::StepRemove(i), Rect::new(inner - 28.0, y, 28.0, 34.0));
                y += 42.0;
            }
            put(Part::StepInput, Rect::new(0.0, y, inner - 76.0, 42.0));
            put(Part::AddStep, Rect::new(inner - 68.0, y, 68.0, 42.0));
            y += 58.0;
            labels.push(("备注", Rect::new(0.0, y, inner, 16.0)));
            y += 24.0;
            put(Part::Notes, Rect::new(0.0, y, inner, NOTES_HEIGHT));
            y += NOTES_HEIGHT + 16.0;
        }
        l.labels = labels;
        l.content = y;
        l
    }

    /// The furthest the body scrolls.
    pub fn max_scroll(&self) -> f32 {
        (self.content - self.viewport.height()).max(0.0)
    }

    /// A body rect in sheet coordinates at `scroll`.
    pub fn to_sheet(&self, r: Rect, scroll: f32) -> Rect {
        Rect::new(
            r.x() + self.viewport.x(),
            r.y() + self.viewport.y() - scroll,
            r.width(),
            r.height(),
        )
    }

    /// Where `part` is on the sheet at `scroll`.
    pub fn rect(&self, part: Part, scroll: f32) -> Option<Rect> {
        self.chrome
            .iter()
            .find(|(p, _)| *p == part)
            .map(|(_, r)| *r)
            .or_else(|| {
                self.body
                    .iter()
                    .find(|(p, _)| *p == part)
                    .map(|(_, r)| self.to_sheet(*r, scroll))
            })
    }

    /// What is under `at` (sheet coordinates) at `scroll`.
    pub fn hit(&self, at: Point, scroll: f32) -> Option<Part> {
        if let Some((p, _)) = self.chrome.iter().find(|(_, r)| r.contains(at)) {
            return Some(*p);
        }
        if !self.viewport.contains(at) {
            return None;
        }
        self.body
            .iter()
            .find(|(_, r)| self.to_sheet(*r, scroll).contains(at))
            .map(|(p, _)| *p)
    }
}

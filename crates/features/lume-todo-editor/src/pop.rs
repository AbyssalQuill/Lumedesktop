//! The small cards that open under a selector (`CalendarTodoPicker`): a
//! month to pick the date from, hours and minutes for a time, or a list
//! of choices. They are drawn on the sheet itself.

use lume_calendar::{Date, DayCell, date};
use lume_geometry::{Insets, Point, Rect, Size, Vector};
use lume_scene::{Align, Color, Op, Scene};

use crate::paint::{self, ACCENT, BORDER, DIM, FAINT, TEXT};

const CARD: Color = Color::rgb(0x23, 0x23, 0x28);
const HOVER: Color = Color::rgb(0x2e, 0x2e, 0x34);
const WEEK: [&str; 7] = ["一", "二", "三", "四", "五", "六", "日"];
const ROW: f32 = 36.0;

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// The month shown, and the day chosen.
    Date {
        year: i32,
        month: i32,
        value: Date,
        today: Date,
    },
    /// Hour and minute.
    Time { value: (i32, i32) },
    /// The options and which is chosen.
    Choice { options: Vec<String>, chosen: usize },
}

/// What a click or key in a card did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Still open, drawn again.
    Changed,
    /// Chose this and closed.
    Date(Date),
    Time(i32, i32),
    Choice(usize),
    /// Closed without a change.
    Closed,
    Nothing,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pop {
    pub kind: Kind,
    /// Sheet coordinates.
    pub rect: Rect,
    pub hover: Option<usize>,
}

impl Pop {
    /// Opens under `trigger` (above when there is no room), inside a
    /// sheet of `sheet` size.
    pub fn new(kind: Kind, trigger: Rect, sheet: Size) -> Self {
        let size = match &kind {
            Kind::Date { .. } => Size::new(304.0, 322.0),
            Kind::Time { .. } => Size::new(304.0, 248.0),
            Kind::Choice { options, .. } => Size::new(
                trigger.width().max(180.0),
                12.0 + options.len() as f32 * ROW,
            ),
        };
        let below = trigger.bottom() + 6.0;
        let y = if below + size.height <= sheet.height - 8.0 {
            below
        } else {
            (trigger.y() - 6.0 - size.height).max(8.0)
        };
        let x = trigger
            .x()
            .clamp(8.0, (sheet.width - 8.0 - size.width).max(8.0));
        Self {
            kind,
            rect: Rect::new(x, y, size.width, size.height),
            hover: None,
        }
    }

    fn local(&self, at: Point) -> Point {
        Point::new(at.x - self.rect.x(), at.y - self.rect.y())
    }

    fn cells(year: i32, month: i32, today: Date) -> [DayCell; 42] {
        date::month_grid(year, month, today, 1)
    }

    /// Card-relative rects of the targets, in a fixed order per kind.
    fn targets(&self) -> Vec<Rect> {
        match &self.kind {
            Kind::Date { .. } => {
                let mut v = vec![
                    Rect::new(12.0, 12.0, 28.0, 28.0),
                    Rect::new(264.0, 12.0, 28.0, 28.0),
                    Rect::new(236.0, 284.0, 56.0, 28.0),
                ];
                for i in 0..42 {
                    v.push(Rect::new(
                        12.0 + (i % 7) as f32 * 40.0,
                        72.0 + (i / 7) as f32 * 34.0,
                        40.0,
                        34.0,
                    ));
                }
                v
            }
            Kind::Time { .. } => {
                let mut v = Vec::new();
                for i in 0..24 {
                    v.push(Rect::new(
                        12.0 + (i % 6) as f32 * 46.67,
                        34.0 + (i / 6) as f32 * 30.0,
                        46.67,
                        30.0,
                    ));
                }
                for i in 0..12 {
                    v.push(Rect::new(
                        12.0 + (i % 6) as f32 * 46.67,
                        176.0 + (i / 6) as f32 * 30.0,
                        46.67,
                        30.0,
                    ));
                }
                v
            }
            Kind::Choice { options, .. } => (0..options.len())
                .map(|i| Rect::new(6.0, 6.0 + i as f32 * ROW, self.rect.width() - 12.0, ROW))
                .collect(),
        }
    }

    fn target(&self, at: Point) -> Option<usize> {
        let p = self.local(at);
        self.targets().iter().position(|r| r.contains(p))
    }

    /// The pointer moved; `true` to draw again.
    pub fn hover(&mut self, at: Point) -> bool {
        let h = self.rect.contains(at).then(|| self.target(at)).flatten();
        std::mem::replace(&mut self.hover, h) != h
    }

    pub fn click(&mut self, at: Point) -> Outcome {
        if !self.rect.contains(at) {
            return Outcome::Closed;
        }
        let Some(i) = self.target(at) else {
            return Outcome::Nothing;
        };
        match &mut self.kind {
            Kind::Date {
                year, month, today, ..
            } => match i {
                0 | 1 => {
                    let m = *year * 12 + *month - 1 + if i == 0 { -1 } else { 1 };
                    (*year, *month) = (m.div_euclid(12), m.rem_euclid(12) + 1);
                    Outcome::Changed
                }
                2 => Outcome::Date(*today),
                _ => {
                    let cell = Self::cells(*year, *month, *today)[i - 3];
                    if cell.selectable {
                        Outcome::Date(cell.date)
                    } else {
                        Outcome::Nothing
                    }
                }
            },
            Kind::Time { value } => {
                if i < 24 {
                    value.0 = i as i32;
                    Outcome::Changed
                } else {
                    Outcome::Time(value.0, (i as i32 - 24) * 5)
                }
            }
            Kind::Choice { .. } => Outcome::Choice(i),
        }
    }

    pub fn key(&mut self, key: lume_platform::Key) -> Outcome {
        use lume_platform::Key;
        match (&mut self.kind, key) {
            (_, Key::Escape) => Outcome::Closed,
            (Kind::Date { value, .. }, Key::Enter) => Outcome::Date(*value),
            (
                Kind::Date {
                    year, month, value, ..
                },
                k,
            ) => {
                let step = match k {
                    Key::Left => -1,
                    Key::Right => 1,
                    Key::Up => -7,
                    Key::Down => 7,
                    Key::PageUp => -(date::days_in_month(*year, *month)),
                    Key::PageDown => date::days_in_month(value.year, value.month),
                    _ => return Outcome::Nothing,
                };
                if let Some(d) = value.add_days(step) {
                    *value = d;
                    (*year, *month) = (d.year, d.month);
                }
                Outcome::Changed
            }
            (Kind::Time { value }, Key::Enter) => Outcome::Time(value.0, value.1),
            (Kind::Time { value }, Key::Up | Key::Down) => {
                let m =
                    (value.0 * 60 + value.1 + if key == Key::Up { -5 } else { 5 }).rem_euclid(1440);
                *value = (m / 60, m % 60);
                Outcome::Changed
            }
            (Kind::Choice { chosen, .. }, Key::Enter) => Outcome::Choice(*chosen),
            (Kind::Choice { options, chosen }, Key::Up | Key::Down) => {
                let n = options.len();
                *chosen = (*chosen + if key == Key::Up { n - 1 } else { 1 }) % n;
                Outcome::Changed
            }
            _ => Outcome::Nothing,
        }
    }

    pub fn draw(&self, scene: &mut Scene) {
        let r = self.rect;
        scene.push(Op::Shadow {
            rect: r,
            radius: 12.0,
            blur: 18.0,
            offset: Vector::new(0.0, 6.0),
            color: Color::BLACK.with_alpha(0.45),
        });
        scene.push(Op::RoundedRect {
            rect: r,
            radius: 12.0,
            fill: CARD,
        });
        scene.push(Op::Stroke {
            rect: r,
            radius: 12.0,
            width: 1.0,
            color: BORDER,
            dashed: false,
        });
        let at = |t: Rect| t.translate(Vector::new(r.x(), r.y()));
        let targets = self.targets();
        let hover = |i: usize, scene: &mut Scene, radius: f32| {
            if self.hover == Some(i) {
                scene.push(Op::RoundedRect {
                    rect: at(targets[i]).inset(Insets::uniform(2.0)),
                    radius,
                    fill: HOVER,
                });
            }
        };
        match &self.kind {
            Kind::Date {
                year,
                month,
                value,
                today,
            } => {
                for i in 0..3 {
                    hover(i, scene, 8.0);
                }
                paint::text(scene, "‹", at(targets[0]), 18.0, DIM, 400, Align::Center);
                paint::text(scene, "›", at(targets[1]), 18.0, DIM, 400, Align::Center);
                paint::text(
                    scene,
                    &format!("{year}年{month}月"),
                    Rect::new(r.x() + 40.0, r.y() + 12.0, 224.0, 28.0),
                    14.0,
                    TEXT,
                    600,
                    Align::Center,
                );
                for (i, w) in WEEK.iter().enumerate() {
                    let c = Rect::new(r.x() + 12.0 + i as f32 * 40.0, r.y() + 48.0, 40.0, 20.0);
                    paint::text(scene, w, c, 11.0, FAINT, 400, Align::Center);
                }
                for (i, cell) in Self::cells(*year, *month, *today).iter().enumerate() {
                    let t = at(targets[i + 3]);
                    let chosen = cell.date == *value;
                    if chosen {
                        scene.push(Op::RoundedRect {
                            rect: Rect::from_center(t.center(), Size::new(32.0, 28.0)),
                            radius: 9.0,
                            fill: ACCENT,
                        });
                    } else {
                        hover(i + 3, scene, 9.0);
                    }
                    let color = if chosen {
                        Color::WHITE
                    } else if cell.date == *today {
                        ACCENT
                    } else if cell.current_month {
                        TEXT
                    } else {
                        FAINT
                    };
                    paint::text(
                        scene,
                        &cell.date.day.to_string(),
                        t,
                        13.0,
                        color,
                        400,
                        Align::Center,
                    );
                }
                paint::text(
                    scene,
                    "今天",
                    at(targets[2]),
                    12.0,
                    ACCENT,
                    600,
                    Align::Center,
                );
            }
            Kind::Time { value } => {
                paint::text(
                    scene,
                    "小时",
                    Rect::new(r.x() + 14.0, r.y() + 10.0, 120.0, 20.0),
                    12.0,
                    DIM,
                    600,
                    Align::Start,
                );
                paint::text(
                    scene,
                    "分钟",
                    Rect::new(r.x() + 14.0, r.y() + 152.0, 120.0, 20.0),
                    12.0,
                    DIM,
                    600,
                    Align::Start,
                );
                for (i, t) in targets.iter().enumerate() {
                    let (label, chosen) = if i < 24 {
                        (format!("{i:02}"), value.0 == i as i32)
                    } else {
                        let m = (i as i32 - 24) * 5;
                        (format!("{m:02}"), value.1 == m)
                    };
                    let t = at(*t);
                    if chosen {
                        scene.push(Op::RoundedRect {
                            rect: t.inset(Insets::uniform(2.0)),
                            radius: 8.0,
                            fill: ACCENT,
                        });
                    } else {
                        hover(i, scene, 8.0);
                    }
                    let color = if chosen { Color::WHITE } else { TEXT };
                    paint::text(scene, &label, t, 13.0, color, 400, Align::Center);
                }
            }
            Kind::Choice { options, chosen } => {
                for (i, o) in options.iter().enumerate() {
                    hover(i, scene, 8.0);
                    let t = at(targets[i]);
                    let on = i == *chosen;
                    let row = Rect::new(t.x() + 12.0, t.y(), t.width() - 44.0, t.height());
                    paint::text(
                        scene,
                        o,
                        row,
                        13.0,
                        if on { ACCENT } else { TEXT },
                        400,
                        Align::Start,
                    );
                    if on {
                        paint::icon(
                            scene,
                            "check",
                            Rect::new(t.right() - 28.0, t.center().y - 8.0, 16.0, 16.0),
                            ACCENT,
                        );
                    }
                }
            }
        }
    }
}

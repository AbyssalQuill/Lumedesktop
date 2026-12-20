//! The month picker (`calendar_month_picker.cpp`): a year with ‹ ›, the
//! twelve months and 回到本月. Its own popup, so on a strip it can reach
//! below the calendar. The year can be typed.

use lume_calendar::Date;
use lume_geometry::{Point, Rect, Size};
use lume_platform::{Host, Key, Modifiers};
use lume_scene::{Align, Color, Scene};
use lume_widget::WidgetMaterial;

use crate::paint::{MEDIUM, NORMAL, Paint, SEMI};
use crate::prefs::Look;

/// What a picker's part is: ‹ 0, the year 1, › 2, the months 3–14,
/// 回到本月 15.
pub type Part = usize;
const YEAR: Part = 1;
const TODAY: Part = 15;

/// What a key or click asks of the calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Nothing,
    Redraw,
    /// Show this month; the picker closed.
    Chosen {
        year: i32,
        month: i32,
    },
    /// Closed without a choice.
    Closed,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Picker {
    pub year: i32,
    pub month: i32,
    pub focus: Part,
    /// The year being typed, with its caret; `None` when not typing.
    draft: Option<(String, usize)>,
    select_all: bool,
    /// The month shown when it opened, and today.
    shown: Date,
    today: Date,
    pub size: Size,
}

struct Metrics {
    p: f32,
    gap: f32,
    mg: f32,
    mh: f32,
}

impl Picker {
    pub fn new(shown: Date, today: Date, size: Size) -> Self {
        Self {
            year: shown.year,
            month: shown.month,
            focus: shown.month as usize + 2,
            draft: None,
            select_all: false,
            shown,
            today,
            size,
        }
    }

    fn metrics(&self) -> Metrics {
        let compact = self.size.height <= 203.0;
        let pick = |a: f32, b: f32| if compact { a } else { b };
        Metrics {
            p: pick(11.0, 15.0),
            gap: pick(8.0, 12.0),
            mg: pick(4.0, 6.0),
            mh: pick(30.0, 32.0),
        }
    }

    fn month_rect(&self, m: &Metrics, i: usize) -> Rect {
        let cw = (self.size.width - 2.0 * m.p - 3.0 * m.mg) / 4.0;
        let top = m.p + 30.0 + m.gap;
        Rect::new(
            m.p + (i % 4) as f32 * (cw + m.mg),
            top + (i / 4) as f32 * (m.mh + m.mg),
            cw,
            m.mh,
        )
    }

    fn footer(m: &Metrics) -> f32 {
        m.p + 30.0 + m.gap + 3.0 * m.mh + 2.0 * m.mg + m.gap
    }

    fn today_rect(&self, m: &Metrics) -> Rect {
        let lift = if self.size.height <= 203.0 { 8.0 } else { 10.0 };
        Rect::new(
            (self.size.width - 96.0) / 2.0,
            Self::footer(m) + lift,
            96.0,
            28.0,
        )
    }

    pub fn hit(&self, at: Point) -> Option<Part> {
        let m = self.metrics();
        let w = self.size.width;
        if Rect::new(m.p, m.p, 30.0, 30.0).contains(at) {
            return Some(0);
        }
        if Rect::new(w - m.p - 30.0, m.p, 30.0, 30.0).contains(at) {
            return Some(2);
        }
        if Rect::new(m.p + 40.0, m.p, w - 2.0 * m.p - 80.0, 30.0).contains(at) {
            return Some(YEAR);
        }
        (0..12)
            .find(|&i| self.month_rect(&m, i).contains(at))
            .map(|i| i + 3)
            .or_else(|| self.today_rect(&m).contains(at).then_some(TODAY))
    }

    fn step_year(&mut self, by: i32) {
        self.read_year();
        self.year = (self.year + by).clamp(1, 9999);
    }

    fn read_year(&mut self) {
        if let Some((draft, _)) = self.draft.take() {
            if let Ok(year) = draft.parse::<i32>() {
                if draft.len() <= 4 && (1..=9999).contains(&year) {
                    self.year = year;
                }
            }
        }
        self.select_all = false;
    }

    fn edit_year(&mut self) -> &mut (String, usize) {
        let year = self.year.to_string();
        self.draft.get_or_insert_with(|| {
            let caret = year.len();
            (year, caret)
        })
    }

    fn choose(&mut self) -> Outcome {
        self.read_year();
        Outcome::Chosen {
            year: self.year,
            month: self.month,
        }
    }

    pub fn click(&mut self, at: Point) -> Outcome {
        let Some(part) = self.hit(at) else {
            return Outcome::Nothing;
        };
        self.read_year();
        self.focus = part;
        if (3..=14).contains(&part) {
            self.month = part as i32 - 2;
        }
        if part == YEAR {
            self.edit_year();
            self.select_all = true;
            return Outcome::Redraw;
        }
        self.activate()
    }

    /// Enter or space on the focused part.
    fn activate(&mut self) -> Outcome {
        match self.focus {
            0 => self.step_year(-1),
            2 => self.step_year(1),
            YEAR => {
                self.read_year();
                self.month = self.shown.month;
                self.focus = self.month as usize + 2;
            }
            TODAY => {
                self.draft = None;
                self.year = self.today.year;
                self.month = self.today.month;
                return self.choose();
            }
            _ => return self.choose(),
        }
        Outcome::Redraw
    }

    pub fn key(&mut self, key: Key, modifiers: Modifiers) -> Outcome {
        if key == Key::Escape {
            return Outcome::Closed;
        }
        let editing_keys = matches!(
            key,
            Key::Home | Key::End | Key::Left | Key::Right | Key::Delete | Key::Backspace
        ) || (key == Key::Char('a') && modifiers.ctrl);
        if self.focus == YEAR && editing_keys {
            let select_all = self.select_all;
            let (draft, caret) = self.edit_year();
            match key {
                Key::Home => *caret = 0,
                Key::End => *caret = draft.len(),
                Key::Left => *caret = caret.saturating_sub(1),
                Key::Right => *caret = (*caret + 1).min(draft.len()),
                Key::Delete | Key::Backspace if select_all => {
                    draft.clear();
                    *caret = 0;
                }
                Key::Delete if *caret < draft.len() => {
                    draft.remove(*caret);
                }
                Key::Backspace if *caret > 0 => {
                    *caret -= 1;
                    draft.remove(*caret);
                }
                _ => {}
            }
            self.select_all = key == Key::Char('a');
            return Outcome::Redraw;
        }
        match key {
            Key::Tab => {
                self.read_year();
                let back = modifiers.shift;
                let mut next = self.focus as i32 + if back { -1 } else { 1 };
                if (3..=14).contains(&self.focus) {
                    next = if back { 2 } else { 15 };
                }
                if next == 3 {
                    next = self.month + 2;
                }
                if !(0..=15).contains(&next) {
                    return Outcome::Closed;
                }
                self.focus = next as usize;
            }
            Key::Up | Key::Down if self.focus == YEAR => {
                self.step_year(if key == Key::Up { 1 } else { -1 });
            }
            Key::PageUp | Key::PageDown => self.step_year(if key == Key::PageUp { -1 } else { 1 }),
            Key::Enter | Key::Char(' ') => return self.activate(),
            Key::Left | Key::Right | Key::Up | Key::Down | Key::Home | Key::End
                if (3..=14).contains(&self.focus) =>
            {
                let delta = match key {
                    Key::Left => -1,
                    Key::Right => 1,
                    Key::Up => -4,
                    Key::Down => 4,
                    _ => 0,
                };
                self.month = (self.month - 1 + delta).rem_euclid(12) + 1;
                if key == Key::Home {
                    self.month = 1;
                }
                if key == Key::End {
                    self.month = 12;
                }
                self.focus = self.month as usize + 2;
            }
            _ => return Outcome::Nothing,
        }
        Outcome::Redraw
    }

    /// Typed text: digits go into the year.
    pub fn text(&mut self, text: &str) -> Outcome {
        if self.focus != YEAR {
            return Outcome::Nothing;
        }
        let mut changed = false;
        for ch in text.chars().filter(char::is_ascii_digit) {
            let select_all = std::mem::take(&mut self.select_all);
            let (draft, caret) = self.edit_year();
            if select_all {
                draft.clear();
                *caret = 0;
            }
            if draft.len() < 4 {
                draft.insert(*caret, ch);
                *caret += 1;
            }
            changed = true;
        }
        if changed {
            Outcome::Redraw
        } else {
            Outcome::Nothing
        }
    }

    /// `opaque`: it reaches below the calendar, where there is no glass.
    pub fn draw(&self, host: &dyn Host, scene: &mut Scene, look: &Look, opaque: bool) {
        let mut p = Paint { scene, host };
        let (w, h) = (self.size.width, self.size.height);
        let body = Rect::new(0.5, 0.5, w - 1.0, h - 1.0);
        match look.material {
            WidgetMaterial::Solid => p.rounded(body, 8.0, look.panel.color(1.0)),
            WidgetMaterial::None if opaque => {
                p.rounded(body, 8.0, Color::rgba(28, 28, 31, 240));
            }
            WidgetMaterial::None => p.rounded(body, 8.0, Color::rgba(180, 197, 201, 36)),
            m => lume_widget::look::backdrop(p.scene, self.size, m, 8.0),
        }
        p.stroke(body, 8.0, Color::WHITE.with_alpha(0.24), 1.0);
        let text = look.text.color(1.0);
        let m = self.metrics();
        let prev = Rect::new(m.p, m.p, 30.0, 30.0);
        let next = Rect::new(w - m.p - 30.0, m.p, 30.0, 30.0);
        let suffix_width = p.measure("年", 14.0, NORMAL);
        let group = 64.0 + 3.0 + suffix_width;
        let year = Rect::new((w - group) / 2.0, m.p, 64.0, 30.0);
        p.chevron(
            prev,
            false,
            look.text.color(if self.year == 1 { 0.3 } else { 1.0 }),
            1.0,
        );
        p.chevron(
            next,
            true,
            look.text.color(if self.year == 9999 { 0.3 } else { 1.0 }),
            1.0,
        );
        let value = self
            .draft
            .as_ref()
            .map_or_else(|| self.year.to_string(), |(d, _)| d.clone());
        p.text(&value, year, 17.0, text, SEMI, Align::Center);
        p.text(
            "年",
            Rect::new(year.right() + 3.0, m.p, suffix_width + 1.0, 30.0),
            14.0,
            text,
            NORMAL,
            Align::Start,
        );
        match self.focus {
            YEAR => {
                let width = p.measure(&value, 17.0, SEMI);
                let x = year.x() + (year.width() - width) / 2.0;
                if self.select_all {
                    p.rounded(
                        Rect::new(x, year.y() + 4.0, width, 22.0),
                        2.0,
                        look.highlight.color(0.35),
                    );
                } else if let Some((draft, caret)) = &self.draft {
                    let at = x + p.measure(&draft[..*caret], 17.0, SEMI);
                    p.line(
                        Point::new(at, year.y() + 5.0),
                        Point::new(at, year.bottom() - 5.0),
                        text,
                        1.0,
                    );
                }
                p.line(
                    Point::new(year.x(), year.bottom() - 1.0),
                    Point::new(year.right(), year.bottom() - 1.0),
                    text,
                    1.0,
                );
            }
            0 => p.stroke(prev, 5.0, text, 1.0),
            2 => p.stroke(next, 5.0, text, 1.0),
            _ => {}
        }
        for i in 0..12 {
            let r = self.month_rect(&m, i);
            let month = i as i32 + 1;
            if self.shown.year == self.year && self.shown.month == month {
                p.rounded(r, 6.0, look.highlight.color(1.0));
            }
            if self.today.year == self.year && self.today.month == month {
                p.stroke(r, 6.0, Color::WHITE.with_alpha(0.3), 1.0);
            }
            if self.focus == i + 3 {
                p.stroke(r, 6.0, text, 1.5);
            }
            p.text(&format!("{month}月"), r, 13.0, text, MEDIUM, Align::Center);
        }
        let footer = Self::footer(&m);
        p.line(
            Point::new(m.p, footer),
            Point::new(w - m.p, footer),
            Color::WHITE.with_alpha(0.16),
            1.0,
        );
        let today = self.today_rect(&m);
        if self.focus == TODAY {
            p.stroke(today, 6.0, text, 1.5);
        }
        p.text("回到本月", today, 12.0, text, MEDIUM, Align::Center);
    }
}

//! Where everything of a month theme goes, in DIP
//! (`platform/windows/calendar/calendar_layout.cpp`). Sizes follow the
//! window continuously, from the 320 × 152 strip up to 1440 × 720.

use lume_geometry::{Point, Rect};

use crate::theme::Theme;

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y, w.max(0.0), h.max(0.0))
}

/// What a point of the calendar is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Previous,
    Title,
    Next,
    /// The island's 今天 button.
    Today,
    /// A cell of the grid, 0–41.
    Day(usize),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub previous: Rect,
    pub title: Rect,
    pub next: Rect,
    pub island_today: Rect,
    pub weekdays: Rect,
    pub days: Rect,
    pub summary: Rect,
    /// The month picker, relative to the calendar (it may reach below).
    pub picker: Rect,
    pub cells: [Rect; 42],
    pub month_font: f32,
    pub year_font: f32,
    pub weekday_font: f32,
    pub day_font: f32,
    pub summary_font: f32,
    pub summary_lunar_font: f32,
    pub summary_remaining_font: f32,
    pub lunar_height: f32,
    pub lunar_font: f32,
    pub number_diameter: f32,
    pub day_gap: f32,
    pub badge: f32,
    pub highlight_size: f32,
    pub title_gap: f32,
    pub summary_gap: f32,
    pub summary_line_gap: f32,
    pub summary_bottom_padding: f32,
    pub nav_scale: f32,
    pub corner_radius: f32,
    pub compact_picker: bool,
    /// Lower than the smallest full layout: cells hold the number alone.
    pub strip: bool,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            previous: Rect::ZERO,
            title: Rect::ZERO,
            next: Rect::ZERO,
            island_today: Rect::ZERO,
            weekdays: Rect::ZERO,
            days: Rect::ZERO,
            summary: Rect::ZERO,
            picker: Rect::ZERO,
            cells: [Rect::ZERO; 42],
            month_font: 34.0,
            year_font: 18.0,
            weekday_font: 14.0,
            day_font: 22.0,
            summary_font: 140.0,
            summary_lunar_font: 16.0,
            summary_remaining_font: 14.0,
            lunar_height: 16.0,
            lunar_font: 11.0,
            number_diameter: 34.0,
            day_gap: 2.0,
            badge: 16.0,
            highlight_size: 52.0,
            title_gap: 12.0,
            summary_gap: 40.0,
            summary_line_gap: 9.0,
            summary_bottom_padding: 20.0,
            nav_scale: 1.0,
            corner_radius: 22.0,
            compact_picker: false,
            strip: false,
        }
    }
}

impl Layout {
    /// `rows`: the week rows the grid is divided into (4–6).
    pub fn new(theme: Theme, width: f32, height: f32, title_width: f32, rows: usize) -> Self {
        let rows = rows.clamp(4, 6);
        match theme.drawn() {
            t if t.is_square() => Self::default(),
            Theme::Island if height < 200.0 => Self::island_strip(width, height, rows),
            Theme::Island => Self::island(width, height, rows),
            t => Self::month(t == Theme::Spacious, width, height, title_width, rows),
        }
    }

    fn cells(&mut self, rows: usize) {
        let column = self.days.width() / 7.0;
        let row = self.days.height() / rows as f32;
        for (i, cell) in self.cells.iter_mut().enumerate() {
            *cell = if i < rows * 7 {
                rect(
                    self.days.x() + (i % 7) as f32 * column,
                    self.days.y() + (i / 7) as f32 * row,
                    column,
                    row,
                )
            } else {
                Rect::ZERO
            };
        }
    }

    /// The 320 × 152 strip (and any island lower than 200): the same two
    /// columns with their own type sizes, since scaling the 480 × 260
    /// design down would leave 8 px text.
    fn island_strip(width: f32, height: f32, rows: usize) -> Self {
        let mut l = Self {
            strip: true,
            ..Self::default()
        };
        let k = (width / 320.0).min(height / 152.0).clamp(1.0, 1.3);
        let (pad, gap) = (12.0 * k, 12.0 * k);
        let (w, h) = ((width - 2.0 * pad).max(0.0), (height - 2.0 * pad).max(0.0));
        let left = (w - gap) * 0.34;
        let right = w - gap - left;
        let x = pad + left + gap;
        let nav = 16.0 * k;
        l.summary = rect(pad, pad, left, h);
        l.next = rect(x + right - nav, pad, nav, 18.0 * k);
        l.previous = rect(l.next.x() - nav - 2.0 * k, pad, nav, 18.0 * k);
        l.island_today = rect(l.previous.x() - 36.0 * k, pad + k, 32.0 * k, 16.0 * k);
        l.title = rect(x, pad, l.island_today.x() - x - 3.0 * k, 18.0 * k);
        l.weekdays = rect(x, pad + 21.0 * k, right, 12.0 * k);
        let top = l.weekdays.bottom() + 2.0 * k;
        l.days = rect(x, top, right, pad + h - top);
        l.cells(rows);
        let row = l.days.height() / rows as f32;
        l.month_font = 13.0 * k;
        l.year_font = 11.0 * k;
        l.weekday_font = 9.0 * k;
        l.day_font = (l.days.height() / 6.0 * 0.68).clamp(10.0 * k, 13.0 * k);
        l.summary_font = 38.0 * k;
        l.number_diameter = (row - 1.5).min(right / 7.0 - 2.0).min(18.0 * k);
        l.summary_lunar_font = 10.0 * k;
        l.summary_remaining_font = 9.5 * k;
        l.compact_picker = true;
        let pw = 304.0_f32.min(width - 24.0);
        l.picker = rect(
            x.clamp(12.0, (width - pw - 12.0).max(12.0)),
            pad + 18.0 * k + 4.0 * k,
            pw,
            203.0,
        );
        l
    }

    fn island(width: f32, height: f32, rows: usize) -> Self {
        let mut l = Self::default();
        let s = (width / 480.0).min(height / 260.0).clamp(0.66, 2.0);
        let (pad, gap) = (20.0 * s, 18.0 * s);
        let (w, h) = ((width - 2.0 * pad).max(0.0), (height - 2.0 * pad).max(0.0));
        let left = (w - gap) * 0.36;
        let right = w - gap - left;
        let x = pad + left + gap;
        let nav = 24.0 * s;
        l.summary = rect(pad, pad, left, h);
        l.next = rect(x + right - nav, pad, nav, 28.0 * s);
        l.previous = rect(l.next.x() - nav - 5.0 * s, pad, nav, 28.0 * s);
        l.island_today = rect(l.previous.x() - 53.0 * s, pad + 3.0 * s, 48.0 * s, 22.0 * s);
        l.title = rect(x, pad, l.island_today.x() - x - 5.0 * s, 28.0 * s);
        l.weekdays = rect(x, pad + 36.0 * s, right, 18.0 * s);
        let top = l.weekdays.bottom() + 7.0 * s;
        l.days = rect(x, top, right, pad + h - top);
        l.cells(rows);
        // A narrow island has room to spare in each cell: the numbers use it.
        let unit = (l.days.height() / 6.0).min(right / 7.0);
        l.month_font = 21.0 * s;
        l.year_font = 17.0 * s;
        l.weekday_font = 12.0 * s;
        l.day_font = (14.0 * s).max(unit * 0.42);
        l.summary_font = 58.0 * s;
        l.number_diameter = (28.0 * s)
            .max(unit * 0.8)
            .min(l.days.height() / 6.0 - 2.0 * s)
            .min(right / 7.0 - 2.0 * s);
        l.summary_lunar_font = 13.0 * s;
        l.summary_remaining_font = 12.0 * s;
        l.corner_radius = 22.0 * s;
        l.compact_picker = height <= 360.0 || width <= 360.0;
        let pw = 304.0_f32.min(width - 24.0);
        let ph = if l.compact_picker { 203.0 } else { 231.0 };
        l.picker = rect(
            x.clamp(12.0, (width - pw - 12.0).max(12.0)),
            (pad + 28.0 * s + 5.0 * s).min(height - ph - 1.0),
            pw,
            ph,
        );
        l
    }

    /// Spacious and split: one continuous scale instead of breakpoints. `t`
    /// runs from the smallest window (320 × 240) to the reference one
    /// (820 × 500); past it `g` enlarges everything in proportion; below
    /// 240 high `u` closes the frame up towards the strip.
    fn month(spacious: bool, width: f32, height: f32, title_width: f32, rows: usize) -> Self {
        let mut l = Self::default();
        let split = !spacious;
        let t = ((width - 320.0) / 500.0)
            .min((height - 240.0) / 260.0)
            .clamp(0.0, 1.0);
        let g = (width / 820.0).min(height / 500.0).clamp(1.0, 1.5);
        let mix = |compact: f32, regular: f32| (compact + (regular - compact) * t) * g;
        let u = ((height - 152.0) / 88.0).clamp(0.0, 1.0);
        l.strip = u < 1.0;
        let low = |strip: f32, compact: f32| strip + (compact - strip) * u;
        let px = mix(12.0, if split { 26.0 } else { 28.0 });
        let pt = mix(low(9.0, 12.0), 24.0);
        let pb = mix(low(8.0, 10.0), 20.0);
        let wh = mix(low(12.0, 16.0), 24.0);
        let gap = mix(low(2.0, 3.0), if split { 8.0 } else { 10.0 });
        let colgap = mix(low(10.0, 8.0), 22.0);
        let hh = mix(low(20.0, 30.0), if split { 48.0 } else { 52.0 });
        l.month_font = if split {
            mix(low(12.5, 15.0), 22.0)
        } else {
            mix(low(13.0, 18.0), 34.0)
        };
        l.year_font = if split {
            l.month_font
        } else {
            mix(low(10.5, 11.5), 18.0)
        };
        l.weekday_font = mix(low(9.0, 10.5), if split { 13.0 } else { 14.0 });
        l.title_gap = mix(4.0, 12.0);
        l.summary_font = mix(low(40.0, 48.0), 140.0);
        l.summary_lunar_font = mix(low(10.0, 11.0), 16.0);
        l.summary_remaining_font = mix(low(9.0, 10.0), 14.0);
        l.summary_gap = mix(low(2.0, 10.0), 40.0);
        l.summary_line_gap = mix(low(1.0, 4.0), 9.0);
        l.summary_bottom_padding = mix(0.0, 20.0);
        let w = (width - 2.0 * px - 2.0).max(0.0);
        let h = (height - pt - pb - 2.0).max(0.0);
        let (x, y) = (px + 1.0, pt + 1.0);
        let content_bottom = y + h;
        let left = if split {
            ((w - colgap) / 2.35).max(0.0)
        } else {
            0.0
        };
        let dx = if split { x + left + colgap } else { x };
        let dw = if split { w - left - colgap } else { w };
        l.weekdays = rect(dx, y + hh + gap, dw, wh);
        let top = l.weekdays.bottom() + gap;
        l.days = rect(dx, top, dw, content_bottom - top);
        if split {
            l.summary = rect(x, l.weekdays.y(), left, content_bottom - l.weekdays.y());
            // A narrow, tall window would pull the rows apart: keep the
            // grid's proportions, centred beside the summary.
            let surplus = l.days.height() - l.days.height().min(rows as f32 * dw / 7.0 * 1.6);
            l.weekdays = l
                .weekdays
                .translate(lume_geometry::Vector::new(0.0, surplus / 2.0));
            l.days = rect(
                l.days.x(),
                l.days.y() + surplus / 2.0,
                l.days.width(),
                l.days.height() - surplus,
            );
        }
        // What a cell holds follows the cell, measured on a six-row month
        // so sizes do not change from month to month.
        let unit = (l.days.height() / 6.0).min(dw / 7.0 * 1.05);
        let tu = ((unit - 27.0) / 32.0).clamp(0.0, (t + 0.35).min(1.0));
        let gu = (unit / 61.0).clamp(1.0, (g * 1.2).max(1.0));
        let su = ((l.days.height() / 6.0 - 15.0) / 12.0).clamp(0.0, 1.0);
        let cell = |compact: f32, regular: f32| (compact + (regular - compact) * tu) * gu;
        let small = |strip: f32, compact: f32| strip + (compact - strip) * su;
        l.day_font = cell(small(10.5, 13.0), if split { 21.0 } else { 22.0 });
        l.number_diameter = cell(small(14.0, 18.0), 34.0);
        l.lunar_height = if su < 1.0 { 0.0 } else { cell(9.0, 16.0) };
        l.day_gap = cell(0.0, 2.0);
        l.lunar_font = cell(8.0, if split { 10.0 } else { 11.0 });
        l.badge = cell(11.0, 16.0).min(dw / 7.0 * 0.3);
        l.highlight_size = if split {
            l.number_diameter + 2.0 * gu
        } else {
            l.number_diameter + l.day_gap + l.lunar_height
        };
        let nav = mix(low(16.0, 22.0), 34.0);
        let hgap = mix(low(3.0, 4.0), 10.0);
        l.nav_scale = nav / 34.0;
        let title_width = if title_width > 0.0 {
            title_width
        } else if split {
            105.2 * l.month_font / 22.0
        } else {
            123.0 * l.month_font / 34.0
        }
        .clamp(0.0, (w - nav * 2.0 - hgap * 3.0).max(0.0));
        l.previous = rect(x, y + (hh - nav) / 2.0, nav, nav);
        let title_height = if split {
            mix(low(18.0, 26.0), 40.0)
        } else {
            hh
        };
        l.title = rect(
            x + nav + hgap,
            y + (hh - title_height) / 2.0,
            title_width,
            title_height,
        );
        l.next = rect(l.title.right() + hgap, y + (hh - nav) / 2.0, nav, nav);
        l.compact_picker = width <= 360.0 || height <= 360.0;
        let pw = 304.0_f32.min(if split { width - 40.0 } else { w });
        let ph: f32 = if l.compact_picker { 203.0 } else { 231.0 };
        let py = y + hh + if l.compact_picker { 6.0 } else { 8.0 };
        // On a strip the picker reaches below the calendar.
        let ph = if l.strip {
            ph
        } else {
            ph.min((height - py - 1.0).max(0.0))
        };
        l.picker = rect(x, py, pw, ph);
        l.corner_radius = lume_widget::look::panel_radius(lume_geometry::Size::new(width, height));
        l.cells(if split { rows } else { 6 });
        l
    }

    pub fn hit(&self, at: Point) -> Option<Hit> {
        [
            (self.previous, Hit::Previous),
            (self.title, Hit::Title),
            (self.next, Hit::Next),
            (self.island_today, Hit::Today),
        ]
        .into_iter()
        .find(|(r, _)| r.contains(at))
        .map(|(_, h)| h)
        .or_else(|| self.cells.iter().position(|c| c.contains(at)).map(Hit::Day))
    }

    /// The day's highlight, centred in its cell.
    pub fn highlight(&self, index: usize) -> Rect {
        let r = self.cells[index];
        let (w, h) = (
            self.highlight_size.min(r.width()),
            self.highlight_size.min(r.height()),
        );
        rect(
            r.x() + (r.width() - w) / 2.0,
            r.y() + (r.height() - h) / 2.0,
            w,
            h,
        )
    }
}

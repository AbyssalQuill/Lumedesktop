//! Text boxes: a [`Field`] with its scroll, laid out and drawn. One-line
//! boxes scroll sideways to keep the caret in view; the notes box wraps
//! and scrolls down.

use std::ops::Range;

use lume_field::Field;
use lume_geometry::{Point, Rect};
use lume_platform::Host;
use lume_scene::{Align, Color, Op, Scene, TextStyle};

/// Line height in the notes box.
pub const LINE: f32 = 20.0;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Input {
    pub field: Field,
    /// Sideways for one line, down for the notes.
    pub scroll: f32,
}

impl Input {
    pub fn new(limit: usize, lines: bool, text: &str) -> Self {
        let mut field = Field::new(limit, lines);
        field.set_text(text);
        Self { field, scroll: 0.0 }
    }
}

/// Width of `text` as a box draws it. A zero-width space keeps an ASCII
/// prefix on the same font as a mixed whole (the renderer picks the CJK
/// font for any text that is not ASCII).
pub fn width(host: &dyn Host, text: &str, cjk: bool, size: f32) -> f32 {
    if cjk && text.is_ascii() {
        host.measure_text(&format!("{text}\u{200B}"), size)
    } else {
        host.measure_text(text, size)
    }
}

/// Byte ranges of the lines `text` wraps to in `room` (hard breaks kept,
/// long lines broken between characters, as the `EDIT` box does for CJK).
pub fn wrap(host: &dyn Host, text: &str, room: f32, size: f32) -> Vec<Range<usize>> {
    let cjk = !text.is_ascii();
    let mut out = Vec::new();
    let mut start = 0;
    for line in text.split('\n') {
        let mut from = start;
        let mut x = 0.0;
        for (i, c) in line.char_indices() {
            let w = width(host, c.encode_utf8(&mut [0; 4]), cjk, size);
            if x + w > room && start + i > from {
                out.push(from..start + i);
                from = start + i;
                x = 0.0;
            }
            x += w;
        }
        out.push(from..start + line.len());
        start += line.len() + 1;
    }
    out
}

fn style(size: f32, color: Color) -> TextStyle {
    TextStyle {
        size,
        color,
        align: Align::Start,
        ..TextStyle::default()
    }
}

/// What a box looks like this frame.
#[derive(Debug)]
pub struct Look {
    pub size: f32,
    pub color: Color,
    pub placeholder: Option<&'static str>,
    pub faint: Color,
    pub focused: bool,
    pub caret: bool,
    pub center: bool,
}

/// Draws a one-line box in `rect`; returns the caret's rect.
pub fn draw_line(
    host: &dyn Host,
    scene: &mut Scene,
    input: &mut Input,
    rect: Rect,
    look: &Look,
) -> Rect {
    let (text, composing, caret) = input.field.display();
    let cjk = !text.is_ascii();
    let size = look.size;
    let caret_x = width(host, &text[..caret], cjk, size);
    let total = width(host, &text, cjk, size);
    let room = rect.width() - 2.0;
    let x0 = if total <= room {
        input.scroll = 0.0;
        if look.center {
            rect.x() + (rect.width() - total) / 2.0
        } else {
            rect.x()
        }
    } else {
        if caret_x - input.scroll > room {
            input.scroll = caret_x - room;
        } else if caret_x < input.scroll {
            input.scroll = caret_x;
        }
        input.scroll = input.scroll.clamp(0.0, total - room);
        rect.x() - input.scroll
    };
    let line_h = size + 8.0;
    let band = Rect::new(
        rect.x(),
        rect.center().y - line_h / 2.0,
        rect.width(),
        line_h,
    );
    scene.push(Op::PushClip(rect));
    if text.is_empty() {
        if let Some(p) = look.placeholder {
            scene.push(Op::Text {
                rect: band,
                text: p.into(),
                style: style(size, look.faint),
            });
        }
    } else {
        let at = |i: usize| x0 + width(host, &text[..i], cjk, size);
        let sel = input.field.selection();
        if look.focused && composing.is_none() && !sel.is_empty() {
            let (a, b) = (at(sel.start), at(sel.end));
            scene.push(Op::RoundedRect {
                rect: Rect::new(a, band.y() + 2.0, b - a, band.height() - 4.0),
                radius: 3.0,
                fill: Color::rgb(0x5b, 0x7b, 0xea).with_alpha(0.55),
            });
        }
        scene.push(Op::Text {
            rect: Rect::new(x0, band.y(), total + 8.0, band.height()),
            text: text.clone(),
            style: style(size, look.color),
        });
        if let Some(r) = composing {
            let (a, b) = (at(r.start), at(r.end));
            underline(scene, a, b, band.bottom() - 2.0, look.color);
        }
    }
    let caret_rect = Rect::new(x0 + caret_x, band.y() + 3.0, 1.0, band.height() - 6.0);
    if look.focused && look.caret {
        bar(scene, caret_rect, look.color);
    }
    scene.push(Op::PopClip);
    caret_rect
}

/// Draws the notes box in `rect`; returns the caret's rect.
pub fn draw_lines(
    host: &dyn Host,
    scene: &mut Scene,
    input: &mut Input,
    rect: Rect,
    look: &Look,
) -> Rect {
    let (text, composing, caret) = input.field.display();
    let cjk = !text.is_ascii();
    let size = look.size;
    let lines = wrap(host, &text, rect.width() - 2.0, size);
    let row = line_of(&lines, caret);
    let top = row as f32 * LINE;
    if top < input.scroll {
        input.scroll = top;
    } else if top + LINE > input.scroll + rect.height() {
        input.scroll = top + LINE - rect.height();
    }
    let max = (lines.len() as f32 * LINE - rect.height()).max(0.0);
    input.scroll = input.scroll.clamp(0.0, max);
    scene.push(Op::PushClip(rect));
    if text.is_empty()
        && let Some(p) = look.placeholder
    {
        scene.push(Op::Text {
            rect: Rect::new(rect.x(), rect.y(), rect.width(), LINE),
            text: p.into(),
            style: style(size, look.faint),
        });
    }
    let sel = input.field.selection();
    let mut caret_rect = Rect::new(rect.x(), rect.y(), 1.0, LINE);
    for (n, r) in lines.iter().enumerate() {
        let y = rect.y() + n as f32 * LINE - input.scroll;
        let at =
            |i: usize| rect.x() + width(host, &text[r.start..i.clamp(r.start, r.end)], cjk, size);
        if y + LINE < rect.y() || y > rect.bottom() {
            if n == row {
                caret_rect = Rect::new(at(caret), y + 3.0, 1.0, LINE - 6.0);
            }
            continue;
        }
        if look.focused && composing.is_none() && sel.start < r.end && sel.end > r.start {
            let (a, b) = (at(sel.start.max(r.start)), at(sel.end.min(r.end)));
            scene.push(Op::RoundedRect {
                rect: Rect::new(a, y + 2.0, (b - a).max(3.0), LINE - 4.0),
                radius: 3.0,
                fill: Color::rgb(0x5b, 0x7b, 0xea).with_alpha(0.55),
            });
        }
        scene.push(Op::Text {
            rect: Rect::new(rect.x(), y, rect.width() + 8.0, LINE),
            text: text[r.clone()].to_owned(),
            style: style(size, look.color),
        });
        if let Some(c) = &composing
            && c.start < r.end
            && c.end > r.start
        {
            underline(
                scene,
                at(c.start.max(r.start)),
                at(c.end.min(r.end)),
                y + LINE - 3.0,
                look.color,
            );
        }
        if n == row {
            caret_rect = Rect::new(at(caret), y + 3.0, 1.0, LINE - 6.0);
        }
    }
    if look.focused && look.caret {
        bar(scene, caret_rect, look.color);
    }
    scene.push(Op::PopClip);
    caret_rect
}

fn line_of(lines: &[Range<usize>], at: usize) -> usize {
    lines.iter().rposition(|r| r.start <= at).unwrap_or(0)
}

fn underline(scene: &mut Scene, a: f32, b: f32, y: f32, color: Color) {
    scene.push(Op::Line {
        from: Point::new(a, y),
        to: Point::new(b, y),
        width: 1.0,
        color,
        round: false,
    });
}

fn bar(scene: &mut Scene, r: Rect, color: Color) {
    scene.push(Op::Line {
        from: Point::new(r.x() + 0.5, r.y()),
        to: Point::new(r.x() + 0.5, r.bottom()),
        width: 1.0,
        color,
        round: false,
    });
}

/// The byte offset nearest `at` in a one-line box drawn in `rect`.
pub fn index_in_line(
    host: &dyn Host,
    input: &Input,
    rect: Rect,
    size: f32,
    center: bool,
    at: Point,
) -> usize {
    let text = input.field.text();
    let cjk = !text.is_ascii();
    let total = width(host, text, cjk, size);
    let x0 = if total <= rect.width() - 2.0 {
        if center {
            rect.x() + (rect.width() - total) / 2.0
        } else {
            rect.x()
        }
    } else {
        rect.x() - input.scroll
    };
    nearest(host, text, 0..text.len(), x0, at.x, cjk, size)
}

/// The byte offset nearest `at` in the notes box drawn in `rect`.
pub fn index_in_lines(host: &dyn Host, input: &Input, rect: Rect, size: f32, at: Point) -> usize {
    let text = input.field.text();
    let lines = wrap(host, text, rect.width() - 2.0, size);
    let n = ((at.y - rect.y() + input.scroll) / LINE).floor().max(0.0) as usize;
    let r = lines[n.min(lines.len() - 1)].clone();
    nearest(host, text, r, rect.x(), at.x, !text.is_ascii(), size)
}

fn nearest(
    host: &dyn Host,
    text: &str,
    r: Range<usize>,
    x0: f32,
    x: f32,
    cjk: bool,
    size: f32,
) -> usize {
    text[r.clone()]
        .char_indices()
        .map(|(i, _)| r.start + i)
        .chain([r.end])
        .min_by(|&a, &b| {
            let da = (x0 + width(host, &text[r.start..a], cjk, size) - x).abs();
            let db = (x0 + width(host, &text[r.start..b], cjk, size) - x).abs();
            da.total_cmp(&db)
        })
        .unwrap_or(r.start)
}

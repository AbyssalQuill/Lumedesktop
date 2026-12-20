//! The sheet's colours (the original's dark sheet) and small drawing
//! helpers.

use lume_geometry::{Point, Rect};
use lume_scene::{Align, Color, IconRef, Op, Scene, TextStyle};

pub const PAPER: Color = Color::rgb(0x1c, 0x1c, 0x20);
pub const INPUT: Color = Color::rgb(0x26, 0x26, 0x2b);
pub const BORDER: Color = Color::rgb(0x33, 0x33, 0x38);
pub const TEXT: Color = Color::rgb(0xf1, 0xf1, 0xf2);
pub const DIM: Color = Color::rgb(0x9b, 0x9b, 0x9d);
pub const FAINT: Color = Color::rgb(0x65, 0x65, 0x67);
pub const ACCENT: Color = Color::rgb(0x5b, 0x7b, 0xea);
pub const FOOTER: Color = Color::rgb(0x19, 0x19, 0x1c);
pub const RULE: Color = Color::rgb(0x2f, 0x2f, 0x33);
pub const RED: Color = Color::rgb(0xff, 0x69, 0x61);

pub fn text(
    scene: &mut Scene,
    s: &str,
    r: Rect,
    size: f32,
    color: Color,
    weight: u16,
    align: Align,
) {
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

pub fn round(scene: &mut Scene, r: Rect, radius: f32, fill: Color) {
    scene.push(Op::RoundedRect {
        rect: r,
        radius,
        fill,
    });
}

/// A rounded box with a hairline edge.
pub fn boxed(scene: &mut Scene, r: Rect, radius: f32, fill: Color, edge: Color) {
    round(scene, r, radius, fill);
    scene.push(Op::Stroke {
        rect: r,
        radius,
        width: 1.0,
        color: edge,
        dashed: false,
    });
}

pub fn line(scene: &mut Scene, a: Point, b: Point, color: Color, width: f32) {
    scene.push(Op::Line {
        from: a,
        to: b,
        width,
        color,
        round: true,
    });
}

/// A dashed rule across `x0..x1` (GDI+'s `DashStyleDash`: 3 on, 1 off,
/// in pen widths).
pub fn dashed(scene: &mut Scene, y: f32, x0: f32, x1: f32) {
    let mut x = x0;
    while x < x1 {
        scene.push(Op::Line {
            from: Point::new(x, y + 0.5),
            to: Point::new((x + 3.0).min(x1), y + 0.5),
            width: 1.0,
            color: RULE,
            round: false,
        });
        x += 4.0;
    }
}

pub fn icon(scene: &mut Scene, id: &'static str, r: Rect, color: Color) {
    scene.push(Op::Icon {
        rect: r,
        icon: IconRef {
            id,
            color,
            halo: None,
        },
    });
}

/// The glyphs the icon set has no shape for, drawn in a 16-unit box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Close,
    Calendar,
    Clock,
}

pub fn glyph(scene: &mut Scene, g: Glyph, r: Rect, color: Color) {
    let k = r.width() / 16.0;
    let p = |x: f32, y: f32| Point::new(r.x() + x * k, r.y() + y * k);
    let w = 1.3 * k;
    match g {
        Glyph::Close => {
            line(scene, p(4.0, 4.0), p(12.0, 12.0), color, w);
            line(scene, p(12.0, 4.0), p(4.0, 12.0), color, w);
        }
        Glyph::Calendar => {
            scene.push(Op::Stroke {
                rect: Rect::new(r.x() + 3.0 * k, r.y() + 4.0 * k, 10.0 * k, 10.0 * k),
                radius: 1.5 * k,
                width: w,
                color,
                dashed: false,
            });
            line(scene, p(3.0, 7.0), p(13.0, 7.0), color, w);
            line(scene, p(5.0, 2.0), p(5.0, 5.0), color, w);
            line(scene, p(11.0, 2.0), p(11.0, 5.0), color, w);
        }
        Glyph::Clock => {
            scene.push(Op::Stroke {
                rect: Rect::new(r.x() + 2.5 * k, r.y() + 2.5 * k, 11.0 * k, 11.0 * k),
                radius: 5.5 * k,
                width: w,
                color,
                dashed: false,
            });
            line(scene, p(8.0, 5.0), p(8.0, 8.0), color, w);
            line(scene, p(8.0, 8.0), p(10.5, 9.5), color, w);
        }
    }
}

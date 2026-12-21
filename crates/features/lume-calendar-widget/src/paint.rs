//! A few drawing helpers over a [`Scene`], shaped like the original's
//! `Canvas` so the ported drawing reads the same.

use lume_geometry::{Point, Rect};
use lume_platform::Host;
use lume_scene::{Align, Color, Op, Scene, TextStyle};

pub const NORMAL: u16 = 400;
pub const MEDIUM: u16 = 500;
pub const SEMI: u16 = 600;
pub const BOLD: u16 = 700;

pub struct Paint<'a> {
    pub scene: &'a mut Scene,
    pub host: &'a dyn Host,
}

impl Paint<'_> {
    pub fn measure(&self, text: &str, size: f32, weight: u16) -> f32 {
        self.host
            .text_ink(
                text,
                &TextStyle {
                    size,
                    weight,
                    ..TextStyle::default()
                },
            )
            .width
    }

    /// One line, centred vertically; `align` across.
    pub fn text(
        &mut self,
        text: &str,
        r: Rect,
        size: f32,
        color: Color,
        weight: u16,
        align: Align,
    ) {
        if r.width() <= 0.0 || r.height() <= 0.0 || text.is_empty() {
            return;
        }
        self.scene.push(Op::Text {
            rect: r,
            text: text.to_owned(),
            style: TextStyle {
                size,
                weight,
                color,
                align,
                ..TextStyle::default()
            },
        });
    }

    pub fn rounded(&mut self, r: Rect, radius: f32, fill: Color) {
        self.scene.push(Op::RoundedRect {
            rect: r,
            radius: radius.max(0.0),
            fill,
        });
    }

    pub fn stroke(&mut self, r: Rect, radius: f32, color: Color, width: f32) {
        self.scene.push(Op::Stroke {
            rect: r,
            radius: radius.max(0.0),
            width,
            color,
            dashed: false,
        });
    }

    pub fn ellipse(&mut self, r: Rect, fill: Color) {
        self.scene.push(Op::Ellipse { rect: r, fill });
    }

    pub fn line(&mut self, from: Point, to: Point, color: Color, width: f32) {
        self.scene.push(Op::Line {
            from,
            to,
            width,
            color,
            round: false,
        });
    }

    /// A ‹ or › that grows with its button (`scale`).
    pub fn chevron(&mut self, r: Rect, right: bool, color: Color, scale: f32) {
        let c = r.center();
        let k = if right { 3.0 } else { -3.0 } * scale;
        let rise = 5.0 * scale;
        let width = 2.6 * scale.clamp(0.7, 1.25);
        self.line(
            Point::new(c.x - k, c.y - rise),
            Point::new(c.x + k, c.y),
            color,
            width,
        );
        self.line(
            Point::new(c.x + k, c.y),
            Point::new(c.x - k, c.y + rise),
            color,
            width,
        );
    }

    pub fn clip(&mut self, r: Rect) {
        self.scene.push(Op::PushClip(r));
    }

    pub fn unclip(&mut self) {
        self.scene.push(Op::PopClip);
    }
}

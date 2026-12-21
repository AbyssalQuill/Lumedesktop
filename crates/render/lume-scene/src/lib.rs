//! Display lists.
//!
//! Features never draw directly. They build a [`Scene`], a flat list of
//! [`Op`]s, and hand it to the platform layer, which renders it with
//! Direct2D on Windows.
//!
//! Keeping the scene as plain data gives three things:
//! * features stay free of `unsafe` and OS types, and can be unit tested;
//! * the backend can skip work when a scene equals the last one presented;
//! * [`svg::to_svg`] turns any scene into an SVG for previews and golden tests.

pub mod svg;

use lume_geometry::{Point, Rect, Size, Vector};

/// Straight (non-premultiplied) sRGB color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const TRANSPARENT: Self = Self::rgba(0, 0, 0, 0);
    pub const WHITE: Self = Self::rgb(255, 255, 255);
    pub const BLACK: Self = Self::rgb(0, 0, 0);

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Parses `#rgb`, `#rrggbb` or `#rrggbbaa`.
    pub fn hex(s: &str) -> Option<Self> {
        let s = s.strip_prefix('#')?;
        let nib = |i: usize| u8::from_str_radix(s.get(i..=i)?, 16).ok();
        let byte = |i: usize| u8::from_str_radix(s.get(i..i + 2)?, 16).ok();
        match s.len() {
            3 => Some(Self::rgb(nib(0)? * 17, nib(1)? * 17, nib(2)? * 17)),
            6 => Some(Self::rgb(byte(0)?, byte(2)?, byte(4)?)),
            8 => Some(Self::rgba(byte(0)?, byte(2)?, byte(4)?, byte(6)?)),
            _ => None,
        }
    }

    #[must_use]
    pub fn with_alpha(self, alpha: f32) -> Self {
        Self {
            a: (f32::from(self.a) * alpha.clamp(0.0, 1.0)).round() as u8,
            ..self
        }
    }

    /// Linear blend from `self` to `to` (straight alpha), `t` in 0..1.
    pub fn lerp(self, to: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
        Self::rgba(
            mix(self.r, to.r),
            mix(self.g, to.g),
            mix(self.b, to.b),
            mix(self.a, to.a),
        )
    }

    pub fn alpha(self) -> f32 {
        f32::from(self.a) / 255.0
    }
}

/// Acrylic parameters. The defaults are the original shell's
/// (`material/acrylic_background.h:9-14`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Acrylic {
    pub tint: Color,
    /// Tint opacity, 0..1.
    pub opacity: f32,
    /// Blur strength, 0..100.
    pub blur: f32,
    /// Grain (noise) strength, 0..100.
    pub grain: f32,
}

impl Default for Acrylic {
    fn default() -> Self {
        Self {
            tint: Color::rgb(0x20, 0x39, 0x42),
            opacity: 0.66,
            blur: 60.0,
            grain: 12.0,
        }
    }
}

/// What fills a glass shape (a dock plate, a panel). The platform renders it
/// from what is behind the surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Material {
    /// The liquid-glass shader: refraction, glare and a soft shadow.
    LiquidGlass,
    /// The frosted glass shader (cool tint, wide blur).
    Frosted,
    /// Blurred wallpaper with tint and grain.
    Acrylic(Acrylic),
    /// No material: an almost invisible body that keeps the shape clickable.
    None,
}

/// Which optics a glass material uses (see `lume-material`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Optics {
    /// The dock's: cool frosted tint, a neutral liquid shadow.
    #[default]
    Dock,
    /// Desktop widgets' and the launchpad's.
    Widget,
}

/// A vector icon from `lume-icons`, tinted at draw time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IconRef {
    pub id: &'static str,
    pub color: Color,
    /// A faint outline in the opposite tone that keeps thin strokes readable
    /// on busy backgrounds.
    pub halo: Option<Color>,
}

/// An image owned by the platform (for example an application icon). The
/// number is a handle; the platform decides what it points to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ImageId(pub u64);

/// Horizontal text alignment inside a text box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    Start,
    #[default]
    Center,
    End,
}

/// The typeface a text is set in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Font {
    /// The system UI face for the text's script (Segoe UI, `Microsoft YaHei
    /// UI`), as the original picked it.
    #[default]
    Ui,
    /// A family by name: one Lume ships (`ui/assets/fonts`, the clock
    /// faces) or an installed one.
    Family(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextStyle {
    pub size: f32,
    pub weight: u16,
    pub color: Color,
    pub align: Align,
    pub font: Font,
    /// Space added on both sides of every character, scene units
    /// (DirectWrite's leading and trailing spacing).
    pub spacing: f32,
    /// Every digit as wide as the others, so running numbers stay put.
    pub tabular: bool,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            size: 14.0,
            weight: 400,
            color: Color::WHITE,
            align: Align::Center,
            font: Font::Ui,
            spacing: 0.0,
            tabular: false,
        }
    }
}

/// How one line of text sets, from [`TextStyle`] and the platform's fonts.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TextInk {
    /// Advance width, trailing spaces included.
    pub width: f32,
    /// Line height.
    pub height: f32,
    /// Where the glyphs reach, relative to the line's box at the origin
    /// (`width` × `height`, set from its left edge). Script faces reach
    /// well outside it.
    pub ink: Rect,
}

/// One step of a [`Op::Path`] outline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathEl {
    MoveTo(Point),
    LineTo(Point),
    /// A cubic Bézier through two control points to the end point.
    CubicTo(Point, Point, Point),
    Close,
}

/// Which way a reflection runs away from its image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toward {
    Down,
    Up,
    Left,
    Right,
}

/// One drawing instruction. Coordinates are scene units (see
/// [`Scene::scale`]).
#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    /// A glass shape filled with `material`. At most one per scene.
    Backdrop {
        rect: Rect,
        radius: f32,
        material: Material,
        optics: Optics,
    },
    /// A frosted panel set into the scene's glass (a search field, a round
    /// button). `radius` `None` makes a circle. Drawn with the backdrop, so
    /// it fades with the backdrop's opacity, not the content's.
    GlassPanel {
        rect: Rect,
        radius: Option<f32>,
    },
    /// Soft drop shadow under a rounded rect.
    Shadow {
        rect: Rect,
        radius: f32,
        blur: f32,
        offset: Vector,
        color: Color,
    },
    RoundedRect {
        rect: Rect,
        radius: f32,
        fill: Color,
    },
    /// Stroke centred on the rounded rect's edge, solid or dashed.
    Stroke {
        rect: Rect,
        radius: f32,
        width: f32,
        color: Color,
        dashed: bool,
    },
    Line {
        from: Point,
        to: Point,
        width: f32,
        color: Color,
        /// Round caps (clock hands); otherwise flat.
        round: bool,
    },
    Ellipse {
        rect: Rect,
        fill: Color,
    },
    /// A filled outline (the island's shoulders).
    Path {
        path: Vec<PathEl>,
        fill: Color,
    },
    Icon {
        rect: Rect,
        icon: IconRef,
    },
    Image {
        rect: Rect,
        image: ImageId,
    },
    /// A mirrored copy of `image` placed at `rect`, fading out over the first
    /// `ratio` (0..1) of its length in direction `toward`.
    Reflection {
        rect: Rect,
        image: ImageId,
        ratio: f32,
        toward: Toward,
    },
    /// One line of text, ellipsized to fit `rect`.
    Text {
        rect: Rect,
        text: String,
        style: TextStyle,
    },
    /// A live picture of another program's window, kept current by the
    /// system compositor and drawn above everything else in the scene.
    /// `window` is the platform's window handle (`lume_platform::WindowId`).
    /// The caller fits `rect` to the window's aspect; `opacity` applies on
    /// its own, since `PushOpacity` cannot reach compositor content.
    Thumbnail {
        rect: Rect,
        window: u64,
        opacity: f32,
    },
    /// Multiplies the alpha of everything until the matching `PopOpacity`.
    PushOpacity(f32),
    PopOpacity,
    /// Scales by `scale` and then moves by `offset` everything until the
    /// matching `PopTransform` (a panel growing open).
    PushTransform {
        scale: f32,
        offset: Vector,
    },
    PopTransform,
    /// Clips everything until the matching `PopClip` to `rect` (a text
    /// field scrolled past its box).
    PushClip(Rect),
    PopClip,
}

/// An ordered list of drawing instructions for one surface.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Scene {
    /// Size in scene units.
    pub size: Size,
    /// Logical pixels per scene unit. Lets a feature lay out in its own
    /// design units (the dock zooms with its icon-size setting) while the
    /// platform renders crisp at any DPI.
    pub scale: f32,
    ops: Vec<Op>,
}

impl Scene {
    pub fn new(size: Size) -> Self {
        Self {
            size,
            scale: 1.0,
            ops: Vec::new(),
        }
    }

    /// Reuses the allocation for the next frame.
    pub fn clear(&mut self, size: Size, scale: f32) {
        self.size = size;
        self.scale = scale;
        self.ops.clear();
    }

    pub fn push(&mut self, op: Op) {
        self.ops.push(op);
    }

    pub fn ops(&self) -> &[Op] {
        &self.ops
    }

    /// Runs `f` with every op it pushes faded by `opacity`. Skips the group
    /// entirely when it is invisible.
    pub fn with_opacity(&mut self, opacity: f32, f: impl FnOnce(&mut Self)) {
        if opacity <= 0.001 {
            return;
        }
        if opacity >= 0.999 {
            f(self);
            return;
        }
        self.push(Op::PushOpacity(opacity));
        f(self);
        self.push(Op::PopOpacity);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_colors() {
        assert_eq!(Color::hex("#fff"), Some(Color::WHITE));
        assert_eq!(
            Color::hex("#11223344"),
            Some(Color::rgba(0x11, 0x22, 0x33, 0x44))
        );
        assert_eq!(Color::hex("123456"), None);
        assert_eq!(Color::hex("#12"), None);
    }

    #[test]
    fn invisible_groups_are_dropped() {
        let mut s = Scene::new(Size::new(10.0, 10.0));
        s.with_opacity(0.0, |s| s.push(Op::PopOpacity));
        assert!(s.ops().is_empty());
        s.with_opacity(0.5, |s| s.push(Op::PopOpacity));
        assert_eq!(s.ops().len(), 3);
    }
}

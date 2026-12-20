//! Materials and corner radii (`widget_corner.h`).

use lume_geometry::{Point, Rect, Size};
use lume_scene::{Acrylic, Material, Op, Optics, PathEl, Scene};

/// A widget's panel, by the number the original saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WidgetMaterial {
    /// Just the content on the wallpaper.
    #[default]
    None,
    Liquid,
    Frosted,
    Acrylic,
    /// 普通: an opaque panel in the widget's panel colour (panel widgets).
    Solid,
}

impl WidgetMaterial {
    pub fn from_code(code: i64) -> Option<Self> {
        Some(match code {
            0 => Self::None,
            1 => Self::Liquid,
            2 => Self::Frosted,
            3 => Self::Acrylic,
            4 => Self::Solid,
            _ => return None,
        })
    }

    pub fn code(self) -> i64 {
        match self {
            Self::None => 0,
            Self::Liquid => 1,
            Self::Frosted => 2,
            Self::Acrylic => 3,
            Self::Solid => 4,
        }
    }

    pub fn scene(self) -> Option<Material> {
        match self {
            Self::None | Self::Solid => None,
            Self::Liquid => Some(Material::LiquidGlass),
            Self::Frosted => Some(Material::Frosted),
            Self::Acrylic => Some(Material::Acrylic(Acrylic::default())),
        }
    }
}

/// The corner radius a widget gets when the user chose none.
pub const DEFAULT_RADIUS: f32 = 22.0;

/// A resizable panel's corners: 22 DIP, growing a little with large cards.
pub fn panel_radius(size: Size) -> f32 {
    let natural = DEFAULT_RADIUS.max((size.width * 0.064_705_88).min(size.height * 0.061_111_11));
    natural.clamp(0.0, size.width.min(size.height) / 2.0)
}

/// A strip's corners: 22 DIP at 100 %, scaled with it.
pub fn scaled_radius(scale: f32, size: Size) -> f32 {
    (DEFAULT_RADIUS * scale).min(size.width.min(size.height) / 2.0)
}

/// The panel under a widget's content, when it has one.
pub fn backdrop(scene: &mut Scene, size: Size, material: WidgetMaterial, radius: f32) {
    if let Some(material) = material.scene() {
        scene.push(Op::Backdrop {
            rect: Rect::new(0.0, 0.0, size.width, size.height),
            radius,
            material,
            optics: Optics::Widget,
        });
    }
}

/// A point `r` from `c` at `degrees` clockwise from 12 o'clock.
pub fn polar(c: Point, r: f32, degrees: f32) -> Point {
    let a = degrees.to_radians();
    Point::new(c.x + a.sin() * r, c.y - a.cos() * r)
}

/// An arc from `from` to `to` degrees (clockwise from 12 o'clock) as cubic
/// Béziers of at most 90° each, starting where the path already is.
fn arc(path: &mut Vec<PathEl>, c: Point, r: f32, from: f32, to: f32) {
    let steps = ((to - from).abs() / 90.0).ceil().max(1.0) as usize;
    let sweep = (to - from) / steps as f32;
    // Control distance for a circular arc of `sweep` degrees.
    let k = 4.0 / 3.0 * (sweep.to_radians() / 4.0).tan() * r;
    for i in 0..steps {
        let (a, b) = (from + sweep * i as f32, from + sweep * (i + 1) as f32);
        let (p0, p3) = (polar(c, r, a), polar(c, r, b));
        // Tangents clockwise: (cos, sin) at angle a.
        let t = |deg: f32| {
            let x = deg.to_radians();
            (x.cos(), x.sin())
        };
        let (t0, t3) = (t(a), t(b));
        path.push(PathEl::CubicTo(
            Point::new(p0.x + t0.0 * k, p0.y + t0.1 * k),
            Point::new(p3.x - t3.0 * k, p3.y - t3.1 * k),
            p3,
        ));
    }
}

/// A ring segment between radii `inner` and `outer` (a full ring at 360°).
pub fn ring(c: Point, inner: f32, outer: f32, from: f32, to: f32) -> Vec<PathEl> {
    let mut p = vec![PathEl::MoveTo(polar(c, outer, from))];
    arc(&mut p, c, outer, from, to);
    if (to - from).abs() >= 360.0 {
        // A full ring: the inner circle as its own figure, the other way round.
        p.push(PathEl::Close);
        p.push(PathEl::MoveTo(polar(c, inner, to)));
    } else {
        p.push(PathEl::LineTo(polar(c, inner, to)));
    }
    arc(&mut p, c, inner, to, from);
    p.push(PathEl::Close);
    p
}

/// A filled polygon.
pub fn polygon(points: &[Point]) -> Vec<PathEl> {
    let mut p: Vec<PathEl> = points
        .iter()
        .enumerate()
        .map(|(i, pt)| {
            if i == 0 {
                PathEl::MoveTo(*pt)
            } else {
                PathEl::LineTo(*pt)
            }
        })
        .collect();
    p.push(PathEl::Close);
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_and_radii() {
        for code in 0..5 {
            assert_eq!(WidgetMaterial::from_code(code).unwrap().code(), code);
        }
        assert_eq!(WidgetMaterial::from_code(5), None);
        assert_eq!(panel_radius(Size::new(190.0, 190.0)), 22.0);
        assert!((panel_radius(Size::new(720.0, 720.0)) - 44.0).abs() < 0.01);
        assert_eq!(panel_radius(Size::new(30.0, 30.0)), 15.0);
        assert_eq!(scaled_radius(2.0, Size::new(800.0, 380.0)), 44.0);
    }

    #[test]
    fn arcs_end_where_they_should() {
        let c = Point::new(10.0, 10.0);
        let r = ring(c, 4.0, 5.0, 45.0, 285.0);
        let PathEl::CubicTo(_, _, end) = r[3] else {
            panic!("three curves for 240°");
        };
        let want = polar(c, 5.0, 285.0);
        assert!((end.x - want.x).abs() < 1e-4 && (end.y - want.y).abs() < 1e-4);
        assert_eq!(polar(c, 5.0, 90.0), Point::new(15.0, 10.0));
    }
}

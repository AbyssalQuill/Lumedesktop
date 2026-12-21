//! The island's outline: a capsule that morphs into the attached shape,
//! which hangs from the screen's top edge with concave shoulders and
//! rounded lower corners (`island_shape.h`).
//!
//! The original rasterized a signed distance per pixel for every frame.
//! Here the outline is a path of four Béziers whose points blend between
//! the two shapes, so the platform fills it with antialiasing and nothing
//! is rasterized on the CPU; the distance survives for hit testing.

use lume_geometry::{Point, Size};
use lume_scene::PathEl;

/// Circle-to-Bézier handle length.
const K: f32 = 0.552_284_8;

/// Height the radius blends from (the compact capsule) …
pub const COMPACT_HEIGHT: f32 = 34.0;
/// … to (the expanded media card).
pub const EXPANDED_HEIGHT: f32 = 182.0;

pub fn shoulder(height: f32) -> f32 {
    (height * 0.25).min(10.0)
}

pub fn lower_radius(height: f32) -> f32 {
    (height * 0.25).min(28.0)
}

/// The floating capsule's corner radius: half the height while compact,
/// easing to 30 as the island opens.
pub fn radius(size: Size) -> f32 {
    let h = size.height;
    let e = ((h - COMPACT_HEIGHT) / (EXPANDED_HEIGHT - COMPACT_HEIGHT)).clamp(0.0, 1.0);
    (h / 2.0 + (30.0 - h / 2.0) * e)
        .min(h / 2.0)
        .min(size.width / 2.0)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_point(a: Point, b: Point, t: f32) -> Point {
    Point::new(lerp(a.x, b.x, t), lerp(a.y, b.y, t))
}

/// The outline at `mix` (0 capsule, 1 attached), in island coordinates.
pub fn outline(size: Size, mix: f32) -> Vec<PathEl> {
    let (w, h) = (size.width, size.height);
    let m = mix.clamp(0.0, 1.0);
    let r = radius(size);
    let s = shoulder(h) * m;
    let full = shoulder(h);
    // Top-left corner: the capsule's convex arc, or the shoulder's concave
    // one. Both leave the top edge level and meet the side upright, so the
    // blend stays smooth.
    let a = lerp_point(Point::new(r, 0.0), Point::new(0.0, 0.0), m);
    let c1 = lerp_point(Point::new(r - K * r, 0.0), Point::new(K * full, 0.0), m);
    let c2 = lerp_point(
        Point::new(0.0, r - K * r),
        Point::new(full, full - K * full),
        m,
    );
    let b = lerp_point(Point::new(0.0, r), Point::new(full, full), m);
    // Lower corners: from the capsule's radius to the attached one.
    let rb = lerp(r, lower_radius(h), m).min(h - b.y);
    let x = s;
    let flip = |p: Point| Point::new(w - p.x, p.y);
    let c = Point::new(x, h - rb);
    let d = Point::new(x + rb, h);
    let cd1 = Point::new(x, h - rb + K * rb);
    let cd2 = Point::new(x + rb - K * rb, h);
    vec![
        PathEl::MoveTo(a),
        PathEl::LineTo(flip(a)),
        PathEl::CubicTo(flip(c1), flip(c2), flip(b)),
        PathEl::LineTo(flip(c)),
        PathEl::CubicTo(flip(cd1), flip(cd2), flip(d)),
        PathEl::LineTo(d),
        PathEl::CubicTo(cd2, cd1, c),
        PathEl::LineTo(b),
        PathEl::CubicTo(c2, c1, a),
        PathEl::Close,
    ]
}

/// Signed distance to the attached shape; negative is inside
/// (`AttachedShapeDistance`).
fn attached(x: f32, y: f32, w: f32, h: f32, shoulder: f32, radius: f32) -> f32 {
    let bounds = (-x).max(x - w).max(-y).max(y - h);
    if y < shoulder {
        if x < shoulder {
            return bounds.max(shoulder - x.hypot(y - shoulder));
        }
        if x > w - shoulder {
            return bounds.max(shoulder - (x - w).hypot(y - shoulder));
        }
        return bounds;
    }
    if y > h - radius {
        if x < shoulder + radius {
            return bounds.max((x - shoulder - radius).hypot(y - h + radius) - radius);
        }
        if x > w - shoulder - radius {
            return bounds.max((x - w + shoulder + radius).hypot(y - h + radius) - radius);
        }
    }
    bounds.max(shoulder - x).max(x - w + shoulder)
}

/// Whether `p` (island coordinates) is inside the outline at `mix`
/// (`MorphShapeDistance`).
pub fn contains(size: Size, mix: f32, p: Point) -> bool {
    let (w, h) = (size.width, size.height);
    let r = radius(size);
    let qx = (p.x - w / 2.0).abs() - w / 2.0 + r;
    let qy = (p.y - h / 2.0).abs() - h / 2.0 + r;
    let capsule = qx.max(qy).min(0.0) + qx.max(0.0).hypot(qy.max(0.0)) - r;
    let hanging = attached(p.x, p.y, w, h, shoulder(h), lower_radius(h));
    capsule + (hanging - capsule) * mix.clamp(0.0, 1.0) <= 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn points(path: &[PathEl]) -> Vec<Point> {
        path.iter()
            .filter_map(|e| match *e {
                PathEl::MoveTo(p) | PathEl::LineTo(p) | PathEl::CubicTo(_, _, p) => Some(p),
                PathEl::Close => None,
            })
            .collect()
    }

    #[test]
    fn the_capsule_is_round_and_the_attached_shape_spans_the_top() {
        let size = Size::new(236.0, 34.0);
        let capsule = points(&outline(size, 0.0));
        assert_eq!(capsule[0], Point::new(17.0, 0.0));
        assert!(
            capsule
                .iter()
                .all(|p| p.x >= 0.0 && p.x <= 236.0 && p.y >= 0.0 && p.y <= 34.0)
        );
        let hanging = points(&outline(size, 1.0));
        assert_eq!(
            hanging[0],
            Point::new(0.0, 0.0),
            "the shoulder starts at the corner"
        );
        assert_eq!(hanging[1], Point::new(236.0, 0.0));
        assert!(
            hanging.iter().any(|p| *p == Point::new(8.5, 8.5)),
            "shoulder is h/4"
        );
    }

    #[test]
    fn hit_testing_follows_the_morph() {
        let size = Size::new(236.0, 34.0);
        // The capsule's corner is empty; the attached top edge is not.
        assert!(!contains(size, 0.0, Point::new(1.0, 1.0)));
        assert!(contains(size, 1.0, Point::new(5.0, 0.5)));
        // The shoulder's hollow is outside the attached shape.
        assert!(!contains(size, 1.0, Point::new(1.0, 7.0)));
        assert!(contains(size, 0.0, Point::new(118.0, 17.0)));
        assert!(contains(size, 0.5, Point::new(118.0, 17.0)));
    }

    #[test]
    fn the_radius_opens_from_half_height_to_thirty() {
        assert_eq!(radius(Size::new(236.0, 34.0)), 17.0);
        assert_eq!(radius(Size::new(372.0, 182.0)), 30.0);
        assert_eq!(radius(Size::new(120.0, 30.0)), 15.0);
    }
}

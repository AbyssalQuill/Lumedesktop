//! Plain 2D geometry in logical pixels (DIPs).
//!
//! Every layout in Lume is computed in logical pixels and only converted to
//! physical pixels at the platform boundary with [`Scale`]. Types are `Copy`
//! and allocation free so they can be used freely in per-frame code.

use std::ops::{Add, Mul, Sub};

/// A point in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const ZERO: Self = Self::new(0.0, 0.0);

    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn distance(self, other: Self) -> f32 {
        (self - other).length()
    }
}

/// A displacement in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vector {
    pub dx: f32,
    pub dy: f32,
}

impl Vector {
    pub const fn new(dx: f32, dy: f32) -> Self {
        Self { dx, dy }
    }

    pub fn length(self) -> f32 {
        self.dx.hypot(self.dy)
    }
}

impl Add<Vector> for Point {
    type Output = Point;
    fn add(self, v: Vector) -> Point {
        Point::new(self.x + v.dx, self.y + v.dy)
    }
}

impl Sub for Point {
    type Output = Vector;
    fn sub(self, other: Point) -> Vector {
        Vector::new(self.x - other.x, self.y - other.y)
    }
}

impl Mul<f32> for Vector {
    type Output = Vector;
    fn mul(self, k: f32) -> Vector {
        Vector::new(self.dx * k, self.dy * k)
    }
}

/// A size in logical pixels. Negative sizes are clamped to zero by [`Size::new`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

impl Size {
    pub const ZERO: Self = Self {
        width: 0.0,
        height: 0.0,
    };

    pub fn new(width: f32, height: f32) -> Self {
        Self {
            width: width.max(0.0),
            height: height.max(0.0),
        }
    }

    pub fn square(side: f32) -> Self {
        Self::new(side, side)
    }

    pub fn is_empty(self) -> bool {
        self.width <= 0.0 || self.height <= 0.0
    }
}

/// Distances from each edge, used for padding and safe areas.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Insets {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Insets {
    pub const fn uniform(v: f32) -> Self {
        Self {
            left: v,
            top: v,
            right: v,
            bottom: v,
        }
    }

    pub const fn symmetric(horizontal: f32, vertical: f32) -> Self {
        Self {
            left: horizontal,
            top: vertical,
            right: horizontal,
            bottom: vertical,
        }
    }
}

/// An axis-aligned rectangle in logical pixels, stored as origin + size.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub origin: Point,
    pub size: Size,
}

impl Rect {
    pub const ZERO: Self = Self {
        origin: Point::ZERO,
        size: Size::ZERO,
    };

    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            origin: Point::new(x, y),
            size: Size::new(width, height),
        }
    }

    pub fn from_center(center: Point, size: Size) -> Self {
        Self::new(
            center.x - size.width / 2.0,
            center.y - size.height / 2.0,
            size.width,
            size.height,
        )
    }

    pub fn x(self) -> f32 {
        self.origin.x
    }
    pub fn y(self) -> f32 {
        self.origin.y
    }
    pub fn width(self) -> f32 {
        self.size.width
    }
    pub fn height(self) -> f32 {
        self.size.height
    }
    pub fn right(self) -> f32 {
        self.origin.x + self.size.width
    }
    pub fn bottom(self) -> f32 {
        self.origin.y + self.size.height
    }

    pub fn center(self) -> Point {
        Point::new(
            self.origin.x + self.size.width / 2.0,
            self.origin.y + self.size.height / 2.0,
        )
    }

    /// Half-open containment: the right and bottom edges are outside.
    pub fn contains(self, p: Point) -> bool {
        p.x >= self.x() && p.x < self.right() && p.y >= self.y() && p.y < self.bottom()
    }

    pub fn inset(self, insets: Insets) -> Self {
        Self::new(
            self.x() + insets.left,
            self.y() + insets.top,
            self.width() - insets.left - insets.right,
            self.height() - insets.top - insets.bottom,
        )
    }

    pub fn outset(self, by: f32) -> Self {
        self.inset(Insets::uniform(-by))
    }

    pub fn translate(self, v: Vector) -> Self {
        Self {
            origin: self.origin + v,
            size: self.size,
        }
    }

    pub fn intersects(self, other: Self) -> bool {
        self.x() < other.right()
            && other.x() < self.right()
            && self.y() < other.bottom()
            && other.y() < self.bottom()
    }

    pub fn union(self, other: Self) -> Self {
        let x = self.x().min(other.x());
        let y = self.y().min(other.y());
        Self::new(
            x,
            y,
            self.right().max(other.right()) - x,
            self.bottom().max(other.bottom()) - y,
        )
    }

    /// Linear interpolation between two rects (used by morph animations).
    pub fn lerp(self, to: Self, t: f32) -> Self {
        let l = |a: f32, b: f32| a + (b - a) * t;
        Self::new(
            l(self.x(), to.x()),
            l(self.y(), to.y()),
            l(self.width(), to.width()),
            l(self.height(), to.height()),
        )
    }
}

/// An integer rectangle in physical pixels, as the OS reports monitors and windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct PhysicalRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Device scale factor: physical pixels per logical pixel (1.0 at 96 DPI on Windows).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scale(pub f32);

impl Default for Scale {
    fn default() -> Self {
        Self(1.0)
    }
}

impl Scale {
    pub const IDENTITY: Self = Self(1.0);

    pub fn from_dpi(dpi: u32) -> Self {
        Self(dpi as f32 / 96.0)
    }

    pub fn to_physical(self, r: Rect) -> PhysicalRect {
        let k = self.0;
        let x0 = (r.x() * k).round();
        let y0 = (r.y() * k).round();
        let x1 = (r.right() * k).round();
        let y1 = (r.bottom() * k).round();
        PhysicalRect {
            x: x0 as i32,
            y: y0 as i32,
            width: (x1 - x0).max(0.0) as u32,
            height: (y1 - y0).max(0.0) as u32,
        }
    }

    pub fn to_logical(self, r: PhysicalRect) -> Rect {
        let k = self.0;
        Rect::new(
            r.x as f32 / k,
            r.y as f32 / k,
            r.width as f32 / k,
            r.height as f32 / k,
        )
    }
}

/// Which screen edge something is attached to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Edge {
    Left,
    Top,
    Right,
    #[default]
    Bottom,
}

impl Edge {
    /// Whether items along this edge are laid out horizontally.
    pub fn is_horizontal(self) -> bool {
        matches!(self, Edge::Top | Edge::Bottom)
    }
}

/// The part of `work` on the screen side of `anchor`, `gap` away from it
/// (the original's `dock_popup_bounds.h`).
pub fn space_beside(work: Rect, anchor: Rect, edge: Edge, gap: f32) -> Rect {
    let (mut l, mut t, mut r, mut b) = (work.x(), work.y(), work.right(), work.bottom());
    match edge {
        Edge::Top => t = (anchor.bottom() + gap).clamp(t, b),
        Edge::Left => l = (anchor.right() + gap).clamp(l, r),
        Edge::Right => r = (anchor.x() - gap).clamp(l, r),
        Edge::Bottom => b = (anchor.y() - gap).clamp(t, b),
    }
    Rect::new(l, t, r - l, b - t)
}

/// Where a popup of `size` goes in `space`: against the dock, centered on
/// `anchor` along it, kept inside.
pub fn popup_origin(space: Rect, anchor: Rect, edge: Edge, size: Size) -> Point {
    let c = anchor.center();
    let x = match edge {
        Edge::Left => space.x(),
        Edge::Right => space.right() - size.width,
        _ => c.x - size.width / 2.0,
    };
    let y = match edge {
        Edge::Top => space.y(),
        Edge::Bottom => space.bottom() - size.height,
        _ => c.y - size.height / 2.0,
    };
    Point::new(
        x.clamp(space.x(), (space.right() - size.width).max(space.x())),
        y.clamp(space.y(), (space.bottom() - size.height).max(space.y())),
    )
}

/// The band of a monitor that summons a dock on `edge`, and whether the
/// pointer must rest there first (`dock_summon_edge.h`): the outermost
/// pixel row, or, where the taskbar holds that edge, four rows just inside
/// the work area, so the taskbar keeps all of its own.
pub fn edge_band(bounds: Rect, work: Rect, edge: Edge) -> (Rect, bool) {
    let occupied = !work.size.is_empty()
        && match edge {
            Edge::Bottom => work.bottom() < bounds.bottom(),
            Edge::Top => work.y() > bounds.y(),
            Edge::Left => work.x() > bounds.x(),
            Edge::Right => work.right() < bounds.right(),
        };
    let (r, depth) = if occupied { (work, 4.0) } else { (bounds, 1.0) };
    let band = match edge {
        Edge::Bottom => Rect::new(r.x(), r.bottom() - depth, r.width(), depth),
        Edge::Top => Rect::new(r.x(), r.y(), r.width(), depth),
        Edge::Left => Rect::new(r.x(), r.y(), depth, r.height()),
        Edge::Right => Rect::new(r.right() - depth, r.y(), depth, r.height()),
    };
    (band, occupied)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summon_band_leaves_the_taskbar_alone() {
        let screen = Rect::new(0.0, 0.0, 1920.0, 1080.0);
        let (band, rest) = edge_band(screen, screen, Edge::Bottom);
        assert_eq!((band, rest), (Rect::new(0.0, 1079.0, 1920.0, 1.0), false));
        assert!(band.contains(Point::new(500.0, 1079.0)));
        let work = Rect::new(0.0, 0.0, 1920.0, 1032.0);
        let (band, rest) = edge_band(screen, work, Edge::Bottom);
        assert_eq!((band, rest), (Rect::new(0.0, 1028.0, 1920.0, 4.0), true));
        // The taskbar at the bottom does not hold the left edge.
        let (band, rest) = edge_band(screen, work, Edge::Left);
        assert_eq!((band, rest), (Rect::new(0.0, 0.0, 1.0, 1080.0), false));
    }

    #[test]
    fn rect_contains_is_half_open() {
        let r = Rect::new(0.0, 0.0, 10.0, 10.0);
        assert!(r.contains(Point::new(0.0, 0.0)));
        assert!(r.contains(Point::new(9.99, 9.99)));
        assert!(!r.contains(Point::new(10.0, 5.0)));
    }

    #[test]
    fn scale_round_trips_whole_pixels() {
        let s = Scale::from_dpi(144);
        let r = Rect::new(10.0, 20.0, 64.0, 48.0);
        let p = s.to_physical(r);
        assert_eq!(
            p,
            PhysicalRect {
                x: 15,
                y: 30,
                width: 96,
                height: 72
            }
        );
        assert_eq!(s.to_logical(p), r);
    }

    #[test]
    fn negative_size_is_clamped() {
        assert!(Size::new(-1.0, 4.0).is_empty());
        assert!(
            Rect::new(0.0, 0.0, 4.0, 4.0)
                .inset(Insets::uniform(3.0))
                .size
                .is_empty()
        );
    }

    #[test]
    fn union_and_lerp() {
        let a = Rect::new(0.0, 0.0, 10.0, 10.0);
        let b = Rect::new(20.0, 5.0, 10.0, 10.0);
        assert_eq!(a.union(b), Rect::new(0.0, 0.0, 30.0, 15.0));
        assert_eq!(a.lerp(b, 0.5), Rect::new(10.0, 2.5, 10.0, 10.0));
        assert!(!a.intersects(b));
    }
}

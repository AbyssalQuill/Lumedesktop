//! Fixed sizes and pure layout math, copied from the original
//! (`platform/windows/dock/dock_window.h:91-95`, `dock_window.cpp:117-152,
//! 517-557`). Everything is in dock DIPs: the whole dock is laid out as if
//! it sat on the bottom edge, then [`Frame`] maps it onto the real edge and
//! zoom.

use lume_geometry::{Edge, Point, Rect, Size};

use crate::prefs::Anchor;

/// Thickness of the glass plate.
pub const BAR: f32 = 100.0;
/// Icon size at rest.
pub const ICON: f32 = 58.0;
/// Gap below (and above) icons inside the plate: 21 + 58 + 21 = 100.
pub const ICON_BOTTOM: f32 = 21.0;
/// Plate padding at both ends.
pub const PADDING: f32 = 24.0;
pub const CORNER_RADIUS: f32 = 34.0;
/// Transparent room above the plate for magnified icons and labels.
pub const HEADROOM: f32 = 72.0;
/// Plate to the work-area edge.
pub const MARGIN: f32 = 10.0;
pub const MAX_SCALE: f32 = 1.5;
/// Magnification reach, in icon pitches.
pub const REACH: f32 = 2.8;
/// Extra overlay length beyond the resting plate, for magnification.
pub const EXTRA_LENGTH: f32 = 200.0;
/// Depth used to position the surface against the work area.
pub const BASE_DEPTH: f32 = HEADROOM + BAR + MARGIN;
/// Full surface depth; the part past `BASE_DEPTH` holds reflections.
pub const SURFACE_DEPTH: f32 = BASE_DEPTH + ICON * MAX_SCALE;
/// Bottom of the icons.
pub const BASELINE: f32 = HEADROOM + BAR - ICON_BOTTOM;
/// Hover stays alive from this line down once an item is hovered.
pub const HOVER_TOP: f32 = HEADROOM - ICON * 0.5;
/// Bottom of the plate.
pub const PLATE_BOTTOM: f32 = HEADROOM + BAR;

/// Pointer travel before a press becomes a drag.
pub const DRAG_THRESHOLD: f32 = 7.0;
/// A dragged icon this far beyond the plate is removed on release.
pub const REMOVE_DISTANCE: f32 = 36.0;
pub const DRAG_SCALE: f32 = 1.12;
pub const DRAG_LIFT: f32 = 12.0;
/// A drop target app grows to this.
pub const OPEN_SCALE: f32 = 1.14;
pub const OPEN_LIFT: f32 = 4.0;
/// New icons pop in from this scale.
pub const POP_IN: f32 = 0.3;
/// Share of an app icon (centered) where dropped files open with the app.
pub const OPEN_ZONE: f32 = 0.68;
/// Hovering a running drop target this long brings its window forward.
pub const SPRING_LOAD: f64 = 0.65;
/// Launchpad drags hit the plate inflated by this much across the dock.
pub const DROP_SLOP: f32 = 24.0;
/// Hover survives leaving the hit region this long (crossing gaps, #108).
pub const LEAVE_GRACE: f64 = 0.065;
/// Frames closer together than this are skipped (240 Hz cap so 144/165/240 Hz
/// displays pace cleanly with `DwmFlush` without dropping every second frame).
pub const MIN_FRAME: f64 = 1.0 / 240.0;

pub const RECYCLE_ABSORB: f64 = 0.210;
pub const RECYCLE_SETTLE: f64 = 0.200;
pub const RECYCLE_REDUCED: f64 = 0.150;

/// Width an item takes in the row.
pub fn item_width(separator: bool, scale: f32) -> f32 {
    if separator { 1.0 } else { ICON * scale }
}

/// Length of the resting plate.
pub fn rest_length(separators: impl Iterator<Item = bool>, spacing: f32) -> f32 {
    let mut len = PADDING * 2.0;
    for (i, sep) in separators.enumerate() {
        len += item_width(sep, 1.0) + if i > 0 { spacing } else { 0.0 };
    }
    len
}

/// Icon scale at `distance` DIPs from the pointer, in rest coordinates:
/// `1 + 0.5·(1 − t²)²` with `t = d / pitch / 2.8`.
pub fn magnification(distance: f32, spacing: f32) -> f32 {
    let t = distance / (ICON + spacing) / REACH;
    if t >= 1.0 {
        return 1.0;
    }
    let f = 1.0 - t * t;
    1.0 + (MAX_SCALE - 1.0) * f * f
}

/// Shrinks the dock on small screens (`core/window/screen_fit.cpp:14-18`).
pub fn fit_scale(size: Size) -> f32 {
    (size.width / 2048.0)
        .min(size.height / 1152.0)
        .clamp(0.7, 1.0)
}

/// Left edge of the plate inside the surface for a plate of `bar` length.
pub fn anchor_left(anchor: Anchor, offset_percent: u32, surface: f32, bar: f32) -> f32 {
    let edge = (surface - bar).max(0.0);
    let center = edge / 2.0;
    let p = offset_percent.min(50) as f32 / 50.0;
    match anchor {
        Anchor::Center => center,
        Anchor::Start => center * p,
        Anchor::End => edge - center * p,
    }
}

/// The dock's surface on its monitor and the mapping between dock DIPs and
/// surface scene units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub edge: Edge,
    /// Logical pixels per dock DIP.
    pub zoom: f32,
    /// Surface length along the edge, in dock DIPs.
    pub length: f32,
    /// Surface bounds in virtual-desktop logical pixels.
    pub bounds: Rect,
}

/// Inputs to [`Frame::place`].
#[derive(Debug, Clone, Copy)]
pub struct Placement {
    pub edge: Edge,
    pub work_area: Rect,
    pub monitor_size: Size,
    pub icon_scale: u32,
    pub rest_length: f32,
    pub spacing: f32,
    pub anchor: Anchor,
    pub offset_percent: u32,
    /// Logical pixels; not zoomed.
    pub edge_offset: f32,
}

impl Frame {
    pub fn place(p: Placement) -> Self {
        let horizontal = p.edge.is_horizontal();
        let (start, available) = if horizontal {
            (p.work_area.x(), p.work_area.width())
        } else {
            (p.work_area.y(), p.work_area.height())
        };
        let mut zoom = (p.icon_scale as f32 / 100.0 * fit_scale(p.monitor_size)).max(0.5);
        let needed = p.rest_length + ICON + p.spacing;
        if needed * zoom > available {
            zoom = available / needed;
        }
        let length = (p.rest_length + EXTRA_LENGTH + ICON + p.spacing).min(available / zoom);
        let (along, depth, base) = (length * zoom, SURFACE_DEPTH * zoom, BASE_DEPTH * zoom);
        let space = available - along;
        let toward = space * p.offset_percent.min(50) as f32 / 100.0;
        let pos = start
            + match p.anchor {
                Anchor::Center => space / 2.0,
                Anchor::Start => toward,
                Anchor::End => space - toward,
            };
        let w = p.work_area;
        let flipped = depth - base;
        let bounds = match p.edge {
            Edge::Bottom => Rect::new(
                pos,
                (w.bottom() - base - p.edge_offset).max(w.y()),
                along,
                depth,
            ),
            Edge::Top => Rect::new(pos, w.y() + p.edge_offset - flipped, along, depth),
            Edge::Right => Rect::new(
                (w.right() - base - p.edge_offset).max(w.x()),
                pos,
                depth,
                along,
            ),
            Edge::Left => Rect::new(w.x() + p.edge_offset - flipped, pos, depth, along),
        };
        Self {
            edge: p.edge,
            zoom,
            length,
            bounds,
        }
    }

    /// Surface size in scene units (dock DIPs, rotated for vertical edges).
    pub fn scene_size(&self) -> Size {
        if self.edge.is_horizontal() {
            Size::new(self.length, SURFACE_DEPTH)
        } else {
            Size::new(SURFACE_DEPTH, self.length)
        }
    }

    /// Dock DIP rect (bottom-edge model) → scene rect.
    pub fn rect(&self, r: Rect) -> Rect {
        let d = SURFACE_DEPTH;
        match self.edge {
            Edge::Bottom => r,
            Edge::Top => Rect::new(r.x(), d - r.bottom(), r.width(), r.height()),
            Edge::Left => Rect::new(d - r.bottom(), r.x(), r.height(), r.width()),
            Edge::Right => Rect::new(r.y(), r.x(), r.height(), r.width()),
        }
    }

    pub fn point(&self, p: Point) -> Point {
        self.rect(Rect::new(p.x, p.y, 0.0, 0.0)).origin
    }

    /// Scene point → dock DIP point.
    pub fn model(&self, p: Point) -> Point {
        let d = SURFACE_DEPTH;
        match self.edge {
            Edge::Bottom => p,
            Edge::Top => Point::new(p.x, d - p.y),
            Edge::Left => Point::new(p.y, d - p.x),
            Edge::Right => Point::new(p.y, p.x),
        }
    }

    /// Scene rect → virtual-desktop logical pixels.
    pub fn to_screen(&self, r: Rect) -> Rect {
        Rect::new(
            self.bounds.x() + r.x() * self.zoom,
            self.bounds.y() + r.y() * self.zoom,
            r.width() * self.zoom,
            r.height() * self.zoom,
        )
    }

    /// Virtual-desktop logical point → scene point.
    pub fn from_screen(&self, p: Point) -> Point {
        Point::new(
            (p.x - self.bounds.x()) / self.zoom,
            (p.y - self.bounds.y()) / self.zoom,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constants_match_the_original() {
        assert_eq!(BASE_DEPTH, 182.0);
        assert_eq!(SURFACE_DEPTH, 269.0);
        assert_eq!(BASELINE, 151.0);
        assert_eq!(HOVER_TOP, 43.0);
    }

    #[test]
    fn magnification_reaches_two_neighbours() {
        assert_eq!(magnification(0.0, 10.0), 1.5);
        let pitch = ICON + 10.0;
        assert!(magnification(pitch, 10.0) > 1.3);
        assert!(magnification(2.0 * pitch, 10.0) > 1.05);
        assert!(magnification(3.0 * pitch, 10.0) < 1.01);
    }

    #[test]
    fn bottom_dock_sits_ten_dips_above_the_work_area() {
        let f = Frame::place(Placement {
            edge: Edge::Bottom,
            work_area: Rect::new(0.0, 0.0, 2048.0, 1104.0),
            monitor_size: Size::new(2048.0, 1152.0),
            icon_scale: 100,
            rest_length: 600.0,
            spacing: 10.0,
            anchor: Anchor::Center,
            offset_percent: 0,
            edge_offset: 0.0,
        });
        assert_eq!(f.zoom, 1.0);
        let plate_bottom = f
            .to_screen(f.rect(Rect::new(0.0, 0.0, 1.0, PLATE_BOTTOM)))
            .bottom();
        assert_eq!(1104.0 - plate_bottom, MARGIN);
        assert_eq!(f.bounds.center().x, 1024.0);
    }

    #[test]
    fn edge_mapping_round_trips() {
        for edge in [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right] {
            let f = Frame {
                edge,
                zoom: 1.0,
                length: 800.0,
                bounds: Rect::new(0.0, 0.0, 1.0, 1.0),
            };
            let p = Point::new(123.0, 45.0);
            assert_eq!(f.model(f.point(p)), p, "{edge:?}");
        }
    }

    #[test]
    fn shrinks_to_fit() {
        let f = Frame::place(Placement {
            edge: Edge::Bottom,
            work_area: Rect::new(0.0, 0.0, 800.0, 600.0),
            monitor_size: Size::new(800.0, 648.0),
            icon_scale: 100,
            rest_length: 1200.0,
            spacing: 10.0,
            anchor: Anchor::Center,
            offset_percent: 0,
            edge_offset: 0.0,
        });
        assert!(f.zoom * (1200.0 + ICON + 10.0) <= 800.0 + 1e-3);
    }
}

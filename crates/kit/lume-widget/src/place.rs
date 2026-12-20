//! Positions. The original kept a widget's top-left corner in physical
//! screen pixels; Lume works in logical pixels (physical ÷ the monitor's
//! scale, origin included), so saved values pass through here.

use lume_geometry::{Point, Rect};
use lume_platform::Monitor;

fn physical_bounds(m: &Monitor) -> Rect {
    let k = m.scale.0;
    Rect::new(
        m.bounds.x() * k,
        m.bounds.y() * k,
        m.bounds.width() * k,
        m.bounds.height() * k,
    )
}

fn nearest(monitors: &[Monitor], inside: impl Fn(&Monitor) -> bool) -> Option<&Monitor> {
    monitors
        .iter()
        .find(|m| inside(m))
        .or_else(|| monitors.iter().find(|m| m.primary))
        .or_else(|| monitors.first())
}

/// A saved physical point → logical, by the monitor it is on.
pub fn to_logical(monitors: &[Monitor], physical: Point) -> Point {
    let k = nearest(monitors, |m| physical_bounds(m).contains(physical)).map_or(1.0, |m| m.scale.0);
    Point::new(physical.x / k, physical.y / k)
}

/// A logical point → physical for saving, rounded like the original's
/// integers and kept in its range.
pub fn to_physical(monitors: &[Monitor], logical: Point) -> (i32, i32) {
    let k = nearest(monitors, |m| m.bounds.contains(logical)).map_or(1.0, |m| m.scale.0);
    let clamp = |v: f32| (v * k).round().clamp(-32768.0, 32767.0) as i32;
    (clamp(logical.x), clamp(logical.y))
}

/// The part that must stay on some screen to be grabbed again: 32 DIP or
/// the whole widget if it is smaller (`clock_window_bounds.h`).
const GRIP: f32 = 32.0;

/// `rect` unchanged while a grip of it shows on any work area; otherwise
/// moved just far enough onto the nearest one (a monitor was unplugged,
/// or the work area shrank).
pub fn reachable(monitors: &[Monitor], rect: Rect) -> Rect {
    let (gx, gy) = (GRIP.min(rect.width()), GRIP.min(rect.height()));
    let shows = |w: Rect| {
        rect.right().min(w.right()) - rect.x().max(w.x()) >= gx
            && rect.bottom().min(w.bottom()) - rect.y().max(w.y()) >= gy
    };
    if monitors.iter().any(|m| shows(m.work_area)) {
        return rect;
    }
    let c = rect.center();
    let Some(m) = monitors
        .iter()
        .min_by(|a, b| distance(a.work_area, c).total_cmp(&distance(b.work_area, c)))
    else {
        return rect;
    };
    let w = m.work_area;
    let (gx, gy) = (gx.min(w.width()), gy.min(w.height()));
    let x = rect.x().clamp(w.x() - rect.width() + gx, w.right() - gx);
    let y = rect.y().clamp(w.y() - rect.height() + gy, w.bottom() - gy);
    Rect::new(x, y, rect.width(), rect.height())
}

fn distance(r: Rect, p: Point) -> f32 {
    let dx = (r.x() - p.x).max(p.x - r.right()).max(0.0);
    let dy = (r.y() - p.y).max(p.y - r.bottom()).max(0.0);
    dx * dx + dy * dy
}

/// The work area of the monitor a rect's center is on.
pub fn work_area(monitors: &[Monitor], rect: Rect) -> Option<Rect> {
    nearest(monitors, |m| m.bounds.contains(rect.center())).map(|m| m.work_area)
}

/// Centered on its monitor's work area; `vertical` false keeps the height.
pub fn centered(monitors: &[Monitor], rect: Rect, vertical: bool) -> Rect {
    let Some(w) = work_area(monitors, rect) else {
        return rect;
    };
    let x = w.x() + (w.width() - rect.width()) / 2.0;
    let y = if vertical {
        w.y() + (w.height() - rect.height()) / 2.0
    } else {
        rect.y()
    };
    Rect::new(x, y, rect.width(), rect.height())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lume_geometry::Scale;
    use lume_platform::MonitorId;

    fn monitor(x: f32, scale: f32, primary: bool) -> Monitor {
        Monitor {
            id: MonitorId(x as u64),
            identity: String::new(),
            bounds: Rect::new(x, 0.0, 1280.0, 720.0),
            work_area: Rect::new(x, 0.0, 1280.0, 680.0),
            scale: Scale(scale),
            primary,
        }
    }

    #[test]
    fn saved_points_round_trip_per_monitor() {
        // 150 % primary at the origin, a 100 % one at physical x 1920.
        let screens = [monitor(0.0, 1.5, true), monitor(1920.0, 1.0, false)];
        assert_eq!(
            to_logical(&screens, Point::new(789.0, 348.0)),
            Point::new(526.0, 232.0)
        );
        assert_eq!(to_physical(&screens, Point::new(526.0, 232.0)), (789, 348));
        assert_eq!(
            to_logical(&screens, Point::new(2000.0, 10.0)),
            Point::new(2000.0, 10.0)
        );
    }

    #[test]
    fn lost_widgets_come_back_with_a_grip() {
        let screens = [monitor(0.0, 1.0, true)];
        let fine = Rect::new(1260.0, 600.0, 200.0, 100.0);
        assert_eq!(
            reachable(&screens, Rect::new(1200.0, 600.0, 200.0, 100.0)),
            Rect::new(1200.0, 600.0, 200.0, 100.0)
        );
        let back = reachable(&screens, Rect::new(3000.0, 2000.0, 200.0, 100.0));
        assert_eq!(back, Rect::new(1248.0, 648.0, 200.0, 100.0));
        // 20 px showing is not enough to grab.
        assert_ne!(reachable(&screens, fine), fine);
    }

    #[test]
    fn centering() {
        let screens = [monitor(0.0, 1.0, true)];
        let r = Rect::new(10.0, 20.0, 200.0, 100.0);
        assert_eq!(
            centered(&screens, r, true),
            Rect::new(540.0, 290.0, 200.0, 100.0)
        );
        assert_eq!(
            centered(&screens, r, false),
            Rect::new(540.0, 20.0, 200.0, 100.0)
        );
    }
}

//! The genie: a window pouring into its dock icon, as strips.
//!
//! The geometry is the original's (`dock_genie_renderer.cpp:31-68`): the
//! side facing the dock narrows first, the window's far edge follows, and
//! both ends land on the icon with no velocity left. The original drew a
//! 96-row textured mesh from a snapshot it took inside the window's own
//! process. Here each row band is one strip of the live window, scaled by
//! the compositor, so no pixels are copied and nothing is injected (D42).

use lume_geometry::{Edge, Rect};

/// One band of the window: `source` in window units (0,0 at its top-left),
/// `target` in the space `window` and `icon` were given in, rounded to
/// whole units so neighbors meet without gaps.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Strip {
    pub source: Rect,
    pub target: Rect,
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn step(a: f32, b: f32, x: f32) -> f32 {
    ease((x - a) / (b - a))
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// One row of the mesh at depth `row` (0..1 across the window, along the
/// axis that points at the dock): its two cross-axis edges and its place
/// on the axis.
fn row(window: Rect, icon: Rect, edge: Edge, progress: f32, row: f32) -> (f32, f32, f32) {
    let side = !edge.is_horizontal();
    let reverse = matches!(edge, Edge::Top | Edge::Left);
    let (w, i) = (window, icon);
    let (cross, cross_len, icon_cross, icon_cross_len, start, extent, finish, icon_extent) = if side
    {
        (
            w.y(),
            w.height(),
            i.y(),
            i.height(),
            w.x(),
            w.width(),
            i.x(),
            i.width(),
        )
    } else {
        (
            w.x(),
            w.width(),
            i.x(),
            i.width(),
            w.y(),
            w.height(),
            i.y(),
            i.height(),
        )
    };
    let depth = if reverse { 1.0 - row } else { row };
    let gather = ease(progress / 0.52);
    let feed = ease((progress - 0.20) / 0.80);
    let along = lerp(depth, 1.0, feed);
    let neck = ease(step(0.13, 0.93, along));
    let mix = gather * neck;
    let lo = lerp(cross, icon_cross, mix);
    let hi = lerp(cross + cross_len, icon_cross + icon_cross_len, mix);
    let (far, lip) = if reverse {
        (start + extent, start)
    } else {
        (start, start + extent)
    };
    let (target_far, target_lip) = if reverse {
        (finish + icon_extent, finish)
    } else {
        (finish, finish + icon_extent)
    };
    // A window that overlaps its icon may reach past it: keep the rows in
    // order while the mouth travels back into the window.
    let travel = (target_lip - lip) * if reverse { -1.0 } else { 1.0 };
    let reach = lerp(
        feed,
        ease(progress / 0.64),
        (1.0 + travel / extent.max(1.0)).clamp(0.0, 1.0),
    );
    let axial = lerp(
        lerp(far, target_far, feed),
        lerp(lip, target_lip, reach),
        depth,
    );
    (lo, hi, axial)
}

/// Fills `out` with `count` strips of `window` (its visible frame) on the
/// way into `icon` at `progress` (0 = the window, 1 = in the icon), for a
/// dock on `edge`. Returns the opacity (the last 14 % fades out). Restoring
/// plays the same from 1 to 0.
pub fn genie(
    window: Rect,
    icon: Rect,
    edge: Edge,
    progress: f32,
    count: usize,
    out: &mut Vec<Strip>,
) -> f32 {
    out.clear();
    let p = progress.clamp(0.0, 1.0);
    let side = !edge.is_horizontal();
    let (length, cross_len) = if side {
        (window.width(), window.height())
    } else {
        (window.height(), window.width())
    };
    let count = count.max(1);
    let mut previous: Option<(f32, f32, f32, f32)> = None;
    for i in 0..=count {
        let r = i as f32 / count as f32;
        let (lo, hi, axial) = row(window, icon, edge, p, r);
        let here = (lo, hi, axial.round(), (r * length).round());
        if let Some((plo, phi, pa, ps)) = previous {
            let (a0, a1) = (pa.min(here.2), pa.max(here.2));
            let lo = f32::midpoint(plo, lo).round();
            let hi = f32::midpoint(phi, hi).round();
            if a1 > a0 && hi > lo && here.3 > ps {
                let (source, target) = if side {
                    (
                        Rect::new(ps, 0.0, here.3 - ps, cross_len),
                        Rect::new(a0, lo, a1 - a0, hi - lo),
                    )
                } else {
                    (
                        Rect::new(0.0, ps, cross_len, here.3 - ps),
                        Rect::new(lo, a0, hi - lo, a1 - a0),
                    )
                };
                out.push(Strip { source, target });
            }
        }
        previous = Some(here);
    }
    1.0 - ease((p - 0.86) / 0.14)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Rect = Rect {
        origin: lume_geometry::Point { x: 400.0, y: 100.0 },
        size: lume_geometry::Size {
            width: 800.0,
            height: 600.0,
        },
    };
    const ICON: Rect = Rect {
        origin: lume_geometry::Point { x: 900.0, y: 980.0 },
        size: lume_geometry::Size {
            width: 48.0,
            height: 48.0,
        },
    };

    #[test]
    fn starts_as_the_window_and_ends_in_the_icon() {
        let mut out = Vec::new();
        assert_eq!(genie(WINDOW, ICON, Edge::Bottom, 0.0, 60, &mut out), 1.0);
        assert_eq!(out.len(), 60);
        assert_eq!(out[0].target, Rect::new(400.0, 100.0, 800.0, 10.0));
        assert_eq!(out[59].target.bottom(), 700.0);
        assert_eq!(out[0].source, Rect::new(0.0, 0.0, 800.0, 10.0));
        for w in out.windows(2) {
            assert_eq!(w[0].target.bottom(), w[1].target.y(), "no gaps");
            assert_eq!(w[0].source.bottom(), w[1].source.y());
        }
        assert_eq!(genie(WINDOW, ICON, Edge::Bottom, 1.0, 60, &mut out), 0.0);
        for s in &out {
            assert!(s.target.x() >= ICON.x() - 0.5 && s.target.right() <= ICON.right() + 0.5);
            assert!(s.target.y() >= ICON.y() - 0.5 && s.target.bottom() <= ICON.bottom() + 0.5);
        }
    }

    #[test]
    fn the_side_facing_the_dock_narrows_first() {
        let mut out = Vec::new();
        genie(WINDOW, ICON, Edge::Bottom, 0.35, 60, &mut out);
        let (top, bottom) = (out[0].target, out[out.len() - 1].target);
        assert!(bottom.width() < top.width() / 2.0, "{top:?} {bottom:?}");
        assert!(bottom.bottom() > WINDOW.bottom(), "already pouring down");
        // A dock on the left pours to the left, narrowing vertically.
        let icon = Rect::new(8.0, 500.0, 48.0, 48.0);
        genie(WINDOW, icon, Edge::Left, 0.35, 60, &mut out);
        let (far, near) = (out[out.len() - 1].target, out[0].target);
        assert!(near.height() < far.height() / 2.0, "{far:?} {near:?}");
        assert!(near.x() < WINDOW.x());
    }
}

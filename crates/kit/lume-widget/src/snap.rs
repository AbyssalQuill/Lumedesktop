//! Snapping, the original's `widget-snap.js` policy as ported to
//! `core/widget/snap_geometry.h`: a widget's edges catch other widgets'
//! same edges (aligned), their opposite edges at an 8 DIP gap (side by
//! side), and the work area's edges, within 8 DIP; a caught axis lets go
//! after 12 DIP. Logical pixels throughout.

use lume_geometry::Rect;

use crate::edges::{BOTTOM, LEFT, RIGHT, TOP};

/// Space kept between two widgets snapped side by side.
pub const SPACING: f32 = 8.0;
const CATCH: f32 = 8.0;
const RELEASE: f32 = 12.0;
/// While resizing, only edges already this close count.
const RESIZE_CATCH: f32 = 2.0;

/// The best catch on one axis.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Match {
    pub active: bool,
    /// The widget's new position on this axis.
    pub origin: f32,
    delta: f32,
    gap: f32,
    center: f32,
    /// 0 aligned with a widget, 1 beside one, 2 the work area.
    priority: u8,
    /// The widget's own edge that caught.
    pub edge: u8,
    /// The other widget (index into the targets) and its edge; `None` for
    /// the work area.
    pub target: Option<(usize, u8)>,
}

impl Match {
    fn key(&self) -> (f32, u8, f32, f32) {
        (self.delta, self.priority, self.gap, self.center)
    }
}

/// One axis each; kept across the moves of one drag.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SnapState {
    pub horizontal: Match,
    pub vertical: Match,
}

impl SnapState {
    /// The widget's own edges that caught, for its guides.
    pub fn edges(&self) -> u8 {
        [self.horizontal, self.vertical]
            .iter()
            .filter(|m| m.active)
            .fold(0, |e, m| e | m.edge)
    }

    /// Other widgets' edges that caught, to light theirs too.
    pub fn partners(&self) -> impl Iterator<Item = (usize, u8)> + '_ {
        [self.horizontal, self.vertical]
            .into_iter()
            .filter(|m| m.active)
            .filter_map(|m| m.target)
    }
}

fn gap(a: f32, b: f32, c: f32, d: f32) -> f32 {
    0f32.max((c - b).max(a - d))
}

fn find(
    source: Rect,
    targets: &[Rect],
    area: Option<Rect>,
    horizontal: bool,
    edges: u8,
    threshold: f32,
    spacing: f32,
) -> Match {
    let mut best = Match::default();
    let (origin, length) = if horizontal {
        (source.x(), source.width())
    } else {
        (source.y(), source.height())
    };
    let (first, second) = if horizontal {
        (LEFT, RIGHT)
    } else {
        (TOP, BOTTOM)
    };
    let mut consider = |coordinate: f32,
                        trailing: bool,
                        priority: u8,
                        other: Rect,
                        edge: u8,
                        target: Option<(usize, u8)>| {
        let (a, b, c, d) = if horizontal {
            (source.y(), source.height(), other.y(), other.height())
        } else {
            (source.x(), source.width(), other.x(), other.width())
        };
        let lead = if trailing { length } else { 0.0 };
        let m = Match {
            active: true,
            origin: coordinate - lead,
            delta: (origin + lead - coordinate).abs(),
            gap: gap(a, a + b, c, c + d),
            center: (a + b / 2.0 - c - d / 2.0).abs(),
            priority,
            edge,
            target,
        };
        if m.delta > threshold || (priority != 2 && m.gap > spacing + 2.0) {
            return;
        }
        if !best.active || m.key().partial_cmp(&best.key()) == Some(std::cmp::Ordering::Less) {
            best = m;
        }
    };
    for edge in [first, second] {
        if edges & edge == 0 {
            continue;
        }
        let trailing = edge == second;
        for (index, target) in targets.iter().enumerate() {
            let (other, other_length) = if horizontal {
                (target.x(), target.width())
            } else {
                (target.y(), target.height())
            };
            let same = other + if trailing { other_length } else { 0.0 };
            consider(same, trailing, 0, *target, edge, Some((index, edge)));
            let beside = if trailing {
                other - spacing
            } else {
                other + other_length + spacing
            };
            let facing = if trailing { first } else { second };
            consider(beside, trailing, 1, *target, edge, Some((index, facing)));
        }
        if let Some(area) = area {
            let (start, extent) = if horizontal {
                (area.x(), area.width())
            } else {
                (area.y(), area.height())
            };
            consider(
                start + if trailing { extent } else { 0.0 },
                trailing,
                2,
                source,
                edge,
                None,
            );
        }
    }
    best
}

/// Where a dragged widget lands: each axis catches, or stays caught until
/// the pointer pulls it 12 DIP away.
pub fn resolve_move(source: Rect, targets: &[Rect], work: Rect, state: &mut SnapState) -> Rect {
    let all = LEFT | RIGHT | TOP | BOTTOM;
    if !state.horizontal.active || (source.x() - state.horizontal.origin).abs() > RELEASE {
        state.horizontal = find(source, targets, Some(work), true, all, CATCH, SPACING);
    }
    if !state.vertical.active || (source.y() - state.vertical.origin).abs() > RELEASE {
        state.vertical = find(source, targets, Some(work), false, all, CATCH, SPACING);
    }
    let x = if state.horizontal.active {
        state.horizontal.origin
    } else {
        source.x()
    };
    let y = if state.vertical.active {
        state.vertical.origin
    } else {
        source.y()
    };
    Rect::new(x, y, source.width(), source.height())
}

/// The edges a resize has brought onto another widget's, for guides only.
pub fn detect_resize(source: Rect, edges: u8, targets: &[Rect]) -> SnapState {
    SnapState {
        horizontal: find(source, targets, None, true, edges, RESIZE_CATCH, SPACING),
        vertical: find(source, targets, None, false, edges, RESIZE_CATCH, SPACING),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work() -> Rect {
        Rect::new(0.0, 0.0, 1920.0, 1040.0)
    }

    #[test]
    fn catches_a_neighbour_beside_it_at_the_gap() {
        let other = Rect::new(500.0, 300.0, 200.0, 200.0);
        let mut state = SnapState::default();
        // Dragged to 1 px from the gap on the right of `other`; the tops
        // are 3 px apart.
        let r = resolve_move(
            Rect::new(709.0, 303.0, 100.0, 100.0),
            &[other],
            work(),
            &mut state,
        );
        assert_eq!(r, Rect::new(708.0, 300.0, 100.0, 100.0));
        assert_eq!(state.edges(), LEFT | TOP);
        let partners: Vec<_> = state.partners().collect();
        assert_eq!(partners, vec![(0, RIGHT), (0, TOP)]);
        // Held until pulled 12 px away.
        assert_eq!(
            resolve_move(
                Rect::new(718.0, 303.0, 100.0, 100.0),
                &[other],
                work(),
                &mut state
            )
            .x(),
            708.0
        );
        assert_eq!(
            resolve_move(
                Rect::new(721.0, 303.0, 100.0, 100.0),
                &[other],
                work(),
                &mut state
            )
            .x(),
            721.0
        );
    }

    #[test]
    fn catches_the_work_area_and_ignores_far_widgets() {
        let far = Rect::new(1500.0, 900.0, 100.0, 100.0);
        let mut state = SnapState::default();
        let r = resolve_move(
            Rect::new(4.0, 500.0, 100.0, 100.0),
            &[far],
            work(),
            &mut state,
        );
        assert_eq!(r.x(), 0.0);
        assert_eq!(state.horizontal.target, None);
        assert!(!state.vertical.active);
    }

    #[test]
    fn resize_guides_only_when_touching() {
        let other = Rect::new(300.0, 0.0, 100.0, 100.0);
        let s = detect_resize(Rect::new(0.0, 0.0, 291.0, 100.0), RIGHT, &[other]);
        assert_eq!(s.edges(), RIGHT);
        assert!(
            !detect_resize(Rect::new(0.0, 0.0, 280.0, 100.0), RIGHT, &[other])
                .horizontal
                .active
        );
    }
}

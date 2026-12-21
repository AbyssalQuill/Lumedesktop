//! The liquid glass outline: a rounded rectangle with smooth (continuous
//! curvature) corners, and the polyline the shader measures its edge against.
//!
//! Port of `platform/windows/material/studio-shape.h`, itself a port of
//! `smoothShapeUtils.ts` and `contourUtils.ts` from iyinchao/liquid-glass-studio
//! (MIT, Copyright (c) 2024 Charles Yin; see `NOTICE`). The shader evaluates
//! the same cubic and polyline, so this must match it number for number.
//!
//! Geometry is in CSS px about the shape's centre, y up.

use std::f64::consts::PI;

/// Points in the contour the shader receives.
pub const MAX_CONTOUR_POINTS: usize = 128;

#[derive(Debug, Clone, Copy)]
struct Geometry {
    width: f64,
    height: f64,
    radius: f64,
    smoothing: f64,
}

/// Unit-radius corner cubic P0=(0,0), P1=(2b,0), P2=(3b,0), P3=(3b+c,d):
/// `[b, c, d, extent]`.
type Transition = [f64; 4];

fn make_transition(angle: f64) -> Transition {
    if angle < 0.0001 {
        return [0.0; 4];
    }
    let sine = angle.sin();
    let half = (angle / 2.0).sin();
    let d = 2.0 * half * half;
    let c = d / angle.tan();
    let b = 3.0 * d * d / (2.0 * sine * sine * sine);
    [b, c, d, 3.0 * b + c - sine]
}

fn fit_transition(smoothing: f64, available: f64) -> Transition {
    let mut low = 0.0;
    let mut high = smoothing.clamp(0.0, 1.0) * PI / 4.0;
    if make_transition(high)[3] <= available {
        return make_transition(high);
    }
    for _ in 0..32 {
        let mid = f64::midpoint(low, high);
        if make_transition(mid)[3] > available {
            high = mid;
        } else {
            low = mid;
        }
    }
    make_transition(low)
}

fn clamped_radius(g: Geometry) -> f64 {
    g.radius.min(g.width / 2.0).min(g.height / 2.0).max(0.0)
}

/// Corner cubics for the top/bottom edges and the left/right edges.
fn corners(g: Geometry) -> (Transition, Transition) {
    let r = clamped_radius(g);
    let avail = |half: f64| {
        if r > 0.0 {
            (half / r - 1.0).max(0.0)
        } else {
            0.0
        }
    };
    (
        fit_transition(g.smoothing, avail(g.width / 2.0)),
        fit_transition(g.smoothing, avail(g.height / 2.0)),
    )
}

fn transition_point(t: f64, k: &Transition) -> (f64, f64) {
    let cube = t * t * t;
    (k[0] * (6.0 * t - 3.0 * t * t) + k[1] * cube, k[2] * cube)
}

/// The outline's first quadrant, from the right-hand midpoint to the top
/// midpoint.
fn smooth_quarter(g: Geometry) -> Vec<(f64, f64)> {
    let r = clamped_radius(g);
    let (w, h) = (g.width / 2.0, g.height / 2.0);
    if r == 0.0 {
        return vec![(w, 0.0), (w, h), (0.0, h)];
    }
    let (top, side) = corners(g);
    let mut points = Vec::with_capacity(200);
    points.push((w, 0.0));
    points.push((w, (h - r * (1.0 + side[3])).max(0.0)));
    if side[2] > 0.0 {
        for i in 1..=64 {
            let (px, py) = transition_point(f64::from(i) / 64.0, &side);
            points.push((w - r * py, h - r * (1.0 + side[3]) + r * px));
        }
    }
    let from = if side[2] > 0.0 {
        side[2].atan2(side[1])
    } else {
        0.0
    };
    let to = PI / 2.0
        - if top[2] > 0.0 {
            top[2].atan2(top[1])
        } else {
            0.0
        };
    for i in 0..=64 {
        let angle = from + (to - from) * f64::from(i) / 64.0;
        points.push((w - r + r * angle.cos(), h - r + r * angle.sin()));
    }
    if top[2] > 0.0 {
        for i in (0..=63).rev() {
            let (px, py) = transition_point(f64::from(i) / 64.0, &top);
            points.push((w - r * (1.0 + top[3]) + r * px, h - r * py));
        }
    }
    points.push((0.0, h));
    points
}

#[derive(Debug, Clone, Copy)]
struct Sample {
    x: f64,
    y: f64,
    length: f64,
}

#[derive(Debug, Clone, Copy)]
struct Piece {
    a: usize,
    b: usize,
    split: usize,
    error: f64,
}

/// Contour points: xy, unwrapped perimeter fraction (counter-clockwise from
/// the right-hand midpoint), 1 / quarter length.
fn rectangle_contour(g: Geometry) -> Vec<[f32; 4]> {
    let mut samples = vec![Sample {
        x: g.width / 2.0,
        y: 0.0,
        length: 0.0,
    }];
    for (x, y) in smooth_quarter(g) {
        let prev = *samples.last().expect("seeded");
        let distance = (x - prev.x).hypot(y - prev.y);
        if distance > 0.000_001 {
            samples.push(Sample {
                x,
                y,
                length: prev.length + distance,
            });
        }
    }
    let quarter_length = samples.last().map_or(0.0, |s| s.length);
    if samples.len() < 2 || quarter_length.is_nan() || quarter_length <= 0.0 {
        return Vec::new();
    }
    let fit = |a: usize, b: usize| {
        let (start, end) = (samples[a], samples[b]);
        let mut piece = Piece {
            a,
            b,
            split: a,
            error: 0.0,
        };
        for (i, p) in samples.iter().enumerate().take(b).skip(a + 1) {
            let t = (p.length - start.length) / (end.length - start.length);
            let deviation = (p.x - start.x - (end.x - start.x) * t)
                .hypot(p.y - start.y - (end.y - start.y) * t);
            if deviation > piece.error {
                piece.error = deviation;
                piece.split = i;
            }
        }
        piece
    };
    let mut pieces = vec![fit(0, samples.len() - 1)];
    while pieces.len() < MAX_CONTOUR_POINTS / 4 {
        let worst = pieces
            .iter()
            .enumerate()
            .filter(|(_, p)| p.error > 0.1)
            .fold(None::<usize>, |best, (i, p)| match best {
                Some(b) if pieces[b].error >= p.error => Some(b),
                _ => Some(i),
            });
        let Some(worst) = worst else { break };
        let p = pieces[worst];
        pieces[worst] = fit(p.a, p.split);
        pieces.insert(worst + 1, fit(p.split, p.b));
    }
    let mut quarter: Vec<Sample> = pieces.iter().map(|p| samples[p.a]).collect();
    quarter.push(*samples.last().expect("non-empty"));

    let segments = quarter.len() - 1;
    let mut out = Vec::with_capacity(4 * segments);
    let mut write = |x: f64, y: f64, length: f64| {
        out.push([
            x as f32,
            y as f32,
            (length / (4.0 * quarter_length)) as f32,
            (1.0 / quarter_length) as f32,
        ]);
    };
    let q = &quarter;
    for s in &q[..segments] {
        write(s.x, s.y, s.length);
    }
    for s in q[1..=segments].iter().rev() {
        write(-s.x, s.y, 2.0 * quarter_length - s.length);
    }
    for s in &q[..segments] {
        write(-s.x, -s.y, 2.0 * quarter_length + s.length);
    }
    for s in q[1..=segments].iter().rev() {
        write(s.x, -s.y, 4.0 * quarter_length - s.length);
    }
    out
}

/// The outline block of the liquid glass constant buffer
/// (`cornerHorizontal` .. `contourPoints`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapeConstants {
    pub corner_horizontal: [f32; 4],
    pub corner_vertical: [f32; 4],
    /// Contour point count, corner radius in physical px.
    pub contour_info: [f32; 4],
    pub contour_points: [[f32; 4]; MAX_CONTOUR_POINTS],
}

impl Default for ShapeConstants {
    fn default() -> Self {
        Self {
            corner_horizontal: [0.0; 4],
            corner_vertical: [0.0; 4],
            contour_info: [0.0; 4],
            contour_points: [[0.0; 4]; MAX_CONTOUR_POINTS],
        }
    }
}

/// The corner radius of a lens, physical px: the given one (DIP), or 22
/// DIP grown with large lenses; never more than half the short side.
pub fn lens_radius(width: f32, height: f32, corner_dip: f32, dpi: f32) -> f32 {
    let zoom = (width / (340.0 * dpi)).min(height / (360.0 * dpi)).max(1.0);
    let radius = if corner_dip > 0.0 {
        corner_dip * dpi
    } else {
        22.0 * dpi * zoom
    };
    radius.min(width.min(height) * 0.5).max(0.0)
}

/// Outline constants for a `width` × `height` lens with corner `radius`
/// (physical px); `dpi` is physical px per CSS px.
pub fn shape_constants(width: f32, height: f32, radius: f32, dpi: f32) -> ShapeConstants {
    let mut c = ShapeConstants::default();
    if dpi.is_nan()
        || dpi <= 0.0
        || width.is_nan()
        || width <= 0.0
        || height.is_nan()
        || height <= 0.0
    {
        return c;
    }
    let dpi = f64::from(dpi);
    let g = Geometry {
        width: f64::from(width) / dpi,
        height: f64::from(height) / dpi,
        radius: f64::from(radius) / dpi,
        smoothing: 1.0,
    };
    let (h, v) = corners(g);
    for i in 0..4 {
        c.corner_horizontal[i] = h[i] as f32;
        c.corner_vertical[i] = v[i] as f32;
    }
    let contour = rectangle_contour(g);
    c.contour_info[0] = contour.len() as f32;
    c.contour_info[1] = radius;
    for (slot, p) in c.contour_points.iter_mut().zip(contour) {
        *slot = p;
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Values printed by the original C++ (`studio-shape.h`, g++ -O2).
    #[test]
    fn matches_the_original() {
        #[allow(clippy::type_complexity)]
        let cases: [([f32; 4], [f32; 4], [f32; 4], usize, [f32; 4], f64); 4] = [
            (
                [1146.0, 100.0, 34.0, 1.0],
                [0.363_961, 0.292_893_2, 0.292_893_2, 0.677_669_5],
                [0.262_989_3, 0.259_774_7, 0.184_072_6, 0.470_588_2],
                72,
                [572.061_65, 22.255_022, 0.009_167_545, 0.001_644_597],
                -229.108_357_678,
            ),
            (
                [1719.0, 150.0, 51.0, 1.5],
                [0.363_961, 0.292_893_2, 0.292_893_2, 0.677_669_5],
                [0.262_989_3, 0.259_774_7, 0.184_072_6, 0.470_588_2],
                72,
                [572.061_65, 22.255_022, 0.009_167_545, 0.001_644_597],
                -229.108_357_678,
            ),
            (
                [400.0, 400.0, 22.0, 1.0],
                [0.363_961, 0.292_893_2, 0.292_893_2, 0.677_669_5],
                [0.363_961, 0.292_893_2, 0.292_893_2, 0.677_669_5],
                72,
                [199.336_32, 180.996_89, 0.115_970_19, 0.002_562_55],
                -947.990_557_287,
            ),
            (
                [300.0, 60.0, 30.0, 1.25],
                [0.363_961, 0.292_893_2, 0.292_893_2, 0.677_669_5],
                [0.0; 4],
                48,
                [117.025_68, 11.572_411, 0.022_609_126, 0.007_489_305],
                -23.525_869_784_4,
            ),
        ];
        let close = |a: f32, b: f32| (a - b).abs() <= 1e-4 * b.abs().max(1.0);
        for (input, horizontal, vertical, count, point3, checksum) in cases {
            let [w, h, r, dpi] = input;
            let c = shape_constants(w, h, r, dpi);
            for i in 0..4 {
                assert!(close(c.corner_horizontal[i], horizontal[i]), "{input:?}");
                assert!(close(c.corner_vertical[i], vertical[i]), "{input:?}");
                assert!(
                    close(c.contour_points[3][i], point3[i]),
                    "{input:?} {:?}",
                    c.contour_points[3]
                );
            }
            assert_eq!(c.contour_info[0] as usize, count);
            assert_eq!(c.contour_info[1], r);
            let mut sum = 0.0;
            for (i, p) in c.contour_points.iter().enumerate() {
                for (j, v) in p.iter().enumerate() {
                    sum += f64::from(*v) * (1.0 + 0.001 * (i * 4 + j) as f64);
                }
            }
            assert!(
                (sum - checksum).abs() < 1e-3 * checksum.abs().max(1.0),
                "{sum} vs {checksum}"
            );
        }
    }

    #[test]
    fn radius_rule() {
        assert_eq!(lens_radius(1146.0, 100.0, 34.0, 1.0), 34.0);
        assert_eq!(lens_radius(1146.0, 100.0, 80.0, 1.0), 50.0);
        assert_eq!(lens_radius(300.0, 300.0, 0.0, 1.0), 22.0);
    }
}

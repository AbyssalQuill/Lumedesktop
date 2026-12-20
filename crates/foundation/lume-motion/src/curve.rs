/// A CSS-style cubic bezier easing curve from (0,0) to (1,1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Curve {
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
}

impl Curve {
    pub const LINEAR: Self = Self::new(0.0, 0.0, 1.0, 1.0);
    /// Windows 11 "fast out, slow in" for entering elements.
    pub const DECELERATE: Self = Self::new(0.1, 0.9, 0.2, 1.0);
    /// For elements leaving the screen.
    pub const ACCELERATE: Self = Self::new(0.7, 0.0, 1.0, 0.5);
    /// General purpose ease, close to macOS default.
    pub const STANDARD: Self = Self::new(0.25, 0.1, 0.25, 1.0);

    pub const fn new(x1: f32, y1: f32, x2: f32, y2: f32) -> Self {
        Self { x1, y1, x2, y2 }
    }

    fn bezier(a1: f32, a2: f32, t: f32) -> f32 {
        let u = 1.0 - t;
        3.0 * u * u * t * a1 + 3.0 * u * t * t * a2 + t * t * t
    }

    fn slope(a1: f32, a2: f32, t: f32) -> f32 {
        let u = 1.0 - t;
        3.0 * u * u * a1 + 6.0 * u * t * (a2 - a1) + 3.0 * t * t * (1.0 - a2)
    }

    /// Maps progress `x` in `[0, 1]` to eased progress.
    pub fn eval(self, x: f32) -> f32 {
        let x = x.clamp(0.0, 1.0);
        if x == 0.0 || x == 1.0 {
            return x;
        }
        // Newton-Raphson on x(t) = x, falling back to bisection.
        let mut t = x;
        for _ in 0..8 {
            let err = Self::bezier(self.x1, self.x2, t) - x;
            if err.abs() < 1e-5 {
                return Self::bezier(self.y1, self.y2, t);
            }
            let d = Self::slope(self.x1, self.x2, t);
            if d.abs() < 1e-6 {
                break;
            }
            t = (t - err / d).clamp(0.0, 1.0);
        }
        let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
        for _ in 0..24 {
            t = f32::midpoint(lo, hi);
            if Self::bezier(self.x1, self.x2, t) < x {
                lo = t;
            } else {
                hi = t;
            }
        }
        Self::bezier(self.y1, self.y2, t)
    }
}

/// `3t² − 2t³`, clamped to `[0, 1]`.
pub fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `1 − (1 − t)³`, clamped to `[0, 1]`.
pub fn ease_out_cubic(t: f32) -> f32 {
    let r = 1.0 - t.clamp(0.0, 1.0);
    1.0 - r * r * r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints_and_monotonic() {
        for c in [
            Curve::LINEAR,
            Curve::DECELERATE,
            Curve::ACCELERATE,
            Curve::STANDARD,
        ] {
            assert_eq!(c.eval(0.0), 0.0);
            assert_eq!(c.eval(1.0), 1.0);
            let mut last = 0.0;
            for i in 1..=100 {
                let y = c.eval(i as f32 / 100.0);
                assert!(y + 1e-4 >= last);
                last = y;
            }
        }
        assert!((Curve::LINEAR.eval(0.3) - 0.3).abs() < 1e-3);
    }
}

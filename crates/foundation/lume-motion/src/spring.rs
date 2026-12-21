use crate::{Animate, Motion};

/// Spring tuning. `omega` is the natural angular frequency (stiffness), `zeta`
/// the damping ratio: `< 1` overshoots, `1` is critically damped.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringParams {
    pub omega: f32,
    pub zeta: f32,
    /// Distance from the target below which the spring settles.
    pub epsilon: f32,
}

impl SpringParams {
    pub const fn new(omega: f32, zeta: f32, epsilon: f32) -> Self {
        Self {
            omega,
            zeta,
            epsilon,
        }
    }

    // Presets copied from the original shell (`dock_window.cpp:731-742`), so
    // the Rust dock moves exactly like the C++ one.

    /// Icon scale: magnification, pop-in, drag growth.
    pub const MAGNIFY: Self = Self::new(24.0, 0.68, 0.0005);
    /// Positions in DIPs: reorder slides, lift, plate anchor.
    pub const SLIDE: Self = Self::new(26.0, 0.78, 0.05);
    /// 0..1 progress values that open a gap.
    pub const GAP: Self = Self::new(26.0, 0.78, 0.002);
    /// 0..1 critically-damped glide for dock summon/retract and smooth UI reveals.
    pub const REVEAL: Self = Self::new(24.0, 0.90, 0.002);
}

/// A one-dimensional spring that chases `target`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    pub params: SpringParams,
}

impl Spring {
    pub const fn new(value: f32, params: SpringParams) -> Self {
        Self {
            value,
            velocity: 0.0,
            target: value,
            params,
        }
    }

    /// Moves the target; velocity is kept so motion stays continuous.
    pub fn retarget(&mut self, target: f32) {
        self.target = target;
    }

    /// Jumps to `value` with no motion.
    pub fn snap(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
    }

    pub fn is_settled(&self) -> bool {
        self.value == self.target && self.velocity == 0.0
    }
}

impl Animate for Spring {
    fn step(&mut self, dt: f32, motion: Motion) -> bool {
        if motion == Motion::Reduced {
            self.snap(self.target);
            return false;
        }
        if dt <= 0.0 || self.is_settled() {
            return !self.is_settled();
        }
        let SpringParams {
            omega,
            zeta,
            epsilon,
        } = self.params;
        let x0 = self.value - self.target;
        let v0 = self.velocity;
        let (x, v) = if zeta < 1.0 {
            // Under-damped closed form.
            let decay = zeta * omega;
            let freq = omega * (1.0 - zeta * zeta).sqrt();
            let a = (-decay * dt).exp();
            let (s, c) = (freq * dt).sin_cos();
            let x = a * (x0 * c + (v0 + decay * x0) * s / freq);
            let v = a * (v0 * c - (decay * v0 + omega * omega * x0) * s / freq);
            (x, v)
        } else {
            // Critically damped closed form (also used for zeta > 1, which only
            // makes it slightly faster than requested).
            let a = (-omega * dt).exp();
            let b = v0 + omega * x0;
            let x = (x0 + b * dt) * a;
            let v = (b - omega * (x0 + b * dt)) * a;
            (x, v)
        };
        self.value = self.target + x;
        self.velocity = v;
        if x.abs() <= epsilon && v.abs() <= epsilon * omega {
            self.snap(self.target);
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(mut s: Spring, frames: usize, dt: f32) -> (Spring, f32) {
        let mut peak = s.value;
        for _ in 0..frames {
            s.step(dt, Motion::Full);
            peak = peak.max(s.value);
        }
        (s, peak)
    }

    #[test]
    fn settles_on_target() {
        let mut s = Spring::new(0.0, SpringParams::MAGNIFY);
        s.retarget(1.0);
        let (s, peak) = run(s, 240, 1.0 / 120.0);
        assert!(s.is_settled());
        assert_eq!(s.value, 1.0);
        assert!(peak > 1.0, "under-damped spring should overshoot");
    }

    #[test]
    fn critical_never_overshoots() {
        let mut s = Spring::new(0.0, SpringParams::new(22.0, 1.0, 0.001));
        s.retarget(1.0);
        let (s, peak) = run(s, 240, 1.0 / 60.0);
        assert!(peak <= 1.0 + 1e-6);
        assert!(s.is_settled());
    }

    #[test]
    fn frame_rate_independent() {
        let mut a = Spring::new(0.0, SpringParams::SLIDE);
        let mut b = a;
        a.retarget(10.0);
        b.retarget(10.0);
        for _ in 0..12 {
            a.step(1.0 / 60.0, Motion::Full);
        }
        for _ in 0..24 {
            b.step(1.0 / 120.0, Motion::Full);
        }
        assert!((a.value - b.value).abs() < 1e-3);
    }

    #[test]
    fn reduced_motion_snaps() {
        let mut s = Spring::new(0.0, SpringParams::MAGNIFY);
        s.retarget(5.0);
        assert!(!s.step(0.016, Motion::Reduced));
        assert_eq!(s.value, 5.0);
    }

    #[test]
    fn retarget_keeps_velocity() {
        let mut s = Spring::new(0.0, SpringParams::SLIDE);
        s.retarget(1.0);
        s.step(0.02, Motion::Full);
        let v = s.velocity;
        s.retarget(2.0);
        assert_eq!(s.velocity, v);
    }
}

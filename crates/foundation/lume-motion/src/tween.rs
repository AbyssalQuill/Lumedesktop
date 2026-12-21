use crate::{Animate, Curve, Motion};

/// A value moving from `from` to `to` over `duration` seconds along a curve.
/// Use for fades and fixed-length transitions; use a spring for anything the
/// pointer can interrupt.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tween {
    pub from: f32,
    pub to: f32,
    pub duration: f32,
    pub elapsed: f32,
    pub curve: Curve,
}

impl Tween {
    pub const fn settled(value: f32) -> Self {
        Self {
            from: value,
            to: value,
            duration: 0.0,
            elapsed: 0.0,
            curve: Curve::LINEAR,
        }
    }

    /// Starts a new transition from the current value.
    pub fn start(&mut self, to: f32, duration: f32, curve: Curve) {
        self.from = self.value();
        self.to = to;
        self.duration = duration.max(0.0);
        self.elapsed = 0.0;
        self.curve = curve;
    }

    pub fn value(&self) -> f32 {
        if self.duration <= 0.0 || self.elapsed >= self.duration {
            return self.to;
        }
        let k = self.curve.eval(self.elapsed / self.duration);
        self.from + (self.to - self.from) * k
    }

    pub fn is_done(&self) -> bool {
        self.elapsed >= self.duration
    }
}

impl Animate for Tween {
    fn step(&mut self, dt: f32, motion: Motion) -> bool {
        if motion == Motion::Reduced {
            self.elapsed = self.duration;
            return false;
        }
        self.elapsed = (self.elapsed + dt.max(0.0)).min(self.duration);
        !self.is_done()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reaches_target() {
        let mut t = Tween::settled(0.0);
        t.start(1.0, 0.2, Curve::DECELERATE);
        let mut frames = 0;
        while t.step(1.0 / 60.0, Motion::Full) {
            frames += 1;
        }
        assert_eq!(t.value(), 1.0);
        assert!((11..=12).contains(&frames));
    }
}

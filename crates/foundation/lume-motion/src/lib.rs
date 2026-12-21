//! Animation primitives.
//!
//! * [`Spring`]: a damped harmonic oscillator solved in closed form, so it is
//!   frame-rate independent and can be retargeted mid-flight without losing
//!   velocity (hover, drag and magnification all retarget every frame).
//! * [`Curve`]: cubic-bezier easing for fixed-duration transitions.
//! * [`Tween`]: a value that moves along a [`Curve`] over a fixed duration.
//! * [`smoothstep`], [`ease_out_cubic`]: the two fixed easings the original
//!   shell uses for its timed effects.
//! * [`genie`]: a window pouring into its dock icon, as compositor strips.
//! * [`Motion`]: the user's motion preference (full or reduced).
//!
//! Nothing here touches the OS. Time is passed in as seconds, so every
//! animation is reproducible in tests.

mod curve;
mod genie;
mod spring;
mod tween;

pub use curve::Curve;
pub use curve::{ease_out_cubic, smoothstep};
pub use genie::{Strip, genie};
pub use spring::{Spring, SpringParams};
pub use tween::Tween;

/// Respect the system "reduce motion" setting: when `Reduced`, every
/// animation snaps to its target on the next step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Motion {
    #[default]
    Full,
    Reduced,
}

/// Something that advances with time and reports whether it still needs frames.
pub trait Animate {
    /// Advances by `dt` seconds. Returns `true` while the value is still moving.
    fn step(&mut self, dt: f32, motion: Motion) -> bool;
}

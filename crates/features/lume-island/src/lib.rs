//! The dynamic island: a pill at the top of the screen that grows into what
//! another program is playing and the notices other programs send. Ported
//! from the original's native island (`platform/windows/dynamic_island`):
//! the same sizes, springs, outline and drawing.
//!
//! * [`Island`]: state, input and motion (`island`).
//! * `shape`: the capsule ↔ attached outline and its hit test.
//! * `draw`: the compact, expanded and notice views.
//! * [`prefs`]: the original's settings files.
//!
//! Left out on purpose: remote "Lume messages" (D49) and the built-in music
//! player's lyrics and spectrum, which went with the player. What other
//! players report comes from [`lume_platform::Media`]; notices from
//! [`lume_platform::Notices`].

mod draw;
mod island;
pub mod prefs;
mod shape;

pub use island::{
    COMPACT, EXPANDED, Hit, IDLE, Island, IslandRequest, NOTICE, NOTICE_SECONDS, SLIVER, STAGE,
    TOP_MARGIN,
};
pub use prefs::{Display, IslandMaterial, Messages, Shape, Switch};

#[cfg(test)]
mod tests;

//! Lume's materials, independent of any graphics API.
//!
//! * Liquid glass and frosted glass are the original's pixel shaders
//!   ([`shaders`], verbatim HLSL) fed by [`GlassConstants`], whose layout is
//!   the shaders' constant buffer byte for byte.
//! * Acrylic is the original's CPU pane ([`acrylic`]): a blurred wallpaper
//!   tinted, with grain and a top rim.
//! * [`placement`] puts the wallpaper image where Windows draws it, which is
//!   what every material samples: Lume's desktop-layer surfaces sit directly
//!   on the wallpaper, so no screen capture is needed (`docs/DECISIONS.md`,
//!   D28).
//!
//! Shader and outline code is adapted from ybouane/liquidglass (MIT) and
//! iyinchao/liquid-glass-studio (MIT); `NOTICE` must ship with binaries.

pub mod acrylic;
mod constants;
pub mod placement;
mod settings;
pub mod shape;

pub use constants::{GLASS_CONSTANTS_SIZE, GlassConstants, GlassKind, Lens, Optics};
pub use settings::{GlassSettings, MAX_SHADOW_REACH};

/// HLSL sources, compiled at run time (`vs_5_0` / `ps_5_0`, entry `main`).
pub mod shaders {
    /// Full-screen triangle with `uv` over the viewport.
    pub const VERTEX: &str = include_str!("../shaders/vertex.hlsl");
    /// Liquid glass (the liquid-glass-studio port).
    pub const LIQUID: &str = include_str!("../shaders/liquid-glass.hlsl");
    /// Frosted glass.
    pub const FROSTED: &str = include_str!("../shaders/frosted-glass.hlsl");
}

/// The attribution and license text that must ship next to binaries.
pub const NOTICE: &str = include_str!("../NOTICE");

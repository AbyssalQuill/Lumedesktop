//! The glass shaders' constant buffer (`GlassConstants` in
//! `platform/windows/material/material_engine.cpp:161`, 2368 bytes) and how
//! the dock fills it (`DrawLens`, same file).

use lume_geometry::Rect;

use crate::settings::GlassSettings;
use crate::shape::{self, MAX_CONTOUR_POINTS, ShapeConstants};

/// Which shader draws the lens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GlassKind {
    /// `shaders::LIQUID`.
    Liquid,
    /// `shaders::FROSTED`.
    Frosted,
}

/// The optical profile: how the frosted shader tints and how thick liquid
/// glass looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Optics {
    /// Profile 3: the dock (and the liquid launchpad). Cool frosted tint,
    /// wide kernel, thickness 0.55.
    Dock,
    /// Profile 1: desktop widgets and the frosted launchpad.
    Widget,
}

impl Optics {
    fn profile(self) -> f32 {
        match self {
            Self::Dock => 3.0,
            Self::Widget => 1.0,
        }
    }

    /// `optical.z` for the profile (`material_engine.cpp:575`).
    fn thickness(self) -> f32 {
        match self {
            Self::Dock => 0.55,
            Self::Widget => 1.0,
        }
    }
}

/// Where a lens is, in physical screen pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lens {
    /// The render target's screen rect (the shader maps `uv` over it).
    pub surface: Rect,
    /// The backdrop texture's screen rect.
    pub output: Rect,
    /// Samples are clamped inside this rect (the monitor).
    pub sample_bounds: Rect,
    /// The glass body.
    pub body: Rect,
    /// Corner radius in DIPs of the monitor.
    pub corner_dip: f32,
    /// Physical px per DIP.
    pub dpi: f32,
}

/// The constant buffer, field for field. `to_bytes` gives the bytes to
/// upload.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GlassConstants {
    pub surface_origin: [f32; 2],
    pub surface_size: [f32; 2],
    pub output_origin: [f32; 2],
    pub output_size: [f32; 2],
    pub lens_origin: [f32; 2],
    pub lens_size: [f32; 2],
    pub effect: [f32; 4],
    pub sample_bounds_min: [f32; 2],
    pub sample_bounds_max: [f32; 2],
    pub interaction: [f32; 4],
    pub motion: [f32; 4],
    pub readability: [f32; 4],
    /// Annulus inner radius, profile, thickness scale, corner radius (px).
    pub optical: [f32; 4],
    pub shape: ShapeConstants,
    /// Refraction thickness (CSS px), factor, distance, dispersion.
    pub glass: [f32; 4],
    /// Tint rgb 0..1, strength.
    pub tint: [f32; 4],
    /// Blur radius (device px), blur the edge too, shadow reach and fade.
    pub blur: [f32; 4],
    /// Glare angle (rad), factor, range, hardness.
    pub glare: [f32; 4],
    /// Glare convergence, opposite factor, Fresnel factor, Fresnel range.
    pub glare2: [f32; 4],
    /// Fresnel hardness, dark edge factor, width (CSS px), range.
    pub edge: [f32; 4],
    /// Dark edge fade, softness (CSS px), lighting, neutral outer shadow.
    pub edge2: [f32; 4],
    /// Shadow factor, expand (CSS px), offset (CSS px, y up).
    pub shadow: [f32; 4],
}

/// Bytes in the HLSL constant buffer.
pub const GLASS_CONSTANTS_SIZE: usize = 2368;
const SIZE: usize = GLASS_CONSTANTS_SIZE;

impl GlassConstants {
    /// The dock's lens (`dock_window.cpp:794-823` → `DrawLens`).
    pub fn dock(kind: GlassKind, lens: &Lens, settings: &GlassSettings) -> Self {
        Self::lens(kind, Optics::Dock, lens, settings, true)
    }

    /// A glass body. Liquid glass always uses the dock's optics; frosted
    /// glass uses `optics`. `neutral_shadow` keeps the liquid shadow grey
    /// (the dock's).
    pub fn lens(
        kind: GlassKind,
        optics: Optics,
        lens: &Lens,
        settings: &GlassSettings,
        neutral_shadow: bool,
    ) -> Self {
        let optics = if kind == GlassKind::Liquid {
            Optics::Dock
        } else {
            optics
        };
        let mut c = Self::common(lens, optics);
        let dpi = lens.dpi.max(0.5);
        let s = settings.sanitized();
        match kind {
            GlassKind::Liquid => {
                c.effect = [0.69, 0.18, 1.10, dpi];
                // Readability on, light foreground (read by the classic
                // shader only; kept for parity).
                c.readability = [1.0, 1.0, 0.0, 0.0];
                let (w, h) = (lens.body.width(), lens.body.height());
                c.shape = shape::shape_constants(
                    w,
                    h,
                    shape::lens_radius(w, h, lens.corner_dip, dpi),
                    dpi,
                );
                let reach = s.shadow_reach();
                c.glass = [
                    s.ref_thickness,
                    s.ref_factor,
                    s.ref_distance,
                    s.ref_dispersion,
                ];
                c.tint = [
                    s.tint[0] / 255.0,
                    s.tint[1] / 255.0,
                    s.tint[2] / 255.0,
                    s.tint_alpha,
                ];
                c.blur = [
                    s.blur_radius,
                    if s.blur_edge { 1.0 } else { 0.0 },
                    reach,
                    reach / 3.0,
                ];
                c.glare = [
                    s.glare_angle.to_radians(),
                    s.glare_factor / 100.0,
                    s.glare_range,
                    s.glare_hardness / 100.0,
                ];
                c.glare2 = [
                    s.glare_convergence / 100.0,
                    s.glare_opposite_factor / 100.0,
                    s.fresnel_factor / 100.0,
                    s.fresnel_range,
                ];
                c.edge = [
                    s.fresnel_hardness / 100.0,
                    s.dark_edge_factor / 100.0,
                    s.dark_edge_width,
                    s.dark_edge_range / 100.0,
                ];
                // The dock's outer shadow is neutral (not tinted by the
                // wallpaper).
                c.edge2 = [
                    s.dark_edge_fade / 100.0,
                    s.dark_edge_softness,
                    s.dark_edge_lighting / 100.0,
                    if neutral_shadow { 1.0 } else { 0.0 },
                ];
                c.shadow = [
                    s.shadow_factor / 100.0,
                    s.shadow_expand,
                    -s.shadow_x,
                    -s.shadow_y,
                ];
            }
            GlassKind::Frosted => {
                // The whole-widget frosted profile with the dock's radius.
                let radius = if lens.corner_dip > 0.0 {
                    lens.corner_dip
                } else {
                    22.0
                };
                c.effect = [-1.0, 0.18, -radius * dpi, dpi];
                c.motion = [
                    s.frost_tint / 100.0,
                    s.frost_blur / 100.0,
                    s.frost_brightness / 100.0,
                    1.0,
                ];
            }
        }
        c
    }

    /// A frosted panel over a glass body (the launchpad's search field and
    /// buttons; `DrawLens` with a disc). `radius_dip` `None` is a circle.
    pub fn panel(optics: Optics, lens: &Lens, radius_dip: Option<f32>) -> Self {
        let mut c = Self::common(lens, optics);
        let dpi = lens.dpi.max(0.5);
        c.effect = [
            0.69,
            0.18,
            radius_dip.map_or(1.10, |r| -(r * dpi).max(0.001)),
            dpi,
        ];
        c
    }

    /// Geometry shared by every lens.
    fn common(lens: &Lens, optics: Optics) -> Self {
        let dpi = lens.dpi.max(0.5);
        Self {
            surface_origin: [lens.surface.x(), lens.surface.y()],
            surface_size: [lens.surface.width(), lens.surface.height()],
            output_origin: [lens.output.x(), lens.output.y()],
            output_size: [lens.output.width(), lens.output.height()],
            lens_origin: [lens.body.x(), lens.body.y()],
            lens_size: [lens.body.width(), lens.body.height()],
            sample_bounds_min: [lens.sample_bounds.x(), lens.sample_bounds.y()],
            sample_bounds_max: [
                lens.sample_bounds.right() - 1.0,
                lens.sample_bounds.bottom() - 1.0,
            ],
            optical: [
                0.0,
                optics.profile(),
                optics.thickness(),
                lens.corner_dip * dpi,
            ],
            ..Self::default()
        }
    }

    /// How far around the body the lens draws (its shadow), physical px.
    pub fn padding(kind: GlassKind, settings: &GlassSettings, dpi: f32) -> f32 {
        match kind {
            GlassKind::Liquid => ((settings.shadow_reach() * dpi).ceil() + 2.0).max(34.0),
            GlassKind::Frosted => 34.0,
        }
    }

    /// The buffer as the GPU reads it (little-endian `f32`s, HLSL packing).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(SIZE);
        let mut put = |values: &[f32]| {
            for v in values {
                out.extend_from_slice(&v.to_le_bytes());
            }
        };
        put(&self.surface_origin);
        put(&self.surface_size);
        put(&self.output_origin);
        put(&self.output_size);
        put(&self.lens_origin);
        put(&self.lens_size);
        put(&self.effect);
        put(&self.sample_bounds_min);
        put(&self.sample_bounds_max);
        put(&self.interaction);
        put(&self.motion);
        put(&self.readability);
        put(&self.optical);
        put(&self.shape.corner_horizontal);
        put(&self.shape.corner_vertical);
        put(&self.shape.contour_info);
        for p in &self.shape.contour_points[..MAX_CONTOUR_POINTS] {
            put(p);
        }
        for block in [
            self.glass,
            self.tint,
            self.blur,
            self.glare,
            self.glare2,
            self.edge,
            self.edge2,
            self.shadow,
        ] {
            put(&block);
        }
        debug_assert_eq!(out.len(), SIZE);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lens() -> Lens {
        Lens {
            surface: Rect::new(0.0, 700.0, 1920.0, 380.0),
            output: Rect::new(0.0, 0.0, 1920.0, 1080.0),
            sample_bounds: Rect::new(0.0, 0.0, 1920.0, 1080.0),
            body: Rect::new(387.0, 922.0, 1146.0, 100.0),
            corner_dip: 34.0,
            dpi: 1.0,
        }
    }

    #[test]
    fn buffer_has_the_hlsl_size_and_order() {
        let c = GlassConstants::dock(GlassKind::Liquid, &lens(), &GlassSettings::default());
        let bytes = c.to_bytes();
        assert_eq!(bytes.len(), SIZE);
        let f = |i: usize| f32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
        assert_eq!((f(0), f(1), f(2), f(3)), (0.0, 700.0, 1920.0, 380.0));
        assert_eq!(f(12), 0.69, "effect starts the fourth register");
        assert_eq!(f(18), 1919.0, "sample bounds are inclusive");
        assert_eq!(f(33), 3.0, "dock profile");
        // contourInfo.x (register 11) is the point count.
        assert_eq!(f(11 * 4), 72.0);
        // shadow is the last register.
        assert_eq!(f(SIZE / 4 - 1), 10.0);
    }

    #[test]
    fn frosted_reads_its_own_controls() {
        let c = GlassConstants::dock(GlassKind::Frosted, &lens(), &GlassSettings::default());
        assert_eq!(c.effect, [-1.0, 0.18, -34.0, 1.0]);
        assert_eq!(c.motion, [0.7, 0.6, 0.5, 1.0]);
        assert_eq!(c.shape.contour_info[0], 0.0);
        assert_eq!(
            GlassConstants::padding(GlassKind::Liquid, &GlassSettings::default(), 1.5),
            (90.0f32 * 1.5).ceil() + 2.0
        );
    }
}

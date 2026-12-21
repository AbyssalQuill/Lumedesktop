//! The glass controls (`LumeStudioSettings` in the original's
//! `platform/windows/material/material_api.h`).

/// Every control of the liquid-glass studio panel, plus the three that
/// frosted glass reads. Defaults are the studio's, with the dark edge at 30
/// as the original shipped it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlassSettings {
    /// Refraction thickness, 1..80 CSS px.
    pub ref_thickness: f32,
    /// 1..4.
    pub ref_factor: f32,
    /// 0..0.2.
    pub ref_distance: f32,
    /// 0..50.
    pub ref_dispersion: f32,
    /// 0..255 each.
    pub tint: [f32; 3],
    /// 0..1.
    pub tint_alpha: f32,
    /// 1..200 device px.
    pub blur_radius: f32,
    /// Blur the refracting edge too.
    pub blur_edge: bool,
    /// −180..180 degrees.
    pub glare_angle: f32,
    /// 0..120.
    pub glare_factor: f32,
    /// 0..100 each.
    pub glare_range: f32,
    pub glare_hardness: f32,
    pub glare_convergence: f32,
    pub glare_opposite_factor: f32,
    pub fresnel_factor: f32,
    pub fresnel_range: f32,
    pub fresnel_hardness: f32,
    pub dark_edge_factor: f32,
    /// 0..10 CSS px.
    pub dark_edge_width: f32,
    /// 0..100 each.
    pub dark_edge_range: f32,
    pub dark_edge_fade: f32,
    /// 0..5 CSS px.
    pub dark_edge_softness: f32,
    /// 0..100.
    pub dark_edge_lighting: f32,
    /// 0..100.
    pub shadow_factor: f32,
    /// 2..100 CSS px.
    pub shadow_expand: f32,
    /// −20..20 CSS px each.
    pub shadow_x: f32,
    pub shadow_y: f32,
    /// Frosted glass: how much wallpaper color, blur and brightness, 0..100.
    pub frost_tint: f32,
    pub frost_blur: f32,
    pub frost_brightness: f32,
}

impl Default for GlassSettings {
    fn default() -> Self {
        Self {
            ref_thickness: 20.0,
            ref_factor: 1.4,
            ref_distance: 0.05,
            ref_dispersion: 7.0,
            tint: [255.0; 3],
            tint_alpha: 0.0,
            blur_radius: 1.0,
            blur_edge: true,
            glare_angle: 0.0,
            glare_factor: 90.0,
            glare_range: 30.0,
            glare_hardness: 20.0,
            glare_convergence: 50.0,
            glare_opposite_factor: 80.0,
            fresnel_factor: 20.0,
            fresnel_range: 30.0,
            fresnel_hardness: 20.0,
            dark_edge_factor: 30.0,
            dark_edge_width: 1.0,
            dark_edge_range: 75.0,
            dark_edge_fade: 67.0,
            dark_edge_softness: 0.0,
            dark_edge_lighting: 25.0,
            shadow_factor: 15.0,
            shadow_expand: 25.0,
            shadow_x: 0.0,
            shadow_y: -10.0,
            frost_tint: 70.0,
            frost_blur: 60.0,
            frost_brightness: 50.0,
        }
    }
}

/// NaN becomes `low`.
fn limit(v: f32, low: f32, high: f32) -> f32 {
    if v >= low { v.min(high) } else { low }
}

/// Upper bound of the shadow's reach, CSS px.
pub const MAX_SHADOW_REACH: f32 = 160.0;

impl GlassSettings {
    /// Every value inside the range of its control.
    #[must_use]
    pub fn sanitized(mut self) -> Self {
        let s = &mut self;
        s.ref_thickness = limit(s.ref_thickness, 1.0, 80.0);
        s.ref_factor = limit(s.ref_factor, 1.0, 4.0);
        s.ref_distance = limit(s.ref_distance, 0.0, 0.2);
        s.ref_dispersion = limit(s.ref_dispersion, 0.0, 50.0);
        for c in &mut s.tint {
            *c = limit(*c, 0.0, 255.0);
        }
        s.tint_alpha = limit(s.tint_alpha, 0.0, 1.0);
        s.blur_radius = limit(s.blur_radius, 1.0, 200.0);
        s.glare_angle = limit(s.glare_angle, -180.0, 180.0);
        s.glare_factor = limit(s.glare_factor, 0.0, 120.0);
        for v in [
            &mut s.glare_range,
            &mut s.glare_hardness,
            &mut s.glare_convergence,
            &mut s.glare_opposite_factor,
            &mut s.fresnel_factor,
            &mut s.fresnel_range,
            &mut s.fresnel_hardness,
            &mut s.dark_edge_factor,
            &mut s.dark_edge_range,
            &mut s.dark_edge_fade,
            &mut s.dark_edge_lighting,
            &mut s.shadow_factor,
            &mut s.frost_tint,
            &mut s.frost_blur,
            &mut s.frost_brightness,
        ] {
            *v = limit(*v, 0.0, 100.0);
        }
        s.dark_edge_width = limit(s.dark_edge_width, 0.0, 10.0);
        s.dark_edge_softness = limit(s.dark_edge_softness, 0.0, 5.0);
        s.shadow_expand = limit(s.shadow_expand, 2.0, 100.0);
        s.shadow_x = limit(s.shadow_x, -20.0, 20.0);
        s.shadow_y = limit(s.shadow_y, -20.0, 20.0);
        self
    }

    /// How far outside the outline the liquid glass shadow reaches, CSS px:
    /// to where `exp(-distance / expand)` falls to 0.37 % of white, plus the
    /// offset. 90 at the defaults; 0 means no shadow.
    pub fn shadow_reach(&self) -> f32 {
        let s = self.sanitized();
        let peak = 0.6 * s.shadow_factor / 100.0;
        if peak.is_nan() || peak <= 0.003_67 {
            return 0.0;
        }
        let offset = s.shadow_x.abs().max(s.shadow_y.abs());
        limit(
            s.shadow_expand * (peak / 0.003_67).ln() + offset,
            0.0,
            MAX_SHADOW_REACH,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_shadow_reaches_ninety() {
        assert!((GlassSettings::default().shadow_reach() - 90.0).abs() < 0.5);
        let none = GlassSettings {
            shadow_factor: 0.0,
            ..GlassSettings::default()
        };
        assert_eq!(none.shadow_reach(), 0.0);
    }

    #[test]
    fn out_of_range_values_are_clamped() {
        let s = GlassSettings {
            ref_factor: f32::NAN,
            blur_radius: 900.0,
            shadow_y: -99.0,
            ..GlassSettings::default()
        }
        .sanitized();
        assert_eq!(
            (s.ref_factor, s.blur_radius, s.shadow_y),
            (1.0, 200.0, -20.0)
        );
    }
}

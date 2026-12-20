//! Materials and corner radii (`widget_corner.h`).

use lume_geometry::{Rect, Size};
use lume_scene::{Acrylic, Material, Op, Optics, Scene};

/// A widget's panel, by the number the original saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WidgetMaterial {
    /// Just the content on the wallpaper.
    #[default]
    None,
    Liquid,
    Frosted,
    Acrylic,
}

impl WidgetMaterial {
    pub fn from_code(code: i64) -> Option<Self> {
        Some(match code {
            0 => Self::None,
            1 => Self::Liquid,
            2 => Self::Frosted,
            3 => Self::Acrylic,
            _ => return None,
        })
    }

    pub fn code(self) -> i64 {
        match self {
            Self::None => 0,
            Self::Liquid => 1,
            Self::Frosted => 2,
            Self::Acrylic => 3,
        }
    }

    pub fn scene(self) -> Option<Material> {
        match self {
            Self::None => None,
            Self::Liquid => Some(Material::LiquidGlass),
            Self::Frosted => Some(Material::Frosted),
            Self::Acrylic => Some(Material::Acrylic(Acrylic::default())),
        }
    }
}

/// The corner radius a widget gets when the user chose none.
pub const DEFAULT_RADIUS: f32 = 22.0;

/// A resizable panel's corners: 22 DIP, growing a little with large cards.
pub fn panel_radius(size: Size) -> f32 {
    let natural = DEFAULT_RADIUS.max((size.width * 0.064_705_88).min(size.height * 0.061_111_11));
    natural.clamp(0.0, size.width.min(size.height) / 2.0)
}

/// A strip's corners: 22 DIP at 100 %, scaled with it.
pub fn scaled_radius(scale: f32, size: Size) -> f32 {
    (DEFAULT_RADIUS * scale).min(size.width.min(size.height) / 2.0)
}

/// The panel under a widget's content, when it has one.
pub fn backdrop(scene: &mut Scene, size: Size, material: WidgetMaterial, radius: f32) {
    if let Some(material) = material.scene() {
        scene.push(Op::Backdrop {
            rect: Rect::new(0.0, 0.0, size.width, size.height),
            radius,
            material,
            optics: Optics::Widget,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_and_radii() {
        for code in 0..4 {
            assert_eq!(WidgetMaterial::from_code(code).unwrap().code(), code);
        }
        assert_eq!(WidgetMaterial::from_code(4), None);
        assert_eq!(panel_radius(Size::new(190.0, 190.0)), 22.0);
        assert!((panel_radius(Size::new(720.0, 720.0)) - 44.0).abs() < 0.01);
        assert_eq!(panel_radius(Size::new(30.0, 30.0)), 15.0);
        assert_eq!(scaled_radius(2.0, Size::new(800.0, 380.0)), 44.0);
    }
}

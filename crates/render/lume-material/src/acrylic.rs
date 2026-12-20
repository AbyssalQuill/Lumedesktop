//! Acrylic: the original's CPU pane (`material/acrylic_background.cpp`).
//!
//! The wallpaper of each monitor is reduced to an [`Atlas`] of at most
//! 512 px with six blur levels. A pane samples the atlas under each of its
//! pixels, mixes in the tint, adds a still grain and a soft top rim. The
//! pane is drawn at most 384 px on its long side and stretched; the blur
//! hides the difference, and it stays cheap enough to redraw while the
//! dock's plate grows.

use lume_geometry::{Point, Rect};

use crate::placement::Image;

/// Blur levels in an atlas: level 0 is the image, each next one blurrier.
pub const LEVELS: usize = 6;
/// Long side of an atlas.
pub const ATLAS_LIMIT: u32 = 512;
/// Long side of a painted pane.
pub const PANE_LIMIT: u32 = 384;

/// The acrylic controls (`AcrylicSettings`); all but `color` 0..100.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AcrylicSettings {
    /// RGB.
    pub color: [u8; 3],
    pub opacity: u8,
    pub blur: u8,
    pub grain: u8,
}

impl Default for AcrylicSettings {
    fn default() -> Self {
        Self {
            color: [0x20, 0x39, 0x42],
            opacity: 66,
            blur: 60,
            grain: 12,
        }
    }
}

/// A monitor's wallpaper, small, at several blur levels.
#[derive(Debug, Clone, PartialEq)]
pub struct Atlas {
    /// The monitor, physical screen px.
    pub area: Rect,
    pub width: u32,
    pub height: u32,
    /// RGB per pixel, per level.
    levels: Vec<Vec<[u8; 3]>>,
}

impl Atlas {
    /// Reduces a monitor-sized image (BGRA) to the atlas by averaging and
    /// builds the blur levels.
    pub fn new(area: Rect, image: &Image) -> Self {
        let reduction = (ATLAS_LIMIT as f32 / area.width().max(area.height())).min(1.0);
        let width = ((area.width() * reduction).round() as u32).max(1);
        let height = ((area.height() * reduction).round() as u32).max(1);
        let mut base = Vec::with_capacity((width * height) as usize);
        for y in 0..height {
            let (y0, y1) = span(y, height, image.height);
            for x in 0..width {
                let (x0, x1) = span(x, width, image.width);
                let mut sum = [0u32; 3];
                for sy in y0..y1 {
                    for sx in x0..x1 {
                        let p = image.pixel(sx, sy);
                        // BGRA → RGB.
                        sum[0] += u32::from(p[2]);
                        sum[1] += u32::from(p[1]);
                        sum[2] += u32::from(p[0]);
                    }
                }
                let n = ((x1 - x0) * (y1 - y0)).max(1);
                base.push(sum.map(|c| (c / n) as u8));
            }
        }
        let mut levels = vec![base];
        let mut scratch = vec![[0u8; 3]; (width * height) as usize];
        for level in 1..LEVELS as u32 {
            let radius = ((width.min(height) * level) / 90).max(1) as usize;
            let mut image = levels[0].clone();
            for _ in 0..2 {
                box_blur(
                    &image,
                    &mut scratch,
                    width as usize,
                    height as usize,
                    radius,
                    true,
                );
                box_blur(
                    &scratch,
                    &mut image,
                    width as usize,
                    height as usize,
                    radius,
                    false,
                );
            }
            levels.push(image);
        }
        Self {
            area,
            width,
            height,
            levels,
        }
    }

    /// The level-0 pixel under a screen point (clamped to the edge).
    pub fn pixel(&self, level: usize, x: f32, y: f32) -> [u8; 3] {
        let a = self.area;
        let col = ((x - a.x()) * self.width as f32 / a.width()).clamp(0.0, self.width as f32 - 1.0);
        let row =
            ((y - a.y()) * self.height as f32 / a.height()).clamp(0.0, self.height as f32 - 1.0);
        self.levels[level][row as usize * self.width as usize + col as usize]
    }

    /// Mean luminance (0..1) of the wallpaper under a screen rect.
    pub fn luminance(&self, r: Rect) -> f32 {
        let (mut sum, mut n) = (0.0, 0u32);
        let a = self.area;
        let to = |v: f32, origin: f32, extent: f32, cells: u32| {
            (((v - origin) / extent * cells as f32).floor()).clamp(0.0, cells as f32 - 1.0) as u32
        };
        let (x0, x1) = (
            to(r.x(), a.x(), a.width(), self.width),
            to(r.right(), a.x(), a.width(), self.width),
        );
        let (y0, y1) = (
            to(r.y(), a.y(), a.height(), self.height),
            to(r.bottom(), a.y(), a.height(), self.height),
        );
        for y in y0..=y1 {
            for x in x0..=x1 {
                let [r, g, b] = self.levels[0][(y * self.width + x) as usize];
                sum += 0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b);
                n += 1;
            }
        }
        sum / (n.max(1) as f32 * 255.0)
    }
}

/// Source pixels covering destination pixel `i` of `n` over `len`.
fn span(i: u32, n: u32, len: u32) -> (u32, u32) {
    let a = (u64::from(i) * u64::from(len) / u64::from(n)) as u32;
    let b = ((u64::from(i + 1) * u64::from(len)).div_ceil(u64::from(n)) as u32).min(len);
    (a.min(len.saturating_sub(1)), b.max(a + 1).min(len.max(1)))
}

/// One pass of a running-sum box blur with replicated edges.
fn box_blur(
    source: &[[u8; 3]],
    target: &mut [[u8; 3]],
    width: usize,
    height: usize,
    radius: usize,
    horizontal: bool,
) {
    let (lines, length) = if horizontal {
        (height, width)
    } else {
        (width, height)
    };
    let divisor = (2 * radius + 1) as i32;
    for line in 0..lines {
        let index = |offset: usize| {
            if horizontal {
                line * width + offset
            } else {
                offset * width + line
            }
        };
        let mut sums = [0i32; 3];
        let add = |sums: &mut [i32; 3], p: [u8; 3], sign: i32| {
            for c in 0..3 {
                sums[c] += sign * i32::from(p[c]);
            }
        };
        let r = radius as isize;
        for i in -r..=r {
            add(
                &mut sums,
                source[index(i.clamp(0, length as isize - 1) as usize)],
                1,
            );
        }
        for offset in 0..length {
            target[index(offset)] = sums.map(|s| (s / divisor) as u8);
            add(&mut sums, source[index(offset.saturating_sub(radius))], -1);
            add(
                &mut sums,
                source[index((offset + radius + 1).min(length - 1))],
                1,
            );
        }
    }
}

/// A pane to paint: physical screen rect and corner radius.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pane {
    pub rect: Rect,
    pub radius: f32,
    pub settings: AcrylicSettings,
}

/// Paints `pane` from the atlases of the monitors it covers. Returns a
/// premultiplied BGRA image of at most [`PANE_LIMIT`] px, to be stretched
/// over `pane.rect`. Without an atlas the pane is the plain tint.
pub fn paint(atlases: &[&Atlas], pane: &Pane) -> Image {
    let r = pane.rect;
    let s = pane.settings;
    let scale = (PANE_LIMIT as f32 / r.width().max(r.height())).min(1.0);
    let w = ((r.width() * scale).round() as u32).max(1);
    let h = ((r.height() * scale).round() as u32).max(1);
    let mut out = Image::filled(w, h, [0; 4]);
    let strength = i32::from(s.opacity.min(100));
    let tint_alpha = (strength * 255 / 100).max(1);
    let shift = f32::from(s.blur.min(100)) * (LEVELS - 1) as f32 / 100.0;
    let low = shift as usize;
    let high = (low + 1).min(LEVELS - 1);
    let blend = ((shift - low as f32) * 100.0).round() as i32;
    let (hw, hh) = (r.width() / 2.0, r.height() / 2.0);
    let radius = pane.radius.clamp(0.0, hw.min(hh));
    let grain_amount = i32::from(s.grain.min(100));
    for y in 0..h {
        let ly = (y as f32 + 0.5) * r.height() / h as f32;
        let dy = (ly - hh).abs() - (hh - radius);
        for x in 0..w {
            let lx = (x as f32 + 0.5) * r.width() / w as f32;
            let dx = (lx - hw).abs() - (hw - radius);
            let distance = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;
            let coverage = (0.5 - distance * scale).clamp(0.0, 1.0);
            if coverage <= 0.0 {
                continue;
            }
            let (sx, sy) = (r.x() + lx, r.y() + ly);
            let atlas = atlases
                .iter()
                .copied()
                .find(|a| a.area.contains(Point::new(sx, sy)));
            let first = atlas.map_or(s.color, |a| a.pixel(low, sx, sy));
            let second = match atlas {
                Some(a) if blend > 0 => a.pixel(high, sx, sy),
                _ => first,
            };
            // A still grayscale grain, the same frame after frame.
            let mut seed = (x + 23).wrapping_mul(0x045d_9f3b) ^ (y + 57).wrapping_mul(0x9e37_79b9);
            seed = (seed ^ (seed >> 16)).wrapping_mul(0x045d_9f3b);
            let grain = ((seed >> 25) as i32 - 64) * grain_amount / 320;
            let highlight = if distance >= -1.5 && strength > 0 {
                (15.0 * (1.0 - ly / r.height())).round() as i32
            } else {
                0
            };
            let alpha = (coverage
                * if atlas.is_some() {
                    255.0
                } else {
                    tint_alpha as f32
                })
            .round() as i32;
            let channel = |c: usize| {
                let backdrop =
                    (i32::from(first[c]) * (100 - blend) + i32::from(second[c]) * blend) / 100;
                let color = (backdrop * (100 - strength) + i32::from(s.color[c]) * strength) / 100;
                (((color + grain + highlight).clamp(0, 255) * alpha + 127) / 255) as u8
            };
            let i = ((y * w + x) * 4) as usize;
            out.pixels[i..i + 4].copy_from_slice(&[
                channel(2),
                channel(1),
                channel(0),
                alpha as u8,
            ]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient(w: u32, h: u32) -> Image {
        let mut img = Image::filled(w, h, [0, 0, 0, 255]);
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                img.pixels[i + 2] = (x * 255 / (w - 1)) as u8;
                img.pixels[i + 1] = (y * 255 / (h - 1)) as u8;
            }
        }
        img
    }

    #[test]
    fn atlas_is_small_and_blurs_toward_the_mean() {
        let area = Rect::new(0.0, 0.0, 1920.0, 1080.0);
        let atlas = Atlas::new(area, &gradient(1920, 1080));
        assert_eq!((atlas.width, atlas.height), (512, 288));
        // Red follows x at level 0; blurrier levels stay monotonic.
        assert!(atlas.pixel(0, 10.0, 500.0)[0] < atlas.pixel(0, 1900.0, 500.0)[0]);
        let edge = |l| atlas.pixel(l, 0.0, 500.0)[0];
        assert!(edge(5) >= edge(1), "blur pulls the dark edge up");
        let lum = atlas.luminance(Rect::new(0.0, 0.0, 1920.0, 1080.0));
        assert!((0.3..0.7).contains(&lum), "{lum}");
    }

    #[test]
    fn pane_is_tinted_rounded_and_still() {
        let area = Rect::new(0.0, 0.0, 1920.0, 1080.0);
        let atlas = Atlas::new(area, &Image::filled(64, 36, [255, 255, 255, 255]));
        let atlases = [&atlas];
        let pane = Pane {
            rect: Rect::new(400.0, 900.0, 768.0, 100.0),
            radius: 34.0,
            settings: AcrylicSettings::default(),
        };
        let img = paint(&atlases, &pane);
        assert_eq!((img.width, img.height), (384, 50));
        assert_eq!(img.pixel(0, 0)[3], 0, "rounded corner is transparent");
        let mid = img.pixel(192, 25);
        assert_eq!(mid[3], 255);
        // White wallpaper, 66 % tint 0x203942: about 0x6d7e84, ± grain.
        assert!((i32::from(mid[2]) - 0x6d).abs() <= 6, "{mid:?}");
        assert_eq!(img, paint(&atlases, &pane), "same pane, same pixels");
        let plain = paint(&[], &pane);
        assert_eq!(plain.pixel(192, 25)[3], 168, "tint alpha without wallpaper");
    }
}

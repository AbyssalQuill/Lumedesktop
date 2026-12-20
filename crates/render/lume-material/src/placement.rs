//! Where Windows draws the wallpaper image on a monitor, for each picture
//! position setting (`acrylic_background.cpp:131-170`), and composing a
//! monitor-sized image from it.

use lume_geometry::{Rect, Size};

/// The "choose a fit" setting (`DESKTOP_WALLPAPER_POSITION`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    Center,
    Tile,
    Stretch,
    Fit,
    Fill,
    /// One image across all monitors (filled over the virtual screen).
    Span,
}

/// The image's content box on screen. Outside it the background color shows,
/// except when tiled.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub content: Rect,
    pub tile: bool,
}

impl Placement {
    /// `image` is the source size in pixels; rects are physical screen px.
    pub fn new(fit: Fit, monitor: Rect, virtual_screen: Rect, image: Size) -> Self {
        let area = if fit == Fit::Span && !virtual_screen.size.is_empty() {
            virtual_screen
        } else {
            monitor
        };
        let (iw, ih) = (image.width.max(1.0), image.height.max(1.0));
        let (sx, sy) = (area.width() / iw, area.height() / ih);
        let size = match fit {
            Fit::Stretch => area.size,
            Fit::Fit => Size::new(iw * sx.min(sy), ih * sx.min(sy)),
            Fit::Fill | Fit::Span => Size::new(iw * sx.max(sy), ih * sx.max(sy)),
            Fit::Center | Fit::Tile => Size::new(iw, ih),
        };
        let tile = fit == Fit::Tile;
        let (left, top) = if tile {
            (area.x(), area.y())
        } else {
            (
                area.x() + (area.width() - size.width) / 2.0,
                area.y() + (area.height() - size.height) / 2.0,
            )
        };
        Self {
            content: Rect::new(left, top, size.width, size.height),
            tile,
        }
    }

    /// Image coordinates (0..1) of a screen point, or `None` on background.
    pub fn uv(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        let c = self.content;
        let mut u = (x - c.x()) / c.width();
        let mut v = (y - c.y()) / c.height();
        if self.tile {
            u -= u.floor();
            v -= v.floor();
        }
        ((0.0..1.0).contains(&u) && (0.0..1.0).contains(&v)).then_some((u, v))
    }
}

/// An image in memory: BGRA rows, premultiplied (opaque for wallpapers).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Image {
    pub fn filled(width: u32, height: u32, bgra: [u8; 4]) -> Self {
        Self {
            width,
            height,
            pixels: bgra.repeat((width * height) as usize),
        }
    }

    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.width + x) * 4) as usize;
        [
            self.pixels[i],
            self.pixels[i + 1],
            self.pixels[i + 2],
            self.pixels[i + 3],
        ]
    }
}

/// The monitor as the desktop shows it: `source` placed by `placement`
/// over `background`, sampled at pixel centres (nearest). For best
/// quality pass a `source` already scaled to the content box.
pub fn compose(placement: &Placement, source: &Image, monitor: Rect, background: [u8; 3]) -> Image {
    let (w, h) = (
        monitor.width().round().max(1.0) as u32,
        monitor.height().round().max(1.0) as u32,
    );
    let mut out = Image::filled(w, h, [background[0], background[1], background[2], 255]);
    if source.width == 0 || source.height == 0 {
        return out;
    }
    for y in 0..h {
        let sy = monitor.y() + y as f32 + 0.5;
        for x in 0..w {
            let sx = monitor.x() + x as f32 + 0.5;
            let Some((u, v)) = placement.uv(sx, sy) else {
                continue;
            };
            let px = ((u * source.width as f32) as u32).min(source.width - 1);
            let py = ((v * source.height as f32) as u32).min(source.height - 1);
            let mut p = source.pixel(px, py);
            p[3] = 255;
            let i = ((y * w + x) * 4) as usize;
            out.pixels[i..i + 4].copy_from_slice(&p);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONITOR: Rect = Rect {
        origin: lume_geometry::Point::ZERO,
        size: Size {
            width: 1920.0,
            height: 1080.0,
        },
    };

    #[test]
    fn fill_crops_and_fit_letterboxes() {
        let square = Size::new(1000.0, 1000.0);
        let fill = Placement::new(Fit::Fill, MONITOR, MONITOR, square);
        assert_eq!(fill.content, Rect::new(0.0, -420.0, 1920.0, 1920.0));
        let fit = Placement::new(Fit::Fit, MONITOR, MONITOR, square);
        assert_eq!(fit.content, Rect::new(420.0, 0.0, 1080.0, 1080.0));
        assert!(
            fit.uv(100.0, 500.0).is_none(),
            "background beside the image"
        );
        let tile = Placement::new(Fit::Tile, MONITOR, MONITOR, Size::new(100.0, 100.0));
        assert_eq!(tile.uv(250.0, 30.0), Some((0.5, 0.3)));
    }

    #[test]
    fn span_shares_one_image() {
        let right = Rect::new(1920.0, 0.0, 1920.0, 1080.0);
        let all = Rect::new(0.0, 0.0, 3840.0, 1080.0);
        let p = Placement::new(Fit::Span, right, all, Size::new(3840.0, 1080.0));
        assert_eq!(
            p.uv(1920.5, 0.5).map(|(u, _)| (u * 1000.0).round()),
            Some(500.0)
        );
    }

    #[test]
    fn compose_paints_background_and_image() {
        let src = Image::filled(2, 2, [10, 20, 30, 255]);
        let p = Placement::new(
            Fit::Center,
            Rect::new(0.0, 0.0, 4.0, 4.0),
            Rect::default(),
            Size::new(2.0, 2.0),
        );
        let out = compose(&p, &src, Rect::new(0.0, 0.0, 4.0, 4.0), [1, 2, 3]);
        assert_eq!(out.pixel(0, 0), [1, 2, 3, 255]);
        assert_eq!(out.pixel(1, 1), [10, 20, 30, 255]);
    }
}

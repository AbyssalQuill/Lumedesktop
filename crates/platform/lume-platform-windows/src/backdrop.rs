//! How bright the wallpaper is behind a rect, for the dock's adaptive glyph
//! ink. Lume's desktop-layer surfaces sit on the wallpaper, so the wallpaper
//! image (or the solid background color) is what is behind them.

use lume_geometry::Rect;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::{DesktopWallpaper, IDesktopWallpaper};
use windows_core::PCWSTR;

use crate::util::rect_from;

const GRID_W: u32 = 48;
const GRID_H: u32 = 27;

/// Luminance samples covering one monitor (physical pixels).
#[derive(Debug, Clone)]
pub struct Grid {
    pub monitor: Rect,
    pub cells: Vec<f32>,
}

impl Grid {
    /// Mean luminance of the cells under `r` (physical pixels).
    pub fn mean(&self, r: Rect) -> Option<f32> {
        let m = self.monitor;
        let cx = |x: f32| {
            (((x - m.x()) / m.width()) * GRID_W as f32).clamp(0.0, GRID_W as f32 - 1.0) as u32
        };
        let cy = |y: f32| {
            (((y - m.y()) / m.height()) * GRID_H as f32).clamp(0.0, GRID_H as f32 - 1.0) as u32
        };
        let (mut sum, mut n) = (0.0, 0);
        for y in cy(r.y())..=cy(r.bottom()) {
            for x in cx(r.x())..=cx(r.right()) {
                sum += self.cells[(y * GRID_W + x) as usize];
                n += 1;
            }
        }
        (n > 0).then(|| sum / n as f32)
    }
}

fn luminance(b: u8, g: u8, r: u8) -> f32 {
    (0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b)) / 255.0
}

pub fn sample() -> Vec<Grid> {
    let Ok(wallpaper) = (unsafe {
        CoCreateInstance::<_, IDesktopWallpaper>(&DesktopWallpaper, None, CLSCTX_INPROC_SERVER)
    }) else {
        return Vec::new();
    };
    let count = unsafe { wallpaper.GetMonitorDevicePathCount() }.unwrap_or(0);
    let background = unsafe { wallpaper.GetBackgroundColor() }.map_or(0.0, |c| {
        let c = c.0;
        luminance(
            ((c >> 16) & 0xff) as u8,
            ((c >> 8) & 0xff) as u8,
            (c & 0xff) as u8,
        )
    });
    (0..count)
        .filter_map(|i| unsafe {
            let id = wallpaper.GetMonitorDevicePathAt(i).ok()?;
            let monitor = rect_from(wallpaper.GetMonitorRECT(PCWSTR(id.0)).ok()?);
            let path = wallpaper
                .GetWallpaper(PCWSTR(id.0))
                .ok()
                .and_then(|p| p.to_string().ok())
                .unwrap_or_default();
            let cells =
                image_cells(&path).unwrap_or_else(|| vec![background; (GRID_W * GRID_H) as usize]);
            Some(Grid { monitor, cells })
        })
        .collect()
}

/// The image scaled to the grid (stretched; close enough for brightness).
fn image_cells(path: &str) -> Option<Vec<f32>> {
    if path.is_empty() {
        return None;
    }
    unsafe {
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let wide = crate::util::wide(path);
        let decoder = wic
            .CreateDecoderFromFilename(
                PCWSTR(wide.as_ptr()),
                None,
                windows::Win32::Foundation::GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let scaler = wic.CreateBitmapScaler().ok()?;
        scaler
            .Initialize(&frame, GRID_W, GRID_H, WICBitmapInterpolationModeFant)
            .ok()?;
        let converter = wic.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &scaler,
                &GUID_WICPixelFormat32bppBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        let mut px = vec![0u8; (GRID_W * GRID_H * 4) as usize];
        converter
            .CopyPixels(std::ptr::null(), GRID_W * 4, &mut px)
            .ok()?;
        Some(
            px.chunks_exact(4)
                .map(|p| luminance(p[0], p[1], p[2]))
                .collect(),
        )
    }
}

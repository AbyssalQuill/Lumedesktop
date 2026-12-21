//! What is behind Lume's desktop-layer surfaces: the wallpaper, placed the
//! way Windows places it on each monitor. Runs on a worker thread.
//!
//! One read gives, per monitor, an acrylic [`Atlas`] (also used for the
//! dock's glyph brightness) and, when glass is in use, the monitor-sized
//! image the glass shaders sample (uploaded to the GPU on the UI thread and
//! dropped from memory). No screen capture: see `docs/DECISIONS.md`, D28.

use lume_geometry::{Rect, Size};
use lume_material::acrylic::Atlas;
use lume_material::placement::{self, Fit, Image, Placement};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::Storage::FileSystem::GetDriveTypeW;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::{
    DWPOS_CENTER, DWPOS_FIT, DWPOS_SPAN, DWPOS_STRETCH, DWPOS_TILE, DesktopWallpaper,
    IDesktopWallpaper,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};
use windows_core::{Interface, PCWSTR};

use crate::util::rect_from;

/// `DRIVE_FIXED`: wallpapers on network shares are skipped so an offline
/// server cannot stall the worker.
const DRIVE_FIXED: u32 = 3;
/// Largest scaled source, in pixels (a panorama filled onto a monitor).
const MAX_SOURCE: f32 = 64.0 * 1024.0 * 1024.0;

/// One monitor's wallpaper.
#[derive(Debug)]
pub struct Wallpaper {
    /// Physical screen pixels.
    pub monitor: Rect,
    pub atlas: Atlas,
    /// The monitor as the desktop shows it, when asked for.
    pub full: Option<Image>,
}

/// Reads every monitor's wallpaper. `full` keeps the monitor-sized images.
pub fn sample(full: bool) -> Vec<Wallpaper> {
    let Ok(desktop) = (unsafe {
        CoCreateInstance::<_, IDesktopWallpaper>(&DesktopWallpaper, None, CLSCTX_INPROC_SERVER)
    }) else {
        return Vec::new();
    };
    let fit = match unsafe { desktop.GetPosition() } {
        Ok(DWPOS_CENTER) => Fit::Center,
        Ok(DWPOS_TILE) => Fit::Tile,
        Ok(DWPOS_STRETCH) => Fit::Stretch,
        Ok(DWPOS_FIT) => Fit::Fit,
        Ok(DWPOS_SPAN) => Fit::Span,
        _ => Fit::Fill,
    };
    // COLORREF is 0x00BBGGRR; images are BGRA.
    let background = unsafe { desktop.GetBackgroundColor() }.map_or([0, 0, 0], |c| {
        let c = c.0;
        [
            ((c >> 16) & 0xff) as u8,
            ((c >> 8) & 0xff) as u8,
            (c & 0xff) as u8,
        ]
    });
    let virtual_screen = unsafe {
        Rect::new(
            GetSystemMetrics(SM_XVIRTUALSCREEN) as f32,
            GetSystemMetrics(SM_YVIRTUALSCREEN) as f32,
            GetSystemMetrics(SM_CXVIRTUALSCREEN) as f32,
            GetSystemMetrics(SM_CYVIRTUALSCREEN) as f32,
        )
    };
    let wic: Option<IWICImagingFactory> =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.ok();
    let count = unsafe { desktop.GetMonitorDevicePathCount() }.unwrap_or(0);
    (0..count)
        .filter_map(|i| unsafe {
            let id = desktop.GetMonitorDevicePathAt(i).ok()?;
            let monitor = rect_from(desktop.GetMonitorRECT(PCWSTR(id.0)).ok()?);
            if monitor.size.is_empty() {
                return None;
            }
            let path = desktop
                .GetWallpaper(PCWSTR(id.0))
                .ok()
                .and_then(|p| p.to_string().ok())
                .unwrap_or_default();
            let image = wic
                .as_ref()
                .and_then(|wic| place(wic, &path, fit, monitor, virtual_screen, background))
                .unwrap_or_else(|| {
                    Image::filled(
                        monitor.width() as u32,
                        monitor.height() as u32,
                        [background[0], background[1], background[2], 255],
                    )
                });
            let atlas = Atlas::new(monitor, &image);
            Some(Wallpaper {
                monitor,
                atlas,
                full: full.then_some(image),
            })
        })
        .collect()
}

/// The wallpaper file placed on `monitor`, or `None` if it cannot be read.
pub(crate) fn place(
    wic: &IWICImagingFactory,
    path: &str,
    fit: Fit,
    monitor: Rect,
    virtual_screen: Rect,
    background: [u8; 3],
) -> Option<Image> {
    let bytes = path.as_bytes();
    if bytes.len() <= 3 || bytes[1] != b':' || bytes[2] != b'\\' {
        return None;
    }
    let root = crate::util::wide(&path[..3]);
    if unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } != DRIVE_FIXED {
        return None;
    }
    let wide = crate::util::wide(path);
    unsafe {
        let decoder = wic
            .CreateDecoderFromFilename(
                PCWSTR(wide.as_ptr()),
                None,
                windows::Win32::Foundation::GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h).ok()?;
        let placement = Placement::new(fit, monitor, virtual_screen, Size::new(w as f32, h as f32));
        // Scale the source to the content box once, with a good filter, so
        // composing is a 1:1 copy.
        let mut size = placement.content.size;
        let area = size.width * size.height;
        if area > MAX_SOURCE {
            let k = (MAX_SOURCE / area).sqrt();
            size = Size::new(size.width * k, size.height * k);
        }
        let (sw, sh) = (
            (size.width.round() as u32).max(1),
            (size.height.round() as u32).max(1),
        );
        let source: IWICBitmapSource = if (sw, sh) == (w, h) {
            frame.cast().ok()?
        } else {
            let scaler = wic.CreateBitmapScaler().ok()?;
            scaler
                .Initialize(&frame, sw, sh, WICBitmapInterpolationModeFant)
                .ok()?;
            scaler.cast().ok()?
        };
        let converter = wic.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &source,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        let mut pixels = vec![0u8; (sw * sh * 4) as usize];
        converter
            .CopyPixels(std::ptr::null(), sw * 4, &mut pixels)
            .ok()?;
        let scaled = Image {
            width: sw,
            height: sh,
            pixels,
        };
        Some(placement::compose(&placement, &scaled, monitor, background))
    }
}

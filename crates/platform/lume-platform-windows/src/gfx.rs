//! Direct2D on DirectComposition: devices, the scene renderer and bitmap
//! caches.
//!
//! Every surface owns a DirectComposition surface; presenting draws the
//! scene into it with one shared Direct2D device context and commits. No
//! CPU pixel copies (the original pushed a CPU bitmap through
//! `UpdateLayeredWindow` every frame, upstream #22).

use std::collections::HashMap;

use lume_geometry::Rect;
use lume_scene::{Align, Color, IconRef, ImageId, Material, Op, PathEl, Scene, Toward};
use windows::Win32::Foundation::{HMODULE, POINT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F,
    D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP,
    D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET,
    D2D1_BITMAP_PROPERTIES1, D2D1_BUFFER_PRECISION_8BPC_UNORM, D2D1_CAP_STYLE_FLAT,
    D2D1_COLOR_INTERPOLATION_MODE_STRAIGHT, D2D1_COLOR_SPACE_SRGB, D2D1_DASH_STYLE_CUSTOM,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES1,
    D2D1CreateFactory, ID2D1Bitmap1, ID2D1Device, ID2D1DeviceContext, ID2D1Factory1,
    ID2D1SolidColorBrush, ID2D1StrokeStyle1,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionSurface,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TEXT_METRICS, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGISurface};
use windows_core::{Interface, Result, w};
use windows_numerics::{Matrix3x2, Vector2};

/// Material layers a surface prepared before its content is drawn.
#[derive(Debug, Default)]
pub struct Extras<'a> {
    /// The surface's glass layer shows the glass backdrop.
    pub glass_drawn: bool,
    /// The painted acrylic pane for an acrylic backdrop.
    pub acrylic: Option<&'a ID2D1Bitmap1>,
}

/// Shared graphics devices. Created once on the UI thread.
pub struct Gfx {
    pub dcomp: IDCompositionDevice,
    d2d: ID2D1DeviceContext,
    _device: ID2D1Device,
    pub d3d: ID3D11Device,
    dwrite: IDWriteFactory,
    brush: ID2D1SolidColorBrush,
    dashed: ID2D1StrokeStyle1,
    formats: HashMap<(u32, u16, bool), IDWriteTextFormat>,
    glyphs: HashMap<(&'static str, u32, Color, Option<Color>), ID2D1Bitmap1>,
    pub images: HashMap<ImageId, ID2D1Bitmap1>,
    /// Saved transforms and scales of open `PushTransform`s.
    transforms: Vec<(Matrix3x2, f32)>,
    /// Product of the open transforms' scales (for raster sizes).
    nested_scale: f32,
}

impl std::fmt::Debug for Gfx {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Gfx")
            .field("images", &self.images.len())
            .finish_non_exhaustive()
    }
}

fn color(c: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: f32::from(c.r) / 255.0,
        g: f32::from(c.g) / 255.0,
        b: f32::from(c.b) / 255.0,
        a: c.alpha(),
    }
}

fn rect(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.x(),
        top: r.y(),
        right: r.right(),
        bottom: r.bottom(),
    }
}

fn v2(p: lume_geometry::Point) -> Vector2 {
    Vector2 { X: p.x, Y: p.y }
}

/// Builds a Direct2D geometry from a scene path; every figure is filled.
fn path_geometry(
    dc: &ID2D1DeviceContext,
    path: &[PathEl],
) -> Result<windows::Win32::Graphics::Direct2D::ID2D1PathGeometry> {
    let geometry = unsafe { dc.GetFactory()?.CreatePathGeometry()? };
    let sink = unsafe { geometry.Open()? };
    let mut open = false;
    for el in path {
        unsafe {
            match *el {
                PathEl::MoveTo(p) => {
                    if open {
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    }
                    sink.BeginFigure(v2(p), D2D1_FIGURE_BEGIN_FILLED);
                    open = true;
                }
                PathEl::LineTo(p) if open => sink.AddLine(v2(p)),
                PathEl::CubicTo(a, b, p) if open => sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: v2(a),
                    point2: v2(b),
                    point3: v2(p),
                }),
                PathEl::Close if open => {
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    open = false;
                }
                _ => {}
            }
        }
    }
    unsafe {
        if open {
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
        }
        sink.Close()?;
    }
    Ok(geometry)
}

fn rounded(r: Rect, radius: f32) -> D2D1_ROUNDED_RECT {
    let radius = radius.min(r.width() / 2.0).min(r.height() / 2.0).max(0.0);
    D2D1_ROUNDED_RECT {
        rect: rect(r),
        radiusX: radius,
        radiusY: radius,
    }
}

fn d3d_device() -> Result<ID3D11Device> {
    let mut last = None;
    for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
        match create_d3d(driver) {
            Ok(d) => return Ok(d),
            Err(e) => last = Some(e),
        }
    }
    Err(last.expect("tried at least one driver"))
}

fn create_d3d(driver: D3D_DRIVER_TYPE) -> Result<ID3D11Device> {
    let mut device = None;
    unsafe {
        D3D11CreateDevice(
            None,
            driver,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )?;
    }
    device.ok_or_else(windows_core::Error::empty)
}

impl Gfx {
    pub fn new() -> Result<Self> {
        let d3d = d3d_device()?;
        let dxgi: IDXGIDevice = d3d.cast()?;
        let factory: ID2D1Factory1 =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let device = unsafe { factory.CreateDevice(&dxgi)? };
        let d2d = unsafe { device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)? };
        let dcomp: IDCompositionDevice = unsafe { DCompositionCreateDevice(&dxgi)? };
        let dwrite: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        let brush = unsafe { d2d.CreateSolidColorBrush(&color(Color::WHITE), None)? };
        let dashes = [3.0f32, 2.0];
        let dashed = unsafe {
            factory.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES1 {
                    dashStyle: D2D1_DASH_STYLE_CUSTOM,
                    dashCap: D2D1_CAP_STYLE_FLAT,
                    ..Default::default()
                },
                Some(&dashes),
            )?
        };
        unsafe { d2d.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
        Ok(Self {
            dcomp,
            d2d,
            _device: device,
            d3d,
            dwrite,
            brush,
            dashed,
            formats: HashMap::new(),
            glyphs: HashMap::new(),
            images: HashMap::new(),
            transforms: Vec::new(),
            nested_scale: 1.0,
        })
    }

    /// Creates a premultiplied BGRA bitmap from straight-alpha BGRA pixels.
    pub fn bitmap(
        &self,
        width: u32,
        height: u32,
        bgra_straight: &mut [u8],
    ) -> Result<ID2D1Bitmap1> {
        for px in bgra_straight.chunks_exact_mut(4) {
            let a = u16::from(px[3]);
            for c in &mut px[..3] {
                *c = ((u16::from(*c) * a + 127) / 255) as u8;
            }
        }
        self.bitmap_premultiplied(width, height, bgra_straight)
    }

    /// Creates a bitmap from premultiplied BGRA pixels.
    pub fn bitmap_premultiplied(
        &self,
        width: u32,
        height: u32,
        bgra: &[u8],
    ) -> Result<ID2D1Bitmap1> {
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        unsafe {
            self.d2d.CreateBitmap(
                D2D_SIZE_U { width, height },
                Some(bgra.as_ptr().cast()),
                width * 4,
                &props,
            )
        }
    }

    fn format(&mut self, size: f32, weight: u16, cjk: bool) -> Result<IDWriteTextFormat> {
        let key = ((size * 4.0) as u32, weight, cjk);
        if let Some(f) = self.formats.get(&key) {
            return Ok(f.clone());
        }
        // The original picked the UI font by script (`widget_ui/ui_font.h`).
        let family = if cjk {
            w!("Microsoft YaHei UI")
        } else {
            w!("Segoe UI")
        };
        let f = unsafe {
            self.dwrite.CreateTextFormat(
                family,
                None,
                DWRITE_FONT_WEIGHT(i32::from(weight)),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("zh-CN"),
            )?
        };
        unsafe {
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            let sign = self.dwrite.CreateEllipsisTrimmingSign(&f)?;
            f.SetTrimming(
                &DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    ..Default::default()
                },
                &sign,
            )?;
        }
        self.formats.insert(key, f.clone());
        Ok(f)
    }

    /// Width of one line of text in DIPs.
    pub fn measure(&mut self, text: &str, size: f32) -> f32 {
        let cjk = !text.is_ascii();
        let Ok(format) = self.format(size, 400, cjk) else {
            return text.chars().count() as f32 * size * 0.6;
        };
        let wide: Vec<u16> = text.encode_utf16().collect();
        let metrics = unsafe {
            self.dwrite
                .CreateTextLayout(&wide, &format, 10_000.0, 1_000.0)
                .and_then(|l| {
                    let mut m = DWRITE_TEXT_METRICS::default();
                    l.GetMetrics(&mut m).map(|()| m)
                })
        };
        metrics.map_or(0.0, |m| m.widthIncludingTrailingWhitespace)
    }

    /// Draws `scene` into a DirectComposition surface. `scale` is physical
    /// pixels per scene unit.
    pub fn draw(
        &mut self,
        target: &IDCompositionSurface,
        scene: &Scene,
        scale: f32,
        extras: &Extras<'_>,
    ) -> Result<()> {
        let mut offset = POINT::default();
        let surface: IDXGISurface = unsafe { target.BeginDraw(None, &mut offset)? };
        let result = self.draw_into(&surface, offset, scene, scale, extras);
        unsafe { target.EndDraw()? };
        result
    }

    fn draw_into(
        &mut self,
        surface: &IDXGISurface,
        offset: POINT,
        scene: &Scene,
        scale: f32,
        extras: &Extras<'_>,
    ) -> Result<()> {
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        let target = unsafe {
            self.d2d
                .CreateBitmapFromDxgiSurface(surface, Some(&props))?
        };
        let dc = self.d2d.clone();
        unsafe {
            dc.SetTarget(&target);
            dc.BeginDraw();
            dc.SetTransform(
                &(Matrix3x2::scale(scale, scale)
                    * Matrix3x2::translation(offset.x as f32, offset.y as f32)),
            );
            dc.Clear(Some(&color(Color::TRANSPARENT)));
        }
        let mut pushed = Vec::new();
        self.transforms.clear();
        self.nested_scale = 1.0;
        for op in scene.ops() {
            self.op(op, scale * self.nested_scale, &mut pushed, extras);
        }
        // Close what an unbalanced scene left open, innermost first.
        for clip in pushed.into_iter().rev() {
            unsafe {
                if clip {
                    dc.PopAxisAlignedClip();
                } else {
                    dc.PopLayer();
                }
            }
        }
        let result = unsafe { dc.EndDraw(None, None) };
        unsafe { dc.SetTarget(None) };
        result
    }

    fn solid(&self, c: Color) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&color(c)) };
        &self.brush
    }

    /// Draws one op. `pushed` holds the open layers (`false`) and clips
    /// (`true`), which Direct2D needs closed in order.
    fn op(&mut self, op: &Op, scale: f32, pushed: &mut Vec<bool>, extras: &Extras<'_>) {
        let dc = self.d2d.clone();
        match op {
            Op::Backdrop {
                rect: r,
                radius,
                material,
                ..
            } => {
                match material {
                    // Drawn by the surface's glass layer.
                    Material::LiquidGlass | Material::Frosted if extras.glass_drawn => return,
                    Material::Acrylic(_) if extras.acrylic.is_some() => {
                        if let Some(pane) = extras.acrylic {
                            unsafe {
                                dc.DrawBitmap(
                                    pane,
                                    Some(&rect(*r)),
                                    1.0,
                                    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                                    None,
                                    None,
                                );
                            }
                        }
                        return;
                    }
                    _ => {}
                }
                // Until the shaders and the wallpaper are ready: a light
                // frosted fill for glass, the tint for acrylic, and the
                // near-invisible body for none.
                let (fill, edge) = match material {
                    Material::LiquidGlass => (
                        Color::rgba(255, 255, 255, 40),
                        Some(Color::rgba(255, 255, 255, 80)),
                    ),
                    Material::Frosted => (
                        Color::rgba(226, 234, 242, 120),
                        Some(Color::rgba(255, 255, 255, 70)),
                    ),
                    Material::Acrylic(a) => (a.tint.with_alpha(a.opacity), None),
                    Material::None => (Color::rgba(255, 255, 255, 1), None),
                };
                unsafe { dc.FillRoundedRectangle(&rounded(*r, *radius), self.solid(fill)) };
                if let Some(edge) = edge {
                    unsafe {
                        dc.DrawRoundedRectangle(
                            &rounded(r.outset(-0.5), *radius),
                            self.solid(edge),
                            1.0,
                            None,
                        );
                    };
                }
            }
            Op::Shadow {
                rect: r,
                radius,
                offset,
                color: c,
                ..
            } => {
                let shadow = r.translate(*offset);
                unsafe {
                    dc.FillRoundedRectangle(
                        &rounded(shadow, *radius),
                        self.solid(c.with_alpha(c.alpha() * 0.5)),
                    );
                };
            }
            Op::RoundedRect {
                rect: r,
                radius,
                fill,
            } => unsafe {
                if *radius <= 0.0 {
                    dc.FillRectangle(&rect(*r), self.solid(*fill));
                } else {
                    dc.FillRoundedRectangle(&rounded(*r, *radius), self.solid(*fill));
                }
            },
            Op::Stroke {
                rect: r,
                radius,
                width,
                color: c,
                dashed,
            } => unsafe {
                let style = dashed.then(|| self.dashed.cast().ok()).flatten();
                dc.DrawRoundedRectangle(
                    &rounded(*r, *radius),
                    self.solid(*c),
                    *width,
                    style.as_ref(),
                );
            },
            Op::Line {
                from,
                to,
                width,
                color: c,
            } => unsafe {
                dc.DrawLine(
                    Vector2 {
                        X: from.x,
                        Y: from.y,
                    },
                    Vector2 { X: to.x, Y: to.y },
                    self.solid(*c),
                    *width,
                    None,
                );
            },
            Op::Ellipse { rect: r, fill } => unsafe {
                let c = r.center();
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 { X: c.x, Y: c.y },
                        radiusX: r.width() / 2.0,
                        radiusY: r.height() / 2.0,
                    },
                    self.solid(*fill),
                );
            },
            Op::Path { path, fill } => {
                if let Ok(geometry) = path_geometry(&dc, path) {
                    unsafe { dc.FillGeometry(&geometry, self.solid(*fill), None) };
                }
            }
            Op::Icon { rect: r, icon } => {
                let px = (r.width() * scale).round().max(1.0) as u32;
                if let Some(bitmap) = self.glyph(*icon, px) {
                    unsafe {
                        dc.DrawBitmap(
                            &bitmap,
                            Some(&rect(*r)),
                            1.0,
                            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                            None,
                            None,
                        );
                    }
                }
            }
            Op::Image { rect: r, image } => {
                if let Some(bitmap) = self.images.get(image) {
                    unsafe {
                        dc.DrawBitmap(
                            bitmap,
                            Some(&rect(*r)),
                            1.0,
                            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                            None,
                            None,
                        );
                    }
                }
            }
            Op::Reflection {
                rect: r,
                image,
                ratio,
                toward,
            } => {
                let Some(bitmap) = self.images.get(image).cloned() else {
                    return;
                };
                self.reflection(&bitmap, *r, *ratio, *toward);
            }
            Op::Text {
                rect: r,
                text,
                style,
            } => {
                let cjk = !text.is_ascii();
                let Ok(format) = self.format(style.size, style.weight, cjk) else {
                    return;
                };
                let align: DWRITE_TEXT_ALIGNMENT = match style.align {
                    Align::Start => DWRITE_TEXT_ALIGNMENT_LEADING,
                    Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                    Align::End => DWRITE_TEXT_ALIGNMENT_TRAILING,
                };
                let wide: Vec<u16> = text.encode_utf16().collect();
                unsafe {
                    let _ = format.SetTextAlignment(align);
                    dc.DrawText(
                        &wide,
                        &format,
                        &rect(*r),
                        self.solid(style.color),
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        Default::default(),
                    );
                }
            }
            Op::PushOpacity(a) => {
                let params = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: D2D_RECT_F {
                        left: -1e6,
                        top: -1e6,
                        right: 1e6,
                        bottom: 1e6,
                    },
                    maskTransform: Matrix3x2::identity(),
                    opacity: *a,
                    layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                    ..Default::default()
                };
                unsafe { dc.PushLayer(&params, None) };
                pushed.push(false);
            }
            Op::PushClip(r) => {
                unsafe { dc.PushAxisAlignedClip(&rect(*r), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
                pushed.push(true);
            }
            // Drawn by DWM over the surface (`Surface::sync_thumbnails`).
            Op::Thumbnail { .. } => {}
            Op::GlassPanel { rect: r, radius } => {
                if !extras.glass_drawn {
                    let radius = radius.unwrap_or(r.width().min(r.height()) / 2.0);
                    unsafe {
                        dc.FillRoundedRectangle(
                            &rounded(*r, radius),
                            self.solid(Color::rgba(255, 255, 255, 30)),
                        );
                    }
                }
            }
            Op::PushTransform { scale: k, offset } => {
                let mut current = Matrix3x2::default();
                unsafe { dc.GetTransform(&mut current) };
                self.transforms.push((current, self.nested_scale));
                self.nested_scale *= k;
                let local = Matrix3x2::scale(*k, *k) * Matrix3x2::translation(offset.dx, offset.dy);
                unsafe { dc.SetTransform(&(local * current)) };
            }
            Op::PopTransform => {
                if let Some((saved, nested)) = self.transforms.pop() {
                    self.nested_scale = nested;
                    unsafe { dc.SetTransform(&saved) };
                }
            }
            Op::PopOpacity | Op::PopClip => {
                // Pops whatever is innermost, so a mismatched pop cannot
                // unbalance Direct2D.
                match pushed.pop() {
                    Some(true) => unsafe { dc.PopAxisAlignedClip() },
                    Some(false) => unsafe { dc.PopLayer() },
                    None => {}
                }
            }
        }
    }

    /// A mirrored copy of `bitmap` fading out over `ratio` of its length.
    fn reflection(&self, bitmap: &ID2D1Bitmap1, r: Rect, ratio: f32, toward: Toward) {
        let dc = &self.d2d;
        let (from, to) = match toward {
            Toward::Down => ((r.x(), r.y()), (r.x(), r.y() + r.height() * ratio)),
            Toward::Up => (
                (r.x(), r.bottom()),
                (r.x(), r.bottom() - r.height() * ratio),
            ),
            Toward::Right => ((r.x(), r.y()), (r.x() + r.width() * ratio, r.y())),
            Toward::Left => ((r.right(), r.y()), (r.right() - r.width() * ratio, r.y())),
        };
        // 1 − smoothstep, sampled at three stops.
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: color(Color::WHITE),
            },
            D2D1_GRADIENT_STOP {
                position: 0.5,
                color: color(Color::WHITE.with_alpha(0.5)),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: color(Color::TRANSPARENT),
            },
        ];
        let mask = unsafe {
            dc.CreateGradientStopCollection(
                &stops,
                D2D1_COLOR_SPACE_SRGB,
                D2D1_COLOR_SPACE_SRGB,
                D2D1_BUFFER_PRECISION_8BPC_UNORM,
                D2D1_EXTEND_MODE_CLAMP,
                D2D1_COLOR_INTERPOLATION_MODE_STRAIGHT,
            )
            .and_then(|s| {
                dc.CreateLinearGradientBrush(
                    &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                        startPoint: Vector2 {
                            X: from.0,
                            Y: from.1,
                        },
                        endPoint: Vector2 { X: to.0, Y: to.1 },
                    },
                    None,
                    &s,
                )
            })
        };
        let Ok(mask) = mask else { return };
        let c = r.center();
        let flip = match toward {
            Toward::Down | Toward::Up => Matrix3x2 {
                M11: 1.0,
                M12: 0.0,
                M21: 0.0,
                M22: -1.0,
                M31: 0.0,
                M32: 2.0 * c.y,
            },
            Toward::Left | Toward::Right => Matrix3x2 {
                M11: -1.0,
                M12: 0.0,
                M21: 0.0,
                M22: 1.0,
                M31: 2.0 * c.x,
                M32: 0.0,
            },
        };
        unsafe {
            let params = D2D1_LAYER_PARAMETERS1 {
                contentBounds: rect(r),
                maskTransform: Matrix3x2::identity(),
                opacity: 1.0,
                opacityBrush: std::mem::ManuallyDrop::new(Some(mask.cast().expect("brush"))),
                layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                ..Default::default()
            };
            dc.PushLayer(&params, None);
            let mut base = Matrix3x2::default();
            dc.GetTransform(&mut base);
            dc.SetTransform(&(flip * base));
            dc.DrawBitmap(
                bitmap,
                Some(&rect(r)),
                1.0,
                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                None,
                None,
            );
            dc.SetTransform(&base);
            dc.PopLayer();
            drop(std::mem::ManuallyDrop::into_inner(params.opacityBrush));
        }
    }

    /// A tinted icon glyph rasterized from its SVG at `px`, cached.
    fn glyph(&mut self, icon: IconRef, px: u32) -> Option<ID2D1Bitmap1> {
        let key = (icon.id, px, icon.color, icon.halo);
        if let Some(b) = self.glyphs.get(&key) {
            return Some(b.clone());
        }
        let mut pixels = crate::svg::rasterize(icon, px)?;
        let bitmap = self.bitmap(px, px, &mut pixels).ok()?;
        if self.glyphs.len() > 256 {
            self.glyphs.clear();
        }
        self.glyphs.insert(key, bitmap.clone());
        Some(bitmap)
    }
}

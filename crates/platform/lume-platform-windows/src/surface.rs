//! One Lume surface = two windows.
//!
//! * The **visual** window shows a DirectComposition visual. It is layered
//!   and `WS_EX_TRANSPARENT`, so it never takes input and the desktop and
//!   windows behind stay clickable.
//! * The optional **input** window, owned by the visual one (so Windows keeps
//!   it just above), is layered at alpha 1 — invisible but hit-testable —
//!   and clipped with a window region to the feature's hit rects. It takes
//!   pointer input and file drops.

use lume_geometry::Rect;
use lume_material::acrylic::{self, AcrylicSettings, Pane};
use lume_material::{GlassConstants, GlassKind, Lens};
use lume_platform::{Layer, SurfaceId, SurfaceSpec};
use lume_scene::{Material, Op, Scene};
use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::Graphics::DirectComposition::{
    IDCompositionSurface, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dwm::{
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION,
    DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE, DwmRegisterThumbnail, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM,
};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, DeleteObject, RGN_OR, SetWindowRgn,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GWLP_USERDATA, HWND_TOPMOST, LWA_ALPHA, SW_HIDE,
    SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetLayeredWindowAttributes,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows_core::{Result, w};

use crate::gfx::{Extras, Gfx};
use crate::material::Materials;

/// What a glass layer was drawn for.
#[derive(Debug, Clone, Copy, PartialEq)]
struct GlassKey {
    kind: GlassKind,
    lens: Lens,
    generation: u64,
}

#[derive(Debug)]
struct GlassLayer {
    visual: IDCompositionVisual,
    surface: Option<(IDCompositionSurface, u32, u32)>,
    key: Option<GlassKey>,
}

/// What an acrylic pane was painted for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AcrylicKey {
    rect: [i32; 4],
    radius: i32,
    settings: AcrylicSettings,
    generation: u64,
}

#[derive(Debug)]
pub struct Surface {
    pub spec: SurfaceSpec,
    pub visual: HWND,
    pub input: Option<HWND>,
    target: IDCompositionTarget,
    root: IDCompositionVisual,
    /// The scene, drawn by Direct2D; above `glass`.
    content_visual: IDCompositionVisual,
    content: Option<(IDCompositionSurface, u32, u32)>,
    /// The glass material under the content, while the scene has one.
    glass: Option<GlassLayer>,
    /// The painted acrylic pane and what it was painted for.
    acrylic: Option<(AcrylicKey, ID2D1Bitmap1)>,
    /// Whether the last content draw left glass to the glass layer.
    glass_drawn: bool,
    /// Physical bounds and the monitor scale they were computed with.
    pub physical: Rect,
    pub monitor_scale: f32,
    /// Scene units → logical pixels of the last presented scene.
    pub scene_scale: f32,
    pub hit: Vec<Rect>,
    pub visible: bool,
    pub last: Option<Scene>,
    /// Compositor thumbnails shown on this surface: (source window, handle).
    thumbnails: Vec<(u64, isize)>,
}

impl Surface {
    pub fn create(
        gfx: &Gfx,
        id: SurfaceId,
        spec: SurfaceSpec,
        physical: Rect,
        monitor_scale: f32,
    ) -> Result<Self> {
        let instance = crate::instance();
        let topmost = if spec.layer == Layer::Overlay {
            WS_EX_TOPMOST
        } else {
            Default::default()
        };
        let (x, y, w, h) = px(physical);
        let visual = unsafe {
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP
                    | WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | topmost,
                w!("LumeSurface"),
                w!("Lume"),
                WS_POPUP,
                x,
                y,
                w,
                h,
                None,
                None,
                Some(instance),
                None,
            )?
        };
        unsafe {
            SetLayeredWindowAttributes(visual, COLORREF(0), 255, LWA_ALPHA)?;
            SetWindowLongPtrW(visual, GWLP_USERDATA, id.0 as isize);
        }
        let input = if spec.input {
            let hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | topmost,
                    w!("LumeInput"),
                    w!("Lume"),
                    WS_POPUP,
                    x,
                    y,
                    w,
                    h,
                    Some(visual),
                    None,
                    Some(instance),
                    None,
                )?
            };
            unsafe {
                SetLayeredWindowAttributes(hwnd, COLORREF(0), 1, LWA_ALPHA)?;
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, id.0 as isize);
            }
            Some(hwnd)
        } else {
            None
        };
        let target = unsafe { gfx.dcomp.CreateTargetForHwnd(visual, true)? };
        let root = unsafe { gfx.dcomp.CreateVisual()? };
        let content_visual = unsafe { gfx.dcomp.CreateVisual()? };
        unsafe {
            root.AddVisual(&content_visual, false, None)?;
            target.SetRoot(&root)?;
        }
        let mut surface = Self {
            spec,
            visual,
            input,
            target,
            root,
            content_visual,
            content: None,
            glass: None,
            acrylic: None,
            glass_drawn: false,
            physical,
            monitor_scale,
            scene_scale: 1.0,
            hit: Vec::new(),
            visible: false,
            last: None,
            thumbnails: Vec::new(),
        };
        surface.set_region(&[]);
        Ok(surface)
    }

    /// Physical pixels per scene unit.
    pub fn pixels_per_unit(&self) -> f32 {
        self.monitor_scale * self.scene_scale
    }

    pub fn move_to(&mut self, physical: Rect, monitor_scale: f32) {
        self.physical = physical;
        self.monitor_scale = monitor_scale;
        let (x, y, w, h) = px(physical);
        let flags = SWP_NOACTIVATE;
        unsafe {
            let _ = SetWindowPos(
                self.visual,
                None,
                x,
                y,
                w,
                h,
                flags | windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER,
            );
            if let Some(input) = self.input {
                let _ = SetWindowPos(
                    input,
                    None,
                    x,
                    y,
                    w,
                    h,
                    flags | windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER,
                );
            }
        }
        let hit = std::mem::take(&mut self.hit);
        self.set_region(&hit);
    }

    pub fn show(&mut self, visible: bool) {
        self.visible = visible;
        let cmd = if visible { SW_SHOWNOACTIVATE } else { SW_HIDE };
        unsafe {
            let _ = ShowWindow(self.visual, cmd);
            if let Some(input) = self.input {
                let _ = ShowWindow(input, cmd);
            }
        }
    }

    /// Clips the input window to `hit` (scene units).
    pub fn set_region(&mut self, hit: &[Rect]) {
        self.hit = hit.to_vec();
        let Some(input) = self.input else { return };
        let k = self.pixels_per_unit();
        unsafe {
            let region = CreateRectRgn(0, 0, 0, 0);
            for r in hit {
                let part = CreateRectRgn(
                    (r.x() * k).floor() as i32,
                    (r.y() * k).floor() as i32,
                    (r.right() * k).ceil() as i32,
                    (r.bottom() * k).ceil() as i32,
                );
                CombineRgn(Some(region), Some(region), Some(part), RGN_OR);
                let _ = DeleteObject(part.into());
            }
            // The window owns the region from here on.
            SetWindowRgn(input, Some(region), false);
        }
    }

    pub fn set_layer(&mut self, layer: Layer) {
        self.spec.layer = layer;
        let after = if layer == Layer::Overlay {
            Some(HWND_TOPMOST)
        } else {
            None
        };
        unsafe {
            let _ = SetWindowPos(
                self.visual,
                after,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        if layer == Layer::Desktop {
            crate::zorder::above_desktop(self.visual);
        }
    }

    /// Draws `scene` and commits it: the glass layer when its lens moved or
    /// the wallpaper changed, the content when the scene changed. Recreates
    /// composition surfaces when the pixel size changed.
    pub fn present(
        &mut self,
        gfx: &mut Gfx,
        materials: &mut Materials,
        scene: &Scene,
    ) -> Result<()> {
        self.scene_scale = scene.scale;
        let k = self.pixels_per_unit();
        let (w, h) = (
            ((scene.size.width * k).ceil() as u32).max(1),
            ((scene.size.height * k).ceil() as u32).max(1),
        );
        let backdrop = scene.ops().iter().find_map(|op| match op {
            Op::Backdrop {
                rect,
                radius,
                material,
            } => Some((*rect, *radius, *material)),
            _ => None,
        });
        let (glass, glass_redrawn) = self.update_glass(gfx, materials, backdrop, (w, h), k)?;
        let acrylic_changed = self.update_acrylic(gfx, materials, backdrop, k)?;
        let content_changed = self.last.as_ref() != Some(scene)
            || acrylic_changed
            || glass != self.glass_drawn
            || self
                .content
                .as_ref()
                .is_none_or(|(_, cw, ch)| (*cw, *ch) != (w, h));
        if content_changed {
            if self
                .content
                .as_ref()
                .is_none_or(|(_, cw, ch)| (*cw, *ch) != (w, h))
            {
                let surface = unsafe {
                    gfx.dcomp.CreateSurface(
                        w,
                        h,
                        DXGI_FORMAT_B8G8R8A8_UNORM,
                        DXGI_ALPHA_MODE_PREMULTIPLIED,
                    )?
                };
                unsafe { self.content_visual.SetContent(&surface)? };
                self.content = Some((surface, w, h));
            }
            let (surface, _, _) = self.content.as_ref().expect("created above");
            let extras = Extras {
                glass_drawn: glass,
                acrylic: self.acrylic.as_ref().map(|(_, b)| b),
            };
            gfx.draw(surface, scene, k, &extras)?;
            self.glass_drawn = glass;
            self.last = Some(scene.clone());
        }
        if content_changed || glass_redrawn {
            unsafe { gfx.dcomp.Commit()? };
        }
        if content_changed {
            self.sync_thumbnails(scene, k);
        }
        Ok(())
    }

    /// Draws the glass lens for a glass backdrop. Returns whether glass is
    /// shown (so the content skips its stand-in) and whether it was redrawn.
    fn update_glass(
        &mut self,
        gfx: &Gfx,
        materials: &mut Materials,
        backdrop: Option<(Rect, f32, Material)>,
        (w, h): (u32, u32),
        k: f32,
    ) -> Result<(bool, bool)> {
        let kind = match backdrop {
            Some((_, _, Material::LiquidGlass)) => Some(GlassKind::Liquid),
            Some((_, _, Material::Frosted)) => Some(GlassKind::Frosted),
            _ => None,
        };
        let (Some(kind), Some((rect, radius, _))) = (kind, backdrop) else {
            self.drop_glass();
            return Ok((false, false));
        };
        materials.glass_in_use = true;
        let p = self.physical;
        let body = Rect::new(
            p.x() + rect.x() * k,
            p.y() + rect.y() * k,
            rect.width() * k,
            rect.height() * k,
        );
        let surface = Rect::new(p.x(), p.y(), w as f32, h as f32);
        let corner_dip = radius * self.scene_scale;
        let Some(pipeline) = materials.pipeline.as_ref() else {
            self.drop_glass();
            return Ok((false, false));
        };
        let Some((lens, texture)) = materials.lens(surface, body, corner_dip, self.monitor_scale)
        else {
            materials.missing_texture = true;
            self.drop_glass();
            return Ok((false, false));
        };
        let key = GlassKey {
            kind,
            lens,
            generation: materials.generation,
        };
        if self.glass.is_none() {
            let visual = unsafe { gfx.dcomp.CreateVisual()? };
            unsafe { self.root.AddVisual(&visual, false, &self.content_visual)? };
            self.glass = Some(GlassLayer {
                visual,
                surface: None,
                key: None,
            });
        }
        let layer = self.glass.as_mut().expect("created above");
        if layer.key.as_ref() == Some(&key)
            && layer
                .surface
                .as_ref()
                .is_some_and(|(_, sw, sh)| (*sw, *sh) == (w, h))
        {
            return Ok((true, false));
        }
        if layer
            .surface
            .as_ref()
            .is_none_or(|(_, sw, sh)| (*sw, *sh) != (w, h))
        {
            let target = unsafe {
                gfx.dcomp.CreateSurface(
                    w,
                    h,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    DXGI_ALPHA_MODE_PREMULTIPLIED,
                )?
            };
            unsafe { layer.visual.SetContent(&target)? };
            layer.surface = Some((target, w, h));
        }
        let constants = GlassConstants::dock(kind, &lens, &materials.settings);
        let pad = GlassConstants::padding(kind, &materials.settings, self.monitor_scale);
        let scissor = RECT {
            left: (body.x() - pad - p.x()).floor() as i32,
            top: (body.y() - pad - p.y()).floor() as i32,
            right: (body.right() + pad - p.x()).ceil() as i32,
            bottom: (body.bottom() + pad - p.y()).ceil() as i32,
        };
        let (target, _, _) = layer.surface.as_ref().expect("created above");
        pipeline.draw(target, (w, h), kind, &constants, texture, scissor)?;
        layer.key = Some(key);
        Ok((true, true))
    }

    fn drop_glass(&mut self) {
        if let Some(layer) = self.glass.take() {
            unsafe {
                let _ = self.root.RemoveVisual(&layer.visual);
            }
        }
    }

    /// Paints the acrylic pane for an acrylic backdrop (CPU, at most 384 px
    /// long). Returns whether it changed.
    fn update_acrylic(
        &mut self,
        gfx: &Gfx,
        materials: &Materials,
        backdrop: Option<(Rect, f32, Material)>,
        k: f32,
    ) -> Result<bool> {
        let Some((rect, radius, Material::Acrylic(a))) = backdrop else {
            return Ok(self.acrylic.take().is_some());
        };
        let p = self.physical;
        let pane = Pane {
            rect: Rect::new(
                p.x() + rect.x() * k,
                p.y() + rect.y() * k,
                rect.width() * k,
                rect.height() * k,
            ),
            radius: radius * k,
            settings: AcrylicSettings {
                color: [a.tint.r, a.tint.g, a.tint.b],
                opacity: (a.opacity * 100.0).round().clamp(0.0, 100.0) as u8,
                blur: a.blur.round().clamp(0.0, 100.0) as u8,
                grain: a.grain.round().clamp(0.0, 100.0) as u8,
            },
        };
        // Sub-pixel moves of a still plate keep the pane.
        let key = AcrylicKey {
            rect: [
                pane.rect.x().round() as i32,
                pane.rect.y().round() as i32,
                pane.rect.width().round() as i32,
                pane.rect.height().round() as i32,
            ],
            radius: (pane.radius * 4.0).round() as i32,
            settings: pane.settings,
            generation: materials.generation,
        };
        if self.acrylic.as_ref().is_some_and(|(k, _)| *k == key) {
            return Ok(false);
        }
        let image = acrylic::paint(&materials.atlases(), &pane);
        let bitmap = gfx.bitmap_premultiplied(image.width, image.height, &image.pixels)?;
        self.acrylic = Some((key, bitmap));
        Ok(true)
    }

    /// Registers, moves and drops DWM thumbnails to match the scene's
    /// `Op::Thumbnail`s. DWM draws them over the surface's own content.
    fn sync_thumbnails(&mut self, scene: &Scene, k: f32) {
        let wanted: Vec<(u64, Rect, f32)> = scene
            .ops()
            .iter()
            .filter_map(|op| match op {
                Op::Thumbnail {
                    rect,
                    window,
                    opacity,
                } => Some((*window, *rect, *opacity)),
                _ => None,
            })
            .collect();
        self.thumbnails.retain(|(window, handle)| {
            let keep = wanted.iter().any(|(w, ..)| w == window);
            if !keep {
                unsafe {
                    let _ = DwmUnregisterThumbnail(*handle);
                }
            }
            keep
        });
        for (window, rect, opacity) in wanted {
            let existing = self.thumbnails.iter().find(|(w, _)| *w == window);
            let Some(handle) = existing.map(|&(_, h)| h).or_else(|| {
                let h = unsafe { DwmRegisterThumbnail(self.visual, HWND(window as _)) }.ok()?;
                self.thumbnails.push((window, h));
                Some(h)
            }) else {
                continue;
            };
            let (x, y, w, h) = px(Rect::new(
                rect.x() * k,
                rect.y() * k,
                rect.width() * k,
                rect.height() * k,
            ));
            let props = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION
                    | DWM_TNP_VISIBLE
                    | DWM_TNP_OPACITY
                    | DWM_TNP_SOURCECLIENTAREAONLY,
                rcDestination: RECT {
                    left: x,
                    top: y,
                    right: x + w,
                    bottom: y + h,
                },
                opacity: (opacity.clamp(0.0, 1.0) * 255.0).round() as u8,
                fVisible: true.into(),
                fSourceClientAreaOnly: false.into(),
                ..Default::default()
            };
            unsafe {
                let _ = DwmUpdateThumbnailProperties(handle, &props);
            }
        }
    }

    pub fn destroy(self) {
        unsafe {
            for (_, handle) in &self.thumbnails {
                let _ = DwmUnregisterThumbnail(*handle);
            }
            if let Some(input) = self.input {
                let _ = windows::Win32::System::Ole::RevokeDragDrop(input);
                let _ = DestroyWindow(input);
            }
            let _ = DestroyWindow(self.visual);
        }
        drop(self.target);
    }
}

fn px(r: Rect) -> (i32, i32, i32, i32) {
    let x = r.x().round() as i32;
    let y = r.y().round() as i32;
    (
        x,
        y,
        (r.right().round() as i32 - x).max(1),
        (r.bottom().round() as i32 - y).max(1),
    )
}

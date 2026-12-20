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
use lume_platform::{Layer, SurfaceId, SurfaceSpec};
use lume_scene::{Op, Scene};
use windows::Win32::Foundation::{COLORREF, HWND, RECT};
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

use crate::gfx::Gfx;

#[derive(Debug)]
pub struct Surface {
    pub spec: SurfaceSpec,
    pub visual: HWND,
    pub input: Option<HWND>,
    target: IDCompositionTarget,
    root: IDCompositionVisual,
    content: Option<(IDCompositionSurface, u32, u32)>,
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
        unsafe { target.SetRoot(&root)? };
        let mut surface = Self {
            spec,
            visual,
            input,
            target,
            root,
            content: None,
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

    /// Draws `scene` and commits it. Recreates the composition surface when
    /// the pixel size changed.
    pub fn present(&mut self, gfx: &mut Gfx, scene: &Scene) -> Result<()> {
        if self.last.as_ref() == Some(scene) {
            return Ok(());
        }
        self.scene_scale = scene.scale;
        let k = self.pixels_per_unit();
        let (w, h) = (
            ((scene.size.width * k).ceil() as u32).max(1),
            ((scene.size.height * k).ceil() as u32).max(1),
        );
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
            unsafe { self.root.SetContent(&surface)? };
            self.content = Some((surface, w, h));
        }
        let (surface, _, _) = self.content.as_ref().expect("created above");
        gfx.draw(surface, scene, k)?;
        unsafe { gfx.dcomp.Commit()? };
        self.sync_thumbnails(scene, k);
        self.last = Some(scene.clone());
        Ok(())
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

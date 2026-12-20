//! File drops from Explorer (OLE `IDropTarget` on a surface's input window).
//!
//! `DragOver` must answer with an effect before it returns, so drop events
//! are handed to the feature synchronously (see `crate::dispatch_now`); the
//! effect it sets with `Host::set_drop_effect` is read right after.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;

use lume_geometry::Point;
use lume_platform::{DropEffect, DropEvent, Event, SurfaceId};
use windows::Win32::Foundation::{HWND, POINT, POINTL};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL};
use windows::Win32::System::Ole::{
    CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, DROPEFFECT_NONE,
    IDropTarget, IDropTarget_Impl, ReleaseStgMedium,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows_core::{Ref, Result, implement};

use crate::util::{modifiers, path_from_wide};

thread_local! {
    /// The effect the feature chose for the current drag.
    pub static EFFECT: Cell<DropEffect> = const { Cell::new(DropEffect::None) };
}

#[implement(IDropTarget)]
#[derive(Debug)]
pub struct DropTarget {
    surface: SurfaceId,
    hwnd: HWND,
    paths: RefCell<Vec<PathBuf>>,
}

impl DropTarget {
    pub fn create(surface: SurfaceId, hwnd: HWND) -> IDropTarget {
        Self {
            surface,
            hwnd,
            paths: RefCell::new(Vec::new()),
        }
        .into()
    }

    fn position(&self, pt: &POINTL) -> Point {
        let mut p = POINT { x: pt.x, y: pt.y };
        unsafe {
            let _ = ScreenToClient(self.hwnd, &mut p);
        }
        crate::to_scene(self.hwnd, p.x, p.y).unwrap_or(Point::new(p.x as f32, p.y as f32))
    }

    fn send(&self, event: DropEvent, effect: *mut DROPEFFECT) {
        crate::dispatch_now(Event::Drop {
            surface: self.surface,
            event,
        });
        if !effect.is_null() {
            let chosen = match EFFECT.get() {
                DropEffect::None => DROPEFFECT_NONE,
                DropEffect::Copy => DROPEFFECT_COPY,
                DropEffect::Move => DROPEFFECT_MOVE,
                DropEffect::Link => DROPEFFECT_LINK,
            };
            unsafe { *effect = chosen };
        }
    }
}

fn read_paths(data: &IDataObject) -> Vec<PathBuf> {
    let format = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    let Ok(mut medium) = (unsafe { data.GetData(&format) }) else {
        return Vec::new();
    };
    let drop = HDROP(unsafe { medium.u.hGlobal.0 });
    let count = unsafe { DragQueryFileW(drop, u32::MAX, None) };
    let paths = (0..count)
        .map(|i| {
            let len = unsafe { DragQueryFileW(drop, i, None) } as usize;
            let mut buf = vec![0u16; len + 1];
            unsafe { DragQueryFileW(drop, i, Some(&mut buf)) };
            path_from_wide(&buf)
        })
        .collect();
    unsafe { ReleaseStgMedium(&mut medium) };
    paths
}

impl IDropTarget_Impl for DropTarget_Impl {
    fn DragEnter(
        &self,
        data: Ref<'_, IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        *self.paths.borrow_mut() = data.as_ref().map(read_paths).unwrap_or_default();
        EFFECT.set(DropEffect::None);
        let paths = self.paths.borrow().clone();
        self.send(
            DropEvent::Over {
                position: self.position(pt),
                paths,
                modifiers: modifiers(),
            },
            effect,
        );
        Ok(())
    }

    fn DragOver(
        &self,
        _keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let paths = self.paths.borrow().clone();
        self.send(
            DropEvent::Over {
                position: self.position(pt),
                paths,
                modifiers: modifiers(),
            },
            effect,
        );
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        self.paths.borrow_mut().clear();
        self.send(DropEvent::Leave, std::ptr::null_mut());
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<'_, IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let paths = data
            .as_ref()
            .map_or_else(|| self.paths.borrow().clone(), read_paths);
        self.paths.borrow_mut().clear();
        self.send(
            DropEvent::Drop {
                position: self.position(pt),
                paths,
                modifiers: modifiers(),
            },
            effect,
        );
        Ok(())
    }
}

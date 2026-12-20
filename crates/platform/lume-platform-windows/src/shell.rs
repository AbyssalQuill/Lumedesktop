//! Shell work run on the workers: describing targets, icons, program
//! names, launching and recycling.

use std::path::{Path, PathBuf};

use lume_platform::{DesktopItem, TargetInfo};
use windows::Win32::Foundation::{HWND, SIZE};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW, HBITMAP,
};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAGS_AND_ATTRIBUTES, GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IDataObject, IPersistFile, STGM_READ,
};
use windows::Win32::System::Ole::{DROPEFFECT_COPY, DROPEFFECT_LINK, IDropSource};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_DataObject, FOF_ALLOWUNDO, FOF_NOCONFIRMMKDIR, FOFX_RECYCLEONDELETE, FOLDERID_Desktop,
    FOLDERID_PublicDesktop, FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM,
    FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, FileOperation, IFileOpenDialog,
    IFileOperation, ILCreateFromPathW, ILFree, IShellItem, IShellItemImageFactory, IShellLinkW,
    KF_FLAG_DEFAULT, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHCreateItemFromParsingName,
    SHCreateShellItemArrayFromIDLists, SHDoDragDrop, SHELLEXECUTEINFOW, SHFILEINFOW,
    SHGFI_DISPLAYNAME, SHGetFileInfoW, SHGetKnownFolderPath, SHGetNameFromIDList,
    SHOpenFolderAndSelectItems, SHParseDisplayName, SIGDN_DESKTOPABSOLUTEPARSING,
    SIGDN_FILESYSPATH, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY, SLGP_RAWPATH, SLR_NO_UI, SLR_NOSEARCH,
    SLR_NOTRACK, ShellExecuteExW, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows_core::{Interface, PCWSTR, w};

use crate::util::{from_wide, path_from_wide, wide, wide_path};

/// The Recycle Bin's shell id.
const RECYCLE_BIN: &str = "::{645ff040-5081-101b-9f08-00aa002f954e}";

fn lower(p: &Path) -> String {
    p.to_string_lossy().to_lowercase()
}

pub fn describe(path: &Path) -> TargetInfo {
    let key = lower(path);
    let name = display_name(path).unwrap_or_else(|| {
        path.file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().into_owned())
    });
    if key.contains(RECYCLE_BIN) || key == "shell:recyclebinfolder" {
        return TargetInfo {
            name,
            exe: None,
            recycle_bin: true,
            recyclable: false,
            opens_files: false,
        };
    }
    let (exe, recycle_bin) = if key.ends_with(".lnk") {
        resolve_link(path).unwrap_or((None, false))
    } else if key.ends_with(".exe") {
        (Some(path.to_owned()), false)
    } else {
        (None, false)
    };
    let windows_dir = std::env::var("WINDIR")
        .map(|w| w.to_lowercase())
        .unwrap_or_default();
    let recyclable = path.is_file() && !(windows_dir.len() > 2 && key.starts_with(&windows_dir));
    TargetInfo {
        name,
        opens_files: exe.is_some(),
        exe,
        recycle_bin,
        recyclable,
    }
}

fn display_name(path: &Path) -> Option<String> {
    let mut info = SHFILEINFOW::default();
    let p = wide_path(path);
    let ok = unsafe {
        SHGetFileInfoW(
            PCWSTR(p.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_DISPLAYNAME,
        )
    };
    (ok != 0)
        .then(|| from_wide(&info.szDisplayName))
        .filter(|s| !s.is_empty())
}

/// A shortcut's executable, and whether it points to the Recycle Bin.
fn resolve_link(path: &Path) -> Option<(Option<PathBuf>, bool)> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        let p = wide_path(path);
        file.Load(PCWSTR(p.as_ptr()), STGM_READ).ok()?;
        let _ = link.Resolve(
            HWND::default(),
            (SLR_NO_UI.0 | SLR_NOSEARCH.0 | SLR_NOTRACK.0) as u32,
        );
        if let Ok(pidl) = link.GetIDList() {
            if let Ok(name) = SHGetNameFromIDList(pidl, SIGDN_DESKTOPABSOLUTEPARSING) {
                let s = name.to_string().unwrap_or_default().to_lowercase();
                CoTaskMemFree(Some(name.0.cast()));
                CoTaskMemFree(Some(pidl.cast()));
                if s.contains(RECYCLE_BIN) {
                    return Some((None, true));
                }
            }
        }
        let mut buf = [0u16; 1024];
        link.GetPath(&mut buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
            .ok()?;
        let target = path_from_wide(&buf);
        let exe = lower(&target).ends_with(".exe").then_some(target);
        Some((exe, false))
    }
}

/// File description, else product name, else the file name.
pub fn program_name(exe: &Path) -> String {
    let fallback = || {
        exe.file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().into_owned())
    };
    let p = wide_path(exe);
    unsafe {
        let size = GetFileVersionInfoSizeW(PCWSTR(p.as_ptr()), None);
        if size == 0 {
            return fallback();
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(PCWSTR(p.as_ptr()), None, size, data.as_mut_ptr().cast()).is_err() {
            return fallback();
        }
        let mut ptr = std::ptr::null_mut();
        let mut len = 0u32;
        if !VerQueryValueW(
            data.as_ptr().cast(),
            w!("\\VarFileInfo\\Translation"),
            &mut ptr,
            &mut len,
        )
        .as_bool()
            || len < 4
        {
            return fallback();
        }
        let (lang, page) = (*(ptr as *const u16), *(ptr as *const u16).add(1));
        for field in ["FileDescription", "ProductName"] {
            let query = wide(format!("\\StringFileInfo\\{lang:04x}{page:04x}\\{field}"));
            let mut value = std::ptr::null_mut();
            let mut n = 0u32;
            if VerQueryValueW(
                data.as_ptr().cast(),
                PCWSTR(query.as_ptr()),
                &mut value,
                &mut n,
            )
            .as_bool()
                && n > 1
            {
                let s = from_wide(std::slice::from_raw_parts(value as *const u16, n as usize));
                if !s.trim().is_empty() {
                    return s.trim().to_owned();
                }
            }
        }
    }
    fallback()
}

/// The shell's icon for `path` at `px`, as straight-alpha BGRA.
pub fn icon(path: &Path, px: u32) -> Option<(u32, u32, Vec<u8>)> {
    let p = wide_path(path);
    unsafe {
        let item: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(p.as_ptr()), None).ok()?;
        let size = px as i32;
        let bitmap = item
            .GetImage(
                SIZE { cx: size, cy: size },
                SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK,
            )
            .ok()?;
        let pixels = read_bitmap(bitmap);
        let _ = DeleteObject(bitmap.into());
        pixels
    }
}

unsafe fn read_bitmap(bitmap: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        let mut info = BITMAP::default();
        if GetObjectW(
            bitmap.into(),
            size_of::<BITMAP>() as i32,
            Some(std::ptr::from_mut(&mut info).cast()),
        ) == 0
        {
            return None;
        }
        let (w, h) = (info.bmWidth.unsigned_abs(), info.bmHeight.unsigned_abs());
        let mut header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        let dc = CreateCompatibleDC(None);
        let lines = GetDIBits(
            dc,
            bitmap,
            0,
            h,
            Some(pixels.as_mut_ptr().cast()),
            &mut header,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(dc);
        if lines == 0 {
            return None;
        }
        // The shell returns premultiplied pixels; un-premultiply for `Gfx::bitmap`.
        // Icons without any alpha are opaque.
        let has_alpha = pixels.chunks_exact(4).any(|p| p[3] != 0);
        for p in pixels.chunks_exact_mut(4) {
            if !has_alpha {
                p[3] = 255;
            } else if p[3] > 0 && p[3] < 255 {
                let a = u16::from(p[3]);
                for c in &mut p[..3] {
                    *c = ((u16::from(*c) * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        Some((w, h, pixels))
    }
}

/// Starts `target` with `files`. Executables start in their own folder
/// (upstream #7); shortcuts keep their own start folder.
pub fn launch(target: &Path, files: &[PathBuf]) {
    let file = wide_path(target);
    let params: String = files
        .iter()
        .map(|f| format!("\"{}\"", f.display()))
        .collect::<Vec<_>>()
        .join(" ");
    let params = wide(&params);
    let dir = lower(target)
        .ends_with(".exe")
        .then(|| target.parent().map(wide_path))
        .flatten();
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: if files.is_empty() {
            PCWSTR::null()
        } else {
            PCWSTR(params.as_ptr())
        },
        lpDirectory: dir.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe {
        let _ = ShellExecuteExW(&mut info);
    }
}

/// The files and folders on the user's and the public desktop, hidden and
/// system files left out (`desktop.ini` among them).
pub fn desktop_items() -> Vec<DesktopItem> {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;
    let mut items = Vec::new();
    for folder in [FOLDERID_Desktop, FOLDERID_PublicDesktop] {
        let Some(dir) = known_folder(&folder) else {
            continue;
        };
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            if meta.file_attributes() & HIDDEN_OR_SYSTEM == 0 {
                items.push(DesktopItem {
                    path: entry.path(),
                    folder: meta.is_dir(),
                });
            }
        }
    }
    items.sort_by(|a, b| a.path.cmp(&b.path));
    items
}

/// Opens Explorer on the folder holding `path`, with it selected.
pub fn reveal(path: &Path) {
    unsafe {
        let item = ILCreateFromPathW(PCWSTR(wide_path(path).as_ptr()));
        if item.is_null() {
            return;
        }
        let _ = SHOpenFolderAndSelectItems(item, None, 0);
        ILFree(Some(item));
    }
}

/// The system open dialog over `owner`: files or folders, several at once.
/// Runs a modal loop on the UI thread, like a menu.
pub fn pick(owner: HWND, folders: bool, title: &str) -> Vec<PathBuf> {
    let run = || -> windows_core::Result<Vec<PathBuf>> {
        unsafe {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            let kind = if folders {
                FOS_PICKFOLDERS
            } else {
                FOS_FILEMUSTEXIST
            };
            dialog.SetOptions(
                dialog.GetOptions()?
                    | FOS_FORCEFILESYSTEM
                    | FOS_ALLOWMULTISELECT
                    | FOS_PATHMUSTEXIST
                    | kind,
            )?;
            dialog.SetTitle(PCWSTR(wide(title).as_ptr()))?;
            if dialog.Show(Some(owner)).is_err() {
                return Ok(Vec::new());
            }
            let results = dialog.GetResults()?;
            let mut paths = Vec::new();
            for i in 0..results.GetCount()? {
                let name = results.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?;
                if let Ok(s) = name.to_string() {
                    paths.push(PathBuf::from(s));
                }
                CoTaskMemFree(Some(name.0 as *const _));
            }
            Ok(paths)
        }
    };
    run().unwrap_or_default()
}

/// A system drag of `paths` from `owner` (copy or link, so nothing is
/// moved away from the desktop; `shell_drag.cpp:138`). Modal, like a menu.
/// Returns whether something took the drop.
pub fn drag_out(owner: HWND, paths: &[PathBuf]) -> bool {
    let mut items: Vec<*mut ITEMIDLIST> = Vec::new();
    for path in paths {
        let mut item = std::ptr::null_mut();
        let parsed = unsafe {
            SHParseDisplayName(PCWSTR(wide_path(path).as_ptr()), None, &mut item, 0, None)
        };
        if parsed.is_ok() && !item.is_null() {
            items.push(item);
        }
    }
    let dropped = (|| -> windows_core::Result<bool> {
        let list: Vec<*const ITEMIDLIST> = items.iter().map(|&p| p.cast_const()).collect();
        if list.is_empty() {
            return Ok(false);
        }
        unsafe {
            let array = SHCreateShellItemArrayFromIDLists(&list)?;
            let data: IDataObject = array.BindToHandler(None, &BHID_DataObject)?;
            // No drop source of ours: the shell supplies the drag image.
            let effect = SHDoDragDrop(
                Some(owner),
                &data,
                None::<&IDropSource>,
                DROPEFFECT_COPY | DROPEFFECT_LINK,
            )?;
            Ok(effect.0 != 0)
        }
    })()
    .unwrap_or(false);
    for item in items {
        unsafe { CoTaskMemFree(Some(item.cast_const().cast())) };
    }
    dropped
}

fn known_folder(id: &windows_core::GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = p.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(p.0 as *const _));
        path
    }
}

/// Moves `paths` to the Recycle Bin with Explorer's own progress and
/// confirmation. Returns whether it completed.
pub fn recycle(paths: &[PathBuf]) -> bool {
    unsafe {
        let Ok(op) =
            CoCreateInstance::<_, IFileOperation>(&FileOperation, None, CLSCTX_INPROC_SERVER)
        else {
            return false;
        };
        if op
            .SetOperationFlags(FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR | FOFX_RECYCLEONDELETE)
            .is_err()
        {
            return false;
        }
        for path in paths {
            let p = wide_path(path);
            if let Ok(item) =
                SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(p.as_ptr()), None)
            {
                let _ = op.DeleteItem(&item, None);
            }
        }
        op.PerformOperations().is_ok() && op.GetAnyOperationsAborted().is_ok_and(|b| !b.as_bool())
    }
}

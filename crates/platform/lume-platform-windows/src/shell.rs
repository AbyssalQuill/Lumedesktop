//! Shell work run on the workers: describing targets, icons, program
//! names, launching and recycling.

use std::path::{Path, PathBuf};

use lume_platform::{DesktopItem, TargetInfo};
use windows::Win32::Foundation::{HWND, SIZE};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW, HBITMAP, HPALETTE,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGRA, IWICBitmapSource, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICBitmapUseAlpha, WICBitmapUsePremultipliedAlpha, WICRect,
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
    SHCreateShellItemArrayFromIDLists, SHDefExtractIconW, SHDoDragDrop, SHELLEXECUTEINFOW,
    SHFILEINFOW, SHGFI_DISPLAYNAME, SHGetFileInfoW, SHGetKnownFolderPath, SHGetNameFromIDList,
    SHOpenFolderAndSelectItems, SHParseDisplayName, SIGDN_DESKTOPABSOLUTEPARSING,
    SIGDN_FILESYSPATH, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY, SIIGBF_RESIZETOFIT, SLGP_RAWPATH,
    SLR_NO_UI, SLR_NOSEARCH, SLR_NOTRACK, ShellExecuteExW, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON, SW_SHOWNORMAL};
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
            let is_bin = SHGetNameFromIDList(pidl, SIGDN_DESKTOPABSOLUTEPARSING).is_ok_and(|name| {
                let s = name.to_string().unwrap_or_default().to_lowercase();
                CoTaskMemFree(Some(name.0.cast()));
                s.contains(RECYCLE_BIN)
            });
            CoTaskMemFree(Some(pidl.cast()));
            if is_bin {
                return Some((None, true));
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

/// Expands `%VAR%` environment placeholders in icon resource paths.
fn expand_env(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(end) = after.find('%') {
            let var = &after[..end];
            if !var.is_empty()
                && let Ok(val) = std::env::var(var)
            {
                out.push_str(&val);
            } else {
                out.push('%');
                out.push_str(var);
                out.push('%');
            }
            rest = &after[end + 1..];
        } else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

fn is_native_icon_source(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("exe") || e.eq_ignore_ascii_case("ico"))
}

fn wic_to_straight_bgra(
    wic: &IWICImagingFactory,
    source: &IWICBitmapSource,
) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        let (mut w, mut h) = (0u32, 0u32);
        source.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 || w > 512 || h > 512 {
            return None;
        }
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(
            source,
            &GUID_WICPixelFormat32bppBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )
        .ok()?;
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        conv.CopyPixels(std::ptr::null(), w * 4, &mut pixels).ok()?;
        if !pixels.chunks_exact(4).any(|p| p[3] != 0) {
            return None;
        }
        Some((w, h, pixels))
    }
}

fn resource_icon(
    wic: &IWICImagingFactory,
    path: &Path,
    index: i32,
    side: u32,
) -> Option<(u32, u32, Vec<u8>)> {
    let expanded = expand_env(&path.to_string_lossy());
    if expanded.is_empty() {
        return None;
    }
    let wide_p = wide(&expanded);
    unsafe {
        let mut large = HICON::default();
        if SHDefExtractIconW(
            PCWSTR(wide_p.as_ptr()),
            index,
            0,
            Some(&mut large),
            None,
            side,
        )
        .is_err()
            || large.is_invalid()
        {
            return None;
        }
        let bmp = wic.CreateBitmapFromHICON(large).ok();
        let _ = DestroyIcon(large);
        let bmp = bmp?;
        let src: IWICBitmapSource = bmp.cast().ok()?;
        wic_to_straight_bgra(wic, &src)
    }
}

fn shell_image(wic: &IWICImagingFactory, path: &Path, side: u32) -> Option<(u32, u32, Vec<u8>)> {
    let p = wide_path(path);
    let flags = if path.is_dir() {
        SIIGBF_RESIZETOFIT | SIIGBF_BIGGERSIZEOK
    } else {
        SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK
    };
    unsafe {
        let item: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(p.as_ptr()), None).ok()?;
        let s = side as i32;
        let bitmap = item.GetImage(SIZE { cx: s, cy: s }, flags).ok()?;
        let out = wic
            .CreateBitmapFromHBITMAP(bitmap, HPALETTE::default(), WICBitmapUsePremultipliedAlpha)
            .ok()
            .and_then(|b| b.cast::<IWICBitmapSource>().ok())
            .and_then(|src| wic_to_straight_bgra(wic, &src))
            .or_else(|| {
                wic.CreateBitmapFromHBITMAP(bitmap, HPALETTE::default(), WICBitmapUseAlpha)
                    .ok()
                    .and_then(|b| b.cast::<IWICBitmapSource>().ok())
                    .and_then(|src| wic_to_straight_bgra(wic, &src))
            })
            .or_else(|| read_bitmap(bitmap));
        let _ = DeleteObject(bitmap.into());
        out
    }
}

fn internet_shortcut_icon(
    wic: &IWICImagingFactory,
    path: &Path,
    side: u32,
) -> Option<(u32, u32, Vec<u8>)> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut in_section = false;
    let mut icon_file = None;
    let mut icon_index = 0i32;
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_section = line.eq_ignore_ascii_case("[InternetShortcut]");
            continue;
        }
        if !in_section {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            if k.trim().eq_ignore_ascii_case("IconFile") {
                icon_file = Some(v.trim().to_owned());
            } else if k.trim().eq_ignore_ascii_case("IconIndex") {
                icon_index = v.trim().parse().unwrap_or(0);
            }
        }
    }
    let file = icon_file?;
    resource_icon(wic, Path::new(&file), icon_index, side)
}

fn extract_raw_icon(
    wic: &IWICImagingFactory,
    path: &Path,
    side: u32,
) -> Option<(u32, u32, Vec<u8>)> {
    let key = lower(path);
    if key.ends_with(".lnk") {
        unsafe {
            if let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER)
                && let Ok(file) = link.cast::<IPersistFile>()
                && file.Load(PCWSTR(wide_path(path).as_ptr()), STGM_READ).is_ok()
            {
                let mut target_buf = [0u16; 1024];
                let target = link
                    .GetPath(&mut target_buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
                    .ok()
                    .map(|()| path_from_wide(&target_buf))
                    .filter(|p| !p.as_os_str().is_empty());
                let mut icon_buf = [0u16; 1024];
                let mut icon_index = 0i32;
                let custom = link
                    .GetIconLocation(&mut icon_buf, &mut icon_index)
                    .ok()
                    .map(|()| path_from_wide(&icon_buf))
                    .filter(|p| !p.as_os_str().is_empty());
                // Read native icon resource directly first to avoid Windows Shell's faint square frame.
                if let Some(icon_p) = &custom
                    && let Some(img) = resource_icon(wic, icon_p, icon_index, side)
                {
                    return Some(img);
                }
                if custom.is_none()
                    && let Some(tgt) = &target
                    && is_native_icon_source(tgt)
                    && let Some(img) = resource_icon(wic, tgt, 0, side)
                {
                    return Some(img);
                }
                if let Some(img) = shell_image(wic, path, side) {
                    return Some(img);
                }
                if let Some(tgt) = &target {
                    return shell_image(wic, tgt, side)
                        .or_else(|| resource_icon(wic, tgt, 0, side));
                }
            }
        }
    }
    if key.ends_with(".url")
        && let Some(img) = internet_shortcut_icon(wic, path, side)
    {
        return Some(img);
    }
    if is_native_icon_source(path)
        && let Some(img) = resource_icon(wic, path, 0, side)
    {
        return Some(img);
    }
    shell_image(wic, path, side).or_else(|| resource_icon(wic, path, 0, side))
}

/// Crops excessive transparent margins (common in legacy 32/48px icons returned
/// centered on a 256px canvas) and scales cleanly onto a centered `side × side`
/// canvas using WIC Fant resampling, matching `organizer_icon_host.cpp`.
fn normalize_artwork(
    wic: &IWICImagingFactory,
    (w, h, pixels): (u32, u32, Vec<u8>),
    side: u32,
) -> (u32, u32, Vec<u8>) {
    let (mut left, mut top, mut right, mut bottom) = (w, h, 0u32, 0u32);
    for y in 0..h {
        let row = (y * w * 4) as usize;
        for x in 0..w {
            if pixels[row + (x * 4) as usize + 3] >= 48 {
                left = left.min(x);
                top = top.min(y);
                right = right.max(x + 1);
                bottom = bottom.max(y + 1);
            }
        }
    }
    if right <= left || bottom <= top {
        return (w, h, pixels);
    }
    let artwork = (right - left).max(bottom - top);
    let canvas = w.max(h);
    if artwork * 100 >= canvas * 86 && canvas >= side {
        return (w, h, pixels);
    }
    let pad = (artwork / 32).max(1);
    let left = left.saturating_sub(pad);
    let top = top.saturating_sub(pad);
    let right = (right + pad).min(w);
    let bottom = (bottom + pad).min(h);
    let cw = right - left;
    let ch = bottom - top;
    let longest = cw.max(ch);
    let out_w = ((cw * side + longest / 2) / longest).clamp(1, side);
    let out_h = ((ch * side + longest / 2) / longest).clamp(1, side);
    let resampled: Option<Vec<u8>> = (|| unsafe {
        let bmp = wic
            .CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppBGRA, w * 4, &pixels)
            .ok()?;
        let clip = wic.CreateBitmapClipper().ok()?;
        let crop = WICRect {
            X: left as i32,
            Y: top as i32,
            Width: cw as i32,
            Height: ch as i32,
        };
        let src: IWICBitmapSource = bmp.cast().ok()?;
        clip.Initialize(&src, &crop).ok()?;
        let scaler = wic.CreateBitmapScaler().ok()?;
        let clip_src: IWICBitmapSource = clip.cast().ok()?;
        scaler
            .Initialize(&clip_src, out_w, out_h, WICBitmapInterpolationModeFant)
            .ok()?;
        let mut scaled = vec![0u8; (out_w * out_h * 4) as usize];
        scaler
            .CopyPixels(std::ptr::null(), out_w * 4, &mut scaled)
            .ok()?;
        Some(scaled)
    })();
    let Some(scaled) = resampled else {
        return (w, h, pixels);
    };
    // Center into a square `side × side` canvas so aspect ratio is always preserved.
    let mut square = vec![0u8; (side * side * 4) as usize];
    let ox = (side - out_w) / 2;
    let oy = (side - out_h) / 2;
    for y in 0..out_h {
        let src_off = (y * out_w * 4) as usize;
        let dst_off = (((oy + y) * side + ox) * 4) as usize;
        square[dst_off..dst_off + (out_w * 4) as usize]
            .copy_from_slice(&scaled[src_off..src_off + (out_w * 4) as usize]);
    }
    (side, side, square)
}

/// The shell's icon for `path` at `px`, as straight-alpha BGRA.
/// Prefers native high-res `.exe`/`.ico`/`.lnk` resources to avoid Windows
/// Shell's faint square frame, then trims excessive transparent margins.
pub fn icon(path: &Path, px: u32) -> Option<(u32, u32, Vec<u8>)> {
    let side = px.clamp(128, 256);
    let wic: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.ok()?;
    let raw = extract_raw_icon(&wic, path, side)?;
    Some(normalize_artwork(&wic, raw, side))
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
/// When launching an app with no files, raises an already-running tray-hidden
/// main window first (e.g. logged-in WeChat/Weixin) instead of cold-starting.
pub fn launch(target: &Path, files: &[PathBuf]) {
    if files.is_empty() {
        let key = lower(target);
        let exe = if key.ends_with(".lnk") {
            resolve_link(target).and_then(|(e, _)| e)
        } else if key.ends_with(".exe") {
            Some(target.to_owned())
        } else {
            None
        };
        if let Some(exe) = exe
            && crate::activate::try_raise_running_exe(&exe)
        {
            return;
        }
    }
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

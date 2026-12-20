//! `Wallpapers\library.json`: the wallpapers on this computer
//! (`core/wallpaper/library.cpp`), and importing new ones.
//!
//! Only imported files are playable: the original's downloads were stored
//! encrypted for its media server, which went with the downloads (D49).
//! Their records are kept, so a save never drops them.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use lume_platform::WallpaperKind;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

const VIDEO: [&str; 6] = ["mp4", "webm", "mov", "m4v", "mkv", "avi"];
const STILL: [&str; 7] = ["jpg", "jpeg", "png", "webp", "gif", "bmp", "avif"];
/// The original's limits.
pub const MAX_ITEMS: usize = 512;
pub const MAX_BYTES: u64 = 4 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub id: String,
    pub title: String,
    /// `image` or `video`.
    pub kind: String,
    #[serde(rename = "sizeBytes")]
    pub size_bytes: u64,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Record {
    pub item: Item,
    /// File name under `media\`.
    pub file: String,
    pub imported: bool,
    pub protected_media: bool,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryFile {
    pub version: u32,
    pub items: Vec<Record>,
}

impl Default for LibraryFile {
    fn default() -> Self {
        Self {
            version: 1,
            items: Vec::new(),
        }
    }
}

/// The original's id rule (`wallpaper_id_policy.h`): ids become file names.
pub fn safe_id(id: &str) -> bool {
    if id.is_empty() || id.len() > 96 || id.ends_with('.') {
        return false;
    }
    if !id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return false;
    }
    let base = id.split('.').next().unwrap_or("").to_ascii_lowercase();
    let reserved = matches!(base.as_str(), "con" | "prn" | "aux" | "nul")
        || (base.len() == 4
            && (base.starts_with("com") || base.starts_with("lpt"))
            && base.as_bytes()[3].is_ascii_digit()
            && base.as_bytes()[3] != b'0');
    !reserved
}

fn extension(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    (VIDEO.contains(&ext.as_str()) || STILL.contains(&ext.as_str())).then_some(ext)
}

/// Video, and animated pictures (GIF), play; the rest are stills.
pub fn kind_of(path: &Path) -> WallpaperKind {
    match extension(path).as_deref() {
        Some("gif") => WallpaperKind::Moving,
        Some(e) if VIDEO.contains(&e) => WallpaperKind::Moving,
        _ => WallpaperKind::Still,
    }
}

#[derive(Debug)]
pub struct Library {
    root: PathBuf,
    pub file: LibraryFile,
}

impl Library {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            file: LibraryFile::default(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn path(&self) -> PathBuf {
        self.root.join("library.json")
    }

    pub fn load(&mut self) {
        self.file = lume_config::load(&self.path()).value();
    }

    pub fn save(&self) -> std::io::Result<()> {
        lume_config::save(&self.path(), &self.file)
    }

    /// The file to play for `id`, if it is a plain file in `media\`.
    pub fn playable(&self, id: &str) -> Option<PathBuf> {
        let r = self.file.items.iter().find(|r| r.item.id == id)?;
        if r.protected_media
            || r.file.is_empty()
            || r.file.contains(['/', '\\'])
            || r.file.starts_with('.')
        {
            return None;
        }
        let path = self.root.join("media").join(&r.file);
        path.is_file().then_some(path)
    }

    /// Copies `source` into `media\` and adds it; returns its id.
    pub fn import(&mut self, source: &Path) -> Result<String, String> {
        if self.file.items.len() >= MAX_ITEMS {
            return Err("壁纸库已满".into());
        }
        let ext = extension(source).ok_or("不支持这种格式")?;
        let size = std::fs::metadata(source).map_err(|e| e.to_string())?.len();
        if size == 0 || size > MAX_BYTES {
            return Err("文件太大或是空的".into());
        }
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let mut id = format!("custom-{stamp:x}");
        while self.file.items.iter().any(|r| r.item.id == id) {
            id.push('0');
        }
        let media = self.root.join("media");
        std::fs::create_dir_all(&media).map_err(|e| e.to_string())?;
        let file = format!("{id}.{ext}");
        let target = media.join(&file);
        if let Err(e) = std::fs::copy(source, &target) {
            let _ = std::fs::remove_file(&target);
            return Err(e.to_string());
        }
        let title = source
            .file_stem()
            .map_or_else(|| id.clone(), |s| s.to_string_lossy().into_owned());
        let video = VIDEO.contains(&ext.as_str());
        self.file.items.push(Record {
            item: Item {
                id: id.clone(),
                title,
                kind: if video { "video" } else { "image" }.into(),
                size_bytes: size,
                rest: Map::new(),
            },
            file,
            imported: true,
            protected_media: false,
            rest: Map::new(),
        });
        if let Err(e) = self.save() {
            self.file.items.pop();
            let _ = std::fs::remove_file(&target);
            return Err(e.to_string());
        }
        Ok(id)
    }
}

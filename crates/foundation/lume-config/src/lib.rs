//! Crash-safe JSON settings files.
//!
//! The same scheme the original shell used for `dock-preferences.json`
//! (`apps/shell/dock_session.cpp:516-556`), shared by every feature:
//!
//! * [`save`] writes `<file>.tmp`, keeps the previous good file as
//!   `<file>.bak`, then renames the temp file over `<file>`. A crash at any
//!   point leaves either the old or the new file intact.
//! * [`load`] reads `<file>`, falls back to `<file>.bak`, and moves an
//!   unreadable file aside as `<file>.corrupt[.n]` so it is never silently
//!   overwritten.
//!
//! Unknown keys are ignored by the types that use this crate (they derive
//! `serde(default)` and do not deny unknown fields), so a file written by a
//! newer version never makes an older one lose all its settings (upstream
//! issue #56).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;

/// Settings files larger than this are treated as corrupt.
pub const MAX_BYTES: u64 = 512 * 1024;

/// How [`load`] got its value.
#[derive(Debug, PartialEq)]
pub enum Loaded<T> {
    /// No file yet: start from defaults.
    Fresh,
    /// The main file.
    File(T),
    /// The main file was unreadable; this came from the backup.
    Recovered(T),
    /// Neither file was readable; start from defaults. The bad file was
    /// moved aside.
    Failed(String),
}

impl<T: Default> Loaded<T> {
    /// The value, or the default when there is none.
    pub fn value(self) -> T {
        match self {
            Self::File(v) | Self::Recovered(v) => v,
            Self::Fresh | Self::Failed(_) => T::default(),
        }
    }
}

pub fn load<T: DeserializeOwned>(path: &Path) -> Loaded<T> {
    let main = read(path);
    let main_error = match main {
        Ok(Some(v)) => return Loaded::File(v),
        Ok(None) => None,
        Err(e) => Some(e),
    };
    match read(&sibling(path, "bak")) {
        Ok(Some(v)) => {
            if main_error.is_some() {
                set_aside(path);
            }
            Loaded::Recovered(v)
        }
        _ => match main_error {
            None => Loaded::Fresh,
            Some(e) => {
                set_aside(path);
                Loaded::Failed(e)
            }
        },
    }
}

pub fn save<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
    let tmp = sibling(path, "tmp");
    fs::write(&tmp, json)?;
    if path.exists() {
        // Keep the last good file; a failure here only loses the backup.
        let _ = fs::copy(path, sibling(path, "bak"));
    }
    fs::rename(&tmp, path)
}

fn read<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    let meta = match fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    if meta.len() > MAX_BYTES {
        return Err(format!(
            "{} is larger than {MAX_BYTES} bytes",
            path.display()
        ));
    }
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|e| e.to_string())
}

fn set_aside(path: &Path) {
    let mut target = sibling(path, "corrupt");
    let mut n = 1;
    while target.exists() {
        target = sibling(path, &format!("corrupt.{n}"));
        n += 1;
    }
    let _ = fs::rename(path, target);
}

fn sibling(path: &Path, ext: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".");
    name.push(ext);
    path.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
    #[serde(default)]
    struct Prefs {
        a: u32,
        b: String,
    }

    fn dir(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("lume-config-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn round_trip_and_backup() {
        let d = dir("rt");
        let f = d.join("p.json");
        assert_eq!(load::<Prefs>(&f), Loaded::Fresh);
        save(
            &f,
            &Prefs {
                a: 1,
                b: "x".into(),
            },
        )
        .unwrap();
        save(
            &f,
            &Prefs {
                a: 2,
                b: "y".into(),
            },
        )
        .unwrap();
        assert_eq!(
            load::<Prefs>(&f),
            Loaded::File(Prefs {
                a: 2,
                b: "y".into()
            })
        );
        assert!(sibling(&f, "bak").exists());
        assert!(!sibling(&f, "tmp").exists());
    }

    #[test]
    fn recovers_from_backup_and_sets_corrupt_aside() {
        let d = dir("rec");
        let f = d.join("p.json");
        save(
            &f,
            &Prefs {
                a: 1,
                b: String::new(),
            },
        )
        .unwrap();
        save(
            &f,
            &Prefs {
                a: 2,
                b: String::new(),
            },
        )
        .unwrap();
        fs::write(&f, b"{ nope").unwrap();
        assert_eq!(
            load::<Prefs>(&f),
            Loaded::Recovered(Prefs {
                a: 1,
                b: String::new()
            })
        );
        assert!(sibling(&f, "corrupt").exists());
    }

    #[test]
    fn unknown_keys_are_ignored() {
        let d = dir("unk");
        let f = d.join("p.json");
        fs::write(&f, br#"{"a":3,"fromTheFuture":true}"#).unwrap();
        assert_eq!(
            load::<Prefs>(&f).value(),
            Prefs {
                a: 3,
                b: String::new()
            }
        );
    }
}

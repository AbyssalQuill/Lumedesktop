//! Copies of a widget added with 新建 (`apps/shell/widget_instances.h`):
//! up to 16 of a kind. The first keeps its file at the kind's path, copy n
//! at `<path>.instance-<n>.json`. The switch for the whole kind pauses the
//! copies rather than closing them; which ones is kept in `<path>.paused`,
//! one slot number per line. A closed copy's file stays until its slot is
//! reused, starting from the defaults.

use std::path::{Path, PathBuf};

/// Widgets of one kind at most.
pub const LIMIT: usize = 16;

/// Where slot `n` keeps its settings (slot 0 is the kind's own file).
pub fn path(base: &Path, n: usize) -> PathBuf {
    if n == 0 {
        return base.to_path_buf();
    }
    let mut name = base.as_os_str().to_owned();
    name.push(format!(".instance-{n}.json"));
    PathBuf::from(name)
}

fn paused_file(base: &Path) -> PathBuf {
    let mut name = base.as_os_str().to_owned();
    name.push(".paused");
    PathBuf::from(name)
}

/// The slots that have a file, besides the first.
pub fn existing(base: &Path) -> Vec<usize> {
    (1..LIMIT).filter(|n| path(base, *n).is_file()).collect()
}

/// The paused slots whose files are still there.
pub fn paused(base: &Path) -> Vec<usize> {
    let Ok(text) = std::fs::read_to_string(paused_file(base)) else {
        return Vec::new();
    };
    let mut slots: Vec<usize> = text
        .split_whitespace()
        .filter_map(|s| s.parse().ok())
        .filter(|n| (1..LIMIT).contains(n) && path(base, *n).is_file())
        .collect();
    slots.sort_unstable();
    slots.dedup();
    slots
}

/// Saves the paused slots; none removes the file.
pub fn save_paused(base: &Path, slots: &[usize]) -> std::io::Result<()> {
    let file = paused_file(base);
    if slots.is_empty() {
        return match std::fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    let text = slots.iter().fold(String::new(), |mut t, n| {
        t.push_str(&n.to_string());
        t.push('\n');
        t
    });
    std::fs::write(file, text)
}

/// The slot a new copy takes: the first that is neither in use nor paused.
pub fn free(in_use: &[usize], paused: &[usize]) -> Option<usize> {
    (1..LIMIT).find(|n| !in_use.contains(n) && !paused.contains(n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_and_slots() {
        let dir =
            std::env::temp_dir().join(format!("lume-widget-instances-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let base = dir.join("ui-preferences.json");
        assert_eq!(path(&base, 0), base);
        assert_eq!(
            path(&base, 3),
            dir.join("ui-preferences.json.instance-3.json")
        );
        std::fs::write(path(&base, 2), "{}").unwrap();
        std::fs::write(path(&base, 5), "{}").unwrap();
        assert_eq!(existing(&base), vec![2, 5]);
        // Slot 7 has no file: not kept.
        save_paused(&base, &[5, 7]).unwrap();
        assert_eq!(paused(&base), vec![5]);
        save_paused(&base, &[]).unwrap();
        assert!(paused(&base).is_empty());
        assert_eq!(free(&[0, 1, 2], &[3]), Some(4));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

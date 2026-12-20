use std::path::PathBuf;

use lume_platform::headless::HeadlessHost;
use lume_platform::{Event, MonitorId, WallpaperKind};

use crate::Wallpaper;
use crate::library::safe_id;

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lume-wallpaper-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn ids_follow_the_original_rule() {
    assert!(safe_id("custom-18f2a"));
    assert!(!safe_id("con.mp4") && !safe_id("COM1") && !safe_id("a/b") && !safe_id("x."));
    assert!(safe_id("com0") && safe_id("console"));
}

#[test]
fn an_imported_video_plays_on_its_monitor_and_survives_a_restart() {
    let root = temp("import");
    let source = root.join("海边.mp4");
    std::fs::write(&source, b"not really a video").unwrap();
    let mut host = HeadlessHost::new();
    let mut wp = Wallpaper::new(root.join("Wallpapers"));
    wp.start(&mut host);
    let display = host.monitors[0].identity.clone();
    let id = wp.import_and_set(&mut host, &display, &source).unwrap();
    let shown = &host.wallpapers.shown[&display];
    assert_eq!(shown.kind, WallpaperKind::Moving);
    assert!(shown.cover && !shown.paused);
    assert!(shown.path.ends_with(format!("media/{id}.mp4")));
    // A new run reads both files back and shows the same.
    let mut host = HeadlessHost::new();
    let mut wp = Wallpaper::new(root.join("Wallpapers"));
    wp.start(&mut host);
    assert!(host.wallpapers.shown.contains_key(&display));
    // Clearing puts back the system's own.
    wp.set(&mut host, &display, None);
    assert!(host.wallpapers.shown.is_empty());
}

#[test]
fn the_original_files_read_and_unplayable_downloads_are_kept() {
    let root = temp("files").join("Wallpapers");
    std::fs::create_dir_all(root.join("media")).unwrap();
    std::fs::write(root.join("media/custom-1.jpg"), b"jpg").unwrap();
    std::fs::write(
        root.join("library.json"),
        r#"{"version":1,"items":[
          {"item":{"id":"custom-1","title":"山","kind":"image","sizeBytes":3,"thumbnailUrl":""},"file":"custom-1.jpg","imported":true,"protectedMedia":false},
          {"item":{"id":"official-9","title":"海","kind":"video","sizeBytes":9},"file":"official-9.apk","imported":false,"protectedMedia":true}]}"#,
    )
    .unwrap();
    std::fs::write(
        root.join("preferences.json"),
        r#"{"version":1,"pauseFullscreen":true,"displays":[
          {"display":"headless-1","wallpaperId":"custom-1","paused":false,"volume":0,"fit":"contain"}]}"#,
    )
    .unwrap();
    let mut host = HeadlessHost::new();
    let mut wp = Wallpaper::new(root.clone());
    wp.start(&mut host);
    let shown = &host.wallpapers.shown["headless-1"];
    assert_eq!(shown.kind, WallpaperKind::Still);
    assert!(!shown.cover);
    assert_eq!(wp.library.playable("official-9"), None);
    wp.library.save().unwrap();
    let saved = std::fs::read_to_string(root.join("library.json")).unwrap();
    assert!(saved.contains("official-9") && saved.contains("thumbnailUrl"));
}

#[test]
fn fullscreen_pauses_moving_wallpapers_only_when_asked() {
    let root = temp("pause");
    let source = root.join("loop.webm");
    std::fs::write(&source, b"webm").unwrap();
    let mut host = HeadlessHost::new();
    let mut wp = Wallpaper::new(root.join("Wallpapers"));
    wp.start(&mut host);
    let display = host.monitors[0].identity.clone();
    wp.import_and_set(&mut host, &display, &source).unwrap();
    let covered = |active| Event::Fullscreen {
        monitor: MonitorId(1),
        active,
    };
    wp.event(&mut host, &covered(true));
    assert!(!host.wallpapers.shown[&display].paused, "off by default");
    wp.playback.pause_fullscreen = true;
    wp.event(&mut host, &covered(true));
    assert!(host.wallpapers.shown[&display].paused);
    wp.event(&mut host, &covered(false));
    assert!(!host.wallpapers.shown[&display].paused);
}

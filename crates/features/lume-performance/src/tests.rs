use lume_platform::Event;
use lume_platform::headless::HeadlessHost;
use lume_platform::performance::Snapshot;
use lume_scene::Op;
use lume_widget::{Board, Instance, Widget};

use crate::{PerformanceWidget, memory, percent, speed};

fn texts(host: &HeadlessHost, w: &PerformanceWidget) -> Vec<String> {
    host.surfaces[&w.surface().unwrap()]
        .scene
        .as_ref()
        .unwrap()
        .ops()
        .iter()
        .filter_map(|op| match op {
            Op::Text { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn tick(w: &mut PerformanceWidget, host: &mut HeadlessHost, board: &mut Board) {
    let id = *host.timers.keys().last().unwrap();
    w.event(host, board, &Event::Timer(id));
}

#[test]
fn readings_show_in_each_style_and_say_when_there_are_none() {
    assert_eq!(percent(Some(36.6)), "37%");
    assert_eq!(percent(None), "--");
    assert_eq!(speed(Some(0.0)), "0 B/s");
    assert_eq!(speed(Some(1536.0)), "1.5 KB/s");
    assert_eq!(speed(Some(52.0 * 1024.0 * 1024.0)), "52 MB/s");
    let dir = std::env::temp_dir().join(format!("lume-performance-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("performance-preferences.json");
    let mut host = HeadlessHost::new();
    let mut board = Board::default();
    let mut w = PerformanceWidget::fresh(0x700, &path);
    w.start(&mut host, &mut board);
    let t = texts(&host, &w);
    assert!(
        t.contains(&"采样中".to_owned()) && t.contains(&"--".to_owned()),
        "{t:?}"
    );
    let s = Snapshot {
        cpu: Some(12.0),
        memory: Some(50.0),
        gpu: Some(3.0),
        download: Some(2048.0),
        upload: Some(0.0),
        used_memory: 8 << 30,
        total_memory: 16 << 30,
    };
    assert_eq!(memory(&s), "8.0 / 16.0 GB");
    host.load = Some(s);
    tick(&mut w, &mut host, &mut board);
    let t = texts(&host, &w);
    assert!(
        t.contains(&"实时".to_owned())
            && t.contains(&"12%".to_owned())
            && t.contains(&"2.0 KB/s".to_owned()),
        "{t:?}"
    );
    // Reading stops answering: after a few seconds it says so.
    host.load = None;
    for _ in 0..3 {
        tick(&mut w, &mut host, &mut board);
    }
    assert!(texts(&host, &w).contains(&"暂不可用".to_owned()));
    assert!(host.load_asks >= 4);
    let _ = std::fs::remove_dir_all(&dir);
}

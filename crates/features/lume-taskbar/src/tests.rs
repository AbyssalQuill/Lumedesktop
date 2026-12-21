use lume_platform::Event;
use lume_platform::headless::HeadlessHost;

use crate::{HideBehavior, TaskbarControl, TaskbarState, Transparency};

fn temp(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("lume-taskbar-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn read(dir: &std::path::Path) -> TaskbarState {
    serde_json::from_slice(&std::fs::read(dir.join("taskbar-state.json")).unwrap()).unwrap()
}

#[test]
fn off_by_default_and_never_touches_the_taskbar() {
    let dir = temp("off");
    let mut host = HeadlessHost::new();
    host.taskbar.auto_hide = true;
    let mut t = TaskbarControl::new(&dir);
    t.start(&mut host);
    assert!(host.taskbar.auto_hide && !host.taskbar.hidden && !host.taskbar.transparent);
}

#[test]
fn auto_hide_is_journaled_and_undone_on_exit() {
    let dir = temp("auto");
    let mut host = HeadlessHost::new();
    host.taskbar.can_be_transparent = true;
    let mut t = TaskbarControl::new(&dir);
    t.start(&mut host);
    t.set(&mut host, |s| {
        s.enabled = true;
        s.auto_hide_taskbar = true;
    });
    assert!(host.taskbar.auto_hide && host.taskbar.transparent);
    let saved = read(&dir);
    assert!(saved.owns_auto_hide && !saved.original_auto_hide && saved.appearances);
    t.event(&mut host, &Event::Exit);
    assert!(!host.taskbar.auto_hide && !host.taskbar.transparent);
    let saved = read(&dir);
    assert!(
        saved.enabled && !saved.owns_auto_hide,
        "choices kept, journal clear"
    );
}

#[test]
fn a_crash_while_fully_hidden_is_put_right_at_the_next_start() {
    let dir = temp("crash");
    // What a run that died with the taskbar hidden leaves behind, in the
    // original's own format.
    std::fs::write(
        dir.join("taskbar-state.json"),
        r#"{"version":2,"enabled":true,"transparentTaskbar":false,"autoHideTaskbar":true,
            "hideBehavior":"fully-hidden","hiddenTaskbars":[{"window":66090,"visible":true}],
            "ownsAutoHide":true,"originalAutoHide":false,"ownsCore":false,"appearances":[]}"#,
    )
    .unwrap();
    let mut host = HeadlessHost::new();
    host.taskbar.auto_hide = true;
    host.taskbar.hidden = true;
    let mut t = TaskbarControl::new(&dir);
    t.state = TaskbarState::default();
    t.start(&mut host);
    // Restored, then hidden again by the choices.
    assert!(host.taskbar.hidden && host.taskbar.auto_hide);
    assert_eq!(t.state.hide_behavior, HideBehavior::FullyHidden);
    t.set(&mut host, |s| s.enabled = false);
    assert!(!host.taskbar.hidden && !host.taskbar.auto_hide);
}

#[test]
fn windows_11_reports_transparency_as_unsupported() {
    let dir = temp("w11");
    let mut host = HeadlessHost::new();
    let mut t = TaskbarControl::new(&dir);
    t.start(&mut host);
    t.set(&mut host, |s| s.enabled = true);
    assert_eq!(t.transparency, Transparency::Unsupported);
    assert!(!read(&dir).appearances);
    let raw: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("taskbar-state.json")).unwrap()).unwrap();
    assert!(raw["hiddenTaskbars"].is_array());
    assert!(raw["appearances"].is_array());
}

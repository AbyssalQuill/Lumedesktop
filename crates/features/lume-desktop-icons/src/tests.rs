use lume_geometry::Point;
use lume_platform::desktop_icons::DesktopInput;
use lume_platform::headless::HeadlessHost;
use lume_platform::{Event, Host};

use crate::{Hider, Prefs};

fn press(h: &mut Hider, host: &mut HeadlessHost, desktop: Option<u64>, time: u32) {
    h.event(
        host,
        &Event::DesktopInput(DesktopInput::Press {
            at: Point::new(500.0, 400.0),
            desktop,
            time,
        }),
    );
}

fn fire(h: &mut Hider, host: &mut HeadlessHost) {
    let id = *host.timers.keys().last().expect("a timer");
    h.event(host, &Event::Timer(id));
}

#[test]
fn the_file_reads_as_the_original() {
    let v = serde_json::json!({"version":1,"enabled":true,"enableAutoHide":false,
        "autoHideDelay":10,"showIconsOnAnyInput":true,"manuallyHidden":true});
    let p = Prefs::read(&v).unwrap();
    assert_eq!((p.enabled, p.delay, p.manually_hidden), (true, 10, true));
    assert_eq!(Prefs::read(&p.write()), Some(p));
    let mut bad = v.clone();
    bad["autoHideDelay"] = 2.into();
    assert_eq!(Prefs::read(&bad), None);
    let mut extra = v;
    extra["more"] = true.into();
    assert_eq!(Prefs::read(&extra), None, "every key, and no other");
}

#[test]
fn a_double_click_on_the_bare_desktop_hides_and_keeps_it() {
    let dir = std::env::temp_dir().join(format!("lume-icons-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("desktop-icons-preferences.json");
    let mut host = HeadlessHost::new();
    let mut h = Hider::new(&path);
    h.start(&mut host);
    assert_eq!(host.desktop_icons.watching, None, "off by default");
    h.set(
        &mut host,
        Prefs {
            enabled: true,
            ..Prefs::default()
        },
    );
    assert_eq!(host.desktop_icons.watching, Some(false), "presses only");
    press(&mut h, &mut host, Some(1), 1000);
    press(&mut h, &mut host, Some(1), 1900);
    assert_eq!(host.desktop_icons.visible, Some(true), "too slow");
    press(&mut h, &mut host, Some(1), 2100);
    assert_eq!(host.desktop_icons.visible, Some(false));
    assert!(h.prefs().manually_hidden);
    // A press elsewhere in between breaks the pair.
    press(&mut h, &mut host, Some(1), 5000);
    press(&mut h, &mut host, None, 5100);
    press(&mut h, &mut host, Some(1), 5200);
    assert_eq!(host.desktop_icons.visible, Some(false));
    // Kept across a restart: hidden again at start.
    host.desktop_icons.visible = Some(true);
    let mut again = Hider::new(&path);
    again.start(&mut host);
    assert_eq!(host.desktop_icons.visible, Some(false));
    // Switched off: the icons come back, the choice stays.
    let off = Prefs {
        enabled: false,
        ..again.prefs()
    };
    again.set(&mut host, off);
    assert_eq!(host.desktop_icons.visible, Some(true));
    assert_eq!(host.desktop_icons.watching, None);
    assert!(Prefs::load(&path).manually_hidden);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn idle_icons_go_and_come_back_at_the_next_input() {
    let dir = std::env::temp_dir().join(format!("lume-icons-idle-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("desktop-icons-preferences.json");
    let mut host = HeadlessHost::new();
    let mut h = Hider::new(&path);
    h.set(
        &mut host,
        Prefs {
            enabled: true,
            auto_hide: true,
            delay: 5,
            ..Prefs::default()
        },
    );
    host.desktop_icons.idle = Some(2000);
    fire(&mut h, &mut host);
    assert_eq!(
        host.desktop_icons.visible,
        Some(true),
        "not idle long enough"
    );
    assert_eq!(host.timers.values().last().copied(), Some(host.now() + 3.0));
    // Not over a fullscreen game.
    host.desktop_icons.idle = Some(9000);
    host.desktop_icons.busy = true;
    fire(&mut h, &mut host);
    assert_eq!(host.desktop_icons.visible, Some(true));
    host.desktop_icons.busy = false;
    fire(&mut h, &mut host);
    assert_eq!(host.desktop_icons.visible, Some(false));
    assert_eq!(host.desktop_icons.watching, Some(true), "now every input");
    assert!(!h.prefs().manually_hidden, "not the user's choice");
    h.event(&mut host, &Event::DesktopInput(DesktopInput::Other));
    assert_eq!(host.desktop_icons.visible, Some(true));
    assert_eq!(host.desktop_icons.watching, Some(false));
    // Lume quits while they are hidden: they come back.
    host.desktop_icons.idle = Some(9000);
    fire(&mut h, &mut host);
    assert_eq!(host.desktop_icons.visible, Some(false));
    h.stop(&mut host);
    assert_eq!(host.desktop_icons.visible, Some(true));
    let _ = std::fs::remove_dir_all(&dir);
}

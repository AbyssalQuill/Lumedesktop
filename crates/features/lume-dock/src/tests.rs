//! Behavior tests on the headless host: what a user would see and what the
//! dock asks of Windows.

use std::path::{Path, PathBuf};

use lume_geometry::Point;
use lume_platform::headless::{AppCall, HeadlessHost};
use lume_platform::{
    App, AppWindow, Button, DropEvent, Event, Modifiers, PointerEvent, Program, SurfaceId,
    TargetInfo, WindowId,
};

use crate::{Dock, DockConfig, DockRequest, Kind, Preferences};

struct Rig {
    dock: Dock,
    host: HeadlessHost,
    time: f64,
}

impl Rig {
    fn new(pinned: &[&str], programs: Vec<Program>) -> Self {
        let mut host = HeadlessHost::new();
        host.apps.programs = programs;
        for p in pinned {
            host.apps.targets.insert(
                PathBuf::from(p),
                TargetInfo {
                    name: stem(p),
                    exe: Some(PathBuf::from(p.replace(".lnk", ".exe"))),
                    recycle_bin: p.contains("Recycle"),
                    recyclable: true,
                    opens_files: true,
                },
            );
        }
        let prefs = Preferences {
            enabled: true,
            pinned: pinned.iter().map(PathBuf::from).collect(),
            ..Default::default()
        };
        let mut dock = Dock::new(
            prefs,
            DockConfig {
                lume_exe: r"C:\Lume\Lume.exe".into(),
                monitor: None,
            },
        );
        dock.start(&mut host);
        Self {
            dock,
            host,
            time: 0.0,
        }
    }

    fn surface(&self) -> SurfaceId {
        self.host.surface("dock").unwrap().0
    }

    fn send(&mut self, event: &Event) {
        self.dock.event(&mut self.host, event);
    }

    /// Runs frames until the dock stops asking (or `max` seconds pass).
    /// Returns whether it went idle.
    fn settle(&mut self, max: f64) -> bool {
        let end = self.time + max;
        while self.host.take_frame_request() {
            if self.time > end {
                return false;
            }
            self.time += 1.0 / 60.0;
            let t = self.time;
            self.send(&Event::Frame { time: t });
        }
        true
    }

    fn pointer(&mut self, at: Point, event: PointerEvent) {
        let surface = self.surface();
        self.send(&Event::Pointer {
            surface,
            position: at,
            event,
            modifiers: Modifiers::default(),
        });
    }

    fn index(&self, kind: Kind, name: &str) -> usize {
        self.dock
            .items()
            .iter()
            .position(|i| i.kind == kind && (name.is_empty() || i.name == name))
            .unwrap()
    }

    fn center(&self, i: usize) -> Point {
        self.dock.icon_rect(i).center()
    }

    fn click(&mut self, at: Point) {
        self.pointer(at, PointerEvent::Move);
        self.pointer(at, PointerEvent::Down(Button::Primary));
        self.pointer(at, PointerEvent::Up(Button::Primary));
    }
}

fn stem(p: &str) -> String {
    p.rsplit('\\')
        .next()
        .unwrap()
        .split('.')
        .next()
        .unwrap()
        .to_owned()
}

fn program(exe: &str, windows: u64, foreground: bool) -> Program {
    Program {
        exe: exe.into(),
        name: stem(exe),
        windows: (1..=windows)
            .map(|n| AppWindow {
                id: WindowId(n),
                title: String::new(),
                minimized: false,
            })
            .collect(),
        foreground,
    }
}

#[test]
fn starts_idle_and_draws_once() {
    let mut rig = Rig::new(&[r"C:\A\Mail.lnk"], vec![]);
    let (_, s) = rig.host.surface("dock").unwrap();
    assert!(s.visible && s.presents == 1);
    assert!(rig.settle(1.0));
    assert!(
        !rig.host.take_frame_request(),
        "an untouched dock asks for no frames"
    );
}

#[test]
fn hover_magnifies_neighbours_then_settles() {
    let mut rig = Rig::new(
        &[
            r"C:\A\One.lnk",
            r"C:\A\Two.lnk",
            r"C:\A\Three.lnk",
            r"C:\A\Four.lnk",
        ],
        vec![],
    );
    let two = rig.index(Kind::Pinned, "Two");
    let at = rig.center(two);
    rig.pointer(at, PointerEvent::Move);
    assert!(rig.settle(3.0), "springs settle and the clock stops");
    let scale = |rig: &Rig, i: usize| rig.dock.icon_rect(i).width() / crate::metrics::ICON;
    assert!(
        (scale(&rig, two) - 1.5).abs() < 0.03,
        "{}",
        scale(&rig, two)
    );
    assert!(scale(&rig, two - 1) > 1.2 && scale(&rig, two + 1) > 1.2);
    let launchpad = rig.index(Kind::Launchpad, "");
    assert!(scale(&rig, launchpad) < scale(&rig, two - 1));
    rig.pointer(at, PointerEvent::Leave);
    assert!(rig.settle(3.0));
    assert!(
        (scale(&rig, two) - 1.0).abs() < 0.01,
        "leaving restores rest size"
    );
}

#[test]
fn clicks_launch_focus_minimize_and_cycle() {
    let mut rig = Rig::new(&[r"C:\A\Mail.lnk"], vec![]);
    let mail = rig.index(Kind::Pinned, "Mail");
    let at = rig.center(mail);
    rig.click(at);
    assert_eq!(
        rig.host.apps.calls,
        [AppCall::Launch(r"C:\A\Mail.lnk".into(), vec![])]
    );

    let mut rig = Rig::new(
        &[r"C:\A\Mail.lnk"],
        vec![program(r"C:\A\Mail.exe", 1, true)],
    );
    let at = rig.center(rig.index(Kind::Pinned, "Mail"));
    rig.click(at);
    assert_eq!(rig.host.apps.calls, [AppCall::Minimize(WindowId(1))]);

    let mut rig = Rig::new(&[], vec![program(r"C:\B\Code.exe", 3, true)]);
    let at = rig.center(rig.index(Kind::Running, "Code"));
    rig.click(at);
    assert_eq!(
        rig.host.apps.calls,
        [AppCall::Focus(WindowId(3))],
        "cycles to the back-most window"
    );
}

#[test]
fn system_items_route_to_the_shell() {
    let mut rig = Rig::new(&[], vec![]);
    let at = rig.center(rig.index(Kind::Launchpad, ""));
    rig.click(at);
    let at = rig.center(rig.index(Kind::ControlCenter, ""));
    rig.click(at);
    let requests = rig.dock.take_requests();
    assert_eq!(requests[0], DockRequest::ToggleLaunchpad);
    assert!(matches!(
        requests[1],
        DockRequest::ToggleControlCenter { .. }
    ));
}

#[test]
fn dragging_reorders_and_saves() {
    let mut rig = Rig::new(
        &[r"C:\A\One.lnk", r"C:\A\Two.lnk", r"C:\A\Three.lnk"],
        vec![],
    );
    let one = rig.center(rig.index(Kind::Pinned, "One"));
    let three = rig.center(rig.index(Kind::Pinned, "Three"));
    rig.pointer(one, PointerEvent::Move);
    rig.pointer(one, PointerEvent::Down(Button::Primary));
    let mut x = one.x;
    while x < three.x + 40.0 {
        x += 12.0;
        rig.pointer(Point::new(x, one.y), PointerEvent::Move);
        rig.settle(0.05);
    }
    assert!(
        rig.host.surface("dock-drag").is_some(),
        "the dragged icon follows the pointer in its own surface"
    );
    rig.pointer(Point::new(x, one.y), PointerEvent::Up(Button::Primary));
    assert!(rig.host.surface("dock-drag").is_none());
    let names: Vec<String> = rig
        .dock
        .prefs()
        .pinned
        .iter()
        .map(|p| stem(&p.to_string_lossy()))
        .collect();
    assert_eq!(names, ["Two", "Three", "One"]);
    assert!(
        rig.dock
            .take_requests()
            .contains(&DockRequest::PrefsChanged)
    );
    assert!(rig.settle(3.0));
}

#[test]
fn dragging_off_the_dock_unpins() {
    let mut rig = Rig::new(&[r"C:\A\One.lnk", r"C:\A\Two.lnk"], vec![]);
    let one = rig.center(rig.index(Kind::Pinned, "One"));
    rig.pointer(one, PointerEvent::Move);
    rig.pointer(one, PointerEvent::Down(Button::Primary));
    for dy in 1..=12 {
        rig.pointer(
            Point::new(one.x, one.y - dy as f32 * 12.0),
            PointerEvent::Move,
        );
    }
    rig.pointer(
        Point::new(one.x, one.y - 144.0),
        PointerEvent::Up(Button::Primary),
    );
    assert_eq!(rig.dock.prefs().pinned, [PathBuf::from(r"C:\A\Two.lnk")]);
}

#[test]
fn files_open_with_an_app_or_pin_shortcuts() {
    let mut rig = Rig::new(&[r"C:\A\Editor.lnk"], vec![]);
    let surface = rig.surface();
    let at = rig.center(rig.index(Kind::Pinned, "Editor"));
    let doc = vec![PathBuf::from(r"D:\notes.txt")];
    rig.send(&Event::Drop {
        surface,
        event: DropEvent::Over {
            position: at,
            paths: doc.clone(),
            modifiers: Modifiers::default(),
        },
    });
    rig.send(&Event::Drop {
        surface,
        event: DropEvent::Drop {
            position: at,
            paths: doc.clone(),
            modifiers: Modifiers::default(),
        },
    });
    assert_eq!(
        rig.host.apps.calls,
        [AppCall::Launch(r"C:\A\Editor.lnk".into(), doc)]
    );

    let link = vec![PathBuf::from(r"C:\Links\Game.lnk")];
    let edge = Point::new(
        rig.dock
            .icon_rect(rig.index(Kind::Pinned, "Editor"))
            .right()
            + 2.0,
        at.y,
    );
    rig.send(&Event::Drop {
        surface,
        event: DropEvent::Drop {
            position: edge,
            paths: link,
            modifiers: Modifiers::default(),
        },
    });
    assert!(rig.dock.prefs().is_pinned(Path::new(r"C:\Links\Game.lnk")));
}

#[test]
fn recycle_drop_waits_for_the_shell_then_animates() {
    let mut rig = Rig::new(&[r"C:\Recycle Bin.lnk"], vec![]);
    let surface = rig.surface();
    let at = rig.center(rig.index(Kind::Pinned, "Recycle Bin"));
    let files = vec![PathBuf::from(r"D:\old.txt")];
    rig.send(&Event::Drop {
        surface,
        event: DropEvent::Drop {
            position: at,
            paths: files.clone(),
            modifiers: Modifiers::default(),
        },
    });
    assert_eq!(rig.host.recycled, files);
    rig.send(&Event::Recycled { ok: true });
    assert!(rig.settle(1.0), "absorb + settle finish in under a second");
}

#[test]
fn right_click_shows_the_explorer_menu_for_apps() {
    let mut rig = Rig::new(&[r"C:\A\Mail.lnk"], vec![]);
    let at = rig.center(rig.index(Kind::Pinned, "Mail"));
    rig.pointer(at, PointerEvent::Move);
    rig.pointer(at, PointerEvent::Down(Button::Secondary));
    rig.pointer(at, PointerEvent::Up(Button::Secondary));
    let menu = &rig.host.menus[0].menu;
    assert_eq!(
        menu.shell_item.as_deref(),
        Some(Path::new(r"C:\A\Mail.lnk"))
    );
}

#[test]
fn glyphs_turn_dark_on_a_light_backdrop() {
    let mut rig = Rig::new(&[], vec![]);
    assert_eq!(rig.dock.tone.value(), 0.0);
    rig.host.luminance = Some(0.9);
    rig.send(&Event::BackdropChanged);
    assert!(rig.settle(1.0));
    assert_eq!(rig.dock.tone.value(), 1.0);
    rig.host.luminance = Some(0.57);
    rig.send(&Event::BackdropChanged);
    assert_eq!(
        rig.dock.tone.to, 1.0,
        "inside the hysteresis band nothing flips"
    );
}

#[test]
fn reads_old_files_with_unknown_keys() {
    let prefs: Preferences = serde_json::from_str(
        r#"{"version":1,"enabled":true,"frosted":false,"pinned":[],"added":[],"newer":1}"#,
    )
    .unwrap();
    assert!(prefs.enabled);
}

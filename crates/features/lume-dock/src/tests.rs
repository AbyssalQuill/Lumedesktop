//! Behavior tests on the headless host: what a user would see and what the
//! dock asks of Windows.

use std::path::{Path, PathBuf};

use lume_geometry::{Edge, Point};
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

    /// Delivers every pending timer, soonest first.
    fn fire_timers(&mut self) {
        for id in self.host.take_timers() {
            self.send(&Event::Timer(id));
        }
    }

    fn preview(&mut self, at: Point, event: PointerEvent) {
        let surface = self.host.surface("dock-preview").unwrap().0;
        self.send(&Event::Pointer {
            surface,
            position: at,
            event,
            modifiers: Modifiers::default(),
        });
    }

    fn preview_visible(&self) -> bool {
        self.host
            .surface("dock-preview")
            .is_some_and(|(_, s)| s.visible)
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
                title: format!("Window {n}"),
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
    let at = rig.center(rig.index(Kind::Running, "Mail"));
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
fn with_animation_on_windows_pour_into_and_out_of_their_icon() {
    let mut rig = Rig::new(
        &[r"C:\A\Mail.lnk"],
        vec![program(r"C:\A\Mail.exe", 1, true)],
    );
    rig.dock.prefs.animation = true;
    let mail = rig.index(Kind::Running, "Mail");
    let at = rig.center(mail);
    rig.click(at);
    let (window, genie, minimizing) = rig.host.genies[0];
    assert_eq!((window, minimizing), (WindowId(1), true));
    assert_eq!(genie.edge, Edge::Bottom);
    assert!((genie.seconds - 0.4).abs() < 1e-6);
    let origin = rig.host.surface("dock").unwrap().1.spec.bounds.origin;
    let z = rig.dock.frame.zoom;
    let on_screen = Point::new(origin.x + at.x * z, origin.y + at.y * z);
    assert!(
        genie.icon.contains(on_screen),
        "{:?} {on_screen:?}",
        genie.icon
    );
    assert_eq!(rig.host.apps.calls, [AppCall::Minimize(WindowId(1))]);
    // Not in front: it comes back out of the icon.
    let mut rig = Rig::new(&[], vec![program(r"C:\B\Code.exe", 2, false)]);
    rig.dock.prefs.animation = true;
    let at = rig.center(rig.index(Kind::Running, "Code"));
    rig.click(at);
    assert_eq!(rig.host.genies.len(), 1);
    assert!(!rig.host.genies[0].2);
    assert_eq!(rig.host.apps.calls, [AppCall::Focus(WindowId(1))]);
    // Restoring can be left plain.
    let mut rig = Rig::new(&[], vec![program(r"C:\B\Code.exe", 2, false)]);
    rig.dock.prefs.animation = true;
    rig.dock.prefs.animate_restore = false;
    let at = rig.center(rig.index(Kind::Running, "Code"));
    rig.click(at);
    assert!(rig.host.genies.is_empty());
}

#[test]
fn system_items_route_to_the_shell() {
    let mut rig = Rig::new(&[], vec![]);
    let at = rig.center(rig.index(Kind::Launchpad, ""));
    rig.click(at);
    let at = rig.center(rig.index(Kind::ControlCenter, ""));
    rig.click(at);
    let requests = rig.dock.take_requests();
    assert!(matches!(requests[0], DockRequest::ToggleLaunchpad { .. }));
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

fn card_center(n: usize) -> Point {
    use crate::preview::{CARD, CARD_GAP};
    Point::new(
        n as f32 * (CARD.width + CARD_GAP) + CARD.width / 2.0,
        CARD.height / 2.0,
    )
}

fn thumbnails(rig: &Rig) -> Vec<u64> {
    let (_, s) = rig.host.surface("dock-preview").unwrap();
    s.scene
        .as_ref()
        .unwrap()
        .ops()
        .iter()
        .filter_map(|op| match op {
            lume_scene::Op::Thumbnail { window, .. } => Some(*window),
            _ => None,
        })
        .collect()
}

#[test]
fn hovering_a_running_app_opens_its_window_gallery() {
    let mut rig = Rig::new(&[], vec![program(r"C:\B\Code.exe", 3, false)]);
    let code = rig.index(Kind::Running, "Code");
    let at = rig.center(code);
    rig.pointer(at, PointerEvent::Move);
    assert!(rig.settle(3.0));
    assert_eq!(rig.host.timers.values().copied().collect::<Vec<_>>(), [0.5]);
    assert!(
        rig.host.surface("dock-preview").is_none(),
        "nothing before the delay"
    );
    rig.fire_timers();
    assert!(rig.preview_visible());
    assert!(rig.settle(1.0), "the opening slide ends");
    assert_eq!(thumbnails(&rig), [1, 2, 3]);
    let (_, s) = rig.host.surface("dock-preview").unwrap();
    assert!(
        s.spec.bounds.bottom()
            <= rig
                .dock
                .frame
                .to_screen(rig.dock.frame.rect(rig.dock.plate_rect()))
                .y()
    );
    // No hover label while the gallery is open.
    let label = rig
        .dock
        .scene()
        .ops()
        .iter()
        .any(|op| matches!(op, lume_scene::Op::Text { text, .. } if text == "Code"));
    assert!(!label);

    rig.preview(card_center(1), PointerEvent::Move);
    rig.preview(card_center(1), PointerEvent::Down(Button::Primary));
    rig.preview(card_center(1), PointerEvent::Up(Button::Primary));
    assert_eq!(rig.host.apps.calls, [AppCall::Focus(WindowId(2))]);
    assert!(
        !rig.preview_visible(),
        "choosing a window closes the gallery"
    );
}

#[test]
fn the_gallery_waits_while_the_pointer_crosses_over() {
    let mut rig = Rig::new(&[], vec![program(r"C:\B\Code.exe", 2, false)]);
    let at = rig.center(rig.index(Kind::Running, "Code"));
    rig.pointer(at, PointerEvent::Move);
    rig.settle(3.0);
    rig.fire_timers();
    rig.settle(1.0);

    rig.pointer(at, PointerEvent::Leave);
    rig.settle(1.0);
    assert_eq!(rig.host.timers.len(), 1, "leave grace armed");
    rig.preview(card_center(0), PointerEvent::Move);
    assert!(rig.host.timers.is_empty(), "entering the gallery keeps it");
    assert!(rig.preview_visible());

    rig.preview(card_center(0), PointerEvent::Leave);
    rig.fire_timers();
    assert!(!rig.preview_visible(), "gone after the grace period");
}

#[test]
fn pinned_apps_without_windows_open_no_gallery() {
    let mut rig = Rig::new(&[r"C:\A\Mail.lnk"], vec![]);
    let at = rig.center(rig.index(Kind::Pinned, "Mail"));
    rig.pointer(at, PointerEvent::Move);
    rig.settle(3.0);
    assert!(rig.host.timers.is_empty());
}

#[test]
fn summoning_raises_the_dock_over_fullscreen_apps() {
    let mut rig = Rig::new(&[r"C:\A\Mail.lnk"], vec![]);
    let monitor = rig.host.monitors[0].id;
    rig.send(&Event::Fullscreen {
        monitor,
        active: true,
    });
    assert!(!rig.host.surface("dock").unwrap().1.visible);
    rig.dock.set_summoned(&mut rig.host, true);
    let (_, s) = rig.host.surface("dock").unwrap();
    assert!(s.visible && s.spec.layer == lume_platform::Layer::Overlay);
    rig.dock.set_summoned(&mut rig.host, false);
    let (_, s) = rig.host.surface("dock").unwrap();
    assert!(!s.visible && s.spec.layer == lume_platform::Layer::Desktop);
}

#[test]
fn work_area_reservation_tracks_pref_and_fullscreen() {
    let mut rig = Rig::new(&[r"C:\A\Mail.lnk"], vec![]);
    let monitor = rig.host.monitors[0].id;
    assert!(rig.host.reserved_work_areas.is_empty());

    let mut next = rig.dock.prefs().clone();
    next.reserve_work_area = true;
    rig.dock.set_prefs(&mut rig.host, next);
    let band = rig
        .host
        .reserved_work_areas
        .get(&monitor)
        .copied()
        .expect("appbar band registered");
    assert_eq!(band.0, Edge::Bottom);
    assert!(band.1 > 40.0);

    // Fullscreen releases the reserved band; leaving fullscreen restores it.
    rig.send(&Event::Fullscreen {
        monitor,
        active: true,
    });
    assert!(!rig.host.reserved_work_areas.contains_key(&monitor));
    rig.send(&Event::Fullscreen {
        monitor,
        active: false,
    });
    assert!(rig.host.reserved_work_areas.contains_key(&monitor));

    // Closing the dock releases the reserved band.
    rig.dock.close(&mut rig.host);
    assert!(rig.host.reserved_work_areas.is_empty());
}

#[test]
fn preview_card_closes_window_via_button_and_right_click() {
    let mut rig = Rig::new(&[], vec![program(r"C:\B\Code.exe", 2, false)]);
    let at = rig.center(rig.index(Kind::Running, "Code"));
    rig.pointer(at, PointerEvent::Move);
    rig.settle(3.0);
    rig.fire_timers();
    rig.settle(1.0);
    assert_eq!(thumbnails(&rig), [1, 2]);

    // Right-click on second card closes window 2 immediately.
    rig.preview(card_center(1), PointerEvent::Down(Button::Secondary));
    rig.preview(card_center(1), PointerEvent::Up(Button::Secondary));
    assert_eq!(rig.host.apps.calls, [AppCall::Close(WindowId(2))]);
    assert_eq!(thumbnails(&rig), [1]);

    // Left-click the top-right × button of the remaining card closes window 1.
    // Card 0 origin is (0, 0), width CARD.width (216), INSET 8, CLOSE_SIZE 22 -> × center (197, 20).
    let close_at = Point::new(crate::preview::CARD.width - 19.0, 20.0);
    rig.preview(close_at, PointerEvent::Move);
    rig.preview(close_at, PointerEvent::Down(Button::Primary));
    rig.preview(close_at, PointerEvent::Up(Button::Primary));
    assert_eq!(
        rig.host.apps.calls,
        [AppCall::Close(WindowId(2)), AppCall::Close(WindowId(1))]
    );
    assert!(!rig.preview_visible(), "closing the last window hides the gallery");
}

#[test]
fn notification_area_opens_native_windows_tray_without_tooltip_overlap() {
    let mut rig = Rig::new(&[], vec![]);
    let i = rig.index(Kind::NotificationArea, "");
    let at = rig.center(i);
    rig.pointer(at, PointerEvent::Move);
    rig.settle(0.2);
    rig.click(at);
    assert!(
        rig.host
            .shell
            .iter()
            .any(|c| matches!(c, lume_platform::ShellCommand::TrayOverflow { .. })),
        "notification area must open Windows' native overflow flyout"
    );
    assert!(!rig.dock.hover, "hover label clears immediately before tray opens");
}

#[test]
fn summoned_dock_auto_retracts_smoothly_when_pointer_leaves() {
    let mut rig = Rig::new(&[r"C:\A\Mail.lnk"], vec![]);
    rig.dock.set_summoned(&mut rig.host, true);
    assert!(rig.dock.is_summoned());
    assert!(rig.settle(1.0), "glide-in spring settles");

    // Pointer enters then leaves dock, cursor now far from dock.
    let at = rig.center(rig.index(Kind::Pinned, "Mail"));
    rig.pointer(at, PointerEvent::Move);
    rig.host.cursor = Some(Point::new(500.0, 200.0));
    rig.pointer(at, PointerEvent::Leave);
    rig.fire_timers();
    let reqs = rig.dock.take_requests();
    assert!(
        reqs.contains(&DockRequest::EndSummon),
        "leaving a summoned dock requests auto-retract"
    );

    rig.dock.retract(&mut rig.host);
    assert!(!rig.dock.is_summoned());
    assert!(rig.settle(1.5), "glide-out spring settles");
    let (_, s) = rig.host.surface("dock").unwrap();
    assert_eq!(s.spec.layer, lume_platform::Layer::Desktop);
}

#[test]
fn minimized_windows_show_live_thumbnails_only_on_the_right_running_section() {
    let mut p = program(r"C:\A\Mail.exe", 1, false);
    p.windows[0].minimized = true;
    let mut rig = Rig::new(&[r"C:\A\Mail.lnk"], vec![p]);

    // Hovering the pinned launcher on the left must NOT open a preview gallery.
    let left = rig.center(rig.index(Kind::Pinned, "Mail"));
    rig.pointer(left, PointerEvent::Move);
    rig.settle(1.0);
    assert!(rig.host.timers.is_empty(), "left pinned items never arm previews");

    // Hovering the right-hand running icon opens the gallery with a live DWM thumbnail
    // even when the window is minimized.
    let right = rig.center(rig.index(Kind::Running, "Mail"));
    rig.pointer(right, PointerEvent::Move);
    rig.settle(1.0);
    rig.fire_timers();
    rig.settle(0.5);
    assert!(rig.preview_visible());
    assert_eq!(thumbnails(&rig), [1]);
}

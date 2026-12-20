//! Behavior tests on the headless host: pointer and keys in, launches,
//! scenes and saved arrangements out.

use std::path::PathBuf;

use lume_geometry::{Edge, Point, Rect, Size};
use lume_platform::headless::{AppCall, HeadlessHost};
use lume_platform::{
    Button, DesktopItem, DropEvent, Event, Key, Modifiers, PointerEvent, SurfaceId,
};
use lume_scene::Op;
use lume_shelf::{Collection, Shelf};

use crate::{Anchor, Launchpad, LaunchpadConfig, LaunchpadRequest, MARGIN};

struct Rig {
    host: HeadlessHost,
    pad: Launchpad,
    time: f64,
}

fn desk(name: &str) -> PathBuf {
    PathBuf::from(format!("C:\\Users\\me\\Desktop\\{name}.lnk"))
}

const ANCHOR: Anchor = Anchor {
    work_area: Rect {
        origin: Point { x: 0.0, y: 0.0 },
        size: Size {
            width: 1920.0,
            height: 1032.0,
        },
    },
    dock: None,
    edge: Edge::Bottom,
};

impl Rig {
    fn new(names: &[&str], shelf: Shelf) -> Self {
        let mut host = HeadlessHost::new();
        host.apps.desktop = names
            .iter()
            .map(|n| DesktopItem {
                path: desk(n),
                folder: false,
            })
            .collect();
        Self {
            host,
            pad: Launchpad::new(LaunchpadConfig::default(), shelf),
            time: 0.0,
        }
    }

    fn open(&mut self) {
        assert!(self.pad.open(&mut self.host, ANCHOR));
        self.focus(true);
        self.settle();
    }

    fn surface(&self) -> SurfaceId {
        self.host.surface("launchpad").unwrap().0
    }

    #[allow(clippy::needless_pass_by_value)] // reads better at the call sites
    fn send(&mut self, e: Event) {
        self.pad.event(&mut self.host, &e);
    }

    fn settle(&mut self) {
        for _ in 0..600 {
            if !self.host.take_frame_request() {
                return;
            }
            self.time += 1.0 / 60.0;
            self.send(Event::Frame { time: self.time });
        }
        panic!("never settled");
    }

    fn focus(&mut self, focused: bool) {
        let surface = self.surface();
        self.send(Event::Focus { surface, focused });
    }

    /// Pointer at panel DIPs.
    fn pointer(&mut self, at: Point, event: PointerEvent) {
        let surface = self.surface();
        self.send(Event::Pointer {
            surface,
            position: Point::new(at.x + MARGIN, at.y + MARGIN),
            event,
            modifiers: Modifiers::default(),
        });
    }

    fn click(&mut self, at: Point) {
        self.pointer(at, PointerEvent::Move);
        self.pointer(at, PointerEvent::Down(Button::Primary));
        self.pointer(at, PointerEvent::Up(Button::Primary));
    }

    fn key(&mut self, key: Key) {
        let surface = self.surface();
        self.send(Event::Key {
            surface,
            key,
            modifiers: Modifiers::default(),
        });
    }

    fn typed(&mut self, text: &str) {
        let surface = self.surface();
        self.send(Event::Text {
            surface,
            text: text.into(),
        });
    }

    /// The names on the current page, in order.
    fn names(&self) -> Vec<String> {
        self.pad
            .page_items()
            .into_iter()
            .map(|(_, i)| self.pad.entry(i).name.clone())
            .collect()
    }

    fn cell_center(&self, slot: usize) -> Point {
        self.pad.layout.cell(slot).center()
    }

    fn texts(&self) -> Vec<String> {
        let scene = self
            .host
            .surface("launchpad")
            .unwrap()
            .1
            .scene
            .clone()
            .unwrap();
        scene
            .ops()
            .iter()
            .filter_map(|op| match op {
                Op::Text { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }
}

#[test]
fn opens_above_the_dock_and_grows_from_a_droplet() {
    let mut rig = Rig::new(&["b", "a"], Shelf::default());
    let dock = Rect::new(700.0, 950.0, 520.0, 72.0);
    assert!(rig.pad.open(
        &mut rig.host,
        Anchor {
            dock: Some(dock),
            ..ANCHOR
        }
    ));
    let (id, s) = rig.host.surface("launchpad").unwrap();
    assert_eq!(
        s.spec.bounds,
        Rect::new(510.0, 394.0, 900.0, 540.0).outset(MARGIN)
    );
    assert!(s.visible && s.spec.keyboard);
    assert_eq!(rig.host.focused, Some(id));
    assert_eq!(rig.host.apps.desktop_refreshes, 1);
    // The first frame is the droplet: narrow and sunk.
    rig.time = 1.0;
    rig.send(Event::Frame { time: 1.0 });
    let scene = rig
        .host
        .surface("launchpad")
        .unwrap()
        .1
        .scene
        .clone()
        .unwrap();
    let frame = scene
        .ops()
        .iter()
        .find_map(|op| match op {
            Op::Backdrop { rect, .. } => Some(*rect),
            _ => None,
        })
        .unwrap();
    assert!(frame.width() < 900.0 * 0.6 && frame.y() > MARGIN);
    rig.settle();
    assert_eq!(rig.names(), ["a", "b"]);
    assert!(rig.texts().contains(&"搜索桌面项目".to_owned()));
}

#[test]
fn clicking_an_item_launches_it_and_closes() {
    let mut rig = Rig::new(&["a", "b"], Shelf::default());
    rig.open();
    let at = rig.cell_center(1);
    rig.click(at);
    assert_eq!(rig.host.apps.calls, [AppCall::Launch(desk("b"), vec![])]);
    assert!(!rig.pad.is_open());
    rig.settle();
    assert!(!rig.host.surface("launchpad").unwrap().1.visible);
}

#[test]
fn typing_filters_and_escape_clears_before_closing() {
    let mut rig = Rig::new(
        &["Visual Studio Code", "Steam", "Code Notes"],
        Shelf::default(),
    );
    rig.open();
    rig.typed("co");
    rig.typed("de");
    assert_eq!(rig.names(), ["Code Notes", "Visual Studio Code"]);
    rig.typed(" vis");
    assert_eq!(rig.names(), ["Visual Studio Code"]);
    for _ in 0..4 {
        rig.key(Key::Backspace);
    }
    assert_eq!(rig.names().len(), 2);
    rig.typed("zzz");
    rig.settle();
    assert!(rig.texts().contains(&"没有找到匹配的项目".to_owned()));
    rig.key(Key::Escape);
    assert_eq!(rig.names().len(), 3);
    assert!(rig.pad.is_open());
    rig.key(Key::Escape);
    assert!(!rig.pad.is_open());
}

#[test]
fn enter_opens_the_first_match() {
    let mut rig = Rig::new(&["Steam", "Code"], Shelf::default());
    rig.open();
    rig.typed("st");
    rig.key(Key::Enter);
    assert_eq!(
        rig.host.apps.calls,
        [AppCall::Launch(desk("Steam"), vec![])]
    );
}

#[test]
fn pages_turn_by_wheel_chevron_and_arrow_keys() {
    let names: Vec<String> = (0..30).map(|i| format!("app{i:02}")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut rig = Rig::new(&refs, Shelf::default());
    rig.open();
    assert_eq!(rig.pad.pages(), 2);
    assert!(rig.texts().contains(&"1 / 2".to_owned()));
    let at = rig.cell_center(0);
    rig.pointer(at, PointerEvent::Scroll { dx: 0.0, dy: -1.0 });
    assert_eq!(rig.pad.page, 1);
    assert_eq!(rig.names()[0], "app21");
    let previous = rig.pad.layout.previous.center();
    rig.pointer(previous, PointerEvent::Down(Button::Primary));
    assert_eq!(rig.pad.page, 0);
    rig.key(Key::Right);
    assert_eq!(rig.pad.page, 1);
    rig.key(Key::Left);
    assert_eq!(rig.pad.page, 0);
    rig.settle();
}

#[test]
fn dragging_rearranges_and_saves_the_order() {
    let mut rig = Rig::new(&["a", "b", "c"], Shelf::default());
    rig.open();
    let from = rig.cell_center(0);
    let to = rig.cell_center(2);
    rig.pointer(from, PointerEvent::Down(Button::Primary));
    rig.pointer(Point::new(from.x + 20.0, from.y), PointerEvent::Move);
    assert!(rig.pad.drag.is_some());
    rig.pointer(to, PointerEvent::Move);
    assert_eq!(
        rig.names(),
        ["b", "c", "a"],
        "the slot opens while dragging"
    );
    rig.pointer(to, PointerEvent::Up(Button::Primary));
    assert_eq!(rig.pad.take_requests(), [LaunchpadRequest::ShelfChanged]);
    assert_eq!(rig.names(), ["b", "c", "a"]);
    assert!(rig.host.apps.calls.is_empty(), "a drag never launches");
    rig.settle();
}

#[test]
fn dropping_on_a_collection_moves_the_item_in() {
    let shelf = Shelf {
        collections: vec![Collection {
            id: "g".into(),
            title: "游戏".into(),
            paths: vec![],
        }],
        ..Shelf::default()
    };
    let mut rig = Rig::new(&["a", "b"], shelf);
    rig.open();
    assert_eq!(rig.names(), ["a", "b", "游戏"]);
    let from = rig.cell_center(0);
    let tile = rig.cell_center(2);
    rig.pointer(from, PointerEvent::Down(Button::Primary));
    rig.pointer(Point::new(from.x + 30.0, from.y), PointerEvent::Move);
    rig.pointer(tile, PointerEvent::Move);
    rig.pointer(tile, PointerEvent::Up(Button::Primary));
    assert_eq!(rig.pad.shelf().collections[0].paths, [desk("a")]);
    assert_eq!(rig.names(), ["b", "游戏"]);
}

#[test]
fn losing_focus_closes_but_a_menu_does_not() {
    let mut rig = Rig::new(&["a"], Shelf::default());
    rig.open();
    let at = rig.cell_center(0);
    rig.pointer(at, PointerEvent::Down(Button::Secondary));
    assert_eq!(rig.host.menus.len(), 1);
    rig.focus(false);
    assert!(rig.pad.is_open());
    let token = rig.host.menus[0].token;
    rig.send(Event::Menu {
        token,
        item: Some(1),
    });
    assert_eq!(rig.pad.shelf().removed, [desk("a")], "从启动台移除");
    assert!(rig.names().is_empty());
    rig.focus(false);
    assert!(!rig.pad.is_open());
}

#[test]
fn files_dropped_on_the_panel_are_added() {
    let mut rig = Rig::new(&[], Shelf::default());
    rig.open();
    let surface = rig.surface();
    rig.send(Event::Drop {
        surface,
        event: DropEvent::Drop {
            position: Point::new(300.0, 300.0),
            paths: vec!["D:\\Tools\\zed.exe".into()],
            modifiers: Modifiers::default(),
        },
    });
    assert_eq!(rig.pad.shelf().added, [PathBuf::from("D:\\Tools\\zed.exe")]);
    assert_eq!(rig.pad.take_requests(), [LaunchpadRequest::ShelfChanged]);
    assert_eq!(rig.names().len(), 1);
}

#[test]
fn the_ime_follows_the_caret_and_composition_draws_inline() {
    let mut rig = Rig::new(&["a"], Shelf::default());
    rig.open();
    let before = rig.host.text_input.unwrap();
    rig.typed("ab");
    let after = rig.host.text_input.unwrap();
    assert!(after.x() > before.x());
    let surface = rig.surface();
    rig.send(Event::Composition {
        surface,
        text: "ni".into(),
        caret: 2,
    });
    assert!(rig.texts().contains(&"abni".to_owned()));
    rig.typed("你");
    assert!(rig.texts().contains(&"ab你".to_owned()));
}

#[test]
fn reduced_motion_opens_and_closes_at_once() {
    let mut rig = Rig::new(&["a"], Shelf::default());
    rig.host.motion = lume_motion::Motion::Reduced;
    assert!(rig.pad.open(&mut rig.host, ANCHOR));
    rig.send(Event::Frame { time: 1.0 });
    assert_eq!(rig.pad.fade.value, 1.0);
    rig.pad.close(&mut rig.host);
    rig.send(Event::Frame { time: 1.1 });
    assert!(!rig.host.surface("launchpad").unwrap().1.visible);
}

#[test]
fn the_caret_blinks_on_a_timer_only_while_focused() {
    let mut rig = Rig::new(&["a"], Shelf::default());
    rig.open();
    let timers = rig.host.take_timers();
    assert_eq!(timers.len(), 1);
    rig.send(Event::Timer(timers[0]));
    assert!(!rig.pad.caret_on);
    assert!(!rig.host.take_frame_request(), "blinking draws no frames");
    rig.focus(false);
    assert!(rig.host.timers.is_empty());
}

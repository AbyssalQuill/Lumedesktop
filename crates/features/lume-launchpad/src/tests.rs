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
        item: Some(23),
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

fn games(paths: &[&str]) -> Shelf {
    Shelf {
        collections: vec![Collection {
            id: "g".into(),
            title: "游戏".into(),
            paths: paths.iter().map(|n| desk(n)).collect(),
        }],
        ..Shelf::default()
    }
}

/// The labels of the menu shown last, flattened.
fn menu_labels(host: &HeadlessHost) -> Vec<String> {
    fn walk(items: &[lume_platform::MenuItem], out: &mut Vec<String>) {
        for item in items {
            match item {
                lume_platform::MenuItem::Action { label, .. } => out.push(label.clone()),
                lume_platform::MenuItem::Submenu { label, items } => {
                    out.push(label.clone());
                    walk(items, out);
                }
                lume_platform::MenuItem::Separator => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(&host.menus.last().unwrap().menu.items, &mut out);
    out
}

#[test]
fn a_collection_opens_in_place_and_closes_back_into_its_tile() {
    let mut rig = Rig::new(&["x", "y"], games(&["a", "b"]));
    rig.open();
    assert_eq!(rig.names(), ["x", "y", "游戏"]);
    rig.typed("游");
    assert_eq!(rig.names(), ["游戏"]);
    let tile = rig.cell_center(0);
    rig.click(tile);
    assert!(rig.pad.in_view());
    assert_eq!(rig.names(), ["a", "b"]);
    assert!(rig.pad.field.is_empty(), "the collection starts unfiltered");
    rig.settle();
    let texts = rig.texts();
    assert!(texts.contains(&"游戏".to_owned()) && texts.contains(&"搜索当前收纳".to_owned()));
    // Its own 3 × 3 grid: clicking a member launches it.
    let first = rig.pad.collection_layout.cell(0).center();
    rig.click(first);
    assert_eq!(rig.host.apps.calls, [AppCall::Launch(desk("a"), vec![])]);

    let mut rig = Rig::new(&["x"], games(&["a"]));
    rig.open();
    let tile = rig.cell_center(1);
    rig.click(tile);
    rig.settle();
    rig.key(Key::Escape);
    assert!(!rig.pad.in_view() && rig.pad.is_open());
    assert_eq!(rig.names(), ["x", "游戏"]);
    rig.settle();
    assert!(rig.pad.view.is_none(), "the view is gone once it shrank");
}

#[test]
fn the_back_button_and_the_dim_space_leave_the_collection() {
    let mut rig = Rig::new(&[], games(&["a"]));
    rig.open();
    let tile = rig.cell_center(0);
    rig.click(tile);
    rig.settle();
    let back = rig.pad.collection_layout.back.center();
    rig.click(back);
    assert!(!rig.pad.in_view());
    rig.settle();
    let tile = rig.cell_center(0);
    rig.click(tile);
    rig.settle();
    rig.click(Point::new(30.0, 300.0));
    assert!(!rig.pad.in_view());
}

#[test]
fn dragging_out_of_a_collection_takes_the_item_out() {
    let mut rig = Rig::new(&[], games(&["a", "b"]));
    rig.open();
    let tile = rig.cell_center(0);
    rig.click(tile);
    rig.settle();
    let from = rig.pad.collection_layout.cell(0).center();
    rig.pointer(from, PointerEvent::Down(Button::Primary));
    rig.pointer(Point::new(from.x + 10.0, from.y), PointerEvent::Move);
    let outside = Point::new(40.0, 300.0);
    rig.pointer(outside, PointerEvent::Move);
    rig.pointer(outside, PointerEvent::Up(Button::Primary));
    assert_eq!(rig.pad.shelf().collections[0].paths, [desk("b")]);
    assert!(!rig.pad.in_view());
    assert_eq!(rig.names(), ["a", "游戏"], "back in the grid");
}

#[test]
fn item_menus_pin_reveal_and_take_out() {
    let mut rig = Rig::new(&["a"], Shelf::default());
    rig.pad.set_config(
        &mut rig.host,
        LaunchpadConfig {
            pinned: vec![desk("a")],
            ..LaunchpadConfig::default()
        },
        Shelf::default(),
    );
    rig.open();
    let at = rig.cell_center(0);
    rig.pointer(at, PointerEvent::Down(Button::Secondary));
    assert_eq!(
        menu_labels(&rig.host),
        ["移除图标", "打开所在位置", "从启动台移除"]
    );
    rig.send(Event::Menu {
        token: rig.host.menus[0].token,
        item: Some(21),
    });
    assert_eq!(
        rig.pad.take_requests(),
        [LaunchpadRequest::Unpin(desk("a"))]
    );
    rig.pointer(at, PointerEvent::Down(Button::Secondary));
    rig.send(Event::Menu {
        token: rig.host.menus[1].token,
        item: Some(22),
    });
    assert_eq!(rig.host.apps.calls, [AppCall::Reveal(desk("a"))]);
    assert!(
        !rig.pad.is_open(),
        "showing it in Explorer closes the launchpad"
    );
}

#[test]
fn collection_tiles_rename_dock_and_delete() {
    let mut rig = Rig::new(&["x"], games(&["a"]));
    rig.open();
    let tile = rig.cell_center(1);
    rig.pointer(tile, PointerEvent::Down(Button::Secondary));
    assert_eq!(
        menu_labels(&rig.host),
        ["添加到 Dock", "重命名", "删除收纳"]
    );
    let token = rig.host.menus[0].token;
    rig.send(Event::Menu {
        token,
        item: Some(44),
    });
    assert_eq!(
        rig.pad.take_requests(),
        [LaunchpadRequest::DockCollection {
            id: "g".into(),
            on: true
        }]
    );
    // Rename at the tile's label: typing replaces the selected title.
    rig.pointer(tile, PointerEvent::Down(Button::Secondary));
    rig.send(Event::Menu {
        token,
        item: Some(40),
    });
    rig.typed("工具");
    assert!(rig.texts().contains(&"工具".to_owned()));
    assert_eq!(
        rig.names(),
        ["x", "游戏"],
        "typing does not search meanwhile"
    );
    rig.key(Key::Enter);
    assert_eq!(rig.pad.shelf().collections[0].title, "工具");
    assert_eq!(rig.pad.take_requests(), [LaunchpadRequest::ShelfChanged]);
    // Delete: the member comes back to the grid.
    rig.pointer(tile, PointerEvent::Down(Button::Secondary));
    rig.send(Event::Menu {
        token,
        item: Some(41),
    });
    assert!(rig.pad.shelf().collections.is_empty());
    assert_eq!(rig.names(), ["a", "x"]);
    assert_eq!(
        rig.pad.take_requests(),
        [
            LaunchpadRequest::ShelfChanged,
            LaunchpadRequest::CollectionDeleted {
                id: "g".into(),
                members: vec![desk("a")]
            }
        ]
    );
}

#[test]
fn the_add_button_adds_files_or_a_new_collection() {
    let mut rig = Rig::new(&["x"], Shelf::default());
    rig.open();
    let add = rig.pad.layout.add.center();
    rig.click(add);
    assert_eq!(
        menu_labels(&rig.host),
        ["添加文件…", "文件…", "文件夹…", "新建收纳"]
    );
    let token = rig.host.menus[0].token;
    rig.send(Event::Menu {
        token,
        item: Some(31),
    });
    let (folders, title, pick) = rig.host.pickers[0].clone();
    assert!(folders && title == "添加文件夹到启动台");
    rig.focus(false);
    assert!(
        rig.pad.is_open(),
        "the dialog takes the focus without closing"
    );
    rig.send(Event::Picked {
        token: pick,
        paths: vec!["D:\\Projects".into()],
    });
    assert_eq!(rig.pad.shelf().added, [PathBuf::from("D:\\Projects")]);

    rig.click(add);
    rig.send(Event::Menu {
        token,
        item: Some(46),
    });
    assert_eq!(rig.names()[0], "新建收纳", "first in the grid");
    rig.typed("学习");
    rig.key(Key::Enter);
    assert_eq!(rig.pad.shelf().collections[0].title, "学习");
}

#[test]
fn collection_tiles_keep_their_slots_while_an_item_is_dragged() {
    let mut rig = Rig::new(&["a", "b", "c"], games(&[]));
    rig.open();
    assert_eq!(rig.names(), ["a", "b", "c", "游戏"]);
    // Pin the tile in the middle by arranging it there first.
    rig.pad.shelf.order = vec!["collection:g".into()];
    rig.pad.refresh(&mut rig.host);
    assert_eq!(rig.names(), ["游戏", "a", "b", "c"]);
    let from = rig.cell_center(3);
    let to = rig.cell_center(0);
    rig.pointer(from, PointerEvent::Down(Button::Primary));
    rig.pointer(Point::new(from.x - 20.0, from.y), PointerEvent::Move);
    rig.pointer(Point::new(to.x, to.y + 60.0), PointerEvent::Move);
    assert_eq!(rig.names()[0], "游戏", "the tile stays put");
}

#[test]
fn the_dock_popup_shows_one_collection_by_its_item() {
    let mut host = HeadlessHost::new();
    let mut pad = Launchpad::popup(LaunchpadConfig::default(), games(&["a", "b"]));
    let item = Rect::new(900.0, 960.0, 56.0, 62.0);
    let anchor = Anchor {
        dock: Some(item),
        ..ANCHOR
    };
    pad.toggle_collection(&mut host, anchor, "g");
    let (surface, s) = host.surface("collection-popup").unwrap();
    assert_eq!(
        s.spec.bounds,
        Rect::new(733.0, 544.0, 390.0, 400.0).outset(MARGIN)
    );
    pad.event(
        &mut host,
        &Event::Focus {
            surface,
            focused: true,
        },
    );
    let mut t = 0.0;
    while host.take_frame_request() {
        t += 1.0 / 60.0;
        pad.event(&mut host, &Event::Frame { time: t });
    }
    let names: Vec<String> = pad
        .page_items()
        .into_iter()
        .map(|(_, i)| pad.entry(i).name.clone())
        .collect();
    assert_eq!(names, ["a", "b"]);
    assert_eq!(host.text_input, None, "no search, so no IME");
    // Typing does nothing; the item menu puts an item back on the dock.
    pad.event(
        &mut host,
        &Event::Text {
            surface,
            text: "x".into(),
        },
    );
    let at = pad.layout.cell(1).center();
    let position = Point::new(at.x + MARGIN, at.y + MARGIN);
    pad.event(
        &mut host,
        &Event::Pointer {
            surface,
            position,
            event: PointerEvent::Down(Button::Secondary),
            modifiers: Modifiers::default(),
        },
    );
    let token = host.menus[0].token;
    pad.event(
        &mut host,
        &Event::Menu {
            token,
            item: Some(20),
        },
    );
    assert_eq!(pad.shelf().collections[0].paths, [desk("a")]);
    assert_eq!(
        pad.take_requests(),
        [
            LaunchpadRequest::Pin {
                path: desk("b"),
                first: true
            },
            LaunchpadRequest::ShelfChanged
        ]
    );
    // The same item again closes it.
    pad.toggle_collection(&mut host, anchor, "g");
    assert!(!pad.is_open());
}

#[test]
fn renaming_from_the_dock_edits_the_popup_title() {
    let mut host = HeadlessHost::new();
    let mut pad = Launchpad::popup(LaunchpadConfig::default(), games(&["a"]));
    let anchor = Anchor {
        dock: Some(Rect::new(900.0, 960.0, 56.0, 62.0)),
        ..ANCHOR
    };
    pad.rename_in_popup(&mut host, anchor, "g");
    let surface = host.surface("collection-popup").unwrap().0;
    assert!(pad.is_open() && host.text_input.is_some());
    pad.event(
        &mut host,
        &Event::Text {
            surface,
            text: "常用".into(),
        },
    );
    pad.event(
        &mut host,
        &Event::Key {
            surface,
            key: Key::Enter,
            modifiers: Modifiers::default(),
        },
    );
    assert_eq!(pad.shelf().collections[0].title, "常用");
}

#[test]
fn items_dragged_past_the_panel_leave_as_a_system_drag() {
    let mut rig = Rig::new(&["a", "b"], games(&["c", "d"]));
    rig.open();
    // A collection tile has no path, so it stays inside (the original
    // handed its made-up key to the shell).
    let tile = rig.cell_center(2);
    rig.pointer(tile, PointerEvent::Down(Button::Primary));
    rig.pointer(Point::new(tile.x + 20.0, tile.y), PointerEvent::Move);
    rig.pointer(Point::new(tile.x, 700.0), PointerEvent::Move);
    assert!(rig.host.drags.is_empty());
    assert!(rig.pad.is_open());
    rig.pointer(tile, PointerEvent::Up(Button::Primary));
    rig.settle();
    // An item leaves in any direction, here up, and the launchpad closes so
    // the dock or the desktop under it can take it.
    let from = rig.cell_center(0);
    rig.pointer(from, PointerEvent::Down(Button::Primary));
    rig.pointer(Point::new(from.x + 20.0, from.y), PointerEvent::Move);
    rig.pointer(Point::new(from.x, -30.0), PointerEvent::Move);
    assert_eq!(
        rig.host.drags,
        [(vec![desk("a")], crate::input::DRAG_TOKEN)]
    );
    assert!(!rig.pad.is_open());
    assert!(rig.pad.drag.is_none());
    rig.send(Event::DraggedOut {
        token: crate::input::DRAG_TOKEN,
        dropped: true,
    });
    assert!(rig.pad.take_requests().is_empty(), "the grid keeps it");
}

#[test]
fn an_item_dropped_elsewhere_leaves_its_collection() {
    let mut rig = Rig::new(&[], games(&["a", "b"]));
    let out = |rig: &mut Rig| {
        rig.open();
        rig.click(rig.cell_center(0));
        rig.settle();
        let from = rig.pad.collection_layout.cell(0).center();
        rig.pointer(from, PointerEvent::Down(Button::Primary));
        rig.pointer(Point::new(from.x + 10.0, from.y), PointerEvent::Move);
        rig.pointer(Point::new(from.x, 900.0), PointerEvent::Move);
        assert!(!rig.pad.is_open());
    };
    // Nothing took it: it stays.
    out(&mut rig);
    rig.send(Event::DraggedOut {
        token: crate::input::DRAG_TOKEN,
        dropped: false,
    });
    assert_eq!(rig.pad.shelf().collections[0].paths, [desk("a"), desk("b")]);
    assert!(rig.pad.take_requests().is_empty());
    // Taken: it is out of the collection, as when let go off its grid.
    out(&mut rig);
    rig.send(Event::DraggedOut {
        token: crate::input::DRAG_TOKEN,
        dropped: true,
    });
    assert_eq!(rig.pad.shelf().collections[0].paths, [desk("b")]);
    assert_eq!(rig.pad.take_requests(), [LaunchpadRequest::ShelfChanged]);
}

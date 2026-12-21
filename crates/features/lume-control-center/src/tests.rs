use lume_geometry::{Edge, Point, Rect};
use lume_platform::headless::HeadlessHost;
use lume_platform::{
    Button, Choice, Device, Event, Key, Modifiers, Network, PointerEvent, SettingsPage, Switch,
    SystemChange, SystemDetail, SystemState,
};
use lume_scene::Op;

use crate::{Anchor, ControlCenter, ControlCenterConfig, MARGIN};

const ANCHOR: Anchor = Anchor {
    work_area: Rect {
        origin: Point { x: 0.0, y: 0.0 },
        size: lume_geometry::Size {
            width: 1920.0,
            height: 1032.0,
        },
    },
    item: Rect {
        origin: Point {
            x: 1200.0,
            y: 960.0,
        },
        size: lume_geometry::Size {
            width: 56.0,
            height: 62.0,
        },
    },
    edge: Edge::Bottom,
};

fn on() -> Switch {
    Switch {
        available: true,
        on: true,
    }
}

fn computer() -> SystemState {
    SystemState {
        wifi: on(),
        wifi_adapter: true,
        ssid: Some("Home".into()),
        bluetooth: Switch {
            available: true,
            on: false,
        },
        hotspot: Switch {
            available: true,
            on: false,
        },
        airplane: Switch {
            available: true,
            on: false,
        },
        audio: true,
        volume: 40,
        output: "spk".into(),
        outputs: vec![
            Choice {
                id: "spk".into(),
                name: "扬声器".into(),
            },
            Choice {
                id: "hp".into(),
                name: "耳机".into(),
            },
        ],
        brightness: true,
        level: 70,
        display: "d1".into(),
        displays: vec![Choice {
            id: "d1".into(),
            name: "内置显示器".into(),
        }],
        battery: Some((86, false)),
        networks: Some(vec![
            Network {
                ssid: "Home".into(),
                signal: 90,
                secured: true,
                known: true,
                connected: true,
            },
            Network {
                ssid: "Cafe".into(),
                signal: 40,
                secured: true,
                known: false,
                connected: false,
            },
        ]),
        devices: Some(vec![Device {
            id: "kb".into(),
            name: "键盘".into(),
            connected: true,
        }]),
        ..SystemState::default()
    }
}

struct Rig {
    host: HeadlessHost,
    cc: ControlCenter,
    time: f64,
}

impl Rig {
    fn new() -> Self {
        let mut host = HeadlessHost::new();
        host.system.state = computer();
        let mut cc = ControlCenter::new(ControlCenterConfig::default());
        cc.toggle(&mut host, ANCHOR);
        let mut rig = Self {
            host,
            cc,
            time: 0.0,
        };
        rig.focus(true);
        rig.settle();
        rig
    }

    fn surface(&self) -> lume_platform::SurfaceId {
        self.host.surface("control-center").unwrap().0
    }

    #[allow(clippy::needless_pass_by_value)]
    fn send(&mut self, e: Event) {
        self.cc.event(&mut self.host, &e);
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

    fn texts(&self) -> Vec<String> {
        self.cc
            .scene()
            .ops()
            .iter()
            .filter_map(|op| match op {
                Op::Text { text, style, .. } if style.color.a > 200 || style.color.a > 0 => {
                    Some(text.clone())
                }
                _ => None,
            })
            .collect()
    }

    fn has(&self, text: &str) -> bool {
        self.texts().iter().any(|t| t == text)
    }
}

#[test]
fn opens_beside_the_dock_item_and_reads_while_open() {
    let rig = Rig::new();
    let (_, s) = rig.host.surface("control-center").unwrap();
    // 372 × 380, centred on the item, 12 DIPs above it.
    assert_eq!(
        s.spec.bounds,
        Rect::new(1042.0, 568.0, 372.0, 380.0).outset(MARGIN)
    );
    assert!(s.visible);
    assert_eq!(rig.host.system.watching, Some(SystemDetail::None));
    for text in [
        "控制中心",
        "Home",
        "86%",
        "Wi-Fi",
        "蓝牙",
        "已关闭",
        "40%",
        "70%",
        "扬声器",
    ] {
        assert!(rig.has(text), "{text}: {:?}", rig.texts());
    }
}

#[test]
fn the_dock_item_toggles_it_even_after_focus_loss() {
    let mut rig = Rig::new();
    // Clicking the dock item takes the focus first, then toggles: one
    // close, not a reopen (#135).
    rig.focus(false);
    assert!(!rig.cc.is_open());
    rig.cc.toggle(&mut rig.host, ANCHOR);
    assert!(!rig.cc.is_open(), "the same click");
    rig.cc.toggle(&mut rig.host, ANCHOR);
    assert!(rig.cc.is_open());
    rig.cc.toggle(&mut rig.host, ANCHOR);
    assert!(!rig.cc.is_open());
    assert_eq!(
        rig.host.system.watching, None,
        "nothing is read while closed"
    );
}

#[test]
fn tiles_switch_and_hold_until_windows_agrees() {
    let mut rig = Rig::new();
    rig.click(Point::new(220.0, 90.0)); // Bluetooth
    assert_eq!(rig.host.system.changes, [SystemChange::Bluetooth(true)]);
    // The read still says off: the tile keeps showing on.
    rig.host.system.state.bluetooth.on = false;
    rig.send(Event::SystemChanged);
    assert!(rig.has("已开启"));
    // Airplane mode takes the radios with it.
    rig.click(Point::new(40.0, 170.0));
    rig.click(Point::new(220.0, 170.0));
    assert_eq!(
        &rig.host.system.changes[1..],
        [SystemChange::Hotspot(true), SystemChange::Airplane(true)]
    );
    let shown = rig.texts();
    assert!(
        shown.iter().filter(|t| *t == "已关闭").count() >= 2,
        "{shown:?}"
    );
}

#[test]
fn sliders_drag_step_and_mute() {
    let mut rig = Rig::new();
    let y = 226.0 + 20.0;
    rig.pointer(
        Point::new(64.0 + 225.0 * 0.5, y),
        PointerEvent::Down(Button::Primary),
    );
    rig.pointer(Point::new(64.0 + 225.0 * 0.8, y), PointerEvent::Move);
    rig.pointer(
        Point::new(64.0 + 225.0 * 0.8, y),
        PointerEvent::Up(Button::Primary),
    );
    assert_eq!(
        rig.host.system.changes,
        [SystemChange::Volume(50), SystemChange::Volume(80)]
    );
    assert!(rig.has("80%"));
    // Arrow keys step the focused slider; Home and End go to the ends.
    rig.key(Key::Right);
    rig.key(Key::End);
    assert_eq!(
        &rig.host.system.changes[2..],
        [SystemChange::Volume(81), SystemChange::Volume(100)]
    );
    rig.click(Point::new(36.0, 246.0));
    assert_eq!(
        rig.host.system.changes.last(),
        Some(&SystemChange::Mute(true))
    );
    // The wheel moves brightness two points a notch.
    rig.pointer(
        Point::new(150.0, 298.0),
        PointerEvent::Scroll { dx: 0.0, dy: 1.0 },
    );
    assert_eq!(
        rig.host.system.changes.last(),
        Some(&SystemChange::Brightness(72))
    );
}

#[test]
fn the_output_picker_lists_and_switches() {
    let mut rig = Rig::new();
    rig.click(Point::new(90.0, 347.0));
    assert!(rig.has("耳机"));
    // Two rows above the buttons: the second is the headphones.
    let y = 326.0 - 2.0 * 36.0 + 36.0 + 17.0;
    rig.click(Point::new(150.0, y));
    assert_eq!(rig.host.system.changes, [SystemChange::Output("hp".into())]);
    assert!(rig.has("耳机") && !rig.has("扬声器"));
}

#[test]
fn the_wifi_page_lists_connects_with_a_password_and_goes_back() {
    let mut rig = Rig::new();
    rig.click(Point::new(16.0 + 145.0, 96.0));
    assert_eq!(rig.host.system.watching, Some(SystemDetail::Networks));
    assert!(rig.has("Cafe") && rig.has("断开"));
    // The second row's Connect needs a password.
    rig.click(Point::new(300.0, 54.0 + 48.0 + 22.0));
    assert!(rig.has("输入网络安全密钥"));
    let surface = rig.surface();
    rig.send(Event::Text {
        surface,
        text: "secret-pass".into(),
    });
    assert!(rig.has(&"•".repeat(11)), "never the password itself");
    assert!(!rig.texts().iter().any(|t| t.contains("secret")));
    rig.key(Key::Enter);
    assert_eq!(
        rig.host.system.changes,
        [SystemChange::Connect {
            ssid: "Cafe".into(),
            password: Some("secret-pass".into()),
        }]
    );
    rig.key(Key::Escape);
    assert_eq!(rig.host.system.watching, Some(SystemDetail::None));
    assert!(rig.has("控制中心"));
    rig.key(Key::Escape);
    assert!(!rig.cc.is_open());
}

#[test]
fn right_click_and_the_gear_open_windows_settings() {
    let mut rig = Rig::new();
    rig.pointer(
        Point::new(40.0, 90.0),
        PointerEvent::Down(Button::Secondary),
    );
    assert_eq!(rig.host.system.opened, [SettingsPage::Wifi]);
    assert!(!rig.cc.is_open(), "the settings window takes over");
    rig.cc.toggle(&mut rig.host, ANCHOR);
    rig.click(Point::new(339.0, 32.0));
    assert_eq!(
        rig.host.system.opened,
        [SettingsPage::Wifi, SettingsPage::Home]
    );
}

#[test]
fn a_computer_without_radios_says_so() {
    let mut host = HeadlessHost::new();
    host.system.state = SystemState {
        audio: true,
        volume: 30,
        ..SystemState::default()
    };
    let mut cc = ControlCenter::new(ControlCenterConfig::default());
    cc.toggle(&mut host, ANCHOR);
    let texts: Vec<String> = cc
        .scene()
        .ops()
        .iter()
        .filter_map(|op| match op {
            Op::Text { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert!(texts.iter().any(|t| t == "不可用"));
    assert!(texts.iter().any(|t| t == "当前显示器不支持调节亮度"));
    // A switch it doesn't have does nothing.
    let surface = host.surface("control-center").unwrap().0;
    for event in [
        PointerEvent::Down(Button::Primary),
        PointerEvent::Up(Button::Primary),
    ] {
        cc.event(
            &mut host,
            &Event::Pointer {
                surface,
                position: Point::new(40.0 + MARGIN, 90.0 + MARGIN),
                event,
                modifiers: Modifiers::default(),
            },
        );
    }
    assert!(host.system.changes.is_empty());
}

//! Lume's own light-mode notification-area popup panel.
//!
//! Opens cleanly above the dock's tray icon with generous spacing (never
//! covering the "系统托盘" hover pill), lists tray-resident background apps
//! with high-res icons for instant one-click wake-up, and keeps a button to
//! open Windows' native overflow flyout for system-only tray menus.

use std::path::PathBuf;

use lume_geometry::{Edge, Point, Rect, Size, Vector, popup_origin, space_beside};
use lume_platform::{
    Button, Event, Host, Key, Layer, PointerEvent, ShellCommand, Side, SurfaceId, SurfaceSpec,
    TrayApp,
};
use lume_scene::{Align, Color, Op, Scene, TextStyle};

const WIDTH: f32 = 328.0;
const HEADER_H: f32 = 44.0;
const CELL_W: f32 = 74.0;
const CELL_H: f32 = 74.0;
const COLS: usize = 4;
const PAD: f32 = 12.0;
const GAP: f32 = 4.0;
const DOCK_GAP: f32 = 34.0;
const RADIUS: f32 = 18.0;

const PANEL_BG: Color = Color::rgba(0xf6, 0xf8, 0xfc, 246);
const PANEL_BORDER: Color = Color::rgba(0x16, 0x1d, 0x2a, 24);
const CARD_BG: Color = Color::rgba(0xff, 0xff, 0xff, 245);
const CARD_HOVER: Color = Color::rgb(0xff, 0xff, 0xff);
const CARD_BORDER: Color = Color::rgba(0x16, 0x1d, 0x2a, 18);
const CHIP_BG: Color = Color::rgba(0xe9, 0xee, 0xf6, 240);
const INK: Color = Color::rgb(0x16, 0x1c, 0x26);
const INK_SUB: Color = Color::rgb(0x5c, 0x67, 0x78);
const ACCENT: Color = Color::rgb(0x00, 0x7a, 0xff);

#[derive(Debug, Clone, PartialEq, Eq)]
enum HitAction {
    Refresh,
    NativeOverflow,
    App(PathBuf),
}

#[derive(Debug)]
pub struct TrayPopup {
    surface: Option<SurfaceId>,
    anchor: Rect,
    toward: Side,
    apps: Vec<TrayApp>,
    size: Size,
    hits: Vec<(Rect, HitAction)>,
    hover: Option<usize>,
    pressed: Option<usize>,
}

impl Default for TrayPopup {
    fn default() -> Self {
        Self {
            surface: None,
            anchor: Rect::ZERO,
            toward: Side::Above,
            apps: Vec::new(),
            size: Size::ZERO,
            hits: Vec::new(),
            hover: None,
            pressed: None,
        }
    }
}

impl TrayPopup {
    pub fn is_open(&self) -> bool {
        self.surface.is_some()
    }

    pub fn toggle(&mut self, host: &mut dyn Host, work_area: Rect, anchor: Rect, toward: Side) {
        if self.surface.is_some() {
            self.close(host);
            return;
        }
        self.anchor = anchor;
        self.toward = toward;
        self.apps = host.tray_apps();
        self.hover = None;
        self.pressed = None;
        let size = self.compute_size();
        self.size = size;
        let edge = match toward {
            Side::Above => Edge::Bottom,
            Side::Below => Edge::Top,
            Side::Left => Edge::Right,
            Side::Right => Edge::Left,
        };
        let space = space_beside(work_area, anchor, edge, DOCK_GAP);
        let origin = popup_origin(space, anchor, edge, size);
        let bounds = Rect::new(origin.x, origin.y, size.width, size.height);
        let Ok(surface) = host.create_surface(SurfaceSpec {
            name: "tray-popup",
            layer: Layer::Overlay,
            bounds,
            input: true,
            accepts_drops: false,
            keyboard: true,
        }) else {
            return;
        };
        self.surface = Some(surface);
        host.set_visible(surface, true);
        host.focus(surface);
        host.watch_outside_clicks(true);
        self.draw(host);
    }

    pub fn close(&mut self, host: &mut dyn Host) {
        if let Some(s) = self.surface.take() {
            host.destroy_surface(s);
            host.watch_outside_clicks(false);
        }
        self.hits.clear();
        self.hover = None;
        self.pressed = None;
    }

    fn compute_size(&self) -> Size {
        let rows = if self.apps.is_empty() {
            1
        } else {
            self.apps.len().div_ceil(COLS).min(4)
        };
        let body = if self.apps.is_empty() {
            78.0
        } else {
            rows as f32 * CELL_H + rows.saturating_sub(1) as f32 * GAP + PAD
        };
        Size::new(WIDTH, HEADER_H + body + PAD)
    }

    fn draw(&mut self, host: &mut dyn Host) {
        let Some(surface) = self.surface else { return };
        let size = self.size;
        let mut scene = Scene::new(size);
        let mut hits = Vec::new();
        let frame = Rect::new(0.0, 0.0, size.width, size.height);

        scene.push(Op::Shadow {
            rect: frame,
            radius: RADIUS,
            blur: 18.0,
            offset: Vector::new(0.0, 6.0),
            color: Color::BLACK.with_alpha(0.14),
        });
        scene.push(Op::RoundedRect {
            rect: frame,
            radius: RADIUS,
            fill: PANEL_BG,
        });
        scene.push(Op::Stroke {
            rect: frame.outset(-0.5),
            radius: RADIUS - 0.5,
            width: 1.0,
            color: PANEL_BORDER,
            dashed: false,
        });

        // Header
        scene.push(Op::Text {
            rect: Rect::new(16.0, 10.0, 110.0, 26.0),
            text: "系统托盘".into(),
            style: TextStyle {
                size: 14.0,
                weight: 600,
                color: INK,
                align: Align::Start,
                ..TextStyle::default()
            },
        });
        let refresh_rect = Rect::new(WIDTH - 146.0, 10.0, 48.0, 24.0);
        let refresh_idx = hits.len();
        hits.push((refresh_rect, HitAction::Refresh));
        draw_chip(
            &mut scene,
            refresh_rect,
            "刷新",
            self.hover == Some(refresh_idx),
            false,
        );

        let native_rect = Rect::new(WIDTH - 92.0, 10.0, 78.0, 24.0);
        let native_idx = hits.len();
        hits.push((native_rect, HitAction::NativeOverflow));
        draw_chip(
            &mut scene,
            native_rect,
            "系统托盘 ↗",
            self.hover == Some(native_idx),
            true,
        );

        // Divider
        scene.push(Op::Line {
            from: Point::new(14.0, HEADER_H),
            to: Point::new(WIDTH - 14.0, HEADER_H),
            width: 1.0,
            color: CARD_BORDER,
            round: false,
        });

        if self.apps.is_empty() {
            scene.push(Op::Text {
                rect: Rect::new(16.0, HEADER_H + 14.0, WIDTH - 32.0, 24.0),
                text: "暂无隐藏在后台的应用".into(),
                style: TextStyle {
                    size: 13.0,
                    weight: 500,
                    color: INK_SUB,
                    align: Align::Center,
                    ..TextStyle::default()
                },
            });
            scene.push(Op::Text {
                rect: Rect::new(16.0, HEADER_H + 38.0, WIDTH - 32.0, 22.0),
                text: "点击右上角「系统托盘 ↗」可访问系统图标".into(),
                style: TextStyle {
                    size: 11.5,
                    weight: 400,
                    color: INK_SUB.with_alpha(0.8),
                    align: Align::Center,
                    ..TextStyle::default()
                },
            });
        } else {
            for (i, app) in self.apps.iter().take(COLS * 4).enumerate() {
                let col = i % COLS;
                let row = i / COLS;
                let x = PAD + col as f32 * (CELL_W + GAP);
                let y = HEADER_H + 10.0 + row as f32 * (CELL_H + GAP);
                let rect = Rect::new(x, y, CELL_W, CELL_H);
                let hit_idx = hits.len();
                hits.push((rect, HitAction::App(app.exe.clone())));
                let hovered = self.hover == Some(hit_idx);
                scene.push(Op::RoundedRect {
                    rect,
                    radius: 12.0,
                    fill: if hovered { CARD_HOVER } else { CARD_BG },
                });
                scene.push(Op::Stroke {
                    rect: rect.outset(-0.5),
                    radius: 11.5,
                    width: 1.0,
                    color: if hovered {
                        ACCENT.with_alpha(0.55)
                    } else {
                        CARD_BORDER
                    },
                    dashed: false,
                });
                let icon_rect = Rect::new(x + (CELL_W - 34.0) / 2.0, y + 10.0, 34.0, 34.0);
                if let Some(img) = host.apps().icon(&app.exe, 128) {
                    scene.push(Op::Image {
                        rect: icon_rect,
                        image: img,
                    });
                } else {
                    scene.push(Op::RoundedRect {
                        rect: icon_rect,
                        radius: 8.0,
                        fill: CHIP_BG,
                    });
                }
                scene.push(Op::Text {
                    rect: Rect::new(x + 4.0, y + 48.0, CELL_W - 8.0, 20.0),
                    text: app.name.clone(),
                    style: TextStyle {
                        size: 11.0,
                        weight: 500,
                        color: INK,
                        align: Align::Center,
                        ..TextStyle::default()
                    },
                });
            }
        }

        self.hits = hits;
        host.set_hit_region(surface, &[frame]);
        host.present(surface, &scene);
    }

    pub fn event(&mut self, host: &mut dyn Host, event: &Event) {
        let Some(surface) = self.surface else { return };
        match event {
            Event::OutsideClick | Event::MonitorsChanged => self.close(host),
            Event::Focus {
                surface: s,
                focused: false,
            } if *s == surface => self.close(host),
            Event::Key {
                surface: s,
                key: Key::Escape,
                ..
            } if *s == surface => self.close(host),
            Event::AppsChanged => self.draw(host),
            Event::Pointer {
                surface: s,
                position,
                event,
                ..
            } if *s == surface => {
                let hit = self.hits.iter().position(|(r, _)| r.contains(*position));
                match event {
                    PointerEvent::Move => {
                        if self.hover != hit {
                            self.hover = hit;
                            self.draw(host);
                        }
                    }
                    PointerEvent::Leave | PointerEvent::Cancel => {
                        self.pressed = None;
                        if self.hover.take().is_some() {
                            self.draw(host);
                        }
                    }
                    PointerEvent::Down(Button::Primary) => self.pressed = hit,
                    PointerEvent::Up(Button::Primary) => {
                        let p = self.pressed.take();
                        if let Some(i) = hit.filter(|&i| p == Some(i))
                            && let Some((_, action)) = self.hits.get(i).cloned()
                        {
                            match action {
                                HitAction::Refresh => {
                                    self.apps = host.tray_apps();
                                    self.draw(host);
                                }
                                HitAction::NativeOverflow => {
                                    let (anchor, toward) = (self.anchor, self.toward);
                                    self.close(host);
                                    host.shell(ShellCommand::TrayOverflow { anchor, toward });
                                }
                                HitAction::App(exe) => {
                                    self.close(host);
                                    host.activate_tray_app(&exe);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

fn draw_chip(scene: &mut Scene, rect: Rect, label: &str, hovered: bool, accent: bool) {
    let fill = if accent {
        if hovered {
            ACCENT
        } else {
            ACCENT.with_alpha(0.12)
        }
    } else if hovered {
        Color::WHITE
    } else {
        CHIP_BG
    };
    let fg = if accent {
        if hovered { Color::WHITE } else { ACCENT }
    } else {
        INK_SUB
    };
    scene.push(Op::RoundedRect {
        rect,
        radius: 8.0,
        fill,
    });
    scene.push(Op::Text {
        rect,
        text: label.into(),
        style: TextStyle {
            size: 11.5,
            weight: 500,
            color: fg,
            align: Align::Center,
            ..TextStyle::default()
        },
    });
}

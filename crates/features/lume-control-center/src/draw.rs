//! Light-mode Control Center UI (`Main`, `Details`, password sheet).
//!
//! Clean modern light aesthetic: soft translucent alabaster panel, crisp white
//! elevated cards, subtle borders, high-contrast charcoal typography and system
//! blue active tiles/sliders.

use lume_geometry::{Edge, Point, Rect, Vector};
use lume_icons::id;
use lume_platform::{Host, HotspotBlock, JoinStatus, SettingsPage, SystemState};
use lume_scene::{Align, Color, IconRef, Op, Scene, TextStyle};

use crate::control_center::{Action, ControlCenter, Hit, Level, MARGIN, Page, PickerKind, Tile};

/// Corner radius of the panel.
const RADIUS: f32 = 22.0;
/// How far the panel starts toward the dock, DIPs.
const RISE: f32 = 16.0;

// ---- Light palette ----------------------------------------------------------
const PANEL_BG: Color = Color::rgba(0xf4, 0xf6, 0xfa, 245);
const PANEL_BORDER: Color = Color::rgba(0x16, 0x1d, 0x2a, 24);
const CARD_BG: Color = Color::rgba(0xff, 0xff, 0xff, 246);
const CARD_MUTED: Color = Color::rgba(0xf0, 0xf3, 0xf8, 235);
const CARD_BORDER: Color = Color::rgba(0x16, 0x1d, 0x2a, 18);
const CHIP_BG: Color = Color::rgba(0xe7, 0xec, 0xf4, 240);
const TRACK_BG: Color = Color::rgb(0xe1, 0xe7, 0xf0);
const INK: Color = Color::rgb(0x16, 0x1c, 0x26);
const INK_SUB: Color = Color::rgb(0x5c, 0x67, 0x78);
const DEFAULT_ACCENT: Color = Color::rgb(0x00, 0x7a, 0xff);

fn rgb(c: u32) -> Color {
    Color::rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// Builds one frame's ops and hit areas.
struct Painter<'a> {
    scene: &'a mut Scene,
    hits: &'a mut Vec<Hit>,
    accent: Color,
}

impl Painter<'_> {
    fn text_color(
        &mut self,
        text: &str,
        rect: Rect,
        size: f32,
        color: Color,
        bold: bool,
        align: Align,
    ) {
        self.scene.push(Op::Text {
            rect,
            text: text.to_owned(),
            style: TextStyle {
                size,
                weight: if bold { 600 } else { 400 },
                color,
                align,
                ..TextStyle::default()
            },
        });
    }

    fn text(&mut self, text: &str, rect: Rect, size: f32, alpha: f32, bold: bool, align: Align) {
        let base = if alpha >= 0.85 { INK } else { INK_SUB };
        self.text_color(text, rect, size, base.with_alpha(alpha.clamp(0.35, 1.0)), bold, align);
    }

    fn card(&mut self, rect: Rect, radius: f32, enabled: bool) {
        self.scene.push(Op::RoundedRect {
            rect,
            radius,
            fill: if enabled { CARD_BG } else { CARD_MUTED },
        });
        self.scene.push(Op::Stroke {
            rect: rect.outset(-0.5),
            radius: (radius - 0.5).max(0.0),
            width: 1.0,
            color: CARD_BORDER,
            dashed: false,
        });
    }

    fn glyph_color(&mut self, icon: &'static str, at: Point, color: Color) {
        self.scene.push(Op::Icon {
            rect: Rect::new(at.x, at.y, 20.0, 20.0),
            icon: IconRef {
                id: icon,
                color,
                halo: None,
            },
        });
    }

    fn hit(&mut self, rect: Rect, action: Action, enabled: bool) {
        self.hits.push(Hit {
            rect,
            action,
            enabled,
        });
    }

    fn button(&mut self, rect: Rect, label: &str, action: Action, enabled: bool) {
        self.card(rect, 11.0, enabled);
        self.text(
            label,
            Rect::new(rect.x() + 8.0, rect.y(), rect.width() - 16.0, rect.height()),
            12.0,
            if enabled { 0.95 } else { 0.45 },
            false,
            Align::Center,
        );
        self.hit(rect, action, enabled);
    }
}

fn wifi_glyph(signal: u8) -> &'static str {
    match signal {
        75.. => id::WIFI,
        50.. => id::WIFI_3,
        25.. => id::WIFI_2,
        _ => id::WIFI_1,
    }
}

impl ControlCenter {
    pub(crate) fn draw(&mut self, host: &mut dyn Host, scene: &mut Scene) {
        let size = self.size;
        scene.clear(
            lume_geometry::Size::new(size.width + 2.0 * MARGIN, size.height + 2.0 * MARGIN),
            1.0,
        );
        let state = host.system().state().clone();
        let open = self.open.value;
        let s = 0.92 + 0.08 * open;
        let rise = RISE * (1.0 - open);
        let (fx, fy, dx, dy) = match self.edge {
            Edge::Bottom => (0.5, 1.0, 0.0, rise),
            Edge::Top => (0.5, 0.0, 0.0, -rise),
            Edge::Left => (0.0, 0.5, -rise, 0.0),
            Edge::Right => (1.0, 0.5, rise, 0.0),
        };
        let offset = Vector::new(
            MARGIN + size.width * (1.0 - s) * fx + dx,
            MARGIN + size.height * (1.0 - s) * fy + dy,
        );
        let fade = (open / 0.3).clamp(0.0, 1.0);
        let mut hits = Vec::new();
        scene.push(Op::PushOpacity(fade));
        {
            scene.push(Op::PushTransform { scale: s, offset });
            let frame = Rect::new(0.0, 0.0, size.width, size.height);
            scene.push(Op::Shadow {
                rect: frame,
                radius: RADIUS,
                blur: 22.0,
                offset: Vector::new(0.0, 6.0),
                color: Color::BLACK.with_alpha(0.16),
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
            let accent = if state.accent == 0 {
                DEFAULT_ACCENT
            } else {
                rgb(state.accent)
            };
            let mut p = Painter {
                scene,
                hits: &mut hits,
                accent,
            };
            match self.page {
                Page::Main => self.main(&mut p, &state),
                page => self.details(&mut p, &state, page),
            }
            if let Some(i) = self.focus.filter(|&i| i < p.hits.len()) {
                let r = p.hits[i].rect;
                p.scene.push(Op::Stroke {
                    rect: r.outset(1.0),
                    radius: 12.0,
                    width: 2.0,
                    color: p.accent,
                    dashed: false,
                });
            }
            if self.password.is_some() {
                self.password_sheet(host, &mut p);
            }
            p.scene.push(Op::PopTransform);
        }
        scene.push(Op::PopOpacity);
        self.hits = hits;
    }

    fn subtitle(&self, state: &SystemState, tile: Tile) -> String {
        if state.loading {
            return "正在读取…".into();
        }
        let available = available(state, tile);
        if tile == Tile::Wifi && available && self.switch_on(state, tile) {
            if let Some(ssid) = state.ssid.as_ref().filter(|s| !s.is_empty()) {
                return ssid.clone();
            }
        }
        if !available {
            return match tile {
                Tile::Wifi if state.wifi_adapter => "状态未知",
                Tile::Hotspot => match state.hotspot_block {
                    Some(HotspotBlock::NoNetwork) => "未连接网络",
                    Some(HotspotBlock::Policy) => "已被策略禁用",
                    Some(HotspotBlock::Hardware) => "网卡不支持",
                    None => "不可用",
                },
                _ => "不可用",
            }
            .into();
        }
        if self.switch_on(state, tile) {
            "已开启"
        } else {
            "已关闭"
        }
        .into()
    }

    fn tile(&self, p: &mut Painter<'_>, state: &SystemState, at: Point, tile: Tile) {
        let (title, glyph, detail) = match tile {
            Tile::Wifi => ("Wi-Fi", id::WIFI, Some(Page::Wifi)),
            Tile::Bluetooth => ("蓝牙", id::BLUETOOTH, Some(Page::Bluetooth)),
            Tile::Hotspot => ("移动热点", id::HOTSPOT, None),
            Tile::Airplane => ("飞行模式", id::AIRPLANE, None),
        };
        let ok = available(state, tile) && !state.loading;
        let on = ok && self.switch_on(state, tile);
        let alpha = if ok { 1.0 } else { 0.48 };
        let (x, y) = (at.x, at.y);
        let rect = Rect::new(x, y, 165.0, 72.0);
        if on {
            p.scene.push(Op::RoundedRect {
                rect,
                radius: 16.0,
                fill: p.accent,
            });
            p.scene.push(Op::Ellipse {
                rect: Rect::new(x + 12.0, y + 19.0, 34.0, 34.0),
                fill: Color::WHITE.with_alpha(0.22),
            });
            p.glyph_color(glyph, Point::new(x + 19.0, y + 26.0), Color::WHITE);
        } else {
            p.card(rect, 16.0, ok);
            p.scene.push(Op::Ellipse {
                rect: Rect::new(x + 12.0, y + 19.0, 34.0, 34.0),
                fill: CHIP_BG,
            });
            p.glyph_color(glyph, Point::new(x + 19.0, y + 26.0), INK.with_alpha(alpha));
        }
        let w = if detail.is_some() { 70.0 } else { 100.0 };
        let title_col = if on {
            Color::WHITE
        } else {
            INK.with_alpha(alpha)
        };
        let sub_col = if on {
            Color::WHITE.with_alpha(0.84)
        } else {
            INK_SUB.with_alpha(alpha)
        };
        p.text_color(
            title,
            Rect::new(x + 56.0, y + 14.0, w, 24.0),
            13.5,
            title_col,
            true,
            Align::Start,
        );
        let sub = self.subtitle(state, tile);
        p.text_color(
            &sub,
            Rect::new(x + 56.0, y + 40.0, w, 18.0),
            11.5,
            sub_col,
            false,
            Align::Start,
        );
        let toggle_w = if detail.is_some() { 127.0 } else { 165.0 };
        p.hit(Rect::new(x, y, toggle_w, 72.0), Action::Toggle(tile), ok);
        if let Some(page) = detail {
            p.scene.push(Op::Line {
                from: Point::new(x + 127.0, y + 12.0),
                to: Point::new(x + 127.0, y + 60.0),
                width: 1.0,
                color: if on {
                    Color::WHITE.with_alpha(0.24)
                } else {
                    CARD_BORDER
                },
                round: false,
            });
            p.glyph_color(
                id::CHEVRON_RIGHT,
                Point::new(x + 136.0, y + 26.0),
                if on {
                    Color::WHITE.with_alpha(0.92)
                } else {
                    INK_SUB
                },
            );
            p.hit(
                Rect::new(x + 127.0, y, 38.0, 72.0),
                Action::Open(page),
                true,
            );
        }
    }

    fn slider(&self, p: &mut Painter<'_>, state: &SystemState, y: f32, level: Level) {
        let available = !state.loading
            && match level {
                Level::Volume => state.audio,
                Level::Brightness => state.brightness,
            };
        p.card(Rect::new(16.0, y, 340.0, 42.0), 14.0, available);
        let muted = level == Level::Volume && self.muted(state);
        let glyph = match level {
            Level::Volume if muted => id::MUTED,
            Level::Volume => id::VOLUME,
            Level::Brightness => id::SUN,
        };
        p.glyph_color(
            glyph,
            Point::new(28.0, y + 11.0),
            if available {
                if muted { INK_SUB } else { INK }
            } else {
                INK_SUB.with_alpha(0.45)
            },
        );
        if !available {
            let note = match level {
                Level::Volume => "没有可用的音频输出",
                Level::Brightness => "当前显示器不支持调节亮度",
            };
            p.text_color(
                note,
                Rect::new(62.0, y, 280.0, 42.0),
                12.0,
                INK_SUB.with_alpha(0.65),
                false,
                Align::Start,
            );
            return;
        }
        let v = f32::from(self.level(state, level));
        let track = Rect::new(64.0, y + 17.0, 225.0, 8.0);
        p.scene.push(Op::RoundedRect {
            rect: track,
            radius: 4.0,
            fill: TRACK_BG,
        });
        let fill = if muted {
            INK_SUB.with_alpha(0.45)
        } else {
            p.accent
        };
        let filled = (225.0 * v / 100.0).max(8.0);
        p.scene.push(Op::RoundedRect {
            rect: Rect::new(64.0, y + 17.0, filled, 8.0),
            radius: 4.0,
            fill,
        });
        let knob = Rect::new(55.0 + 225.0 * v / 100.0, y + 12.0, 18.0, 18.0);
        p.scene.push(Op::Shadow {
            rect: knob,
            radius: 9.0,
            blur: 4.0,
            offset: Vector::new(0.0, 1.0),
            color: Color::BLACK.with_alpha(0.18),
        });
        p.scene.push(Op::Ellipse {
            rect: knob,
            fill: Color::WHITE,
        });
        p.scene.push(Op::Stroke {
            rect: knob,
            radius: 9.0,
            width: 1.0,
            color: Color::rgba(0x16, 0x1d, 0x2a, 28),
            dashed: false,
        });
        p.text_color(
            &format!("{}%", v as u8),
            Rect::new(300.0, y, 44.0, 42.0),
            12.0,
            INK_SUB,
            true,
            Align::End,
        );
        p.hit(
            Rect::new(55.0, y + 3.0, 243.0, 36.0),
            Action::Slider(level),
            true,
        );
        if level == Level::Volume {
            p.hit(Rect::new(20.0, y + 5.0, 32.0, 32.0), Action::Mute, true);
        }
    }

    fn main(&self, p: &mut Painter<'_>, state: &SystemState) {
        p.text_color(
            "控制中心",
            Rect::new(16.0, 15.0, 96.0, 32.0),
            15.5,
            INK,
            true,
            Align::Start,
        );
        // Settings gear chip.
        let gear_box = Rect::new(324.0, 16.0, 32.0, 30.0);
        p.card(gear_box, 10.0, true);
        p.glyph_color(id::GEAR, Point::new(330.0, 21.0), INK_SUB);
        p.hit(gear_box, Action::Settings(SettingsPage::Home), true);

        // Connection status chip.
        p.scene.push(Op::RoundedRect {
            rect: Rect::new(112.0, 17.0, 148.0, 28.0),
            radius: 14.0,
            fill: CHIP_BG,
        });
        let (glyph, network) = if self.settings_failed {
            (id::GEAR, "设置未能打开".to_owned())
        } else if state.wifi.on && state.ssid.as_ref().is_some_and(|s| !s.is_empty()) {
            (id::WIFI, state.ssid.clone().unwrap_or_default())
        } else if state.ethernet {
            (id::ETHERNET, "以太网".to_owned())
        } else if state.loading {
            (id::WIFI, String::new())
        } else {
            (id::OFFLINE, "未连接".to_owned())
        };
        p.scene.push(Op::Icon {
            rect: Rect::new(122.0, 23.0, 16.0, 16.0),
            icon: IconRef {
                id: glyph,
                color: INK_SUB,
                halo: None,
            },
        });
        p.text_color(
            &network,
            Rect::new(142.0, 16.0, 112.0, 30.0),
            11.5,
            INK_SUB,
            false,
            Align::Start,
        );
        if let Some((percent, charging)) = state.battery {
            let label = if charging {
                format!("{percent}% ⚡")
            } else {
                format!("{percent}%")
            };
            p.text_color(
                &label,
                Rect::new(264.0, 16.0, 56.0, 30.0),
                11.5,
                INK_SUB,
                true,
                Align::End,
            );
        }
        self.tile(p, state, Point::new(16.0, 58.0), Tile::Wifi);
        self.tile(p, state, Point::new(191.0, 58.0), Tile::Bluetooth);
        self.tile(p, state, Point::new(16.0, 140.0), Tile::Hotspot);
        self.tile(p, state, Point::new(191.0, 140.0), Tile::Airplane);
        self.slider(p, state, 224.0, Level::Volume);
        self.slider(p, state, 276.0, Level::Brightness);
        for (i, kind) in [PickerKind::Output, PickerKind::Display]
            .into_iter()
            .enumerate()
        {
            let (choices, current, fallback) = match kind {
                PickerKind::Output => (&state.outputs, &state.output, "音频输出"),
                PickerKind::Display => (&state.displays, &state.display, "显示器"),
            };
            let name = choices
                .iter()
                .find(|c| &c.id == current)
                .map_or(fallback, |c| c.name.as_str());
            p.button(
                Rect::new(16.0 + i as f32 * 175.0, 330.0, 165.0, 34.0),
                name,
                Action::Picker(kind),
                !choices.is_empty() && !state.loading,
            );
        }
        if let Some(kind) = self.picker {
            let (choices, current) = match kind {
                PickerKind::Output => (&state.outputs, &state.output),
                PickerKind::Display => (&state.displays, &state.display),
            };
            let count = choices.len().min(8);
            let first = self.picker_scroll.min(choices.len().saturating_sub(8));
            let y = 326.0 - count as f32 * 36.0;
            let pop = Rect::new(20.0, y - 4.0, 332.0, count as f32 * 36.0 + 8.0);
            p.scene.push(Op::Shadow {
                rect: pop,
                radius: 14.0,
                blur: 14.0,
                offset: Vector::new(0.0, 4.0),
                color: Color::BLACK.with_alpha(0.14),
            });
            p.scene.push(Op::RoundedRect {
                rect: pop,
                radius: 14.0,
                fill: Color::WHITE,
            });
            p.scene.push(Op::Stroke {
                rect: pop.outset(-0.5),
                radius: 13.5,
                width: 1.0,
                color: PANEL_BORDER,
                dashed: false,
            });
            for (row, choice) in choices.iter().skip(first).take(count).enumerate() {
                let rect = Rect::new(24.0, y + row as f32 * 36.0, 324.0, 34.0);
                let selected = &choice.id == current;
                p.scene.push(Op::RoundedRect {
                    rect,
                    radius: 10.0,
                    fill: if selected {
                        p.accent.with_alpha(0.12)
                    } else {
                        Color::TRANSPARENT
                    },
                });
                p.text_color(
                    &choice.name,
                    Rect::new(rect.x() + 34.0, rect.y(), rect.width() - 44.0, rect.height()),
                    12.5,
                    if selected { p.accent } else { INK },
                    selected,
                    Align::Start,
                );
                if selected {
                    p.glyph_color(id::CHECK, Point::new(32.0, rect.y() + 7.0), p.accent);
                }
                p.hit(rect, Action::Choose(kind, choice.id.clone()), true);
            }
        }
    }

    fn details(&self, p: &mut Painter<'_>, state: &SystemState, page: Page) {
        let wifi = page == Page::Wifi;
        let tile = if wifi { Tile::Wifi } else { Tile::Bluetooth };
        let back_box = Rect::new(16.0, 16.0, 32.0, 32.0);
        p.card(back_box, 10.0, true);
        p.glyph_color(id::BACK, Point::new(22.0, 22.0), INK);
        p.hit(back_box, Action::Open(Page::Main), true);
        p.text_color(
            if wifi { "Wi-Fi" } else { "蓝牙" },
            Rect::new(58.0, 16.0, 220.0, 32.0),
            16.0,
            INK,
            true,
            Align::Start,
        );
        let ok = available(state, tile);
        let on = ok && self.switch_on(state, tile);
        let present = wifi && !ok && state.wifi_adapter;
        let sw_rect = Rect::new(302.0, 19.0, 54.0, 26.0);
        if on {
            p.scene.push(Op::RoundedRect {
                rect: sw_rect,
                radius: 13.0,
                fill: p.accent,
            });
            p.text_color("开", sw_rect, 12.0, Color::WHITE, true, Align::Center);
            p.hit(sw_rect, Action::Toggle(tile), ok);
        } else {
            p.button(sw_rect, if ok { "关" } else { "—" }, Action::Toggle(tile), ok);
        }
        let footer = self.size.height - 44.0;
        let refresh = wifi || state.devices_incomplete;
        let more = if self.settings_failed {
            "设置未能打开，重试"
        } else if wifi {
            "更多 Wi-Fi 设置"
        } else {
            "更多蓝牙设置"
        };
        p.button(
            Rect::new(16.0, footer, if refresh { 248.0 } else { 340.0 }, 34.0),
            more,
            Action::Settings(if wifi {
                SettingsPage::Wifi
            } else {
                SettingsPage::Bluetooth
            }),
            true,
        );
        if refresh {
            p.button(
                Rect::new(270.0, footer, 86.0, 34.0),
                "刷新",
                if wifi {
                    Action::Scan
                } else {
                    Action::RescanDevices
                },
                ok || present,
            );
        }
        let message = if state.loading {
            Some("正在读取…")
        } else if !ok && !present {
            Some("当前不可用")
        } else if ok && !on {
            Some("已关闭")
        } else if wifi && state.networks.is_none() || !wifi && state.devices.is_none() {
            Some("正在读取…")
        } else if wifi && state.networks_denied {
            Some("无法读取网络，请检查 Windows 位置权限或在设置中查看")
        } else if wifi && state.networks_failed {
            Some("网络列表读取失败，请刷新或打开 Windows 设置")
        } else if !wifi
            && state.devices.as_ref().is_some_and(Vec::is_empty)
            && state.devices_incomplete
        {
            Some("设备列表读取失败，请刷新")
        } else if wifi && state.networks.as_ref().is_some_and(Vec::is_empty)
            || !wifi && state.devices.as_ref().is_some_and(Vec::is_empty)
        {
            Some("未找到设备或网络")
        } else {
            None
        };
        if let Some(m) = message {
            p.text_color(
                m,
                Rect::new(16.0, 56.0, 340.0, (footer - 56.0).max(20.0)),
                13.0,
                INK_SUB,
                false,
                Align::Center,
            );
            return;
        }
        let visible = (((footer - 56.0) / 48.0) as usize).max(1);
        let total = if wifi {
            state.networks.as_ref().map_or(0, Vec::len)
        } else {
            state.devices.as_ref().map_or(0, Vec::len)
        };
        let first = self.scroll.min(total.saturating_sub(visible));
        for row in 0..visible.min(total.saturating_sub(first)) {
            let y = 56.0 + row as f32 * 48.0;
            let i = first + row;
            if wifi {
                let n = &state.networks.as_ref().expect("listed")[i];
                p.card(Rect::new(16.0, y, 340.0, 44.0), 12.0, true);
                p.glyph_color(
                    wifi_glyph(n.signal),
                    Point::new(28.0, y + 12.0),
                    if n.connected { p.accent } else { INK_SUB },
                );
                p.text_color(
                    &n.ssid,
                    Rect::new(60.0, y + 3.0, 196.0, 20.0),
                    13.0,
                    INK,
                    true,
                    Align::Start,
                );
                let mut sub = if n.connected {
                    "已连接"
                } else if n.secured {
                    "安全"
                } else {
                    "开放"
                };
                if let Some((ssid, status)) = &state.join {
                    if ssid == &n.ssid {
                        sub = match status {
                            JoinStatus::Started => "正在连接…",
                            JoinStatus::Failed | JoinStatus::NeedsPassword => "连接失败，请重试",
                            JoinStatus::Unsupported => "请在 Windows 设置中连接",
                            JoinStatus::Connected => sub,
                        };
                    }
                }
                p.text_color(
                    sub,
                    Rect::new(60.0, y + 23.0, 202.0, 16.0),
                    11.5,
                    if n.connected { p.accent } else { INK_SUB },
                    false,
                    Align::Start,
                );
                let (label, action) = if n.connected {
                    ("断开", Action::Disconnect)
                } else {
                    ("连接", Action::Network(n.clone()))
                };
                p.button(Rect::new(270.0, y + 6.0, 76.0, 32.0), label, action, on);
            } else {
                let d = &state.devices.as_ref().expect("listed")[i];
                p.card(Rect::new(16.0, y, 340.0, 44.0), 12.0, true);
                p.glyph_color(
                    id::BLUETOOTH,
                    Point::new(28.0, y + 12.0),
                    if d.connected { p.accent } else { INK_SUB },
                );
                p.text_color(
                    &d.name,
                    Rect::new(60.0, y + 3.0, 196.0, 20.0),
                    13.0,
                    INK,
                    true,
                    Align::Start,
                );
                let sub = if d.connected {
                    "已连接"
                } else {
                    "已配对 · 未连接"
                };
                p.text_color(
                    sub,
                    Rect::new(60.0, y + 23.0, 202.0, 16.0),
                    11.5,
                    if d.connected { p.accent } else { INK_SUB },
                    false,
                    Align::Start,
                );
            }
        }
    }

    fn password_sheet(&self, host: &mut dyn Host, p: &mut Painter<'_>) {
        let Some(pw) = &self.password else { return };
        p.hits.clear();
        p.scene.push(Op::RoundedRect {
            rect: Rect::new(0.0, 0.0, self.size.width, self.size.height),
            radius: RADIUS,
            fill: Color::BLACK.with_alpha(0.22),
        });
        let x0 = (self.size.width - 332.0) / 2.0;
        let y0 = 90.0;
        let sheet = Rect::new(x0, y0, 332.0, 186.0);
        p.scene.push(Op::Shadow {
            rect: sheet,
            radius: 16.0,
            blur: 20.0,
            offset: Vector::new(0.0, 8.0),
            color: Color::BLACK.with_alpha(0.2),
        });
        p.scene.push(Op::RoundedRect {
            rect: sheet,
            radius: 16.0,
            fill: Color::WHITE,
        });
        p.scene.push(Op::Stroke {
            rect: sheet.outset(-0.5),
            radius: 15.5,
            width: 1.0,
            color: PANEL_BORDER,
            dashed: false,
        });
        p.text_color(
            &pw.ssid,
            Rect::new(x0 + 20.0, y0 + 14.0, 280.0, 24.0),
            16.0,
            INK,
            true,
            Align::Start,
        );
        p.text_color(
            "输入网络安全密钥",
            Rect::new(x0 + 20.0, y0 + 44.0, 280.0, 22.0),
            12.5,
            INK_SUB,
            false,
            Align::Start,
        );
        let field = Rect::new(x0 + 20.0, y0 + 78.0, 292.0, 32.0);
        p.scene.push(Op::RoundedRect {
            rect: field,
            radius: 9.0,
            fill: PANEL_BG,
        });
        p.scene.push(Op::Stroke {
            rect: field,
            radius: 9.0,
            width: 1.5,
            color: p.accent,
            dashed: false,
        });
        let count = pw.field.text().chars().count();
        let caret_chars = pw.field.text()[..pw.field.caret()].chars().count();
        let dots: String = "•".repeat(count);
        let before: String = "•".repeat(caret_chars);
        let caret_x = field.x() + 10.0 + host.measure_text(&before, 13.0);
        p.scene.push(Op::PushClip(field));
        p.text_color(
            &dots,
            Rect::new(field.x() + 10.0, field.y(), 400.0, field.height()),
            13.0,
            INK,
            false,
            Align::Start,
        );
        if self.focused {
            p.scene.push(Op::Line {
                from: Point::new(caret_x, field.y() + 8.0),
                to: Point::new(caret_x, field.bottom() - 8.0),
                width: 1.5,
                color: p.accent,
                round: false,
            });
        }
        p.scene.push(Op::PopClip);
        let cancel = Rect::new(x0 + 126.0, y0 + 130.0, 88.0, 34.0);
        let connect = Rect::new(x0 + 224.0, y0 + 130.0, 88.0, 34.0);
        p.button(cancel, "取消", Action::PasswordCancel, true);
        p.scene.push(Op::RoundedRect {
            rect: connect,
            radius: 10.0,
            fill: p.accent,
        });
        p.text_color("连接", connect, 12.5, Color::WHITE, true, Align::Center);
        p.hit(connect, Action::PasswordConnect, true);
    }
}

pub(crate) fn available(state: &SystemState, tile: Tile) -> bool {
    match tile {
        Tile::Wifi => state.wifi.available,
        Tile::Bluetooth => state.bluetooth.available,
        Tile::Hotspot => state.hotspot.available,
        Tile::Airplane => state.airplane.available,
    }
}

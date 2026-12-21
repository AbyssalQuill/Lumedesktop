//! Drawing (`platform/windows/dock/dock_window.cpp:830-950, 1295-1380`).
//!
//! Sizes, colors and timings are the original's. Two changes: the function
//! items (launchpad, control center, notification area, recycle bin) are
//! bare line glyphs from `lume-icons` instead of black PNG tiles, and those
//! glyphs, the separator and the running dot switch between light and dark
//! with the brightness behind the dock instead of always being white.

use std::f32::consts::PI;

use lume_geometry::{Edge, Point, Rect, Size};
use lume_icons::id as glyph;
use lume_motion::{Motion, smoothstep};
use lume_platform::Host;
use lume_scene::{Acrylic, Align, Color, IconRef, Material, Op, Optics, Scene, TextStyle, Toward};

use crate::dock::{Dock, DropTarget};
use crate::items::{Item, Kind};
use crate::metrics as m;
use crate::prefs::PlateMaterial;

const RECYCLE_FILL: Color = Color::rgb(0x10, 0x27, 0x33);
const RECYCLE_ACCENT: Color = Color::rgb(0x9e, 0xe5, 0xff);
const OPEN_FILL: Color = Color::rgb(0x10, 0x2a, 0x46);
const OPEN_ACCENT: Color = Color::rgb(0x6c, 0xb8, 0xff);
const LABEL_FILL: Color = Color::rgb(0x1c, 0x1c, 0x1e);
const OPEN_LABEL_FILL: Color = Color::rgb(0x16, 0x32, 0x4f);
const START_TILES: [[Color; 2]; 2] = [
    [Color::rgb(0x32, 0xb9, 0xf4), Color::rgb(0x16, 0x9d, 0xe8)],
    [Color::rgb(0x16, 0x8e, 0xe0), Color::rgb(0x08, 0x78, 0xd5)],
];
/// Dark-tone ink for light backdrops.
const INK: Color = Color::rgb(0x2c, 0x2c, 0x2e);
/// Function glyphs match the visual weight of full app icons.
const GLYPH: f32 = 0.76;

fn white(alpha: f32) -> Color {
    Color::WHITE.with_alpha(alpha)
}

fn alpha(c: Color, a: f32) -> Color {
    c.with_alpha(c.alpha() * a)
}

/// Colors that follow the backdrop: `tone` 0 on dark, 1 on light.
#[derive(Debug, Clone, Copy)]
struct Tone {
    glyph: Color,
    halo: Color,
    dot: Color,
    rule: Color,
}

impl Tone {
    fn at(t: f32) -> Self {
        Self {
            glyph: white(0.92).lerp(INK.with_alpha(0.9), t),
            halo: Color::BLACK
                .with_alpha(0.18)
                .lerp(Color::WHITE.with_alpha(0.35), t),
            dot: white(0.85).lerp(INK.with_alpha(0.8), t),
            rule: white(0.70).lerp(INK.with_alpha(0.45), t),
        }
    }
}

impl Dock {
    pub(crate) fn draw(&mut self, host: &mut dyn Host) {
        let mut s = std::mem::take(&mut self.scene);
        s.clear(self.frame.scene_size(), self.frame.zoom);
        let tone = Tone::at(self.tone.value());
        let f = self.frame;

        let (drop, count) = self.drop_state();
        let quiet = self.drag.is_none() && drop.is_none();
        let material = match self.prefs.material() {
            PlateMaterial::LiquidGlass => Material::LiquidGlass,
            PlateMaterial::Frosted => Material::Frosted,
            PlateMaterial::Acrylic => Material::Acrylic(Acrylic::default()),
            PlateMaterial::None => Material::None,
        };
        let radius = m::CORNER_RADIUS.min(m::BAR / 2.0);
        s.push(Op::Backdrop {
            rect: f.rect(self.plate_rect()),
            radius,
            material,
            optics: Optics::Dock,
        });

        let hovered = self
            .pointer
            .filter(|_| self.hover && quiet)
            .and_then(|p| self.hit(p));
        for n in 0..self.order.len() {
            let i = self.order[n];
            self.draw_item(&mut s, host, i, tone, drop, hovered == Some(i));
        }
        self.draw_recycle_in_flight(&mut s);

        let label = match drop {
            Some(DropTarget::OpenWith(i)) => {
                let name = &self.items[i].name;
                let text = if count > 1 {
                    format!("用 {name} 打开 ({count} 项)")
                } else {
                    format!("用 {name} 打开")
                };
                Some((i, text, alpha(OPEN_LABEL_FILL, 0.92)))
            }
            None if self.drag.is_none() && !self.preview_open() => {
                hovered.map(|i| (i, self.items[i].name.clone(), LABEL_FILL.with_alpha(0.72)))
            }
            _ => None,
        };
        if let Some((i, text, fill)) = label {
            self.draw_label(&mut s, host, i, &text, fill);
        }
        self.scene = s;
        self.draw_ghost(host, tone);
    }

    fn draw_item(
        &self,
        s: &mut Scene,
        host: &mut dyn Host,
        i: usize,
        tone: Tone,
        drop: Option<DropTarget>,
        hovered: bool,
    ) {
        let f = self.frame;
        let item = &self.items[i];
        if item.is_separator() {
            let x = self.icon_rect(i).x() + 0.5;
            s.push(Op::Line {
                from: f.point(Point::new(x, m::HEADROOM + 12.0)),
                to: f.point(Point::new(x, m::PLATE_BOTTOM - 12.0)),
                width: 2.0,
                color: tone.rule,
                round: false,
            });
            return;
        }
        if self.drag.is_some_and(|d| d.index == i) {
            return;
        }
        let mut r = self.icon_rect(i);
        let size = r.width();
        let reduced = self.motion_pref == Motion::Reduced;

        let dragged_over_bin = self.drag.is_some_and(|d| {
            item.recycle_bin
                && self.items[d.index].kind != Kind::Running
                && self.hit(d.at) == Some(i)
        });
        let bin_hover = drop == Some(DropTarget::Recycle(i)) || dragged_over_bin;
        let pulse = self
            .recycle
            .as_ref()
            .filter(|fx| item.recycle_bin && fx.bin == crate::prefs::path_key(&item.path))
            .and_then(|fx| fx.started)
            .filter(|t| !t.is_nan());
        if bin_hover || pulse.is_some() {
            let settle = pulse.map_or(0.0, |t| {
                ((self.now - t - m::RECYCLE_ABSORB) / m::RECYCLE_SETTLE).clamp(0.0, 1.0) as f32
            });
            let a = if bin_hover {
                1.0
            } else if reduced {
                0.9
            } else {
                1.0 - settle
            };
            let pad = 4.0
                + if pulse.is_some() && !reduced {
                    2.0 * settle
                } else {
                    0.0
                };
            let tile = f.rect(r.outset(pad));
            s.push(Op::RoundedRect {
                rect: tile,
                radius: 12.0,
                fill: RECYCLE_FILL.with_alpha(0.64 * a),
            });
            s.push(Op::Stroke {
                rect: tile,
                radius: 12.0,
                width: 1.6,
                color: RECYCLE_ACCENT.with_alpha(0.98 * a),
                dashed: true,
            });
            if pulse.is_some() && !reduced && settle > 0.0 {
                r = r.outset(-4.5 * (settle * 2.0 * PI).sin() * (1.0 - settle));
            }
        } else if drop == Some(DropTarget::OpenWith(i)) {
            let tile = f.rect(r.outset(4.0));
            s.push(Op::RoundedRect {
                rect: tile,
                radius: 13.0,
                fill: OPEN_FILL.with_alpha(0.68),
            });
            s.push(Op::Stroke {
                rect: tile,
                radius: 13.0,
                width: 1.8,
                color: OPEN_ACCENT.with_alpha(0.98),
                dashed: true,
            });
        }

        let collect_target = drop == Some(DropTarget::Collect(i))
            || self
                .drag
                .is_some_and(|d| item.kind == Kind::Collection && self.hit(d.at) == Some(i));
        self.draw_content(s, host, item, f.rect(r), tone, hovered, collect_target);

        if item.has_bitmap()
            && self.prefs.reflection
            && self.prefs.reflection_ratio > 0
            && self.prefs.reflection_transparency < 100
        {
            if let Some(image) = host.apps().icon(&item.path, self.icon_px()) {
                let mirror = f.rect(Rect::new(r.x(), m::BASELINE + 1.0, size, size));
                let toward = match f.edge {
                    Edge::Bottom => Toward::Down,
                    Edge::Top => Toward::Up,
                    Edge::Left => Toward::Left,
                    Edge::Right => Toward::Right,
                };
                let ratio = f32::from(self.prefs.reflection_ratio) / 100.0;
                s.with_opacity(
                    f32::from(100 - self.prefs.reflection_transparency) / 100.0,
                    |s| {
                        s.push(Op::Reflection {
                            rect: mirror,
                            image,
                            ratio,
                            toward,
                        });
                    },
                );
            }
        }
        if item.running {
            let dot = Rect::new(r.x() + size / 2.0 - 2.0, m::BASELINE + 6.0, 4.0, 4.0);
            s.push(Op::RoundedRect {
                rect: f.rect(dot),
                radius: 2.0,
                fill: tone.dot,
            });
        }
    }

    /// The icon itself inside `r` (scene units). Shared by the row and the
    /// drag ghost.
    #[allow(clippy::too_many_arguments)]
    fn draw_content(
        &self,
        s: &mut Scene,
        host: &mut dyn Host,
        item: &Item,
        r: Rect,
        tone: Tone,
        hovered: bool,
        collect_target: bool,
    ) {
        let size = r.width();
        let function = match item.kind {
            Kind::Launchpad => Some(glyph::LAUNCHPAD),
            Kind::ControlCenter => Some(glyph::CONTROL_CENTER),
            Kind::NotificationArea => Some(glyph::TRAY),
            Kind::Pinned if item.recycle_bin => Some(glyph::RECYCLE_BIN),
            _ => None,
        };
        if let Some(id) = function {
            if hovered {
                s.push(Op::RoundedRect {
                    rect: r,
                    radius: size * 0.22,
                    fill: alpha(tone.glyph, 0.14),
                });
            }
            let g = Rect::from_center(r.center(), Size::square(size * GLYPH));
            s.push(Op::Icon {
                rect: g,
                icon: IconRef {
                    id,
                    color: tone.glyph,
                    halo: Some(tone.halo),
                },
            });
            return;
        }
        match item.kind {
            Kind::StartMenu => {
                let tile = size * 0.374;
                let gap = size * 0.035;
                let inset = (size - 2.0 * tile - gap) / 2.0;
                for (row, colors) in START_TILES.iter().enumerate() {
                    for (col, color) in colors.iter().enumerate() {
                        let t = Rect::new(
                            r.x() + inset + col as f32 * (tile + gap),
                            r.y() + inset + row as f32 * (tile + gap),
                            tile,
                            tile,
                        );
                        s.push(Op::RoundedRect {
                            rect: t,
                            radius: 0.0,
                            fill: *color,
                        });
                    }
                }
            }
            Kind::Collection => {
                let a = if collect_target {
                    0.28
                } else if self.prefs.material() == PlateMaterial::Frosted {
                    0.16
                } else {
                    0.10
                };
                s.push(Op::RoundedRect {
                    rect: r,
                    radius: size * 0.22,
                    fill: white(a),
                });
                let (mini, margin, pitch) = (size * 0.29, size * 0.14, size * 0.43);
                for (n, path) in item.preview.iter().enumerate() {
                    let slot = Rect::new(
                        r.x() + margin + (n % 2) as f32 * pitch,
                        r.y() + margin + (n / 2) as f32 * pitch,
                        mini,
                        mini,
                    );
                    match host.apps().icon(path, self.icon_px() / 2) {
                        Some(image) => s.push(Op::Image { rect: slot, image }),
                        None => s.push(Op::RoundedRect {
                            rect: slot,
                            radius: mini * 0.2,
                            fill: white(0.2),
                        }),
                    }
                }
            }
            _ => match host.apps().icon(&item.path, self.icon_px()) {
                Some(image) => s.push(Op::Image { rect: r, image }),
                None => s.push(Op::RoundedRect {
                    rect: r,
                    radius: size * 0.22,
                    fill: white(0.14),
                }),
            },
        }
    }

    /// A hover or open-with label pill, 8 DIPs outside the icon toward the
    /// screen's center.
    fn draw_label(&self, s: &mut Scene, host: &mut dyn Host, i: usize, text: &str, fill: Color) {
        let f = self.frame;
        let icon = f.rect(self.icon_rect(i));
        let max = if f.edge.is_horizontal() {
            260.0
        } else {
            m::SURFACE_DEPTH - 28.0
        };
        let (w, h) = (host.measure_text(text, 12.0).min(max) + 20.0, 24.0);
        let c = icon.center();
        let (x, y) = match f.edge {
            Edge::Bottom => (c.x - w / 2.0, icon.y() - 8.0 - h),
            Edge::Top => (c.x - w / 2.0, icon.bottom() + 8.0),
            Edge::Left => (icon.right() + 8.0, c.y - h / 2.0),
            Edge::Right => (icon.x() - 8.0 - w, c.y - h / 2.0),
        };
        let area = s.size;
        let rect = Rect::new(
            x.clamp(0.0, (area.width - w).max(0.0)),
            y.clamp(0.0, (area.height - h).max(0.0)),
            w,
            h,
        );
        s.push(Op::RoundedRect {
            rect,
            radius: 8.0,
            fill,
        });
        s.push(Op::Text {
            rect: Rect::new(rect.x() + 10.0, rect.y(), w - 20.0, h),
            text: text.to_owned(),
            style: TextStyle {
                size: 12.0,
                weight: 400,
                color: white(0.96),
                align: Align::Center,
                ..TextStyle::default()
            },
        });
    }

    /// Files flying into the Recycle Bin after it confirmed (210 ms).
    fn draw_recycle_in_flight(&self, s: &mut Scene) {
        let Some(fx) = &self.recycle else { return };
        let Some(start) = fx.started.filter(|t| !t.is_nan()) else {
            return;
        };
        if self.motion_pref == Motion::Reduced {
            return;
        }
        let t = ((self.now - start) / m::RECYCLE_ABSORB) as f32;
        if t >= 1.0 {
            return;
        }
        let Some(bin) = self
            .items
            .iter()
            .position(|i| i.recycle_bin && crate::prefs::path_key(&i.path) == fx.bin)
        else {
            return;
        };
        let b = self.icon_rect(bin);
        let travel = smoothstep(t);
        let x = fx.release.x + (b.center().x - fx.release.x) * travel;
        let y = fx.release.y + (b.y() + b.height() * 0.4 - fx.release.y) * travel
            - 12.0 * (t * PI).sin();
        let size = if fx.image.is_some() { 48.0 } else { 32.0 } * (1.0 - 0.9 * travel);
        let box_ = Rect::from_center(Point::new(x, y), Size::square(size));
        let f = self.frame;
        s.with_opacity(1.0 - t * t, |s| {
            if let Some(image) = fx.image {
                s.push(Op::Image {
                    rect: f.rect(box_),
                    image,
                });
                return;
            }
            if fx.multiple {
                let back = Rect::new(
                    box_.x() + size * 0.24,
                    box_.y() - size * 0.10,
                    size * 0.68,
                    size * 0.88,
                );
                s.push(Op::RoundedRect {
                    rect: f.rect(back),
                    radius: size * 0.12,
                    fill: RECYCLE_ACCENT.with_alpha(0.72),
                });
            }
            let page = Rect::new(box_.x() + size * 0.08, box_.y(), size * 0.68, size * 0.88);
            s.push(Op::RoundedRect {
                rect: f.rect(page),
                radius: size * 0.12,
                fill: Color::rgb(0xf6, 0xfa, 0xff),
            });
            for row in [0.36, 0.58] {
                let y = page.y() + size * row;
                s.push(Op::Line {
                    from: f.point(Point::new(page.x() + size * 0.16, y)),
                    to: f.point(Point::new(page.x() + size * 0.49, y)),
                    width: size * 0.055,
                    color: Color::rgb(0x29, 0x65, 0x82).with_alpha(0.8),
                    round: false,
                });
            }
        });
    }

    /// The dragged icon in its own topmost surface, with a label when
    /// releasing would remove it.
    fn draw_ghost(&mut self, host: &mut dyn Host, tone: Tone) {
        let Some(d) = self.drag else { return };
        let item = self.items[d.index].clone();
        let size = m::ICON * m::DRAG_SCALE;
        let text = d.removing.then_some(if item.kind == Kind::Running {
            "关闭窗口"
        } else {
            "移除图标"
        });
        let label_w = text.map_or(0.0, |t| host.measure_text(t, 12.0) + 22.0);
        let (w, h) = (size.max(88.0).max(label_w), size + 8.0 + 26.0);
        let mut s = std::mem::take(&mut self.ghost_scene);
        s.clear(Size::new(w, h), self.frame.zoom);
        if let Some(text) = text {
            let rect = Rect::new((w - label_w) / 2.0, 0.0, label_w, 26.0);
            s.push(Op::RoundedRect {
                rect,
                radius: 8.0,
                fill: LABEL_FILL.with_alpha(0.78),
            });
            s.push(Op::Text {
                rect,
                text: text.to_owned(),
                style: TextStyle {
                    size: 12.0,
                    weight: 400,
                    color: white(0.95),
                    align: Align::Center,
                    ..TextStyle::default()
                },
            });
        }
        let r = Rect::new((w - size) / 2.0, h - size, size, size);
        s.with_opacity(if d.removing { 0.8 } else { 1.0 }, |s| {
            self.draw_content(s, host, &item, r, tone, false, false);
        });
        self.ghost_center = r.center();
        self.ghost_scene = s;
    }
}

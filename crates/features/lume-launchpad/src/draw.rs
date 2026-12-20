//! The launchpad's scene (L:1420-1562).
//!
//! Layout is in panel DIPs. The glass frame grows on its own two springs
//! while the content is scaled uniformly by the smaller of them, centred,
//! so icons never stretch (L:585-604).

use lume_geometry::{Point, Rect, Size, Vector};
use lume_motion::smoothstep;
use lume_platform::Host;
use lume_scene::{Align, Color, Material, Op, Optics, Scene, TextStyle};
use lume_shelf::EntryKind;

use crate::launchpad::{FIELD_TEXT, Hit, Launchpad, MARGIN, MAX_SPREAD};
use crate::layout::{LABEL_HEIGHT, LABEL_SIZE, RADIUS};

fn white(alpha: f32) -> Color {
    Color::WHITE.with_alpha(alpha)
}

fn text(size: f32, alpha: f32, align: Align) -> TextStyle {
    TextStyle {
        size,
        weight: 400,
        color: white(alpha),
        align,
    }
}

impl Launchpad {
    pub(crate) fn draw(&mut self, host: &mut dyn Host, scene: &mut Scene) {
        let size = self.layout.size;
        scene.clear(
            Size::new(size.width + 2.0 * MARGIN, size.height + 2.0 * MARGIN),
            1.0,
        );
        let sx = self.spread_x.value.clamp(0.05, MAX_SPREAD);
        let sy = self.spread_y.value.clamp(0.05, MAX_SPREAD);
        let s = sx.min(sy).max(0.05);
        let sink = self.sink();
        let frame = Rect::new(
            MARGIN + size.width * (1.0 - sx) / 2.0,
            MARGIN + size.height * (1.0 - sy) / 2.0 + sink,
            size.width * sx,
            size.height * sy,
        );
        let offset = Vector::new(
            MARGIN + size.width * (1.0 - s) / 2.0,
            MARGIN + size.height * (1.0 - s) / 2.0 + sink,
        );
        let fade = self.fade.value;
        let panel_alpha = (fade * 1.6).clamp(0.0, 1.0);
        // Content arrives once the panel is half in and leaves first.
        let content_alpha = smoothstep((fade - 0.3) / 0.6);

        let material = self.config.material;
        let glass = matches!(material, Material::LiquidGlass | Material::Frosted);
        scene.with_opacity(panel_alpha, |scene| {
            scene.push(Op::Backdrop {
                rect: frame,
                radius: RADIUS * s.min(1.0),
                material,
                // Frosted takes the widgets' optics; liquid glass always
                // keeps the dock's (`lume-material`).
                optics: Optics::Widget,
            });
            if glass {
                scene.push(Op::PushTransform { scale: s, offset });
                self.glass_panels(scene);
                scene.push(Op::PopTransform);
            }
        });
        scene.with_opacity(content_alpha, |scene| {
            scene.push(Op::PushTransform { scale: s, offset });
            self.draw_field(host, scene, glass);
            self.draw_items(host, scene);
            self.draw_pager(scene);
            scene.push(Op::PopTransform);
        });
    }

    /// Frosted panels set into the glass: the search pill, the add button
    /// and the collection tiles (L:1456).
    fn glass_panels(&self, scene: &mut Scene) {
        let l = &self.layout;
        scene.push(Op::GlassPanel {
            rect: l.search,
            radius: Some(l.search.height() / 2.0),
        });
        scene.push(Op::GlassPanel {
            rect: l.add,
            radius: None,
        });
        for (slot, index) in self.page_items() {
            if matches!(self.entry(index).kind, EntryKind::Collection { .. })
                && self.drag.as_ref().is_none_or(|d| d.index != index)
            {
                let r = self.icon_rect(slot, index);
                scene.push(Op::GlassPanel {
                    rect: r,
                    radius: Some(r.width() * 0.22),
                });
            }
        }
    }

    fn draw_field(&mut self, host: &mut dyn Host, scene: &mut Scene, glass: bool) {
        let l = self.layout;
        if !glass {
            // Without glass the pill and the button are drawn as frost.
            scene.push(Op::RoundedRect {
                rect: l.search,
                radius: l.search.height() / 2.0,
                fill: white(0.12),
            });
            scene.push(Op::Ellipse {
                rect: l.add,
                fill: white(0.12),
            });
        }
        // Magnifier (L:1460).
        let g = Point::new(l.search.x() + 22.0, l.search.center().y - 1.0);
        scene.push(Op::Stroke {
            rect: Rect::from_center(g, Size::square(11.8)),
            radius: 5.9,
            width: 1.4,
            color: white(0.8),
            dashed: false,
        });
        scene.push(Op::Line {
            from: Point::new(g.x + 4.6, g.y + 4.6),
            to: Point::new(g.x + 8.6, g.y + 8.6),
            width: 1.5,
            color: white(0.8),
        });
        // Add button (L:1464).
        let c = l.add.center();
        if self.hover == Hit::Add {
            scene.push(Op::Ellipse {
                rect: l.add,
                fill: white(0.10),
            });
        }
        for (dx, dy) in [(7.5, 0.0), (0.0, 7.5)] {
            scene.push(Op::Line {
                from: Point::new(c.x - dx, c.y - dy),
                to: Point::new(c.x + dx, c.y + dy),
                width: 1.7,
                color: white(0.92),
            });
        }
        // Query, selection, composition and caret.
        let caret = self.caret_rect(host);
        let (shown, composing, caret_at) = self.field.display();
        let b = l.text;
        scene.push(Op::PushClip(b));
        if shown.is_empty() {
            scene.push(Op::Text {
                rect: b,
                text: "搜索桌面项目".into(),
                style: text(FIELD_TEXT, 0.55, Align::Start),
            });
        } else {
            let cjk = !shown.is_ascii();
            let x0 = b.x() - self.scroll;
            let at = |i: usize| x0 + Self::text_width(host, &shown[..i], cjk);
            let sel = self.field.selection();
            if composing.is_none() && !sel.is_empty() {
                let (from, to) = (at(sel.start), at(sel.end));
                scene.push(Op::RoundedRect {
                    rect: Rect::new(from, b.y() + 1.0, to - from, b.height() - 2.0),
                    radius: 3.0,
                    fill: white(if self.focused { 0.30 } else { 0.16 }),
                });
            }
            let full = Self::text_width(host, &shown, cjk);
            scene.push(Op::Text {
                rect: Rect::new(x0, b.y(), full + 8.0, b.height()),
                text: shown.clone(),
                style: text(FIELD_TEXT, 0.95, Align::Start),
            });
            if let Some(range) = composing {
                let (from, to) = (at(range.start), at(range.end));
                scene.push(Op::Line {
                    from: Point::new(from, b.bottom() - 1.5),
                    to: Point::new(to, b.bottom() - 1.5),
                    width: 1.0,
                    color: white(0.85),
                });
            }
            let _ = caret_at;
        }
        if self.focused && self.caret_on {
            scene.push(Op::Line {
                from: Point::new(caret.x() + 0.5, caret.y() + 1.0),
                to: Point::new(caret.x() + 0.5, caret.bottom() - 1.0),
                width: 1.0,
                color: white(0.95),
            });
        }
        scene.push(Op::PopClip);
    }

    /// Where item `index` in `slot` draws its icon (L:1528-1534).
    pub(crate) fn icon_rect(&self, slot: usize, index: usize) -> Rect {
        let cell = self.layout.cell(slot);
        let base = self.layout.icon_side(cell);
        let (mut x, mut y, scale) = self
            .motion
            .get(&self.entry(index).key())
            .map_or((cell.x(), cell.y(), 1.0), |m| {
                (m.x.value, m.y.value, m.scale.value)
            });
        if let Some(d) = self.drag.as_ref().filter(|d| d.index == index) {
            x = d.at.x - d.grab.dx;
            y = d.at.y - d.grab.dy;
        }
        let side = base * scale;
        let top = y + (cell.height() - base - LABEL_HEIGHT - 6.0) / 2.0 - (side - base);
        Rect::new(x + (cell.width() - side) / 2.0, top, side, side)
    }

    fn draw_items(&self, host: &mut dyn Host, scene: &mut Scene) {
        let items = self.page_items();
        if items.is_empty() {
            let message = if self.field.text().is_empty() {
                "桌面上没有项目"
            } else {
                "没有找到匹配的项目"
            };
            scene.push(Op::Text {
                rect: self.layout.grid,
                text: message.into(),
                style: text(15.0, 0.6, Align::Center),
            });
            return;
        }
        let dragged = self.drag.as_ref().map(|d| d.index);
        // The dragged item floats above the rest.
        let mut floating = None;
        for (slot, index) in items {
            if Some(index) == dragged {
                floating = Some((slot, index));
                continue;
            }
            self.draw_item(host, scene, slot, index, false);
        }
        if let Some((slot, index)) = floating {
            self.draw_item(host, scene, slot, index, true);
        }
    }

    fn draw_item(
        &self,
        host: &mut dyn Host,
        scene: &mut Scene,
        slot: usize,
        index: usize,
        floating: bool,
    ) {
        let cell = self.layout.cell(slot);
        let r = self.icon_rect(slot, index);
        let entry = self.entry(index);
        let px = (r.width() * self.pixel_scale).round() as u32;
        match &entry.kind {
            EntryKind::Collection { id, preview } => {
                // A frosted tile with up to four member icons, so it never
                // looks like a folder that opens Explorer (L:1536).
                let target = self.drag.as_ref().and_then(|d| d.into.as_ref()) == Some(id);
                scene.push(Op::RoundedRect {
                    rect: r,
                    radius: r.width() * 0.22,
                    fill: white(if target { 0.18 } else { 0.04 }),
                });
                let inset = r.width() * 0.15;
                let gap = r.width() * 0.08;
                let side = (r.width() - inset * 2.0 - gap) / 2.0;
                let count = if preview.is_empty() {
                    4
                } else {
                    preview.len().min(4)
                };
                for i in 0..count {
                    let slot_rect = Rect::new(
                        r.x() + inset + (i % 2) as f32 * (side + gap),
                        r.y() + inset + (i / 2) as f32 * (side + gap),
                        side,
                        side,
                    );
                    let image = preview
                        .get(i)
                        .and_then(|p| host.apps().icon(p, (side * self.pixel_scale) as u32));
                    scene.push(match image {
                        Some(image) => Op::Image {
                            rect: slot_rect,
                            image,
                        },
                        None => Op::RoundedRect {
                            rect: slot_rect,
                            radius: side * 0.25,
                            fill: white(0.42),
                        },
                    });
                }
            }
            EntryKind::Item(path) => {
                scene.push(match host.apps().icon(path, px) {
                    Some(image) => Op::Image { rect: r, image },
                    None => Op::RoundedRect {
                        rect: r,
                        radius: r.width() * 0.22,
                        fill: white(0.14),
                    },
                });
            }
        }
        if floating {
            return;
        }
        let x = r.x() - (cell.width() - r.width()) / 2.0;
        scene.push(Op::Text {
            rect: Rect::new(x + 4.0, r.bottom() + 6.0, cell.width() - 8.0, LABEL_HEIGHT),
            text: entry.name.clone(),
            style: text(LABEL_SIZE, 0.95, Align::Center),
        });
    }

    fn draw_pager(&self, scene: &mut Scene) {
        let pages = self.pages();
        if pages < 2 {
            return;
        }
        let l = &self.layout;
        let chevron = |scene: &mut Scene, r: Rect, left: bool, alpha: f32| {
            let c = r.center();
            let d = if left { 4.0 } else { -4.0 };
            for (a, b) in [
                (Point::new(c.x + d, c.y - 7.0), Point::new(c.x - d, c.y)),
                (Point::new(c.x - d, c.y), Point::new(c.x + d, c.y + 7.0)),
            ] {
                scene.push(Op::Line {
                    from: a,
                    to: b,
                    width: 1.6,
                    color: white(alpha),
                });
            }
        };
        let state = |enabled: bool, hovered: bool| match (enabled, hovered) {
            (false, _) => 0.2,
            (true, true) => 1.0,
            (true, false) => 0.7,
        };
        chevron(
            scene,
            l.previous,
            true,
            state(self.page > 0, self.hover == Hit::Previous),
        );
        chevron(
            scene,
            l.next,
            false,
            state(self.page + 1 < pages, self.hover == Hit::Next),
        );
        scene.push(Op::Text {
            rect: l.page,
            text: format!("{} / {pages}", self.page + 1),
            style: text(14.0, 0.8, Align::Center),
        });
    }
}

//! The launchpad's scene (L:1420-1562).
//!
//! Layout is in panel DIPs. The glass frame grows on its own two springs
//! while the content is scaled uniformly by the smaller of them, centred,
//! so icons never stretch (L:585-604). An open collection grows out of its
//! tile over the frozen, dimmed grid (L:1430-1450).

use lume_geometry::{Point, Rect, Size, Vector};
use lume_motion::smoothstep;
use lume_platform::Host;
use lume_scene::{Align, Color, Material, Op, Optics, Scene, TextStyle};
use lume_shelf::EntryKind;

use crate::input::{FIELD_TEXT, Placed, place, text_width};
use crate::launchpad::{Hit, Launchpad, MARGIN, MAX_SPREAD};
use crate::layout::{LABEL_SIZE, RADIUS};
use lume_field::Field;

fn white(alpha: f32) -> Color {
    Color::WHITE.with_alpha(alpha)
}

fn style(size: f32, alpha: f32, align: Align) -> TextStyle {
    TextStyle {
        size,
        weight: 400,
        color: white(alpha),
        align,
        ..TextStyle::default()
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
            // The popup has no frosted panels (L:1699).
            if glass && !self.compact {
                scene.push(Op::PushTransform { scale: s, offset });
                self.glass_panels(scene);
                scene.push(Op::PopTransform);
            }
        });
        scene.with_opacity(content_alpha, |scene| {
            scene.push(Op::PushTransform { scale: s, offset });
            if self.view.is_some() {
                self.draw_view(host, scene, glass);
            } else {
                self.draw_content(host, scene, glass);
            }
            scene.push(Op::PopTransform);
        });
    }

    /// The collection's rect and scale while it grows out of its tile.
    fn view_frame(&self) -> Option<(f32, Rect, f32)> {
        let v = self.view.as_ref()?;
        let e = v.expand.value.max(0.0);
        let size = self.layout.size;
        let full = Rect::new(0.0, 0.0, size.width, size.height);
        let r = v.from.lerp(full, e);
        let k = (r.width() / size.width).min(r.height() / size.height);
        Some((e.min(1.0), r, k))
    }

    /// The collection over the grid: one side frozen, the other live.
    fn draw_view(&mut self, host: &mut dyn Host, scene: &mut Scene, glass: bool) {
        let Some((e, r, k)) = self.view_frame() else {
            return;
        };
        let Some(view) = self.view.as_mut() else {
            return;
        };
        let closing = view.closing;
        let frozen = std::mem::take(&mut view.frozen);
        let size = self.layout.size;
        // Under: the grid, dimmed (the original blurs a snapshot of it).
        scene.with_opacity(1.0 - 0.88 * e, |scene| {
            if closing {
                self.draw_content(host, scene, glass);
            } else {
                for op in &frozen {
                    scene.push(op.clone());
                }
            }
        });
        scene.push(Op::RoundedRect {
            rect: Rect::new(0.0, 0.0, size.width, size.height),
            radius: RADIUS,
            fill: Color::BLACK.with_alpha(0.34 * e),
        });
        // Over: the collection, mapped from its tile.
        scene.with_opacity(e, |scene| {
            scene.push(Op::PushTransform {
                scale: k,
                offset: Vector::new(r.x(), r.y()),
            });
            if closing {
                for op in &frozen {
                    scene.push(op.clone());
                }
            } else {
                self.draw_content(host, scene, glass);
            }
            scene.push(Op::PopTransform);
        });
        if let Some(view) = self.view.as_mut() {
            view.frozen = frozen;
        }
    }

    /// The live content alone, for freezing one side of a view change.
    pub(crate) fn content_ops(&mut self, host: &mut dyn Host) -> Vec<Op> {
        let mut scene = Scene::default();
        let glass = matches!(
            self.config.material,
            Material::LiquidGlass | Material::Frosted
        );
        self.draw_content(host, &mut scene, glass);
        scene.ops().to_vec()
    }

    /// Frosted panels set into the glass: the search pill, the add button
    /// and the collection tiles (L:1696-1720). With a collection open, its
    /// search pill only, growing with it.
    fn glass_panels(&self, scene: &mut Scene) {
        if let Some((_, r, k)) = self.view_frame() {
            let search = self.collection_layout.search;
            scene.push(Op::PushTransform {
                scale: k,
                offset: Vector::new(r.x(), r.y()),
            });
            scene.push(Op::GlassPanel {
                rect: search,
                radius: Some(search.height() / 2.0),
            });
            scene.push(Op::PopTransform);
            return;
        }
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
            if self.is_tile(index) && self.drag.as_ref().is_none_or(|d| d.index != index) {
                let r = self.icon_rect(slot, index);
                scene.push(Op::GlassPanel {
                    rect: r,
                    radius: Some(r.width() * 0.22),
                });
            }
        }
    }

    /// The search row, the grid and the pager of the current view; in the
    /// popup, its title instead of the search.
    fn draw_content(&mut self, host: &mut dyn Host, scene: &mut Scene, glass: bool) {
        if self.compact {
            self.draw_popup_title(host, scene);
            self.draw_items(host, scene);
            self.draw_pager(scene);
            return;
        }
        self.draw_search(host, scene, glass);
        if self.in_view() {
            self.draw_back_and_title(scene);
        }
        self.draw_items(host, scene);
        self.draw_pager(scene);
    }

    fn draw_search(&mut self, host: &mut dyn Host, scene: &mut Scene, glass: bool) {
        let l = *self.current();
        let in_view = self.in_view();
        if !glass {
            // Without glass the pill and the button are drawn as frost.
            scene.push(Op::RoundedRect {
                rect: l.search,
                radius: l.search.height() / 2.0,
                fill: white(0.12),
            });
            if !in_view {
                scene.push(Op::Ellipse {
                    rect: l.add,
                    fill: white(0.12),
                });
            }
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
            round: false,
        });
        if !in_view {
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
                    round: false,
                });
            }
        }
        let placeholder = if in_view {
            "搜索当前收纳"
        } else {
            "搜索桌面项目"
        };
        let active = self.rename.is_none();
        let placed = place(
            host,
            &self.field,
            l.text,
            FIELD_TEXT,
            false,
            &mut self.scroll,
        );
        self.draw_text(
            host,
            scene,
            &self.field,
            &placed,
            l.text,
            FIELD_TEXT,
            Some(placeholder),
            active,
        );
    }

    /// A field's text, selection, composition underline and caret, clipped
    /// to `rect`.
    fn draw_text(
        &self,
        host: &dyn Host,
        scene: &mut Scene,
        field: &Field,
        placed: &Placed,
        rect: Rect,
        size: f32,
        placeholder: Option<&str>,
        active: bool,
    ) {
        scene.push(Op::PushClip(rect));
        if placed.text.is_empty() {
            if let Some(text) = placeholder {
                scene.push(Op::Text {
                    rect,
                    text: text.into(),
                    style: style(size, 0.55, Align::Start),
                });
            }
        } else {
            let at = |i: usize| placed.x0 + text_width(host, &placed.text[..i], placed.cjk, size);
            let sel = field.selection();
            if placed.composing.is_none() && !sel.is_empty() && active {
                let (from, to) = (at(sel.start), at(sel.end));
                scene.push(Op::RoundedRect {
                    rect: Rect::new(from, rect.y() + 1.0, to - from, rect.height() - 2.0),
                    radius: 3.0,
                    fill: white(if self.focused { 0.30 } else { 0.16 }),
                });
            }
            let full = text_width(host, &placed.text, placed.cjk, size);
            scene.push(Op::Text {
                rect: Rect::new(placed.x0, rect.y(), full + 8.0, rect.height()),
                text: placed.text.clone(),
                style: style(size, 0.95, Align::Start),
            });
            if let Some(range) = &placed.composing {
                let (from, to) = (at(range.start), at(range.end));
                scene.push(Op::Line {
                    from: Point::new(from, rect.bottom() - 1.5),
                    to: Point::new(to, rect.bottom() - 1.5),
                    width: 1.0,
                    color: white(0.85),
                    round: false,
                });
            }
        }
        if active && self.focused && self.caret_on {
            scene.push(Op::Line {
                from: Point::new(placed.caret_x + 0.5, rect.y() + 1.0),
                to: Point::new(placed.caret_x + 0.5, rect.bottom() - 1.0),
                width: 1.0,
                color: white(0.95),
                round: false,
            });
        }
        scene.push(Op::PopClip);
    }

    /// The popup's title at the top, 17 px, or the name being edited
    /// (L:1452).
    fn draw_popup_title(&mut self, host: &mut dyn Host, scene: &mut Scene) {
        if let (Some(rect), Some(mut rename)) = (self.rename_rect(), self.rename.take()) {
            scene.push(Op::RoundedRect {
                rect: rect.outset(2.0),
                radius: 6.0,
                fill: white(0.16),
            });
            let placed = place(host, &rename.field, rect, 17.0, true, &mut rename.scroll);
            self.draw_text(host, scene, &rename.field, &placed, rect, 17.0, None, true);
            self.rename = Some(rename);
            return;
        }
        let t = self.layout.title;
        let title = self
            .popup
            .as_ref()
            .map(|(_, t)| t.clone())
            .unwrap_or_default();
        scene.push(Op::Text {
            rect: Rect::new(t.x() + 4.0, t.y(), t.width() - 8.0, t.height()),
            text: title,
            style: style(17.0, 0.95, Align::Center),
        });
    }

    /// The collection view's back chevron and its title (L:1444-1455).
    fn draw_back_and_title(&self, scene: &mut Scene) {
        let l = &self.collection_layout;
        let c = l.back.center();
        if self.hover == Hit::Back {
            scene.push(Op::Ellipse {
                rect: l.back,
                fill: white(0.10),
            });
        }
        for (a, b) in [
            (Point::new(c.x + 5.0, c.y - 8.0), Point::new(c.x - 3.0, c.y)),
            (Point::new(c.x - 3.0, c.y), Point::new(c.x + 5.0, c.y + 8.0)),
        ] {
            scene.push(Op::Line {
                from: a,
                to: b,
                width: 1.8,
                color: white(0.9),
                round: false,
            });
        }
        if let Some(v) = &self.view {
            let t = l.title;
            scene.push(Op::Text {
                rect: Rect::new(t.x() + 4.0, t.y(), t.width() - 8.0, t.height()),
                text: v.title.clone(),
                style: style(17.0, 0.95, Align::Center),
            });
        }
    }

    /// Where item `index` in `slot` draws its icon (L:1528-1534).
    pub(crate) fn icon_rect(&self, slot: usize, index: usize) -> Rect {
        let layout = self.current();
        let cell = layout.cell(slot);
        let base = layout.icon_side(cell);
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
        let top =
            y + (cell.height() - base - crate::layout::LABEL_HEIGHT - 6.0) / 2.0 - (side - base);
        Rect::new(x + (cell.width() - side) / 2.0, top, side, side)
    }

    fn draw_items(&mut self, host: &mut dyn Host, scene: &mut Scene) {
        let items = self.page_items();
        if items.is_empty() {
            let message = if !self.field.text().is_empty() {
                "没有找到匹配的项目"
            } else if self.collection_id().is_some() {
                "这个收纳还是空的"
            } else {
                "桌面上没有项目"
            };
            scene.push(Op::Text {
                rect: self.current().grid,
                text: message.into(),
                style: style(15.0, 0.6, Align::Center),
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
        &mut self,
        host: &mut dyn Host,
        scene: &mut Scene,
        slot: usize,
        index: usize,
        floating: bool,
    ) {
        let r = self.icon_rect(slot, index);
        let entry = self.entry(index).clone();
        let px = ((r.width() * self.pixel_scale).round() as u32).clamp(128, 256);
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
                    let cell = Rect::new(
                        r.x() + inset + (i % 2) as f32 * (side + gap),
                        r.y() + inset + (i / 2) as f32 * (side + gap),
                        side,
                        side,
                    );
                    let image = preview
                        .get(i)
                        .and_then(|p| host.apps().icon(p, (side * self.pixel_scale) as u32));
                    scene.push(match image {
                        Some(image) => Op::Image { rect: cell, image },
                        None => Op::RoundedRect {
                            rect: cell,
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
        let label = self.label_rect(slot, index);
        let renaming = matches!(
            (&self.rename, &entry.kind),
            (Some(rn), EntryKind::Collection { id, .. }) if rn.id == *id
        );
        if renaming {
            let Some(mut rename) = self.rename.take() else {
                return;
            };
            scene.push(Op::RoundedRect {
                rect: label.outset(2.0),
                radius: 4.0,
                fill: white(0.16),
            });
            let placed = place(
                host,
                &rename.field,
                label,
                LABEL_SIZE,
                true,
                &mut rename.scroll,
            );
            self.draw_text(
                host,
                scene,
                &rename.field,
                &placed,
                label,
                LABEL_SIZE,
                None,
                true,
            );
            self.rename = Some(rename);
        } else {
            scene.push(Op::Text {
                rect: label,
                text: entry.name.clone(),
                style: style(LABEL_SIZE, 0.95, Align::Center),
            });
        }
    }

    fn draw_pager(&self, scene: &mut Scene) {
        let pages = self.pages();
        if pages < 2 {
            return;
        }
        let l = self.current();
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
                    round: false,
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
            style: style(14.0, 0.8, Align::Center),
        });
    }
}

//! The island in the original's coordinates (`island_window.cpp`: `Compact`,
//! `Expanded`, `Control`, `Bars`, `NoticeView`). Everything is drawn in
//! island-local design units under one transform.

use lume_geometry::{Point, Rect, Size, Vector};
use lume_icons::id;
use lume_platform::{Notice, NowPlaying};
use lume_scene::{Acrylic, Align, Color, IconRef, Material, Op, Optics, PathEl, Scene, TextStyle};

use crate::island::{COMPACT, EXPANDED, Hit, Island};
use crate::prefs::IslandMaterial;
use crate::shape;

/// The original's fallback accent (system green).
const GREEN: Color = Color::rgb(0x30, 0xd1, 0x58);
const GREY: Color = Color::rgb(0xa1, 0xa1, 0xa6);
const HOVER: Color = Color::rgb(0x2c, 0x2c, 0x2e);
const PLACEHOLDER: Color = Color::rgb(0x2c, 0x2c, 0x30);
const ORANGE: Color = Color::rgb(0xff, 0x9f, 0x0a);

/// The expanded card's cover.
pub fn cover() -> Rect {
    Rect::new(18.0, 18.0, 58.0, 58.0)
}

/// Previous, play/pause and next on the expanded card of width `w`.
pub fn controls(w: f32) -> [(Hit, Rect); 3] {
    let cx = w / 2.0;
    let at = |x: f32| Rect::new(x - 20.0, 128.0 - 18.0, 40.0, 36.0);
    [
        (Hit::Previous, at(cx - 72.0)),
        (Hit::Toggle, at(cx)),
        (Hit::Next, at(cx + 72.0)),
    ]
}

fn text(
    scene: &mut Scene,
    rect: Rect,
    s: &str,
    size: f32,
    weight: u16,
    color: Color,
    align: Align,
) {
    if s.is_empty() || color.a == 0 {
        return;
    }
    scene.push(Op::Text {
        rect,
        text: s.to_owned(),
        style: TextStyle {
            size,
            weight,
            color,
            align,
            ..TextStyle::default()
        },
    });
}

fn rounded(scene: &mut Scene, rect: Rect, radius: f32, fill: Color) {
    if fill.a > 0 {
        scene.push(Op::RoundedRect { rect, radius, fill });
    }
}

/// A solid triangle pointing left or right.
fn triangle(scene: &mut Scene, cx: f32, cy: f32, w: f32, h: f32, left: bool, color: Color) {
    let (tip, base) = if left {
        (cx - w / 2.0, cx + w / 2.0)
    } else {
        (cx + w / 2.0, cx - w / 2.0)
    };
    scene.push(Op::Path {
        path: vec![
            PathEl::MoveTo(Point::new(base, cy - h / 2.0)),
            PathEl::LineTo(Point::new(tip, cy)),
            PathEl::LineTo(Point::new(base, cy + h / 2.0)),
            PathEl::Close,
        ],
        fill: color,
    });
}

/// `m:ss`, or `h:mm:ss` past an hour.
pub fn duration(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

struct Painter<'a> {
    scene: &'a mut Scene,
    island: &'a Island,
    glass: bool,
    accent: Color,
    /// Seconds, for the bars' beat.
    t: f32,
}

impl Painter<'_> {
    fn media(&self) -> Option<&NowPlaying> {
        self.island.media.as_ref()
    }

    fn playing(&self) -> bool {
        self.media().is_some_and(|m| m.playing)
    }

    fn image(&mut self, rect: Rect, radius: f32, alpha: f32) {
        if alpha <= 0.01 {
            return;
        }
        match self.media().and_then(|m| m.artwork) {
            Some(image) => self
                .scene
                .with_opacity(alpha, |s| s.push(Op::Image { rect, image })),
            None if self.glass => rounded(
                self.scene,
                rect,
                radius,
                Color::WHITE.with_alpha(0.16 * alpha),
            ),
            None => rounded(self.scene, rect, radius, PLACEHOLDER.with_alpha(alpha)),
        }
    }

    /// Bars of a gentle synthetic beat: other players publish no spectrum.
    fn bars(
        &mut self,
        x: f32,
        bottom: f32,
        span: f32,
        count: usize,
        bw: f32,
        gap: f32,
        alpha: f32,
    ) {
        let playing = self.playing();
        for i in 0..count {
            let f = i as f32;
            let beat =
                0.45 + 0.35 * (self.t * (6.1 + 1.7 * f) + f * 1.9).sin() * (self.t * 2.3 + f).sin();
            let level = if playing { beat.clamp(0.18, 1.0) } else { 0.2 };
            let bar = (span * level).max(bw);
            rounded(
                self.scene,
                Rect::new(
                    x + f * (bw + gap),
                    bottom - bar - (span - bar) / 2.0,
                    bw,
                    bar,
                ),
                bw / 2.0,
                self.accent
                    .with_alpha(alpha * if playing { 1.0 } else { 0.45 }),
            );
        }
    }

    fn compact(&mut self, w: f32, h: f32, alpha: f32) {
        if alpha <= 0.01 || self.media().is_none() {
            return;
        }
        let attached = self.island.shape.value.clamp(0.0, 1.0);
        // The shoulders belong to the outline, outside the content lane.
        let inset = shape::shoulder(h) * attached;
        let art = h - 12.0;
        let pad = (h - art) / 2.0;
        self.image(
            Rect::new(pad + 2.0 + inset, pad, art, art),
            art * 0.3,
            alpha,
        );
        let bars_width = 4.0 * 3.0 + 3.0 * 2.5;
        let bars_left = w - inset - pad - 4.0 - bars_width;
        if attached > 0.01 {
            // Five short upright bars, centred and readable even when paused.
            let playing = self.playing();
            for i in 0..5 {
                let f = i as f32;
                let resting = 0.35 + 0.45 * (1.0 - (f - 2.0).abs() / 2.0);
                let level = if playing {
                    (resting + 0.22 * (self.t * (4.5 + f) + 0.9 * f).sin()).clamp(0.0, 1.0)
                } else {
                    resting
                };
                let bar = 5.0 + 11.0 * level;
                rounded(
                    self.scene,
                    Rect::new(bars_left + f * 4.25, (h - bar) / 2.0, 2.5, bar),
                    1.0,
                    self.accent
                        .with_alpha(alpha * attached * if playing { 0.82 } else { 0.66 }),
                );
            }
        }
        if attached < 0.99 {
            self.bars(
                bars_left,
                h - pad,
                art * 0.82,
                4,
                3.0,
                2.5,
                alpha * (1.0 - attached),
            );
        }
        let left = pad + art + 10.0 + inset;
        let right = w - inset - pad - bars_width - 12.0;
        let title = self.media().map(|m| m.title.clone()).unwrap_or_default();
        text(
            self.scene,
            Rect::new(left, (h - 18.0) / 2.0, right - left, 18.0),
            &title,
            12.0,
            500,
            Color::WHITE.with_alpha(0.86 * alpha),
            Align::Start,
        );
    }

    fn control(&mut self, hit: Hit, rect: Rect, enabled: bool, alpha: f32) {
        let c = rect.center();
        if self.island.hover_hit == Some(hit) && enabled {
            let disc = if self.glass {
                Color::WHITE.with_alpha(0.14 * alpha)
            } else {
                HOVER.with_alpha(alpha)
            };
            rounded(self.scene, rect, 18.0, disc);
        }
        let ink = Color::WHITE.with_alpha(alpha * if enabled { 1.0 } else { 0.35 });
        match hit {
            Hit::Toggle if self.playing() => {
                rounded(
                    self.scene,
                    Rect::new(c.x - 7.0, c.y - 10.0, 5.0, 20.0),
                    2.0,
                    ink,
                );
                rounded(
                    self.scene,
                    Rect::new(c.x + 2.0, c.y - 10.0, 5.0, 20.0),
                    2.0,
                    ink,
                );
            }
            Hit::Toggle => triangle(self.scene, c.x + 1.0, c.y, 18.0, 22.0, false, ink),
            _ => {
                let left = hit == Hit::Previous;
                let d = if left { -6.0 } else { 6.0 };
                triangle(self.scene, c.x - d, c.y, 10.0, 15.0, left, ink);
                triangle(self.scene, c.x + d, c.y, 10.0, 15.0, left, ink);
            }
        }
    }

    fn expanded(&mut self, w: f32, alpha: f32) {
        if alpha <= 0.01 {
            return;
        }
        let Some(media) = self.media().cloned() else {
            text(
                self.scene,
                Rect::new(18.0, 54.0, w - 36.0, 24.0),
                "暂无播放内容",
                16.0,
                600,
                Color::WHITE.with_alpha(0.88 * alpha),
                Align::Center,
            );
            text(
                self.scene,
                Rect::new(18.0, 84.0, w - 36.0, 20.0),
                "播放音乐后显示控制",
                12.0,
                400,
                GREY.with_alpha(alpha),
                Align::Center,
            );
            return;
        };
        self.image(cover(), 12.0, alpha);
        let tw = w - 88.0 - 52.0;
        text(
            self.scene,
            Rect::new(88.0, 22.0, tw, 22.0),
            &media.title,
            15.0,
            600,
            Color::WHITE.with_alpha(alpha),
            Align::Start,
        );
        text(
            self.scene,
            Rect::new(88.0, 46.0, tw, 20.0),
            &media.artist,
            12.5,
            400,
            GREY.with_alpha(alpha),
            Align::Start,
        );
        self.bars(
            w - 18.0 - 5.0 * 3.0 - 4.0 * 2.5,
            58.0,
            26.0,
            5,
            3.0,
            2.5,
            alpha,
        );
        // Only a timeline the player reports; never one Lume invents (#119).
        if let Some(position) = media.position_at(self.island.now) {
            let white = |a: f32| Color::WHITE.with_alpha(a * alpha);
            text(
                self.scene,
                Rect::new(18.0, 89.0, 42.0, 16.0),
                &duration(position),
                11.0,
                400,
                white(0.6),
                Align::Start,
            );
            if media.duration > 0.0 {
                let left = format!("-{}", duration(media.duration - position));
                text(
                    self.scene,
                    Rect::new(w - 60.0, 89.0, 42.0, 16.0),
                    &left,
                    11.0,
                    400,
                    white(0.6),
                    Align::End,
                );
            }
            let track = Rect::new(64.0, 95.0, w - 128.0, 4.0);
            rounded(self.scene, track, 2.0, white(0.22));
            if media.duration > 0.0 {
                let f = (position / media.duration).clamp(0.0, 1.0) as f32;
                if f > 0.0 {
                    rounded(
                        self.scene,
                        Rect::new(track.x(), track.y(), track.width() * f, 4.0),
                        2.0,
                        white(0.92),
                    );
                }
            }
        }
        for (hit, rect) in controls(w) {
            let enabled = match hit {
                Hit::Previous => media.can_previous,
                Hit::Next => media.can_next,
                _ => true,
            };
            self.control(hit, rect, enabled, alpha);
        }
    }

    fn notice(&mut self, notice: &Notice, w: f32, h: f32, alpha: f32) {
        if alpha <= 0.01 {
            return;
        }
        let cy = h / 2.0;
        let badge = Rect::new(17.0, cy - 17.0, 34.0, 34.0);
        if let Some(image) = notice.icon {
            self.scene
                .with_opacity(alpha, |s| s.push(Op::Image { rect: badge, image }));
        } else {
            self.scene.push(Op::Ellipse {
                rect: badge,
                fill: ORANGE.with_alpha(alpha),
            });
            self.scene.push(Op::Icon {
                rect: badge.inset(lume_geometry::Insets::uniform(7.0)),
                icon: IconRef {
                    id: id::BELL,
                    color: Color::WHITE.with_alpha(alpha),
                    halo: None,
                },
            });
        }
        let (left, right) = (62.0, w - 20.0);
        text(
            self.scene,
            Rect::new(left, cy - 21.0, right - left, 16.0),
            &notice.app,
            11.5,
            400,
            Color::WHITE.with_alpha(0.55 * alpha),
            Align::Start,
        );
        let title = if notice.title.is_empty() {
            "新消息"
        } else {
            &notice.title
        };
        text(
            self.scene,
            Rect::new(left, cy - 4.0, right - left, 22.0),
            title,
            14.5,
            600,
            Color::WHITE.with_alpha(alpha),
            Align::Start,
        );
    }
}

pub(crate) fn draw(island: &Island, scene: &mut Scene) {
    let presence = island.presence.value.clamp(0.0, 1.0);
    if presence <= 0.001 {
        return;
    }
    let rect = island.rect;
    let (w, h) = (rect.width(), rect.height());
    let size = Size::new(w, h);
    let material = island.display.material;
    let glass = material != IslandMaterial::None;
    scene.push(Op::PushOpacity(presence));
    scene.push(Op::PushTransform {
        scale: 1.0,
        offset: Vector::new(rect.x(), rect.y()),
    });
    if glass {
        let material = match material {
            IslandMaterial::LiquidGlass => Material::LiquidGlass,
            IslandMaterial::Frosted => Material::Frosted,
            _ => Material::Acrylic(Acrylic::default()),
        };
        scene.push(Op::Backdrop {
            rect: Rect::new(0.0, 0.0, w, h),
            radius: shape::radius(size),
            material,
            optics: Optics::Widget,
        });
    } else {
        scene.push(Op::Path {
            path: shape::outline(size, island.shape.value),
            fill: Color::BLACK,
        });
    }
    let accent = island
        .media
        .as_ref()
        .and_then(|m| m.accent)
        .unwrap_or(GREEN);
    let mut p = Painter {
        scene,
        island,
        glass,
        accent,
        t: (island.now % 100_000.0) as f32,
    };
    let e = ((h - COMPACT.height) / (EXPANDED.height - COMPACT.height)).clamp(0.0, 1.0);
    let mix = island.notice_mix.value.clamp(0.0, 1.0);
    p.compact(w, h, (1.0 - e * 3.0).clamp(0.0, 1.0) * (1.0 - mix));
    if island.expanded || e > 0.55 {
        p.expanded(w, ((e - 0.55) / 0.45).clamp(0.0, 1.0) * (1.0 - mix));
    }
    if let Some(notice) = island.notice.as_ref().or(island.leaving.as_ref()) {
        p.notice(notice, w, h, mix);
    }
    scene.push(Op::PopTransform);
    scene.push(Op::PopOpacity);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_read_like_the_original() {
        assert_eq!(duration(0.0), "0:00");
        assert_eq!(duration(75.4), "1:15");
        assert_eq!(duration(3725.0), "1:02:05");
    }

    #[test]
    fn the_controls_sit_on_one_row_around_the_middle() {
        let c = controls(372.0);
        assert_eq!(c[1].1.center(), Point::new(186.0, 128.0));
        assert_eq!(c[0].1.center().x, 114.0);
        assert_eq!(c[2].1.center().x, 258.0);
    }
}

//! The window preview gallery (`dock_window.cpp:954-1159, 1820-1856`).
//!
//! Hovering a running app for half a second opens a row of cards above it,
//! one per window: the window's title and a live picture of it. Clicking a
//! card brings that window forward; the wheel pages through more windows
//! than fit. The pointer may cross the gap between the dock and the gallery
//! within a short grace period.
//!
//! Sizes, colors and timings are the original's. Waits use host timers, so
//! nothing ticks while the pointer rests on an icon.

use lume_geometry::{Edge, Point, Rect, Size, popup_origin, space_beside};
use lume_motion::{Motion, ease_out_cubic};
use lume_platform::{
    AppWindow, Button, Host, Layer, PointerEvent, SurfaceId, SurfaceSpec, TimerId, WindowId,
};
use lume_scene::{Align, Color, ImageId, Op, Scene, TextStyle};

use crate::dock::Dock;
use crate::items::Kind;
use crate::metrics as m;

/// Hover time before the gallery opens.
pub const HOVER_DELAY: f64 = 0.5;
/// How long the gallery stays after the pointer leaves dock and gallery.
pub const LEAVE_GRACE: f64 = 0.35;
/// Opening slide: duration and distance (from the dock's side).
pub const SLIDE: f64 = 0.22;
pub const SLIDE_DISTANCE: f32 = 36.0;
/// Largest card; smaller when the screen is.
pub const CARD: Size = Size {
    width: 216.0,
    height: 170.0,
};
pub const CARD_GAP: f32 = 12.0;
const INSET: f32 = 8.0;
const IMAGE_TOP: f32 = 40.0;
const MAX_COLUMNS: usize = 5;
const MAX_ROWS: usize = 3;
/// Distance from the work area's edges and from the dock.
const MARGIN: f32 = 8.0;
/// Windows listed per program.
pub const MAX_WINDOWS: usize = 48;
const EMPTY_TITLE: &str = "点击打开窗口";

const CARD_FILL: Color = Color::rgb(0xf4, 0xf6, 0xf9);
const CARD_BORDER: Color = Color::rgba(0x18, 0x1c, 0x24, 0x1a);
const TITLE_INK: Color = Color::rgb(0x1c, 0x22, 0x2b);
const IMAGE_FILL: Color = Color::rgb(0x27, 0x2b, 0x30);
const EMPTY_FILL: Color = Color::rgb(0xe3, 0xe8, 0xef);
const CLOSE_SIZE: f32 = 22.0;

type ItemKey = (Kind, String);

/// How cards are arranged for a given amount of room.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    pub card: Size,
    pub columns: usize,
    /// Cards per page (columns × rows that fit).
    pub page: usize,
}

/// Cards for `count` windows in `room` (DIPs); `None` if not even one fits.
pub fn grid(count: usize, room: Size) -> Option<Grid> {
    if count == 0 || room.width < 64.0 || room.height < IMAGE_TOP + INSET + 24.0 {
        return None;
    }
    let card = Size::new(CARD.width.min(room.width), CARD.height.min(room.height));
    let fit = |room: f32, card: f32, max: usize| {
        (((room + CARD_GAP) / (card + CARD_GAP)) as usize).clamp(1, max)
    };
    let columns = count.min(fit(room.width, card.width, MAX_COLUMNS));
    let rows = fit(room.height, card.height, MAX_ROWS);
    Some(Grid {
        card,
        columns,
        page: columns * rows,
    })
}

#[derive(Debug, Clone)]
struct Card {
    rect: Rect,
    close: Rect,
    window: WindowId,
    title: String,
    /// Where the picture goes, fitted to the window's shape; `None` draws
    /// the app icon on a plain panel (minimized or vanished windows).
    image: Option<Rect>,
    panel: Rect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PressTarget {
    Card(WindowId),
    Close(WindowId),
}

#[derive(Debug, Clone)]
struct Open {
    key: ItemKey,
    windows: Vec<AppWindow>,
    icon: Option<ImageId>,
    page: usize,
    pages: usize,
    origin: Point,
    size: Size,
    cards: Vec<Card>,
    /// Slide start; NaN until the next frame, `None` when not sliding.
    slide: Option<f64>,
    hover_card: Option<WindowId>,
    hover_close: Option<WindowId>,
    pressed: Option<PressTarget>,
}

/// Gallery state owned by a [`Dock`].
#[derive(Debug, Default)]
pub(crate) struct Gallery {
    surface: Option<SurfaceId>,
    /// The item waiting out [`HOVER_DELAY`], with its timer.
    pending: Option<(ItemKey, TimerId)>,
    leave: Option<TimerId>,
    open: Option<Open>,
    /// The pointer is over the gallery.
    inside: bool,
    scene: Scene,
}

impl Gallery {
    pub(crate) fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub(crate) fn surface(&self) -> Option<SurfaceId> {
        self.surface
    }

    /// Whether `timer` is one of the gallery's.
    pub(crate) fn owns(&self, timer: TimerId) -> bool {
        self.leave == Some(timer) || self.pending.as_ref().is_some_and(|(_, t)| *t == timer)
    }

    pub(crate) fn destroy(&mut self, host: &mut dyn Host) {
        self.close(host);
        if let Some(s) = self.surface.take() {
            host.destroy_surface(s);
        }
    }

    fn cancel_leave(&mut self, host: &mut dyn Host) {
        if let Some(t) = self.leave.take() {
            host.cancel_timer(t);
        }
    }

    fn close(&mut self, host: &mut dyn Host) {
        if let Some((_, t)) = self.pending.take() {
            host.cancel_timer(t);
        }
        self.cancel_leave(host);
        self.inside = false;
        if self.open.take().is_some() {
            if let Some(s) = self.surface {
                // An empty scene drops the compositor's window pictures.
                self.scene.clear(Size::ZERO, 1.0);
                host.present(s, &self.scene);
                host.set_visible(s, false);
            }
        }
    }
}

impl Dock {
    /// Items that open a gallery: running apps in the right-hand running
    /// section only (pinned launcher items on the left never pop previews).
    fn previewable(&self, i: usize) -> bool {
        let item = &self.items[i];
        !item.windows.is_empty() && item.kind == Kind::Running
    }

    /// Follows hover: arms the open timer, keeps or lets go of the open
    /// gallery (`SyncPreview`). Cheap; called after input and each frame.
    pub(crate) fn sync_preview(&mut self, host: &mut dyn Host) {
        let busy = self.drag.is_some() || self.drop_state().0.is_some() || !self.visible;
        let hovered = self
            .pointer
            .filter(|_| self.hover && !busy)
            .and_then(|p| self.hit(p));
        let valid = hovered.filter(|&i| self.previewable(i));
        let key = valid.map(|i| self.items[i].key());
        let g = &mut self.gallery;
        if key.is_some()
            && (g.open.as_ref().map(|o| &o.key) == key.as_ref()
                || g.pending.as_ref().map(|p| &p.0) == key.as_ref())
        {
            g.cancel_leave(host);
            return;
        }
        if hovered.is_none() && !busy && g.open.is_some() {
            if g.leave.is_none() && !g.inside {
                g.leave = Some(host.set_timer(LEAVE_GRACE));
            }
            return;
        }
        if g.open.is_none() && g.pending.is_none() && key.is_none() {
            return;
        }
        g.close(host);
        if let Some(key) = key {
            g.pending = Some((key, host.set_timer(HOVER_DELAY)));
        }
    }

    pub(crate) fn hide_preview(&mut self, host: &mut dyn Host) {
        self.gallery.close(host);
    }

    pub(crate) fn preview_open(&self) -> bool {
        self.gallery.is_open()
    }

    /// Handles one of the gallery's timers.
    pub(crate) fn preview_timer(&mut self, host: &mut dyn Host, timer: TimerId) {
        if self.gallery.leave == Some(timer) {
            self.gallery.leave = None;
            if !self.gallery.inside {
                self.hide_preview(host);
            }
            return;
        }
        let Some((key, _)) = self.gallery.pending.take() else {
            return;
        };
        let busy = self.drag.is_some() || self.drop_state().0.is_some() || !self.visible;
        let hovered = self
            .pointer
            .filter(|_| self.hover && !busy)
            .and_then(|p| self.hit(p));
        if let Some(i) = hovered.filter(|&i| self.items[i].key() == key) {
            self.show_preview(host, i);
        }
    }

    fn show_preview(&mut self, host: &mut dyn Host, i: usize) {
        let windows = self.windows_of(host, i);
        if windows.is_empty() {
            return;
        }
        let icon = host.apps().icon(&self.items[i].path, self.icon_px());
        let slide = (self.motion_pref == Motion::Full).then_some(f64::NAN);
        self.gallery.open = Some(Open {
            key: self.items[i].key(),
            windows,
            icon,
            page: 0,
            pages: 1,
            origin: Point::ZERO,
            size: Size::ZERO,
            cards: Vec::new(),
            slide,
            hover_card: None,
            hover_close: None,
            pressed: None,
        });
        if self.layout_preview(host) {
            self.present_preview(host);
            if slide.is_some() {
                self.kick(host);
            }
        }
    }

    /// The item's windows with their titles, front to back.
    fn windows_of(&self, host: &mut dyn Host, i: usize) -> Vec<AppWindow> {
        let all: Vec<AppWindow> = host
            .apps()
            .programs()
            .into_iter()
            .flat_map(|p| p.windows)
            .collect();
        self.items[i]
            .windows
            .iter()
            .filter_map(|w| all.iter().find(|a| a.id == *w).cloned())
            .take(MAX_WINDOWS)
            .collect()
    }

    /// The program list changed: drop closed windows, pick up new titles.
    pub(crate) fn refresh_preview(&mut self, host: &mut dyn Host) {
        let Some(key) = self.gallery.open.as_ref().map(|o| o.key.clone()) else {
            return;
        };
        let Some(i) = self.items.iter().position(|it| it.key() == key) else {
            self.hide_preview(host);
            return;
        };
        let windows = self.windows_of(host, i);
        if windows.is_empty() {
            self.hide_preview(host);
            return;
        }
        if let Some(open) = &mut self.gallery.open {
            open.windows = windows;
        }
        if self.layout_preview(host) {
            self.present_preview(host);
        }
    }

    /// Places the cards for the current page. Hides the gallery and returns
    /// `false` if its item is gone or nothing fits.
    fn layout_preview(&mut self, host: &mut dyn Host) -> bool {
        let Some(open) = &self.gallery.open else {
            return false;
        };
        let (Some(i), Some(monitor)) = (
            self.items.iter().position(|it| it.key() == open.key),
            self.monitor.as_ref(),
        ) else {
            self.hide_preview(host);
            return false;
        };
        let size = m::ICON * self.motion[i].scale.value;
        let r = self.icon_rect(i);
        let anchor = self.frame.to_screen(self.frame.rect(Rect::new(
            r.x(),
            m::HEADROOM.min(m::BASELINE - size),
            size,
            m::BAR.max(size),
        )));
        let w = monitor.work_area;
        let work = Rect::new(
            w.x() + MARGIN,
            w.y() + MARGIN,
            (w.width() - 2.0 * MARGIN).max(0.0),
            (w.height() - 2.0 * MARGIN).max(0.0),
        );
        let edge = self.frame.edge;
        let space = space_beside(work, anchor, edge, MARGIN);
        let count = open.windows.len();
        let Some(grid) = grid(count, space.size) else {
            self.hide_preview(host);
            return false;
        };
        let pages = count.div_ceil(grid.page);
        let page = open.page.min(pages - 1);
        let begin = page * grid.page;
        let shown = grid.page.min(count - begin);
        let rows = shown.div_ceil(grid.columns);
        let step = Size::new(grid.card.width + CARD_GAP, grid.card.height + CARD_GAP);
        let size = Size::new(
            grid.columns as f32 * step.width - CARD_GAP,
            rows as f32 * step.height - CARD_GAP,
        );
        let origin = popup_origin(space, anchor, edge, size);
        let cards = (0..shown)
            .map(|n| {
                let window = &open.windows[begin + n];
                let rect = Rect::new(
                    (n % grid.columns) as f32 * step.width,
                    (n / grid.columns) as f32 * step.height,
                    grid.card.width,
                    grid.card.height,
                );
                let panel = Rect::new(
                    rect.x() + INSET,
                    rect.y() + IMAGE_TOP,
                    rect.width() - 2.0 * INSET,
                    rect.height() - IMAGE_TOP - INSET,
                );
                // Show live DWM thumbnails for minimized windows too (DWM keeps
                // their last rendered frame in VRAM, matching Windows taskbar).
                let image = host
                    .apps()
                    .window_size(window.id)
                    .filter(|s| s.width > 0.0 && s.height > 0.0)
                    .map(|s| {
                        let fit = (panel.width() / s.width).min(panel.height() / s.height);
                        let (w, h) = (s.width * fit, s.height * fit);
                        Rect::new(
                            panel.x() + (panel.width() - w) / 2.0,
                            panel.y() + (panel.height() - h) / 2.0,
                            w,
                            h,
                        )
                    });
                let title = if window.title.trim().is_empty() {
                    EMPTY_TITLE.to_owned()
                } else {
                    window.title.clone()
                };
                let close = Rect::new(
                    rect.right() - INSET - CLOSE_SIZE,
                    rect.y() + (IMAGE_TOP - CLOSE_SIZE) / 2.0,
                    CLOSE_SIZE,
                    CLOSE_SIZE,
                );
                Card {
                    rect,
                    close,
                    window: window.id,
                    title,
                    image,
                    panel,
                }
            })
            .collect();
        let Some(open) = &mut self.gallery.open else {
            return false;
        };
        open.page = page;
        open.pages = pages;
        open.origin = origin;
        open.size = size;
        open.cards = cards;
        true
    }

    /// Draws and places the gallery for the current slide position.
    fn present_preview(&mut self, host: &mut dyn Host) {
        let Some(open) = &self.gallery.open else {
            return;
        };
        let progress = match open.slide {
            Some(t) if !t.is_nan() => ((self.now - t) / SLIDE).clamp(0.0, 1.0) as f32,
            Some(_) => 0.0,
            None => 1.0,
        };
        let alpha = ease_out_cubic(progress);
        let offset = SLIDE_DISTANCE * (1.0 - alpha);
        let o = open.origin;
        let at = match self.frame.edge {
            Edge::Top => Point::new(o.x, o.y - offset),
            Edge::Left => Point::new(o.x - offset, o.y),
            Edge::Right => Point::new(o.x + offset, o.y),
            Edge::Bottom => Point::new(o.x, o.y + offset),
        };
        let bounds = Rect::new(at.x, at.y, open.size.width, open.size.height);
        let hit: Vec<Rect> = open.cards.iter().map(|c| c.rect).collect();

        let s = &mut self.gallery.scene;
        s.clear(open.size, 1.0);
        let icon = open.icon;
        let cards = &open.cards;
        let hover_card = open.hover_card;
        let hover_close = open.hover_close;
        s.with_opacity(alpha, |s| {
            for card in cards {
                draw_card(
                    s,
                    card,
                    icon,
                    alpha,
                    hover_card == Some(card.window),
                    hover_close == Some(card.window),
                );
            }
        });

        let surface = match self.gallery.surface {
            Some(id) => {
                host.set_bounds(id, bounds);
                Some(id)
            }
            None => host
                .create_surface(SurfaceSpec {
                    name: "dock-preview",
                    layer: Layer::Overlay,
                    bounds,
                    input: true,
                    accepts_drops: false,
                    keyboard: false,
                })
                .ok(),
        };
        self.gallery.surface = surface;
        if let Some(id) = surface {
            host.set_hit_region(id, &hit);
            host.present(id, &self.gallery.scene);
            host.set_visible(id, true);
        }
    }

    /// Advances the opening slide; returns whether it still moves.
    pub(crate) fn preview_frame(&mut self, host: &mut dyn Host) -> bool {
        let now = self.now;
        let Some(open) = &mut self.gallery.open else {
            return false;
        };
        let Some(start) = &mut open.slide else {
            return false;
        };
        if start.is_nan() {
            *start = now;
        }
        let done = now - *start >= SLIDE;
        self.present_preview(host);
        if done {
            if let Some(open) = &mut self.gallery.open {
                open.slide = None;
            }
        }
        !done
    }

    /// Pointer input on the gallery surface.
    pub(crate) fn preview_pointer(&mut self, host: &mut dyn Host, p: Point, event: PointerEvent) {
        let hit_close = self.gallery.open.as_ref().and_then(|o| {
            o.cards
                .iter()
                .find(|c| c.close.contains(p))
                .map(|c| c.window)
        });
        let hit_card = self.gallery.open.as_ref().and_then(|o| {
            o.cards
                .iter()
                .find(|c| c.rect.contains(p))
                .map(|c| c.window)
        });
        match event {
            PointerEvent::Move => {
                self.gallery.inside = true;
                self.gallery.cancel_leave(host);
                let changed = self.gallery.open.as_mut().is_some_and(|o| {
                    let c = o.hover_card != hit_card || o.hover_close != hit_close;
                    o.hover_card = hit_card;
                    o.hover_close = hit_close;
                    c
                });
                if changed {
                    self.present_preview(host);
                }
            }
            PointerEvent::Leave | PointerEvent::Cancel => {
                self.gallery.inside = false;
                let changed = self.gallery.open.as_mut().is_some_and(|o| {
                    let c = o.hover_card.is_some() || o.hover_close.is_some();
                    o.hover_card = None;
                    o.hover_close = None;
                    o.pressed = None;
                    c
                });
                if changed {
                    self.present_preview(host);
                }
                if self.gallery.open.is_some() && self.gallery.leave.is_none() {
                    self.gallery.leave = Some(host.set_timer(LEAVE_GRACE));
                }
            }
            PointerEvent::Down(Button::Primary) => {
                if let Some(open) = &mut self.gallery.open {
                    open.pressed = hit_close
                        .map(PressTarget::Close)
                        .or_else(|| hit_card.map(PressTarget::Card));
                }
            }
            PointerEvent::Up(Button::Primary) => {
                let pressed = self.gallery.open.as_mut().and_then(|o| o.pressed.take());
                match pressed {
                    Some(PressTarget::Close(w)) if hit_close == Some(w) => {
                        host.apps().close(w);
                        self.drop_preview_window(host, w);
                    }
                    Some(PressTarget::Card(w)) if hit_card == Some(w) => {
                        self.hide_preview(host);
                        self.requests.push(crate::DockRequest::HideOverlays);
                        let _ = host.apps().focus(w);
                    }
                    _ => {}
                }
            }
            PointerEvent::Up(Button::Secondary | Button::Middle) => {
                if let Some(w) = hit_card {
                    host.apps().close(w);
                    self.drop_preview_window(host, w);
                }
            }
            PointerEvent::Scroll { dy, .. } if dy != 0.0 => {
                let Some(open) = &mut self.gallery.open else {
                    return;
                };
                let page = if dy < 0.0 {
                    (open.page + 1).min(open.pages - 1)
                } else {
                    open.page.saturating_sub(1)
                };
                if page != open.page {
                    open.page = page;
                    if self.layout_preview(host) {
                        self.present_preview(host);
                    }
                }
            }
            _ => {}
        }
    }

    fn drop_preview_window(&mut self, host: &mut dyn Host, w: WindowId) {
        let empty = if let Some(open) = &mut self.gallery.open {
            open.windows.retain(|win| win.id != w);
            open.windows.is_empty()
        } else {
            false
        };
        if empty {
            self.hide_preview(host);
        } else if self.layout_preview(host) {
            self.present_preview(host);
        }
    }
}

fn draw_card(
    s: &mut Scene,
    card: &Card,
    icon: Option<ImageId>,
    alpha: f32,
    hovered: bool,
    close_hovered: bool,
) {
    let r = card.rect;
    s.push(Op::RoundedRect {
        rect: r,
        radius: 12.0,
        fill: if hovered {
            Color::rgb(0xff, 0xff, 0xff).with_alpha(0.98)
        } else {
            CARD_FILL.with_alpha(0.96)
        },
    });
    s.push(Op::Stroke {
        rect: r.outset(-0.5),
        radius: 11.5,
        width: 1.0,
        color: CARD_BORDER,
        dashed: false,
    });
    let mut title_left = INSET;
    if let Some(image) = icon {
        s.push(Op::Image {
            rect: Rect::new(r.x() + INSET, r.y() + 12.0, 16.0, 16.0),
            image,
        });
        title_left += 22.0;
    }
    let title_right = card.close.x() - 4.0;
    s.push(Op::Text {
        rect: Rect::new(
            r.x() + title_left,
            r.y() + 4.0,
            (title_right - (r.x() + title_left)).max(16.0),
            32.0,
        ),
        text: card.title.clone(),
        style: TextStyle {
            size: 13.5,
            weight: 500,
            color: TITLE_INK,
            align: Align::Start,
            ..TextStyle::default()
        },
    });
    // Close ("×") button at top-right of every card.
    let cb = card.close;
    let close_bg = if close_hovered {
        Color::rgb(0xe5, 0x39, 0x35)
    } else if hovered {
        Color::rgba(0x18, 0x1c, 0x24, 0x18)
    } else {
        Color::rgba(0x18, 0x1c, 0x24, 0x0b)
    };
    let close_fg = if close_hovered {
        Color::WHITE
    } else {
        Color::rgb(0x4a, 0x52, 0x60)
    };
    s.push(Op::RoundedRect {
        rect: cb,
        radius: cb.width() / 2.0,
        fill: close_bg,
    });
    let c = cb.center();
    let d = 4.2;
    for (a, b) in [
        (Point::new(c.x - d, c.y - d), Point::new(c.x + d, c.y + d)),
        (Point::new(c.x + d, c.y - d), Point::new(c.x - d, c.y + d)),
    ] {
        s.push(Op::Line {
            from: a,
            to: b,
            width: 1.6,
            color: close_fg,
            round: true,
        });
    }
    if let Some(rect) = card.image {
        s.push(Op::RoundedRect {
            rect,
            radius: 6.0,
            fill: IMAGE_FILL,
        });
        s.push(Op::Thumbnail {
            rect,
            window: card.window.0,
            opacity: alpha,
        });
    } else {
        let p = card.panel;
        s.push(Op::RoundedRect {
            rect: p,
            radius: 6.0,
            fill: EMPTY_FILL,
        });
        if let Some(image) = icon {
            let side = 48.0f32.min(p.width()).min(p.height());
            s.push(Op::Image {
                rect: Rect::from_center(p.center(), Size::square(side)),
                image,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_fits_the_room() {
        let wide = grid(3, Size::new(1900.0, 800.0)).unwrap();
        assert_eq!((wide.columns, wide.page), (3, 9));
        assert_eq!(wide.card, CARD);
        let many = grid(40, Size::new(1900.0, 800.0)).unwrap();
        assert_eq!((many.columns, many.page), (5, 15));
        let narrow = grid(4, Size::new(150.0, 100.0)).unwrap();
        assert_eq!(narrow.card, Size::new(150.0, 100.0));
        assert_eq!(narrow.page, 1);
        assert!(grid(2, Size::new(50.0, 400.0)).is_none());
        assert!(grid(0, Size::new(900.0, 400.0)).is_none());
    }

    #[test]
    fn popups_sit_against_the_dock() {
        let work = Rect::new(8.0, 8.0, 1904.0, 1016.0);
        let anchor = Rect::new(900.0, 850.0, 60.0, 100.0);
        let space = space_beside(work, anchor, Edge::Bottom, 8.0);
        assert_eq!(space.bottom(), 842.0);
        let at = popup_origin(space, anchor, Edge::Bottom, Size::new(444.0, 170.0));
        assert_eq!(at, Point::new(930.0 - 222.0, 842.0 - 170.0));
        // Clamped at the screen edge.
        let left = Rect::new(0.0, 850.0, 60.0, 100.0);
        let at = popup_origin(space, left, Edge::Bottom, Size::new(444.0, 170.0));
        assert_eq!(at.x, 8.0);
    }
}

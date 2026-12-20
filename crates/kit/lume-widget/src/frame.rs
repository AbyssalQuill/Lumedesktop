//! One widget's frame: dragging it with snapping, resizing it from its
//! edges and corners with the matching cursor, and the blue guides on the
//! edges that caught (`native_clock_window.cpp`, `widget_snap_protocol.h`).
//! The widget decides what a resize means for it (a size, or a scale in
//! 10 % steps) and answers with [`Frame::resize_to`].

use lume_geometry::{Point, Rect, Size, Vector};
use lume_platform::{Button, Cursor, Host, PointerEvent, SurfaceId, TimerId};

use crate::board::Board;
use crate::edges::{BOTTOM, LEFT, RIGHT, TOP};
use crate::place;
use crate::snap::{self, SnapState};

/// How a widget may be resized from its edges.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Resize {
    #[default]
    No,
    /// In proportion (the time strip): the widget turns the factor into
    /// its own scale steps.
    Scale,
    /// Width and height on their own (cards, panels).
    Free,
}

/// What the widget needs to know about it right now.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Options {
    pub locked: bool,
    pub resize: Resize,
    /// The body's corner radius: corners take a larger grip.
    pub radius: f32,
}

/// What a pointer event did.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Outcome {
    Nothing,
    /// Pressed on the body without starting anything (locked, or a click
    /// the widget may want).
    Pressed,
    /// Released where it was pressed, without moving.
    Clicked(Point),
    /// Moved during a drag; already placed.
    Moved,
    /// A drag ended somewhere new: save [`Frame::bounds`].
    Dropped,
    /// A resize wants this proportion of the starting size (`factor`) or
    /// this free size; answer with [`Frame::resize_to`].
    Resizing {
        factor: f32,
        size: Size,
    },
    /// A resize ended at a new size: save it.
    Resized,
    /// A gesture was undone (Esc, capture lost): back where it started.
    Cancelled,
    /// The context menu was asked for, at this point of the surface.
    Menu(Point),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Gesture {
    Drag {
        grab: Vector,
        start: Rect,
        moved: bool,
    },
    Resize {
        edges: u8,
        start: Rect,
        from: Point,
    },
}

/// Guides linger this long after a drag ends.
const LINGER: f64 = 0.26;
const GUIDE: f32 = 2.0;
/// macOS blue, the original's premultiplied `0xe60977e6`.
pub const GUIDE_COLOR: lume_scene::Color = lume_scene::Color::rgba(10, 132, 255, 230);

#[derive(Debug)]
pub struct Frame {
    key: u32,
    bounds: Rect,
    gesture: Option<Gesture>,
    snap: SnapState,
    guides: u8,
    partners: Vec<(u32, u8)>,
    linger: Option<TimerId>,
    cursor: Cursor,
}

impl Frame {
    pub fn new(key: u32, bounds: Rect) -> Self {
        Self {
            key,
            bounds,
            gesture: None,
            snap: SnapState::default(),
            guides: 0,
            partners: Vec::new(),
            linger: None,
            cursor: Cursor::Arrow,
        }
    }

    pub fn key(&self) -> u32 {
        self.key
    }

    /// Where the widget is (during a gesture, where it is being shown).
    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    pub fn busy(&self) -> bool {
        self.gesture.is_some()
    }

    /// The edges to draw guides on: those this widget caught, and those
    /// another widget caught on it.
    pub fn guides(&self, board: &Board) -> u8 {
        self.guides | board.lit(self.key)
    }

    /// Puts the widget at `rect` (from its settings, or a menu's 居中).
    /// Ends any gesture.
    pub fn place(
        &mut self,
        host: &mut dyn Host,
        board: &mut Board,
        surface: Option<SurfaceId>,
        rect: Rect,
    ) {
        self.gesture = None;
        self.bounds = rect;
        if let Some(s) = surface {
            host.set_bounds(s, rect);
        }
        board.place(self.key, surface.map(|_| rect));
    }

    /// Takes the widget off the board (closed or hidden).
    pub fn remove(&mut self, host: &mut dyn Host, board: &mut Board) {
        self.gesture = None;
        self.clear_guides(host, board);
        board.place(self.key, None);
    }

    pub fn pointer(
        &mut self,
        host: &mut dyn Host,
        board: &mut Board,
        surface: SurfaceId,
        event: PointerEvent,
        at: Point,
        options: Options,
    ) -> Outcome {
        match (event, self.gesture) {
            (PointerEvent::Move, None) => {
                let edges = if options.locked || options.resize == Resize::No {
                    0
                } else {
                    self.edges_at(at, options.radius)
                };
                self.show_cursor(host, surface, cursor_for(edges));
                Outcome::Nothing
            }
            (PointerEvent::Leave, None) => {
                self.show_cursor(host, surface, Cursor::Arrow);
                Outcome::Nothing
            }
            (PointerEvent::Down(Button::Primary), None) => {
                let Some(cursor) = host.cursor() else {
                    return Outcome::Pressed;
                };
                if options.locked {
                    return Outcome::Pressed;
                }
                let edges = if options.resize == Resize::No {
                    0
                } else {
                    self.edges_at(at, options.radius)
                };
                self.cancel_linger(host);
                self.gesture = Some(if edges == 0 {
                    Gesture::Drag {
                        grab: cursor - self.bounds.origin,
                        start: self.bounds,
                        moved: false,
                    }
                } else {
                    Gesture::Resize {
                        edges,
                        start: self.bounds,
                        from: cursor,
                    }
                });
                self.snap = SnapState::default();
                Outcome::Pressed
            }
            (PointerEvent::Move, Some(Gesture::Drag { grab, start, .. })) => {
                let Some(cursor) = host.cursor() else {
                    return Outcome::Nothing;
                };
                let monitors = host.monitors();
                let wanted = Rect {
                    origin: Point::new(cursor.x - grab.dx, cursor.y - grab.dy),
                    size: start.size,
                };
                let wanted = place::reachable(&monitors, wanted);
                let work = place::work_area(&monitors, wanted).unwrap_or(wanted);
                let (keys, others) = board.others(self.key);
                let rect = snap::resolve_move(wanted, &others, work, &mut self.snap);
                let partners: Vec<(u32, u8)> =
                    self.snap.partners().map(|(i, e)| (keys[i], e)).collect();
                self.show_guides(board, self.snap.edges(), partners);
                self.gesture = Some(Gesture::Drag {
                    grab,
                    start,
                    moved: true,
                });
                if rect != self.bounds {
                    self.bounds = rect;
                    host.set_bounds(surface, rect);
                }
                Outcome::Moved
            }
            (PointerEvent::Move, Some(Gesture::Resize { edges, start, from })) => {
                let Some(cursor) = host.cursor() else {
                    return Outcome::Nothing;
                };
                let (dx, dy) = (cursor.x - from.x, cursor.y - from.y);
                let ox = if edges & LEFT != 0 {
                    -dx
                } else if edges & RIGHT != 0 {
                    dx
                } else {
                    0.0
                };
                let oy = if edges & TOP != 0 {
                    -dy
                } else if edges & BOTTOM != 0 {
                    dy
                } else {
                    0.0
                };
                let (w, h) = (start.width(), start.height());
                // A corner scales along the diagonal; an edge along itself.
                let factor = if ox != 0.0 && oy != 0.0 {
                    1.0 + (ox * w + oy * h) / (w * w + h * h)
                } else {
                    1.0 + ox / w + oy / h
                };
                Outcome::Resizing {
                    factor,
                    size: Size::new(w + ox, h + oy),
                }
            }
            (PointerEvent::Up(Button::Primary), Some(Gesture::Drag { start, moved, .. })) => {
                self.gesture = None;
                if moved && self.bounds != start {
                    board.place(self.key, Some(self.bounds));
                    self.linger(host);
                    Outcome::Dropped
                } else {
                    self.clear_guides(host, board);
                    Outcome::Clicked(at)
                }
            }
            (PointerEvent::Up(Button::Primary), Some(Gesture::Resize { start, .. })) => {
                self.gesture = None;
                self.clear_guides(host, board);
                if self.bounds == start {
                    Outcome::Nothing
                } else {
                    board.place(self.key, Some(self.bounds));
                    Outcome::Resized
                }
            }
            (
                PointerEvent::Cancel,
                Some(Gesture::Drag { start, .. } | Gesture::Resize { start, .. }),
            ) => {
                self.gesture = None;
                self.clear_guides(host, board);
                self.bounds = start;
                host.set_bounds(surface, start);
                Outcome::Cancelled
            }
            (PointerEvent::Up(Button::Secondary), None) => Outcome::Menu(at),
            _ => Outcome::Nothing,
        }
    }

    /// Shows a resize at `size`, kept to the edge opposite the one being
    /// dragged. Ignored outside a resize.
    pub fn resize_to(
        &mut self,
        host: &mut dyn Host,
        board: &mut Board,
        surface: SurfaceId,
        size: Size,
    ) {
        let Some(Gesture::Resize { edges, start, .. }) = self.gesture else {
            return;
        };
        let x = if edges & LEFT != 0 {
            start.right() - size.width
        } else {
            start.x()
        };
        let y = if edges & TOP != 0 {
            start.bottom() - size.height
        } else {
            start.y()
        };
        let rect = Rect::new(x, y, size.width, size.height);
        let (keys, others) = board.others(self.key);
        let caught = snap::detect_resize(rect, edges, &others);
        let partners = caught.partners().map(|(i, e)| (keys[i], e)).collect();
        self.show_guides(board, caught.edges(), partners);
        if rect != self.bounds {
            self.bounds = rect;
            host.set_bounds(surface, rect);
        }
    }

    /// A timer fired: `true` when it was this frame's and the guides went.
    pub fn timer(&mut self, host: &mut dyn Host, board: &mut Board, id: TimerId) -> bool {
        if self.linger != Some(id) {
            return false;
        }
        self.linger = None;
        self.clear_guides(host, board);
        true
    }

    fn edges_at(&self, at: Point, radius: f32) -> u8 {
        const EDGE: f32 = 8.0;
        let (w, h) = (self.bounds.width(), self.bounds.height());
        if at.x < 0.0 || at.y < 0.0 || at.x >= w || at.y >= h {
            return 0;
        }
        // Rounded corners need a grip that reaches their solid part.
        let corner = (12.0 + radius * 0.3).ceil();
        let horizontal = if at.x < corner {
            LEFT
        } else if at.x >= w - corner {
            RIGHT
        } else {
            0
        };
        let vertical = if at.y < corner {
            TOP
        } else if at.y >= h - corner {
            BOTTOM
        } else {
            0
        };
        if horizontal != 0 && vertical != 0 {
            return horizontal | vertical;
        }
        if at.x < EDGE {
            LEFT
        } else if at.x >= w - EDGE {
            RIGHT
        } else if at.y < EDGE {
            TOP
        } else if at.y >= h - EDGE {
            BOTTOM
        } else {
            0
        }
    }

    fn show_cursor(&mut self, host: &mut dyn Host, surface: SurfaceId, cursor: Cursor) {
        if cursor != self.cursor {
            self.cursor = cursor;
            host.set_cursor(surface, cursor);
        }
    }

    fn show_guides(&mut self, board: &mut Board, own: u8, partners: Vec<(u32, u8)>) {
        self.guides = own;
        for (key, _) in &self.partners {
            if !partners.iter().any(|(k, _)| k == key) {
                board.light(*key, 0);
            }
        }
        // Two catches on one widget light both of its edges.
        let mut merged: Vec<(u32, u8)> = Vec::new();
        for (key, edge) in partners {
            match merged.iter_mut().find(|(k, _)| *k == key) {
                Some((_, e)) => *e |= edge,
                None => merged.push((key, edge)),
            }
        }
        for (key, edges) in &merged {
            board.light(*key, *edges);
        }
        self.partners = merged;
    }

    fn clear_guides(&mut self, host: &mut dyn Host, board: &mut Board) {
        self.cancel_linger(host);
        self.show_guides(board, 0, Vec::new());
    }

    fn linger(&mut self, host: &mut dyn Host) {
        self.cancel_linger(host);
        if self.guides != 0 || !self.partners.is_empty() {
            self.linger = Some(host.set_timer(LINGER));
        }
    }

    fn cancel_linger(&mut self, host: &mut dyn Host) {
        if let Some(t) = self.linger.take() {
            host.cancel_timer(t);
        }
    }
}

fn cursor_for(edges: u8) -> Cursor {
    match edges {
        0 => Cursor::Arrow,
        e if e == TOP | LEFT || e == BOTTOM | RIGHT => Cursor::ResizeNwse,
        e if e == TOP | RIGHT || e == BOTTOM | LEFT => Cursor::ResizeNesw,
        e if e & (TOP | BOTTOM) != 0 => Cursor::ResizeNs,
        _ => Cursor::ResizeEw,
    }
}

/// The guides as scene lines along `edges` of a `size` widget.
pub fn draw_guides(scene: &mut lume_scene::Scene, size: Size, edges: u8) {
    let (w, h, g) = (size.width, size.height, GUIDE);
    let mut bar = |x: f32, y: f32, width: f32, height: f32| {
        scene.push(lume_scene::Op::RoundedRect {
            rect: Rect::new(x, y, width, height),
            radius: 0.0,
            fill: GUIDE_COLOR,
        });
    };
    if edges & LEFT != 0 {
        bar(0.0, 0.0, g, h);
    }
    if edges & RIGHT != 0 {
        bar(w - g, 0.0, g, h);
    }
    if edges & TOP != 0 {
        bar(0.0, 0.0, w, g);
    }
    if edges & BOTTOM != 0 {
        bar(0.0, h - g, w, g);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lume_platform::headless::HeadlessHost;
    use lume_platform::{Layer, SurfaceSpec};

    fn surface(host: &mut HeadlessHost, rect: Rect) -> SurfaceId {
        host.create_surface(SurfaceSpec {
            name: "w",
            layer: Layer::Desktop,
            bounds: rect,
            input: true,
            accepts_drops: false,
            keyboard: false,
        })
        .unwrap()
    }

    #[test]
    fn drags_snap_light_the_partner_and_linger() {
        let mut host = HeadlessHost::new();
        let mut board = Board::default();
        board.place(9, Some(Rect::new(500.0, 300.0, 200.0, 200.0)));
        let start = Rect::new(100.0, 100.0, 100.0, 100.0);
        let s = surface(&mut host, start);
        let mut f = Frame::new(1, start);
        f.place(&mut host, &mut board, Some(s), start);
        let opts = Options::default();
        host.cursor = Some(Point::new(150.0, 150.0));
        f.pointer(
            &mut host,
            &mut board,
            s,
            PointerEvent::Down(Button::Primary),
            Point::new(50.0, 50.0),
            opts,
        );
        host.cursor = Some(Point::new(760.0, 352.0));
        assert_eq!(
            f.pointer(
                &mut host,
                &mut board,
                s,
                PointerEvent::Move,
                Point::ZERO,
                opts
            ),
            Outcome::Moved
        );
        assert_eq!(f.bounds(), Rect::new(708.0, 300.0, 100.0, 100.0));
        assert_eq!(host.surfaces[&s].spec.bounds, f.bounds());
        assert_eq!(f.guides(&board), LEFT | TOP);
        assert_eq!(board.lit(9), RIGHT | TOP);
        assert_eq!(
            f.pointer(
                &mut host,
                &mut board,
                s,
                PointerEvent::Up(Button::Primary),
                Point::ZERO,
                opts
            ),
            Outcome::Dropped
        );
        let (&timer, _) = host.timers.iter().next_back().unwrap();
        assert!(f.timer(&mut host, &mut board, timer));
        assert_eq!((f.guides(&board), board.lit(9)), (0, 0));
    }

    #[test]
    fn resizes_from_the_corner_keep_the_far_corner() {
        let mut host = HeadlessHost::new();
        let mut board = Board::default();
        let start = Rect::new(100.0, 100.0, 200.0, 100.0);
        let s = surface(&mut host, start);
        let mut f = Frame::new(1, start);
        let opts = Options {
            resize: Resize::Scale,
            ..Options::default()
        };
        // Hovering the top-left corner shows the diagonal cursor.
        f.pointer(
            &mut host,
            &mut board,
            s,
            PointerEvent::Move,
            Point::new(3.0, 3.0),
            opts,
        );
        assert_eq!(host.cursors[&s], Cursor::ResizeNwse);
        host.cursor = Some(Point::new(103.0, 103.0));
        f.pointer(
            &mut host,
            &mut board,
            s,
            PointerEvent::Down(Button::Primary),
            Point::new(3.0, 3.0),
            opts,
        );
        host.cursor = Some(Point::new(83.0, 93.0));
        let Outcome::Resizing { factor, .. } = f.pointer(
            &mut host,
            &mut board,
            s,
            PointerEvent::Move,
            Point::ZERO,
            opts,
        ) else {
            panic!("resizing");
        };
        // (20·200 + 10·100) / (200² + 100²) = 0.1
        assert!((factor - 1.1).abs() < 1e-6);
        f.resize_to(&mut host, &mut board, s, Size::new(220.0, 110.0));
        assert_eq!(f.bounds(), Rect::new(80.0, 90.0, 220.0, 110.0));
        assert_eq!(
            f.pointer(
                &mut host,
                &mut board,
                s,
                PointerEvent::Up(Button::Primary),
                Point::ZERO,
                opts
            ),
            Outcome::Resized
        );
        // Locked: no cursor, no gesture.
        let locked = Options {
            locked: true,
            ..opts
        };
        f.pointer(
            &mut host,
            &mut board,
            s,
            PointerEvent::Move,
            Point::new(3.0, 3.0),
            locked,
        );
        assert_eq!(host.cursors[&s], Cursor::Arrow);
        assert_eq!(
            f.pointer(
                &mut host,
                &mut board,
                s,
                PointerEvent::Down(Button::Primary),
                Point::new(3.0, 3.0),
                locked
            ),
            Outcome::Pressed
        );
        assert!(!f.busy());
    }
}

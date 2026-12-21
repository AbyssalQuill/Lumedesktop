//! The launchpad's geometry in panel DIPs (`launchpad_window.cpp`, **L**),
//! and where the panel goes on screen.

use lume_geometry::{Edge, Rect, Size, popup_origin, space_beside};

/// The panel at 100 % (L:1066 `PreferredWidth`/`PreferredHeight`).
pub const PANEL: Size = Size {
    width: 900.0,
    height: 540.0,
};
pub const RADIUS: f32 = 32.0;
/// Icon side at 100 % icon scale (L:46).
pub const ICON: f32 = 52.0;
pub const LABEL_SIZE: f32 = 12.0;
pub const LABEL_HEIGHT: f32 = 18.0;
pub const MAX_COLUMNS: usize = 7;
pub const MAX_ROWS: usize = 3;
/// The dock's collection popup at its full size (L:1092).
pub const POPUP: Size = Size {
    width: 390.0,
    height: 400.0,
};
/// Smallest popup the original agrees to open.
pub const POPUP_MIN: f32 = 280.0;
/// Smallest panel the original agrees to open (L:1087).
pub const MIN: Size = Size {
    width: 480.0,
    height: 320.0,
};
/// Space kept to the dock and the work area's edges (L:1068).
pub const GAP: f32 = 16.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    pub size: Size,
    pub search: Rect,
    /// Where the query text goes inside `search`.
    pub text: Rect,
    pub add: Rect,
    pub grid: Rect,
    pub columns: usize,
    pub rows: usize,
    /// "n / m" between the chevrons.
    pub page: Rect,
    pub previous: Rect,
    pub next: Rect,
    /// The collection view's back button (off-panel in the main view).
    pub back: Rect,
    /// The collection view's title (off-panel in the main view).
    pub title: Rect,
    /// Icon side before fitting into a cell.
    pub icon: f32,
}

/// Where controls that a view does not have are parked.
const NOWHERE: Rect = Rect {
    origin: lume_geometry::Point {
        x: -1000.0,
        y: -1000.0,
    },
    size: Size {
        width: 0.0,
        height: 0.0,
    },
};

impl Layout {
    /// L:200-232 (the launchpad, not maximized).
    pub fn new(size: Size, icon_scale: u32) -> Self {
        let (w, h) = (size.width, size.height);
        let add_side = 38.0;
        let search_w = (w - 96.0 - add_side - 12.0).clamp(160.0, 640.0);
        let left = (w - search_w - 12.0 - add_side) / 2.0;
        let search = Rect::new(left, 24.0, search_w, 36.0);
        let grid = Rect::new(36.0, 80.0, w - 72.0, (h - 80.0 - 56.0).max(60.0));
        let icon = ICON * icon_scale.clamp(50, 120) as f32 / 100.0;
        Self {
            size,
            search,
            text: Rect::new(left + 40.0, 32.0, search_w - 56.0, 20.0),
            add: Rect::new(left + search_w + 12.0, 23.0, add_side, add_side),
            grid,
            columns: ((grid.width() / (icon + 32.0)) as usize).clamp(1, MAX_COLUMNS),
            rows: ((grid.height() / (icon + 38.0)) as usize).clamp(1, MAX_ROWS),
            page: Rect::new(w / 2.0 - 50.0, h - 46.0, 100.0, 30.0),
            previous: Rect::new(w / 2.0 - 96.0, h - 46.0, 30.0, 30.0),
            next: Rect::new(w / 2.0 + 66.0, h - 46.0, 30.0, 30.0),
            back: NOWHERE,
            title: NOWHERE,
            icon,
        }
    }

    /// The collection view over the same panel (L:169-187): a back
    /// button, the search beside it, a 3 × 3 grid and the title below.
    pub fn collection(size: Size, icon_scale: u32) -> Self {
        let main = Self::new(size, icon_scale);
        let (w, h) = (size.width, size.height);
        let back = Rect::new(22.0, 20.0, 38.0, 38.0);
        let x = main.search.x().max(back.right() + 16.0);
        let search = Rect::new(
            x,
            main.search.y(),
            main.search.width().min(w - x - 36.0),
            36.0,
        );
        let grid = Rect::new(w * 0.12, 74.0, w * 0.76, (h - 174.0).max(120.0));
        let page = Rect::new(w / 2.0 - 50.0, h - 82.0, 100.0, 28.0);
        Self {
            size,
            search,
            text: Rect::new(x + 40.0, 32.0, search.width() - 56.0, 20.0),
            add: NOWHERE,
            grid,
            columns: ((grid.width() / (main.icon + 32.0)) as usize).clamp(1, 3),
            rows: ((grid.height() / (main.icon + 38.0)) as usize).clamp(1, 3),
            page,
            previous: Rect::new(page.x() - 46.0, page.y() - 1.0, 30.0, 30.0),
            next: Rect::new(page.x() + 116.0, page.y() - 1.0, 30.0, 30.0),
            back,
            title: Rect::new(w / 2.0 - 120.0, h - 44.0, 240.0, 30.0),
            icon: main.icon,
        }
    }

    pub fn per_page(&self) -> usize {
        self.columns * self.rows
    }

    /// The dock's collection popup (L:239-248): the title where the
    /// search would be, a 3 × 3 grid, the pager at the bottom.
    pub fn popup(size: Size) -> Self {
        let (w, h) = (size.width, size.height);
        let page = Rect::new(w / 2.0 - 50.0, h - 40.0, 100.0, 28.0);
        let title = Rect::new(24.0, 16.0, w - 48.0, 32.0);
        Self {
            size,
            search: title,
            text: NOWHERE,
            add: NOWHERE,
            grid: Rect::new(18.0, 60.0, w - 36.0, h - 108.0),
            columns: 3,
            rows: 3,
            page,
            previous: Rect::new(page.x() - 46.0, page.y(), 30.0, 28.0),
            next: Rect::new(page.x() + 116.0, page.y(), 30.0, 28.0),
            back: NOWHERE,
            title,
            icon: ICON,
        }
    }

    /// The `i`th cell of a page (L:234).
    pub fn cell(&self, i: usize) -> Rect {
        let (cw, ch) = (
            self.grid.width() / self.columns as f32,
            self.grid.height() / self.rows as f32,
        );
        Rect::new(
            self.grid.x() + (i % self.columns) as f32 * cw,
            self.grid.y() + (i / self.columns) as f32 * ch,
            cw,
            ch,
        )
    }

    /// The icon's side in a cell (L:625).
    pub fn icon_side(&self, cell: Rect) -> f32 {
        self.icon
            .min(cell.width() - 20.0)
            .min(cell.height() - LABEL_HEIGHT - 14.0)
            .max(1.0)
    }

    /// The part of a cell that takes clicks: the icon and its label (L:254).
    pub fn hit_area(cell: Rect) -> Rect {
        Rect::new(
            cell.x() + 6.0,
            cell.y() + 4.0,
            cell.width() - 12.0,
            cell.height() - 8.0,
        )
    }

    /// The cell index nearest to `p` (L:1836, the drop slot while dragging).
    pub fn nearest(&self, p: lume_geometry::Point) -> usize {
        (0..self.per_page())
            .min_by(|&a, &b| {
                let (ca, cb) = (self.cell(a).center(), self.cell(b).center());
                ca.distance(p).total_cmp(&cb.distance(p))
            })
            .unwrap_or(0)
    }
}

/// The panel's bounds (logical pixels) next to a dock at `dock` on `edge`
/// of `work` (L:1058-1104), `scale` the launchpad size setting in percent;
/// `None` when it does not fit (the original then stays closed).
pub fn placement(work: Rect, dock: Option<Rect>, edge: Edge, scale: u32) -> Option<Rect> {
    let k = scale as f32 / 100.0;
    let (pw, ph) = (PANEL.width * k, PANEL.height * k);
    let bounds = match (edge, dock) {
        (Edge::Bottom, _) | (_, None) => {
            let below = dock.map_or(work.bottom(), Rect::y) - GAP;
            let w = pw.min(work.width() - 40.0);
            let h = ph.min(below - work.y() - GAP);
            let y = (below - h).max(work.y() + GAP);
            Rect::new(work.x() + (work.width() - w) / 2.0, y, w, h)
        }
        (edge, Some(dock)) => {
            let space = space_beside(work, dock, edge, GAP);
            let w = (space.width() - GAP).min(pw);
            let h = (space.height() - GAP).min(ph);
            let at = popup_origin(space, dock, edge, Size::new(w, h));
            Rect::new(at.x, at.y, w, h)
        }
    };
    (bounds.width() >= MIN.width && bounds.height() >= MIN.height).then_some(bounds)
}

/// The collection popup's bounds next to the dock item `item` (its icon
/// across the plate, logical pixels) on `edge` of `work` (L:1068-1100).
pub fn popup_placement(work: Rect, item: Rect, edge: Edge) -> Option<Rect> {
    let bounds = if edge == Edge::Bottom {
        let below = item.y() - GAP;
        let w = POPUP.width.min(work.width() - 40.0);
        let h = POPUP.height.min(below - work.y() - GAP);
        let x = (item.center().x - w / 2.0).clamp(
            work.x() + 12.0,
            (work.right() - w - 12.0).max(work.x() + 12.0),
        );
        Rect::new(x, (below - h).max(work.y() + GAP), w, h)
    } else {
        let space = space_beside(work, item, edge, GAP);
        let w = (space.width() - GAP).min(POPUP.width);
        let h = (space.height() - GAP).min(POPUP.height);
        let at = popup_origin(space, item, edge, Size::new(w, h));
        Rect::new(at.x, at.y, w, h)
    };
    (bounds.width() >= POPUP_MIN && bounds.height() >= POPUP_MIN).then_some(bounds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_panel_matches_the_original() {
        let l = Layout::new(PANEL, 100);
        assert_eq!(l.search, Rect::new(105.0, 24.0, 640.0, 36.0));
        assert_eq!(l.add.x(), 757.0);
        assert_eq!((l.columns, l.rows), (7, 3));
        assert_eq!(l.grid.height(), 404.0);
        let cell = l.cell(8);
        assert_eq!(
            (cell.x(), cell.y()),
            (36.0 + 828.0 / 7.0, 80.0 + 404.0 / 3.0)
        );
        assert_eq!(l.icon_side(cell), 52.0);
    }

    #[test]
    fn the_collection_view_has_a_three_by_three_grid() {
        let l = Layout::collection(PANEL, 100);
        assert_eq!((l.columns, l.rows), (3, 3));
        assert_eq!(l.grid, Rect::new(108.0, 74.0, 684.0, 366.0));
        assert_eq!(l.search.x(), 105.0);
        assert_eq!(l.title, Rect::new(330.0, 496.0, 240.0, 30.0));
    }

    #[test]
    fn the_popup_sits_over_its_dock_item() {
        let work = Rect::new(0.0, 0.0, 1920.0, 1032.0);
        let item = Rect::new(20.0, 960.0, 56.0, 62.0);
        let r = popup_placement(work, item, Edge::Bottom).unwrap();
        assert_eq!(r, Rect::new(12.0, 544.0, 390.0, 400.0));
        let l = Layout::popup(r.size);
        assert_eq!(l.grid, Rect::new(18.0, 60.0, 354.0, 292.0));
    }

    #[test]
    fn small_panels_lose_columns() {
        let l = Layout::new(Size::new(480.0, 320.0), 120);
        assert_eq!((l.columns, l.rows), (4, 1));
        assert_eq!(l.search.width(), 334.0);
    }

    #[test]
    fn sits_above_the_dock_or_beside_it() {
        let work = Rect::new(0.0, 0.0, 1920.0, 1032.0);
        let dock = Rect::new(700.0, 950.0, 520.0, 72.0);
        let r = placement(work, Some(dock), Edge::Bottom, 100).unwrap();
        assert_eq!(r, Rect::new(510.0, 934.0 - 540.0, 900.0, 540.0));
        let side = Rect::new(10.0, 300.0, 72.0, 400.0);
        let r = placement(work, Some(side), Edge::Left, 100).unwrap();
        assert_eq!(r.x(), 98.0);
        assert!(placement(Rect::new(0.0, 0.0, 500.0, 300.0), None, Edge::Bottom, 100).is_none());
    }
}

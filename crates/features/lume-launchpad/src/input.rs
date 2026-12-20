//! The launchpad's input: pointer, keys and text, menus, renaming,
//! dragging and file drops (L:2330-2600 and the session's menus,
//! `apps/shell/dock_session.cpp:1714-1960`).

use std::ops::Range;
use std::path::{Path, PathBuf};

use lume_geometry::{Point, Rect};
use lume_platform::{
    Button, DropEffect, DropEvent, Host, Key, Menu, MenuItem, Modifiers, PointerEvent, TimerId,
};
use lume_shelf::{EntryKind, path_key};

use crate::field::{Clipboard, Field};
use crate::launchpad::{Drag, Hit, Launchpad, LaunchpadRequest, MARGIN, Modal, Phase, Rename};
use crate::layout::{LABEL_HEIGHT, LABEL_SIZE, Layout};

pub(crate) const MENU_TOKEN: u32 = 0x1a;
pub(crate) const PICK_TOKEN: u32 = 0x1b;
/// A system drag out of the panel.
pub(crate) const DRAG_TOKEN: u32 = 0x1c;
/// The search text size (L:1494).
pub(crate) const FIELD_TEXT: f32 = 14.0;
const DRAG_THRESHOLD: f32 = 6.0;
const EDGE_BAND: f32 = 32.0;
const EDGE_DWELL: f64 = 0.55;

// Menu ids as in `LumeWidgetMenu.h`.
const PIN: u32 = 20;
const UNPIN: u32 = 21;
const REVEAL: u32 = 22;
const REMOVE: u32 = 23;
const ADD_FILES: u32 = 30;
const ADD_FOLDERS: u32 = 31;
const RENAME: u32 = 40;
const DELETE: u32 = 41;
const TAKE_OUT: u32 = 42;
const DOCK_ON: u32 = 44;
const DOCK_OFF: u32 = 45;
const NEW_COLLECTION: u32 = 46;

/// The host's clipboard for [`Field::key`].
struct HostClipboard<'a>(&'a mut dyn Host);

impl Clipboard for HostClipboard<'_> {
    fn text(&self) -> Option<String> {
        self.0.clipboard_text()
    }
    fn set_text(&mut self, text: &str) {
        self.0.set_clipboard_text(text);
    }
}

/// A field's text laid out in its box.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Placed {
    pub text: String,
    pub composing: Option<Range<usize>>,
    /// Where the text starts (left of the box when scrolled).
    pub x0: f32,
    pub caret_x: f32,
    pub cjk: bool,
}

/// Width of `text` as a field draws it. A zero-width space keeps the
/// renderer on the same font for an ASCII prefix as for a mixed whole (it
/// picks the CJK font for any text that is not ASCII).
pub(crate) fn text_width(host: &dyn Host, text: &str, cjk: bool, size: f32) -> f32 {
    if cjk && text.is_ascii() {
        host.measure_text(&format!("{text}\u{200B}"), size)
    } else {
        host.measure_text(text, size)
    }
}

/// Lays `field` out in `rect` at `size`, centred when it fits and
/// `center`; scrolls to keep the caret in view.
pub(crate) fn place(
    host: &dyn Host,
    field: &Field,
    rect: Rect,
    size: f32,
    center: bool,
    scroll: &mut f32,
) -> Placed {
    let (text, composing, caret) = field.display();
    let cjk = !text.is_ascii();
    let x = text_width(host, &text[..caret], cjk, size);
    let total = text_width(host, &text, cjk, size);
    let room = rect.width() - 2.0;
    let x0 = if total <= room {
        *scroll = 0.0;
        if center {
            rect.x() + (rect.width() - total) / 2.0
        } else {
            rect.x()
        }
    } else {
        if x - *scroll > room {
            *scroll = x - room;
        } else if x < *scroll {
            *scroll = x;
        }
        *scroll = scroll.min(total - room).max(0.0);
        rect.x() - *scroll
    };
    Placed {
        text,
        composing,
        x0,
        caret_x: x0 + x,
        cjk,
    }
}

/// The byte offset in `field`'s text nearest to `x`, its text starting at
/// `x0`.
fn index_at(host: &dyn Host, field: &Field, x0: f32, x: f32, size: f32) -> usize {
    let text = field.text();
    let cjk = !text.is_ascii();
    text.char_indices()
        .map(|(i, _)| i)
        .chain([text.len()])
        .min_by(|&a, &b| {
            let da = (x0 + text_width(host, &text[..a], cjk, size) - x).abs();
            let db = (x0 + text_width(host, &text[..b], cjk, size) - x).abs();
            da.total_cmp(&db)
        })
        .unwrap_or(0)
}

impl Launchpad {
    pub(crate) fn hit(&self, p: Point) -> Hit {
        let l = self.current();
        let pages = self.pages();
        let in_view = self.in_view();
        let compact = self.compact;
        if !in_view && !compact && l.add.contains(p) {
            Hit::Add
        } else if in_view && l.back.contains(p) {
            Hit::Back
        } else if pages > 1 && self.page > 0 && l.previous.contains(p) {
            Hit::Previous
        } else if pages > 1 && self.page + 1 < pages && l.next.contains(p) {
            Hit::Next
        } else if !compact && l.search.contains(p) {
            Hit::Field
        } else if let Some((slot, _)) = self
            .page_items()
            .into_iter()
            .find(|&(slot, _)| Layout::hit_area(l.cell(slot)).contains(p))
        {
            Hit::Item(slot)
        } else if Rect::new(0.0, 0.0, l.size.width, l.size.height).contains(p) {
            Hit::Panel
        } else {
            Hit::None
        }
    }

    fn slot_index(&self, slot: usize) -> Option<usize> {
        self.page_items()
            .into_iter()
            .find(|&(s, _)| s == slot)
            .map(|(_, i)| i)
    }

    /// The field typing goes to: a rename under way, else the search.
    pub(crate) fn editing(&mut self) -> &mut Field {
        match &mut self.rename {
            Some(r) => &mut r.field,
            None => &mut self.field,
        }
    }

    pub(crate) fn pointer(
        &mut self,
        host: &mut dyn Host,
        p: Point,
        event: PointerEvent,
        m: Modifiers,
    ) {
        match event {
            PointerEvent::Move => {
                if self.selecting {
                    self.select_to(host, p.x, true);
                } else if self.drag.is_some() {
                    self.drag_to(host, p);
                } else if let Some((Hit::Item(slot), from)) = self.press {
                    if p.distance(from) >= DRAG_THRESHOLD
                        && self.field.is_empty()
                        && self.rename.is_none()
                    {
                        self.begin_drag(host, slot, from, p);
                    }
                } else {
                    let hit = if self.unfolding() {
                        Hit::None
                    } else {
                        self.hit(p)
                    };
                    self.set_hover(host, hit);
                }
            }
            PointerEvent::Down(Button::Primary) => {
                if self.rename.is_some() {
                    if self.rename_rect().is_some_and(|r| r.contains(p)) {
                        self.selecting = true;
                        self.select_to(host, p.x, m.shift);
                        return;
                    }
                    self.end_rename(host, true);
                }
                let hit = self.hit(p);
                self.press = Some((hit, p));
                match hit {
                    Hit::Field => {
                        self.selecting = true;
                        self.select_to(host, p.x, m.shift);
                    }
                    Hit::Previous => self.turn(host, -1),
                    Hit::Next => self.turn(host, 1),
                    _ => {}
                }
            }
            PointerEvent::Up(Button::Primary) => {
                self.selecting = false;
                if self.drag.is_some() {
                    self.end_drag(host, true);
                    return;
                }
                let Some((pressed, _)) = self.press.take() else {
                    return;
                };
                let hit = self.hit(p);
                if hit != pressed {
                    return;
                }
                match hit {
                    Hit::Item(slot) => self.activate(host, slot),
                    Hit::Add => self.add_menu(host),
                    // The back button, or the dimmed space around the
                    // collection (L:2507).
                    Hit::Back | Hit::Panel if self.in_view() => self.close_view(host),
                    _ => {}
                }
            }
            PointerEvent::Down(Button::Secondary) => {
                if self.drag.is_some() {
                    return;
                }
                match self.hit(p) {
                    Hit::Item(slot) => {
                        if let Some(index) = self.slot_index(slot) {
                            match self.entry(index).kind.clone() {
                                EntryKind::Item(path) => self.item_menu(host, index, &path, p),
                                EntryKind::Collection { id, .. } => {
                                    self.tile_menu(host, &id, p, true);
                                }
                            }
                        }
                    }
                    // The popup's background: its collection (L:2551).
                    Hit::Panel if self.compact => {
                        if let Some(id) = self.collection_id() {
                            self.tile_menu(host, &id, p, false);
                        }
                    }
                    _ => {}
                }
            }
            PointerEvent::Scroll { dy, .. } => {
                // One page per wheel notch (L:2448).
                self.wheel += dy;
                if self.wheel.abs() >= 1.0 {
                    let delta = if self.wheel > 0.0 { -1 } else { 1 };
                    self.wheel = 0.0;
                    self.turn(host, delta);
                }
            }
            PointerEvent::Leave => {
                if self.drag.is_none() {
                    self.set_hover(host, Hit::None);
                }
            }
            PointerEvent::Cancel => {
                self.selecting = false;
                self.press = None;
                self.end_drag(host, false);
            }
            _ => {}
        }
    }

    /// Places the caret of the field being edited at `x`.
    fn select_to(&mut self, host: &mut dyn Host, x: f32, extend: bool) {
        let size = self.rename_size();
        let at = if let Some(rect) = self.rename_rect() {
            let Some(r) = &mut self.rename else { return };
            let placed = place(host, &r.field, rect, size, true, &mut r.scroll);
            index_at(host, &r.field, placed.x0, x, size)
        } else {
            let rect = self.current().text;
            let placed = place(host, &self.field, rect, FIELD_TEXT, false, &mut self.scroll);
            index_at(host, &self.field, placed.x0, x, FIELD_TEXT)
        };
        self.editing().place(at, extend);
        self.caret(host, true);
        self.redraw(host);
    }

    fn set_hover(&mut self, host: &mut dyn Host, hit: Hit) {
        if hit != self.hover {
            self.hover = hit;
            self.redraw(host);
            self.animate(host);
        }
    }

    pub(crate) fn key(&mut self, host: &mut dyn Host, key: Key, m: Modifiers) {
        let quiet = !(m.ctrl || m.alt || m.win);
        if self.rename.is_some() {
            match key {
                Key::Enter if quiet => self.end_rename(host, true),
                Key::Escape if quiet => self.end_rename(host, false),
                _ => {
                    let Some(r) = &mut self.rename else { return };
                    let outcome = r.field.key(key, m, &mut HostClipboard(host));
                    if outcome.handled {
                        self.caret(host, true);
                        self.redraw(host);
                    }
                }
            }
            return;
        }
        match key {
            Key::Escape if quiet && self.compact => self.close(host),
            Key::Escape if quiet => {
                // Clears a search first, then leaves the collection, then
                // closes (D33).
                if self.field.clear() {
                    self.edited(host);
                } else if self.in_view() {
                    self.close_view(host);
                } else {
                    self.close(host);
                }
            }
            Key::Enter if quiet && !self.field.composing() => {
                if let Some(&(slot, _)) = self.page_items().first() {
                    self.activate(host, slot);
                }
            }
            Key::PageUp => self.turn(host, -1),
            Key::PageDown => self.turn(host, 1),
            Key::Left | Key::Right if self.field.is_empty() && quiet => {
                self.turn(host, if key == Key::Left { -1 } else { 1 });
            }
            // The popup has no search field.
            _ if self.compact => {}
            _ => {
                let outcome = self.field.key(key, m, &mut HostClipboard(host));
                if outcome.changed {
                    self.edited(host);
                } else if outcome.handled {
                    self.caret(host, true);
                    self.redraw(host);
                }
            }
        }
    }

    pub(crate) fn text(&mut self, host: &mut dyn Host, text: &str) {
        if self.rename.is_some() {
            self.editing().insert(text);
            self.caret(host, true);
            self.redraw(host);
        } else if !self.compact && self.field.insert(text) {
            self.edited(host);
        }
    }

    /// The query changed: refilter from the first page.
    fn edited(&mut self, host: &mut dyn Host) {
        self.page = 0;
        self.filter();
        self.caret(host, true);
        self.redraw(host);
        self.animate(host);
    }

    /// Shows the caret and restarts its blink; points the IME at it.
    pub(crate) fn caret(&mut self, host: &mut dyn Host, on: bool) {
        self.caret_on = on;
        if let Some(t) = self.blink.take() {
            host.cancel_timer(t);
        }
        if self.phase == Phase::Open && self.focused {
            if let Some(seconds) = host.caret_blink() {
                self.blink = Some(host.set_timer(seconds));
            }
        }
        if let Some(id) = self.surface {
            if self.phase == Phase::Open {
                let caret = self.caret_rect(host);
                let at =
                    caret.map(|c| Rect::new(c.x() + MARGIN, c.y() + MARGIN, c.width(), c.height()));
                host.set_text_input(id, at);
            }
        }
    }

    /// The caret of the field being edited, panel DIPs.
    pub(crate) fn caret_rect(&mut self, host: &dyn Host) -> Option<Rect> {
        if let Some(rect) = self.rename_rect() {
            let size = self.rename_size();
            let r = self.rename.as_mut()?;
            let placed = place(host, &r.field, rect, size, true, &mut r.scroll);
            return Some(Rect::new(placed.caret_x, rect.y(), 1.0, rect.height()));
        }
        if self.compact {
            return None;
        }
        let rect = self.current().text;
        let placed = place(host, &self.field, rect, FIELD_TEXT, false, &mut self.scroll);
        Some(Rect::new(placed.caret_x, rect.y(), 1.0, rect.height()))
    }

    pub(crate) fn timer(&mut self, host: &mut dyn Host, id: TimerId) {
        if self.blink == Some(id) {
            self.blink = None;
            let on = !self.caret_on;
            self.caret(host, on);
            self.redraw(host);
        } else if let Some(d) = &mut self.drag {
            if d.edge_timer == Some(id) {
                d.edge_timer = None;
                let direction = d.edge;
                if direction != 0 {
                    d.edge_timer = Some(host.set_timer(EDGE_DWELL));
                    let at = d.at;
                    self.turn(host, direction);
                    self.drag_to(host, at);
                }
            }
        }
    }

    /// Opens what is in `slot`: launches an item (and closes), opens a
    /// collection.
    fn activate(&mut self, host: &mut dyn Host, slot: usize) {
        let Some(index) = self.slot_index(slot) else {
            return;
        };
        match self.entry(index).kind.clone() {
            EntryKind::Item(path) => {
                if let Err(e) = host.apps().launch(&path, &[]) {
                    eprintln!("[lume] launching {} failed: {e}", path.display());
                }
                self.close(host);
            }
            EntryKind::Collection { id, .. } => self.open_view(host, &id, slot, index),
        }
    }

    // ---- menus --------------------------------------------------------------

    fn show_menu(&mut self, host: &mut dyn Host, modal: Modal, at: Point, items: Vec<MenuItem>) {
        let Some(surface) = self.surface else { return };
        self.modal = Some(modal);
        let menu = Menu {
            shell_item: None,
            items,
        };
        host.show_menu(
            surface,
            Point::new(at.x + MARGIN, at.y + MARGIN),
            &menu,
            MENU_TOKEN,
        );
    }

    /// An item's menu (`LumeWidgetMenu::ShowDockItem` for the launchpad).
    fn item_menu(&mut self, host: &mut dyn Host, index: usize, path: &Path, at: Point) {
        let k = path_key(path);
        // In the popup the item is not on the dock: it is in the dock's
        // collection, so it offers to go onto the dock.
        let pinned = !self.compact && self.config.pinned.iter().any(|p| path_key(p) == k);
        let mut items = vec![
            action(
                if pinned { UNPIN } else { PIN },
                if pinned {
                    "移除图标"
                } else {
                    "固定到 Dock"
                },
            ),
            action(REVEAL, "打开所在位置"),
            MenuItem::Separator,
        ];
        items.push(if self.collection_id().is_some() {
            action(TAKE_OUT, "移出收纳")
        } else {
            action(REMOVE, "从启动台移除")
        });
        self.show_menu(host, Modal::Item(index), at, items);
    }

    /// A collection tile's menu (`ShowLaunchpadCollection`).
    fn tile_menu(&mut self, host: &mut dyn Host, id: &str, at: Point, dock_actions: bool) {
        let docked = self.config.docked.iter().any(|d| d == id);
        let mut items = vec![
            action(RENAME, "重命名"),
            MenuItem::Separator,
            action(DELETE, "删除收纳"),
        ];
        if dock_actions {
            let dock = if docked {
                action(DOCK_OFF, "从 Dock 移除")
            } else {
                action(DOCK_ON, "添加到 Dock")
            };
            items.insert(0, dock);
        }
        self.show_menu(host, Modal::Collection(id.to_owned()), at, items);
    }

    /// The add button's menu (`ShowLaunchpadAdd`, with the file or folder
    /// choice as a submenu instead of a second menu).
    fn add_menu(&mut self, host: &mut dyn Host) {
        let add = self.layout.add;
        let at = Point::new(add.x(), add.bottom() + 4.0);
        let items = vec![
            MenuItem::Submenu {
                label: "添加文件…".into(),
                items: vec![action(ADD_FILES, "文件…"), action(ADD_FOLDERS, "文件夹…")],
            },
            action(NEW_COLLECTION, "新建收纳"),
        ];
        self.show_menu(host, Modal::Add, at, items);
    }

    pub(crate) fn menu_chosen(&mut self, host: &mut dyn Host, item: Option<u32>) {
        let Some(modal) = self.modal.take() else {
            return;
        };
        match (modal, item) {
            (Modal::Item(index), Some(choice)) if index < self.shown.len() => {
                self.item_action(host, index, choice);
            }
            (Modal::Collection(id), Some(choice)) => self.tile_action(host, &id, choice),
            (Modal::Add, Some(choice @ (ADD_FILES | ADD_FOLDERS))) => {
                if let Some(surface) = self.surface {
                    self.modal = Some(Modal::Picker);
                    let folders = choice == ADD_FOLDERS;
                    let title = if folders {
                        "添加文件夹到启动台"
                    } else {
                        "添加文件到启动台"
                    };
                    host.pick_files(surface, folders, title, PICK_TOKEN);
                    return;
                }
            }
            (Modal::Add, Some(NEW_COLLECTION)) => self.new_collection(host),
            _ => {}
        }
        self.refocus(host);
    }

    fn refocus(&mut self, host: &mut dyn Host) {
        if let (Some(id), Phase::Open) = (self.surface, self.phase) {
            host.focus(id);
        }
    }

    fn item_action(&mut self, host: &mut dyn Host, index: usize, choice: u32) {
        let Some(path) = self.entry(index).path().map(Path::to_owned) else {
            return;
        };
        if self.compact && matches!(choice, PIN | TAKE_OUT) {
            // Out of the dock's collection, onto the dock first.
            let id = self.collection_id().unwrap_or_default();
            if self.shelf.take_out(&id, &path) {
                self.requests
                    .push(LaunchpadRequest::Pin { path, first: true });
                self.shelf_changed(host, true);
            }
            return;
        }
        match choice {
            PIN => self
                .requests
                .push(LaunchpadRequest::Pin { path, first: false }),
            UNPIN => self.requests.push(LaunchpadRequest::Unpin(path)),
            REVEAL => {
                host.apps().reveal(&path);
                self.close(host);
            }
            REMOVE => {
                let k = path_key(&path);
                let on_desktop = host
                    .apps()
                    .desktop_items()
                    .iter()
                    .any(|d| path_key(&d.path) == k);
                let changed = self.shelf.remove(&path, on_desktop);
                self.shelf_changed(host, changed);
            }
            TAKE_OUT => {
                let id = self.collection_id().unwrap_or_default();
                let changed = self.shelf.take_out(&id, &path);
                self.shelf_changed(host, changed);
            }
            _ => {}
        }
    }

    fn tile_action(&mut self, host: &mut dyn Host, id: &str, choice: u32) {
        match choice {
            DOCK_ON | DOCK_OFF => self.requests.push(LaunchpadRequest::DockCollection {
                id: id.to_owned(),
                on: choice == DOCK_ON,
            }),
            RENAME => self.begin_rename(host, id),
            DELETE => {
                if let Some(members) = self.shelf.delete_collection(id) {
                    self.requests.push(LaunchpadRequest::ShelfChanged);
                    self.requests.push(LaunchpadRequest::CollectionDeleted {
                        id: id.to_owned(),
                        members,
                    });
                    self.refresh(host);
                    self.redraw(host);
                    self.animate(host);
                }
            }
            _ => {}
        }
    }

    /// A new collection, first in the grid, named at once (D38).
    fn new_collection(&mut self, host: &mut dyn Host) {
        let millis = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        self.created += 1;
        let id = format!("c{millis}_{}", self.created);
        if self.shelf.create_collection(&id, "新建收纳") {
            self.field.clear();
            self.page = 0;
            self.shelf_changed(host, true);
            self.begin_rename(host, &id);
        }
    }

    pub(crate) fn picked(&mut self, host: &mut dyn Host, paths: &[PathBuf]) {
        if self.modal == Some(Modal::Picker) {
            self.modal = None;
        }
        if !paths.is_empty() {
            let changed = self.shelf.add(paths);
            self.shelf_changed(host, changed);
        }
        self.refocus(host);
    }

    fn shelf_changed(&mut self, host: &mut dyn Host, changed: bool) {
        if changed {
            self.requests.push(LaunchpadRequest::ShelfChanged);
            self.refresh(host);
            self.redraw(host);
            self.animate(host);
        }
    }

    pub(crate) fn file_drop(&mut self, host: &mut dyn Host, event: &DropEvent) {
        let Some(id) = self.surface else { return };
        match event {
            DropEvent::Over { .. } => host.set_drop_effect(id, DropEffect::Link),
            DropEvent::Drop { paths, .. } => {
                // Into the open collection, else onto the launchpad.
                let changed = match self.collection_id() {
                    Some(id) => self.shelf.collect(&id, paths),
                    None => self.shelf.add(paths),
                };
                self.shelf_changed(host, changed);
            }
            DropEvent::Leave => {}
        }
    }

    // ---- renaming -----------------------------------------------------------

    /// Opens the popup on collection `id` with its name ready to edit (the
    /// dock's "重命名", `dock_session.cpp:472`).
    pub fn rename_in_popup(&mut self, host: &mut dyn Host, anchor: crate::Anchor, id: &str) {
        let showing = self.is_open() && self.popup.as_ref().is_some_and(|(p, _)| p == id);
        if !showing {
            self.toggle_collection(host, anchor, id);
        }
        if self.is_open() {
            self.begin_rename(host, id);
        }
    }

    /// Starts renaming collection `id` at its tile's label (L:986).
    fn begin_rename(&mut self, host: &mut dyn Host, id: &str) {
        let Some(title) = self.shelf.collection(id).map(|c| c.title.clone()) else {
            return;
        };
        // Bring the tile's page up.
        let per = self.layout.per_page();
        if let Some(n) = self.order().iter().position(
            |&i| matches!(&self.entry(i).kind, EntryKind::Collection { id: c, .. } if c == id),
        ) {
            self.page = n / per;
        }
        let mut field = Field::default();
        field.insert(&title);
        field.select_all();
        self.rename = Some(Rename {
            id: id.to_owned(),
            field,
            scroll: 0.0,
        });
        self.caret(host, true);
        self.redraw(host);
    }

    fn end_rename(&mut self, host: &mut dyn Host, commit: bool) {
        let Some(r) = self.rename.take() else { return };
        let changed = commit && self.shelf.rename_collection(&r.id, r.field.text());
        if changed {
            self.shelf_changed(host, true);
        }
        self.caret(host, true);
        self.redraw(host);
    }

    /// The renamed name's text size: the label's, or the popup title's.
    pub(crate) fn rename_size(&self) -> f32 {
        if self.compact { 17.0 } else { LABEL_SIZE }
    }

    /// Where the name being edited sits: the tile's label, or the popup's
    /// title.
    pub(crate) fn rename_rect(&self) -> Option<Rect> {
        let id = &self.rename.as_ref()?.id;
        if self.compact {
            let t = self.layout.title;
            return Some(Rect::new(
                t.x() + 4.0,
                t.y() + 2.0,
                t.width() - 8.0,
                t.height() - 4.0,
            ));
        }
        let (slot, index) = self.page_items().into_iter().find(
            |&(_, i)| matches!(&self.entry(i).kind, EntryKind::Collection { id: c, .. } if c == id),
        )?;
        Some(self.label_rect(slot, index))
    }

    /// A tile's label under its icon.
    pub(crate) fn label_rect(&self, slot: usize, index: usize) -> Rect {
        let cell = self.current().cell(slot);
        let r = self.icon_rect(slot, index);
        let x = r.x() - (cell.width() - r.width()) / 2.0;
        Rect::new(x + 4.0, r.bottom() + 6.0, cell.width() - 8.0, LABEL_HEIGHT)
    }

    // ---- dragging -----------------------------------------------------------

    fn begin_drag(&mut self, host: &mut dyn Host, slot: usize, from: Point, at: Point) {
        let Some(index) = self.slot_index(slot) else {
            return;
        };
        let cell = self.current().cell(slot);
        let origin = self
            .motion
            .get(&self.entry(index).key())
            .map_or(Point::new(cell.x(), cell.y()), |m| {
                Point::new(m.x.value, m.y.value)
            });
        self.press = None;
        self.hover = Hit::None;
        self.drag = Some(Drag {
            index,
            drop: index,
            grab: from - origin,
            at,
            into: None,
            edge: 0,
            edge_timer: None,
        });
        self.drag_to(host, at);
    }

    fn drag_to(&mut self, host: &mut dyn Host, at: Point) {
        let layout = *self.current();
        if !Rect::new(0.0, 0.0, layout.size.width, layout.size.height).contains(at)
            && self.drag_out(host)
        {
            return;
        }
        let grid = layout.grid;
        let page = self.page;
        let edge = if at.x < grid.x() + EDGE_BAND {
            -1
        } else {
            i32::from(at.x > grid.right() - EDGE_BAND)
        };
        // A collection tile under the pointer takes the item (L:1810).
        let into = match self.hit(at) {
            Hit::Item(slot) => self
                .slot_index(slot)
                .and_then(|i| match &self.entry(i).kind {
                    EntryKind::Collection { id, .. } => Some(id.clone()),
                    EntryKind::Item(_) => None,
                }),
            _ => None,
        };
        let nearest = layout.nearest(at);
        let shown = self.shown.len();
        let dragging_tile = self.drag.as_ref().is_some_and(|d| self.is_tile(d.index));
        let Some(d) = &mut self.drag else { return };
        d.at = at;
        d.into = if dragging_tile { None } else { into };
        if d.into.is_none() {
            d.drop = (page * layout.per_page() + nearest).min(shown.saturating_sub(1));
        }
        if edge != d.edge {
            d.edge = edge;
            if let Some(t) = d.edge_timer.take() {
                host.cancel_timer(t);
            }
            if edge != 0 {
                d.edge_timer = Some(host.set_timer(EDGE_DWELL));
            }
        }
        self.redraw(host);
        self.animate(host);
    }

    /// The dragged item left the panel, in any direction: close and hand it
    /// to a system drag, so the dock, a folder or the desktop can take it
    /// as a shortcut or a copy (the original only let it out at the
    /// bottom). Collections have no path and stay inside. Returns whether
    /// the drag left.
    fn drag_out(&mut self, host: &mut dyn Host) -> bool {
        let Some(d) = &self.drag else { return false };
        let Some(path) = self.entry(d.index).path().map(Path::to_owned) else {
            return false;
        };
        let Some(surface) = self.surface else {
            return false;
        };
        self.end_drag(host, false);
        self.dragged_out = Some((path.clone(), self.collection_id()));
        self.close(host);
        self.finish(host);
        host.drag_out(surface, &[path], DRAG_TOKEN);
        true
    }

    /// The system drag ended. Taken somewhere from a collection, the item
    /// leaves it, as when let go outside its grid.
    pub(crate) fn dragged_out(&mut self, host: &mut dyn Host, dropped: bool) {
        let Some((path, from)) = self.dragged_out.take() else {
            return;
        };
        if let Some(id) = from.filter(|_| dropped)
            && self.shelf.take_out(&id, &path)
        {
            self.requests.push(LaunchpadRequest::ShelfChanged);
            self.refresh(host);
        }
    }

    pub(crate) fn end_drag(&mut self, host: &mut dyn Host, commit: bool) {
        let Some(d) = self.drag.clone() else { return };
        let order = self.order();
        self.drag = None;
        if let Some(t) = d.edge_timer {
            host.cancel_timer(t);
        }
        // Land from where it was let go.
        let key = self.entry(d.index).key();
        if let Some(m) = self.motion.get_mut(&key) {
            m.x.snap(d.at.x - d.grab.dx);
            m.y.snap(d.at.y - d.grab.dy);
        }
        if commit {
            let path = self.entry(d.index).path().map(Path::to_owned);
            let view = self.collection_id();
            let changed = match (view, d.into.as_ref()) {
                // Out of the popup's grid but still on it: it stays (past
                // the edge it would have left as a system drag).
                (Some(_), _) if self.compact && !self.current().grid.contains(d.at) => false,
                // Let go outside the collection's grid: out of it (L:2466).
                (Some(id), _) if !self.current().grid.contains(d.at) => {
                    let out = path.is_some_and(|p| self.shelf.take_out(&id, &p));
                    if out {
                        self.leave_view_now();
                    }
                    out
                }
                (Some(id), _) => {
                    let paths: Vec<PathBuf> = order
                        .iter()
                        .filter_map(|&i| self.entry(i).path().map(Path::to_owned))
                        .collect();
                    d.drop != d.index && self.shelf.arrange_collection(&id, paths)
                }
                (None, Some(into)) => path.is_some_and(|p| self.shelf.collect(into, &[p])),
                (None, None) if d.drop != d.index => {
                    // Save the whole visible arrangement, as the original.
                    let arranged: Vec<_> = order.iter().map(|&i| self.entry(i).clone()).collect();
                    self.shelf.arrange(&arranged, 0, 0);
                    true
                }
                (None, None) => false,
            };
            if changed {
                self.requests.push(LaunchpadRequest::ShelfChanged);
                self.refresh(host);
            }
        }
        self.redraw(host);
        self.animate(host);
    }
}

fn action(id: u32, label: &str) -> MenuItem {
    MenuItem::Action {
        id,
        label: label.into(),
        checked: false,
    }
}

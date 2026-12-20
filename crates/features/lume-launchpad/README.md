# lume-launchpad

The launchpad: the desktop's items (plus files added to it) in a paged
glass panel above the dock. Ported from `launchpad_window.cpp`; the exact
behavior is in `docs/reference/original-launchpad.md`.

| File | What |
|---|---|
| `launchpad.rs` | state, input, motion: opening from a droplet, search, paging, drag to arrange, file drops, the item menu |
| `draw.rs` | the scene: glass frame and frosted panels, the search field, items, pager |
| `layout.rs` | panel geometry (900 × 540 at 100 %) and placement next to the dock |
| `field.rs` | the search field's editing: caret, selection, word moves, clipboard, undo, IME composition |
| `tests.rs` | behavior on the headless host |

Entry points: `Launchpad::new`, `open`/`close`/`toggle` with an `Anchor`
(the dock's plate and work area), `event`, `take_requests`. The list and its
order come from `lume-shelf`; `LaunchpadRequest::ShelfChanged` asks the
shell to save it.

`Launchpad::popup` is the dock's collection popup: the same feature in a
small panel next to the dock item (`toggle_collection`, `rename_in_popup`).

Dragging an item past the panel hands it to a system drag (D41), so the
dock, a folder or the desktop takes it.

![launchpad](../../../docs/images/launchpad.png)

# lume-dock

The dock, ported from `platform/windows/dock/dock_window.cpp`,
`core/dock/dock_model.cpp` and `apps/shell/dock_session.cpp`. The original's
behavior is written down in `docs/reference/original-dock.md`; differences
are in `docs/DECISIONS.md` (D9–D17, D23–D27).

| File | Owns |
|---|---|
| `prefs.rs` | `dock-preferences.json`, pin/unpin/reorder rules |
| `items.rs` | which items show, their order, running detection |
| `metrics.rs` | every size, magnification, placement on any edge |
| `dock.rs` | state, input, drag and drop, animation clock |
| `draw.rs` | the scene: plate, icons, labels, drop feedback, drag ghost |
| `menu.rs` | context menus and their commands |
| `preview.rs` | the window preview gallery |
| `tests.rs` | behavior tests on the headless host |

The dock lays itself out as if it sat on the bottom edge; `metrics::Frame`
maps that onto the real edge and zoom.

Requests the shell must handle arrive through `Dock::take_requests`
(`DockRequest`): saving preferences, launchpad, collections, control
center, manager window.

One `Dock` sits on one monitor. The shell creates one per monitor the
settings ask for, routes the summon shortcut (`Dock::set_summoned`) and
removes docks with `Dock::close`.

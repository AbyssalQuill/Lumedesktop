# lume-island

The dynamic island: a pill at the top of the screen that grows into what
another program is playing and the notices other programs send. Ported from
the original's native island (`platform/windows/dynamic_island`), same
sizes, springs, outline and drawing; see D47–D49.

| File | What |
|---|---|
| `island.rs` | state, input, the five springs, auto-hide, hover-expand, notices queue |
| `shape.rs` | the capsule ↔ hanging outline as a path, and its hit test |
| `draw.rs` | the compact, expanded and notice views in the original's coordinates |
| `prefs.rs` | the original's three settings files, unknown keys kept |
| `tests.rs` | behavior on the headless host |

Entry points: `Island::new` with the display settings and a monitor,
`start`, `event` (returns an `IslandRequest` for the shell), `show_notice`,
`expand`, `set_display`, `set_monitor`, `destroy`. Media comes from
`lume_platform::Media`, notices from `lume_platform::Notices`; the shell
(`apps/lume-shell/src/islands.rs`) owns the files, one island per monitor
and the feeds.

| Playing | Opened | A notice |
|---|---|---|
| ![](../../../docs/images/island-compact.png) | ![](../../../docs/images/island-expanded.png) | ![](../../../docs/images/island-notice.png) |

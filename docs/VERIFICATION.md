# Verification

What has been checked, and how. Updated with every milestone.

## Checked on Linux (no Windows machine involved)

| Check | Result |
|---|---|
| `cargo test --workspace` | 42 tests pass (geometry, motion, config, scene, icons, dock) |
| `cargo clippy --workspace --all-targets` (pedantic) | clean |
| `cargo check --target x86_64-pc-windows-msvc` | all library crates compile for Windows |
| `lume-dock-preview` | renders the dock at rest and hovered, on dark and light backdrops (`docs/images/`) |

The dock's behavior tests drive it through the headless host: hover and
magnification, idle after settling, clicks (launch, minimize, cycle),
drag-to-reorder and drag-off, file drops (open with, pin, recycle),
context menus, and the light/dark glyph switch.

## Not verified yet

Nothing has run on Windows. There is no Windows backend yet, so these are
untested: real rendering, glass materials, input and drag and drop,
window activation, icon extraction, performance and memory. The previews
draw app icons as colored squares and glass as a flat fill.

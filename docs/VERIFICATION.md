# Verification

What has been checked, and how. Updated with every milestone.

## Checked on Linux (no Windows machine involved)

| Check | Result |
|---|---|
| `cargo test --workspace` | 43 tests pass (geometry, motion, config, scene, icons, dock, shell) |
| `cargo clippy --workspace --all-targets` (pedantic) | clean |
| `cargo clippy --workspace --target x86_64-pc-windows-msvc` | clean, including the Windows backend and `lume.exe` |
| `lume-dock-preview` | renders the dock at rest and hovered, on dark and light backdrops (`docs/images/`) |

The dock's behavior tests drive it through the headless host: hover and
magnification, idle after settling, clicks (launch, minimize, cycle),
drag-to-reorder and drag-off, file drops (open with, pin, recycle),
context menus, and the light/dark glyph switch.

## Not verified yet

Nothing has run on Windows, and the Windows build has not been linked (this
environment has no Windows linker). Compiling against `windows-rs` checks
every Win32/COM signature, but not behavior. Untested on a real machine:

- rendering through DirectComposition and Direct2D, text, glyphs;
- the two-window surface scheme (click-through visual, region-clipped input);
- pointer capture, Esc to cancel, OLE file drops;
- program list, window activation, launching, recycling;
- context menus with Explorer's items, Start, Win+X, tray overflow;
- z-order above the desktop, fullscreen hiding;
- frame pacing, idle CPU and memory.

Known gaps, by design for now:

- Glass materials draw a flat stand-in until `lume-material` (roadmap step 5).
- Explorer folder windows are grouped under Explorer, not resolved to the
  folder they show (the original did that with cross-process COM).
- Windows hidden to the notification area are not yet found by the program
  scan, so a pinned app living only in the tray starts again on click (#25).
- The frame clock follows the compositor (`DwmFlush`), not each monitor's
  own refresh.

# Verification

What has been checked, and how. Updated with every milestone.

## Checked on Linux (no Windows machine involved)

| Check | Result |
|---|---|
| `cargo test --workspace` | 63 tests pass (geometry, motion, config, scene, icons, material, dock, shell) |
| `cargo clippy --workspace --all-targets` (pedantic) | clean |
| `cargo clippy --workspace --target x86_64-pc-windows-msvc` | clean, including the Windows backend and `lume.exe` |
| `lume-material` outline constants | equal to the original C++ (`studio-shape.h`, built with g++) for four lens sizes and DPIs |
| `lume-dock-preview` | renders the dock at rest and hovered, on dark and light backdrops, and the window gallery (`docs/images/`) |

The dock's behavior tests drive it through the headless host: hover and
magnification, idle after settling, clicks (launch, minimize, cycle),
drag-to-reorder and drag-off, file drops (open with, pin, recycle),
context menus, the light/dark glyph switch, the window gallery (delay,
crossing the gap, choosing a window), summoning over a fullscreen app, and
in the shell one dock per monitor and the summon shortcut.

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
- frame pacing, idle CPU and memory;
- DWM window thumbnails drawn onto a DirectComposition window (documented
  for any top-level window, but not tried with this window style);
- the outside-click mouse hook and wheel paging in the gallery;
- the glass shaders compiling at run time and drawing through Direct3D 11
  into a DirectComposition surface under the content; the wallpaper texture
  for each placement mode; acrylic on the real wallpaper.

Known gaps, by design for now:

- Explorer folder windows are grouped under Explorer, not resolved to the
  folder they show (the original did that with cross-process COM).
- Windows hidden to the notification area are not yet found by the program
  scan, so a pinned app living only in the tray starts again on click (#25).
- The frame clock follows the compositor (`DwmFlush`), not each monitor's
  own refresh.

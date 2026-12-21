# Verification

What has been checked, and how. Updated with every milestone.

## Checked on Linux (no Windows machine involved)

| Check | Result |
|---|---|
| `cargo test --workspace` | 208 tests pass (geometry, motion, config, shelf, scene, icons, material, dock, launchpad, control center, island, wallpaper, taskbar, widget kit, text field, clock, calendar, calendar widget, almanac, to-do, today to-do, to-do editor, weather, desktop icons, performance, countdown, tomato timer, shell) |
| `cargo clippy --workspace --all-targets` (pedantic) | clean |
| `cargo clippy --workspace --target x86_64-pc-windows-msvc` | clean, including the Windows backend and `lume.exe` |
| `lume-material` outline constants | equal to the original C++ (`studio-shape.h`, built with g++) for four lens sizes and DPIs |
| `lume-dock-preview` | renders the dock at rest and hovered, on dark and light backdrops, the window gallery, the launchpad, its search and an open collection and the dock's collection popup (`docs/images/`) |

The dock's behavior tests drive it through the headless host: hover and
magnification, idle after settling, clicks (launch, minimize, cycle),
drag-to-reorder and drag-off, file drops (open with, pin, recycle),
context menus, the light/dark glyph switch, the window gallery (delay,
crossing the gap, choosing a window), summoning over a fullscreen app, and
in the shell one dock per monitor and the summon shortcut.

The launchpad's tests cover opening above the dock from the droplet,
launching on click, search with every term and Esc, Enter, paging by wheel,
chevron and arrow keys, drag to arrange (saved) and into a collection, the
item menu's remove, file drops, IME composition drawn inline with the IME
following the caret, reduced motion, a caret that blinks on a timer
without drawing frames, and collections: opening in place and closing,
back button and dim space, dragging out, item and tile menus (pin, show in
Explorer, dock, rename at the label, delete), the add button's picker and
new collections, tiles keeping their slots while an item is dragged, and
the dock's collection popup (placement by its item, pinning out of it,
renaming its title from the dock).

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
  for each placement mode; acrylic on the real wallpaper;
- the island: the media session reads and their events, cover decoding,
  the toast listener's permission prompt and polling, `HSHELL_FLASH` from
  the shell hook, bringing a hidden QQ or WeChat window forward, and the
  path outline through Direct2D;
- wallpapers: the desktop window search (`WorkerW` or raised `Progman`),
  mpv embedding and its IPC pipe, the job object, stills through
  `IDesktopWallpaper` and the JPEG frames, restoring the system's picture,
  and the monitor ids against a real `QueryDisplayConfig`;
- widgets: the bundled faces through a DirectWrite font set, character
  spacing, tabular figures and overhang metrics; resize cursors over the
  input window; the time zone's city from the registry; `WM_TIMECHANGE`;
- the notification-area icon: the PNG entry through
  `CreateIconFromResourceEx`, its menu, and coming back after Explorer
  restarts;
- the taskbar: auto-hide through the appbar API, hiding the taskbar
  windows, the Windows 10 accent and Explorer painting its own again;
- keyboard focus on the launchpad (`SetForegroundWindow` after a dock click
  or the hotkey), keys and text, the IME (composition window hidden,
  candidates under the caret), the clipboard, and the desktop folder scan.

Known gaps, by design for now:

- Explorer folder windows are grouped under Explorer, not resolved to the
  folder they show (the original did that with cross-process COM).
- Windows hidden to the notification area are not yet found by the program
  scan, so a pinned app living only in the tray starts again on click (#25).
- The frame clock follows the compositor (`DwmFlush`), not each monitor's
  own refresh.

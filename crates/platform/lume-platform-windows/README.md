# lume-platform-windows

The Windows backend: `run(app)` drives an `App` with real windows.

| File | Owns |
|---|---|
| `lib.rs` | the message loop, window procedures, WinEvent hooks, event queue |
| `host.rs` | `Host` implementation |
| `surface.rs` | one surface = a click-through visual window (DirectComposition) + an invisible input window clipped to the hit region |
| `gfx.rs`, `svg.rs` | Direct2D renderer for `Scene`s, text, glyph and image caches |
| `clock.rs` | frame pacing with `DwmFlush`, sleeping while idle |
| `mouse.rs` | the one low-level mouse hook, only while needed: outside clicks, the summon edge |
| `media.rs` | the system media session on its own MTA worker: reads, covers, commands (D48) |
| `notices.rs` | toasts through the notification listener, taskbar flashes, notice targets (D48) |
| `app_icon.rs` | Lume's own notification-area icon and its menu (D54) |
| `activate.rs` | bringing a notice's sender or the player forward, tray-hidden windows included |
| `wallpaper.rs` | stills as the system wallpaper, mpv players behind the icons in a job object (D51) |
| `taskbar.rs` | auto-hide, hiding the taskbar windows, the Windows 10 accent (D52) |
| `clockwall.rs` | wall-clock time and the time zone's city for the time widget |
| `genie.rs` | windows pouring into and out of dock icons as DWM thumbnail strips (D42) |
| `text_input.rs` | keys, text, the IME and the clipboard |
| `worker.rs` | background threads (shell questions, user actions) |
| `programs.rs` | taskbar-window scan grouped by executable |
| `shell.rs` | shortcuts, icons, program names, launch, recycle |
| `apps.rs` | `Apps`: caches + window activation pipeline |
| `menus.rs`, `tray.rs` | context menus with Explorer's menu, Start, Win+X, tray overflow |
| `drop.rs` | OLE file drops (dragging out is in `shell.rs`) |
| `zorder.rs` | keeping desktop-layer surfaces just above the desktop |
| `backdrop.rs` | wallpaper brightness grid for adaptive ink |
| `monitors.rs` | monitors and logical/physical conversion |

Rules: no call that can block (shell COM, other processes, disk) on the UI
thread; window procedures only queue messages; `unsafe` is allowed here and
nowhere above.

Status: compiles and passes clippy for `x86_64-pc-windows-msvc`; it has not
been linked or run yet (see `docs/VERIFICATION.md`).

# Decisions

Each entry says what was decided and why. Behavior that is not listed here
matches the original (`native-rebuild/`).

## Project

**D1. Windows only.** Lume is a Windows shell. The platform layer exists for
testing and to keep `unsafe` in one place, not for portability. Interaction
ideas come from macOS and Windows 11.

**D2. Faithful port, lean code.** Looks, sizes, materials, spring constants,
timings, menus and drop rules are copied from the C++ code (with `file:line`
references). The structure is not: one crate per feature, plain data in
between, no god objects.

**D3. Removed features.** Account login and wallpaper quota, downloading
upstream wallpapers, the built-in music player (from Folia Major), the
update check, and the island's remote messages. Nothing in the rewrite
calls Lume's servers.

**D4. Name and trademark.** The source keeps the Lume name. The README's
AGPL §7 clause forbids redistributing binaries under the Lume name or logo,
so user-visible product names must be gathered in one place before anyone
ships a build. Today they appear in `lume-dock` (`items.rs`: "Lume",
`menu.rs`: "LumeDesktop").

## Rendering and performance

**D5. Features draw display lists.** A feature builds a `lume_scene::Scene`;
the backend renders it with Direct2D. Scenes are plain data, so features are
testable on any OS and previews render with `lume-dock-preview`.

**D6. Idle costs nothing.** Frames are requested only while a spring or
timer runs and are paced to the vblank of the surface's monitor, capped at
120 Hz like the original. A backend skips presenting a scene equal to the
last one. No polling: window changes come from WinEvent hooks.

**D7. Nothing blocks the UI thread.** Upstream #168 found 20–30 s freezes
from synchronous `IShellWindows` calls. All shell COM, enumeration, icon
extraction and recycling run on backend workers; the contract only exposes
caches and events.

**D8. Icons are SVG.** `lume-icons` holds the source SVGs. The Windows
backend rasterizes them (resvg) per size and color and caches the bitmaps.

## Dock

**D9. Function icons are bare line glyphs.** Launchpad, control center,
notification area and recycle bin used black PNG tiles. They are now
minimal transparent line icons (no tile), 56 % of the icon size, one stroke
width. Their color comes from the brightness behind the plate, sampled by
the backend: light backdrop gives dark gray ink, dark gives white, with a
180 ms fade and hysteresis (dark above 0.62, light below 0.52) so it never
flickers. A faint opposite-tone halo keeps them readable on busy wallpapers.
Hover shows a soft tile in the same ink. Colors never come from the
wallpaper's hue. The separator and running dot follow the same tone, which
only changes anything on light backdrops (they were invisible white there).

**D10. One icon per program.** The original showed a pinned app that was
running a second time in the running section (#12, #92, #134). A running
program that belongs to a pinned item now shows only on that item. Matching
is the original's (same executable, deeper install subfolder, unique stem).

**D11. Settings file tolerates the future.** Unknown keys in
`dock-preferences.json` are ignored instead of discarding the whole file
(#56); out-of-range values are clamped. Retired keys (`systemTray`) are not
written back. Saving is atomic with a backup (`lume-config`).

**D12. Dropping an icon on the Recycle Bin removes it from the dock.** The
original moved the pinned file itself (`.lnk` or `.exe`) to the Recycle Bin,
which its own header comment said it would not do. Dropping files from
Explorer on the bin still recycles them, with the original animation.

**D13. Clicking an app with several windows in front cycles to the
back-most one**, so repeated clicks visit every window (the original went to
the next in z-order, which alternates between two).

**D14. New window.** Middle-click, Shift+click and "新建窗口" in the menu
start another instance (#92). The original had no way to do this.

**D15. Hover survives gaps.** Leaving the hit region keeps hover for 65 ms,
so crossing between icons never collapses the magnification (#108).

**D16. Menu wording unified.** The two menus mixed "集合/收纳" and two sets
of material names. Both now say 收纳, 液态玻璃, 磨砂玻璃, 亚克力材质, 无材质.
"关闭窗口" appears for any item with windows, pinned or not.

**D17. Dead code not ported.** Minimized-window items, the music cover hook,
the unused tray status, the `position` field's layout role (kept in the
file), and the legacy edge-summon path (old files still load: `"edge"`
becomes the shortcut, as the original did on load).

## Windows backend

**D18. One surface, two windows.** A click-through window shows the
DirectComposition visual; an invisible (alpha 1) input window owned by it is
clipped to the hit rects with a window region. Transparent parts never
swallow clicks, and nothing is copied through the CPU per frame (the
original redrew a CPU bitmap into `UpdateLayeredWindow` every frame, #22).

**D19. The frame clock follows the compositor.** One thread calls
`DwmFlush` only while a frame is wanted, then posts one message. The dock
still caps itself at 120 Hz like the original.

**D20. Adaptive ink reads the wallpaper.** Desktop-layer surfaces sit on the
wallpaper, so brightness is sampled from the wallpaper image per monitor
(`IDesktopWallpaper` + WIC) into a small grid, refreshed when the wallpaper
changes. No screen capture, nothing excluded from screenshots.

**D21. Activation never blocks.** Restore and focus use asynchronous calls
with `SwitchToThisWindow` as fallback and skip hung windows, so elevated,
hung or fullscreen windows cannot stall the dock or be left half-restored
(#88, #121, #147, #172).

**D22. Tray overflow toggles.** Clicking the notification-area item again
closes the overflow instead of re-raising it (#135). Opening it uses the
original's method (the Windows 10 button, or UI Automation on Windows 11).

## Dock extras

**D23. Waits use timers, not frames.** The 500 ms preview delay and the
350 ms leave grace are host timers (`Host::set_timer`), so a pointer resting
on an icon costs nothing; frames run only while something moves.

**D24. The window gallery.** Same cards, sizes, colors, 0.22 s slide and
wheel paging as the original. Every card shows its window's title, empty
titles read 点击打开窗口 (#57), and an open gallery follows window changes
instead of keeping closed windows. Only the cards take input, so the gaps
between them click through like the original's transparent pixels.
Minimized windows show the app icon on a plain panel; the original used a
snapshot taken by its global minimize hook, which this rewrite does not
install (#35, #44; D42).

**D25. Summon.** The shortcut (default Win+Insert) raises the dock under the
pointer above every window, fullscreen apps included (#139), and any click
outside Lume puts it back. "Outside" means a window of another process, so
Lume's menus and popups never dismiss it. The system-wide mouse hook exists
only while the dock is raised. Edge summon (#137, #127) is back as an option
(D43).

**D26. One dock per monitor.** `screen` 0 puts a dock on every monitor, all
sharing one settings file: a change in one updates the others. Docks follow
monitors as they come and go, and a chosen monitor that is unplugged falls
back to the primary until it returns.

**D27. Docks do not trip over each other.** A menu's choice goes only to
the dock that opened it, and a dock skips frames another dock asked for.


## Materials

**D28. Glass samples the wallpaper, not the screen.** The dock and the other
desktop-layer surfaces sit directly on the wallpaper, so what is behind them
is the wallpaper image, placed the way Windows places it (fill, fit, stretch,
tile, center, span, background color). Lume reads it once per wallpaper
change and keeps one mipmapped GPU texture per monitor. No Windows Graphics
Capture, so none of its failures: missing capture permission (#3), the
capture service switched off (#13, #14), Progman refusing capture on 23H2 and
24H2 (#20, #80), Windows 10 without the capture APIs (#65), and endless
retries with stalls (#149). Nothing is captured or retried per frame. What
this gives up: desktop icons behind the plate are not refracted, and a
summoned dock over windows shows glass over the wallpaper rather than over
those windows.

**D29. The original shaders, verbatim.** Liquid glass (the
liquid-glass-studio port) and frosted glass are the original HLSL, with
their constant buffer built byte for byte (`lume-material`, checked against
the original C++ outline code). They compile with Windows' own `D3DCompile`
on a worker the first time and are cached under `%LOCALAPPDATA%\Lume\cache`.
Until both shaders and wallpaper are ready, or on hardware without shader
model 5, the plate draws a flat stand-in. `lume-material/NOTICE` (MIT
attributions) ships with binaries.

**D30. Glass redraws only when its lens moves.** The liquid shader the dock
uses never read the pointer, so the scene no longer carries a contact
point; the glass layer is a separate composition visual under the icons and
is redrawn only when the plate moves or resizes or the wallpaper changes.

**D31. Acrylic is the original CPU pane.** Six blur levels of a ≤512 px
wallpaper atlas, tint, still grain and top rim, painted at most 384 px long
and stretched (`material/acrylic_background.cpp`). The same atlas gives the
dock's glyph brightness, now with the real wallpaper placement instead of a
stretched image.

**D32. One shared shelf.** What the launchpad lists (added and hidden
items, the saved order, collections) is shared with the dock, so it lives
in its own foundation crate, `lume-shelf`, rather than inside either
feature. It is still stored in `dock-preferences.json` under the original's
keys (`added`, `removed`, `order`, `collections`), so an existing install
keeps its launchpad. The popup placement next to a dock moved to
`lume-geometry` for the same reason.

**D33. Esc clears a search before closing.** The original closed the
launchpad on Esc even with a query typed. Now the first Esc empties the
field and the second closes, as on macOS. With an empty field the left and
right arrows turn pages (the original did that only when the field had no
focus).

**D34. Lume draws its own search field.** The original kept a hidden
Win32 `EDIT` for typing, selection, clipboard and the IME, and copied its
pixels into the panel, which needed several workarounds for flicker
(L:1945-2240). The rewrite edits text itself (`lume-launchpad/field.rs`:
caret, selection, word moves, clipboard, one-step undo) and draws the IME
composition inline; only the IME's candidate list is Windows', placed under
the caret. Keyboard focus, keys, text, composition and the clipboard are
part of the platform contract, so other features (renaming, the organizer
search) reuse them.

**D35. Waits are timers, not frames.** The caret blinks on a host timer
at the system blink rate, and resting at the grid's edge while dragging
turns the page on a 550 ms timer, so a launchpad that is open but still
draws nothing between blinks. The original stepped every frame while an
item was dragged.

**D36. The dragged item stays on the launchpad's surface.** The original
gave the dragged icon its own topmost window so it could leave the panel and
reach the dock. Here it moves within the launchpad's surface, which has a
96 DIP margin for the opening spring and the glass shadow. Dragging out to
the dock or the desktop comes with the collection view (ROADMAP 6b).

**D37. The grid behind an open collection is dimmed, not blurred.** The
original froze the grid's pixels and blurred them under the collection.
Scenes have no blur, so the rewrite freezes the grid's drawing instead and
fades it to 12 % under the same black veil (34 %). The motion is the
original's: the collection grows out of its tile on an 18/0.8 spring and
shrinks back into it.

**D38. A new collection is named at once.** "新建收纳" used to create a
tile called 新建收纳 and leave renaming to its menu. Now the new tile comes
first in the grid with its name selected for typing, as Explorer does for a
new folder; Enter keeps it, Esc keeps the default name.

**D39. The add button asks once.** The original showed "添加文件…" and then
a second menu for files or folders. The rewrite shows files and folders as
a submenu of the first, so one menu does it. The dialog titles and what it
adds are unchanged.

**D40. The dock's collection popup is the launchpad, compact.** As in the
original (`Presentation::CollectionPopup`), the popup is the same feature in
a small panel (390 × 400) next to its dock item: one collection, its title
on top, 3 × 3 pages, no search. Taking an item out of it, or pinning it,
puts it first on the dock (`dock_model.cpp:900`). Dragging an item from the
popup onto the dock needs a drag shared between two features and comes
with ROADMAP 6d (D41).

**D41. An item dragged past the panel leaves as a system drag.** When a
launchpad or popup item crosses the panel's edge, in any direction (the
original only let it out at the bottom), the launchpad ends its own drag,
closes at once and hands the path to `Host::drag_out`, a shell OLE drag
offering copy or link and never move (`shell_drag.cpp:138`). So the dock
takes it the way it takes any Explorer drop (a pin), and a folder or the
desktop gets a shortcut or a copy; no drag state is shared between features.
The outcome comes back as `Event::DraggedOut`; taken somewhere from a
collection, the item leaves the collection, as when let go off its grid.
Collection tiles have no path and stay inside, where the original passed its
made-up collection key to the shell. Only one path is dragged, so the
original's fallback to `CF_HDROP` for items from several folders is not
needed yet.

**D42. The genie without injection.** The original injected a hook DLL into
every GUI process (CBT `HCBT_MINMAX`) to snapshot windows and suppress their
own animation; it crashed taskhostw and svchost (#44), could not reach
elevated windows, and parked failed windows at −21333 where they were lost
(#35, #172). Here the genie plays only for minimizes and restores the dock
starts, which is where the original's dock mode played it too. An overlay of
Lume's holds one DWM thumbnail of the live window per row band (64 bands);
each frame only moves the bands along the original's curve
(`dock_genie_renderer.cpp:31-68`, now `lume_motion::genie`, with its fade
over the last 14 %). No pixels are copied, nothing is cached, and nothing
runs in another process. The window changes state with
`SetWindowPlacement`, which does not play the system animation, on the
action worker, so a hung window never stalls the UI thread; where that is
refused (an elevated window) it falls back to `ShowWindowAsync` and both
animations play. Minimizing covers the window with its own image first and
minimizes it on the next frame; restoring plays out of the icon and lets the
overlay go one frame after the window is back. Settings stay the
original's: off by default, 400 ms (50–2000), restore separately
switchable. The original's launch and close effects needed its hook (a
window must be hidden before it first shows, or imaged before it is
destroyed) and are not drawn. Reduced motion turns the genie off. Still to
confirm on Windows: that `SetWindowPlacement` skips the system animation on
every build, and that a minimized window's thumbnail reports its restored
size.

**D43. Edge summon and keeping the dock on top.** `summonMode` is read and
kept again (the original rewrote `edge` to `shortcut` on load, #137). With
`edge`, pushing the pointer against the dock's edge of a monitor raises that
monitor's dock as the shortcut does, and a click outside puts it back. The
band is the outermost pixel row, or, where the taskbar holds that edge, four
rows inside the work area after a 150 ms rest, so the taskbar keeps every
pixel (`dock_summon_edge.h`); it counts only on arrival, with no button held
and not over the taskbar, and never under a fullscreen app (#127). One
low-level mouse hook serves this and the outside-click watch, installed only
while one is on; it reads a few cached rects per move and only posts. The
new `onTop` setting (#8, #160; written only when on) keeps the dock above
windows; fullscreen apps still hide it.

**D44. The control center is the original's native panel.** Same 372 × 380
panel next to the dock's item, same coordinates, tiles, sliders, pickers and
list pages (`control_center_window.cpp`), drawn as a scene over the dock's
material; it springs up from the dock (the page version's .52 s overshoot).
Changes from the original:
* Reads run on two workers of their own in the MTA, only while the panel is
  open (every 2 s, as before): one for the switches, levels and Wi-Fi, one
  for Bluetooth devices, each `WinRT` wait with a deadline (2–3 s). The
  original's Bluetooth enumeration waited ~30 s per query on a shared
  worker, so the lists said "loading" for good (#41, #72).
* Only paired Bluetooth devices are listed; pairing is Windows Settings'.
* No global mouse hook (`control_center_window.cpp:247`): losing focus
  closes it, and a click on the dock's item right after that is the same
  click, so it doesn't reopen.
* The Wi-Fi password is a sheet inside the panel, using `lume-field` with
  dots for the text and no IME, instead of a second window.
* A value the user just set is shown until a read agrees or 2.5 s pass
  (8 s for the hotspot), as the page version did; the wheel moves a slider
  two points, and right-clicking a tile or slider opens its Settings page.
* Wi-Fi access is checked without prompting; only an explicit refusal stops
  it (an unpackaged build cannot ask).
Volume and output use Core Audio and the undocumented `IPolicyConfig`, as
before; brightness uses WMI for the built-in screen and DDC/CI for others.

**D45. No self-drawn tray.** The notification area's icons belong to
Explorer, which is the only process `Shell_NotifyIcon` talks to; a Lume
popup could only mirror names through UI Automation and could not draw the
icons or send their menus without faking input. The dock's item keeps
opening Explorer's own overflow next to it, and a second click closes it
(#135); the planned `lume-tray` crate is dropped.

**D46. `kit/` holds parts several features use.** The text field's editing
(`lume-field`) moved there from the launchpad when the control center's
password field needed it. Kit crates depend on `lume-platform` for keys and
events and, like features, contain no `unsafe`.

**D47. The island keeps the original's look on a fixed stage.** Sizes
(idle 120 × 30, compact 236 × 34, expanded 372 × 182, notice 340 × 62, all
× 0.86 / 1.2 / 1.4), the five springs (stiffness and damping per axis,
scaled by the speed and bounce settings), the droplet entrance, auto-hide
to a 6-DIP sliver, hover-expand, the cover, bars, progress and controls
are the original's (`island_window.cpp`). Changes:
* One surface per monitor, a fixed stage at the top that never resizes;
  the island moves and grows inside it and only its rect takes input. The
  original resized and moved its window every frame and composed the glass
  on a second path, which tore and left white blocks (#84, #85, #87).
* No mouse hook: an opened island folds after the pointer leaves (0.45 s
  when hover opened it, else 3.5 s), so the expanded island never stalls the
  cursor (#82).
* The outline is a path of four Béziers that blend between the capsule and
  the hanging shape with concave shoulders; the platform fills it with
  antialiasing. The original rasterized a signed distance per pixel per
  frame on the CPU; the distance survives only for hit testing.
* Glass islands (liquid, frosted, acrylic) float as capsules: the glass
  shaders take rounded rects. The hanging shape is the black island's.
* Media comes from the system session (D48 below for its reads), so there
  is no spectrum: the bars keep the original's synthetic beat for other
  players. Clicking the cover brings the player forward (new).
* The compact side widgets and the expanded workspace (calendar, to-dos,
  clock, countdown, system) are not drawn yet: the original's current
  release turns the side widgets off at run time, and the workspace cards
  come with the widgets (step 10). Their saved keys are kept untouched.

**D48. Media and notices are platform feeds.** `lume_platform::Media` and
`Notices` are read on a media worker of their own in the MTA. The session
manager's and every session's change events only flag a read; one read
runs at a time, a `WinRT` wait never passes 2 s, and the cover is decoded
(160 px square, with its accent colour) only when the track changes.
The shown session is the system's current one while it plays, else any
that plays, else the current one, so a paused browser tab no longer hides
the music app that is playing (#119). A player that reports no timeline
gets no time and no progress bar (never a clock Lume started).
Notices come from a table of sources (`NoticeSource`): QQ by its toasts
through `UserNotificationListener`, polled every 2 s because its change
event needs package identity, and by its taskbar flash while the listener
is not allowed; WeChat, which sends no toasts, by its flash, once per 30 s.
Message text is passed on only with "message preview" on. Clicking a
notice brings its sender forward, including a main window hidden to the
notification area, and otherwise starts it by its app id (#45, #131).

**D49. No remote island messages.** The once-a-minute download of
`messages.json` from the original's server is gone with the other removed
online features (login, wallpaper downloads, built-in music, update check).


**D50. Monitors keep the original's names.** `Monitor::identity` is the
original's display id in decimal (`display_monitors.cpp`): a hash of the
monitor's device paths from `QueryDisplayConfig`, else of its PnP ids,
else of its GDI name, with colliding ids falling back to the GDI name
(`lume_platform::display_id`, checked against the C++ output). The first
Windows backend used `\\.\DISPLAYn`, which Windows renumbers and which no
saved `screenIdentity` or per-screen wallpaper matched.

**D51. Stills are the system wallpaper; videos play behind the icons.**
The library and per-screen choices stay in the original's files
(`Wallpapers\library.json`, `Wallpapers\preferences.json`, screens by
their D50 ids). Showing them is `lume_platform::Wallpapers`:
* A still is fitted to the monitor over black on a worker, saved as a JPEG
  under `cache\wallpaper\frames` and made that monitor's system wallpaper
  with `IDesktopWallpaper`. Nothing of Lume's runs or draws for it, and the
  lock screen, Win+D and an Explorer restart show the same picture, so no
  system wallpaper flashes through on resume (#61). The system's own
  picture is remembered before the first change and put back when Lume's
  is cleared.
* Video and animated pictures play in one `mpv` per monitor
  (`wallpaper-runtime\mpv.exe`, as installed before), drawing into a child
  window behind the icons (the `WorkerW`, or `Progman` under the icons'
  view on builds that raised the desktop). Players belong to a job object,
  so they end with Lume however it ends; each monitor's player is watched
  on its own and restarted up to three times (#31, #58).
* Pausing under fullscreen apps stays opt-in, and exclusive fullscreen
  games and presentations now count even at another resolution (#42,
  #123). Covering by maximized windows (#22) is not tracked yet.
Gone with the downloads (D49): the official catalog, the encrypted media
and the loopback media server that fed them to mpv. Their library records
are kept but not played. Until the settings page exists, the dock's
background menu has 更换壁纸… and 恢复系统壁纸.

**D52. The taskbar without the TranslucentTB core.** Auto-hide (the appbar
API), fully hidden (the taskbar windows hidden, auto-hide on underneath so
the work area grows) and Windows 10's see-through accent
(`SetWindowCompositionAttribute`) are done in-process. Explorer resets a
hidden taskbar and its accent, so they are put back after foreground
changes and Explorer restarts, without polling. Every change is journaled
in `taskbar-state.json` before it is made and cleared after it is undone;
the next start replays a journal a crash left, and exit puts everything
back (#19, #116, #155). The journal's lists of windows and looks became
flags: undoing touches every taskbar window anyway, and old window handles
mean nothing after a restart.
Windows 11's taskbar is XAML that ignores the accent; the original made it
transparent by starting TranslucentTB's core, which injects into Explorer
(#1, #48, #49, #73 were its failures). This build does not start it:
transparency reports itself unsupported on Windows 11, and auto-hide and
fully hidden work on both. Until the settings page exists, the dock's
background menu has a 任务栏 submenu.

**D53. One shell per session.** `lume.exe` takes the original's mutex
(`Local\LumeNativeShell1021`) and quits quietly when it is held, so neither
a second copy nor the C++ shell runs beside it with a second set of docks.

**D54. Lume's own notification-area icon.** The shell shows the original's
icon (`lume.ico`, read from the binary, no resource compiler) with tip
"Lume" and the original's id and callback message, added again on
`TaskbarCreated`. The platform shows the menu the shell gives it, so the
menu lives with the features: today only 退出 Lume, the one way out of
the shell that does not need the dock. 打开 Lume and 导出诊断报告 return
with the settings window. This is Lume's own icon; mirroring other apps'
icons stays dropped (D45).

**D55. Widgets share one kit (`lume-widget`).** The original's widgets each
carried their own window, drag, resize, snap and menu code around the
shared `widget_ui` library. Here a widget crate keeps only its drawing and
its settings; `lume-widget` holds the rest: positions saved in physical
screen pixels and converted per monitor (`place`), keeping a widget
grabbable when a screen goes, the original's snapping rules ported from
`snap_geometry.h` (`snap`), the drag and resize gestures with resize
cursors and the blue guides, partner widgets' edges lit through a shared
`Board` instead of window messages (`frame`, `board`), the common menu
items (`menu`), materials and corner radii (`look`) and the copies added
with 新建 in the original's file names (`instances`). Widgets draw into the
scene like every other surface, so the original's per-second software
bitmap and `UpdateLayeredWindow` copy become one small scene a second.
The platform gained what this needs: text in named faces with spacing,
tabular figures and ink measurement (`Host::text_ink`; the clock's
bundled faces load from `ui\assets\fonts` beside `lume.exe`, the
original's layout), round line caps, pointer shapes and wall-clock time.

**D56. The time widget.** `lume-clock` draws the original's ten faces
(Welfare, Mond and Inside Dream from their Rainmeter skins, two strips,
five cards) with its layout rules: text faces fitted into the strip by
their ink and centred by it, seconds measured as zeros so nothing
wanders, cards on a 170-unit square. Each face keeps its own profile in
`ui-preferences.json`, read and written in the original's schema
(including files from before profiles); copies are
`ui-preferences.json.instance-<n>.json`, paused ones listed in `.paused`.
The menu, 10 % strip steps, free card sizes (76–720), locking and the
materials match the original; size, position and colour pickers wait for
the settings page, where the original had moved them too. Until then the
dock's 桌面组件 submenu switches the kind.

**D57. Dates and the lunar calendar (`lume-calendar`).** Gregorian
arithmetic is ported from `calendar_date.cpp` (the year search is a direct
estimate instead of a binary search). The lunar calendar keeps the
original's tables, values unchanged (lunar dates, festivals, solar terms
and only the holiday schedules the source published, 1900–2100, from
lunar-javascript 1.7.7, MIT): `tools/lunar-data.py` packs the generated
C++ table into `data/lunar.bin` (184 KB), read in place with no parsing
at start-up. Computing the calendar instead would be shorter, but the
source's astronomical solar terms and festival rules would have to be
matched day for day; the tables already are.

**D58. Panel widgets; the countdown and the tomato timer.** The original's
one-window widgets share `widget_shell.h`: the shared widget file
(version 1: enabled, locked, material, placed, x, y, width, height,
panelColor), a 400 × 190 strip or 190 square resized freely from 152 to
720, a first place at the top-right of the work area clear of the other
widgets, and the `ShowPanel` menu. `lume_widget::panel` is that, around a
`Content` the widget implements (drawing, styles, its buttons, its tick).
`lume-countdown` (倒数日: the next 元旦, 春节, 劳动节, 端午, 中秋, 国庆 or
圣诞, or a date of your own counted down, yearly, or up as an anniversary;
three styles) and `lume-pomodoro` (番茄钟: focus, short and long breaks,
two styles with start/pause and reset buttons, the system's information
sound when a phase ends, paused when hidden) keep their own files beside
the panel's (`.event`, `.timer`) in the original's formats. Their editors
(title and date, lengths, colours) wait for the settings page.

**D59. The calendar widget (`lume-calendar-widget`).** A port of the
original's calendar: `calendar-preferences.json` (version 6, every older
version read with the original's migrations), one place, size, material
and colours per theme, the layout that follows the window continuously
from the 320 × 152 strip to 1440 × 720, and the drawing of the spacious,
split and island months and the four squares (tile, grid, Spring Festival
countdown, today remaining). The month picker is a popup surface of its
own, as the original's was, so on a strip it reaches below the calendar;
the year can be typed. The day tooltip is a small overlay surface with
the original's text. Changing theme keeps the calendar where it is. Two
gaps stay visible: the to-do board (样式三) draws as split until the to-do
module brings its data, and the island's weather line says 天气暂不可用,
as the original did without weather, until the weather widget lands.
The outside-click watch is now counted, so a summoned dock and an open
picker can watch at once. The materials menu now follows the original's
order per widget (the clock's 无材质 first; the others end with it, the
calendar starting with 普通), and 亚克力材质 now has the id it decodes to.

**D60. The almanac widget (`lume-almanac`).** The original's 黄历 panel:
the lunar date sized to its column, the year and the month and day
cycles, and the 宜 and 忌 rows, which scroll sideways with the wheel when
they run long (40 DIP a notch) and show a thin bar once scrolled. Its
data stays the original's (lunar-javascript 1.7.7 results for 1900–2100,
values unchanged): `tools/almanac-data.py` packs `almanac_data.inc` into
`lume-calendar`'s `data/almanac.bin` (537 KB), read in place, beside the
lunar tables it shares a date range with; the lucky directions stay a
ten-row table in code. It is a panel widget (D58) with the shared widget
file, 400 × 190 by default, resized from 320 × 152; panels now take their
own minimum size, and a panel without styles has no style submenu. It
checks the date at least hourly and turns the page at midnight.

**D61. To-do (`lume-todo`, `lume-today-todo`, `lume-todo-editor`).** The
shared to-do list is the original's `todo-data.json` (version 1) under
`todo-data/local`, the list the original kept when signed out; with
sign-in gone it is the only one. Unknown keys, the outbox and the
original's tag encoding of schedules and colour labels are kept, so a
file written by the original reads back the same. A broken file is set
aside as `.corrupt` and the backup is read; a newer version is left
read-only. Writes go to a temporary file and are renamed over, then
copied to the backup. Local time comes from the zone's own rules (the
host gives each year's rules; `lume_calendar::zone` turns them into
local time, with DST: a skipped minute is refused, a repeated one takes
the earlier instant), so repeats and reminders land on the right wall
time in any year. Every consumer opens its own store and re-reads it when
the file changes; a change raises `DataChanged`, which redraws every
widget. The today to-do widget (今日待办) lists today, repeats included,
and ticks items off in place. The editor is the original's native task
sheet (`TodoSheetWindow`), one at a time over the widget that asked for
it, with the same fields, layout, colours and keys (Enter in the name
saves, Enter in a step adds it, Ctrl+Enter saves anywhere, Esc closes);
its date, time and choice cards are drawn on the sheet rather than as
separate windows, the time card offers five-minute steps, and the
"keep reminder" choice only appears for a task that has an old
fixed-time reminder. Its rules (what a task shows as, which fields
changed, the schedule from the form, the hint line) are
`lume_todo::sheet`, tested without a window. The text field gained a
length limit and a notes mode (line breaks, Up and Down).

**D62. The calendar's to-do board (样式三) and items in day cells.** The
to-do theme now draws as the original's board instead of standing in as
split: the chosen day's heading with the 全 / 日 / 周 / 月 switcher, +
and 今天; in 全 the next item (with how long until it starts), the day's
list with rings to tick items off, the month with a dot under busy days
and the coming two weeks; in 日 and 周 an hour grid with items as blocks
in lanes, untimed items in a strip above, the time now on today and
Ctrl+wheel zoom; in 月 the month with item bars that scroll inside each
cell. ‹ › step by a day or a week in 日 and 周. The view is kept in
`boardView`. Clicking an item opens the editor on it (on its series, for
a later occurrence, which is ticked off through its series and not ahead
of time). The spacious and split months show up to three items in a day
with items, as the original did. The calendar keeps its own store of the
list and reads it again when another widget or the editor changes it;
the board looks at the clock every 15 seconds. The original's agenda pane
for spacious and split had no button to open it (its rect was never laid
out), so it only appeared when a reminder opened a task; it comes back
with island reminders.

**D63. The performance widget (`lume-performance`).** The original's 性能
panel in its three styles: four meters in two columns (with the strip's
own sizes below 196 high), three ring gauges open at the bottom with the
rates below, and three nested rings in a square, the gauges and rings in
the chosen colour. The style and colour stay in
`performance-preferences.json.look`. The numbers are the original's:
CPU from `GetSystemTimes` across every processor group, memory from
`GlobalMemoryStatusEx`, the network from the physical adapters that are
up, and the GPU as the busiest adapter-and-engine group of the PDH GPU
Engine counter (process instances summed and capped at 100). The math is
in `lume_platform::performance`; the Windows backend samples on a thread
of its own once a second while the widget keeps asking, keeps the PDH
query only while it does, and retries a failed query after 30 s. Three
seconds without a reading show 暂不可用. The 桌面组件 menu now lists the
widgets in the original catalog's order, with 待办清单 for the to-do list.

**D64. The weather widget (`lume-weather`) and `lume_platform::net`.**
The original's 天气 in its four styles (now and six hours with the icon
leading or the place leading, now beside three days' ranges, a header
over the six-hour curve), with its flat icons, its WMO names and its
status line. The forecast is MET Norway's, as the original's runtime
used: an identifying client, no ask before `Expires`, `If-Modified-Since`
after it, `Retry-After` honoured, up to four places' answers kept. 自动定位
is the original's: a precise, fresh system fix when the user already lets
desktop apps use location (Windows' consent read, never a prompt); else
two network-address lookups past the proxy that must fit the computer's
country and clock, agree, or see a far move twice. Changes, each to drop
weight the original carried only for history:

- The public-page provider is gone (the original kept it only to read
  old caches); one cache file per widget (`….cache`) holds MET's answers
  and the trusted place, and the display is reparsed from it, so a
  restart shows the last weather at once.
- Hours are shown on the place's clock without ICU: a listed place is
  China (UTC+8); 自动定位 only trusts places whose clock agrees with the
  computer's, so the computer's offset is theirs.
- A found place is named from the original's own list (nearest within
  50 km: a precise fix names the district, "广州 · 天河区"; a lookup its
  city), then OpenStreetMap in Chinese, then 当前位置. The 150 KB
  traditional-to-simplified table goes; both sources give simplified
  names.
- 手动定位 gains 自动定位 at its top (the original left the way back to
  the settings page) and the status line points there.
- The place list (3,852 lines, `data/places.txt`) is the menu's tree in
  its order, made once by `tools/places-data.py`.

`lume_platform::net` is the contract (`Net`: HTTPS `GET`, the location
fix, the countries, the UTC offset, the clock) for work on a thread of its
own; WinHTTP and `Windows.Devices.Geolocation` answer it on Windows,
`ScriptedNet` in tests. The weather widget runs one thread per widget and
the panel picks up its reading on ticks. Its reading goes on the board
(`Board::offer_weather`; the first weather widget's wins), and the
calendar's 样式四 draws its line from there, glyph and all. The hover
tips, with MET's attribution, come with a shared tooltip.

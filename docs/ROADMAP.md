# Roadmap

Order of work. Each step ends with tests, docs and a push to `rust-rewrite`.

1. ✓ Workspace, foundation (`lume-geometry`, `lume-motion`, `lume-config`),
   display lists (`lume-scene`), platform contract and headless host.
2. ✓ Dock core (`lume-dock`): items, layout, magnification, drag and drop,
   menus, drawing; new icon set; preview tool.
3. ✓ (compiles, not yet run) `lume-platform-windows`: layered surfaces, Direct2D scene renderer,
   vblank frame clock, pointer and OLE drop input, program list via WinEvent
   hooks, shortcut and icon workers, robust window activation (#88, #121,
   #147, #172), menus with Explorer's context menu, Start/Win+X/tray
   overflow, recycle worker, backdrop luminance sampling.
4. ✓ (compiles, not yet run) `apps/lume-shell`: composition root; runs the
   dock on Windows.
4b. First run on a Windows machine: fix what breaks, measure idle CPU and
   memory, compare with the original side by side.
5. ✓ (compiles, not yet run) Dock extras: window preview gallery (#57),
   summon shortcut over fullscreen apps (#139), one dock per monitor.
5b. ✓ (compiles, not yet run) Liquid glass, frosted and acrylic
   (`lume-material`): the original shaders over the wallpaper, no screen
   capture (#3, #13, #20, #65, #80, #149).
5c. ✓ (compiles, not yet run) Genie minimize and restore from the dock
   without a global hook (#35, #44; D42), edge summon back as an option
   (#127, #137) and keeping the dock on top (#8, #160; D43).
6. ✓ (compiles, not yet run) Launchpad (`lume-launchpad`): desktop items
   and added files in a paged glass panel above the dock, droplet opening,
   search with IME, paging, drag to arrange and into collections, file drops,
   remove from launchpad; shared shelf in `lume-shelf`.
6b. ✓ (compiles, not yet run) Collections in the launchpad: the view
   growing out of its tile, its own search and 3 × 3 pages, arranging,
   dragging out; item menus (pin, show in Explorer, remove, take out);
   collection menus (on the dock, rename at the label, delete); the add
   button's file and folder picker and new collections.
6c. ✓ (compiles, not yet run) The dock's collection popup: the same
   feature, compact (D40), with rename from the dock's menu.
6d. ✓ (compiles, not yet run) Dragging launchpad and popup items out to the
   dock, a folder or the desktop, in any direction (D41).
7. ✓ (compiles, not yet run) Control center (`lume-control-center`, D44):
   Wi-Fi, Bluetooth, hotspot and airplane tiles, volume and brightness,
   output and display pickers, the Wi-Fi and Bluetooth pages with joining
   (#41, #72); the notification area keeps Explorer's own overflow, opened
   and closed again from the dock (#135, D45).
8. ✓ (compiles, not yet run) Dynamic island (`lume-island`, D47–D49):
   idle, compact and expanded media views, notices from QQ and WeChat, the
   hanging and capsule shapes, auto-hide, hover-expand, fullscreen
   stepping aside, one per monitor or every monitor; switched from the
   dock's menu until the settings page exists. Without remote messages
   (#45, #82, #84, #85, #87, #119, #131).
8b. Island reminders (to-dos, water, standing, sleep, off-work), the
   notice history and the clipboard and file-stash pages, with the widgets'
   data (step 10).
9. ✓ (compiles, not yet run) Wallpaper (`lume-wallpaper`, D51): the local
   library and per-screen choices in the original's files, stills as the
   system wallpaper (lock screen included, #61), videos in one mpv per
   screen with independent recovery (#31, #58), fullscreen pausing that
   sees exclusive games (#42, #123); monitors keep the original's ids
   (D50).
9b. ✓ (compiles, not yet run) Taskbar (`lume-taskbar`, D52): auto-hide,
   fully hidden and Windows 10 transparency with a crash-safe journal
   (#19, #116, #155); Windows 11 transparency (TranslucentTB's injected
   core) left out.
10. Desktop icons, organizer and widgets (#4, #16, #18, #159, #163), settings
    pages through WebView2 (`lume-webview`).
    - ✓ (compiles, not yet run) The widget kit (`lume-widget`, D55) and the
      time widget (`lume-clock`, D56); Lume's own notification-area icon
      (D54).
    - ✓ (compiles, not yet run) Dates and the lunar calendar
      (`lume-calendar`, D57); panel widgets, the countdown and the tomato
      timer (`lume-countdown`, `lume-pomodoro`, D58).
    - ✓ (compiles, not yet run) The calendar widget
      (`lume-calendar-widget`, D59): spacious, split and island months,
      the four squares, the month picker and the day tooltip.
    - ✓ (compiles, not yet run) The almanac widget (`lume-almanac`, D60).
    - ✓ (compiles, not yet run) To-do (D61): the shared list
      (`lume-todo`), the today to-do widget (`lume-today-todo`) and the
      task editor (`lume-todo-editor`).
    - ✓ (compiles, not yet run) The calendar's to-do board (样式三) and
      items in its day cells (D62).
    - ✓ (compiles, not yet run) The performance widget
      (`lume-performance`, D63).
    - ✓ (compiles, not yet run) The weather widget (`lume-weather`,
      D64), and the calendar's 样式四 weather line.
    - Started, not finished: 图标隐藏 (`lume-desktop-icons`): its rules,
      file and the platform contract are written and tested; the Windows
      side and the shell wiring are not.
    - Not started: notes (needs the WebView2 host), the settings page,
      the organizer, the radial menu and screenshot editor, the audio
      spectrum, 时光, island reminders and the island's pages.

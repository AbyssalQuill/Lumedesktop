# lume-widget

What every desktop widget shares, so a widget crate keeps only its own
drawing and settings (D55).

| Module | What it does | Original |
|---|---|---|
| `place` | saved physical pixels ⇄ logical, keeping a grip on screen, centring | `clock_window_bounds.h` |
| `snap` | catching other widgets' edges (aligned or 8 DIP beside) and the work area | `core/widget/snap_geometry.h` |
| `frame` | drag, resize from edges and corners, resize cursors, blue guides | `native_clock_window.cpp`, `widget_snap_protocol.h` |
| `board` | where the widgets are; edges one widget lights on another | window messages between widgets |
| `menu` | 新建, 材质设置, 打开设置, 锁定位置, 关闭组件 | `widget_ui/LumeWidgetMenu.cpp` |
| `look` | the four materials by their saved numbers, corner radii | `widget_corner.h` |
| `panel` | one-panel widgets: the shared widget file, first placement, the `ShowPanel` menu, a `Content` to fill | `apps/shell/widget_shell.h`, `core/widget/widget_preferences.cpp` |
| `instances` | copies' file names, paused copies, free slots | `apps/shell/widget_instances.h` |

A widget implements `Widget` (events in, `Request`s out) and, when the
shell may keep several, `Instance` (open from a file, start fresh, switch).
The shell owns the `Board` and passes it to every widget's events.

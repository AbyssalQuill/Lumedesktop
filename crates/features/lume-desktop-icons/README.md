# lume-desktop-icons

图标隐藏, from `core/desktop_icons` and `apps/shell/desktop_icons_session.cpp`:
a double-click on the bare desktop hides or shows its icons (kept in the
original's `desktop-icons-preferences.json`), and optionally the icons go
after a few idle seconds and come back at the next input.

**Not finished.** The rules and the file are done and tested
(`lib.rs`, `tests.rs`) against `lume_platform::desktop_icons`. The Windows
side (finding Explorer's desktop list, raw input, the hit test) is not
written: the backend reports no desktop, and the shell does not start
the feature yet.

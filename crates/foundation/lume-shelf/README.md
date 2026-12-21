# lume-shelf

The desktop arrangement shared by the dock and the launchpad, stored in
`dock-preferences.json` next to the dock's own settings (the original keeps
them in one file, `core/dock/dock_model.h`).

- `Shelf`: paths added to the launchpad, desktop items hidden from it, the
  saved order, and collections ("收纳").
- `Shelf::entries`: what the launchpad lists, in order
  (`core/dock/dock_model.cpp:395-449`).
- `search_key`, `matches`: the launchpad search (`dock_model.cpp:463`).
- `path_key`: case-insensitive identity of a Windows path.

Plain data and functions: no platform, no I/O. Names come from the caller,
which asks the platform.

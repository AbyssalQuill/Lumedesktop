# lume-platform

The contract between features and Windows.

- `Host`: surfaces (create, place, layer, hit region, present a scene),
  frame requests, text measuring, backdrop luminance, hotkeys, menus,
  Explorer commands (Start, Win+X, tray overflow), recycling.
- `Apps`: running programs, target descriptions, icons, launch, focus,
  minimize, close. Backed by caches the backend keeps current off the UI
  thread; nothing here blocks.
- `App`: what a feature implements (`start`, `event`).
- `headless::HeadlessHost`: in-memory host for tests and previews; records
  every request.

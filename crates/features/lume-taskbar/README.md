# lume-taskbar

The Windows taskbar beside the dock: auto-hidden, fully hidden or
see-through (Windows 10), in the original's `taskbar-state.json`, with a
recovery journal written before every change, so a crash never leaves the
taskbar hidden; see D52. The system calls are `lume_platform::Taskbar`.

Entry points: `TaskbarControl::new(data_dir)`, `start` (replays the
journal, then applies the choices), `set`, `event` (puts everything back
on exit).

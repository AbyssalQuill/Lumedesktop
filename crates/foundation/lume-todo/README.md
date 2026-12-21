# lume-todo

The shared to-do list, ported from the original's `core/todo`. No window,
no platform: the calendar, the to-do widgets, the editor and the island
all read and change the list through this crate.

| Module | What it is |
|---|---|
| `time` | Schedules, repeats (`next_occurrence`) and the default hour; local time from `lume_calendar::zone` |
| `model` | `Task`, `Patch`, reminders, sub-steps; the rules for changing a task; repeat projection |
| `codec` | `todo-data.json` version 1, unknown keys and the outbox kept |
| `store` | The list on disk: backup, `.corrupt` files, read-only newer versions, `dispatch` for commands |
| `sheet` | The editor's form: a task as the editor shows it, the commands that save what changed |
| `view` | What a day lists, in what order, and the blocks a time grid draws |

The list lives in `<data>/todo-data/local/todo-data.json`, the original's
signed-out list. See D61.

# lume-todo-editor

The to-do editor (添加任务 / 编辑任务), ported from the original's native
task sheet (`platform/windows/calendar/todo_sheet_window.cpp`) and its
picker (`calendar_todo_picker.cpp`). The shell opens it when a widget
sends `Request::EditTodo`; it saves through the shared list in
`todo-data/local`.

| Module | What it is |
|---|---|
| `layout` | Where every part of the sheet goes (`Layout()`) |
| `editor` | The sheet's state; clicks, keys, the caret and saving |
| `draw` | The sheet's look (`Draw`, `DrawButton`) |
| `pop` | The date, time and choice cards, drawn on the sheet |
| `text` | Text boxes: one line, or the wrapping notes |

The form's rules are `lume_todo::sheet`. Keys: Enter in the name saves,
Enter in a sub-step box adds it, Ctrl+Enter saves anywhere, Tab moves
between boxes, Esc closes a card or the sheet. See D61.

![Adding a task; editing one with the date card; sub-steps and notes](../../../docs/images/todo-editor.png)

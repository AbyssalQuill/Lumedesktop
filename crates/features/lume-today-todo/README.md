# lume-today-todo

The today to-do widget (今日待办), ported from `platform/windows/today_todo`
and `apps/shell/today_todo_session.cpp`. A panel widget
(`lume_widget::panel`) with the shared widget file
`today-todo-preferences.json`.

It lists today's items from the shared list, repeats included, with the
done count; the ring ticks an item off or back, the wheel scrolls, and the
menu opens the to-do editor to edit, delete or add. A change tells the
other widgets to read the list again. See D61.

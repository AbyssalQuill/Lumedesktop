# lume-field

A text field's editing, shared by the launchpad's search, the control
center's Wi-Fi password and the to-do editor's boxes: caret, selection, word moves, the
clipboard, one step of undo and IME composition, with the keys a Windows
`EDIT` box knows. Drawing is the caller's (`Field::display`).

`Field::new(limit, lines)` sets the length limit and the notes mode (line
breaks, Up and Down between lines, pastes keep their lines).

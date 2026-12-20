# lume-scene

The display list features draw into. A `Scene` is a flat `Vec<Op>` in scene
units with a `scale` (logical pixels per unit), so a feature can lay out in
its own design units (the dock zooms with its icon size setting).

Ops: glass `Backdrop` (liquid glass, frosted, acrylic, none), shapes,
dashed strokes, lines, tinted SVG `Icon`s with an optional halo, platform
`Image`s and their `Reflection`, single-line `Text`, opacity groups.

`svg::to_svg` exports a scene for previews and golden tests.

# lume-geometry

Points, sizes, rects and DPI conversion in logical pixels. No dependencies.

- `Rect` is half-open (`contains` excludes the right and bottom edges).
- `Scale` converts between logical and physical pixels (`from_dpi(96)` is 1.0).
- `Edge` names the screen edge something is attached to.

# lume-icons

Lume's own icons, replacing the original dock's black PNG tiles.

| id | used for |
|---|---|
| `launchpad` | rocket |
| `tray` | notification area: three dots over a chevron |
| `control-center` | two sliders with knobs at opposite ends |
| `recycle-bin` | bin with lid |
| `bell` | the island's notice when the app sends no icon |

Rules for every icon:

- 24×24 viewBox, `fill="none" stroke="currentColor" stroke-width="1.75"`,
  round caps and joins.
- Fill only small dots and knobs (`fill="currentColor" stroke="none"`).
- No colors: the dock picks the ink from the brightness behind it.
- Optical size: the glyph should fill about 18 of the 24 units.

Add an icon: drop the SVG in `svg/`, add it to `ALL` (sorted) and `id` in
`src/lib.rs`, run the tests, and check it with `lume-dock-preview`.

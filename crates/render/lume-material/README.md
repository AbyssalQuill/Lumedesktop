# lume-material

The dock's plate materials, without any graphics API:

| File | Owns |
|---|---|
| `shaders/*.hlsl` | the original liquid and frosted glass pixel shaders, verbatim |
| `constants.rs` | their constant buffer, byte for byte, filled as the dock did |
| `shape.rs` | the smooth rounded outline and contour the liquid shader reads |
| `settings.rs` | the glass controls and their defaults |
| `acrylic.rs` | the CPU acrylic pane and the wallpaper atlas |
| `placement.rs` | where Windows puts the wallpaper on each monitor |

The Windows backend (`lume-platform-windows/src/material.rs`) compiles the
shaders, uploads the wallpaper and draws the lens. Why the wallpaper and not
a screen capture: `docs/DECISIONS.md`, D28.

The outline code is checked against the original C++ in `shape.rs`'s tests.
`NOTICE` carries the MIT attributions for ybouane/liquidglass and
iyinchao/liquid-glass-studio and must ship with binaries.

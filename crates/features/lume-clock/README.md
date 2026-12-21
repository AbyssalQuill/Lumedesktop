# lume-clock

The time widget (D56): the original's ten faces, each with its own place,
size, colour and material in `ui-preferences.json`.

![The ten faces](../../../docs/images/clock-faces.png)

| File | What it does |
|---|---|
| `style.rs` | the faces, their saved names and menu order; the two retired faces show 样式四 |
| `prefs.rs` | the original's file, schema 3, and files from before profiles |
| `draw.rs` | text faces fitted and centred by their ink; cards on a 170-unit square |
| `clock.rs` | one widget: menu, drag, 10 % strip steps, free card sizes, ticking |

Welfare, Mond and Inside Dream use the faces in `ui/assets/fonts` next to
`lume.exe` (GeosansLight, Ruthligos, Quicksand, Anurati, Allura, Futurist
Fixed-width; see `THIRD-PARTY.md` for their terms). The preview image is
drawn on Linux, so Segoe UI there is a stand-in.

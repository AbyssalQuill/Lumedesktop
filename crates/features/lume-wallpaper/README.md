# lume-wallpaper

Wallpapers per monitor from the local library, in the original's files
under `Wallpapers\` (`library.json`, `preferences.json`); see D50, D51.

| File | What |
|---|---|
| `wallpaper.rs` | `Wallpaper`: what each monitor shows, applying only changes, fullscreen pausing |
| `library.rs` | the library, the id rule, importing a picture or video |
| `playback.rs` | the per-monitor choices |
| `tests.rs` | behavior on the headless host |

Entry points: `Wallpaper::new(root)`, `start`, `set`, `import_and_set`,
`event`. Showing is `lume_platform::Wallpapers`: stills become the system
wallpaper, moving ones play in mpv behind the icons.

# lume-shell (`lume.exe`)

The composition root. Loads settings from `%LOCALAPPDATA%\Lume` (the
original's data folder, so an existing dock setup carries over), starts the
features and routes their requests. Platform-independent; `main.rs` hands it
to `lume_platform_windows::run`.

On Windows:

```sh
cargo run -p lume-shell --release
```

On first run (no settings file) the dock is switched on. "关闭 Dock" in the
dock's menu switches it off and, while the dock is the only feature, ends
the process.

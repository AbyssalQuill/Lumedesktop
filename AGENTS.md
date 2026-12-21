# AGENTS.md

Guide for anyone (human or AI agent) working on the Rust rewrite of Lume.
Read this first, then `docs/ARCHITECTURE.md`.

## What this is

A from-scratch Rust rewrite of the Lume Windows desktop shell. The C++
original lives in `native-rebuild/` and is the **reference for look and
behavior**: sizes, colors, materials, animation curves and interactions are
ported exactly, then improved where an upstream issue or a deliberate
decision says so. The code itself is new and should stay small.

Target: **Windows 10/11 only**. macOS and Windows 11 are design references,
not platforms.

## Commands

```sh
cargo test --workspace                     # all behavior tests (headless)
cargo clippy --workspace --all-targets     # pedantic, must stay clean
cargo fmt --all
cargo check --workspace --target x86_64-pc-windows-msvc --exclude lume-dock-preview
cargo run -p lume-dock-preview -- docs/images   # render dock and launchpad previews (SVG + PNG)
cargo run -p lume-shell --release               # on Windows: run lume.exe
```

## Where things are

| Need | Look in |
|---|---|
| Layer rules and crate map | `docs/ARCHITECTURE.md` |
| Why something differs from the original | `docs/DECISIONS.md` |
| What is verified and what is not | `docs/VERIFICATION.md` |
| What comes next | `docs/ROADMAP.md` |
| Exact behavior of the original dock | `docs/reference/original-dock.md` |
| Exact behavior of the original launchpad | `docs/reference/original-launchpad.md` |
| Known upstream bugs and requests | `docs/reference/upstream-issues.md` |
| A crate's purpose and entry points | that crate's `README.md` |
| Adding a desktop widget | `crates/kit/lume-widget/README.md`, then `lume-clock` as the example |

## Rules

1. **Port, don't redesign.** Before changing a feature, read the C++ code
   and its spec in `docs/reference/`. Copy numbers with a comment naming the
   original `file:line`. Every intentional difference gets a line in
   `docs/DECISIONS.md`.
2. **Layers only point down** (apps → features → kit → render/platform
   contract → foundation). Features never depend on each other; they send requests the
   shell routes.
3. **No `unsafe` outside platform backends.** The workspace forbids it;
   only `lume-platform-windows` and `lume-webview` may opt out.
4. **Never block the UI thread.** Shell COM, window enumeration, icon
   extraction and file operations run on backend workers and surface as
   cached data plus an event.
5. **Idle means zero.** Ask for frames only while something moves; present
   only when the scene changed.
6. **Test behavior on the headless host** (`lume_platform::headless`), the
   way a user would see it: pointer in, calls and scenes out.
7. User-visible strings are Chinese, matching the original.
8. Removed for good: account login, upstream wallpaper downloads, built-in
   music, update checks, island remote messages. Do not bring them back.

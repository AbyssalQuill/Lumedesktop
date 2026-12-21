//! `lume.exe`: Lume's main process.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod islands;
mod settings;
mod shell;
mod tray_popup;
mod widgets;

#[cfg(windows)]
fn main() {
    let exe = std::env::current_exe().unwrap_or_default();
    let app = shell::Shell::new(&shell::data_dir(), exe);
    if let Err(e) = lume_platform_windows::run(Box::new(app)) {
        eprintln!("[lume] {e}");
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!(
        "Lume runs on Windows only. On other systems, use `cargo test` and `lume-dock-preview`."
    );
    let _ = shell::data_dir;
    let _ = shell::Shell::new;
}

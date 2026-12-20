//! Renders dock frames to SVG and PNG without Windows, so layout, sizes and
//! the icon set can be reviewed on any machine:
//!
//! ```text
//! cargo run -p lume-dock-preview -- docs/images
//! ```
//!
//! Platform images (app icons) are drawn as colored placeholders and glass
//! materials as flat translucent fills; everything else is exact.

use std::path::{Path, PathBuf};

use lume_dock::{Dock, DockConfig, Kind, Preferences};
use lume_geometry::Point;
use lume_platform::headless::HeadlessHost;
use lume_platform::{
    App, AppWindow, Event, Modifiers, PointerEvent, Program, TargetInfo, WindowId,
};
use lume_scene::Color;

fn main() {
    let out = PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "docs/images".into()),
    );
    std::fs::create_dir_all(&out).expect("output folder");
    for (name, luminance, wallpaper) in [
        ("dark", 0.2, Color::rgb(0x2b, 0x3a, 0x4a)),
        ("light", 0.9, Color::rgb(0xe9, 0xed, 0xf2)),
    ] {
        let (mut dock, mut host) = sample(luminance);
        write(&out.join(format!("dock-{name}")), dock.scene(), wallpaper);
        hover(&mut dock, &mut host, "Mail");
        write(
            &out.join(format!("dock-{name}-hover")),
            dock.scene(),
            wallpaper,
        );
    }
    // The window gallery over a running app.
    let (mut dock, mut host) = sample(0.2);
    hover(&mut dock, &mut host, "Browser");
    for id in host.take_timers() {
        dock.event(&mut host, &Event::Timer(id));
    }
    settle(&mut dock, &mut host);
    let (_, gallery) = host.surface("dock-preview").expect("gallery");
    let scene = gallery.scene.clone().expect("gallery scene");
    write(
        &out.join("dock-gallery"),
        &scene,
        Color::rgb(0x2b, 0x3a, 0x4a),
    );
    println!("wrote previews to {}", out.display());
}

fn sample(luminance: f32) -> (Dock, HeadlessHost) {
    let mut host = HeadlessHost::new();
    host.luminance = Some(luminance);
    let pinned = ["Browser", "Mail", "Files", "Music", "Recycle Bin"];
    for name in pinned {
        host.apps.targets.insert(
            format!(r"C:\Links\{name}.lnk").into(),
            TargetInfo {
                name: name.into(),
                exe: Some(format!(r"C:\Apps\{name}\{name}.exe").into()),
                recycle_bin: name == "Recycle Bin",
                recyclable: true,
                opens_files: true,
            },
        );
    }
    host.apps.programs = vec![
        program(
            r"C:\Apps\Browser\Browser.exe",
            &["Lume 重构方案", "Rust 文档", "Pull request #1"],
            true,
        ),
        program(r"C:\Apps\Terminal\Terminal.exe", &["Terminal"], false),
    ];
    let prefs = Preferences {
        enabled: true,
        pinned: pinned
            .iter()
            .map(|n| format!(r"C:\Links\{n}.lnk").into())
            .collect(),
        ..Default::default()
    };
    let mut dock = Dock::new(
        prefs,
        DockConfig {
            lume_exe: r"C:\Lume\Lume.exe".into(),
            monitor: None,
        },
    );
    dock.start(&mut host);
    (dock, host)
}

fn program(exe: &str, titles: &[&str], foreground: bool) -> Program {
    let name = exe
        .rsplit('\\')
        .next()
        .unwrap_or(exe)
        .trim_end_matches(".exe");
    Program {
        exe: exe.into(),
        name: name.into(),
        windows: titles
            .iter()
            .zip(1u64..)
            .map(|(title, n)| AppWindow {
                id: WindowId(n + exe.len() as u64 * 100),
                title: (*title).into(),
                minimized: false,
            })
            .collect(),
        foreground,
    }
}

fn hover(dock: &mut Dock, host: &mut HeadlessHost, name: &str) {
    let surface = host.surface("dock").expect("dock surface").0;
    let i = dock
        .items()
        .iter()
        .position(|i| i.kind == Kind::Pinned && i.name == name)
        .expect("item");
    let at = icon_center(dock, i);
    dock.event(
        host,
        &Event::Pointer {
            surface,
            position: at,
            event: PointerEvent::Move,
            modifiers: Modifiers::default(),
        },
    );
    settle(dock, host);
}

fn settle(dock: &mut Dock, host: &mut HeadlessHost) {
    let mut t = 0.0;
    while host.take_frame_request() && t < 3.0 {
        t += 1.0 / 60.0;
        dock.event(host, &Event::Frame { time: t });
    }
}

/// Center of item `i` in scene units, recovered from the drawn scene.
fn icon_center(dock: &Dock, i: usize) -> Point {
    let x = lume_dock::metrics::PADDING
        + dock.items()[..i]
            .iter()
            .map(|it| {
                lume_dock::metrics::item_width(it.kind == Kind::Separator, 1.0)
                    + dock.prefs().icon_spacing as f32
            })
            .sum::<f32>()
        + lume_dock::metrics::ICON / 2.0;
    let left = (dock.scene().size.width - plate_length(dock)) / 2.0;
    Point::new(
        left + x,
        lume_dock::metrics::BASELINE - lume_dock::metrics::ICON / 2.0,
    )
}

fn plate_length(dock: &Dock) -> f32 {
    lume_dock::metrics::rest_length(
        dock.items().iter().map(|i| i.kind == Kind::Separator),
        dock.prefs().icon_spacing as f32,
    )
}

fn write(base: &Path, scene: &lume_scene::Scene, wallpaper: Color) {
    let svg = lume_scene::svg::to_svg(scene, &lume_icons::inner, Some(wallpaper));
    std::fs::write(base.with_extension("svg"), &svg).expect("write svg");
    let mut options = resvg::usvg::Options::default();
    options.fontdb_mut().load_system_fonts();
    let tree = resvg::usvg::Tree::from_str(&svg, &options).expect("valid svg");
    let size = tree.size().to_int_size();
    let scale = 2.0;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(
        (size.width() as f32 * scale) as u32,
        (size.height() as f32 * scale) as u32,
    )
    .expect("pixmap");
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    pixmap
        .save_png(base.with_extension("png"))
        .expect("write png");
}

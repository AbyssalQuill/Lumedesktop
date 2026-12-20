//! Rasterizes `lume-icons` glyphs with resvg, tinted and with an optional
//! halo, into straight-alpha BGRA pixels.

use lume_scene::{Color, IconRef};

fn hex(c: Color) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
}

pub fn rasterize(icon: IconRef, px: u32) -> Option<Vec<u8>> {
    let inner = lume_icons::inner(icon.id)?;
    let halo = icon.halo.map_or_else(String::new, |h| {
        format!(
            r#"<g color="{}" opacity="{:.3}" stroke-width="4">{inner}</g>"#,
            hex(h),
            h.alpha()
        )
    });
    let doc = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="{px}" height="{px}">{halo}<g color="{}" opacity="{:.3}">{inner}</g></svg>"#,
        hex(icon.color),
        icon.color.alpha()
    );
    let tree = resvg::usvg::Tree::from_str(&doc, &resvg::usvg::Options::default()).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(px, px)?;
    let k = px as f32 / tree.size().width();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(k, k),
        &mut pixmap.as_mut(),
    );
    // tiny-skia is premultiplied RGBA; convert to straight BGRA.
    let mut out = pixmap.take();
    for p in out.chunks_exact_mut(4) {
        let a = u16::from(p[3]);
        for c in &mut p[..3] {
            *c = (u16::from(*c) * 255 + a / 2)
                .checked_div(a)
                .map_or(0, |v| v.min(255)) as u8;
        }
        p.swap(0, 2);
    }
    Some(out)
}

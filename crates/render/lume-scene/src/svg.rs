//! Scene → SVG export, for design previews and golden tests.
//!
//! Glass materials and platform images cannot be expressed in SVG; they are
//! drawn as flat stand-ins that keep the layout readable.

use std::fmt::Write;

use crate::{Align, Color, Font, Material, Op, Scene, Toward};
use lume_geometry::Rect;

/// Looks up the inner SVG markup (paths on a 24×24 grid using
/// `currentColor`) for an icon id.
pub type IconSource<'a> = &'a dyn Fn(&str) -> Option<&'static str>;

/// Renders `scene` as a standalone SVG document in logical pixels.
/// `background` paints the canvas first (a wallpaper-like color previews
/// translucency).
pub fn to_svg(scene: &Scene, icons: IconSource<'_>, background: Option<Color>) -> String {
    // Clip ids unique across calls, so several scenes can share a document.
    static CLIPS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let k = scene.scale;
    let (w, h) = (scene.size.width * k, scene.size.height * k);
    let mut out = String::new();
    let _ = write!(
        out,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}" font-family="Segoe UI, Microsoft YaHei UI, sans-serif">"#
    );
    if let Some(bg) = background {
        let _ = write!(
            out,
            r#"<rect width="{w}" height="{h}" fill="{}"/>"#,
            rgb(bg)
        );
    }
    let _ = write!(out, r#"<g transform="scale({k})">"#);
    let mut defs = String::new();
    let mut depth = 0usize;
    for (n, op) in scene.ops().iter().enumerate() {
        match op {
            Op::Backdrop {
                rect,
                radius,
                material,
                ..
            } => {
                let fill = match material {
                    Material::LiquidGlass => Color::rgba(255, 255, 255, 46),
                    Material::Frosted => Color::rgba(222, 232, 240, 110),
                    Material::Acrylic(a) => a.tint.with_alpha(a.opacity),
                    Material::None => Color::rgba(255, 255, 255, 1),
                };
                rect_el(&mut out, *rect, *radius, &fill_attr(fill));
                if matches!(material, Material::LiquidGlass | Material::Frosted) {
                    rect_el(
                        &mut out,
                        *rect,
                        *radius,
                        r##"fill="none" stroke="#fff" stroke-opacity=".35""##,
                    );
                }
            }
            Op::Shadow {
                rect,
                radius,
                blur,
                offset,
                color,
            } => {
                let _ = write!(
                    defs,
                    r#"<filter id="f{n}" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="{:.2}"/></filter>"#,
                    blur / 2.0
                );
                rect_el(
                    &mut out,
                    rect.translate(*offset),
                    *radius,
                    &format!(r#"{} filter="url(#f{n})""#, fill_attr(*color)),
                );
            }
            Op::RoundedRect { rect, radius, fill } => {
                rect_el(&mut out, *rect, *radius, &fill_attr(*fill));
            }
            Op::Stroke {
                rect,
                radius,
                width,
                color,
                dashed,
            } => {
                let dash = if *dashed {
                    format!(
                        r#" stroke-dasharray="{:.2} {:.2}""#,
                        width * 3.0,
                        width * 2.0
                    )
                } else {
                    String::new()
                };
                rect_el(
                    &mut out,
                    *rect,
                    *radius,
                    &format!(
                        r#"fill="none" {} stroke-width="{width}"{dash}"#,
                        stroke_attr(*color)
                    ),
                );
            }
            Op::Line {
                from,
                to,
                width,
                color,
                round,
            } => {
                let cap = if *round {
                    r#" stroke-linecap="round""#
                } else {
                    ""
                };
                let _ = write!(
                    out,
                    r#"<line x1="{:.2}" y1="{:.2}" x2="{:.2}" y2="{:.2}" stroke-width="{width}"{cap} {}/>"#,
                    from.x,
                    from.y,
                    to.x,
                    to.y,
                    stroke_attr(*color)
                );
            }
            Op::Ellipse { rect, fill } => {
                let c = rect.center();
                let _ = write!(
                    out,
                    r#"<ellipse cx="{:.2}" cy="{:.2}" rx="{:.2}" ry="{:.2}" {}/>"#,
                    c.x,
                    c.y,
                    rect.width() / 2.0,
                    rect.height() / 2.0,
                    fill_attr(*fill)
                );
            }
            Op::Path { path, fill } => {
                let mut d = String::new();
                for el in path {
                    let _ = match el {
                        crate::PathEl::MoveTo(p) => write!(d, "M{:.2} {:.2}", p.x, p.y),
                        crate::PathEl::LineTo(p) => write!(d, "L{:.2} {:.2}", p.x, p.y),
                        crate::PathEl::CubicTo(a, b, p) => write!(
                            d,
                            "C{:.2} {:.2} {:.2} {:.2} {:.2} {:.2}",
                            a.x, a.y, b.x, b.y, p.x, p.y
                        ),
                        crate::PathEl::Close => write!(d, "Z"),
                    };
                }
                let _ = write!(out, r#"<path d="{d}" {}/>"#, fill_attr(*fill));
            }
            Op::Icon { rect, icon } => {
                let inner = icons(icon.id)
                    .unwrap_or(r#"<rect x="4" y="4" width="16" height="16" rx="4"/>"#);
                let s = rect.width() / 24.0;
                let place = format!("translate({:.2} {:.2}) scale({s:.4})", rect.x(), rect.y());
                if let Some(halo) = icon.halo {
                    let _ = write!(
                        out,
                        r#"<g transform="{place}" color="{}" opacity="{:.3}" stroke-width="4">{inner}</g>"#,
                        rgb(halo),
                        halo.alpha()
                    );
                }
                let _ = write!(
                    out,
                    r#"<g transform="{place}" color="{}" opacity="{:.3}">{inner}</g>"#,
                    rgb(icon.color),
                    icon.color.alpha()
                );
            }
            Op::Image { rect, image } => {
                let hue = (image.0 * 47) % 360;
                rect_el(
                    &mut out,
                    *rect,
                    rect.width() * 0.22,
                    &format!(r#"fill="hsl({hue} 55% 58%)""#),
                );
            }
            Op::Reflection {
                rect,
                image,
                ratio,
                toward,
            } => {
                let hue = (image.0 * 47) % 360;
                let (x2, y2) = match toward {
                    Toward::Down => (0, 1),
                    Toward::Up => (0, -1),
                    Toward::Right => (1, 0),
                    Toward::Left => (-1, 0),
                };
                let (x1, y1) = (i32::from(x2 < 0), i32::from(y2 < 0));
                let _ = write!(
                    defs,
                    r#"<linearGradient id="r{n}" x1="{x1}" y1="{y1}" x2="{}" y2="{}"><stop offset="0" stop-color="hsl({hue} 55% 58%)" stop-opacity=".5"/><stop offset="{ratio:.3}" stop-color="hsl({hue} 55% 58%)" stop-opacity="0"/></linearGradient>"#,
                    x1 + x2,
                    y1 + y2
                );
                rect_el(
                    &mut out,
                    *rect,
                    rect.width() * 0.22,
                    &format!(r#"fill="url(#r{n})""#),
                );
            }
            Op::Text { rect, text, style } => {
                let (x, anchor) = match style.align {
                    Align::Start => (rect.x(), "start"),
                    Align::Center => (rect.center().x, "middle"),
                    Align::End => (rect.right(), "end"),
                };
                let y = rect.center().y + style.size * 0.35;
                let family = match style.font {
                    Font::Ui => String::new(),
                    Font::Family(name) => format!(r#" font-family="{}""#, escape(name)),
                };
                let spacing = if style.spacing == 0.0 {
                    String::new()
                } else {
                    format!(r#" letter-spacing="{:.2}""#, style.spacing * 2.0)
                };
                let _ = write!(
                    out,
                    r#"<text x="{x:.2}" y="{y:.2}" font-size="{}" font-weight="{}"{family}{spacing} text-anchor="{anchor}" {}>{}</text>"#,
                    style.size,
                    style.weight,
                    fill_attr(style.color),
                    escape(text)
                );
            }
            Op::Thumbnail {
                rect,
                window,
                opacity,
            } => {
                // A stand-in window: title bar over a lighter body.
                let hue = (window * 61) % 360;
                let bar = rect.height().min(14.0);
                let _ = write!(out, r#"<g opacity="{opacity:.3}">"#);
                rect_el(
                    &mut out,
                    *rect,
                    0.0,
                    &format!(r#"fill="hsl({hue} 25% 88%)""#),
                );
                rect_el(
                    &mut out,
                    Rect::new(rect.x(), rect.y(), rect.width(), bar),
                    0.0,
                    &format!(r#"fill="hsl({hue} 30% 70%)""#),
                );
                out.push_str("</g>");
            }
            Op::GlassPanel { rect, radius } => {
                let r = radius.unwrap_or(rect.width().min(rect.height()) / 2.0);
                rect_el(
                    &mut out,
                    *rect,
                    r,
                    r##"fill="#fff" fill-opacity=".16" stroke="#fff" stroke-opacity=".25""##,
                );
            }
            Op::PushOpacity(a) => {
                let _ = write!(out, r#"<g opacity="{a:.3}">"#);
                depth += 1;
            }
            Op::PushTransform { scale, offset } => {
                let _ = write!(
                    out,
                    r#"<g transform="translate({:.2} {:.2}) scale({scale:.4})">"#,
                    offset.dx, offset.dy
                );
                depth += 1;
            }
            Op::PushClip(r) => {
                let clips = CLIPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let _ = write!(
                    out,
                    r#"<clipPath id="clip{clips}"><rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}"/></clipPath><g clip-path="url(#clip{clips})">"#,
                    r.x(),
                    r.y(),
                    r.width(),
                    r.height()
                );
                depth += 1;
            }
            Op::PopOpacity | Op::PopTransform | Op::PopClip => {
                if depth > 0 {
                    depth -= 1;
                    out.push_str("</g>");
                }
            }
        }
    }
    for _ in 0..depth {
        out.push_str("</g>");
    }
    out.push_str("</g>");
    if !defs.is_empty() {
        let _ = write!(out, "<defs>{defs}</defs>");
    }
    out.push_str("</svg>\n");
    out
}

fn rect_el(out: &mut String, r: Rect, radius: f32, attrs: &str) {
    let radius = radius.min(r.width() / 2.0).min(r.height() / 2.0).max(0.0);
    let _ = write!(
        out,
        r#"<rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" rx="{radius:.2}" {attrs}/>"#,
        r.x(),
        r.y(),
        r.width(),
        r.height()
    );
}

fn rgb(c: Color) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
}

fn fill_attr(c: Color) -> String {
    format!(r#"fill="{}" fill-opacity="{:.3}""#, rgb(c), c.alpha())
}

fn stroke_attr(c: Color) -> String {
    format!(r#"stroke="{}" stroke-opacity="{:.3}""#, rgb(c), c.alpha())
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{IconRef, TextStyle};
    use lume_geometry::Size;

    #[test]
    fn exports_balanced_groups() {
        let mut s = Scene::new(Size::new(100.0, 50.0));
        s.with_opacity(0.5, |s| {
            s.push(Op::RoundedRect {
                rect: Rect::new(0.0, 0.0, 10.0, 10.0),
                radius: 3.0,
                fill: Color::WHITE,
            });
            s.push(Op::Icon {
                rect: Rect::new(0.0, 0.0, 24.0, 24.0),
                icon: IconRef {
                    id: "x",
                    color: Color::BLACK,
                    halo: Some(Color::WHITE),
                },
            });
            s.push(Op::Text {
                rect: Rect::new(0.0, 20.0, 100.0, 20.0),
                text: "a<b".into(),
                style: TextStyle {
                    size: 12.0,
                    weight: 400,
                    color: Color::BLACK,
                    align: Align::Center,
                    ..TextStyle::default()
                },
            });
        });
        let svg = to_svg(
            &s,
            &|_| Some("<path d=\"M0 0\"/>"),
            Some(Color::rgb(10, 20, 30)),
        );
        assert_eq!(svg.matches("<g").count(), svg.matches("</g>").count());
        assert!(svg.contains("a&lt;b"));
        assert!(svg.starts_with("<svg") && svg.trim_end().ends_with("</svg>"));
    }
}

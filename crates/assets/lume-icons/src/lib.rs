//! Lume's own icons.
//!
//! They replace the original dock's black PNG tiles for its function items
//! (launchpad, control center, notification area, recycle bin). The style is
//! "minimal transparent": bare line glyphs with no tile behind them, 24×24
//! grid, 1.75 rounded strokes, filled only for small dots and knobs, always
//! `currentColor`. The dock picks the color from the brightness behind it,
//! so the same glyph works on light and dark wallpapers.
//!
//! The SVG files in `svg/` are the source of truth. See `README.md` before
//! adding one.

/// Every icon as `(id, full SVG document)`, sorted by id.
pub const ALL: &[(&str, &str)] = &[
    ("control-center", include_str!("../svg/control-center.svg")),
    ("launchpad", include_str!("../svg/launchpad.svg")),
    ("recycle-bin", include_str!("../svg/recycle-bin.svg")),
    ("tray", include_str!("../svg/tray.svg")),
];

/// Icon ids as constants, so typos fail to compile.
pub mod id {
    pub const CONTROL_CENTER: &str = "control-center";
    pub const LAUNCHPAD: &str = "launchpad";
    pub const RECYCLE_BIN: &str = "recycle-bin";
    pub const TRAY: &str = "tray";
}

/// The full SVG document for `id`.
pub fn svg(id: &str) -> Option<&'static str> {
    ALL.binary_search_by(|(name, _)| name.cmp(&id))
        .ok()
        .map(|i| ALL[i].1)
}

/// The markup inside the `<svg>` element, with the shared stroke style
/// applied, ready to embed in a larger SVG on a 24×24 grid.
pub fn inner(id: &str) -> Option<&'static str> {
    INNER.get_or_init(|| {
        ALL.iter()
            .map(|(name, doc)| {
                let body = body_of(doc);
                let wrapped = format!(
                    r#"<g fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">{body}</g>"#
                );
                (*name, &*Box::leak(wrapped.into_boxed_str()))
            })
            .collect()
    })
    .iter()
    .find(|(name, _)| *name == id)
    .map(|(_, s)| *s)
}

static INNER: std::sync::OnceLock<Vec<(&'static str, &'static str)>> = std::sync::OnceLock::new();

fn body_of(doc: &str) -> &str {
    let start = doc.find('>').map_or(0, |i| i + 1);
    let end = doc.rfind("</svg>").unwrap_or(doc.len());
    doc[start..end].trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorted_unique_and_well_formed() {
        for pair in ALL.windows(2) {
            assert!(
                pair[0].0 < pair[1].0,
                "ALL must stay sorted for binary search"
            );
        }
        for (name, doc) in ALL {
            assert!(
                doc.starts_with("<svg") && doc.trim_end().ends_with("</svg>"),
                "{name}"
            );
            assert!(
                doc.contains(r#"viewBox="0 0 24 24""#),
                "{name} must use the 24 grid"
            );
            assert!(
                !doc.contains("#000") && !doc.contains("black"),
                "{name} must use currentColor"
            );
        }
    }

    #[test]
    fn lookups() {
        assert!(svg(id::RECYCLE_BIN).is_some());
        assert!(svg("nope").is_none());
        let inner = inner(id::LAUNCHPAD).unwrap();
        assert!(inner.starts_with("<g") && !inner.contains("<svg"));
    }
}

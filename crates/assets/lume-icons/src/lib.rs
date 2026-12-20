//! Lume's own icons.
//!
//! They replace the original dock's black PNG tiles for its function items
//! (launchpad, control center, notification area, recycle bin), and draw
//! the control center's own glyphs. The style is
//! "minimal transparent": bare line glyphs with no tile behind them, 24×24
//! grid, 1.75 rounded strokes, filled only for small dots and knobs, always
//! `currentColor`. The dock picks the color from the brightness behind it,
//! so the same glyph works on light and dark wallpapers.
//!
//! The SVG files in `svg/` are the source of truth. See `README.md` before
//! adding one.

/// Every icon as `(id, full SVG document)`, sorted by id.
pub const ALL: &[(&str, &str)] = &[
    ("airplane", include_str!("../svg/airplane.svg")),
    ("back", include_str!("../svg/back.svg")),
    ("battery", include_str!("../svg/battery.svg")),
    ("bell", include_str!("../svg/bell.svg")),
    ("bluetooth", include_str!("../svg/bluetooth.svg")),
    ("check", include_str!("../svg/check.svg")),
    ("chevron-down", include_str!("../svg/chevron-down.svg")),
    ("chevron-right", include_str!("../svg/chevron-right.svg")),
    ("control-center", include_str!("../svg/control-center.svg")),
    ("device", include_str!("../svg/device.svg")),
    ("ethernet", include_str!("../svg/ethernet.svg")),
    ("gear", include_str!("../svg/gear.svg")),
    ("hotspot", include_str!("../svg/hotspot.svg")),
    ("launchpad", include_str!("../svg/launchpad.svg")),
    ("muted", include_str!("../svg/muted.svg")),
    ("offline", include_str!("../svg/offline.svg")),
    ("recycle-bin", include_str!("../svg/recycle-bin.svg")),
    ("refresh", include_str!("../svg/refresh.svg")),
    ("sun", include_str!("../svg/sun.svg")),
    ("tray", include_str!("../svg/tray.svg")),
    ("volume", include_str!("../svg/volume.svg")),
    ("wifi", include_str!("../svg/wifi.svg")),
    ("wifi-1", include_str!("../svg/wifi-1.svg")),
    ("wifi-2", include_str!("../svg/wifi-2.svg")),
    ("wifi-3", include_str!("../svg/wifi-3.svg")),
];

/// Icon ids as constants, so typos fail to compile.
pub mod id {
    pub const AIRPLANE: &str = "airplane";
    pub const BACK: &str = "back";
    pub const BATTERY: &str = "battery";
    pub const BELL: &str = "bell";
    pub const BLUETOOTH: &str = "bluetooth";
    pub const CHECK: &str = "check";
    pub const CHEVRON_DOWN: &str = "chevron-down";
    pub const CHEVRON_RIGHT: &str = "chevron-right";
    pub const CONTROL_CENTER: &str = "control-center";
    pub const DEVICE: &str = "device";
    pub const ETHERNET: &str = "ethernet";
    pub const GEAR: &str = "gear";
    pub const HOTSPOT: &str = "hotspot";
    pub const LAUNCHPAD: &str = "launchpad";
    pub const MUTED: &str = "muted";
    pub const OFFLINE: &str = "offline";
    pub const RECYCLE_BIN: &str = "recycle-bin";
    pub const REFRESH: &str = "refresh";
    pub const SUN: &str = "sun";
    pub const TRAY: &str = "tray";
    pub const VOLUME: &str = "volume";
    pub const WIFI: &str = "wifi";
    pub const WIFI_1: &str = "wifi-1";
    pub const WIFI_2: &str = "wifi-2";
    pub const WIFI_3: &str = "wifi-3";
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

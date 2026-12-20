//! How Lume names a monitor in settings, exactly as the original did
//! (`platform/windows/display_monitors.cpp`), so a saved screen choice and
//! a per-screen wallpaper survive the rewrite and Windows renumbering
//! `\\.\DISPLAYn`. [`crate::Monitor::identity`] is the id in decimal.

use std::collections::BTreeSet;

/// FNV-1a over each UTF-16 unit, upper-cased, low byte then high byte.
pub fn hash(identity: &str) -> u64 {
    let mut h: u64 = 14_695_981_039_346_656_037;
    for unit in identity.encode_utf16() {
        let v = upper(unit);
        h ^= u64::from(v & 0xff);
        h = h.wrapping_mul(1_099_511_628_211);
        h ^= u64::from(v >> 8);
        h = h.wrapping_mul(1_099_511_628_211);
    }
    if h == 0 { 1 } else { h }
}

/// `towupper` for one UTF-16 unit (surrogates unchanged).
fn upper(unit: u16) -> u16 {
    char::from_u32(u32::from(unit)).map_or(unit, |c| {
        let mut up = c.to_uppercase();
        match (up.next(), up.next()) {
            (Some(u), None) if (u as u32) < 0x1_0000 => u as u16,
            _ => unit,
        }
    })
}

/// A monitor known by its device paths (`DISPLAYCONFIG` target paths, or
/// `PNP` interface names), which stay the same across reboots and ports.
pub fn physical(prefix: &str, paths: &BTreeSet<String>) -> u64 {
    let mut identity = format!("LUME-PHYSICAL-DISPLAY-V1|{prefix}");
    for p in paths {
        identity.push('|');
        identity.push_str(p);
    }
    hash(&identity)
}

/// A monitor known only by its GDI name (`\\.\DISPLAY1`).
pub fn fallback(gdi_name: &str) -> u64 {
    hash(&format!("LUME-GDI-SOURCE-V1|{}", gdi_name.to_uppercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Values printed by the original C++ (`HashIdentity`), built with g++.
    #[test]
    fn ids_match_the_original() {
        let paths = BTreeSet::from([
            r"\\?\DISPLAY#DEL41A8#5&1234&0&UID4352#{E6F07B5F-EE97-4A90-B076-33F57BF4EAA7}"
                .to_owned(),
        ]);
        assert_eq!(
            physical("DISPLAYCONFIG", &paths),
            17_013_671_191_861_269_487
        );
        assert_eq!(fallback(r"\\.\DISPLAY1"), 7_682_632_325_769_018_100);
        assert_eq!(hash(r"\\.\display1"), 10_168_475_129_690_355_908);
    }
}

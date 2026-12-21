//! Where every widget is, shared by the shell: a dragged widget snaps to
//! the others and lights the edge it caught on them, as the original's
//! windows told each other (`widget_snap_protocol.h`).

use std::collections::BTreeMap;

use lume_geometry::Rect;

/// Widgets by key (any number unique among them, the shell hands them out).
#[derive(Debug, Default)]
pub struct Board {
    rects: BTreeMap<u32, Rect>,
    /// Edges lit on a widget by another one's drag.
    lit: BTreeMap<u32, u8>,
    dirty: Vec<u32>,
    data_changed: bool,
    /// Each weather widget's reading; the lowest key's is the one shown.
    weather: BTreeMap<u32, crate::Weather>,
}

impl Board {
    /// Where `key` is now; `None` takes it off (closed, hidden).
    pub fn place(&mut self, key: u32, rect: Option<Rect>) {
        if let Some(r) = rect {
            self.rects.insert(key, r);
        } else {
            self.rects.remove(&key);
            self.lit.remove(&key);
        }
    }

    /// Shared data (the to-do list) changed: every widget redraws, and
    /// those that show it read it again.
    pub fn data_changed(&mut self) {
        self.data_changed = true;
    }

    pub fn take_data_changed(&mut self) -> bool {
        std::mem::take(&mut self.data_changed)
    }

    /// What weather widget `key` shows now. A change to the one shown
    /// redraws everyone ([`Board::data_changed`]).
    pub fn offer_weather(&mut self, key: u32, weather: Option<crate::Weather>) {
        let before = self.weather().cloned();
        match weather {
            Some(w) => {
                self.weather.insert(key, w);
            }
            None => {
                self.weather.remove(&key);
            }
        }
        if self.weather() != before.as_ref() {
            self.data_changed = true;
        }
    }

    /// The weather to show (the first weather widget's).
    pub fn weather(&self) -> Option<&crate::Weather> {
        self.weather.values().next()
    }

    /// Every widget on the board.
    pub fn keys(&self) -> Vec<u32> {
        self.rects.keys().copied().collect()
    }

    /// Everyone else, with their keys.
    pub fn others(&self, key: u32) -> (Vec<u32>, Vec<Rect>) {
        self.rects
            .iter()
            .filter(|(k, _)| **k != key)
            .map(|(k, r)| (*k, *r))
            .unzip()
    }

    /// Lights `edges` on `key` (0 clears), to be redrawn by its owner.
    pub fn light(&mut self, key: u32, edges: u8) {
        let before = self.lit.get(&key).copied().unwrap_or(0);
        if before == edges {
            return;
        }
        if edges == 0 {
            self.lit.remove(&key);
        } else {
            self.lit.insert(key, edges);
        }
        if !self.dirty.contains(&key) {
            self.dirty.push(key);
        }
    }

    /// The edges another widget lit on `key`.
    pub fn lit(&self, key: u32) -> u8 {
        self.lit.get(&key).copied().unwrap_or(0)
    }

    /// Widgets whose lit edges changed since the last call.
    pub fn take_dirty(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.dirty)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn others_and_lights() {
        let mut b = Board::default();
        b.place(1, Some(Rect::new(0.0, 0.0, 10.0, 10.0)));
        b.place(2, Some(Rect::new(20.0, 0.0, 10.0, 10.0)));
        assert_eq!(b.others(1).0, vec![2]);
        b.light(2, 1);
        b.light(2, 1);
        assert_eq!(b.take_dirty(), vec![2]);
        assert_eq!(b.lit(2), 1);
        b.place(2, None);
        assert_eq!(b.lit(2), 0);
        assert!(b.others(1).0.is_empty());
    }
}

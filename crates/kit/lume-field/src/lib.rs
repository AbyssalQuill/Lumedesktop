//! A one-line text field: text, caret, selection, IME composition, and the
//! editing keys a Windows edit box knows (the original used a hidden
//! `EDIT` for these, `launchpad_window.cpp:1945`).
//!
//! Positions are byte offsets on `char` boundaries. Drawing is the
//! caller's: it asks [`Field::display`] what to show.

use std::ops::Range;

use lume_platform::{Key, Modifiers};

/// The longest query kept, in chars.
pub const MAX_CHARS: usize = 256;

/// Where copied and pasted text goes.
pub trait Clipboard {
    fn text(&self) -> Option<String>;
    fn set_text(&mut self, text: &str);
}

/// What a key did to the field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Outcome {
    /// The key was an editing key (the caller should not act on it too).
    pub handled: bool,
    /// The text changed.
    pub changed: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Field {
    text: String,
    caret: usize,
    /// The other end of the selection (equal to `caret` when none).
    anchor: usize,
    /// The IME's text still being composed, and its caret in chars.
    composition: Option<(String, usize)>,
    /// One step of undo, like the `EDIT` control: the text and caret
    /// before the last change.
    undo: Option<(String, usize)>,
}

impl Field {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.composition.is_none()
    }

    pub fn caret(&self) -> usize {
        self.caret
    }

    pub fn selection(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    pub fn composing(&self) -> bool {
        self.composition.is_some()
    }

    /// Empties the field (Esc, closing).
    pub fn clear(&mut self) -> bool {
        let changed = !self.text.is_empty();
        *self = Self::default();
        changed
    }

    /// What to draw: the text with the composition spliced in at the
    /// caret, the composition's byte range in it, and the caret's byte
    /// offset in it.
    pub fn display(&self) -> (String, Option<Range<usize>>, usize) {
        match &self.composition {
            None => (self.text.clone(), None, self.caret),
            Some((comp, at)) => {
                let sel = self.selection();
                let mut shown = String::with_capacity(self.text.len() + comp.len());
                shown.push_str(&self.text[..sel.start]);
                shown.push_str(comp);
                shown.push_str(&self.text[sel.end..]);
                let caret = sel.start + comp.char_indices().nth(*at).map_or(comp.len(), |(i, _)| i);
                (shown, Some(sel.start..sel.start + comp.len()), caret)
            }
        }
    }

    /// Typed text replaces the selection.
    pub fn insert(&mut self, text: &str) -> bool {
        self.composition = None;
        let clean: String = text.chars().filter(|c| !c.is_control()).collect();
        let sel = self.selection();
        let room = MAX_CHARS
            .saturating_sub(self.text.chars().count() - self.text[sel.clone()].chars().count());
        let clean: String = clean.chars().take(room).collect();
        if clean.is_empty() && sel.is_empty() {
            return false;
        }
        self.remember();
        self.text.replace_range(sel.clone(), &clean);
        self.caret = sel.start + clean.len();
        self.anchor = self.caret;
        true
    }

    /// The IME's composition; empty ends it.
    pub fn compose(&mut self, text: &str, caret: usize) {
        self.composition = (!text.is_empty()).then(|| (text.to_owned(), caret));
    }

    /// Places the caret at `at` (a byte offset into [`Field::text`]);
    /// with `extend` the selection grows to it (shift-click, drag).
    pub fn place(&mut self, at: usize, extend: bool) {
        let at = self.boundary(at.min(self.text.len()));
        self.caret = at;
        if !extend {
            self.anchor = at;
        }
    }

    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.caret = self.text.len();
    }

    /// Handles an editing key.
    pub fn key(&mut self, key: Key, m: Modifiers, clipboard: &mut dyn Clipboard) -> Outcome {
        let done = |changed| Outcome {
            handled: true,
            changed,
        };
        if self.composition.is_some() {
            return Outcome::default();
        }
        let word = m.ctrl;
        match key {
            Key::Left | Key::Right => {
                let sel = self.selection();
                let left = key == Key::Left;
                let to = if !m.shift && !sel.is_empty() && !word {
                    if left { sel.start } else { sel.end }
                } else if left {
                    self.back(self.caret, word)
                } else {
                    self.forward(self.caret, word)
                };
                self.place(to, m.shift);
                done(false)
            }
            Key::Home => {
                self.place(0, m.shift);
                done(false)
            }
            Key::End => {
                self.place(self.text.len(), m.shift);
                done(false)
            }
            Key::Backspace | Key::Delete => {
                if self.selection().is_empty() {
                    let to = if key == Key::Backspace {
                        self.back(self.caret, word)
                    } else {
                        self.forward(self.caret, word)
                    };
                    self.anchor = to;
                }
                done(self.insert(""))
            }
            Key::Char('A') if m.ctrl => {
                self.select_all();
                done(false)
            }
            Key::Char('C' | 'X') if m.ctrl => {
                let sel = self.selection();
                if !sel.is_empty() {
                    clipboard.set_text(&self.text[sel]);
                }
                done(key == Key::Char('X') && self.insert(""))
            }
            Key::Char('V') if m.ctrl => {
                let text = clipboard.text().unwrap_or_default();
                // A pasted line break ends the line, as in a one-line edit.
                let first = text.lines().next().unwrap_or_default().to_owned();
                done(self.insert(&first))
            }
            Key::Char('Z') if m.ctrl => {
                let Some((text, caret)) = self.undo.take() else {
                    return done(false);
                };
                self.remember();
                self.text = text;
                self.caret = caret.min(self.text.len());
                self.anchor = self.caret;
                done(true)
            }
            _ => Outcome::default(),
        }
    }

    fn remember(&mut self) {
        self.undo = Some((self.text.clone(), self.caret));
    }

    fn boundary(&self, mut at: usize) -> usize {
        while !self.text.is_char_boundary(at) {
            at -= 1;
        }
        at
    }

    /// One char (or word) back from `at`.
    fn back(&self, at: usize, word: bool) -> usize {
        let before = &self.text[..at];
        if !word {
            return before.char_indices().next_back().map_or(0, |(i, _)| i);
        }
        let mut chars = before.char_indices().rev().peekable();
        while chars.next_if(|(_, c)| c.is_whitespace()).is_some() {}
        let Some(&(mut start, first)) = chars.peek() else {
            return 0;
        };
        let kind = class(first);
        for (i, c) in chars {
            if class(c) != kind {
                break;
            }
            start = i;
        }
        start
    }

    /// One char (or word, then the spaces after it) forward from `at`.
    fn forward(&self, at: usize, word: bool) -> usize {
        let after = &self.text[at..];
        if !word {
            return at + after.chars().next().map_or(0, char::len_utf8);
        }
        let mut end = at;
        let mut chars = after.chars().peekable();
        if let Some(&first) = chars.peek() {
            let k = class(first);
            while let Some(c) = chars.next_if(|&c| !c.is_whitespace() && class(c) == k) {
                end += c.len_utf8();
            }
        }
        while let Some(c) = chars.next_if(|c| c.is_whitespace()) {
            end += c.len_utf8();
        }
        end
    }
}

/// Word classes for Ctrl+arrows: letters and digits, CJK (each script run
/// is a word), and punctuation.
fn class(c: char) -> u8 {
    if c.is_whitespace() {
        0
    } else if c.is_ascii_alphanumeric() || c == '_' {
        1
    } else if c.is_alphanumeric() {
        2
    } else {
        3
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Board(Option<String>);

    impl Clipboard for Board {
        fn text(&self) -> Option<String> {
            self.0.clone()
        }
        fn set_text(&mut self, text: &str) {
            self.0 = Some(text.to_owned());
        }
    }

    const NONE: Modifiers = Modifiers {
        shift: false,
        ctrl: false,
        alt: false,
        win: false,
    };
    const SHIFT: Modifiers = Modifiers {
        shift: true,
        ..NONE
    };
    const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };

    #[test]
    fn typing_moving_and_deleting() {
        let mut f = Field::default();
        let mut b = Board::default();
        f.insert("hello 世界");
        f.key(Key::Left, NONE, &mut b);
        f.key(Key::Backspace, NONE, &mut b);
        assert_eq!(f.text(), "hello 界");
        f.key(Key::Home, NONE, &mut b);
        f.key(Key::Right, SHIFT, &mut b);
        f.key(Key::Right, SHIFT, &mut b);
        f.insert("J");
        assert_eq!(f.text(), "Jllo 界");
        f.key(Key::Char('Z'), CTRL, &mut b);
        assert_eq!(f.text(), "hello 界");
    }

    #[test]
    fn words_and_clipboard() {
        let mut f = Field::default();
        let mut b = Board::default();
        f.insert("visual studio code");
        f.key(Key::Backspace, CTRL, &mut b);
        assert_eq!(f.text(), "visual studio ");
        f.key(Key::Home, NONE, &mut b);
        f.key(
            Key::Right,
            Modifiers {
                shift: true,
                ctrl: true,
                ..NONE
            },
            &mut b,
        );
        f.key(Key::Char('X'), CTRL, &mut b);
        assert_eq!(f.text(), "studio ");
        assert_eq!(b.0.as_deref(), Some("visual "));
        b.0 = Some("a\nb".into());
        f.key(Key::End, NONE, &mut b);
        f.key(Key::Char('V'), CTRL, &mut b);
        assert_eq!(f.text(), "studio a");
    }

    #[test]
    fn composition_shows_inline_and_commits_once() {
        let mut f = Field::default();
        f.insert("ab");
        f.place(1, false);
        f.compose("ni", 2);
        let (shown, range, caret) = f.display();
        assert_eq!(shown, "anib");
        assert_eq!(range, Some(1..3));
        assert_eq!(caret, 3);
        assert!(!f.key(Key::Left, NONE, &mut Board::default()).handled);
        f.insert("你");
        assert_eq!(f.display().0, "a你b");
        assert!(!f.composing());
    }

    #[test]
    fn length_is_capped() {
        let mut f = Field::default();
        f.insert(&"x".repeat(MAX_CHARS + 10));
        assert_eq!(f.text().len(), MAX_CHARS);
        assert!(!f.insert("y"));
    }
}

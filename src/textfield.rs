//! Single-line text input shared by the search overlays.

use windows::Win32::UI::Input::KeyboardAndMouse::*;

use crate::gfx::*;
use crate::util;

#[derive(Default)]
pub struct TextField {
    pub text: String,
    /// Caret as a byte offset.
    caret: usize,
    all: bool,
}

impl TextField {
    pub fn set(&mut self, t: &str) {
        self.text = t.into();
        self.caret = self.text.len();
        self.all = false;
    }

    fn insert(&mut self, s: &str) {
        if self.all {
            self.set("");
        }
        let s: String = s.chars().filter(|c| !c.is_control()).take(200).collect();
        self.text.insert_str(self.caret, &s);
        self.caret += s.len();
    }

    fn prev(&self) -> usize {
        self.text[..self.caret].char_indices().last().map_or(0, |(i, _)| i)
    }

    fn next(&self) -> usize {
        self.text[self.caret..].chars().next().map_or(self.caret, |c| self.caret + c.len_utf8())
    }

    /// WM_CHAR. Returns true when the text changed.
    pub fn char(&mut self, c: char) -> bool {
        match c {
            // Backspace
            '\u{8}' => {
                if self.all {
                    self.set("");
                } else {
                    let p = self.prev();
                    self.text.replace_range(p..self.caret, "");
                    self.caret = p;
                }
                true
            }
            // Ctrl+A, Ctrl+V
            '\u{1}' => {
                self.all = !self.text.is_empty();
                false
            }
            '\u{16}' => util::clipboard_text().map(|t| self.insert(&t)).is_some(),
            c if c.is_control() => false,
            c => {
                self.insert(c.encode_utf8(&mut [0; 4]));
                true
            }
        }
    }

    /// WM_KEYDOWN. Returns true when the text changed.
    pub fn key(&mut self, k: VIRTUAL_KEY) -> bool {
        match k {
            VK_LEFT => self.caret = if self.all { 0 } else { self.prev() },
            VK_RIGHT => self.caret = if self.all { self.text.len() } else { self.next() },
            VK_HOME => self.caret = 0,
            VK_END => self.caret = self.text.len(),
            VK_DELETE => {
                if self.all {
                    self.set("");
                } else {
                    let n = self.next();
                    self.text.replace_range(self.caret..n, "");
                }
                return true;
            }
            _ => return false,
        }
        self.all = false;
        false
    }

    /// `blink`: draw the caret.
    #[allow(clippy::too_many_arguments)]
    pub fn paint(&self, cv: &mut Canvas, x: f32, baseline: f32, w: f32, size: f32, hint: &str, c: Rgba, sub: Rgba, blink: bool) {
        if self.text.is_empty() {
            cv.text_fit(x, baseline, hint, size, W::Regular, sub, w);
        }
        // Long text: show the end that holds the caret.
        let mut start = 0;
        while cv.measure(&self.text[start..self.caret], size, W::Regular) > w {
            start += self.text[start..].chars().next().map_or(1, |c| c.len_utf8());
        }
        let shown = cv.elide(&self.text[start..], size, W::Regular, w);
        if self.all {
            let tw = cv.measure(&shown, size, W::Regular);
            cv.rrect(x - 1.0, baseline - size * 0.95, tw + 2.0, size * 1.25, 3.0, accent().alpha(0.4));
        }
        cv.text(x, baseline, &shown, size, W::Regular, c, Align::Left);
        if blink && !self.all {
            let cx = x + cv.measure(&self.text[start..self.caret], size, W::Regular);
            cv.rrect(cx, baseline - size * 0.92, 1.6, size * 1.2, 0.8, accent());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing() {
        let mut t = TextField::default();
        "kafé".chars().for_each(|c| {
            t.char(c);
        });
        t.key(VK_LEFT);
        t.char('x');
        assert_eq!(t.text, "kafxé");
        t.key(VK_DELETE);
        t.char('\u{8}');
        assert_eq!(t.text, "kaf");
        t.char('\u{1}');
        t.char('z');
        assert_eq!(t.text, "z");
        t.char('\u{8}');
        t.char('\u{8}');
        assert_eq!(t.text, "");
    }
}

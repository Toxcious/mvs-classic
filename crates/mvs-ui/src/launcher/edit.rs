//! Single-line editing shared by setup paths and connection settings. Offsets are UTF-8 boundaries.
use super::{Action, Focus};

#[derive(Clone, Debug, Default)]
pub(super) struct Editor {
    owner: Focus,
    pub anchor: usize,
    pub caret: usize,
    pub scroll: f32,
    pub dragging: bool,
    pub pressed: bool,
    pub shift: bool,
    pub last_press: Option<(f64, f32)>,
    undo: Vec<(String, usize, usize)>,
    redo: Vec<(String, usize, usize)>,
}

fn step(text: &str, at: usize, right: bool, word: bool) -> usize {
    let mut pos = at;
    let mut in_word = false;
    while let Some(ch) = if right { text[pos..].chars().next() } else { text[..pos].chars().next_back() } {
        let part = ch.is_alphanumeric() || ch == '_';
        if word && in_word && !part {
            break;
        }
        in_word |= part;
        if right {
            pos += ch.len_utf8();
        } else {
            pos -= ch.len_utf8();
        }
        if !word {
            break;
        }
    }
    pos
}

impl Editor {
    pub fn bind(&mut self, focus: Focus, text: &str) {
        if self.owner != focus || !text.is_char_boundary(self.caret) || !text.is_char_boundary(self.anchor) {
            *self = Self { owner: focus, caret: text.len(), anchor: text.len(), shift: self.shift, ..Self::default() };
        }
    }
    pub fn range(&self) -> std::ops::Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }
    pub fn select_all(&mut self, text: &str) {
        self.anchor = 0;
        self.caret = text.len();
    }
    pub fn edit(
        &mut self,
        text: &mut String,
        max: usize,
        keys: &[&str],
        typed: &[char],
        out: &mut Vec<Action>,
    ) -> bool {
        if keys.is_empty() && typed.is_empty() {
            return false;
        }
        let ctrl = keys.contains(&"LeftControl") || keys.contains(&"RightControl");
        let before = (text.clone(), self.anchor, self.caret);
        if typed.contains(&'\u{1a}') || typed.contains(&'\u{19}') {
            let (src, dst) = if typed.contains(&'\u{19}') || self.shift {
                (&mut self.redo, &mut self.undo)
            } else {
                (&mut self.undo, &mut self.redo)
            };
            if let Some(state) = src.pop() {
                dst.push(before);
                (*text, self.anchor, self.caret) = state;
                return true;
            }
            return false;
        }
        for key in keys {
            let range = self.range();
            let at = match *key {
                "Home" => 0,
                "End" => text.len(),
                "Left" | "Right" if !self.shift && !range.is_empty() => {
                    if *key == "Left" {
                        range.start
                    } else {
                        range.end
                    }
                }
                "Left" | "Right" => step(text, self.caret, *key == "Right", ctrl),
                _ => continue,
            };
            self.caret = at;
            if !self.shift {
                self.anchor = at;
            }
        }
        let back = keys.contains(&"BackSpace") || typed.contains(&'\u{7f}') || typed.contains(&'\u{8}');
        if back || keys.contains(&"Delete") {
            if self.anchor == self.caret {
                self.anchor = step(text, self.caret, !back, ctrl || typed.contains(&'\u{7f}'));
            }
            let r = self.range();
            self.caret = r.start;
            self.anchor = r.start;
            text.replace_range(r, "");
        }
        let mut count = text.chars().count();
        for &ch in typed {
            let r = self.range();
            match ch {
                '\u{1}' => self.select_all(text),
                '\u{3}' | '\u{18}' if !r.is_empty() => {
                    out.push(Action::CopyText(text[r.clone()].to_owned()));
                    if ch == '\u{18}' {
                        count -= text[r.clone()].chars().count();
                        self.caret = r.start;
                        self.anchor = r.start;
                        text.replace_range(r, "");
                    }
                }
                ch if !ch.is_control() && (count < max || !r.is_empty()) => {
                    count = count + 1 - text[r.clone()].chars().count();
                    self.caret = r.start + ch.len_utf8();
                    self.anchor = self.caret;
                    text.replace_range(r, ch.encode_utf8(&mut [0; 4]));
                }
                _ => {}
            }
        }
        if *text == before.0 {
            return false;
        }
        if self.undo.len() >= 64 {
            self.undo.remove(0);
        }
        self.undo.push(before);
        self.redo.clear();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection_and_history_keep_unicode_boundaries() {
        let mut e = Editor::default();
        let mut text = "aé猫".to_owned();
        e.bind(Focus::Server, &text);
        let mut out = Vec::new();
        e.shift = true;
        e.edit(&mut text, 3, &["Left"], &[], &mut out);
        e.shift = false;
        e.edit(&mut text, 3, &[], &['\u{3}', 'z'], &mut out);
        assert_eq!(out, [Action::CopyText("猫".into())]);
        assert_eq!(text, "aéz");
        e.edit(&mut text, 3, &[], &['\u{1a}'], &mut out);
        assert_eq!(text, "aé猫");
        e.edit(&mut text, 3, &[], &['\u{19}'], &mut out);
        assert_eq!(text, "aéz");
        e.edit(&mut text, 3, &["Home", "Delete"], &[], &mut out);
        assert_eq!(text, "éz");
        e.edit(&mut text, 3, &[], &['\u{1}', '1', '2', '3', '4'], &mut out);
        assert_eq!(text, "123");
    }
}

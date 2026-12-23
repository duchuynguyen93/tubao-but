//! What the macOS text input system sees and does.
//!
//! The text it sees is the paragraph at the selection, with any composition (marked text) put in
//! place of the selection. The composition is not in the document until it is committed, so it
//! never reaches the undo history and cancelling it leaves nothing behind. Offsets here are UTF-16
//! code units of that paragraph.

use std::ops::Range;

use serde_json::json;
use wordcraft_doc::Pos;
use wordcraft_engine::Selection;

use crate::EditorCore;
use crate::offsets::{byte_to_utf16, utf16_to_byte};

#[derive(Clone, Debug)]
pub(crate) struct Composition {
    pub text: String,
    /// The input method's own selection inside `text`, UTF-16.
    pub selected: Range<usize>,
}

/// The paragraph the selection starts in.
struct Anchor {
    /// Its position, offset 0.
    para: Pos,
    text: String,
    /// The selected bytes of `text` (to its end when the selection leaves the paragraph).
    start: usize,
    end: usize,
}

impl EditorCore {
    fn anchor(&self) -> Option<Anchor> {
        let session = self.session();
        let (a, b) = session.sel.ordered();
        let text = session.doc.para_at(&a)?.text.clone();
        let start = a.off.min(text.len());
        let end = if a.story == b.story && a.path == b.path { b.off.min(text.len()) } else { text.len() };
        Some(Anchor { para: Pos { off: 0, ..a }, text, start, end })
    }

    /// The text the input method sees.
    fn ime_text(&self) -> Option<String> {
        let mut a = self.anchor()?;
        if let Some(c) = &self.marked {
            a.text.replace_range(a.start..a.end, &c.text);
        }
        Some(a.text)
    }

    /// The composition being typed, if any.
    pub fn marked_text(&self) -> Option<&str> {
        self.marked.as_ref().map(|c| c.text.as_str())
    }

    pub fn ime_text_for_range(&self, range: Range<usize>) -> Option<(String, Range<usize>)> {
        let text = self.ime_text()?;
        let (a, b) = (utf16_to_byte(&text, range.start), utf16_to_byte(&text, range.end));
        Some((text[a..b].to_string(), byte_to_utf16(&text, a)..byte_to_utf16(&text, b)))
    }

    pub fn ime_selected_range(&self) -> Option<Range<usize>> {
        let a = self.anchor()?;
        let start = byte_to_utf16(&a.text, a.start);
        Some(match &self.marked {
            Some(c) => start + c.selected.start..start + c.selected.end,
            None => start..byte_to_utf16(&a.text, a.end),
        })
    }

    pub fn ime_marked_range(&self) -> Option<Range<usize>> {
        let c = self.marked.as_ref()?;
        let a = self.anchor()?;
        let start = byte_to_utf16(&a.text, a.start);
        Some(start..start + c.text.encode_utf16().count())
    }

    /// Select bytes `range` of the anchor paragraph.
    fn select_in_paragraph(&mut self, para: &Pos, range: Range<usize>) {
        self.headless.session.sel = Selection { anchor: Pos { off: range.start, ..para.clone() }, focus: Pos { off: range.end, ..para.clone() } };
    }

    /// Put `text` in place of the selection. `correction` marks a rewrite of text just typed,
    /// which joins the typing's undo step.
    fn insert_at_selection(&mut self, text: &str, correction: bool) {
        self.as_person(true, |session| {
            let join = correction && session.typing_open();
            if text.is_empty() && session.sel.is_collapsed() {
                return;
            }
            if join {
                session.join_next_undo();
            }
            let (id, params) = if text.is_empty() {
                ("text.backspace", json!({}))
            } else {
                ("text.insert", json!({"text": text, "paragraphs": text.contains(['\n', '\r'])}))
            };
            if let Err(e) = session.run_ime(id, &params) {
                log::debug!("{id}: {e}");
            }
            if join {
                session.continue_typing();
            }
        });
    }

    /// Typed or committed text. `range` names text to replace instead of the selection (the input
    /// method rewriting what it already put in).
    pub fn ime_replace_text(&mut self, range: Option<Range<usize>>, text: &str) {
        let Some(range) = range else {
            self.marked = None;
            self.insert_at_selection(text, false);
            return;
        };
        let Some(mut a) = self.anchor() else { return };
        if let Some(c) = &self.marked {
            let mut seen = a.text.clone();
            seen.replace_range(a.start..a.end, &c.text);
            let (from, to) = (utf16_to_byte(&seen, range.start), utf16_to_byte(&seen, range.end));
            let marked = a.start..a.start + c.text.len();
            if marked.start <= from && to <= marked.end {
                // Within the composition: commit it, with that part replaced.
                let mut composed = c.text.clone();
                composed.replace_range(from - marked.start..to - marked.start, text);
                self.marked = None;
                self.insert_at_selection(&composed, false);
                return;
            }
            // Reaches outside it: commit first, after which the document is what was seen.
            self.commit_composition();
            let Some(after) = self.anchor() else { return };
            a = after;
        }
        let (from, to) = (utf16_to_byte(&a.text, range.start), utf16_to_byte(&a.text, range.end));
        let correction = (from, to) != (a.start, a.end);
        if correction {
            self.select_in_paragraph(&a.para, from..to);
        }
        self.insert_at_selection(text, correction);
    }

    /// Start or change the composition. `range` is relative to the composition when there is one,
    /// otherwise to the paragraph.
    pub fn ime_set_marked(&mut self, range: Option<Range<usize>>, text: &str, selected: Option<Range<usize>>) {
        let mut offset = 0;
        let composed = match (&self.marked, range) {
            (Some(c), Some(r)) => {
                let (from, to) = (utf16_to_byte(&c.text, r.start), utf16_to_byte(&c.text, r.end));
                offset = byte_to_utf16(&c.text, from);
                let mut composed = c.text.clone();
                composed.replace_range(from..to.max(from), text);
                composed
            }
            (None, Some(r)) => {
                if let Some(a) = self.anchor() {
                    let (from, to) = (utf16_to_byte(&a.text, r.start), utf16_to_byte(&a.text, r.end));
                    self.select_in_paragraph(&a.para, from..to.max(from));
                }
                text.to_string()
            }
            (_, None) => text.to_string(),
        };
        if composed.is_empty() {
            self.marked = None;
            return;
        }
        let end = composed.encode_utf16().count();
        let selected = selected.map_or(end..end, |s| (s.start + offset).min(end)..(s.end + offset).min(end));
        self.marked = Some(Composition { text: composed, selected });
    }

    /// Accept the composition as typed (macOS `unmarkText`, and before any other command).
    pub fn commit_composition(&mut self) {
        if let Some(c) = self.marked.take() {
            self.insert_at_selection(&c.text, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn core() -> (tempfile::TempDir, EditorCore) {
        let dir = tempfile::tempdir().unwrap();
        let core = EditorCore::new(&dir.path().join("agent"));
        (dir, core)
    }

    fn text(core: &EditorCore) -> String {
        core.session().doc.para_at(&core.session().sel.focus).unwrap().text.clone()
    }

    fn undo(core: &mut EditorCore) {
        core.key_command("edit.undo", json!({}));
    }

    /// Marked text stays out of the document and the undo history until committed.
    #[test]
    fn composition_commits_once() {
        let (_d, mut c) = core();
        for step in ["t", "ti", "tie", "tiê", "tiên", "tiến", "tiếng"] {
            c.ime_set_marked(None, step, None);
            assert_eq!(text(&c), "");
        }
        assert_eq!(c.ime_marked_range(), Some(0..5));
        assert_eq!(c.ime_text_for_range(0..99), Some(("tiếng".into(), 0..5)));
        assert!(!c.session().can_undo());
        c.ime_replace_text(None, "tiếng");
        assert_eq!(text(&c), "tiếng");
        assert_eq!(c.ime_marked_range(), None);
        undo(&mut c);
        assert_eq!(text(&c), "");
        assert!(!c.session().can_undo(), "one step for the whole word");
    }

    /// Esc: the input method empties the composition and nothing remains.
    #[test]
    fn cancelled_composition_leaves_nothing() {
        let (_d, mut c) = core();
        c.ime_replace_text(None, "abc");
        let depth = c.session().undo_depth();
        c.ime_set_marked(None, "xyz", None);
        c.ime_set_marked(None, "", None);
        c.commit_composition();
        assert_eq!(text(&c), "abc");
        assert_eq!(c.session().undo_depth(), depth);
    }

    /// EVKey/Unikey: a Backspace key, then the corrected letters.
    #[test]
    fn delete_and_retype_with_backspace_keys() {
        let (_d, mut c) = core();
        for ch in ["t", "i", "e"] {
            c.ime_replace_text(None, ch);
        }
        c.backspace();
        c.ime_replace_text(None, "ê");
        c.ime_replace_text(None, "n");
        c.backspace();
        c.backspace();
        c.ime_replace_text(None, "ến");
        assert_eq!(text(&c), "tiến");
        undo(&mut c);
        assert_eq!(text(&c), "", "the word and its corrections are one step");
    }

    /// The other form: insertText with a range that reaches back before the caret.
    #[test]
    fn delete_and_retype_with_a_replacement_range() {
        let (_d, mut c) = core();
        for ch in ["V", "i", "e"] {
            c.ime_replace_text(None, ch);
        }
        c.ime_replace_text(Some(2..3), "ê");
        c.ime_replace_text(None, "t");
        c.ime_replace_text(Some(2..4), "ệt");
        assert_eq!(text(&c), "Việt");
        assert_eq!(c.ime_selected_range(), Some(4..4));
        undo(&mut c);
        assert_eq!(text(&c), "");
    }

    /// Offsets are UTF-16: emoji and decomposed letters before the caret.
    #[test]
    fn ranges_after_emoji_and_decomposed_text() {
        let (_d, mut c) = core();
        c.ime_replace_text(None, "😀e\u{301}a");
        assert_eq!(c.ime_selected_range(), Some(5..5));
        c.ime_replace_text(Some(4..5), "à");
        assert_eq!(text(&c), "😀e\u{301}à");
        assert_eq!(c.ime_text_for_range(0..2).unwrap().0, "😀");
    }

    /// A composition over a selection replaces it on commit; a range inside the composition
    /// (relative to it) is replaced in place.
    #[test]
    fn composition_over_a_selection() {
        let (_d, mut c) = core();
        c.ime_replace_text(None, "một hai ba");
        c.ime_set_marked(Some(4..7), "ha", None);
        assert_eq!(c.ime_text_for_range(0..99).unwrap().0, "một ha ba");
        c.ime_set_marked(Some(1..2), "ả", None);
        assert_eq!(c.marked_text(), Some("hả"));
        c.commit_composition();
        assert_eq!(text(&c), "một hả ba");
    }
}

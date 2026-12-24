//! What the macOS text input system sees and does.
//!
//! The text it sees is the paragraph at the selection, with any composition (marked text) put in
//! place of the selection. The composition is not in the document until it is committed, so it
//! never reaches the undo history and cancelling it leaves nothing behind. Offsets here are UTF-16
//! code units of that paragraph.

use std::ops::Range;

use std::sync::Arc;

use serde_json::{Value, json};
use wordcraft_doc::{Document, Pos};
use wordcraft_engine::Selection;
use wordcraft_geom::Rect;
use wordcraft_layout::DocLayout;
use wordcraft_layout::hit::Caret;

use crate::EditorCore;
use crate::offsets::{byte_to_utf16, utf16_to_byte};
use crate::track;

#[derive(Clone, Debug)]
pub(crate) struct Composition {
    pub text: String,
    /// The input method's own selection inside `text`, UTF-16.
    pub selected: Range<usize>,
}

/// What the window shows while composing, remembered for as long as what it was made from holds.
pub(crate) struct Preview {
    rev: u64,
    sel: Selection,
    text: String,
    /// `None`: the engine refuses the text here (a locked region), so the document itself shows.
    shown: Option<Shown>,
}

/// A copy of the document with the composition typed into it. The layout's paragraph paths name
/// this copy's paragraphs, so the two are only ever used together.
struct Shown {
    doc: Document,
    sel: Selection,
    layout: Arc<DocLayout>,
}

/// The parameters of `text.insert`, for typing and previewing alike.
fn insert_params(text: &str) -> Value {
    json!({"text": text, "paragraphs": text.contains(['\n', '\r'])})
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

    // ---- what is shown ----

    /// Make the preview the one for the composition as it is now. Remade only when what it was
    /// made from changes: a new layout means every page is rastered again.
    pub(crate) fn refresh_preview(&mut self) {
        let Some(marked) = &self.marked else {
            self.preview = None;
            return;
        };
        let session = &mut self.headless.session;
        let rev = session.rev();
        if self.preview.as_ref().is_some_and(|p| p.rev == rev && p.sel == session.sel && p.text == marked.text) {
            return;
        }
        let shown = session.preview_layout("text.insert", &insert_params(&marked.text)).map(|(doc, sel, layout)| Shown { doc, sel, layout });
        self.preview = Some(Preview { rev, sel: session.sel.clone(), text: marked.text.clone(), shown });
    }

    /// The layout of the preview, when one is showing.
    pub(crate) fn preview_layout(&self) -> Option<Arc<DocLayout>> {
        Some(self.preview.as_ref()?.shown.as_ref()?.layout.clone())
    }

    /// The document and selection on screen: the preview's while there is one. They go with the
    /// layout [`EditorCore::layout`] last returned.
    pub(crate) fn showing(&self) -> (&Document, &Selection) {
        match self.preview.as_ref().and_then(|p| p.shown.as_ref()) {
            Some(shown) => (&shown.doc, &shown.sel),
            None => (&self.session().doc, &self.session().sel),
        }
    }

    /// The agent's selection where it is drawn: moved along into the preview. Its own stays put.
    pub(crate) fn showing_agent_selection(&self) -> Option<Selection> {
        let theirs = self.agent_sel.as_ref()?;
        Some(match self.preview.as_ref().and_then(|p| p.shown.as_ref()) {
            Some(shown) => track::track_selection_near(&self.session().doc, &shown.doc, theirs, Some(&self.session().sel)),
            None => theirs.clone(),
        })
    }

    /// Where the composition starts in the preview. It ends at the preview's caret; the start of
    /// the old selection won't do, as tracked changes keep the text it replaced.
    fn marked_start(&self) -> Option<Pos> {
        let text = &self.marked.as_ref()?.text;
        let shown = self.preview.as_ref()?.shown.as_ref()?;
        let end = &shown.sel.focus;
        let start = end.off.checked_sub(text.len())?;
        (shown.doc.para_at(end)?.text.get(start..end.off) == Some(text.as_str())).then(|| Pos { off: start, ..end.clone() })
    }

    /// The caret `utf16` units into the composition; the caret itself when nothing is composing.
    pub fn marked_caret(&mut self, utf16: usize) -> Option<Caret> {
        let layout = self.layout();
        let mut at = self.showing().1.focus.clone();
        if let (Some(start), Some(text)) = (self.marked_start(), self.marked_text()) {
            at = Pos { off: start.off + utf16_to_byte(text, utf16), ..start };
        }
        layout.caret_on(&at, self.session().page_hint)
    }

    /// The boxes of the composition, to underline it: (page, rectangle in points). Each ends
    /// where the letters do, not at the foot of the line's spacing.
    pub fn marked_rects(&mut self) -> Vec<(usize, Rect)> {
        let layout = self.layout();
        let Some(start) = self.marked_start() else { return Vec::new() };
        let (doc, sel) = self.showing();
        let hint = self.session().page_hint;
        let carets = [layout.caret_on(&start, hint), layout.caret_on(&sel.focus, hint)];
        let mut rects = layout.selection_rects(doc, &start, &sel.focus, hint);
        for (page, r) in &mut rects {
            if let Some(c) = carets.iter().flatten().find(|c| c.page == *page && c.top >= r.y && c.top < r.y + r.h) {
                r.h = c.top + c.height - r.y;
            }
        }
        rects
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
            let (id, params) = if text.is_empty() { ("text.backspace", json!({})) } else { ("text.insert", insert_params(text)) };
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
    use wordcraft_doc::StoryRef;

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

    /// A document of `text` (one paragraph per line) with `sel` selected: (paragraph, byte).
    fn selected(text: &str, anchor: (usize, usize), focus: (usize, usize)) -> (tempfile::TempDir, EditorCore) {
        let (dir, mut c) = core();
        c.run("text.insert", json!({"text": text, "paragraphs": true})).unwrap();
        c.session_mut().set_selection(Selection { anchor: Pos::body(anchor.0, anchor.1), focus: Pos::body(focus.0, focus.1) });
        (dir, c)
    }

    fn shown_text(c: &mut EditorCore) -> String {
        c.layout();
        c.showing().0.plain_text(StoryRef::Body)
    }

    /// The preview is the document as committing would leave it, and is only a preview.
    #[test]
    fn preview_is_what_committing_gives() {
        let text = "một hai ba\nbốn năm";
        for (anchor, focus) in [((0, 4), (0, 4)), ((0, 4), (0, 8)), ((0, 4), (1, 4))] {
            let (_d, mut c) = selected(text, anchor, focus);
            let (doc, sel, depth) = (c.session().doc.clone(), c.session().sel.clone(), c.session().undo_depth());
            c.ime_set_marked(None, "tiếng ", None);
            c.layout();
            let (preview, at) = c.showing();
            let (preview, at) = (preview.clone(), at.clone());
            assert!(c.selection_rects().is_empty());
            assert!(!c.marked_rects().is_empty());
            assert!(c.session().doc.same_content(&doc) && c.session().sel == sel && c.session().undo_depth() == depth);
            c.commit_composition();
            assert!(c.session().doc.same_content(&preview), "{anchor:?} {focus:?}");
            assert_eq!(c.session().sel, at);
            assert!(c.marked_rects().is_empty());
        }
    }

    /// With tracked changes the replaced text stays, so the composition is found from its end.
    #[test]
    fn composition_is_found_with_tracked_changes() {
        let (_d, mut c) = selected("một hai ba", (0, 5), (0, 8));
        c.session_mut().doc.settings.track_changes = true;
        c.ime_set_marked(None, "bốn", None);
        assert!(shown_text(&mut c).contains("hai"));
        let start = c.marked_start().expect("found");
        let end = c.showing().1.focus.off;
        assert_eq!(&c.showing().0.para_at(&start).unwrap().text[start.off..end], "bốn");
    }

    #[test]
    fn text_behind_moves_over_and_the_agents_caret_with_it() {
        let (_d, mut c) = selected("một hai", (0, 0), (0, 0));
        c.agent_call("select.text", json!({"text": "hai"})).unwrap();
        c.session_mut().set_selection(Selection::caret(Pos::body(0, 5)));
        let theirs = c.agent_selection().cloned();
        let (caret, rects) = (c.agent_caret().unwrap(), c.agent_selection_rects());
        c.ime_set_marked(None, "tiếng ", None);
        let (moved, moved_rects) = (c.agent_caret().unwrap(), c.agent_selection_rects());
        assert!(moved.x > caret.x + 10.0, "{} {}", caret.x, moved.x);
        assert!(moved_rects[0].1.x > rects[0].1.x + 10.0);
        assert!((moved_rects[0].1.w - rects[0].1.w).abs() < 0.1, "the same word");
        assert_eq!(c.agent_selection().cloned(), theirs);
    }

    #[test]
    fn composition_takes_the_waiting_formatting() {
        let (_d, mut c) = selected("abc ", (0, 4), (0, 4));
        c.key_command("format.bold", json!({}));
        c.ime_set_marked(None, "đậm", None);
        c.layout();
        let (doc, sel) = c.showing();
        assert_eq!(doc.para_at(&sel.focus).unwrap().props_of_char(4).bold, Some(true));
    }

    /// A new layout means every page is rastered again, so it only comes with a change.
    #[test]
    fn epoch_moves_only_when_what_is_shown_does() {
        let (_d, mut c) = selected("một hai", (0, 4), (0, 4));
        let real = c.epoch();
        c.ime_set_marked(None, "ti", None);
        let first = c.epoch();
        assert_ne!(first, real);
        c.layout();
        c.caret();
        c.marked_rects();
        c.render_job(0, 1.0);
        assert_eq!(c.epoch(), first);
        c.ime_set_marked(None, "ti", Some(1..1));
        assert_eq!(c.epoch(), first, "the same text");
        c.ime_set_marked(None, "tiế", None);
        assert_ne!(c.epoch(), first);
    }

    #[test]
    fn cancelling_brings_the_page_and_undo_back() {
        let (_d, mut c) = selected("một hai ba", (0, 4), (0, 8));
        let (layout, rects, depth) = (c.layout(), c.selection_rects(), c.session().undo_depth());
        c.ime_set_marked(None, "xyz", None);
        assert!(!Arc::ptr_eq(&c.layout(), &layout));
        c.ime_set_marked(None, "", None);
        assert!(Arc::ptr_eq(&c.layout(), &layout));
        assert_eq!((c.selection_rects(), c.session().undo_depth()), (rects, depth));
        assert_eq!(shown_text(&mut c), "một hai ba");
    }

    /// The caret inside the composition is the input method's, counted in UTF-16.
    #[test]
    fn caret_inside_emoji_and_decomposed_text() {
        let (_d, mut c) = selected("ab", (0, 1), (0, 1));
        let text = "😀e\u{302}\u{301}n";
        let end = text.encode_utf16().count();
        c.ime_set_marked(None, text, None);
        assert_eq!(shown_text(&mut c), format!("a{text}b"));
        let (at_end, before_n, start) = (c.caret().unwrap(), c.marked_caret(end - 1).unwrap(), c.marked_caret(0).unwrap());
        assert_eq!(c.marked_caret(end).unwrap().x, at_end.x);
        assert!(start.x < before_n.x && before_n.x < at_end.x);
        assert_eq!(c.marked_caret(1).unwrap().x, start.x, "inside the surrogate pair rounds down");
        c.ime_set_marked(None, text, Some(0..2));
        assert!(c.caret().unwrap().x < before_n.x);
        let rects = c.marked_rects();
        assert!((rects[0].1.x - start.x).abs() < 0.1 && (rects[0].1.x + rects[0].1.w - at_end.x).abs() < 0.1, "{rects:?}");
    }

    /// The engine refuses the text: the document shows as it is, and isn't tried again each frame.
    #[test]
    fn a_refused_preview_shows_the_document() {
        let (_d, mut c) = selected("khoá", (0, 0), (0, 0));
        c.session_mut().doc.settings.protection = Some("readOnly".into());
        let layout = c.layout();
        c.ime_set_marked(None, "x", None);
        let epoch = c.epoch();
        assert!(Arc::ptr_eq(&c.layout(), &layout));
        assert!(c.preview.as_ref().is_some_and(|p| p.shown.is_none()));
        assert!(c.marked_rects().is_empty() && c.caret().is_some());
        assert_eq!(c.epoch(), epoch);
    }
}

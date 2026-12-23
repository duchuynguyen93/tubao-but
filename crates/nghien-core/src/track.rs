//! Where a position in the document is after an edit. Nothing here knows about the session: it
//! only compares the document before and after.
//!
//! A paragraph the edit didn't touch is the same block (`Arc`) in both, which settles most
//! positions at once. Otherwise the two documents are compared level by level: the blocks (rows,
//! cells) both start and end with keep their place, and inside what is left the text is compared
//! the same way, grapheme by grapheme.
//!
//! Comparing can't always tell where an edit was made (typing `m` before `mèo` looks like typing
//! it after the first `m`), so callers that know where the editing happened pass that as a hint.

use std::sync::Arc;

use unicode_segmentation::UnicodeSegmentation as _;
use wordcraft_doc::{Block, Blocks, Cell, Document, Path, Pos, Row, StoryRef, Table};
use wordcraft_engine::Selection;

/// What a position does when the edit is right at it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bias {
    /// Stay before text inserted here: a caret.
    Before,
    /// Go after it.
    After,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Edge {
    /// A caret: stays before an insertion, stays after a replaced word it was after.
    Caret,
    /// The start of a selection: what is written at it is left out.
    Start,
    /// The end of a selection: likewise.
    End,
}

/// Stands for a whole table when the blocks around an edit are compared as one text.
const TABLE: &str = "\u{1}";

/// Where `pos` of `old` is in `new`.
pub fn track(old: &Document, new: &Document, pos: &Pos, bias: Bias) -> Pos {
    let edge = match bias {
        Bias::Before => Edge::Caret,
        Bias::After => Edge::Start,
    };
    locate(old, new, pos, edge, None)
}

/// [`track`] for both ends of a selection, which keeps its direction and never grows to take in
/// text written at its ends. One whose text is all gone becomes a caret.
pub fn track_selection(old: &Document, new: &Document, sel: &Selection) -> Selection {
    track_selection_near(old, new, sel, None)
}

/// [`track_selection`] when the edit is known to have been made at `hint` (a selection of `old`).
pub(crate) fn track_selection_near(old: &Document, new: &Document, sel: &Selection, hint: Option<&Selection>) -> Selection {
    if sel.is_collapsed() {
        return Selection::caret(locate(old, new, &sel.focus, Edge::Caret, hint));
    }
    let (a, b) = sel.ordered();
    let start = locate(old, new, &a, Edge::Start, hint);
    let end = locate(old, new, &b, Edge::End, hint);
    if start >= end {
        return Selection::caret(start.min(end));
    }
    if sel.anchor <= sel.focus { Selection { anchor: start, focus: end } } else { Selection { anchor: end, focus: start } }
}

/// The editing selection, as far as it concerns one story.
struct Hint {
    start: Pos,
    end: Pos,
}

fn locate(old: &Document, new: &Document, pos: &Pos, edge: Edge, hint: Option<&Selection>) -> Pos {
    if new.story(pos.story).is_none() {
        return new.clamp(&new.start_of(StoryRef::Body));
    }
    let Some(old_blocks) = old.story(pos.story) else { return new.clamp(pos) };
    let Some(new_blocks) = new.story(pos.story) else { return new.clamp(pos) };

    // The very same paragraph, wherever it now is.
    if let Some(block) = old.container(pos.story, &pos.path).and_then(|c| c.get(pos.path.last()))
        && matches!(**block, Block::Para(_))
    {
        let mut found = Vec::new();
        find(new_blocks, block, &mut Vec::new(), &mut found);
        if let [path] = found.as_slice() {
            return new.clamp(&Pos { story: pos.story, path: Path(path.clone()), off: pos.off });
        }
    }

    let hint = hint.map(|h| h.ordered()).filter(|(a, _)| a.story == pos.story).map(|(start, end)| Hint { start, end });
    let (path, off) = in_blocks(old_blocks, new_blocks, &[], &pos.path.0, pos.off, edge, hint.as_ref());
    new.clamp(&Pos { story: pos.story, path: Path(path), off })
}

/// The paths of the places that hold `block` itself.
fn find(blocks: &Blocks, block: &Arc<Block>, at: &mut Vec<u32>, found: &mut Vec<Vec<u32>>) {
    for (i, b) in blocks.iter().enumerate() {
        at.push(i as u32);
        if Arc::ptr_eq(b, block) {
            found.push(at.clone());
        } else if let Block::Table(t) = &**b {
            for (r, row) in t.rows.iter().enumerate() {
                for (c, cell) in row.cells.iter().enumerate() {
                    at.extend([r as u32, c as u32]);
                    find(&cell.blocks, block, at, found);
                    at.truncate(at.len() - 2);
                }
            }
        }
        at.pop();
    }
}

/// How many items the two lists start with and end with alike, the two never overlapping.
fn common<T>(old: &[T], new: &[T], same: impl Fn(&T, &T) -> bool) -> (usize, usize) {
    let head = old.iter().zip(new).take_while(|(a, b)| same(a, b)).count();
    let most = old.len().min(new.len()) - head;
    let tail = old.iter().rev().zip(new.iter().rev()).take(most).take_while(|(a, b)| same(a, b)).count();
    (head, tail)
}

fn same_block(a: &Arc<Block>, b: &Arc<Block>) -> bool {
    Arc::ptr_eq(a, b) || a == b
}

/// The path (below `prefix`) of the first paragraph of block `i`.
fn first_para(blocks: &Blocks, i: usize, prefix: &[u32]) -> Vec<u32> {
    let mut path = prefix.to_vec();
    path.push(i as u32);
    let mut block = blocks.get(i);
    while let Some(Block::Table(t)) = block.map(|b| &**b) {
        path.extend([0, 0, 0]);
        block = t.rows.first().and_then(|r| r.cells.first()).and_then(|c| c.blocks.first());
    }
    path
}

fn join(prefix: &[u32], i: usize) -> Vec<u32> {
    let mut path = prefix.to_vec();
    path.push(i as u32);
    path
}

/// The hint's bytes within the paragraph at `path`, `len` bytes long.
fn hint_in(hint: Option<&Hint>, path: &[u32], len: usize) -> Option<(usize, usize)> {
    let h = hint.filter(|h| h.start.path.0 == path)?;
    let end = if h.end.path.0 == path { h.end.off } else { len };
    Some((h.start.off.min(len), end.min(len)))
}

/// The position `path` (below `prefix`) + `off` of the blocks `old`, in the blocks `new`.
fn in_blocks(old: &Blocks, new: &Blocks, prefix: &[u32], path: &[u32], off: usize, edge: Edge, hint: Option<&Hint>) -> (Vec<u32>, usize) {
    let Some((&i, rest)) = path.split_first() else { return (prefix.to_vec(), off) };
    let i = i as usize;
    let (head, tail) = common(old, new, same_block);
    let keep = |j: usize| {
        let mut p = join(prefix, j);
        p.extend_from_slice(rest);
        (p, off)
    };
    if i < head {
        return keep(i);
    }
    if i >= old.len().saturating_sub(tail) {
        return keep((i + new.len()).saturating_sub(old.len()));
    }
    let Some(block) = old.get(i) else { return keep(i) };
    let old_mid = old.get(head..old.len() - tail).unwrap_or(&[]);
    let new_mid = new.get(head..new.len() - tail).unwrap_or(&[]);

    if old_mid.len() == new_mid.len() {
        // Changed in place: block for block.
        return match (&**block, new.get(i).map(|b| &**b)) {
            (Block::Para(a), Some(Block::Para(b))) => {
                let here = join(prefix, i);
                let at = hint_in(hint, &here, a.text.len());
                (here, in_text(&a.text, &b.text, off, edge, at))
            }
            (Block::Table(a), Some(Block::Table(b))) => in_table(a, b, &join(prefix, i), rest, off, edge, hint),
            _ => (first_para(new, i.min(new.len().saturating_sub(1)), prefix), 0),
        };
    }

    // Paragraphs split, joined, added or removed. A table that is still whole takes its position
    // with it.
    if matches!(**block, Block::Table(_))
        && let Some(j) = new_mid.iter().position(|b| same_block(block, b))
    {
        return keep(head + j);
    }
    if new_mid.is_empty() {
        return if head < new.len() {
            (first_para(new, head, prefix), 0)
        } else {
            let last = new.len().saturating_sub(1);
            (first_para(new, last, prefix), usize::MAX)
        };
    }

    // Compare the text of all of them at once.
    let text_of = |b: &Arc<Block>| b.as_para().map_or(TABLE.to_string(), |p| p.text.clone());
    let old_texts: Vec<String> = old_mid.iter().map(text_of).collect();
    let new_texts: Vec<String> = new_mid.iter().map(text_of).collect();
    let start_of = |k: usize| old_texts.iter().take(k).map(|t| t.len() + 1).sum::<usize>();
    let in_mid = |p: &Pos| {
        let n = prefix.len();
        let block = *p.path.0.get(n)? as usize;
        (p.path.0.len() == n + 1 && p.path.0.starts_with(prefix) && (head..head + old_texts.len()).contains(&block))
            .then(|| start_of(block - head) + p.off.min(old_texts.get(block - head).map_or(0, String::len)))
    };
    let at = hint.and_then(|h| in_mid(&h.start).map(|a| (a, in_mid(&h.end).unwrap_or(a))));
    let into = if matches!(**block, Block::Para(_)) { off.min(old_texts.get(i - head).map_or(0, String::len)) } else { 0 };
    let mut left = in_text(&old_texts.join("\n"), &new_texts.join("\n"), start_of(i - head) + into, edge, at);
    let mut k = 0;
    while let Some(t) = new_texts.get(k)
        && left > t.len()
        && k + 1 < new_texts.len()
    {
        left -= t.len() + 1;
        k += 1;
    }
    let j = head + k;
    match (&**block, new.get(j).map(|b| &**b)) {
        (_, Some(Block::Para(_))) => (join(prefix, j), left),
        (Block::Table(a), Some(Block::Table(b))) => in_table(a, b, &join(prefix, j), rest, off, edge, hint),
        _ => (first_para(new, j, prefix), 0),
    }
}

/// Where item `i` of `old` is in `new`, and whether it is (as far as can be told) the same one.
fn matched<T: PartialEq>(old: &[T], new: &[T], i: usize) -> (usize, bool) {
    let (head, tail) = common(old, new, |a, b| a == b);
    let old_end = old.len() - tail;
    let new_end = new.len() - tail;
    if i < head {
        (i, true)
    } else if i >= old_end {
        ((i + new.len()).saturating_sub(old.len()), true)
    } else if i < new_end {
        (i, old_end == new_end)
    } else {
        (new_end.min(new.len().saturating_sub(1)), false)
    }
}

/// `rest` is row, cell and the path within the cell of the table at `prefix`.
fn in_table(old: &Table, new: &Table, prefix: &[u32], rest: &[u32], off: usize, edge: Edge, hint: Option<&Hint>) -> (Vec<u32>, usize) {
    let into = |r: usize, c: usize| {
        let mut p = prefix.to_vec();
        p.extend([r as u32, c as u32]);
        p
    };
    let start = |r: usize, c: usize| {
        let first = new.rows.get(r).and_then(|row| row.cells.get(c)).map(|cell| first_para(&cell.blocks, 0, &into(r, c)));
        (first.unwrap_or_else(|| into(r, c)), 0)
    };
    let [r, c, inner @ ..] = rest else { return start(0, 0) };
    let (r, c) = (*r as usize, *c as usize);
    let (nr, row_kept) = matched::<Row>(&old.rows, &new.rows, r);
    let (Some(old_row), Some(new_row)) = (old.rows.get(r), new.rows.get(nr)) else { return start(0, 0) };
    let (nc, cell_kept) = matched::<Cell>(&old_row.cells, &new_row.cells, c);
    let (Some(old_cell), Some(new_cell)) = (old_row.cells.get(c), new_row.cells.get(nc)) else { return start(nr, 0) };
    // A row or cell that is gone: the start of what took its place.
    if !row_kept || !cell_kept {
        return start(nr, nc);
    }
    in_blocks(&old_cell.blocks, &new_cell.blocks, &into(nr, nc), inner, off, edge, hint)
}

/// The byte offset in `new` of byte `off` of `old`. `hint` is the edited bytes of `old`.
fn in_text(old: &str, new: &str, off: usize, edge: Edge, hint: Option<(usize, usize)>) -> usize {
    let off = off.min(old.len());
    if old == new {
        return off;
    }
    let a: Vec<&str> = old.graphemes(true).collect();
    let b: Vec<&str> = new.graphemes(true).collect();
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let shortest = a.len().min(b.len());
    let tail = a.iter().rev().zip(b.iter().rev()).take_while(|(x, y)| x == y).count().min(shortest);
    // Byte offsets of the grapheme boundaries of `old`.
    let mut ends = Vec::with_capacity(a.len() + 1);
    ends.push(0);
    for g in &a {
        ends.push(ends.last().copied().unwrap_or(0) + g.len());
    }
    let byte = |i: usize| ends.get(i).copied().unwrap_or(old.len());

    // The changed graphemes: `from..to` of `old`.
    let (from, to) = if head + tail >= shortest {
        // Only an insertion or only a removal, which may fit in several places.
        let (low, high) = (shortest - tail, head);
        let removed = a.len().saturating_sub(b.len());
        let index = |at: usize| ends.partition_point(|&e| e < at);
        let from = match hint {
            Some((s, e)) if s < e => index(s).clamp(low, high),
            Some((s, _)) => {
                let s = index(s);
                // Removing before the caret (Backspace) or after it (Delete).
                let back = s.checked_sub(removed).filter(|f| (low..=high).contains(f));
                back.unwrap_or_else(|| s.clamp(low, high))
            }
            None if edge == Edge::Start => low,
            None => high,
        };
        (from, from + removed)
    } else {
        (head, a.len() - tail)
    };
    let (from, to) = (byte(from), byte(to));
    // Where the changed part ends in `new`.
    let new_to = (to + new.len()).saturating_sub(old.len());
    let shifted = || (off + new.len()).saturating_sub(old.len());
    match edge {
        _ if off < from => off,
        _ if off > to => shifted(),
        Edge::Start => new_to,
        Edge::End => from,
        Edge::Caret if off == from => from,
        Edge::Caret if off == to => new_to,
        Edge::Caret => from,
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use serde_json::{Value, json};
    use wordcraft_engine::Session;

    use super::*;

    fn session(text: &str) -> Session {
        let mut s = Session::new(Document::new());
        s.prefs.autocorrect.enabled = false;
        if !text.is_empty() {
            // `/` breaks paragraphs, as `marked` writes them.
            run(&mut s, "text.insert", json!({"text": text.replace('/', "\n"), "paragraphs": true}));
        }
        s
    }

    fn run(s: &mut Session, id: &str, params: Value) {
        s.run(id, &params).unwrap_or_else(|e| panic!("{id}: {e}"));
    }

    /// The paragraphs, with `|` at `pos`.
    fn marked(doc: &Document, pos: &Pos) -> String {
        let all = doc.para_paths(pos.story).into_iter().map(|path| {
            let mut t = doc.para(pos.story, &path).map(|p| p.text.clone()).unwrap_or_default();
            if path == pos.path {
                t.insert(pos.off, '|');
            }
            t
        });
        all.collect::<Vec<_>>().join("/")
    }

    fn at(doc: &Document, spec: &str) -> Pos {
        // `spec` is the paragraph texts with `|` at the position, as `marked` writes them, or
        // just the paragraph the position is in.
        let paths = doc.para_paths(StoryRef::Body);
        let parts: Vec<&str> = spec.split('/').collect();
        let (i, off) = parts.iter().enumerate().find_map(|(i, p)| p.find('|').map(|off| (i, off))).expect("no | in the spec");
        let path = if parts.len() == 1 {
            let text = spec.replace('|', "");
            paths.iter().find(|p| doc.para(StoryRef::Body, p).is_some_and(|x| x.text == text)).expect("paragraph")
        } else {
            assert_eq!(parts.len(), paths.len(), "the spec matches the document");
            &paths[i]
        };
        let pos = Pos::new(StoryRef::Body, path.clone(), off);
        assert!(marked(doc, &pos).contains(parts[i]), "the spec matches the document");
        pos
    }

    fn select(s: &mut Session, from: &str, to: &str) {
        let sel = Selection { anchor: at(&s.doc, from), focus: at(&s.doc, to) };
        s.set_selection(sel);
    }

    /// Put the caret at `spec`, run `edit`, and give where `pos` (another spec) ends up.
    fn after(text: &str, pos: &str, bias: Bias, caret: &str, edit: &[(&str, Value)]) -> String {
        let mut s = session(text);
        let pos = at(&s.doc, pos);
        select(&mut s, caret, caret);
        let (old, hint) = (s.doc.clone(), s.sel.clone());
        for (id, params) in edit {
            run(&mut s, id, params.clone());
        }
        let edge = match bias {
            Bias::Before => Edge::Caret,
            Bias::After => Edge::Start,
        };
        let got = locate(&old, &s.doc, &pos, edge, Some(&hint));
        assert_eq!(s.doc.clamp(&got), got);
        marked(&s.doc, &got)
    }

    fn insert(text: &str) -> (&'static str, Value) {
        ("text.insert", json!({"text": text, "paragraphs": true}))
    }

    #[test]
    fn text_typed_before_after_and_at_the_position() {
        let p = "xin ch|ào";
        assert_eq!(after("xin chào", p, Bias::Before, "|xin chào", &[insert("A ")]), "A xin ch|ào");
        assert_eq!(after("xin chào", p, Bias::Before, "xin chào|", &[insert("!")]), "xin ch|ào!");
        assert_eq!(after("xin chào", p, Bias::Before, p, &[insert("ZZ")]), "xin ch|ZZào");
        assert_eq!(after("xin chào", p, Bias::After, p, &[insert("ZZ")]), "xin chZZ|ào");
        // Without a hint too.
        let s = session("xin chào");
        let mut t = session("xin chào");
        select(&mut t, p, p);
        run(&mut t, "text.insert", json!({"text": "ZZ"}));
        assert_eq!(marked(&t.doc, &track(&s.doc, &t.doc, &at(&s.doc, p), Bias::Before)), "xin ch|ZZào");
        assert_eq!(marked(&t.doc, &track(&s.doc, &t.doc, &at(&s.doc, p), Bias::After)), "xin chZZ|ào");
    }

    /// Typing the letter a word starts with right before it: the hint says which side.
    #[test]
    fn the_hint_places_an_ambiguous_insertion() {
        assert_eq!(after("xx mèo", "xx |mèo", Bias::After, "xx |mèo", &[insert("m")]), "xx m|mèo");
        assert_eq!(after("xx mèo", "xx m|èo", Bias::Before, "xx |mèo", &[insert("m")]), "xx mm|èo");
    }

    #[test]
    fn removal_around_the_position() {
        let mut s = session("một hai ba");
        let caret = at(&s.doc, "một h|ai ba");
        let old = s.doc.clone();
        select(&mut s, "một |hai ba", "một hai| ba");
        let hint = s.sel.clone();
        run(&mut s, "text.backspace", json!({}));
        let got = locate(&old, &s.doc, &caret, Edge::Caret, Some(&hint));
        assert_eq!(marked(&s.doc, &got), "một | ba");
        assert_eq!(after("abc def", "abc d|ef", Bias::Before, "abc| def", &[("text.backspace", json!({}))]), "ab d|ef");
    }

    #[test]
    fn a_new_paragraph_before_the_position() {
        let enter = ("text.newParagraph", json!({}));
        assert_eq!(after("một hai", "một h|ai", Bias::Before, "một |hai", std::slice::from_ref(&enter)), "một /h|ai");
        assert_eq!(after("một hai", "một h|ai", Bias::Before, "|một hai", std::slice::from_ref(&enter)), "/một h|ai");
        assert_eq!(after("một/hai", "h|ai", Bias::Before, "một|/hai", std::slice::from_ref(&enter)), "một//h|ai");
        // A caret where the line is split stays on the first line, the start of a selection moves down.
        assert_eq!(after("một hai", "một |hai", Bias::Before, "một |hai", std::slice::from_ref(&enter)), "một |/hai");
        assert_eq!(after("một hai", "một |hai", Bias::After, "một |hai", &[enter]), "một /|hai");
    }

    #[test]
    fn paragraphs_joined() {
        let back = ("text.backspace", json!({}));
        assert_eq!(after("một/hai", "h|ai", Bias::Before, "một/|hai", std::slice::from_ref(&back)), "mộth|ai");
        assert_eq!(after("một/hai", "mộ|t/hai", Bias::Before, "một/|hai", &[back]), "mộ|thai");
    }

    #[test]
    fn paragraphs_pasted_and_removed_above() {
        let p = "đuôi/cu|ối";
        assert_eq!(after("đuôi/cuối", p, Bias::Before, "|đuôi/cuối", &[insert("1\n2\n3\n")]), "1/2/3/đuôi/cu|ối");
        assert_eq!(after("đuôi/cuối", p, Bias::Before, "đu|ôi/cuối", &[insert("1\n2\n3")]), "đu1/2/3ôi/cu|ối");
        let mut s = session("một/hai/ba");
        let caret = at(&s.doc, "một/hai/b|a");
        let old = s.doc.clone();
        select(&mut s, "|một/hai/ba", "một/|hai/ba");
        run(&mut s, "text.backspace", json!({}));
        assert_eq!(marked(&s.doc, &track(&old, &s.doc, &caret, Bias::Before)), "hai/b|a");
        // The paragraph the position is in is removed.
        let old = s.doc.clone();
        let caret = at(&s.doc, "h|ai/ba");
        select(&mut s, "|hai/ba", "hai/|ba");
        run(&mut s, "text.backspace", json!({}));
        assert_eq!(marked(&s.doc, &track(&old, &s.doc, &caret, Bias::Before)), "|ba");
    }

    #[test]
    fn inside_a_table_cell() {
        let mut s = session("trên");
        run(&mut s, "text.newParagraph", json!({}));
        run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
        run(&mut s, "text.insert", json!({"text": "ô một"}));
        let caret = Pos { off: "ô m".len(), ..s.sel.focus.clone() };
        assert_eq!(s.doc.para_at(&caret).map(|p| p.text.as_str()), Some("ô một"));
        let check = |old: &Document, new: &Document, pos: &Pos| {
            let got = track(old, new, pos, Bias::Before);
            assert_eq!(new.para_at(&got).map(|p| p.text.get(..got.off)), Some(Some("ô m")), "{got:?}");
            got
        };
        // A row added above the cell.
        let old = s.doc.clone();
        run(&mut s, "table.insertRowAbove", json!({}));
        let moved = check(&old, &s.doc, &caret);
        assert_ne!(moved.path, caret.path);
        // A column added to its left.
        let old = s.doc.clone();
        s.set_selection(Selection::caret(moved.clone()));
        run(&mut s, "table.insertColumnLeft", json!({}));
        let moved = check(&old, &s.doc, &moved);
        // A paragraph added before the table.
        let old = s.doc.clone();
        s.set_selection(Selection::caret(at_start(&s.doc)));
        run(&mut s, "text.insert", json!({"text": "mới\nnữa\n", "paragraphs": true}));
        let moved = check(&old, &s.doc, &moved);
        // And typing in the cell itself, before the position.
        let old = s.doc.clone();
        let paragraph_start = Pos { off: 0, ..find_text(&s.doc, "ô một") };
        s.set_selection(Selection::caret(paragraph_start));
        run(&mut s, "text.insert", json!({"text": "xx "}));
        let got = track(&old, &s.doc, &moved, Bias::Before);
        assert_eq!(got.off, moved.off + 3);
    }

    fn at_start(doc: &Document) -> Pos {
        doc.start_of(StoryRef::Body)
    }

    fn find_text(doc: &Document, text: &str) -> Pos {
        let path = doc.para_paths(StoryRef::Body).into_iter().find(|p| doc.para(StoryRef::Body, p).is_some_and(|x| x.text == text));
        Pos::new(StoryRef::Body, path.expect("paragraph"), 0)
    }

    /// The position never lands inside a letter and its marks, or inside an emoji.
    #[test]
    fn whole_graphemes() {
        let (e, family) = ("e\u{302}\u{301}", "👨\u{200d}👩\u{200d}👧");
        let old = format!("a{e}b{family}c");
        for (new, from, to) in [
            // The marks of the letter change: the caret in front of it stays in front.
            (format!("ae\u{301}b{family}c"), 1, 1),
            (format!("aeb{family}c"), 1 + e.len(), 2),
            (format!("a{e}b👨c"), 2 + e.len() + family.len(), 2 + e.len() + "👨".len()),
            (format!("zz a{e}b{family}c"), 2 + e.len(), 5 + e.len()),
        ] {
            assert_eq!(in_text(&old, &new, from, Edge::Caret, None), to, "{new}");
        }
        // Adding a mark to a plain letter: the letter is replaced as a whole.
        assert_eq!(in_text("e", "e\u{301}", 0, Edge::Caret, None), 0);
        assert_eq!(in_text("e", "e\u{301}", 1, Edge::Caret, None), 3);
    }

    #[test]
    fn a_selection_never_grows_and_may_become_a_caret() {
        let mut s = session("một hai ba");
        let sel = Selection { anchor: at(&s.doc, "một hai| ba"), focus: at(&s.doc, "một |hai ba") };
        let old = s.doc.clone();
        select(&mut s, "một hai| ba", "một hai| ba");
        run(&mut s, "text.insert", json!({"text": "X"}));
        let got = track_selection_near(&old, &s.doc, &sel, Some(&Selection::caret(sel.anchor.clone())));
        assert_eq!(got, sel, "text typed at the end stays outside, the direction is kept");
        // All of it removed.
        let old = s.doc.clone();
        select(&mut s, "mộ|t haiX ba", "một haiX |ba");
        run(&mut s, "text.backspace", json!({}));
        let got = track_selection(&old, &s.doc, &sel);
        assert!(got.is_collapsed());
        assert_eq!(marked(&s.doc, &got.focus), "mộ|ba");
    }

    #[test]
    fn a_story_that_is_gone() {
        let s = session("thân");
        let pos = Pos::new(StoryRef::Part(99), Path::top(3), 7);
        assert_eq!(track(&s.doc, &s.doc, &pos, Bias::Before), s.doc.start_of(StoryRef::Body));
    }

    /// One edit somewhere in the document.
    fn edit() -> impl Strategy<Value = (usize, usize, usize, usize)> {
        (0..6usize, 0..64usize, 0..64usize, 0..8usize)
    }

    /// Any position of the body, picked by two numbers.
    fn any_pos(doc: &Document, para: usize, off: usize) -> Pos {
        let paths = doc.para_paths(StoryRef::Body);
        let path = paths[para % paths.len()].clone();
        let text = doc.para(StoryRef::Body, &path).map(|p| p.text.clone()).unwrap_or_default();
        let ends: Vec<usize> = text.grapheme_indices(true).map(|(i, _)| i).chain([text.len()]).collect();
        Pos::new(StoryRef::Body, path, ends[off % ends.len()])
    }

    fn apply(s: &mut Session, (kind, para, off, word): (usize, usize, usize, usize)) {
        const WORDS: [&str; 8] = ["a", "m", " ", "mèo ", "e\u{301}", "👍🏽", "x\ny", "\n"];
        let pos = any_pos(&s.doc, para, off);
        let other = any_pos(&s.doc, para + word / 4, off + word);
        s.set_selection(Selection::caret(pos.clone()));
        let (id, params) = match kind {
            0 => ("text.insert", json!({"text": WORDS[word], "paragraphs": true})),
            1 => ("text.newParagraph", json!({})),
            2 => ("text.backspace", json!({})),
            3 => ("text.delete", json!({})),
            4 => {
                s.set_selection(Selection { anchor: pos, focus: other });
                ("text.insert", json!({"text": WORDS[word], "paragraphs": true}))
            }
            _ => ("insert.table", json!({"rows": 2, "cols": 2})),
        };
        // A refusal (nothing to delete) is fine.
        s.run(id, &params).ok();
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 96, failure_persistence: None, ..ProptestConfig::default() })]

        #[test]
        fn any_edits_give_a_valid_position(
            edits in prop::collection::vec(edit(), 1..12),
            para in 0..64usize,
            off in 0..64usize,
        ) {
            let mut s = session("một hai/ba 👨‍👩‍👧 bốn/e\u{301}e/năm");
            let mut sel = Selection { anchor: any_pos(&s.doc, para, off), focus: any_pos(&s.doc, para + off % 2, off + 3) };
            for e in edits {
                let old = s.doc.clone();
                apply(&mut s, e);
                for bias in [Bias::Before, Bias::After] {
                    let got = track(&old, &s.doc, &sel.focus, bias);
                    prop_assert_eq!(s.doc.clamp(&got), got);
                }
                sel = track_selection(&old, &s.doc, &sel);
                prop_assert_eq!(s.doc.clamp(&sel.anchor), sel.anchor.clone());
                prop_assert_eq!(s.doc.clamp(&sel.focus), sel.focus.clone());
                prop_assert!(s.doc.para_at(&sel.anchor).is_some() && s.doc.para_at(&sel.focus).is_some());
            }
        }

        /// Editing other paragraphs leaves the position in front of the same text.
        #[test]
        fn edits_elsewhere_keep_the_text_around_the_position(
            edits in prop::collection::vec(edit(), 1..10),
            off in 0..64usize,
        ) {
            const MINE: &str = "đây là đoạn của tôi";
            const WORDS: [&str; 4] = ["a", "mèo ", "x\ny", "đ"];
            let mut s = session(&format!("trên một/trên hai/{MINE}/dưới một/dưới hai"));
            let mine = |doc: &Document| find_text(doc, MINE).path;
            let ends: Vec<usize> = MINE.grapheme_indices(true).map(|(i, _)| i).chain([MINE.len()]).collect();
            let mut pos = Pos::new(StoryRef::Body, mine(&s.doc), ends[off % ends.len()]);
            for (kind, para, at, word) in edits {
                let old = s.doc.clone();
                // Any paragraph but ours, and never an edit that reaches into it.
                let paths: Vec<Path> = s.doc.para_paths(StoryRef::Body).into_iter().filter(|p| *p != pos.path).collect();
                let path = paths[para % paths.len()].clone();
                let len = s.doc.para(StoryRef::Body, &path).map_or(0, |p| p.text.len());
                let end = if at % 2 == 0 { 0 } else { len };
                s.set_selection(Selection::caret(Pos::new(StoryRef::Body, path, end)));
                let (id, params) = match kind {
                    0 | 1 => ("text.insert", json!({"text": WORDS[word % 4], "paragraphs": true})),
                    2 => ("text.newParagraph", json!({})),
                    3 if end != 0 => ("text.backspace", json!({})),
                    4 if end != len => ("text.delete", json!({})),
                    _ => ("text.insert", json!({"text": MINE})),
                };
                s.run(id, &params).ok();
                let got = track(&old, &s.doc, &pos, Bias::Before);
                let text = s.doc.para_at(&got).map(|p| p.text.clone()).unwrap_or_default();
                prop_assert_eq!(text.as_str(), MINE);
                prop_assert_eq!(got.off, pos.off);
                pos = got;
            }
        }
    }
}

//! What an AI agent may do to the open document, and taking its turn back.

use std::path::Path;

use serde_json::{Value, json};
use wordcraft_doc::edit::Fragment;
use wordcraft_doc::props::{CharProps, ParaProps};
use wordcraft_doc::{Document, Pos};
use wordcraft_engine::cmd::canvas::CanvasMember;
use wordcraft_engine::cmd::edit::ClipHistory;
use wordcraft_engine::cmd::moves::PendingMove;
use wordcraft_engine::{ColumnBlock, MathEdit, Selection, Session};
use wordcraft_mcp::Backend as _;

use crate::EditorCore;
use crate::track::{self, Bias};

/// The agent's latest turn: every change it made since the person last changed the document.
#[derive(Clone, Copy, Debug)]
pub struct AgentTurn {
    /// Where the undo history stood before the turn.
    mark: u64,
    /// The document revision the turn left behind.
    rev_after: u64,
}

/// Gives the agent the person's selection ("the text I have selected").
pub const TAKE_USER_SELECTION: &str = "nghien.takeUserSelection";

/// The session state a command reads and writes besides the document and the selection. The
/// person and the agent each have their own.
#[derive(Clone, Default)]
pub(crate) struct Side {
    /// Formatting waiting for the next typed text.
    pending: Option<CharProps>,
    math: Option<MathEdit>,
    hf_return: Option<Selection>,
    clipboard: Option<Fragment>,
    clipboard_text: String,
    clipboard_html: String,
    clipboard_rtf: String,
    clip_history: ClipHistory,
    pending_move: Option<PendingMove>,
    painter: Option<(CharProps, Option<ParaProps>, bool)>,
    copied_format: Option<(CharProps, Option<ParaProps>)>,
    column: Option<ColumnBlock>,
    column_mode: bool,
    also_selected: Vec<Pos>,
    member: Option<CanvasMember>,
    goal_x: Option<f32>,
}

impl Side {
    /// Move the places kept here along with an edit made by the other one.
    pub(crate) fn follow(&mut self, old: &Document, new: &Document, hint: Option<&Selection>) {
        if let Some(math) = &mut self.math {
            // It points at the equation itself, so goes after what is put there.
            math.at = track::track(old, new, &math.at, Bias::After);
        }
        if let Some(sel) = &mut self.hf_return {
            *sel = track::track_selection_near(old, new, sel, hint);
        }
        // These hold places too, and last only until the next edit in the engine as well.
        self.column = None;
        self.also_selected.clear();
        self.member = None;
        self.pending_move = None;
    }

    /// Put this state and `sel` into the session, keeping here the state it had. Returns the
    /// selection it had.
    fn swap(&mut self, session: &mut Session, sel: Selection) -> Selection {
        let had = session.sel.clone();
        let waiting = session.waiting().cloned();
        std::mem::swap(&mut session.math, &mut self.math);
        std::mem::swap(&mut session.hf_return, &mut self.hf_return);
        std::mem::swap(&mut session.clipboard, &mut self.clipboard);
        std::mem::swap(&mut session.clipboard_text, &mut self.clipboard_text);
        std::mem::swap(&mut session.clipboard_html, &mut self.clipboard_html);
        std::mem::swap(&mut session.clipboard_rtf, &mut self.clipboard_rtf);
        std::mem::swap(&mut session.clip_history, &mut self.clip_history);
        std::mem::swap(&mut session.pending_move, &mut self.pending_move);
        std::mem::swap(&mut session.painter, &mut self.painter);
        std::mem::swap(&mut session.copied_format, &mut self.copied_format);
        std::mem::swap(&mut session.column, &mut self.column);
        std::mem::swap(&mut session.column_mode, &mut self.column_mode);
        std::mem::swap(&mut session.also_selected, &mut self.also_selected);
        std::mem::swap(&mut session.member, &mut self.member);
        std::mem::swap(&mut session.goal_x, &mut self.goal_x);
        place(session, sel, std::mem::replace(&mut self.pending, waiting));
        had
    }
}

/// Select `sel` with `pending` as the formatting picked there.
fn place(session: &mut Session, sel: Selection, pending: Option<CharProps>) {
    // With nothing pending, `set_selection` also forgets where Backspace carried the last from.
    session.pending = None;
    session.set_selection(sel);
    session.pending = pending;
}

/// Whether the agent's edit reached what the person is composing into: the text of the
/// paragraphs at the selection, or the selection's place in them.
fn disturbed(old: &Document, new: &Document, was: &Selection, now: &Selection) -> bool {
    let ((a, b), (x, y)) = (was.ordered(), now.ordered());
    let text = |d: &Document, p: &Pos| d.para_at(p).map(|p| p.text.clone());
    a.off != x.off
        || b.off != y.off
        || text(old, &a) != text(new, &x)
        || text(old, &b) != text(new, &y)
        || old.copy_range(&a, &b).plain_text() != new.copy_range(&x, &y).plain_text()
}

pub const BUSY_COMPOSING: &str = "Người dùng đang gõ dở một từ (bộ gõ). Thử lại sau vài giây.";

/// Why the agent may not run `command`, if it may not.
fn refusal(command: &str) -> Option<&'static str> {
    // The window shows one document: opening, closing and switching would hide the person's work.
    const FILE_ALLOWED: &[&str] =
        &["file.save", "file.saveAs", "file.exportPdf", "file.exportPng", "file.inspect", "file.info", "file.properties", "file.accessibility"];
    if command.starts_with("file.") && !FILE_ALLOWED.contains(&command) {
        return Some("lệnh tệp này không dành cho AI: AI chỉ sửa tài liệu đang mở, và lưu bản sao vào thư mục của AI");
    }
    // Macros could run any of the above; the other tools change the person's own settings.
    if command.starts_with("tools.") {
        return Some("lệnh công cụ (macro, tuỳ biến) không dành cho AI");
    }
    if matches!(command, "edit.undo" | "edit.undoTo" | "edit.redo" | "view.newWindow") {
        return Some("hoàn tác và cửa sổ là của người dùng (nút \"Hoàn tác lượt AI\")");
    }
    None
}

impl EditorCore {
    /// Answer one call of the agent's MCP server. The agent works at its own caret; the
    /// person's selection and clipboard are as they were afterwards, moved along with its edits.
    pub fn agent_call(&mut self, method: &str, mut params: Value) -> Result<Value, String> {
        let nested = matches!(method, "engine.execute" | "command");
        let command = if nested { params.get("command").and_then(Value::as_str).unwrap_or_default().to_string() } else { method.to_string() };
        if let Some(why) = refusal(&command) {
            return Err(format!("`{command}`: {why}"));
        }
        if command == "view.switchWindows" {
            // Listing only.
            let inner = if nested { params.get("params") } else { Some(&params) };
            if inner.and_then(|p| p.get("id")).is_some() {
                return Err("AI không được đổi tài liệu đang hiện".into());
            }
        }
        if command == TAKE_USER_SELECTION {
            return Ok(self.take_user_selection());
        }
        if matches!(command.as_str(), "file.save" | "file.saveAs" | "file.exportPdf" | "file.exportPng") {
            let folder = self.headless.automation_roots().and_then(|r| r.write_root()).map(Path::to_path_buf);
            let inner = if nested {
                if !params.get("params").is_some_and(Value::is_object) {
                    params["params"] = json!({});
                }
                &mut params["params"]
            } else {
                &mut params
            };
            if let Some(o) = inner.as_object_mut() {
                // A relative path is one in the agent's folder. The engine still checks that
                // it ends up there.
                if let Some(folder) = folder
                    && let Some(path) = o.get("path").and_then(Value::as_str).filter(|p| !p.is_empty() && Path::new(p).is_relative())
                {
                    let path = folder.join(path).to_string_lossy().into_owned();
                    o.insert("path".into(), Value::String(path));
                }
                // Saving somewhere writes a copy: the person's document keeps its own file, so
                // their next Save doesn't go into the agent's folder.
                if matches!(command.as_str(), "file.save" | "file.saveAs") && o.contains_key("path") {
                    o.insert("copy".into(), Value::Bool(true));
                }
            }
        }

        // The agent's edits never share an undo step with the person's typing, either way.
        let session = &mut self.headless.session;
        session.close_typing();
        let (old, rev, mark, dirty, page_hint) = (session.doc.clone(), session.rev(), session.undo_mark(), session.dirty, session.page_hint);
        let composing = self.marked.is_some();
        let before = composing.then(|| (self.agent_sel.clone(), self.agent_side.clone()));

        // The agent starts out after what the person has selected, never with it selected: its
        // first typing would replace it. It takes the selection only by asking.
        let start = self.agent_sel.clone().unwrap_or_else(|| Selection::caret(session.sel.ordered().1));
        let start = Selection { anchor: session.doc.clamp(&start.anchor), focus: session.doc.clamp(&start.focus) };
        // `side` holds the agent's state going in and the person's during the call.
        let mut side = std::mem::take(&mut self.agent_side);
        let user_sel = side.swap(session, start.clone());
        let result = self.headless.call(method, params);
        let session = &mut self.headless.session;
        session.close_typing();
        session.ui_requests.clear();

        let changed = session.rev() != rev;
        let mut tracked = user_sel.clone();
        if changed {
            tracked = track::track_selection_near(&old, &session.doc, &user_sel, Some(&start));
        }
        let rejected = composing && changed && disturbed(&old, &session.doc, &user_sel, &tracked);
        if rejected {
            // This also drops the redo history, which the agent's edit had cleared already.
            session.revert_since(mark);
            session.dirty = dirty;
            tracked = user_sel;
        } else if changed {
            side.follow(&old, &session.doc, Some(&start));
        }
        let agent_sel = side.swap(session, tracked);
        session.page_hint = page_hint;
        self.agent_side = side;
        self.agent_sel = Some(agent_sel);

        let rev_after = session.rev();
        if rejected {
            if let Some((sel, side)) = before {
                self.agent_sel = sel;
                self.agent_side = side;
            }
            // The document is as it was, under a new revision.
            if let Some(turn) = self.turn.as_mut().filter(|t| t.rev_after == rev) {
                turn.rev_after = rev_after;
            }
            return Err(BUSY_COMPOSING.into());
        }
        if rev_after != rev {
            match &mut self.turn {
                Some(turn) if turn.rev_after == rev => turn.rev_after = rev_after,
                _ => self.turn = Some(AgentTurn { mark, rev_after }),
            }
        }
        result
    }

    /// Put the agent's caret where the person's selection is, and tell it what is selected.
    fn take_user_selection(&mut self) -> Value {
        let session = self.session();
        let (sel, text) = (session.sel.clone(), session.selected_text());
        let collapsed = sel.is_collapsed();
        self.agent_sel = Some(sel);
        // Formatting and an equation the agent had open belong where its caret was.
        self.agent_side.pending = None;
        self.agent_side.math = None;
        json!({"text": text, "collapsed": collapsed})
    }

    /// Whether the agent's turn can be taken back without losing anything the person did since.
    pub fn can_undo_agent_turn(&self) -> bool {
        let session = self.session();
        self.marked.is_none() && self.turn.is_some_and(|t| t.rev_after == session.rev() && session.undo_mark() > t.mark)
    }

    pub fn undo_agent_turn(&mut self) {
        if !self.can_undo_agent_turn() {
            return;
        }
        if let Some(turn) = self.turn.take() {
            let session = self.session();
            let (old, sel, pending) = (session.doc.clone(), session.sel.clone(), session.waiting().cloned());
            self.as_person(false, |s| s.revert_since(turn.mark));
            // The undo steps recorded the agent's selection: put the person's back.
            let session = self.session_mut();
            let sel = track::track_selection(&old, &session.doc, &sel);
            place(session, sel, pending);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wordcraft_doc::StoryRef;

    fn exec(c: &mut EditorCore, command: &str, params: Value) -> Result<Value, String> {
        c.agent_call("engine.execute", json!({"command": command, "params": params}))
    }

    fn body(c: &EditorCore) -> String {
        c.session().doc.plain_text(StoryRef::Body)
    }

    #[test]
    fn the_agents_first_typing_spares_the_persons_selection() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = EditorCore::new(dir.path());
        c.ime_replace_text(None, "giữ nguyên");
        c.key_command("select.all", json!({}));
        assert!(!c.session().sel.is_collapsed());
        exec(&mut c, "text.insert", json!({"text": " AI"})).unwrap();
        assert_eq!(body(&c).trim_end(), "giữ nguyên AI");
        assert_eq!(c.session().selected_text().trim_end(), "giữ nguyên");
    }

    #[test]
    fn a_turn_is_undone_whole_and_keeps_the_persons_typing() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = EditorCore::new(&dir.path().join("agent"));
        c.ime_replace_text(None, "của tôi ");
        assert!(!c.can_undo_agent_turn());
        exec(&mut c, "text.insert", json!({"text": "một "})).unwrap();
        exec(&mut c, "text.insert", json!({"text": "hai"})).unwrap();
        assert!(c.can_undo_agent_turn());
        c.undo_agent_turn();
        assert_eq!(body(&c).trim_end(), "của tôi");
    }

    /// Once the person types, the earlier turn can no longer be taken back.
    #[test]
    fn typing_after_the_agent_disables_the_undo() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = EditorCore::new(&dir.path().join("agent"));
        exec(&mut c, "text.insert", json!({"text": "AI "})).unwrap();
        // The person's caret stayed in front of what the agent wrote at it.
        c.ime_replace_text(None, "người");
        assert!(!c.can_undo_agent_turn());
        c.undo_agent_turn();
        assert_eq!(body(&c), "ngườiAI ");
        // A new turn starts after the person's text and takes back only itself.
        exec(&mut c, "text.insert", json!({"text": "thêm"})).unwrap();
        assert_eq!(body(&c), "ngườiAI thêm");
        c.undo_agent_turn();
        assert_eq!(body(&c), "ngườiAI ");
    }

    #[test]
    fn files_stay_inside_the_agent_folder() {
        let dir = tempfile::tempdir().unwrap();
        let agent = dir.path().join("agent");
        let mine = dir.path().join("cua-toi.docx");
        let mut c = EditorCore::new(&agent);
        c.ime_replace_text(None, "nội dung");
        c.save(Some(&mine)).unwrap();
        let before = std::fs::read(&mine).unwrap();
        exec(&mut c, "text.insert", json!({"text": " AI"})).unwrap();

        // In place, or anywhere outside: refused.
        assert!(exec(&mut c, "file.save", json!({})).is_err());
        let outside = dir.path().join("ngoai.docx");
        assert!(exec(&mut c, "file.save", json!({"path": outside})).is_err());
        assert!(c.agent_call("file.save", json!({"path": agent.join("../x.docx")})).is_err());
        assert!(!outside.exists() && !dir.path().join("x.docx").exists());
        assert_eq!(std::fs::read(&mine).unwrap(), before);

        // A save inside is a copy: the document keeps its file and stays unsaved.
        exec(&mut c, "file.save", json!({"path": agent.join("ban-ai.docx")})).unwrap();
        assert!(agent.join("ban-ai.docx").exists());
        assert_eq!(c.path().as_deref(), Some(mine.as_path()));
        assert!(c.dirty());

        for command in ["file.open", "file.new", "file.print", "file.closeDocument", "tools.macros", "edit.undo"] {
            assert!(exec(&mut c, command, json!({"path": mine})).is_err(), "{command}");
        }
        // Reading a picture from outside is refused too.
        assert!(exec(&mut c, "insert.picture", json!({"path": mine})).is_err());
    }

    /// A document of the given paragraphs, the person's caret at its end.
    fn core(text: &str) -> (tempfile::TempDir, EditorCore) {
        let dir = tempfile::tempdir().unwrap();
        let mut c = EditorCore::new(&dir.path().join("agent"));
        c.run("text.insert", json!({"text": text, "paragraphs": true})).unwrap();
        (dir, c)
    }

    /// The person's selection, or with `agent` the agent's: paragraph and byte offsets.
    fn places(c: &EditorCore, agent: bool) -> ((usize, usize), (usize, usize)) {
        let sel = if agent { c.agent_selection().unwrap() } else { &c.session().sel };
        ((sel.anchor.path.last(), sel.anchor.off), (sel.focus.path.last(), sel.focus.off))
    }

    /// Put the person's caret at byte `off` of paragraph `para`.
    fn put(c: &mut EditorCore, para: usize, off: usize) {
        c.session_mut().set_selection(Selection::caret(Pos::body(para, off)));
    }

    fn select(c: &mut EditorCore, text: &str) {
        exec(c, "select.text", json!({"text": text})).unwrap();
    }

    #[test]
    fn the_agent_and_the_person_edit_side_by_side() {
        let (_d, mut c) = core("đầu A đuôi\ncủa người: ");
        select(&mut c, "A");
        let end = "của người: ".len();
        assert_eq!(places(&c, false), ((1, end), (1, end)), "selecting does not move the person");
        for ch in ["g", "õ", " ", "t", "i", "ế", "p"] {
            c.ime_replace_text(None, ch);
        }
        exec(&mut c, "text.insert", json!({"text": "BBB"})).unwrap();
        assert_eq!(body(&c), "đầu BBB đuôi\ncủa người: gõ tiếp");
        assert_eq!(places(&c, false).1, (1, "của người: gõ tiếp".len()));
    }

    #[test]
    fn typing_right_before_the_agents_selection() {
        // The typed letter is the one the selected word starts with.
        let (_d, mut c) = core("xx mèo yy");
        select(&mut c, "mèo");
        put(&mut c, 0, 3);
        c.ime_replace_text(None, "m");
        c.ime_replace_text(None, " ");
        exec(&mut c, "text.insert", json!({"text": "chó"})).unwrap();
        assert_eq!(body(&c), "xx m chó yy");
        // And right after it.
        select(&mut c, "chó");
        put(&mut c, 0, "xx m chó".len());
        c.ime_replace_text(None, "o");
        exec(&mut c, "text.insert", json!({"text": "gà"})).unwrap();
        assert_eq!(body(&c), "xx m gào yy");
    }

    #[test]
    fn composing_elsewhere_does_not_stop_the_agent() {
        let (_d, mut c) = core("của AI\ntôi viết ");
        select(&mut c, "AI");
        c.ime_set_marked(None, "tiếng", None);
        exec(&mut c, "text.insert", json!({"text": "máy\nhai dòng", "paragraphs": true})).unwrap();
        assert_eq!(c.marked_text(), Some("tiếng"));
        c.ime_replace_text(None, "tiếng");
        assert_eq!(body(&c), "của máy\nhai dòng\ntôi viết tiếng");
    }

    #[test]
    fn composing_where_the_agent_writes_stops_it() {
        let (_d, mut c) = core("tôi viết ở đây");
        exec(&mut c, "text.insert", json!({"text": " (AI)"})).unwrap();
        c.ime_replace_text(None, " x");
        c.run("edit.undo", json!({})).unwrap();
        assert!(c.session().can_redo());
        select(&mut c, "viết");
        exec(&mut c, "edit.copy", json!({})).unwrap();
        c.ime_set_marked(None, "dang", None);
        let (text, person, agent) = (body(&c), places(&c, false), places(&c, true));
        let (undo, dirty) = (c.session().undo_depth(), c.session().dirty);
        for (command, params) in [("text.insert", json!({"text": "chữ"})), ("edit.cut", json!({})), ("para.style", json!({"style": "Heading 1"}))] {
            let result = exec(&mut c, command, params);
            if command == "para.style" {
                // Formatting leaves the text and the place alone.
                assert!(result.is_ok(), "{result:?}");
                continue;
            }
            assert_eq!(result, Err(BUSY_COMPOSING.into()), "{command}");
            assert_eq!((body(&c), places(&c, false), places(&c, true)), (text.clone(), person, agent));
            assert_eq!((c.session().undo_depth(), c.session().dirty), (undo, dirty));
            // Known loss: the agent's edit cleared the redo history before it was taken back.
            assert!(!c.session().can_redo());
        }
        assert!(exec(&mut c, "document.text", json!({})).is_ok());
        c.commit_composition();
        assert_eq!(body(&c), "tôi viết ở đâydang (AI)");
    }

    #[test]
    fn a_refused_edit_keeps_the_agents_turn() {
        let (_d, mut c) = core("khác\ntôi");
        select(&mut c, "khác");
        exec(&mut c, "text.insert", json!({"text": "AI"})).unwrap();
        c.ime_set_marked(None, "x", None);
        exec(&mut c, "select.text", json!({"text": "tôi"})).unwrap();
        assert_eq!(exec(&mut c, "text.insert", json!({"text": "!"})), Err(BUSY_COMPOSING.into()));
        c.ime_set_marked(None, "", None);
        assert!(c.can_undo_agent_turn());
        c.undo_agent_turn();
        assert_eq!(body(&c), "khác\ntôi");
    }

    #[test]
    fn the_agent_has_its_own_clipboard_and_formatting() {
        let (_d, mut c) = core("người\nmáy");
        c.session_mut().set_selection(Selection { anchor: Pos::body(0, 0), focus: Pos::body(0, "người".len()) });
        assert_eq!(c.copy().as_deref(), Some("người"));
        put(&mut c, 0, 0);
        c.key_command("format.bold", json!({}));
        assert!(c.session().waiting().is_some());

        select(&mut c, "máy");
        exec(&mut c, "edit.copy", json!({})).unwrap();
        exec(&mut c, "text.insert", json!({"text": "ai "})).unwrap();
        exec(&mut c, "edit.paste", json!({})).unwrap();
        exec(&mut c, "format.italic", json!({})).unwrap();
        exec(&mut c, "text.insert", json!({"text": "!"})).unwrap();
        assert_eq!(body(&c), "người\nai máy!");
        assert_eq!(c.session().clipboard_text, "người");
        let typed = |c: &EditorCore, para: usize, off: usize| c.session().doc.para_at(&Pos::body(para, 0)).unwrap().props_of_char(off).clone();
        let agents = typed(&c, 1, "ai máy".len());
        assert_eq!((agents.italic, agents.bold), (Some(true), None), "the person's Cmd+B is not the agent's");
        // The person's bold is still waiting, and their paste is their own.
        c.ime_replace_text(None, "B");
        assert_eq!(typed(&c, 0, 0).bold, Some(true));
        c.paste("người");
        assert_eq!(body(&c), "Bngườingười\nai máy!");
    }

    #[test]
    fn a_failed_command_leaves_both_carets() {
        let (_d, mut c) = core("một hai");
        select(&mut c, "một");
        let (person, agent) = (places(&c, false), places(&c, true));
        assert!(exec(&mut c, "text.insert", json!({})).is_err());
        assert!(exec(&mut c, "no.such", json!({})).is_err());
        assert!(exec(&mut c, "select.text", json!({"text": "không có"})).is_err());
        assert_eq!((places(&c, false), places(&c, true)), (person, agent));
    }

    #[test]
    fn taking_the_persons_selection() {
        let (_d, mut c) = core("một hai ba");
        select(&mut c, "ba");
        c.session_mut().set_selection(Selection { anchor: Pos::body(0, 0), focus: Pos::body(0, "một".len()) });
        assert_eq!(exec(&mut c, TAKE_USER_SELECTION, json!({})), Ok(json!({"text": "một", "collapsed": false})));
        exec(&mut c, "text.insert", json!({"text": "MỘT"})).unwrap();
        assert_eq!(body(&c), "MỘT hai ba");
        put(&mut c, 0, 0);
        assert_eq!(c.agent_call(TAKE_USER_SELECTION, json!({})), Ok(json!({"text": "", "collapsed": true})));
    }

    #[test]
    fn undo_moves_the_other_caret_along() {
        let (_d, mut c) = core("trên\ndưới");
        select(&mut c, "trên");
        exec(&mut c, "text.insert", json!({"text": "một đoạn rất dài"})).unwrap();
        put(&mut c, 1, "dư".len());
        c.undo_agent_turn();
        assert_eq!(body(&c), "trên\ndưới");
        assert_eq!(places(&c, false), ((1, "dư".len()), (1, "dư".len())), "not to where the agent was");

        put(&mut c, 1, "dưới".len());
        c.ime_replace_text(None, " nữa");
        select(&mut c, "dưới nữa");
        put(&mut c, 0, 0);
        c.ime_replace_text(None, "0 ");
        c.run("edit.undo", json!({})).unwrap();
        c.run("edit.undo", json!({})).unwrap();
        assert_eq!(body(&c), "trên\ndưới");
        assert_eq!(places(&c, true), ((1, 0), (1, "dưới".len())));
        c.run("edit.redo", json!({})).unwrap();
        assert_eq!(body(&c), "trên\ndưới nữa");
        c.clear_agent_selection();
        assert!(c.agent_selection().is_none());
    }

    #[test]
    fn relative_paths_are_in_the_agent_folder() {
        let dir = tempfile::tempdir().unwrap();
        let agent = dir.path().join("agent");
        let mut c = EditorCore::new(&agent);
        c.ime_replace_text(None, "nội dung");
        for (command, name) in [("file.save", "a.docx"), ("file.saveAs", "b.docx"), ("file.exportPdf", "c.pdf"), ("file.exportPng", "d.png")] {
            exec(&mut c, command, json!({"path": name})).unwrap();
            assert!(agent.join(name).exists(), "{command}");
            let outside = format!("../{name}");
            assert!(exec(&mut c, command, json!({"path": outside})).is_err(), "{command}");
            assert!(c.agent_call(command, json!({"path": format!("new/../../{name}")})).is_err(), "{command}");
            assert!(!dir.path().join(name).exists(), "{command}");
        }
        assert!(c.path().is_none() && c.dirty());
    }
}

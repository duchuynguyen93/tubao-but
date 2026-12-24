//! [`EditorCore`]: the open document and everything the window asks of it.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Value, json};
use wordcraft_doc::{Document, Pos, StoryRef};
use wordcraft_engine::file_access::AutomationRoots;
use wordcraft_engine::{Selection, Session};
use wordcraft_geom::Rect;
use wordcraft_layout::DocLayout;
use wordcraft_layout::hit::Caret;
use wordcraft_mcp::Headless;

use crate::agent::{AgentTurn, Side};
use crate::ime::{Composition, Preview};
use crate::track;

/// Layout generations, unique in the process, so a page image of a closed document can never pass
/// for one of the next.
static EPOCH: AtomicU64 = AtomicU64::new(1);

pub struct EditorCore {
    /// The session lives in the MCP crate's headless backend so that agent calls go through its
    /// method dispatch and folder confinement. The window's own commands use it directly, and are
    /// not confined.
    pub(crate) headless: Headless,
    layout: Option<Arc<DocLayout>>,
    epoch: u64,
    words: Option<(u64, usize)>,
    pub(crate) marked: Option<Composition>,
    /// The page with the composition typed in, which is what is drawn while composing.
    pub(crate) preview: Option<Preview>,
    pub(crate) turn: Option<AgentTurn>,
    /// The agent's own caret or selection, once it has made a call. The session's selection is
    /// always the person's, except inside `agent_call`.
    pub(crate) agent_sel: Option<Selection>,
    /// What else the agent's commands keep for themselves (clipboard, waiting formatting).
    pub(crate) agent_side: Side,
}

fn prepare(session: &mut Session) {
    // AutoCorrect and the proofing marks are English-only here: they would rewrite and underline
    // Vietnamese.
    session.prefs.autocorrect.enabled = false;
    session.prefs.check_spelling = false;
    session.prefs.mark_grammar = false;
    session.view.proofing = false;
}

/// The folders agent commands are confined to. Fails closed: if they can't be set up, agents get
/// no file access at all.
fn agent_roots(agent_dir: &Path) -> Arc<AutomationRoots> {
    let made = tubao_but_mcp::platform::private_dir(agent_dir);
    match made.map_err(|e| e.to_string()).and_then(|()| AutomationRoots::new(Some(agent_dir), Some(agent_dir))) {
        Ok(Some(roots)) => roots,
        other => {
            log::warn!("agent folder {} unusable ({other:?}): agents get no file access", agent_dir.display());
            AutomationRoots::none()
        }
    }
}

impl EditorCore {
    /// A blank document; agents' file commands are confined to `agent_dir`.
    pub fn new(agent_dir: &Path) -> Self {
        let mut session = Session::new(Document::new());
        prepare(&mut session);
        let mut headless = Headless::default().with_automation_roots(Some(agent_roots(agent_dir)));
        headless.session = session;
        Self { headless, layout: None, epoch: 0, words: None, marked: None, preview: None, turn: None, agent_sel: None, agent_side: Side::default() }
    }

    /// Open `path`.
    pub fn open(path: &Path, agent_dir: &Path) -> Result<Self, String> {
        let mut core = Self::new(agent_dir);
        core.run("file.open", json!({"path": path.to_string_lossy()}))?;
        core.headless.session.dirty = false;
        Ok(core)
    }

    pub fn session(&self) -> &Session {
        &self.headless.session
    }

    pub fn session_mut(&mut self) -> &mut Session {
        &mut self.headless.session
    }

    /// The layout on screen: with a composition, of the document as it would be with that typed.
    /// [`EditorCore::epoch`] changes whenever it is a new one.
    pub fn layout(&mut self) -> Arc<DocLayout> {
        self.refresh_preview();
        let layout = self.preview_layout().unwrap_or_else(|| self.headless.session.layout());
        if self.layout.as_ref().is_none_or(|old| !Arc::ptr_eq(old, &layout)) {
            self.layout = Some(layout.clone());
            self.epoch = EPOCH.fetch_add(1, Ordering::Relaxed);
        }
        layout
    }

    /// The generation of the layout [`EditorCore::layout`] returns now.
    pub fn epoch(&mut self) -> u64 {
        self.layout();
        self.epoch
    }

    /// Run one engine command as the person at the keyboard.
    pub fn run(&mut self, id: &str, params: Value) -> Result<Value, String> {
        // Undo and redo change the document wherever they like, not at the caret.
        let at_caret = !matches!(id, "edit.undo" | "edit.undoTo" | "edit.redo");
        let result = self.as_person(at_caret, |s| s.run(id, &params)).map_err(|e| e.to_string());
        self.headless.session.ui_requests.clear();
        result
    }

    /// The one way the person's changes reach the document: the agent's caret is moved along
    /// with them. `at_caret` says the change is made at the person's selection.
    pub(crate) fn as_person<R>(&mut self, at_caret: bool, f: impl FnOnce(&mut Session) -> R) -> R {
        let session = &mut self.headless.session;
        let Some(agent_sel) = &mut self.agent_sel else { return f(session) };
        let (old, rev) = (session.doc.clone(), session.rev());
        let hint = at_caret.then(|| session.sel.clone());
        let out = f(session);
        if session.rev() != rev {
            *agent_sel = track::track_selection_near(&old, &session.doc, agent_sel, hint.as_ref());
            self.agent_side.follow(&old, &session.doc, hint.as_ref());
        }
        out
    }

    /// Run a command for its effect; a refusal (nothing to delete, locked control) is only logged.
    pub(crate) fn act(&mut self, id: &str, params: Value) {
        if let Err(e) = self.run(id, params) {
            log::debug!("{id}: {e}");
        }
    }

    // ---- editing ----

    /// Backspace. Right after typing it stays in the typing's undo step, so a delete-and-retype
    /// input method (EVKey, Unikey) doesn't leave one step per tone mark.
    pub fn backspace(&mut self) {
        self.commit_composition();
        let session = &mut self.headless.session;
        let join = session.typing_open() && session.sel.is_collapsed();
        if join {
            session.join_next_undo();
        }
        self.act("text.backspace", json!({}));
        if join {
            self.headless.session.continue_typing();
        }
    }

    /// Any other keyboard command (Delete, Enter, Tab, formatting, caret movement, undo).
    pub fn key_command(&mut self, id: &str, params: Value) {
        self.commit_composition();
        if id.starts_with("caret.") || id.starts_with("select.") {
            self.headless.session.close_typing();
        }
        self.act(id, params);
        self.note_caret_page();
    }

    /// Keep the engine's "page the caret is on" current: headers repeat and tables split.
    fn note_caret_page(&mut self) {
        if let Some(caret) = self.caret() {
            self.headless.session.set_page_hint(caret.page);
        }
    }

    /// The text to put on the system clipboard.
    pub fn copy(&mut self) -> Option<String> {
        self.commit_composition();
        if self.session().sel.is_collapsed() {
            return None;
        }
        self.run("edit.copy", json!({})).ok()?;
        Some(self.session().clipboard_text.clone())
    }

    pub fn cut(&mut self) -> Option<String> {
        self.commit_composition();
        if self.session().sel.is_collapsed() {
            return None;
        }
        self.run("edit.cut", json!({})).ok()?;
        Some(self.session().clipboard_text.clone())
    }

    /// Paste the system clipboard's `text`: with formatting when it is what was last copied here.
    pub fn paste(&mut self, text: &str) {
        self.commit_composition();
        if self.session().clipboard.is_some() && self.session().clipboard_text == text {
            self.act("edit.paste", json!({}));
        } else {
            self.act("edit.pasteText", json!({"text": text}));
        }
    }

    // ---- mouse ----

    fn hit(&mut self, page: usize, x: f32, y: f32) -> Option<Pos> {
        self.layout().hit(page, x, y, StoryRef::Body)
    }

    /// A click (or, with `extend`, a drag or Shift+click) at (`x`, `y`) points on `page`.
    pub fn click(&mut self, page: usize, x: f32, y: f32, extend: bool) {
        self.commit_composition();
        let Some(pos) = self.hit(page, x, y) else { return };
        let session = &mut self.headless.session;
        let sel = if extend { Selection { anchor: session.sel.anchor.clone(), focus: pos } } else { Selection::caret(pos) };
        session.close_typing();
        session.goal_x = None;
        session.set_selection(sel);
        session.set_page_hint(page);
    }

    // ---- what to draw ----

    pub fn caret(&mut self) -> Option<Caret> {
        let into = self.marked.as_ref().map_or(0, |c| c.selected.end);
        self.marked_caret(into)
    }

    /// Highlight rectangles of the selection: (page, rectangle in points). None while composing,
    /// as the composition has taken the selection's place.
    pub fn selection_rects(&mut self) -> Vec<(usize, Rect)> {
        let layout = self.layout();
        let (doc, sel) = self.showing();
        if self.marked.is_some() || sel.is_collapsed() {
            return Vec::new();
        }
        let (a, b) = sel.ordered();
        layout.selection_rects(doc, &a, &b, self.session().page_hint)
    }

    /// The agent's selection, once it has made a call.
    pub fn agent_selection(&self) -> Option<&Selection> {
        self.agent_sel.as_ref()
    }

    pub fn agent_caret(&mut self) -> Option<Caret> {
        let layout = self.layout();
        layout.caret_on(&self.showing_agent_selection()?.focus, self.session().page_hint)
    }

    /// Like [`EditorCore::selection_rects`], for the agent's selection.
    pub fn agent_selection_rects(&mut self) -> Vec<(usize, Rect)> {
        let layout = self.layout();
        let Some(sel) = self.showing_agent_selection().filter(|s| !s.is_collapsed()) else { return Vec::new() };
        let (a, b) = sel.ordered();
        layout.selection_rects(self.showing().0, &a, &b, self.session().page_hint)
    }

    /// Forget the agent's caret and clipboard (the switch is off).
    pub fn clear_agent_selection(&mut self) {
        self.agent_sel = None;
        self.agent_side = Side::default();
    }

    pub fn word_count(&mut self) -> usize {
        let rev = self.session().rev();
        match self.words {
            Some((r, n)) if r == rev => n,
            _ => {
                let n = self.session().word_count();
                self.words = Some((rev, n));
                n
            }
        }
    }

    // ---- files ----

    pub fn dirty(&self) -> bool {
        self.session().dirty || self.marked.is_some()
    }

    pub fn path(&self) -> Option<PathBuf> {
        self.session().path.clone()
    }

    /// Save to `path`, or in place. The engine writes a temporary file and renames it over the
    /// destination.
    pub fn save(&mut self, path: Option<&Path>) -> Result<(), String> {
        self.commit_composition();
        let params = match path {
            Some(p) => json!({"path": p.to_string_lossy()}),
            None if self.path().is_some() => json!({}),
            None => return Err("no path".into()),
        };
        let reply = self.run("file.save", params)?;
        if reply.get("saved") == Some(&Value::Bool(false)) {
            return Err("not saved".into());
        }
        Ok(())
    }
}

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

use crate::agent::AgentTurn;
use crate::ime::Composition;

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
    pub(crate) turn: Option<AgentTurn>,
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
    use std::os::unix::fs::PermissionsExt as _;
    let made = std::fs::create_dir_all(agent_dir).and_then(|()| std::fs::set_permissions(agent_dir, std::fs::Permissions::from_mode(0o700)));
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
        Self { headless, layout: None, epoch: 0, words: None, marked: None, turn: None }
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

    /// The current layout. [`EditorCore::epoch`] changes whenever it is a new one.
    pub fn layout(&mut self) -> Arc<DocLayout> {
        let layout = self.headless.session.layout();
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
        let result = self.headless.session.run(id, &params).map_err(|e| e.to_string());
        self.headless.session.ui_requests.clear();
        result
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
        let layout = self.layout();
        let session = self.session();
        layout.caret_on(&session.sel.focus, session.page_hint)
    }

    /// Highlight rectangles of the selection: (page, rectangle in points).
    pub fn selection_rects(&mut self) -> Vec<(usize, Rect)> {
        let layout = self.layout();
        let session = self.session();
        if session.sel.is_collapsed() {
            return Vec::new();
        }
        let (a, b) = session.sel.ordered();
        layout.selection_rects(&session.doc, &a, &b, session.page_hint)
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

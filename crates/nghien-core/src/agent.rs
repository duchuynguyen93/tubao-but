//! What an AI agent may do to the open document, and taking its turn back.

use serde_json::{Value, json};
use wordcraft_mcp::Backend as _;

use crate::EditorCore;

/// The agent's latest turn: every change it made since the person last changed the document.
#[derive(Clone, Copy, Debug)]
pub struct AgentTurn {
    /// Where the undo history stood before the turn.
    mark: u64,
    /// The document revision the turn left behind.
    rev_after: u64,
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

/// Commands that leave the document and the selection alone.
fn read_only(command: &str) -> bool {
    matches!(command, "document.inspect" | "document.text" | "engine.commands" | "ui.render" | "render.page" | "ui.parity")
}

impl EditorCore {
    /// Answer one call of the agent's MCP server.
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
        if self.marked.is_some() && !read_only(&command) {
            return Err(BUSY_COMPOSING.into());
        }
        // Saving somewhere writes a copy: the person's document keeps its own file, so their
        // next Save doesn't go into the agent's folder.
        if matches!(command.as_str(), "file.save" | "file.saveAs") {
            let inner = if nested {
                if !params.get("params").is_some_and(Value::is_object) {
                    params["params"] = json!({});
                }
                &mut params["params"]
            } else {
                &mut params
            };
            if inner.get("path").is_some()
                && let Some(o) = inner.as_object_mut()
            {
                o.insert("copy".into(), Value::Bool(true));
            }
        }

        // The agent's edits never share an undo step with the person's typing, either way.
        self.session_mut().close_typing();
        let (rev, mark) = (self.session().rev(), self.session().undo_mark());
        let result = self.headless.call(method, params);
        self.session_mut().close_typing();
        self.session_mut().ui_requests.clear();
        let rev_after = self.session().rev();
        if rev_after != rev {
            match &mut self.turn {
                Some(turn) if turn.rev_after == rev => turn.rev_after = rev_after,
                _ => self.turn = Some(AgentTurn { mark, rev_after }),
            }
        }
        result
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
            self.session_mut().revert_since(turn.mark);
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
        c.ime_replace_text(None, "người");
        assert!(!c.can_undo_agent_turn());
        c.undo_agent_turn();
        assert!(body(&c).contains("AI người"));
        // A new turn starts after the person's text and takes back only itself.
        exec(&mut c, "text.insert", json!({"text": " thêm"})).unwrap();
        c.undo_agent_turn();
        assert_eq!(body(&c).trim_end(), "AI người");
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

    #[test]
    fn agent_waits_while_the_person_composes() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = EditorCore::new(&dir.path().join("agent"));
        c.ime_set_marked(None, "dang", None);
        assert_eq!(exec(&mut c, "text.insert", json!({"text": "x"})), Err(BUSY_COMPOSING.into()));
        assert!(exec(&mut c, "document.text", json!({})).is_ok());
    }
}

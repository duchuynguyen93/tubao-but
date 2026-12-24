//! What each key action does.

use gpui_kit::{Context, Div, InteractiveElement as _};
use serde_json::json;

use crate::editor::Editor;
use crate::keys;

/// An engine command, as is.
macro_rules! commands {
    ($el:ident, $cx:ident, $($action:ident => $id:literal $params:tt),* $(,)?) => {
        $el$(.on_action($cx.listener(|this: &mut Editor, _: &keys::$action, _, cx| this.command(cx, $id, json!($params)))))*
    };
}

pub(crate) fn register(el: Div, cx: &mut Context<Editor>) -> Div {
    let el = commands!(el, cx,
        Undo => "edit.undo" {},
        Redo => "edit.redo" {},
        Bold => "format.bold" {},
        Italic => "format.italic" {},
        Underline => "format.underline" {},
        SelectAll => "select.all" {},
        Delete => "text.delete" {},
        DeleteWordBack => "text.deleteWordBack" {},
        Enter => "text.newParagraph" {},
        LineBreak => "text.lineBreak" {},
        Tab => "text.tab" {},
        BackTab => "text.backTab" {},
        Left => "caret.left" {},
        Right => "caret.right" {},
        Up => "caret.up" {},
        Down => "caret.down" {},
        SelectLeft => "caret.left" {"extend": true},
        SelectRight => "caret.right" {"extend": true},
        SelectUp => "caret.up" {"extend": true},
        SelectDown => "caret.down" {"extend": true},
        WordLeft => "caret.wordLeft" {},
        WordRight => "caret.wordRight" {},
        SelectWordLeft => "caret.wordLeft" {"extend": true},
        SelectWordRight => "caret.wordRight" {"extend": true},
        Home => "caret.home" {},
        End => "caret.end" {},
        SelectHome => "caret.home" {"extend": true},
        SelectEnd => "caret.end" {"extend": true},
        DocStart => "caret.docStart" {},
        DocEnd => "caret.docEnd" {},
        SelectDocStart => "caret.docStart" {"extend": true},
        SelectDocEnd => "caret.docEnd" {"extend": true},
        PageUp => "caret.pageUp" {},
        PageDown => "caret.pageDown" {},
    );
    el.on_action(cx.listener(|this, _: &keys::Backspace, _, cx| this.edit(cx, tubao_but_core::EditorCore::backspace)))
        .on_action(cx.listener(|this, _: &keys::Copy, _, cx| this.copy(false, cx)))
        .on_action(cx.listener(|this, _: &keys::Cut, _, cx| this.copy(true, cx)))
        .on_action(cx.listener(|this, _: &keys::Paste, _, cx| this.paste(cx)))
        .on_action(cx.listener(|this, _: &keys::ZoomIn, _, cx| this.zoom_step(true, cx)))
        .on_action(cx.listener(|this, _: &keys::ZoomOut, _, cx| this.zoom_step(false, cx)))
        .on_action(cx.listener(|this, _: &keys::ZoomReset, _, cx| this.zoom_to(1., cx)))
        .on_action(cx.listener(|this, _: &keys::FitWidth, _, cx| this.fit_width(cx)))
        .on_action(cx.listener(|this, _: &keys::Open, window, cx| this.open_dialog(window, cx)))
        .on_action(cx.listener(|this, _: &keys::Save, window, cx| this.save(|_, _, _| {}, window, cx)))
        .on_action(cx.listener(|this, _: &keys::CloseWindow, window, cx| this.close(window, cx)))
        .on_action(cx.listener(|this, _: &keys::Quit, window, cx| this.quit(window, cx)))
}

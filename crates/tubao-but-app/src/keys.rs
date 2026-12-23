//! Keyboard shortcuts and the menu bar. Printable keys are not bound: they reach the document
//! through the text input system.

use gpui_kit::{App, KeyBinding, Menu, MenuItem, actions};
use tubao_but_core::APP_NAME;

use crate::strings;

/// The key context of the page area.
pub const CONTEXT: &str = "Editor";

actions!(
    tubao_but,
    [
        Open,
        Save,
        Undo,
        Redo,
        Bold,
        Italic,
        Underline,
        SelectAll,
        Copy,
        Cut,
        Paste,
        Backspace,
        Delete,
        DeleteWordBack,
        Enter,
        LineBreak,
        Tab,
        BackTab,
        Left,
        Right,
        Up,
        Down,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        Home,
        End,
        SelectHome,
        SelectEnd,
        DocStart,
        DocEnd,
        SelectDocStart,
        SelectDocEnd,
        PageUp,
        PageDown,
        CloseWindow,
        Quit
    ]
);

pub fn bind(cx: &mut App) {
    let c = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("cmd-o", Open, None),
        KeyBinding::new("cmd-s", Save, None),
        KeyBinding::new("cmd-w", CloseWindow, None),
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-z", Undo, c),
        KeyBinding::new("cmd-shift-z", Redo, c),
        KeyBinding::new("cmd-b", Bold, c),
        KeyBinding::new("cmd-i", Italic, c),
        KeyBinding::new("cmd-u", Underline, c),
        KeyBinding::new("cmd-a", SelectAll, c),
        KeyBinding::new("cmd-c", Copy, c),
        KeyBinding::new("cmd-x", Cut, c),
        KeyBinding::new("cmd-v", Paste, c),
        KeyBinding::new("backspace", Backspace, c),
        KeyBinding::new("shift-backspace", Backspace, c),
        KeyBinding::new("alt-backspace", DeleteWordBack, c),
        KeyBinding::new("delete", Delete, c),
        KeyBinding::new("enter", Enter, c),
        KeyBinding::new("shift-enter", LineBreak, c),
        KeyBinding::new("tab", Tab, c),
        KeyBinding::new("shift-tab", BackTab, c),
        KeyBinding::new("left", Left, c),
        KeyBinding::new("right", Right, c),
        KeyBinding::new("up", Up, c),
        KeyBinding::new("down", Down, c),
        KeyBinding::new("shift-left", SelectLeft, c),
        KeyBinding::new("shift-right", SelectRight, c),
        KeyBinding::new("shift-up", SelectUp, c),
        KeyBinding::new("shift-down", SelectDown, c),
        KeyBinding::new("alt-left", WordLeft, c),
        KeyBinding::new("alt-right", WordRight, c),
        KeyBinding::new("alt-shift-left", SelectWordLeft, c),
        KeyBinding::new("alt-shift-right", SelectWordRight, c),
        KeyBinding::new("home", Home, c),
        KeyBinding::new("end", End, c),
        KeyBinding::new("cmd-left", Home, c),
        KeyBinding::new("cmd-right", End, c),
        KeyBinding::new("shift-home", SelectHome, c),
        KeyBinding::new("shift-end", SelectEnd, c),
        KeyBinding::new("cmd-shift-left", SelectHome, c),
        KeyBinding::new("cmd-shift-right", SelectEnd, c),
        KeyBinding::new("cmd-up", DocStart, c),
        KeyBinding::new("cmd-down", DocEnd, c),
        KeyBinding::new("cmd-shift-up", SelectDocStart, c),
        KeyBinding::new("cmd-shift-down", SelectDocEnd, c),
        KeyBinding::new("pageup", PageUp, c),
        KeyBinding::new("pagedown", PageDown, c),
    ]);
    cx.set_menus(vec![
        Menu { name: APP_NAME.into(), items: vec![MenuItem::action(strings::MENU_QUIT, Quit)], disabled: false },
        Menu {
            name: strings::MENU_FILE.into(),
            items: vec![
                MenuItem::action(strings::OPEN, Open),
                MenuItem::action(strings::SAVE, Save),
                MenuItem::action(strings::MENU_CLOSE, CloseWindow),
            ],
            disabled: false,
        },
        Menu {
            name: strings::MENU_EDIT.into(),
            items: vec![
                MenuItem::action(strings::UNDO, Undo),
                MenuItem::action(strings::REDO, Redo),
                MenuItem::separator(),
                MenuItem::action(strings::MENU_CUT, Cut),
                MenuItem::action(strings::MENU_COPY, Copy),
                MenuItem::action(strings::MENU_PASTE, Paste),
                MenuItem::action(strings::MENU_SELECT_ALL, SelectAll),
            ],
            disabled: false,
        },
    ]);
}

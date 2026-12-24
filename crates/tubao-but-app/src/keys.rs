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
        ZoomIn,
        ZoomOut,
        ZoomReset,
        FitWidth,
        CloseWindow,
        Quit
    ]
);

pub fn bind(cx: &mut App) {
    cx.bind_keys(bindings(cfg!(target_os = "macos")));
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
        Menu {
            name: strings::MENU_VIEW.into(),
            items: vec![
                MenuItem::action(strings::ZOOM_IN, ZoomIn),
                MenuItem::action(strings::ZOOM_OUT, ZoomOut),
                MenuItem::action(strings::ZOOM_ACTUAL, ZoomReset),
                MenuItem::action(strings::FIT_WIDTH, FitWidth),
            ],
            disabled: false,
        },
    ]);
}

/// The shortcuts, for macOS or for Windows and Linux. The second set binds no `alt-`: AltGr there
/// is Ctrl+Alt, and typing with it must reach the document.
fn bindings(mac: bool) -> Vec<KeyBinding> {
    let c = Some(CONTEXT);
    // What gpui's `secondary-` means, which `KeyBinding::new` doesn't take.
    let secondary = |on_mac: &'static str, elsewhere: &'static str| if mac { on_mac } else { elsewhere };
    let mut all = vec![
        KeyBinding::new(secondary("cmd-o", "ctrl-o"), Open, None),
        KeyBinding::new(secondary("cmd-s", "ctrl-s"), Save, None),
        KeyBinding::new(secondary("cmd-w", "ctrl-w"), CloseWindow, None),
        KeyBinding::new(secondary("cmd-q", "ctrl-q"), Quit, None),
        KeyBinding::new(secondary("cmd-z", "ctrl-z"), Undo, c),
        KeyBinding::new(secondary("cmd-shift-z", "ctrl-y"), Redo, c),
        KeyBinding::new(secondary("cmd-b", "ctrl-b"), Bold, c),
        KeyBinding::new(secondary("cmd-i", "ctrl-i"), Italic, c),
        KeyBinding::new(secondary("cmd-u", "ctrl-u"), Underline, c),
        KeyBinding::new(secondary("cmd-a", "ctrl-a"), SelectAll, c),
        KeyBinding::new(secondary("cmd-c", "ctrl-c"), Copy, c),
        KeyBinding::new(secondary("cmd-x", "ctrl-x"), Cut, c),
        KeyBinding::new(secondary("cmd-v", "ctrl-v"), Paste, c),
        KeyBinding::new(secondary("cmd-=", "ctrl-="), ZoomIn, c),
        KeyBinding::new(secondary("cmd-+", "ctrl-+"), ZoomIn, c),
        KeyBinding::new(secondary("cmd--", "ctrl--"), ZoomOut, c),
        KeyBinding::new(secondary("cmd-0", "ctrl-0"), ZoomReset, c),
        KeyBinding::new("backspace", Backspace, c),
        KeyBinding::new("shift-backspace", Backspace, c),
        KeyBinding::new(secondary("alt-backspace", "ctrl-backspace"), DeleteWordBack, c),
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
        KeyBinding::new(secondary("alt-left", "ctrl-left"), WordLeft, c),
        KeyBinding::new(secondary("alt-right", "ctrl-right"), WordRight, c),
        KeyBinding::new(secondary("alt-shift-left", "ctrl-shift-left"), SelectWordLeft, c),
        KeyBinding::new(secondary("alt-shift-right", "ctrl-shift-right"), SelectWordRight, c),
        KeyBinding::new("home", Home, c),
        KeyBinding::new("end", End, c),
        KeyBinding::new("shift-home", SelectHome, c),
        KeyBinding::new("shift-end", SelectEnd, c),
        KeyBinding::new(secondary("cmd-up", "ctrl-home"), DocStart, c),
        KeyBinding::new(secondary("cmd-down", "ctrl-end"), DocEnd, c),
        KeyBinding::new(secondary("cmd-shift-up", "ctrl-shift-home"), SelectDocStart, c),
        KeyBinding::new(secondary("cmd-shift-down", "ctrl-shift-end"), SelectDocEnd, c),
        KeyBinding::new("pageup", PageUp, c),
        KeyBinding::new("pagedown", PageDown, c),
    ];
    // A Mac keyboard often has no Home and End.
    if mac {
        all.extend([
            KeyBinding::new("cmd-left", Home, c),
            KeyBinding::new("cmd-right", End, c),
            KeyBinding::new("cmd-shift-left", SelectHome, c),
            KeyBinding::new("cmd-shift-right", SelectEnd, c),
        ]);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_key_does_one_thing_and_alt_is_only_for_the_mac() {
        for mac in [true, false] {
            let all = bindings(mac);
            let mut seen = std::collections::HashSet::new();
            for binding in &all {
                for key in binding.keystrokes() {
                    let m = key.modifiers();
                    assert!(seen.insert((*m, key.key().to_string())), "mac {mac}: {m:?} {} is bound twice", key.key());
                    assert!(mac || !m.alt, "alt-{} outside macOS", key.key());
                    assert!(if mac { !m.control } else { !m.platform }, "mac {mac}: wrong modifier on {}", key.key());
                }
            }
        }
    }
}

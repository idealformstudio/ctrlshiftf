//! The command palette: every command by name, with its key beside it.
//! Choosing one presses that key, so the palette can never do something
//! the keyboard cannot.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// Where a command makes sense: anywhere, on a row of the tree, or in a
/// file being read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scope {
    Any,
    Tree,
    File,
}

pub struct Command {
    pub name: &'static str,
    /// The key as the hints write it.
    pub key: &'static str,
    press: (KeyCode, KeyModifiers),
    scope: Scope,
}

const fn cmd(name: &'static str, key: &'static str, code: KeyCode, mods: KeyModifiers, scope: Scope) -> Command {
    Command { name, key, press: (code, mods), scope }
}

const NONE: KeyModifiers = KeyModifiers::NONE;
const ALT: KeyModifiers = KeyModifiers::ALT;
const CTRL: KeyModifiers = KeyModifiers::CONTROL;

const COMMANDS: &[Command] = &[
    cmd("Rename", "r", KeyCode::Char('r'), NONE, Scope::Tree),
    cmd("Delete", "Del", KeyCode::Delete, NONE, Scope::Tree),
    cmd("Keep as a tab", "t", KeyCode::Char('t'), NONE, Scope::Tree),
    cmd("Changed files only, or all", "c", KeyCode::Char('c'), NONE, Scope::Tree),
    cmd("Hidden files, show or not", ".", KeyCode::Char('.'), NONE, Scope::Tree),
    cmd("Into the file, the box stays", "Tab", KeyCode::Tab, NONE, Scope::Tree),
    cmd("Open in the editor program", "m", KeyCode::Char('m'), NONE, Scope::Tree),
    cmd("Filter the tree by name", "/", KeyCode::Char('/'), NONE, Scope::Tree),
    cmd("Blame: who changed each line", "B", KeyCode::Char('B'), NONE, Scope::File),
    cmd("Find in this file", "/", KeyCode::Char('/'), NONE, Scope::File),
    cmd("Type in this file", "Enter", KeyCode::Enter, NONE, Scope::File),
    cmd("Keep as a tab", "t", KeyCode::Char('t'), NONE, Scope::File),
    cmd("Open in the editor program", "m", KeyCode::Char('m'), NONE, Scope::File),
    cmd("Top of the file", "g", KeyCode::Char('g'), NONE, Scope::File),
    cmd("Bottom of the file", "G", KeyCode::Char('G'), NONE, Scope::File),
    cmd("Back to the tree", "Esc", KeyCode::Esc, NONE, Scope::File),
    cmd("New file", "Ctrl+N", KeyCode::Char('n'), ALT, Scope::Any),
    cmd("Go to file", "Ctrl+P", KeyCode::Char('p'), CTRL.union(ALT), Scope::Any),
    cmd("Search in all files", "Ctrl+Shift+F", KeyCode::Char('f'), ALT, Scope::Any),
    cmd("Tree", "Ctrl+Shift+E", KeyCode::Char('e'), ALT, Scope::Any),
    cmd("Hide or show the box", "Ctrl+Shift+B", KeyCode::Char('b'), ALT, Scope::Any),
    cmd("Other file: the one before", "Ctrl+O", KeyCode::Char('o'), ALT, Scope::Any),
    cmd("Next tab", "]", KeyCode::PageDown, CTRL, Scope::Any),
    cmd("Previous tab", "[", KeyCode::PageUp, CTRL, Scope::Any),
    cmd("Close the tab", "Ctrl+W", KeyCode::Char('w'), CTRL, Scope::Any),
    cmd("Save", "Ctrl+S", KeyCode::Char('s'), CTRL, Scope::Any),
    cmd("Git graph: ggd", "Ctrl+Shift+G", KeyCode::Char('g'), ALT, Scope::Any),
    cmd("Shell in this folder", "Ctrl+Shift+T", KeyCode::Char('t'), ALT, Scope::Any),
    cmd("Quit", "Ctrl+Q", KeyCode::Char('q'), CTRL, Scope::Any),
];

pub struct Palette {
    pub text: String,
    pub cursor: usize,
    scope: Scope,
}

impl Palette {
    pub fn new(scope: Scope) -> Palette {
        Palette { text: String::new(), cursor: 0, scope }
    }

    /// The commands for where the palette was opened, narrowed to those
    /// whose name or key has every word typed.
    pub fn shown(&self) -> Vec<&'static Command> {
        let words: Vec<String> = self.text.split_whitespace().map(str::to_lowercase).collect();
        COMMANDS
            .iter()
            .filter(|c| c.scope == Scope::Any || c.scope == self.scope)
            .filter(|c| {
                let hay = format!("{} {}", c.name, c.key).to_lowercase();
                words.iter().all(|w| hay.contains(w))
            })
            .collect()
    }

    /// Keys for the palette. Some: the key of the command chosen.
    pub fn key(&mut self, k: KeyEvent) -> Option<KeyEvent> {
        let last = self.shown().len().saturating_sub(1);
        match k.code {
            KeyCode::Up => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Down => self.cursor = (self.cursor + 1).min(last),
            KeyCode::Backspace => {
                self.text.pop();
                self.cursor = 0;
            }
            KeyCode::Char(c) if !k.modifiers.intersects(CTRL | ALT) => {
                self.text.push(c);
                self.cursor = 0;
            }
            KeyCode::Enter => return self.shown().get(self.cursor).map(|c| KeyEvent::new(c.press.0, c.press.1)),
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_narrow_the_list_and_scope_decides_what_is_in_it() {
        let mut tree = Palette::new(Scope::Tree);
        assert!(tree.shown().iter().any(|c| c.name == "Delete"));
        assert!(!tree.shown().iter().any(|c| c.name.starts_with("Blame")));
        for c in "del".chars() {
            tree.key(KeyEvent::new(KeyCode::Char(c), NONE));
        }
        assert_eq!(tree.shown().iter().map(|c| c.name).collect::<Vec<_>>(), ["Delete"]);
        assert_eq!(tree.key(KeyEvent::new(KeyCode::Enter, NONE)).map(|k| k.code), Some(KeyCode::Delete));
        let file = Palette::new(Scope::File);
        assert!(file.shown().iter().any(|c| c.name.starts_with("Blame")));
    }
}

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

/// Grouped by topic, the topic in front of the name as VS Code writes it;
/// within a topic, what is used most comes first.
const COMMANDS: &[Command] = &[
    cmd("File: New file", "Ctrl+N", KeyCode::Char('n'), ALT, Scope::Any),
    cmd("File: Rename", "r", KeyCode::Char('r'), NONE, Scope::Tree),
    cmd("File: Delete", "Del", KeyCode::Delete, NONE, Scope::Tree),
    cmd("File: Save", "Ctrl+S", KeyCode::Char('s'), CTRL, Scope::Any),
    cmd("File: Type in this file", "Enter", KeyCode::Enter, NONE, Scope::File),
    cmd("File: Open in the editor program", "m", KeyCode::Char('m'), NONE, Scope::Tree),
    cmd("File: Open in the editor program", "m", KeyCode::Char('m'), NONE, Scope::File),
    cmd("Go: To a file by name", "Ctrl+P", KeyCode::Char('p'), CTRL.union(ALT), Scope::Any),
    cmd("Go: Search in all files", "Ctrl+Shift+F", KeyCode::Char('f'), ALT, Scope::Any),
    cmd("Go: Find in this file", "/", KeyCode::Char('/'), NONE, Scope::File),
    cmd("Go: Filter the tree by name", "/", KeyCode::Char('/'), NONE, Scope::Tree),
    cmd("Go: Other file, the one before", "Ctrl+O", KeyCode::Char('o'), ALT, Scope::Any),
    cmd("Go: Top of the file", "g", KeyCode::Char('g'), NONE, Scope::File),
    cmd("Go: Bottom of the file", "G", KeyCode::Char('G'), NONE, Scope::File),
    cmd("Go: Back to the tree", "Esc", KeyCode::Esc, NONE, Scope::File),
    cmd("Tabs: Keep as a tab", "t", KeyCode::Char('t'), NONE, Scope::Tree),
    cmd("Tabs: Keep as a tab", "t", KeyCode::Char('t'), NONE, Scope::File),
    cmd("Tabs: Next", "]", KeyCode::PageDown, CTRL, Scope::Any),
    cmd("Tabs: Previous", "[", KeyCode::PageUp, CTRL, Scope::Any),
    cmd("Tabs: Close", "Ctrl+W", KeyCode::Char('w'), CTRL, Scope::Any),
    cmd("View: Tree", "Ctrl+Shift+E", KeyCode::Char('e'), ALT, Scope::Any),
    cmd("View: Hide or show the box", "Ctrl+Shift+B", KeyCode::Char('b'), ALT, Scope::Any),
    cmd("View: File with the box open", "Tab", KeyCode::Tab, NONE, Scope::Tree),
    cmd("View: Blame, who changed each line", "B", KeyCode::Char('B'), NONE, Scope::File),
    cmd("View: Plain text, or table and Markdown drawn", "v", KeyCode::Char('v'), NONE, Scope::File),
    cmd("View: Table heading stays put, or scrolls", "T", KeyCode::Char('T'), NONE, Scope::File),
    cmd("View: Sideways, a column or a few characters", "→ ←", KeyCode::Right, NONE, Scope::File),
    cmd("View: Changed files only, or all", "c", KeyCode::Char('c'), NONE, Scope::Tree),
    cmd("View: Hidden files, show or not", ".", KeyCode::Char('.'), NONE, Scope::Tree),
    cmd("Tools: Git graph, ggd", "Ctrl+Shift+G", KeyCode::Char('g'), ALT, Scope::Any),
    cmd("Tools: Shell in this folder", "Ctrl+Shift+T", KeyCode::Char('t'), ALT, Scope::Any),
    cmd("Tools: Quit", "Ctrl+Q", KeyCode::Char('q'), CTRL, Scope::Any),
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
            // Letters are typed here, so moving is ↑ ↓, Tab and Shift+Tab,
            // or Ctrl with j k / n p.
            KeyCode::Up | KeyCode::BackTab => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Down | KeyCode::Tab => self.cursor = (self.cursor + 1).min(last),
            KeyCode::Char('k' | 'p') if k.modifiers == CTRL => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Char('j' | 'n') if k.modifiers == CTRL => self.cursor = (self.cursor + 1).min(last),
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
        assert!(tree.shown().iter().any(|c| c.name == "File: Delete"));
        assert!(!tree.shown().iter().any(|c| c.name.starts_with("View: Blame")));
        for c in "del".chars() {
            tree.key(KeyEvent::new(KeyCode::Char(c), NONE));
        }
        assert_eq!(tree.shown().iter().map(|c| c.name).collect::<Vec<_>>(), ["File: Delete"]);
        assert_eq!(tree.key(KeyEvent::new(KeyCode::Enter, NONE)).map(|k| k.code), Some(KeyCode::Delete));
        let mut all = Palette::new(Scope::Tree);
        all.key(KeyEvent::new(KeyCode::Tab, NONE));
        all.key(KeyEvent::new(KeyCode::Char('j'), CTRL));
        all.key(KeyEvent::new(KeyCode::BackTab, NONE));
        assert_eq!((all.cursor, all.text.as_str()), (1, ""), "Tab and Ctrl+J move, nothing is typed");
        let file = Palette::new(Scope::File);
        assert!(file.shown().iter().any(|c| c.name.starts_with("View: Blame")));
    }
}

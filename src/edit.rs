//! Editing a file in the file pane. ratatui-textarea holds the text, the
//! cursor, the selection and the undo history; csf draws it (ui.rs) and this
//! module is everything about the file: what may be edited, and saving it
//! without losing anything.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui_textarea::{CursorMove, TextArea};

use crate::clipboard;
use crate::highlight::{Colours, Doc};

const INDENT: &str = "    ";

pub struct Editor {
    path: PathBuf,
    area: TextArea<'static>,
    /// The text as last drawn, with its colours.
    pub doc: Doc,
    /// Text differs from the file.
    pub dirty: bool,
    /// The file's own line ending and last line, kept as they were.
    crlf: bool,
    final_newline: bool,
    /// The file's time when read or last saved: newer on disk means someone
    /// else wrote it.
    modified: Option<SystemTime>,
    /// First column drawn; follows the cursor on long lines.
    pub hscroll: usize,
}

pub enum Saved {
    Done,
    /// The file changed on disk since it was read; nothing was written.
    ChangedOnDisk,
}

impl Editor {
    /// Read `path` for editing, or say why not. What csf could not write
    /// back exactly as it was is not edited here.
    pub fn open(path: &Path, colours: &Colours) -> Result<Editor, String> {
        let bytes = fs::read(path).map_err(|e| e.to_string())?;
        let text = String::from_utf8(bytes).map_err(|_| "not UTF-8 text".to_string())?;
        if text.contains('\t') {
            return Err("has tab characters".into());
        }
        let doc = Doc::load(path, colours);
        if let Some(note) = &doc.note {
            return Err(note.clone());
        }
        if doc.lines.len() > u16::MAX as usize {
            return Err("too many lines".into());
        }
        let mut area = TextArea::new(if doc.lines.is_empty() { vec![String::new()] } else { doc.lines.clone() });
        area.set_max_histories(1000);
        Ok(Editor {
            path: path.to_path_buf(),
            area,
            doc,
            dirty: false,
            crlf: text.contains("\r\n"),
            final_newline: text.ends_with('\n') || text.is_empty(),
            modified: modified(path),
            hscroll: 0,
        })
    }

    /// Row and column of the cursor, in characters.
    pub fn cursor(&self) -> (usize, usize) {
        let c = self.area.cursor();
        (c.0, c.1)
    }

    /// The selection as (row, col) to (row, col), start first.
    pub fn selection(&self) -> Option<((usize, usize), (usize, usize))> {
        self.area.selection_range()
    }

    pub fn go_to(&mut self, row: usize, col: usize) {
        self.area.cancel_selection();
        self.area.move_cursor(CursorMove::Jump(row.min(u16::MAX as usize) as u16, col.min(u16::MAX as usize) as u16));
    }

    pub fn insert(&mut self, text: &str) {
        self.area.insert_str(text.replace("\r\n", "\n").replace('\t', INDENT));
        self.changed();
    }

    /// The text may have changed: take it for drawing, mark it unsaved.
    fn changed(&mut self) {
        if self.doc.lines.as_slice() != self.area.lines() {
            self.doc.sync(self.area.lines());
            self.dirty = true;
        }
    }

    /// A key while typing. False: not an editing key, the caller's to use.
    pub fn key(&mut self, k: KeyEvent, page: usize) -> bool {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let shift = k.modifiers.contains(KeyModifiers::SHIFT);
        if k.modifiers.contains(KeyModifiers::ALT) {
            return false;
        }
        let motion = match k.code {
            KeyCode::Left if ctrl => Some(CursorMove::WordBack),
            KeyCode::Right if ctrl => Some(CursorMove::WordForward),
            KeyCode::Home if ctrl => Some(CursorMove::Top),
            KeyCode::End if ctrl => Some(CursorMove::Bottom),
            KeyCode::Left => Some(CursorMove::Back),
            KeyCode::Right => Some(CursorMove::Forward),
            KeyCode::Up => Some(CursorMove::Up),
            KeyCode::Down => Some(CursorMove::Down),
            KeyCode::Home => Some(CursorMove::Head),
            KeyCode::End => Some(CursorMove::End),
            KeyCode::PageUp | KeyCode::PageDown if !ctrl => {
                let (row, col) = self.cursor();
                let to = if k.code == KeyCode::PageUp { row.saturating_sub(page) } else { row + page };
                let to = to.min(self.area.lines().len().saturating_sub(1));
                Some(CursorMove::Jump(to as u16, col as u16))
            }
            _ => None,
        };
        if let Some(m) = motion {
            // Shift stretches the selection, a plain move drops it.
            match (shift, self.area.is_selecting()) {
                (true, false) => self.area.start_selection(),
                (false, true) => self.area.cancel_selection(),
                _ => {}
            }
            self.area.move_cursor(m);
            return true;
        }
        match k.code {
            KeyCode::Char('z') if ctrl => drop(self.area.undo()),
            KeyCode::Char('y') if ctrl => drop(self.area.redo()),
            KeyCode::Char('a') if ctrl => self.area.select_all(),
            KeyCode::Char('c') if ctrl => {
                self.area.copy();
                let _ = clipboard::copy(&self.area.yank_text());
            }
            KeyCode::Char('x') if ctrl => {
                if self.area.cut() {
                    let _ = clipboard::copy(&self.area.yank_text());
                }
            }
            KeyCode::Char('v') if ctrl => {
                if let Some(text) = clipboard::paste() {
                    self.insert(&text);
                }
            }
            // Ctrl+Backspace arrives as itself or as Ctrl+H, by terminal.
            // (Ctrl+W is not a word delete here: it closes the tab.)
            KeyCode::Char('h') if ctrl => drop(self.area.delete_word()),
            KeyCode::Backspace if ctrl => drop(self.area.delete_word()),
            KeyCode::Delete if ctrl => drop(self.area.delete_next_word()),
            KeyCode::Backspace => drop(self.area.delete_char()),
            KeyCode::Delete => drop(self.area.delete_next_char()),
            KeyCode::Enter => {
                // the new line starts where this one does
                let (row, col) = self.cursor();
                let line = &self.area.lines()[row];
                let indent: String = line.chars().take(col).take_while(|c| *c == ' ').collect();
                self.area.insert_newline();
                self.area.insert_str(indent);
            }
            KeyCode::Tab => drop(self.area.insert_str(INDENT)),
            KeyCode::Char(c) if !ctrl => self.area.insert_char(c),
            _ => return false,
        }
        self.changed();
        true
    }

    /// Write the text to the file: to a temporary file beside it first, then
    /// renamed over it, so a crash leaves the old file or the new one.
    /// `overwrite` writes even if the file changed on disk meanwhile.
    pub fn save(&mut self, overwrite: bool) -> Result<Saved, String> {
        if !overwrite && modified(&self.path) != self.modified {
            return Ok(Saved::ChangedOnDisk);
        }
        let eol = if self.crlf { "\r\n" } else { "\n" };
        let mut text = self.area.lines().join(eol);
        if self.final_newline && !text.is_empty() {
            text.push_str(eol);
        }
        // through a symlink, to the file it points at
        let target = fs::canonicalize(&self.path).unwrap_or_else(|_| self.path.clone());
        let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let temp = target.with_file_name(format!(".{name}.csf-{}", std::process::id()));
        let write = || -> std::io::Result<()> {
            let mut file = fs::File::create(&temp)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            if let Ok(meta) = fs::metadata(&target) {
                fs::set_permissions(&temp, meta.permissions())?;
            }
            fs::rename(&temp, &target)
        };
        if let Err(e) = write() {
            let _ = fs::remove_file(&temp);
            return Err(e.to_string());
        }
        self.modified = modified(&self.path);
        self.dirty = false;
        Ok(Saved::Done)
    }

    /// Did the file change on disk since it was read or saved?
    pub fn stale(&self) -> bool {
        modified(&self.path) != self.modified
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }
    fn ctrl(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
    }
    fn open(text: &[u8]) -> (tempfile::TempDir, PathBuf, Result<Editor, String>) {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.py");
        fs::write(&p, text).unwrap();
        let e = Editor::open(&p, &Colours::new());
        (d, p, e)
    }

    #[test]
    fn type_undo_and_save_keep_the_file_as_it_was_elsewhere() {
        let (_d, p, e) = open(b"def f():\r\n    return 1\r\n");
        let mut e = e.unwrap();
        e.go_to(1, 12);
        for c in "0".chars() {
            e.key(key(KeyCode::Char(c)), 10);
        }
        e.key(key(KeyCode::Enter), 10);
        e.key(key(KeyCode::Char('x')), 10);
        assert!(e.dirty);
        assert_eq!(e.doc.lines, ["def f():", "    return 10", "    x"], "new line keeps the indent");
        e.key(ctrl('z'), 10);
        e.key(ctrl('z'), 10);
        e.key(ctrl('z'), 10);
        assert_eq!(e.doc.lines, ["def f():", "    return 10"]);
        assert!(matches!(e.save(false), Ok(Saved::Done)));
        assert!(!e.dirty);
        assert_eq!(fs::read(&p).unwrap(), b"def f():\r\n    return 10\r\n", "CRLF and last newline kept");
        assert_eq!(fs::read_dir(p.parent().unwrap()).unwrap().count(), 1, "no temporary file left");
    }

    #[test]
    fn shift_selects_and_typing_replaces_the_selection() {
        let (_d, _p, e) = open(b"one two\n");
        let mut e = e.unwrap();
        e.key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT | KeyModifiers::CONTROL), 10);
        assert_eq!(e.selection(), Some(((0, 0), (0, 4))));
        e.key(key(KeyCode::Char('1')), 10);
        assert_eq!(e.doc.lines, ["1two"]);
        e.key(key(KeyCode::Tab), 10);
        assert_eq!(e.doc.lines, ["1    two"]);
        assert!(!e.key(KeyEvent::new(KeyCode::Char('1'), KeyModifiers::ALT), 10), "Alt keys are not typing");
    }

    #[test]
    fn a_file_changed_on_disk_is_not_overwritten_unasked() {
        let (_d, p, e) = open(b"a\n");
        let mut e = e.unwrap();
        e.key(key(KeyCode::Char('b')), 10);
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(&p, "someone else\n").unwrap();
        assert!(e.stale());
        assert!(matches!(e.save(false), Ok(Saved::ChangedOnDisk)));
        assert_eq!(fs::read_to_string(&p).unwrap(), "someone else\n");
        assert!(matches!(e.save(true), Ok(Saved::Done)));
        assert_eq!(fs::read_to_string(&p).unwrap(), "ba\n");
    }

    #[test]
    fn what_cannot_be_written_back_exactly_is_refused() {
        assert_eq!(open(b"a\tb\n").2.err().as_deref(), Some("has tab characters"));
        assert_eq!(open(b"\xff\xfe").2.err().as_deref(), Some("not UTF-8 text"));
        let (_d, p, e) = open(b"no newline at end");
        let mut e = e.unwrap();
        e.key(key(KeyCode::Char('x')), 10);
        e.save(false).unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "xno newline at end");
    }
}

//! State and keys. The UI reads this and writes back the screen areas and
//! scroll offsets it used, so the mouse and scrolling know where things are.

use std::path::{Path, PathBuf};

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Position, Rect};

use crate::editor::Target;
use crate::highlight::{Colours, Doc};
use crate::search::{FileHits, Msg, Query, Searcher};
use crate::tree::Tree;

/// Files kept read and coloured for the preview.
const CACHE: usize = 16;

pub enum Action {
    None,
    Quit,
    Open(Target),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mode {
    Browse,
    Search,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Row {
    File(usize),
    Hit(usize, usize),
}

pub struct App {
    pub root: PathBuf,
    pub mode: Mode,
    /// The left pane (tree or search); Ctrl+B hides it for a full-width file.
    pub sidebar: bool,
    pub tree: Tree,
    pub tree_cursor: usize,
    pub tree_offset: usize,

    pub query: Query,
    pub results: Vec<FileHits>,
    pub rows: Vec<Row>,
    pub hit_count: usize,
    /// Always on a hit row when there are hits.
    pub res_cursor: usize,
    pub res_offset: usize,
    pub searching: bool,
    pub truncated: bool,
    pub search_error: Option<String>,
    searcher: Searcher,
    generation: u64,

    pub colours: Colours,
    cache: Vec<(PathBuf, Doc)>,
    pub preview_scroll: usize,
    /// What the preview showed last; a new selection resets its scroll.
    pub preview_key: Option<(PathBuf, Option<usize>)>,

    /// Set by the UI on every draw.
    pub list_area: Rect,
    pub list_top: u16,
    pub preview_area: Rect,
    pub preview_height: usize,

    pub message: Option<String>,
}

impl App {
    pub fn new(root: PathBuf, dark: bool) -> Self {
        App {
            tree: Tree::new(root.clone(), false),
            root,
            mode: Mode::Browse,
            sidebar: true,
            tree_cursor: 0,
            tree_offset: 0,
            query: Query::default(),
            results: vec![],
            rows: vec![],
            hit_count: 0,
            res_cursor: 0,
            res_offset: 0,
            searching: false,
            truncated: false,
            search_error: None,
            searcher: Searcher::new(),
            generation: 0,
            colours: Colours::new(dark),
            cache: vec![],
            preview_scroll: 0,
            preview_key: None,
            list_area: Rect::default(),
            list_top: 0,
            preview_area: Rect::default(),
            preview_height: 0,
            message: None,
        }
    }

    // ---- search ------------------------------------------------------

    pub fn start_search(&mut self, text: Option<String>) {
        self.mode = Mode::Search;
        if let Some(t) = text {
            self.query.text = t;
        }
        self.rerun();
    }

    fn rerun(&mut self) {
        self.generation += 1;
        self.results.clear();
        self.rows.clear();
        self.hit_count = 0;
        self.res_cursor = 0;
        self.res_offset = 0;
        self.truncated = false;
        self.search_error = None;
        self.searching = !self.query.text.is_empty();
        self.searcher.start(self.generation, &self.root, &self.query, self.tree.hidden);
    }

    /// Take in whatever the search thread has found so far.
    pub fn poll(&mut self) {
        while let Ok(msg) = self.searcher.rx.try_recv() {
            match msg {
                Msg::File(g, f) if g == self.generation => {
                    let i = self.results.len();
                    self.rows.push(Row::File(i));
                    self.rows.extend((0..f.hits.len()).map(|h| Row::Hit(i, h)));
                    self.hit_count += f.hits.len();
                    self.results.push(f);
                    if !matches!(self.rows.get(self.res_cursor), Some(Row::Hit(..))) {
                        self.res_cursor = 1;
                    }
                }
                Msg::Done(g, truncated) if g == self.generation => {
                    self.searching = false;
                    self.truncated = truncated;
                }
                Msg::Error(g, e) if g == self.generation => {
                    self.searching = false;
                    self.search_error = Some(e);
                }
                _ => {}
            }
        }
    }

    // ---- what is selected --------------------------------------------

    /// The selected file or folder, and the hit's line in search mode.
    pub fn selected(&self) -> Option<(PathBuf, Option<usize>)> {
        match self.mode {
            Mode::Browse => self.tree.entries.get(self.tree_cursor).map(|e| (e.path.clone(), None)),
            Mode::Search => match self.rows.get(self.res_cursor) {
                Some(&Row::Hit(f, h)) => Some((self.results[f].path.clone(), Some(self.results[f].hits[h].line))),
                _ => None,
            },
        }
    }

    pub fn rel<'a>(&self, path: &'a Path) -> std::borrow::Cow<'a, str> {
        path.strip_prefix(&self.root).unwrap_or(path).to_string_lossy()
    }

    /// The file for the preview, read and coloured down to `upto`.
    pub fn doc(&mut self, path: &Path, upto: usize) -> &Doc {
        let App { cache, colours, .. } = self;
        let i = match cache.iter().position(|(p, _)| p == path) {
            Some(i) => i,
            None => {
                if cache.len() >= CACHE {
                    cache.remove(0);
                }
                cache.push((path.to_path_buf(), Doc::load(path, colours)));
                cache.len() - 1
            }
        };
        cache[i].1.colour_upto(upto, colours);
        &cache[i].1
    }

    /// Called by the UI before drawing the preview: a new selection starts
    /// at its top, or with its hit a third of the way down.
    pub fn sync_preview(&mut self) {
        let key = self.selected();
        if key != self.preview_key {
            self.preview_scroll = match key.as_ref().and_then(|k| k.1) {
                Some(line) => line.saturating_sub(1).saturating_sub(self.preview_height / 3),
                None => 0,
            };
            self.preview_key = key;
        }
    }

    // ---- keys ----------------------------------------------------------

    pub fn key(&mut self, k: KeyEvent) -> Action {
        self.message = None;
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let alt = k.modifiers.contains(KeyModifiers::ALT);
        if ctrl && matches!(k.code, KeyCode::Char('c')) {
            return Action::Quit;
        }
        // Ctrl+Shift+B hides or shows the left pane; Ctrl+Shift+E shows the
        // tree, Ctrl+Shift+F the search, in that pane. Terminals send these
        // like Ctrl+B/E/F, and tmux keeps Ctrl+B, so Alt+B and Alt+E work
        // too (the README has the Alacritty lines that send them).
        if (ctrl || alt) && matches!(k.code, KeyCode::Char('b' | 'B')) {
            self.sidebar = !self.sidebar;
            return Action::None;
        }
        if (ctrl || alt) && matches!(k.code, KeyCode::Char('e' | 'E')) {
            if self.mode == Mode::Search {
                self.leave_search();
            }
            self.sidebar = true;
            return Action::None;
        }
        if ctrl && matches!(k.code, KeyCode::Char('f' | 'F')) {
            self.sidebar = true;
            self.start_search(None);
            return Action::None;
        }
        // Preview scrolling works the same in both modes.
        let page = self.preview_height.saturating_sub(2).max(1);
        match k.code {
            KeyCode::PageDown => return self.scroll_preview(page as isize),
            KeyCode::PageUp => return self.scroll_preview(-(page as isize)),
            _ => {}
        }
        match self.mode {
            Mode::Browse => self.browse_key(k, ctrl),
            Mode::Search => self.search_key(k, ctrl, alt),
        }
    }

    fn browse_key(&mut self, k: KeyEvent, ctrl: bool) -> Action {
        let n = self.tree.entries.len();
        // With the pane hidden, the arrows move through the file instead.
        if !self.sidebar {
            match k.code {
                KeyCode::Up | KeyCode::Char('k') => return self.scroll_preview(-1),
                KeyCode::Down | KeyCode::Char('j') => return self.scroll_preview(1),
                KeyCode::Left | KeyCode::Right | KeyCode::Char('h' | 'l' | '.' | '/') => return Action::None,
                _ => {}
            }
        }
        match k.code {
            KeyCode::Char('q') => return Action::Quit,
            KeyCode::Char('/') => self.start_search(None),
            KeyCode::Up | KeyCode::Char('k') => self.tree_cursor = self.tree_cursor.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => self.tree_cursor = (self.tree_cursor + 1).min(n.saturating_sub(1)),
            KeyCode::Home | KeyCode::Char('g') => self.tree_cursor = 0,
            KeyCode::End | KeyCode::Char('G') => self.tree_cursor = n.saturating_sub(1),
            KeyCode::Char('K') => return self.scroll_preview(-5),
            KeyCode::Char('J') => return self.scroll_preview(5),
            KeyCode::Char('d') if ctrl => return self.scroll_preview(self.preview_height as isize / 2),
            KeyCode::Char('u') if ctrl => return self.scroll_preview(-(self.preview_height as isize) / 2),
            KeyCode::Right | KeyCode::Char('l') => {
                let i = self.tree_cursor;
                if !self.tree.expand(i) && self.tree.entries.get(i).is_some_and(|e| e.dir && e.expanded) {
                    self.tree_cursor = (i + 1).min(self.tree.entries.len() - 1);
                }
            }
            KeyCode::Left | KeyCode::Char('h') => {
                let i = self.tree_cursor;
                if !self.tree.collapse(i) {
                    if let Some(p) = self.tree.parent(i) {
                        self.tree_cursor = p;
                    }
                }
            }
            KeyCode::Enter => {
                let i = self.tree_cursor;
                match self.tree.entries.get(i) {
                    Some(e) if e.dir => {
                        if !self.tree.expand(i) {
                            self.tree.collapse(i);
                        }
                    }
                    Some(e) => {
                        return Action::Open(Target { path: e.path.clone(), line: self.preview_scroll + 1, pattern: None });
                    }
                    None => {}
                }
            }
            KeyCode::Char('.') => {
                let at = self.tree.entries.get(self.tree_cursor).map(|e| e.path.clone());
                self.tree.toggle_hidden();
                self.tree_cursor = at.and_then(|p| self.tree.index_of(&p)).unwrap_or(0);
            }
            _ => {}
        }
        Action::None
    }

    fn search_key(&mut self, k: KeyEvent, ctrl: bool, alt: bool) -> Action {
        // With the pane hidden the search box is out of sight: no typing
        // into it, but the arrows still walk the hits.
        if !self.sidebar && matches!(k.code, KeyCode::Char(_) | KeyCode::Backspace) {
            return Action::None;
        }
        match k.code {
            KeyCode::Esc => {
                self.leave_search();
                self.sidebar = true;
            }
            KeyCode::Enter => {
                if let Some((path, Some(line))) = self.selected() {
                    let pattern = Some(self.query.pattern());
                    return Action::Open(Target { path, line, pattern });
                }
            }
            KeyCode::Up => self.move_hit(-1),
            KeyCode::Down => self.move_hit(1),
            KeyCode::Char('p') if ctrl => self.move_hit(-1),
            KeyCode::Char('n') if ctrl => self.move_hit(1),
            KeyCode::Tab => self.move_file(1),
            KeyCode::BackTab => self.move_file(-1),
            KeyCode::Char('c' | 'C') if alt => self.toggle(|q| q.case = !q.case),
            KeyCode::Char('w' | 'W') if alt => self.toggle(|q| q.word = !q.word),
            KeyCode::Char('r' | 'R') if alt => self.toggle(|q| q.regex = !q.regex),
            KeyCode::Char('u') if ctrl => self.edit(|t| t.clear()),
            KeyCode::Char('w') if ctrl => self.edit(|t| {
                let keep = t.trim_end().rfind(' ').map_or(0, |i| i + 1);
                t.truncate(keep);
            }),
            KeyCode::Backspace => self.edit(|t| {
                t.pop();
            }),
            KeyCode::Char(c) if !ctrl && !alt => self.edit(|t| t.push(c)),
            _ => {}
        }
        Action::None
    }

    fn edit(&mut self, f: impl FnOnce(&mut String)) {
        let before = self.query.text.clone();
        f(&mut self.query.text);
        if self.query.text != before {
            self.rerun();
        }
    }

    fn toggle(&mut self, f: impl FnOnce(&mut Query)) {
        f(&mut self.query);
        self.rerun();
    }

    /// Back to the tree, on the file of the hit that was selected.
    fn leave_search(&mut self) {
        let at = self.selected();
        self.mode = Mode::Browse;
        if let Some((path, _)) = at {
            if let Some(i) = self.tree.reveal(&path) {
                self.tree_cursor = i;
                // Keep the preview where the hit was.
                self.preview_key = Some((path, None));
            }
        }
    }

    fn move_hit(&mut self, by: isize) {
        let mut i = self.res_cursor as isize;
        loop {
            i += by;
            if i < 0 || i as usize >= self.rows.len() {
                return;
            }
            if matches!(self.rows[i as usize], Row::Hit(..)) {
                self.res_cursor = i as usize;
                return;
            }
        }
    }

    fn move_file(&mut self, by: isize) {
        let Some(&Row::Hit(f, _)) = self.rows.get(self.res_cursor) else { return };
        let target = f as isize + by;
        if target < 0 || target as usize >= self.results.len() {
            return;
        }
        if let Some(i) = self.rows.iter().position(|r| *r == Row::Hit(target as usize, 0)) {
            self.res_cursor = i;
        }
    }

    fn scroll_preview(&mut self, by: isize) -> Action {
        self.preview_scroll = self.preview_scroll.saturating_add_signed(by);
        Action::None
    }

    // ---- mouse ---------------------------------------------------------

    pub fn mouse(&mut self, m: MouseEvent) -> Action {
        let at = Position { x: m.column, y: m.row };
        let in_preview = self.preview_area.contains(at);
        let in_list = self.list_area.contains(at);
        match m.kind {
            MouseEventKind::ScrollDown if in_preview => return self.scroll_preview(3),
            MouseEventKind::ScrollUp if in_preview => return self.scroll_preview(-3),
            MouseEventKind::ScrollDown if in_list => self.scroll_list(3),
            MouseEventKind::ScrollUp if in_list => self.scroll_list(-3),
            MouseEventKind::Down(MouseButton::Left) if in_list && m.row >= self.list_top => {
                let row = (m.row - self.list_top) as usize;
                match self.mode {
                    Mode::Browse => {
                        let i = self.tree_offset + row;
                        if i < self.tree.entries.len() {
                            self.tree_cursor = i;
                        }
                    }
                    Mode::Search => {
                        let i = self.res_offset + row;
                        if matches!(self.rows.get(i), Some(Row::Hit(..))) {
                            self.res_cursor = i;
                        }
                    }
                }
            }
            _ => {}
        }
        Action::None
    }

    fn scroll_list(&mut self, by: isize) {
        match self.mode {
            Mode::Browse => {
                let last = self.tree.entries.len().saturating_sub(1);
                self.tree_cursor = self.tree_cursor.saturating_add_signed(by).min(last);
            }
            Mode::Search => {
                for _ in 0..by.unsigned_abs() {
                    self.move_hit(by.signum());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn settle(app: &mut App) {
        let start = Instant::now();
        while app.searching && start.elapsed() < Duration::from_secs(5) {
            app.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        app.poll();
    }

    #[test]
    fn search_walks_hits_and_esc_reveals_the_file() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("m")).unwrap();
        std::fs::write(d.path().join("a.sql"), "orders\nnope\norders\n").unwrap();
        std::fs::write(d.path().join("m/b.sql"), "x orders\n").unwrap();
        let mut app = App::new(d.path().to_path_buf(), true);
        app.start_search(Some("orders".into()));
        settle(&mut app);
        assert_eq!(app.hit_count, 3);
        assert_eq!(app.rows.len(), 5);
        assert_eq!(app.selected().unwrap().1, Some(1));
        app.key(key(KeyCode::Down));
        assert_eq!(app.selected().unwrap().1, Some(3));
        app.key(key(KeyCode::Down)); // skips the file heading
        assert!(app.selected().unwrap().0.ends_with("m/b.sql"));
        app.key(key(KeyCode::BackTab));
        assert!(app.selected().unwrap().0.ends_with("a.sql"));
        app.key(key(KeyCode::Tab));
        app.key(key(KeyCode::Esc));
        assert_eq!(app.mode, Mode::Browse);
        assert!(app.selected().unwrap().0.ends_with("m/b.sql"));
    }

    #[test]
    fn typing_reruns_and_enter_opens_at_the_hit() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("a.py"), "x\ny = enrich(df)\n").unwrap();
        let mut app = App::new(d.path().to_path_buf(), true);
        app.start_search(None);
        for c in "enr".chars() {
            app.key(key(KeyCode::Char(c)));
        }
        settle(&mut app);
        match app.key(key(KeyCode::Enter)) {
            Action::Open(t) => {
                assert_eq!(t.line, 2);
                assert_eq!(t.pattern.as_deref(), Some("(?i)enr"));
            }
            _ => panic!("expected Open"),
        }
    }

    fn ctrl(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
    }

    #[test]
    fn ctrl_b_hides_the_pane_and_arrows_scroll_the_file() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("a.sql"), "1\n2\n3\n").unwrap();
        std::fs::write(d.path().join("b.sql"), "x\n").unwrap();
        let mut app = App::new(d.path().to_path_buf(), true);
        app.key(ctrl('b'));
        assert!(!app.sidebar);
        app.key(key(KeyCode::Down));
        assert_eq!(app.tree_cursor, 0, "the tree stays put");
        assert_eq!(app.preview_scroll, 1, "the file scrolls");
        app.key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::ALT));
        assert!(app.sidebar, "Alt+B works too, for tmux");
    }

    #[test]
    fn ctrl_e_and_ctrl_f_swap_the_pane() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("m")).unwrap();
        std::fs::write(d.path().join("m/b.sql"), "orders\n").unwrap();
        let mut app = App::new(d.path().to_path_buf(), true);
        app.key(ctrl('b'));
        app.key(ctrl('f'));
        assert!(app.sidebar && app.mode == Mode::Search);
        for c in "orders".chars() {
            app.key(key(KeyCode::Char(c)));
        }
        settle(&mut app);
        app.key(ctrl('e'));
        assert_eq!(app.mode, Mode::Browse);
        assert!(app.selected().unwrap().0.ends_with("m/b.sql"), "tree opens at the hit's file");
    }

    #[test]
    fn browse_right_opens_left_closes_and_goes_up() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("m")).unwrap();
        std::fs::write(d.path().join("m/b.sql"), "x").unwrap();
        let mut app = App::new(d.path().to_path_buf(), true);
        app.key(key(KeyCode::Right));
        assert_eq!(app.tree.entries.len(), 2);
        app.key(key(KeyCode::Right));
        assert_eq!(app.tree_cursor, 1);
        app.key(key(KeyCode::Left));
        assert_eq!(app.tree_cursor, 0);
        app.key(key(KeyCode::Left));
        assert_eq!(app.tree.entries.len(), 1);
    }
}

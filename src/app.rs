//! State and keys. The UI reads this and writes back the screen areas and
//! scroll offsets it used, so the mouse and scrolling know where things are.

use std::path::{Path, PathBuf};

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Position, Rect};

use crate::changes::Changes;
use crate::edit::{Editor, Saved};
use crate::editor::Target;
use crate::highlight::{Colours, Doc};
use crate::find::Find;
use crate::palette::{Palette, Scope};
use crate::search::{FileHits, Msg, Query, Searcher};
use crate::tree::Tree;

/// Files kept read and coloured for the preview.
const CACHE: usize = 16;

pub enum Action {
    None,
    Quit,
    Open(Target),
    /// Open ggd (gitgraphd) on this folder.
    Git,
    /// A shell in this folder; csf waits underneath.
    Shell,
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

/// A file kept open in the file pane, with its place in it.
pub struct Tab {
    pub path: PathBuf,
    scroll: usize,
    line: Option<usize>,
    /// The text while it is being edited here, with its undo history.
    pub editor: Option<Editor>,
}

impl Tab {
    pub fn dirty(&self) -> bool {
        self.editor.as_ref().is_some_and(|e| e.dirty)
    }
}

/// Asked once, done when the same key comes again.
#[derive(Clone, Copy, PartialEq)]
enum Pending {
    Quit,
    Close,
    Overwrite,
    Delete,
}

/// A name being asked for on the bottom line: a new one for this file or
/// folder, or that of a new file in this folder.
pub enum Ask {
    Rename(PathBuf),
    New(PathBuf),
}

/// Where the box of the tree, and of the search, floats over the file:
/// `CSF_SIDE=right`, `left` or `bottom`. Right unless told otherwise: lines of code seldom reach there.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Right,
    Left,
    Bottom,
}

impl Side {
    fn from_env() -> Side {
        match std::env::var("CSF_SIDE").as_deref() {
            Ok("left") => Side::Left,
            Ok("bottom") => Side::Bottom,
            _ => Side::Right,
        }
    }
}

pub struct App {
    pub root: PathBuf,
    pub mode: Mode,
    /// Files kept open. The file pane shows `tabs[active]`, or with no
    /// active tab the preview: whatever the tree or the search is on.
    pub tabs: Vec<Tab>,
    pub active: Option<usize>,
    /// Keys type into the active tab's file.
    pub editing: bool,
    pending: Option<Pending>,
    pub prompt: Option<(Ask, String)>,
    /// The command palette, while it is open over everything.
    pub palette: Option<Palette>,
    /// The opening screen, until the first key or click.
    pub splash: bool,
    /// `v`: show a CSV or Markdown file as its plain text, not drawn.
    pub plain: bool,
    /// Sideways in the file being read: columns of a table, else eight
    /// characters a step; back to none for another file.
    pub shift: usize,
    pub shift_for: Option<PathBuf>,
    /// `T`: a table's heading stays at the top while its rows scroll.
    pub pin_head: bool,
    /// How many lines the file on screen has, and whether it is shown as
    /// a table: for the bottom line, set as the file is drawn.
    pub total: (usize, bool),
    /// The picture on screen, drawn once for the room it has.
    /// The find map on screen: its rows, and the lines each stands for.
    pub map: Option<(Rect, usize)>,
    pub picture: Option<(PathBuf, (u16, u16), Result<((u32, u32), Vec<ratatui::text::Line<'static>>), String>)>,
    /// `B`: who changed each line last, beside the file while reading it;
    /// kept for the file it was asked for.
    pub blame_on: bool,
    /// The picked line's commit, for the bottom line; set as it is drawn.
    pub blame_note: Option<String>,
    blame: Option<(PathBuf, Option<Vec<crate::blame::Line>>)>,
    /// The left pane (tree or search); Ctrl+B hides it for a full-width file.
    pub sidebar: bool,
    /// It stepped aside for the file the keyboard is in, which has the
    /// full width; it is back when the keyboard leaves the file.
    hid_for_file: bool,
    /// The file the keyboard is in, or was in last, and the one before it,
    /// each with its line: Ctrl+O goes between them.
    trail: [Option<(PathBuf, usize)>; 2],
    /// Its width in percent, for the search and once set by hand
    /// (Alt+Left/Right or dragging the divider); the tree fits its names.
    pub sidebar_pct: u16,
    pub sidebar_fixed: bool,
    pub tree_side: Side,
    dragging: bool,
    /// The last click in the list: when, and on which screen row. A second
    /// one on the same row soon after is Enter.
    clicked: Option<(std::time::Instant, u16)>,
    pub tree: Tree,
    pub tree_cursor: usize,
    pub tree_offset: usize,
    /// Ctrl+F: looking for text in the file on screen.
    pub find: Find,
    /// Narrows the tree to the files it lets through; empty shows them all.
    pub tree_filter: String,
    /// The filter field has the keyboard (Shift+Tab from the tree).
    pub filtering: bool,

    pub query: Query,
    /// The search box has the keyboard: letters edit it. Moving into the
    /// results takes it away, so letters navigate; Ctrl+Shift+F gives it back.
    pub typing: bool,
    /// Typing goes to the files field, not the search text (Tab switches).
    pub in_files: bool,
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
    /// What git says has changed, as it arrives; with `changed_only` the
    /// tree shows nothing else.
    pub changes: Changes,
    pub changed_dirs: std::collections::HashSet<PathBuf>,
    changes_rx: std::sync::mpsc::Receiver<Changes>,
    pub changed_only: bool,
    generation: u64,

    pub colours: Colours,
    cache: Vec<(PathBuf, Doc)>,
    pub preview_scroll: usize,
    /// A line picked in the preview (0-based): Enter opens the editor there.
    pub line_cursor: Option<usize>,
    /// The last move was the cursor's (scroll follows it), not a scroll
    /// (the cursor stays in view).
    pub follow_cursor: bool,
    /// What the preview showed last; a new selection resets its scroll.
    pub preview_key: Option<(PathBuf, Option<usize>)>,

    /// Set by the UI on every draw.
    pub list_area: Rect,
    pub list_top: u16,
    pub preview_area: Rect,
    pub preview_height: usize,
    pub preview_top: u16,
    pub main_area: Rect,
    pub divider_x: Option<u16>,
    /// The row of the tabs and each tab's columns, for the mouse.
    pub tab_row: u16,
    pub tab_spots: Vec<std::ops::Range<u16>>,

    /// Where the file's text starts on screen, for the mouse (set by the UI).
    pub text_x: u16,

    /// Something went wrong, in red; or just worth saying.
    pub message: Option<String>,
    pub notice: Option<String>,
}

impl App {
    pub fn new(root: PathBuf) -> Self {
        let changes_rx = crate::changes::watch(root.clone());
        App {
            tree: Tree::new(root.clone(), false),
            root,
            mode: Mode::Browse,
            tabs: vec![],
            active: None,
            editing: false,
            pending: None,
            prompt: None,
            palette: None,
            splash: true,
            plain: false,
            shift: 0,
            shift_for: None,
            pin_head: true,
            total: (0, false),
            picture: None,
            map: None,
            blame_on: false,
            blame_note: None,
            blame: None,
            notice: None,
            text_x: 0,
            sidebar: true,
            hid_for_file: false,
            trail: [None, None],
            sidebar_pct: 30,
            sidebar_fixed: false,
            tree_side: Side::from_env(),
            dragging: false,
            clicked: None,
            tree_cursor: 0,
            tree_offset: 0,
            find: Find::default(),
            tree_filter: String::new(),
            filtering: false,
            query: Query::default(),
            typing: false,
            in_files: false,
            results: vec![],
            rows: vec![],
            hit_count: 0,
            res_cursor: 0,
            res_offset: 0,
            searching: false,
            truncated: false,
            search_error: None,
            searcher: Searcher::new(),
            changes: Changes::new(),
            changed_dirs: Default::default(),
            changes_rx,
            changed_only: false,
            generation: 0,
            colours: Colours::new(),
            cache: vec![],
            preview_scroll: 0,
            line_cursor: None,
            follow_cursor: false,
            preview_key: None,
            list_area: Rect::default(),
            list_top: 0,
            preview_area: Rect::default(),
            preview_height: 0,
            preview_top: 0,
            main_area: Rect::default(),
            divider_x: None,
            tab_row: 0,
            tab_spots: vec![],
            message: None,
        }
    }

    // ---- search ------------------------------------------------------

    pub fn start_search(&mut self, text: Option<String>) {
        self.mode = Mode::Search;
        self.typing = true;
        self.in_files = false;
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
    /// Take what git has to say: the tree marks it, and files that were
    /// written are read again.
    fn poll_changes(&mut self) {
        let Some(changes) = self.changes_rx.try_iter().last() else { return };
        self.changes = changes;
        self.changed_dirs = self
            .changes
            .keys()
            .flat_map(|p| p.ancestors().skip(1).take_while(|a| a.starts_with(&self.root)))
            .map(Path::to_path_buf)
            .collect();
        self.forget_files();
        self.blame = None;
        if self.changed_only {
            self.show_changes();
        } else if self.tree_filter.is_empty() {
            self.refresh_tree();
        }
    }

    /// The folders listed again, the cursor on the row it was on.
    fn refresh_tree(&mut self) {
        let at = self.tree.entries.get(self.tree_cursor).map(|e| e.path.clone());
        self.tree.refresh();
        let last = self.tree.entries.len().saturating_sub(1);
        self.tree_cursor = at.and_then(|p| self.tree.index_of(&p)).unwrap_or(self.tree_cursor.min(last));
    }

    /// The tree, narrowed to the files that have changed.
    fn show_changes(&mut self) {
        let at = self.tree.entries.get(self.tree_cursor).map(|e| e.path.clone());
        self.tree_filter.clear();
        self.tree.keep(self.changes.iter().filter(|(_, (kind, _))| *kind != 'D').map(|(path, _)| path));
        self.tree_cursor = at
            .and_then(|p| self.tree.index_of(&p))
            .or_else(|| self.tree.entries.iter().position(|e| !e.dir))
            .unwrap_or(0);
    }

    /// `c`: only what has changed, or everything again.
    fn toggle_changes(&mut self) {
        self.changed_only = !self.changed_only;
        if self.changed_only {
            self.show_changes();
        } else {
            let at = self.tree.entries.get(self.tree_cursor).map(|e| e.path.clone());
            self.tree.filter("");
            self.tree_cursor = at.and_then(|p| self.tree.reveal(&p)).unwrap_or(0);
        }
    }

    pub fn poll(&mut self) {
        self.poll_changes();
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
        if let Some(tab) = self.active.and_then(|i| self.tabs.get(i)) {
            return Some((tab.path.clone(), None));
        }
        self.browsed()
    }

    /// What the tree or the search is on: the preview tab's file.
    pub fn browsed(&self) -> Option<(PathBuf, Option<usize>)> {
        match self.mode {
            Mode::Browse => self.tree.entries.get(self.tree_cursor).map(|e| (e.path.clone(), None)),
            // Until there is a hit, the file from the tree stays in view.
            Mode::Search => match self.rows.get(self.res_cursor) {
                Some(&Row::Hit(f, h)) => Some((self.results[f].path.clone(), Some(self.results[f].hits[h].line))),
                _ => self.tree.entries.get(self.tree_cursor).map(|e| (e.path.clone(), None)),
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
            self.out_of_file();
            self.line_cursor = None;
        }
    }

    // ---- keys ----------------------------------------------------------

    pub fn key(&mut self, k: KeyEvent) -> Action {
        self.splash = false;
        self.message = None;
        self.notice = None;
        let asked = self.pending.take();
        let action = self.dispatch(k, asked);
        // Unsaved text is not thrown away on one key press.
        let unsaved = self.tabs.iter().filter(|t| t.dirty()).count();
        if matches!(action, Action::Quit) && unsaved > 0 && asked != Some(Pending::Quit) {
            self.pending = Some(Pending::Quit);
            self.message = Some(format!("{unsaved} unsaved: the same key again quits without saving"));
            return Action::None;
        }
        action
    }

    fn editor(&mut self) -> Option<&mut Editor> {
        self.tabs.get_mut(self.active?)?.editor.as_mut()
    }

    /// The cursor moved or the text changed: keep it on screen.
    fn follow_editor(&mut self) {
        if let Some(row) = self.editor().map(|e| e.cursor().0) {
            self.line_cursor = Some(row);
            self.follow_cursor = true;
        }
    }

    /// Type in the file at `row` (0-based): in the pane if csf can write the
    /// file back exactly, else in the editor program.
    fn edit_at(&mut self, path: PathBuf, row: usize, pattern: Option<String>) -> Action {
        if path.is_dir() {
            return Action::None;
        }
        let scroll = self.preview_scroll;
        self.open_tab(path.clone());
        self.preview_scroll = scroll;
        let App { tabs, active, colours, .. } = self;
        let Some(tab) = active.and_then(|i| tabs.get_mut(i)) else { return Action::None };
        if tab.editor.as_ref().is_some_and(|e| !e.dirty && e.stale()) {
            tab.editor = None; // changed on disk, nothing of ours to lose: read it again
        }
        if tab.editor.is_none() {
            match Editor::open(&path, colours) {
                Ok(editor) => tab.editor = Some(editor),
                Err(why) => {
                    self.notice = Some(format!("{why}, so it opened in the editor program"));
                    return Action::Open(Target { path, line: row + 1, pattern });
                }
            }
        }
        if let Some(editor) = tab.editor.as_mut() {
            if editor.cursor().0 != row {
                editor.go_to(row, 0);
            }
        }
        self.editing = true;
        self.typing = false;
        self.into_file(&path);
        self.follow_editor();
        Action::None
    }

    /// The keyboard is in this file now: the left pane steps aside, and
    /// the file is remembered with the one before it.
    fn into_file(&mut self, path: &Path) {
        self.hid_for_file |= std::mem::replace(&mut self.sidebar, false);
        self.visit(path);
    }

    fn visit(&mut self, path: &Path) {
        if self.trail[0].as_ref().is_none_or(|(p, _)| p != path) {
            self.trail[1] = self.trail[0].take();
            self.trail[0] = Some((path.to_path_buf(), 0));
        }
    }

    /// The keyboard leaves the file: its line is kept for Ctrl+O, and the
    /// left pane is back.
    fn out_of_file(&mut self) {
        self.keep_line();
        self.sidebar |= std::mem::take(&mut self.hid_for_file);
    }

    fn keep_line(&mut self) {
        if let (Some((_, line)), Some(at)) = (self.trail[0].as_mut(), self.line_cursor) {
            *line = at;
        }
    }

    /// Ctrl+O: back to the file the keyboard was in last; pressed in that
    /// file, to the one before it.
    fn other_file(&mut self) {
        let here = self.line_cursor.and(self.selected()).map(|(path, _)| path);
        let in_last = here.is_some() && here.as_ref() == self.trail[0].as_ref().map(|(path, _)| path);
        self.out_of_file();
        let Some((path, line)) = self.trail[in_last as usize].clone() else {
            self.notice = Some("no other file yet".into());
            return;
        };
        if let Some(i) = self.tabs.iter().position(|t| t.path == path) {
            self.switch_tab(Some(i));
            self.into_file(&path);
            return;
        }
        self.switch_tab(None);
        (self.mode, self.filtering) = (Mode::Browse, false);
        if !self.reveal(&path) {
            self.notice = Some("that file is gone".into());
            return;
        }
        self.preview_key = Some((path.clone(), None));
        self.preview_scroll = line.saturating_sub(self.preview_height / 3);
        (self.line_cursor, self.follow_cursor) = (Some(line), true);
        self.into_file(&path);
    }

    /// Ctrl+F: find in the file on screen. Pressed again, or with no file
    /// to look in, it is the search pane, with the text taken along.
    fn start_find(&mut self) {
        // In the tree it is the tree's filter: a file found by its name.
        // Again from the filter: the search, with what was typed.
        if self.in_tree() {
            if !self.filtering {
                self.filtering = true;
                return;
            }
            let text = self.tree_filter.clone();
            self.narrow_tree(String::clear);
            self.show_search();
            if !text.is_empty() {
                self.start_search(Some(text));
            }
            return;
        }
        if self.find.active || !self.selected().is_some_and(|(path, _)| path.is_file()) {
            let text = std::mem::take(&mut self.find).text;
            self.show_search();
            if !text.is_empty() {
                self.start_search(Some(text));
            }
            return;
        }
        if !self.editing && self.line_cursor.is_none() {
            self.enter_preview();
        }
        self.find = Find::start(self.line_cursor.unwrap_or(0));
    }

    /// Keys for the find field. False: a command, not the field's.
    fn find_key(&mut self, k: KeyEvent, ctrl: bool, alt: bool) -> bool {
        match k.code {
            KeyCode::Esc => self.find = Find::default(),
            KeyCode::Enter | KeyCode::Down => self.find_go(1),
            KeyCode::Up => self.find_go(-1),
            KeyCode::Char('u') if ctrl => {
                self.find.text.clear();
                self.find_go(0);
            }
            KeyCode::Backspace => {
                self.find.text.pop();
                self.find_go(0);
            }
            KeyCode::Char(c) if !ctrl && !alt => {
                self.find.text.push(c);
                self.find_go(0);
            }
            _ => return !ctrl && !alt,
        }
        true
    }

    /// Put the cursor on a match: see `Find::go`.
    fn find_go(&mut self, by: isize) {
        let Some((path, _)) = self.selected() else { return };
        let mut find = std::mem::take(&mut self.find);
        let lines = &self.view_doc(&path, 0).lines;
        let to = find.go(lines, by).map(|(row, byte)| (row, lines[row][..byte].chars().count()));
        self.find = find;
        let Some((row, col)) = to else { return };
        let typing = self.editing;
        match self.editor() {
            Some(editor) if typing => {
                editor.go_to(row, col);
                self.follow_editor();
            }
            _ => (self.line_cursor, self.follow_cursor) = (Some(row), true),
        }
    }

    /// The pane's width is set by hand from here on, starting from the
    /// width it has on screen.
    fn fix_width(&mut self) {
        if !self.sidebar_fixed && self.mode == Mode::Browse && self.main_area.width > 0 {
            self.sidebar_pct = self.list_area.width * 100 / self.main_area.width;
        }
        self.sidebar_fixed = true;
    }

    /// The file and line on screen, for the editor program (`m`).
    fn external(&self) -> Option<Action> {
        let (path, hit) = self.selected().filter(|(p, _)| !p.is_dir())?;
        let line = self.line_cursor.map(|c| c + 1).or(hit).unwrap_or(self.preview_scroll + 1);
        let pattern = (self.mode == Mode::Search).then(|| self.query.pattern());
        Some(Action::Open(Target { path, line, pattern }))
    }

    fn save(&mut self, overwrite: bool) {
        let Some(editor) = self.editor() else { return };
        match editor.save(overwrite) {
            Ok(Saved::Done) => self.notice = Some("saved".into()),
            Ok(Saved::ChangedOnDisk) => {
                self.pending = Some(Pending::Overwrite);
                self.message = Some("the file changed on disk since you opened it: Ctrl+S again overwrites it".into());
            }
            Err(e) => self.message = Some(format!("not saved: {e}")),
        }
    }

    /// Text pasted by the terminal goes where typing goes.
    pub fn paste(&mut self, text: &str) {
        if self.find.active {
            self.find.text.push_str(text.lines().next().unwrap_or(""));
            self.find_go(0);
        } else if self.editing {
            if let Some(editor) = self.editor() {
                editor.insert(text);
            }
            self.follow_editor();
        } else if self.mode == Mode::Search && self.typing {
            self.edit(|t| t.push_str(text.lines().next().unwrap_or("")));
        } else if self.in_field() {
            self.narrow_tree(|t| t.push_str(text.trim()));
        }
    }

    /// git blame for the file on screen, asked once per file.
    pub fn blame_of(&mut self, path: &Path) -> Option<&[crate::blame::Line]> {
        if self.blame.as_ref().is_none_or(|(p, _)| p != path) {
            self.blame = Some((path.to_path_buf(), crate::blame::of(path)));
        }
        self.blame.as_ref()?.1.as_deref()
    }

    /// The keyboard is on a row of the tree.
    fn in_tree(&self) -> bool {
        self.mode == Mode::Browse && self.active.is_none() && self.line_cursor.is_none() && self.sidebar
    }

    /// Letters go into a field of the left pane: the search's, or the
    /// tree's filter.
    pub fn in_field(&self) -> bool {
        match self.mode {
            Mode::Search => self.typing,
            Mode::Browse => self.filtering,
        }
    }

    /// Ctrl+N: ask for the name of a new file, beside the file on screen
    /// or in the folder the tree is on.
    fn ask_new(&mut self) {
        let beside = |p: &Path| p.parent().map(Path::to_path_buf);
        let dir = match (self.active.and_then(|i| self.tabs.get(i)), self.tree.entries.get(self.tree_cursor)) {
            (Some(tab), _) => beside(&tab.path),
            (None, Some(e)) if e.dir => Some(e.path.clone()),
            (None, Some(e)) => beside(&e.path),
            (None, None) => None,
        };
        self.find = Find::default();
        self.prompt = Some((Ask::New(dir.unwrap_or_else(|| self.root.clone())), String::new()));
    }

    /// Keys for the name asked for on the bottom line.
    fn prompt_key(&mut self, k: KeyEvent, ctrl: bool, alt: bool) -> Action {
        let Some((_, text)) = self.prompt.as_mut() else { return Action::None };
        match k.code {
            KeyCode::Esc => self.prompt = None,
            KeyCode::Char('u') if ctrl => text.clear(),
            KeyCode::Backspace => {
                text.pop();
            }
            KeyCode::Char(c) if !ctrl && !alt => text.push(c),
            KeyCode::Enter => {
                let (ask, text) = self.prompt.take().expect("checked");
                let name = text.trim();
                if name.is_empty() {
                    return Action::None;
                }
                let done = match &ask {
                    Ask::New(dir) => self.create(&dir.join(name), name.ends_with('/')),
                    Ask::Rename(from) => self.rename(from, &from.with_file_name(name)),
                };
                match done {
                    Ok(action) => return action,
                    Err(e) => self.message = Some(e),
                }
            }
            _ => {}
        }
        Action::None
    }

    /// A new file, open to type in, or a new folder; the folders on the
    /// way are made too.
    fn create(&mut self, path: &Path, folder: bool) -> Result<Action, String> {
        if path.exists() {
            return Err(format!("{} is there already", self.rel(path)));
        }
        let made = if folder {
            std::fs::create_dir_all(path)
        } else {
            path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(path, ""))
        };
        made.map_err(|e| format!("not made: {e}"))?;
        self.switch_tab(None);
        (self.mode, self.filtering) = (Mode::Browse, false);
        self.refresh_tree();
        self.reveal(path);
        Ok(if folder { Action::None } else { self.edit_at(path.to_path_buf(), 0, None) })
    }

    /// A new name for a file or folder; tabs on it follow.
    fn rename(&mut self, from: &Path, to: &Path) -> Result<Action, String> {
        if to.exists() {
            return Err(format!("{} is there already", self.rel(to)));
        }
        to.parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::rename(from, to))
            .map_err(|e| format!("not renamed: {e}"))?;
        for tab in &mut self.tabs {
            if let Ok(rest) = tab.path.strip_prefix(from) {
                // a file renamed is the path itself, with nothing after it
                tab.path = if rest.as_os_str().is_empty() { to.to_path_buf() } else { to.join(rest) };
            }
        }
        self.forget_files();
        self.refresh_tree();
        self.reveal(to);
        self.preview_key = None;
        Ok(Action::None)
    }

    /// To the trash where the desktop has one, else gone for good. Tabs on
    /// it close.
    fn delete(&mut self, path: &Path) {
        // (the tests leave the desktop's trash alone)
        let trashed = !cfg!(test) && [("gio", "trash"), ("trash", "--")].iter().any(|(program, arg)| {
            std::process::Command::new(program).arg(arg).arg(path).output().is_ok_and(|o| o.status.success())
        });
        let gone = trashed
            || if path.is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) }.is_ok();
        if !gone {
            self.message = Some(format!("{} could not be deleted", self.rel(path)));
            return;
        }
        self.switch_tab(None);
        self.tabs.retain(|tab| !tab.path.starts_with(path));
        self.notice = Some(format!("{} {}", self.rel(path), if trashed { "is in the trash" } else { "is deleted" }));
        self.forget_files();
        self.refresh_tree();
    }

    fn dispatch(&mut self, k: KeyEvent, asked: Option<Pending>) -> Action {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let alt = k.modifiers.contains(KeyModifiers::ALT);
        if self.prompt.is_some() {
            return self.prompt_key(k, ctrl, alt);
        }
        // The command palette: Ctrl+Shift+P (sent as Alt+P), F1, ?, or >
        // in the tree's filter. The command chosen is its key, pressed.
        if let Some(palette) = self.palette.as_mut() {
            if k.code == KeyCode::Esc || k.code == KeyCode::F(1) {
                self.palette = None;
            } else if let Some(press) = palette.key(k) {
                self.palette = None;
                return self.dispatch(press, None);
            }
            return Action::None;
        }
        let asks = k.code == KeyCode::F(1)
            || (alt && !ctrl && matches!(k.code, KeyCode::Char('p' | 'P')))
            || (k.code == KeyCode::Char('?') && !self.editing && !self.in_field() && !self.find.active)
            || (k.code == KeyCode::Char('>') && self.filtering && self.tree_filter.is_empty());
        if asks {
            self.filtering = false;
            let scope = if self.in_tree() {
                Scope::Tree
            } else if self.line_cursor.is_some() && !self.editing {
                Scope::File
            } else {
                Scope::Any
            };
            self.palette = Some(Palette::new(scope));
            return Action::None;
        }
        // Ctrl+N, a new file: Alt+N anywhere, Ctrl+N outside the search
        // (where it is the next hit).
        if matches!(k.code, KeyCode::Char('n' | 'N'))
            && (alt || (ctrl && (self.mode == Mode::Browse || self.active.is_some())))
        {
            self.ask_new();
            return Action::None;
        }
        // Ctrl+F finds in the file on screen. With Shift it is the search
        // pane; a terminal that sends both alike gets there with Ctrl+F
        // twice, or Alt+F.
        if ctrl && !alt && k.code == KeyCode::Char('f') && !k.modifiers.contains(KeyModifiers::SHIFT) {
            self.start_find();
            return Action::None;
        }
        if self.find.active {
            if self.find_key(k, ctrl, alt) {
                return Action::None;
            }
            self.find = Find::default(); // a command: done finding
        }
        if (ctrl || alt) && matches!(k.code, KeyCode::Char('o' | 'O')) {
            self.other_file();
            return Action::None;
        }
        // While typing in a file the keys are the file's: Ctrl+C copies.
        if self.editing {
            if k.code == KeyCode::Esc {
                self.editing = false;
                return Action::None;
            }
            let page = self.preview_height.saturating_sub(2).max(1);
            if self.editor().is_some_and(|e| e.key(k, page)) {
                self.follow_editor();
                return Action::None;
            }
        }
        if ctrl && matches!(k.code, KeyCode::Char('s')) {
            self.save(asked == Some(Pending::Overwrite));
            return Action::None;
        }
        if ctrl && matches!(k.code, KeyCode::Char('c' | 'q')) {
            return Action::Quit;
        }
        if let Some(action) = self.tab_key(k, ctrl, alt, asked) {
            return action;
        }
        // Moving in the tree or the search shows that file: the preview tab.
        let before = (self.mode, self.tree_cursor, self.res_cursor, self.generation);
        let action = self.pane_key(k, ctrl, alt);
        if before != (self.mode, self.tree_cursor, self.res_cursor, self.generation) {
            self.switch_tab(None);
        }
        action
    }

    /// Keys for the tabs. None: not a tab key here.
    fn tab_key(&mut self, k: KeyEvent, ctrl: bool, alt: bool, asked: Option<Pending>) -> Option<Action> {
        // letters are commands unless a field is being typed into
        let commands = !ctrl && !alt && !self.in_field();
        match k.code {
            // Ctrl+Tab where the terminal passes it on; Ctrl+PageDown is
            // what it can be told to send otherwise.
            KeyCode::PageDown | KeyCode::Tab if ctrl => self.cycle_tab(1),
            KeyCode::PageUp | KeyCode::BackTab if ctrl => self.cycle_tab(-1),
            // Sideways as on screen: the tree or search, then the tabs.
            KeyCode::Left if ctrl => self.switch_tab(self.active.and_then(|i| i.checked_sub(1))),
            KeyCode::Right if ctrl => {
                let next = self.active.map_or(0, |i| i + 1);
                if next < self.tabs.len() {
                    self.switch_tab(Some(next));
                }
            }
            KeyCode::Char(c @ '1'..='9') if alt => {
                let i = c as usize - '1' as usize;
                if i < self.tabs.len() {
                    self.switch_tab(Some(i));
                }
            }
            KeyCode::Char('w') if ctrl && self.active.is_some() && !self.in_field() => {
                let unsaved = self.active.and_then(|i| self.tabs.get(i)).is_some_and(Tab::dirty);
                if unsaved && asked != Some(Pending::Close) {
                    self.pending = Some(Pending::Close);
                    self.message = Some("unsaved: Ctrl+S saves, Ctrl+W again closes without saving".into());
                } else {
                    self.close_tab()
                }
            }
            KeyCode::Char('t') if commands => self.keep_tab(),
            KeyCode::Char(']') if commands => self.cycle_tab(1),
            KeyCode::Char('[') if commands => self.cycle_tab(-1),
            // In the tree: r a new name; Delete, Shift+Backspace or D
            // delete (asked twice).
            KeyCode::Char('r' | 'D') | KeyCode::Delete | KeyCode::Backspace if commands && self.in_tree() => {
                if k.code == KeyCode::Backspace && !k.modifiers.contains(KeyModifiers::SHIFT) {
                    return None;
                }
                let e = self.tree.entries.get(self.tree_cursor)?;
                let (path, name) = (e.path.clone(), e.name.clone());
                if k.code == KeyCode::Char('r') {
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(name);
                    self.prompt = Some((Ask::Rename(path), name));
                } else if asked == Some(Pending::Delete) {
                    self.delete(&path);
                } else {
                    self.pending = Some(Pending::Delete);
                    let all = if path.is_dir() { " and all in it" } else { "" };
                    self.message = Some(format!("delete {name}{all}? the same key again deletes it"));
                }
            }
            KeyCode::Char('m') if commands => return self.external(),
            // On a tab the file is the subject, whatever the tree is on.
            KeyCode::Enter if self.active.is_some() && self.line_cursor.is_none() => {
                let (path, _) = self.selected()?;
                return Some(self.edit_at(path, self.preview_scroll, None));
            }
            _ => return None,
        }
        Some(Action::None)
    }

    /// Show tab `to`, or the preview with None, remembering where the
    /// tab being left was.
    fn switch_tab(&mut self, to: Option<usize>) {
        if to.is_none() {
            self.out_of_file(); // to the tree or the search
        }
        if to == self.active {
            return;
        }
        if let Some(tab) = self.active.and_then(|i| self.tabs.get_mut(i)) {
            tab.scroll = self.preview_scroll;
            tab.line = self.line_cursor;
        }
        // From tab to tab the box stays as it is, there or not.
        self.keep_line();
        self.editing = false;
        self.active = to;
        self.line_cursor = None;
        if let Some(tab) = to.and_then(|i| self.tabs.get(i)) {
            // A tab has the keyboard: the cursor is in its file.
            self.preview_scroll = tab.scroll;
            self.line_cursor = tab.line.or(Some(tab.scroll));
            self.follow_cursor = false;
            (self.typing, self.filtering) = (false, false);
            self.preview_key = Some((tab.path.clone(), None));
            let path = tab.path.clone();
            self.visit(&path);
        }
    }

    /// Round the tabs: the preview, then each kept file.
    fn cycle_tab(&mut self, by: isize) {
        let stops = self.tabs.len() as isize + 1;
        let at = self.active.map_or(0, |i| i as isize + 1);
        let next = (at + by).rem_euclid(stops);
        self.switch_tab((next > 0).then(|| next as usize - 1));
    }

    /// Open `path` in a tab of its own, or go to the tab it already has.
    pub fn open_tab(&mut self, path: PathBuf) {
        let i = self.tabs.iter().position(|t| t.path == path).unwrap_or_else(|| {
            self.tabs.push(Tab { path, scroll: 0, line: None, editor: None });
            self.tabs.len() - 1
        });
        self.switch_tab(Some(i));
    }

    /// Keep the file in the preview as a tab, where it is scrolled to.
    fn keep_tab(&mut self) {
        if self.active.is_some() {
            return;
        }
        let Some((path, _)) = self.browsed().filter(|(p, _)| !p.is_dir()) else { return };
        // From the tree or the results the keyboard stays there, to keep
        // more; from inside the file it stays in the file, now a tab.
        if self.line_cursor.is_none() {
            if !self.tabs.iter().any(|t| t.path == path) {
                self.tabs.push(Tab { path, scroll: self.preview_scroll, line: None, editor: None });
            }
            return;
        }
        let (scroll, line) = (self.preview_scroll, self.line_cursor);
        self.open_tab(path);
        (self.preview_scroll, self.line_cursor) = (scroll, line.or(Some(scroll)));
    }

    fn close_tab(&mut self) {
        let Some(i) = self.active else { return };
        self.active = None;
        self.tabs.remove(i);
        self.line_cursor = None;
        // the tab to the left, or the preview
        self.switch_tab(i.checked_sub(1));
    }

    fn pane_key(&mut self, k: KeyEvent, ctrl: bool, alt: bool) -> Action {
        // Ctrl+P, go to file: the tree with the cursor in its filter,
        // emptied. Outside the search, where Ctrl+P is the previous hit;
        // Ctrl+Alt+P anywhere.
        if matches!(k.code, KeyCode::Char('p' | 'P')) && ctrl && (alt || self.mode == Mode::Browse) {
            self.show_tree();
            self.narrow_tree(String::clear);
            self.filtering = true;
            return Action::None;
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
            self.show_tree();
            return Action::None;
        }
        if (ctrl || alt) && matches!(k.code, KeyCode::Char('f' | 'F')) {
            self.show_search();
            return Action::None;
        }
        // Ctrl+Shift+T, terminal: a shell here, csf as it is when you exit.
        if (ctrl || alt) && matches!(k.code, KeyCode::Char('t' | 'T')) {
            return Action::Shell;
        }
        // Ctrl+Shift+G, source control: ggd. Back to it if it started csf.
        if (ctrl || alt) && matches!(k.code, KeyCode::Char('g' | 'G')) {
            return if std::env::var_os("CSF_FROM_GGD").is_some() { Action::Quit } else { Action::Git };
        }
        let shift = k.modifiers.contains(KeyModifiers::SHIFT);
        if alt && matches!(k.code, KeyCode::Left | KeyCode::Right) {
            let by: i16 = if k.code == KeyCode::Left { -5 } else { 5 };
            self.fix_width();
            self.sidebar_pct = (self.sidebar_pct as i16 + by).clamp(15, 70) as u16;
            return Action::None;
        }
        if shift && matches!(k.code, KeyCode::Up | KeyCode::Down) {
            return self.scroll_preview(if k.code == KeyCode::Up { -1 } else { 1 });
        }
        if self.line_cursor.is_some() {
            if let Some(action) = self.cursor_key(k) {
                return action;
            }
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

    /// Keys while a line in the preview is picked. None: not handled here.
    fn cursor_key(&mut self, k: KeyEvent) -> Option<Action> {
        // letters move too, unless they belong to a field
        let browse = !self.in_field();
        let page = self.preview_height.saturating_sub(2).max(1) as isize;
        match k.code {
            KeyCode::Up => self.move_line(-1),
            KeyCode::Down => self.move_line(1),
            // The keys of less, all of them under the left hand too: a
            // line (j k, e y), half a page (d u), a page (Space f, b w),
            // the ends (g G, < >).
            KeyCode::Char('k' | 'y') if browse => self.move_line(-1),
            KeyCode::Char('j' | 'e') if browse => self.move_line(1),
            KeyCode::Char('d') if browse => self.move_line((page / 2).max(1)),
            KeyCode::Char('u') if browse => self.move_line(-(page / 2).max(1)),
            KeyCode::Char('b' | 'w') if browse => self.move_line(-page),
            KeyCode::Char(' ' | 'f') if browse => self.move_line(page),
            KeyCode::Char('/') if browse => self.start_find(),
            KeyCode::Char('v') if browse => self.plain = !self.plain,
            KeyCode::Char('T') if browse => self.pin_head = !self.pin_head,
            // Sideways: a column of a table, or a few characters.
            KeyCode::Left | KeyCode::Right if k.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) => {
                return None;
            }
            KeyCode::Left => self.shift = self.shift.saturating_sub(1),
            KeyCode::Right => self.shift += 1,
            KeyCode::Char('h') if browse => self.shift = self.shift.saturating_sub(1),
            KeyCode::Char('l') if browse => self.shift += 1,
            KeyCode::Char('B') if browse => {
                self.blame_on = !self.blame_on;
                self.blame = None; // asked again: the file may have changed
            }
            KeyCode::Char('g' | '<') if browse => self.move_line(-(isize::MAX / 2)),
            KeyCode::Char('G' | '>') if browse => self.move_line(isize::MAX / 2),
            KeyCode::PageUp => self.move_line(-page),
            KeyCode::PageDown => self.move_line(page),
            KeyCode::Home => self.move_line(-(isize::MAX / 2)),
            KeyCode::End => self.move_line(isize::MAX / 2),
            // Enter came in, Esc goes back out: the arrows stay in the file.
            KeyCode::Esc => self.leave_file(),
            KeyCode::Char('q') | KeyCode::Backspace | KeyCode::Tab | KeyCode::BackTab if browse => self.leave_file(),
            KeyCode::Enter => {
                let (path, _) = self.selected()?;
                let pattern = (self.mode == Mode::Search).then(|| self.query.pattern());
                return Some(self.edit_at(path, self.line_cursor?, pattern));
            }
            // Typing goes back to the search box.
            _ => return None,
        }
        Some(Action::None)
    }

    /// Out of the file, to the left: back to the tree or the results.
    fn leave_file(&mut self) {
        if self.active.is_some() {
            self.switch_tab(None); // the tab keeps its place
        } else {
            self.out_of_file();
            self.line_cursor = None;
        }
    }

    fn move_line(&mut self, by: isize) {
        if let Some(c) = self.line_cursor.as_mut() {
            *c = c.saturating_add_signed(by);
            self.follow_cursor = true;
        }
    }

    pub fn show_tree(&mut self) {
        self.switch_tab(None); // the keyboard goes to the tree
        self.line_cursor = None;
        self.filtering = false;
        if self.mode == Mode::Search {
            self.leave_search();
        }
        self.sidebar = true;
    }

    /// Search with the cursor in its box; results already there stay.
    pub fn show_search(&mut self) {
        self.switch_tab(None);
        self.sidebar = true;
        if self.mode == Mode::Search {
            self.typing = true;
            self.in_files = false;
        } else {
            self.start_search(None);
        }
    }

    /// Files may have changed (an editor, a checkout in ggd): read them again.
    pub fn forget_files(&mut self) {
        self.cache.clear();
        // Unedited text of a file that changed is read again when wanted.
        for tab in &mut self.tabs {
            if tab.editor.as_ref().is_some_and(|e| !e.dirty && e.stale()) {
                tab.editor = None;
            }
        }
        self.editing &= self.active.and_then(|i| self.tabs.get(i)).is_some_and(|t| t.editor.is_some());
    }

    /// Line and, while typing, column of the cursor in the file (1-based).
    pub fn position(&self) -> Option<(usize, Option<usize>)> {
        let typing = self.editing.then(|| self.tabs.get(self.active?)?.editor.as_ref()).flatten();
        match typing {
            Some(editor) => Some((editor.cursor().0 + 1, Some(editor.cursor().1 + 1))),
            None => self.line_cursor.map(|line| (line + 1, None)),
        }
    }

    /// The text to draw for `path`: the active tab's while it is edited
    /// there, else the file's, coloured down to `upto`.
    pub fn view_doc(&mut self, path: &Path, upto: usize) -> &Doc {
        let edited = self.active.and_then(|i| self.tabs.get(i)).is_some_and(|t| t.path == path && t.editor.is_some());
        if !edited {
            return self.doc(path, upto);
        }
        let App { tabs, active, colours, .. } = self;
        let editor = tabs[active.expect("checked")].editor.as_mut().expect("checked");
        editor.doc.colour_upto(upto, colours);
        &editor.doc
    }

    /// Where the typing cursor is, for drawing: (row, col), the selection,
    /// and the first column shown once the cursor fits in `width` columns.
    #[allow(clippy::type_complexity)]
    pub fn edit_view(&mut self, width: usize) -> Option<((usize, usize), Option<((usize, usize), (usize, usize))>, usize)> {
        if !self.editing {
            return None;
        }
        let editor = self.editor()?;
        let (row, col) = editor.cursor();
        if col < editor.hscroll {
            editor.hscroll = col;
        } else if width > 0 && col >= editor.hscroll + width {
            editor.hscroll = col + 1 - width;
        }
        Some(((row, col), editor.selection(), editor.hscroll))
    }

    /// Pick a line in the preview: the top one on screen, or the hit's.
    fn enter_preview(&mut self) {
        let line = match self.selected() {
            Some((p, Some(hit))) if !p.is_dir() => hit - 1,
            Some((p, None)) if !p.is_dir() => self.preview_scroll,
            _ => return,
        };
        self.line_cursor = Some(line);
        self.follow_cursor = true;
        self.typing = false;
        if let Some((path, _)) = self.selected() {
            self.into_file(&path);
        }
    }

    fn browse_key(&mut self, k: KeyEvent, ctrl: bool) -> Action {
        let n = self.tree.entries.len();
        // With the pane hidden, the arrows move through the file instead.
        if !self.sidebar {
            match k.code {
                KeyCode::Up | KeyCode::Down | KeyCode::Char('k' | 'j') => {
                    self.enter_preview();
                    if let Some(a) = self.cursor_key(k) {
                        return a;
                    }
                    return Action::None;
                }
                KeyCode::Left | KeyCode::Right | KeyCode::Char('h' | 'l' | '.' | '/') => return Action::None,
                _ => {}
            }
        }
        if self.filtering {
            self.filter_key(k, ctrl);
            return Action::None;
        }
        match k.code {
            KeyCode::Char('q') => return Action::Quit,
            KeyCode::Char('/') => self.filtering = true,
            // Up from the tree is its filter field; Esc drops the filter.
            // Tab goes into the file and leaves the box open; Tab again
            // comes back.
            KeyCode::Tab | KeyCode::BackTab => {
                self.enter_preview();
                self.sidebar |= std::mem::take(&mut self.hid_for_file);
            }
            // Esc drops the filter; with nothing left to step back from,
            // it is the opening screen again, with its help.
            KeyCode::Esc if self.tree_filter.is_empty() && !self.changed_only => self.splash = true,
            KeyCode::Esc => self.narrow_tree(String::clear),
            KeyCode::Char('c') => self.toggle_changes(),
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
                match self.tree.entries.get(i) {
                    Some(e) if !e.dir => {} // Enter goes into a file
                    Some(e) if e.expanded => self.tree_cursor = (i + 1).min(self.tree.entries.len() - 1),
                    Some(_) => {
                        self.tree.expand(i);
                    }
                    None => {}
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
                    Some(_) => self.enter_preview(),
                    None => {}
                }
            }
            KeyCode::Char('.') => {
                let at = self.tree.entries.get(self.tree_cursor).map(|e| e.path.clone());
                self.tree.toggle_hidden();
                if !self.tree_filter.is_empty() {
                    self.tree.filter(&self.tree_filter);
                }
                self.tree_cursor = at.and_then(|p| self.tree.index_of(&p)).unwrap_or(0);
            }
            _ => {}
        }
        Action::None
    }

    fn search_key(&mut self, k: KeyEvent, ctrl: bool, alt: bool) -> Action {
        // With the pane hidden the search box is out of sight: no typing
        // into it, but the arrows still walk the hits.
        if !self.sidebar && self.typing && matches!(k.code, KeyCode::Char(_) | KeyCode::Backspace) {
            return Action::None;
        }
        match k.code {
            KeyCode::Enter => self.enter_preview(),
            KeyCode::Esc => {
                self.leave_search();
                self.sidebar = true;
            }
            // Moving into the results takes the keyboard from the box.
            KeyCode::Down if alt => self.to_results(|a| a.move_file(1)),
            KeyCode::Up if alt => self.to_results(|a| a.move_file(-1)),
            KeyCode::Up => self.to_results(|a| a.move_hit(-1)),
            KeyCode::Down => self.to_results(|a| a.move_hit(1)),
            // Tab walks down: search text, files field, then the results
            // file by file. Shift+Tab walks back up the same way.
            KeyCode::Tab if !self.typing => self.move_file(1),
            KeyCode::Tab if self.in_files => self.typing = false,
            KeyCode::Tab => self.in_files = true,
            KeyCode::BackTab if self.typing => self.in_files = false,
            KeyCode::BackTab if matches!(self.rows.get(self.res_cursor), Some(Row::Hit(1.., _))) => self.move_file(-1),
            KeyCode::BackTab => (self.typing, self.in_files) = (true, true),
            KeyCode::Char('c' | 'C') if alt => self.toggle(|q| q.case = !q.case),
            KeyCode::Char('w' | 'W') if alt => self.toggle(|q| q.word = !q.word),
            KeyCode::Char('r' | 'R') if alt => self.toggle(|q| q.regex = !q.regex),
            KeyCode::Char('p') if ctrl => self.move_hit(-1),
            KeyCode::Char('n') if ctrl => self.move_hit(1),
            _ if self.typing => self.box_key(k, ctrl, alt),
            KeyCode::Char('j') => self.move_hit(1),
            KeyCode::Char('k') => self.move_hit(-1),
            KeyCode::Char('/') => self.show_search(),
            KeyCode::Char('q') => return Action::Quit,
            _ => {}
        }
        Action::None
    }

    fn to_results(&mut self, go: impl FnOnce(&mut Self)) {
        self.typing = false;
        go(self);
    }

    /// Keys for the search box while it has the keyboard.
    fn box_key(&mut self, k: KeyEvent, ctrl: bool, alt: bool) {
        match k.code {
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
    }

    fn edit(&mut self, f: impl FnOnce(&mut String)) {
        let field = if self.in_files { &mut self.query.files } else { &mut self.query.text };
        let before = field.clone();
        f(field);
        if *field != before {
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
            if self.reveal(&path) {
                // Keep the preview where the hit was.
                self.preview_key = Some((path, None));
            }
        }
    }

    /// Put the tree on `path`, dropping a filter that hides it.
    fn reveal(&mut self, path: &Path) -> bool {
        let mut row = self.tree.reveal(path);
        if row.is_none() && !self.tree_filter.is_empty() {
            self.narrow_tree(String::clear);
            row = self.tree.reveal(path);
        }
        row.inspect(|&i| self.tree_cursor = i).is_some()
    }

    /// Change the tree's filter. The cursor goes to the first file it lets
    /// through; with the filter emptied it stays on the file it was on.
    fn narrow_tree(&mut self, f: impl FnOnce(&mut String)) {
        let before = self.tree_filter.clone();
        f(&mut self.tree_filter);
        if self.tree_filter == before && !self.changed_only {
            return;
        }
        self.changed_only = false;
        let at = self.tree.entries.get(self.tree_cursor).map(|e| e.path.clone());
        self.tree.filter(&self.tree_filter);
        self.tree_cursor = if self.tree_filter.trim().is_empty() {
            at.and_then(|p| self.tree.reveal(&p)).unwrap_or(0)
        } else {
            self.tree.entries.iter().position(|e| !e.dir).unwrap_or(0)
        };
    }

    /// Keys for the tree's filter field while it has the keyboard.
    fn filter_key(&mut self, k: KeyEvent, ctrl: bool) {
        match k.code {
            KeyCode::Esc => {
                self.filtering = false;
                self.narrow_tree(String::clear);
            }
            KeyCode::Tab => self.filtering = false,
            // ↑↓ choose without leaving the field; Enter opens the file.
            KeyCode::Up => self.tree_cursor = self.tree_cursor.saturating_sub(1),
            KeyCode::Down => self.tree_cursor = (self.tree_cursor + 1).min(self.tree.entries.len().saturating_sub(1)),
            KeyCode::Enter => {
                if let Some(path) = self.tree.entries.get(self.tree_cursor).filter(|e| !e.dir).map(|e| e.path.clone()) {
                    self.filtering = false;
                    self.open_tab(path.clone());
                    self.into_file(&path); // picked: the box is done
                }
            }
            KeyCode::Char('u') if ctrl => self.narrow_tree(String::clear),
            KeyCode::Backspace => self.narrow_tree(|t| {
                t.pop();
            }),
            KeyCode::Char(c) if !ctrl && !k.modifiers.contains(KeyModifiers::ALT) => self.narrow_tree(|t| t.push(c)),
            _ => {}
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
        self.follow_cursor = false;
        Action::None
    }

    // ---- mouse ---------------------------------------------------------

    pub fn mouse(&mut self, m: MouseEvent) -> Action {
        self.splash &= matches!(m.kind, MouseEventKind::Moved);
        let at = Position { x: m.column, y: m.row };
        // the tree floats over the file: a click on it is the tree's
        let in_list = self.list_area.contains(at);
        let in_preview = !in_list && self.preview_area.contains(at);
        let on_divider = self.divider_x == Some(m.column) && self.main_area.contains(at);
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) if on_divider => self.dragging = true,
            MouseEventKind::Drag(MouseButton::Left) if self.dragging => {
                let w = self.main_area.width.max(1) as u32;
                // the edge dragged is the right one, but the left one of
                // a box on the right
                let x = match self.tree_side {
                    Side::Right => self.main_area.right().saturating_sub(m.column) as u32,
                    _ => m.column.saturating_sub(self.main_area.x) as u32 + 1,
                };
                self.sidebar_fixed = true;
                self.sidebar_pct = ((x * 100 / w) as u16).clamp(15, 70);
            }
            MouseEventKind::Up(MouseButton::Left) if self.dragging => self.dragging = false,
            // A click on the find map goes to that part of the file: to
            // what is found there, or the next below it.
            MouseEventKind::Down(MouseButton::Left) if self.map.is_some_and(|(rows, _)| rows.contains(at)) => {
                let (rows, per) = self.map.expect("checked");
                self.find.at = ((m.row - rows.y) as usize * per, 0);
                self.find_go(0);
            }
            MouseEventKind::Down(MouseButton::Left) if m.row == self.tab_row && !self.tabs.is_empty() => {
                if let Some(i) = self.tab_spots.iter().position(|spot| spot.contains(&m.column)) {
                    self.switch_tab(Some(i));
                }
            }
            MouseEventKind::Down(MouseButton::Left) if in_preview && m.row >= self.preview_top => {
                let line = self.preview_scroll + (m.row - self.preview_top) as usize;
                if self.editing {
                    let x = m.column.saturating_sub(self.text_x) as usize;
                    if let Some(editor) = self.editor() {
                        editor.go_to(line, x + editor.hscroll);
                    }
                    self.follow_editor();
                } else if let Some((path, _)) = self.selected().filter(|(p, _)| !p.is_dir()) {
                    self.line_cursor = Some(line);
                    self.follow_cursor = true;
                    self.visit(&path); // the pane stays: the click was aimed at this spot
                }
            }
            MouseEventKind::ScrollDown if in_preview => return self.scroll_preview(3),
            MouseEventKind::ScrollUp if in_preview => return self.scroll_preview(-3),
            MouseEventKind::ScrollDown if in_list => self.scroll_list(3),
            MouseEventKind::ScrollUp if in_list => self.scroll_list(-3),
            MouseEventKind::Down(MouseButton::Left) if in_list && m.row >= self.list_top => {
                // A double click opens: a folder, or the file to read.
                let again = self.clicked.take().is_some_and(|(when, row)| {
                    row == m.row && when.elapsed() < std::time::Duration::from_millis(450)
                });
                if again && !self.in_field() && self.line_cursor.is_none() && self.active.is_none() {
                    return self.dispatch(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), None);
                }
                self.clicked = Some((std::time::Instant::now(), m.row));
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
        let mut app = App::new(d.path().to_path_buf());
        app.start_search(Some("orders".into()));
        settle(&mut app);
        assert_eq!(app.hit_count, 3);
        assert_eq!(app.rows.len(), 5);
        assert_eq!(app.selected().unwrap().1, Some(1));
        app.key(key(KeyCode::Down));
        assert_eq!(app.selected().unwrap().1, Some(3));
        app.key(key(KeyCode::Down)); // skips the file heading
        assert!(app.selected().unwrap().0.ends_with("m/b.sql"));
        app.key(KeyEvent::new(KeyCode::Up, KeyModifiers::ALT));
        assert!(app.selected().unwrap().0.ends_with("a.sql"));
        app.key(KeyEvent::new(KeyCode::Down, KeyModifiers::ALT));
        // from the first file, Shift+Tab steps back to the files field
        app.key(KeyEvent::new(KeyCode::Up, KeyModifiers::ALT));
        app.key(key(KeyCode::BackTab));
        for c in "m/".chars() {
            app.key(key(KeyCode::Char(c)));
        }
        settle(&mut app);
        assert_eq!((app.query.text.as_str(), app.query.files.as_str(), app.hit_count), ("orders", "m/", 1));
        app.key(key(KeyCode::Esc));
        assert_eq!(app.mode, Mode::Browse);
        assert!(app.selected().unwrap().0.ends_with("m/b.sql"));
    }

    #[test]
    fn typing_reruns_and_enter_opens_at_the_hit() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("a.py"), "x\ny = enrich(df)\n").unwrap();
        let mut app = App::new(d.path().to_path_buf());
        app.start_search(None);
        for c in "enr".chars() {
            app.key(key(KeyCode::Char(c)));
        }
        settle(&mut app);
        // Enter goes into the file at the hit, Enter again types there;
        // Esc, then m takes it to micro
        assert!(matches!(app.key(key(KeyCode::Enter)), Action::None));
        assert!(!app.editing && app.line_cursor == Some(1));
        app.key(key(KeyCode::Enter));
        assert!(app.editing && app.line_cursor == Some(1));
        app.key(key(KeyCode::Esc));
        match app.key(key(KeyCode::Char('m'))) {
            Action::Open(t) => {
                assert_eq!(t.line, 2);
                assert_eq!(t.pattern.as_deref(), Some("(?i)enr"));
            }
            _ => panic!("expected Open"),
        }
    }

    #[test]
    fn editing_in_the_pane_saves_and_asks_before_losing_text() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("a.py");
        std::fs::write(&file, "x = 1\ny = 2\n").unwrap();
        std::fs::write(d.path().join("tabs.mk"), "a:\n\tb\n").unwrap();
        let mut app = App::new(d.path().to_path_buf());
        app.key(key(KeyCode::Enter)); // into a.py
        app.key(key(KeyCode::Down));
        app.key(key(KeyCode::Enter)); // type on line 2
        assert!(app.editing && app.tabs.len() == 1, "the edited file is a tab");
        assert!(!app.sidebar, "typing has the full width");
        app.key(key(KeyCode::End));
        app.key(key(KeyCode::Char('0')));
        assert!(app.tabs[0].dirty());
        // q is a letter while typing; Ctrl+Q asks, as does Ctrl+W
        app.key(key(KeyCode::Char('q')));
        assert!(matches!(app.key(ctrl('q')), Action::None));
        assert!(app.message.as_deref().is_some_and(|m| m.contains("unsaved")));
        app.key(key(KeyCode::Char('!')));
        app.key(ctrl('w'));
        assert!(app.editing && app.tabs.len() == 1, "not closed on the first Ctrl+W");
        app.key(key(KeyCode::Backspace));
        app.key(key(KeyCode::Esc));
        assert!(!app.sidebar, "still in the file: the pane stays aside");
        app.key(ctrl('s'));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "x = 1\ny = 20q\n");
        assert!(!app.tabs[0].dirty() && app.notice.as_deref() == Some("saved"));
        app.key(ctrl('w'));
        assert!(app.tabs.is_empty() && app.sidebar, "closed: back in the tree, with its pane");
        assert!(matches!(app.key(ctrl('q')), Action::Quit));
        // a file csf would not write back exactly goes to the editor program
        app.key(key(KeyCode::Down));
        app.key(key(KeyCode::Enter)); // into the file; Enter again would type
        assert!(matches!(app.key(key(KeyCode::Enter)), Action::Open(_)));
        assert!(app.notice.as_deref().is_some_and(|n| n.contains("tab characters")));
    }

    fn ctrl(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
    }

    #[test]
    fn ctrl_b_hides_the_pane_and_arrows_scroll_the_file() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("a.sql"), "1\n2\n3\n").unwrap();
        std::fs::write(d.path().join("b.sql"), "x\n").unwrap();
        let mut app = App::new(d.path().to_path_buf());
        app.key(ctrl('b'));
        assert!(!app.sidebar);
        app.key(key(KeyCode::Down));
        assert_eq!(app.tree_cursor, 0, "the tree stays put");
        assert_eq!(app.line_cursor, Some(1), "the arrows move through the file");
        app.key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::ALT));
        assert!(app.sidebar, "Alt+B works too, for tmux");
    }

    #[test]
    fn enter_picks_a_line_and_esc_or_q_goes_back_to_the_tree() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("a.sql"), "1\n2\n3\n4\n").unwrap();
        let mut app = App::new(d.path().to_path_buf());
        app.key(key(KeyCode::Right));
        assert_eq!(app.line_cursor, None, "the arrows stay in the tree");
        app.key(key(KeyCode::Enter));
        assert_eq!(app.line_cursor, Some(0));
        app.key(key(KeyCode::Left));
        assert_eq!(app.line_cursor, Some(0), "and in the file");
        app.key(key(KeyCode::Char('q')));
        assert_eq!(app.line_cursor, None, "q goes back to the tree");
        app.key(key(KeyCode::Enter));
        app.key(key(KeyCode::Char('d')));
        assert_eq!(app.line_cursor, Some(1), "d goes down half a page");
        app.key(key(KeyCode::Char('u')));
        // the keys of less: a page, the ends, a line
        for (c, line) in [(' ', 1), ('w', 0), ('f', 1), ('b', 0), ('e', 1), ('y', 0)] {
            app.key(key(KeyCode::Char(c)));
            assert_eq!(app.line_cursor, Some(line), "{c:?}");
        }
        app.key(key(KeyCode::Char('G'))); // the end: the screen holds it to the last line
        assert!(app.line_cursor >= Some(3));
        app.key(key(KeyCode::Char('g')));
        assert_eq!(app.line_cursor, Some(0));
        app.key(key(KeyCode::Char('/')));
        assert!(app.find.active && app.mode == Mode::Browse, "/ finds in the file, as in less");
        app.key(key(KeyCode::Esc));
        app.key(key(KeyCode::Down));
        app.key(key(KeyCode::Down));
        match app.key(key(KeyCode::Char('m'))) {
            Action::Open(t) => assert_eq!((t.line, t.pattern), (3, None)),
            _ => panic!("expected Open"),
        }
        app.key(key(KeyCode::Esc));
        assert_eq!(app.line_cursor, None, "Esc goes back to the tree");
        app.key(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT));
        assert_eq!(app.preview_scroll, 1, "shift+down scrolls");
        app.key(KeyEvent::new(KeyCode::Left, KeyModifiers::ALT));
        assert_eq!(app.sidebar_pct, 25);
    }

    #[test]
    fn ctrl_e_and_ctrl_f_swap_the_pane() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("m")).unwrap();
        std::fs::write(d.path().join("m/b.sql"), "orders\n").unwrap();
        let mut app = App::new(d.path().to_path_buf());
        app.key(ctrl('b'));
        app.key(KeyEvent::new(KeyCode::Char('f'), KeyModifiers::ALT));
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
    fn moving_into_results_takes_the_keyboard_from_the_box() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("a.sql"), "orders\nx\norders\norders\n").unwrap();
        let mut app = App::new(d.path().to_path_buf());
        app.start_search(Some("orders".into()));
        settle(&mut app);
        app.key(key(KeyCode::Down));
        assert!(!app.typing);
        app.key(key(KeyCode::Char('j')));
        assert_eq!((app.query.text.as_str(), app.selected().unwrap().1), ("orders", Some(4)));
        app.key(KeyEvent::new(KeyCode::Char('f'), KeyModifiers::ALT));
        assert!(app.typing);
        assert_eq!(app.selected().unwrap().1, Some(4), "the results stay as they were");
    }

    #[test]
    fn tab_walks_down_through_fields_and_files_and_shift_tab_back() {
        let d = tempfile::tempdir().unwrap();
        for f in ["a.sql", "b.sql", "c.sql"] {
            std::fs::write(d.path().join(f), "orders\n").unwrap();
        }
        let mut app = App::new(d.path().to_path_buf());
        app.start_search(Some("orders".into()));
        settle(&mut app);
        let at = |app: &App| app.selected().unwrap().0.file_name().unwrap().to_string_lossy().into_owned();
        app.key(key(KeyCode::Tab));
        assert!(app.typing && app.in_files, "files field");
        app.key(key(KeyCode::Tab));
        assert!(!app.typing && at(&app) == "a.sql", "results, first file");
        app.key(key(KeyCode::Tab));
        app.key(key(KeyCode::Tab));
        app.key(key(KeyCode::Tab));
        assert_eq!(at(&app), "c.sql", "stays on the last file");
        app.key(key(KeyCode::BackTab));
        app.key(key(KeyCode::BackTab));
        assert!(!app.typing && at(&app) == "a.sql");
        app.key(key(KeyCode::BackTab));
        assert!(app.typing && app.in_files, "back in the files field");
        app.key(key(KeyCode::BackTab));
        assert!(app.typing && !app.in_files, "back in the search text");
        app.key(key(KeyCode::Char('j')));
        assert_eq!(app.query.text, "ordersj");
    }

    #[test]
    fn ctrl_shift_p_filters_the_tree_and_enter_opens_a_tab() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("src/sales")).unwrap();
        std::fs::write(d.path().join("src/sales/input.py"), "x\n").unwrap();
        std::fs::write(d.path().join("src/sales/notes.md"), "x\n").unwrap();
        std::fs::write(d.path().join("readme.md"), "x\n").unwrap();
        let mut app = App::new(d.path().to_path_buf());
        app.key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::ALT));
        assert!(app.palette.is_some(), "Ctrl+Shift+P, sent as Alt+P, is the commands");
        app.key(key(KeyCode::Esc));
        app.key(ctrl('p'));
        for c in "md".chars() {
            app.key(key(KeyCode::Char(c)));
        }
        assert!(app.selected().unwrap().0.ends_with("src/sales/notes.md"), "the first hit shows");
        app.key(key(KeyCode::Down));
        assert!(app.filtering && app.selected().unwrap().0.ends_with("readme.md"), "↓ chooses, still in the field");
        app.key(key(KeyCode::Enter));
        assert_eq!((app.tabs.len(), app.active, app.sidebar), (1, Some(0), false), "opened as a tab, full width");
        app.key(ctrl('p'));
        assert!(app.filtering && app.tree_filter.is_empty() && app.sidebar && app.active.is_none());
    }

    #[test]
    fn new_rename_and_delete_from_the_tree() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("src")).unwrap();
        std::fs::write(d.path().join("src/a.py"), "x\n").unwrap();
        let mut app = App::new(d.path().to_path_buf());
        let type_in = |app: &mut App, text: &str| {
            for c in text.chars() {
                app.key(key(KeyCode::Char(c)));
            }
            app.key(key(KeyCode::Enter))
        };
        // on the folder: a new file in it, open to type in
        app.key(ctrl('n'));
        type_in(&mut app, "deep/b.py");
        assert!(d.path().join("src/deep/b.py").is_file() && app.editing);
        assert_eq!(app.tree.entries[app.tree_cursor].name, "b.py");
        // from that tab: a new one beside it; a name that is taken is refused
        app.key(ctrl('n'));
        type_in(&mut app, "b.py");
        assert!(app.message.as_deref().is_some_and(|m| m.contains("there already")));
        app.key(key(KeyCode::Esc));
        app.key(key(KeyCode::Esc));
        assert!(app.in_tree());
        // r: the name is there to change; the tab follows the file
        app.key(key(KeyCode::Char('r')));
        app.key(ctrl('u'));
        type_in(&mut app, "c.py");
        assert!(d.path().join("src/deep/c.py").is_file() && !d.path().join("src/deep/b.py").exists());
        assert!(app.tabs[0].path.ends_with("c.py"));
        assert_eq!(app.tree.entries[app.tree_cursor].name, "c.py");
        // Delete asks, Delete again deletes and closes the tab
        app.key(key(KeyCode::Delete));
        assert!(d.path().join("src/deep/c.py").exists(), "asked first");
        app.key(key(KeyCode::Backspace));
        assert!(d.path().join("src/deep/c.py").exists(), "Backspace alone does not delete");
        app.key(key(KeyCode::Delete));
        app.key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::SHIFT));
        assert!(!d.path().join("src/deep/c.py").exists() && app.tabs.is_empty());
    }

    #[test]
    fn a_double_click_opens_a_folder_and_goes_into_a_file() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("m")).unwrap();
        std::fs::write(d.path().join("m/b.sql"), "x").unwrap();
        let mut app = App::new(d.path().to_path_buf());
        (app.list_area, app.list_top) = (Rect::new(0, 0, 20, 10), 1);
        let click = |app: &mut App, row: u16| {
            app.mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: 3, row, modifiers: KeyModifiers::NONE });
        };
        click(&mut app, 1);
        assert_eq!(app.tree.entries.len(), 1, "one click only selects");
        click(&mut app, 1);
        assert_eq!(app.tree.entries.len(), 2, "the second opens the folder");
        click(&mut app, 2);
        click(&mut app, 2);
        assert_eq!(app.line_cursor, Some(0), "and on a file goes into it");
    }

    #[test]
    fn tabs_open_switch_remember_and_close() {
        let d = tempfile::tempdir().unwrap();
        for f in ["a.sql", "b.sql", "c.sql"] {
            std::fs::write(d.path().join(f), "1\n2\n3\n4\n").unwrap();
        }
        let mut app = App::new(d.path().to_path_buf());
        let shown = |app: &App| app.selected().unwrap().0.file_name().unwrap().to_string_lossy().into_owned();
        let ctrl_page = |code| KeyEvent::new(code, KeyModifiers::CONTROL);
        app.key(key(KeyCode::Char('t'))); // keep a.sql: the keyboard stays in the tree
        assert_eq!((app.tabs.len(), app.active), (1, None));
        app.key(key(KeyCode::Char(']'))); // to the tab
        assert_eq!(app.active, Some(0));
        app.key(key(KeyCode::Down)); // a tab has the keyboard: this moves in the file
        app.key(key(KeyCode::Down));
        assert_eq!((app.line_cursor, app.tree_cursor), (Some(2), 0));
        assert_eq!(app.position(), Some((3, None)));
        app.key(key(KeyCode::Esc)); // out of the file is the tree, which shows the preview
        assert_eq!((app.active, app.line_cursor), (None, None));
        app.key(KeyEvent::new(KeyCode::Right, KeyModifiers::CONTROL)); // sideways into the first tab
        assert_eq!(app.active, Some(0));
        app.key(KeyEvent::new(KeyCode::Right, KeyModifiers::CONTROL));
        assert_eq!(app.active, Some(0), "no tab further right");
        app.key(KeyEvent::new(KeyCode::Left, KeyModifiers::CONTROL));
        assert_eq!(app.active, None, "left of the first tab is the tree");
        app.key(key(KeyCode::Down));
        assert_eq!(shown(&app), "b.sql");
        app.key(key(KeyCode::Char('t')));
        assert_eq!(app.tabs.len(), 2);
        app.key(KeyEvent::new(KeyCode::Char('1'), KeyModifiers::ALT));
        assert_eq!((shown(&app).as_str(), app.line_cursor), ("a.sql", Some(2)), "a tab remembers its place");
        app.key(ctrl_page(KeyCode::Tab));
        assert_eq!(shown(&app), "b.sql");
        app.key(ctrl_page(KeyCode::Tab));
        assert_eq!(app.active, None, "round to the preview");
        app.key(ctrl_page(KeyCode::PageUp));
        assert_eq!(app.active, Some(1));
        app.key(ctrl('w'));
        assert_eq!((app.tabs.len(), app.active), (1, Some(0)), "closing goes to the tab on the left");
        match app.key(key(KeyCode::Char('m'))) {
            Action::Open(t) => assert!(t.path.ends_with("a.sql") && t.line == 3),
            _ => panic!("m on a tab opens that file at the cursor in the editor program"),
        }
        app.key(ctrl('w'));
        assert_eq!((app.tabs.len(), app.active), (0, None));
    }

    #[test]
    fn ctrl_f_finds_in_the_file_reading_and_typing() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("a.py"), "a\nfoo\nb\nfoo x\n").unwrap();
        let mut app = App::new(d.path().to_path_buf());
        app.key(ctrl('f'));
        assert!(app.filtering && !app.find.active, "in the tree Ctrl+F is the tree's filter");
        app.key(key(KeyCode::Esc));
        app.key(key(KeyCode::Tab));
        assert!(app.sidebar && app.line_cursor == Some(0), "Tab goes into the file, the box stays");
        app.key(key(KeyCode::Tab));
        assert!(app.line_cursor.is_none(), "and Tab comes back");
        app.key(key(KeyCode::Enter));
        app.key(key(KeyCode::Backspace));
        assert!(app.line_cursor.is_none() && app.sidebar, "Backspace goes back too");
        app.key(key(KeyCode::Enter));
        app.key(ctrl('f'));
        assert!(app.find.active && app.line_cursor == Some(0), "in the file it finds in the file");
        for c in "foo".chars() {
            app.key(key(KeyCode::Char(c)));
        }
        assert_eq!((app.line_cursor, app.find.count), (Some(1), (1, 2)));
        app.key(key(KeyCode::Enter));
        assert_eq!(app.line_cursor, Some(3));
        app.key(key(KeyCode::Enter));
        assert_eq!(app.line_cursor, Some(1), "round to the first");
        app.key(key(KeyCode::Esc));
        assert!(!app.find.active && app.line_cursor == Some(1), "Esc leaves the cursor there");
        app.key(key(KeyCode::Enter)); // typing
        app.key(ctrl('f'));
        app.key(key(KeyCode::Char('x')));
        assert_eq!(app.tabs[0].editor.as_ref().unwrap().cursor(), (3, 4));
        assert!(!app.tabs[0].dirty(), "the letters went to the field, not the file");
        app.key(ctrl('s'));
        assert!(!app.find.active && app.editing, "a command ends the find");
        app.key(ctrl('f'));
        app.key(key(KeyCode::Char('b')));
        app.key(ctrl('f'));
        assert!(!app.find.active && !app.editing && app.sidebar, "Ctrl+F again is the search pane");
        assert_eq!((app.mode, app.query.text.as_str(), app.typing), (Mode::Search, "b", true));
    }

    #[test]
    fn the_pane_steps_aside_in_a_file_and_ctrl_o_goes_between_two_files() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("a.py"), "1\n2\n3\n").unwrap();
        std::fs::write(d.path().join("b.py"), "1\n2\n3\n").unwrap();
        let mut app = App::new(d.path().to_path_buf());
        let at = |app: &App| (app.selected().unwrap().0.file_name().unwrap().to_owned(), app.line_cursor);
        app.key(key(KeyCode::Enter));
        assert!(!app.sidebar, "in a.py: full width");
        app.key(key(KeyCode::Down));
        app.key(key(KeyCode::Esc));
        assert!(app.sidebar && app.line_cursor.is_none(), "back in the tree, with its pane");
        app.key(key(KeyCode::Down));
        app.key(key(KeyCode::Enter));
        app.key(ctrl('o'));
        assert_eq!(at(&app), ("a.py".into(), Some(1)), "the file before, on the line it was left at");
        assert!(!app.sidebar);
        app.key(ctrl('o'));
        assert_eq!(at(&app), ("b.py".into(), Some(0)));
        app.key(key(KeyCode::Esc));
        app.key(key(KeyCode::Up));
        app.key(ctrl('o'));
        assert_eq!(at(&app), ("b.py".into(), Some(0)), "from the tree: the file left last");
    }

    #[test]
    fn slash_filters_the_tree_and_esc_brings_it_back() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("src/sales")).unwrap();
        std::fs::write(d.path().join("src/sales/input.py"), "x\n").unwrap();
        std::fs::write(d.path().join("src/sales/notes.md"), "x\n").unwrap();
        std::fs::write(d.path().join("readme.md"), "x\n").unwrap();
        let mut app = App::new(d.path().to_path_buf());
        let names = |app: &App| app.tree.entries.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
        app.key(key(KeyCode::Char('/')));
        for c in "sales py".chars() {
            app.key(key(KeyCode::Char(c)));
        }
        assert_eq!(names(&app), ["src/sales", "input.py"]);
        assert!(app.selected().unwrap().0.ends_with("input.py"), "on the first file");
        app.key(key(KeyCode::Tab));
        assert!(!app.filtering, "Tab goes down into the tree");
        app.key(key(KeyCode::Char('k')));
        assert_eq!((app.tree_cursor, app.tree_filter.as_str()), (0, "sales py"), "letters move again");
        app.key(key(KeyCode::Char('j')));
        app.key(key(KeyCode::Esc));
        assert_eq!(names(&app), ["src/sales", "input.py", "notes.md", "readme.md"]);
        assert_eq!(app.tree.entries[app.tree_cursor].name, "input.py", "still on the file");
    }

    #[test]
    fn browse_right_opens_left_closes_and_goes_up() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("m")).unwrap();
        std::fs::write(d.path().join("m/b.sql"), "x").unwrap();
        let mut app = App::new(d.path().to_path_buf());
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

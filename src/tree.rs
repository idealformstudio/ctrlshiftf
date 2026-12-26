//! The folder as a flat list of visible rows. Expanding a folder inserts its
//! children right after it; collapsing removes everything deeper below it.
//! A filter narrows it to the files that pass, every folder above them open.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use ignore::WalkBuilder;

use crate::search::path_matches;

/// Files a filter looks through at most.
const MAX_FILES: usize = 100_000;

#[derive(Debug, Clone)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub depth: usize,
    pub dir: bool,
    pub expanded: bool,
}

pub struct Tree {
    pub root: PathBuf,
    pub entries: Vec<Entry>,
    pub hidden: bool,
    /// Under a filter: the files it lets through and the folders above them.
    kept: Option<HashSet<PathBuf>>,
    /// Every file under the root, listed once per filter and then narrowed.
    files: Vec<PathBuf>,
}

/// The children of `dir`, folders first, each group by name. Respects
/// .gitignore (and the ignore files of parent folders); `.git` never shows.
/// A folder that holds nothing but one folder is one row with it: `a/b/c`.
pub fn children(dir: &Path, depth: usize, hidden: bool) -> Vec<Entry> {
    let mut out = list(dir, depth, hidden);
    for e in out.iter_mut().filter(|e| e.dir) {
        while let Some(only) = only_folder(&e.path, hidden) {
            e.name = format!("{}/{}", e.name, only.name);
            e.path = only.path;
        }
    }
    out
}

/// The one folder that is all `dir` holds, if that is so.
fn only_folder(dir: &Path, hidden: bool) -> Option<Entry> {
    // Most folders hold more than one thing: see that cheaply first.
    if std::fs::read_dir(dir).ok()?.take(2).count() != 1 {
        return None;
    }
    let mut kids = list(dir, 0, hidden);
    (kids.len() == 1 && kids[0].dir).then(|| kids.remove(0))
}

fn list(dir: &Path, depth: usize, hidden: bool) -> Vec<Entry> {
    let mut out: Vec<Entry> = WalkBuilder::new(dir)
        .max_depth(Some(1))
        .hidden(!hidden)
        .filter_entry(|e| e.file_name() != ".git")
        .build()
        .filter_map(Result::ok)
        .filter(|e| e.depth() == 1)
        .map(|e| Entry {
            name: e.file_name().to_string_lossy().into_owned(),
            dir: e.file_type().is_some_and(|t| t.is_dir()),
            path: e.into_path(),
            depth,
            expanded: false,
        })
        .collect();
    out.sort_by(|a, b| {
        b.dir
            .cmp(&a.dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
}

impl Tree {
    pub fn new(root: PathBuf, hidden: bool) -> Self {
        let entries = children(&root, 0, hidden);
        Tree { root, entries, hidden, kept: None, files: vec![] }
    }

    fn kids(&self, dir: &Path, depth: usize) -> Vec<Entry> {
        let mut out = children(dir, depth, self.hidden);
        if let Some(kept) = &self.kept {
            out.retain(|e| kept.contains(&e.path));
        }
        out
    }

    /// Narrow the tree to the files `filter` lets through, read like the
    /// search's files field, with every folder on the way open. An empty
    /// filter brings the whole tree back, folders closed.
    pub fn filter(&mut self, filter: &str) {
        if filter.trim().is_empty() {
            (self.kept, self.files) = (None, vec![]);
            self.entries = self.kids(&self.root, 0);
            return;
        }
        if self.files.is_empty() {
            self.files = WalkBuilder::new(&self.root)
                .hidden(!self.hidden)
                .filter_entry(|e| e.file_name() != ".git")
                .build()
                .filter_map(Result::ok)
                .filter(|e| e.file_type().is_some_and(|t| t.is_file()))
                .map(|e| e.into_path())
                .take(MAX_FILES)
                .collect();
        }
        let (files, root) = (std::mem::take(&mut self.files), self.root.clone());
        self.keep(files.iter().filter(|file| {
            let rel = file.strip_prefix(&root).unwrap_or(file);
            path_matches(filter, &rel.to_string_lossy())
        }));
        self.files = files;
    }

    /// Show only these files, with the folders above them open.
    pub fn keep<'a>(&mut self, files: impl Iterator<Item = &'a PathBuf>) {
        let mut kept = HashSet::new();
        for file in files {
            kept.extend(file.ancestors().take_while(|p| *p != self.root).map(Path::to_path_buf));
        }
        self.kept = Some(kept);
        self.entries = self.kids(&self.root, 0);
        let mut i = 0;
        while i < self.entries.len() {
            self.expand(i);
            i += 1;
        }
    }

    /// Show a folder's children under it. False if not a closed folder.
    pub fn expand(&mut self, i: usize) -> bool {
        let Some(e) = self.entries.get(i) else { return false };
        if !e.dir || e.expanded {
            return false;
        }
        let kids = self.kids(&e.path, e.depth + 1);
        self.entries[i].expanded = true;
        self.entries.splice(i + 1..i + 1, kids);
        true
    }

    /// Hide a folder's children. False if not an open folder.
    pub fn collapse(&mut self, i: usize) -> bool {
        let Some(e) = self.entries.get(i) else { return false };
        if !e.dir || !e.expanded {
            return false;
        }
        let depth = e.depth;
        let end = self.entries[i + 1..]
            .iter()
            .position(|x| x.depth <= depth)
            .map_or(self.entries.len(), |p| i + 1 + p);
        self.entries.drain(i + 1..end);
        self.entries[i].expanded = false;
        true
    }

    /// The row of the folder that contains row `i`.
    pub fn parent(&self, i: usize) -> Option<usize> {
        let depth = self.entries.get(i)?.depth;
        (0..i).rev().find(|&j| self.entries[j].depth < depth)
    }

    /// Open the folders down to `path` and return its row.
    pub fn reveal(&mut self, path: &Path) -> Option<usize> {
        let rel = path.strip_prefix(&self.root).ok()?;
        let mut at: Option<usize> = None;
        let mut prefix = self.root.clone();
        for part in rel.components() {
            prefix.push(part);
            if let Some(i) = at {
                self.expand(i);
            }
            let (from, depth) = match at {
                Some(i) => (i + 1, self.entries[i].depth + 1),
                None => (0, 0),
            };
            let found = self.entries[from..]
                .iter()
                .take_while(|e| e.depth >= depth)
                .position(|e| e.depth == depth && e.path == prefix);
            // A folder inside a longer row (`a/b/c`) has no row of its own.
            if let Some(found) = found {
                at = Some(from + found);
            }
        }
        at.filter(|&i| self.entries[i].path == path)
    }

    /// Show or hide dotfiles, keeping open folders open.
    pub fn toggle_hidden(&mut self) {
        self.hidden = !self.hidden;
        self.refresh();
    }

    /// List the folders again, those that were open still open: files
    /// come and go while csf is running.
    pub fn refresh(&mut self) {
        let open: HashSet<PathBuf> = self
            .entries
            .iter()
            .filter(|e| e.expanded)
            .map(|e| e.path.clone())
            .collect();
        self.files.clear();
        self.entries = self.kids(&self.root, 0);
        let mut i = 0;
        while i < self.entries.len() {
            if open.contains(&self.entries[i].path) {
                self.expand(i);
            }
            i += 1;
        }
    }

    /// Columns that show nine rows in ten in full, indent and marker
    /// included: the odd long name does not get to set the pane's width.
    pub fn name_width(&self) -> usize {
        let mut widths: Vec<usize> = self.entries.iter().map(|e| e.depth * 2 + 2 + e.name.chars().count()).collect();
        widths.sort_unstable();
        widths.get((widths.len() * 9).div_ceil(10).saturating_sub(1)).copied().unwrap_or(0)
    }

    pub fn index_of(&self, path: &Path) -> Option<usize> {
        self.entries.iter().position(|e| e.path == path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn fixture() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        fs::create_dir_all(p.join("src/inner")).unwrap();
        fs::create_dir(p.join(".git")).unwrap();
        fs::write(p.join("src/inner/deep.py"), "x").unwrap();
        fs::write(p.join("src/main.py"), "x").unwrap();
        fs::write(p.join("Zed.md"), "x").unwrap();
        fs::write(p.join("apple.txt"), "x").unwrap();
        fs::write(p.join("skip.log"), "x").unwrap();
        fs::write(p.join(".gitignore"), "*.log\n").unwrap();
        d
    }

    fn names(t: &Tree) -> Vec<String> {
        t.entries
            .iter()
            .map(|e| format!("{}{}", "  ".repeat(e.depth), e.name))
            .collect()
    }

    #[test]
    fn folders_first_ignored_and_hidden_left_out() {
        let d = fixture();
        let t = Tree::new(d.path().to_path_buf(), false);
        assert_eq!(names(&t), ["src", "apple.txt", "Zed.md"]);
    }

    #[test]
    fn expand_and_collapse_in_place() {
        let d = fixture();
        let mut t = Tree::new(d.path().to_path_buf(), false);
        assert!(t.expand(0));
        assert!(t.expand(1));
        assert_eq!(
            names(&t),
            ["src", "  inner", "    deep.py", "  main.py", "apple.txt", "Zed.md"]
        );
        assert_eq!(t.parent(2), Some(1));
        assert_eq!(t.parent(3), Some(0));
        assert!(t.collapse(0));
        assert_eq!(names(&t), ["src", "apple.txt", "Zed.md"]);
        assert!(!t.collapse(0));
    }

    #[test]
    fn reveal_opens_the_way_down() {
        let d = fixture();
        let mut t = Tree::new(d.path().to_path_buf(), false);
        let i = t.reveal(&d.path().join("src/inner/deep.py")).unwrap();
        assert_eq!(t.entries[i].name, "deep.py");
        assert_eq!(t.reveal(&d.path().join("nope")), None);
    }

    #[test]
    fn filter_keeps_matching_files_with_their_folders_open() {
        let d = fixture();
        let mut t = Tree::new(d.path().to_path_buf(), false);
        t.filter("py !main");
        assert_eq!(names(&t), ["src", "  inner", "    deep.py"]);
        assert!(t.collapse(0) && t.expand(0), "a folder opens on its kept files only");
        assert_eq!(names(&t), ["src", "  inner"]);
        t.filter("nothing");
        assert!(t.entries.is_empty());
        t.filter(" ");
        assert_eq!(names(&t), ["src", "apple.txt", "Zed.md"]);
    }

    #[test]
    fn name_width_follows_the_open_folders_not_the_longest_name() {
        let d = fixture();
        for i in 0..8 {
            fs::write(d.path().join(format!("f{i}.txt")), "x").unwrap();
        }
        fs::write(d.path().join("a_name_far_longer_than_all_the_others.txt"), "x").unwrap();
        let mut t = Tree::new(d.path().to_path_buf(), false);
        assert_eq!(t.name_width(), 2 + "apple.txt".len(), "the one long name is left out");
        t.expand(0);
        t.expand(1);
        assert!(t.name_width() >= 4 + "main.py".len(), "deeper rows count with their indent");
    }

    #[test]
    fn a_chain_of_single_folders_is_one_row() {
        let d = fixture();
        fs::create_dir_all(d.path().join("lib/core/util")).unwrap();
        fs::write(d.path().join("lib/core/util/io.py"), "x").unwrap();
        fs::write(d.path().join("lib/core/util/os.py"), "x").unwrap();
        let mut t = Tree::new(d.path().to_path_buf(), false);
        assert_eq!(names(&t)[0], "lib/core/util");
        let i = t.reveal(&d.path().join("lib/core/util/os.py")).unwrap();
        assert_eq!(names(&t)[..3], ["lib/core/util", "  io.py", "  os.py"]);
        assert_eq!((i, t.parent(i)), (2, Some(0)));
        assert_eq!(t.reveal(&d.path().join("lib/core")), None, "no row of its own");
    }

    #[test]
    fn hidden_toggle_keeps_open_folders() {
        let d = fixture();
        let mut t = Tree::new(d.path().to_path_buf(), false);
        t.expand(0);
        t.toggle_hidden();
        assert_eq!(names(&t)[..3], ["src", "  inner", "  main.py"]);
        assert!(names(&t).contains(&".gitignore".to_string()));
        assert!(!names(&t).contains(&".git".to_string()));
    }
}

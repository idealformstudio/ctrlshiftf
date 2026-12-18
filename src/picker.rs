//! The file picker: every file under the root, narrowed as you type, with
//! the same words, globs and `!` as the search's files field.

use std::path::Path;

use ignore::WalkBuilder;

use crate::search::path_matches;

/// Files listed at most; beyond this a repo is searched, not picked from.
const MAX_FILES: usize = 100_000;

pub struct Picker {
    /// Paths relative to the root, `/`-separated.
    files: Vec<String>,
    pub query: String,
    /// Indexes into `files`, best first.
    matches: Vec<usize>,
    pub cursor: usize,
    pub offset: usize,
}

impl Picker {
    pub fn new(root: &Path, hidden: bool) -> Self {
        let files = WalkBuilder::new(root)
            .hidden(!hidden)
            .filter_entry(|e| e.file_name() != ".git")
            .build()
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_some_and(|t| t.is_file()))
            .filter_map(|e| e.path().strip_prefix(root).ok().map(|p| p.to_string_lossy().into_owned()))
            .take(MAX_FILES)
            .collect();
        Self::from_files(files)
    }

    fn from_files(mut files: Vec<String>) -> Self {
        files.sort();
        let mut picker = Picker { files, query: String::new(), matches: vec![], cursor: 0, offset: 0 };
        picker.narrow();
        picker
    }

    pub fn edit(&mut self, f: impl FnOnce(&mut String)) {
        f(&mut self.query);
        self.narrow();
    }

    /// Files the query lets through, read like the search's files field.
    /// Those with the last plain word in the file's own name come first,
    /// then shorter paths.
    fn narrow(&mut self) {
        let query = self.query.to_lowercase();
        let name_word =
            query.split_whitespace().filter(|w| !w.starts_with('!') && !w.contains('*')).next_back().unwrap_or("");
        let mut found: Vec<(bool, usize, usize)> = self
            .files
            .iter()
            .enumerate()
            .filter(|(_, file)| path_matches(&query, file))
            .map(|(i, file)| {
                let name = file.rsplit('/').next().unwrap_or(file).to_lowercase();
                (!name.contains(name_word), file.len(), i)
            })
            .collect();
        if !query.trim().is_empty() {
            found.sort();
        }
        self.matches = found.into_iter().map(|(_, _, i)| i).collect();
        self.cursor = 0;
        self.offset = 0;
    }

    pub fn move_by(&mut self, by: isize) {
        let last = self.matches.len().saturating_sub(1);
        self.cursor = self.cursor.saturating_add_signed(by).min(last);
    }

    pub fn len(&self) -> usize {
        self.matches.len()
    }

    pub fn total(&self) -> usize {
        self.files.len()
    }

    pub fn get(&self, row: usize) -> Option<&str> {
        self.matches.get(row).map(|&i| self.files[i].as_str())
    }

    pub fn selected(&self) -> Option<&str> {
        self.get(self.cursor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picker() -> Picker {
        Picker::from_files(
            ["src/config/loader.py", "src/sales/input_function.py", "docs/config.md", "tests/test_loader.py"]
                .map(String::from)
                .to_vec(),
        )
    }

    fn names(p: &Picker) -> Vec<&str> {
        (0..p.len()).filter_map(|i| p.get(i)).collect()
    }

    #[test]
    fn empty_query_lists_everything_in_order() {
        assert_eq!(names(&picker())[0], "docs/config.md");
        assert_eq!(picker().len(), 4);
    }

    #[test]
    fn words_in_any_order_all_have_to_match() {
        let mut p = picker();
        p.edit(|q| q.push_str("py sales"));
        assert_eq!(names(&p), ["src/sales/input_function.py"]);
        p.edit(|q| *q = "CONFIG".into());
        assert_eq!(names(&p), ["docs/config.md", "src/config/loader.py"], "name match first");
        p.edit(|q| *q = "*.py !test".into());
        assert_eq!(names(&p), ["src/config/loader.py", "src/sales/input_function.py"]);
        p.edit(|q| *q = "nothing".into());
        assert_eq!(p.selected(), None);
    }

    #[test]
    fn cursor_stays_in_the_list() {
        let mut p = picker();
        p.move_by(10);
        assert_eq!(p.cursor, 3);
        p.move_by(-10);
        assert_eq!(p.cursor, 0);
    }
}

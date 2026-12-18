//! Search in files with ripgrep's engine, in a background thread. Every new
//! query gets a generation number; a running search stops as soon as a newer
//! one is asked for, and results arrive one file at a time.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use grep_regex::RegexMatcherBuilder;
use grep_searcher::sinks::UTF8;
use grep_searcher::{BinaryDetection, SearcherBuilder};
use ignore::WalkBuilder;

/// Hits kept per file, and in all, before the search stops.
const MAX_PER_FILE: usize = 500;
const MAX_TOTAL: usize = 20_000;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Query {
    pub text: String,
    /// Which files to search: words that must all match the path, `!word`
    /// for ones that must not. A word with `*` is a glob over the whole
    /// path (`*.py`); a plain word only has to be in it (`gold/`).
    pub files: String,
    /// Match case exactly; off means smart case (exact only with capitals).
    pub case: bool,
    pub word: bool,
    pub regex: bool,
}

impl Query {
    /// Is `path` (relative, `/`-separated) one the files field lets through?
    pub fn wants(&self, path: &str) -> bool {
        path_matches(&self.files, path)
    }

    fn insensitive(&self) -> bool {
        !self.case && !self.text.chars().any(char::is_uppercase)
    }

    /// The same search as a regex: for highlighting, and for the editor.
    pub fn pattern(&self) -> String {
        let mut p = if self.regex { self.text.clone() } else { regex::escape(&self.text) };
        if self.word {
            p = format!(r"\b(?:{p})\b");
        }
        if self.insensitive() {
            p = format!("(?i){p}");
        }
        p
    }

    pub fn regex(&self) -> Option<regex::Regex> {
        if self.text.is_empty() {
            return None;
        }
        regex::Regex::new(&self.pattern()).ok()
    }
}

/// Does `path` pass `filter`? The filter is words that must all match the
/// path, ignoring case: a plain word has to be in it (`gold/`), a word with
/// `*` is a glob over the whole path (`*.py`), `!word` must not match. The
/// files field and the file picker both read their text this way.
pub fn path_matches(filter: &str, path: &str) -> bool {
    let path = path.to_lowercase();
    let hit = |word: &str| if word.contains('*') { glob(word, &path) } else { path.contains(word) };
    filter.to_lowercase().split_whitespace().all(|word| match word.strip_prefix('!') {
        Some(not) => not.is_empty() || !hit(not),
        None => hit(word),
    })
}

/// Does `path` match `pattern`, where `*` stands for any run of characters?
/// `*.py` matches at any depth; `src/*.py` must start with `src/`.
fn glob(pattern: &str, path: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or("");
    let Some(mut rest) = path.strip_prefix(first) else { return false };
    let mut parts = parts.peekable();
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            return rest.ends_with(part);
        }
        match rest.find(part) {
            Some(i) => rest = &rest[i + part.len()..],
            None => return false,
        }
    }
    rest.is_empty()
}

#[derive(Debug, Clone)]
pub struct Hit {
    pub line: usize,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct FileHits {
    pub path: PathBuf,
    pub hits: Vec<Hit>,
}

pub enum Msg {
    File(u64, FileHits),
    /// Finished; true when it stopped at the limit.
    Done(u64, bool),
    Error(u64, String),
}

struct Job {
    generation: u64,
    root: PathBuf,
    query: Query,
    hidden: bool,
}

pub struct Searcher {
    tx: Sender<Job>,
    pub rx: Receiver<Msg>,
    current: Arc<AtomicU64>,
}

impl Searcher {
    pub fn new() -> Self {
        let (tx, jobs) = mpsc::channel::<Job>();
        let (out, rx) = mpsc::channel();
        let current = Arc::new(AtomicU64::new(0));
        let cur = current.clone();
        thread::spawn(move || {
            while let Ok(mut job) = jobs.recv() {
                while let Ok(newer) = jobs.try_recv() {
                    job = newer;
                }
                let generation = job.generation;
                let stale = || cur.load(Ordering::SeqCst) != generation;
                let result = search(&job.root, &job.query, job.hidden, &stale, |f| {
                    let _ = out.send(Msg::File(generation, f));
                });
                let _ = out.send(match result {
                    Ok(truncated) => Msg::Done(generation, truncated),
                    Err(e) => Msg::Error(generation, e),
                });
            }
        });
        Searcher { tx, rx, current }
    }

    /// Start a search; any older one stops. An empty query only stops.
    pub fn start(&self, generation: u64, root: &Path, query: &Query, hidden: bool) {
        self.current.store(generation, Ordering::SeqCst);
        if !query.text.is_empty() {
            let _ = self.tx.send(Job {
                generation,
                root: root.to_path_buf(),
                query: query.clone(),
                hidden,
            });
        }
    }
}

/// Walk `root` and search every file, handing over each file with hits.
/// Ok(true) when it stopped at the limit; returns early once `stale`.
pub fn search(
    root: &Path,
    query: &Query,
    hidden: bool,
    stale: &dyn Fn() -> bool,
    mut emit: impl FnMut(FileHits),
) -> Result<bool, String> {
    let matcher = RegexMatcherBuilder::new()
        .case_smart(!query.case)
        .word(query.word)
        .fixed_strings(!query.regex)
        .build(&query.text)
        .map_err(|e| e.to_string())?;
    let mut searcher = SearcherBuilder::new()
        .binary_detection(BinaryDetection::quit(b'\x00'))
        .line_number(true)
        .build();
    let mut total = 0;
    let walk = WalkBuilder::new(root)
        .hidden(!hidden)
        .filter_entry(|e| e.file_name() != ".git")
        .sort_by_file_path(|a, b| a.cmp(b))
        .build();
    for entry in walk.filter_map(Result::ok) {
        if stale() {
            return Ok(false);
        }
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let rel = entry.path().strip_prefix(root).unwrap_or(entry.path());
        if !query.wants(&rel.to_string_lossy()) {
            continue;
        }
        let mut hits = Vec::new();
        let _ = searcher.search_path(
            &matcher,
            entry.path(),
            UTF8(|line, text| {
                hits.push(Hit {
                    line: line as usize,
                    text: text.trim_end_matches(['\n', '\r']).replace('\t', "    "),
                });
                Ok(hits.len() < MAX_PER_FILE)
            }),
        );
        if hits.is_empty() {
            continue;
        }
        total += hits.len();
        emit(FileHits { path: entry.into_path(), hits });
        if total >= MAX_TOTAL {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn run(root: &Path, q: Query) -> Vec<(String, Vec<usize>)> {
        let mut out = vec![];
        search(root, &q, false, &|| false, |f| {
            let name = f.path.strip_prefix(root).unwrap().display().to_string();
            out.push((name, f.hits.iter().map(|h| h.line).collect()));
        })
        .unwrap();
        out
    }

    fn q(text: &str) -> Query {
        Query { text: text.into(), ..Default::default() }
    }

    #[test]
    fn grouped_by_file_with_line_numbers() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir(d.path().join("m")).unwrap();
        fs::write(d.path().join("a.sql"), "select\nfrom orders\njoin orders o\n").unwrap();
        fs::write(d.path().join("m/b.py"), "x = 'Orders'\n").unwrap();
        fs::write(d.path().join("c.txt"), "nothing\n").unwrap();
        assert_eq!(
            run(d.path(), q("orders")),
            [("a.sql".into(), vec![2, 3]), ("m/b.py".into(), vec![1])]
        );
        // A capital makes it exact (smart case).
        assert_eq!(run(d.path(), q("Orders")), [("m/b.py".into(), vec![1])]);
    }

    #[test]
    fn literal_word_and_regex() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("f"), "a.c\nabc\nabcd\n").unwrap();
        assert_eq!(run(d.path(), q("a.c"))[0].1, [1]);
        assert_eq!(run(d.path(), Query { regex: true, ..q("a.c") })[0].1, [1, 2, 3]);
        assert_eq!(run(d.path(), Query { word: true, ..q("abc") })[0].1, [2]);
    }

    #[test]
    fn the_files_field_chooses_the_files() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("silver")).unwrap();
        fs::write(d.path().join("a.py"), "orders\n").unwrap();
        fs::write(d.path().join("silver/b.py"), "orders\n").unwrap();
        fs::write(d.path().join("silver/c.sql"), "orders\n").unwrap();
        let names = |files: &str| {
            let query = Query { files: files.into(), ..q("orders") };
            run(d.path(), query).into_iter().map(|(n, _)| n).collect::<Vec<_>>()
        };
        assert_eq!(names("").len(), 3);
        assert_eq!(names(".py"), ["a.py", "silver/b.py"]);
        assert_eq!(names("py silver/"), ["silver/b.py"]);
        assert_eq!(names("SILVER !.sql"), ["silver/b.py"]);
        assert_eq!(names("!"), names(""));
        assert_eq!(names("*.py"), ["a.py", "silver/b.py"]);
        assert_eq!(names("silver/*.py"), ["silver/b.py"]);
        assert_eq!(names("*.py !silver/*"), ["a.py"]);
        assert!(glob("a*c*e", "abcde") && !glob("a*c", "abcd") && !glob("*.py", "x.pyc"));
    }

    #[test]
    fn bad_regex_is_an_error_not_a_panic() {
        let d = tempfile::tempdir().unwrap();
        let r = search(d.path(), &Query { regex: true, ..q("(") }, false, &|| false, |_| {});
        assert!(r.is_err());
    }

    #[test]
    fn pattern_matches_what_the_search_matches() {
        assert_eq!(q("a.b").pattern(), r"(?i)a\.b");
        assert_eq!(q("Ab").pattern(), "Ab");
        assert_eq!(Query { word: true, case: true, ..q("x") }.pattern(), r"\b(?:x)\b");
    }
}

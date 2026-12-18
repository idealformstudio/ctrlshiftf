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
    /// As typed: what to search for, then optional `@filters` for which
    /// files: `enrich @py`, `orders @sql @silver/`.
    pub text: String,
    /// Match case exactly; off means smart case (exact only with capitals).
    pub case: bool,
    pub word: bool,
    pub regex: bool,
}

impl Query {
    /// The text to search for, and the file filters after it. Trailing
    /// words that start with `@` are filters, as long as text remains.
    fn split(&self) -> (&str, Vec<&str>) {
        let mut needle = self.text.as_str();
        let mut filters = vec![];
        while let Some((rest, word)) = needle.trim_end().rsplit_once(' ') {
            match word.strip_prefix('@') {
                Some(f) if !f.is_empty() && !rest.trim().is_empty() => {
                    filters.push(f);
                    needle = rest;
                }
                _ => break,
            }
        }
        if filters.is_empty() { (needle, filters) } else { (needle.trim_end(), filters) }
    }

    pub fn needle(&self) -> &str {
        self.split().0
    }

    /// Is `path` (relative, `/`-separated) one the filters let through?
    /// `@py` is an extension; a filter with a slash, like `@silver/`, is a
    /// part of the path. All filters must hold.
    pub fn wants(&self, path: &str) -> bool {
        let path = path.to_lowercase();
        self.split().1.iter().all(|f| {
            let f = f.to_lowercase();
            if f.contains('/') { path.contains(&f) } else { path.ends_with(&format!(".{f}")) }
        })
    }

    fn insensitive(&self) -> bool {
        !self.case && !self.needle().chars().any(char::is_uppercase)
    }

    /// The same search as a regex: for highlighting, and for the editor.
    pub fn pattern(&self) -> String {
        let mut p = if self.regex { self.needle().to_string() } else { regex::escape(self.needle()) };
        if self.word {
            p = format!(r"\b(?:{p})\b");
        }
        if self.insensitive() {
            p = format!("(?i){p}");
        }
        p
    }

    pub fn regex(&self) -> Option<regex::Regex> {
        if self.needle().is_empty() {
            return None;
        }
        regex::Regex::new(&self.pattern()).ok()
    }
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
        if !query.needle().is_empty() {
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
        .build(query.needle())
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
    fn filters_after_the_text_choose_the_files() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("silver")).unwrap();
        fs::write(d.path().join("a.py"), "orders\n").unwrap();
        fs::write(d.path().join("silver/b.py"), "orders\n").unwrap();
        fs::write(d.path().join("silver/c.sql"), "orders\n").unwrap();
        let names = |t: &str| run(d.path(), q(t)).into_iter().map(|(n, _)| n).collect::<Vec<_>>();
        assert_eq!(names("orders").len(), 3);
        assert_eq!(names("orders @py"), ["a.py", "silver/b.py"]);
        assert_eq!(names("orders @py @silver/"), ["silver/b.py"]);
        assert_eq!(q("two words @sql").needle(), "two words");
        // a decorator is a search, not a filter
        assert_eq!(q("@dataclass").needle(), "@dataclass");
        assert_eq!(q("x @").needle(), "x @");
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

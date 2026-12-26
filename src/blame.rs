//! Who last changed each line of a file, from `git blame`.

use std::collections::HashMap;
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, PartialEq, Debug)]
pub struct Line {
    /// The commit's short name; empty for a line not committed yet.
    pub commit: String,
    pub author: String,
    /// Seconds since 1970.
    pub time: u64,
    pub summary: String,
}

impl Line {
    /// `3d`, `5mo`, `2y`: how long ago.
    pub fn age(&self) -> String {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let days = now.saturating_sub(self.time) / 86_400;
        match days {
            0 => "today".into(),
            1..=59 => format!("{days}d"),
            60..=729 => format!("{}mo", days / 30),
            _ => format!("{}y", days / 365),
        }
    }
}

/// One entry per line of the file as it is on disk; None outside git or
/// for a file git does not know.
pub fn of(path: &Path) -> Option<Vec<Line>> {
    let out = Command::new("git")
        .arg("-C")
        .arg(path.parent()?)
        .args(["blame", "--porcelain", "--"])
        .arg(path.file_name()?)
        .output()
        .ok()?;
    out.status.success().then(|| parse(&String::from_utf8_lossy(&out.stdout)))
}

fn parse(porcelain: &str) -> Vec<Line> {
    // A commit's details come with its first line only.
    let mut known: HashMap<String, Line> = HashMap::new();
    let mut lines = vec![];
    let mut at = String::new();
    for row in porcelain.lines() {
        if row.starts_with('\t') {
            lines.push(known.get(&at).cloned().unwrap_or_else(|| blank(&at)));
        } else if let Some((key, value)) = row.split_once(' ') {
            match key {
                "author" => known.entry(at.clone()).or_insert_with(|| blank(&at)).author = value.into(),
                "author-time" => {
                    known.entry(at.clone()).or_insert_with(|| blank(&at)).time = value.parse().unwrap_or(0)
                }
                "summary" => known.entry(at.clone()).or_insert_with(|| blank(&at)).summary = value.into(),
                hash if hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit()) => at = hash.into(),
                _ => {}
            }
        }
    }
    lines
}

fn blank(hash: &str) -> Line {
    let committed = hash.bytes().any(|b| b != b'0');
    Line {
        commit: if committed { hash[..7.min(hash.len())].into() } else { String::new() },
        author: String::new(),
        time: 0,
        summary: String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn porcelain_gives_a_line_each_and_details_once_per_commit() {
        let a = "a".repeat(40);
        let zero = "0".repeat(40);
        let text = format!(
            "{a} 1 1 2\nauthor Ada\nauthor-time 100\nsummary First\nfilename x\n\tone\n{a} 2 2\n\ttwo\n{zero} 3 3 1\nauthor Not Committed Yet\nauthor-time 200\nsummary x\n\tthree\n"
        );
        let got = parse(&text);
        assert_eq!(got.len(), 3);
        assert_eq!((got[0].commit.as_str(), got[0].author.as_str(), got[0].time), ("aaaaaaa", "Ada", 100));
        assert_eq!(got[1], got[0]);
        assert_eq!(got[1].summary, "First");
        assert!(got[2].commit.is_empty(), "not committed yet");
    }
}

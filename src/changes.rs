//! What git says has changed under the root, asked again every two seconds
//! on a thread of its own, so the tree can show the work as it happens.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, SystemTime};

/// A changed file: `M` modified, `A` new, `D` deleted, `R` renamed, and
/// when it was last written, to see a second change to the same file.
pub type Changes = HashMap<PathBuf, (char, Option<SystemTime>)>;

/// Start watching; a new set arrives only when it differs from the last.
/// The thread ends when the receiver is dropped.
pub fn watch(root: PathBuf) -> Receiver<Changes> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut last = Changes::new();
        loop {
            let Some(now) = status(&root) else { return }; // not a git repository
            if now != last {
                if tx.send(now.clone()).is_err() {
                    return;
                }
                last = now;
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
    rx
}

fn status(root: &Path) -> Option<Changes> {
    let run = |args: &[&str]| {
        let out = Command::new("git").arg("-C").arg(root).args(args).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    };
    // Paths come relative to the top of the repository; the root's place
    // in it is taken off, and the root as it was given put in front.
    let prefix = run(&["rev-parse", "--show-prefix"])?.trim_end().to_string();
    let out = run(&["status", "--porcelain=v1", "-z", "--untracked-files=all"])?;
    let mut changes = Changes::new();
    let mut records = out.split('\0');
    while let Some(record) = records.next() {
        let Some((code, path)) = record.split_at_checked(3) else { continue };
        let kind = match code.trim() {
            "??" => 'A',
            c if c.contains('R') => {
                records.next(); // the name it had before
                'R'
            }
            c if c.contains('D') => 'D',
            c if c.contains('A') => 'A',
            _ => 'M',
        };
        if let Some(path) = path.strip_prefix(&prefix).map(|rest| root.join(rest)) {
            let written = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            changes.insert(path, (kind, written));
        }
    }
    Some(changes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_tells_new_from_modified_and_none_outside_git() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        assert!(status(&root).is_none());
        let git = |args: &[&str]| {
            let ok = Command::new("git").arg("-C").arg(&root).args(args).output().unwrap().status.success();
            assert!(ok, "git {args:?}");
        };
        git(&["init", "-q"]);
        std::fs::write(root.join("a.py"), "1\n").unwrap();
        git(&["add", "."]);
        git(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "x"]);
        std::fs::write(root.join("a.py"), "2\n").unwrap();
        std::fs::create_dir(root.join("new")).unwrap();
        std::fs::write(root.join("new/b.py"), "1\n").unwrap();
        let got = status(&root).unwrap();
        assert_eq!(got[&root.join("a.py")].0, 'M');
        assert_eq!(got[&root.join("new/b.py")].0, 'A');
    }
}

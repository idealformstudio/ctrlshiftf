//! Open the editor at a line: `$VISUAL`, else `$EDITOR`, else micro. Each
//! editor wants the line its own way; micro also takes the search, so the
//! match is highlighted when it opens.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};

#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub path: PathBuf,
    pub line: usize,
    /// The search as a regex, for editors that can highlight it.
    pub pattern: Option<String>,
}

pub fn editor() -> String {
    ["VISUAL", "EDITOR"]
        .iter()
        .filter_map(|v| std::env::var(v).ok())
        .find(|e| !e.trim().is_empty())
        .unwrap_or_else(|| "micro".into())
}

/// Program and arguments for `editor` (which may carry its own arguments,
/// like "code --wait").
pub fn command(editor: &str, t: &Target) -> (String, Vec<String>) {
    let mut words = editor.split_whitespace().map(String::from);
    let program = words.next().unwrap_or_else(|| "micro".into());
    let mut args: Vec<String> = words.collect();
    let name = Path::new(&program).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let file = t.path.display().to_string();
    let line = t.line.max(1);
    match name.as_str() {
        "micro" => {
            args.extend([file, format!("+{line}")]);
            if let Some(p) = &t.pattern {
                args.push(format!("+/{p}"));
            }
        }
        "hx" | "helix" | "zed" => args.push(format!("{file}:{line}")),
        "code" | "codium" | "cursor" => args.extend(["-g".into(), format!("{file}:{line}")]),
        "vi" | "vim" | "nvim" | "nano" | "emacs" | "kak" | "joe" | "ne" => {
            args.extend([format!("+{line}"), file])
        }
        _ => args.push(file),
    }
    (program, args)
}

pub fn open(t: &Target) -> Result<()> {
    let editor = editor();
    let (program, args) = command(&editor, t);
    Command::new(&program)
        .args(&args)
        .status()
        .with_context(|| format!("could not start {program}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(pattern: Option<&str>) -> Target {
        Target { path: "src/a.py".into(), line: 26, pattern: pattern.map(String::from) }
    }

    #[test]
    fn each_editor_gets_the_line_its_way() {
        assert_eq!(command("micro", &t(Some("(?i)enrich"))).1, ["src/a.py", "+26", "+/(?i)enrich"]);
        assert_eq!(command("/usr/bin/micro", &t(None)).1, ["src/a.py", "+26"]);
        assert_eq!(command("hx", &t(None)).1, ["src/a.py:26"]);
        assert_eq!(command("nvim", &t(None)).1, ["+26", "src/a.py"]);
        assert_eq!(command("code --wait", &t(None)), ("code".into(), vec!["--wait".into(), "-g".into(), "src/a.py:26".into()]));
        assert_eq!(command("ed", &t(None)).1, ["src/a.py"]);
    }
}

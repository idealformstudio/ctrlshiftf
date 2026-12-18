//! Files for the preview: read once, coloured with syntect only as far down
//! as has been shown, so a hit at line 3000 costs one pass and scrolling back
//! costs nothing.

use std::path::Path;
use std::process::Command;

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Span;
use syntect::highlighting::{
    FontStyle, HighlightIterator, HighlightState, Highlighter, Theme, ThemeSet,
};
use syntect::parsing::{ParseState, ScopeStack, SyntaxSet};

/// Larger files are not shown, longer ones are shown without colour.
const MAX_BYTES: u64 = 5 << 20;
const MAX_COLOURED_LINES: usize = 50_000;

pub struct Colours {
    syntaxes: SyntaxSet,
    theme: Theme,
}

impl Colours {
    pub fn new(dark: bool) -> Self {
        let mut themes = ThemeSet::load_defaults().themes;
        let name = if dark { "base16-ocean.dark" } else { "InspiredGitHub" };
        Colours {
            syntaxes: SyntaxSet::load_defaults_newlines(),
            theme: themes.remove(name).expect("syntect ships this theme"),
        }
    }
}

pub struct Doc {
    /// The text, tabs as four spaces.
    pub lines: Vec<String>,
    /// Coloured pieces of the first `styled.len()` lines.
    styled: Vec<Vec<(Style, String)>>,
    state: Option<(ParseState, HighlightState)>,
    /// Shown instead of the text: binary, too large, unreadable.
    pub note: Option<String>,
}

impl Doc {
    pub fn load(path: &Path, colours: &Colours) -> Doc {
        let note = |n: String| Doc { lines: vec![], styled: vec![], state: None, note: Some(n) };
        match std::fs::metadata(path) {
            Ok(m) if m.len() > MAX_BYTES => return note(format!("{} MB, too large to show", m.len() >> 20)),
            Err(e) => return note(e.to_string()),
            _ => {}
        }
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => return note(e.to_string()),
        };
        if bytes[..bytes.len().min(8000)].contains(&0) {
            return note("binary file".into());
        }
        let text = String::from_utf8_lossy(&bytes);
        let lines: Vec<String> = text
            .lines()
            .map(|l| l.trim_end_matches('\r').replace('\t', "    "))
            .collect();
        let ss = &colours.syntaxes;
        let syntax = ss
            .find_syntax_for_file(path)
            .ok()
            .flatten()
            .or_else(|| lines.first().and_then(|l| ss.find_syntax_by_first_line(l)));
        let state = syntax.filter(|_| lines.len() <= MAX_COLOURED_LINES).map(|s| {
            let hl = Highlighter::new(&colours.theme);
            (ParseState::new(s), HighlightState::new(&hl, ScopeStack::new()))
        });
        Doc { lines, styled: vec![], state, note: None }
    }

    /// Colour lines up to (not including) `upto`.
    pub fn colour_upto(&mut self, upto: usize, colours: &Colours) {
        let upto = upto.min(self.lines.len());
        let Some((parse, hstate)) = self.state.as_mut() else { return };
        let hl = Highlighter::new(&colours.theme);
        while self.styled.len() < upto {
            let line = format!("{}\n", self.lines[self.styled.len()]);
            let Ok(ops) = parse.parse_line(&line, &colours.syntaxes) else {
                self.state = None;
                return;
            };
            let pieces = HighlightIterator::new(hstate, &ops, &line, &hl)
                .map(|(s, t)| (to_style(s.foreground, s.font_style), t.trim_end_matches('\n').to_string()))
                .filter(|(_, t)| !t.is_empty())
                .collect();
            self.styled.push(pieces);
        }
    }

    /// Line `i` in colour if it has been coloured, else plain.
    pub fn pieces(&self, i: usize) -> Vec<(Style, &str)> {
        match self.styled.get(i) {
            Some(p) => p.iter().map(|(s, t)| (*s, t.as_str())).collect(),
            None => vec![(Style::default(), self.lines[i].as_str())],
        }
    }
}

fn to_style(c: syntect::highlighting::Color, f: FontStyle) -> Style {
    let mut s = Style::default().fg(Color::Rgb(c.r, c.g, c.b));
    if f.contains(FontStyle::BOLD) {
        s = s.add_modifier(Modifier::BOLD);
    }
    s
}

/// Split coloured pieces at the byte ranges in `marks` and patch `mark` onto
/// the parts inside them.
pub fn overlay(pieces: &[(Style, &str)], marks: &[(usize, usize)], mark: Style) -> Vec<Span<'static>> {
    let mut out = vec![];
    let mut at = 0;
    for &(style, text) in pieces {
        let end = at + text.len();
        let mut cut = vec![0, text.len()];
        for &(a, b) in marks {
            for x in [a, b] {
                if x > at && x < end {
                    cut.push(x - at);
                }
            }
        }
        cut.sort_unstable();
        cut.dedup();
        for w in cut.windows(2) {
            let (a, b) = (w[0], w[1]);
            let inside = marks.iter().any(|&(m0, m1)| at + a >= m0 && at + b <= m1);
            let s = if inside { style.patch(mark) } else { style };
            out.push(Span::styled(text[a..b].to_string(), s));
        }
        at = end;
    }
    out
}

static DARK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

/// `prefers_dark`, asked once.
pub fn prefers_dark_cached() -> bool {
    *DARK.get_or_init(prefers_dark)
}

/// Is the terminal background dark? Like ggd: `CSF_THEME=light|dark` wins,
/// then GNOME's colour scheme, then macOS's appearance. Dark if unknown.
pub fn prefers_dark() -> bool {
    match std::env::var("CSF_THEME").as_deref() {
        Ok("light") => return false,
        Ok("dark") => return true,
        _ => {}
    }
    let probe = |cmd: &str, args: &[&str]| -> Option<String> {
        Command::new(cmd)
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase())
    };
    if let Some(scheme) = probe("gsettings", &["get", "org.gnome.desktop.interface", "color-scheme"]) {
        return scheme.contains("dark");
    }
    if cfg!(target_os = "macos") {
        return probe("defaults", &["read", "-g", "AppleInterfaceStyle"]).is_some_and(|s| s.contains("dark"));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_splits_across_pieces() {
        let a = Style::default().fg(Color::Red);
        let b = Style::default().fg(Color::Blue);
        let m = Style::default().bg(Color::Yellow);
        let spans = overlay(&[(a, "select "), (b, "orders")], &[(4, 9)], m);
        let got: Vec<(String, bool)> =
            spans.iter().map(|s| (s.content.to_string(), s.style.bg == Some(Color::Yellow))).collect();
        assert_eq!(
            got,
            [("sele".into(), false), ("ct ".into(), true), ("or".into(), true), ("ders".into(), false)]
        );
    }

    #[test]
    fn python_gets_colour_and_tabs_become_spaces() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x.py");
        std::fs::write(&p, "def f():\n\treturn 1\n").unwrap();
        let c = Colours::new(true);
        let mut doc = Doc::load(&p, &c);
        assert_eq!(doc.lines, ["def f():", "    return 1"]);
        doc.colour_upto(1, &c);
        assert!(doc.pieces(0).len() > 1, "first line coloured in pieces");
        assert_eq!(doc.pieces(1).len(), 1, "second line not coloured yet");
    }

    #[test]
    fn binary_is_a_note() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("b");
        std::fs::write(&p, b"ab\0cd").unwrap();
        assert_eq!(Doc::load(&p, &Colours::new(false)).note.as_deref(), Some("binary file"));
    }
}

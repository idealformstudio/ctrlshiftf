//! Files for the preview: read once, coloured with syntect only as far down
//! as has been shown, so a hit at line 3000 costs one pass and scrolling back
//! costs nothing.

use std::path::Path;
use std::process::Command;

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Span;
use std::str::FromStr;

use syntect::highlighting::{
    Color as Rgba, FontStyle, HighlightIterator, HighlightState, Highlighter, ScopeSelectors, StyleModifier,
    Theme, ThemeItem, ThemeSettings,
};
use syntect::parsing::{ParseState, ScopeStack, SyntaxSet};

/// Where colouring has got to: the file's own language, and SQL while
/// inside a string that says it is SQL.
type State = (ParseState, HighlightState, Option<(ParseState, HighlightState)>);

/// A string over several lines that opens with `--sql` (`f"""--sql`) is
/// SQL down to its closing quotes: the quotes it opened with, if so.
fn opens_sql(line: &str) -> Option<&'static str> {
    ["\"\"\"", "'''"].into_iter().find(|q| {
        line.rfind(q).is_some_and(|i| line[i + 3..].trim().eq_ignore_ascii_case("--sql"))
    })
}

/// Larger files are not shown, longer ones are shown without colour.
const MAX_BYTES: u64 = 5 << 20;
const MAX_COLOURED_LINES: usize = 50_000;
/// The colouring state is kept every this many lines, so an edit recolours
/// from the checkpoint above it and not from the top of the file.
const STRIDE: usize = 100;

pub struct Colours {
    syntaxes: SyntaxSet,
    theme: Theme,
}

/// Which of the terminal's 16 colours each kind of code gets. The terminal's
/// palette is the theme: change it there and csf follows, as do delta's and
/// micro's schemes built on the same table (`micro/csf.micro`). The
/// assignment is Nord's: blue keywords, green strings, grey comments.
const PALETTE: &[(&str, u8)] = &[
    ("comment", 8),
    ("string", 2),
    ("constant.numeric", 5),
    ("constant.language", 4),
    ("constant.character.escape", 3),
    ("keyword, storage", 4),
    ("entity.name.function, support.function", 6),
    ("entity.name.class, entity.name.type, support.type, support.class", 14),
    ("entity.name.function.decorator, meta.annotation", 3),
    ("entity.name.tag", 4),
    ("entity.other.attribute-name", 14),
    ("invalid", 1),
];

/// syntect themes hold RGB colours; a palette index travels in the red
/// channel with alpha 0, and alpha 1 means the terminal's own text colour.
const DEFAULT: Rgba = Rgba { r: 0, g: 0, b: 0, a: 1 };

impl Colours {
    pub fn new() -> Self {
        let scopes = PALETTE
            .iter()
            .map(|&(selector, index)| ThemeItem {
                scope: ScopeSelectors::from_str(selector).expect("valid selector"),
                style: StyleModifier {
                    foreground: Some(Rgba { r: index, g: 0, b: 0, a: 0 }),
                    background: None,
                    font_style: None,
                },
            })
            .collect();
        let settings = ThemeSettings { foreground: Some(DEFAULT), ..Default::default() };
        Colours {
            // syntect's own set, and bat's: TOML, Dockerfile, TypeScript…
            syntaxes: two_face::syntax::extra_newlines(),
            theme: Theme { scopes, settings, ..Default::default() },
        }
    }
}

pub struct Doc {
    /// The text, tabs as four spaces.
    pub lines: Vec<String>,
    /// Coloured pieces of the first `styled.len()` lines.
    styled: Vec<Vec<(Style, String)>>,
    state: Option<State>,
    /// `checkpoints[k]` is the state before line `k * STRIDE`.
    checkpoints: Vec<State>,
    /// Shown instead of the text: binary, too large, unreadable.
    pub note: Option<String>,
}

impl Doc {
    pub fn load(path: &Path, colours: &Colours) -> Doc {
        let note = |n: String| Doc { lines: vec![], styled: vec![], state: None, checkpoints: vec![], note: Some(n) };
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
        let tsv = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("tsv"));
        let lines: Vec<String> = text
            .lines()
            // (a .tsv keeps its tabs: they are what parts its columns)
            .map(|l| if tsv { l.trim_end_matches('\r').to_string() } else { l.trim_end_matches('\r').replace('\t', "    ") })
            .collect();
        let ss = &colours.syntaxes;
        let syntax = ss
            .find_syntax_for_file(path)
            .ok()
            .flatten()
            .or_else(|| lines.first().and_then(|l| ss.find_syntax_by_first_line(l)));
        let state = syntax.filter(|_| lines.len() <= MAX_COLOURED_LINES).map(|s| {
            let hl = Highlighter::new(&colours.theme);
            (ParseState::new(s), HighlightState::new(&hl, ScopeStack::new()), None)
        });
        Doc { lines, styled: vec![], state, checkpoints: vec![], note: None }
    }

    /// Colour lines up to (not including) `upto`.
    pub fn colour_upto(&mut self, upto: usize, colours: &Colours) {
        let upto = upto.min(self.lines.len());
        let Some((parse, hstate, sql)) = self.state.as_mut() else { return };
        let hl = Highlighter::new(&colours.theme);
        let mut closes = None; // the quotes that end the SQL, once it is open
        while self.styled.len() < upto {
            let at = self.styled.len();
            if at % STRIDE == 0 && self.checkpoints.len() == at / STRIDE {
                self.checkpoints.push((parse.clone(), hstate.clone(), sql.clone()));
            }
            let line = format!("{}\n", self.lines[at]);
            // The file's language reads every line, to know where it is.
            let Ok(ops) = parse.parse_line(&line, &colours.syntaxes) else {
                self.state = None;
                return;
            };
            let own: Vec<_> = HighlightIterator::new(hstate, &ops, &line, &hl).collect();
            if sql.is_some() && closes.is_none() {
                closes = self.lines[..at].iter().rev().find_map(|l| opens_sql(l));
            }
            if closes.is_some_and(|q| line.contains(q)) {
                (*sql, closes) = (None, None);
            }
            let as_sql = sql.as_mut().and_then(|(parse, hstate)| {
                let ops = parse.parse_line(&line, &colours.syntaxes).ok()?;
                Some(HighlightIterator::new(hstate, &ops, &line, &hl).collect::<Vec<_>>())
            });
            let pieces = as_sql
                .unwrap_or(own)
                .into_iter()
                .map(|(s, t)| (to_style(s.foreground, s.font_style), t.trim_end_matches('\n').to_string()))
                .filter(|(_, t)| !t.is_empty())
                .collect();
            self.styled.push(pieces);
            if let (Some(q), Some(s)) = (opens_sql(&line), colours.syntaxes.find_syntax_by_extension("sql")) {
                *sql = Some((ParseState::new(s), HighlightState::new(&hl, ScopeStack::new())));
                closes = Some(q);
            }
        }
    }

    /// Take the text as edited: `lines` replaces what differs, and colours
    /// from the first changed line down are done again when next shown.
    pub fn sync(&mut self, lines: &[String]) {
        let same = self.lines.iter().zip(lines).take_while(|(a, b)| a == b).count();
        if same == lines.len() && same == self.lines.len() {
            return;
        }
        self.lines.truncate(same);
        self.lines.extend_from_slice(&lines[same..]);
        let k = same / STRIDE;
        if let Some(checkpoint) = self.checkpoints.get(k).cloned() {
            self.styled.truncate(k * STRIDE);
            self.state = self.state.as_ref().map(|_| checkpoint);
            self.checkpoints.truncate(k + 1);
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

fn to_style(c: Rgba, f: FontStyle) -> Style {
    let mut s = if c.a == 0 { Style::default().fg(Color::Indexed(c.r)) } else { Style::default() };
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
    fn a_string_that_says_sql_is_coloured_as_sql_and_toml_has_colour() {
        let d = tempfile::tempdir().unwrap();
        let c = Colours::new();
        let keyword = Style::default().fg(Color::Indexed(4));
        let has = |doc: &Doc, i: usize, word: &str| doc.pieces(i).iter().any(|&(s, t)| s == keyword && t.trim() == word);
        let py = d.path().join("q.py");
        std::fs::write(&py, "q = f\"\"\"--sql\nselect id from {table}\n\"\"\"\nx = \"\"\"\nselect\n\"\"\"\nreturn q\n").unwrap();
        let mut doc = Doc::load(&py, &c);
        doc.colour_upto(2, &c);
        doc.colour_upto(7, &c); // picked up again mid-string
        assert!(has(&doc, 1, "select") && has(&doc, 1, "from"), "SQL keywords inside the string");
        assert!(!has(&doc, 4, "select"), "a plain string stays a string");
        assert!(has(&doc, 6, "return"), "Python again after the closing quotes");
        let toml = d.path().join("x.toml");
        std::fs::write(&toml, "[package]\nname = \"csf\"\n").unwrap();
        let mut doc = Doc::load(&toml, &c);
        doc.colour_upto(2, &c);
        assert!(doc.pieces(1).len() > 1, "TOML coloured in pieces");
    }

    #[test]
    fn python_gets_colour_and_tabs_become_spaces() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x.py");
        std::fs::write(&p, "def f():\n\treturn 1\n").unwrap();
        let c = Colours::new();
        let mut doc = Doc::load(&p, &c);
        assert_eq!(doc.lines, ["def f():", "    return 1"]);
        doc.colour_upto(1, &c);
        assert!(doc.pieces(0).len() > 1, "first line coloured in pieces");
        assert_eq!(doc.pieces(1).len(), 1, "second line not coloured yet");
    }

    #[test]
    fn an_edit_recolours_from_its_checkpoint() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x.py");
        let text: String = (0..250).map(|i| format!("x{i} = 1\n")).collect();
        std::fs::write(&p, text).unwrap();
        let c = Colours::new();
        let mut doc = Doc::load(&p, &c);
        doc.colour_upto(250, &c);
        let mut lines = doc.lines.clone();
        lines[230] = "s = \"\"\"open string".into();
        doc.sync(&lines);
        assert_eq!(doc.styled.len(), 200, "kept down to the checkpoint above the edit");
        doc.colour_upto(250, &c);
        let green = Style::default().fg(Color::Indexed(2));
        assert!(doc.pieces(240).iter().all(|(s, _)| *s == green), "the open string runs on below");
        assert!(doc.pieces(229).iter().any(|(s, _)| *s != green));
        lines.truncate(10);
        doc.sync(&lines);
        assert_eq!((doc.lines.len(), doc.styled.len()), (10, 0));
    }

    #[test]
    fn binary_is_a_note() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("b");
        std::fs::write(&p, b"ab\0cd").unwrap();
        assert_eq!(Doc::load(&p, &Colours::new()).note.as_deref(), Some("binary file"));
    }
}

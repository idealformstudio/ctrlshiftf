//! Files shown as what they are while reading: a CSV as a table, Markdown
//! with its headings, lists and emphasis drawn. One line of the file is
//! still one row on screen, so the cursor, find and blame work as ever;
//! `v` shows the plain text again.

use std::path::Path;
use std::rc::Rc;

use ratatui::style::{Color, Modifier, Style};

pub enum View {
    /// Column widths, and the character between the cells.
    Table(Vec<usize>, char),
    /// A .tsv as plain text: its tabs shown as spaces.
    Tabs,
    /// For each line: is it inside a fenced block of code? And for a line
    /// of a table, the widths of that table's columns.
    Markdown(Vec<bool>, Vec<Option<Rc<Vec<usize>>>>),
}

/// The widest a column is drawn.
const WIDEST: usize = 32;
/// Rows read to size the columns.
const SAMPLE: usize = 2000;

pub type Pieces = Vec<(Style, String)>;

impl View {
    /// `plain`: the text as it is, which only a .tsv needs help with.
    pub fn of(path: &Path, lines: &[String], plain: bool) -> Option<View> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        if plain {
            return (ext == "tsv").then_some(View::Tabs);
        }
        match ext.as_str() {
            "csv" | "tsv" => {
                let sep = if ext == "tsv" { '\t' } else { separator(lines.first()?) };
                let mut widths: Vec<usize> = vec![];
                for line in lines.iter().take(SAMPLE) {
                    for (i, cell) in cells(line, sep).iter().enumerate() {
                        let w = cell.chars().count().min(WIDEST);
                        match widths.get_mut(i) {
                            Some(have) => *have = (*have).max(w),
                            None => widths.push(w),
                        }
                    }
                }
                Some(View::Table(widths, sep))
            }
            "md" | "markdown" => {
                let mut inside = false;
                let fenced: Vec<bool> = lines
                    .iter()
                    .map(|line| {
                        let fence = line.trim_start().starts_with("```");
                        let was = inside;
                        inside ^= fence;
                        was || fence
                    })
                    .collect();
                // A table: lines that start with a bar, the second a rule.
                let mut tables = vec![None; lines.len()];
                let row = |i: usize| !fenced[i] && lines[i].trim_start().starts_with('|');
                let mut i = 0;
                while i < lines.len() {
                    let end = (i..lines.len()).find(|&j| !row(j)).unwrap_or(lines.len());
                    if end - i >= 2 && is_rule(&lines[i + 1]) {
                        let mut widths: Vec<usize> = vec![];
                        for line in lines[i..end].iter().filter(|line| !is_rule(line)) {
                            for (col, cell) in table_cells(line).iter().enumerate() {
                                let w = inline(cell, Style::default()).iter().map(|(_, t)| t.chars().count()).sum();
                                match widths.get_mut(col) {
                                    Some(have) => *have = (*have).max(w),
                                    None => widths.push(w),
                                }
                            }
                        }
                        let widths = Rc::new(widths);
                        tables[i..end].fill(Some(widths));
                    }
                    i = end.max(i + 1);
                }
                Some(View::Markdown(fenced, tables))
            }
            _ => None,
        }
    }

    /// Line `i` of the file as it is drawn.
    pub fn line(&self, lines: &[String], i: usize) -> Pieces {
        let dim = Style::default().add_modifier(Modifier::DIM);
        match self {
            View::Tabs => vec![(Style::default(), lines[i].replace('\t', "    "))],
            View::Table(widths, sep) => {
                let head = if i == 0 { Style::default().add_modifier(Modifier::BOLD) } else { Style::default() };
                let mut out = Pieces::new();
                for (col, cell) in cells(&lines[i], *sep).into_iter().enumerate() {
                    if col > 0 {
                        out.push((dim, " │ ".into()));
                    }
                    let width = widths.get(col).copied().unwrap_or(WIDEST);
                    let shown: String = if cell.chars().count() > width {
                        cell.chars().take(width - 1).chain(['…']).collect()
                    } else {
                        cell
                    };
                    // numbers to the right, the rest to the left
                    let number = !shown.is_empty() && shown.parse::<f64>().is_ok();
                    out.push((head, if number { format!("{shown:>width$}") } else { format!("{shown:<width$}") }));
                }
                out
            }
            View::Markdown(fenced, tables) => match tables.get(i).and_then(Option::as_ref) {
                Some(widths) => table_row(&lines[i], widths, i == 0 || tables[i - 1].is_none()),
                None => markdown(&lines[i], fenced.get(i).copied().unwrap_or(false)),
            },
        }
    }
}

/// Comma, semicolon or bar: whichever the first line has most of.
fn separator(first: &str) -> char {
    [',', ';', '|'].into_iter().max_by_key(|&c| first.matches(c).count()).unwrap_or(',')
}

/// The cells of one line; quotes keep a separator inside a cell.
fn cells(line: &str, sep: char) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                out.last_mut().expect("never empty").push('"');
            }
            '"' => quoted = !quoted,
            c if c == sep && !quoted => out.push(String::new()),
            c => out.last_mut().expect("never empty").push(c),
        }
    }
    out.iter().map(|cell| cell.trim().to_string()).collect()
}

/// The cells of a Markdown table's line: between the bars.
fn table_cells(line: &str) -> Vec<&str> {
    let inner = line.trim();
    let inner = inner.strip_prefix('|').unwrap_or(inner);
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    inner.split('|').map(str::trim).collect()
}

/// `|---|:--:|`: the line under a table's heading.
fn is_rule(line: &str) -> bool {
    let cells = table_cells(line);
    !cells.is_empty() && cells.iter().all(|c| c.contains('-') && c.chars().all(|ch| matches!(ch, '-' | ':' | ' ')))
}

/// A table's line with its columns in line: the heading bold, the rule
/// drawn across.
fn table_row(line: &str, widths: &[usize], heading: bool) -> Pieces {
    let dim = Style::default().add_modifier(Modifier::DIM);
    let indent: String = line.chars().take_while(|c| c.is_whitespace()).collect();
    if is_rule(line) {
        let rule: Vec<String> = widths.iter().map(|w| "─".repeat(*w)).collect();
        return vec![(dim, format!("{indent}{}", rule.join("─┼─")))];
    }
    let base = if heading { Style::default().add_modifier(Modifier::BOLD) } else { Style::default() };
    let mut out = vec![(Style::default(), indent)];
    for (col, cell) in table_cells(line).into_iter().enumerate() {
        if col > 0 {
            out.push((dim, " │ ".into()));
        }
        let pieces = inline(cell, base);
        let used: usize = pieces.iter().map(|(_, t)| t.chars().count()).sum();
        out.extend(pieces);
        out.push((Style::default(), " ".repeat(widths.get(col).copied().unwrap_or(0).saturating_sub(used))));
    }
    out
}

fn markdown(line: &str, fenced: bool) -> Pieces {
    let plain = Style::default();
    let dim = plain.add_modifier(Modifier::DIM);
    let bold = plain.add_modifier(Modifier::BOLD);
    let code = plain.fg(Color::Indexed(6));
    let indent: String = line.chars().take_while(|c| c.is_whitespace()).collect();
    let rest = line.trim_start();
    if fenced {
        return match rest.strip_prefix("```") {
            Some(lang) => vec![(dim, format!("{indent}─── {lang}"))],
            None => vec![(code, line.to_string())],
        };
    }
    let hashes = rest.chars().take_while(|&c| c == '#').count();
    if (1..=6).contains(&hashes) && rest[hashes..].starts_with(' ') {
        let title = rest[hashes..].trim();
        let style = bold.fg(Color::Indexed(4));
        return match hashes {
            1 => vec![(style.add_modifier(Modifier::UNDERLINED), title.to_uppercase())],
            2 => vec![(style, title.to_string())],
            _ => vec![(bold, title.to_string())],
        };
    }
    if rest.len() >= 3 && rest.chars().all(|c| c == '-' || c == '*' || c == '_') {
        return vec![(dim, "─".repeat(40))];
    }
    let mut out = vec![(plain, indent)];
    let text = if let Some(item) = rest.strip_prefix("- ").or(rest.strip_prefix("* ")).or(rest.strip_prefix("+ ")) {
        out.push((plain.fg(Color::Indexed(4)), "• ".into()));
        item
    } else if let Some(quote) = rest.strip_prefix("> ").or(rest.strip_prefix(">")) {
        out.push((dim, "▎ ".into()));
        out.extend(inline(quote, plain.add_modifier(Modifier::ITALIC)));
        return out;
    } else {
        rest
    };
    out.extend(inline(text, plain));
    out
}

/// `code`, **bold**, *italic* and [links](to) within a line.
fn inline(text: &str, base: Style) -> Pieces {
    let mut out = Pieces::new();
    let mut plain = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        // the marker here, the style inside it, and how the inside ends
        let found = [("`", "`"), ("**", "**"), ("__", "__"), ("*", "*"), ("_", "_"), ("[", "](")]
            .into_iter()
            .find(|(open, _)| rest.starts_with(open))
            .and_then(|(open, close)| {
                let inside = &rest[open.len()..];
                let end = inside.find(close).filter(|&e| e > 0 && !inside.starts_with(' '))?;
                Some((open, close, &inside[..end], &inside[end + close.len()..]))
            });
        // an underscore inside a word is part of the word
        let mid_word = plain.chars().last().is_some_and(char::is_alphanumeric);
        match found {
            Some((open, _, inside, after)) if !(open.starts_with('_') && mid_word) => {
                if !plain.is_empty() {
                    out.push((base, std::mem::take(&mut plain)));
                }
                let (style, after) = match open {
                    "`" => (base.fg(Color::Indexed(6)), after),
                    "**" | "__" => (base.add_modifier(Modifier::BOLD), after),
                    "[" => {
                        let end = after.find(')').map_or(after.len(), |e| e + 1);
                        (base.fg(Color::Indexed(4)).add_modifier(Modifier::UNDERLINED), &after[end..])
                    }
                    _ => (base.add_modifier(Modifier::ITALIC), after),
                };
                out.push((style, inside.to_string()));
                rest = after;
            }
            _ => {
                let c = rest.chars().next().expect("not empty");
                plain.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    if !plain.is_empty() {
        out.push((base, plain));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(pieces: &Pieces) -> String {
        pieces.iter().map(|(_, t)| t.as_str()).collect()
    }

    #[test]
    fn a_csv_is_a_table_with_columns_in_line() {
        let lines: Vec<String> = ["id,name,note", "1,\"Smith, J\",x", "20,Li,"].map(String::from).to_vec();
        let view = View::of(Path::new("a.csv"), &lines, false).unwrap();
        assert_eq!(text(&view.line(&lines, 0)), "id │ name     │ note");
        assert_eq!(text(&view.line(&lines, 1)), " 1 │ Smith, J │ x   ");
        assert_eq!(text(&view.line(&lines, 2)), "20 │ Li       │     ");
        let tabs: Vec<String> = vec!["a\tb b\tc".into()];
        let view = View::of(Path::new("t.tsv"), &tabs, false).unwrap();
        assert_eq!(text(&view.line(&tabs, 0)), "a │ b b │ c");
        assert_eq!(text(&View::of(Path::new("t.tsv"), &tabs, true).unwrap().line(&tabs, 0)), "a    b b    c");
        assert!(View::of(Path::new("a.csv"), &tabs, true).is_none());
        let semi: Vec<String> = vec!["a;b".into()];
        assert!(matches!(View::of(Path::new("b.csv"), &semi, false), Some(View::Table(_, ';'))));
    }

    #[test]
    fn markdown_is_drawn_line_for_line() {
        let lines: Vec<String> =
            ["# Title", "- a **bold** and `code` [link](http://x)", "```sh", "ls *", "```", "snake_case_name *it*"]
                .map(String::from)
                .to_vec();
        let view = View::of(Path::new("a.md"), &lines, false).unwrap();
        let shown: Vec<String> = (0..lines.len()).map(|i| text(&view.line(&lines, i))).collect();
        assert_eq!(shown, ["TITLE", "• a bold and code link", "─── sh", "ls *", "─── ", "snake_case_name it"]);
        assert!(view.line(&lines, 1).iter().any(|(s, t)| t == "bold" && s.add_modifier.contains(Modifier::BOLD)));
        let table: Vec<String> =
            ["| Key | What it does |", "|---|:--|", "| `d` | half a **page** |", "", "| not a table"].map(String::from).to_vec();
        let view = View::of(Path::new("t.md"), &table, false).unwrap();
        let shown: Vec<String> = (0..table.len()).map(|i| text(&view.line(&table, i))).collect();
        assert_eq!(shown[..3], ["Key │ What it does", "────┼─────────────", "d   │ half a page "]);
        assert_eq!(shown[4], "| not a table", "one line alone is left as it is");
    }
}

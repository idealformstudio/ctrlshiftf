//! Two panes and a status line. Left: the tree, or the search box with its
//! results grouped by file. Right: the selected file.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph};

use crate::app::{App, Mode, Row};
use crate::highlight::overlay;
use crate::tree;

fn dim() -> Style {
    Style::default().add_modifier(Modifier::DIM)
}
fn mark() -> Style {
    Style::default().bg(Color::Yellow).fg(Color::Black)
}
/// The row the cursor would be on, when the keyboard is elsewhere.
fn faint_bar() -> Style {
    Style::default().bg(Color::Indexed(if crate::highlight::prefers_dark_cached() { 237 } else { 254 }))
}
fn selected() -> Style {
    Style::default().add_modifier(Modifier::REVERSED)
}

pub fn draw(f: &mut Frame, app: &mut App) {
    draw_panes(f, app);
    draw_picker(f, app);
}

fn draw_panes(f: &mut Frame, app: &mut App) {
    let [main, status] = Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(f.area());
    app.main_area = main;
    if !app.sidebar {
        app.divider_x = None;
        app.list_area = Rect::default();
        app.preview_area = main;
        draw_preview(f, app, main);
        draw_status(f, app, status);
        return;
    }
    // The tree's pane fits its names, within limits; the search's, and a
    // width set by hand, is a share of the window.
    let share = |pct: u16| (main.width as u32 * pct as u32 / 100) as u16;
    let width = if app.mode == Mode::Browse && !app.sidebar_fixed {
        (app.tree.name_width() as u16 + 2).clamp(share(20), share(45))
    } else {
        share(app.sidebar_pct)
    };
    let [left, right] = Layout::horizontal([Constraint::Length(width), Constraint::Min(0)]).areas(main);
    app.divider_x = Some(left.x + left.width.saturating_sub(1));
    app.list_area = left;
    app.preview_area = right;
    let block = Block::new().borders(Borders::RIGHT).border_style(dim());
    let inner = block.inner(left);
    f.render_widget(block, left);
    match app.mode {
        Mode::Browse => draw_tree(f, app, inner),
        Mode::Search => draw_search(f, app, inner),
    }
    draw_preview(f, app, right);
    if app.mode == Mode::Browse {
        draw_long_name(f, app, inner, main);
    }
    draw_status(f, app, status);
}

/// First row to draw so that `cursor` stays on screen.
fn follow(offset: &mut usize, cursor: usize, height: usize) {
    if cursor < *offset {
        *offset = cursor;
    } else if height > 0 && cursor >= *offset + height {
        *offset = cursor + 1 - height;
    }
}

fn home_relative(app: &App) -> String {
    let root = app.root.display().to_string();
    match std::env::var("HOME") {
        Ok(h) if root.starts_with(&h) => format!("~{}", &root[h.len()..]),
        _ => root,
    }
}

fn draw_tree(f: &mut Frame, app: &mut App, area: Rect) {
    let [head, list] = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(area);
    // The folder's name, or the filter while there is one, on the same line.
    let blue = Style::default().fg(Color::Blue);
    let heading = if app.filtering {
        Line::from(vec![
            Span::styled("files ", blue.add_modifier(Modifier::BOLD)),
            Span::styled(app.tree_filter.clone(), Style::default().add_modifier(Modifier::BOLD)),
            Span::styled("▏", blue),
        ])
    } else if !app.tree_filter.is_empty() {
        Line::from(vec![Span::styled("files ", dim()), Span::raw(app.tree_filter.clone())])
    } else {
        Line::styled(home_relative(app), dim().add_modifier(Modifier::BOLD))
    };
    f.render_widget(Paragraph::new(heading), head);
    app.list_top = list.y;
    let h = list.height as usize;
    follow(&mut app.tree_offset, app.tree_cursor, h);
    let lines: Vec<Line> = app
        .tree
        .entries
        .iter()
        .enumerate()
        .skip(app.tree_offset)
        .take(h)
        .map(|(i, e)| if i == app.tree_cursor { tree_row(e).style(selected()) } else { tree_row(e) })
        .collect();
    f.render_widget(Paragraph::new(lines), list);
}

fn tree_row(e: &tree::Entry) -> Line<'static> {
    let (marker, style) = if e.dir {
        (if e.expanded { "▾ " } else { "▸ " }, Style::default().fg(Color::Blue).add_modifier(Modifier::BOLD))
    } else {
        ("  ", Style::default())
    };
    Line::from(vec![Span::raw("  ".repeat(e.depth)), Span::styled(marker, dim()), Span::styled(e.name.clone(), style)])
}

/// The tree's row under the cursor again, running on over the file, when
/// the pane cuts its name short. Only while the keyboard is in the tree.
fn draw_long_name(f: &mut Frame, app: &App, pane: Rect, main: Rect) {
    let Some(e) = app.tree.entries.get(app.tree_cursor) else { return };
    let row = tree_row(e).style(selected());
    let y = app.list_top + app.tree_cursor.saturating_sub(app.tree_offset) as u16;
    if row.width() <= pane.width as usize || y >= pane.bottom() || app.active.is_some() || app.line_cursor.is_some() {
        return;
    }
    let area = Rect { x: pane.x, y, width: (row.width() as u16 + 1).min(main.width), height: 1 };
    f.render_widget(Clear, area);
    f.render_widget(Paragraph::new(row), area);
}

fn toggle(label: &str, on: bool) -> Span<'static> {
    if on {
        Span::styled(format!(" {label} "), selected())
    } else {
        Span::styled(format!(" {label} "), dim())
    }
}

fn draw_search(f: &mut Frame, app: &mut App, area: Rect) {
    let [input, files_input, info, list] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(0),
    ])
    .areas(area);
    let q = &app.query;
    let toggles = vec![toggle("Aa", q.case), toggle("ab", q.word), toggle(".*", q.regex)];
    let tw: u16 = 12;
    let [qa, ta] = Layout::horizontal([Constraint::Min(1), Constraint::Length(tw)]).areas(input);
    // The field being typed into is bold and has the cursor.
    let field = |label: &'static str, text: &str, active: bool| {
        let label_style =
            if active { Style::default().fg(Color::Blue).add_modifier(Modifier::BOLD) } else { dim() };
        let mut spans = vec![Span::styled(label, label_style)];
        if active {
            spans.push(Span::styled(text.to_string(), Style::default().add_modifier(Modifier::BOLD)));
            spans.push(Span::styled("▏", Style::default().fg(Color::Blue)));
        } else if text.is_empty() && label.starts_with("files") {
            spans.push(Span::styled("all  (Tab: *.py, or words in the path)", dim()));
        } else {
            spans.push(Span::raw(text.to_string()));
        }
        Paragraph::new(Line::from(spans))
    };
    f.render_widget(field("search ", &q.text, app.typing && !app.in_files), qa);
    f.render_widget(Paragraph::new(Line::from(toggles)), ta);
    f.render_widget(field("files  ", &q.files, app.typing && app.in_files), files_input);

    let files = app.results.len();
    let stats = if let Some(e) = &app.search_error {
        Line::styled(e.lines().last().unwrap_or(e).to_string(), Style::default().fg(Color::Red))
    } else if q.text.is_empty() {
        Line::styled("type to search the files", dim())
    } else {
        let mut s = format!("{} hits in {} files", app.hit_count, files);
        if app.searching {
            s.push_str(", searching…");
        } else if app.truncated {
            s.push_str(", stopped at the limit");
        } else if app.hit_count == 0 {
            s = "no hits".into();
        }
        Line::styled(s, dim())
    };
    f.render_widget(Paragraph::new(stats), info);

    app.list_top = list.y;
    let h = list.height as usize;
    follow(&mut app.res_offset, app.res_cursor, h);
    // Keep the file heading in view when its first hit is selected.
    if app.res_offset == app.res_cursor && app.res_cursor > 0 {
        app.res_offset -= 1;
    }
    let re = q.regex();
    let lines: Vec<Line> = app
        .rows
        .iter()
        .enumerate()
        .skip(app.res_offset)
        .take(h)
        .map(|(i, row)| match *row {
            Row::File(fi) => {
                let r = &app.results[fi];
                Line::from(vec![
                    Span::styled(app.rel(&r.path).into_owned(), Style::default().fg(Color::Blue).add_modifier(Modifier::BOLD)),
                    Span::styled(format!("  {}", r.hits.len()), dim()),
                ])
            }
            Row::Hit(fi, hi) => {
                let hit = &app.results[fi].hits[hi];
                let text = hit.text.trim_start();
                let marks: Vec<(usize, usize)> =
                    re.as_ref().map(|r| r.find_iter(text).map(|m| (m.start(), m.end())).collect()).unwrap_or_default();
                let mut spans = vec![Span::styled(format!("{:>5}  ", hit.line), dim())];
                spans.extend(overlay(&[(Style::default(), text)], &marks, mark()));
                let line = Line::from(spans);
                // A full bar when the keyboard is here, a faint one while
                // it is still in the fields above.
                match (i == app.res_cursor, app.typing) {
                    (true, false) => line.style(selected()),
                    (true, true) => line.style(faint_bar()),
                    _ => line,
                }
            }
        })
        .collect();
    f.render_widget(Paragraph::new(lines), list);
}

/// The preview first (italic: it follows the tree and the search), then the
/// kept files in the order Alt+1, Alt+2… reach them, then the keys for all of it.
fn draw_tabs(f: &mut Frame, app: &App, area: Rect, shown: &str) {
    let name = |p: &std::path::Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // The tab on screen carries the file's path; the rest, names.
    let label = |on: bool, short: String| if on && app.picker.is_none() { shown.to_string() } else { short };
    let style = |on: bool| if on { selected().add_modifier(Modifier::BOLD) } else { Style::default() };
    // While browsing, the browsed file leads the bar in italics; inside a
    // tab only the kept files show.
    let mut spans = vec![];
    if app.active.is_none() {
        let preview = label(true, app.browsed().map(|(p, _)| name(&p)).unwrap_or_default());
        spans.push(Span::styled(format!(" {preview} "), style(true).add_modifier(Modifier::ITALIC)));
    }
    for (i, tab) in app.tabs.iter().enumerate() {
        if !spans.is_empty() {
            spans.push(Span::styled("│", dim()));
        }
        // a dot for text not saved yet
        let unsaved = if tab.dirty() { "● " } else { "" };
        let on = app.active == Some(i);
        spans.push(Span::styled(format!(" {unsaved}{} ", label(on, name(&tab.path))), style(on)));
    }
    spans.push(Span::styled("   Ctrl+←/→ switch  Alt+1, Alt+2… go  Ctrl+W close", dim()));
    f.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn draw_preview(f: &mut Frame, app: &mut App, area: Rect) {
    let area = Rect { x: area.x + 1, width: area.width.saturating_sub(1), ..area };
    // One row above the file: its path and line, or with files kept open
    // the tab bar, where the tab on screen carries the path.
    let [head, body] = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(area);
    app.preview_height = body.height as usize;
    app.preview_top = body.y;
    app.sync_preview();
    let Some((path, focus)) = app.selected() else { return };
    let line = app.line_cursor.map(|c| c + 1).or(focus);
    if app.tabs.is_empty() {
        let mut title = vec![Span::styled(app.rel(&path).into_owned(), Style::default().add_modifier(Modifier::BOLD))];
        if let Some(l) = line {
            title.push(Span::styled(format!(":{l}"), dim()));
        }
        f.render_widget(Paragraph::new(Line::from(title)), head);
    } else {
        let shown = app.rel(&path).into_owned();
        draw_tabs(f, app, head, &shown);
    }

    if path.is_dir() {
        let kids = tree::children(&path, 0, app.tree.hidden);
        let lines: Vec<Line> = kids
            .iter()
            .take(body.height as usize)
            .map(|e| {
                if e.dir {
                    Line::styled(format!("{}/", e.name), Style::default().fg(Color::Blue))
                } else {
                    Line::raw(e.name.clone())
                }
            })
            .collect();
        f.render_widget(Paragraph::new(lines), body);
        return;
    }

    let h = body.height as usize;
    // Marked in the text: what Ctrl+F looks for, else the search's hits.
    let finding = app.find.active;
    let re = app.find.regex().or_else(|| if app.mode == Mode::Search { app.query.regex() } else { None });
    let dark_focus = faint_bar();
    // Clamp the scroll and the picked line before colouring down to them.
    let len = app.view_doc(&path, 0).lines.len();
    let last = len.saturating_sub(1);
    let width = len.to_string().len().max(3);
    app.text_x = body.x + width as u16 + 1;
    let text_width = (body.width as usize).saturating_sub(width + 1);
    // While typing: the cursor, the selection, the first column shown.
    let typing = app.edit_view(text_width);
    app.preview_scroll = app.preview_scroll.min(last);
    if let Some(c) = app.line_cursor {
        let c = c.min(last);
        if app.follow_cursor {
            follow(&mut app.preview_scroll, c, h);
            app.line_cursor = Some(c);
        } else if typing.is_none() {
            // Scrolled: the picked line stays on screen.
            app.line_cursor = Some(c.clamp(app.preview_scroll, (app.preview_scroll + h).saturating_sub(1).min(last)));
        }
    }
    let scroll = app.preview_scroll;
    let picked = app.line_cursor;
    let picked_style = Style::default().bg(Color::Indexed(if crate::highlight::prefers_dark_cached() { 24 } else { 153 }));
    let doc = app.view_doc(&path, scroll + h);
    if let Some(note) = &doc.note {
        f.render_widget(Paragraph::new(Line::styled(note.clone(), dim())), body);
        return;
    }
    let lines: Vec<Line> = (scroll..(scroll + h).min(doc.lines.len()))
        .map(|i| {
            let pieces = doc.pieces(i);
            let text = &doc.lines[i];
            let Some((_, selection, hscroll)) = typing else {
                // reading: search matches marked, the picked line barred
                let marks: Vec<(usize, usize)> =
                    re.as_ref().map(|r| r.find_iter(text).map(|m| (m.start(), m.end())).collect()).unwrap_or_default();
                let gutter = if picked == Some(i) {
                    Span::styled(format!("{:>width$}▶", i + 1), Style::default().add_modifier(Modifier::BOLD))
                } else {
                    Span::styled(format!("{:>width$} ", i + 1), dim())
                };
                let mut spans = vec![gutter];
                spans.extend(overlay(&pieces, &marks, mark()));
                let line = Line::from(spans);
                return if picked == Some(i) {
                    line.style(picked_style)
                } else if focus == Some(i + 1) {
                    line.style(dark_focus)
                } else {
                    line
                };
            };
            // typing: the selection shown (or what Ctrl+F found), long
            // lines shifted to the cursor
            let byte = |col: usize| text.char_indices().nth(col).map_or(text.len(), |(b, _)| b);
            let (marks, style): (Vec<(usize, usize)>, Style) = match &re {
                Some(r) if finding => (r.find_iter(text).map(|m| (m.start(), m.end())).collect(), mark()),
                _ => (
                    selection
                        .filter(|((r0, _), (r1, _))| (*r0..=*r1).contains(&i))
                        .map(|((r0, c0), (r1, c1))| {
                            (if i == r0 { byte(c0) } else { 0 }, if i == r1 { byte(c1) } else { text.len() })
                        })
                        .into_iter()
                        .collect(),
                    selected(),
                ),
            };
            let number = if picked == Some(i) { Style::default().add_modifier(Modifier::BOLD) } else { dim() };
            let mut spans = vec![Span::styled(format!("{:>width$} ", i + 1), number)];
            spans.extend(clip(overlay(&pieces, &marks, style), hscroll, text_width));
            Line::from(spans)
        })
        .collect();
    f.render_widget(Paragraph::new(lines), body);
    if let Some(((row, col), _, hscroll)) = typing {
        if (scroll..scroll + h).contains(&row) {
            let x = app.text_x + (col - hscroll) as u16;
            f.set_cursor_position((x.min(body.right().saturating_sub(1)), body.y + (row - scroll) as u16));
        }
    }
}

/// `spans` from character `skip` on, at most `width` characters.
fn clip(spans: Vec<Span<'static>>, mut skip: usize, mut width: usize) -> Vec<Span<'static>> {
    let mut out = vec![];
    for span in spans {
        let chars = span.content.chars().count();
        if skip >= chars {
            skip -= chars;
            continue;
        }
        let text: String = span.content.chars().skip(skip).take(width).collect();
        skip = 0;
        width -= text.chars().count();
        out.push(Span::styled(text, span.style));
        if width == 0 {
            break;
        }
    }
    out
}

/// The file picker: a box at the top centre, over the panes.
fn draw_picker(f: &mut Frame, app: &mut App) {
    let Some(picker) = app.picker.as_mut() else { return };
    let screen = f.area();
    let width = screen.width.saturating_sub(4).min(90);
    let height = screen.height.saturating_sub(3).min(16);
    if width < 20 || height < 4 {
        return;
    }
    let area = Rect { x: screen.x + (screen.width - width) / 2, y: screen.y, width, height };
    f.render_widget(Clear, area);
    let block = Block::bordered()
        .border_style(Style::default().fg(Color::Blue))
        .title(format!(" go to file  {}/{} ", picker.len(), picker.total()));
    let inner = block.inner(area);
    f.render_widget(block, area);
    let [input, list] = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(inner);
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(picker.query.clone(), Style::default().add_modifier(Modifier::BOLD)),
            Span::styled("▏", Style::default().fg(Color::Blue)),
        ])),
        input,
    );
    let h = list.height as usize;
    follow(&mut picker.offset, picker.cursor, h);
    let lines: Vec<Line> = (picker.offset..picker.offset + h)
        .filter_map(|row| Some((row, picker.get(row)?)))
        .map(|(row, file)| {
            // the folder dim, the file's own name plain
            let cut = file.rfind('/').map_or(0, |i| i + 1);
            let line = Line::from(vec![Span::styled(file[..cut].to_string(), dim()), Span::raw(file[cut..].to_string())]);
            if row == picker.cursor { line.style(selected()) } else { line }
        })
        .collect();
    f.render_widget(Paragraph::new(lines), list);
}

fn draw_status(f: &mut Frame, app: &App, area: Rect) {
    let line = if let Some(m) = &app.message {
        Line::styled(m.clone(), Style::default().fg(Color::Red))
    } else if let Some(n) = &app.notice {
        Line::styled(n.clone(), Style::default().fg(Color::Green))
    } else if app.find.active {
        let blue = Style::default().fg(Color::Blue);
        let count = match app.find.count {
            _ if app.find.text.is_empty() => String::new(),
            (_, 0) => "no match  ".into(),
            (i, n) => format!("{i} of {n}  "),
        };
        Line::from(vec![
            Span::styled("find ", blue.add_modifier(Modifier::BOLD)),
            Span::styled(app.find.text.clone(), Style::default().add_modifier(Modifier::BOLD)),
            Span::styled("▏", blue),
            Span::styled(format!("  {count}Enter ↓ next  ↑ previous  Esc done  Ctrl+F again: all files"), dim()),
        ])
    } else {
        let hints = if app.picker.is_some() {
            "words of the path, *.py, !not  ↑↓ choose  Enter open in a tab, the tree follows  Esc cancel"
        } else if app.editing {
            "typing  Ctrl+S save  Ctrl+F find  Ctrl+O other file  Ctrl+Z undo  Ctrl+Y redo  Shift+arrows select  Ctrl+C/X/V copy cut paste  Ctrl+A all  Esc stop typing  Ctrl+W close"
        } else if app.line_cursor.is_some() && app.active.is_some() {
            "↑↓ move in the file  d u half page  Ctrl+F find  Ctrl+O other file  Enter type here  m micro  ← h to the explorer  Ctrl+←/→ explorer and tabs  Shift+↑↓ scroll  Ctrl+W close  Ctrl+Shift+F search"
        } else if app.line_cursor.is_some() {
            "↑↓ pick line  d u half page  Ctrl+F find  Ctrl+O other file  Enter type here  m micro  ← back to the tree  Shift+↑↓ scroll  t keep as tab  click a line to pick it"
        } else if app.active.is_some() {
            "→ back into the file  Enter type in it  m micro  ↑↓ browse  Ctrl+PgUp/PgDn tabs  Ctrl+W close tab  Ctrl+Shift+P file"
        } else {
            match (app.mode, app.sidebar) {
            (Mode::Browse, true) if app.filtering => "words of the path, *.py, !not  Tab or ↓ into the tree  Esc all files",
            (Mode::Browse, true) if !app.tree_filter.is_empty() => "↑↓ move  → open / into file  ← close  Enter type in it  t keep as tab  Shift+Tab change the filter  Esc all files  Ctrl+Shift+F search  q quit",
            (Mode::Browse, true) => "↑↓ move  → open / into file  ← close  Shift+Tab filter files  Enter type in it  m micro  t keep as tab  Shift+↑↓ scroll  Alt+←→ width  Ctrl+Shift+F search  Ctrl+Shift+P file  Ctrl+Shift+B pane  Ctrl+Shift+G ggd  Ctrl+Shift+T shell  q quit",
            (Mode::Search, true) if app.typing => "type to search  Tab: files field, then down the results  Alt+C case  Alt+W word  Alt+R regex  Esc tree",
            (Mode::Search, true) => "↑↓ jk hits  Tab next file  → l into file  Enter type in it  m micro  t keep as tab  Shift+↑↓ scroll  Shift+Tab or Ctrl+Shift+F back to the box  Esc tree",
            (Mode::Browse, false) => "↑↓ scroll  Enter type in it  m micro  Ctrl+Shift+B show pane  Ctrl+Shift+E tree  Ctrl+Shift+F search  q quit",
            (Mode::Search, false) => "↑↓ hits  → into file  Enter type in it  m micro  Ctrl+Shift+B show pane  Ctrl+Shift+E tree  Esc tree",
            }
        };
        Line::styled(hints, dim())
    };
    // Where the cursor is, at the right end as editors show it.
    let position = match app.position() {
        Some((line, Some(col))) => format!(" Ln {line}, Col {col} "),
        Some((line, None)) => format!(" Ln {line} "),
        None => String::new(),
    };
    let [hints_area, position_area] =
        Layout::horizontal([Constraint::Min(0), Constraint::Length(position.chars().count() as u16)]).areas(area);
    f.render_widget(Paragraph::new(line), hints_area);
    f.render_widget(Paragraph::new(position), position_area);
}

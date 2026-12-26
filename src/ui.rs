//! Two panes and a status line. Left: the tree, or the search box with its
//! results grouped by file. Right: the selected file.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::app::{App, Mode, Row, Side};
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
    draw_palette(f, app);
}

fn draw_panes(f: &mut Frame, app: &mut App) {
    let [main, status] = Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(f.area());
    app.main_area = main;
    app.blame_note = None;
    app.map = None;
    if !app.sidebar {
        app.divider_x = None;
        app.list_area = Rect::default();
        app.preview_area = main;
        draw_preview(f, app, main);
        draw_status(f, app, status);
        return;
    }
    let share = |pct: u16| (main.width as u32 * pct as u32 / 100) as u16;
    // The tree, or the search, floats over the file, which keeps the full
    // width and does not move: on the right, where lines seldom reach, or
    // where CSF_SIDE says. At a side the tree's box fits its names, within
    // limits, unless its width was set by hand; along the bottom the box
    // is as wide as the file. The row with the file's path, or the tabs,
    // stays in sight.
    app.preview_area = main;
    draw_preview(f, app, main);
    let width = if app.mode == Mode::Search || app.sidebar_fixed {
        share(app.sidebar_pct)
    } else {
        (app.tree.name_width() as u16 + 3).clamp(share(20), share(45))
    };
    let width = width.min(main.width);
    let tall = Rect { y: main.y + 1, width, height: main.height.saturating_sub(1), ..main };
    let low = (main.height * 2 / 5).max(6).min(main.height.saturating_sub(1));
    let area = match app.tree_side {
        Side::Right => Rect { x: main.right() - width, ..tall },
        Side::Left => tall,
        Side::Bottom => Rect { y: main.bottom() - low, height: low, ..main },
    };
    app.divider_x = match app.tree_side {
        Side::Right => Some(area.x),
        Side::Left => Some(area.right().saturating_sub(1)),
        Side::Bottom => None,
    };
    app.list_area = area;
    let block = Block::bordered().border_style(Style::default().fg(Color::Blue));
    let inner = block.inner(area);
    f.render_widget(Clear, area);
    f.render_widget(block, area);
    if app.mode == Mode::Search {
        draw_search(f, app, inner);
    } else {
        draw_tree(f, app, inner);
        draw_long_name(f, app, inner, main);
    }
    draw_status(f, app, status);
}

/// Who changed each line last, in a box over the right of the file, row
/// for row with it; a commit is named on its first line only. The bottom
/// line of the screen tells the picked line's commit in full.
fn draw_blame(f: &mut Frame, app: &mut App, body: Rect, path: &std::path::Path, scroll: usize, picked: Option<usize>) {
    let width = 26.min(body.width / 2);
    let area = Rect { x: body.right() - width, width, ..body };
    let block = Block::bordered().border_style(Style::default().fg(Color::Blue)).title(" blame ");
    let inner = block.inner(area);
    f.render_widget(Clear, area);
    f.render_widget(block, area);
    let Some(blame) = app.blame_of(path) else {
        f.render_widget(Paragraph::new(Line::styled("not in git", dim())), inner);
        return;
    };
    // the box's border takes the first row of the file: start one down
    let lines: Vec<Line> = (scroll + 1..scroll + 1 + inner.height as usize)
        .map(|i| {
            let Some(line) = blame.get(i) else { return Line::raw("") };
            let first = i == scroll + 1 || blame.get(i - 1).is_none_or(|above| above.commit != line.commit);
            let text = match (first, line.commit.is_empty()) {
                (false, _) => "│".to_string(),
                (true, true) => "not committed".to_string(),
                (true, false) => format!("{} {:<4} {}", line.commit, line.age(), line.author),
            };
            if picked == Some(i) { Line::styled(text, Style::default().add_modifier(Modifier::BOLD)) } else { Line::styled(text, dim()) }
        })
        .collect();
    f.render_widget(Paragraph::new(lines), inner);
    if let Some(line) = picked.and_then(|i| blame.get(i)).filter(|l| !l.commit.is_empty()) {
        let ago = if line.age() == "today" { line.age() } else { format!("{} ago", line.age()) };
        app.blame_note = Some(format!("{} {}, {ago}: {}", line.commit, line.author, line.summary));
    }
}

/// CTRL, SHIFT and F in letters five rows high.
const BANNER: [&str; 17] = [
    " ████ █████ ████  █    ",
    "█       █   █   █ █    ",
    "█       █   ████  █    ",
    "█       █   █  █  █    ",
    " ████   █   █   █ █████",
    "",
    " ████ █   █ ███ █████ █████",
    "█     █   █  █  █       █  ",
    " ███  █████  █  ████    █  ",
    "    █ █   █  █  █       █  ",
    "████  █   █ ███ █       █  ",
    "",
    "█████",
    "█    ",
    "████ ",
    "█    ",
    "█    ",
];

/// The banner with stars about it: the letters solid, stars and dots thick
/// over and among them and thinning out to the right. The same every time: where each one
/// goes comes from its place.
fn starry_banner() -> Vec<Line<'static>> {
    const WIDTH: usize = 46;
    let solid = |row: isize, col: usize| {
        usize::try_from(row).ok().and_then(|r| BANNER.get(r)).and_then(|l| l.chars().nth(col)) == Some('█')
    };
    let blue = Style::default().fg(Color::Blue);
    // two rows of sky above the letters and one below
    (-2..=BANNER.len() as isize)
        .map(|row| {
            let mut spans = vec![Span::raw("   ")];
            for col in 0..WIDTH {
                let r = (row + 2) as usize;
                let chance = (r * 37 + col * 61 + r * col * 13 + r * r * 7 + 11) % 100;
                // one cell in five at the left, next to none at the far right
                let often = 20 * (WIDTH - col) / WIDTH;
                // not right against a letter: the stars stay clear of the strokes
                let near = (col.saturating_sub(1)..=col + 1).any(|c| solid(row, c));
                spans.push(if solid(row, col) {
                    Span::styled("█", blue)
                } else if !near && chance < often {
                    Span::styled(["*", "·", "·", "✦"][chance % 4], dim())
                } else {
                    Span::raw(" ")
                });
            }
            Line::from(spans)
        })
        .collect()
}

/// The opening screen, before any key: the name in large letters where
/// there is room, and the keys to start with.
fn draw_splash(f: &mut Frame, area: Rect) {
    let keys = [
        ("↑ ↓  j k", "move in the tree"),
        ("→ ←  l h", "open and close a folder"),
        ("Enter  Esc", "into a file, and back out"),
        ("d u  Space w", "in a file: half a page, a page, down and up"),
        ("g G", "in a file: the top, the bottom"),
        ("Ctrl+P", "go to a file by name"),
        ("Ctrl+F", "find: a name in the tree, text in a file"),
        ("Ctrl+Shift+F", "search in all files"),
        ("Ctrl+Shift+P", "every command, with its key"),
    ];
    let blue = Style::default().fg(Color::Blue);
    let mut lines: Vec<Line> = vec![];
    if area.height as usize >= BANNER.len() + keys.len() + 8 && area.width >= 52 {
        lines.extend(starry_banner());
        lines.push(Line::raw(""));
    } else {
        lines.push(Line::styled("   ctrl shift f", blue.add_modifier(Modifier::BOLD)));
    }
    lines.push(Line::styled("   by idealformstudio", dim()));
    lines.push(Line::raw(""));
    lines.push(Line::raw(""));
    lines.extend(keys.iter().map(|(key, what)| {
        Line::from(vec![Span::styled(format!("   {key:<14}"), Style::default().add_modifier(Modifier::BOLD)), Span::styled(*what, dim())])
    }));
    let top = area.height.saturating_sub(lines.len() as u16) / 3;
    let area = Rect { y: area.y + top, height: area.height - top, ..area };
    f.render_widget(Paragraph::new(lines), area);
}

/// The command palette: a box at the top centre, over everything. A
/// command's key is at the end of its row.
fn draw_palette(f: &mut Frame, app: &App) {
    let Some(palette) = &app.palette else { return };
    let screen = f.area();
    let shown = palette.shown();
    let width = screen.width.saturating_sub(4).min(60);
    // (a row is kept for "nothing by that name": the box must not vanish
    // while it still has the keyboard)
    let height = (shown.len().max(1) as u16 + 3).min(screen.height.saturating_sub(1));
    if width < 10 || height < 3 {
        return;
    }
    let area = Rect { x: screen.x + (screen.width - width) / 2, y: screen.y, width, height };
    let blue = Style::default().fg(Color::Blue);
    let block = Block::bordered()
        .border_style(blue)
        .title(" commands ")
        .title_bottom(Line::styled(" ↑↓ or Tab choose  Enter run  Esc close ", dim()));
    let inner = block.inner(area);
    f.render_widget(Clear, area);
    f.render_widget(block, area);
    let [input, list] = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(inner);
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("> ", blue.add_modifier(Modifier::BOLD)),
            Span::styled(palette.text.clone(), Style::default().add_modifier(Modifier::BOLD)),
            Span::styled("▏", blue),
        ])),
        input,
    );
    let h = list.height as usize;
    let first = (palette.cursor + 1).saturating_sub(h);
    let room = list.width as usize;
    let lines: Vec<Line> = shown
        .iter()
        .enumerate()
        .skip(first)
        .take(h)
        .map(|(i, c)| {
            let gap = room.saturating_sub(c.name.chars().count() + c.key.chars().count() + 2);
            // the topic dim, the command plain, its key at the end
            let (topic, name) = c.name.split_once(": ").unwrap_or(("", c.name));
            let line = Line::from(vec![
                Span::styled(format!(" {topic}: "), dim()),
                Span::raw(format!("{name}{}", " ".repeat(gap))),
                Span::styled(format!("{} ", c.key), dim()),
            ]);
            if i == palette.cursor { line.style(selected()) } else { line }
        })
        .collect();
    if shown.is_empty() {
        let none = Line::styled(" no command by that name: Backspace, or Esc to close", dim());
        return f.render_widget(Paragraph::new(none), list);
    }
    f.render_widget(Paragraph::new(lines), list);
}

/// A picture, as large as fits, with its size in pixels above it.
fn draw_picture(f: &mut Frame, app: &mut App, body: Rect, path: &std::path::Path) {
    let room = (body.width.saturating_sub(1), body.height.saturating_sub(1));
    if app.picture.as_ref().is_none_or(|(p, r, _)| p != path || *r != room) {
        app.picture = Some((path.to_path_buf(), room, crate::picture::draw(path, room.0, room.1)));
    }
    let lines = match &app.picture.as_ref().expect("set above").2 {
        Ok(((w, h), picture)) => {
            let mut lines = vec![Line::styled(format!("{w} × {h} pixels"), dim())];
            lines.extend(picture.iter().cloned());
            lines
        }
        Err(why) => vec![Line::styled(why.clone(), dim())],
    };
    f.render_widget(Paragraph::new(lines), body);
}

/// The whole file as a narrow box at the right while finding: a speck
/// where the text is found, yellow, and in the terminal's own text colour
/// (white on dark, black on light) for the match the cursor is on; a blue
/// box around the part of the file on screen.
/// Returns where its rows are and how many lines each stands for, for a
/// click on it.
fn draw_map(
    f: &mut Frame,
    body: Rect,
    len: usize,
    shown: std::ops::Range<usize>,
    found: &[usize],
    at: usize,
) -> Option<(Rect, usize)> {
    if body.width < 30 || body.height < 4 {
        return None;
    }
    let area = Rect { x: body.right() - 5, width: 5, ..body };
    let block = Block::bordered().border_style(dim());
    let inner = block.inner(area);
    // One row of the box is this many lines; a short file is not stretched.
    let rows = inner.height as usize;
    let per = len.div_ceil(rows).max(1);
    let on_screen = |row: usize| row * per < shown.end.min(len) && shown.start < (row + 1) * per;
    let blue = Style::default().fg(Color::Blue).add_modifier(Modifier::BOLD);
    let yellow = Style::default().fg(Color::Yellow);
    let lines: Vec<Line> = (0..rows)
        .map(|row| {
            let slice = row * per..(row + 1) * per;
            let has = |line: &usize| slice.contains(line);
            let mark = if has(&at) && found.contains(&at) {
                Span::styled("•", Style::default().add_modifier(Modifier::BOLD))
            } else if found.iter().any(has) {
                Span::styled("•", yellow)
            } else {
                Span::raw(" ")
            };
            // the sides of the box around what is on screen
            let (left, right) = match (on_screen(row), row > 0 && on_screen(row - 1), on_screen(row + 1)) {
                (false, ..) => (" ", " "),
                (true, false, false) => ("[", "]"),
                (true, false, true) => ("┏", "┓"),
                (true, true, false) => ("┗", "┛"),
                (true, true, true) => ("┃", "┃"),
            };
            Line::from(vec![Span::styled(left, blue), mark, Span::styled(right, blue)])
        })
        .collect();
    f.render_widget(Clear, area);
    f.render_widget(block, area);
    f.render_widget(Paragraph::new(lines), inner);
    Some((inner, per))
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
    } else if app.changed_only {
        Line::from(vec![
            Span::styled("changed ", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
            Span::raw(app.changes.len().to_string()),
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
        .map(|(i, e)| if i == app.tree_cursor { tree_row(app, e).style(selected()) } else { tree_row(app, e) })
        .collect();
    f.render_widget(Paragraph::new(lines), list);
}

/// A row of the tree. What git says has changed is in colour with its
/// letter: yellow `M` modified, green `A` new; a folder with changes in it
/// has a dot.
fn tree_row(app: &App, e: &tree::Entry) -> Line<'static> {
    let (marker, mut style) = if e.dir {
        (if e.expanded { "▾ " } else { "▸ " }, Style::default().fg(Color::Blue).add_modifier(Modifier::BOLD))
    } else {
        ("  ", Style::default())
    };
    let change = match app.changes.get(&e.path) {
        Some(&(kind, _)) if !e.dir => {
            let colour = if kind == 'M' { Color::Yellow } else { Color::Green };
            style = style.fg(colour);
            Some(Span::styled(format!(" {kind}"), Style::default().fg(colour)))
        }
        _ if e.dir && app.changed_dirs.contains(&e.path) => Some(Span::styled(" •", Style::default().fg(Color::Yellow))),
        _ => None,
    };
    let mut spans = vec![Span::raw("  ".repeat(e.depth)), Span::styled(marker, dim()), Span::styled(e.name.clone(), style)];
    spans.extend(change);
    Line::from(spans)
}

/// The tree's row under the cursor again, running out over the file,
/// when the box cuts its name short. Only while the keyboard is in the
/// tree.
fn draw_long_name(f: &mut Frame, app: &App, pane: Rect, main: Rect) {
    let Some(e) = app.tree.entries.get(app.tree_cursor) else { return };
    let row = tree_row(app, e).style(selected());
    let y = app.list_top + app.tree_cursor.saturating_sub(app.tree_offset) as u16;
    if row.width() <= pane.width as usize || y >= pane.bottom() || app.active.is_some() || app.line_cursor.is_some() {
        return;
    }
    let width = (row.width() as u16).min(main.width);
    // away from the edge the box sits at
    let x = if app.tree_side == Side::Right { pane.right() - width } else { pane.x };
    let area = Rect { x, y, width, height: 1 };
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
fn draw_tabs(f: &mut Frame, app: &mut App, area: Rect, shown: &str) {
    // The tabs keep their places and their widths, whichever is on screen:
    // a number (Alt+1…) and the file's name. The path of the file on
    // screen is at the other end of the row, in italics while it is only
    // browsed and not a tab.
    let mut spans = vec![];
    (app.tab_row, app.tab_spots) = (area.y, vec![]);
    let mut x = area.x;
    for (i, tab) in app.tabs.iter().enumerate() {
        if i > 0 {
            spans.push(Span::styled("│", dim()));
            x += 1;
        }
        let name = tab.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        // a dot for text not saved yet
        let unsaved = if tab.dirty() { "● " } else { "" };
        let on = app.active == Some(i) && app.prompt.is_none();
        let style = if on { selected().add_modifier(Modifier::BOLD) } else { Style::default() };
        let label = Span::styled(format!(" {} {unsaved}{name} ", i + 1), style);
        app.tab_spots.push(x..x + label.width() as u16);
        x += label.width() as u16;
        spans.push(label);
    }
    // The tab of a new file, its name being typed in it.
    let mut naming = None;
    if let Some((crate::app::Ask::New(dir), text)) = &app.prompt {
        if !spans.is_empty() {
            spans.push(Span::styled("│", dim()));
        }
        spans.push(Span::styled(format!(" {} {text}", app.tabs.len() + 1), selected().add_modifier(Modifier::BOLD)));
        spans.push(Span::styled("▏", Style::default().fg(Color::Blue)));
        let place = if *dir == app.root { String::new() } else { format!(" in {}/", app.rel(dir)) };
        naming = Some(format!("new file{place}"));
    }
    let tabs = Line::from(spans);
    let [left, right] =
        Layout::horizontal([Constraint::Length(tabs.width() as u16 + 2), Constraint::Min(0)]).areas(area);
    f.render_widget(Paragraph::new(tabs), left);
    let path = if let Some(naming) = naming {
        Span::styled(naming, Style::default().add_modifier(Modifier::ITALIC))
    } else if app.active.is_some() {
        Span::styled(shown.to_string(), Style::default().add_modifier(Modifier::BOLD))
    } else {
        Span::styled(format!("browsing {shown}"), Style::default().add_modifier(Modifier::ITALIC))
    };
    f.render_widget(Paragraph::new(Line::from(path)).right_aligned(), right);
}

fn draw_preview(f: &mut Frame, app: &mut App, area: Rect) {
    let area = Rect { x: area.x + 1, width: area.width.saturating_sub(1), ..area };
    // One row above the file: its path and line, or with files kept open
    // the tab bar, where the tab on screen carries the path.
    let [head, body] = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(area);
    app.preview_height = body.height as usize;
    app.preview_top = body.y;
    app.sync_preview();
    // A new file being named: its tab is there already, over an empty file.
    if matches!(app.prompt, Some((crate::app::Ask::New(_), _))) {
        draw_tabs(f, app, head, "");
        f.render_widget(Clear, body);
        return;
    }
    if app.splash {
        return draw_splash(f, body);
    }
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

    if crate::picture::is_picture(&path) {
        return draw_picture(f, app, body, &path);
    }

    // A table's heading keeps the top row while the rest scrolls under it.
    let table = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv") || e.eq_ignore_ascii_case("tsv"));
    let pinned = table && app.pin_head && !app.plain && !app.editing && body.height > 3;
    let head_row = Rect { height: 1, ..body };
    let body = if pinned { Rect { y: body.y + 1, height: body.height - 1, ..body } } else { body };
    (app.preview_height, app.preview_top) = (body.height as usize, body.y);
    if app.shift_for.as_deref() != Some(path.as_path()) {
        (app.shift_for, app.shift) = (Some(path.clone()), 0);
    }
    let shift = app.shift;

    let h = body.height as usize;
    app.total = (app.view_doc(&path, 0).lines.len(), table && !app.plain && !app.editing);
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
    if pinned && len > 1 {
        app.preview_scroll = app.preview_scroll.max(1); // line 1 is the heading, above
    }
    let scroll = app.preview_scroll;
    let picked = app.line_cursor;
    let picked_style = Style::default().bg(Color::Indexed(if crate::highlight::prefers_dark_cached() { 24 } else { 153 }));
    let plain = app.plain;
    let doc = app.view_doc(&path, scroll + h);
    if let Some(note) = &doc.note {
        f.render_widget(Paragraph::new(Line::styled(note.clone(), dim())), body);
        return;
    }
    // While finding: the lines it is found on, for the map of the file.
    let found: Vec<usize> = match &re {
        Some(r) if finding => (0..doc.lines.len()).filter(|&i| r.is_match(&doc.lines[i])).collect(),
        _ => vec![],
    };
    // While reading, a CSV is a table and Markdown is drawn; `v` for plain.
    let view = if typing.is_none() { crate::render::View::of(&path, &doc.lines, plain) } else { None };
    // How far sideways, in characters: whole columns of a table.
    let (shift, skip) = match &view {
        Some(crate::render::View::Table(widths, _)) => {
            let cols = shift.min(widths.len().saturating_sub(1));
            (cols, widths[..cols].iter().sum::<usize>() + 3 * cols)
        }
        _ => (shift.min(60), shift.min(60) * 8),
    };
    let row = |i: usize| -> Line<'static> {
            let drawn = view.as_ref().map(|v| v.line(&doc.lines, i));
            let drawn_text: Option<String> = drawn.as_ref().map(|p| p.iter().map(|(_, t)| t.as_str()).collect());
            let pieces = match &drawn {
                Some(p) => p.iter().map(|(s, t)| (*s, t.as_str())).collect(),
                None => doc.pieces(i),
            };
            let text: &str = drawn_text.as_deref().unwrap_or(&doc.lines[i]);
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
                spans.extend(clip(overlay(&pieces, &marks, mark()), skip, text_width));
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
    };
    let lines: Vec<Line> = (scroll..(scroll + h).min(doc.lines.len())).map(&row).collect();
    let heading = (pinned && !doc.lines.is_empty()).then(|| {
        let line = row(0);
        let style = line.style.add_modifier(Modifier::UNDERLINED);
        line.style(style)
    });
    app.shift = shift;
    f.render_widget(Paragraph::new(lines), body);
    if let Some(heading) = heading {
        f.render_widget(Paragraph::new(heading), head_row);
    }
    // The map and the blame sit at the right edge, or beside the tree's
    // box when that is open there.
    let beside = app.sidebar && app.tree_side == Side::Right && app.list_area.width > 0;
    let edge = if beside { app.list_area.x.clamp(body.x, body.right()) } else { body.right() };
    let free = Rect { width: edge - body.x, ..body };
    if !found.is_empty() {
        app.map = draw_map(f, free, len, scroll..scroll + h, &found, app.find.at.0);
    } else if app.blame_on && typing.is_none() && app.line_cursor.is_some() {
        draw_blame(f, app, free, &path, scroll, picked);
    }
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

fn draw_status(f: &mut Frame, app: &App, area: Rect) {
    let line = if let Some((ask, text)) = &app.prompt {
        let blue = Style::default().fg(Color::Blue);
        let label = match ask {
            crate::app::Ask::Rename(_) => "new name ".to_string(),
            crate::app::Ask::New(_) => String::new(),
        };
        if matches!(ask, crate::app::Ask::New(_)) {
            let hint = "type the file's name in its tab  Enter create and write  Esc cancel  a name ending in / is a folder";
            return f.render_widget(Paragraph::new(Line::styled(hint, dim())), area);
        }
        Line::from(vec![
            Span::styled(label, blue.add_modifier(Modifier::BOLD)),
            Span::styled(text.clone(), Style::default().add_modifier(Modifier::BOLD)),
            Span::styled("▏", blue),
            Span::styled("  Enter done  Esc cancel", dim()),
        ])
    } else if let Some(m) = &app.message {
        Line::styled(m.clone(), Style::default().fg(Color::Red))
    } else if let Some(n) = &app.notice {
        Line::styled(n.clone(), Style::default().fg(Color::Green))
    } else if let Some(note) = &app.blame_note {
        Line::from(vec![Span::raw(note.clone()), Span::styled("   B blame off", dim())])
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
        let hints = if app.editing {
            "typing  Ctrl+S save  Ctrl+F find  Ctrl+O other file  Ctrl+Z undo  Ctrl+Y redo  Shift+arrows select  Ctrl+C/X/V copy cut paste  Ctrl+A all  Esc stop typing  Ctrl+W close"
        } else if app.line_cursor.is_some() && app.active.is_some() {
            "↑↓ move in the file  Space w page  d u half  g G ends  / Ctrl+F find  ? commands  B blame  v plain or drawn  Ctrl+O other file  Enter type here  m micro  Esc q ⌫ back to the tree  [ ] or Alt+1… tabs  Shift+↑↓ scroll  Ctrl+W close  Ctrl+Shift+F search"
        } else if app.line_cursor.is_some() {
            "↑↓ pick line  Space w page  d u half  g G ends  / Ctrl+F find  ? commands  B blame  v plain or drawn  Ctrl+O other file  Enter type here  m micro  Esc q ⌫ Tab back  Shift+↑↓ scroll  t keep as tab  click a line to pick it"
        } else if app.active.is_some() {
            "Enter type in the file  m micro  ↑↓ browse  Ctrl+PgUp/PgDn tabs  Ctrl+W close tab  Ctrl+P go to file  Ctrl+Shift+P commands"
        } else {
            match (app.mode, app.sidebar) {
            (Mode::Browse, true) if app.filtering => "words of the path, *.py, !not  ↑↓ choose  Enter open in a tab  Tab into the tree  Esc all files  Ctrl+F again: search in files",
            (Mode::Browse, true) if !app.tree_filter.is_empty() => "↑↓ move  →← open, close folder  Enter into file  t keep as tab  / change the filter  Esc all files  Ctrl+Shift+F search  q quit",
            (Mode::Browse, true) => "↑↓ move  →← open, close folder  Enter into file  Tab into file, box stays  / Ctrl+F filter  t keep as tab  [ ] tabs  c changed only  Ctrl+N new  r rename  Del delete  m micro  Shift+↑↓ scroll  Alt+←→ width  Ctrl+Shift+F search  Ctrl+P file  Ctrl+Shift+P commands  Ctrl+Shift+B pane  Ctrl+Shift+G ggd  Ctrl+Shift+T shell  q quit",
            (Mode::Search, true) if app.typing => "type to search  Tab: files field, then down the results  Alt+C case  Alt+W word  Alt+R regex  Esc tree",
            (Mode::Search, true) => "↑↓ jk hits  Tab next file  Enter into file  m micro  t keep as tab  Shift+↑↓ scroll  Shift+Tab or Ctrl+Shift+F back to the box  Esc tree",
            (Mode::Browse, false) => "↑↓ scroll  Enter type in it  m micro  Ctrl+Shift+B show pane  Ctrl+Shift+E tree  Ctrl+Shift+F search  q quit",
            (Mode::Search, false) => "↑↓ hits  Enter into file  m micro  Ctrl+Shift+B show pane  Ctrl+Shift+E tree  Esc tree",
            }
        };
        Line::styled(hints, dim())
    };
    // Where the cursor is, at the right end as editors show it.
    let position = match app.position() {
        // where the cursor is, and of how many: lines, or rows of a table
        Some((line, Some(col))) => format!(" Ln {line} of {}, Col {col} ", app.total.0),
        Some((1, None)) if app.total.1 => format!(" heading, {} rows ", app.total.0.saturating_sub(1)),
        Some((line, None)) if app.total.1 => format!(" Row {} of {} ", line - 1, app.total.0.saturating_sub(1)),
        Some((line, None)) => format!(" Ln {line} of {} ", app.total.0),
        None => String::new(),
    };
    let [hints_area, position_area] =
        Layout::horizontal([Constraint::Min(0), Constraint::Length(position.chars().count() as u16)]).areas(area);
    f.render_widget(Paragraph::new(line), hints_area);
    f.render_widget(Paragraph::new(position), position_area);
}

# ctrlshiftf

`csf`: read a codebase in the terminal. Browse it as a tree, search it the
way VS Code's Ctrl+Shift+F does, and open your editor exactly at the hit.

Sibling of [ggd](https://github.com/idealformstudio/gitgraphd): one small binary,
no plugins, no language servers.

![csf: the tree, into a file, find in it, then search in all files](docs/csf.gif)

| The tree over a file | Search in all files |
| --- | --- |
| ![The tree floating over a file](docs/tree.png) | ![Search hits listed beside the file](docs/search.png) |

## Use

```sh
csf              # this folder
csf ~/dev/repo   # another folder
csf -s orders    # straight into a search
```

csf opens on its name in large letters with the four keys to start from;
the first key takes it away.

**File first.** The file has the whole width and never moves. The tree and
the search are boxes that float over its right side, where lines of code
seldom reach, and they step aside when you go into a file: Enter goes in,
Esc (or `q`, or Backspace) comes back out. Tab goes in and leaves the box
open, and Tab again comes back. `CSF_SIDE=left` or `bottom` puts the boxes
somewhere else.

**Browse.** Ctrl+Shift+E (Alt+E) is the tree: folders first, .gitignore
respected, a folder that holds only one folder on the same row as it
(`src/main/python`). The file under the cursor shows behind the box.

**Search.** Ctrl+Shift+F (or Alt+F, see below) is the search box. Results
come in as you type, grouped by file, every match highlighted in the list
and in the file. Esc goes back to the tree with that file selected.

**Go to file.** Ctrl+P opens the tree with the cursor in its filter:
type a few words of the path in any order (`sales py`, or `*.sql !test`,
read like the search's files field) and the tree narrows to the files
that match, their folders open. ↑ ↓ choose, Enter opens the file as a tab.
In the tree, Ctrl+F or `/` reaches the same filter: Ctrl+F finds in what
the keyboard is on, a name in the tree, text in a file.

**Reading.** In a file the keys are those of less: Space and `w` a page
down and up, `d` and `u` half a page, `g` and `G` the ends. Ctrl+F or `/`
finds in the file, with a map at the right edge of where it is found;
a click on the map goes there. `B`
shows git blame beside the file. Ctrl+O goes back to the file you were in
before, and again to return.

**Tables, Markdown, pictures.** While reading, a `.csv` or `.tsv` file is a table
with its columns in line, and Markdown is drawn: headings, lists, code,
tables, bold and links. One line of the file is still one row, so the cursor and
find work as ever; `v` shows the plain text and back, and typing is always
in the plain text.
In a table → and ← (or `l` and `h`) go sideways a column at a time, and
the heading row stays at the top while the rows scroll (`T` lets it scroll
with them); in other files they go sideways a few characters. A `.tsv` is
a table too. A picture (PNG, JPEG, GIF, WebP, BMP) is drawn in colour, two
pixels to a character cell: coarse, but it needs no graphics protocol, so
it works in any terminal and through tmux.

**Changes.** In a git repository the tree shows what has changed as it
happens: a modified file is yellow with an `M`, a new one green with an
`A`, and a folder with changes in it has a dot. `c` narrows the tree to
the changed files, and `c` again shows everything. Files written by
another program, an agent for one, are read again as they change.

**Commands.** Ctrl+Shift+P (Alt+P, F1 or `?`) lists every command for
where you are, each with its key at the end of the row; type a word or two
to narrow the list, Enter runs the one chosen. Where Ctrl+Shift+P arrives
as Ctrl+P, `>` in the go-to-file filter opens it too, as in VS Code.

**Files.** Ctrl+N (Alt+N) opens a tab for a new file, beside the file on
screen or in the folder the tree is on: type its name in the tab, and
Enter makes the file and puts you in it to write;
folders on the way are made, and a name ending in `/` makes a folder. In
the tree `r` gives a file or folder a new name and Delete (or
Shift+Backspace, or `D`), pressed twice, deletes it: to the trash where the desktop has one (`gio trash`, `trash`),
else for good.

**Tabs.** The file view normally previews whatever the tree or the search
is on. `t` keeps that file open as a tab, the keyboard staying where it is to keep more, and Ctrl+P always opens
one. Ctrl+PageDown and Ctrl+PageUp go round the tabs, Alt+1 to Alt+9 jump
to one, Ctrl+W closes it. A tab has the keyboard: ↑ ↓ move in its file,
which remembers where you were. Esc (or `q`) hands the keyboard back to the tree or
the results; Ctrl+← and Ctrl+→ step sideways through them and the tabs.

**Editing.** Enter on a file goes into it, to read and move about; Enter
again and you type on that line. Esc goes back the same way: out of
typing, then out of the file. The arrows stay where they are: in the tree
they open and close folders, in the file they move. The file becomes a tab, with a dot while it has unsaved
text. It is for the quick fix where you are reading, not a second editor:

| Key | |
|---|---|
| Ctrl+S | save |
| Ctrl+Z / Ctrl+Y | undo / redo |
| Shift+arrows, Ctrl+A | select, select all |
| Ctrl+C / Ctrl+X / Ctrl+V | copy / cut / paste, with the system clipboard |
| Ctrl+←/→, Home/End, PgUp/PgDn | by word, line, page |
| Esc | stop typing; the text stays in the tab |

Saving writes a temporary file and renames it over the old one. If the file
changed on disk since you opened it, csf says so and saves only on a second
Ctrl+S. Closing a tab or quitting with unsaved text asks first.

`m` opens the file in your editor program instead: `$VISUAL`, else
`$EDITOR`, else micro, at the line, and micro also gets the search so the
match is highlighted. Files csf could not write back exactly as they were
(tab characters, not UTF-8) open there on Enter too.

| Key | Browse | Search |
|---|---|---|
| ↑ ↓ (j k) | move | previous / next hit |
| → (l) | open folder | |
| ← (h) | close folder, or go to its parent | |
| Tab / Shift+Tab | | down / up: search text, files field, then file by file |
| Alt+↓ / Alt+↑ | | next / previous file |
| Enter | into the file; again: type in it | into the file at the hit; again: type there |
| in a file: Space f / b w, d / u, g / G, j e / k y | as in less: a page down / up, half a page, top / bottom, a line | same |
| B in a file | git blame beside the file: commit, age and author for each line | same |
| Esc (q, Backspace) in a file | back to the tree | back to the results |
| m | the file in the editor program | same, at the hit |
| Ctrl+Shift+F (Alt+F) | search box | search box (also /) |
| Ctrl+F (/) | in the tree: its filter; in a file: find in it; again: the search box, with that text | same |
| Ctrl+Shift+E (Alt+E) | tree box | tree box |
| Ctrl+P | go to file | Ctrl+Alt+P |
| Ctrl+Shift+P (Alt+P, F1, ?) | the commands, with their keys | same |
| t | keep the file as a tab | same, in the results |
| Ctrl+N (Alt+N) | a new file | Alt+N |
| r / Delete twice (Shift+Backspace, D) | rename / delete, in the tree | |
| c | only the changed files, and back | |
| Ctrl+→ / Ctrl+← | sideways: the tree or search, then each tab | same, outside typing |
| ] / [ (Ctrl+PgDn / Ctrl+PgUp, Ctrl+Tab / Ctrl+Shift+Tab), Alt+1…9, a click | next / previous tab, tab by number | same |
| Tab | into the file with the box open, and back | next file |
| Ctrl+W | close the tab | same, outside the search box |
| Ctrl+Shift+B (Alt+B) | hide or show the box | hide or show the box |
| Ctrl+Shift+G (Alt+G) | [ggd](https://github.com/idealformstudio/gitgraphd) on this folder | same |
| Ctrl+Shift+T (Alt+T, Ctrl+T) | a shell in this folder; `exit` returns to csf as you left it | same |
| Alt+C, Alt+W, Alt+R | | match case, whole word, regex |
| Ctrl+U, Ctrl+W | | clear the search, delete a word |
| PgUp PgDn, Shift+J K, wheel | scroll the preview | scroll the preview |
| . | show hidden files | |
| Esc | | back to the tree |
| q, Ctrl+Q, Ctrl+C | quit | Ctrl+Q quits |

Tab walks down: the search text, the files field, then the results file by
file. Shift+Tab walks back up the same way. In the results, letters navigate (`j` `k` `l`) instead
of editing the search; ↓ also gets you there, and Ctrl+Shift+F or `/` puts
the cursor back in the search text.

Tab moves to the **files** field under the search text. `*.py` works as
you expect. Plain words only have to be in the file's path, and all of them
must match: `*.py gold/` is Python files under a `gold` folder. `!` in
front excludes: `!test`.

Case is smart when Alt+C is off: lowercase matches any case, a capital
makes it exact, like ripgrep.

### Ctrl+Shift keys

Terminals send Ctrl+Shift+letter the same as Ctrl+letter (the old control
codes have no room for Shift), and tmux keeps Ctrl+B for itself. So csf
also takes Alt+F, Alt+E, Alt+B, Alt+G and Alt+P, and the terminal can send those for the
Ctrl+Shift keys. Without that, Ctrl+Shift+F arrives as Ctrl+F, which finds
in the file on screen: press it twice for the search box. In Alacritty:

```toml
[keyboard]
bindings = [
  { key = "F", mods = "Control|Shift", chars = "\u001bf" },  # Alt+F
  { key = "E", mods = "Control|Shift", chars = "\u001be" },  # Alt+E
  { key = "B", mods = "Control|Shift", chars = "\u001bb" },  # Alt+B
  { key = "G", mods = "Control|Shift", chars = "\u001bg" },  # Alt+G
  { key = "P", mods = "Control|Shift", chars = "\u001bp" },  # Alt+P
  { key = "]", mods = "Control|Shift", chars = "\u001b[6;5~" },  # Ctrl+PageDown: next tab
  { key = "[", mods = "Control|Shift", chars = "\u001b[5;5~" },  # Ctrl+PageUp: previous tab
  { key = "T", mods = "Control|Shift", chars = "\u001bt" },  # Alt+T
]
```

With the box hidden, the arrows scroll the file (browse) or walk the hits
(search).

### Colours

csf has no theme of its own: code is coloured with the terminal's 16
colours (blue keywords, green strings, grey comments, cyan functions), so
it looks like your terminal and follows it from day to night.
`CSF_SIDE=left`, `right` or `bottom` says where the box of the tree, and of
the search, floats over the file; it is on the right unless told otherwise.

`CSF_THEME=light` or `dark` only decides the shade of the highlighted line
when the desktop cannot be asked.

For micro in the same colours, copy `micro/csf.micro` to
`~/.config/micro/colorschemes/` and `set colorscheme csf` in micro.

## Install

```sh
cargo install --path .
```

## How it works

ripgrep's own crates do the walking (`ignore`) and the searching
(`grep-searcher`, `grep-regex`), in a background thread that starts over on
every keystroke and hands results over file by file. syntect, bat's
highlighter, colours the preview only as far down as it has been shown.

## Licence

MIT. Copyright (C) 2026 Lars Pittman.

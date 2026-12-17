# ctrlshiftf

`csf`: read a codebase in the terminal. Browse it as a tree, search it the
way VS Code's Ctrl+Shift+F does, and open your editor exactly at the hit.

Sibling of [gg](https://github.com/lsp1138/gitgraphd): one small binary,
no plugins, no language servers.

## Use

```sh
csf              # this folder
csf ~/dev/repo   # another folder
csf -s orders    # straight into a search
```

**Browse.** The folder as a tree on the left, folders first, .gitignore
respected. The selected file on the right, coloured.

**Search.** Ctrl+F (or Ctrl+Shift+F, see below) turns the left pane into a
search box. Results come in as you type, grouped by file, every match
highlighted in the list and in the preview. Esc goes back to the tree with
that file selected.

**Enter** opens the editor at the line: `$VISUAL`, else `$EDITOR`, else
micro. micro also gets the search, so the match is highlighted when it
opens. Quit the editor and you are back where you were.

| Key | Browse | Search |
|---|---|---|
| ↑ ↓ (j k) | move | previous / next hit |
| → (l) | open folder | |
| ← (h) | close folder, or go to its parent | |
| Tab / Shift+Tab | | next / previous file |
| Enter | open the file in the editor | open the editor at the hit |
| Ctrl+F, / | search | |
| Alt+C, Alt+W, Alt+R | | match case, whole word, regex |
| Ctrl+U, Ctrl+W | | clear the search, delete a word |
| PgUp PgDn, Shift+J K, wheel | scroll the preview | scroll the preview |
| . | show hidden files | |
| Esc | | back to the tree |
| q, Ctrl+C | quit | Ctrl+C quits |

Case is smart when Alt+C is off: lowercase matches any case, a capital
makes it exact, like ripgrep.

### Ctrl+Shift+F

Terminals send Ctrl+Shift+F the same as Ctrl+F, and some keep it for
themselves (Alacritty's scrollback search). In Alacritty, make it reach the
program:

```toml
[keyboard]
bindings = [
  { key = "F", mods = "Control|Shift", chars = "\u0006" },
]
```

### Colours

Light or dark follows the desktop (GNOME, macOS). `CSF_THEME=light` or
`dark` decides instead.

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

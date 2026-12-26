# Changelog

## v0.1.0

The first release.

- **File first.** The file has the full width and does not move. The tree
  and the search are boxes that float over it, on the right, or where
  `CSF_SIDE=left` or `bottom` says, and step aside while you are in a file.
- **Tree** with folders that expand in place, a filter (Shift+Tab, or
  Ctrl+P from anywhere), and chains of single folders on one row.
- **Search in files** like Ctrl+Shift+F: results grouped by file, a files
  field (`*.py`, `!test`, words of the path), case, whole word and regex.
- **Reading** with the keys of less; Ctrl+F or `/` finds in the file, with
  a map of where it is found; `B` shows git blame beside it.
- **Editing in place** for the quick fix: Enter twice, Ctrl+S saves. Tabs
  for files kept open; Ctrl+O goes back to the file before.
- **Changes as they happen**: in a git repository the tree marks modified
  and new files, `c` shows only those, and files written by another
  program are read again.
- **Files**: Ctrl+N a new file, named in its tab; `r` rename, Delete.
- **Commands**: Ctrl+Shift+P, F1 or `?` lists them by name with their keys.
- **Tables, Markdown, pictures**: a CSV reads as a table, Markdown is
  drawn, and pictures show in colour, in any terminal.
- Colours from the terminal's own palette; syntax colouring for the
  languages bat knows, and SQL inside strings that open with `--sql`.

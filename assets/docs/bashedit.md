# bashedit

<a id="index"></a>
## Index

- [Overview](#overview)
- [Command-Line Options](#cli-options)
- [Keyboard Shortcuts and Mouse Controls](#shortcuts)
- [Built-In Tools and Modals](#tools)
- [Crash Recovery and Swap Files](#swap-files)

---

<a id="overview"></a>
## Overview

`bashedit` is a full-screen terminal text editor with multi-tab editing,
syntax highlighting, soft-wrapping, and crash recovery. You can launch it
directly from the shell or from `bashmenu` (`F3` by default).

<!-- TODO: insert screenshot of bashedit workspace -->

```bash
bashedit path/to/file.txt
```

---

<a id="cli-options"></a>
## Command-Line Options

| Flag | Default | Description |
| :--- | :--- | :--- |
| `[FILE]` | Empty tab | File to open on launch. |
| `-r`, `--read-only` | `false` | Open the file in read-only mode. |
| `--tabstop <N>` | `4` | Spaces per tab stop. |
| `--show-whitespace` | `false` | Show visible glyphs for spaces and tabs. |
| `--wrap` | `false` | Soft-wrap long lines to viewport width. |
| `--tab-to-spaces <BOOL>` | `true` | Insert spaces when pressing `Tab`. |
| `--no-auto-indent` | `false` | Disable automatic indentation on `Enter`. |
| `--syntax <LANG>` | Auto | Force syntax language (e.g., `rust`). |
| `--no-syntax` | `false` | Disable syntax highlighting. |
| `-l`, `--line <N>` | `1` | Jump to line number `N` on open. |
| `-t`, `--theme <NAME>` | Active | Override theme from `bashmenu.themes`. |
| `--local` | `false` | Use configs in current working directory. |
| `--repo` | `false` | Use configs from repository `defaults/`. |
| `-L`, `--locale <CODE>` | Auto | Override active display locale. |
| `-h`, `--help` | — | Print help information and exit. |
| `-V`, `--version` | — | Print version information and exit. |

---

<a id="shortcuts"></a>
## Keyboard Shortcuts and Mouse Controls

- **File & Tabs:** `Ctrl+S` (Save), `Ctrl+Shift+S` / `Alt+S` (Save As,
  with `Alt+S` as universal fallback), open file, create new tab, switch
  tabs, and close tab.
- **Editing:** `Ctrl+A` (Select All), `Shift+Tab` (Unindent), `Alt+I`
  (Toggle Auto-Indent), `Alt+H` (Toggle Syntax Highlighting), Search, and
  Undo.
- **Mouse:** Click to place the cursor, scroll the viewport, switch tabs,
  or click actions in the bottom footer bar.

<!-- TODO: insert keyboard shortcut reference table or screenshot -->

---

<a id="tools"></a>
## Built-In Tools and Modals

`bashedit` includes popup tools accessible from the footer and function keys:

- **Help Manual:** Full in-editor reference modal.
- **ASCII Table Picker:** 16x16 CP437 character grid.
- **256-Color Viewer:** Interactive terminal color palette viewer.
- **Placeholders Reference:** Live macro reference table.
- **Markdown Reference & Preview:** Quick formatting reference and live
  preview rendered in `bmpager`.

<!-- TODO: insert screenshot of built-in modals -->

---

<a id="swap-files"></a>
## Crash Recovery and Swap Files

While you edit a file, `bashedit` writes a colocated swap file named
`.<filename>.swp` in the same directory. If the editor exits unexpectedly,
reopening the file detects the swap file, checks whether the original
process ID (PID) is still running, and prompts you to recover or discard
the unsaved buffer.

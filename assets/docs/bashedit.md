# bashedit

<a id="index"></a>
## Index

- [← Documentation Index](index.md)
- [Overview](#overview)
- [Command-Line Options](#cli-options)
- [Keyboard Shortcuts and Mouse Controls](#shortcuts)
- [Built-In Tools and Modals](#tools)
- [Spell Checking](#spell-checking)
- [Crash Recovery and Swap Files](#swap-files)

---

<a id="overview"></a>
## Overview

`bashedit` is a full-screen terminal text editor with multi-tab editing,
syntax highlighting, soft-wrapping, and crash recovery. You can launch it
directly from the shell or from `bashmenu` (`F3` by default).

![Preview of BashEdit](../images/bashedit-syntax.png)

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
| `--layout <NAME>` | `bashedit` | HTML layout template name in `layouts/`. |
| `-L`, `--locale <CODE>` | Auto | Override active display locale. |
| `--spell` | `false` | Enable live inline spell checking (`F10` toggles). |
| `-N`, `--no-save` | `false` | Load config normally, but block all file, swap, dictionary, and config saves. |
| `-h`, `--help` | — | Print help information and exit. |
| `-V`, `--version` | — | Print version and build channel (`0.1.15 \| Weekly\|Nightly\|Dev: <sha>`) and exit. |

---

<a id="shortcuts"></a>
## Keyboard Shortcuts and Mouse Controls

- **File & Tabs:** `Ctrl+S` (Save), `Ctrl+Shift+S` / `Alt+S` (Save As,
  with `Alt+S` as universal fallback), open file, create new tab, switch
  tabs, and close tab.
- **Editing:** `Ctrl+A` (Select All), `Shift+Tab` (Unindent), `Alt+I`
  (Toggle Auto-Indent), `Alt+H` (Toggle Syntax Highlighting), Search, and
  Undo.
- **View & Layout:** `Ctrl+G` (Collapse or expand the 2-line help gutter
  legend and divider to reclaim 3 extra rows for the editor canvas).
- **Spell Check:** `F10` (Toggle live spell check), `F12` (Open the Spell
  Check / Fix Suggestions modal; also clickable as `F12 Fix` first on the
  second row of the help gutter).
- **Mouse:** Click to place the cursor, scroll the viewport, switch tabs,
  or click actions in the bottom footer bar (starting with `F12 Fix` on
  row 2).

![Preview spell-check enabled](../images/bashedit-enable-spellcheck.png)

---

<a id="tools"></a>
## Built-In Tools and Modals

`bashedit` includes popup tools accessible from the footer and function keys:

- **Help Manual (`F1`):** Opens `bashedit.md` in `bmpager` (with a built-in
  help modal fallback if `bmpager` fails to launch).
- **ASCII Table Picker:** 16x16 CP437 character grid.
- **256-Color Viewer:** Interactive terminal color palette viewer.
- **Placeholders Reference:** Live macro reference table.
- **Markdown Reference & Preview:** Quick formatting reference and live
  preview rendered in `bmpager`.
- **Spell Check Modal (`F12`):** Interactive misspelling fixer with quoted
  context excerpts, ranked `1`–`8` suggestions, inline `[E]dit` custom word
  entry, and personal dictionary actions.

![Preview of spell-check function](../images/bashedit-spellcheck.png)

---

<a id="swap-files"></a>
## Crash Recovery and Swap Files

While you edit a file, `bashedit` writes a colocated swap file named
`.<filename>.swp` in the same directory. If the editor exits unexpectedly,
reopening the file detects the swap file, checks whether the original
process ID (PID) is still running, and prompts you to recover or discard
the unsaved buffer.

---

<a id="spell-checking"></a>
## Spell Checking

`bashedit` includes a built-in, pure-Rust English spell checker with no
external dependencies:

- **Live Inline Highlighting (`F10`):** Off by default on startup (opt in with
  `--spell`). Press `F10` or click `F10 Spell` in the footer to toggle red
  underlined misspellings. When active, the status bar shows `SPELL` (or `SPL`
  on terminals narrower than 96 columns).
- **Interactive Fix Modal (`F12`):** Scans from the cursor (wrapping around)
  and opens the Spell Check modal (also opened by clicking `F12 Fix`, the
  first item on the second row of the help gutter). Shows a quoted context
  excerpt with smart leading/trailing `...` ellipses, up to 8 ranked
  suggestions (`1`–`8` or `Enter` to replace), `[R]eplace`, Replace `[A]ll`,
  `[E]dit` (press `E` or click to type a custom replacement word inline),
  `[I]gnore` once, `I[g]nore All` (for the session), and Add to Personal
  `[D]ict+`.
- **Dictionaries:** Bundles a ~73k-word English wordlist plus your personal
  `~/.config/bashmenu/dictionary.txt` (respecting `--repo` and `--local`
  isolation).
- **Smart Markdown & Code Awareness:** Skips URLs, file paths, `{macros}`,
  BBCode tags, inline `` `code` ``, fenced code blocks (```` ``` ```` and
  `~~~`), ALL-CAPS acronyms, and `snake_case` / `camelCase` identifiers.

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
| `-V`, `--version` | — | Print version and build channel (`<version> \| Weekly\|Nightly\|Testing\|Dev: <sha>`) and exit. |

---

<a id="shortcuts"></a>
## Keyboard Shortcuts and Mouse Controls

- **File & Tabs:** `Ctrl+S` (Save), `Ctrl+Shift+S` / `Alt+S` (Save As,
  with `Alt+S` as universal fallback), open file, create new tab, switch
  tabs, and close tab.
- **Editing & Selection:** `Ctrl+A` (Select All), `Shift+Tab` (Unindent),
  `Alt+I` (Toggle Auto-Indent), `Alt+H` (Toggle Syntax Highlighting),
  `Ctrl+Space` sticky mark mode (sets or clears a selection anchor so plain
  arrow and navigation keys extend the selection; `Esc` clears the mark),
  Search (`Ctrl+F`), and Undo (`Ctrl+Z`). On bare Linux virtual consoles,
  `TIOCLINUX` shift-state detection also preserves `Shift` and `Ctrl`
  modifiers on arrow and navigation keys (`Shift+Arrows`, `Ctrl+Arrows`,
  `Shift+Home`/`End`).
- **Tools & Preview:** `F3` (ASCII Table), `F4` (4-tab Color Picker), `F5`
  (Placeholders reference), `F6` (Safe Markdown preview in `bmpager` with
  `{command:...}` blocked), `Shift+F6` (plus `F16` on Linux TTYs, `F18` on
  xterm, or clickable `⇧F6 MD!` for unsafe Markdown preview with
  `{command:...}` allowed), `F8` (Markdown syntax reference), and `Shift+F8`
  (plus `F20` on legacy terminals, or clickable `⇧F8 HTML` for the HTML &
  Layout Reference).
- **View & Layout:** `Ctrl+G` (Collapse or expand the 2-line help gutter
  legend and divider to reclaim 3 extra rows for the editor canvas).
- **Spell Check:** `F10` (Toggle live spell check; clickable as `F10 Spell`),
  `F12` (Open the Spell Check / Fix Suggestions modal; clickable as `F12 Fix`
  next to `F10 Spell` on row 2 of the help gutter).
- **Mouse:** Click to place the cursor, scroll the viewport, switch tabs,
  or click actions in the bottom help gutter (row 1 holds `F1`–`F9` plus
  `⇧F6 MD!` and `⇧F8 HTML`; row 2 starts with `F10 Spell` and `F12 Fix`).

![Preview spell-check enabled](../images/bashedit-enable-spellcheck.png)

---

<a id="tools"></a>
## Built-In Tools and Modals

`bashedit` includes popup tools accessible from the footer and function keys:

- **Help Manual (`F1`):** Opens `bashedit.md` in `bmpager` (with a built-in
  help modal fallback if `bmpager` fails to launch).
- **ASCII Table Picker (`F3`):** 16x16 CP437 character grid.
- **Color Picker (`F4`):** Full 4-tab `themeedit`-parity picker (`256 Palette`,
  `TrueColor` HSV, `Hex Code`, and `Theme`—which includes `gradient.start` and
  `gradient.end` for active gradients—plus background-derived swatches from
  wallpaper images or procedural gradients via `[F3] Derive From Background`)
  that inserts the chosen color code (`0`–`255` or `#rrggbb`) at the cursor as
  a single undoable edit.
- **Placeholders Reference (`F5`):** Live macro reference table.
- **Markdown Reference & Preview (`F8` / `F6` / `Shift+F6`):** Quick
  formatting reference (`F8`) and live preview rendered in `bmpager`. `F6`
  expands placeholders in safe mode (`{command:...}` blocked by default),
  while `Shift+F6` (`⇧F6 MD!` in the help gutter, or `F16` / `F18` fallback)
  enables `{command:...}` evaluation. Both preview modes support all **27
  Unicode font tags** (`[font=<name>]` / `[ufont=<name>]` and
  `<font face="<name>">` / `font="<name>"`; see
  [macros.md — Unicode Font Styles](macros.md#unicode-fonts)) and multi-line
  `<br>` / `<br/>` / `<br />` Markdown table cells.
- **HTML & Layout Reference (`Shift+F8`):** Opens `assets/docs/layouts.md` in
  `bmpager` (with an inline modal fallback if `bmpager` is unavailable), also
  accessible via `F20` on legacy terminals or `⇧F8 HTML` on row 1 of the help
  gutter (bare Linux TTYs normalize both modern offset-12 and legacy offset-10
  keymaps to `Shift+F8`).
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
  and opens the Spell Check modal (also opened by clicking `F12 Fix` on row 2
  of the help gutter, next to `F10 Spell`). Shows a quoted context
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

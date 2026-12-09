# bashmenu

<a id="index"></a>
## Index

- [← Documentation Index](index.md)
- [Overview](#overview)
- [Command-Line Options](#cli-options)
- [Navigation and Mouse Controls](#navigation)
- [Execution Modes and Modals](#execution-modes)
- [Macros and Placeholders](#macros)
- [Interactive Markdown/HTML (`[IMH]`)](#imh)
- [Linux Framebuffer Mode (`--image`)](#framebuffer)
- [Related Configuration Files](#related-files)

---

<a id="overview"></a>
## Overview

`bashmenu` is the main terminal user interface (TUI) menu launcher for
BashMenu. It displays hierarchical menus from `bashmenu.mnu`, runs shell
commands and scripts, renders background plugins, and opens companion tools
(`bashedit`, `menuedit`, `themeedit`, `shortcutedit`, and `bmpager`).

<!-- TODO: insert screenshot of main menu screen -->

```bash
bashmenu
```

You can also launch it with the `bm` symlink created by the installer.

---

<a id="cli-options"></a>
## Command-Line Options

| Flag | Value | Description |
| :--- | :--- | :--- |
| `-m`, `--menu` | `<FILE>` | Path to menu definition file. |
| `-c`, `--config` | `<FILE>` | Path to configuration file. |
| `-t`, `--theme` | `<NAME>` | Override the active theme name. |
| `-s`, `--shortcuts` | `<FILE>` | Path to custom shortcuts file. |
| `--local` | — | Load and save configs in current directory. |
| `-r`, `--repo` | — | Load configs from repository `defaults/`. |
| `--no-config` | — | Start with in-memory defaults and `[ default ]` theme. |
| `-i`, `--image` | — | Draw wallpaper via Linux framebuffer. |
| `-l`, `--locale` | `<CODE>` | Override active locale (e.g., `es_ES`). |
| `--imarkdown` | `<FILE>` | Run an `[IMH]` document standalone. |
| `--imh` | `<FILE>` | Alias for `--imarkdown`. |
| `-h`, `--help` | — | Print help information and exit. |
| `-V`, `--version` | — | Print version information and exit. |

---

<a id="navigation"></a>
## Navigation and Mouse Controls

- Use `Up` and `Down` arrows (or mouse click/scroll) to highlight an item.
- Press `Enter` or click an item to run it.
- Press `Esc` to return to the parent menu or exit from the root menu.
- Press `<Ctrl+Space>` (default `<leader>` key) to open the chord overlay.
- Press `F1` through `F9` for default built-in actions defined in
  `shortcuts.yml`.

<!-- TODO: insert screenshot of help gutter and leader overlay -->

---

<a id="execution-modes"></a>
## Execution Modes and Modals

Menu items run in one of three modes:

- **Console (`console`):** Suspends the TUI and runs in the terminal (using
  an alternate buffer unless `alt_buffer: false`).
- **Streaming (`streaming`):** Streams command output inside a floating
  modal window above the menu.
- **Interactive (`interactive`):** Runs inside a floating pseudo-terminal
  (PTY) with VT100 terminal emulation for interactive programs.

Built-in modals include confirmation prompts, text inputs, file/directory
pickers, radio lists, toggles, notebooks, theme and layout pickers, and
toast notifications.

<!-- TODO: insert screenshot of floating modal and toast notification -->

---

<a id="macros"></a>
## Macros and Placeholders

`bashmenu` expands dynamic placeholders inside commands, labels, and file
paths:

- **Paths & Environment:** `{home}`, `{config_dir}`, `{defaults_dir}`,
  `{scripts_dir}`, `{dev_dir}`, `{env:VAR}`
- **Configuration:** `{theme}`, `{layout}`, `{layout_file}`,
  `{note_layout}`, `{note_layout_file}`, `{app.<key>}`, `{settings.<key>}`,
  `{user.<key>}`
- **Interactive Prompts & Actions:** `{param:...}`, `{file_picker:...}`,
  `{dir_picker:...}`, `{message:...}`, `{toast:...}`, `{theme_picker}`,
  `{layout_picker}`, `{note_layout_picker}`
- **Glyphs & Escaping:** `{nf:<char>:<hex>:<emoji>}`, `{ascii:<NNN>}`, and
  `{{literal}}` to output literal braces.

---

<a id="imh"></a>
## Interactive Markdown/HTML (`[IMH]`)

You can run standalone interactive forms and multi-page wizards directly
from the command line:

```bash
bashmenu --imh ./wizard.md
```

For the complete tag, form widget, and UI-RPC specification, see
[schema.md](schema.md#imh-schema).

---

<a id="framebuffer"></a>
## Linux Framebuffer Mode (`--image`)

On a Linux virtual console (TTY), pass `-i` / `--image` (or set
`settings.framebuffer` in `bashmenu.yml`) to render full-resolution
TrueColor wallpapers directly to `/dev/fb0`.

---

<a id="related-files"></a>
## Related Configuration Files

- [schema.md — `bashmenu.yml`](schema.md#bashmenu-yml)
- [schema.md — `bashmenu.mnu`](schema.md#bashmenu-mnu)
- [schema.md — `bashmenu.themes`](schema.md#bashmenu-themes)
- [schema.md — `shortcuts.yml`](schema.md#shortcuts-yml)
- [schema.md — `notes.yml`](schema.md#notes-yml)
- [layouts.md — HTML Layouts Reference](layouts.md)

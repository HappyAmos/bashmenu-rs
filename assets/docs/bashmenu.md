# bashmenu

<a id="index"></a>
## Index

- [← Documentation Index](index.md)
- [Overview](#overview)
- [Command-Line Options](#cli-options)
- [Navigation and Mouse Controls](#navigation)
- [Execution Modes and Modals](#execution-modes)
- [Macros and Placeholders](#macros)
- [Exporting and Importing Configuration](#bundle-export-import)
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
| `-N`, `--no-save` | — | Load configs normally, but block all saves in `bashmenu` and child apps. |
| `--export` | `<FILE>` | Export active config folder to a `.zip` bundle and exit. |
| `--import` | `<FILE>` | Import a `.zip` bundle into the active config folder and exit. |
| `-y`, `--yes` | — | Auto-confirm overwrite prompts (such as `--import`). |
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

You can customize animations in `bashmenu.yml` or **Options & Settings**:

- **Modal animations (`settings.modal_animation`):** `zoom` (default),
  `explode` (implodes from screen edges on open, explodes outward on close),
  `crt`, `drop`, `vortex`, `glitch`, and `none`. All animated effects move and
  draw real modal content.
- **Screen transitions (`settings.transition`):** `fade`, `curtain`,
  `dissolve`, `matrix`, `slide_left`, `slide_right`, `blinds`, `iris`,
  `wipedown`, `shatter`, `vortex`, `crt`, `glitch`, `instant`, and `none`.

Passing `-N` or `--no-save` exports `BASHMENU_NO_SAVE=1` to child apps and
blocks all writes to disk (configs, menus, themes, shortcuts, notebooks,
editor files, cheatsheet config, and `.zip` export/import) with
`Saving is disabled (--no-save mode active).`, letting you test changes in
memory.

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
  `{layout_picker}`, `{note_layout_picker}`, `{export_config}`,
  `{import_config}`
- **Glyphs & Escaping:** `{nf:<char>:<hex>:<emoji>}`, `{ascii:<NNN>}`, and
  `{{literal}}` to output literal braces.

---

<a id="bundle-export-import"></a>
## Exporting and Importing Configuration

You can back up or transfer your active configuration directory (YAML
configs, themes, menus, shortcuts, `layouts/`, `scripts/`, `notebooks/`,
`wallpapers/`, `locales/`, and personal dictionary) as a standard `.zip`
archive.

- **From the command line:** Run `bashmenu --export backup.zip` to package
  your active config directory (honors `--local` and `--repo`; incompatible
  with `--no-config`). Run `bashmenu --import backup.zip` (add `-y` / `--yes`
  to skip the overwrite prompt) to restore it.
- **From the menu:** Open **Options & Settings** and select **Export
  Configuration (.zip)...** or **Import Configuration (.zip)...**, or bind
  `{export_config}` / `{import_config}` as `type: builtin` actions.

Export skips `.git`, `*.swp`, and `*.bak` files, writes a `manifest.json`
metadata file, and preserves Unix `+x` executable permissions on scripts. You
can open the `.zip` archive in your file explorer to inspect, edit, add, or
remove files before importing.

Import rejects unsafe paths (such as `..` path traversal) and unrelated
`.zip` archives, asks you to confirm before overwriting existing files,
preserves `+x` script permissions, and live-reloads your active config,
themes, menus, and layouts inside the TUI. Both `--export` and `--import` are
blocked when `--no-save` (`-N`) is active.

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

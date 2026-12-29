# menuedit

<a id="index"></a>
## Index

- [← Documentation Index](index.md)
- [Overview](#overview)
- [Command-Line Options](#cli-options)
- [Tree Editing and Property Inspector](#tree-editing)
- [Changing Item Types](#type-mutation)
- [Importing and Exporting Menus](#import-export)
- [Semantic Merge Mode (`--merge`)](#merge-mode)
- [Related Documentation](#related)

---

<a id="overview"></a>
## Overview

`menuedit` is a split-screen visual editor for `bashmenu.mnu` driven by the
`menuedit.html` shell and `menuedit-inspector.html` sub-layout (see
[layouts.md](layouts.md)). The left pane displays your menu hierarchy as a
collapsible tree, and the right pane displays a live property inspector for
the selected item.

![Preview of MenuEdit split-screen view](../images/menuedit-inspector.png)

```bash
menuedit
```

---

<a id="cli-options"></a>
## Command-Line Options

| Flag | Value | Description |
| :--- | :--- | :--- |
| `-f`, `--file` | `<FILE>` | Path to `bashmenu.mnu` file. |
| `--local` | — | Load and save in current directory. |
| `--repo` | — | Load and save in repository `defaults/`. |
| `--select-path` | `<IDX,...>` | Focus item by comma-separated indices. |
| `--select-title` | `<TITLE>` | Focus item matching this label. |
| `--title-chain` | `<CHAIN>` | Focus deep item by title chain. |
| `--shortcuts` | — | Launch in `shortcuts.yml` editor mode. |
| `--merge` | — | Merge user menu with upstream template. |
| `--user-menu` | `<FILE>` | User menu path for `--merge`. |
| `--vanilla-menu` | `<FILE>` | Upstream template path for `--merge`. |
| `--output-menu` | `<FILE>` | Output path for merged menu. |
| `--backup` | `<FILE>` | Backup destination written before merge. |
| `-y`, `--yes` | — | Accept defaults non-interactively. |
| `--layout` | `<NAME>` | HTML layout template name (`menuedit` or custom). |
| `-L`, `--locale` | `<CODE>` | Override active display locale. |
| `-N`, `--no-save` | — | Load config normally, but block all saves (`BASHMENU_NO_SAVE=1`). |
| `-h`, `--help` | — | Print help information and exit. |
| `-V`, `--version` | — | Print version and build channel (`<version> \| Weekly\|Nightly\|Testing\|Dev: <sha>`) and exit. |

---

<a id="tree-editing"></a>
## Tree Editing and Property Inspector

| Key | Action |
| :--- | :--- |
| `F1` | Open `menuedit.md` in `bmpager` (falls back to help modal). |
| `F2` | Expand or collapse all submenus. |
| `F3` | Open ASCII character picker. |
| `F4` | Open Nerd Font and Emoji glyph search. |
| `F5` | Open dynamic macro placeholders reference. |
| `F6` | Import items or a submenu from a `.mnu` file. |
| `F7` | Export selected folder, item, or full menu. |
| `a` / `Insert` | Add a new menu item. |
| `d` | Duplicate selected item below itself. |
| `e` / `Enter` | Edit selected item properties. |
| `Space` | Expand or collapse selected submenu. |
| `Delete` | Delete selected item (with confirmation). |
| `m` / `M` | Move item down / up among siblings. |
| `>` / `<` | Indent into previous sibling / outdent. |
| `s` / `Ctrl+S` | Save `bashmenu.mnu` to disk. |

Linked external menus (`type: menu`, badge `[MNU]`) appear in the tree and
inspector as leaf link nodes so saving `bashmenu.mnu` never swallows the
external `.mnu` file. When picking or linking a `.mnu` file in
`ItemEditModal` (via `type: menu` or `{menu: <path>}`), default or empty
Title and Icon fields auto-populate from that file's top-level `title:` and
`icon:`. Pressing `F4` in `bashmenu` while viewing a linked menu opens that
linked `.mnu` file directly in `menuedit`.

In `ItemEditModal` (`e` or `Enter` on an item), `[IMH]` item types
(`imarkdown`, `imh`, `ihtml`) display a `[Browse...]` file selector button
next to the file path field. Executable types (`command`,
`script`) let you choose from four execution modes using `Left`/`Right`,
`Space`, or `1`–`4`: `Streaming` (`1`), `Interactive` (`2`), `Console` (`3`),
and `bm-kitty Console` (`4`, saved as `exec_mode: kitty_console` and shown in
the inspector as `bm-kitty Console (Kitty Graphics / FB0)`).

![Preview of property editor](../images/menuedit.png)

---

<a id="type-mutation"></a>
## Changing Item Types

Press `t` (or `Ctrl+T`) on any item to open the alphabetically sorted type
picker (including `menu` (`[MNU]`) and `builtin` (`[BLT]`), with `{divider}`
at the end). Theme and layout pickers (`{theme_picker}`, `{layout_picker}`,
and `{note_layout_picker}`) are selected as `builtin` actions in the item
editor rather than standalone item types. Unrecognized `type` values fall back
to `[???]` / `"Unknown Type"`. Changing an item's type migrates its main
payload (`action`, `command`, `script`, `file`, or `key`) and prunes fields that
no longer apply.

---

<a id="import-export"></a>
## Importing and Exporting Menus

You can reuse or share parts of a menu using the `[F6] Import` and
`[F7] Export` keys or clickable footer buttons:

- **Import (`F6` / `[F6] Import`):** Opens a file picker to choose any
  valid `.mnu` file. After reading and checking the file, a placement dialog
  displays its title and item count so you can insert the contents into the
  selected submenu folder or directly below the selected entry—either
  unwrapped as individual items or wrapped inside a new subfolder (which
  restores both top-level `title:` and `icon:`). Importing marks the menu as
  modified until you save with `Ctrl+S` (or `s`).
- **Export (`F7` / `[F7] Export`):** Opens a scope dialog asking whether to
  export only the currently selected folder or item or the entire menu. It
  then opens a Save As file picker pre-filled with a slugified `.mnu`
  filename derived from the title and writes a standalone `.mnu` YAML file
  to disk, preserving a selected submenu or item's `title:` and `icon:` at
  the top level.

---

<a id="merge-mode"></a>
## Semantic Merge Mode (`--merge`)

Run `menuedit --merge` (also used by `install.sh --merge`) to compare your
customized `bashmenu.mnu` against a newer upstream template, resolve
conflicts interactively, and save a backup before writing changes.

---

<a id="related"></a>
## Related Documentation

- [schema.md — `bashmenu.mnu`](schema.md#bashmenu-mnu)
- [layouts.md — HTML Layouts Reference](layouts.md)
- [shortcutedit.md — `shortcutedit`](shortcutedit.md)

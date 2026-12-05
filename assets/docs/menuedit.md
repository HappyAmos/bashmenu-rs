# menuedit

<a id="index"></a>
## Index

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

`menuedit` is a split-screen visual editor for `bashmenu.mnu`. The left
pane displays your menu hierarchy as a collapsible tree, and the right pane
displays a live property inspector for the selected item.

<!-- TODO: insert screenshot of menuedit split-screen view -->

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
| `-L`, `--locale` | `<CODE>` | Override active display locale. |
| `-h`, `--help` | — | Print help information and exit. |
| `-V`, `--version` | — | Print version information and exit. |

---

<a id="tree-editing"></a>
## Tree Editing and Property Inspector

| Key | Action |
| :--- | :--- |
| `F1` | Open contextual help modal. |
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

<!-- TODO: insert screenshot of ItemEditModal property editor -->

---

<a id="type-mutation"></a>
## Changing Item Types

Press `t` (or `Ctrl+T`) on any item to open the type picker (including
`theme_selector` and `layout_picker`, which opens the shared HTML layout
picker). Changing an item's type migrates its main payload (`action`,
`command`, `script`, `file`, or `key`) and prunes fields that no longer
apply.

---

<a id="import-export"></a>
## Importing and Exporting Menus

You can reuse or share parts of a menu using the `[F6] Import` and
`[F7] Export` keys or clickable footer buttons:

- **Import (`F6` / `[F6] Import`):** Opens a file picker to choose any
  valid `.mnu` file. After reading and checking the file, a placement dialog
  displays its title and item count so you can insert the contents into the
  selected submenu folder or directly below the selected entry—either
  unwrapped as individual items or wrapped inside a new subfolder. Importing
  marks the menu as modified until you save with `Ctrl+S` (or `s`).
- **Export (`F7` / `[F7] Export`):** Opens a scope dialog asking whether to
  export only the currently selected folder or item or the entire menu. It
  then opens a Save As file picker pre-filled with a slugified `.mnu`
  filename derived from the title and writes a standalone `.mnu` YAML file
  to disk.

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
- [shortcuts.md — `shortcutedit`](shortcuts.md)

# themeedit

<a id="index"></a>
## Index

- [← Documentation Index](index.md)
- [Overview](#overview)
- [Command-Line Options](#cli-options)
- [Preview Views and Activity Overrides](#preview-views)
- [Color, Border, and Glyph Pickers](#pickers)
- [Managing Themes and Built-In `[ default ]`](#managing-themes)
- [Related Documentation](#related)

---

<a id="overview"></a>
## Overview

`themeedit` is a split-screen visual editor for `bashmenu.themes`. The left
sidebar lists theme tokens, borders, indicators, layout templates, and
wallpaper settings; the right pane shows live previews of how those values
render across BashMenu tools.

<!-- TODO: insert screenshot of themeedit split-screen view -->

```bash
themeedit
themeedit --theme dracula
```

---

<a id="cli-options"></a>
## Command-Line Options

| Flag | Value | Description |
| :--- | :--- | :--- |
| `-f`, `--file` | `<FILE>` | Path to `bashmenu.themes` file. |
| `-t`, `--theme` | `<NAME>` | Specific theme name to open for editing. |
| `--local` | — | Load and save in current directory. |
| `--repo` | — | Load and save in repository `defaults/`. |
| `-L`, `--locale` | `<CODE>` | Override active display locale. |
| `-h`, `--help` | — | Print help information and exit. |
| `-V`, `--version` | — | Print version information and exit. |

---

<a id="preview-views"></a>
## Preview Views and Activity Overrides

Press `Tab` or `Shift+Tab` (or click a preview tab) to switch between the
eight live preview views:

1. `1:Menu` (base theme tokens; uses the real `MenuView` engine for both
   rendering and click-to-token hit-testing across all HTML layouts,
   including standard, RTL, compact, centered, top-status, vertical and
   horizontal carousels, custom `align`/`border`/slot order, and any
   `display_*` toggle combination)
2. `2:Editor` (`bashedit` overrides)
3. `3:Modals` (`modals` overrides)
4. `4:MenuEdit` (`menuedit` overrides)
5. `5:Toasts` (`toasts` overrides)
6. `6:ThemeEdit` (`themeedit` overrides)
7. `7:Shortcuts` (`shortcutedit` overrides)
8. `8:Syntax` (`syntax` highlighting overrides)

Click any element in the preview pane to jump to its token, or right-click
to sample a cell color with the eyedropper.

<!-- TODO: insert screenshot of preview tabs and 8:Syntax preview -->

---

<a id="pickers"></a>
## Color, Border, and Glyph Pickers

- **Color Picker:** Supports `1: 256 Palette`, `2: TrueColor`, and
  `3: Hex Code` tabs, plus `[F2] Apply to Base (1:Menu)` on override tabs
  and `[F3] Derive From Background Image` when a wallpaper is configured.
- **Auto-Derive (`F5`):** Derives palette colors from the configured
  wallpaper image after confirmation.
- **ASCII Picker:** 16x16 CP437 grid for borders, dividers, and shadows.
- **Glyph Search (`Ctrl+P`):** Searches Nerd Font and Emoji glyphs for
  icons and indicators.
- **Layout & Note Layout Pickers:** Select validated `.html` templates from
  `layouts/` for `Layout` (`theme.layout`) and `Note Layout`
  (`theme.note_layout`). Both are overridden by `settings.layout` and
  `settings.note_layout` in `bashmenu.yml` unless set to
  `"[ default ] (inherit)"`.
- **Display Toggles (`Theme` category):** Toggle `Display Indicator`,
  `Display Icon`, `Display Shortcut`, and `Display Divider` between `true`
  and `false` to set the theme's menu display defaults live in the
  `1:Menu` preview, or press `Delete` to reset any toggle to its default
  (`true`). `Display Divider` (`display_dividers`) affects only user menu
  divider items in `#menu`; standalone layout `<hr />` dividers and plugin
  divider rows in `#plugins` remain visible when it is `false`.

<!-- TODO: insert screenshot of ColorPickerModal -->

---

<a id="managing-themes"></a>
## Managing Themes and Built-In `[ default ]`

| Key | Action |
| :--- | :--- |
| `F1` | Open `themeedit.md` in `bmpager` (`[F1] Help`; modal fallback). |
| `F2` | Open interactive theme picker modal. |
| `F5` | Derive theme colors from wallpaper image. |
| `F6` | Create a new theme. |
| `F7` | Rename the current theme. |
| `F8` | Delete the current theme (with confirmation). |
| `Ctrl+S` | Save current theme to `bashmenu.themes`. |
| `Ctrl+A` | Save current theme under a new name (Save As). |
| `Ctrl+P` | Open Nerd Font / Emoji glyph search. |
| `q` | Quit `themeedit` (prompts if unsaved). |

The built-in `[ default ]` theme inherits terminal native colors and cannot
be deleted or overwritten in place. Saving changes to `[ default ]` opens
the Save As dialog automatically.

---

<a id="related"></a>
## Related Documentation

- [schema.md — `bashmenu.themes`](schema.md#bashmenu-themes)
- [schema.md — Menu Layout HTML](schema.md#menu-layout-html)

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
sidebar organizes settings under four core collapsible headings (`Theme:`,
`Layouts:`, `Colors:`, and `Borders:`, all collapsed on startup), plus a
`Widgets:` heading that appears when the active menu layout uses
`<object type="clock" />` or `<object type="plugin" />` (or `widget-clocks:` /
`widget-plugins:` is set on the theme). The right pane shows live previews of
how those values render across BashMenu tools.

![Preview of ThemeEdit](../images/themeedit.png)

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
| `--layout` | `<NAME>` | HTML layout template name (`themeedit` or custom). |
| `--local` | — | Load and save in current directory. |
| `--repo` | — | Load and save in repository `defaults/`. |
| `-L`, `--locale` | `<CODE>` | Override active display locale. |
| `-N`, `--no-save` | — | Load config normally, but block all saves (`BASHMENU_NO_SAVE=1`). |
| `-h`, `--help` | — | Print help information and exit. |
| `-V`, `--version` | — | Print version and build channel (`<version> \| Weekly\|Nightly\|Testing\|Dev: <sha>`) and exit. |

---

<a id="preview-views"></a>
## Preview Views and Activity Overrides

Press `Tab` or `Shift+Tab` (or click a preview tab) to switch between the
eight live preview views (`1:Menu` through `7:Shortcuts` render using each
tool's active HTML layout; `8:Syntax` previews code highlighting):

1. `1:Menu` (base theme tokens; uses the real `MenuView` engine for both
   rendering and click-to-token hit-testing across all HTML layouts,
   including standard, RTL, compact, centered, top-status, vertical and
   horizontal carousels, custom `align`/`border`/slot order, HTML `<tbody>`
   `tint`/`tint-color` overlays with or without a wallpaper, and any
   `display_*` toggle combination)
2. `2:Editor` (`bashedit` overrides via active `bashedit` HTML layout)
3. `3:Modals` (`modals` overrides via active `modal` HTML layout)
4. `4:MenuEdit` (`menuedit` overrides via active `menuedit` + inspector HTML)
5. `5:Toasts` (`toasts` overrides)
6. `6:ThemeEdit` (`themeedit` overrides via active `themeedit` HTML layout)
7. `7:Shortcuts` (`shortcutedit` overrides via active `shortcutedit` HTML)
8. `8:Syntax` (`syntax` highlighting overrides)

Click any element in the preview pane to jump to its token, or right-click
to sample a cell color with the eyedropper (assigns to any selected color
token or `<id> Color` entry). In the `1:Menu` preview, clicking empty
background inside any tintable HTML region—even at `0%` opacity—expands
`Colors:` -> `Tinted (N):` and selects `<id> Opacity`, clicking any live
`<object type="clock" />` widget expands `Widgets:` -> `<clock-id>` and selects
its first attribute (`Format`), clicking an `<object type="plugin" />` region
expands `Widgets:` -> `<plugin-id>` and selects its first attribute, and
clicking text, items, borders, titles, dividers, or gutters selects those
tokens.

When the preview pane is at least 8 rows tall, its bottom row displays an
`HTML tokens:` reference line whenever a color token is selected via
sidebar click, keyboard navigation, or preview-pane click. It lists every
HTML layout `token="..."` attribute name mapped to that color (for example,
`highlight, highlight_text, selected` for `Highlight Color`, or
`gutter, status_text` for `Gutter Color`), displays `HTML tokens: (none)`
for unmapped color keys such as syntax highlighting or toast colors, and
stays blank for non-color tokens or category headings.

![Preview of syntax tab](../images/themeedit-syntax.png)

---

<a id="pickers"></a>
## Color, Border, and Glyph Pickers

- **Color Picker:** Supports `1: 256 Palette`, `2: TrueColor`, `3: Hex Code`,
  and `4: Theme` tabs (which includes `gradient.start` and `gradient.end`
  when an active gradient background is configured), plus
  `[F2] Apply to Base (1:Menu)` on override tabs and
  `[F3] Derive From Background` when a wallpaper image or procedural gradient
  is active (extracting 256-color and TrueColor RGB swatches across `smooth`,
  `dither`, `halftone`, and `scanlines` styles, plus `fallback_image:
  "gradient"` when the image is missing).
- **Auto-Derive (`F5`):** Derives a full 256/16/8-color palette from the
  active wallpaper image or procedural gradient background (falling back to
  the Main Menu palette when neither is active) after confirmation.
- **ASCII Picker:** 16x16 CP437 grid for borders, dividers, and shadows.
- **Glyph Search (`Ctrl+P`):** Searches Nerd Font and Emoji glyphs for
  icons and indicators.
- **`Layouts:` Category Pickers:** Expand `Layouts:` to choose validated
  `.html` templates from `layouts/` for `BashMenu Layout` (`theme.layout`,
  formerly `Layout`), `Note Layout`, `MenuEdit Layout`, `ShortcutEdit Layout`,
  `BashEdit Layout`, `ThemeEdit Layout`, and all 15 modal layouts (`Modal`,
  `Grid Picker`, `Color Picker`, `File Picker`, `Wallpaper Modal`,
  `SpellCheck Modal`, `Item Edit Modal`, `Leader Settings`, `Shortcut Modal`,
  `Mouse Settings`, `Calculator Layout`, `Clock Layout`, `Date Picker Layout`,
  `Time Picker Layout`, and `Date & Time Picker Layout`). Matching
  `settings.*_layout` keys in `bashmenu.yml` override theme choices unless set
  to `"[ default ] (inherit)"`. See [layouts.md](layouts.md).
- **Background & Gradient Controls (`Theme:` category):** Configure theme
  backgrounds non-destructively:
  - `Background Type`: Cycles `Solid`, `Image`, and `Gradient` without erasing
    saved image paths or gradient colors.
  - `Background Renderer`: Shown when `Background Type` is `Image` or
    `Gradient` (hidden on `Solid`), right below `Background Type`. Toggles
    between `Full Pixel` (default, omits `renderer` in YAML) and `ANSI`
    (`renderer: ansi`) via `Enter`, `Space`, click, `+`/`=`, or `-`/`_`.
    Press `Delete` or `Backspace` to reset only `renderer` back to
    `Full Pixel` without removing the wallpaper or gradient.
  - `Text-Mode Fallback`: Controls `fallback_image` when `Background Type` is
    `Image` on non-Kitty/non-`/dev/fb0` terminals (same image, `none`,
    `gradient`, or a custom file path).
  - `Gradient Color 1` / `Gradient Color 2`: Open the Color Picker or accept
    the right-click Color Dropper color from the preview pane.
  - `Gradient Direction`: Cycles `vertical`, `horizontal`, `diagonal`, and
    `radial`.
  - `Gradient Style`: Cycles `smooth`, `dither` (Floyd-Steinberg), `halftone`
    (ordered), and `scanlines`.
  - **Wallpaper Config Modal (`modal-background.html`):** Includes a
    `Text-Mode Fallback` cycler, `Fallback Image` text input, and `[Browse]`
    button (`bg-fallback-mode` and `bg-fallback-image` slots), and preserves
    any configured `background.renderer` value when saving.
- **Display, Gutter & Border Toggles (`Theme:` category):** Edit
  `Status Gutter` (`status_gutter` in `bashmenu.themes`) inline—press `Delete`
  or `Backspace` to reset it to the default template, or set an empty string
  (`""`) to hide the status gutter for that theme. Toggle
  `Display Indicator`, `Display Icon`, `Display Shortcut`,
  `Display Divider`, and `Tint Borders` (`tint_borders`) between `true` and
  `false` to update the `1:Menu` preview live, or press `Delete` to reset
  any toggle to its default (`true`). `Display Divider` (`display_dividers`)
  affects only user menu divider items in `#menu`; standalone layout `<hr />`
  dividers and plugin divider rows in `#plugins` remain visible when it is
  `false`. `Tint Borders` controls globally whether HTML `tint` overlays
  also cover section border glyphs.
- **Per-ID Tint Controls (`Colors:` -> `Tinted (N):`):** When the active
  menu layout has tintable regions (or the theme stores `tints` entries), a
  collapsible `Tinted (N):` sub-group lists each region ID with three
  controls:
  - `<id> Opacity`: Press `+` / `=` or `-` / `_` to step opacity by `5%`,
    `Enter` / `Space` to cycle presets (`0%`, `15%`, `25%`, `35%`, `50%`,
    `65%`, `80%`, `100%`), or `Delete` to reset to the layout default.
  - `<id> Color`: Press `Enter` / `Space` to open the Color Picker,
    right-click in the preview pane to apply the Color Dropper color, or
    press `Delete` to reset to the layout default.
  - `<id> Borders`: Press `Enter` / `Space` to cycle `auto` (global
    `tint_borders`), `false`, and `true`, or `Delete` to reset to `auto`.
- **Widget Controls (`Widgets:` category):** Automatically appears when the
  active menu layout includes `<object type="clock" />` or
  `<object type="plugin" />` (or the theme already defines `widget-clocks:` or
  `widget-plugins:`).
  - **Clock controls (`<clock-id>` sub-groups):** Each detected
    `<object type="clock" />` (or saved `widget-clocks.<id>` entry) gets a
    collapsible `<clock-id>` sub-group under `Widgets:` (using `<object id="...">`
    lowercased, or `clock`, `clock_2`, … when omitted). Each clock lists
    `Format` (`12h` / `24h`), `Seconds` (`true` / `false`), `Blink` (`true` /
    `false`), `Font` (cycles 20 clock fonts: the 9 built-in fonts `system`,
    `mini`, `thin`, `retro`, `led`, `led-bold`, `block`, `compact`, `tall`
    plus 11 digit-capable Unicode styles `double`, `wide`, `serif-bold`,
    `sup`, `sub`, `circled`, `bubble-dark` (alias `circled-dark`), `flip`,
    `braille`, `outlined`, `segmented`), `Date` (`true` / `false`),
    `Date Font` (cycles `plain` plus all 27 single-row Unicode font styles;
    see [fonts.md](fonts.md#big-fonts)),
    `Align` (`left`, `center`, `right`), `Color Token` (`accent`, `title`,
    `text`, `highlight`,
    `shortcut_key`, `plugin`, `help_text`, `gutter`, `footer`), `Timezone`
    (`local` / `auto`, fixed UTC offsets like `UTC` or `UTC-5`, or IANA zone
    names like `America/New_York`, recommended for automatic DST transitions),
    `Label` (optional custom label such as `Eastern` or `Tokyo HQ`),
    `Show Timezone` (`auto`, `true`, `false`), and `Label Position` (`inline`,
    `top`, `bottom`, `left`, `right`, `start`, `end`). Inherited fields show
    `<default> (auto)` (or `auto (<default>)` for booleans). Press `Enter`, `Space`, or click to
    cycle values (or edit `Label` and `Timezone` inline, leaving blank to
    reset), or `Delete` to reset a field to the layout default (pruning empty
    `widget-clocks` entries automatically).
  - **Plugin widget controls (`<plugin-id>` sub-groups):** Each detected
    `<object type="plugin" />` (or saved `widget-plugins.<id>` entry) gets a
    collapsible `<plugin-id>` dropdown under `Widgets:` listing merged
    layout/style attributes from its `<div>` wrapper, any collapsed enclosing
    single-plugin `<tbody>`, and the `<object type="plugin" />` tag (excluding
    `id`, `type`, `name`, `src`, `data`, `width`, and `data-*-valid`, and kept
    separate from `Colors:` -> `Tinted (N):`). Inherited attributes show
    `<default> (layout)`. Press `Enter`, `Space`, or click to open the Color
    Picker for `tint-color`, cycle presets for `tint`, `tint-opacity`,
    `tint-borders`, `token`, `color-token`, `active-token`, `align`, and
    `border`, or open an input dialog for other attributes (such as `height`,
    `padding`, or `refresh`). For `data-<name>` plugin variables with a sibling
    `data-<name>-valid` constraint (`data-*-valid` itself stays hidden from the
    sidebar and `(N)` badge count), choice lists open `RadioModal` on `Enter`
    with inline `[-]` / `[+]` cycling, and integer/float ranges provide inline
    `[-]` / `[+]` stepping plus a range-validated `InputModal`. Changes
    invalidate the plugin cache immediately. Press `Delete` to reset any
    attribute to its layout default (pruning empty `widget-plugins` entries
    automatically).

![Preview of color-picker](../images/themeedit-color-picker.png)

---

<a id="managing-themes"></a>
## Managing Themes and Built-In `[ default ]`

| Key | Action |
| :--- | :--- |
| `F1` | Open `themeedit.md` in `bmpager` (`[F1] Help`; modal fallback). |
| `F2` | Open interactive theme picker modal. |
| `F5` | Derive theme colors from active wallpaper image or gradient (Main Menu fallback). |
| `F6` | Create a new theme. |
| `F7` | Rename the current theme. |
| `F8` | Delete the current theme (with confirmation). |
| `Ctrl+S` | Save current theme to `bashmenu.themes`. |
| `Ctrl+Shift+S` | Save current theme under a new name (Save As). |
| `Ctrl+G` | Expand or collapse the bottom help gutter. |
| `Ctrl+P` | Open Nerd Font / Emoji glyph search. |
| `q` | Quit `themeedit` (prompts if unsaved). |

The built-in `[ default ]` theme inherits terminal native colors and cannot
be deleted or overwritten in place. Saving changes to `[ default ]` opens
the Save As dialog automatically.

---

<a id="related"></a>
## Related Documentation

- [schema.md — `bashmenu.themes`](schema.md#bashmenu-themes)
- [fonts.md — Big Fonts, Unicode Styles & Bundled Fonts](fonts.md)
- [layouts.md — HTML Layouts Reference](layouts.md)

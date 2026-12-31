# BashMenu HTML Layouts Reference

<a id="index"></a>
## Index

- [← Documentation Index](index.md)
- [1. Overview](#overview)
- [2. All 22 Layout Types & Required Parts](#layout-types)
- [3. Valid HTML Tags & Arbitrary Extra HTML](#valid-tags)
- [4. Valid Attributes & Properties](#valid-attributes)
- [5. `<object>` Widgets, Plugins & Modal Slots](#big-font-objects)
- [6. Border-Aware `height="auto"`](#border-aware-auto)
- [7. Discovery, Configuration & Validation](#discovery-config)

---

<a id="overview"></a>
## 1. Overview

BashMenu uses an HTML-inspired TUI layout DSL (plain `.html` files in
`layouts/*.html`, not strict HTML5/CSS) to define the structure, sizes,
borders, and reading direction of every application screen and popup dialog.
There is no CSS engine or JavaScript runtime: a built-in parser reads semantic
HTML tags and attributes, solves the terminal grid layout, and maps data slots
directly to terminal regions.

---

<a id="layout-types"></a>
## 2. All 22 Layout Types & Required Parts

BashMenu validates **22 distinct layout families**: **7 application layouts**
and **15 modal layouts**. Each family has required markers and rejects
signature slots belonging to other families so templates cannot be loaded into
the wrong screen.

### Application Layouts (7)

1. **`bashmenu` (`menu*.html`, default `menu.html`)**
   - **Required:** `<body>` and either `<tbody id="menu">` (containing at least
     one `data-for` row, `data-slot` cell, or `<hr />`) or a
     `<widget id="..." />` mount point.
   - **Slots & sections:** `<tbody id="menu">` (`indicator`, `icon`,
     `shortcut`, `label`, `tag`), `<tbody id="active_tag">` (`active_tag`),
     `<tbody id="plugins">` (`plugin_row`), `<tbody id="gutter">` (`help`,
     `status`), or separate `<tbody id="status">` and `<tbody id="help">`.
   - **Built-in presets:** `menu.html`, `menu-centered.html`, `menu-clock.html`,
     `menu-clock-split.html`, `menu-compact.html`, `menu-dashboard.html`,
     `menu-large-header.html`, `menu-line-header.html`, `menu-minimal.html`,
     `menu-rtl.html`, `menu-split.html`, `menu-tag-below.html`,
     `menu-top-status.html`, `menu-carousel-v-centered.html`, and
     `menu-carousel-h-centered.html`.
     `menu-dashboard.html` provides a multi-pane dashboard with a `thin` clock,
     system/`vitals`/`weather` header, status grid (`watchdog`, `peers`,
     `git-pulse`, `sys-info`), context bar, bottom-left scrolling menu
     (`min-height="7"`), bottom-right 2×2 telemetry grid (`storage`,
     `top-procs`, `notes-digest`, `sys-alerts`), and a 1-row collapsed
     `#gutter` (`max-height="1"`). `menu-clock-split.html` arranges a top LED
     clock over a 50/50 split (`#menu` left, `storage`/`memory` right) and a
     2-column `#plugins` footer (`otd` left; `weather`, `man-roulette`, and
     `vitals` right). `menu-carousel-h-centered.html` includes a multi-pane
     `#status-grid` with `watchdog`/`peers`/`git-pulse`/`sys-info` plugins and
     4 `thin` 24h world clocks using `show-timezone="auto"`
     (`America/New_York`, `America/Chicago`, `Europe/London`, `Asia/Tokyo`).
2. **`bashmenu-notes` (`note-layout.html`, `note-layout-wide.html`)**
   - **Required:** `<tbody id="content">` containing a `data-slot="body"` cell.
   - **Optional:** `#header` (`data-slot="meta"`), `#divider` (`<hr />`), and
     `#footer` (`data-slot="actions"`). Supports `data-if` predicates
     `is_viewer`, `is_editor`, and `has_meta`.
3. **`menuedit` (`menuedit.html`)**
   - **Required:** `data-slot="tree"` and `data-slot="inspector"` with a
     non-empty `src="..."` attribute pointing to the inspector template (for
     example, `src="menuedit-inspector.html"`). Must not define
     `<tbody id="menu">`.
   - **Optional:** `data-slot="footer"`.
4. **`menuedit-inspector` (`menuedit-inspector.html`)**
   - **Required:** `<tbody id="properties">` with a repeating
     `<tr data-for="property">` row (typically holding `data-slot="key"` and
     `data-slot="value"`). Must not define `<tbody id="menu">`.
   - **Optional:** `#header` (`data-slot="type_header"`), `#preview`
     (`data-slot="preview_label"`, `data-slot="preview"`), and `#empty`
     (`data-slot="empty_message"`). Supports `data-if` predicates
     `has_selection`, `no_selection`, and `has_preview`.
5. **`bashedit` (`bashedit.html`)**
   - **Required:** `data-slot="canvas"`. Must not define `<tbody id="menu">`.
   - **Optional:** `data-slot="header"`, `data-slot="tabs"`,
     `data-slot="line_numbers"`, `data-slot="help"`, `data-slot="position"`,
     `data-slot="badges"`, and `#divider`. Supports `data-if` predicates
     `show_line_numbers` and `show_help_gutter`.
6. **`themeedit` (`themeedit.html`)**
   - **Required:** `data-slot="sidebar"` and `data-slot="preview"`. Must not
     define `<tbody id="menu">`.
   - **Optional:** `data-slot="footer"` and `#divider`.
7. **`shortcutedit` (`shortcutedit.html`)**
   - **Required:** `data-slot="shortcuts"` and `data-slot="inspector"`. Must
     not define `<tbody id="menu">`.
   - **Optional:** `data-slot="leader"` and `data-slot="footer"`.

### Modal Layouts (15)

Modal layouts use `<object type="..." />` (or `data-slot="..."`) placeholders.
Each modal kind rejects app layout slots and every sibling modal kind's
primary signature slot (listed first below):

| Template File | Modal Family | Required `<object type="..." />` Slots |
| :--- | :--- | :--- |
| `modal.html` | Universal modal | `modal-body` (optional: `modal-header`, `modal-buttons`, `modal-footer`) |
| `modal-background.html` | Wallpaper config | `bg-image`, `bg-opacity`, `bg-scaling`, `bg-mode`, `bg-clustering`, `bg-quantization` (optional: `bg-fallback-mode`, `bg-fallback-image`, `modal-buttons`) |
| `modal-calculator.html` | Calculator modal | `calc-mode`, `calc-tape`, `calc-display`, `calc-keypad` (optional: `modal-footer`) |
| `modal-clock.html` | Clock / timer modal | `clock-mode`, `clock-display`, `clock-controls`, `clock-list` (optional: `modal-footer`; default `74×23`, `display` height `8` for all 9 built-in fonts including `retro` and `tall` and `12:34:56 PM`) |
| `modal-colorpicker.html` | Color picker | `color-tabs`, `color-surface`, `color-swatch`, `color-footer` (optional: `color-checkboxes`) |
| `modal-datepicker.html` | Date picker modal | `datepicker-preview`, `datepicker-calendar` (optional: `modal-footer`) |
| `modal-datetimepicker.html` | Date & time picker | `datetimepicker-preview`, `datetimepicker-calendar`, `datetimepicker-time` (optional: `modal-footer`) |
| `modal-filepicker.html` | File picker | `file-path`, `file-list` (optional: `filename-input`, `modal-buttons`, `modal-footer`) |
| `modal-gridpicker.html` | 16x16 grid picker | `grid-surface`, `grid-status` |
| `modal-itemedit.html` | Menu item edit | `item-type-bar`, `item-form` (optional: `modal-buttons`, `modal-footer`) |
| `modal-leaders.html` | Leader settings | `leader-key`, `leader-timeout`, `leader-popup-toggle` (optional: `leader-error`, `modal-buttons`, `modal-footer`) |
| `modal-mouse.html` | Mouse settings | `mouse-enabled`, `mouse-touchpad`, `mouse-speed`, `mouse-natural-scroll`, `mouse-status` (optional: `modal-buttons`, `modal-footer`) |
| `modal-shortcutedit.html` | Shortcut edit | `sc-desc`, `sc-key`, `sc-type`, `sc-target`, `sc-mode`, `sc-flags` (optional: `sc-prefix`, `sc-win-size`, `sc-error`, `modal-buttons`, `modal-footer`) |
| `modal-spellcheck.html` | Spell check | `spell-word`, `spell-context`, `spell-suggestions` (optional: `modal-buttons`, `modal-footer`) |
| `modal-timepicker.html` | Time picker modal | `timepicker-preview`, `timepicker-spinner` (optional: `modal-footer`) |

---

<a id="valid-tags"></a>
## 3. Valid HTML Tags & Arbitrary Extra HTML

- **Document & window root:** `<!DOCTYPE html>`, `<html>` (`lang`, `dir`),
  `<head>`, `<title>` (HTML document metadata only—never rendered on screen),
  and `<body>`.
- **Table structure:** `<table>`, `<tbody>` (also `<thead>`, `<tfoot>`), `<tr>`
  (or standalone `<row>`), and `<td>` (also `<th>`, `<col>`).
- **Widget & rule tags:** `<object />` (modal slot placeholders), `<hr />`
  (horizontal divider rules), `<br />` (1-row spacer), and `<widget id="..." />`
  (native widget mount point).
- **Nested tables:** You can nest `<table>...</table>` inside any `<td>` to
  build multi-column or split-pane layouts (`<td><table>...</table></td>`). The
  solver resolves nested regions recursively in document order.
- **Arbitrary extra HTML:** Extra elements such as headings (`<h1>`–`<h6>`,
  which default to `token="title"`), static text rows (`<p>`, `<div>`, or
  plain text inside `<td>...</td>`), spacer columns or rows, and bordered
  `<tbody>` wrapper boxes are all solved and drawn alongside your app or modal
  slots. Static text inside `<td>...</td>`, `<p>`, `<div>`, and headings wraps
  across lines (`overflow="wrap"`) by default unless `overflow="truncate"`
  (alias `nowrap`) or `overflow="marquee"` (horizontally scrolled via
  `MenuView`'s marquee timer) is set, and `height="auto"` measures
  wrapped line counts against available column width. In `menu*.html` layouts,
  static `<td>...</td>` cells expand `{menu.*}`, `{locale.<key>}`, and safe
  BashMenu placeholders (with `{command:...}` / `{cmd:...}` blocked), including
  in sibling cells alongside a `<td>` containing nested `<p>` or `<table>`.
- **Inline HTML & BBCode in static cells:** Static text cells (`<td>...</td>`,
  `<p>...</p>`, `<div>...</div>`, and headings `<h1>`–`<h6>`) support both
  BBCode tags (`[b]`, `[i]`, `[u]`, `[s]`, `[color=...]`, `[font=...]`, etc.)
  and inline HTML formatting tags: `<b>` / `<strong>` (bold), `<i>` / `<em>`
  (italic), `<u>` (underline), `<s>` / `<del>` / `<strike>` (strikethrough),
  and `<font face="<name>">...</font>` (also accepts `name=` or `font=`).
  Direct static text `<td>`, `<th>`, `<col>`, and block elements (`<h1>`–`<h6>`,
  `<p>`, `<div>`) also accept `font="<name>"` or `unicode-font="<name>"`
  using the 27 single-codepoint Unicode styles listed in
  [macros.md](macros.md#unicode-fonts) (automatically falling back to plain
  ASCII on bare Linux TTYs without `/dev/fb0` TTF active). Visible width strips
  formatting tags before calculating `align` placement and `width="auto"`
  column sizing.

```html
<tbody id="banner" height="auto" border="rounded">
  <tr>
    <td align="center" token="accent">Custom Header Text</td>
  </tr>
</tbody>
```

---

<a id="valid-attributes"></a>
## 4. Valid Attributes & Properties

### `<body>` Attributes

| Attribute | Values | Description |
| :--- | :--- | :--- |
| `border` | `theme`, `single`, `double`, `rounded`, `none` | Outer window frame (`theme` by default). |
| `shadow` | `theme`, `true`, `false` | Draw drop shadow behind window (`true` by default). |
| `padding` | `n`, `v h`, or `t r b l` | Inner padding in terminal cells (1, 2, or 4 non-negative integers). |
| `max-width` | integer columns | Maximum outer window width. |
| `max-height` | integer rows | Maximum outer window height. |
| `align` | `left`, `center`, `right`, `start`, `end` | Horizontal placement when `max-width` is smaller than screen (`middle` aliases `center`; `style="text-align: ..."` supported; defaults to `start`). |
| `valign` | `top`, `middle`, `bottom` | Vertical placement when `max-height` is smaller than screen (`center` aliases `middle`; `style="vertical-align: ..."` supported; defaults to `middle` when `max-height` is set, otherwise `top`). |
| `dir` | `ltr`, `rtl`, `{locale.dir}` | Reading direction override (mirrors columns when `rtl`). |
| `title` | string or macro | Optional window title override. |
| `tint` | `0..=100` (optional `%`) | Background tint strength percentage for the window (alias: `tint-opacity`, clamped to `0..=100`). |
| `tint-color` | token, `#rrggbb`, ANSI name, `0..=255` | Target color for `tint` blending (defaults to `background`). |

### `<tbody>` Attributes

| Attribute | Values | Description |
| :--- | :--- | :--- |
| `id` | string | Section identifier (`menu`, `active_tag`, `plugins`, `gutter`, `status`, `help`, `content`, `properties`, etc.). |
| `height` | `auto`, integer rows, `N%` | Vertical size constraint (`auto` by default). |
| `flex` | integer weight | Proportional share of remaining vertical height (e.g., `flex="1"`). |
| `min-height` | integer rows | Minimum row height. |
| `max-height` | integer rows or `N%` | Maximum row height in normal state. |
| `expanded-max-height` | integer rows or `N%` | Maximum row height when help gutter is expanded. |
| `border` | `theme`, `single`, `double`, `rounded`, `all`, `top`, `bottom`, `left`, `right`, `none` (combinable) | Per-section box border, single edge, or multi-edge combination with optional style (`none` by default). |
| `padding` | `n`, `v h`, or `t r b l` | Inner padding in terminal cells (1, 2, or 4 non-negative integers; whitespace, `,`, or `;` delimited). |
| `data-if` | predicate name | Conditional visibility flag (prefix with `!` in modals to negate). |
| `token` | theme token name | Theme color token for the section. |
| `scroll` | `vertical`, `vertical-carousel`, `horizontal-carousel`, `none` | Scrolling or centered carousel mode (aliases `carousel-v`, `carousel-h`). Both carousel modes progressively dim non-active siblings by slot distance from the active selection (`0.72` → `0.50` → `0.34` → `0.22` toward background on TrueColor/256-color terminals; `Modifier::DIM` fallback on 16/8-color or `Color::Reset` backgrounds). |
| `wrap` | `true`, `false` | Wrap-around navigation (defaults to `true` for carousels, `false` for lists). |
| `item-width` | integer (`>= 6`) | Target column width per item in `horizontal-carousel` (default `24`). |
| `visible-siblings` | integer (`>= 0`) | Max siblings on each side of centered carousel item (alias: `siblings`). |
| `align` | `left`, `center`, `right`, `start`, `end` | Horizontal alignment for direct child cells left without explicit `align` (`middle` aliases `center`; `style="text-align: ..."` supported; never bleeds into nested containers; theme `widget-plugins.<id>.align` or `widget-clocks.<id>.align` overrides widgets). |
| `valign` | `top`, `middle`, `bottom` | Vertical alignment for direct child cells left without explicit `valign` (`center` aliases `middle`; `style="vertical-align: ..."` supported; defaults to `top`; never bleeds into nested containers). |
| `tint` | `0..=100` (optional `%`) | Background tint strength percentage for this section (alias: `tint-opacity`, clamped to `0..=100`). |
| `tint-color` | token, `#rrggbb`, ANSI name, `0..=255` | Target color for `tint` blending (defaults to `background`). |

- **Multi-edge borders & themed T-junctions (`border="..."`):** Accepts
  `none`/`false`/`0`, `all`/`box`/`true`/`1`, optional line styles (`theme`,
  `single`, `double`, `rounded`/`round`), and arbitrary combinations of `top`,
  `bottom`, `left`, and `right` separated by ASCII whitespace, commas (`,`),
  or semicolons (`;`) — for example, `border="top, bottom"`,
  `border="top bottom right"`, or `border="double; top; bottom"`. Conflicting
  styles, unknown tokens, empty values, or combining `none` with other tokens
  fail strict layout parsing (`ymlcheck -H`) instead of silently falling back
  to `none`. Corners and T-junctions are endpoint-gated, and vertical edges
  draw 1-column dividers (`+0` vertical rows, `+1` horizontal column) using
  the theme's `border_vertical_left` or `border_vertical_right` glyph in
  `inner_border` color. Supported on `<tbody>`, `<thead>`, `<tfoot>`, `<row>`,
  `<widget>`, `<td>` / `<th>` / `<col>`, `<object>`, and generic block tags
  (plus `menuedit` pane borders). When touching a horizontal border glyph
  immediately above or below (`─`, `═`, `━`, `-`, or the theme's
  `border_horizontal_top`, `border_horizontal_bottom`, or `gutter_border`),
  BashMenu automatically swaps that junction cell for the matching themed
  T-junction (`┬`/`╤`/`╥`/`╦`/`┯`/`┳`/`┰` on top; `┴`/`╧`/`╨`/`╩`/`┷`/`┻`/`┸`
  on bottom; theme `top_tee`/`bottom_tee` fallback) while preserving the
  horizontal border's style. Only real vertical border spans are tracked, so
  literal `|` or `│` characters inside text never create false junctions.
- **Inner padding (`padding`):** Accepts 1, 2, or 4 non-negative integers
  (`all`, `vertical horizontal`, or `top right bottom left`) separated by
  ASCII whitespace, commas (`,`), or semicolons (`;`). Three values or
  non-numeric entries fail layout parsing. Supported on `<body>`, `<tbody>` /
  `<thead>` / `<tfoot>`, standalone `<row>` (applied once to the section),
  `<widget>`, `<tr>`, `<td>` / `<th>` / `<col>`, `<object>` (including
  `<object type="plugin" />`), and generic block tags (`<p>`, `<div>`,
  `<h1>`–`<h6>`, etc.). On a plugin fragment's root `<div>`, invalid `padding`
  values silently default to `0` instead of raising a parse error.
- **Background tint (`tint` / `tint-opacity` and `tint-color`):**
  - **Supported elements:** Works on `<body>`, `<tbody>` / `<thead>` / `<tfoot>`,
    `<tr>`, `<td>` / `<th>` / `<col>`, `<widget>`, standalone `<row>`,
    `<object>`, and generic block tags inside `<body>` (such as `<div>`,
    `<section>`, `<header>`, `<footer>`, and `<h1>`–`<h6>`). Inline text tags
    (`<span>`, `<a>`, `<code>`, etc.) and `<table>` wrappers remain unaffected.
  - **With wallpaper:** Half-block wallpapers blend each non-highlighted cell
    (`upper`, `lower`, and `avg_bg`) toward `tint-color` by `tint`%.
    Full-resolution wallpapers are also tinted in **Kitty Graphics Protocol**
    terminals (`Kitty`, `Ghostty`, `WezTerm` — baked into the uploaded PNG with
    automatic cache invalidation) and in **Linux `/dev/fb0` image mode**
    (`-i` / `--image` — blended directly onto the framebuffer wallpaper slice).
    Themes locked to `renderer: ansi` skip full-pixel transparency and tinting,
    compositing tinted ANSI block cells directly instead.
  - **Without wallpaper:** Blends `theme.background` toward `tint-color` by
    `tint`% on non-highlighted cells (including when `/dev/fb0` image mode has
    no wallpaper image) so solid-background themes can shade panels. Omitting
    `tint-color` defaults to `background` (a no-op without a wallpaper), so
    specify a contrasting color such as `shadow` or `#1a1b26`.
  - **Bordered containers & `tint_borders`:** Works on bordered `<body>`,
    `<tbody>`, and `<td>` frames. By default (`tint_borders: true` in
    `bashmenu.themes`), overlays cover border glyphs as well as the interior;
    set `tint_borders: false` globally or per ID under `tints.<id>` to tint
    only the interior.
  - **Theme overrides (`tints.<id>`) & fallback IDs:** Theme entries under
    `tints.<id>` (`opacity`, `color`, `tint_borders`) override HTML `tint` /
    `tint-opacity` / `tint-color` attributes for matching IDs (for example, an
    HTML layout can set `tint="0%"` so the region appears in `themeedit` while
    staying untinted unless a theme overrides it). When an element declares
    tint attributes without an `id`, `<body>` resolves to `"body"`, and other
    elements (`<tbody>`, `<tr>`, `<td>`/`<th>`/`<col>`, `<object>`, etc.)
    receive deterministic lowercase IDs `"tint_1"`, `"tint_2"`, ... in document
    order.

```html
<tbody id="menu" border="theme" tint="45%" tint-color="shadow">
  <tr data-for="item"><td data-slot="label" flex="1"></td></tr>
</tbody>
```

- **Two-tier vertical `height="auto"` allocation:**
  1. **Rigid sections first:** Fixed, percentage, and non-scrollable
     `height="auto"` sections (such as `<object type="clock" />`,
     `<object type="banner" />`, `#plugins`, `<hr />`, and static rows) claim
     their natural vertical height first so an earlier scrollable section
     never starves them.
  2. **Scrollable `height="auto"` sections second:** Scrollable
     `height="auto"` sections (such as `<tbody id="menu" height="auto"
     scroll="vertical">`) take the remaining vertical space capped at their
     visible item count (shrinking when short and scrolling when tall), while
     keeping a floor (`min-height` if set, or up to `3` rows) on tiny
     terminals so `#menu` stays usable.
- **`#menu` `flex="1"` vs. `#plugins`:** Built-in layouts use `flex="1"` on
  `#menu` so it stretches to fill all remaining vertical space. `#plugins`
  consumes any unused vertical space below `#menu` (whether `#menu` uses fixed
  `height`, `N%`, `max-height`, `height="auto"`, or spare space in a
  `flex="1"` layout) while preserving menu priority when space is tight.
- **`flex` `min-height` reservation & wrapped cell height:** The vertical
  solver reserves the declared `min-height` of visible `flex` sections (clamped
  to `max-height` / `expanded-max-height` and viewport height) before
  allocating rigid sections, guaranteeing a floor for panes such as `#menu`
  with `min-height="7"` on short terminals. Measuring wrapped text heights
  inside `flex` cells also accounts for sibling column widths.

### `<tr>` Attributes

| Attribute | Values | Description |
| :--- | :--- | :--- |
| `id` | string | Optional row identifier. |
| `data-for` | `item`, `plugin`, `property` | Repeating data-binding loop variable. |
| `data-when` | `item`, `divider` | Discriminates item rows from divider rows in `#menu`. |
| `data-if` | predicate name | Conditional visibility predicate. |
| `token` | theme token name | Default color token for cells in this row. |
| `active-token` | theme token name | Color token applied when this row is selected. |
| `tint` | `0..=100` (optional `%`) | Background tint strength percentage for this row (alias: `tint-opacity`). |
| `tint-color` | token, `#rrggbb`, ANSI name, `0..=255` | Target color for `tint` blending (defaults to `background`). |
| `padding` | `n`, `v h`, or `t r b l` | Inner padding inside the row in terminal cells (1, 2, or 4 non-negative integers). |
| `align` | `left`, `center`, `right`, `start`, `end` | Horizontal alignment for direct cells in this row that omit `align` (`middle` aliases `center`; `style="text-align: ..."` supported). |
| `valign` | `top`, `middle`, `bottom` | Vertical alignment for direct cells in this row that omit `valign` (`center` aliases `middle`; `style="vertical-align: ..."` supported). |

### `<td>` Attributes

| Attribute | Values | Description |
| :--- | :--- | :--- |
| `id` | string | Optional cell identifier. |
| `data-slot` | slot name | Binds cell to an app or modal slot (e.g., `label`, `tree`, `canvas`). |
| `colspan` | integer (`>= 1`) | Number of logical columns spanned (`1` by default). |
| `width` | `auto`, integer cols, `N%` | Horizontal width constraint. |
| `max-width` | integer cols or `N%` | Maximum width cap. |
| `flex` | integer weight | Proportional share of remaining horizontal width. |
| `align` | `left`, `center`, `right`, `start`, `end` | Horizontal alignment for direct cell content, overriding parent `<tr>`/`<tbody>` (`middle` aliases `center`; `style="text-align: ..."` supported; defaults to `start`). |
| `valign` | `top`, `middle`, `bottom` | Vertical alignment for direct cell content, overriding parent `<tr>`/`<tbody>` (`center` aliases `middle`; `style="vertical-align: ..."` supported; defaults to `top`). |
| `overflow` | `truncate`, `marquee`, `wrap` | Overflow behavior (`wrap` by default for static `<td>...</td>`, `<p>`, and block text; `truncate` by default for `data-slot` cells; `nowrap` aliases `truncate`; `marquee` scrolls static `<td>`/`<p>` text horizontally via `MenuView`'s marquee timer). |
| `priority` | `high` | Reserves width before lower-priority flex siblings in narrow terminals. |
| `data-if` | predicate name | Conditional cell visibility (e.g., `has_tag`, `show_line_numbers`). |
| `token` | theme token name | Color token for cell content. |
| `active-token` | theme token name | Color token when selected. |
| `border` | `theme`, `single`, `double`, `rounded`, `all`, `top`, `bottom`, `left`, `right`, `none` (combinable) | Optional border, single edge, or multi-edge combination with optional style around this cell/pane. |
| `padding` | `n`, `v h`, or `t r b l` | Inner padding inside the cell in terminal cells (1, 2, or 4 non-negative integers; whitespace, `,`, or `;` delimited). |
| `title` | string | Optional pane title override (used by `menuedit` and `shortcutedit`). |
| `src` | filename | Sub-layout `.html` file reference (required on `menuedit`'s `inspector` cell). |
| `scrollbar` | `true`, `false` | Show or hide the modal scrollbar for this slot (omitted = modal default). |
| `tint` | `0..=100` (optional `%`) | Background tint strength percentage for this cell (alias: `tint-opacity`). |
| `tint-color` | token, `#rrggbb`, ANSI name, `0..=255` | Target color for `tint` blending (defaults to `background`). |
| `font` / `unicode-font` | 27 Unicode font names/aliases | Applies a single-codepoint Unicode font style to direct static cell text (see [macros.md](macros.md#unicode-fonts)). |

- **Two-tier horizontal `width="auto"` allocation (multi-column rows):**
  1. **Rigid `width="auto"` columns first:** Columns containing rigid widgets
     (big-font `<object type="clock" />`, `<object type="banner" />`, static
     text, or nested `<table>`s of rigid widgets) measure and claim their
     natural column width first instead of splitting 50/50 or taking 100% of
     the row, squeezing proportionally if rigid columns would crowd sibling
     flexible columns on narrow terminals.
  2. **Flexible `width="auto"` columns second:** Columns containing `#menu`,
     `#plugins`, `#active_tag`, `<hr />`, scrollable sections, or empty spacers
     share the remaining horizontal width.

### `<object>` Attributes

Modal templates place `<object />` tags inside `<td>` cells (or directly in
`<body>`) to mark interactive widget regions:

| Attribute | Values | Description |
| :--- | :--- | :--- |
| `type` | slot name | Required modal slot name (also accepts `data-slot`). |
| `data` | string | Optional payload hint associated with the slot. |
| Layout attributes | `id`, `width`, `height`, `flex`, `max-width`, `min-height`, `expanded-max-height`, `align`, `valign`, `overflow`, `data-if`, `token`, `color-token`, `active-token`, `border`, `padding`, `title`, `scrollbar`, `tint`, `tint-opacity`, `tint-color` | Behave identically to `<td>` / `<tbody>` (`color-token` aliases `token`; `align` and `valign` also accept inline `style="text-align: ..."` / `style="vertical-align: ..."`). |

- **`scrollbar="true|false"`:** Explicitly enables or disables the vertical
  scrollbar for a modal slot on `<td>`, `<th>`, `<col>`, or an `<object>`
  inside a table cell (for example, `<td id="modal-body" scrollbar="false">`
  or `<object type="modal-body" scrollbar="true" />`). When omitted, each
  modal uses its built-in default: `RadioModal`, `FilePickerModal`,
  `StreamOutputModal`, `MessageModal`, and `TypePickerModal` default to
  `true`, while `ThemePickerModal` defaults to `false`.

### `<hr>` Attributes

| Attribute | Values | Description |
| :--- | :--- | :--- |
| `char` | single char or `{theme.divider.char}` | Repeating horizontal rule glyph (defaults to `─`). |
| `length` | `100%`, `<N>%`, `window`, `border`, `{theme.divider.length}` | Rule span and outer-wall connection mode. |
| `id` | string | Optional section identifier (standalone or sibling `<hr>`). |
| `token` | theme token name | Optional color token override (defaults to `divider`). |
| `valign` | `top`, `middle`, `bottom` | Vertical placement of the 1-row rule inside its cell or section (`center` aliases `middle`; `style="vertical-align: ..."` supported; defaults to `top`). |
| `data-if` | predicate name | Conditional visibility flag for standalone/sibling `<hr>`. |

- **`length="100%"` or `<N>%`:** Draws inside the cell or section's inner
  content area. Values below `100%` (such as `length="80%"`) center the rule
  horizontally within the inner width.
- **`length="window"` or `length="border"`:** Extends across any `<body>`
  padding to touch the outer window frame on both sides, automatically drawing
  matching T-junctions (`├`/`┤`, `╟`/`╢`, `╞`/`╡`, `╠`/`╣`, or your theme's
  `left_tee`/`right_tee` fallback such as `+`). When `<body border="none">`,
  the rule spans the full window width without T-junctions.

### `<br>`, `<row>` & `<widget>` Attributes

- **`<br />`:** Inserts a 1-row spacer inside a section or cell. Supports
  `data-if` for conditional visibility.
- **Standalone `<row>`:** Outside a `<tbody>` or `<td>`, creates a single-row
  section supporting `id`, `data-for`, `data-when`, `data-if`, `token`,
  `active-token`, `height` / `flex`, `min-height`, `max-height`,
  `expanded-max-height`, `border`, `padding`, `align`, `valign`, `tint` /
  `tint-opacity`, and `tint-color` (`padding` and `tint` apply once to the
  outer section).
- **`<widget id="..." />`:** Requires a non-empty `id` attribute and accepts
  `height` / `flex`, `min-height`, `max-height`, `expanded-max-height`,
  `border`, `padding`, `align`, `valign`, `data-if`, `token`, `tint` /
  `tint-opacity`, and `tint-color`. See
  [widgets.md — `<widget>` Mount Points](widgets.md#widget-element).
- **Generic block tags (`<div>`, `<p>`, `<blockquote>`, `<form>`, `<center>`,
  `<h1>`–`<h6>`, etc.):** Support `align` (`<center>` defaults to `center`) and
  `valign`, including inline `style="text-align: ..."` and
  `style="vertical-align: ..."`.

### Container-Scoped Alignment (`align` & `valign`)

Horizontal and vertical alignment work across `<body>`, `<tbody>` / `<thead>` /
`<tfoot>`, `<tr>`, `<td>` / `<th>` / `<col>`, `<object>`, `<hr>` (`valign`
only), standalone `<row>`, `<widget>`, and generic block tags:

- **Accepted values:**
  - `align="left|center|right|start|end"` (`middle` aliases `center`;
    `style="text-align: ..."` is also supported).
  - `valign="top|middle|bottom"` (`center` aliases `middle`;
    `style="vertical-align: ..."` is also supported).
- **Container-scoping rule:** `align` and `valign` apply only to the **direct
  contents** of a container. They never move the container box itself (except
  `<body>` inside the terminal window) and never bleed into deeper nested
  `<table>` or block containers. Each nested container starts fresh at
  top-start unless it declares its own alignment.
- **Explicit child overrides:** An explicit `align` or `valign` on a child
  overrides its parent. For example, `<td align="left">` inside
  `<tr align="center">` stays left-aligned.
- **Self-closing `<object ... />` widgets:** When placed as the sole widget
  inside a `<td>`, an `<object ... />` uses its own `align` / `valign` or
  inherits from its enclosing `<td>` / `<tr>` / `<tbody>` when omitted. See
  [widgets.md](widgets.md) for per-widget attributes and theme overrides.
- **Defaults:**
  - General cells and sections default to top-start (top-left in LTR, top-right
    in RTL).
  - `<body>` centers vertically (`middle`) when `max-height` is set and
    `valign` is omitted; set `valign="top|middle|bottom"` to override.
  - `<object type="clock|banner|spinner">` defaults to `valign="middle"` and
    `align="start"` (inheriting enclosing `<td>` / `<tr>` / `<tbody>` `align`
    when set) and immediately obeys any explicit `align` or `valign`.
  - Built-in Date, Time, and Date/Time picker modals (`modal-datepicker.html`,
    `modal-timepicker.html`, `modal-datetimepicker.html`) default to `center` /
    `middle` on their calendar and time spinner slots (`datepicker-calendar`,
    `timepicker-spinner`, `datetimepicker-calendar`, `datetimepicker-time`) and
    `center` / `top` on their preview and footer slots, immediately obeying any
    explicit `align` or `valign`.

```html
<tbody id="summary" height="6" align="center" valign="middle">
  <tr>
    <td>Centered both ways</td>
    <td align="left" valign="top">Overrides parent to top-left</td>
    <td>
      <table>
        <tr><td>Nested table resets to top-start</td></tr>
      </table>
    </td>
  </tr>
</tbody>
```

---

<a id="big-font-objects"></a>
## 5. `<object>` Widgets, Plugins & Modal Slots

Menu and modal layouts embed four reusable widget types plus 60 specialized
modal slots (see [widgets.md](widgets.md) as the single source of truth for
widget attributes):

- **Big-font `<object type="clock" />` & `<object type="banner" />`:** See
  [widgets.md — Clock](widgets.md#clock-object),
  [widgets.md — Banner](widgets.md#banner-object), and the
  [Big-Font Engine (9 Multi-Row + 27 Unicode)](widgets.md#big-font-engine).
- **Animated `<object type="spinner" />`:** See
  [widgets.md — Spinner](widgets.md#spinner-object).

<a id="plugin-objects"></a>
- **Plugin bundles (`<object type="plugin" />`):** See
  [widgets.md — Plugin Bundles](widgets.md#plugin-objects),
  [Plugin Variables (`data-*`)](widgets.md#plugin-variables), and the
  [16 Bundled Plugins](widgets.md#bundled-plugins).

<a id="modal-objects"></a>
### Modal `<object type="..." />` Slots (60 across 15 families)

Every `<object type="..." />` below marks a specialized widget slot inside one
of the 15 modal layout families (see [Section 2](#layout-types) for template
names). Modal slots accept `data-slot="..."` as an alias for `type="..."` and
all generic `<object>` attributes from [Section 4](#valid-attributes).

> **Note on `<body>` `width` / `height`:** Although several default
> `modal-*.html` files include `width="..."` and `height="..."` attributes on
> `<body>`, the layout parser reads only `max-width` and `max-height` on
> `<body>`—modal dimensions are determined by each modal's built-in sizing
> logic.

#### Modal `data-if` Predicates

Modal templates toggle optional sections using these boolean flags (prefix
with `!` to negate):

| Predicate | Active When | Used In |
| :--- | :--- | :--- |
| `has_header` | Modal displays a header block | `modal.html` |
| `has_buttons` | Modal displays action buttons | `modal.html`, `modal-filepicker.html` |
| `has_footer` | Modal displays a footer hint bar | `modal.html`, `modal-filepicker.html` |
| `has_checkboxes` | Color picker shows checkbox options | `modal-colorpicker.html` |
| `is_save_as` | File picker is in Save As / filename-entry mode | `modal-filepicker.html` |
| `has_leader` | Shortcut edit modal shows leader prefix row | `modal-shortcutedit.html` |
| `is_streaming` | Shortcut edit modal uses streaming/interactive sizing | `modal-shortcutedit.html` |

#### Slot Reference by Modal Family

| Modal Family | `<object type="..." />` | Req / Opt | Role |
| :--- | :--- | :--- | :--- |
| Universal (`modal.html`) | `modal-header` | Opt (`has_header`) | Dialog header text or metadata row |
| | `modal-body` | Req | Primary scrollable content (`scrollbar="true\|false"`) |
| | `modal-buttons` | Opt (`has_buttons`) | Centered action button row *(reused by other modals)* |
| | `modal-footer` | Opt (`has_footer`) | Bottom help/keybinding bar *(reused by other modals)* |
| Wallpaper (`modal-background.html`) | `bg-image` | Req | Wallpaper image path input and browse trigger |
| | `bg-opacity` | Req | Opacity factor control (`0.0`–`1.0`) |
| | `bg-scaling` | Req | Scaling mode selector (`cover`, `fit`, etc.) |
| | `bg-mode` | Req | Glyph rendering mode (`halfblock`, `quarterblock`, `auto`) |
| | `bg-clustering` | Req | Horizontal clustering threshold (`0`–`128`) |
| | `bg-quantization` | Req | Channel quantization step (`1`–`32`) |
| | `bg-fallback-mode` | Opt | Text-mode fallback selector (`same`, `none`, `gradient`) |
| | `bg-fallback-image` | Opt | Custom fallback image path and browse button |
| Calculator (`modal-calculator.html`) | `calc-mode` | Req | Mode tabs (`Standard`, `Programmer`, `Convert`) |
| | `calc-tape` | Req | 4-line clickable history paper tape |
| | `calc-display` | Req | Active expression, result, and base readouts |
| | `calc-keypad` | Req | Interactive button keypad / converter controls |
| Clock / Timer (`modal-clock.html`) | `clock-mode` | Req | Mode tabs (`Clock`, `Stopwatch`, `Timer`) |
| | `clock-display` | Req | Live big-font time / countdown readout |
| | `clock-controls` | Req | Start/pause, lap, reset, preset, and mute controls |
| | `clock-list` | Req | Scrollable lap splits or timer info area |
| Color Picker (`modal-colorpicker.html`) | `color-tabs` | Req | 4-tab bar (`256`, `TrueColor`, `Hex`, `Theme`) |
| | `color-surface` | Req | Active palette grid, HSV canvas, or hex input |
| | `color-swatch` | Req | Preview swatch for current vs. selected color |
| | `color-footer` | Req | Key hints and active color code readout |
| | `color-checkboxes` | Opt (`has_checkboxes`) | Apply-to-base / derive-from-wallpaper toggles |
| Date Picker (`modal-datepicker.html`) | `datepicker-preview` | Req | Selected `YYYY-MM-DD` preview header |
| | `datepicker-calendar` | Req | Interactive Gregorian month calendar grid |
| Date & Time Picker (`modal-datetimepicker.html`) | `datetimepicker-preview` | Req | Combined date + time selection preview header |
| | `datetimepicker-calendar` | Req | Month calendar grid pane |
| | `datetimepicker-time` | Req | Time spinner pane |
| File Picker (`modal-filepicker.html`) | `file-path` | Req | Current directory path header |
| | `file-list` | Req | Scrollable directory/file listing |
| | `filename-input` | Opt (`is_save_as`) | Save As / new filename text input |
| Grid Picker (`modal-gridpicker.html`) | `grid-surface` | Req | 16×16 ANSI color or CP437 character grid |
| | `grid-status` | Req | Hovered code and selection hint row |
| Item Edit (`modal-itemedit.html`) | `item-type-bar` | Req | Item type selector bar |
| | `item-form` | Req | Scrollable item property fields and live preview |
| Leader Settings (`modal-leaders.html`) | `leader-key` | Req | Leader key capture/display row |
| | `leader-timeout` | Req | Chord timeout (ms) input row |
| | `leader-popup-toggle` | Req | Which-key popup overlay toggle |
| | `leader-error` | Opt | Validation error message area |
| Mouse Settings (`modal-mouse.html`) | `mouse-enabled` | Req | Master Linux TTY mouse toggle |
| | `mouse-touchpad` | Req | `evdev` multi-touch touchpad toggle |
| | `mouse-speed` | Req | Pointer speed multiplier selector |
| | `mouse-natural-scroll` | Req | 2-finger natural scroll toggle |
| | `mouse-status` | Req | Active TTY mouse backend status readout |
| Shortcut Edit (`modal-shortcutedit.html`) | `sc-desc` | Req | Shortcut description input |
| | `sc-key` | Req | Key combination / chord capture row |
| | `sc-type` | Req | Shortcut action type selector |
| | `sc-target` | Req | Target command, script, file, or macro input |
| | `sc-mode` | Req | Execution mode selector |
| | `sc-flags` | Req | Boolean flags (`enabled`, `show_in_gutter`, etc.) |
| | `sc-prefix` | Opt (`has_leader`) | Leader prefix indicator row |
| | `sc-win-size` | Opt (`is_streaming`) | Floating modal `window_percent` input |
| | `sc-error` | Opt | Validation error message area |
| Spell Check (`modal-spellcheck.html`) | `spell-word` | Req | Highlighted misspelled word header |
| | `spell-context` | Req | Quoted surrounding text excerpt |
| | `spell-suggestions` | Req | Numbered `1`–`8` replacement suggestions list |
| Time Picker (`modal-timepicker.html`) | `timepicker-preview` | Req | Selected time preview header |
| | `timepicker-spinner` | Req | Hour, minute, optional second, and AM/PM spinner |

<a id="layout-placeholders"></a>
### Dynamic `{menu.*}` & Safe Placeholders (`menu*.html`)

In `menu*.html` layouts, `<head><title>{menu.title}</title></head>` is HTML
document metadata only and is not rendered on screen. To display a dynamic
title header or live menu metadata, place `<object type="banner" text="..." />`
or a static `<td>...</td>` cell inside a `<tbody>` in `<body>`:

| Placeholder | Value |
| :--- | :--- |
| `{menu.title}` | Current menu's title (BBCode stripped). |
| `{menu.item}` | Currently selected item's label without its `[...]` right-aligned data tag. |
| `{menu.data}` | Selected item's right-aligned `[...]` data text (outer brackets stripped; empty string if none). |
| `{menu.path}` | Breadcrumb trail from the root menu to the current submenu joined by `" > "`. |
| `{menu.shortcut}` | Dynamically assigned shortcut key for the selected item (`1`–`9`, `a`–`z`, `A`–`Z`, or empty string if none). |
| `{menu.index}` | 1-based position of the selected item among selectable items (or `0` if empty). |
| `{menu.count}` | Total count of selectable items in the current menu. |
| `{menu.depth}` | Submenu nesting depth (`0` for root menu, `1` for first submenu, etc.). |

Safe BashMenu placeholders (such as `{user}`, `{host}`, `{theme}`,
`{version}`, `{layout}`, `{window_width}`, `{window_height}`,
`{screen_width}`, and `{use_nerd_fonts}` using live viewport dimensions) and
`{locale.<key>}` also expand inside `<object type="banner" text="..." />` and
static `<td>...</td>` cells. `{command:...}` / `{cmd:...}` shell macros are
intentionally blocked in layout banners and cells for safety and render
performance.

```html
<tbody id="header" height="5">
  <tr>
    <td><object type="banner" text="{menu.title}" font="block" align="left" /></td>
    <td width="36"><object type="clock" font="led" format="12h" date="true" align="right" /></td>
  </tr>
</tbody>
<tbody id="breadcrumb" height="auto">
  <tr>
    <td align="left" token="gutter">{menu.path}</td>
    <td align="right" token="accent">{menu.index}/{menu.count}</td>
  </tr>
</tbody>
```

---

<a id="border-aware-auto"></a>
## 6. Border-Aware `height="auto"`

When a `<tbody>` uses `height="auto"`, the solver measures the actual wrapped
content lines against the section's available inner width (after subtracting
any left/right border walls):

- Empty or whitespace-only content resolves to **0** content rows.
- 1 wrapped line resolves to **1** row, 3 wrapped lines resolve to **3** rows,
  and 5 wrapped lines resolve to **5** rows.
- `<object type="clock" />` and `<object type="banner" />` widgets resolve to
  their font row height (`1` row for `system` and Unicode styles, `3` rows for
  `mini`/`thin`/`retro`, `4` rows for `led`/`led-bold`/`block`/`compact`, `7`
  rows for `tall`, plus `+1` row for `clock` `date="true"`, or `+2` when
  combined with `label-pos="top|bottom"`).
- `#menu` with `height="auto"` resolves into remaining vertical space up to its
  visible item count (clamped by `max-height` if set, with a `min-height` or
  up to `3`-row floor on tiny terminals) and scrolls when more items exist than
  fit.

If that `<tbody>` also sets a `border="..."` attribute (and content height is
greater than 0), the solver automatically adds only the thickness of the
enabled edges:

- Neither `top` nor `bottom` (`none`, `left`, `right`, or `left, right`):
  **+0** vertical rows
- Only `top` or only `bottom`: **+1** vertical row
- Both `top` and `bottom` (full box or `top, bottom`): **+2** vertical rows
- Each enabled `left` or `right` edge: **+1** horizontal column (**+2**
  columns when both are enabled)

Because border thickness is added automatically, you do not need to pad
`height="auto"` sections manually.

---

<a id="discovery-config"></a>
## 7. Discovery, Configuration & Validation

### Template Search Directories

BashMenu looks for `.html` templates in the active `layouts/` folder matching
the current launch mode:

1. **Standard mode:** `~/.config/bashmenu/layouts/`
2. **`--local` mode:** `<current_working_dir>/layouts/`
3. **`--repo` mode:** `{dev_dir}/defaults/layouts/`
4. **Built-in fallback / `--no-config`:** Compiled-in templates from
   `defaults/layouts/`.

### Configuration Precedence

Templates resolve in this order (highest priority first):

1. `--layout <NAME>` CLI flag (supported by `menuedit`, `shortcutedit`,
   `bashedit`, and `themeedit`).
2. `settings.*_layout` in `bashmenu.yml` (such as `settings.layout`,
   `settings.note_layout`, `settings.bashedit_layout`,
   `settings.menuedit_layout`, `settings.themeedit_layout`,
   `settings.shortcutedit_layout`, and modal layout keys).
3. `theme.*_layout` in `bashmenu.themes`.
4. Built-in default template for that app or modal.

In `themeedit`, open the **`Layouts:`** heading in the left sidebar to browse
and assign validated templates for all apps and modals. Selecting
`"[ default ] (inherit)"` clears the override so the next tier takes over.
When selecting any color token in `themeedit`, the `HTML tokens:` line at
the bottom of the preview pane also lists all HTML `token="..."` attribute
names (including aliases such as `selected` and `status_text`) that map to
that color.

### Validating Templates with `ymlcheck -H`

Run `ymlcheck -H` (or `ymlcheck --layout`) on any `.html` file to validate its
syntax and verify it against all 22 app and modal layout families (invalid or
contradictory `border="..."` attributes—including on
`<object type="plugin" ... />`—fail validation instead of silently falling back
to `none`):

```bash
ymlcheck -H ~/.config/bashmenu/layouts/my-menu.html
ymlcheck -H ~/.config/bashmenu/layouts/modal-filepicker.html
```

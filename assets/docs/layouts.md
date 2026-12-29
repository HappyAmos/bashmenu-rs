# BashMenu HTML Layouts Reference

<a id="index"></a>
## Index

- [← Documentation Index](index.md)
- [1. Overview](#overview)
- [2. All 22 Layout Types & Required Parts](#layout-types)
- [3. Valid HTML Tags & Arbitrary Extra HTML](#valid-tags)
- [4. Valid Attributes & Properties](#valid-attributes)
- [5. Big-Font `<object>` Widgets (`clock` & `banner`)](#big-font-objects)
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
| `modal-clock.html` | Clock / timer modal | `clock-mode`, `clock-display`, `clock-controls`, `clock-list` (optional: `modal-footer`) |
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
  using the 25 single-codepoint Unicode styles listed in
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
| `align` | `left`, `center`, `right`, `start`, `end` | Horizontal placement when `max-width` is smaller than screen. |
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
| `scroll` | `vertical`, `vertical-carousel`, `horizontal-carousel`, `none` | Scrolling or centered carousel mode. |
| `wrap` | `true`, `false` | Wrap-around navigation (defaults to `true` for carousels, `false` for lists). |
| `item-width` | integer (`>= 6`) | Target column width per item in `horizontal-carousel` (default `24`). |
| `visible-siblings` | integer (`>= 0`) | Max siblings on each side of centered carousel item (alias: `siblings`). |
| `align` | `left`, `center`, `right`, `start`, `end` | Horizontal alignment for section content. |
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

### `<td>` Attributes

| Attribute | Values | Description |
| :--- | :--- | :--- |
| `id` | string | Optional cell identifier. |
| `data-slot` | slot name | Binds cell to an app or modal slot (e.g., `label`, `tree`, `canvas`). |
| `colspan` | integer (`>= 1`) | Number of logical columns spanned (`1` by default). |
| `width` | `auto`, integer cols, `N%` | Horizontal width constraint. |
| `max-width` | integer cols or `N%` | Maximum width cap. |
| `flex` | integer weight | Proportional share of remaining horizontal width. |
| `align` | `left`, `center`, `right`, `start`, `end` | Horizontal alignment inside cell. |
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
| `font` / `unicode-font` | 25 Unicode font names/aliases | Applies a single-codepoint Unicode font style to direct static cell text (see [macros.md](macros.md#unicode-fonts)). |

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
| Layout attributes | `id`, `width`, `height`, `flex`, `max-width`, `min-height`, `expanded-max-height`, `align`, `overflow`, `data-if`, `token`, `color-token`, `active-token`, `border`, `padding`, `title`, `scrollbar`, `tint`, `tint-opacity`, `tint-color` | Behave identically to `<td>` / `<tbody>` (`color-token` aliases `token`). |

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

- **`length="100%"` or `<N>%`:** Draws inside the cell or section's inner
  content area. Values below `100%` (such as `length="80%"`) center the rule
  horizontally within the inner width.
- **`length="window"` or `length="border"`:** Extends across any `<body>`
  padding to touch the outer window frame on both sides, automatically drawing
  matching T-junctions (`├`/`┤`, `╟`/`╢`, `╞`/`╡`, `╠`/`╣`, or your theme's
  `left_tee`/`right_tee` fallback such as `+`). When `<body border="none">`,
  the rule spans the full window width without T-junctions.

---

<a id="big-font-objects"></a>
## 5. Big-Font `<object>` Widgets (`clock` & `banner`)

You can embed enlarged ANSI/Unicode block-character (or plain 1-row) widgets
in menu or modal layouts using `<object type="clock" />` and
`<object type="banner" />` inside a `<td>` (or directly in `<body>`). Both
widgets default to `token="accent"` and render with a built-in zero-dependency
8-style font engine:

| Style (`font` / `style`) | Aliases | Height | Appearance |
| :--- | :--- | :--- | :--- |
| `system` | `plain`, `normal`, `tiny`, `1row` | 1 row | Plain 1-row terminal text with colon-blink support. |
| `mini` | `small`, `3row`, `half-mini` | 3 rows | Compact 3-row half-block glyphs (bare-TTY safe). |
| `thin` | `line`, `wire` | 3 rows | Cap-aligned 3-row box-drawing line-art glyphs. |
| `led` | `7seg`, `digital` | 4 rows | Crisp 1-pixel 7-segment LED (bare-TTY safe). |
| `led-bold` | `led_bold`, `ledbold` | 4 rows | Chunky 2-pixel 7-segment LED (bare-TTY safe). |
| `block` | `half`, `half-block` | 4 rows | Bold retro half-block glyphs (bare-TTY safe). |
| `compact` | `quad`, `quadrant` | 4 rows | Half-width 2x2 quadrant-block glyphs. |
| `tall` | `banner`, `big` | 7 rows | Solid full-block banner glyphs (bare-TTY safe). |

When a `<tbody>` (or nested child section) uses `height="auto"` around an
`<object type="clock" />` or `<object type="banner" />`, the solver
automatically reserves the font's natural row height (`1` row for `system`;
`3` rows for `mini` and `thin`; `4` rows for `led`, `led-bold`, `block`, and
`compact`; `7` rows for `tall`; plus `+1` row when `<object type="clock"
date="true" />` is enabled—for example, `2` rows for `system` with
`date="true"`, `4` rows for `mini`/`thin` with `date="true"`, `5` rows for
`led` with `date="true"`).

### Responsive Fallback

When a widget's solved area is smaller than the requested font, the engine
scales down automatically without awkward clipping:

1. If height is `3` rows and the requested font is taller than `3`, it steps
   down to `mini`.
2. If `tall` is selected and height is under `7` rows, it steps down to
   `block`.
3. If the rendered text is wider than the available columns and height is at
   least `4`, it tries `compact`.
4. If it still does not fit or height is under `3` rows, it falls back to
   plain single-line text.

### `<object type="clock" />` Attributes

Clicking a live `<object type="clock" />` widget in a menu layout opens the
built-in `{clock}` modal. Supported attributes:

| Attribute | Values | Default | Description |
| :--- | :--- | :--- | :--- |
| `id` | string | `clock` | Optional unique ID (`clock`, `clock_2`, … when omitted) for per-clock theme overrides. |
| `font` / `style` | `system`, `mini`, `thin`, `led`, `led-bold`, `block`, `compact`, `tall` | `led` | Clock font style (`system` renders 1-row plain text). |
| `format` | `12h`, `24h` | `24h` | 12-hour or 24-hour clock display. |
| `seconds` | `true`, `false` (`1`/`0`, `yes`/`no`) | `true` | Include `:SS` seconds in output. |
| `blink` | `true`, `false` (`1`/`0`, `yes`/`no`) | `true` | Jitter-free blinking `:` separators. |
| `date` | `true`, `false` (`1`/`0`, `yes`/`no`) | `false` | Show date below digits (`>= 2` rows for `system`, `>= 4` for `mini`/`thin`, `5`+ for `led`+). |
| `timezone` | `local`/`auto`, UTC offset, IANA zone | `local` | Fixed offset (`UTC`, `GMT`, `Z`, `UTC-5`, `+05:30`, `-0500`, max `±14:00`) or IANA name (`America/New_York`) via `/usr/share/zoneinfo` / `$TZDIR`. IANA names are recommended for automatic DST transitions. |
| `label` | string | none | Optional custom clock label (for example, `Eastern` or `Tokyo HQ`). |
| `show-timezone` | `auto`, `true`, `false` (`1`/`0`, `yes`/`no`) | `auto` | `auto` appends live DST-aware `(UTC±H[:MM])` and derives a place name from IANA zones (e.g., `America/New_York` -> `New York (UTC-5)`) when a non-local `timezone` is set; compact `date="false"` inline clocks stay 1 row tall unless `label`, `show-timezone="true"`, or non-inline `label-pos` is set. `true` always shows timezone info (including `local`); `false` hides it. |
| `label-pos` | `inline`, `top` (`above`), `bottom` (`below`), `left`, `right`, `start`, `end` | `inline` | Label placement relative to digits. `inline` combines with the date line (narrow fallback: full date + label -> short date + label -> label only). `top`/`bottom` add a dedicated row; `left`/`right`/`start`/`end` sit beside the clock (`start`/`end` mirror in RTL; narrow big-font panes fall back to `inline`). |
| `token` / `color-token` | theme token name | `accent` | Theme color token used for clock digits (`color-token` aliases `token`). |

Per-theme `widget-clocks.<id>` settings in `bashmenu.themes` override matching
HTML `<object type="clock" />` attributes (and resize `#clock` automatically in
both 1D and 2D layout solving), falling back to HTML attributes and then
built-in defaults (`24h`, `seconds: true`, `blink: true`, `font: led`,
`date: false`, `align: left`, `color-token: accent`, `timezone: local`, no
custom `label`, `show-timezone: auto`, `label-pos: inline`).

### `<object type="banner" />` Attributes

| Attribute | Values | Default | Description |
| :--- | :--- | :--- | :--- |
| `text` / `data` | string | `""` | Text to render (also reads inner `<td>` text; expands `{locale.<key>}`, `{menu.*}`, and safe placeholders). |
| `font` / `style` | `system`, `mini`, `thin`, `led`, `led-bold`, `block`, `compact`, `tall` | `block` | Banner font style. |

<a id="plugin-objects"></a>
### `<object type="plugin" />` Plugin Bundles

Menu layouts can embed self-contained plugin folder bundles directly inside
`<tbody>` (without `<tr><td>`), inside `<tr><td>`, or directly in `<body>`:

```html
<tbody id="plugins" border="theme">
  <object type="plugin" name="otd" />
</tbody>
```

- **Bundle resolution:** Accepts a plugin folder name via `name`, `src`, or
  `data`, resolving `{config_dir}/plugins/<name>/` first, then
  `defaults/plugins/<name>/`. Inside each folder it loads `<name>.html`,
  falling back to `index.html` (there is no legacy flat `plugins/<name>.html`
  fallback). Single folder names only—paths containing `/`, `\`, `..`, `{`, or
  `}` are rejected. Missing bundles are skipped silently. The 16 bundled
  plugins in `defaults/plugins/` are `otd`, `vitals`, `weather`, `memory`,
  `gpu`, `man-roulette`, `sys-info`, `git-pulse`, `watchdog`, `peers`,
  `storage`, `top-procs`, `notes-digest`, `sys-alerts`, `gh-actions`, and
  `calendar`.
- **Plugin fragment format:** Wrap content in a root `<div>` (with `id`
  defaulting to the folder name when omitted). Use `{plugin_dir}` inside the
  fragment to reference scripts bundled in the same folder:

```html
<div id="otd" height="auto" tint="0%" token="text" refresh="3600">
  <br />
  <p>{plugin:{plugin_dir}/otd.sh}</p>
  <br />
</div>
```

- **Supported `<div>` attributes:** `id`, `height`, `min-height`, `max-height`,
  `expanded-max-height`, `flex`, `border`, `padding` (invalid values on the
  fragment `<div>` silently default to `0`), `align`, `overflow` (`wrap` by
  default; `truncate`/`nowrap` or `marquee` to opt out), `font` /
  `unicode-font` (Unicode font style fallback for `<p>` and loose text),
  `data-if`, `token` / `color-token`, `tint` / `tint-opacity`, `tint-color`,
  `tint-borders`, `data-<name>` plugin variables (delivered via POSIX-quoted
  `{var:<name>}` and `BASHMENU_PLUGIN_<UPPER_SNAKE>` env vars, excluding
  `data-if` and `data-<name>-valid`), optional sibling
  `data-<name>-valid="..."` constraint metadata (hidden from the `themeedit`
  sidebar, `(N)` badge count, and runtime env), and `refresh` (cache lifetime
  in seconds, default `300`; `0` refreshes on every tick).
- **Supported inner tags:** `<br />` (blank row outside `<p>`, newline inside
  `<p>`), `<hr />` (`char`, `length`), `<p>...</p>` (with optional `token` /
  `color-token`, `align`, `overflow`, and `font` / `unicode-font`), inline
  `<font face|name|font="<name>">...</font>`, plain text, and
  `{plugin:<script>}` placeholders. Both `<p>` and loose plugin text wrap by
  default.
- **Overrides & `<tbody>` collapsing:** `<object type="plugin" ... />` (and an
  enclosing single-plugin `<tbody>`) accepts `border`, `padding` (invalid
  values raise a parse error), `height` / `flex`,
  `min-height`, `max-height`, `expanded-max-height`, `align`, `overflow`,
  `data-if`, `token` / `color-token`, `tint` / `tint-opacity`, and `tint-color`
  overrides. When a `<tbody>` wraps a single direct `<object type="plugin" />`,
  it collapses into that plugin section; if it wraps multiple
  `<object type="plugin" />` tags or `<tr>` rows, `<tbody>`'s `border`,
  `padding`, and `tint` stay on the outer wrapper instead.
- **Attribute precedence (highest to lowest):**
  1. Theme `widget-plugins.<id>` (`bashmenu.themes`)
  2. Explicit attributes on `<object type="plugin" ... />`
  3. Explicit attributes on an enclosing single-plugin `<tbody>`
  4. Plugin fragment `<div>` defaults (for example, `otd/otd.html`)
- **`themeedit` integration:** Merged layout/style attributes from the `<div>`,
  a collapsed `<tbody>`, and `<object type="plugin" />` (excluding `id`,
  `type`, `name`, `src`, `data`, `width`, and `data-*-valid`) appear in
  `themeedit` under `Widgets:` -> `<plugin-id>`. See
  [plugins-and-scripts.md](plugins-and-scripts.md#plugin-variables) for
  `data-*` and `data-*-valid` constraint rules.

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
  their font row height (`1` row for `system`, `3` rows for `mini`/`thin`, `4`
  rows for `led`/`led-bold`/`block`/`compact`, `7` rows for `tall`, plus `+1`
  row for `clock` `date="true"`).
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

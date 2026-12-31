# BashMenu Layout Widgets & Plugins Reference

<a id="index"></a>
## Index

- [← Documentation Index](index.md)
- [1. Overview](#overview)
- [2. Big-Font Engine (9 Multi-Row + 27 Unicode) & Responsive Fallback](#big-font-engine)
- [3. `<object type="clock" />`](#clock-object)
- [4. `<object type="banner" />`](#banner-object)
- [5. `<object type="spinner" />`](#spinner-object)
- [6. `<object type="plugin" />` Plugin Bundles](#plugin-objects)
- [7. Plugin Variables (`data-*` & `data-*-valid`)](#plugin-variables)
- [8. Bundled Plugins (`defaults/plugins/`, 16 total)](#bundled-plugins)
- [9. `<widget id="..." />` Mount Points](#widget-element)
- [Related Documentation](#related)

---

<a id="overview"></a>
## 1. Overview

This reference covers every reusable widget element embedded inside BashMenu
HTML layout templates (`layouts/*.html`):

- **`<object type="clock" />`** — Live big-digit clock with timezone, DST,
  label, and click-to-open `{clock}` modal support.
- **`<object type="banner" />`** — Enlarged static or dynamic title banner
  (`{menu.*}`, `{locale.<key>}`, and safe placeholders).
- **`<object type="spinner" />`** — Animated monochrome loading spinner with
  optional label (zero idle CPU when inactive).
- **`<object type="plugin" />`** — Self-contained asynchronous plugin folder
  bundles with `data-*` variables and per-theme `widget-plugins` overrides.
- **`<widget id="..." />`** — Native interactive widget mount point.

For the 60 specialized modal `<object type="..." />` slots across all 15 modal
layout families, see [HTML Layouts Reference — Modal Slots](layouts.md#modal-objects).

---

<a id="big-font-engine"></a>
## 2. Big-Font Engine (9 Multi-Row + 27 Unicode) & Responsive Fallback

Both `<object type="clock" />` and `<object type="banner" />` (and the
interactive `{clock}` modal) share a zero-dependency ANSI/Unicode block-glyph
font engine supporting **9 multi-row/plain styles** plus all **27 single-row
Unicode font styles** (`1` row tall; see
[macros.md — Unicode Font Styles](macros.md#unicode-fonts), degrading cleanly
to plain text on bare Linux TTYs without `/dev/fb0` TTF active):

| Style (`font` / `style`) | Aliases | Height | Appearance |
| :--- | :--- | :--- | :--- |
| `system` | `plain`, `normal`, `tiny`, `1row` | 1 row | Plain 1-row terminal text with colon-blink support. |
| `mini` | `small`, `3row`, `half-mini` | 3 rows | Compact 3-row half-block glyphs (bare-TTY safe). |
| `thin` | `line`, `wire` | 3 rows | Cap-aligned 3-row box-drawing line-art glyphs. |
| `retro` | `large-type`, `large_type`, `largetype`, `hp` | 3 rows | Unicode 16.0 Legacy Computing Large Type Pieces (`U+1CE1A–U+1CE50`, HP terminal style; degrades to `thin` on bare TTY without TTF). |
| `led` | `7seg`, `digital` | 4 rows | Crisp thin 7-segment LED (`▌▐▀▄ `, bare-TTY safe). |
| `led-bold` | `led_bold`, `ledbold` | 4 rows | Chunky gapped 7-segment LED (`█▀▄ `, bare-TTY safe). |
| `block` | `half`, `half-block` | 4 rows | Bold retro half-block glyphs (bare-TTY safe). |
| `compact` | `quad`, `quadrant` | 4 rows | Half-width 2×2 quadrant-block glyphs. |
| `tall` | `banner`, `big` | 7 rows | Solid full-block banner glyphs (bare-TTY safe). |
| *(27 Unicode styles)* | see [macros.md](macros.md#unicode-fonts) | 1 row | Single-row Unicode transform (`double`, `wide`, `serif-bold`, `sup`, `sub`, `circled`, `bubble-dark`/`circled-dark`, `flip`, `braille`, `outlined`, `segmented`, etc.; plain text on bare TTY without TTF). |

In `{clock}` (`b` forward / `B` backward) and `themeedit`
(`Widgets: -> <clock-id> -> Font`), cycling steps through a curated **20-font
clock cycle**: the 9 built-in styles above plus 11 digit-capable Unicode styles
(`double`, `wide`, `serif-bold`, `sup`, `sub`, `circled`, `bubble-dark` (alias
`circled-dark`), `flip`, `braille`, `outlined`, `segmented`). Note that on
`<object type="clock|banner">`, `font="7seg"` still maps to 4-row `led` (use
`font="segmented"` or `lcd` for single-row Unicode 7-segment digits). In `sup`
and `sub` clocks, time separators render as inline-sized `˙` (`U+02D9`) or `.`
instead of oversized `:`, and `sup` date lines omit commas so baseline commas do
not hang beneath raised letters.

### Natural `height="auto"` Sizing

When a `<tbody>` (or nested child section) uses `height="auto"` around a big
widget, the solver reserves the font's natural height (`1` for `system` and
Unicode styles; `3` for `mini`, `thin`, and `retro`; `4` for `led`, `led-bold`,
`block`, and `compact`; `7` for `tall`). For `<object type="clock" />`:

- `date="true"` adds **`+1` row** (e.g., `2` for `system`, `4` for
  `mini`/`thin`, `5` for `led`).
- `label-pos="top"` or `"bottom"` with a visible label adds **`+1` row**
  (so `date="true"` **plus** `label-pos="top"` or `"bottom"` adds **`+2` rows**).
- `label-pos="inline"` adds **`+1` row** only when `date="false"` and a label
  or timezone readout is visible.

### Responsive Fallback

When the solved area is smaller than the requested font, rendering scales down
automatically without clipping:

1. If height is `3` rows and the requested font is taller than `3`, it steps
   down to `mini`.
2. If `tall` is selected and height is under `7` rows, it steps down to
   `block`.
3. If the rendered text is wider than the available columns and height is at
   least `4`, it tries `compact`.
4. If it still does not fit or height is under `3` rows, it falls back to
   plain single-line text.

---

<a id="clock-object"></a>
## 3. `<object type="clock" />`

Embeds a live clock inside a `<td>` (or directly in `<body>`). Clicking a live
`<object type="clock" />` widget opens the built-in `{clock}` modal.

```html
<object type="clock" id="ny" format="24h" seconds="true" font="thin"
        date="true" timezone="America/New_York" show-timezone="auto"
        label-pos="inline" align="center" token="accent" />
```

### Supported Attributes

| Attribute | Values | Default | Description |
| :--- | :--- | :--- | :--- |
| `id` | string | `clock` | Unique ID (`clock`, `clock_2`, … when omitted) for `widget-clocks.<id>` overrides. |
| `font` / `style` | 9 big-font + 27 Unicode names | `led` | Clock font style (`system` and Unicode styles render 1-row text; `{clock}` `b`/`B` cycles 20 curated clock fonts). |
| `format` | `12h`, `24h` | `24h` | 12-hour or 24-hour clock format. |
| `seconds` | `true`, `false` (`1`/`0`, `yes`/`no`) | `true` | Include `:SS` seconds in output. |
| `blink` | `true`, `false` (`1`/`0`, `yes`/`no`) | `true` | Jitter-free blinking `:` separators. |
| `date` | `true`, `false` (`1`/`0`, `yes`/`no`) | `false` | Show date line below clock digits. |
| `date-font` | `plain` or 27 Unicode font names | `plain` | Independent single-row font for the date line (`plain`, `system`, `normal`, `default`, or `none` for plain text, or any of the 27 Unicode font names/aliases; degrades to plain text on bare TTYs without `/dev/fb0` TTF or when wider than the cell; `sup` omits commas). |
| `timezone` | `local`/`auto`, UTC offset, IANA zone | `local` | Fixed offset (`UTC`, `GMT`, `Z`, `UTC-5`, `+05:30`, `-0500`, max `±14:00`) or IANA zone (`America/New_York`, recommended for DST transitions). |
| `label` | string | none | Optional custom label (e.g., `Eastern` or `Tokyo HQ`). |
| `show-timezone` | `auto`, `true`, `false` (`1`/`0`, `yes`/`no`) | `auto` | `auto` shows DST-aware `(UTC±H[:MM])` and derived IANA place name when non-local `timezone` is set (and `date`, `label`, or non-inline `label-pos` is active). `true` always shows timezone info (including `local`); `false` hides it. |
| `label-pos` | `inline`, `top` (`above`), `bottom` (`below`), `left`, `right`, `start`, `end` | `inline` | Label placement relative to digits. `inline` combines with the date line (narrow fallback: full date + label → short date + label → label only); `top`/`bottom` add a row; `left`/`right`/`start`/`end` sit beside digits (`start`/`end` mirror in RTL; narrow panes fall back to `inline`). |
| `align` | `left`, `center`, `right`, `start`, `end` | `start` | Horizontal alignment inside the cell (`middle` aliases `center`; `style="text-align: ..."` supported; inherits enclosing `<td>`/`<tr>`/`<tbody>` `align` when omitted). |
| `valign` | `top`, `middle`, `bottom` | `middle` | Vertical alignment inside the cell (`center` aliases `middle`; `style="vertical-align: ..."` supported; inherits enclosing `<td>`/`<tr>`/`<tbody>` `valign` when omitted). |
| `token` / `color-token` | theme token name | `accent` | Theme color token used for clock digits (`color-token` aliases `token`). |
| Layout attributes | `width`, `height`, `flex`, `max-width`, `min-height`, `border`, `padding`, `data-if`, `tint`, `tint-opacity`, `tint-color` | — | Behave identically to generic `<object>` / `<td>` attributes (see [layouts.md](layouts.md#valid-attributes)). |

### Per-Theme Overrides (`widget-clocks.<id>`)

Per-theme `widget-clocks.<id>` entries in `bashmenu.themes` override matching
HTML `<object type="clock" />` attributes (and resize `#clock` automatically in
both 1D and 2D layout solving), editable in `themeedit` under
`Widgets: -> <clock-id>`. Precedence: `widget-clocks.<id>` > HTML attribute >
built-in default. See [schema.md — `widget-clocks`](schema.md#bashmenu-themes).

---

<a id="banner-object"></a>
## 4. `<object type="banner" />`

Embeds an enlarged text banner inside a `<td>` (or directly in `<body>`).
Default font is `block` and default color token is `accent`.

```html
<object type="banner" text="{menu.title}" font="led" align="left" token="title" />
```

### Supported Attributes

| Attribute | Values | Default | Description |
| :--- | :--- | :--- | :--- |
| `text` / `data` | string | `""` | Text to render (expands `{locale.<key>}`, `{menu.*}`, and safe placeholders; `{command:...}`/`{cmd:...}` are blocked). Render fallback order: `text` → `data` → inner `<td>` text. |
| `font` / `style` | 9 big-font + 27 Unicode names | `block` | Banner font style. |
| `align` | `left`, `center`, `right`, `start`, `end` | `start` | Horizontal alignment inside the cell (`middle` aliases `center`; `style="text-align: ..."` supported; inherits enclosing `<td>`/`<tr>`/`<tbody>` `align` when omitted). |
| `valign` | `top`, `middle`, `bottom` | `middle` | Vertical alignment inside the cell (`center` aliases `middle`; `style="vertical-align: ..."` supported; inherits enclosing `<td>`/`<tr>`/`<tbody>` `valign` when omitted). |
| `token` / `color-token` | theme token name | `accent` | Theme color token used for banner glyphs. |
| Layout attributes | `width`, `height`, `flex`, `max-width`, `min-height`, `border`, `padding`, `data-if`, `tint`, `tint-opacity`, `tint-color` | — | Behave identically to generic `<object>` / `<td>` attributes (see [layouts.md](layouts.md#valid-attributes)). |

> **Note on `width="auto"`:** When computing natural column width,
> `natural_cell_content_width_with_styles()` reads only the `text` attribute
> (defaulting to `"BASHMENU"` if omitted) rather than `data` or inner `<td>`
> text. Set `text="..."` explicitly when placing a banner in a `width="auto"`
> column.

See [layouts.md — Dynamic `{menu.*}` Placeholders](layouts.md#layout-placeholders)
for the full list of `{menu.*}` metadata tokens.

---

<a id="spinner-object"></a>
## 5. `<object type="spinner" />`

Embeds a monochrome animated loading spinner inside a `<td>` (or directly in
`<body>`). The event loop ticks at the spinner frame interval only while a
spinner is actively visible or running, keeping idle CPU at 0% otherwise.

```html
<object type="spinner" style="arc" label="Syncing..."
        align="center" token="accent" />
```

### Supported Attributes

| Attribute | Values | Default | Description |
| :--- | :--- | :--- | :--- |
| `style` | 9 spinner style names | active config/theme (`braille`) | Monochrome style (`braille`, `dots`, `arc`, `quarter`, `bounce`, `blocks`, `clock`, `moon`, `ascii`). Omitted or invalid values inherit `theme.spinner_style` > `settings.spinner_style` > `braille`. Non-ASCII styles fall back to `ascii` on bare Linux TTYs without `/dev/fb0` TTF. |
| `label` | string | `""` | Optional text printed after the spinner frame (separated by one space). Fallback order: `label` → `text` → `data` → inner `<td>` text. Expands `{locale.<key>}`, `{menu.*}`, and safe placeholders (`{command:...}` / `{cmd:...}` blocked). |
| `align` | `left`, `center`, `right`, `start`, `end` | `start` | Horizontal alignment inside the cell (`middle` aliases `center`; `style="text-align: ..."` supported; inherits enclosing `<td>`/`<tr>`/`<tbody>` `align` when omitted). |
| `valign` | `top`, `middle`, `bottom` | `middle` | Vertical alignment inside the cell (`center` aliases `middle`; `style="vertical-align: ..."` supported; inherits enclosing `<td>`/`<tr>`/`<tbody>` `valign` when omitted). |
| `token` / `color-token` | theme token name | `accent` | Theme color token used for the spinner and label (`color-token` aliases `token`). |
| Layout attributes | `id`, `width`, `height`, `flex`, `max-width`, `min-height`, `border`, `padding`, `data-if`, `tint`, `tint-opacity`, `tint-color` | — | Behave identically to generic `<object>` / `<td>` attributes (see [layouts.md](layouts.md#valid-attributes)). |

> **Sizing & attribute notes:** `<object type="spinner" />` reads `style`
> (not `font`). With `width="auto"`, the solver reserves the style's maximum
> frame width plus the space and resolved `label` width; `height="auto"`
> resolves to `1` row (plus border and padding overhead).

See [bashmenu.md — Standalone Loading Spinner](bashmenu.md#spinner) for the
full 9-style frame and interval table.

---

<a id="plugin-objects"></a>
## 6. `<object type="plugin" />` Plugin Bundles

Menu layouts embed self-contained asynchronous plugin folder bundles directly
inside `<tbody>` (without `<tr><td>`), inside `<tr><td>`, or directly in
`<body>`:

```html
<tbody id="plugins" border="theme">
  <object type="plugin" name="otd" />
</tbody>
```

### `<object type="plugin" />` Attributes

| Attribute | Values | Default | Description |
| :--- | :--- | :--- | :--- |
| `name` / `src` / `data` | folder name | required | Single plugin folder name under `plugins/` (paths containing `/`, `\`, `..`, `{`, or `}` are rejected; missing bundles are skipped silently). |
| `refresh` | integer seconds | fragment default (`300`) | Overrides cache lifetime in seconds (`0` refreshes every tick; `F5` forces immediate refresh). |
| `data-<name>` | scalar string | fragment default | Overrides a plugin variable declared on the fragment's root `<div>` (see [Plugin Variables](#plugin-variables)). |
| Layout overrides | `height`, `flex`, `min-height`, `max-height`, `expanded-max-height`, `border`, `padding`, `align`, `valign`, `overflow`, `data-if`, `token`, `color-token`, `tint`, `tint-opacity`, `tint-color` | fragment default | Overrides matching `<div>` attributes. Invalid `border` or `padding` values on `<object type="plugin" />` fail layout validation (`ymlcheck -H`). |

> **Font attribute note:** `font` / `unicode-font` is supported on the plugin
> fragment's root `<div>` and inner `<p>` tags (plus inline
> `<font face="...">`), **not** as an override on `<object type="plugin" />`
> or an enclosing `<tbody>`.

### Bundle Resolution & Asynchronous Execution

- **Search order:** `{config_dir}/plugins/<name>/` first, then
  `defaults/plugins/<name>/`. Inside each folder, BashMenu loads `<name>.html`
  and falls back to `index.html` (no legacy flat `plugins/<name>.html`
  fallback).
- **Non-blocking workers:** `{plugin:<script>}` placeholders run in detached
  background threads with a 5-second timeout and thread-safe in-memory caching.
  Slow scripts or network calls never block keyboard navigation.
- **Automatic loading & refresh spinners:** When an uncached plugin is running
  in the background, it displays `[dim]<spinner> Loading...[/dim]` using the
  active `spinner_style`. While refreshing cached plugins (`F5` or periodic),
  cached output stays visible and an animated `<spinner>` frame prefixes
  `settings.status_gutter` (when configured).
- **Menu priority:** Menu items always keep vertical priority; plugin sections
  size via `height="auto"`, `min-height`, and `max-height`.

### Plugin Fragment Format (`plugins/<name>/<name>.html`)

Wrap fragment content in a root `<div>` (with `id` defaulting to the folder
name) and use `{plugin_dir}` to reference scripts in the same bundle folder:

```html
<div id="otd" height="auto" tint="0%" token="text" refresh="3600">
  <br />
  <p>{plugin:{plugin_dir}/otd.sh}</p>
  <br />
</div>
```

- **Supported `<div>` attributes:** `id`, `height`, `min-height`, `max-height`,
  `expanded-max-height`, `flex`, `border`, `padding` (invalid values on the
  fragment `<div>` silently default to `0`), `align`, `valign`, `overflow`
  (`wrap` by default; `truncate`/`nowrap` or `marquee` to opt out), `font` /
  `unicode-font`, `data-if`, `token` / `color-token`, `tint` / `tint-opacity`,
  `tint-color`, `tint-borders`, `data-<name>`, `data-<name>-valid`, and
  `refresh` (default `300`).
- **Supported inner tags:** `<br />` (blank row outside `<p>`, newline inside
  `<p>`), `<hr />` (`char`, `length`), `<p>...</p>` (optional `token` /
  `color-token`, `align`, `valign`, `overflow`, and `font` / `unicode-font`),
  inline `<font face|name|font="<name>">...</font>`, plain text, and
  `{plugin:<script>}` placeholders. Both `<p>` and loose text wrap by default.
- **`<tbody>` collapsing & precedence:** When a `<tbody>` wraps a single direct
  `<object type="plugin" />`, it collapses into that plugin section; if it
  wraps multiple `<object type="plugin" />` tags or `<tr>` rows, `<tbody>`'s
  `border`, `padding`, and `tint` stay on the outer wrapper. Attribute
  precedence (highest to lowest):
  1. Theme `widget-plugins.<id>` (`bashmenu.themes`)
  2. Explicit attributes on `<object type="plugin" ... />`
  3. Explicit attributes on an enclosing single-plugin `<tbody>`
  4. Plugin fragment `<div>` defaults
- **Alignment inheritance (`align` & `valign`):** Theme
  `widget-plugins.<id>.align` overrides every child line inside the plugin
  (including explicit `<p align="...">`). Without a theme override, HTML
  section-level `align` and `valign` (from `<object type="plugin" ... />`,
  enclosing `<tbody>`, or fragment `<div>`) apply only to direct child cells
  left unset, so explicit child `align` / `valign` values remain intact.
  (`valign` is HTML-only; there is no `widget-plugins.<id>.valign` theme key.)
- **`themeedit` integration:** Merged attributes (excluding `id`, `type`,
  `name`, `src`, `data`, `width`, and `data-*-valid`) appear in `themeedit`
  under `Widgets: -> <plugin-id>`.

---

<a id="plugin-variables"></a>
## 7. Plugin Variables (`data-*` & `data-*-valid`)

Declare configurable plugin parameters as HTML5 `data-<name>="..."` attributes
on the fragment's root `<div>` (excluding `data-if` and `data-<name>-valid`):

```html
<div id="top-procs" height="auto" token="text" refresh="10"
     data-limit="4" data-limit-valid="1..20"
     data-sort="cpu" data-sort-valid="cpu,mem">
  <p>{plugin:{plugin_dir}/top-procs.sh --limit {var:limit} --sort {var:sort}}</p>
</div>
```

- **Resolution precedence:** `widget-plugins.<id>` (theme) >
  `<object type="plugin" ... />` (layout) > fragment `<div>` default. Changing
  a value invalidates the plugin cache immediately.
- **How values reach scripts:**
  1. `{var:<name>}` inside `{plugin:...}` (POSIX single-quote escaped; `''` if
     unset).
  2. `BASHMENU_PLUGIN_<UPPER_SNAKE>` environment variables (lowercase name
     without `data-`, hyphens converted to `_`, uppercased).
- **Optional `data-<name>-valid` constraints:** Hidden from the `themeedit`
  sidebar, `(N)` badge count, and runtime environment:
  - **Choice list (`"cpu,mem"` or `"cpu:CPU %,mem:Memory %"`):** Opens
    `RadioModal` on `Enter` with inline `[-]` / `[+]` cycling.
  - **Integer range (`"1..20"`, `"0..100:5"`, `"-10..10:2"`):** Inline `[-]` /
    `[+]` stepping plus range-validated `InputModal` (default step `1`).
  - **Float range (`"0.0..1.0"`, `"0.0..1.0:0.25"`):** Inline `[-]` / `[+]`
    stepping plus range-validated `InputModal` (step inferred from decimals).

---

<a id="bundled-plugins"></a>
## 8. Bundled Plugins (`defaults/plugins/`, 16 total)

Each bundle lives in `defaults/plugins/<name>/` with `<name>.html` and
`<name>.sh`:

| Bundle | Refresh | Config / `data-*` Attributes & Notes |
| :--- | :--- | :--- |
| `otd` | `3600`s | Random "On This Day" historical event from `today.zenquotes.io`. |
| `vitals` | `5`s | Cross-platform CPU sparkline, RAM, disk, and Linux temp (units precedence: CLI flag > `BASHMENU_UNITS` > `user.units` > locale `US`/`LR`/`MM` → `imperial` > `metric`). |
| `weather` | `1800`s | Open-Meteo current conditions and daily high/low (`lat,lon` → ZIP/postal → IP fallback; unified `user.units` / locale precedence). |
| `memory` | `5`s | Zero-dep RAM, page cache, and swap bars (8-cell green/yellow/red RAM & Swap + cyan Cache; Linux `/proc/meminfo`, macOS `sysctl`/`vm_stat`, `free -m` fallback). |
| `gpu` | `5`s | Zero-required-dep GPU utilization, VRAM, and temp monitor (NVIDIA `nvidia-smi`, AMD/Intel `/sys/class/drm` with optional `lspci`, macOS `ioreg`, headless fallback; unified `user.units` precedence). |
| `man-roulette` | `3600`s | Random CLI/manpage tip from `apropos`, `whatis` on `$PATH`, or built-in bank. |
| `sys-info` | `3600`s | Zero-dep OS/distro, kernel + arch, shell, editor (`$VISUAL`/`$EDITOR`), and `$TERM` summary. |
| `git-pulse` | `60`s | Scans repos for dirty/ahead/behind status (`data-dirs="~/github"`, `data-max="6"`, `data-max-valid="1..20"`). |
| `watchdog` | `15`s | Local TCP port and systemd/process health pills (`data-targets="ssh:22,docker:svc,tailscaled:svc"` as `label:spec`, where `spec` is `<port> \| svc \| svc:<unit_or_proc>`). |
| `peers` | `30`s | Active SSH sessions, Tailscale peers (`tailscale status --self=false` + `awk`, no `jq`), and LAN hosts (`data-hosts=""`, `data-max-ts="6"`, `data-max-ts-valid="1..20"`). |
| `storage` | `60`s | Zero-dep `df -P -h` mounted filesystem usage bars (`data-limit="5"`, `data-limit-valid="1..20"`). |
| `top-procs` | `10`s | Zero-dep top CPU/memory processes (`--sort cpu\|mem`; `memory`/`ram`/`rss` sorts by exact integer RSS KiB; dimmed header, zero-padded `%05.1f%%`/`%04.1f%%`, fixed-width `K`/`M`/`G`/`T` RSS; `data-limit="4"`, `data-limit-valid="1..20"`, `data-sort="cpu"`, `data-sort-valid="cpu,mem"`). |
| `notes-digest` | `30`s | Pure POSIX `awk` note-title digest scanning folder-based `notebooks/Notes/*.md` recursively (`data-note=""`, `data-limit="4"`, `data-limit-valid="1..20"`, `data-sort="alpha"`, `data-sort-valid="alpha,created,modified"`, `data-file=""`; CLI flags `--file`, `--note`, `--limit`, `--sort`; env fallbacks `BASHMENU_PLUGIN_*` / `BASHMENU_NOTES_DIGEST_*`). Honors `BASHMENU_REPO_DIR`, `BASHMENU_LOCAL_DIR`, and `XDG_CONFIG_HOME` when `--file` is unset; recurses into subfolders while skipping dotfiles, reserved `attachments/` folders, directory symlinks, and tombstoned notes (`deleted_at`); falls back to first `# Heading` or filename stem when `title:` is missing; and skips fenced code blocks. Empty `--note` (default) lists note titles up to `limit` with `+<N> more`, pinning titles starting with `#` to the top with `★` (leading `#` and spaces stripped; `#` elsewhere stays unpinned). Both pinned and unpinned groups sort by `alpha` (case-insensitive ASCII `Aa–Zz`, `0–9`, symbols) or newest-first by UTC ISO-8601 `created`/`modified` frontmatter timestamps written automatically by `notebook.rs` (`alpha` fallback for untimestamped notes). Set explicit `--note NAME` / `data-note="NAME"` for single-note `- [ ]`/`- [x]` and `* [ ]`/`* [x]` checklist digest mode. |
| `sys-alerts` | `30`s | Zero-dep uptime, load averages, and recent `journalctl -p warning` alerts (`data-limit="3"`, `data-limit-valid="1..15"`). |
| `gh-actions` | `30`s | GitHub Actions workflow monitor via single `gh run list --limit 100 --json ... --jq ...` call (`# DEPENDENCIES: gh`, Bash 3.2-compatible; `data-repo=""`, `data-workflows="all"`, `data-limit="6"`, `data-limit-valid="1..20"`, `data-title=""`). |
| `calendar` | `3600`s | Monthly calendar grid with today (or target `--date`) highlighted and dimmed previous/next-month dates (`data-start="sun"`, `data-start-valid="sun,mon"`, `data-weeks="false"`, `data-weeks-valid="true,false"`, `data-offset="0"`, `data-date=""`, `data-date-format="us"`, `data-date-format-valid="us,eu,iso"`; CLI flags `--start`, `--weeks`, `--offset <±N>`, `--date <DATE>`, `--date-format us\|eu\|iso`; env fallbacks `BASHMENU_PLUGIN_START`, `BASHMENU_PLUGIN_WEEKS`, `BASHMENU_PLUGIN_OFFSET`, `BASHMENU_PLUGIN_DATE`, `BASHMENU_PLUGIN_DATE_FORMAT`). `--offset` shifts the displayed month by `+N`/`-N` months (clamped `±1200`). `--date` accepts US (`MM-DD-YYYY`, `MM/DD/YYYY`), EU/UK (`DD-MM-YYYY`, `DD/MM/YYYY`), and ISO (`YYYY-MM-DD`, `YYYY/MM/DD`) dates (aliases `uk`/`dmy` → `eu`, `ymd` → `iso`; years `2..=9998` after offset; invalid dates print `Invalid date: ...`; when both `--date` and a non-zero `--offset` are set, today is highlighted instead of the anchor date). Zero `cal`/`ncal` dependency (`# DEPENDENCIES: date`, optional `python3` or portable `date` + `awk` fallback with ISO-8601 week numbers). Month title is centered and padded to grid width (`20` cols, or `24` with `data-weeks="true"`) so centered and right-aligned calendars render symmetrically. |

---

<a id="widget-element"></a>
## 9. `<widget id="..." />` Mount Points

Standalone `<widget id="..." />` elements mark a native interactive widget
mount point (an alternative to `<tbody id="menu">` when validating menu
layouts).

| Attribute | Values | Description |
| :--- | :--- | :--- |
| `id` | string | **Required.** Non-empty widget mount identifier (e.g., `"editor"`, `"color_grid"`). |
| Layout attributes | `height`, `flex`, `min-height`, `max-height`, `expanded-max-height`, `border`, `padding`, `align`, `valign`, `data-if`, `token`, `tint`, `tint-opacity`, `tint-color` | Behave identically to `<tbody>` (see [layouts.md](layouts.md#valid-attributes)). |

---

<a id="related"></a>
## Related Documentation

- [layouts.md — HTML Layouts Reference](layouts.md) (grid structure, 22 layout
  families, and [all 60 modal `<object>` slots](layouts.md#modal-objects))
- [plugins-and-scripts.md — Scripts, Templates & Execution Modes](plugins-and-scripts.md)
  (creating custom plugin scripts, `# DEPENDENCIES:`, and non-destructive sync)
- [schema.md — `bashmenu.themes` (`widget-clocks` & `widget-plugins`)](schema.md#bashmenu-themes)
- [themeedit.md — `Widgets:` Controls](themeedit.md#pickers)
- [macros.md — Macros, Placeholders & Formatting](macros.md)

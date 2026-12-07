# BashMenu File Format and Schema Specification

<a id="index"></a>
## Index

- [← Documentation Index](index.md)
- [1. `bashmenu.yml` (Application Settings)](#bashmenu-yml)
- [2. `bashmenu.mnu` (Menu Hierarchy)](#bashmenu-mnu)
- [3. `bashmenu.themes` (Themes and Palettes)](#bashmenu-themes)
- [4. `shortcuts.yml` (Keyboard Shortcuts)](#shortcuts-yml)
- [5. `notes.yml` (Notebooks)](#notes-yml)
- [6. `cheat.yml` (Cheatsheet Directory)](#cheat-yml)
- [7. Menu Layout HTML Files (`layouts/*.html`)](#menu-layout-html)
- [8. Interactive Markdown/HTML (`[IMH]`) Documents](#imh-schema)

---

<a id="bashmenu-yml"></a>
## 1. `bashmenu.yml` (Application Settings)

Top-level YAML keys:

| Key | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `version` | string | `"0.0.1"` | Configuration schema version. |
| `theme` | string | `"dracula"` | Active theme name, `[ default ]`, or `[ random ]`. |
| `user` | map | `{}` | Custom key/value pairs exposed via `{user.<key>}`. |
| `settings` | map | `{}` | Global application settings (see below). |

### `settings` Keys

| Key | Type | Default / Allowed | Description |
| :--- | :--- | :--- | :--- |
| `cache_dir` | string | — | Directory for cache files. |
| `check_for_updates` | bool | — | Check for upstream updates on launch. |
| `templates_dir` | string | — | Directory for shell templates. |
| `scripts_dir` | string | — | Directory for extension scripts. |
| `ping_target` | string | — | Default host or IP for ping checks. |
| `toast_timeout` | float | — | Default toast duration in seconds. |
| `help_gutter_delay` | float | `4.0` | Hover delay (seconds) to expand gutter. |
| `tab_to_spaces` | bool | — | Convert tabs to spaces in `bashedit`. |
| `tabstop` | uint | — | Tab width in spaces. |
| `display_indicators` | bool / `"theme"` | `"theme"` | Show selection indicators (`true`, `false`, or `"theme"` to inherit). |
| `display_icons` | bool / `"theme"` | `"theme"` | Show menu item icons (`true`, `false`, or `"theme"` to inherit). |
| `display_shortcuts` | bool / `"theme"` | `"theme"` | Show item hotkeys (`true`, `false`, or `"theme"` to inherit). |
| `display_dividers` | bool / `"theme"` | `"theme"` | Show user menu dividers (`{divider}` items in `#menu`; `true`, `false`, or `"theme"` to inherit). |
| `layout` | string | Inherit | HTML layout in `layouts/` (overrides `theme.layout`; unset inherits `theme.layout`, then `menu.html`). |
| `note_layout` | string | Inherit | HTML note layout in `layouts/` (overrides `theme.note_layout`; unset inherits `theme.note_layout`, then `note-layout.html`). |
| `use_nerd_fonts` | bool | — | Enable Nerd Font and Emoji glyph tiers. |
| `nerd_font_width` | string | — | Width mode (`"auto"`, `"fixed"`). |
| `status_gutter` | string | — | Template string for bottom status gutter. |
| `inactivity_timeout` | map | — | `{ milliseconds: <u64>, command: <str> }`. |
| `refresh_interval` | number/str | — | Periodic refresh interval in seconds. |
| `pager_editor` | string | — | Preferred editor (e.g., `vim`, `nano`). |
| `plugins` | map | — | Plugin layout and plugin definitions. |
| `background` | str / map | — | Wallpaper path or `WallpaperConfig` map. |
| `transition` | string | — | `"instant"`, `"fade"`, `"curtain"`, `"none"`. |
| `transition_speed` | string | — | `"fast"`, `"normal"`, `"slow"`, or ms. |
| `modal_animation` | string | — | `"zoom"` or `"none"`. |
| `modal_animation_speed` | string | — | `"fast"`, `"normal"`, `"slow"`, or ms. |
| `marquee_speed` | string | `"normal"` | `"fast"` (125ms), `"normal"` (250ms), `"slow"` (500ms), or `50..2000` ms. |
| `framebuffer` | string | — | `"auto"`, `"true"`, or `"false"`. |
| `locale` | string | — | Locale code (e.g., `"en_US"`, `"es_ES"`). |
| `max_menu_depth` | int | `16` (min `1`) | Maximum allowed nesting depth for linked external menus and submenus. |

Each `display_*` setting defaults to `"theme"`, inheriting from the active
theme, while `true` or `false` overrides it. `display_dividers` applies only
to user menu divider items in `#menu`; standalone layout `<hr />` dividers and
plugin divider rows in `#plugins` remain visible even when `display_dividers`
is `false`. Pressing `F6` (`{keys_toggle}`) toggles shortcuts for the current
session only without overwriting `bashmenu.yml`.

### `settings.plugins` Keys

- **Layout keys:** `type` (`"list"` or `"table"`), `width` (default
  `"100%"`), `entries` / `columns` (default `2`), `headers` (list of
  strings), `divider` (bool or string).
- **Per-plugin entry keys:** `script` (string), `sleep` (uint seconds,
  default `300`), `pretext` (string), `posttext` (string), `standalone`
  (bool), `span` (`"full"` or column count).

```yaml
version: "0.0.1"
theme: dracula
user:
  postal_code: "10001"
settings:
  use_nerd_fonts: true
  marquee_speed: normal
```

---

<a id="bashmenu-mnu"></a>
## 2. `bashmenu.mnu` (Menu Hierarchy)

Menus use a label-as-key YAML sequence under `items:`:

```yaml
title: Main Menu
items:
  - '{divider}':
  - Applications:
      icon: '{nf:>:f059f:🚀}'
      type: submenu
      submenu:
        title: Applications
        items:
          - System Uptime:
              type: command
              action: uptime
              execution_mode: streaming
              window_percent: 60
```

`.mnu` files also support an optional top-level `icon:` field alongside
`title:` and `items:`. `menuedit` preserves `icon:` on `F7` Export and
restores it on `F6` Import (when wrapped as a subfolder) or when linking via
`type: menu` / `{menu: <path>}`.

### Valid `type` Values

`command` (default), `script`, `submenu`, `menu`, `editor`, `config`, `toggle`,
`radio`, `config_radio`, `confirm`, `message`, `popup`, `info`, `imarkdown`,
`imh`, `ihtml`, `python`, `inject_block`, `theme_selector`, `layout_picker`,
`note_layout_picker`, `notebook`, `toast`, `{divider}`, `builtin`, `back`,
`exit`, `action`.

- **`menu`:** Links an external `.mnu` file (via `file`, `action`, or
  `command`) as a live submenu loaded lazily on open and rendered verbatim
  without auto-injected navigation items.
- **`note_layout_picker`:** Opens the shared HTML note layout picker modal to
  choose `settings.note_layout` (or `"[ default ] (inherit)"`).
- **`builtin`:** Executes a built-in BashMenu action macro specified in
  `action` (for example, `{help}`, `{theme_picker}`, `{layout_picker}`,
  `{note_layout_picker}`, or `{env}`).

### Common Item Properties

| Key | Type | Description |
| :--- | :--- | :--- |
| `type` | string | Item action type (default `command`). |
| `icon` | string | Leading glyph in 4-column icon slot. |
| `action` / `command` | string | Shell command or built-in macro. |
| `script` | string | Script path for `type: script`. |
| `file` | string | File path for `editor`, `notebook`, or `menu`. |
| `key` | string | Config key for `config` / `toggle` / `radio`. |
| `prompt` / `message` | string | Prompt or body text for modals. |
| `start_dir` | string | Working directory for execution. |
| `execution_mode` | string | `console`, `streaming`, or `interactive`. |
| `window_percent` | uint | Floating modal size (`20..=100`). |
| `show_command` | bool | Pin `$ <command>` row in floating console. |
| `interactive` | bool | Requires interactive session. |
| `quiet` | bool | Suppress pause prompt in console mode. |
| `alt_buffer` | bool | Run in alternate screen buffer. |
| `tabstop` | uint | Editor tabstop override. |
| `on_yes` / `on_no` | str / map | Confirm dialog outcomes (`ConfirmAction`). |
| `submenu` | map | Nested `{ title, items }` container. |

---

<a id="bashmenu-themes"></a>
## 3. `bashmenu.themes` (Themes and Palettes)

`bashmenu.themes` maps each theme name to a theme object.

### Top-Level Theme Keys

| Key | Type | Description |
| :--- | :--- | :--- |
| `layout` | string | Optional HTML layout in `layouts/` (overridden by `settings.layout`). |
| `note_layout` | string | Optional HTML note layout in `layouts/` (overridden by `settings.note_layout`). |
| `indicator` | string | Selection indicator symbol (e.g., `"> "`). |
| `default_icon` | string | Fallback icon when item has no `icon`. |
| `display_indicators` | bool | Show selection indicators by default (`true` when omitted). |
| `display_icons` | bool | Show menu item icons by default (`true` when omitted). |
| `display_shortcuts` | bool | Show menu hotkeys by default (`true` when omitted). |
| `display_dividers` | bool | Show user menu dividers (`{divider}` items in `#menu`) by default (`true` when omitted). |
| `marquee` | map | `{ char: "•", gap: 5 }`. |
| `divider` | map | `{ char: "─", length: "{window_width}" }`. |
| `toast` | map | `{ style: "bar"|"framed", char: "▌", timeout }`. |
| `window` | map | Border, tee, cap, gutter, and `shadow_char` keys. |
| `background` | str / map | Wallpaper path or `WallpaperConfig` map. |
| `"256"` / `"16"` / `"8"` | map | Color palette tiers for terminal depths. |

Each `display_*` key defaults to `true` when omitted. An element renders only
when both its HTML `layout` slot is present and its effective display flag
is `true`, so omitting a slot in the HTML layout still hides it.
`display_dividers` applies only to user menu divider items in `#menu`;
standalone layout `<hr />` dividers and plugin divider rows in `#plugins`
remain visible even when `display_dividers` is `false`.

### `window` Keys (23 Supported)

`border_horizontal`, `border_vertical`, `border_horizontal_top`,
`border_horizontal_bottom`, `border_vertical_left`,
`border_vertical_right`, `border_top_left`, `border_top_right`,
`border_bottom_left`, `border_bottom_right`, `left_tee`, `right_tee`,
`top_tee`, `bottom_tee`, `title_left_cap`, `title_right_cap`,
`shadow_char`, `gutter_border`, `gutter_separator`, `gutter_left_tee`,
`gutter_right_tee`, `gutter_top_tee`, `gutter_bottom_tee`.

### `background` (`WallpaperConfig`) Keys

| Key | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `enabled` | bool | `true` | Enable wallpaper compositing. |
| `image` | string | — | Image path (supports macros). |
| `opacity` | float | `0.35` | Blend factor (`0.0` to `1.0`). |
| `scaling` | string | `"cover"` | `cover`, `stretch`, `fit`, `center`, `tile`. |
| `clustering` | uint | `0` | Horizontal delta threshold (`0..128`). |
| `quantization` | uint | `1` | Color channel quantization (`>= 1`). |
| `mode` | string | `"halfblock"` | `"halfblock"` or `"quarterblock"`. |

### Color Value Formats by Palette Tier

Every theme can define up to three palette tiers (`"256"`, `"16"`, and `"8"`).
Quote the tier keys so YAML treats them as strings. There is no separate
`"truecolor"` YAML tier key — **TrueColor (24-bit RGB) palettes use the
`"256"` tier** with 6-digit hex colors (`"#RRGGBB"`).

- **`"256"` tier:** Accepts an ANSI-256 index (`0`..`255`), a 6-digit hex
  color (`"#070127"`), or `-1` (inherit). On TrueColor terminals
  (`COLORTERM=truecolor` or `24bit`), those hex values render at full 24-bit
  RGB; on 256-color terminals, BashMenu reads the same `"256"` tier and
  automatically downsamples hex values to the nearest ANSI-256 index.
- **`"16"` tier:** Accepts `0`..`15`, `-1`, or a named constant
  (`COLOR_BLACK`, `COLOR_RED`, `COLOR_GREEN`, `COLOR_YELLOW`, `COLOR_BLUE`,
  `COLOR_MAGENTA`, `COLOR_CYAN`, `COLOR_WHITE`, `COLOR_GREY`/`COLOR_GRAY`,
  `COLOR_BRIGHT_BLACK`..`COLOR_BRIGHT_WHITE`, `COLOR_ORANGE`, `COLOR_PURPLE`,
  `COLOR_PINK`, `COLOR_BROWN`).
- **`"8"` tier:** Accepts `0`..`7`, `-1`, or one of the 8 base constants
  (`COLOR_BLACK` through `COLOR_WHITE`).

### Palette Tokens and Activity Overrides

- **Scalar tokens (single value):** `background`, `highlight_text`,
  `selected_tab_text`, `input_box_text`, `input_box_unfocused_text`.
- **Pair tokens (`[fg, bg]`):** `title`, `text`, `highlight`, `border`,
  `divider`, `accent`, `selection`, `selected_tab`, `unselected_tab`,
  `input_box`, `input_box_unfocused`, `line_numbers`, `whitespace`,
  `shortcut_key`, `key_color`, `help_text`, `plugin`, `gutter`, `footer`,
  `window_close_button`, `scrollbar`, `shadow`, `modal_yes_button`,
  `modal_no_button`, `modal_cancel_button`, `toast_info`, `toast_warning`,
  `toast_error`.
- **Inheritance (`-1`):** A `-1` in a background slot (for example `[255, -1]`)
  keeps the container background transparent. Inside an activity override,
  `-1` or `[-1, -1]` inherits the base theme token.
- **Activity override sub-maps:** Place optional sub-maps inside a palette
  tier for `bashedit`, `modals`, `menuedit`, `toasts`, `themeedit`,
  `shortcutedit`, and `syntax` (`text`, `comment`, `keyword`, `type_name`,
  `function`, `string`, `number`, `constant`, `variable`, `operator`,
  `attribute`, `heading`, `heading_2`, `heading_3`, `emphasis`, `code`,
  `link`, `quote`, `punctuation`).

### Example `bashmenu.themes`

```yaml
my_theme:
  layout: menu
  indicator: "{nf:>:#f0b5b}"
  default_icon: "{nf:>:#f105}"
  marquee:
    char: "•"
    gap: 4
  window:
    border_horizontal: "─"
    border_vertical: "│"
    border_top_left: "┌"
    border_top_right: "┐"
    border_bottom_left: "└"
    border_bottom_right: "┘"
    left_tee: "├"
    right_tee: "┤"
    top_tee: "┬"
    bottom_tee: "┴"
    shadow_char: "░"
  divider:
    char: "─"
    length: "{window_width}"
  toast:
    style: bar
    char: "▌"
    timeout: 2.0
  background:
    enabled: true
    image: "{config_dir}/wallpapers/mountain.png"
    opacity: 0.35
    scaling: cover
    mode: halfblock
  "256":
    background: "#070127"
    title: [51, -1]
    text: [255, -1]
    highlight: [16, 39]
    highlight_text: 16
    border: [61, -1]
    divider: [61, -1]
    accent: [213, -1]
    selection: [16, 103]
    help_text: [249, -1]
    gutter: [117, -1]
    footer: [61, -1]
    scrollbar: [103, 236]
    toast_info: [39, -1]
    toast_warning: [220, -1]
    toast_error: [196, -1]
    bashedit:
      background: -1
      line_numbers: [242, -1]
      whitespace: [238, -1]
    syntax:
      text: [255, -1]
      comment: [244, -1]
      keyword: [213, -1]
      string: [114, -1]
  "16":
    background: COLOR_BLACK
    title: [COLOR_BRIGHT_CYAN, -1]
    text: [COLOR_BRIGHT_WHITE, -1]
    highlight: [COLOR_BLACK, COLOR_CYAN]
    highlight_text: COLOR_BLACK
    border: [COLOR_BLUE, -1]
  "8":
    background: COLOR_BLACK
    title: [COLOR_CYAN, -1]
    text: [COLOR_WHITE, -1]
    highlight: [COLOR_BLACK, COLOR_CYAN]
    highlight_text: COLOR_BLACK
    border: [COLOR_BLUE, -1]
```

---

<a id="shortcuts-yml"></a>
## 4. `shortcuts.yml` (Keyboard Shortcuts)

### Top-Level Keys

| Key | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `leader_key` | string | `"ctrl+space"` | Prefix key for multi-key chords. |
| `leader_timeout_ms` | uint | `1500` | Chord timeout in ms (`0` = wait forever). |
| `show_leader_hint` | bool | `true` | Show which-key popup during leader wait. |
| `shortcuts` | list | `[]` | Ordered list of `ShortcutEntry` items. |

### `ShortcutEntry` Keys

| Key | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `key` | string | required | Direct combo (`F1`, `ctrl+g`) or `<leader> x`. |
| `description` | string | Auto | Label in gutter and leader popup. |
| `type` | string | `command` | `builtin`, `command`, `script`, `editor`, `toast`, `confirm`, `notebook`, `theme_selector`, `layout_picker`, `note_layout_picker`. |
| `action` | string | — | Command, built-in macro, or target path. |
| `command` / `script` / `file` | string | — | Explicit type-specific target aliases. |
| `title` / `message` / `prompt` | string | — | Modal or toast text overrides. |
| `start_dir` | string | — | Working directory for execution. |
| `execution_mode` | string | `console` | `console`, `streaming`, or `interactive`. |
| `window_percent` | uint | — | Floating modal size (`20..=100`). |
| `quiet` | bool | `false` | Suppress pause prompt in console mode. |
| `alt_buffer` | bool | `true` | Run in alternate screen buffer. |
| `tabstop` | uint | — | Tabstop when `type: editor`. |
| `timeout` | float | — | Duration in seconds when `type: toast`. |
| `enabled` | bool | `true` | Set `false` to disable without deleting. |
| `show_in_gutter` | bool | `true` | Set `false` to hide from help gutter. |

### Built-In Action Macros (`type: builtin`)

When `type: builtin` is set, `action` accepts any of these 15 macros (and
omitting `description` auto-fills the localized label):

`{help}`, `{theme_picker}`, `{layout_picker}`, `{note_layout_picker}`,
`{text_editor}`, `{menu_editor}`, `{refresh}`, `{keys_toggle}`,
`{user_gutter}`, `{theme_editor}`, `{shortcut_editor}`, `{env}`, `{back}`,
`{select}`, `{toggle_gutter}`.

### Example `shortcuts.yml`

```yaml
leader_key: ctrl+space
leader_timeout_ms: 1500
show_leader_hint: true
shortcuts:
  - key: F1
    type: builtin
    action: "{help}"
  - key: F2
    type: builtin
    action: "{theme_picker}"
  - key: enter
    type: builtin
    action: "{select}"
    show_in_gutter: false
  - key: "<leader> t"
    description: Interactive Shell
    type: command
    action: "{env:SHELL}"
    execution_mode: console
    quiet: true
    alt_buffer: false
  - key: "<leader> g"
    description: Git Status
    type: command
    action: "git -C {dev_dir} status -sb"
    execution_mode: streaming
    window_percent: 60
  - key: "<leader> n"
    description: Edit Config
    type: editor
    file: "{config_dir}/bashmenu.yml"
    tabstop: 2
  - key: "<leader> i"
    description: Quick Notice
    type: toast
    title: Status
    message: "Shortcuts reloaded"
    timeout: 3.0
```

---

<a id="notes-yml"></a>
## 5. `notes.yml` (Notebooks)

Notebooks live in `notebooks/notes.yml` (or custom paths referenced by a
`type: notebook` menu item).

```yaml
notebook:
  title: Notes
  format: markdown
  notes:
    - Welcome:
        type: note
        format: markdown
        icon: '{nf:*:f0219:📝}'
        content: |-
          # Welcome
          Write Markdown notes here.
```

| Key | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `notebook.title` | string | required | Notebook header title. |
| `notebook.format` | string | `"markdown"` | Default content format. |
| `notebook.notes` | list | `[]` | Label-as-key list of `NoteItem` entries. |
| `<Note Title>.type` | string | `"note"` | Entry type descriptor. |
| `<Note Title>.format` | string | `"markdown"` | Note format. |
| `<Note Title>.icon` | string | — | Optional leading icon/glyph. |
| `<Note Title>.content` | string | `""` | Multi-line note body. |

---

<a id="cheat-yml"></a>
## 6. `cheat.yml` (Cheatsheet Directory)

`cheat.yml` contains a single required key pointing to the root directory
of your local Markdown cheatsheets (leading `~` expands to `$HOME`):

```yaml
dir: ~/cheat
```

---

<a id="menu-layout-html"></a>
## 7. Menu Layout HTML Files (`layouts/*.html`)

BashMenu loads `.html` layout templates from `<config_dir>/layouts/` and
`<defaults_dir>/layouts/`, falling back to the built-in `menu.html` on
missing or invalid files.

**Layout precedence:** `settings.layout` in `bashmenu.yml` overrides
`theme.layout` in `bashmenu.themes`. Selecting `"[ default ] (inherit)"`
in the shared HTML layout picker (via `type: layout_picker` or
`{layout_picker}`) unsets `settings.layout` so the active theme's
`theme.layout` is inherited, falling back to `menu.html` when neither is
set. The `{layout}` placeholder macro resolves to the active live HTML
layout name without the `.html` extension (for example, `menu`,
`menu-minimal`, or `top-status`), while `{layout_file}` resolves to the
full file path of the active live HTML layout file (for example,
`~/.config/bashmenu/layouts/menu-minimal.html`).

### Supported Elements and Attributes

| Element | Key Attributes | Purpose |
| :--- | :--- | :--- |
| `<html>` | `lang`, `dir` (`ltr`/`rtl`/`{locale.dir}`) | Document root and default reading direction. |
| `<title>` | — | Window title template (e.g., `{menu.title}`). |
| `<body>` | `dir`, `border` (`theme`/`single`/`double`/`rounded`/`none`), `shadow` (`theme`/`true`/`false`), `padding` (`1`, `v h`, or `t r b l`), `max-width`, `max-height`, `align`, `title` | Outer window container. |
| `<table>` | `width`, `height` | Container grouping vertical `<tbody>` bands. |
| `<tbody>` | `id` (`menu`, `active_tag`, `plugins`, `gutter`, `status`, `help`), `border` (`theme`/`single`/`double`/`rounded`/`top`/`bottom`/`none`), `align` (`left`/`center`/`right`/`start`/`end`), `height`, `flex`, `min-height`, `max-height`, `expanded-max-height`, `scroll` (`vertical`/`vertical-carousel`/`horizontal-carousel`/`none`), `wrap` (`true`/`false`), `item-width`, `visible-siblings` (`siblings`), `data-if`, `token` | Vertical layout section. |
| `<widget />` | `id` (required), `height`, `flex`, `min-height`, `max-height`, `data-if`, `token` | Native widget mount point. |
| `<row>` / `<tr>` | `id`, `data-for` (`item`/`plugin`), `data-when` (`item`/`divider`), `data-if`, `token`, `active-token` | Row template (standalone `<row>` or inside `<tbody>`). |
| `<td>` / `<th>` / `<col>` | `id`, `data-slot`, `colspan`, `width`, `flex`, `max-width`, `align`, `overflow` (`truncate`/`marquee`/`wrap`), `priority` (`high`), `data-if`, `token` | Cell template. |
| `<hr />` | `char`, `length` | Horizontal divider rule inside a cell. |

### Data Slots, Predicates, and Validation

- **Built-in `data-slot` names:** `indicator`, `icon`, `shortcut`, `label`,
  `tag`, `active_tag`, `plugin_row`, `help`, `status`.
- **Built-in `data-if` predicates:** `has_tag`, `has_plugins`.
- **Gutter modes:** Placing `<tbody id="status">` before `<tbody id="menu">`
  activates `TopStatusBottomHelp`; otherwise `SplitBottom`
  (`<tbody id="gutter">`) is used.
- **Validation rule:** Every layout must include `<body>` and either a
  `<tbody id="menu">` containing `data-for`/`data-slot` rows or at least
  one `<widget id="..." />`.

```html
<!DOCTYPE html>
<html lang="en" dir="{locale.dir}">
<head><title>{menu.title}</title></head>
<body border="theme" shadow="theme" padding="1 2 0 2">
  <table width="100%" height="100%">
    <tbody id="menu" flex="1" scroll="vertical">
      <tr data-for="item" data-when="item" token="text" active-token="highlight">
        <td data-slot="indicator" width="0"></td>
        <td data-slot="icon" width="4"></td>
        <td data-slot="shortcut" width="6"></td>
        <td data-slot="label" flex="1" overflow="marquee"></td>
        <td data-slot="tag" flex="1" align="end" overflow="marquee" data-if="has_tag"></td>
      </tr>
      <tr data-for="item" data-when="divider" token="divider">
        <td colspan="5"><hr char="{theme.divider.char}" length="{theme.divider.length}" /></td>
      </tr>
    </tbody>
    <tbody id="gutter" height="auto" min-height="1" max-height="2" expanded-max-height="50%">
      <tr>
        <td id="gutter-help" data-slot="help" flex="1" max-width="50%" overflow="wrap" token="help_text"></td>
        <td id="gutter-status" data-slot="status" width="auto" max-width="50%" align="end" priority="high" token="gutter"></td>
      </tr>
    </tbody>
  </table>
</body>
</html>
```

### Section Borders, Band Ordering, and Slot Ordering

- **`<body>` `border` attribute:** Optional
  `border="theme|single|double|rounded|none"` (default `theme`) on `<body>`:
  `theme` uses the active theme's border glyphs, `single` (`┌─┐`), `double`
  (`╔═╗`), and `rounded` (`╭─╮`) draw built-in Unicode frames, and `none` omits
  outer borders.
- **Per-`<tbody>` `border` attribute:** Optional
  `border="theme|single|double|rounded|top|bottom|none"` (default `none`) on
  `<tbody>`:
  - `theme` / `single` / `double` / `rounded`: Draws a framed inner box around
    the section (`theme` uses the active theme's border glyphs; `single` uses
    `┌─┐`; `double` uses `╔═╗`; `rounded` uses `╭─╮`), adding 2 rows of
    vertical height.
  - `top` / `bottom`: Draws a 1-row gutter-style horizontal tee-divider
    (`├────┤`) directly above or below the section.
- **Automatic T-junction resolution:** Screen-width dividers (`<hr />` and
  item/plugin dividers) and `border="top|bottom"` tee-dividers automatically
  resolve the exact Unicode T-junction (`├`/`╟`/`╞`/`╠` on the left,
  `┤`/`╢`/`╡`/`╣` on the right) when intersecting single (`│`) or double (`║`)
  outer window borders.
- **Free-form `<tbody>` section ordering:** Content sections (`menu`,
  `active_tag`, `plugins`, and standalone `<hr />` divider sections without
  `data-for`) render in exact HTML document order. Place `#plugins` or
  `#active_tag` above `#menu`, or insert a standalone divider band such as
  `<tbody id="sep" height="1"><tr><td><hr char="=" /></td></tr></tbody>`
  between any two bands.
- **Custom `<td>` slot ordering inside `<tbody id="menu">`:** Menu item slots
  (`indicator`, `icon`, `shortcut`, `label`, `tag`) render in the exact `<td>`
  order declared in `<tr data-for="item" data-when="item">` (and mirror
  automatically when `dir="rtl"`).
- **Per-`<tbody>` `align` attribute:** Optional
  `align="left|center|right|start|end"` on `<tbody>` horizontally aligns the
  content of `#menu`, `#active_tag`, `#plugins`, and top `#status` sections.

### Carousel Layouts and Active-Tag Band

Set `scroll` on `<tbody id="menu">` to switch from a standard list to a
centered carousel:

- **`scroll="vertical-carousel"`:** Vertically centered carousel where the
  selected item stays pinned in the middle and sibling items roll past above
  and below.
- **`scroll="horizontal-carousel"`:** Horizontally centered carousel where the
  selected item stays pinned in the middle and sibling items extend left and
  right. Supports `Left`/`Right` arrow keys in addition to `Up`/`Down`,
  scroll wheel, and click-to-center / click-center-to-activate. Divider items
  render as slim non-selectable `┃` separators while adjacent siblings use `│`.

Optional `<tbody id="menu">` carousel attributes:

| Attribute | Values | Default | Description |
| :--- | :--- | :--- | :--- |
| `wrap` | `true` / `false` | `true` (carousel), `false` (`vertical`) | Continuous wrap-around navigation. |
| `item-width` | integer (`>= 6`) | `24` | Target slot width in columns for `horizontal-carousel`. |
| `visible-siblings` | integer (`>= 0`) | Auto-fill | Max visible siblings per side (e.g., `1` = 3 items, `2` = 5 items); alias `siblings`. |

Place a dedicated `<tbody id="active_tag" height="1">` band above or below
`<tbody id="menu">` to show the active item's `[...]` tag separately from
carousel slots:

- Add a `<td data-slot="active_tag">` cell (typically with `align="center"`,
  `token="accent"`, and `overflow="marquee"`).
- Renders the selected item's `[...]` tag with outer brackets stripped
  (preserving any inner BBCode) and marquee scrolling on overflow. Omitting
  `data-slot="tag"` from `#menu` keeps carousel slots compact.

Built-in shipped carousel presets:

- `defaults/layouts/menu-carousel-v.html` (vertical carousel)
- `defaults/layouts/menu-carousel-v-centered.html` (centered vertical carousel
  with `border="theme"` on `#active_tag`)
- `defaults/layouts/menu-carousel-h.html` (horizontal carousel)
- `defaults/layouts/menu-carousel-h-centered.html` (horizontal carousel with
  `border="theme"` on `#active_tag`)

```html
<tbody id="menu" flex="1" scroll="horizontal-carousel" wrap="true" item-width="24" visible-siblings="2">
  <tr data-for="item" data-when="item" token="text" active-token="highlight">
    <td data-slot="icon" width="4"></td>
    <td data-slot="shortcut" width="4"></td>
    <td data-slot="label" flex="1" overflow="marquee"></td>
  </tr>
  <tr data-for="item" data-when="divider" token="divider">
    <td colspan="3"><hr char="┃" length="1" /></td>
  </tr>
</tbody>
<tbody id="active_tag" height="1">
  <tr>
    <td colspan="3" data-slot="active_tag" align="center" token="accent" overflow="marquee"></td>
  </tr>
</tbody>
```

### Note Layouts (`note-layout.html`)

Note layouts customize the pop-up Markdown viewer and in-modal note editor
using the same HTML template engine. The default template ships at
`defaults/layouts/note-layout.html` and installs to
`~/.config/bashmenu/layouts/note-layout.html`.

Note layout lookup enforces strict 4-mode directory isolation:

- **Standard mode:** `~/.config/bashmenu/layouts/`
- **`--local` mode:** `<cwd>/layouts/`
- **`--repo` mode:** `{dev_dir}/defaults/layouts/`
- **Fallback / `--no-config`:** Compiled-in `note-layout.html`

**Resolution precedence:** `settings.note_layout` in `bashmenu.yml` overrides
`note_layout` in `bashmenu.themes`, which falls back to the built-in
`"note-layout"` template. Selecting `"[ default ] (inherit)"` in the note
layout picker (`type: note_layout_picker` or `{note_layout_picker}`) clears
`settings.note_layout` so the active theme's `note_layout` is inherited. The
`{note_layout}` macro resolves to the active note layout name without `.html`,
and `{note_layout_file}` resolves to its full file path.

#### Supported `<body>` Attributes

| Attribute | Values | Purpose |
| :--- | :--- | :--- |
| `max-width` | integer columns | Maximum outer dialog width (default `78`). |
| `max-height` | integer rows | Maximum outer dialog height (default `28`). |
| `align` | `start` / `center` / `end` | Horizontal dialog alignment in the terminal. |
| `border` | `theme` / `single` / `double` / `rounded` / `none` | Outer modal border style. |
| `shadow` | `theme` / `true` / `false` | Drop shadow behind the modal frame. |
| `padding` | `n`, `v h`, or `t r b l` | Inner padding cells inside the border. |
| `dir` | `ltr` / `rtl` / `{locale.dir}` | Reading direction override. |

#### Supported `<tbody id="...">` Sections and `data-if` Predicates

| Section ID | Required | Attributes & Slots | Purpose |
| :--- | :--- | :--- | :--- |
| `header` | No | `data-slot="meta"`, default `token="gutter"` | Optional metadata bar above content. |
| `content` | **Yes** | `flex="1" scroll="vertical"`, must contain a `data-slot="body"` cell | Primary scrollable note viewer or editor viewport. |
| `divider` | No | `<hr char="..." />` | Optional horizontal divider row. |
| `footer` | No | `data-slot="actions"`, default `token="help_text"` | Optional clickable action footer. |

You can conditionally show or hide sections with `data-if` using these
predicates:

- `is_viewer` / `viewer`: Visible only in the Markdown note viewer.
- `is_editor` / `editor`: Visible only in the in-modal note editor.
- `has_meta` / `meta`: Visible only when the note has a file path or metadata.

```html
<!DOCTYPE html>
<html lang="en" dir="{locale.dir}">
<head>
  <meta charset="UTF-8" />
  <title>{note.title}</title>
</head>
<body max-width="78" max-height="28" align="center" border="theme" shadow="theme" padding="1 2 0 2">
  <table width="100%" height="100%">
    <tbody id="header" height="1" data-if="is_viewer">
      <tr>
        <td data-slot="meta" flex="1" token="gutter"></td>
      </tr>
    </tbody>
    <tbody id="content" flex="1" scroll="vertical">
      <tr>
        <td data-slot="body" flex="1" token="text"></td>
      </tr>
    </tbody>
    <tbody id="divider" height="1" data-if="is_editor">
      <tr>
        <td><hr char="{theme.divider.char}" length="100%" /></td>
      </tr>
    </tbody>
    <tbody id="footer" height="auto" min-height="1" max-height="3" data-if="is_editor">
      <tr>
        <td data-slot="actions" flex="1" align="center" overflow="wrap" token="help_text"></td>
      </tr>
    </tbody>
  </table>
</body>
</html>
```

---

<a id="imh-schema"></a>
## 8. Interactive Markdown/HTML (`[IMH]`) Documents

`[IMH]` documents combine Markdown prose, interactive form controls,
semantic HTML layout tags, and executable `bashmenu-<lang>` script blocks.

### Form Control Macros

| Macro | Attributes | Description |
| :--- | :--- | :--- |
| `{input:...}` | `id`, `default`, `width`, `multiline`, `scrollbar`, `height`, `masked` | Single-line or multi-line text input. |
| `{radio:...}` | `id`, `options`, `default`, `layout` (`vertical`/`horizontal`) | Single-choice radio button group. |
| `{checkbox:...}` | `id`, `label`, `default` (`true`/`false`) | Boolean checkbox exported as `"true"`/`"false"`. |
| `{button:...}` | `type` (`submit`, `ok`, `action`, `back`, `forward`, `clipboard-copy`, `cancel`), `action`, `args`, `data`, `page`, `text`/`label` | Interactive action or navigation button. |
| `{run:<id>}` | `args` | Runs a reserved script block on page load. |
| `{page:...}` | `id`, `title`, `dir` | Splits document into pages (alias: `{clear}`). |
| `{id:<name>}` | — | Live-interpolated value of a form field or dynamic content target. |

### Semantic HTML Tags Supported in `[IMH]`

| Tag | Key Attributes | Purpose |
| :--- | :--- | :--- |
| `<section>` | `id`, `title`, `dir` (`ltr`/`rtl`) | Declares a single-page-app (SPA) page. |
| `<form>` | — | Groups interactive form controls. |
| `<input>` / `<textarea>` / `<button>` | `id`/`name`, `type`, `value`, `width`, `rows` | HTML equivalents of form control macros. |
| `<fieldset>` / `<legend>` | `align`, `dir` | Bordered group box with optional title. |
| `<row>` / `<col>` | `gap` (default `2`), `stack-below` (default `60`), `dir`, `width` (`auto`, `50%`, or fixed cols) | Responsive multi-column grid with auto-stacking. |
| `<p>` / `<div>` / `<center>` | `align`, `dir` | Aligned or RTL/LTR text blocks. |

### Reserved Script Blocks and UI-RPC

Define reusable script handlers using fenced blocks tagged with
`bashmenu-<lang>:id="<block_id>"` (for example, ```` ```bashmenu-bash:id="save" ````).
When executed, BashMenu exports:

- `BASHMENU_IPC_SOCK`: Unix domain socket path for live UI-RPC calls.
- `BASHMENU_BIN`: Path to the running `bashmenu` binary for `--ui-rpc-*`
  commands (`--ui-rpc-goto`, `--ui-rpc-set-content`, etc.).
- `BASHMENU_FORM_JSON`: JSON object containing all current form field
  values (`{"field_id": "value", ...}`).

<!-- TODO: insert minimal runnable [IMH] multi-page form example -->
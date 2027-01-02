# BashMenu File Format and Schema Specification

<a id="index"></a>
## Index

- [← Documentation Index](index.md)
- [1. `bashmenu.yml` (Application Settings)](#bashmenu-yml)
- [2. `bashmenu.mnu` (Menu Hierarchy)](#bashmenu-mnu)
- [3. `bashmenu.themes` (Themes and Palettes)](#bashmenu-themes)
- [4. `shortcuts.yml` (Keyboard Shortcuts)](#shortcuts-yml)
- [5. Folder-Based Markdown Notebooks (`notebooks/<Name>/`)](#notebooks)
- [6. `cheat.yml` (Cheatsheet Directory)](#cheat-yml)
- [7. HTML Layouts (`layouts/*.html`)](#menu-layout-html)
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

### Default `user` Keys (`defaults/bashmenu.yml`)

| Key | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `units` | string | `"metric"` | Universal measurement unit system (`"metric"` or `"imperial"`), configurable in **Options & Settings** -> **Measurement Units [{user.units}]** and honored by `vitals`, `weather`, and `gpu` plugins. Precedence: CLI flag > `BASHMENU_UNITS` > `user.units` > POSIX locale inference (`LC_ALL`/`LC_MEASUREMENT`/`LANG` territory `US`/`LR`/`MM` -> `imperial`) > `metric`. |
| `postal_code` | string | `""` | Optional ZIP/postal code or location string read by the `weather` plugin and the **Weather** submenu. |

`install.sh` infers `user.units` from the system locale when creating a fresh
`bashmenu.yml` (or during `--overwrite`), and `BashMenuConfig::sanitize()`
backfills missing, `null`, or blank `user.units` values using the same rule.

The 7 configurable bundled plugins (`top-procs`, `storage`, `sys-alerts`,
`notes-digest`, `git-pulse`, `peers`, and `watchdog`) now declare their options
as HTML5 `data-*` attributes on their root `<div>` (overridable via
`widget-plugins.<id>` in `bashmenu.themes` or in `themeedit`) rather than
reading `user.*` keys from `bashmenu.yml`. Global user settings `user.units`
(`vitals`, `weather`, `gpu`) and `user.postal_code` (`weather`) remain in
`bashmenu.yml`. See
[widgets.md](widgets.md#plugin-variables).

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
| `layout` | string | Inherit | `bashmenu` HTML layout in `layouts/` (overrides `theme.layout`; fallback `menu.html`). |
| `note_layout` | string | Inherit | Note modal HTML layout in `layouts/` (overrides `theme.note_layout`; fallback `note-layout.html`). |
| `menuedit_layout` | string | Inherit | `menuedit` HTML layout in `layouts/` (overrides `theme.menuedit_layout`; fallback `menuedit.html`). |
| `shortcutedit_layout` | string | Inherit | `shortcutedit` HTML layout in `layouts/` (overrides `theme.shortcutedit_layout`; fallback `shortcutedit.html`). |
| `bashedit_layout` | string | Inherit | `bashedit` HTML layout in `layouts/` (overrides `theme.bashedit_layout`; fallback `bashedit.html`). |
| `themeedit_layout` | string | Inherit | `themeedit` HTML layout in `layouts/` (overrides `theme.themeedit_layout`; fallback `themeedit.html`). |
| `modal_layout` | string | Inherit | Universal modal HTML layout (overrides `theme.modal_layout`; fallback `modal.html`). |
| `gridpicker_layout` | string | Inherit | 16x16 grid picker modal layout (fallback `modal-gridpicker.html`). |
| `colorpicker_layout` | string | Inherit | Color picker modal layout (fallback `modal-colorpicker.html`). |
| `filepicker_layout` | string | Inherit | File picker modal layout (fallback `modal-filepicker.html`). |
| `background_layout` | string | Inherit | Wallpaper config modal layout (fallback `modal-background.html`). |
| `spellcheck_layout` | string | Inherit | Spell check modal layout (fallback `modal-spellcheck.html`). |
| `itemedit_layout` | string | Inherit | Menu item edit modal layout (fallback `modal-itemedit.html`). |
| `leaders_layout` | string | Inherit | Leader settings modal layout (fallback `modal-leaders.html`). |
| `shortcut_modal_layout` | string | Inherit | Shortcut edit modal layout (fallback `modal-shortcutedit.html`). |
| `mouse_layout` | string | Inherit | Linux TTY mouse settings modal layout (fallback `modal-mouse.html`). |
| `calculator_layout` | string | Inherit | Built-in calculator modal layout (fallback `modal-calculator.html`). |
| `clock_layout` | string | Inherit | Built-in clock/timer modal layout (fallback `modal-clock.html`). |
| `datepicker_layout` | string | Inherit | Modular Date Picker modal layout (fallback `modal-datepicker.html`). |
| `timepicker_layout` | string | Inherit | Modular Time Picker modal layout (fallback `modal-timepicker.html`). |
| `datetimepicker_layout` | string | Inherit | Modular Date & Time Picker modal layout (fallback `modal-datetimepicker.html`). |
| `use_nerd_fonts` | bool | — | Enable Nerd Font and Emoji glyph tiers. |
| `nerd_font_width` | string | — | Width mode (`"auto"`, `"fixed"`, `"1"`, `"2"`). |
| `status_gutter` | string | — | Legacy fallback for bottom status gutter template (moved to per-theme `status_gutter` in `bashmenu.themes`; omitted in `defaults/bashmenu.yml`). |
| `inactivity_timeout` | map | — | `{ milliseconds: <u64>, command: <str>, exec_mode: <str> }` (`exec_mode`: `"console"` default, or `"kitty_console"` / `"bm-kitty"` for `/dev/fb0` TTYs). |
| `refresh_interval` | number/str | — | Periodic refresh interval in seconds. |
| `pager_editor` | string | — | Preferred editor (e.g., `vim`, `nano`). |
| `plugins` | map | — | Legacy plugin config (ignored at runtime; tolerated on load for compatibility). |
| `background` | str / map | — | Wallpaper path or `WallpaperConfig` map. |
| `transition` | string | — | `"instant"`, `"fade"`, `"curtain"`, `"dissolve"`, `"matrix"`, `"slide_left"`, `"slide_right"`, `"blinds"`, `"iris"`, `"wipedown"`, `"shatter"`, `"vortex"`, `"crt"`, `"glitch"`, `"none"`. |
| `transition_speed` | string | — | `"fast"`, `"normal"`, `"slow"` (aliases `"quick"`, `"medium"`, `"default"`), or ms. |
| `modal_animation` | string | `"zoom"` | `"zoom"`, `"explode"`, `"crt"`, `"drop"`, `"vortex"`, `"glitch"`, `"none"`. |
| `modal_animation_speed` | string | — | `"fast"`, `"normal"`, `"slow"` (aliases `"quick"`, `"medium"`, `"default"`), or ms. |
| `marquee_speed` | string | `"normal"` | `"fast"` (125ms), `"normal"` (250ms), `"slow"` (500ms), or ms (clamped `50..2000` at runtime; `ymlcheck` accepts any `> 0`). |
| `spinner_style` | string | `"braille"` | Monochrome loading spinner style (`"braille"`, `"dots"`, `"arc"`, `"quarter"`, `"bounce"`, `"blocks"`, `"clock"`, `"moon"`, `"ascii"`; non-ASCII styles fall back to `"ascii"` on bare Linux TTYs without `/dev/fb0` TTF). Validated by `ymlcheck -c`. |
| `framebuffer` | string | — | `"auto"`, `"image"`, `"true"`, or `"false"`. |
| `framebuffer_font` | string | `"auto"` | TrueType/OpenType font for `/dev/fb0` mode (`"auto"`, `"none"`, font filename, family substring such as `"JuliaMono"`, or `.ttf`/`.otf` path; also `BASHMENU_FB_FONT`). |
| `tty_mouse_enabled` | bool | `true` | Enable Linux virtual console (true TTY) mouse support. |
| `tty_touchpad_enabled` | bool | `true` | Enable Linux `evdev` multi-touch touchpad support on true TTYs. |
| `tty_mouse_speed` | float | `1.0` (`0.25..=3.0`) | Pointer speed multiplier for Linux TTY mouse and touchpad. |
| `tty_mouse_natural_scroll` | bool | `false` | Invert 2-finger touchpad vertical scroll direction on true TTYs. |
| `locale` | string | — | Locale code (e.g., `"en_US"`, `"es_ES"`). |
| `max_menu_depth` | int | `16` (min `1`) | Maximum allowed nesting depth for linked external menus and submenus. |

Each `display_*` setting defaults to `"theme"`, inheriting from the active
theme, while `true` or `false` overrides it. `display_dividers` applies only
to user menu divider items in `#menu`; standalone layout `<hr />` dividers and
plugin divider rows in `#plugins` remain visible even when `display_dividers`
is `false`. Pressing `F6` (`{keys_toggle}`) toggles shortcuts for the current
session only without overwriting `bashmenu.yml`.

`framebuffer_font` applies only while rendering in Linux `/dev/fb0` framebuffer
mode (desktop terminal emulators control their own font). When a `.ttf`/`.otf`
font is loaded on `/dev/fb0`, `bashmenu` rasterizes glyphs via `fontdue` and
alpha-blends them in each cell's foreground RGB color (including over
full-resolution wallpapers), auto-discovers sibling `Bold`/`Italic`
(including `-RegularItalic`)/`BoldItalic` faces (with faux-bold fallback), and
attaches up to 4 Unicode/Math/Legacy fallback fonts (`JuliaMono-Regular`,
`BabelStonePseudographica`, `FairfaxHD`, `NotoSansMath`, `STIXTwoMath`,
`DejaVuSans`, `FreeSerif`/`FreeSans`, `NotoSansSymbols`,
`SymbolsNerdFontMono`) plus a Nerd Font PUA icon fallback when needed. BashMenu
searches `$XDG_CONFIG_HOME/bashmenu/fonts/`, `~/.config/bashmenu/fonts/`,
`$BASHMENU_DEFAULTS_DIR/fonts/`, `/usr/share/bashmenu/defaults/fonts/`, and
`./defaults/fonts/` (which bundles SIL OFL 1.1 `JetBrainsMonoNerdFontMono/`,
`JuliaMono/`, `BabelStonePseudographica/`, and `FairfaxHD/` with `OFL.txt`,
covering Unicode 13.0–17.0 Legacy Computing blocks `U+1FB00–U+1FBFF` and
`U+1CC00–U+1CEBF`) in addition to standard user/system font directories. Also selectable in `defaults/bashmenu.mnu` under Options & Settings
(`Linux Framebuffer Nerd Font [{settings.framebuffer_font}]`), documented in
[fonts.md](fonts.md#bundled-fonts), and validated by `ymlcheck`.

Animation aliases accepted in `bashmenu.yml`:

- **`transition`:** `dissolve` (`dither`, `pixel`), `matrix` (`rain`, `cyber`),
  `slide_left` (`slideleft`, `slide`), `slide_right` (`slideright`), `blinds`
  (`venetian`, `slats`), `iris` (`zoom`, `box`), `wipedown` (`wipe_down`,
  `blind`, `roll`), `shatter` (`explode`, `explosion`, `blast`), `vortex`
  (`swirl`, `spiral`, `blackhole`), `crt` (`tv`, `beam`), `glitch` (`static`,
  `tear`), `none` (`disabled`, `off`, `0`, `false`).
- **`modal_animation`:** `zoom` (`shrink`, `grow`, `scale`), `explode`
  (`explosion`, `implode`, `shatter`, `blast`), `crt` (`tv`, `beam`), `drop`
  (`bounce`, `gravity`), `vortex` (`swirl`, `spiral`, `blackhole`), `glitch`
  (`static`, `tear`), `none` (`disabled`, `off`, `false`, `0`, `instant`).
  Applies to both modal open/close transitions and the `<leader>` key popup
  (including cancellation, chord match, and timeout).

### `settings.plugins` Keys (Legacy)

`settings.plugins` in `bashmenu.yml` is now ignored by the runtime engine and
tolerated on load only so older configuration files remain valid. Background
plugins are now declared as self-contained folder bundles
(`plugins/<name>/<name>.html` or `index.html`) embedded via
`<object type="plugin" name="<name>" />` in menu layouts, with per-theme
overrides under `widget-plugins` in `bashmenu.themes`. See
[widgets.md](widgets.md#plugin-objects).

```yaml
version: "0.0.1"
theme: dracula
user:
  postal_code: "10001"
  units: metric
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

<a id="menu-types"></a>
### Valid `type` Values

`command` (default), `script`, `submenu`, `menu`, `editor`, `config`, `toggle`,
`radio`, `config_radio`, `confirm`, `message`, `popup`, `info`, `imarkdown`,
`imh`, `ihtml`, `inject_block`, `notebook`, `toast`, `{divider}`, `builtin`,
`back`, `exit`, `action`.

- **`menu`:** Links an external `.mnu` file (via `file`, `action`, or
  `command`) as a live submenu loaded lazily on open and rendered verbatim
  without auto-injected navigation items.
- **`builtin`:** Executes a built-in BashMenu action macro specified in
  `action`, including `{help}`, `{theme_picker}` (theme selector),
  `{layout_picker}` (menu HTML layout picker), `{note_layout_picker}` (note
  HTML layout picker), `{mouse_settings}`, `{calculator}` (alias `{calc}`),
  `{clock}`, `{sync}`, and `{env}` (all 21 listed under
  [`shortcuts.yml`](#shortcuts-yml) below). Legacy standalone types
  (`theme_selector`, `layout_picker`, `note_layout_picker`) remain supported
  for backwards compatibility, though new menus should use `type: builtin`.
- **Unrecognized types:** Any unknown `type` value displays with a `[???]`
  badge and `"Unknown Type"` label inside `menuedit`.

### Common Item Properties

| Key | Type | Description |
| :--- | :--- | :--- |
| `type` | string | Item action type (default `command`). |
| `label` | string | Explicit row label (legacy alternative to label-as-key syntax). |
| `title` | string | Custom dialog or inspector title override. |
| `icon` | string | Leading glyph in 4-column icon slot. |
| `action` / `command` | string | Shell command or built-in macro. |
| `script` | string | Script path for `type: script`. |
| `file` | string | File path for `editor`, `notebook`, or `menu`. |
| `key` | string | Config key for `config` / `toggle` / `radio`. |
| `options` | list | Option list (`{ label, value }`) for `type: radio`. |
| `prompt` / `message` / `text` | string | Prompt or body text for modals (`text` aliases `message`). |
| `picker` | string | Visual picker mode (`"file"` or `"dir"`). |
| `masked` | bool | Mask typed characters with `*` in config/param prompts. |
| `no_formatting` | bool | Disable BBCode tag parsing for this item. |
| `start_dir` | string | Working directory for execution. |
| `execution_mode` / `exec_mode` | string | `console`, `kitty_console`, `streaming`, or `interactive` (legacy `stream: true` aliases `streaming`). |
| `window_percent` | uint | Floating modal size (`20..=100`). |
| `show_command` | bool | Pin `$ <command>` row in floating console. |
| `interactive` | bool | Requires interactive session. |
| `quiet` | bool | Suppress pause prompt in console mode. |
| `alt_buffer` | bool | Run in alternate screen buffer. |
| `show_whitespace` | bool | Open `type: editor` with visible whitespace glyphs. |
| `tabstop` | uint | Editor tabstop override. |
| `refresh` / `external` | bool | Reload menu after execution / launch detached externally. |
| `transition` | bool | Set `false` to opt this item out of screen transitions. |
| `timeout` | float | Toast duration in seconds for `type: toast`. |
| `template` / `target` / `block_id` | string | Template path, target file, and marker ID for `inject_block`. |
| `on_yes` / `on_no` | str / map | Confirm dialog outcomes (`ConfirmAction`). |
| `submenu` | map | Nested `{ title, items }` container. |

---

<a id="bashmenu-themes"></a>
## 3. `bashmenu.themes` (Themes and Palettes)

`bashmenu.themes` maps each theme name to a theme object.

### Top-Level Theme Keys

| Key | Type | Description |
| :--- | :--- | :--- |
| `layout` | string | `bashmenu` HTML layout in `layouts/` (overridden by `settings.layout`). |
| `note_layout` | string | Note modal HTML layout in `layouts/` (overridden by `settings.note_layout`). |
| `menuedit_layout` | string | `menuedit` HTML layout in `layouts/` (overridden by `settings.menuedit_layout`). |
| `shortcutedit_layout` | string | `shortcutedit` HTML layout in `layouts/` (overridden by `settings.shortcutedit_layout`). |
| `bashedit_layout` | string | `bashedit` HTML layout in `layouts/` (overridden by `settings.bashedit_layout`). |
| `themeedit_layout` | string | `themeedit` HTML layout in `layouts/` (overridden by `settings.themeedit_layout`). |
| `modal_layout` | string | Universal modal HTML layout (overridden by `settings.modal_layout`). |
| `gridpicker_layout` | string | 16x16 grid picker modal layout (overridden by `settings.gridpicker_layout`). |
| `colorpicker_layout` | string | Color picker modal layout (overridden by `settings.colorpicker_layout`). |
| `filepicker_layout` | string | File picker modal layout (overridden by `settings.filepicker_layout`). |
| `background_layout` | string | Wallpaper config modal layout (overridden by `settings.background_layout`). |
| `spellcheck_layout` | string | Spell check modal layout (overridden by `settings.spellcheck_layout`). |
| `itemedit_layout` | string | Menu item edit modal layout (overridden by `settings.itemedit_layout`). |
| `leaders_layout` | string | Leader settings modal layout (overridden by `settings.leaders_layout`). |
| `shortcut_modal_layout` | string | Shortcut edit modal layout (overridden by `settings.shortcut_modal_layout`). |
| `mouse_layout` | string | Linux TTY mouse settings modal layout (overridden by `settings.mouse_layout`). |
| `calculator_layout` | string | Built-in calculator modal layout (overridden by `settings.calculator_layout`). |
| `clock_layout` | string | Built-in clock/timer modal layout (overridden by `settings.clock_layout`). |
| `datepicker_layout` | string | Modular Date Picker modal layout (overridden by `settings.datepicker_layout`). |
| `timepicker_layout` | string | Modular Time Picker modal layout (overridden by `settings.timepicker_layout`). |
| `datetimepicker_layout` | string | Modular Date & Time Picker modal layout (overridden by `settings.datetimepicker_layout`). |
| `indicator` | string | Selection indicator symbol (e.g., `"> "`). |
| `default_icon` | string | Fallback icon when item has no `icon`. |
| `display_indicators` | bool | Show selection indicators by default (`true` when omitted). |
| `display_icons` | bool | Show menu item icons by default (`true` when omitted). |
| `display_shortcuts` | bool | Show menu hotkeys by default (`true` when omitted). |
| `display_dividers` | bool | Show user menu dividers (`{divider}` items in `#menu`) by default (`true` when omitted). |
| `spinner_style` | string | Optional per-theme override for `settings.spinner_style` (`braille`, `dots`, `arc`, `quarter`, `bounce`, `blocks`, `clock`, `moon`, `ascii`). Validated by `ymlcheck -t`. |
| `status_gutter` | string | Optional per-theme status gutter template (supports placeholders like `{theme}`, `{user}`, `{battery}`, `{date_time_24_short}`, and BBCode; `""` hides the gutter for that theme). Precedence: active theme `status_gutter` > legacy `settings.status_gutter` in `bashmenu.yml` > built-in `DEFAULT_STATUS_GUTTER`. Pressing `F7` in `bashmenu` writes directly to the active theme (falling back to `bashmenu.yml` only for built-in `[ default ]`). |
| `tint_borders` | bool | Cover bordered layout container glyphs with HTML `tint` overlays (`true` by default). |
| `tints` | map | Per-ID HTML tint overrides (`<id>: { opacity, color, tint_borders }`). |
| `widget-clocks` | map | Per-theme `<object type="clock" />` overrides keyed by clock ID (`<id>: { format, seconds, blink, font, date, date-font, align, color-token, timezone, label, show-timezone, label-pos }`). |
| `widget-plugins` | map | Per-theme `<object type="plugin" />` overrides keyed by plugin ID (`<id>: { <attr>: <value> }`). |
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

`tint_borders` defaults to `true` (extending HTML `tint` overlays onto border
glyphs of bordered `<body>`, `<tbody>`, and `<td>` containers); set
`tint_borders: false` to tint interiors only. Under `tints`, each lowercase
section ID maps to `{ opacity, color, tint_borders }` (`opacity` `0..=100`,
`color` token or literal, and per-ID `tint_borders` bool). Theme `tints.<id>`
values override matching HTML `tint` / `tint-opacity` / `tint-color`
attributes (so `tint="0%"` in HTML can be enabled or customized per theme;
see [layouts.md](layouts.md#valid-attributes)).

### `widget-clocks` Keys

Optional per-theme overrides for `<object type="clock" />` widgets, keyed by
lowercase clock `id` (defaults to `clock`, then `clock_2`, `clock_3`, … when
omitted in the layout). Any omitted key inherits the attribute on the matching
`<object type="clock" />` in the active HTML layout, falling back to built-in
defaults:

| Key | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `format` | string | `"24h"` | Time format (`"12h"` or `"24h"`). |
| `seconds` | bool | `true` | Show `:SS` seconds. |
| `blink` | bool | `true` | Blink `:` separators on odd seconds. |
| `font` | string | `"led"` | Any of the 9 big fonts (`system`, `mini`, `thin`, `retro`, `led`, `led-bold`, `block`, `compact`, `tall`) or 27 single-row Unicode font names/aliases (see [fonts.md](fonts.md#big-fonts); `retro` degrades to `thin` and Unicode styles to plain text on bare TTY without TTF; `7seg` maps to 4-row `led`). |
| `date` | bool | `false` | Show date line below clock digits. |
| `date-font` | string | `"plain"` | Independent single-row font for the date line: `"plain"` (aliases `"system"`, `"normal"`, `"default"`, `"none"`) or any of the 27 Unicode font names/aliases (see [fonts.md](fonts.md#unicode-fonts); degrades to plain text on bare TTY without TTF or if wider than the cell; `sup` omits commas). |
| `align` | string | `"left"` | Horizontal alignment (`left`, `center`, `right`, `start`, `end`). |
| `color-token` | string | `"accent"` | Layout/theme color token name (`accent`, `title`, `text`, etc.). |
| `timezone` | string | `"local"` | `local` / `auto`, fixed UTC offset (`UTC`, `GMT`, `Z`, `UTC-5`, `+05:30`, `-0500`, max `±14:00`), or IANA zone name (e.g., `America/New_York`, recommended for automatic DST transitions). |
| `label` | string | none | Optional custom clock label (e.g., `"Eastern"`, `"Tokyo HQ"`). |
| `show-timezone` | string | `"auto"` | `"auto"` (live DST-aware `(UTC±H[:MM])` and IANA place name when non-local `timezone` is set), `"true"` (always show), or `"false"` (hide). |
| `label-pos` | string | `"inline"` | Label placement: `"inline"`, `"top"` (`"above"`), `"bottom"` (`"below"`), `"left"`, `"right"`, `"start"`, or `"end"` (`start`/`end` mirror in RTL). |

<a id="widget-plugins"></a>
### `widget-plugins` Keys

Optional per-theme overrides for `<object type="plugin" />` HTML fragments,
keyed by lowercase plugin ID (for example, `otd`). Each entry is a map of
scalar attribute overrides (strings, numbers, or booleans) matching attributes
declared on the plugin fragment's root `<div>` wrapper—such as `height`,
`min-height`, `max-height`, `border`, `padding`, `align`, `token` /
`color-token`, `tint` / `tint-opacity`, `tint-color`, `tint-borders`,
`refresh`, `data-if`, or `data-<name>` plugin variables (delivered via
`{var:<name>}` and `BASHMENU_PLUGIN_<UPPER_SNAKE>` env vars). Sibling
`data-<name>-valid` metadata attributes declare `themeedit` UI constraints and
are ignored at runtime. Theme values take precedence over `<object>` overrides
and the HTML fragment's `<div>` defaults at render and execution time.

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
| `type` | string | Inferred | Primary background type: `"solid"` (alias `"none"`), `"image"`, or `"gradient"`. Inferred from `image`, `gradient`, and `enabled` when omitted. |
| `image` | string | — | Image path (supports macros). |
| `fallback_image` | string | Same image | Text-mode fallback when `type` is `"image"` on non-Kitty/non-`/dev/fb0` terminals: empty/`"same"` (render `image` in block mode), `"none"` (solid background), `"gradient"` (render `gradient`), or custom file path. |
| `gradient` | map | — | Two-color `GradientConfig` map used when `type` is `"gradient"` or `fallback_image` is `"gradient"`. |
| `opacity` | float | `0.35` | Blend factor (`0.0` to `1.0`). |
| `scaling` | string | `"cover"` | `cover`, `stretch`, `fit`, `center`, `tile`. |
| `clustering` | uint | `0` | Horizontal delta threshold (`0..128`). |
| `quantization` | uint | `1` | Color channel quantization (`>= 1`). |
| `mode` | string | `"halfblock"` | `"halfblock"`, `"quarterblock"` (alias `"quadrant"`), or `"auto"`. |
| `renderer` | string | `None` (full pixel) | `"pixel"`, `"ansi"`, or `"auto"` (case/whitespace-insensitive). Omitted/`"auto"`/`"pixel"` uses full-pixel rendering (Kitty Graphics Protocol or `/dev/fb0 -i`) when supported, falling back to ANSI block cells. `"ansi"` locks the wallpaper or gradient to ANSI character-cell rendering even on full-pixel-capable terminals (preserving dither/halftone/scanline aesthetics). Non-empty `settings.background.renderer` overrides theme `background.renderer`. |

#### `gradient` (`GradientConfig`) Keys

| Key | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `start` | string | `"#1e293b"` | Starting color (`#RRGGBB` hex or named color). |
| `end` | string | `"#0f172a"` | Ending color (`#RRGGBB` hex or named color). |
| `direction` | string | `"vertical"` | `"vertical"`, `"horizontal"`, `"diagonal"`, or `"radial"`. |
| `style` | string | `"smooth"` | `"smooth"`, `"dither"` (Floyd-Steinberg), `"halftone"` (ordered), or `"scanlines"`. |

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

<a id="theme-tokens"></a>
### Palette Tokens and Activity Overrides

- **Scalar tokens (single value):** `background`, `highlight_text`,
  `selected_tab_text`, `input_box_text`, `input_box_unfocused_text`.
- **Pair tokens (`[fg, bg]`):** `title`, `text`, `highlight`, `border`,
  `inner_border`, `divider`, `accent`, `selection`, `selected_tab`,
  `unselected_tab`, `input_box`, `input_box_unfocused`, `line_numbers`,
  `whitespace`, `shortcut_key`, `key_color`, `help_text`, `plugin`, `gutter`,
  `footer`, `window_close_button`, `scrollbar`, `shadow`, `modal_yes_button`,
  `modal_no_button`, `modal_cancel_button`, `toast_info`, `toast_warning`,
  `toast_error`.
- **Inheritance (`-1`):** A `-1` in a background slot (for example `[255, -1]`)
  keeps the container background transparent. Inside an activity override,
  `-1` or `[-1, -1]` inherits the base theme token.
- **Activity override sub-maps:** Place optional sub-maps inside a palette
  tier for `bashedit` (also supports `column_ruler`), `modals`, `menuedit`
  (supports `inner_border`), `toasts`, `themeedit` (supports `inner_border`),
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
| `leader_timeout_ms` | uint | `1500` (`5000` in shipped `defaults/shortcuts.yml`) | Chord timeout in ms (`0` = wait forever). |
| `show_leader_hint` | bool | `true` | Show which-key popup during leader wait (animates via `settings.modal_animation`). |
| `shortcuts` | list | `[]` | Ordered list of `ShortcutEntry` items. |

### `ShortcutEntry` Keys

| Key | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `key` | string | required | Direct combo (`F1`, `ctrl+g`) or `<leader> x`. |
| `description` | string | Auto | Label in gutter and leader popup. |
| `type` | string | `command` | `builtin`, `command`, `script`, `editor`, `toast`, `confirm`, `notebook`, `menu`, `message`/`popup`, `info`/`imarkdown`/`imh`/`ihtml`, `theme_selector`, `layout_picker`, `note_layout_picker`. |
| `action` | string | — | Command, built-in macro, or target path. |
| `command` / `script` / `file` | string | — | Explicit type-specific target aliases. |
| `title` / `message` / `prompt` | string | — | Modal or toast text overrides. |
| `start_dir` | string | — | Working directory for execution. |
| `execution_mode` | string | `console` | `console`, `kitty_console`, `streaming`, or `interactive`. |
| `window_percent` | uint | — | Floating modal size (`20..=100`). |
| `quiet` | bool | `false` | Suppress pause prompt in console mode. |
| `alt_buffer` | bool | `true` | Run in alternate screen buffer. |
| `tabstop` | uint | — | Tabstop when `type: editor`. |
| `timeout` | float | — | Duration in seconds when `type: toast`. |
| `enabled` | bool | `true` | Set `false` to disable without deleting. |
| `show_in_gutter` | bool | `true` (`false` in `shortcutedit`) | Set `false` to hide from help gutter; `<leader>` chords with `true` render as `[<L> <KEY>]`. |

### Built-In Action Macros (`type: builtin`)

When `type: builtin` is set, `action` accepts any of these 21 macros (and
omitting `description` auto-fills the localized label):

`{help}`, `{theme_picker}`, `{layout_picker}`, `{note_layout_picker}`,
`{mouse_settings}`, `{calculator}` (`{calc}` alias in menus), `{clock}`,
`{sync}`, `{text_editor}`, `{menu_editor}`, `{refresh}`, `{keys_toggle}`,
`{user_gutter}`, `{theme_editor}`, `{shortcut_editor}`, `{env}`, `{back}`,
`{select}`, `{toggle_gutter}`, `{export_config}`, `{import_config}`.

`defaults/shortcuts.yml` ships `<leader> s` bound to `{sync}` with
`enabled: false` and `show_in_gutter: false`.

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

<a id="notebooks"></a>
## 5. Folder-Based Markdown Notebooks (`notebooks/<Name>/`)

Each notebook is a folder under `{notebooks_dir}` (unified as
`<effective_config_dir>/notebooks` across standard, `--repo`, and `--local`
modes—for example, `defaults/notebooks/Notes/` or
`~/.config/bashmenu/notebooks/Notes/`).

### Notebooks Root vs. Direct Notebook Shortcut

- **Notebooks Root (`{notebooks_dir}`):** `defaults/bashmenu.mnu` points to
  `Notes [{notebooks_dir}]`. Opening the root directory automatically discovers
  and lists every non-hidden subfolder as a notebook (using `.notebook.yml`'s
  `title` if present, otherwise the directory name). **No loose `.md` notes go
  in the root `notebooks/` folder**—only notebook subfolders.
- **Direct shortcut (`{notebooks_dir}/Notes`):** Pointing a `type: notebook`
  menu item straight at a specific notebook folder still opens that notebook
  directly.
- **Nested subfolders:** Any notebook or subfolder can contain nested
  subfolders to any depth. Subfolders are pinned above notes, sorted with
  `#`-prefixed titles first and then case-insensitive ASCII alphabetical order.
- **Reserved names:** Hidden dotfiles (`.*`), `.`, `..`, `attachments/`
  (case-insensitive), and names containing `/`, `\`, or control characters are
  always skipped on scan and rejected on create or rename.

Directory layout:

```text
notebooks/
└── Notes/
    ├── .notebook.yml
    ├── welcome-to-bashmenu.md
    ├── keyboard-shortcuts.md
    ├── project-roadmap.md
    ├── .welcome-to-bashmenu.md.swp   # temporary edit swap dotfile
    ├── Work/                         # optional nested subfolder
    │   ├── .notebook.yml
    │   └── standup.md
    └── attachments/
        └── welcome-to-bashmenu/
            └── photo.png
```

### `.notebook.yml` (Optional Notebook Metadata)

If `.notebook.yml` is omitted or empty, BashMenu derives `title` from the
directory name (replacing `_` and `-` with spaces in Title Case) and defaults
`format` to `"markdown"` and `sort` to `"alpha"`.

```yaml
title: Notes
format: markdown
sort: alpha
```

| Key | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `title` | string | required | Display title of the notebook. |
| `format` | string | `"markdown"` | Default note format. |
| `sort` | string | `"alpha"` | Default sort order: `"alpha"`, `"created"`, or `"modified"`. |
| *(extra keys)* | any | — | Unknown/future metadata keys (for example, sync config) are preserved on save. |

### Note Files (`*.md`) and YAML Frontmatter

Each visible `.md` file (case-insensitive extension) inside a notebook or
subfolder represents one note. Dotfiles (`.*`), reserved `attachments/`
directories, and non-`.md` files are ignored as notes (non-reserved subfolders
appear above notes).

```markdown
---
id: 6d4f5a7e-1f62-4e1e-8c9a-100000000001
title: Welcome to BashMenu
created: 2026-01-01T00:00:00Z
modified: 2026-01-01T00:00:00Z
tags:
  - guide
  - linux
---

# Welcome to BashMenu

Write CommonMark Markdown notes here.
```

| Key | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `id` | string | UUID v4 | Stable UUID v4 assigned on create, rename, or first save. |
| `title` | string | `# Heading` / stem | Display title (preserves leading `#` for pin-to-top sorting). |
| `created` | string | OS time / UTC now | Immutable UTC ISO-8601 timestamp (`YYYY-MM-DDTHH:MM:SSZ`). |
| `modified` | string | OS time / UTC now | UTC ISO-8601 timestamp updated on content or metadata edits. |
| `tags` | list / string | omitted | YAML sequence of tags (omitted when empty; comma-separated strings also accepted on read). |
| `icon` | string | omitted | Optional leading icon or glyph. |
| `deleted_at` | string | omitted | Optional UTC ISO-8601 soft-delete tombstone timestamp (hidden from live listings). |
| *(extra keys)* | any | — | Foreign frontmatter keys (for example, Joplin or Obsidian fields) are preserved verbatim on save. |

### Drop-In Files, Pinning, Attachments, and Safety

- **Drop-in `.md` files:** Plain `.md` files without YAML frontmatter are read
  with zero disk writes. `title` falls back to the first ATX `# Heading`
  outside fenced code blocks (or the filename stem), and timestamps fall back
  read-only to OS metadata. On first edit and save in BashMenu, YAML
  frontmatter (`id`, `title`, `created`, `modified`) is prepended.
- **Malformed frontmatter guard:** Files with unparseable `---` frontmatter
  (or non-mapping YAML) load their raw content with a `frontmatter_error`;
  BashMenu refuses to double-wrap them on save, and `ymlcheck -n` reports the
  error.
- **Sorting and `#` pinning:** Notes whose title begins with `#` sort to the
  top in both `notebook.rs` and `notes-digest.sh`. Within pinned and unpinned
  groups, `alpha` sorts case-insensitive ASCII (`Aa–Zz`, `0–9`, symbols), while
  `created` and `modified` sort newest UTC ISO-8601 first (fractional seconds
  normalized; untimestamped notes follow alphabetically).
- **Slugs, renames, and `attachments/<note-slug>/`:** New filenames use clean
  lowercase ASCII dash-slugs (for example, `"# Testing Checklist"` becomes
  `testing-checklist.md`, adding `-2`, `-3`, … on collision). Renaming a note
  updates `title`, renames both the `.md` file and `attachments/<slug>/`, and
  rewrites `attachments/<old_slug>/` links in the note body while keeping `id`
  intact. Deleting a note removes its `.md` file and `attachments/<slug>/`.
  Relative attachment resolution blocks absolute paths, `..` traversal,
  escaping symlinks, and dangling symlinks.
- **Atomic writes and swap files:** Saves write to a unique same-directory
  temp file preserving existing Unix permissions, call `sync_all()`, and
  rename into place. Concurrent edit swap files live as dotfiles inside the
  notebook folder (`.<slug>.md.swp`).

### In-TUI Keybindings and Symlink Safety

- **In Notebooks Root (`{notebooks_dir}`):** `Ins` / `Alt+N` creates a new
  notebook, `Enter` opens it, `Alt+M` renames it, and `Del` / `Alt+D` deletes
  it (with a confirmation dialog showing recursive note and subfolder counts).
- **Inside a Notebook or Subfolder:** `Ins` / `Alt+N` creates a note, `Alt+F`
  creates a new subfolder, `Alt+M` smart-renames the selected note or
  subfolder, and `Del` / `Alt+D` smart-deletes the selected note or subfolder
  (with confirmation).
- **Symlink safety:** Deleting a symlinked notebook or subfolder unlinks only
  the symlink without touching the external target (recursive delete counts
  report `0` notes / `0` subfolders for a symlinked folder). Renaming a
  symlinked folder never overwrites `.notebook.yml` inside the target.

### Converting Legacy YAML Notebooks

BashMenu does not dual-read legacy `*.yml` notebooks. To convert legacy YAML
notebooks once, run the zero-dependency helper script:

```bash
defaults/scripts/yamlfoldermenuconvert.sh
# Or convert specific files:
defaults/scripts/yamlfoldermenuconvert.sh path/to/notes.yml
```

With no arguments, the script converts all `*.yml` / `*.yaml` files in
`~/.config/bashmenu/notebooks/` into `notebooks/<Title>/*.md` plus
`.notebook.yml`, backs up originals to `*.bak`, and updates
`{notebooks_dir}/notes.yml` references in `~/.config/bashmenu/bashmenu.mnu`
to `{notebooks_dir}` (saving a `.bak` copy first).

Validate a notebooks root or single notebook directory recursively with
`ymlcheck -n` (see [ymlcheck.md](ymlcheck.md)).

---

<a id="cheat-yml"></a>
## 6. `cheat.yml` (Cheatsheet Directory)

`cheat.yml` contains a single required key pointing to the root directory
of your local Markdown cheatsheets. Defaults to `"{config}/cheat"`, expanding
`{config}` / `{config_dir}` (the directory containing `cheat.yml`), `{home}`,
and leading `~`. When `{config}` or `{config_dir}` is used, `cheat`
auto-creates the directory if missing (unless `--no-save` is set).

```yaml
dir: "{config}/cheat"
```

For optional profile sync configuration (`sync.yml`, which is local-only and
never synced), see [bmserver.md](bmserver.md#sync-yml).

---

<a id="menu-layout-html"></a>
## 7. HTML Layouts (`layouts/*.html`)

BashMenu loads `.html` layout templates from the active `layouts/` folder
(`~/.config/bashmenu/layouts/`, `<cwd>/layouts/` under `--local`, or
`{dev_dir}/defaults/layouts/` under `--repo`), falling back to compiled-in
templates when a file is missing or invalid.

There are **22 layout families** in total: **7 application layouts**
(`menu.html`, `note-layout.html`, `menuedit.html`, `menuedit-inspector.html`,
`bashedit.html`, `themeedit.html`, `shortcutedit.html`) and **15 modal
layouts** (`modal.html` plus 14 specialized modal templates).

**Precedence:** `--layout <NAME>` (on `menuedit`, `shortcutedit`, `bashedit`,
and `themeedit`) overrides `settings.*_layout` in `bashmenu.yml`, which
overrides `theme.*_layout` in `bashmenu.themes`, which falls back to the
compiled-in template. Selecting `"[ default ] (inherit)"` in a layout picker
clears the override so the next tier takes over.

The `{layout}` and `{note_layout}` placeholders resolve to the active menu or
note layout name without `.html`, while `{layout_file}` and `{note_layout_file}`
resolve to their full file paths.

Modal slots on `<td>`, `<th>`, `<col>`, or an `<object>` inside a table cell
also support `scrollbar="true|false"` (for example,
`<td id="modal-body" scrollbar="false">` or
`<object type="modal-body" scrollbar="true" />`) to show or hide the modal
scrollbar. When omitted, `RadioModal`, `FilePickerModal`, `StreamOutputModal`,
`MessageModal`, and `TypePickerModal` default to `true`, while
`ThemePickerModal` defaults to `false`.

See the complete [HTML Layouts Reference (`layouts.md`)](layouts.md) for:

- Required `data-slot`, `<object type="..." />`, and `src="..."` markers for
  all 22 layout types.
- Valid HTML tags, attributes, nested `<td><table>...</table></td>` tables,
  `<object type="clock" />`, `<object type="banner" />`, and
  `<object type="spinner" />` widgets, and arbitrary extra HTML elements.
- `<hr length="window" />` outer-wall T-junction rules and border-aware
  `height="auto"` sizing.
- Validation with `ymlcheck -H <file.html>`.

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
| `{var:<name>}` | — | Read-only SPA parameter (`frontmatter vars:` < `<body data-*="...">` < `bashmenu.mnu` `vars:` / `--var KEY=VALUE`; auto-exposes the 6 known frontmatter keys `title`, `width`, `height`, `interactive`, `refresh`, and `refresh_action` synced with overrides except read-only `interactive`, without macro-expanding caller `title`; escape with `{{var:<name>}}`). |

### Semantic HTML Tags Supported in `[IMH]`

| Tag | Key Attributes | Purpose |
| :--- | :--- | :--- |
| `<section>` | `id`, `title`, `dir` (`ltr`/`rtl`) | Declares a single-page-app (SPA) page. |
| `<form>` | — | Groups interactive form controls. |
| `<input>` / `<textarea>` / `<button>` | `id`/`name`, `type`, `value`, `width`, `rows` | HTML equivalents of form control macros. |
| `<fieldset>` / `<legend>` | `align`, `dir` | Bordered group box with optional title. |
| `<row>` / `<col>` | `gap` (default `2`), `stack-below` (default `60`), `dir`, `width` (`auto`, `50%`, or fixed cols) | Responsive multi-column grid with auto-stacking. |
| `<p>` / `<div>` / `<center>` | `align`, `dir` | Single- or multi-line aligned and RTL/LTR containers (nested `dir` preserves outer `align`; wraps text, button rows, and single-line controls). |
| `<spinner>` | `style` | Inline animated monochrome spinner (`<spinner>`, `<spinner style="<style>" />`, `<spinner style="<style>">Label</spinner>`). |

### Reserved Script Blocks and UI-RPC

Define reusable script handlers using fenced blocks tagged with
`bashmenu-<lang>:id="<block_id>"` (for example, ```` ```bashmenu-bash:id="save" ````).
When executed, BashMenu exports:

- `BASHMENU_IPC_SOCK`: Unix domain socket path for live UI-RPC calls.
- `BASHMENU_BIN`: Path to the running `bashmenu` binary for `--ui-rpc-*`
  commands (`--ui-rpc-goto`, `--ui-rpc-set-content`, etc.).
- `BASHMENU_FORM_JSON`: JSON object containing all current form field
  values (`{"field_id": "value", ...}`).
- `BASHMENU_VARS_JSON`: JSON object containing all resolved `{var:<name>}`
  read-only SPA parameters.
- `BASHMENU_VAR_<UPPER_SNAKE>`: Individual NUL-stripped environment variables
  for each resolved `{var:<name>}` parameter.

Validate `[IMH]` documents and embedded scripts with `ymlcheck --imh` (see
[ymlcheck.md](ymlcheck.md)). For a complete runnable multi-page `[IMH]` form
example, see [imh.md](imh.md).
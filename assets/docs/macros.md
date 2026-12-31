# Macros, Placeholders, Glyphs & Formatting

<a id="index"></a>
## Index

- [← Documentation Index](index.md)
- [Dynamic Input Directives](#input-directives)
- [Picker Path Modifiers](#picker-modifiers)
- [System, Path & Built-In Placeholders](#placeholders)
- [Nerd Fonts & Emoji Icons (`{nf:...}`)](#nerd-fonts)
- [Console Tag BBCode Formatting](#bbcode)
- [Related Documentation](#related)

---

<a id="input-directives"></a>
## Dynamic Input Directives

Dynamic input directives open a popup dialog when a menu item or shortcut runs,
then substitute your answer into the command before execution.

For shell commands, substituted values are **POSIX single-quote escaped by
default** to prevent shell injection. Append `:raw` (for example,
`{param:raw}` or `{file_picker:raw}`) only when you intentionally want
unquoted word splitting. Non-shell targets such as `type: editor` file paths
are passed directly without shell quoting.

| Directive | Description | Key Attributes |
| :--- | :--- | :--- |
| `{param}` / `{prompt}` | Opens a single-line text input modal. Supports `{param:title="...":text="...":default="..."}` with `"`, `'`, or `` ` `` quotes (`{prompt}` is accepted as an alias in menu items). | `title`, `text` / `prompt`, `default`, `masked`, `:raw` |
| `{message:"..."}` | Displays a centered popup message modal with an **OK** button and `[X]` close button. Supports `{message:title="...":text="..."}` and `\n` breaks. | `title`, `text` |
| `{file_picker}` | Opens a visual file chooser dialog. | `title`, `start_dir`, `:path:<dir>`, `:raw` |
| `{file_picker_new}` / `{file_picker:new}` | File chooser that lets you create **new files** by pressing `n` or `N`. | `title`, `start_dir`, `:path:<dir>` |
| `{dir_picker}` | Opens a visual directory chooser dialog. | `title`, `start_dir`, `:path:<dir>`, `:raw` |
| `{dir_picker_new}` / `{dir_picker:new}` | Directory chooser that lets you create **new folders** by pressing `n` or `N`. | `title`, `start_dir`, `:path:<dir>` |
| `{date_picker}` | Opens the modular calendar date picker (`YYYY-MM-DD`). | `:mon`/`:sun`, `:adjacent`/`:no-adjacent`, `:raw` |
| `{time_picker}` | Opens the modular time spinner (default 12h `hh:mm AM/PM`). | `:24h`/`:12h`, `:seconds`/`:sec`/`:s`, `:raw` |
| `{datetime_picker}` | Opens the combined calendar + time picker (`YYYY-MM-DD <time>`). | `:24h`/`:12h`, `:seconds`/`:sec`/`:s`, `:mon`/`:sun`, `:adjacent`/`:no-adjacent`, `:raw` |

<a id="datetime-picker-modifiers"></a>
### Date & Time Picker Modifiers

`{date_picker}`, `{time_picker}`, and `{datetime_picker}` accept optional
colon-delimited flags in any order. Defaults are 12-hour AM/PM
(`hh:mm AM/PM`), Sunday-first weeks, no seconds, dimmed adjacent-month dates
enabled (toggle live with `o`), and POSIX single-quote shell escaping (escaped
double braces such as `{{date_picker}}` remain literal):

| Modifier | Aliases | Effect |
| :--- | :--- | :--- |
| `:24h` | `:24` | Start time spinner in 24-hour mode (`HH:MM`). |
| `:12h` | `:12` | Start time spinner in 12-hour AM/PM mode (default). |
| `:seconds` | `:sec`, `:s` | Show the seconds column initially (`:SS`). |
| `:mon` | `:monday` | Start calendar weeks on Monday. |
| `:sun` | `:sunday` | Start calendar weeks on Sunday (default). |
| `:adjacent` | `:adj` | Fill leading/trailing slots with dimmed adjacent-month dates (default). |
| `:no-adjacent` | `:no-adj`, `:noadjacent`, `:noadj` | Leave leading/trailing calendar slots blank. |
| `:raw` | — | Insert the value without POSIX single-quote escaping. |

```yaml
- Schedule Reminder:
    type: command
    command: echo "Scheduled for {datetime_picker:mon:24h:seconds}"
```

### Setting a Picker's Starting Folder

You can set the starting folder for `{file_picker}` or `{dir_picker}` in two
ways:

1. **Inline path syntax:** Put `:path:<dir>` (or `:<dir>`) inside the macro,
   such as `{file_picker:path:{config_dir}/assets/wallpapers}` or
   `{dir_picker:~/Projects}`. This overrides the item's `start_dir` property.
2. **Preceding path syntax:** Put a valid folder path directly before the
   macro, such as `"{templates_dir}/{file_picker}"` or
   `"/var/log/{file_picker}"`. BashMenu opens the picker in that folder without
   duplicating the prefix.

---

<a id="picker-modifiers"></a>
## Picker Path Modifiers

When passing a chosen file or folder to a command, you can extract just the
filename, extension, or parent folder using built-in modifiers.

Examples below assume you selected `/home/user/Pictures/wallpaper.png` (or
folder `/home/user/Pictures`):

| Macro | Result |
| :--- | :--- |
| `{file_picker}` | Full path (`/home/user/Pictures/wallpaper.png`) |
| `{file_picker:stem}` | Full path without extension (`/home/user/Pictures/wallpaper`) |
| `{file_picker:name}` | Filename with extension (`wallpaper.png`) |
| `{file_picker:base}` | Filename without extension (`wallpaper`) |
| `{file_picker:dir}` | Parent directory (`/home/user/Pictures`) |
| `{file_picker:ext}` | Extension with leading dot (`.png`, or empty if none) |
| `{dir_picker:name}` | Folder name only (`Pictures`) |
| `{dir_picker:dir}` / `{dir_picker:parent}` | Parent directory of the folder (`/home/user`) |

Modifiers also combine with creation mode and starting paths, such as
`{file_picker_new:path:~/notes:stem}`.

```yaml
- Convert Image To Wallpaper:
    type: command
    start_dir: '~/Pictures'
    command: >-
      convert "{file_picker:path:{config_dir}/assets/wallpapers}"
      -resize 80x48\! -blur 0x0.5 +dither -colors 16
      -scale 480x360\! "{file_picker:stem}.pixel.png"
```

---

<a id="placeholders"></a>
## System, Path & Built-In Placeholders

Placeholders expand automatically in menu labels, commands, status gutters,
plugins, modals, and `[IMH]` documents.

### User, System & Paths

| Placeholder | Value |
| :--- | :--- |
| `{user}` / `{username}` | Current system username. |
| `{host}` / `{hostname}` | System hostname. |
| `{user-mode}` | `"Root"` when running with root/sudo privileges, else `"User"`. |
| `{env:VAR_NAME}` | Value of environment variable `VAR_NAME`. |
| `{home}` | User home directory. |
| `{dev_dir}` / `{dev}` | Local Git repository root directory. |
| `{defaults_dir}` / `{defaults}` | Repository `defaults/` directory (`{dev_dir}/defaults`). |
| `{config_dir}` / `{config}` | Active config folder (`~/.config/bashmenu`, `{defaults_dir}` with `--repo`, or current directory with `--local`). |
| `{templates_dir}` / `{templates}` | `{config_dir}/templates`. |
| `{scripts_dir}` / `{scripts}` | `{config_dir}/scripts`. |
| `{layouts_dir}` / `{layouts}` | `{config_dir}/layouts`. |
| `{plugins_dir}` / `{plugins}` | `{config_dir}/plugins`. |
| `{imh_dir}` / `{imh}` | `{config_dir}/imh`. |
| `{assets_dir}` / `{assets}` | `{dev_dir}/assets` with `--repo`, or `{config_dir}/assets` in standard and `--local` modes. |
| `{plugin_dir}` | Inside plugin HTML fragments (`plugins/<name>/`): resolves safely to that plugin bundle's canonical directory (e.g., `{plugin:{plugin_dir}/weather.sh}`). |
| `{var:<name>}` | In HTML plugin `{plugin:...}` commands: resolves a `data-<name>` plugin variable with POSIX single-quote escaping (`''` if unset; precedence `widget-plugins.<id>` > `<object>` > `<div>`; also exported as `BASHMENU_PLUGIN_<UPPER_SNAKE>`). In `[IMH]` SPAs: read-only parameter (`frontmatter vars:` < `<body data-*="...">` < `bashmenu.mnu` `vars:` / `--var KEY=VALUE`; hyphens and underscores normalize identically; all 6 known frontmatter keys `title`, `width`, `height`, `interactive`, `refresh`, and `refresh_action` are auto-exposed and synced with caller overrides except read-only `interactive`, and caller `title` is never macro-expanded; exported as `BASHMENU_VARS_JSON` and `BASHMENU_VAR_<UPPER_SNAKE>`). |
| `{cache_dir}` / `{cache}` | Cache folder (`settings.cache_dir`, `$XDG_CACHE_HOME/bashmenu`, or `~/.cache/bashmenu`; also sets `$CACHE_DIR`). |
| `{notebooks_dir}` / `{notebooks}` | Notebooks folder (`{config_dir}/notebooks` across standard, `--repo`, and `--local` modes). |
| `{fonts_dir}` / `{fonts}` | Smartest existing user or system font directory (`$XDG_DATA_HOME/fonts` → `~/.local/share/fonts` → `~/.fonts` → `/usr/local/share/fonts` → `/usr/share/fonts` on Linux; `~/Library/Fonts` → `/Library/Fonts` on macOS; `%LOCALAPPDATA%\Microsoft\Windows\Fonts` → `%WINDIR%\Fonts` on Windows). Default starting folder for the custom font picker in `Linux Framebuffer Nerd Font`. |
| `{shortcuts_file}` / `{shortcuts}` | Path to active `shortcuts.yml`. |
| `{bashmenu_yml}`, `{bashmenu_mnu}`, `{bashmenu_themes}`, `{shortcuts_yml}`, `{cheat_yml}` | Full canonical paths to each loaded configuration file. |
| `{bashrc}`, `{bash_aliases}`, `{zshrc}`, `{profile}`, `{bash_profile}`, `{zprofile}`, `{shell_profile}` | Common shell profile paths. |
| `{vimrc}`, `{nanorc}`, `{powershell_profile}` | Editor and PowerShell profile paths. |
| `{prefix}`, `{termux_properties}`, `{termux_storage}` | Termux and system prefix paths. |
| `{appdata}`, `{userprofile}` | Windows `%APPDATA%` and `%USERPROFILE%` paths. |

### Live Status, Time, Theme & Display

| Placeholder | Value |
| :--- | :--- |
| `{date}` | Current date (`YYYY-MM-DD`). |
| `{time_12}`, `{time_12_short}`, `{time_24}`, `{time_24_short}` | Current time in 12-hour or 24-hour format (with or without seconds). |
| `{date_time_12}`, `{date_time_12_short}`, `{date_time_24}`, `{date_time_24_short}` | Combined date and time formats. |
| `{utc_seconds}` | Current UTC Unix timestamp in seconds. |
| `{battery}` | Battery percentage (e.g., `84%` or `N/A`). |
| `{battery_stat}` / `{battery_status}` | Charging state (`Charging`, `Discharging`, `Full`, or `N/A`). |
| `{localip}` | Primary outbound IPv4 address. |
| `{theme}` | Active color theme name from `bashmenu.yml`. |
| `{locale}` | Active interface locale code (e.g., `en_US`, `es_ES`). |
| `{layout}` | Active HTML layout name without `.html` (e.g., `menu`, `menu-top-status`). |
| `{layout_file}` | Full path to the active HTML layout file. |
| `{note_layout}` | Active HTML note layout name without `.html` (e.g., `note-layout`). |
| `{note_layout_file}` | Full path to the active HTML note layout file. |
| `{menu.title}`, `{menu.item}`, `{menu.data}`, `{menu.path}`, `{menu.shortcut}`, `{menu.index}`, `{menu.count}`, `{menu.depth}` | Dynamic menu state placeholders available inside `menu*.html` `<object type="banner" text="..." />` and static `<td>...</td>` cells (where `{locale.<key>}` and safe placeholders also expand, while `{command:...}` / `{cmd:...}` stay blocked). See [HTML Layouts Reference](layouts.md#layout-placeholders). |
| `{version}` | Application version string. |
| `{build}` | Compile-time build channel and short Git commit hash (e.g., `Weekly: 7fe8957`, `Nightly: 7fe8957`, `Testing: 7fe8957`, or `Dev: 7fe8957`). |
| `{color_mode}` | Detected terminal color depth (`3-bit (8 color)`, `16 color`, `256 color`, `truecolor`). |
| `{tty_mode}` | Session type (`pty`, `virtual console (tty)`, `serial console (tty)`, `system console`, or `non-tty`). |
| `{window_width}`, `{window_height}`, `{screen_width}` | Current live viewport width/height and full screen width in columns/rows (including inside static `menu*.html` cells). |
| `{divider}` | Themed horizontal rule line. |
| `{ascii:NNN}` | Character by decimal CP437 code (for example, `{ascii:168}` → `¿`). |

### Config Lookups, Directives & Escaping

| Placeholder | Behavior |
| :--- | :--- |
| `{app.<key.path>}` / `{<key.path>}` | Reads any key from `bashmenu.yml` (e.g., `{app.theme}`, `{settings.tabstop}`, `{user.postal_code}`). |
| `{command:cmd}` / `{cmd:cmd}` | Runs `cmd` in the system shell, trims trailing whitespace, and inserts stdout (30-second cache; cleared on `F5`). |
| `{installed:<name>}` | Live, uncached native executable check (direct path with `~`, or `PATH` lookup; `PATHEXT` on Windows), returning `true` or `false`. Works in `--local` mode and safe `F6` preview. |
| `{usergroup:user="<u>":group="<g>"}` | Live, uncached Unix primary and supplementary group membership check (`user=` optional, defaulting to current user), returning `true` or `false` (`false` on non-Unix). Works in `--local` mode and safe `F6` preview. |
| `{toast:SECS:"Msg"}` / `{toast:"Msg"}` | Shows a non-blocking toast notification for `SECS` seconds and expands to an empty string. |
| `{env}` / `{environment}` | Opens an environment overview table showing active config paths, version, theme, and layout. |
| `{info:<path>}` / `{imarkdown:<path>}` / `{imh:<path>}` / `{ihtml:<path>}` | Opens a Markdown or `[IMH]` document in a scrollable popup modal (supports YAML frontmatter `title`, `width`, `height`, `interactive`). `{command:...}` inside the document is blocked by default unless `:allow-commands` is appended (e.g., `{info:<path>:allow-commands}`); always blocked under `--local`. |
| `{menu: <path>}` | Opens an external `.mnu` file located anywhere on the system as a live submenu (supports nested placeholders like `{home}`, `{config_dir}`, `~`, and relative paths resolved against the active `.mnu` directory first; works in `bashmenu.mnu` and `shortcuts.yml`; enforces cycle detection and `settings.max_menu_depth`). |
| `{concat: "a": "b"}` | Joins two or more colon-separated strings or nested macros. |
| `{{placeholder}}` | Double-brace escape: renders literal `{placeholder}` without expanding it (e.g., `{{user}}` → `{user}`). |

<a id="conditional-boolean-modifiers"></a>
### Conditional Boolean Modifiers

Append `:if-true-text="..."` and/or `:if-false-text="..."` to any placeholder
that resolves to a boolean (`true`/`false`, `yes`/`no` case-insensitive, or
`1`/`0`), including `{installed:...}`, `{usergroup:...}`, `{settings.<bool>}`,
`{user.<key>}`, `{env:...}`, and `{command:...}` / `{cmd:...}` (respecting
`--local` and `--allow-commands` gating):

- **Order & pairing:** Provide either modifier alone, or both together in
  either order, separated by `:`.
- **Quoting & nesting:** Values accept `"..."`, `'...'`, or `` `...` ``
  quotes, preserve colons, spaces, `\n`, and `\t`, and expand nested
  placeholders only in the matching branch.
- **Command exit-code fallback:** For `{command:...}` and `{cmd:...}`,
  explicit boolean stdout (`true`/`false`, `yes`/`no`, `1`/`0`,
  case-insensitive) still takes precedence. When stdout is not a recognized
  boolean string (for example, a file path or empty output), BashMenu falls back
  to the command's exit status: exit code `0` evaluates as true and non-zero
  evaluates as false.
- **Fallback behavior:** Omitting the matching modifier preserves the original
  evaluated string (boolean text or trimmed command stdout); pass
  `:if-true-text=""` or `:if-false-text=""` for blank output. For non-command
  placeholders, non-boolean values pass through unchanged.

```text
{installed:git:if-true-text="Installed":if-false-text="Run: sudo apt install git"}
{installed:git:if-true-text="":if-false-text="Missing"}
{command:which bm:if-true-text="Installed":if-false-text="Missing"}
{command:echo false:if-true-text="Yes":if-false-text="No"}
```

### Built-In Action Macros

Use these in `shortcuts.yml` (`type: builtin`) or `bashmenu.mnu` (`type: builtin`):

| Macro | Action |
| :--- | :--- |
| `{help}` | Open contextual help modal. |
| `{theme_picker}` | Open the interactive theme selector modal. |
| `{layout_picker}` | Open the HTML menu layout picker modal. |
| `{note_layout_picker}` | Open the HTML note layout picker modal. |
| `{mouse_settings}` | Open the Linux TTY mouse and touchpad settings modal. |
| `{calculator}` | Open the built-in popup calculator (`{calc}` alias in menus). |
| `{clock}` | Open the built-in Clock, Stopwatch, and Countdown Timer modal. |
| `{text_editor}` | Launch `bashedit` text editor. |
| `{menu_editor}` | Launch `menuedit` menu editor. |
| `{refresh}` | Refresh menu, plugins, and command cache. |
| `{keys_toggle}` | Toggle menu shortcut hints. |
| `{user_gutter}` | Toggle user-configured status gutter. |
| `{theme_editor}` | Launch `themeedit` theme editor. |
| `{shortcut_editor}` | Launch `shortcutedit` keyboard shortcut editor. |
| `{env}` | Open the environment overview modal. |
| `{back}` | Return to the parent menu. |
| `{select}` | Activate the highlighted menu item. |
| `{toggle_gutter}` | Expand or collapse the bottom help gutter. |
| `{export_config}` | Open a Save-As picker to export the active config folder as a `.zip` bundle. |
| `{import_config}` | Open a file picker to import a `.zip` config bundle and live-reload. |

---

<a id="nerd-fonts"></a>
## Nerd Fonts & Emoji Icons (`{nf:...}`)

BashMenu resolves icons automatically based on your terminal capabilities and
`settings.use_nerd_fonts` in `bashmenu.yml`:

```text
{nf:[ascii-fallback]:[nerd-font-hex]:[emoji-glyph]}
```

### Resolution Order

1. **Emoji glyph:** Used if the terminal supports Unicode,
   `settings.use_nerd_fonts` is `true`, and an emoji is provided.
2. **Nerd Font hex code point:** Used if `settings.use_nerd_fonts` is `true`
   and a valid hex code is provided (e.g., `#f0a4`, `$f059f`, or `0xef09`).
3. **ASCII fallback character:** Used if Nerd Fonts are disabled or no glyph is
   set (e.g., `{nf:>}` → `>`).
4. **Empty string:** Used if all three slots are empty.

### 4-Column Icon Slot Alignment

Every menu icon occupies an exact **4-column** slot (`visible_width + padding
= 4`) so menu labels always line up vertically:

- 2-column emoji (e.g., `🚀`): 2 columns + 2 spaces.
- 1-column Nerd Font or ASCII symbol (e.g., `⚙`, `#`): 1 column + 3 spaces.
- No icon: 4 spaces.

Unicode variation selectors (`\ufe0f`, `\ufe0e`) are stripped before measuring
width so terminal emulators agree with the layout engine. Theme selection
indicators (`indicator:` in `bashmenu.themes`) use the same `{nf:...}` syntax.

---

<a id="bbcode"></a>
## Console Tag BBCode Formatting

You can style text inline inside menu labels, titles, headers, status gutters,
prompts, and static HTML layout cells using nested BBCode-style tags.

### Style & Color Tags

| Tag | Effect |
| :--- | :--- |
| `[b]...[/b]` / `[bold]...[/bold]` | **Bold** text. |
| `[i]...[/i]` / `[italic]...[/italic]` | *Italic* text. |
| `[u]...[/u]` / `[underline]...[/underline]` | Underlined text. |
| `[dim]...[/dim]` | Dimmed contrast. |
| `[s]...[/s]` / `[strike]...[/strike]` | Strikethrough text. |
| `[reverse]...[/reverse]` / `[reversed]` / `[invert]` | Swaps foreground and background colors. |
| `[color=<c>]...[/color]` / `[fg=<c>]...[/fg]` / `[<c>]...[/<c>]` | Sets foreground color `<c>`. |
| `[bg=<c>]...[/bg]` / `[on <c>]...[/on]` | Sets background color `<c>`. |
| `[font=<name>]...[/font]` / `[ufont=<name>]...[/ufont]` | Applies a single-codepoint Unicode font style (27 styles; see below). |
| `[spinner]` / `[spinner=<style>]` / `[spinner style="<style>"]` / `[spinner=<style>]Label[/spinner]` | Renders an animated monochrome spinner frame (default `braille`; see note below). |
| `[/]` | Resets all active styles, colors, and Unicode font. |

<a id="unicode-fonts"></a>
### Unicode Font Styles (`[font=<name>]` / `<font face="<name>">`)

BashMenu supports **27 single-codepoint Unicode font styles** (no combining
marks) in BBCode (`[font=<name>]...[/font]` or `[ufont=<name>]...[/ufont]`,
closing with `[/font]`, `[/ufont]`, or `[/]`) and in HTML layouts/plugins via
`<font face="<name>">...</font>` (also accepts `name=` or `font=`) or
`font="<name>"` / `unicode-font="<name>"` attributes. Names are
case-insensitive and normalize `_` to `-`:

**Legacy Computing font coverage:** BashMenu bundles the SIL OFL 1.1 fonts
**`BabelStonePseudographica`** and **`FairfaxHD`** under `defaults/fonts/` to
cover Unicode 13.0–17.0 `Symbols for Legacy Computing` (`U+1FB00–U+1FBFF`) and
`Symbols for Legacy Computing Supplement` (`U+1CC00–U+1CEBF`), including:

- **Outlined / Hollow Latin (`outlined`):** `A–Z` / `a–z` (`U+1CCD6–U+1CCEF`)
  and `0–9` (`U+1CCF0–U+1CCF9`).
- **7-Segment / LCD Digits (`segmented`):** `0–9` (`U+1FBF0–U+1FBF9`).
- **Large Type Pieces (`retro` 3-row big font):** `U+1CE1A–U+1CE50` (used by
  `{clock}`, `<object type="clock" />`, and `<object type="banner" />`; see
  [widgets.md](widgets.md#big-font-engine)).

| Group | Canonical Name | Aliases |
| :--- | :--- | :--- |
| Math Alphanumeric (13) | `serif-bold` | `serifbold`, `math-bold` |
| | `serif-italic` | `serifitalic`, `math-italic` |
| | `serif-bold-italic` | `serifbolditalic`, `bold-italic`, `bolditalic` |
| | `sans` | `sans-serif`, `sansserif` |
| | `sans-bold` | `sansbold` |
| | `sans-italic` | `sansitalic` |
| | `sans-bold-italic` | `sansbolditalic` |
| | `script` | `cursive`, `calligraphy` |
| | `script-bold` | `scriptbold`, `cursive-bold`, `cursivebold` |
| | `fraktur` | `gothic`, `blackletter` |
| | `fraktur-bold` | `frakturbold`, `gothic-bold`, `gothicbold` |
| | `double` | `double-struck`, `doublestruck`, `blackboard`, `outline` |
| | `mono` | `monospace`, `typewriter` |
| Stylized & Fun (12) | `wide` | `fullwidth`, `full-width`, `vaporwave` |
| | `smallcaps` | `small-caps`, `sc` |
| | `sup` | `super`, `superscript` |
| | `sub` | `subscript` |
| | `circled` | `bubble` |
| | `bubble-dark` | `circled-dark`, `circleddark`, `bubbledark`, `neg-circled` |
| | `squared` | `box` |
| | `squared-dark` | `squareddark`, `box-dark`, `boxdark`, `neg-squared` |
| | `paren` | `parenthesized` |
| | `flip` | `upside-down`, `upsidedown`, `inverted` |
| | `braille` | — |
| | `runic` | `runes`, `futhark`, `elder-futhark` |
| Legacy Computing (2) | `outlined` | `hollow`, `retro-outline`, `retro-outlined` |
| | `segmented` | `lcd`, `seven-seg`, `sevenseg`, `7seg` *(note: in `<object type="clock\|banner" font="7seg">`, `7seg` maps to 4-row `led`)* |

- **Width & direction:** `wide` characters measure as double terminal columns
  and `flip` reverses character and nested span order; `visible_text_len()` and
  `truncate_to_width()` account for both.
- **Mismatched closes:** `[/font]` / `[/ufont]` pops only the nearest font
  layer without discarding inner style tags such as `[b]`.
- **Bare-TTY auto-fallback:** On bare Linux virtual consoles (`TERM=linux`)
  without `/dev/fb0` TTF rendering active, tags strip cleanly to plain ASCII.
  Full Unicode renders in GUI terminals and `/dev/fb0` mode.
- **Subscript coverage:** Unicode defines no single-codepoint subscript glyphs
  for `b`, `c`, `d`, `f`, `g`, `q`, `w`, `y`, or `z`; `sub` leaves those
  letters as plain ASCII.
- **`/dev/fb0` wide/fullwidth fallback:** In framebuffer mode, fullwidth ASCII
  characters (`U+FF01..=U+FF5E`) fall back to horizontally centered ASCII
  glyphs in both TrueType and 8×16 bitmap modes, and ideographic space
  (`U+3000`) renders blank (underlined when underlined).
- **Bundled `fontconfig` fallbacks:** On Linux/BSD, `install.sh` (and
  `bm --update`) symlinks
  `${XDG_DATA_HOME:-$HOME/.local/share}/fonts/bashmenu` ->
  `~/.config/bashmenu/fonts` and runs `fc-cache -f` (`.deb` packages symlink
  `/usr/share/fonts/truetype/bashmenu` -> `/usr/share/bashmenu/defaults/fonts`
  with `fc-cache -f` in `postinst`/`postrm`). GUI terminals automatically gain
  bundled `JuliaMono`, `JetBrainsMonoNerdFontMono`, `BabelStonePseudographica`,
  and `FairfaxHD` fallbacks (covering all 27 Unicode font styles plus Unicode
  13.0–17.0 Legacy Computing blocks `U+1FB00–U+1FBFF` and `U+1CC00–U+1CEBF`,
  including Large Type Pieces `U+1CE1A–U+1CE50`)
  without manual font edits; `/dev/fb0` uses `bm-kitty --font` > explicit
  `settings.framebuffer_font` > `BASHMENU_FB_FONT` > auto-discovered Nerd Font
  with up to 4 Unicode/Math/Legacy fallbacks (`JuliaMono-Regular`,
  `BabelStonePseudographica`, `FairfaxHD`, plus system fallbacks).

### Supported Color Values (`<c>`)

- **Named ANSI colors (case-insensitive):** `black`, `red`, `green`, `yellow`,
  `blue`, `magenta`, `purple`, `cyan`, `white`, `reset`, `default`, `gray`,
  `grey`, `darkgray`, `darkgrey`, plus `bright_*` / `light*` variants (for
  example, `bright_cyan`, `lightred`).
- **24-bit TrueColor hex:** 6-digit `#RRGGBB` (e.g., `[color=#ff5555]alert[/]`)
  or compact 3-digit `#RGB` (e.g., `[#bd9]mint[/]`).

### Formatting Notes

- **Nesting:** Tags can be nested freely (for example,
  `[b]Status: [color=cyan]OK[/color][/b]`).
- **Width safety:** Padding, alignment, and marquee slicing strip BBCode tags
  before measuring column widths.
- **Escaping:** Prefix a bracket with a backslash (`\[b]`, `\[red]`) to print
  literal bracketed text, or set `no_formatting: true` on a menu item to
  disable BBCode parsing for that item.
- **Static HTML layout cells:** In `layouts/*.html`, static cells
  (`<td>...</td>`, `<p>...</p>`, etc.) also support BBCode tags (including
  `[font=<name>]`) and inline HTML tags (`<b>`/`<strong>`, `<i>`/`<em>`,
  `<u>`, `<s>`/`<del>`/`<strike>`, `<font face|name|font="<name>">`), plus
  `font="<name>"` / `unicode-font="<name>"` attributes, stripping tags when
  measuring visible width (see [HTML Layouts Reference](layouts.md#valid-tags)).
- **Inline spinners (`[spinner]`):** Works in menu titles/items, status
  gutters, plugin outputs, and `[IMH]` documents (the event loop ticks at the
  spinner frame interval only while a spinner is active). Omitting the style
  (`[spinner]`) uses `braille`; Unicode styles fall back to `ascii` on bare
  Linux TTYs without `/dev/fb0` TTF (see
  [bashmenu.md — Spinners](bashmenu.md#spinner)). A single space is inserted
  automatically before non-whitespace, non-tag, non-punctuation label text
  (so `[spinner=clock]Loading[/spinner]` renders with a space, while
  `([spinner=ascii])` does not). Closing `[/spinner]` is optional.

---

<a id="related"></a>
## Related Documentation

- [index.md — Documentation Index](index.md)
- [schema.md — Configuration & Menu Schemas](schema.md)
- [imh.md — Interactive Markdown/HTML (`[IMH]`)](imh.md)
- [plugins-and-scripts.md — Scripts, Templates & Plugins](plugins-and-scripts.md)

# bashmenu

<a id="index"></a>
## Index

- [← Documentation Index](index.md)
- [Overview](#overview)
- [Command-Line Options](#cli-options)
- [Navigation and Mouse Controls](#navigation)
- [Execution Modes and Modals](#execution-modes)
- [Standalone `bm-kitty` Terminal Emulator](#bm-kitty)
- [Built-In Calculator (`--calc`)](#calculator)
- [Built-In Clock & Timer (`--clock`)](#clock)
- [Built-In Date & Time Pickers](#datetime-pickers)
- [Standalone Loading Spinner (`--spinner`)](#spinner)
- [Macros and Placeholders](#macros)
- [Exporting and Importing Configuration](#bundle-export-import)
- [Profile Sync (`bmserver`)](#profile-sync)
- [Interactive Markdown/HTML (`[IMH]`)](#imh)
- [Building from Source](#building-from-source)
- [Updating In-Place (`--update`)](#self-update)
- [Kitty Graphics Protocol Wallpapers](#kitty-wallpapers)
- [Linux Console: Framebuffer (`--image`) & TTY Mouse](#framebuffer)
- [Related Configuration Files](#related-files)

---

<a id="overview"></a>
## Overview

`bashmenu` is the main terminal user interface (TUI) menu launcher for
BashMenu. It displays hierarchical menus from `bashmenu.mnu`, runs shell
commands and scripts, renders background plugins, and opens companion tools
(`bashedit`, `menuedit`, `themeedit`, `shortcutedit`, `bmpager`, and `bm-kitty`).

![Main menu preview](../images/main-menu.png)

```bash
bashmenu
```

You can also launch it with the `bm` symlink created by the installer.

---

<a id="cli-options"></a>
## Command-Line Options

| Flag | Value | Description |
| :--- | :--- | :--- |
| `-m`, `--menu` | `<FILE>` | Path to menu definition file. |
| `-c`, `--config` | `<FILE>` | Path to configuration file. |
| `-t`, `--theme` | `<NAME>` | Override the active theme name. |
| `-s`, `--shortcuts` | `<FILE>` | Path to custom shortcuts file. |
| `--local` | — | Load and save configs in current directory. |
| `-r`, `--repo` | — | Load configs from repository `defaults/`. |
| `--no-config` | — | Start with in-memory defaults and `[ default ]` theme. |
| `-N`, `--no-save` | — | Load configs normally, but block all saves in `bashmenu` and child apps. |
| `--export` | `<FILE>` | Export active config folder to a `.zip` bundle and exit. |
| `--import` | `<FILE>` | Import a `.zip` bundle into the active config folder and exit. |
| `-y`, `--yes` | — | Auto-confirm overwrite prompts (such as `--import` or `--sync-init` initial merge), and skip interactive prompts during `--update` (including staged-update review). |
| `--sync-init` | `<URL>` | Pair active config directory with a `bmserver` instance and run initial sync. |
| `--sync-code` | `<CODE>` | With `--sync-init`: one-time 6-digit pairing code (omit to prompt interactively). |
| `--device-name` | `<NAME>` | With `--sync-init`: custom device label (defaults to system hostname). |
| `--sync` | — | Synchronize active config directory with the configured `bmserver`. |
| `--sync-status` | — | Preview pending sync actions (dry-run) without modifying local or remote files. |
| `-i`, `--image` | — | Draw wallpaper via Linux framebuffer. |
| `-l`, `--locale` | `<CODE>` | Override active locale (e.g., `es_ES`). |
| `--imarkdown` | `<FILE>` | Run an `[IMH]` document standalone. |
| `--imh` | `<FILE>` | Alias for `--imarkdown`. |
| `--allow-commands` | — | With `--imarkdown`/`--imh`: allow `{command:...}` / `{cmd:...}` execution (blocked under `--local`). |
| `--var` | `<KEY=VALUE>` | With `--imarkdown`/`--imh`: pass repeatable read-only `{var:<name>}` parameter overrides. |
| `--calc`, `--calculator` | — | Launch the built-in popup calculator directly. |
| `--clock` | — | Launch the built-in Clock, Stopwatch, and Timer modal directly. |
| `--date-picker` | — | Launch the Date Picker on `/dev/tty` and print `YYYY-MM-DD` to stdout (exit `1` on cancel). |
| `--time-picker` | — | Launch the Time Picker on `/dev/tty` and print selected time to stdout (exit `1` on cancel). |
| `--datetime-picker` | — | Launch the Date & Time Picker on `/dev/tty` and print selection to stdout (exit `1` on cancel). |
| `--24h` | — | With `--time-picker` / `--datetime-picker`: start in 24-hour mode (`HH:MM`; default 12h AM/PM). |
| `--seconds` | — | With `--time-picker` / `--datetime-picker`: show the seconds column initially. |
| `--monday-first` | — | With `--date-picker` / `--datetime-picker`: start calendar weeks on Monday (default Sunday). |
| `--adjacent-days` | — | With `--date-picker` / `--datetime-picker`: fill leading/trailing calendar slots with dimmed adjacent-month dates (default: enabled). |
| `--no-adjacent-days` | — | With `--date-picker` / `--datetime-picker`: leave leading/trailing calendar slots blank. |
| `--spinner` | `<LABEL>` | Run command after `--` with an animated loading spinner on `stderr` and exit with its status code. |
| `--style` | `<STYLE>` | With `--spinner`: style override (`braille`, `dots`, `arc`, `quarter`, `bounce`, `blocks`, `clock`, `moon`, `ascii`). |
| `--success` | `<TEXT>` | With `--spinner`: message printed to TTY `stderr` on exit `0`. |
| `--fail` | `<TEXT>` | With `--spinner`: message printed to TTY `stderr` on non-zero exit. |
| `--` | `<CMD...>` | With `--spinner`: command and arguments to run. |
| `--update` | — | Update BashMenu-RS in-place (auto-detects install mode). |
| `--weekly`, `--stable` | — | With `--update`: pull latest stable release (default). |
| `--nightly` | — | With `--update`: pull rolling `nightly` pre-release (`dev`). |
| `--testing` | — | With `--update`: pull rolling `testing` pre-release (`exp`). |
| `--update-version` | `<TAG>` | With `--update`: install specific tag (e.g., `v0.1.16`). |
| `--merge`, `--merge-menu` | — | With `--update`: interactively merge `bashmenu.mnu`. |
| `--update-menu` | — | With `--update`: replace `bashmenu.mnu` (`.bak` saved). |
| `--update-scripts` | — | With `--update`: install updated scripts (`.bak` if modified). |
| `--update-layouts` | — | With `--update`: install updated layouts (`.bak` if modified). |
| `--update-plugins` | — | With `--update`: install updated plugins (`.bak` if modified). |
| `--update-templates` | — | With `--update`: install updated templates (`.bak` if modified). |
| `--update-imh` | — | With `--update`: install updated IMH docs (`.bak` if modified). |
| `--update-fonts` | — | With `--update`: install updated bundled fonts into `~/.config/bashmenu/fonts` (`.bak` if modified). |
| `--force-binary` | — | With `--update`: switch git-clone install to binaries. |
| `-h`, `--help` | — | Print help information and exit. |
| `-V`, `--version` | — | Print version and build channel (`<version> \| Weekly\|Nightly\|Testing\|Dev: <sha>`) and exit. |

---

<a id="navigation"></a>
## Navigation and Mouse Controls

- Use `Up` and `Down` arrows (or mouse click/scroll) to highlight an item.
- **Directional submenu navigation** (inline submenus, linked external menus,
  and notebooks all display a `»` chevron in LTR or `«` in RTL):
  - **Vertical LTR:** `Right` enters a child menu or notebook; `Left` pops
    back to the parent submenu (no-op at root).
  - **Vertical RTL (`dir="rtl"`):** Mirrored — `Left` enters matching `«`,
    and `Right` pops back.
  - **Horizontal Carousel (`scroll="horizontal-carousel"`):** `Left`/`Right`
    move between items, `Down` enters child menus, and `Up` pops back (no-op
    at root).
- Press `Enter` or click an item to run it.
- Press `Esc` to return to the parent menu or exit from the root menu.
- Press `<Ctrl+Space>` (default `<leader>` key) to open the chord overlay.
- Press `F1` through `F9` for default built-in actions defined in
  `shortcuts.yml` (note: `F7` **Configure Status Gutter** saves the template
  directly to the active theme's `status_gutter` key in `bashmenu.themes`,
  falling back to `bashmenu.yml` only for the built-in `[ default ]` theme;
  setting `""` hides the gutter for that theme).
- **Notebook & Notebooks Root controls:**
  - **In Notebooks Root (`{notebooks_dir}`):** Lists all non-hidden notebook
    subfolders automatically (no loose notes in the root folder). Press `Ins` /
    `Alt+N` to create a notebook, `Enter` to open it, `Alt+M` to rename it, or
    `Del` / `Alt+D` to delete it (confirmation shows recursive note/subfolder
    counts). Pointing a menu item directly at `{notebooks_dir}/Notes` also
    works as a direct shortcut.
  - **Inside a Notebook or Subfolder:** Nested subfolders appear pinned above
    notes (`#`-pinned first, then case-insensitive ASCII alpha). Press `Ins` /
    `Alt+N` to create a note, `Alt+F` to create a subfolder, `Alt+M` to
    smart-rename the selected note or subfolder, or `Del` / `Alt+D` to
    smart-delete it with confirmation. Deleting a symlinked folder unlinks only
    the symlink without removing the external target, and renaming one does not
    modify `.notebook.yml` inside the target.

![Preview of leader key modal](../images/leader-modal.png)

---

<a id="execution-modes"></a>
## Execution Modes and Modals

Menu items run in one of four modes:

- **Console (`console`):** Suspends the TUI and runs in the terminal (using
  an alternate buffer unless `alt_buffer: false`).
- **bm-kitty Console (`kitty_console`):** Passes through natively with zero
  overhead on **Kitty**, **Ghostty**, and **WezTerm**, or automatically wraps
  execution in the `/dev/fb0` Kitty Graphics Protocol terminal engine on bare
  Linux TTYs. On `/dev/fb0`, `bm-kitty` resolves the child PTY `$TERM` against
  installed terminfo (`xterm-kitty` -> `xterm-256color` -> `xterm`) while
  keeping `COLORTERM=truecolor`, `TERM_PROGRAM=bm-kitty`, and active Kitty APC
  replies. It also honors DEC Private Mode `?2026` synchronized output (with a
  `250ms` safety timeout) so animated frames swap atomically without black
  flashes. See [Standalone `bm-kitty` Terminal Emulator](#bm-kitty) for full
  CLI flags and scrollback controls.
- **Streaming (`streaming`):** Streams command output inside a floating
  modal window above the menu.
- **Interactive (`interactive`):** Runs inside a floating pseudo-terminal
  (PTY) with VT100 terminal emulation for interactive programs (`exec_mode:
  interactive`, `execution_mode: interactive`, or `floating: true`). On
  Unix, the child PTY environment sets `TERM=xterm-256color` and
  `COLORTERM=truecolor` so tools such as `chafa` (`terminal_radar.sh`),
  `btop`, and `bat` emit 24-bit TrueColor output even when `bashmenu` is
  running on a bare Linux TTY (`/dev/fb0`).

Built-in modals include confirmation prompts, text inputs, file/directory
pickers, radio lists, toggles, notebooks, theme and layout pickers, a
3-mode popup calculator, a popup clock/stopwatch/timer, modular date/time
pickers, and toast notifications.

You can customize animations in `bashmenu.yml` or **Options & Settings**:

- **Modal animations (`settings.modal_animation`):** `zoom` (default),
  `explode` (implodes from screen edges on open, explodes outward on close),
  `crt`, `drop`, `vortex`, `glitch`, and `none`. All animated effects move and
  draw real modal content on both open and close, and also animate the
  `<leader>` key chord popup (including `Esc`/click cancel, chord match,
  timeout, and opening another modal).
- **Screen transitions (`settings.transition`):** `fade`, `curtain`,
  `dissolve`, `matrix`, `slide_left`, `slide_right`, `blinds`, `iris`,
  `wipedown`, `shatter`, `vortex`, `crt`, `glitch`, `instant`, and `none`.

Passing `-N` or `--no-save` exports `BASHMENU_NO_SAVE=1` to child apps and
blocks all writes to disk (configs, menus, themes, shortcuts, notebooks,
editor files, cheatsheet config, and `.zip` export/import) with
`Saving is disabled (--no-save mode active).`, letting you test changes in
memory.

![Preview of toasts and a floating modal](../images/toasts-modal.png)

---

<a id="bm-kitty"></a>
## Standalone `bm-kitty` Terminal Emulator

`bm-kitty` runs either as a standalone Linux `/dev/fb0` framebuffer terminal
emulator or as a transparent Unix PTY shortcut proxy on desktop terminals
(**Kitty**, **Ghostty**, **WezTerm**, etc.) and SSH sessions (falling back to
plain passthrough when shortcuts are disabled or stdin/stdout is not a TTY).

```bash
# Launch interactive $SHELL (or /bin/bash) with global leader chords
bm-kitty

# Launch a specific program with custom scrollback and shortcuts disabled
bm-kitty --scrollback 4000 --no-shortcuts terminal-browser https://example.com
```

### CLI Options

| Flag | Default | Description |
| :--- | :--- | :--- |
| `--font <FONT>` | `bashmenu.yml` | Override `/dev/fb0` TrueType/Nerd Font selection. |
| `-c`, `--config <FILE>` | `~/.config/bashmenu/bashmenu.yml` | Path to `bashmenu.yml` (font and TTY mouse settings). |
| `--shortcuts <FILE>` | `~/.config/bashmenu/shortcuts.yml` | Path to `shortcuts.yml` for global leader-key chords. |
| `--no-shortcuts` | `false` | Disable global leader-key shortcut interception. |
| `--scrollback <N>` | `2000` | Normal-screen scrollback lines retained (`0` disables). |
| `[COMMAND] [ARGS...]` | `$SHELL` / `/bin/bash` | Command to run; defaults to an interactive shell. |
| `-V`, `--version` | — | Print version and build channel and exit. |

### Desktop & SSH PTY Shortcut Proxy

On Unix desktop terminals and SSH sessions (when shortcuts are enabled and
both `stdin` and `stdout` are TTYs), `bm-kitty` wraps the child command in a
transparent PTY proxy:

- **Host fidelity:** Preserves host `TERM`, `TERM_PROGRAM`, and window/pixel
  dimensions (`TIOCGWINSZ` / `TIOCSWINSZ`), streaming all non-leader bytes
  verbatim without altering mouse sequences, bracketed paste, or terminal query
  replies.
- **CSI-u & legacy leader chords:** Intercepts your configured leader key
  (default `Ctrl+Space`) in both legacy VT and Kitty/Ghostty CSI-u formats
  (ignoring CSI-u `:2u` repeat / `:3u` release events while pending so key
  release never triggers double-tap), supports double-tap passthrough, displays
  a bottom hint bar, and pauses/buffers up to 4 MiB of child stdout while a
  shortcut runs.

### Framebuffer Terminal Emulator Features (`/dev/fb0`)

- **Scrollback history:** Press `Shift+PgUp` / `Shift+PgDn` or use the mouse
  wheel to scroll normal-screen history. A top-right
  `SCROLL -N/M` badge shows the offset; pressing a normal key snaps back to the
  live bottom.
- **Visible block cursor:** Draws the cursor directly on `/dev/fb0`, honoring
  DECTCEM (`?25h` / `?25l`), and hides it while scrolled back.
- **Image isolation & clipping:** Separates Kitty Graphics placements between
  the normal shell screen and full-screen alternate-screen apps, and clips
  normal-screen images cleanly as output scrolls.
- **Fast redraws & clean job control:** Uses incremental dirty-row `/dev/fb0`
  repaints, resets job-control signals in `pre_exec`, resets input modes on
  `DECSTR` / `RIS` / alt-screen exit, and forwards `Event::Resize` via
  `TIOCSWINSZ`.
- **Global `shortcuts.yml` leader chords:** Intercepts your configured leader
  key (default `Ctrl+Space`) to launch suite tools (`bashmenu`, `bashedit`,
  `bmpager`, `menuedit`, `themeedit`, `shortcutedit`, `--calc`, `--clock`, or
  shell/IMH shortcuts) and returns cleanly to your shell prompt. Double-tap the
  leader key to pass it straight through to the running app. Interactive
  BashMenu-only prompt macros (`{param}`, `{file_picker}`, `{dir_picker}`) are
  skipped.

---

<a id="calculator"></a>
## Built-In Calculator (`--calc` / `{calculator}`)

Launch the built-in popup calculator directly from the CLI with
`bashmenu --calc` (or `--calculator`), or bind `{calculator}` (`{calc}` alias in
menus) in `bashmenu.mnu` or `shortcuts.yml`. Press `Tab` (or click a mode tab)
to switch between three modes:

- **Standard mode:** Order-of-operations expression evaluator with parentheses
  and scientific notation, mixed fractions (e.g. `1 2/3 + 5 5/16` auto-formats
  to `6 47/48`) plus an `[ X/Y ]` (`f`) fraction/decimal toggle, repeated
  `Enter`/`=` operation replay, double-`AC` (`Delete`) history clear, memory
  (`MC`/`MR`/`M+`/`M-`), a 4-line clickable paper tape, arrow-key + numpad +
  mouse support, and `Ctrl+C` clipboard copy.
- **Programmer mode (`Tab`):** 64-bit integer math with live simultaneous
  `HEX`/`DEC`/`OCT`/`BIN` readouts, bitwise operators (`&`, `|`, `^`, `~`,
  `<<`, `>>`), and base switching via arrows, `[` / `]`, `Alt+H`/`D`/`O`/`B`,
  or mouse clicks.
- **Convert mode (`Tab`):** Text encoding (`TXT` <-> `HEX`, `BIN`, `OCT`,
  `DEC`, `Base64`), six unit categories (`Length`, `Weight`, `Temp`, `Volume`,
  `Data` `KB`/`KiB`, `Speed`) with unit swap (`s` / `Alt+S`), and **Ratio**
  (`A : B = C : D` solver with fractions like `1/4` and simplified `A:B`).

Customize its layout via `defaults/layouts/modal-calculator.html`
(`settings.calculator_layout`, `theme.calculator_layout`, or **Calculator
Layout** in `themeedit`).

---

<a id="clock"></a>
## Built-In Clock & Timer (`--clock` / `{clock}`)

Launch the built-in Clock, Stopwatch, and Countdown Timer directly from the
CLI with `bashmenu --clock`, bind `{clock}` in `bashmenu.mnu` or
`shortcuts.yml`, or click an `<object type="clock" />` widget in a custom menu
layout. Press `Tab` / `Shift+Tab` (or click a tab) to switch modes:

- **Clock mode:** Displays live big-digit time with blinking colons and the
  current date. Press `t` (or click `[ T: 12h ]` / `[ T: 24h ]`) to toggle
  12-hour/24-hour format, and `s` (or `[ S: Sec ON ]` / `[ S: Sec OFF ]`) to
  toggle seconds.
- **Stopwatch mode:** Centisecond split timer (`MM:SS.cc` / `H:MM:SS.cc`).
  Press `Space` or `Enter` (or click `[ Start ]` / `[ Pause ]`) to start or
  pause, `l` (`[ L: Lap ]`) to record a lap split, `r` or `Delete`
  (`[ R: Reset ]`) to reset, and `Up` / `Down` or the mouse wheel to scroll
  recorded laps.
- **Timer mode:** Countdown timer (default 5 minutes, up to `99:59:59`). Click
  quick presets (`[ 1m ]`–`[ 30m ]`), type digits `0`–`9` while paused for
  custom `HHMMSS` entry (e.g., `500` for `05:00`, `Backspace` to edit), or
  adjust with `Up`/`Down`/`+`/`-` (±1m) and `Left`/`Right` (±10s). Press
  `Space` or `Enter` to start or pause, and `r` or `Delete` to reset.
- **Global controls & background persistence:** Press `b` (forward) or `B`
  (backward) to cycle through 20 clock font styles: the 9 built-in fonts
  (`system`, `mini`, `thin`, `retro`, `led`, `led-bold`, `block`, `compact`,
  `tall`) plus 11 digit-capable Unicode styles (`double`, `wide`, `serif-bold`,
  `sup`, `sub`, `circled`, `bubble-dark` / alias `circled-dark`, `flip`,
  `braille`, `outlined`, `segmented`). On bare Linux TTYs without `/dev/fb0`
  TTF, `retro` degrades to `thin` and Unicode styles degrade to plain text.
  In `sup` and `sub` clocks, time separators render as inline-sized `˙`
  (`U+02D9`) or `.` instead of oversized `:`, and `sup` date lines omit commas
  (layout clocks can also style the date line independently with `date-font`;
  see [widgets.md](widgets.md#clock-object)).
  All 27 Unicode font styles are accepted in HTML layouts and
  `bashmenu.themes` (full tables in [fonts.md](fonts.md#big-fonts)). Press `Ctrl+C` or `c` to copy the active readout to the
  clipboard, and `Esc` or `q` (or `[X]`) to close the modal. Active
  stopwatches and timers keep running in the background and display a live
  status gutter badge (`SW MM:SS` or `TMR MM:SS`).
- **Timer completion alerts:** When a countdown hits zero, BashMenu shows a
  toast notification, alternates the status gutter badge between `TMR DONE!`
  and `TMR 00:00`, and switches the modal button to `[ Dismiss ]` (dismiss with
  `Space`, `Enter`, `r`, `Delete`, or click). Unless muted with `m` or
  `[ M:Mute ]` (vs. `[ M:Snd ]`), it also emits ASCII BEL (`\x07`) and either:
  - **Over SSH:** Sends an OSC desktop notification (`OSC 99` for Kitty,
    `OSC 9` for iTerm2, Apple Terminal, and Windows Terminal, or `OSC 777` for
    WezTerm and other xterm-compatible terminals; skipped inside `tmux`,
    `TERM=linux`, or `TERM=dumb`).
  - **Locally:** Plays a chime on local speakers in a background thread
    (`pw-play` / `paplay` / `canberra-gtk-play` / `aplay` on Linux, `afplay` on
    macOS, or PowerShell beep on Windows).
  - **While child processes are active:** When `bashmenu` blocks on a
    companion tool or child process (`bmpager` F1 help, `bashedit`,
    `themeedit`, `menuedit`, `shortcutedit`, external note editor, idle
    screensavers, external shell commands, or `bm-kitty` on TTY / `/dev/fb0`),
    a scoped background sleeper (`BackgroundTimerAlarmGuard`) fires local
    speaker chimes and non-TTY Linux GUI `notify-send` alerts (when `$DISPLAY`
    or `$WAYLAND_DISPLAY` is set) right on time without writing escape
    sequences to the child's TTY or `/dev/fb0`. Returning to `bashmenu` shows
    the `Timer complete!` toast and flashing `TMR DONE!` badge without
    double-chiming; over SSH, `\x07` and OSC desktop notifications wait until
    `bashmenu` reclaims the TTY.

Customize its layout via `defaults/layouts/modal-clock.html` (default `74×23`
with `display` height `8`, fitting all 9 built-in fonts natively including
`tall` and 12-hour `12:34:56 PM`; `settings.clock_layout`, `theme.clock_layout`,
or **Clock Layout** in `themeedit`).

---

<a id="datetime-pickers"></a>
## Built-In Date & Time Pickers

Three layout-driven modal pickers (`DatePickerModal`, `TimePickerModal`, and
`DateTimePickerModal`) are built from the reusable `CalendarWidget` and
`TimeWidget` components (`crates/bashmenu-tui/src/modals/datetime/`). Run them
standalone from the shell or embed `{date_picker}`, `{time_picker}`, and
`{datetime_picker}` in `.mnu` actions:

```bash
# Capture clean selections in shell scripts (exit 1 on cancel)
selected_date=$(bm --date-picker --monday-first)
selected_time=$(bm --time-picker --24h --seconds)
selected_dt=$(bm --datetime-picker)
```

- **Clean stdout capture:** Standalone pickers draw the TUI on `/dev/tty`
  (falling back to `stderr`) so stdout receives only the selected value with no
  ANSI escape sequences. Confirming exits `0`; pressing `Esc`, `q`, `Ctrl+C`,
  `Ctrl+Q`, or clicking `[X]` exits `1`.
- **Defaults & formats:** Defaults to 12-hour AM/PM (`hh:mm AM/PM`),
  Sunday-first weeks, no seconds column, and dimmed adjacent-month dates. Date
  values format as `YYYY-MM-DD`; 24-hour times format as `HH:MM` (or `HH:MM:SS`
  with `--seconds`).
- **Date controls:** Arrow keys or `h`/`j`/`k`/`l` move by day or week,
  `PgUp`/`PgDn` or `[`/`]` step months, `{`/`}` step years, `Home`/`End` jump
  to month bounds, `t` jumps to today, `w` toggles Sunday/Monday start, `o`
  (`o:Adj`) toggles dimmed previous/next-month dates (clicking one jumps to
  that date), and clicking `<`/`>` or scrolling the mouse wheel changes months.
- **Time controls:** Arrow keys or `h`/`l` switch columns and `j`/`k` step
  values, digits `0`–`9` enter numbers directly, `a`/`p` or `Space` set AM/PM,
  `f` toggles 12h/24h, `s` toggles seconds, `n` jumps to now, and clicking
  `▲`/`▼` or scrolling adjusts columns.
- **Combined picker:** Press `Tab` / `Shift+Tab` (or click a panel) to switch
  focus between the calendar and time spinner. Shortcuts `f`, `s`, `w`, and `o`
  work from either panel.
- **Custom layouts:** Override `defaults/layouts/modal-datepicker.html`,
  `modal-timepicker.html`, or `modal-datetimepicker.html` via
  `settings.datepicker_layout`, `settings.timepicker_layout`, or
  `settings.datetimepicker_layout` (or matching theme keys / **Layouts:** in
  `themeedit`).

---

<a id="spinner"></a>
## Standalone Loading Spinner (`--spinner`)

Run any command with a monochrome animated loading spinner on `stderr` while
preserving its exact exit status and keeping `stdout` clean for pipes:

```bash
bashmenu --spinner "Installing packages..." --style arc \
  --success "Install complete" --fail "Install failed" -- sleep 2
```

### Spinner Styles (9 Monochrome)

| Style | Frames | Interval | Bare-TTY Fallback |
| :--- | :--- | :--- | :--- |
| `braille` *(default)* | `⠋ ⠙ ⠹ ⠸ ⠼ ⠴ ⠦ ⠧ ⠇ ⠏` | 80ms | `ascii` |
| `dots` | `●○○`, `○●○`, `○○●`, `○●○` | 140ms | `ascii` |
| `arc` | `◜ ◠ ◝ ◞ ◡ ◟` | 100ms | `ascii` |
| `quarter` | `◐ ◓ ◑ ◒` | 120ms | `ascii` |
| `bounce` | `[=   ]` .. `[   =]` (pure ASCII) | 100ms | stays `bounce` |
| `blocks` | `▖ ▘ ▝ ▗` | 120ms | `ascii` |
| `clock` | `◴ ◷ ◶ ◵` | 120ms | `ascii` |
| `moon` | `○ ◔ ◑ ◕ ● ◕ ◑ ◔` | 130ms | `ascii` |
| `ascii` | `\| / - \` (pure ASCII) | 100ms | stays `ascii` |

On bare Linux virtual consoles (`TERM=linux`) when `/dev/fb0` TTF rendering is
inactive, the 7 Unicode styles fall back to `ascii` (`| / - \`).

### Behavior & Exit Codes

- **Style precedence:** `--style` > active `theme.spinner_style` >
  `settings.spinner_style` > `braille`. Invalid CLI `--style` exits `2`;
  invalid config or theme values fall back (`ymlcheck -c` and `ymlcheck -t`
  validate both keys).
- **TTY & `stderr` handling:** Animates on `stderr` only when `stderr` is a
  TTY, hiding the cursor and clearing the line on exit (instant commands skip
  cursor hiding). Stays completely silent when `stderr` is piped or
  redirected. Child `stderr` is inherited so interactive prompts (such as
  `sudo`) still work; concurrent child `stderr` output may interleave with
  the spinner line.
- **Completion messages:** When `stderr` is a TTY, `--success <TEXT>` prints
  `✓ <TEXT>` (`[+] <TEXT>` on bare-TTY ASCII fallback) on exit `0`, and
  `--fail <TEXT>` prints `✗ <TEXT>` (`[!] <TEXT>`) on non-zero exit.
- **Single-line labels:** Carriage returns and newlines in `<LABEL>` are
  converted to spaces and trimmed so `\r\x1b[2K` always clears the line.
- **Exit codes:** Returns the child's exact exit code; `2` for missing
  `-- <CMD>` or unknown `--style`; `127` if command not found; `126` if
  permission denied; and `128 + sig` on Unix `SIGINT`/`SIGTERM`/`SIGHUP`
  (forwards the signal and waits up to 1 second for cleanup before killing
  the child).

### Automatic In-App, Inline & Layout Spinners

The same `spinner_style` powers automatic busy indicators and inline spinners
with zero wrapper code:

- **Uncached plugins:** When an HTML layout plugin has no cached output yet and
  runs in the background, it shows `<spinner> Loading...`.
- **Plugin refresh (`F5` / periodic):** Cached output stays visible while an
  animated `<spinner>` frame prefixes `settings.status_gutter` (when set).
- **IMH busy states:** Active in-place `type="action"` runs show
  `<spinner> Running...` and background `refresh:` ticks show
  `<spinner> Refreshing...` in the modal title bar.
- **`cheat -w` web fetches:** Shows an animated `stderr` spinner
  (`Fetching https://cheat.sh/...`) on TTYs while `curl` runs, restoring the
  cursor cleanly on `Ctrl+C` (see [cheat.md](cheat.md#web-lookups)).
- **Inline & layout markup:** Use BBCode `[spinner]`, `[spinner=<style>]`,
  `[spinner style="<style>"]`, or `[spinner=<style>]Label[/spinner]` (see
  [macros.md](macros.md#bbcode)), inline HTML `<spinner>` (see
  [imh.md](imh.md#html-frontend)), or `<object type="spinner" ... />` in HTML
  layouts (see [widgets.md](widgets.md#spinner-object)).
- **0% idle CPU:** The event loop only ticks at the spinner frame interval while
  a spinner is actively in-flight or visible on screen.

---

<a id="macros"></a>
## Macros and Placeholders

`bashmenu` expands dynamic placeholders inside commands, labels, and file
paths:

- **Paths & Environment:** `{home}`, `{config_dir}`, `{defaults_dir}`,
  `{scripts_dir}`, `{templates_dir}`, `{layouts_dir}`, `{plugins_dir}`,
  `{imh_dir}`, `{assets_dir}`, `{dev_dir}`, `{version}`, `{build}`,
  `{env:VAR}`
- **Configuration:** `{theme}`, `{layout}`, `{layout_file}`,
  `{note_layout}`, `{note_layout_file}`, `{app.<key>}`, `{settings.<key>}`,
  `{user.<key>}`
- **Live System Checks:** `{installed:<name>}`,
  `{usergroup:user="<u>":group="<g>"}`
- **Conditional Boolean Text:** Append `:if-true-text="..."` and/or
  `:if-false-text="..."` to boolean placeholders (`true`/`false`, `yes`/`no`,
  `1`/`0`) or `{command:...}` / `{cmd:...}` (which fall back to exit code
  `0`/non-zero on non-boolean output) to map them to custom text (see
  [Macros Reference](macros.md#conditional-boolean-modifiers))
- **Interactive Prompts & Actions:** `{param:...}`, `{file_picker:...}`,
  `{dir_picker:...}`, `{date_picker:...}`, `{time_picker:...}`,
  `{datetime_picker:...}`, `{message:...}`, `{toast:...}`, `{theme_picker}`,
  `{layout_picker}`, `{note_layout_picker}`, `{mouse_settings}`,
  `{calculator}` (`{calc}`), `{clock}`, `{sync}`, `{export_config}`,
  `{import_config}`
- **Glyphs & Escaping:** `{nf:<char>:<hex>:<emoji>}`, `{ascii:<NNN>}`, and
  `{{literal}}` to output literal braces.

---

<a id="bundle-export-import"></a>
## Exporting and Importing Configuration

You can back up or transfer your active configuration directory (YAML
configs, themes, menus, shortcuts, `layouts/`, `plugins/`, `scripts/`,
`templates/`, `imh/`, `notebooks/`, `wallpapers/`, `locales/`, and personal
dictionary) as a standard `.zip` archive.

- **From the command line:** Run `bashmenu --export backup.zip` to package
  your active config directory (honors `--local` and `--repo`; incompatible
  with `--no-config`). Run `bashmenu --import backup.zip` (add `-y` / `--yes`
  to skip the overwrite prompt) to restore it.
- **From the menu:** Open **Options & Settings** and select **Export
  Configuration (.zip)...** or **Import Configuration (.zip)...**, or bind
  `{export_config}` / `{import_config}` as `type: builtin` actions.

Export skips `.git`, `*.swp`, and `*.bak` files, writes a `manifest.json`
metadata file, and preserves Unix `+x` executable permissions on scripts. You
can open the `.zip` archive in your file explorer to inspect, edit, add, or
remove files before importing.

Import rejects unsafe paths (such as `..` path traversal) and unrelated
`.zip` archives, asks you to confirm before overwriting existing files,
preserves `+x` script permissions, and live-reloads your active config,
themes, menus, and layouts inside the TUI. Both `--export` and `--import` are
blocked when `--no-save` (`-N`) is active.

---

<a id="profile-sync"></a>
## Profile Sync (`bmserver`)

When `<config_dir>/sync.yml` is configured via `bm --sync-init <URL>`,
`bashmenu` syncs your active config directory (`bashmenu.yml`, `*.mnu`,
`bashmenu.themes`, `shortcuts.yml`, `cheat.yml` + `cheat/`, `layouts/`,
`notebooks/`, `plugins/`, `scripts/`, `templates/`, and `imh/`) against a
self-hosted `bmserver` daemon (default port `2274`):

```bash
bm --sync-init http://homelab.ts.net:2274
bm --sync-status
bm --sync
```

- **TUI background sync:** Runs non-blocking on startup (`sync_on_startup`),
  periodically (`auto_sync_interval_secs`), and 3 seconds after note edits
  (`sync_on_save`), hot-reloading changed local files automatically. Disabled
  under `--no-save`, `--no-config`, `--repo`, standalone pickers,
  `--imarkdown`/`--imh`, `--calc`, and `--clock`.
- **Manual trigger (`{sync}`):** Shipped as `<leader> s` in
  `defaults/shortcuts.yml` (`enabled: false`, `show_in_gutter: false`).
- **Badges & safety:** Status gutter shows `Syncing…`, `Synced`, sticky
  `Sync: !N`, or `Offline`. Notebook deletions write `deleted_at` tombstones
  (failing safe if `sync.yml` is malformed); conflicts save `.conflict-<ts>`
  copies; remotely deleted non-notebook files move to
  `~/.cache/bashmenu/sync-trash/`.

See [bmserver.md](bmserver.md) for daemon setup, init templates, TLS,
Tailscale, and full `sync.yml` options.

---

<a id="imh"></a>
## Interactive Markdown/HTML (`[IMH]`)

You can run standalone interactive forms and multi-page wizards directly
from the command line:

```bash
bashmenu --imh ./wizard.md
bashmenu --imh --allow-commands ./wizard.md
bashmenu --imh --var proc_limit=12 --var proc_sort=mem ./wizard.md
```

`{command:...}` / `{cmd:...}` placeholders inside `[IMH]` and `{info:...}`
files are blocked by default. Pass `--allow-commands` (or append
`:allow-commands` on `{info:...}`, `{imh:...}`, or `{imarkdown:...}`) to opt
in; `--local` mode always blocks `{command:...}`. Pass repeatable
`--var KEY=VALUE` flags (or a `vars:` map on the menu item) to override
read-only `{var:<name>}` defaults declared in frontmatter or
`<body data-*="...">`. Validate `[IMH]` documents and embedded scripts with
`ymlcheck --imh`. For the complete guide and specification, see
[imh.md](imh.md) and [schema.md](schema.md#imh-schema).

---

<a id="building-from-source"></a>
## Building from Source

To compile and install all workspace binaries locally from a Git clone, you
need:

- **Rust toolchain (1.80+ recommended):** Install via
  [rustup.rs](https://rustup.rs).
- **C compiler and linker toolchain:** Required by Cargo when building native
  dependencies from source:
  - **Debian / Ubuntu:** `sudo apt install build-essential`
  - **Arch Linux:** `sudo pacman -S base-devel`
  - **Fedora / RHEL:** `sudo dnf install gcc` (or
    `sudo dnf groupinstall "Development Tools"` / `@development-tools`)
  - **macOS:** Xcode Command Line Tools (`xcode-select --install`)
  - **Windows:** MSVC C++ Build Tools (via Visual Studio Build Tools)

Clone the repository and run the installer:

```bash
git clone https://github.com/HappyAmos/bashmenu-rs.git
cd bashmenu-rs
./install.sh
```

`./install.sh` builds all ten workspace binaries in release mode and
installs them to `~/.local/bin` (or `/usr/local/bin` as root). When creating a
fresh `bashmenu.yml` (or during `--overwrite`), it infers `user.units` from the
system locale (`LC_ALL`/`LC_MEASUREMENT`/`LANG` territory `US`/`LR`/`MM` ->
`imperial`; otherwise `metric`). Afterward, it
scans `# DEPENDENCIES:` headers across `defaults/scripts/*.sh` and
`defaults/plugins/*/*.sh`, displays a `[+]` / `[!]` summary (with "used by"
attribution), and prompts individually (`[y/N]`) to install missing tools
via the detected package manager (`termux-pkg`, `apt-get`, `dnf`, `pacman`,
`zypper`, `apk`, `brew`, `freebsd-pkg`, `pkg_add`, or `xbps-install`, using
root, `sudo`, or `doas` when needed and running `apt-get update` once on
Debian/Ubuntu). Pass `--no-deps` to skip the runtime dependency check and
wizard (`--binaries-only` also skips it automatically, and non-interactive
sessions print a manual install command without prompting). Pass
`--binaries-only` when updating from source to keep user configs untouched,
or `--nothin` (`--no-lto`) to disable thin LTO for faster local builds.

Before printing the final `BashMenu-RS Successfully Installed!` banner
(including with `--binaries-only` or `bm --update --force-binary`),
`install.sh` checks `~/.config/bashmenu/<dir>/.updates/` across `scripts`,
`templates`, `layouts`, `plugins`, `imh`, and `fonts`. If any staged upstream
files exist in an interactive terminal without `-y` / `--yes`, it prompts
per file with `[y/N/d]` (default **No**): press `d` to view `diff -u`
(binary files are skipped automatically so text files such as `OFL.txt`
still diff), `y` to back up modified or untracked files (and readable
symlink targets) to `.bak`, install the update (preserving `+x` on `*.sh`),
update `.upstream-hashes`, clean up empty `.updates/` folders, and refresh
`fc-cache` on Linux/BSD when a font changes, or `n` / Enter to keep your
current copy and leave the staged file in `.updates/`. Non-interactive runs
and `-y` / `--yes` skip the prompt automatically.

---

<a id="self-update"></a>
## Updating In-Place (`--update`)

Run `bashmenu --update` (or `bm --update`) to refresh binaries, assets,
locales, and the manual page without touching your personal configuration files
(`bashmenu.yml`, `bashmenu.mnu`, `bashmenu.themes`, `shortcuts.yml`,
`cheat.yml`, or notebooks).

- **Stable / weekly channel (default):** `bm --update` or
  `bm --update --weekly` (alias `--stable`) installs the latest stable
  release.
- **Nightly channel:** `bm --update --nightly` installs the rolling `nightly`
  pre-release (fetches `get.sh` from `dev`).
- **Testing channel:** `bm --update --testing` installs the manually dispatched
  rolling `testing` pre-release (`x86_64-unknown-linux-musl`, built from `exp`
  or `dev` via `.github/workflows/testing.yml`; fetches `get.sh` from `exp`).
  Pass `--force-binary` (`bm --update --testing --force-binary`) when
  switching from a git-clone install.
- **Specific tag:** `bm --update --update-version vX.Y.Z` installs a pinned
  release tag.
- **Menu, script, layout, plugin, template, IMH & font updates:** Pass `--merge`
  (or `--merge-menu`) to interactively merge new default menu entries into
  `bashmenu.mnu`, or `--update-menu` to replace `bashmenu.mnu` with the latest
  template (saving a `.bak` backup first). Pass `--update-scripts`,
  `--update-layouts`, `--update-plugins`, `--update-templates`, `--update-imh`,
  or `--update-fonts` to install staged upstream updates into
  `~/.config/bashmenu/{scripts,layouts,plugins,templates,imh,fonts}/` (saving a
  `.bak` backup if a local copy was modified or untracked, setting `+x` on
  `*.sh` inside `plugins/`; otherwise pending changes are staged under
  `.updates/` via `.upstream-hashes` without overwriting your files, including
  during `--binaries-only`). In interactive terminals, `install.sh` reviews
  staged `.updates/` files per file (`[y/N/d]`, default **No**) before the
  final summary banner, supporting `diff -u` (`d`, skipping binaries while
  still diffing text files like `OFL.txt`), `.bak` backups and install (`y`,
  including `fc-cache` refresh for updated fonts on Linux/BSD), or keeping
  your copy staged (`n` / Enter). Non-interactive runs (such as piped
  `curl ... | sh`) and `-y` / `--yes` skip confirmation and staged-update
  review prompts automatically.

`bashmenu` automatically detects how it was installed so it does not clobber
local checkouts or fight system package managers:

1. **Debian packages (`dpkg` / `apt`):** On Linux, if the binary is under
   `/usr/bin` and owned by `dpkg -S`, `bm --update` exits cleanly and reminds
   you to update with `apt` or a newer `.deb` package.
2. **Installer provenance (`.install-meta`):** `install.sh` records
   `~/.config/bashmenu/.install-meta` (`mode=binary`, `mode=git` with
   `repo_dir`, or `mode=source`). For `mode=git`, `bm --update` runs
   `git pull --ff-only` in `repo_dir` and rebuilds with
   `./install.sh --binaries-only` (or `--merge` / `--update-menu`). Pass
   `--force-binary` to override git-clone detection and switch to pre-built
   release binaries via `get.sh`.

When running `get.sh` or `install.sh` directly, `install.sh --binaries-only`,
`install.sh --update-scripts`, `install.sh --update-layouts`,
`install.sh --update-plugins`, `install.sh --update-templates`,
`install.sh --update-imh`, `install.sh --update-fonts`, and `get.sh --weekly` /
`--stable`, `--nightly`, `--testing`, `--binaries-only`, `--update-scripts`,
`--update-layouts`, `--update-plugins`, `--update-templates`, `--update-imh`,
and `--update-fonts` expose the same update behavior.
`get.sh` automatically retries transient network or CDN failures (`curl --retry
3 --retry-delay 2`, `wget --tries=3 --waitretry=2`).

---

<a id="kitty-wallpapers"></a>
## Kitty Graphics Protocol Wallpapers

When running in **Kitty**, **Ghostty**, or **WezTerm**, `bashmenu` renders
configured wallpapers (`settings.background` or theme `background`) at full
pixel resolution behind the TUI text layer instead of using half-block or
quarter-block characters.

- **Auto-detection:** Checks `KITTY_WINDOW_ID`, `GHOSTTY_RESOURCES_DIR`,
  `TERM`, and `TERM_PROGRAM`. It is skipped on bare Linux virtual consoles,
  where `/dev/fb0` takes precedence.
- **Layered rendering:** Uploads an opacity-blended PNG image at
  `z = -1073741825` (`< INT32_MIN / 2`). Menu cells using `Color::Reset`
  stay transparent over the wallpaper, while modals, toasts, and highlight
  bars keep solid, opaque backgrounds on top.
- **Caching and lifecycle:** Images are cached by terminal cell size, pixel
  dimensions, theme background color, scaling mode, and opacity, re-synced
  automatically after terminal resize or maximize, and cleared automatically
  when suspending for child commands or exiting.
- **Opt-out:** Export `BASHMENU_KITTY_GRAPHICS_DISABLE=1` to disable Kitty
  Graphics rendering globally, or set `renderer: ansi` under a theme's or
  `settings.background` config to lock that wallpaper or gradient to ANSI
  half-block or quarter-block rendering (clearing any active pixel image).

---

<a id="framebuffer"></a>
## Linux Console: Framebuffer (`--image`) & TTY Mouse

On a Linux virtual console (TTY), pass `-i` / `--image` (or set
`settings.framebuffer` in `bashmenu.yml`) to render full-resolution
TrueColor wallpapers directly to `/dev/fb0`. When switching away from and
back to the Linux virtual console (for example, `tty1` → `tty7` → `tty1`),
`bashmenu` automatically detects the VT return—as well as system suspend/resume
(`CLOCK_BOOTTIME - CLOCK_MONOTONIC` jump >= `1000ms`), ACPI lid open
(`/proc/acpi/button/lid/*/state`), DRM DPMS `On` transitions
(`/sys/class/drm/*/dpms`), and framebuffer power state recovery
(`/sys/class/graphics/<fb>/state`), polled every `250ms` while active on the
VT—and repaints `/dev/fb0` without requiring `F5`. Set `settings.framebuffer_font` (or `BASHMENU_FB_FONT`) to load a TrueType or
OpenType font on `/dev/fb0`—including bundled SIL OFL 1.1 families under
`defaults/fonts/` (`JetBrainsMonoNerdFontMono/`, `JuliaMono/`,
`BabelStonePseudographica/`, and `FairfaxHD/`, where the latter two cover
Unicode 13.0–17.0 `Symbols for Legacy Computing` `U+1FB00–U+1FBFF` and
`Symbols for Legacy Computing Supplement` `U+1CC00–U+1CEBF`), with
automatic sibling `Bold`/`Italic`/`BoldItalic` faces (plus faux-bold fallback)
and up to 4 Unicode/Math/Legacy fallback fonts (`JuliaMono-Regular`,
`BabelStonePseudographica`, `FairfaxHD`, plus system fallbacks) plus a Nerd
Font PUA icon fallback when needed (see
[fonts.md — Bundled Fonts & `fontconfig`](fonts.md#bundled-fonts)). `/dev/fb0` font precedence is
`bm-kitty --font` > explicit `settings.framebuffer_font` > `BASHMENU_FB_FONT`
(used in `auto` mode as a direct font path) > auto-discovered Nerd Font.

**Automatic `fontconfig` registration (GUI terminals):** On Linux/BSD,
`install.sh` (and `bm --update`) symlinks
`${XDG_DATA_HOME:-$HOME/.local/share}/fonts/bashmenu` ->
`~/.config/bashmenu/fonts` (skipping if a non-symlink already exists) and runs
`fc-cache -f`, so GUI terminals (Ghostty, Kitty, WezTerm, Alacritty, etc.)
automatically see `JuliaMono`, `JetBrainsMonoNerdFontMono`,
`BabelStonePseudographica`, and `FairfaxHD` as Unicode and Legacy Computing
fallbacks without duplicating files or editing terminal font configs.
`uninstall.sh` removes that symlink when removing configs, and `.deb` packages
symlink `/usr/share/fonts/truetype/bashmenu` ->
`/usr/share/bashmenu/defaults/fonts` with `fc-cache -f` in `postinst`/`postrm`.
Fullwidth characters (`U+FF01..=U+FF5E`) fall back to horizontally centered
ASCII glyphs in both TrueType and 8×16 bitmap modes, and ideographic space
(`U+3000`) renders blank (underlined when underlined).
Set `BASHMENU_FB_DISABLE=1` to force plain text TTY output (without disabling
TTY mouse support).

### Linux Virtual Console (True TTY) Mouse Support

Bare Linux virtual consoles (`/dev/tty1`–`/dev/tty6`) do not emit terminal
mouse escape sequences on `stdin`. BashMenu automatically enables native TTY
mouse support across all seven TUI tools (`bashmenu`, `bm-kitty`, `bashedit`,
`menuedit`, `themeedit`, `bmpager`, and `shortcutedit`) on true Linux consoles
while acting as a zero-overhead no-op in desktop terminals (`gnome-terminal`,
SSH, macOS, and Windows).

When `settings.tty_touchpad_enabled: true` (default), backends are tried in
priority order:

1. **Linux `evdev` (`/dev/input/event*`):** Pure Rust multi-touch touchpad and
   USB mouse reader. Provides **pixel-smooth `/dev/fb0` pointer movement**,
   calibrated touchpad sensitivity, **2-finger vertical scrolling**, and
   **single-finger tap-to-click** (`< 220ms`), plus simultaneous USB mouse
   support. Requires `input` group membership (then log out and back in; no
   `gpm` needed):

   ```sh
   sudo usermod -aG input "$USER"
   ```

   When `evdev` is active alongside a running `gpm` daemon on the same Linux
   TTY, `bashmenu` opens a silent `/dev/gpmctl` connection with
   `default_mask = 0` so GPM hides its text-block cursor while `bashmenu` owns
   the screen and restores it on exit or suspend.

2. **GPM (`/dev/gpmctl`):** Zero extra user groups (`sudo apt install gpm`),
   cell-snapped pointer, no 2-finger touchpad scroll.
3. **Raw `/dev/input/mice`:** ImPS/2 4-byte wheel / 3-byte PS/2 fallback (also
   requires `input` group).

When `tty_touchpad_enabled: false`, `evdev` is skipped in favor of GPM or
`/dev/input/mice`. Event delivery from `evdev` and `/dev/input/mice` pauses
automatically when you switch away to another virtual console (`Ctrl+Alt+F2`).

### Mouse & Touchpad Settings (`bashmenu.yml` & Modal)

Open **Options & Settings** -> **Linux TTY Mouse & Touchpad Settings**
(`{mouse_settings}` builtin action) to open the interactive modal driven by
`defaults/layouts/modal-mouse.html` (`ModalLayoutKind::Mouse`), or edit
`bashmenu.yml` directly:

- `settings.tty_mouse_enabled` (bool, default `true`)
- `settings.tty_touchpad_enabled` (bool, default `true`)
- `settings.tty_mouse_speed` (float `0.25`..=`3.0`, default `1.0`)
- `settings.tty_mouse_natural_scroll` (bool, default `false`)
- `settings.mouse_layout` / theme `mouse_layout` (optional custom HTML layout
  overriding `defaults/layouts/modal-mouse.html`, customizable in `themeedit`
  under **Mouse Settings Layout**)

Pointer rendering and troubleshooting:

- **Framebuffer pointer:** On `/dev/fb0`, BashMenu draws a 12×17 arrow pointer
  directly onto the framebuffer (pixel-smooth with `evdev` and
  `/dev/input/mice`).
- **Text TTY pointer:** When using `evdev` or raw `/dev/input/mice` without GPM
  on a plain text TTY, BashMenu highlights the cell under the cursor with
  inverted colors (`TerminalGuard` tools). With GPM on a text TTY, GPM draws
  its native text cursor.
- **Disable override:** `BASHMENU_FB_DISABLE=1` no longer disables TTY mouse;
  only `BASHMENU_TTY_MOUSE_DISABLE=1` or `settings.tty_mouse_enabled: false`
  disables it.

---

<a id="related-files"></a>
## Related Configuration Files

- [schema.md — `bashmenu.yml`](schema.md#bashmenu-yml)
- [schema.md — `bashmenu.mnu`](schema.md#bashmenu-mnu)
- [schema.md — `bashmenu.themes`](schema.md#bashmenu-themes)
- [schema.md — `shortcuts.yml`](schema.md#shortcuts-yml)
- [schema.md — Folder-Based Notebooks](schema.md#notebooks)
- [layouts.md — HTML Layouts Reference](layouts.md)

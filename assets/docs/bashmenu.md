# bashmenu

<a id="index"></a>
## Index

- [← Documentation Index](index.md)
- [Overview](#overview)
- [Command-Line Options](#cli-options)
- [Navigation and Mouse Controls](#navigation)
- [Execution Modes and Modals](#execution-modes)
- [Built-In Calculator (`--calc`)](#calculator)
- [Macros and Placeholders](#macros)
- [Exporting and Importing Configuration](#bundle-export-import)
- [Interactive Markdown/HTML (`[IMH]`)](#imh)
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
| `-y`, `--yes` | — | Auto-confirm overwrite prompts (such as `--import`). |
| `-i`, `--image` | — | Draw wallpaper via Linux framebuffer. |
| `-l`, `--locale` | `<CODE>` | Override active locale (e.g., `es_ES`). |
| `--imarkdown` | `<FILE>` | Run an `[IMH]` document standalone. |
| `--imh` | `<FILE>` | Alias for `--imarkdown`. |
| `--calc`, `--calculator` | — | Launch the built-in popup calculator directly. |
| `--update` | — | Update BashMenu-RS in-place (auto-detects install mode). |
| `--weekly`, `--stable` | — | With `--update`: pull latest stable release (default). |
| `--nightly` | — | With `--update`: pull rolling `nightly` pre-release. |
| `--update-version` | `<TAG>` | With `--update`: install specific tag (e.g., `v0.1.16`). |
| `--merge`, `--merge-menu` | — | With `--update`: interactively merge `bashmenu.mnu`. |
| `--update-menu` | — | With `--update`: replace `bashmenu.mnu` (`.bak` saved). |
| `--force-binary` | — | With `--update`: switch git-clone install to binaries. |
| `-h`, `--help` | — | Print help information and exit. |
| `-V`, `--version` | — | Print version and build channel (`0.1.16 \| Weekly\|Nightly\|Dev: <sha>`) and exit. |

---

<a id="navigation"></a>
## Navigation and Mouse Controls

- Use `Up` and `Down` arrows (or mouse click/scroll) to highlight an item.
- Press `Enter` or click an item to run it.
- Press `Esc` to return to the parent menu or exit from the root menu.
- Press `<Ctrl+Space>` (default `<leader>` key) to open the chord overlay.
- Press `F1` through `F9` for default built-in actions defined in
  `shortcuts.yml`.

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
  Linux TTYs. Also available standalone as `bm-kitty [--font <FONT>]
  [-c <CONFIG>] <COMMAND>...`.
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
3-mode popup calculator, and toast notifications.

You can customize animations in `bashmenu.yml` or **Options & Settings**:

- **Modal animations (`settings.modal_animation`):** `zoom` (default),
  `explode` (implodes from screen edges on open, explodes outward on close),
  `crt`, `drop`, `vortex`, `glitch`, and `none`. All animated effects move and
  draw real modal content.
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

<a id="macros"></a>
## Macros and Placeholders

`bashmenu` expands dynamic placeholders inside commands, labels, and file
paths:

- **Paths & Environment:** `{home}`, `{config_dir}`, `{defaults_dir}`,
  `{scripts_dir}`, `{dev_dir}`, `{version}`, `{build}`, `{env:VAR}`
- **Configuration:** `{theme}`, `{layout}`, `{layout_file}`,
  `{note_layout}`, `{note_layout_file}`, `{app.<key>}`, `{settings.<key>}`,
  `{user.<key>}`
- **Interactive Prompts & Actions:** `{param:...}`, `{file_picker:...}`,
  `{dir_picker:...}`, `{message:...}`, `{toast:...}`, `{theme_picker}`,
  `{layout_picker}`, `{note_layout_picker}`, `{mouse_settings}`,
  `{calculator}` (`{calc}`), `{export_config}`, `{import_config}`
- **Glyphs & Escaping:** `{nf:<char>:<hex>:<emoji>}`, `{ascii:<NNN>}`, and
  `{{literal}}` to output literal braces.

---

<a id="bundle-export-import"></a>
## Exporting and Importing Configuration

You can back up or transfer your active configuration directory (YAML
configs, themes, menus, shortcuts, `layouts/`, `scripts/`, `notebooks/`,
`wallpapers/`, `locales/`, and personal dictionary) as a standard `.zip`
archive.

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

<a id="imh"></a>
## Interactive Markdown/HTML (`[IMH]`)

You can run standalone interactive forms and multi-page wizards directly
from the command line:

```bash
bashmenu --imh ./wizard.md
```

For the complete tag, form widget, and UI-RPC specification, see
[schema.md](schema.md#imh-schema).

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
  pre-release.
- **Specific tag:** `bm --update --update-version vX.Y.Z` installs a pinned
  release tag.
- **Menu updates:** Pass `--merge` (or `--merge-menu`) to interactively merge
  new default menu entries into `bashmenu.mnu`, or `--update-menu` to replace
  `bashmenu.mnu` with the latest template (saving a `.bak` backup first). Add
  `-y` / `--yes` to skip confirmation prompts.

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

When running `get.sh` or `install.sh` directly, `install.sh --binaries-only`
and `get.sh --weekly` / `--stable`, `--nightly`, and `--binaries-only` expose
the same update behavior.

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
  dimensions, theme background color, scaling mode, and opacity, and are
  automatically cleared when suspending for child commands or exiting.
- **Opt-out:** Export `BASHMENU_KITTY_GRAPHICS_DISABLE=1` to disable Kitty
  Graphics rendering and fall back to Unicode half-block or quarter-block
  wallpapers.

---

<a id="framebuffer"></a>
## Linux Console: Framebuffer (`--image`) & TTY Mouse

On a Linux virtual console (TTY), pass `-i` / `--image` (or set
`settings.framebuffer` in `bashmenu.yml`) to render full-resolution
TrueColor wallpapers directly to `/dev/fb0`. Set `settings.framebuffer_font`
(or `BASHMENU_FB_FONT`) to load a TrueType or OpenType Nerd Font on
`/dev/fb0`, or set `BASHMENU_FB_DISABLE=1` to force plain text TTY output
(without disabling TTY mouse support).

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
- [schema.md — `notes.yml`](schema.md#notes-yml)
- [layouts.md — HTML Layouts Reference](layouts.md)

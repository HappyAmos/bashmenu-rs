# BashMenu-RS

[![Release](https://img.shields.io/github/v/release/HappyAmos/bashmenu-rs?label=Release)](https://github.com/HappyAmos/bashmenu-rs/releases/latest)
[![Rust Application](https://github.com/HappyAmos/bashmenu-rs/actions/workflows/rust-app.yml/badge.svg)](https://github.com/HappyAmos/bashmenu-rs/actions/workflows/rust-app.yml)
[![ShellCheck](https://github.com/HappyAmos/bashmenu-rs/actions/workflows/shellcheck-app.yml/badge.svg)](https://github.com/HappyAmos/bashmenu-rs/actions/workflows/shellcheck-app.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)

[Usage Documentation](assets/docs/index.md) |
[Development Documentation](https://happyamos.github.io/bashmenu-rs)

> Fast terminal menu system, cheatsheet and Markdown pager, and interactive
> Markdown/HTML engine built in **Rust** and **Bash** using **Ratatui** and
> **Crossterm**.

---

![Bashmenu Preview](assets/images/bashmenu-alaska-train-full-resolution.png)
Layout: menu.html

![Dashboard Preview](assets/images/menu-dashboard.png)
Layout: menu-dashboard.html

---

## What On Earth Is This?

A desktop without a GUI!

BashMenu is an endlessly customizable bash program/script launcher. It
uses HTML layout files to render its views, HTML/Markdown to implement forms,
and YAML files to store customizations. It renders full-resolution wallpapers
(or procedural 2-color gradients) via the Kitty Graphics Protocol (Kitty,
Ghostty, WezTerm) or `/dev/fb0`, and falls back to Unicode half/quarter-block
glyphs (or a configurable text-mode fallback) in TrueColor or 256/16/8 color
modes.

In addition to being a script launcher, it's also a built-in text editor, a
visual theme editor, a keyboard shortcuts editor (defaulting to a
`<Ctrl>` + `<Space>` leader key followed by a shortcut key), a visual menu
editor, a custom pager that renders basic Markdown and HTML in a terminal, a
cheatsheet management tool (list, search, etc.) that uses the built-in pager to
display Markdown/HTML, an interactive Markdown/HTML engine for easily creating 
forms (using almost any scripting language), dashboards, and a 
collection of small utility scripts.

BashMenu is like a desktop for your terminal, without an actual desktop running
in the background. BashMenu uses about 26mb of RAM when running. It loads fast,
it transitions fast, and paired with applications like terminal-browser, you
might not even miss the desktop!

BashMenu (`bm`) uses curly braces (`{}`) to include environment variables,
custom scripts, macros, dynamic data, and more. All `{}` placeholders/macros
can be used in scripts, commands, the status gutter, plugins, etc.

Don't know how to implement something? BashMenu includes helpful references for
every step of customization. If you're in the editor, there is a handy
reference to not only common Markdown formatting, but also HTML, built-in
placeholders and macros.

You can install pre-built release binaries in one command with `get.sh` (or via
`.deb` / `cargo binstall`), or clone this GitHub repository and run
`install.sh` to build from source. Both paths install binaries and symlinks to
`~/.local/bin/` (or `/usr/local/bin/` as root), with configuration stored in
`~/.config/bashmenu` and caches stored in `~/.cache/bashmenu`. A utility
script, `uninstall.sh`, is included in the repository root to remove installed
binaries and symlinks and optionally remove `~/.config/bashmenu` and
`~/.cache/bashmenu` (leaving any cloned repository intact).

I welcome contributors to help find bugs, do multi-platform testing, write
translations, provide feedback, etc.

- **Interactive Companion Tool Suite (10 binaries):**
  - `bashmenu` (`bm`): Main interactive menu system with nested submenus. Also
    acts as the engine for interactive Markdown/HTML.
  - `bm-kitty`: Standalone `/dev/fb0` framebuffer terminal emulator (defaults
    to interactive `$SHELL` with scrollback, visible cursor, alt-screen image
    isolation, and global `shortcuts.yml` leader-key chords) and transparent
    Unix desktop/SSH PTY shortcut proxy preserving host `TERM`/`TERM_PROGRAM`
    and size while intercepting legacy and CSI-u `Ctrl+Space` chords.
  - `bmserver`: Lightweight, init-agnostic HTTP/HTTPS profile sync daemon
    (default port `2274`) with multi-user/multi-profile isolation, 6-digit
    pairing tokens, and optional `rustls` TLS.
  - `menuedit`: Visual menu tree editor with add/edit/delete/move actions and
    type mutation.
  - `shortcutedit`: Visual keyboard shortcuts and leader chord editor.
  - `themeedit`: Visual theme & palette editor with 256/Truecolor color picker,
    CP437 ASCII picker, and split-screen live preview.
  - `bashedit`: Terminal text editor with universal clipboard, limited syntax
    highlighting, and auto-indent.
  - `bmpager`: Terminal pager with Markdown/HTML parsing, 27 Unicode font tags,
    multi-line `<br/>` table cells, code block framing, hyperlinks, inline
    image support (full-resolution PNGs in Kitty, Ghostty, and WezTerm, plus
    single-pass `/dev/fb0` pixel PNGs on Linux consoles and Unicode half-block
    fallback for PNG, JPEG, WebP, animated GIF, SVG/SVGZ, and opt-in
    `--remote-images`), soft word wrap, and editing shortcuts.
  - `cheat`: CLI Markdown cheatsheet search engine and viewer (defaults to
    `"{config}/cheat"`).
  - `ymlcheck`: Stand-alone YAML schema validator and configuration linter.

---

## Installation

### Quick Install (Pre-Built Binaries)

Install the latest stable release on Linux or macOS with `get.sh`:

```sh
curl --proto '=https' --tlsv1.2 -fsSL \
  https://raw.githubusercontent.com/HappyAmos/bashmenu-rs/main/get.sh | sh
```

**Nightly / Development (rolling pre-release):**

```sh
curl --proto '=https' --tlsv1.2 -fsSL \
  https://raw.githubusercontent.com/HappyAmos/bashmenu-rs/main/get.sh \
  | sh -s -- --nightly
```

This installs the rolling `nightly` pre-release (Linux
`x86_64-unknown-linux-musl`, built automatically on pushes to `dev` and
dispatchable manually via `.github/workflows/nightly-release.yml`). It is 
marked as a GitHub pre-release so default `get.sh` installs stay on the latest 
stable release.

**Testing (gated rolling pre-release):**

```sh
curl --proto '=https' --tlsv1.2 -fsSL \
  https://raw.githubusercontent.com/HappyAmos/bashmenu-rs/exp/get.sh \
  | sh -s -- --testing
```

This installs the manually dispatched `testing` pre-release (Linux
`x86_64-unknown-linux-musl`, built from `exp` or `dev` via
`.github/workflows/testing.yml`). It is also marked as a GitHub pre-release
without altering the latest stable release.

The bootstrap script auto-detects your OS and architecture (preferring static
`musl` binaries on Linux for broad distro compatibility), downloads the
release tarball and `SHA256SUMS.txt` (with automatic retries for transient
network or CDN errors), verifies the SHA-256 checksum, and runs
`./install.sh`. Pass options such as `--weekly` / `--stable` (default),
`--nightly` (rolling `dev` pre-release), `--testing` (gated `exp`/`dev`
testing pre-release), `--version vX.Y.Z`, `--binaries-only`
(skip user config initialization/prompts), `--merge`, `--update-scripts`,
`--update-layouts`, `--update-plugins`, `--update-templates`, `--update-imh`,
`--update-fonts`, `--overwrite`, or `-y` (skips interactive prompts such as
`--overwrite` and staged update review) via `sh -s -- ...`:

```sh
curl --proto '=https' --tlsv1.2 -fsSL \
  https://raw.githubusercontent.com/HappyAmos/bashmenu-rs/main/get.sh \
  | sh -s -- --merge -y
```

Alternative pre-built install options:

- **Debian / Ubuntu (`.deb`):** Download the `.deb` package from
  [Releases](https://github.com/HappyAmos/bashmenu-rs/releases/latest) and run
  `sudo apt install ./bashmenu-rs_*.deb`.
- **Windows (`.zip`):** Download the `x86_64-pc-windows-msvc.zip` archive from
  [Releases](https://github.com/HappyAmos/bashmenu-rs/releases/latest) and
  extract it to a folder on your `PATH`.
- **Cargo Binstall:** Run `cargo binstall bashmenu-cli`.

> **Tip:** On Linux and macOS, `get.sh` and `./install.sh` place commands in
> `~/.local/bin`. If your terminal says `bm: command not found`, add
> `export PATH="$HOME/.local/bin:$PATH"` to your `~/.bashrc` or `~/.zshrc` and
> restart your shell.

### Updating In-Place (`bm --update`)

Update an existing installation in-place without touching your personal
configurations (`bashmenu.yml`, `bashmenu.mnu`, `bashmenu.themes`,
`shortcuts.yml`, `cheat.yml`, or notebooks):

```bash
# Update to the latest weekly/stable release (binaries, assets, locales, man 
page)
bm --update
# Equivalent explicit channel flags:
bm --update --weekly
bm --update --stable

# Update to the rolling nightly pre-release (dev)
bm --update --nightly

# Update to the manually dispatched testing pre-release (exp)
bm --update --testing --force-binary

# Install a specific release tag
bm --update --update-version v0.1.16

# Merge new default menu items or reset bashmenu.mnu (.bak saved) during update
bm --update --merge
bm --update --update-menu

# Apply staged upstream script, layout, plugin, template, IMH, or font updates
# (.bak saved for modified or untracked local copies)
bm --update --update-scripts
bm --update --update-layouts
bm --update --update-plugins
bm --update --update-templates
bm --update --update-imh
bm --update --update-fonts

# Force pre-built binaries even when a local git-clone install is detected
bm --update --force-binary
```

How `bm --update` detects your install source:

- **`.deb` / `apt` installs:** On Linux, if the binary lives under `/usr/bin`
  and `dpkg -S` owns it, `bm --update` exits cleanly and reminds you to
  upgrade via `apt` / a newer `.deb` package instead of clobbering system 
  files.
- **Git-clone vs. binary installs:** `install.sh` records provenance in
  `~/.config/bashmenu/.install-meta` (`mode=binary`, `mode=git` + `repo_dir`,
  or `mode=source`). For `mode=git`, `bm --update` runs `git pull --ff-only` in
  `repo_dir` and rebuilds with `./install.sh --binaries-only` (or `--merge` /
  `--update-menu` if passed, alongside any `--update-scripts`,
  `--update-layouts`, `--update-plugins`, `--update-templates`, `--update-imh`,
  or `--update-fonts` flags). Pass `--force-binary` to switch to pre-built
  release binaries instead (for example, `bm --update --testing --force-binary`
  fetches `get.sh` from `exp`, while `--nightly` fetches from `dev` and
  `--weekly`/`--stable` fetches from `main`). Note that `scripts/`,
  `layouts/`, `plugins/`, `templates/`, `imh/`, and `fonts/` always sync
  non-destructively via `.upstream-hashes` and `.updates/` staging even during
  `--binaries-only`. In interactive terminals (unless `-y` / `--yes` is
  passed), `install.sh` prompts per staged file (`[y/N/d]`, default `N`)
  before printing the final summary banner; piped runs such as `curl ... | sh`
  leave `.updates/` staged for manual review or `--update-*` flags.

### Build from Source

Prerequisites:

- Linux, macOS, Windows, FreeBSD, or WSL.
- Rust toolchain (1.80+ recommended): [https://rustup.rs](https://rustup.rs)
  (required when building from source).
- C compiler and linker toolchain (required by Cargo when building native
  dependencies from source):
  - **Debian / Ubuntu:** `sudo apt install build-essential`
  - **Arch Linux:** `sudo pacman -S base-devel`
  - **Fedora / RHEL:** `sudo dnf install gcc` (or
    `sudo dnf groupinstall "Development Tools"` / `@development-tools`)
  - **macOS:** Xcode Command Line Tools (`xcode-select --install`)
  - **Windows:** MSVC C++ Build Tools (via Visual Studio Build Tools)
- Many bundled scripts and plugins declare runtime tool requirements via
  `# DEPENDENCIES:` headers (currently `chafa`, `curl`, `date`, `gh`, `git`,
  and `jq`); `install.sh` checks them automatically and offers to install
  missing ones individually via your system package manager.

```bash
git clone https://github.com/HappyAmos/bashmenu-rs.git
cd bashmenu-rs
./install.sh
```

The installer builds all workspace binaries in release mode and installs them
to `$HOME/.local/bin` (or `/usr/local/bin` if running as root). When creating a
fresh `bashmenu.yml` (or with `--overwrite`), it infers `user.units` from the
system locale (`US`/`LR`/`MM` -> `imperial`; otherwise `metric`). It also scans
`# DEPENDENCIES:` headers across bundled scripts and plugins, prints a `[+]` /
`[!]` summary, and prompts individually (`[y/N]`) to install any missing
runtime tools via your system package manager. Pass
`./install.sh --binaries-only` when updating from source to refresh binaries,
assets, locales, and the man page while leaving user configs untouched (this
also skips the dependency wizard). Pass `./install.sh --no-deps` to skip the
post-install runtime dependency check and wizard (non-interactive sessions
print a manual install command without prompting; note that `get.sh` does not
currently forward `--no-deps`). Pass `./install.sh --nothin` (alias
`--no-lto`) to disable thin LTO for faster local release builds.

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

### Uninstalling

From a cloned repository, run:

```bash
./uninstall.sh
```

If you installed via `get.sh` without cloning the repository, you can run the
uninstaller directly (pass `--keep-settings` to keep `~/.config/bashmenu` or
`--remove-settings` to delete it):

```sh
curl --proto '=https' --tlsv1.2 -fsSL \
  https://raw.githubusercontent.com/HappyAmos/bashmenu-rs/main/uninstall.sh \
  | sh -s -- --keep-settings
```

If you installed the `.deb` package, remove it with
`sudo apt remove bashmenu-rs`.

---

## Quick Start

Launch the main menu, built-in calculator, clock/timer, or date/time pickers:
```bash
bashmenu
# or using the quick shortcut:
bm

# launch the built-in 3-mode popup calculator directly:
bm --calc

# launch the built-in Clock, Stopwatch, and Countdown Timer directly:
bm --clock

# launch modular date/time pickers (clean stdout; exit 1 on cancel):
selected_date=$(bm --date-picker --monday-first)
selected_time=$(bm --time-picker --24h --seconds)
selected_dt=$(bm --datetime-picker)

# wrap any command with an animated loading spinner on stderr:
bm --spinner "Installing..." --style arc --success "Done" --fail "Failed" \
  -- sleep 2
```

The standalone loading spinner (`bm --spinner`) wraps any shell command with
one of 9 monochrome styles (`braille` default, `dots`, `arc`, `quarter`,
`bounce`, `blocks`, `clock`, `moon`, or `ascii`; non-ASCII styles fall back
to `ascii` on bare Linux TTYs without `/dev/fb0` TTF). Style precedence is
`--style` > `theme.spinner_style` > `settings.spinner_style` > `braille`
(validated by `ymlcheck -c` and `ymlcheck -t`). It animates on `stderr` only
when `stderr` is a TTY (silent when piped), inherits child `stderr` so prompts
like `sudo` still work, and preserves exact exit codes (`127`, `126`, `2`, or
`128 + sig` on Unix `SIGINT`/`SIGTERM`/`SIGHUP`). The same `spinner_style`
powers automatic in-app busy spinners (uncached plugin loading, status-gutter
refresh prefixes, IMH `Running...`/`Refreshing...` titles, and `cheat --web`
fetches), inline `[spinner]`/`<spinner>` tags, and `<object type="spinner" />`
layout widgets with 0% idle CPU when inactive.

The built-in date/time pickers (`--date-picker`, `--time-picker`,
`--datetime-picker`, plus `--24h`, `--seconds`, `--monday-first`,
`--adjacent-days`, and `--no-adjacent-days`) default to 12-hour AM/PM
(`hh:mm AM/PM`), Sunday-first weeks, no seconds, and dimmed adjacent-month
dates (toggle live with `o`; click to jump). They draw
the TUI on `/dev/tty` (falling back to `stderr`) so command substitution
captures clean stdout with no ANSI escape codes, and exit `1` on cancel. Use
`{date_picker}`, `{time_picker}`, or `{datetime_picker}` in `.mnu` items.

The built-in calculator (`bm --calc` / `{calculator}` or `{calc}`) includes
**Standard** (order-of-operations math, mixed fractions like `1 2/3 + 5 5/16`
with `[ X/Y ]` toggle, memory, and paper tape), **Programmer** (64-bit bitwise
integer math with live `HEX`/`DEC`/`OCT`/`BIN` readouts), and **Convert** (Text
encoding, 6 unit categories, and `A : B = C : D` ratio solver) modes.

The built-in clock (`bm --clock` / `{clock}`) includes **Clock**, **Stopwatch**
(with lap splits), and **Timer** modes using the big-font engine (9 built-in
styles `system`, `mini`, `thin`, `retro`, `led`, `led-bold`, `block`,
`compact`, `tall` plus all 27 single-row Unicode font styles, with `b`/`B`
cycling 20 curated clock fonts; `retro` falls back to `thin` and Unicode styles
to plain text on bare Linux TTYs without TTF),
continues ticking in the background with a live status gutter badge (`SW` /
`TMR`), and fires toast, flashing badge, ASCII BEL, SSH-aware OSC desktop
notifications, and local speaker chimes when a countdown finishes (mute with
`m`). Active timers still fire local chimes and Linux GUI `notify-send`
alerts while companion tools or child commands are running (deferring SSH
terminal alerts, toast, and badge until you return to `bashmenu`).

Launch companion tools directly:
```bash
# Validate config, theme, menu, layout, shortcut, and [IMH] files
ymlcheck --config bashmenu.yml
ymlcheck --themes bashmenu.themes
ymlcheck --menu bashmenu.mnu
ymlcheck --shortcuts shortcuts.yml
ymlcheck --layout menu.html
ymlcheck --imh defaults/imh/dashboard_classic.html

# Edit menu hierarchy
menuedit -f bashmenu.mnu

# Edit keyboard shortcuts and leader chords
shortcutedit -f shortcuts.yml

# Edit themes and palettes with split-screen live preview
themeedit -t dracula

# Edit text files with crash recovery
bashedit script.sh

# Page markdown documents or files with clickable hyperlinks
bmpager --markdown README.md

# Search and view cheatsheets (none included)
cheat rust

# Search cheat.sh
cheat --web tar

# Launch standalone /dev/fb0 terminal emulator (defaults to $SHELL; scrollback + leader chords)
bm-kitty
bm-kitty --scrollback 4000 --no-shortcuts terminal-browser open https://example.com
```

## Localization

Support is built-in for Left-To-Right and Right-To-Left layouts, and
alternative language files. To open bashmenu with support for Spanish readers:
```bash
bm --locale es_es
```

BashMenu tries to autodetect language when it starts up, but if it fails, you
can set it manually and permanently by going to `Options & Settings` and
clicking `Language / Locale`.

## Full-Resolution Wallpapers (Kitty Graphics Protocol)

In **Kitty**, **Ghostty**, and **WezTerm**, BashMenu automatically renders
configured wallpapers as full-resolution, opacity-blended PNG images behind
the TUI text layer:

- **Auto-detection:** Inspects `KITTY_WINDOW_ID`, `GHOSTTY_RESOURCES_DIR`,
  `TERM`, and `TERM_PROGRAM`. Disabled on bare Linux consoles, where
  `/dev/fb0` takes precedence.
- **Layered transparency:** Placed at `z = -1073741825` (`< INT32_MIN / 2`)
  so menu background cells (`Color::Reset`) stay transparent over the image
  while modals, toasts, and highlight bars remain solid and opaque on top.
- **Caching & cleanup:** Cached per terminal size, pixel dimensions, theme
  background, and wallpaper config, automatically re-synced after terminal
  resize or maximize, and cleared automatically on suspend or exit.
- **Opt-out:** Set `BASHMENU_KITTY_GRAPHICS_DISABLE=1` to fall back to
  Unicode half-block or quarter-block rendering globally, or set
  `renderer: ansi` in `background` (`bashmenu.themes` or `bashmenu.yml`) to
  lock a theme to ANSI block rendering on full-pixel-capable terminals.

### Inline Images in `bmpager` (Kitty Graphics Protocol)

In **Kitty**, **Ghostty**, and **WezTerm**, `bmpager --markdown` renders inline
Markdown and HTML images (`PNG`, `JPEG`, `WebP`, and `SVG`) as crisp
full-resolution PNGs via the Kitty Graphics Protocol:

- **Cached & smoothly cropped:** Each image is transmitted once per document
  and smoothly cropped when scrolling off the top or bottom of the screen.
  Placements are cleared behind help modals and freed automatically on exit or
  terminal resize.
- **Maximum readability:** `bmpager` intentionally does **not** draw background
  wallpapers so document text and inline images remain sharp and easy to read.
- **Automatic fallback:** On other terminals, in non-TTY pipes, or when
  `BASHMENU_KITTY_GRAPHICS_DISABLE=1` is set, `bmpager` automatically falls
  back to Unicode half-block (`▀`/`▄`) TrueColor rendering (small SVG badges
  and animated GIFs also use half-blocks).

## Linux Console (TTY) & Framebuffer

On a bare Linux virtual console (`/dev/tty1`–`/dev/tty6`), BashMenu supports
both direct `/dev/fb0` framebuffer graphics and native mouse input without
requiring X11, Wayland, `kmscon`, or `fbterm`.

- **Framebuffer graphics (`/dev/fb0`):** Pass `-i` / `--image` (or set
  `settings.framebuffer` in `bashmenu.yml`) to render full-resolution TrueColor
  wallpapers and optional TrueType Nerd Fonts (`settings.framebuffer_font` or
  `BASHMENU_FB_FONT`, with bundled SIL OFL `JetBrainsMonoNerdFontMono`,
  `JuliaMono`, `BabelStonePseudographica`, and `FairfaxHD` families covering
  Unicode 13.0–17.0 Legacy Computing blocks `U+1FB00–U+1FBFF` and
  `U+1CC00–U+1CEBF`, real Bold/Italic/BoldItalic faces, and up to 4
  Unicode/Math/Legacy fallbacks led by `JuliaMono`, `BabelStonePseudographica`,
  and `FairfaxHD` plus Nerd icon fallback; on Linux/BSD, `install.sh` and `.deb`
  packages auto-register bundled fonts with `fontconfig` via symlink +
  `fc-cache -f` so GUI terminals gain Unicode and Legacy Computing fallbacks
  automatically, and `uninstall.sh` removes the symlink when deleting configs; fullwidth characters `U+FF01..=U+FF5E` fall back to centered ASCII
  glyphs in both TrueType and 8×16 bitmap modes, and `U+3000` renders blank),
  with automatic full-screen repaint when switching back
  to the virtual console (e.g., from `tty7` to `tty1`). `bmpager`
  automatically uses `/dev/fb0` TrueColor rendering with single-pass inline
  pixel PNGs on Linux consoles, and `bm-kitty` (or
  `execution_mode: kitty_console`) runs Kitty Graphics Protocol apps on
  `/dev/fb0` with native passthrough in Kitty, Ghostty, and WezTerm.
- **Virtual console mouse support:** Works automatically across all seven
  interactive TUI tools (`bashmenu`, `bm-kitty`, `bashedit`, `menuedit`,
  `shortcutedit`, `themeedit`, and `bmpager`), while doing nothing extra in
  desktop terminals (`gnome-terminal`, SSH, macOS, and Windows).

When `settings.tty_touchpad_enabled: true` (default), BashMenu selects a TTY
mouse backend in priority order:

1. **Linux `evdev` (`/dev/input/event*`):** Pure Rust multi-touch touchpad and
   USB mouse reader. Provides **pixel-smooth `/dev/fb0` pointer movement**,
   calibrated touchpad sensitivity, **2-finger vertical scrolling**, and
   **single-finger tap-to-click** (`< 220ms`), plus simultaneous USB mouse
   support. Requires `input` group membership (then log out and back in; no
   `gpm` needed):

   ```sh
   sudo usermod -aG input "$USER"
   ```

   If `gpm` is also running on the same TTY, `bashmenu` opens a silent
   `/dev/gpmctl` connection with `default_mask = 0` so GPM hides its text-block
   cursor while `bashmenu` owns the screen and restores it on exit or suspend.

2. **GPM (`/dev/gpmctl`):** Zero extra user groups (`sudo apt install gpm`),
   cell-snapped pointer, no 2-finger touchpad scroll.
3. **Raw `/dev/input/mice`:** ImPS/2 4-byte wheel / 3-byte PS/2 fallback (also
   requires `input` group membership).

When `tty_touchpad_enabled: false`, BashMenu skips `evdev` and prefers GPM or
`/dev/input/mice`. Event delivery from `evdev` and `/dev/input/mice` pauses
automatically when you switch away to another virtual console (such as
`Ctrl+Alt+F2`).

**Pointer rendering, settings, and override:**

- **Framebuffer pointer:** In `/dev/fb0` framebuffer mode, BashMenu renders a
  12×17 arrow pointer directly onto the framebuffer (pixel-smooth with `evdev`
  and `/dev/input/mice`).
- **Text TTY pointer:** On plain text TTYs using `evdev` or `/dev/input/mice`
  without GPM, BashMenu highlights the cell under the pointer with inverted
  colors (when GPM is active on a text TTY, GPM draws its native text cursor).
- **Interactive modal & `bashmenu.yml` settings:** Open **Options & Settings**
  -> **Linux TTY Mouse & Touchpad Settings** (`{mouse_settings}` builtin
  action, driven by `defaults/layouts/modal-mouse.html`), or configure keys in
  `bashmenu.yml`:
  - `settings.tty_mouse_enabled` (bool, default `true`)
  - `settings.tty_touchpad_enabled` (bool, default `true`)
  - `settings.tty_mouse_speed` (float `0.25`..=`3.0`, default `1.0`)
  - `settings.tty_mouse_natural_scroll` (bool, default `false`)
  - `settings.mouse_layout` / theme `mouse_layout` (optional custom HTML layout
    overriding `defaults/layouts/modal-mouse.html`, customizable in `themeedit`
    under **Mouse Settings Layout**)
- **Disable override:** `BASHMENU_FB_DISABLE=1` no longer disables TTY mouse;
  only `BASHMENU_TTY_MOUSE_DISABLE=1` or `settings.tty_mouse_enabled: false`
  disables it.

## Customization

The sky is the limit here! Layouts are HTML files with IDs and `{placeholders}`
to tell BashMenu where everything goes. Menu files are YAML files flexible
enough to do almost anything. You get built-in support for custom radio
buttons, checkboxes, confirmation and info popups, forms (see Interactive
Markdown/HTML), and `{placeholders}` that show environment variables (via
`{env:VARIABLE}`) or built-in text macros like `{battery}` and `{localip}`.
Macros can also launch built-in features like the theme picker, language
picker, and help popups. The entire Settings menu is built from these same
macros and placeholders—it is not a hardcoded menu, so you can edit, expand, or
remove it easily. Included themes and the built-in theme editor let you change
almost any color or display background images. Most keyboard shortcuts are
customizable too: press `F9` from the Main Menu (default install) to open the
Shortcuts editor and customize function keys or leader-key (`Ctrl+Space`)
shortcuts.

As if that wasn't enough, the included interactive Markdown/HTML support lets
you create simple scripts using a combination of Markdown/HTML and practically
any scripting language you decide, all in the same document. Specially labeled
code blocks in your document can have a two-way conversation with BashMenu's
renderer, allowing you to create interactive forms. Interactive Markdown files
also have access to most of the placeholders and macros, so displaying data is
quite simple. Because all of these placeholders and macros are easy to forget,
the included text editor (BashEdit) includes shortcuts to helpful documentation
you can reference without leaving the program! Interactive Markdown/HTML
documents can be run through BashMenu by setting the item type to `iMarkdown`
(Interactive Markdown/HTML), or directly from the command line with
`bashmenu --imh defaults/imh/imh_demo.html` (passing repeatable
`--var KEY=VALUE` overrides for `{var:<name>}` parameters).

---
## Take a Tour!

![Main Menu](assets/images/main-menu.png)

First, you get a main menu preconfigured with some default options. If you
don't like the built-in options, you can easily delete them in MenuEdit (hint:
press `F4` to launch it). From this screen, you can see the help gutter,
configurable status gutter, and a sample plugin displaying the
[On This Day](https://today.zenquotes.io) article.

![Status Gutter](assets/images/status-gutter.png)

This is a single-line popup text modal used to change the value of the status
gutter visible in the bottom right of the image. BashMenu uses a lot of
placeholders/macros, such as `{user}` or `{battery}`, to create shortcuts to
useful information. Placeholders and macros are used everywhere in BashMenu. In
BashEdit and other locations throughout the suite, you'll find handy popup
reference modals. You may also notice the use of BBCode in the gutter! Pretty
much wherever text is displayed or can be configured, you can use placeholders
and BBCode.

![Notebooks](assets/images/notebook.png)

This is a notebook. Each notebook is a folder of plain Markdown (`.md`) files
(with optional nested subfolders, YAML frontmatter, and a `.notebook.yml`
metadata file) living under `~/.config/bashmenu/notebooks/`—which auto-discovers
every notebook subfolder when opened. You can drop plain `.md` files right into
a notebook folder (run `defaults/scripts/yamlfoldermenuconvert.sh` once if you
have legacy YAML notebooks to convert). Press `Ins` / `Alt+N` to create a
notebook or note, `Alt+F` to add a subfolder, `Alt+M` to rename, and `Del` /
`Alt+D` to delete. When you first open a note, it's in View mode, where you can
toggle checkboxes (`Space`, or click once to focus and click again to toggle)
if you use it like a TODO list. You can press `<e>` to open the note editor
(which also supports `Ctrl+Space` sticky mark mode).

![BashEdit](assets/images/bashedit-syntax.png)

This is BashEdit, a built-in text editor. It's pretty simple, easy to theme,
and comes with useful shortcuts: an ASCII reference (`F3`), a 4-tab Color
Picker (`F4`), a list of built-in placeholders and macros (`F5`), a Markdown
reference (`F8`), and an HTML & Layout reference (`Shift+F8`). Being an
editor, it includes auto-indent, a whitespace visibility toggle, tab-to-spaces,
word wrap, a multi-tab workspace, `Ctrl+Space` sticky mark mode, and hotkeys
to launch the built-in pager (`bmpager`) to preview rendered Markdown (`F6`
safe preview, or `Shift+F6` to allow `{command:...}` expansion). BashMenu
supports common `Ctrl+C`, `Ctrl+V`, `Ctrl+X`, `Ctrl+Z`, and `Ctrl+Y` keyboard
shortcuts.

![Interactive Markdown Form](assets/images/interactive-markdown-form.png)

This is an example of an interactive Markdown form. Basically, it's
Markdown-formatted with built-in hooks to Bash scripts in the same document.
`bashmenu` is the binary responsible for rendering these forms, and it can be
used outside of the menu itself.

![Shortcuts](assets/images/shortcuts.png)

If you don't like the preconfigured keyboard shortcuts, you can always change
them. By default, `<F9>` launches the keyboard shortcuts editor, where you can
configure them however you like. You can use shortcuts to launch iMarkdown
forms or applications, run scripts, or do whatever else you fancy.

![Popup Shell](assets/images/popup-shell.png)

You can launch shell scripts or commands in four ways: full-screen console
(with optional completion pause), `bm-kitty Console` (`kitty_console` — native
passthrough in Kitty/Ghostty/WezTerm or `/dev/fb0` Kitty Graphics on bare Linux
TTYs), streaming mode (background output printed to a popup modal), or an
interactive floating PTY modal terminal.

![MenuEdit](assets/images/menuedit.png)

MenuEdit is what makes it so easy to create menu entries to launch custom
forms, scripts, applications—whatever you like! The image above shows the menu
entry for the `lspci` command displayed in the previous image. Like Nerd Fonts?
BashMenu uses `{nf:>:#f08ae}` (`{nf:ascii_fallback:#nerdfont}`) formatted
placeholders to display them. Don't know any Nerd Font hex codes offhand?
There's a script you can launch right from the popup window in the image above
by pressing `F4` to do a simple search!

![ThemeEdit](assets/images/themeedit.png)

ThemeEdit makes it super simple to modify existing themes or create your own
from scratch. You can even load an image and have the theme auto-populate color
settings using colors from the image. The editor breaks the suite down into
tabs (cycle using `Tab`). All tabs (and the applications they represent) derive
their basic color theme from the main menu theme (Tab 1). Each tab allows you
to override any element. If you aren't sure which element goes with which color
token, just click on it with your mouse—the associated color token will
auto-focus.

![Settings](assets/images/settings.png)

BashMenu comes preconfigured with some default settings, but you are free to
tweak them as you like. Options & Settings is where you'll find a lot of
convenient shortcuts to different settings. One of the great things about
BashMenu is its ability to load and save data straight to its YAML
configuration files just by referencing its location in the YAML file (e.g.,
`{settings.marquee_speed}`). Every settings option is just a standard menu
item. In MenuEdit, press `<e>` on any selected item to open its properties
editor.

![Multiple Configurations](assets/images/multi-config.png)

You don't have any configuration files when you first clone BashMenu, but there
is a set of skeleton files in the cloned repository's `defaults` folder. If you
run `./install.sh` in the cloned repo, an automated installer runs the
Rust/Cargo build process, installs the binaries to `~/.local/bin` by default,
and copies the default configuration files to `~/.config/bashmenu`. If you run
`bashmenu` from any location after installation, it loads your configuration
from `~/.config/bashmenu`. If you run it with the `--local` flag, it looks for
configuration files in your current directory, making it possible to maintain
multiple configurations on the same machine. If you run `bashmenu` with the
`--local` flag in a directory that contains no configuration files at all, a
wizard will pop up asking if you'd like to load a basic configuration from the
repository's `defaults` folder. If you choose no, you will get bare-minimum
configuration files, with the exception of the Options & Settings submenu,
Help, and Exit.

You can also export and import your entire active configuration directory
(configs, themes, menus, shortcuts, layouts, plugins, scripts, templates,
imh, notebooks, cheat sheets, wallpapers, and locales) as a standard `.zip`
archive using `bashmenu --export backup.zip` and `bashmenu --import backup.zip`
(or from **Options & Settings**), preserving executable `+x` permissions on
scripts and allowing you to inspect or edit files inside the `.zip` before
importing. Pass `-N` / `--no-save` to any of the 7 suite tools (`bashmenu`,
`bashedit`, `menuedit`, `shortcutedit`, `themeedit`, `bmpager`, `cheat`) to
test settings in memory while blocking all saves to disk.

### Profile Sync (`bmserver`)

Keep your configuration directory (`bashmenu.yml`, `*.mnu`, `bashmenu.themes`,
`shortcuts.yml`, `cheat.yml` + `cheat/`, `layouts/`, `notebooks/`, `plugins/`,
`scripts/`, `templates/`, and `imh/`) synchronized across devices with the
self-hosted `bmserver` daemon (default port `2274`):

```bash
# On your server or homelab (or install a template from assets/examples/bmserver/)
bmserver serve --bind 0.0.0.0:2274 --data-dir /var/lib/bmserver
bmserver pair alice --profile default

# On each client device
bm --sync-init http://<server-ip-or-tailnet>:2274
bm --sync-status   # Dry-run preview
bm --sync          # Run 3-way sync
```

Inside the TUI, `bashmenu` runs non-blocking background sync (startup,
periodic, or debounced after note edits), hot-reloads changed files, displays
a status gutter badge (`Synced`, `Syncing…`, `Sync: !N`, or `Offline`), uses
`deleted_at` tombstones for notebook deletions, preserves conflicts as
`.conflict-<ts>` copies, and backs up remotely deleted non-notebook files to
`~/.cache/bashmenu/sync-trash/`. Trigger a manual sync anytime with the
`{sync}` macro (shipped as `<leader> s` in `defaults/shortcuts.yml`, disabled
by default). See [assets/docs/bmserver.md](assets/docs/bmserver.md) for TLS,
Tailscale, init templates, and `sync.yml` options.

![BMPager](assets/images/bmpager.png)

BMPager is a streaming/file pager. You can pipe commands into it, use it to
read text files, and—with the `--markdown` flag—render Markdown. It supports
up, down, page up, and page down navigation, clickable links, and a keyboard
shortcut to edit the currently loaded file.

![Cheat](assets/images/cheat-pager.png)

Cheat is basically a wrapper for `bmpager`. It's a command-line tool for
searching your cheatsheets directory (default `"{config}/cheat"`, auto-created
inside your active config folder so it syncs with `bmserver`) by filename or by
YAML frontmatter tag, or querying the online `https://cheat.sh` web service via
`curl` with `-w` / `--web` (e.g., `cheat --web curl`, or `cheat --web` for the
standard `https://cheat.sh` document), showing an animated `stderr` spinner on
TTYs (respecting `spinner_style`, with clean `Ctrl+C` cursor restoration).

---

## Architecture

The project is structured as a multi-crate Cargo workspace:

```text
crates/
├── bashmenu-core/    # Shared data models (Serde), macro engine, glyphs, plugins, notebooks, sync
├── bashmenu-tui/     # Reusable Ratatui widgets, custom borders, modals, wallpaper, transitions, fb
├── bashmenu-cli/     # Main 'bashmenu' and 'bm-kitty' binaries
├── bmserver-cli/     # Lightweight HTTP/HTTPS 'bmserver' profile sync daemon
├── ymlcheck-cli/     # Standalone 'ymlcheck' validator binary
├── menuedit-cli/     # Visual 'menuedit' and 'shortcutedit' binaries
├── themeedit-cli/    # Visual 'themeedit' palette editor binary
├── bashedit-cli/     # Terminal 'bashedit' text editor binary
├── bmpager-cli/      # Native terminal 'bmpager' Markdown pager binary
└── cheat-cli/        # Interactive 'cheat' cheatsheet lookup binary
```

For full architectural details, see [ARCHITECTURE.md](ARCHITECTURE.md).  
For the complete user manual, tool guides, HTML layout reference, and
specifications, see the [BashMenu Documentation](assets/docs/index.md),
[HTML Layouts Reference](assets/docs/layouts.md), and
[Fonts Reference](assets/docs/fonts.md).

---

## Development & Contributing

We welcome contributions! Please read our [Contributing Guide](CONTRIBUTING.md)
to learn about our development workflow and architecture invariants.

You can run common developer tasks using the included `Makefile`:
```bash
# Run formatting, clippy, shellcheck, and bundled ymlcheck suite
make check

# Run the unified ymlcheck suite (defaults, layouts, IMH docs, locales)
make ymlcheck

# Run the full pre-commit verification suite (adds cargo test)
make verify

# Run all unit and integration tests
make test
```

---

## Community & Security

- **Contributing Guide:** See [CONTRIBUTING.md](CONTRIBUTING.md) for developer
  setup and pull-request guidelines.
- **Project Roadmap:** See [ROADMAP.md](ROADMAP.md) for upcoming XDG directory
  alignment, packaging, and TUI polish milestones.
- **Translations & Localization:** Want to translate BashMenu into your native
  language? See the [Translation Quick-Start Guide](TRANSLATIONS.md) (no coding
  required!).
- **Code of Conduct:** Please review our
  [Community Guidelines](CODE_OF_CONDUCT.md) for participation standards.
- **Security Policy:** To report security concerns privately, please consult
  our [Security Policy](SECURITY.md).

---

## License

BashMenu-RS is licensed under the [MIT License](LICENSE).
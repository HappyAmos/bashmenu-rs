# Scripts, Templates, Execution Modes & Plugins

<a id="index"></a>
## Index

- [← Documentation Index](index.md)
- [Provided Utility Scripts (`defaults/scripts/`)](#scripts)
- [Provided Templates (`defaults/templates/`)](#templates)
- [Modular Block Injection (`type: inject_block`)](#inject-block)
- [Subprocess Execution Modes](#execution-modes)
- [Multi-Platform Support & Framebuffer Rendering](#multi-platform)
- [Background Footer Plugins](#plugins)
- [Related Documentation](#related)

---

<a id="scripts"></a>
## Provided Utility Scripts (`defaults/scripts/`)

`install.sh` copies these helper scripts to `~/.config/bashmenu/scripts/` (the
`{scripts_dir}` placeholder). You can run them directly or bind them in
`bashmenu.mnu`:

| Script | Description |
| :--- | :--- |
| `bsdgames.sh` | Interactive launcher for classic BSD terminal games. |
| `games.sh` | Interactive runner menu for 6 terminal games (`[1-6, q]`). |
| `get_api_key.sh` | Retrieves and formats API keys or credentials. |
| `get_term_em.sh` | Detects active terminal emulator, SSH hint, or bare Linux TTY. |
| `glyphs.sh` | Searches Unicode emoji and Nerd Font icons. |
| `hostname.sh` | Reports hostname, FQDN, kernel, architecture, and OS distribution. |
| `install_basics.sh` | Cross-platform basic terminal tools installer wrapper. |
| `install_games.sh` | Cross-platform installer for terminal games. |
| `ip_info.sh` | Shows active network interface IP addresses and status. |
| `ping.sh` | Cross-platform ping wrapper with unprivileged TCP latency fallback. |
| `serverup.sh` | Server ping and uptime availability check. |
| `sso-ssh.sh` | Automates Ed25519 SSH key generation and passwordless login setup. |
| `system_update.sh` | Package update wrapper for `apt`, `dnf`, `pacman`, `pkg`, and `brew`. |
| `temp.sh` | CPU and server temperature reporter (supports `-f` / `--fahrenheit`). |
| `terminal_radar.sh` | Terminal weather radar viewer (no terminfo dependency: uses `\033[H\033[2J` and `stty size`; runs via `exec_mode: kitty_console` in the default menu). |
| `unicode.sh` | Interactive Unicode Block Explorer. |
| `webopen.sh` | Opens URLs or files in a GUI (`-g`/`--gui`) or terminal (`-t`/`--tty`) browser across Linux, macOS, WSL, and Termux (pure POSIX `awk` reads `settings.browser` with no `python3`/`PyYAML`; `--tty` prefers `terminal-browser`, `brow6el`, and `carbonyl` before `www-browser` and text-only browsers). |
| `yamlfoldermenuconvert.sh` | Zero-dependency helper converting legacy YAML `*.yml`/`*.yaml` notebooks into folder-based Markdown notebooks (`notebooks/<Title>/*.md` + `.notebook.yml`), saving `*.bak` backups and updating `{notebooks_dir}/notes.yml` → `{notebooks_dir}` references in `bashmenu.mnu` when run with no arguments. |

### Non-Destructive Updates (Scripts, Templates, Layouts, Plugins, IMH & Fonts)

`install.sh` never silently overwrites existing files in
`~/.config/bashmenu/scripts/`, `~/.config/bashmenu/templates/`,
`~/.config/bashmenu/layouts/`, `~/.config/bashmenu/plugins/`,
`~/.config/bashmenu/imh/`, or `~/.config/bashmenu/fonts/` (including during
`--binaries-only`, `bm --update --nightly --force-binary`, or
`bm --update --testing --force-binary`). It records upstream file hashes in
`.upstream-hashes` inside each directory (recursively for `plugins/` and
`fonts/`, setting `+x` on `*.sh`) and copies new files automatically. When an
upstream file differs from your installed copy, `install.sh` stages the new
version under `.updates/` inside that directory and lists the pending updates
instead of replacing your file.

Right before printing the final `BashMenu-RS Successfully Installed!` summary
(including during `--binaries-only` and `bm --update --force-binary`),
`install.sh` runs an interactive per-file review prompt (`[y/N/d]`, default
**No**) for any staged files in `.updates/` across `scripts`, `templates`,
`layouts`, `plugins`, `imh`, and `fonts`:

- **`d` / `diff`:** Shows `diff -u` against your local file (or `/dev/null`
  for new files). Binary files are skipped automatically via an extension list
  and an 8 KiB NUL-byte check, so text files such as `OFL.txt` in `fonts/`
  still diff cleanly.
- **`y` / `yes`:** Backs up locally modified or untracked files (and readable
  symlink targets, removing the symlink first) to `<file>.bak`, installs the
  staged file (preserving `+x` on `*.sh`), updates `.upstream-hashes`, removes
  the staged copy and empty `.updates/` directories, and runs `fc-cache -f`
  on Linux/BSD if any font file was updated. Existing modified files that are
  not readable are skipped.
- **`n` / `no` / Enter (default):** Keeps your local file untouched and leaves
  the staged copy in `.updates/`.

Non-interactive runs (such as piped `curl ... | sh`) and `-y` / `--yes` skip
this prompt automatically, leaving `.updates/` staged for manual inspection or
the flags below.

Run `./install.sh` (or `bm --update`, or `get.sh`) with `--update-scripts`,
`--update-templates`, `--update-layouts`, `--update-plugins`, `--update-imh`,
or `--update-fonts` to install staged upstream updates for that directory. Any
locally modified or untracked copy is backed up to `<file>.bak` before
replacement. Passing `--overwrite` to `install.sh` or `get.sh` replaces all
config files after saving a `.zip` backup first.

### Script Dependency Headers (`# DEPENDENCIES:`)

All `.sh` scripts in the repository (`defaults/scripts/*.sh`,
`defaults/plugins/*/*.sh`, and root `*.sh`) declare runtime tool requirements
using a `# DEPENDENCIES:` header in their leading comment block, plus an
optional `# OPTIONAL:` header for nice-to-have integrations:

```bash
#!/usr/bin/env bash
# ==============================================================================
# SCRIPT: my_tool.sh
# DESCRIPTION: Short summary of what the script does.
# DEPENDENCIES:
#   curl, jq
# OPTIONAL:    python3
# ==============================================================================
```

Use `none` or comma-separated `tool[:min_version]` entries on the same line or
on `#   ` continuation lines directly beneath `# DEPENDENCIES:`. Scanning stops
at the next `# KEY:` line (such as `# OPTIONAL:`), a `# ===...` divider line,
or the first non-comment, non-blank line. Tool names must match
`[A-Za-z0-9][A-Za-z0-9._+-]*`.

At the end of `./install.sh`, the installer parses `# DEPENDENCIES:` across
`defaults/scripts/*.sh` and `defaults/plugins/*/*.sh` (currently discovering
`chafa`, `curl`, `date`, `gh`, `git`, and `jq` with "used by" attribution) and
checks each
tool with `command -v`. Missing tools display `[!]` (along with any declared
minimum version hint, without enforcing version comparisons) and trigger an
individual `[y/N]` prompt using the detected package manager (`termux-pkg`,
`apt-get`, `dnf`, `pacman`, `zypper`, `apk`, `brew`, `freebsd-pkg`,
`pkg_add`, or `xbps-install`, using root, `sudo`, or `doas` when needed, and
running `apt-get update` once on Debian/Ubuntu). `# OPTIONAL:` entries are
informational only and are not prompted. Pass `--no-deps` to skip this check
and wizard (`--binaries-only` skips it automatically; non-interactive runs
print a manual install command without prompting).

---

<a id="templates"></a>
## Provided Templates (`defaults/templates/`)

`install.sh` syncs templates into `~/.config/bashmenu/templates/` (the
`{templates_dir}` placeholder) using `.upstream-hashes` and `.updates/`
tracking (`--update-templates`) for code generation and `inject_block` actions:

| Template | Description |
| :--- | :--- |
| `autoexec.sh.tmpl` | Configurable template for system autoexec shell scripts. |
| `bash_aliases.tmpl` | Shell alias definitions injected into user shell profiles. |

---

<a id="inject-block"></a>
## Modular Block Injection (`type: inject_block`)

Use `type: inject_block` to safely install, update, or remove a managed snippet
inside a config file such as `~/.bash_aliases` or `/etc/sudoers.d/lecture`:

```yaml
- Configure Sudo Prompt:
    type: inject_block
    template: "{templates_dir}/sudo_lecture.tmpl"
    target: "/etc/sudoers.d/lecture"
    block_id: "sudo_lecture_setting"
    user_mode: "root"
```

BashMenu wraps injected content inside named boundary markers:

```bash
# CODEBLOCK:sudo_lecture_setting:START
# (Injected template lines)
# CODEBLOCK:sudo_lecture_setting:END
```

When you select the menu item:

- Choosing **Yes** inserts or updates the marked block.
- Choosing **No** cleanly removes the marked block from the target file.

---

<a id="execution-modes"></a>
## Subprocess Execution Modes

Menu items and shortcuts support four subprocess execution modes:

1. **Console Mode (`execution_mode: console`, default):**
   Suspends the TUI and runs the command directly in your terminal.
   - `alt_buffer: true` (default) uses the alternate screen buffer.
   - `quiet: true` skips the `"Press [ENTER] to return to menu..."` pause.
2. **bm-kitty Console Mode (`execution_mode: kitty_console`, badge `[KTY]`):**
   Passes through natively on Kitty, Ghostty, and WezTerm, or automatically
   runs the `/dev/fb0` Kitty Graphics Protocol terminal wrapper on bare Linux
   TTYs. On `/dev/fb0`, it resolves child PTY `$TERM` against installed terminfo
   (`xterm-kitty` -> `xterm-256color` -> `xterm`) and honors DEC `?2026`
   synchronized output (`250ms` timeout) for tear-free frame swaps. Also
   available standalone as a `/dev/fb0` framebuffer terminal emulator with
   interactive `$SHELL`, scrollback, and `shortcuts.yml` leader-key chords
   (see [bashmenu.md — `bm-kitty`](bashmenu.md#bm-kitty)).
3. **Streaming Mode (`execution_mode: streaming` or `stream: true`):**
   Runs the command in the background and streams stdout/stderr live inside a
   floating `StreamOutputModal` popup.
   - `window_percent: N` sets modal size (`20`–`100`, default `65`).
4. **Interactive Mode (`execution_mode: interactive` or `interactive: true`):**
   Runs the child program inside a floating pseudo-terminal (PTY) with VT100
   emulation so you can interact with it inside the modal window.

---

<a id="multi-platform"></a>
## Multi-Platform Support & Framebuffer Rendering

BashMenu detects your platform, color depth, and terminal session at startup:

- **Portable scripts:** Top-level scripts (`install.sh`, `uninstall.sh`,
  `bashmenu.sh`) use POSIX `#!/bin/sh`, while helper scripts in
  `defaults/scripts/` use `#!/usr/bin/env bash`.
- **Cross-platform wrappers:** Helpers like `system_update.sh` detect `apt`,
  `dnf`, `pacman`, `pkg`, and `brew`, and automatically omit `sudo` on root,
  WSL, or Termux environments.
- **Direct Linux framebuffer (`/dev/fb0`):** On raw Linux virtual consoles
  (`/dev/tty1`–`/dev/tty6`, `TERM=linux`), `bashmenu --image` renders TrueColor
  (32-bit) and 16-bit (RGB565) wallpaper backgrounds directly via Linux
  framebuffer `ioctl` and `mmap` calls—no `fbterm` or `kmscon` required.
- **Linux virtual console (TTY) mouse support:** On true Linux consoles
  (`/dev/tty1`–`/dev/tty6`), all seven TUI tools (`bashmenu`, `bm-kitty`,
  `bashedit`, `menuedit`, `shortcutedit`, `themeedit`, and `bmpager`) enable
  native TTY mouse and touchpad support:
  1. **Linux `evdev` (`/dev/input/event*`):** Primary backend (`input` group)
     for pixel-smooth `/dev/fb0` pointer movement, calibrated sensitivity,
     2-finger scroll, single-finger tap-to-click, and automatic GPM cursor
     suppression when `gpm` is also running.
  2. **GPM (`/dev/gpmctl`) & raw `/dev/input/mice`:** Automatic fallbacks when
     `evdev` is unavailable or `tty_touchpad_enabled: false`.
  Configure speed, touchpad, and natural scrolling via `{mouse_settings}` in
  **Options & Settings**, or set `BASHMENU_TTY_MOUSE_DISABLE=1` to disable.
  Outside Linux consoles, it is a zero-overhead no-op. See
  [bashmenu.md](bashmenu.md#framebuffer) for setup.

---

<a id="plugins"></a>
## Background HTML Plugin Fragments

BashMenu runs background scripts asynchronously via self-contained plugin folder
bundles embedded in menu layouts with `<object type="plugin" name="<name>" />`.
Output is fetched in detached worker threads (5-second timeout), cached in
memory for `refresh` seconds (default `300`), and refreshed immediately on
`F5`. While an uncached plugin runs, it automatically displays
`<spinner> Loading...` using the active `spinner_style`; during `F5` or
periodic refreshes, cached output stays visible and an animated `<spinner>`
prefix appears in `settings.status_gutter` (when set). Plugin output also
supports inline BBCode spinner tags (`[spinner]`, `[spinner=<style>]`,
`[spinner style="<style>"]`, `[spinner=<style>]Label[/spinner]`; see
[macros.md — BBCode](macros.md#bbcode)). The event loop only ticks at spinner
cadence while a spinner is actively in-flight or visible (0% idle CPU). Menu
items always keep vertical priority over plugin rows.

For the complete plugin specification, create-a-bundle walkthrough, `data-*`
/ `data-*-valid` variables, override precedence, `widget-plugins` theme
overrides, and all 16 bundled plugins (`defaults/plugins/`), see the
authoritative reference in [widgets.md](widgets.md):

- [Plugin Bundles & Fragment Format (`<object type="plugin" />`)](widgets.md#plugin-objects)
- [Plugin Variables (`data-*` & `data-*-valid`)](widgets.md#plugin-variables)
- [Bundled Plugins (`defaults/plugins/`, 16 total)](widgets.md#bundled-plugins)

> **Note:** Built-in menu layouts embed `<object type="plugin" name="otd" />`
> (and `menu-clock.html`, `menu-clock-split.html`, `menu-split.html`, and
> `menu-dashboard.html` embed additional bundled plugins). Legacy
> `settings.plugins` entries in `bashmenu.yml` are ignored at runtime
> (tolerated on load for backwards compatibility).

---

<a id="related"></a>
## Related Documentation

- [index.md — Documentation Index](index.md)
- [widgets.md — Layout Widgets & Plugins Reference](widgets.md)
- [fonts.md — Big Fonts, Unicode Styles & Bundled Fonts](fonts.md)
- [layouts.md — HTML Layouts Reference](layouts.md)
- [schema.md — `bashmenu.themes` (`widget-plugins`)](schema.md#bashmenu-themes)
- [themeedit.md — `Widgets:` Controls](themeedit.md)
- [macros.md — Macros, Placeholders & Formatting](macros.md)

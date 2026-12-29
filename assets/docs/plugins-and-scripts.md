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

BashMenu runs background scripts via HTML plugin fragments embedded in menu
layouts and displays their cached output without blocking keyboard navigation.

### How Plugins Work

1. **Detached worker threads:** `{plugin:<script>}` placeholders inside a
   fragment run asynchronously in background threads so slow commands or network
   calls never freeze the TUI.
2. **In-memory cache (`refresh`):** Output stays cached for `refresh` seconds
   (default `300`; set `refresh="0"` to update on every tick). Press `F5` to
   force an immediate refresh.
3. **Menu priority:** Menu items always keep vertical priority; plugin sections
   size cleanly via `height="auto"`, `min-height`, and `max-height`.
4. **Per-theme overrides (`widget-plugins`):** Every attribute declared on the
   plugin's `<div>` wrapper can be overridden per theme under `widget-plugins:`
   in `bashmenu.themes` or in `themeedit` under `Widgets:` -> `<plugin-id>`.

### Creating a Custom Plugin Bundle

Plugins are self-contained folders under `{config_dir}/plugins/<name>/` (no
legacy flat `plugins/<name>.html` fallback).

1. Create `{config_dir}/plugins/my_plugin/my_plugin.sh` and make it executable:

   ```bash
   #!/usr/bin/env bash
   # DEPENDENCIES: none
   UPTIME=$(uptime -p | sed 's/up //')
   echo "[b]System Uptime:[/b] [color=cyan]${UPTIME}[/color]"
   ```

2. Create `{config_dir}/plugins/my_plugin/my_plugin.html` (or `index.html` as
   fallback inside the folder) wrapped in a root `<div>`, referencing scripts
   with `{plugin_dir}`:

   ```html
   <div id="my_plugin" height="auto" tint="0%" token="text" refresh="60">
     <br />
     <p>{plugin:{plugin_dir}/my_plugin.sh}</p>
     <br />
   </div>
   ```

   Supported inner elements include `<br />`, `<hr />`, `<p>...</p>` (with
   optional `token` / `color-token`, `align`, `overflow`, and `font` /
   `unicode-font`), inline `<font face|name|font="<name>">...</font>`, plain
   text, and `{plugin:<script>}` placeholders. Plugin `<p>`, `<div>`, and loose
   text default to `overflow="wrap"` (measuring wrapped rows when
   `height="auto"` is used); set `overflow="truncate"` or `overflow="marquee"`
   to opt out. Supported `<div>` attributes include `id`, `height`,
   `min-height`, `max-height`, `flex`, `border`, `padding` (1, 2, or 4 integers;
   invalid values on the fragment `<div>` default to `0`), `align`, `overflow`,
   `font` / `unicode-font`, `data-if`, `token` / `color-token`, `tint` /
   `tint-opacity`, `tint-color`, `tint-borders`, and `refresh`.

3. Embed the bundle in your menu layout (`layouts/*.html`) directly inside
   `<tbody>`, inside `<tr><td>`, or directly in `<body>` using
   `<object type="plugin" />` with the folder name (accepts `name`, `src`, or
   `data`; single folder names only—paths containing `/`, `\`, `..`, `{`, or
   `}` are rejected). You can also override layout attributes (`border`,
   `padding`—invalid values raise a parse error, `height`/`flex`,
   `min-height`, `max-height`, `expanded-max-height`, `align`, `overflow`,
   `data-if`, `token`/`color-token`, `tint`/`tint-opacity`, `tint-color`) on
   `<object>` or an enclosing single-plugin `<tbody>`:

   ```html
   <object type="plugin" name="my_plugin" />
   ```

<a id="plugin-variables"></a>
### Plugin Variables (`data-*` & `data-*-valid`)

Declare configurable plugin parameters as HTML5 `data-<name>="..."` attributes
on the fragment's root `<div>` (excluding `data-if` and `data-<name>-valid`):

```html
<div id="top-procs" height="auto" token="text" refresh="10"
     data-limit="4" data-limit-valid="1..20"
     data-sort="cpu" data-sort-valid="cpu,mem">
  <p>{plugin:{plugin_dir}/top-procs.sh --limit {var:limit} --sort {var:sort}}</p>
</div>
```

- **How values reach your script:** BashMenu resolves each variable using
  `widget-plugins.<id>` (theme) > `<object type="plugin" ... />` (layout) >
  fragment `<div>` default, invalidating the plugin cache immediately on
  change. Values are delivered in two ways:
  1. `{var:<name>}` inside `{plugin:...}` (POSIX single-quote escaped; defaults
     to `''` when unset).
  2. `BASHMENU_PLUGIN_<UPPER_SNAKE>` environment variables (lowercase variable
     name without `data-`, hyphens converted to `_`, uppercased).
- **Optional `data-<name>-valid` constraints:** Add a sibling
  `data-<name>-valid="..."` attribute to constrain editing in `themeedit`.
  These metadata attributes are hidden from the `themeedit` sidebar, the `(N)`
  badge count, and the runtime environment:
  - **Choice list (`"cpu,mem"` or `"cpu:CPU %,mem:Memory %"`):** Opens
    `RadioModal` on `Enter` and supports inline `[-]` / `[+]` cycling.
  - **Integer range (`"1..20"`, `"0..100:5"`, `"-10..10:2"`):** Inline `[-]` /
    `[+]` stepping plus a range-validated `InputModal` (default step `1`).
  - **Float range (`"0.0..1.0"`, `"0.0..1.0:0.25"`):** Inline `[-]` / `[+]`
    stepping plus a range-validated `InputModal` (default step inferred from
    decimal precision).

<a id="bundled-plugins"></a>
### Bundled Plugin Bundles (`defaults/plugins/`, 16 total)

Each bundle lives in `defaults/plugins/<name>/` with `<name>.html` and
`<name>.sh`:

| Bundle | Refresh | Config / Notes |
| :--- | :--- | :--- |
| `otd` | `3600`s | Random "On This Day" historical event from `today.zenquotes.io`. |
| `vitals` | `5`s | Cross-platform CPU sparkline, RAM, disk, and Linux temp (CLI flag > `BASHMENU_UNITS` > `user.units` > locale `US`/`LR`/`MM` -> `imperial` > `metric`). |
| `weather` | `1800`s | Open-Meteo current conditions and daily high/low (`lat,lon` -> ZIP/postal -> IP fallback; CLI flag > `BASHMENU_UNITS` > `user.units` > locale `US`/`LR`/`MM` -> `imperial` > `metric`). |
| `memory` | `5`s | Zero-dep cross-platform RAM, page cache, and swap usage bars (8-cell green/yellow/red RAM & Swap bars + cyan Cache bar; Linux `/proc/meminfo`, macOS `sysctl`/`vm_stat`, `free -m` fallback). |
| `gpu` | `5`s | Zero-required-dep GPU utilization, VRAM, and temperature monitor (NVIDIA `nvidia-smi`, AMD/Intel Linux `/sys/class/drm` sysfs with optional `lspci`, macOS `ioreg`, headless fallback; honors unified `user.units` / locale precedence for `°C`/`°F`). |
| `man-roulette` | `3600`s | Random CLI/manpage tip from `apropos`, `whatis` on `$PATH`, or a built-in command bank. |
| `sys-info` | `3600`s | Zero-dep cross-platform OS/distro, kernel + architecture, shell, editor (`$VISUAL`/`$EDITOR`), and `$TERM` summary. |
| `git-pulse` | `60`s | Scans repos for dirty/ahead/behind status (`data-dirs="~/github"`, `data-max="6"`, `data-max-valid="1..20"`). |
| `watchdog` | `15`s | Local TCP port and systemd/process health pills (`data-targets="ssh:22,docker:svc,tailscaled:svc"` as `label:spec` where `spec` is `<port> \| svc \| svc:<unit_or_proc>`). |
| `peers` | `30`s | Active SSH sessions, Tailscale peers (via `tailscale status --self=false` and `awk`, no `jq` required), and LAN hosts (`data-hosts=""`, `data-max-ts="6"`, `data-max-ts-valid="1..20"`). |
| `storage` | `60`s | Zero-dep `df -P -h` mounted filesystem usage bars (`data-limit="5"`, `data-limit-valid="1..20"`). |
| `top-procs` | `10`s | Zero-dep cross-platform top CPU/memory processes snapshot (`--sort cpu\|mem`, with `memory`/`ram`/`rss` sorting by exact integer RSS KiB; dimmed `CPU     MEM      RAM  PROCESS` header, zero-padded `%05.1f%%`/`%04.1f%%` and fixed-width `K`/`M`/`G`/`T` RSS columns; `data-limit="4"`, `data-limit-valid="1..20"`, `data-sort="cpu"`, `data-sort-valid="cpu,mem"`). |
| `notes-digest` | `30`s | Pure POSIX `awk` pending checklist digest from `notes.yml` (`data-note="Testing Checklist"`, `data-limit="4"`, `data-limit-valid="1..20"`, `data-file=""`). |
| `sys-alerts` | `30`s | Zero-dep uptime, load averages, and recent `journalctl -p warning` alerts (`emerg`..`warning`; `data-limit="3"`, `data-limit-valid="1..15"`). |
| `gh-actions` | `30`s | GitHub Actions workflow status monitor using a single `gh run list --limit 100 --json ... --jq ...` call (`# DEPENDENCIES: gh`, Bash 3.2-compatible; `data-repo=""` auto-detects current repo, `data-workflows="all"`, `data-limit="6"`, `data-limit-valid="1..20"`, `data-title=""`). |
| `calendar` | `3600`s | Current-month calendar grid with today highlighted (`data-start="sun"`, `data-start-valid="sun,mon"`, `data-weeks="false"`, `data-weeks-valid="true,false"`, plus `BASHMENU_PLUGIN_START` / `BASHMENU_PLUGIN_WEEKS` env fallbacks; zero `cal`/`ncal` dependency using `python3` or portable `date` + `awk` fallback with ISO-8601 week numbers). |

> **Note:** Built-in menu layouts embed `<object type="plugin" name="otd" />`
> (and `menu-clock.html`, `menu-split.html`, and `menu-dashboard.html` embed
> additional bundled plugins). Missing bundles are skipped silently. Legacy
> `settings.plugins` entries in `bashmenu.yml` are ignored by the runtime engine
> (tolerated on load so older configs do not fail).

---

<a id="related"></a>
## Related Documentation

- [index.md — Documentation Index](index.md)
- [layouts.md — HTML Plugin Fragments](layouts.md)
- [schema.md — `bashmenu.themes` (`widget-plugins`)](schema.md#bashmenu-themes)
- [themeedit.md — `Widgets:` Controls](themeedit.md)
- [macros.md — Macros, Placeholders & Formatting](macros.md)

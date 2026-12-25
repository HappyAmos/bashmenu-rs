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
| `asteroids.sh` | Downloads, compiles, and launches the terminal Asteroids game. |
| `bsdgames.sh` | Interactive launcher for classic BSD terminal games. |
| `cheat.sh` | Launcher wrapper for the native `cheat` binary. |
| `games.sh` | Interactive runner menu for terminal games. |
| `get_api_key.sh` | Retrieves and formats API keys or credentials. |
| `get_term_em.sh` | Detects active terminal emulator, SSH hint, or bare Linux TTY. |
| `glyphs.sh` | Searches Unicode emoji and Nerd Font icons. |
| `hostname.sh` | Reports hostname, FQDN, kernel, architecture, and OS distribution. |
| `install_basics.sh` | Cross-platform basic terminal tools installer wrapper. |
| `install_cheat.sh` | Clones a cheatsheet Git repository into your local environment. |
| `install_games.sh` | Cross-platform installer for terminal games. |
| `install_node.sh` | Installs Node.js via `nvm` or the system package manager. |
| `ip_info.sh` | Shows active network interface IP addresses and status. |
| `man-roulette.sh` | Prints a random CLI/manpage tip from `apropos`, `whatis` on `$PATH`, or a built-in command bank. |
| `otd.sh` | Fetches an "On This Day" historical event from `today.zenquotes.io`. |
| `ping.sh` | Cross-platform ping wrapper with unprivileged TCP latency fallback. |
| `serverup.sh` | Server ping and uptime availability check. |
| `skippy-insult.sh` | Prints a rotating Skippy the Magnificent roast adapted to the host OS. |
| `sso-ssh.sh` | Automates Ed25519 SSH key generation and passwordless login setup. |
| `system_update.sh` | Package update wrapper for `apt`, `dnf`, `pacman`, `pkg`, and `brew`. |
| `temp.sh` | CPU and server temperature reporter (supports `-f` / `--fahrenheit`). |
| `terminal_radar.sh` | Terminal weather radar viewer. |
| `unicode.sh` | Interactive Unicode Block Explorer. |
| `vitals.sh` | Cross-platform CPU load sparkline, RAM, disk, and optional Linux thermal sensor report (honors `--imperial`/`-f`, `--metric`/`-c`, `BASHMENU_UNITS`, and `user.units`; falls back to `metric` if unset). |
| `weather.sh` | Fetches current forecast and daily high/low from Open-Meteo (`lat,lon` -> ZIP/postal -> IP geolocation fallback; honors `--imperial`/`-f`, `--metric`/`-c`, `BASHMENU_UNITS`, and `user.units`; falls back to `imperial` if unset). |
| `webopen.sh` | Opens URLs or files in a GUI (`-g`/`--gui`) or terminal (`-t`/`--tty`) browser across Linux, macOS, WSL, and Termux. |

### Non-Destructive Updates (Scripts, Templates, and Layouts)

`install.sh` never silently overwrites existing files in
`~/.config/bashmenu/scripts/`, `~/.config/bashmenu/templates/`, or
`~/.config/bashmenu/layouts/` (including during `--binaries-only`,
`bm --update --nightly --force-binary`, or
`bm --update --testing --force-binary`). It records upstream file hashes in
`.upstream-hashes` inside each directory and copies new files automatically.
When an upstream file differs from your installed copy, `install.sh` stages the
new version under `.updates/` inside that directory and lists the pending
updates instead of replacing your file.

Run `./install.sh` (or `bm --update`, or `get.sh`) with `--update-scripts`,
`--update-templates`, or `--update-layouts` to install staged upstream updates
for that directory. Any locally modified or untracked copy is backed up to
`<file>.bak` before replacement. Passing `--overwrite` to `install.sh` or
`get.sh` replaces all config files after saving a `.zip` backup first.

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
   TTYs. Also available standalone via `bm-kitty`.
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

### Creating a Custom Plugin Fragment

1. Save an executable script in `{scripts_dir}` (for example,
   `~/.config/bashmenu/scripts/my_plugin.sh`):

   ```bash
   #!/usr/bin/env bash
   UPTIME=$(uptime -p | sed 's/up //')
   echo "[b]System Uptime:[/b] [color=cyan]${UPTIME}[/color]"
   ```

2. Create an HTML fragment in `{config_dir}/plugins/my_plugin.html` wrapped in
   a root `<div>`:

   ```html
   <div id="my_plugin" height="auto" tint="0%" token="text" refresh="60">
     <br />
     <p>{plugin:{scripts}/my_plugin.sh}</p>
     <br />
   </div>
   ```

   Supported inner elements include `<br />`, `<hr />`, `<p>...</p>` (with
   optional `token` / `color-token`, `align`, and `overflow`), plain text, and
   `{plugin:<script>}` placeholders. Plugin `<p>`, `<div>`, and loose text
   default to `overflow="wrap"` (measuring wrapped rows when `height="auto"` is
   used); set `overflow="truncate"` or `overflow="marquee"` to opt out.
   Supported `<div>` attributes include `id`, `height`, `min-height`,
   `max-height`, `flex`, `border`, `padding` (1, 2, or 4 integers; invalid
   values on the fragment `<div>` default to `0`), `align`, `overflow`,
   `data-if`, `token` / `color-token`, `tint` / `tint-opacity`, `tint-color`,
   `tint-borders`, and `refresh`.

3. Embed the fragment in your menu layout (`layouts/*.html`) directly inside
   `<tbody>`, inside `<tr><td>`, or directly in `<body>` using
   `<object type="plugin" />` (accepts `name`, `src`, or `data`; `.html` is
   appended automatically; single filenames only). You can also override layout
   attributes (`border`, `padding`—invalid values raise a parse error,
   `height`/`flex`, `min-height`, `max-height`, `expanded-max-height`, `align`,
   `overflow`, `data-if`, `token`/`color-token`, `tint`/`tint-opacity`,
   `tint-color`) on `<object>` or an enclosing single-plugin `<tbody>`:

   ```html
   <object type="plugin" name="my_plugin.html" />
   ```

### Bundled Plugin Fragments (`defaults/plugins/`)

| Fragment | Script | Refresh | Purpose |
| :--- | :--- | :--- | :--- |
| `otd.html` | `otd.sh` | `3600`s | Random "On This Day" historical event from `today.zenquotes.io`. |
| `vitals.html` | `vitals.sh` | `5`s | Cross-platform CPU sparkline, RAM, disk, and Linux temp. |
| `weather.html` | `weather.sh` | `1800`s | Open-Meteo current conditions and daily high/low. |
| `man-roulette.html` | `man-roulette.sh` | `3600`s | Random CLI/manpage discovery tip. |
| `skippy-insult.html` | `skippy-insult.sh` | `1800`s | Rotating Skippy the Magnificent roast. |

> **Note:** Built-in menu layouts embed `<object type="plugin" name="otd.html" />`
> (and `menu-clock.html` / `menu-split.html` also include `weather.html`,
> `man-roulette.html`, and `vitals.html`). Missing fragment files are skipped
> silently. Legacy `settings.plugins` entries in `bashmenu.yml` are ignored by
> the runtime engine (tolerated on load so older configs do not fail).

---

<a id="related"></a>
## Related Documentation

- [index.md — Documentation Index](index.md)
- [layouts.md — HTML Plugin Fragments](layouts.md)
- [schema.md — `bashmenu.themes` (`widget-plugins`)](schema.md#bashmenu-themes)
- [themeedit.md — `Widgets:` Controls](themeedit.md)
- [macros.md — Macros, Placeholders & Formatting](macros.md)

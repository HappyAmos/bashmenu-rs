# BashMenu-RS Roadmap

This roadmap outlines planned improvements for BashMenu-RS. It builds on what
is already released—compiled Rust binaries, `/dev/fb0` framebuffer rendering,
full-resolution wallpapers, and the 19-family HTML layout engine—alongside
the `v0.1.16` / `exp` additions (`get.sh`, `.deb` packages, `cargo-binstall`
metadata, `bm --update`, `fontdue` TrueType Nerd Font rasterization via
`settings.framebuffer_font` and `{fonts_dir}`, `evdev` TTY touchpad support,
`{mouse_settings}`, and the 3-mode built-in Calculator), focusing on cleaner
system integration, easier installs, and ongoing polish.

> Milestones below reflect current priorities and are not fixed release dates.
> Contributions and feedback are welcome; see [CONTRIBUTING.md](CONTRIBUTING.md).

---

## 1. XDG Base Directory Alignment

Today, `install.sh` places both user-editable configuration and static
reference files (`assets/` and `locales/`) inside `~/.config/bashmenu/`. Moving
to standard XDG Base Directory paths separates user settings from read-only
application data and prepares BashMenu-RS for clean OS package installs:

- **Application data (`$XDG_DATA_HOME/bashmenu`, default
  `~/.local/share/bashmenu`):** Move shipped read-only reference material
  (`assets/` documentation, sample demos, and bundled `locales/` catalogs) out
  of `~/.config/bashmenu/`.
- **System-wide package fallback (`/usr/share/bashmenu`):** Locale discovery
  already probes `/usr/share/bashmenu/locales/`; extend that model so shared
  `assets/` and `locales/` resolve cleanly from `/usr/share/bashmenu` for
  `.deb` and distro-packaged installations, while still honoring user overrides
  in `$XDG_DATA_HOME/bashmenu`.
- **User configuration (`$XDG_CONFIG_HOME/bashmenu`, default
  `~/.config/bashmenu`):** Keep `~/.config/bashmenu/` strictly for
  user-editable files (`bashmenu.yml`, `bashmenu.mnu`, `bashmenu.themes`,
  `shortcuts.yml`, `cheat.yml`, `layouts/`, `scripts/`, `templates/`,
  `notebooks/`, and personal overrides).
- **Disposable cache (`$XDG_CACHE_HOME/bashmenu`, default
  `~/.cache/bashmenu`):** Keep all temporary and disposable caches isolated in
  the cache directory.
- **Seamless migration:** Detect legacy `assets/` and `locales/` paths under
  `~/.config/bashmenu/` during upgrades so existing user menus and `{info:...}`
  links continue working without manual cleanup.

---

## 2. Pre-Built Binary & Packaging

BashMenu-RS (`v0.1.16` / `exp`) includes multi-platform release archives with
`SHA256SUMS.txt` verification via `get.sh` (preferring static `musl` builds on
Linux), Debian/Ubuntu `.deb` packages, `cargo-binstall` metadata in
`crates/bashmenu-cli/Cargo.toml`, and CLI in-place updates via `bm --update`.
Building on that foundation, next steps expand installation and updates
without requiring a Rust toolchain:

- **In-app pre-built binary self-updater:** Add an interactive TUI menu entry
  that runs the `bm --update` (`SHA256SUMS.txt` + GitHub Release) update flow
  directly inside `bashmenu` without requiring `git` or `cargo` locally.
- **Windows `install.ps1` parity:** Provide a PowerShell bootstrap and
  installer script matching `get.sh` and `install.sh` for Windows `.zip`
  release bundles, handling checksum verification, `PATH` setup, and Windows
  config/data directories.
- **Additional package managers & distros:** Publish a Homebrew tap
  (`brew install`) for macOS and Linux, and expand Linux packaging beyond
  `.deb` (such as `.rpm`, Arch AUR, or Nix packages).

---

## 3. Ongoing Platform & TUI Polish

Alongside directory hygiene and packaging, work continues on hardware console
support, localization, and layout flexibility:

- **Linux `/dev/fb0` framebuffer refinements:** Improve font metrics, cell
  sizing, and fallback glyph coverage on top of the `fontdue` TrueType/OpenType
  Nerd Font rasterizer (`settings.framebuffer_font`) and the full-resolution
  pixel wallpaper compositor.
- **Community locales & translations:** Expand language coverage beyond the
  bundled translations using `ymlcheck -l` parity validation and improve
  Right-To-Left (RTL) spacing across modals and editors. See
  [TRANSLATIONS.md](TRANSLATIONS.md) to contribute a translation.
- **HTML layout ecosystem:** Add new templates across the 19 validated app and
  modal layout families (7 app + 12 modal in `defaults/layouts/*.html`),
  refine `data-slot` and `<object>` ergonomics, and strengthen `ymlcheck -H`
  authoring feedback. See [HTML Layouts Reference](assets/docs/layouts.md).
- **`{var:<name>}` parameters in Interactive Markdown & HTML (`[IMH]`) SPAs:**
  Extend `{var:<name>}` (page-level read-only/default parameters declared via
  YAML frontmatter, `<body data-*>`, or caller/menu-item arguments) to `[IMH]`
  single-page apps, complementing the existing mutable `{id:<name>}`
  form-widget namespace.

---

## 4. Standalone Framebuffer Terminal Emulator (`bm-kitty`)

Today, `bm-kitty` acts as a single-command wrapper for running Kitty Graphics
Protocol applications on bare Linux text consoles (TTYs) via `/dev/fb0`. The
next major step is evolving `bm-kitty` into a general-purpose standalone Linux
framebuffer terminal emulator that can host an interactive shell such as
`bash` cleanly:

- **Visible `/dev/fb0` text cursor:** Render the text cursor directly on the
  framebuffer so you can always see where you are typing, while still
  honoring program requests to show or hide the cursor.
- **Alternate-screen image isolation and scrolling:** Keep Kitty images
  separated between the normal shell screen and full-screen apps (clearing and
  restoring placements cleanly when switching screens), and scroll inline
  images together with normal text output.
- **Scrollback history and fast incremental redraws:** Add a scrollback
  buffer (for example, using `Shift+PgUp` and `Shift+PgDn` to review earlier
  output) alongside incremental dirty-row repaints so only changed lines
  redraw, keeping interactive typing snappy.
- **Clean shell job-control and input reset:** Restore terminal input modes
  and shell job control cleanly whenever nested text interfaces or graphics
  programs exit back to `bash`, preventing stuck keys or broken prompts.
- **Global leader-key shortcuts (`shortcuts.yml`):** Watch for the configured
  BashMenu leader key (default `Ctrl+Space`) inside the terminal so you can
  launch any shortcut from `shortcuts.yml` (`bashmenu`, `bashedit`, `bmpager`,
  `cheat`, notebooks, scripts, or interactive Markdown forms) with a clean
  `/dev/fb0` handoff that returns directly to your shell prompt when done, plus
  a double-tap passthrough so apps that use the leader key still work.

---

## 5. Downloadable & Shareable Community Plugins

BashMenu-RS already supports custom background scripts, Interactive Markdown
(`imh`) forms, and UI-RPC (`--ui-rpc`) helpers. The next step is packaging
those extensions into self-contained plugins that users can share, install,
and remove cleanly:

- **Self-contained plugin package format (`plugin.yml` manifest):** Package
  each plugin as a standard folder, `.tar.gz` archive, or GitHub repository
  installed under `~/.config/bashmenu/plugins/<plugin-id>/`. Uninstalling is as
  simple as deleting that folder, leaving zero leftover edits in
  `bashmenu.yml`. The `plugin.yml` manifest defines `id`, `name`, `version`,
  `author`, `description`, `requires` (external CLI tools), and
  `min_bashmenu_version`, plus optional declarations for `scripts/`, `menus/`,
  `layouts/`, `themes/`, and `widget:` (building on background plugin
  scripts, `imh`, `--ui-rpc`, and `<object type="plugin" name="..." />`
  HTML plugin fragments).
- **Zero-server community registry & built-in `{plugins}` manager:** Host a
  GitHub-based community `registry.yml` index with plugin metadata, release or
  repository URLs, tags, and SHA-256 checksums, plus direct installs from any
  GitHub repository (`bm --plugin install <name|user/repo>`). A built-in
  `{plugins}` TUI manager modal lets you browse, search, install, enable or
  disable, update, and remove plugins without hand-editing config files.
- **Security & trust guardrails:** Never run downloaded plugin code silently
  on install. Verify SHA-256 checksums on registry bundles, inspect
  `plugin.yml` and review plugin scripts directly in `bmpager`, and require an
  explicit "Trust & Enable" user confirmation before executing anything.

---

## 6. `ymlcheck --imh` Validator & Polyglot Script Linting

Extend `ymlcheck` with dedicated validation for Interactive Markdown/HTML
(`[IMH]`) documents so broken frontmatter, dangling IDs, layout traps, and
script syntax errors are caught before runtime:

- **Auto-detection & CLI flags:** Add `--imh` mode (plus auto-detection for
  `.md`/`.html` files containing `interactive: true` or
  `#!/usr/bin/env -S bashmenu --imh`) and `--no-lint-scripts` to skip external
  linters when only fast schema and structure checks are wanted.
- **Native pass (always on, zero external dependencies):**
  - Validate YAML frontmatter syntax, known keys, `width`/`height`/`refresh`
    values, and verify `refresh_action:` targets a defined script ID.
  - Detect duplicate script IDs, page/section IDs, and form control IDs
    (`input`/`radio`/`checkbox`).
  - Verify cross-references (`{run:}`, `<button action="...">`, and
    `refresh_action:` target a defined script ID; `<a href="#...">` and
    `goto=` target a defined page/section ID).
  - Check HTML/layout tag balance (`<section>`, `<row>`, `<col>`, `<fieldset>`,
    `<script>`), known parser traps (such as `<a href="#...">` nested inside
    `<center>`), unclosed or mismatched BBCode tags, and empty script blocks.
- **Polyglot script linting pass (safe no-exec checks & source line maps):**
  Use a table-driven dispatcher across IMH's supported script languages,
  skipping gracefully (non-failing) whenever an optional linter is not
  installed:
  - `bash` / `sh` / `shell` / `dash` / `ksh` / `zsh`: `<shell> -n` and
    `shellcheck -s <dialect> -f json -`, prepending a virtual preamble with
    `BASHMENU_*` and parsed form control IDs so `SC2154` catches real typos
    without false positives on IMH runtime variables, then remapping reported
    line numbers back to the source `.md`/`.html` file.
  - `python` / `python3` / `py`: pure-AST `ast.parse` (plus optional `ruff`).
  - `node` / `js` / `javascript`: `node --check`.
  - `php`: `php -l`.
  - `lua`: `luac -p` (plus optional `luacheck`).
  - `ruby` / `rb`: `ruby -c`.
  - `fish`: `fish --no-execute`.
  - `perl`: `perlcritic` (pure-AST via PPI); gate `perl -c` behind an explicit
    opt-in flag because `perl -c` executes `BEGIN` and `use` blocks.
- **CI integration:** Run `ymlcheck --imh defaults/imh/*` in GitHub Actions so
  broken bundled IMH documents fail CI automatically.

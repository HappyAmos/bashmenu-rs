# BashMenu-RS Roadmap

This roadmap outlines planned improvements for BashMenu-RS. It builds on what
is already released—compiled Rust binaries, `/dev/fb0` framebuffer rendering,
full-resolution wallpapers, and the 22-family HTML layout engine—alongside
the `v0.1.21` baseline (`get.sh`, `.deb` packages, `cargo-binstall`
metadata, `bm --update`, `fontdue` TrueType Nerd Font rasterization via
`settings.framebuffer_font` and `{fonts_dir}`, bundled SIL OFL fonts with
automatic `fontconfig` registration, 25 Unicode font tags, `evdev` TTY touchpad
support, `{mouse_settings}`, the 3-mode built-in Calculator, modular
Date/Time/DateTime pickers and the `calendar` plugin, procedural 2-color
gradients and text-mode wallpaper fallbacks, self-contained plugin bundles
with `data-*` ThemeEdit controls, `defaults/imh/` with `refresh:`
auto-refresh and `{var:<name>}` parameters, `ymlcheck --imh` polyglot
validation, live directory placeholders, bare-TTY `/dev/fb0` wake
auto-repaint with DEC `?2026` synchronized output, and `bm-kitty` standalone
`/dev/fb0` terminal emulation + desktop/SSH PTY leader-key proxy), focusing
on cleaner system integration, easier installs, and ongoing polish.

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
  `shortcuts.yml`, `cheat.yml`, `layouts/`, `plugins/`, `scripts/`,
  `templates/`, `imh/`, `notebooks/`, and personal overrides).
- **Disposable cache (`$XDG_CACHE_HOME/bashmenu`, default
  `~/.cache/bashmenu`):** Keep all temporary and disposable caches isolated in
  the cache directory.
- **Seamless migration:** Detect legacy `assets/` and `locales/` paths under
  `~/.config/bashmenu/` during upgrades so existing user menus and `{info:...}`
  links continue working without manual cleanup. The `{assets_dir}` /
  `{assets}` placeholder lets menus and docs transition cleanly once
  `assets/` moves to `$XDG_DATA_HOME/bashmenu/assets` (with
  `/usr/share/bashmenu/assets` fallback).

---

## 2. Pre-Built Binary & Packaging

BashMenu-RS (`v0.1.21`) includes multi-platform release archives with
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
- **HTML layout ecosystem:** Add new templates across the 22 validated app and
  modal layout families (7 app + 15 modal in `defaults/layouts/*.html`),
  refine `data-slot` and `<object>` ergonomics, and strengthen `ymlcheck -H`
  authoring feedback. See [HTML Layouts Reference](assets/docs/layouts.md).
- **Background countdown timer alerts during child processes *(Completed)*:** Keep a
  lightweight sleeper thread in `bashmenu` for active `{clock}` countdown
  timers so local audio chimes (and optional desktop notifications) fire right
  on time even while `bashmenu` is suspended waiting on companion tools
  (`bashedit`, `themeedit`, `menuedit`, `shortcutedit`, `bmpager`, `bm-kitty`,
  or external console commands)—without writing escape sequences to the child
  app's TTY or `/dev/fb0`, and without double-chiming when returning to the
  menu.
- **`{var:<name>}` parameters in Interactive Markdown & HTML (`[IMH]`) SPAs
  *(Completed)*:** Read-only `{var:<name>}` parameters declared via YAML
  frontmatter `vars:`, `<body data-*="...">`, `bashmenu.mnu` `vars:`, or CLI
  `--var KEY=VALUE` now complement the mutable `{id:<name>}` form-widget
  namespace (exported as `BASHMENU_VARS_JSON` and
  `BASHMENU_VAR_<UPPER_SNAKE>`).

---

## 4. Standalone Framebuffer Terminal Emulator (`bm-kitty`) *(Completed)*

> Shipped on `exp` with interactive shell default (`$SHELL` / `/bin/bash`),
> visible `/dev/fb0` block cursor honoring DECTCEM (`?25h`/`?25l`),
> alternate-screen Kitty image isolation + normal-screen scroll clipping,
> configurable scrollback history (`--scrollback`, `Shift+PgUp`/`Shift+PgDn`,
> mouse wheel, `SCROLL -N/M` badge), incremental dirty-row `/dev/fb0` repaints,
> `pre_exec` job-control signal resets + `DECSTR`/`RIS`/alt-exit input-mode
> resets + `Event::Resize` `TIOCSWINSZ`, and global `shortcuts.yml` leader-key
> interception (`--shortcuts` / `--no-shortcuts`) with double-tap passthrough
> on `/dev/fb0` as well as a transparent desktop/SSH PTY shortcut proxy.

`bm-kitty` now operates both as a single-command Kitty Graphics Protocol wrapper
and as a general-purpose standalone Linux framebuffer terminal emulator that can
host an interactive shell such as `bash` cleanly on bare Linux TTYs via `/dev/fb0`:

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

## 5. `ymlcheck --imh` Validator & Polyglot Script Linting *(Completed)*

> Shipped with `-i`/`--imh`, `--no-lint-scripts`, `--allow-perl-check`,
> auto-detection, native zero-dependency checks, polyglot script linting, and
> CI validation in `.github/workflows/rust-app.yml`. Note that Lua currently
> runs `luac -p -` (without optional `luacheck`).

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

---

## 6. Folder-Based Markdown Notebooks, Joplin Parity & Cloud Sync

> **Passes 1 & 2 Completed:** The folder-based Markdown notebook engine
> (`notebook.rs`), Notebooks Root auto-discovery (`{notebooks_dir}`), nested
> subfolders with in-TUI folder CRUD (`Ins`/`Alt+N`, `Alt+F`, `Alt+M`,
> `Del`/`Alt+D`, symlink-safe delete/rename), `.notebook.yml` metadata, YAML
> frontmatter, drop-in `.md` handling, `attachments/<slug>/` backend,
> `defaults/notebooks/Notes/`, `defaults/scripts/yamlfoldermenuconvert.sh`,
> recursive `ymlcheck -n`, and recursive `notes-digest.sh` are implemented.
> **Section 6.4 Profile Sync Phases 1 & 2** (`bmserver`, 3-way sync engine,
> pairing tokens, init templates, `"{config}/cheat"`, TUI background sync,
> roaming hot-reload, tombstone soft-deletes, and `{sync}`) are also completed.
> **Pass 3** (attachments UX/viewer, tags UI/filtering, and optional Joplin
> bridge), the **TUI pairing wizard**, and additional **`SyncBackend`
> adapters** remain upcoming.

Notebooks now live as plain folders of Markdown files rather than monolithic
YAML files (`notes.yml`), making notes easier to browse, back up, edit with any
tool, and sync safely across machines without locking your writing into a
custom database. Storage comes first; cloud sync sits cleanly on top as a
separate, optional layer.

### 1. Forward-Thinking Storage (`Folder = Notebook`, `.md = Note`) *(Completed)*

- **One folder per notebook & nested subfolders:** Monolithic `notes.yml` files
  are replaced by a root `notebooks/` directory holding one folder per notebook
  (for example, `defaults/notebooks/Notes/` with `welcome-to-bashmenu.md`,
  `keyboard-shortcuts.md`, and `project-roadmap.md`). `{notebooks_dir}`
  resolves uniformly to `<effective_config_dir>/notebooks` across standard,
  `--repo`, and `--local` modes. Opening `{notebooks_dir}` enters **Notebooks
  Root** mode, auto-discovering all non-hidden notebook subfolders (no loose
  notes in the root folder); pointing directly at `{notebooks_dir}/Notes` still
  works as a shortcut. Notebooks and subfolders support nested subfolders to
  any depth (pinned above notes, `#`-pinned first, then case-insensitive ASCII
  alpha), with reserved `attachments/` and hidden dotfiles skipped and rejected
  on create/rename, plus symlink-safe in-TUI CRUD (`Ins`/`Alt+N`, `Alt+F`,
  `Alt+M`, `Del`/`Alt+D` with recursive delete counts).
- **Per-notebook `.notebook.yml`:** Stores notebook-level metadata inside each
  folder, including `title`, `format` (default `markdown`), `sort` (`alpha`,
  `created`, or `modified`), and preserved unknown/future keys (such as
  per-notebook sync settings).
- **Per-note attachments backend (`attachments/<note-slug>/`):** Stores
  BashMenu-created images and attached files in per-note subfolders (such as
  `attachments/<note-slug>/photo.png`) so ownership is obvious, filenames never
  collide across notes, and deleting a note cleans up its attachment folder.
  Relative links resolve inside the notebook folder with path-traversal
  protection (blocking `..`, absolute paths, escaping symlinks, and dangling
  symlinks). Drop-in notes that bring their own relative paths (for example,
  `images/pic.png` or `./pic.png`) resolve in place without moving files.
  *(Interactive attachment UX and previewing are planned in Pass 3.)*
- **Standard YAML frontmatter (`---`) per note:** Stores note metadata at the
  top of each `.md` file:
  - `id`: Stable universally unique identifier (UUID v4) that stays constant
    even when a note is renamed or moved.
  - `title`: Human-readable display title and source of truth (preserving
    leading-`#` pinning).
  - `created`: Immutable UTC ISO-8601 creation timestamp.
  - `modified`: UTC ISO-8601 timestamp updated only when note content or
    metadata changes.
  - `tags`: Optional YAML list of tag strings (omitted when empty; reads also
    tolerate comma-separated tags from foreign tools).
  - `icon`: Optional leading icon or glyph.
  - `deleted_at`: Soft-delete marker (tombstone) timestamp so deletions sync
    safely across multiple machines instead of silently reappearing.
- **Filename, rename, and safety rules:** Note filenames on disk are clean
  lowercase dash-slugs of the title (for example, `"# Testing Checklist"`
  becomes `testing-checklist.md`). Renaming a note inside BashMenu updates
  `title:` in frontmatter and renames both the `.md` file and its
  `attachments/<slug>/` subfolder (plus matching relative links) while keeping
  its `id` UUID intact. Writes are atomic (same-directory temp file,
  permission-preserving, `sync_all()`, and rename), and swap files use
  dotfiles (`<notebook_dir>/.<slug>.md.swp`).
- **Drop-in `.md` handling (zero-touch on read, adopt-on-write):** Plain `.md`
  files dropped into a notebook folder are read without touching disk: `title`
  falls back to the first `# Heading` outside fenced code blocks or the
  filename without `.md`, and timestamps fall back read-only to OS file
  timestamps. On first edit and save in BashMenu, BashMenu prepends YAML
  frontmatter (`id` UUID, `created` seeded from the original OS timestamp, and
  `modified` set to current UTC). Unknown or foreign frontmatter keys from
  Joplin, Obsidian, or other tools are preserved untouched when saving.
  Dotfiles, reserved `attachments/` folders, and non-`.md` files are quietly
  ignored as notes (non-reserved subfolders appear above notes).
- **Tooling integration *(Completed)*:** `ymlcheck -n` validates a notebooks
  root or single notebook recursively (skipping dotfiles, `attachments/`, and
  directory symlinks), checking `.notebook.yml`, frontmatter errors across all
  notes including tombstones, empty titles, duplicate live titles per folder,
  and global UUID uniqueness across folders. `notes-digest.sh` recursively
  scans `notebooks/Notes/*.md` in pure POSIX `awk` (skipping dotfiles,
  `attachments/`, and directory symlinks), honors `BASHMENU_REPO_DIR` /
  `BASHMENU_LOCAL_DIR` / `XDG_CONFIG_HOME`, ignores tombstoned notes, skips
  fenced code blocks, supports both `- [ ]`/`- [x]` and `* [ ]`/`* [x]`
  checklists, and sorts by `created` / `modified` frontmatter timestamps
  written automatically by `notebook.rs`.
- **Cheatsheet directory default *(Completed)*:** `defaults/cheat.yml` and
  `cheat` now default to `dir: "{config}/cheat"` (expanding `{config}`,
  `{config_dir}`, `{home}`, and `~`, and auto-creating the directory unless
  `--no-save` is set) so cheatsheets stay inside the synced config folder.

### 2. Joplin Compatibility Target & Markdown Ecosystem Parity *(Upcoming — Pass 3)*

- **Baseline compatibility *(Completed)*:** CommonMark note bodies, matching
  UTC `created` / `modified` timestamps, preserved foreign frontmatter keys,
  and drop-in `.md` readability already align with **Joplin**, **Nextcloud
  Notes**, **OpenCloud Notes**, and **Obsidian**.
- **Upcoming Pass 3 UX & integrations:**
  - Interactive attachments viewer and management UX using BashMenu's
    pixel/ANSI renderer or `xdg-open` (without embedding base64 data inside
    note text).
  - Tags UI and filtering inside notebook views.
  - Optional **Joplin Local Data API (`localhost:41184`)** bridge for users who
    already run Joplin locally.
  - Full Markdown + YAML frontmatter import and export parity tooling.

### 3. Clean Cutover & Standalone Converter Script *(Completed)*

- **Single live format (no dual-read or automatic migration gate):** Rather
  than maintaining legacy dual-read support or a `0.x.x` → `1.0.0` migration
  gate, BashMenu performed a clean cutover. Live BashMenu (`load_notebook` /
  `save_notebook`, `notes-digest.sh`, and `ymlcheck -n`) works exclusively with
  folder-based `.md` notebooks. `defaults/notes.yml` has been removed and
  replaced by `defaults/notebooks/Notes/`, and `defaults/bashmenu.mnu` points
  to `Notes [{notebooks_dir}]` (Notebooks Root auto-discovery).
- **Standalone converter (`defaults/scripts/yamlfoldermenuconvert.sh`):** A
  zero-dependency helper script converts legacy YAML `*.yml` / `*.yaml`
  notebooks into `notebooks/<Title>/*.md` plus `.notebook.yml`, generates
  UUID v4 `id` values and UTC timestamps, backs up each original file to
  `*.bak`, and (when run with no arguments) updates
  `{notebooks_dir}/notes.yml` references in `~/.config/bashmenu/bashmenu.mnu`
  to `{notebooks_dir}` (saving a `.bak` copy first).

### 4. Profile Sync (`bmserver`), Cloud Adapters & Future Clients

Storage comes first, and transport/sync stays cleanly decoupled from the
on-disk format through `bashmenu_core::sync::SyncBackend`:

- **Phase 1 — `bmserver` & 3-Way Sync Engine *(Completed)*:**
  - Dedicated lightweight HTTP/HTTPS daemon (`bmserver`, default port `2274`)
    with multi-user/multi-profile isolation, cross-process `flock(LOCK_EX)`
    locks, streaming uploads/downloads (64 MiB cap), optional `rustls` TLS,
    and per-IP pairing rate limiting.
  - One-time 6-digit pairing tokens (`bmserver pair` / `bm --sync-init`),
    SHA-256 hashed tickets and `bm_live_*` bearer tokens, `devices`, and
    `revoke` subcommands.
  - Five init templates in `assets/examples/bmserver/` (`systemd`, OpenRC,
    `runit`, SysVinit, and `launchd`).
  - Transport-agnostic 3-way reconciliation engine (`plan_sync` /
    `execute_sync`) with unique-UUID notebook + attachment rename tracking,
    optimistic `If-Match`/`If-None-Match` concurrency, non-destructive
    `.conflict-<ts>` copies (with fresh UUID v4 on notes), executable `+x`
    bit preservation, and `~/.cache/bashmenu/sync-trash/` backups for remote
    non-notebook deletes.
  - Default cheatsheet path updated to `"{config}/cheat"` so cheatsheets
    sync alongside menus, themes, shortcuts, notebooks, layouts, plugins,
    scripts, templates, and IMH documents.
- **Phase 2 — TUI Background Sync & Tombstones *(Completed)*:**
  - Non-blocking single-flight `BackgroundSyncManager` inside `bashmenu` with
    startup sync (`sync_on_startup`), periodic sync
    (`auto_sync_interval_secs`), and 3-second debounced save sync
    (`sync_on_save`).
  - Roaming hot-reload (`MenuAction::Reload`) when background sync updates
    local files, plus status gutter badges (`Syncing…`, `Synced`, sticky
    `Sync: !N`, and `Offline`).
  - Soft-delete `deleted_at` tombstones on notebooks when sync is enabled
    (failing safe to soft-delete if `sync.yml` is malformed).
  - `{sync}` built-in action macro and shipped `<leader> s` shortcut in
    `defaults/shortcuts.yml` (disabled by default).
- **Upcoming Sync & Client Milestones:**
  - **TUI pairing wizard:** Guided in-app modal flow for pairing, status, and
    device management without leaving `bashmenu`.
  - **Additional `SyncBackend` adapters:** Direct vendor-API backends such as
    **OpenCloud / Nextcloud WebDAV**, **SSH/SFTP**, and least-privilege
    commercial storage (**Google Drive** `drive.file`, **OneDrive** App
    Folder, and **Dropbox** App Folder).
  - **Shared core for future clients:** Reuse `bashmenu-core` as the
    foundation for future **macOS** and **Android** clients reading and
    syncing the exact same folder-and-Markdown layout.

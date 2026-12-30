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

Notebooks currently live inside monolithic YAML files (such as `notes.yml`).
Moving each notebook to a plain folder of Markdown files makes notes easier to
browse, back up, edit with any tool, and sync safely across machines without
locking your writing into a custom database. Storage design comes first; cloud
sync sits cleanly on top as a separate, optional layer.

### 1. Forward-Thinking Storage (`Folder = Notebook`, `.md = Note`)

- **One folder per notebook:** Replace monolithic `notes.yml` files with a root
  `notebooks/` directory holding one folder per notebook (for example,
  `Programming/`, `Home/`, and `Shopping/`), where each note is its own `.md`
  file.
- **Per-notebook `.notebook.yml`:** Store notebook-level metadata inside each
  folder, including the display title, default sort order, and future
  per-notebook sync settings.
- **Per-note attachments (`attachments/<note-slug>/`):** Store
  BashMenu-created images and attached files in per-note subfolders (such as
  `attachments/<note-slug>/photo.png`) so ownership is obvious, filenames never
  collide across notes, and deleting a note cleans up its attachment folder.
  Preview attachments with BashMenu's pixel/ANSI renderer or open them with
  `xdg-open`—never embed base64 data inside note text. Drop-in notes that bring
  their own relative paths (for example, `images/pic.png` or `./pic.png`) work
  out of the box without moving files; relative links resolve inside the
  notebook folder with path-traversal protection.
- **Standard YAML frontmatter (`---`) per note:** Store note metadata at the
  top of each `.md` file:
  - `id`: Stable universally unique identifier (UUID) that stays constant even
    when a note is renamed or moved.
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
- **Filename and rename rule:** Note filenames on disk are clean lowercase
  dash-slugs of the title (for example, `"# Testing Checklist"` becomes
  `testing-checklist.md`). Renaming a note inside BashMenu updates `title:` in
  frontmatter and renames both the `.md` file and its `attachments/<slug>/`
  subfolder (plus matching relative links) while keeping its `id` UUID intact.
- **Drop-in `.md` handling (zero-touch on read, adopt-on-write):** Plain `.md`
  files dropped into a notebook folder are read without touching disk: `title`
  falls back to the first `# Heading` or the filename without `.md`, and
  timestamps fall back read-only to OS file timestamps. On first edit and save
  in BashMenu, BashMenu prepends YAML frontmatter (`id` UUID, `created` seeded
  from the original OS timestamp, and `modified` set to current UTC). Unknown
  or foreign frontmatter keys from Joplin, Obsidian, or other tools are
  preserved untouched when saving. Dotfiles, subdirectories, and non-`.md`
  files are quietly ignored.

### 2. Joplin Compatibility Target & Markdown Ecosystem Parity

- **Joplin as the primary open-source standard:** Treat **Joplin** as our gold
  standard for note compatibility:
  - CommonMark Markdown note bodies (headings, `- [ ]` checklists, tables, and
    fenced code blocks).
  - Matching UTC `created` / `modified` timestamps and sidecar attachment
    links.
  - Clean Markdown + YAML frontmatter import and export parity.
  - An optional **Joplin Local Data API (`localhost:41184`)** bridge for users
    who already run Joplin locally.
- **Broader Markdown ecosystem alignment:** The folder-of-Markdown layout also
  matches **Nextcloud Notes**, **OpenCloud Notes**, and **Obsidian** out of the
  box. Plain `.md` files without YAML frontmatter fall back gracefully to the
  first `# Heading` or the filename without `.md`.

### 3. Hard Cutover Migration Path (`0.x.x` → `1.0.0`)

- **Single live format (no dual-read):** Live BashMenu (`load_notebook` /
  `save_notebook`, `notes-digest`, and `ymlcheck`) stops reading legacy `*.yml`
  notebooks directly and works exclusively with folder-based `.md` notebooks.
- **Hard migration gate:** Encountering a legacy `*.yml` notebook triggers a
  migration gate—both as an updater hook during `install.sh` and `bm --update`
  (`bm --migrate-notebooks`) and as an in-app `[Migrate Now]` / `[Cancel]`
  modal.
- **Atomic, self-verified conversion:** The migrator converts legacy `*.yml`
  notebooks into `notebooks/<Notebook>/*.md` plus `.notebook.yml` (for
  example, `notes.yml` → `notebooks/Notes/*.md`), generates stable UUIDs and
  UTC timestamps, verifies the written output, preserves each original file as
  `*.yml.bak`, and updates `bashmenu.mnu` references.
- **SemVer removal policy:** The legacy YAML migrator remains available
  throughout all `0.x.x` releases and is **completely removed at `1.0.0`
  (`1.xx.xx`)**.

### 4. Decoupled Cloud Sync & Future Clients (Follow-On Layer)

Storage comes first, and transport/sync stays cleanly decoupled from the
on-disk format. Once the folder-based schema is in place, add optional
per-notebook, local-first async sync directly against official vendor APIs with
zero third-party middleman and `$0` sandboxed scopes:

- **Self-hosted & commercial cloud backends:**
  - **Nextcloud / OpenCloud** via WebDAV and the Notes REST API.
  - Bonus commercial storage targets using least-privilege app scopes:
    **Google Drive** (`drive.file`), **OneDrive** (App Folder), and **Dropbox**
    (App Folder).
- **Safe conflict handling:** Reconcile edits across machines using each note's
  `id`, UTC `modified` timestamp, and `deleted_at` tombstone, saving conflict
  copies whenever two devices edit the same note offline instead of silently
  overwriting work.
- **Shared core for future clients:** Reuse `bashmenu-core` as the foundation
  for future **macOS** and **Android** clients reading and syncing the exact
  same folder-and-Markdown layout.

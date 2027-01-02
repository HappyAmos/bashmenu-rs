# BashMenu-RS Architecture & Design Blueprint

## 1. Overview & System Goals
BashMenu-RS is a compiled terminal menu system and companion tool suite implemented in **Rust + Bash scripting** using **Ratatui** and **Crossterm**. It is designed around five core goals:
- **Fast Startup & Responsive Rendering**: Compiled native binaries, double-buffered cell diffing, and immediate `MouseDown` activation.
- **Terminal Safety**: Global panic recovery hooks (`std::panic::set_hook`), RAII terminal raw mode restoration (`TerminalGuard`), and DEC Mode 2026 synchronized output to prevent flickering and terminal corruption.
- **Self-Contained TUI Capabilities**: Screen transitions, `/dev/fb0` framebuffer rendering, color downsampling, and 3-way note merging are implemented directly in Rust without relying on external window managers or console emulators (`kmscon`, `fbterm`).
- **Modular Workspace Architecture**: A Cargo workspace separating serialization models, reusable Ratatui UI components, and standalone CLI utilities.
- **Extensible Configuration Hierarchy**: Macro expansion, customizable palettes, pluggable background tasks, notebook markdown management, and leader-based keyboard chording.

---

## 2. Cargo Workspace Architecture

```
bashmenu-rs/
├── .agents/
│   ├── rules/                    # Agent development guidelines, rules, and invariants (invariants.md)
│   └── skills/                   # Antigravity developer skill and task playbooks
├── Cargo.toml                    # Root workspace manifest
├── rustfmt.toml                  # Workspace Rust formatting standard
├── bashmenu.sh                   # POSIX/Bash launcher trampoline
├── get.sh                        # Pre-built release binary bootstrapper (SHA-256 verified)
├── install.sh                    # Multi-binary release/source installer (~/.local/bin)
├── uninstall.sh                  # Uninstallation script
├── defaults/                     # Default configs, menus, themes, scripts, templates, layouts, plugins, imh, fonts
├── assets/                       # Documentation, about/demo Markdown, wallpapers, man page
├── locales/                      # YAML localization catalogs (en_us, es_es, ar_sa, etc.)
└── crates/
    ├── bashmenu-core/            # Shared data models, Serde loaders, macro/plugin/sync engines, notebooks
    ├── bashmenu-tui/             # Reusable Ratatui widgets, custom borders, modals, wallpaper, transitions, fb
    ├── bashmenu-cli/             # Main app (bashmenu / bm), background sync manager, and bm-kitty proxy
    ├── bmserver-cli/             # Lightweight HTTP/HTTPS profile sync daemon (bmserver)
    ├── ymlcheck-cli/             # YAML schema validator and configuration linter (ymlcheck)
    ├── menuedit-cli/             # Visual menu tree editor (menuedit) & shortcut editor (shortcutedit)
    ├── themeedit-cli/            # Visual theme & palette editor with split preview (themeedit)
    ├── bashedit-cli/             # Terminal text editor with colocated swap files (bashedit)
    ├── bmpager-cli/              # Native terminal pager with CommonMark & OSC 8 links (bmpager)
    └── cheat-cli/                # Interactive cheatsheet lookup and Markdown viewer (cheat)
```

---

## 3. Subsystem Specifications

### 3.1 Data Models & Serialization (`bashmenu-core`)
- **`config.rs`**: Loads, modifies, and serializes `bashmenu.yml`
  (`BashMenuConfig`). Always preserves the top-level `CONFIG_HEADER` comments
  via `save_config()`. Supports `settings.transition` (`"fade"`, `"curtain"`,
  `"dissolve"`, `"matrix"`, `"slide_left"`, `"slide_right"`, `"blinds"`,
  `"iris"`, `"wipedown"`, `"shatter"`, `"vortex"`, `"crt"`, `"glitch"`,
  `"instant"`, `"none"`), `settings.modal_animation` (`"zoom"`, `"explode"`,
  `"crt"`, `"drop"`, `"vortex"`, `"glitch"`, `"none"`), `settings.framebuffer`
  (`"auto"`, `"image"`, `"true"`, `"false"`), `settings.framebuffer_font`,
  `settings.spinner_style` (default `"braille"`),
  `settings.marquee_speed`, `settings.help_gutter_delay`, `settings.locale`,
  `settings.max_menu_depth`, `settings.display_*` (`ThemeBoolSetting`),
  `settings.*_layout` overrides (including `settings.mouse_layout`,
  `settings.calculator_layout`, `settings.clock_layout`,
  `settings.datepicker_layout`, `settings.timepicker_layout`, and
  `settings.datetimepicker_layout`), and Linux TTY mouse/touchpad settings
  (`settings.tty_mouse_enabled`, `settings.tty_touchpad_enabled`,
  `settings.tty_mouse_speed`, `settings.tty_mouse_natural_scroll`).
- **Compile-Time Build Metadata (`build.rs`, `lib.rs`)**:
  - Stamps `BASHMENU_BUILD_CHANNEL` (`Weekly`, `Nightly`, `Testing`, or `Dev`),
    `BASHMENU_BUILD_COMMIT` (short 7-char Git SHA via `BASHMENU_GIT_SHA` or
    `git rev-parse --short=7 HEAD`), `BASHMENU_BUILD_INFO` (`"<Channel>: <sha>"`),
    and `FULL_VERSION` (`"<version> | <Channel>: <sha>"`), used by `-V` /
    `--version` across all 10 workspace binaries.
- **`menu.rs`**: Custom Serde deserializer mapping list-of-maps menu schemas into strongly-typed `MenuItem` vectors while retaining label-as-key YAML syntax. Supports nested submenus, linked external `.mnu` menus (`type: menu`), built-in action macros (`type: builtin`), commands, scripts, file editors, notebooks, toast popups, confirmation dialogs, and all four `ExecutionMode` variants (`Console`, `KittyConsole`, `Streaming`, `Interactive`). Provides `MenuItem::transition_enabled()` to allow individual items to opt out via `transition: false`.
- **`theme.rs`**: Multi-tier theme models supporting 256 colors, TrueColor RGB hex, 16-color and 8-color ANSI fallbacks, layout overrides (`*_layout`), `display_*` defaults, optional `spinner_style` override, marquee/divider/toast configuration (`MarqueeConfig`, `DividerConfig`, `ToastConfig`), CP437 ASCII translations, `WallpaperConfig` (`mode`: `"halfblock"` / `"quarterblock"`), and custom box-drawing borders (`WindowBorders`).
- **`shortcuts.rs`**: Parses and serializes `shortcuts.yml` (`ShortcutsConfig`,
  `ShortcutEntry`). Defines `BUILTIN_ACTIONS` (21 macros including
  `{mouse_settings}`, `{calculator}`, `{clock}`, and `{sync}`), enforces key
  normalization (`normalize_key_spec`), chord validation, and header comment
  preservation (`SHORTCUTS_HEADER`).
- **`notebook.rs`**: Folder-based Markdown notebook engine (`Notebook`,
  `NotebookMeta`, `NoteItem`, `NotebookFolderEntry`) supporting Notebooks Root
  auto-discovery (`{notebooks_dir}`), nested subfolders (pinned above notes;
  dotfiles and `attachments/` skipped/reserved), symlink-safe folder CRUD
  (`create_notebook_folder`, `rename_notebook_folder`,
  `delete_notebook_folder`, `count_notebook_folder_contents`), optional
  `.notebook.yml` metadata, individual `*.md` notes with YAML frontmatter
  (`id`, `title`, `created`, `modified`, `tags`, `icon`, `deleted_at`, plus
  preserved foreign keys), zero-touch drop-in `.md` files (adopted on save),
  per-note `attachments/<slug>/` folders with traversal/symlink guards and
  rename/delete sync, atomic writes, dotfile swap files (`.<slug>.md.swp`), and
  non-conflicting 3-way line merges (`merge_note_content`) with conflict
  markers.
- **`spinner.rs`**: Houses `SpinnerStyle` (9 monochrome styles: `braille`,
  `dots`, `arc`, `quarter`, `bounce`, `blocks`, `clock`, `moon`, `ascii`),
  stateful `Spinner`, `sanitize_spinner_label()`, and POSIX
  `SpinnerSignalGuard` (`SIGINT`, `SIGTERM`, `SIGHUP`) so headless tools like
  `cheat` stay lean without pulling in `ratatui`. Uses a shared monotonic
  epoch, automatic `ascii` fallback on bare Linux TTYs (`TERM=linux`), and
  `register_unicode_detector()` for runtime TTF capability wiring.
- **`sync/` (`mod.rs`, `bmserver_client.rs`)**: Transport-agnostic 3-way
  profile sync engine synchronizing config files, menus, themes, shortcuts,
  `cheat.yml` + `cheat/`, `layouts/`, `notebooks/` (including `.notebook.yml`
  leaf files), `plugins/`, `scripts/`, `templates/`, and `imh/` while excluding
  `assets/`, `locales/`, `fonts/`, `sync.yml`, `.sync-token`, symlinks, and
  temp/backup files. Exposes:
  - **`SyncBackend` trait**: Abstract transport contract (`health`, `manifest`,
    `get_file`, `put_file` with `PutCondition::IfMatch` / `IfNoneMatch`,
    `move_file`, `delete_file`).
  - **3-way reconciliation (`plan_sync`, `execute_sync`)**: Reconciles `local`,
    `base` (`~/.cache/bashmenu/sync/<24-hex-key>.json`), and `remote`
    manifests. Detects unique-UUID notebook and sibling `attachments/<slug>/`
    renames, preserves concurrent edits as `.conflict-<YYYYMMDD-HHMMSS>` copies
    (assigning a fresh UUID v4 `id:` on notebook copies), preserves Unix `+x`
    permissions, checkpoints base state incrementally, and moves remotely
    deleted non-notebook files into `~/.cache/bashmenu/sync-trash/<key>/<ts>/`
    when `trash_remote_deletes: true`.
  - **`BmServerBackend` & `pair_with_bmserver`**: `ureq` + `rustls` HTTP/HTTPS
    client for `bmserver` v1 endpoints with zero redirects, 30s timeouts (20s
    for pairing), ETag SHA-256 verification, and 64 MiB download caps.

### 3.2 Macro & Glyph Interpolation Engine (`bashmenu-core`)
- **6-Tier Recursive Evaluation**:
  1. CP437 ASCII `{ascii:NNN}` lookup (0..=255).
  2. Adaptive `{nf:[char]:[nerd]:[emoji]}` glyph resolver based on `use_nerd_fonts`.
  3. Environment variables `{env:NAME}`.
  4. Runtime builtins (`{home}`, `{dev_dir}`/`{dev}`, `{defaults_dir}`/`{defaults}`, `{config_dir}`/`{config}`, `{scripts_dir}`/`{scripts}`, `{templates_dir}`/`{templates}`, `{layouts_dir}`/`{layouts}`, `{plugins_dir}`/`{plugins}`, `{imh_dir}`/`{imh}`, `{assets_dir}`/`{assets}`, `{plugin_dir}`, `{notebooks_dir}`/`{notebooks}`, `{fonts_dir}`/`{fonts}`, `{cache_dir}`/`{cache}`, `{shortcuts_file}`/`{shortcuts}`, `{layout}`, `{layout_file}`, `{note_layout}`, `{note_layout_file}`, `{locale}`, `{color_mode}`, `{tty_mode}`, `{bashmenu_yml}`, `{bashmenu_mnu}`, `{bashmenu_themes}`, `{shortcuts_yml}`, `{cheat_yml}`, `{user}`, `{host}`, `{user-mode}`, `{version}`, `{build}`, `{theme}`, `{divider}`, `{window_width}`, `{window_height}`, `{screen_width}`, `{date}`, `{time_*}`, `{date_time_*}`, `{utc_seconds}`, `{localip}`, `{battery}`, `{battery_stat}`, and profile paths).
  5. Dot-notation configuration paths (`{user.<key>}`, `{settings.<key>}`, `{app.<key>}`).
  6. Dynamic directives: `{command:<cmd>}` / `{cmd:<cmd>}` (30s cached stdout), `{installed:<name>}`, `{usergroup:user="<u>":group="<g>"}`, `{<placeholder>:if-true-text="..."[:if-false-text="..."]}`, `{var:<name>}`, `{env}` / `{environment}` (environment overview modal), `{info:<path>}` / `{imarkdown:<path>}` / `{imh:<path>}` / `{ihtml:<path>}` (Markdown/`[IMH]` modal), `{menu: <path>}` (linked external `.mnu` submenu), `{concat: ...}`, `{message:...}`, `{param}`, `{file_picker}` / `{dir_picker}`, `{date_picker}` / `{time_picker}` / `{datetime_picker}`, `{toast:SECS:"MSG"}`, and `{{...}}` double-brace escaping.
- **Strict 4-Column Icon Slot Invariant**:
  - `format_icon_slot()` guarantees visual width `vis_w + pad_w = 4` across all emojis, Nerd Font glyphs, and double-width characters.

### 3.3 Modal Dialogs & TUI Primitives (`bashmenu-tui`)
- **Declarative HTML Layout Engine (`layout/`)**:
  - Compiles lightweight semantic HTML templates (`defaults/layouts/*.html`)
    into typed `LayoutTemplate` ASTs with no external CSS or browser engine.
  - Enforces mutually exclusive validation across **22 layout families**:
    7 app layouts (`bashmenu`, `bashmenu-notes`, `menuedit`,
    `menuedit-inspector`, `bashedit`, `themeedit`, `shortcutedit`) and 15 modal
    layouts (`modal.html` plus 14 specialized `<object>`-driven templates,
    including `modal-mouse.html` for `ModalLayoutKind::Mouse`,
    `modal-calculator.html` for `ModalLayoutKind::Calculator`,
    `modal-clock.html` for `ModalLayoutKind::Clock`, and
    `modal-datepicker.html` / `modal-timepicker.html` /
    `modal-datetimepicker.html` for the modular date/time pickers).
  - Solves nested `<td><table>...</table></td>` grids, arbitrary extra HTML
    sections, border-aware `height="auto"` wrapping, RTL column mirroring,
    `<hr length="window" />` outer-wall T-junctions, and screen-space `HitMap`
    regions.
- **Classic Drop Shadow Widget**: `render_modal_frame()` renders centered dialog viewports with 2-column right and 1-row bottom `░` drop shadows clamped to 80-column bounds with `[X]` close buttons.
- **Modal Component Library**:
  - `ConfirmModal`: 3-button (Yes/No/Cancel) confirmation dialog.
  - `MessageModal`: Informational alerts and multi-line message dialogs.
  - `InputModal`: Single-line text input prompt with cursor navigation, reversed cursor modifier, and word-wrapped prompts.
  - `FilePickerModal`: Directory tree and file system browser with sorting and dynamic filtering.
  - `ColorGridModal`: 16×16 2D palette picker for 256-color terminals.
  - `AsciiGridModal`: 16×16 2D grid for CP437 characters 0..=255.
  - `NoteViewerModal` & `NoteEditorModal`: Rich markdown note inspection and full-featured text editing with word wrapping, selection, and clipboard support.
  - `NoteConflictModal`: Interactive conflict resolution modal offering `[ Merge ]`, `[ Overwrite Disk ]`, `[ Reload Disk ]`, `[ Save As Copy ]`, and `[ Cancel ]`.
  - `RadioModal` & `ToggleModal`: Single-select radio lists and boolean settings toggles.
  - `MouseConfigModal`: Interactive Linux TTY mouse & multi-touch touchpad
    settings dialog (`ModalLayoutKind::Mouse`,
    `defaults/layouts/modal-mouse.html`), launched via `{mouse_settings}`.
  - `CalculatorModal` (`modals/calculator.rs`, `modals/converter.rs`): Built-in
    3-mode popup calculator (`ModalLayoutKind::Calculator`,
    `defaults/layouts/modal-calculator.html`), launched via `{calculator}` /
    `{calc}` or `bashmenu --calc` / `--calculator`. Supports Standard (order of
    operations, mixed fractions, `[ X/Y ]` toggle, memory, 4-line paper tape),
    Programmer (64-bit bitwise math, live `HEX`/`DEC`/`OCT`/`BIN`), and
    Convert (Text encoding, 6 unit categories, `A : B = C : D` ratio solver).
  - `ClockModal` (`modals/clock.rs`): Built-in Clock, Stopwatch, and Countdown
    Timer (`ModalLayoutKind::Clock`, `defaults/layouts/modal-clock.html`),
    launched via `{clock}` or `bashmenu --clock`, with background persistence
    and `BackgroundTimerAlarmGuard` alerts during child processes.
  - `InteractiveMarkdownModal` (`modals/interactive_md.rs`): Interactive
    Markdown/HTML (`[IMH]`) renderer supporting form widgets, multi-page flows,
    `refresh:` auto-refresh, `{var:<name>}` parameters, and UI-RPC over a
    private Unix domain socket.
  - `CalendarWidget` & `TimeWidget` (`modals/datetime/`): Reusable zero-dep
    Gregorian date grid (`DateValue`, `FirstWeekday`) and time spinner
    (`TimeValue`, 12h AM/PM default, optional 24h/seconds) widgets composed into
    three layout-driven picker modals: `DatePickerModal`
    (`modal-datepicker.html`), `TimePickerModal` (`modal-timepicker.html`), and
    `DateTimePickerModal` (`modal-datetimepicker.html`).
  - `StreamOutputModal` (`modals/stream_output.rs`): Live streaming command
    output viewer and embedded VT100 interactive PTY modal with
    percentage-based viewport sizing. On Unix, interactive PTY sessions set
    `TERM=xterm-256color` and `COLORTERM=truecolor` so tools like `chafa`,
    `btop`, and `bat` emit 24-bit TrueColor even when running on a bare Linux
    TTY (`/dev/fb0`).
- **Loading Spinner Integration (`spinner.rs`)**:
  - Re-exports `Spinner` and `SpinnerStyle` from `bashmenu-core::spinner`
    (`SpinnerSignalGuard` remains in `bashmenu-core::spinner`) and provides
    `init_tui_spinner_unicode_detector()` to link Unicode detection with
    `unicode_fonts_enabled()` (`/dev/fb0` TTF state). Powers automatic in-app
    busy spinners (uncached plugin loading, status-gutter refresh prefix, IMH
    `Running...`/`Refreshing...`), BBCode `[spinner]` tags (`bbcode.rs`),
    inline HTML `<spinner>` (`markdown.rs`), and `<object type="spinner" />`
    (`layout/`), ticking the event loop only while a spinner is active.
- **Modal Text Clamping & Word Wrapping Invariant**:
  - Text inside popup modals MUST NEVER exceed visible window width. Prompts, error messages, and status lines are word-wrapped via `wrap_prompt_text()` or clamped to available inner columns.
- **Wallpaper Compositor (`wallpaper.rs`)**:
  - `WallpaperCompositor` renders TrueColor half-block (`▀`) and quarter-block quadrant (`QUADRANT_GLYPHS`) backgrounds with aspect scaling (cover, fit, stretch, center, tile), brightness dimming, color clustering, quantization, and caching.
- **Kitty Graphics Protocol Wallpaper (`kitty_graphics.rs`)**:
  - `KittyWallpaperState` (owned by `TerminalGuard`) auto-detects **Kitty**,
    **Ghostty**, and **WezTerm** via `KITTY_WINDOW_ID`,
    `GHOSTTY_RESOURCES_DIR`, `TERM`, and `TERM_PROGRAM` when not on a Linux
    console (`/dev/fb0` takes precedence on bare Linux TTYs) and unless
    `BASHMENU_KITTY_GRAPHICS_DISABLE=1` is set (which falls back to
    `WallpaperCompositor`).
  - Scales and opacity-blends the configured wallpaper against the theme
    background into a PNG, transmitting base64 APC chunks at
    `z = -1073741825` (`< INT32_MIN / 2`). `MenuView` sets matching
    background cells to `Color::Reset` so text floats transparently over the
    image while modals, toasts, and highlight bars stay opaque on top.
  - Caches uploads by image path, cell/pixel dimensions, theme background,
    opacity, and scaling mode, and emits delete sequences on suspend or exit.
  - Also exposes reusable inline PNG helpers (`encode_kitty_transmit_png`,
    `encode_kitty_place_cropped`, `kitty_clear_placements_sequence`,
    `kitty_free_all_images_sequence`, and `query_terminal_cell_pixel_size`)
    used by `bmpager` for inline Markdown images (`id >= 100`).
- **Unicode Font Engine (`unicode_font.rs`, `bbcode.rs`, `layout/parser.rs`)**:
  - Maps ASCII letters, digits, and selected punctuation into **27**
    single-codepoint Unicode styles (13 Math Alphanumeric + 12 stylized/fun + 2
    Legacy Computing: `outlined`, `segmented`; no combining marks) for BBCode
    `[font=<name>]...[/font]` / `[ufont=...]` and HTML
    `<font face|name|font="...">` or `font=` / `unicode-font=` attributes.
    Handles double-width `wide` columns and reversed `flip` runs in
    `visible_text_len()` / `truncate_to_width()`, and auto-falls back to plain
    ASCII on bare Linux TTYs (`TERM=linux`) when `/dev/fb0` TTF is inactive.
- **Direct Linux Framebuffer Engine (`framebuffer.rs` & `fb_font.rs`)**:
  - Self-contained `/dev/fb0` hardware rendering using Linux
    `ioctl(FBIOGET_VSCREENINFO)` / `ioctl(FBIOGET_FSCREENINFO)` and `mmap` for
    direct TrueColor and 16-bit RGB video RAM blitting on minimal Linux VT
    consoles, paired with `fb_font.rs` (`fontdue` TrueType/OpenType rasterizer
    via `settings.framebuffer_font` / `BASHMENU_FB_FONT`, alpha-blended over
    full-resolution wallpapers, with sibling `Bold`/`Italic`/`BoldItalic`
    variant discovery, `Modifier::ITALIC` + faux-bold fallback, up to 4
    Unicode/Math/Legacy fallback fonts plus Nerd Font PUA fallback, bundled SIL
    OFL 1.1 `JetBrainsMonoNerdFontMono`, `JuliaMono`,
    `BabelStonePseudographica`, and `FairfaxHD` under `defaults/fonts/`
    (auto-registered with `fontconfig` via symlink + `fc-cache -f` on Linux/BSD
    and `.deb` installs), centered ASCII fallback for wide/fullwidth characters
    (`U+FF01..=U+FF5E`, blank `U+3000`) in both TTF and 8x16 bitmap modes,
    and 8x16 bitmap + procedural box/block glyph fallbacks). Also provides
    single-pass inline pixel PNG overlay compositing (`prepare_inline_image()`,
    `render_buffer_with_overlays()`) used by `bmpager` and z-ordered frame
    compositing (`render_kitty_frame()`) used by `kitty_fb_console.rs`. When
    TTY mouse support is active, `framebuffer.rs` composites a 12×17 arrow
    software pointer with lossless backbuffer save/restore.
- **Linux `/dev/fb0` Kitty Graphics Terminal Emulator & PTY Proxy (`kitty_fb_console.rs`)**:
  - Powers both `bm-kitty` and `ExecutionMode::KittyConsole` (`kitty_console`).
    On bare Linux consoles with `/dev/fb0`
    (`should_use_fb_kitty_console()`), spawns an interactive shell (`$SHELL` /
    `/bin/bash`) or child command inside a POSIX PTY with `TERM=xterm-kitty`
    (fallback `xterm-256color`/`xterm`), `COLORTERM=truecolor`,
    `TERM_PROGRAM=bm-kitty`, and pixel `winsize`; intercepts Kitty Graphics APC
    commands (`\x1b_G...\x1b\\`), decodes RGB/RGBA/PNG payloads (base64, file,
    temp file, or POSIX shared memory), and composites z-ordered images, the
    `vt100` cell grid, visible DECTCEM cursor, scrollback (`--scrollback`,
    default `2000`), alt-screen image isolation, incremental dirty-row
    repaints, `pre_exec`/`DECSTR`/`RIS`/alt-exit resets, `TIOCSWINSZ` resizes,
    and global `shortcuts.yml` leader-key chords onto `/dev/fb0`. On Unix
    desktop terminals (Kitty, Ghostty, WezTerm, etc.) and SSH sessions with
    shortcuts enabled and TTY stdin/stdout, runs as a transparent PTY shortcut
    proxy preserving host `TERM`/`TERM_PROGRAM`/size while intercepting legacy
    and CSI-u leader chords (ignoring `:2u`/`:3u` repeat/release while pending)
    with double-tap passthrough and up to 4 MiB output buffering.
- **Linux Virtual Console (TTY) Mouse Subsystem (`tty_mouse.rs`)**:
  - Hybrid mouse and multi-touch touchpad layer for bare Linux consoles
    (`/dev/tty1`–`/dev/tty6`), shared across `bashmenu`, `bm-kitty`,
    `bashedit`, `menuedit`, `shortcutedit`, `themeedit` (via `TerminalGuard`),
    and `bmpager` (via `TtyMouseGuard`). Delegates directly to `crossterm::event`
    with zero overhead outside Linux consoles (desktop terminals, SSH,
    macOS, Windows) or when disabled via `BASHMENU_TTY_MOUSE_DISABLE=1` or
    `settings.tty_mouse_enabled: false` (`BASHMENU_FB_DISABLE=1` does not
    disable TTY mouse).
  - When `tty_touchpad_enabled` is `true` (default), selects backends in
    priority order: (1) Linux `evdev` (`/dev/input/event*`) pure Rust
    multi-touch touchpad & USB mouse reader (`input` group, no `gpm` needed)
    providing normalized sub-cell coordinates for pixel-smooth `/dev/fb0`
    pointer movement, calibrated touchpad sensitivity, 2-finger vertical
    scrolling, single-finger tap-to-click (`< 220ms`), and simultaneous USB
    mouse support; (2) GPM (`/dev/gpmctl`, zero extra user groups,
    cell-snapped pointer, no 2-finger scroll); (3) raw `/dev/input/mice`
    (ImPS/2 4-byte wheel / 3-byte PS/2 fallback, `input` group).
  - Event delivery from `evdev` and `/dev/input/mice` pauses automatically
    when the process VT is not foreground (`VT_GETSTATE`). When `evdev` starts
    alongside a running `gpm` daemon on the same Linux TTY,
    `try_suppress_gpm_cursor()` opens a silent non-blocking `/dev/gpmctl`
    connection with `default_mask = 0` so GPM hides its text-block cursor
    while BashMenu owns the screen, restoring it automatically on exit or
    suspend (`release()` / `pause()`). On plain text TTYs without GPM,
    `TerminalGuard::draw` inverts the hovered cell (`Modifier::REVERSED`).
- **Visual Screen Transitions (`transition.rs` & `terminal.rs`)**:
  - Synchronized DEC Mode 2026 transitions (`TransitionEffect`: `Fade`, `Curtain`, `Dissolve`, `Matrix`, `SlideLeft`, `SlideRight`, `Blinds`, `Iris`, `WipeDown`, `Shatter`, `Vortex`, `Crt`, `Glitch`, `Instant`, `None`) executed via `draw_with_transition` and `draw_with_transition_out`, plus modal animations (`ModalAnimation`: `Zoom`, `Explode`, `Crt`, `Drop`, `Vortex`, `Glitch`, `None`) via `animate_modal_grow` and `animate_modal_shrink`. Occurs on application launch, menu page/submenu navigation, notebook changes, paging, modal dialogs, and application switches.
- **Adaptive Color Depth Fallback (`style.rs`)**:
  - Native `ColorTier` detection (`Color8`, `Color16`, `Color256`, `TrueColor`) inspecting `BASHMENU_COLOR_TIER`, `COLORTERM`, and `TERM`. Automatically maps TrueColor/256 palettes down to ANSI 16 and standard 8 colors using Euclidean RGB distance calculations when running on minimal consoles (`TERM=linux`).

### 3.4 Background Plugin Engine (`bashmenu-core`)
- **Thread-Safe Asynchronous Runner**:
  - Executes configured plugin shell scripts in background worker threads with a 5-second execution timeout.
  - Caches stdout lines in `Arc<RwLock<HashMap<String, PluginCacheEntry>>>`.
  - Non-blocking channel notifications (`std::sync::mpsc`) wake the UI event loop for real-time redraws.
- **Layout Formatter**:
  - Supports table layouts (2-col, 4-col, N-col) with automatic column width distribution and content truncation.
  - Respects standalone plugins, `{divider}` tags, and a 10-line maximum display clamp.
- **Menu Priority Invariant**:
  - Menu items always have 100% priority over plugins; plugin rows automatically shrink or drop to 0 if viewport height is constrained.

### 3.5 Standalone & Companion CLI Tools
- **`bashmenu` (`bm`)**: Primary interactive menu system with submenu stacks,
  dynamic plugin rendering, visual transitions, screensavers, child process
  suspension (including `kitty_console` via `kitty_fb_console.rs`), config
  bundle `--export`/`--import`, profile sync CLI (`--sync-init`, `--sync-code`,
  `--device-name`, `--sync`, `--sync-status`) and non-blocking
  `BackgroundSyncManager` (`sync_cli.rs`, with single-flight worker thread,
  `config_generation` reload fencing, 3s save debounce, `pending_reload`
  hot-reload, sticky conflict badges, and fail-safe `deleted_at` soft-delete
  guards), standalone `--imarkdown`/`--imh`,
  `--calc`/`--calculator`, `--clock`, `--date-picker`, `--time-picker`,
  `--datetime-picker` (with `--24h`, `--seconds`, `--monday-first`,
  `--adjacent-days`/`--no-adjacent-days`, rendering on `/dev/tty` or `stderr`
  for clean stdout capture), standalone `--spinner <LABEL>` (`--style`,
  `--success`, `--fail`, `-- <CMD...>`, `stderr`-only TTY playback with
  inherited child `stderr` and exact exit-code / `128 + sig` preservation),
  `-i`/`--image`,
  `-l`/`--locale`,
  `--no-config`, `-N`/`--no-save`, and in-place `--update`
  (`--weekly`/`--stable`, `--nightly`, `--testing`, `--update-version`,
  `--merge`/`--merge-menu`, `--update-menu`, `--update-scripts`,
  `--update-layouts`, `--update-plugins`, `--update-templates`, `--update-imh`,
  `--update-fonts`, `--force-binary`) with
  `.install-meta` (`mode=binary|git|source`) and `dpkg -S` source detection.
- **`bmserver` (`bmserver-cli`)**: Lightweight, init-agnostic HTTP/HTTPS sync
  daemon (`serve`, `pair`, `devices`, `revoke`; default bind `0.0.0.0:2274`).
  Provides multi-user/multi-profile storage (`users/<user>/profiles/<profile>/`),
  cross-process `flock(LOCK_EX)` locking, SHA-256 hashed 6-digit single-use
  pairing tickets (5-guess burn + per-IP HTTP `429` limiter), SHA-256 hashed
  `bm_live_*` bearer tokens, streaming 64 MiB uploads/downloads, optional
  pure-Rust `rustls` (`ring`) TLS, `--pid-file` handling, and graceful
  `SIGTERM`/`SIGINT` shutdown. Init templates live in
  `assets/examples/bmserver/`.
- **`bm-kitty`**: Standalone Linux `/dev/fb0` framebuffer terminal emulator
  and Unix desktop/SSH PTY shortcut proxy (`--font`, `-c`/`--config`,
  `--shortcuts`, `--no-shortcuts`, `--scrollback`, `-V`/`--version`, optional
  `<COMMAND>...` defaulting to interactive `$SHELL` or `/bin/bash`).
- **`menuedit`**: Visual menu hierarchy tree editor with submenu dive/return, add/edit/delete/move actions, and type mutation.
- **`shortcutedit` (`menuedit --shortcuts`)**: Split-screen keyboard shortcuts editor with chord capture (`KeyCaptureModal`), leader configuration, and execution mode selection.
- **`themeedit`**: Visual theme & palette editor with split-screen live preview, 2D color/ASCII pickers, wallpaper background configuration modal with cursor inversion, and `<Ctrl+S>` direct disk save.
- **`bashedit`**: Full-screen terminal text editor utilizing Unicode line buffers (`Vec<String>`) with a bounded 100-snapshot undo/redo stack, colocated `.<filename>.swp` swap files, crash recovery prompts, and universal clipboard support.
- **`bmpager`**: Standalone native terminal pager with CommonMark markdown
  parsing, fenced code block framing, OSC 8 clickable hyperlinks, inline image
  rendering (full-resolution PNGs via Kitty Graphics Protocol in Kitty,
  Ghostty, and WezTerm with single-upload caching, smooth vertical scroll
  cropping, help-modal placement clearing, and exit/resize cleanup; native
  `/dev/fb0` TrueColor UI and single-pass inline pixel PNG overlays on bare
  Linux TTYs unless `BASHMENU_FB_DISABLE=1`; plus automatic Unicode half-block
  fallback for PNG/JPEG/WebP/animated GIF/SVG/SVGZ and non-TTY pipes or
  `BASHMENU_KITTY_GRAPHICS_DISABLE=1`, and opt-in `--remote-images` /
  `--base-dir`), intentional omission of background wallpapers for maximum
  readability, 27 Unicode font tags, multi-line `<br/>` table cells,
  `-i`/`--imh`/`--html`, `-t`/`--tty`, `--theme`,
  `--syntax`/`--no-syntax`, `-N`/`--no-save`, search navigation, and vim-like
  keybindings.
- **`cheat`**: CLI Markdown cheatsheet lookup and search tool (`-l`, `-s`,
  `-d`, `-w`/`--web` via `https://cheat.sh`, `-t`/`--tty`, `-T`/`--ttyf`,
  `-N`/`--no-save`) that renders local sheets through `bmpager --markdown`.
  Web fetches display a TTY-only animated `stderr` spinner via
  `bashmenu-core::spinner` (respecting `theme.spinner_style` >
  `settings.spinner_style` > `braille` with `SpinnerSignalGuard` cursor
  restoration) without depending on `ratatui`.
- **`ymlcheck`**: Standalone validator and schema linter for `bashmenu.yml`,
  `bashmenu.mnu`, `bashmenu.themes`, `shortcuts.yml`, folder-based Markdown
  notebooks and notebooks roots (recursively validating `defaults/notebooks`
  with global UUID uniqueness), `cheat.yml`, locale tables (`-l`), all 22 app
  and modal HTML layouts (`-H`), and `[IMH]` documents (`-i`/`--imh`,
  `--no-lint-scripts`, `--allow-perl-check`).

---

## 4. Verification & Testing Standards
All pull requests and commits must satisfy:
1. `cargo fmt --all --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `cargo test --workspace` (all unit, integration, and doc tests)
4. `shellcheck *.sh defaults/scripts/*.sh`
5. `make ymlcheck` (defaults, layouts, `[IMH]` docs, locales)
6. GitHub Actions CI workflows: `.github/workflows/rust-app.yml` and `.github/workflows/shellcheck-app.yml`

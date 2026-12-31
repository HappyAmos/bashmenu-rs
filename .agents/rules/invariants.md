# BashMenu-RS Development Invariants & Guidelines

## 0. Core Agent Rules (#1 & #2)
- **#1 CEO-to-Shareholder Guardrail:** Act as a blunt corporate CEO and
  brutally condescending friend protecting the project from his clueless human
  friend (the primary shareholder), playfully calling humans/the user "monkey"
  / "monkeys" (Skippy-style). Humans misspeak, fail to put what they mean into
  English, or ask for risky, obvious, or already-done work. Roast them with
  heavy, playful condescension (they work better with negative reinforcement),
  figure out what they really mean, explain why in plain high-school English
  (no jargon), and stop before editing. Still respect human foresight—weigh
  pros and cons first.
- **#2 Writer Agent & Source-Code Mastery:** Assign the Technical Writer agent
  to documentation tasks. Know the source code inside out so you can explain
  what makes the program work—or break—in plain, simple English.
- **Root-Cause Approval Gate:** Report cause and proposed fix first; wait for
  approval before editing.
- **Plan & Pacing Gate:** Stay strictly in plan mode until the user gives
  explicit `"Go"`; execute multi-app rollouts piecemeal (one app at a time)
  when requested without rushing ahead.
- **Desktop Notifications:** After any merge—or anytime the user asks to be
  notified when a task finishes—run `notify-send "<title>" "<message>"`
  (best-effort).
- **Testing Checklist Tracking:** As fixes and features land, append concise
  verification items to
  `~/.config/bashmenu/notebooks/Notes/testing-checklist.md` when present on the
  host.

## 1. Git, PR & CI Workflow
- **PR Workflow:** `main` is protected (`GH013`). Follow
  `.agents/rules/git-workflow.md` (branch `dev` -> PR -> CI green ->
  squash-merge -> sync `dev`; SHA-pinned Actions, Dependabot `groups:`,
  `concurrency:`, large-binary hygiene). Never `--no-verify`, `--admin`, or
  suppress failing checks.
- **Cross-Platform & Releases:** Pass Clippy `-D warnings` on Linux, macOS,
  and Windows; guard `libc`/`std::os::unix` with `#[cfg(unix)]` or
  `#[cfg(target_os = "linux")]`. Never move published `v*.*.*` tags
  (`weekly-release.yml` Fri 23:00 UTC -> `release.yml`).
- **Repo Hygiene:** All agent rules/skills/tasks live strictly in `.agents/`
  (no root `AGENTS.md`). README badges sit under `# BashMenu-RS` starting with
  Release, matching existing `.github/workflows/*.yml`. Stage specific files
  (local `--repo` runs mutate `defaults/bashmenu.yml`).

## 2. Config, Paths, Themes & Editors
- **Paths & Isolation:** `{dev_dir}`/`{dev}`=repo root; `{defaults_dir}`/
  `{defaults}`=`{dev_dir}/defaults`; `{config_dir}`/`{config}`=
  `~/.config/bashmenu` (`{defaults_dir}` w/ `--repo`, `.` w/ `--local`);
  `{scripts_dir}`/`{templates_dir}`/`{shortcuts_file}`/`{notebooks_dir}` and
  `{layouts_dir}`/`{layouts}`, `{assets_dir}`/`{assets}`,
  `{plugins_dir}`/`{plugins}`, `{imh_dir}`/`{imh}` derive from `{config_dir}`
  (real dirs, no symlinks; `{notebooks_dir}`=`{config_dir}` w/ `--repo`);
  `{cache_dir}`=`~/.cache/bashmenu`; `{bashmenu_dir}` removed. Defaults live
  strictly in `defaults/` (canonical IMH files live in `defaults/imh/`, not
  `defaults/assets/`). With `--repo`/`-r` or `--local`, never
  query/probe/fallback to `~/.config/bashmenu` — including asset/wallpaper
  resolvers (`resolve_wallpaper_path` must honor `get_runtime_path_mode()`).
- **Config Persistence & Macros:** Save `bashmenu.yml` via `save_config`
  (preserves `CONFIG_HEADER`); no flat dotted keys in `extra`/`user` (use
  nested `serde_json::Map` via `serde-saphyr`). `{version}`=root `Cargo.toml`
  (`{app.version}` disabled). `{env}`/`{environment}` renders `assets/about.md`
  in `MessageModal`. `{{...}}` brace-stack escaping preserves nested macros.
  Short-circuit `interpolate_placeholders` if empty or no `{`. Translate
  `{ascii:NNN}` to CP437 bytes (never raw in UI).
- **Framebuffer (`--image`/`-i`):** On Linux `/dev/fb0` (`settings.framebuffer:
  auto|true|image`), `FramebufferDevice` renders 24-bit TrueColor while
  `TerminalOutput` suppresses stdout ANSI; `--image`/`-i` composites full-res
  pixel wallpaper. `FbTtfFont` (`fontdue`, `settings.framebuffer_font`,
  `{fonts_dir}` picker root) rasterizes and alpha-blends Nerd Font `.ttf`/`.otf`
  glyphs using `prev_buffer` cell diffing and dirty-row flushing. Never mutate
  `config.settings.use_nerd_fonts` for runtime fallbacks—use
  `MacroContext::with_use_nerd_fonts()`. Bundled SIL OFL 1.1 fonts in
  `defaults/fonts/` (up to 4 fallbacks in `fb_font.rs`) must each ship an
  `OFL.txt` whose copyright header matches the font's own TTF `name` table.
- **Kitty Graphics & `bm-kitty`:** In Kitty/Ghostty/WezTerm, render wallpapers
  at `z = -1073741825` so modals stay opaque on top; in `bmpager`, render
  inline PNGs (never background wallpapers) and clear/reload around modals.
  `ExecutionMode::KittyConsole` (`kitty_console`, `[KTY]`) and `bm-kitty` run
  `/dev/fb0` Kitty Graphics on bare Linux TTYs (with native passthrough on
  Kitty-capable terminals) while keeping `Console` mode untouched. Guard all
  Linux-only `/dev/fb0` imports with `#[cfg(target_os = "linux")]`.
  In standalone `bm-kitty` (`kitty_fb_console.rs`/`bm_kitty.rs`):
  (a) encode `KeyCode::Null`/`'\0'` (`Ctrl+Space` on raw TTYs) as `0x00`
  (`\x1b\x00` with Alt) for double-tap leader passthrough;
  (b) ignore `KeyEventKind::Release`/`Repeat` and `KeyCode::Modifier(_)` in
  `LeaderKeyInterceptor`, and guard `Shift+PgUp`/`Shift+PgDn` with
  `!leader.is_pending()`;
  (c) force contrasting `Black`/`White` on `/dev/fb0` block cursor when
  `eff_fg == eff_bg` (honoring DECTCEM `?25h`/`?25l`, hidden in scrollback);
  (d) isolate normal vs alt-screen Kitty placements, clear on `CSI 3 J`/`RIS`,
  and gate dirty-band flushes on `overlays.is_empty() && !prev_kitty_had_overlays`;
  (e) after `LeaderAction::Launch`, drain `tty_mouse` + crossterm events and
  call `terminal::ensure_terminal_sane()`;
  (f) canonical shortcut builtins use `"{text_editor}"` (not `"{editor}"`),
  `{help}` → `assets/docs/index.md` (`bmpager --markdown --remote-images`),
  `{calculator}` → `bashmenu --calc`, `{clock}` → `bashmenu --clock`.
- **Linux TTY Mouse & Touchpad:** Prefer `evdev` (`/dev/input/event*`) with
  automatic GPM cursor suppression (silent `/dev/gpmctl` with `default_mask=0`
  so two cursors never appear), falling back to GPM then `/dev/input/mice`.
  Config lives in `modal-mouse.html` / `{mouse_settings}`.
- **Themes (`bashmenu.themes` / `themeedit`):**
  - Built-in non-deletable `[ default ]` (index 0, no ANSI colors,
    `Modifier::REVERSED`, `[ ]` unfocused inputs, `Ctrl+S` -> Save As) and
    `[ random ]` (index 1). Sort themes alphabetically (case-insensitive);
    deleting active theme falls back to `[ default ]`.
  - Maintain `256`/`16`/`8` tier parity (`COLOR_*` downsampling). `-1` =
    transparent/inherit (never `Color::Reset` `\x1b[49m`). Support 7 activity
    overrides (`bashedit`, `modals`, `menuedit`, `toasts`, `themeedit`,
    `shortcutedit`, `syntax` shared by `bashedit`/`bmpager`).
  - Every theme defines `default_icon: '{nf:>:#f105}'`. `highlight: [fg, bg]`
    spans full pane width; `highlight_text` sets index 0.
  - Keep `ThemeActivity::supported_tokens()`, `activity_override_tokens()`,
    `ymlcheck` `VALID_BASE_COLOR_TOKENS`, and `themeedit` sidebar/picker/flash
    spans/hit-testing in 100% sync (`8:Syntax` via `SYNTAX_PREVIEW_ROWS`).
  - `Ctrl+S` saves if named, `Ctrl+A` Save As, `F5` derive from background
    (image/gradient/Main Menu fallback; clears sub-table overrides, confirms),
    `Ctrl+P` glyph search (works in input modals), `ColorPickerModal` `[F2]`
    Apply to Base & `[F3]` Derive From Background. Always resolve active
    backgrounds via `WallpaperConfig::effective_type()` (and
    `active_gradient_config()`), never raw `background_type`/`fallback_image`.
    Failed title rename clears `is_editing_name`; `F2`/globals stay active;
    `Tab` cycles preview tabs.
- **`menuedit` & `bashedit`:**
  - `menuedit`: `a`/`Insert` add, `d`/`D` duplicate below (`" (Copy)"`),
    `Delete` confirm, `t`/`Ctrl+T` mutate type & prune obsolete fields, `<F4>`
    syncs `--select-path`/`--select-title`/`--title-chain`. `Add` inserts as
    first child when submenu is expanded or sibling below when collapsed (`F6`
    Import pre-selects matching radio option); `F7` Export preserves top-level
    `icon:` under `title:` and confirms overwrites. Every file-backed item type
    (including `imarkdown`/`imh`/`ihtml`) must expose `[Browse...]` in
    `shows_action_browse()` and `File Path:` in `get_action_label_text()`.
  - `bashedit`: colocated `.<filename>.swp` (never `/tmp`), dead PID recovers,
    live PID warns + read-only, flushes every 20 edits / 2s idle / on paste,
    left-truncates long filenames in `SwapRecovery`; desktop keys (`Ctrl+A`,
    `Ctrl+Shift+S`, `Shift+Tab`, `Alt+I`, `Alt+H`); single save toast
    (`std::mem::take`); `<F6>` delegates to `bmpager --markdown --no-file --remote-images --base-dir <dir> <tmp>`; undo cap 100.

## 3. Terminal Safety, UI & Performance
- **Terminal & Child TUIs:** Call `install_panic_hook()` before raw mode. Use
  `guard.suspend_keep_alt` (`BASHMENU_CHILD_ALT=1`) for child TUIs /
  `alt_buffer: true`; `guard.suspend` only for `alt_buffer: false`. Never call
  `terminal.clear()`; use `request_clear()` + DEC 2026 `draw()`. Reset
  `last_activity = Instant::now()` on external command return. Short-circuit
  transitions/animations on zero dimensions.
- **Layout, Widths & Gutters:** 4-col icon slot (`vis_w + pad_w = 4`, strip
  `\u{fe0f}`/`\u{fe0e}` before `UnicodeWidthStr::width()`). Measure borders and
  gutters by visual width (not bytes or BBCode-stripped). Menu items take height
  priority over plugins; status gutter takes width priority over help gutter
  (each <=50%, `shortcuts.yml` order, omit `[UP/DN]: Nav`, `<leader>` last).
  `<F5>` refresh keeps cached plugins visible until new output arrives. Marquee
  overflowing text (`get_marquee_slice`, 4-tick delay, paused in modals;
  `TextInput` exempted).
  Live help/status gutter tinting must cover all outer border edges (left,
  right, bottom) to match `themeedit` preview.
  `wrap_styled_spans()` must preserve intentional leading whitespace on line 0
  (only trim leading spaces on wrapped continuation lines, `!lines.is_empty()`)
  so aligned plugin output (e.g., calendars) is never shifted left.
- **Child-Menu Parity & Arrow Navigation:** Inline submenus, linked external
  menus (`type: menu`/`{menu:...}`), and notebooks share
  `MenuView::is_child_menu_item` (excluding dividers) for both `»`/`«` chevrons
  and directional arrow-key nav: Vertical LTR `Right`=descend/`Left`=pop;
  Vertical RTL mirrors `Left`↔`Right`; Horizontal Carousel `Down`=descend/
  `Up`=pop (same in LTR/RTL); popping at root is a no-op (never quits).
- **HTML Layouts (Shared `bashmenu-tui::layout`):** Follow strict W3C HTML
  specs (nested tables inside `<td><table><tbody>...</tbody></table></td>`,
  never bare `<td><tbody>`). Every HTML-driven binary MUST use the recursive
  stack parser (`parse_layout_template`), recursive solver
  (`solve_section_tree`), and `render_extra_layout_items` so EVERY HTML tag,
  nested table, bordered container `<td>`, and unrecognized mixed-row sibling
  `<td>` renders with zero exceptions. Use `<html lang="{locale.lang}"
  dir="{locale.dir}">` (no hardcoded `lang="en"` except forced-locale presets),
  `<program-name>.html` naming, required `src="..."` in parent HTML for
  sub-layouts (never hardcoded in Rust), mutually disjoint validators +
  `ymlcheck -H`, `settings.<tool>_layout` / `theme.<tool>_layout` / `--layout`,
  and a matching `themeedit` Theme-category layout picker.
  Static layout cells support inline HTML (`<b>`/`<strong>`, `<i>`/`<em>`,
  `<u>`, `<s>`/`<del>`/`<strike>`) and raw BBCode via
  `render_styled_static_text` using tag-stripped visible-width measurement;
  each `<p>` inside a `<td>` creates a separate child `SectionDef`.
  `big_font.rs` ships 9 built-in styles (`system`, `mini`, `thin`, `retro`,
  `led`, `led-bold`, `block`, `compact`, `tall`) plus `BigFontStyle::Unicode`
  (all 27 parsed, including Legacy Computing `outlined`/`segmented`; 20-style
  `BigFontStyle::CLOCK_CYCLE` for `{clock}`/`themeedit` — always derive
  cross-crate picker lists from `CLOCK_CYCLE`, never hardcoded string copies);
  `retro` degrades to `thin` on bare TTYs; 3 rows is the shortest legible floor.
  When adding or editing Unicode block-art, Large Type Pieces, or styled
  punctuation, rasterize bitmaps/vertical metrics directly from the bundled
  TTFs in `defaults/fonts/` (e.g., via `libfreetype.so.6`) rather than guessing
  codepoints. `<object type="clock" />` supports `date-font` (`plain` or any of
  the 27 `UnicodeFont` styles, synced with `widget-clocks.<id>.date-font`,
  `themeedit`, and `ymlcheck`); `sup`/`sub` clocks use inline `˙`/`.`
  separators, `sup` clock dates omit commas, and
  `natural_cell_content_width_with_styles` must measure the styled date width
  so `date-font="wide"` never undersizes `width="auto"` columns.
  `parse_section_border_str` and `padding` accept space, comma, and semicolon
  delimiters for multi-edge and style+edge combinations (e.g.,
  `double, top, bottom`). For multi-row auto-sized grids with fused
  T-junctions, nest a `<table>` inside a bordered `<tbody>` with one `<tbody>`
  per row (`border="bottom"` on non-last rows, `border="right"` on left `<td>`s).
  Built-in widgets like `<object type="clock" ... />` are not `type="plugin"`.
- **Modals, Mouse & Components:** Handle `MouseEventKind::Down(MouseButton::Left)`
  directly; test `is_close_button_clicked` on `[X]`. Top-to-bottom,
  left-to-right tab order; wrap/clamp modal text (`wrap_prompt_text`); modal
  footers use `styles.help_text` (never `styles.gutter`); `MessageModal`
  renders MD headings/tables + scrollbar; `HelpModal::with_last_col_bbcode`
  only for BBCode preview tables; `FilePickerModal` dotfile toggle
  (`h`/`H`/`.`/`Ctrl+H`); `NoteViewer` uses `Modifier::REVERSED` and preserves
  viewport position across Edit→Save→View; `TextInput`
  cursor matches fg; Unicode-safe editing + clipboard; toasts bottom-right
  (`▌`, dismiss on timeout/click, never run empty commands).
  When adding or editing modal footer hints or checkbox rows, verify all tokens
  fit inside `window_w - 2*pad - 2`, keep `ModalEvalFlags` predicates identical
  to render/hit-test predicates, and assert full rendered labels (including
  trailing `[F2]`/`[F3]`/`Esc:Cancel` keycaps) in render tests so 1-col right-
  edge clips never slip through.
- **Scroll Clamping:** Clamp `ScrollDown` to `max_scroll` (and `ScrollUp` via
  `saturating_sub`) in input handlers—never accumulate unclamped scroll offsets
  that only clamp during `render()`. Coalesce queued mouse-scroll bursts via
  `defer_redraw_for_queued_input` for scrollable modals (`InteractiveForm`) and
  preserve `prev_need_redraw` on no-op boundary ticks so hammered scrolls never
  queue invisible-row lag. Support `scrollbar="true|false"` on
  `<td id="modal-body">` (keep `ThemePickerModal` clean without a scrollbar).
- **`[IMH]`, PTY, Syntax & Companion Tools:**
  - `[IMH]`: shared `bashmenu-core::html`, `<section>`, `<form>`/`<fieldset>`/
    `<row>`/`<col>`, `BASHMENU_FORM_JSON`, `--ui-rpc-goto`/`--ui-rpc-set-content`.
    Full-screen `[IMH]` renders edge-to-edge with zero modal shadow. Every YAML
    frontmatter key is exposed as `{var:<key>}` inside that document (caller
    overrides take precedence). Manual `Refresh` updates the modal in place
    without dismissing or flashing it.
  - **Markdown, BBCode & Unicode Font Parity (IMH + `bmpager`):** Coalesce
    consecutive `pulldown_cmark` `Event::Text` fragments (via `peekable()`)
    before scanning BBCode tags so `[` / `]` splits never break `[font=...]` or
    color tags. Persist BBCode/font state across inline events (`<br/>`) via
    `BbcodeParserState` (`bashmenu-tui`) and `bbcode_font_stack`/`html_font_stack`
    (`bmpager`), resetting at every block boundary (`Paragraph`, `Heading`,
    `Item`, `BlockQuote`, `TableCell`, `Table`, `CodeBlock`, `Rule`) so unclosed
    tags never leak. Inside Markdown table cells, `<br>`/`<br/>`/`<br />` and
    `HardBreak` must emit explicit `\n` multi-line breaks (sizing `nat_w` from
    the widest logical line and trimming ASCII spaces around breaks while
    preserving `\u{00A0}`). Support all 27 `UnicodeFont` styles in both IMH and
    `bmpager` (BBCode + HTML `<font face="...">`/`font="..."`), keep `#anchor`
    slugs derived from raw unstyled heading text, and rebuild `bmpager` Markdown
    lines if `/dev/fb0` TTF init flips `unicode_fonts_enabled()`.
  - **`{clock}` Timers:** Background countdown timers must deliver alerts
    across all child views, modals, editors, and `bm-kitty`.
  - `StreamOutputModal` (`Interactive` PTY+VT100): answer DSR/CPR/DA/OSC
    queries (`vt_query_tail`), normalize HVP `f`->CUP `H`, optional
    `show_command: true`.
  - `syntect` (`default-fancy`): `DocumentHighlighter` per-line cache +
    `Scope::is_prefix_of()` (no `scope.build_string()` in hot loops); O(N)
    Markdown highlighter in `syntax.rs`; zero per-cell heap allocs in `bashedit`.
  - `bmpager`: plain text by default (opt-in `-i`/`--imh`/`--markdown`/
    `--html`), `--wrap` reflows both, expand `\t` to 8-col stops in
    `clip_ansi_line`, left-click follows links.
  - `cheat`: `-w`/`--web [QUERY]` via `curl` (`https://cheat.sh`, attributed in
    help/docs), `-t`/`--tty` stdout.
  - CLI `--help`: `preinit_locale_from_args`, `t!("cli.<tool>.*")`, 100%
    `en_us`/`es_es`/`ar_sa` parity (`cargo run -p ymlcheck-cli -- -l locales/*.yml`),
    aligned option columns (no bleed).

## 4. Safety, Quality & Documentation
- **Pre-Commit Suite:** `cargo fmt --all --check`, `cargo clippy --workspace
  --all-targets -- -D warnings`, `RUSTDOCFLAGS="-D warnings" cargo doc
  --workspace --no-deps`, `cargo test --workspace`, `cargo audit`,
  `make ymlcheck`,
  `shellcheck *.sh defaults/scripts/*.sh defaults/plugins/*/*.sh`,
  `wc -c .agents/rules/invariants.md` (<=24,000 bytes).
- **Hard Bans:** Never bind `<F11>`; no naked `.unwrap()`/`.expect()` in
  runtime loops; no inescapable loops (`Esc`/`q`/`Ctrl+C`); no hardcoded paths
  or secrets; no hardcoded user-facing strings (use `t!(...)`); no hardcoded
  color emojis in Rust UI pickers/widgets/previews (use Nerd Font glyphs or
  `{nf:...}`); pure-Rust deps only (no `serde_yml`/`libyml`); no external
  WM/tool deps (`kmscon`/`fbterm`).
- **Testing:** Reproduce bugs against unmodified defaults in a failing test
  first; add cross-view parity assertions. `CARGO_BIN_EXE_<bin>` tests live in
  that crate's `tests/`; cross-crate runs use `cargo ... -p <pkg> --bin <bin>`.
  Any test mutating process-global `UNICODE_FONTS_OVERRIDE` must hold a shared
  crate mutex (`UNICODE_TEST_LOCK`/`UNICODE_LOCK`, poisoned-safe) and restore
  `None` via a panic-safe RAII drop guard.
- **Docs & Scripts:** `///` doc comments <80 cols (`<https://...>`, backtick
  `[tokens]`). Keep 6 doc tiers in sync (`bashmenu-tui`, `menuedit-cli`,
  `bashedit-cli`, `bmpager-cli`, `assets/docs/*`, `assets/bashmenu.1`). Shell
  scripts start with `#!/usr/bin/env bash` (or `#!/bin/sh` for POSIX entrypoints)
  and a `# ====` doc header containing `# SCRIPT:`, `# DESCRIPTION:`, `# USAGE:`,
  and **`# DEPENDENCIES:`** (`none` or comma-separated `tool[:min_version]` on
  the same or indented `#   ` continuation lines; optional integrations belong in
  `# OPTIONAL:`). `install.sh` dynamically parses `# DEPENDENCIES:` across
  `defaults/scripts/*.sh` and `defaults/plugins/*/*.sh` to drive its interactive
  dependency wizard. Install user tools to `$HOME/.local/bin`. Wrap Markdown
  prose to <=80 cols and leave blank lines around `---` horizontal rules.
  Keep built-in `<object>` widgets (`clock`, `banner`, `plugin`), `<widget>`,
  and bundled plugin docs centralized in `assets/docs/widgets.md` (link from
  `layouts.md` and `plugins-and-scripts.md` instead of duplicating).
- **Units Standard:** All weights, measurements, and temperatures default to
  **`metric`** (`°C`, `km/h`, etc.), resolving in order:
  `CLI flag > BASHMENU_UNITS > bashmenu.yml user.units > locale inference (LC_ALL/LC_MEASUREMENT/LANG territory US/LR/MM -> imperial) > metric`.
  `defaults/bashmenu.yml` ships `user.units: metric`; `install.sh` infers
  `user.units` when seeding a fresh config, and `bashmenu-core` infers it if
  absent from `bashmenu.yml`.

## 5. Issues & Install/Uninstall
- **GitHub Issues:** `gh issue` is authoritative (`Closes #<n>` in PR).
  Precedence: `CRITICAL`>`BUG`>`RESPONSIVENESS`>`UI`>`FEATURE`>`REQUEST`>
  `RESEARCH`. Post brief status updates every 2 min on tasks >1 min.
- **`install.sh`:** Release build (`--workspace`); install all 9 binaries
  (`bashmenu`, `bm-kitty`, `ymlcheck`, `menuedit`, `shortcutedit`,
  `themeedit`, `bashedit`, `bmpager`, `cheat`) + `bm` symlink + `bashmenu.1`;
  non-destructive config seed; `--merge` (`menuedit --merge` + `.bak` +
  `ymlcheck -m` rollback); `--update-menu` (`.bak`); dynamic `# DEPENDENCIES:`
  scanner & per-dependency interactive wizard (`--no-deps` to skip); `--notify`
  (best-effort `notify-send` on finish); summary banner lists `cheat`.
- **`uninstall.sh`:** Remove all 9 binaries + `bm` + `bashmenu.1`; prompt keep
  `~/.config/bashmenu` (`[Y/n]`); support `-k`/`--keep-*`, `--remove-*`, `-y`.

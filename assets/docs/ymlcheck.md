# ymlcheck

<a id="index"></a>
## Index

- [← Documentation Index](index.md)
- [Purpose](#purpose)
- [Command-Line Options](#cli-options)
- [Validation Modes](#modes)
- [Exit Codes](#exit-codes)
- [Examples](#examples)

---

<a id="purpose"></a>
## Purpose

`ymlcheck` validates YAML syntax, BashMenu configuration schemas, all 22
BashMenu app and modal HTML layout templates, and Interactive Markdown/HTML
(`[IMH]`) documents (including embedded script blocks) from the command line.

It exists to catch typos, missing keys, out-of-range settings and color
values, unknown menu item types, invalid shortcut bindings, malformed
notebooks, missing cheat directories, invalid layout templates, and missing
translation keys before `bashmenu` or its companion tools load those files.
You can run it manually after editing a file or automatically in scripts and
continuous integration (CI) checks (for example, `install.sh --merge` runs
`ymlcheck -m` to verify merged menus).

---

<a id="cli-options"></a>
## Command-Line Options

| Flag | Alias | Description |
| :--- | :--- | :--- |
| `<FILES...>` | — | One or more YAML or layout HTML files to validate. |
| `-y`, `--yaml` | — | Check YAML syntax only (default). |
| `-c`, `--config` | — | Validate as `bashmenu.yml`. |
| `-m`, `--menu` | — | Validate as `bashmenu.mnu`. |
| `-t`, `--themes` | `--theme` | Validate as `bashmenu.themes`. |
| `-s`, `--shortcuts` | `--shortcut` | Validate as `shortcuts.yml`. |
| `-n`, `--notebook` | `--notes` | Validate a folder-based Markdown notebook directory (`.notebook.yml` + `*.md`). |
| `-C`, `--cheat` | — | Validate as `cheat.yml`. |
| `-H`, `--layout` | `--html` | Validate any of the 22 app or modal layout templates (`layouts/*.html`). |
| `-i`, `--imh` | `--imarkdown`, `--ihtml` | Validate an Interactive Markdown/HTML (`[IMH]`) document (`.md`, `.html`, `.htm`). |
| `--no-lint-scripts` | — | With `-i`/`--imh` (or auto-detect): skip external script linters. |
| `--allow-perl-check` | — | With `-i`/`--imh` (or auto-detect): opt in to `perl -c` (executes `BEGIN`/`use` blocks). |
| `-l`, `--locale` | — | Validate as a locale YAML file. |
| `-h`, `--help` | — | Print help information and exit. |
| `-V`, `--version` | — | Print version and build channel (`<version> \| Weekly\|Nightly\|Testing\|Dev: <sha>`) and exit. |

The mode flags (`-y`, `-c`, `-m`, `-t`, `-s`, `-n`, `-C`, `-H`, `-i`, `-l`) are
mutually exclusive. When no explicit mode flag is given, `ymlcheck`
automatically selects `[IMH]` validation for `.md`, `.html`, or `.htm` files
that begin with a `bashmenu --imh`/`--imarkdown`/`--ihtml` shebang or declare
`interactive: true` in YAML frontmatter.

---

<a id="modes"></a>
## Validation Modes

- **`-y` / `--yaml`:** Parses the file as YAML without applying BashMenu
  schema rules.
- **`-c` / `--config`:** Checks `bashmenu.yml` structure, non-empty `theme`,
  and setting bounds (`tabstop`, `toast_timeout`, `help_gutter_delay`,
  `transition`, `transition_speed`, `modal_animation`,
  `modal_animation_speed`, `marquee_speed`, `framebuffer`,
  `framebuffer_font`, `nerd_font_width`, `background` options, and `plugins`
  fields):
  - **`settings.transition`:** `fade`, `curtain`, `dissolve` (`dither`,
    `pixel`), `matrix` (`rain`, `cyber`), `slide_left` (`slideleft`,
    `slide`), `slide_right` (`slideright`), `blinds` (`venetian`, `slats`),
    `iris` (`zoom`, `box`), `wipedown` (`wipe_down`, `blind`, `roll`),
    `shatter` (`explode`, `explosion`, `blast`), `vortex` (`swirl`,
    `spiral`, `blackhole`), `crt` (`tv`, `beam`), `glitch` (`static`,
    `tear`), `instant`, `none` (`disabled`, `off`, `0`, `false`).
  - **`settings.modal_animation`:** `zoom` (`shrink`, `grow`, `scale`),
    `explode` (`explosion`, `implode`, `shatter`, `blast`), `crt` (`tv`,
    `beam`), `drop` (`bounce`, `gravity`), `vortex` (`swirl`, `spiral`,
    `blackhole`), `glitch` (`static`, `tear`), `none` (`disabled`, `off`,
    `false`, `0`, `instant`).
  - **`settings.framebuffer`:** `auto`, `image`, `true`, `false` (and
    boolean aliases `1`, `0`, `yes`, `no`, `on`, `off`).
  - **`settings.framebuffer_font`:** Must be a non-empty string (`auto`,
    `none`, a font filename, or a `.ttf`/`.otf` path).
  - **`settings.background.renderer`:** Accepts `pixel`, `ansi`, or `auto`
    (case- and whitespace-insensitive).
  - **Speed settings:** `transition_speed` and `modal_animation_speed`
    accept `fast`, `normal`, `slow`, `quick`, `medium`, `default`, or any
    positive integer ms (`> 0`). `marquee_speed` accepts `fast`, `normal`,
    `slow`, or any positive integer ms (`> 0`; clamped to `50..2000` ms at
    runtime).
- **`-m` / `--menu`:** Checks `bashmenu.mnu` hierarchy and verifies every
  item `type` (including `builtin`), `execution_mode` (`console`, `streaming`,
  `interactive`, `kitty_console`), `window_percent`, `tabstop`, `submenu` block,
  `radio` `key` or `action`, and `inject_block` `template` and `target` fields.
- **`-t` / `--themes`:** Checks `bashmenu.themes` for valid `256`, `16`,
  and `8` color tiers, valid base and activity-override token names, color
  ranges, `window` border keys, `background.renderer` (`pixel`, `ansi`, or
  `auto`), `toast.style`, `widget-clocks.<id>` settings (`format`, `font`
  including all 9 big fonts and 27 Unicode fonts, `date-font` (`plain` or any
  of the 27 Unicode fonts; see [fonts.md](fonts.md)), `align`, `color-token`,
  `timezone`, `label`, `show-timezone`, and `label-pos`), and `widget-plugins.<id>` attributes
  (`token`/`color-token`/`active-token`, `tint`/`tint-opacity`,
  `tint-borders`, `refresh`, and `align`).
- **`-s` / `--shortcuts`:** Checks `shortcuts.yml` structure, validates
  `leader_key` and shortcut key specifications against reserved-key rules,
  requires non-empty `description` on non-`builtin` entries, checks for
  duplicate active key bindings, and verifies `window_percent` bounds.
- **`-n` / `--notebook`:** Expects a folder-based Markdown notebook directory
  or a notebooks root containing notebook subfolders (rejecting plain files).
  Recurses into nested subfolders (skipping hidden dotfiles, reserved
  `attachments/` directories, and directory symlinks), validates every
  `.notebook.yml` (valid YAML and non-empty `title`), checks all `*.md` notes
  (including tombstones) for YAML frontmatter errors, empty titles, and
  duplicate live titles per folder, and enforces global `id` (UUID) uniqueness
  across all folders.
- **`-C` / `--cheat`:** Checks `cheat.yml` for a YAML mapping containing a
  non-empty `dir` string key.
- **`-H` / `--layout`:** Checks an HTML-inspired TUI layout template
  (`layouts/*.html`, not strict HTML5/CSS) against all 22 mutually exclusive
  layout families: the 7 app layouts (`bashmenu`, `bashmenu-notes`, `menuedit`,
  `menuedit-inspector`, `bashedit`, `themeedit`, `shortcutedit`) and 15 modal
  layouts (`modal.html` plus 14 specialized modal templates, including
  `modal-calculator.html`, `modal-clock.html`, `modal-datepicker.html`,
  `modal-timepicker.html`, and `modal-datetimepicker.html`). Strictly rejects
  invalid or
  contradictory `border="..."` attributes (including on
  `<object type="plugin" ... />`), malformed `padding="..."` values (1, 2, or
  4 integers separated by whitespace, `,`, or `;`), and invalid clock
  `date-font`, `label`, `show-timezone`, or `label-pos` settings. See
  [layouts.md](layouts.md).
- **`-i` / `--imh` (aliases `--imarkdown`, `--ihtml`):** Validates Interactive
  Markdown/HTML (`[IMH]`) documents in two passes (see [imh.md](imh.md)):
  - **Native zero-dependency pass (always on):** Checks YAML frontmatter syntax
    and known keys (`title`, `width`, `height`, `interactive`, `refresh`,
    `refresh_action`, `vars`), warns on unknown keys, validates `width`/`height`
    (`1..=100%`), `refresh` (`>= 1`), and scalar-map `vars`, detects duplicate
    script/page/control IDs, flags dangling `{run:...}`, `action`,
    `refresh_action`, `<a href="#...">`, and `page` references, warns on
    undeclared `{var:<name>}` uses (automatically treating the 6 known
    frontmatter keys `title`, `width`, `height`, `interactive`, `refresh`, and
    `refresh_action` as declared), checks structural HTML balance (`section`,
    `row`, `col`, `fieldset`, `textarea`, `body`, `center`, plus `<form>`),
    warns on `<a href="#...">` nested inside `<center>` and empty script
    blocks, and checks canonical BBCode balance via
    `bashmenu_tui::is_bbcode_tag` (including `[/]` universal reset).
  - **Polyglot script linting pass (skip with `--no-lint-scripts`):** Prints
    `[SKIP]` cleanly when an external tool is not on `$PATH`. `shellcheck`,
    `python3`, `ruff`, `php -l`, `fish --no-execute`, and `perlcritic` remap
    line numbers back to the source `.md`/`.html` file; `node --check`,
    `luac -p`, and `ruby -c` report the script block's start line.

    | Language tag(s) | Linter(s) invoked |
    | :--- | :--- |
    | `bash`, `sh`, `shell`, `dash`, `ksh`, `zsh` | `<shell> -n`, plus `shellcheck -s <dialect> -f json -` (skipped for `zsh`) with a virtual preamble declaring `BASHMENU_BIN`, `BASHMENU_IPC_SOCK`, `BASHMENU_FORM_JSON`, `BASHMENU_VARS_JSON`, `BASHMENU_LOCAL_DIR`, `BASHMENU_REPO_DIR`, form control IDs, and declared `BASHMENU_VAR_*` vars |
    | `python`, `python3`, `py` | Pure-AST `python3 -c 'import ast, sys; ...'` (no code execution) + optional `ruff` |
    | `node`, `js`, `javascript`, `mjs`, `cjs` | `node --check` (via a `0600` `O_CREAT\|O_EXCL` temp file) |
    | `php` | `php -l` (auto-prepends `<?php\n` if omitted) |
    | `lua` | `luac -p -` |
    | `ruby`, `rb` | `ruby -c -` |
    | `fish` | `fish --no-execute` |
    | `perl`, `pl` | `perlcritic` (static AST); `perl -c -` only with `--allow-perl-check` |

  - **CI gate:** `.github/workflows/rust-app.yml` excludes `defaults/imh/*`
    from `docs_only` and runs
    `cargo run --bin ymlcheck -- --imh defaults/imh/*.md defaults/imh/*.html`
    on every build.
- **`-l` / `--locale`:** Checks a translation file (such as
  `locales/es_es.yml`) for key parity and placeholder variable parity against
  the default `en_US` catalog.

---

<a id="exit-codes"></a>
## Exit Codes

| Code | Meaning |
| :--- | :--- |
| `0` | All specified files passed validation. |
| `1` | One or more files failed validation or could not be found. |

---

<a id="examples"></a>
## Examples

```bash
ymlcheck -c defaults/bashmenu.yml
ymlcheck -m defaults/bashmenu.mnu
ymlcheck -t defaults/bashmenu.themes
ymlcheck -s defaults/shortcuts.yml
ymlcheck -n defaults/notebooks
ymlcheck -n ~/.config/bashmenu/notebooks
ymlcheck -n defaults/notebooks/Notes
ymlcheck -C cheat.yml
ymlcheck -H layouts/menu.html
ymlcheck -H layouts/note-layout.html
ymlcheck -i defaults/imh/*.md defaults/imh/*.html
ymlcheck --imh --no-lint-scripts defaults/imh/dashboard_classic.html
ymlcheck defaults/imh/dashboard_classic.html
ymlcheck -l locales/es_es.yml
```

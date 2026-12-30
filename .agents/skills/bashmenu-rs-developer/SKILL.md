---
name: bashmenu-rs-developer
description: Core developer guidelines for the multi-platform BashMenu Rust
  (bashmenu-rs) project. Use when modifying Rust crates, Cargo workspaces,
  shell scripts, menu configurations, themes, or writing tests.
---

# Skill: BashMenu Rust Core Developer

## 1. Scope & Authoritative Rules
- **Authoritative Invariants:** All permanent operational rules, safety checks,
  UI/theme/editor contracts, and git/PR workflows live in
  `.agents/rules/invariants.md` and `.agents/rules/git-workflow.md`. Read and
  follow them without exception (especially `#1 CEO-to-Shareholder Guardrail`,
  `#2 Writer Agent & Source-Code Mastery`, and the `Root-Cause Approval Gate`).
- **Scope:** Rust workspace crates, shell scripts (`bashmenu.sh`, `install.sh`,
  `uninstall.sh`, `defaults/scripts/*.sh`), configs (`defaults/*`), tests, and
  documentation (`assets/docs/*`, `assets/bashmenu.1`).
- **Efficiency** ALWAYS be on the lookout for how to make the code more
  efficient without loss of quality or function. Always aim for the smallest
  memory footprint possible. Also make sure that there are no long pauses that
  cause code to temporarily hang without explaining to the user what is 
  happening.

## 2. Workspace Architecture
| Crate / Path | Type | Responsibility |
| :--- | :--- | :--- |
| `crates/bashmenu-core` | Lib | Config/YAML schemas, 6-tier macros, HTML/IMH parser, glyphs, plugins, i18n, syntax. |
| `crates/bashmenu-tui` | Lib | Ratatui widgets, HTML layouts, borders, drop shadows, pickers, modals, BBCode, fb0. |
| `crates/bashmenu-cli` | Bins (`bashmenu`, `bm-kitty`) | Main menu loop, item dispatcher, PTY/streaming modals, `[IMH]` runner, plugins, `/dev/fb0` Kitty wrapper. |
| `crates/menuedit-cli` | Bins (`menuedit`, `shortcutedit`) | Visual `bashmenu.mnu` tree editor, `--merge`, and `shortcuts.yml` editor. |
| `crates/themeedit-cli` | Bin (`themeedit`) | Split-screen `bashmenu.themes` editor with 8 live activity previews. |
| `crates/bashedit-cli` | Bin (`bashedit`) | Multi-tab Unicode text editor with colocated `.swp` crash recovery. |
| `crates/bmpager-cli` | Bin (`bmpager`) | Terminal pager with opt-in `--imh`/`--markdown`, syntax, and clickable links. |
| `crates/cheat-cli` | Bin (`cheat`) | Local Markdown cheatsheet search and `https://cheat.sh` (`--web`) viewer. |
| `crates/ymlcheck-cli` | Bin (`ymlcheck`) | YAML syntax and schema linter (`-y`, `-c`, `-m`, `-t`, `-s`, `-l`). |
| `defaults/` | Configs | Canonical `bashmenu.{yml,mnu,themes}`, `shortcuts.yml`, `cheat.yml`, `notebooks/Notes/`, `layouts/`, `scripts/`, `templates/`. |

## 3. Pre-Commit Verification Suite
```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
cargo test --workspace
cargo audit
shellcheck *.sh defaults/scripts/*.sh
wc -c .agents/rules/invariants.md  # Must be <= 24,000 bytes
```

## 4. Quick Reminders
- **Adaptive Glyphs:** `{nf:<char>:<nerd_hex>:<emoji>}` resolves Emoji ->
  Nerd Font -> Char -> theme `default_icon` (`{nf:>:#f105}`).
- **Menu Serialization:** Use `bashmenu_core::menu::dump_menu_yaml()` (2-space
  indented label-as-key sequences, pruned default booleans).
- **Drop Shadows (`ModalFrame`):** 2-cell right, 1-row bottom using
  `window.shadow_char` (default `░`); inner bounds <= 78x29; action buttons
  use 2-line borders (min width 16).
- **Schema Validation:** Run `cargo run -p ymlcheck-cli -- -c/-m/-t/-s/-l`
  whenever changing config, menu, theme, shortcut, or locale schemas (installed
  `ymlcheck` embeds compile-time `en_us.yml` and will be stale after locale edits).
- **HTML Layout Rollout Checklist:** (1) `defaults/layouts/<tool>.html`
  (`lang="{locale.lang}" dir="{locale.dir}"`, `src="..."` for any sub-layout);
  (2) `bashmenu-tui::layout` disjoint validator, loader (`active_layouts_config_dir`),
  `solve_section_tree` geometry solver (capturing sibling `<td>`s into
  `extra_items`), and `build_<tool>_layout_picker_modal`; (3) `bashmenu-core`
  `Settings`/`Theme` `<tool>_layout`; (4) binary `--layout` +
  `render_extra_layout_items`; (5) `ymlcheck -H` + `locales/*.yml` parity;
  (6) `themeedit-cli` Theme-category picker.
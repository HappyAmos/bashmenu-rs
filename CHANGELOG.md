# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- feat(layouts): add `menu-clock-split.html` preset (top LED clock, 50/50 split with `#menu` left and `storage`/`memory` right, and a 2-column `#plugins` footer with `otd` left and `weather`/`man-roulette`/`vitals` right)
- feat(layout,themeedit,ymlcheck): support multi-edge HTML `border="..."` combinations (`top`, `bottom`, `left`, `right`, optional style `theme`/`single`/`double`/`rounded`/`round`, `all`/`box`/`true`/`1`, `none`/`false`/`0`) with endpoint-gated corners and T-junctions; accept ASCII whitespace, `,`, and `;` delimiters on both `border="..."` and `padding="..."`; enforce strict `ymlcheck -H` validation rejecting invalid/contradictory `border="..."` (including on `<object type="plugin" ... />`); add `<object type="clock" ... />` `label`, `show-timezone` (`auto|true|false`, live DST-aware `(UTC±H[:MM])`, auto-derived IANA place names, compact 1-row `date="false"` mode), and `label-pos` (`inline|top|bottom|left|right|start|end`, RTL mirroring, narrow fallbacks), also exposed in `themeedit` and validated by `ymlcheck -H` and `ymlcheck -t`
- feat(menu): add directional arrow-key submenu navigation (vertical LTR: `Right` enters / `Left` pops; vertical RTL `dir="rtl"`: `Left` enters / `Right` pops; `horizontal-carousel`: `Left`/`Right` move, `Down` enters / `Up` pops; no-op at root) and show consistent `»`/`«` chevrons on inline submenus, linked external menus, and notebooks
- feat(ci,theme): unify `make ymlcheck` across the local `Makefile` and `.github/workflows/rust-app.yml` (validating defaults, locales, layouts, and IMH docs)
- feat(imh): add read-only `{var:<name>}` SPA parameters (precedence: frontmatter `vars:` < `<body data-*="...">` < `bashmenu.mnu` `vars:` / CLI `--var KEY=VALUE`), hyphen/underscore key normalization, injection-safe template and control expansion (skipping fenced code blocks and `<script>` bodies, keeping `{{var:<name>}}` literal), `BASHMENU_VARS_JSON` and `BASHMENU_VAR_<UPPER_SNAKE>` script env vars, and dogfooded `defaults/imh/dashboard_classic.html`
- feat(ymlcheck): add `-i`/`--imh` (aliases `imarkdown`, `ihtml`) validator with auto-detection, `--no-lint-scripts`, `--allow-perl-check`, zero-dep native checks (frontmatter, duplicate IDs, cross-refs, undeclared `{var:<name>}` warnings, HTML/BBCode balance via `is_bbcode_tag`, `<a href="#...">` inside `<center>` trap), table-driven polyglot script linting (`shellcheck` virtual BashMenu preamble, Python AST + optional `ruff`, `node --check`, `php -l`, `luac -p`, `ruby -c`, `fish --no-execute`, `perlcritic` with opt-in `perl -c`), and CI gate in `.github/workflows/rust-app.yml`
- feat(imh): move all 6 interactive IMH documents (`dashboard_classic.html`, `dashboard_compact.md`, `dashboard_tabs.html`, `imh_demo.html`, `playground.md`, `environment.md`) from `assets/` to `defaults/imh/`, sync them to `~/.config/bashmenu/imh/` via `install.sh`, `get.sh`, and `bm --update --update-imh` (saving `.bak` for modified/untracked copies), seed real `layouts/` and `imh/` directories under `--local`, and recognize `templates/` and `imh/` in `.zip` config bundles
- feat(macros): add live directory placeholder pairs `{layouts_dir}`/`{layouts}`, `{plugins_dir}`/`{plugins}`, `{imh_dir}`/`{imh}` (under `{config_dir}`), and `{assets_dir}`/`{assets}` (`{dev_dir}/assets` in `--repo`, `{config_dir}/assets` in standard and `--local`); update `defaults/bashmenu.mnu` to use `{imh}/...` and `{assets}/...`, and update `assets/about.md` with `{assets_dir}`, `{imh_dir}`, `{layouts_dir}`, and `{plugins_dir}` (sorted, removing `{layout_file}`)
- feat(imh): add YAML frontmatter `refresh: <seconds>` (e.g. `5`, `"10s"`) and optional `refresh_action: <name>` for non-blocking background auto-refresh (passes `--auto-refresh`, allows `SetVar`/`SetContent`/`Toast`/`Placeholder`, rejects `Param`/`Message`/`ClipboardCopy`/`GotoPage` with `cancelled: true`, and cancels in-flight refreshes cleanly on exit or user action)
- feat(imh): add three full-screen experimental system dashboards in `assets/` (`dashboard_classic.html`, `dashboard_tabs.html`, and `dashboard_compact.md`)
- feat(themes): unified `Background Type` (`Solid` | `Image` | `Gradient`), procedural 2-color gradients (`start`, `end`, `direction`, `style`), text-mode wallpaper fallback (`fallback_image`), and updated `modal-background.html` slots (`bg-fallback-mode`, `bg-fallback-image`)
- feat(plugins): HTML5 `data-*` plugin variables (`{var:<name>}` and `BASHMENU_PLUGIN_<UPPER_SNAKE>` env vars) with instant cache invalidation; migrated `top-procs` (adding `--sort cpu|mem`), `storage`, `sys-alerts`, `notes-digest`, `git-pulse`, `peers`, and `watchdog` off `bashmenu.yml` `user.*`
- feat(themeedit): `data-<name>-valid` plugin variable constraints (choice-list `RadioModal` + inline `[-]`/`[+]` cycling; int/float range steppers + range-validated `InputModal`)
- feat(plugins): add fixed-width human-readable `RAM` (RSS, `K`/`M`/`G`/`T`) column to `top-procs` (`CPU     MEM      RAM  PROCESS`) and sort `--sort mem` (`memory`/`ram`/`rss`) by exact integer RSS KiB

### Changed
- chore(layouts,themes): update `menu-carousel-h-centered.html` with a multi-pane `#status-grid` (`watchdog`, `peers`, `git-pulse`, `sys-info`, plus 4 `thin` 24h world clocks using `show-timezone="auto"`), update `menu-carousel-v-centered.html` (`visible-siblings="4"`, bordered `#active_tag` and `#plugins`) and `menu-tag-below.html` (bordered `{menu.data}` band and `#plugins`), and update `defaults/bashmenu.themes`

### Removed
- chore(assets): remove `assets/wallpapers/abstract.png`

### Fixed
- fix(theme,layout): register and map the `column_ruler` layout token in `crates/bashmenu-tui/src/layout/mod.rs`
- fix(notebooks,gutter,imh): anchor viewport when toggling Notebooks -> Notes between Edit and View; match full outer-border tinting parity on Help and Status gutters; render full-screen `[IMH]` documents (`width: 100%` and `height: 100%`) edge-to-edge with zero margins or shadow
- fix(imh): accept missing `.html` paths alongside `.md` in `type: imarkdown | imh | ihtml` menu launch fallback (`crates/bashmenu-cli/src/main.rs`)
- fix(imh): coalesce consecutive `pulldown-cmark` `Event::Text` fragments for intact BBCode rendering, escape `[bbcode](` safely outside code blocks/spans (when a matching closing tag is on the same line, preserving real Markdown links), and preserve NBSP (`\u{00A0}`) for columnar alignment in `markdown.rs`
- fix(imh): make `{radio:...}` `Up`/`Down`/`k`/`j` keys scroll the modal on horizontal radios and past the top/bottom edges of vertical radios (while `Left`/`Right`/`h`/`l` cycle with wrap-around)
- fix(fb0): add `DisplayWakeTracker` to auto-repaint `/dev/fb0` without `F5` on system suspend/resume (`CLOCK_BOOTTIME - CLOCK_MONOTONIC` >= `1000ms`), ACPI lid open (`/proc/acpi/button/lid/*/state`), DRM DPMS `On` count increase (`/sys/class/drm/*/dpms`), and framebuffer power-state recovery (`/sys/class/graphics/<fb>/state`)
- fix(bm-kitty): honor DEC Private Mode `?2026` synchronized output (`\x1b[?2026h` / `\x1b[?2026l`) with a `250ms` safety timeout for tear-free atomic frame swaps on `/dev/fb0`
- fix(bm-kitty): fall back child PTY `$TERM` via installed terminfo (`xterm-kitty` -> `xterm-256color` -> `xterm`) while keeping `COLORTERM=truecolor`, `TERM_PROGRAM=bm-kitty`, and Kitty APC replies; remove terminfo dependencies in `terminal_radar.sh` (`\033[H\033[2J` + `stty size`); switch `Weather Radar [weather.gov]` in `defaults/bashmenu.mnu` to `exec_mode: kitty_console`
- fix(layout): thread `LayoutTextContext` into `LeafCell` and `ExtraLayoutItem` so nested `<p>`/`<table>` inside `<td>` no longer break `{menu.*}`, `{version}`, `{build}`, or `{plugin:...}` expansion in sibling cells; implement `overflow="marquee"` for static `<td>`/`<p>` cells driven by `MenuView`'s marquee timer; set `#ctx-data` to `overflow="marquee"` and `padding="0 1 0 1"` in `menu-dashboard.html`
- fix(layouts): fix `#gutter` border tint (`tint_borders`) and trim collapsed `#gutter` to `max-height="1"` in `menu-dashboard.html`

## [0.1.20] - 2026-12-25

### Added
- feat(exp): plugin folder bundles, 7 new plugins, menu-dashboard, webopen.sh & layout engine fixes (#258)
- feat(exp): plugins, layout border/padding, modal/leader animations, and docs sync (#257)

### Changed
- chore(sync): sync v0.1.19 release bump and CI fixes to dev (#255)

## [0.1.19] - 2026-12-24

### Added
- feat: promote exp batch (non-destructive layout/template updates, gated testing workflow, plugin widgets) (#253)
- feat: multi-clock widget-clocks, timezone support, and system font (#251)
- feat(plugins): HTML plugin fragments and per-theme widget-plugins overrides (#250)
- feat(themeedit): Widgets/widget-clock overrides and layout/theme updates (#249)
- feat(themeedit): add divider below expanded Tinted submenu items (#244)
- feat(themeedit,tint): per-ID theme tint tokens, tint_borders default on, and Bilby fixes (#242)
- feat(layout,theme): tbody background tints + themeedit big-font hit-test fix (#240)
- feat(themeedit): show HTML layout token aliases below preview pane (#239)
- feat(big-font): add 3-row mini and thin font styles (#237)
- feat(layout): support inline HTML formatting tags and BBCode in static cells (#236)
- feat(tui): dynamic {menu.*} and safe placeholders in menu HTML layouts (#230)
- feat(bashedit): add Shift+F8 HTML/Layout Reference and Shift+F6/Shift+F8 help gutter items (#229)
- feat(core,ci,docs): conditional boolean placeholder modifiers, config duplicate-key guard, auto nightly on dev (#218)
- feat(tui,core,bashedit,docs): live {installed}/{usergroup} macros, caller command gating, TTY modifiers/mark mode, Notes TODO click, screensaver exec_mode, and docs (#217)
- feat(tui,docs): add clock timer alarm/mute/SSH alerts and sync docs (#215)
- feat(install): SSH/TTY detection in get_term_em.sh and non-destructive script update tracking (--update-scripts) (#212)
- feat(tui): add 5-style big-font engine, clock/banner HTML objects, built-in {clock} modal, and carousel/modal polish (#211)
- feat: built-in Standard/Programmer/Convert/Ratio/Fraction calculator modal, modal-calculator.html, install.sh --nothin, and docs (#207)
- feat: bm-kitty /dev/fb0 Kitty Graphics console, kitty_console mode, Nerd Font glyphs, and docs (#197)
- feat: {build} channel/commit stamp, FULL_VERSION, and single-pass bmpager /dev/fb0 optimization (#195)
- feat: bmpager /dev/fb0 TrueColor + pixel PNGs, Kitty Help reload fix, and menuedit speed fix (#194)
- feat: bmpager Kitty inline PNGs, automatic GPM cursor suppression, and bm --update (#193)
- feat: evdev multi-touch touchpad, Mouse Settings modal, Kitty graphics wallpapers, and menuedit/bashedit perf (#192)
- feat: hybrid Linux TTY mouse support and themeedit 8:Syntax tab fix (#190)
- feat: /dev/fb0 TTF Nerd Fonts, {fonts_dir}, fb0 perf, get.sh installer, scroll clamping & modal scrollbars (#184)
- feat(bmpager): continuous underlined multi-word links, 'p' GIF pause/play toggle, and README links (#177)
- feat: new modal & page animations, -N/--no-save debug mode, .zip config export/import, and install.sh --overwrite (#173)
- feat(layout): declarative HTML layouts for all apps & modals, auto height, window dividers, QA fixes, and docs (#172)
- feat(tui,themeedit,editors): HTML layout engine, display_* defaults, real MenuView preview, and bmpager F1 docs (#169)
- feat(tui): vertical and horizontal menu carousels + decoupled active_tag band (#168)
- feat(tui,bashedit,themeedit): HTML note layouts, bashedit Ctrl+F Find & Alt+| 80-col ruler, docs, and theme updates (#167)
- feat(tui,menuedit): empty fallback menu, <leader> space shortcut editor, {env} built-in action, and builtin menu item type (#166)
- feat(core,cli): strict 4-mode isolation, minimal fallback menu, and cheat --ttyf / bmpager --tty (#165)
- feat(tui,cli): theme audit fixes, --no-config, runtime window titles, and updated default themes (#164)
- feat(themeedit): aligned sidebar swatches, inner_border token, smarter F5 derive & theme updates (#163)
- feat: external menu links, menuedit/bashedit/themeedit UX fixes (#162)
- feat(suite): bashedit spellcheck, help gutter Ctrl+G, menuedit import/export, RadioModal marquee (#155)
- feat: promote exp to dev (HTML layout engine, interactive Markdown, bmpager images, RTL ar_SA, bashedit keys) (#152)
- feat(cli): add --imh flag to bmpager and list --imh in bashmenu --help (#149)
- feat(imh): add --ui-rpc-goto, --ui-rpc-set-content, IMH demo, and docs (Phase 4) (#148)
- feat(imh,tui,bmpager): add <fieldset>, responsive <row>/<col>, alignment, and dir=rtl layout (Phase 3) (#147)
- feat(imh): rebrand [IMH] Interactive Markdown/HTML and add HTML form/script frontend (Phase 2) (#146)
- feat(core,bmpager): add zero-dep HTML tokenizer, exact anchors, and semantic HTML rendering (Phase 1) (#145)
- feat(theme,editors): add built-in [ default ] theme, [ random ] label, and editor UX fixes (#143)
- feat(cheat,bmpager): add -w/--web (cheat.sh) and -t/--tty flags; fix tab ghosting in bmpager (#142)
- feat(themeedit,tui,bmpager): faux preview input/tabs, 4:Theme picker, Del reset, themed modals & bmpager wrap/plain fixes (#140)
- feat(tui,bmpager,ci): box-drawn GFM tables across notes/imarkdown, themed bmpager tables, and fix release.yml paths (#136)
- feat(themeedit,notes,radar,docs): add heading_2/heading_3 syntax tokens, fix Apply to Base, theme-driven notes, fast radar, --debug install, and README gallery (#135)
- feat(core,suite): standardize placeholder hierarchy, --local/--repo inheritance, bmpager perf, and monochrome fallbacks (#134)
- feat(bashedit,notes): permanent Option 2 status bar with toasts and non-conflicting Notes shortcuts (#133)
- feat(syntax): syntect syntax highlighting, per-theme syntax palette, themeedit 8:Syntax tab, and bmpager theming (#132)
- feat(bashedit): add auto-indent, Shift+Tab unindent, Ctrl+A/Ctrl+Shift+S, and 3-col MD ref (#131)
- feat(imarkdown): add {run}, {page}, {concat}, args, clipboard-copy, and fix #128, #127, #114 (#129)
- feat(bmpager): inline Markdown images, SVG badges, animated GIFs, and raw view toggle (#119)
- feat: add {imarkdown:<path>} alias and info/imarkdown types in menuedit (#117)
- feat: interactive Markdown engine (--imarkdown, forms, buttons, UI-RPC) (#115)
- feat(macro): add title/text/default key-value variants and no-title defaults for {message} and {param} (#113)
- feat(macro): add interactive {message:"..."/'...'/\`...\`} popup modal macro (#111)
- feat(bmpager): add live <w>/<W> soft-wrap toggle and resize reflow (#102)

### Fixed
- fix(layout): merge tbody and object attributes onto plugin widgets (#252)
- fix(tui): exclude flex spacers from Pass 1 plugins height check (#248)
- fix(tui): emit tint regions for help and status gutter areas (#246)
- fix(themeedit): put Tinted at top of Colors and fix sidebar wheel scroll (#243)
- fix(tint): full-res wallpaper tinting and body/tr/td/object attrs (#241)
- fix(menu): include leading/trailing dividers in scroll clamp and clip split-pane dividers (#235)
- fix(layout): two-tier 2D auto sizing for vertical and horizontal HTML layouts (#234)
- fix(layout): auto-size big-font widgets, shrink-to-fit #menu, and non-flex #plugins (#233)
- fix(menuedit,core): fix type picker mouse selection and add command exit-code fallback (#227)
- fix(tui,menuedit,bashedit,ci): align modal mouse hit-testing with HTML layout slots and harden weekly-release PR generation (#225)
- fix(tui): align FilePickerModal mouse hit-testing with HTML layout slots (#222)
- fix(tui): auto-detect Linux console Shift+F keymap offset via KDGKBENT (+12 vs +10) (#221)
- fix(tui): decode bare Linux TTY Shift+F1..F10 directly without crossterm CSI collisions (#220)
- fix(defaults): use radio picker for Screensaver Execution Mode (#219)
- fix(get.sh): add automatic curl/wget retries for transient CDN errors (#213)
- fix(bashedit,bmpager): add --base-dir and pass --remote-images/--base-dir for F6 preview (#153)
- fix(tui): parse BBCode formatting and visible width in menu title bar (#130)
- fix(tui): apply modal_yes_button and title theme tokens in MessageModal (#112)
- fix(security): download and SHA256-verify bootstrap installer scripts (#110)
- fix(security): guard {command:...} macros in previews, info files, and --local mode (#109)
- fix(security): anchor webopen.sh and resolve_script_path to trusted dirs only (#108)
- fix(security): use O_EXCL 0600 random temp file for bashedit Markdown preview (#107)
- fix(security): validate FRAMEBUFFER char device and remove chmod 0666 fallback (#106)
- fix(security): POSIX shell-quote param/picker substitutions and block recursive macro injection (#105)

### Changed
- perf(tui): cache kitty wallpaper sequence and optimize screen transitions (#247)
- perf(tui): preserve wallpaper tints across modal animation frames (#245)
- docs: sync big-font & inline HTML/BBCode docs and agent rules (#238)
- chore(deps): bump resvg from 0.50.0 to 0.51.0 (#226)
- chore(deps): bump serde-saphyr from 2.2.0 to 3.1.0 (#210)
- docs: apply High Impact audit fixes across docs, man page, roadmap, and locales (#208)
- docs(readme): sync static PNG preview change from main (#206)
- docs: sync main documentation updates to dev (#204)
- docs: add bm-kitty terminal roadmap, 17-layout doc sync, and locale placeholder help (#200)
- docs: polish README.md and update agent rules/skill (#199)
- chore(deps): bump the cargo-minor-and-patch group across 1 directory with 4 updates (#185)
- chore(deps): bump the github-actions group across 1 directory with 2 updates (#186)
- docs: add tool screenshots and cheat frontmatter example (#179) (#180)
- docs(suite): replace monolithic assets/bashmenu.md with modular assets/docs/index.md (#160)
- ci(docs): add docs-only CI fast-track, release guard, and main-to-dev sync (#157)
- docs(rules): set exp as day-to-day development target before promoting to dev (#151)
- chore: update SKILL.md invariants and align bmpager -i/--imh --help (#150)
- chore(docs,defaults): update templates, menu, assets docs, and param help locales (#144)
- chore(config): set default theme to dracula for new installs (#141)
- chore: re-add .agents directory to repository (#139)
- chore(deps): bump vt100 from 0.15.2 to 0.18.1 (#101)
- chore(deps): bump the cargo-minor-and-patch group across 1 directory with 3 updates (#126)
- ci: enforce rustdoc -D warnings and add GitHub Pages docs workflow (#123)
- docs: fix all rustdoc warnings and remove Python port references (#122)
- docs: add Interactive Markdown guide and example to bashmenu.md and bashmenu.1 (#116)

## [0.1.18] - 2026-12-21

### Added
- feat(core,ci,docs): conditional boolean placeholder modifiers, config duplicate-key guard, auto nightly on dev (#218)
- feat(tui,core,bashedit,docs): live {installed}/{usergroup} macros, caller command gating, TTY modifiers/mark mode, Notes TODO click, screensaver exec_mode, and docs (#217)

### Fixed
- fix(tui): align FilePickerModal mouse hit-testing with HTML layout slots (#222)
- fix(tui): auto-detect Linux console Shift+F keymap offset via KDGKBENT (+12 vs +10) (#221)
- fix(tui): decode bare Linux TTY Shift+F1..F10 directly without crossterm CSI collisions (#220)
- fix(defaults): use radio picker for Screensaver Execution Mode (#219)

## [0.1.17] - 2026-12-19

### Added
- feat(tui,docs): add clock timer alarm/mute/SSH alerts and sync docs (#215)
- feat(install): SSH/TTY detection in get_term_em.sh and non-destructive script update tracking (--update-scripts) (#212)
- feat(tui): add 5-style big-font engine, clock/banner HTML objects, built-in {clock} modal, and carousel/modal polish (#211)
- feat: built-in Standard/Programmer/Convert/Ratio/Fraction calculator modal, modal-calculator.html, install.sh --nothin, and docs (#207)

### Fixed
- fix(get.sh): add automatic curl/wget retries for transient CDN errors (#213)

### Changed
- docs: apply High Impact audit fixes across docs, man page, roadmap, and locales (#208)
- docs(readme): sync static PNG preview change from main (#206)
- docs: sync main documentation updates to dev (#204)

## [0.1.16] - 2026-12-13

### Added
- feat: bm-kitty /dev/fb0 Kitty Graphics console, kitty_console mode, Nerd Font glyphs, and docs (#197)
- feat: {build} channel/commit stamp, FULL_VERSION, and single-pass bmpager /dev/fb0 optimization (#195)
- feat: bmpager /dev/fb0 TrueColor + pixel PNGs, Kitty Help reload fix, and menuedit speed fix (#194)
- feat: bmpager Kitty inline PNGs, automatic GPM cursor suppression, and bm --update (#193)
- feat: evdev multi-touch touchpad, Mouse Settings modal, Kitty graphics wallpapers, and menuedit/bashedit perf (#192)
- feat: hybrid Linux TTY mouse support and themeedit 8:Syntax tab fix (#190)
- feat: /dev/fb0 TTF Nerd Fonts, {fonts_dir}, fb0 perf, get.sh installer, scroll clamping & modal scrollbars (#184)
- feat(bmpager): continuous underlined multi-word links, 'p' GIF pause/play toggle, and README links (#177)
- feat: new modal & page animations, -N/--no-save debug mode, .zip config export/import, and install.sh --overwrite (#173)
- feat(layout): declarative HTML layouts for all apps & modals, auto height, window dividers, QA fixes, and docs (#172)
- feat(tui,themeedit,editors): HTML layout engine, display_* defaults, real MenuView preview, and bmpager F1 docs (#169)
- feat(tui): vertical and horizontal menu carousels + decoupled active_tag band (#168)
- feat(tui,bashedit,themeedit): HTML note layouts, bashedit Ctrl+F Find & Alt+| 80-col ruler, docs, and theme updates (#167)
- feat(tui,menuedit): empty fallback menu, <leader> space shortcut editor, {env} built-in action, and builtin menu item type (#166)
- feat(core,cli): strict 4-mode isolation, minimal fallback menu, and cheat --ttyf / bmpager --tty (#165)
- feat(tui,cli): theme audit fixes, --no-config, runtime window titles, and updated default themes (#164)
- feat(themeedit): aligned sidebar swatches, inner_border token, smarter F5 derive & theme updates (#163)
- feat: external menu links, menuedit/bashedit/themeedit UX fixes (#162)
- feat(suite): bashedit spellcheck, help gutter Ctrl+G, menuedit import/export, RadioModal marquee (#155)
- feat: promote exp to dev (HTML layout engine, interactive Markdown, bmpager images, RTL ar_SA, bashedit keys) (#152)
- feat(cli): add --imh flag to bmpager and list --imh in bashmenu --help (#149)
- feat(imh): add --ui-rpc-goto, --ui-rpc-set-content, IMH demo, and docs (Phase 4) (#148)
- feat(imh,tui,bmpager): add <fieldset>, responsive <row>/<col>, alignment, and dir=rtl layout (Phase 3) (#147)
- feat(imh): rebrand [IMH] Interactive Markdown/HTML and add HTML form/script frontend (Phase 2) (#146)
- feat(core,bmpager): add zero-dep HTML tokenizer, exact anchors, and semantic HTML rendering (Phase 1) (#145)
- feat(theme,editors): add built-in [ default ] theme, [ random ] label, and editor UX fixes (#143)
- feat(cheat,bmpager): add -w/--web (cheat.sh) and -t/--tty flags; fix tab ghosting in bmpager (#142)
- feat(themeedit,tui,bmpager): faux preview input/tabs, 4:Theme picker, Del reset, themed modals & bmpager wrap/plain fixes (#140)
- feat(tui,bmpager,ci): box-drawn GFM tables across notes/imarkdown, themed bmpager tables, and fix release.yml paths (#136)
- feat(themeedit,notes,radar,docs): add heading_2/heading_3 syntax tokens, fix Apply to Base, theme-driven notes, fast radar, --debug install, and README gallery (#135)
- feat(core,suite): standardize placeholder hierarchy, --local/--repo inheritance, bmpager perf, and monochrome fallbacks (#134)
- feat(bashedit,notes): permanent Option 2 status bar with toasts and non-conflicting Notes shortcuts (#133)
- feat(syntax): syntect syntax highlighting, per-theme syntax palette, themeedit 8:Syntax tab, and bmpager theming (#132)
- feat(bashedit): add auto-indent, Shift+Tab unindent, Ctrl+A/Ctrl+Shift+S, and 3-col MD ref (#131)
- feat(imarkdown): add {run}, {page}, {concat}, args, clipboard-copy, and fix #128, #127, #114 (#129)
- feat(bmpager): inline Markdown images, SVG badges, animated GIFs, and raw view toggle (#119)
- feat: add {imarkdown:<path>} alias and info/imarkdown types in menuedit (#117)
- feat: interactive Markdown engine (--imarkdown, forms, buttons, UI-RPC) (#115)
- feat(macro): add title/text/default key-value variants and no-title defaults for {message} and {param} (#113)
- feat(macro): add interactive {message:"..."/'...'/\`...\`} popup modal macro (#111)
- feat(bmpager): add live <w>/<W> soft-wrap toggle and resize reflow (#102)

### Fixed
- fix(bashedit,bmpager): add --base-dir and pass --remote-images/--base-dir for F6 preview (#153)
- fix(tui): parse BBCode formatting and visible width in menu title bar (#130)
- fix(tui): apply modal_yes_button and title theme tokens in MessageModal (#112)
- fix(security): download and SHA256-verify bootstrap installer scripts (#110)
- fix(security): guard {command:...} macros in previews, info files, and --local mode (#109)
- fix(security): anchor webopen.sh and resolve_script_path to trusted dirs only (#108)
- fix(security): use O_EXCL 0600 random temp file for bashedit Markdown preview (#107)
- fix(security): validate FRAMEBUFFER char device and remove chmod 0666 fallback (#106)
- fix(security): POSIX shell-quote param/picker substitutions and block recursive macro injection (#105)

### Changed
- docs: add bm-kitty terminal roadmap, 17-layout doc sync, and locale placeholder help (#200)
- docs: polish README.md and update agent rules/skill (#199)
- chore(deps): bump the cargo-minor-and-patch group across 1 directory with 4 updates (#185)
- chore(deps): bump the github-actions group across 1 directory with 2 updates (#186)
- docs: add tool screenshots and cheat frontmatter example (#179) (#180)
- docs(suite): replace monolithic assets/bashmenu.md with modular assets/docs/index.md (#160)
- ci(docs): add docs-only CI fast-track, release guard, and main-to-dev sync (#157)
- docs(rules): set exp as day-to-day development target before promoting to dev (#151)
- chore: update SKILL.md invariants and align bmpager -i/--imh --help (#150)
- chore(docs,defaults): update templates, menu, assets docs, and param help locales (#144)
- chore(config): set default theme to dracula for new installs (#141)
- chore: re-add .agents directory to repository (#139)
- chore(deps): bump vt100 from 0.15.2 to 0.18.1 (#101)
- chore(deps): bump the cargo-minor-and-patch group across 1 directory with 3 updates (#126)
- ci: enforce rustdoc -D warnings and add GitHub Pages docs workflow (#123)
- docs: fix all rustdoc warnings and remove Python port references (#122)
- docs: add Interactive Markdown guide and example to bashmenu.md and bashmenu.1 (#116)

## [0.1.15] - 2026-12-12

### Added
- feat: /dev/fb0 TTF Nerd Fonts, {fonts_dir}, fb0 perf, get.sh installer, scroll clamping & modal scrollbars (#184)
- feat(bmpager): continuous underlined multi-word links, 'p' GIF pause/play toggle, and README links (#177)
- feat: new modal & page animations, -N/--no-save debug mode, .zip config export/import, and install.sh --overwrite (#173)
- feat(layout): declarative HTML layouts for all apps & modals, auto height, window dividers, QA fixes, and docs (#172)
- feat(tui,themeedit,editors): HTML layout engine, display_* defaults, real MenuView preview, and bmpager F1 docs (#169)
- feat(tui): vertical and horizontal menu carousels + decoupled active_tag band (#168)
- feat(tui,bashedit,themeedit): HTML note layouts, bashedit Ctrl+F Find & Alt+| 80-col ruler, docs, and theme updates (#167)
- feat(tui,menuedit): empty fallback menu, <leader> space shortcut editor, {env} built-in action, and builtin menu item type (#166)
- feat(core,cli): strict 4-mode isolation, minimal fallback menu, and cheat --ttyf / bmpager --tty (#165)
- feat(tui,cli): theme audit fixes, --no-config, runtime window titles, and updated default themes (#164)
- feat(themeedit): aligned sidebar swatches, inner_border token, smarter F5 derive & theme updates (#163)
- feat: external menu links, menuedit/bashedit/themeedit UX fixes (#162)
- feat(suite): bashedit spellcheck, help gutter Ctrl+G, menuedit import/export, RadioModal marquee (#155)
- feat: promote exp to dev (HTML layout engine, interactive Markdown, bmpager images, RTL ar_SA, bashedit keys) (#152)
- feat(cli): add --imh flag to bmpager and list --imh in bashmenu --help (#149)
- feat(imh): add --ui-rpc-goto, --ui-rpc-set-content, IMH demo, and docs (Phase 4) (#148)
- feat(imh,tui,bmpager): add <fieldset>, responsive <row>/<col>, alignment, and dir=rtl layout (Phase 3) (#147)
- feat(imh): rebrand [IMH] Interactive Markdown/HTML and add HTML form/script frontend (Phase 2) (#146)
- feat(core,bmpager): add zero-dep HTML tokenizer, exact anchors, and semantic HTML rendering (Phase 1) (#145)
- feat(theme,editors): add built-in [ default ] theme, [ random ] label, and editor UX fixes (#143)
- feat(cheat,bmpager): add -w/--web (cheat.sh) and -t/--tty flags; fix tab ghosting in bmpager (#142)
- feat(themeedit,tui,bmpager): faux preview input/tabs, 4:Theme picker, Del reset, themed modals & bmpager wrap/plain fixes (#140)
- feat(tui,bmpager,ci): box-drawn GFM tables across notes/imarkdown, themed bmpager tables, and fix release.yml paths (#136)
- feat(themeedit,notes,radar,docs): add heading_2/heading_3 syntax tokens, fix Apply to Base, theme-driven notes, fast radar, --debug install, and README gallery (#135)
- feat(core,suite): standardize placeholder hierarchy, --local/--repo inheritance, bmpager perf, and monochrome fallbacks (#134)
- feat(bashedit,notes): permanent Option 2 status bar with toasts and non-conflicting Notes shortcuts (#133)
- feat(syntax): syntect syntax highlighting, per-theme syntax palette, themeedit 8:Syntax tab, and bmpager theming (#132)
- feat(bashedit): add auto-indent, Shift+Tab unindent, Ctrl+A/Ctrl+Shift+S, and 3-col MD ref (#131)
- feat(imarkdown): add {run}, {page}, {concat}, args, clipboard-copy, and fix #128, #127, #114 (#129)
- feat(bmpager): inline Markdown images, SVG badges, animated GIFs, and raw view toggle (#119)
- feat: add {imarkdown:<path>} alias and info/imarkdown types in menuedit (#117)
- feat: interactive Markdown engine (--imarkdown, forms, buttons, UI-RPC) (#115)
- feat(macro): add title/text/default key-value variants and no-title defaults for {message} and {param} (#113)
- feat(macro): add interactive {message:"..."/'...'/\`...\`} popup modal macro (#111)
- feat(bmpager): add live <w>/<W> soft-wrap toggle and resize reflow (#102)

### Fixed
- fix(bashedit,bmpager): add --base-dir and pass --remote-images/--base-dir for F6 preview (#153)
- fix(tui): parse BBCode formatting and visible width in menu title bar (#130)
- fix(tui): apply modal_yes_button and title theme tokens in MessageModal (#112)
- fix(security): download and SHA256-verify bootstrap installer scripts (#110)
- fix(security): guard {command:...} macros in previews, info files, and --local mode (#109)
- fix(security): anchor webopen.sh and resolve_script_path to trusted dirs only (#108)
- fix(security): use O_EXCL 0600 random temp file for bashedit Markdown preview (#107)
- fix(security): validate FRAMEBUFFER char device and remove chmod 0666 fallback (#106)
- fix(security): POSIX shell-quote param/picker substitutions and block recursive macro injection (#105)

### Changed
- docs: add tool screenshots and cheat frontmatter example (#179) (#180)
- docs(suite): replace monolithic assets/bashmenu.md with modular assets/docs/index.md (#160)
- ci(docs): add docs-only CI fast-track, release guard, and main-to-dev sync (#157)
- docs(rules): set exp as day-to-day development target before promoting to dev (#151)
- chore: update SKILL.md invariants and align bmpager -i/--imh --help (#150)
- chore(docs,defaults): update templates, menu, assets docs, and param help locales (#144)
- chore(config): set default theme to dracula for new installs (#141)
- chore: re-add .agents directory to repository (#139)
- chore(deps): bump vt100 from 0.15.2 to 0.18.1 (#101)
- chore(deps): bump the cargo-minor-and-patch group across 1 directory with 3 updates (#126)
- ci: enforce rustdoc -D warnings and add GitHub Pages docs workflow (#123)
- docs: fix all rustdoc warnings and remove Python port references (#122)
- docs: add Interactive Markdown guide and example to bashmenu.md and bashmenu.1 (#116)

## [0.1.14] - 2026-12-10

### Added
- feat: new modal & page animations, -N/--no-save debug mode, .zip config export/import, and install.sh --overwrite (#173)
- feat(layout): declarative HTML layouts for all apps & modals, auto height, window dividers, QA fixes, and docs (#172)
- feat(tui,themeedit,editors): HTML layout engine, display_* defaults, real MenuView preview, and bmpager F1 docs (#169)
- feat(tui): vertical and horizontal menu carousels + decoupled active_tag band (#168)
- feat(tui,bashedit,themeedit): HTML note layouts, bashedit Ctrl+F Find & Alt+| 80-col ruler, docs, and theme updates (#167)
- feat(tui,menuedit): empty fallback menu, <leader> space shortcut editor, {env} built-in action, and builtin menu item type (#166)
- feat(core,cli): strict 4-mode isolation, minimal fallback menu, and cheat --ttyf / bmpager --tty (#165)
- feat(tui,cli): theme audit fixes, --no-config, runtime window titles, and updated default themes (#164)
- feat(themeedit): aligned sidebar swatches, inner_border token, smarter F5 derive & theme updates (#163)
- feat: external menu links, menuedit/bashedit/themeedit UX fixes (#162)
- feat(suite): bashedit spellcheck, help gutter Ctrl+G, menuedit import/export, RadioModal marquee (#155)
- feat: promote exp to dev (HTML layout engine, interactive Markdown, bmpager images, RTL ar_SA, bashedit keys) (#152)
- feat(cli): add --imh flag to bmpager and list --imh in bashmenu --help (#149)
- feat(imh): add --ui-rpc-goto, --ui-rpc-set-content, IMH demo, and docs (Phase 4) (#148)
- feat(imh,tui,bmpager): add <fieldset>, responsive <row>/<col>, alignment, and dir=rtl layout (Phase 3) (#147)
- feat(imh): rebrand [IMH] Interactive Markdown/HTML and add HTML form/script frontend (Phase 2) (#146)
- feat(core,bmpager): add zero-dep HTML tokenizer, exact anchors, and semantic HTML rendering (Phase 1) (#145)
- feat(theme,editors): add built-in [ default ] theme, [ random ] label, and editor UX fixes (#143)
- feat(cheat,bmpager): add -w/--web (cheat.sh) and -t/--tty flags; fix tab ghosting in bmpager (#142)
- feat(themeedit,tui,bmpager): faux preview input/tabs, 4:Theme picker, Del reset, themed modals & bmpager wrap/plain fixes (#140)
- feat(tui,bmpager,ci): box-drawn GFM tables across notes/imarkdown, themed bmpager tables, and fix release.yml paths (#136)
- feat(themeedit,notes,radar,docs): add heading_2/heading_3 syntax tokens, fix Apply to Base, theme-driven notes, fast radar, --debug install, and README gallery (#135)
- feat(core,suite): standardize placeholder hierarchy, --local/--repo inheritance, bmpager perf, and monochrome fallbacks (#134)
- feat(bashedit,notes): permanent Option 2 status bar with toasts and non-conflicting Notes shortcuts (#133)
- feat(syntax): syntect syntax highlighting, per-theme syntax palette, themeedit 8:Syntax tab, and bmpager theming (#132)
- feat(bashedit): add auto-indent, Shift+Tab unindent, Ctrl+A/Ctrl+Shift+S, and 3-col MD ref (#131)
- feat(imarkdown): add {run}, {page}, {concat}, args, clipboard-copy, and fix #128, #127, #114 (#129)
- feat(bmpager): inline Markdown images, SVG badges, animated GIFs, and raw view toggle (#119)
- feat: add {imarkdown:<path>} alias and info/imarkdown types in menuedit (#117)
- feat: interactive Markdown engine (--imarkdown, forms, buttons, UI-RPC) (#115)
- feat(macro): add title/text/default key-value variants and no-title defaults for {message} and {param} (#113)
- feat(macro): add interactive {message:"..."/'...'/\`...\`} popup modal macro (#111)
- feat(bmpager): add live <w>/<W> soft-wrap toggle and resize reflow (#102)

### Fixed
- fix(bashedit,bmpager): add --base-dir and pass --remote-images/--base-dir for F6 preview (#153)
- fix(tui): parse BBCode formatting and visible width in menu title bar (#130)
- fix(tui): apply modal_yes_button and title theme tokens in MessageModal (#112)
- fix(security): download and SHA256-verify bootstrap installer scripts (#110)
- fix(security): guard {command:...} macros in previews, info files, and --local mode (#109)
- fix(security): anchor webopen.sh and resolve_script_path to trusted dirs only (#108)
- fix(security): use O_EXCL 0600 random temp file for bashedit Markdown preview (#107)
- fix(security): validate FRAMEBUFFER char device and remove chmod 0666 fallback (#106)
- fix(security): POSIX shell-quote param/picker substitutions and block recursive macro injection (#105)

### Changed
- docs(suite): replace monolithic assets/bashmenu.md with modular assets/docs/index.md (#160)
- ci(docs): add docs-only CI fast-track, release guard, and main-to-dev sync (#157)
- docs(rules): set exp as day-to-day development target before promoting to dev (#151)
- chore: update SKILL.md invariants and align bmpager -i/--imh --help (#150)
- chore(docs,defaults): update templates, menu, assets docs, and param help locales (#144)
- chore(config): set default theme to dracula for new installs (#141)
- chore: re-add .agents directory to repository (#139)
- chore(deps): bump vt100 from 0.15.2 to 0.18.1 (#101)
- chore(deps): bump the cargo-minor-and-patch group across 1 directory with 3 updates (#126)
- ci: enforce rustdoc -D warnings and add GitHub Pages docs workflow (#123)
- docs: fix all rustdoc warnings and remove Python port references (#122)
- docs: add Interactive Markdown guide and example to bashmenu.md and bashmenu.1 (#116)

### Added
- **New Modal Animations & Menu Page Transitions:** Added `explode`
  (`explosion`, `implode`, `shatter`, `blast`), `crt` (`tv`, `beam`), `drop`
  (`bounce`, `gravity`), `vortex` (`swirl`, `spiral`, `blackhole`), and
  `glitch` (`static`, `tear`) modal animations (all animating real modal
  content) for `settings.modal_animation`, plus `shatter` (`explode`,
  `explosion`, `blast`), `vortex` (`swirl`, `spiral`, `blackhole`), `crt`
  (`tv`, `beam`), and `glitch` (`static`, `tear`) screen transitions for
  `settings.transition`.
- **Suite-Wide `-N` / `--no-save` Debug Flag (`BASHMENU_NO_SAVE=1`):** Added
  `-N` / `--no-save` across all 7 suite CLIs (`bashmenu`, `bashedit`,
  `menuedit`, `shortcutedit`, `themeedit`, `bmpager`, `cheat`), exporting
  `BASHMENU_NO_SAVE=1` to child processes and blocking all disk saves
  (configs, themes, menus, shortcuts, notebooks, `bashedit` files/swaps/
  personal dictionary, `cheat.yml`, and bundle export/import) with
  `"Saving is disabled (--no-save mode active)."` while letting users test
  changes in memory.
- **Full-Configuration `.zip` Export & Import:** Added `--export <FILE>`,
  `--import <FILE>`, and `-y` / `--yes` CLI flags on `bashmenu`, built-in
  action macros `{export_config}` and `{import_config}` (17 total in
  `BUILTIN_ACTIONS`), and **Options & Settings** entries. Bundles package the
  active configuration directory with `manifest.json` and Unix `+x` script
  permissions, skip `.git`, `*.swp`, and `*.bak`, validate archives against
  path traversal and unrelated zips, prompt to confirm overwrites, and
  live-reload config, themes, menus, and layouts in the TUI.
- **HTML Layout System (16 Layout Families):** Added full declarative HTML
  template support across all 7 app screens (`menu`, `note-layout`, `menuedit`,
  `menuedit-inspector`, `bashedit`, `themeedit`, `shortcutedit`) and 9 modal
  templates (`modal.html` plus 8 specialized `<object>`-driven modal layouts),
  with `--layout` CLI flags on `menuedit`, `shortcutedit`, `bashedit`, and
  `themeedit`, plus `settings.*_layout` and `theme.*_layout` keys.
- **Layout Engine Enhancements:** Added recursive nested-table solving,
  rendering for arbitrary extra HTML sections, border-aware `height="auto"`
  wrapping, and `<hr length="window" />` / `length="border"` outer-wall
  T-junction connectors.
- **`themeedit` Updates:** Added the `Layouts:` sidebar heading (all 4 sidebar
  headings start collapsed), renamed `"Layout"` to `"BashMenu Layout"`,
  rendered preview tabs `1:Menu` through `7:Shortcuts` via active HTML layouts,
  and added `Ctrl+G` to expand/collapse the help gutter.
- **`ymlcheck -H` Expansion:** Extended layout validation to check all 16
  mutually exclusive app and modal HTML layout families.
- **Documentation:** Added `assets/docs/layouts.md` and updated `index.md`,
  `schema.md`, tool guides, `README.md`, and `ARCHITECTURE.md`.

### Changed
- **`themeedit` Save As Shortcut:** Changed Save As keybinding from `Ctrl+A` to
  `Ctrl+Shift+S`.
- **`menuedit` Item Types:** Removed the deprecated `python` item type, rolled
  `theme_selector`, `layout_picker`, and `note_layout_picker` into `builtin`
  actions, sorted the Type Picker alphabetically, and added `[???]` /
  `"Unknown Type"` fallback display for unrecognized item types.

## [0.1.13] - 2026-12-05

### Added
- feat(suite): bashedit spellcheck, help gutter Ctrl+G, menuedit import/export, RadioModal marquee (#155)
- feat: promote exp to dev (HTML layout engine, interactive Markdown, bmpager images, RTL ar_SA, bashedit keys) (#152)
- feat(cli): add --imh flag to bmpager and list --imh in bashmenu --help (#149)
- feat(imh): add --ui-rpc-goto, --ui-rpc-set-content, IMH demo, and docs (Phase 4) (#148)
- feat(imh,tui,bmpager): add <fieldset>, responsive <row>/<col>, alignment, and dir=rtl layout (Phase 3) (#147)
- feat(imh): rebrand [IMH] Interactive Markdown/HTML and add HTML form/script frontend (Phase 2) (#146)
- feat(core,bmpager): add zero-dep HTML tokenizer, exact anchors, and semantic HTML rendering (Phase 1) (#145)
- feat(theme,editors): add built-in [ default ] theme, [ random ] label, and editor UX fixes (#143)
- feat(cheat,bmpager): add -w/--web (cheat.sh) and -t/--tty flags; fix tab ghosting in bmpager (#142)
- feat(themeedit,tui,bmpager): faux preview input/tabs, 4:Theme picker, Del reset, themed modals & bmpager wrap/plain fixes (#140)

### Fixed
- fix(bashedit,bmpager): add --base-dir and pass --remote-images/--base-dir for F6 preview (#153)

### Changed
- docs(rules): set exp as day-to-day development target before promoting to dev (#151)
- chore: update SKILL.md invariants and align bmpager -i/--imh --help (#150)
- chore(docs,defaults): update templates, menu, assets docs, and param help locales (#144)
- chore(config): set default theme to dracula for new installs (#141)
- chore: re-add .agents directory to repository (#139)

## [0.1.12] - 2026-11-30

### Added
- feat(tui,bmpager,ci): box-drawn GFM tables across notes/imarkdown, themed bmpager tables, and fix release.yml paths (#136)
- feat(themeedit,notes,radar,docs): add heading_2/heading_3 syntax tokens, fix Apply to Base, theme-driven notes, fast radar, --debug install, and README gallery (#135)
- feat(core,suite): standardize placeholder hierarchy, --local/--repo inheritance, bmpager perf, and monochrome fallbacks (#134)
- feat(bashedit,notes): permanent Option 2 status bar with toasts and non-conflicting Notes shortcuts (#133)
- feat(syntax): syntect syntax highlighting, per-theme syntax palette, themeedit 8:Syntax tab, and bmpager theming (#132)
- feat(bashedit): add auto-indent, Shift+Tab unindent, Ctrl+A/Ctrl+Shift+S, and 3-col MD ref (#131)
- feat(imarkdown): add {run}, {page}, {concat}, args, clipboard-copy, and fix #128, #127, #114 (#129)

### Fixed
- fix(tui): parse BBCode formatting and visible width in menu title bar (#130)

### Changed
- chore(deps): bump vt100 from 0.15.2 to 0.18.1 (#101)
- chore(deps): bump the cargo-minor-and-patch group across 1 directory with 3 updates (#126)

## [0.1.11] - 2026-11-28

### Added
- feat(bmpager): inline Markdown images, SVG badges, animated GIFs, and raw view toggle (#119)
- feat: add {imarkdown:<path>} alias and info/imarkdown types in menuedit (#117)
- feat: interactive Markdown engine (--imarkdown, forms, buttons, UI-RPC) (#115)
- feat(macro): add title/text/default key-value variants and no-title defaults for {message} and {param} (#113)
- feat(macro): add interactive {message:"..."/'...'/\`...\`} popup modal macro (#111)
- feat(bmpager): add live <w>/<W> soft-wrap toggle and resize reflow (#102)

### Fixed
- fix(tui): apply modal_yes_button and title theme tokens in MessageModal (#112)
- fix(security): download and SHA256-verify bootstrap installer scripts (#110)
- fix(security): guard {command:...} macros in previews, info files, and --local mode (#109)
- fix(security): anchor webopen.sh and resolve_script_path to trusted dirs only (#108)
- fix(security): use O_EXCL 0600 random temp file for bashedit Markdown preview (#107)
- fix(security): validate FRAMEBUFFER char device and remove chmod 0666 fallback (#106)
- fix(security): POSIX shell-quote param/picker substitutions and block recursive macro injection (#105)

### Changed
- ci: enforce rustdoc -D warnings and add GitHub Pages docs workflow (#123)
- docs: fix all rustdoc warnings and remove Python port references (#122)
- docs: add Interactive Markdown guide and example to bashmenu.md and bashmenu.1 (#116)

## [0.1.10] - 2026-11-28

### Added
- feat(bmpager): inline Markdown images, SVG badges, animated GIFs, and raw view toggle (#119)
- feat: add {imarkdown:<path>} alias and info/imarkdown types in menuedit (#117)
- feat: interactive Markdown engine (--imarkdown, forms, buttons, UI-RPC) (#115)
- feat(macro): add title/text/default key-value variants and no-title defaults for {message} and {param} (#113)
- feat(macro): add interactive {message:"..."/'...'/\`...\`} popup modal macro (#111)
- feat(bmpager): add live <w>/<W> soft-wrap toggle and resize reflow (#102)

### Fixed
- fix(tui): apply modal_yes_button and title theme tokens in MessageModal (#112)
- fix(security): download and SHA256-verify bootstrap installer scripts (#110)
- fix(security): guard {command:...} macros in previews, info files, and --local mode (#109)
- fix(security): anchor webopen.sh and resolve_script_path to trusted dirs only (#108)
- fix(security): use O_EXCL 0600 random temp file for bashedit Markdown preview (#107)
- fix(security): validate FRAMEBUFFER char device and remove chmod 0666 fallback (#106)
- fix(security): POSIX shell-quote param/picker substitutions and block recursive macro injection (#105)

### Changed
- docs: add Interactive Markdown guide and example to bashmenu.md and bashmenu.1 (#116)

## [0.1.9] - 2026-11-27

### Added
- feat(bmpager): add live `<w>`/`<W>` soft-wrap toggle and resize reflow (#102)

## [0.1.8] - 2026-11-27

### Added
- feat(cli,i18n): localize --help output across all 8 workspace binaries (#90)
- feat(tui,themeedit): add Derive From Background Image checkbox to ColorPickerModal (#84)
- feat(tui,menuedit): add Show Command option for Streaming/Interactive floating consoles (#83)
- feat(tui): embed vt100 terminal screen, live cursor, and full key forwarding in interactive floating windows (#81)
- feat(tui): allocate POSIX PTY for interactive StreamOutputModal floating windows (#80)
- feat(themeedit): add Apply to Base checkbox in color picker and use Nerd Font preview icons (#79)
- feat(themeedit): fix live chrome toasts/modals/tabs and add focused/unfocused input tokens (#77)
- feat(themeedit): add Input Box Text and Background tokens and 3:Modals faux input (#76)
- feat(themeedit): add Selected Tab Text and Selected Tab Background tokens (#74)
- feat(i18n): move multi-line help modal texts into YAML locale files (#73)

### Fixed
- fix(tui): use styles.help_text for ThemePickerModal help footer (#89)
- fix(tui,themeedit): align input_box text defaults (254/244) and ColorPickerModal ANSI index mapping (#87)
- fix(themeedit): preserve full sidebar color codes and fix input_box/selected_tab display (#86)
- fix(tui): answer VT100 terminal queries and normalize HVP in interactive PTY (#82)
- fix(themeedit,menuedit): fix 3:Modals text/help colors, tab bar clipping, and suite input boxes (#78)
- fix(notes): theme modal help gutters and add F8 Markdown reference in editor (#71)
- fix(themeedit): align 6:ThemeEdit preview hit-testing and highlight split (#70)
- fix(themeedit): isolate editor chrome theme from preview theme (#69)
- fix: package templates, fix Unicode help wrap, surface save errors, and fix remaining test races (#68)

### Changed
- chore(docs,themes): update README and default themes with ymlcheck token parity (#97)
- chore(defaults): update bashmenu.yml settings and plugin list (#75)
- docs: move ARCHITECTURE.md to repository root (#72)
- test: replace tautological/zero-assertion tests and serialize env-mutating tests (#67)
- refactor(cli): deduplicate locale/path/tool helpers and remove runtime unwraps (#66)
- refactor(core,tui): fix regex/backup/unwrap bugs and deduplicate shared modal helpers (#65)
- chore: clean up stale docs, manuals, defaults, and shell script slop (#64)

## [0.1.7] - 2026-11-25

### Added
- New theme color tokens across `bashmenu-core`, `bashmenu-tui`, `bashedit`, `shortcutedit`, and `themeedit`: `selected_tab`, `unselected_tab`, `line_numbers`, `modal_yes_button`, `modal_no_button`, `modal_cancel_button`, and `key_color`.
- `<F2>` Theme Picker modal and `[F2] Themes` help-gutter shortcut (with mouse click support) in `themeedit`.
- Scaled wallpaper compositing inside the `6:ThemeEdit` miniature `[ Main Menu ]` preview pane.
- Cross-platform macOS and Windows compilation guards and CI matrix, Dependabot grouping, SHA-pinned GitHub Actions, `ACCESSIBILITY.md`, and automated weekly release workflow.

### Changed
- **Performance (Phases 1–3):**
  - Snapshot-once screen transitions (`TestBackend` offscreen buffer), per-transition `ColorTier` detection (`dim_color_for_tier`), wall-clock deadline pacing (`TransitionPacer`) with a 45 ms adaptive circuit-breaker, and 64 KiB buffered stdout writes.
  - Capped `WallpaperCompositor` cached proxy textures to `640×360` via aspect-preserving `DynamicImage::thumbnail` and shared `raw_image` / `cached_grid` via `Arc`.
  - Replaced 20 Hz idle polling with deadline-driven `event::poll`, gated marquee ticking to actual text overflow, and deduplicated unchanged status-gutter redraws.
- Replaced `[ Save (CTRL+S) ]` with `[ OK ]` / `[ Cancel ]` in `menuedit`'s Edit Properties modal and updated `assets/bashmenu.md` and `assets/bashmenu.1`.
- Updated `README.md` tagline to highlight the cheat sheet and markdown pager.

### Fixed
- Fixed `themeedit` live preview hit-testing, left border click overlap, `Shift+Tab` tab cycling, mode-aware preview flash spans across all 7 tabs, direct tab-bar clicking, active-theme styling of sidebar/preview dropdowns, and bottom-left/bottom-right anchoring of the faux help gutter and status bar in `6:ThemeEdit`.
- Fixed Notebook viewer/editor `##`/`###` heading colors, closed code-block right borders, trailing cursor visibility at right margin, scrollbar padding, and help-gutter T-connector divider alignment.
- Fixed leading title border dash (`─[ Title ]`) to use border color instead of title color.

## [0.1.6] - 2026-11-24

### Added
- Double-brace escaping (`{{placeholder}}` → `{placeholder}`, `{{{placeholder}}}` → `{value}`) in `bashmenu-core` macro interpolation while preserving nested single-brace macros.
- Tabular Placeholders & Macros help modal with live expanded values (`na` for platform-unavailable variables, `null` for empty values) and horizontal marquee scrolling for overflowing value cells across `bashedit`, `menuedit`, and `shortcutedit`.
- Documentation for YAML frontmatter options (`title`, `width`, `height`) in `{info:<path>}` Markdown modals across help modals, `assets/bashmenu.md`, and `assets/bashmenu.1`.
- `CHANGELOG.md` following Keep a Changelog format.
- `.github/dependabot.yml` for automated weekly Cargo and GitHub Actions dependency updates.

### Changed
- Migrated YAML parsing and serialization from deprecated `serde_yml` to pure-Rust `serde-saphyr` 2.2 (`#![forbid(unsafe_code)]`) with `serde_json` `preserve_order`, removing the vendored `patches/libyml/` directory and resolving `RUSTSEC-2025-0068`.
- Upgraded Rust dependencies (`ratatui` 0.30.2 / `lru` 0.18.5, `crossterm` 0.29.0, `sha2` 0.11.1, `regex` 1.13.2, `clap` 4.6.9, `unicode-width` 0.2.3) and GitHub Actions (`actions/checkout@v7`, `actions/upload-artifact@v7`, `actions/download-artifact@v8`, `softprops/action-gh-release@v3`).
- Hardened CI workflows (`rust-app.yml`, `shellcheck-app.yml`) with explicit `permissions: contents: read`.
- Expanded `.gitignore` to exclude secret/key files (`.env`, `*.pem`, `*.key`) and OS metadata (`.DS_Store`, `Thumbs.db`).

## [0.1.5] - 2026-11-22

### Fixed
- Fixed `libc::Ioctl` constant handling for Linux framebuffer ioctls to support musl targets.

## [0.1.3] - 2026-11-19

### Added
- Initial tagged release of the BashMenu-RS workspace and companion CLI tools (`bashmenu`, `menuedit`, `shortcutedit`, `themeedit`, `bashedit`, `bmpager`, `cheat`, `ymlcheck`).

[Unreleased]: https://github.com/HappyAmos/bashmenu-rs/compare/v0.1.20...HEAD
[0.1.20]: https://github.com/HappyAmos/bashmenu-rs/compare/v0.1.19...v0.1.20
[0.1.19]: https://github.com/HappyAmos/bashmenu-rs/compare/v0.1.18...v0.1.19
[0.1.18]: https://github.com/HappyAmos/bashmenu-rs/compare/v0.1.17...v0.1.18
[0.1.17]: https://github.com/HappyAmos/bashmenu-rs/compare/v0.1.16...v0.1.17
[0.1.16]: https://github.com/HappyAmos/bashmenu-rs/compare/v0.1.15...v0.1.16
[0.1.15]: https://github.com/HappyAmos/bashmenu-rs/compare/v0.1.14...v0.1.15
[0.1.14]: https://github.com/HappyAmos/bashmenu-rs/compare/v0.1.13...v0.1.14
[0.1.13]: https://github.com/HappyAmos/bashmenu-rs/compare/v0.1.12...v0.1.13
[0.1.12]: https://github.com/HappyAmos/bashmenu-rs/compare/v0.1.11...v0.1.12
[0.1.11]: https://github.com/HappyAmos/bashmenu-rs/compare/v0.1.10...v0.1.11
[0.1.10]: https://github.com/HappyAmos/bashmenu-rs/compare/v0.1.9...v0.1.10
[0.1.9]: https://github.com/HappyAmos/bashmenu-rs/compare/v0.1.8...v0.1.9
[0.1.8]: https://github.com/HappyAmos/bashmenu-rs/compare/v0.1.7...v0.1.8
[0.1.7]: https://github.com/HappyAmos/bashmenu-rs/compare/v0.1.6...v0.1.7
[0.1.6]: https://github.com/HappyAmos/bashmenu-rs/compare/v0.1.5...v0.1.6
[0.1.5]: https://github.com/HappyAmos/bashmenu-rs/compare/v0.1.3...v0.1.5
[0.1.3]: https://github.com/HappyAmos/bashmenu-rs/releases/tag/v0.1.3

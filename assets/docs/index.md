# BashMenu Documentation

Welcome to the documentation for **BashMenu** (`bashmenu-rs`), a data-driven
terminal user interface (TUI) menu launcher, editor suite, and interactive
document runner.

Use the chapters below to jump straight to a tool reference, file format
specification, or feature guide.

---

## Tools & Companion Suite

| Chapter | Tool | Summary |
| :--- | :--- | :--- |
| [bashmenu.md](bashmenu.md) | `bashmenu` (`bm`) | Main interactive menu engine, CLI flags, navigation, execution modes, and framebuffer mode. |
| [bashmenu.md](bashmenu.md#bm-kitty) | `bm-kitty` | Standalone `/dev/fb0` framebuffer terminal emulator (`$SHELL`, scrollback, leader-key chords) and Kitty Graphics wrapper (native passthrough in Kitty/Ghostty/WezTerm). |
| [bmserver.md](bmserver.md) | `bmserver` | Self-hosted HTTP/HTTPS profile sync daemon (port `2274`), init templates, pairing codes, `sync.yml`, and TUI background sync. |
| [menuedit.md](menuedit.md) | `menuedit` | Visual menu tree editor, property inspector, import/export (`F6`/`F7`), and `--merge`. |
| [bashedit.md](bashedit.md) | `bashedit` | Built-in text editor with syntax highlighting, spell check (`F10`/`F12`), and swap recovery. |
| [themeedit.md](themeedit.md) | `themeedit` | Visual theme and palette editor with live preview, 256/TrueColor picker, and wallpapers. |
| [shortcutedit.md](shortcutedit.md) | `shortcutedit` | Custom keyboard shortcut and leader-key chord editor (`F9`). |
| [bmpager.md](bmpager.md) | `bmpager` | Terminal pager with Markdown/HTML rendering, 27 Unicode + 9 big font styles, multi-line `<br/>` table cells, clickable links, and inline images. |
| [cheat.md](cheat.md) | `cheat` | Cheatsheet search tool with local YAML frontmatter filtering and `cheat.sh` web lookup (with TTY spinner). |
| [ymlcheck.md](ymlcheck.md) | `ymlcheck` | Standalone validator for configs, menus, themes, layouts, shortcuts, `[IMH]` documents (with script linting), and locales. |

---

## Specifications & Guides

| Chapter | Topic | Summary |
| :--- | :--- | :--- |
| [schema.md](schema.md) | File Formats & Schemas | Complete specs for `bashmenu.yml`, `bashmenu.mnu`, `bashmenu.themes`, `shortcuts.yml`, folder-based Markdown notebooks, `cheat.yml`, and HTML layouts. |
| [layouts.md](layouts.md) | HTML Layouts Reference | All 22 app and modal layout types, valid tags, attributes (multi-edge `border`, `padding`, default text wrapping), all 60 modal `<object>` slots, `<hr length="window" />`, and `height="auto"`. |
| [widgets.md](widgets.md) | Layout Widgets & Plugins | `<object type="clock" />`, `<object type="banner" />`, `<object type="spinner" />`, `<object type="plugin" />`, `<widget id="..." />`, `data-*` variables, and all 16 bundled plugins (font tables in [fonts.md](fonts.md)). |
| [fonts.md](fonts.md) | Big Fonts, Unicode Styles & Bundled Fonts | All 9 multi-row big fonts, 27 single-row Unicode font styles, the 20-font `{clock}` cycle, responsive & bare-TTY fallbacks, bundled SIL OFL fonts, `fontconfig` registration, and `/dev/fb0` font precedence. |
| [macros.md](macros.md) | Macros, Placeholders & Formatting | Dynamic input prompts, file/dir pickers, system placeholders, Nerd Fonts/emoji icons, and BBCode styling. |
| [imh.md](imh.md) | Interactive Markdown/HTML (`[IMH]`) | Building interactive terminal forms and multi-language scripted apps with `bashmenu --imh`. |
| [plugins-and-scripts.md](plugins-and-scripts.md) | Scripts, Templates & Execution Modes | Bundled scripts and templates, `# DEPENDENCIES:`, `inject_block`, execution modes, multi-platform notes, and pointer to [widgets.md](widgets.md). |

---

<a id="quick-reference"></a>
## Author Quick Reference

Jump directly to the sections you need most when authoring themes, layouts,
menus, plugins, or `[IMH]` documents (every link works inside `bmpager` via
`F1`).

### Theme Authors

- [Theme Color Tokens & Activity Overrides](schema.md#theme-tokens) — `256`
  (TrueColor `#RRGGBB`), `16`, and `8` tiers, `-1` inheritance, and `syntax`
- [Full `bashmenu.themes` Schema](schema.md#bashmenu-themes) — `window`,
  `divider`, `toast`, `tints`, `widget-clocks`, `widget-plugins`, and
  `background` / `gradient`
- [ThemeEdit Pickers, Tints & Widget Controls](themeedit.md#pickers) —
  `Layouts:`, `Tinted (N):`, `Widgets:`, and Color Dropper

### Layout Authors

- [All 22 App & Modal Layout Families](layouts.md#layout-types) — 7 app + 15
  modal layouts (including Date, Time, and Date & Time pickers)
- [Valid HTML Tags & Inline Formatting](layouts.md#valid-tags) — nested tables,
  `<b>`/`<i>`/`<u>`/`<s>`, and `<font face="...">`
- [Attributes: `border`, `padding` & `tint`](layouts.md#valid-attributes) —
  multi-edge borders with T-junctions, `height="auto"`, `width="auto"`, and
  `overflow`
- [Modal `<object type="..." />` Slots (60 across 15 families)](layouts.md#modal-objects)
  — required/optional slots and 7 modal `data-if` predicates
- [Big-Font `<object type="clock" />` & `banner`](widgets.md#clock-object)
  — 9 big + 27 Unicode font styles, `timezone`, `label`, `show-timezone`,
  `label-pos`, and [banner attributes](widgets.md#banner-object)
- [`<object type="plugin" />` & `data-*` Attributes](widgets.md#plugin-objects)
  — fragment precedence, `refresh`, and `data-*-valid`
- [Dynamic `{menu.*}` Layout Placeholders](layouts.md#layout-placeholders) —
  `{menu.title}`, `{menu.path}`, `{menu.index}`, `{menu.count}`, and more

### Formatting, Macros & Pickers

- [27 Unicode Font Tags (`[font=...]` / `<font face="...">`)](fonts.md#unicode-fonts)
  — canonical names, aliases, `wide`/`flip` width behavior, and bare-TTY ASCII
  fallback
- [9 Multi-Row Big Fonts & 20-Font `{clock}` Cycle](fonts.md#big-fonts) —
  `system`, `mini`, `thin`, `retro`, `led`, `led-bold`, `block`, `compact`,
  `tall`, `height="auto"` sizing, and responsive fallback
- [Bundled TrueType Fonts & `fontconfig` Fallbacks](fonts.md#bundled-fonts) —
  `JuliaMono`, `JetBrainsMonoNerdFontMono`, `BabelStonePseudographica`,
  `FairfaxHD`, and `/dev/fb0` font precedence
- [BBCode Colors & Style Tags](macros.md#bbcode) — `[b]`, `[color=#rrggbb]`,
  `[bg=...]`, `[/]`, and escaping
- [Interactive Prompts & Pickers](macros.md#input-directives) — `{param}`,
  `{file_picker}`, `{dir_picker}`, `{date_picker}`, `{time_picker}`, and
  `{datetime_picker}`
- [Date & Time Picker Modifiers](macros.md#datetime-picker-modifiers) — `:24h`,
  `:12h`, `:seconds`, `:mon`, `:sun`, `:adjacent`, `:no-adjacent`, and `:raw`
- [System, Path & Action Placeholders](macros.md#placeholders) —
  `{config_dir}`, `{fonts_dir}`, `{var:<name>}`, `{installed:...}`, and
  built-in macros
- [Conditional Boolean Modifiers](macros.md#conditional-boolean-modifiers) —
  `:if-true-text="..."` and `:if-false-text="..."`
- [Nerd Fonts & Emoji Icons (`{nf:...}`)](macros.md#nerd-fonts) — resolution
  order and 4-column icon slot alignment

### `[IMH]` Authors

- [`[IMH]` YAML Frontmatter](imh.md#frontmatter) — `title`, `width`, `height`,
  `interactive`, `refresh`, `refresh_action`, and `vars`
- [Form Widgets & Page Controls](imh.md#widgets) — `{input}`, `{radio}`,
  `{checkbox}`, `{button}`, `{run}`, `{page}`, and `{id:...}`
- [Read-Only `{var:<name>}` Parameters](imh.md#imh-vars) — 6 auto-exposed
  frontmatter keys, `--var KEY=VALUE`, and `BASHMENU_VAR_*`
- [HTML Frontend, BBCode & Multi-Line Table `<br/>`](imh.md#html-frontend) —
  semantic layout tags and preserved formatting across `<br/>`
- [Multi-Language Script Blocks (`bashmenu-<lang>`)](imh.md#script-blocks) —
  built-in interpreter aliases
- [UI-RPC Commands (`BASHMENU_BIN`)](imh.md#ui-rpc) — live in-place
  `type="action"` updates and background `refresh:` rules
- [`[IMH]` Schema Summary](schema.md#imh-schema) and
  [`ymlcheck --imh` Validation](ymlcheck.md#modes)

### Menu, Plugin & Terminal Authors

- [Menu Item Types (`bashmenu.mnu`)](schema.md#menu-types) — `menu`, `builtin`,
  `imh`, `notebook`, `inject_block`, and `{divider}`
- [Full `bashmenu.mnu` Item Schema](schema.md#bashmenu-mnu) — properties,
  flags, and submenu structure
- [Execution Modes](plugins-and-scripts.md#execution-modes) — `console`,
  `kitty_console`, `streaming`, and `interactive`
- [Custom Plugin Bundles & `data-*` Variables](widgets.md#plugin-variables)
  — `widget-plugins` overrides and `data-*-valid` constraints
- [16 Bundled Plugins (`defaults/plugins/`)](widgets.md#bundled-plugins)
  — including `calendar` and `gh-actions`
- [Utility Scripts (`defaults/scripts/`)](plugins-and-scripts.md#scripts) and
  [Templates (`defaults/templates/`)](plugins-and-scripts.md#templates)
- [`shortcuts.yml` Schema](schema.md#shortcuts-yml) and
  [Standalone `bm-kitty` Terminal Emulator](bashmenu.md#bm-kitty)
- [Profile Sync & `bmserver`](bmserver.md) — daemon setup, init templates,
  `sync.yml`, CLI `--sync-*` flags, `{sync}`, badges, and tombstones
- [Standalone Loading Spinner (`bm --spinner`)](bashmenu.md#spinner) — 9
  monochrome styles, automatic in-app/inline/`cheat -w` spinners, and exit-code
  preservation

---

## Local Terminal Manual Page

For source build prerequisites (Rust 1.80+ and `build-essential` on
Debian/Ubuntu or the equivalent C compiler/linker toolchain) and `./install.sh`
options, see
[bashmenu.md — Building from Source](bashmenu.md#building-from-source).

After running `./install.sh`, you can also read the offline terminal manual
page anytime:

```bash
man bashmenu
# or using the short alias:
man bm
```

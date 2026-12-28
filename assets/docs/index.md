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
| [bashmenu.md](bashmenu.md#execution-modes) | `bm-kitty` | Standalone Kitty Graphics Protocol terminal wrapper (`/dev/fb0` on Linux TTYs, native passthrough in Kitty/Ghostty/WezTerm). |
| [menuedit.md](menuedit.md) | `menuedit` | Visual menu tree editor, property inspector, import/export (`F6`/`F7`), and `--merge`. |
| [bashedit.md](bashedit.md) | `bashedit` | Built-in text editor with syntax highlighting, spell check (`F10`/`F12`), and swap recovery. |
| [themeedit.md](themeedit.md) | `themeedit` | Visual theme and palette editor with live preview, 256/TrueColor picker, and wallpapers. |
| [shortcutedit.md](shortcutedit.md) | `shortcutedit` | Custom keyboard shortcut and leader-key chord editor (`F9`). |
| [bmpager.md](bmpager.md) | `bmpager` | Terminal pager with Markdown/HTML rendering, clickable links, and inline images. |
| [cheat.md](cheat.md) | `cheat` | Cheatsheet search tool with local YAML frontmatter filtering and `cheat.sh` web lookup. |
| [ymlcheck.md](ymlcheck.md) | `ymlcheck` | Standalone validator for configs, menus, themes, layouts, shortcuts, `[IMH]` documents (with script linting), and locales. |

---

## Specifications & Guides

| Chapter | Topic | Summary |
| :--- | :--- | :--- |
| [schema.md](schema.md) | File Formats & Schemas | Complete specs for `bashmenu.yml`, `bashmenu.mnu`, `bashmenu.themes`, `shortcuts.yml`, `notes.yml`, `cheat.yml`, and HTML layouts. |
| [layouts.md](layouts.md) | HTML Layouts Reference | All 22 app and modal layout types, valid tags, attributes (multi-edge `border`, `padding`, default text wrapping), `<object type="clock" />` (`label`, `show-timezone`, `label-pos`) / `<object type="banner" />`, `<hr length="window" />`, and `height="auto"`. |
| [macros.md](macros.md) | Macros, Placeholders & Formatting | Dynamic input prompts, file/dir pickers, system placeholders, Nerd Fonts/emoji icons, and BBCode styling. |
| [imh.md](imh.md) | Interactive Markdown/HTML (`[IMH]`) | Building interactive terminal forms and multi-language scripted apps with `bashmenu --imh`. |
| [plugins-and-scripts.md](plugins-and-scripts.md) | Scripts, Templates & Plugins | Bundled scripts and templates, `inject_block`, execution modes, multi-platform notes, and 16 plugin folder bundles. |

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

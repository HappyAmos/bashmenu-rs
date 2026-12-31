# bmpager

<a id="index"></a>
## Index

- [← Documentation Index](index.md)
- [Overview](#overview)
- [Command-Line Options](#cli-options)
- [Plain Text vs. Formatted Mode](#modes)
- [Inline Images (Kitty Graphics Protocol & Half-Blocks)](#inline-images)
- [Navigation, Search, and Hyperlinks](#navigation)
- [Syntax Highlighting and Themes](#syntax)
- [Non-TTY Passthrough](#passthrough)

---

<a id="overview"></a>
## Overview

`bmpager` is a terminal file and stream pager. It displays plain text by
default, supports opt-in Markdown and HTML rendering, highlights source
code, and passes output straight through when stdout is piped.

![Preview of bmpager](../images/bmpager-table.png)

```bash
bmpager README.md
bmpager --imh assets/docs/bashmenu.md
```

---

<a id="cli-options"></a>
## Command-Line Options

| Flag | Default | Description |
| :--- | :--- | :--- |
| `[FILES...]` | stdin | One or more files to display. |
| `+N` | — | Jump to line number `N` on launch. |
| `+/PATTERN` | — | Jump to first match of `PATTERN`. |
| `-i`, `-m`, `--imh`, `--markdown`, `--html` | `false` | Render input as Markdown/HTML. |
| `-t`, `--tty` | `false` | Print processed output to stdout and exit. |
| `-w`, `--wrap`, `--wrap-text` | `false` | Soft-wrap lines to terminal width. |
| `--remote-images` | `false` | Download remote `http(s)://` images. |
| `--base-dir <DIR>` | File dir | Base directory for relative Markdown images and links. |
| `--syntax <LANG>` | Auto | Force syntax highlighting language. |
| `--no-syntax` | `false` | Disable syntax highlighting. |
| `--theme <NAME>` | Active | Override theme from `bashmenu.themes`. |
| `-c`, `--no-color` | `false` | Strip all ANSI color escape codes. |
| `--no-help` | `false` | Hide bottom help hints. |
| `--no-file`, `--no-edit`, `--view-only` | `false` | Disable launching an editor. |
| `--builtin-editor`, `--bm-editor` | — | Open files with `bashedit`. |
| `--system-editor`, `--default-editor` | — | Open files with system `$EDITOR`. |
| `--editor <CMD>` | — | Use a custom editor command. |
| `--max-lines <N>` | `1000000` | Maximum stored lines before truncating. |
| `--file`, `--edit-target <PATH>` | — | Associate a file path with piped input. |
| `--reload-cmd <CMD>` | — | Shell command used to reload content. |
| `--local` | `false` | Load configs from current directory. |
| `--repo` | `false` | Load configs from repository `defaults/`. |
| `--no-config` | `false` | Ignore on-disk config and theme files. |
| `-l`, `--locale <CODE>` | Auto | Override active display locale. |
| `-N`, `--no-save` | `false` | Load config normally, but block all saves (`BASHMENU_NO_SAVE=1`). |
| `-h`, `--help` | — | Print usage information and exit. |
| `-V`, `--version` | — | Print version and build channel (`<version> \| Weekly\|Nightly\|Testing\|Dev: <sha>`) and exit. |

---

<a id="modes"></a>
## Plain Text vs. Formatted Mode

`bmpager` renders files as plain text by default. Pass `-i`, `-m`, `--imh`,
`--markdown`, or `--html` to enable formatted Markdown and HTML rendering,
including tables, heading anchors (`<a id="...">`), inline images, all **27
Unicode font styles + 9 multi-row big fonts** (`[font=<name>]` /
`[ufont=<name>]` BBCode, `<font face|name|font="<name>">`, and `font="<name>"`
/ `unicode-font="<name>"` on generic HTML tags; multi-row big fonts render
unwrapped in body paragraphs, clip instead of wrapping in `<br/>` table cells,
strip cleanly in headings, and use `led` / `led-bold` for 4-row LEDs because
`7seg` resolves to 1-row `segmented`; see
[fonts.md — Multi-Row Big-Font Engine](fonts.md#big-fonts) and
[fonts.md — Unicode Font Styles](fonts.md#unicode-fonts)), and **multi-line
Markdown table cells** using `<br>`, `<br/>`, `<br />`, or hard line breaks.
On bare Linux TTYs without `/dev/fb0` TTF active, Unicode font tags fall back
to plain ASCII automatically.

![Mode comparison](../images/bmpager-modes.png)

---

<a id="inline-images"></a>
## Inline Images (Kitty Graphics Protocol & Half-Blocks)

In **Kitty**, **Ghostty**, and **WezTerm**, `bmpager` renders inline Markdown
and HTML images (`PNG`, `JPEG`, `WebP`, and `SVG`, including opt-in
`--remote-images`) as crisp full-resolution PNGs using the Kitty Graphics
Protocol:

- **Single-upload caching:** Each image is transmitted once per document and
  reused across redraws with smooth vertical pixel cropping when scrolled
  partially off the top or bottom of the viewport.
- **Clean lifecycle:** Image placements are cleared before opening the help
  modal (`h` / `?` / `F1`), and uploaded images are freed automatically on
  terminal resize, raw-mode toggle (`r`), or exit.
- **Linux framebuffer (`/dev/fb0`):** On bare Linux virtual consoles
  (`/dev/tty1`–`/dev/tty6`) when `/dev/fb0` is available (unless
  `BASHMENU_FB_DISABLE=1`), `bmpager` renders TrueColor text (using
  `settings.framebuffer_font` when configured) and pre-converted inline pixel
  PNG overlays in a single pass directly to the framebuffer—avoiding flicker
  and per-frame scaling overhead while smoothly cropping images during scroll.
- **No background wallpapers:** `bmpager` intentionally omits background
  wallpapers and uses solid theme colors so document text and inline images
  remain maximally readable.
- **Automatic fallback:** On other terminals, in non-TTY pipes (including
  `-t` / `--tty`), when `BASHMENU_KITTY_GRAPHICS_DISABLE=1` is set, or on
  text TTYs with `BASHMENU_FB_DISABLE=1`, `bmpager` automatically falls back
  to Unicode half-block (`▀`/`▄`) TrueColor rendering. Compact SVG badges and
  animated GIFs also render as Unicode half-blocks.

---

<a id="navigation"></a>
## Navigation, Search, and Hyperlinks

- Scroll line-by-line or page-by-page with arrow keys, `PageUp`/`PageDown`,
  or the mouse wheel.
- Search forward (`/`) and backward (`N`) through the document, or repeat
  the last forward match (`n`).
- Left-click any link (or press `l` / `o` to pick a link) to jump to an
  internal `#anchor`, open a linked local file, or launch an external URL.
  Press `Backspace` to return to your previous position.
- Open the viewed file in an editor (`e`) unless `--view-only` is set.
- **Linux virtual console (TTY) mouse:** On `/dev/tty1`–`/dev/tty6`, `bmpager`
  automatically reads mouse clicks and wheel scrolls from `evdev`
  (`/dev/input/event*`), GPM (`/dev/gpmctl`), or `/dev/input/mice` (`input`
  group). Set `BASHMENU_TTY_MOUSE_DISABLE=1` to
  disable TTY mouse input. See [bashmenu.md](bashmenu.md#framebuffer) for setup.

---

<a id="syntax"></a>
## Syntax Highlighting and Themes

In plain-text mode, `bmpager` automatically detects source code languages
and highlights visible lines lazily using the active theme's `syntax`
palette from `bashmenu.themes`. See [schema.md](schema.md#bashmenu-themes)
for syntax token details.

---

<a id="passthrough"></a>
## Non-TTY Passthrough

When stdout is not an interactive terminal (for example, when piping to
another command or redirecting to a file), `bmpager` writes the processed
lines directly to stdout and exits with status `0`.

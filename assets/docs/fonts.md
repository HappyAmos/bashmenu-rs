# BashMenu Fonts Reference

<a id="index"></a>
## Index

- [← Documentation Index](index.md)
- [1. Overview & Where Fonts Apply](#overview)
- [2. Multi-Row Big-Font Engine (9 Styles)](#big-fonts)
- [3. Single-Row Unicode Font Styles (27 Styles)](#unicode-fonts)
- [4. Bundled TrueType Fonts & `fontconfig` Fallbacks](#bundled-fonts)
- [5. Nerd Fonts & Emoji Icons (`{nf:...}`)](#nerd-fonts)
- [Related Documentation](#related)

---

<a id="overview"></a>
## 1. Overview & Where Fonts Apply

BashMenu ships a zero-dependency font layer covering multi-row terminal block
fonts, single-codepoint Unicode text transforms, and bundled SIL OFL 1.1
TrueType fonts for `/dev/fb0` and desktop terminals. All font documentation
lives on this page as the single source of truth.

| Font System | Where It Applies |
| :--- | :--- |
| Multi-row big fonts (9 styles) | `<object type="clock" />`, `<object type="banner" />`, `{clock}` modal (`b`/`B`), `themeedit` (`Widgets: -> <clock-id> -> Font`), and `bmpager` / `bashedit` Markdown previews (`F6`/`Shift+F6`) via `[font=<name>]` / `[ufont=<name>]`, `<font face\|name\|font="<name>">`, or `font="<name>"` / `unicode-font="<name>"`. |
| Single-row Unicode fonts (27 styles) | BBCode `[font=<name>]` / `[ufont=<name>]`, HTML `<font face="<name>">` / `font="<name>"` / `unicode-font="<name>"`, clock `font=` and `date-font=`, `bmpager`, `bashedit` Markdown previews (`F6`/`Shift+F6`), `[IMH]`, and static HTML layout cells. |
| Bundled TrueType fonts (4 families) | `/dev/fb0` framebuffer rendering (`settings.framebuffer_font`, `BASHMENU_FB_FONT`, `bm-kitty --font`) and desktop terminal `fontconfig` fallbacks. |
| Nerd Fonts & emoji icons (`{nf:...}`) | Menu item icons, selection indicators, and anywhere macros expand (see [Section 5](#nerd-fonts)). |

---

<a id="big-fonts"></a>
## 2. Multi-Row Big-Font Engine (9 Styles)

Both `<object type="clock" />` and `<object type="banner" />` (and the
interactive `{clock}` modal) share a zero-dependency ANSI/Unicode block-glyph
font engine supporting **9 multi-row/plain styles** plus all **27 single-row
Unicode font styles** (`1` row tall; see [Section 3](#unicode-fonts),
degrading cleanly to plain text on bare Linux TTYs without `/dev/fb0` TTF
active):

| Style (`font` / `style`) | Aliases | Height | Appearance |
| :--- | :--- | :--- | :--- |
| `system` | `plain`, `normal`, `tiny`, `1row` | 1 row | Plain 1-row terminal text with colon-blink support. |
| `mini` | `small`, `3row`, `half-mini` | 3 rows | Compact 3-row half-block glyphs (bare-TTY safe). |
| `thin` | `line`, `wire` | 3 rows | Cap-aligned 3-row box-drawing line-art glyphs. |
| `retro` | `large-type`, `large_type`, `largetype`, `hp` | 3 rows | Unicode 16.0 Legacy Computing Large Type Pieces (`U+1CE1A–U+1CE50`, HP terminal style; degrades to `thin` on bare TTY without TTF). |
| `led` | `7seg`, `digital` | 4 rows | Crisp thin 7-segment LED (`▌▐▀▄ `, bare-TTY safe). |
| `led-bold` | `led_bold`, `ledbold` | 4 rows | Chunky gapped 7-segment LED (`█▀▄ `, bare-TTY safe). |
| `block` | `half`, `half-block` | 4 rows | Bold retro half-block glyphs (bare-TTY safe). |
| `compact` | `quad`, `quadrant` | 4 rows | Half-width 2×2 quadrant-block glyphs. |
| `tall` | `banner`, `big` | 7 rows | Solid full-block banner glyphs (bare-TTY safe). |
| *(27 Unicode styles)* | see [Section 3](#unicode-fonts) | 1 row | Single-row Unicode transform (`double`, `wide`, `serif-bold`, `sup`, `sub`, `circled`, `bubble-dark`/`circled-dark`, `flip`, `braille`, `outlined`, `segmented`, etc.; plain text on bare TTY without TTF). |

### Using Big Fonts in `bmpager` (and `bashedit` Markdown Previews)

`bmpager` (and `bashedit` Markdown previews via `F6`/`Shift+F6`, which invoke
`bmpager --markdown`) also expands all **9 `BigFontStyle` styles** through
`[font=<name>]` / `[ufont=<name>]`, HTML `<font face|name|font="<name>">`, and
`font="<name>"` / `unicode-font="<name>"` on generic HTML tags:

- **Body paragraphs:** Multi-row big-font text emits unwrapped so block-art
  glyphs never wrap mid-character (preserving blockquote/list prefixes,
  alignment, and inline ANSI styles).
- **Multi-line `<br/>` table cells:** Expand into preformatted rows that clip
  rather than word-wrapping in narrow cells, preserving leading spaces and
  glyph alignment.
- **`system` / `plain` & headings:** `system` / `plain` passes through as 1-row
  text. Single-line headings strip big-font tags cleanly to plain text (keeping
  stable `#anchor` slugs).
- **`7seg` precedence:** In `[font=7seg]` / `<font face="7seg">` (including
  `bmpager`), `7seg` resolves to 1-row `segmented` (`UnicodeFont` is checked
  first); use `led` or `led-bold` for 4-row LED digits in `bmpager`. In
  `<object type="clock|banner" font="7seg">`, `7seg` still maps to 4-row `led`.
- **Single-row slots & `[IMH]`:** 1-row UI slots (menu labels, status
  gutters, prompts, and toasts) and `[IMH]` modals (`InteractiveMarkdownModal`)
  only apply the 27 single-row Unicode font styles.

### Curated 20-Font `{clock}` Cycle & Clock Punctuation

In `{clock}` (`b` forward / `B` backward) and `themeedit`
(`Widgets: -> <clock-id> -> Font`), cycling steps through a curated **20-font
clock cycle**: the 9 built-in styles above plus 11 digit-capable Unicode styles:
`double`, `wide`, `serif-bold`, `sup`, `sub`, `circled`, `bubble-dark` (alias
`circled-dark`), `flip`, `braille`, `outlined`, and `segmented`.

- **`7seg` vs. `segmented`:** On `<object type="clock|banner">`, `font="7seg"`
  still maps to 4-row `led`. Use `font="segmented"` or `lcd` for single-row
  Unicode 7-segment digits.
- **`sup` / `sub` separators & `sup` dates:** In `sup` and `sub` clocks, time
  separators render as inline-sized `˙` (`U+02D9`) or `.` instead of oversized
  `:`. `sup` date lines also omit commas (`", "` becomes `"  "`, stray commas
  stripped) so baseline commas do not hang beneath raised letters.
- **Independent date font (`date-font`):** Layout clocks accept `date-font`
  (`plain`, aliases `system`, `normal`, `default`, `none`, or any of the 27
  Unicode font names/aliases; editable in `themeedit` under
  `Widgets: -> <clock-id> -> Date Font`). It falls back to plain text on bare
  TTYs without TTF or when the styled date exceeds cell width. See
  [widgets.md — `<object type="clock" />`](widgets.md#clock-object).

### Natural `height="auto"` Sizing

When a `<tbody>` (or nested child section) uses `height="auto"` around a big
widget, the solver reserves the font's natural height (`1` for `system` and
Unicode styles; `3` for `mini`, `thin`, and `retro`; `4` for `led`, `led-bold`,
`block`, and `compact`; `7` for `tall`). For `<object type="clock" />`:

- `date="true"` adds **`+1` row** (e.g., `2` for `system`, `4` for
  `mini`/`thin`, `5` for `led`).
- `label-pos="top"` or `"bottom"` with a visible label adds **`+1` row** (so
  `date="true"` **plus** `label-pos="top"` or `"bottom"` adds **`+2` rows**).
- `label-pos="inline"` adds **`+1` row** only when `date="false"` and a label
  or timezone readout is visible.

### Responsive Fallback

When the solved area is smaller than the requested font, rendering scales down
automatically without clipping:

1. If height is `3` rows and the requested font is taller than `3`, it steps
   down to `mini`.
2. If `tall` is selected and height is under `7` rows, it steps down to
   `block`.
3. If the rendered text is wider than the available columns and height is at
   least `4`, it tries `compact`.
4. If it still does not fit or height is under `3` rows, it falls back to
   plain single-line text.

---

<a id="unicode-fonts"></a>
## 3. Single-Row Unicode Font Styles (27 Styles)

BashMenu supports **27 single-codepoint Unicode font styles** (no combining
marks) in BBCode (`[font=<name>]...[/font]` or `[ufont=<name>]...[/ufont]`,
closing with `[/font]`, `[/ufont]`, or `[/]`) and in HTML layouts/plugins via
`<font face="<name>">...</font>` (also accepts `name=` or `font=`) or
`font="<name>"` / `unicode-font="<name>"` attributes. Names are
case-insensitive and normalize `_` to `-`.

### Legacy Computing Font Coverage

BashMenu bundles the SIL OFL 1.1 fonts **`BabelStonePseudographica`** and
**`FairfaxHD`** under `defaults/fonts/` (see [Section 4](#bundled-fonts)) to
cover Unicode 13.0–17.0 `Symbols for Legacy Computing` (`U+1FB00–U+1FBFF`) and
`Symbols for Legacy Computing Supplement` (`U+1CC00–U+1CEBF`), including:

- **Outlined / Hollow Latin (`outlined`):** `A–Z` / `a–z` (`U+1CCD6–U+1CCEF`)
  and `0–9` (`U+1CCF0–U+1CCF9`).
- **7-Segment / LCD Digits (`segmented`):** `0–9` (`U+1FBF0–U+1FBF9`).
- **Large Type Pieces (`retro` 3-row big font):** `U+1CE1A–U+1CE50` (see
  [Section 2](#big-fonts)).

### Canonical Names & Aliases

| Group | Canonical Name | Aliases |
| :--- | :--- | :--- |
| Math Alphanumeric (13) | `serif-bold` | `serifbold`, `math-bold` |
| | `serif-italic` | `serifitalic`, `math-italic` |
| | `serif-bold-italic` | `serifbolditalic`, `bold-italic`, `bolditalic` |
| | `sans` | `sans-serif`, `sansserif` |
| | `sans-bold` | `sansbold` |
| | `sans-italic` | `sansitalic` |
| | `sans-bold-italic` | `sansbolditalic` |
| | `script` | `cursive`, `calligraphy` |
| | `script-bold` | `scriptbold`, `cursive-bold`, `cursivebold` |
| | `fraktur` | `gothic`, `blackletter` |
| | `fraktur-bold` | `frakturbold`, `gothic-bold`, `gothicbold` |
| | `double` | `double-struck`, `doublestruck`, `blackboard`, `outline` |
| | `mono` | `monospace`, `typewriter` |
| Stylized & Fun (12) | `wide` | `fullwidth`, `full-width`, `vaporwave` |
| | `smallcaps` | `small-caps`, `sc` |
| | `sup` | `super`, `superscript` |
| | `sub` | `subscript` |
| | `circled` | `bubble` |
| | `bubble-dark` | `circled-dark`, `circleddark`, `bubbledark`, `neg-circled` |
| | `squared` | `box` |
| | `squared-dark` | `squareddark`, `box-dark`, `boxdark`, `neg-squared` |
| | `paren` | `parenthesized` |
| | `flip` | `upside-down`, `upsidedown`, `inverted` |
| | `braille` | — |
| | `runic` | `runes`, `futhark`, `elder-futhark` |
| Legacy Computing (2) | `outlined` | `hollow`, `retro-outline`, `retro-outlined` |
| | `segmented` | `lcd`, `seven-seg`, `sevenseg`, `7seg` *(note: in `<object type="clock\|banner" font="7seg">`, `7seg` maps to 4-row `led`)* |

### Behavior & Fallback Rules

- **Width & direction:** `wide` characters measure as double terminal columns
  and `flip` reverses character and nested span order; `visible_text_len()` and
  `truncate_to_width()` account for both.
- **Mismatched closes:** `[/font]` / `[/ufont]` pops only the nearest font
  layer without discarding inner style tags such as `[b]`.
- **Bare-TTY auto-fallback:** On bare Linux virtual consoles (`TERM=linux`)
  without `/dev/fb0` TTF rendering active, tags strip cleanly to plain ASCII.
  Full Unicode renders in GUI terminals and `/dev/fb0` mode.
- **Subscript coverage:** Unicode defines no single-codepoint subscript glyphs
  for `b`, `c`, `d`, `f`, `g`, `q`, `w`, `y`, or `z`; `sub` leaves those
  letters as plain ASCII.
- **`/dev/fb0` wide/fullwidth fallback:** In framebuffer mode, fullwidth ASCII
  characters (`U+FF01..=U+FF5E`) fall back to horizontally centered ASCII
  glyphs in both TrueType and 8×16 bitmap modes, and ideographic space
  (`U+3000`) renders blank (underlined when underlined).

---

<a id="bundled-fonts"></a>
## 4. Bundled TrueType Fonts & `fontconfig` Fallbacks

BashMenu bundles four SIL OFL 1.1 TrueType font families under
`defaults/fonts/` (each with its `OFL.txt` license file), tracked
non-destructively via `.upstream-hashes` and `.updates/` (`--update-fonts`):

| Family Folder | Role & Coverage |
| :--- | :--- |
| `JetBrainsMonoNerdFontMono/` | Primary monospace Nerd Font with PUA icons. |
| `JuliaMono/` | Broad Unicode and Mathematical Alphanumeric coverage (`JuliaMono-Regular`). |
| `BabelStonePseudographica/` | Unicode 13.0–17.0 Legacy Computing (`U+1FB00–U+1FBFF`, `U+1CC00–U+1CEBF`, including Large Type Pieces `U+1CE1A–U+1CE50`). |
| `FairfaxHD/` | Companion Legacy Computing and retro computing symbol coverage. |

### Automatic `fontconfig` Registration (GUI Terminals)

On Linux and BSD, `install.sh` (and `bm --update`) symlinks
`${XDG_DATA_HOME:-$HOME/.local/share}/fonts/bashmenu` to
`~/.config/bashmenu/fonts` (skipping if a non-symlink already exists) and runs
`fc-cache -f`. `.deb` packages symlink `/usr/share/fonts/truetype/bashmenu` to
`/usr/share/bashmenu/defaults/fonts` with `fc-cache -f` in `postinst`/`postrm`.
`uninstall.sh` removes the symlink when removing configs.

GUI terminals (Ghostty, Kitty, WezTerm, Alacritty, etc.) automatically gain
all four bundled fallback families—covering all 27 Unicode font styles and
Legacy Computing blocks—without editing terminal font configurations.

### `/dev/fb0` Font Precedence & Fallback Chain

On bare Linux consoles running `/dev/fb0` TrueType rendering, `bashmenu` and
`bm-kitty` select the primary font in this order:

1. `bm-kitty --font <FONT>`
2. Explicit `settings.framebuffer_font` in `bashmenu.yml` (`auto`, `none`,
   font filename, family substring such as `JuliaMono`, or `.ttf`/`.otf` path)
3. `BASHMENU_FB_FONT` (used in `auto` mode as a direct font path)
4. Auto-discovered Nerd Font

BashMenu searches `$XDG_CONFIG_HOME/bashmenu/fonts/`,
`~/.config/bashmenu/fonts/`, `$BASHMENU_DEFAULTS_DIR/fonts/`,
`/usr/share/bashmenu/defaults/fonts/`, and `./defaults/fonts/`, plus standard
user/system font directories (`{fonts_dir}`). When loading a `.ttf`/`.otf`
face, it discovers sibling `Bold`/`Italic`/`BoldItalic` variants (with
faux-bold fallback) and attaches up to **4** Unicode/Math/Legacy fallback fonts
(`JuliaMono-Regular`, `BabelStonePseudographica`, `FairfaxHD`, plus system
fallbacks such as `NotoSansMath`, `STIXTwoMath`, `DejaVuSans`,
`FreeSerif`/`FreeSans`, `NotoSansSymbols`, and `SymbolsNerdFontMono`), plus a
Nerd Font PUA icon fallback when needed.

---

<a id="nerd-fonts"></a>
## 5. Nerd Fonts & Emoji Icons (`{nf:...}`)

> **Lives in `macros.md`:** The `{nf:[ascii]:[nerd-hex]:[emoji]}` icon macro,
> terminal capability resolution order, and 4-column icon slot alignment rules
> are documented alongside the other inline macros in
> [macros.md — Nerd Fonts & Emoji Icons (`{nf:...}`)](macros.md#nerd-fonts).

---

<a id="related"></a>
## Related Documentation

- [index.md — Documentation Index](index.md)
- [widgets.md — Layout Widgets & Plugins Reference](widgets.md)
- [macros.md — Macros, Placeholders & Formatting](macros.md)
- [layouts.md — HTML Layouts Reference](layouts.md)
- [schema.md — Configuration & Theme Schemas](schema.md)
- [themeedit.md — `Widgets:` Controls](themeedit.md#pickers)
- [bashmenu.md — Clock Modal & Framebuffer Setup](bashmenu.md#clock)
- [bmpager.md — Markdown Pager Formatting](bmpager.md#modes)
- [bashedit.md — Markdown Preview](bashedit.md#tools)
- [imh.md — Interactive Markdown/HTML (`[IMH]`)](imh.md#html-frontend)
- [ymlcheck.md — Theme & Layout Validation](ymlcheck.md#modes)

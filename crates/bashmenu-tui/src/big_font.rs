//! Built-in zero-dependency ANSI/Unicode block-character enlarged font renderer.
//!
//! Powers `<object type="clock" />`, `<object type="banner" />`, and the
//! built-in `{clock}` modal (`Clock` / `Stopwatch` / `Timer`).
//!
//! Nine multi-row/plain styles plus all 27 single-row [`UnicodeFont`] styles are supported:
//! - **`system`** (alias `plain`, `normal`, `tiny`, `1row`) — 1 row tall, plain terminal text
//! - **`mini`** (alias `small`, `3row`) — 3 rows tall, compact half-block (`█▀▄ `, bare-TTY safe)
//! - **`thin`** (alias `line`, `wire`) — 3 rows tall, cap-aligned box-drawing line-art
//! - **`retro`** (alias `large-type`, `largetype`, `hp`) — 3 rows tall, Unicode 16.0 Legacy
//!   Computing Large Type Pieces (`U+1CE1A..U+1CE50`; degrades to `thin` on bare TTYs)
//! - **`led`** — 4 rows tall, crisp thin 7-segment digital LED (`▌▐▀▄ `, bare-TTY safe)
//! - **`led-bold`** — 4 rows tall, chunky gapped 7-segment digital LED (`█▀▄ `, bare-TTY safe)
//! - **`block`** (alias `half`) — 4 rows tall, bold retro half-block (`█▀▄ `, bare-TTY safe)
//! - **`compact`** (alias `quad`) — 4 rows tall, half-width 2×2 quadrant blocks (`█▀▄▌▐▛▜▙▟▘▝▖▗▚▞`)
//! - **`tall`** (alias `banner`) — 7 rows tall, solid full-block banner (`█`)
//! - **Unicode fonts** (`double`, `wide`, `serif-bold`, `sup`, `sub`, `circled`, `bubble-dark`,
//!   `flip`, `braille`, `outlined`, `segmented`, plus all other [`UnicodeFont`] styles) — 1 row
//!   tall, degrades cleanly to plain text when [`crate::unicode_font::unicode_fonts_enabled`] is
//!   false.

use unicode_width::UnicodeWidthStr;

use crate::unicode_font::{unicode_fonts_enabled, UnicodeFont};

/// Named big-font rendering styles for HTML `<object>` widgets and `{clock}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BigFontStyle {
    /// Plain single-row terminal text (1 row tall).
    System,
    /// Compact 3-row half-block font (bare-TTY safe).
    Mini,
    /// Cap-aligned 3-row box-drawing line-art font.
    Thin,
    /// 3-row Unicode 16.0 Legacy Computing Large Type banner font (degrades to `thin` on bare TTY).
    Retro,
    /// Crisp thin 7-segment digital LED (4 rows tall, bare-TTY safe).
    #[default]
    Led,
    /// Chunky gapped 7-segment digital LED (4 rows tall, bare-TTY safe).
    LedBold,
    /// Bold retro half-block font (4 rows tall, bare-TTY safe).
    Block,
    /// Compact half-width 2×2 quadrant-block font (4 rows tall).
    Compact,
    /// Giant solid full-block banner font (7 rows tall, bare-TTY safe).
    Tall,
    /// Single-row Unicode font transformation (1 row tall; degrades to plain text on bare TTY).
    Unicode(UnicodeFont),
}

impl BigFontStyle {
    /// Curated 20-font cycle for `{clock}` (`b`/`B`): 9 built-in big fonts + 11 visually distinct
    /// digit-capable Unicode fonts.
    pub const CLOCK_CYCLE: &'static [BigFontStyle] = &[
        Self::System,
        Self::Mini,
        Self::Thin,
        Self::Retro,
        Self::Led,
        Self::LedBold,
        Self::Block,
        Self::Compact,
        Self::Tall,
        Self::Unicode(UnicodeFont::DoubleStruck),
        Self::Unicode(UnicodeFont::Wide),
        Self::Unicode(UnicodeFont::SerifBold),
        Self::Unicode(UnicodeFont::Superscript),
        Self::Unicode(UnicodeFont::Subscript),
        Self::Unicode(UnicodeFont::Circled),
        Self::Unicode(UnicodeFont::CircledDark),
        Self::Unicode(UnicodeFont::Flip),
        Self::Unicode(UnicodeFont::Braille),
        Self::Unicode(UnicodeFont::Outlined),
        Self::Unicode(UnicodeFont::Segmented),
    ];

    /// Parses a named font style (case-insensitive, with friendly aliases).
    pub fn parse(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "system" | "plain" | "normal" | "tiny" | "1row" => Some(Self::System),
            "mini" | "small" | "3row" | "half-mini" => Some(Self::Mini),
            "thin" | "line" | "wire" => Some(Self::Thin),
            "retro" | "large-type" | "large_type" | "largetype" | "hp" => Some(Self::Retro),
            "led" | "7seg" | "digital" => Some(Self::Led),
            "led-bold" | "led_bold" | "ledbold" => Some(Self::LedBold),
            "block" | "half" | "half-block" => Some(Self::Block),
            "compact" | "quad" | "quadrant" => Some(Self::Compact),
            "tall" | "banner" | "big" => Some(Self::Tall),
            _ => UnicodeFont::parse(name).map(Self::Unicode),
        }
    }

    /// Parses an optional font name, falling back to `default` if absent or unknown.
    pub fn parse_or_default(name: Option<&str>, default: Self) -> Self {
        name.and_then(Self::parse).unwrap_or(default)
    }

    /// Canonical lowercase name of this font style.
    pub const fn name(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Mini => "mini",
            Self::Thin => "thin",
            Self::Retro => "retro",
            Self::Led => "led",
            Self::LedBold => "led-bold",
            Self::Block => "block",
            Self::Compact => "compact",
            Self::Tall => "tall",
            Self::Unicode(uf) => uf.name(),
        }
    }

    /// Cycles forward to the next font style in [`Self::CLOCK_CYCLE`].
    pub fn next(self) -> Self {
        if let Some(idx) = Self::CLOCK_CYCLE.iter().position(|&s| s == self) {
            Self::CLOCK_CYCLE[(idx + 1) % Self::CLOCK_CYCLE.len()]
        } else {
            Self::CLOCK_CYCLE[0]
        }
    }

    /// Cycles backward to the previous font style in [`Self::CLOCK_CYCLE`].
    pub fn prev(self) -> Self {
        if let Some(idx) = Self::CLOCK_CYCLE.iter().position(|&s| s == self) {
            Self::CLOCK_CYCLE[(idx + Self::CLOCK_CYCLE.len() - 1) % Self::CLOCK_CYCLE.len()]
        } else {
            Self::CLOCK_CYCLE[Self::CLOCK_CYCLE.len() - 1]
        }
    }

    /// Terminal row height required by this font style.
    pub const fn row_height(self) -> usize {
        match self {
            Self::System | Self::Unicode(_) => 1,
            Self::Mini | Self::Thin | Self::Retro => 3,
            Self::Tall => 7,
            Self::Led | Self::LedBold | Self::Block | Self::Compact => 4,
        }
    }
}

/// Parses a `<object type="clock" date-font="..." />` or `widget-clocks.<id>.date-font` value.
///
/// Returns `Some(None)` for explicit plain text (`"plain"`, `"system"`, `"normal"`, `"default"`,
/// `"none"`), `Some(Some(uf))` for any of the 27 [`UnicodeFont`] names/aliases, or `None` if
/// unrecognized.
pub fn parse_clock_date_font(name: &str) -> Option<Option<UnicodeFont>> {
    let trimmed = name.trim().trim_matches('"').trim_matches('\'');
    match trimmed.to_ascii_lowercase().as_str() {
        "plain" | "system" | "normal" | "default" | "none" => Some(None),
        _ => UnicodeFont::parse(trimmed).map(Some),
    }
}

/// Styles a clock date line with a single-row [`UnicodeFont`].
///
/// For [`UnicodeFont::Superscript`], commas are removed (`", "` -> `"  "`, stray `","` stripped)
/// so baseline commas do not hang beneath raised superscript letters.
pub fn format_clock_date_with_unicode_font(raw_date: &str, uf: UnicodeFont) -> String {
    if uf == UnicodeFont::Superscript {
        let cleaned = raw_date.replace(", ", "  ").replace(',', "");
        uf.transform(&cleaned)
    } else {
        uf.transform(raw_date)
    }
}

/// Resolves `{locale.<key>}` tokens in a banner `text="..."` string using the
/// active `bashmenu_core::i18n` catalog. Unknown tokens are left intact.
pub fn resolve_banner_text(raw: &str) -> String {
    if !raw.contains("{locale.") {
        return raw.to_string();
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find("{locale.") {
        out.push_str(&rest[..start]);
        let after_prefix = &rest[start + "{locale.".len()..];
        if let Some(end) = after_prefix.find('}') {
            let key = after_prefix[..end].trim();
            if !key.is_empty() {
                out.push_str(&bashmenu_core::i18n::translate(key));
            } else {
                out.push_str("{locale.}");
            }
            rest = &after_prefix[end + 1..];
        } else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

/// Renders `text` into big-font terminal lines using the requested [`BigFontStyle`].
pub fn render_big_text(text: &str, style: BigFontStyle) -> Vec<String> {
    render_big_text_with_options(text, style, false)
}

/// Renders `text` into big-font terminal lines, optionally blanking out `:`
/// glyphs while preserving their exact 2-column width (for jitter-free clock blinking).
pub fn render_big_text_with_options(
    text: &str,
    style: BigFontStyle,
    hide_colons: bool,
) -> Vec<String> {
    if text.is_empty() {
        return vec![String::new(); style.row_height()];
    }
    match style {
        BigFontStyle::System => {
            let plain = if hide_colons {
                text.replace(':', " ")
            } else {
                text.to_string()
            };
            vec![plain]
        }
        BigFontStyle::Unicode(uf) => {
            if !unicode_fonts_enabled() {
                let plain = if hide_colons {
                    text.replace(':', " ")
                } else {
                    text.to_string()
                };
                return vec![plain];
            }
            let rendered = if hide_colons {
                match uf {
                    // Fullwidth colon `：` is 2 cells wide; replace with fullwidth space `\u{3000}`.
                    UnicodeFont::Wide => uf.transform(text).replace('\u{FF1A}', "\u{3000}"),
                    // Braille colon `⠒` is 1 cell wide; replace with Braille blank `\u{2800}`.
                    UnicodeFont::Braille => uf.transform(text).replace('\u{2812}', "\u{2800}"),
                    _ => uf.transform(&text.replace(':', " ")),
                }
            } else {
                match uf {
                    // Use inline-sized 1-cell dot separators so `:` doesn't tower over sup/sub digits.
                    UnicodeFont::Superscript => uf.transform(text).replace(':', "\u{02D9}"),
                    UnicodeFont::Subscript => uf.transform(text).replace(':', "."),
                    _ => uf.transform(text),
                }
            };
            vec![rendered]
        }
        BigFontStyle::Mini => render_3row_from_fn(text, mini_glyph, hide_colons),
        BigFontStyle::Thin => render_3row_from_fn(text, thin_glyph, hide_colons),
        BigFontStyle::Retro => {
            if unicode_fonts_enabled() {
                render_3row_from_fn(text, retro_glyph, hide_colons)
            } else {
                render_3row_from_fn(text, thin_glyph, hide_colons)
            }
        }
        BigFontStyle::Led => render_4row_from_fn(text, led_glyph, hide_colons),
        BigFontStyle::LedBold => render_4row_from_fn(text, led_bold_glyph, hide_colons),
        BigFontStyle::Block => render_half_from_fn(text, block_bitmap, hide_colons),
        BigFontStyle::Compact => render_quad_from_fn(text, block_bitmap, hide_colons),
        BigFontStyle::Tall => render_tall_from_fn(text, block_bitmap, hide_colons),
    }
}

/// Renders `text` with responsive fallback so it never clips awkwardly inside
/// `(max_width, max_height)`:
/// 1. Tries `preferred` (downgrading `Tall` -> `Block` if `max_height < 7`, and
///    4/7-row fonts -> `Mini` when `max_height == 3`).
/// 2. If too wide for `max_width` and `max_height >= 4`, tries [`BigFontStyle::Compact`].
/// 3. If still too wide or `max_height < 3`, falls back to plain single-line text.
pub fn render_big_text_fit(
    text: &str,
    preferred: BigFontStyle,
    max_width: u16,
    max_height: u16,
) -> Vec<String> {
    render_big_text_fit_with_blink(text, preferred, max_width, max_height, false)
}

/// Like [`render_big_text_fit`], with optional jitter-free colon blinking.
pub fn render_big_text_fit_with_blink(
    text: &str,
    preferred: BigFontStyle,
    max_width: u16,
    max_height: u16,
    hide_colons: bool,
) -> Vec<String> {
    let max_w = max_width as usize;
    let max_h = max_height as usize;
    if preferred == BigFontStyle::System || max_w == 0 {
        let plain = if hide_colons {
            text.replace(':', " ")
        } else {
            text.to_string()
        };
        return vec![plain];
    }
    if matches!(preferred, BigFontStyle::Unicode(_)) {
        let lines = render_big_text_with_options(text, preferred, hide_colons);
        let rendered_w = lines
            .iter()
            .map(|l| UnicodeWidthStr::width(l.as_str()))
            .max()
            .unwrap_or(0);
        if rendered_w <= max_w {
            return lines;
        }
        let plain = if hide_colons {
            text.replace(':', " ")
        } else {
            text.to_string()
        };
        return vec![plain];
    }
    if max_h < 3 {
        let plain = if hide_colons {
            text.replace(':', " ")
        } else {
            text.to_string()
        };
        return vec![plain];
    }

    let candidate = if max_h == 3 && preferred.row_height() > 3 {
        BigFontStyle::Mini
    } else if preferred == BigFontStyle::Tall && max_h < 7 {
        BigFontStyle::Block
    } else {
        preferred
    };

    let lines = render_big_text_with_options(text, candidate, hide_colons);
    let rendered_w = lines
        .iter()
        .map(|l| UnicodeWidthStr::width(l.as_str()))
        .max()
        .unwrap_or(0);
    if rendered_w <= max_w {
        return lines;
    }

    if max_h >= 4 && candidate != BigFontStyle::Compact {
        let compact = render_big_text_with_options(text, BigFontStyle::Compact, hide_colons);
        let compact_w = compact
            .iter()
            .map(|l| UnicodeWidthStr::width(l.as_str()))
            .max()
            .unwrap_or(0);
        if compact_w <= max_w {
            return compact;
        }
    }

    let plain = if hide_colons {
        text.replace(':', " ")
    } else {
        text.to_string()
    };
    vec![plain]
}

fn render_3row_from_fn(
    text: &str,
    lookup: fn(char) -> &'static [&'static str; 3],
    hide_colons: bool,
) -> Vec<String> {
    let mut rows = vec![String::new(); 3];
    let chars: Vec<char> = text.chars().collect();
    for (idx, ch) in chars.iter().enumerate() {
        let g = if hide_colons && *ch == ':' {
            &["  ", "  ", "  "]
        } else {
            lookup(*ch)
        };
        for r in 0..3 {
            rows[r].push_str(g[r]);
            if idx + 1 < chars.len() {
                rows[r].push(' ');
            }
        }
    }
    rows
}

fn mini_glyph(ch: char) -> &'static [&'static str; 3] {
    match ch.to_ascii_uppercase() {
        'A' => &["█▀█", "█▀█", "▀ ▀"],
        'B' => &["█▀▄", "█▀▄", "▀▀ "],
        'C' => &["█▀▀", "█  ", "▀▀▀"],
        'D' => &["█▀▄", "█ █", "▀▀ "],
        'E' => &["█▀▀", "█▀▀", "▀▀▀"],
        'F' => &["█▀▀", "█▀▀", "▀  "],
        'G' => &["█▀▀", "█ ▄", "▀▀▀"],
        'H' => &["█ █", "█▀█", "▀ ▀"],
        'I' => &["▀█▀", " █ ", "▀▀▀"],
        'J' => &["  █", "▄ █", "▀▀▀"],
        'K' => &["█ █", "█▀▄", "▀ ▀"],
        'L' => &["█  ", "█  ", "▀▀▀"],
        'M' => &["█▄ ▄█", "█ ▀ █", "▀   ▀"],
        'N' => &["█▄ █", "█ ▀█", "▀  ▀"],
        'O' => &["█▀█", "█ █", "▀▀▀"],
        'P' => &["█▀█", "█▀▀", "▀  "],
        'Q' => &["█▀█", "█▄█", "▀▀▄"],
        'R' => &["█▀█", "█▀▄", "▀ ▀"],
        'S' => &["█▀▀", "▀▀█", "▀▀▀"],
        'T' => &["▀█▀", " █ ", " ▀ "],
        'U' => &["█ █", "█ █", "▀▀▀"],
        'V' => &["█ █", "█ █", " ▀ "],
        'W' => &["█   █", "█ ▄ █", "▀▀ ▀▀"],
        'X' => &["█ █", "▄▀▄", "▀ ▀"],
        'Y' => &["█ █", "▀█▀", " ▀ "],
        'Z' => &["▀▀█", "▄▀ ", "▀▀▀"],
        '0' => &["█▀█", "█ █", "▀▀▀"],
        '1' => &["▄█ ", " █ ", "▀▀▀"],
        '2' => &["▀▀█", "█▀▀", "▀▀▀"],
        '3' => &["▀▀█", " ▀█", "▀▀▀"],
        '4' => &["█ █", "▀▀█", "  ▀"],
        '5' => &["█▀▀", "▀▀█", "▀▀▀"],
        '6' => &["█▀▀", "█▀█", "▀▀▀"],
        '7' => &["▀▀█", "  █", "  ▀"],
        '8' => &["█▀█", "█▀█", "▀▀▀"],
        '9' => &["█▀█", "▀▀█", "▀▀▀"],
        ':' => &["  ", "▄ ", "▀ "],
        '.' => &[" ", " ", "▀"],
        ',' => &[" ", " ", "▄"],
        '-' => &["   ", "▀▀▀", "   "],
        '_' => &["   ", "   ", "▀▀▀"],
        '+' => &["   ", "▄█▄", " ▀ "],
        '=' => &["   ", "▄▄▄", "▀▀▀"],
        '/' => &["  ▄", " ▀ ", "▀  "],
        '\\' => &["▄  ", " ▀ ", "  ▀"],
        '(' => &["▄█", "█ ", "▀▄"],
        ')' => &["█▄", " █", "▄▀"],
        '!' => &["█", "█", "▀"],
        '?' => &["▀▀█", " ▄▀", " ▀ "],
        '$' => &["▄█▀", "▀█▄", " ▄▀"],
        '&' => &["█▄ ", "█▄▀", "▀▄▀"],
        '*' => &["▄ ▄", "▀█▀", "▀ ▀"],
        '#' => &["▄█▄█▄", "▀█▀█▀", " ▀ ▀ "],
        '%' => &["█ ▄", " ▀ ", "▀ █"],
        '\'' => &["█", " ", " "],
        '"' => &["█ █", "   ", "   "],
        ' ' => &["  ", "  ", "  "],
        _ => &["   ", "   ", "   "],
    }
}

fn thin_glyph(ch: char) -> &'static [&'static str; 3] {
    match ch.to_ascii_uppercase() {
        'A' => &["┌─┐", "├─┤", "╵ ╵"],
        'B' => &["┌─┐", "├─┤", "└─┘"],
        'C' => &["┌──", "│  ", "└──"],
        'D' => &["┌─╮", "│ │", "└─╯"],
        'E' => &["┌──", "├─ ", "└──"],
        'F' => &["┌──", "├─ ", "╵  "],
        'G' => &["┌──", "│ ┐", "└─┘"],
        'H' => &["╷ ╷", "├─┤", "╵ ╵"],
        'I' => &["─┬─", " │ ", "─┴─"],
        'J' => &["──┐", "  │", "└─┘"],
        'K' => &["╷  ", "│╱ ", "╵╲ "],
        'L' => &["╷  ", "│  ", "└──"],
        'M' => &["┌┬┐", "│││", "┴ ┴"],
        'N' => &["╷ ╷", "│╲│", "╵ ╵"],
        'O' => &["┌─┐", "│ │", "└─┘"],
        'P' => &["┌─┐", "├─┘", "╵  "],
        'Q' => &["┌─┐", "│ │", "└─╲"],
        'R' => &["┌─┐", "├─┘", "╵ ╲"],
        'S' => &["┌──", "└─┐", "──┘"],
        'T' => &["─┬─", " │ ", " ╵ "],
        'U' => &["╷ ╷", "│ │", "└─┘"],
        'V' => &["    ", "\\  /", " \\/ "],
        'W' => &["╷ ╷", "│││", "└┴┘"],
        'X' => &["╷ ╷", " ╳ ", "╵ ╵"],
        'Y' => &["╷ ╷", "└┬┘", " ╵ "],
        'Z' => &["──┐", " ╱ ", "└──"],
        '0' => &["┌─┐", "│╱│", "└─┘"],
        '1' => &[" ┐ ", " │ ", "─┴─"],
        '2' => &["┌─┐", "┌─┘", "└──"],
        '3' => &["┌─┐", " ─┤", "└─┘"],
        '4' => &["╷ ╷", "└─┤", "  ╵"],
        '5' => &["┌──", "└─┐", "──┘"],
        '6' => &["┌──", "├─┐", "└─┘"],
        '7' => &["──┐", "  │", "  ╵"],
        '8' => &["┌─┐", "├─┤", "└─┘"],
        '9' => &["┌─┐", "└─┤", "──┘"],
        ':' => &["  ", "· ", "· "],
        '.' => &[" ", " ", "·"],
        ',' => &[" ", " ", "┐"],
        '-' => &["   ", "───", "   "],
        '_' => &["   ", "   ", "───"],
        '+' => &[" ╷ ", "─┼─", " ╵ "],
        '=' => &["   ", "═══", "   "],
        '/' => &["  ╱", " ╱ ", "╱  "],
        '\\' => &["╲  ", " ╲ ", "  ╲"],
        '(' => &["┌ ", "│ ", "└ "],
        ')' => &[" ┐", " │", " ┘"],
        '!' => &["╷", "│", "·"],
        '?' => &["┌─┐", " ┌┘", " · "],
        '$' => &["┌─┐", "└─┐", "└─┘"],
        '&' => &["┌─┐", "├─┤", "└─┘"],
        '*' => &["╷ ╷", "╲┼╱", "╱ ╲"],
        '#' => &["─┼─┼─", "─┼─┼─", " ╵ ╵ "],
        '%' => &["· ╱", " ╱ ", "╱ ·"],
        '\'' => &["╷", " ", " "],
        '"' => &["╷ ╷", "   ", "   "],
        ' ' => &["  ", "  ", "  "],
        _ => &["   ", "   ", "   "],
    }
}

/// 3-row Unicode 16.0 Legacy Computing Large Type Pieces (`U+1CE1A..U+1CE50`),
/// styled after 1970s HP terminal large-character displays. Falls back to
/// `thin_glyph` for punctuation outside the Large Type set.
fn retro_glyph(ch: char) -> &'static [&'static str; 3] {
    match ch.to_ascii_uppercase() {
        'A' => &["𜸚𜸟𜸤", "𜸨𜸟𜸶", "𜸼 𜸼"],
        'B' => &["𜸛𜸟𜸤", "𜸨𜸟𜸷", "𜸽𜸟𜹃"],
        'C' => &["𜸚𜸟𜸥", "𜸩  ", "𜸾𜸟𜸥"],
        'D' => &["𜸛𜸟𜸤", "𜸩 𜸩", "𜸽𜸟𜹃"],
        'E' => &["𜸛𜸟𜸥", "𜸨𜸟 ", "𜸽𜸟𜸥"],
        'F' => &["𜸛𜸟𜸥", "𜸨𜸟 ", "𜸼  "],
        'G' => &["𜸚𜸟𜸥", "𜸩 𜸧", "𜸾𜸟𜹃"],
        'H' => &["𜸜 𜸜", "𜸨𜸟𜸶", "𜸼 𜸼"],
        'I' => &["𜸞𜸠𜸥", " 𜸩 ", "𜸞𜹀𜸥"],
        'J' => &["  𜸜", "  𜸩", "𜸾𜸟𜹃"],
        'K' => &["𜸜 𜸜", "𜸨𜸯𜸸", "𜸼 𜸼"],
        'L' => &["𜸜  ", "𜸩  ", "𜸽𜸟𜸥"],
        'M' => &["𜸝𜸡𜸦", "𜸩 𜸩", "𜸼 𜸼"],
        'N' => &["𜸝𜸢𜸜", "𜸩𜸫𜸹", "𜸼 𜸼"],
        'O' => &["𜸚𜸟𜸤", "𜸩 𜸩", "𜸾𜸟𜹃"],
        'P' => &["𜸛𜸟𜸤", "𜸨𜸟𜹃", "𜸼  "],
        'Q' => &["𜸚𜸟𜸤", "𜸩 𜸩", "𜸾𜸟𜹅"],
        'R' => &["𜸛𜸟𜸤", "𜸨𜸟𜸷", "𜸼 𜸼"],
        'S' => &["𜸚𜸟𜸥", "𜸾𜸟𜸤", "𜸞𜸟𜹃"],
        'T' => &["𜸞𜸠𜸥", " 𜸩 ", " 𜸼 "],
        'U' => &["𜸜 𜸜", "𜸩 𜸩", "𜸾𜸟𜹃"],
        'V' => &["𜸜 𜸜", "𜸩 𜸩", "𜸫𜹁𜸻"],
        'W' => &["𜸜 𜸜", "𜸩 𜸩", "𜸿𜹂𜹆"],
        'X' => &["𜸜 𜸜", "𜸪𜸲𜸸", "𜸼 𜸼"],
        'Y' => &["𜸜 𜸜", "𜸫𜸳𜸻", " 𜸼 "],
        'Z' => &["𜸞𜸟𜸧", "𜸬𜸴𜸻", "𜸽𜸟𜸥"],
        '0' => &["𜸚𜸟𜸤", "𜸩 𜸩", "𜸾𜸟𜹃"],
        '1' => &["𜸞𜸧 ", " 𜸩 ", "𜸞𜹀𜸥"],
        '2' => &["𜸚𜸟𜸤", "𜸚𜸟𜹃", "𜸽𜸟𜸥"],
        '3' => &["𜸞𜸟𜸤", " 𜸟𜸷", "𜸞𜸟𜹃"],
        '4' => &["𜸜 𜸜", "𜸽𜸟𜸶", "  𜸼"],
        '5' => &["𜸛𜸟𜸥", "𜸽𜸟𜸤", "𜸞𜸟𜹃"],
        '6' => &["𜸚𜸟𜸥", "𜸨𜸟𜸤", "𜸾𜸟𜹃"],
        '7' => &["𜸞𜸟𜸧", " 𜸵𜸻", " 𜸼 "],
        '8' => &["𜸚𜸟𜸤", "𜸮𜸟𜸷", "𜸾𜸟𜹃"],
        '9' => &["𜸚𜸟𜸤", "𜸾𜸟𜸶", "𜸞𜸟𜹃"],
        ':' => &["  ", "▄ ", "▀ "],
        '-' => &["   ", "𜸟𜸟𜸟", "   "],
        ' ' => &["  ", "  ", "  "],
        other => thin_glyph(other),
    }
}

fn half_char(top: bool, bot: bool) -> char {
    match (top, bot) {
        (false, false) => ' ',
        (true, false) => '▀',
        (false, true) => '▄',
        (true, true) => '█',
    }
}

fn quad_char(tl: bool, tr: bool, bl: bool, br: bool) -> char {
    match (tl, tr, bl, br) {
        (false, false, false, false) => ' ',
        (true, false, false, false) => '▘',
        (false, true, false, false) => '▝',
        (true, true, false, false) => '▀',
        (false, false, true, false) => '▖',
        (true, false, true, false) => '▌',
        (false, true, true, false) => '▞',
        (true, true, true, false) => '▛',
        (false, false, false, true) => '▗',
        (true, false, false, true) => '▚',
        (false, true, false, true) => '▐',
        (true, true, false, true) => '▜',
        (false, false, true, true) => '▄',
        (true, false, true, true) => '▙',
        (false, true, true, true) => '▟',
        (true, true, true, true) => '█',
    }
}

const BLANK_COLON: [&str; 8] = ["..", "..", "..", "..", "..", "..", "..", ".."];

fn render_half_from_fn(
    text: &str,
    lookup: fn(char) -> &'static [&'static str; 8],
    hide_colons: bool,
) -> Vec<String> {
    let mut rows = vec![String::new(); 4];
    let chars: Vec<char> = text.chars().collect();
    for (idx, ch) in chars.iter().enumerate() {
        let g = if hide_colons && *ch == ':' {
            &BLANK_COLON
        } else {
            lookup(ch.to_ascii_uppercase())
        };
        let w = g[0].len();
        for (r, row_buf) in rows.iter_mut().enumerate() {
            let top_bytes = g[2 * r].as_bytes();
            let bot_bytes = g[2 * r + 1].as_bytes();
            for x in 0..w {
                let top = top_bytes.get(x).copied() == Some(b'#');
                let bot = bot_bytes.get(x).copied() == Some(b'#');
                row_buf.push(half_char(top, bot));
            }
            if idx + 1 < chars.len() {
                row_buf.push(' ');
            }
        }
    }
    rows
}

fn render_quad_from_fn(
    text: &str,
    lookup: fn(char) -> &'static [&'static str; 8],
    hide_colons: bool,
) -> Vec<String> {
    let mut rows = vec![String::new(); 4];
    let chars: Vec<char> = text.chars().collect();
    for (idx, ch) in chars.iter().enumerate() {
        let g = if hide_colons && *ch == ':' {
            &BLANK_COLON
        } else {
            lookup(ch.to_ascii_uppercase())
        };
        let w = g[0].len();
        for (r, row_buf) in rows.iter_mut().enumerate() {
            let top_bytes = g[2 * r].as_bytes();
            let bot_bytes = g[2 * r + 1].as_bytes();
            let mut x = 0;
            while x < w {
                let tl = top_bytes.get(x).copied() == Some(b'#');
                let tr = top_bytes.get(x + 1).copied() == Some(b'#');
                let bl = bot_bytes.get(x).copied() == Some(b'#');
                let br = bot_bytes.get(x + 1).copied() == Some(b'#');
                row_buf.push(quad_char(tl, tr, bl, br));
                x += 2;
            }
            if idx + 1 < chars.len() {
                row_buf.push(' ');
            }
        }
    }
    rows
}

fn render_tall_from_fn(
    text: &str,
    lookup: fn(char) -> &'static [&'static str; 8],
    hide_colons: bool,
) -> Vec<String> {
    let mut rows = vec![String::new(); 7];
    let chars: Vec<char> = text.chars().collect();
    for (idx, ch) in chars.iter().enumerate() {
        let g = if hide_colons && *ch == ':' {
            &BLANK_COLON
        } else {
            lookup(ch.to_ascii_uppercase())
        };
        for (r, row_buf) in rows.iter_mut().enumerate() {
            for &b in g[r].as_bytes() {
                row_buf.push(if b == b'#' { '█' } else { ' ' });
            }
            if idx + 1 < chars.len() {
                row_buf.push(' ');
            }
        }
    }
    rows
}

fn render_4row_from_fn(
    text: &str,
    lookup: fn(char) -> Option<&'static [&'static str; 4]>,
    hide_colons: bool,
) -> Vec<String> {
    let mut rows = vec![String::new(); 4];
    let chars: Vec<char> = text.chars().collect();
    for (idx, ch) in chars.iter().enumerate() {
        if hide_colons && *ch == ':' {
            for row_buf in &mut rows {
                row_buf.push_str("  ");
            }
        } else if let Some(g) = lookup(ch.to_ascii_uppercase()) {
            for (r, row_buf) in rows.iter_mut().enumerate() {
                row_buf.push_str(g[r]);
            }
        } else {
            let g = block_bitmap(ch.to_ascii_uppercase());
            let w = g[0].len();
            for (r, row_buf) in rows.iter_mut().enumerate() {
                let top_bytes = g[2 * r].as_bytes();
                let bot_bytes = g[2 * r + 1].as_bytes();
                for x in 0..w {
                    let top = top_bytes.get(x).copied() == Some(b'#');
                    let bot = bot_bytes.get(x).copied() == Some(b'#');
                    row_buf.push(half_char(top, bot));
                }
            }
        }
        if idx + 1 < chars.len() {
            for row_buf in &mut rows {
                row_buf.push(' ');
            }
        }
    }
    rows
}

/// Crisp thin 7-segment digital LED glyphs (4 rows × 6 cols, bare-TTY safe `▌▐▀▄ `)
/// with natural half-cell corner gaps and symmetrical upper/lower halves.
fn led_glyph(ch: char) -> Option<&'static [&'static str; 4]> {
    Some(match ch {
        '0' => &["▌▀▀▀▀▐", "▌    ▐", "▌    ▐", "▌▄▄▄▄▐"],
        '1' => &["     ▐", "     ▐", "     ▐", "     ▐"],
        '2' => &[" ▀▀▀▀▐", " ▄▄▄▄▐", "▌     ", "▌▄▄▄▄ "],
        '3' => &[" ▀▀▀▀▐", " ▄▄▄▄▐", "     ▐", " ▄▄▄▄▐"],
        '4' => &["▌    ▐", "▌▄▄▄▄▐", "     ▐", "     ▐"],
        '5' => &["▌▀▀▀▀ ", "▌▄▄▄▄ ", "     ▐", " ▄▄▄▄▐"],
        '6' => &["▌▀▀▀▀ ", "▌▄▄▄▄ ", "▌    ▐", "▌▄▄▄▄▐"],
        '7' => &[" ▀▀▀▀▐", "     ▐", "     ▐", "     ▐"],
        '8' => &["▌▀▀▀▀▐", "▌▄▄▄▄▐", "▌    ▐", "▌▄▄▄▄▐"],
        '9' => &["▌▀▀▀▀▐", "▌▄▄▄▄▐", "     ▐", " ▄▄▄▄▐"],
        'A' => &["▌▀▀▀▀▐", "▌▄▄▄▄▐", "▌    ▐", "▌    ▐"],
        'C' => &["▌▀▀▀▀ ", "▌     ", "▌     ", "▌▄▄▄▄ "],
        'E' => &["▌▀▀▀▀ ", "▌▄▄▄▄ ", "▌     ", "▌▄▄▄▄ "],
        'F' => &["▌▀▀▀▀ ", "▌▄▄▄▄ ", "▌     ", "▌     "],
        'H' => &["▌    ▐", "▌▄▄▄▄▐", "▌    ▐", "▌    ▐"],
        'L' => &["▌     ", "▌     ", "▌     ", "▌▄▄▄▄ "],
        'M' => &["▌▄  ▄▐", "▌ ▀▀ ▐", "▌    ▐", "▌    ▐"],
        'O' => &["▌▀▀▀▀▐", "▌    ▐", "▌    ▐", "▌▄▄▄▄▐"],
        'P' => &["▌▀▀▀▀▐", "▌▄▄▄▄▐", "▌     ", "▌     "],
        'S' => &["▌▀▀▀▀ ", "▌▄▄▄▄ ", "     ▐", " ▄▄▄▄▐"],
        'U' => &["▌    ▐", "▌    ▐", "▌    ▐", "▌▄▄▄▄▐"],
        ':' => &["  ", "▀▀", "▄▄", "  "],
        '.' => &["  ", "  ", "  ", "▄▄"],
        '-' => &["    ", "▄▄▄▄", "    ", "    "],
        ' ' => &["    ", "    ", "    ", "    "],
        _ => return None,
    })
}

/// Chunky gapped 7-segment digital LED glyphs (4 rows × 6 cols, bare-TTY safe `█▀▄ `)
/// with solid full-cell vertical bars and explicit 1-column gaps between segments.
fn led_bold_glyph(ch: char) -> Option<&'static [&'static str; 4]> {
    Some(match ch {
        '0' => &["█ ▀▀ █", "█    █", "█    █", "█ ▄▄ █"],
        '1' => &["     █", "     █", "     █", "     █"],
        '2' => &["  ▀▀ █", "  ▄▄ █", "█     ", "█ ▄▄  "],
        '3' => &["  ▀▀ █", "  ▄▄ █", "     █", "  ▄▄ █"],
        '4' => &["█    █", "█ ▄▄ █", "     █", "     █"],
        '5' => &["█ ▀▀  ", "█ ▄▄  ", "     █", "  ▄▄ █"],
        '6' => &["█ ▀▀  ", "█ ▄▄  ", "█    █", "█ ▄▄ █"],
        '7' => &["  ▀▀ █", "     █", "     █", "     █"],
        '8' => &["█ ▀▀ █", "█ ▄▄ █", "█    █", "█ ▄▄ █"],
        '9' => &["█ ▀▀ █", "█ ▄▄ █", "     █", "  ▄▄ █"],
        'A' => &["█ ▀▀ █", "█ ▄▄ █", "█    █", "█    █"],
        'C' => &["█ ▀▀  ", "█     ", "█     ", "█ ▄▄  "],
        'E' => &["█ ▀▀  ", "█ ▄▄  ", "█     ", "█ ▄▄  "],
        'F' => &["█ ▀▀  ", "█ ▄▄  ", "█     ", "█     "],
        'H' => &["█    █", "█ ▄▄ █", "█    █", "█    █"],
        'L' => &["█     ", "█     ", "█     ", "█ ▄▄  "],
        'M' => &["█▄  ▄█", "█ ▀▀ █", "█    █", "█    █"],
        'O' => &["█ ▀▀ █", "█    █", "█    █", "█ ▄▄ █"],
        'P' => &["█ ▀▀ █", "█ ▄▄ █", "█     ", "█     "],
        'S' => &["█ ▀▀  ", "█ ▄▄  ", "     █", "  ▄▄ █"],
        'U' => &["█    █", "█    █", "█    █", "█ ▄▄ █"],
        ':' => &["  ", "▀▀", "▄▄", "  "],
        '.' => &["  ", "  ", "  ", "██"],
        '-' => &["    ", "▄▄▄▄", "    ", "    "],
        ' ' => &["    ", "    ", "    ", "    "],
        _ => return None,
    })
}

/// Full 6×8 retro bitmap font covering `A-Z`, `0-9`, and common punctuation.
fn block_bitmap(ch: char) -> &'static [&'static str; 8] {
    match ch {
        'A' => &[
            "..##..", ".####.", "##..##", "##..##", "######", "##..##", "##..##", "......",
        ],
        'B' => &[
            "#####.", "##..##", "##..##", "#####.", "##..##", "##..##", "#####.", "......",
        ],
        'C' => &[
            ".####.", "##..##", "##....", "##....", "##....", "##..##", ".####.", "......",
        ],
        'D' => &[
            "####..", "##.##.", "##..##", "##..##", "##..##", "##.##.", "####..", "......",
        ],
        'E' => &[
            "######", "##....", "##....", "#####.", "##....", "##....", "######", "......",
        ],
        'F' => &[
            "######", "##....", "##....", "#####.", "##....", "##....", "##....", "......",
        ],
        'G' => &[
            ".####.", "##..##", "##....", "##.###", "##..##", "##..##", ".#####", "......",
        ],
        'H' => &[
            "##..##", "##..##", "##..##", "######", "##..##", "##..##", "##..##", "......",
        ],
        'I' => &[
            ".####.", "..##..", "..##..", "..##..", "..##..", "..##..", ".####.", "......",
        ],
        'J' => &[
            "..####", "....##", "....##", "....##", "##..##", "##..##", ".####.", "......",
        ],
        'K' => &[
            "##..##", "##.##.", "####..", "###...", "####..", "##.##.", "##..##", "......",
        ],
        'L' => &[
            "##....", "##....", "##....", "##....", "##....", "##....", "######", "......",
        ],
        'M' => &[
            "##..##", "######", "######", "##..##", "##..##", "##..##", "##..##", "......",
        ],
        'N' => &[
            "##..##", "###.##", "######", "######", "##.###", "##..##", "##..##", "......",
        ],
        'O' => &[
            ".####.", "##..##", "##..##", "##..##", "##..##", "##..##", ".####.", "......",
        ],
        'P' => &[
            "#####.", "##..##", "##..##", "#####.", "##....", "##....", "##....", "......",
        ],
        'Q' => &[
            ".####.", "##..##", "##..##", "##..##", "##.###", "##..##", ".###.#", "......",
        ],
        'R' => &[
            "#####.", "##..##", "##..##", "#####.", "##.##.", "##..##", "##..##", "......",
        ],
        'S' => &[
            ".####.", "##..##", "##....", ".####.", "....##", "##..##", ".####.", "......",
        ],
        'T' => &[
            "######", "..##..", "..##..", "..##..", "..##..", "..##..", "..##..", "......",
        ],
        'U' => &[
            "##..##", "##..##", "##..##", "##..##", "##..##", "##..##", ".####.", "......",
        ],
        'V' => &[
            "##..##", "##..##", "##..##", "##..##", ".####.", ".####.", "..##..", "......",
        ],
        'W' => &[
            "##..##", "##..##", "##..##", "##..##", "######", "######", "##..##", "......",
        ],
        'X' => &[
            "##..##", "##..##", ".####.", "..##..", ".####.", "##..##", "##..##", "......",
        ],
        'Y' => &[
            "##..##", "##..##", ".####.", "..##..", "..##..", "..##..", "..##..", "......",
        ],
        'Z' => &[
            "######", "....##", "...##.", "..##..", ".##...", "##....", "######", "......",
        ],
        '0' => &[
            ".####.", "##..##", "##.###", "######", "###.##", "##..##", ".####.", "......",
        ],
        '1' => &[
            "..##..", ".###..", "..##..", "..##..", "..##..", "..##..", ".####.", "......",
        ],
        '2' => &[
            ".####.", "##..##", "....##", "..###.", ".##...", "##....", "######", "......",
        ],
        '3' => &[
            ".####.", "##..##", "....##", "..###.", "....##", "##..##", ".####.", "......",
        ],
        '4' => &[
            "...##.", "..###.", ".####.", "##.##.", "######", "...##.", "...##.", "......",
        ],
        '5' => &[
            "######", "##....", "#####.", "....##", "....##", "##..##", ".####.", "......",
        ],
        '6' => &[
            ".####.", "##....", "#####.", "##..##", "##..##", "##..##", ".####.", "......",
        ],
        '7' => &[
            "######", "....##", "...##.", "..##..", ".##...", ".##...", ".##...", "......",
        ],
        '8' => &[
            ".####.", "##..##", "##..##", ".####.", "##..##", "##..##", ".####.", "......",
        ],
        '9' => &[
            ".####.", "##..##", "##..##", ".#####", "....##", "##..##", ".####.", "......",
        ],
        ':' => &["..", "..", "##", "..", "..", "##", "..", ".."],
        '.' => &["..", "..", "..", "..", "..", "##", "##", ".."],
        ',' => &["..", "..", "..", "..", "..", "##", "##", "#."],
        '-' => &[
            "....", "....", "....", "####", "....", "....", "....", "....",
        ],
        '+' => &[
            "......", "..##..", "..##..", "######", "..##..", "..##..", "......", "......",
        ],
        '/' => &[
            "....##", "...##.", "...##.", "..##..", ".##...", ".##...", "##....", "......",
        ],
        '!' => &["##", "##", "##", "##", "##", "..", "##", ".."],
        '?' => &[
            ".####.", "##..##", "....##", "..###.", "..##..", "......", "..##..", "......",
        ],
        '%' => &[
            "##..##", "##.##.", "...##.", "..##..", ".##...", ".##.##", "##..##", "......",
        ],
        '(' => &[
            "..##", ".##.", "##..", "##..", "##..", ".##.", "..##", "....",
        ],
        ')' => &[
            "##..", ".##.", "..##", "..##", "..##", ".##.", "##..", "....",
        ],
        '\'' => &["##", "##", "..", "..", "..", "..", "..", ".."],
        '_' => &[
            "......", "......", "......", "......", "......", "......", "######", "......",
        ],
        ' ' => &[
            "....", "....", "....", "....", "....", "....", "....", "....",
        ],
        _ => &[
            "....", "....", "....", "....", "....", "....", "....", "....",
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_big_font_styles_and_heights() {
        for (name, expected, h) in [
            ("mini", BigFontStyle::Mini, 3),
            ("small", BigFontStyle::Mini, 3),
            ("thin", BigFontStyle::Thin, 3),
            ("line", BigFontStyle::Thin, 3),
            ("led", BigFontStyle::Led, 4),
            ("led-bold", BigFontStyle::LedBold, 4),
            ("block", BigFontStyle::Block, 4),
            ("half", BigFontStyle::Block, 4),
            ("compact", BigFontStyle::Compact, 4),
            ("quad", BigFontStyle::Compact, 4),
            ("tall", BigFontStyle::Tall, 7),
            ("banner", BigFontStyle::Tall, 7),
        ] {
            let parsed = BigFontStyle::parse(name).expect("valid font name");
            assert_eq!(parsed, expected);
            let lines = render_big_text("12:34", parsed);
            assert_eq!(lines.len(), h);
            assert!(lines.iter().any(|l| !l.trim().is_empty()));
        }
    }

    #[test]
    fn test_big_font_responsive_fallback() {
        // Wide enough for full LED
        let wide = render_big_text_fit("21:05:43", BigFontStyle::Led, 80, 4);
        assert_eq!(wide.len(), 4);
        assert!(wide[0].chars().count() <= 80);

        // Narrower (35 cols): auto-falls back to Compact (quadrant blocks)
        let mid = render_big_text_fit("21:05:43", BigFontStyle::Led, 35, 4);
        assert_eq!(mid.len(), 4);
        assert!(mid[0].chars().count() <= 35);

        // 3 rows tall: steps down to 3-row Mini
        let three_row = render_big_text_fit("21:05:43", BigFontStyle::Led, 80, 3);
        assert_eq!(three_row.len(), 3);

        // Ultra-narrow (12 cols) or short (2 rows): plain 1-line fallback
        let tiny = render_big_text_fit("21:05:43", BigFontStyle::Led, 12, 4);
        assert_eq!(tiny, vec!["21:05:43".to_string()]);
        let short = render_big_text_fit("21:05:43", BigFontStyle::Led, 80, 2);
        assert_eq!(short, vec!["21:05:43".to_string()]);
    }

    #[test]
    fn test_resolve_banner_text_locale_tokens() {
        // Known locale key resolves to non-empty localized string
        let resolved = resolve_banner_text("{locale.calculator.title}");
        assert!(!resolved.contains("{locale."));
        assert!(!resolved.is_empty());

        // Plain text passes through unchanged
        assert_eq!(resolve_banner_text("BASHMENU"), "BASHMENU");
    }

    #[test]
    fn test_blink_colon_preserves_exact_width_across_all_fonts() {
        for style in [
            BigFontStyle::Mini,
            BigFontStyle::Thin,
            BigFontStyle::Led,
            BigFontStyle::LedBold,
            BigFontStyle::Block,
            BigFontStyle::Compact,
            BigFontStyle::Tall,
        ] {
            let on = render_big_text_with_options("22:09:29", style, false);
            let off = render_big_text_with_options("22:09:29", style, true);
            assert_eq!(on.len(), off.len());
            for (a, b) in on.iter().zip(off.iter()) {
                assert_eq!(
                    a.chars().count(),
                    b.chars().count(),
                    "blink width mismatch for {:?}",
                    style
                );
            }
        }
    }

    #[test]
    fn test_led_and_led_bold_uniform_widths_and_distinct_in_clock_modal() {
        // Every 7-segment glyph must have uniform column width across all 4 rows.
        for ch in "0123456789ACEFHLMOPSU :.-".chars() {
            for style in [BigFontStyle::Led, BigFontStyle::LedBold] {
                let s = ch.to_string();
                let rows = render_big_text(&s, style);
                assert_eq!(rows.len(), 4);
                let w0 = rows[0].chars().count();
                for (r, line) in rows.iter().enumerate() {
                    assert_eq!(
                        line.chars().count(),
                        w0,
                        "{:?} char {:?} row {} width mismatch",
                        style,
                        ch,
                        r
                    );
                }
            }
        }

        // Inside the default 74x23 ClockModal (68 inner cols, 7 digit rows),
        // all 9 built-in styles must render natively with 9 distinct outputs for "12:34:56 PM".
        let _lock = crate::unicode_font::UNICODE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        struct ResetGuard;
        impl Drop for ResetGuard {
            fn drop(&mut self) {
                crate::unicode_font::set_unicode_fonts_override(None);
            }
        }
        let _guard = ResetGuard;
        crate::unicode_font::set_unicode_fonts_override(Some(true));

        // Verify Retro Large Type Pieces have uniform widths across all 3 rows for A-Z and 0-9.
        for ch in "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789:- ".chars() {
            let rows = render_big_text(&ch.to_string(), BigFontStyle::Retro);
            assert_eq!(rows.len(), 3);
            let w0 = rows[0].chars().count();
            for (r, line) in rows.iter().enumerate() {
                assert_eq!(
                    line.chars().count(),
                    w0,
                    "Retro char {:?} row {} width mismatch",
                    ch,
                    r
                );
            }
        }

        let styles = [
            BigFontStyle::System,
            BigFontStyle::Mini,
            BigFontStyle::Thin,
            BigFontStyle::Retro,
            BigFontStyle::Led,
            BigFontStyle::LedBold,
            BigFontStyle::Block,
            BigFontStyle::Compact,
            BigFontStyle::Tall,
        ];
        let mut seen: Vec<(BigFontStyle, Vec<String>)> = Vec::new();
        for style in styles {
            let rendered = render_big_text_fit("12:34:56 PM", style, 68, 7);
            assert_eq!(
                rendered.len(),
                style.row_height(),
                "{:?} should render at native height in 68x7 clock display",
                style
            );
            for (prev_style, prev_lines) in &seen {
                assert_ne!(
                    &rendered, prev_lines,
                    "{:?} collapsed to the same output as {:?}",
                    style, prev_style
                );
            }
            seen.push((style, rendered));
        }
    }

    #[test]
    fn test_unicode_clock_fonts_cycle_blink_and_fallback() {
        let _lock = crate::unicode_font::UNICODE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        struct ResetGuard;
        impl Drop for ResetGuard {
            fn drop(&mut self) {
                crate::unicode_font::set_unicode_fonts_override(None);
            }
        }
        let _guard = ResetGuard;
        crate::unicode_font::set_unicode_fonts_override(Some(true));

        // CLOCK_CYCLE has 20 styles and next()/prev() form a clean closed ring.
        assert_eq!(BigFontStyle::CLOCK_CYCLE.len(), 20);
        let mut cur = BigFontStyle::CLOCK_CYCLE[0];
        for &expected in BigFontStyle::CLOCK_CYCLE {
            assert_eq!(cur, expected);
            assert_eq!(cur.next().prev(), cur);
            assert_eq!(BigFontStyle::parse(cur.name()), Some(cur));
            cur = cur.next();
        }
        assert_eq!(cur, BigFontStyle::CLOCK_CYCLE[0]);

        // Aliases & non-cycle Unicode fonts still parse (for banners/widgets).
        assert_eq!(BigFontStyle::parse("large-type"), Some(BigFontStyle::Retro));
        assert_eq!(
            BigFontStyle::parse("hollow"),
            Some(BigFontStyle::Unicode(UnicodeFont::Outlined))
        );
        assert_eq!(
            BigFontStyle::parse("lcd"),
            Some(BigFontStyle::Unicode(UnicodeFont::Segmented))
        );
        assert_eq!(
            BigFontStyle::parse("bubble-dark"),
            Some(BigFontStyle::Unicode(UnicodeFont::CircledDark))
        );
        assert_eq!(
            BigFontStyle::parse("fraktur"),
            Some(BigFontStyle::Unicode(UnicodeFont::Fraktur))
        );

        // Jitter-free colon blink preserves exact display width across all 11 Unicode clock fonts.
        for &style in &BigFontStyle::CLOCK_CYCLE[9..] {
            let on = render_big_text_with_options("12:34:56 PM", style, false);
            let off = render_big_text_with_options("12:34:56 PM", style, true);
            assert_eq!(on.len(), 1);
            assert_eq!(off.len(), 1);
            assert_eq!(
                UnicodeWidthStr::width(on[0].as_str()),
                UnicodeWidthStr::width(off[0].as_str()),
                "blink display-width mismatch for {:?}",
                style
            );
            assert_ne!(on[0], "12:34:56 PM", "{:?} should transform digits", style);
        }

        // Sup/sub clocks use inline-sized 1-cell dot separators (`˙` / `.`) that blink to spaces.
        assert_eq!(
            render_big_text_with_options(
                "12:34:56",
                BigFontStyle::Unicode(UnicodeFont::Superscript),
                false
            ),
            vec!["¹²\u{02D9}³⁴\u{02D9}⁵⁶".to_string()]
        );
        assert_eq!(
            render_big_text_with_options(
                "12:34:56",
                BigFontStyle::Unicode(UnicodeFont::Superscript),
                true
            ),
            vec!["¹² ³⁴ ⁵⁶".to_string()]
        );
        assert_eq!(
            render_big_text_with_options(
                "12:34:56",
                BigFontStyle::Unicode(UnicodeFont::Subscript),
                false
            ),
            vec!["₁₂.₃₄.₅₆".to_string()]
        );
        assert_eq!(
            render_big_text_with_options(
                "12:34:56",
                BigFontStyle::Unicode(UnicodeFont::Subscript),
                true
            ),
            vec!["₁₂ ₃₄ ₅₆".to_string()]
        );

        // `sup` clock dates drop commas so baseline `,` never hangs beneath raised text;
        // other Unicode fonts keep commas intact, and `parse_clock_date_font` accepts plain + all 27.
        assert_eq!(
            format_clock_date_with_unicode_font(
                "Thursday, December 31, 2026",
                UnicodeFont::Superscript
            ),
            UnicodeFont::Superscript.transform("Thursday  December 31  2026")
        );
        assert!(!format_clock_date_with_unicode_font(
            "Thursday, December 31, 2026",
            UnicodeFont::Superscript
        )
        .contains(','));
        assert!(format_clock_date_with_unicode_font(
            "Thursday, December 31, 2026",
            UnicodeFont::SmallCaps
        )
        .contains(','));
        assert_eq!(parse_clock_date_font("plain"), Some(None));
        assert_eq!(parse_clock_date_font("system"), Some(None));
        assert_eq!(
            parse_clock_date_font("smallcaps"),
            Some(Some(UnicodeFont::SmallCaps))
        );
        assert_eq!(
            parse_clock_date_font("outlined"),
            Some(Some(UnicodeFont::Outlined))
        );
        assert_eq!(parse_clock_date_font("not-a-font"), None);

        // Retro open-bottom stems use baseline-aligned `U+1CE3C` (never full-height `U+1CE29`).
        for ch in "AFHKMNPRTY47".chars() {
            let rows = render_big_text(&ch.to_string(), BigFontStyle::Retro);
            assert!(
                !rows[2].contains('\u{1CE29}'),
                "Retro char {:?} bottom row must not use full-height U+1CE29",
                ch
            );
            assert!(
                rows[2].contains('\u{1CE3C}'),
                "Retro char {:?} bottom row should use shortened stem U+1CE3C",
                ch
            );
        }

        // Bare-TTY degrade when unicode_fonts_enabled() is false.
        crate::unicode_font::set_unicode_fonts_override(Some(false));
        assert_eq!(
            render_big_text("12:34", BigFontStyle::Unicode(UnicodeFont::DoubleStruck)),
            vec!["12:34".to_string()]
        );
        assert_eq!(
            render_big_text("12:34", BigFontStyle::Retro),
            render_big_text("12:34", BigFontStyle::Thin)
        );
    }
}

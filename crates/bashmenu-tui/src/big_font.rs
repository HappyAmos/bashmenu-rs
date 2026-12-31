//! Built-in zero-dependency ANSI/Unicode block-character enlarged font renderer.
//!
//! Powers `<object type="clock" />`, `<object type="banner" />`, and the
//! built-in `{clock}` modal (`Clock` / `Stopwatch` / `Timer`).
//!
//! Eight named styles are supported:
//! - **`system`** (alias `plain`, `normal`, `tiny`, `1row`) — 1 row tall, plain terminal text
//! - **`mini`** (alias `small`, `3row`) — 3 rows tall, compact half-block (`█▀▄ `, bare-TTY safe)
//! - **`thin`** (alias `line`, `wire`) — 3 rows tall, cap-aligned box-drawing line-art
//! - **`led`** — 4 rows tall, crisp thin 7-segment digital LED (`▌▐▀▄ `, bare-TTY safe)
//! - **`led-bold`** — 4 rows tall, chunky gapped 7-segment digital LED (`█▀▄ `, bare-TTY safe)
//! - **`block`** (alias `half`) — 4 rows tall, bold retro half-block (`█▀▄ `, bare-TTY safe)
//! - **`compact`** (alias `quad`) — 4 rows tall, half-width 2×2 quadrant blocks (`█▀▄▌▐▛▜▙▟▘▝▖▗▚▞`)
//! - **`tall`** (alias `banner`) — 7 rows tall, solid full-block banner (`█`)

/// Named big-font rendering styles for HTML `<object>` widgets and `{clock}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BigFontStyle {
    /// Plain single-row terminal text (1 row tall).
    System,
    /// Compact 3-row half-block font (bare-TTY safe).
    Mini,
    /// Cap-aligned 3-row box-drawing line-art font.
    Thin,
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
}

impl BigFontStyle {
    /// Parses a named font style (case-insensitive, with friendly aliases).
    pub fn parse(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "system" | "plain" | "normal" | "tiny" | "1row" => Some(Self::System),
            "mini" | "small" | "3row" | "half-mini" => Some(Self::Mini),
            "thin" | "line" | "wire" => Some(Self::Thin),
            "led" | "7seg" | "digital" => Some(Self::Led),
            "led-bold" | "led_bold" | "ledbold" => Some(Self::LedBold),
            "block" | "half" | "half-block" => Some(Self::Block),
            "compact" | "quad" | "quadrant" => Some(Self::Compact),
            "tall" | "banner" | "big" => Some(Self::Tall),
            _ => None,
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
            Self::Led => "led",
            Self::LedBold => "led-bold",
            Self::Block => "block",
            Self::Compact => "compact",
            Self::Tall => "tall",
        }
    }

    /// Cycles to the next font style (`System -> Mini -> Thin -> Led -> LedBold -> Block -> Compact -> Tall -> System`).
    pub const fn next(self) -> Self {
        match self {
            Self::System => Self::Mini,
            Self::Mini => Self::Thin,
            Self::Thin => Self::Led,
            Self::Led => Self::LedBold,
            Self::LedBold => Self::Block,
            Self::Block => Self::Compact,
            Self::Compact => Self::Tall,
            Self::Tall => Self::System,
        }
    }

    /// Terminal row height required by this font style.
    pub const fn row_height(self) -> usize {
        match self {
            Self::System => 1,
            Self::Mini | Self::Thin => 3,
            Self::Tall => 7,
            Self::Led | Self::LedBold | Self::Block | Self::Compact => 4,
        }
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
        BigFontStyle::Mini => render_3row_from_fn(text, mini_glyph, hide_colons),
        BigFontStyle::Thin => render_3row_from_fn(text, thin_glyph, hide_colons),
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
    if preferred == BigFontStyle::System || max_h < 3 || max_w == 0 {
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
    let rendered_w = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
    if rendered_w <= max_w {
        return lines;
    }

    if max_h >= 4 && candidate != BigFontStyle::Compact {
        let compact = render_big_text_with_options(text, BigFontStyle::Compact, hide_colons);
        let compact_w = compact.iter().map(|l| l.chars().count()).max().unwrap_or(0);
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
        // all 8 styles must render natively with 8 distinct outputs for "12:34:56 PM".
        let styles = [
            BigFontStyle::System,
            BigFontStyle::Mini,
            BigFontStyle::Thin,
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
}

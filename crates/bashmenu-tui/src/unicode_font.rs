//! Pure-Rust Unicode font transformation engine for BBCode (`[font=...]`) and
//! HTML (`<font face="...">` / `font="..."`) markup.
//!
//! Remaps ASCII letters, digits, and selected punctuation into single-codepoint
//! Unicode blocks (Mathematical Alphanumeric Symbols, Fullwidth, Small Caps,
//! Superscript/Subscript, Circled, Squared, Parenthesized, Upside-Down,
//! Braille, Elder Futhark Runes, and Unicode 13.0–16.0 Legacy Computing
//! Outlined Latin and 7-Segment/LCD Digits).
//!
//! All styles use single codepoints per character (no combining marks) so they
//! render consistently in both GUI terminals and `/dev/fb0` framebuffer cells.
//! On bare Linux virtual consoles (`/dev/tty*`) without `/dev/fb0` active,
//! rendering automatically falls back to plain ASCII unless overridden.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

/// Runtime override state for Unicode font rendering:
/// `0` = auto-detect, `1` = force enabled, `2` = force disabled.
static UNICODE_FONTS_OVERRIDE: AtomicU8 = AtomicU8::new(0);

/// Serializes unit tests that mutate `UNICODE_FONTS_OVERRIDE`.
#[cfg(test)]
pub(crate) static UNICODE_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Tracks whether the `/dev/fb0` TrueType framebuffer renderer is currently active.
static FRAMEBUFFER_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Records whether `/dev/fb0` pixel rendering is active so auto-detection enables
/// Unicode font substitution on bare Linux consoles running with framebuffer TTF.
pub fn set_framebuffer_unicode_active(active: bool) {
    crate::spinner::init_tui_spinner_unicode_detector();
    FRAMEBUFFER_ACTIVE.store(active, Ordering::Relaxed);
}

/// Explicitly overrides Unicode font rendering (`Some(true)` forces enabled,
/// `Some(false)` forces plain ASCII fallback, `None` restores auto-detection).
pub fn set_unicode_fonts_override(enabled: Option<bool>) {
    crate::spinner::init_tui_spinner_unicode_detector();
    let val = match enabled {
        None => 0,
        Some(true) => 1,
        Some(false) => 2,
    };
    UNICODE_FONTS_OVERRIDE.store(val, Ordering::Relaxed);
}

/// Returns `true` when Unicode font substitution should be applied.
///
/// Auto-detection disables substitution only on bare Linux virtual consoles
/// (`TERM=linux`) when `/dev/fb0` pixel rendering is not active, preventing
/// missing-glyph tofu boxes on 256/512-glyph kernel console fonts.
pub fn unicode_fonts_enabled() -> bool {
    match UNICODE_FONTS_OVERRIDE.load(Ordering::Relaxed) {
        1 => true,
        2 => false,
        _ => {
            #[cfg(target_os = "linux")]
            {
                if crate::framebuffer::is_linux_console()
                    && !FRAMEBUFFER_ACTIVE.load(Ordering::Relaxed)
                {
                    return false;
                }
            }
            true
        }
    }
}

/// Supported single-row Unicode font styles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnicodeFont {
    /// Mathematical Bold (`𝐀𝐁𝐂 𝐚𝐛𝐜 𝟎𝟏𝟐`).
    SerifBold,
    /// Mathematical Italic (`𝐴𝐵𝐶 𝑎𝑏𝑐`).
    SerifItalic,
    /// Mathematical Bold Italic (`𝑨𝑩𝑪 𝒂𝒃𝒄`).
    SerifBoldItalic,
    /// Mathematical Sans-Serif (`𝖠𝖡𝖢 𝖺𝖻𝖼 𝟢𝟣𝟤`).
    Sans,
    /// Mathematical Sans-Serif Bold (`𝗔𝗕𝗖 𝗮𝗯𝗰 𝟬𝟭𝟮`).
    SansBold,
    /// Mathematical Sans-Serif Italic (`𝘈𝘉𝘊 𝘢𝘣𝘤`).
    SansItalic,
    /// Mathematical Sans-Serif Bold Italic (`𝘼𝘽𝘾 𝙖𝙗𝙘`).
    SansBoldItalic,
    /// Mathematical Script / Cursive (`𝒜ℬ𝒞 𝒶𝒷𝒸`).
    Script,
    /// Mathematical Bold Script (`𝓐𝓑𝓒 𝓪𝓫𝓬`).
    ScriptBold,
    /// Mathematical Fraktur / Gothic (`𝔄𝔅ℭ 𝔞𝔟𝔠`).
    Fraktur,
    /// Mathematical Bold Fraktur (`𝕬𝕭𝕮 𝖆𝖇𝖈`).
    FrakturBold,
    /// Mathematical Double-Struck / Blackboard (`𝔸𝔹ℂ 𝕒𝕓𝕔 𝟘𝟙𝟚`).
    DoubleStruck,
    /// Mathematical Monospace (`𝙰𝙱𝙲 𝚊𝚋𝚌 𝟶𝟷𝟸`).
    Mono,
    /// Fullwidth / Vaporwave (`ＡＢＣ ａｂｃ ０１２`).
    Wide,
    /// Small Capitals (`ᴀʙᴄᴅᴇꜰ`).
    SmallCaps,
    /// Superscript (`ᵃᵇᶜ ¹²³`).
    Superscript,
    /// Subscript (`ₐₑₒ ₁₂₃`).
    Subscript,
    /// Circled / Bubble (`ⒶⒷⒸ ⓐⓑⓒ ①②③`).
    Circled,
    /// Negative Circled (`🅐🅑🅒 ❶❷❸`).
    CircledDark,
    /// Squared (`🄰🄱🄲`).
    Squared,
    /// Negative Squared (`🅰🅱🅲`).
    SquaredDark,
    /// Parenthesized (`⒜⒝⒞ ⑴⑵⑶`).
    Paren,
    /// Upside-down flipped and reversed (`oןןǝH`).
    Flip,
    /// Grade-1 English Braille (`⠓⠑⠇⠇⠕`).
    Braille,
    /// Elder Futhark Runes (`ᚺᛖᛚᛚᛟ`).
    Runic,
    /// Legacy Computing Outlined / Hollow Latin (`𜳗𜳖𜳨𜳝 𜳱𜳲𜳳`, `U+1CCD6..U+1CCF9`).
    Outlined,
    /// Legacy Computing 7-Segment / LCD Digits (`🯱🯲:🯳🯴`, `U+1FBF0..U+1FBF9`).
    Segmented,
}

impl UnicodeFont {
    /// All 27 canonical font variants in display order.
    pub const ALL: &'static [UnicodeFont] = &[
        Self::SerifBold,
        Self::SerifItalic,
        Self::SerifBoldItalic,
        Self::Sans,
        Self::SansBold,
        Self::SansItalic,
        Self::SansBoldItalic,
        Self::Script,
        Self::ScriptBold,
        Self::Fraktur,
        Self::FrakturBold,
        Self::DoubleStruck,
        Self::Mono,
        Self::Wide,
        Self::SmallCaps,
        Self::Superscript,
        Self::Subscript,
        Self::Circled,
        Self::CircledDark,
        Self::Squared,
        Self::SquaredDark,
        Self::Paren,
        Self::Flip,
        Self::Braille,
        Self::Runic,
        Self::Outlined,
        Self::Segmented,
    ];

    /// Parses a Unicode font name (case-insensitive, accepts common aliases).
    pub fn parse(name: &str) -> Option<Self> {
        let norm = name
            .trim()
            .trim_matches('"')
            .trim_matches('\'')
            .to_ascii_lowercase()
            .replace('_', "-");
        match norm.as_str() {
            "serif-bold" | "serifbold" | "math-bold" => Some(Self::SerifBold),
            "serif-italic" | "serifitalic" | "math-italic" => Some(Self::SerifItalic),
            "serif-bold-italic" | "serifbolditalic" | "bold-italic" | "bolditalic" => {
                Some(Self::SerifBoldItalic)
            }
            "sans" | "sans-serif" | "sansserif" => Some(Self::Sans),
            "sans-bold" | "sansbold" => Some(Self::SansBold),
            "sans-italic" | "sansitalic" => Some(Self::SansItalic),
            "sans-bold-italic" | "sansbolditalic" => Some(Self::SansBoldItalic),
            "script" | "cursive" | "calligraphy" => Some(Self::Script),
            "script-bold" | "scriptbold" | "cursive-bold" | "cursivebold" => Some(Self::ScriptBold),
            "fraktur" | "gothic" | "blackletter" => Some(Self::Fraktur),
            "fraktur-bold" | "frakturbold" | "gothic-bold" | "gothicbold" => {
                Some(Self::FrakturBold)
            }
            "double" | "double-struck" | "doublestruck" | "blackboard" | "outline" => {
                Some(Self::DoubleStruck)
            }
            "mono" | "monospace" | "typewriter" => Some(Self::Mono),
            "wide" | "fullwidth" | "full-width" | "vaporwave" => Some(Self::Wide),
            "smallcaps" | "small-caps" | "sc" => Some(Self::SmallCaps),
            "sup" | "super" | "superscript" => Some(Self::Superscript),
            "sub" | "subscript" => Some(Self::Subscript),
            "circled" | "bubble" => Some(Self::Circled),
            "circled-dark" | "circleddark" | "bubble-dark" | "bubbledark" | "neg-circled" => {
                Some(Self::CircledDark)
            }
            "squared" | "box" => Some(Self::Squared),
            "squared-dark" | "squareddark" | "box-dark" | "boxdark" | "neg-squared" => {
                Some(Self::SquaredDark)
            }
            "paren" | "parenthesized" => Some(Self::Paren),
            "flip" | "upside-down" | "upsidedown" | "inverted" => Some(Self::Flip),
            "braille" => Some(Self::Braille),
            "runic" | "runes" | "futhark" | "elder-futhark" => Some(Self::Runic),
            "outlined" | "hollow" | "retro-outline" | "retro-outlined" => Some(Self::Outlined),
            "segmented" | "lcd" | "seven-seg" | "sevenseg" | "7seg" => Some(Self::Segmented),
            _ => None,
        }
    }

    /// Canonical lowercase name of this Unicode font.
    pub const fn name(self) -> &'static str {
        match self {
            Self::SerifBold => "serif-bold",
            Self::SerifItalic => "serif-italic",
            Self::SerifBoldItalic => "serif-bold-italic",
            Self::Sans => "sans",
            Self::SansBold => "sans-bold",
            Self::SansItalic => "sans-italic",
            Self::SansBoldItalic => "sans-bold-italic",
            Self::Script => "script",
            Self::ScriptBold => "script-bold",
            Self::Fraktur => "fraktur",
            Self::FrakturBold => "fraktur-bold",
            Self::DoubleStruck => "double",
            Self::Mono => "mono",
            Self::Wide => "wide",
            Self::SmallCaps => "smallcaps",
            Self::Superscript => "sup",
            Self::Subscript => "sub",
            Self::Circled => "circled",
            Self::CircledDark => "bubble-dark",
            Self::Squared => "squared",
            Self::SquaredDark => "squared-dark",
            Self::Paren => "paren",
            Self::Flip => "flip",
            Self::Braille => "braille",
            Self::Runic => "runic",
            Self::Outlined => "outlined",
            Self::Segmented => "segmented",
        }
    }

    /// Transforms a single character in this font style.
    pub fn map_char(self, ch: char) -> char {
        match self {
            Self::SerifBold => map_serif_bold(ch),
            Self::SerifItalic => map_serif_italic(ch),
            Self::SerifBoldItalic => map_serif_bold_italic(ch),
            Self::Sans => map_sans(ch),
            Self::SansBold => map_sans_bold(ch),
            Self::SansItalic => map_sans_italic(ch),
            Self::SansBoldItalic => map_sans_bold_italic(ch),
            Self::Script => map_script(ch),
            Self::ScriptBold => map_script_bold(ch),
            Self::Fraktur => map_fraktur(ch),
            Self::FrakturBold => map_fraktur_bold(ch),
            Self::DoubleStruck => map_double_struck(ch),
            Self::Mono => map_mono(ch),
            Self::Wide => map_wide(ch),
            Self::SmallCaps => map_small_caps(ch),
            Self::Superscript => map_superscript(ch),
            Self::Subscript => map_subscript(ch),
            Self::Circled => map_circled(ch),
            Self::CircledDark => map_circled_dark(ch),
            Self::Squared => map_squared(ch),
            Self::SquaredDark => map_squared_dark(ch),
            Self::Paren => map_paren(ch),
            Self::Flip => map_flip(ch),
            Self::Braille => map_braille(ch),
            Self::Runic => map_runic(ch),
            Self::Outlined => map_outlined(ch),
            Self::Segmented => map_segmented(ch),
        }
    }

    /// Transforms an entire string segment in this font style.
    ///
    /// For [`UnicodeFont::Flip`], characters are both mapped and reversed so the
    /// upside-down text reads naturally right-to-left.
    pub fn transform(self, text: &str) -> String {
        if self == Self::Flip {
            text.chars().rev().map(|c| self.map_char(c)).collect()
        } else {
            text.chars().map(|c| self.map_char(c)).collect()
        }
    }
}

#[inline]
fn offset_char(base: u32, idx: u8) -> char {
    char::from_u32(base + idx as u32).unwrap_or('?')
}

fn map_serif_bold(ch: char) -> char {
    match ch {
        'A'..='Z' => offset_char(0x1D400, ch as u8 - b'A'),
        'a'..='z' => offset_char(0x1D41A, ch as u8 - b'a'),
        '0'..='9' => offset_char(0x1D7CE, ch as u8 - b'0'),
        _ => ch,
    }
}

fn map_serif_italic(ch: char) -> char {
    match ch {
        'A'..='Z' => offset_char(0x1D434, ch as u8 - b'A'),
        'h' => '\u{210E}', // ℎ (Planck constant — Unicode hole)
        'a'..='z' => offset_char(0x1D44E, ch as u8 - b'a'),
        _ => ch,
    }
}

fn map_serif_bold_italic(ch: char) -> char {
    match ch {
        'A'..='Z' => offset_char(0x1D468, ch as u8 - b'A'),
        'a'..='z' => offset_char(0x1D482, ch as u8 - b'a'),
        _ => ch,
    }
}

fn map_sans(ch: char) -> char {
    match ch {
        'A'..='Z' => offset_char(0x1D5A0, ch as u8 - b'A'),
        'a'..='z' => offset_char(0x1D5BA, ch as u8 - b'a'),
        '0'..='9' => offset_char(0x1D7E2, ch as u8 - b'0'),
        _ => ch,
    }
}

fn map_sans_bold(ch: char) -> char {
    match ch {
        'A'..='Z' => offset_char(0x1D5D4, ch as u8 - b'A'),
        'a'..='z' => offset_char(0x1D5EE, ch as u8 - b'a'),
        '0'..='9' => offset_char(0x1D7EC, ch as u8 - b'0'),
        _ => ch,
    }
}

fn map_sans_italic(ch: char) -> char {
    match ch {
        'A'..='Z' => offset_char(0x1D608, ch as u8 - b'A'),
        'a'..='z' => offset_char(0x1D622, ch as u8 - b'a'),
        _ => ch,
    }
}

fn map_sans_bold_italic(ch: char) -> char {
    match ch {
        'A'..='Z' => offset_char(0x1D63C, ch as u8 - b'A'),
        'a'..='z' => offset_char(0x1D656, ch as u8 - b'a'),
        _ => ch,
    }
}

fn map_script(ch: char) -> char {
    match ch {
        // Unicode Letterlike Symbols holes for Mathematical Script:
        'B' => '\u{212C}',
        'E' => '\u{2130}',
        'F' => '\u{2131}',
        'H' => '\u{210B}',
        'I' => '\u{2110}',
        'L' => '\u{2112}',
        'M' => '\u{2133}',
        'R' => '\u{211B}',
        'e' => '\u{212F}',
        'g' => '\u{210A}',
        'o' => '\u{2134}',
        'A'..='Z' => offset_char(0x1D49C, ch as u8 - b'A'),
        'a'..='z' => offset_char(0x1D4B6, ch as u8 - b'a'),
        _ => ch,
    }
}

fn map_script_bold(ch: char) -> char {
    match ch {
        'A'..='Z' => offset_char(0x1D4D0, ch as u8 - b'A'),
        'a'..='z' => offset_char(0x1D4EA, ch as u8 - b'a'),
        _ => ch,
    }
}

fn map_fraktur(ch: char) -> char {
    match ch {
        // Unicode Letterlike Symbols holes for Mathematical Fraktur:
        'C' => '\u{212D}',
        'H' => '\u{210C}',
        'I' => '\u{2111}',
        'R' => '\u{211C}',
        'Z' => '\u{2128}',
        'A'..='Z' => offset_char(0x1D504, ch as u8 - b'A'),
        'a'..='z' => offset_char(0x1D51E, ch as u8 - b'a'),
        _ => ch,
    }
}

fn map_fraktur_bold(ch: char) -> char {
    match ch {
        'A'..='Z' => offset_char(0x1D56C, ch as u8 - b'A'),
        'a'..='z' => offset_char(0x1D586, ch as u8 - b'a'),
        _ => ch,
    }
}

fn map_double_struck(ch: char) -> char {
    match ch {
        // Unicode Letterlike Symbols holes for Double-Struck:
        'C' => '\u{2102}',
        'H' => '\u{210D}',
        'N' => '\u{2115}',
        'P' => '\u{2119}',
        'Q' => '\u{211A}',
        'R' => '\u{211D}',
        'Z' => '\u{2124}',
        'A'..='Z' => offset_char(0x1D538, ch as u8 - b'A'),
        'a'..='z' => offset_char(0x1D552, ch as u8 - b'a'),
        '0'..='9' => offset_char(0x1D7D8, ch as u8 - b'0'),
        _ => ch,
    }
}

fn map_mono(ch: char) -> char {
    match ch {
        'A'..='Z' => offset_char(0x1D670, ch as u8 - b'A'),
        'a'..='z' => offset_char(0x1D68A, ch as u8 - b'a'),
        '0'..='9' => offset_char(0x1D7F6, ch as u8 - b'0'),
        _ => ch,
    }
}

fn map_wide(ch: char) -> char {
    match ch {
        ' ' => '\u{3000}',
        '!'..='~' => char::from_u32(ch as u32 + 0xFEE0).unwrap_or(ch),
        _ => ch,
    }
}

fn map_small_caps(ch: char) -> char {
    const TABLE: [char; 26] = [
        'ᴀ', 'ʙ', 'ᴄ', 'ᴅ', 'ᴇ', 'ꜰ', 'ɢ', 'ʜ', 'ɪ', 'ᴊ', 'ᴋ', 'ʟ', 'ᴍ', 'ɴ', 'ᴏ', 'ᴘ', 'ǫ', 'ʀ',
        'ꜱ', 'ᴛ', 'ᴜ', 'ᴠ', 'ᴡ', 'x', 'ʏ', 'ᴢ',
    ];
    match ch {
        'a'..='z' => TABLE[(ch as u8 - b'a') as usize],
        _ => ch,
    }
}

fn map_superscript(ch: char) -> char {
    const DIGITS: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];
    const LOWER: [char; 26] = [
        'ᵃ', 'ᵇ', 'ᶜ', 'ᵈ', 'ᵉ', 'ᶠ', 'ᵍ', 'ʰ', 'ⁱ', 'ʲ', 'ᵏ', 'ˡ', 'ᵐ', 'ⁿ', 'ᵒ', 'ᵖ', 'ᵠ', 'ʳ',
        'ˢ', 'ᵗ', 'ᵘ', 'ᵛ', 'ʷ', 'ˣ', 'ʸ', 'ᶻ',
    ];
    const UPPER: [char; 26] = [
        'ᴬ', 'ᴮ', 'ᶜ', 'ᴰ', 'ᴱ', 'ᶠ', 'ᴳ', 'ᴴ', 'ᴵ', 'ᴶ', 'ᴷ', 'ᴸ', 'ᴹ', 'ᴺ', 'ᴼ', 'ᴾ', 'ᵠ', 'ᴿ',
        'ˢ', 'ᵀ', 'ᵁ', 'ⱽ', 'ᵂ', 'ˣ', 'ʸ', 'ᶻ',
    ];
    match ch {
        '0'..='9' => DIGITS[(ch as u8 - b'0') as usize],
        'a'..='z' => LOWER[(ch as u8 - b'a') as usize],
        'A'..='Z' => UPPER[(ch as u8 - b'A') as usize],
        '+' => '⁺',
        '-' => '⁻',
        '=' => '⁼',
        '(' => '⁽',
        ')' => '⁾',
        _ => ch,
    }
}

fn map_subscript(ch: char) -> char {
    const DIGITS: [char; 10] = ['₀', '₁', '₂', '₃', '₄', '₅', '₆', '₇', '₈', '₉'];
    match ch {
        '0'..='9' => DIGITS[(ch as u8 - b'0') as usize],
        '+' => '₊',
        '-' => '₋',
        '=' => '₌',
        '(' => '₍',
        ')' => '₎',
        'a' | 'A' => 'ₐ',
        'e' | 'E' => 'ₑ',
        'h' | 'H' => 'ₕ',
        'i' | 'I' => 'ᵢ',
        'j' | 'J' => 'ⱼ',
        'k' | 'K' => 'ₖ',
        'l' | 'L' => 'ₗ',
        'm' | 'M' => 'ₘ',
        'n' | 'N' => 'ₙ',
        'o' | 'O' => 'ₒ',
        'p' | 'P' => 'ₚ',
        'r' | 'R' => 'ᵣ',
        's' | 'S' => 'ₛ',
        't' | 'T' => 'ₜ',
        'u' | 'U' => 'ᵤ',
        'v' | 'V' => 'ᵥ',
        'x' | 'X' => 'ₓ',
        _ => ch,
    }
}

fn map_circled(ch: char) -> char {
    match ch {
        'A'..='Z' => offset_char(0x24B6, ch as u8 - b'A'),
        'a'..='z' => offset_char(0x24D0, ch as u8 - b'a'),
        '0' => '\u{24EA}',
        '1'..='9' => offset_char(0x2460, ch as u8 - b'1'),
        _ => ch,
    }
}

fn map_circled_dark(ch: char) -> char {
    match ch {
        'A'..='Z' => offset_char(0x1F150, ch as u8 - b'A'),
        'a'..='z' => offset_char(0x1F150, ch as u8 - b'a'),
        '0' => '\u{24FF}',
        '1'..='9' => offset_char(0x2776, ch as u8 - b'1'),
        _ => ch,
    }
}

fn map_squared(ch: char) -> char {
    match ch {
        'A'..='Z' => offset_char(0x1F130, ch as u8 - b'A'),
        'a'..='z' => offset_char(0x1F130, ch as u8 - b'a'),
        _ => ch,
    }
}

fn map_squared_dark(ch: char) -> char {
    match ch {
        'A'..='Z' => offset_char(0x1F170, ch as u8 - b'A'),
        'a'..='z' => offset_char(0x1F170, ch as u8 - b'a'),
        _ => ch,
    }
}

fn map_paren(ch: char) -> char {
    match ch {
        'a'..='z' => offset_char(0x249C, ch as u8 - b'a'),
        'A'..='Z' => offset_char(0x249C, ch as u8 - b'A'),
        '1'..='9' => offset_char(0x2474, ch as u8 - b'1'),
        _ => ch,
    }
}

fn map_flip(ch: char) -> char {
    const LOWER: [char; 26] = [
        'ɐ', 'q', 'ɔ', 'p', 'ǝ', 'ɟ', 'ƃ', 'ɥ', 'ᴉ', 'ɾ', 'ʞ', 'ן', 'ɯ', 'u', 'o', 'd', 'b', 'ɹ',
        's', 'ʇ', 'n', 'ʌ', 'ʍ', 'x', 'ʎ', 'z',
    ];
    // Avoid Strong-RTL BiDi glyphs (e.g. Hebrew/Arabic) so BiDi terminals don't reorder runs.
    const UPPER: [char; 26] = [
        '∀', '𐐒', 'Ɔ', '◖', 'Ǝ', 'Ⅎ', '⅁', 'H', 'I', 'ſ', 'ʞ', '˥', 'W', 'N', 'O', 'Ԁ', 'Ό', 'ᴚ',
        'S', '┴', '∩', 'Λ', 'M', 'X', '⅄', 'Z',
    ];
    match ch {
        'a'..='z' => LOWER[(ch as u8 - b'a') as usize],
        'A'..='Z' => UPPER[(ch as u8 - b'A') as usize],
        '1' => 'Ɩ',
        '2' => 'ᄅ',
        '3' => 'Ɛ',
        '4' => 'ㄣ',
        '5' => 'ϛ',
        '6' => '9',
        '7' => 'ㄥ',
        '9' => '6',
        '!' => '¡',
        '?' => '¿',
        '.' => '˙',
        ',' => '\'',
        '\'' => ',',
        '"' => '„',
        '_' => '‾',
        '&' => '⅋',
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        _ => ch,
    }
}

fn map_braille(ch: char) -> char {
    // Grade-1 English Braille patterns (U+2800..U+283F)
    const LETTERS: [char; 26] = [
        '⠁', '⠃', '⠉', '⠙', '⠑', '⠋', '⠛', '⠓', '⠊', '⠚', '⠅', '⠇', '⠍', '⠝', '⠕', '⠏', '⠟', '⠗',
        '⠎', '⠞', '⠥', '⠧', '⠺', '⠭', '⠽', '⠵',
    ];
    const DIGITS: [char; 10] = ['⠚', '⠁', '⠃', '⠉', '⠙', '⠑', '⠋', '⠛', '⠓', '⠊'];
    match ch {
        'a'..='z' => LETTERS[(ch as u8 - b'a') as usize],
        'A'..='Z' => LETTERS[(ch as u8 - b'A') as usize],
        '0'..='9' => DIGITS[(ch as u8 - b'0') as usize],
        ' ' => '\u{2800}',
        '.' => '⠲',
        ',' => '⠂',
        '!' => '⠖',
        '?' => '⠦',
        '-' => '⠤',
        ':' => '⠒',
        ';' => '⠆',
        _ => ch,
    }
}

fn map_runic(ch: char) -> char {
    const LETTERS: [char; 26] = [
        'ᚨ', 'ᛒ', 'ᚲ', 'ᛞ', 'ᛖ', 'ᚠ', 'ᚷ', 'ᚺ', 'ᛁ', 'ᛃ', 'ᚲ', 'ᛚ', 'ᛗ', 'ᚾ', 'ᛟ', 'ᛈ', 'ᚲ', 'ᚱ',
        'ᛋ', 'ᛏ', 'ᚢ', 'ᚹ', 'ᚹ', 'ᛪ', 'ᛇ', 'ᛉ',
    ];
    match ch {
        'a'..='z' => LETTERS[(ch as u8 - b'a') as usize],
        'A'..='Z' => LETTERS[(ch as u8 - b'A') as usize],
        _ => ch,
    }
}

fn map_outlined(ch: char) -> char {
    match ch {
        'A'..='Z' => offset_char(0x1CCD6, ch as u8 - b'A'),
        'a'..='z' => offset_char(0x1CCD6, ch as u8 - b'a'),
        '0'..='9' => offset_char(0x1CCF0, ch as u8 - b'0'),
        _ => ch,
    }
}

fn map_segmented(ch: char) -> char {
    match ch {
        '0'..='9' => offset_char(0x1FBF0, ch as u8 - b'0'),
        _ => ch,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_27_fonts_parse_roundtrip() {
        assert_eq!(UnicodeFont::ALL.len(), 27);
        for &font in UnicodeFont::ALL {
            assert_eq!(
                UnicodeFont::parse(font.name()),
                Some(font),
                "roundtrip failed for {}",
                font.name()
            );
        }
    }

    #[test]
    fn test_unicode_holes_mapped_correctly() {
        // Serif italic 'h' -> Planck constant U+210E
        assert_eq!(UnicodeFont::SerifItalic.map_char('h'), '\u{210E}');
        // Script holes: B E F H I L M R e g o
        assert_eq!(
            UnicodeFont::Script.transform("BEF"),
            "\u{212C}\u{2130}\u{2131}"
        );
        assert_eq!(
            UnicodeFont::Script.transform("ego"),
            "\u{212F}\u{210A}\u{2134}"
        );
        // Fraktur holes: C H I R Z
        assert_eq!(
            UnicodeFont::Fraktur.transform("CHIRZ"),
            "\u{212D}\u{210C}\u{2111}\u{211C}\u{2128}"
        );
        // Double-struck holes: C H N P Q R Z
        assert_eq!(
            UnicodeFont::DoubleStruck.transform("CHNPQRZ"),
            "\u{2102}\u{210D}\u{2115}\u{2119}\u{211A}\u{211D}\u{2124}"
        );
    }

    #[test]
    fn test_flip_reverses_and_inverts() {
        assert_eq!(UnicodeFont::Flip.transform("Hello!"), "¡oןןǝH");
    }

    #[test]
    fn test_wide_braille_runic_smallcaps() {
        assert_eq!(UnicodeFont::Wide.transform("AB 1"), "ＡＢ\u{3000}１");
        assert_eq!(UnicodeFont::SmallCaps.transform("Abc"), "Aʙᴄ");
        assert_eq!(UnicodeFont::Braille.transform("hi"), "⠓⠊");
        assert_eq!(UnicodeFont::Runic.transform("hello"), "ᚺᛖᛚᛚᛟ");
        assert_eq!(UnicodeFont::Circled.transform("A01"), "Ⓐ⓪①");
        assert_eq!(UnicodeFont::CircledDark.transform("a01"), "🅐⓿❶");
        assert_eq!(UnicodeFont::Squared.transform("ab"), "🄰🄱");
        assert_eq!(UnicodeFont::SquaredDark.transform("ab"), "🅰🅱");
        assert_eq!(UnicodeFont::Paren.transform("a1"), "⒜⑴");
    }

    #[test]
    fn test_aliases() {
        assert_eq!(UnicodeFont::parse("gothic"), Some(UnicodeFont::Fraktur));
        assert_eq!(
            UnicodeFont::parse("blackboard"),
            Some(UnicodeFont::DoubleStruck)
        );
        assert_eq!(UnicodeFont::parse("vaporwave"), Some(UnicodeFont::Wide));
        assert_eq!(UnicodeFont::parse("upside-down"), Some(UnicodeFont::Flip));
        assert_eq!(
            UnicodeFont::parse("elder_futhark"),
            Some(UnicodeFont::Runic)
        );
        assert_eq!(UnicodeFont::parse("hollow"), Some(UnicodeFont::Outlined));
        assert_eq!(UnicodeFont::parse("lcd"), Some(UnicodeFont::Segmented));
        assert_eq!(
            UnicodeFont::Outlined.transform("Az09"),
            "\u{1CCD6}\u{1CCEF}\u{1CCF0}\u{1CCF9}"
        );
        assert_eq!(
            UnicodeFont::Segmented.transform("12:34"),
            "\u{1FBF1}\u{1FBF2}:\u{1FBF3}\u{1FBF4}"
        );
        assert_eq!(UnicodeFont::parse("not-a-real-font"), None);
    }
}

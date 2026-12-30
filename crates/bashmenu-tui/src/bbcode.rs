//! BBCode formatting parser, tag detector, and bracket splitter for terminal UI.

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Span;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::spinner::SpinnerStyle;
use crate::unicode_font::{unicode_fonts_enabled, UnicodeFont};

/// Parses a BBCode `[spinner...]` tag body (without surrounding `[` `]`).
///
/// Accepts:
/// - `spinner` (default `SpinnerStyle::Braille`)
/// - `spinner=<style>` (e.g. `spinner=clock`)
/// - `spinner style="<style>"` or `spinner style=<style>`
///
/// Returns `Some(style)` if valid, or `None` if not a spinner opening tag.
pub fn parse_bbcode_spinner_tag(content: &str) -> Option<SpinnerStyle> {
    let trimmed = content.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower == "spinner" {
        return Some(SpinnerStyle::default());
    }
    if let Some(rest) = lower.strip_prefix("spinner=") {
        let style_name = rest.trim().trim_matches('"').trim_matches('\'');
        return SpinnerStyle::parse(style_name);
    }
    if let Some(rest) = lower.strip_prefix("spinner ") {
        let rest = rest.trim();
        if let Some(val) = rest.strip_prefix("style=") {
            let style_name = val.trim().trim_matches('"').trim_matches('\'');
            return SpinnerStyle::parse(style_name);
        }
    }
    None
}

/// Returns `true` if `text` contains any inline `[spinner...]` BBCode tag or
/// `<spinner...>` HTML tag so TUI event loops know when to tick animations.
pub fn contains_spinner_markup(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    for (needle, valid_next) in [
        ("[spinner", &[']', '=', ' ', '\t'][..]),
        ("<spinner", &['>', '/', ' ', '\t', '\r', '\n'][..]),
    ] {
        let mut search = lower.as_str();
        while let Some(pos) = search.find(needle) {
            let rest = &search[pos + needle.len()..];
            if rest.chars().next().is_some_and(|c| valid_next.contains(&c)) {
                return true;
            }
            search = rest;
        }
    }
    false
}

/// Parses standard and extended color names or hex codes into `ratatui::style::Color`
pub fn parse_color(name: &str) -> Option<Color> {
    let clean = name.trim().to_lowercase();
    match clean.as_str() {
        "black" => Some(Color::Black),
        "red" => Some(Color::Red),
        "green" => Some(Color::Green),
        "yellow" => Some(Color::Yellow),
        "blue" => Some(Color::Blue),
        "magenta" | "purple" => Some(Color::Magenta),
        "cyan" => Some(Color::Cyan),
        "white" => Some(Color::White),
        "gray" | "grey" => Some(Color::Gray),
        "darkgray" | "darkgrey" | "dark_gray" | "dark_grey" => Some(Color::DarkGray),
        "lightred" | "brightred" | "bright_red" | "light_red" => Some(Color::LightRed),
        "lightgreen" | "brightgreen" | "bright_green" | "light_green" => Some(Color::LightGreen),
        "lightyellow" | "brightyellow" | "bright_yellow" | "light_yellow" => {
            Some(Color::LightYellow)
        }
        "lightblue" | "brightblue" | "bright_blue" | "light_blue" => Some(Color::LightBlue),
        "lightmagenta" | "brightmagenta" | "bright_magenta" | "light_magenta" => {
            Some(Color::LightMagenta)
        }
        "lightcyan" | "brightcyan" | "bright_cyan" | "light_cyan" => Some(Color::LightCyan),
        "reset" | "default" => Some(Color::Reset),
        _ => {
            if let Some(hex) = clean.strip_prefix('#') {
                if hex.len() == 6 {
                    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                    return Some(Color::Rgb(r, g, b));
                } else if hex.len() == 3 {
                    let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
                    let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
                    let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
                    return Some(Color::Rgb(r, g, b));
                }
            }
            None
        }
    }
}

/// Checks if a bracketed token is a known console formatting tag
pub fn is_bbcode_tag(content: &str) -> bool {
    let clean = content.trim().to_lowercase();
    if matches!(
        clean.as_str(),
        "b" | "/b"
            | "bold"
            | "/bold"
            | "u"
            | "/u"
            | "underline"
            | "/underline"
            | "dim"
            | "/dim"
            | "i"
            | "/i"
            | "italic"
            | "/italic"
            | "reverse"
            | "/reverse"
            | "reversed"
            | "/reversed"
            | "invert"
            | "/invert"
            | "strike"
            | "/strike"
            | "s"
            | "/s"
            | "/"
            | "/color"
            | "/fg"
            | "/bg"
            | "/on"
            | "/font"
            | "/ufont"
            | "/spinner"
    ) {
        return true;
    }

    if parse_bbcode_spinner_tag(&clean).is_some() {
        return true;
    }

    if let Some(font_name) = clean
        .strip_prefix("font=")
        .or_else(|| clean.strip_prefix("ufont="))
    {
        return UnicodeFont::parse(font_name).is_some();
    }

    if clean.starts_with("color=")
        || clean.starts_with("fg=")
        || clean.starts_with("bg=")
        || clean.starts_with("on ")
    {
        return true;
    }

    if let Some(color_name) = clean.strip_prefix('/') {
        return parse_color(color_name).is_some();
    }

    parse_color(&clean).is_some()
}

/// Identifies and splits standard `[brackets]` used for right-aligned text.
///
/// Returns `(left_label, right_bracket)`. If the trailing bracket is a BBCode
/// formatting tag (e.g. `[/b]`), it is NOT treated as a right-aligned bracket.
pub fn split_label_brackets(label: &str) -> (&str, &str) {
    let text = label.trim();
    if !text.ends_with(']') {
        return (label, "");
    }

    let mut brace_count = 0;
    let mut match_idx = None;

    for (idx, ch) in text.char_indices().rev() {
        if ch == ']' {
            brace_count += 1;
        } else if ch == '[' {
            brace_count -= 1;
            if brace_count == 0 {
                match_idx = Some(idx);
                break;
            }
        }
    }

    if let Some(idx) = match_idx {
        let left = text[..idx].trim_end();
        let right = &text[idx..];
        let content = right[1..right.len() - 1].trim();
        if is_bbcode_tag(content) {
            return (label, "");
        }
        return (left, right);
    }

    (label, "")
}

/// A single BBCode formatting frame pushed onto [`BbcodeParserState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BbcodeFrame {
    Modifier(Modifier),
    Fg(Color),
    Bg(Color),
    Font(UnicodeFont),
    NoOp,
}

/// Stateful BBCode parser that preserves active formatting and `[font=...]`
/// tags across multiple text chunks (e.g. across `<br/>` or inline HTML/Markdown
/// events inside a single paragraph or table cell).
#[derive(Debug, Default, Clone)]
pub struct BbcodeParserState {
    frames: Vec<BbcodeFrame>,
}

impl BbcodeParserState {
    /// Returns `true` when at least one BBCode tag is currently open.
    pub fn is_active(&self) -> bool {
        !self.frames.is_empty()
    }

    /// Clears all open BBCode formatting/font frames (call at block boundaries).
    pub fn reset(&mut self) {
        self.frames.clear();
    }

    fn current_style_and_font(&self, base_style: Style) -> (Style, Option<UnicodeFont>) {
        let mut style = base_style;
        let mut font: Option<UnicodeFont> = None;
        for &frame in &self.frames {
            match frame {
                BbcodeFrame::Modifier(m) => style = style.add_modifier(m),
                BbcodeFrame::Fg(c) => style = style.fg(c),
                BbcodeFrame::Bg(c) => style = style.bg(c),
                BbcodeFrame::Font(uf) => font = Some(uf),
                BbcodeFrame::NoOp => {}
            }
        }
        (style, font)
    }

    /// Parses `text` using the active BBCode state, mutating `self` as tags
    /// open and close so subsequent chunks inherit any still-open tags.
    pub fn parse_chunk(&mut self, text: &str, base_style: Style) -> Vec<Span<'static>> {
        let mut spans: Vec<Span<'static>> = Vec::new();
        let (mut current_style, mut current_font) = self.current_style_and_font(base_style);
        let mut pending = String::new();
        let ufont_active = unicode_fonts_enabled();
        let mut flip_start_idx: Option<usize> =
            if ufont_active && current_font == Some(UnicodeFont::Flip) {
                Some(0)
            } else {
                None
            };

        let flush_pending = |pending: &mut String,
                             spans: &mut Vec<Span<'static>>,
                             style: Style,
                             font: Option<UnicodeFont>| {
            if !pending.is_empty() {
                let raw = std::mem::take(pending);
                let rendered = match (ufont_active, font) {
                    (true, Some(uf)) => uf.transform(&raw),
                    _ => raw,
                };
                spans.push(Span::styled(rendered, style));
            }
        };

        let chars: Vec<char> = text.chars().collect();
        let mut i = 0;

        while i < chars.len() {
            // Escaped bracket: \[
            if chars[i] == '\\' && i + 1 < chars.len() && chars[i + 1] == '[' {
                pending.push('[');
                i += 2;
                continue;
            }

            if chars[i] == '[' {
                // Find closing ']'
                if let Some(rel_close) = chars[i + 1..].iter().position(|&c| c == ']') {
                    let close_idx = i + 1 + rel_close;
                    let tag_str: String = chars[i + 1..close_idx].iter().collect();

                    if is_bbcode_tag(&tag_str) {
                        flush_pending(&mut pending, &mut spans, current_style, current_font);

                        let prev_was_flip = ufont_active && current_font == Some(UnicodeFont::Flip);
                        let clean = tag_str.trim().to_lowercase();
                        if let Some(sp_style) = parse_bbcode_spinner_tag(&tag_str) {
                            let frame = sp_style.current_frame();
                            spans.push(Span::styled(frame.to_string(), current_style));
                            // Insert a space if immediately followed by non-whitespace,
                            // non-tag, non-punctuation text (e.g. `[spinner=clock]Loading[/spinner]`).
                            let next_idx = close_idx + 1;
                            if let Some(&next_ch) = chars.get(next_idx) {
                                if !next_ch.is_whitespace()
                                    && !matches!(
                                        next_ch,
                                        '[' | '<'
                                            | ')'
                                            | ']'
                                            | '}'
                                            | ','
                                            | '.'
                                            | ';'
                                            | ':'
                                            | '!'
                                            | '?'
                                    )
                                {
                                    pending.push(' ');
                                }
                            }
                            i = close_idx + 1;
                            continue;
                        }
                        if clean == "/spinner" {
                            i = close_idx + 1;
                            continue;
                        }
                        if clean == "/font" || clean == "/ufont" {
                            // Pop the most recent font frame without discarding nested style frames.
                            if let Some(pos) = self
                                .frames
                                .iter()
                                .rposition(|f| matches!(f, BbcodeFrame::Font(_)))
                            {
                                self.frames.remove(pos);
                            }
                        } else if clean == "/"
                            || clean == "/color"
                            || clean == "/fg"
                            || clean == "/bg"
                            || clean == "/on"
                            || clean.starts_with('/')
                        {
                            self.frames.pop();
                        } else {
                            let frame = if clean == "b" || clean == "bold" {
                                BbcodeFrame::Modifier(Modifier::BOLD)
                            } else if clean == "dim" {
                                BbcodeFrame::Modifier(Modifier::DIM)
                            } else if clean == "u" || clean == "underline" {
                                BbcodeFrame::Modifier(Modifier::UNDERLINED)
                            } else if clean == "i" || clean == "italic" {
                                BbcodeFrame::Modifier(Modifier::ITALIC)
                            } else if clean == "reverse" || clean == "reversed" || clean == "invert"
                            {
                                BbcodeFrame::Modifier(Modifier::REVERSED)
                            } else if clean == "strike" || clean == "s" {
                                BbcodeFrame::Modifier(Modifier::CROSSED_OUT)
                            } else if let Some(font_name) = clean
                                .strip_prefix("font=")
                                .or_else(|| clean.strip_prefix("ufont="))
                            {
                                UnicodeFont::parse(font_name)
                                    .map(BbcodeFrame::Font)
                                    .unwrap_or(BbcodeFrame::NoOp)
                            } else if let Some(col_str) = clean
                                .strip_prefix("color=")
                                .or_else(|| clean.strip_prefix("fg="))
                            {
                                parse_color(col_str)
                                    .map(BbcodeFrame::Fg)
                                    .unwrap_or(BbcodeFrame::NoOp)
                            } else if let Some(col_str) = clean
                                .strip_prefix("bg=")
                                .or_else(|| clean.strip_prefix("on "))
                            {
                                parse_color(col_str)
                                    .map(BbcodeFrame::Bg)
                                    .unwrap_or(BbcodeFrame::NoOp)
                            } else if let Some(c) = parse_color(&clean) {
                                BbcodeFrame::Fg(c)
                            } else {
                                BbcodeFrame::NoOp
                            };
                            self.frames.push(frame);
                        }

                        let (next_style, next_font) = self.current_style_and_font(base_style);
                        current_style = next_style;
                        current_font = next_font;

                        let now_is_flip = ufont_active && current_font == Some(UnicodeFont::Flip);
                        if !prev_was_flip && now_is_flip {
                            flip_start_idx = Some(spans.len());
                        } else if prev_was_flip && !now_is_flip {
                            if let Some(start) = flip_start_idx.take() {
                                spans[start..].reverse();
                            }
                        }

                        i = close_idx + 1;
                        continue;
                    }
                }
            }

            pending.push(chars[i]);
            i += 1;
        }

        flush_pending(&mut pending, &mut spans, current_style, current_font);
        if let Some(start) = flip_start_idx.take() {
            spans[start..].reverse();
        }

        spans
    }
}

/// Parses a string with BBCode formatting tags into styled Ratatui `Span`s.
pub fn parse_bbcode_spans(text: &str, base_style: Style) -> Vec<Span<'static>> {
    let mut state = BbcodeParserState::default();
    state.parse_chunk(text, base_style)
}

/// Strips all BBCode formatting tags from a string
pub fn strip_bbcode(text: &str) -> String {
    let spans = parse_bbcode_spans(text, Style::default());
    spans.into_iter().map(|s| s.content.into_owned()).collect()
}

/// Visible character length excluding BBCode markup
pub fn visible_text_len(text: &str) -> usize {
    strip_bbcode(text).width()
}

/// Truncates a string to at most `max_w` visible characters, preserving BBCode formatting tags
pub fn truncate_to_width(text: &str, max_w: usize) -> String {
    if max_w == 0 {
        return String::new();
    }

    let mut vis = 0;
    let mut out = String::new();
    // Each stack entry tracks `(active_font, is_font_tag)`.
    let mut font_stack: Vec<(Option<UnicodeFont>, bool)> = vec![(None, false)];
    let mut current_font: Option<UnicodeFont> = None;
    let ufont_active = unicode_fonts_enabled();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        // When inside `[font=flip]`, visual order is reversed, so the leading
        // `max_w - vis` visual characters come from the *tail* of the flip run.
        if ufont_active && current_font == Some(UnicodeFont::Flip) {
            let mut run_chars: Vec<char> = Vec::new();
            let mut j = i;
            while j < chars.len() {
                if chars[j] == '\\' && j + 1 < chars.len() && chars[j + 1] == '[' {
                    run_chars.push('[');
                    j += 2;
                    continue;
                }
                if chars[j] == '[' {
                    if let Some(rel_close) = chars[j + 1..].iter().position(|&c| c == ']') {
                        let tag_candidate: String =
                            chars[j + 1..j + 1 + rel_close].iter().collect();
                        if is_bbcode_tag(&tag_candidate) {
                            break;
                        }
                    }
                }
                run_chars.push(chars[j]);
                j += 1;
            }
            if !run_chars.is_empty() {
                let mut kept: Vec<char> = Vec::new();
                let mut truncated = false;
                for &ch in run_chars.iter().rev() {
                    let cw = UnicodeFont::Flip.map_char(ch).width().unwrap_or(1);
                    if vis + cw > max_w {
                        truncated = true;
                        break;
                    }
                    kept.push(ch);
                    vis += cw;
                }
                for ch in kept.into_iter().rev() {
                    if ch == '[' {
                        out.push_str("\\[");
                    } else {
                        out.push(ch);
                    }
                }
                i = j;
                if truncated {
                    break;
                }
                continue;
            }
        }

        if chars[i] == '\\' && i + 1 < chars.len() && chars[i + 1] == '[' {
            let eff_ch = match (ufont_active, current_font) {
                (true, Some(uf)) => uf.map_char('['),
                _ => '[',
            };
            let cw = eff_ch.width().unwrap_or(1);
            if vis + cw > max_w {
                break;
            }
            out.push_str("\\[");
            vis += cw;
            i += 2;
            continue;
        }

        if chars[i] == '[' {
            if let Some(rel_close) = chars[i + 1..].iter().position(|&c| c == ']') {
                let close_idx = i + 1 + rel_close;
                let tag_candidate: String = chars[i + 1..close_idx].iter().collect();
                if is_bbcode_tag(&tag_candidate) {
                    let clean = tag_candidate.trim().to_lowercase();
                    if let Some(sp_style) = parse_bbcode_spinner_tag(&tag_candidate) {
                        let sw = sp_style.max_display_width(ufont_active);
                        if vis + sw > max_w {
                            break;
                        }
                        vis += sw;
                        out.push_str(&chars[i..=close_idx].iter().collect::<String>());
                        i = close_idx + 1;
                        continue;
                    }
                    if clean == "/spinner" {
                        out.push_str(&chars[i..=close_idx].iter().collect::<String>());
                        i = close_idx + 1;
                        continue;
                    }
                    if clean == "/font" || clean == "/ufont" {
                        if let Some(pos) = font_stack.iter().rposition(|entry| entry.1) {
                            let restored = font_stack[pos.saturating_sub(1)].0;
                            font_stack.remove(pos);
                            for entry in &mut font_stack[pos..] {
                                entry.0 = restored;
                            }
                            current_font = restored;
                        }
                    } else if clean == "/" || clean.starts_with('/') {
                        if font_stack.len() > 1 {
                            font_stack.pop();
                            current_font = font_stack.last().and_then(|e| e.0);
                        }
                    } else if let Some(font_name) = clean
                        .strip_prefix("font=")
                        .or_else(|| clean.strip_prefix("ufont="))
                    {
                        let next_font = UnicodeFont::parse(font_name).or(current_font);
                        font_stack.push((next_font, true));
                        current_font = next_font;
                    } else {
                        font_stack.push((current_font, false));
                    }
                    out.push_str(&chars[i..=close_idx].iter().collect::<String>());
                    i = close_idx + 1;
                    continue;
                }
            }
        }

        let eff_ch = match (ufont_active, current_font) {
            (true, Some(uf)) => uf.map_char(chars[i]),
            _ => chars[i],
        };
        let cw = eff_ch.width().unwrap_or(1);
        if vis + cw > max_w {
            break;
        }
        out.push(chars[i]);
        vis += cw;
        i += 1;
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_bbcode_tag() {
        assert!(is_bbcode_tag("b"));
        assert!(is_bbcode_tag("/b"));
        assert!(is_bbcode_tag("bold"));
        assert!(is_bbcode_tag("green"));
        assert!(is_bbcode_tag("/green"));
        assert!(is_bbcode_tag("#00ff00"));
        assert!(is_bbcode_tag("/#00ff00"));
        assert!(is_bbcode_tag("color=cyan"));
        assert!(is_bbcode_tag("on red"));

        assert!(!is_bbcode_tag("80x48"));
        assert!(!is_bbcode_tag("themeedit"));
        assert!(!is_bbcode_tag("/path/to/notes.yml"));
        assert!(!is_bbcode_tag("Resume Last Session"));
    }

    #[test]
    fn test_split_label_brackets() {
        let (left, right) = split_label_brackets("Notes [/path/to/notes.yml]");
        assert_eq!(left, "Notes");
        assert_eq!(right, "[/path/to/notes.yml]");

        let (left, right) = split_label_brackets("Theme Editor [themeedit]");
        assert_eq!(left, "Theme Editor");
        assert_eq!(right, "[themeedit]");

        let (left, right) = split_label_brackets("[b]Bashmenu Settings[/b]");
        assert_eq!(left, "[b]Bashmenu Settings[/b]");
        assert_eq!(right, "");

        let (left, right) = split_label_brackets("Plain Item");
        assert_eq!(left, "Plain Item");
        assert_eq!(right, "");
    }

    #[test]
    fn test_parse_bbcode_spans() {
        let base = Style::default();
        let spans = parse_bbcode_spans("Hello [b]World[/b] [green]OK[/green]", base);
        assert_eq!(spans.len(), 4);
        assert_eq!(spans[0].content, "Hello ");
        assert_eq!(spans[1].content, "World");
        assert!(spans[1].style.add_modifier.contains(Modifier::BOLD));
        assert_eq!(spans[2].content, " ");
        assert_eq!(spans[3].content, "OK");
        assert_eq!(spans[3].style.fg, Some(Color::Green));
    }

    #[test]
    fn test_visible_text_len() {
        assert_eq!(visible_text_len("[b]Alienware[/b]"), 9);
        assert_eq!(visible_text_len("[green]ONLINE[/green]"), 6);
        assert_eq!(visible_text_len("Plain"), 5);
    }

    #[test]
    fn test_truncate_to_width() {
        let text = "[b]Long Label[/b]";
        let trunc = truncate_to_width(text, 4);
        assert_eq!(strip_bbcode(&trunc), "Long");
    }

    #[test]
    fn test_bbcode_unicode_font_and_width() {
        let _lock = crate::unicode_font::UNICODE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        struct OverrideResetGuard;
        impl Drop for OverrideResetGuard {
            fn drop(&mut self) {
                crate::unicode_font::set_unicode_fonts_override(None);
            }
        }
        let _reset = OverrideResetGuard;
        crate::unicode_font::set_unicode_fonts_override(Some(true));

        assert!(is_bbcode_tag("font=fraktur"));
        assert!(is_bbcode_tag("/font"));
        assert!(is_bbcode_tag("ufont=wide"));
        assert!(is_bbcode_tag("/ufont"));
        assert!(!is_bbcode_tag("font=nonexistent"));

        let spans = parse_bbcode_spans("[font=fraktur][green]Hi[/green][/font]", Style::default());
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].content, "ℌ𝔦");
        assert_eq!(spans[0].style.fg, Some(Color::Green));

        // Wide font doubles each ASCII character's terminal column width.
        assert_eq!(visible_text_len("[font=wide]ABC[/font]"), 6);
        let trunc = truncate_to_width("[font=wide]ABCD[/font]", 4);
        assert_eq!(strip_bbcode(&trunc), "ＡＢ");
        let trunc_odd = truncate_to_width("[font=wide]ABCD[/font]", 3);
        assert_eq!(strip_bbcode(&trunc_odd), "Ａ");

        // Flip reverses both characters and nested styled spans.
        let flip_spans =
            parse_bbcode_spans("[font=flip]Hello [b]World[/b]![/font]", Style::default());
        let flip_text: String = flip_spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(flip_text, "¡pןɹoM oןןǝH");
        assert!(flip_spans[1].style.add_modifier.contains(Modifier::BOLD));

        // Truncating flip keeps the leading visual characters.
        let trunc_flip = truncate_to_width("[font=flip]Hello World[/font]", 5);
        assert_eq!(strip_bbcode(&trunc_flip), "pןɹoM");

        // Mismatched [/font] closes the font layer without popping inner [b].
        let mismatch = parse_bbcode_spans("[font=wide][b]Hi[/font]Bye[/b]", Style::default());
        assert_eq!(mismatch[0].content, "Ｈｉ");
        assert!(mismatch[0].style.add_modifier.contains(Modifier::BOLD));
        assert_eq!(mismatch[1].content, "Bye");
        assert!(mismatch[1].style.add_modifier.contains(Modifier::BOLD));

        // Disabling Unicode fonts via override falls back cleanly to ASCII while stripping tags.
        crate::unicode_font::set_unicode_fonts_override(Some(false));
        assert_eq!(strip_bbcode("[font=fraktur]Plain[/font]"), "Plain");
    }

    #[test]
    fn test_bbcode_spinner_tags_and_detection() {
        assert_eq!(
            parse_bbcode_spinner_tag("spinner"),
            Some(SpinnerStyle::Braille)
        );
        assert_eq!(
            parse_bbcode_spinner_tag("spinner=clock"),
            Some(SpinnerStyle::Clock)
        );
        assert_eq!(
            parse_bbcode_spinner_tag("spinner style=\"moon\""),
            Some(SpinnerStyle::Moon)
        );
        assert_eq!(parse_bbcode_spinner_tag("spinner=nonexistent"), None);
        assert!(contains_spinner_markup("Working [spinner=arc] now"));
        assert!(contains_spinner_markup("<spinner style=\"dots\" />"));
        assert!(!contains_spinner_markup("Plain [b]text[/b]"));
        assert!(!contains_spinner_markup("[spinners] and <spinners>"));

        let stripped = strip_bbcode("[spinner=ascii]Loading[/spinner]");
        assert!(
            stripped.ends_with(" Loading"),
            "expected spinner frame + space + Loading, got {stripped:?}"
        );
        assert!(SpinnerStyle::Ascii
            .frames()
            .iter()
            .any(|f| stripped.starts_with(f)));

        // Closing punctuation after [spinner] must not get an extra space.
        let parens = strip_bbcode("([spinner=ascii])");
        assert_eq!(parens.len(), 3, "expected no stray space: {parens:?}");

        // truncate_to_width accounts for spinner width and never corrupts font_stack.
        let trunc = truncate_to_width("[spinner=bounce]Hello", 6);
        assert_eq!(trunc, "[spinner=bounce]");
        let trunc_font = truncate_to_width("[font=wide][spinner=ascii]AB[/font]", 3);
        assert!(trunc_font.starts_with("[font=wide][spinner=ascii]"));
    }
}

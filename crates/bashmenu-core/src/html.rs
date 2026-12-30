//! Zero-dependency semantic HTML tokenizer and layout attribute helpers.
//!
//! Shared by `bmpager` (read-only Markdown/HTML rendering and anchor indexing)
//! and `[IMH]` Interactive Markdown/HTML documents (`bashmenu-core` / `bashmenu-tui`).

/// Logical or physical horizontal text/block alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    /// Leading edge (`Left` in LTR, `Right` in RTL).
    #[default]
    Start,
    /// Trailing edge (`Right` in LTR, `Left` in RTL).
    End,
    /// Physical left alignment.
    Left,
    /// Physical horizontal centering.
    Center,
    /// Physical right alignment.
    Right,
}

/// Vertical content alignment within a container cell or box (`valign="top|middle|bottom"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VAlign {
    /// Flush to the top edge (default).
    #[default]
    Top,
    /// Vertically centered (`middle` or `center`).
    Middle,
    /// Flush to the bottom edge.
    Bottom,
}

/// Computes the vertical row offset for placing `content` rows inside `available` rows.
pub const fn valign_offset(valign: VAlign, available: u16, content: u16) -> u16 {
    let slack = available.saturating_sub(content);
    match valign {
        VAlign::Top => 0,
        VAlign::Middle => slack / 2,
        VAlign::Bottom => slack,
    }
}

/// Text and layout reading direction (`dir="ltr"` / `dir="rtl"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextDir {
    /// Left-to-right reading direction (default).
    #[default]
    Ltr,
    /// Right-to-left reading direction.
    Rtl,
}

/// Physical horizontal alignment after resolving [`Align`] against [`TextDir`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResolvedAlign {
    /// Flush left.
    #[default]
    Left,
    /// Horizontally centered.
    Center,
    /// Flush right.
    Right,
}

/// Resolves logical/physical [`Align`] against an active [`TextDir`].
pub fn resolve_align(align: Align, dir: TextDir) -> ResolvedAlign {
    match align {
        Align::Left => ResolvedAlign::Left,
        Align::Center => ResolvedAlign::Center,
        Align::Right => ResolvedAlign::Right,
        Align::Start => match dir {
            TextDir::Ltr => ResolvedAlign::Left,
            TextDir::Rtl => ResolvedAlign::Right,
        },
        Align::End => match dir {
            TextDir::Ltr => ResolvedAlign::Right,
            TextDir::Rtl => ResolvedAlign::Left,
        },
    }
}

/// A single lexical token emitted by [`tokenize_html`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HtmlToken {
    /// Opening tag (e.g. `<a id="top" href="#intro">` or `<br/>`).
    StartTag {
        /// Lowercased HTML tag name (e.g. `"a"`, `"table"`, `"br"`).
        name: String,
        /// Ordered `(lowercase_name, decoded_value)` attribute pairs.
        attrs: Vec<(String, String)>,
        /// Whether the tag ended with `/>` or is an HTML void element.
        self_closing: bool,
    },
    /// Closing tag (e.g. `</a>`, `</table>`).
    EndTag {
        /// Lowercased HTML tag name.
        name: String,
    },
    /// Plain text run with basic HTML entities decoded.
    Text(String),
    /// HTML comment (`<!-- ... -->`).
    Comment(String),
}

/// Returns `true` if `tag` is an HTML void element that never takes a closing tag.
pub fn is_void_html_tag(tag: &str) -> bool {
    matches!(
        tag,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

/// Looks up an HTML attribute value by case-insensitive key name.
pub fn html_attr<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v.as_str())
}

/// Extracts an anchor identifier from HTML attributes (`id="..."` or `name="..."`).
pub fn extract_html_id(attrs: &[(String, String)]) -> Option<&str> {
    html_attr(attrs, "id")
        .or_else(|| html_attr(attrs, "name"))
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Parses an [`Align`] from `align="..."` or inline `style="text-align: ..."`.
pub fn extract_html_align(attrs: &[(String, String)]) -> Option<Align> {
    if let Some(val) = html_attr(attrs, "align") {
        if let Some(a) = parse_align_value(val) {
            return Some(a);
        }
    }
    if let Some(style) = html_attr(attrs, "style") {
        for decl in style.split(';') {
            if let Some((prop, val)) = decl.split_once(':') {
                if prop.trim().eq_ignore_ascii_case("text-align") {
                    if let Some(a) = parse_align_value(val) {
                        return Some(a);
                    }
                }
            }
        }
    }
    None
}

/// Parses a single alignment keyword (`left`, `center`, `right`, `start`, `end`).
pub fn parse_align_value(raw: &str) -> Option<Align> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "left" => Some(Align::Left),
        "center" | "middle" => Some(Align::Center),
        "right" => Some(Align::Right),
        "start" => Some(Align::Start),
        "end" => Some(Align::End),
        _ => None,
    }
}

/// Parses a [`VAlign`] from `valign="..."` or inline `style="vertical-align: ..."`.
pub fn extract_html_valign(attrs: &[(String, String)]) -> Option<VAlign> {
    if let Some(val) = html_attr(attrs, "valign") {
        if let Some(v) = parse_valign_value(val) {
            return Some(v);
        }
    }
    if let Some(style) = html_attr(attrs, "style") {
        for decl in style.split(';') {
            if let Some((prop, val)) = decl.split_once(':') {
                if prop.trim().eq_ignore_ascii_case("vertical-align") {
                    if let Some(v) = parse_valign_value(val) {
                        return Some(v);
                    }
                }
            }
        }
    }
    None
}

/// Parses a single vertical alignment keyword (`top`, `middle`, `center`, `bottom`).
pub fn parse_valign_value(raw: &str) -> Option<VAlign> {
    let s = raw.trim();
    if s.eq_ignore_ascii_case("top") {
        Some(VAlign::Top)
    } else if s.eq_ignore_ascii_case("middle") || s.eq_ignore_ascii_case("center") {
        Some(VAlign::Middle)
    } else if s.eq_ignore_ascii_case("bottom") {
        Some(VAlign::Bottom)
    } else {
        None
    }
}

/// Parses a [`TextDir`] from `dir="ltr"` or `dir="rtl"`.
pub fn extract_html_dir(attrs: &[(String, String)]) -> Option<TextDir> {
    match html_attr(attrs, "dir")?
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "ltr" => Some(TextDir::Ltr),
        "rtl" => Some(TextDir::Rtl),
        _ => None,
    }
}

/// Computes a GitHub-style anchor slug for a Markdown/HTML heading string.
///
/// Lowercases ASCII letters, keeps alphanumerics, `-`, and `_`, converts
/// spaces to `-`, and strips other punctuation.
pub fn slugify_heading(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.trim().chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
        } else if ch == ' ' || ch == '-' || ch == '_' {
            out.push(if ch == ' ' { '-' } else { ch });
        }
    }
    out
}

/// Decodes common named and numeric HTML character references.
pub fn decode_html_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            if let Some(semi_rel) = input[i + 1..].find(';') {
                if semi_rel > 0 && semi_rel <= 12 {
                    let entity = &input[i + 1..i + 1 + semi_rel];
                    if let Some(decoded) = decode_single_entity(entity) {
                        out.push_str(&decoded);
                        i += semi_rel + 2;
                        continue;
                    }
                }
            }
        }
        let ch = input[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Decodes a single entity body (between `&` and `;`).
fn decode_single_entity(entity: &str) -> Option<String> {
    match entity {
        "amp" => Some("&".to_string()),
        "lt" => Some("<".to_string()),
        "gt" => Some(">".to_string()),
        "quot" => Some("\"".to_string()),
        "apos" => Some("'".to_string()),
        "nbsp" => Some(" ".to_string()),
        "ndash" => Some("–".to_string()),
        "mdash" => Some("—".to_string()),
        "hellip" => Some("…".to_string()),
        "copy" => Some("©".to_string()),
        "reg" => Some("®".to_string()),
        "trade" => Some("™".to_string()),
        "larr" => Some("←".to_string()),
        "rarr" => Some("→".to_string()),
        "uarr" => Some("↑".to_string()),
        "darr" => Some("↓".to_string()),
        _ if entity.starts_with("#x") || entity.starts_with("#X") => {
            u32::from_str_radix(&entity[2..], 16)
                .ok()
                .and_then(char::from_u32)
                .map(|c| c.to_string())
        }
        _ if entity.starts_with('#') => entity[1..]
            .parse::<u32>()
            .ok()
            .and_then(char::from_u32)
            .map(|c| c.to_string()),
        _ => None,
    }
}

/// Tokenizes an HTML snippet or document into [`HtmlToken`] items.
///
/// Tolerant of malformed markup (unclosed tags, unquoted attribute values,
/// stray `<` characters in prose) and zero-allocation outside token buffers.
pub fn tokenize_html(input: &str) -> Vec<HtmlToken> {
    let mut tokens = Vec::new();
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut pos = 0;

    while pos < len {
        if bytes[pos] == b'<' {
            // 1. HTML comment: <!-- ... -->
            if input[pos..].starts_with("<!--") {
                if let Some(end_rel) = input[pos + 4..].find("-->") {
                    let body = &input[pos + 4..pos + 4 + end_rel];
                    tokens.push(HtmlToken::Comment(body.to_string()));
                    pos += 4 + end_rel + 3;
                    continue;
                } else {
                    tokens.push(HtmlToken::Comment(input[pos + 4..].to_string()));
                    break;
                }
            }

            // 2. DOCTYPE or processing instruction: <!...> / <?...>
            if pos + 1 < len && (bytes[pos + 1] == b'!' || bytes[pos + 1] == b'?') {
                if let Some(gt_rel) = find_tag_close(&input[pos + 1..]) {
                    pos += 1 + gt_rel + 1;
                    continue;
                }
            }

            // 3. Closing tag: </name>
            if pos + 1 < len && bytes[pos + 1] == b'/' {
                if let Some(gt_rel) = input[pos + 2..].find('>') {
                    let raw_name = input[pos + 2..pos + 2 + gt_rel].trim();
                    if is_valid_tag_name(raw_name) {
                        tokens.push(HtmlToken::EndTag {
                            name: raw_name.to_ascii_lowercase(),
                        });
                        pos += 2 + gt_rel + 1;
                        continue;
                    }
                }
            }

            // 4. Opening tag: <name attr="val" ...>
            if pos + 1 < len && bytes[pos + 1].is_ascii_alphabetic() {
                if let Some(gt_rel) = find_tag_close(&input[pos + 1..]) {
                    let inside = &input[pos + 1..pos + 1 + gt_rel];
                    if let Some((name, attrs, explicit_self_close)) = parse_start_tag(inside) {
                        let self_closing = explicit_self_close || is_void_html_tag(&name);
                        tokens.push(HtmlToken::StartTag {
                            name,
                            attrs,
                            self_closing,
                        });
                        pos += 1 + gt_rel + 1;
                        continue;
                    }
                }
            }

            // Stray `<` not forming a valid tag -> treat as literal text.
            push_text_token(&mut tokens, "<");
            pos += 1;
        } else {
            let next_lt = input[pos..].find('<').map(|r| pos + r).unwrap_or(len);
            let decoded = decode_html_entities(&input[pos..next_lt]);
            push_text_token(&mut tokens, &decoded);
            pos = next_lt;
        }
    }

    tokens
}

/// Appends text to the previous [`HtmlToken::Text`] or pushes a new one.
fn push_text_token(tokens: &mut Vec<HtmlToken>, text: &str) {
    if text.is_empty() {
        return;
    }
    if let Some(HtmlToken::Text(prev)) = tokens.last_mut() {
        prev.push_str(text);
    } else {
        tokens.push(HtmlToken::Text(text.to_string()));
    }
}

/// Finds the closing `>` of a tag while respecting quoted attribute strings.
fn find_tag_close(s: &str) -> Option<usize> {
    let mut quote: Option<u8> = None;
    for (i, b) in s.bytes().enumerate() {
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return Some(i),
            None => {}
        }
    }
    None
}

/// Returns `true` if `s` is a valid HTML tag name (ASCII alphanumeric / `-`).
fn is_valid_tag_name(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b':')
}

/// Parsed opening tag components (`name`, `attrs`, `explicit_self_closing`).
type ParsedStartTag = (String, Vec<(String, String)>, bool);

/// Parses the interior of an opening tag (`name attr="val" ... /`).
fn parse_start_tag(inside: &str) -> Option<ParsedStartTag> {
    let trimmed = inside.trim();
    let (body, self_closing) = if let Some(stripped) = trimmed.strip_suffix('/') {
        (stripped.trim_end(), true)
    } else {
        (trimmed, false)
    };

    let bytes = body.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    // Parse tag name
    while i < len && !bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    let raw_name = &body[..i];
    if !is_valid_tag_name(raw_name) {
        return None;
    }
    let name = raw_name.to_ascii_lowercase();
    let mut attrs = Vec::new();

    // Parse attributes
    while i < len {
        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= len {
            break;
        }
        let key_start = i;
        while i < len && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' {
            i += 1;
        }
        let key = body[key_start..i].to_ascii_lowercase();
        if key.is_empty() {
            i += 1;
            continue;
        }
        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let val = if i < len && bytes[i] == b'=' {
            i += 1;
            while i < len && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < len && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let q = bytes[i];
                i += 1;
                let val_start = i;
                while i < len && bytes[i] != q {
                    i += 1;
                }
                let raw_val = &body[val_start..i];
                if i < len {
                    i += 1;
                }
                decode_html_entities(raw_val)
            } else {
                let val_start = i;
                while i < len && !bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                decode_html_entities(&body[val_start..i])
            }
        } else {
            // Boolean attribute (e.g. `checked`, `disabled`)
            String::new()
        };
        attrs.push((key, val));
    }

    Some((name, attrs, self_closing))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tokenize_anchor_and_formatting() {
        let tokens = tokenize_html(r#"<a id="custom-target"></a>Hello <b>World &amp; Friends</b>"#);
        assert_eq!(
            tokens,
            vec![
                HtmlToken::StartTag {
                    name: "a".to_string(),
                    attrs: vec![("id".to_string(), "custom-target".to_string())],
                    self_closing: false,
                },
                HtmlToken::EndTag {
                    name: "a".to_string(),
                },
                HtmlToken::Text("Hello ".to_string()),
                HtmlToken::StartTag {
                    name: "b".to_string(),
                    attrs: vec![],
                    self_closing: false,
                },
                HtmlToken::Text("World & Friends".to_string()),
                HtmlToken::EndTag {
                    name: "b".to_string(),
                },
            ]
        );
    }

    #[test]
    fn test_extract_id_align_and_dir() {
        let tokens =
            tokenize_html(r#"<div id="sec1" style="color: red; text-align: right" dir="rtl">"#);
        if let HtmlToken::StartTag { attrs, .. } = &tokens[0] {
            assert_eq!(extract_html_id(attrs), Some("sec1"));
            assert_eq!(extract_html_align(attrs), Some(Align::Right));
            assert_eq!(extract_html_dir(attrs), Some(TextDir::Rtl));
        } else {
            panic!("expected StartTag");
        }
        assert_eq!(
            resolve_align(Align::Start, TextDir::Ltr),
            ResolvedAlign::Left
        );
        assert_eq!(
            resolve_align(Align::Start, TextDir::Rtl),
            ResolvedAlign::Right
        );
        assert_eq!(resolve_align(Align::End, TextDir::Rtl), ResolvedAlign::Left);
    }

    #[test]
    fn test_decode_entities_and_slugify() {
        assert_eq!(
            decode_html_entities("A &lt; B &amp; &#39;C&#39; &#x27;D&#x27;"),
            "A < B & 'C' 'D'"
        );
        assert_eq!(
            slugify_heading("6.5 Interactive Markdown/HTML (IMH)"),
            "65-interactive-markdownhtml-imh"
        );
    }

    #[test]
    fn test_stray_angle_brackets_and_comments() {
        let tokens = tokenize_html("if a < b <!-- hidden --> then <br>");
        assert_eq!(
            tokens,
            vec![
                HtmlToken::Text("if a < b ".to_string()),
                HtmlToken::Comment(" hidden ".to_string()),
                HtmlToken::Text(" then ".to_string()),
                HtmlToken::StartTag {
                    name: "br".to_string(),
                    attrs: vec![],
                    self_closing: true,
                },
            ]
        );
    }

    #[test]
    fn test_valign_parsing_and_offset() {
        assert_eq!(parse_valign_value("top"), Some(VAlign::Top));
        assert_eq!(parse_valign_value("MIDDLE"), Some(VAlign::Middle));
        assert_eq!(parse_valign_value(" center "), Some(VAlign::Middle));
        assert_eq!(parse_valign_value("Bottom"), Some(VAlign::Bottom));
        assert_eq!(parse_valign_value("invalid"), None);

        let attr_valign = vec![("valign".to_string(), "bottom".to_string())];
        assert_eq!(extract_html_valign(&attr_valign), Some(VAlign::Bottom));
        let style_valign = vec![(
            "style".to_string(),
            "color: red; vertical-align: middle".to_string(),
        )];
        assert_eq!(extract_html_valign(&style_valign), Some(VAlign::Middle));

        assert_eq!(valign_offset(VAlign::Top, 10, 4), 0);
        assert_eq!(valign_offset(VAlign::Middle, 10, 4), 3);
        assert_eq!(valign_offset(VAlign::Bottom, 10, 4), 6);
        // Saturates cleanly when content exceeds available rows
        assert_eq!(valign_offset(VAlign::Middle, 3, 10), 0);
        assert_eq!(valign_offset(VAlign::Bottom, 3, 10), 0);
    }
}

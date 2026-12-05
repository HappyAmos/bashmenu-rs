//! Shared `syntect`-backed syntax highlighting engine for `bashedit` and `bmpager`.
//!
//! Separates language grammar tokenization (TextMate / `.sublime-syntax` scopes)
//! from theme coloring (`bashmenu.themes` `syntax` activity tokens).

use crate::config::get_user_config_dir;
use std::path::Path;
use std::str::FromStr;
use std::sync::OnceLock;
pub use syntect::parsing::SyntaxReference;
use syntect::parsing::{ParseState, Scope, ScopeStack, ScopeStackOp, SyntaxSet};

/// Number of lines between cached `ParseState` checkpoints.
const CHECKPOINT_STRIDE: usize = 32;
/// Skip syntax highlighting for extremely large files to keep TUI rendering responsive.
pub const MAX_HIGHLIGHT_LINES: usize = 50_000;
/// Skip syntax highlighting on single lines exceeding this byte length (e.g. minified blobs).
pub const MAX_HIGHLIGHT_LINE_BYTES: usize = 2_048;

/// Canonical semantic syntax token mapped onto `bashmenu.themes` `syntax:` keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SyntaxToken {
    /// Unstyled / default text.
    Plain,
    /// Line or block comments.
    Comment,
    /// Language keywords and control flow.
    Keyword,
    /// Types, structs, traits, enums, classes.
    TypeName,
    /// Function and method names / calls.
    Function,
    /// String and character literals.
    String,
    /// Numeric literals.
    Number,
    /// Built-in constants, booleans, escape sequences.
    Constant,
    /// Variables, parameters, identifiers.
    Variable,
    /// Operators (`+`, `->`, `&&`, etc.).
    Operator,
    /// Attributes, decorators, macros, HTML/XML tags.
    Attribute,
    /// Markdown / markup level-1 headings (and generic headings).
    Heading,
    /// Markdown / markup level-2 headings.
    Heading2,
    /// Markdown / markup level-3+ headings.
    Heading3,
    /// Markdown bold/italic emphasis.
    Emphasis,
    /// Markdown inline code / fenced code.
    Code,
    /// Markdown / markup hyperlinks and URLs.
    Link,
    /// Markdown blockquotes.
    Quote,
    /// Punctuation, brackets, delimiters.
    Punctuation,
}

impl SyntaxToken {
    /// Returns the corresponding `syntax` token key in `bashmenu.themes`, or `None` for `Plain`.
    pub fn theme_key(self) -> Option<&'static str> {
        match self {
            Self::Plain => None,
            Self::Comment => Some("comment"),
            Self::Keyword => Some("keyword"),
            Self::TypeName => Some("type_name"),
            Self::Function => Some("function"),
            Self::String => Some("string"),
            Self::Number => Some("number"),
            Self::Constant => Some("constant"),
            Self::Variable => Some("variable"),
            Self::Operator => Some("operator"),
            Self::Attribute => Some("attribute"),
            Self::Heading => Some("heading"),
            Self::Heading2 => Some("heading_2"),
            Self::Heading3 => Some("heading_3"),
            Self::Emphasis => Some("emphasis"),
            Self::Code => Some("code"),
            Self::Link => Some("link"),
            Self::Quote => Some("quote"),
            Self::Punctuation => Some("punctuation"),
        }
    }
}

/// A highlighted byte span within a single logical line (excluding trailing newline).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxSpan {
    /// Inclusive start byte offset in the line.
    pub start: usize,
    /// Exclusive end byte offset in the line.
    pub end: usize,
    /// Semantic token class.
    pub token: SyntaxToken,
    /// Hint to render bold (e.g. keywords, Markdown headings/strong).
    pub bold: bool,
    /// Hint to render italic (e.g. comments, Markdown emphasis/quotes).
    pub italic: bool,
    /// Hint to render underlined (e.g. Markdown links).
    pub underline: bool,
    /// Hint to render dim (e.g. comments, punctuation).
    pub dim: bool,
}

/// Returns the process-global `SyntaxSet` containing all bundled default syntaxes plus
/// any custom `.sublime-syntax` files placed in `<user_config_dir>/syntaxes/`.
pub fn global_syntax_set() -> &'static SyntaxSet {
    static SYNTAX_SET: OnceLock<SyntaxSet> = OnceLock::new();
    SYNTAX_SET.get_or_init(|| {
        let base = SyntaxSet::load_defaults_newlines();
        let user_dir = get_user_config_dir().join("syntaxes");
        if user_dir.is_dir() {
            let mut builder = base.into_builder();
            if builder.add_from_folder(&user_dir, true).is_ok() {
                return builder.build();
            }
            // Fall back cleanly if a user syntax file failed to compile
            return SyntaxSet::load_defaults_newlines();
        }
        base
    })
}

/// Resolves a `SyntaxReference` from an explicit language name/extension, file path,
/// or first-line shebang. Returns `None` for plain text or `"none"`/`"plain"`.
pub fn detect_syntax(
    path: Option<&Path>,
    first_line: Option<&str>,
    explicit: Option<&str>,
) -> Option<&'static SyntaxReference> {
    let ss = global_syntax_set();

    // 1. Explicit override (e.g., `--syntax rust`, `--syntax md`, `--syntax plain`)
    if let Some(raw) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        let lower = raw.to_ascii_lowercase();
        if matches!(lower.as_str(), "plain" | "none" | "off" | "text" | "txt") {
            return None;
        }
        if let Some(syn) = find_by_token_or_alias(ss, &lower) {
            return Some(syn);
        }
        return ss
            .find_syntax_by_token(raw)
            .or_else(|| ss.find_syntax_by_name(raw))
            .or_else(|| ss.find_syntax_by_extension(raw));
    }

    // 2. File name / extension
    if let Some(p) = path {
        if let Some(file_name) = p.file_name().and_then(|n| n.to_str()) {
            let lower_name = file_name.to_ascii_lowercase();
            // BashMenu YAML-formatted config/menu/theme files
            if lower_name.ends_with(".mnu")
                || lower_name.ends_with(".themes")
                || lower_name == "bashmenu.mnu"
                || lower_name == "bashmenu.themes"
            {
                if let Some(yaml) = ss.find_syntax_by_extension("yml") {
                    return Some(yaml);
                }
            }
            if let Some(syn) = ss.find_syntax_by_extension(file_name) {
                return Some(syn);
            }
        }
        if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
            let lower_ext = ext.to_ascii_lowercase();
            if lower_ext == "txt" {
                return None;
            }
            if let Some(syn) = find_by_token_or_alias(ss, &lower_ext) {
                return Some(syn);
            }
            if let Some(syn) = ss.find_syntax_by_extension(ext) {
                return Some(syn);
            }
        }
    }

    // 3. First-line shebang (including BashMenu interactive Markdown shebang)
    if let Some(line) = first_line {
        let trimmed = line.trim();
        if trimmed.starts_with("#!")
            && trimmed.contains("bashmenu")
            && trimmed.contains("imarkdown")
        {
            if let Some(md) = ss.find_syntax_by_extension("md") {
                return Some(md);
            }
        }
        if let Some(syn) = ss.find_syntax_by_first_line(line) {
            if syn.name != "Plain Text" {
                return Some(syn);
            }
        }
    }

    None
}

fn find_by_token_or_alias<'a>(ss: &'a SyntaxSet, lower: &str) -> Option<&'a SyntaxReference> {
    let lower = lower.strip_prefix("bashmenu-").unwrap_or(lower);
    let ext = match lower {
        "md" | "markdown" | "imarkdown" => "md",
        "rs" | "rust" => "rs",
        "js" | "javascript" | "node" | "mjs" | "cjs" => "js",
        "ts" | "typescript" | "tsx" => "js",
        "sh" | "bash" | "zsh" | "fish" | "shell" => "sh",
        "yml" | "yaml" | "mnu" | "themes" => "yml",
        "json" | "jsonc" => "json",
        "toml" => "toml",
        "py" | "python" | "python3" => "py",
        "pl" | "perl" => "pl",
        "php" => "php",
        "rb" | "ruby" => "rb",
        "lua" => "lua",
        "go" | "golang" => "go",
        "c" | "h" => "c",
        "cpp" | "cc" | "cxx" | "hpp" | "c++" => "cpp",
        "html" | "htm" => "html",
        "css" => "css",
        "xml" | "svg" => "xml",
        "sql" => "sql",
        "diff" | "patch" => "diff",
        "ini" | "cfg" | "conf" => "ini",
        "makefile" | "mk" => "Makefile",
        _ => return ss.find_syntax_by_token(lower),
    };
    ss.find_syntax_by_extension(ext)
        .or_else(|| ss.find_syntax_by_token(lower))
}

struct ScopePrefixes {
    comment: Scope,
    markup_heading: Scope,
    markup_raw: Scope,
    markup_inline_raw: Scope,
    markup_fenced_code: Scope,
    markup_underline_link: Scope,
    meta_link: Scope,
    markup_quote: Scope,
    markup_bold: Scope,
    markup_italic: Scope,
    markup_list: Scope,
    string: Scope,
    constant_numeric: Scope,
    constant: Scope,
    keyword_operator: Scope,
    storage_type_primitive: Scope,
    storage_type_builtin: Scope,
    entity_name_type: Scope,
    entity_name_struct: Scope,
    entity_name_enum: Scope,
    entity_name_trait: Scope,
    entity_name_class: Scope,
    support_type: Scope,
    keyword: Scope,
    storage: Scope,
    entity_name_function: Scope,
    support_function: Scope,
    variable_function: Scope,
    meta_function_call: Scope,
    meta_annotation: Scope,
    meta_attribute: Scope,
    entity_other_attr: Scope,
    entity_name_tag: Scope,
    support_macro: Scope,
    variable: Scope,
    punctuation: Scope,
}

fn scope_prefixes() -> &'static ScopePrefixes {
    static PREFIXES: OnceLock<ScopePrefixes> = OnceLock::new();
    PREFIXES.get_or_init(|| {
        let s = |name: &str| Scope::from_str(name).expect("valid static TextMate scope");
        ScopePrefixes {
            comment: s("comment"),
            markup_heading: s("markup.heading"),
            markup_raw: s("markup.raw"),
            markup_inline_raw: s("markup.inline.raw"),
            markup_fenced_code: s("markup.fenced_code"),
            markup_underline_link: s("markup.underline.link"),
            meta_link: s("meta.link"),
            markup_quote: s("markup.quote"),
            markup_bold: s("markup.bold"),
            markup_italic: s("markup.italic"),
            markup_list: s("markup.list"),
            string: s("string"),
            constant_numeric: s("constant.numeric"),
            constant: s("constant"),
            keyword_operator: s("keyword.operator"),
            storage_type_primitive: s("storage.type.primitive"),
            storage_type_builtin: s("storage.type.built-in"),
            entity_name_type: s("entity.name.type"),
            entity_name_struct: s("entity.name.struct"),
            entity_name_enum: s("entity.name.enum"),
            entity_name_trait: s("entity.name.trait"),
            entity_name_class: s("entity.name.class"),
            support_type: s("support.type"),
            keyword: s("keyword"),
            storage: s("storage"),
            entity_name_function: s("entity.name.function"),
            support_function: s("support.function"),
            variable_function: s("variable.function"),
            meta_function_call: s("meta.function-call"),
            meta_annotation: s("meta.annotation"),
            meta_attribute: s("meta.attribute"),
            entity_other_attr: s("entity.other.attribute-name"),
            entity_name_tag: s("entity.name.tag"),
            support_macro: s("support.macro"),
            variable: s("variable"),
            punctuation: s("punctuation"),
        }
    })
}

/// Classifies a `syntect` `ScopeStack` into a canonical `SyntaxToken` and text modifiers
/// without heap allocations.
pub fn classify_scope_stack(stack: &ScopeStack) -> (SyntaxToken, bool, bool, bool, bool) {
    let p = scope_prefixes();
    let mut bold = false;
    let mut italic = false;
    let mut underline = false;
    let mut dim = false;
    let mut best: Option<SyntaxToken> = None;

    // Walk from innermost (most specific) to outermost scope using pre-interned Scope prefixes.
    for &scope in stack.as_slice().iter().rev() {
        if p.markup_bold.is_prefix_of(scope) {
            bold = true;
        }
        if p.markup_italic.is_prefix_of(scope) {
            italic = true;
        }
        if p.markup_underline_link.is_prefix_of(scope) || p.meta_link.is_prefix_of(scope) {
            underline = true;
        }

        if best.is_some() {
            continue;
        }

        if p.comment.is_prefix_of(scope) {
            best = Some(SyntaxToken::Comment);
            italic = true;
            dim = true;
        } else if p.markup_heading.is_prefix_of(scope) {
            best = Some(SyntaxToken::Heading);
            bold = true;
        } else if p.markup_raw.is_prefix_of(scope)
            || p.markup_inline_raw.is_prefix_of(scope)
            || p.markup_fenced_code.is_prefix_of(scope)
        {
            best = Some(SyntaxToken::Code);
        } else if p.markup_underline_link.is_prefix_of(scope) || p.meta_link.is_prefix_of(scope) {
            best = Some(SyntaxToken::Link);
            underline = true;
        } else if p.markup_quote.is_prefix_of(scope) {
            best = Some(SyntaxToken::Quote);
            italic = true;
        } else if p.markup_bold.is_prefix_of(scope) || p.markup_italic.is_prefix_of(scope) {
            best = Some(SyntaxToken::Emphasis);
        } else if p.markup_list.is_prefix_of(scope) {
            best = Some(SyntaxToken::Keyword);
            bold = true;
        } else if p.string.is_prefix_of(scope) {
            best = Some(SyntaxToken::String);
        } else if p.constant_numeric.is_prefix_of(scope) {
            best = Some(SyntaxToken::Number);
        } else if p.constant.is_prefix_of(scope) {
            best = Some(SyntaxToken::Constant);
        } else if p.keyword_operator.is_prefix_of(scope) {
            best = Some(SyntaxToken::Operator);
        } else if p.storage_type_primitive.is_prefix_of(scope)
            || p.storage_type_builtin.is_prefix_of(scope)
            || p.entity_name_type.is_prefix_of(scope)
            || p.entity_name_struct.is_prefix_of(scope)
            || p.entity_name_enum.is_prefix_of(scope)
            || p.entity_name_trait.is_prefix_of(scope)
            || p.entity_name_class.is_prefix_of(scope)
            || p.support_type.is_prefix_of(scope)
        {
            best = Some(SyntaxToken::TypeName);
        } else if p.keyword.is_prefix_of(scope) || p.storage.is_prefix_of(scope) {
            best = Some(SyntaxToken::Keyword);
            bold = true;
        } else if p.entity_name_function.is_prefix_of(scope)
            || p.support_function.is_prefix_of(scope)
            || p.variable_function.is_prefix_of(scope)
            || p.meta_function_call.is_prefix_of(scope)
        {
            best = Some(SyntaxToken::Function);
        } else if p.meta_annotation.is_prefix_of(scope)
            || p.meta_attribute.is_prefix_of(scope)
            || p.entity_other_attr.is_prefix_of(scope)
            || p.entity_name_tag.is_prefix_of(scope)
            || p.support_macro.is_prefix_of(scope)
        {
            best = Some(SyntaxToken::Attribute);
        } else if p.variable.is_prefix_of(scope) {
            best = Some(SyntaxToken::Variable);
        } else if p.punctuation.is_prefix_of(scope) {
            best = Some(SyntaxToken::Punctuation);
        }
    }

    (
        best.unwrap_or(SyntaxToken::Plain),
        bold,
        italic,
        underline,
        dim,
    )
}

/// Converts `syntect` parse ops for a single line into contiguous `SyntaxSpan` slices.
fn ops_to_spans(
    line_len: usize,
    ops: &[(usize, ScopeStackOp)],
    scope_stack: &mut ScopeStack,
) -> Vec<SyntaxSpan> {
    let mut spans = Vec::new();
    let mut prev_idx = 0usize;

    for (idx, op) in ops {
        let clamped = (*idx).min(line_len);
        if clamped > prev_idx {
            let (token, bold, italic, underline, dim) = classify_scope_stack(scope_stack);
            push_or_merge_span(
                &mut spans,
                SyntaxSpan {
                    start: prev_idx,
                    end: clamped,
                    token,
                    bold,
                    italic,
                    underline,
                    dim,
                },
            );
            prev_idx = clamped;
        }
        let _ = scope_stack.apply(op);
    }

    if prev_idx < line_len {
        let (token, bold, italic, underline, dim) = classify_scope_stack(scope_stack);
        push_or_merge_span(
            &mut spans,
            SyntaxSpan {
                start: prev_idx,
                end: line_len,
                token,
                bold,
                italic,
                underline,
                dim,
            },
        );
    }

    spans
}

fn push_or_merge_span(spans: &mut Vec<SyntaxSpan>, next: SyntaxSpan) {
    if let Some(last) = spans.last_mut() {
        if last.end == next.start
            && last.token == next.token
            && last.bold == next.bold
            && last.italic == next.italic
            && last.underline == next.underline
            && last.dim == next.dim
        {
            last.end = next.end;
            return;
        }
    }
    spans.push(next);
}

#[derive(Debug, Clone)]
struct MarkdownFenceState {
    fence_char: char,
    fence_len: usize,
    sub_hl: Option<(ParseState, ScopeStack)>,
}

/// Fast O(N) single-pass Markdown line highlighter that delegates fenced code blocks
/// (e.g. ```` ```rust ````, ```` ```bash ````) to `syntect` while avoiding `Markdown.sublime-syntax`
/// regex backtracking on long prose/table lines.
fn highlight_markdown_line(
    line: &str,
    fence: &mut Option<MarkdownFenceState>,
    ss: &'static SyntaxSet,
    scratch: &mut String,
) -> Vec<SyntaxSpan> {
    let line_len = line.len();
    if line_len == 0 {
        return Vec::new();
    }
    let trimmed = line.trim();

    // 1. Inside a fenced code block
    if let Some(ref mut fstate) = fence {
        if trimmed.len() >= fstate.fence_len && trimmed.chars().all(|c| c == fstate.fence_char) {
            *fence = None;
            return vec![SyntaxSpan {
                start: 0,
                end: line_len,
                token: SyntaxToken::Punctuation,
                bold: false,
                italic: false,
                underline: false,
                dim: true,
            }];
        }
        if let Some((ref mut st, ref mut stack)) = fstate.sub_hl {
            if line_len <= MAX_HIGHLIGHT_LINE_BYTES {
                scratch.clear();
                scratch.push_str(line);
                scratch.push('\n');
                if let Ok(ops) = st.parse_line(scratch, ss) {
                    return ops_to_spans(line_len, &ops, stack);
                }
            }
        }
        return vec![SyntaxSpan {
            start: 0,
            end: line_len,
            token: SyntaxToken::Code,
            bold: false,
            italic: false,
            underline: false,
            dim: false,
        }];
    }

    // 2. Opening fenced code block (``` or ~~~)
    if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
        let fence_char = trimmed.chars().next().unwrap_or('`');
        let fence_len = trimmed.chars().take_while(|&c| c == fence_char).count();
        let rest = trimmed[fence_len..].trim();
        let lang = rest
            .split(|c: char| c.is_whitespace() || c == ':')
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let sub_hl = lang
            .and_then(|l| detect_syntax(None, None, Some(l)))
            .filter(|syn| syn.name != "Markdown")
            .map(|syn| (ParseState::new(syn), ScopeStack::new()));
        *fence = Some(MarkdownFenceState {
            fence_char,
            fence_len,
            sub_hl,
        });
        return vec![SyntaxSpan {
            start: 0,
            end: line_len,
            token: SyntaxToken::Punctuation,
            bold: false,
            italic: false,
            underline: false,
            dim: true,
        }];
    }

    // 3. ATX Heading (# .. ######)
    if trimmed.starts_with('#') {
        let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
        if (1..=6).contains(&hashes)
            && (trimmed.len() == hashes || trimmed.as_bytes()[hashes] == b' ')
        {
            let token = match hashes {
                1 => SyntaxToken::Heading,
                2 => SyntaxToken::Heading2,
                _ => SyntaxToken::Heading3,
            };
            return vec![SyntaxSpan {
                start: 0,
                end: line_len,
                token,
                bold: true,
                italic: false,
                underline: false,
                dim: false,
            }];
        }
    }

    // 4. Horizontal rule (---, ***, ___)
    if trimmed.len() >= 3 {
        let first = trimmed.as_bytes()[0];
        if matches!(first, b'-' | b'*' | b'_')
            && trimmed.bytes().all(|b| b == first || b == b' ')
            && trimmed.bytes().filter(|&b| b == first).count() >= 3
        {
            return vec![SyntaxSpan {
                start: 0,
                end: line_len,
                token: SyntaxToken::Punctuation,
                bold: false,
                italic: false,
                underline: false,
                dim: true,
            }];
        }
    }

    // 5. Blockquote (> ...)
    if trimmed.starts_with('>') {
        return vec![SyntaxSpan {
            start: 0,
            end: line_len,
            token: SyntaxToken::Quote,
            bold: false,
            italic: true,
            underline: false,
            dim: false,
        }];
    }

    // 6. Linear O(N) inline Markdown scan (lists, pipes, inline code, bold, italic, links)
    let bytes = line.as_bytes();
    let mut spans = Vec::new();
    let mut i = 0usize;

    // Leading whitespace + unordered/ordered list marker
    while i < line_len && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }
    if i + 1 < line_len && matches!(bytes[i], b'-' | b'*' | b'+') && bytes[i + 1] == b' ' {
        push_or_merge_span(
            &mut spans,
            SyntaxSpan {
                start: i,
                end: i + 1,
                token: SyntaxToken::Keyword,
                bold: true,
                italic: false,
                underline: false,
                dim: false,
            },
        );
        i += 1;
    } else if i < line_len && bytes[i].is_ascii_digit() {
        let num_start = i;
        while i < line_len && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i + 1 < line_len && (bytes[i] == b'.' || bytes[i] == b')') && bytes[i + 1] == b' ' {
            push_or_merge_span(
                &mut spans,
                SyntaxSpan {
                    start: num_start,
                    end: i + 1,
                    token: SyntaxToken::Keyword,
                    bold: true,
                    italic: false,
                    underline: false,
                    dim: false,
                },
            );
            i += 1;
        } else {
            i = num_start;
        }
    }

    while i < line_len {
        let b = bytes[i];
        // Inline code: `...`
        if b == b'`' {
            if let Some(rel_end) = line[i + 1..].find('`') {
                let end = i + 1 + rel_end + 1;
                push_or_merge_span(
                    &mut spans,
                    SyntaxSpan {
                        start: i,
                        end,
                        token: SyntaxToken::Code,
                        bold: false,
                        italic: false,
                        underline: false,
                        dim: false,
                    },
                );
                i = end;
                continue;
            }
        }
        // Bold: **...**
        if b == b'*' && i + 1 < line_len && bytes[i + 1] == b'*' {
            if let Some(rel_end) = line[i + 2..].find("**") {
                if rel_end > 0 {
                    let end = i + 2 + rel_end + 2;
                    push_or_merge_span(
                        &mut spans,
                        SyntaxSpan {
                            start: i,
                            end,
                            token: SyntaxToken::Emphasis,
                            bold: true,
                            italic: false,
                            underline: false,
                            dim: false,
                        },
                    );
                    i = end;
                    continue;
                }
            }
        }
        // Italic: *...*
        if b == b'*' && (i + 1 < line_len && bytes[i + 1] != b' ' && bytes[i + 1] != b'*') {
            if let Some(rel_end) = line[i + 1..].find('*') {
                if rel_end > 0 {
                    let end = i + 1 + rel_end + 1;
                    push_or_merge_span(
                        &mut spans,
                        SyntaxSpan {
                            start: i,
                            end,
                            token: SyntaxToken::Emphasis,
                            bold: false,
                            italic: true,
                            underline: false,
                            dim: false,
                        },
                    );
                    i = end;
                    continue;
                }
            }
        }
        // Markdown link: [text](url)
        if b == b'[' {
            if let Some(close_br) = line[i + 1..].find("](") {
                let url_start = i + 1 + close_br + 2;
                if let Some(close_par) = line[url_start..].find(')') {
                    let end = url_start + close_par + 1;
                    push_or_merge_span(
                        &mut spans,
                        SyntaxSpan {
                            start: i,
                            end,
                            token: SyntaxToken::Link,
                            bold: false,
                            italic: false,
                            underline: true,
                            dim: false,
                        },
                    );
                    i = end;
                    continue;
                }
            }
        }
        // Bare URL: http:// or https://
        if b == b'h' && (line[i..].starts_with("https://") || line[i..].starts_with("http://")) {
            let mut end = i;
            while end < line_len
                && !bytes[end].is_ascii_whitespace()
                && !matches!(bytes[end], b')' | b'>' | b'"' | b'\'')
            {
                end += 1;
            }
            push_or_merge_span(
                &mut spans,
                SyntaxSpan {
                    start: i,
                    end,
                    token: SyntaxToken::Link,
                    bold: false,
                    italic: false,
                    underline: true,
                    dim: false,
                },
            );
            i = end;
            continue;
        }
        // Table pipe separator
        if b == b'|' {
            push_or_merge_span(
                &mut spans,
                SyntaxSpan {
                    start: i,
                    end: i + 1,
                    token: SyntaxToken::Punctuation,
                    bold: false,
                    italic: false,
                    underline: false,
                    dim: true,
                },
            );
            i += 1;
            continue;
        }

        // Advance by one UTF-8 character
        let ch_len = line[i..].chars().next().map_or(1, char::len_utf8);
        i += ch_len;
    }

    spans
}

#[derive(Debug, Clone)]
enum HighlighterBackend {
    Syntect {
        checkpoints: Vec<(ParseState, ScopeStack)>,
        frontier: (ParseState, ScopeStack),
    },
    Markdown {
        checkpoints: Vec<Option<MarkdownFenceState>>,
        frontier: Option<MarkdownFenceState>,
    },
}

/// Incremental, viewport-friendly document highlighter with per-line span caching
/// and periodic `ParseState` checkpoints so scrolling and cursor movement are O(1).
#[derive(Debug, Clone)]
pub struct DocumentHighlighter {
    syntax: &'static SyntaxReference,
    backend: HighlighterBackend,
    /// Cached highlighted spans for the contiguous parsed prefix `0..cached_spans.len()`.
    cached_spans: Vec<Vec<SyntaxSpan>>,
}

impl DocumentHighlighter {
    /// Creates a new highlighter for the given syntax reference.
    pub fn new(syntax: &'static SyntaxReference) -> Self {
        let backend = if syntax.name == "Markdown" {
            HighlighterBackend::Markdown {
                checkpoints: vec![None],
                frontier: None,
            }
        } else {
            let initial = (ParseState::new(syntax), ScopeStack::new());
            HighlighterBackend::Syntect {
                checkpoints: vec![initial.clone()],
                frontier: initial,
            }
        };
        Self {
            syntax,
            backend,
            cached_spans: Vec::new(),
        }
    }

    /// Returns the human-readable language name (e.g. `"Rust"`, `"Markdown"`).
    pub fn syntax_name(&self) -> &'static str {
        &self.syntax.name
    }

    /// Invalidates cached parse checkpoints and line spans from `line_idx` onward after a buffer edit.
    pub fn invalidate_from(&mut self, line_idx: usize) {
        if line_idx >= self.cached_spans.len() {
            return;
        }
        match &mut self.backend {
            HighlighterBackend::Syntect {
                checkpoints,
                frontier,
            } => {
                let cp_idx =
                    (line_idx / CHECKPOINT_STRIDE).min(checkpoints.len().saturating_sub(1));
                let cp_row = cp_idx * CHECKPOINT_STRIDE;
                self.cached_spans.truncate(cp_row);
                checkpoints.truncate(cp_idx + 1);
                if let Some(cp) = checkpoints.get(cp_idx) {
                    *frontier = cp.clone();
                } else {
                    let initial = (ParseState::new(self.syntax), ScopeStack::new());
                    checkpoints.push(initial.clone());
                    *frontier = initial;
                }
            }
            HighlighterBackend::Markdown {
                checkpoints,
                frontier,
            } => {
                let cp_idx =
                    (line_idx / CHECKPOINT_STRIDE).min(checkpoints.len().saturating_sub(1));
                let cp_row = cp_idx * CHECKPOINT_STRIDE;
                self.cached_spans.truncate(cp_row);
                checkpoints.truncate(cp_idx + 1);
                *frontier = checkpoints.get(cp_idx).cloned().flatten();
            }
        }
    }

    /// Ensures all lines up to `end_row_exclusive` are parsed and cached, advancing
    /// incrementally from `self.frontier` (O(1) when already cached).
    pub fn ensure_highlighted(&mut self, lines: &[String], end_row_exclusive: usize) {
        let end = end_row_exclusive.min(lines.len());
        if lines.len() > MAX_HIGHLIGHT_LINES || end <= self.cached_spans.len() {
            return;
        }

        let ss = global_syntax_set();
        let mut cur_row = self.cached_spans.len();
        let mut scratch = String::new();

        match &mut self.backend {
            HighlighterBackend::Syntect {
                checkpoints,
                frontier,
            } => {
                while cur_row < end {
                    let line = &lines[cur_row];
                    let line_len = line.len();

                    let spans = if line_len > MAX_HIGHLIGHT_LINE_BYTES {
                        Vec::new()
                    } else {
                        scratch.clear();
                        scratch.push_str(line);
                        scratch.push('\n');
                        match frontier.0.parse_line(&scratch, ss) {
                            Ok(ops) => ops_to_spans(line_len, &ops, &mut frontier.1),
                            Err(_) => Vec::new(),
                        }
                    };
                    self.cached_spans.push(spans);

                    cur_row += 1;
                    if cur_row.is_multiple_of(CHECKPOINT_STRIDE) {
                        let cp_idx = cur_row / CHECKPOINT_STRIDE;
                        if cp_idx == checkpoints.len() {
                            checkpoints.push(frontier.clone());
                        }
                    }
                }
            }
            HighlighterBackend::Markdown {
                checkpoints,
                frontier,
            } => {
                while cur_row < end {
                    let spans =
                        highlight_markdown_line(&lines[cur_row], frontier, ss, &mut scratch);
                    self.cached_spans.push(spans);

                    cur_row += 1;
                    if cur_row.is_multiple_of(CHECKPOINT_STRIDE) {
                        let cp_idx = cur_row / CHECKPOINT_STRIDE;
                        if cp_idx == checkpoints.len() {
                            checkpoints.push(frontier.clone());
                        }
                    }
                }
            }
        }
    }

    /// Returns cached spans for `row` if already highlighted (zero allocation).
    pub fn cached_line(&self, row: usize) -> Option<&[SyntaxSpan]> {
        self.cached_spans.get(row).map(Vec::as_slice)
    }

    #[cfg(test)]
    fn checkpoint_count(&self) -> usize {
        match &self.backend {
            HighlighterBackend::Syntect { checkpoints, .. } => checkpoints.len(),
            HighlighterBackend::Markdown { checkpoints, .. } => checkpoints.len(),
        }
    }

    /// Highlights `lines[start_row..end_row_exclusive]`, reusing cached line spans
    /// and advancing incrementally from the frontier only for newly visible lines.
    pub fn highlight_lines(
        &mut self,
        lines: &[String],
        start_row: usize,
        end_row_exclusive: usize,
    ) -> Vec<Vec<SyntaxSpan>> {
        let end = end_row_exclusive.min(lines.len());
        if start_row >= end || lines.len() > MAX_HIGHLIGHT_LINES {
            return vec![Vec::new(); end.saturating_sub(start_row)];
        }
        self.ensure_highlighted(lines, end);
        self.cached_spans[start_row..end].to_vec()
    }
}

/// Highlights an entire text buffer line-by-line (convenience helper for `bmpager` & tests).
pub fn highlight_text_lines(text: &str, syntax: &'static SyntaxReference) -> Vec<Vec<SyntaxSpan>> {
    let lines: Vec<String> = text.lines().map(ToOwned::to_owned).collect();
    if lines.is_empty() {
        return Vec::new();
    }
    let mut hl = DocumentHighlighter::new(syntax);
    hl.highlight_lines(&lines, 0, lines.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detect_syntax_extensions_aliases_and_shebangs() {
        assert_eq!(
            detect_syntax(Some(Path::new("main.rs")), None, None).map(|s| s.name.as_str()),
            Some("Rust")
        );
        assert_eq!(
            detect_syntax(Some(Path::new("README.md")), None, None).map(|s| s.name.as_str()),
            Some("Markdown")
        );
        assert_eq!(
            detect_syntax(Some(Path::new("bashmenu.mnu")), None, None).map(|s| s.name.as_str()),
            Some("YAML")
        );
        assert_eq!(
            detect_syntax(None, Some("#!/usr/bin/env -S bashmenu --imarkdown"), None)
                .map(|s| s.name.as_str()),
            Some("Markdown")
        );
        assert!(detect_syntax(Some(Path::new("main.rs")), None, Some("plain")).is_none());
        assert_eq!(
            detect_syntax(None, None, Some("js")).map(|s| s.name.as_str()),
            Some("JavaScript")
        );
    }

    #[test]
    fn test_highlight_rust_and_markdown_tokens() {
        let rust = detect_syntax(None, None, Some("rust")).expect("Rust syntax");
        let rust_spans = highlight_text_lines("fn main() {\n    // hi\n    let x = 42;\n}", rust);
        assert_eq!(rust_spans.len(), 4);
        assert!(rust_spans[0]
            .iter()
            .any(|s| s.token == SyntaxToken::Keyword));
        assert!(rust_spans[1]
            .iter()
            .any(|s| s.token == SyntaxToken::Comment));
        assert!(rust_spans[2].iter().any(|s| s.token == SyntaxToken::Number));

        let md = detect_syntax(None, None, Some("markdown")).expect("Markdown syntax");
        let md_spans = highlight_text_lines("# Title\n\n**Bold** and `code`\n", md);
        assert!(md_spans[0].iter().any(|s| s.token == SyntaxToken::Heading));
        assert!(md_spans[2].iter().any(|s| s.token == SyntaxToken::Code));
    }

    #[test]
    fn test_document_highlighter_checkpoints_and_invalidation() {
        let rust = detect_syntax(None, None, Some("rust")).expect("Rust syntax");
        let mut lines: Vec<String> = (0..140).map(|i| format!("let v{i} = {i};")).collect();
        let mut hl = DocumentHighlighter::new(rust);

        let slice1 = hl.highlight_lines(&lines, 128, 132);
        assert_eq!(slice1.len(), 4);
        assert!(hl.checkpoint_count() >= 3);

        // Insert block comment start on line 10 and invalidate
        lines[10] = "/* start comment".to_string();
        hl.invalidate_from(10);
        assert_eq!(hl.checkpoint_count(), 1);

        let slice2 = hl.highlight_lines(&lines, 128, 132);
        assert!(slice2[0].iter().any(|s| s.token == SyntaxToken::Comment));
    }

    #[test]
    fn test_markdown_scroll_cache_hits_are_instant() {
        let md_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/docs/schema.md");
        let content = std::fs::read_to_string(&md_path).expect("read assets/docs/schema.md");
        let lines: Vec<String> = content.lines().map(ToOwned::to_owned).collect();
        let md = detect_syntax(Some(&md_path), None, None).expect("Markdown syntax");
        let mut hl = DocumentHighlighter::new(md);

        let t0 = std::time::Instant::now();
        let mut max_line_ms = 0u128;
        let mut max_line_idx = 0usize;
        for row in 0..lines.len() {
            let lt = std::time::Instant::now();
            hl.ensure_highlighted(&lines, row + 1);
            let elapsed = lt.elapsed().as_millis();
            if elapsed > max_line_ms {
                max_line_ms = elapsed;
                max_line_idx = row;
            }
        }
        let cold_ms = t0.elapsed().as_millis();

        // Now simulate 500 scroll frames over already-cached lines
        let t1 = std::time::Instant::now();
        for start in 0..500 {
            let s = start % lines.len().saturating_sub(40).max(1);
            let e = (s + 40).min(lines.len());
            hl.ensure_highlighted(&lines, e);
            for r in s..e {
                let _ = hl.cached_line(r);
            }
        }
        let hot_us = t1.elapsed().as_micros();
        eprintln!(
            "schema.md ({} lines): cold={cold_ms}ms (slowest line {max_line_idx} len={} took {max_line_ms}ms), 500 cached frames={hot_us}us",
            lines.len(),
            lines.get(max_line_idx).map(|l| l.len()).unwrap_or(0)
        );
        assert!(
            hot_us < 50_000,
            "500 cached scroll frames must stay well under 50ms (was {hot_us}us)"
        );
    }
}

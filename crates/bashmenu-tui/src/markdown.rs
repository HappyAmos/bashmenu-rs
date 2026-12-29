//! CommonMark + GFM Markdown renderer for Ratatui modals (`NoteViewerModal` and
//! `InteractiveMarkdownModal`).
//!
//! Backed by `pulldown-cmark` with CommonMark §2.3 `U+0000` → `U+FFFD`
//! sanitization, nested blockquotes/lists, GFM tables with column alignment,
//! task lists, syntax-highlighted fenced/indented code blocks, exact inline
//! punctuation spacing, and raw source line-index tracking.

use crate::style::ResolvedThemeStyles;
use bashmenu_core::{detect_syntax, highlight_text_lines, SyntaxToken};
use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use std::borrow::Cow;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Options controlling CommonMark rendering into Ratatui [`Line`]s.
#[derive(Debug, Clone, Copy, Default)]
pub struct CommonMarkRenderOptions {
    /// When `true`, completed GFM task list items (`- [x] ...`) are omitted.
    pub hide_completed_tasks: bool,
    /// When `true`, plain text segments containing BBCode tags (`[b]`, `[red]`,
    /// etc.) are parsed with [`crate::bbcode::parse_bbcode_spans`].
    pub allow_bbcode: bool,
    /// When `true`, spans with unset/`Reset` background inherit `styles.background`.
    pub fill_background: bool,
    /// When `true`, single newlines (`Event::SoftBreak`) start a new visual line
    /// instead of collapsing into a space (used by `MessageModal` so plain
    /// multi-line alerts preserve explicit `\n` line breaks).
    pub soft_break_as_hard_break: bool,
}

/// Renders CommonMark + GFM `source` into wrapped Ratatui lines constrained to
/// `avail_w` columns, returning `(raw_line_index, Line)` pairs so callers like
/// `NoteViewerModal` can map visual rows back to source lines.
pub fn render_commonmark_lines(
    source: &str,
    avail_w: usize,
    styles: &ResolvedThemeStyles,
    opts: CommonMarkRenderOptions,
) -> Vec<(usize, Line<'static>)> {
    let width = avail_w.max(4);
    // CommonMark §2.3: replace U+0000 with U+FFFD (zero-copy when absent).
    let sanitized: Cow<'_, str> = if source.contains('\0') {
        Cow::Owned(source.replace('\0', "\u{FFFD}"))
    } else {
        Cow::Borrowed(source)
    };
    let prepared: Cow<'_, str> = if opts.allow_bbcode {
        escape_bbcode_before_paren(sanitized.as_ref())
    } else {
        sanitized
    };
    let text = prepared.as_ref();

    let mut line_starts = vec![0usize];
    for (idx, b) in text.bytes().enumerate() {
        if b == b'\n' {
            line_starts.push(idx + 1);
        }
    }

    let mut parser_opts = Options::empty();
    parser_opts.insert(Options::ENABLE_TABLES);
    parser_opts.insert(Options::ENABLE_STRIKETHROUGH);
    parser_opts.insert(Options::ENABLE_TASKLISTS);
    parser_opts.insert(Options::ENABLE_HEADING_ATTRIBUTES);

    let mut renderer = RatatuiMarkdownRenderer::new(width, styles, opts, line_starts);
    let parser = Parser::new_ext(text, parser_opts).into_offset_iter();
    renderer.run(parser);
    renderer.finish()
}

/// Returns `true` when `rest_of_line` contains a matching closing BBCode tag
/// for opening `tag` (for example `[/dim]` for `dim`, or `[/color]`/`[/]` for
/// `color=red`), preventing legitimate Markdown links like `[red](https://...)`
/// from being rewritten.
fn has_matching_bbcode_close_on_line(tag: &str, rest_of_line: &str) -> bool {
    let lower_tag = tag.trim().to_ascii_lowercase();
    if lower_tag.starts_with('/') {
        return true;
    }
    let rest_lower = rest_of_line.to_ascii_lowercase();
    if rest_lower.contains("[/]") {
        return true;
    }
    if let Some((prefix, _)) = lower_tag.split_once('=') {
        let p = prefix.trim();
        let close_prefix = format!("[/{p}]");
        rest_lower.contains(&close_prefix)
            || ((p == "fg" || p == "bg" || p == "on") && rest_lower.contains("[/color]"))
    } else {
        let close_exact = format!("[/{lower_tag}]");
        rest_lower.contains(&close_exact) || rest_lower.contains("[/color]")
    }
}

/// Prevents CommonMark from misparsing BBCode tags immediately followed by `(`
/// (for example `[dim](local)[/dim]`) as inline Markdown links `[label](url)`
/// by escaping the `(` as `\(` outside code blocks/spans. CommonMark unescapes
/// `\(` back to literal `(` during parsing, preserving line numbers 1-to-1.
fn escape_bbcode_before_paren(input: &str) -> Cow<'_, str> {
    if !input.contains("](") {
        return Cow::Borrowed(input);
    }

    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len + 16);
    let mut i = 0usize;
    let mut at_line_start = true;
    let mut in_fence: Option<(u8, usize)> = None;
    let mut inline_code_ticks: Option<usize> = None;

    while i < len {
        // Track fenced code blocks (``` or ~~~) at line starts per CommonMark §4.5
        if at_line_start {
            let line_end = input[i..].find('\n').map(|off| i + off + 1).unwrap_or(len);
            let line_slice = &input[i..line_end];

            // A blank line ends any unclosed inline code span (paragraph break)
            if in_fence.is_none() && line_slice.trim().is_empty() {
                inline_code_ticks = None;
                out.push_str(line_slice);
                i = line_end;
                at_line_start = true;
                continue;
            }

            let mut j = i;
            let mut indent = 0usize;
            while j < line_end && bytes[j] == b' ' && indent < 3 {
                j += 1;
                indent += 1;
            }

            if j < line_end && (bytes[j] == b'`' || bytes[j] == b'~') {
                let ch = bytes[j];
                let mut run_end = j;
                while run_end < line_end && bytes[run_end] == ch {
                    run_end += 1;
                }
                let run_len = run_end - j;
                if run_len >= 3 {
                    let after_fence = &input[run_end..line_end];
                    let handled_fence = match in_fence {
                        None => {
                            // Backtick fence info strings cannot contain backticks
                            if ch == b'~' || !after_fence.contains('`') {
                                in_fence = Some((ch, run_len));
                                inline_code_ticks = None;
                                true
                            } else {
                                false
                            }
                        }
                        Some((open_ch, open_len)) => {
                            if ch == open_ch
                                && run_len >= open_len
                                && after_fence
                                    .bytes()
                                    .all(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
                            {
                                in_fence = None;
                            }
                            true
                        }
                    };
                    if handled_fence {
                        out.push_str(line_slice);
                        i = line_end;
                        at_line_start = true;
                        continue;
                    }
                }
            }
            at_line_start = false;
        }

        if in_fence.is_some() {
            let line_end = input[i..].find('\n').map(|off| i + off + 1).unwrap_or(len);
            out.push_str(&input[i..line_end]);
            i = line_end;
            at_line_start = true;
            continue;
        }

        if bytes[i] == b'\n' {
            out.push('\n');
            i += 1;
            at_line_start = true;
            continue;
        }

        // Track multi-backtick inline code spans per CommonMark §6.1
        if bytes[i] == b'`' {
            let mut run_end = i;
            while run_end < len && bytes[run_end] == b'`' {
                run_end += 1;
            }
            let run_len = run_end - i;
            match inline_code_ticks {
                None => inline_code_ticks = Some(run_len),
                Some(open_len) if open_len == run_len => inline_code_ticks = None,
                Some(_) => {}
            }
            out.push_str(&input[i..run_end]);
            i = run_end;
            continue;
        }

        if inline_code_ticks.is_none() && bytes[i] == b'[' {
            let line_end = input[i..].find('\n').map(|off| i + off).unwrap_or(len);
            if let Some(rel_close) = input[i + 1..line_end].find(']') {
                let close = i + 1 + rel_close;
                if close + 1 < line_end && bytes[close + 1] == b'(' {
                    let tag = &input[i + 1..close];
                    let rest_of_line = &input[close + 2..line_end];
                    if crate::bbcode::is_bbcode_tag(tag)
                        && has_matching_bbcode_close_on_line(tag, rest_of_line)
                    {
                        out.push_str(&input[i..=close]);
                        out.push_str("\\(");
                        i = close + 2;
                        continue;
                    }
                }
            }
        }

        // Advance one UTF-8 character safely
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    Cow::Owned(out)
}

/// Active list nesting state.
#[derive(Clone, Copy)]
enum ListState {
    Unordered,
    Ordered(u64),
}

/// Stateful `pulldown-cmark` event consumer emitting wrapped Ratatui lines.
struct RatatuiMarkdownRenderer<'s> {
    width: usize,
    styles: &'s ResolvedThemeStyles,
    opts: CommonMarkRenderOptions,
    line_starts: Vec<usize>,

    output: Vec<(usize, Line<'static>)>,
    current_spans: Vec<Span<'static>>,
    current_vis: usize,
    current_raw_line: usize,
    pending_space: bool,

    blockquote_depth: usize,
    list_stack: Vec<ListState>,
    pending_list_marker: bool,
    pending_task_marker: Option<bool>,
    /// Depth of skipped completed task item (0 = not skipping).
    skip_task_depth: usize,
    /// True when rendering inside a checked (`- [x]`) task item.
    in_checked_task: bool,

    heading_level: Option<HeadingLevel>,
    heading_raw_line: usize,
    heading_spans: Vec<Span<'static>>,

    in_code_block: bool,
    code_block_lang: Option<String>,
    code_block_start_line: usize,
    code_block_text: String,

    in_table: bool,
    table_start_line: usize,
    table_alignments: Vec<Alignment>,
    table_rows: Vec<Vec<Vec<Span<'static>>>>,
    current_row: Vec<Vec<Span<'static>>>,
    current_cell: Vec<Span<'static>>,

    image_dest: Option<String>,
    image_alt: String,

    bold: bool,
    italic: bool,
    strikethrough: bool,
    in_link: bool,
    bbcode_state: crate::bbcode::BbcodeParserState,
}

impl<'s> RatatuiMarkdownRenderer<'s> {
    fn new(
        width: usize,
        styles: &'s ResolvedThemeStyles,
        opts: CommonMarkRenderOptions,
        line_starts: Vec<usize>,
    ) -> Self {
        Self {
            width,
            styles,
            opts,
            line_starts,
            output: Vec::new(),
            current_spans: Vec::new(),
            current_vis: 0,
            current_raw_line: 0,
            pending_space: false,
            blockquote_depth: 0,
            list_stack: Vec::new(),
            pending_list_marker: false,
            pending_task_marker: None,
            skip_task_depth: 0,
            in_checked_task: false,
            heading_level: None,
            heading_raw_line: 0,
            heading_spans: Vec::new(),
            in_code_block: false,
            code_block_lang: None,
            code_block_start_line: 0,
            code_block_text: String::new(),
            in_table: false,
            table_start_line: 0,
            table_alignments: Vec::new(),
            table_rows: Vec::new(),
            current_row: Vec::new(),
            current_cell: Vec::new(),
            image_dest: None,
            image_alt: String::new(),
            bold: false,
            italic: false,
            strikethrough: false,
            in_link: false,
            bbcode_state: crate::bbcode::BbcodeParserState::default(),
        }
    }

    /// Maps a byte offset in the source string to its 0-based line index.
    fn offset_to_line(&self, offset: usize) -> usize {
        match self.line_starts.binary_search(&offset) {
            Ok(idx) => idx,
            Err(ins) => ins.saturating_sub(1),
        }
    }

    /// Applies `styles.background` when `opts.fill_background` is enabled.
    fn bg_style(&self, mut style: Style) -> Style {
        if self.opts.fill_background && (style.bg.is_none() || style.bg == Some(Color::Reset)) {
            style = style.bg(self.styles.background);
        }
        style
    }

    /// Computes the active inline style from bold/italic/strikethrough/link/quote/task state.
    fn active_inline_style(&self, base: Style) -> Style {
        let syn = &self.styles.syntax;
        let mut st = if self.in_link {
            syn.style_for_token(SyntaxToken::Link)
                .add_modifier(Modifier::UNDERLINED)
        } else if self.bold || self.italic {
            let mut em = syn.style_for_token(SyntaxToken::Emphasis);
            if self.bold {
                em = em.add_modifier(Modifier::BOLD);
            }
            if self.italic {
                em = em.add_modifier(Modifier::ITALIC);
            }
            em
        } else if self.blockquote_depth > 0 {
            syn.style_for_token(SyntaxToken::Quote)
                .add_modifier(Modifier::ITALIC)
        } else {
            base
        };

        if self.in_link {
            if self.bold {
                st = st.add_modifier(Modifier::BOLD);
            }
            if self.italic {
                st = st.add_modifier(Modifier::ITALIC);
            }
        }
        if self.strikethrough || self.in_checked_task {
            st = st.add_modifier(Modifier::CROSSED_OUT | Modifier::DIM);
        }
        self.bg_style(st)
    }

    fn flush_line(&mut self) {
        if !self.current_spans.is_empty() {
            let spans = std::mem::take(&mut self.current_spans);
            self.output.push((self.current_raw_line, Line::from(spans)));
            self.current_vis = 0;
        }
        self.pending_space = false;
    }

    fn ensure_blank_line(&mut self, raw_line: usize) {
        self.flush_line();
        if let Some((prev_raw, last)) = self.output.last() {
            let is_blank = last.spans.iter().all(|s| s.content.trim().is_empty());
            if !is_blank && raw_line > prev_raw.saturating_add(1) {
                self.output.push((
                    prev_raw.saturating_add(1),
                    Line::from(vec![Span::styled(
                        String::new(),
                        self.bg_style(self.styles.text),
                    )]),
                ));
            }
        }
    }

    /// Writes active blockquote/list/task prefixes onto the current line and
    /// returns the visual width added.
    fn write_line_prefix(&mut self, is_continuation: bool) -> usize {
        let syn = &self.styles.syntax;
        let mut vis = 0usize;

        if self.blockquote_depth > 0 {
            let q_style = self.bg_style(syn.style_for_token(SyntaxToken::Quote));
            for _ in 0..self.blockquote_depth {
                self.current_spans
                    .push(Span::styled("│ ".to_string(), q_style));
                vis += 2;
            }
        }

        if let Some(&state) = self.list_stack.last() {
            let nest_spaces = self.list_stack.len().saturating_sub(1) * 2;
            if nest_spaces > 0 {
                self.current_spans.push(Span::styled(
                    " ".repeat(nest_spaces),
                    self.bg_style(self.styles.text),
                ));
                vis += nest_spaces;
            }

            if !is_continuation && self.pending_list_marker {
                self.pending_list_marker = false;
                if let Some(checked) = self.pending_task_marker.take() {
                    let marker = if checked { "- [x] " } else { "- [ ] " };
                    let cb_style = if checked {
                        self.bg_style(
                            syn.style_for_token(SyntaxToken::String)
                                .add_modifier(Modifier::BOLD),
                        )
                    } else {
                        self.bg_style(
                            syn.style_for_token(SyntaxToken::Emphasis)
                                .add_modifier(Modifier::BOLD),
                        )
                    };
                    self.current_spans
                        .push(Span::styled(marker.to_string(), cb_style));
                    vis += 6;
                } else {
                    match state {
                        ListState::Unordered => {
                            let b_style =
                                self.bg_style(syn.style_for_token(SyntaxToken::Attribute));
                            self.current_spans
                                .push(Span::styled("• ".to_string(), b_style));
                            vis += 2;
                        }
                        ListState::Ordered(n) => {
                            let n_style = self.bg_style(syn.style_for_token(SyntaxToken::Number));
                            let marker = format!("{n}. ");
                            vis += marker.len();
                            self.current_spans.push(Span::styled(marker, n_style));
                        }
                    }
                }
            } else {
                let cont_w = if self.in_checked_task || self.pending_task_marker.is_some() {
                    6
                } else {
                    2
                };
                self.current_spans.push(Span::styled(
                    " ".repeat(cont_w),
                    self.bg_style(self.styles.text),
                ));
                vis += cont_w;
            }
        }

        vis
    }

    /// Emits a single styled token onto the active line, inserting a space only
    /// when `self.pending_space` is set and wrapping cleanly at `self.width`.
    fn emit_span_token(&mut self, text: &str, style: Style, raw_line: usize) {
        if text.is_empty() {
            return;
        }
        let tok_vis = UnicodeWidthStr::width(text);

        if self.current_spans.is_empty() {
            self.current_raw_line = raw_line;
            let prefix_vis = self.write_line_prefix(false);
            self.current_spans
                .push(Span::styled(text.to_string(), style));
            self.current_vis = prefix_vis + tok_vis;
            self.pending_space = false;
            return;
        }

        let sep_w = usize::from(self.pending_space);
        if self.current_vis + sep_w + tok_vis <= self.width {
            if self.pending_space {
                self.current_spans.push(Span::styled(
                    " ".to_string(),
                    self.bg_style(self.styles.text),
                ));
            }
            self.current_spans
                .push(Span::styled(text.to_string(), style));
            self.current_vis += sep_w + tok_vis;
            self.pending_space = false;
        } else {
            self.flush_line();
            self.current_raw_line = raw_line;
            let prefix_vis = self.write_line_prefix(true);
            let avail = self.width.saturating_sub(prefix_vis).max(1);
            if tok_vis <= avail {
                self.current_spans
                    .push(Span::styled(text.to_string(), style));
                self.current_vis = prefix_vis + tok_vis;
            } else {
                // Hard-break an overlong single token across rows
                let mut chunk = String::new();
                let mut chunk_w = 0usize;
                for ch in text.chars() {
                    let cw = UnicodeWidthChar::width(ch).unwrap_or(0);
                    if chunk_w + cw > avail && !chunk.is_empty() {
                        self.current_spans
                            .push(Span::styled(std::mem::take(&mut chunk), style));
                        self.current_vis = prefix_vis + chunk_w;
                        self.flush_line();
                        self.current_raw_line = raw_line;
                        let _ = self.write_line_prefix(true);
                        chunk_w = 0;
                    }
                    chunk.push(ch);
                    chunk_w += cw;
                }
                if !chunk.is_empty() {
                    self.current_spans.push(Span::styled(chunk, style));
                    self.current_vis = prefix_vis + chunk_w;
                }
            }
            self.pending_space = false;
        }
    }

    /// Emits a text run with active inline styling, preserving exact leading and
    /// trailing whitespace boundaries across inline style transitions.
    fn emit_styled_text(&mut self, text: &str, raw_line: usize) {
        if text.is_empty() {
            return;
        }
        let style = self.active_inline_style(self.styles.text);
        if self.opts.allow_bbcode
            && !self.bold
            && !self.italic
            && !self.strikethrough
            && !self.in_link
            && (self.bbcode_state.is_active() || crate::bbcode::strip_bbcode(text) != text)
        {
            for sp in self.bbcode_state.parse_chunk(text, style) {
                self.emit_styled_run(&sp.content, self.bg_style(sp.style), raw_line);
            }
            return;
        }
        self.emit_styled_run(text, style, raw_line);
    }

    fn emit_styled_run(&mut self, text: &str, style: Style, raw_line: usize) {
        if text.is_empty() {
            return;
        }
        // Only treat breakable ASCII whitespace as word boundaries so
        // non-breaking spaces (`\u{00A0}`) preserve intentional spacing and
        // columnar alignment inside Markdown/IMH paragraphs.
        let is_breakable_ws = |c: char| matches!(c, ' ' | '\t' | '\n' | '\r');
        let starts_ws = text.chars().next().is_some_and(is_breakable_ws);
        let ends_ws = text.chars().next_back().is_some_and(is_breakable_ws);
        if starts_ws && !self.current_spans.is_empty() {
            self.pending_space = true;
        }
        let mut emitted = false;
        for (idx, word) in text
            .split(is_breakable_ws)
            .filter(|w| !w.is_empty())
            .enumerate()
        {
            if idx > 0 {
                self.pending_space = true;
            }
            self.emit_span_token(word, style, raw_line);
            emitted = true;
        }
        if ends_ws && (emitted || !self.current_spans.is_empty()) {
            self.pending_space = true;
        }
    }

    fn run<'a>(&mut self, parser: impl Iterator<Item = (Event<'a>, std::ops::Range<usize>)>) {
        let syn = &self.styles.syntax;
        let code_style = self.bg_style(syn.style_for_token(SyntaxToken::Code));
        let rule_style = self.bg_style(
            syn.style_for_token(SyntaxToken::Punctuation)
                .add_modifier(Modifier::DIM),
        );

        let mut parser = parser.peekable();
        while let Some((event, range)) = parser.next() {
            let raw_line = self.offset_to_line(range.start);

            // Handle hiding completed task list items cleanly
            if self.skip_task_depth > 0 {
                match event {
                    Event::Start(Tag::Item) => self.skip_task_depth += 1,
                    Event::End(TagEnd::Item) => {
                        self.skip_task_depth -= 1;
                        if self.skip_task_depth == 0 {
                            self.in_checked_task = false;
                            if let Some(ListState::Ordered(ref mut n)) = self.list_stack.last_mut()
                            {
                                *n += 1;
                            }
                        }
                    }
                    _ => {}
                }
                continue;
            }

            match event {
                Event::Start(Tag::Heading { level, .. }) => {
                    self.ensure_blank_line(raw_line);
                    self.heading_level = Some(level);
                    self.heading_raw_line = raw_line;
                    self.heading_spans.clear();
                }
                Event::End(TagEnd::Heading(_)) => {
                    self.bbcode_state.reset();
                    if let Some(level) = self.heading_level.take() {
                        self.render_heading(level);
                    }
                }
                Event::Start(Tag::Paragraph) => {
                    if self.list_stack.is_empty() || !self.pending_list_marker {
                        self.ensure_blank_line(raw_line);
                    }
                }
                Event::End(TagEnd::Paragraph) => {
                    self.bbcode_state.reset();
                    self.flush_line();
                }
                Event::Start(Tag::BlockQuote(_)) => {
                    if self.blockquote_depth == 0 {
                        self.ensure_blank_line(raw_line);
                    } else {
                        self.flush_line();
                    }
                    self.blockquote_depth += 1;
                }
                Event::End(TagEnd::BlockQuote(_)) => {
                    self.bbcode_state.reset();
                    self.flush_line();
                    self.blockquote_depth = self.blockquote_depth.saturating_sub(1);
                }
                Event::Start(Tag::CodeBlock(kind)) => {
                    self.bbcode_state.reset();
                    self.ensure_blank_line(raw_line);
                    self.in_code_block = true;
                    self.code_block_start_line = raw_line;
                    self.code_block_text.clear();
                    self.code_block_lang = match kind {
                        CodeBlockKind::Fenced(info) => info
                            .split(|c: char| c.is_whitespace() || c == ':')
                            .next()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(ToOwned::to_owned),
                        CodeBlockKind::Indented => None,
                    };
                }
                Event::End(TagEnd::CodeBlock) => {
                    self.in_code_block = false;
                    self.render_code_block();
                    self.code_block_lang = None;
                }
                Event::Start(Tag::List(start)) => {
                    if self.list_stack.is_empty() {
                        self.ensure_blank_line(raw_line);
                    } else {
                        self.flush_line();
                    }
                    if let Some(n) = start {
                        self.list_stack.push(ListState::Ordered(n));
                    } else {
                        self.list_stack.push(ListState::Unordered);
                    }
                }
                Event::End(TagEnd::List(_)) => {
                    self.flush_line();
                    self.list_stack.pop();
                    self.pending_list_marker = false;
                    self.pending_task_marker = None;
                    self.in_checked_task = false;
                }
                Event::Start(Tag::Item) => {
                    self.flush_line();
                    self.pending_list_marker = true;
                    self.pending_task_marker = None;
                    self.in_checked_task = false;
                }
                Event::End(TagEnd::Item) => {
                    self.bbcode_state.reset();
                    self.flush_line();
                    self.pending_list_marker = false;
                    self.pending_task_marker = None;
                    self.in_checked_task = false;
                    if let Some(ListState::Ordered(ref mut n)) = self.list_stack.last_mut() {
                        *n += 1;
                    }
                }
                Event::TaskListMarker(checked) => {
                    if checked && self.opts.hide_completed_tasks {
                        self.pending_list_marker = false;
                        self.pending_task_marker = None;
                        self.skip_task_depth = 1;
                        continue;
                    }
                    self.in_checked_task = checked;
                    self.pending_task_marker = Some(checked);
                }
                Event::Start(Tag::Table(alignments)) => {
                    self.ensure_blank_line(raw_line);
                    self.in_table = true;
                    self.table_start_line = raw_line;
                    self.table_alignments = alignments;
                    self.table_rows.clear();
                }
                Event::End(TagEnd::Table) => {
                    self.bbcode_state.reset();
                    self.in_table = false;
                    self.render_table();
                }
                Event::Start(Tag::TableHead) | Event::Start(Tag::TableRow) => {
                    self.current_row.clear();
                }
                Event::End(TagEnd::TableHead) | Event::End(TagEnd::TableRow) => {
                    self.table_rows.push(std::mem::take(&mut self.current_row));
                }
                Event::Start(Tag::TableCell) => {
                    self.bbcode_state.reset();
                    self.current_cell.clear();
                }
                Event::End(TagEnd::TableCell) => {
                    self.bbcode_state.reset();
                    self.current_row
                        .push(std::mem::take(&mut self.current_cell));
                }
                Event::Start(Tag::Emphasis) => self.italic = true,
                Event::End(TagEnd::Emphasis) => self.italic = false,
                Event::Start(Tag::Strong) => self.bold = true,
                Event::End(TagEnd::Strong) => self.bold = false,
                Event::Start(Tag::Strikethrough) => self.strikethrough = true,
                Event::End(TagEnd::Strikethrough) => self.strikethrough = false,
                Event::Start(Tag::Link { .. }) => self.in_link = true,
                Event::End(TagEnd::Link) => self.in_link = false,
                Event::Start(Tag::Image { dest_url, .. }) => {
                    self.image_dest = Some(dest_url.to_string());
                    self.image_alt.clear();
                }
                Event::End(TagEnd::Image) => {
                    if let Some(dest) = self.image_dest.take() {
                        let alt = std::mem::take(&mut self.image_alt);
                        let label = if alt.trim().is_empty() {
                            format!("[Image: {}]", dest.trim())
                        } else {
                            format!("[Image: {} ({})]", alt.trim(), dest.trim())
                        };
                        let st = self.bg_style(syn.style_for_token(SyntaxToken::Link));
                        if self.in_table {
                            self.current_cell.push(Span::styled(label, st));
                        } else if self.heading_level.is_some() {
                            self.heading_spans.push(Span::styled(label, st));
                        } else {
                            self.emit_span_token(&label, st, raw_line);
                        }
                    }
                }
                Event::Text(text) => {
                    // Coalesce consecutive `Event::Text` fragments (pulldown-cmark splits
                    // plain text on `[` / `]` brackets) so BBCode tags like `[green]...[/green]`
                    // arrive intact rather than as separate single-character chunks.
                    let mut combined = text.into_string();
                    while matches!(parser.peek(), Some((Event::Text(_), _))) {
                        if let Some((Event::Text(next_text), _)) = parser.next() {
                            combined.push_str(&next_text);
                        }
                    }
                    if self.image_dest.is_some() {
                        self.image_alt.push_str(&combined);
                    } else if self.heading_level.is_some() {
                        let base = self.heading_base_style();
                        let st = self.active_inline_style(base);
                        if self.opts.allow_bbcode
                            && !self.bold
                            && !self.italic
                            && !self.strikethrough
                            && !self.in_link
                            && (self.bbcode_state.is_active()
                                || crate::bbcode::strip_bbcode(&combined) != combined)
                        {
                            for sp in self.bbcode_state.parse_chunk(&combined, st) {
                                self.heading_spans
                                    .push(Span::styled(sp.content, self.bg_style(sp.style)));
                            }
                        } else {
                            self.heading_spans.push(Span::styled(combined, st));
                        }
                    } else if self.in_code_block {
                        self.code_block_text.push_str(&combined);
                    } else if self.in_table {
                        let st = self.active_inline_style(self.styles.text);
                        if self.opts.allow_bbcode
                            && !self.bold
                            && !self.italic
                            && !self.strikethrough
                            && !self.in_link
                            && (self.bbcode_state.is_active()
                                || crate::bbcode::strip_bbcode(&combined) != combined)
                        {
                            for sp in self.bbcode_state.parse_chunk(&combined, st) {
                                self.current_cell
                                    .push(Span::styled(sp.content, self.bg_style(sp.style)));
                            }
                        } else {
                            self.current_cell.push(Span::styled(combined, st));
                        }
                    } else {
                        self.emit_styled_text(&combined, raw_line);
                    }
                }
                Event::Code(code) => {
                    if self.image_dest.is_some() {
                        self.image_alt.push_str(&code);
                    } else if self.heading_level.is_some() {
                        self.heading_spans
                            .push(Span::styled(code.into_string(), code_style));
                    } else if self.in_table {
                        self.current_cell
                            .push(Span::styled(code.into_string(), code_style));
                    } else {
                        self.emit_span_token(&code, code_style, raw_line);
                    }
                }
                Event::Rule => {
                    self.bbcode_state.reset();
                    self.ensure_blank_line(raw_line);
                    self.output.push((
                        raw_line,
                        Line::from(vec![Span::styled("─".repeat(self.width), rule_style)]),
                    ));
                }
                Event::SoftBreak => {
                    if self.image_dest.is_some() {
                        self.image_alt.push(' ');
                    } else if self.heading_level.is_some() {
                        let base = self.heading_base_style();
                        self.heading_spans.push(Span::styled(" ".to_string(), base));
                    } else if self.in_table {
                        self.current_cell.push(Span::styled(
                            " ".to_string(),
                            self.bg_style(self.styles.text),
                        ));
                    } else if self.opts.soft_break_as_hard_break {
                        self.flush_line();
                    } else if !self.current_spans.is_empty() {
                        self.pending_space = true;
                    }
                }
                Event::HardBreak => {
                    if self.in_table {
                        self.current_cell.push(Span::styled(
                            "\n".to_string(),
                            self.bg_style(self.styles.text),
                        ));
                    } else {
                        self.flush_line();
                    }
                }
                Event::InlineHtml(html) | Event::Html(html) => {
                    self.handle_html(&html, raw_line);
                }
                _ => {}
            }
        }
    }

    fn handle_html(&mut self, html: &str, raw_line: usize) {
        let trimmed = html.trim();
        if trimmed.is_empty() || (trimmed.starts_with("<!--") && trimmed.ends_with("-->")) {
            return;
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower == "<br>" || lower == "<br/>" || lower == "<br />" {
            if self.in_table {
                self.current_cell.push(Span::styled(
                    "\n".to_string(),
                    self.bg_style(self.styles.text),
                ));
            } else if self.heading_level.is_some() {
                let base = self.heading_base_style();
                self.heading_spans.push(Span::styled(" ".to_string(), base));
            } else {
                self.flush_line();
            }
            return;
        }
        if lower == "</spinner>" {
            return;
        }
        if lower.starts_with("<spinner")
            && lower
                .as_bytes()
                .get("<spinner".len())
                .is_some_and(|b| matches!(b, b'>' | b'/' | b' ' | b'\t' | b'\r' | b'\n'))
        {
            let tokens = bashmenu_core::tokenize_html(trimmed);
            let mut sp_style = crate::spinner::SpinnerStyle::default();
            let mut is_self_closing = trimmed.ends_with("/>");
            let mut inline_text = String::new();
            let mut trailing_text = String::new();
            let mut closed_spinner = false;
            for tok in &tokens {
                match tok {
                    bashmenu_core::HtmlToken::StartTag {
                        name,
                        attrs,
                        self_closing,
                    } if name == "spinner" && !closed_spinner => {
                        if let Some(raw_style) = bashmenu_core::html_attr(attrs, "style") {
                            if let Some(parsed) = crate::spinner::SpinnerStyle::parse(raw_style) {
                                sp_style = parsed;
                            }
                        }
                        if *self_closing {
                            is_self_closing = true;
                            closed_spinner = true;
                        }
                    }
                    bashmenu_core::HtmlToken::EndTag { name } if name == "spinner" => {
                        closed_spinner = true;
                    }
                    bashmenu_core::HtmlToken::Text(t) => {
                        if closed_spinner {
                            trailing_text.push_str(t);
                        } else {
                            inline_text.push_str(t);
                        }
                    }
                    _ => {}
                }
            }
            let frame = sp_style.current_frame();
            let clean_inner = inline_text.trim();
            let rendered = if clean_inner.is_empty() {
                frame.to_string()
            } else {
                format!("{frame} {clean_inner}")
            };
            let needs_space_before_trail = |trail: &str| -> bool {
                trail.chars().next().is_some_and(|ch| {
                    !matches!(ch, ')' | ']' | '}' | ',' | '.' | ';' | ':' | '!' | '?')
                })
            };
            if self.in_table {
                let st = self.active_inline_style(self.styles.accent);
                let cell_text = if !is_self_closing && !closed_spinner && clean_inner.is_empty() {
                    format!("{rendered} ")
                } else {
                    rendered
                };
                self.current_cell.push(Span::styled(cell_text, st));
                let clean_trail = trailing_text.trim();
                if !clean_trail.is_empty() {
                    let tst = self.active_inline_style(self.styles.text);
                    let formatted = if needs_space_before_trail(clean_trail) {
                        format!(" {clean_trail}")
                    } else {
                        clean_trail.to_string()
                    };
                    self.current_cell.push(Span::styled(formatted, tst));
                }
            } else if self.heading_level.is_some() {
                let base = self.heading_base_style();
                let h_text = if !is_self_closing && !closed_spinner && clean_inner.is_empty() {
                    format!("{rendered} ")
                } else {
                    rendered
                };
                self.heading_spans.push(Span::styled(h_text, base));
                let clean_trail = trailing_text.trim();
                if !clean_trail.is_empty() {
                    let formatted = if needs_space_before_trail(clean_trail) {
                        format!(" {clean_trail}")
                    } else {
                        clean_trail.to_string()
                    };
                    self.heading_spans.push(Span::styled(formatted, base));
                }
            } else {
                let st = self.active_inline_style(self.styles.accent);
                self.emit_styled_run(&rendered, st, raw_line);
                if !is_self_closing && !closed_spinner && clean_inner.is_empty() {
                    self.pending_space = true;
                }
                let clean_trail = trailing_text.trim();
                if !clean_trail.is_empty() {
                    if needs_space_before_trail(clean_trail) {
                        self.pending_space = true;
                    }
                    self.emit_styled_text(clean_trail, raw_line);
                }
            }
            return;
        }
        let mut stripped = String::with_capacity(trimmed.len());
        let mut in_tag = false;
        for ch in trimmed.chars() {
            match ch {
                '<' => in_tag = true,
                '>' => in_tag = false,
                _ if !in_tag => stripped.push(ch),
                _ => {}
            }
        }
        let clean = stripped.trim();
        if !clean.is_empty() {
            if self.in_table {
                let st = self.active_inline_style(self.styles.text);
                self.current_cell.push(Span::styled(clean.to_string(), st));
            } else if self.heading_level.is_some() {
                let base = self.heading_base_style();
                self.heading_spans
                    .push(Span::styled(clean.to_string(), base));
            } else {
                self.emit_styled_text(clean, raw_line);
            }
        }
    }

    fn heading_base_style(&self) -> Style {
        let syn = &self.styles.syntax;
        let st = match self.heading_level {
            Some(HeadingLevel::H1) => syn
                .style_for_token(SyntaxToken::Heading)
                .add_modifier(Modifier::BOLD),
            Some(HeadingLevel::H2) => syn
                .style_for_token(SyntaxToken::Heading2)
                .add_modifier(Modifier::BOLD),
            _ => syn
                .style_for_token(SyntaxToken::Heading3)
                .add_modifier(Modifier::BOLD),
        };
        self.bg_style(st)
    }

    fn render_heading(&mut self, level: HeadingLevel) {
        let hashes = match level {
            HeadingLevel::H1 => "# ",
            HeadingLevel::H2 => "## ",
            HeadingLevel::H3 => "### ",
            HeadingLevel::H4 => "#### ",
            HeadingLevel::H5 => "##### ",
            HeadingLevel::H6 => "###### ",
        };
        let syn = &self.styles.syntax;
        let base_st = self.bg_style(match level {
            HeadingLevel::H1 => syn
                .style_for_token(SyntaxToken::Heading)
                .add_modifier(Modifier::BOLD),
            HeadingLevel::H2 => syn
                .style_for_token(SyntaxToken::Heading2)
                .add_modifier(Modifier::BOLD),
            _ => syn
                .style_for_token(SyntaxToken::Heading3)
                .add_modifier(Modifier::BOLD),
        });

        let mut full_spans = vec![Span::styled(hashes.to_string(), base_st)];
        full_spans.extend(std::mem::take(&mut self.heading_spans));
        for line_spans in wrap_styled_spans(&full_spans, self.width) {
            self.output
                .push((self.heading_raw_line, Line::from(line_spans)));
        }
    }

    fn render_code_block(&mut self) {
        let syn = &self.styles.syntax;
        let border_style = self.bg_style(
            syn.style_for_token(SyntaxToken::Punctuation)
                .add_modifier(Modifier::DIM),
        );
        let fallback_style = self.bg_style(syn.style_for_token(SyntaxToken::Code));

        let label = self.code_block_lang.as_deref().unwrap_or("Code");
        let prefix = format!("┌─ [{}] ", label);
        let prefix_w = UnicodeWidthStr::width(prefix.as_str());
        let top_str = if self.width <= 2 {
            "─".repeat(self.width)
        } else if prefix_w + 1 >= self.width {
            let clipped: String = prefix.chars().take(self.width.saturating_sub(1)).collect();
            format!("{clipped}┐")
        } else {
            let bar_len = self.width.saturating_sub(prefix_w + 1);
            format!("{prefix}{}┐", "─".repeat(bar_len))
        };
        self.output.push((
            self.code_block_start_line,
            Line::from(vec![Span::styled(top_str, border_style)]),
        ));

        let expanded_block = self.code_block_text.replace('\t', "    ");
        let code_lines: Vec<&str> = expanded_block.lines().collect();
        let highlighted = self
            .code_block_lang
            .as_deref()
            .and_then(|lang| detect_syntax(None, None, Some(lang)))
            .map(|s| highlight_text_lines(&expanded_block, s));

        let code_w = self.width.saturating_sub(4).max(1);
        for (rel_i, code_line) in code_lines.iter().enumerate() {
            let raw_i = self.code_block_start_line + 1 + rel_i;
            let line_spans: Vec<Span<'static>> = if let Some(ref all_spans) = highlighted {
                if let Some(spans) = all_spans.get(rel_i) {
                    if !spans.is_empty() {
                        spans
                            .iter()
                            .filter_map(|sp| {
                                let seg = &code_line
                                    [sp.start.min(code_line.len())..sp.end.min(code_line.len())];
                                if seg.is_empty() {
                                    None
                                } else {
                                    Some(Span::styled(
                                        seg.to_string(),
                                        self.bg_style(syn.style_for_span(sp, None)),
                                    ))
                                }
                            })
                            .collect()
                    } else {
                        vec![Span::styled((*code_line).to_string(), fallback_style)]
                    }
                } else {
                    vec![Span::styled((*code_line).to_string(), fallback_style)]
                }
            } else {
                vec![Span::styled((*code_line).to_string(), fallback_style)]
            };

            let wrapped = wrap_styled_spans(&line_spans, code_w);
            for wspans in wrapped {
                let vis: usize = wspans
                    .iter()
                    .map(|s| UnicodeWidthStr::width(s.content.as_ref()))
                    .sum();
                let pad = code_w.saturating_sub(vis);
                let mut row = Vec::with_capacity(wspans.len() + 3);
                row.push(Span::styled("│ ".to_string(), border_style));
                row.extend(wspans);
                if pad > 0 {
                    row.push(Span::styled(" ".repeat(pad), fallback_style));
                }
                row.push(Span::styled(" │".to_string(), border_style));
                self.output.push((raw_i, Line::from(row)));
            }
        }

        let bot_str = if self.width <= 2 {
            "─".repeat(self.width)
        } else {
            format!("└{}┘", "─".repeat(self.width.saturating_sub(2)))
        };
        let end_line = self.code_block_start_line + code_lines.len() + 1;
        self.output.push((
            end_line,
            Line::from(vec![Span::styled(bot_str, border_style)]),
        ));
    }

    fn render_table(&mut self) {
        if self.table_rows.is_empty() {
            return;
        }
        let num_cols = self.table_rows.iter().map(Vec::len).max().unwrap_or(0);
        if num_cols == 0 {
            return;
        }

        let syn = &self.styles.syntax;
        let border_st = self.bg_style(
            syn.style_for_token(SyntaxToken::Punctuation)
                .add_modifier(Modifier::DIM),
        );
        let header_st = self.bg_style(
            syn.style_for_token(SyntaxToken::Heading)
                .add_modifier(Modifier::BOLD),
        );
        let text_st = self.bg_style(self.styles.text);

        let mut nat_w = vec![3usize; num_cols];
        for row in &self.table_rows {
            for (c, cell) in row.iter().enumerate() {
                if c < num_cols {
                    let max_line_vis = split_spans_by_newline(cell)
                        .iter()
                        .map(|line| {
                            line.iter()
                                .map(|s| UnicodeWidthStr::width(s.content.as_ref()))
                                .sum::<usize>()
                        })
                        .max()
                        .unwrap_or(0);
                    nat_w[c] = nat_w[c].max(max_line_vis);
                }
            }
        }

        let overhead = num_cols * 3 + 1;
        let avail_text = self.width.saturating_sub(overhead).max(num_cols * 3);
        let mut col_widths = nat_w;
        while col_widths.iter().sum::<usize>() > avail_text {
            let Some((widest_c, &w)) = col_widths.iter().enumerate().max_by_key(|&(_, w)| w) else {
                break;
            };
            if w <= 3 {
                break;
            }
            col_widths[widest_c] -= 1;
        }

        let make_border = |left: char, mid: char, right: char| -> Line<'static> {
            let mut s = String::new();
            s.push(left);
            for (i, &w) in col_widths.iter().enumerate() {
                s.push_str(&"─".repeat(w + 2));
                s.push(if i + 1 < num_cols { mid } else { right });
            }
            Line::from(vec![Span::styled(s, border_st)])
        };

        self.output
            .push((self.table_start_line, make_border('┌', '┬', '┐')));

        for (r_idx, row) in self.table_rows.iter().enumerate() {
            let wrapped_cols: Vec<Vec<Vec<Span<'static>>>> = (0..num_cols)
                .map(|c| {
                    let cell = row.get(c).cloned().unwrap_or_default();
                    let styled_cell: Vec<Span<'static>> = if r_idx == 0 {
                        cell.into_iter()
                            .map(|sp| Span::styled(sp.content, header_st))
                            .collect()
                    } else {
                        cell
                    };
                    wrap_styled_spans(&styled_cell, col_widths[c])
                })
                .collect();

            let row_h = wrapped_cols.iter().map(Vec::len).max().unwrap_or(1);
            for h in 0..row_h {
                let mut line_spans = vec![Span::styled("│".to_string(), border_st)];
                for c in 0..num_cols {
                    let segs = wrapped_cols[c].get(h).cloned().unwrap_or_default();
                    let vis: usize = segs
                        .iter()
                        .map(|s| UnicodeWidthStr::width(s.content.as_ref()))
                        .sum();
                    let pad = col_widths[c].saturating_sub(vis);
                    let align = self
                        .table_alignments
                        .get(c)
                        .copied()
                        .unwrap_or(Alignment::None);
                    let (lpad, rpad) = match align {
                        Alignment::Right => (pad, 0),
                        Alignment::Center => (pad / 2, pad - pad / 2),
                        Alignment::Left | Alignment::None => (0, pad),
                    };
                    line_spans.push(Span::styled(" ".repeat(1 + lpad), text_st));
                    line_spans.extend(segs);
                    line_spans.push(Span::styled(" ".repeat(1 + rpad), text_st));
                    line_spans.push(Span::styled("│".to_string(), border_st));
                }
                self.output
                    .push((self.table_start_line + r_idx, Line::from(line_spans)));
            }

            if r_idx + 1 < self.table_rows.len() {
                self.output
                    .push((self.table_start_line + r_idx, make_border('├', '┼', '┤')));
            }
        }

        self.output.push((
            self.table_start_line + self.table_rows.len(),
            make_border('└', '┴', '┘'),
        ));
    }

    fn finish(mut self) -> Vec<(usize, Line<'static>)> {
        self.flush_line();
        self.output
    }
}

/// Splits styled spans on explicit `'\n'` line breaks (e.g. from `<br/>` in
/// table cells) and trims leading/trailing ASCII spaces on each logical line.
fn split_spans_by_newline(spans: &[Span<'static>]) -> Vec<Vec<Span<'static>>> {
    let mut lines: Vec<Vec<Span<'static>>> = vec![Vec::new()];
    for sp in spans {
        let style = sp.style;
        let parts: Vec<&str> = sp.content.split('\n').collect();
        for (idx, part) in parts.iter().enumerate() {
            if idx > 0 {
                lines.push(Vec::new());
            }
            if !part.is_empty() {
                lines
                    .last_mut()
                    .unwrap()
                    .push(Span::styled((*part).to_string(), style));
            }
        }
    }
    for line in &mut lines {
        // Trim leading spaces on each explicit line
        while let Some(first) = line.first_mut() {
            let trimmed = first.content.trim_start_matches(' ').to_string();
            if trimmed.is_empty() {
                line.remove(0);
            } else {
                first.content = Cow::Owned(trimmed);
                break;
            }
        }
        // Trim trailing spaces on each explicit line
        while let Some(last) = line.last_mut() {
            let trimmed = last.content.trim_end_matches(' ').to_string();
            if trimmed.is_empty() {
                line.pop();
            } else {
                last.content = Cow::Owned(trimmed);
                break;
            }
        }
    }
    lines
}

/// Wraps a sequence of styled Ratatui [`Span`]s to fit within `max_w` columns
/// while preserving per-span styles, explicit `'\n'` line breaks, and word
/// boundaries when possible.
fn wrap_styled_spans(spans: &[Span<'static>], max_w: usize) -> Vec<Vec<Span<'static>>> {
    let max_w = max_w.max(1);
    if spans.iter().any(|s| s.content.contains('\n')) {
        let mut all_rows: Vec<Vec<Span<'static>>> = Vec::new();
        for logical_line in split_spans_by_newline(spans) {
            all_rows.extend(wrap_single_line_spans(&logical_line, max_w));
        }
        if all_rows.is_empty() {
            all_rows.push(Vec::new());
        }
        return all_rows;
    }
    wrap_single_line_spans(spans, max_w)
}

fn wrap_single_line_spans(spans: &[Span<'static>], max_w: usize) -> Vec<Vec<Span<'static>>> {
    let total_vis: usize = spans
        .iter()
        .map(|s| UnicodeWidthStr::width(s.content.as_ref()))
        .sum();
    if total_vis == 0 {
        return vec![Vec::new()];
    }
    if total_vis <= max_w {
        return vec![spans.to_vec()];
    }

    let mut rows: Vec<Vec<Span<'static>>> = Vec::new();
    let mut cur_row: Vec<Span<'static>> = Vec::new();
    let mut cur_w = 0usize;

    let push_chunk = |row: &mut Vec<Span<'static>>, text: String, style: Style| {
        if text.is_empty() {
            return;
        }
        if let Some(last) = row.last_mut() {
            if last.style == style {
                last.content.to_mut().push_str(&text);
                return;
            }
        }
        row.push(Span::styled(text, style));
    };

    for sp in spans {
        let style = sp.style;
        let mut buf = String::new();
        for ch in sp.content.chars() {
            let cw = UnicodeWidthChar::width(ch).unwrap_or(0);
            if cur_w + cw > max_w && (cur_w > 0 || !buf.is_empty()) {
                push_chunk(&mut cur_row, std::mem::take(&mut buf), style);
                rows.push(std::mem::take(&mut cur_row));
                cur_w = 0;
                if ch == ' ' {
                    continue;
                }
            }
            buf.push(ch);
            cur_w += cw;
        }
        push_chunk(&mut cur_row, buf, style);
    }

    if !cur_row.is_empty() {
        rows.push(cur_row);
    }
    if rows.is_empty() {
        rows.push(Vec::new());
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines_to_plain(lines: &[(usize, Line<'static>)]) -> String {
        lines
            .iter()
            .map(|(_, l)| {
                l.spans
                    .iter()
                    .map(|s| s.content.as_ref())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn test_commonmark_tui_nul_replacement_and_inline_spacing() {
        let styles = ResolvedThemeStyles::default();
        let md = "hello\0world\n\nCheck **bold**, *italic*! See ([link](https://example.com)).\n";
        let lines = render_commonmark_lines(md, 70, &styles, CommonMarkRenderOptions::default());
        let plain = lines_to_plain(&lines);

        assert!(!plain.contains('\0'));
        assert!(plain.contains("hello\u{FFFD}world"), "got:\n{plain}");
        assert!(
            plain.contains("Check bold, italic! See (link)."),
            "inline punctuation spacing broken:\n{plain}"
        );
    }

    #[test]
    fn test_commonmark_tui_nested_quotes_lists_tasks_tables_html() {
        let styles = ResolvedThemeStyles::default();
        let md = "\
- [x] Done item
- [ ] Open item
  - Nested bullet

> Outer
> > Inner
>
> Back outer

| Left | Center | Right |
| :--- | :---: | ---: |
| a | b | ~~99~~ |

One<br>Two

<!-- ignored -->
<details><summary>Shown</summary></details>
";
        let lines = render_commonmark_lines(md, 60, &styles, CommonMarkRenderOptions::default());
        let plain = lines_to_plain(&lines);

        assert!(plain.contains("- [x] Done item"), "got:\n{plain}");
        assert!(plain.contains("- [ ] Open item"), "got:\n{plain}");
        assert!(plain.contains("  • Nested bullet"), "got:\n{plain}");
        assert!(plain.contains("│ │ Inner"), "got:\n{plain}");
        assert!(plain.contains("│ Back outer"), "got:\n{plain}");
        assert!(plain.contains("    99 │"), "right align missing:\n{plain}");
        assert!(plain.contains("One\nTwo"), "<br> break missing:\n{plain}");
        assert!(!plain.contains("ignored"));
        assert!(plain.contains("Shown"));

        // hide_completed_tasks omits `- [x] Done item`
        let hidden = render_commonmark_lines(
            md,
            60,
            &styles,
            CommonMarkRenderOptions {
                hide_completed_tasks: true,
                ..Default::default()
            },
        );
        let hidden_plain = lines_to_plain(&hidden);
        assert!(!hidden_plain.contains("Done item"));
        assert!(hidden_plain.contains("- [ ] Open item"));
    }

    #[test]
    fn test_nbsp_preserved_for_columnar_alignment() {
        let styles = ResolvedThemeStyles::default();
        let md = "\u{00A0}\u{00A0}CPU \u{00A0}\u{00A0}MEM  \n\u{00A0}01.2% \u{00A0}04.5%";
        let lines = render_commonmark_lines(
            md,
            60,
            &styles,
            CommonMarkRenderOptions {
                hide_completed_tasks: false,
                allow_bbcode: true,
                fill_background: true,
                soft_break_as_hard_break: false,
            },
        );
        let plain = lines_to_plain(&lines);
        assert!(
            plain.contains("\u{00A0}\u{00A0}CPU"),
            "leading NBSP padding must not be collapsed: {plain:?}"
        );
        assert!(
            plain.contains("CPU \u{00A0}\u{00A0}MEM"),
            "interior NBSP column spacing must be preserved: {plain:?}"
        );
    }

    #[test]
    fn test_bbcode_tags_render_across_pulldown_cmark_bracket_splits() {
        let styles = ResolvedThemeStyles::default();
        let md = "\
[bold]User:[/bold] [green]andrew[/green] [dim](local)[/dim]

See [red](https://example.com) and ``[dim](code)[/dim]``.

````markdown
```bash
[dim](fenced)[/dim]
```
````

```inline``` [dim](after-inline)[/dim]
";
        let lines = render_commonmark_lines(
            md,
            80,
            &styles,
            CommonMarkRenderOptions {
                hide_completed_tasks: false,
                allow_bbcode: true,
                fill_background: true,
                soft_break_as_hard_break: false,
            },
        );
        let plain = lines_to_plain(&lines);
        assert!(plain.contains("User: andrew (local)"), "got: {plain:?}");
        assert!(
            plain.contains("See red and [dim](code)[/dim]."),
            "real Markdown link and double-backtick code span must stay intact: {plain:?}"
        );
        assert!(
            plain.contains("[dim](fenced)[/dim]") && !plain.contains("\\(fenced)"),
            "4-backtick fenced code must not be escaped: {plain:?}"
        );
        assert!(
            plain.contains("inline (after-inline)"),
            "3-backtick inline code line must not latch fence: {plain:?}"
        );
        let has_bold_user = lines
            .iter()
            .flat_map(|(_, l)| l.spans.iter())
            .any(|s| s.content.contains("User:") && s.style.add_modifier.contains(Modifier::BOLD));
        let has_green_andrew = lines
            .iter()
            .flat_map(|(_, l)| l.spans.iter())
            .any(|s| s.content.contains("andrew") && s.style.fg == Some(Color::Green));
        let has_dim_local = lines
            .iter()
            .flat_map(|(_, l)| l.spans.iter())
            .any(|s| s.content.contains("(local)") && s.style.add_modifier.contains(Modifier::DIM));
        assert!(has_bold_user, "expected bold span for 'User:'");
        assert!(has_green_andrew, "expected green span for 'andrew'");
        assert!(has_dim_local, "expected dim span for '(local)'");
    }

    #[test]
    fn test_table_cell_br_and_bbcode_font_persistence() {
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

        let styles = ResolvedThemeStyles::default();
        let md = "\
| Canonical Name | Example |
| :--- | :--- |
| `serif-bold` | [font=\"serif-bold\"]serif-bold <br/> The quick brown fox[/font] |
| `unclosed` | [font=\"serif-bold\"]Leak check |
| `plain` | Should stay plain |

[font=\"serif-bold\"]Para line 1 <br/> Para line 2[/font]
";
        let lines = render_commonmark_lines(
            md,
            90,
            &styles,
            CommonMarkRenderOptions {
                hide_completed_tasks: false,
                allow_bbcode: true,
                fill_background: true,
                soft_break_as_hard_break: false,
            },
        );
        let plain = lines_to_plain(&lines);

        let sb1 = crate::unicode_font::UnicodeFont::SerifBold.transform("serif-bold");
        let sb2 = crate::unicode_font::UnicodeFont::SerifBold.transform("The quick brown fox");
        let row1 = plain.lines().find(|l| l.contains(&sb1));
        let row2 = plain.lines().find(|l| l.contains(&sb2));
        assert!(row1.is_some(), "expected first serif-bold line:\n{plain}");
        assert!(
            row2.is_some(),
            "expected second serif-bold line after <br/>:\n{plain}"
        );
        assert_ne!(
            row1, row2,
            "expected <br/> inside table cell to split onto separate rows:\n{plain}"
        );
        assert!(
            plain.contains("Should stay plain"),
            "unclosed [font=...] in previous cell must not leak into next cell:\n{plain}"
        );

        let p1 = crate::unicode_font::UnicodeFont::SerifBold.transform("Para line 1");
        let p2 = crate::unicode_font::UnicodeFont::SerifBold.transform("Para line 2");
        let prow1 = plain.lines().find(|l| l.contains(&p1));
        let prow2 = plain.lines().find(|l| l.contains(&p2));
        assert!(prow1.is_some(), "expected paragraph line 1:\n{plain}");
        assert!(
            prow2.is_some(),
            "expected paragraph line 2 after <br/> to stay serif-bold:\n{plain}"
        );
        assert_ne!(
            prow1, prow2,
            "expected <br/> inside paragraph to split lines:\n{plain}"
        );
        assert!(
            !plain.contains("<br") && !plain.contains("[font=") && !plain.contains("[/font]"),
            "raw tags must not leak into output:\n{plain}"
        );
    }

    #[test]
    fn test_inline_html_spinner_tag_renders_frame_and_label() {
        let styles = ResolvedThemeStyles::default();
        let md = "Status: <spinner style=\"ascii\">Working...</spinner>";
        let lines = render_commonmark_lines(
            md,
            60,
            &styles,
            CommonMarkRenderOptions {
                allow_bbcode: true,
                fill_background: true,
                ..Default::default()
            },
        );
        let plain: String = lines
            .into_iter()
            .map(|(_, l)| {
                l.spans
                    .into_iter()
                    .map(|s| s.content.into_owned())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            plain.contains("Status:") && plain.contains("Working..."),
            "expected Status and Working in rendered output: {plain:?}"
        );
        assert!(
            !plain.contains("<spinner") && !plain.contains("</spinner>"),
            "raw <spinner> tags must not leak: {plain:?}"
        );

        // Trailing punctuation after </spinner> must not get a stray space.
        let punct_lines = render_commonmark_lines(
            "<spinner style=\"ascii\">Loading</spinner>.",
            60,
            &styles,
            CommonMarkRenderOptions {
                allow_bbcode: true,
                fill_background: true,
                ..Default::default()
            },
        );
        let punct_plain: String = punct_lines
            .into_iter()
            .flat_map(|(_, l)| l.spans.into_iter().map(|s| s.content.into_owned()))
            .collect();
        assert!(
            punct_plain.contains("Loading.") && !punct_plain.contains("Loading ."),
            "expected no space before period: {punct_plain:?}"
        );
    }
}

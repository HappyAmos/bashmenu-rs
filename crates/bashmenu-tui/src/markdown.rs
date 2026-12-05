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
    let text = sanitized.as_ref();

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
                            Style::default()
                                .fg(Color::Green)
                                .add_modifier(Modifier::BOLD),
                        )
                    } else {
                        self.bg_style(
                            Style::default()
                                .fg(Color::Yellow)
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
            && crate::bbcode::strip_bbcode(text) != text
        {
            for sp in crate::bbcode::parse_bbcode_spans(text, style) {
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
        let starts_ws = text.chars().next().is_some_and(char::is_whitespace);
        let ends_ws = text.chars().next_back().is_some_and(char::is_whitespace);
        if starts_ws && !self.current_spans.is_empty() {
            self.pending_space = true;
        }
        let mut emitted = false;
        for (idx, word) in text.split_whitespace().enumerate() {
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

        for (event, range) in parser {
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
                    self.flush_line();
                    self.blockquote_depth = self.blockquote_depth.saturating_sub(1);
                }
                Event::Start(Tag::CodeBlock(kind)) => {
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
                    self.current_cell.clear();
                }
                Event::End(TagEnd::TableCell) => {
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
                    if self.image_dest.is_some() {
                        self.image_alt.push_str(&text);
                    } else if self.heading_level.is_some() {
                        let base = self.heading_base_style();
                        let st = self.active_inline_style(base);
                        self.heading_spans
                            .push(Span::styled(text.into_string(), st));
                    } else if self.in_code_block {
                        self.code_block_text.push_str(&text);
                    } else if self.in_table {
                        let st = self.active_inline_style(self.styles.text);
                        self.current_cell.push(Span::styled(text.into_string(), st));
                    } else {
                        self.emit_styled_text(&text, raw_line);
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
                    } else if !self.current_spans.is_empty() {
                        self.pending_space = true;
                    }
                }
                Event::HardBreak => {
                    if self.in_table {
                        self.current_cell.push(Span::styled(
                            " ".to_string(),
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
                    " ".to_string(),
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
                    let vis: usize = cell
                        .iter()
                        .map(|s| UnicodeWidthStr::width(s.content.as_ref()))
                        .sum();
                    nat_w[c] = nat_w[c].max(vis);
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

/// Wraps a sequence of styled Ratatui [`Span`]s to fit within `max_w` columns
/// while preserving per-span styles and word boundaries when possible.
fn wrap_styled_spans(spans: &[Span<'static>], max_w: usize) -> Vec<Vec<Span<'static>>> {
    let max_w = max_w.max(1);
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
}

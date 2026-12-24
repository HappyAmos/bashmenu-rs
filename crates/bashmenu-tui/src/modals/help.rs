//! Scrollable markdown help modal.

use super::note_viewer::wrap_footer_tokens;
use crate::marquee::{get_marquee_slice, MarqueeTracker};
use crate::style::ResolvedThemeStyles;
use crossterm::event::{KeyCode, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use unicode_width::UnicodeWidthStr;

/// Scrollable markdown / text help modal
#[derive(Debug, Clone)]
pub struct HelpModal {
    /// Dialog title header
    pub title: String,
    /// Unmodified source markdown or text string
    pub raw_content: String,
    /// Pre-split lines of help text for rendering
    pub lines: Vec<String>,
    /// Vertical scroll offset in lines
    pub scroll_offset: usize,
    /// Last computed maximum scroll offset from `render()` for clamping scroll input
    last_max_scroll: std::cell::Cell<Option<usize>>,
    /// Horizontal marquee ticker for overflowing value cells in 3-column tables
    pub marquee: MarqueeTracker,
    /// Whether overflowing cells in the final column of 3+ column tables scroll via marquee
    pub marquee_last_col: bool,
    /// Whether the final column of tables parses BBCode formatting tags (for live previews)
    pub bbcode_last_col: bool,
}

impl HelpModal {
    /// Constructs a new help modal with the given title and text content.
    pub fn new(title: impl Into<String>, content: &str) -> Self {
        let lines: Vec<String> = content.lines().map(|s| s.to_string()).collect();
        Self {
            title: title.into(),
            raw_content: content.to_string(),
            lines,
            scroll_offset: 0,
            last_max_scroll: std::cell::Cell::new(None),
            marquee: MarqueeTracker::default(),
            marquee_last_col: false,
            bbcode_last_col: false,
        }
    }

    /// Enables or disables single-line marquee scrolling for overflowing cells in the
    /// final column of 3+ column Markdown tables (such as the live Value column).
    pub fn with_value_marquee(mut self, enabled: bool) -> Self {
        self.marquee_last_col = enabled;
        self
    }

    /// Enables or disables BBCode tag parsing in the final column of Markdown tables
    /// (used by the Markdown syntax reference modal to render styled examples).
    pub fn with_last_col_bbcode(mut self, enabled: bool) -> Self {
        self.bbcode_last_col = enabled;
        self
    }

    /// Advances the table value marquee ticker. Returns `true` when offset advanced.
    pub fn tick_marquee(&mut self) -> bool {
        if !self.marquee_last_col {
            return false;
        }
        self.marquee.tick()
    }

    /// Handles keyboard input. Returns `true` when dismissed.
    pub fn handle_key(&mut self, code: KeyCode) -> bool {
        match code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Enter => true,
            KeyCode::Up | KeyCode::Char('k') => {
                let cur = self
                    .last_max_scroll
                    .get()
                    .map_or(self.scroll_offset, |m| self.scroll_offset.min(m));
                self.scroll_offset = cur.saturating_sub(1);
                false
            }
            KeyCode::Down | KeyCode::Char('j') => {
                let next = self.scroll_offset.saturating_add(1);
                self.scroll_offset = self.last_max_scroll.get().map_or(next, |m| next.min(m));
                false
            }
            KeyCode::PageUp => {
                let cur = self
                    .last_max_scroll
                    .get()
                    .map_or(self.scroll_offset, |m| self.scroll_offset.min(m));
                self.scroll_offset = cur.saturating_sub(15);
                false
            }
            KeyCode::PageDown => {
                let next = self.scroll_offset.saturating_add(15);
                self.scroll_offset = self.last_max_scroll.get().map_or(next, |m| next.min(m));
                false
            }
            KeyCode::Home => {
                self.scroll_offset = 0;
                false
            }
            KeyCode::End => {
                self.scroll_offset = self
                    .last_max_scroll
                    .get()
                    .unwrap_or_else(|| self.lines.len().saturating_sub(10));
                false
            }
            _ => false,
        }
    }

    /// Returns the target dialog dimensions for this modal.
    pub fn dialog_dimensions(&self, area: Rect) -> (u16, u16) {
        let dialog_w = ((area.width as f32 * 0.90) as u16).clamp(30, 100);
        let dialog_h = ((area.height as f32 * 0.80) as u16).clamp(10, 40);
        (dialog_w, dialog_h)
    }

    /// Handles mouse event
    pub fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) -> bool {
        match mouse.kind {
            MouseEventKind::ScrollDown => {
                let next = self.scroll_offset.saturating_add(2);
                self.scroll_offset = self.last_max_scroll.get().map_or(next, |m| next.min(m));
                false
            }
            MouseEventKind::ScrollUp => {
                let cur = self
                    .last_max_scroll
                    .get()
                    .map_or(self.scroll_offset, |m| self.scroll_offset.min(m));
                self.scroll_offset = cur.saturating_sub(2);
                false
            }
            MouseEventKind::Down(crossterm::event::MouseButton::Left) => {
                let dialog_w = ((area.width as f32 * 0.90) as u16)
                    .min(area.width.saturating_sub(4))
                    .max(20);
                let dialog_h = (area.height.saturating_sub(2)).max(10);
                let footer_tokens = [
                    "[UP/DN/PGUP/PGDN]: Scroll",
                    "|",
                    "[HOME/END]: Top/Bottom",
                    "|",
                    "[ESC/ENTER]: Close",
                ];
                let approx_footer_w = dialog_w.saturating_sub(4) as usize;
                let footer_lines = wrap_footer_tokens(&footer_tokens, approx_footer_w);
                let footer_h = footer_lines.len().max(1);

                let layout = crate::active_modal_layout(crate::ModalLayoutKind::Universal);
                let flags = crate::ModalEvalFlags::default()
                    .with_flag("has_footer", true)
                    .with_height("footer", (footer_h + 1) as u16);
                let geom =
                    super::frame::solve_modal_in_area(area, dialog_w, dialog_h, &layout, &flags);
                if super::frame::is_window_close_button_clicked(
                    geom.window_rect,
                    mouse.row,
                    mouse.column,
                ) {
                    return true;
                }
                let footer_rect = geom.slot("modal-footer").unwrap_or_else(|| {
                    Rect::new(
                        geom.inner_rect.x,
                        geom.inner_rect.y
                            + geom.inner_rect.height.saturating_sub(1 + footer_h as u16),
                        geom.inner_rect.width,
                        (footer_h + 1) as u16,
                    )
                });
                mouse.row >= footer_rect.y
                    && mouse.row < footer_rect.y + footer_rect.height
                    && mouse.column >= footer_rect.x
                    && mouse.column < footer_rect.x + footer_rect.width
            }
            _ => false,
        }
    }

    /// Renders help modal driven by `modal.html`.
    pub fn render(&self, area: Rect, styles: &ResolvedThemeStyles, buf: &mut Buffer) -> Rect {
        // Expand to 90% of screen width within margins
        let dialog_w = ((area.width as f32 * 0.90) as u16)
            .min(area.width.saturating_sub(4))
            .max(20);
        let dialog_h = (area.height.saturating_sub(2)).max(10);

        let footer_tokens = [
            "[UP/DN/PGUP/PGDN]: Scroll",
            "|",
            "[HOME/END]: Top/Bottom",
            "|",
            "[ESC/ENTER]: Close",
        ];
        let approx_footer_w = dialog_w.saturating_sub(4) as usize;
        let footer_lines = wrap_footer_tokens(&footer_tokens, approx_footer_w);
        let footer_h = footer_lines.len().max(1);

        let layout = crate::active_modal_layout(crate::ModalLayoutKind::Universal);
        let flags = crate::ModalEvalFlags::default()
            .with_flag("has_footer", true)
            .with_height("footer", (footer_h + 1) as u16);
        let geom = super::frame::render_modal_with_layout(
            area,
            dialog_w,
            dialog_h,
            &self.title,
            styles,
            buf,
            &layout,
            &flags,
        );
        let inner = super::frame::compute_modal_inner(area, dialog_w, dialog_h);
        let body_rect = geom.slot("modal-body").unwrap_or(geom.inner_rect);
        let content_h = body_rect.height.saturating_sub(1) as usize;
        let avail_w = body_rect.width.saturating_sub(2) as usize;

        // Collect wrapped lines with formatting tags
        let mut wrapped_lines: Vec<ratatui::text::Line<'static>> = Vec::new();
        let mut in_code_block: Option<(char, usize)> = None;

        let raw_lines: Vec<&str> = self.raw_content.lines().collect();
        let mut line_idx = 0;

        while line_idx < raw_lines.len() {
            let line = raw_lines[line_idx];
            let trimmed = line.trim();

            // 1. Fenced code block delimiters (CommonMark fence char + length matching)
            let fence_style = styles
                .syntax
                .punctuation
                .bg(styles.background)
                .add_modifier(Modifier::DIM);
            if let Some((open_ch, open_len)) = in_code_block {
                if trimmed.len() >= open_len && trimmed.chars().all(|c| c == open_ch) {
                    in_code_block = None;
                    wrapped_lines.push(ratatui::text::Line::from(vec![
                        ratatui::text::Span::styled(line.to_string(), fence_style),
                    ]));
                    line_idx += 1;
                    continue;
                }
            } else if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                let fence_ch = trimmed.chars().next().unwrap_or('`');
                let fence_len = trimmed.chars().take_while(|&c| c == fence_ch).count();
                in_code_block = Some((fence_ch, fence_len));
                wrapped_lines.push(ratatui::text::Line::from(vec![
                    ratatui::text::Span::styled(line.to_string(), fence_style),
                ]));
                line_idx += 1;
                continue;
            }

            // 2. Lines inside code block
            if in_code_block.is_some() {
                let code_style = styles.syntax.code.bg(styles.background);
                let wrapped = wrap_help_text(line, avail_w);
                for wl in wrapped {
                    wrapped_lines.push(ratatui::text::Line::from(vec![
                        ratatui::text::Span::styled(wl, code_style),
                    ]));
                }
                line_idx += 1;
                continue;
            }

            // 3. Markdown Tables
            if is_table_row(trimmed)
                && line_idx + 1 < raw_lines.len()
                && is_table_delimiter(raw_lines[line_idx + 1].trim())
            {
                let mut table_rows: Vec<Vec<String>> = Vec::new();
                table_rows.push(parse_cells(trimmed));
                line_idx += 2; // skip header and delimiter

                while line_idx < raw_lines.len() && is_table_row(raw_lines[line_idx].trim()) {
                    table_rows.push(parse_cells(raw_lines[line_idx].trim()));
                    line_idx += 1;
                }

                render_table(
                    &table_rows,
                    avail_w,
                    styles,
                    self.marquee_last_col,
                    self.bbcode_last_col,
                    self.marquee.offset,
                    &mut wrapped_lines,
                );
                continue;
            }

            // 4. Section Headings, Horizontal Rules, Blockquotes & Markdown Body Lines
            if trimmed.starts_with("# ") {
                let heading_style = styles
                    .syntax
                    .heading
                    .bg(styles.background)
                    .add_modifier(Modifier::BOLD);
                let wrapped = wrap_help_text(line, avail_w);
                for wl in wrapped {
                    wrapped_lines.push(ratatui::text::Line::from(vec![
                        ratatui::text::Span::styled(wl, heading_style),
                    ]));
                }
            } else if trimmed.starts_with("## ") {
                let heading_style = styles
                    .syntax
                    .heading_2
                    .bg(styles.background)
                    .add_modifier(Modifier::BOLD);
                let wrapped = wrap_help_text(line, avail_w);
                for wl in wrapped {
                    wrapped_lines.push(ratatui::text::Line::from(vec![
                        ratatui::text::Span::styled(wl, heading_style),
                    ]));
                }
            } else if trimmed.starts_with("### ") {
                let heading_style = styles
                    .syntax
                    .heading_3
                    .bg(styles.background)
                    .add_modifier(Modifier::BOLD);
                let wrapped = wrap_help_text(line, avail_w);
                for wl in wrapped {
                    wrapped_lines.push(ratatui::text::Line::from(vec![
                        ratatui::text::Span::styled(wl, heading_style),
                    ]));
                }
            } else if trimmed == "---" || trimmed == "***" {
                let div_ch = styles.divider_char.as_str();
                let rule = div_ch.repeat(avail_w.max(1));
                wrapped_lines.push(ratatui::text::Line::from(vec![
                    ratatui::text::Span::styled(rule, styles.divider.bg(styles.background)),
                ]));
            } else if let Some(quoted) = trimmed.strip_prefix("> ") {
                let quote_style = styles
                    .syntax
                    .quote
                    .bg(styles.background)
                    .add_modifier(Modifier::ITALIC);
                let wrapped = wrap_help_text(&format!("│ {}", quoted), avail_w);
                for wl in wrapped {
                    wrapped_lines.push(ratatui::text::Line::from(vec![
                        ratatui::text::Span::styled(wl, quote_style),
                    ]));
                }
            } else {
                let wrapped = wrap_help_text(line, avail_w);
                for wl in wrapped {
                    let spans = parse_inline_markdown_spans(&wl, styles);
                    wrapped_lines.push(ratatui::text::Line::from(spans));
                }
            }

            line_idx += 1;
        }

        let max_scroll = wrapped_lines.len().saturating_sub(content_h);
        self.last_max_scroll.set(Some(max_scroll));
        let eff_scroll = self.scroll_offset.min(max_scroll);

        for (i, line) in wrapped_lines
            .iter()
            .skip(eff_scroll)
            .take(content_h)
            .enumerate()
        {
            let y = inner.y + 1 + i as u16;
            buf.set_line(inner.x + 2, y, line, avail_w as u16);
        }

        // Render wrapped footer help lines inside solved modal-footer slot
        if let Some(footer_rect) = geom.slot("modal-footer") {
            let mut footer_style = styles.help_text;
            if footer_style.bg.is_none() || footer_style.bg == Some(Color::Reset) {
                footer_style = footer_style.bg(styles.background);
            }
            let avail_footer_w = footer_rect.width as usize;
            for (idx, line) in footer_lines.iter().enumerate() {
                let y = footer_rect.y + idx as u16;
                if y >= footer_rect.y + footer_rect.height {
                    break;
                }
                let clipped: String = line.chars().take(avail_footer_w).collect();
                let footer_x =
                    footer_rect.x + (footer_rect.width.saturating_sub(clipped.len() as u16) / 2);
                buf.set_string(footer_x, y, &clipped, footer_style);
            }
        }

        inner
    }
}

/// Breaks a single over-wide token into chunks of at most `max_w` display columns,
/// preferring natural separator boundaries (`:`, `|`, `/`, `,`) when possible.
fn split_overwide_word(word: &str, max_w: usize) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut remaining = word;
    while !remaining.is_empty() {
        if UnicodeWidthStr::width(remaining) <= max_w {
            chunks.push(remaining.to_string());
            break;
        }
        let mut width_so_far = 0usize;
        let mut hard_split = 0usize;
        let mut soft_split: Option<usize> = None;
        for (idx, ch) in remaining.char_indices() {
            let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
            if width_so_far + cw > max_w {
                break;
            }
            width_so_far += cw;
            let next_idx = idx + ch.len_utf8();
            hard_split = next_idx;
            if matches!(ch, ':' | '|' | '/' | ',') && width_so_far >= max_w / 3 {
                soft_split = Some(next_idx);
            }
        }
        let split_at = soft_split
            .unwrap_or(hard_split)
            .max(remaining.chars().next().map(|c| c.len_utf8()).unwrap_or(1));
        chunks.push(remaining[..split_at].to_string());
        remaining = &remaining[split_at..];
    }
    chunks
}

/// Simple word wrapper for help modal text using Unicode display widths.
fn wrap_help_text(text: &str, max_w: usize) -> Vec<String> {
    if max_w == 0 {
        return Vec::new();
    }
    if UnicodeWidthStr::width(text) <= max_w {
        return vec![text.to_string()];
    }

    let mut result = Vec::new();
    let mut current = String::new();
    let mut current_w = 0usize;

    for word in text.split_whitespace() {
        let word_w = UnicodeWidthStr::width(word);
        if word_w > max_w {
            if !current.is_empty() {
                result.push(std::mem::take(&mut current));
                current_w = 0;
            }
            let mut parts = split_overwide_word(word, max_w);
            if let Some(last) = parts.pop() {
                result.extend(parts);
                current_w = UnicodeWidthStr::width(last.as_str());
                current = last;
            }
        } else if current.is_empty() {
            current.push_str(word);
            current_w = word_w;
        } else if current_w + 1 + word_w <= max_w {
            current.push(' ');
            current.push_str(word);
            current_w += 1 + word_w;
        } else {
            result.push(current);
            current = word.to_string();
            current_w = word_w;
        }
    }

    if !current.is_empty() {
        result.push(current);
    }

    if result.is_empty() {
        result.push(String::new());
    }

    result
}

use super::frame::{
    is_markdown_table_delimiter as is_table_delimiter, is_markdown_table_row as is_table_row,
    parse_markdown_table_cells as parse_cells, shrink_table_columns,
};

/// Computes table column widths and converts parsed table rows into styled Ratatui Lines.
fn render_table(
    table_rows: &[Vec<String>],
    avail_w: usize,
    styles: &ResolvedThemeStyles,
    marquee_last_col: bool,
    bbcode_last_col: bool,
    marquee_offset: usize,
    wrapped_lines: &mut Vec<ratatui::text::Line<'static>>,
) {
    if table_rows.is_empty() {
        return;
    }
    let cols = table_rows[0].len();
    if cols == 0 {
        return;
    }

    let mut col_widths = vec![0usize; cols];
    for (r_idx, row) in table_rows.iter().enumerate() {
        for (c, cw) in col_widths.iter_mut().enumerate() {
            let len = row
                .get(c)
                .map(|s| {
                    if bbcode_last_col && r_idx > 0 && c == cols - 1 {
                        crate::bbcode::visible_text_len(s)
                    } else {
                        UnicodeWidthStr::width(s.as_str())
                    }
                })
                .unwrap_or(0);
            *cw = (*cw).max(len);
        }
    }

    shrink_table_columns(&mut col_widths, avail_w);

    let use_last_col_marquee = marquee_last_col && cols >= 3;

    let border_style = Style::default().fg(styles.border).bg(styles.background);
    let header_style = styles
        .title
        .bg(styles.background)
        .add_modifier(Modifier::BOLD);
    let code_col_style = styles
        .accent
        .bg(styles.background)
        .add_modifier(Modifier::BOLD);
    let text_col_style = styles.text.bg(styles.background);

    // 1. Top Border: ┌─────┬─────┐
    let mut top_spans = Vec::new();
    top_spans.push(ratatui::text::Span::styled("┌", border_style));
    for (c, &cw) in col_widths.iter().enumerate() {
        top_spans.push(ratatui::text::Span::styled(
            "─".repeat(cw + 2),
            border_style,
        ));
        if c + 1 < cols {
            top_spans.push(ratatui::text::Span::styled("┬", border_style));
        }
    }
    top_spans.push(ratatui::text::Span::styled("┐", border_style));
    wrapped_lines.push(ratatui::text::Line::from(top_spans));

    // 2. Header Row: │ Header 1 │ Header 2 │
    let mut hdr_spans = Vec::new();
    hdr_spans.push(ratatui::text::Span::styled("│", border_style));
    for (c, &cw) in col_widths.iter().enumerate() {
        let cell_text = table_rows[0].get(c).map(|s| s.as_str()).unwrap_or("");
        let cell_vis = UnicodeWidthStr::width(cell_text);
        let pad = cw.saturating_sub(cell_vis);
        hdr_spans.push(ratatui::text::Span::styled(
            format!(" {}{} ", cell_text, " ".repeat(pad)),
            header_style,
        ));
        hdr_spans.push(ratatui::text::Span::styled("│", border_style));
    }
    wrapped_lines.push(ratatui::text::Line::from(hdr_spans));

    // 3. Header Separator: ├─────┼─────┤
    let mut mid_spans = Vec::new();
    mid_spans.push(ratatui::text::Span::styled("├", border_style));
    for (c, &cw) in col_widths.iter().enumerate() {
        mid_spans.push(ratatui::text::Span::styled(
            "─".repeat(cw + 2),
            border_style,
        ));
        if c + 1 < cols {
            mid_spans.push(ratatui::text::Span::styled("┼", border_style));
        }
    }
    mid_spans.push(ratatui::text::Span::styled("┤", border_style));
    wrapped_lines.push(ratatui::text::Line::from(mid_spans));

    // 4. Data Rows (with subtle row dividers between entries)
    let data_count = table_rows.len().saturating_sub(1);
    for (row_idx, r) in table_rows.iter().skip(1).enumerate() {
        let cell_lines: Vec<Vec<String>> = (0..cols)
            .map(|c| {
                let cell_text = r.get(c).map(|s| s.as_str()).unwrap_or("");
                if bbcode_last_col && c == cols - 1 {
                    vec![crate::bbcode::truncate_to_width(cell_text, col_widths[c])]
                } else if use_last_col_marquee && c == cols - 1 {
                    let vis_w = UnicodeWidthStr::width(cell_text);
                    if vis_w > col_widths[c] {
                        vec![get_marquee_slice(
                            cell_text,
                            col_widths[c],
                            marquee_offset,
                            &styles.marquee_char,
                            styles.marquee_gap,
                        )]
                    } else {
                        vec![cell_text.to_string()]
                    }
                } else {
                    wrap_help_text(cell_text, col_widths[c])
                }
            })
            .collect();
        let row_height = cell_lines.iter().map(|l| l.len()).max().unwrap_or(1);
        for h in 0..row_height {
            let mut row_spans = Vec::new();
            row_spans.push(ratatui::text::Span::styled("│", border_style));
            for c in 0..cols {
                let line_text = cell_lines[c].get(h).map(|s| s.as_str()).unwrap_or("");
                let cell_style = if c == 0 {
                    code_col_style
                } else {
                    text_col_style
                };
                if bbcode_last_col && c == cols - 1 {
                    let cell_vis = crate::bbcode::visible_text_len(line_text);
                    let pad = col_widths[c].saturating_sub(cell_vis);
                    let syntax_col = r.first().map(|s| s.as_str()).unwrap_or("");
                    row_spans.push(ratatui::text::Span::styled(" ", cell_style));
                    row_spans.extend(render_themed_example_spans(
                        line_text, syntax_col, styles, cell_style,
                    ));
                    row_spans.push(ratatui::text::Span::styled(
                        format!("{} ", " ".repeat(pad)),
                        cell_style,
                    ));
                } else {
                    let cell_vis = UnicodeWidthStr::width(line_text);
                    let pad = col_widths[c].saturating_sub(cell_vis);
                    row_spans.push(ratatui::text::Span::styled(
                        format!(" {}{} ", line_text, " ".repeat(pad)),
                        cell_style,
                    ));
                }
                row_spans.push(ratatui::text::Span::styled("│", border_style));
            }
            wrapped_lines.push(ratatui::text::Line::from(row_spans));
        }
        if row_idx + 1 < data_count {
            let mut div_spans = Vec::new();
            div_spans.push(ratatui::text::Span::styled("├", border_style));
            for (c, &cw) in col_widths.iter().enumerate() {
                div_spans.push(ratatui::text::Span::styled(
                    "─".repeat(cw + 2),
                    border_style,
                ));
                if c + 1 < cols {
                    div_spans.push(ratatui::text::Span::styled("┼", border_style));
                }
            }
            div_spans.push(ratatui::text::Span::styled("┤", border_style));
            wrapped_lines.push(ratatui::text::Line::from(div_spans));
        }
    }

    // 5. Bottom Border: └─────┴─────┘
    let mut bot_spans = Vec::new();
    bot_spans.push(ratatui::text::Span::styled("└", border_style));
    for (c, &cw) in col_widths.iter().enumerate() {
        bot_spans.push(ratatui::text::Span::styled(
            "─".repeat(cw + 2),
            border_style,
        ));
        if c + 1 < cols {
            bot_spans.push(ratatui::text::Span::styled("┴", border_style));
        }
    }
    bot_spans.push(ratatui::text::Span::styled("┘", border_style));
    wrapped_lines.push(ratatui::text::Line::from(bot_spans));
}

/// Renders a Markdown Reference `Rendered Example` cell using the active theme's
/// syntax palette (falling back to BBCode spans for inline emphasis/formatting).
fn render_themed_example_spans(
    line_text: &str,
    syntax_col: &str,
    styles: &ResolvedThemeStyles,
    base_style: Style,
) -> Vec<ratatui::text::Span<'static>> {
    let syntax_trim = syntax_col.trim();
    let themed_override = if syntax_trim.starts_with("`# ") {
        Some(
            styles
                .syntax
                .heading
                .bg(styles.background)
                .add_modifier(Modifier::BOLD),
        )
    } else if syntax_trim.starts_with("`## ") {
        Some(
            styles
                .syntax
                .heading_2
                .bg(styles.background)
                .add_modifier(Modifier::BOLD),
        )
    } else if syntax_trim.starts_with("`### ") {
        Some(
            styles
                .syntax
                .heading_3
                .bg(styles.background)
                .add_modifier(Modifier::BOLD),
        )
    } else if syntax_trim.contains("`code`") || syntax_trim.contains("```") {
        Some(styles.syntax.code.bg(styles.background))
    } else if syntax_trim.starts_with("`> ") {
        Some(
            styles
                .syntax
                .quote
                .bg(styles.background)
                .add_modifier(Modifier::ITALIC),
        )
    } else if syntax_trim.starts_with("`[") {
        Some(
            styles
                .syntax
                .link
                .bg(styles.background)
                .add_modifier(Modifier::UNDERLINED),
        )
    } else if syntax_trim.starts_with("`---`") {
        Some(styles.divider.bg(styles.background))
    } else {
        None
    };

    if let Some(st) = themed_override {
        let plain = crate::bbcode::strip_bbcode(line_text);
        vec![ratatui::text::Span::styled(plain, st)]
    } else {
        crate::bbcode::parse_bbcode_spans(line_text, base_style)
    }
}

/// Parses lightweight inline Markdown (`**bold**`, `*italic*`, `` `code` ``,
/// `~~strike~~`) on body lines using the active theme's `styles`.
fn parse_inline_markdown_spans(
    text: &str,
    styles: &ResolvedThemeStyles,
) -> Vec<ratatui::text::Span<'static>> {
    let base_style = styles.text.bg(styles.background);
    let code_style = styles.syntax.code.bg(styles.background);
    let bold_style = styles
        .syntax
        .emphasis
        .bg(styles.background)
        .add_modifier(Modifier::BOLD);
    let italic_style = styles
        .syntax
        .emphasis
        .bg(styles.background)
        .add_modifier(Modifier::ITALIC);
    let strike_style = base_style.add_modifier(Modifier::CROSSED_OUT);

    let mut spans = Vec::new();
    let mut rest = text;
    let mut plain = String::new();

    let flush_plain = |plain: &mut String, spans: &mut Vec<ratatui::text::Span<'static>>| {
        if !plain.is_empty() {
            spans.push(ratatui::text::Span::styled(
                std::mem::take(plain),
                base_style,
            ));
        }
    };

    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix('`') {
            if let Some(end) = after.find('`') {
                if end > 0 {
                    flush_plain(&mut plain, &mut spans);
                    spans.push(ratatui::text::Span::styled(
                        after[..end].to_string(),
                        code_style,
                    ));
                    rest = &after[end + 1..];
                    continue;
                }
            }
        } else if let Some(after) = rest.strip_prefix("**") {
            if let Some(end) = after.find("**") {
                if end > 0 {
                    flush_plain(&mut plain, &mut spans);
                    spans.push(ratatui::text::Span::styled(
                        after[..end].to_string(),
                        bold_style,
                    ));
                    rest = &after[end + 2..];
                    continue;
                }
            }
        } else if let Some(after) = rest.strip_prefix("~~") {
            if let Some(end) = after.find("~~") {
                if end > 0 {
                    flush_plain(&mut plain, &mut spans);
                    spans.push(ratatui::text::Span::styled(
                        after[..end].to_string(),
                        strike_style,
                    ));
                    rest = &after[end + 2..];
                    continue;
                }
            }
        } else if let Some(after) = rest.strip_prefix('*') {
            if !after.starts_with('*') && !after.starts_with(' ') {
                if let Some(end) = after.find('*') {
                    if end > 0 {
                        flush_plain(&mut plain, &mut spans);
                        spans.push(ratatui::text::Span::styled(
                            after[..end].to_string(),
                            italic_style,
                        ));
                        rest = &after[end + 1..];
                        continue;
                    }
                }
            }
        }
        let ch = rest.chars().next().unwrap_or(' ');
        plain.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    flush_plain(&mut plain, &mut spans);
    if spans.is_empty() {
        spans.push(ratatui::text::Span::styled(String::new(), base_style));
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_help_modal_3col_table_value_marquee() {
        let md = "\
## System & Path Placeholders
| Macro | Description | Value |
| :--- | :--- | :--- |
| {bashmenu_yml} | Currently loaded bashmenu.yml | /very/long/path/to/configuration/directory/bashmenu.yml |
";
        let mut modal = HelpModal::new("Placeholders", md).with_value_marquee(true);
        let styles = ResolvedThemeStyles::default();
        let area = Rect::new(0, 0, 70, 20);

        // Render initial frame (offset 0)
        let mut buf0 = Buffer::empty(area);
        modal.render(area, &styles, &mut buf0);
        let frame0: String = (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buf0[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");

        // Advance past the 4-tick initial pause and tick several steps
        for _ in 0..8 {
            modal.tick_marquee();
        }
        assert!(modal.marquee.offset > 0);

        let mut buf1 = Buffer::empty(area);
        modal.render(area, &styles, &mut buf1);
        let frame1: String = (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buf1[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");

        assert!(frame0.contains("{bashmenu_yml}"));
        assert_ne!(
            frame0, frame1,
            "Overflowing value cell should scroll horizontally via marquee"
        );
    }

    #[test]
    fn test_help_modal_nested_fenced_code_blocks() {
        let md = "\
~~~markdown
```bashmenu-bash: id=\"greet\"
echo hi
```
After inner fence
~~~
Outside text
";
        let modal = HelpModal::new("Nested Fence", md);
        let styles = ResolvedThemeStyles::default();
        let area = Rect::new(0, 0, 60, 20);
        let mut buf = Buffer::empty(area);
        let inner = modal.render(area, &styles, &mut buf);

        // Find the row containing "After inner fence" — it must still use syntax.code (inside outer ~~~)
        let code_fg = styles.syntax.code.fg.unwrap_or(Color::Green);
        let mut found_after = false;
        let mut found_outside = false;
        for y in inner.y..inner.y + inner.height {
            let row_text: String = (inner.x..inner.x + inner.width)
                .map(|x| buf[(x, y)].symbol())
                .collect();
            if let Some(col) = row_text.find("After inner fence") {
                found_after = true;
                assert_eq!(
                    buf[(inner.x + col as u16, y)].fg,
                    code_fg,
                    "Line after inner backtick fence must remain inside outer tilde code block"
                );
            }
            if let Some(col) = row_text.find("Outside text") {
                found_outside = true;
                assert_ne!(
                    buf[(inner.x + col as u16, y)].fg,
                    code_fg,
                    "Line after closing tilde fence must be normal text"
                );
            }
        }
        assert!(found_after, "Expected 'After inner fence' to be rendered");
        assert!(found_outside, "Expected 'Outside text' to be rendered");
    }

    #[test]
    fn test_markdown_reference_is_vanilla_and_macros_documents_interactive_schema() {
        let md = bashmenu_core::markdown_reference_text();
        assert!(md.contains("# Markdown Syntax Reference"));
        assert!(md.contains("**Bold**"));
        assert!(!md.contains("interactive: true"));
        assert!(!md.contains("bashmenu-bash"));

        let cfg = bashmenu_core::BashMenuConfig::default();
        let ctx = bashmenu_core::MacroContext::new(&cfg);
        let macros = bashmenu_core::render_placeholder_help_text(&ctx);
        for needle in [
            "interactive: true",
            "{imarkdown:<path>}",
            "#!/usr/bin/env -S bashmenu --imarkdown",
            "{input:",
            "{radio:",
            "{checkbox:",
            "{button:",
            "{run:",
            "{page:",
            "page=\"page1\"",
            "clipboard-copy",
            "{clear}",
            "{id:",
            "bashmenu-bash: id=",
        ] {
            assert!(
                macros.contains(needle),
                "render_placeholder_help_text() must document `{needle}`"
            );
        }

        let modal = HelpModal::new("Placeholders & Macros", &macros);
        let styles = ResolvedThemeStyles::default();
        let area = Rect::new(0, 0, 90, 30);
        let mut buf = Buffer::empty(area);
        modal.render(area, &styles, &mut buf);
    }

    #[test]
    fn test_markdown_reference_renders_styled_example_column() {
        let md = bashmenu_core::markdown_reference_text();
        assert!(md.contains("Rendered Example"));

        let modal = HelpModal::new("Markdown Reference", &md).with_last_col_bbcode(true);
        let styles = ResolvedThemeStyles::default();
        // Tall enough to fit the entire reference table without scrolling
        let area = Rect::new(0, 0, 100, 80);
        let mut buf = Buffer::empty(area);
        let inner = modal.render(area, &styles, &mut buf);

        let mut all_text = String::new();
        let mut checked_heading1 = false;
        let mut checked_bold = false;
        let mut checked_italic = false;
        let mut checked_image_literal = false;

        for y in inner.y..inner.y + inner.height {
            let row_text: String = (inner.x..inner.x + inner.width)
                .map(|x| buf[(x, y)].symbol())
                .collect();
            all_text.push_str(&row_text);
            all_text.push('\n');

            if row_text.contains("# Heading 1") {
                if let Some(byte_idx) = row_text.rfind("Heading 1") {
                    let col = row_text[..byte_idx].chars().count() as u16;
                    let cell = &buf[(inner.x + col, y)];
                    assert_eq!(cell.fg, Color::Cyan);
                    assert!(cell.modifier.contains(Modifier::BOLD));
                    checked_heading1 = true;
                }
            }
            if row_text.contains("**Bold**") {
                if let Some(byte_idx) = row_text.rfind("Bold") {
                    let col = row_text[..byte_idx].chars().count() as u16;
                    let cell = &buf[(inner.x + col, y)];
                    assert!(cell.modifier.contains(Modifier::BOLD));
                    checked_bold = true;
                }
            }
            if row_text.contains("*Italic*") {
                if let Some(byte_idx) = row_text.rfind("Italic") {
                    let col = row_text[..byte_idx].chars().count() as u16;
                    let cell = &buf[(inner.x + col, y)];
                    assert!(cell.modifier.contains(Modifier::ITALIC));
                    checked_italic = true;
                }
            }
            if row_text.contains("[Image: Alt]") {
                checked_image_literal = true;
            }
        }

        assert!(checked_heading1, "Expected styled Heading 1 example");
        assert!(checked_bold, "Expected styled Bold example");
        assert!(checked_italic, "Expected styled Italic example");
        assert!(
            checked_image_literal,
            "Expected escaped [Image: Alt] to render literally"
        );
        assert!(
            !all_text.contains("[b]")
                && !all_text.contains("[/b]")
                && !all_text.contains("[color="),
            "Raw BBCode tags must not leak into the rendered table"
        );
    }

    #[test]
    fn test_help_modal_follows_theme_for_tables_headings_code_and_md_ref() {
        let mut styles = ResolvedThemeStyles {
            background: Color::Indexed(234),
            border: Color::Indexed(208),
            title: Style::default().fg(Color::Indexed(214)),
            text: Style::default().fg(Color::Indexed(250)),
            accent: Style::default().fg(Color::Indexed(45)),
            ..Default::default()
        };
        styles.syntax.heading = Style::default().fg(Color::Indexed(51));
        styles.syntax.heading_2 = Style::default().fg(Color::Indexed(118));
        styles.syntax.code = Style::default().fg(Color::Indexed(226));

        let md = "\
# Top Heading
## Sub Heading
```sh
echo hi
```
| Macro | Description |
| :--- | :--- |
| {user} | Username |
";
        let modal = HelpModal::new("Theme Test", md);
        let area = Rect::new(0, 0, 90, 30);
        let mut buf = Buffer::empty(area);
        let inner = modal.render(area, &styles, &mut buf);

        let mut checked_h1 = false;
        let mut checked_h2 = false;
        let mut checked_code = false;
        let mut checked_table_border = false;
        let mut checked_table_hdr = false;

        for y in (inner.y + 1)..inner.y + inner.height.saturating_sub(2) {
            let row: String = (inner.x + 2..inner.x + inner.width.saturating_sub(2))
                .map(|x| buf[(x, y)].symbol())
                .collect();
            if let Some(pos) = row.find("Top Heading") {
                assert_eq!(buf[(inner.x + 2 + pos as u16, y)].fg, Color::Indexed(51));
                checked_h1 = true;
            }
            if let Some(pos) = row.find("Sub Heading") {
                assert_eq!(buf[(inner.x + 2 + pos as u16, y)].fg, Color::Indexed(118));
                checked_h2 = true;
            }
            if let Some(pos) = row.find("echo hi") {
                assert_eq!(buf[(inner.x + 2 + pos as u16, y)].fg, Color::Indexed(226));
                checked_code = true;
            }
            if let Some(pos) = row.find('┌') {
                let col = row[..pos].chars().count() as u16;
                assert_eq!(buf[(inner.x + 2 + col, y)].fg, Color::Indexed(208));
                checked_table_border = true;
            }
            if let Some(pos) = row.find("Description") {
                let col = row[..pos].chars().count() as u16;
                assert_eq!(buf[(inner.x + 2 + col, y)].fg, Color::Indexed(214));
                checked_table_hdr = true;
            }
        }
        assert!(
            checked_h1 && checked_h2 && checked_code && checked_table_border && checked_table_hdr
        );

        // Markdown Reference Rendered Example column follows theme syntax colors
        let md_ref = bashmenu_core::markdown_reference_text();
        let ref_modal = HelpModal::new("Markdown Reference", &md_ref).with_last_col_bbcode(true);
        let ref_area = Rect::new(0, 0, 100, 80);
        let mut ref_buf = Buffer::empty(ref_area);
        let ref_inner = ref_modal.render(ref_area, &styles, &mut ref_buf);
        let mut checked_ref_h1 = false;
        for y in ref_inner.y..ref_inner.y + ref_inner.height {
            let row: String = (ref_inner.x..ref_inner.x + ref_inner.width)
                .map(|x| ref_buf[(x, y)].symbol())
                .collect();
            if row.contains("# Heading 1") {
                if let Some(byte_idx) = row.rfind("Heading 1") {
                    let col = row[..byte_idx].chars().count() as u16;
                    assert_eq!(ref_buf[(ref_inner.x + col, y)].fg, Color::Indexed(51));
                    checked_ref_h1 = true;
                }
            }
        }
        assert!(
            checked_ref_h1,
            "Markdown Reference Heading 1 must use theme syntax.heading"
        );
    }
}

//! Information / alert message modal dialog with markdown and BBCode support.

use crate::style::ResolvedThemeStyles;
use bashmenu_core::t;
use crossterm::event::{KeyCode, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};

use std::cell::Cell;

/// Simple message / alert modal dialog
#[derive(Debug, Clone)]
pub struct MessageModal {
    /// Dialog title header
    pub title: String,
    /// Alert or information message body
    pub message: String,
    /// Optional window width as percentage of terminal width (1..=100)
    pub width_percent: Option<u16>,
    /// Optional window height as percentage of terminal height (1..=100)
    pub height_percent: Option<u16>,
    /// Vertical scroll offset in lines
    pub scroll_offset: usize,
    /// Maximum scroll offset recorded during the last layout/render pass
    last_max_scroll: Cell<Option<usize>>,
    /// Content viewport height recorded during the last layout/render pass
    last_content_h: Cell<Option<usize>>,
}

impl MessageModal {
    /// Constructs a new message modal with the given title and message.
    pub fn new(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            message: message.into(),
            width_percent: None,
            height_percent: None,
            scroll_offset: 0,
            last_max_scroll: Cell::new(None),
            last_content_h: Cell::new(None),
        }
    }

    /// Sets optional percentage-based width and height overrides (1..=100).
    pub fn with_dimensions(
        mut self,
        width_percent: Option<u16>,
        height_percent: Option<u16>,
    ) -> Self {
        self.width_percent = width_percent.map(|w| w.clamp(1, 100));
        self.height_percent = height_percent.map(|h| h.clamp(1, 100));
        self
    }

    /// Handles keyboard input. Returns `true` when dismissed.
    pub fn handle_key(&mut self, code: KeyCode) -> bool {
        match code {
            KeyCode::Enter | KeyCode::Esc | KeyCode::Char(' ') | KeyCode::Char('q') => true,
            KeyCode::Up | KeyCode::Char('k') => {
                if let Some(max_s) = self.last_max_scroll.get() {
                    self.scroll_offset = self.scroll_offset.min(max_s);
                }
                self.scroll_offset = self.scroll_offset.saturating_sub(1);
                false
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if let Some(max_s) = self.last_max_scroll.get() {
                    self.scroll_offset = (self.scroll_offset.min(max_s) + 1).min(max_s);
                } else {
                    self.scroll_offset = self.scroll_offset.saturating_add(1);
                }
                false
            }
            KeyCode::PageUp => {
                let step = self.last_content_h.get().unwrap_or(10).max(1);
                if let Some(max_s) = self.last_max_scroll.get() {
                    self.scroll_offset = self.scroll_offset.min(max_s);
                }
                self.scroll_offset = self.scroll_offset.saturating_sub(step);
                false
            }
            KeyCode::PageDown => {
                let step = self.last_content_h.get().unwrap_or(10).max(1);
                if let Some(max_s) = self.last_max_scroll.get() {
                    self.scroll_offset = self
                        .scroll_offset
                        .min(max_s)
                        .saturating_add(step)
                        .min(max_s);
                } else {
                    self.scroll_offset = self.scroll_offset.saturating_add(step);
                }
                false
            }
            KeyCode::Home => {
                self.scroll_offset = 0;
                false
            }
            KeyCode::End => {
                self.scroll_offset = self.last_max_scroll.get().unwrap_or(usize::MAX);
                false
            }
            _ => false,
        }
    }

    /// Handles mouse scroll and scrollbar clicks. Returns `true` when dismissed.
    pub fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) -> bool {
        let (dialog_w, dialog_h) = self.dialog_dimensions(area);
        let layout = crate::active_modal_layout(crate::ModalLayoutKind::Universal);
        let flags = crate::ModalEvalFlags::default().with_flag("has_buttons", true);
        let geom = super::frame::solve_modal_in_area(area, dialog_w, dialog_h, &layout, &flags);
        let inner = super::frame::compute_modal_inner(area, dialog_w, dialog_h);
        let body_rect = geom.slot("modal-body").unwrap_or(geom.inner_rect);
        let avail_inner_w = body_rect.width.saturating_sub(2) as usize;
        let top_pad: u16 = if body_rect.height > 2 { 1 } else { 0 };
        let content_h = body_rect.height.saturating_sub(top_pad) as usize;
        let total_lines = parse_markdown_message_lines(&self.message, avail_inner_w, None).len();
        let max_scroll = total_lines.saturating_sub(content_h);
        let has_scrollbar = geom.slot_scrollbar("modal-body", true);
        self.last_max_scroll.set(Some(max_scroll));
        self.last_content_h.set(Some(content_h));

        match mouse.kind {
            MouseEventKind::ScrollUp => {
                self.scroll_offset = self.scroll_offset.min(max_scroll).saturating_sub(2);
                false
            }
            MouseEventKind::ScrollDown => {
                self.scroll_offset = (self.scroll_offset.min(max_scroll) + 2).min(max_scroll);
                false
            }
            MouseEventKind::Down(MouseButton::Left) => {
                if has_scrollbar && total_lines > content_h && content_h > 0 && inner.width >= 4 {
                    let sb_x = inner.x + inner.width.saturating_sub(1);
                    let content_start_y = body_rect.y + top_pad;
                    let content_end_y = content_start_y + content_h as u16;
                    if mouse.column == sb_x
                        && mouse.row >= content_start_y
                        && mouse.row < content_end_y
                    {
                        if content_h >= 3 {
                            if mouse.row == content_start_y {
                                self.scroll_offset =
                                    self.scroll_offset.min(max_scroll).saturating_sub(1);
                            } else if mouse.row == content_end_y - 1 {
                                self.scroll_offset =
                                    (self.scroll_offset.min(max_scroll) + 1).min(max_scroll);
                            } else if max_scroll > 0 {
                                let track_len = content_h - 2;
                                let rel_y = (mouse.row - (content_start_y + 1)) as usize;
                                self.scroll_offset = if track_len <= 1 {
                                    max_scroll
                                } else {
                                    (rel_y * max_scroll) / (track_len - 1)
                                }
                                .min(max_scroll);
                            }
                        } else if content_h == 2 {
                            if mouse.row == content_start_y {
                                self.scroll_offset =
                                    self.scroll_offset.min(max_scroll).saturating_sub(1);
                            } else {
                                self.scroll_offset =
                                    (self.scroll_offset.min(max_scroll) + 1).min(max_scroll);
                            }
                        }
                        return false;
                    }
                }
                true
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                if has_scrollbar
                    && total_lines > content_h
                    && content_h >= 3
                    && inner.width >= 4
                    && max_scroll > 0
                {
                    let sb_x = inner.x + inner.width.saturating_sub(1);
                    let content_start_y = body_rect.y + top_pad;
                    let content_end_y = content_start_y + content_h as u16;
                    if mouse.column == sb_x
                        && mouse.row > content_start_y
                        && mouse.row < content_end_y - 1
                    {
                        let track_len = content_h - 2;
                        let rel_y = (mouse.row - (content_start_y + 1)) as usize;
                        self.scroll_offset = if track_len <= 1 {
                            max_scroll
                        } else {
                            (rel_y * max_scroll) / (track_len - 1)
                        }
                        .min(max_scroll);
                    }
                }
                false
            }
            _ => false,
        }
    }

    /// Returns the target dialog dimensions for this modal.
    pub fn dialog_dimensions(&self, area: Rect) -> (u16, u16) {
        let max_w = if self.width_percent.is_some() {
            area.width.saturating_sub(4).max(20.min(area.width))
        } else {
            (area.width.saturating_sub(4)).clamp(20, 96)
        };
        let dialog_w = if let Some(wp) = self.width_percent {
            let target_w = ((area.width as u32 * wp.clamp(1, 100) as u32) / 100) as u16;
            target_w.clamp(20.min(max_w), max_w)
        } else {
            let avail_inner_w = max_w.saturating_sub(4) as usize;
            let lines = parse_markdown_message_lines(&self.message, avail_inner_w, None);
            let max_line_w = lines
                .iter()
                .map(|l| {
                    l.spans
                        .iter()
                        .map(|s| unicode_width::UnicodeWidthStr::width(s.content.as_ref()))
                        .sum::<usize>()
                })
                .max()
                .unwrap_or(20);
            (max_line_w as u16 + 6).min(max_w).max(20.min(max_w))
        };

        let max_h = area.height.saturating_sub(2);
        let dialog_h = if let Some(hp) = self.height_percent {
            let target_h = ((area.height as u32 * hp.clamp(1, 100) as u32) / 100) as u16;
            target_h.clamp(8.min(max_h), max_h)
        } else {
            let avail_inner_w = dialog_w.saturating_sub(6) as usize;
            let lines = parse_markdown_message_lines(&self.message, avail_inner_w, None);
            (lines.len() as u16 + 5).min(max_h).max(8.min(max_h))
        };
        (dialog_w, dialog_h)
    }

    /// Renders message modal driven by `modal.html`.
    pub fn render(&self, area: Rect, styles: &ResolvedThemeStyles, buf: &mut Buffer) -> Rect {
        let (dialog_w, dialog_h) = self.dialog_dimensions(area);
        let layout = crate::active_modal_layout(crate::ModalLayoutKind::Universal);
        let flags = crate::ModalEvalFlags::default().with_flag("has_buttons", true);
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

        let avail_inner_w = body_rect.width.saturating_sub(2) as usize;
        let lines = parse_markdown_message_lines(&self.message, avail_inner_w, Some(styles));
        let top_pad: u16 = if body_rect.height > 2 { 1 } else { 0 };
        let content_h = body_rect.height.saturating_sub(top_pad) as usize;
        let total_lines = lines.len();
        let max_scroll = total_lines.saturating_sub(content_h);
        let eff_scroll = self.scroll_offset.min(max_scroll);

        self.last_max_scroll.set(Some(max_scroll));
        self.last_content_h.set(Some(content_h));

        // 1. Render message inside solved modal-body slot
        let avail_line_w = body_rect.width.saturating_sub(2);
        for (i, line) in lines.iter().skip(eff_scroll).take(content_h).enumerate() {
            let y = body_rect.y + top_pad + i as u16;
            buf.set_line(body_rect.x + 1, y, line, avail_line_w);
        }

        // 2. Render scrollbar flush inside the right border if enabled by layout
        //    and message exceeds visible height
        if geom.slot_scrollbar("modal-body", true) && inner.width >= 4 {
            super::frame::render_modal_scrollbar(
                inner.x + inner.width.saturating_sub(1),
                body_rect.y + top_pad,
                content_h,
                total_lines,
                eff_scroll,
                styles,
                buf,
            );
        }

        // 3. Render [ OK ] button inside solved modal-buttons slot
        let btn_rect = geom.slot("modal-buttons").unwrap_or_else(|| {
            Rect::new(
                inner.x,
                inner.y + inner.height.saturating_sub(2),
                inner.width,
                1,
            )
        });
        let btn_y = btn_rect.y;
        let center_x = btn_rect.x + btn_rect.width / 2;
        let ok_x = center_x.saturating_sub(4).max(btn_rect.x);
        let right_bound = btn_rect.x + btn_rect.width;

        if ok_x < right_bound {
            let ok_str = format!(" [ {} ] ", t!("common.buttons.ok"));
            let max_ok = (right_bound - ok_x) as usize;
            let clipped_ok: String = ok_str.chars().take(max_ok).collect();
            buf.set_string(
                ok_x,
                btn_y,
                &clipped_ok,
                styles.modal_yes_button.add_modifier(Modifier::BOLD),
            );
        }

        inner
    }
}

use super::frame::{
    is_markdown_table_delimiter as is_table_delimiter, is_markdown_table_row as is_table_row,
    parse_markdown_table_cells as parse_cells, shrink_table_columns,
};

/// Wraps cell text chunking long strings without spaces when needed.
fn wrap_cell_text(text: &str, max_w: usize) -> Vec<String> {
    if max_w == 0 {
        return Vec::new();
    }
    let stripped = crate::bbcode::strip_bbcode(text);
    let vis_w = unicode_width::UnicodeWidthStr::width(stripped.as_str());
    if vis_w <= max_w {
        return vec![text.to_string()];
    }
    if text.contains(' ') {
        super::input::wrap_prompt_text(text, max_w)
    } else {
        let mut chunks = Vec::new();
        let chars: Vec<char> = text.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let end = (i + max_w).min(chars.len());
            chunks.push(chars[i..end].iter().collect());
            i = end;
        }
        chunks
    }
}

/// Renders parsed markdown table rows into formatted box-drawing Lines.
fn render_table(
    table_rows: &[Vec<String>],
    avail_w: usize,
    styles: Option<&ResolvedThemeStyles>,
    out_lines: &mut Vec<ratatui::text::Line<'static>>,
) {
    if table_rows.is_empty() {
        return;
    }
    let cols = table_rows[0].len();
    if cols == 0 {
        return;
    }

    let mut col_widths = vec![0usize; cols];
    for row in table_rows {
        for (c, cw) in col_widths.iter_mut().enumerate() {
            let cell = row.get(c).map(|s| s.as_str()).unwrap_or("");
            let vis_len =
                unicode_width::UnicodeWidthStr::width(crate::bbcode::strip_bbcode(cell).as_str());
            *cw = (*cw).max(vis_len);
        }
    }

    shrink_table_columns(&mut col_widths, avail_w);

    let border_style = styles
        .map(|s| Style::default().fg(s.border).bg(s.background))
        .unwrap_or_else(|| Style::default().fg(Color::DarkGray));
    let header_style = styles
        .map(|s| s.accent.bg(s.background).add_modifier(Modifier::BOLD))
        .unwrap_or_else(|| {
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        });
    let col0_style = styles
        .map(|s| s.accent.bg(s.background).add_modifier(Modifier::BOLD))
        .unwrap_or_else(|| {
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        });
    let col_text_style = styles.map(|s| s.text.bg(s.background)).unwrap_or_default();

    // 1. Top border: ┌──────┬──────┐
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
    out_lines.push(ratatui::text::Line::from(top_spans));

    // 2. Header row: │ Header 1 │ Header 2 │
    let mut hdr_spans = Vec::new();
    hdr_spans.push(ratatui::text::Span::styled("│", border_style));
    for (c, &cw) in col_widths.iter().enumerate() {
        let cell_text = table_rows[0].get(c).map(|s| s.as_str()).unwrap_or("");
        hdr_spans.push(ratatui::text::Span::styled(" ", header_style));
        let mut spans = crate::bbcode::parse_bbcode_spans(cell_text, header_style);
        let cell_vis =
            unicode_width::UnicodeWidthStr::width(crate::bbcode::strip_bbcode(cell_text).as_str());
        let pad = cw.saturating_sub(cell_vis);
        spans.push(ratatui::text::Span::styled(
            " ".repeat(pad + 1),
            header_style,
        ));
        hdr_spans.extend(spans);
        hdr_spans.push(ratatui::text::Span::styled("│", border_style));
    }
    out_lines.push(ratatui::text::Line::from(hdr_spans));

    // 3. Header separator: ├──────┼──────┤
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
    out_lines.push(ratatui::text::Line::from(mid_spans));

    // 4. Data rows (with row dividers between entries)
    let data_count = table_rows.len().saturating_sub(1);
    for (row_idx, r) in table_rows.iter().skip(1).enumerate() {
        let cell_lines: Vec<Vec<String>> = (0..cols)
            .map(|c| {
                let cell_text = r.get(c).map(|s| s.as_str()).unwrap_or("");
                wrap_cell_text(cell_text, col_widths[c])
            })
            .collect();
        let row_height = cell_lines.iter().map(|l| l.len()).max().unwrap_or(1);
        for h in 0..row_height {
            let mut row_spans = Vec::new();
            row_spans.push(ratatui::text::Span::styled("│", border_style));
            for c in 0..cols {
                let line_text = cell_lines[c].get(h).map(|s| s.as_str()).unwrap_or("");
                let cell_style = if c == 0 { col0_style } else { col_text_style };
                row_spans.push(ratatui::text::Span::styled(" ", cell_style));
                let mut spans = crate::bbcode::parse_bbcode_spans(line_text, cell_style);
                let cell_vis = unicode_width::UnicodeWidthStr::width(
                    crate::bbcode::strip_bbcode(line_text).as_str(),
                );
                let pad = col_widths[c].saturating_sub(cell_vis);
                spans.push(ratatui::text::Span::styled(" ".repeat(pad + 1), cell_style));
                row_spans.extend(spans);
                row_spans.push(ratatui::text::Span::styled("│", border_style));
            }
            out_lines.push(ratatui::text::Line::from(row_spans));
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
            out_lines.push(ratatui::text::Line::from(div_spans));
        }
    }

    // 5. Bottom border: └──────┴──────┘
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
    out_lines.push(ratatui::text::Line::from(bot_spans));
}

/// Parses message string into styled Lines, rendering headings and tables.
fn parse_markdown_message_lines(
    message: &str,
    avail_w: usize,
    styles: Option<&ResolvedThemeStyles>,
) -> Vec<ratatui::text::Line<'static>> {
    let mut out_lines = Vec::new();
    let raw_lines: Vec<&str> = message.lines().collect();
    let mut idx = 0;

    let h1_style = styles
        .map(|s| s.title.bg(s.background).add_modifier(Modifier::BOLD))
        .unwrap_or_else(|| {
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        });
    let h2_style = styles
        .map(|s| s.accent.bg(s.background).add_modifier(Modifier::BOLD))
        .unwrap_or_else(|| {
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        });
    let h3_style = styles
        .map(|s| s.text.bg(s.background).add_modifier(Modifier::BOLD))
        .unwrap_or_else(|| Style::default().add_modifier(Modifier::BOLD));
    let base_text_style = styles.map(|s| s.text.bg(s.background)).unwrap_or_default();

    while idx < raw_lines.len() {
        let line = raw_lines[idx];
        let trimmed = line.trim();

        // 1. Table Detection
        if is_table_row(trimmed) {
            let mut table_rows: Vec<Vec<String>> = Vec::new();
            while idx < raw_lines.len() && is_table_row(raw_lines[idx]) {
                let row_trimmed = raw_lines[idx].trim();
                if !is_table_delimiter(row_trimmed) {
                    table_rows.push(parse_cells(row_trimmed));
                }
                idx += 1;
            }
            render_table(&table_rows, avail_w, styles, &mut out_lines);
            continue;
        }

        // 2. Headings
        if trimmed.starts_with("# ") {
            let spans = crate::bbcode::parse_bbcode_spans(trimmed, h1_style);
            out_lines.push(ratatui::text::Line::from(spans));
        } else if trimmed.starts_with("## ") {
            let spans = crate::bbcode::parse_bbcode_spans(trimmed, h2_style);
            out_lines.push(ratatui::text::Line::from(spans));
        } else if trimmed.starts_with("### ") {
            let spans = crate::bbcode::parse_bbcode_spans(trimmed, h3_style);
            out_lines.push(ratatui::text::Line::from(spans));
        } else if trimmed.is_empty() {
            out_lines.push(ratatui::text::Line::default());
        } else {
            let wrapped = super::input::wrap_prompt_text(line, avail_w);
            for wl in wrapped {
                let spans = crate::bbcode::parse_bbcode_spans(&wl, base_text_style);
                out_lines.push(ratatui::text::Line::from(spans));
            }
        }

        idx += 1;
    }

    out_lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_message_modal_adheres_to_theme_tokens() {
        let styles = ResolvedThemeStyles {
            background: Color::Indexed(17),
            border: Color::Indexed(51),
            title: Style::default().fg(Color::Indexed(213)),
            text: Style::default().fg(Color::Indexed(229)),
            modal_yes_button: Style::default()
                .fg(Color::Indexed(46))
                .bg(Color::Indexed(22)),
            window_close_button: Style::default().fg(Color::Indexed(196)),
            ..Default::default()
        };

        let modal = MessageModal::new("Notice", "# Heading\nBody text");
        let area = Rect::new(0, 0, 60, 20);
        let mut buf = Buffer::empty(area);
        let inner = modal.render(area, &styles, &mut buf);

        // 1. Heading (# Heading) uses styles.title fg + styles.background bg
        let h1_cell = &buf[(inner.x + 2, inner.y + 1)];
        assert_eq!(h1_cell.fg, Color::Indexed(213));
        assert_eq!(h1_cell.bg, Color::Indexed(17));

        // 2. Body text uses styles.text fg + styles.background bg
        let body_cell = &buf[(inner.x + 2, inner.y + 2)];
        assert_eq!(body_cell.fg, Color::Indexed(229));
        assert_eq!(body_cell.bg, Color::Indexed(17));

        // 3. [ OK ] button uses styles.modal_yes_button fg + bg
        let btn_y = inner.y + inner.height.saturating_sub(2);
        let center_x = inner.x + inner.width / 2;
        let ok_x = center_x.saturating_sub(4).max(inner.x + 1);
        let ok_cell = &buf[(ok_x + 2, btn_y)];
        assert_eq!(ok_cell.fg, Color::Indexed(46));
        assert_eq!(ok_cell.bg, Color::Indexed(22));
    }
}

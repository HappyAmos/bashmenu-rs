//! Information / alert message modal dialog with markdown and BBCode support.

use crate::style::ResolvedThemeStyles;
use bashmenu_core::t;
use crossterm::event::{KeyCode, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;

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
    /// Terminal area recorded during the last layout/render pass
    last_area: Cell<Option<Rect>>,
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
            last_area: Cell::new(None),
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
        // Fast O(1) path for mouse wheel scrolling when the layout metrics for
        // this terminal area are already cached from the last render/mouse pass.
        if matches!(
            mouse.kind,
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
        ) && self.last_area.get() == Some(area)
        {
            if let Some(max_scroll) = self.last_max_scroll.get() {
                match mouse.kind {
                    MouseEventKind::ScrollUp => {
                        self.scroll_offset = self.scroll_offset.min(max_scroll).saturating_sub(2);
                    }
                    MouseEventKind::ScrollDown => {
                        self.scroll_offset =
                            (self.scroll_offset.min(max_scroll) + 2).min(max_scroll);
                    }
                    _ => {}
                }
                return false;
            }
        }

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
        self.last_area.set(Some(area));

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
        self.last_area.set(Some(area));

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
    parse_markdown_table_cells as parse_cells,
};

/// Normalizes legacy headerless pipe tables (where row 2 is not a `| --- |`
/// delimiter row, e.g. `{env}` / `about.md` summaries) by inserting a GFM
/// delimiter row after the first row so `pulldown-cmark` renders them as tables.
/// Lines inside CommonMark fenced code blocks (`` ``` `` / `~~~`) are passed
/// through verbatim.
fn normalize_headerless_pipe_tables(message: &str) -> std::borrow::Cow<'_, str> {
    if !message.contains('|') {
        return std::borrow::Cow::Borrowed(message);
    }

    fn detect_fence_open(line: &str) -> Option<(u8, usize)> {
        let lead_spaces = line.bytes().take_while(|&b| b == b' ').count();
        if lead_spaces > 3 {
            return None;
        }
        let rest = &line[lead_spaces..];
        let first = *rest.as_bytes().first()?;
        if first != b'`' && first != b'~' {
            return None;
        }
        let count = rest.bytes().take_while(|&b| b == first).count();
        if count < 3 {
            return None;
        }
        let info = &rest[count..];
        if first == b'`' && info.contains('`') {
            return None;
        }
        Some((first, count))
    }

    fn is_fence_close(line: &str, fence_ch: u8, open_count: usize) -> bool {
        let lead_spaces = line.bytes().take_while(|&b| b == b' ').count();
        if lead_spaces > 3 {
            return false;
        }
        let trimmed = line[lead_spaces..].trim_end();
        trimmed.len() >= open_count && trimmed.bytes().all(|b| b == fence_ch)
    }

    let raw_lines: Vec<&str> = message.lines().collect();
    let mut out = String::with_capacity(message.len() + 32);
    let mut modified = false;
    let mut in_fence: Option<(u8, usize)> = None;
    let mut idx = 0;

    while idx < raw_lines.len() {
        let line = raw_lines[idx];
        if let Some((fch, open_count)) = in_fence {
            out.push_str(line);
            out.push('\n');
            if is_fence_close(line, fch, open_count) {
                in_fence = None;
            }
            idx += 1;
            continue;
        }
        if let Some(fence) = detect_fence_open(line) {
            in_fence = Some(fence);
            out.push_str(line);
            out.push('\n');
            idx += 1;
            continue;
        }
        if is_table_row(line.trim()) {
            let start = idx;
            while idx < raw_lines.len()
                && detect_fence_open(raw_lines[idx]).is_none()
                && is_table_row(raw_lines[idx].trim())
            {
                idx += 1;
            }
            let block = &raw_lines[start..idx];
            if block.len() >= 2 && !is_table_delimiter(block[1].trim()) {
                let col_count = parse_cells(block[0].trim()).len().max(1);
                out.push_str(block[0]);
                out.push('\n');
                out.push('|');
                for _ in 0..col_count {
                    out.push_str(" --- |");
                }
                out.push('\n');
                for row in &block[1..] {
                    out.push_str(row);
                    out.push('\n');
                }
                modified = true;
            } else {
                for row in block {
                    out.push_str(row);
                    out.push('\n');
                }
            }
            continue;
        }
        out.push_str(line);
        out.push('\n');
        idx += 1;
    }

    if modified {
        std::borrow::Cow::Owned(out)
    } else {
        std::borrow::Cow::Borrowed(message)
    }
}

/// Renders a message body via the shared CommonMark + GFM + BBCode engine
/// (`crate::markdown::render_commonmark_lines`), preserving single-newline
/// breaks for plain multi-line alert popups.
fn parse_markdown_message_lines(
    message: &str,
    avail_w: usize,
    styles: Option<&ResolvedThemeStyles>,
) -> Vec<ratatui::text::Line<'static>> {
    let default_styles;
    let resolved = match styles {
        Some(s) => s,
        None => {
            default_styles = ResolvedThemeStyles::default();
            &default_styles
        }
    };
    let normalized = normalize_headerless_pipe_tables(message);
    crate::markdown::render_commonmark_lines(
        normalized.as_ref(),
        avail_w.max(1),
        resolved,
        crate::markdown::CommonMarkRenderOptions {
            hide_completed_tasks: false,
            allow_bbcode: true,
            fill_background: styles.is_some(),
            soft_break_as_hard_break: true,
        },
    )
    .into_iter()
    .map(|(_, line)| line)
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::{Color, Style};

    #[test]
    fn test_message_modal_adheres_to_theme_tokens() {
        let mut styles = ResolvedThemeStyles {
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
        styles.syntax.heading = Style::default().fg(Color::Indexed(213));

        let modal = MessageModal::new("Notice", "# Heading\n\nBody text");
        let area = Rect::new(0, 0, 60, 20);
        let mut buf = Buffer::empty(area);
        let inner = modal.render(area, &styles, &mut buf);

        // 1. Heading (# Heading) uses syntax.heading fg + styles.background bg
        let h1_cell = &buf[(inner.x + 2, inner.y + 1)];
        assert_eq!(h1_cell.fg, Color::Indexed(213));
        assert_eq!(h1_cell.bg, Color::Indexed(17));

        // 2. Body text uses styles.text fg + styles.background bg (below blank line after H1)
        let body_cell = &buf[(inner.x + 2, inner.y + 3)];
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

    #[test]
    fn test_message_modal_table_br_and_unicode_font() {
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

        let md = "\
| Canonical Name | Example |
| :--- | :--- |
| `serif-bold` | [font=\"serif-bold\"]serif-bold <br/> The quick brown fox[/font] |
";
        let styles = ResolvedThemeStyles::default();
        let lines = parse_markdown_message_lines(md, 80, Some(&styles));
        let rendered: Vec<String> = lines
            .iter()
            .map(|l| {
                l.spans
                    .iter()
                    .map(|s| s.content.as_ref())
                    .collect::<String>()
            })
            .collect();
        let joined = rendered.join("\n");
        let sb1 = crate::unicode_font::UnicodeFont::SerifBold.transform("serif-bold");
        let sb2 = crate::unicode_font::UnicodeFont::SerifBold.transform("The quick brown fox");
        let r1 = rendered.iter().position(|l| l.contains(&sb1));
        let r2 = rendered.iter().position(|l| l.contains(&sb2));
        assert!(r1.is_some(), "missing serif-bold line 1:\n{joined}");
        assert!(r2.is_some(), "missing serif-bold line 2:\n{joined}");
        assert_ne!(r1, r2, "<br/> must split table cell rows:\n{joined}");
        assert!(
            !joined.contains("<br") && !joined.contains("[font="),
            "raw tags must not leak:\n{joined}"
        );
    }

    #[test]
    fn test_normalize_headerless_pipe_tables_skips_fenced_code_blocks() {
        let md = "\
```text
| col1 | col2 |
| val1 | val2 |
```

~~~markdown
| raw1 | raw2 |
| raw3 | raw4 |
~~~
";
        let normalized = normalize_headerless_pipe_tables(md);
        assert!(
            !normalized.contains("| --- |"),
            "fenced code blocks must not be mutated with synthetic delimiter rows:\n{normalized}"
        );
    }

    #[test]
    fn test_message_modal_scroll_clamping_and_fast_reversal() {
        let body = (1..=60)
            .map(|i| format!("Line {i} of the about document"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut modal = MessageModal::new("About", body);
        let area = Rect::new(0, 0, 80, 20);
        let styles = ResolvedThemeStyles::default();
        let mut buf = Buffer::empty(area);
        modal.render(area, &styles, &mut buf);

        let wheel_up = MouseEvent {
            kind: MouseEventKind::ScrollUp,
            column: 20,
            row: 10,
            modifiers: crossterm::event::KeyModifiers::NONE,
        };
        let wheel_down = MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: 20,
            row: 10,
            modifiers: crossterm::event::KeyModifiers::NONE,
        };

        // At top: hammering ScrollUp stays at 0 and first ScrollDown moves immediately.
        for _ in 0..10 {
            assert!(!modal.handle_mouse(wheel_up, area));
            assert_eq!(modal.scroll_offset, 0);
        }
        assert!(!modal.handle_mouse(wheel_down, area));
        assert!(modal.scroll_offset > 0);

        // Scroll to bottom, then hammer ScrollDown 15 more times.
        for _ in 0..100 {
            assert!(!modal.handle_mouse(wheel_down, area));
        }
        let bottom = modal.scroll_offset;
        assert!(bottom > 0);
        for _ in 0..15 {
            assert!(!modal.handle_mouse(wheel_down, area));
            assert_eq!(modal.scroll_offset, bottom);
        }

        // First ScrollUp reverses immediately with zero invisible rows.
        assert!(!modal.handle_mouse(wheel_up, area));
        assert!(modal.scroll_offset < bottom);
    }
}

//! Formatted note viewer modal with interactive markdown checkboxes and scrolling.

use super::frame::render_modal_frame;
use crate::style::{ResolvedSyntaxPalette, ResolvedThemeStyles};
use bashmenu_core::{detect_syntax, highlight_text_lines, t, SyntaxToken};
use crossterm::event::{KeyCode, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

/// Action triggered by user within the note viewer
#[derive(Debug, Clone, PartialEq)]
pub enum NoteViewerAction {
    /// No state transition
    None,
    /// Close the viewer modal
    Close,
    /// Request opening full text editor for note content
    Edit,
    /// Request opening built-in full-screen text editor (bashedit)
    FullEdit,
    /// Request renaming the current note
    Rename,
    /// Request deleting the current note
    Delete,
    /// Content was modified (e.g. checkbox toggled)
    ContentModified(String),
}

/// Formatted note viewer modal
#[derive(Debug, Clone)]
pub struct NoteViewerModal {
    /// Dialog title header
    pub title: String,
    /// Target file path of the viewed note
    pub filepath: String,
    /// Raw markdown note content
    pub content: String,
    /// Whether completed todo items (`- [x]`) are displayed
    pub show_completed: bool,
    /// Vertical scroll offset in lines
    pub scroll_offset: usize,
    /// Currently focused selectable line index (for checkboxes/links)
    pub selected_line: usize,
    /// Whether viewport scrolling automatically tracks the focused selection
    pub follow_selection: bool,
    /// Raw line indices of rendered visible items for hit-testing
    pub last_visible_raw_indices: Vec<usize>,
}

impl NoteViewerModal {
    /// Constructs a new note viewer modal with the given title, path, and markdown text.
    pub fn new(title: impl Into<String>, filepath: impl Into<String>, content: &str) -> Self {
        Self {
            title: title.into(),
            filepath: filepath.into(),
            content: content.to_string(),
            show_completed: false,
            scroll_offset: 0,
            selected_line: 0,
            follow_selection: true,
            last_visible_raw_indices: Vec::new(),
        }
    }

    /// Retrieves raw line indices of lines eligible for selection and interaction in the viewer.
    fn get_selectable_lines(&self) -> Vec<usize> {
        let raw_lines: Vec<&str> = self.content.lines().collect();
        let mut selectable = Vec::new();
        for (idx, line) in raw_lines.iter().enumerate() {
            if !self.show_completed && is_completed_checkbox(line) {
                continue;
            }
            selectable.push(idx);
        }
        selectable
    }

    /// Handles keyboard input
    pub fn handle_key(&mut self, code: KeyCode) -> NoteViewerAction {
        match code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Enter => NoteViewerAction::Close,
            KeyCode::Char('e') | KeyCode::Char('E') => NoteViewerAction::Edit,
            KeyCode::Char('f') | KeyCode::Char('F') | KeyCode::F(3) => NoteViewerAction::FullEdit,
            KeyCode::Char('m') | KeyCode::Char('M') => NoteViewerAction::Rename,
            KeyCode::Char('d') | KeyCode::Char('D') => NoteViewerAction::Delete,
            KeyCode::Char('h') | KeyCode::Char('H') => {
                self.show_completed = !self.show_completed;
                let selectable = self.get_selectable_lines();
                if !selectable.contains(&self.selected_line) {
                    if let Some(&first) = selectable.first() {
                        self.selected_line = first;
                    }
                }
                self.follow_selection = true;
                NoteViewerAction::None
            }
            KeyCode::Char('c') | KeyCode::Char('C') => {
                // Copy to terminal clipboard via OSC 52
                let b64 = crate::clipboard::base64_encode(self.content.as_bytes());
                print!("\x1b]52;c;{}\x07", b64);
                NoteViewerAction::None
            }
            KeyCode::Char(' ') => {
                // Toggle checkbox on the active line if selectable
                let selectable = self.get_selectable_lines();
                if selectable.contains(&self.selected_line) {
                    let lines: Vec<&str> = self.content.lines().collect();
                    if self.selected_line < lines.len() {
                        let line = lines[self.selected_line];
                        if let Some(toggled) = toggle_checkbox_line(line) {
                            let mut new_lines: Vec<String> =
                                lines.iter().map(|s| s.to_string()).collect();
                            new_lines[self.selected_line] = toggled;
                            self.content = new_lines.join("\n");
                            self.follow_selection = true;
                            return NoteViewerAction::ContentModified(self.content.clone());
                        }
                    }
                }
                NoteViewerAction::None
            }
            KeyCode::Up | KeyCode::Char('k') => {
                let selectable = self.get_selectable_lines();
                if !selectable.is_empty() {
                    let cur_pos = selectable
                        .iter()
                        .position(|&x| x == self.selected_line)
                        .unwrap_or(0);
                    if cur_pos > 0 {
                        self.selected_line = selectable[cur_pos - 1];
                    }
                }
                self.follow_selection = true;
                NoteViewerAction::None
            }
            KeyCode::Down | KeyCode::Char('j') => {
                let selectable = self.get_selectable_lines();
                if !selectable.is_empty() {
                    let cur_pos = selectable
                        .iter()
                        .position(|&x| x == self.selected_line)
                        .unwrap_or(0);
                    if cur_pos + 1 < selectable.len() {
                        self.selected_line = selectable[cur_pos + 1];
                    }
                }
                self.follow_selection = true;
                NoteViewerAction::None
            }
            KeyCode::PageUp => {
                let selectable = self.get_selectable_lines();
                if !selectable.is_empty() {
                    let cur_pos = selectable
                        .iter()
                        .position(|&x| x == self.selected_line)
                        .unwrap_or(0);
                    let target_pos = cur_pos.saturating_sub(15);
                    self.selected_line = selectable[target_pos];
                }
                self.follow_selection = true;
                NoteViewerAction::None
            }
            KeyCode::PageDown => {
                let selectable = self.get_selectable_lines();
                if !selectable.is_empty() {
                    let cur_pos = selectable
                        .iter()
                        .position(|&x| x == self.selected_line)
                        .unwrap_or(0);
                    let target_pos = (cur_pos + 15).min(selectable.len().saturating_sub(1));
                    self.selected_line = selectable[target_pos];
                }
                self.follow_selection = true;
                NoteViewerAction::None
            }
            KeyCode::Home => {
                let selectable = self.get_selectable_lines();
                self.selected_line = selectable.first().copied().unwrap_or(0);
                self.scroll_offset = 0;
                self.follow_selection = true;
                NoteViewerAction::None
            }
            KeyCode::End => {
                let selectable = self.get_selectable_lines();
                self.selected_line = selectable.last().copied().unwrap_or(0);
                self.follow_selection = true;
                NoteViewerAction::None
            }
            _ => NoteViewerAction::None,
        }
    }

    /// Returns the target dialog dimensions for this modal.
    pub fn dialog_dimensions(&self, area: Rect) -> (u16, u16) {
        let dialog_w = (area.width.saturating_sub(4)).min(78);
        let dialog_h = (area.height.saturating_sub(4)).clamp(14, 28);
        (dialog_w, dialog_h)
    }

    /// Handles mouse events
    pub fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) -> NoteViewerAction {
        match mouse.kind {
            MouseEventKind::ScrollDown => {
                let total_lines = if !self.last_visible_raw_indices.is_empty() {
                    self.last_visible_raw_indices.len()
                } else {
                    self.content.lines().count()
                };
                if self.scroll_offset + 2 < total_lines {
                    self.scroll_offset += 2;
                }
                self.follow_selection = false;
                NoteViewerAction::None
            }
            MouseEventKind::ScrollUp => {
                self.scroll_offset = self.scroll_offset.saturating_sub(2);
                self.follow_selection = false;
                NoteViewerAction::None
            }
            MouseEventKind::Down(crossterm::event::MouseButton::Left) => {
                let dialog_w = (area.width.saturating_sub(4)).min(78);
                let dialog_h = (area.height.saturating_sub(4)).clamp(14, 28);
                let inner = super::frame::compute_modal_inner(area, dialog_w, dialog_h);
                if super::frame::is_close_button_clicked(inner, mouse.row, mouse.column) {
                    return NoteViewerAction::Close;
                }

                let hide_str = t!("bashmenu.note_viewer_hide_done");
                let show_str = t!("bashmenu.note_viewer_show_done");
                let toggle_action = if self.show_completed {
                    hide_str.as_str()
                } else {
                    show_str.as_str()
                };
                let footer_tokens = [
                    "[SPACE] Toggle",
                    "|",
                    toggle_action,
                    "|",
                    "[E] Edit",
                    "|",
                    "[F] Full Edit",
                    "|",
                    "[M] Rename",
                    "|",
                    "[D] Delete",
                    "|",
                    "[C] Copy",
                    "|",
                    "[ESC] Close",
                ];
                let max_footer_w = inner.width.saturating_sub(4) as usize;
                let footer_lines = wrap_footer_tokens(&footer_tokens, max_footer_w);
                let footer_h = footer_lines.len().max(1);
                let content_h = inner.height.saturating_sub(1 + footer_h as u16 + 1) as usize;
                let content_start_y = inner.y + 1;
                let content_end_y = content_start_y + content_h as u16;

                let sb_x = inner.x + inner.width.saturating_sub(1);
                if mouse.column == sb_x {
                    if mouse.row >= content_start_y && mouse.row < content_end_y {
                        let total_lines = if !self.last_visible_raw_indices.is_empty() {
                            self.last_visible_raw_indices.len()
                        } else {
                            self.content.lines().count()
                        };
                        let max_scroll = total_lines.saturating_sub(content_h);
                        if mouse.row == content_start_y {
                            self.scroll_offset = self.scroll_offset.saturating_sub(1);
                        } else if mouse.row == content_end_y - 1 {
                            self.scroll_offset = (self.scroll_offset + 1).min(max_scroll);
                        } else if content_h >= 3 && max_scroll > 0 {
                            let track_len = content_h - 2;
                            let rel_y = (mouse.row - (content_start_y + 1)) as usize;
                            self.scroll_offset = (rel_y * max_scroll) / track_len;
                        }
                        self.follow_selection = false;
                    }
                    return NoteViewerAction::None;
                }

                // Check footer button clicks
                let footer_start_y = inner.y + inner.height.saturating_sub(footer_h as u16);
                if mouse.row >= footer_start_y && mouse.row < footer_start_y + footer_h as u16 {
                    let f_idx = (mouse.row - footer_start_y) as usize;
                    if f_idx < footer_lines.len() {
                        let f_line = &footer_lines[f_idx];
                        let footer_x =
                            inner.x + (inner.width.saturating_sub(f_line.len() as u16) / 2);
                        if mouse.column >= footer_x && mouse.column < footer_x + f_line.len() as u16
                        {
                            let rel_col = (mouse.column - footer_x) as usize;
                            let line_str = f_line.as_str();

                            if let Some(pos) = line_str.find("[SPACE]") {
                                if rel_col >= pos && rel_col < pos + 14 {
                                    return self.handle_key(KeyCode::Char(' '));
                                }
                            }
                            if let Some(pos) = line_str.find(toggle_action) {
                                if rel_col >= pos && rel_col < pos + toggle_action.len() {
                                    return self.handle_key(KeyCode::Char('h'));
                                }
                            }
                            if let Some(pos) = line_str.find("[E] Edit") {
                                if rel_col >= pos && rel_col < pos + 8 {
                                    return NoteViewerAction::Edit;
                                }
                            }
                            if let Some(pos) = line_str.find("[F] Full Edit") {
                                if rel_col >= pos && rel_col < pos + 13 {
                                    return NoteViewerAction::FullEdit;
                                }
                            }
                            if let Some(pos) = line_str.find("[M] Rename") {
                                if rel_col >= pos && rel_col < pos + 10 {
                                    return NoteViewerAction::Rename;
                                }
                            }
                            if let Some(pos) = line_str.find("[D] Delete") {
                                if rel_col >= pos && rel_col < pos + 10 {
                                    return NoteViewerAction::Delete;
                                }
                            }
                            if let Some(pos) = line_str.find("[C] Copy") {
                                if rel_col >= pos && rel_col < pos + 8 {
                                    let b64 =
                                        crate::clipboard::base64_encode(self.content.as_bytes());
                                    print!("\x1b]52;c;{}\x07", b64);
                                    return NoteViewerAction::None;
                                }
                            }
                            if let Some(pos) = line_str.find("[ESC] Close") {
                                if rel_col >= pos && rel_col < pos + 11 {
                                    return NoteViewerAction::Close;
                                }
                            }
                        }
                    }
                    return NoteViewerAction::None;
                }

                // Check content area row clicks to select active line
                if mouse.row >= content_start_y
                    && mouse.row < content_end_y
                    && mouse.column >= inner.x + 2
                    && mouse.column < sb_x
                {
                    let vis_row = self.scroll_offset + (mouse.row - content_start_y) as usize;
                    if vis_row < self.last_visible_raw_indices.len() {
                        let clicked_raw = self.last_visible_raw_indices[vis_row];
                        self.selected_line = clicked_raw;
                        self.follow_selection = true;
                    }
                }

                NoteViewerAction::None
            }
            _ => NoteViewerAction::None,
        }
    }

    /// Renders note viewer modal with rendered markdown and code blocks
    pub fn render(&mut self, area: Rect, styles: &ResolvedThemeStyles, buf: &mut Buffer) -> Rect {
        let dialog_w = (area.width.saturating_sub(4)).min(78);
        let dialog_h = (area.height.saturating_sub(4)).clamp(14, 28);

        let modal_title = format!("Note: {}", self.title);
        let inner = render_modal_frame(area, dialog_w, dialog_h, &modal_title, styles, buf);

        let hide_str = t!("bashmenu.note_viewer_hide_done");
        let show_str = t!("bashmenu.note_viewer_show_done");
        let toggle_action = if self.show_completed {
            hide_str.as_str()
        } else {
            show_str.as_str()
        };
        let footer_tokens = [
            "[SPACE] Toggle",
            "|",
            toggle_action,
            "|",
            "[E] Edit",
            "|",
            "[F] Full Edit",
            "|",
            "[M] Rename",
            "|",
            "[D] Delete",
            "|",
            "[C] Copy",
            "|",
            "[ESC] Close",
        ];
        let max_footer_w = inner.width.saturating_sub(4) as usize;
        let footer_lines = wrap_footer_tokens(&footer_tokens, max_footer_w);
        let footer_h = footer_lines.len().max(1);

        let footer_start_y = inner.y + inner.height.saturating_sub(footer_h as u16);
        let div_y = footer_start_y.saturating_sub(1);
        let content_h = div_y.saturating_sub(inner.y + 1) as usize;
        let base_w = inner.width.saturating_sub(4) as usize;

        // Build rendered visual lines (increase right margin by 1 when scrollbar is visible)
        let mut avail_w = base_w;
        let mut visible_entries = self.build_visible_entries(styles, avail_w);
        if visible_entries.len() > content_h && content_h > 0 {
            avail_w = inner.width.saturating_sub(5).max(1) as usize;
            visible_entries = self.build_visible_entries(styles, avail_w);
        }

        self.last_visible_raw_indices = visible_entries
            .iter()
            .map(|(raw_idx, _)| *raw_idx)
            .collect();

        // Follow selection when navigation or toggling occurred
        if self.follow_selection {
            let first_vis = visible_entries
                .iter()
                .position(|(raw_idx, _)| *raw_idx == self.selected_line);
            let last_vis = visible_entries
                .iter()
                .rposition(|(raw_idx, _)| *raw_idx == self.selected_line);

            if let (Some(first_idx), Some(last_idx)) = (first_vis, last_vis) {
                if content_h > 0 {
                    if last_idx >= self.scroll_offset + content_h {
                        self.scroll_offset = last_idx.saturating_sub(content_h.saturating_sub(1));
                    }
                    if first_idx < self.scroll_offset {
                        self.scroll_offset = first_idx;
                    }
                }
            }
            self.follow_selection = false;
        }

        let max_scroll = visible_entries.len().saturating_sub(content_h);
        self.scroll_offset = self.scroll_offset.min(max_scroll);
        let eff_scroll = self.scroll_offset;

        // Render visible entries
        for (i, (raw_idx, line_obj)) in visible_entries
            .iter()
            .skip(eff_scroll)
            .take(content_h)
            .enumerate()
        {
            let y = inner.y + 1 + i as u16;
            let is_sel = *raw_idx == self.selected_line;

            let styled_line = Line::from(
                line_obj
                    .spans
                    .iter()
                    .map(|s| {
                        let mut st = s.style;
                        if st.bg.is_none() || st.bg == Some(Color::Reset) {
                            st = st.bg(styles.background);
                        }
                        if is_sel {
                            st = st.add_modifier(Modifier::REVERSED);
                        }
                        Span::styled(s.content.clone(), st)
                    })
                    .collect::<Vec<_>>(),
            );

            buf.set_line(inner.x + 2, y, &styled_line, avail_w as u16);
        }

        // Render scrollbar if note has more lines than window height (content_h)
        super::frame::render_modal_scrollbar(
            inner.x + inner.width.saturating_sub(1),
            inner.y + 1,
            content_h,
            visible_entries.len(),
            eff_scroll,
            styles,
            buf,
        );

        // Render horizontal divider above help gutter with T-connectors on both ends
        let border_style = Style::default().fg(styles.border).bg(styles.background);
        let left_border_x = inner.x.saturating_sub(1);
        let right_border_x = inner.x + inner.width;
        buf.set_string(left_border_x, div_y, &styles.borders.left_tee, border_style);
        buf.set_string(
            inner.x,
            div_y,
            styles
                .borders
                .border_horizontal_bottom
                .repeat(inner.width as usize),
            border_style,
        );
        buf.set_string(
            right_border_x,
            div_y,
            &styles.borders.right_tee,
            border_style,
        );

        // Render wrapped footer help lines with equal spacing
        let mut footer_style = styles.help_text;
        if footer_style.bg.is_none() || footer_style.bg == Some(Color::Reset) {
            footer_style = footer_style.bg(styles.background);
        }
        for (idx, line) in footer_lines.iter().enumerate() {
            let footer_x = inner.x + (inner.width.saturating_sub(line.len() as u16) / 2);
            buf.set_string(footer_x, footer_start_y + idx as u16, line, footer_style);
        }

        inner
    }

    /// Builds wrapped visual markdown lines for the note body constrained to `avail_w`.
    fn build_visible_entries(
        &self,
        styles: &ResolvedThemeStyles,
        avail_w: usize,
    ) -> Vec<(usize, Line<'static>)> {
        let mut visible_entries: Vec<(usize, Line<'static>)> = Vec::new();
        let syn = &styles.syntax;

        if self.content.trim().is_empty() {
            let empty_span = Span::styled(
                "*(Empty note — press 'e' to edit content)*",
                syn.style_for_token(SyntaxToken::Comment)
                    .add_modifier(Modifier::ITALIC),
            );
            visible_entries.push((0, Line::from(vec![empty_span])));
            return visible_entries;
        }

        let raw_lines: Vec<&str> = self.content.lines().collect();
        let code_border_style = syn
            .style_for_token(SyntaxToken::Punctuation)
            .add_modifier(Modifier::DIM);
        let code_fallback_style = syn.style_for_token(SyntaxToken::Code);
        let h1_style = syn
            .style_for_token(SyntaxToken::Heading)
            .add_modifier(Modifier::BOLD);
        let h2_style = syn
            .style_for_token(SyntaxToken::Heading2)
            .add_modifier(Modifier::BOLD);
        let h3_style = syn
            .style_for_token(SyntaxToken::Heading3)
            .add_modifier(Modifier::BOLD);
        let rule_style = syn
            .style_for_token(SyntaxToken::Punctuation)
            .add_modifier(Modifier::DIM);
        let quote_style = syn.style_for_token(SyntaxToken::Quote);
        let bullet_style = syn.style_for_token(SyntaxToken::Attribute);
        let ordered_num_style = syn.style_for_token(SyntaxToken::Number);

        let mut idx = 0;
        while idx < raw_lines.len() {
            let line = raw_lines[idx];
            let trimmed = line.trim();

            // 1. Fenced Code Blocks (collect full block for multi-line syntax highlighting)
            if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                let fence_char = if trimmed.starts_with("~~~") { '~' } else { '`' };
                let lang = trimmed.trim_start_matches(fence_char).trim();
                let label = if lang.is_empty() { "Code" } else { lang };
                let prefix = format!("┌─ [{}] ", label);
                let prefix_w = unicode_width::UnicodeWidthStr::width(prefix.as_str());
                let top_str = if avail_w <= 2 {
                    "─".repeat(avail_w)
                } else if prefix_w + 1 >= avail_w {
                    let clipped: String = prefix.chars().take(avail_w.saturating_sub(1)).collect();
                    format!("{clipped}┐")
                } else {
                    let bar_len = avail_w.saturating_sub(prefix_w + 1);
                    format!("{prefix}{}┐", "─".repeat(bar_len))
                };
                visible_entries.push((
                    idx,
                    Line::from(vec![Span::styled(top_str, code_border_style)]),
                ));

                // Scan ahead for matching closing fence
                let block_start = idx + 1;
                let mut block_end = block_start;
                let mut found_close = false;
                while block_end < raw_lines.len() {
                    let t = raw_lines[block_end].trim();
                    if (fence_char == '`' && t.starts_with("```"))
                        || (fence_char == '~' && t.starts_with("~~~"))
                    {
                        found_close = true;
                        break;
                    }
                    block_end += 1;
                }

                let code_lines: Vec<String> = raw_lines[block_start..block_end]
                    .iter()
                    .map(|l| l.replace('\t', "    "))
                    .collect();
                let joined_code = code_lines.join("\n");
                let highlighted = if !lang.is_empty() {
                    detect_syntax(None, None, Some(lang))
                        .map(|s| highlight_text_lines(&joined_code, s))
                } else {
                    None
                };

                let code_w = avail_w.saturating_sub(4).max(1);
                for (rel_i, expanded) in code_lines.iter().enumerate() {
                    let raw_i = block_start + rel_i;
                    let styled_chars: Vec<(char, Style)> = if let Some(ref all_spans) = highlighted
                    {
                        if let Some(line_spans) = all_spans.get(rel_i) {
                            if !line_spans.is_empty() {
                                let mut out = Vec::new();
                                for sp in line_spans {
                                    let st = syn.style_for_span(sp, Some(styles.background));
                                    let seg = &expanded
                                        [sp.start.min(expanded.len())..sp.end.min(expanded.len())];
                                    for ch in seg.chars() {
                                        out.push((ch, st));
                                    }
                                }
                                out
                            } else {
                                expanded
                                    .chars()
                                    .map(|ch| (ch, code_fallback_style))
                                    .collect()
                            }
                        } else {
                            expanded
                                .chars()
                                .map(|ch| (ch, code_fallback_style))
                                .collect()
                        }
                    } else {
                        expanded
                            .chars()
                            .map(|ch| (ch, code_fallback_style))
                            .collect()
                    };

                    if styled_chars.is_empty() {
                        visible_entries.push((
                            raw_i,
                            Line::from(vec![
                                Span::styled("│ ", code_border_style),
                                Span::styled(" ".repeat(code_w), code_fallback_style),
                                Span::styled(" │", code_border_style),
                            ]),
                        ));
                    } else {
                        let mut start = 0;
                        while start < styled_chars.len() {
                            let mut end = start;
                            let mut cur_w = 0;
                            while end < styled_chars.len() {
                                let cw =
                                    unicode_width::UnicodeWidthChar::width(styled_chars[end].0)
                                        .unwrap_or(1);
                                if cur_w + cw > code_w && end > start {
                                    break;
                                }
                                cur_w += cw;
                                end += 1;
                            }
                            let mut row_spans = vec![Span::styled("│ ", code_border_style)];
                            // Coalesce consecutive chars with identical Style
                            let mut run_text = String::new();
                            let mut run_style = styled_chars[start].1;
                            for &(ch, st) in &styled_chars[start..end] {
                                if st == run_style {
                                    run_text.push(ch);
                                } else {
                                    if !run_text.is_empty() {
                                        row_spans.push(Span::styled(
                                            std::mem::take(&mut run_text),
                                            run_style,
                                        ));
                                    }
                                    run_style = st;
                                    run_text.push(ch);
                                }
                            }
                            if !run_text.is_empty() {
                                row_spans.push(Span::styled(run_text, run_style));
                            }
                            let pad = code_w.saturating_sub(cur_w);
                            if pad > 0 {
                                row_spans.push(Span::styled(" ".repeat(pad), code_fallback_style));
                            }
                            row_spans.push(Span::styled(" │", code_border_style));
                            visible_entries.push((raw_i, Line::from(row_spans)));
                            start = end;
                        }
                    }
                }

                if found_close {
                    let bot_str = if avail_w >= 2 {
                        format!("└{}┘", "─".repeat(avail_w.saturating_sub(2)))
                    } else {
                        "─".repeat(avail_w)
                    };
                    visible_entries.push((
                        block_end,
                        Line::from(vec![Span::styled(bot_str, code_border_style)]),
                    ));
                    idx = block_end + 1;
                } else {
                    idx = block_end;
                }
                continue;
            }

            // 2. Skip completed checkboxes if hide-completed is active
            if !self.show_completed && is_completed_checkbox(line) {
                idx += 1;
                continue;
            }

            // 3. Horizontal Rules
            if trimmed == "---" || trimmed == "***" || trimmed == "___" {
                visible_entries.push((
                    idx,
                    Line::from(vec![Span::styled("─".repeat(avail_w), rule_style)]),
                ));
                idx += 1;
                continue;
            }

            // 4. Headings (H1..H6)
            if let Some((level, heading_body)) = parse_heading_line(trimmed) {
                let hashes = "#".repeat(level);
                let prefix_len = level + 1;
                let h_style = match level {
                    1 => h1_style,
                    2 => h2_style,
                    _ => h3_style,
                };
                for wl in textwrap_simple(heading_body, avail_w.saturating_sub(prefix_len)) {
                    visible_entries.push((
                        idx,
                        Line::from(vec![Span::styled(format!("{} {}", hashes, wl), h_style)]),
                    ));
                }
                idx += 1;
                continue;
            }

            // 5. Blockquotes
            if let Some(bq) =
                trimmed
                    .strip_prefix("> ")
                    .or_else(|| if trimmed == ">" { Some("") } else { None })
            {
                let bq_text_style = quote_style.add_modifier(Modifier::ITALIC);
                let wrapped = textwrap_simple(bq, avail_w.saturating_sub(3));
                if wrapped.is_empty() {
                    visible_entries.push((idx, Line::from(vec![Span::styled("│ ", quote_style)])));
                } else {
                    for wl in wrapped {
                        let mut spans = vec![Span::styled("│ ", quote_style)];
                        spans.extend(parse_markdown_spans(&wl, bq_text_style, syn));
                        visible_entries.push((idx, Line::from(spans)));
                    }
                }
                idx += 1;
                continue;
            }

            // 6. GFM Markdown Tables (`| Header | ... |` followed by `| --- | ... |`)
            if let Some((next_idx, table_lines)) =
                render_gfm_table_block(&raw_lines, idx, avail_w, styles)
            {
                visible_entries.extend(table_lines);
                idx = next_idx;
                continue;
            }

            // 7. Checkboxes
            if let Some((indent_len, is_checked, rest)) = parse_checkbox_line(line) {
                let margin = indent_len + 6;
                let is_sel = idx == self.selected_line;
                let comment_dim = syn
                    .style_for_token(SyntaxToken::Comment)
                    .add_modifier(Modifier::DIM);
                let (check_box_span, base_st) = if is_checked {
                    let cb_style = if is_sel {
                        comment_dim
                    } else {
                        syn.style_for_token(SyntaxToken::String)
                    };
                    (Span::styled("- [x] ", cb_style), comment_dim)
                } else {
                    let cb_style = if is_sel {
                        styles.text
                    } else {
                        syn.style_for_token(SyntaxToken::Keyword)
                            .add_modifier(Modifier::BOLD)
                    };
                    (Span::styled("- [ ] ", cb_style), styles.text)
                };

                let wrapped = textwrap_simple(rest, avail_w.saturating_sub(margin));
                if wrapped.is_empty() {
                    let mut spans = Vec::new();
                    if indent_len > 0 {
                        spans.push(Span::styled(" ".repeat(indent_len), base_st));
                    }
                    spans.push(check_box_span);
                    visible_entries.push((idx, Line::from(spans)));
                } else {
                    for (w_idx, wl) in wrapped.iter().enumerate() {
                        let mut spans = Vec::new();
                        if w_idx == 0 {
                            if indent_len > 0 {
                                spans.push(Span::styled(" ".repeat(indent_len), base_st));
                            }
                            spans.push(check_box_span.clone());
                        } else {
                            spans.push(Span::styled(" ".repeat(margin), base_st));
                        }
                        spans.extend(parse_markdown_spans(wl, base_st, syn));
                        visible_entries.push((idx, Line::from(spans)));
                    }
                }
                idx += 1;
                continue;
            }

            // 8. Unordered Bullet Lists (- , * , + )
            if let Some((indent_len, bullet_rest)) = parse_bullet_line(line) {
                let margin = indent_len + 2;
                let wrapped = textwrap_simple(bullet_rest, avail_w.saturating_sub(margin));
                if wrapped.is_empty() {
                    let mut spans = Vec::new();
                    if indent_len > 0 {
                        spans.push(Span::styled(" ".repeat(indent_len), styles.text));
                    }
                    spans.push(Span::styled("• ", bullet_style));
                    visible_entries.push((idx, Line::from(spans)));
                } else {
                    for (w_idx, wl) in wrapped.iter().enumerate() {
                        let mut spans = Vec::new();
                        if w_idx == 0 {
                            if indent_len > 0 {
                                spans.push(Span::styled(" ".repeat(indent_len), styles.text));
                            }
                            spans.push(Span::styled("• ", bullet_style));
                        } else {
                            spans.push(Span::styled(" ".repeat(margin), styles.text));
                        }
                        spans.extend(parse_markdown_spans(wl, styles.text, syn));
                        visible_entries.push((idx, Line::from(spans)));
                    }
                }
                idx += 1;
                continue;
            }

            // 9. Ordered Lists (1. , 2. , ...)
            if let Some((indent_len, num_prefix, list_rest)) = parse_ordered_list_line(line) {
                let margin = indent_len + num_prefix.len();
                let wrapped = textwrap_simple(list_rest, avail_w.saturating_sub(margin));
                if wrapped.is_empty() {
                    let mut spans = Vec::new();
                    if indent_len > 0 {
                        spans.push(Span::styled(" ".repeat(indent_len), styles.text));
                    }
                    spans.push(Span::styled(num_prefix.to_string(), ordered_num_style));
                    visible_entries.push((idx, Line::from(spans)));
                } else {
                    for (w_idx, wl) in wrapped.iter().enumerate() {
                        let mut spans = Vec::new();
                        if w_idx == 0 {
                            if indent_len > 0 {
                                spans.push(Span::styled(" ".repeat(indent_len), styles.text));
                            }
                            spans.push(Span::styled(num_prefix.to_string(), ordered_num_style));
                        } else {
                            spans.push(Span::styled(" ".repeat(margin), styles.text));
                        }
                        spans.extend(parse_markdown_spans(wl, styles.text, syn));
                        visible_entries.push((idx, Line::from(spans)));
                    }
                }
                idx += 1;
                continue;
            }

            // 10. Standard Text Lines with Inline Markdown
            let wrapped = textwrap_simple(line, avail_w);
            if wrapped.is_empty() {
                visible_entries.push((idx, Line::from(vec![Span::styled("", styles.text)])));
            } else {
                for wl in wrapped {
                    let spans = parse_markdown_spans(&wl, styles.text, syn);
                    visible_entries.push((idx, Line::from(spans)));
                }
            }
            idx += 1;
        }

        visible_entries
    }
}

/// Parses an ATX Markdown heading (`#`..`######` followed by whitespace) into `(level, body)`.
pub(crate) fn parse_heading_line(trimmed: &str) -> Option<(usize, &str)> {
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes) {
        let rest = &trimmed[hashes..];
        if rest.starts_with(' ') || rest.starts_with('\t') {
            return Some((hashes, rest.trim_start()));
        }
    }
    None
}

/// Column alignment parsed from a GFM Markdown table separator row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TableAlign {
    Left,
    Center,
    Right,
}

/// Splits a pipe-delimited Markdown table row into trimmed cell strings.
fn parse_pipe_row(trimmed: &str) -> Option<Vec<String>> {
    if !trimmed.contains('|') {
        return None;
    }
    let stripped = trimmed
        .strip_prefix('|')
        .unwrap_or(trimmed)
        .strip_suffix('|')
        .unwrap_or(trimmed);
    if stripped.is_empty() && trimmed.len() < 2 {
        return None;
    }
    let cells: Vec<String> = stripped.split('|').map(|c| c.trim().to_string()).collect();
    if cells.is_empty() {
        None
    } else {
        Some(cells)
    }
}

/// Parses a GFM table separator row (e.g. `| :--- | :---: | ---: |`) into per-column alignments.
fn parse_gfm_separator_row(trimmed: &str) -> Option<Vec<TableAlign>> {
    if !trimmed.contains('|') {
        return None;
    }
    let cells = parse_pipe_row(trimmed)?;
    let mut aligns = Vec::with_capacity(cells.len());
    for cell in &cells {
        if cell.is_empty() || !cell.bytes().all(|b| b == b'-' || b == b':') || !cell.contains('-') {
            return None;
        }
        let left = cell.starts_with(':');
        let right = cell.ends_with(':');
        aligns.push(match (left, right) {
            (true, true) => TableAlign::Center,
            (false, true) => TableAlign::Right,
            _ => TableAlign::Left,
        });
    }
    Some(aligns)
}

/// Computes visual column width of rendered `Span`s.
fn spans_visual_width(spans: &[Span<'_>]) -> usize {
    spans
        .iter()
        .map(|s| unicode_width::UnicodeWidthStr::width(s.content.as_ref()))
        .sum()
}

/// Renders a GFM Markdown table block starting at `lines[start_idx]` into box-drawn,
/// column-aligned, theme-styled `(raw_line_idx, Line)` rows constrained to `avail_w`.
///
/// Requires a valid GFM header row at `start_idx` immediately followed by a separator
/// row (`| --- | --- |`) at `start_idx + 1`.
pub(crate) fn render_gfm_table_block(
    lines: &[&str],
    start_idx: usize,
    avail_w: usize,
    styles: &ResolvedThemeStyles,
) -> Option<(usize, Vec<(usize, Line<'static>)>)> {
    let header_line = lines.get(start_idx)?.trim();
    let sep_line = lines.get(start_idx + 1)?.trim();
    let header_cells = parse_pipe_row(header_line)?;
    let aligns = parse_gfm_separator_row(sep_line)?;
    if header_cells.is_empty() || aligns.is_empty() {
        return None;
    }

    let mut rows: Vec<(usize, Vec<String>)> = vec![(start_idx, header_cells)];
    let mut next_idx = start_idx + 2;
    while next_idx < lines.len() {
        let trimmed = lines[next_idx].trim();
        if trimmed.is_empty() || !trimmed.starts_with('|') {
            break;
        }
        if let Some(cells) = parse_pipe_row(trimmed) {
            rows.push((next_idx, cells));
            next_idx += 1;
        } else {
            break;
        }
    }

    let num_cols = rows
        .iter()
        .map(|(_, r)| r.len())
        .max()
        .unwrap_or(1)
        .max(aligns.len());

    let syn = &styles.syntax;
    let border_style = syn
        .style_for_token(SyntaxToken::Punctuation)
        .add_modifier(Modifier::DIM);
    let header_style = syn
        .style_for_token(SyntaxToken::Heading)
        .add_modifier(Modifier::BOLD);

    // Measure natural width per column using parsed inline spans (without raw markdown syntax)
    let mut col_widths = vec![3usize; num_cols];
    for (row_pos, (_, cells)) in rows.iter().enumerate() {
        let base_st = if row_pos == 0 {
            header_style
        } else {
            styles.text
        };
        for (c, cell) in cells.iter().enumerate() {
            let spans = parse_markdown_spans(cell, base_st, syn);
            let w = spans_visual_width(&spans);
            if w > col_widths[c] {
                col_widths[c] = w;
            }
        }
    }

    // Shrink widest columns iteratively to fit within avail_w
    let overhead = 3 * num_cols + 1;
    if avail_w > overhead {
        let max_content = avail_w - overhead;
        while col_widths.iter().sum::<usize>() > max_content {
            let Some((widest_idx, _)) = col_widths.iter().enumerate().max_by_key(|&(_, w)| *w)
            else {
                break;
            };
            if col_widths[widest_idx] <= 3 {
                break;
            }
            col_widths[widest_idx] -= 1;
        }
    }

    let make_border = |left: &str, mid: &str, right: &str| -> Line<'static> {
        let mut s = String::from(left);
        for (i, &w) in col_widths.iter().enumerate() {
            s.push_str(&"─".repeat(w + 2));
            s.push_str(if i + 1 < num_cols { mid } else { right });
        }
        Line::from(vec![Span::styled(s, border_style)])
    };

    let mut out: Vec<(usize, Line<'static>)> = Vec::new();
    out.push((start_idx, make_border("┌", "┬", "┐")));

    for (row_pos, (raw_idx, cells)) in rows.iter().enumerate() {
        let base_st = if row_pos == 0 {
            header_style
        } else {
            styles.text
        };
        let wrapped_cols: Vec<Vec<String>> = (0..num_cols)
            .map(|c| {
                let txt = cells.get(c).map(|s| s.as_str()).unwrap_or("");
                let lines = textwrap_simple(txt, col_widths[c].max(1));
                if lines.is_empty() {
                    vec![String::new()]
                } else {
                    lines
                }
            })
            .collect();
        let row_h = wrapped_cols.iter().map(|v| v.len()).max().unwrap_or(1);

        for sub_r in 0..row_h {
            let mut spans = vec![Span::styled("│", border_style)];
            for c in 0..num_cols {
                let col_w = col_widths[c];
                let cell_txt = wrapped_cols[c].get(sub_r).map(|s| s.as_str()).unwrap_or("");
                let cell_spans = parse_markdown_spans(cell_txt, base_st, syn);
                let vis_w = spans_visual_width(&cell_spans);
                let pad = col_w.saturating_sub(vis_w);
                let align = aligns.get(c).copied().unwrap_or(TableAlign::Left);
                let (pad_l, pad_r) = match align {
                    TableAlign::Left => (0, pad),
                    TableAlign::Right => (pad, 0),
                    TableAlign::Center => (pad / 2, pad - pad / 2),
                };
                spans.push(Span::styled(format!(" {}", " ".repeat(pad_l)), base_st));
                spans.extend(cell_spans);
                spans.push(Span::styled(format!("{} ", " ".repeat(pad_r)), base_st));
                spans.push(Span::styled("│", border_style));
            }
            out.push((*raw_idx, Line::from(spans)));
        }

        // Draw horizontal divider between header row and body rows
        if row_pos == 0 && rows.len() > 1 {
            out.push((start_idx + 1, make_border("├", "┼", "┤")));
        }
    }

    let last_raw = rows.last().map(|(i, _)| *i).unwrap_or(start_idx);
    out.push((last_raw, make_border("└", "┴", "┘")));

    Some((next_idx, out))
}

/// Parses an ordered Markdown list item (`1. `, `2) `, etc.) returning `(indent, prefix, rest)`.
fn parse_ordered_list_line(line: &str) -> Option<(usize, &str, &str)> {
    let trimmed = line.trim_start();
    let indent_len = line.len() - trimmed.len();
    let digits = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits > 0 && digits < trimmed.len() {
        let after_digits = &trimmed[digits..];
        if let Some(rest) = after_digits
            .strip_prefix(". ")
            .or_else(|| after_digits.strip_prefix(") "))
        {
            let prefix_len = digits + 2;
            return Some((indent_len, &trimmed[..prefix_len], rest));
        }
    }
    None
}

/// Parses inline Markdown (`code`, `**bold**`, `*italic*`, `~~strike~~`, `[label](url)`)
/// using the active theme's `ResolvedSyntaxPalette`.
pub(crate) fn parse_markdown_spans(
    text: &str,
    base_style: Style,
    syn: &ResolvedSyntaxPalette,
) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    let code_style = syn.style_for_token(SyntaxToken::Code);
    let bold_style = syn
        .style_for_token(SyntaxToken::Emphasis)
        .add_modifier(Modifier::BOLD);
    let italic_style = syn
        .style_for_token(SyntaxToken::Emphasis)
        .add_modifier(Modifier::ITALIC);
    let strike_style = base_style.add_modifier(Modifier::CROSSED_OUT | Modifier::DIM);
    let link_style = syn
        .style_for_token(SyntaxToken::Link)
        .add_modifier(Modifier::UNDERLINED);

    let bytes = text.as_bytes();
    let mut i = 0;
    let mut plain_start = 0;

    let flush_plain = |start: usize, end: usize, out: &mut Vec<Span<'static>>| {
        if end > start {
            out.push(Span::styled(text[start..end].to_string(), base_style));
        }
    };

    while i < bytes.len() {
        // 1. Inline code: `...`
        if bytes[i] == b'`' {
            if let Some(rel_end) = text[i + 1..].find('`') {
                flush_plain(plain_start, i, &mut spans);
                let inner = &text[i + 1..i + 1 + rel_end];
                if !inner.is_empty() {
                    spans.push(Span::styled(inner.to_string(), code_style));
                }
                i = i + 2 + rel_end;
                plain_start = i;
                continue;
            }
        }

        // 2. Links: [label](url)
        if bytes[i] == b'[' {
            if let Some(close_br) = text[i + 1..].find(']') {
                let after_br = i + 2 + close_br;
                if after_br < bytes.len() && bytes[after_br] == b'(' {
                    if let Some(close_paren) = text[after_br + 1..].find(')') {
                        let label = &text[i + 1..i + 1 + close_br];
                        if !label.is_empty() {
                            flush_plain(plain_start, i, &mut spans);
                            spans.push(Span::styled(label.to_string(), link_style));
                            i = after_br + 2 + close_paren;
                            plain_start = i;
                            continue;
                        }
                    }
                }
            }
        }

        // 3. Bold: **...** or __...__
        if i + 1 < bytes.len()
            && ((bytes[i] == b'*' && bytes[i + 1] == b'*')
                || (bytes[i] == b'_' && bytes[i + 1] == b'_'))
        {
            let delim = &text[i..i + 2];
            if let Some(rel_end) = text[i + 2..].find(delim) {
                if rel_end > 0 {
                    flush_plain(plain_start, i, &mut spans);
                    spans.push(Span::styled(
                        text[i + 2..i + 2 + rel_end].to_string(),
                        bold_style,
                    ));
                    i = i + 4 + rel_end;
                    plain_start = i;
                    continue;
                }
            }
        }

        // 4. Strikethrough: ~~...~~
        if i + 1 < bytes.len() && bytes[i] == b'~' && bytes[i + 1] == b'~' {
            if let Some(rel_end) = text[i + 2..].find("~~") {
                if rel_end > 0 {
                    flush_plain(plain_start, i, &mut spans);
                    spans.push(Span::styled(
                        text[i + 2..i + 2 + rel_end].to_string(),
                        strike_style,
                    ));
                    i = i + 4 + rel_end;
                    plain_start = i;
                    continue;
                }
            }
        }

        // 5. Italic: *...* or _..._
        if bytes[i] == b'*' || bytes[i] == b'_' {
            let delim = bytes[i] as char;
            let prev_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
            if prev_ok {
                if let Some(rel_end) = text[i + 1..].find(delim) {
                    if rel_end > 0 && !text[i + 1..i + 1 + rel_end].starts_with(' ') {
                        flush_plain(plain_start, i, &mut spans);
                        spans.push(Span::styled(
                            text[i + 1..i + 1 + rel_end].to_string(),
                            italic_style,
                        ));
                        i = i + 2 + rel_end;
                        plain_start = i;
                        continue;
                    }
                }
            }
        }

        // Advance by one UTF-8 character
        let ch_len = text[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        i += ch_len;
    }

    flush_plain(plain_start, bytes.len(), &mut spans);

    if spans.is_empty() {
        spans.push(Span::styled(String::new(), base_style));
    }
    spans
}

/// Parses a markdown checkbox line (`- [ ]`, `- [x]`, `* [ ]`, `* [x]`), returning indent, checked status, and body.
fn parse_checkbox_line(line: &str) -> Option<(usize, bool, &str)> {
    let indent_len = line.chars().take_while(|c| c.is_whitespace()).count();
    let trimmed = line.trim_start();
    if let Some(rest) = trimmed
        .strip_prefix("- [ ] ")
        .or_else(|| trimmed.strip_prefix("* [ ] "))
    {
        Some((indent_len, false, rest))
    } else if let Some(rest) = trimmed
        .strip_prefix("- [x] ")
        .or_else(|| trimmed.strip_prefix("- [X] "))
        .or_else(|| trimmed.strip_prefix("* [x] "))
        .or_else(|| trimmed.strip_prefix("* [X] "))
    {
        Some((indent_len, true, rest))
    } else {
        None
    }
}

/// Parses an unordered markdown bullet list line (`- `, `* `, `+ `), returning indent and text.
fn parse_bullet_line(line: &str) -> Option<(usize, &str)> {
    let trimmed = line.trim_start();
    let indent_len = line.len() - trimmed.len();
    if let Some(rest) = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
        .or_else(|| trimmed.strip_prefix("+ "))
    {
        if !rest.starts_with("[ ]") && !rest.starts_with("[x]") && !rest.starts_with("[X]") {
            return Some((indent_len, rest));
        }
    }
    None
}

/// Wraps footer tokens across lines with equal spacing, treating "|" as a word.
pub fn wrap_footer_tokens(tokens: &[&str], max_w: usize) -> Vec<String> {
    crate::gutter::wrap_spread_help_gutter(tokens, max_w, 2)
}

/// Checks whether a line contains a completed task list item `- [x]` or `- [X]`
fn is_completed_checkbox(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with("- [x]")
        || trimmed.starts_with("- [X]")
        || trimmed.starts_with("* [x]")
        || trimmed.starts_with("* [X]")
}

/// Toggles task list checkbox on a single line
fn toggle_checkbox_line(line: &str) -> Option<String> {
    if line.contains("- [ ]") {
        Some(line.replacen("- [ ]", "- [x]", 1))
    } else if line.contains("- [x]") {
        Some(line.replacen("- [x]", "- [ ]", 1))
    } else if line.contains("- [X]") {
        Some(line.replacen("- [X]", "- [ ]", 1))
    } else if line.contains("* [ ]") {
        Some(line.replacen("* [ ]", "* [x]", 1))
    } else if line.contains("* [x]") {
        Some(line.replacen("* [x]", "* [ ]", 1))
    } else if line.contains("* [X]") {
        Some(line.replacen("* [X]", "* [ ]", 1))
    } else {
        None
    }
}

/// Simple word wrapper for note view lines
fn textwrap_simple(text: &str, max_w: usize) -> Vec<String> {
    if max_w == 0 || text.len() <= max_w {
        return vec![text.to_string()];
    }

    let mut result = Vec::new();
    let mut current = String::new();

    let push_word = |result: &mut Vec<String>, current: &mut String, word: &str| {
        if word.len() <= max_w {
            current.push_str(word);
        } else {
            let chars: Vec<char> = word.chars().collect();
            let mut start = 0;
            while start < chars.len() {
                let end = (start + max_w).min(chars.len());
                let chunk: String = chars[start..end].iter().collect();
                if end < chars.len() {
                    result.push(chunk);
                } else {
                    current.push_str(&chunk);
                }
                start = end;
            }
        }
    };

    for word in text.split_whitespace() {
        if current.is_empty() {
            push_word(&mut result, &mut current, word);
        } else if current.len() + 1 + word.len() <= max_w {
            current.push(' ');
            current.push_str(word);
        } else {
            result.push(current);
            current = String::new();
            push_word(&mut result, &mut current, word);
        }
    }
    if !current.is_empty() {
        result.push(current);
    }
    result
}

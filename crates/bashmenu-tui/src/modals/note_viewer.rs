//! Formatted note viewer modal with interactive markdown checkboxes and scrolling.

use super::frame::render_modal_frame;
use crate::markdown::{render_commonmark_lines, CommonMarkRenderOptions};
use crate::style::ResolvedThemeStyles;
use bashmenu_core::{t, SyntaxToken};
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
    /// Last computed maximum scroll offset from `render()` using exact layout bounds
    last_max_scroll: Option<usize>,
    /// Currently focused selectable line index (for checkboxes/links)
    pub selected_line: usize,
    /// Whether viewport scrolling automatically tracks the focused selection
    pub follow_selection: bool,
    /// Raw line indices of rendered visible items for hit-testing
    pub last_visible_raw_indices: Vec<usize>,
    /// Compiled HTML note layout template driving window sizing and vertical regions
    pub layout: crate::layout::LayoutTemplate,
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
            last_max_scroll: None,
            selected_line: 0,
            follow_selection: true,
            last_visible_raw_indices: Vec::new(),
            layout: crate::layout::load_default_note_layout(),
        }
    }

    /// Attaches a compiled HTML note [`crate::layout::LayoutTemplate`] to this modal.
    pub fn with_layout(mut self, layout: crate::layout::LayoutTemplate) -> Self {
        self.layout = layout;
        self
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
        let max_avail_w = area.width.saturating_sub(4).max(20);
        let max_avail_h = area.height.saturating_sub(4).max(10);
        let dialog_w = self
            .layout
            .body
            .max_width
            .unwrap_or(78)
            .min(max_avail_w)
            .max(20.min(max_avail_w));
        let dialog_h = self
            .layout
            .body
            .max_height
            .unwrap_or(28)
            .min(max_avail_h)
            .max(14.min(max_avail_h));
        (dialog_w, dialog_h)
    }

    /// Handles mouse events
    pub fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) -> NoteViewerAction {
        match mouse.kind {
            MouseEventKind::ScrollDown => {
                let max_scroll = self.last_max_scroll.unwrap_or_else(|| {
                    let total_lines = if !self.last_visible_raw_indices.is_empty() {
                        self.last_visible_raw_indices.len()
                    } else {
                        self.content.lines().count()
                    };
                    let (_, dialog_h) = self.dialog_dimensions(area);
                    let content_h = dialog_h.saturating_sub(4).max(1) as usize;
                    total_lines.saturating_sub(content_h)
                });
                self.scroll_offset = self
                    .scroll_offset
                    .min(max_scroll)
                    .saturating_add(2)
                    .min(max_scroll);
                self.follow_selection = false;
                NoteViewerAction::None
            }
            MouseEventKind::ScrollUp => {
                let cur = self
                    .last_max_scroll
                    .map_or(self.scroll_offset, |m| self.scroll_offset.min(m));
                self.scroll_offset = cur.saturating_sub(2);
                self.follow_selection = false;
                NoteViewerAction::None
            }
            MouseEventKind::Down(crossterm::event::MouseButton::Left) => {
                let (dialog_w, dialog_h) = self.dialog_dimensions(area);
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
                let geom = crate::layout::solve_note_layout(
                    area,
                    inner,
                    &self.layout,
                    true,
                    footer_h as u16,
                    !self.filepath.is_empty(),
                    78,
                    28,
                );
                let content_start_y = geom.content_rect.y;
                let content_h = geom.content_rect.height as usize;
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
                if let Some(foot_rect) = geom.footer_rect {
                    let footer_start_y = foot_rect.y;
                    if mouse.row >= footer_start_y && mouse.row < footer_start_y + foot_rect.height
                    {
                        let f_idx = (mouse.row - footer_start_y) as usize;
                        if f_idx < footer_lines.len() {
                            let f_line = &footer_lines[f_idx];
                            let footer_x =
                                inner.x + (inner.width.saturating_sub(f_line.len() as u16) / 2);
                            if mouse.column >= footer_x
                                && mouse.column < footer_x + f_line.len() as u16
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
                                        let b64 = crate::clipboard::base64_encode(
                                            self.content.as_bytes(),
                                        );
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
        let (dialog_w, dialog_h) = self.dialog_dimensions(area);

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

        let geom = crate::layout::solve_note_layout(
            area,
            inner,
            &self.layout,
            true,
            footer_h as u16,
            !self.filepath.is_empty(),
            78,
            28,
        );
        let content_start_y = geom.content_rect.y;
        let content_h = geom.content_rect.height as usize;
        let side_pad: u16 = if geom.content_rect.width >= 8 { 2 } else { 0 };
        let content_x = geom.content_rect.x.saturating_add(side_pad);
        let base_w = geom
            .content_rect
            .width
            .saturating_sub(side_pad.saturating_mul(2))
            .max(1) as usize;

        // Build rendered visual lines (increase right margin by 1 when scrollbar is visible)
        let mut avail_w = base_w;
        let mut visible_entries = self.build_visible_entries(styles, avail_w);
        if visible_entries.len() > content_h && content_h > 0 {
            avail_w = geom
                .content_rect
                .width
                .saturating_sub(side_pad.saturating_mul(2) + 1)
                .max(1) as usize;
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
        self.last_max_scroll = Some(max_scroll);
        self.scroll_offset = self.scroll_offset.min(max_scroll);
        let eff_scroll = self.scroll_offset;

        // Render visible entries
        // Optional metadata header row from layout (`<tbody id="header">`)
        if let Some(hdr) = geom.header_rect {
            let mut hdr_style = crate::layout::resolve_layout_token(
                styles,
                geom.header_token.as_deref().or(Some("gutter")),
            );
            if hdr_style.bg.is_none() || hdr_style.bg == Some(Color::Reset) {
                hdr_style = hdr_style.bg(styles.background);
            }
            let meta_text: String = format!("VIEW  {}", self.filepath)
                .chars()
                .take(hdr.width.saturating_sub(4) as usize)
                .collect();
            buf.set_string(hdr.x + 2, hdr.y, &meta_text, hdr_style);
        }

        for (i, (raw_idx, line_obj)) in visible_entries
            .iter()
            .skip(eff_scroll)
            .take(content_h)
            .enumerate()
        {
            let y = content_start_y + i as u16;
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

            buf.set_line(content_x, y, &styled_line, avail_w as u16);
        }

        // Render scrollbar if note has more lines than window height (content_h)
        super::frame::render_modal_scrollbar(
            geom.content_rect.x + geom.content_rect.width.saturating_sub(1),
            content_start_y,
            content_h,
            visible_entries.len(),
            eff_scroll,
            styles,
            buf,
        );

        // Render optional horizontal divider with T-connectors on both ends
        if let Some(div_rect) = geom.divider_rect {
            let div_y = div_rect.y;
            let border_style = Style::default().fg(styles.border).bg(styles.background);
            let left_border_x = inner.x.saturating_sub(1);
            let right_border_x = inner.x + inner.width;
            let div_glyph = geom
                .divider_char
                .as_deref()
                .filter(|c| !c.is_empty() && !c.contains("{theme.divider.char}"))
                .unwrap_or(&styles.borders.border_horizontal_bottom);
            buf.set_string(left_border_x, div_y, &styles.borders.left_tee, border_style);
            buf.set_string(
                inner.x,
                div_y,
                div_glyph.repeat(inner.width as usize),
                border_style,
            );
            buf.set_string(
                right_border_x,
                div_y,
                &styles.borders.right_tee,
                border_style,
            );
        }

        // Render optional wrapped footer help lines with equal spacing
        if let Some(foot_rect) = geom.footer_rect {
            let mut footer_style = crate::layout::resolve_layout_token(
                styles,
                geom.footer_token.as_deref().or(Some("help_text")),
            );
            if footer_style.bg.is_none() || footer_style.bg == Some(Color::Reset) {
                footer_style = footer_style.bg(styles.background);
            }
            for (idx, line) in footer_lines
                .iter()
                .take(foot_rect.height as usize)
                .enumerate()
            {
                let footer_x = inner.x + (inner.width.saturating_sub(line.len() as u16) / 2);
                buf.set_string(footer_x, foot_rect.y + idx as u16, line, footer_style);
            }
        }

        let dir = self
            .layout
            .effective_dir(bashmenu_core::active_locale_dir());
        let win_rect = super::frame::compute_modal_rect(area, geom.dialog_w, geom.dialog_h);
        crate::layout::render_extra_layout_items_in_window(
            &geom.extra_items,
            dir,
            Some(win_rect),
            self.layout.body.border,
            styles,
            buf,
        );

        inner
    }

    /// Builds wrapped CommonMark + GFM visual lines for the note body
    /// constrained to `avail_w`, preserving raw line indices for interactive
    /// checkbox toggling and selection.
    fn build_visible_entries(
        &self,
        styles: &ResolvedThemeStyles,
        avail_w: usize,
    ) -> Vec<(usize, Line<'static>)> {
        let syn = &styles.syntax;

        if self.content.trim().is_empty() {
            let empty_span = Span::styled(
                "*(Empty note — press 'e' to edit content)*",
                syn.style_for_token(SyntaxToken::Comment)
                    .add_modifier(Modifier::ITALIC),
            );
            return vec![(0, Line::from(vec![empty_span]))];
        }

        render_commonmark_lines(
            &self.content,
            avail_w,
            styles,
            CommonMarkRenderOptions {
                hide_completed_tasks: !self.show_completed,
                allow_bbcode: false,
                fill_background: false,
            },
        )
    }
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

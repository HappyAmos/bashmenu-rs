//! Interactive in-modal note editor with auto-formatting, cursor navigation.

use super::frame::render_modal_frame;
use super::note_viewer::wrap_footer_tokens;
use crate::style::ResolvedThemeStyles;
use bashmenu_core::{t, SyntaxToken};
use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};

/// Action returned by the in-modal note editor
#[derive(Debug, Clone, PartialEq)]
pub enum NoteEditorAction {
    /// No change
    None,
    /// Note content was saved
    Save(String),
    /// Editing was cancelled without saving
    Cancel,
    /// Display the Markdown syntax reference modal
    MarkdownReference,
}

/// A single visual row produced by soft-wrapping a logical line
#[derive(Debug, Clone)]
pub struct VisualLine {
    /// 0-based index of the logical line in the document
    pub logical_row: usize,
    /// 0-based character offset within logical line where visual line starts
    pub start_col: usize,
    /// Unicode characters comprising this visual wrapped line
    pub chars: Vec<char>,
    /// Column offset within this visual line if cursor is on this slice
    pub cursor_col_in_chunk: Option<usize>,
    /// Leading space indentation margin applied to continuation rows
    pub indent_margin: usize,
}

/// In-modal note editor
#[derive(Debug, Clone)]
pub struct NoteEditorModal {
    /// Header title of the editor modal
    pub title: String,
    /// File path of the note or document being edited
    pub filepath: String,
    /// Logical text lines of the document
    pub lines: Vec<String>,
    /// Active cursor row index (0..=lines.len())
    pub cursor_row: usize,
    /// Active cursor character column index within `lines[cursor_row]`
    pub cursor_col: usize,
    /// Vertical visual scroll offset in wrapped rows
    pub scroll_offset: usize,
    /// Optional one-shot target screen row for the cursor on the next render
    pending_anchor_screen_row: Option<usize>,
    /// Last computed visual row index of the cursor from `render()`
    last_cursor_vis_idx: usize,
    /// Preserved `NoteViewerModal::show_completed` state for View↔Edit roundtrips
    pub viewer_show_completed: bool,
    /// Last computed maximum scroll offset from `render()` using exact layout bounds
    last_max_scroll: Option<usize>,
    /// Whether `render()` should snap `scroll_offset` to keep the text cursor visible
    follow_cursor: bool,
    /// Whether document has unsaved edits
    pub is_modified: bool,
    /// Last measured inner frame width for word-wrapping cache
    pub last_inner_w: usize,
    /// Last rendered inner frame bounding rectangle
    pub last_inner_rect: Rect,
    /// Selection anchor (row, col) when selecting text range
    pub selection_anchor: Option<(usize, usize)>,
    /// Whether sticky mark-mode (`Ctrl+Space`) is active so plain navigation keys extend selection
    pub mark_locked: bool,
    /// Initial base content when editor session began
    pub base_content: String,
    /// Compiled HTML note layout template driving window sizing and vertical regions
    pub layout: crate::layout::LayoutTemplate,
}

impl NoteEditorModal {
    /// Constructs a new note editor modal initialized with document content.
    pub fn new(title: impl Into<String>, filepath: impl Into<String>, content: &str) -> Self {
        let lines: Vec<String> = if content.is_empty() {
            vec![String::new()]
        } else {
            content.lines().map(|s| s.to_string()).collect()
        };
        let initial_lines = if lines.is_empty() {
            vec![String::new()]
        } else {
            lines
        };
        Self {
            title: title.into(),
            filepath: filepath.into(),
            lines: initial_lines,
            cursor_row: 0,
            cursor_col: 0,
            scroll_offset: 0,
            pending_anchor_screen_row: None,
            last_cursor_vis_idx: 0,
            viewer_show_completed: false,
            last_max_scroll: None,
            follow_cursor: true,
            is_modified: false,
            last_inner_w: 76,
            last_inner_rect: Rect::default(),
            selection_anchor: None,
            mark_locked: false,
            base_content: content.to_string(),
            layout: crate::layout::load_default_note_layout(),
        }
    }

    /// Attaches a compiled HTML note [`crate::layout::LayoutTemplate`] to this modal.
    pub fn with_layout(mut self, layout: crate::layout::LayoutTemplate) -> Self {
        self.layout = layout;
        self
    }

    /// Computes ordered `((start_y, start_x), (end_y, end_x))` bounds
    pub fn selection_range(&self) -> Option<((usize, usize), (usize, usize))> {
        self.selection_anchor.and_then(|anchor| {
            let cur = (self.cursor_row, self.cursor_col);
            if anchor != cur {
                if anchor < cur {
                    Some((anchor, cur))
                } else {
                    Some((cur, anchor))
                }
            } else {
                None
            }
        })
    }

    /// Checks if a logical row and column is within active selection
    pub fn is_pos_selected(&self, row: usize, col: usize) -> bool {
        if let Some(((sy, sx), (ey, ex))) = self.selection_range() {
            if row < sy || row > ey {
                false
            } else if sy == ey {
                row == sy && col >= sx && col < ex
            } else if row == sy {
                col >= sx
            } else if row == ey {
                col < ex
            } else {
                true
            }
        } else {
            false
        }
    }

    /// Extracts the text currently selected
    pub fn get_selected_text(&self) -> Option<String> {
        let ((sy, sx), (ey, ex)) = self.selection_range()?;
        if sy == ey {
            let line = self.lines.get(sy)?;
            let chars: Vec<char> = line.chars().collect();
            let s_idx = sx.min(chars.len());
            let e_idx = ex.min(chars.len());
            Some(chars[s_idx..e_idx].iter().collect())
        } else {
            let mut cut = Vec::new();
            if let Some(first) = self.lines.get(sy) {
                cut.push(first.chars().skip(sx).collect());
            }
            for r in (sy + 1)..ey {
                if let Some(mid) = self.lines.get(r) {
                    cut.push(mid.clone());
                }
            }
            if let Some(last) = self.lines.get(ey) {
                cut.push(last.chars().take(ex).collect());
            }
            Some(cut.join("\n"))
        }
    }

    /// Deletes the currently selected text
    pub fn delete_selection(&mut self) -> bool {
        let Some(((sy, sx), (ey, ex))) = self.selection_range() else {
            return false;
        };
        if sy == ey {
            if sy < self.lines.len() {
                let mut chars: Vec<char> = self.lines[sy].chars().collect();
                let s_idx = sx.min(chars.len());
                let e_idx = ex.min(chars.len());
                chars.drain(s_idx..e_idx);
                self.lines[sy] = chars.into_iter().collect();
            }
        } else if sy < self.lines.len() && ey < self.lines.len() {
            let start_prefix: String = self.lines[sy].chars().take(sx).collect();
            let end_suffix: String = self.lines[ey].chars().skip(ex).collect();
            self.lines[sy] = format!("{}{}", start_prefix, end_suffix);
            self.lines.drain((sy + 1)..=ey);
        }
        self.cursor_row = sy;
        self.cursor_col = sx;
        self.selection_anchor = None;
        self.mark_locked = false;
        self.is_modified = true;
        true
    }

    /// Pastes text at cursor, replacing selection if active
    pub fn paste_text(&mut self, text: &str) {
        self.delete_selection();
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        let paste_lines: Vec<&str> = normalized.split('\n').collect();
        if paste_lines.is_empty() {
            return;
        }
        if paste_lines.len() == 1 {
            let s = paste_lines[0].trim_end_matches('\r');
            for c in s.chars() {
                self.insert_char(c);
            }
        } else {
            if self.cursor_row >= self.lines.len() {
                self.lines.push(String::new());
            }
            let current = self.current_line().to_string();
            let chars: Vec<char> = current.chars().collect();
            let col = self.cursor_col.min(chars.len());
            let prefix: String = chars[..col].iter().collect();
            let suffix: String = chars[col..].iter().collect();

            let first_line = paste_lines[0].trim_end_matches('\r');
            self.lines[self.cursor_row] = format!("{}{}", prefix, first_line);

            let mut insert_row = self.cursor_row + 1;
            for line in &paste_lines[1..paste_lines.len() - 1] {
                self.lines
                    .insert(insert_row, line.trim_end_matches('\r').to_string());
                insert_row += 1;
            }

            let last_line = paste_lines
                .last()
                .map(|s| s.trim_end_matches('\r'))
                .unwrap_or("");
            self.lines
                .insert(insert_row, format!("{}{}", last_line, suffix));
            self.cursor_row = insert_row;
            self.cursor_col = last_line.chars().count();
        }
        self.selection_anchor = None;
        self.mark_locked = false;
        self.is_modified = true;
    }

    /// Sets initial cursor position (row, col)
    pub fn with_cursor(mut self, row: usize, col: usize) -> Self {
        self.cursor_row = row.min(self.lines.len().saturating_sub(1));
        let line_len = self.lines[self.cursor_row].chars().count();
        self.cursor_col = col.min(line_len);
        self
    }

    /// Sets initial cursor position (row, col) and anchors it at `anchor_screen_row`
    /// rows below the top of the editor viewport on the next render.
    pub fn with_cursor_at_screen_row(
        mut self,
        row: usize,
        col: usize,
        anchor_screen_row: Option<usize>,
    ) -> Self {
        self = self.with_cursor(row, col);
        self.pending_anchor_screen_row = anchor_screen_row;
        self
    }

    /// Preserves the viewer's `show_completed` flag so returning to View mode keeps it.
    pub fn with_show_completed(mut self, show_completed: bool) -> Self {
        self.viewer_show_completed = show_completed;
        self
    }

    /// Returns the cursor's current 0-based vertical screen row within the editor viewport.
    pub fn cursor_screen_row(&self) -> Option<usize> {
        self.last_cursor_vis_idx.checked_sub(self.scroll_offset)
    }

    /// Move cursor left by one word
    pub fn move_word_left(&mut self) {
        if self.cursor_col == 0 {
            if self.cursor_row > 0 {
                self.cursor_row -= 1;
                self.cursor_col = self.lines[self.cursor_row].chars().count();
            }
            return;
        }

        let chars: Vec<char> = self.lines[self.cursor_row].chars().collect();
        let mut i = self.cursor_col.min(chars.len());

        while i > 0 && chars[i - 1].is_whitespace() {
            i -= 1;
        }

        if i > 0 {
            let is_alnum = chars[i - 1].is_alphanumeric() || chars[i - 1] == '_';
            while i > 0 && !chars[i - 1].is_whitespace() {
                if (chars[i - 1].is_alphanumeric() || chars[i - 1] == '_') == is_alnum {
                    i -= 1;
                } else {
                    break;
                }
            }
        }

        self.cursor_col = i;
    }

    /// Move cursor right by one word
    pub fn move_word_right(&mut self) {
        if self.cursor_row >= self.lines.len() {
            return;
        }

        let chars: Vec<char> = self.lines[self.cursor_row].chars().collect();
        let len = chars.len();

        if self.cursor_col >= len {
            if self.cursor_row + 1 < self.lines.len() {
                self.cursor_row += 1;
                self.cursor_col = 0;
            }
            return;
        }

        let mut i = self.cursor_col;
        let is_alnum = chars[i].is_alphanumeric() || chars[i] == '_';

        while i < len && !chars[i].is_whitespace() {
            if (chars[i].is_alphanumeric() || chars[i] == '_') == is_alnum {
                i += 1;
            } else {
                break;
            }
        }

        while i < len && chars[i].is_whitespace() {
            i += 1;
        }

        self.cursor_col = i;
    }

    /// Computes soft-wrapped visual lines for the current logical lines
    pub fn compute_visual_lines(&self, width: usize) -> (Vec<VisualLine>, usize) {
        let mut visual_lines = Vec::new();
        let mut cursor_vis_idx = 0;
        let w = width.max(10);

        for (l_idx, line) in self.lines.iter().enumerate() {
            let chars: Vec<char> = line.chars().collect();
            let is_active_row = l_idx == self.cursor_row;

            if chars.is_empty() {
                if is_active_row {
                    cursor_vis_idx = visual_lines.len();
                }
                visual_lines.push(VisualLine {
                    logical_row: l_idx,
                    start_col: 0,
                    chars: Vec::new(),
                    cursor_col_in_chunk: if is_active_row { Some(0) } else { None },
                    indent_margin: 0,
                });
            } else {
                let margin = detect_list_margin(line);
                let chunks = if let Some(m) = margin {
                    wrap_chars_by_word_with_margin(&chars, w, w.saturating_sub(m).max(10))
                } else {
                    wrap_chars_by_word(&chars, w)
                };
                let num_chunks = chunks.len();

                for (chunk_idx, (start, chunk)) in chunks.into_iter().enumerate() {
                    let end = start + chunk.len();
                    let is_last_chunk = chunk_idx + 1 == num_chunks;
                    let chunk_margin = if chunk_idx > 0 {
                        margin.unwrap_or(0)
                    } else {
                        0
                    };

                    let cursor_here = if is_active_row {
                        if self.cursor_col >= start
                            && (self.cursor_col < end || (is_last_chunk && self.cursor_col >= end))
                        {
                            cursor_vis_idx = visual_lines.len();
                            Some(self.cursor_col - start)
                        } else {
                            None
                        }
                    } else {
                        None
                    };

                    visual_lines.push(VisualLine {
                        logical_row: l_idx,
                        start_col: start,
                        chars: chunk,
                        cursor_col_in_chunk: cursor_here,
                        indent_margin: chunk_margin,
                    });
                }
            }
        }

        (visual_lines, cursor_vis_idx)
    }

    /// Handles keyboard input
    pub fn handle_key(&mut self, code: KeyCode, modifiers: KeyModifiers) -> NoteEditorAction {
        self.follow_cursor = true;
        let is_shift = modifiers.contains(KeyModifiers::SHIFT);
        let is_ctrl = modifiers.contains(KeyModifiers::CONTROL);

        // Universal sticky mark-mode toggle (Ctrl+Space or Null in legacy TTYs)
        if code == KeyCode::Null || (is_ctrl && code == KeyCode::Char(' ')) {
            if self.mark_locked {
                self.mark_locked = false;
                self.selection_anchor = None;
            } else {
                self.mark_locked = true;
                self.selection_anchor = Some((self.cursor_row, self.cursor_col));
            }
            return NoteEditorAction::None;
        }

        let extend_sel = is_shift || self.mark_locked;

        // Ctrl shortcuts
        if is_ctrl {
            match code {
                KeyCode::Char('s') | KeyCode::Char('S') => {
                    return NoteEditorAction::Save(self.lines.join("\n"));
                }
                KeyCode::Char('a') | KeyCode::Char('A') => {
                    self.mark_locked = false;
                    self.selection_anchor = Some((0, 0));
                    self.cursor_row = self.lines.len().saturating_sub(1);
                    self.cursor_col = self.lines[self.cursor_row].chars().count();
                    return NoteEditorAction::None;
                }
                KeyCode::Char('c') | KeyCode::Char('C') => {
                    if let Some(text) = self.get_selected_text() {
                        crate::clipboard::set_clipboard_text(&text);
                    } else if self.cursor_row < self.lines.len() {
                        crate::clipboard::set_clipboard_text(&self.lines[self.cursor_row]);
                    }
                    self.mark_locked = false;
                    return NoteEditorAction::None;
                }
                KeyCode::Char('x') | KeyCode::Char('X') => {
                    if let Some(text) = self.get_selected_text() {
                        crate::clipboard::set_clipboard_text(&text);
                        self.delete_selection();
                    } else if self.cursor_row < self.lines.len() {
                        crate::clipboard::set_clipboard_text(&self.lines[self.cursor_row]);
                        if self.lines.len() > 1 {
                            self.lines.remove(self.cursor_row);
                            if self.cursor_row >= self.lines.len() {
                                self.cursor_row = self.lines.len() - 1;
                            }
                            self.cursor_col = 0;
                        } else {
                            self.lines[0].clear();
                            self.cursor_col = 0;
                        }
                        self.is_modified = true;
                    }
                    return NoteEditorAction::None;
                }
                KeyCode::Char('v') | KeyCode::Char('V') => {
                    if let Some(text) = crate::clipboard::get_clipboard_text() {
                        self.paste_text(&text);
                    }
                    return NoteEditorAction::None;
                }
                KeyCode::Left => {
                    if extend_sel {
                        if self.selection_anchor.is_none() {
                            self.selection_anchor = Some((self.cursor_row, self.cursor_col));
                        }
                    } else {
                        self.selection_anchor = None;
                    }
                    self.move_word_left();
                    return NoteEditorAction::None;
                }
                KeyCode::Right => {
                    if extend_sel {
                        if self.selection_anchor.is_none() {
                            self.selection_anchor = Some((self.cursor_row, self.cursor_col));
                        }
                    } else {
                        self.selection_anchor = None;
                    }
                    self.move_word_right();
                    return NoteEditorAction::None;
                }
                KeyCode::Home => {
                    if extend_sel {
                        if self.selection_anchor.is_none() {
                            self.selection_anchor = Some((self.cursor_row, self.cursor_col));
                        }
                    } else {
                        self.selection_anchor = None;
                    }
                    self.cursor_row = 0;
                    self.cursor_col = 0;
                    return NoteEditorAction::None;
                }
                KeyCode::End => {
                    if extend_sel {
                        if self.selection_anchor.is_none() {
                            self.selection_anchor = Some((self.cursor_row, self.cursor_col));
                        }
                    } else {
                        self.selection_anchor = None;
                    }
                    self.cursor_row = self.lines.len().saturating_sub(1);
                    self.cursor_col = self.lines[self.cursor_row].chars().count();
                    return NoteEditorAction::None;
                }
                _ => {}
            }
        }

        match code {
            KeyCode::F(8) => {
                return NoteEditorAction::MarkdownReference;
            }
            KeyCode::Left
            | KeyCode::Right
            | KeyCode::Up
            | KeyCode::Down
            | KeyCode::Home
            | KeyCode::End
            | KeyCode::PageUp
            | KeyCode::PageDown => {
                if extend_sel {
                    if self.selection_anchor.is_none() {
                        self.selection_anchor = Some((self.cursor_row, self.cursor_col));
                    }
                } else {
                    self.selection_anchor = None;
                }
            }
            _ => {}
        }

        match code {
            KeyCode::Esc => {
                if self.mark_locked {
                    self.mark_locked = false;
                    self.selection_anchor = None;
                    NoteEditorAction::None
                } else {
                    NoteEditorAction::Cancel
                }
            }
            KeyCode::Enter => {
                self.delete_selection();
                self.handle_enter();
                self.is_modified = true;
                NoteEditorAction::None
            }
            KeyCode::Backspace => {
                if !self.delete_selection() {
                    self.handle_backspace();
                }
                self.is_modified = true;
                NoteEditorAction::None
            }
            KeyCode::Delete => {
                if !self.delete_selection() {
                    self.handle_delete();
                }
                self.is_modified = true;
                NoteEditorAction::None
            }
            KeyCode::Left if modifiers.contains(KeyModifiers::CONTROL) => {
                self.move_word_left();
                NoteEditorAction::None
            }
            KeyCode::Right if modifiers.contains(KeyModifiers::CONTROL) => {
                self.move_word_right();
                NoteEditorAction::None
            }
            KeyCode::Left => {
                if self.cursor_col > 0 {
                    self.cursor_col -= 1;
                } else if self.cursor_row > 0 {
                    self.cursor_row -= 1;
                    self.cursor_col = self.lines[self.cursor_row].chars().count();
                }
                NoteEditorAction::None
            }
            KeyCode::Right => {
                let cur_len = self.current_line().chars().count();
                if self.cursor_col < cur_len {
                    self.cursor_col += 1;
                } else if self.cursor_row + 1 < self.lines.len() {
                    self.cursor_row += 1;
                    self.cursor_col = 0;
                }
                NoteEditorAction::None
            }
            KeyCode::Up => {
                let (vlines, cur_vidx) = self.compute_visual_lines(self.last_inner_w);
                if cur_vidx > 0 {
                    let cur_offset = vlines[cur_vidx].cursor_col_in_chunk.unwrap_or(0);
                    let target = &vlines[cur_vidx - 1];
                    self.cursor_row = target.logical_row;
                    let target_line_len = self.lines[target.logical_row].chars().count();
                    self.cursor_col = (target.start_col + cur_offset)
                        .min(target.start_col + target.chars.len())
                        .min(target_line_len);
                }
                NoteEditorAction::None
            }
            KeyCode::Down => {
                let (vlines, cur_vidx) = self.compute_visual_lines(self.last_inner_w);
                if cur_vidx + 1 < vlines.len() {
                    let cur_offset = vlines[cur_vidx].cursor_col_in_chunk.unwrap_or(0);
                    let target = &vlines[cur_vidx + 1];
                    self.cursor_row = target.logical_row;
                    let target_line_len = self.lines[target.logical_row].chars().count();
                    self.cursor_col = (target.start_col + cur_offset)
                        .min(target.start_col + target.chars.len())
                        .min(target_line_len);
                }
                NoteEditorAction::None
            }
            KeyCode::Home => {
                self.cursor_col = 0;
                NoteEditorAction::None
            }
            KeyCode::End => {
                self.cursor_col = self.lines[self.cursor_row].chars().count();
                NoteEditorAction::None
            }
            KeyCode::PageUp => {
                let (vlines, cur_vidx) = self.compute_visual_lines(self.last_inner_w);
                let target_vidx = cur_vidx.saturating_sub(10);
                let cur_offset = vlines[cur_vidx].cursor_col_in_chunk.unwrap_or(0);
                let target = &vlines[target_vidx];
                self.cursor_row = target.logical_row;
                let target_line_len = self.lines[target.logical_row].chars().count();
                self.cursor_col = (target.start_col + cur_offset)
                    .min(target.start_col + target.chars.len())
                    .min(target_line_len);
                NoteEditorAction::None
            }
            KeyCode::PageDown => {
                let (vlines, cur_vidx) = self.compute_visual_lines(self.last_inner_w);
                let target_vidx = (cur_vidx + 10).min(vlines.len().saturating_sub(1));
                let cur_offset = vlines[cur_vidx].cursor_col_in_chunk.unwrap_or(0);
                let target = &vlines[target_vidx];
                self.cursor_row = target.logical_row;
                let target_line_len = self.lines[target.logical_row].chars().count();
                self.cursor_col = (target.start_col + cur_offset)
                    .min(target.start_col + target.chars.len())
                    .min(target_line_len);
                NoteEditorAction::None
            }
            KeyCode::Tab => {
                self.delete_selection();
                self.insert_str("    ");
                self.is_modified = true;
                NoteEditorAction::None
            }
            KeyCode::Char(c)
                if !modifiers.contains(KeyModifiers::CONTROL)
                    && !modifiers.contains(KeyModifiers::ALT) =>
            {
                self.delete_selection();
                self.insert_char(c);
                self.is_modified = true;
                NoteEditorAction::None
            }
            _ => NoteEditorAction::None,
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
            .unwrap_or(84)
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
    pub fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) -> NoteEditorAction {
        match mouse.kind {
            MouseEventKind::ScrollDown => {
                let max_scroll = self.last_max_scroll.unwrap_or_else(|| {
                    let (vlines, _) = self.compute_visual_lines(self.last_inner_w);
                    let content_h = self.last_inner_rect.height.saturating_sub(2).max(1) as usize;
                    vlines.len().saturating_sub(content_h)
                });
                self.scroll_offset = self
                    .scroll_offset
                    .min(max_scroll)
                    .saturating_add(2)
                    .min(max_scroll);
                self.follow_cursor = false;
                NoteEditorAction::None
            }
            MouseEventKind::ScrollUp => {
                let cur = self
                    .last_max_scroll
                    .map_or(self.scroll_offset, |m| self.scroll_offset.min(m));
                self.scroll_offset = cur.saturating_sub(2);
                self.follow_cursor = false;
                NoteEditorAction::None
            }
            MouseEventKind::Down(MouseButton::Left) => {
                let inner = if self.last_inner_rect.width > 0 {
                    self.last_inner_rect
                } else {
                    let dialog_w = (area.width.saturating_sub(4)).clamp(20, 84);
                    let dialog_h = (area.height.saturating_sub(4)).clamp(14, 28);
                    let w = dialog_w.min(area.width.saturating_sub(4));
                    let h = dialog_h.min(area.height.saturating_sub(2)).min(28);
                    let start_x = area.x + (area.width.saturating_sub(w + 2)) / 2;
                    let start_y = area.y + (area.height.saturating_sub(h + 1)) / 2;
                    Rect::new(
                        start_x + 1,
                        start_y + 1,
                        w.saturating_sub(2),
                        h.saturating_sub(2),
                    )
                };
                // Check if close [X] clicked
                if super::frame::is_close_button_clicked(inner, mouse.row, mouse.column) {
                    return NoteEditorAction::Cancel;
                }

                let btn_save = format!("[Ctrl+S] {}", t!("common.buttons.save"));
                let btn_copy = format!("[Ctrl+C] {}", t!("common.buttons.copy"));
                let btn_paste = format!("[Ctrl+V] {}", t!("common.buttons.paste"));
                let btn_md_ref = "[F8] MD Ref";
                let btn_cancel = format!("[ESC] {}", t!("common.buttons.cancel"));
                let footer_tokens = [
                    btn_save.as_str(),
                    "|",
                    btn_copy.as_str(),
                    "|",
                    btn_paste.as_str(),
                    "|",
                    btn_md_ref,
                    "|",
                    btn_cancel.as_str(),
                ];
                let max_footer_w = inner.width.saturating_sub(4) as usize;
                let footer_lines = wrap_footer_tokens(&footer_tokens, max_footer_w);
                let footer_h = footer_lines.len().max(1);
                let geom = crate::layout::solve_note_layout(
                    area,
                    inner,
                    &self.layout,
                    false,
                    footer_h as u16,
                    !self.filepath.is_empty(),
                    84,
                    28,
                );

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
                                if let Some(pos) = line_str.find(&btn_save) {
                                    if rel_col >= pos && rel_col < pos + btn_save.len() {
                                        return NoteEditorAction::Save(self.lines.join("\n"));
                                    }
                                }
                                if let Some(pos) = line_str.find(btn_md_ref) {
                                    if rel_col >= pos && rel_col < pos + btn_md_ref.len() {
                                        return NoteEditorAction::MarkdownReference;
                                    }
                                }
                                if let Some(pos) = line_str.find(&btn_cancel) {
                                    if rel_col >= pos && rel_col < pos + btn_cancel.len() {
                                        return NoteEditorAction::Cancel;
                                    }
                                }
                                if let Some(pos) = line_str.find(&btn_copy) {
                                    if rel_col >= pos && rel_col < pos + btn_copy.len() {
                                        if let Some(text) = self.get_selected_text() {
                                            crate::clipboard::set_clipboard_text(&text);
                                        } else {
                                            crate::clipboard::set_clipboard_text(
                                                &self.lines.join("\n"),
                                            );
                                        }
                                        return NoteEditorAction::None;
                                    }
                                }
                                if let Some(pos) = line_str.find(&btn_paste) {
                                    if rel_col >= pos && rel_col < pos + btn_paste.len() {
                                        if let Some(text) = crate::clipboard::get_clipboard_text() {
                                            self.paste_text(&text);
                                        }
                                        return NoteEditorAction::None;
                                    }
                                }
                            }
                        }
                        return NoteEditorAction::None;
                    }
                }

                let sb_x = inner.x + inner.width.saturating_sub(1);
                let content_start_y = geom.content_rect.y;
                let content_h = geom.content_rect.height as usize;
                let content_end_y = content_start_y + content_h as u16;
                if mouse.column == sb_x {
                    let (vlines, _) = self.compute_visual_lines(self.last_inner_w);

                    if mouse.row >= content_start_y && mouse.row < content_end_y {
                        let max_scroll = vlines.len().saturating_sub(content_h);
                        if mouse.row == content_start_y {
                            self.scroll_offset = self.scroll_offset.saturating_sub(1);
                        } else if mouse.row == content_end_y - 1 {
                            self.scroll_offset = (self.scroll_offset + 1).min(max_scroll);
                        } else if content_h >= 3 && max_scroll > 0 {
                            let track_len = content_h - 2;
                            let rel_y = (mouse.row - (content_start_y + 1)) as usize;
                            self.scroll_offset = (rel_y * max_scroll) / track_len;
                        }
                        return NoteEditorAction::None;
                    }
                }

                let (vlines, _) = self.compute_visual_lines(self.last_inner_w);

                if mouse.row >= content_start_y
                    && mouse.column >= inner.x + 2
                    && mouse.column < sb_x
                {
                    let vidx_rel = (mouse.row - content_start_y) as usize;
                    let target_vidx = self.scroll_offset + vidx_rel;
                    if target_vidx < vlines.len() {
                        let target = &vlines[target_vidx];
                        self.cursor_row = target.logical_row;
                        let line_x = inner.x + 2 + target.indent_margin as u16;
                        let col_click = (mouse.column.saturating_sub(line_x)) as usize;
                        let target_line_len = self.lines[target.logical_row].chars().count();
                        self.cursor_col = (target.start_col + col_click.min(target.chars.len()))
                            .min(target_line_len);
                    }
                }
                NoteEditorAction::None
            }
            _ => NoteEditorAction::None,
        }
    }

    /// Returns the text slice of the line currently under the cursor.
    fn current_line(&self) -> &str {
        if self.cursor_row < self.lines.len() {
            &self.lines[self.cursor_row]
        } else {
            ""
        }
    }

    /// Inserts a Unicode character at the current cursor column position.
    fn insert_char(&mut self, c: char) {
        if self.cursor_row >= self.lines.len() {
            self.lines.push(String::new());
            self.cursor_row = self.lines.len() - 1;
        }
        let mut chars: Vec<char> = self.lines[self.cursor_row].chars().collect();
        let col = self.cursor_col.min(chars.len());
        chars.insert(col, c);
        self.lines[self.cursor_row] = chars.into_iter().collect();
        self.cursor_col = col + 1;
    }

    /// Inserts a string at current cursor position character-by-character.
    fn insert_str(&mut self, s: &str) {
        for c in s.chars() {
            self.insert_char(c);
        }
    }

    /// Deletes character before cursor or merges current row into previous row.
    fn handle_backspace(&mut self) {
        if self.cursor_col > 0 {
            let mut chars: Vec<char> = self.lines[self.cursor_row].chars().collect();
            if self.cursor_col <= chars.len() {
                chars.remove(self.cursor_col - 1);
                self.lines[self.cursor_row] = chars.into_iter().collect();
                self.cursor_col -= 1;
            }
        } else if self.cursor_row > 0 {
            let cur_line = self.lines.remove(self.cursor_row);
            self.cursor_row -= 1;
            let prev_len = self.lines[self.cursor_row].chars().count();
            self.lines[self.cursor_row].push_str(&cur_line);
            self.cursor_col = prev_len;
        }
    }

    /// Deletes character under cursor or pulls following row into current row.
    fn handle_delete(&mut self) {
        if self.cursor_row < self.lines.len() {
            let mut chars: Vec<char> = self.lines[self.cursor_row].chars().collect();
            if self.cursor_col < chars.len() {
                chars.remove(self.cursor_col);
                self.lines[self.cursor_row] = chars.into_iter().collect();
            } else if self.cursor_row + 1 < self.lines.len() {
                let next_line = self.lines.remove(self.cursor_row + 1);
                self.lines[self.cursor_row].push_str(&next_line);
            }
        }
    }

    /// Handles Enter key: splits line, handling markdown continuation.
    fn handle_enter(&mut self) {
        let chars: Vec<char> = self.current_line().chars().collect();
        let col = self.cursor_col.min(chars.len());
        let prefix: String = chars[..col].iter().collect();
        let suffix: String = chars[col..].iter().collect();

        // Checkbox continuation / de-escalation
        let mut continuation = String::new();
        let mut de_escalated = false;

        let trimmed_prefix = prefix.trim_start();
        let indent = &prefix[..prefix.len() - trimmed_prefix.len()];

        if trimmed_prefix.starts_with("- [ ] ")
            || trimmed_prefix.starts_with("- [x] ")
            || trimmed_prefix.starts_with("- [X] ")
        {
            let item_text = &trimmed_prefix[6..];
            if item_text.trim().is_empty() && suffix.trim().is_empty() {
                // Empty checkbox item: de-escalate to plain indent
                self.lines[self.cursor_row] = indent.to_string();
                self.cursor_col = indent.chars().count();
                de_escalated = true;
            } else {
                continuation = format!("{}- [ ] ", indent);
            }
        } else if trimmed_prefix.starts_with("- ")
            || trimmed_prefix.starts_with("* ")
            || trimmed_prefix.starts_with("+ ")
        {
            let item_text = &trimmed_prefix[2..];
            if item_text.trim().is_empty() && suffix.trim().is_empty() {
                // Empty bullet: de-escalate
                self.lines[self.cursor_row] = indent.to_string();
                self.cursor_col = indent.chars().count();
                de_escalated = true;
            } else {
                let bullet = &trimmed_prefix[..2];
                continuation = format!("{}{}", indent, bullet);
            }
        } else if let Some(cap) = parse_ordered_list(trimmed_prefix) {
            let (num_str, rest) = cap;
            if rest.trim().is_empty() && suffix.trim().is_empty() {
                // Empty numbered item: de-escalate
                self.lines[self.cursor_row] = indent.to_string();
                self.cursor_col = indent.chars().count();
                de_escalated = true;
            } else if let Ok(num) = num_str.parse::<usize>() {
                continuation = format!("{}{}. ", indent, num + 1);
            }
        } else if let Some(quote_text) = trimmed_prefix.strip_prefix("> ") {
            if quote_text.trim().is_empty() && suffix.trim().is_empty() {
                self.lines[self.cursor_row] = indent.to_string();
                self.cursor_col = indent.chars().count();
                de_escalated = true;
            } else {
                continuation = format!("{}> ", indent);
            }
        }

        if !de_escalated {
            let left_part = prefix;
            let right_part = format!("{}{}", continuation, suffix);
            self.lines[self.cursor_row] = left_part;
            self.cursor_row += 1;
            self.lines.insert(self.cursor_row, right_part);
            self.cursor_col = continuation.chars().count();
        }
    }

    /// Renders note editor modal with soft-wrapping and no line numbers
    pub fn render(&mut self, area: Rect, styles: &ResolvedThemeStyles, buf: &mut Buffer) -> Rect {
        let (dialog_w, dialog_h) = self.dialog_dimensions(area);

        let modal_title = t!("bashmenu.note_edit_title", title => &self.title);
        let inner = render_modal_frame(area, dialog_w, dialog_h, &modal_title, styles, buf);
        self.last_inner_rect = inner;

        let btn_save = format!("[Ctrl+S] {}", t!("common.buttons.save"));
        let btn_copy = format!("[Ctrl+C] {}", t!("common.buttons.copy"));
        let btn_paste = format!("[Ctrl+V] {}", t!("common.buttons.paste"));
        let btn_md_ref = "[F8] MD Ref";
        let btn_cancel = format!("[ESC] {}", t!("common.buttons.cancel"));
        let footer_tokens = [
            btn_save.as_str(),
            "|",
            btn_copy.as_str(),
            "|",
            btn_paste.as_str(),
            "|",
            btn_md_ref,
            "|",
            btn_cancel.as_str(),
        ];
        let max_footer_w = inner.width.saturating_sub(4) as usize;
        let footer_lines = wrap_footer_tokens(&footer_tokens, max_footer_w);
        let footer_h = footer_lines.len().max(1);

        let geom = crate::layout::solve_note_layout(
            area,
            inner,
            &self.layout,
            false,
            footer_h as u16,
            !self.filepath.is_empty(),
            84,
            28,
        );
        let content_start_y = geom.content_rect.y;
        let content_h = geom.content_rect.height as usize;
        let side_pad: u16 = if geom.content_rect.width >= 8 { 2 } else { 0 };
        let content_x = geom.content_rect.x.saturating_add(side_pad);

        // Reserve 1 column for trailing end-of-line cursor; increase right margin by 1 when scrollbar is visible
        let mut inner_w = geom
            .content_rect
            .width
            .saturating_sub(side_pad.saturating_mul(2))
            .max(2) as usize;
        let mut wrap_w = inner_w.saturating_sub(1).max(1);
        let (mut visual_lines, mut cursor_vis_idx) = self.compute_visual_lines(wrap_w);
        if visual_lines.len() > content_h && content_h > 0 {
            inner_w = geom
                .content_rect
                .width
                .saturating_sub(side_pad.saturating_mul(2) + 1)
                .max(2) as usize;
            wrap_w = inner_w.saturating_sub(1).max(1);
            let recomputed = self.compute_visual_lines(wrap_w);
            visual_lines = recomputed.0;
            cursor_vis_idx = recomputed.1;
        }
        self.last_inner_w = wrap_w;
        self.last_cursor_vis_idx = cursor_vis_idx;

        // Ensure cursor is visible in scroll window when editing/navigating with keyboard
        let max_scroll = visual_lines.len().saturating_sub(content_h);
        self.last_max_scroll = Some(max_scroll);
        if let Some(anchor_row) = self.pending_anchor_screen_row.take() {
            if content_h > 0 {
                let clamped_anchor = anchor_row.min(content_h.saturating_sub(1));
                self.scroll_offset = cursor_vis_idx.saturating_sub(clamped_anchor);
            }
        } else if self.follow_cursor && content_h > 0 {
            if cursor_vis_idx < self.scroll_offset {
                self.scroll_offset = cursor_vis_idx;
            } else if cursor_vis_idx >= self.scroll_offset + content_h {
                self.scroll_offset = cursor_vis_idx + 1 - content_h;
            }
        }
        self.scroll_offset = self.scroll_offset.min(max_scroll);

        // Optional metadata header row from layout (`<tbody id="header">`)
        if let Some(hdr) = geom.header_rect {
            let mut hdr_style = crate::layout::resolve_layout_token(
                styles,
                geom.header_token.as_deref().or(Some("gutter")),
            );
            if hdr_style.bg.is_none() || hdr_style.bg == Some(Color::Reset) {
                hdr_style = hdr_style.bg(styles.background);
            }
            let meta_text: String = format!("EDIT  {}", self.filepath)
                .chars()
                .take(hdr.width.saturating_sub(4) as usize)
                .collect();
            buf.set_string(hdr.x + 2, hdr.y, &meta_text, hdr_style);
        }

        // Render editor lines without line numbers
        for (i, vline) in visual_lines
            .iter()
            .skip(self.scroll_offset)
            .take(content_h)
            .enumerate()
        {
            let y = content_start_y + i as u16;
            let line_start_x = content_x + vline.indent_margin as u16;
            let raw_line = &self.lines[vline.logical_row];

            let trimmed_raw = raw_line.trim_start();
            let mut line_style =
                if trimmed_raw.starts_with("- [x]") || trimmed_raw.starts_with("- [X]") {
                    styles
                        .syntax
                        .style_for_token(SyntaxToken::Comment)
                        .add_modifier(Modifier::DIM)
                } else if raw_line.contains("- [ ]") {
                    styles.syntax.style_for_token(SyntaxToken::Keyword)
                } else if trimmed_raw.starts_with("### ")
                    || trimmed_raw.starts_with("#### ")
                    || trimmed_raw.starts_with("##### ")
                    || trimmed_raw.starts_with("###### ")
                {
                    styles
                        .syntax
                        .style_for_token(SyntaxToken::Heading3)
                        .add_modifier(Modifier::BOLD)
                } else if trimmed_raw.starts_with("## ") {
                    styles
                        .syntax
                        .style_for_token(SyntaxToken::Heading2)
                        .add_modifier(Modifier::BOLD)
                } else if trimmed_raw.starts_with('#') {
                    styles
                        .syntax
                        .style_for_token(SyntaxToken::Heading)
                        .add_modifier(Modifier::BOLD)
                } else if trimmed_raw.starts_with('>') {
                    styles
                        .syntax
                        .style_for_token(SyntaxToken::Quote)
                        .add_modifier(Modifier::ITALIC)
                } else if trimmed_raw.starts_with("```") || trimmed_raw.starts_with("~~~") {
                    styles.syntax.style_for_token(SyntaxToken::Code)
                } else {
                    styles.text
                };
            if line_style.bg.is_none() || line_style.bg == Some(Color::Reset) {
                line_style = line_style.bg(styles.background);
            }

            if vline.indent_margin > 0 {
                buf.set_string(content_x, y, " ".repeat(vline.indent_margin), line_style);
            }

            let cursor_style =
                ResolvedThemeStyles::cursor_style_for(line_style).add_modifier(Modifier::BOLD);

            for (col_idx, &c) in vline.chars.iter().enumerate() {
                let logical_col = vline.start_col + col_idx;
                let is_selected = self.is_pos_selected(vline.logical_row, logical_col);
                let is_cursor = vline.cursor_col_in_chunk == Some(col_idx);
                let cell_style = if is_selected {
                    styles.selection
                } else if is_cursor {
                    cursor_style
                } else {
                    line_style
                };
                buf.set_string(line_start_x + col_idx as u16, y, c.to_string(), cell_style);
            }

            // If cursor is at or beyond end of line chunk
            if let Some(c_col) = vline.cursor_col_in_chunk {
                if c_col >= vline.chars.len() && vline.indent_margin + c_col < inner_w {
                    buf.set_string(line_start_x + c_col as u16, y, " ", cursor_style);
                }
            }
        }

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

        // Render optional wrapped footer help lines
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

        // Render scrollbar if note has more lines than window height (content_h)
        super::frame::render_modal_scrollbar(
            geom.content_rect.x + geom.content_rect.width.saturating_sub(1),
            content_start_y,
            content_h,
            visual_lines.len(),
            self.scroll_offset,
            styles,
            buf,
        );

        inner
    }
}

/// Parses an ordered list prefix returning numeric string and following text.
fn parse_ordered_list(text: &str) -> Option<(&str, &str)> {
    let dot_idx = text.find(". ")?;
    let num_part = &text[..dot_idx];
    if !num_part.is_empty() && num_part.chars().all(|c| c.is_ascii_digit()) {
        Some((num_part, &text[dot_idx + 2..]))
    } else {
        None
    }
}

/// Computes continuation line indentation margin for checkboxes and bullets.
fn detect_list_margin(line: &str) -> Option<usize> {
    let indent_len = line.chars().take_while(|c| c.is_whitespace()).count();
    let trimmed = line.trim_start();
    if trimmed.starts_with("- [ ] ")
        || trimmed.starts_with("- [x] ")
        || trimmed.starts_with("- [X] ")
        || trimmed.starts_with("* [ ] ")
        || trimmed.starts_with("* [x] ")
        || trimmed.starts_with("* [X] ")
    {
        Some(indent_len + 6)
    } else if (trimmed.starts_with("- ") || trimmed.starts_with("* ") || trimmed.starts_with("+ "))
        && !trimmed.starts_with("- [")
        && !trimmed.starts_with("* [")
    {
        Some(indent_len + 2)
    } else {
        None
    }
}

/// Word-wraps character slice with separate widths for continuation lines.
fn wrap_chars_by_word_with_margin(
    chars: &[char],
    first_w: usize,
    cont_w: usize,
) -> Vec<(usize, Vec<char>)> {
    let mut result = Vec::new();
    let mut start = 0;
    let mut is_first = true;
    while start < chars.len() {
        let w = if is_first { first_w } else { cont_w };
        if chars.len() - start <= w {
            result.push((start, chars[start..].to_vec()));
            break;
        }
        let candidate_end = start + w;
        let mut split_at = None;
        for i in (start + 1..=candidate_end).rev() {
            if chars[i - 1].is_whitespace() {
                split_at = Some(i);
                break;
            }
        }
        let end = match split_at {
            Some(idx) => idx,
            None => candidate_end,
        };
        result.push((start, chars[start..end].to_vec()));
        start = end;
        is_first = false;
    }
    result
}

/// Word-wraps a slice of Unicode characters to fit within visual width `w`.
fn wrap_chars_by_word(chars: &[char], w: usize) -> Vec<(usize, Vec<char>)> {
    let mut result = Vec::new();
    let mut start = 0;
    while start < chars.len() {
        if chars.len() - start <= w {
            result.push((start, chars[start..].to_vec()));
            break;
        }
        let candidate_end = start + w;
        let mut split_at = None;
        for i in (start + 1..=candidate_end).rev() {
            if chars[i - 1].is_whitespace() {
                split_at = Some(i);
                break;
            }
        }
        let end = match split_at {
            Some(idx) => idx,
            None => candidate_end,
        };
        result.push((start, chars[start..end].to_vec()));
        start = end;
    }
    result
}

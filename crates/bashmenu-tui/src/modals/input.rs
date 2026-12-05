//! Single-line text input modal prompt dialog.

use super::frame::render_modal_frame;
use crate::style::ResolvedThemeStyles;
use bashmenu_core::t;
use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;

/// Interactive text input prompt modal
#[derive(Debug, Clone)]
pub struct InputModal {
    /// Dialog title header
    pub title: String,
    /// Prompt description label shown above input box
    pub prompt: String,
    /// Current text string content
    pub value: String,
    /// Cursor position measured in Unicode character indices
    pub cursor_pos: usize,
    /// Horizontal scroll offset in columns for long text strings
    pub scroll_offset: usize,
    /// Selection anchor index when selecting text
    pub selection_anchor: Option<usize>,
    /// Whether to mask input characters with asterisks (for passwords)
    pub masked: bool,
}

impl InputModal {
    /// Constructs a new input modal with given title, prompt, and initial value.
    pub fn new(title: impl Into<String>, prompt: impl Into<String>, initial_val: &str) -> Self {
        let char_count = initial_val.chars().count();
        Self {
            title: title.into(),
            prompt: prompt.into(),
            value: initial_val.to_string(),
            cursor_pos: char_count,
            scroll_offset: 0,
            selection_anchor: None,
            masked: false,
        }
    }

    /// Configures whether input characters are visually masked with asterisks (`*`).
    pub fn with_masked(mut self, masked: bool) -> Self {
        self.masked = masked;
        self
    }

    /// Returns the active selection character index range `(start, end)` if any.
    pub fn selection_range(&self) -> Option<(usize, usize)> {
        self.selection_anchor.and_then(|anchor| {
            let count = self.value.chars().count();
            let c = self.cursor_pos.min(count);
            let a = anchor.min(count);
            if a != c {
                Some((a.min(c), a.max(c)))
            } else {
                None
            }
        })
    }

    /// Deletes currently selected text range, returning true if a selection was removed.
    pub fn delete_selection(&mut self) -> bool {
        if let Some((start, end)) = self.selection_range() {
            let mut chars: Vec<char> = self.value.chars().collect();
            chars.drain(start..end);
            self.value = chars.into_iter().collect();
            self.cursor_pos = start;
            self.selection_anchor = None;
            true
        } else {
            false
        }
    }

    /// Pastes text at cursor position, replacing active selection if present.
    pub fn paste(&mut self, text: &str) {
        self.delete_selection();
        let clean: String = text.chars().filter(|c| *c != '\n' && *c != '\r').collect();
        if !clean.is_empty() {
            let mut chars: Vec<char> = self.value.chars().collect();
            let pos = self.cursor_pos.min(chars.len());
            for (idx, ch) in clean.chars().enumerate() {
                chars.insert(pos + idx, ch);
            }
            self.cursor_pos = pos + clean.chars().count();
            self.value = chars.into_iter().collect();
        }
    }

    /// Handles keyboard input with modifiers.
    pub fn handle_key_with_modifiers(
        &mut self,
        code: KeyCode,
        modifiers: KeyModifiers,
    ) -> Option<Option<String>> {
        let char_count = self.value.chars().count();
        if self.cursor_pos > char_count {
            self.cursor_pos = char_count;
        }

        let is_shift = modifiers.contains(KeyModifiers::SHIFT);
        let is_ctrl = modifiers.contains(KeyModifiers::CONTROL);

        // Ctrl shortcuts
        if is_ctrl {
            match code {
                KeyCode::Char('a') | KeyCode::Char('A') => {
                    self.selection_anchor = Some(0);
                    self.cursor_pos = self.value.chars().count();
                    return None;
                }
                KeyCode::Char('c') | KeyCode::Char('C') => {
                    if let Some((start, end)) = self.selection_range() {
                        let snippet: String =
                            self.value.chars().skip(start).take(end - start).collect();
                        crate::clipboard::set_clipboard_text(&snippet);
                    }
                    return None;
                }
                KeyCode::Char('x') | KeyCode::Char('X') => {
                    if let Some((start, end)) = self.selection_range() {
                        let snippet: String =
                            self.value.chars().skip(start).take(end - start).collect();
                        crate::clipboard::set_clipboard_text(&snippet);
                        self.delete_selection();
                    }
                    return None;
                }
                KeyCode::Char('v') | KeyCode::Char('V') => {
                    if let Some(text) = crate::clipboard::get_clipboard_text() {
                        self.paste(&text);
                    }
                    return None;
                }
                KeyCode::Left => {
                    if is_shift {
                        if self.selection_anchor.is_none() {
                            self.selection_anchor = Some(self.cursor_pos);
                        }
                    } else {
                        self.selection_anchor = None;
                    }
                    self.move_word_left();
                    return None;
                }
                KeyCode::Right => {
                    if is_shift {
                        if self.selection_anchor.is_none() {
                            self.selection_anchor = Some(self.cursor_pos);
                        }
                    } else {
                        self.selection_anchor = None;
                    }
                    self.move_word_right();
                    return None;
                }
                _ => {}
            }
        }

        match code {
            KeyCode::Char(c) => {
                self.delete_selection();
                let mut chars: Vec<char> = self.value.chars().collect();
                chars.insert(self.cursor_pos, c);
                self.cursor_pos += 1;
                self.value = chars.into_iter().collect();
                None
            }
            KeyCode::Backspace => {
                if !self.delete_selection() && self.cursor_pos > 0 {
                    let mut chars: Vec<char> = self.value.chars().collect();
                    if self.cursor_pos <= chars.len() {
                        chars.remove(self.cursor_pos - 1);
                        self.cursor_pos -= 1;
                        self.value = chars.into_iter().collect();
                    }
                }
                None
            }
            KeyCode::Delete => {
                if !self.delete_selection() {
                    let mut chars: Vec<char> = self.value.chars().collect();
                    if self.cursor_pos < chars.len() {
                        chars.remove(self.cursor_pos);
                        self.value = chars.into_iter().collect();
                    }
                }
                None
            }
            KeyCode::Left => {
                if is_shift {
                    if self.selection_anchor.is_none() {
                        self.selection_anchor = Some(self.cursor_pos);
                    }
                } else {
                    self.selection_anchor = None;
                }
                if self.cursor_pos > 0 {
                    self.cursor_pos -= 1;
                }
                None
            }
            KeyCode::Right => {
                if is_shift {
                    if self.selection_anchor.is_none() {
                        self.selection_anchor = Some(self.cursor_pos);
                    }
                } else {
                    self.selection_anchor = None;
                }
                if self.cursor_pos < self.value.chars().count() {
                    self.cursor_pos += 1;
                }
                None
            }
            KeyCode::Home => {
                if is_shift {
                    if self.selection_anchor.is_none() {
                        self.selection_anchor = Some(self.cursor_pos);
                    }
                } else {
                    self.selection_anchor = None;
                }
                self.cursor_pos = 0;
                None
            }
            KeyCode::End => {
                if is_shift {
                    if self.selection_anchor.is_none() {
                        self.selection_anchor = Some(self.cursor_pos);
                    }
                } else {
                    self.selection_anchor = None;
                }
                self.cursor_pos = self.value.chars().count();
                None
            }
            KeyCode::Enter => Some(Some(self.value.clone())),
            KeyCode::Esc => Some(None),
            _ => None,
        }
    }

    /// Handles keyboard input (without explicit modifiers).
    /// Returns:
    /// - `None` while pending
    /// - `Some(Some(value))` when user submits with Enter
    /// - `Some(None)` when user cancels with Esc
    pub fn handle_key(&mut self, code: KeyCode) -> Option<Option<String>> {
        self.handle_key_with_modifiers(code, KeyModifiers::NONE)
    }

    /// Moves cursor left by one word boundary, skipping whitespace and grouping alphanumerics.
    pub fn move_word_left(&mut self) {
        if self.cursor_pos == 0 {
            return;
        }
        let chars: Vec<char> = self.value.chars().collect();
        let mut i = self.cursor_pos.min(chars.len());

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

        self.cursor_pos = i;
    }

    /// Moves cursor right by one word boundary, skipping whitespace and grouping alphanumerics.
    pub fn move_word_right(&mut self) {
        let chars: Vec<char> = self.value.chars().collect();
        let len = chars.len();

        if self.cursor_pos >= len {
            return;
        }

        let mut i = self.cursor_pos;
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

        self.cursor_pos = i;
    }

    /// Computes dialog dimensions and wrapped prompt lines for the given screen area
    pub fn compute_layout(&self, area: Rect) -> (u16, u16, Vec<String>) {
        let max_w = area.width.saturating_sub(4);
        let preferred_w = 68.max(area.width * 75 / 100);
        let dialog_w = preferred_w.min(max_w).max(20.min(max_w));

        let inner_w = dialog_w.saturating_sub(2);
        let content_w = inner_w.saturating_sub(4) as usize;

        let prompt_lines = if self.prompt.trim().is_empty() || content_w == 0 {
            Vec::new()
        } else {
            wrap_prompt_text(&self.prompt, content_w)
        };

        let prompt_count = prompt_lines.len().max(1) as u16;
        let max_h = area.height.saturating_sub(2);
        let dialog_h = (prompt_count + 7).min(max_h).max(7.min(max_h));

        (dialog_w, dialog_h, prompt_lines)
    }

    /// Returns the target dialog dimensions for this modal.
    pub fn dialog_dimensions(&self, area: Rect) -> (u16, u16) {
        let (w, h, _) = self.compute_layout(area);
        (w, h)
    }

    /// Handles mouse clicks on OK or Cancel buttons, or clicking into the input field
    pub fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) -> Option<Option<String>> {
        if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
            let row = mouse.row;
            let col = mouse.column;

            let (dialog_w, dialog_h, prompt_lines) = self.compute_layout(area);
            let inner_area = super::frame::compute_modal_inner(area, dialog_w, dialog_h);

            if super::frame::is_close_button_clicked(inner_area, row, col) {
                return Some(None);
            }

            let btn_y = inner_area.y + inner_area.height.saturating_sub(2);
            let center_x = inner_area.x + inner_area.width / 2;
            let ok_x = center_x.saturating_sub(12);
            let cancel_x = center_x + 2;

            if row == btn_y {
                if col >= ok_x && col < ok_x + 8 {
                    return Some(Some(self.value.clone()));
                } else if col >= cancel_x && col < cancel_x + 12 {
                    return Some(None);
                } else if col < center_x {
                    return Some(Some(self.value.clone()));
                } else {
                    return Some(None);
                }
            }

            // Click inside input box
            let input_y = inner_area.y + prompt_lines.len() as u16 + 1;
            let input_x = inner_area.x + 2;
            let input_w = inner_area.width.saturating_sub(4) as usize;
            if row == input_y && col >= input_x && col < input_x + input_w as u16 {
                let rel_col = (col - input_x) as usize;
                let char_count = self.value.chars().count();
                self.cursor_pos = (self.scroll_offset + rel_col).min(char_count);
            }
        }
        None
    }

    /// Renders the input modal dialog.
    /// Invariant: All text is strictly bounded within the modal frame. Text never exceeds the window width.
    pub fn render(&self, area: Rect, styles: &ResolvedThemeStyles, buf: &mut Buffer) -> Rect {
        let (dialog_w, dialog_h, prompt_lines) = self.compute_layout(area);

        let inner = render_modal_frame(area, dialog_w, dialog_h, &self.title, styles, buf);

        // 1. Prompt lines (wrapped at word boundaries)
        let avail_w = inner.width.saturating_sub(4) as usize;
        for (idx, line) in prompt_lines.iter().enumerate() {
            let py = inner.y + idx as u16;
            if py < inner.y + inner.height.saturating_sub(4) {
                let clipped: String = line.chars().take(avail_w).collect();
                buf.set_string(inner.x + 2, py, &clipped, styles.text);
            }
        }

        // 2. Input Box Field
        let input_y = inner.y + prompt_lines.len() as u16 + 1;
        let input_x = inner.x + 2;
        let input_w = inner.width.saturating_sub(4) as usize;

        if input_w > 0 && input_y < inner.y + inner.height.saturating_sub(1) {
            let char_count = self.value.chars().count();
            let safe_cursor = self.cursor_pos.min(char_count);

            // Compute scroll offset to ensure cursor is visible within input_w
            let scroll = if safe_cursor < self.scroll_offset {
                safe_cursor
            } else if safe_cursor >= self.scroll_offset + input_w {
                safe_cursor.saturating_sub(input_w) + 1
            } else {
                self.scroll_offset
            };

            let vis_chars: Vec<char> = self.value.chars().skip(scroll).take(input_w).collect();
            let sel_range = self.selection_range();

            for i in 0..input_w {
                let char_idx = scroll + i;
                let ch = if i < vis_chars.len() {
                    if self.masked {
                        '*'
                    } else {
                        vis_chars[i]
                    }
                } else {
                    ' '
                };
                let is_selected = sel_range
                    .map(|(s, e)| char_idx >= s && char_idx < e)
                    .unwrap_or(false);
                let is_cur = char_idx == safe_cursor;

                let cell_style = if is_selected || is_cur {
                    ResolvedThemeStyles::cursor_style_for(styles.input_box)
                } else {
                    styles.input_box
                };

                let cell = &mut buf[(input_x + i as u16, input_y)];
                cell.set_char(ch);
                cell.set_style(cell_style);
            }
        }

        // 3. Action Buttons [ OK ] and [ Cancel ]
        let btn_y = inner.y + inner.height.saturating_sub(2);
        let center_x = inner.x + inner.width / 2;
        let right_bound = inner.x + inner.width;

        let ok_label = t!("common.buttons.ok");
        let cancel_label = t!("common.buttons.cancel");
        let ok_str = format!(" [ {} ] ", ok_label);
        let cancel_str = format!(" [ {} ] ", cancel_label);

        let ok_x = center_x.saturating_sub(12).max(inner.x + 1);
        let cancel_x = (center_x + 2).max(ok_x + ok_str.len() as u16 + 1);

        if ok_x < right_bound {
            let max_ok = (right_bound - ok_x) as usize;
            let clipped_ok: String = ok_str.chars().take(max_ok).collect();
            buf.set_string(
                ok_x,
                btn_y,
                &clipped_ok,
                styles.highlight.add_modifier(Modifier::BOLD),
            );
        }
        if cancel_x < right_bound {
            let max_c = (right_bound - cancel_x) as usize;
            let clipped_cancel: String = cancel_str.chars().take(max_c).collect();
            buf.set_string(cancel_x, btn_y, &clipped_cancel, styles.modal_cancel_button);
        }

        inner
    }
}

/// Word wrapper for modal prompt strings. Respects explicit newlines and breaks
/// long words using visible column widths.
pub fn wrap_prompt_text(text: &str, max_w: usize) -> Vec<String> {
    if max_w == 0 {
        return Vec::new();
    }
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        if paragraph.trim().is_empty() {
            lines.push(String::new());
            continue;
        }
        let vis_w =
            unicode_width::UnicodeWidthStr::width(crate::bbcode::strip_bbcode(paragraph).as_str());
        if vis_w <= max_w {
            lines.push(paragraph.to_string());
            continue;
        }
        let mut current = String::new();
        for word in paragraph.split_whitespace() {
            let word_w = unicode_width::UnicodeWidthStr::width(word);
            let current_w = unicode_width::UnicodeWidthStr::width(current.as_str());

            if current.is_empty() {
                if word_w <= max_w {
                    current.push_str(word);
                } else {
                    let mut chunk = String::new();
                    let mut chunk_w = 0;
                    for ch in word.chars() {
                        let ch_w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(1);
                        if chunk_w + ch_w > max_w && !chunk.is_empty() {
                            lines.push(chunk);
                            chunk = String::new();
                            chunk_w = 0;
                        }
                        chunk.push(ch);
                        chunk_w += ch_w;
                    }
                    if !chunk.is_empty() {
                        current = chunk;
                    }
                }
            } else if current_w + 1 + word_w <= max_w {
                current.push(' ');
                current.push_str(word);
            } else {
                lines.push(current);
                current = String::new();
                if word_w <= max_w {
                    current.push_str(word);
                } else {
                    let mut chunk = String::new();
                    let mut chunk_w = 0;
                    for ch in word.chars() {
                        let ch_w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(1);
                        if chunk_w + ch_w > max_w && !chunk.is_empty() {
                            lines.push(chunk);
                            chunk = String::new();
                            chunk_w = 0;
                        }
                        chunk.push(ch);
                        chunk_w += ch_w;
                    }
                    if !chunk.is_empty() {
                        current = chunk;
                    }
                }
            }
        }
        if !current.is_empty() {
            lines.push(current);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

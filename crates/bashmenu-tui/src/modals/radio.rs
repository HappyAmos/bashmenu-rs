//! Radio selection modal dialog presenting options with radio buttons.

use super::frame::{compute_modal_inner, is_close_button_clicked, render_modal_scrollbar};
use crate::marquee::{get_marquee_slice, MarqueeTracker};
use crate::style::ResolvedThemeStyles;
use bashmenu_core::t;
use crossterm::event::{KeyCode, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Truncates `text` to fit within `max_w` display columns, appending `…` when clipped.
fn truncate_with_ellipsis(text: &str, max_w: usize) -> String {
    if max_w == 0 {
        return String::new();
    }
    if UnicodeWidthStr::width(text) <= max_w {
        return text.to_string();
    }
    if max_w == 1 {
        return "…".to_string();
    }
    let mut out = String::new();
    let mut w = 0usize;
    for ch in text.chars() {
        let cw = ch.width().unwrap_or(0);
        if w + cw + 1 > max_w {
            break;
        }
        out.push(ch);
        w += cw;
    }
    out.push('…');
    out
}

/// Interactive radio-button selection modal dialog.
#[derive(Debug, Clone)]
pub struct RadioModal {
    /// Dialog title header
    pub title: String,
    /// Explanatory prompt message
    pub message: String,
    /// List of choice options as `(value, label)` pairs
    pub options: Vec<(String, String)>,
    /// Currently chosen option value
    pub selected_val: String,
    /// Cursor index within options list
    pub cursor_idx: usize,
    /// Focused button index (`None` = list, `Some(0)` = Ok, `Some(1)` = Cancel)
    pub focused_btn: Option<usize>,
    /// Vertical scroll offset for overflowing option lists
    scroll_offset: std::cell::Cell<usize>,
    /// Last rendered visible option row count (for mouse wheel & hit-testing)
    last_visible_rows: std::cell::Cell<usize>,
    /// When true, `render()` adjusts `scroll_offset` to keep `cursor_idx` in view
    follow_cursor: std::cell::Cell<bool>,
    /// Horizontal marquee tracker for overflowing highlighted option labels
    pub marquee: MarqueeTracker,
}

impl RadioModal {
    /// Constructs a radio selection modal initialized with available options and current value.
    pub fn new(
        title: impl Into<String>,
        message: impl Into<String>,
        options: Vec<(String, String)>,
        current_val: impl Into<String>,
    ) -> Self {
        let selected_val = current_val.into();
        let mut cursor_idx = 0;
        for (idx, (val, _)) in options.iter().enumerate() {
            if val == &selected_val {
                cursor_idx = idx;
                break;
            }
        }
        Self {
            title: title.into(),
            message: message.into(),
            options,
            selected_val,
            cursor_idx,
            focused_btn: None,
            scroll_offset: std::cell::Cell::new(0),
            last_visible_rows: std::cell::Cell::new(0),
            follow_cursor: std::cell::Cell::new(true),
            marquee: MarqueeTracker::default(),
        }
    }

    /// Advances the horizontal marquee ticker for overflowing option labels.
    /// Returns `true` if the offset advanced and a redraw is needed.
    pub fn tick_marquee(&mut self) -> bool {
        self.marquee.tick()
    }

    /// Handles keyboard input. Returns `Some(Some(val))` on submit, `Some(None)` on cancel, `None` while pending.
    pub fn handle_key(&mut self, code: KeyCode) -> Option<Option<String>> {
        match code {
            KeyCode::Esc | KeyCode::Char('c') | KeyCode::Char('C') => Some(None),
            KeyCode::Char(ch) if ch.is_ascii_digit() && ch != '0' => {
                let idx = (ch as u8 - b'1') as usize;
                if idx < self.options.len() {
                    if self.cursor_idx != idx {
                        self.marquee.reset();
                    }
                    self.cursor_idx = idx;
                    self.selected_val = self.options[idx].0.clone();
                    self.follow_cursor.set(true);
                }
                None
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if self.focused_btn.is_some() {
                    self.focused_btn = None;
                    self.marquee.reset();
                } else if self.cursor_idx > 0 {
                    self.cursor_idx -= 1;
                    self.marquee.reset();
                }
                self.follow_cursor.set(true);
                None
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if self.focused_btn.is_none() {
                    if self.cursor_idx + 1 < self.options.len() {
                        self.cursor_idx += 1;
                        self.marquee.reset();
                    } else {
                        self.focused_btn = Some(0);
                    }
                }
                self.follow_cursor.set(true);
                None
            }
            KeyCode::PageUp => {
                let step = self.last_visible_rows.get().max(5);
                self.focused_btn = None;
                self.cursor_idx = self.cursor_idx.saturating_sub(step);
                self.marquee.reset();
                self.follow_cursor.set(true);
                None
            }
            KeyCode::PageDown => {
                let step = self.last_visible_rows.get().max(5);
                self.focused_btn = None;
                if !self.options.is_empty() {
                    self.cursor_idx = (self.cursor_idx + step).min(self.options.len() - 1);
                }
                self.marquee.reset();
                self.follow_cursor.set(true);
                None
            }
            KeyCode::Home => {
                self.focused_btn = None;
                self.cursor_idx = 0;
                self.marquee.reset();
                self.follow_cursor.set(true);
                None
            }
            KeyCode::End => {
                self.focused_btn = None;
                if !self.options.is_empty() {
                    self.cursor_idx = self.options.len() - 1;
                }
                self.marquee.reset();
                self.follow_cursor.set(true);
                None
            }
            KeyCode::Left | KeyCode::Char('h') => {
                if let Some(btn) = self.focused_btn {
                    self.focused_btn = Some(if btn == 0 { 1 } else { 0 });
                }
                None
            }
            KeyCode::Right | KeyCode::Char('l') => {
                if let Some(btn) = self.focused_btn {
                    self.focused_btn = Some(if btn == 0 { 1 } else { 0 });
                }
                None
            }
            KeyCode::Tab => {
                self.focused_btn = match self.focused_btn {
                    None => Some(0),
                    Some(0) => Some(1),
                    Some(_) => None,
                };
                None
            }
            KeyCode::BackTab => {
                self.focused_btn = match self.focused_btn {
                    None => Some(1),
                    Some(1) => Some(0),
                    Some(_) => None,
                };
                None
            }
            KeyCode::Char(' ') => {
                if self.focused_btn.is_none() && self.cursor_idx < self.options.len() {
                    self.selected_val = self.options[self.cursor_idx].0.clone();
                }
                None
            }
            KeyCode::Enter => {
                match self.focused_btn {
                    Some(1) => Some(None), // Cancel
                    _ => {
                        // If on list, select cursor item and submit
                        if self.cursor_idx < self.options.len() {
                            self.selected_val = self.options[self.cursor_idx].0.clone();
                        }
                        Some(Some(self.selected_val.clone()))
                    }
                }
            }
            _ => None,
        }
    }

    /// Computes dialog dimensions and inner rect
    fn compute_layout(&self, area: Rect) -> (Rect, Vec<String>) {
        let (dialog_w, dialog_h) = self.dialog_dimensions(area);
        let inner = compute_modal_inner(area, dialog_w, dialog_h);
        let max_w = 64_u16.min(area.width.saturating_sub(4));
        let avail_w = max_w.saturating_sub(6) as usize;
        let msg_lines = if avail_w > 0 && !self.message.trim().is_empty() {
            super::input::wrap_prompt_text(&self.message, avail_w)
        } else {
            Vec::new()
        };
        (inner, msg_lines)
    }

    /// Returns the target dialog dimensions for this modal.
    pub fn dialog_dimensions(&self, area: Rect) -> (u16, u16) {
        let max_w = 64_u16.min(area.width.saturating_sub(4));
        let avail_w = max_w.saturating_sub(6) as usize;
        let msg_lines = if avail_w > 0 && !self.message.trim().is_empty() {
            super::input::wrap_prompt_text(&self.message, avail_w)
        } else {
            Vec::new()
        };
        let msg_count = msg_lines.len().max(1);
        let max_h = area.height.saturating_sub(2).min(18);
        let dialog_w = max_w.max(20.min(max_w));
        let dialog_h = ((msg_count + self.options.len() + 6) as u16)
            .min(max_h)
            .max(8.min(max_h));
        (dialog_w, dialog_h)
    }

    /// Handles immediate mouse click and mouse wheel scrolling
    pub fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) -> Option<Option<String>> {
        match mouse.kind {
            MouseEventKind::ScrollUp => {
                let visible = self.last_visible_rows.get();
                if visible > 0 && self.options.len() > visible {
                    let max_scroll = self.options.len().saturating_sub(visible);
                    let next = self.scroll_offset.get().min(max_scroll).saturating_sub(2);
                    self.scroll_offset.set(next);
                    self.follow_cursor.set(false);
                } else if self.cursor_idx > 0 {
                    self.cursor_idx -= 1;
                    self.marquee.reset();
                }
                return None;
            }
            MouseEventKind::ScrollDown => {
                let visible = self.last_visible_rows.get();
                if visible > 0 && self.options.len() > visible {
                    let max_scroll = self.options.len().saturating_sub(visible);
                    let next = self
                        .scroll_offset
                        .get()
                        .min(max_scroll)
                        .saturating_add(2)
                        .min(max_scroll);
                    self.scroll_offset.set(next);
                    self.follow_cursor.set(false);
                } else if self.cursor_idx + 1 < self.options.len() {
                    self.cursor_idx += 1;
                    self.marquee.reset();
                }
                return None;
            }
            MouseEventKind::Down(MouseButton::Left) => {}
            _ => return None,
        }

        let row = mouse.row;
        let col = mouse.column;
        let (dialog_w, dialog_h) = self.dialog_dimensions(area);
        let layout = crate::active_modal_layout(crate::ModalLayoutKind::Universal);
        let flags = crate::ModalEvalFlags::default().with_flag("has_buttons", true);
        let geom = super::frame::solve_modal_in_area(area, dialog_w, dialog_h, &layout, &flags);
        let (inner_area, msg_lines) = self.compute_layout(area);

        if is_close_button_clicked(inner_area, row, col) {
            return Some(None);
        }

        // Check option clicks inside solved modal-body slot
        let body_rect = geom.slot("modal-body").unwrap_or(geom.inner_rect);
        let opt_start_y = body_rect.y + 1 + msg_lines.len() as u16 + 1;
        let visible_opts = (body_rect.y + body_rect.height).saturating_sub(opt_start_y) as usize;
        let max_scroll = self.options.len().saturating_sub(visible_opts);
        let scroll = self.scroll_offset.get().min(max_scroll);
        if row >= opt_start_y
            && row < body_rect.y + body_rect.height
            && col >= body_rect.x
            && col < body_rect.x + body_rect.width
        {
            let idx = scroll + (row - opt_start_y) as usize;
            if let Some((val, _)) = self.options.get(idx) {
                if self.cursor_idx != idx || self.focused_btn.is_some() {
                    self.marquee.reset();
                }
                self.cursor_idx = idx;
                self.selected_val = val.clone();
                self.focused_btn = None;
                self.follow_cursor.set(true);
                return None;
            }
        }

        // Check button clicks inside solved modal-buttons slot
        let btn_rect = geom.slot("modal-buttons").unwrap_or_else(|| {
            Rect::new(
                inner_area.x,
                inner_area.y + inner_area.height.saturating_sub(2),
                inner_area.width,
                1,
            )
        });
        if row == btn_rect.y && col >= btn_rect.x && col < btn_rect.x + btn_rect.width {
            let center_x = btn_rect.x + btn_rect.width / 2;
            if col < center_x {
                return Some(Some(self.selected_val.clone()));
            } else {
                return Some(None);
            }
        }
        None
    }

    /// Renders the radio modal driven by `modal.html`.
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
        let inner_avail_w = body_rect.width.saturating_sub(2) as usize;
        let msg_lines = if inner_avail_w > 0 && !self.message.trim().is_empty() {
            super::input::wrap_prompt_text(&self.message, inner_avail_w)
        } else {
            Vec::new()
        };

        // 1. Render Message Text inside solved modal-body slot
        for (i, line) in msg_lines.iter().enumerate() {
            let py = body_rect.y + 1 + i as u16;
            if py < body_rect.y + body_rect.height {
                let clipped: String = line.chars().take(inner_avail_w).collect();
                buf.set_string(body_rect.x + 1, py, &clipped, styles.text);
            }
        }

        // 2. Render Options with Radio Buttons inside solved modal-body slot (scrollable)
        let opt_start_y = body_rect.y + 1 + msg_lines.len() as u16 + 1;
        let visible_opts = (body_rect.y + body_rect.height).saturating_sub(opt_start_y) as usize;
        self.last_visible_rows.set(visible_opts);

        let needs_scrollbar = geom.slot_scrollbar("modal-body", true)
            && self.options.len() > visible_opts
            && visible_opts >= 3;
        let max_scroll = self.options.len().saturating_sub(visible_opts);
        let mut scroll = self.scroll_offset.get().min(max_scroll);
        if self.follow_cursor.get() && visible_opts > 0 {
            if self.cursor_idx < scroll {
                scroll = self.cursor_idx;
            } else if self.cursor_idx >= scroll + visible_opts {
                scroll = self.cursor_idx.saturating_sub(visible_opts - 1);
            }
        }
        scroll = scroll.min(max_scroll);
        self.scroll_offset.set(scroll);

        let opt_avail_w = if needs_scrollbar {
            inner_avail_w.saturating_sub(1)
        } else {
            inner_avail_w
        };

        for (row_i, (val, label)) in self
            .options
            .iter()
            .skip(scroll)
            .take(visible_opts)
            .enumerate()
        {
            let idx = scroll + row_i;
            let opt_y = opt_start_y + row_i as u16;
            if opt_y >= body_rect.y + body_rect.height {
                break;
            }

            let is_checked = val == &self.selected_val;
            let is_cursor = idx == self.cursor_idx && self.focused_btn.is_none();

            let radio_mark = if is_checked { "(●)" } else { "(○)" };
            let prefix = format!(" {} {}. ", radio_mark, idx + 1);
            let prefix_w = UnicodeWidthStr::width(prefix.as_str());
            let display_text = if prefix_w >= opt_avail_w {
                truncate_with_ellipsis(&prefix, opt_avail_w)
            } else {
                let label_avail_w = opt_avail_w - prefix_w;
                let display_label = if UnicodeWidthStr::width(label.as_str()) > label_avail_w {
                    if is_cursor {
                        get_marquee_slice(
                            label,
                            label_avail_w,
                            self.marquee.offset,
                            &styles.marquee_char,
                            styles.marquee_gap,
                        )
                    } else {
                        truncate_with_ellipsis(label, label_avail_w)
                    }
                } else {
                    label.clone()
                };
                format!("{}{}", prefix, display_label)
            };

            let row_style = if is_cursor {
                styles.highlight.add_modifier(Modifier::BOLD)
            } else if is_checked {
                styles.accent
            } else {
                styles.text
            };

            buf.set_string(body_rect.x + 1, opt_y, &display_text, row_style);
        }

        if needs_scrollbar {
            render_modal_scrollbar(
                body_rect.x + body_rect.width.saturating_sub(1),
                opt_start_y,
                visible_opts,
                self.options.len(),
                scroll,
                styles,
                buf,
            );
        }

        // 3. Render Buttons: [ Ok ]  [ Cancel ] inside solved modal-buttons slot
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

        let ok_focused = self.focused_btn == Some(0);
        let cancel_focused = self.focused_btn == Some(1);

        let ok_label = t!("common.buttons.ok");
        let cancel_label = t!("common.buttons.cancel");

        let ok_str = if ok_focused {
            format!(" [  {}  ] ", ok_label)
        } else {
            format!("    {}    ", ok_label)
        };
        let cancel_str = if cancel_focused {
            format!(" [ {} ] ", cancel_label)
        } else {
            format!("   {}   ", cancel_label)
        };

        let ok_style = if ok_focused {
            styles.highlight.add_modifier(Modifier::BOLD)
        } else {
            styles.modal_yes_button
        };
        let cancel_style = if cancel_focused {
            styles.highlight.add_modifier(Modifier::BOLD)
        } else {
            styles.modal_cancel_button
        };

        let right_bound = btn_rect.x + btn_rect.width;
        let ok_x = center_x.saturating_sub(14).max(inner.x + 1);
        let cancel_x = (center_x + 2).max(ok_x + ok_str.len() as u16 + 1);

        if ok_x < right_bound {
            let max_w = (right_bound - ok_x) as usize;
            let clipped: String = ok_str.chars().take(max_w).collect();
            buf.set_string(ok_x, btn_y, &clipped, ok_style);
        }
        if cancel_x < right_bound {
            let max_w = (right_bound - cancel_x) as usize;
            let clipped: String = cancel_str.chars().take(max_w).collect();
            buf.set_string(cancel_x, btn_y, &clipped, cancel_style);
        }

        inner
    }
}

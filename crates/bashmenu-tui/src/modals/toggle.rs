//! Toggle modal dialog for boolean configuration options (True / False / Cancel).

use super::frame::{compute_modal_inner, is_close_button_clicked};
use crate::style::ResolvedThemeStyles;
use bashmenu_core::t;
use crossterm::event::{KeyCode, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;

/// User choice from a toggle dialog
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToggleChoice {
    /// True/Enabled option selected
    True,
    /// False/Disabled option selected
    False,
    /// Cancelled without change
    Cancel,
}

/// Interactive boolean toggle modal dialog (True / False / Cancel).
#[derive(Debug, Clone)]
pub struct ToggleModal {
    /// Dialog title header
    pub title: String,
    /// Description or prompt message
    pub message: String,
    /// Currently focused button index (0 = True, 1 = False, 2 = Cancel)
    pub focused_idx: usize,
}

impl ToggleModal {
    /// Constructs a toggle modal with the given title and message.
    pub fn new(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            message: message.into(),
            focused_idx: 0,
        }
    }

    /// Handles keyboard input. Returns `Some(choice)` when an action is selected, `None` while pending.
    pub fn handle_key(&mut self, code: KeyCode) -> Option<ToggleChoice> {
        match code {
            KeyCode::Left | KeyCode::Char('h') | KeyCode::BackTab => {
                self.focused_idx = if self.focused_idx == 0 {
                    2
                } else {
                    self.focused_idx - 1
                };
                None
            }
            KeyCode::Right | KeyCode::Char('l') | KeyCode::Tab => {
                self.focused_idx = (self.focused_idx + 1) % 3;
                None
            }
            KeyCode::Char('t') | KeyCode::Char('T') => Some(ToggleChoice::True),
            KeyCode::Char('f') | KeyCode::Char('F') => Some(ToggleChoice::False),
            KeyCode::Char('c') | KeyCode::Char('C') | KeyCode::Esc => Some(ToggleChoice::Cancel),
            KeyCode::Enter | KeyCode::Char(' ') => match self.focused_idx {
                0 => Some(ToggleChoice::True),
                1 => Some(ToggleChoice::False),
                _ => Some(ToggleChoice::Cancel),
            },
            _ => None,
        }
    }

    /// Computes dialog dimensions and inner rect
    #[allow(dead_code)]
    fn compute_layout(&self, area: Rect) -> (Rect, Vec<String>) {
        let (dialog_w, dialog_h) = self.dialog_dimensions(area);
        let inner = compute_modal_inner(area, dialog_w, dialog_h);
        let max_w = 70_u16.min(area.width.saturating_sub(4));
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
        let max_w = 70_u16.min(area.width.saturating_sub(4));
        let avail_w = max_w.saturating_sub(6) as usize;
        let msg_lines = if avail_w > 0 && !self.message.trim().is_empty() {
            super::input::wrap_prompt_text(&self.message, avail_w)
        } else {
            Vec::new()
        };
        let msg_count = msg_lines.len().max(1);
        let max_h = area.height.saturating_sub(2);
        let true_w = format!(" [  {}  ] ", t!("common.buttons.btn_true"))
            .chars()
            .count();
        let false_w = format!(" [  {}  ] ", t!("common.buttons.btn_false"))
            .chars()
            .count();
        let cancel_w = format!(" [  {}  ] ", t!("common.buttons.cancel"))
            .chars()
            .count();
        let min_btns_w = (true_w + false_w + cancel_w + 10) as u16;
        let min_title_w = self.title.chars().count() as u16 + 12;
        let dialog_w = (self.message.chars().count() as u16 + 12)
            .max(min_btns_w)
            .max(min_title_w)
            .min(max_w)
            .max(20.min(max_w));
        let dialog_h = ((msg_count + 5) as u16).min(max_h).max(7.min(max_h));
        (dialog_w, dialog_h)
    }

    /// Handles immediate mouse click
    pub fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) -> Option<ToggleChoice> {
        if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
            let row = mouse.row;
            let col = mouse.column;
            let (dialog_w, dialog_h) = self.dialog_dimensions(area);
            let layout = crate::active_modal_layout(crate::ModalLayoutKind::Universal);
            let flags = crate::ModalEvalFlags::default().with_flag("has_buttons", true);
            let geom = super::frame::solve_modal_in_area(area, dialog_w, dialog_h, &layout, &flags);
            let inner_area = super::frame::compute_modal_inner(area, dialog_w, dialog_h);

            if is_close_button_clicked(inner_area, row, col) {
                return Some(ToggleChoice::Cancel);
            }

            let btn_rect = geom.slot("modal-buttons").unwrap_or_else(|| {
                Rect::new(
                    inner_area.x,
                    inner_area.y + inner_area.height.saturating_sub(2),
                    inner_area.width,
                    1,
                )
            });
            if row == btn_rect.y && col >= btn_rect.x && col < btn_rect.x + btn_rect.width {
                let third = btn_rect.width / 3;
                let rel_x = col.saturating_sub(btn_rect.x);
                if rel_x < third {
                    return Some(ToggleChoice::True);
                } else if rel_x < third * 2 {
                    return Some(ToggleChoice::False);
                } else {
                    return Some(ToggleChoice::Cancel);
                }
            }
        }
        None
    }

    /// Renders the toggle modal driven by `modal.html`.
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
        let top_pad: u16 = if body_rect.height > msg_lines.len() as u16 + 1 {
            1
        } else {
            0
        };
        for (i, line) in msg_lines.iter().enumerate() {
            let py = body_rect.y + top_pad + i as u16;
            if py < body_rect.y + body_rect.height {
                let clipped: String = line.chars().take(inner_avail_w).collect();
                buf.set_string(body_rect.x + 1, py, &clipped, styles.text);
            }
        }

        // 2. Render Action Buttons: [ True ]  [ False ]  [ Cancel ]
        let btn_rect = geom.slot("modal-buttons").unwrap_or_else(|| {
            Rect::new(
                inner.x,
                inner.y + inner.height.saturating_sub(2),
                inner.width,
                1,
            )
        });
        let btn_y = btn_rect.y;
        let third = btn_rect.width / 3;

        let true_label = t!("common.buttons.btn_true");
        let false_label = t!("common.buttons.btn_false");
        let cancel_label = t!("common.buttons.cancel");

        let true_str = if self.focused_idx == 0 {
            format!(" [  {}  ] ", true_label)
        } else {
            format!("    {}    ", true_label)
        };
        let false_str = if self.focused_idx == 1 {
            format!(" [  {}  ] ", false_label)
        } else {
            format!("    {}    ", false_label)
        };
        let cancel_str = if self.focused_idx == 2 {
            format!(" [  {}  ] ", cancel_label)
        } else {
            format!("    {}    ", cancel_label)
        };

        let true_style = if self.focused_idx == 0 {
            styles.highlight.add_modifier(Modifier::BOLD)
        } else {
            styles.modal_yes_button
        };
        let false_style = if self.focused_idx == 1 {
            styles.highlight.add_modifier(Modifier::BOLD)
        } else {
            styles.modal_no_button
        };
        let cancel_style = if self.focused_idx == 2 {
            styles.highlight.add_modifier(Modifier::BOLD)
        } else {
            styles.modal_cancel_button
        };

        let t_x = btn_rect.x + 1;
        let f_x = btn_rect.x + third + 1;
        let c_x = btn_rect.x + third * 2 + 1;
        let right_bound = btn_rect.x + btn_rect.width;

        if t_x < right_bound {
            let max_w = (right_bound - t_x) as usize;
            let clipped: String = true_str.chars().take(max_w).collect();
            buf.set_string(t_x, btn_y, &clipped, true_style);
        }
        if f_x < right_bound {
            let max_w = (right_bound - f_x) as usize;
            let clipped: String = false_str.chars().take(max_w).collect();
            buf.set_string(f_x, btn_y, &clipped, false_style);
        }
        if c_x < right_bound {
            let max_w = (right_bound - c_x) as usize;
            let clipped: String = cancel_str.chars().take(max_w).collect();
            buf.set_string(c_x, btn_y, &clipped, cancel_style);
        }

        inner
    }
}

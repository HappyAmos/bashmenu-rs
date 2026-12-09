//! Note conflict resolution modal dialog.

use crate::style::ResolvedThemeStyles;
use bashmenu_core::t;
use crossterm::event::{KeyCode, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;

/// Conflict resolution choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteConflictChoice {
    /// 3-way line merge
    Merge,
    /// Overwrite disk version with local edits
    Overwrite,
    /// Discard local edits and reload from disk
    Reload,
    /// Save local edits under a new copy
    SaveAsCopy,
    /// Cancel and return to editing
    Cancel,
}

const BUTTON_COUNT: usize = 5;

/// Interactive modal presented when concurrent external edits conflict with
/// local changes.
#[derive(Debug, Clone)]
pub struct NoteConflictModal {
    /// Modal header title
    pub title: String,
    /// Explanatory message
    pub message: String,
    /// Note title being edited
    pub note_title: String,
    /// Local edited content
    pub local_content: String,
    /// Current disk content
    pub disk_content: String,
    /// Original base content
    pub base_content: String,
    /// Filepath of the notebook
    pub filepath: String,
    /// Currently focused button index (0..5)
    pub selected_index: usize,
}

impl NoteConflictModal {
    /// Creates a new note conflict dialog.
    pub fn new(
        note_title: &str,
        filepath: &str,
        local_content: &str,
        disk_content: &str,
        base_content: &str,
    ) -> Self {
        Self {
            title: t!("bashmenu.note_conflict_title", title => note_title),
            message: t!("bashmenu.note_conflict_msg"),
            note_title: note_title.to_string(),
            local_content: local_content.to_string(),
            disk_content: disk_content.to_string(),
            base_content: base_content.to_string(),
            filepath: filepath.to_string(),
            selected_index: 0,
        }
    }

    /// Handles keyboard events.
    pub fn handle_key(&mut self, code: KeyCode) -> Option<NoteConflictChoice> {
        match code {
            KeyCode::Left | KeyCode::Up | KeyCode::BackTab => {
                if self.selected_index == 0 {
                    self.selected_index = BUTTON_COUNT - 1;
                } else {
                    self.selected_index -= 1;
                }
                None
            }
            KeyCode::Right | KeyCode::Down | KeyCode::Tab => {
                self.selected_index = (self.selected_index + 1) % BUTTON_COUNT;
                None
            }
            KeyCode::Char('m') | KeyCode::Char('M') => Some(NoteConflictChoice::Merge),
            KeyCode::Char('o') | KeyCode::Char('O') => Some(NoteConflictChoice::Overwrite),
            KeyCode::Char('r') | KeyCode::Char('R') => Some(NoteConflictChoice::Reload),
            KeyCode::Char('s') | KeyCode::Char('S') => Some(NoteConflictChoice::SaveAsCopy),
            KeyCode::Enter => match self.selected_index {
                0 => Some(NoteConflictChoice::Merge),
                1 => Some(NoteConflictChoice::Overwrite),
                2 => Some(NoteConflictChoice::Reload),
                3 => Some(NoteConflictChoice::SaveAsCopy),
                _ => Some(NoteConflictChoice::Cancel),
            },
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') => {
                Some(NoteConflictChoice::Cancel)
            }
            _ => None,
        }
    }

    /// Selects appropriately sized button labels for the available width.
    fn button_labels(&self, inner_width: u16) -> [String; 5] {
        if inner_width >= 68 {
            [
                format!("[ {} ]", t!("common.buttons.merge")),
                format!("[ {} ]", t!("common.buttons.overwrite_disk")),
                format!("[ {} ]", t!("common.buttons.reload_disk")),
                format!("[ {} ]", t!("common.buttons.save_as_copy")),
                format!("[ {} ]", t!("common.buttons.cancel")),
            ]
        } else if inner_width >= 50 {
            [
                format!("[ {} ]", t!("common.buttons.merge")),
                format!("[ {} ]", t!("common.buttons.overwrite")),
                format!("[ {} ]", t!("common.buttons.reload")),
                format!("[ {} ]", t!("common.buttons.save")),
                format!("[ {} ]", t!("common.buttons.cancel")),
            ]
        } else {
            [
                format!("[{}]", t!("common.buttons.merge")),
                format!("[{}]", t!("common.buttons.overwrite")),
                format!("[{}]", t!("common.buttons.reload")),
                format!("[{}]", t!("common.buttons.copy")),
                format!("[{}]", t!("common.buttons.cancel")),
            ]
        }
    }

    /// Computes inner bounds and layout for modal frame and button hits.
    fn compute_layout(&self, area: Rect) -> (Rect, u16, u16) {
        let (dialog_w, dialog_h) = self.dialog_dimensions(area);
        let inner = super::frame::compute_modal_inner(area, dialog_w, dialog_h);
        (inner, dialog_w, dialog_h)
    }

    /// Returns the target dialog dimensions for this modal.
    pub fn dialog_dimensions(&self, area: Rect) -> (u16, u16) {
        let max_w = area.width.saturating_sub(4);
        let dialog_w = 74.min(max_w).max(20.min(max_w));
        let avail_w = dialog_w.saturating_sub(6) as usize;
        let wrapped = if avail_w > 0 {
            super::input::wrap_prompt_text(&self.message, avail_w)
        } else {
            Vec::new()
        };
        let msg_lines = wrapped.len().max(1);
        let max_h = area.height.saturating_sub(2);
        let dialog_h = ((msg_lines + 5) as u16).min(max_h).max(8.min(max_h));
        (dialog_w, dialog_h)
    }

    /// Handles mouse interaction.
    pub fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) -> Option<NoteConflictChoice> {
        let (inner, dialog_w, dialog_h) = self.compute_layout(area);
        let layout = crate::active_modal_layout(crate::ModalLayoutKind::Universal);
        let flags = crate::ModalEvalFlags::default().with_flag("has_buttons", true);
        let geom = super::frame::solve_modal_in_area(area, dialog_w, dialog_h, &layout, &flags);

        if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
            let row = mouse.row;
            let col = mouse.column;

            if super::frame::is_close_button_clicked(inner, row, col) {
                return Some(NoteConflictChoice::Cancel);
            }

            let btn_rect = geom.slot("modal-buttons").unwrap_or_else(|| {
                Rect::new(
                    inner.x,
                    inner.y + inner.height.saturating_sub(2),
                    inner.width,
                    1,
                )
            });
            if row == btn_rect.y {
                let btn_positions = self.calculate_button_positions(btn_rect);
                for (idx, (start_x, end_x)) in btn_positions.into_iter().enumerate() {
                    if col >= start_x && col < end_x {
                        self.selected_index = idx;
                        return match idx {
                            0 => Some(NoteConflictChoice::Merge),
                            1 => Some(NoteConflictChoice::Overwrite),
                            2 => Some(NoteConflictChoice::Reload),
                            3 => Some(NoteConflictChoice::SaveAsCopy),
                            _ => Some(NoteConflictChoice::Cancel),
                        };
                    }
                }
            }
        }
        None
    }

    /// Calculates horizontal spans `(start_x, end_x)` for each button.
    fn calculate_button_positions(&self, btn_rect: Rect) -> Vec<(u16, u16)> {
        let mut positions = Vec::new();
        let labels = self.button_labels(btn_rect.width);
        let total_btn_len: usize = labels.iter().map(|l| l.len()).sum();
        let total_gaps = labels.len().saturating_sub(1);
        let avail = btn_rect.width as usize;
        let spacing = if avail > total_btn_len && total_gaps > 0 {
            ((avail - total_btn_len) / total_gaps).max(1)
        } else {
            1
        };

        let mut curr_x = btn_rect.x;
        let right_bound = btn_rect.x + btn_rect.width;
        for label in labels {
            let start = curr_x;
            let end = (curr_x + label.len() as u16).min(right_bound);
            positions.push((start, end));
            curr_x = end + spacing as u16;
        }
        positions
    }

    /// Renders the note conflict resolution dialog driven by `modal.html`.
    pub fn render(&self, area: Rect, styles: &ResolvedThemeStyles, buf: &mut Buffer) -> Rect {
        let (inner, dialog_w, dialog_h) = self.compute_layout(area);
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
        let body_rect = geom.slot("modal-body").unwrap_or(geom.inner_rect);

        // 1. Message Lines inside solved modal-body slot
        let avail_w = body_rect.width.saturating_sub(2) as usize;
        if avail_w > 0 {
            let text_lines = super::input::wrap_prompt_text(&self.message, avail_w);
            let top_pad: u16 = if body_rect.height > text_lines.len() as u16 + 1 {
                1
            } else {
                0
            };
            for (i, line) in text_lines.iter().enumerate() {
                let py = body_rect.y + top_pad + i as u16;
                if py < body_rect.y + body_rect.height {
                    let clipped: String = line.chars().take(avail_w).collect();
                    buf.set_string(body_rect.x + 1, py, &clipped, styles.text);
                }
            }
        }

        // 2. Buttons inside solved modal-buttons slot
        let btn_rect = geom.slot("modal-buttons").unwrap_or_else(|| {
            Rect::new(
                inner.x,
                inner.y + inner.height.saturating_sub(2),
                inner.width,
                1,
            )
        });
        let btn_y = btn_rect.y;
        let positions = self.calculate_button_positions(btn_rect);
        let labels = self.button_labels(btn_rect.width);
        let right_bound = btn_rect.x + btn_rect.width;

        let focused_style = styles.highlight.add_modifier(Modifier::BOLD);
        let danger_focused = styles
            .modal_no_button
            .add_modifier(Modifier::REVERSED | Modifier::BOLD);

        for (idx, (start_x, _)) in positions.into_iter().enumerate() {
            if start_x >= right_bound {
                break;
            }
            let is_cur = idx == self.selected_index;
            let label = &labels[idx];
            let max_w = (right_bound - start_x) as usize;
            let clipped_label: String = label.chars().take(max_w).collect();
            let st = if is_cur {
                if idx == 1 {
                    danger_focused
                } else {
                    focused_style
                }
            } else {
                match idx {
                    0 => styles.modal_yes_button,
                    1 => styles.modal_no_button,
                    _ => styles.modal_cancel_button,
                }
            };
            buf.set_string(start_x, btn_y, &clipped_label, st);
        }

        inner
    }
}

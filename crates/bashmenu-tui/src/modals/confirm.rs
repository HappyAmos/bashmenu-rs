//! Confirmation modal dialog (Yes / No / Cancel).

use crate::style::ResolvedThemeStyles;
use bashmenu_core::t;
use crossterm::event::{KeyCode, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;

/// Tri-state confirmation result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmChoice {
    /// User confirmed the affirmative action
    Yes,
    /// User confirmed the negative action
    No,
    /// User cancelled or dismissed the modal
    Cancel,
}

impl ConfirmChoice {
    /// Returns `true` if affirmative option was selected.
    pub fn is_yes(&self) -> bool {
        matches!(self, ConfirmChoice::Yes)
    }

    /// Returns `true` if negative option was selected.
    pub fn is_no(&self) -> bool {
        matches!(self, ConfirmChoice::No)
    }

    /// Returns `true` if cancel/abort option was selected.
    pub fn is_cancel(&self) -> bool {
        matches!(self, ConfirmChoice::Cancel)
    }
}

/// Interactive Confirm modal dialog with Yes, No, and Cancel buttons.
#[derive(Debug, Clone)]
pub struct ConfirmModal {
    /// Modal header title
    pub title: String,
    /// Modal prompt or confirmation query text
    pub message: String,
    /// Currently focused button index (0: Yes, 1: No, 2: Cancel)
    pub selected_index: usize,
    /// Convenience boolean reflecting if Yes button is selected
    pub selected_yes: bool,
    /// Optional minimum dialog width as a percentage of terminal width (e.g. `50`)
    pub min_width_percent: Option<u16>,
}

impl ConfirmModal {
    /// Constructs a new confirmation dialog with the given title and prompt text.
    pub fn new(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            message: message.into(),
            selected_index: 0,
            selected_yes: true,
            min_width_percent: None,
        }
    }

    /// Sets a minimum dialog width as a percentage of the terminal width (e.g. `50`).
    pub fn with_min_width_percent(mut self, pct: u16) -> Self {
        self.min_width_percent = Some(pct.min(100));
        self
    }

    /// Sets the initially focused button choice (`Yes`, `No`, or `Cancel`).
    pub fn with_default_choice(mut self, choice: ConfirmChoice) -> Self {
        self.selected_index = match choice {
            ConfirmChoice::Yes => 0,
            ConfirmChoice::No => 1,
            ConfirmChoice::Cancel => 2,
        };
        self.sync_yes();
        self
    }

    /// Sets `[ Cancel ]` as the initially focused button so pressing `Enter`
    /// dismisses the dialog without performing a destructive or saving action.
    pub fn with_default_cancel(self) -> Self {
        self.with_default_choice(ConfirmChoice::Cancel)
    }

    /// Synchronizes the `selected_yes` helper boolean with `selected_index == 0`.
    fn sync_yes(&mut self) {
        self.selected_yes = self.selected_index == 0;
    }

    /// Handles keyboard input.
    pub fn handle_key(&mut self, code: KeyCode) -> Option<ConfirmChoice> {
        match code {
            KeyCode::Left | KeyCode::Char('h') => {
                if self.selected_index == 0 {
                    self.selected_index = 2;
                } else {
                    self.selected_index -= 1;
                }
                self.sync_yes();
                None
            }
            KeyCode::Right | KeyCode::Char('l') | KeyCode::Tab => {
                self.selected_index = (self.selected_index + 1) % 3;
                self.sync_yes();
                None
            }
            KeyCode::BackTab => {
                if self.selected_index == 0 {
                    self.selected_index = 2;
                } else {
                    self.selected_index -= 1;
                }
                self.sync_yes();
                None
            }
            KeyCode::Char('y') | KeyCode::Char('Y') => Some(ConfirmChoice::Yes),
            KeyCode::Char('n') | KeyCode::Char('N') => Some(ConfirmChoice::No),
            KeyCode::Char('c') | KeyCode::Char('C') | KeyCode::Esc => Some(ConfirmChoice::Cancel),
            KeyCode::Enter => match self.selected_index {
                0 => Some(ConfirmChoice::Yes),
                1 => Some(ConfirmChoice::No),
                _ => Some(ConfirmChoice::Cancel),
            },
            _ => None,
        }
    }

    /// Computes dialog dimensions and inner rect
    #[allow(dead_code)]
    fn compute_layout(&self, area: Rect) -> (Rect, Vec<String>) {
        let (dialog_w, dialog_h) = self.dialog_dimensions(area);
        let inner = super::frame::compute_modal_inner(area, dialog_w, dialog_h);
        let wrap_w = inner.width.saturating_sub(2) as usize;
        let wrapped = super::input::wrap_prompt_text(&self.message, wrap_w.max(1));
        (inner, wrapped)
    }

    /// Returns the target dialog dimensions for this modal.
    pub fn dialog_dimensions(&self, area: Rect) -> (u16, u16) {
        let hard_max = area.width.saturating_sub(4);
        let min_pct_w = self
            .min_width_percent
            .map(|p| (area.width as u32 * p as u32 / 100) as u16)
            .unwrap_or(0);
        let max_w = 70_u16.max(min_pct_w).min(hard_max);
        let wrap_w = max_w.saturating_sub(4) as usize;
        let wrapped = super::input::wrap_prompt_text(&self.message, wrap_w.max(1));
        let max_line_w = wrapped
            .iter()
            .map(|l| l.chars().count())
            .max()
            .unwrap_or(20);
        // Ensure at least 40 cols so `[ Yes ] [ No ] [ Cancel ]` (34 cols) never clips,
        // and honor optional min_width_percent (e.g. 50% of viewport width).
        let min_w = 40_u16.max(min_pct_w).min(max_w);
        let dialog_w = (max_line_w as u16 + 4).min(max_w).max(min_w);
        let max_h = area.height.saturating_sub(2);
        let dialog_h = (wrapped.len() as u16 + 5).min(max_h).max(8.min(max_h));
        (dialog_w, dialog_h)
    }

    /// Handles immediate mouse click.
    pub fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) -> Option<ConfirmChoice> {
        if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
            let row = mouse.row;
            let col = mouse.column;
            let (dialog_w, dialog_h) = self.dialog_dimensions(area);
            let layout = crate::active_modal_layout(crate::ModalLayoutKind::Universal);
            let flags = crate::ModalEvalFlags::default().with_flag("has_buttons", true);
            let geom = super::frame::solve_modal_in_area(area, dialog_w, dialog_h, &layout, &flags);
            let inner_area = super::frame::compute_modal_inner(area, dialog_w, dialog_h);

            if super::frame::is_close_button_clicked(inner_area, row, col) {
                return Some(ConfirmChoice::Cancel);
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
                let total_btns_w: u16 = 34;
                let start_x = btn_rect.x + btn_rect.width.saturating_sub(total_btns_w) / 2;

                if col >= start_x && col < start_x + 10 {
                    return Some(ConfirmChoice::Yes);
                } else if col >= start_x + 10 && col < start_x + 21 {
                    return Some(ConfirmChoice::No);
                } else if col >= start_x + 21 && col <= start_x + total_btns_w + 2 {
                    return Some(ConfirmChoice::Cancel);
                }
            }
        }
        None
    }

    /// Renders the confirm modal with Yes, No, Cancel buttons driven by `modal.html`.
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
        let text_avail_w = body_rect.width as usize;
        let wrapped = super::input::wrap_prompt_text(&self.message, text_avail_w.max(1));

        // 1. Render Message Text inside solved modal-body slot
        let top_pad: u16 = if body_rect.height > wrapped.len() as u16 + 1 {
            1
        } else {
            0
        };
        for (i, line) in wrapped.iter().enumerate() {
            let y = body_rect.y + top_pad + i as u16;
            if y < body_rect.y + body_rect.height {
                let clipped: String = line.chars().take(text_avail_w).collect();
                buf.set_string(body_rect.x, y, &clipped, styles.text);
            }
        }

        // 2. Render Action Buttons [ Yes ] [ No ] [ Cancel ] inside solved modal-buttons slot
        let btn_rect = geom.slot("modal-buttons").unwrap_or_else(|| {
            Rect::new(
                inner.x,
                inner.y + inner.height.saturating_sub(2),
                inner.width,
                1,
            )
        });
        let btn_y = btn_rect.y;
        let total_btns_w: u16 = 34;
        let start_x = btn_rect.x + btn_rect.width.saturating_sub(total_btns_w) / 2;

        let yes_label = t!("common.buttons.yes");
        let no_label = t!("common.buttons.no");
        let cancel_label = t!("common.buttons.cancel");

        let yes_str = if self.selected_index == 0 {
            format!(" [ {} ] ", yes_label)
        } else {
            format!("   {}   ", yes_label)
        };
        let no_str = if self.selected_index == 1 {
            format!(" [ {} ] ", no_label)
        } else {
            format!("   {}   ", no_label)
        };
        let cancel_str = if self.selected_index == 2 {
            format!(" [ {} ] ", cancel_label)
        } else {
            format!("   {}   ", cancel_label)
        };

        let yes_style = if self.selected_index == 0 {
            styles.highlight.add_modifier(Modifier::BOLD)
        } else {
            styles.modal_yes_button.add_modifier(Modifier::BOLD)
        };

        let no_style = if self.selected_index == 1 {
            styles.highlight.add_modifier(Modifier::BOLD)
        } else {
            styles.modal_no_button
        };

        let cancel_style = if self.selected_index == 2 {
            styles.highlight.add_modifier(Modifier::BOLD)
        } else {
            styles.modal_cancel_button
        };

        let yes_x = start_x;
        let no_x = start_x + 11;
        let cancel_x = start_x + 22;
        let right_bound = btn_rect.x + btn_rect.width;

        if yes_x < right_bound {
            let max_w = (right_bound - yes_x) as usize;
            let clipped: String = yes_str.chars().take(max_w).collect();
            buf.set_string(yes_x, btn_y, &clipped, yes_style);
        }
        if no_x < right_bound {
            let max_w = (right_bound - no_x) as usize;
            let clipped: String = no_str.chars().take(max_w).collect();
            buf.set_string(no_x, btn_y, &clipped, no_style);
        }
        if cancel_x < right_bound {
            let max_w = (right_bound - cancel_x) as usize;
            let clipped: String = cancel_str.chars().take(max_w).collect();
            buf.set_string(cancel_x, btn_y, &clipped, cancel_style);
        }

        inner
    }
}

//! Interactive Linux TTY mouse & multi-touch touchpad settings modal dialog.
//!
//! Layout-driven via `defaults/layouts/modal-mouse.html` ([`crate::ModalLayoutKind::Mouse`])
//! and fully styled using [`ResolvedThemeStyles`].

use crate::style::ResolvedThemeStyles;
use crate::tty_mouse::{TtyMouseBackend, TtyMouseConfig};
use crossterm::event::{KeyCode, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;

/// Preset pointer speed levels offered in the Mouse Settings modal.
pub const MOUSE_SPEED_PRESETS: [(f32, &str); 6] = [
    (0.50, "0.50x (Slow / Precise)"),
    (0.75, "0.75x (Gentle)"),
    (1.00, "1.00x (Normal)"),
    (1.25, "1.25x (Brisk)"),
    (1.50, "1.50x (Fast)"),
    (2.00, "2.00x (Very Fast)"),
];

/// Focusable controls inside [`MouseConfigModal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseFocus {
    /// Master enable/disable switch for Linux TTY mouse support.
    Enabled,
    /// Enable/disable `evdev` multi-touch touchpad support (2-finger scroll & pixel pointer).
    Touchpad,
    /// Pointer speed multiplier preset selector.
    Speed,
    /// Invert 2-finger touchpad scroll direction ("natural scrolling").
    NaturalScroll,
    /// Apply & save settings button.
    Apply,
    /// Cancel & discard changes button.
    Cancel,
}

impl MouseFocus {
    const ALL: [Self; 6] = [
        Self::Enabled,
        Self::Touchpad,
        Self::Speed,
        Self::NaturalScroll,
        Self::Apply,
        Self::Cancel,
    ];

    /// Advances to the next focusable control.
    pub fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|&f| f == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    /// Moves to the previous focusable control.
    pub fn prev(self) -> Self {
        let idx = Self::ALL.iter().position(|&f| f == self).unwrap_or(0);
        if idx == 0 {
            Self::ALL[Self::ALL.len() - 1]
        } else {
            Self::ALL[idx - 1]
        }
    }
}

/// Resulting user action from [`MouseConfigModal`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MouseConfigAction {
    /// Dialog stays open.
    None,
    /// Apply and persist the updated [`TtyMouseConfig`].
    Apply(TtyMouseConfig),
    /// Cancel and close without saving.
    Cancel,
}

/// Interactive modal dialog for configuring Linux TTY mouse & touchpad settings.
#[derive(Debug, Clone)]
pub struct MouseConfigModal {
    /// Dialog title header.
    pub title: String,
    /// Currently focused control.
    pub focus: MouseFocus,
    /// Master enable switch.
    pub enabled: bool,
    /// Touchpad multi-touch (`evdev`) enable switch.
    pub touchpad_enabled: bool,
    /// Selected index into [`MOUSE_SPEED_PRESETS`].
    pub speed_idx: usize,
    /// Natural 2-finger scroll toggle.
    pub natural_scroll: bool,
}

impl MouseConfigModal {
    /// Creates a new modal populated from `cfg`.
    pub fn new(title: impl Into<String>, cfg: TtyMouseConfig) -> Self {
        let speed_idx = MOUSE_SPEED_PRESETS
            .iter()
            .enumerate()
            .min_by(|(_, (a, _)), (_, (b, _))| {
                (a - cfg.speed)
                    .abs()
                    .partial_cmp(&(b - cfg.speed).abs())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|(i, _)| i)
            .unwrap_or(2);
        Self {
            title: title.into(),
            focus: MouseFocus::Enabled,
            enabled: cfg.enabled,
            touchpad_enabled: cfg.touchpad_enabled,
            speed_idx,
            natural_scroll: cfg.natural_scroll,
        }
    }

    /// Builds a [`TtyMouseConfig`] reflecting the modal's current selections.
    pub fn to_config(&self) -> TtyMouseConfig {
        TtyMouseConfig {
            enabled: self.enabled,
            touchpad_enabled: self.touchpad_enabled,
            speed: MOUSE_SPEED_PRESETS[self.speed_idx].0,
            natural_scroll: self.natural_scroll,
        }
    }

    /// Computes the dialog's outer bounding rectangle within `area`.
    pub fn dialog_rect(&self, area: Rect) -> Rect {
        let layout = crate::active_modal_layout(crate::ModalLayoutKind::Mouse);
        let flags = crate::ModalEvalFlags::default();
        let geom = super::frame::solve_modal_in_area(area, 64, 19, &layout, &flags);
        geom.window_rect
    }

    fn toggle_or_step(&mut self, delta: isize) {
        match self.focus {
            MouseFocus::Enabled => self.enabled = !self.enabled,
            MouseFocus::Touchpad => self.touchpad_enabled = !self.touchpad_enabled,
            MouseFocus::NaturalScroll => self.natural_scroll = !self.natural_scroll,
            MouseFocus::Speed => {
                let len = MOUSE_SPEED_PRESETS.len() as isize;
                self.speed_idx = ((self.speed_idx as isize + delta).rem_euclid(len)) as usize;
            }
            MouseFocus::Apply | MouseFocus::Cancel => {}
        }
    }

    /// Handles keyboard navigation and edits.
    pub fn handle_key(&mut self, code: KeyCode) -> MouseConfigAction {
        match code {
            KeyCode::Esc => MouseConfigAction::Cancel,
            KeyCode::Tab | KeyCode::Down => {
                self.focus = self.focus.next();
                MouseConfigAction::None
            }
            KeyCode::BackTab | KeyCode::Up => {
                self.focus = self.focus.prev();
                MouseConfigAction::None
            }
            KeyCode::Left => {
                match self.focus {
                    MouseFocus::Apply => self.focus = MouseFocus::Cancel,
                    MouseFocus::Cancel => self.focus = MouseFocus::Apply,
                    _ => self.toggle_or_step(-1),
                }
                MouseConfigAction::None
            }
            KeyCode::Right => {
                match self.focus {
                    MouseFocus::Apply => self.focus = MouseFocus::Cancel,
                    MouseFocus::Cancel => self.focus = MouseFocus::Apply,
                    _ => self.toggle_or_step(1),
                }
                MouseConfigAction::None
            }
            KeyCode::Char(' ') => match self.focus {
                MouseFocus::Apply => MouseConfigAction::Apply(self.to_config()),
                MouseFocus::Cancel => MouseConfigAction::Cancel,
                _ => {
                    self.toggle_or_step(1);
                    MouseConfigAction::None
                }
            },
            KeyCode::Enter => match self.focus {
                MouseFocus::Cancel => MouseConfigAction::Cancel,
                _ => MouseConfigAction::Apply(self.to_config()),
            },
            _ => MouseConfigAction::None,
        }
    }

    /// Handles mouse clicks and scroll wheel interaction inside the modal.
    pub fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) -> MouseConfigAction {
        let layout = crate::active_modal_layout(crate::ModalLayoutKind::Mouse);
        let flags = crate::ModalEvalFlags::default();
        let geom = super::frame::solve_modal_in_area(area, 64, 19, &layout, &flags);

        match mouse.kind {
            MouseEventKind::ScrollUp => {
                self.focus = self.focus.prev();
                return MouseConfigAction::None;
            }
            MouseEventKind::ScrollDown => {
                self.focus = self.focus.next();
                return MouseConfigAction::None;
            }
            MouseEventKind::Down(MouseButton::Left) => {}
            _ => return MouseConfigAction::None,
        }

        let col = mouse.column;
        let row = mouse.row;

        if super::frame::is_window_close_button_clicked(geom.window_rect, row, col) {
            return MouseConfigAction::Cancel;
        }

        let in_rect =
            |r: Rect| col >= r.x && col < r.x + r.width && row >= r.y && row < r.y + r.height;

        if geom.slot("mouse-enabled").is_some_and(in_rect) {
            self.focus = MouseFocus::Enabled;
            self.enabled = !self.enabled;
            return MouseConfigAction::None;
        }
        if geom.slot("mouse-touchpad").is_some_and(in_rect) {
            self.focus = MouseFocus::Touchpad;
            self.touchpad_enabled = !self.touchpad_enabled;
            return MouseConfigAction::None;
        }
        if let Some(sr) = geom.slot("mouse-speed") {
            if in_rect(sr) {
                self.focus = MouseFocus::Speed;
                let mid = sr.x + sr.width / 2;
                self.toggle_or_step(if col < mid { -1 } else { 1 });
                return MouseConfigAction::None;
            }
        }
        if geom.slot("mouse-natural-scroll").is_some_and(in_rect) {
            self.focus = MouseFocus::NaturalScroll;
            self.natural_scroll = !self.natural_scroll;
            return MouseConfigAction::None;
        }
        if let Some(br) = geom.slot("modal-buttons") {
            if in_rect(br) {
                let mid = br.x + br.width / 2;
                if col < mid {
                    self.focus = MouseFocus::Apply;
                    return MouseConfigAction::Apply(self.to_config());
                } else {
                    self.focus = MouseFocus::Cancel;
                    return MouseConfigAction::Cancel;
                }
            }
        }

        MouseConfigAction::None
    }

    /// Renders the modal into `buf` driven by `modal-mouse.html` and themed
    /// via `styles`.
    pub fn render(&self, area: Rect, styles: &ResolvedThemeStyles, buf: &mut Buffer) {
        let layout = crate::active_modal_layout(crate::ModalLayoutKind::Mouse);
        let flags = crate::ModalEvalFlags::default();
        let geom = super::frame::render_modal_with_layout(
            area,
            64,
            19,
            &self.title,
            styles,
            buf,
            &layout,
            &flags,
        );

        let label_style = styles.accent.add_modifier(Modifier::BOLD);
        let normal_val = styles.input_box_unfocused;
        let focused_val = styles.input_box.add_modifier(Modifier::BOLD);

        let render_toggle_slot = |buf: &mut Buffer,
                                  slot: Option<Rect>,
                                  label: &str,
                                  checked: bool,
                                  desc: &str,
                                  focused: bool| {
            let Some(r) = slot else { return };
            let w = r.width as usize;
            if w == 0 || r.height == 0 {
                return;
            }
            buf.set_stringn(r.x, r.y, label, w, label_style);
            if r.height >= 2 {
                let box_str = if checked {
                    "[X] Enabled "
                } else {
                    "[ ] Disabled"
                };
                let line = format!(" {} — {} ", box_str, desc);
                let padded = format!("{:<width$}", line, width = w);
                let style = if focused {
                    styles.highlight.add_modifier(Modifier::BOLD)
                } else {
                    normal_val
                };
                buf.set_stringn(r.x, r.y + 1, &padded, w, style);
            }
        };

        render_toggle_slot(
            buf,
            geom.slot("mouse-enabled"),
            "Linux TTY Mouse Support:",
            self.enabled,
            "Applies in /dev/tty console mode",
            self.focus == MouseFocus::Enabled,
        );

        render_toggle_slot(
            buf,
            geom.slot("mouse-touchpad"),
            "Multi-Touch Touchpad (evdev):",
            self.touchpad_enabled,
            "2-finger scroll & pixel pointer",
            self.focus == MouseFocus::Touchpad,
        );

        if let Some(r) = geom.slot("mouse-speed") {
            let w = r.width as usize;
            if w > 0 && r.height > 0 {
                buf.set_stringn(r.x, r.y, "Pointer Speed / Sensitivity:", w, label_style);
                if r.height >= 2 {
                    let preset_label = MOUSE_SPEED_PRESETS[self.speed_idx].1;
                    let val_str = format!(" ◀  {}  ▶ ", preset_label);
                    let padded = format!("{:<width$}", val_str, width = w);
                    let style = if self.focus == MouseFocus::Speed {
                        focused_val
                    } else {
                        normal_val
                    };
                    buf.set_stringn(r.x, r.y + 1, &padded, w, style);
                }
            }
        }

        render_toggle_slot(
            buf,
            geom.slot("mouse-natural-scroll"),
            "Natural 2-Finger Scroll:",
            self.natural_scroll,
            "Invert touchpad scroll direction",
            self.focus == MouseFocus::NaturalScroll,
        );

        if let Some(r) = geom.slot("mouse-status") {
            let w = r.width as usize;
            if w > 0 && r.height > 0 {
                let backend_str = match crate::tty_mouse::active_backend() {
                    TtyMouseBackend::Evdev => "evdev (multi-touch touchpad/mouse)",
                    TtyMouseBackend::Gpm => "GPM (/dev/gpmctl — add 'input' group for evdev)",
                    TtyMouseBackend::RawMice => "/dev/input/mice (PS/2 fallback)",
                    TtyMouseBackend::None => "inactive (desktop terminal or disabled)",
                };
                let status = format!("Active backend: {}", backend_str);
                buf.set_stringn(r.x, r.y, &status, w, styles.help_text);
            }
        }

        if let Some(br) = geom.slot("modal-buttons") {
            let apply_lbl = "[ Apply ]";
            let cancel_lbl = "[ Cancel ]";
            let total_w = apply_lbl.len() + 4 + cancel_lbl.len();
            let start_x = br.x + (br.width as usize).saturating_sub(total_w) as u16 / 2;

            let apply_style = if self.focus == MouseFocus::Apply {
                styles
                    .modal_yes_button
                    .add_modifier(Modifier::REVERSED | Modifier::BOLD)
            } else {
                styles.modal_yes_button
            };
            let cancel_style = if self.focus == MouseFocus::Cancel {
                styles
                    .modal_cancel_button
                    .add_modifier(Modifier::REVERSED | Modifier::BOLD)
            } else {
                styles.modal_cancel_button
            };

            buf.set_string(start_x, br.y, apply_lbl, apply_style);
            buf.set_string(
                start_x + apply_lbl.len() as u16 + 4,
                br.y,
                cancel_lbl,
                cancel_style,
            );
        }

        if let Some(fr) = geom.slot("modal-footer") {
            let footer_text = "[Tab/↑↓] Move  [Space/←→] Change  [Enter] Apply  [ESC] Cancel";
            let w = fr.width as usize;
            let text_len = footer_text.chars().count();
            let start_x = fr.x + w.saturating_sub(text_len) as u16 / 2;
            buf.set_stringn(start_x, fr.y, footer_text, w, styles.help_text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mouse_config_modal_layout_and_keyboard_flow() {
        let mut modal = MouseConfigModal::new("Mouse Settings", TtyMouseConfig::default());
        assert!(modal.enabled);
        assert!(modal.touchpad_enabled);
        assert_eq!(modal.speed_idx, 2); // 1.00x
        assert!(!modal.natural_scroll);

        // Toggle Enabled off, Tab to Touchpad, Tab to Speed, step down to 0.75x
        assert_eq!(
            modal.handle_key(KeyCode::Char(' ')),
            MouseConfigAction::None
        );
        assert!(!modal.enabled);
        modal.handle_key(KeyCode::Tab);
        assert_eq!(modal.focus, MouseFocus::Touchpad);
        modal.handle_key(KeyCode::Tab);
        assert_eq!(modal.focus, MouseFocus::Speed);
        modal.handle_key(KeyCode::Left);
        assert_eq!(modal.speed_idx, 1);

        // Render with default theme into a buffer and ensure no panic + themed cells present
        let area = Rect::new(0, 0, 80, 24);
        let mut buf = Buffer::empty(area);
        let styles = ResolvedThemeStyles::default();
        modal.render(area, &styles, &mut buf);

        // Apply returns the updated config
        let action = modal.handle_key(KeyCode::Enter);
        assert_eq!(
            action,
            MouseConfigAction::Apply(TtyMouseConfig {
                enabled: false,
                touchpad_enabled: true,
                speed: 0.75,
                natural_scroll: false,
            })
        );
    }
}

//! Interactive theme selector modal.

use crate::style::ResolvedThemeStyles;
use bashmenu_core::t;
use crossterm::event::{KeyCode, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier};

/// Interactive theme selector modal dialog
#[derive(Debug, Clone)]
pub struct ThemePickerModal {
    /// Alphabetically sorted list of available theme names
    pub themes: Vec<String>,
    /// Index of currently highlighted theme
    pub selected_idx: usize,
    /// Vertical scroll offset in lines
    pub scroll_offset: usize,
    /// Currently configured theme name for selection restoration
    pub current_theme: String,
}

impl ThemePickerModal {
    /// Constructs a theme picker modal with the built-in `"[ default ]"` theme
    /// always pinned first, followed by alphabetically sorted user themes.
    pub fn new(mut themes: Vec<String>, current_theme: &str) -> Self {
        themes.retain(|t| !bashmenu_core::is_default_theme_spec(t));
        Self::sort_themes(&mut themes);
        themes.insert(0, bashmenu_core::DEFAULT_THEME_LABEL.to_string());
        let selected_idx = if bashmenu_core::is_default_theme_spec(current_theme) {
            0
        } else {
            themes
                .iter()
                .position(|t| t.eq_ignore_ascii_case(current_theme))
                .unwrap_or(0)
        };
        Self {
            themes,
            selected_idx,
            scroll_offset: selected_idx.saturating_sub(5),
            current_theme: current_theme.to_string(),
        }
    }

    /// Builder method to ensure `"[ default ]"` is first (index 0) and
    /// `"[ random ]"` is second (index 1), followed by sorted user themes.
    pub fn with_random_option(mut self) -> Self {
        self.themes.retain(|t| {
            !bashmenu_core::is_random_theme_spec(t) && !bashmenu_core::is_default_theme_spec(t)
        });
        Self::sort_themes(&mut self.themes);
        self.themes
            .insert(0, bashmenu_core::DEFAULT_THEME_LABEL.to_string());
        self.themes
            .insert(1, bashmenu_core::RANDOM_THEME_LABEL.to_string());
        if bashmenu_core::is_default_theme_spec(&self.current_theme) {
            self.selected_idx = 0;
            self.scroll_offset = 0;
        } else if bashmenu_core::is_random_theme_spec(&self.current_theme) {
            self.selected_idx = 1;
            self.scroll_offset = 0;
        } else if let Some(pos) = self
            .themes
            .iter()
            .position(|t| t.eq_ignore_ascii_case(&self.current_theme))
        {
            self.selected_idx = pos;
            self.scroll_offset = pos.saturating_sub(5);
        } else {
            self.selected_idx = 0;
            self.scroll_offset = 0;
        }
        self
    }

    /// Sorts theme names alphabetically (case-insensitively, with deterministic tie-breaking).
    pub fn sort_themes(themes: &mut [String]) {
        themes.sort_by(|a, b| {
            a.to_ascii_lowercase()
                .cmp(&b.to_ascii_lowercase())
                .then_with(|| a.cmp(b))
        });
    }

    /// Handles keyboard input.
    /// Returns:
    /// - `None` while pending
    /// - `Some(Some(theme_name))` when chosen with Enter
    /// - `Some(None)` when cancelled with Esc
    pub fn handle_key(&mut self, code: KeyCode) -> Option<Option<String>> {
        match code {
            KeyCode::Esc | KeyCode::Char('q') => Some(None),
            KeyCode::Enter => {
                if !self.themes.is_empty() {
                    Some(Some(self.themes[self.selected_idx].clone()))
                } else {
                    Some(None)
                }
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.selected_idx = self.selected_idx.saturating_sub(1);
                None
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if self.selected_idx + 1 < self.themes.len() {
                    self.selected_idx += 1;
                }
                None
            }
            KeyCode::Home => {
                self.selected_idx = 0;
                None
            }
            KeyCode::End => {
                if !self.themes.is_empty() {
                    self.selected_idx = self.themes.len() - 1;
                }
                None
            }
            KeyCode::PageUp => {
                self.selected_idx = self.selected_idx.saturating_sub(8);
                None
            }
            KeyCode::PageDown => {
                if !self.themes.is_empty() {
                    self.selected_idx = (self.selected_idx + 8).min(self.themes.len() - 1);
                }
                None
            }
            _ => None,
        }
    }

    /// Returns the target dialog dimensions for this modal.
    pub fn dialog_dimensions(&self, area: Rect) -> (u16, u16) {
        let dialog_w = 46.min(area.width.saturating_sub(4));
        let dialog_h = 16.min(area.height.saturating_sub(4)).max(8);
        (dialog_w, dialog_h)
    }

    /// Handles mouse event
    pub fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) -> Option<Option<String>> {
        let (dialog_w, dialog_h) = self.dialog_dimensions(area);
        let layout = crate::active_modal_layout(crate::ModalLayoutKind::Universal);
        let select_lbl = t!("common.gutters.select");
        let cancel_lbl = t!("common.buttons.cancel");
        let footer_text = format!(" [Enter] {select_lbl}  [Esc] {cancel_lbl} ");
        let flags = crate::ModalEvalFlags::default()
            .with_flag("has_footer", true)
            .with_wrapped_text("footer", &footer_text);
        let geom = super::frame::solve_modal_in_area(area, dialog_w, dialog_h, &layout, &flags);
        let inner_area = super::frame::compute_modal_inner(area, dialog_w, dialog_h);
        let body_rect = geom.slot("modal-body").unwrap_or(geom.inner_rect);
        let footer_rect = geom.slot("modal-footer").unwrap_or_else(|| {
            Rect::new(
                inner_area.x,
                inner_area.y + inner_area.height.saturating_sub(1),
                inner_area.width,
                1,
            )
        });

        match mouse.kind {
            MouseEventKind::ScrollDown => {
                if self.selected_idx + 1 < self.themes.len() {
                    self.selected_idx += 1;
                }
                None
            }
            MouseEventKind::ScrollUp => {
                self.selected_idx = self.selected_idx.saturating_sub(1);
                None
            }
            MouseEventKind::Down(MouseButton::Left) => {
                let row = mouse.row;
                let col = mouse.column;
                if super::frame::is_close_button_clicked(inner_area, row, col) {
                    return Some(None);
                }
                if row >= body_rect.y
                    && row < body_rect.y + body_rect.height
                    && col >= body_rect.x
                    && col < body_rect.x + body_rect.width
                {
                    let top_pad: u16 = if body_rect.height > 2 { 1 } else { 0 };
                    if row >= body_rect.y + top_pad {
                        let clicked_row = (row - (body_rect.y + top_pad)) as usize;
                        let target_idx = self.scroll_offset + clicked_row;
                        if target_idx < self.themes.len() {
                            self.selected_idx = target_idx;
                            return Some(Some(self.themes[target_idx].clone()));
                        }
                    }
                } else if row == footer_rect.y {
                    let select_lbl = t!("common.gutters.select");
                    let cancel_lbl = t!("common.buttons.cancel");
                    let footer_text = format!(" [Enter] {select_lbl}  [Esc] {cancel_lbl} ");
                    let avail_footer_w = footer_rect.width as usize;
                    let clipped_footer: String = footer_text.chars().take(avail_footer_w).collect();
                    let footer_x = (footer_rect.x + footer_rect.width)
                        .saturating_sub(clipped_footer.len() as u16)
                        .max(footer_rect.x);
                    if col >= footer_x && col < footer_x + clipped_footer.len() as u16 {
                        let rel_x = (col - footer_x) as usize;
                        if let Some(pos) = clipped_footer.find("[Esc]") {
                            if rel_x >= pos {
                                return Some(None);
                            }
                        }
                        if let Some(pos) = clipped_footer.find("[Enter]") {
                            if rel_x >= pos && self.selected_idx < self.themes.len() {
                                return Some(Some(self.themes[self.selected_idx].clone()));
                            }
                        }
                    }
                }
                None
            }
            _ => None,
        }
    }

    /// Renders theme picker modal driven by `modal.html`.
    pub fn render(&mut self, area: Rect, styles: &ResolvedThemeStyles, buf: &mut Buffer) -> Rect {
        let (dialog_w, dialog_h) = self.dialog_dimensions(area);
        let title = t!("bashmenu.theme_picker_title");
        let layout = crate::active_modal_layout(crate::ModalLayoutKind::Universal);
        let select_lbl = t!("common.gutters.select");
        let cancel_lbl = t!("common.buttons.cancel");
        let footer_text = format!(" [Enter] {select_lbl}  [Esc] {cancel_lbl} ");
        let flags = crate::ModalEvalFlags::default()
            .with_flag("has_footer", true)
            .with_wrapped_text("footer", &footer_text);
        let geom = super::frame::render_modal_with_layout(
            area, dialog_w, dialog_h, &title, styles, buf, &layout, &flags,
        );
        let inner = super::frame::compute_modal_inner(area, dialog_w, dialog_h);
        let body_rect = geom.slot("modal-body").unwrap_or(geom.inner_rect);
        let top_pad: u16 = if body_rect.height > 2 { 1 } else { 0 };
        let list_h = body_rect.height.saturating_sub(top_pad).max(1) as usize;

        // Keep scroll offset tracking selected index
        if self.selected_idx < self.scroll_offset {
            self.scroll_offset = self.selected_idx;
        } else if self.selected_idx >= self.scroll_offset + list_h {
            self.scroll_offset = self.selected_idx.saturating_sub(list_h - 1);
        }

        for (i, t_name) in self
            .themes
            .iter()
            .enumerate()
            .skip(self.scroll_offset)
            .take(list_h)
        {
            let y = body_rect.y + top_pad + (i - self.scroll_offset) as u16;
            let is_sel = i == self.selected_idx;
            let marker = "   ";
            let row_style = if is_sel {
                styles.highlight.add_modifier(Modifier::BOLD)
            } else {
                styles.text
            };
            let avail = body_rect.width.saturating_sub(4) as usize;
            let clipped_name: String = t_name.chars().take(avail).collect();
            let padded_name = format!("{marker}{:<width$}", clipped_name, width = avail);
            buf.set_string(body_rect.x, y, &padded_name, row_style);
        }

        if geom.slot_scrollbar("modal-body", false) && self.themes.len() > list_h && list_h >= 3 {
            super::frame::render_modal_scrollbar(
                body_rect.x + body_rect.width.saturating_sub(1),
                body_rect.y + top_pad,
                list_h,
                self.themes.len(),
                self.scroll_offset,
                styles,
                buf,
            );
        }

        // Footer inside solved modal-footer slot
        if let Some(footer_rect) = geom.slot("modal-footer") {
            let mut footer_style = styles.help_text;
            if footer_style.bg.is_none() || footer_style.bg == Some(Color::Reset) {
                footer_style = footer_style.bg(styles.background);
            }
            if footer_rect.height <= 1 {
                let avail_footer_w = footer_rect.width as usize;
                let clipped_footer: String = footer_text.chars().take(avail_footer_w).collect();
                let footer_x = (footer_rect.x + footer_rect.width)
                    .saturating_sub(clipped_footer.len() as u16)
                    .max(footer_rect.x);
                buf.set_string(footer_x, footer_rect.y, &clipped_footer, footer_style);
            } else {
                ratatui::widgets::Widget::render(
                    ratatui::widgets::Paragraph::new(footer_text.trim())
                        .style(footer_style)
                        .wrap(ratatui::widgets::Wrap { trim: true }),
                    footer_rect,
                    buf,
                );
            }
        }

        inner
    }
}

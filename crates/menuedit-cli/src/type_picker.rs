//! Modal selector for changing menu item types.

use bashmenu_core::t;
use bashmenu_tui::{get_marquee_slice, MarqueeTracker, ResolvedThemeStyles};
use crossterm::event::{KeyCode, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Available menu item types presented in the type selection modal `(type_name, description)`,
/// sorted alpha-numerically (with `{divider}` at the end).
pub const ITEM_TYPES: &[(&str, &str)] = &[
    ("back", "Back Button (returns to parent menu)"),
    (
        "builtin",
        "Built-in Action (help, env, editors, pickers, etc.)",
    ),
    ("command", "Shell Command (executes shell command)"),
    ("config", "Config Setting (edits bashmenu.yml value)"),
    ("confirm", "Confirm Dialog (Yes/No/Cancel dialog)"),
    ("editor", "File Editor (opens file in built-in editor)"),
    ("exit", "Exit Button (terminates application)"),
    (
        "imarkdown",
        "Interactive Markdown/HTML (forms, buttons, scripts)",
    ),
    ("info", "Info Modal (Markdown / text popup dialog)"),
    ("inject_block", "Inject Block (dynamic code block template)"),
    ("menu", "Linked Menu File (external .mnu submenu)"),
    ("message", "Message Popup (alert / info text dialog)"),
    ("notebook", "Notebook Menu (notes collection file)"),
    ("radio", "Radio Setting (select option from radio modal)"),
    ("script", "Script File (runs script from app folder)"),
    ("submenu", "Submenu Folder (nested options list)"),
    ("toggle", "Settings Toggle (True/False/Cancel toggle modal)"),
    ("{divider}", "Visual Divider Line (aesthetic separator)"),
];

/// Modal dialog for picking an item type
#[derive(Debug, Clone)]
pub struct ItemTypePickerModal {
    /// Currently highlighted item index in `ITEM_TYPES`
    pub selected_idx: usize,
    /// Vertical scroll offset for long item type lists
    pub scroll_offset: usize,
    /// Horizontal marquee tracker for overflowing selected row text
    pub marquee: MarqueeTracker,
}

impl ItemTypePickerModal {
    /// Constructs a new type picker modal pre-selecting the current type.
    pub fn new(current_type: &str) -> Self {
        let selected_idx = ITEM_TYPES
            .iter()
            .position(|(t, _)| {
                *t == current_type || (*t == "{divider}" && current_type == "divider")
            })
            .unwrap_or(0);
        let scroll_offset = if selected_idx >= 12 {
            selected_idx.saturating_sub(6)
        } else {
            0
        };
        Self {
            selected_idx,
            scroll_offset,
            marquee: MarqueeTracker::default(),
        }
    }

    /// Advances the horizontal marquee ticker for overflowing selected item text.
    pub fn tick_marquee(&mut self) -> bool {
        self.marquee.tick()
    }

    /// Handles keyboard event. Returns `Some(Some(type))` on choice, `Some(None)` on cancel, `None` to continue.
    pub fn handle_key(&mut self, code: KeyCode) -> Option<Option<String>> {
        let prev_idx = self.selected_idx;
        let result = match code {
            KeyCode::Enter => {
                let chosen = ITEM_TYPES[self.selected_idx].0.to_string();
                Some(Some(chosen))
            }
            KeyCode::Esc | KeyCode::Char('q') => Some(None),
            KeyCode::Up | KeyCode::Char('k') => {
                if self.selected_idx > 0 {
                    self.selected_idx -= 1;
                }
                if self.selected_idx < self.scroll_offset {
                    self.scroll_offset = self.selected_idx;
                }
                None
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if self.selected_idx + 1 < ITEM_TYPES.len() {
                    self.selected_idx += 1;
                }
                None
            }
            KeyCode::Home => {
                self.selected_idx = 0;
                self.scroll_offset = 0;
                None
            }
            KeyCode::End => {
                self.selected_idx = ITEM_TYPES.len().saturating_sub(1);
                None
            }
            KeyCode::PageUp => {
                self.selected_idx = self.selected_idx.saturating_sub(5);
                if self.selected_idx < self.scroll_offset {
                    self.scroll_offset = self.selected_idx;
                }
                None
            }
            KeyCode::PageDown => {
                self.selected_idx = (self.selected_idx + 5).min(ITEM_TYPES.len().saturating_sub(1));
                None
            }
            _ => None,
        };
        if self.selected_idx != prev_idx {
            self.marquee.reset();
        }
        result
    }

    /// Handles mouse event
    pub fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) -> Option<Option<String>> {
        let dialog_w = 64.min(area.width.saturating_sub(4));
        let dialog_h = (ITEM_TYPES.len() as u16 + 4).min(area.height.saturating_sub(2));
        let footer_text = format!(
            " [Enter] {}  [Esc] {} ",
            t!("common.gutters.select"),
            t!("common.buttons.cancel")
        );
        let layout = bashmenu_tui::active_modal_layout(bashmenu_tui::ModalLayoutKind::Universal);
        let flags = bashmenu_tui::ModalEvalFlags::default()
            .with_flag("has_footer", true)
            .with_wrapped_text("footer", &footer_text);
        let geom = bashmenu_tui::solve_modal_in_area(area, dialog_w, dialog_h, &layout, &flags);
        let inner = geom.inner_rect;
        let body_rect = geom.slot("modal-body").unwrap_or_else(|| {
            Rect::new(
                inner.x,
                inner.y + 1,
                inner.width,
                inner.height.saturating_sub(3),
            )
        });
        let content_h = body_rect.height as usize;

        match mouse.kind {
            MouseEventKind::ScrollDown => {
                if self.selected_idx + 1 < ITEM_TYPES.len() {
                    self.selected_idx += 1;
                    self.marquee.reset();
                }
                let max_scroll = ITEM_TYPES.len().saturating_sub(content_h.max(1));
                self.scroll_offset = self.scroll_offset.saturating_add(1).min(max_scroll);
                None
            }
            MouseEventKind::ScrollUp => {
                if self.selected_idx > 0 {
                    self.selected_idx -= 1;
                    self.marquee.reset();
                }
                self.scroll_offset = self.scroll_offset.saturating_sub(1);
                None
            }
            MouseEventKind::Down(MouseButton::Left) => {
                if bashmenu_tui::is_window_close_button_clicked(
                    geom.window_rect,
                    mouse.row,
                    mouse.column,
                ) {
                    return Some(None);
                }
                if mouse.row >= body_rect.y
                    && mouse.row < body_rect.y + body_rect.height
                    && mouse.column >= body_rect.x
                    && mouse.column < body_rect.x + body_rect.width
                {
                    let clicked_row = (mouse.row - body_rect.y) as usize;
                    let target_idx = self.scroll_offset + clicked_row;
                    if target_idx < ITEM_TYPES.len() {
                        self.selected_idx = target_idx;
                        return Some(Some(ITEM_TYPES[target_idx].0.to_string()));
                    }
                }
                let footer_rect = geom.slot("modal-footer").unwrap_or_else(|| {
                    Rect::new(
                        inner.x,
                        inner.y + inner.height.saturating_sub(1),
                        inner.width,
                        1,
                    )
                });
                if mouse.row >= footer_rect.y
                    && mouse.row < footer_rect.y + footer_rect.height
                    && mouse.column >= footer_rect.x
                    && mouse.column < footer_rect.x + footer_rect.width
                {
                    let (line_text, line_start_x) = if footer_rect.height <= 1 {
                        let avail_footer_w = footer_rect.width as usize;
                        let clipped_footer: String =
                            footer_text.chars().take(avail_footer_w).collect();
                        let footer_x = (footer_rect.x + footer_rect.width)
                            .saturating_sub(UnicodeWidthStr::width(clipped_footer.as_str()) as u16)
                            .max(footer_rect.x);
                        (clipped_footer, footer_x)
                    } else {
                        let wrapped = bashmenu_tui::wrap_prompt_text(
                            footer_text.trim(),
                            footer_rect.width as usize,
                        );
                        let row_idx = (mouse.row - footer_rect.y) as usize;
                        let line = wrapped.get(row_idx).cloned().unwrap_or_default();
                        (line, footer_rect.x)
                    };
                    let line_w = UnicodeWidthStr::width(line_text.as_str()) as u16;
                    if mouse.column >= line_start_x && mouse.column < line_start_x + line_w {
                        let rel_x = (mouse.column - line_start_x) as usize;
                        if let Some(pos) = line_text.find("[Esc]") {
                            let esc_col = UnicodeWidthStr::width(&line_text[..pos]);
                            if rel_x >= esc_col {
                                return Some(None);
                            }
                        }
                        if let Some(pos) = line_text.find("[Enter]") {
                            let enter_col = UnicodeWidthStr::width(&line_text[..pos]);
                            if rel_x >= enter_col && self.selected_idx < ITEM_TYPES.len() {
                                return Some(Some(ITEM_TYPES[self.selected_idx].0.to_string()));
                            }
                        }
                    }
                }
                None
            }
            _ => None,
        }
    }

    /// Renders the type picker modal
    pub fn render(&mut self, area: Rect, styles: &ResolvedThemeStyles, buf: &mut Buffer) -> Rect {
        let dialog_w = 64.min(area.width.saturating_sub(4));
        let dialog_h = (ITEM_TYPES.len() as u16 + 4).min(area.height.saturating_sub(2));

        let footer_text = format!(
            " [Enter] {}  [Esc] {} ",
            t!("common.gutters.select"),
            t!("common.buttons.cancel")
        );
        let title = format!(" {} ", t!("menuedit.type_picker_title"));
        let layout = bashmenu_tui::active_modal_layout(bashmenu_tui::ModalLayoutKind::Universal);
        let flags = bashmenu_tui::ModalEvalFlags::default()
            .with_flag("has_footer", true)
            .with_wrapped_text("footer", &footer_text);
        let geom = bashmenu_tui::render_modal_with_layout(
            area, dialog_w, dialog_h, &title, styles, buf, &layout, &flags,
        );
        let inner = geom.inner_rect;
        let body_rect = geom.slot("modal-body").unwrap_or_else(|| {
            Rect::new(
                inner.x,
                inner.y + 1,
                inner.width,
                inner.height.saturating_sub(3),
            )
        });

        let content_h = body_rect.height as usize;

        // Ensure scroll_offset keeps selected_idx visible
        if self.selected_idx < self.scroll_offset {
            self.scroll_offset = self.selected_idx;
        } else if self.selected_idx >= self.scroll_offset + content_h && content_h > 0 {
            self.scroll_offset = self.selected_idx.saturating_sub(content_h - 1);
        }
        if self.scroll_offset + content_h > ITEM_TYPES.len() {
            self.scroll_offset = ITEM_TYPES.len().saturating_sub(content_h);
        }

        let needs_scrollbar = geom.slot_scrollbar("modal-body", true)
            && ITEM_TYPES.len() > content_h
            && content_h >= 3;
        let avail_row_w = if needs_scrollbar {
            body_rect.width.saturating_sub(3) as usize
        } else {
            body_rect.width.saturating_sub(2) as usize
        };

        for (i, (type_id, desc)) in ITEM_TYPES
            .iter()
            .skip(self.scroll_offset)
            .take(content_h)
            .enumerate()
        {
            let y = body_rect.y + i as u16;
            if y >= body_rect.y + body_rect.height {
                break;
            }
            let is_sel = (self.scroll_offset + i) == self.selected_idx;

            let row_style = if is_sel {
                styles.highlight.add_modifier(Modifier::BOLD)
            } else {
                styles.text
            };

            let line_str = format!(" {:<14} - {} ", type_id, desc);
            let display_str = if UnicodeWidthStr::width(line_str.as_str()) > avail_row_w {
                if is_sel {
                    get_marquee_slice(
                        &line_str,
                        avail_row_w,
                        self.marquee.offset,
                        &styles.marquee_char,
                        styles.marquee_gap,
                    )
                } else {
                    truncate_with_ellipsis(&line_str, avail_row_w)
                }
            } else {
                line_str
            };
            buf.set_string(body_rect.x + 1, y, &display_str, row_style);
        }

        if needs_scrollbar {
            bashmenu_tui::render_modal_scrollbar(
                body_rect.x + body_rect.width.saturating_sub(1),
                body_rect.y,
                content_h,
                ITEM_TYPES.len(),
                self.scroll_offset,
                styles,
                buf,
            );
        }

        // Footer inside solved modal-footer slot
        if let Some(footer_rect) = geom.slot("modal-footer") {
            if footer_rect.height <= 1 {
                let avail_footer_w = footer_rect.width as usize;
                let clipped_footer: String = footer_text.chars().take(avail_footer_w).collect();
                let footer_x = (footer_rect.x + footer_rect.width)
                    .saturating_sub(clipped_footer.len() as u16)
                    .max(footer_rect.x);
                buf.set_string(footer_x, footer_rect.y, &clipped_footer, styles.help_text);
            } else {
                ratatui::widgets::Widget::render(
                    ratatui::widgets::Paragraph::new(footer_text.trim())
                        .style(styles.help_text)
                        .wrap(ratatui::widgets::Wrap { trim: true }),
                    footer_rect,
                    buf,
                );
            }
        }

        inner
    }
}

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

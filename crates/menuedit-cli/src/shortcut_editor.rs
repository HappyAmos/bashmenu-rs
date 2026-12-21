//! Interactive split-screen editor for `shortcuts.yml` (`shortcutedit` / `menuedit --shortcuts`).

use anyhow::Result;
use bashmenu_core::{
    interpolate_placeholders, load_config, load_shortcuts, load_themes, normalize_key_spec,
    render_placeholder_help_text, resolve_app_path, save_shortcuts, t, validate_key_spec,
    BashMenuConfig, ExecutionMode, MacroContext, MenuItemType, ShortcutEntry, ShortcutsConfig,
    ToastNotification,
};
use bashmenu_tui::{
    compute_modal_inner, has_hidden_gutter_text, is_close_button_clicked, key_event_to_token,
    visible_text_len, wrap_prompt_text, wrap_spread_help_gutter_layout, ConfirmChoice,
    ConfirmModal, FilePickerModal, HelpGutterHover, HelpModal, ResolvedThemeStyles, TerminalGuard,
    TextInput, ThemeActivity, ToastRack,
};
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Core state for the `shortcutedit` TUI, testable headlessly.
#[derive(Debug, Clone)]
pub struct ShortcutEditorState {
    /// Active keyboard shortcuts configuration being edited
    pub config: ShortcutsConfig,
    /// Currently highlighted shortcut index in the left list
    pub selected_idx: usize,
    /// Vertical scroll offset in lines for list viewport
    pub scroll_offset: usize,
    /// Dirty flag indicating unsaved modifications
    pub dirty: bool,
    /// Stationary mouse hover tracker for help gutter expansion
    pub gutter_hover: HelpGutterHover,
    /// Active compiled HTML layout template for `shortcutedit`
    pub layout: bashmenu_tui::LayoutTemplate,
    /// Last solved screen-space rectangle of the clickable shortcuts list rows
    pub last_list_rect: Rect,
}

impl ShortcutEditorState {
    /// Initializes state with the provided shortcuts configuration.
    pub fn new(config: ShortcutsConfig) -> Self {
        let cfg_path = bashmenu_core::resolve_app_path("bashmenu.yml");
        let delay_secs = bashmenu_core::load_config(&cfg_path)
            .ok()
            .map(|c| c.help_gutter_delay())
            .unwrap_or(4.0);
        let gutter_hover =
            HelpGutterHover::with_duration(std::time::Duration::from_secs_f64(delay_secs.max(0.0)));
        Self {
            config,
            selected_idx: 0,
            scroll_offset: 0,
            dirty: false,
            gutter_hover,
            layout: bashmenu_tui::load_default_shortcutedit_layout(),
            last_list_rect: Rect::default(),
        }
    }

    /// Moves selection up by one item in the list.
    pub fn move_up(&mut self) {
        if self.selected_idx > 0 {
            self.selected_idx -= 1;
        }
    }

    /// Moves selection down by one item in the list.
    pub fn move_down(&mut self) {
        if self.selected_idx + 1 < self.config.shortcuts.len() {
            self.selected_idx += 1;
        }
    }

    /// Moves the selected shortcut up in ordering by swapping with preceding entry.
    pub fn move_item_up(&mut self) -> bool {
        if self.selected_idx > 0 && self.selected_idx < self.config.shortcuts.len() {
            self.config
                .shortcuts
                .swap(self.selected_idx, self.selected_idx - 1);
            self.selected_idx -= 1;
            self.dirty = true;
            return true;
        }
        false
    }

    /// Moves the selected shortcut down in ordering by swapping with following entry.
    pub fn move_item_down(&mut self) -> bool {
        if self.selected_idx + 1 < self.config.shortcuts.len() {
            self.config
                .shortcuts
                .swap(self.selected_idx, self.selected_idx + 1);
            self.selected_idx += 1;
            self.dirty = true;
            return true;
        }
        false
    }

    /// Toggles the enabled/disabled state of the selected shortcut.
    pub fn toggle_selected(&mut self) -> Option<bool> {
        if let Some(entry) = self.config.shortcuts.get_mut(self.selected_idx) {
            entry.enabled = !entry.enabled;
            self.dirty = true;
            return Some(entry.enabled);
        }
        None
    }

    /// Adds a new shortcut entry immediately after the currently selected item.
    pub fn add_shortcut(&mut self, entry: ShortcutEntry) {
        if self.config.shortcuts.is_empty() {
            self.config.shortcuts.push(entry);
            self.selected_idx = 0;
        } else {
            let insert_at = (self.selected_idx + 1).min(self.config.shortcuts.len());
            self.config.shortcuts.insert(insert_at, entry);
            self.selected_idx = insert_at;
        }
        self.dirty = true;
    }

    /// Deletes the currently selected shortcut, returning it if removed.
    pub fn delete_selected(&mut self) -> Option<ShortcutEntry> {
        if self.selected_idx < self.config.shortcuts.len() {
            let removed = self.config.shortcuts.remove(self.selected_idx);
            if self.selected_idx >= self.config.shortcuts.len() && !self.config.shortcuts.is_empty()
            {
                self.selected_idx = self.config.shortcuts.len() - 1;
            }
            self.dirty = true;
            return Some(removed);
        }
        None
    }

    /// Returns a reference to the currently selected shortcut entry if valid.
    pub fn selected_entry(&self) -> Option<&ShortcutEntry> {
        self.config.shortcuts.get(self.selected_idx)
    }

    /// Returns a mutable reference to the currently selected shortcut entry if valid.
    pub fn selected_entry_mut(&mut self) -> Option<&mut ShortcutEntry> {
        self.config.shortcuts.get_mut(self.selected_idx)
    }
}

/// Formats the right-hand Property Inspector lines for the currently selected shortcut.
pub fn format_shortcut_inspector(
    state: &ShortcutEditorState,
    app_cfg: &BashMenuConfig,
    avail_w: usize,
) -> Vec<String> {
    let mut lines = Vec::new();
    let rule = "─".repeat(avail_w.clamp(10, 60));

    lines.push("Global Leader Configuration".to_string());
    lines.push(rule.clone());
    lines.push(format!("  Leader Key      : {}", state.config.leader_key));
    lines.push(format!(
        "  Chord Timeout   : {} ms",
        state.config.leader_timeout_ms
    ));
    lines.push(format!(
        "  Popup Hint      : {}",
        if state.config.show_leader_hint {
            "Enabled (which-key overlay)"
        } else {
            "Disabled"
        }
    ));
    lines.push(String::new());

    let Some(entry) = state.selected_entry() else {
        lines.push("No shortcut selected. Press [a] to add a shortcut.".to_string());
        return lines;
    };

    lines.push("Selected Shortcut Properties".to_string());
    lines.push(rule.clone());
    lines.push(format!(
        "  Description     : {}",
        entry.resolved_description()
    ));
    lines.push(format!("  Key / Chord     : {}", entry.normalized_key()));
    lines.push(format!(
        "  Show in Gutter  : {}",
        if entry.show_in_gutter { "Yes" } else { "No" }
    ));
    lines.push(format!(
        "  Trigger Kind    : {}",
        if entry.leader_chord_key().is_some() {
            "Leader Chord (<leader> + key)"
        } else {
            "Direct Single-Stroke Combo"
        }
    ));
    lines.push(format!(
        "  Status          : {}",
        if entry.enabled { "Enabled" } else { "Disabled" }
    ));

    let type_str = match &entry.r#type {
        MenuItemType::Command => "command",
        MenuItemType::Script => "script",
        MenuItemType::Editor => "editor",
        MenuItemType::Confirm => "confirm",
        MenuItemType::Notebook => "notebook",
        MenuItemType::Menu => "menu",
        MenuItemType::ThemeSelector => "theme_selector",
        MenuItemType::LayoutPicker => "layout_picker",
        MenuItemType::Other(s) => s.as_str(),
        _ => "command",
    };
    lines.push(format!(
        "  Item Type       : {} {}",
        type_str,
        entry.mode_badge()
    ));

    let raw_target = entry.target_summary();
    lines.push(format!("  Target (Raw)    : {}", raw_target));

    let ctx = MacroContext::new(app_cfg).with_allow_command_macros(false);
    let expanded = interpolate_placeholders(raw_target, &ctx);
    if expanded != raw_target {
        lines.push(format!("  Target (Expand) : {}", expanded));
    }

    if matches!(entry.r#type, MenuItemType::Command | MenuItemType::Script) {
        let mode = entry.effective_execution_mode();
        let mode_label = match mode {
            ExecutionMode::Console => "Console (Full Terminal)",
            ExecutionMode::KittyConsole => "bm-kitty Console (Kitty Graphics / FB0)",
            ExecutionMode::Streaming => "Streaming (Floating Output Modal)",
            ExecutionMode::Interactive => "Interactive (Floating Stdin/Stdout Modal)",
        };
        lines.push(format!("  Execution Mode  : {}", mode_label));
        if matches!(mode, ExecutionMode::Streaming | ExecutionMode::Interactive) {
            lines.push(format!(
                "  Window Size %   : {}%",
                entry.window_percent.unwrap_or(65)
            ));
        } else {
            lines.push(format!(
                "  Quiet Mode      : {}",
                entry.quiet.unwrap_or(false)
            ));
            lines.push(format!(
                "  Alt Buffer      : {}",
                entry.alt_buffer.unwrap_or(true)
            ));
        }
    } else if entry.r#type == MenuItemType::Editor {
        lines.push(format!(
            "  Tabstop         : {}",
            entry.tabstop.unwrap_or(4)
        ));
    } else if matches!(entry.r#type, MenuItemType::Other(ref s) if s == "toast") {
        lines.push(format!(
            "  Toast Title     : {}",
            entry.title.as_deref().unwrap_or("(default)")
        ));
        lines.push(format!(
            "  Toast Timeout   : {:.1}s",
            entry.timeout.unwrap_or(2.0)
        ));
    }

    lines
}

/// Interactive modal for recording a direct key combo or `<leader> <key>` chord.
pub struct KeyCaptureModal {
    /// Configured leader prefix key (e.g. "Space" or "Ctrl+Space")
    pub leader_key: String,
    /// Currently captured key combination string
    pub captured_key: String,
    /// Flag indicating whether the dialog is waiting for following chord key
    pub waiting_for_chord: bool,
    /// Error message string displayed on validation failure
    pub error_msg: Option<String>,
    /// Whether modal is configuring the leader key itself
    pub is_leader_def: bool,
}

impl KeyCaptureModal {
    /// Constructs a key capture modal initialized with current key and leader definition flag.
    pub fn new(current_key: &str, leader_key: &str, is_leader_def: bool) -> Self {
        Self {
            leader_key: normalize_key_spec(leader_key),
            captured_key: normalize_key_spec(current_key),
            waiting_for_chord: false,
            error_msg: None,
            is_leader_def,
        }
    }

    /// Returns `Some(Some(new_key))` on confirm, `Some(None)` on cancel, or `None` to keep capturing.
    pub fn handle_key(&mut self, key: KeyEvent) -> Option<Option<String>> {
        if !self.waiting_for_chord {
            if key.code == KeyCode::Esc {
                return Some(None);
            }
            if key.code == KeyCode::Enter {
                match validate_key_spec(&self.captured_key, self.is_leader_def) {
                    Ok(valid) => return Some(Some(valid)),
                    Err(err) => {
                        self.error_msg = Some(err);
                        return None;
                    }
                }
            }
        }

        let token = key_event_to_token(key)?;

        if self.waiting_for_chord {
            self.waiting_for_chord = false;
            if token.eq_ignore_ascii_case("esc") {
                self.error_msg = Some("Leader chord capture cancelled.".to_string());
                return None;
            }
            let candidate = format!("<leader> {}", token);
            match validate_key_spec(&candidate, false) {
                Ok(valid) => {
                    self.captured_key = valid;
                    self.error_msg = None;
                }
                Err(err) => {
                    self.error_msg = Some(err);
                }
            }
            return None;
        }

        // If capturing a shortcut (not the leader key itself) and user presses the leader key,
        // enter chord-waiting state!
        if !self.is_leader_def && token.eq_ignore_ascii_case(&self.leader_key) {
            self.waiting_for_chord = true;
            self.error_msg = None;
            return None;
        }

        match validate_key_spec(&token, self.is_leader_def) {
            Ok(valid) => {
                self.captured_key = valid;
                self.error_msg = None;
            }
            Err(err) => {
                // If user pressed a plain character while capturing a shortcut, offer helpful hint
                self.error_msg = Some(err);
            }
        }
        None
    }

    /// Handles mouse interaction for key capture modal.
    pub fn handle_mouse(
        &mut self,
        mouse: crossterm::event::MouseEvent,
        area: Rect,
    ) -> Option<Option<String>> {
        if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
            let box_w = area.width.saturating_sub(8).clamp(46, 68);
            let box_h = 13;
            let footer = "[ENTER] Accept Binding    [ESC] Cancel";
            let layout =
                bashmenu_tui::active_modal_layout(bashmenu_tui::ModalLayoutKind::Universal);
            let flags = bashmenu_tui::ModalEvalFlags::default()
                .with_flag("has_footer", true)
                .with_wrapped_text("footer", footer);
            let geom = bashmenu_tui::solve_modal_in_area(area, box_w, box_h, &layout, &flags);
            if bashmenu_tui::is_window_close_button_clicked(
                geom.window_rect,
                mouse.row,
                mouse.column,
            ) {
                return Some(None);
            }
            let inner = geom.inner_rect;
            let foot_rect = geom.slot("modal-footer").unwrap_or_else(|| {
                Rect::new(
                    inner.x,
                    inner.y + inner.height.saturating_sub(1),
                    inner.width,
                    1,
                )
            });
            if mouse.row >= foot_rect.y
                && mouse.row < foot_rect.y + foot_rect.height
                && mouse.column >= foot_rect.x
                && mouse.column < foot_rect.x + foot_rect.width
            {
                let avail_w = foot_rect.width.saturating_sub(2) as usize;
                let fw = footer.len();
                let footer_text: String = if fw <= avail_w {
                    footer.to_string()
                } else {
                    let short_footer = "[ENTER] Accept  [ESC] Cancel";
                    short_footer.chars().take(avail_w).collect()
                };
                let fx = foot_rect.x + foot_rect.width.saturating_sub(footer_text.len() as u16) / 2;
                let mid = foot_rect.x + foot_rect.width / 2;
                if mouse.column >= mid {
                    return Some(None);
                } else if mouse.column >= fx.min(foot_rect.x + 2) {
                    match validate_key_spec(&self.captured_key, self.is_leader_def) {
                        Ok(valid) => return Some(Some(valid)),
                        Err(err) => {
                            self.error_msg = Some(err);
                            return None;
                        }
                    }
                }
            }
        }
        None
    }

    /// Renders the shortcut editor modal frame and input fields into `buf`.
    pub fn render(&self, area: Rect, styles: &ResolvedThemeStyles, buf: &mut Buffer) {
        let box_w = area.width.saturating_sub(8).clamp(46, 68);
        let box_h = 13;
        let title = if self.is_leader_def {
            "Capture Leader Key"
        } else {
            "Capture Shortcut Key / Chord"
        };
        let footer = "[ENTER] Accept Binding    [ESC] Cancel";
        let layout = bashmenu_tui::active_modal_layout(bashmenu_tui::ModalLayoutKind::Universal);
        let flags = bashmenu_tui::ModalEvalFlags::default()
            .with_flag("has_footer", true)
            .with_wrapped_text("footer", footer);
        let geom = bashmenu_tui::render_modal_with_layout(
            area, box_w, box_h, title, styles, buf, &layout, &flags,
        );
        let inner = geom.inner_rect;
        if inner.width < 10 || inner.height < 6 {
            return;
        }

        let base_bg = styles.background;
        let text_style = styles.text.bg(base_bg);
        let bold_style = styles.shortcut_key.bg(base_bg).add_modifier(Modifier::BOLD);
        let hint_style = styles.help_text.bg(base_bg);
        let err_style = Style::default()
            .fg(styles.toast_error)
            .bg(base_bg)
            .add_modifier(Modifier::BOLD);

        let avail_w = inner.width.saturating_sub(2) as usize;

        let prompt = if self.is_leader_def {
            "Press desired Leader Key combo (e.g. Ctrl+Space, Ctrl+B, Alt+Space):".to_string()
        } else {
            format!(
                "Press a direct key (F10, Alt+K, Ctrl+G) OR press Leader ({}) then a key:",
                self.leader_key
            )
        };
        let wrapped_prompt = wrap_prompt_text(&prompt, avail_w);
        let mut cur_y = inner.y;
        for line in wrapped_prompt.iter().take(2) {
            let clipped: String = line.chars().take(avail_w).collect();
            buf.set_string(inner.x + 1, cur_y, &clipped, text_style);
            cur_y += 1;
        }

        cur_y = cur_y.max(inner.y + 2);

        let status_line = if self.waiting_for_chord {
            format!(
                "Leader ({}) pressed! Waiting for follow-up key...",
                self.leader_key
            )
        } else {
            format!("Captured Binding :  [ {} ]", self.captured_key)
        };
        let clipped_status: String = status_line.chars().take(avail_w).collect();
        buf.set_string(inner.x + 1, cur_y, &clipped_status, bold_style);
        cur_y += 2;

        if let Some(ref err) = self.error_msg {
            let wrapped_err = wrap_prompt_text(err, avail_w);
            for line in wrapped_err.iter().take(2) {
                if cur_y < inner.y + inner.height.saturating_sub(1) {
                    let clipped: String = line.chars().take(avail_w).collect();
                    buf.set_string(inner.x + 1, cur_y, &clipped, err_style);
                    cur_y += 1;
                }
            }
        } else {
            let hint = "Valid binding ready. Press [ENTER] to accept.";
            let clipped_hint: String = hint.chars().take(avail_w).collect();
            buf.set_string(inner.x + 1, cur_y, &clipped_hint, hint_style);
        }

        if let Some(footer_rect) = geom.slot("modal-footer") {
            if footer_rect.height <= 1 {
                let f_avail_w = footer_rect.width as usize;
                let footer_text: String = if footer.len() <= f_avail_w {
                    footer.to_string()
                } else {
                    let short_footer = "[ENTER] Accept  [ESC] Cancel";
                    short_footer.chars().take(f_avail_w).collect()
                };
                let fx =
                    footer_rect.x + footer_rect.width.saturating_sub(footer_text.len() as u16) / 2;
                buf.set_string(fx, footer_rect.y, &footer_text, hint_style);
            } else {
                ratatui::widgets::Widget::render(
                    ratatui::widgets::Paragraph::new(footer)
                        .style(hint_style)
                        .wrap(ratatui::widgets::Wrap { trim: true }),
                    footer_rect,
                    buf,
                );
            }
        }
    }
}

/// Modal for editing global leader key settings (`leader_key`, `leader_timeout_ms`, `show_leader_hint`).
pub struct LeaderSettingsModal {
    /// Single-line text input for the leader key sequence (e.g. `Ctrl+Space`)
    pub key_input: TextInput,
    /// Single-line text input for the leader chord timeout in milliseconds
    pub timeout_input: TextInput,
    /// Whether to display the compact which-key popup overlay during chord pending mode
    pub show_hint: bool,
    /// Active focused field index (0 = key, 1 = capture btn, 2 = timeout, 3 = show_hint, 4 = Save, 5 = Cancel)
    pub focus_idx: usize,
    /// Validation error message, if any
    pub error_msg: Option<String>,
}

/// Action triggered from mouse interactions in the leader settings modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeaderSettingsAction {
    /// No change / state updated.
    None,
    /// User confirmed settings via button or footer.
    Save,
    /// User dismissed or cancelled settings dialog.
    Cancel,
    /// User clicked capture key button.
    CaptureKey,
}

impl LeaderSettingsModal {
    /// Constructs a new leader settings modal initialized with current `ShortcutsConfig`.
    pub fn new(cfg: &ShortcutsConfig) -> Self {
        Self {
            key_input: TextInput::new(&cfg.leader_key),
            timeout_input: TextInput::new(&cfg.leader_timeout_ms.to_string()),
            show_hint: cfg.show_leader_hint,
            focus_idx: 0,
            error_msg: None,
        }
    }

    /// Handles mouse interaction for leader settings modal.
    pub fn handle_mouse(
        &mut self,
        mouse: crossterm::event::MouseEvent,
        area: Rect,
    ) -> LeaderSettingsAction {
        if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
            let box_w = area.width.saturating_sub(8).clamp(48, 68);
            let box_h = 16;
            let layout = bashmenu_tui::active_modal_layout(bashmenu_tui::ModalLayoutKind::Leaders);
            let flags = bashmenu_tui::ModalEvalFlags::default();
            let geom = bashmenu_tui::solve_modal_in_area(area, box_w, box_h, &layout, &flags);
            let inner = geom.inner_rect;
            let frame_inner = compute_modal_inner(area, box_w, box_h);
            if is_close_button_clicked(frame_inner, mouse.row, mouse.column) {
                return LeaderSettingsAction::Cancel;
            }

            let key_y = geom.slot("leader-key").map(|r| r.y).unwrap_or(inner.y);
            let cap_y = key_y.saturating_add(1);
            let timeout_y = geom
                .slot("leader-timeout")
                .map(|r| r.y)
                .unwrap_or(inner.y + 3);
            let toggle_y = geom
                .slot("leader-popup-toggle")
                .map(|r| r.y)
                .unwrap_or(inner.y + 5);
            let field_w = inner.width.saturating_sub(22).max(12);

            // Leader Key input
            if mouse.row == key_y
                && mouse.column >= inner.x + 19
                && mouse.column < inner.x + 19 + field_w
            {
                self.focus_idx = 0;
                let rel_col = (mouse.column - (inner.x + 19)) as usize;
                let is_shift = mouse
                    .modifiers
                    .contains(crossterm::event::KeyModifiers::SHIFT);
                let scroll = self.key_input.scroll_for_width(field_w as usize);
                self.key_input
                    .handle_mouse_click(scroll + rel_col.min(field_w as usize), is_shift);
                self.key_input.ensure_cursor_visible(field_w as usize);
                return LeaderSettingsAction::None;
            }

            // Capture Key Button
            let cap_lbl = "[ Capture Key (Ctrl+K) ]";
            if mouse.row == cap_y
                && mouse.column >= inner.x + 19
                && mouse.column < inner.x + 19 + cap_lbl.len() as u16
            {
                self.focus_idx = 1;
                return LeaderSettingsAction::CaptureKey;
            }

            // Timeout input
            if mouse.row == timeout_y
                && mouse.column >= inner.x + 19
                && mouse.column < inner.x + 19 + field_w
            {
                self.focus_idx = 2;
                let rel_col = (mouse.column - (inner.x + 19)) as usize;
                let is_shift = mouse
                    .modifiers
                    .contains(crossterm::event::KeyModifiers::SHIFT);
                let scroll = self.timeout_input.scroll_for_width(field_w as usize);
                self.timeout_input
                    .handle_mouse_click(scroll + rel_col.min(field_w as usize), is_shift);
                self.timeout_input.ensure_cursor_visible(field_w as usize);
                return LeaderSettingsAction::None;
            }

            // Show hint checkbox
            if mouse.row == toggle_y
                && mouse.column >= inner.x
                && mouse.column < inner.x + inner.width
            {
                self.focus_idx = 3;
                self.show_hint = !self.show_hint;
                return LeaderSettingsAction::None;
            }

            // Buttons: [ Save ] and [ Cancel ]
            let btn_rect = geom.slot("modal-buttons").unwrap_or_else(|| {
                Rect::new(
                    inner.x,
                    inner.y + inner.height.saturating_sub(3),
                    inner.width,
                    1,
                )
            });
            if mouse.row == btn_rect.y {
                let center_x = btn_rect.x + btn_rect.width / 2;
                let save_x = center_x.saturating_sub(16).max(btn_rect.x + 1);
                let cancel_x = (center_x + 2).max(save_x + 15);
                if mouse.column >= save_x && mouse.column < save_x + 14 {
                    self.focus_idx = 4;
                    return LeaderSettingsAction::Save;
                } else if mouse.column >= cancel_x && mouse.column < cancel_x + 14 {
                    self.focus_idx = 5;
                    return LeaderSettingsAction::Cancel;
                }
            }

            // Footer line 2
            if let Some(foot_rect) = geom.slot("modal-footer") {
                let f2_y = foot_rect.y + foot_rect.height.saturating_sub(1);
                if mouse.row == f2_y
                    && mouse.column >= foot_rect.x
                    && mouse.column < foot_rect.x + foot_rect.width
                {
                    let mid = foot_rect.x + foot_rect.width / 2;
                    if mouse.column >= mid {
                        return LeaderSettingsAction::Cancel;
                    } else if mouse.column >= foot_rect.x + 2 {
                        return LeaderSettingsAction::Save;
                    }
                }
            }
        }
        LeaderSettingsAction::None
    }

    /// Renders the shortcut editor modal frame and input fields into `buf`.
    pub fn render(&self, area: Rect, styles: &ResolvedThemeStyles, buf: &mut Buffer) {
        let box_w = area.width.saturating_sub(8).clamp(48, 68);
        let box_h = 16;
        let layout = bashmenu_tui::active_modal_layout(bashmenu_tui::ModalLayoutKind::Leaders);
        let flags = bashmenu_tui::ModalEvalFlags::default();
        let geom = bashmenu_tui::render_modal_with_layout(
            area,
            box_w,
            box_h,
            "Leader Key Settings",
            styles,
            buf,
            &layout,
            &flags,
        );
        let inner = geom.inner_rect;
        if inner.width < 15 || inner.height < 10 {
            return;
        }

        let base_bg = styles.background;
        let label_style = styles.text.bg(base_bg);
        let active_style = styles.highlight.add_modifier(Modifier::BOLD);
        let hint_style = styles.help_text.bg(base_bg);
        let err_style = Style::default()
            .fg(styles.toast_error)
            .bg(base_bg)
            .add_modifier(Modifier::BOLD);

        let avail_w = inner.width.saturating_sub(2) as usize;
        let field_w = inner.width.saturating_sub(22).max(12);

        let key_y = geom.slot("leader-key").map(|r| r.y).unwrap_or(inner.y);
        let cap_y = key_y.saturating_add(1);
        let timeout_y = geom
            .slot("leader-timeout")
            .map(|r| r.y)
            .unwrap_or(inner.y + 3);
        let toggle_y = geom
            .slot("leader-popup-toggle")
            .map(|r| r.y)
            .unwrap_or(inner.y + 5);
        let err_rect = geom
            .slot("leader-error")
            .unwrap_or_else(|| Rect::new(inner.x, toggle_y.saturating_add(2), inner.width, 2));

        // 0: Leader Key Input
        buf.set_string(inner.x + 1, key_y, "Leader Key      :", label_style);
        draw_input(
            buf,
            Rect::new(inner.x + 19, key_y, field_w, 1),
            &self.key_input,
            styles,
            self.focus_idx == 0,
        );

        // 1: Capture Leader Key Button
        let cap_lbl = "[ Capture Key (Ctrl+K) ]";
        let cap_style = if self.focus_idx == 1 {
            active_style
        } else {
            styles.accent.bg(base_bg)
        };
        buf.set_string(inner.x + 19, cap_y, cap_lbl, cap_style);

        // 2: Timeout ms
        buf.set_string(inner.x + 1, timeout_y, "Timeout (ms)    :", label_style);
        draw_input(
            buf,
            Rect::new(inner.x + 19, timeout_y, field_w, 1),
            &self.timeout_input,
            styles,
            self.focus_idx == 2,
        );

        // 3: Show Hint Toggle
        let chk = if self.show_hint { "[x]" } else { "[ ]" };
        let hint_lbl = format!("{} Show Compact Popup Overlay", chk);
        let tgl_style = if self.focus_idx == 3 {
            active_style
        } else {
            label_style
        };
        let clipped_hint: String = hint_lbl.chars().take(avail_w).collect();
        buf.set_string(inner.x + 1, toggle_y, &clipped_hint, tgl_style);

        if let Some(ref err) = self.error_msg {
            let wrapped_err = wrap_prompt_text(err, err_rect.width.saturating_sub(2) as usize);
            for (idx, line) in wrapped_err
                .iter()
                .take(err_rect.height as usize)
                .enumerate()
            {
                let clipped: String = line
                    .chars()
                    .take(err_rect.width.saturating_sub(2) as usize)
                    .collect();
                buf.set_string(err_rect.x + 1, err_rect.y + idx as u16, &clipped, err_style);
            }
        }

        // Buttons (4 = Save, 5 = Cancel) inside solved modal-buttons slot
        if let Some(btn_rect) = geom.slot("modal-buttons") {
            let save_lbl = "   [ Save ]   ";
            let cancel_lbl = "  [ Cancel ]  ";
            let save_style = if self.focus_idx == 4 {
                active_style
            } else {
                styles.modal_yes_button.bg(base_bg)
            };
            let cancel_style = if self.focus_idx == 5 {
                active_style
            } else {
                styles.modal_cancel_button.bg(base_bg)
            };
            let center_x = btn_rect.x + btn_rect.width / 2;
            let right_bound = btn_rect.x + btn_rect.width;
            let save_x = center_x.saturating_sub(16).max(btn_rect.x + 1);
            let cancel_x = (center_x + 2).max(save_x + save_lbl.len() as u16 + 1);

            if save_x < right_bound {
                let max_w = (right_bound - save_x) as usize;
                let clipped: String = save_lbl.chars().take(max_w).collect();
                buf.set_string(save_x, btn_rect.y, &clipped, save_style);
            }
            if cancel_x < right_bound {
                let max_w = (right_bound - cancel_x) as usize;
                let clipped: String = cancel_lbl.chars().take(max_w).collect();
                buf.set_string(cancel_x, btn_rect.y, &clipped, cancel_style);
            }
        }

        // 2-line wrapped footer inside solved modal-footer slot
        if let Some(foot_rect) = geom.slot("modal-footer") {
            let f_avail_w = foot_rect.width as usize;
            let f_line1 = "[Tab/Up/Down] Navigate | [Ctrl+K] Capture Key";
            let f_line2 = "[Enter] Select | [Esc] Cancel";
            let f1_clipped: String = f_line1.chars().take(f_avail_w).collect();
            let f2_clipped: String = f_line2.chars().take(f_avail_w).collect();
            let fx1 = foot_rect.x + foot_rect.width.saturating_sub(f1_clipped.len() as u16) / 2;
            let fx2 = foot_rect.x + foot_rect.width.saturating_sub(f2_clipped.len() as u16) / 2;
            buf.set_string(fx1, foot_rect.y, &f1_clipped, hint_style);
            if foot_rect.height >= 2 {
                buf.set_string(fx2, foot_rect.y + 1, &f2_clipped, hint_style);
            }
        }
    }
}

/// Action triggered from mouse interactions in the shortcut editor modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutEditAction {
    /// No change / state updated.
    None,
    /// User confirmed changes via Save button or footer.
    Save,
    /// User cancelled edits via Cancel button or close button or footer.
    Cancel,
    /// User clicked capture key button or footer hint.
    CaptureKey,
    /// User clicked browse script/file button.
    BrowseScript,
    /// User clicked macros / placeholders help hint.
    ShowMacros,
}

/// Property editor modal for a single [`ShortcutEntry`].
pub struct ShortcutEditModal {
    /// Human-readable description label (optional for `builtin` shortcuts)
    pub description: TextInput,
    /// Direct key binding or leader chord follow-up key
    pub key_input: TextInput,
    /// Whether this shortcut requires the `<leader>` prefix
    pub use_leader: bool,
    /// Selected index in `SHORTCUT_TYPES`
    pub item_type_idx: usize,
    /// Selected index in `bashmenu_core::BUILTIN_ACTIONS` (when `type == builtin`)
    pub builtin_action_idx: usize,
    /// Target command, script path, or editor file
    pub target_input: TextInput,
    /// Subprocess execution mode (`Console`, `Streaming`, `Interactive`)
    pub execution_mode: ExecutionMode,
    /// Viewport window percentage for streaming output dialogs
    pub window_percent: TextInput,
    /// Whether to run in quiet mode (no pause after command)
    pub quiet: bool,
    /// Whether to preserve the terminal alternate screen buffer
    pub alt_buffer: bool,
    /// Whether this shortcut binding is currently active
    pub enabled: bool,
    /// Whether this shortcut is displayed in the main menu help gutter
    pub show_in_gutter: bool,
    /// Current input focus index (0..=14)
    pub focus_idx: usize,
    /// Validation error message, if any
    pub error_msg: Option<String>,
}

/// Supported item types selectable for keyboard shortcut actions in the editor.
const SHORTCUT_TYPES: &[(&str, MenuItemType)] = &[
    ("builtin", MenuItemType::Builtin),
    ("command", MenuItemType::Command),
    ("script", MenuItemType::Script),
    ("editor", MenuItemType::Editor),
    ("toast", MenuItemType::Other(String::new())), // mapped to Other("toast")
    ("notebook", MenuItemType::Notebook),
    ("menu", MenuItemType::Menu),
    ("theme_selector", MenuItemType::ThemeSelector),
    ("layout_picker", MenuItemType::LayoutPicker),
];

impl ShortcutEditModal {
    /// Instantiates the edit modal with fields initialized from an existing [`ShortcutEntry`].
    pub fn from_entry(entry: &ShortcutEntry) -> Self {
        let norm_key = entry.normalized_key();
        let (use_leader, key_body) = if let Some(rest) = norm_key.strip_prefix("<leader> ") {
            (true, rest.to_string())
        } else {
            (false, norm_key)
        };

        let item_type_idx = match &entry.r#type {
            MenuItemType::Builtin => 0,
            MenuItemType::Command => 1,
            MenuItemType::Script => 2,
            MenuItemType::Editor => 3,
            MenuItemType::Other(s) if s == "toast" => 4,
            MenuItemType::Notebook => 5,
            MenuItemType::Menu => 6,
            MenuItemType::ThemeSelector => 7,
            MenuItemType::LayoutPicker => 8,
            _ => 1,
        };

        let target_str = entry
            .action
            .as_deref()
            .or(entry.command.as_deref())
            .or(entry.script.as_deref())
            .or(entry.file.as_deref())
            .or(entry.message.as_deref())
            .unwrap_or_default();

        let builtin_action_idx = bashmenu_core::BUILTIN_ACTIONS
            .iter()
            .position(|(m, _)| m.eq_ignore_ascii_case(target_str.trim()))
            .unwrap_or(0);

        Self {
            description: TextInput::new(&entry.description),
            key_input: TextInput::new(&key_body),
            use_leader,
            item_type_idx,
            builtin_action_idx,
            target_input: TextInput::new(target_str),
            execution_mode: entry.effective_execution_mode(),
            window_percent: TextInput::new(&entry.window_percent.unwrap_or(65).to_string()),
            quiet: entry.quiet.unwrap_or(false),
            alt_buffer: entry.alt_buffer.unwrap_or(true),
            enabled: entry.enabled,
            show_in_gutter: entry.show_in_gutter,
            focus_idx: 0,
            error_msg: None,
        }
    }

    /// Returns the currently selected [`MenuItemType`] corresponding to `item_type_idx`.
    pub fn current_type(&self) -> MenuItemType {
        match self.item_type_idx {
            0 => MenuItemType::Builtin,
            1 => MenuItemType::Command,
            2 => MenuItemType::Script,
            3 => MenuItemType::Editor,
            4 => MenuItemType::Other("toast".to_string()),
            5 => MenuItemType::Notebook,
            6 => MenuItemType::Menu,
            7 => MenuItemType::ThemeSelector,
            8 => MenuItemType::LayoutPicker,
            _ => MenuItemType::Command,
        }
    }

    /// Returns `true` when editing a built-in action shortcut (no file path input).
    pub fn is_builtin(&self) -> bool {
        self.current_type() == MenuItemType::Builtin
    }

    /// Returns `true` when the selected shortcut type takes no file path or subprocess options.
    pub fn is_parameterless(&self) -> bool {
        matches!(
            self.current_type(),
            MenuItemType::Builtin | MenuItemType::ThemeSelector | MenuItemType::LayoutPicker
        )
    }

    /// Returns the ordered list of currently visible focusable field indices.
    pub fn visible_focus_indices(&self) -> Vec<usize> {
        match self.current_type() {
            MenuItemType::Builtin => vec![0, 1, 2, 3, 4, 5, 11, 12, 13, 14],
            MenuItemType::ThemeSelector | MenuItemType::LayoutPicker => {
                vec![0, 1, 2, 3, 4, 11, 12, 13, 14]
            }
            MenuItemType::Other(ref s) if s == "toast" => vec![0, 1, 2, 3, 4, 5, 11, 12, 13, 14],
            _ => vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14],
        }
    }

    /// Advances focus to the next visible field in visual traversal order.
    pub fn focus_next(&mut self) {
        let vis = self.visible_focus_indices();
        if let Some(pos) = vis.iter().position(|&i| i == self.focus_idx) {
            self.focus_idx = vis[(pos + 1) % vis.len()];
        } else {
            self.focus_idx = vis[0];
        }
    }

    /// Moves focus to the previous visible field in reverse traversal order.
    pub fn focus_prev(&mut self) {
        let vis = self.visible_focus_indices();
        if let Some(pos) = vis.iter().position(|&i| i == self.focus_idx) {
            self.focus_idx = vis[(pos + vis.len() - 1) % vis.len()];
        } else {
            self.focus_idx = vis[0];
        }
    }

    /// Assembles the effective key binding string (prepending `<leader>` if toggled).
    pub fn composed_key(&self) -> String {
        let raw_owned = self.key_input.as_string();
        let raw = raw_owned.trim();
        if raw.starts_with("<leader>") {
            normalize_key_spec(raw)
        } else if self.use_leader {
            normalize_key_spec(&format!("<leader> {}", raw))
        } else {
            normalize_key_spec(raw)
        }
    }

    /// Updates internal fields after an interactive key capture sequence completes.
    pub fn set_captured_key(&mut self, full_key: &str) {
        let norm = normalize_key_spec(full_key);
        if let Some(rest) = norm.strip_prefix("<leader> ") {
            self.use_leader = true;
            self.key_input.set_text(rest);
        } else {
            self.use_leader = false;
            self.key_input.set_text(&norm);
        }
        self.error_msg = None;
    }

    /// Validates fields and constructs an updated [`ShortcutEntry`].
    pub fn build_entry(
        &mut self,
        orig: &ShortcutEntry,
    ) -> std::result::Result<ShortcutEntry, String> {
        let r#type = self.current_type();
        let desc = self.description.as_string().trim().to_string();
        if desc.is_empty() && !self.is_parameterless() {
            return Err("Description cannot be empty.".to_string());
        }
        let full_key = self.composed_key();
        let valid_key = validate_key_spec(&full_key, false)?;

        let target = self.target_input.as_string().trim().to_string();
        if target.is_empty() && !self.is_parameterless() {
            return Err("Target action / file / command cannot be empty.".to_string());
        }

        let pct = self
            .window_percent
            .as_string()
            .trim()
            .parse::<u16>()
            .unwrap_or(65)
            .clamp(20, 100);

        let mut entry = orig.clone();
        entry.key = valid_key;
        entry.description = desc;
        entry.r#type = r#type.clone();
        entry.enabled = self.enabled;
        entry.show_in_gutter = self.show_in_gutter;

        // Assign canonical target fields
        entry.action = None;
        entry.command = None;
        entry.script = None;
        entry.file = None;
        entry.message = None;

        match r#type {
            MenuItemType::Builtin => {
                let (macro_str, _) = bashmenu_core::BUILTIN_ACTIONS[self
                    .builtin_action_idx
                    .min(bashmenu_core::BUILTIN_ACTIONS.len().saturating_sub(1))];
                entry.action = Some(macro_str.to_string());
                entry.execution_mode = None;
                entry.window_percent = None;
                entry.quiet = None;
                entry.alt_buffer = None;
            }
            MenuItemType::Editor | MenuItemType::Notebook | MenuItemType::Menu => {
                entry.file = Some(target.clone());
                entry.action = Some(target);
                if r#type == MenuItemType::Editor && entry.tabstop.is_none() {
                    entry.tabstop = Some(4);
                }
            }
            MenuItemType::Script => {
                entry.script = Some(target.clone());
                entry.action = Some(target);
            }
            MenuItemType::Other(ref s) if s == "toast" => {
                entry.action = Some(target.clone());
                entry.message = Some(target);
                if entry.timeout.is_none() {
                    entry.timeout = Some(3.0);
                }
            }
            MenuItemType::ThemeSelector => {
                entry.action = Some("{theme_picker}".to_string());
                entry.execution_mode = None;
                entry.window_percent = None;
                entry.quiet = None;
                entry.alt_buffer = None;
            }
            MenuItemType::LayoutPicker => {
                entry.action = Some("{layout_picker}".to_string());
                entry.execution_mode = None;
                entry.window_percent = None;
                entry.quiet = None;
                entry.alt_buffer = None;
            }
            _ => {
                entry.action = Some(target.clone());
                entry.command = Some(target);
            }
        }

        if matches!(entry.r#type, MenuItemType::Command | MenuItemType::Script) {
            entry.execution_mode = Some(self.execution_mode);
            if matches!(
                self.execution_mode,
                ExecutionMode::Streaming | ExecutionMode::Interactive
            ) {
                entry.window_percent = Some(pct);
            } else {
                entry.quiet = Some(self.quiet);
                entry.alt_buffer = Some(self.alt_buffer);
            }
        }

        Ok(entry)
    }

    /// Handles mouse interaction for shortcut editor modal.
    pub fn handle_mouse(
        &mut self,
        mouse: crossterm::event::MouseEvent,
        area: Rect,
    ) -> ShortcutEditAction {
        if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
            let box_w = area.width.saturating_sub(6).clamp(56, 76);
            let box_h = area.height.saturating_sub(2).clamp(22, 26);
            let layout =
                bashmenu_tui::active_modal_layout(bashmenu_tui::ModalLayoutKind::ShortcutEdit);
            let is_paramless = self.is_parameterless();
            let is_toast =
                matches!(self.current_type(), MenuItemType::Other(ref s) if s == "toast");
            let flags = bashmenu_tui::ModalEvalFlags::default()
                .with_flag("has_leader", true)
                .with_flag("is_streaming", !is_paramless && !is_toast);
            let geom = bashmenu_tui::solve_modal_in_area(area, box_w, box_h, &layout, &flags);
            let inner = geom.inner_rect;
            let frame_inner = compute_modal_inner(area, box_w, box_h);
            if is_close_button_clicked(frame_inner, mouse.row, mouse.column) {
                return ShortcutEditAction::Cancel;
            }
            if mouse.column < inner.x || mouse.column >= inner.x + inner.width {
                return ShortcutEditAction::None;
            }

            let field_x = inner.x + 19;
            let field_w = inner.width.saturating_sub(21).max(14);
            let key_w = field_w.saturating_sub(18).max(8);
            let tgt_w = field_w.saturating_sub(12).max(10);

            let row = mouse.row;
            let col = mouse.column;
            let mut y = geom.slot("sc-desc").map(|r| r.y).unwrap_or(inner.y);

            // 0: Description
            if row == y {
                self.focus_idx = 0;
                if col >= field_x && col < field_x + field_w as u16 {
                    let rel_col = (col - field_x) as usize;
                    let is_shift = mouse
                        .modifiers
                        .contains(crossterm::event::KeyModifiers::SHIFT);
                    let scroll = self.description.scroll_for_width(field_w as usize);
                    self.description
                        .handle_mouse_click(scroll + rel_col.min(field_w as usize), is_shift);
                    self.description.ensure_cursor_visible(field_w as usize);
                }
                return ShortcutEditAction::None;
            }
            y = geom.slot("sc-key").map(|r| r.y).unwrap_or(y + 2);

            // 1: Key Input + 2: Capture Key button
            if row == y {
                if col > field_x + key_w {
                    self.focus_idx = 2;
                    return ShortcutEditAction::CaptureKey;
                } else if col >= field_x {
                    self.focus_idx = 1;
                    let rel_col = (col - field_x) as usize;
                    let is_shift = mouse
                        .modifiers
                        .contains(crossterm::event::KeyModifiers::SHIFT);
                    let scroll = self.key_input.scroll_for_width(key_w as usize);
                    self.key_input
                        .handle_mouse_click(scroll + rel_col.min(key_w as usize), is_shift);
                    self.key_input.ensure_cursor_visible(key_w as usize);
                    return ShortcutEditAction::None;
                }
            }
            y = geom.slot("sc-prefix").map(|r| r.y).unwrap_or(y + 2);

            // 3: Use <leader> prefix toggle
            if row == y {
                self.focus_idx = 3;
                self.use_leader = !self.use_leader;
                return ShortcutEditAction::None;
            }
            y = geom.slot("sc-type").map(|r| r.y).unwrap_or(y + 2);

            // 4: Item Type selector
            if row == y {
                self.focus_idx = 4;
                self.item_type_idx = (self.item_type_idx + 1) % SHORTCUT_TYPES.len();
                return ShortcutEditAction::None;
            }
            y = geom.slot("sc-target").map(|r| r.y).unwrap_or(y + 2);

            // 5: Built-in Action selector OR Target Input (+ 6: Browse button)
            let is_builtin = self.is_builtin();

            if is_builtin {
                if row == y {
                    self.focus_idx = 5;
                    self.builtin_action_idx =
                        (self.builtin_action_idx + 1) % bashmenu_core::BUILTIN_ACTIONS.len();
                    return ShortcutEditAction::None;
                }
                y = geom.slot("sc-mode").map(|r| r.y).unwrap_or(y + 2);
            } else if !is_paramless {
                if row == y {
                    if !is_toast && col > field_x + tgt_w {
                        self.focus_idx = 6;
                        return ShortcutEditAction::BrowseScript;
                    } else if col >= field_x {
                        self.focus_idx = 5;
                        let eff_w = if is_toast { field_w } else { tgt_w };
                        let rel_col = (col - field_x) as usize;
                        let is_shift = mouse
                            .modifiers
                            .contains(crossterm::event::KeyModifiers::SHIFT);
                        let scroll = self.target_input.scroll_for_width(eff_w as usize);
                        self.target_input
                            .handle_mouse_click(scroll + rel_col.min(eff_w as usize), is_shift);
                        self.target_input.ensure_cursor_visible(eff_w as usize);
                        return ShortcutEditAction::None;
                    }
                }
                y = geom.slot("sc-mode").map(|r| r.y).unwrap_or(y + 2);
            }

            if !is_paramless && !is_toast {
                // 7: Execution Mode
                if row == y {
                    self.focus_idx = 7;
                    self.execution_mode = match self.execution_mode {
                        ExecutionMode::Console => ExecutionMode::KittyConsole,
                        ExecutionMode::KittyConsole => ExecutionMode::Streaming,
                        ExecutionMode::Streaming => ExecutionMode::Interactive,
                        ExecutionMode::Interactive => ExecutionMode::Console,
                    };
                    return ShortcutEditAction::None;
                }
                y = geom.slot("sc-win-size").map(|r| r.y).unwrap_or(y + 2);

                // 8: Window Size %
                if row == y {
                    self.focus_idx = 8;
                    let pct_w = 6;
                    if col >= field_x && col < field_x + pct_w as u16 {
                        let rel_col = (col - field_x) as usize;
                        let is_shift = mouse
                            .modifiers
                            .contains(crossterm::event::KeyModifiers::SHIFT);
                        let scroll = self.window_percent.scroll_for_width(pct_w);
                        self.window_percent
                            .handle_mouse_click(scroll + rel_col.min(pct_w), is_shift);
                        self.window_percent.ensure_cursor_visible(pct_w);
                    }
                    return ShortcutEditAction::None;
                }
            }
            let flags_y = geom.slot("sc-flags").map(|r| r.y).unwrap_or(y + 2);

            // Checkboxes row: (Quiet, Alt Buffer when applicable) + Enabled + Show in Gutter
            if row == flags_y {
                if !is_paramless && !is_toast {
                    let q_lbl = "[x] Quiet";
                    let alt_lbl = "[x] AltBuf";
                    let en_lbl = "[x] Enabled";
                    let q_x = inner.x + 1;
                    let alt_x = q_x + q_lbl.len() as u16 + 2;
                    let en_x = alt_x + alt_lbl.len() as u16 + 2;
                    let gut_x = en_x + en_lbl.len() as u16 + 2;
                    if col < alt_x {
                        self.focus_idx = 9;
                        self.quiet = !self.quiet;
                    } else if col < en_x {
                        self.focus_idx = 10;
                        self.alt_buffer = !self.alt_buffer;
                    } else if col < gut_x {
                        self.focus_idx = 11;
                        self.enabled = !self.enabled;
                    } else {
                        self.focus_idx = 12;
                        self.show_in_gutter = !self.show_in_gutter;
                    }
                } else {
                    let en_lbl = "[x] Enabled";
                    let en_x = inner.x + 1;
                    let gut_x = en_x + en_lbl.len() as u16 + 3;
                    if col < gut_x {
                        self.focus_idx = 11;
                        self.enabled = !self.enabled;
                    } else {
                        self.focus_idx = 12;
                        self.show_in_gutter = !self.show_in_gutter;
                    }
                }
                return ShortcutEditAction::None;
            }

            // 13: Save, 14: Cancel inside solved modal-buttons slot
            let btn_rect = geom.slot("modal-buttons").unwrap_or_else(|| {
                Rect::new(
                    inner.x,
                    inner.y + inner.height.saturating_sub(3),
                    inner.width,
                    1,
                )
            });
            if row == btn_rect.y {
                let center_x = btn_rect.x + btn_rect.width / 2;
                let save_x = center_x.saturating_sub(24).max(btn_rect.x + 1);
                let cancel_x = (center_x + 2).max(save_x + 24);
                if col >= save_x && col < cancel_x {
                    self.focus_idx = 13;
                    return ShortcutEditAction::Save;
                } else if col >= cancel_x {
                    self.focus_idx = 14;
                    return ShortcutEditAction::Cancel;
                }
            }

            // Footer rows inside solved modal-footer slot
            if let Some(foot_rect) = geom.slot("modal-footer") {
                if row == foot_rect.y {
                    let avail_w = foot_rect.width as usize;
                    let f_line1 = if avail_w >= 56 {
                        "[Tab/Up/Down] Field | [F2] Capture Key | [Ctrl+P] Macros"
                    } else {
                        "[Tab/Down] Field | [F2] Capture | [Ctrl+P] Macros"
                    };
                    let f1_clipped: String = f_line1.chars().take(avail_w).collect();
                    let fx1 =
                        foot_rect.x + foot_rect.width.saturating_sub(f1_clipped.len() as u16) / 2;
                    if col >= fx1 && col < fx1 + f1_clipped.len() as u16 {
                        let rel_col = (col - fx1) as usize;
                        if let Some(pos) = f1_clipped.find("[Ctrl+P]") {
                            if rel_col >= pos {
                                return ShortcutEditAction::ShowMacros;
                            }
                        }
                        if let Some(pos) = f1_clipped.find("[F2]") {
                            if rel_col >= pos {
                                return ShortcutEditAction::CaptureKey;
                            }
                        }
                    }
                }
                if foot_rect.height >= 2 && row == foot_rect.y + 1 {
                    let mid = foot_rect.x + foot_rect.width / 2;
                    if col >= mid {
                        return ShortcutEditAction::Cancel;
                    } else if col >= foot_rect.x + 2 {
                        return ShortcutEditAction::Save;
                    }
                }
            }
        }
        ShortcutEditAction::None
    }

    /// Renders the shortcut editor modal frame and input fields into `buf`.
    pub fn render(&self, area: Rect, styles: &ResolvedThemeStyles, buf: &mut Buffer) {
        let box_w = area.width.saturating_sub(6).clamp(56, 76);
        let box_h = area.height.saturating_sub(2).clamp(22, 26);
        let layout = bashmenu_tui::active_modal_layout(bashmenu_tui::ModalLayoutKind::ShortcutEdit);
        let is_paramless = self.is_parameterless();
        let is_toast = matches!(self.current_type(), MenuItemType::Other(ref s) if s == "toast");
        let flags = bashmenu_tui::ModalEvalFlags::default()
            .with_flag("has_leader", true)
            .with_flag("is_streaming", !is_paramless && !is_toast);
        let geom = bashmenu_tui::render_modal_with_layout(
            area,
            box_w,
            box_h,
            "Edit Keyboard Shortcut",
            styles,
            buf,
            &layout,
            &flags,
        );
        let inner = geom.inner_rect;
        if inner.width < 20 || inner.height < 14 {
            return;
        }

        let base_bg = styles.background;
        let label_style = styles.text.bg(base_bg);
        let active_style = styles.highlight.add_modifier(Modifier::BOLD);
        let hint_style = styles.help_text.bg(base_bg);
        let err_style = Style::default()
            .fg(styles.toast_error)
            .bg(base_bg)
            .add_modifier(Modifier::BOLD);

        let avail_w = inner.width.saturating_sub(2) as usize;
        let field_x = inner.x + 19;
        let field_w = inner.width.saturating_sub(21).max(14);
        let mut y = geom.slot("sc-desc").map(|r| r.y).unwrap_or(inner.y);

        // 0: Description
        buf.set_string(inner.x + 1, y, "Description     :", label_style);
        draw_input(
            buf,
            Rect::new(field_x, y, field_w, 1),
            &self.description,
            styles,
            self.focus_idx == 0,
        );
        y = geom.slot("sc-key").map(|r| r.y).unwrap_or(y + 2);

        // 1: Key Input + 2: Capture Key button
        buf.set_string(inner.x + 1, y, "Key / Chord     :", label_style);
        let key_w = field_w.saturating_sub(18).max(8);
        draw_input(
            buf,
            Rect::new(field_x, y, key_w, 1),
            &self.key_input,
            styles,
            self.focus_idx == 1,
        );
        let cap_lbl = "[ Capture (F2) ]";
        let cap_style = if self.focus_idx == 2 {
            active_style
        } else {
            styles.accent.bg(base_bg)
        };
        buf.set_string(field_x + key_w + 1, y, cap_lbl, cap_style);
        y = geom.slot("sc-prefix").map(|r| r.y).unwrap_or(y + 2);

        // 3: Use <leader> prefix toggle
        let ldr_chk = if self.use_leader { "[x]" } else { "[ ]" };
        let ldr_str = format!(
            "{} Prefix with <leader>  (Effective: {})",
            ldr_chk,
            self.composed_key()
        );
        let ldr_clipped: String = ldr_str.chars().take(avail_w).collect();
        let ldr_style = if self.focus_idx == 3 {
            active_style
        } else {
            label_style
        };
        buf.set_string(inner.x + 1, y, &ldr_clipped, ldr_style);
        y = geom.slot("sc-type").map(|r| r.y).unwrap_or(y + 2);

        // 4: Item Type selector
        let type_name = SHORTCUT_TYPES[self.item_type_idx].0;
        let type_str = if field_w >= 36 {
            format!("◄  {}  ►   (Left/Right/Space)", type_name)
        } else if field_w >= 22 {
            format!("◄  {}  ►", type_name)
        } else {
            format!("◄{}►", type_name)
        };
        let type_clipped: String = type_str.chars().take(field_w as usize).collect();
        buf.set_string(inner.x + 1, y, "Shortcut Type   :", label_style);
        let type_style = if self.focus_idx == 4 {
            active_style
        } else {
            styles.shortcut_key.bg(base_bg).add_modifier(Modifier::BOLD)
        };
        buf.set_string(field_x, y, &type_clipped, type_style);
        y = geom.slot("sc-target").map(|r| r.y).unwrap_or(y + 2);

        // 5: Built-in Action selector OR Target Action / File (+ 6: Browse button)
        let is_builtin = self.is_builtin();

        if is_builtin {
            let (macro_str, loc_key) = bashmenu_core::BUILTIN_ACTIONS[self
                .builtin_action_idx
                .min(bashmenu_core::BUILTIN_ACTIONS.len().saturating_sub(1))];
            let loc_label = bashmenu_core::translate(loc_key);
            let builtin_str = format!("◄  {} ({})  ►", macro_str, loc_label);
            let builtin_clipped: String = builtin_str.chars().take(field_w as usize).collect();
            buf.set_string(inner.x + 1, y, "Built-in Action :", label_style);
            let b_style = if self.focus_idx == 5 {
                active_style
            } else {
                styles.shortcut_key.bg(base_bg).add_modifier(Modifier::BOLD)
            };
            buf.set_string(field_x, y, &builtin_clipped, b_style);
            y = geom.slot("sc-mode").map(|r| r.y).unwrap_or(y + 2);
        } else if !is_paramless {
            let target_lbl = match self.current_type() {
                MenuItemType::Editor | MenuItemType::Notebook | MenuItemType::Menu => {
                    "File Path       :"
                }
                MenuItemType::Script => "Script Path     :",
                MenuItemType::Other(ref s) if s == "toast" => "Toast Message   :",
                _ => "Command / Action:",
            };
            buf.set_string(inner.x + 1, y, target_lbl, label_style);
            if is_toast {
                draw_input(
                    buf,
                    Rect::new(field_x, y, field_w, 1),
                    &self.target_input,
                    styles,
                    self.focus_idx == 5,
                );
            } else {
                let tgt_w = field_w.saturating_sub(12).max(10);
                draw_input(
                    buf,
                    Rect::new(field_x, y, tgt_w, 1),
                    &self.target_input,
                    styles,
                    self.focus_idx == 5,
                );
                let brw_lbl = "[ Browse ]";
                let brw_style = if self.focus_idx == 6 {
                    active_style
                } else {
                    styles.accent.bg(base_bg)
                };
                buf.set_string(field_x + tgt_w + 1, y, brw_lbl, brw_style);
            }
            y = geom.slot("sc-mode").map(|r| r.y).unwrap_or(y + 2);
        }

        if !is_paramless && !is_toast {
            // 7: Execution Mode
            buf.set_string(inner.x + 1, y, "Execution Mode  :", label_style);
            let c_mark = if self.execution_mode == ExecutionMode::Console {
                "(•)"
            } else {
                "( )"
            };
            let k_mark = if self.execution_mode == ExecutionMode::KittyConsole {
                "(•)"
            } else {
                "( )"
            };
            let s_mark = if self.execution_mode == ExecutionMode::Streaming {
                "(•)"
            } else {
                "( )"
            };
            let i_mark = if self.execution_mode == ExecutionMode::Interactive {
                "(•)"
            } else {
                "( )"
            };
            let mode_line = if field_w >= 54 {
                format!(
                    "{} Console  {} bm-kitty  {} Streaming  {} Interactive",
                    c_mark, k_mark, s_mark, i_mark
                )
            } else if field_w >= 40 {
                format!(
                    "{} Con  {} bm-kitty  {} Str  {} Int",
                    c_mark, k_mark, s_mark, i_mark
                )
            } else {
                format!(
                    "{} Con {} Kty {} Str {} Int",
                    c_mark, k_mark, s_mark, i_mark
                )
            };
            let mode_clipped: String = mode_line.chars().take(field_w as usize).collect();
            let mode_style = if self.focus_idx == 7 {
                active_style
            } else {
                label_style
            };
            buf.set_string(field_x, y, &mode_clipped, mode_style);
            y = geom.slot("sc-win-size").map(|r| r.y).unwrap_or(y + 2);

            // 8: Window Size %
            buf.set_string(inner.x + 1, y, "Window Size %   :", label_style);
            draw_input(
                buf,
                Rect::new(field_x, y, 6, 1),
                &self.window_percent,
                styles,
                self.focus_idx == 8,
            );
            let pct_hint_avail = field_w.saturating_sub(8) as usize;
            let pct_hint = if pct_hint_avail >= 35 {
                "(20-100%, Streaming/Interactive)"
            } else if pct_hint_avail >= 12 {
                "(20-100%)"
            } else {
                ""
            };
            let pct_clipped: String = pct_hint.chars().take(pct_hint_avail).collect();
            buf.set_string(field_x + 8, y, &pct_clipped, hint_style);
        }
        let flags_y = geom.slot("sc-flags").map(|r| r.y).unwrap_or(y + 2);

        // Checkboxes: (9: Quiet, 10: AltBuf when applicable) + 11: Enabled + 12: Show in Gutter
        let en_chk = if self.enabled { "[x]" } else { "[ ]" };
        let gut_chk = if self.show_in_gutter { "[x]" } else { "[ ]" };
        let en_lbl = format!("{} Enabled", en_chk);
        let gut_lbl = if avail_w >= 54 {
            format!("{} Show in Gutter", gut_chk)
        } else {
            format!("{} Gutter", gut_chk)
        };
        let right_bound = inner.x + inner.width;

        if !is_paramless && !is_toast {
            let q_chk = if self.quiet { "[x]" } else { "[ ]" };
            let alt_chk = if self.alt_buffer { "[x]" } else { "[ ]" };
            let q_lbl = format!("{} Quiet", q_chk);
            let alt_lbl = format!("{} AltBuf", alt_chk);

            let q_x = inner.x + 1;
            let alt_x = q_x + q_lbl.len() as u16 + 2;
            let en_x = alt_x + alt_lbl.len() as u16 + 2;
            let gut_x = en_x + en_lbl.len() as u16 + 2;

            for (cx, lbl, fidx) in [
                (q_x, &q_lbl, 9usize),
                (alt_x, &alt_lbl, 10usize),
                (en_x, &en_lbl, 11usize),
                (gut_x, &gut_lbl, 12usize),
            ] {
                if cx < right_bound {
                    let max_w = (right_bound - cx) as usize;
                    let clipped: String = lbl.chars().take(max_w).collect();
                    buf.set_string(
                        cx,
                        flags_y,
                        &clipped,
                        if self.focus_idx == fidx {
                            active_style
                        } else {
                            label_style
                        },
                    );
                }
            }
        } else {
            let en_x = inner.x + 1;
            let gut_x = en_x + en_lbl.len() as u16 + 3;
            for (cx, lbl, fidx) in [(en_x, &en_lbl, 11usize), (gut_x, &gut_lbl, 12usize)] {
                if cx < right_bound {
                    let max_w = (right_bound - cx) as usize;
                    let clipped: String = lbl.chars().take(max_w).collect();
                    buf.set_string(
                        cx,
                        flags_y,
                        &clipped,
                        if self.focus_idx == fidx {
                            active_style
                        } else {
                            label_style
                        },
                    );
                }
            }
        }

        if let Some(ref err) = self.error_msg {
            let err_rect = geom
                .slot("sc-error")
                .unwrap_or_else(|| Rect::new(inner.x, flags_y + 2, inner.width, 2));
            let err_w = err_rect.width.saturating_sub(2) as usize;
            let wrapped_err = wrap_prompt_text(err, err_w);
            for (idx, line) in wrapped_err
                .iter()
                .take(err_rect.height as usize)
                .enumerate()
            {
                let clipped: String = line.chars().take(err_w).collect();
                buf.set_string(err_rect.x + 1, err_rect.y + idx as u16, &clipped, err_style);
            }
        }

        // 13: Save, 14: Cancel inside solved modal-buttons slot
        if let Some(btn_rect) = geom.slot("modal-buttons") {
            let save_lbl = "   [ Save (Ctrl+S) ]   ";
            let cancel_lbl = "   [ Cancel (Esc) ]   ";
            let save_style = if self.focus_idx == 13 {
                active_style
            } else {
                styles.modal_yes_button.bg(base_bg)
            };
            let cancel_style = if self.focus_idx == 14 {
                active_style
            } else {
                styles.modal_cancel_button.bg(base_bg)
            };
            let center_x = btn_rect.x + btn_rect.width / 2;
            let btn_right = btn_rect.x + btn_rect.width;
            let save_x = center_x.saturating_sub(24).max(btn_rect.x + 1);
            let cancel_x = (center_x + 2).max(save_x + save_lbl.len() as u16 + 1);

            if save_x < btn_right {
                let max_w = (btn_right - save_x) as usize;
                let clipped: String = save_lbl.chars().take(max_w).collect();
                buf.set_string(save_x, btn_rect.y, &clipped, save_style);
            }
            if cancel_x < btn_right {
                let max_w = (btn_right - cancel_x) as usize;
                let clipped: String = cancel_lbl.chars().take(max_w).collect();
                buf.set_string(cancel_x, btn_rect.y, &clipped, cancel_style);
            }
        }

        // 2-line wrapped footer inside solved modal-footer slot
        if let Some(foot_rect) = geom.slot("modal-footer") {
            let f_avail_w = foot_rect.width as usize;
            let f_line1 = if f_avail_w >= 56 {
                "[Tab/Up/Down] Field | [F2] Capture Key | [Ctrl+P] Macros"
            } else {
                "[Tab/Down] Field | [F2] Capture | [Ctrl+P] Macros"
            };
            let f_line2 = "[Ctrl+S] Save | [Esc] Cancel";
            let f1_clipped: String = f_line1.chars().take(f_avail_w).collect();
            let f2_clipped: String = f_line2.chars().take(f_avail_w).collect();
            let fx1 = foot_rect.x + foot_rect.width.saturating_sub(f1_clipped.len() as u16) / 2;
            let fx2 = foot_rect.x + foot_rect.width.saturating_sub(f2_clipped.len() as u16) / 2;
            buf.set_string(fx1, foot_rect.y, &f1_clipped, hint_style);
            if foot_rect.height >= 2 {
                buf.set_string(fx2, foot_rect.y + 1, &f2_clipped, hint_style);
            }
        }
    }
}

/// Active modal screen or dialog presented in the keyboard shortcuts editor.
enum ActiveShortcutModal {
    /// No modal active; list navigation and main controls enabled.
    None,
    /// Detailed shortcut entry editor modal with optional child modal overlays.
    Edit {
        /// Active shortcut edit modal state.
        modal: Box<ShortcutEditModal>,
        /// Whether a new shortcut is being inserted rather than editing an existing one.
        is_new: bool,
        /// Optional interactive key capture modal for the key binding field.
        child_capture: Option<KeyCaptureModal>,
        /// Optional file picker modal for script selection.
        child_picker: Option<FilePickerModal>,
        /// Optional help modal dialog.
        child_help: Option<HelpModal>,
    },
    /// Standalone interactive key capture modal.
    CaptureStandalone(KeyCaptureModal),
    /// Leader key configuration dialog.
    LeaderSettings {
        /// Active leader settings modal state.
        modal: LeaderSettingsModal,
        /// Optional interactive key capture child modal for selecting the leader key.
        child_capture: Option<KeyCaptureModal>,
    },
    /// Confirmation dialog before deleting a shortcut entry.
    ConfirmDelete(ConfirmModal),
    /// Unsaved changes exit confirmation dialog.
    ConfirmExit(ConfirmModal),
    /// Contextual help overlay dialog.
    Help(HelpModal),
}

/// Launches the interactive split-screen `shortcuts.yml` editor using the
/// configured or default HTML layout template.
pub fn run_shortcut_editor(shortcuts_path: PathBuf) -> Result<()> {
    run_shortcut_editor_with_layout(shortcuts_path, None)
}

/// Launches the interactive split-screen `shortcuts.yml` editor with an
/// optional CLI `--layout` override.
pub fn run_shortcut_editor_with_layout(
    shortcuts_path: PathBuf,
    cli_layout: Option<&str>,
) -> Result<()> {
    let config_path = resolve_app_path(Path::new("bashmenu.yml"));
    let themes_path = resolve_app_path(Path::new("bashmenu.themes"));

    let app_config = load_config(&config_path).unwrap_or_default();
    let use_nerd = app_config.settings.use_nerd_fonts.unwrap_or(false);
    let themes = load_themes(&themes_path).unwrap_or_default();
    let active_theme = if bashmenu_core::is_default_theme_spec(&app_config.theme) {
        None
    } else {
        themes.get(&app_config.theme)
    };
    let styles = active_theme
        .map(|t| {
            ResolvedThemeStyles::from_theme_for_activity(t, use_nerd, ThemeActivity::ShortcutEdit)
        })
        .unwrap_or_else(ResolvedThemeStyles::builtin_default);
    let modal_styles = active_theme
        .map(|t| ResolvedThemeStyles::from_theme_for_activity(t, use_nerd, ThemeActivity::Modals))
        .unwrap_or_else(ResolvedThemeStyles::builtin_default);
    let toast_styles = active_theme
        .map(|t| ResolvedThemeStyles::from_theme_for_activity(t, use_nerd, ThemeActivity::Toasts))
        .unwrap_or_else(ResolvedThemeStyles::builtin_default);

    let shortcuts_cfg = if shortcuts_path.exists() {
        load_shortcuts(&shortcuts_path).unwrap_or_default()
    } else {
        ShortcutsConfig::default()
    };

    let mut state = ShortcutEditorState::new(shortcuts_cfg);
    let mut active_modal = ActiveShortcutModal::None;
    let mut toast_rack = ToastRack::new();

    let requested_layout = cli_layout
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            app_config
                .settings
                .shortcutedit_layout
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .or_else(|| {
            active_theme
                .and_then(|t| t.shortcutedit_layout.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        });
    let layouts_dir = bashmenu_tui::active_layouts_config_dir();
    let (active_layout, layout_warn) = bashmenu_tui::load_named_shortcutedit_layout(
        requested_layout,
        layouts_dir.as_deref(),
        None,
    );
    state.layout = active_layout;
    if let Some(warn) = layout_warn {
        toast_rack.add(ToastNotification {
            title: Some("Layout Warning".to_string()),
            message: warn,
            severity: bashmenu_core::ToastSeverity::Warning,
            timeout_secs: 4.0,
        });
    }
    let mut guard = TerminalGuard::init()?;
    let mut need_redraw = true;
    let mut last_marquee_tick = std::time::Instant::now();
    let marquee_interval = Duration::from_millis(250);

    loop {
        if toast_rack.tick() {
            need_redraw = true;
        }

        let size = guard.terminal_mut().size()?;
        let area = Rect::new(0, 0, size.width, size.height);

        if need_redraw {
            guard.draw(|f| {
                render_shortcut_editor_screen(
                    f.area(),
                    &mut state,
                    &app_config,
                    &styles,
                    f.buffer_mut(),
                );
                match &mut active_modal {
                    ActiveShortcutModal::None => {}
                    ActiveShortcutModal::Edit {
                        modal,
                        child_capture,
                        child_picker,
                        child_help,
                        ..
                    } => {
                        modal.render(f.area(), &modal_styles, f.buffer_mut());
                        if let Some(cap) = child_capture {
                            cap.render(f.area(), &modal_styles, f.buffer_mut());
                        } else if let Some(picker) = child_picker {
                            picker.render(f.area(), &modal_styles, f.buffer_mut());
                        } else if let Some(help) = child_help {
                            help.render(f.area(), &modal_styles, f.buffer_mut());
                        }
                    }
                    ActiveShortcutModal::CaptureStandalone(cap) => {
                        cap.render(f.area(), &modal_styles, f.buffer_mut());
                    }
                    ActiveShortcutModal::LeaderSettings {
                        modal,
                        child_capture,
                    } => {
                        modal.render(f.area(), &modal_styles, f.buffer_mut());
                        if let Some(cap) = child_capture {
                            cap.render(f.area(), &modal_styles, f.buffer_mut());
                        }
                    }
                    ActiveShortcutModal::ConfirmDelete(modal)
                    | ActiveShortcutModal::ConfirmExit(modal) => {
                        modal.render(f.area(), &modal_styles, f.buffer_mut());
                    }
                    ActiveShortcutModal::Help(modal) => {
                        modal.render(f.area(), &modal_styles, f.buffer_mut());
                    }
                }
                toast_rack.render(f.area(), &toast_styles, f.buffer_mut());
            })?;
            need_redraw = false;
        }

        let help_items = [
            "[F1] Help",
            "[a] Add",
            "[e/ENTER] Edit",
            "[c/F2] Capture Key",
            "[l] Leader Key",
            "[SPACE] On/Off",
            "[d] Delete",
            "[m/M] Move",
            "[Ctrl+P] Macros",
            "[s/Ctrl+S] Save",
            "[ESC/q] Exit",
        ];
        let inner_w = area.width.saturating_sub(4) as usize;

        if !bashmenu_tui::poll_event(Duration::from_millis(50))? {
            let has_hidden = has_hidden_gutter_text(&help_items, inner_w, 2);
            if matches!(active_modal, ActiveShortcutModal::None)
                && state
                    .gutter_hover
                    .check_hover_timeout(has_hidden && area.height >= 8)
            {
                need_redraw = true;
            }
            if last_marquee_tick.elapsed() >= marquee_interval {
                let ticked = match &mut active_modal {
                    ActiveShortcutModal::Help(modal) => modal.tick_marquee(),
                    ActiveShortcutModal::Edit {
                        child_help: Some(modal),
                        ..
                    } => modal.tick_marquee(),
                    _ => false,
                };
                if ticked {
                    need_redraw = true;
                }
                last_marquee_tick = std::time::Instant::now();
            }
            continue;
        }
        let ev = bashmenu_tui::read_event()?;
        if let Event::Key(k) = &ev {
            if k.kind == crossterm::event::KeyEventKind::Release {
                continue;
            }
            state.gutter_hover.handle_interaction();
        }
        if let Event::Mouse(m) = &ev {
            if m.kind == MouseEventKind::Moved {
                if bashmenu_tui::tty_mouse::is_active() {
                    need_redraw = true;
                }
                let gutter_y = area.height.saturating_sub(4);
                let in_gutter = m.row >= gutter_y && m.row < area.height;
                let has_hidden =
                    has_hidden_gutter_text(&help_items, inner_w, 2) && area.height >= 8;
                if matches!(active_modal, ActiveShortcutModal::None)
                    && state.gutter_hover.handle_mouse_move(
                        m.column,
                        m.row,
                        in_gutter && has_hidden,
                    )
                {
                    need_redraw = true;
                }
                continue;
            }
            state.gutter_hover.handle_interaction();
            if m.kind == MouseEventKind::Down(MouseButton::Left)
                && toast_rack.handle_mouse(m.column, m.row)
            {
                need_redraw = true;
                continue;
            }
        }
        need_redraw = true;

        match &mut active_modal {
            ActiveShortcutModal::Help(modal) => {
                let dismiss = match ev {
                    Event::Key(k) => modal.handle_key(k.code),
                    Event::Mouse(m) => modal.handle_mouse(m, area),
                    _ => false,
                };
                if dismiss {
                    active_modal = ActiveShortcutModal::None;
                }
            }
            ActiveShortcutModal::ConfirmDelete(modal) => {
                let choice = match ev {
                    Event::Key(k) => modal.handle_key(k.code),
                    Event::Mouse(m) => modal.handle_mouse(m, area),
                    _ => None,
                };
                if let Some(c) = choice {
                    if c == ConfirmChoice::Yes {
                        if let Some(removed) = state.delete_selected() {
                            toast_rack.add(ToastNotification::new(
                                format!("Deleted shortcut '{}'", removed.description),
                                Some("Shortcut Deleted".to_string()),
                                2.5,
                            ));
                        }
                    }
                    active_modal = ActiveShortcutModal::None;
                }
            }
            ActiveShortcutModal::ConfirmExit(modal) => {
                let choice = match ev {
                    Event::Key(k) => modal.handle_key(k.code),
                    Event::Mouse(m) => modal.handle_mouse(m, area),
                    _ => None,
                };
                if let Some(c) = choice {
                    match c {
                        ConfirmChoice::Yes => {
                            match save_shortcuts(&shortcuts_path, &state.config) {
                                Ok(()) => break,
                                Err(e) => {
                                    toast_rack.add(ToastNotification::new(
                                        format!("Save failed: {}", e),
                                        Some("Error".to_string()),
                                        4.0,
                                    ));
                                    active_modal = ActiveShortcutModal::None;
                                }
                            }
                        }
                        ConfirmChoice::No => break,
                        ConfirmChoice::Cancel => {
                            active_modal = ActiveShortcutModal::None;
                        }
                    }
                }
            }
            ActiveShortcutModal::CaptureStandalone(cap) => {
                let choice = match ev {
                    Event::Key(k) => cap.handle_key(k),
                    Event::Mouse(m) => cap.handle_mouse(m, area),
                    _ => None,
                };
                if let Some(res) = choice {
                    if let Some(new_key) = res {
                        if let Some(entry) = state.selected_entry_mut() {
                            entry.key = new_key.clone();
                            state.dirty = true;
                            toast_rack.add(ToastNotification::new(
                                format!("Updated key binding to '{}'", new_key),
                                Some("Key Captured".to_string()),
                                2.5,
                            ));
                        }
                    }
                    active_modal = ActiveShortcutModal::None;
                }
            }
            ActiveShortcutModal::LeaderSettings {
                modal,
                child_capture,
            } => {
                if let Some(cap) = child_capture {
                    let choice = match ev {
                        Event::Key(k) => cap.handle_key(k),
                        Event::Mouse(m) => cap.handle_mouse(m, area),
                        _ => None,
                    };
                    if let Some(res) = choice {
                        if let Some(new_ldr) = res {
                            modal.key_input.set_text(&new_ldr);
                            modal.error_msg = None;
                        }
                        *child_capture = None;
                    }
                    continue;
                }

                if let Event::Mouse(m) = ev {
                    match modal.handle_mouse(m, area) {
                        LeaderSettingsAction::CaptureKey => {
                            *child_capture = Some(KeyCaptureModal::new(
                                &modal.key_input.as_string(),
                                &modal.key_input.as_string(),
                                true,
                            ));
                        }
                        LeaderSettingsAction::Cancel => {
                            active_modal = ActiveShortcutModal::None;
                        }
                        LeaderSettingsAction::Save => {
                            match validate_key_spec(&modal.key_input.as_string(), true) {
                                Ok(valid_ldr) => {
                                    let timeout = modal
                                        .timeout_input
                                        .as_string()
                                        .trim()
                                        .parse::<u64>()
                                        .unwrap_or(1500);
                                    state.config.leader_key = valid_ldr.clone();
                                    state.config.leader_timeout_ms = timeout;
                                    state.config.show_leader_hint = modal.show_hint;
                                    state.dirty = true;
                                    toast_rack.add(ToastNotification::new(
                                        format!(
                                            "Leader key set to '{}' ({}ms)",
                                            valid_ldr, timeout
                                        ),
                                        Some("Leader Settings Updated".to_string()),
                                        2.5,
                                    ));
                                    active_modal = ActiveShortcutModal::None;
                                }
                                Err(err) => {
                                    modal.error_msg = Some(err);
                                }
                            }
                        }
                        LeaderSettingsAction::None => {}
                    }
                    continue;
                }

                if let Event::Key(k) = ev {
                    if k.modifiers.contains(KeyModifiers::CONTROL)
                        && matches!(k.code, KeyCode::Char('k') | KeyCode::Char('K'))
                    {
                        *child_capture = Some(KeyCaptureModal::new(
                            &modal.key_input.as_string(),
                            &modal.key_input.as_string(),
                            true,
                        ));
                        continue;
                    }
                    match k.code {
                        KeyCode::Esc => {
                            active_modal = ActiveShortcutModal::None;
                        }
                        KeyCode::Tab | KeyCode::Down => {
                            modal.focus_idx = (modal.focus_idx + 1) % 6;
                        }
                        KeyCode::BackTab | KeyCode::Up => {
                            modal.focus_idx = (modal.focus_idx + 5) % 6;
                        }
                        KeyCode::Char(' ') if modal.focus_idx == 3 => {
                            modal.show_hint = !modal.show_hint;
                        }
                        KeyCode::Enter => match modal.focus_idx {
                            1 => {
                                *child_capture = Some(KeyCaptureModal::new(
                                    &modal.key_input.as_string(),
                                    &modal.key_input.as_string(),
                                    true,
                                ));
                            }
                            3 => {
                                modal.show_hint = !modal.show_hint;
                            }
                            5 => {
                                active_modal = ActiveShortcutModal::None;
                            }
                            0 | 2 | 4 => {
                                match validate_key_spec(&modal.key_input.as_string(), true) {
                                    Ok(valid_ldr) => {
                                        let timeout = modal
                                            .timeout_input
                                            .as_string()
                                            .trim()
                                            .parse::<u64>()
                                            .unwrap_or(1500);
                                        state.config.leader_key = valid_ldr.clone();
                                        state.config.leader_timeout_ms = timeout;
                                        state.config.show_leader_hint = modal.show_hint;
                                        state.dirty = true;
                                        toast_rack.add(ToastNotification::new(
                                            format!(
                                                "Leader key set to '{}' ({}ms)",
                                                valid_ldr, timeout
                                            ),
                                            Some("Leader Settings Updated".to_string()),
                                            2.5,
                                        ));
                                        active_modal = ActiveShortcutModal::None;
                                    }
                                    Err(err) => {
                                        modal.error_msg = Some(err);
                                    }
                                }
                            }
                            _ => {}
                        },
                        _ => {
                            if modal.focus_idx == 0 {
                                let _ = modal
                                    .key_input
                                    .handle_key_with_modifiers(k.code, k.modifiers);
                            } else if modal.focus_idx == 2 {
                                let _ = modal
                                    .timeout_input
                                    .handle_key_with_modifiers(k.code, k.modifiers);
                            }
                        }
                    }
                }
            }
            ActiveShortcutModal::Edit {
                modal,
                is_new,
                child_capture,
                child_picker,
                child_help,
            } => {
                if let Some(help) = child_help {
                    let dismiss = match ev {
                        Event::Key(k) => help.handle_key(k.code),
                        Event::Mouse(m) => help.handle_mouse(m, area),
                        _ => false,
                    };
                    if dismiss {
                        *child_help = None;
                    }
                    continue;
                }
                if let Some(picker) = child_picker {
                    let chosen = match ev {
                        Event::Key(k) => picker.handle_key(k.code),
                        Event::Mouse(m) => picker.handle_mouse(m, area),
                        _ => None,
                    };
                    if let Some(opt_path) = chosen {
                        if let Some(p) = opt_path {
                            modal.target_input.set_text(&p.to_string_lossy());
                        }
                        *child_picker = None;
                    }
                    continue;
                }
                if let Some(cap) = child_capture {
                    let choice = match ev {
                        Event::Key(k) => cap.handle_key(k),
                        Event::Mouse(m) => cap.handle_mouse(m, area),
                        _ => None,
                    };
                    if let Some(res) = choice {
                        if let Some(new_key) = res {
                            modal.set_captured_key(&new_key);
                        }
                        *child_capture = None;
                    }
                    continue;
                }

                if let Event::Mouse(m) = ev {
                    match modal.handle_mouse(m, area) {
                        ShortcutEditAction::ShowMacros => {
                            let ph_ctx =
                                MacroContext::new(&app_config).with_allow_command_macros(false);
                            let ph_text = render_placeholder_help_text(&ph_ctx);
                            *child_help = Some(
                                HelpModal::new(t!("bashedit.placeholders_title"), &ph_text)
                                    .with_value_marquee(true),
                            );
                        }
                        ShortcutEditAction::CaptureKey => {
                            *child_capture = Some(KeyCaptureModal::new(
                                &modal.composed_key(),
                                &state.config.leader_key,
                                false,
                            ));
                        }
                        ShortcutEditAction::BrowseScript => {
                            let start =
                                std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
                            *child_picker = Some(FilePickerModal::new(
                                "Select Target File or Script",
                                &start,
                                false,
                            ));
                        }
                        ShortcutEditAction::Cancel => {
                            if *is_new {
                                state.delete_selected();
                            }
                            active_modal = ActiveShortcutModal::None;
                        }
                        ShortcutEditAction::Save => {
                            let orig = state.selected_entry().cloned().unwrap_or_default();
                            match modal.build_entry(&orig) {
                                Ok(built) => {
                                    if let Some(slot) = state.selected_entry_mut() {
                                        *slot = built;
                                        state.dirty = true;
                                    }
                                    active_modal = ActiveShortcutModal::None;
                                }
                                Err(err) => {
                                    modal.error_msg = Some(err);
                                }
                            }
                        }
                        ShortcutEditAction::None => {}
                    }
                    continue;
                }

                if let Event::Key(k) = ev {
                    if k.modifiers.contains(KeyModifiers::CONTROL)
                        && matches!(k.code, KeyCode::Char('p') | KeyCode::Char('P'))
                    {
                        let ph_ctx =
                            MacroContext::new(&app_config).with_allow_command_macros(false);
                        let ph_text = render_placeholder_help_text(&ph_ctx);
                        *child_help = Some(
                            HelpModal::new("BashMenu Placeholders & Macros", &ph_text)
                                .with_value_marquee(true),
                        );
                        continue;
                    }
                    if k.code == KeyCode::F(2)
                        || (k.modifiers.contains(KeyModifiers::CONTROL)
                            && matches!(k.code, KeyCode::Char('k') | KeyCode::Char('K')))
                    {
                        *child_capture = Some(KeyCaptureModal::new(
                            &modal.composed_key(),
                            &state.config.leader_key,
                            false,
                        ));
                        continue;
                    }
                    if k.modifiers.contains(KeyModifiers::CONTROL)
                        && matches!(k.code, KeyCode::Char('s') | KeyCode::Char('S'))
                    {
                        let orig = state.selected_entry().cloned().unwrap_or_default();
                        match modal.build_entry(&orig) {
                            Ok(built) => {
                                if let Some(slot) = state.selected_entry_mut() {
                                    *slot = built;
                                    state.dirty = true;
                                }
                                active_modal = ActiveShortcutModal::None;
                            }
                            Err(err) => {
                                modal.error_msg = Some(err);
                            }
                        }
                        continue;
                    }

                    // Field focus index map:
                    // 0 = description, 1 = key_input, 2 = capture_btn, 3 = use_leader,
                    // 4 = item_type, 5 = builtin_action / target_input, 6 = browse_btn,
                    // 7 = execution_mode, 8 = window_percent, 9 = quiet, 10 = alt_buffer,
                    // 11 = enabled, 12 = show_in_gutter, 13 = Save, 14 = Cancel
                    match k.code {
                        KeyCode::Esc => {
                            // Cancel edits: if this was a freshly added item, discard it from state
                            if *is_new {
                                state.delete_selected();
                            }
                            active_modal = ActiveShortcutModal::None;
                        }
                        KeyCode::Tab | KeyCode::Down => {
                            modal.focus_next();
                        }
                        KeyCode::BackTab | KeyCode::Up => {
                            modal.focus_prev();
                        }
                        KeyCode::Left if modal.focus_idx == 4 => {
                            modal.item_type_idx = (modal.item_type_idx + SHORTCUT_TYPES.len() - 1)
                                % SHORTCUT_TYPES.len();
                        }
                        KeyCode::Right | KeyCode::Char(' ') if modal.focus_idx == 4 => {
                            modal.item_type_idx = (modal.item_type_idx + 1) % SHORTCUT_TYPES.len();
                        }
                        KeyCode::Left if modal.focus_idx == 5 && modal.is_builtin() => {
                            let len = bashmenu_core::BUILTIN_ACTIONS.len();
                            modal.builtin_action_idx = (modal.builtin_action_idx + len - 1) % len;
                        }
                        KeyCode::Right | KeyCode::Char(' ')
                            if modal.focus_idx == 5 && modal.is_builtin() =>
                        {
                            let len = bashmenu_core::BUILTIN_ACTIONS.len();
                            modal.builtin_action_idx = (modal.builtin_action_idx + 1) % len;
                        }
                        KeyCode::Left if modal.focus_idx == 7 => {
                            modal.execution_mode = match modal.execution_mode {
                                ExecutionMode::Console => ExecutionMode::Interactive,
                                ExecutionMode::KittyConsole => ExecutionMode::Console,
                                ExecutionMode::Streaming => ExecutionMode::KittyConsole,
                                ExecutionMode::Interactive => ExecutionMode::Streaming,
                            };
                        }
                        KeyCode::Right | KeyCode::Char(' ') if modal.focus_idx == 7 => {
                            modal.execution_mode = match modal.execution_mode {
                                ExecutionMode::Console => ExecutionMode::KittyConsole,
                                ExecutionMode::KittyConsole => ExecutionMode::Streaming,
                                ExecutionMode::Streaming => ExecutionMode::Interactive,
                                ExecutionMode::Interactive => ExecutionMode::Console,
                            };
                        }
                        KeyCode::Char(' ') if modal.focus_idx == 3 => {
                            modal.use_leader = !modal.use_leader;
                        }
                        KeyCode::Char(' ') if modal.focus_idx == 9 => {
                            modal.quiet = !modal.quiet;
                        }
                        KeyCode::Char(' ') if modal.focus_idx == 10 => {
                            modal.alt_buffer = !modal.alt_buffer;
                        }
                        KeyCode::Char(' ') if modal.focus_idx == 11 => {
                            modal.enabled = !modal.enabled;
                        }
                        KeyCode::Char(' ') if modal.focus_idx == 12 => {
                            modal.show_in_gutter = !modal.show_in_gutter;
                        }
                        KeyCode::Enter => match modal.focus_idx {
                            2 => {
                                *child_capture = Some(KeyCaptureModal::new(
                                    &modal.composed_key(),
                                    &state.config.leader_key,
                                    false,
                                ));
                            }
                            3 => {
                                modal.use_leader = !modal.use_leader;
                            }
                            4 => {
                                modal.item_type_idx =
                                    (modal.item_type_idx + 1) % SHORTCUT_TYPES.len();
                            }
                            5 if modal.is_builtin() => {
                                let len = bashmenu_core::BUILTIN_ACTIONS.len();
                                modal.builtin_action_idx = (modal.builtin_action_idx + 1) % len;
                            }
                            6 => {
                                let start =
                                    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
                                *child_picker = Some(FilePickerModal::new(
                                    "Select Target File or Script",
                                    &start,
                                    false,
                                ));
                            }
                            7 => {
                                modal.execution_mode = match modal.execution_mode {
                                    ExecutionMode::Console => ExecutionMode::KittyConsole,
                                    ExecutionMode::KittyConsole => ExecutionMode::Streaming,
                                    ExecutionMode::Streaming => ExecutionMode::Interactive,
                                    ExecutionMode::Interactive => ExecutionMode::Console,
                                };
                            }
                            9 => modal.quiet = !modal.quiet,
                            10 => modal.alt_buffer = !modal.alt_buffer,
                            11 => modal.enabled = !modal.enabled,
                            12 => modal.show_in_gutter = !modal.show_in_gutter,
                            14 => {
                                if *is_new {
                                    state.delete_selected();
                                }
                                active_modal = ActiveShortcutModal::None;
                            }
                            0 | 1 | 5 | 8 | 13 => {
                                let orig = state.selected_entry().cloned().unwrap_or_default();
                                match modal.build_entry(&orig) {
                                    Ok(built) => {
                                        if let Some(slot) = state.selected_entry_mut() {
                                            *slot = built;
                                            state.dirty = true;
                                        }
                                        active_modal = ActiveShortcutModal::None;
                                    }
                                    Err(err) => {
                                        modal.error_msg = Some(err);
                                    }
                                }
                            }
                            _ => {}
                        },
                        _ => match modal.focus_idx {
                            0 => {
                                let _ = modal
                                    .description
                                    .handle_key_with_modifiers(k.code, k.modifiers);
                            }
                            1 => {
                                let _ = modal
                                    .key_input
                                    .handle_key_with_modifiers(k.code, k.modifiers);
                            }
                            5 if !modal.is_builtin() => {
                                let _ = modal
                                    .target_input
                                    .handle_key_with_modifiers(k.code, k.modifiers);
                            }
                            8 => {
                                let _ = modal
                                    .window_percent
                                    .handle_key_with_modifiers(k.code, k.modifiers);
                            }
                            _ => {}
                        },
                    }
                }
            }
            ActiveShortcutModal::None => match ev {
                Event::Key(k) => {
                    if k.modifiers.contains(KeyModifiers::CONTROL) {
                        match k.code {
                            KeyCode::Char('s') | KeyCode::Char('S') => {
                                match save_shortcuts(&shortcuts_path, &state.config) {
                                    Ok(()) => {
                                        state.dirty = false;
                                        toast_rack.add(ToastNotification::new(
                                            format!("Saved {}", shortcuts_path.display()),
                                            Some("Shortcuts Saved".to_string()),
                                            2.5,
                                        ));
                                    }
                                    Err(e) => {
                                        toast_rack.add(ToastNotification::new(
                                            format!("Save failed: {}", e),
                                            Some("Error".to_string()),
                                            4.0,
                                        ));
                                    }
                                }
                                continue;
                            }
                            KeyCode::Char('p') | KeyCode::Char('P') => {
                                let ph_ctx =
                                    MacroContext::new(&app_config).with_allow_command_macros(false);
                                let ph_text = render_placeholder_help_text(&ph_ctx);
                                active_modal = ActiveShortcutModal::Help(
                                    HelpModal::new(t!("bashedit.placeholders_title"), &ph_text)
                                        .with_value_marquee(true),
                                );
                                continue;
                            }
                            _ => {}
                        }
                    }

                    match k.code {
                        KeyCode::Up | KeyCode::Char('k')
                            if !k.modifiers.contains(KeyModifiers::SHIFT) =>
                        {
                            state.move_up();
                        }
                        KeyCode::Down | KeyCode::Char('j') => {
                            state.move_down();
                        }
                        // [Home] / [End] Jump to first / last item
                        KeyCode::Home => {
                            state.selected_idx = 0;
                        }
                        KeyCode::End => {
                            if !state.config.shortcuts.is_empty() {
                                state.selected_idx = state.config.shortcuts.len() - 1;
                            }
                        }
                        // [a] / [Insert] Add new shortcut entry
                        KeyCode::Char('a') | KeyCode::Char('A') | KeyCode::Insert => {
                            // New entries start as `<leader> x` chords; keep them out of the
                            // help gutter by default until the user explicitly opts in.
                            let new_entry = ShortcutEntry {
                                show_in_gutter: false,
                                ..Default::default()
                            };
                            state.add_shortcut(new_entry.clone());
                            active_modal = ActiveShortcutModal::Edit {
                                modal: Box::new(ShortcutEditModal::from_entry(&new_entry)),
                                is_new: true,
                                child_capture: None,
                                child_picker: None,
                                child_help: None,
                            };
                        }
                        // [e] / [Enter] Edit currently selected shortcut
                        KeyCode::Enter | KeyCode::Char('e') | KeyCode::Char('E') => {
                            if let Some(entry) = state.selected_entry() {
                                active_modal = ActiveShortcutModal::Edit {
                                    modal: Box::new(ShortcutEditModal::from_entry(entry)),
                                    is_new: false,
                                    child_capture: None,
                                    child_picker: None,
                                    child_help: None,
                                };
                            }
                        }
                        // [c] / [F2] Quick-capture shortcut key chord for current item
                        KeyCode::Char('c') | KeyCode::Char('C') | KeyCode::F(2) => {
                            if let Some(entry) = state.selected_entry() {
                                active_modal =
                                    ActiveShortcutModal::CaptureStandalone(KeyCaptureModal::new(
                                        &entry.key,
                                        &state.config.leader_key,
                                        false,
                                    ));
                            }
                        }
                        // [l] Global leader key settings modal
                        KeyCode::Char('l') | KeyCode::Char('L') => {
                            active_modal = ActiveShortcutModal::LeaderSettings {
                                modal: LeaderSettingsModal::new(&state.config),
                                child_capture: None,
                            };
                        }
                        // [Space] Toggle enable / disable on selected shortcut
                        KeyCode::Char(' ') => {
                            state.toggle_selected();
                        }
                        // [d] / [Delete] Delete selected shortcut (prompts confirmation)
                        KeyCode::Char('d') | KeyCode::Char('D') | KeyCode::Delete => {
                            if let Some(entry) = state.selected_entry() {
                                active_modal =
                                    ActiveShortcutModal::ConfirmDelete(ConfirmModal::new(
                                        t!("menuedit.delete_shortcut_title"),
                                        t!(
                                            "menuedit.delete_shortcut_confirm",
                                            desc => &entry.resolved_description(),
                                            key => &entry.key
                                        ),
                                    ));
                            }
                        }
                        // [m] Move shortcut item down
                        KeyCode::Char('m') => {
                            state.move_item_down();
                        }
                        // [M] Move shortcut item up
                        KeyCode::Char('M') => {
                            state.move_item_up();
                        }
                        // [s] Save shortcuts to disk
                        KeyCode::Char('s') | KeyCode::Char('S') => {
                            match save_shortcuts(&shortcuts_path, &state.config) {
                                Ok(()) => {
                                    state.dirty = false;
                                    toast_rack.add(ToastNotification::new(
                                        format!("Saved {}", shortcuts_path.display()),
                                        Some("Shortcuts Saved".to_string()),
                                        2.5,
                                    ));
                                }
                                Err(e) => {
                                    toast_rack.add(ToastNotification::new(
                                        format!("Save failed: {}", e),
                                        Some("Error".to_string()),
                                        4.0,
                                    ));
                                }
                            }
                        }
                        // [F1] / [?] ShortcutEdit Markdown documentation in bmpager
                        KeyCode::F(1) | KeyCode::Char('?') => {
                            if !bashmenu_tui::open_tool_doc_in_bmpager(
                                &mut guard,
                                "shortcutedit.md",
                                Some(app_config.theme.as_str()),
                            ) {
                                let doc = bashmenu_core::load_tool_doc_markdown("shortcutedit.md");
                                active_modal = ActiveShortcutModal::Help(HelpModal::new(
                                    "ShortcutEdit Documentation",
                                    &doc,
                                ));
                            }
                        }
                        // [Esc] / [q] Quit application (prompts confirmation if unsaved changes exist)
                        KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') => {
                            if state.dirty {
                                active_modal = ActiveShortcutModal::ConfirmExit(
                                    ConfirmModal::new(
                                        t!("common.dialogs.unsaved_changes_title"),
                                        t!("common.dialogs.unsaved_changes_msg"),
                                    )
                                    .with_default_cancel(),
                                );
                            } else {
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                Event::Mouse(m) if m.kind == MouseEventKind::Down(MouseButton::Left) => {
                    let lr = state.last_list_rect;
                    if m.column >= lr.x
                        && m.column < lr.x + lr.width
                        && m.row >= lr.y
                        && m.row < lr.y + lr.height
                    {
                        let clicked_idx = state.scroll_offset + (m.row - lr.y) as usize;
                        if clicked_idx < state.config.shortcuts.len() {
                            if state.selected_idx == clicked_idx {
                                if let Some(entry) = state.selected_entry() {
                                    active_modal = ActiveShortcutModal::Edit {
                                        modal: Box::new(ShortcutEditModal::from_entry(entry)),
                                        is_new: false,
                                        child_capture: None,
                                        child_picker: None,
                                        child_help: None,
                                    };
                                }
                            } else {
                                state.selected_idx = clicked_idx;
                            }
                        }
                    }
                }
                _ => {}
            },
        }
    }

    Ok(())
}

/// Renders the complete shortcut editor screen 100% from its active HTML
/// layout template (including nested tables and any extra HTML elements).
pub fn render_shortcut_editor_screen(
    area: Rect,
    state: &mut ShortcutEditorState,
    app_config: &BashMenuConfig,
    styles: &ResolvedThemeStyles,
    buf: &mut Buffer,
) {
    if area.width < 20 || area.height < 8 {
        return;
    }

    let base_bg = styles.background;
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            buf[(x, y)]
                .set_symbol(" ")
                .set_style(Style::default().bg(styles.background));
        }
    }

    let help_raw = "[F1] Help | [a] Add | [e/ENTER] Edit | [c/F2] Capture Key | [l] Leader Key | [SPACE] On/Off | [d] Delete | [m/M] Move | [Ctrl+P] Macros | [s/Ctrl+S] Save | [ESC/q] Exit";
    let help_items: Vec<&str> = help_raw.split(" | ").collect();
    let locale_dir = bashmenu_core::active_locale_dir();

    // Probe normal footer width so hover expansion adapts to the solved footer rect
    let probe_geom =
        bashmenu_tui::solve_shortcutedit_layout(area, &state.layout, locale_dir, 2, false);
    let footer_avail_w = probe_geom
        .footer_rect
        .map_or(area.width.saturating_sub(4), |fr| {
            fr.width.saturating_sub(4)
        }) as usize;
    let normal_lines = wrap_spread_help_gutter_layout(&help_items, footer_avail_w.max(1), 2);
    let normal_h = normal_lines.len().max(1) as u16;
    let has_hidden = has_hidden_gutter_text(&help_items, footer_avail_w.max(1), 2);
    let is_expanded = state.gutter_hover.is_expanded() && has_hidden && area.height >= 8;

    let geom = bashmenu_tui::solve_shortcutedit_layout(
        area,
        &state.layout,
        locale_dir,
        normal_h,
        is_expanded,
    );

    // Optional outer window frame & shadow when body border != none
    if geom.body_shadow {
        bashmenu_tui::draw_box_drop_shadow(geom.window_rect, area, styles, buf);
    }
    if geom.body_border != bashmenu_tui::BorderSpec::None {
        use ratatui::widgets::{Block, BorderType, Borders, Widget};
        let btype = match geom.body_border {
            bashmenu_tui::BorderSpec::Double => BorderType::Double,
            bashmenu_tui::BorderSpec::Rounded => BorderType::Rounded,
            _ => BorderType::Plain,
        };
        let blk = Block::default()
            .borders(Borders::ALL)
            .border_type(btype)
            .border_style(Style::default().fg(styles.border).bg(base_bg))
            .style(Style::default().bg(base_bg));
        blk.render(geom.window_rect, buf);
    }

    let dirty_mark = if state.dirty { " *" } else { "" };
    let left_title = geom
        .shortcuts_title
        .clone()
        .unwrap_or_else(|| format!("Keyboard Shortcuts{}", dirty_mark));
    let right_title = geom
        .inspector_title
        .as_deref()
        .unwrap_or("Shortcut Inspector");

    let connected_classic = geom.body_border == bashmenu_tui::BorderSpec::None
        && geom.footer_border == bashmenu_tui::SectionBorder::Bottom
        && geom.shortcuts_rect.y == geom.inspector_rect.y
        && geom.shortcuts_rect.height == geom.inspector_rect.height
        && (geom.shortcuts_rect.x + geom.shortcuts_rect.width == geom.inspector_rect.x
            || geom.inspector_rect.x + geom.inspector_rect.width == geom.shortcuts_rect.x);

    // Draw shortcuts pane border
    let sc_rect = geom.shortcuts_rect;
    let insp_rect = geom.inspector_rect;
    if sc_rect.width >= 4 && sc_rect.height >= 3 {
        if connected_classic {
            let is_left = sc_rect.x <= insp_rect.x;
            draw_connected_panel(
                sc_rect,
                &left_title,
                if is_left { "├" } else { "└" },
                if is_left { "┘" } else { "┤" },
                styles,
                buf,
            );
        } else if geom.shortcuts_border != bashmenu_tui::SectionBorder::None {
            draw_connected_panel(sc_rect, &left_title, "└", "┘", styles, buf);
        }
    }

    // Draw inspector pane border
    if insp_rect.width >= 4 && insp_rect.height >= 3 {
        if connected_classic {
            let is_left = insp_rect.x < sc_rect.x;
            draw_connected_panel(
                insp_rect,
                right_title,
                if is_left { "├" } else { "└" },
                if is_left { "┘" } else { "┤" },
                styles,
                buf,
            );
        } else if geom.inspector_border != bashmenu_tui::SectionBorder::None {
            draw_connected_panel(insp_rect, right_title, "└", "┘", styles, buf);
        }
    }

    // Leader summary (standalone data-slot="leader" if present, else inline at top of shortcuts pane)
    let hdr_style = styles.shortcut_key.bg(base_bg).add_modifier(Modifier::BOLD);
    let hdr_text = format!(
        "Leader: [{}]  Timeout: {}ms  Hint: {}",
        state.config.leader_key,
        state.config.leader_timeout_ms,
        if state.config.show_leader_hint {
            "ON"
        } else {
            "OFF"
        }
    );

    let sc_bordered = geom.shortcuts_border != bashmenu_tui::SectionBorder::None;
    let sc_pad_x: u16 = if sc_bordered { 2 } else { 0 };
    let sc_inner_x = sc_rect.x.saturating_add(sc_pad_x);
    let sc_inner_w = sc_rect.width.saturating_sub(sc_pad_x.saturating_mul(2));

    let (list_start_y, list_avail_rows) = if let Some(l_rect) = geom.leader_rect {
        let clipped_hdr: String = hdr_text.chars().take(l_rect.width as usize).collect();
        buf.set_string(l_rect.x, l_rect.y, &clipped_hdr, hdr_style);
        let sy = sc_rect.y.saturating_add(if sc_bordered { 2 } else { 0 });
        let avail = sc_rect
            .height
            .saturating_sub(if sc_bordered { 4 } else { 0 }) as usize;
        (sy, avail)
    } else {
        let hdr_y = sc_rect.y.saturating_add(if sc_bordered { 2 } else { 0 });
        if sc_inner_w > 0 && hdr_y < sc_rect.y + sc_rect.height {
            let clipped_hdr: String = hdr_text.chars().take(sc_inner_w as usize).collect();
            buf.set_string(sc_inner_x, hdr_y, &clipped_hdr, hdr_style);
        }
        let sep_y = hdr_y.saturating_add(1);
        if sc_inner_w > 0 && sep_y < sc_rect.y + sc_rect.height {
            let sep = "─".repeat(sc_inner_w as usize);
            buf.set_string(sc_inner_x, sep_y, &sep, styles.divider.bg(base_bg));
        }
        let sy = sc_rect.y.saturating_add(if sc_bordered { 4 } else { 2 });
        let avail = sc_rect
            .height
            .saturating_sub(if sc_bordered { 6 } else { 2 }) as usize;
        (sy, avail)
    };

    state.last_list_rect = Rect::new(sc_inner_x, list_start_y, sc_inner_w, list_avail_rows as u16);

    let sc_text_style =
        bashmenu_tui::resolve_layout_token(styles, geom.shortcuts_token.as_deref()).bg(base_bg);
    let sc_active_style = bashmenu_tui::resolve_layout_token(
        styles,
        geom.shortcuts_active_token.as_deref().or(Some("highlight")),
    );

    if list_avail_rows > 0 && sc_rect.width > 4 {
        if state.selected_idx < state.scroll_offset {
            state.scroll_offset = state.selected_idx;
        } else if state.selected_idx >= state.scroll_offset + list_avail_rows {
            state.scroll_offset = state.selected_idx + 1 - list_avail_rows;
        }

        let item_max_w = sc_rect
            .width
            .saturating_sub(if sc_bordered { 5 } else { 1 }) as usize;
        for (vis_i, idx) in (state.scroll_offset..state.config.shortcuts.len())
            .take(list_avail_rows)
            .enumerate()
        {
            let entry = &state.config.shortcuts[idx];
            let y = list_start_y + vis_i as u16;
            let is_sel = idx == state.selected_idx;

            let chk = if entry.enabled { "[x]" } else { "[ ]" };
            let key_disp = format!("[{}]", entry.normalized_key());
            let badge = entry.mode_badge();
            let row_text = format!(
                "{} {:<13} {} {}",
                chk,
                key_disp,
                badge,
                entry.resolved_description()
            );
            let mut clipped: String = row_text.chars().take(item_max_w).collect();
            let cur_w = visible_text_len(&clipped);
            if cur_w < item_max_w {
                clipped.push_str(&" ".repeat(item_max_w - cur_w));
            }

            let row_style = if is_sel {
                sc_active_style
            } else if !entry.enabled {
                styles.help_text.bg(base_bg)
            } else {
                sc_text_style
            };
            buf.set_string(sc_inner_x, y, &clipped, row_style);
            if !is_sel && entry.enabled && item_max_w > 4 {
                let key_col = format!("{:<13}", key_disp);
                let key_clipped: String =
                    key_col.chars().take(item_max_w.saturating_sub(4)).collect();
                buf.set_string(
                    sc_inner_x + 4,
                    y,
                    &key_clipped,
                    styles.key_color.bg(base_bg),
                );
            }
        }

        // Scrollbar 1 column inside right border when overflowing
        let total = state.config.shortcuts.len();
        if total > list_avail_rows && sc_rect.width >= 4 {
            let sb_x = sc_rect.x
                + sc_rect
                    .width
                    .saturating_sub(if sc_bordered { 2 } else { 1 });
            for r in 0..list_avail_rows {
                buf[(sb_x, list_start_y + r as u16)]
                    .set_symbol("│")
                    .set_style(styles.scrollbar.bg(base_bg).add_modifier(Modifier::DIM));
            }
            let thumb_pos = (state.selected_idx * list_avail_rows.saturating_sub(1))
                / total.saturating_sub(1).max(1);
            buf[(sb_x, list_start_y + thumb_pos as u16)]
                .set_symbol("█")
                .set_style(styles.scrollbar.bg(base_bg));
        }
    }

    // Inspector pane
    let insp_bordered = geom.inspector_border != bashmenu_tui::SectionBorder::None;
    let insp_avail_w = insp_rect
        .width
        .saturating_sub(if insp_bordered { 4 } else { 0 }) as usize;
    let insp_max_rows = insp_rect
        .height
        .saturating_sub(if insp_bordered { 3 } else { 0 }) as usize;
    if insp_avail_w > 0 && insp_max_rows > 0 {
        let insp_lines = format_shortcut_inspector(state, app_config, insp_avail_w);
        let insp_text_style =
            bashmenu_tui::resolve_layout_token(styles, geom.inspector_token.as_deref()).bg(base_bg);
        let insp_start_x = insp_rect
            .x
            .saturating_add(if insp_bordered { 2 } else { 0 });
        let insp_start_y = insp_rect
            .y
            .saturating_add(if insp_bordered { 2 } else { 0 });
        for (i, line) in insp_lines.iter().take(insp_max_rows).enumerate() {
            let y = insp_start_y + i as u16;
            let clipped: String = line.chars().take(insp_avail_w).collect();
            let st = if line.ends_with("Configuration") || line.ends_with("Properties") {
                styles.title.bg(base_bg).add_modifier(Modifier::BOLD)
            } else if line.starts_with('─') {
                styles.divider.bg(base_bg)
            } else {
                insp_text_style
            };
            buf.set_string(insp_start_x, y, &clipped, st);
        }
    }

    // Footer spread help gutter
    if let Some(foot_rect) = geom.footer_rect {
        let b_style = Style::default().fg(styles.border).bg(base_bg);
        let foot_style = bashmenu_tui::resolve_layout_token(
            styles,
            geom.footer_token.as_deref().or(Some("help_text")),
        )
        .bg(base_bg);

        let has_bot_border = geom.footer_border == bashmenu_tui::SectionBorder::Bottom;
        let text_rows = if has_bot_border {
            foot_rect.height.saturating_sub(1)
        } else {
            foot_rect.height
        } as usize;
        let inner_w = foot_rect
            .width
            .saturating_sub(if has_bot_border { 4 } else { 0 }) as usize;
        let gutter_lines =
            wrap_spread_help_gutter_layout(&help_items, inner_w.max(1), text_rows.max(1));

        let bot_y = foot_rect.y + foot_rect.height.saturating_sub(1);
        if has_bot_border && foot_rect.width >= 2 {
            for y in foot_rect.y..bot_y {
                buf.set_string(foot_rect.x, y, "│", b_style);
                buf.set_string(foot_rect.x + foot_rect.width - 1, y, "│", b_style);
            }
            let bot_rule = format!(
                "└{}┘",
                "─".repeat(foot_rect.width.saturating_sub(2) as usize)
            );
            buf.set_string(foot_rect.x, bot_y, &bot_rule, b_style);
        }

        let gx = foot_rect
            .x
            .saturating_add(if has_bot_border { 2 } else { 0 });
        for (i, gline) in gutter_lines.iter().take(text_rows).enumerate() {
            let y = foot_rect.y + i as u16;
            buf.set_string(gx, y, &gline.0, foot_style);
        }
    }

    // Render every extra HTML element and nested leaf <td>
    bashmenu_tui::render_extra_layout_items_in_window(
        &geom.extra_items,
        geom.dir,
        Some(geom.window_rect),
        geom.body_border,
        styles,
        buf,
    );
}

/// Renders a bordered panel with connected title brackets (`┌─[ Title ]───`)
/// and optional bottom-left and bottom-right status text annotations.
fn draw_connected_panel(
    rect: Rect,
    title: &str,
    bot_left: &str,
    bot_right: &str,
    styles: &ResolvedThemeStyles,
    buf: &mut Buffer,
) {
    if rect.width < 4 || rect.height < 3 {
        return;
    }
    let base_bg = styles.background;
    let b_style = Style::default().fg(styles.border).bg(base_bg);
    let t_style = styles.title.bg(base_bg).add_modifier(Modifier::BOLD);

    let title_block = format!("[ {} ]", title);
    let inner_w = rect.width.saturating_sub(2) as usize;

    buf.set_string(rect.x, rect.y, "┌─", b_style);
    if inner_w > 2 {
        let clipped_title: String = title_block
            .chars()
            .take(inner_w.saturating_sub(1))
            .collect();
        let cw = visible_text_len(&clipped_title);
        buf.set_string(rect.x + 2, rect.y, &clipped_title, t_style);
        let rem = inner_w.saturating_sub(1 + cw);
        if rem > 0 {
            buf.set_string(rect.x + 2 + cw as u16, rect.y, "─".repeat(rem), b_style);
        }
    }
    buf.set_string(rect.x + rect.width - 1, rect.y, "┐", b_style);

    for y in (rect.y + 1)..(rect.y + rect.height - 1) {
        buf.set_string(rect.x, y, "│", b_style);
        buf.set_string(rect.x + rect.width - 1, y, "│", b_style);
    }

    let bot = format!("{}{}{}", bot_left, "─".repeat(inner_w), bot_right);
    buf.set_string(rect.x, rect.y + rect.height - 1, &bot, b_style);
}

/// Renders a single-line [`TextInput`] field with a visible cursor and selection highlight.
fn draw_input(
    buf: &mut Buffer,
    rect: Rect,
    input: &TextInput,
    styles: &ResolvedThemeStyles,
    focused: bool,
) {
    if rect.width == 0 {
        return;
    }
    let base = if focused {
        styles.input_box
    } else {
        styles.input_box_unfocused
    };
    let w = rect.width as usize;
    if !focused && styles.use_unfocused_input_brackets && w >= 2 {
        let inner_w = w - 2;
        let visible: String = input.chars.iter().take(inner_w).collect();
        let padded = format!("[{:<width$}]", visible, width = inner_w);
        buf.set_string(rect.x, rect.y, &padded, base);
        return;
    }
    let start = input.scroll_for_width(w);
    let sel = input.selection_range();
    let cursor_st = ResolvedThemeStyles::cursor_style_for(base);
    for col in 0..w {
        let idx = start + col;
        let ch = input.chars.get(idx).copied().unwrap_or(' ');
        let mut st = base;
        if sel.is_some_and(|(a, b)| idx >= a && idx < b) {
            st = styles.selection;
        }
        if focused && idx == input.cursor {
            st = cursor_st;
        }
        buf[(rect.x + col as u16, rect.y)]
            .set_symbol(&ch.to_string())
            .set_style(st);
    }
}

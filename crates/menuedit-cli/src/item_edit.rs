//! Modal editor for menu item properties and flags.
//!
//! Features dynamic divider and standard field layouts, 3-way execution mode
//! selection, live item and divider preview boxes, file browse triggers, and
//! full footer shortcut keys.

use bashmenu_core::{
    interpolate_placeholders, t, BashMenuConfig, MacroContext, MenuItem, MenuItemType,
};
use bashmenu_tui::{
    compute_modal_inner, is_close_button_clicked, split_label_brackets, strip_bbcode,
    visible_text_len, ResolvedThemeStyles,
};
use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};

pub use bashmenu_tui::TextInput;

/// Interactive Unicode multi-line text input state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MultiLineInput {
    /// 2D vector of rows, where each row is a vector of Unicode characters
    pub lines: Vec<Vec<char>>,
    /// Active cursor row index (0..lines.len())
    pub cursor_row: usize,
    /// Active cursor character column index within current line
    pub cursor_col: usize,
    /// Vertical scroll offset in lines for text area viewport
    pub scroll_row: usize,
    /// Selection anchor (row, col) when selecting text
    pub selection_anchor: Option<(usize, usize)>,
}

impl Default for MultiLineInput {
    /// Returns an empty multi-line text input buffer.
    fn default() -> Self {
        Self {
            lines: vec![Vec::new()],
            cursor_row: 0,
            cursor_col: 0,
            scroll_row: 0,
            selection_anchor: None,
        }
    }
}

impl MultiLineInput {
    /// Constructs a multi-line text input buffer initialized with the given string.
    pub fn new(s: &str) -> Self {
        let lines: Vec<Vec<char>> = if s.is_empty() {
            vec![Vec::new()]
        } else {
            let l: Vec<Vec<char>> = s.split('\n').map(|line| line.chars().collect()).collect();
            if l.is_empty() {
                vec![Vec::new()]
            } else {
                l
            }
        };
        Self {
            lines,
            cursor_row: 0,
            cursor_col: 0,
            scroll_row: 0,
            selection_anchor: None,
        }
    }

    /// Converts the 2D character lines back into a newline-separated String.
    pub fn as_string(&self) -> String {
        self.lines
            .iter()
            .map(|chars| chars.iter().collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Replaces the current text content with the provided string.
    pub fn set_text(&mut self, s: &str) {
        *self = Self::new(s);
    }

    /// Returns the total number of logical lines in the buffer.
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    /// Adjusts `scroll_row` so that `cursor_row` remains visible within `v_rows` vertical rows.
    pub fn ensure_cursor_visible(&mut self, v_rows: usize) {
        if self.cursor_row < self.scroll_row {
            self.scroll_row = self.cursor_row;
        } else if self.cursor_row >= self.scroll_row + v_rows && v_rows > 0 {
            self.scroll_row = self.cursor_row.saturating_sub(v_rows - 1);
        }
    }

    /// Moves cursor up by one line, clamping column to the new line's length.
    pub fn move_up(&mut self) -> bool {
        if self.cursor_row > 0 {
            self.cursor_row -= 1;
            let len = self.lines[self.cursor_row].len();
            if self.cursor_col > len {
                self.cursor_col = len;
            }
            true
        } else {
            false
        }
    }

    /// Moves cursor down by one line, clamping column to the new line's length.
    pub fn move_down(&mut self) -> bool {
        if self.cursor_row + 1 < self.lines.len() {
            self.cursor_row += 1;
            let len = self.lines[self.cursor_row].len();
            if self.cursor_col > len {
                self.cursor_col = len;
            }
            true
        } else {
            false
        }
    }

    /// Returns normalized selection boundaries `((start_row, start_col), (end_row, end_col))` if active.
    pub fn selection_range(&self) -> Option<((usize, usize), (usize, usize))> {
        let (ar, ac) = self.selection_anchor?;
        let (cr, cc) = (self.cursor_row, self.cursor_col);
        if (ar, ac) == (cr, cc) {
            return None;
        }
        if (ar, ac) < (cr, cc) {
            Some(((ar, ac), (cr, cc)))
        } else {
            Some(((cr, cc), (ar, ac)))
        }
    }

    /// Checks if a particular `(row, col)` position falls within the active selection range.
    pub fn is_pos_selected(&self, row: usize, col: usize) -> bool {
        if let Some((start, end)) = self.selection_range() {
            let pos = (row, col);
            pos >= start && pos < end
        } else {
            false
        }
    }

    /// Returns the text content encompassed by the current selection range.
    pub fn get_selected_text(&self) -> Option<String> {
        let (start, end) = self.selection_range()?;
        let (start_r, start_c) = start;
        let (end_r, end_c) = end;

        if start_r == end_r {
            if start_r < self.lines.len() {
                let line = &self.lines[start_r];
                let s = start_c.min(line.len());
                let e = end_c.min(line.len());
                return Some(line[s..e].iter().collect());
            }
            return None;
        }

        let mut result = Vec::new();
        for r in start_r..=end_r {
            if r >= self.lines.len() {
                break;
            }
            let line = &self.lines[r];
            if r == start_r {
                let s = start_c.min(line.len());
                result.push(line[s..].iter().collect::<String>());
            } else if r == end_r {
                let e = end_c.min(line.len());
                result.push(line[..e].iter().collect::<String>());
            } else {
                result.push(line.iter().collect::<String>());
            }
        }
        Some(result.join("\n"))
    }

    /// Deletes the currently selected text range and positions cursor at range start.
    pub fn delete_selection(&mut self) -> bool {
        let (start, end) = match self.selection_range() {
            Some(range) => range,
            None => {
                self.selection_anchor = None;
                return false;
            }
        };
        let (start_r, start_c) = start;
        let (end_r, end_c) = end;

        if start_r == end_r {
            if start_r < self.lines.len() {
                let s = start_c.min(self.lines[start_r].len());
                let e = end_c.min(self.lines[start_r].len());
                self.lines[start_r].drain(s..e);
            }
        } else {
            let mut prefix: Vec<char> = if start_r < self.lines.len() {
                let s = start_c.min(self.lines[start_r].len());
                self.lines[start_r][..s].to_vec()
            } else {
                Vec::new()
            };
            let suffix: Vec<char> = if end_r < self.lines.len() {
                let e = end_c.min(self.lines[end_r].len());
                self.lines[end_r][e..].to_vec()
            } else {
                Vec::new()
            };
            prefix.extend(suffix);

            let drain_end = (end_r + 1).min(self.lines.len());
            if start_r < drain_end {
                self.lines.drain(start_r..drain_end);
            }
            self.lines.insert(start_r, prefix);
        }

        if self.lines.is_empty() {
            self.lines.push(Vec::new());
        }

        self.cursor_row = start_r.min(self.lines.len().saturating_sub(1));
        self.cursor_col = start_c.min(self.lines[self.cursor_row].len());
        self.selection_anchor = None;
        true
    }

    /// Pastes text at the current cursor position, replacing active selection if any.
    pub fn paste_text(&mut self, text: &str) {
        self.delete_selection();
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        let paste_lines: Vec<&str> = normalized.split('\n').collect();
        if paste_lines.is_empty() {
            return;
        }

        if paste_lines.len() == 1 {
            let clean: Vec<char> = paste_lines[0].chars().filter(|c| *c != '\r').collect();
            if self.cursor_row >= self.lines.len() {
                self.lines.push(Vec::new());
                self.cursor_row = self.lines.len() - 1;
            }
            let len = self.lines[self.cursor_row].len();
            if self.cursor_col > len {
                self.cursor_col = len;
            }
            for (idx, ch) in clean.into_iter().enumerate() {
                self.lines[self.cursor_row].insert(self.cursor_col + idx, ch);
            }
            self.cursor_col += text.chars().filter(|c| *c != '\r' && *c != '\n').count();
        } else {
            if self.cursor_row >= self.lines.len() {
                self.lines.push(Vec::new());
                self.cursor_row = self.lines.len() - 1;
            }
            let line_len = self.lines[self.cursor_row].len();
            if self.cursor_col > line_len {
                self.cursor_col = line_len;
            }
            let remainder: Vec<char> = self.lines[self.cursor_row]
                .drain(self.cursor_col..)
                .collect();

            let first_clean: Vec<char> = paste_lines[0].chars().filter(|c| *c != '\r').collect();
            self.lines[self.cursor_row].extend(first_clean);

            for (i, p_line) in paste_lines[1..paste_lines.len() - 1].iter().enumerate() {
                let clean: Vec<char> = p_line.chars().filter(|c| *c != '\r').collect();
                self.lines.insert(self.cursor_row + 1 + i, clean);
            }

            let last_clean: Vec<char> = paste_lines
                .last()
                .copied()
                .unwrap_or("")
                .chars()
                .filter(|c| *c != '\r')
                .collect();
            let new_col = last_clean.len();
            let mut final_line = last_clean;
            final_line.extend(remainder);
            self.lines
                .insert(self.cursor_row + paste_lines.len() - 1, final_line);

            self.cursor_row += paste_lines.len() - 1;
            self.cursor_col = new_col;
        }
        self.selection_anchor = None;
    }

    /// Moves cursor left by one word boundary within current row.
    pub fn move_word_left(&mut self) {
        if self.cursor_row >= self.lines.len() {
            return;
        }
        let line = &self.lines[self.cursor_row];
        let mut col = self.cursor_col.min(line.len());
        while col > 0 && line[col - 1].is_whitespace() {
            col -= 1;
        }
        while col > 0 && !line[col - 1].is_whitespace() {
            col -= 1;
        }
        self.cursor_col = col;
    }

    /// Moves cursor right by one word boundary within current row.
    pub fn move_word_right(&mut self) {
        if self.cursor_row >= self.lines.len() {
            return;
        }
        let line = &self.lines[self.cursor_row];
        let mut col = self.cursor_col;
        while col < line.len() && !line[col].is_whitespace() {
            col += 1;
        }
        while col < line.len() && line[col].is_whitespace() {
            col += 1;
        }
        self.cursor_col = col;
    }

    /// Handles keyboard input with active modifiers (Shift selection, Ctrl commands).
    pub fn handle_key_with_modifiers(&mut self, code: KeyCode, modifiers: KeyModifiers) -> bool {
        let is_ctrl = modifiers.contains(KeyModifiers::CONTROL);
        let is_shift = modifiers.contains(KeyModifiers::SHIFT);

        if is_ctrl {
            match code {
                KeyCode::Char('a') | KeyCode::Char('A') => {
                    self.selection_anchor = Some((0, 0));
                    self.cursor_row = self.lines.len().saturating_sub(1);
                    self.cursor_col = self.lines.get(self.cursor_row).map_or(0, |l| l.len());
                    return true;
                }
                KeyCode::Char('c') | KeyCode::Char('C') => {
                    if let Some(snippet) = self.get_selected_text() {
                        bashmenu_tui::clipboard::set_clipboard_text(&snippet);
                    }
                    return true;
                }
                KeyCode::Char('x') | KeyCode::Char('X') => {
                    if let Some(snippet) = self.get_selected_text() {
                        bashmenu_tui::clipboard::set_clipboard_text(&snippet);
                        self.delete_selection();
                    }
                    return true;
                }
                KeyCode::Char('v') | KeyCode::Char('V') => {
                    if let Some(text) = bashmenu_tui::clipboard::get_clipboard_text() {
                        self.paste_text(&text);
                    }
                    return true;
                }
                KeyCode::Left => {
                    if is_shift {
                        if self.selection_anchor.is_none() {
                            self.selection_anchor = Some((self.cursor_row, self.cursor_col));
                        }
                    } else {
                        self.selection_anchor = None;
                    }
                    self.move_word_left();
                    return true;
                }
                KeyCode::Right => {
                    if is_shift {
                        if self.selection_anchor.is_none() {
                            self.selection_anchor = Some((self.cursor_row, self.cursor_col));
                        }
                    } else {
                        self.selection_anchor = None;
                    }
                    self.move_word_right();
                    return true;
                }
                KeyCode::Home => {
                    if is_shift {
                        if self.selection_anchor.is_none() {
                            self.selection_anchor = Some((self.cursor_row, self.cursor_col));
                        }
                    } else {
                        self.selection_anchor = None;
                    }
                    self.cursor_row = 0;
                    self.cursor_col = 0;
                    return true;
                }
                KeyCode::End => {
                    if is_shift {
                        if self.selection_anchor.is_none() {
                            self.selection_anchor = Some((self.cursor_row, self.cursor_col));
                        }
                    } else {
                        self.selection_anchor = None;
                    }
                    self.cursor_row = self.lines.len().saturating_sub(1);
                    self.cursor_col = self.lines.get(self.cursor_row).map_or(0, |l| l.len());
                    return true;
                }
                _ => {}
            }
        }

        match code {
            KeyCode::Left
            | KeyCode::Right
            | KeyCode::Up
            | KeyCode::Down
            | KeyCode::Home
            | KeyCode::End
            | KeyCode::PageUp
            | KeyCode::PageDown => {
                if is_shift {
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
            KeyCode::Char(c) => {
                self.delete_selection();
                if self.cursor_row >= self.lines.len() {
                    self.lines.push(Vec::new());
                    self.cursor_row = self.lines.len() - 1;
                }
                let line_len = self.lines[self.cursor_row].len();
                if self.cursor_col > line_len {
                    self.cursor_col = line_len;
                }
                self.lines[self.cursor_row].insert(self.cursor_col, c);
                self.cursor_col += 1;
                true
            }
            KeyCode::Enter => {
                self.delete_selection();
                if self.cursor_row >= self.lines.len() {
                    self.lines.push(Vec::new());
                    self.cursor_row = self.lines.len() - 1;
                }
                let line_len = self.lines[self.cursor_row].len();
                if self.cursor_col > line_len {
                    self.cursor_col = line_len;
                }
                let remainder: Vec<char> = self.lines[self.cursor_row]
                    .drain(self.cursor_col..)
                    .collect();
                self.lines.insert(self.cursor_row + 1, remainder);
                self.cursor_row += 1;
                self.cursor_col = 0;
                true
            }
            KeyCode::Backspace => {
                if self.delete_selection() {
                    true
                } else if self.cursor_col > 0 {
                    self.cursor_col -= 1;
                    if self.cursor_row < self.lines.len()
                        && self.cursor_col < self.lines[self.cursor_row].len()
                    {
                        self.lines[self.cursor_row].remove(self.cursor_col);
                    }
                    true
                } else if self.cursor_row > 0 {
                    let current = self.lines.remove(self.cursor_row);
                    self.cursor_row -= 1;
                    self.cursor_col = self.lines[self.cursor_row].len();
                    self.lines[self.cursor_row].extend(current);
                    true
                } else {
                    false
                }
            }
            KeyCode::Delete => {
                if self.delete_selection() {
                    true
                } else if self.cursor_row < self.lines.len()
                    && self.cursor_col < self.lines[self.cursor_row].len()
                {
                    self.lines[self.cursor_row].remove(self.cursor_col);
                    true
                } else if self.cursor_row + 1 < self.lines.len() {
                    let next = self.lines.remove(self.cursor_row + 1);
                    self.lines[self.cursor_row].extend(next);
                    true
                } else {
                    false
                }
            }
            KeyCode::Left => {
                if self.cursor_col > 0 {
                    self.cursor_col -= 1;
                    true
                } else if self.cursor_row > 0 {
                    self.cursor_row -= 1;
                    self.cursor_col = self.lines[self.cursor_row].len();
                    true
                } else {
                    false
                }
            }
            KeyCode::Right => {
                if self.cursor_row < self.lines.len()
                    && self.cursor_col < self.lines[self.cursor_row].len()
                {
                    self.cursor_col += 1;
                    true
                } else if self.cursor_row + 1 < self.lines.len() {
                    self.cursor_row += 1;
                    self.cursor_col = 0;
                    true
                } else {
                    false
                }
            }
            KeyCode::Up => self.move_up(),
            KeyCode::Down => self.move_down(),
            KeyCode::Home => {
                self.cursor_col = 0;
                true
            }
            KeyCode::End => {
                if self.cursor_row < self.lines.len() {
                    self.cursor_col = self.lines[self.cursor_row].len();
                }
                true
            }
            KeyCode::PageUp => {
                self.cursor_row = self.cursor_row.saturating_sub(5);
                let len = self.lines.get(self.cursor_row).map_or(0, |l| l.len());
                if self.cursor_col > len {
                    self.cursor_col = len;
                }
                true
            }
            KeyCode::PageDown => {
                self.cursor_row = (self.cursor_row + 5).min(self.lines.len().saturating_sub(1));
                let len = self.lines.get(self.cursor_row).map_or(0, |l| l.len());
                if self.cursor_col > len {
                    self.cursor_col = len;
                }
                true
            }
            _ => false,
        }
    }

    /// Handles a single key code with no modifier keys pressed.
    pub fn handle_key(&mut self, code: KeyCode) -> bool {
        self.handle_key_with_modifiers(code, KeyModifiers::NONE)
    }
}

/// Target destination field for the file browser modal picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowseTarget {
    /// Browse for executable action / command script
    Action,
    /// Browse for template file
    Template,
    /// Browse for target output file
    Target,
    /// Browse for starting directory path
    StartDir,
    /// Browse for confirmation Yes script
    OnYes,
    /// Browse for confirmation No script
    OnNo,
}

/// Result returned from `ItemEditModal::handle_key` or `handle_mouse`.
#[derive(Debug, Clone, PartialEq)]
pub enum ItemEditResult {
    /// Modal continues running with no action
    Continue,
    /// Save changes and return modified MenuItem
    Save(Box<MenuItem>),
    /// Abort editing and discard modifications
    Cancel,
    /// Request item type conversion modal
    ChangeType,
    /// Request contextual help modal
    ShowHelp,
    /// Request ASCII character picker modal
    ShowAscii,
    /// Request Nerd Font / Emoji glyph picker modal
    ShowGlyphs,
    /// Request placeholder / macro reference modal
    ShowPlaceholders,
    /// Request file picker modal targeting the specified field
    Browse(BrowseTarget),
}

/// Dynamic focusable control types within the editor form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusControl {
    /// Button to change item schema type
    ChangeTypeBtn,
    /// Input for divider rule character
    CharInput,
    /// Input for divider length specification
    LengthInput,
    /// Input for menu item label/title
    TitleInput,
    /// Input for menu item icon glyph
    IconInput,
    /// Input for primary action / command payload
    ActionInput,
    /// Button to browse filesystem for primary action
    ActionBrowseBtn,
    /// Input for confirmation Yes callback command
    OnYesInput,
    /// Button to browse filesystem for Yes callback command
    OnYesBrowseBtn,
    /// Input for confirmation No callback command
    OnNoInput,
    /// Button to browse filesystem for No callback command
    OnNoBrowseBtn,
    /// Input for prompt message string
    PromptInput,
    /// Multi-line input for radio options list
    RadioOptionsInput,
    /// Input for template file path
    TemplateInput,
    /// Button to browse filesystem for template file
    TemplateBrowseBtn,
    /// Input for target output path
    TargetInput,
    /// Button to browse filesystem for target path
    TargetBrowseBtn,
    /// Input for block identifier
    BlockIdInput,
    /// Input for process starting directory
    StartDirInput,
    /// Button to browse filesystem for starting directory
    StartDirBrowseBtn,
    /// Input for editor tabstop width
    TabstopInput,
    /// Selector for command execution mode (streaming/interactive/console)
    ExecModeSelector,
    /// Input for streaming output window height percentage
    WindowPercentInput,
    /// Checkbox to display the executed command in floating Streaming/Interactive consoles
    ShowCommandChk,
    /// Checkbox for alternate screen buffer usage
    AltBufferChk,
    /// Checkbox for quiet/silent execution
    QuietChk,
    /// Checkbox to disable ANSI formatting interpretation
    NoFormattingChk,
    /// Checkbox to mask input text with asterisks
    MaskedChk,
    /// Checkbox to trigger menu refresh after execution
    RefreshChk,
    /// Checkbox to display whitespace characters
    ShowWhitespaceChk,
    /// Checkbox to execute in external terminal emulator
    ExternalChk,
    /// Button to commit changes and save
    SaveBtn,
    /// Button to discard changes and close
    CancelBtn,
}

/// Modal dialog for editing all schema properties of a menu item.
#[derive(Debug, Clone)]
pub struct ItemEditModal {
    /// Working copy of the MenuItem being edited
    pub item: MenuItem,
    /// Active schema type identifier (e.g. "command", "submenu", "divider")
    pub current_type: String,
    /// Original item type prior to any user type conversion
    pub original_type: String,

    /// Input for divider character
    pub char_input: TextInput,
    /// Input for divider length specification
    pub length_input: TextInput,

    /// Input for item title/label
    pub title_input: TextInput,
    /// Input for item icon glyph
    pub icon_input: TextInput,
    /// Input for item action/command payload
    pub action_input: TextInput,
    /// Input for prompt message
    pub prompt_input: TextInput,
    /// Input for on_yes action
    pub on_yes_input: TextInput,
    /// Input for on_no action
    pub on_no_input: TextInput,
    /// Multi-line input for radio options
    pub radio_options_input: MultiLineInput,
    /// Input for template file path
    pub template_input: TextInput,
    /// Input for target file path
    pub target_input: TextInput,
    /// Input for block identifier
    pub block_id_input: TextInput,
    /// Input for process starting directory
    pub start_dir_input: TextInput,
    /// Input for tabstop width
    pub tabstop_input: TextInput,

    /// Selected execution mode: 0 = Streaming, 1 = Interactive, 2 = Console
    pub exec_mode: usize,
    /// Input for streaming window height percentage
    pub window_percent_input: TextInput,
    /// Checkbox to display the executed command in floating Streaming/Interactive consoles
    pub show_command: bool,

    /// Checkbox for alternate screen buffer
    pub alt_buffer: bool,
    /// Checkbox for quiet output suppression
    pub quiet: bool,
    /// Checkbox to disable ANSI formatting
    pub no_formatting: bool,
    /// Checkbox to mask input text
    pub masked: bool,
    /// Checkbox to reload menu on return
    pub refresh: bool,
    /// Checkbox to show whitespace glyphs
    pub show_whitespace: bool,
    /// Checkbox to launch in external terminal
    pub external: bool,

    /// Index of currently focused control within the active form controls list
    pub active_control_idx: usize,
    /// Vertical scroll offset in lines for the editor dialog body
    pub scroll_offset: usize,
    /// Last computed maximum scroll offset from `render()` for clamping mouse scroll
    last_max_scroll: Option<usize>,
}

impl ItemEditModal {
    /// Constructs an item edit modal initialized with schema values extracted from the given MenuItem.
    pub fn new(item: &MenuItem) -> Self {
        let current_type = Self::detect_item_type(item);
        let original_type = current_type.clone();

        let char_val = item
            .extra
            .get("char")
            .and_then(|v| v.as_str())
            .unwrap_or("{ascii:196}");
        let length_val = item
            .extra
            .get("length")
            .and_then(|v| v.as_str())
            .unwrap_or("{window_width}");

        let title_val = item.label.as_str();
        let icon_val = item
            .icon
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(bashmenu_core::DEFAULT_ITEM_ICON);

        let action_val = item
            .action
            .as_deref()
            .or(item.command.as_deref())
            .or(item.script.as_deref())
            .or(item.file.as_deref())
            .or_else(|| item.extra.get("key").and_then(|v| v.as_str()))
            .unwrap_or_default();

        let prompt_val = item
            .prompt
            .as_deref()
            .or_else(|| item.extra.get("message").and_then(|v| v.as_str()))
            .unwrap_or_default();

        let on_yes_val = item.on_yes().unwrap_or_default();
        let on_no_val = item.on_no().unwrap_or_default();

        let radio_lines = if let Some(opts) = item.extra.get("options").and_then(|v| v.as_array()) {
            opts.iter()
                .filter_map(|o| {
                    if let Some(map) = o.as_object() {
                        let lbl = map.get("label").and_then(|v| v.as_str()).unwrap_or("");
                        let val = map.get("value").and_then(|v| v.as_str()).unwrap_or("");
                        if lbl.is_empty() || lbl == val {
                            Some(val.to_string())
                        } else {
                            Some(format!("{} = {}", lbl, val))
                        }
                    } else {
                        o.as_str().map(|s| s.to_string())
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            String::new()
        };

        let template_val = item
            .extra
            .get("template")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        let target_val = item
            .extra
            .get("target")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        let block_id_val = item
            .extra
            .get("block_id")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        let start_dir_val = item.start_dir.as_deref().unwrap_or_default();
        let tabstop_val = item
            .tabstop
            .map(|t| t.to_string())
            .unwrap_or_else(|| "4".to_string());

        let exec_mode = match item.execution_mode() {
            bashmenu_core::ExecutionMode::Streaming => 0,
            bashmenu_core::ExecutionMode::Interactive => 1,
            bashmenu_core::ExecutionMode::Console => 2,
            bashmenu_core::ExecutionMode::KittyConsole => 3,
        };

        let window_percent_val = item
            .extra
            .get("window_percent")
            .and_then(|v| {
                if let Some(n) = v.as_u64() {
                    Some(n.to_string())
                } else {
                    v.as_str().map(|s| s.to_string())
                }
            })
            .unwrap_or_else(|| "65".to_string());

        let show_command = item.show_command();
        let alt_buffer = item.alt_buffer.unwrap_or(true);
        let quiet = item.quiet.unwrap_or(false);
        let no_formatting = item
            .extra
            .get("no_formatting")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let masked = item
            .extra
            .get("masked")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let refresh = item
            .extra
            .get("refresh")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let show_whitespace = item
            .extra
            .get("show_whitespace")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let external = item
            .extra
            .get("external")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        Self {
            item: item.clone(),
            current_type,
            original_type,
            char_input: TextInput::new(char_val),
            length_input: TextInput::new(length_val),
            title_input: TextInput::new(title_val),
            icon_input: TextInput::new(icon_val),
            action_input: TextInput::new(action_val),
            prompt_input: TextInput::new(prompt_val),
            on_yes_input: TextInput::new(on_yes_val),
            on_no_input: TextInput::new(on_no_val),
            radio_options_input: MultiLineInput::new(&radio_lines),
            template_input: TextInput::new(template_val),
            target_input: TextInput::new(target_val),
            block_id_input: TextInput::new(block_id_val),
            start_dir_input: TextInput::new(start_dir_val),
            tabstop_input: TextInput::new(&tabstop_val),
            exec_mode,
            window_percent_input: TextInput::new(&window_percent_val),
            show_command,
            alt_buffer,
            quiet,
            no_formatting,
            masked,
            refresh,
            show_whitespace,
            external,
            active_control_idx: 1, // Start on the first field below Change Type
            scroll_offset: 0,
            last_max_scroll: None,
        }
    }

    /// Detect item type string from menu item
    pub fn detect_item_type(item: &MenuItem) -> String {
        if item.is_divider() {
            return "{divider}".to_string();
        }
        match &item.r#type {
            MenuItemType::Submenu => "submenu".to_string(),
            MenuItemType::Menu => "menu".to_string(),
            MenuItemType::Command => "command".to_string(),
            MenuItemType::Script => "script".to_string(),
            MenuItemType::Config => "config".to_string(),
            MenuItemType::Toggle => "toggle".to_string(),
            MenuItemType::Radio => "radio".to_string(),
            MenuItemType::Editor => "editor".to_string(),
            MenuItemType::Notebook => "notebook".to_string(),
            MenuItemType::Confirm => "confirm".to_string(),
            MenuItemType::Exit => "exit".to_string(),
            MenuItemType::Back => "back".to_string(),
            MenuItemType::ThemeSelector => "theme_selector".to_string(),
            MenuItemType::LayoutPicker => "layout_picker".to_string(),
            MenuItemType::NoteLayoutPicker => "note_layout_picker".to_string(),
            MenuItemType::Builtin => "builtin".to_string(),
            MenuItemType::Other(s) => s.clone(),
            _ => {
                if item.submenu.is_some() {
                    "submenu".to_string()
                } else if item.on_yes.is_some() || item.on_no.is_some() {
                    "confirm".to_string()
                } else if item.command.is_some() {
                    "command".to_string()
                } else if item.script.is_some() {
                    "script".to_string()
                } else if item.file.is_some() {
                    "editor".to_string()
                } else if item.extra.contains_key("key") {
                    "config".to_string()
                } else {
                    "command".to_string()
                }
            }
        }
    }

    /// Returns `true` if current item is a horizontal divider rule.
    pub fn is_divider(&self) -> bool {
        self.current_type == "{divider}" || self.current_type == "divider"
    }

    /// Returns `true` if current item is a confirmation modal prompt.
    pub fn is_confirm(&self) -> bool {
        self.current_type == "confirm"
    }

    /// Returns `true` if current item is a radio selection modal.
    pub fn is_radio(&self) -> bool {
        self.current_type == "radio" || self.current_type == "config_radio"
    }

    /// Returns `true` if current item performs menu navigation rather than command execution.
    pub fn is_nav_type(&self) -> bool {
        matches!(
            self.current_type.as_str(),
            "submenu"
                | "menu"
                | "notebook"
                | "theme_selector"
                | "layout_picker"
                | "note_layout_picker"
                | "back"
                | "exit"
        )
    }

    /// Returns `true` if current item executes external code or child processes.
    pub fn is_executable(&self) -> bool {
        matches!(self.current_type.as_str(), "command" | "script" | "confirm")
    }

    /// Returns `true` if current item exposes a process starting working directory.
    pub fn shows_start_dir(&self) -> bool {
        matches!(self.current_type.as_str(), "command" | "script" | "editor")
    }

    /// Returns `true` if current item supports custom prompt text.
    pub fn shows_prompt(&self) -> bool {
        matches!(
            self.current_type.as_str(),
            "command"
                | "script"
                | "config"
                | "toggle"
                | "radio"
                | "confirm"
                | "message"
                | "info"
                | "imarkdown"
                | "imh"
                | "ihtml"
        )
    }

    /// Returns `true` if current item possesses an action payload input field.
    pub fn shows_action(&self) -> bool {
        !self.is_divider()
            && !self.is_confirm()
            && self.current_type != "inject_block"
            && !matches!(
                self.current_type.as_str(),
                "submenu"
                    | "theme_selector"
                    | "layout_picker"
                    | "note_layout_picker"
                    | "back"
                    | "exit"
            )
    }

    /// Returns `true` if the current item type supports file browsing for its action.
    pub fn shows_action_browse(&self) -> bool {
        matches!(
            self.current_type.as_str(),
            "command" | "script" | "editor" | "notebook" | "menu" | "imarkdown" | "imh" | "ihtml"
        )
    }

    /// Dynamically lists active focusable controls based on item type and mode
    pub fn focus_controls(&self) -> Vec<FocusControl> {
        let mut controls = vec![FocusControl::ChangeTypeBtn];

        if self.is_divider() {
            controls.push(FocusControl::CharInput);
            controls.push(FocusControl::LengthInput);
        } else {
            controls.push(FocusControl::TitleInput);
            controls.push(FocusControl::IconInput);

            if self.is_confirm() {
                controls.push(FocusControl::PromptInput);
                controls.push(FocusControl::OnYesInput);
                controls.push(FocusControl::OnYesBrowseBtn);
                controls.push(FocusControl::OnNoInput);
                controls.push(FocusControl::OnNoBrowseBtn);
            } else if self.shows_action() {
                controls.push(FocusControl::ActionInput);
                if self.shows_action_browse() {
                    controls.push(FocusControl::ActionBrowseBtn);
                }
                if self.shows_prompt() {
                    controls.push(FocusControl::PromptInput);
                }
            } else if self.shows_prompt() {
                controls.push(FocusControl::PromptInput);
            }

            if self.is_radio() {
                controls.push(FocusControl::RadioOptionsInput);
            }

            if self.current_type == "inject_block" {
                controls.push(FocusControl::TemplateInput);
                controls.push(FocusControl::TemplateBrowseBtn);
                controls.push(FocusControl::TargetInput);
                controls.push(FocusControl::TargetBrowseBtn);
                controls.push(FocusControl::BlockIdInput);
            }

            if self.shows_start_dir() {
                controls.push(FocusControl::StartDirInput);
                controls.push(FocusControl::StartDirBrowseBtn);
            }

            if self.current_type == "editor" {
                controls.push(FocusControl::TabstopInput);
            }

            if self.is_executable() {
                controls.push(FocusControl::ExecModeSelector);
                if self.exec_mode == 0 || self.exec_mode == 1 {
                    controls.push(FocusControl::WindowPercentInput);
                    controls.push(FocusControl::ShowCommandChk);
                }
                if self.exec_mode == 2 || self.exec_mode == 3 {
                    controls.push(FocusControl::AltBufferChk);
                }
                controls.push(FocusControl::QuietChk);
            }

            if self.current_type == "editor" {
                controls.push(FocusControl::NoFormattingChk);
                controls.push(FocusControl::ShowWhitespaceChk);
            }

            if matches!(self.current_type.as_str(), "command" | "script") {
                controls.push(FocusControl::MaskedChk);
            }

            if !self.is_nav_type() {
                controls.push(FocusControl::RefreshChk);
                controls.push(FocusControl::ExternalChk);
            }
        }

        controls.push(FocusControl::SaveBtn);
        controls.push(FocusControl::CancelBtn);
        controls
    }

    /// Retrieves the currently focused form control.
    pub fn current_control(&self) -> FocusControl {
        let list = self.focus_controls();
        if self.active_control_idx < list.len() {
            list[self.active_control_idx]
        } else {
            FocusControl::SaveBtn
        }
    }

    /// Sets focus to the specified control if present in the active controls list.
    pub fn set_focus(&mut self, target: FocusControl) {
        let list = self.focus_controls();
        if let Some(pos) = list.iter().position(|c| *c == target) {
            self.active_control_idx = pos;
        }
    }

    /// Mutates the active item schema type, re-initializing form inputs and valid controls.
    pub fn apply_type_change(&mut self, new_type: &str) {
        self.current_type = new_type.to_string();
        if self.is_divider() {
            self.item.r#type = MenuItemType::Divider;
            self.item.label = "{divider}".to_string();
        } else {
            self.item.r#type = match new_type {
                "submenu" => MenuItemType::Submenu,
                "menu" => MenuItemType::Menu,
                "command" => MenuItemType::Command,
                "script" => MenuItemType::Script,
                "config" => MenuItemType::Config,
                "toggle" => MenuItemType::Toggle,
                "radio" => MenuItemType::Radio,
                "editor" => MenuItemType::Editor,
                "notebook" => MenuItemType::Notebook,
                "confirm" => MenuItemType::Confirm,
                "exit" => MenuItemType::Exit,
                "back" => MenuItemType::Back,
                "theme_selector" => MenuItemType::ThemeSelector,
                "layout_picker" => MenuItemType::LayoutPicker,
                "note_layout_picker" => MenuItemType::NoteLayoutPicker,
                "builtin" => MenuItemType::Builtin,
                other => MenuItemType::Other(other.to_string()),
            };
        }
        if new_type == "builtin" {
            let cur = self.action_input.as_string();
            let cur_trimmed = cur.trim();
            let is_known = bashmenu_core::BUILTIN_ACTIONS
                .iter()
                .any(|(m, _)| m.eq_ignore_ascii_case(cur_trimmed));
            if !is_known {
                self.action_input
                    .set_text(bashmenu_core::BUILTIN_ACTIONS[0].0);
            }
        }
        if new_type == "confirm"
            && self.on_yes_input.as_string().is_empty()
            && !self.action_input.as_string().is_empty()
        {
            self.on_yes_input.set_text(&self.action_input.as_string());
        }
        let list = self.focus_controls();
        if self.active_control_idx >= list.len() {
            self.active_control_idx = 1;
        }
    }

    /// Returns `true` when `title` is empty or an auto-generated placeholder title
    /// such as `"New Item"` or `"New <type>"` (e.g. `"New menu"`, `"New command"`).
    fn is_default_placeholder_title(title: &str) -> bool {
        let t = title.trim();
        if t.is_empty() || t.eq_ignore_ascii_case("new item") {
            return true;
        }
        if let Some(rest) = t.strip_prefix("New ").or_else(|| t.strip_prefix("new ")) {
            let rest = rest.trim();
            if crate::type_picker::ITEM_TYPES
                .iter()
                .any(|(ty, _)| ty.eq_ignore_ascii_case(rest))
            {
                return true;
            }
        }
        false
    }

    /// Peeks at a linked `.mnu` file and auto-populates empty/default `title` and `icon`
    /// fields from the linked menu's top-level `title:` and `icon:` metadata without
    /// overwriting custom values already entered by the user.
    fn try_autofill_from_linked_menu(&mut self, raw_action: &str) {
        let candidate = bashmenu_core::extract_menu_macro_path(raw_action).or_else(|| {
            if self.current_type == "menu" {
                let t = raw_action.trim();
                if t.is_empty() {
                    None
                } else {
                    Some(t.to_string())
                }
            } else {
                None
            }
        });
        let Some(raw_path) = candidate else {
            return;
        };
        let cfg = bashmenu_core::BashMenuConfig::default();
        let ctx = bashmenu_core::MacroContext::new(&cfg);
        let resolved = bashmenu_core::resolve_linked_menu_path(&raw_path, None, &ctx);
        let Ok(ext_menu) = bashmenu_core::load_menu(&resolved) else {
            return;
        };

        let curr_title = self.title_input.as_string();
        if Self::is_default_placeholder_title(&curr_title) && !ext_menu.title.trim().is_empty() {
            self.title_input.set_text(ext_menu.title.trim());
        }

        let curr_icon = self.icon_input.as_string();
        let curr_icon_trimmed = curr_icon.trim();
        if (curr_icon_trimmed.is_empty() || curr_icon_trimmed == bashmenu_core::DEFAULT_ITEM_ICON)
            && ext_menu.icon().is_some()
        {
            if let Some(ic) = ext_menu.icon() {
                self.icon_input.set_text(ic);
            }
        }
    }

    /// Injects the file picker result path into the appropriate target form input field.
    pub fn set_browse_result(&mut self, target: BrowseTarget, path: &str) {
        match target {
            BrowseTarget::Action => {
                self.action_input.set_text(path);
                self.try_autofill_from_linked_menu(path);
            }
            BrowseTarget::Template => self.template_input.set_text(path),
            BrowseTarget::Target => self.target_input.set_text(path),
            BrowseTarget::StartDir => self.start_dir_input.set_text(path),
            BrowseTarget::OnYes => self.on_yes_input.set_text(path),
            BrowseTarget::OnNo => self.on_no_input.set_text(path),
        }
    }

    /// Returns human-readable label header text for the action input field.
    pub fn get_action_label_text(&self) -> String {
        match self.current_type.as_str() {
            "command" => t!("menuedit.action_lbl_command"),
            "script" => t!("menuedit.action_lbl_script"),
            "editor" | "notebook" | "menu" | "imarkdown" | "imh" | "ihtml" => {
                t!("menuedit.action_lbl_file")
            }
            "config" | "toggle" | "radio" => t!("menuedit.action_lbl_config"),
            "submenu" => t!("menuedit.action_lbl_submenu"),
            "builtin" => "Built-in Action (Left/Right/Space to cycle):".to_string(),
            _ => t!("menuedit.action_lbl_generic"),
        }
    }

    /// Formats a badge string displaying the schema type (e.g. `[CMD]`, `[DIR]`).
    pub fn get_type_display_str(&self) -> String {
        let badge = match self.current_type.as_str() {
            "{divider}" | "divider" => "[DIV]",
            "submenu" => "[DIR]",
            "menu" => "[MNU]",
            "command" => "[CMD]",
            "script" => "[SCR]",
            "config" => "[CFG]",
            "toggle" => "[TGL]",
            "radio" => "[RAD]",
            "editor" => "[EDT]",
            "notebook" => "[NBK]",
            "confirm" => "[CNF]",
            "message" => "[MSG]",
            "info" => "[INF]",
            "imarkdown" | "imh" | "ihtml" => "[IMH]",
            "inject_block" => "[INJ]",
            "theme_selector" => "[THM]",
            "layout_picker" => "[LAY]",
            "note_layout_picker" => "[NLY]",
            "builtin" => "[BLT]",
            "back" => "[BCK]",
            "exit" => "[EXT]",
            _ => "[???]",
        };
        let desc = match self.current_type.as_str() {
            "{divider}" | "divider" => "Visual Divider Line",
            "submenu" => "Submenu Folder",
            "menu" => "Linked Menu File",
            "command" => "Shell Command",
            "script" => "Script File",
            "config" => "Config Setting",
            "toggle" => "Settings Toggle",
            "radio" => "Radio Setting",
            "editor" => "File Editor",
            "notebook" => "Notebook Menu",
            "confirm" => "Confirm Dialog",
            "message" => "Message Popup",
            "info" => "Info Modal",
            "imarkdown" | "imh" | "ihtml" => "Interactive Markdown/HTML",
            "inject_block" => "Inject Block",
            "theme_selector" => "Theme Selector",
            "layout_picker" => "Layout Picker",
            "note_layout_picker" => "Note Layout Picker",
            "builtin" => "Built-in Action",
            "back" => "Back Button",
            "exit" => "Exit Button",
            _ => "Unknown Type",
        };
        format!("{} {}", badge, desc)
    }

    /// Handles keyboard events
    pub fn handle_key(&mut self, code: KeyCode, modifiers: KeyModifiers) -> ItemEditResult {
        let ctrl = self.current_control();

        // Check if focused text input or multiline input intercepts Ctrl+A / Ctrl+C / Ctrl+X / Ctrl+V
        if modifiers.contains(KeyModifiers::CONTROL) {
            match code {
                KeyCode::Char('a')
                | KeyCode::Char('A')
                | KeyCode::Char('c')
                | KeyCode::Char('C')
                | KeyCode::Char('x')
                | KeyCode::Char('X')
                | KeyCode::Char('v')
                | KeyCode::Char('V') => {
                    if ctrl == FocusControl::RadioOptionsInput {
                        if self
                            .radio_options_input
                            .handle_key_with_modifiers(code, modifiers)
                        {
                            self.radio_options_input.ensure_cursor_visible(5);
                            return ItemEditResult::Continue;
                        }
                    } else {
                        let input_ref = match ctrl {
                            FocusControl::CharInput => Some(&mut self.char_input),
                            FocusControl::LengthInput => Some(&mut self.length_input),
                            FocusControl::TitleInput => Some(&mut self.title_input),
                            FocusControl::IconInput => Some(&mut self.icon_input),
                            FocusControl::ActionInput => Some(&mut self.action_input),
                            FocusControl::PromptInput => Some(&mut self.prompt_input),
                            FocusControl::OnYesInput => Some(&mut self.on_yes_input),
                            FocusControl::OnNoInput => Some(&mut self.on_no_input),
                            FocusControl::TemplateInput => Some(&mut self.template_input),
                            FocusControl::TargetInput => Some(&mut self.target_input),
                            FocusControl::BlockIdInput => Some(&mut self.block_id_input),
                            FocusControl::StartDirInput => Some(&mut self.start_dir_input),
                            FocusControl::TabstopInput => Some(&mut self.tabstop_input),
                            FocusControl::WindowPercentInput => {
                                Some(&mut self.window_percent_input)
                            }
                            _ => None,
                        };
                        if let Some(inp) = input_ref {
                            if inp.handle_key_with_modifiers(code, modifiers) {
                                return ItemEditResult::Continue;
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        // Global modal hotkeys
        if modifiers.contains(KeyModifiers::CONTROL) {
            match code {
                KeyCode::Char('s') => {
                    return ItemEditResult::Save(Box::new(self.build_updated_item()))
                }
                KeyCode::Char('t') => return ItemEditResult::ChangeType,
                KeyCode::Char('a') => return ItemEditResult::ShowAscii,
                KeyCode::Char('n') => return ItemEditResult::ShowGlyphs,
                KeyCode::Char('p') => return ItemEditResult::ShowPlaceholders,
                _ => {}
            }
        }

        match code {
            KeyCode::F(1) => return ItemEditResult::ShowHelp,
            KeyCode::F(2) => return ItemEditResult::Save(Box::new(self.build_updated_item())),
            KeyCode::F(3) => return ItemEditResult::ShowAscii,
            KeyCode::F(4) => return ItemEditResult::ShowGlyphs,
            KeyCode::F(5) => return ItemEditResult::ShowPlaceholders,
            KeyCode::Esc => return ItemEditResult::Cancel,
            _ => {}
        }

        // Check if currently focused on a button or selector
        match ctrl {
            FocusControl::ChangeTypeBtn => {
                if matches!(code, KeyCode::Enter | KeyCode::Char(' ')) {
                    return ItemEditResult::ChangeType;
                }
            }
            FocusControl::ActionInput if self.current_type == "builtin" => {
                let len = bashmenu_core::BUILTIN_ACTIONS.len();
                let cur = self.action_input.as_string();
                let cur_idx = bashmenu_core::BUILTIN_ACTIONS
                    .iter()
                    .position(|(m, _)| m.eq_ignore_ascii_case(cur.trim()))
                    .unwrap_or(0);
                match code {
                    KeyCode::Left | KeyCode::Char('h') => {
                        let next_idx = (cur_idx + len - 1) % len;
                        self.action_input
                            .set_text(bashmenu_core::BUILTIN_ACTIONS[next_idx].0);
                        return ItemEditResult::Continue;
                    }
                    KeyCode::Right | KeyCode::Char('l') | KeyCode::Char(' ') | KeyCode::Enter => {
                        let next_idx = (cur_idx + 1) % len;
                        self.action_input
                            .set_text(bashmenu_core::BUILTIN_ACTIONS[next_idx].0);
                        return ItemEditResult::Continue;
                    }
                    _ => {}
                }
            }
            FocusControl::SaveBtn => {
                if matches!(code, KeyCode::Enter | KeyCode::Char(' ')) {
                    return ItemEditResult::Save(Box::new(self.build_updated_item()));
                }
            }
            FocusControl::CancelBtn => {
                if matches!(code, KeyCode::Enter | KeyCode::Char(' ')) {
                    return ItemEditResult::Cancel;
                }
            }
            FocusControl::ActionBrowseBtn => {
                if matches!(code, KeyCode::Enter | KeyCode::Char(' ')) {
                    return ItemEditResult::Browse(BrowseTarget::Action);
                }
            }
            FocusControl::OnYesBrowseBtn => {
                if matches!(code, KeyCode::Enter | KeyCode::Char(' ')) {
                    return ItemEditResult::Browse(BrowseTarget::OnYes);
                }
            }
            FocusControl::OnNoBrowseBtn => {
                if matches!(code, KeyCode::Enter | KeyCode::Char(' ')) {
                    return ItemEditResult::Browse(BrowseTarget::OnNo);
                }
            }
            FocusControl::TemplateBrowseBtn => {
                if matches!(code, KeyCode::Enter | KeyCode::Char(' ')) {
                    return ItemEditResult::Browse(BrowseTarget::Template);
                }
            }
            FocusControl::TargetBrowseBtn => {
                if matches!(code, KeyCode::Enter | KeyCode::Char(' ')) {
                    return ItemEditResult::Browse(BrowseTarget::Target);
                }
            }
            FocusControl::StartDirBrowseBtn => {
                if matches!(code, KeyCode::Enter | KeyCode::Char(' ')) {
                    return ItemEditResult::Browse(BrowseTarget::StartDir);
                }
            }
            FocusControl::ExecModeSelector => match code {
                KeyCode::Left | KeyCode::Char('h') | KeyCode::Char('k') => {
                    self.exec_mode = (self.exec_mode + 3) % 4;
                    return ItemEditResult::Continue;
                }
                KeyCode::Right | KeyCode::Char('l') | KeyCode::Char('j') | KeyCode::Char(' ') => {
                    self.exec_mode = (self.exec_mode + 1) % 4;
                    return ItemEditResult::Continue;
                }
                KeyCode::Char('1') => {
                    self.exec_mode = 0;
                    return ItemEditResult::Continue;
                }
                KeyCode::Char('2') => {
                    self.exec_mode = 1;
                    return ItemEditResult::Continue;
                }
                KeyCode::Char('3') => {
                    self.exec_mode = 2;
                    return ItemEditResult::Continue;
                }
                KeyCode::Char('4') => {
                    self.exec_mode = 3;
                    return ItemEditResult::Continue;
                }
                _ => {}
            },
            FocusControl::ShowCommandChk
            | FocusControl::AltBufferChk
            | FocusControl::QuietChk
            | FocusControl::NoFormattingChk
            | FocusControl::MaskedChk
            | FocusControl::RefreshChk
            | FocusControl::ShowWhitespaceChk
            | FocusControl::ExternalChk => {
                if matches!(code, KeyCode::Char(' ') | KeyCode::Enter) {
                    self.toggle_checkbox(ctrl);
                    return ItemEditResult::Continue;
                }
            }
            FocusControl::RadioOptionsInput if code == KeyCode::Enter => {
                self.radio_options_input
                    .handle_key_with_modifiers(KeyCode::Enter, modifiers);
                self.radio_options_input.ensure_cursor_visible(5);
                return ItemEditResult::Continue;
            }
            _ => {}
        }

        // Shift+directional navigation inside RadioOptionsInput
        if ctrl == FocusControl::RadioOptionsInput
            && modifiers.contains(KeyModifiers::SHIFT)
            && matches!(
                code,
                KeyCode::Up
                    | KeyCode::Down
                    | KeyCode::Left
                    | KeyCode::Right
                    | KeyCode::Home
                    | KeyCode::End
                    | KeyCode::PageUp
                    | KeyCode::PageDown
            )
            && self
                .radio_options_input
                .handle_key_with_modifiers(code, modifiers)
        {
            self.radio_options_input.ensure_cursor_visible(5);
            return ItemEditResult::Continue;
        }

        // Field navigation
        let controls = self.focus_controls();
        match code {
            KeyCode::Tab => {
                self.active_control_idx = (self.active_control_idx + 1) % controls.len();
                return ItemEditResult::Continue;
            }
            KeyCode::BackTab => {
                if self.active_control_idx == 0 {
                    self.active_control_idx = controls.len() - 1;
                } else {
                    self.active_control_idx -= 1;
                }
                return ItemEditResult::Continue;
            }
            KeyCode::Down if !modifiers.contains(KeyModifiers::SHIFT) => {
                if ctrl == FocusControl::RadioOptionsInput && self.radio_options_input.move_down() {
                    self.radio_options_input.ensure_cursor_visible(5);
                    return ItemEditResult::Continue;
                }
                self.active_control_idx = (self.active_control_idx + 1) % controls.len();
                return ItemEditResult::Continue;
            }
            KeyCode::Up if !modifiers.contains(KeyModifiers::SHIFT) => {
                if ctrl == FocusControl::RadioOptionsInput && self.radio_options_input.move_up() {
                    self.radio_options_input.ensure_cursor_visible(5);
                    return ItemEditResult::Continue;
                }
                if self.active_control_idx == 0 {
                    self.active_control_idx = controls.len() - 1;
                } else {
                    self.active_control_idx -= 1;
                }
                return ItemEditResult::Continue;
            }
            _ => {}
        }

        // Multi-line radio options editing
        if ctrl == FocusControl::RadioOptionsInput
            && self
                .radio_options_input
                .handle_key_with_modifiers(code, modifiers)
        {
            self.radio_options_input.ensure_cursor_visible(5);
            return ItemEditResult::Continue;
        }

        // Text input editing
        if let Some(inp) = self.get_text_input_mut(ctrl) {
            if inp.handle_key_with_modifiers(code, modifiers) {
                return ItemEditResult::Continue;
            }
        }

        ItemEditResult::Continue
    }

    /// Returns an immutable reference to the text input associated with `ctrl`.
    pub fn get_text_input(&self, ctrl: FocusControl) -> Option<&TextInput> {
        match ctrl {
            FocusControl::CharInput => Some(&self.char_input),
            FocusControl::LengthInput => Some(&self.length_input),
            FocusControl::TitleInput => Some(&self.title_input),
            FocusControl::IconInput => Some(&self.icon_input),
            FocusControl::ActionInput => Some(&self.action_input),
            FocusControl::PromptInput => Some(&self.prompt_input),
            FocusControl::OnYesInput => Some(&self.on_yes_input),
            FocusControl::OnNoInput => Some(&self.on_no_input),
            FocusControl::TemplateInput => Some(&self.template_input),
            FocusControl::TargetInput => Some(&self.target_input),
            FocusControl::BlockIdInput => Some(&self.block_id_input),
            FocusControl::StartDirInput => Some(&self.start_dir_input),
            FocusControl::TabstopInput => Some(&self.tabstop_input),
            FocusControl::WindowPercentInput => Some(&self.window_percent_input),
            _ => None,
        }
    }

    /// Returns a mutable reference to the text input associated with `ctrl`.
    pub fn get_text_input_mut(&mut self, ctrl: FocusControl) -> Option<&mut TextInput> {
        match ctrl {
            FocusControl::CharInput => Some(&mut self.char_input),
            FocusControl::LengthInput => Some(&mut self.length_input),
            FocusControl::TitleInput => Some(&mut self.title_input),
            FocusControl::IconInput => Some(&mut self.icon_input),
            FocusControl::ActionInput => Some(&mut self.action_input),
            FocusControl::PromptInput => Some(&mut self.prompt_input),
            FocusControl::OnYesInput => Some(&mut self.on_yes_input),
            FocusControl::OnNoInput => Some(&mut self.on_no_input),
            FocusControl::TemplateInput => Some(&mut self.template_input),
            FocusControl::TargetInput => Some(&mut self.target_input),
            FocusControl::BlockIdInput => Some(&mut self.block_id_input),
            FocusControl::StartDirInput => Some(&mut self.start_dir_input),
            FocusControl::TabstopInput => Some(&mut self.tabstop_input),
            FocusControl::WindowPercentInput => Some(&mut self.window_percent_input),
            _ => None,
        }
    }

    /// Toggles the boolean state of the checkbox control corresponding to `ctrl`.
    pub fn toggle_checkbox(&mut self, ctrl: FocusControl) {
        match ctrl {
            FocusControl::ShowCommandChk => self.show_command = !self.show_command,
            FocusControl::AltBufferChk => self.alt_buffer = !self.alt_buffer,
            FocusControl::QuietChk => self.quiet = !self.quiet,
            FocusControl::NoFormattingChk => self.no_formatting = !self.no_formatting,
            FocusControl::MaskedChk => self.masked = !self.masked,
            FocusControl::RefreshChk => self.refresh = !self.refresh,
            FocusControl::ShowWhitespaceChk => self.show_whitespace = !self.show_whitespace,
            FocusControl::ExternalChk => self.external = !self.external,
            _ => {}
        }
    }

    /// Dispatches file browse action for browse button controls.
    pub fn trigger_browse_for_btn(&self, btn_ctrl: FocusControl) -> ItemEditResult {
        match btn_ctrl {
            FocusControl::ActionBrowseBtn => ItemEditResult::Browse(BrowseTarget::Action),
            FocusControl::OnYesBrowseBtn => ItemEditResult::Browse(BrowseTarget::OnYes),
            FocusControl::OnNoBrowseBtn => ItemEditResult::Browse(BrowseTarget::OnNo),
            FocusControl::TemplateBrowseBtn => ItemEditResult::Browse(BrowseTarget::Template),
            FocusControl::TargetBrowseBtn => ItemEditResult::Browse(BrowseTarget::Target),
            FocusControl::StartDirBrowseBtn => ItemEditResult::Browse(BrowseTarget::StartDir),
            _ => ItemEditResult::Continue,
        }
    }

    /// Handles mouse events
    pub fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) -> ItemEditResult {
        let is_left_down = mouse.kind == MouseEventKind::Down(MouseButton::Left);
        let is_left_drag = matches!(mouse.kind, MouseEventKind::Drag(MouseButton::Left));

        if is_left_down || is_left_drag {
            let dialog_w = 86.min(area.width.saturating_sub(4));
            let dialog_h = 32.min(area.height.saturating_sub(2));
            let layout = bashmenu_tui::active_modal_layout(bashmenu_tui::ModalLayoutKind::ItemEdit);
            let flags = bashmenu_tui::ModalEvalFlags::default();
            let geom = bashmenu_tui::solve_modal_in_area(area, dialog_w, dialog_h, &layout, &flags);
            let inner = geom.inner_rect;
            let frame_inner = compute_modal_inner(area, dialog_w, dialog_h);

            if is_left_down && is_close_button_clicked(frame_inner, mouse.row, mouse.column) {
                return ItemEditResult::Cancel;
            }

            // Click [Change Type] button at top right
            let type_rect = geom
                .slot("item-type-bar")
                .unwrap_or_else(|| Rect::new(inner.x, inner.y, inner.width, 1));
            let type_btn_text = format!(" [{} (CTRL+T)] ", t!("menuedit.change_type"));
            let type_btn_x =
                (type_rect.x + type_rect.width).saturating_sub(type_btn_text.len() as u16 + 2);
            if is_left_down
                && mouse.row == type_rect.y
                && mouse.column >= type_btn_x
                && mouse.column < type_btn_x + type_btn_text.len() as u16
            {
                return ItemEditResult::ChangeType;
            }

            // Click inside buttons row (OK / Cancel) using solved modal-buttons slot
            let btn_rect = geom.slot("modal-buttons").unwrap_or_else(|| {
                Rect::new(
                    inner.x,
                    inner.y + inner.height.saturating_sub(4),
                    inner.width,
                    1,
                )
            });
            if is_left_down && mouse.row == btn_rect.y {
                let ok_text = format!(" [ {} ] ", t!("common.buttons.ok"));
                let cancel_text = format!(" [ {} ] ", t!("common.buttons.cancel"));
                let total_btn_w = ok_text.len() + cancel_text.len() + 4;
                let start_btn_x =
                    btn_rect.x + (btn_rect.width.saturating_sub(total_btn_w as u16)) / 2;
                let ok_end = start_btn_x + ok_text.len() as u16;
                let cancel_start = ok_end + 4;
                let cancel_end = cancel_start + cancel_text.len() as u16;
                if mouse.column >= start_btn_x && mouse.column < ok_end {
                    return ItemEditResult::Save(Box::new(self.build_updated_item()));
                } else if mouse.column >= cancel_start && mouse.column < cancel_end {
                    return ItemEditResult::Cancel;
                }
            }

            // Click footer shortcuts using solved modal-footer slot
            let foot_rect = geom.slot("modal-footer").unwrap_or_else(|| {
                Rect::new(
                    inner.x,
                    inner.y + inner.height.saturating_sub(2),
                    inner.width,
                    2,
                )
            });
            let footer_y1 = foot_rect.y;
            let footer_y2 = foot_rect.y + 1;
            if is_left_down
                && mouse.column >= foot_rect.x
                && mouse.column < foot_rect.x + foot_rect.width
            {
                if mouse.row == footer_y1 {
                    let w = foot_rect.width / 4;
                    if mouse.column < foot_rect.x + w {
                        return ItemEditResult::ShowHelp;
                    } else if mouse.column < foot_rect.x + w * 2 {
                        return ItemEditResult::Save(Box::new(self.build_updated_item()));
                    } else if mouse.column < foot_rect.x + w * 3 {
                        return ItemEditResult::ChangeType;
                    } else {
                        return ItemEditResult::ShowAscii;
                    }
                } else if mouse.row == footer_y2 {
                    let w = foot_rect.width / 3;
                    if mouse.column < foot_rect.x + w {
                        return ItemEditResult::ShowGlyphs;
                    } else if mouse.column < foot_rect.x + w * 2 {
                        return ItemEditResult::ShowPlaceholders;
                    } else {
                        return ItemEditResult::Cancel;
                    }
                }
            }

            // Click inside form rows viewport using solved item-form slot
            let form_rect = geom.slot("item-form").unwrap_or_else(|| {
                Rect::new(
                    inner.x,
                    inner.y + 2,
                    inner.width,
                    inner.height.saturating_sub(6),
                )
            });
            if mouse.row >= form_rect.y
                && mouse.row < form_rect.y + form_rect.height
                && mouse.column >= form_rect.x
                && mouse.column < form_rect.x + form_rect.width
            {
                let clicked_row = (mouse.row - form_rect.y) as usize;
                let form_lines = self.build_form_lines(inner.width);
                let line_idx = self.scroll_offset + clicked_row;
                if line_idx < form_lines.len() {
                    let avail_w = inner.width.saturating_sub(4) as usize;
                    match &form_lines[line_idx] {
                        FormRow::Input {
                            ctrl,
                            scroll_offset,
                            ..
                        } => {
                            self.set_focus(*ctrl);
                            let field_x = inner.x + 3;
                            let field_w = avail_w.saturating_sub(4);
                            if mouse.column >= field_x {
                                let rel_col = (mouse.column - field_x) as usize;
                                let clicked_char = *scroll_offset + rel_col.min(field_w);
                                let is_shift = mouse
                                    .modifiers
                                    .contains(crossterm::event::KeyModifiers::SHIFT);
                                if let Some(inp) = self.get_text_input_mut(*ctrl) {
                                    if is_left_drag {
                                        if inp.selection_anchor.is_none() {
                                            inp.selection_anchor = Some(inp.cursor);
                                        }
                                        inp.cursor = clicked_char.min(inp.chars.len());
                                    } else {
                                        inp.handle_mouse_click(clicked_char, is_shift);
                                    }
                                    inp.ensure_cursor_visible(field_w);
                                }
                            }
                        }
                        FormRow::InputWithBrowse {
                            input_ctrl,
                            btn_ctrl,
                            scroll_offset,
                            ..
                        } => {
                            let browse_btn = format!(" [{}] ", t!("common.buttons.browse"));
                            let inp_w = avail_w.saturating_sub(browse_btn.len() + 4);
                            let field_x = inner.x + 3;
                            let btn_x = inner.x + 2 + inp_w as u16 + 2;
                            if is_left_down
                                && mouse.column >= btn_x
                                && mouse.column < btn_x + browse_btn.len() as u16
                            {
                                self.set_focus(*btn_ctrl);
                                return self.trigger_browse_for_btn(*btn_ctrl);
                            } else if mouse.column >= field_x
                                && mouse.column < field_x + inp_w as u16
                            {
                                self.set_focus(*input_ctrl);
                                let rel_col = (mouse.column - field_x) as usize;
                                let clicked_char = *scroll_offset + rel_col.min(inp_w);
                                let is_shift = mouse
                                    .modifiers
                                    .contains(crossterm::event::KeyModifiers::SHIFT);
                                if let Some(inp) = self.get_text_input_mut(*input_ctrl) {
                                    if is_left_drag {
                                        if inp.selection_anchor.is_none() {
                                            inp.selection_anchor = Some(inp.cursor);
                                        }
                                        inp.cursor = clicked_char.min(inp.chars.len());
                                    } else {
                                        inp.handle_mouse_click(clicked_char, is_shift);
                                    }
                                    inp.ensure_cursor_visible(inp_w);
                                }
                            }
                        }
                        FormRow::Checkbox { ctrl, .. } => {
                            if is_left_down {
                                self.set_focus(*ctrl);
                                self.toggle_checkbox(*ctrl);
                            }
                        }
                        FormRow::ExecMode { .. } => {
                            if is_left_down {
                                self.set_focus(FocusControl::ExecModeSelector);
                                self.exec_mode = (self.exec_mode + 1) % 4;
                            }
                        }
                        FormRow::MultiLineInputRow {
                            ctrl, line_index, ..
                        } => {
                            self.set_focus(*ctrl);
                            let field_x = inner.x + 3;
                            let rel_col = mouse.column.saturating_sub(field_x) as usize;
                            if *ctrl == FocusControl::RadioOptionsInput {
                                let ml = &mut self.radio_options_input;
                                if *line_index < ml.lines.len() {
                                    ml.cursor_row = *line_index;
                                    let line_len = ml.lines[*line_index].len();
                                    let target_col = rel_col.min(line_len);
                                    if mouse
                                        .modifiers
                                        .contains(crossterm::event::KeyModifiers::SHIFT)
                                        || is_left_drag
                                    {
                                        if ml.selection_anchor.is_none() {
                                            ml.selection_anchor =
                                                Some((*line_index, ml.cursor_col));
                                        }
                                    } else {
                                        ml.selection_anchor = None;
                                    }
                                    ml.cursor_col = target_col;
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        } else if mouse.kind == MouseEventKind::ScrollDown {
            let next = self.scroll_offset.saturating_add(2);
            self.scroll_offset = self.last_max_scroll.map_or(next, |m| next.min(m));
        } else if mouse.kind == MouseEventKind::ScrollUp {
            let cur = self
                .last_max_scroll
                .map_or(self.scroll_offset, |m| self.scroll_offset.min(m));
            self.scroll_offset = cur.saturating_sub(2);
        }

        ItemEditResult::Continue
    }

    /// Builds the updated `MenuItem` from the current form field values.
    pub fn build_updated_item(&self) -> MenuItem {
        if self.is_divider() {
            let mut item = MenuItem::divider();
            let c = self.char_input.as_string();
            let l = self.length_input.as_string();
            if !c.is_empty() && c != "{ascii:196}" {
                item.extra
                    .insert("char".to_string(), serde_json::Value::String(c));
            }
            if !l.is_empty() && l != "{window_width}" {
                item.extra
                    .insert("length".to_string(), serde_json::Value::String(l));
            }
            return item;
        }

        let mut item = self.item.clone();
        item.extra.remove("char");
        item.extra.remove("length");

        let mut title = self.title_input.as_string().trim().to_string();
        let mut icon = self.icon_input.as_string().trim().to_string();
        let action = self.action_input.as_string().trim().to_string();

        // Auto-populate empty/default title & icon from linked `.mnu` metadata
        if let Some(raw_path) = bashmenu_core::extract_menu_macro_path(&action).or_else(|| {
            if self.current_type == "menu" && !action.is_empty() {
                Some(action.clone())
            } else {
                None
            }
        }) {
            let cfg = bashmenu_core::BashMenuConfig::default();
            let ctx = bashmenu_core::MacroContext::new(&cfg);
            let resolved = bashmenu_core::resolve_linked_menu_path(&raw_path, None, &ctx);
            if let Ok(ext_menu) = bashmenu_core::load_menu(&resolved) {
                if Self::is_default_placeholder_title(&title) && !ext_menu.title.trim().is_empty() {
                    title = ext_menu.title.trim().to_string();
                }
                if (icon.is_empty() || icon == bashmenu_core::DEFAULT_ITEM_ICON)
                    && ext_menu.icon().is_some()
                {
                    if let Some(ic) = ext_menu.icon() {
                        icon = ic.to_string();
                    }
                }
            }
        }
        let prompt = self.prompt_input.as_string().trim().to_string();
        let on_yes = self.on_yes_input.as_string().trim().to_string();
        let on_no = self.on_no_input.as_string().trim().to_string();
        let template = self.template_input.as_string().trim().to_string();
        let target = self.target_input.as_string().trim().to_string();
        let block_id = self.block_id_input.as_string().trim().to_string();
        let start_dir = self.start_dir_input.as_string().trim().to_string();
        let tabstop = self.tabstop_input.as_string().trim().to_string();

        item.label = title;
        item.icon = if icon.is_empty() {
            Some(bashmenu_core::DEFAULT_ITEM_ICON.to_string())
        } else {
            Some(icon)
        };

        if self.is_confirm() {
            item.r#type = MenuItemType::Confirm;
            item.on_yes = if on_yes.is_empty() {
                None
            } else {
                Some(on_yes.as_str().into())
            };
            item.on_no = if on_no.is_empty() {
                None
            } else {
                Some(on_no.as_str().into())
            };
            item.extra.remove("on_yes");
            item.extra.remove("on_no");
            item.action = None;
            item.command = None;
            item.script = None;
            item.file = None;
        } else {
            item.on_yes = None;
            item.on_no = None;
            item.extra.remove("on_yes");
            item.extra.remove("on_no");

            // Normalize payload mapping based on current type
            match self.current_type.as_str() {
                "command" => {
                    item.command = if action.is_empty() {
                        None
                    } else {
                        Some(action.clone())
                    };
                    item.action = item.command.clone();
                    item.script = None;
                    item.file = None;
                }
                "script" => {
                    item.script = if action.is_empty() {
                        None
                    } else {
                        Some(action.clone())
                    };
                    item.action = item.script.clone();
                    item.command = None;
                    item.file = None;
                }
                "editor" | "notebook" | "menu" => {
                    item.file = if action.is_empty() {
                        None
                    } else {
                        Some(action.clone())
                    };
                    item.action = item.file.clone();
                    item.command = None;
                    item.script = None;
                }
                "config" | "toggle" | "radio" => {
                    if !action.is_empty() {
                        item.extra
                            .insert("key".to_string(), serde_json::Value::String(action.clone()));
                    } else {
                        item.extra.remove("key");
                    }
                    item.action = if action.is_empty() {
                        None
                    } else {
                        Some(action)
                    };
                }
                "submenu" => {
                    if let Some(ref mut sub) = item.submenu {
                        if sub.title.trim().is_empty()
                            || sub.title == self.item.label
                            || sub.title == "New submenu"
                        {
                            sub.title = item.label.clone();
                        }
                    } else {
                        item.submenu = Some(bashmenu_core::Submenu {
                            title: item.label.clone(),
                            items: Vec::new(),
                        });
                    }
                }
                _ => {
                    item.action = if action.is_empty() {
                        None
                    } else {
                        Some(action)
                    };
                }
            }
        }

        item.prompt = if prompt.is_empty() {
            None
        } else {
            Some(prompt)
        };

        if !template.is_empty() {
            item.extra
                .insert("template".to_string(), serde_json::Value::String(template));
        } else {
            item.extra.remove("template");
        }

        if !target.is_empty() {
            item.extra
                .insert("target".to_string(), serde_json::Value::String(target));
        } else {
            item.extra.remove("target");
        }

        if !block_id.is_empty() {
            item.extra
                .insert("block_id".to_string(), serde_json::Value::String(block_id));
        } else {
            item.extra.remove("block_id");
        }

        item.start_dir = if start_dir.is_empty() {
            None
        } else {
            Some(start_dir)
        };
        item.tabstop = tabstop.parse().ok();

        // Radio options parsing
        if self.is_radio() {
            let raw_text = self.radio_options_input.as_string();
            let mut opts = Vec::new();
            for line in raw_text.lines() {
                let line = line.trim();
                if line.is_empty() {
                    continue;
                }
                let mut map = serde_json::Map::new();
                if let Some((lbl, val)) = line.split_once('=') {
                    map.insert(
                        "label".to_string(),
                        serde_json::Value::String(lbl.trim().to_string()),
                    );
                    map.insert(
                        "value".to_string(),
                        serde_json::Value::String(val.trim().to_string()),
                    );
                } else if let Some((lbl, val)) = line.split_once(':') {
                    map.insert(
                        "label".to_string(),
                        serde_json::Value::String(lbl.trim().to_string()),
                    );
                    map.insert(
                        "value".to_string(),
                        serde_json::Value::String(val.trim().to_string()),
                    );
                } else {
                    map.insert(
                        "label".to_string(),
                        serde_json::Value::String(line.to_string()),
                    );
                    map.insert(
                        "value".to_string(),
                        serde_json::Value::String(line.to_string()),
                    );
                }
                opts.push(serde_json::Value::Object(map));
            }
            if !opts.is_empty() {
                item.extra
                    .insert("options".to_string(), serde_json::Value::Array(opts));
            } else {
                item.extra.remove("options");
            }
        }

        // Execution mode
        match self.exec_mode {
            0 => {
                item.extra
                    .insert("stream".to_string(), serde_json::Value::Bool(true));
                item.extra.insert(
                    "exec_mode".to_string(),
                    serde_json::Value::String("streaming".to_string()),
                );
                item.extra.remove("floating");
                item.interactive = Some(false);
                item.quiet = Some(true);
                let pct = self
                    .window_percent_input
                    .as_string()
                    .trim()
                    .trim_end_matches('%')
                    .parse::<u64>()
                    .unwrap_or(65)
                    .clamp(20, 100);
                item.extra.insert(
                    "window_percent".to_string(),
                    serde_json::Value::Number(pct.into()),
                );
                item.extra.insert(
                    "show_command".to_string(),
                    serde_json::Value::Bool(self.show_command),
                );
            }
            1 => {
                item.extra
                    .insert("stream".to_string(), serde_json::Value::Bool(false));
                item.extra.insert(
                    "exec_mode".to_string(),
                    serde_json::Value::String("interactive".to_string()),
                );
                item.extra
                    .insert("floating".to_string(), serde_json::Value::Bool(true));
                item.interactive = Some(true);
                item.quiet = Some(true);
                let pct = self
                    .window_percent_input
                    .as_string()
                    .trim()
                    .trim_end_matches('%')
                    .parse::<u64>()
                    .unwrap_or(65)
                    .clamp(20, 100);
                item.extra.insert(
                    "window_percent".to_string(),
                    serde_json::Value::Number(pct.into()),
                );
                item.extra.insert(
                    "show_command".to_string(),
                    serde_json::Value::Bool(self.show_command),
                );
            }
            3 => {
                item.extra
                    .insert("stream".to_string(), serde_json::Value::Bool(false));
                item.extra.insert(
                    "exec_mode".to_string(),
                    serde_json::Value::String("kitty_console".to_string()),
                );
                item.extra.remove("floating");
                item.extra.remove("show_command");
                item.interactive = Some(true);
                item.quiet = Some(self.quiet);
                item.alt_buffer = Some(self.alt_buffer);
            }
            _ => {
                item.extra
                    .insert("stream".to_string(), serde_json::Value::Bool(false));
                item.extra.insert(
                    "exec_mode".to_string(),
                    serde_json::Value::String("console".to_string()),
                );
                item.extra.remove("floating");
                item.extra.remove("show_command");
                item.interactive = Some(true);
                item.quiet = Some(self.quiet);
                item.alt_buffer = Some(self.alt_buffer);
            }
        }

        item.extra.insert(
            "no_formatting".to_string(),
            serde_json::Value::Bool(self.no_formatting),
        );
        item.extra
            .insert("masked".to_string(), serde_json::Value::Bool(self.masked));
        item.extra
            .insert("refresh".to_string(), serde_json::Value::Bool(self.refresh));
        item.extra.insert(
            "show_whitespace".to_string(),
            serde_json::Value::Bool(self.show_whitespace),
        );
        item.extra.insert(
            "external".to_string(),
            serde_json::Value::Bool(self.external),
        );

        item
    }

    /// Builds virtual form rows for display and hit detection.
    pub fn build_form_lines(&self, inner_width: u16) -> Vec<FormRow> {
        let mut form_lines: Vec<FormRow> = Vec::new();
        let cur_ctrl = self.current_control();

        if self.is_divider() {
            form_lines.push(FormRow::Label(t!("menuedit.prop_repeating_char")));
            form_lines.push(FormRow::Input {
                ctrl: FocusControl::CharInput,
                text: self.char_input.as_string(),
                cursor: self.char_input.cursor,
                selection: self.char_input.selection_range(),
                scroll_offset: self.char_input.scroll_offset,
            });
            form_lines.push(FormRow::Label(t!("menuedit.prop_length_directive")));
            form_lines.push(FormRow::Input {
                ctrl: FocusControl::LengthInput,
                text: self.length_input.as_string(),
                cursor: self.length_input.cursor,
                selection: self.length_input.selection_range(),
                scroll_offset: self.length_input.scroll_offset,
            });
            form_lines.push(FormRow::Label(t!("menuedit.prop_preview")));
            // Live divider preview
            let preview_len = (inner_width.saturating_sub(6) as usize).min(60);
            let mut exp_c = self.char_input.as_string();
            if exp_c.is_empty() {
                exp_c = "─".to_string();
            } else if exp_c.starts_with("{ascii:") {
                let code_str = exp_c.trim_start_matches("{ascii:").trim_end_matches('}');
                if let Ok(code) = code_str.parse::<u8>() {
                    exp_c = match code {
                        196 => "─",
                        205 => "═",
                        179 => "│",
                        186 => "║",
                        _ => "─",
                    }
                    .to_string();
                }
            }
            let repeated = exp_c.repeat(preview_len);
            let div_preview: String = repeated.chars().take(preview_len).collect();
            form_lines.push(FormRow::PreviewBox(div_preview));
        } else {
            form_lines.push(FormRow::Label(t!("menuedit.prop_title_label")));
            form_lines.push(FormRow::Input {
                ctrl: FocusControl::TitleInput,
                text: self.title_input.as_string(),
                cursor: self.title_input.cursor,
                selection: self.title_input.selection_range(),
                scroll_offset: self.title_input.scroll_offset,
            });

            form_lines.push(FormRow::Label(t!("menuedit.prop_icon_glyph")));
            form_lines.push(FormRow::Input {
                ctrl: FocusControl::IconInput,
                text: self.icon_input.as_string(),
                cursor: self.icon_input.cursor,
                selection: self.icon_input.selection_range(),
                scroll_offset: self.icon_input.scroll_offset,
            });

            if self.is_confirm() {
                form_lines.push(FormRow::Label(t!("menuedit.prop_confirm_msg")));
                form_lines.push(FormRow::Input {
                    ctrl: FocusControl::PromptInput,
                    text: self.prompt_input.as_string(),
                    cursor: self.prompt_input.cursor,
                    selection: self.prompt_input.selection_range(),
                    scroll_offset: self.prompt_input.scroll_offset,
                });

                form_lines.push(FormRow::Label(t!("menuedit.prop_on_yes")));
                form_lines.push(FormRow::InputWithBrowse {
                    input_ctrl: FocusControl::OnYesInput,
                    text: self.on_yes_input.as_string(),
                    cursor: self.on_yes_input.cursor,
                    selection: self.on_yes_input.selection_range(),
                    btn_ctrl: FocusControl::OnYesBrowseBtn,
                    scroll_offset: self.on_yes_input.scroll_offset,
                });

                form_lines.push(FormRow::Label(t!("menuedit.prop_on_no")));
                form_lines.push(FormRow::InputWithBrowse {
                    input_ctrl: FocusControl::OnNoInput,
                    text: self.on_no_input.as_string(),
                    cursor: self.on_no_input.cursor,
                    selection: self.on_no_input.selection_range(),
                    btn_ctrl: FocusControl::OnNoBrowseBtn,
                    scroll_offset: self.on_no_input.scroll_offset,
                });
            } else if self.shows_action() {
                form_lines.push(FormRow::Label(self.get_action_label_text()));
                if self.shows_action_browse() {
                    form_lines.push(FormRow::InputWithBrowse {
                        input_ctrl: FocusControl::ActionInput,
                        text: self.action_input.as_string(),
                        cursor: self.action_input.cursor,
                        selection: self.action_input.selection_range(),
                        btn_ctrl: FocusControl::ActionBrowseBtn,
                        scroll_offset: self.action_input.scroll_offset,
                    });
                } else if self.current_type == "builtin" {
                    let cur = self.action_input.as_string();
                    let cur_idx = bashmenu_core::BUILTIN_ACTIONS
                        .iter()
                        .position(|(m, _)| m.eq_ignore_ascii_case(cur.trim()))
                        .unwrap_or(0);
                    let (macro_str, loc_key) = bashmenu_core::BUILTIN_ACTIONS[cur_idx];
                    let display = format!("< {} ({}) >", macro_str, t!(loc_key));
                    form_lines.push(FormRow::Input {
                        ctrl: FocusControl::ActionInput,
                        text: display,
                        cursor: 0,
                        selection: None,
                        scroll_offset: 0,
                    });
                } else {
                    form_lines.push(FormRow::Input {
                        ctrl: FocusControl::ActionInput,
                        text: self.action_input.as_string(),
                        cursor: self.action_input.cursor,
                        selection: self.action_input.selection_range(),
                        scroll_offset: self.action_input.scroll_offset,
                    });
                }

                if self.shows_prompt() {
                    let prompt_label = match self.current_type.as_str() {
                        "command" | "script" => t!("menuedit.prop_prompt_param"),
                        "config" => t!("menuedit.prop_prompt_config"),
                        "toggle" => t!("menuedit.prop_prompt_toggle"),
                        "radio" => t!("menuedit.prop_prompt_radio"),
                        _ => t!("menuedit.prop_msg_prompt"),
                    };
                    form_lines.push(FormRow::Label(prompt_label));
                    form_lines.push(FormRow::Input {
                        ctrl: FocusControl::PromptInput,
                        text: self.prompt_input.as_string(),
                        cursor: self.prompt_input.cursor,
                        selection: self.prompt_input.selection_range(),
                        scroll_offset: self.prompt_input.scroll_offset,
                    });
                }
            } else if self.shows_prompt() {
                form_lines.push(FormRow::Label(t!("menuedit.prop_msg_prompt")));
                form_lines.push(FormRow::Input {
                    ctrl: FocusControl::PromptInput,
                    text: self.prompt_input.as_string(),
                    cursor: self.prompt_input.cursor,
                    selection: self.prompt_input.selection_range(),
                    scroll_offset: self.prompt_input.scroll_offset,
                });
            }

            if self.is_radio() {
                form_lines.push(FormRow::Label(t!("menuedit.prop_radio_options")));
                let v_rows = 5;
                let scroll_r = self.radio_options_input.scroll_row;
                let total_lines = self.radio_options_input.lines.len();
                let sel_range = self.radio_options_input.selection_range();
                for i in 0..v_rows {
                    let actual_line_idx = scroll_r + i;
                    let text = if actual_line_idx < total_lines {
                        self.radio_options_input.lines[actual_line_idx]
                            .iter()
                            .collect()
                    } else {
                        String::new()
                    };
                    let is_cursor_row = actual_line_idx == self.radio_options_input.cursor_row;
                    let cursor = if is_cursor_row && cur_ctrl == FocusControl::RadioOptionsInput {
                        Some(self.radio_options_input.cursor_col)
                    } else {
                        None
                    };
                    let line_sel = if let Some(((start_r, start_c), (end_r, end_c))) = sel_range {
                        let line_len = text.chars().count();
                        if actual_line_idx < start_r || actual_line_idx > end_r {
                            None
                        } else if actual_line_idx == start_r && actual_line_idx == end_r {
                            Some((start_c, end_c))
                        } else if actual_line_idx == start_r {
                            Some((start_c, line_len))
                        } else if actual_line_idx == end_r {
                            Some((0, end_c))
                        } else {
                            Some((0, line_len))
                        }
                    } else {
                        None
                    };
                    let has_more_above = i == 0 && scroll_r > 0;
                    let has_more_below = i == v_rows - 1 && scroll_r + v_rows < total_lines;

                    form_lines.push(FormRow::MultiLineInputRow {
                        ctrl: FocusControl::RadioOptionsInput,
                        line_index: actual_line_idx,
                        text,
                        cursor,
                        selection: line_sel,
                        is_focused_line: is_cursor_row,
                        has_more_above,
                        has_more_below,
                    });
                }
            }

            if self.current_type == "inject_block" {
                form_lines.push(FormRow::Label(t!("menuedit.prop_template_path")));
                form_lines.push(FormRow::InputWithBrowse {
                    input_ctrl: FocusControl::TemplateInput,
                    text: self.template_input.as_string(),
                    cursor: self.template_input.cursor,
                    selection: self.template_input.selection_range(),
                    btn_ctrl: FocusControl::TemplateBrowseBtn,
                    scroll_offset: self.template_input.scroll_offset,
                });

                form_lines.push(FormRow::Label(t!("menuedit.prop_target_path")));
                form_lines.push(FormRow::InputWithBrowse {
                    input_ctrl: FocusControl::TargetInput,
                    text: self.target_input.as_string(),
                    cursor: self.target_input.cursor,
                    selection: self.target_input.selection_range(),
                    btn_ctrl: FocusControl::TargetBrowseBtn,
                    scroll_offset: self.target_input.scroll_offset,
                });

                form_lines.push(FormRow::Label(t!("menuedit.prop_block_id")));
                form_lines.push(FormRow::Input {
                    ctrl: FocusControl::BlockIdInput,
                    text: self.block_id_input.as_string(),
                    cursor: self.block_id_input.cursor,
                    selection: self.block_id_input.selection_range(),
                    scroll_offset: self.block_id_input.scroll_offset,
                });
            }

            if self.shows_start_dir() {
                form_lines.push(FormRow::Label(t!("menuedit.prop_start_dir")));
                form_lines.push(FormRow::InputWithBrowse {
                    input_ctrl: FocusControl::StartDirInput,
                    text: self.start_dir_input.as_string(),
                    cursor: self.start_dir_input.cursor,
                    selection: self.start_dir_input.selection_range(),
                    btn_ctrl: FocusControl::StartDirBrowseBtn,
                    scroll_offset: self.start_dir_input.scroll_offset,
                });
            }

            if self.current_type == "editor" {
                form_lines.push(FormRow::Label(t!("menuedit.prop_tabstop")));
                form_lines.push(FormRow::Input {
                    ctrl: FocusControl::TabstopInput,
                    text: self.tabstop_input.as_string(),
                    cursor: self.tabstop_input.cursor,
                    selection: self.tabstop_input.selection_range(),
                    scroll_offset: self.tabstop_input.scroll_offset,
                });
            }

            if self.is_executable() {
                form_lines.push(FormRow::Label(t!("menuedit.prop_exec_mode")));
                form_lines.push(FormRow::ExecMode {
                    mode: self.exec_mode,
                    is_active: cur_ctrl == FocusControl::ExecModeSelector,
                });

                if self.exec_mode == 0 || self.exec_mode == 1 {
                    form_lines.push(FormRow::Label(t!("menuedit.prop_window_pct")));
                    form_lines.push(FormRow::Input {
                        ctrl: FocusControl::WindowPercentInput,
                        text: self.window_percent_input.as_string(),
                        cursor: self.window_percent_input.cursor,
                        selection: self.window_percent_input.selection_range(),
                        scroll_offset: self.window_percent_input.scroll_offset,
                    });
                    form_lines.push(FormRow::Checkbox {
                        ctrl: FocusControl::ShowCommandChk,
                        label: t!("menuedit.chk_show_command"),
                        checked: self.show_command,
                    });
                }

                if self.exec_mode == 2 || self.exec_mode == 3 {
                    form_lines.push(FormRow::Checkbox {
                        ctrl: FocusControl::AltBufferChk,
                        label: t!("menuedit.chk_alt_buffer"),
                        checked: self.alt_buffer,
                    });
                }
                form_lines.push(FormRow::Checkbox {
                    ctrl: FocusControl::QuietChk,
                    label: t!("menuedit.chk_quiet"),
                    checked: self.quiet,
                });
            }

            if self.current_type == "editor" {
                form_lines.push(FormRow::Checkbox {
                    ctrl: FocusControl::NoFormattingChk,
                    label: t!("menuedit.chk_no_formatting"),
                    checked: self.no_formatting,
                });
                form_lines.push(FormRow::Checkbox {
                    ctrl: FocusControl::ShowWhitespaceChk,
                    label: t!("menuedit.chk_show_whitespace"),
                    checked: self.show_whitespace,
                });
            }

            if matches!(self.current_type.as_str(), "command" | "script") {
                form_lines.push(FormRow::Checkbox {
                    ctrl: FocusControl::MaskedChk,
                    label: t!("menuedit.chk_masked"),
                    checked: self.masked,
                });
            }

            if !self.is_nav_type() {
                form_lines.push(FormRow::Checkbox {
                    ctrl: FocusControl::RefreshChk,
                    label: t!("menuedit.chk_refresh"),
                    checked: self.refresh,
                });
                form_lines.push(FormRow::Checkbox {
                    ctrl: FocusControl::ExternalChk,
                    label: t!("menuedit.chk_external"),
                    checked: self.external,
                });
            }

            form_lines.push(FormRow::Label(t!("menuedit.prop_preview")));
            // Live item preview
            let title = self.title_input.as_string();
            let icon = self.icon_input.as_string();
            let mut preview_item = self.item.clone();
            preview_item.label = if title.is_empty() {
                "(No Title)".to_string()
            } else {
                title
            };
            preview_item.icon = if icon.is_empty() { None } else { Some(icon) };
            let preview_str = render_item_preview_line(
                &preview_item,
                (inner_width.saturating_sub(6) as usize).min(60),
            );
            form_lines.push(FormRow::PreviewBox(preview_str));
        }

        form_lines
    }

    /// Renders the property editor modal with live previews and scrollable form.
    pub fn render(&mut self, area: Rect, styles: &ResolvedThemeStyles, buf: &mut Buffer) -> Rect {
        let dialog_w = 86.min(area.width.saturating_sub(4));
        let dialog_h = 32.min(area.height.saturating_sub(2));

        let title_header = format!(
            " {} ",
            t!(
                "menuedit.edit_properties",
                type => self.current_type.to_uppercase()
            )
        );
        let layout = bashmenu_tui::active_modal_layout(bashmenu_tui::ModalLayoutKind::ItemEdit);
        let flags = bashmenu_tui::ModalEvalFlags::default();
        let geom = bashmenu_tui::render_modal_with_layout(
            area,
            dialog_w,
            dialog_h,
            &title_header,
            styles,
            buf,
            &layout,
            &flags,
        );
        let inner = geom.inner_rect;

        if inner.width < 30 || inner.height < 10 {
            return inner;
        }

        let cur_ctrl = self.current_control();

        // 1. Top Type Header Row inside solved item-type-bar slot
        let type_rect = geom
            .slot("item-type-bar")
            .unwrap_or_else(|| Rect::new(inner.x, inner.y, inner.width, 1));
        let type_row_y = type_rect.y;
        let is_type_btn_active = cur_ctrl == FocusControl::ChangeTypeBtn;
        let type_str = format!(
            " {}: {:<36}",
            t!("menuedit.prop_type"),
            self.get_type_display_str()
        );
        buf.set_string(
            type_rect.x + 1,
            type_row_y,
            &type_str,
            styles.text.add_modifier(Modifier::BOLD),
        );

        let type_btn_text = format!(" [{} (CTRL+T)] ", t!("menuedit.change_type"));
        let type_btn_x =
            (type_rect.x + type_rect.width).saturating_sub(type_btn_text.len() as u16 + 2);
        let type_btn_style = if is_type_btn_active {
            styles.highlight.add_modifier(Modifier::BOLD)
        } else {
            styles.accent.add_modifier(Modifier::BOLD)
        };
        buf.set_string(type_btn_x, type_row_y, type_btn_text, type_btn_style);

        // Divider under type header (only fallback if modal-itemedit.html omitted <hr />)
        if geom.dividers.is_empty() {
            let div_line = "─".repeat(inner.width.saturating_sub(2) as usize);
            buf.set_string(inner.x + 1, inner.y + 1, &div_line, styles.divider);
        }

        // 2. Scrollable Viewport bounds from solved item-form slot
        let form_rect = geom.slot("item-form").unwrap_or_else(|| {
            Rect::new(
                inner.x,
                inner.y + 2,
                inner.width,
                inner.height.saturating_sub(6),
            )
        });
        let form_start_y = form_rect.y;
        let form_h = form_rect.height as usize;

        let form_lines = self.build_form_lines(inner.width);

        // Adjust scroll offset to keep active control in view
        let active_row_idx = form_lines.iter().position(|r| r.has_ctrl(cur_ctrl));
        let mut scroll = self.scroll_offset;
        if let Some(pos) = active_row_idx {
            if pos < scroll {
                scroll = pos;
            } else if pos >= scroll + form_h && form_h > 0 {
                scroll = pos.saturating_sub(form_h - 1);
            }
        }
        let max_scroll = form_lines.len().saturating_sub(form_h);
        self.last_max_scroll = Some(max_scroll);
        scroll = scroll.min(max_scroll);
        self.scroll_offset = scroll;

        // Ensure active text input cursor is horizontally visible
        let avail_w = inner.width.saturating_sub(4) as usize;
        let field_w = avail_w.saturating_sub(4);
        let browse_btn = format!(" [{}] ", t!("common.buttons.browse"));
        let inp_w = avail_w.saturating_sub(browse_btn.len() + 4);
        let shows_action_browse = self.shows_action_browse();
        if let Some(inp) = self.get_text_input_mut(cur_ctrl) {
            let w = if matches!(
                cur_ctrl,
                FocusControl::ActionInput
                    | FocusControl::OnYesInput
                    | FocusControl::OnNoInput
                    | FocusControl::TemplateInput
                    | FocusControl::TargetInput
                    | FocusControl::StartDirInput
            ) && shows_action_browse
            {
                inp_w
            } else {
                field_w
            };
            inp.ensure_cursor_visible(w);
        }

        // Render visible form rows
        for (i, row) in form_lines.iter().skip(scroll).take(form_h).enumerate() {
            let y = form_start_y + i as u16;
            row.render(inner, y, cur_ctrl, styles, buf);
        }

        // Form viewport scroll indicators
        if scroll > 0 {
            buf.set_string(
                inner.x + inner.width.saturating_sub(3),
                form_start_y,
                "▲",
                styles.scrollbar.add_modifier(Modifier::BOLD),
            );
        }
        if scroll + form_h < form_lines.len() {
            buf.set_string(
                inner.x + inner.width.saturating_sub(3),
                form_start_y + form_h as u16 - 1,
                "▼",
                styles.scrollbar.add_modifier(Modifier::BOLD),
            );
        }

        // 3. Action Buttons Row (OK / Cancel) inside solved modal-buttons slot
        if let Some(btn_rect) = geom.slot("modal-buttons") {
            let btn_y = btn_rect.y;
            let is_ok_active = cur_ctrl == FocusControl::SaveBtn;
            let is_cancel_active = cur_ctrl == FocusControl::CancelBtn;

            let ok_text = format!(" [ {} ] ", t!("common.buttons.ok"));
            let cancel_text = format!(" [ {} ] ", t!("common.buttons.cancel"));
            let total_btn_w = ok_text.len() + cancel_text.len() + 4;
            let start_btn_x = btn_rect.x + (btn_rect.width.saturating_sub(total_btn_w as u16)) / 2;

            let ok_style = if is_ok_active {
                styles.highlight.add_modifier(Modifier::BOLD)
            } else {
                styles.modal_yes_button.add_modifier(Modifier::BOLD)
            };
            let cancel_style = if is_cancel_active {
                styles.highlight.add_modifier(Modifier::BOLD)
            } else {
                styles.modal_cancel_button
            };

            buf.set_string(start_btn_x, btn_y, &ok_text, ok_style);
            buf.set_string(
                start_btn_x + ok_text.len() as u16 + 4,
                btn_y,
                &cancel_text,
                cancel_style,
            );
        }

        // 4. Two-Row Footer inside solved modal-footer slot
        if let Some(foot_rect) = geom.slot("modal-footer") {
            let h_help = format!("[F1] {}", t!("common.gutters.help"));
            let h_ok = format!("[F2 / CTRL+S] {}", t!("common.buttons.ok"));
            let h_type = format!("[CTRL+T] {}", t!("menuedit.gutter_type"));
            let h_ascii = format!("[CTRL+A / F3] {}", t!("menuedit.gutter_ascii"));
            let items_r1 = [
                h_help.as_str(),
                h_ok.as_str(),
                h_type.as_str(),
                h_ascii.as_str(),
            ];
            let h_glyphs = format!("[CTRL+N / F4] {}", t!("menuedit.gutter_glyphs"));
            let h_placeholders = format!("[CTRL+P / F5] {}", t!("menuedit.gutter_placeholders"));
            let h_cancel = format!("[ESC / C] {}", t!("common.buttons.cancel"));
            let items_r2 = [
                h_glyphs.as_str(),
                h_placeholders.as_str(),
                h_cancel.as_str(),
            ];

            let footer_w = foot_rect.width.saturating_sub(2) as usize;
            let spread_r1 = bashmenu_tui::format_spread_gutter_line(&items_r1, footer_w);
            let spread_r2 = bashmenu_tui::format_spread_gutter_line(&items_r2, footer_w);

            buf.set_string(foot_rect.x + 1, foot_rect.y, spread_r1, styles.help_text);
            if foot_rect.height >= 2 {
                buf.set_string(
                    foot_rect.x + 1,
                    foot_rect.y + 1,
                    spread_r2,
                    styles.help_text,
                );
            }
        }

        inner
    }
}

/// Helper enum for form rows within the modal viewport
pub enum FormRow {
    /// Static section heading or descriptor label
    Label(String),
    /// Single-line text input field
    Input {
        ctrl: FocusControl,
        text: String,
        cursor: usize,
        selection: Option<(usize, usize)>,
        scroll_offset: usize,
    },
    /// Visual line row inside a multi-line text input buffer
    MultiLineInputRow {
        ctrl: FocusControl,
        line_index: usize,
        text: String,
        cursor: Option<usize>,
        selection: Option<(usize, usize)>,
        is_focused_line: bool,
        has_more_above: bool,
        has_more_below: bool,
    },
    /// Text input field with an attached browse button
    InputWithBrowse {
        input_ctrl: FocusControl,
        text: String,
        cursor: usize,
        selection: Option<(usize, usize)>,
        btn_ctrl: FocusControl,
        scroll_offset: usize,
    },
    /// Execution mode radio button or toggle
    ExecMode { mode: usize, is_active: bool },
    /// Boolean checkbox toggle row
    Checkbox {
        ctrl: FocusControl,
        label: String,
        checked: bool,
    },
    /// Live rendered preview container box
    PreviewBox(String),
}

impl FormRow {
    /// Returns true if this form row contains or matches the specified focus control target.
    fn has_ctrl(&self, ctrl: FocusControl) -> bool {
        match self {
            FormRow::Input { ctrl: c, .. } => *c == ctrl,
            FormRow::MultiLineInputRow {
                ctrl: c,
                is_focused_line,
                ..
            } => *c == ctrl && *is_focused_line,
            FormRow::InputWithBrowse {
                input_ctrl,
                btn_ctrl,
                ..
            } => *input_ctrl == ctrl || *btn_ctrl == ctrl,
            FormRow::ExecMode { is_active, .. } => *is_active,
            FormRow::Checkbox { ctrl: c, .. } => *c == ctrl,
            _ => false,
        }
    }

    /// Renders this form row at vertical coordinate `y` within the modal's inner area.
    fn render(
        &self,
        inner: Rect,
        y: u16,
        active_ctrl: FocusControl,
        styles: &ResolvedThemeStyles,
        buf: &mut Buffer,
    ) {
        let avail_w = inner.width.saturating_sub(4) as usize;
        match self {
            FormRow::Label(lbl) => {
                let clipped_lbl: String = lbl.chars().take(avail_w).collect();
                buf.set_string(
                    inner.x + 2,
                    y,
                    &clipped_lbl,
                    styles.text.add_modifier(Modifier::BOLD),
                );
            }
            FormRow::Input {
                ctrl,
                text,
                cursor,
                selection,
                scroll_offset,
            } => {
                let is_active = *ctrl == active_ctrl;
                let box_style = if is_active {
                    styles.input_box.add_modifier(Modifier::BOLD)
                } else {
                    styles.input_box_unfocused
                };
                let field_w = avail_w.saturating_sub(4);
                let char_count = text.chars().count();
                let safe_cursor = (*cursor).min(char_count);
                let scroll = if is_active {
                    if safe_cursor < *scroll_offset {
                        safe_cursor
                    } else if safe_cursor >= *scroll_offset + field_w && field_w > 0 {
                        safe_cursor.saturating_sub(field_w) + 1
                    } else {
                        *scroll_offset
                    }
                } else {
                    0
                };

                let vis_chars: Vec<char> = text.chars().skip(scroll).take(field_w).collect();
                let mut display_chars = vis_chars;
                while display_chars.len() < field_w {
                    display_chars.push(' ');
                }
                let display_str: String = display_chars.into_iter().collect();
                let full_display = if !is_active && styles.use_unfocused_input_brackets {
                    format!("[{}]", display_str)
                } else {
                    format!(" {} ", display_str)
                };
                buf.set_string(inner.x + 2, y, &full_display, box_style);

                if is_active {
                    if let Some((start, end)) = selection {
                        let s = (*start).min(char_count);
                        let e = (*end).min(char_count);
                        for idx in s..e {
                            if idx >= scroll && idx < scroll + field_w {
                                let rel = idx - scroll;
                                let cur_x = inner.x + 3 + rel as u16;
                                if cur_x < inner.x + inner.width - 2 {
                                    buf[(cur_x, y)].set_style(styles.selection);
                                }
                            }
                        }
                    }

                    if safe_cursor >= scroll && safe_cursor < scroll + field_w {
                        let rel = safe_cursor - scroll;
                        let cur_x = inner.x + 3 + rel as u16;
                        if cur_x < inner.x + inner.width - 2 {
                            buf[(cur_x, y)]
                                .set_style(ResolvedThemeStyles::cursor_style_for(box_style));
                        }
                    }
                }
            }
            FormRow::MultiLineInputRow {
                ctrl,
                text,
                cursor,
                selection,
                is_focused_line,
                has_more_above,
                has_more_below,
                ..
            } => {
                let is_ctrl_active = *ctrl == active_ctrl;
                let line_active = is_ctrl_active && *is_focused_line;
                let box_style = if line_active {
                    styles.input_box.add_modifier(Modifier::BOLD)
                } else {
                    styles.input_box_unfocused
                };

                let content_w = avail_w.saturating_sub(4);
                let chars_vec: Vec<char> = text.chars().collect();
                let char_count = chars_vec.len();

                let scroll_col = if line_active {
                    if let Some(col) = cursor {
                        let c = (*col).min(char_count);
                        if c >= content_w && content_w > 0 {
                            c.saturating_sub(content_w) + 1
                        } else {
                            0
                        }
                    } else {
                        0
                    }
                } else {
                    0
                };

                let mut chars: Vec<char> = chars_vec
                    .into_iter()
                    .skip(scroll_col)
                    .take(content_w)
                    .collect();
                while chars.len() < content_w {
                    chars.push(' ');
                }

                if *has_more_above && chars.len() >= 3 {
                    let len = chars.len();
                    chars[len - 3] = ' ';
                    chars[len - 2] = '▲';
                    chars[len - 1] = ' ';
                } else if *has_more_below && chars.len() >= 3 {
                    let len = chars.len();
                    chars[len - 3] = ' ';
                    chars[len - 2] = '▼';
                    chars[len - 1] = ' ';
                }

                let line_content: String = chars.into_iter().collect();
                let display_str = format!(" {} ", line_content);
                buf.set_string(inner.x + 2, y, &display_str, box_style);

                if is_ctrl_active {
                    if let Some((start, end)) = selection {
                        let s = (*start).min(char_count);
                        let e = (*end).min(char_count);
                        for idx in s..e {
                            if idx >= scroll_col && idx < scroll_col + content_w {
                                let rel = idx - scroll_col;
                                let cur_x = inner.x + 3 + rel as u16;
                                if cur_x < inner.x + 2 + content_w as u16 + 1 {
                                    buf[(cur_x, y)].set_style(styles.selection);
                                }
                            }
                        }
                    }
                }

                if line_active {
                    if let Some(col) = cursor {
                        let c = (*col).min(char_count);
                        if c >= scroll_col && c < scroll_col + content_w {
                            let rel = c - scroll_col;
                            let cur_x = inner.x + 3 + rel as u16;
                            if cur_x < inner.x + 2 + content_w as u16 + 1 {
                                buf[(cur_x, y)]
                                    .set_style(ResolvedThemeStyles::cursor_style_for(box_style));
                            }
                        }
                    }
                }
            }
            FormRow::InputWithBrowse {
                input_ctrl,
                text,
                cursor,
                selection,
                btn_ctrl,
                scroll_offset,
            } => {
                let is_inp_active = *input_ctrl == active_ctrl;
                let is_btn_active = *btn_ctrl == active_ctrl;

                let browse_btn = format!(" [{}] ", t!("common.buttons.browse"));
                let inp_w = avail_w.saturating_sub(browse_btn.len() + 4);

                let inp_style = if is_inp_active {
                    styles.input_box.add_modifier(Modifier::BOLD)
                } else {
                    styles.input_box_unfocused
                };

                let char_count = text.chars().count();
                let safe_cursor = (*cursor).min(char_count);
                let scroll = if is_inp_active {
                    if safe_cursor < *scroll_offset {
                        safe_cursor
                    } else if safe_cursor >= *scroll_offset + inp_w && inp_w > 0 {
                        safe_cursor.saturating_sub(inp_w) + 1
                    } else {
                        *scroll_offset
                    }
                } else {
                    0
                };

                let vis_chars: Vec<char> = text.chars().skip(scroll).take(inp_w).collect();
                let mut display_chars = vis_chars;
                while display_chars.len() < inp_w {
                    display_chars.push(' ');
                }
                let display_str: String = display_chars.into_iter().collect();
                let full_display = if !is_inp_active && styles.use_unfocused_input_brackets {
                    format!("[{}]", display_str)
                } else {
                    format!(" {} ", display_str)
                };
                buf.set_string(inner.x + 2, y, &full_display, inp_style);

                if is_inp_active {
                    if let Some((start, end)) = selection {
                        let s = (*start).min(char_count);
                        let e = (*end).min(char_count);
                        for idx in s..e {
                            if idx >= scroll && idx < scroll + inp_w {
                                let rel = idx - scroll;
                                let cur_x = inner.x + 3 + rel as u16;
                                if cur_x < inner.x + 2 + inp_w as u16 + 2 {
                                    buf[(cur_x, y)].set_style(styles.selection);
                                }
                            }
                        }
                    }

                    if safe_cursor >= scroll && safe_cursor < scroll + inp_w {
                        let rel = safe_cursor - scroll;
                        let cur_x = inner.x + 3 + rel as u16;
                        if cur_x < inner.x + 2 + inp_w as u16 + 2 {
                            buf[(cur_x, y)]
                                .set_style(ResolvedThemeStyles::cursor_style_for(inp_style));
                        }
                    }
                }

                let btn_x = inner.x + 2 + inp_w as u16 + 3;
                let btn_style = if is_btn_active {
                    styles.highlight.add_modifier(Modifier::BOLD)
                } else {
                    styles.accent.add_modifier(Modifier::BOLD)
                };
                buf.set_string(btn_x, y, browse_btn, btn_style);
            }
            FormRow::ExecMode { mode, is_active } => {
                let mode_str = match mode {
                    0 => format!(" ● \u{f09e} {} ", t!("menuedit.mode_streaming")),
                    1 => format!(" ● \u{f075} {} ", t!("menuedit.mode_interactive")),
                    3 => " ● \u{f03e} bm-kitty Console (Kitty Graphics / FB0) ".to_string(),
                    _ => format!(" ● \u{f120} {} ", t!("menuedit.mode_console")),
                };
                let style = if *is_active {
                    styles.highlight.add_modifier(Modifier::BOLD)
                } else {
                    styles.text
                };
                let clipped_mode: String = mode_str.chars().take(avail_w).collect();
                buf.set_string(inner.x + 2, y, &clipped_mode, style);
            }
            FormRow::Checkbox {
                ctrl,
                label,
                checked,
            } => {
                let is_active = *ctrl == active_ctrl;
                let mark = if *checked { "[X]" } else { "[ ]" };
                let chk_str = format!(" {} {}", mark, label);
                let style = if is_active {
                    styles.highlight.add_modifier(Modifier::BOLD)
                } else {
                    styles.text
                };
                let clipped_chk: String = chk_str.chars().take(avail_w).collect();
                buf.set_string(inner.x + 2, y, &clipped_chk, style);
            }
            FormRow::PreviewBox(preview) => {
                let b = &styles.borders;
                let border_style = Style::default().fg(styles.border).bg(styles.background);
                let mut text_style = styles.text.add_modifier(Modifier::BOLD);
                if text_style.bg.is_none() || text_style.bg == Some(Color::Reset) {
                    text_style = text_style.bg(styles.background);
                }
                let target_w = avail_w.saturating_sub(4);
                let clipped_preview: String = preview.chars().take(target_w).collect();
                let top_str = format!(
                    "{}{}{}",
                    b.border_top_left,
                    b.border_horizontal_top.repeat(target_w + 2),
                    b.border_top_right
                );
                let inner_content = format!(" {:<width$} ", clipped_preview, width = target_w);
                let content_line = ratatui::text::Line::from(vec![
                    ratatui::text::Span::styled(b.border_vertical_left.clone(), border_style),
                    ratatui::text::Span::styled(inner_content, text_style),
                    ratatui::text::Span::styled(b.border_vertical_right.clone(), border_style),
                ]);
                buf.set_string(inner.x + 2, y.saturating_sub(1), &top_str, border_style);
                buf.set_line(inner.x + 2, y, &content_line, avail_w as u16);
            }
        }
    }
}

/// Renders a single menu item preview line clamped to `avail_w` columns.
pub fn render_item_preview_line(item: &MenuItem, avail_w: usize) -> String {
    let cfg = BashMenuConfig::default();
    let ctx = MacroContext::new(&cfg).with_allow_command_macros(false);
    let expanded_title = interpolate_placeholders(&item.label, &ctx);
    let (left_raw, right_raw) = split_label_brackets(&expanded_title);
    let left_clean = strip_bbcode(left_raw);
    let right_clean = strip_bbcode(right_raw);

    let raw_icon = item
        .icon
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(bashmenu_core::DEFAULT_ITEM_ICON);
    let exp_icon = interpolate_placeholders(raw_icon, &ctx);
    let use_nerd = cfg.settings.use_nerd_fonts.unwrap_or(true);
    let icon_str = bashmenu_core::format_icon_slot(Some(&exp_icon), use_nerd);

    let prefix = format!("  1.  {}", icon_str);
    let prefix_len = visible_text_len(&prefix);
    let left_len = visible_text_len(&left_clean);
    let right_len = visible_text_len(&right_clean);

    if !right_clean.is_empty() {
        let total = prefix_len + left_len + right_len;
        if total < avail_w {
            let spacer_len = avail_w.saturating_sub(total);
            format!(
                "{}{}{}{}",
                prefix,
                left_clean,
                " ".repeat(spacer_len),
                right_clean
            )
        } else {
            format!("{} {} {}", prefix, left_clean, right_clean)
        }
    } else {
        format!("{}{}", prefix, left_clean)
    }
}

#[cfg(test)]
mod imh_browse_tests {
    use super::*;
    use bashmenu_core::MenuItem;

    #[test]
    fn imh_types_expose_action_browse_button() {
        let item = MenuItem {
            label: "Demo IMH".to_string(),
            ..Default::default()
        };
        for item_type in ["imarkdown", "imh", "ihtml"] {
            let mut modal = ItemEditModal::new(&item);
            modal.current_type = item_type.to_string();
            assert!(
                modal.shows_action_browse(),
                "expected shows_action_browse() == true for type '{item_type}'"
            );
            assert!(
                modal
                    .focus_controls()
                    .contains(&FocusControl::ActionBrowseBtn),
                "expected FocusControl::ActionBrowseBtn in focus_controls() for type '{item_type}'"
            );
        }
    }
}

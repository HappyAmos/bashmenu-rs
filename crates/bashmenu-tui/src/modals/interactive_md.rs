//! Interactive Markdown form modal rendering multi-page (`{clear}`) static
//! Markdown alongside embedded `{input:...}` and `{button:...}` controls.

use super::frame::{is_close_button_clicked, render_modal_scrollbar};
use crate::style::ResolvedThemeStyles;
use bashmenu_core::{
    expand_script_args_with_doc_vars, substitute_id_placeholders,
    substitute_var_and_id_placeholders, t, ButtonSpec, ButtonType, CheckboxSpec, InputFieldSpec,
    MarkdownFormBlock, PageMeta, RadioLayout, RadioSpec,
};
use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Action emitted by [`InteractiveMarkdownModal`] on user input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InteractiveFormAction {
    /// A `submit` / `ok` button (or fallback `[ OK ]`) was activated.
    Continue {
        /// Optional reserved `bashmenu-bash:id="..."` block to run.
        action: Option<String>,
        /// Expanded positional arguments (`$1`, `$2`, ...) from `args="..."`.
        args: Vec<String>,
        /// Committed `id -> value` map across all visited pages.
        vars: HashMap<String, String>,
    },
    /// An in-place `action` / `button` control was activated (stays on current page).
    RunInPlace {
        /// Optional reserved `bashmenu-bash:id="..."` block to run.
        action: Option<String>,
        /// Expanded positional arguments (`$1`, `$2`, ...) from `args="..."`.
        args: Vec<String>,
        /// Committed `id -> value` map across all visited pages.
        vars: HashMap<String, String>,
    },
    /// A `back` button (or `action="{back}"`) was activated.
    NavigateBack {
        /// Optional reserved `bashmenu-bash:id="..."` block to run before navigating.
        action: Option<String>,
        /// Expanded positional arguments (`$1`, `$2`, ...) from `args="..."`.
        args: Vec<String>,
        /// Committed `id -> value` map across all visited pages.
        vars: HashMap<String, String>,
    },
    /// A `forward` / `next` button (or `action="{forward}"`) was activated.
    NavigateForward {
        /// Optional reserved `bashmenu-bash:id="..."` block to run before navigating.
        action: Option<String>,
        /// Expanded positional arguments (`$1`, `$2`, ...) from `args="..."`.
        args: Vec<String>,
        /// Committed `id -> value` map across all visited pages.
        vars: HashMap<String, String>,
    },
    /// A button with `page="<id>"` was activated to jump to a named `{page: id="..."}`.
    NavigateToPage {
        /// Target page ID to jump to.
        page_id: String,
        /// Optional reserved `bashmenu-bash:id="..."` block to run before jumping.
        action: Option<String>,
        /// Expanded positional arguments (`$1`, `$2`, ...) from `args="..."`.
        args: Vec<String>,
        /// Committed `id -> value` map across all visited pages.
        vars: HashMap<String, String>,
    },
    /// A `clipboard-copy` button was activated to copy `data` to the system clipboard.
    ClipboardCopy {
        /// Expanded text payload from `data="..."` (with `{id:...}` and `{concat:...}` resolved).
        data: String,
        /// Optional reserved `bashmenu-bash:id="..."` block to run after copying.
        action: Option<String>,
        /// Expanded positional arguments (`$1`, `$2`, ...) from `args="..."`.
        args: Vec<String>,
        /// Committed `id -> value` map across all visited pages.
        vars: HashMap<String, String>,
    },
    /// A `cancel` button (or `Esc` / `[X]`) was activated.
    Cancel {
        /// Optional reserved `bashmenu-bash:id="..."` cleanup block to run.
        action: Option<String>,
        /// Expanded positional arguments (`$1`, `$2`, ...) from `args="..."`.
        args: Vec<String>,
        /// Committed `id -> value` map across all visited pages.
        vars: HashMap<String, String>,
    },
}

/// Active focus target on the current form page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormFocus {
    /// Focused on `fields[idx]`.
    Input(usize),
    /// Focused on `radios[idx]`.
    Radio(usize),
    /// Focused on `checkboxes[idx]`.
    Checkbox(usize),
    /// Focused on `buttons[idx]` (an inline `{button:...}` control).
    Button(usize),
    /// Focused on the fallback footer `[ OK ]` button (only when page has no `{button:...}`).
    FallbackOk,
}

/// Runtime state for an embedded `{radio:...}` option group.
#[derive(Debug, Clone)]
pub struct RadioFieldState {
    /// Original parsed radio specification.
    pub spec: RadioSpec,
    /// Currently selected option index (`0..spec.options.len()`).
    pub selected: usize,
}

impl RadioFieldState {
    /// Creates a radio state initialized to `spec.default_index`.
    pub fn from_spec(spec: RadioSpec) -> Self {
        let selected = if spec.options.is_empty() {
            0
        } else {
            spec.default_index.min(spec.options.len() - 1)
        };
        Self { spec, selected }
    }

    /// Returns the currently selected option text.
    pub fn value(&self) -> String {
        self.spec.value_at(self.selected).to_string()
    }
}

/// Runtime state for an embedded `{checkbox:...}` boolean toggle.
#[derive(Debug, Clone)]
pub struct CheckboxFieldState {
    /// Original parsed checkbox specification.
    pub spec: CheckboxSpec,
    /// Current checked state.
    pub checked: bool,
}

impl CheckboxFieldState {
    /// Creates a checkbox state initialized to `spec.default_checked`.
    pub fn from_spec(spec: CheckboxSpec) -> Self {
        let checked = spec.default_checked;
        Self { spec, checked }
    }

    /// Returns `"true"` or `"false"`.
    pub fn value(&self) -> String {
        if self.checked {
            "true".to_string()
        } else {
            "false".to_string()
        }
    }
}

/// Editable runtime state for a single embedded `{input:...}` widget.
#[derive(Debug, Clone)]
pub struct InputFieldState {
    /// Original parsed field specification (`id`, `width`, `multiline`, `scrollbar`, `height`).
    pub spec: InputFieldSpec,
    /// Logical text lines (always length >= 1; single element when `!spec.multiline`).
    pub lines: Vec<String>,
    /// Active cursor row (`0..lines.len()`).
    pub cursor_row: usize,
    /// Active cursor column in Unicode scalar values.
    pub cursor_col: usize,
    /// Vertical scroll offset for multi-line inputs.
    pub scroll_y: usize,
    /// Horizontal scroll offset for single-line inputs.
    pub scroll_x: usize,
    /// True once the user has manually edited this field.
    pub dirty: bool,
}

impl InputFieldState {
    /// Creates an editable input state pre-populated with `spec.default_value`.
    pub fn from_spec(spec: InputFieldSpec) -> Self {
        let initial = spec.default_value.clone();
        Self::from_spec_with_initial(spec, &initial)
    }

    /// Creates an editable input state pre-populated with `initial` while keeping
    /// `spec.default_value` intact as the original template.
    pub fn from_spec_with_initial(spec: InputFieldSpec, initial: &str) -> Self {
        let lines: Vec<String> = if spec.multiline {
            if initial.is_empty() {
                vec![String::new()]
            } else {
                initial.lines().map(String::from).collect()
            }
        } else {
            vec![initial.replace(['\r', '\n'], " ")]
        };
        let cursor_row = lines.len().saturating_sub(1);
        let cursor_col = lines[cursor_row].chars().count();
        Self {
            spec,
            lines,
            cursor_row,
            cursor_col,
            scroll_y: 0,
            scroll_x: 0,
            dirty: false,
        }
    }

    /// Returns the combined string value of this field.
    pub fn value(&self) -> String {
        self.lines.join("\n")
    }

    /// Visible row height of this input box (`1` for single-line, `spec.height` for multi-line).
    pub fn visible_rows(&self) -> usize {
        if self.spec.multiline {
            (self.spec.height as usize).max(1)
        } else {
            1
        }
    }

    fn byte_index_at(line: &str, char_col: usize) -> usize {
        line.char_indices()
            .nth(char_col)
            .map(|(i, _)| i)
            .unwrap_or(line.len())
    }

    /// Inserts a character at the active cursor position.
    pub fn insert_char(&mut self, ch: char) {
        if !self.spec.multiline && (ch == '\n' || ch == '\r') {
            return;
        }
        self.dirty = true;
        if ch == '\n' {
            let line = &mut self.lines[self.cursor_row];
            let byte_idx = Self::byte_index_at(line, self.cursor_col);
            let tail = line.split_off(byte_idx);
            self.cursor_row += 1;
            self.cursor_col = 0;
            self.lines.insert(self.cursor_row, tail);
            self.ensure_cursor_visible();
            return;
        }
        let line = &mut self.lines[self.cursor_row];
        let byte_idx = Self::byte_index_at(line, self.cursor_col);
        line.insert(byte_idx, ch);
        self.cursor_col += 1;
    }

    /// Pastes text at the cursor, normalizing `\r\n` / `\r`.
    pub fn paste(&mut self, text: &str) {
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        for ch in normalized.chars() {
            if !self.spec.multiline && ch == '\n' {
                self.insert_char(' ');
            } else {
                self.insert_char(ch);
            }
        }
    }

    /// Deletes the character immediately before the cursor (joining lines if multiline).
    pub fn backspace(&mut self) {
        if self.cursor_col > 0 {
            let line = &mut self.lines[self.cursor_row];
            let start = Self::byte_index_at(line, self.cursor_col - 1);
            let end = Self::byte_index_at(line, self.cursor_col);
            line.replace_range(start..end, "");
            self.cursor_col -= 1;
            self.dirty = true;
        } else if self.spec.multiline && self.cursor_row > 0 {
            let removed = self.lines.remove(self.cursor_row);
            self.cursor_row -= 1;
            let prev_len = self.lines[self.cursor_row].chars().count();
            self.lines[self.cursor_row].push_str(&removed);
            self.cursor_col = prev_len;
            self.ensure_cursor_visible();
            self.dirty = true;
        }
    }

    /// Deletes the character at the cursor (joining next line if multiline).
    pub fn delete(&mut self) {
        let len = self.lines[self.cursor_row].chars().count();
        if self.cursor_col < len {
            let line = &mut self.lines[self.cursor_row];
            let start = Self::byte_index_at(line, self.cursor_col);
            let end = Self::byte_index_at(line, self.cursor_col + 1);
            line.replace_range(start..end, "");
            self.dirty = true;
        } else if self.spec.multiline && self.cursor_row + 1 < self.lines.len() {
            let next = self.lines.remove(self.cursor_row + 1);
            self.lines[self.cursor_row].push_str(&next);
            self.dirty = true;
        }
    }

    /// Moves cursor vertically within a multi-line input.
    pub fn move_vertical(&mut self, delta: isize) {
        if !self.spec.multiline {
            return;
        }
        let target = (self.cursor_row as isize + delta)
            .clamp(0, self.lines.len().saturating_sub(1) as isize) as usize;
        self.cursor_row = target;
        let line_len = self.lines[self.cursor_row].chars().count();
        self.cursor_col = self.cursor_col.min(line_len);
        self.ensure_cursor_visible();
    }

    /// Ensures `scroll_y` keeps `cursor_row` inside the visible multi-line viewport.
    pub fn ensure_cursor_visible(&mut self) {
        let vis = self.visible_rows();
        if self.cursor_row < self.scroll_y {
            self.scroll_y = self.cursor_row;
        } else if self.cursor_row >= self.scroll_y + vis {
            self.scroll_y = self.cursor_row + 1 - vis;
        }
    }
}

/// Interactive multi-page Markdown form modal with `{input:...}` and `{button:...}`.
#[derive(Debug, Clone)]
pub struct InteractiveMarkdownModal {
    /// Dialog title header (empty string omits title badge).
    pub title: String,
    /// Optional window width as percentage of terminal width (`1..=100`).
    pub width_percent: Option<u16>,
    /// Optional window height as percentage of terminal height (`1..=100`).
    pub height_percent: Option<u16>,
    /// Ordered pages separated by `{page}` / `{clear}`.
    pub pages: Vec<Vec<MarkdownFormBlock>>,
    /// Per-page metadata (`id`, `title`) parallel to [`Self::pages`].
    pub page_meta: Vec<PageMeta>,
    /// Index of the currently displayed page (`0..pages.len()`).
    pub current_page: usize,
    /// `(page_idx, run_idx)` pairs for `{run:...}` blocks that have already fired once.
    pub executed_runs: HashSet<(usize, usize)>,
    /// Warning-colored error messages pinned at the top of the current page.
    pub error_banners: Vec<String>,
    /// Runtime state for each [`MarkdownFormBlock::Input`] on the current page.
    pub fields: Vec<InputFieldState>,
    /// Runtime state for each [`MarkdownFormBlock::Radio`] on the current page.
    pub radios: Vec<RadioFieldState>,
    /// Runtime state for each [`MarkdownFormBlock::Checkbox`] on the current page.
    pub checkboxes: Vec<CheckboxFieldState>,
    /// Flattened list of [`ButtonSpec`] controls on the current page.
    pub buttons: Vec<ButtonSpec>,
    /// Committed `id -> value` map persisted across pages for `{id:<name>}` interpolation.
    pub committed_vars: HashMap<String, String>,
    /// Read-only document parameters (`{var:<name>}`) merged from frontmatter `vars:`,
    /// `<body data-*>`, and caller overrides (menu `vars:` / CLI `--var`).
    pub doc_vars: BTreeMap<String, String>,
    /// Active focus target on the current page.
    pub focus: FormFocus,
    /// Outer modal vertical scroll offset in rows.
    pub scroll_offset: usize,
    /// Maximum outer modal scroll offset recorded during the last render pass.
    last_max_scroll: Cell<Option<usize>>,
    /// Outer modal content viewport height recorded during the last render pass.
    last_content_h: Cell<Option<usize>>,
    /// Cached screen rectangles for each rendered input field (for mouse hit-testing).
    last_field_rects: RefCell<Vec<Rect>>,
    /// Cached screen rectangles for each radio option `[radio_idx][opt_idx]`.
    last_radio_rects: RefCell<Vec<Vec<Rect>>>,
    /// Cached screen rectangles for each checkbox row.
    last_checkbox_rects: RefCell<Vec<Rect>>,
    /// Cached screen rectangles for each rendered inline button.
    last_button_rects: RefCell<Vec<Rect>>,
    /// Cached fallback `[ OK ]` button screen rectangle.
    last_ok_rect: RefCell<Option<Rect>>,
    /// Cached `(focus_target, start_vrow, end_vrow)` spans from the last render pass
    /// so `Tab` / `Shift+Tab` auto-scrolls the viewport to keep focused controls visible.
    last_focus_vrows: RefCell<Vec<(FormFocus, usize, usize)>>,
    /// Optional active background task label shown with an animated spinner in the title bar.
    busy_label: Option<String>,
    /// Spinner animation style used when [`Self::busy_label`] is active.
    spinner_style: crate::spinner::SpinnerStyle,
}

impl InteractiveMarkdownModal {
    /// Constructs a single-page interactive Markdown form modal from parsed blocks.
    pub fn new(title: impl Into<String>, blocks: Vec<MarkdownFormBlock>) -> Self {
        Self::from_pages(title, vec![blocks])
    }

    /// Constructs a multi-page interactive Markdown form modal from `{clear}`-delimited pages.
    pub fn from_pages(title: impl Into<String>, mut pages: Vec<Vec<MarkdownFormBlock>>) -> Self {
        if pages.is_empty() {
            pages.push(Vec::new());
        }
        let page_meta = vec![PageMeta::default(); pages.len()];
        let mut modal = Self {
            title: title.into(),
            width_percent: None,
            height_percent: None,
            pages,
            page_meta,
            current_page: 0,
            executed_runs: HashSet::new(),
            error_banners: Vec::new(),
            fields: Vec::new(),
            radios: Vec::new(),
            checkboxes: Vec::new(),
            buttons: Vec::new(),
            committed_vars: HashMap::new(),
            doc_vars: BTreeMap::new(),
            focus: FormFocus::FallbackOk,
            scroll_offset: 0,
            last_max_scroll: Cell::new(None),
            last_content_h: Cell::new(None),
            last_field_rects: RefCell::new(Vec::new()),
            last_radio_rects: RefCell::new(Vec::new()),
            last_checkbox_rects: RefCell::new(Vec::new()),
            last_button_rects: RefCell::new(Vec::new()),
            last_ok_rect: RefCell::new(None),
            last_focus_vrows: RefCell::new(Vec::new()),
            busy_label: None,
            spinner_style: crate::spinner::SpinnerStyle::Braille,
        };
        modal.load_current_page();
        modal
    }

    /// Sets optional percentage-based width and height overrides (`1..=100`).
    pub fn with_dimensions(
        mut self,
        width_percent: Option<u16>,
        height_percent: Option<u16>,
    ) -> Self {
        self.width_percent = width_percent.map(|w| w.clamp(1, 100));
        self.height_percent = height_percent.map(|h| h.clamp(1, 100));
        self
    }

    /// Attaches per-page metadata (`id`, `title`) parsed from `{page:...}` directives.
    pub fn with_page_meta(mut self, mut meta: Vec<PageMeta>) -> Self {
        meta.resize_with(self.pages.len(), PageMeta::default);
        self.page_meta = meta;
        self
    }

    /// Attaches resolved read-only `{var:<name>}` document parameters.
    pub fn with_doc_vars(mut self, doc_vars: BTreeMap<String, String>) -> Self {
        self.doc_vars = doc_vars;
        self
    }

    /// Returns the effective modal title for the current page (preferring
    /// `{page: title="..."}` over the document title, with `{id:...}` expanded).
    pub fn active_title(&self) -> String {
        let raw = self
            .page_meta
            .get(self.current_page)
            .and_then(|m| m.title.as_deref())
            .unwrap_or(&self.title);
        substitute_id_placeholders(raw, &self.committed_vars)
    }

    /// Appends a warning-colored error banner to display at the top of the current page.
    pub fn push_error_banner(&mut self, msg: impl Into<String>) {
        let text = msg.into();
        if !text.trim().is_empty() {
            self.error_banners.push(text);
        }
    }

    /// Clears any warning/error banners pinned at the top of the current page.
    pub fn clear_error_banners(&mut self) {
        self.error_banners.clear();
    }

    /// Marks the modal as busy with an animated spinner and status label.
    pub fn set_busy(&mut self, label: impl Into<String>, style: crate::spinner::SpinnerStyle) {
        self.busy_label = Some(label.into());
        self.spinner_style = style;
    }

    /// Updates the busy label/style only if they differ from the current state.
    /// Returns `true` when changed and a redraw is needed.
    pub fn set_busy_if_changed(
        &mut self,
        label: &str,
        style: crate::spinner::SpinnerStyle,
    ) -> bool {
        if self.busy_label.as_deref() == Some(label) && self.spinner_style == style {
            false
        } else {
            self.busy_label = Some(label.to_string());
            self.spinner_style = style;
            true
        }
    }

    /// Clears the active busy spinner indicator.
    pub fn clear_busy(&mut self) {
        self.busy_label = None;
    }

    /// Returns `true` while an in-place action or background refresh spinner is active.
    pub fn is_busy(&self) -> bool {
        self.busy_label.is_some()
    }

    /// Returns the configured spinner style for this modal.
    pub fn spinner_style(&self) -> crate::spinner::SpinnerStyle {
        self.spinner_style
    }

    /// Returns `true` if the current page contains any inline `[spinner...]` or `<spinner...>` markup.
    pub fn has_inline_spinner(&self) -> bool {
        fn blocks_have_spinner(blocks: &[MarkdownFormBlock]) -> bool {
            for b in blocks {
                match b {
                    MarkdownFormBlock::Text(t) | MarkdownFormBlock::AlignedText { text: t, .. }
                        if crate::bbcode::contains_spinner_markup(t) =>
                    {
                        return true;
                    }
                    MarkdownFormBlock::AlignedGroup { children, .. }
                    | MarkdownFormBlock::Fieldset { children, .. }
                        if blocks_have_spinner(children) =>
                    {
                        return true;
                    }
                    MarkdownFormBlock::Row { cols, .. }
                        if cols.iter().any(|c| blocks_have_spinner(&c.children)) =>
                    {
                        return true;
                    }
                    _ => {}
                }
            }
            false
        }
        self.pages
            .get(self.current_page)
            .is_some_and(|blocks| blocks_have_spinner(blocks))
    }

    /// Collects and marks as executed all unexecuted `{run:...}` directives on
    /// the current page in document order as `(block_id, optional_raw_args)`.
    pub fn take_pending_runs(&mut self) -> Vec<(String, Option<String>)> {
        fn collect_runs(
            blocks: &[MarkdownFormBlock],
            page_idx: usize,
            run_idx: &mut usize,
            executed: &mut std::collections::HashSet<(usize, usize)>,
            pending: &mut Vec<(String, Option<String>)>,
        ) {
            for b in blocks {
                match b {
                    MarkdownFormBlock::Run { id, args } => {
                        if executed.insert((page_idx, *run_idx)) {
                            pending.push((id.clone(), args.clone()));
                        }
                        *run_idx += 1;
                    }
                    MarkdownFormBlock::AlignedGroup { children, .. }
                    | MarkdownFormBlock::Fieldset { children, .. } => {
                        collect_runs(children, page_idx, run_idx, executed, pending);
                    }
                    MarkdownFormBlock::Row { cols, .. } => {
                        for col in cols {
                            collect_runs(&col.children, page_idx, run_idx, executed, pending);
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut pending = Vec::new();
        let page_idx = self.current_page;
        let mut run_idx = 0usize;
        if let Some(blocks) = self.pages.get(page_idx) {
            collect_runs(
                blocks,
                page_idx,
                &mut run_idx,
                &mut self.executed_runs,
                &mut pending,
            );
        }
        pending
    }

    /// Returns the first `{run:...}` directive `(block_id, optional_raw_args)`
    /// on the current page (or page 0 if the current page has none), used as
    /// the default target when YAML frontmatter sets `refresh: <seconds>`
    /// without an explicit `refresh_action:`.
    pub fn default_refresh_run_block(&self) -> Option<(String, Option<String>)> {
        fn find_first_run(blocks: &[MarkdownFormBlock]) -> Option<(String, Option<String>)> {
            for block in blocks {
                match block {
                    MarkdownFormBlock::Run { id, args } => {
                        return Some((id.clone(), args.clone()));
                    }
                    MarkdownFormBlock::AlignedGroup { children, .. }
                    | MarkdownFormBlock::Fieldset { children, .. } => {
                        if let Some(found) = find_first_run(children) {
                            return Some(found);
                        }
                    }
                    MarkdownFormBlock::Row { cols, .. } => {
                        for col in cols {
                            if let Some(found) = find_first_run(&col.children) {
                                return Some(found);
                            }
                        }
                    }
                    _ => {}
                }
            }
            None
        }

        self.pages
            .get(self.current_page)
            .and_then(|blocks| find_first_run(blocks))
            .or_else(|| self.pages.first().and_then(|blocks| find_first_run(blocks)))
    }

    /// Populates `fields`, `radios`, `checkboxes`, `buttons`, `committed_vars` defaults,
    /// and initial focus for `self.current_page`.
    fn load_current_page(&mut self) {
        self.fields.clear();
        self.radios.clear();
        self.checkboxes.clear();
        self.buttons.clear();
        fn load_blocks(
            blocks: &[MarkdownFormBlock],
            committed_vars: &mut HashMap<String, String>,
            fields: &mut Vec<InputFieldState>,
            radios: &mut Vec<RadioFieldState>,
            checkboxes: &mut Vec<CheckboxFieldState>,
            buttons: &mut Vec<ButtonSpec>,
        ) {
            for b in blocks {
                match b {
                    MarkdownFormBlock::Input { spec, .. } => {
                        let (initial, was_prev) = if !spec.id.is_empty() {
                            if let Some(prev) = committed_vars.get(&spec.id) {
                                (prev.clone(), true)
                            } else {
                                (
                                    substitute_id_placeholders(&spec.default_value, committed_vars),
                                    false,
                                )
                            }
                        } else {
                            (
                                substitute_id_placeholders(&spec.default_value, committed_vars),
                                false,
                            )
                        };
                        let mut st =
                            InputFieldState::from_spec_with_initial(spec.clone(), &initial);
                        st.dirty = was_prev;
                        if !st.spec.id.is_empty() {
                            committed_vars
                                .entry(st.spec.id.clone())
                                .or_insert_with(|| st.value());
                        }
                        fields.push(st);
                    }
                    MarkdownFormBlock::Radio(spec) => {
                        let mut st = RadioFieldState::from_spec(spec.clone());
                        if !st.spec.id.is_empty() {
                            if let Some(prev) = committed_vars.get(&st.spec.id) {
                                if let Some(idx) = st.spec.options.iter().position(|o| o == prev) {
                                    st.selected = idx;
                                }
                            } else {
                                committed_vars.insert(st.spec.id.clone(), st.value());
                            }
                        }
                        radios.push(st);
                    }
                    MarkdownFormBlock::Checkbox(spec) => {
                        let mut st = CheckboxFieldState::from_spec(spec.clone());
                        if !st.spec.id.is_empty() {
                            if let Some(prev) = committed_vars.get(&st.spec.id) {
                                st.checked = matches!(
                                    prev.trim().to_ascii_lowercase().as_str(),
                                    "true" | "1" | "yes" | "on"
                                );
                            } else {
                                committed_vars.insert(st.spec.id.clone(), st.value());
                            }
                        }
                        checkboxes.push(st);
                    }
                    MarkdownFormBlock::Buttons(btns) => {
                        buttons.extend(btns.iter().cloned());
                    }
                    MarkdownFormBlock::AlignedGroup { children, .. }
                    | MarkdownFormBlock::Fieldset { children, .. } => {
                        load_blocks(
                            children,
                            committed_vars,
                            fields,
                            radios,
                            checkboxes,
                            buttons,
                        );
                    }
                    MarkdownFormBlock::Row { cols, .. } => {
                        for col in cols {
                            load_blocks(
                                &col.children,
                                committed_vars,
                                fields,
                                radios,
                                checkboxes,
                                buttons,
                            );
                        }
                    }
                    MarkdownFormBlock::Text(_)
                    | MarkdownFormBlock::AlignedText { .. }
                    | MarkdownFormBlock::Run { .. } => {}
                }
            }
        }
        if let Some(blocks) = self.pages.get(self.current_page) {
            load_blocks(
                blocks,
                &mut self.committed_vars,
                &mut self.fields,
                &mut self.radios,
                &mut self.checkboxes,
                &mut self.buttons,
            );
        }
        self.scroll_offset = 0;
        self.last_max_scroll.set(None);
        self.focus = self
            .focus_ring()
            .first()
            .copied()
            .unwrap_or(FormFocus::FallbackOk);
    }

    /// Returns true if a previous page exists before the current page.
    pub fn has_prev_page(&self) -> bool {
        self.current_page > 0
    }

    /// Returns true if another `{page}` / `{clear}` page follows the current page.
    pub fn has_next_page(&self) -> bool {
        self.current_page + 1 < self.pages.len()
    }

    /// Navigates to the previous page while preserving `committed_vars`.
    /// Returns `false` if already on page 0.
    pub fn prev_page(&mut self) -> bool {
        if self.current_page > 0 {
            self.soft_refresh();
            self.current_page -= 1;
            self.error_banners.clear();
            self.load_current_page();
            true
        } else {
            false
        }
    }

    /// Advances to the next `{page}` / `{clear}` page (clearing the visible document while
    /// preserving `committed_vars`). Returns `false` if already on the last page.
    pub fn advance_page(&mut self) -> bool {
        if self.current_page + 1 < self.pages.len() {
            self.soft_refresh();
            self.current_page += 1;
            self.error_banners.clear();
            self.load_current_page();
            true
        } else {
            false
        }
    }

    /// Jumps directly to the page whose `{page: id="..."}` matches `target_id`.
    /// Returns `false` if no page has that ID.
    pub fn go_to_page_id(&mut self, target_id: &str) -> bool {
        let Some(idx) = self
            .page_meta
            .iter()
            .position(|m| m.id.as_deref() == Some(target_id))
        else {
            return false;
        };
        self.soft_refresh();
        self.current_page = idx;
        self.error_banners.clear();
        self.load_current_page();
        true
    }

    /// Commits all current page input, radio, and checkbox values into [`Self::committed_vars`].
    pub fn soft_refresh(&mut self) {
        for f in &self.fields {
            if !f.spec.id.is_empty() {
                self.committed_vars.insert(f.spec.id.clone(), f.value());
            }
        }
        for r in &self.radios {
            if !r.spec.id.is_empty() {
                self.committed_vars.insert(r.spec.id.clone(), r.value());
            }
        }
        for c in &self.checkboxes {
            if !c.spec.id.is_empty() {
                self.committed_vars.insert(c.spec.id.clone(), c.value());
            }
        }
    }

    /// Sets a variable in [`Self::committed_vars`] (e.g. from `{id:var="value"}`
    /// script write-back) and synchronizes any matching widget on the current page.
    pub fn set_var(&mut self, id: String, value: String) {
        self.committed_vars.insert(id.clone(), value.clone());
        let mut derived_updates: Vec<(String, String)> = Vec::new();
        for f in &mut self.fields {
            if f.spec.id == id {
                *f = InputFieldState::from_spec_with_initial(f.spec.clone(), &value);
            } else if !f.dirty && f.spec.default_value.contains("{id:") {
                let expanded =
                    substitute_id_placeholders(&f.spec.default_value, &self.committed_vars);
                *f = InputFieldState::from_spec_with_initial(f.spec.clone(), &expanded);
                if !f.spec.id.is_empty() {
                    derived_updates.push((f.spec.id.clone(), f.value()));
                }
            }
        }
        for (k, v) in derived_updates {
            self.committed_vars.insert(k, v);
        }
        for r in &mut self.radios {
            if r.spec.id == id {
                if let Some(idx) = r.spec.options.iter().position(|o| o == &value) {
                    r.selected = idx;
                }
            }
        }
        for c in &mut self.checkboxes {
            if c.spec.id == id {
                c.checked = matches!(
                    value.trim().to_ascii_lowercase().as_str(),
                    "true" | "1" | "yes" | "on"
                );
            }
        }
    }

    /// Navigates to the page matching `target` by `PageMeta.id` (case-insensitive)
    /// or 1-based page number, returning `true` if a matching page was found.
    pub fn goto_page_by_id(&mut self, target: &str) -> bool {
        let trimmed = target.trim().trim_start_matches('#');
        if trimmed.is_empty() {
            return false;
        }
        let target_idx = self
            .page_meta
            .iter()
            .position(|m| {
                m.id.as_deref()
                    .is_some_and(|id| id.eq_ignore_ascii_case(trimmed))
            })
            .or_else(|| {
                trimmed
                    .parse::<usize>()
                    .ok()
                    .and_then(|n| n.checked_sub(1))
                    .filter(|&idx| idx < self.pages.len())
            });
        if let Some(idx) = target_idx {
            self.soft_refresh();
            self.current_page = idx;
            self.load_current_page();
            true
        } else {
            false
        }
    }

    /// Returns the display label for a [`ButtonSpec`].
    fn button_label(spec: &ButtonSpec) -> String {
        if let Some(ref lbl) = spec.label {
            return lbl.clone();
        }
        match spec.button_type {
            ButtonType::Submit => "Submit".to_string(),
            ButtonType::Ok => t!("common.buttons.ok"),
            ButtonType::Action => "Run".to_string(),
            ButtonType::Back => "Back".to_string(),
            ButtonType::Forward => "Next".to_string(),
            ButtonType::ClipboardCopy => "Copy".to_string(),
            ButtonType::Cancel => t!("common.buttons.cancel"),
        }
    }

    /// Emits the [`InteractiveFormAction`] for activating `spec`.
    fn activate_button(&mut self, spec: &ButtonSpec) -> InteractiveFormAction {
        self.soft_refresh();
        let args = expand_script_args_with_doc_vars(
            spec.args.as_deref(),
            &self.committed_vars,
            &self.doc_vars,
        );
        if let Some(ref page_id) = spec.page {
            return InteractiveFormAction::NavigateToPage {
                page_id: page_id.clone(),
                action: spec.action.clone(),
                args,
                vars: self.committed_vars.clone(),
            };
        }
        match spec.button_type {
            ButtonType::Cancel => InteractiveFormAction::Cancel {
                action: spec.action.clone(),
                args,
                vars: self.committed_vars.clone(),
            },
            ButtonType::Back => InteractiveFormAction::NavigateBack {
                action: spec.action.clone(),
                args,
                vars: self.committed_vars.clone(),
            },
            ButtonType::Forward => InteractiveFormAction::NavigateForward {
                action: spec.action.clone(),
                args,
                vars: self.committed_vars.clone(),
            },
            ButtonType::ClipboardCopy => {
                let raw_data = spec.data.as_deref().unwrap_or("");
                let data = substitute_var_and_id_placeholders(
                    raw_data,
                    &self.doc_vars,
                    &self.committed_vars,
                );
                InteractiveFormAction::ClipboardCopy {
                    data,
                    action: spec.action.clone(),
                    args,
                    vars: self.committed_vars.clone(),
                }
            }
            ButtonType::Action => InteractiveFormAction::RunInPlace {
                action: spec.action.clone(),
                args,
                vars: self.committed_vars.clone(),
            },
            ButtonType::Submit | ButtonType::Ok => InteractiveFormAction::Continue {
                action: spec.action.clone(),
                args,
                vars: self.committed_vars.clone(),
            },
        }
    }

    /// Scrolls the outer modal viewport by `delta` rows, clamped to `last_max_scroll`.
    fn scroll_modal_by(&mut self, delta: isize) {
        if let Some(max_s) = self.last_max_scroll.get() {
            self.scroll_offset = self.scroll_offset.min(max_s);
            if delta < 0 {
                self.scroll_offset = self.scroll_offset.saturating_sub(delta.unsigned_abs());
            } else {
                self.scroll_offset = self.scroll_offset.saturating_add(delta as usize).min(max_s);
            }
        } else if delta < 0 {
            self.scroll_offset = self.scroll_offset.saturating_sub(delta.unsigned_abs());
        } else {
            self.scroll_offset = self.scroll_offset.saturating_add(delta as usize);
        }
    }

    fn focus_ring(&self) -> Vec<FormFocus> {
        fn collect_focus(
            blocks: &[MarkdownFormBlock],
            ring: &mut Vec<FormFocus>,
            input_i: &mut usize,
            radio_i: &mut usize,
            cb_i: &mut usize,
            btn_i: &mut usize,
        ) {
            for b in blocks {
                match b {
                    MarkdownFormBlock::Input { .. } => {
                        ring.push(FormFocus::Input(*input_i));
                        *input_i += 1;
                    }
                    MarkdownFormBlock::Radio(_) => {
                        ring.push(FormFocus::Radio(*radio_i));
                        *radio_i += 1;
                    }
                    MarkdownFormBlock::Checkbox(_) => {
                        ring.push(FormFocus::Checkbox(*cb_i));
                        *cb_i += 1;
                    }
                    MarkdownFormBlock::Buttons(btns) => {
                        for _ in 0..btns.len() {
                            ring.push(FormFocus::Button(*btn_i));
                            *btn_i += 1;
                        }
                    }
                    MarkdownFormBlock::AlignedGroup { children, .. }
                    | MarkdownFormBlock::Fieldset { children, .. } => {
                        collect_focus(children, ring, input_i, radio_i, cb_i, btn_i);
                    }
                    MarkdownFormBlock::Row { cols, .. } => {
                        for col in cols {
                            collect_focus(&col.children, ring, input_i, radio_i, cb_i, btn_i);
                        }
                    }
                    MarkdownFormBlock::Text(_)
                    | MarkdownFormBlock::AlignedText { .. }
                    | MarkdownFormBlock::Run { .. } => {}
                }
            }
        }
        let mut ring = Vec::new();
        let mut input_i = 0usize;
        let mut radio_i = 0usize;
        let mut cb_i = 0usize;
        let mut btn_i = 0usize;
        if let Some(blocks) = self.pages.get(self.current_page) {
            collect_focus(
                blocks,
                &mut ring,
                &mut input_i,
                &mut radio_i,
                &mut cb_i,
                &mut btn_i,
            );
        }
        if self.buttons.is_empty() {
            ring.push(FormFocus::FallbackOk);
        }
        ring
    }

    /// Adjusts `scroll_offset` so the currently focused control is visible inside
    /// the modal viewport (used by `Tab` / `Shift+Tab` navigation).
    pub fn ensure_focus_visible(&mut self) {
        let Some(content_h) = self.last_content_h.get() else {
            return;
        };
        if content_h == 0 {
            return;
        }
        let target_span = self
            .last_focus_vrows
            .borrow()
            .iter()
            .find(|(f, _, _)| *f == self.focus)
            .map(|&(_, s, e)| (s, e));
        let Some((start_row, end_row)) = target_span else {
            return;
        };

        if start_row < self.scroll_offset {
            self.scroll_offset = start_row;
        } else if end_row >= self.scroll_offset + content_h {
            self.scroll_offset = end_row.saturating_add(1).saturating_sub(content_h);
        }

        if let Some(max_s) = self.last_max_scroll.get() {
            self.scroll_offset = self.scroll_offset.min(max_s);
        }
    }

    fn cycle_focus(&mut self, forward: bool) {
        let ring = self.focus_ring();
        if ring.is_empty() {
            return;
        }
        let pos = ring.iter().position(|&f| f == self.focus).unwrap_or(0);
        let next = if forward {
            (pos + 1) % ring.len()
        } else if pos == 0 {
            ring.len() - 1
        } else {
            pos - 1
        };
        self.focus = ring[next];
        self.ensure_focus_visible();
    }

    /// Handles keyboard input with modifiers.
    pub fn handle_key_with_modifiers(
        &mut self,
        code: KeyCode,
        modifiers: KeyModifiers,
    ) -> Option<InteractiveFormAction> {
        match code {
            KeyCode::Esc => {
                self.soft_refresh();
                return Some(InteractiveFormAction::Cancel {
                    action: None,
                    args: Vec::new(),
                    vars: self.committed_vars.clone(),
                });
            }
            KeyCode::Tab => {
                self.soft_refresh();
                self.cycle_focus(true);
                return None;
            }
            KeyCode::BackTab => {
                self.soft_refresh();
                self.cycle_focus(false);
                return None;
            }
            KeyCode::Enter if modifiers.contains(KeyModifiers::CONTROL) => {
                self.soft_refresh();
                return None;
            }
            KeyCode::PageUp => {
                let step = self.last_content_h.get().unwrap_or(10).max(1) as isize;
                self.scroll_modal_by(-step);
                return None;
            }
            KeyCode::PageDown => {
                let step = self.last_content_h.get().unwrap_or(10).max(1) as isize;
                self.scroll_modal_by(step);
                return None;
            }
            _ => {}
        }

        match self.focus {
            FormFocus::FallbackOk => match code {
                KeyCode::Enter | KeyCode::Char(' ') => {
                    self.soft_refresh();
                    Some(InteractiveFormAction::Continue {
                        action: None,
                        args: Vec::new(),
                        vars: self.committed_vars.clone(),
                    })
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    self.scroll_modal_by(-1);
                    None
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    self.scroll_modal_by(1);
                    None
                }
                _ => None,
            },
            FormFocus::Radio(r_idx) => {
                let (len, layout) = {
                    let r = self.radios.get(r_idx)?;
                    (r.spec.options.len(), r.spec.layout)
                };
                if len == 0 {
                    return None;
                }
                match code {
                    KeyCode::Left | KeyCode::Char('h') => {
                        let r = &mut self.radios[r_idx];
                        r.selected = if r.selected == 0 {
                            len - 1
                        } else {
                            r.selected - 1
                        };
                        self.soft_refresh();
                        None
                    }
                    KeyCode::Right | KeyCode::Char('l') => {
                        let r = &mut self.radios[r_idx];
                        r.selected = (r.selected + 1) % len;
                        self.soft_refresh();
                        None
                    }
                    KeyCode::Up | KeyCode::Char('k') => {
                        if layout == RadioLayout::Vertical && self.radios[r_idx].selected > 0 {
                            self.radios[r_idx].selected -= 1;
                            self.soft_refresh();
                        } else {
                            self.scroll_modal_by(-1);
                        }
                        None
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        if layout == RadioLayout::Vertical && self.radios[r_idx].selected + 1 < len
                        {
                            self.radios[r_idx].selected += 1;
                            self.soft_refresh();
                        } else {
                            self.scroll_modal_by(1);
                        }
                        None
                    }
                    KeyCode::Enter | KeyCode::Char(' ') => {
                        self.soft_refresh();
                        None
                    }
                    _ => None,
                }
            }
            FormFocus::Checkbox(c_idx) => match code {
                KeyCode::Enter | KeyCode::Char(' ') => {
                    if let Some(cb) = self.checkboxes.get_mut(c_idx) {
                        cb.checked = !cb.checked;
                    }
                    self.soft_refresh();
                    None
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    self.scroll_modal_by(-1);
                    None
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    self.scroll_modal_by(1);
                    None
                }
                _ => None,
            },
            FormFocus::Button(btn_idx) => match code {
                KeyCode::Enter | KeyCode::Char(' ') => {
                    let spec = self.buttons.get(btn_idx)?.clone();
                    Some(self.activate_button(&spec))
                }
                KeyCode::Left => {
                    self.cycle_focus(false);
                    None
                }
                KeyCode::Right => {
                    self.cycle_focus(true);
                    None
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    self.scroll_modal_by(-1);
                    None
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    self.scroll_modal_by(1);
                    None
                }
                _ => None,
            },
            FormFocus::Input(idx) => {
                let is_multiline = self.fields[idx].spec.multiline;
                if code == KeyCode::Enter {
                    if is_multiline {
                        self.fields[idx].insert_char('\n');
                    } else {
                        self.soft_refresh();
                    }
                    return None;
                }
                if code == KeyCode::Up {
                    if is_multiline && self.fields[idx].cursor_row > 0 {
                        self.fields[idx].move_vertical(-1);
                    } else {
                        self.scroll_modal_by(-1);
                    }
                    return None;
                }
                if code == KeyCode::Down {
                    if is_multiline
                        && self.fields[idx].cursor_row + 1 < self.fields[idx].lines.len()
                    {
                        self.fields[idx].move_vertical(1);
                    } else {
                        self.scroll_modal_by(1);
                    }
                    return None;
                }

                let field = &mut self.fields[idx];
                match code {
                    KeyCode::Backspace => field.backspace(),
                    KeyCode::Delete => field.delete(),
                    KeyCode::Left => {
                        field.cursor_col = field.cursor_col.saturating_sub(1);
                    }
                    KeyCode::Right => {
                        let len = field.lines[field.cursor_row].chars().count();
                        field.cursor_col = (field.cursor_col + 1).min(len);
                    }
                    KeyCode::Home => field.cursor_col = 0,
                    KeyCode::End => {
                        field.cursor_col = field.lines[field.cursor_row].chars().count();
                    }
                    KeyCode::Char(c) if !modifiers.contains(KeyModifiers::CONTROL) => {
                        field.insert_char(c);
                    }
                    _ => {}
                }
                None
            }
        }
    }

    /// Pastes text into the currently focused input field (if any).
    pub fn paste(&mut self, text: &str) {
        if let FormFocus::Input(idx) = self.focus {
            self.fields[idx].paste(text);
        }
    }

    /// Returns `(outer_scroll_offset, active_multiline_scroll_y)` so callers can
    /// detect no-op scroll ticks at the top or bottom boundary and avoid
    /// redundant full-screen redraws.
    pub fn scroll_snapshot(&self) -> (usize, Option<usize>) {
        let field_scroll = match self.focus {
            FormFocus::Input(idx) => self
                .fields
                .get(idx)
                .filter(|f| f.spec.multiline)
                .map(|f| f.scroll_y),
            _ => None,
        };
        (self.scroll_offset, field_scroll)
    }

    /// Returns `true` when this `[IMH]` document requests true full-screen rendering
    /// (`width: 100%` and `height: 100%`), occupying the entire terminal area with
    /// borders flush against all four edges and no modal drop shadow.
    pub fn is_fullscreen(&self) -> bool {
        self.width_percent == Some(100) && self.height_percent == Some(100)
    }

    /// Handles mouse clicks (field focus, buttons, `[ OK ]`, `[X]`) and wheel scrolling.
    pub fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) -> Option<InteractiveFormAction> {
        let inner = if self.is_fullscreen() {
            Rect::new(
                area.x.saturating_add(1),
                area.y.saturating_add(1),
                area.width.saturating_sub(2),
                area.height.saturating_sub(2),
            )
        } else {
            let (dialog_w, dialog_h) = self.dialog_dimensions(area);
            super::frame::compute_modal_inner(area, dialog_w, dialog_h)
        };

        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if is_close_button_clicked(inner, mouse.row, mouse.column) {
                    self.soft_refresh();
                    return Some(InteractiveFormAction::Cancel {
                        action: None,
                        args: Vec::new(),
                        vars: self.committed_vars.clone(),
                    });
                }

                // Check inline `{button:...}` clicks
                let clicked_btn: Option<usize> = {
                    let rects = self.last_button_rects.borrow();
                    rects.iter().position(|r| {
                        r.width > 0
                            && mouse.row == r.y
                            && mouse.column >= r.x
                            && mouse.column < r.x + r.width
                    })
                };
                if let Some(btn_idx) = clicked_btn {
                    self.focus = FormFocus::Button(btn_idx);
                    if let Some(spec) = self.buttons.get(btn_idx).cloned() {
                        return Some(self.activate_button(&spec));
                    }
                }

                // Check fallback `[ OK ]` button click
                let ok_rect_opt = *self.last_ok_rect.borrow();
                if let Some(ok_rect) = ok_rect_opt {
                    if mouse.row == ok_rect.y
                        && mouse.column >= ok_rect.x
                        && mouse.column < ok_rect.x + ok_rect.width
                    {
                        self.soft_refresh();
                        return Some(InteractiveFormAction::Continue {
                            action: None,
                            args: Vec::new(),
                            vars: self.committed_vars.clone(),
                        });
                    }
                }

                // Check `{radio:...}` option click
                let clicked_radio: Option<(usize, usize)> = {
                    let rects = self.last_radio_rects.borrow();
                    rects.iter().enumerate().find_map(|(r_idx, opts)| {
                        opts.iter().enumerate().find_map(|(o_idx, r)| {
                            if r.width > 0
                                && mouse.row == r.y
                                && mouse.column >= r.x
                                && mouse.column < r.x + r.width
                            {
                                Some((r_idx, o_idx))
                            } else {
                                None
                            }
                        })
                    })
                };
                if let Some((r_idx, o_idx)) = clicked_radio {
                    self.focus = FormFocus::Radio(r_idx);
                    if let Some(r) = self.radios.get_mut(r_idx) {
                        if o_idx < r.spec.options.len() {
                            r.selected = o_idx;
                        }
                    }
                    self.soft_refresh();
                    return None;
                }

                // Check `{checkbox:...}` click
                let clicked_cb: Option<usize> = {
                    let rects = self.last_checkbox_rects.borrow();
                    rects.iter().position(|r| {
                        r.width > 0
                            && mouse.row == r.y
                            && mouse.column >= r.x
                            && mouse.column < r.x + r.width
                    })
                };
                if let Some(c_idx) = clicked_cb {
                    self.focus = FormFocus::Checkbox(c_idx);
                    if let Some(cb) = self.checkboxes.get_mut(c_idx) {
                        cb.checked = !cb.checked;
                    }
                    self.soft_refresh();
                    return None;
                }

                // Check `{input:...}` field click
                let clicked_field: Option<usize> = {
                    let rects = self.last_field_rects.borrow();
                    rects.iter().position(|r| {
                        r.width > 0
                            && mouse.column >= r.x
                            && mouse.column < r.x + r.width
                            && mouse.row >= r.y
                            && mouse.row < r.y + r.height
                    })
                };
                if let Some(i) = clicked_field {
                    self.focus = FormFocus::Input(i);
                }
                None
            }
            MouseEventKind::ScrollUp => {
                if let FormFocus::Input(idx) = self.focus {
                    if let Some(f) = self.fields.get_mut(idx) {
                        if f.spec.multiline && f.scroll_y > 0 {
                            f.scroll_y = f.scroll_y.saturating_sub(1);
                            return None;
                        }
                    }
                }
                self.scroll_modal_by(-2);
                None
            }
            MouseEventKind::ScrollDown => {
                if let FormFocus::Input(idx) = self.focus {
                    if let Some(f) = self.fields.get_mut(idx) {
                        let max_y = f.lines.len().saturating_sub(f.visible_rows());
                        if f.spec.multiline && f.scroll_y < max_y {
                            f.scroll_y = (f.scroll_y + 1).min(max_y);
                            return None;
                        }
                    }
                }
                self.scroll_modal_by(2);
                None
            }
            _ => None,
        }
    }

    /// Computes target dialog dimensions for this form modal.
    pub fn dialog_dimensions(&self, area: Rect) -> (u16, u16) {
        if self.is_fullscreen() {
            return (area.width, area.height);
        }
        let max_w = if self.width_percent.is_some() {
            area.width.saturating_sub(4).max(24.min(area.width))
        } else {
            area.width.saturating_sub(4).clamp(24, 96)
        };
        let dialog_w = if let Some(wp) = self.width_percent {
            let target = ((area.width as u32 * wp.clamp(1, 100) as u32) / 100) as u16;
            target.clamp(24.min(max_w), max_w)
        } else {
            max_w.min(76)
        };

        let max_h = area.height.saturating_sub(2);
        let dialog_h = if let Some(hp) = self.height_percent {
            let target = ((area.height as u32 * hp.clamp(1, 100) as u32) / 100) as u16;
            target.clamp(10.min(max_h), max_h)
        } else {
            fn estimate_rows(
                blocks: &[MarkdownFormBlock],
                w: usize,
                fields: &[InputFieldState],
                field_idx: &mut usize,
            ) -> usize {
                let mut rows = 0usize;
                for b in blocks {
                    match b {
                        MarkdownFormBlock::Text(t)
                        | MarkdownFormBlock::AlignedText { text: t, .. } => {
                            for line in t.lines() {
                                rows += super::input::wrap_prompt_text(line, w.max(1)).len();
                            }
                            rows += 1;
                        }
                        MarkdownFormBlock::Input { .. } => {
                            if let Some(f) = fields.get(*field_idx) {
                                rows += f.visible_rows() + 1;
                            }
                            *field_idx += 1;
                        }
                        MarkdownFormBlock::Radio(spec) => {
                            rows += match spec.layout {
                                RadioLayout::Vertical => spec.options.len() + 1,
                                RadioLayout::Horizontal => 2,
                            };
                        }
                        MarkdownFormBlock::Checkbox(_) | MarkdownFormBlock::Buttons(_) => {
                            rows += 2;
                        }
                        MarkdownFormBlock::AlignedGroup { children, .. } => {
                            rows += estimate_rows(children, w, fields, field_idx);
                        }
                        MarkdownFormBlock::Fieldset { children, .. } => {
                            rows += 3 + estimate_rows(
                                children,
                                w.saturating_sub(4).max(1),
                                fields,
                                field_idx,
                            );
                        }
                        MarkdownFormBlock::Row {
                            gap,
                            stack_below,
                            cols,
                            ..
                        } => {
                            if let Some(col_ws) = bashmenu_core::compute_row_column_widths(
                                cols,
                                w,
                                *gap,
                                *stack_below,
                            ) {
                                let mut max_col_h = 0usize;
                                for (col, &cw) in cols.iter().zip(col_ws.iter()) {
                                    let ch = estimate_rows(&col.children, cw, fields, field_idx);
                                    max_col_h = max_col_h.max(ch);
                                }
                                rows += max_col_h + 1;
                            } else {
                                for col in cols {
                                    rows += estimate_rows(&col.children, w, fields, field_idx);
                                }
                            }
                        }
                        MarkdownFormBlock::Run { .. } => {}
                    }
                }
                rows
            }
            let avail_w = dialog_w.saturating_sub(6) as usize;
            let mut field_idx = 0usize;
            let mut est_rows = if let Some(blocks) = self.pages.get(self.current_page) {
                estimate_rows(blocks, avail_w, &self.fields, &mut field_idx)
            } else {
                0
            };
            if !self.error_banners.is_empty() {
                est_rows += self.error_banners.len() + 1;
            }
            (est_rows as u16 + 6).min(max_h).max(10.min(max_h))
        };
        (dialog_w, dialog_h)
    }

    /// Renders the current page of the interactive Markdown form modal.
    pub fn render(&self, area: Rect, styles: &ResolvedThemeStyles, buf: &mut Buffer) -> Rect {
        let base_title = self.active_title();
        let eff_title = if let Some(ref busy) = self.busy_label {
            let frame = self.spinner_style.current_frame();
            if busy.is_empty() {
                format!("{base_title}  {frame}")
            } else {
                format!("{base_title}  {frame} {busy}")
            }
        } else {
            base_title
        };
        let layout = crate::active_modal_layout(crate::ModalLayoutKind::Universal);
        let flags = crate::ModalEvalFlags::default();
        let geom = if self.is_fullscreen() {
            super::frame::render_modal_in_rect_with_layout(
                area, area, &eff_title, styles, buf, &layout, &flags, false,
            )
        } else {
            let (dialog_w, dialog_h) = self.dialog_dimensions(area);
            super::frame::render_modal_with_layout(
                area, dialog_w, dialog_h, &eff_title, styles, buf, &layout, &flags,
            )
        };
        let inner = geom.slot("modal-body").unwrap_or(geom.inner_rect);

        let has_inline_buttons = !self.buttons.is_empty();
        let left_x = inner.x + 2;
        let avail_w = inner.width.saturating_sub(4) as usize;
        let content_top = inner.y + 1;
        let content_h = if has_inline_buttons {
            inner.height.saturating_sub(2) as usize
        } else {
            inner.height.saturating_sub(3) as usize
        };

        enum VirtualRow {
            Text(String, Style),
            StyledLine(ratatui::text::Line<'static>),
            AlignedStyledLine {
                line: ratatui::text::Line<'static>,
                align: bashmenu_core::ResolvedAlign,
            },
            InputRow {
                field_idx: usize,
                row_in_field: usize,
                prefix: Option<String>,
            },
            RadioOptionRow {
                radio_idx: usize,
                opt_idx: usize,
            },
            RadioHorizontalRow {
                radio_idx: usize,
            },
            CheckboxRow {
                checkbox_idx: usize,
            },
            ButtonRow {
                start_btn_idx: usize,
                count: usize,
                align: bashmenu_core::ResolvedAlign,
            },
            FieldsetTop {
                legend: Option<String>,
                align: bashmenu_core::ResolvedAlign,
            },
            FieldsetBody(Box<VirtualRow>),
            FieldsetBottom,
            Columns(Vec<(u16, usize, VirtualRow)>),
            Blank,
        }

        let base_style = styles.text.bg(styles.background);
        let warning_style = if styles.toast_warning != Color::Reset {
            Style::default()
                .fg(styles.toast_warning)
                .bg(styles.background)
                .add_modifier(Modifier::BOLD)
        } else {
            styles
                .accent
                .bg(styles.background)
                .add_modifier(Modifier::BOLD)
        };

        let mut vrows: Vec<VirtualRow> = Vec::new();
        if !self.error_banners.is_empty() {
            for banner in &self.error_banners {
                for wl in super::input::wrap_prompt_text(banner, avail_w.max(1)) {
                    vrows.push(VirtualRow::Text(wl, warning_style));
                }
            }
            vrows.push(VirtualRow::Blank);
        }

        struct BuildCounters {
            field: usize,
            radio: usize,
            checkbox: usize,
            button: usize,
        }

        #[allow(clippy::too_many_arguments)]
        fn build_vrows(
            modal: &InteractiveMarkdownModal,
            blocks: &[MarkdownFormBlock],
            width: usize,
            inherited_dir: bashmenu_core::TextDir,
            inherited_align: Option<bashmenu_core::Align>,
            styles: &ResolvedThemeStyles,
            counters: &mut BuildCounters,
            vrows: &mut Vec<VirtualRow>,
            focus_vrows: &mut Vec<(FormFocus, usize, usize)>,
            base_row_offset: usize,
        ) {
            for block in blocks {
                match block {
                    MarkdownFormBlock::Text(t) => {
                        let expanded = substitute_id_placeholders(t, &modal.committed_vars);
                        let rendered = crate::markdown::render_commonmark_lines(
                            &expanded,
                            width.max(1),
                            styles,
                            crate::markdown::CommonMarkRenderOptions {
                                hide_completed_tasks: false,
                                allow_bbcode: true,
                                fill_background: true,
                                soft_break_as_hard_break: false,
                            },
                        );
                        let resolved_align = bashmenu_core::resolve_align(
                            inherited_align.unwrap_or(bashmenu_core::Align::Start),
                            inherited_dir,
                        );
                        for (_, line) in rendered {
                            if resolved_align == bashmenu_core::ResolvedAlign::Left {
                                vrows.push(VirtualRow::StyledLine(line));
                            } else {
                                vrows.push(VirtualRow::AlignedStyledLine {
                                    line,
                                    align: resolved_align,
                                });
                            }
                        }
                        vrows.push(VirtualRow::Blank);
                    }
                    MarkdownFormBlock::AlignedText { text, align, dir } => {
                        let eff_dir = dir.unwrap_or(inherited_dir);
                        let resolved_align = bashmenu_core::resolve_align(*align, eff_dir);
                        let expanded = substitute_id_placeholders(text, &modal.committed_vars);
                        let rendered = crate::markdown::render_commonmark_lines(
                            &expanded,
                            width.max(1),
                            styles,
                            crate::markdown::CommonMarkRenderOptions {
                                hide_completed_tasks: false,
                                allow_bbcode: true,
                                fill_background: true,
                                soft_break_as_hard_break: false,
                            },
                        );
                        for (_, line) in rendered {
                            vrows.push(VirtualRow::AlignedStyledLine {
                                line,
                                align: resolved_align,
                            });
                        }
                        vrows.push(VirtualRow::Blank);
                    }
                    MarkdownFormBlock::AlignedGroup {
                        align,
                        dir,
                        children,
                    } => {
                        let eff_dir = dir.unwrap_or(inherited_dir);
                        let eff_align = (*align).or(inherited_align);
                        build_vrows(
                            modal,
                            children,
                            width,
                            eff_dir,
                            eff_align,
                            styles,
                            counters,
                            vrows,
                            focus_vrows,
                            base_row_offset,
                        );
                    }
                    MarkdownFormBlock::Input { prefix, .. } => {
                        let f_idx = counters.field;
                        counters.field += 1;
                        if let Some(f) = modal.fields.get(f_idx) {
                            let start_vr = base_row_offset + vrows.len();
                            for r in 0..f.visible_rows() {
                                vrows.push(VirtualRow::InputRow {
                                    field_idx: f_idx,
                                    row_in_field: r,
                                    prefix: if r == 0 { prefix.clone() } else { None },
                                });
                            }
                            let end_vr = base_row_offset + vrows.len().saturating_sub(1);
                            focus_vrows.push((FormFocus::Input(f_idx), start_vr, end_vr));
                            vrows.push(VirtualRow::Blank);
                        }
                    }
                    MarkdownFormBlock::Radio(spec) => {
                        let r_idx = counters.radio;
                        counters.radio += 1;
                        let start_vr = base_row_offset + vrows.len();
                        match spec.layout {
                            RadioLayout::Vertical => {
                                for opt_idx in 0..spec.options.len() {
                                    vrows.push(VirtualRow::RadioOptionRow {
                                        radio_idx: r_idx,
                                        opt_idx,
                                    });
                                }
                            }
                            RadioLayout::Horizontal => {
                                vrows.push(VirtualRow::RadioHorizontalRow { radio_idx: r_idx });
                            }
                        }
                        let end_vr =
                            (base_row_offset + vrows.len().saturating_sub(1)).max(start_vr);
                        focus_vrows.push((FormFocus::Radio(r_idx), start_vr, end_vr));
                        vrows.push(VirtualRow::Blank);
                    }
                    MarkdownFormBlock::Checkbox(_) => {
                        let c_idx = counters.checkbox;
                        counters.checkbox += 1;
                        let vr = base_row_offset + vrows.len();
                        vrows.push(VirtualRow::CheckboxRow {
                            checkbox_idx: c_idx,
                        });
                        focus_vrows.push((FormFocus::Checkbox(c_idx), vr, vr));
                        vrows.push(VirtualRow::Blank);
                    }
                    MarkdownFormBlock::Buttons(btns) => {
                        let start_idx = counters.button;
                        let count = btns.len();
                        counters.button += count;
                        let vr = base_row_offset + vrows.len();
                        let resolved_align = bashmenu_core::resolve_align(
                            inherited_align.unwrap_or(bashmenu_core::Align::Start),
                            inherited_dir,
                        );
                        vrows.push(VirtualRow::ButtonRow {
                            start_btn_idx: start_idx,
                            count,
                            align: resolved_align,
                        });
                        for b_idx in start_idx..start_idx + count {
                            focus_vrows.push((FormFocus::Button(b_idx), vr, vr));
                        }
                        vrows.push(VirtualRow::Blank);
                    }
                    MarkdownFormBlock::Fieldset {
                        legend,
                        align,
                        dir,
                        children,
                    } => {
                        let eff_dir = dir.unwrap_or(inherited_dir);
                        let resolved_align = bashmenu_core::resolve_align(*align, eff_dir);
                        let expanded_legend = legend
                            .as_ref()
                            .map(|l| substitute_id_placeholders(l, &modal.committed_vars));
                        vrows.push(VirtualRow::FieldsetTop {
                            legend: expanded_legend,
                            align: resolved_align,
                        });
                        let inner_w = width.saturating_sub(4).max(1);
                        let mut child_vrows = Vec::new();
                        let child_base = base_row_offset + vrows.len();
                        build_vrows(
                            modal,
                            children,
                            inner_w,
                            eff_dir,
                            Some(*align),
                            styles,
                            counters,
                            &mut child_vrows,
                            focus_vrows,
                            child_base,
                        );
                        // Trim trailing Blank inside fieldset so bottom border sits snugly
                        while matches!(child_vrows.last(), Some(VirtualRow::Blank)) {
                            child_vrows.pop();
                        }
                        for cv in child_vrows {
                            vrows.push(VirtualRow::FieldsetBody(Box::new(cv)));
                        }
                        vrows.push(VirtualRow::FieldsetBottom);
                        vrows.push(VirtualRow::Blank);
                    }
                    MarkdownFormBlock::Row {
                        gap,
                        stack_below,
                        align: row_align,
                        valign: row_valign,
                        dir,
                        cols,
                    } => {
                        let eff_dir = dir.unwrap_or(inherited_dir);
                        if let Some(col_ws) = bashmenu_core::compute_row_column_widths(
                            cols,
                            width,
                            *gap,
                            *stack_below,
                        ) {
                            let row_start = base_row_offset + vrows.len();
                            let mut col_vrows_list: Vec<Vec<VirtualRow>> =
                                Vec::with_capacity(cols.len());
                            let mut col_focus_ranges: Vec<(usize, usize)> =
                                Vec::with_capacity(cols.len());
                            for (col, &cw) in cols.iter().zip(col_ws.iter()) {
                                let focus_start = focus_vrows.len();
                                let mut cv = Vec::new();
                                // Row/col alignment scopes strictly to this row's columns and does
                                // not bleed from an outer <row> into nested <row> containers.
                                let col_align = col.align.or(*row_align);
                                build_vrows(
                                    modal,
                                    &col.children,
                                    cw,
                                    eff_dir,
                                    col_align,
                                    styles,
                                    counters,
                                    &mut cv,
                                    focus_vrows,
                                    row_start,
                                );
                                while matches!(cv.last(), Some(VirtualRow::Blank)) {
                                    cv.pop();
                                }
                                col_focus_ranges.push((focus_start, focus_vrows.len()));
                                col_vrows_list.push(cv);
                            }
                            // Compute horizontal x offsets (mirrored right-to-left for RTL)
                            let mut x_offsets = vec![0u16; cols.len()];
                            if eff_dir == bashmenu_core::TextDir::Rtl {
                                let mut cur_x = 0u16;
                                for idx in (0..cols.len()).rev() {
                                    x_offsets[idx] = cur_x;
                                    cur_x = cur_x.saturating_add(col_ws[idx] as u16 + *gap);
                                }
                            } else {
                                let mut cur_x = 0u16;
                                for idx in 0..cols.len() {
                                    x_offsets[idx] = cur_x;
                                    cur_x = cur_x.saturating_add(col_ws[idx] as u16 + *gap);
                                }
                            }
                            let max_h = col_vrows_list.iter().map(|v| v.len()).max().unwrap_or(0);
                            let mut padded_cols: Vec<Vec<VirtualRow>> =
                                Vec::with_capacity(cols.len());
                            for (idx, (col, mut cv)) in cols.iter().zip(col_vrows_list).enumerate()
                            {
                                let eff_valign = col
                                    .valign
                                    .or(*row_valign)
                                    .unwrap_or(bashmenu_core::VAlign::Top);
                                let top_pad = bashmenu_core::valign_offset(
                                    eff_valign,
                                    max_h.min(u16::MAX as usize) as u16,
                                    cv.len().min(u16::MAX as usize) as u16,
                                ) as usize;
                                if top_pad > 0 {
                                    // Shift all focusable virtual-row ranges emitted by this
                                    // column so keyboard scrolling and hit-testing track the
                                    // vertical alignment padding.
                                    let (f_start, f_end) = col_focus_ranges[idx];
                                    for entry in &mut focus_vrows[f_start..f_end] {
                                        entry.1 += top_pad;
                                        entry.2 += top_pad;
                                    }
                                    let mut padded = Vec::with_capacity(top_pad + cv.len());
                                    padded.resize_with(top_pad, || VirtualRow::Blank);
                                    padded.append(&mut cv);
                                    cv = padded;
                                }
                                padded_cols.push(cv);
                            }
                            let mut iterators: Vec<_> =
                                padded_cols.into_iter().map(|v| v.into_iter()).collect();
                            for _ in 0..max_h {
                                let mut band = Vec::with_capacity(cols.len());
                                for idx in 0..cols.len() {
                                    let cell_vrow =
                                        iterators[idx].next().unwrap_or(VirtualRow::Blank);
                                    band.push((x_offsets[idx], col_ws[idx], cell_vrow));
                                }
                                vrows.push(VirtualRow::Columns(band));
                            }
                            vrows.push(VirtualRow::Blank);
                        } else {
                            // Narrow terminal: auto-stack columns vertically at full width
                            for col in cols {
                                let col_align = col.align.or(*row_align);
                                build_vrows(
                                    modal,
                                    &col.children,
                                    width,
                                    eff_dir,
                                    col_align,
                                    styles,
                                    counters,
                                    vrows,
                                    focus_vrows,
                                    base_row_offset,
                                );
                            }
                        }
                    }
                    MarkdownFormBlock::Run { .. } => {}
                }
            }
        }

        let mut counters = BuildCounters {
            field: 0,
            radio: 0,
            checkbox: 0,
            button: 0,
        };
        let mut focus_vrows: Vec<(FormFocus, usize, usize)> = Vec::new();
        let page_dir = self
            .page_meta
            .get(self.current_page)
            .and_then(|m| m.dir)
            .unwrap_or(bashmenu_core::TextDir::Ltr);

        if let Some(blocks) = self.pages.get(self.current_page) {
            build_vrows(
                self,
                blocks,
                avail_w,
                page_dir,
                None,
                styles,
                &mut counters,
                &mut vrows,
                &mut focus_vrows,
                0,
            );
        }

        let max_scroll = vrows.len().saturating_sub(content_h);
        let eff_scroll = self.scroll_offset.min(max_scroll);
        self.last_max_scroll.set(Some(max_scroll));
        self.last_content_h.set(Some(content_h));
        *self.last_focus_vrows.borrow_mut() = focus_vrows;

        let mut field_rects = vec![Rect::default(); self.fields.len()];
        let mut radio_rects: Vec<Vec<Rect>> = self
            .radios
            .iter()
            .map(|r| vec![Rect::default(); r.spec.options.len()])
            .collect();
        let mut checkbox_rects = vec![Rect::default(); self.checkboxes.len()];
        let mut button_rects = vec![Rect::default(); self.buttons.len()];

        #[allow(clippy::too_many_arguments)]
        fn render_vrow(
            modal: &InteractiveMarkdownModal,
            vrow: &VirtualRow,
            row_x: u16,
            row_w: usize,
            y: u16,
            styles: &ResolvedThemeStyles,
            base_style: Style,
            buf: &mut Buffer,
            field_rects: &mut [Rect],
            radio_rects: &mut [Vec<Rect>],
            checkbox_rects: &mut [Rect],
            button_rects: &mut [Rect],
        ) {
            if row_w == 0 {
                return;
            }
            let right_bound = row_x.saturating_add(row_w as u16);
            match vrow {
                VirtualRow::Blank => {}
                VirtualRow::Text(text, style) => {
                    let spans = crate::bbcode::parse_bbcode_spans(text, *style);
                    buf.set_line(row_x, y, &ratatui::text::Line::from(spans), row_w as u16);
                }
                VirtualRow::StyledLine(line) => {
                    let bg_filled = ratatui::text::Line::from(
                        line.spans
                            .iter()
                            .map(|s| {
                                let mut st = s.style;
                                if st.bg.is_none() || st.bg == Some(Color::Reset) {
                                    st = st.bg(styles.background);
                                }
                                ratatui::text::Span::styled(s.content.clone(), st)
                            })
                            .collect::<Vec<_>>(),
                    );
                    buf.set_line(row_x, y, &bg_filled, row_w as u16);
                }
                VirtualRow::AlignedStyledLine { line, align } => {
                    let vis_w: usize = line
                        .spans
                        .iter()
                        .map(|s| unicode_width::UnicodeWidthStr::width(s.content.as_ref()))
                        .sum();
                    let pad_left = match align {
                        bashmenu_core::ResolvedAlign::Left => 0,
                        bashmenu_core::ResolvedAlign::Center => row_w.saturating_sub(vis_w) / 2,
                        bashmenu_core::ResolvedAlign::Right => row_w.saturating_sub(vis_w),
                    };
                    let bg_filled = ratatui::text::Line::from(
                        line.spans
                            .iter()
                            .map(|s| {
                                let mut st = s.style;
                                if st.bg.is_none() || st.bg == Some(Color::Reset) {
                                    st = st.bg(styles.background);
                                }
                                ratatui::text::Span::styled(s.content.clone(), st)
                            })
                            .collect::<Vec<_>>(),
                    );
                    let target_x = row_x.saturating_add(pad_left as u16);
                    let rem_w = row_w.saturating_sub(pad_left) as u16;
                    buf.set_line(target_x, y, &bg_filled, rem_w);
                }
                VirtualRow::FieldsetTop { legend, align } => {
                    if row_w < 2 {
                        return;
                    }
                    let b_style = Style::default().fg(styles.border).bg(styles.background);
                    let tl = styles.borders.border_top_left.as_str();
                    let tr = styles.borders.border_top_right.as_str();
                    let hz = styles.borders.border_horizontal_top.as_str();
                    let inner_span = row_w.saturating_sub(2);
                    let mut top = String::with_capacity(row_w * 3);
                    top.push_str(tl);
                    if let Some(leg) = legend.as_deref().filter(|s| !s.is_empty()) {
                        let badge = format!("[ {leg} ]");
                        let badge_w = unicode_width::UnicodeWidthStr::width(badge.as_str());
                        if badge_w + 2 <= inner_span {
                            let rem = inner_span - badge_w;
                            let left_dashes = match align {
                                bashmenu_core::ResolvedAlign::Left => 1,
                                bashmenu_core::ResolvedAlign::Center => rem / 2,
                                bashmenu_core::ResolvedAlign::Right => rem.saturating_sub(1),
                            };
                            let right_dashes = rem.saturating_sub(left_dashes);
                            for _ in 0..left_dashes {
                                top.push_str(hz);
                            }
                            top.push_str(&badge);
                            for _ in 0..right_dashes {
                                top.push_str(hz);
                            }
                        } else {
                            let clipped: String = badge.chars().take(inner_span).collect();
                            top.push_str(&clipped);
                        }
                    } else {
                        for _ in 0..inner_span {
                            top.push_str(hz);
                        }
                    }
                    top.push_str(tr);
                    buf.set_string(row_x, y, &top, b_style);
                }
                VirtualRow::FieldsetBody(inner_vrow) => {
                    if row_w < 2 {
                        return;
                    }
                    let b_style = Style::default().fg(styles.border).bg(styles.background);
                    buf.set_string(
                        row_x,
                        y,
                        styles.borders.border_vertical_left.as_str(),
                        b_style,
                    );
                    buf.set_string(
                        row_x + row_w as u16 - 1,
                        y,
                        styles.borders.border_vertical_right.as_str(),
                        b_style,
                    );
                    if row_w > 4 {
                        render_vrow(
                            modal,
                            inner_vrow,
                            row_x + 2,
                            row_w - 4,
                            y,
                            styles,
                            base_style,
                            buf,
                            field_rects,
                            radio_rects,
                            checkbox_rects,
                            button_rects,
                        );
                    }
                }
                VirtualRow::FieldsetBottom => {
                    if row_w < 2 {
                        return;
                    }
                    let b_style = Style::default().fg(styles.border).bg(styles.background);
                    let mut bot = String::with_capacity(row_w * 3);
                    bot.push_str(styles.borders.border_bottom_left.as_str());
                    for _ in 0..row_w.saturating_sub(2) {
                        bot.push_str(styles.borders.border_horizontal_bottom.as_str());
                    }
                    bot.push_str(styles.borders.border_bottom_right.as_str());
                    buf.set_string(row_x, y, &bot, b_style);
                }
                VirtualRow::Columns(band) => {
                    for (x_off, col_w, cell_vrow) in band {
                        render_vrow(
                            modal,
                            cell_vrow,
                            row_x.saturating_add(*x_off),
                            *col_w,
                            y,
                            styles,
                            base_style,
                            buf,
                            field_rects,
                            radio_rects,
                            checkbox_rects,
                            button_rects,
                        );
                    }
                }
                VirtualRow::InputRow {
                    field_idx,
                    row_in_field,
                    prefix,
                } => {
                    let f = &modal.fields[*field_idx];
                    let is_focused = modal.focus == FormFocus::Input(*field_idx);

                    let (input_x, rem_w) = if let Some(ref p) = prefix {
                        let p_expanded = substitute_id_placeholders(p, &modal.committed_vars);
                        let spans = crate::bbcode::parse_bbcode_spans(&p_expanded, base_style);
                        let p_vis = unicode_width::UnicodeWidthStr::width(
                            crate::bbcode::strip_bbcode(&p_expanded).as_str(),
                        )
                        .min(row_w.saturating_sub(4));
                        buf.set_line(row_x, y, &ratatui::text::Line::from(spans), p_vis as u16);
                        (row_x + p_vis as u16, row_w.saturating_sub(p_vis))
                    } else {
                        (row_x, row_w)
                    };

                    let box_w = f
                        .spec
                        .width
                        .map(|w| (w as usize).min(rem_w).max(4.min(rem_w)))
                        .unwrap_or(rem_w) as u16;

                    if field_rects[*field_idx].width == 0 {
                        field_rects[*field_idx] =
                            Rect::new(input_x, y, box_w, f.visible_rows() as u16);
                    }

                    let box_style = if is_focused {
                        styles.input_box
                    } else {
                        styles.input_box_unfocused
                    };

                    for dx in 0..box_w {
                        buf[(input_x + dx, y)].set_char(' ').set_style(box_style);
                    }

                    let show_sb = f.spec.multiline
                        && f.spec.scrollbar
                        && f.lines.len() > f.visible_rows()
                        && box_w >= 4;
                    let bracket_unfocused =
                        !is_focused && styles.use_unfocused_input_brackets && box_w >= 3;
                    let text_x = if bracket_unfocused {
                        input_x + 1
                    } else {
                        input_x
                    };
                    let text_w = if show_sb {
                        box_w.saturating_sub(if bracket_unfocused { 3 } else { 1 }) as usize
                    } else if bracket_unfocused {
                        box_w.saturating_sub(2) as usize
                    } else {
                        box_w as usize
                    };

                    if bracket_unfocused {
                        buf[(input_x, y)].set_char('[').set_style(box_style);
                        let right_x = if show_sb {
                            input_x + box_w.saturating_sub(2)
                        } else {
                            input_x + box_w.saturating_sub(1)
                        };
                        buf[(right_x, y)].set_char(']').set_style(box_style);
                    }

                    let line_idx = f.scroll_y + *row_in_field;
                    if let Some(line_str) = f.lines.get(line_idx) {
                        let chars: Vec<char> = line_str.chars().collect();
                        let h_scroll = if !f.spec.multiline && is_focused && f.cursor_col >= text_w
                        {
                            f.cursor_col + 1 - text_w
                        } else {
                            0
                        };
                        let visible: String = if f.spec.masked {
                            "*".repeat(chars.iter().skip(h_scroll).take(text_w).count())
                        } else {
                            chars.iter().skip(h_scroll).take(text_w).collect()
                        };
                        buf.set_string(text_x, y, &visible, box_style);

                        if is_focused && line_idx == f.cursor_row {
                            let cur_vis_x = f.cursor_col.saturating_sub(h_scroll);
                            if cur_vis_x < text_w {
                                let cx = text_x + cur_vis_x as u16;
                                let cur_ch = if f.spec.masked && f.cursor_col < chars.len() {
                                    '*'
                                } else {
                                    chars.get(f.cursor_col).copied().unwrap_or(' ')
                                };
                                buf[(cx, y)]
                                    .set_char(cur_ch)
                                    .set_style(ResolvedThemeStyles::cursor_style_for(box_style));
                            }
                        }
                    }

                    if show_sb && *row_in_field == 0 {
                        render_modal_scrollbar(
                            input_x + box_w.saturating_sub(1),
                            y,
                            f.visible_rows(),
                            f.lines.len(),
                            f.scroll_y,
                            styles,
                            buf,
                        );
                    }
                }
                VirtualRow::RadioOptionRow { radio_idx, opt_idx } => {
                    if let Some(r) = modal.radios.get(*radio_idx) {
                        if let Some(opt) = r.spec.options.get(*opt_idx) {
                            let is_focused = modal.focus == FormFocus::Radio(*radio_idx);
                            let is_sel = r.selected == *opt_idx;
                            let glyph = if is_sel { "(●)" } else { "( )" };
                            let opt_text = substitute_id_placeholders(opt, &modal.committed_vars);
                            let line_str = format!(" {glyph} {opt_text} ");
                            let clipped: String = line_str.chars().take(row_w).collect();
                            let style = if is_focused && is_sel {
                                styles.highlight.add_modifier(Modifier::BOLD)
                            } else if is_sel {
                                styles
                                    .accent
                                    .bg(styles.background)
                                    .add_modifier(Modifier::BOLD)
                            } else if is_focused {
                                styles.text.bg(styles.background)
                            } else {
                                base_style
                            };
                            buf.set_string(row_x, y, &clipped, style);
                            radio_rects[*radio_idx][*opt_idx] =
                                Rect::new(row_x, y, clipped.chars().count() as u16, 1);
                        }
                    }
                }
                VirtualRow::RadioHorizontalRow { radio_idx } => {
                    if let Some(r) = modal.radios.get(*radio_idx) {
                        let is_focused = modal.focus == FormFocus::Radio(*radio_idx);
                        let mut cur_x = row_x;
                        for (opt_idx, opt) in r.spec.options.iter().enumerate() {
                            if cur_x >= right_bound {
                                break;
                            }
                            let is_sel = r.selected == opt_idx;
                            let glyph = if is_sel { "(●)" } else { "( )" };
                            let opt_text = substitute_id_placeholders(opt, &modal.committed_vars);
                            let item_str = format!(" {glyph} {opt_text} ");
                            let max_chars = (right_bound - cur_x) as usize;
                            let clipped: String = item_str.chars().take(max_chars).collect();
                            let style = if is_focused && is_sel {
                                styles.highlight.add_modifier(Modifier::BOLD)
                            } else if is_sel {
                                styles
                                    .accent
                                    .bg(styles.background)
                                    .add_modifier(Modifier::BOLD)
                            } else {
                                base_style
                            };
                            let w = clipped.chars().count() as u16;
                            buf.set_string(cur_x, y, &clipped, style);
                            radio_rects[*radio_idx][opt_idx] = Rect::new(cur_x, y, w, 1);
                            cur_x = cur_x.saturating_add(w + 1);
                        }
                    }
                }
                VirtualRow::CheckboxRow { checkbox_idx } => {
                    if let Some(cb) = modal.checkboxes.get(*checkbox_idx) {
                        let is_focused = modal.focus == FormFocus::Checkbox(*checkbox_idx);
                        let glyph = if cb.checked { "[x]" } else { "[ ]" };
                        let lbl = substitute_id_placeholders(&cb.spec.label, &modal.committed_vars);
                        let line_str = format!(" {glyph} {lbl} ");
                        let clipped: String = line_str.chars().take(row_w).collect();
                        let style = if is_focused {
                            styles.highlight.add_modifier(Modifier::BOLD)
                        } else if cb.checked {
                            styles
                                .accent
                                .bg(styles.background)
                                .add_modifier(Modifier::BOLD)
                        } else {
                            base_style
                        };
                        buf.set_string(row_x, y, &clipped, style);
                        checkbox_rects[*checkbox_idx] =
                            Rect::new(row_x, y, clipped.chars().count() as u16, 1);
                    }
                }
                VirtualRow::ButtonRow {
                    start_btn_idx,
                    count,
                    align,
                } => {
                    let total_w: usize = (0..*count)
                        .filter_map(|offset| modal.buttons.get(start_btn_idx + offset))
                        .map(|spec| {
                            let label = InteractiveMarkdownModal::button_label(spec);
                            unicode_width::UnicodeWidthStr::width(format!(" [ {label} ] ").as_str())
                        })
                        .sum::<usize>()
                        + count.saturating_sub(1);
                    let pad_left = match align {
                        bashmenu_core::ResolvedAlign::Left => 0,
                        bashmenu_core::ResolvedAlign::Center => row_w.saturating_sub(total_w) / 2,
                        bashmenu_core::ResolvedAlign::Right => row_w.saturating_sub(total_w),
                    };
                    let mut cur_x = row_x.saturating_add(pad_left as u16);
                    for offset in 0..*count {
                        let idx = start_btn_idx + offset;
                        let Some(spec) = modal.buttons.get(idx) else {
                            continue;
                        };
                        let label = InteractiveMarkdownModal::button_label(spec);
                        let rendered = format!(" [ {label} ] ");
                        let btn_w = unicode_width::UnicodeWidthStr::width(rendered.as_str()) as u16;
                        if cur_x >= right_bound {
                            break;
                        }
                        let max_cols = (right_bound - cur_x) as usize;
                        let mut clipped = String::new();
                        let mut clipped_w = 0usize;
                        for ch in rendered.chars() {
                            let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
                            if clipped_w + cw > max_cols {
                                break;
                            }
                            clipped.push(ch);
                            clipped_w += cw;
                        }
                        let base_btn = match spec.button_type {
                            ButtonType::Cancel => styles.modal_cancel_button,
                            ButtonType::Submit
                            | ButtonType::Ok
                            | ButtonType::Action
                            | ButtonType::Back
                            | ButtonType::Forward
                            | ButtonType::ClipboardCopy => {
                                styles.modal_yes_button.add_modifier(Modifier::BOLD)
                            }
                        };
                        let btn_style = if modal.focus == FormFocus::Button(idx) {
                            base_btn.add_modifier(Modifier::BOLD | Modifier::REVERSED)
                        } else {
                            base_btn
                        };
                        buf.set_string(cur_x, y, &clipped, btn_style);
                        button_rects[idx] = Rect::new(cur_x, y, clipped_w as u16, 1);
                        cur_x = cur_x.saturating_add(btn_w + 1);
                    }
                }
            }
        }

        for (vis_i, vrow) in vrows.iter().skip(eff_scroll).take(content_h).enumerate() {
            let y = content_top + vis_i as u16;
            render_vrow(
                self,
                vrow,
                left_x,
                avail_w,
                y,
                styles,
                base_style,
                buf,
                &mut field_rects,
                &mut radio_rects,
                &mut checkbox_rects,
                &mut button_rects,
            );
        }

        *self.last_field_rects.borrow_mut() = field_rects;
        *self.last_radio_rects.borrow_mut() = radio_rects;
        *self.last_checkbox_rects.borrow_mut() = checkbox_rects;
        *self.last_button_rects.borrow_mut() = button_rects;

        // Outer modal scrollbar
        if inner.width >= 4 {
            render_modal_scrollbar(
                inner.x + inner.width.saturating_sub(1),
                content_top,
                content_h,
                vrows.len(),
                eff_scroll,
                styles,
                buf,
            );
        }

        // Render fallback [ OK ] footer button only when the page defines no {button:...} controls
        if has_inline_buttons {
            *self.last_ok_rect.borrow_mut() = None;
        } else {
            let btn_y = inner.y + inner.height.saturating_sub(2);
            let ok_str = format!(" [ {} ] ", t!("common.buttons.ok"));
            let ok_w = ok_str.chars().count() as u16;
            let center_x = inner.x + inner.width / 2;
            let ok_x = center_x.saturating_sub(ok_w / 2).max(inner.x + 1);
            let right_bound = inner.x + inner.width;
            if ok_x < right_bound {
                let max_ok = (right_bound - ok_x) as usize;
                let clipped_ok: String = ok_str.chars().take(max_ok).collect();
                let ok_style = if self.focus == FormFocus::FallbackOk {
                    styles
                        .modal_yes_button
                        .add_modifier(Modifier::BOLD | Modifier::REVERSED)
                } else {
                    styles.modal_yes_button.add_modifier(Modifier::BOLD)
                };
                buf.set_string(ok_x, btn_y, &clipped_ok, ok_style);
                *self.last_ok_rect.borrow_mut() =
                    Some(Rect::new(ok_x, btn_y, clipped_ok.chars().count() as u16, 1));
            }
        }

        inner
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bashmenu_core::{parse_interactive_markdown_doc, parse_markdown_form_blocks};

    #[test]
    fn test_interactive_markdown_modal_input_editing_and_submit() {
        let md = "\
# Profile Setup
Username:
{input: default=\"andrew\" : id = userName : width = 30 : multiline = false : scrollbar = true}
Notes:
{input: default=\"Line 1\" : id = userNotes : multiline = true : scrollbar = true : height = 4}
";
        let blocks = parse_markdown_form_blocks(md);
        let mut modal = InteractiveMarkdownModal::new("Form", blocks);
        assert_eq!(modal.fields.len(), 2);
        assert_eq!(modal.focus, FormFocus::Input(0));

        // Append to single-line field 0 (typing alone does NOT update committed_vars yet)
        modal.handle_key_with_modifiers(KeyCode::Char('1'), KeyModifiers::NONE);
        assert_eq!(
            modal.committed_vars.get("userName").map(String::as_str),
            Some("andrew")
        );

        // Pressing Enter soft-refreshes committed_vars and stays on field 0
        assert!(modal
            .handle_key_with_modifiers(KeyCode::Enter, KeyModifiers::NONE)
            .is_none());
        assert_eq!(modal.focus, FormFocus::Input(0));
        assert_eq!(
            modal.committed_vars.get("userName").map(String::as_str),
            Some("andrew1")
        );

        // Tab to multiline field 1 and add a second line
        modal.handle_key_with_modifiers(KeyCode::Tab, KeyModifiers::NONE);
        assert_eq!(modal.focus, FormFocus::Input(1));
        modal.handle_key_with_modifiers(KeyCode::Enter, KeyModifiers::NONE);
        modal.paste("Line 2");

        // Tab to fallback [ OK ] and press Enter to continue/submit
        modal.handle_key_with_modifiers(KeyCode::Tab, KeyModifiers::NONE);
        assert_eq!(modal.focus, FormFocus::FallbackOk);
        let action = modal.handle_key_with_modifiers(KeyCode::Enter, KeyModifiers::NONE);
        match action {
            Some(InteractiveFormAction::Continue {
                action: None,
                args,
                vars,
            }) => {
                assert!(args.is_empty());
                assert_eq!(vars.get("userName").map(String::as_str), Some("andrew1"));
                assert_eq!(
                    vars.get("userNotes").map(String::as_str),
                    Some("Line 1\nLine 2")
                );
            }
            other => panic!("expected Continue, got {other:?}"),
        }
    }

    #[test]
    fn test_live_id_interpolation_soft_refresh_render() {
        let md = "\
What is your name: {input: default=\"andrew\": id=\"guestName\"}

According to my records, your name is \"{id:guestName}\".
";
        let blocks = parse_markdown_form_blocks(md);
        let mut modal = InteractiveMarkdownModal::new("Live", blocks);
        let styles = ResolvedThemeStyles::default();
        let area = Rect::new(0, 0, 80, 20);

        let buffer_text = |m: &InteractiveMarkdownModal| -> String {
            let mut buf = Buffer::empty(area);
            m.render(area, &styles, &mut buf);
            let mut s = String::new();
            for y in 0..area.height {
                for x in 0..area.width {
                    s.push_str(buf[(x, y)].symbol());
                }
                s.push('\n');
            }
            s
        };

        assert!(buffer_text(&modal).contains("your name is \"andrew\"."));
        modal.handle_key_with_modifiers(KeyCode::Char('!'), KeyModifiers::NONE);
        assert!(buffer_text(&modal).contains("your name is \"andrew\"."));
        modal.handle_key_with_modifiers(KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(modal.focus, FormFocus::Input(0));
        assert!(buffer_text(&modal).contains("your name is \"andrew!\"."));
    }

    #[test]
    fn test_interactive_markdown_modal_arrow_and_page_scrolling() {
        let mut md = String::new();
        for i in 1..=30 {
            md.push_str(&format!("- Line {i}\n"));
        }
        md.push_str("Name: {input: default=\"test\": id=\"name\"}\n");
        let blocks = parse_markdown_form_blocks(&md);
        let mut modal = InteractiveMarkdownModal::new("Scrollable", blocks);
        let styles = ResolvedThemeStyles::default();
        let area = Rect::new(0, 0, 60, 14);
        let mut buf = Buffer::empty(area);
        modal.render(area, &styles, &mut buf);

        assert_eq!(modal.focus, FormFocus::Input(0));
        assert_eq!(modal.scroll_offset, 0);
        modal.handle_key_with_modifiers(KeyCode::Down, KeyModifiers::NONE);
        assert_eq!(modal.scroll_offset, 1);
        modal.handle_key_with_modifiers(KeyCode::PageDown, KeyModifiers::NONE);
        assert!(modal.scroll_offset > 1);
        let after_pgdn = modal.scroll_offset;
        modal.handle_key_with_modifiers(KeyCode::Up, KeyModifiers::NONE);
        assert_eq!(modal.scroll_offset, after_pgdn - 1);
        modal.handle_key_with_modifiers(KeyCode::PageUp, KeyModifiers::NONE);
        assert_eq!(modal.scroll_offset, 0);
    }

    #[test]
    fn test_multipage_clear_buttons_and_reserved_scripts() {
        let md = "\
```bashmenu-bash:id=\"greetUser\"
{message:\"Hello $guestName\"}
```

# Page 1
Name: {input: default=\"Alice\": id=\"guestName\"}

{button: type=\"submit\": action=\"greetUser\"} {button: type=\"cancel\"}

{clear}

# Page 2
Welcome back, {id:guestName}!

{button: type=\"ok\"}
";
        let doc = parse_interactive_markdown_doc(md);
        assert!(doc.reserved_scripts.contains_key("greetUser"));
        assert_eq!(doc.pages.len(), 2);

        let mut modal = InteractiveMarkdownModal::from_pages("Wizard", doc.pages);
        assert!(modal.has_next_page());
        assert_eq!(modal.buttons.len(), 2);
        assert_eq!(modal.focus, FormFocus::Input(0));

        // Tab to Submit button and press Enter
        modal.handle_key_with_modifiers(KeyCode::Tab, KeyModifiers::NONE);
        assert_eq!(modal.focus, FormFocus::Button(0));
        let act = modal.handle_key_with_modifiers(KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(
            act,
            Some(InteractiveFormAction::Continue {
                action: Some("greetUser".to_string()),
                args: Vec::new(),
                vars: HashMap::from([("guestName".to_string(), "Alice".to_string())]),
            })
        );

        // Advance past {clear} to Page 2; committed_vars persists!
        assert!(modal.advance_page());
        assert!(!modal.has_next_page());
        assert_eq!(modal.current_page, 1);
        assert_eq!(
            modal.committed_vars.get("guestName").map(String::as_str),
            Some("Alice")
        );
        assert_eq!(modal.focus, FormFocus::Button(0));
    }

    #[test]
    fn test_radio_and_checkbox_interaction_and_live_refresh() {
        let md = "\
Choose an option:
{radio: rdoValue: \"Example 1\": \"Example 2\": \"Example 3\"}
{checkbox: enableLogs: \"Enable verbose logging\": false}
Selected: {id:rdoValue} | Logs: {id:enableLogs}
{button: type=\"submit\"}
";
        let doc = parse_interactive_markdown_doc(md);
        let mut modal = InteractiveMarkdownModal::from_pages("Choices", doc.pages);
        assert_eq!(modal.focus, FormFocus::Radio(0));
        assert_eq!(
            modal.committed_vars.get("rdoValue").map(String::as_str),
            Some("Example 1")
        );
        assert_eq!(
            modal.committed_vars.get("enableLogs").map(String::as_str),
            Some("false")
        );

        // Move radio selection down -> live refresh to Example 2
        modal.handle_key_with_modifiers(KeyCode::Down, KeyModifiers::NONE);
        assert_eq!(
            modal.committed_vars.get("rdoValue").map(String::as_str),
            Some("Example 2")
        );

        // Tab to checkbox and toggle with Space -> live refresh to true
        modal.handle_key_with_modifiers(KeyCode::Tab, KeyModifiers::NONE);
        assert_eq!(modal.focus, FormFocus::Checkbox(0));
        modal.handle_key_with_modifiers(KeyCode::Char(' '), KeyModifiers::NONE);
        assert_eq!(
            modal.committed_vars.get("enableLogs").map(String::as_str),
            Some("true")
        );

        // Render and verify selected glyphs and live interpolated text appear
        let area = Rect::new(0, 0, 80, 24);
        let mut buf = Buffer::empty(area);
        let styles = ResolvedThemeStyles::default();
        modal.render(area, &styles, &mut buf);
        let mut rendered = String::new();
        for y in 0..area.height {
            for x in 0..area.width {
                rendered.push_str(buf[(x, y)].symbol());
            }
            rendered.push('\n');
        }
        assert!(rendered.contains("(●) Example 2"));
        assert!(rendered.contains("[x] Enable verbose logging"));
        assert!(rendered.contains("Selected: Example 2 | Logs: true"));
    }

    #[test]
    fn test_action_button_run_in_place_and_set_var_writeback() {
        let md = "\
Host: {input: default=\"localhost\": id=\"targetHost\"}
Result: {id:lookupResult}
{button: type=\"action\": text=\"Lookup\": action=\"doLookup\"} {button: type=\"ok\"}
";
        let doc = parse_interactive_markdown_doc(md);
        let mut modal = InteractiveMarkdownModal::from_pages("Lookup", doc.pages);
        assert_eq!(modal.focus, FormFocus::Input(0));

        // Tab to Lookup (type="action") button and press Enter -> RunInPlace
        modal.handle_key_with_modifiers(KeyCode::Tab, KeyModifiers::NONE);
        assert_eq!(modal.focus, FormFocus::Button(0));
        let act = modal.handle_key_with_modifiers(KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(
            act,
            Some(InteractiveFormAction::RunInPlace {
                action: Some("doLookup".to_string()),
                args: Vec::new(),
                vars: HashMap::from([("targetHost".to_string(), "localhost".to_string())]),
            })
        );

        // Simulate script write-back via `{id:lookupResult="127.0.0.1"}`
        modal.set_var("lookupResult".to_string(), "127.0.0.1".to_string());
        let area = Rect::new(0, 0, 80, 16);
        let mut buf = Buffer::empty(area);
        let styles = ResolvedThemeStyles::default();
        modal.render(area, &styles, &mut buf);
        let mut rendered = String::new();
        for y in 0..area.height {
            for x in 0..area.width {
                rendered.push_str(buf[(x, y)].symbol());
            }
            rendered.push('\n');
        }
        assert!(rendered.contains("Result: 127.0.0.1"));
        assert!(rendered.contains("[ Lookup ]"));
    }

    #[test]
    fn test_page_navigation_runs_once_and_warning_banner() {
        let md = "\
{page: id=\"page1\": title=\"First Page\"}
{run: init1}
Name: {input: default=\"Alice\": id=\"guest\"}
{button: type=\"forward\"}

{page: id=\"page2\": title=\"Second Page\"}
{run: init2}
Hello {id:guest}!
{button: type=\"back\"} {button: type=\"action\": text=\"Go to page 1\": page=\"page1\"}
";
        let doc = parse_interactive_markdown_doc(md);
        let mut modal = InteractiveMarkdownModal::from_pages("Doc Title", doc.pages)
            .with_page_meta(doc.page_meta);

        // Page 0: active title + pending run fires once
        assert_eq!(modal.active_title(), "First Page");
        assert_eq!(modal.take_pending_runs(), vec![("init1".to_string(), None)]);
        assert!(modal.take_pending_runs().is_empty());

        // Push a warning banner and verify it renders in Yellow at top of modal
        modal.push_error_banner("Error: Exit Code 2 - Script failed");
        let area = Rect::new(0, 0, 80, 18);
        let mut buf = Buffer::empty(area);
        let styles = ResolvedThemeStyles::default();
        let inner = modal.render(area, &styles, &mut buf);
        let mut found_warning = false;
        for y in inner.y..inner.y + inner.height {
            let row_text: String = (inner.x..inner.x + inner.width)
                .map(|x| buf[(x, y)].symbol())
                .collect();
            if let Some(col) = row_text.find("Error: Exit Code 2") {
                found_warning = true;
                assert_eq!(buf[(inner.x + col as u16, y)].fg, styles.toast_warning);
            }
        }
        assert!(found_warning, "Expected warning banner at top of document");

        // Edit input to "Alice!" and press Forward button -> NavigateForward
        modal.handle_key_with_modifiers(KeyCode::Char('!'), KeyModifiers::NONE);
        modal.handle_key_with_modifiers(KeyCode::Tab, KeyModifiers::NONE);
        let fwd = modal.handle_key_with_modifiers(KeyCode::Enter, KeyModifiers::NONE);
        assert!(matches!(
            fwd,
            Some(InteractiveFormAction::NavigateForward { action: None, .. })
        ));

        // Advance to page 2: banner clears, title updates, init2 runs once
        assert!(modal.advance_page());
        assert!(modal.error_banners.is_empty());
        assert_eq!(modal.active_title(), "Second Page");
        assert_eq!(modal.take_pending_runs(), vec![("init2".to_string(), None)]);
        assert!(modal.take_pending_runs().is_empty());

        // Press button 0 (Back) -> NavigateBack, button 1 (page="page1") -> NavigateToPage
        let back = modal.handle_key_with_modifiers(KeyCode::Enter, KeyModifiers::NONE);
        assert!(matches!(
            back,
            Some(InteractiveFormAction::NavigateBack { action: None, .. })
        ));
        modal.handle_key_with_modifiers(KeyCode::Tab, KeyModifiers::NONE);
        let jump = modal.handle_key_with_modifiers(KeyCode::Enter, KeyModifiers::NONE);
        assert!(matches!(
            jump,
            Some(InteractiveFormAction::NavigateToPage {
                ref page_id,
                action: None,
                ..
            }) if page_id == "page1"
        ));

        // Jumping back to page1 preserves input value ("Alice!") and does NOT re-run init1
        assert!(modal.go_to_page_id("page1"));
        assert_eq!(modal.active_title(), "First Page");
        assert_eq!(modal.fields[0].value(), "Alice!");
        assert!(modal.take_pending_runs().is_empty());
    }

    #[test]
    fn test_input_default_id_placeholder_resolves_on_set_var() {
        let md = "\
{run: init}
OS: {input: default=\"{id:os}\": id=\"guestOS\"}
";
        let doc = parse_interactive_markdown_doc(md);
        let mut modal = InteractiveMarkdownModal::from_pages("System Environment", doc.pages);

        // Before {run: init} writes `os`, unresolved `{id:os}` expands to empty string (not literal)
        assert_eq!(modal.fields[0].value(), "");

        // When {run: init} writes `{id:os="Ubuntu 24.04"}`, untouched `guestOS` updates automatically
        modal.set_var("os".to_string(), "Ubuntu 24.04".to_string());
        assert_eq!(modal.fields[0].value(), "Ubuntu 24.04");
        assert_eq!(
            modal.committed_vars.get("guestOS").map(String::as_str),
            Some("Ubuntu 24.04")
        );

        // Once the user edits `guestOS`, subsequent `set_var("os", ...)` must not clobber their edit
        modal.handle_key_with_modifiers(KeyCode::Char('!'), KeyModifiers::NONE);
        assert_eq!(modal.fields[0].value(), "Ubuntu 24.04!");
        modal.set_var("os".to_string(), "Arch Linux".to_string());
        assert_eq!(modal.fields[0].value(), "Ubuntu 24.04!");
    }

    #[test]
    fn test_button_args_emitted_with_per_token_id_expansion() {
        let md = "\
{run: init: args=\"--fast --mode dev\"}
Name: {input: default=\"Jane Doe\": id=\"guest\"}
{button: type=\"action\": text=\"Go\": action=\"deploy\": args=\"update --user {id:guest} --flag\"}
";
        let doc = parse_interactive_markdown_doc(md);
        let mut modal = InteractiveMarkdownModal::from_pages("Args Test", doc.pages);

        assert_eq!(
            modal.take_pending_runs(),
            vec![("init".to_string(), Some("--fast --mode dev".to_string()))]
        );

        modal.handle_key_with_modifiers(KeyCode::Tab, KeyModifiers::NONE);
        let act = modal.handle_key_with_modifiers(KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(
            act,
            Some(InteractiveFormAction::RunInPlace {
                action: Some("deploy".to_string()),
                args: vec![
                    "update".to_string(),
                    "--user".to_string(),
                    "Jane Doe".to_string(),
                    "--flag".to_string(),
                ],
                vars: HashMap::from([("guest".to_string(), "Jane Doe".to_string())]),
            })
        );
    }

    #[test]
    fn test_clipboard_copy_button_emits_expanded_data() {
        let md = "\
OS: {input: default=\"Ubuntu 24.04\": id=\"guestOS\"}
{button: type=\"clipboard-copy\": text=\"Copy OS\": data=\"{concat: 'OS: ': {id:guestOS}}\"}
";
        let doc = parse_interactive_markdown_doc(md);
        let mut modal = InteractiveMarkdownModal::from_pages("Clipboard Test", doc.pages);

        modal.handle_key_with_modifiers(KeyCode::Tab, KeyModifiers::NONE);
        let act = modal.handle_key_with_modifiers(KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(
            act,
            Some(InteractiveFormAction::ClipboardCopy {
                data: "OS: Ubuntu 24.04".to_string(),
                action: None,
                args: Vec::new(),
                vars: HashMap::from([("guestOS".to_string(), "Ubuntu 24.04".to_string())]),
            })
        );
    }

    #[test]
    fn test_tab_and_backtab_auto_scroll_viewport_issue_128() {
        let mut md = String::new();
        for i in 1..=10 {
            md.push_str(&format!(
                "- **Field {i}:** description line\n  Input {i}: {{input: default=\"val{i}\": id=\"f{i}\"}}\n"
            ));
        }
        md.push_str("{button: type=\"ok\": text=\"Done\"}\n");

        let doc = parse_interactive_markdown_doc(&md);
        let mut modal = InteractiveMarkdownModal::from_pages("Long Form", doc.pages);
        let styles = ResolvedThemeStyles::default();
        let area = Rect::new(0, 0, 76, 12);
        let mut buf = Buffer::empty(area);

        // Initial render populates focus_vrows and viewport dimensions
        modal.render(area, &styles, &mut buf);
        assert_eq!(modal.scroll_offset, 0);
        assert_eq!(modal.focus, FormFocus::Input(0));

        // Tab forward all the way to the final Done button; viewport must auto-scroll down
        for _ in 0..10 {
            modal.handle_key_with_modifiers(KeyCode::Tab, KeyModifiers::NONE);
            modal.render(area, &styles, &mut buf);
        }
        assert_eq!(modal.focus, FormFocus::Button(0));
        assert!(
            modal.scroll_offset > 0,
            "Tabbing to off-screen bottom controls must auto-scroll viewport down"
        );
        let bottom_scroll = modal.scroll_offset;

        // Verify the focused [ Done ] button is actually rendered on screen
        let mut rendered = String::new();
        for y in 0..area.height {
            for x in 0..area.width {
                rendered.push_str(buf[(x, y)].symbol());
            }
            rendered.push('\n');
        }
        assert!(
            rendered.contains("[ Done ]"),
            "Focused bottom button must be visible on screen after Tab auto-scroll"
        );

        // Shift+Tab back up to the first input; viewport must auto-scroll back up
        for _ in 0..10 {
            modal.handle_key_with_modifiers(KeyCode::BackTab, KeyModifiers::SHIFT);
            modal.render(area, &styles, &mut buf);
        }
        assert_eq!(modal.focus, FormFocus::Input(0));
        assert!(
            modal.scroll_offset < bottom_scroll,
            "Shift+Tab back to top controls must auto-scroll viewport up"
        );
    }

    #[test]
    fn test_imh_fieldset_responsive_row_and_rtl_rendering() {
        let doc_src = r##"<section id="main" title="Layout Test">
<center>Centered Banner</center>
<row gap="2" stack-below="60">
<col width="50%">
<fieldset>
<legend>Database</legend>
<label>Host:</label> <input name="db_host" value="127.0.0.1" />
</fieldset>
</col>
<col width="50%">
<fieldset>
<legend>Options</legend>
<input type="checkbox" name="tls" checked /> Enable TLS
</fieldset>
</col>
</row>
</section>
"##;
        let doc = bashmenu_core::parse_interactive_markdown_doc(doc_src);
        let mut modal = InteractiveMarkdownModal::from_pages("Layout Test", doc.pages)
            .with_page_meta(doc.page_meta);
        modal.width_percent = Some(90);
        modal.height_percent = Some(80);
        let styles = ResolvedThemeStyles::builtin_default();

        // 1. Wide terminal (100x26): both fieldsets render side-by-side on the SAME row
        let wide_area = Rect::new(0, 0, 100, 26);
        let mut wide_buf = Buffer::empty(wide_area);
        modal.render(wide_area, &styles, &mut wide_buf);
        let mut wide_lines = Vec::new();
        for y in 0..wide_area.height {
            let mut row = String::new();
            for x in 0..wide_area.width {
                row.push_str(wide_buf[(x, y)].symbol());
            }
            wide_lines.push(row);
        }
        assert!(
            wide_lines
                .iter()
                .any(|l| l.contains("[ Database ]") && l.contains("[ Options ]")),
            "Wide terminal must render both fieldset legends side-by-side:\n{}",
            wide_lines.join("\n")
        );
        // Nested interactive widgets inside columns/fieldsets are focusable & have hit rects
        assert_eq!(modal.fields.len(), 1);
        assert_eq!(modal.checkboxes.len(), 1);
        assert!(modal.last_field_rects.borrow()[0].width > 0);
        assert!(modal.last_checkbox_rects.borrow()[0].width > 0);

        // 2. Narrow terminal (52x26): auto-stacks vertically (legends on different rows)
        let narrow_area = Rect::new(0, 0, 52, 26);
        let mut narrow_buf = Buffer::empty(narrow_area);
        modal.render(narrow_area, &styles, &mut narrow_buf);
        let mut narrow_lines = Vec::new();
        for y in 0..narrow_area.height {
            let mut row = String::new();
            for x in 0..narrow_area.width {
                row.push_str(narrow_buf[(x, y)].symbol());
            }
            narrow_lines.push(row);
        }
        let db_row = narrow_lines
            .iter()
            .position(|l| l.contains("[ Database ]"))
            .expect("Database fieldset must render when stacked");
        let opt_row = narrow_lines
            .iter()
            .position(|l| l.contains("[ Options ]"))
            .expect("Options fieldset must render when stacked");
        assert!(
            opt_row > db_row,
            "Narrow terminal must stack Options below Database (db={db_row}, opt={opt_row})"
        );

        // Verify goto_page_by_id navigates across <section> pages
        let multi = bashmenu_core::parse_interactive_markdown_doc(
            "<section id=\"p1\" title=\"P1\">\nHello\n</section>\n<section id=\"p2\" title=\"P2\">\nWorld\n</section>\n",
        );
        let mut m2 =
            InteractiveMarkdownModal::from_pages("P1", multi.pages).with_page_meta(multi.page_meta);
        assert_eq!(m2.current_page, 0);
        assert!(m2.goto_page_by_id("p2"));
        assert_eq!(m2.current_page, 1);
        assert!(m2.goto_page_by_id("#p1"));
        assert_eq!(m2.current_page, 0);
        assert!(!m2.goto_page_by_id("nonexistent"));
    }

    #[test]
    fn test_radio_focus_scrolls_modal_on_horizontal_and_vertical_edges() {
        let filler: String = (0..30).map(|i| format!("Line {i}\n\n")).collect();
        let styles = ResolvedThemeStyles::builtin_default();
        let area = Rect::new(0, 0, 80, 18);

        // 1. Horizontal radio: Left/Right switches option, Up/Down scrolls modal
        let h_src = format!(
            "{{radio: id=\"sort\": default=\"CPU\": layout=\"horizontal\": \"CPU\": \"MEM\"}}\n\n{filler}"
        );
        let h_doc = bashmenu_core::parse_interactive_markdown_doc(&h_src);
        let mut h_modal = InteractiveMarkdownModal::from_pages("H", h_doc.pages);
        let mut buf = Buffer::empty(area);
        h_modal.render(area, &styles, &mut buf);
        assert_eq!(h_modal.radios[0].selected, 0);
        assert_eq!(h_modal.scroll_offset, 0);

        // Down scrolls modal without flipping CPU -> MEM
        h_modal.handle_key_with_modifiers(KeyCode::Down, KeyModifiers::NONE);
        assert_eq!(h_modal.radios[0].selected, 0);
        assert_eq!(h_modal.scroll_offset, 1);

        // Right switches CPU -> MEM without scrolling
        h_modal.handle_key_with_modifiers(KeyCode::Right, KeyModifiers::NONE);
        assert_eq!(h_modal.radios[0].selected, 1);
        assert_eq!(h_modal.scroll_offset, 1);

        // Up scrolls modal back to 0 without flipping MEM -> CPU
        h_modal.handle_key_with_modifiers(KeyCode::Up, KeyModifiers::NONE);
        assert_eq!(h_modal.radios[0].selected, 1);
        assert_eq!(h_modal.scroll_offset, 0);

        // 2. Vertical radio: Down steps to last option, then scrolls modal instead of wrapping
        let v_src = format!("{{radio: id=\"mode\": \"One\": \"Two\"}}\n\n{filler}");
        let v_doc = bashmenu_core::parse_interactive_markdown_doc(&v_src);
        let mut v_modal = InteractiveMarkdownModal::from_pages("V", v_doc.pages);
        v_modal.render(area, &styles, &mut buf);
        assert_eq!(v_modal.radios[0].selected, 0);
        assert_eq!(v_modal.scroll_offset, 0);

        // First Down moves 0 -> 1
        v_modal.handle_key_with_modifiers(KeyCode::Down, KeyModifiers::NONE);
        assert_eq!(v_modal.radios[0].selected, 1);
        assert_eq!(v_modal.scroll_offset, 0);

        // Second Down at bottom option scrolls modal instead of wrapping to 0
        v_modal.handle_key_with_modifiers(KeyCode::Down, KeyModifiers::NONE);
        assert_eq!(v_modal.radios[0].selected, 1);
        assert_eq!(v_modal.scroll_offset, 1);
    }

    #[test]
    fn test_imh_modal_doc_vars_in_button_args_and_clipboard_copy() {
        let md = r#"{button: type="action": text="Run": action="go": args="--title {var:title} --sort {var:sort}"} {button: type="clipboard-copy": text="Copy": data="Title={var:title} Sort={var:sort}"}"#;
        let doc = bashmenu_core::parse_interactive_markdown_doc(md);
        let mut doc_vars = std::collections::BTreeMap::new();
        doc_vars.insert("title".to_string(), "My Server".to_string());
        doc_vars.insert("sort".to_string(), "mem".to_string());
        let mut modal =
            InteractiveMarkdownModal::from_pages("Test", doc.pages).with_doc_vars(doc_vars);

        // Focus is on button 0 ("Run")
        let act = modal.handle_key_with_modifiers(KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(
            act,
            Some(InteractiveFormAction::RunInPlace {
                action: Some("go".to_string()),
                args: vec![
                    "--title".to_string(),
                    "My Server".to_string(),
                    "--sort".to_string(),
                    "mem".to_string(),
                ],
                vars: HashMap::new(),
            })
        );

        // Move right to button 1 ("Copy") — verify single-pass expansion keeps `{id:...}` inside `{var:...}` literal
        modal
            .doc_vars
            .insert("title".to_string(), "Host {id:secret}".to_string());
        modal
            .committed_vars
            .insert("secret".to_string(), "LEAKED".to_string());
        modal.handle_key_with_modifiers(KeyCode::Right, KeyModifiers::NONE);
        let copy_act = modal.handle_key_with_modifiers(KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(
            copy_act,
            Some(InteractiveFormAction::ClipboardCopy {
                data: "Title=Host {id:secret} Sort=mem".to_string(),
                action: None,
                args: Vec::new(),
                vars: modal.committed_vars.clone(),
            })
        );
    }

    #[test]
    fn test_imh_fullscreen_uses_full_area_without_shadow_and_handles_close_click() {
        let doc = bashmenu_core::parse_interactive_markdown_doc("Full screen dashboard body");
        let mut modal = InteractiveMarkdownModal::from_pages("Dashboard", doc.pages)
            .with_dimensions(Some(100), Some(100));
        assert!(modal.is_fullscreen());

        let area = Rect::new(0, 0, 80, 24);
        assert_eq!(modal.dialog_dimensions(area), (80, 24));

        let styles = ResolvedThemeStyles::default();
        let mut buf = Buffer::empty(area);
        modal.render(area, &styles, &mut buf);

        // Corners must sit at the extreme edges of the terminal area.
        assert_eq!(buf[(0, 0)].symbol(), "┌");
        assert_eq!(buf[(79, 0)].symbol(), "┐");
        assert_eq!(buf[(0, 23)].symbol(), "└");
        assert_eq!(buf[(79, 23)].symbol(), "┘");

        // No modal drop-shadow character anywhere in the buffer.
        for y in 0..area.height {
            for x in 0..area.width {
                assert_ne!(
                    buf[(x, y)].symbol(),
                    "░",
                    "unexpected shadow cell at ({}, {})",
                    x,
                    y
                );
            }
        }

        // Clicking `[X]` on row 0 (top-right border at x = width - 3) closes the modal.
        let click = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: area.width - 3,
            row: 0,
            modifiers: KeyModifiers::NONE,
        };
        let act = modal.handle_mouse(click, area);
        assert!(matches!(act, Some(InteractiveFormAction::Cancel { .. })));
    }

    #[test]
    fn test_mouse_scroll_boundary_snapshot_and_no_overshoot() {
        let mut lines = String::new();
        for i in 0..40 {
            lines.push_str(&format!("Line {i}\n\n"));
        }
        let doc = bashmenu_core::parse_interactive_markdown_doc(&lines);
        let mut modal = InteractiveMarkdownModal::from_pages("Scroll Test", doc.pages);
        let area = Rect::new(0, 0, 80, 20);
        let styles = ResolvedThemeStyles::default();
        let mut buf = Buffer::empty(area);
        modal.render(area, &styles, &mut buf);

        let wheel_up = MouseEvent {
            kind: MouseEventKind::ScrollUp,
            column: 10,
            row: 10,
            modifiers: KeyModifiers::NONE,
        };
        let wheel_down = MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: 10,
            row: 10,
            modifiers: KeyModifiers::NONE,
        };

        // At top: repeated ScrollUp leaves snapshot unchanged and first ScrollDown moves immediately.
        let top_snap = modal.scroll_snapshot();
        for _ in 0..10 {
            modal.handle_mouse(wheel_up, area);
            assert_eq!(modal.scroll_snapshot(), top_snap);
        }
        modal.handle_mouse(wheel_down, area);
        assert!(modal.scroll_offset > 0);

        // Scroll to bottom, then hammer ScrollDown 15 more times.
        for _ in 0..100 {
            modal.handle_mouse(wheel_down, area);
        }
        let bottom_snap = modal.scroll_snapshot();
        for _ in 0..15 {
            modal.handle_mouse(wheel_down, area);
            assert_eq!(modal.scroll_snapshot(), bottom_snap);
        }
        // Very first ScrollUp moves immediately without unwinding invisible rows.
        modal.handle_mouse(wheel_up, area);
        assert!(modal.scroll_offset < bottom_snap.0);
    }
}

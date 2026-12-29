//! Menu definitions, schema normalization, and serialization for `bashmenu.mnu`.
//!
//! # Overview
//! This module defines the core data structures and serialization logic for the
//! hierarchical menu system in BashMenu. Menus in `bashmenu.mnu` use a human-friendly
//! "label-as-key" YAML structure where each item's visible display label serves as the
//! dictionary key for its properties:
//!
//! ```yaml
//! items:
//!   - '{divider}':
//!   - Applications:
//!       icon: '{nf:󰖟}'
//!       type: submenu
//!       submenu:
//!         title: Applications
//!         items:
//!           - Web Browser:
//!               action: '{scripts_dir}/webopen.sh'
//! ```
//!
//! # Architecture & Responsibilities
//! - [`MenuItem`]: Represents an individual entry in a menu, supporting command execution,
//!   nested submenus, script launching, text editing, notebooks, confirmation dialogs, and radio selections.
//! - [`MenuItemType`]: Enumerates all recognized item actions, from simple shell commands
//!   to interactive modals and submenus.
//! - [`ConfirmAction`]: Encapsulates actions invoked when a user answers "Yes" or "No" in a confirmation dialog.
//! - [`ExecutionMode`]: Controls subprocess presentation (`Console`, `Streaming`, or `Interactive`).
//! - Custom Serde Deserializer: Seamlessly normalizes plain strings, `{divider}` tokens,
//!   legacy dictionaries, and label-as-key YAML mappings into typed [`MenuItem`] vectors.
//!
//! # Example API Usage
//! ```no_run
//! use bashmenu_core::{load_menu, save_menu, MenuItem, MenuItemType, MenuSchema};
//! use std::path::Path;
//!
//! # fn main() -> anyhow::Result<()> {
//! // 1. Load menu hierarchy from disk
//! let menu: MenuSchema = load_menu("bashmenu.mnu")?;
//! println!("Menu Title: {}", menu.title);
//!
//! // 2. Iterate through top-level items
//! for item in &menu.items {
//!     if item.is_divider() {
//!         println!("--- Divider ---");
//!     } else {
//!         println!("Item: {} (type: {:?})", item.label, item.r#type);
//!     }
//! }
//! # Ok(())
//! # }
//! ```

use crate::error::{BashMenuError, Result};
use crate::macro_engine::{
    apply_dir_picker_macros, apply_dir_picker_macros_raw, apply_file_picker_macros,
    apply_file_picker_macros_raw, extract_first_message_macro, extract_picker_spec, extract_toasts,
    find_message_macro_span, interpolate_placeholders, parse_inline_macro_fields,
    scan_balanced_macro_end, shell_quote_for_context, MacroContext, MessageMacroData, PickerSpec,
    ToastNotification,
};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// Supported menu item types
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum MenuItemType {
    /// Visual horizontal divider rule
    #[serde(rename = "{divider}")]
    Divider,
    /// Executes a shell command
    #[serde(rename = "command")]
    #[default]
    Command,
    /// Opens a nested submenu
    #[serde(rename = "submenu")]
    Submenu,
    /// Opens an external linked `.mnu` file as a submenu
    #[serde(rename = "menu")]
    Menu,
    /// Opens the built-in or external text editor
    #[serde(rename = "editor")]
    Editor,
    /// Executes a script
    #[serde(rename = "script")]
    Script,
    /// Modifies a bashmenu configuration setting
    #[serde(rename = "config")]
    Config,
    /// Toggles a boolean configuration value
    #[serde(rename = "toggle")]
    Toggle,
    /// Selects an option from a radio list
    #[serde(rename = "radio")]
    Radio,
    /// Launches Yes/No confirmation dialog box
    #[serde(rename = "confirm")]
    Confirm,
    /// Opens the interactive theme selector modal
    #[serde(rename = "theme_selector")]
    ThemeSelector,
    /// Opens the interactive HTML layout picker modal
    #[serde(rename = "layout_picker")]
    LayoutPicker,
    /// Opens the interactive HTML note layout picker modal
    #[serde(rename = "note_layout_picker")]
    NoteLayoutPicker,
    /// Executes a built-in BashMenu action macro (e.g. `{help}`, `{refresh}`)
    #[serde(rename = "builtin")]
    Builtin,
    /// Exits BashMenu
    #[serde(rename = "exit")]
    Exit,
    /// Opens a notebook
    #[serde(rename = "notebook")]
    Notebook,
    /// Notebook note item
    #[serde(rename = "notebook_note")]
    NotebookNote,
    /// Empty notebook notice
    #[serde(rename = "notebook_empty")]
    NotebookEmpty,
    /// Returns to parent menu
    #[serde(rename = "back")]
    Back,
    /// Custom user-defined type
    #[serde(untagged)]
    Other(String),
}

/// Action payload for confirm dialog choices (can be a plain command string or structured action object).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ConfirmAction {
    /// Plain command or script string (e.g. `reboot` or `{scripts_dir}/ping.sh`)
    Simple(String),
    /// Structured action with specific type, action, title, and message
    Structured(ConfirmActionDetails),
}

impl ConfirmAction {
    /// Returns the raw command, action, or message string associated with this confirmation outcome.
    pub fn as_str(&self) -> &str {
        match self {
            ConfirmAction::Simple(s) => s.as_str(),
            ConfirmAction::Structured(d) => d
                .action
                .as_deref()
                .or(d.command.as_deref())
                .or(d.script.as_deref())
                .or(d.message.as_deref())
                .unwrap_or_default(),
        }
    }
}

impl From<&str> for ConfirmAction {
    /// Creates a simple action from a string slice.
    fn from(s: &str) -> Self {
        ConfirmAction::Simple(s.to_string())
    }
}

impl From<String> for ConfirmAction {
    /// Creates a simple action from an owned string.
    fn from(s: String) -> Self {
        ConfirmAction::Simple(s)
    }
}

/// Detailed configuration object for a confirmation dialog choice (`on_yes` or `on_no`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ConfirmActionDetails {
    /// Action type (e.g. `command`, `script`, `toast`)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#type: Option<String>,
    /// Target action payload
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    /// Shell command string
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// Script path
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    /// Optional dialog or toast title
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Message or toast text
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Prompt text if requesting interactive input
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// Whether output streams in a floating modal
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream: Option<bool>,
    /// Extra arbitrary properties
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// A normalized menu item definition.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MenuItem {
    /// Label or title displayed in the menu
    pub label: String,
    /// Item type directive
    pub r#type: MenuItemType,
    /// Nerd Font or emoji icon prefix
    pub icon: Option<String>,
    /// Shell command or action to execute
    pub command: Option<String>,
    /// Alias for command/action
    pub action: Option<String>,
    /// Script path
    pub script: Option<String>,
    /// File path for editors
    pub file: Option<String>,
    /// Input prompt
    pub prompt: Option<String>,
    /// Working directory for execution
    pub start_dir: Option<String>,
    /// Whether command requires interactive terminal session
    pub interactive: Option<bool>,
    /// Suppress stdout
    pub quiet: Option<bool>,
    /// Use alternate screen buffer
    pub alt_buffer: Option<bool>,
    /// Editor tabstop width
    pub tabstop: Option<usize>,
    /// Action to execute when Yes is selected (for confirm dialogs)
    pub on_yes: Option<ConfirmAction>,
    /// Action to execute when No is selected (for confirm dialogs)
    pub on_no: Option<ConfirmAction>,
    /// Nested submenu container
    pub submenu: Option<Submenu>,
    /// Additional custom keys
    pub extra: HashMap<String, serde_json::Value>,
    /// True once trusted template macros have been interpolated prior to user input.
    pub macros_interpolated: bool,
    /// Toast notifications extracted during pre-substitution template interpolation.
    pub pending_toasts: Vec<ToastNotification>,
}

impl MenuItem {
    /// Creates a divider item
    pub fn divider() -> Self {
        Self {
            label: "{divider}".to_string(),
            r#type: MenuItemType::Divider,
            ..Default::default()
        }
    }

    /// Returns the on_yes action for confirm dialogs
    pub fn on_yes(&self) -> Option<&str> {
        self.on_yes
            .as_ref()
            .map(|a| a.as_str())
            .filter(|s| !s.is_empty())
            .or_else(|| self.extra.get("on_yes").and_then(|v| v.as_str()))
    }

    /// Returns the on_yes action object for confirm dialogs
    pub fn on_yes_action(&self) -> Option<&ConfirmAction> {
        self.on_yes.as_ref()
    }

    /// Returns the on_no action for confirm dialogs
    pub fn on_no(&self) -> Option<&str> {
        self.on_no
            .as_ref()
            .map(|a| a.as_str())
            .filter(|s| !s.is_empty())
            .or_else(|| self.extra.get("on_no").and_then(|v| v.as_str()))
    }

    /// Returns the on_no action object for confirm dialogs
    pub fn on_no_action(&self) -> Option<&ConfirmAction> {
        self.on_no.as_ref()
    }

    /// Whether this item represents a divider
    pub fn is_divider(&self) -> bool {
        self.r#type == MenuItemType::Divider || self.label == "{divider}"
    }

    /// Configuration key associated with this item (e.g. `settings.use_nerd_fonts`)
    pub fn key(&self) -> Option<&str> {
        self.extra.get("key").and_then(|v| v.as_str())
    }

    /// Display title for dialogs or inspector
    pub fn title(&self) -> Option<&str> {
        self.extra
            .get("title")
            .and_then(|v| v.as_str())
            .or(self.prompt.as_deref())
    }

    /// Prompt or descriptive message for dialogs
    pub fn message(&self) -> Option<&str> {
        self.extra
            .get("message")
            .and_then(|v| v.as_str())
            .or_else(|| self.extra.get("text").and_then(|v| v.as_str()))
            .or(self.prompt.as_deref())
    }

    /// Picker mode if specified ("file" or "dir")
    pub fn picker(&self) -> Option<&str> {
        self.extra.get("picker").and_then(|v| v.as_str())
    }

    /// Whether input prompts for this item should mask characters with `*`
    pub fn masked(&self) -> bool {
        match self.extra.get("masked") {
            Some(serde_json::Value::Bool(b)) => return *b,
            Some(serde_json::Value::String(s)) => {
                return matches!(s.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes");
            }
            Some(serde_json::Value::Number(n)) => return n.as_i64().unwrap_or(0) != 0,
            _ => {}
        }
        self.inline_param_spec().map(|s| s.masked).unwrap_or(false)
    }

    /// Inspects command, action, script, and file fields for inline `{param:...}` or `{prompt:...}` macros.
    fn inline_param_spec(&self) -> Option<InlineParamSpec> {
        for field in [
            self.command.as_deref(),
            self.action.as_deref(),
            self.script.as_deref(),
            self.file.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if let Some(spec) = parse_inline_param_spec(field) {
                return Some(spec);
            }
        }
        None
    }

    /// Returns true if any executable or target payload field contains `{param...}` or `{prompt...}`
    pub fn has_param_placeholder(&self) -> bool {
        self.inline_param_spec().is_some()
    }

    /// Extracts and removes the first `{message:...}` interactive macro across
    /// `command`, `action`, and `script`, returning the interpolated message data.
    pub fn take_first_message_macro(&mut self, ctx: &MacroContext) -> Option<MessageMacroData> {
        let mut extracted: Option<MessageMacroData> = None;
        for field in [&mut self.command, &mut self.action, &mut self.script]
            .into_iter()
            .flatten()
        {
            if extracted.is_none() {
                if let Some((rem, msg)) = extract_first_message_macro(field, ctx) {
                    *field = rem;
                    extracted = Some(msg);
                }
            } else if let Some((start, end, _)) = find_message_macro_span(field) {
                let mut rem = String::with_capacity(field.len());
                rem.push_str(&field[..start]);
                rem.push_str(&field[end..]);
                *field = rem.trim().to_string();
            }
        }
        extracted
    }

    /// Returns true if any executable or target payload field still has
    /// non-empty content to run after interactive macro extraction.
    pub fn has_remaining_payload(&self) -> bool {
        [
            self.command.as_deref(),
            self.action.as_deref(),
            self.script.as_deref(),
            self.file.as_deref(),
        ]
        .into_iter()
        .flatten()
        .any(|s| !s.trim().is_empty())
    }

    /// Returns true when this item executes through a POSIX shell (`/bin/bash -c`).
    pub fn is_shell_target(&self) -> bool {
        !matches!(self.r#type, MenuItemType::Editor)
            && !matches!(self.r#type, MenuItemType::Other(ref s) if s == "toast")
    }

    /// Interpolates trusted template macros and extracts `{toast:...}` directives
    /// before user-supplied `{param}` or picker values are substituted.
    ///
    /// Idempotent: subsequent calls on the same item are no-ops so user-entered
    /// values containing `{command:...}` or `{toast:...}` can never be evaluated.
    pub fn interpolate_template_macros(&mut self, ctx: &MacroContext) {
        if self.macros_interpolated {
            return;
        }
        let mut toasts_captured = false;
        for s in [&mut self.command, &mut self.action, &mut self.script]
            .into_iter()
            .flatten()
        {
            let (clean, toasts) = extract_toasts(s, ctx);
            if !toasts_captured && !toasts.is_empty() {
                self.pending_toasts.extend(toasts);
                toasts_captured = true;
            }
            *s = interpolate_placeholders(&clean, ctx);
        }
        if let Some(ref mut s) = self.file {
            *s = interpolate_placeholders(s, ctx);
        }
        self.macros_interpolated = true;
    }

    /// Substitutes `{param...}` / `{prompt...}` with `value` across all payload fields.
    ///
    /// Shell-targeted fields (`command`, `action`, `script`) are POSIX shell-quoted
    /// by default unless the placeholder includes `:raw`. Non-shell fields (`file`,
    /// or `Editor`/`toast` items) receive the unquoted value.
    pub fn apply_param_placeholder(&mut self, value: &str) {
        let shell_escape = self.is_shell_target();
        if let Some(ref mut s) = self.command {
            *s = replace_inline_param_tokens(s, value, shell_escape);
        }
        if let Some(ref mut s) = self.action {
            *s = replace_inline_param_tokens(s, value, shell_escape);
        }
        if let Some(ref mut s) = self.script {
            *s = replace_inline_param_tokens(s, value, shell_escape);
        }
        if let Some(ref mut s) = self.file {
            *s = replace_inline_param_tokens(s, value, false);
        }
    }

    /// Modal header title for a `{param}` input dialog.
    ///
    /// Uses inline `title="..."` first, then explicit YAML `title:`, or empty
    /// string (no title) when neither is assigned.
    pub fn param_modal_title(&self) -> String {
        if let Some(spec) = self.inline_param_spec() {
            if let Some(t) = spec.title {
                if !t.trim().is_empty() {
                    return t;
                }
            }
        }
        if let Some(t) = self
            .extra
            .get("title")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
        {
            return t.to_string();
        }
        String::new()
    }

    /// Modal prompt message for a `{param}` input dialog.
    pub fn param_modal_prompt(&self) -> String {
        if let Some(p) = self.prompt.as_deref().filter(|s| !s.trim().is_empty()) {
            return p.to_string();
        }
        if let Some(m) = self
            .extra
            .get("message")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
        {
            return m.to_string();
        }
        if let Some(t) = self
            .extra
            .get("text")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
        {
            return t.to_string();
        }
        if let Some(spec) = self.inline_param_spec() {
            if let Some(p) = spec.prompt {
                if !p.trim().is_empty() {
                    return p;
                }
            }
            if spec.title.is_some() {
                return String::new();
            }
        }
        "Enter parameter:".to_string()
    }

    /// Pre-populated default text value for a `{param:default="..."}` input dialog.
    pub fn param_modal_default(&self) -> String {
        self.inline_param_spec()
            .and_then(|s| s.default_value)
            .unwrap_or_default()
    }

    /// Returns the first `{file_picker...}` or `{dir_picker...}` specification found across
    /// `file`, `action`, `command`, or `script`.
    pub fn first_picker_spec(&self, ctx: &MacroContext) -> Option<PickerSpec> {
        let def_start = self.start_dir.as_deref();
        for field in [
            self.file.as_deref(),
            self.action.as_deref(),
            self.command.as_deref(),
            self.script.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if field.contains("{file_picker") || field.contains("{dir_picker") {
                if let Some(spec) = extract_picker_spec(field, ctx, def_start) {
                    return Some(spec);
                }
            }
        }
        None
    }

    /// Substitutes `{file_picker...}` or `{dir_picker...}` macros across
    /// `file`, `action`, `command`, and `script`.
    ///
    /// Shell-targeted fields are POSIX shell-quoted by default unless `:raw` is set.
    pub fn apply_picker_result(
        &mut self,
        chosen_path: &Path,
        is_dir: bool,
        ctx: Option<&MacroContext>,
    ) {
        let shell_escape = self.is_shell_target();
        let apply_shell = if is_dir {
            if shell_escape {
                apply_dir_picker_macros
            } else {
                apply_dir_picker_macros_raw
            }
        } else if shell_escape {
            apply_file_picker_macros
        } else {
            apply_file_picker_macros_raw
        };
        let apply_raw = if is_dir {
            apply_dir_picker_macros_raw
        } else {
            apply_file_picker_macros_raw
        };
        if let Some(ref mut s) = self.file {
            *s = apply_raw(s, chosen_path, ctx);
        }
        if let Some(ref mut s) = self.action {
            *s = apply_shell(s, chosen_path, ctx);
        }
        if let Some(ref mut s) = self.command {
            *s = apply_shell(s, chosen_path, ctx);
        }
        if let Some(ref mut s) = self.script {
            *s = apply_shell(s, chosen_path, ctx);
        }
    }

    /// Extracts the first `{date_picker...}`, `{time_picker...}`, or `{datetime_picker...}`
    /// macro specification across `file`, `action`, `command`, and `script`.
    pub fn first_datetime_picker_spec(&self) -> Option<crate::macro_engine::DateTimePickerSpec> {
        for field in [
            self.file.as_deref(),
            self.action.as_deref(),
            self.command.as_deref(),
            self.script.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if field.contains("{date_picker")
                || field.contains("{time_picker")
                || field.contains("{datetime_picker")
            {
                if let Some(spec) = crate::macro_engine::extract_datetime_picker_spec(field) {
                    return Some(spec);
                }
            }
        }
        None
    }

    /// Substitutes `{date_picker...}`, `{time_picker...}`, or `{datetime_picker...}` macros
    /// across `file`, `action`, `command`, and `script`.
    pub fn apply_datetime_picker_result(
        &mut self,
        kind: crate::macro_engine::DateTimePickerKind,
        chosen: &str,
    ) {
        let shell_escape = self.is_shell_target();
        let apply_shell = if shell_escape {
            crate::macro_engine::apply_datetime_picker_macros
        } else {
            crate::macro_engine::apply_datetime_picker_macros_raw
        };
        if let Some(ref mut s) = self.file {
            *s = crate::macro_engine::apply_datetime_picker_macros_raw(s, kind, chosen);
        }
        if let Some(ref mut s) = self.action {
            *s = apply_shell(s, kind, chosen);
        }
        if let Some(ref mut s) = self.command {
            *s = apply_shell(s, kind, chosen);
        }
        if let Some(ref mut s) = self.script {
            *s = apply_shell(s, kind, chosen);
        }
    }

    /// Radio selection options as (value, label) pairs
    pub fn options(&self) -> Vec<(String, String)> {
        let mut list = Vec::new();
        if let Some(serde_json::Value::Array(seq)) = self.extra.get("options") {
            for item in seq {
                match item {
                    serde_json::Value::Object(map) => {
                        let val = map
                            .get("value")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default()
                            .to_string();
                        let lbl = map
                            .get("label")
                            .or_else(|| map.get("title"))
                            .and_then(|v| v.as_str())
                            .unwrap_or(&val)
                            .to_string();
                        list.push((val, lbl));
                    }
                    serde_json::Value::Array(pair) if pair.len() >= 2 => {
                        let val = pair[0].as_str().unwrap_or_default().to_string();
                        let lbl = pair[1].as_str().unwrap_or(&val).to_string();
                        list.push((val, lbl));
                    }
                    serde_json::Value::String(s) => {
                        list.push((s.clone(), s.clone()));
                    }
                    other => {
                        let s = format!("{:?}", other);
                        list.push((s.clone(), s));
                    }
                }
            }
        }
        list
    }

    /// Execution mode for this menu item
    pub fn execution_mode(&self) -> ExecutionMode {
        if let Some(s) = self
            .extra
            .get("exec_mode")
            .or_else(|| self.extra.get("execution_mode"))
            .and_then(|v| v.as_str())
        {
            match s.to_lowercase().as_str() {
                "streaming" | "stream" | "popup" | "stream_output" => ExecutionMode::Streaming,
                "interactive" | "floating" => ExecutionMode::Interactive,
                "kitty_console" | "bm-kitty" | "bm_kitty" | "kitty" => ExecutionMode::KittyConsole,
                "console" | "standard" | "terminal" => ExecutionMode::Console,
                _ => ExecutionMode::Console,
            }
        } else if self.is_streaming() {
            ExecutionMode::Streaming
        } else if self
            .extra
            .get("floating")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            ExecutionMode::Interactive
        } else {
            ExecutionMode::Console
        }
    }

    /// Whether this item executes in streaming mode
    pub fn is_streaming(&self) -> bool {
        if let Some(b) = self.extra.get("stream").and_then(|v| v.as_bool()) {
            if b {
                return true;
            }
        }
        if let Some(b) = self.extra.get("popup").and_then(|v| v.as_bool()) {
            if b {
                return true;
            }
        }
        self.interactive == Some(false)
    }

    /// Whether visual transitions should occur when switching to or from
    /// this item. Defaults to `true` unless `transition: false` is configured.
    pub fn transition_enabled(&self) -> bool {
        match self.extra.get("transition") {
            Some(serde_json::Value::Bool(b)) => *b,
            Some(serde_json::Value::String(s)) => !matches!(
                s.trim().to_ascii_lowercase().as_str(),
                "false" | "0" | "no" | "off" | "none"
            ),
            Some(serde_json::Value::Number(n)) => n.as_i64().unwrap_or(1) != 0,
            _ => true,
        }
    }

    /// Window percentage for floating dialogs (Streaming or Interactive mode)
    pub fn window_percent(&self) -> u16 {
        self.extra
            .get("window_percent")
            .and_then(|v| {
                if let Some(n) = v.as_u64() {
                    Some(n as u16)
                } else if let Some(n) = v.as_i64() {
                    Some(n as u16)
                } else if let Some(s) = v.as_str() {
                    s.trim().trim_end_matches('%').parse::<u16>().ok()
                } else {
                    None
                }
            })
            .map(|pct| pct.clamp(20, 100))
            .unwrap_or(65)
    }

    /// Whether floating Streaming/Interactive modals display the executed command
    pub fn show_command(&self) -> bool {
        self.extra
            .get("show_command")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    }
}

/// Execution mode for a menu command or action
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionMode {
    /// Streams stdout/stderr non-interactively into a sized floating popup modal
    Streaming,
    /// Launches an interactive subprocess inside an alternate screen modal terminal
    Interactive,
    /// Suspends raw mode, leaves alternate screen, and executes directly on the system terminal
    Console,
    /// Executes with native Kitty Graphics passthrough on Kitty-capable terminals,
    /// or via the built-in `/dev/fb0` `bm-kitty` wrapper on bare Linux TTYs
    KittyConsole,
}

/// Submenu container holding child items
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Submenu {
    /// Submenu display title
    pub title: String,
    /// Child menu items
    #[serde(default)]
    pub items: Vec<MenuItem>,
}

/// Root menu definition schema matching `bashmenu.mnu`
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MenuSchema {
    /// Menu specification version
    #[serde(default = "default_version")]
    pub version: String,
    /// Top-level menu title
    #[serde(default = "default_title")]
    pub title: String,
    /// Optional top-level menu icon (preserved on export/import and linked menus)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Menu items
    #[serde(default)]
    pub items: Vec<MenuItem>,
    /// Extra root fields
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// Default schema version string (`"0.0.1"`).
fn default_version() -> String {
    "0.0.1".to_string()
}

/// Default menu title string (`"Bash Menu"`).
fn default_title() -> String {
    "Bash Menu".to_string()
}

impl Default for MenuSchema {
    /// Returns the default menu schema with standard version and title.
    fn default() -> Self {
        Self {
            version: default_version(),
            title: default_title(),
            icon: None,
            items: Vec::new(),
            extra: HashMap::new(),
        }
    }
}

impl MenuSchema {
    /// Returns the optional top-level `icon:` metadata string stored on this `.mnu` file.
    pub fn icon(&self) -> Option<&str> {
        self.icon
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }

    /// Sets or clears the optional top-level `icon:` metadata string on this `.mnu` file.
    pub fn set_icon(&mut self, icon: Option<String>) {
        self.icon = icon.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    }

    /// Constructs a pure in-memory minimal fallback menu containing
    /// **Options & Settings**, **Help**, and **Exit** (never reading any files
    /// from disk or `{dev_dir}`).
    ///
    /// Used when the active mode's `bashmenu.mnu` cannot be found (e.g. Standard,
    /// `--local`, or `--repo`). `--no-config` uses `MenuSchema::default()` (zero items).
    pub fn minimal_default() -> Self {
        let settings_items = vec![
            MenuItem {
                label: "Change Layout [{layout}]".to_string(),
                r#type: MenuItemType::LayoutPicker,
                icon: Some("{nf:>:#ebeb}".to_string()),
                ..Default::default()
            },
            MenuItem {
                label: "Change Theme [{theme}]".to_string(),
                r#type: MenuItemType::ThemeSelector,
                icon: Some("{nf:>:#f050e}".to_string()),
                ..Default::default()
            },
            MenuItem {
                label: "Edit Configuration File [{bashmenu_yml}]".to_string(),
                r#type: MenuItemType::Editor,
                icon: Some("{nf::#f1de}".to_string()),
                action: Some("{bashmenu_yml}".to_string()),
                ..Default::default()
            },
            MenuItem {
                label: "Edit Menu File [{bashmenu_mnu}]".to_string(),
                r#type: MenuItemType::Editor,
                icon: Some("{nf::#f0279}".to_string()),
                action: Some("{bashmenu_mnu}".to_string()),
                file: Some("{bashmenu_mnu}".to_string()),
                ..Default::default()
            },
            MenuItem {
                label: "Edit Shortcuts File [{shortcuts_file}]".to_string(),
                r#type: MenuItemType::Editor,
                icon: Some("{nf::#f11c}".to_string()),
                action: Some("{shortcuts_file}".to_string()),
                file: Some("{shortcuts_file}".to_string()),
                ..Default::default()
            },
            MenuItem {
                label: "Edit Themes File [{bashmenu_themes}]".to_string(),
                r#type: MenuItemType::Editor,
                icon: Some("{nf::#e22b}".to_string()),
                action: Some("{bashmenu_themes}".to_string()),
                file: Some("{bashmenu_themes}".to_string()),
                ..Default::default()
            },
        ];

        let options_submenu = MenuItem {
            label: "[b]Options & Settings[/b]".to_string(),
            r#type: MenuItemType::Submenu,
            icon: Some("{nf::#f423:}".to_string()),
            submenu: Some(Submenu {
                title: "[b]Options & Settings[/b]".to_string(),
                items: settings_items,
            }),
            ..Default::default()
        };

        let divider = MenuItem {
            label: "{divider}".to_string(),
            r#type: MenuItemType::Divider,
            ..Default::default()
        };

        let help_item = MenuItem {
            label: "Help".to_string(),
            r#type: MenuItemType::Command,
            icon: Some("{nf::#f059}".to_string()),
            action: Some("{help}".to_string()),
            ..Default::default()
        };

        let exit_item = MenuItem {
            label: "Exit Menu".to_string(),
            r#type: MenuItemType::Exit,
            icon: Some("{nf::#f0a48}".to_string()),
            ..Default::default()
        };

        Self {
            version: default_version(),
            title: default_title(),
            icon: None,
            items: vec![options_submenu, divider, help_item, exit_item],
            extra: HashMap::new(),
        }
    }
}

// ---------------------------------------------------------------------------
// Custom Serialization and Deserialization for Label-as-Key YAML Schema
// ---------------------------------------------------------------------------

/// Intermediate serde representation for deserializing a menu item's YAML property map.
#[derive(Serialize, Deserialize)]
struct RawItemProperties {
    /// Item type discriminator
    #[serde(default)]
    pub r#type: MenuItemType,
    /// Icon glyph or sequence
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Shell command string
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// Generic action string
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    /// Script path
    #[serde(skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    /// File path to edit or display
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// Parameter input prompt text
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// Working directory for file picker or command
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_dir: Option<String>,
    /// Whether command runs interactively in raw terminal
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interactive: Option<bool>,
    /// Whether execution suppresses pause on exit
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quiet: Option<bool>,
    /// Whether command runs in alternate screen buffer
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alt_buffer: Option<bool>,
    /// Tabstop spacing
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tabstop: Option<usize>,
    /// Action executed on confirmation dialog 'Yes'
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_yes: Option<ConfirmAction>,
    /// Action executed on confirmation dialog 'No'
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_no: Option<ConfirmAction>,
    /// Submenu items container
    #[serde(skip_serializing_if = "Option::is_none")]
    pub submenu: Option<Submenu>,
    /// Additional unstructured fields preserved across roundtrips
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

impl<'de> Deserialize<'de> for MenuItem {
    /// Deserializes a menu item from polymorphic YAML representation (string shorthand, object, or map).
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let val = serde_json::Value::deserialize(deserializer)?;

        // -------------------------------------------------------------------
        // Case 1: Plain string literal (e.g. "{divider}" or shorthand command)
        // -------------------------------------------------------------------
        // In YAML, an item can be written simply as a scalar string:
        //   - '{divider}'
        //   - 'echo hello world'
        if let serde_json::Value::String(s) = &val {
            if s == "{divider}" {
                return Ok(MenuItem::divider());
            }
            return Ok(MenuItem {
                label: s.clone(),
                command: Some(s.clone()),
                action: Some(s.clone()),
                r#type: MenuItemType::Command,
                ..Default::default()
            });
        }

        // -------------------------------------------------------------------
        // Case 2: Mapping / Dictionary structure
        // -------------------------------------------------------------------
        if let serde_json::Value::Object(map) = &val {
            if map.is_empty() {
                return Ok(MenuItem::default());
            }

            // Step 2a: Check if explicit divider mapping: `{"{divider}": null}`
            if map.contains_key("{divider}") {
                return Ok(MenuItem::divider());
            }

            // Step 2b: Check if pre-normalized structure containing an explicit "label" key:
            //   - label: "My Command"
            //     command: "echo test"
            let has_label = map.contains_key("label");
            if has_label {
                let label = match map.get("label") {
                    Some(serde_json::Value::String(s)) => s.clone(),
                    _ => "Unnamed".to_string(),
                };
                let raw_props: RawItemProperties =
                    serde_json::from_value(serde_json::Value::Object(map.clone()))
                        .map_err(serde::de::Error::custom)?;
                let item_type =
                    if raw_props.submenu.is_some() && raw_props.r#type == MenuItemType::Command {
                        MenuItemType::Submenu
                    } else {
                        raw_props.r#type
                    };
                return Ok(MenuItem {
                    label,
                    r#type: item_type,
                    icon: raw_props.icon,
                    command: raw_props.command,
                    action: raw_props.action,
                    script: raw_props.script,
                    file: raw_props.file,
                    prompt: raw_props.prompt,
                    start_dir: raw_props.start_dir,
                    interactive: raw_props.interactive,
                    quiet: raw_props.quiet,
                    alt_buffer: raw_props.alt_buffer,
                    tabstop: raw_props.tabstop,
                    on_yes: raw_props.on_yes,
                    on_no: raw_props.on_no,
                    submenu: raw_props.submenu,
                    extra: raw_props.extra,
                    ..Default::default()
                });
            }

            // Step 2c: Standard label-as-key syntax:
            //   - "Menu Item Label":
            //       type: command
            //       action: "ls -la"
            // Or null-body header:
            //   - "Section Header": null
            if map.len() == 1 {
                let (k, v) = map.iter().next().unwrap();
                let label = k.clone();

                // Null body indicates a non-interactive label / header
                if v.is_null() {
                    return Ok(MenuItem {
                        label,
                        ..Default::default()
                    });
                }

                // Nested property mapping under the label key
                if let serde_json::Value::Object(_) = v {
                    let raw_props: RawItemProperties =
                        serde_json::from_value(v.clone()).map_err(serde::de::Error::custom)?;
                    let item_type = if raw_props.submenu.is_some()
                        && raw_props.r#type == MenuItemType::Command
                    {
                        MenuItemType::Submenu
                    } else {
                        raw_props.r#type
                    };
                    return Ok(MenuItem {
                        label,
                        r#type: item_type,
                        icon: raw_props.icon,
                        command: raw_props.command,
                        action: raw_props.action,
                        script: raw_props.script,
                        file: raw_props.file,
                        prompt: raw_props.prompt,
                        start_dir: raw_props.start_dir,
                        interactive: raw_props.interactive,
                        quiet: raw_props.quiet,
                        alt_buffer: raw_props.alt_buffer,
                        tabstop: raw_props.tabstop,
                        on_yes: raw_props.on_yes,
                        on_no: raw_props.on_no,
                        submenu: raw_props.submenu,
                        extra: raw_props.extra,
                        ..Default::default()
                    });
                }
            }
        }

        Ok(MenuItem::default())
    }
}

impl Serialize for MenuItem {
    /// Serializes a menu item back into concise label-as-key YAML format.
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        use serde::ser::SerializeMap;

        if self.is_divider() {
            let mut map = serializer.serialize_map(Some(1))?;
            map.serialize_entry("{divider}", &Option::<()>::None)?;
            return map.end();
        }

        let props = RawItemProperties {
            r#type: self.r#type.clone(),
            icon: self.icon.clone(),
            command: self.command.clone(),
            action: self.action.clone(),
            script: self.script.clone(),
            file: self.file.clone(),
            prompt: self.prompt.clone(),
            start_dir: self.start_dir.clone(),
            interactive: self.interactive,
            quiet: self.quiet,
            alt_buffer: self.alt_buffer,
            tabstop: self.tabstop,
            on_yes: self.on_yes.clone(),
            on_no: self.on_no.clone(),
            submenu: self.submenu.clone(),
            extra: self.extra.clone(),
        };

        let mut map = serializer.serialize_map(Some(1))?;
        map.serialize_entry(&self.label, &props)?;
        map.end()
    }
}

/// Specification for an inline parameter or prompt macro embedded in a command string.
#[derive(Debug, Clone, Default)]
struct InlineParamSpec {
    /// Optional modal header title (`title="..."`)
    title: Option<String>,
    /// Custom prompt label to display in the input modal (`text="..."` / `prompt="..."`)
    prompt: Option<String>,
    /// Optional pre-populated default text value (`default="..."`)
    default_value: Option<String>,
    /// Whether user input should be masked (password entry mode)
    masked: bool,
    /// Whether user input should opt out of POSIX shell quoting (`:raw`)
    raw: bool,
}

/// Finds earliest byte bounds and inner payload of `{param...}` or `{prompt...}`
/// starting at or after `from`, respecting quoted strings and nested `{...}`.
fn find_inline_param_span_from(text: &str, from: usize) -> Option<(usize, usize, &str)> {
    let bytes = text.as_bytes();
    let mut earliest: Option<(usize, usize, &str)> = None;
    for prefix in ["{param", "{prompt"] {
        let mut search_from = from.min(text.len());
        while let Some(rel) = text[search_from..].find(prefix) {
            let start = search_from + rel;
            // Skip double-brace escaped `{{param...}}`
            if start > 0 && bytes[start - 1] == b'{' {
                search_from = start + prefix.len();
                continue;
            }
            let after_prefix = &text[start + prefix.len()..];
            if let Some(first_ch) = after_prefix.chars().next() {
                if first_ch == '}' || first_ch == ':' {
                    if let Some(end) = scan_balanced_macro_end(text, start) {
                        let inner = if first_ch == ':' {
                            &text[start + prefix.len() + 1..end - 1]
                        } else {
                            ""
                        };
                        if earliest.map(|e| start < e.0).unwrap_or(true) {
                            earliest = Some((start, end, inner));
                        }
                        break;
                    }
                }
            }
            search_from = start + prefix.len();
        }
    }
    earliest
}

/// Finds byte bounds and inner directive payload of `{param...}` or `{prompt...}` in text.
fn find_inline_param_span(text: &str) -> Option<(usize, usize, &str)> {
    find_inline_param_span_from(text, 0)
}

/// Parses title, prompt text, default value, masked flag, and raw flag from the
/// inner payload of `{param:...}` or `{prompt:...}`.
fn parse_inline_param_inner(inner: &str) -> InlineParamSpec {
    let parsed = parse_inline_macro_fields(inner);
    InlineParamSpec {
        title: parsed.title,
        prompt: parsed.text,
        default_value: parsed.default_value,
        masked: parsed.masked,
        raw: parsed.raw,
    }
}

/// Parses prompt message and masked flag from an inline `{param:...}` directive.
fn parse_inline_param_spec(text: &str) -> Option<InlineParamSpec> {
    let (_, _, inner) = find_inline_param_span(text)?;
    Some(parse_inline_param_inner(inner))
}

/// Replaces all occurrences of `{param...}` or `{prompt...}` in text with the
/// user-provided value, POSIX shell-quoting by default when `shell_escape` is true
/// unless the placeholder opts out with `:raw`.
fn replace_inline_param_tokens(text: &str, value: &str, shell_escape: bool) -> String {
    let mut out = text.to_string();
    let mut search_from = 0usize;
    while let Some((start, end, inner)) = find_inline_param_span_from(&out, search_from) {
        let spec = parse_inline_param_inner(inner);
        let replacement = if shell_escape && !spec.raw {
            shell_quote_for_context(&out, start, value)
        } else {
            value.to_string()
        };
        out.replace_range(start..end, &replacement);
        search_from = start + replacement.len();
    }
    out
}

/// Resolves a linked external `.mnu` file path (from `type: menu` or `{menu: <path>}`).
///
/// Expands BashMenu placeholders and leading `~`. Relative paths are checked first
/// relative to `parent_menu_dir` (the folder of the currently active `.mnu` file),
/// then `ctx.effective_config_dir()`, then `ctx.dev_dir`, falling back to
/// `parent_menu_dir` (or `ctx.effective_config_dir()`) when the file does not yet exist.
pub fn resolve_linked_menu_path(
    raw_path: &str,
    parent_menu_dir: Option<&Path>,
    ctx: &crate::macro_engine::MacroContext,
) -> std::path::PathBuf {
    let trimmed = raw_path.trim();
    let unwrapped = if (trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2)
        || (trimmed.starts_with('\'') && trimmed.ends_with('\'') && trimmed.len() >= 2)
    {
        &trimmed[1..trimmed.len() - 1]
    } else {
        trimmed
    };
    let expanded = crate::macro_engine::interpolate_placeholders(unwrapped, ctx);
    let expanded = expanded.trim();

    let path = if let Some(rest) = expanded.strip_prefix("~/") {
        ctx.home_dir.join(rest)
    } else if expanded == "~" {
        ctx.home_dir.clone()
    } else {
        std::path::PathBuf::from(expanded)
    };

    if path.is_absolute() {
        return path;
    }

    if let Some(parent) = parent_menu_dir {
        let cand = parent.join(&path);
        if cand.exists() {
            return cand;
        }
    }
    let cfg_cand = ctx.effective_config_dir().join(&path);
    if cfg_cand.exists() {
        return cfg_cand;
    }
    if ctx.repo_mode {
        let dev_cand = ctx.dev_dir.join(&path);
        if dev_cand.exists() {
            return dev_cand;
        }
    }

    if let Some(parent) = parent_menu_dir {
        parent.join(path)
    } else {
        cfg_cand
    }
}

/// Loads and parses `bashmenu.mnu` from the specified path.
pub fn load_menu<P: AsRef<Path>>(path: P) -> Result<MenuSchema> {
    let p = path.as_ref();
    let content = fs::read_to_string(p).map_err(|e| BashMenuError::Io {
        path: p.to_path_buf(),
        source: e,
    })?;
    let menu: MenuSchema = serde_saphyr::from_str(&content)?;
    Ok(menu)
}

/// Serializes and saves menu schema to disk using clean label-as-key formatting.
pub fn save_menu<P: AsRef<Path>>(path: P, menu: &MenuSchema) -> Result<()> {
    if crate::is_no_save_mode() {
        return Err(BashMenuError::NoSaveMode);
    }
    let p = path.as_ref();
    let yaml_body = serde_saphyr::to_string(menu)?;
    fs::write(p, yaml_body).map_err(|e| BashMenuError::Io {
        path: p.to_path_buf(),
        source: e,
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_load_menu_fixture() {
        let fixture_path = Path::new("../../defaults/bashmenu.mnu");
        if fixture_path.exists() {
            let menu = load_menu(fixture_path).expect("Failed to load bashmenu.mnu");
            assert_eq!(menu.title, "Bash Menu");
            assert!(!menu.items.is_empty(), "Items should not be empty");

            // First item is a divider
            assert!(menu.items[0].is_divider());

            // Second item is "Notes [{notebooks_dir}/notes.yml]"
            let notes_item = &menu.items[1];
            assert_eq!(notes_item.label, "Notes [{notebooks_dir}/notes.yml]");
            assert_eq!(notes_item.r#type, MenuItemType::Notebook);

            // Submenu item is "Applications"
            let app_submenu = &menu.items[3];
            assert_eq!(app_submenu.label, "Applications");
            assert_eq!(app_submenu.r#type, MenuItemType::Submenu);
            assert!(app_submenu.submenu.is_some());

            let sub = app_submenu.submenu.as_ref().unwrap();
            assert!(!sub.items.is_empty());
        }
    }

    #[test]
    fn test_menu_item_transition_enabled() {
        let item_default = MenuItem::default();
        assert!(item_default.transition_enabled());

        let mut item_disabled = MenuItem::default();
        item_disabled
            .extra
            .insert("transition".to_string(), serde_json::Value::Bool(false));
        assert!(!item_disabled.transition_enabled());

        let mut item_str_off = MenuItem::default();
        item_str_off.extra.insert(
            "transition".to_string(),
            serde_json::Value::String("off".to_string()),
        );
        assert!(!item_str_off.transition_enabled());

        let mut item_enabled = MenuItem::default();
        item_enabled
            .extra
            .insert("transition".to_string(), serde_json::Value::Bool(true));
        assert!(item_enabled.transition_enabled());
    }

    #[test]
    fn test_linked_menu_macro_and_path_resolution() {
        use crate::config::Settings;
        use crate::macro_engine::{extract_menu_macro_path, MacroContext};

        // 1. Macro extraction: plain, spaced, quoted, nested braces, escaped
        assert_eq!(
            extract_menu_macro_path("{menu: path/homelab.mnu}").as_deref(),
            Some("path/homelab.mnu")
        );
        assert_eq!(
            extract_menu_macro_path("{MENU: \"/tmp/work tools.mnu\"}").as_deref(),
            Some("/tmp/work tools.mnu")
        );
        assert_eq!(
            extract_menu_macro_path("{menu: {home}/menus/games.mnu}").as_deref(),
            Some("{home}/menus/games.mnu")
        );
        assert_eq!(
            extract_menu_macro_path("{{menu: escaped.mnu}}"),
            None,
            "Double-brace escaped macro must not match"
        );
        assert_eq!(extract_menu_macro_path("{menu:   }"), None);

        // 2. MenuItemType::Menu YAML round-trip
        let yaml = r#"
title: Root
items:
  - Homelab:
      type: menu
      file: "{home}/menus/homelab.mnu"
"#;
        let parsed: MenuSchema = serde_saphyr::from_str(yaml).expect("parse menu YAML");
        assert_eq!(parsed.items.len(), 1);
        assert_eq!(parsed.items[0].r#type, MenuItemType::Menu);
        assert_eq!(
            parsed.items[0].file.as_deref(),
            Some("{home}/menus/homelab.mnu")
        );

        // 3. Relative path resolves against parent menu dir first
        let tmp_dir =
            std::env::temp_dir().join(format!("bashmenu_link_menu_test_{}", std::process::id()));
        let parent_dir = tmp_dir.join("parent");
        std::fs::create_dir_all(&parent_dir).unwrap();
        let target = parent_dir.join("sub.mnu");
        std::fs::write(&target, "title: Sub\nitems: []\n").unwrap();

        let cfg = crate::config::BashMenuConfig::default();
        let mut ctx = MacroContext::new(&cfg);
        ctx.home_dir = tmp_dir.clone();
        let resolved = resolve_linked_menu_path("sub.mnu", Some(&parent_dir), &ctx);
        assert_eq!(resolved, target);
        let _ = std::fs::remove_dir_all(&tmp_dir);

        // 4. Configurable max_menu_depth defaults to 16 and honors custom overrides
        let default_settings = Settings::default();
        assert_eq!(default_settings.effective_max_menu_depth(), 16);
        let custom_settings = Settings {
            max_menu_depth: Some(42),
            ..Settings::default()
        };
        assert_eq!(custom_settings.effective_max_menu_depth(), 42);
        let zero_settings = Settings {
            max_menu_depth: Some(0),
            ..Settings::default()
        };
        assert_eq!(zero_settings.effective_max_menu_depth(), 1);
    }
}

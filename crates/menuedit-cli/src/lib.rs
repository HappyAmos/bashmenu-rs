//! Library module for MenuEdit core tree navigation and menu manipulation.

pub mod item_edit;
pub mod merge_wizard;
pub mod shortcut_editor;
pub mod tree;
pub mod type_picker;

use anyhow::Result;
use bashmenu_core::{
    interpolate_placeholders, load_menu, save_menu, BashMenuConfig, MacroContext, MenuItem,
    MenuItemType, MenuSchema, Submenu,
};
use bashmenu_tui::{split_label_brackets, strip_bbcode, visible_text_len};
use std::collections::HashSet;
use std::path::PathBuf;

pub use item_edit::{
    render_item_preview_line, BrowseTarget, FocusControl, ItemEditModal, ItemEditResult,
    MultiLineInput, TextInput,
};
pub use merge_wizard::run_merge_wizard;
pub use shortcut_editor::{
    format_shortcut_inspector, render_shortcut_editor_screen, run_shortcut_editor, KeyCaptureModal,
    LeaderSettingsModal, ShortcutEditModal, ShortcutEditorState,
};
pub use tree::{
    delete_item, duplicate_item, export_menu_schema, find_item, find_item_mut, find_node_path,
    flatten_tree, import_menu_schema, indent_item, insert_item_after, insert_item_into_submenu,
    move_down_sibling, move_up_sibling, mutate_item_type, outdent_item, slugify_export_filename,
    toggle_all_nodes, truncate_left_with_ellipsis, ExportScope, ImportPlacement, ImportWrapMode,
    VisibleNode,
};
pub use type_picker::{ItemTypePickerModal, ITEM_TYPES};

/// Detailed help reference text displayed in the item properties editor help modal.
pub const ITEM_EDIT_HELP_TEXT: &str = "\
BashMenu Item Properties (Editor Help)

── 1. Text Fields ──

Title / Label (title | label)
  Visible text of the menu entry, aligned at column 11
  after the fixed 4-column icon slot.

Icon / Glyph (icon | glyph)
  Leading glyph drawn in a 4-column slot.
  Adaptive form {nf:<char>:<nerd_hex>:<emoji>}.
  Press F4 / CTRL+N to search Nerd Font & Emoji glyphs.

Action / Command / Script / File / Key
  Payload executed when the entry is selected.
  Type-specific key: command->command, script->script,
  editor->file, notebook->file, toggle/config->key, python->python.
  Can embed dynamic directives: {file_picker}, {param}, {dir_picker}.

Notebook File Path (file) [notebook]
  Path to YAML notebook notes file. Defaults to {notebooks_dir}/notes.yml.

Message / Prompt Text (message | prompt)
  Text shown to user, or prompt displayed for input/confirm modals.

Radio Options (options) [radio]
  Selectable choices presented in a radio dialog modal.

Template Path (template) [inject_block]
  Source file whose contents are injected.

Target Path (target) [inject_block]
  Destination file edited on install or removal.

── 2. Execution Modes & Flags ──

Streaming Mode: Live output inside floating popup window (interactive=false, stream=true)
Interactive Mode: Floating interactive window above menu (interactive=true, floating=true)
Console Mode: Full-screen terminal in dedicated alternate buffer; quiet flag controls pause
Window Size %: Percentage of screen dimensions used by floating windows (20-100)
Alt Buffer: Run command inside alternate screen buffer (alt_buffer=true)
No Formatting: Disable BBCode parsing in title/message (no_formatting=true)
Quiet: Return immediately without pause prompt (quiet=true)
Show Whitespace: Display visible tabs and spaces in editor (show_whitespace=true)
External: Execute outside terminal sandbox (external=true)
";

pub use bashmenu_core::placeholder_help_text;

/// Returns the 5-character badge identifying an item's type
pub fn get_type_badge(item: &MenuItem) -> &'static str {
    if item.is_divider() {
        return "[DIV]";
    }
    match &item.r#type {
        MenuItemType::Submenu => "[DIR]",
        MenuItemType::Menu => "[MNU]",
        MenuItemType::Command => "[CMD]",
        MenuItemType::Script => "[SCR]",
        MenuItemType::Config => "[CFG]",
        MenuItemType::Toggle => "[TGL]",
        MenuItemType::Radio => "[RAD]",
        MenuItemType::Editor => "[EDT]",
        MenuItemType::Notebook => "[NBK]",
        MenuItemType::NotebookNote => "[NOT]",
        MenuItemType::NotebookEmpty => "[EMP]",
        MenuItemType::Exit => "[EXT]",
        MenuItemType::Back => "[BCK]",
        MenuItemType::ThemeSelector => "[THM]",
        MenuItemType::LayoutPicker => "[LAY]",
        MenuItemType::Confirm => "[CNF]",
        MenuItemType::Python => "[PY ]",
        MenuItemType::Other(s) => match s.as_str() {
            "confirm" => "[CNF]",
            "message" => "[MSG]",
            "info" => "[INF]",
            "imarkdown" | "imh" | "ihtml" => "[IMH]",
            "inject_block" => "[INJ]",
            "theme_selector" => "[THM]",
            "layout_picker" => "[LAY]",
            "notebook" => "[NBK]",
            "menu" => "[MNU]",
            "back" => "[BCK]",
            "exit" => "[EXT]",
            _ => "[???]",
        },
        _ => "[???]",
    }
}

/// Formats the property inspector panel content for a given menu item
pub fn format_inspector_text(
    item: &MenuItem,
    cfg: Option<&BashMenuConfig>,
    avail_w: usize,
) -> Vec<String> {
    let default_cfg = BashMenuConfig::default();
    let effective_cfg = cfg.unwrap_or(&default_cfg);
    let mut ctx = MacroContext::new(effective_cfg).with_allow_command_macros(false);
    ctx.window_width = avail_w;

    if item.is_divider() {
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

        let exp_char = interpolate_placeholders(char_val, &ctx);
        let div_glyph = if exp_char.is_empty() {
            "─".to_string()
        } else {
            exp_char
        };

        let target_len = length_val
            .parse::<usize>()
            .unwrap_or_else(|_| avail_w.max(10));
        let disp_len = target_len.min(avail_w.max(10));
        let rep = div_glyph.repeat(disp_len);
        let preview_line = if rep.chars().count() > disp_len {
            rep.chars().take(disp_len).collect::<String>()
        } else {
            rep
        };

        return vec![
            "[DIV] DIVIDER".to_string(),
            String::new(),
            format!("Repeating Char (Theme): {}", char_val),
            format!("Length Directive (Theme): {}", length_val),
            String::new(),
            "Preview:".to_string(),
            preview_line,
        ];
    }

    let badge = get_type_badge(item);
    let type_name = match &item.r#type {
        MenuItemType::Other(s) => s.to_uppercase(),
        t => format!("{:?}", t).to_uppercase(),
    };

    let exp_title = interpolate_placeholders(&item.label, &ctx);
    let mut lines = vec![
        format!("{} {}", badge, type_name),
        format!("Title/Label: {}", item.label),
    ];
    if exp_title != item.label {
        lines.push(format!("Expanded Title: {}", exp_title));
    }

    let raw_icon = item
        .icon
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(bashmenu_core::DEFAULT_ITEM_ICON);

    if let Some(ref icon) = item.icon {
        lines.push(format!("Icon/Glyph: {}", icon));
        let exp_icon = interpolate_placeholders(icon, &ctx);
        if exp_icon != *icon {
            lines.push(format!("Expanded Icon: {}", exp_icon));
        }
    } else {
        lines.push(format!("Icon/Glyph: {} (Theme Default)", raw_icon));
    }

    let action = item
        .action
        .as_ref()
        .or(item.command.as_ref())
        .or(item.script.as_ref())
        .or(item.file.as_ref());
    if let Some(act) = action {
        lines.push(format!("Action/Target: {}", act));
        let exp_act = interpolate_placeholders(act, &ctx);
        if exp_act != *act {
            lines.push(format!("Expanded Action: {}", exp_act));
        }
    }

    if let Some(val) = item.extra.get("key").and_then(|v| v.as_str()) {
        lines.push(format!("Config Key: {}", val));
    }

    if let Some(ref prompt) = item.prompt {
        lines.push(format!("Message/Prompt: {}", prompt));
        let exp_prompt = interpolate_placeholders(prompt, &ctx);
        if exp_prompt != *prompt {
            lines.push(format!("Expanded Message: {}", exp_prompt));
        }
    } else if let Some(msg) = item.extra.get("message").and_then(|v| v.as_str()) {
        lines.push(format!("Message/Prompt: {}", msg));
        let exp_msg = interpolate_placeholders(msg, &ctx);
        if exp_msg != msg {
            lines.push(format!("Expanded Message: {}", exp_msg));
        }
    }

    if let Some(tmpl) = item.extra.get("template").and_then(|v| v.as_str()) {
        lines.push(format!("Template: {}", tmpl));
        let exp_tmpl = interpolate_placeholders(tmpl, &ctx);
        if exp_tmpl != tmpl {
            lines.push(format!("Expanded Template: {}", exp_tmpl));
        }
    }

    if let Some(tgt) = item.extra.get("target").and_then(|v| v.as_str()) {
        lines.push(format!("Target File: {}", tgt));
        let exp_tgt = interpolate_placeholders(tgt, &ctx);
        if exp_tgt != tgt {
            lines.push(format!("Expanded Target: {}", exp_tgt));
        }
    }

    if let Some(bid) = item.extra.get("block_id").and_then(|v| v.as_str()) {
        lines.push(format!("Block ID: {}", bid));
    }

    if let Some(ref sdir) = item.start_dir {
        lines.push(format!("Start Directory: {}", sdir));
        let exp_sdir = interpolate_placeholders(sdir, &ctx);
        if exp_sdir != *sdir {
            lines.push(format!("Expanded Directory: {}", exp_sdir));
        }
    }

    if let Some(pkr) = item.extra.get("picker").and_then(|v| v.as_str()) {
        lines.push(format!("Picker Type: {}", pkr));
    }

    if let Some(oy) = item.on_yes() {
        lines.push(format!("On Yes Action: {}", oy));
    }

    if let Some(on) = item.on_no() {
        lines.push(format!("On No Action: {}", on));
    }

    if let Some(alt) = item.alt_buffer {
        lines.push(format!("Alt Buffer: {}", alt));
    }

    if let Some(nf) = item.extra.get("no_formatting").and_then(|v| v.as_bool()) {
        lines.push(format!("No Formatting: {}", nf));
    }

    let mut flags = Vec::new();
    if let Some(b) = item.extra.get("stream").and_then(|v| v.as_bool()) {
        flags.push(format!("stream={}", b));
    }
    if let Some(b) = item.quiet {
        flags.push(format!("quiet={}", b));
    }
    if let Some(b) = item.interactive {
        flags.push(format!("interactive={}", b));
    }
    if let Some(b) = item.extra.get("show_command").and_then(|v| v.as_bool()) {
        flags.push(format!("show_command={}", b));
    }
    if let Some(b) = item.extra.get("show_whitespace").and_then(|v| v.as_bool()) {
        flags.push(format!("show_whitespace={}", b));
    }
    if let Some(b) = item.extra.get("masked").and_then(|v| v.as_bool()) {
        flags.push(format!("masked={}", b));
    }
    if let Some(b) = item.extra.get("refresh").and_then(|v| v.as_bool()) {
        flags.push(format!("refresh={}", b));
    }
    if let Some(b) = item.extra.get("external").and_then(|v| v.as_bool()) {
        flags.push(format!("external={}", b));
    }
    if let Some(ts) = item.tabstop {
        flags.push(format!("tabstop={}", ts));
    }

    if !flags.is_empty() {
        lines.push(format!("Flags: {}", flags.join(", ")));
    }

    let mode = item.execution_mode();
    match mode {
        bashmenu_core::ExecutionMode::Streaming => {
            lines.push(format!(
                "Execution Mode: Streaming ({}% window)",
                item.window_percent()
            ));
        }
        bashmenu_core::ExecutionMode::Interactive => {
            lines.push(format!(
                "Execution Mode: Interactive ({}% window)",
                item.window_percent()
            ));
        }
        bashmenu_core::ExecutionMode::Console => {
            lines.push("Execution Mode: Console (Full-screen terminal)".to_string());
        }
    }

    if let Some(ref sub) = item.submenu {
        lines.push(format!("Submenu Items: {} items", sub.items.len()));
    }

    // Extra properties
    let known_keys = [
        "type",
        "title",
        "label",
        "icon",
        "glyph",
        "action",
        "command",
        "script",
        "file",
        "python",
        "key",
        "message",
        "prompt",
        "text",
        "template",
        "target",
        "block_id",
        "start_dir",
        "picker",
        "on_yes",
        "on_no",
        "alt_buffer",
        "no_formatting",
        "stream",
        "exec_mode",
        "window_percent",
        "show_command",
        "floating",
        "quiet",
        "interactive",
        "show_whitespace",
        "masked",
        "refresh",
        "external",
        "display_theme_colors",
        "tabstop",
        "submenu",
        "options",
    ];
    let mut extras = Vec::new();
    for (k, v) in &item.extra {
        if !known_keys.contains(&k.as_str()) {
            let val_str = match v {
                serde_json::Value::String(s) => s.clone(),
                serde_json::Value::Bool(b) => b.to_string(),
                serde_json::Value::Number(n) => n.to_string(),
                other => format!("{:?}", other),
            };
            extras.push(format!("{}={}", k, val_str));
        }
    }
    if !extras.is_empty() {
        lines.push(format!("Extra Properties: {}", extras.join(", ")));
    }

    // Live Item Preview
    lines.push(String::new());
    lines.push("Preview:".to_string());

    let (left_raw, right_raw) = split_label_brackets(&exp_title);
    let left_clean = strip_bbcode(left_raw);
    let right_clean = strip_bbcode(right_raw);

    let use_nerd = effective_cfg.settings.use_nerd_fonts.unwrap_or(true);
    let raw_icon = item
        .icon
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(bashmenu_core::DEFAULT_ITEM_ICON);
    let exp_icon = interpolate_placeholders(raw_icon, &ctx);
    let icon_str = bashmenu_core::format_icon_slot(Some(&exp_icon), use_nerd);

    let prefix = format!("  1.  {}", icon_str);
    let prefix_len = visible_text_len(&prefix);
    let left_len = visible_text_len(&left_clean);
    let right_len = visible_text_len(&right_clean);

    let preview_str = if !right_clean.is_empty() {
        let total_needed = prefix_len + left_len + right_len;
        if total_needed < avail_w {
            let spacer_len = avail_w - total_needed;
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
    };

    lines.push(preview_str);

    lines
}

/// Represents a single hierarchy level in the interactive menu editor navigation stack.
#[derive(Debug, Clone)]
pub struct EditorLevel {
    /// Submenu or level header title
    pub title: String,
    /// List of menu items defined at this hierarchy level
    pub items: Vec<MenuItem>,
    /// Index of currently selected item at this level
    pub selected_idx: usize,
}

/// Interactive state for the main menu editor screen.
pub struct MenuEditorState {
    /// File system path to the edited menu YAML file
    pub menu_path: PathBuf,
    /// Complete root menu schema
    pub root_menu: MenuSchema,
    /// Navigation hierarchy stack of menu levels
    pub stack: Vec<EditorLevel>,
    /// Set of expanded tree item index paths
    pub expanded_paths: HashSet<Vec<usize>>,
    /// Flag indicating whether unsaved modifications exist
    pub is_modified: bool,
    /// Transient status bar notification message
    pub status_message: String,
}

impl MenuEditorState {
    /// Initializes state by loading the menu file at the given path.
    pub fn new(menu_path: PathBuf) -> Self {
        let root_menu = if menu_path.exists() {
            load_menu(&menu_path).unwrap_or_default()
        } else {
            MenuSchema::default()
        };

        let initial_level = EditorLevel {
            title: root_menu.title.clone(),
            items: root_menu.items.clone(),
            selected_idx: 0,
        };

        Self {
            menu_path,
            root_menu,
            stack: vec![initial_level],
            expanded_paths: HashSet::new(),
            is_modified: false,
            status_message: "Ready".to_string(),
        }
    }

    /// Returns a reference to the active top menu level in the stack.
    pub fn current_level(&self) -> &EditorLevel {
        self.stack.last().expect("Stack must never be empty")
    }

    /// Returns a mutable reference to the active top menu level in the stack.
    pub fn current_level_mut(&mut self) -> &mut EditorLevel {
        self.stack.last_mut().expect("Stack must never be empty")
    }

    /// Returns the slice of menu items present at the current level.
    pub fn current_items(&self) -> &[MenuItem] {
        &self.current_level().items
    }

    /// Returns the selected item index at the current level.
    pub fn selected_index(&self) -> usize {
        self.current_level().selected_idx
    }

    /// Moves selection up by one item.
    pub fn move_up(&mut self) {
        let level = self.current_level_mut();
        if level.selected_idx > 0 {
            level.selected_idx -= 1;
        }
    }

    /// Moves selection down by one item.
    pub fn move_down(&mut self) {
        let level = self.current_level_mut();
        if !level.items.is_empty() && level.selected_idx + 1 < level.items.len() {
            level.selected_idx += 1;
        }
    }

    /// Moves the selected item up in sibling order by swapping with predecessor.
    pub fn swap_up(&mut self) {
        let level = self.current_level_mut();
        let idx = level.selected_idx;
        if idx > 0 && idx < level.items.len() {
            level.items.swap(idx, idx - 1);
            level.selected_idx = idx - 1;
            self.is_modified = true;
            self.status_message = "Moved item up".to_string();
        }
    }

    /// Moves the selected item down in sibling order by swapping with successor.
    pub fn swap_down(&mut self) {
        let level = self.current_level_mut();
        let idx = level.selected_idx;
        if !level.items.is_empty() && idx + 1 < level.items.len() {
            level.items.swap(idx, idx + 1);
            level.selected_idx = idx + 1;
            self.is_modified = true;
            self.status_message = "Moved item down".to_string();
        }
    }

    /// Inserts a new menu item immediately after the current selection.
    pub fn add_item(&mut self, item: MenuItem) {
        let level = self.current_level_mut();
        if level.items.is_empty() {
            level.items.push(item);
            level.selected_idx = 0;
        } else {
            let insert_at = (level.selected_idx + 1).min(level.items.len());
            level.items.insert(insert_at, item);
            level.selected_idx = insert_at;
        }
        self.is_modified = true;
        self.status_message = "Added new item".to_string();
    }

    /// Updates label, command, and icon fields of the selected item.
    pub fn edit_selected(&mut self, label: String, command: Option<String>, icon: Option<String>) {
        let level = self.current_level_mut();
        if level.items.is_empty() {
            return;
        }
        let idx = level.selected_idx;
        level.items[idx].label = label;
        level.items[idx].command = command;
        level.items[idx].icon = icon;
        self.is_modified = true;
        self.status_message = "Updated item properties".to_string();
    }

    /// Deletes the currently selected item from the current level.
    pub fn delete_selected(&mut self) -> Option<MenuItem> {
        let level = self.current_level_mut();
        if level.items.is_empty() {
            return None;
        }
        let idx = level.selected_idx;
        let removed = level.items.remove(idx);
        if level.selected_idx >= level.items.len() && !level.items.is_empty() {
            level.selected_idx = level.items.len() - 1;
        }
        self.is_modified = true;
        self.status_message = format!("Deleted '{}'", removed.label);
        Some(removed)
    }

    /// Enters into a submenu item if one is selected, pushing a new level onto the stack.
    pub fn enter_submenu(&mut self) -> bool {
        let sub_opt = {
            let level = self.current_level();
            if level.items.is_empty() {
                None
            } else {
                let item = &level.items[level.selected_idx];
                if item.r#type == MenuItemType::Submenu {
                    item.submenu.clone()
                } else {
                    None
                }
            }
        };

        if let Some(sub) = sub_opt {
            let new_level = EditorLevel {
                title: sub.title.clone(),
                items: sub.items,
                selected_idx: 0,
            };
            self.stack.push(new_level);
            self.status_message = format!("Entered submenu '{}'", sub.title);
            return true;
        }
        false
    }

    /// Pops the active submenu level, returning to the parent menu level.
    pub fn leave_submenu(&mut self) -> bool {
        if self.stack.len() <= 1 {
            return false;
        }
        let Some(child_level) = self.stack.pop() else {
            return false;
        };
        let Some(parent_level) = self.stack.last_mut() else {
            self.stack.push(child_level);
            return false;
        };
        let idx = parent_level.selected_idx;
        if idx < parent_level.items.len() {
            parent_level.items[idx].submenu = Some(Submenu {
                title: child_level.title,
                items: child_level.items,
            });
        }
        self.status_message = "Returned to parent menu".to_string();
        true
    }

    /// Persists changes to disk using `bashmenu_core::save_menu`
    pub fn save_to_disk(&mut self) -> Result<()> {
        while self.stack.len() > 1 {
            self.leave_submenu();
        }
        self.root_menu.items = self.stack[0].items.clone();
        save_menu(&self.menu_path, &self.root_menu)?;
        self.is_modified = false;
        self.status_message = "Saved menu to disk".to_string();
        Ok(())
    }
}

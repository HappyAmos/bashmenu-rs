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
    format_shortcut_inspector, render_shortcut_editor_screen, run_shortcut_editor,
    run_shortcut_editor_with_layout, KeyCaptureModal, LeaderSettingsModal, ShortcutEditModal,
    ShortcutEditorState,
};
pub use tree::{
    delete_item, duplicate_item, export_menu_schema, find_item, find_item_mut, find_node_path,
    flatten_tree, import_menu_schema, indent_item, insert_item_after, insert_item_into_submenu,
    move_down_sibling, move_up_sibling, mutate_item_type, outdent_item, slugify_export_filename,
    toggle_all_nodes, truncate_left_with_ellipsis, ExportScope, ImportPlacement, ImportWrapMode,
    VisibleNode,
};
pub use type_picker::{ItemTypePickerModal, ITEM_TYPES};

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

/// Semantic category for a single property row in the `menuedit` inspector,
/// used to pick default theme styling when the layout template does not force
/// a single token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorPropertyKind {
    /// General label or text property (e.g. `Title/Label`, `Flags`).
    Text,
    /// Icon or glyph property (e.g. `Icon/Glyph`, `Expanded Icon`).
    Accent,
    /// Action, command, script, or file target property.
    Action,
    /// Config key or prompt/message property.
    Help,
}

/// Structured key/value entry displayed inside the `menuedit` property
/// inspector's `<tr data-for="property">` band.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectorProperty {
    /// Property display key without trailing colon (e.g. `"Title/Label"`).
    pub key: String,
    /// Property display value.
    pub value: String,
    /// Semantic styling category.
    pub kind: InspectorPropertyKind,
    /// Whether this row represents a macro-expanded preview value.
    pub is_expanded: bool,
}

/// Structured data model bound into `menuedit-inspector.html` slots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectorData {
    /// Type header line (e.g. `"[CMD] COMMAND"` or `"[DIV] DIVIDER"`).
    pub type_header: String,
    /// Ordered key/value properties for `<tr data-for="property">`.
    pub properties: Vec<InspectorProperty>,
    /// Label for the live preview band (e.g. `"Preview:"`).
    pub preview_label: String,
    /// Live preview lines rendered inside `<tbody id="preview">`.
    pub preview_lines: Vec<String>,
}

/// Builds structured property inspector data for `item` ready to bind into
/// `menuedit-inspector.html`.
pub fn build_inspector_data(
    item: &MenuItem,
    cfg: Option<&BashMenuConfig>,
    avail_w: usize,
) -> InspectorData {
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

        return InspectorData {
            type_header: "[DIV] DIVIDER".to_string(),
            properties: vec![
                InspectorProperty {
                    key: "Repeating Char (Theme)".to_string(),
                    value: char_val.to_string(),
                    kind: InspectorPropertyKind::Text,
                    is_expanded: false,
                },
                InspectorProperty {
                    key: "Length Directive (Theme)".to_string(),
                    value: length_val.to_string(),
                    kind: InspectorPropertyKind::Text,
                    is_expanded: false,
                },
            ],
            preview_label: "Preview:".to_string(),
            preview_lines: vec![preview_line],
        };
    }

    let badge = get_type_badge(item);
    let type_name = match &item.r#type {
        MenuItemType::Other(s) => s.to_uppercase(),
        t => format!("{:?}", t).to_uppercase(),
    };

    let exp_title = interpolate_placeholders(&item.label, &ctx);
    let mut properties = vec![InspectorProperty {
        key: "Title/Label".to_string(),
        value: item.label.clone(),
        kind: InspectorPropertyKind::Text,
        is_expanded: false,
    }];
    if exp_title != item.label {
        properties.push(InspectorProperty {
            key: "Expanded Title".to_string(),
            value: exp_title.clone(),
            kind: InspectorPropertyKind::Text,
            is_expanded: true,
        });
    }

    let raw_icon = item
        .icon
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(bashmenu_core::DEFAULT_ITEM_ICON);

    if let Some(ref icon) = item.icon {
        properties.push(InspectorProperty {
            key: "Icon/Glyph".to_string(),
            value: icon.clone(),
            kind: InspectorPropertyKind::Accent,
            is_expanded: false,
        });
        let exp_icon = interpolate_placeholders(icon, &ctx);
        if exp_icon != *icon {
            properties.push(InspectorProperty {
                key: "Expanded Icon".to_string(),
                value: exp_icon,
                kind: InspectorPropertyKind::Accent,
                is_expanded: true,
            });
        }
    } else {
        properties.push(InspectorProperty {
            key: "Icon/Glyph".to_string(),
            value: format!("{} (Theme Default)", raw_icon),
            kind: InspectorPropertyKind::Accent,
            is_expanded: false,
        });
    }

    let action = item
        .action
        .as_ref()
        .or(item.command.as_ref())
        .or(item.script.as_ref())
        .or(item.file.as_ref());
    if let Some(act) = action {
        properties.push(InspectorProperty {
            key: "Action/Target".to_string(),
            value: act.clone(),
            kind: InspectorPropertyKind::Action,
            is_expanded: false,
        });
        let exp_act = interpolate_placeholders(act, &ctx);
        if exp_act != *act {
            properties.push(InspectorProperty {
                key: "Expanded Action".to_string(),
                value: exp_act,
                kind: InspectorPropertyKind::Action,
                is_expanded: true,
            });
        }
    }

    if let Some(val) = item.extra.get("key").and_then(|v| v.as_str()) {
        properties.push(InspectorProperty {
            key: "Config Key".to_string(),
            value: val.to_string(),
            kind: InspectorPropertyKind::Help,
            is_expanded: false,
        });
    }

    if let Some(ref prompt) = item.prompt {
        properties.push(InspectorProperty {
            key: "Message/Prompt".to_string(),
            value: prompt.clone(),
            kind: InspectorPropertyKind::Help,
            is_expanded: false,
        });
        let exp_prompt = interpolate_placeholders(prompt, &ctx);
        if exp_prompt != *prompt {
            properties.push(InspectorProperty {
                key: "Expanded Message".to_string(),
                value: exp_prompt,
                kind: InspectorPropertyKind::Help,
                is_expanded: true,
            });
        }
    } else if let Some(msg) = item.extra.get("message").and_then(|v| v.as_str()) {
        properties.push(InspectorProperty {
            key: "Message/Prompt".to_string(),
            value: msg.to_string(),
            kind: InspectorPropertyKind::Help,
            is_expanded: false,
        });
        let exp_msg = interpolate_placeholders(msg, &ctx);
        if exp_msg != msg {
            properties.push(InspectorProperty {
                key: "Expanded Message".to_string(),
                value: exp_msg,
                kind: InspectorPropertyKind::Help,
                is_expanded: true,
            });
        }
    }

    if let Some(tmpl) = item.extra.get("template").and_then(|v| v.as_str()) {
        properties.push(InspectorProperty {
            key: "Template".to_string(),
            value: tmpl.to_string(),
            kind: InspectorPropertyKind::Text,
            is_expanded: false,
        });
        let exp_tmpl = interpolate_placeholders(tmpl, &ctx);
        if exp_tmpl != tmpl {
            properties.push(InspectorProperty {
                key: "Expanded Template".to_string(),
                value: exp_tmpl,
                kind: InspectorPropertyKind::Text,
                is_expanded: true,
            });
        }
    }

    if let Some(tgt) = item.extra.get("target").and_then(|v| v.as_str()) {
        properties.push(InspectorProperty {
            key: "Target File".to_string(),
            value: tgt.to_string(),
            kind: InspectorPropertyKind::Text,
            is_expanded: false,
        });
        let exp_tgt = interpolate_placeholders(tgt, &ctx);
        if exp_tgt != tgt {
            properties.push(InspectorProperty {
                key: "Expanded Target".to_string(),
                value: exp_tgt,
                kind: InspectorPropertyKind::Text,
                is_expanded: true,
            });
        }
    }

    if let Some(bid) = item.extra.get("block_id").and_then(|v| v.as_str()) {
        properties.push(InspectorProperty {
            key: "Block ID".to_string(),
            value: bid.to_string(),
            kind: InspectorPropertyKind::Text,
            is_expanded: false,
        });
    }

    if let Some(ref sdir) = item.start_dir {
        properties.push(InspectorProperty {
            key: "Start Directory".to_string(),
            value: sdir.clone(),
            kind: InspectorPropertyKind::Text,
            is_expanded: false,
        });
        let exp_sdir = interpolate_placeholders(sdir, &ctx);
        if exp_sdir != *sdir {
            properties.push(InspectorProperty {
                key: "Expanded Directory".to_string(),
                value: exp_sdir,
                kind: InspectorPropertyKind::Text,
                is_expanded: true,
            });
        }
    }

    if let Some(pkr) = item.extra.get("picker").and_then(|v| v.as_str()) {
        properties.push(InspectorProperty {
            key: "Picker Type".to_string(),
            value: pkr.to_string(),
            kind: InspectorPropertyKind::Text,
            is_expanded: false,
        });
    }

    if let Some(oy) = item.on_yes() {
        properties.push(InspectorProperty {
            key: "On Yes Action".to_string(),
            value: oy.to_string(),
            kind: InspectorPropertyKind::Text,
            is_expanded: false,
        });
    }

    if let Some(on) = item.on_no() {
        properties.push(InspectorProperty {
            key: "On No Action".to_string(),
            value: on.to_string(),
            kind: InspectorPropertyKind::Text,
            is_expanded: false,
        });
    }

    if let Some(alt) = item.alt_buffer {
        properties.push(InspectorProperty {
            key: "Alt Buffer".to_string(),
            value: alt.to_string(),
            kind: InspectorPropertyKind::Text,
            is_expanded: false,
        });
    }

    if let Some(nf) = item.extra.get("no_formatting").and_then(|v| v.as_bool()) {
        properties.push(InspectorProperty {
            key: "No Formatting".to_string(),
            value: nf.to_string(),
            kind: InspectorPropertyKind::Text,
            is_expanded: false,
        });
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
        properties.push(InspectorProperty {
            key: "Flags".to_string(),
            value: flags.join(", "),
            kind: InspectorPropertyKind::Text,
            is_expanded: false,
        });
    }

    let mode = item.execution_mode();
    let mode_val = match mode {
        bashmenu_core::ExecutionMode::Streaming => {
            format!("Streaming ({}% window)", item.window_percent())
        }
        bashmenu_core::ExecutionMode::Interactive => {
            format!("Interactive ({}% window)", item.window_percent())
        }
        bashmenu_core::ExecutionMode::Console => "Console (Full-screen terminal)".to_string(),
        bashmenu_core::ExecutionMode::KittyConsole => {
            "bm-kitty Console (Kitty Graphics / FB0)".to_string()
        }
    };
    properties.push(InspectorProperty {
        key: "Execution Mode".to_string(),
        value: mode_val,
        kind: InspectorPropertyKind::Text,
        is_expanded: false,
    });

    if let Some(ref sub) = item.submenu {
        properties.push(InspectorProperty {
            key: "Submenu Items".to_string(),
            value: format!("{} items", sub.items.len()),
            kind: InspectorPropertyKind::Text,
            is_expanded: false,
        });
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
        properties.push(InspectorProperty {
            key: "Extra Properties".to_string(),
            value: extras.join(", "),
            kind: InspectorPropertyKind::Text,
            is_expanded: false,
        });
    }

    let (left_raw, right_raw) = split_label_brackets(&exp_title);
    let left_clean = strip_bbcode(left_raw);
    let right_clean = strip_bbcode(right_raw);

    let use_nerd = effective_cfg.settings.use_nerd_fonts.unwrap_or(true);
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

    InspectorData {
        type_header: format!("{} {}", badge, type_name),
        properties,
        preview_label: "Preview:".to_string(),
        preview_lines: vec![preview_str],
    }
}

/// Formats the property inspector panel content for a given menu item
pub fn format_inspector_text(
    item: &MenuItem,
    cfg: Option<&BashMenuConfig>,
    avail_w: usize,
) -> Vec<String> {
    let data = build_inspector_data(item, cfg, avail_w);
    let mut lines = vec![data.type_header];
    if item.is_divider() {
        lines.push(String::new());
    }
    for prop in data.properties {
        lines.push(format!("{}: {}", prop.key, prop.value));
    }
    if !data.preview_lines.is_empty() {
        lines.push(String::new());
        lines.push(data.preview_label);
        lines.extend(data.preview_lines);
    }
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

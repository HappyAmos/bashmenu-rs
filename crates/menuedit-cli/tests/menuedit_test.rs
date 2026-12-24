//! Integration tests for MenuEdit state machine, item reordering, and submenu navigation.

use bashmenu_core::{load_menu, MenuItem, MenuItemType, Submenu};
use menuedit_cli::MenuEditorState;
use std::fs;
use std::path::PathBuf;

fn get_fixture_path(filename: &str) -> PathBuf {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let defaults_path = manifest_dir.join("../../defaults").join(filename);
    if defaults_path.exists() {
        defaults_path
    } else {
        let path = manifest_dir.join("../..").join(filename);
        if path.exists() {
            path
        } else {
            PathBuf::from(filename)
        }
    }
}

#[test]
fn test_menuedit_navigation_and_reorder() {
    let fixture_path = get_fixture_path("bashmenu.mnu");
    let mut state = MenuEditorState::new(fixture_path);

    assert_eq!(state.selected_index(), 0);
    let original_first = state.current_items()[0].label.clone();
    let original_second = state.current_items()[1].label.clone();

    // Move down
    state.move_down();
    assert_eq!(state.selected_index(), 1);

    // Swap up (move item 1 to item 0)
    state.swap_up();
    assert_eq!(state.selected_index(), 0);
    assert_eq!(state.current_items()[0].label, original_second);
    assert_eq!(state.current_items()[1].label, original_first);
    assert!(state.is_modified);

    // Swap down (move item 0 back to item 1)
    state.swap_down();
    assert_eq!(state.selected_index(), 1);
    assert_eq!(state.current_items()[0].label, original_first);
    assert_eq!(state.current_items()[1].label, original_second);
}

#[test]
fn test_menuedit_add_edit_delete() {
    let fixture_path = get_fixture_path("bashmenu.mnu");
    let mut state = MenuEditorState::new(fixture_path);

    let initial_count = state.current_items().len();

    // Add new command item
    let new_item = MenuItem {
        label: "Custom Added Item".to_string(),
        r#type: MenuItemType::Command,
        command: Some("echo custom".to_string()),
        ..Default::default()
    };
    state.add_item(new_item);
    assert_eq!(state.current_items().len(), initial_count + 1);
    assert_eq!(
        state.current_items()[state.selected_index()].label,
        "Custom Added Item"
    );

    // Edit current item
    state.edit_selected(
        "Custom Renamed Item".to_string(),
        Some("echo edited".to_string()),
        Some("⭐".to_string()),
    );
    assert_eq!(
        state.current_items()[state.selected_index()].label,
        "Custom Renamed Item"
    );
    assert_eq!(
        state.current_items()[state.selected_index()]
            .command
            .as_deref(),
        Some("echo edited")
    );

    // Delete current item
    let deleted = state.delete_selected().unwrap();
    assert_eq!(deleted.label, "Custom Renamed Item");
    assert_eq!(state.current_items().len(), initial_count);
}

#[test]
fn test_menuedit_submenu_dive_and_save_roundtrip() {
    let tmp_dir = std::env::temp_dir().join(format!("menuedit_test_{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp_dir);
    let tmp_file = tmp_dir.join("test.mnu");

    let fixture_path = get_fixture_path("bashmenu.mnu");
    fs::copy(&fixture_path, &tmp_file).unwrap();

    let mut state = MenuEditorState::new(tmp_file.clone());

    // Add a submenu item
    let sub_item = MenuItem {
        label: "Test Submenu".to_string(),
        r#type: MenuItemType::Submenu,
        submenu: Some(Submenu {
            title: "Sub Title".to_string(),
            items: vec![MenuItem {
                label: "Sub Item 1".to_string(),
                r#type: MenuItemType::Command,
                command: Some("echo sub".to_string()),
                ..Default::default()
            }],
        }),
        ..Default::default()
    };
    state.add_item(sub_item);

    // Enter submenu
    let entered = state.enter_submenu();
    assert!(entered);
    assert_eq!(state.stack.len(), 2);
    assert_eq!(state.current_level().title, "Sub Title");
    assert_eq!(state.current_items().len(), 1);

    // Save to disk (which automatically unwinds stack and saves root)
    state.save_to_disk().unwrap();
    assert!(!state.is_modified);

    // Reload from disk and verify
    let reloaded = load_menu(&tmp_file).unwrap();
    let found = reloaded.items.iter().find(|i| i.label == "Test Submenu");
    assert!(found.is_some());
    let sub = found.unwrap().submenu.as_ref().unwrap();
    assert_eq!(sub.title, "Sub Title");
    assert_eq!(sub.items[0].label, "Sub Item 1");

    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_menuedit_inspector_properties_parity() {
    use menuedit_cli::format_inspector_text;
    use std::collections::HashMap;

    let mut extra = HashMap::new();
    extra.insert("no_formatting".to_string(), serde_json::Value::Bool(true));
    extra.insert("show_whitespace".to_string(), serde_json::Value::Bool(true));
    extra.insert("external".to_string(), serde_json::Value::Bool(true));
    extra.insert(
        "picker".to_string(),
        serde_json::Value::String("file_picker".to_string()),
    );
    extra.insert(
        "on_yes".to_string(),
        serde_json::Value::String("echo yes".to_string()),
    );
    extra.insert(
        "on_no".to_string(),
        serde_json::Value::String("echo no".to_string()),
    );
    extra.insert(
        "custom_prop".to_string(),
        serde_json::Value::String("custom_val".to_string()),
    );

    let test_item = MenuItem {
        label: "Full Property Test".to_string(),
        r#type: MenuItemType::Command,
        command: Some("echo test".to_string()),
        action: Some("echo test".to_string()),
        alt_buffer: Some(true),
        start_dir: Some("/tmp/testdir".to_string()),
        extra,
        ..Default::default()
    };

    let lines = format_inspector_text(&test_item, None, 80);
    let joined = lines.join("\n");

    assert!(joined.contains("Alt Buffer: true"));
    assert!(joined.contains("No Formatting: true"));
    assert!(joined.contains("Start Directory: /tmp/testdir"));
    assert!(joined.contains("Picker Type: file_picker"));
    assert!(joined.contains("On Yes Action: echo yes"));
    assert!(joined.contains("On No Action: echo no"));
    assert!(joined.contains("show_whitespace=true"));
    assert!(joined.contains("external=true"));
    assert!(joined.contains("Extra Properties: custom_prop=custom_val"));
}

#[test]
fn test_menuedit_tree_flattening_and_nesting() {
    use bashmenu_core::MenuSchema;
    use menuedit_cli::{flatten_tree, toggle_all_nodes};
    use std::collections::HashSet;

    let menu = MenuSchema {
        version: "0.0.1".to_string(),
        title: "Test".to_string(),
        icon: None,
        items: vec![
            MenuItem::divider(),
            MenuItem {
                label: "Sub 1".to_string(),
                r#type: MenuItemType::Submenu,
                submenu: Some(Submenu {
                    title: "Sub 1".to_string(),
                    items: vec![MenuItem {
                        label: "Child 1".to_string(),
                        r#type: MenuItemType::Command,
                        ..Default::default()
                    }],
                }),
                ..Default::default()
            },
        ],
        extra: Default::default(),
    };

    let mut expanded = HashSet::new();

    // With nothing expanded, visible nodes = 2 (Divider and Sub 1)
    let vis = flatten_tree(&menu, &expanded);
    assert_eq!(vis.len(), 2);
    assert!(!vis[1].is_expanded);

    // Expand Sub 1
    expanded.insert(vec![1]);
    let vis = flatten_tree(&menu, &expanded);
    assert_eq!(vis.len(), 3);
    assert_eq!(vis[2].depth, 1);
    assert_eq!(vis[2].item.label, "Child 1");

    // Toggle all
    toggle_all_nodes(&menu, &mut expanded);
    assert!(expanded.is_empty()); // Was fully expanded, now collapsed
    let vis = flatten_tree(&menu, &expanded);
    assert_eq!(vis.len(), 2);
}

#[test]
fn test_menuedit_indent_and_outdent() {
    use bashmenu_core::MenuSchema;
    use menuedit_cli::{indent_item, outdent_item};
    use std::collections::HashSet;

    let mut menu = MenuSchema {
        version: "0.0.1".to_string(),
        title: "Test".to_string(),
        icon: None,
        items: vec![
            MenuItem {
                label: "Submenu A".to_string(),
                r#type: MenuItemType::Submenu,
                submenu: Some(Submenu {
                    title: "Submenu A".to_string(),
                    items: vec![],
                }),
                ..Default::default()
            },
            MenuItem {
                label: "Command B".to_string(),
                r#type: MenuItemType::Command,
                command: Some("echo B".to_string()),
                ..Default::default()
            },
        ],
        extra: Default::default(),
    };

    let mut expanded = HashSet::new();

    // Indent item at index 1 ("Command B") into sibling "Submenu A"
    let new_path = indent_item(&mut menu, &[1], &mut expanded).unwrap();
    assert_eq!(new_path, vec![0, 0]);
    assert_eq!(menu.items.len(), 1);
    assert_eq!(menu.items[0].submenu.as_ref().unwrap().items.len(), 1);
    assert_eq!(
        menu.items[0].submenu.as_ref().unwrap().items[0].label,
        "Command B"
    );

    // Outdent item back to root level
    let new_path = outdent_item(&mut menu, &[0, 0]).unwrap();
    assert_eq!(new_path, vec![1]);
    assert_eq!(menu.items.len(), 2);
    assert_eq!(menu.items[1].label, "Command B");
    assert_eq!(menu.items[0].submenu.as_ref().unwrap().items.len(), 0);
}

#[test]
fn test_menuedit_mutate_item_type() {
    use menuedit_cli::mutate_item_type;

    let mut item = MenuItem {
        label: "My Action".to_string(),
        r#type: MenuItemType::Command,
        command: Some("echo 123".to_string()),
        ..Default::default()
    };

    // Mutate to editor: command becomes file
    mutate_item_type(&mut item, "editor");
    assert_eq!(item.r#type, MenuItemType::Editor);
    assert_eq!(item.file.as_deref(), Some("echo 123"));

    // Mutate to script: file becomes script
    mutate_item_type(&mut item, "script");
    assert_eq!(item.r#type, MenuItemType::Script);
    assert_eq!(item.script.as_deref(), Some("echo 123"));

    // Mutate to submenu: submenu container initialized
    mutate_item_type(&mut item, "submenu");
    assert_eq!(item.r#type, MenuItemType::Submenu);
    assert!(item.submenu.is_some());

    // Mutate to divider
    mutate_item_type(&mut item, "{divider}");
    assert_eq!(item.r#type, MenuItemType::Divider);
    assert_eq!(item.label, "{divider}");
    assert!(item.submenu.is_none());
}

#[test]
fn test_menuedit_inspector_placeholders_and_preview() {
    use bashmenu_core::BashMenuConfig;
    use menuedit_cli::format_inspector_text;

    let cfg = BashMenuConfig::default();
    let item = MenuItem {
        label: "Notes [{notebooks_dir}/notes.yml]".to_string(),
        r#type: MenuItemType::Notebook,
        file: Some("{notebooks_dir}/notes.yml".to_string()),
        icon: Some("{nf:N:f02d:📓}".to_string()),
        ..Default::default()
    };

    let lines = format_inspector_text(&item, Some(&cfg), 60);
    let joined = lines.join("\n");

    assert!(joined.contains("Title/Label: Notes [{notebooks_dir}/notes.yml]"));
    assert!(joined.contains("Expanded Title: Notes ["));
    assert!(joined.contains("Action/Target: {notebooks_dir}/notes.yml"));
    assert!(joined.contains("Expanded Action:"));
    assert!(joined.contains("Preview:"));
    assert!(joined.contains("1."));

    // Test divider preview
    let div = MenuItem::divider();
    let div_lines = format_inspector_text(&div, Some(&cfg), 40);
    let div_joined = div_lines.join("\n");
    assert!(div_joined.contains("[DIV] DIVIDER"));
    assert!(div_joined.contains('─'));
}

#[test]
fn test_item_edit_modal_standard_item_parity() {
    use bashmenu_tui::ResolvedThemeStyles;
    use crossterm::event::{KeyCode, KeyModifiers};
    use menuedit_cli::{FocusControl, ItemEditModal};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;

    let item = MenuItem {
        label: "Execute Script".to_string(),
        r#type: MenuItemType::Script,
        script: Some("test.sh".to_string()),
        icon: Some("{nf:*:f013:⚙️}".to_string()),
        prompt: Some("Open editor".to_string()),
        ..Default::default()
    };

    let mut modal = ItemEditModal::new(&item);
    assert_eq!(modal.current_type, "script");
    assert!(!modal.is_divider());
    assert_eq!(modal.title_input.as_string(), "Execute Script");
    assert_eq!(modal.action_input.as_string(), "test.sh");
    assert_eq!(modal.get_action_label_text(), "Script Path (script):");

    // Test text editing on Title input
    modal.active_control_idx = modal
        .focus_controls()
        .iter()
        .position(|&c| c == FocusControl::TitleInput)
        .unwrap();
    modal.handle_key(KeyCode::End, KeyModifiers::NONE);
    modal.handle_key(KeyCode::Char('!'), KeyModifiers::NONE);
    assert_eq!(modal.title_input.as_string(), "Execute Script!");

    // Test toggling execution mode
    modal.active_control_idx = modal
        .focus_controls()
        .iter()
        .position(|&c| c == FocusControl::ExecModeSelector)
        .unwrap();
    // Initially mode = 2 (Standard)
    assert_eq!(modal.exec_mode, 2);
    modal.handle_key(KeyCode::Char('1'), KeyModifiers::NONE);
    assert_eq!(modal.exec_mode, 0); // Streaming
    modal.handle_key(KeyCode::Right, KeyModifiers::NONE);
    assert_eq!(modal.exec_mode, 1); // Interactive

    // Test saving
    let updated = modal.build_updated_item();
    assert_eq!(updated.label, "Execute Script!");
    assert_eq!(updated.script.as_deref(), Some("test.sh"));
    assert_eq!(
        updated.extra.get("stream").and_then(|v| v.as_bool()),
        Some(false)
    );
    assert_eq!(updated.interactive, Some(true));

    // Test rendering
    let area = Rect::new(0, 0, 100, 35);
    let mut buf = Buffer::empty(area);
    let styles = ResolvedThemeStyles::default();
    let inner = modal.render(area, &styles, &mut buf);
    assert!(inner.width > 0);
    assert!(inner.height > 0);
}

#[test]
fn test_item_edit_modal_divider_parity() {
    use bashmenu_tui::ResolvedThemeStyles;
    use menuedit_cli::{FocusControl, ItemEditModal};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;

    let div = MenuItem::divider();
    let mut modal = ItemEditModal::new(&div);
    assert!(modal.is_divider());
    assert_eq!(modal.current_type, "{divider}");
    assert_eq!(modal.char_input.as_string(), "{ascii:196}");
    assert_eq!(modal.length_input.as_string(), "{window_width}");

    // Edit repeating character
    modal.active_control_idx = modal
        .focus_controls()
        .iter()
        .position(|&c| c == FocusControl::CharInput)
        .unwrap();
    modal.char_input.set_text("{ascii:205}");

    let updated = modal.build_updated_item();
    assert!(updated.is_divider());
    assert_eq!(
        updated.extra.get("char").and_then(|v| v.as_str()),
        Some("{ascii:205}")
    );

    // Test rendering
    let area = Rect::new(0, 0, 90, 30);
    let mut buf = Buffer::empty(area);
    let styles = ResolvedThemeStyles::default();
    let inner = modal.render(area, &styles, &mut buf);
    assert!(inner.width > 0);
}

#[test]
fn test_item_edit_modal_keyboard_shortcuts_and_mouse() {
    use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use menuedit_cli::{BrowseTarget, ItemEditModal, ItemEditResult};
    use ratatui::layout::Rect;

    let item = MenuItem {
        label: "Test Item".to_string(),
        r#type: MenuItemType::Command,
        command: Some("echo test".to_string()),
        ..Default::default()
    };

    let mut modal = ItemEditModal::new(&item);

    // Test Ctrl+S save
    let res = modal.handle_key(KeyCode::Char('s'), KeyModifiers::CONTROL);
    assert!(matches!(res, ItemEditResult::Save(_)));

    // Test Ctrl+T change type
    let res = modal.handle_key(KeyCode::Char('t'), KeyModifiers::CONTROL);
    assert_eq!(res, ItemEditResult::ChangeType);

    // Test F1 help
    let res = modal.handle_key(KeyCode::F(1), KeyModifiers::NONE);
    assert_eq!(res, ItemEditResult::ShowHelp);

    // Test F3 ASCII
    let res = modal.handle_key(KeyCode::F(3), KeyModifiers::NONE);
    assert_eq!(res, ItemEditResult::ShowAscii);

    // Test F4 Glyphs
    let res = modal.handle_key(KeyCode::F(4), KeyModifiers::NONE);
    assert_eq!(res, ItemEditResult::ShowGlyphs);

    // Test F5 Placeholders
    let res = modal.handle_key(KeyCode::F(5), KeyModifiers::NONE);
    assert_eq!(res, ItemEditResult::ShowPlaceholders);

    // Test Esc Cancel
    let res = modal.handle_key(KeyCode::Esc, KeyModifiers::NONE);
    assert_eq!(res, ItemEditResult::Cancel);

    // Test Browse result
    modal.set_browse_result(BrowseTarget::Action, "/path/to/my_script.sh");
    assert_eq!(modal.action_input.as_string(), "/path/to/my_script.sh");

    // Test Mouse click on [X] (top right corner)
    let area = Rect::new(0, 0, 100, 35);
    let inner = bashmenu_tui::compute_modal_inner(area, 86, 32);
    let close_x = inner.x + inner.width - 2;
    let close_y = inner.y.saturating_sub(1);

    let mouse_ev = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: close_x,
        row: close_y,
        modifiers: KeyModifiers::NONE,
    };
    let res = modal.handle_mouse(mouse_ev, area);
    assert_eq!(res, ItemEditResult::Cancel);
}

#[test]
fn test_item_edit_modal_radio_multiline_editor() {
    use bashmenu_tui::ResolvedThemeStyles;
    use crossterm::event::{KeyCode, KeyModifiers};
    use menuedit_cli::{FocusControl, ItemEditModal, MultiLineInput};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use std::collections::HashMap;

    // 1. Direct MultiLineInput testing
    let mut input = MultiLineInput::new("Option A = 1\nOption B = 2");
    assert_eq!(input.line_count(), 2);
    assert_eq!(input.cursor_row, 0);
    assert_eq!(input.cursor_col, 0);

    // Move cursor to end of line 0, then press Enter to start a new line between line 0 and line 1
    input.cursor_col = input.lines[0].len();
    input.handle_key(KeyCode::Enter);
    assert_eq!(input.line_count(), 3);
    assert_eq!(input.cursor_row, 1);
    assert_eq!(input.cursor_col, 0);

    // Type into new line
    for c in "New Option = 3".chars() {
        input.handle_key(KeyCode::Char(c));
    }
    assert_eq!(input.lines[1].iter().collect::<String>(), "New Option = 3");
    assert_eq!(input.lines[0].iter().collect::<String>(), "Option A = 1");
    assert_eq!(input.lines[2].iter().collect::<String>(), "Option B = 2");

    // Move down and up
    assert!(input.move_down());
    assert_eq!(input.cursor_row, 2);
    assert!(!input.move_down()); // At bottom, returns false
    assert!(input.move_up());
    assert_eq!(input.cursor_row, 1);
    assert!(input.move_up());
    assert_eq!(input.cursor_row, 0);
    assert!(!input.move_up()); // At top, returns false

    // Backspace merging
    let mut merge_input = MultiLineInput::new("First\nSecond");
    assert_eq!(merge_input.line_count(), 2);
    merge_input.cursor_row = 1;
    merge_input.cursor_col = 0;
    merge_input.handle_key(KeyCode::Backspace);
    assert_eq!(merge_input.line_count(), 1);
    assert_eq!(merge_input.as_string(), "FirstSecond");
    assert_eq!(merge_input.cursor_col, 5);

    // Delete merging
    let mut del_input = MultiLineInput::new("Alpha\nBeta");
    del_input.cursor_row = 0;
    del_input.cursor_col = 5;
    del_input.handle_key(KeyCode::Delete);
    assert_eq!(del_input.line_count(), 1);
    assert_eq!(del_input.as_string(), "AlphaBeta");

    // 2. ItemEditModal with Radio Item
    let mut extra = HashMap::new();
    let mut opt1 = serde_json::Map::new();
    opt1.insert(
        "label".to_string(),
        serde_json::Value::String("Theme 1".to_string()),
    );
    opt1.insert(
        "value".to_string(),
        serde_json::Value::String("alaska-train".to_string()),
    );
    let mut opt2 = serde_json::Map::new();
    opt2.insert(
        "label".to_string(),
        serde_json::Value::String("Theme 2".to_string()),
    );
    opt2.insert(
        "value".to_string(),
        serde_json::Value::String("alaska-mountain".to_string()),
    );
    extra.insert(
        "options".to_string(),
        serde_json::Value::Array(vec![
            serde_json::Value::Object(opt1),
            serde_json::Value::Object(opt2),
        ]),
    );

    let item = MenuItem {
        label: "Select Theme".to_string(),
        r#type: MenuItemType::Radio,
        action: Some("app.theme".to_string()),
        extra,
        ..Default::default()
    };

    let mut modal = ItemEditModal::new(&item);
    assert!(modal.is_radio());
    assert_eq!(modal.radio_options_input.line_count(), 2);
    assert_eq!(
        modal.radio_options_input.as_string(),
        "Theme 1 = alaska-train\nTheme 2 = alaska-mountain"
    );

    // Focus on RadioOptionsInput
    modal.active_control_idx = modal
        .focus_controls()
        .iter()
        .position(|&c| c == FocusControl::RadioOptionsInput)
        .unwrap();

    // Down moves to next line within multiline editor
    modal.handle_key(KeyCode::Down, KeyModifiers::NONE);
    assert_eq!(modal.radio_options_input.cursor_row, 1);
    assert_eq!(modal.current_control(), FocusControl::RadioOptionsInput);

    // End to move to end of line 1
    modal.handle_key(KeyCode::End, KeyModifiers::NONE);

    // Enter adds a new line
    modal.handle_key(KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(modal.radio_options_input.line_count(), 3);
    assert_eq!(modal.radio_options_input.cursor_row, 2);

    // Type a 3rd option
    for c in "Theme 3: matrix".chars() {
        modal.handle_key(KeyCode::Char(c), KeyModifiers::NONE);
    }
    assert_eq!(
        modal.radio_options_input.lines[2]
            .iter()
            .collect::<String>(),
        "Theme 3: matrix"
    );

    // Save and verify options are parsed into sequence
    let updated = modal.build_updated_item();
    let saved_opts = updated
        .extra
        .get("options")
        .and_then(|v| v.as_array())
        .expect("options sequence expected");
    assert_eq!(saved_opts.len(), 3);

    let opt3 = saved_opts[2].as_object().unwrap();
    assert_eq!(opt3.get("label").and_then(|v| v.as_str()), Some("Theme 3"));
    assert_eq!(opt3.get("value").and_then(|v| v.as_str()), Some("matrix"));

    // Render modal to verify buffer draws 5-row multiline box
    let area = Rect::new(0, 0, 100, 35);
    let mut buf = Buffer::empty(area);
    let styles = ResolvedThemeStyles::default();
    let inner = modal.render(area, &styles, &mut buf);
    assert!(inner.width > 0);
    assert!(inner.height > 0);
}

#[test]
fn test_menuedit_footer_spread_and_position() {
    let items_r1 = [
        "[F1] Help",
        "[F2] Toggle All",
        "[F3] ASCII",
        "[F4] Glyphs",
        "[F5] Placeholders",
        "[a] Add",
        "[e/ENTER] Edit",
        "[t] Type",
    ];
    let items_r2 = [
        "[SPACE] Toggle",
        "[DEL] Delete",
        "[m] Move Dn",
        "[M] Move Up",
        "[>] Indent",
        "[<] Outdent",
        "[s] Save",
        "[ESC/q] Exit",
    ];

    let avail_w = 120;
    let (line_r1, ranges_r1) = bashmenu_tui::spread_gutter_line_layout(&items_r1, avail_w);
    let (line_r2, ranges_r2) = bashmenu_tui::spread_gutter_line_layout(&items_r2, avail_w);

    assert_eq!(bashmenu_tui::gutter_text_width(&line_r1), avail_w);
    assert_eq!(bashmenu_tui::gutter_text_width(&line_r2), avail_w);

    assert_eq!(ranges_r1.len(), 8);
    assert_eq!(ranges_r2.len(), 8);

    assert_eq!(ranges_r1[0].0, 0);
    assert_eq!(ranges_r1[7].1, avail_w);
    assert_eq!(ranges_r2[0].0, 0);
    assert_eq!(ranges_r2[7].1, avail_w);

    // Verify row placement relative to screen height
    let screen_height: u16 = 30;
    let footer_y1 = screen_height - 3;
    let footer_y2 = screen_height - 2;
    let bot_border_y = screen_height - 1;

    assert!(footer_y1 < footer_y2);
    assert!(footer_y2 < bot_border_y);
}

#[test]
fn test_menuedit_find_node_path_and_ancestor_expansion() {
    use bashmenu_core::load_menu;
    use menuedit_cli::{find_node_path, flatten_tree};
    use std::collections::HashSet;

    let fixture_path = get_fixture_path("bashmenu.mnu");
    let menu = load_menu(&fixture_path).expect("bashmenu.mnu fixture must load");

    // 1. Resolve by direct path
    let path = find_node_path(&menu, Some("0"), None, None).expect("Path 0 should resolve");
    assert_eq!(path, vec![0]);

    // 2. Resolve by title
    let path_title = find_node_path(&menu, None, Some("Options & Settings"), None)
        .expect("Options & Settings should resolve");
    assert!(!path_title.is_empty());

    // 3. Resolve nested item by title chain
    let nested_path = find_node_path(
        &menu,
        None,
        Some("Configure Status Gutter"),
        Some("Options & Settings > Configure Status Gutter"),
    )
    .expect("Title chain should resolve nested item");
    assert!(nested_path.len() >= 2);

    // 4. Verify ancestor expansion makes the target node visible in flatten_tree
    let mut expanded = HashSet::new();
    for len in 1..nested_path.len() {
        expanded.insert(nested_path[..len].to_vec());
    }
    let visible = flatten_tree(&menu, &expanded);
    let target_node = visible.iter().find(|n| n.path == nested_path);
    assert!(
        target_node.is_some(),
        "Nested target node must be visible after ancestor expansion"
    );
}

#[test]
fn test_menuedit_execution_mode_selector_and_window_percent() {
    use bashmenu_core::{ExecutionMode, MenuItem, MenuItemType};
    use crossterm::event::KeyCode;
    use menuedit_cli::{FocusControl, ItemEditModal, ItemEditResult};

    let item = MenuItem {
        label: "Check Disk Usage [df -h]".to_string(),
        r#type: MenuItemType::Command,
        command: Some("df -h".to_string()),
        ..Default::default()
    };

    let mut modal = ItemEditModal::new(&item);

    // Initial default is Console (2)
    assert_eq!(modal.exec_mode, 2);

    // Move to ExecModeSelector and cycle mode
    let ctrls = modal.focus_controls();
    let exec_idx = ctrls
        .iter()
        .position(|c| *c == FocusControl::ExecModeSelector)
        .expect("ExecModeSelector must be in controls");
    modal.active_control_idx = exec_idx;

    // Press '1' -> Streaming Mode (0)
    assert_eq!(
        modal.handle_key(KeyCode::Char('1'), crossterm::event::KeyModifiers::NONE),
        ItemEditResult::Continue
    );
    assert_eq!(modal.exec_mode, 0);

    // Window percent control should now be available
    let ctrls_stream = modal.focus_controls();
    assert!(ctrls_stream.contains(&FocusControl::WindowPercentInput));

    // Edit window percent
    let win_pct_idx = ctrls_stream
        .iter()
        .position(|c| *c == FocusControl::WindowPercentInput)
        .unwrap();
    modal.active_control_idx = win_pct_idx;
    modal.window_percent_input = menuedit_cli::TextInput::new("75");

    // Save item and verify
    let updated = modal.build_updated_item();
    assert_eq!(updated.execution_mode(), ExecutionMode::Streaming);
    assert_eq!(updated.window_percent(), 75);
    assert_eq!(updated.interactive, Some(false));
    assert_eq!(
        updated.extra.get("stream").and_then(|v| v.as_bool()),
        Some(true)
    );
}

#[test]
fn test_menuedit_show_command_checkbox_visibility_and_persistence() {
    use bashmenu_core::{ExecutionMode, MenuItem, MenuItemType};
    use crossterm::event::{KeyCode, KeyModifiers};
    use menuedit_cli::{FocusControl, ItemEditModal};

    let item = MenuItem {
        label: "Create Issue".to_string(),
        r#type: MenuItemType::Command,
        command: Some("gh issue create".to_string()),
        ..Default::default()
    };

    let mut modal = ItemEditModal::new(&item);

    // Console mode (2): ShowCommandChk must be hidden
    assert_eq!(modal.exec_mode, 2);
    assert!(!modal
        .focus_controls()
        .contains(&FocusControl::ShowCommandChk));

    // Switch to Interactive mode (1): ShowCommandChk must appear and default to unchecked
    modal.exec_mode = 1;
    let ctrls_interactive = modal.focus_controls();
    assert!(ctrls_interactive.contains(&FocusControl::ShowCommandChk));
    assert!(!modal.show_command);

    // Focus ShowCommandChk and toggle with Space
    let chk_idx = ctrls_interactive
        .iter()
        .position(|c| *c == FocusControl::ShowCommandChk)
        .unwrap();
    modal.active_control_idx = chk_idx;
    modal.handle_key(KeyCode::Char(' '), KeyModifiers::NONE);
    assert!(modal.show_command);

    let saved_interactive = modal.build_updated_item();
    assert_eq!(
        saved_interactive.execution_mode(),
        ExecutionMode::Interactive
    );
    assert!(saved_interactive.show_command());

    // Reloading the saved item preserves show_command = true
    let mut reloaded = ItemEditModal::new(&saved_interactive);
    assert_eq!(reloaded.exec_mode, 1);
    assert!(reloaded.show_command);

    // Streaming mode (0): ShowCommandChk is also visible and persisted
    reloaded.exec_mode = 0;
    assert!(reloaded
        .focus_controls()
        .contains(&FocusControl::ShowCommandChk));
    let saved_streaming = reloaded.build_updated_item();
    assert_eq!(saved_streaming.execution_mode(), ExecutionMode::Streaming);
    assert!(saved_streaming.show_command());

    // Console mode (2): ShowCommandChk is hidden and show_command is cleared
    reloaded.exec_mode = 2;
    assert!(!reloaded
        .focus_controls()
        .contains(&FocusControl::ShowCommandChk));
    let saved_console = reloaded.build_updated_item();
    assert_eq!(saved_console.execution_mode(), ExecutionMode::Console);
    assert!(!saved_console.show_command());
}

#[test]
fn test_menuedit_inputs_selection_and_clipboard() {
    bashmenu_tui::clipboard::set_test_mode(true);
    use crossterm::event::{KeyCode, KeyModifiers};
    use menuedit_cli::{FocusControl, ItemEditModal, MultiLineInput, TextInput};

    // 1. TextInput direct tests
    let mut ti = TextInput::new("Hello World");
    assert_eq!(ti.cursor, 11);
    assert_eq!(ti.selection_range(), None);

    // Shift+Left 5 times selects "World"
    for _ in 0..5 {
        ti.handle_key_with_modifiers(KeyCode::Left, KeyModifiers::SHIFT);
    }
    assert_eq!(ti.cursor, 6);
    assert_eq!(ti.selection_range(), Some((6, 11)));

    // Ctrl+C copies "World"
    ti.handle_key_with_modifiers(KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert_eq!(
        bashmenu_tui::clipboard::get_clipboard_text().as_deref(),
        Some("World")
    );

    // Ctrl+A selects all
    ti.handle_key_with_modifiers(KeyCode::Char('a'), KeyModifiers::CONTROL);
    assert_eq!(ti.selection_range(), Some((0, 11)));

    // Ctrl+X cuts all
    ti.handle_key_with_modifiers(KeyCode::Char('x'), KeyModifiers::CONTROL);
    assert_eq!(ti.as_string(), "");
    assert_eq!(
        bashmenu_tui::clipboard::get_clipboard_text().as_deref(),
        Some("Hello World")
    );

    // Ctrl+V pastes
    ti.handle_key_with_modifiers(KeyCode::Char('v'), KeyModifiers::CONTROL);
    assert_eq!(ti.as_string(), "Hello World");

    // 2. MultiLineInput tests
    let mut ml = MultiLineInput::new("First Line\nSecond Line\nThird Line");
    ml.cursor_row = 0;
    ml.cursor_col = 0;

    // Shift+Down selects line 0 and first char of line 1
    ml.handle_key_with_modifiers(KeyCode::Down, KeyModifiers::SHIFT);
    assert_eq!(ml.cursor_row, 1);
    assert_eq!(ml.selection_range(), Some(((0, 0), (1, 0))));

    // Ctrl+C copies selection
    ml.handle_key_with_modifiers(KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert_eq!(
        bashmenu_tui::clipboard::get_clipboard_text().as_deref(),
        Some("First Line\n")
    );

    // Ctrl+A selects all
    ml.handle_key_with_modifiers(KeyCode::Char('a'), KeyModifiers::CONTROL);
    assert_eq!(ml.selection_range(), Some(((0, 0), (2, 10))));

    // Ctrl+X cuts all
    ml.handle_key_with_modifiers(KeyCode::Char('x'), KeyModifiers::CONTROL);
    assert_eq!(ml.as_string(), "");

    // Ctrl+V pastes multiline
    ml.handle_key_with_modifiers(KeyCode::Char('v'), KeyModifiers::CONTROL);
    assert_eq!(ml.as_string(), "First Line\nSecond Line\nThird Line");

    // 3. ItemEditModal routing to focused control
    let item = MenuItem {
        label: "Title A".to_string(),
        r#type: MenuItemType::Command,
        command: Some("echo 1".to_string()),
        ..Default::default()
    };
    let mut modal = ItemEditModal::new(&item);

    // Focus on TitleInput
    modal.active_control_idx = modal
        .focus_controls()
        .iter()
        .position(|c| *c == FocusControl::TitleInput)
        .unwrap();

    // Ctrl+A in TitleInput selects all in TitleInput (rather than opening ASCII table)
    modal.handle_key(KeyCode::Char('a'), KeyModifiers::CONTROL);
    assert_eq!(modal.title_input.selection_range(), Some((0, 7)));

    // Ctrl+C copies title
    modal.handle_key(KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert_eq!(
        bashmenu_tui::clipboard::get_clipboard_text().as_deref(),
        Some("Title A")
    );
}

#[test]
fn test_menuedit_confirm_item_properties() {
    use menuedit_cli::{BrowseTarget, FocusControl, ItemEditModal, ItemEditResult};

    let item = MenuItem {
        label: "Confirm Reboot".to_string(),
        r#type: MenuItemType::Confirm,
        prompt: Some("Do you really want to reboot now?".to_string()),
        on_yes: Some("reboot".into()),
        on_no: Some("echo 'Reboot cancelled'".into()),
        ..Default::default()
    };

    let mut modal = ItemEditModal::new(&item);

    assert_eq!(modal.current_type, "confirm");
    assert!(modal.is_confirm());
    assert_eq!(modal.on_yes_input.as_string(), "reboot");
    assert_eq!(modal.on_no_input.as_string(), "echo 'Reboot cancelled'");

    let controls = modal.focus_controls();
    assert!(controls.contains(&FocusControl::OnYesInput));
    assert!(controls.contains(&FocusControl::OnYesBrowseBtn));
    assert!(controls.contains(&FocusControl::OnNoInput));
    assert!(controls.contains(&FocusControl::OnNoBrowseBtn));

    // Test browse result routing
    modal.set_browse_result(BrowseTarget::OnYes, "/usr/bin/custom_reboot");
    assert_eq!(modal.on_yes_input.as_string(), "/usr/bin/custom_reboot");

    modal.set_browse_result(BrowseTarget::OnNo, "/usr/bin/cancel_script.sh");
    assert_eq!(modal.on_no_input.as_string(), "/usr/bin/cancel_script.sh");

    // Test hitting enter on OnYesBrowseBtn
    modal.active_control_idx = modal
        .focus_controls()
        .iter()
        .position(|c| *c == FocusControl::OnYesBrowseBtn)
        .unwrap();
    assert_eq!(
        modal.handle_key(
            crossterm::event::KeyCode::Enter,
            crossterm::event::KeyModifiers::NONE
        ),
        ItemEditResult::Browse(BrowseTarget::OnYes)
    );

    // Test hitting enter on OnNoBrowseBtn
    modal.active_control_idx = modal
        .focus_controls()
        .iter()
        .position(|c| *c == FocusControl::OnNoBrowseBtn)
        .unwrap();
    assert_eq!(
        modal.handle_key(
            crossterm::event::KeyCode::Enter,
            crossterm::event::KeyModifiers::NONE
        ),
        ItemEditResult::Browse(BrowseTarget::OnNo)
    );

    // Test build_updated_item
    let updated = modal.build_updated_item();
    assert_eq!(updated.r#type, MenuItemType::Confirm);
    assert_eq!(updated.on_yes(), Some("/usr/bin/custom_reboot"));
    assert_eq!(updated.on_no(), Some("/usr/bin/cancel_script.sh"));
    assert_eq!(
        updated.prompt.as_deref(),
        Some("Do you really want to reboot now?")
    );

    // Test rendering
    let styles = bashmenu_tui::ResolvedThemeStyles::default();
    let area = ratatui::layout::Rect::new(0, 0, 100, 40);
    let mut buf = ratatui::buffer::Buffer::empty(area);
    modal.render(area, &styles, &mut buf);
    let buf_str = format!("{:?}", buf);
    assert!(buf_str.contains("CONFIRM"));
    assert!(buf_str.contains("on_yes"));
    assert!(buf_str.contains("on_no"));
}

#[test]
fn test_item_edit_modal_field_visibility_per_type() {
    use menuedit_cli::{FocusControl, ItemEditModal};

    // 1. Submenu: only Title, Icon, ChangeType, Save, Cancel
    let sub = MenuItem {
        label: "My Submenu".to_string(),
        r#type: MenuItemType::Submenu,
        ..Default::default()
    };
    let modal_sub = ItemEditModal::new(&sub);
    let ctrls_sub = modal_sub.focus_controls();
    assert!(ctrls_sub.contains(&FocusControl::TitleInput));
    assert!(ctrls_sub.contains(&FocusControl::IconInput));
    assert!(!ctrls_sub.contains(&FocusControl::ActionInput));
    assert!(!ctrls_sub.contains(&FocusControl::PromptInput));
    assert!(!ctrls_sub.contains(&FocusControl::TemplateInput));
    assert!(!ctrls_sub.contains(&FocusControl::TargetInput));
    assert!(!ctrls_sub.contains(&FocusControl::BlockIdInput));
    assert!(!ctrls_sub.contains(&FocusControl::StartDirInput));
    assert!(!ctrls_sub.contains(&FocusControl::TabstopInput));
    assert!(!ctrls_sub.contains(&FocusControl::ExecModeSelector));
    assert!(!ctrls_sub.contains(&FocusControl::NoFormattingChk));
    assert!(!ctrls_sub.contains(&FocusControl::ShowWhitespaceChk));
    assert!(!ctrls_sub.contains(&FocusControl::MaskedChk));
    assert!(!ctrls_sub.contains(&FocusControl::RefreshChk));
    assert!(!ctrls_sub.contains(&FocusControl::ExternalChk));

    // 2. Command: Title, Icon, Action, Prompt (Option A), StartDir, ExecMode, Masked, Refresh, External
    let cmd = MenuItem {
        label: "My Command".to_string(),
        r#type: MenuItemType::Command,
        command: Some("ls -la".to_string()),
        ..Default::default()
    };
    let modal_cmd = ItemEditModal::new(&cmd);
    let ctrls_cmd = modal_cmd.focus_controls();
    assert!(ctrls_cmd.contains(&FocusControl::TitleInput));
    assert!(ctrls_cmd.contains(&FocusControl::IconInput));
    assert!(ctrls_cmd.contains(&FocusControl::ActionInput));
    assert!(ctrls_cmd.contains(&FocusControl::ActionBrowseBtn));
    assert!(ctrls_cmd.contains(&FocusControl::PromptInput));
    assert!(ctrls_cmd.contains(&FocusControl::StartDirInput));
    assert!(ctrls_cmd.contains(&FocusControl::ExecModeSelector));
    assert!(ctrls_cmd.contains(&FocusControl::MaskedChk));
    assert!(ctrls_cmd.contains(&FocusControl::RefreshChk));
    assert!(ctrls_cmd.contains(&FocusControl::ExternalChk));
    assert!(!ctrls_cmd.contains(&FocusControl::TemplateInput));
    assert!(!ctrls_cmd.contains(&FocusControl::TargetInput));
    assert!(!ctrls_cmd.contains(&FocusControl::BlockIdInput));
    assert!(!ctrls_cmd.contains(&FocusControl::TabstopInput));
    assert!(!ctrls_cmd.contains(&FocusControl::NoFormattingChk));
    assert!(!ctrls_cmd.contains(&FocusControl::ShowWhitespaceChk));

    // 3. Editor: Title, Icon, File (Action), StartDir, Tabstop, NoFormatting, ShowWhitespace, Refresh, External
    let edt = MenuItem {
        label: "My File".to_string(),
        r#type: MenuItemType::Editor,
        file: Some("notes.txt".to_string()),
        ..Default::default()
    };
    let modal_edt = ItemEditModal::new(&edt);
    let ctrls_edt = modal_edt.focus_controls();
    assert!(ctrls_edt.contains(&FocusControl::TitleInput));
    assert!(ctrls_edt.contains(&FocusControl::IconInput));
    assert!(ctrls_edt.contains(&FocusControl::ActionInput));
    assert!(ctrls_edt.contains(&FocusControl::ActionBrowseBtn));
    assert!(ctrls_edt.contains(&FocusControl::StartDirInput));
    assert!(ctrls_edt.contains(&FocusControl::TabstopInput));
    assert!(ctrls_edt.contains(&FocusControl::NoFormattingChk));
    assert!(ctrls_edt.contains(&FocusControl::ShowWhitespaceChk));
    assert!(ctrls_edt.contains(&FocusControl::RefreshChk));
    assert!(ctrls_edt.contains(&FocusControl::ExternalChk));
    assert!(!ctrls_edt.contains(&FocusControl::PromptInput));
    assert!(!ctrls_edt.contains(&FocusControl::ExecModeSelector));
    assert!(!ctrls_edt.contains(&FocusControl::MaskedChk));
    assert!(!ctrls_edt.contains(&FocusControl::TemplateInput));

    // 4. Config: Title, Icon, Key (Action without browse), Prompt, Refresh, External
    let cfg = MenuItem {
        label: "My Config".to_string(),
        r#type: MenuItemType::Config,
        extra: [(
            "key".to_string(),
            serde_json::Value::String("settings.theme".to_string()),
        )]
        .into_iter()
        .collect(),
        ..Default::default()
    };
    let modal_cfg = ItemEditModal::new(&cfg);
    let ctrls_cfg = modal_cfg.focus_controls();
    assert!(ctrls_cfg.contains(&FocusControl::TitleInput));
    assert!(ctrls_cfg.contains(&FocusControl::IconInput));
    assert!(ctrls_cfg.contains(&FocusControl::ActionInput));
    assert!(!ctrls_cfg.contains(&FocusControl::ActionBrowseBtn));
    assert!(ctrls_cfg.contains(&FocusControl::PromptInput));
    assert!(ctrls_cfg.contains(&FocusControl::RefreshChk));
    assert!(ctrls_cfg.contains(&FocusControl::ExternalChk));
    assert!(!ctrls_cfg.contains(&FocusControl::StartDirInput));
    assert!(!ctrls_cfg.contains(&FocusControl::TabstopInput));
    assert!(!ctrls_cfg.contains(&FocusControl::ExecModeSelector));
    assert!(!ctrls_cfg.contains(&FocusControl::TemplateInput));

    // 5. Back / Exit: Title, Icon only
    let bck = MenuItem {
        label: "Back".to_string(),
        r#type: MenuItemType::Back,
        ..Default::default()
    };
    let modal_bck = ItemEditModal::new(&bck);
    let ctrls_bck = modal_bck.focus_controls();
    assert_eq!(
        ctrls_bck,
        vec![
            FocusControl::ChangeTypeBtn,
            FocusControl::TitleInput,
            FocusControl::IconInput,
            FocusControl::SaveBtn,
            FocusControl::CancelBtn,
        ]
    );
}

#[test]
fn test_menuedit_quiet_flag_toggle_and_persistence() {
    use crossterm::event::{KeyCode, KeyModifiers};
    use menuedit_cli::{FocusControl, ItemEditModal, ItemEditResult};

    let item = MenuItem {
        label: "Run Script".to_string(),
        r#type: MenuItemType::Script,
        script: Some("scripts/demo.sh".to_string()),
        ..Default::default()
    };
    let mut modal = ItemEditModal::new(&item);
    assert!(!modal.quiet);

    let ctrls = modal.focus_controls();
    let quiet_idx = ctrls
        .iter()
        .position(|&c| c == FocusControl::QuietChk)
        .expect("QuietChk must be present for script/command items");
    modal.active_control_idx = quiet_idx;

    assert_eq!(
        modal.handle_key(KeyCode::Char(' '), KeyModifiers::NONE),
        ItemEditResult::Continue
    );
    assert!(modal.quiet);

    let updated = modal.build_updated_item();
    assert_eq!(updated.quiet, Some(true));

    // Reopen modal on saved item and verify quiet flag is preserved
    let modal_reopened = ItemEditModal::new(&updated);
    assert!(modal_reopened.quiet);
}

#[test]
fn test_shortcut_editor_state_and_modals() {
    use bashmenu_core::{BashMenuConfig, ExecutionMode, ShortcutEntry, ShortcutsConfig};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use menuedit_cli::{
        format_shortcut_inspector, KeyCaptureModal, ShortcutEditModal, ShortcutEditorState,
    };

    let cfg = ShortcutsConfig {
        leader_key: "ctrl+space".to_string(),
        leader_timeout_ms: 1500,
        show_leader_hint: true,
        shortcuts: vec![
            ShortcutEntry {
                key: "F10".to_string(),
                description: "Terminal Tool".to_string(),
                action: Some("mc".to_string()),
                ..Default::default()
            },
            ShortcutEntry {
                key: "<leader> g".to_string(),
                description: "Git Status".to_string(),
                action: Some("git -C {dev_dir} status -sb".to_string()),
                execution_mode: Some(ExecutionMode::Streaming),
                window_percent: Some(60),
                ..Default::default()
            },
        ],
    };

    let mut state = ShortcutEditorState::new(cfg);
    assert_eq!(state.selected_idx, 0);
    state.move_down();
    assert_eq!(state.selected_idx, 1);

    // Verify inspector output formats expanded macro preview
    let app_cfg = BashMenuConfig::default();
    let insp = format_shortcut_inspector(&state, &app_cfg, 60);
    assert!(insp.iter().any(|l| l.contains("Git Status")));
    assert!(insp.iter().any(|l| l.contains("<leader> g")));
    assert!(insp.iter().any(|l| l.contains("Target (Expand)")));

    // Toggle enabled/disabled
    assert_eq!(state.toggle_selected(), Some(false));
    assert_eq!(state.toggle_selected(), Some(true));

    // Reorder items
    assert!(state.move_item_up());
    assert_eq!(state.selected_idx, 0);
    assert_eq!(state.selected_entry().unwrap().key, "<leader> g");

    // KeyCaptureModal: press Ctrl+Space (leader) followed by 't' -> captures "<leader> t"
    let mut cap = KeyCaptureModal::new("F10", "ctrl+space", false);
    assert!(cap
        .handle_key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::CONTROL))
        .is_none());
    assert!(cap.waiting_for_chord);
    assert!(cap
        .handle_key(KeyEvent::new(KeyCode::Char('t'), KeyModifiers::NONE))
        .is_none());
    assert!(!cap.waiting_for_chord);
    assert_eq!(cap.captured_key, "<leader> t");
    let accepted = cap.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(accepted, Some(Some("<leader> t".to_string())));

    // ShortcutEditModal roundtrip build
    let orig = state.selected_entry().unwrap().clone();
    let mut edit_modal = ShortcutEditModal::from_entry(&orig);
    edit_modal.set_captured_key("<leader> t");
    edit_modal.quiet = true;
    let built = edit_modal
        .build_entry(&orig)
        .expect("Must build valid entry");
    assert_eq!(built.key, "<leader> t");
}

#[test]
fn test_shortcut_editor_borders_and_gutter_alignment() {
    use bashmenu_core::{BashMenuConfig, ShortcutsConfig};
    use bashmenu_tui::ResolvedThemeStyles;
    use menuedit_cli::{render_shortcut_editor_screen, ShortcutEditorState};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;

    let cfg = ShortcutsConfig::default();
    let mut state = ShortcutEditorState::new(cfg);
    let app_config = BashMenuConfig::default();
    let styles = ResolvedThemeStyles::default();

    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);

    render_shortcut_editor_screen(area, &mut state, &app_config, &styles, &mut buf);

    let left_w = 40; // 80 / 2
    let gutter_h = 2; // help spread over 2 lines
    let panel_h = 24 - gutter_h - 1; // 21

    // 1. Check panel bottom row (y = panel_h - 1 = 20)
    let panel_bot_y = panel_h - 1;
    assert_eq!(
        buf[(0, panel_bot_y)].symbol(),
        "├",
        "Outer left border at panel bottom must be ├"
    );
    assert_eq!(
        buf[(left_w - 1, panel_bot_y)].symbol(),
        "┘",
        "Inner left panel bottom-right must be right-angle ┘ instead of T"
    );
    assert_eq!(
        buf[(left_w, panel_bot_y)].symbol(),
        "└",
        "Inner right panel bottom-left must be right-angle └ instead of T"
    );
    assert_eq!(
        buf[(79, panel_bot_y)].symbol(),
        "┤",
        "Outer right border at panel bottom must be ┤"
    );

    // 2. Check gutter rows (y = 21..23) have intact outer side borders
    for y in panel_h..23 {
        assert_eq!(
            buf[(0, y)].symbol(),
            "│",
            "Gutter row {} left border must be │",
            y
        );
        assert_eq!(
            buf[(79, y)].symbol(),
            "│",
            "Gutter row {} right border must be │",
            y
        );
    }

    // 3. Check bottom horizontal border line (y = 23)
    assert_eq!(
        buf[(0, 23)].symbol(),
        "└",
        "Bottom-left window corner must be └"
    );
    assert_eq!(
        buf[(79, 23)].symbol(),
        "┘",
        "Bottom-right window corner must be ┘"
    );
}

#[test]
fn test_shortcut_modals_text_does_not_exceed_window_width() {
    use bashmenu_core::{ShortcutEntry, ShortcutsConfig};
    use bashmenu_tui::{compute_modal_inner, ResolvedThemeStyles};
    use menuedit_cli::{KeyCaptureModal, LeaderSettingsModal, ShortcutEditModal};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;

    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 70, 26);

    // 1. LeaderSettingsModal with long error
    let mut leader_modal = LeaderSettingsModal::new(&ShortcutsConfig::default());
    leader_modal.error_msg = Some(
        "Invalid leader key combination! Please specify a single modifier plus key or valid chord."
            .to_string(),
    );
    let mut buf = Buffer::empty(area);
    leader_modal.render(area, &styles, &mut buf);

    let box_w = area.width.saturating_sub(8).clamp(48, 68);
    let box_h = 16;
    let inner = compute_modal_inner(area, box_w, box_h);
    let right_border_x = inner.x + inner.width;

    for y in (inner.y - 1)..(inner.y + inner.height + 1) {
        let sym = buf[(right_border_x, y)].symbol();
        assert!(
            sym == "│" || sym == "┤" || sym == "┐" || sym == "┘" || sym == "]",
            "LeaderSettingsModal right border at row {} was overwritten with '{}'",
            y,
            sym
        );
        for x in (right_border_x + 1)..area.width {
            let ch = buf[(x, y)].symbol();
            assert!(
                ch == " " || ch == "░",
                "Spillover past modal border at ({}, {}): '{}'",
                x,
                y,
                ch
            );
        }
    }

    // 2. ShortcutEditModal with long error & various fields
    let entry = ShortcutEntry {
        key: "<leader> t".to_string(),
        description: "A very long description that might test layout boundaries".to_string(),
        action: Some("echo 'very long command string that should be contained safely'".to_string()),
        ..Default::default()
    };
    let mut edit_modal = ShortcutEditModal::from_entry(&entry);
    edit_modal.error_msg = Some(
        "Error: target executable cannot be located within configured system paths or workspace directory."
            .to_string(),
    );
    let mut buf2 = Buffer::empty(area);
    edit_modal.render(area, &styles, &mut buf2);

    let edit_box_w = area.width.saturating_sub(6).clamp(56, 76);
    let edit_box_h = area.height.saturating_sub(2).clamp(22, 26);
    let edit_inner = compute_modal_inner(area, edit_box_w, edit_box_h);
    let edit_right_border_x = edit_inner.x + edit_inner.width;

    for y in (edit_inner.y - 1)..(edit_inner.y + edit_inner.height + 1) {
        let sym = buf2[(edit_right_border_x, y)].symbol();
        assert!(
            sym == "│" || sym == "┤" || sym == "┐" || sym == "┘" || sym == "]",
            "ShortcutEditModal right border at row {} was overwritten with '{}'",
            y,
            sym
        );
        for x in (edit_right_border_x + 1)..area.width {
            let ch = buf2[(x, y)].symbol();
            assert!(
                ch == " " || ch == "░",
                "Spillover past modal border at ({}, {}): '{}'",
                x,
                y,
                ch
            );
        }
    }

    // 3. KeyCaptureModal with long prompt/error
    let mut cap_modal = KeyCaptureModal::new("Ctrl+Space", "Ctrl+Space", false);
    cap_modal.error_msg = Some(
        "Single letter without Ctrl/Alt cannot be bound directly. Press leader chord or modifier."
            .to_string(),
    );
    let mut buf3 = Buffer::empty(area);
    cap_modal.render(area, &styles, &mut buf3);

    let cap_box_w = area.width.saturating_sub(8).clamp(46, 68);
    let cap_box_h = 13;
    let cap_inner = compute_modal_inner(area, cap_box_w, cap_box_h);
    let cap_right_border_x = cap_inner.x + cap_inner.width;

    for y in (cap_inner.y - 1)..(cap_inner.y + cap_inner.height + 1) {
        let sym = buf3[(cap_right_border_x, y)].symbol();
        assert!(
            sym == "│" || sym == "┤" || sym == "┐" || sym == "┘" || sym == "]",
            "KeyCaptureModal right border at row {} was overwritten with '{}'",
            y,
            sym
        );
        for x in (cap_right_border_x + 1)..area.width {
            let ch = buf3[(x, y)].symbol();
            assert!(
                ch == " " || ch == "░",
                "Spillover past modal border at ({}, {}): '{}'",
                x,
                y,
                ch
            );
        }
    }
}

#[test]
fn test_menuedit_modals_close_button_and_footer_clickable() {
    use bashmenu_core::{MenuItem, ShortcutEntry, ShortcutsConfig};
    use bashmenu_tui::{compute_modal_inner, ResolvedThemeStyles};
    use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use menuedit_cli::shortcut_editor::{LeaderSettingsAction, ShortcutEditAction};
    use menuedit_cli::{
        ItemEditModal, ItemEditResult, ItemTypePickerModal, KeyCaptureModal, LeaderSettingsModal,
        ShortcutEditModal,
    };
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;

    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 80, 24);

    let click = |col: u16, row: u16| MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: col,
        row,
        modifiers: KeyModifiers::NONE,
    };

    // 1. ItemTypePickerModal
    {
        let mut modal = ItemTypePickerModal::new("command");
        let mut buf = Buffer::empty(area);
        let inner = modal.render(area, &styles, &mut buf);

        // Click top-right [X] close button
        let res = modal.handle_mouse(click(inner.x + inner.width - 2, inner.y - 1), area);
        assert_eq!(res, Some(None));

        // Click footer [Esc] Cancel
        let res = modal.handle_mouse(
            click(inner.x + inner.width - 4, inner.y + inner.height - 1),
            area,
        );
        assert_eq!(res, Some(None));

        // Click footer [Enter] Select
        let res = modal.handle_mouse(
            click(inner.x + inner.width - 18, inner.y + inner.height - 1),
            area,
        );
        assert_eq!(res, Some(Some("command".to_string())));
    }

    // 2. KeyCaptureModal
    {
        let mut modal = KeyCaptureModal::new("Ctrl+Space", "Ctrl+Space", false);
        let mut buf = Buffer::empty(area);
        modal.render(area, &styles, &mut buf);
        let box_w = area.width.saturating_sub(8).clamp(46, 68);
        let inner = compute_modal_inner(area, box_w, 13);

        // Click top-right [X] close button
        let res = modal.handle_mouse(click(inner.x + inner.width - 2, inner.y - 1), area);
        assert_eq!(res, Some(None));

        // Click footer [ESC] Cancel
        let res = modal.handle_mouse(
            click(inner.x + inner.width - 5, inner.y + inner.height - 1),
            area,
        );
        assert_eq!(res, Some(None));
    }

    // 3. LeaderSettingsModal
    {
        let cfg = ShortcutsConfig::default();
        let mut modal = LeaderSettingsModal::new(&cfg);
        let mut buf = Buffer::empty(area);
        modal.render(area, &styles, &mut buf);
        let box_w = area.width.saturating_sub(8).clamp(48, 68);
        let inner = compute_modal_inner(area, box_w, 16);

        // Click top-right [X] close button
        let res = modal.handle_mouse(click(inner.x + inner.width - 2, inner.y - 1), area);
        assert_eq!(res, LeaderSettingsAction::Cancel);

        // Click footer [Esc] Cancel
        let res = modal.handle_mouse(
            click(inner.x + inner.width - 5, inner.y + inner.height - 1),
            area,
        );
        assert_eq!(res, LeaderSettingsAction::Cancel);

        // Click footer [Enter] Select
        let res = modal.handle_mouse(click(inner.x + 10, inner.y + inner.height - 1), area);
        assert_eq!(res, LeaderSettingsAction::Save);
    }

    // 4. ShortcutEditModal
    {
        let entry = ShortcutEntry {
            key: "<leader> t".to_string(),
            description: "Test shortcut".to_string(),
            action: Some("echo hello".to_string()),
            ..Default::default()
        };
        let mut modal = ShortcutEditModal::from_entry(&entry);
        let mut buf = Buffer::empty(area);
        modal.render(area, &styles, &mut buf);
        let box_w = area.width.saturating_sub(6).clamp(56, 76);
        let box_h = area.height.saturating_sub(2).clamp(22, 26);
        let inner = compute_modal_inner(area, box_w, box_h);

        // Click top-right [X] close button
        let res = modal.handle_mouse(click(inner.x + inner.width - 2, inner.y - 1), area);
        assert_eq!(res, ShortcutEditAction::Cancel);

        // Click footer [Esc] Cancel
        let res = modal.handle_mouse(
            click(inner.x + inner.width - 5, inner.y + inner.height - 1),
            area,
        );
        assert_eq!(res, ShortcutEditAction::Cancel);

        // Click footer [Ctrl+S] Save
        let res = modal.handle_mouse(click(inner.x + 10, inner.y + inner.height - 1), area);
        assert_eq!(res, ShortcutEditAction::Save);
    }

    // 5. ItemEditModal
    {
        let item = MenuItem {
            label: "Test Item".to_string(),
            command: Some("echo test".to_string()),
            ..Default::default()
        };
        let mut modal = ItemEditModal::new(&item);
        let mut buf = Buffer::empty(area);
        let inner = modal.render(area, &styles, &mut buf);

        // Click top-right [X] close button
        let res = modal.handle_mouse(click(inner.x + inner.width - 2, inner.y - 1), area);
        assert_eq!(res, ItemEditResult::Cancel);

        // Click footer Cancel (bottom-right)
        let res = modal.handle_mouse(
            click(inner.x + inner.width - 4, inner.y + inner.height - 1),
            area,
        );
        assert_eq!(res, ItemEditResult::Cancel);
    }
}

#[test]
fn test_item_type_picker_modal_scrolling_and_all_items() {
    use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use menuedit_cli::type_picker::{ItemTypePickerModal, ITEM_TYPES};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;

    // Verify all 18 alpha-sorted items exist (python & picker types removed) and {divider} is at the end
    assert_eq!(ITEM_TYPES.len(), 18);
    assert!(ITEM_TYPES.iter().any(|(t, _)| *t == "menu"));
    assert!(ITEM_TYPES.iter().any(|(t, _)| *t == "info"));
    assert!(ITEM_TYPES.iter().any(|(t, _)| *t == "imarkdown"));
    assert!(ITEM_TYPES.iter().any(|(t, _)| *t == "builtin"));
    assert!(!ITEM_TYPES.iter().any(|(t, _)| *t == "python"));
    assert!(!ITEM_TYPES.iter().any(|(t, _)| *t == "theme_selector"));
    assert!(!ITEM_TYPES.iter().any(|(t, _)| *t == "layout_picker"));
    assert!(!ITEM_TYPES.iter().any(|(t, _)| *t == "note_layout_picker"));
    assert_eq!(ITEM_TYPES.last().unwrap().0, "{divider}");
    // Verify alpha-numeric sorting of all non-divider types
    let names: Vec<&str> = ITEM_TYPES[..ITEM_TYPES.len() - 1]
        .iter()
        .map(|(t, _)| *t)
        .collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(names, sorted, "ITEM_TYPES must be sorted alphabetically");

    let mut picker = ItemTypePickerModal::new("command");
    // Initially selected item should match "command"
    assert_eq!(ITEM_TYPES[picker.selected_idx].0, "command");

    // End key moves to the last item ({divider})
    let act = picker.handle_key(KeyCode::End);
    assert_eq!(act, None);
    assert_eq!(picker.selected_idx, ITEM_TYPES.len() - 1);
    assert_eq!(ITEM_TYPES[picker.selected_idx].0, "{divider}");

    // Home key moves to first item (submenu)
    let act = picker.handle_key(KeyCode::Home);
    assert_eq!(act, None);
    assert_eq!(picker.selected_idx, 0);
    assert_eq!(ITEM_TYPES[picker.selected_idx].0, "back");

    // PageDown moves down by 5
    let act = picker.handle_key(KeyCode::PageDown);
    assert_eq!(act, None);
    assert_eq!(picker.selected_idx, 5);

    // PageUp moves up by 5
    let act = picker.handle_key(KeyCode::PageUp);
    assert_eq!(act, None);
    assert_eq!(picker.selected_idx, 0);

    // Test mouse scrolling in a short viewport where items overflow
    let short_area = Rect::new(0, 0, 80, 10);
    let scroll_down = MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: 40,
        row: 5,
        modifiers: KeyModifiers::NONE,
    };
    picker.handle_mouse(scroll_down, short_area);
    assert!(picker.scroll_offset > 0);

    // Repeated scrolling down clamps at max_scroll instead of overshooting
    for _ in 0..50 {
        picker.handle_mouse(scroll_down, short_area);
    }
    let clamped_bottom = picker.scroll_offset;

    let scroll_up = MouseEvent {
        kind: MouseEventKind::ScrollUp,
        column: 40,
        row: 5,
        modifiers: KeyModifiers::NONE,
    };
    picker.handle_mouse(scroll_up, short_area);
    assert!(picker.scroll_offset < clamped_bottom);

    let area = Rect::new(0, 0, 80, 24);

    // Test rendering on standard area
    let theme = bashmenu_core::Theme::default();
    let styles = bashmenu_tui::ResolvedThemeStyles::from_theme(&theme, true);
    let mut buf = Buffer::empty(area);
    picker.render(area, &styles, &mut buf);

    // Test clicking specific item rows against solved modal-body slot
    picker.scroll_offset = 0;
    let dialog_w = 64.min(area.width.saturating_sub(4));
    let dialog_h = (ITEM_TYPES.len() as u16 + 4).min(area.height.saturating_sub(2));
    let layout = bashmenu_tui::active_modal_layout(bashmenu_tui::ModalLayoutKind::Universal);
    let flags = bashmenu_tui::ModalEvalFlags::default().with_flag("has_footer", true);
    let geom = bashmenu_tui::solve_modal_in_area(area, dialog_w, dialog_h, &layout, &flags);
    let body_rect = geom.slot("modal-body").unwrap_or(geom.inner_rect);

    // Row 0 must select ITEM_TYPES[0] ("back")
    let click_row0 = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: body_rect.x + 2,
        row: body_rect.y,
        modifiers: KeyModifiers::NONE,
    };
    assert_eq!(
        picker.handle_mouse(click_row0, area),
        Some(Some(ITEM_TYPES[0].0.to_string()))
    );

    // Row 2 must select ITEM_TYPES[2] ("command")
    let click_row2 = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: body_rect.x + 2,
        row: body_rect.y + 2,
        modifiers: KeyModifiers::NONE,
    };
    assert_eq!(
        picker.handle_mouse(click_row2, area),
        Some(Some(ITEM_TYPES[2].0.to_string()))
    );

    // Clicking outside horizontal modal bounds on a valid body row must be ignored
    let click_outside = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 0,
        row: body_rect.y + 2,
        modifiers: KeyModifiers::NONE,
    };
    assert_eq!(picker.handle_mouse(click_outside, area), None);

    // Clicking rendered [Enter] Select and [Esc] Cancel in modal-footer must hit accurately
    let footer_rect = geom.slot("modal-footer").expect("modal-footer slot");
    let mut footer_line = String::new();
    for x in footer_rect.x..(footer_rect.x + footer_rect.width) {
        footer_line.push_str(buf[(x, footer_rect.y)].symbol());
    }
    let enter_offset = footer_line
        .find("[Enter]")
        .expect("[Enter] rendered in footer") as u16;
    let esc_offset = footer_line.find("[Esc]").expect("[Esc] rendered in footer") as u16;
    picker.selected_idx = 2;
    let click_enter = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: footer_rect.x + enter_offset,
        row: footer_rect.y,
        modifiers: KeyModifiers::NONE,
    };
    assert_eq!(
        picker.handle_mouse(click_enter, area),
        Some(Some(ITEM_TYPES[2].0.to_string()))
    );
    let click_esc = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: footer_rect.x + esc_offset,
        row: footer_rect.y,
        modifiers: KeyModifiers::NONE,
    };
    assert_eq!(picker.handle_mouse(click_esc, area), Some(None));
}

#[test]
fn test_item_edit_modal_horizontal_scrolling_and_mouse_interactions() {
    use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use menuedit_cli::{FocusControl, ItemEditModal, ItemEditResult, TextInput};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;

    // 1. TextInput horizontal scrolling verification
    let mut ti =
        TextInput::new("This is a very long text string that exceeds normal terminal input width");
    let visible_w = 20;
    ti.cursor = 0;
    ti.scroll_offset = 0;
    assert_eq!(ti.ensure_cursor_visible(visible_w), 0);

    // Move cursor towards the end
    ti.cursor = 50;
    let scroll = ti.ensure_cursor_visible(visible_w);
    assert_eq!(scroll, 50 - visible_w + 1);
    assert_eq!(ti.scroll_offset, 31);

    // Home key resets cursor and scroll
    ti.handle_key(KeyCode::Home);
    assert_eq!(ti.cursor, 0);
    assert_eq!(ti.scroll_offset, 0);

    // End key moves cursor to the end and scrolls
    ti.handle_key(KeyCode::End);
    assert_eq!(ti.cursor, ti.len());
    let scroll_end = ti.ensure_cursor_visible(visible_w);
    assert!(scroll_end > 0);

    // 2. ItemEditModal mouse selection & checkbox toggle
    let item = bashmenu_core::MenuItem {
        label: "Long Action Item".to_string(),
        command: Some("/usr/local/bin/very_long_path_to_some_script_that_needs_to_be_executed_with_arguments.sh --option=value".to_string()),
        r#type: bashmenu_core::MenuItemType::Command,
        ..Default::default()
    };
    let mut modal = ItemEditModal::new(&item);
    let area = Rect::new(0, 0, 80, 28);
    let theme = bashmenu_core::Theme::default();
    let styles = bashmenu_tui::ResolvedThemeStyles::from_theme(&theme, true);
    let mut buf = Buffer::empty(area);

    let inner = modal.render(area, &styles, &mut buf);

    // Checkbox toggling via mouse click
    // Quiet checkbox is initially false
    assert!(!modal.quiet);
    // Find Quiet checkbox in form rows
    let form_rows = modal.build_form_lines(inner.width.saturating_sub(4));
    let quiet_pos = form_rows.iter().position(|r| {
        matches!(
            r,
            menuedit_cli::item_edit::FormRow::Checkbox {
                ctrl: FocusControl::QuietChk,
                ..
            }
        )
    });
    assert!(quiet_pos.is_some());
    let quiet_row = quiet_pos.unwrap();
    let form_start_y = inner.y + 2;
    let click_quiet = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: inner.x + 4,
        row: form_start_y + quiet_row as u16,
        modifiers: KeyModifiers::NONE,
    };
    modal.handle_mouse(click_quiet, area);
    assert!(
        modal.quiet,
        "Quiet checkbox must toggle to true on mouse click"
    );

    // Click [Change Type] header button
    let type_btn_text = " [Change Type (CTRL+T)] ";
    let change_type_x = (inner.x + inner.width).saturating_sub(type_btn_text.len() as u16 + 2) + 2;
    let change_type_y = inner.y;
    let click_change_type = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: change_type_x,
        row: change_type_y,
        modifiers: KeyModifiers::NONE,
    };
    let res = modal.handle_mouse(click_change_type, area);
    assert_eq!(res, ItemEditResult::ChangeType);

    // Focus input and place cursor via mouse click
    let title_pos = form_rows
        .iter()
        .position(|r| {
            matches!(
                r,
                menuedit_cli::item_edit::FormRow::Input {
                    ctrl: FocusControl::TitleInput,
                    ..
                }
            )
        })
        .unwrap();
    let click_title = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: inner.x + 6,
        row: form_start_y + title_pos as u16,
        modifiers: KeyModifiers::NONE,
    };
    modal.handle_mouse(click_title, area);
    assert_eq!(modal.current_control(), FocusControl::TitleInput);
    assert_eq!(modal.title_input.cursor, 3); // inner.x + 3 is start of field, inner.x + 6 is char 3

    // Mouse scroll wheel changes scroll_offset when the form overflows the viewport
    let short_area = Rect::new(0, 0, 80, 14);
    let mut short_buf = Buffer::empty(short_area);
    let short_inner = modal.render(short_area, &styles, &mut short_buf);
    let old_scroll = modal.scroll_offset;
    let mouse_scroll = MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: short_inner.x + 10,
        row: short_inner.y + 4,
        modifiers: KeyModifiers::NONE,
    };
    modal.handle_mouse(mouse_scroll, short_area);
    assert_eq!(modal.scroll_offset, old_scroll + 2);
}

#[test]
fn test_menuedit_footer_border_overflow_repro() {
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::{Color, Style};
    use ratatui::widgets::{Block, Borders, Widget};

    let items_all: [&str; 16] = [
        "[F1] Help",
        "[F2] Toggle All",
        "[F3] ASCII",
        "[F4] Glyphs",
        "[F5] Placeholders",
        "[a] Add",
        "[e/ENTER] Edit",
        "[t] Type",
        "[SPACE] Toggle",
        "[DEL] Delete",
        "[m] Move Dn",
        "[M] Move Up",
        "[>] Indent",
        "[<] Outdent",
        "[s] Save",
        "[ESC/q] Exit",
    ];

    for width in 40..200 {
        let area = Rect::new(0, 0, width, 25);
        let mut buf = Buffer::empty(area);
        let root_block = Block::default().borders(Borders::ALL);
        root_block.render(area, &mut buf);

        let inner_x = area.x + 2;
        let avail_w = area.width.saturating_sub(4);
        let footer_rows: usize = 2;

        let gutter_layouts =
            bashmenu_tui::wrap_spread_help_gutter_layout(&items_all, avail_w as usize, footer_rows);

        for (r_idx, (line_str, ranges)) in gutter_layouts.into_iter().enumerate() {
            let row_y = (area.y + area.height).saturating_sub(1 + (footer_rows - r_idx) as u16);
            let clipped_line = if line_str.len() > avail_w as usize {
                line_str.chars().take(avail_w as usize).collect::<String>()
            } else {
                line_str
            };
            buf.set_string(
                inner_x,
                row_y,
                &clipped_line,
                Style::default().fg(Color::DarkGray),
            );
            for (tok_label, start, end) in ranges {
                let screen_start = inner_x + start as u16;
                let screen_end = inner_x + end as u16;
                if screen_start < inner_x + avail_w {
                    let max_tok_w = (inner_x + avail_w - screen_start) as usize;
                    let display_tok = if tok_label.chars().count() > max_tok_w {
                        tok_label.chars().take(max_tok_w).collect::<String>()
                    } else {
                        tok_label.to_string()
                    };
                    buf.set_string(
                        screen_start,
                        row_y,
                        &display_tok,
                        Style::default().fg(Color::Cyan),
                    );
                    let _ = screen_end;
                }
            }
        }

        let mut failures = Vec::new();
        // Explicitly assert that no row contains corrupted token tail like "Exitxi"
        // and that the right border at (area.x + area.width - 1, row_y) is intact
        for r_idx in 0..footer_rows {
            let row_y = (area.y + area.height).saturating_sub(1 + (footer_rows - r_idx) as u16);
            let row_str: String = (0..area.width).map(|x| buf[(x, row_y)].symbol()).collect();
            assert!(
                !row_str.contains("Exitxi"),
                "Width {}: row {} contains corrupted 'Exitxi'! Row:\n{}",
                width,
                row_y,
                row_str
            );

            let border_sym = buf[(area.x + area.width - 1, row_y)].symbol();
            if border_sym != "│" {
                failures.push(format!(
                    "Width {}: border corrupted at row {}! Symbol was '{}', expected '│'. Row content:\n'{}'",
                    width, row_y, border_sym, row_str
                ));
            }
        }
        if !failures.is_empty() {
            for f in failures {
                println!("{}", f);
            }
            panic!("Border corrupted at width {}", width);
        }
    }
}

#[test]
fn test_menuedit_insert_and_delete_keys() {
    use crossterm::event::KeyCode;

    // Verify key matching for add action (both 'a' and Insert)
    let is_add_key = |key: KeyCode| {
        matches!(
            key,
            KeyCode::Char('a') | KeyCode::Char('A') | KeyCode::Insert
        )
    };
    assert!(is_add_key(KeyCode::Char('a')));
    assert!(is_add_key(KeyCode::Char('A')));
    assert!(is_add_key(KeyCode::Insert));
    assert!(!is_add_key(KeyCode::Char('x')));

    // Verify key matching for duplicate action ('d' / 'D') and delete action (Delete only)
    let is_duplicate_key = |key: KeyCode| matches!(key, KeyCode::Char('d') | KeyCode::Char('D'));
    let is_delete_key = |key: KeyCode| matches!(key, KeyCode::Delete);
    assert!(is_duplicate_key(KeyCode::Char('d')));
    assert!(is_duplicate_key(KeyCode::Char('D')));
    assert!(!is_duplicate_key(KeyCode::Delete));
    assert!(is_delete_key(KeyCode::Delete));
    assert!(!is_delete_key(KeyCode::Char('d')));
    assert!(!is_delete_key(KeyCode::Char('D')));
    assert!(!is_delete_key(KeyCode::Char('x')));
}

#[test]
fn test_menuedit_duplicate_item_leaf_divider_and_submenu() {
    use menuedit_cli::duplicate_item;
    use std::collections::HashSet;

    let mut menu = bashmenu_core::MenuSchema {
        version: "0.0.1".to_string(),
        title: "Root".to_string(),
        icon: None,
        items: vec![
            MenuItem {
                label: "Web Browser".to_string(),
                r#type: MenuItemType::Command,
                command: Some("firefox".to_string()),
                icon: Some("🚀".to_string()),
                ..Default::default()
            },
            MenuItem::divider(),
            MenuItem {
                label: "Tools".to_string(),
                r#type: MenuItemType::Submenu,
                submenu: Some(Submenu {
                    title: "Tools".to_string(),
                    items: vec![MenuItem {
                        label: "Htop".to_string(),
                        r#type: MenuItemType::Command,
                        command: Some("htop".to_string()),
                        ..Default::default()
                    }],
                }),
                ..Default::default()
            },
        ],
        extra: Default::default(),
    };

    let mut expanded: HashSet<Vec<usize>> = HashSet::new();
    expanded.insert(vec![2]); // "Tools" submenu is expanded

    // 1. Duplicate leaf item at [0] -> inserted at [1], "Tools" shifts from [2] to [3]
    let dup_leaf = duplicate_item(&mut menu, &[0], &mut expanded).expect("duplicate leaf");
    assert_eq!(dup_leaf, vec![1]);
    assert_eq!(menu.items.len(), 4);
    assert_eq!(menu.items[0].label, "Web Browser");
    assert_eq!(menu.items[1].label, "Web Browser (Copy)");
    assert_eq!(menu.items[1].command.as_deref(), Some("firefox"));
    assert_eq!(menu.items[1].icon.as_deref(), Some("🚀"));
    assert!(
        expanded.contains(&vec![3]),
        "expanded submenu path must shift to [3]"
    );
    assert!(!expanded.contains(&vec![2]));

    // 2. Duplicate divider at [2] -> inserted at [3] verbatim (no " (Copy)" suffix)
    let dup_div = duplicate_item(&mut menu, &[2], &mut expanded).expect("duplicate divider");
    assert_eq!(dup_div, vec![3]);
    assert!(menu.items[3].is_divider());
    assert_eq!(menu.items[3].label, menu.items[2].label);
    assert!(
        expanded.contains(&vec![4]),
        "expanded submenu path must shift to [4]"
    );

    // 3. Duplicate submenu at [4] -> deep copies children and appends " (Copy)"
    let dup_sub = duplicate_item(&mut menu, &[4], &mut expanded).expect("duplicate submenu");
    assert_eq!(dup_sub, vec![5]);
    assert_eq!(menu.items[5].label, "Tools (Copy)");
    let sub = menu.items[5].submenu.as_ref().expect("cloned submenu");
    assert_eq!(sub.title, "Tools (Copy)");
    assert_eq!(sub.items.len(), 1);
    assert_eq!(sub.items[0].label, "Htop");
}

#[test]
fn test_menuedit_new_item_adopts_default_icon() {
    use bashmenu_core::DEFAULT_ITEM_ICON;
    use menuedit_cli::ItemEditModal;

    let default_icon = DEFAULT_ITEM_ICON.to_string();
    let new_item = MenuItem {
        label: "New command".to_string(),
        r#type: MenuItemType::Command,
        icon: Some(default_icon.clone()),
        ..Default::default()
    };

    let modal = ItemEditModal::new(&new_item);
    assert_eq!(modal.icon_input.as_string(), default_icon);

    let saved_item = modal.build_updated_item();
    assert_eq!(saved_item.icon.as_deref(), Some(default_icon.as_str()));
}

#[test]
fn test_menuedit_unconfigured_item_defaults_to_theme_default_icon() {
    use bashmenu_core::{resolve_glyph, DEFAULT_ITEM_ICON};
    use menuedit_cli::{format_inspector_text, render_item_preview_line, ItemEditModal};

    // Item without icon configured
    let item_without_icon = MenuItem {
        label: "Unconfigured Command".to_string(),
        r#type: MenuItemType::Command,
        command: Some("echo test".to_string()),
        icon: None,
        ..Default::default()
    };

    // 1. ItemEditModal defaults icon_input to DEFAULT_ITEM_ICON
    let modal = ItemEditModal::new(&item_without_icon);
    assert_eq!(modal.icon_input.as_string(), DEFAULT_ITEM_ICON);

    let saved_item = modal.build_updated_item();
    assert_eq!(saved_item.icon.as_deref(), Some(DEFAULT_ITEM_ICON));

    // 2. format_inspector_text displays (Theme Default)
    let inspector_lines = format_inspector_text(&item_without_icon, None, 60);
    let inspector_joined = inspector_lines.join("\n");
    assert!(inspector_joined.contains(&format!(
        "Icon/Glyph: {} (Theme Default)",
        DEFAULT_ITEM_ICON
    )));

    // 3. render_item_preview_line formats with default icon
    let preview_line = render_item_preview_line(&item_without_icon, 60);
    let glyph = resolve_glyph(DEFAULT_ITEM_ICON, true);
    assert!(preview_line.contains(&glyph) || preview_line.contains('>'));
}

#[test]
fn test_menuedit_marquee_overflow_on_tree_and_inspector() {
    use bashmenu_tui::{get_marquee_slice, MarqueeTracker};

    let label = "Very Long Menu Item Label That Exceeds Tree Column Width";
    let avail_for_label = 20;

    let mut tracker = MarqueeTracker::default();
    let s0 = get_marquee_slice(label, avail_for_label, tracker.offset, "•", 3);
    assert_eq!(s0, "Very Long Menu Item ");

    // Advance past pause
    for _ in 0..4 {
        assert!(!tracker.tick());
    }
    assert!(tracker.tick());
    assert_eq!(tracker.offset, 1);

    let s1 = get_marquee_slice(label, avail_for_label, tracker.offset, "•", 3);
    assert_ne!(s0, s1);
}

#[test]
fn test_menuedit_cli_locale_flag() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_menuedit"))
        .arg("--help")
        .output()
        .expect("failed to execute menuedit --help");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("--locale"));
}

#[test]
fn test_shortcutedit_cli_locale_flag() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_shortcutedit"))
        .arg("--help")
        .output()
        .expect("failed to execute shortcutedit --help");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("--locale"));
}

#[test]
fn test_menuedit_merge_cli_help() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_menuedit"))
        .arg("--help")
        .output()
        .expect("failed to execute menuedit --help");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("--merge"));
    assert!(stdout.contains("--user-menu"));
    assert!(stdout.contains("--vanilla-menu"));
    assert!(stdout.contains("--output-menu"));
    assert!(stdout.contains("--backup"));
    assert!(stdout.contains("--yes"));
}

#[test]
fn test_menuedit_merge_cli_execution() {
    let temp_dir = std::env::temp_dir().join(format!("bm_merge_test_{}", std::process::id()));
    let _ = fs::create_dir_all(&temp_dir);

    let user_menu_path = temp_dir.join("user_menu.mnu");
    let vanilla_menu_path = temp_dir.join("vanilla_menu.mnu");
    let output_menu_path = temp_dir.join("merged_menu.mnu");
    let backup_menu_path = temp_dir.join("user_menu.mnu.bak");

    let user_yaml = r#"
items:
  - Custom User Item:
      icon: "⚙"
      type: command
      command: "echo custom"
  - Applications:
      icon: "󰖟"
      type: submenu
      submenu:
        title: Applications
        items:
          - My Tool:
              action: "mytool"
"#;

    let vanilla_yaml = r#"
items:
  - Custom User Item:
      icon: "⚙"
      type: command
      command: "echo upstream_default"
  - Applications:
      icon: "󰖟"
      type: submenu
      submenu:
        title: Applications
        items:
          - Web Browser:
              action: "{scripts_dir}/webopen.sh"
  - System Information:
      icon: "ℹ"
      type: command
      command: "fastfetch"
"#;

    fs::write(&user_menu_path, user_yaml).unwrap();
    fs::write(&vanilla_menu_path, vanilla_yaml).unwrap();

    let output = std::process::Command::new(env!("CARGO_BIN_EXE_menuedit"))
        .arg("--merge")
        .arg("--user-menu")
        .arg(&user_menu_path)
        .arg("--vanilla-menu")
        .arg(&vanilla_menu_path)
        .arg("--output-menu")
        .arg(&output_menu_path)
        .arg("--backup")
        .arg(&backup_menu_path)
        .arg("--yes")
        .output()
        .expect("menuedit --merge failed to execute");

    assert!(
        output.status.success(),
        "menuedit --merge must exit 0: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    // Backup was created
    assert!(backup_menu_path.exists());
    let backup_content = fs::read_to_string(&backup_menu_path).unwrap();
    assert!(backup_content.contains("Custom User Item"));

    // Merged file exists and loads cleanly
    assert!(output_menu_path.exists());
    let merged_menu = load_menu(&output_menu_path).expect("merged menu must be valid YAML");

    // Must have preserved user custom item (with user command in non-interactive mode default)
    let user_it = merged_menu
        .items
        .iter()
        .find(|i| i.label.contains("Custom User Item"))
        .unwrap();
    assert_eq!(user_it.command.as_deref(), Some("echo custom"));

    // Must have added new upstream item "System Information"
    assert!(merged_menu
        .items
        .iter()
        .any(|i| i.label.contains("System Information")));

    // Submenu must contain both user tool and new vanilla web browser
    let app_sub = merged_menu
        .items
        .iter()
        .find(|i| i.label.contains("Applications"))
        .unwrap()
        .submenu
        .as_ref()
        .unwrap();
    assert!(app_sub.items.iter().any(|i| i.label.contains("My Tool")));
    assert!(app_sub
        .items
        .iter()
        .any(|i| i.label.contains("Web Browser")));

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_item_edit_modal_uses_ok_button_instead_of_save_ctrl_s() {
    use bashmenu_core::MenuItem;
    use bashmenu_tui::ResolvedThemeStyles;
    use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use menuedit_cli::{ItemEditModal, ItemEditResult};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;

    let item = MenuItem {
        label: "Test Action".to_string(),
        command: Some("echo hi".to_string()),
        ..Default::default()
    };
    let mut modal = ItemEditModal::new(&item);
    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 90, 28);
    let mut buf = Buffer::empty(area);

    let inner = modal.render(area, &styles, &mut buf);
    let ie_layout = bashmenu_tui::active_modal_layout(bashmenu_tui::ModalLayoutKind::ItemEdit);
    let ie_geom = bashmenu_tui::solve_modal_in_area(
        area,
        86.min(area.width.saturating_sub(4)),
        32.min(area.height.saturating_sub(2)),
        &ie_layout,
        &bashmenu_tui::ModalEvalFlags::default(),
    );
    let btn_y = ie_geom
        .slot("modal-buttons")
        .map(|r| r.y)
        .unwrap_or(inner.y + inner.height.saturating_sub(4));
    let btn_row: String = (inner.x..inner.x + inner.width)
        .map(|x| buf[(x, btn_y)].symbol())
        .collect();

    assert!(
        btn_row.contains("[ OK ]"),
        "Expected '[ OK ]' button in ItemEditModal, got: {btn_row:?}"
    );
    assert!(
        !btn_row.contains("Save (CTRL+S)"),
        "ItemEditModal must not display 'Save (CTRL+S)', got: {btn_row:?}"
    );

    // Clicking '[ OK ]' applies the item changes
    let ok_col = inner.x + btn_row.find("[ OK ]").expect("OK button") as u16 + 2;
    let res = modal.handle_mouse(
        MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: ok_col,
            row: btn_y,
            modifiers: KeyModifiers::NONE,
        },
        area,
    );
    assert!(matches!(res, ItemEditResult::Save(_)));
}

#[test]
fn test_type_picker_marquee_scrolls_overflowing_item_issue_127() {
    use crossterm::event::KeyCode;
    use menuedit_cli::type_picker::ItemTypePickerModal;
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;

    let mut picker = ItemTypePickerModal::new("imarkdown");
    let theme = bashmenu_core::Theme::default();
    let styles = bashmenu_tui::ResolvedThemeStyles::from_theme(&theme, true);
    let area = Rect::new(0, 0, 44, 22);

    let render_text = |p: &mut ItemTypePickerModal| -> String {
        let mut buf = Buffer::empty(area);
        p.render(area, &styles, &mut buf);
        (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buf[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    };

    let frame0 = render_text(&mut picker);
    for _ in 0..8 {
        picker.tick_marquee();
    }
    assert!(picker.marquee.offset > 0);
    let frame1 = render_text(&mut picker);
    assert_ne!(
        frame0, frame1,
        "Selected overflowing item in ItemTypePickerModal must marquee horizontally"
    );

    // Navigating to another item resets marquee offset
    picker.handle_key(KeyCode::Up);
    assert_eq!(picker.marquee.offset, 0);
}

#[test]
fn test_submenu_rename_updates_submenu_title_issue_114() {
    use bashmenu_core::MenuItem;
    use menuedit_cli::item_edit::ItemEditModal;
    use menuedit_cli::mutate_item_type;

    // 1. Create a new submenu (simulating `menuedit` 'a' -> 'submenu')
    let mut item = MenuItem {
        label: "New submenu".to_string(),
        ..Default::default()
    };
    mutate_item_type(&mut item, "submenu");
    assert_eq!(
        item.submenu.as_ref().map(|s| s.title.as_str()),
        Some("New submenu")
    );

    // 2. Rename the submenu in ItemEditModal to "GitHub" and save
    let mut modal = ItemEditModal::new(&item);
    modal.title_input.set_text("GitHub");
    let updated = modal.build_updated_item();
    assert_eq!(updated.label, "GitHub");
    assert_eq!(
        updated.submenu.as_ref().map(|s| s.title.as_str()),
        Some("GitHub"),
        "Renaming a submenu must synchronize submenu.title instead of leaving 'New submenu'"
    );

    // 3. Renaming again from "GitHub" -> "GitHub Tools" keeps submenu.title synced
    let mut modal2 = ItemEditModal::new(&updated);
    modal2.title_input.set_text("GitHub Tools");
    let updated2 = modal2.build_updated_item();
    assert_eq!(
        updated2.submenu.as_ref().map(|s| s.title.as_str()),
        Some("GitHub Tools")
    );
}

#[test]
fn test_item_edit_modal_preview_box_uses_theme_border_color() {
    use bashmenu_tui::ResolvedThemeStyles;
    use menuedit_cli::ItemEditModal;
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::{Color, Style};

    let item = MenuItem {
        label: "Terminal".to_string(),
        r#type: MenuItemType::Command,
        command: Some("bash".to_string()),
        ..Default::default()
    };
    let mut modal = ItemEditModal::new(&item);
    let styles = ResolvedThemeStyles {
        background: Color::Indexed(234),
        border: Color::Indexed(208),
        text: Style::default().fg(Color::Indexed(252)),
        ..Default::default()
    };

    let area = Rect::new(0, 0, 90, 32);
    let mut buf = Buffer::empty(area);
    let inner = modal.render(area, &styles, &mut buf);

    let mut checked_top_corners = false;
    let mut checked_side_bars = false;
    for y in (inner.y + 1)..inner.y + inner.height.saturating_sub(2) {
        let row: String = (inner.x..inner.x + inner.width)
            .map(|x| buf[(x, y)].symbol())
            .collect();
        if let (Some(tl), Some(tr)) = (row.find('┌'), row.rfind('┐')) {
            let tl_col = row[..tl].chars().count() as u16;
            let tr_col = row[..tr].chars().count() as u16;
            assert_eq!(buf[(inner.x + tl_col, y)].fg, Color::Indexed(208));
            assert_eq!(buf[(inner.x + tr_col, y)].fg, Color::Indexed(208));
            checked_top_corners = true;
        }
        if row.contains("Terminal") && row.contains('│') {
            if let (Some(lb), Some(rb)) = (row.find('│'), row.rfind('│')) {
                let lb_col = row[..lb].chars().count() as u16;
                let rb_col = row[..rb].chars().count() as u16;
                assert_eq!(buf[(inner.x + lb_col, y)].fg, Color::Indexed(208));
                assert_eq!(buf[(inner.x + rb_col, y)].fg, Color::Indexed(208));
                checked_side_bars = true;
            }
        }
    }
    assert!(
        checked_top_corners && checked_side_bars,
        "Preview box top corners and side bars must use theme border color"
    );
}

#[test]
fn test_menuedit_export_and_import_roundtrip() {
    use bashmenu_core::{load_menu, save_menu, MenuItem, MenuItemType, MenuSchema, Submenu};
    use menuedit_cli::{
        export_menu_schema, import_menu_schema, slugify_export_filename, ExportScope,
        ImportPlacement, ImportWrapMode,
    };

    assert_eq!(
        slugify_export_filename("Applications [Apps]"),
        "applications.mnu"
    );
    assert_eq!(
        slugify_export_filename("Dev Tools & More!"),
        "dev-tools-more.mnu"
    );
    assert_eq!(slugify_export_filename("   "), "menu-export.mnu");

    let mut root = MenuSchema {
        title: "Main Menu".to_string(),
        icon: None,
        items: vec![
            MenuItem {
                label: "Applications".to_string(),
                icon: Some("{nf:>:#f003b}".to_string()),
                r#type: MenuItemType::Submenu,
                submenu: Some(Submenu {
                    title: "Applications".to_string(),
                    items: vec![
                        MenuItem {
                            label: "Editor".to_string(),
                            r#type: MenuItemType::Command,
                            command: Some("vim".to_string()),
                            ..MenuItem::default()
                        },
                        MenuItem {
                            label: "Browser".to_string(),
                            r#type: MenuItemType::Command,
                            command: Some("firefox".to_string()),
                            ..MenuItem::default()
                        },
                    ],
                }),
                ..MenuItem::default()
            },
            MenuItem {
                label: "Terminal".to_string(),
                r#type: MenuItemType::Command,
                command: Some("bash".to_string()),
                ..MenuItem::default()
            },
        ],
        ..MenuSchema::default()
    };

    // 1. Export selected submenu folder -> standalone valid .mnu file (preserves title + icon)
    let exported_folder = export_menu_schema(&root, &[0], ExportScope::SelectedNode);
    assert_eq!(exported_folder.title, "Applications");
    assert_eq!(exported_folder.icon(), Some("{nf:>:#f003b}"));
    assert_eq!(exported_folder.items.len(), 2);

    // 2. Export selected leaf item -> 1-item standalone .mnu
    let exported_leaf = export_menu_schema(&root, &[1], ExportScope::SelectedNode);
    assert_eq!(exported_leaf.title, "Terminal");
    assert_eq!(exported_leaf.items.len(), 1);

    // 3. Export entire menu -> round-trip through save_menu / load_menu
    let exported_all = export_menu_schema(&root, &[0], ExportScope::EntireMenu);
    let tmp_path =
        std::env::temp_dir().join(format!("menuedit_export_test_{}.mnu", std::process::id()));
    save_menu(&tmp_path, &exported_folder).expect("save exported folder");
    let raw_yaml = std::fs::read_to_string(&tmp_path).expect("read exported yaml");
    let title_pos = raw_yaml.find("title:").expect("title key present");
    let icon_pos = raw_yaml.find("icon:").expect("icon key present");
    let items_pos = raw_yaml.find("items:").expect("items key present");
    assert!(
        title_pos < icon_pos && icon_pos < items_pos,
        "Expected top-level icon: right under title: and before items:, got:\n{raw_yaml}"
    );
    let reloaded = load_menu(&tmp_path).expect("reload exported folder");
    assert_eq!(reloaded.title, "Applications");
    assert_eq!(reloaded.icon(), Some("{nf:>:#f003b}"));
    assert_eq!(reloaded.items.len(), 2);
    assert_eq!(exported_all.items.len(), 2);

    // 3b. ItemEditModal auto-populates default Title ("New menu") & Icon when picking a linked .mnu file
    {
        use menuedit_cli::item_edit::{BrowseTarget, ItemEditModal};
        let mut new_item = MenuItem {
            label: "New menu".to_string(),
            icon: Some(bashmenu_core::DEFAULT_ITEM_ICON.to_string()),
            r#type: MenuItemType::Menu,
            ..MenuItem::default()
        };
        let mut modal = ItemEditModal::new(&new_item);
        modal.set_browse_result(BrowseTarget::Action, &tmp_path.to_string_lossy());
        assert_eq!(modal.title_input.as_string(), "Applications");
        assert_eq!(modal.icon_input.as_string(), "{nf:>:#f003b}");

        // Custom user-entered Title & Icon must NOT be overwritten
        new_item.label = "My Custom Apps".to_string();
        new_item.icon = Some("{nf:*:#e62b}".to_string());
        let mut custom_modal = ItemEditModal::new(&new_item);
        custom_modal.set_browse_result(BrowseTarget::Action, &tmp_path.to_string_lossy());
        assert_eq!(custom_modal.title_input.as_string(), "My Custom Apps");
        assert_eq!(custom_modal.icon_input.as_string(), "{nf:*:#e62b}");
    }
    let _ = std::fs::remove_file(&tmp_path);

    // 4. Import unwrapped items into Applications submenu
    let (first_path, count) = import_menu_schema(
        &mut root,
        &[0],
        exported_leaf.clone(),
        ImportPlacement::IntoSubmenu,
        ImportWrapMode::UnwrapItems,
    );
    assert_eq!(count, 1);
    assert_eq!(first_path, vec![0, 2]);
    assert_eq!(root.items[0].submenu.as_ref().unwrap().items.len(), 3);
    assert_eq!(
        root.items[0].submenu.as_ref().unwrap().items[2].label,
        "Terminal"
    );

    // 5. Import wrapped as subfolder below Terminal (index 1 -> inserted at index 2)
    let (sub_path, sub_count) = import_menu_schema(
        &mut root,
        &[1],
        reloaded,
        ImportPlacement::BelowSelected,
        ImportWrapMode::WrapAsSubmenu,
    );
    assert_eq!(sub_count, 1);
    assert_eq!(sub_path, vec![2]);
    assert_eq!(root.items.len(), 3);
    assert_eq!(root.items[2].label, "Applications");
    assert_eq!(root.items[2].icon.as_deref(), Some("{nf:>:#f003b}"));
    assert_eq!(root.items[2].r#type, MenuItemType::Submenu);
    assert_eq!(root.items[2].submenu.as_ref().unwrap().items.len(), 2);

    // 6. Legacy submenu with stale inner title "New submenu" exports using item.label
    root.items[0].label = "Experiments".to_string();
    root.items[0].submenu.as_mut().unwrap().title = "New submenu".to_string();
    let exported_legacy = export_menu_schema(&root, &[0], ExportScope::SelectedNode);
    assert_eq!(exported_legacy.title, "Experiments");
    assert_eq!(
        slugify_export_filename(&exported_legacy.title),
        "experiments.mnu"
    );

    // 7. Left-truncation with "..." keeps the trailing filename visible
    use menuedit_cli::{insert_item_into_submenu, truncate_left_with_ellipsis};
    assert_eq!(
        truncate_left_with_ellipsis("/short/github.mnu", 30),
        "/short/github.mnu"
    );
    let truncated =
        truncate_left_with_ellipsis("/home/andrew/very/deep/nested/folder/path/github.mnu", 24);
    assert_eq!(truncated.chars().count(), 24);
    assert!(truncated.starts_with("..."));
    assert!(truncated.ends_with("github.mnu"));

    // 8. insert_item_into_submenu inserts as first child inside an expanded submenu
    let child_path = insert_item_into_submenu(
        &mut root,
        &[0],
        MenuItem {
            label: "First Child".to_string(),
            r#type: MenuItemType::Command,
            ..MenuItem::default()
        },
    );
    assert_eq!(child_path, vec![0, 0]);
    assert_eq!(
        root.items[0].submenu.as_ref().unwrap().items[0].label,
        "First Child"
    );

    // 9. ConfirmModal with_min_width_percent(50) never clips Cancel on short prompts
    use bashmenu_tui::{ConfirmModal, ResolvedThemeStyles};
    let confirm = ConfirmModal::new(
        "Export Menu",
        "Overwrite github.mnu?\n/home/andrew/tmp/bashmenu/github.mnu",
    )
    .with_min_width_percent(50);
    let area = ratatui::layout::Rect::new(0, 0, 100, 24);
    let (dw, _) = confirm.dialog_dimensions(area);
    assert!(dw >= 50, "Expected >=50% width on 100-col screen, got {dw}");
    let mut buf = ratatui::buffer::Buffer::empty(area);
    let inner = confirm.render(area, &ResolvedThemeStyles::default(), &mut buf);
    let btn_y = inner.y + inner.height - 2;
    let btn_row: String = (inner.x..inner.x + inner.width)
        .map(|x| buf[(x, btn_y)].symbol())
        .collect();
    assert!(
        btn_row.contains("Cancel"),
        "Cancel button must fit cleanly inside ConfirmModal: {btn_row:?}"
    );
}

use bashmenu_core::{
    BashMenuConfig, MenuItem, MenuItemType, MenuSchema, PluginDisplayRow, ShortcutsConfig, Submenu,
};
use bashmenu_tui::{MenuAction, MenuView, ResolvedThemeStyles};
use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;

fn default_shortcuts_cfg() -> ShortcutsConfig {
    let path =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../defaults/shortcuts.yml");
    bashmenu_core::load_shortcuts(&path).expect("defaults/shortcuts.yml must load")
}

fn create_sample_menu() -> MenuSchema {
    MenuSchema {
        version: "0.0.1".to_string(),
        title: "Test Menu".to_string(),
        icon: None,
        items: vec![
            MenuItem::divider(),
            MenuItem {
                label: "First Command".to_string(),
                r#type: MenuItemType::Command,
                command: Some("echo 1".to_string()),
                icon: Some("🚀".to_string()),
                ..Default::default()
            },
            MenuItem::divider(),
            MenuItem {
                label: "Submenu Test".to_string(),
                r#type: MenuItemType::Submenu,
                submenu: Some(Submenu {
                    title: "Sub Title".to_string(),
                    items: vec![MenuItem {
                        label: "Child Action".to_string(),
                        r#type: MenuItemType::Command,
                        command: Some("echo child".to_string()),
                        ..Default::default()
                    }],
                }),
                ..Default::default()
            },
            MenuItem {
                label: "Exit Menu".to_string(),
                r#type: MenuItemType::Exit,
                ..Default::default()
            },
        ],
        extra: Default::default(),
    }
}

#[test]
fn test_menu_skips_dividers_on_navigation() {
    let schema = create_sample_menu();
    let mut view = MenuView::new(
        schema,
        ResolvedThemeStyles::default(),
        true,
        "Status".to_string(),
    );

    // Initial item should skip the leading divider (index 0) and land on index 1
    assert_eq!(view.selected_index(), 1);
    assert_eq!(
        view.current_items()[view.selected_index()].label,
        "First Command"
    );

    // Move down should skip divider (index 2) and land on index 3 (Submenu Test)
    view.move_down();
    assert_eq!(view.selected_index(), 3);
    assert_eq!(
        view.current_items()[view.selected_index()].label,
        "Submenu Test"
    );

    // Move up should skip divider back to index 1
    view.move_up();
    assert_eq!(view.selected_index(), 1);
}

#[test]
fn test_submenu_push_and_pop() {
    let schema = create_sample_menu();
    let mut view = MenuView::new(
        schema,
        ResolvedThemeStyles::default(),
        true,
        "Status".to_string(),
    );

    // Navigate to Submenu Test (index 3)
    view.move_down();
    assert_eq!(view.selected_index(), 3);

    // Press Enter to dive into submenu
    let action = view.handle_key(KeyCode::Enter);
    assert_eq!(action, MenuAction::None);
    assert_eq!(view.current_items().len(), 1);
    assert_eq!(view.current_items()[0].label, "Child Action");

    // Press Esc to return to root menu
    let action = view.handle_key(KeyCode::Esc);
    assert_eq!(action, MenuAction::None);
    assert_eq!(view.current_items().len(), 5);
}

#[test]
fn test_nested_submenu_without_explicit_type() {
    // Invariant: An item with `submenu:` but without `type: submenu` must activate as a submenu
    let yaml = r#"
version: 0.0.1
title: Test Menu
items:
  - Options & Settings:
      submenu:
        title: Options & Settings
        items:
          - '[b]Bashmenu Settings[/b]':
              submenu:
                title: Bashmenu Settings
                items:
                  - Change Theme:
                      type: theme_selector
"#;
    let menu: MenuSchema = serde_saphyr::from_str(yaml).expect("Failed to deserialize menu");
    let mut view = MenuView::new(
        menu,
        ResolvedThemeStyles::default(),
        true,
        "Status".to_string(),
    );

    // Enter "Options & Settings"
    let action = view.handle_key(KeyCode::Enter);
    assert_eq!(action, MenuAction::None);
    assert_eq!(view.current_items().len(), 1);
    assert_eq!(view.current_items()[0].label, "[b]Bashmenu Settings[/b]");

    // Enter "Bashmenu Settings"
    let action2 = view.handle_key(KeyCode::Enter);
    assert_eq!(action2, MenuAction::None);
    assert_eq!(view.current_items().len(), 1);
    assert_eq!(view.current_items()[0].label, "Change Theme");

    // Pop back to Options & Settings
    view.handle_key(KeyCode::Esc);
    assert_eq!(view.current_items()[0].label, "[b]Bashmenu Settings[/b]");

    // Pop back to root
    view.handle_key(KeyCode::Esc);
    assert_eq!(view.current_items()[0].label, "Options & Settings");
}

#[test]
fn test_immediate_mouse_click_activation() {
    let schema = create_sample_menu();
    let mut view = MenuView::new(
        schema,
        ResolvedThemeStyles::default(),
        true,
        "Status".to_string(),
    );

    let area = Rect::new(0, 0, 80, 24);
    // Row 0 = top border, Row 1 = blank, Row 2 = first item (divider), Row 3 = "First Command"
    let mouse = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 10,
        row: 3,
        modifiers: KeyModifiers::NONE,
    };

    let action = view.handle_mouse(mouse, area);
    match action {
        MenuAction::Execute(item) => {
            assert_eq!(item.label, "First Command");
            assert_eq!(item.command, Some("echo 1".to_string()));
        }
        other => panic!(
            "Expected Execute action on immediate MouseDown, got {:?}",
            other
        ),
    }
}

#[test]
fn test_render_into_buffer() {
    let schema = create_sample_menu();
    let mut view = MenuView::new(
        schema,
        ResolvedThemeStyles::default(),
        true,
        "Status".to_string(),
    );

    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);
    view.render(area, &mut buf);

    // Verify title was rendered
    let content = format!("{:?}", buf);
    assert!(content.contains("Test Menu"));
}

#[test]
fn test_menu_priority_over_plugins_rendering() {
    let schema = create_sample_menu();
    let mut view = MenuView::new(
        schema,
        ResolvedThemeStyles::default(),
        true,
        "Status".to_string(),
    );

    view.set_plugin_rows(vec![
        PluginDisplayRow {
            text: "Plugin Row 1".to_string(),
            is_divider: false,
        },
        PluginDisplayRow {
            text: "Plugin Row 2".to_string(),
            is_divider: false,
        },
    ]);

    // Case 1: Large terminal (24 rows) -> space for menu items and plugins
    let area_large = Rect::new(0, 0, 80, 24);
    let mut buf_large = Buffer::empty(area_large);
    view.render(area_large, &mut buf_large);

    let mut found_plugin = false;
    for y in 0..24 {
        let mut line_str = String::new();
        for x in 0..80 {
            line_str.push(buf_large[(x, y)].symbol().chars().next().unwrap_or(' '));
        }
        if line_str.contains("Plugin Row 1") {
            found_plugin = true;
            break;
        }
    }
    assert!(
        found_plugin,
        "Plugin Row 1 should be rendered in large terminal"
    );

    // Case 2: Constrained terminal (6 rows) -> all rows taken by menu/borders, plugins dropped
    let area_small = Rect::new(0, 0, 80, 6);
    let mut buf_small = Buffer::empty(area_small);
    view.render(area_small, &mut buf_small);

    let mut found_plugin_small = false;
    for y in 0..6 {
        let mut line_str = String::new();
        for x in 0..80 {
            line_str.push(buf_small[(x, y)].symbol().chars().next().unwrap_or(' '));
        }
        if line_str.contains("Plugin Row 1") {
            found_plugin_small = true;
            break;
        }
    }
    assert!(
        !found_plugin_small,
        "Plugin should be dropped when terminal height is constrained"
    );
}

#[test]
fn test_function_key_actions() {
    use bashmenu_tui::{ShortcutDispatchResult, ShortcutDispatcher};
    use crossterm::event::KeyEvent;

    let schema = create_sample_menu();
    let cfg = default_shortcuts_cfg();
    let mut dispatcher = ShortcutDispatcher::new(cfg.clone());
    let mut view = MenuView::new(
        schema,
        ResolvedThemeStyles::default(),
        true,
        "Status".to_string(),
    );
    view.set_shortcuts_config(&cfg);

    let mut dispatch = |code: KeyCode, mods: KeyModifiers| -> MenuAction {
        match dispatcher.handle_key(KeyEvent::new(code, mods)) {
            ShortcutDispatchResult::Matched(entry) => entry
                .builtin_macro()
                .and_then(|m| view.action_for_builtin_macro(m))
                .unwrap_or(MenuAction::None),
            _ => MenuAction::None,
        }
    };

    assert_eq!(
        dispatch(KeyCode::F(1), KeyModifiers::NONE),
        MenuAction::Help
    );
    assert_eq!(
        dispatch(KeyCode::F(2), KeyModifiers::NONE),
        MenuAction::ThemeSelector
    );
    assert_eq!(
        dispatch(KeyCode::F(3), KeyModifiers::NONE),
        MenuAction::LaunchEditor
    );
    assert_eq!(
        dispatch(KeyCode::F(4), KeyModifiers::NONE),
        MenuAction::EditMenu
    );
    assert_eq!(
        dispatch(KeyCode::F(5), KeyModifiers::NONE),
        MenuAction::Reload
    );
    assert_eq!(
        dispatch(KeyCode::F(6), KeyModifiers::NONE),
        MenuAction::ToggleShortcuts
    );
    assert_eq!(
        dispatch(KeyCode::F(7), KeyModifiers::NONE),
        MenuAction::ConfigureGutter
    );
    assert_eq!(
        dispatch(KeyCode::F(8), KeyModifiers::NONE),
        MenuAction::LaunchThemeEditor
    );
    assert_eq!(
        dispatch(KeyCode::F(9), KeyModifiers::NONE),
        MenuAction::LaunchShortcutEditor
    );
    assert_eq!(
        dispatch(KeyCode::Char('g'), KeyModifiers::CONTROL),
        MenuAction::ToggleHelpGutter
    );
}

#[test]
fn test_gutter_border_rendering() {
    let schema = create_sample_menu();
    let mut view = MenuView::new(
        schema,
        ResolvedThemeStyles::default(),
        true,
        "user | 100% | 12:00".to_string(),
    );

    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);
    view.render(area, &mut buf);

    // Bottom border is at row 23
    let mut bot_line = String::new();
    for x in 0..80 {
        bot_line.push(buf[(x, 23)].symbol().chars().next().unwrap_or(' '));
    }
    assert!(
        bot_line.starts_with('└'),
        "Bottom border must start with └, got: {}",
        bot_line
    );
    assert!(
        bot_line.ends_with('┘'),
        "Bottom border must end with ┘, got: {}",
        bot_line
    );
    assert!(
        bot_line.contains('┴'),
        "Bottom border must contain bottom tee ┴, got: {}",
        bot_line
    );

    // Gutter top border should be at row 20 or 21 (with 1 or 2 gutter content rows)
    let mut found_gutter_top_border = false;
    for y in 19..23 {
        let mut line_str = String::new();
        for x in 0..80 {
            line_str.push(buf[(x, y)].symbol().chars().next().unwrap_or(' '));
        }
        if line_str.starts_with('├') && line_str.ends_with('┤') && line_str.contains('┬') {
            found_gutter_top_border = true;
            break;
        }
    }
    assert!(
        found_gutter_top_border,
        "Gutter top border (├ ... ┬ ... ┤) must be rendered above gutter content"
    );
}

#[test]
fn test_bbcode_placeholder_and_right_aligned_brackets() {
    let mut schema = create_sample_menu();
    schema.items.push(MenuItem {
        label: "Notes [{notebooks_dir}/notes.yml]".to_string(),
        r#type: MenuItemType::Command,
        ..Default::default()
    });
    schema.items.push(MenuItem {
        label: "Configure Ping Target [{settings.ping_target}]".to_string(),
        r#type: MenuItemType::Command,
        ..Default::default()
    });
    schema.items.push(MenuItem {
        label: "Status Gutter Refresh Rate [[{app.settings.refresh_interval}] seconds]".to_string(),
        r#type: MenuItemType::Command,
        ..Default::default()
    });
    schema.items.push(MenuItem {
        label: "[b]Styled Option[/b] [tag]".to_string(),
        r#type: MenuItemType::Command,
        ..Default::default()
    });

    let mut cfg = BashMenuConfig::default();
    cfg.settings.ping_target = Some("1.1.1.1".to_string());
    cfg.settings.refresh_interval = Some(serde_json::Value::Number(serde_json::Number::from(10)));

    let mut view = MenuView::new(
        schema,
        ResolvedThemeStyles::default(),
        true,
        "Status".to_string(),
    )
    .with_config(cfg);

    view.set_plugin_rows(vec![PluginDisplayRow {
        text: "[b]Alienware[/b] [green]ONLINE[/green]".to_string(),
        is_divider: false,
    }]);

    struct EnvRestore(Option<String>);
    impl Drop for EnvRestore {
        fn drop(&mut self) {
            match &self.0 {
                Some(v) => std::env::set_var("XDG_CONFIG_HOME", v),
                None => std::env::remove_var("XDG_CONFIG_HOME"),
            }
        }
    }
    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _env_guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _restore = EnvRestore(std::env::var("XDG_CONFIG_HOME").ok());
    std::env::set_var("XDG_CONFIG_HOME", "/opt");

    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);
    view.render(area, &mut buf);

    // Verify row with Notes [{notebooks_dir}/notes.yml]
    let mut found_notes_line = false;
    for y in 2..20 {
        let mut line_str = String::new();
        for x in 0..80 {
            line_str.push(buf[(x, y)].symbol().chars().next().unwrap_or(' '));
        }
        if line_str.contains("Notes") {
            // Verify placeholder {notebooks_dir} was expanded (does NOT contain '{notebooks_dir}')
            assert!(
                !line_str.contains("{notebooks_dir}"),
                "Placeholder {{notebooks_dir}} must be expanded in label: {}",
                line_str
            );
            assert!(
                line_str.contains("/opt/bashmenu/notebooks/notes.yml]"),
                "Expanded path must be present in label: {}",
                line_str
            );
            // Verify bracket is right-aligned: ends near right margin (before border at 79)
            let trimmed = line_str.trim_end_matches(['│', ' ']);
            assert!(
                trimmed.ends_with(']'),
                "Square bracket must be right-aligned near the right margin: {}",
                line_str
            );
            found_notes_line = true;
            break;
        }
    }
    assert!(found_notes_line, "Notes line must be rendered");

    // Verify --repo mode expands {notebooks_dir}/notes.yml to {defaults_dir}/notebooks/notes.yml in MenuView
    let prev_mode = bashmenu_core::get_runtime_path_mode();
    bashmenu_core::set_runtime_path_mode(bashmenu_core::RuntimePathMode::Repo {
        dev_dir: std::path::PathBuf::from("/repo/bm"),
    });
    let mut repo_buf = Buffer::empty(area);
    view.render(area, &mut repo_buf);
    let mut found_repo_notes = false;
    for y in 2..20 {
        let mut line_str = String::new();
        for x in 0..80 {
            line_str.push(repo_buf[(x, y)].symbol().chars().next().unwrap_or(' '));
        }
        if line_str.contains("Notes") {
            assert!(
                line_str.contains("/repo/bm/defaults/notebooks/notes.yml]"),
                "Repo mode must expand {{notebooks_dir}} to {{defaults_dir}}/notebooks: {}",
                line_str
            );
            found_repo_notes = true;
            break;
        }
    }
    assert!(
        found_repo_notes,
        "Notes row must be rendered in --repo mode"
    );

    // Verify --local mode expands {notebooks_dir}/notes.yml to <local_dir>/notebooks/notes.yml
    bashmenu_core::set_runtime_path_mode(bashmenu_core::RuntimePathMode::Local {
        config_dir: std::path::PathBuf::from("/tmp/custom"),
    });
    let mut local_buf = Buffer::empty(area);
    view.render(area, &mut local_buf);
    let mut found_local_notes = false;
    for y in 2..20 {
        let mut line_str = String::new();
        for x in 0..80 {
            line_str.push(local_buf[(x, y)].symbol().chars().next().unwrap_or(' '));
        }
        if line_str.contains("Notes") {
            assert!(
                line_str.contains("/tmp/custom/notebooks/notes.yml]"),
                "Local mode must expand {{notebooks_dir}} to <cwd>/notebooks: {}",
                line_str
            );
            found_local_notes = true;
            break;
        }
    }
    assert!(
        found_local_notes,
        "Notes row must be rendered in --local mode"
    );
    bashmenu_core::set_runtime_path_mode(prev_mode);

    // Verify Configure Ping Target [{settings.ping_target}] was expanded to [1.1.1.1]
    let mut found_ping_line = false;
    for y in 2..20 {
        let mut line_str = String::new();
        for x in 0..80 {
            line_str.push(buf[(x, y)].symbol().chars().next().unwrap_or(' '));
        }
        if line_str.contains("Configure Ping Target") {
            assert!(
                !line_str.contains("{settings.ping_target}"),
                "Placeholder {{settings.ping_target}} must be expanded in label: {}",
                line_str
            );
            assert!(
                line_str.contains("[1.1.1.1]"),
                "Expanded ping target must be present in label: {}",
                line_str
            );
            found_ping_line = true;
            break;
        }
    }
    assert!(
        found_ping_line,
        "Configure Ping Target line must be rendered"
    );

    // Verify Status Gutter Refresh Rate [[{app.settings.refresh_interval}] seconds]
    let mut found_refresh_line = false;
    for y in 2..20 {
        let mut line_str = String::new();
        for x in 0..80 {
            line_str.push(buf[(x, y)].symbol().chars().next().unwrap_or(' '));
        }
        if line_str.contains("Status Gutter Refresh Rate") {
            assert!(
                !line_str.contains("{app.settings.refresh_interval}"),
                "Placeholder {{app.settings.refresh_interval}} must be expanded: {}",
                line_str
            );
            assert!(
                line_str.contains("[[10] seconds]"),
                "Expanded refresh interval must be present: {}",
                line_str
            );
            found_refresh_line = true;
            break;
        }
    }
    assert!(
        found_refresh_line,
        "Status Gutter Refresh Rate line must be rendered"
    );

    // Verify BBCode in plugin row: raw tags [b], [/b], [green], [/green] stripped, content rendered
    let mut found_plugin_line = false;
    for y in 2..22 {
        let mut line_str = String::new();
        for x in 0..80 {
            line_str.push(buf[(x, y)].symbol().chars().next().unwrap_or(' '));
        }
        if line_str.contains("Alienware") {
            assert!(
                !line_str.contains("[b]") && !line_str.contains("[green]"),
                "BBCode tags must be parsed and stripped from display: {}",
                line_str
            );
            assert!(
                line_str.contains("ONLINE"),
                "Plugin text must be present: {}",
                line_str
            );
            found_plugin_line = true;
            break;
        }
    }
    assert!(found_plugin_line, "Plugin row must be rendered");
}

#[test]
fn test_menu_highlight_bar_unbroken_full_width() {
    let schema = create_sample_menu();
    let styles = ResolvedThemeStyles {
        background: Color::Indexed(235),
        highlight: ratatui::style::Style::default()
            .fg(Color::Black)
            .bg(Color::Cyan)
            .add_modifier(ratatui::style::Modifier::BOLD),
        shortcut_key: ratatui::style::Style::default()
            .fg(Color::Yellow)
            .add_modifier(ratatui::style::Modifier::BOLD),
        ..Default::default()
    };

    let mut view = MenuView::new(schema, styles, true, "Status".to_string());

    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);
    view.render(area, &mut buf);

    // In create_sample_menu(), item 0 is a divider, so item 1 ("First Command") is the selected active item at row 3
    let row_y = 3;
    let inner_x = 3;
    let avail_w = 80 - 6; // 74

    // 1. Margins outside inner_x must not have highlight background
    assert_ne!(
        buf[(1, row_y)].bg,
        Color::Cyan,
        "Left margin must not have highlight bg"
    );
    assert_ne!(
        buf[(2, row_y)].bg,
        Color::Cyan,
        "Left margin must not have highlight bg"
    );
    assert_ne!(
        buf[(77, row_y)].bg,
        Color::Cyan,
        "Right margin must not have highlight bg"
    );
    assert_ne!(
        buf[(78, row_y)].bg,
        Color::Cyan,
        "Right margin must not have highlight bg"
    );

    // 2. The highlight bar must extend entirely across inner_x to inner_x + avail_w (unbroken)
    for x in inner_x..(inner_x + avail_w) {
        assert_eq!(
            buf[(x, row_y)].bg,
            Color::Cyan,
            "Cell at x={} on active row must have highlight background (unbroken full-width highlight bar)",
            x
        );
    }

    // 3. Specifically verify shortcut keys (e.g. x=9..11, "1. ") are highlighted and not broken
    assert_eq!(
        buf[(9, row_y)].bg,
        Color::Cyan,
        "Shortcut key number '1' must be highlighted"
    );
    assert_eq!(
        buf[(9, row_y)].fg,
        Color::Black,
        "Shortcut key on active item must adopt Highlight Text Color"
    );
    assert_eq!(
        buf[(10, row_y)].bg,
        Color::Cyan,
        "Shortcut key dot '.' must be highlighted"
    );
    assert_eq!(
        buf[(10, row_y)].fg,
        Color::Black,
        "Shortcut key dot on active item must adopt Highlight Text Color"
    );
    assert_eq!(
        buf[(11, row_y)].bg,
        Color::Cyan,
        "Shortcut key space ' ' must be highlighted"
    );

    // 4. Verify padding cells all the way to right margin are highlighted
    assert_eq!(
        buf[(inner_x + avail_w - 1, row_y)].bg,
        Color::Cyan,
        "Last cell within right margin must be highlighted"
    );
}

#[test]
fn test_notebook_menu_interaction() {
    let schema = MenuSchema {
        version: "0.0.1".to_string(),
        title: "Main".to_string(),
        icon: None,
        items: vec![
            MenuItem::divider(),
            MenuItem {
                label: "Notes [notes.yml]".to_string(),
                r#type: MenuItemType::Notebook,
                file: Some("/path/to/notes.yml".to_string()),
                ..Default::default()
            },
        ],
        extra: Default::default(),
    };

    let mut view = MenuView::new(
        schema,
        ResolvedThemeStyles::default(),
        true,
        "Status".to_string(),
    );

    // Initial item is Notes
    assert_eq!(view.selected_index(), 1);

    // Press Enter to activate notebook
    let action = view.handle_key(KeyCode::Enter);
    match action {
        MenuAction::OpenNotebook(item) => {
            assert_eq!(item.r#type, MenuItemType::Notebook);
            assert_eq!(item.file.as_deref(), Some("/path/to/notes.yml"));
        }
        other => panic!("Expected OpenNotebook, got {:?}", other),
    }

    // Simulate pushing the notebook submenu
    let notebook_items = vec![
        MenuItem::divider(),
        MenuItem {
            label: "TODO".to_string(),
            r#type: MenuItemType::NotebookNote,
            file: Some("/path/to/notes.yml".to_string()),
            action: Some("TODO".to_string()),
            ..Default::default()
        },
        MenuItem::divider(),
        MenuItem {
            label: "Back".to_string(),
            r#type: MenuItemType::Back,
            ..Default::default()
        },
    ];
    view.push_notebook(
        "Notes".to_string(),
        notebook_items,
        "/path/to/notes.yml".to_string(),
    );

    assert!(view.is_current_notebook());
    assert_eq!(view.current_notebook_file(), Some("/path/to/notes.yml"));
    assert_eq!(view.selected_index(), 1); // Landed on "TODO"

    // Press Enter on note to view it
    let action = view.handle_key(KeyCode::Enter);
    assert_eq!(
        action,
        MenuAction::ViewNote {
            filepath: "/path/to/notes.yml".to_string(),
            note_title: "TODO".to_string(),
        }
    );

    // Press Insert or Alt+N for new note
    let action = view.handle_key(KeyCode::Insert);
    assert_eq!(
        action,
        MenuAction::NewNote("/path/to/notes.yml".to_string())
    );
    let action = view.handle_key_with_modifiers(KeyCode::Char('n'), KeyModifiers::ALT);
    assert_eq!(
        action,
        MenuAction::NewNote("/path/to/notes.yml".to_string())
    );

    // Press Alt+M to rename
    let action = view.handle_key_with_modifiers(KeyCode::Char('m'), KeyModifiers::ALT);
    assert_eq!(action, MenuAction::RenameNote("TODO".to_string()));

    // Press Delete or Alt+D to delete
    let action = view.handle_key(KeyCode::Delete);
    assert_eq!(action, MenuAction::DeleteNote("TODO".to_string()));
    let action = view.handle_key_with_modifiers(KeyCode::Char('d'), KeyModifiers::ALT);
    assert_eq!(action, MenuAction::DeleteNote("TODO".to_string()));

    // Press Esc to exit notebook
    let action = view.handle_key(KeyCode::Esc);
    assert_eq!(action, MenuAction::None);
    assert!(!view.is_current_notebook());
}

#[test]
fn test_gutter_mouse_click_actions() {
    let schema = create_sample_menu();
    let styles = ResolvedThemeStyles::default();
    let mut view = MenuView::new(schema, styles, false, "Status".to_string());
    view.set_shortcuts_config(&default_shortcuts_cfg());

    let area = Rect::new(0, 0, 100, 24);

    // Click in gutter area (row 22, col across gutter)
    // Find the column where [F1]: Help is placed
    // With 100 width, left_gutter_w = (100 - 11) / 2 = 44
    let mut found_f1 = false;
    for r in 20..24 {
        for c in 3..45 {
            let mouse = MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: c,
                row: r,
                modifiers: KeyModifiers::empty(),
            };
            let action = view.handle_mouse(mouse, area);
            if action == MenuAction::Help {
                found_f1 = true;
                break;
            }
        }
        if found_f1 {
            break;
        }
    }
    assert!(
        found_f1,
        "Expected clicking on [F1]: Help in gutter to return MenuAction::Help"
    );

    // Verify clicking on [F9]: ShortcutEdit in standard gutter (120 cols) returns MenuAction::LaunchShortcutEditor
    let std_click_area = Rect::new(0, 0, 120, 24);
    let mut found_f9_std = false;
    for r in 20..24 {
        for c in 3..std_click_area.width {
            let mouse = MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: c,
                row: r,
                modifiers: KeyModifiers::empty(),
            };
            let action = view.handle_mouse(mouse, std_click_area);
            if action == MenuAction::LaunchShortcutEditor {
                found_f9_std = true;
                break;
            }
        }
        if found_f9_std {
            break;
        }
    }
    assert!(
        found_f9_std,
        "Expected clicking on [F9]: ShortcutEdit in standard gutter (120 cols) to return MenuAction::LaunchShortcutEditor"
    );

    // Verify clicking on [F9]: ShortcutEdit in wide gutter returns MenuAction::LaunchShortcutEditor
    let wide_area = Rect::new(0, 0, 200, 24);
    let mut found_f9 = false;
    for r in 20..24 {
        for c in 3..wide_area.width {
            let mouse = MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: c,
                row: r,
                modifiers: KeyModifiers::empty(),
            };
            let action = view.handle_mouse(mouse, wide_area);
            if action == MenuAction::LaunchShortcutEditor {
                found_f9 = true;
                break;
            }
        }
        if found_f9 {
            break;
        }
    }
    assert!(
        found_f9,
        "Expected clicking on [F9]: ShortcutEdit in gutter to return MenuAction::LaunchShortcutEditor"
    );
}

#[test]
fn test_help_gutter_text_contains_f9_and_omits_direct() {
    let schema = create_sample_menu();
    let mut view = MenuView::new(
        schema,
        ResolvedThemeStyles::default(),
        true,
        "Status".to_string(),
    );
    view.set_shortcuts_config(&default_shortcuts_cfg());

    let area = Rect::new(0, 0, 200, 24);
    let mut buf = Buffer::empty(area);
    view.render(area, &mut buf);

    // Collect all text from gutter rows (rows 20 to 23)
    let mut gutter_text = String::new();
    for y in 0..24 {
        let mut line = String::new();
        for x in 0..200 {
            line.push(buf[(x, y)].symbol().chars().next().unwrap_or(' '));
        }
        gutter_text.push_str(&line);
    }

    assert!(
        !gutter_text.contains("[0-9/a-z]: Direct"),
        "Help gutter must NOT contain '[0-9/a-z]: Direct'"
    );
    assert!(
        !gutter_text.contains("[UP/DN]: Nav"),
        "Help gutter must NOT contain '[UP/DN]: Nav'"
    );
    assert!(
        gutter_text.contains("[F9]: ShortcutEdit"),
        "Help gutter must contain '[F9]: ShortcutEdit'"
    );

    // Also verify at standard terminal width 120 and check strictly ascending F-key order
    let std_area = Rect::new(0, 0, 120, 24);
    let mut std_buf = Buffer::empty(std_area);
    view.render(std_area, &mut std_buf);
    let mut std_text = String::new();
    for y in 0..24 {
        let mut line = String::new();
        for x in 0..120 {
            line.push(std_buf[(x, y)].symbol().chars().next().unwrap_or(' '));
        }
        std_text.push_str(&line);
    }
    assert!(
        !std_text.contains("[UP/DN]: Nav"),
        "Standard width help gutter must NOT contain '[UP/DN]: Nav'"
    );
    assert!(
        std_text.contains("[F9]: ShortcutEdit"),
        "Terminal width (120 cols) help gutter must contain '[F9]: ShortcutEdit'"
    );

    // Verify F-keys appear in strictly ascending numerical order (F1 to F12)
    let pos_f1 = std_text.find("[F1]: Help").expect("F1 must exist");
    let pos_f2 = std_text.find("[F2]: Themes").expect("F2 must exist");
    let pos_f3 = std_text.find("[F3]: Editor").expect("F3 must exist");
    let pos_f4 = std_text.find("[F4]: Edit").expect("F4 must exist");
    let pos_f5 = std_text.find("[F5]: Refresh").expect("F5 must exist");
    let pos_f6 = std_text.find("[F6]: Keys").expect("F6 must exist");
    let pos_f7 = std_text.find("[F7]: Gutter").expect("F7 must exist");
    let pos_f8 = std_text.find("[F8]: ThemeEdit").expect("F8 must exist");
    let pos_f9 = std_text.find("[F9]: ShortcutEdit").expect("F9 must exist");
    assert!(
        pos_f1 < pos_f2
            && pos_f2 < pos_f3
            && pos_f3 < pos_f4
            && pos_f4 < pos_f5
            && pos_f5 < pos_f6
            && pos_f6 < pos_f7
            && pos_f7 < pos_f8
            && pos_f8 < pos_f9,
        "Function keys in help gutter must be in strictly ascending numerical order (F1 to F12)"
    );
}

#[test]
fn test_menu_marquee_scrolling_and_reset() {
    let schema = MenuSchema {
        version: "0.0.1".to_string(),
        title: "Marquee Menu".to_string(),
        icon: None,
        items: vec![
            MenuItem {
                label: "Super Long Menu Item Label Exceeding Available Width".to_string(),
                r#type: MenuItemType::Command,
                command: Some("echo 1".to_string()),
                ..Default::default()
            },
            MenuItem {
                label: "Short Item".to_string(),
                r#type: MenuItemType::Command,
                command: Some("echo 2".to_string()),
                ..Default::default()
            },
        ],
        extra: Default::default(),
    };

    let styles = ResolvedThemeStyles::default();
    let mut view = MenuView::new(schema, styles, false, String::new());

    let area = Rect::new(0, 0, 45, 15);
    let mut buf = Buffer::empty(area);

    // Initial render (pause period, offset = 0)
    view.render(area, &mut buf);
    let row_str_0: String = (0..area.width)
        .map(|x| buf[(x, 2)].symbol().to_string())
        .collect();
    assert!(row_str_0.contains("Super Long"));

    // Tick 4 times (pause ticks)
    for _ in 0..4 {
        assert!(!view.tick_marquee());
    }

    // Next tick advances offset
    assert!(view.tick_marquee());
    let mut buf2 = Buffer::empty(area);
    view.render(area, &mut buf2);
    let row_str_1: String = (0..area.width)
        .map(|x| buf2[(x, 2)].symbol().to_string())
        .collect();
    assert_ne!(row_str_0, row_str_1);

    // Navigation down resets marquee
    view.move_down();
    assert_eq!(view.selected_index(), 1);

    // Navigate back up resets marquee to offset 0
    view.move_up();
    assert_eq!(view.selected_index(), 0);
    let mut buf3 = Buffer::empty(area);
    view.render(area, &mut buf3);
    let row_str_reset: String = (0..area.width)
        .map(|x| buf3[(x, 2)].symbol().to_string())
        .collect();
    assert_eq!(row_str_0, row_str_reset);
}

#[test]
fn test_menu_plugin_rows_and_title_marquee_when_exceeding_width() {
    use bashmenu_core::PluginDisplayRow;

    let schema = MenuSchema {
        version: "0.0.1".to_string(),
        title: "A Very Extremely Long Menu Title That Exceeds Window Width".to_string(),
        icon: None,
        items: vec![MenuItem {
            label: "Item 1".to_string(),
            r#type: MenuItemType::Command,
            command: Some("echo 1".to_string()),
            ..Default::default()
        }],
        extra: Default::default(),
    };

    let styles = ResolvedThemeStyles::default();
    let mut view = MenuView::new(schema, styles, false, String::new());
    view.set_shortcuts_config(&default_shortcuts_cfg());
    view.set_plugin_rows(vec![PluginDisplayRow {
        text: "Long plugin output row that exceeds the available menu viewport width".to_string(),
        is_divider: false,
    }]);

    let area = Rect::new(0, 0, 40, 15);
    let mut buf0 = Buffer::empty(area);
    view.render(area, &mut buf0);

    // Initial render at offset 0
    let title_line_0: String = (0..area.width)
        .map(|x| buf0[(x, 0)].symbol().to_string())
        .collect();
    // #plugins has border="theme" (top y=8, content y=9, bottom y=10)
    let plugin_line_0: String = (0..area.width)
        .map(|x| buf0[(x, 9)].symbol().to_string())
        .collect();

    // Advance marquee past pause ticks
    for _ in 0..4 {
        assert!(!view.tick_marquee());
    }
    assert!(view.tick_marquee());

    let mut buf1 = Buffer::empty(area);
    view.render(area, &mut buf1);

    let title_line_1: String = (0..area.width)
        .map(|x| buf1[(x, 0)].symbol().to_string())
        .collect();
    let plugin_line_1: String = (0..area.width)
        .map(|x| buf1[(x, 9)].symbol().to_string())
        .collect();

    // The overflowing title and plugin lines must have marqueed
    assert_ne!(title_line_0, title_line_1);
    assert_ne!(plugin_line_0, plugin_line_1);
}

#[test]
fn test_toast_rack_rendering_and_interaction() {
    use bashmenu_core::{ToastNotification, ToastSeverity};
    use bashmenu_tui::ToastRack;

    let mut rack = ToastRack::new();
    rack.add(ToastNotification {
        message: "Operation completed successfully".to_string(),
        title: Some("Success".to_string()),
        severity: ToastSeverity::Information,
        timeout_secs: 3.0,
    });

    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);
    let styles = ResolvedThemeStyles::default();

    rack.render(area, &styles, &mut buf);

    // Verify buffer has the indicator character '▌'
    let mut found_bar = false;
    for y in 0..area.height {
        for x in 0..area.width {
            if buf[(x, y)].symbol() == "▌" {
                found_bar = true;
                break;
            }
        }
        if found_bar {
            break;
        }
    }
    assert!(
        found_bar,
        "Expected toast left indicator bar '▌' to be rendered"
    );

    // Click inside toast to dismiss
    assert_eq!(rack.len(), 1);
    let col = area.width - 10;
    let row = area.height - 4;
    assert!(rack.handle_mouse(col, row));
    assert_eq!(rack.len(), 0);
}

#[test]
fn test_menu_selected_path_and_title_chain() {
    let schema = create_sample_menu();
    let mut view = MenuView::new(
        schema,
        ResolvedThemeStyles::default(),
        true,
        "Status".to_string(),
    );

    // Initial item is "First Command" at index 1
    assert_eq!(view.selected_index(), 1);
    assert_eq!(view.selected_path(), vec![1]);
    assert_eq!(view.active_title_chain(), vec!["First Command"]);
    assert_eq!(view.selected_item().unwrap().label, "First Command");

    // Navigate to Submenu Test (index 3) and enter it
    view.handle_key(KeyCode::Down);
    assert_eq!(view.selected_index(), 3);
    assert_eq!(view.selected_path(), vec![3]);
    assert_eq!(view.active_title_chain(), vec!["Submenu Test"]);

    // Enter submenu
    view.handle_key(KeyCode::Enter);
    // Now inside submenu, first child is "Child Action" at index 0
    assert_eq!(view.selected_index(), 0);
    assert_eq!(view.selected_path(), vec![3, 0]);
    assert_eq!(
        view.active_title_chain(),
        vec!["Submenu Test", "Child Action"]
    );
    assert_eq!(view.selected_item().unwrap().label, "Child Action");
}

#[test]
fn test_status_gutter_precedence_and_date_time_retention() {
    let schema = create_sample_menu();
    // Status template typical in bashmenu: user, host, battery, date/time
    let status_line = "andrew | thinkpad | 98% | 2026-11-06 20:10:00".to_string();
    let mut view = MenuView::new(schema, ResolvedThemeStyles::default(), true, status_line);

    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);
    view.render(area, &mut buf);

    // Scan gutter rows (bottom rows above bottom border: 21, 22)
    let mut found_date_time = false;
    for y in 20..23 {
        let mut row_str = String::new();
        for x in 0..80 {
            row_str.push(buf[(x, y)].symbol().chars().next().unwrap_or(' '));
        }
        if row_str.contains("2026-11-06") || row_str.contains("20:10:00") {
            found_date_time = true;
            break;
        }
    }
    assert!(
        found_date_time,
        "Status gutter must retain date/time tokens rather than dropping them"
    );
}

#[test]
fn test_menu_level_titles_and_paging() {
    let schema = create_sample_menu();
    let mut view = MenuView::new(
        schema,
        ResolvedThemeStyles::default(),
        true,
        "Status".to_string(),
    );

    assert_eq!(view.menu_level_titles(), vec!["Test Menu".to_string()]);
    assert_eq!(view.stack_depth(), 1);

    // Navigate to Submenu Test (index 3) and enter it
    view.handle_key(KeyCode::Down);
    assert_eq!(view.selected_index(), 3);
    view.handle_key(KeyCode::Enter);

    assert_eq!(
        view.menu_level_titles(),
        vec!["Test Menu".to_string(), "Sub Title".to_string()]
    );
    assert_eq!(view.stack_depth(), 2);

    // Return back to parent menu
    view.handle_key(KeyCode::Esc);
    assert_eq!(view.menu_level_titles(), vec!["Test Menu".to_string()]);
    assert_eq!(view.stack_depth(), 1);

    // Paging
    view.handle_key(KeyCode::PageDown);
    assert_eq!(view.selected_index(), 4);
    view.handle_key(KeyCode::PageUp);
    assert_eq!(view.selected_index(), 1);
}

#[test]
fn test_gutter_hover_expansion_and_collapse() {
    let schema = create_sample_menu();
    let styles = ResolvedThemeStyles::default();
    let mut view = MenuView::new(schema, styles, false, "Status".to_string());
    view.set_shortcuts_config(&default_shortcuts_cfg());
    // Use short duration for test speed
    view.gutter_hover =
        bashmenu_tui::HelpGutterHover::with_duration(std::time::Duration::from_millis(50));

    let area = Rect::new(0, 0, 80, 24);
    assert!(view.has_hidden_help_text(area));

    // Initially not expanded
    assert!(!view.gutter_hover.is_expanded());

    // Mouse enters the help gutter (e.g. col 10, row 22)
    assert!(view.is_over_help_gutter(10, 22, area));
    let redraw = view.handle_mouse_move(10, 22, area);
    assert!(!redraw);
    assert!(!view.gutter_hover.is_expanded());

    // Hover timeout not met yet
    assert!(!view.check_hover_timeout(area));

    // Wait 60ms for hover duration to expire
    std::thread::sleep(std::time::Duration::from_millis(60));
    let expanded = view.check_hover_timeout(area);
    assert!(expanded);
    assert!(view.gutter_hover.is_expanded());

    // Render with expansion: buffer should have 3 gutter rows
    let mut buf = Buffer::empty(area);
    view.render(area, &mut buf);

    // Mouse moves: gutter tooltip collapses immediately
    let collapsed = view.handle_mouse_move(15, 22, area);
    assert!(collapsed);
    assert!(!view.gutter_hover.is_expanded());
}

#[test]
fn test_gutter_custom_shortcuts_from_manager() {
    use bashmenu_core::{MenuItemType, ShortcutEntry};
    let schema = create_sample_menu();
    let styles = ResolvedThemeStyles::default();
    let mut view = MenuView::new(schema, styles, false, "Status".to_string());

    let custom_sc = ShortcutEntry {
        key: "F10".to_string(),
        description: "Backup Files".to_string(),
        r#type: MenuItemType::Command,
        action: Some("echo backup".to_string()),
        ..Default::default()
    };
    view.set_shortcuts(vec![custom_sc.clone()]);

    let tokens = view.get_help_tokens();
    assert!(tokens
        .iter()
        .any(|t| t.contains("[F10]") && t.contains("Backup Files")));

    // When clicked, custom shortcut returns MenuAction::Execute
    let area = Rect::new(0, 0, 160, 24);
    let mut found = false;
    for r in 20..24 {
        for c in 0..160 {
            let mouse = MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: c,
                row: r,
                modifiers: KeyModifiers::empty(),
            };
            let action = view.handle_mouse(mouse, area);
            if let MenuAction::Execute(item) = action {
                if item.action.as_deref() == Some("echo backup") {
                    found = true;
                    break;
                }
            }
        }
        if found {
            break;
        }
    }
    assert!(
        found,
        "Clicking custom shortcut in gutter should execute it"
    );
}

#[test]
fn test_gutter_hover_zero_delay_instant_expansion() {
    let schema = create_sample_menu();
    let styles = ResolvedThemeStyles::default();
    let mut view = MenuView::new(schema, styles, false, "Status".to_string());
    view.set_shortcuts_config(&default_shortcuts_cfg());
    view.gutter_hover
        .set_duration(std::time::Duration::from_millis(0));

    let area = Rect::new(0, 0, 80, 24);
    assert!(view.has_hidden_help_text(area));
    assert!(!view.gutter_hover.is_expanded());

    // With 0 duration, moving mouse into gutter immediately expands it
    let redraw = view.handle_mouse_move(10, 22, area);
    assert!(redraw);
    assert!(view.gutter_hover.is_expanded());
}

#[test]
fn test_help_gutter_expansion_decouples_status_border_and_covers_plugins() {
    use bashmenu_core::{MenuItemType, PluginDisplayRow, ShortcutEntry};

    let schema = create_sample_menu();
    let styles = ResolvedThemeStyles::default();
    let mut view = MenuView::new(schema, styles, false, "StatusInfo | ExtraStat".to_string());

    // Add a plugin row
    view.set_plugin_rows(vec![PluginDisplayRow {
        text: "Weather: 72F Sunny".to_string(),
        is_divider: false,
    }]);

    // Add multiple shortcuts on top of defaults so help gutter needs >= 3 rows
    let mut custom_shortcuts = default_shortcuts_cfg().shortcuts;
    custom_shortcuts.extend(vec![
        ShortcutEntry {
            key: "F10".to_string(),
            description: "Backup Files".to_string(),
            r#type: MenuItemType::Command,
            action: Some("echo backup".to_string()),
            ..Default::default()
        },
        ShortcutEntry {
            key: "F12".to_string(),
            description: "System Info".to_string(),
            r#type: MenuItemType::Command,
            action: Some("echo sys".to_string()),
            ..Default::default()
        },
    ]);
    view.set_shortcuts(custom_shortcuts);

    let area = Rect::new(0, 0, 80, 24);

    // 1. Render normal (unexpanded) view
    let mut buf_normal = Buffer::empty(area);
    view.render(area, &mut buf_normal);

    // 2. Expand help gutter
    view.gutter_hover
        .set_duration(std::time::Duration::from_millis(0));
    assert!(view.has_hidden_help_text(area));
    view.handle_mouse_move(10, 22, area);
    assert!(view.gutter_hover.is_expanded());

    let mut buf_expanded = Buffer::empty(area);
    view.render(area, &mut buf_expanded);

    // Find separator column on normal status gutter border (row 20)
    let normal_gutter_border_y = 20;
    let mut sep_col = None;
    for x in 0..80 {
        if buf_normal[(x, normal_gutter_border_y)].symbol() == "┬" {
            sep_col = Some(x);
            break;
        }
    }
    let sep_x = sep_col.expect("Gutter separator tee must exist on normal status border");

    // A) The status gutter border on row 20 on the right side (from sep_x + 1 to 79) did NOT move!
    for x in (sep_x + 1)..80 {
        assert_eq!(
            buf_expanded[(x, normal_gutter_border_y)].symbol(),
            buf_normal[(x, normal_gutter_border_y)].symbol(),
            "Status gutter border at col {} must be identical across normal and expanded states",
            x
        );
    }

    // At the separator column on row 20, normal has top tee, expanded has left tee connecting status border
    assert_eq!(buf_normal[(sep_x, normal_gutter_border_y)].symbol(), "┬");
    assert_eq!(buf_expanded[(sep_x, normal_gutter_border_y)].symbol(), "├");

    // B) The status gutter content rows (21 and 22) on the right side did NOT move!
    for x in (sep_x + 1)..79 {
        assert_eq!(
            buf_expanded[(x, 21)].symbol(),
            buf_normal[(x, 21)].symbol(),
            "Status gutter content at row 21, col {} must be identical",
            x
        );
        assert_eq!(
            buf_expanded[(x, 22)].symbol(),
            buf_normal[(x, 22)].symbol(),
            "Status gutter content at row 22, col {} must be identical",
            x
        );
    }

    // C) The help gutter expanded upwards on the left side:
    // Find expanded help top border capping at sep_x with corner glyph (<= row 19, below menu items)
    let help_border_y = (6..20)
        .find(|&y| buf_expanded[(0, y)].symbol() == "├" && buf_expanded[(sep_x, y)].symbol() == "┐")
        .expect("Expanded help top border (├ ... ┐) must be rendered above normal gutter");
    assert!(
        help_border_y <= 19,
        "Help top border row {} must expand upward above row 20",
        help_border_y
    );

    // D) Menu items (rows 2..5) must not be overwritten
    let mut menu_row_found = false;
    for y in 2..10 {
        let mut row_str = String::new();
        for x in 0..80 {
            row_str.push(buf_expanded[(x, y)].symbol().chars().next().unwrap_or(' '));
        }
        if row_str.contains("First Command") {
            menu_row_found = true;
            break;
        }
    }
    assert!(menu_row_found, "Menu items must remain intact and visible");
}

#[test]
fn test_ctrl_g_toggles_help_gutter_expansion() {
    use bashmenu_core::{MenuItemType, ShortcutEntry};

    let schema = create_sample_menu();
    let styles = ResolvedThemeStyles::default();
    let mut view = MenuView::new(schema, styles, false, "StatusInfo".to_string());

    // Add extra shortcuts on top of defaults so help gutter has hidden lines at width 80
    let mut all_sc = default_shortcuts_cfg().shortcuts;
    all_sc.extend(vec![
        ShortcutEntry {
            key: "F10".to_string(),
            description: "Backup Files".to_string(),
            r#type: MenuItemType::Command,
            action: Some("echo backup".to_string()),
            ..Default::default()
        },
        ShortcutEntry {
            key: "F12".to_string(),
            description: "System Info".to_string(),
            r#type: MenuItemType::Command,
            action: Some("echo sys".to_string()),
            ..Default::default()
        },
    ]);
    view.set_shortcuts(all_sc);

    let area = Rect::new(0, 0, 80, 24);
    assert!(view.has_hidden_help_text(area));
    assert!(!view.gutter_hover.is_expanded());

    // Toggle on via toggle_help_gutter (simulating Ctrl+G) without mouse hover or plugins
    assert!(view.toggle_help_gutter(area));
    assert!(view.gutter_hover.is_expanded());

    let mut buf_expanded = Buffer::empty(area);
    view.render(area, &mut buf_expanded);
    let mut expanded_text = String::new();
    for y in 0..24 {
        for x in 0..80 {
            expanded_text.push(buf_expanded[(x, y)].symbol().chars().next().unwrap_or(' '));
        }
    }
    assert!(
        expanded_text.contains("[F12]: System Info"),
        "Expanded help gutter via Ctrl+G must reveal hidden F12 shortcut"
    );

    // Second toggle collapses immediately
    assert!(view.toggle_help_gutter(area));
    assert!(!view.gutter_hover.is_expanded());

    // Expand again, then collapse via any normal key interaction
    assert!(view.toggle_help_gutter(area));
    assert!(view.gutter_hover.is_expanded());
    view.handle_key(KeyCode::Down);
    assert!(!view.gutter_hover.is_expanded());
}

#[test]
fn test_framed_toast_style_rendering() {
    use bashmenu_core::{ToastNotification, ToastSeverity, ToastStyle};
    use bashmenu_tui::ToastRack;

    let area = Rect::new(0, 0, 80, 24);
    let mut styles = ResolvedThemeStyles {
        toast_info: Color::Rgb(10, 200, 30),
        toast_warning: Color::Rgb(220, 180, 20),
        toast_error: Color::Rgb(210, 40, 40),
        toast_style: ToastStyle::Framed,
        ..Default::default()
    };

    let mut rack = ToastRack::new();
    rack.add(ToastNotification {
        title: None,
        message: "Disk space low".to_string(),
        severity: ToastSeverity::Warning,
        timeout_secs: 5.0,
    });

    let mut buf = Buffer::empty(area);
    rack.render(area, &styles, &mut buf);

    // Locate the framed toast rectangle by finding corners `╓` and `┘` in buffer
    let mut warn_tl = None;
    let mut warn_br = None;
    for y in 0..area.height {
        for x in 0..area.width {
            let sym = buf[(x, y)].symbol();
            if sym == "╓" {
                warn_tl = Some((x, y));
            } else if sym == "┘" {
                warn_br = Some((x, y));
            }
        }
    }
    let (tl_x, tl_y) = warn_tl.expect("framed warning toast should render top-left '╓'");
    let (br_x, br_y) = warn_br.expect("framed warning toast should render bottom-right '┘'");
    let warn_rect = Rect::new(tl_x, tl_y, br_x - tl_x + 1, br_y - tl_y + 1);
    assert_eq!(
        warn_rect.height, 4,
        "framed toast needs 4 rows with title + 1-line body (no extra blank padding rows)"
    );

    let right_x = warn_rect.x + warn_rect.width - 1;
    // Top border: ╓───┐
    assert_eq!(buf[(warn_rect.x, warn_rect.y)].symbol(), "╓");
    assert_eq!(buf[(warn_rect.x + 1, warn_rect.y)].symbol(), "─");
    assert_eq!(buf[(right_x, warn_rect.y)].symbol(), "┐");
    // Title row: ║ Warning ... │ (1-char left margin)
    assert_eq!(buf[(warn_rect.x, warn_rect.y + 1)].symbol(), "║");
    assert_eq!(buf[(warn_rect.x + 1, warn_rect.y + 1)].symbol(), " ");
    assert_eq!(buf[(warn_rect.x + 2, warn_rect.y + 1)].symbol(), "W");
    assert_eq!(buf[(right_x - 1, warn_rect.y + 1)].symbol(), " ");
    assert_eq!(buf[(right_x, warn_rect.y + 1)].symbol(), "│");
    // Body row: ║ Disk space low ... │
    assert_eq!(buf[(warn_rect.x, warn_rect.y + 2)].symbol(), "║");
    assert_eq!(buf[(warn_rect.x + 1, warn_rect.y + 2)].symbol(), " ");
    assert_eq!(buf[(warn_rect.x + 2, warn_rect.y + 2)].symbol(), "D");
    assert_eq!(buf[(right_x - 1, warn_rect.y + 2)].symbol(), " ");
    assert_eq!(buf[(right_x, warn_rect.y + 2)].symbol(), "│");
    // Bottom border: ╙───┘
    assert_eq!(buf[(warn_rect.x, warn_rect.y + 3)].symbol(), "╙");
    assert_eq!(buf[(warn_rect.x + 1, warn_rect.y + 3)].symbol(), "─");
    assert_eq!(buf[(right_x, warn_rect.y + 3)].symbol(), "┘");

    // All borders use severity accent color
    for &(cx, cy) in &[
        (warn_rect.x, warn_rect.y),
        (warn_rect.x + 1, warn_rect.y),
        (right_x, warn_rect.y),
        (warn_rect.x, warn_rect.y + 1),
        (right_x, warn_rect.y + 1),
        (warn_rect.x, warn_rect.y + 3),
        (right_x, warn_rect.y + 3),
    ] {
        assert_eq!(buf[(cx, cy)].fg, styles.toast_warning);
    }

    // Verify Bar style retains classic 4-row height
    styles.toast_style = ToastStyle::Bar;
    let mut buf_bar = Buffer::empty(area);
    rack.render(area, &styles, &mut buf_bar);
    let bar_rows: usize = (0..area.height)
        .filter(|&y| (0..area.width).any(|x| buf_bar[(x, y)].symbol() == "▌"))
        .count();
    assert_eq!(bar_rows, 4);
}

#[test]
fn test_menu_view_default_icon_fallback_for_items_without_icon() {
    use bashmenu_core::{MenuItem, MenuItemType, MenuSchema};

    let item_with_icon = MenuItem {
        label: "Item With Icon".to_string(),
        r#type: MenuItemType::Command,
        command: Some("echo 1".to_string()),
        icon: Some("🚀".to_string()),
        ..Default::default()
    };
    let item_without_icon = MenuItem {
        label: "Item Without Icon".to_string(),
        r#type: MenuItemType::Command,
        command: Some("echo 2".to_string()),
        icon: None,
        ..Default::default()
    };

    let schema = MenuSchema {
        title: "Test Menu".to_string(),
        icon: None,
        items: vec![item_with_icon, item_without_icon],
        ..Default::default()
    };

    let styles = ResolvedThemeStyles {
        default_icon: "{nf:>:#f105}".to_string(),
        ..Default::default()
    };

    let mut view = MenuView::new(schema, styles, false, "Status".to_string());
    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);
    view.render(area, &mut buf);

    // Verify row 2 (index 1: item without icon) rendered with fallback '>'
    let mut row2_text = String::new();
    for x in 0..area.width {
        row2_text.push_str(buf[(x, 3)].symbol());
    }
    assert!(
        row2_text.contains('>'),
        "Item without icon must fall back to default icon glyph: {}",
        row2_text
    );
    assert!(row2_text.contains("Item Without Icon"));
}

#[test]
fn test_menu_view_help_gutter_localization() {
    let _ = bashmenu_core::set_locale("en_US");
    let schema = MenuSchema::default();
    let styles = ResolvedThemeStyles::default();
    let mut view = MenuView::new(schema, styles, false, String::new());
    view.set_shortcuts_config(&default_shortcuts_cfg());

    let en_tokens = view.get_help_tokens();
    assert!(
        en_tokens.iter().any(|t| t.contains("[F1]: Help")),
        "Default tokens must contain English Help: {:?}",
        en_tokens
    );
    assert!(
        en_tokens.iter().any(|t| t.contains("[ESC]: Back")),
        "Default tokens must contain English Back: {:?}",
        en_tokens
    );
    // Default <leader> chords have show_in_gutter: false so they stay hidden until opted in
    assert!(
        !en_tokens
            .iter()
            .any(|t| t.contains("<LEADER>") || t.contains("[<L> ")),
        "Default leader chords with show_in_gutter: false must be omitted from help gutter: {:?}",
        en_tokens
    );
    // [CTRL+G]: Expand must appear before [CTRL+SPACE]: Leader (which is last)
    let ctrl_g_pos = en_tokens
        .iter()
        .position(|t| t == "[CTRL+G]: Expand")
        .expect("Help gutter must contain '[CTRL+G]: Expand'");
    let leader_pos = en_tokens
        .iter()
        .position(|t| t == "[CTRL+SPACE]: Leader")
        .expect("Help gutter must contain '[CTRL+SPACE]: Leader'");
    assert!(ctrl_g_pos < leader_pos);
    assert_eq!(leader_pos, en_tokens.len() - 1);
    // enter has show_in_gutter: false in defaults/shortcuts.yml
    assert!(
        !en_tokens.iter().any(|t| t.contains("[ENTER]:")),
        "Entries with show_in_gutter: false must be hidden: {:?}",
        en_tokens
    );

    // Switch to Spanish (load from repo locales/ via explicit Repo mode)
    let prev_mode = bashmenu_core::get_runtime_path_mode();
    let repo_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    bashmenu_core::set_runtime_path_mode(bashmenu_core::RuntimePathMode::Repo {
        dev_dir: repo_root,
    });
    let _ = bashmenu_core::set_locale("es_ES");
    let es_tokens = view.get_help_tokens();
    assert!(
        es_tokens.iter().any(|t| t.contains("[F1]: Ayuda")),
        "Spanish tokens must contain Ayuda: {:?}",
        es_tokens
    );
    assert!(
        es_tokens.iter().any(|t| t.contains("[ESC]: Atrás")),
        "Spanish tokens must contain Atrás: {:?}",
        es_tokens
    );
    assert!(
        es_tokens.iter().any(|t| t.contains("[CTRL+G]: Expandir")),
        "Spanish tokens must contain Expandir: {:?}",
        es_tokens
    );
    assert!(
        es_tokens.iter().any(|t| t.contains("[CTRL+SPACE]: Líder")),
        "Spanish tokens must contain Líder: {:?}",
        es_tokens
    );

    // Restore to en_US and previous runtime mode
    let _ = bashmenu_core::set_locale("en_US");
    bashmenu_core::set_runtime_path_mode(prev_mode);
}

#[test]
fn test_j_and_k_do_not_hijack_menu_navigation_or_item_shortcuts() {
    // 20 items: 1..9 -> '1'..'9', 10..18 -> 'a'..'i', 19 -> 'j', 20 -> 'k'
    let items: Vec<MenuItem> = (1..=20)
        .map(|n| MenuItem {
            label: format!("Item {n}"),
            r#type: MenuItemType::Command,
            command: Some(format!("echo {n}")),
            ..Default::default()
        })
        .collect();
    let schema = MenuSchema {
        version: "0.0.1".to_string(),
        title: "Shortcut Test".to_string(),
        icon: None,
        items,
        extra: Default::default(),
    };

    let mut view = MenuView::new(
        schema.clone(),
        ResolvedThemeStyles::default(),
        true,
        "Status".to_string(),
    );
    assert_eq!(view.selected_index(), 0);

    // Pressing 'j' must activate item #19 (shortcut 'j'), not move selection down
    let act_j = view.handle_key(KeyCode::Char('j'));
    assert!(
        matches!(act_j, MenuAction::Execute(ref item) if item.label == "Item 19"),
        "expected 'j' to trigger Item 19 shortcut, got {:?}",
        act_j
    );

    // Pressing 'k' must activate item #20 (shortcut 'k'), not move selection up
    let act_k = view.handle_key(KeyCode::Char('k'));
    assert!(
        matches!(act_k, MenuAction::Execute(ref item) if item.label == "Item 20"),
        "expected 'k' to trigger Item 20 shortcut, got {:?}",
        act_k
    );

    // Even when shortcut badges are disabled, 'j'/'k' must not move the cursor
    let mut no_sc_view = MenuView::new(
        schema,
        ResolvedThemeStyles::default(),
        true,
        "Status".to_string(),
    );
    no_sc_view.set_show_shortcuts(false);
    assert_eq!(no_sc_view.selected_index(), 0);
    assert_eq!(no_sc_view.handle_key(KeyCode::Char('j')), MenuAction::None);
    assert_eq!(no_sc_view.selected_index(), 0);
    assert_eq!(no_sc_view.handle_key(KeyCode::Char('k')), MenuAction::None);
    assert_eq!(no_sc_view.selected_index(), 0);
}

#[test]
fn test_external_menu_link_navigation_and_cycle_tracking() {
    let root_schema = MenuSchema {
        version: "0.0.1".to_string(),
        title: "Root".to_string(),
        icon: None,
        items: vec![
            MenuItem {
                label: "Homelab (type: menu)".to_string(),
                r#type: MenuItemType::Menu,
                file: Some("/tmp/homelab.mnu".to_string()),
                ..Default::default()
            },
            MenuItem {
                label: "Work (macro)".to_string(),
                r#type: MenuItemType::Command,
                action: Some("{menu: /tmp/work.mnu}".to_string()),
                ..Default::default()
            },
        ],
        extra: Default::default(),
    };

    let mut view = MenuView::new(
        root_schema,
        ResolvedThemeStyles::default(),
        true,
        "Status".to_string(),
    );
    view.set_root_source_file("/tmp/root.mnu".to_string());
    assert!(view.contains_source_file("/tmp/root.mnu"));
    assert_eq!(view.current_source_menu_file(), Some("/tmp/root.mnu"));

    // 1. Selecting `type: menu` emits OpenExternalMenu
    let act1 = view.handle_key(KeyCode::Enter);
    assert!(
        matches!(act1, MenuAction::OpenExternalMenu(ref it) if it.label == "Homelab (type: menu)")
    );

    // 2. Selecting `{menu: ...}` macro emits OpenExternalMenu
    view.handle_key(KeyCode::Down);
    let act2 = view.handle_key(KeyCode::Enter);
    assert!(matches!(act2, MenuAction::OpenExternalMenu(ref it) if it.label == "Work (macro)"));

    // 3. Pushing an external menu keeps items verbatim (no auto-injected Back button)
    let ext_items = vec![
        MenuItem {
            label: "Nested Inline".to_string(),
            r#type: MenuItemType::Submenu,
            submenu: Some(bashmenu_core::Submenu {
                title: "Nested Inline".to_string(),
                items: vec![MenuItem {
                    label: "Leaf Cmd".to_string(),
                    r#type: MenuItemType::Command,
                    action: Some("echo hi".to_string()),
                    ..Default::default()
                }],
            }),
            ..Default::default()
        },
        MenuItem {
            label: "Direct Cmd".to_string(),
            r#type: MenuItemType::Command,
            action: Some("uptime".to_string()),
            ..Default::default()
        },
    ];
    view.push_external_menu(
        "Homelab".to_string(),
        ext_items,
        "/tmp/homelab.mnu".to_string(),
    );
    assert_eq!(view.stack_depth(), 2);
    assert!(view.contains_source_file("/tmp/homelab.mnu"));
    assert_eq!(view.current_source_menu_file(), Some("/tmp/homelab.mnu"));
    assert_eq!(view.selected_path_within_current_file(), vec![0]);

    // 4. Diving into an inline submenu inside the linked menu inherits the linked file's source
    view.handle_key(KeyCode::Enter);
    assert_eq!(view.stack_depth(), 3);
    assert_eq!(view.current_source_menu_file(), Some("/tmp/homelab.mnu"));
    assert_eq!(view.selected_path_within_current_file(), vec![0, 0]);
    assert_eq!(
        view.active_title_chain_within_current_file(),
        vec!["Nested Inline".to_string(), "Leaf Cmd".to_string()]
    );

    // 5. Esc pops back through inline submenu and then back to root
    assert_eq!(view.handle_key(KeyCode::Esc), MenuAction::None);
    assert_eq!(view.stack_depth(), 2);
    assert_eq!(view.handle_key(KeyCode::Esc), MenuAction::None);
    assert_eq!(view.stack_depth(), 1);
    assert_eq!(view.current_source_menu_file(), Some("/tmp/root.mnu"));
    assert!(!view.contains_source_file("/tmp/homelab.mnu"));
}

#[test]
fn test_leader_chord_show_in_gutter_opt_in_and_click() {
    let _ = bashmenu_core::set_locale("en_US");

    let cfg = bashmenu_core::ShortcutsConfig {
        leader_key: "ctrl+space".to_string(),
        leader_timeout_ms: 1500,
        show_leader_hint: true,
        shortcuts: vec![
            bashmenu_core::ShortcutEntry {
                key: "<leader> c".to_string(),
                description: "Calculator".to_string(),
                r#type: MenuItemType::Builtin,
                action: Some("{calculator}".to_string()),
                enabled: true,
                show_in_gutter: true,
                ..Default::default()
            },
            bashmenu_core::ShortcutEntry {
                key: "<leader> x".to_string(),
                description: "Hidden Chord".to_string(),
                r#type: MenuItemType::Builtin,
                action: Some("{clock}".to_string()),
                enabled: true,
                show_in_gutter: false,
                ..Default::default()
            },
        ],
    };

    let schema = MenuSchema::default();
    let styles = ResolvedThemeStyles::default();
    let mut view = MenuView::new(schema, styles, false, String::new());
    view.set_shortcuts_config(&cfg);

    let tokens = view.get_help_tokens();
    assert!(
        tokens.iter().any(|t| t == "[<L> C]: Calculator"),
        "Opt-in leader chord with show_in_gutter: true must appear as [<L> C]: {:?}",
        tokens
    );
    assert!(
        !tokens.iter().any(|t| t.contains("Hidden Chord")),
        "Leader chord with show_in_gutter: false must remain hidden: {:?}",
        tokens
    );

    // Clicking the [<L> C]: Calculator badge in the help gutter must trigger MenuAction::Calculator
    let area = ratatui::layout::Rect::new(0, 0, 100, 24);
    let mut buf = ratatui::buffer::Buffer::empty(area);
    view.render(area, &mut buf);

    let mut found_pos = None;
    for y in 0..area.height {
        let row_text: String = (0..area.width)
            .map(|x| buf.cell((x, y)).map(|c| c.symbol()).unwrap_or(" "))
            .collect();
        if let Some(col) = row_text.find("[<L> C]: Calculator") {
            found_pos = Some((col as u16 + 2, y));
            break;
        }
    }
    let (click_x, click_y) = found_pos.expect("Rendered buffer must contain '[<L> C]: Calculator'");
    let click = crossterm::event::MouseEvent {
        kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
        column: click_x,
        row: click_y,
        modifiers: crossterm::event::KeyModifiers::NONE,
    };
    assert_eq!(view.handle_mouse(click, area), MenuAction::Calculator);
}

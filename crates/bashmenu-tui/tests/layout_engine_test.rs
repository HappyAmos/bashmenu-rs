use bashmenu_core::{Align, TextDir};
use bashmenu_tui::{
    load_default_menu_layout, load_layout_with_fallback, load_named_menu_layout,
    parse_layout_template, solve_inner_rect, solve_row_cells, solve_vertical_sections,
    solve_window_rect, BorderSpec, CellEval, HitMap, HitTarget, SectionEval, SectionKind, SizeSpec,
};
use ratatui::layout::Rect;

#[test]
fn test_builtin_default_menu_layout_parses_with_expected_sections() {
    let tpl = load_default_menu_layout();
    assert_eq!(tpl.name, "menu");
    assert_eq!(tpl.body.border, BorderSpec::Theme);
    assert!(tpl.body.shadow);
    assert_eq!(tpl.body.padding.left, 2);
    assert_eq!(tpl.body.padding.right, 2);
    assert_eq!(tpl.body.padding.top, 1);
    assert_eq!(tpl.body.padding.bottom, 0);

    let menu = tpl.section_by_id("menu").expect("menu section");
    assert_eq!(menu.height, SizeSpec::Auto);
    if let SectionKind::TableBody(rows) = &menu.kind {
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].data_when.as_deref(), Some("item"));
        assert_eq!(rows[0].cells.len(), 5);
        assert_eq!(rows[1].data_when.as_deref(), Some("divider"));
        assert!(rows[1].cells[0].hr.is_some());
    } else {
        panic!("expected TableBody for menu");
    }

    let plugins = tpl.section_by_id("plugins").expect("plugins section");
    assert_eq!(plugins.data_if.as_deref(), Some("has_plugins"));

    let gutter = tpl.section_by_id("gutter").expect("gutter section");
    assert_eq!(gutter.min_height, Some(1));
    assert_eq!(gutter.max_height, Some(SizeSpec::Fixed(2)));
    assert_eq!(gutter.expanded_max_height, Some(SizeSpec::Percent(50)));
}

#[test]
fn test_vertical_solver_handles_normal_and_expanded_help_gutter() {
    let tpl = load_default_menu_layout();
    let window = solve_window_rect(Rect::new(0, 0, 80, 24), &tpl.body, TextDir::Ltr);
    let inner = solve_inner_rect(window, &tpl.body);
    // 80 - 2 (borders) - 4 (left+right padding) = 74; 24 - 2 (borders) - 1 (top pad) = 21
    assert_eq!(inner, Rect::new(3, 2, 74, 21));

    // Normal state: 1 plugin row, gutter wants 6 rows but capped at max-height="2"
    let normal =
        solve_vertical_sections(inner, &tpl.body.sections, |sec| match sec.id.as_deref() {
            Some("menu") => SectionEval {
                visible: true,
                content_height: 15,
                expanded: false,
            },
            Some("plugins") => SectionEval {
                visible: true,
                content_height: 1,
                expanded: false,
            },
            Some("gutter") => SectionEval {
                visible: true,
                content_height: 6,
                expanded: false,
            },
            _ => SectionEval::default(),
        });
    assert_eq!(normal.len(), 3);
    assert_eq!(normal[0].1.height, 15); // auto menu fits 15 content rows
    assert_eq!(normal[1].1.height, 3); // plugins (1 content row + 2 border rows from border="theme")
    assert_eq!(normal[2].1.height, 2); // capped gutter

    // Expanded state: gutter can grow up to 50% (10 rows), wants 6 -> takes 6
    let expanded =
        solve_vertical_sections(inner, &tpl.body.sections, |sec| match sec.id.as_deref() {
            Some("menu") => SectionEval {
                visible: true,
                content_height: 15,
                expanded: false,
            },
            Some("plugins") => SectionEval {
                visible: false,
                content_height: 0,
                expanded: false,
            },
            Some("gutter") => SectionEval {
                visible: true,
                content_height: 6,
                expanded: true,
            },
            _ => SectionEval::default(),
        });
    assert_eq!(expanded.len(), 2);
    assert_eq!(expanded[0].1.height, 15); // flex menu yields space
    assert_eq!(expanded[1].1.height, 6); // expanded gutter
}

#[test]
fn test_horizontal_solver_tag_split_priority_and_rtl_mirroring() {
    let tpl = load_default_menu_layout();
    let menu = tpl.section_by_id("menu").unwrap();
    let SectionKind::TableBody(rows) = &menu.kind else {
        panic!("expected TableBody");
    };
    let item_cells = &rows[0].cells;
    let row_rect = Rect::new(3, 5, 70, 1);

    // Without tag: label takes all remaining width (70 - 0 - 4 - 6 = 60)
    let ltr_no_tag = solve_row_cells(row_rect, item_cells, TextDir::Ltr, |cell| CellEval {
        visible: cell.data_if.as_deref() != Some("has_tag"),
        content_width: 0,
    });
    assert_eq!(ltr_no_tag.len(), 4);
    assert_eq!(ltr_no_tag[1].1, Rect::new(3, 5, 4, 1)); // icon
    assert_eq!(ltr_no_tag[2].1, Rect::new(7, 5, 6, 1)); // shortcut
    assert_eq!(ltr_no_tag[3].1, Rect::new(13, 5, 60, 1)); // full-width label

    // With tag: label and tag split 60 columns 50/50 (30 + 30)
    let ltr_with_tag = solve_row_cells(row_rect, item_cells, TextDir::Ltr, |_| CellEval {
        visible: true,
        content_width: 0,
    });
    assert_eq!(ltr_with_tag.len(), 5);
    assert_eq!(ltr_with_tag[3].1, Rect::new(13, 5, 30, 1));
    assert_eq!(ltr_with_tag[4].1, Rect::new(43, 5, 30, 1));

    // RTL mirroring: icon sits on the far right, tag sits on the far left
    let rtl_with_tag = solve_row_cells(row_rect, item_cells, TextDir::Rtl, |_| CellEval {
        visible: true,
        content_width: 0,
    });
    assert_eq!(rtl_with_tag[1].1, Rect::new(69, 5, 4, 1)); // icon at right edge (3+70-4=69)
    assert_eq!(rtl_with_tag[2].1, Rect::new(63, 5, 6, 1)); // shortcut to its left
    assert_eq!(rtl_with_tag[3].1, Rect::new(33, 5, 30, 1)); // label
    assert_eq!(rtl_with_tag[4].1, Rect::new(3, 5, 30, 1)); // tag at left edge

    // Gutter status priority on narrow terminal (width 20, max-width 50% = 10)
    let gutter = tpl.section_by_id("gutter").unwrap();
    let SectionKind::TableBody(gutter_rows) = &gutter.kind else {
        panic!("expected TableBody");
    };
    let narrow = solve_row_cells(
        Rect::new(0, 0, 20, 1),
        &gutter_rows[0].cells,
        TextDir::Ltr,
        |cell| match cell.slot.as_deref() {
            Some("status") => CellEval {
                visible: true,
                content_width: 14, // wants 14, capped at 50% = 10
            },
            _ => CellEval {
                visible: true,
                content_width: 40,
            },
        },
    );
    assert_eq!(narrow[0].1.width, 10); // help gets remainder
    assert_eq!(narrow[1].1.width, 10); // high-priority status capped at 50%
}

#[test]
fn test_centered_window_widget_slot_hit_map_and_fallback() {
    let html = r#"
    <!DOCTYPE html>
    <html dir="ltr">
      <body border="single" shadow="false" max-width="60" max-height="20" align="center" padding="1">
        <row height="1"><td data-slot="tabs" flex="1"></td></row>
        <widget id="editor" flex="1" />
      </body>
    </html>
    "#;
    let tpl = parse_layout_template("bashedit", html).expect("parse widget layout");
    assert_eq!(tpl.body.align, Align::Center);
    assert_eq!(tpl.body.max_width, Some(60));
    assert_eq!(tpl.body.max_height, Some(20));

    let win = solve_window_rect(Rect::new(0, 0, 100, 30), &tpl.body, TextDir::Ltr);
    assert_eq!(win, Rect::new(20, 5, 60, 20));
    let inner = solve_inner_rect(win, &tpl.body);
    assert_eq!(inner, Rect::new(22, 7, 56, 16));

    let secs = solve_vertical_sections(inner, &tpl.body.sections, |_| SectionEval {
        visible: true,
        content_height: 1,
        expanded: false,
    });
    assert_eq!(secs.len(), 2);
    assert_eq!(secs[0].1.height, 1);
    assert_eq!(secs[1].1.height, 15);
    assert!(matches!(
        &tpl.body.sections[1].kind,
        SectionKind::Widget { id } if id == "editor"
    ));

    // HitMap specificity: child item overrides viewport container
    let mut hits = HitMap::new();
    hits.push(Rect::new(0, 0, 80, 20), HitTarget::MenuViewport);
    hits.push(Rect::new(3, 5, 70, 1), HitTarget::MenuItem(2));
    hits.push(secs[1].1, HitTarget::Widget("editor".to_string()));
    assert_eq!(hits.hit_test(10, 5), Some(&HitTarget::MenuItem(2)));
    assert_eq!(hits.hit_test(10, 4), Some(&HitTarget::MenuViewport));
    assert_eq!(hits.widget_rect("editor"), Some(secs[1].1));

    // Broken HTML falls back cleanly with a warning toast string
    let (fallback, warn) = load_layout_with_fallback("broken", Some("<div>no body</div>"));
    assert_eq!(fallback.name, "menu");
    assert!(warn.is_some());

    // Missing named layout falls back cleanly with a warning
    let (missing, warn2) = load_named_menu_layout(Some("does_not_exist"), None, None);
    assert_eq!(missing.name, "menu");
    assert!(warn2.is_some());
}

#[test]
fn test_menu_view_renders_rtl_compact_and_centered_presets_with_hit_map() {
    use bashmenu_core::{MenuItem, MenuItemType, MenuSchema, Submenu};
    use bashmenu_tui::{MenuAction, MenuView, ResolvedThemeStyles};
    use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use ratatui::buffer::Buffer;
    use std::path::Path;

    let defaults_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../defaults");
    let make_menu = || MenuSchema {
        title: "HTML Layout Demo".to_string(),
        icon: None,
        items: vec![
            MenuItem {
                label: "First Item [info]".to_string(),
                r#type: MenuItemType::Command,
                command: Some("echo 1".to_string()),
                ..MenuItem::default()
            },
            MenuItem {
                label: "{divider}".to_string(),
                r#type: MenuItemType::Divider,
                ..MenuItem::default()
            },
            MenuItem {
                label: "Submenu".to_string(),
                r#type: MenuItemType::Submenu,
                submenu: Some(Submenu {
                    title: "Child".to_string(),
                    items: vec![],
                }),
                ..MenuItem::default()
            },
        ],
        ..MenuSchema::default()
    };

    // 1. Centered layout preset: window is centered inside 120x30 and HitMap dispatches clicks
    let (centered, warn) =
        load_named_menu_layout(Some("menu-centered"), None, Some(defaults_dir.as_path()));
    assert!(warn.is_none(), "unexpected warning: {warn:?}");
    let mut view = MenuView::new(
        make_menu(),
        ResolvedThemeStyles::default(),
        false,
        "status".to_string(),
    )
    .with_layout(centered);
    let area = Rect::new(0, 0, 120, 30);
    let mut buf = Buffer::empty(area);
    view.render(area, &mut buf);

    // Centered window has max-width=84 => x = (120 - 84)/2 = 18; inner_x = 18 + 3 = 21; row 0 = y 2
    assert_eq!(
        view.hit_map().hit_test(25, 2),
        Some(&HitTarget::MenuItem(0))
    );
    assert_eq!(view.hit_map().hit_test(5, 2), None); // outside centered card
    let click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 25,
        row: 2,
        modifiers: KeyModifiers::NONE,
    };
    assert!(matches!(
        view.handle_mouse(click, area),
        MenuAction::Execute(_)
    ));

    // 2. RTL layout preset: renders submenu arrow mirrored as "«"
    let (rtl, warn) = load_named_menu_layout(Some("menu-rtl"), None, Some(defaults_dir.as_path()));
    assert!(warn.is_none(), "unexpected warning: {warn:?}");
    let mut rtl_view = MenuView::new(
        make_menu(),
        ResolvedThemeStyles::default(),
        false,
        "status".to_string(),
    )
    .with_layout(rtl);
    let mut rtl_buf = Buffer::empty(Rect::new(0, 0, 80, 24));
    rtl_view.render(Rect::new(0, 0, 80, 24), &mut rtl_buf);
    let row_str: String = (0..80).map(|x| rtl_buf[(x, 4)].symbol()).collect();
    assert!(
        row_str.contains('«'),
        "RTL submenu row should render mirrored '«' arrow:\n{row_str}"
    );

    // 3. Compact layout preset: single-line top-left border '┌' and 0 top padding
    let (compact, warn) =
        load_named_menu_layout(Some("menu-compact"), None, Some(defaults_dir.as_path()));
    assert!(warn.is_none(), "unexpected warning: {warn:?}");
    let mut compact_view = MenuView::new(
        make_menu(),
        ResolvedThemeStyles::default(),
        false,
        "status".to_string(),
    )
    .with_layout(compact);
    let mut compact_buf = Buffer::empty(Rect::new(0, 0, 80, 24));
    compact_view.render(Rect::new(0, 0, 80, 24), &mut compact_buf);
    assert_eq!(compact_buf[(0, 0)].symbol(), "┌");
    // padding.top = 0 => first item is at row y = 1 (immediately below top border)
    assert_eq!(
        compact_view.hit_map().hit_test(5, 1),
        Some(&HitTarget::MenuItem(0))
    );
}

#[test]
fn test_discover_valid_menu_layouts_lints_and_filters_invalid_html() {
    use bashmenu_tui::{discover_valid_menu_layouts, validate_menu_layout_html};
    use std::path::Path;

    // Cursory linter accepts valid menu layouts and rejects non-layout HTML
    assert!(
        validate_menu_layout_html("doc", "<html><body><p>Not a layout</p></body></html>").is_err()
    );
    assert!(validate_menu_layout_html(
        "plain_table",
        "<html><body><table><tbody><tr><td>static</td></tr></tbody></table></body></html>"
    )
    .is_err());

    let tmp_root = std::env::temp_dir().join(format!("bm_layout_disc_{}", std::process::id()));
    let user_layouts = tmp_root.join("layouts");
    let _ = std::fs::create_dir_all(&user_layouts);
    std::fs::write(
        user_layouts.join("not_a_layout.html"),
        "<html><body><h1>Just a web page</h1></body></html>",
    )
    .unwrap();
    std::fs::write(
        user_layouts.join("custom_valid.html"),
        r#"<html><body><table><tbody id="menu"><tr data-for="item"><td data-slot="label" flex="1"></td></tr></tbody></table></body></html>"#,
    )
    .unwrap();

    let defaults_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../defaults");
    let found = discover_valid_menu_layouts(Some(tmp_root.as_path()), Some(defaults_dir.as_path()));
    assert!(found.contains(&"menu".to_string()));
    assert!(found.contains(&"menu-centered".to_string()));
    assert!(found.contains(&"menu-compact".to_string()));
    assert!(found.contains(&"menu-rtl".to_string()));
    assert!(found.contains(&"menu-top-status".to_string()));
    assert!(found.contains(&"custom_valid".to_string()));
    assert!(
        !found.contains(&"not_a_layout".to_string()),
        "cursory linter must exclude non-layout HTML files: {found:?}"
    );

    // Verify top-status layout renders full-width status on top and full-width help on bottom
    use bashmenu_core::{MenuItem, MenuItemType, MenuSchema};
    use bashmenu_tui::{GutterLayoutMode, MenuView, ResolvedThemeStyles};
    use ratatui::buffer::Buffer;

    let (top_status, warn) =
        load_named_menu_layout(Some("menu-top-status"), Some(defaults_dir.as_path()), None);
    assert!(warn.is_none(), "unexpected warning: {warn:?}");
    assert_eq!(
        top_status.gutter_mode(),
        GutterLayoutMode::TopStatusBottomHelp
    );
    let mut view = MenuView::new(
        MenuSchema {
            title: "Top Status".to_string(),
            icon: None,
            items: vec![MenuItem {
                label: "Alpha".to_string(),
                r#type: MenuItemType::Command,
                command: Some("echo alpha".to_string()),
                ..MenuItem::default()
            }],
            ..MenuSchema::default()
        },
        ResolvedThemeStyles::default(),
        false,
        "HOST: demo | UP".to_string(),
    )
    .with_layout(top_status);
    let area = Rect::new(0, 0, 80, 20);
    let mut buf = Buffer::empty(area);
    view.render(area, &mut buf);

    let status_row: String = (0..80).map(|x| buf[(x, 1)].symbol()).collect();
    assert!(
        status_row.contains("HOST: demo | UP"),
        "expected status gutter on top row (y=1): {status_row}"
    );
    assert_eq!(
        view.hit_map().hit_test(10, 1),
        Some(&HitTarget::StatusGutter)
    );
    // Menu starts at y = 3 (after top border + status + pad_top) + menu border (1) = y 5 (or y 3? let's check)
    // Top border (y=0), status (y=1), status/pad (y=2..3), menu border (y=4) -> MenuItem(0) at y=5
    assert_eq!(
        view.hit_map().hit_test(10, 5),
        Some(&HitTarget::MenuItem(0))
    );
    // Bottom help gutter spans full width at y = 18
    assert_eq!(
        view.hit_map().hit_test(70, 18),
        Some(&HitTarget::HelpGutter)
    );

    let _ = std::fs::remove_dir_all(&tmp_root);
}

#[test]
fn test_minimal_html_layout_omits_gutters_indicator_icon_tag_and_plugins() {
    use bashmenu_core::{MenuItem, MenuItemType, MenuSchema};
    use bashmenu_tui::{MenuView, ResolvedThemeStyles};
    use ratatui::buffer::Buffer;

    let minimal_html = r#"<!DOCTYPE html>
<html lang="en" dir="ltr">
<head>
  <meta charset="UTF-8" />
  <title>{menu.title}</title>
</head>
<body>
  <table width="100%" height="100%">
    <tbody id="menu" flex="1" scroll="vertical">
      <tr data-for="item" data-when="item" token="text" active-token="highlight">
        <td data-slot="shortcut" width="6"></td>
        <td data-slot="label" flex="1" overflow="marquee"></td>
      </tr>
    </tbody>
  </table>
</body>
</html>"#;

    let layout = parse_layout_template("menu-minimal", minimal_html).expect("parse minimal layout");
    assert!(!layout.has_help_gutter());
    assert!(!layout.has_status_gutter());
    assert!(!layout.has_plugins_section());
    assert!(!layout.has_menu_slot("indicator"));
    assert!(!layout.has_menu_slot("icon"));
    assert!(layout.has_menu_slot("shortcut"));
    assert!(layout.has_menu_slot("label"));
    assert!(!layout.has_menu_slot("tag"));

    let styles = ResolvedThemeStyles {
        indicator_symbol: "▶ ".to_string(),
        ..ResolvedThemeStyles::default()
    };
    let mut view = MenuView::new(
        MenuSchema {
            title: "Minimal".to_string(),
            icon: None,
            items: vec![MenuItem {
                label: "Alpha Entry [SECRET_TAG]".to_string(),
                icon: Some("@".to_string()),
                r#type: MenuItemType::Command,
                command: Some("echo alpha".to_string()),
                ..MenuItem::default()
            }],
            ..MenuSchema::default()
        },
        styles,
        false,
        "STATUS_SHOULD_HIDE".to_string(),
    )
    .with_layout(layout);
    view.set_plugin_rows(vec![bashmenu_core::PluginDisplayRow {
        text: "PLUGIN_SHOULD_HIDE".to_string(),
        is_divider: false,
    }]);

    let area = Rect::new(0, 0, 80, 14);
    let mut buf = Buffer::empty(area);
    view.render(area, &mut buf);

    let full_text: String = (0..area.height)
        .map(|y| {
            (0..area.width)
                .map(|x| buf[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");

    // Shortcut and label are rendered
    assert!(
        full_text.contains("1. Alpha Entry"),
        "expected shortcut + label without indicator/icon:\n{full_text}"
    );
    // Omitted slots and sections are hidden
    assert!(
        !full_text.contains("▶"),
        "indicator must be omitted:\n{full_text}"
    );
    assert!(
        !full_text.contains('@'),
        "icon must be omitted:\n{full_text}"
    );
    assert!(
        !full_text.contains("[SECRET_TAG]"),
        "tag must be omitted:\n{full_text}"
    );
    assert!(
        !full_text.contains("STATUS_SHOULD_HIDE"),
        "status gutter must be omitted:\n{full_text}"
    );
    assert!(
        !full_text.contains("[ENTER]"),
        "help gutter must be omitted:\n{full_text}"
    );
    assert!(
        !full_text.contains("PLUGIN_SHOULD_HIDE"),
        "plugins section must be omitted:\n{full_text}"
    );
    assert!(view.hit_map().help_gutter_rect().is_none());
    assert!(!view.has_hidden_help_text(area));
    assert!(!view.is_over_help_gutter(10, 12, area));
}

#[test]
fn test_shared_layout_picker_placeholder_and_builtin_macro() {
    use bashmenu_core::{interpolate_placeholders, BashMenuConfig, MacroContext, MenuItemType};
    use bashmenu_tui::{build_layout_picker_modal, MenuAction, MenuView, ResolvedThemeStyles};

    // 1. Shared build_layout_picker_modal places "[ default ] (inherit)" at index 0
    let picker =
        build_layout_picker_modal("Select Menu Layout", "Choose a layout:", None, None, None);
    assert_eq!(picker.options[0].0, "");
    assert_eq!(picker.options[0].1, "[ default ] (inherit)");
    assert_eq!(picker.cursor_idx, 0);
    assert_eq!(picker.selected_val, "");
    assert!(picker.options.iter().any(|(val, _)| val == "menu"));

    let picker_sel = build_layout_picker_modal(
        "Select Menu Layout",
        "Choose a layout:",
        Some("menu"),
        None,
        None,
    );
    assert_eq!(picker_sel.options[picker_sel.cursor_idx].0, "menu");
    assert_eq!(picker_sel.selected_val, "menu");

    // 2. {layout} resolves live layout name (without .html) and {layout_file} resolves full path
    let mut cfg = BashMenuConfig::default();
    let fake_cfg_dir = std::env::temp_dir().join("bm_layout_placeholder_test");
    let ctx_default = MacroContext::new(&cfg)
        .with_config_dir(fake_cfg_dir.clone())
        .with_local_mode(true);
    assert_eq!(interpolate_placeholders("{layout}", &ctx_default), "menu");
    assert_eq!(
        interpolate_placeholders("{layout_file}", &ctx_default),
        fake_cfg_dir
            .join("layouts")
            .join("menu.html")
            .to_string_lossy()
    );

    cfg.settings.layout = Some("menu-minimal".to_string());
    let ctx_cfg = MacroContext::new(&cfg)
        .with_config_dir(fake_cfg_dir.clone())
        .with_local_mode(true);
    assert_eq!(
        interpolate_placeholders("{layout}", &ctx_cfg),
        "menu-minimal"
    );
    assert_eq!(
        interpolate_placeholders("{layout_file}", &ctx_cfg),
        fake_cfg_dir
            .join("layouts")
            .join("menu-minimal.html")
            .to_string_lossy()
    );

    let ctx_live = MacroContext::new(&cfg)
        .with_config_dir(fake_cfg_dir.clone())
        .with_local_mode(true)
        .with_layout("top-status");
    assert_eq!(
        interpolate_placeholders("Active: {layout}", &ctx_live),
        "Active: top-status"
    );
    assert!(
        interpolate_placeholders("{layout_file}", &ctx_live).ends_with("layouts/top-status.html")
    );

    let ctx_ext = MacroContext::new(&cfg)
        .with_config_dir(fake_cfg_dir)
        .with_local_mode(true)
        .with_layout("custom.html");
    assert_eq!(interpolate_placeholders("{layout}", &ctx_ext), "custom");
    assert!(interpolate_placeholders("{layout_file}", &ctx_ext).ends_with("layouts/custom.html"));

    // 3. {layout_picker} built-in macro resolves to MenuAction::LayoutPicker
    let mut view = MenuView::new(
        bashmenu_core::MenuSchema::default(),
        ResolvedThemeStyles::default(),
        false,
        String::new(),
    );
    assert_eq!(
        view.action_for_builtin_macro("{layout_picker}"),
        Some(MenuAction::LayoutPicker)
    );

    // 4. MenuItemType::LayoutPicker serde round-trip
    let serialized = serde_json::to_string(&MenuItemType::LayoutPicker).expect("serialize");
    assert_eq!(serialized, "\"layout_picker\"");
    let deserialized: MenuItemType = serde_json::from_str(&serialized).expect("deserialize");
    assert_eq!(deserialized, MenuItemType::LayoutPicker);
}

#[test]
fn test_ctrl_g_help_gutter_expansion_in_compact_and_full_menu_layouts() {
    use bashmenu_core::{MenuItem, MenuItemType, MenuSchema, ShortcutEntry};
    use bashmenu_tui::{MenuView, ResolvedThemeStyles};
    use ratatui::buffer::Buffer;

    let defaults_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../defaults");
    let (compact, warn) =
        load_named_menu_layout(Some("menu-compact"), Some(defaults_dir.as_path()), None);
    assert!(warn.is_none(), "unexpected warning: {warn:?}");

    // Build a menu with enough items to fill the viewport completely + many shortcuts so help wraps
    let items: Vec<MenuItem> = (1..=20)
        .map(|i| MenuItem {
            label: format!("Item {i}"),
            r#type: MenuItemType::Command,
            command: Some(format!("echo {i}")),
            ..MenuItem::default()
        })
        .collect();
    let shortcuts: Vec<ShortcutEntry> = (1..=12)
        .map(|i| ShortcutEntry {
            key: format!("F{i}"),
            description: format!("Action{i}"),
            show_in_gutter: true,
            enabled: true,
            ..ShortcutEntry::default()
        })
        .collect();

    let mut view = MenuView::new(
        MenuSchema {
            title: "Compact Full".to_string(),
            icon: None,
            items,
            ..MenuSchema::default()
        },
        ResolvedThemeStyles::default(),
        false,
        "HOST: demo".to_string(),
    )
    .with_layout(compact)
    .with_shortcuts(shortcuts);

    let area = Rect::new(0, 0, 80, 18);
    let mut buf = Buffer::empty(area);
    view.render(area, &mut buf);
    let collapsed_h = view
        .hit_map()
        .help_gutter_rect()
        .expect("help gutter hit rect")
        .height;
    assert_eq!(
        collapsed_h, 1,
        "menu-compact should start at 1-row help gutter"
    );

    // Toggle expansion via Ctrl+G (toggle_help_gutter)
    assert!(
        view.toggle_help_gutter(area),
        "Ctrl+G must expand hidden help tokens in menu-compact"
    );
    let mut buf_exp = Buffer::empty(area);
    view.render(area, &mut buf_exp);
    let expanded_h = view
        .hit_map()
        .help_gutter_rect()
        .expect("expanded help gutter hit rect")
        .height;
    assert!(
        expanded_h > collapsed_h,
        "expected expanded help gutter height > {collapsed_h}, got {expanded_h}"
    );
}

#[test]
fn test_arbitrary_tbody_sections_shift_layout_in_menu_notes_and_menuedit() {
    use bashmenu_core::{MenuItem, MenuItemType, MenuSchema};
    use bashmenu_tui::{MenuView, ResolvedThemeStyles};
    use ratatui::buffer::Buffer;

    // 1. Main menu: arbitrary <tbody> with height="5" and static text above #menu pushes #menu down by 5 rows
    let menu_html = r#"<!DOCTYPE html>
<html lang="{locale.lang}" dir="{locale.dir}">
<body border="theme" padding="0 1 0 1">
  <table>
    <tbody height="5">
      <tr><td align="center">TOP BANNER</td></tr>
    </tbody>
    <tbody id="menu" flex="1" scroll="vertical">
      <tr data-for="item" data-when="item">
        <td data-slot="label" flex="1"></td>
      </tr>
    </tbody>
  </table>
</body>
</html>"#;
    let menu_tpl = parse_layout_template("custom-spacer", menu_html).unwrap();
    let menu = MenuSchema {
        title: "Test".to_string(),
        items: vec![MenuItem {
            label: "First Item".to_string(),
            r#type: MenuItemType::Command,
            action: Some("echo ok".to_string()),
            ..MenuItem::default()
        }],
        ..MenuSchema::default()
    };
    let mut view = MenuView::new(menu, ResolvedThemeStyles::default(), false, String::new())
        .with_layout(menu_tpl);
    let area = Rect::new(0, 0, 60, 20);
    let mut buf = Buffer::empty(area);
    view.render(area, &mut buf);

    // Row 1 (just below top border) contains TOP BANNER; first menu item is pushed down to y = 1 + 5 = 6
    let banner_row: String = (0..60).map(|x| buf[(x, 1)].symbol()).collect();
    assert!(
        banner_row.contains("TOP BANNER"),
        "expected arbitrary <tbody> text on row 1, got: {banner_row}"
    );
    assert_eq!(
        view.hit_map().hit_test(5, 1),
        None,
        "row 1 is occupied by the spacer <tbody>, not menu item 0"
    );
    assert_eq!(
        view.hit_map().hit_test(5, 6),
        Some(&HitTarget::MenuItem(0)),
        "menu item 0 must be shifted down by the 5-row <tbody> above #menu"
    );

    // 2. Main menu: flex="1" generic <tbody> above flex="1" #menu splits vertical space 50/50
    let flex_html = r#"<!DOCTYPE html>
<html lang="{locale.lang}" dir="{locale.dir}">
<body border="theme" padding="0 1 0 1">
  <table>
    <tbody flex="1"></tbody>
    <tbody id="menu" flex="1" scroll="vertical">
      <tr data-for="item" data-when="item">
        <td data-slot="label" flex="1"></td>
      </tr>
    </tbody>
  </table>
</body>
</html>"#;
    let flex_tpl = parse_layout_template("flex-spacer", flex_html).unwrap();
    let menu2 = MenuSchema {
        title: "Flex".to_string(),
        items: vec![MenuItem {
            label: "Halfway Down".to_string(),
            r#type: MenuItemType::Command,
            action: Some("echo ok".to_string()),
            ..MenuItem::default()
        }],
        ..MenuSchema::default()
    };
    let mut flex_view = MenuView::new(menu2, ResolvedThemeStyles::default(), false, String::new())
        .with_layout(flex_tpl);
    let mut flex_buf = Buffer::empty(area);
    flex_view.render(area, &mut flex_buf);
    // Inner height = 18 rows => flex="1" spacer takes 9 rows => #menu starts at y = 1 + 9 = 10
    assert_eq!(
        flex_view.hit_map().hit_test(5, 10),
        Some(&HitTarget::MenuItem(0)),
        "flex=\"1\" <tbody> above #menu must push item 0 to y=10"
    );

    // 3. Notes: arbitrary <tbody> with height="4" above #content shifts #content down and records extra_sections
    let note_html = r#"<!DOCTYPE html>
<html lang="{locale.lang}" dir="{locale.dir}">
<body max-width="70" max-height="22" padding="0">
  <table>
    <tbody height="4"><tr><td>NOTE BANNER</td></tr></tbody>
    <tbody id="content" flex="1" scroll="vertical"><tr><td data-slot="body" flex="1"></td></tr></tbody>
    <tbody id="footer" height="1"><tr><td data-slot="actions" flex="1"></td></tr></tbody>
  </table>
</body>
</html>"#;
    let note_tpl = bashmenu_tui::validate_note_layout_html("note-banner", note_html).unwrap();
    let note_inner = Rect::new(5, 2, 60, 18);
    let note_geom = bashmenu_tui::solve_note_layout(
        Rect::new(0, 0, 80, 24),
        note_inner,
        &note_tpl,
        true,
        1,
        false,
        78,
        28,
    );
    assert_eq!(note_geom.extra_items.len(), 1);
    assert_eq!(note_geom.content_rect.y, note_inner.y + 4);

    // 4. MenuEdit: arbitrary <tbody> with height="3" above #workspace shifts tree & inspector down
    let me_html = r#"<!DOCTYPE html>
<html lang="{locale.lang}" dir="{locale.dir}">
<body border="theme" padding="0 1 0 1">
  <table>
    <tbody height="3"><tr><td>EDITOR HEADER</td></tr></tbody>
    <tbody id="workspace" flex="1">
      <tr>
        <td data-slot="tree" width="50%" border="theme"></td>
        <td data-slot="inspector" src="menuedit-inspector.html" flex="1" border="theme"></td>
      </tr>
    </tbody>
    <tbody id="footer" height="2"><tr><td data-slot="footer" flex="1"></td></tr></tbody>
  </table>
</body>
</html>"#;
    let me_tpl = bashmenu_tui::validate_menuedit_layout_html("me-header", me_html).unwrap();
    let me_geom = bashmenu_tui::solve_menuedit_layout(
        Rect::new(0, 0, 80, 24),
        &me_tpl,
        bashmenu_core::TextDir::Ltr,
        false,
    );
    assert_eq!(me_geom.extra_items.len(), 1);
    assert_eq!(me_geom.tree_rect.y, 1 + 3);
    assert_eq!(me_geom.inspector_rect.y, 1 + 3);

    // 5. Arbitrary HTML elements (<h1>, <p>, <div height="2">, <br />, standalone <hr />)
    // are ALL parsed and rendered in exact document order without special-casing!
    let rich_html = r#"<!DOCTYPE html>
<html lang="{locale.lang}" dir="{locale.dir}">
<body border="theme" padding="0 1 0 1">
  <h1 align="center">MY HEADING</h1>
  <p>Subtitle line</p>
  <div height="2"></div>
  <br />
  <hr />
  <table>
    <tbody id="menu" flex="1" scroll="vertical">
      <tr data-for="item" data-when="item">
        <td data-slot="label" flex="1"></td>
      </tr>
    </tbody>
  </table>
</body>
</html>"#;
    let rich_tpl = parse_layout_template("rich-html", rich_html).unwrap();
    // 5 elements above #menu: h1 (1) + p (1) + div (2) + br (1) + hr (1) = 6 rows!
    assert_eq!(rich_tpl.body.sections.len(), 6);
    let menu3 = MenuSchema {
        title: "Rich".to_string(),
        items: vec![MenuItem {
            label: "Pushed Item".to_string(),
            r#type: MenuItemType::Command,
            action: Some("echo ok".to_string()),
            ..MenuItem::default()
        }],
        ..MenuSchema::default()
    };
    let mut rich_view = MenuView::new(menu3, ResolvedThemeStyles::default(), false, String::new())
        .with_layout(rich_tpl);
    let mut rich_buf = Buffer::empty(area);
    rich_view.render(area, &mut rich_buf);

    let r1: String = (0..60).map(|x| rich_buf[(x, 1)].symbol()).collect();
    let r2: String = (0..60).map(|x| rich_buf[(x, 2)].symbol()).collect();
    assert!(r1.contains("MY HEADING"), "row 1 should render <h1>: {r1}");
    assert!(
        r2.contains("Subtitle line"),
        "row 2 should render <p>: {r2}"
    );
    // Row 1 (h1) + Row 2 (p) + Rows 3..4 (div height=2) + Row 5 (br) + Row 6 (hr) => #menu item 0 at y = 7
    assert_eq!(
        rich_view.hit_map().hit_test(5, 7),
        Some(&HitTarget::MenuItem(0)),
        "all 5 HTML tags above #menu (6 rows total) must shift item 0 to y=7"
    );
}

#[test]
fn test_true_nested_html_table_inside_td_splits_main_menu_columns() {
    use bashmenu_core::{MenuItem, MenuItemType, MenuSchema};
    use bashmenu_tui::{MenuView, ResolvedThemeStyles};
    use ratatui::buffer::Buffer;

    // Strict W3C nested <table> inside <td>: left 50% static column, right 50% #menu!
    let nested_html = r#"<!DOCTYPE html>
<html lang="{locale.lang}" dir="{locale.dir}">
<body border="theme" padding="0 1 0 1">
  <table width="100%" height="100%">
    <tbody>
      <tr>
        <td width="50%" align="center">LEFT PANEL</td>
        <td>
          <table width="100%" height="100%">
            <tbody id="menu" flex="1" scroll="vertical" border="theme">
              <tr data-for="item" data-when="item">
                <td data-slot="label" flex="1"></td>
              </tr>
            </tbody>
          </table>
        </td>
      </tr>
    </tbody>
  </table>
</body>
</html>"#;

    let tpl = bashmenu_tui::validate_menu_layout_html("nested-columns", nested_html).unwrap();
    let menu = MenuSchema {
        title: "Nested".to_string(),
        items: vec![MenuItem {
            label: "Right Column Item".to_string(),
            r#type: MenuItemType::Command,
            action: Some("echo right".to_string()),
            ..MenuItem::default()
        }],
        ..MenuSchema::default()
    };

    let mut view =
        MenuView::new(menu, ResolvedThemeStyles::default(), false, String::new()).with_layout(tpl);
    let area = Rect::new(0, 0, 80, 20);
    let mut buf = Buffer::empty(area);
    view.render(area, &mut buf);

    // Left 50% contains "LEFT PANEL" on row 1 (y=1)
    let left_half: String = (2..40).map(|x| buf[(x, 1)].symbol()).collect();
    assert!(
        left_half.contains("LEFT PANEL"),
        "left 50% <td> should render LEFT PANEL, got: {left_half}"
    );

    // Right 50% contains the bordered #menu with "Right Column Item" at row 2 (y=2, inside border)
    let right_half_row2: String = (40..78).map(|x| buf[(x, 2)].symbol()).collect();
    assert!(
        right_half_row2.contains("Right Column Item"),
        "right 50% nested <table><tbody id=\"menu\"> should render item on right half, got: {right_half_row2}"
    );

    // HitMap must reject clicks in the left half and hit MenuItem(0) in the right half!
    assert_eq!(
        view.hit_map().hit_test(10, 2),
        None,
        "left column must not hit right-column menu item"
    );
    assert_eq!(
        view.hit_map().hit_test(50, 2),
        Some(&HitTarget::MenuItem(0)),
        "right column must hit MenuItem(0) at its exact nested Rect"
    );

    // Also verify nested 3-column note layout (LEFT TEST | nested #content | RIGHT TEST)
    let nested_note_html = r#"<!DOCTYPE html>
<html lang="{locale.lang}" dir="{locale.dir}">
<body max-width="100" max-height="32" align="center" border="theme" padding="0">
  <table width="100%" height="100%">
    <tbody flex="1">
      <tr>
        <td width="20%" align="center">LEFT TEST</td>
        <td flex="1">
          <table width="100%" height="100%">
            <tbody id="content" flex="1" scroll="vertical">
              <tr><td data-slot="body" flex="1"></td></tr>
            </tbody>
          </table>
        </td>
        <td width="20%" align="center">RIGHT TEST</td>
      </tr>
    </tbody>
    <tbody id="footer" height="1">
      <tr><td data-slot="actions" flex="1"></td></tr>
    </tbody>
  </table>
</body>
</html>"#;
    let note_tpl =
        bashmenu_tui::validate_note_layout_html("nested-note-cols", nested_note_html).unwrap();
    let note_inner = Rect::new(5, 2, 80, 20);
    let note_geom = bashmenu_tui::solve_note_layout(
        Rect::new(0, 0, 100, 30),
        note_inner,
        &note_tpl,
        true,
        1,
        false,
        78,
        28,
    );
    // 20% of 80 = 16 cols on each side => #content sits at x = 5 + 16 = 21 with width = 48!
    assert_eq!(note_geom.content_rect.x, 21);
    assert_eq!(note_geom.content_rect.width, 48);
    assert_eq!(note_geom.extra_items.len(), 2);
}

#[test]
fn test_shortcutedit_and_bashedit_disjoint_validation_and_nested_table_solving() {
    use bashmenu_core::TextDir;
    use bashmenu_tui::{
        load_default_bashedit_layout, load_default_shortcutedit_layout, solve_bashedit_layout,
        solve_shortcutedit_layout, validate_bashedit_layout_html, validate_menu_layout_html,
        validate_menuedit_inspector_layout_html, validate_menuedit_layout_html,
        validate_note_layout_html, validate_shortcutedit_layout_html,
        BUILTIN_DEFAULT_BASHEDIT_LAYOUT, BUILTIN_DEFAULT_MENUEDIT_INSPECTOR_LAYOUT,
        BUILTIN_DEFAULT_MENUEDIT_LAYOUT, BUILTIN_DEFAULT_MENU_LAYOUT, BUILTIN_DEFAULT_NOTE_LAYOUT,
        BUILTIN_DEFAULT_SHORTCUTEDIT_LAYOUT,
    };

    // 1. Strict 6-way validator mutual exclusion
    assert!(validate_shortcutedit_layout_html("se", BUILTIN_DEFAULT_SHORTCUTEDIT_LAYOUT).is_ok());
    assert!(validate_menu_layout_html("se", BUILTIN_DEFAULT_SHORTCUTEDIT_LAYOUT).is_err());
    assert!(validate_note_layout_html("se", BUILTIN_DEFAULT_SHORTCUTEDIT_LAYOUT).is_err());
    assert!(validate_menuedit_layout_html("se", BUILTIN_DEFAULT_SHORTCUTEDIT_LAYOUT).is_err());
    assert!(
        validate_menuedit_inspector_layout_html("se", BUILTIN_DEFAULT_SHORTCUTEDIT_LAYOUT).is_err()
    );
    assert!(validate_bashedit_layout_html("se", BUILTIN_DEFAULT_SHORTCUTEDIT_LAYOUT).is_err());

    assert!(validate_bashedit_layout_html("be", BUILTIN_DEFAULT_BASHEDIT_LAYOUT).is_ok());
    assert!(validate_menu_layout_html("be", BUILTIN_DEFAULT_BASHEDIT_LAYOUT).is_err());
    assert!(validate_note_layout_html("be", BUILTIN_DEFAULT_BASHEDIT_LAYOUT).is_err());
    assert!(validate_menuedit_layout_html("be", BUILTIN_DEFAULT_BASHEDIT_LAYOUT).is_err());
    assert!(
        validate_menuedit_inspector_layout_html("be", BUILTIN_DEFAULT_BASHEDIT_LAYOUT).is_err()
    );
    assert!(validate_shortcutedit_layout_html("be", BUILTIN_DEFAULT_BASHEDIT_LAYOUT).is_err());

    // Other defaults must not validate as shortcutedit or bashedit
    for (label, html) in [
        ("menu", BUILTIN_DEFAULT_MENU_LAYOUT),
        ("note", BUILTIN_DEFAULT_NOTE_LAYOUT),
        ("menuedit", BUILTIN_DEFAULT_MENUEDIT_LAYOUT),
        ("menuedit-insp", BUILTIN_DEFAULT_MENUEDIT_INSPECTOR_LAYOUT),
    ] {
        assert!(validate_shortcutedit_layout_html(label, html).is_err());
        assert!(validate_bashedit_layout_html(label, html).is_err());
    }

    // 2. Default shortcutedit 80x24 + RTL + nested table
    let area = Rect::new(0, 0, 80, 24);
    let se_def = load_default_shortcutedit_layout();
    let se_ltr = solve_shortcutedit_layout(area, &se_def, TextDir::Ltr, 2, false);
    assert_eq!(se_ltr.shortcuts_rect, Rect::new(0, 0, 40, 21));
    assert_eq!(se_ltr.inspector_rect, Rect::new(40, 0, 40, 21));
    assert_eq!(se_ltr.footer_rect.unwrap(), Rect::new(0, 21, 80, 3));

    let se_rtl = solve_shortcutedit_layout(area, &se_def, TextDir::Rtl, 2, false);
    assert!(se_rtl.shortcuts_rect.x > se_rtl.inspector_rect.x);

    let se_nested_html = r#"<!DOCTYPE html>
<html lang="{locale.lang}" dir="{locale.dir}">
<body border="none" padding="0">
  <h1 align="center">SHORTCUTS HEADER</h1>
  <table width="100%" height="100%">
    <tbody flex="1">
      <tr>
        <td width="10%" align="center">SIDE</td>
        <td flex="1">
          <table width="100%" height="100%">
            <tbody flex="1">
              <tr>
                <td data-slot="shortcuts" width="50%" border="theme"></td>
                <td data-slot="inspector" flex="1" border="theme"></td>
              </tr>
            </tbody>
          </table>
        </td>
      </tr>
    </tbody>
    <tbody id="footer" height="2"><tr><td data-slot="footer" flex="1"></td></tr></tbody>
  </table>
</body></html>"#;
    let se_nested = validate_shortcutedit_layout_html("se-nested", se_nested_html).unwrap();
    let se_ng = solve_shortcutedit_layout(area, &se_nested, TextDir::Ltr, 2, false);
    assert_eq!(se_ng.shortcuts_rect.x, 8); // 10% of 80 = 8
    assert_eq!(se_ng.shortcuts_rect.y, 1); // shifted down 1 row by <h1>
    assert_eq!(se_ng.extra_items.len(), 2); // <h1> + SIDE leaf cell

    // 3. Default bashedit 80x24 + data-if toggles + nested 3-column table
    let be_def = load_default_bashedit_layout();
    let be_full = solve_bashedit_layout(area, &be_def, TextDir::Ltr, true, true, 16);
    assert_eq!(be_full.header_rect.unwrap().y, 0);
    assert_eq!(be_full.tabs_rect.unwrap().y, 1);
    assert_eq!(be_full.line_numbers_rect.unwrap(), Rect::new(0, 2, 7, 18));
    assert_eq!(be_full.canvas_rect, Rect::new(7, 2, 73, 18));
    assert_eq!(be_full.divider_rect.unwrap().y, 20);
    assert_eq!(be_full.help_rect.unwrap(), Rect::new(0, 21, 80, 2));
    assert_eq!(be_full.status_rect.unwrap().y, 23);

    // Toggling off line numbers and help gutter gives canvas full width + 3 extra rows!
    let be_zen = solve_bashedit_layout(area, &be_def, TextDir::Ltr, false, false, 16);
    assert!(be_zen.line_numbers_rect.is_none());
    assert!(be_zen.divider_rect.is_none());
    assert!(be_zen.help_rect.is_none());
    assert_eq!(be_zen.canvas_rect, Rect::new(0, 2, 80, 21));

    // Nested 3-column bashedit with left & right sidebars around nested #editor table
    let be_nested_html = r#"<!DOCTYPE html>
<html lang="{locale.lang}" dir="{locale.dir}">
<body border="none" padding="0">
  <table width="100%" height="100%">
    <tbody flex="1">
      <tr>
        <td width="15%" align="center">LEFT</td>
        <td flex="1">
          <table width="100%" height="100%">
            <tbody id="editor" flex="1">
              <tr>
                <td data-slot="line_numbers" width="7" data-if="show_line_numbers"></td>
                <td data-slot="canvas" flex="1"></td>
              </tr>
            </tbody>
          </table>
        </td>
        <td width="15%" align="center">RIGHT</td>
      </tr>
    </tbody>
    <tbody id="status" height="1">
      <tr>
        <td data-slot="position" width="auto"></td>
        <td data-slot="badges" flex="1"></td>
      </tr>
    </tbody>
  </table>
</body></html>"#;
    let be_nested = validate_bashedit_layout_html("be-nested", be_nested_html).unwrap();
    let be_ng = solve_bashedit_layout(area, &be_nested, TextDir::Ltr, true, false, 12);
    // 15% of 80 = 12 cols on each side => middle = x 12..68 (56 cols) => line_numbers 12..19, canvas 19..68!
    assert_eq!(be_ng.line_numbers_rect.unwrap().x, 12);
    assert_eq!(be_ng.canvas_rect.x, 19);
    assert_eq!(be_ng.canvas_rect.width, 49);
    assert_eq!(be_ng.extra_items.len(), 2); // LEFT + RIGHT leaf cells

    // 4. Mixed-row sibling <td> between tree & inspector in menuedit (e.g. spacer/bordered column)
    // MUST be captured in extra_items so its border and text actually render!
    let me_mid_col_html = r#"<!DOCTYPE html>
<html lang="{locale.lang}" dir="{locale.dir}">
<body border="theme" shadow="false" padding="0 1 0 1">
  <table width="100%" height="100%">
    <tbody id="workspace" flex="1">
      <tr>
        <td id="tree" data-slot="tree" width="45%" border="theme"></td>
        <td id="spaced" width="10%" border="theme" align="center">MID</td>
        <td id="inspector" data-slot="inspector" src="menuedit-inspector.html" flex="1" border="theme"></td>
      </tr>
    </tbody>
    <tbody id="footer" height="2"><tr><td data-slot="footer" flex="1"></td></tr></tbody>
  </table>
</body></html>"#;
    let me_mid = validate_menuedit_layout_html("me-mid-col", me_mid_col_html).unwrap();
    let me_mg = bashmenu_tui::solve_menuedit_layout(area, &me_mid, TextDir::Ltr, false);
    assert_eq!(me_mg.extra_items.len(), 1);
    assert!(me_mg.inspector_rect.x > me_mg.tree_rect.x + me_mg.tree_rect.width);
    let mut mid_buf = ratatui::buffer::Buffer::empty(area);
    bashmenu_tui::render_extra_layout_items(
        &me_mg.extra_items,
        TextDir::Ltr,
        &bashmenu_tui::ResolvedThemeStyles::default(),
        &mut mid_buf,
    );
    let row2: String = (0..80).map(|x| mid_buf[(x, 2)].symbol()).collect();
    assert!(
        row2.contains("MID"),
        "middle sibling <td> must render its text inside its bordered box: {row2}"
    );
}

#[test]
fn test_themeedit_layout_validator_solver_nested_and_7way_disjoint() {
    use bashmenu_tui::{
        load_default_themeedit_layout, solve_themeedit_layout, validate_bashedit_layout_html,
        validate_menu_layout_html, validate_menuedit_inspector_layout_html,
        validate_menuedit_layout_html, validate_note_layout_html,
        validate_shortcutedit_layout_html, validate_themeedit_layout_html,
        BUILTIN_DEFAULT_BASHEDIT_LAYOUT, BUILTIN_DEFAULT_MENUEDIT_INSPECTOR_LAYOUT,
        BUILTIN_DEFAULT_MENUEDIT_LAYOUT, BUILTIN_DEFAULT_MENU_LAYOUT, BUILTIN_DEFAULT_NOTE_LAYOUT,
        BUILTIN_DEFAULT_SHORTCUTEDIT_LAYOUT, BUILTIN_DEFAULT_THEMEEDIT_LAYOUT,
    };

    // 1. Strict 7-way validator mutual exclusion
    assert!(validate_themeedit_layout_html("te", BUILTIN_DEFAULT_THEMEEDIT_LAYOUT).is_ok());
    assert!(validate_menu_layout_html("te", BUILTIN_DEFAULT_THEMEEDIT_LAYOUT).is_err());
    assert!(validate_note_layout_html("te", BUILTIN_DEFAULT_THEMEEDIT_LAYOUT).is_err());
    assert!(validate_menuedit_layout_html("te", BUILTIN_DEFAULT_THEMEEDIT_LAYOUT).is_err());
    assert!(
        validate_menuedit_inspector_layout_html("te", BUILTIN_DEFAULT_THEMEEDIT_LAYOUT).is_err()
    );
    assert!(validate_shortcutedit_layout_html("te", BUILTIN_DEFAULT_THEMEEDIT_LAYOUT).is_err());
    assert!(validate_bashedit_layout_html("te", BUILTIN_DEFAULT_THEMEEDIT_LAYOUT).is_err());

    for (label, html) in [
        ("menu", BUILTIN_DEFAULT_MENU_LAYOUT),
        ("note", BUILTIN_DEFAULT_NOTE_LAYOUT),
        ("menuedit", BUILTIN_DEFAULT_MENUEDIT_LAYOUT),
        ("menuedit-insp", BUILTIN_DEFAULT_MENUEDIT_INSPECTOR_LAYOUT),
        ("shortcutedit", BUILTIN_DEFAULT_SHORTCUTEDIT_LAYOUT),
        ("bashedit", BUILTIN_DEFAULT_BASHEDIT_LAYOUT),
    ] {
        assert!(
            validate_themeedit_layout_html(label, html).is_err(),
            "{label} must not validate as a themeedit layout"
        );
    }

    // 2. Default themeedit 100x30 + RTL + expanded footer
    let area = Rect::new(0, 0, 100, 30);
    let te_def = load_default_themeedit_layout();
    let te_ltr = solve_themeedit_layout(area, &te_def, TextDir::Ltr, false);
    assert!(te_ltr.sidebar_rect.width > 0);
    assert!(te_ltr.preview_rect.width > 0);
    assert!(te_ltr.sidebar_rect.x < te_ltr.preview_rect.x);
    assert_eq!(te_ltr.footer_rect.unwrap().height, 1);

    let te_exp = solve_themeedit_layout(area, &te_def, TextDir::Ltr, true);
    assert_eq!(te_exp.footer_rect.unwrap().height, 2);

    let te_rtl = solve_themeedit_layout(area, &te_def, TextDir::Rtl, false);
    assert!(te_rtl.sidebar_rect.x > te_rtl.preview_rect.x);

    // 3. Nested W3C table + banner + mixed-row sibling <td> between sidebar and preview
    let te_custom_html = r#"<!DOCTYPE html>
<html lang="{locale.lang}" dir="{locale.dir}">
<body border="theme" padding="1 2 0 2">
  <h1 align="center">THEME STUDIO</h1>
  <table width="100%" height="100%">
    <tbody id="workspace" flex="1">
      <tr>
        <td data-slot="sidebar" width="30%"></td>
        <td width="10%" border="theme" align="center">GAP</td>
        <td flex="1">
          <table width="100%" height="100%">
            <tbody flex="1">
              <tr>
                <td data-slot="preview" flex="1"></td>
              </tr>
            </tbody>
          </table>
        </td>
      </tr>
    </tbody>
    <tbody id="footer" height="1"><tr><td data-slot="footer" flex="1"></td></tr></tbody>
  </table>
</body></html>"#;
    let te_custom = validate_themeedit_layout_html("te-custom", te_custom_html).unwrap();
    let te_cg = solve_themeedit_layout(area, &te_custom, TextDir::Ltr, false);
    assert!(te_cg.preview_rect.x > te_cg.sidebar_rect.x + te_cg.sidebar_rect.width);
    assert_eq!(te_cg.extra_items.len(), 2); // <h1> banner + GAP sibling <td>

    let mut buf = ratatui::buffer::Buffer::empty(area);
    bashmenu_tui::render_extra_layout_items(
        &te_cg.extra_items,
        TextDir::Ltr,
        &bashmenu_tui::ResolvedThemeStyles::default(),
        &mut buf,
    );
    let rendered: String = (0..area.height)
        .map(|y| {
            (0..area.width)
                .map(|x| buf[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(rendered.contains("THEME STUDIO"));
    assert!(rendered.contains("GAP"));
}

#[test]
fn test_modal_object_tags_16way_disjoint_and_extra_html_rendering() {
    use bashmenu_tui::{
        load_default_modal_layout_kind, render_modal_with_layout, solve_modal_layout_slots,
        validate_bashedit_layout_html, validate_menu_layout_html,
        validate_menuedit_inspector_layout_html, validate_menuedit_layout_html,
        validate_modal_layout_kind, validate_note_layout_html, validate_shortcutedit_layout_html,
        validate_themeedit_layout_html, ModalEvalFlags, ModalLayoutKind,
        BUILTIN_DEFAULT_BASHEDIT_LAYOUT, BUILTIN_DEFAULT_MENUEDIT_INSPECTOR_LAYOUT,
        BUILTIN_DEFAULT_MENUEDIT_LAYOUT, BUILTIN_DEFAULT_MENU_LAYOUT, BUILTIN_DEFAULT_NOTE_LAYOUT,
        BUILTIN_DEFAULT_SHORTCUTEDIT_LAYOUT, BUILTIN_DEFAULT_THEMEEDIT_LAYOUT,
    };

    // 1. Every ModalLayoutKind default validates under its own kind and fails all other kinds
    for &kind in &ModalLayoutKind::ALL {
        let html = kind.builtin_html();
        let name = kind.default_name();
        assert!(
            validate_modal_layout_kind(kind, name, html).is_ok(),
            "{name} must validate as {kind:?}"
        );
        for &other in &ModalLayoutKind::ALL {
            if other != kind {
                assert!(
                    validate_modal_layout_kind(other, name, html).is_err(),
                    "{name} must NOT validate as {other:?}"
                );
            }
        }
        // Must also fail all 7 program layout validators
        assert!(validate_menu_layout_html(name, html).is_err());
        assert!(validate_note_layout_html(name, html).is_err());
        assert!(validate_menuedit_layout_html(name, html).is_err());
        assert!(validate_menuedit_inspector_layout_html(name, html).is_err());
        assert!(validate_shortcutedit_layout_html(name, html).is_err());
        assert!(validate_bashedit_layout_html(name, html).is_err());
        assert!(validate_themeedit_layout_html(name, html).is_err());
    }

    // Program defaults must fail all 9 modal validators
    for (label, html) in [
        ("menu", BUILTIN_DEFAULT_MENU_LAYOUT),
        ("note", BUILTIN_DEFAULT_NOTE_LAYOUT),
        ("menuedit", BUILTIN_DEFAULT_MENUEDIT_LAYOUT),
        ("menuedit-insp", BUILTIN_DEFAULT_MENUEDIT_INSPECTOR_LAYOUT),
        ("shortcutedit", BUILTIN_DEFAULT_SHORTCUTEDIT_LAYOUT),
        ("bashedit", BUILTIN_DEFAULT_BASHEDIT_LAYOUT),
        ("themeedit", BUILTIN_DEFAULT_THEMEEDIT_LAYOUT),
    ] {
        for &kind in &ModalLayoutKind::ALL {
            assert!(
                validate_modal_layout_kind(kind, label, html).is_err(),
                "{label} must NOT validate as modal kind {kind:?}"
            );
        }
    }

    // 2. <object type="..." data="..." /> + arbitrary extra HTML + nested table + sibling <td>
    let custom_modal_html = r#"<!DOCTYPE html>
<html lang="{locale.lang}" dir="{locale.dir}">
<body border="theme" shadow="true" padding="0 1 0 1">
  <h1 align="center">MODAL_BANNER</h1>
  <table width="100%" height="100%">
    <tbody flex="1">
      <tr>
        <td width="14%" border="theme" align="center">SIDE</td>
        <td flex="1"><object type="modal-body" data="primary-pane" /></td>
      </tr>
    </tbody>
    <tbody height="1" data-if="has_buttons">
      <tr><td><object type="modal-buttons" /></td></tr>
    </tbody>
  </table>
</body></html>"#;

    let tpl = validate_modal_layout_kind(
        ModalLayoutKind::Universal,
        "custom-modal",
        custom_modal_html,
    )
    .unwrap();
    let area = Rect::new(0, 0, 80, 24);
    let flags = ModalEvalFlags::default().with_flag("has_buttons", true);
    let geom = solve_modal_layout_slots(area, &tpl, TextDir::Ltr, &flags);
    assert!(geom.slot("modal-body").is_some());
    assert!(geom.slot("modal-buttons").is_some());
    assert_eq!(geom.extra_items.len(), 2); // <h1> MODAL_BANNER + SIDE sibling <td>

    let mut buf = ratatui::buffer::Buffer::empty(area);
    let _ = render_modal_with_layout(
        area,
        60,
        14,
        "Test Modal",
        &bashmenu_tui::ResolvedThemeStyles::default(),
        &mut buf,
        &tpl,
        &flags,
    );
    let rendered: String = (0..area.height)
        .map(|y| {
            (0..area.width)
                .map(|x| buf[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(rendered.contains("MODAL_BANNER"));
    assert!(rendered.contains("SIDE"));

    // 3. Default universal modal loads cleanly
    let def_modal = load_default_modal_layout_kind(ModalLayoutKind::Universal);
    let def_geom = solve_modal_layout_slots(area, &def_modal, TextDir::Ltr, &flags);
    assert!(def_geom.slot("modal-body").is_some());
    assert!(def_geom.slot("modal-buttons").is_some());

    // 4. <tbody border="theme"> renders a visible border box around known slots
    let bordered_tbody_html = r#"<!DOCTYPE html>
<html lang="{locale.lang}" dir="{locale.dir}">
<body border="none" shadow="false" padding="0">
  <table width="100%" height="100%">
    <tbody id="body" flex="1" border="theme">
      <tr><td><object type="modal-body" /></td></tr>
    </tbody>
  </table>
</body></html>"#;
    let btpl = validate_modal_layout_kind(
        ModalLayoutKind::Universal,
        "bordered-tbody",
        bordered_tbody_html,
    )
    .unwrap();
    let mut bbuf = ratatui::buffer::Buffer::empty(area);
    let _ = render_modal_with_layout(
        area,
        40,
        10,
        "Bordered TBody",
        &bashmenu_tui::ResolvedThemeStyles::default(),
        &mut bbuf,
        &btpl,
        &ModalEvalFlags::default(),
    );
    let brendered: String = (0..area.height)
        .map(|y| {
            (0..area.width)
                .map(|x| bbuf[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        brendered.contains('┌') && brendered.contains('┘'),
        "<tbody border=\"theme\"> must render its border box:\n{brendered}"
    );
}

#[test]
fn test_auto_height_measures_wrapped_content_and_border_overhead() {
    use bashmenu_tui::{
        measure_wrapped_text_rows, render_modal_with_layout, solve_modal_layout_slots,
        validate_modal_layout_kind, ModalEvalFlags, ModalLayoutKind, ResolvedThemeStyles,
    };

    assert_eq!(measure_wrapped_text_rows("", 20), 0);
    assert_eq!(measure_wrapped_text_rows("hello world", 20), 1);
    assert_eq!(measure_wrapped_text_rows("one two three four five", 9), 3);
    assert_eq!(measure_wrapped_text_rows("a\nb\nc\nd\ne", 20), 5);

    // Unbordered auto footer: 1 row of text -> 1 row tall; 3 rows -> 3 rows tall
    let plain_html = r#"<!DOCTYPE html><html><body border="theme" padding="0 1 0 1">
      <table width="100%" height="100%">
        <tbody id="body" flex="1"><tr><td><object type="modal-body" flex="1" /></td></tr></tbody>
        <tbody id="footer" height="auto" data-if="has_footer">
          <tr><td><object type="modal-footer" flex="1" overflow="wrap" /></td></tr>
        </tbody>
      </table></body></html>"#;
    let plain_tpl =
        validate_modal_layout_kind(ModalLayoutKind::Universal, "plain", plain_html).unwrap();
    let dlg = Rect::new(0, 0, 30, 14);
    let g1 = solve_modal_layout_slots(
        dlg,
        &plain_tpl,
        TextDir::Ltr,
        &ModalEvalFlags::default()
            .with_flag("has_footer", true)
            .with_wrapped_text("footer", "short"),
    );
    assert_eq!(g1.slot("modal-footer").unwrap().height, 1);

    let g3 = solve_modal_layout_slots(
        dlg,
        &plain_tpl,
        TextDir::Ltr,
        &ModalEvalFlags::default()
            .with_flag("has_footer", true)
            .with_wrapped_text("footer", "line1\nline2\nline3"),
    );
    assert_eq!(g3.slot("modal-footer").unwrap().height, 3);

    // Bordered auto footer: 1 row of text -> 3 rows total (1 inside box);
    // 3 rows of text -> 5 rows total (3 inside box)
    let boxed_html = r#"<!DOCTYPE html><html><body border="theme" padding="0 1 0 1">
      <table width="100%" height="100%">
        <tbody id="body" flex="1"><tr><td><object type="modal-body" flex="1" /></td></tr></tbody>
        <tbody id="footer" height="auto" border="theme" data-if="has_footer">
          <tr><td><object type="modal-footer" flex="1" overflow="wrap" /></td></tr>
        </tbody>
      </table></body></html>"#;
    let boxed_tpl =
        validate_modal_layout_kind(ModalLayoutKind::Universal, "boxed", boxed_html).unwrap();
    let bg1 = solve_modal_layout_slots(
        dlg,
        &boxed_tpl,
        TextDir::Ltr,
        &ModalEvalFlags::default()
            .with_flag("has_footer", true)
            .with_wrapped_text("footer", "[Enter] Select  [Esc] Cancel"),
    );
    // Footer width inside padding(0 1 0 1) is 26; inside box border is 24.
    // "[Enter] Select  [Esc] Cancel" is 28 chars -> wraps to 2 rows -> box is 4 rows, inner slot is 2!
    let f_slot = bg1.slot("modal-footer").expect("boxed modal-footer slot");
    assert_eq!(f_slot.height, 2);

    // Verify the box border actually renders around the footer
    let area = Rect::new(0, 0, 40, 16);
    let mut buf = ratatui::buffer::Buffer::empty(area);
    let rendered_geom = render_modal_with_layout(
        area,
        30,
        14,
        "Boxed Footer",
        &ResolvedThemeStyles::default(),
        &mut buf,
        &boxed_tpl,
        &ModalEvalFlags::default()
            .with_flag("has_footer", true)
            .with_wrapped_text("footer", "short"),
    );
    let inner_f = rendered_geom.slot("modal-footer").unwrap();
    assert_eq!(inner_f.height, 1);
    // Top border of footer box is 1 row above inner_f.y, bottom border is 1 row below
    assert_eq!(buf[(inner_f.x - 1, inner_f.y - 1)].symbol(), "┌");
    assert_eq!(
        buf[(inner_f.x + inner_f.width, inner_f.y + 1)].symbol(),
        "┘"
    );
}

#[test]
fn test_hr_length_window_connects_to_outer_window_border_with_tees() {
    use bashmenu_tui::{
        render_modal_with_layout, validate_modal_layout_kind, ModalEvalFlags, ModalLayoutKind,
        ResolvedThemeStyles,
    };

    let html = r#"<!DOCTYPE html><html><body border="theme" padding="0 2 0 2">
      <table width="100%" height="100%">
        <tbody id="body" flex="1"><tr><td><object type="modal-body" flex="1" /></td></tr></tbody>
        <tbody id="div_win" height="1"><tr><td><hr char="─" length="window" /></td></tr></tbody>
        <tbody id="div_inner" height="1"><tr><td><hr char="─" length="100%" /></td></tr></tbody>
        <tbody id="footer" height="1"><tr><td><object type="modal-footer" flex="1" /></td></tr></tbody>
      </table></body></html>"#;
    let tpl = validate_modal_layout_kind(ModalLayoutKind::Universal, "win-hr", html).unwrap();
    let area = Rect::new(0, 0, 40, 12);
    let mut buf = ratatui::buffer::Buffer::empty(area);
    let geom = render_modal_with_layout(
        area,
        30,
        10,
        "Window HR",
        &ResolvedThemeStyles::default(),
        &mut buf,
        &tpl,
        &ModalEvalFlags::default(),
    );
    let win = geom.window_rect;
    let div_win_y = geom.dividers[0].0.y;
    let div_inner_y = geom.dividers[1].0.y;

    // length="window" connects to outer window left & right borders with ├ and ┤
    assert_eq!(buf[(win.x, div_win_y)].symbol(), "├");
    assert_eq!(buf[(win.x + win.width - 1, div_win_y)].symbol(), "┤");
    // Padding column next to outer border is filled with ─
    assert_eq!(buf[(win.x + 1, div_win_y)].symbol(), "─");

    // length="100%" stays inside padding and leaves outer border walls untouched as │
    assert_eq!(buf[(win.x, div_inner_y)].symbol(), "│");
    assert_eq!(buf[(win.x + win.width - 1, div_inner_y)].symbol(), "│");
    assert_eq!(buf[(win.x + 1, div_inner_y)].symbol(), " ");
    assert_eq!(buf[(geom.inner_rect.x, div_inner_y)].symbol(), "─");

    // body border="none" with length="window" draws full width without T-junctions
    let borderless_html = r#"<!DOCTYPE html><html><body border="none" padding="0 2 0 2">
      <table width="100%" height="100%">
        <tbody id="body" flex="1"><tr><td><object type="modal-body" flex="1" /></td></tr></tbody>
        <tbody id="div_win" height="1"><tr><td><hr char="─" length="window" /></td></tr></tbody>
      </table></body></html>"#;
    let bl_tpl =
        validate_modal_layout_kind(ModalLayoutKind::Universal, "bl-hr", borderless_html).unwrap();
    let mut bl_buf = ratatui::buffer::Buffer::empty(area);
    let bl_geom = render_modal_with_layout(
        area,
        30,
        10,
        "Borderless",
        &ResolvedThemeStyles::default(),
        &mut bl_buf,
        &bl_tpl,
        &ModalEvalFlags::default(),
    );
    let bl_win = bl_geom.window_rect;
    let bl_y = bl_geom.dividers[0].0.y;
    assert_eq!(bl_buf[(bl_win.x, bl_y)].symbol(), "─");
    assert_eq!(bl_buf[(bl_win.x + bl_win.width - 1, bl_y)].symbol(), "─");
}

#[test]
fn test_modal_body_scrollbar_html_attribute() {
    use bashmenu_tui::{
        solve_modal_layout_slots, validate_modal_layout_kind, ModalEvalFlags, ModalLayoutKind,
    };
    use ratatui::layout::Rect;

    let area = Rect::new(0, 0, 60, 20);

    // 1. Explicit scrollbar="false" on <td id="modal-body">
    let html_td_false = r#"<!DOCTYPE html>
    <html lang="{locale.lang}" dir="{locale.dir}">
      <body border="theme">
        <table width="100%" height="100%">
          <tbody id="body" flex="1">
            <tr><td id="modal-body" scrollbar="false"><object type="modal-body" flex="1" /></td></tr>
          </tbody>
        </table>
      </body>
    </html>"#;
    let tpl_false =
        validate_modal_layout_kind(ModalLayoutKind::Universal, "sb-false", html_td_false).unwrap();
    let geom_false =
        solve_modal_layout_slots(area, &tpl_false, TextDir::Ltr, &ModalEvalFlags::default());
    assert!(!geom_false.slot_scrollbar("modal-body", true));
    assert!(!geom_false.slot_scrollbar("modal-body", false));

    // 2. Explicit scrollbar="true" on <object type="modal-body">
    let html_obj_true = r#"<!DOCTYPE html>
    <html lang="{locale.lang}" dir="{locale.dir}">
      <body border="theme">
        <table width="100%" height="100%">
          <tbody id="body" flex="1">
            <tr><td><object type="modal-body" flex="1" scrollbar="true" /></td></tr>
          </tbody>
        </table>
      </body>
    </html>"#;
    let tpl_true =
        validate_modal_layout_kind(ModalLayoutKind::Universal, "sb-true", html_obj_true).unwrap();
    let geom_true =
        solve_modal_layout_slots(area, &tpl_true, TextDir::Ltr, &ModalEvalFlags::default());
    assert!(geom_true.slot_scrollbar("modal-body", false));
    assert!(geom_true.slot_scrollbar("modal-body", true));

    // 3. Omitted scrollbar attribute falls back to the caller's default
    let html_default = r#"<!DOCTYPE html>
    <html lang="{locale.lang}" dir="{locale.dir}">
      <body border="theme">
        <table width="100%" height="100%">
          <tbody id="body" flex="1">
            <tr><td><object type="modal-body" flex="1" /></td></tr>
          </tbody>
        </table>
      </body>
    </html>"#;
    let tpl_def =
        validate_modal_layout_kind(ModalLayoutKind::Universal, "sb-def", html_default).unwrap();
    let geom_def =
        solve_modal_layout_slots(area, &tpl_def, TextDir::Ltr, &ModalEvalFlags::default());
    assert!(geom_def.slot_scrollbar("modal-body", true));
    assert!(!geom_def.slot_scrollbar("modal-body", false));
}

#[test]
fn test_solve_vertical_sections_reserves_flex_min_height_over_rigid_sections() {
    let html = r#"<!DOCTYPE html>
    <html>
      <body>
        <table width="100%" height="100%">
          <tbody id="header" height="8"><tr><td>Header</td></tr></tbody>
          <tbody id="status" height="10"><tr><td>Status</td></tr></tbody>
          <tbody id="menu" flex="1" min-height="7" scroll="vertical" border="theme">
            <tr data-for="item"><td data-slot="label" flex="1"></td></tr>
          </tbody>
        </table>
      </body>
    </html>"#;
    let tpl = parse_layout_template("flex-min-reserve", html).expect("parse");

    // On a 20-row inner viewport, rigid sections want 18 rows total, which would
    // leave only 2 rows unless #menu's min-height="7" is reserved first.
    let solved = solve_vertical_sections(Rect::new(0, 0, 80, 20), &tpl.body.sections, |_| {
        SectionEval {
            visible: true,
            content_height: 1,
            expanded: false,
        }
    });
    let menu_h = solved
        .iter()
        .find(|(idx, _)| tpl.body.sections[*idx].id.as_deref() == Some("menu"))
        .map(|(_, r)| r.height)
        .expect("menu rect");
    assert_eq!(
        menu_h, 7,
        "flex #menu must keep its declared min-height=7 even when rigid sections want 18 of 20 rows"
    );

    // Sibling flex section without min-height must not steal from a floored flex section.
    let html_two_flex = r#"<!DOCTYPE html>
    <html>
      <body>
        <table width="100%" height="100%">
          <tbody id="spacer" flex="1"><tr><td></td></tr></tbody>
          <tbody id="menu" flex="1" min-height="7" scroll="vertical" border="theme">
            <tr data-for="item"><td data-slot="label" flex="1"></td></tr>
          </tbody>
        </table>
      </body>
    </html>"#;
    let tpl2 = parse_layout_template("two-flex-floor", html_two_flex).expect("parse");
    let solved2 = solve_vertical_sections(Rect::new(0, 0, 80, 10), &tpl2.body.sections, |_| {
        SectionEval {
            visible: true,
            content_height: 1,
            expanded: false,
        }
    });
    let spacer_h = solved2
        .iter()
        .find(|(idx, _)| tpl2.body.sections[*idx].id.as_deref() == Some("spacer"))
        .map(|(_, r)| r.height)
        .expect("spacer rect");
    let menu_h2 = solved2
        .iter()
        .find(|(idx, _)| tpl2.body.sections[*idx].id.as_deref() == Some("menu"))
        .map(|(_, r)| r.height)
        .expect("menu rect");
    assert!(
        menu_h2 >= 7,
        "floored flex #menu must get >= 7 rows (got {menu_h2}, spacer={spacer_h})"
    );
    assert_eq!(spacer_h + menu_h2, 10);
}

#[test]
fn test_natural_section_height_subtracts_sibling_auto_width_for_flex_wrap() {
    use bashmenu_tui::layout::natural_section_content_height_for_width;

    // Clock column (thin font + date + border="right" + padding="0 2 0 2") claims ~34 cols.
    // Right flex="1" column has a 55-char paragraph that fits on 1 line at 80 cols,
    // but MUST wrap to 2 lines once the 34-col clock sibling is subtracted (46 cols -> 42 inner).
    let html = r#"<!DOCTYPE html>
    <html>
      <body>
        <table width="100%" height="100%">
          <tbody id="header" height="auto" border="theme">
            <tr>
              <td id="clock-col" width="auto" border="right" padding="0 2 0 2">
                <object type="clock" font="thin" format="24h" seconds="true" date="true" />
              </td>
              <td id="info-col" flex="1" padding="0 2 0 2">
                <p>Alpha Bravo Charlie Delta Echo Foxtrot Golf Hotel India</p>
                <p>Line two</p>
                <p>Line three</p>
                <p>Line four</p>
              </td>
            </tr>
          </tbody>
          <tbody id="menu" flex="1">
            <tr data-for="item"><td data-slot="label" flex="1"></td></tr>
          </tbody>
        </table>
      </body>
    </html>"#;
    let tpl = parse_layout_template("sibling-wrap", html).expect("parse");
    let header = &tpl.body.sections[0];
    // At 80 cols total (78 inner after border="theme"):
    // clock takes ~34 cols, info gets ~44 cols (40 inner after padding="0 2 0 2").
    // The 55-char paragraph wraps to 2 rows + 3 other lines = 5 rows (> 4-row clock).
    let h_narrow = natural_section_content_height_for_width(header, None, None, Some(80));
    assert!(
        h_narrow >= 5,
        "expected wrapped info column to expand header content height to >= 5 rows at 80 cols, got {h_narrow}"
    );
    // At 120 cols total, info has plenty of room so all 4 lines stay single-line (4 rows).
    let h_wide = natural_section_content_height_for_width(header, None, None, Some(120));
    assert_eq!(
        h_wide, 4,
        "expected 4-row header content height at 120 cols, got {h_wide}"
    );
}

#[test]
fn test_generic_html_layout_cells_receive_live_window_dimensions() {
    use bashmenu_core::{MenuItem, MenuItemType, MenuSchema};
    use bashmenu_tui::{MenuView, ResolvedThemeStyles};
    use ratatui::buffer::Buffer;

    let html = r#"<!DOCTYPE html>
    <html>
      <body border="theme">
        <table width="100%" height="100%">
          <tbody id="dims" height="auto">
            <tr><td>DIM={window_width}x{window_height}</td></tr>
          </tbody>
          <tbody id="menu" flex="1">
            <tr data-for="item"><td data-slot="label" flex="1"></td></tr>
          </tbody>
        </table>
      </body>
    </html>"#;
    let tpl = parse_layout_template("live-dims", html).expect("parse");

    let mut view = MenuView::new(
        MenuSchema {
            title: "Dims Test".to_string(),
            items: vec![MenuItem {
                label: "Item 1".to_string(),
                r#type: MenuItemType::Command,
                command: Some("echo hi".to_string()),
                ..MenuItem::default()
            }],
            ..MenuSchema::default()
        },
        ResolvedThemeStyles::default(),
        false,
        String::new(),
    )
    .with_layout(tpl);

    let area = Rect::new(0, 0, 114, 38);
    let mut buf = Buffer::empty(area);
    view.render(area, &mut buf);

    let mut rendered = String::new();
    for y in 0..area.height {
        for x in 0..area.width {
            rendered.push_str(buf[(x, y)].symbol());
        }
        rendered.push('\n');
    }
    assert!(
        !rendered.contains("DIM=80x24"),
        "HTML layout cell must not render hardcoded 80x24 dimensions:\n{rendered}"
    );
    assert!(
        rendered.contains("DIM=114x38") || rendered.contains("DIM=112x36"),
        "HTML layout cell must render live window dimensions (got buffer without 114x38/112x36):\n{rendered}"
    );
}

#[test]
fn test_four_square_nested_table_connects_left_right_tees_and_center_cross() {
    use bashmenu_core::{MenuItem, MenuItemType, MenuSchema};
    use bashmenu_tui::{MenuView, ResolvedThemeStyles};
    use ratatui::buffer::Buffer;

    let html = r#"<!DOCTYPE html>
    <html>
      <body border="theme">
        <table width="100%" height="100%">
          <tbody id="bottom-panel" flex="1" border="theme">
            <tr>
              <td width="30%" border="right">
                <table>
                  <tbody id="menu" flex="1" scroll="vertical">
                    <tr data-for="item"><td data-slot="label" flex="1"></td></tr>
                  </tbody>
                </table>
              </td>
              <td id="panel-telemetry" flex="1">
                <table>
                  <tbody id="panel-resources" height="auto" border="bottom">
                    <tr>
                      <td id="panel-storage" width="50%" border="right"><p>Storage</p></td>
                      <td id="panel-procs" flex="1"><p>Procs</p></td>
                    </tr>
                  </tbody>
                  <tbody id="panel-activity" flex="1">
                    <tr>
                      <td id="panel-notes" width="50%" border="right"><p>Notes</p></td>
                      <td id="panel-alerts" flex="1"><p>Alerts</p></td>
                    </tr>
                  </tbody>
                </table>
              </td>
            </tr>
          </tbody>
        </table>
      </body>
    </html>"#;

    let tpl = parse_layout_template("four-square", html).expect("parse");
    let mut view = MenuView::new(
        MenuSchema {
            title: "Four Square".to_string(),
            items: vec![
                MenuItem {
                    label: "Item 1".to_string(),
                    r#type: MenuItemType::Command,
                    command: Some("echo 1".to_string()),
                    ..MenuItem::default()
                },
                MenuItem {
                    label: "Item 2".to_string(),
                    r#type: MenuItemType::Command,
                    command: Some("echo 2".to_string()),
                    ..MenuItem::default()
                },
            ],
            ..MenuSchema::default()
        },
        ResolvedThemeStyles::default(),
        false,
        String::new(),
    )
    .with_layout(tpl);

    let area = Rect::new(0, 0, 80, 14);
    let mut buf = Buffer::empty(area);
    view.render(area, &mut buf);

    let rows: Vec<String> = (0..area.height)
        .map(|y| {
            (0..area.width)
                .map(|x| buf[(x, y)].symbol())
                .collect::<String>()
        })
        .collect();
    let full = rows.join("\n");

    // Locate the middle horizontal divider row inside the 2x2 four-square panel.
    let mid_row = rows
        .iter()
        .find(|r| r.contains('├') && r.contains('┼') && r.contains('┤'))
        .unwrap_or_else(|| {
            panic!("expected middle 2x2 divider row with ├, ┼, and ┤, got:\n{full}")
        });
    assert!(
        !mid_row.contains('┴'),
        "center 4-way junction must be ┼, not ┴:\n{full}"
    );

    // Outer top border of #bottom-panel must have 2 top tees (menu divider + 2x2 divider).
    let top_panel_row = rows
        .iter()
        .find(|r| r.contains('┌') && r.contains('┬') && r.contains('┐'))
        .unwrap_or_else(|| panic!("expected #bottom-panel top border with ┬:\n{full}"));
    assert_eq!(
        top_panel_row.chars().filter(|&c| c == '┬').count(),
        2,
        "expected 2 top tees (menu divider + 2x2 divider):\n{full}"
    );

    // Outer bottom border of #bottom-panel must have 2 bottom tees (menu divider + 2x2 divider).
    let bot_panel_row = rows
        .iter()
        .find(|r| r.contains('└') && r.contains('┴') && r.contains('┘'))
        .unwrap_or_else(|| panic!("expected #bottom-panel bottom border with ┴:\n{full}"));
    assert_eq!(
        bot_panel_row.chars().filter(|&c| c == '┴').count(),
        2,
        "expected 2 bottom tees (menu divider + 2x2 divider):\n{full}"
    );
}

#[test]
fn test_resolve_cross_and_heavy_tees() {
    use bashmenu_tui::borders::ResolvedWindowBorders;

    assert_eq!(ResolvedWindowBorders::resolve_cross("─", "│", "+"), "┼");
    assert_eq!(ResolvedWindowBorders::resolve_cross("═", "│", "+"), "╪");
    assert_eq!(ResolvedWindowBorders::resolve_cross("─", "║", "+"), "╫");
    assert_eq!(ResolvedWindowBorders::resolve_cross("═", "║", "+"), "╬");
    assert_eq!(ResolvedWindowBorders::resolve_cross("━", "│", "+"), "┿");
    assert_eq!(ResolvedWindowBorders::resolve_cross("━", "┃", "+"), "╋");
    assert_eq!(ResolvedWindowBorders::resolve_cross("─", "┃", "+"), "╂");
    assert_eq!(ResolvedWindowBorders::resolve_cross("-", "|", "+"), "+");

    assert_eq!(ResolvedWindowBorders::resolve_left_tee("┃", "━", "+"), "┣");
    assert_eq!(ResolvedWindowBorders::resolve_right_tee("┃", "━", "+"), "┫");
    assert_eq!(ResolvedWindowBorders::resolve_left_tee("│", "━", "+"), "┝");
    assert_eq!(ResolvedWindowBorders::resolve_right_tee("│", "━", "+"), "┥");
}

#[test]
fn test_nested_p_inside_td_preserves_context_placeholder_expansion() {
    use bashmenu_tui::{
        parse_layout_template, render_generic_layout_section_with_context,
        render_generic_leaf_cell_with_context, solve_section_tree, LayoutTextContext,
        ResolvedThemeStyles, SectionEval, SolvedTreeNode,
    };

    let html = r#"<!DOCTYPE html>
<html>
<body>
  <table width="100%" height="100%">
    <tbody id="context-bar" height="1">
      <tr>
        <td id="ctx-path" flex="1" overflow="truncate" token="accent"><b>{menu.path}</b></td>
        <td id="ctx-data" width="16" align="center" token="text">
          <p overflow="marquee">{menu.data}</p>
        </td>
        <td id="ctx-meta" width="14" align="end" token="gutter">[{menu.index}/{menu.count}]</td>
      </tr>
    </tbody>
  </table>
</body>
</html>"#;

    let tpl = parse_layout_template("nested-ctx", html).expect("template should parse");
    let area = Rect::new(0, 0, 60, 1);
    let solved = solve_section_tree(area, &tpl.body.sections, TextDir::Ltr, &|_| SectionEval {
        visible: true,
        content_height: 1,
        expanded: false,
    });

    let overflow_flag = std::cell::Cell::new(false);
    let text_ctx = LayoutTextContext {
        menu_path: Some("Main > Tools".to_string()),
        menu_data: Some("curl -s https://example.invalid | pv -q -L 2000".to_string()),
        menu_index: Some(2),
        menu_count: Some(9),
        marquee_offset: 0,
        marquee_char: Some(" "),
        marquee_gap: Some(3),
        marquee_overflow: Some(&overflow_flag),
        ..LayoutTextContext::default()
    };

    let styles = ResolvedThemeStyles::default();
    let mut buf = ratatui::buffer::Buffer::empty(area);
    for node in solved {
        match node {
            SolvedTreeNode::LeafCell {
                cell,
                row_token,
                section_token,
                rect,
            } => {
                render_generic_leaf_cell_with_context(
                    rect,
                    cell,
                    row_token,
                    section_token,
                    TextDir::Ltr,
                    &styles,
                    Some(&text_ctx),
                    &mut buf,
                );
            }
            SolvedTreeNode::Section { section, rect } => {
                render_generic_layout_section_with_context(
                    rect,
                    section,
                    TextDir::Ltr,
                    &styles,
                    Some(&text_ctx),
                    &mut buf,
                );
            }
            SolvedTreeNode::BorderBox { .. } => {}
        }
    }

    let line: String = (0..area.width)
        .map(|x| buf[(x, 0)].symbol())
        .collect::<String>();
    assert!(
        line.contains("Main > Tools"),
        "sibling LeafCell must expand {{menu.path}}, got: {line:?}"
    );
    assert!(
        line.contains("[2/9]"),
        "sibling LeafCell must expand {{menu.index}}/{{menu.count}}, got: {line:?}"
    );
    assert!(
        line.contains("curl -s"),
        "nested <p> must expand {{menu.data}}, got: {line:?}"
    );
    assert!(
        !line.contains("{menu."),
        "no unexpanded placeholders should remain, got: {line:?}"
    );
    assert!(
        overflow_flag.get(),
        "overflowing <p overflow=\"marquee\"> should set marquee_overflow flag"
    );
}

#[test]
fn test_layout_static_text_overflow_marquee_scrolls_and_flags_overflow() {
    use bashmenu_tui::{
        parse_layout_template, render_generic_layout_section_with_context, LayoutTextContext,
        ResolvedThemeStyles,
    };

    let html = r#"<!DOCTYPE html>
<html>
<body>
  <table width="100%" height="100%">
    <tbody id="bar" height="1">
      <tr>
        <td id="mq" width="12" overflow="marquee" token="text">{menu.data}</td>
      </tr>
    </tbody>
  </table>
</body>
</html>"#;

    let tpl = parse_layout_template("marquee-td", html).expect("template should parse");
    let sec = &tpl.body.sections[0];
    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 12, 1);

    // 1. Short text: fits without scrolling and must NOT set marquee_overflow.
    let short_flag = std::cell::Cell::new(false);
    let short_ctx = LayoutTextContext {
        menu_data: Some("ShortTag".to_string()),
        marquee_offset: 3,
        marquee_char: Some(" "),
        marquee_gap: Some(3),
        marquee_overflow: Some(&short_flag),
        ..LayoutTextContext::default()
    };
    let mut short_buf = ratatui::buffer::Buffer::empty(area);
    render_generic_layout_section_with_context(
        area,
        sec,
        TextDir::Ltr,
        &styles,
        Some(&short_ctx),
        &mut short_buf,
    );
    let short_line: String = (0..area.width)
        .map(|x| short_buf[(x, 0)].symbol())
        .collect::<String>();
    assert_eq!(short_line.trim_end(), "ShortTag");
    assert!(
        !short_flag.get(),
        "short text must not trigger marquee_overflow"
    );

    // 2. Long text: sets marquee_overflow and shifts slice as marquee_offset advances.
    let long_flag_0 = std::cell::Cell::new(false);
    let ctx_0 = LayoutTextContext {
        menu_data: Some("ABCDEFGHIJKLMNOPQRST".to_string()),
        marquee_offset: 0,
        marquee_char: Some(" "),
        marquee_gap: Some(3),
        marquee_overflow: Some(&long_flag_0),
        ..LayoutTextContext::default()
    };
    let mut buf_0 = ratatui::buffer::Buffer::empty(area);
    render_generic_layout_section_with_context(
        area,
        sec,
        TextDir::Ltr,
        &styles,
        Some(&ctx_0),
        &mut buf_0,
    );
    let line_0: String = (0..area.width)
        .map(|x| buf_0[(x, 0)].symbol())
        .collect::<String>();
    assert_eq!(line_0, "ABCDEFGHIJKL");
    assert!(long_flag_0.get());

    let long_flag_4 = std::cell::Cell::new(false);
    let ctx_4 = LayoutTextContext {
        menu_data: Some("ABCDEFGHIJKLMNOPQRST".to_string()),
        marquee_offset: 4,
        marquee_char: Some(" "),
        marquee_gap: Some(3),
        marquee_overflow: Some(&long_flag_4),
        ..LayoutTextContext::default()
    };
    let mut buf_4 = ratatui::buffer::Buffer::empty(area);
    render_generic_layout_section_with_context(
        area,
        sec,
        TextDir::Ltr,
        &styles,
        Some(&ctx_4),
        &mut buf_4,
    );
    let line_4: String = (0..area.width)
        .map(|x| buf_4[(x, 0)].symbol())
        .collect::<String>();
    assert_eq!(line_4, "EFGHIJKLMNOP");
    assert!(long_flag_4.get());
}

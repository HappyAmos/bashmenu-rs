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
    assert_eq!(menu.height, SizeSpec::Flex(1));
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
    assert_eq!(normal[0].1.height, 18); // flex menu
    assert_eq!(normal[1].1.height, 1); // plugins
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
    assert!(found.contains(&"top-status".to_string()));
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
        load_named_menu_layout(Some("top-status"), Some(defaults_dir.as_path()), None);
    assert!(warn.is_none(), "unexpected warning: {warn:?}");
    assert_eq!(
        top_status.gutter_mode(),
        GutterLayoutMode::TopStatusBottomHelp
    );
    let mut view = MenuView::new(
        MenuSchema {
            title: "Top Status".to_string(),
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
    // Menu starts at y = 3 (after top border + status + status divider) + pad_top (1) = y 4
    assert_eq!(
        view.hit_map().hit_test(10, 4),
        Some(&HitTarget::MenuItem(0))
    );
    // Bottom help gutter spans full width at y = 18
    assert_eq!(
        view.hit_map().hit_test(70, 18),
        Some(&HitTarget::HelpGutter)
    );

    let _ = std::fs::remove_dir_all(&tmp_root);
}

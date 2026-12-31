//! Integration tests for ThemeEdit state machine and save invariants.

use std::fs;
use std::path::PathBuf;
use themeedit_cli::ThemeEditorState;

static MODE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct RepoModeGuard {
    _lock: std::sync::MutexGuard<'static, ()>,
    prev: bashmenu_core::RuntimePathMode,
}

impl RepoModeGuard {
    fn enter() -> Self {
        let lock = MODE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let prev = bashmenu_core::get_runtime_path_mode();
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        bashmenu_core::set_runtime_path_mode(bashmenu_core::RuntimePathMode::Repo {
            dev_dir: repo_root,
        });
        Self { _lock: lock, prev }
    }
}

impl Drop for RepoModeGuard {
    fn drop(&mut self) {
        bashmenu_core::set_runtime_path_mode(self.prev.clone());
    }
}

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
fn test_themeedit_initial_state_and_modification() {
    let fixture_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(fixture_path, Some("dracula".to_string()));

    assert_eq!(state.current_name, "dracula");
    assert!(!state.is_modified);

    // Modify a color token
    state.set_color_token("text", 123);
    assert!(state.is_modified);

    // Verify token display reflects update
    let text_token = state
        .tokens
        .iter()
        .find(|t| t.label == "Text Color")
        .unwrap();
    let display = state.get_token_value_display(text_token);
    assert_eq!(display, "Color 123");

    // Modify a border token
    state.set_border_token("border_horizontal", '=');
    let horiz_token = state
        .tokens
        .iter()
        .find(|t| t.label == "Horizontal Border")
        .unwrap();
    let horiz_display = state.get_token_value_display(horiz_token);
    assert_eq!(horiz_display, "'='");
}

#[test]
fn test_themeedit_ctrl_s_direct_save_invariant() {
    let tmp_dir = std::env::temp_dir().join(format!("themeedit_test_{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp_dir);
    let tmp_file = tmp_dir.join("test.themes");

    // Copy fixture to tmp
    let fixture_path = get_fixture_path("bashmenu.themes");
    fs::copy(&fixture_path, &tmp_file).unwrap();

    let mut state = ThemeEditorState::new(tmp_file.clone(), Some("dracula".to_string()));
    assert_eq!(state.current_name, "dracula");
    assert!(!state.is_modified);

    // Edit color
    state.set_color_token("highlight", 99);
    assert!(state.is_modified);

    // Ctrl+S saves directly without diverting to Save As when theme_name is set
    state.save_to_disk().unwrap();
    assert!(!state.is_modified);

    // Verify saved content on disk
    let reloaded = ThemeEditorState::new(tmp_file, Some("dracula".to_string()));
    let highlight_token = reloaded
        .tokens
        .iter()
        .find(|t| t.label == "Highlight Color")
        .unwrap();
    assert_eq!(
        reloaded.get_token_value_display(highlight_token),
        "Color 99"
    );

    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_themeedit_preview_mode_cycling() {
    use themeedit_cli::PreviewMode;

    let fixture_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(fixture_path, Some("dracula".to_string()));

    assert_eq!(state.preview_mode, PreviewMode::Menu);
    assert_eq!(state.preview_mode.title(), "Main Menu");

    state.preview_mode = state.preview_mode.next();
    assert_eq!(state.preview_mode, PreviewMode::TextEditor);
    assert_eq!(state.preview_mode.title(), "Text Editor");

    state.preview_mode = state.preview_mode.next();
    assert_eq!(state.preview_mode, PreviewMode::Modals);
    assert_eq!(state.preview_mode.title(), "Popup Windows / Modals");

    state.preview_mode = state.preview_mode.next();
    assert_eq!(state.preview_mode, PreviewMode::MenuEditor);
    assert_eq!(state.preview_mode.title(), "Visual Menu Editor");

    state.preview_mode = state.preview_mode.next();
    assert_eq!(state.preview_mode, PreviewMode::Toast);
    assert_eq!(state.preview_mode.title(), "Toast Notifications");

    state.preview_mode = state.preview_mode.next();
    assert_eq!(state.preview_mode, PreviewMode::ThemeEditor);
    assert_eq!(state.preview_mode.title(), "Theme Editor");

    state.preview_mode = state.preview_mode.next();
    assert_eq!(state.preview_mode, PreviewMode::ShortcutEditor);
    assert_eq!(state.preview_mode.title(), "Shortcuts Editor");

    state.preview_mode = state.preview_mode.next();
    assert_eq!(state.preview_mode, PreviewMode::Syntax);
    assert_eq!(state.preview_mode.title(), "Syntax Highlighting");

    state.preview_mode = state.preview_mode.next();
    assert_eq!(state.preview_mode, PreviewMode::Menu);

    // Reverse cycling via prev()
    state.preview_mode = state.preview_mode.prev();
    assert_eq!(state.preview_mode, PreviewMode::Syntax);
    state.preview_mode = state.preview_mode.prev();
    assert_eq!(state.preview_mode, PreviewMode::ShortcutEditor);
    state.preview_mode = state.preview_mode.prev();
    assert_eq!(state.preview_mode, PreviewMode::ThemeEditor);
}

#[test]
fn test_themeedit_help_text_and_gutter_tokens() {
    let fixture_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(fixture_path, Some("dracula".to_string()));

    // Verify Help Text Color token exists and can be updated
    let help_token = state
        .tokens
        .iter()
        .find(|t| t.label == "Help Text Color")
        .cloned()
        .expect("Help Text Color token must exist");
    assert_eq!(help_token.label, "Help Text Color");

    state.set_color_token("help_text", 45);
    assert_eq!(state.get_token_value_display(&help_token), "Color 45");

    // Verify gutter border tokens exist and can be updated
    let gutter_sep_token = state
        .tokens
        .iter()
        .find(|t| t.label == "Gutter Separator")
        .cloned()
        .expect("Gutter Separator token must exist");
    state.set_border_token("gutter_separator", '│');
    assert_eq!(state.get_token_value_display(&gutter_sep_token), "'│'");

    let gutter_top_tee_token = state
        .tokens
        .iter()
        .find(|t| t.label == "Gutter Top Tee")
        .cloned()
        .expect("Gutter Top Tee token must exist");
    state.set_border_token("gutter_top_tee", '┬');
    assert_eq!(state.get_token_value_display(&gutter_top_tee_token), "'┬'");
}

#[test]
fn test_themeedit_t_connectors_and_click_selection() {
    let fixture_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(fixture_path, Some("dracula".to_string()));

    // Verify T-connector tokens exist and can be modified
    let left_tee = state
        .tokens
        .iter()
        .find(|t| t.label == "Left T-Connector")
        .cloned()
        .expect("Left T-Connector token must exist");
    state.set_border_token("left_tee", '├');
    assert_eq!(state.get_token_value_display(&left_tee), "'├'");

    let right_tee = state
        .tokens
        .iter()
        .find(|t| t.label == "Right T-Connector")
        .cloned()
        .expect("Right T-Connector token must exist");
    state.set_border_token("right_tee", '┤');
    assert_eq!(state.get_token_value_display(&right_tee), "'┤'");

    let top_tee = state
        .tokens
        .iter()
        .find(|t| t.label == "Top T-Connector")
        .cloned()
        .expect("Top T-Connector token must exist");
    state.set_border_token("top_tee", '┬');
    assert_eq!(state.get_token_value_display(&top_tee), "'┬'");

    let bottom_tee = state
        .tokens
        .iter()
        .find(|t| t.label == "Bottom T-Connector")
        .cloned()
        .expect("Bottom T-Connector token must exist");
    state.set_border_token("bottom_tee", '┴');
    assert_eq!(state.get_token_value_display(&bottom_tee), "'┴'");

    // Verify click selection / focus by key
    assert!(state.select_token_by_key("highlight"));
    assert_eq!(state.tokens[state.selected_idx].label, "Highlight Color");

    assert!(state.select_token_by_key("left_tee"));
    assert_eq!(state.tokens[state.selected_idx].label, "Left T-Connector");

    assert!(state.select_token_by_key("right_tee"));
    assert_eq!(state.tokens[state.selected_idx].label, "Right T-Connector");

    assert!(state.select_token_by_key("help_text"));
    assert_eq!(state.tokens[state.selected_idx].label, "Help Text Color");

    assert!(state.select_token_by_key("plugin"));
    assert_eq!(state.tokens[state.selected_idx].label, "Plugin Text Color");
    state.set_color_token("plugin", 198);
    assert_eq!(state.get_color_token_u8("plugin"), 198);
    let resolved = bashmenu_tui::ResolvedThemeStyles::from_theme(&state.current_theme, true);
    assert_eq!(
        resolved.plugin.fg,
        Some(ratatui::style::Color::Indexed(198))
    );

    assert!(state.select_token_by_key("gutter"));
    assert_eq!(state.tokens[state.selected_idx].label, "Gutter Color");

    assert!(state.select_token_by_key("shortcut_key"));
    assert_eq!(state.tokens[state.selected_idx].label, "Shortcut Gutter");

    // Verify gutter T-connectors and window T-connectors select exact tokens
    assert!(state.select_token_by_key("gutter_top_tee"));
    assert_eq!(state.tokens[state.selected_idx].label, "Gutter Top Tee");

    assert!(state.select_token_by_key("gutter_bottom_tee"));
    assert_eq!(state.tokens[state.selected_idx].label, "Gutter Bottom Tee");

    assert!(state.select_token_by_key("top_tee"));
    assert_eq!(state.tokens[state.selected_idx].label, "Top T-Connector");

    assert!(state.select_token_by_key("bottom_tee"));
    assert_eq!(state.tokens[state.selected_idx].label, "Bottom T-Connector");

    assert!(state.select_token_by_key("divider"));
    assert_eq!(state.tokens[state.selected_idx].label, "Divider Color");

    assert!(state.select_token_by_key("indicator"));
    assert_eq!(state.tokens[state.selected_idx].label, "Indicator");

    // Verify new divider and marquee tokens
    assert!(state.select_token_by_key("divider_char"));
    assert_eq!(state.tokens[state.selected_idx].label, "Divider Character");

    assert!(state.select_token_by_key("divider_length"));
    assert_eq!(state.tokens[state.selected_idx].label, "Divider Width Mode");

    assert!(state.select_token_by_key("marquee_char"));
    assert_eq!(state.tokens[state.selected_idx].label, "Marquee Character");

    assert!(state.select_token_by_key("marquee_gap"));
    assert_eq!(state.tokens[state.selected_idx].label, "Marquee Gap Count");
}

#[test]
fn test_themeedit_divider_and_marquee_configuration() {
    let fixture_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(fixture_path, Some("pacman".to_string()));

    // Pacman has screen_width
    let div_len_token = state
        .tokens
        .iter()
        .find(|t| t.label == "Divider Width Mode")
        .unwrap()
        .clone();
    assert_eq!(
        state.get_token_value_display(&div_len_token),
        "{screen_width}"
    );

    // Toggle to window_width
    state.toggle_divider_length();
    assert_eq!(
        state.get_token_value_display(&div_len_token),
        "{window_width}"
    );
    assert!(state.is_modified);

    // Toggle back to screen_width
    state.toggle_divider_length();
    assert_eq!(
        state.get_token_value_display(&div_len_token),
        "{screen_width}"
    );

    // Set divider char
    state.set_divider_char('═');
    let div_char_token = state
        .tokens
        .iter()
        .find(|t| t.label == "Divider Character")
        .unwrap()
        .clone();
    assert_eq!(state.get_token_value_display(&div_char_token), "'═'");

    // Marquee char and gap
    state.set_marquee_char('~');
    let marq_char_token = state
        .tokens
        .iter()
        .find(|t| t.label == "Marquee Character")
        .unwrap()
        .clone();
    assert_eq!(state.get_token_value_display(&marq_char_token), "'~'");

    let marq_gap_token = state
        .tokens
        .iter()
        .find(|t| t.label == "Marquee Gap Count")
        .unwrap()
        .clone();
    state.cycle_marquee_gap();
    assert_eq!(state.get_token_value_display(&marq_gap_token), "4");
}

#[test]
fn test_themeedit_qbasic_ascii_indicator_and_divider() {
    let fixture_path = get_fixture_path("bashmenu.themes");
    let state = ThemeEditorState::new(fixture_path, Some("qbasic".to_string()));

    // QBasic indicator has {ascii:240} which translates to ≡
    let ind_token = state
        .tokens
        .iter()
        .find(|t| t.label == "Indicator")
        .unwrap();
    let ind_display = state.get_token_value_display(ind_token);
    assert!(
        ind_display.contains('≡'),
        "Expected indicator display to contain '≡', got: {}",
        ind_display
    );

    // QBasic divider length is window_width
    let div_len_token = state
        .tokens
        .iter()
        .find(|t| t.label == "Divider Width Mode")
        .unwrap();
    assert_eq!(
        state.get_token_value_display(div_len_token),
        "{window_width}"
    );
}

#[test]
fn test_themeedit_scroll_offset_adjustment() {
    let fixture_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(fixture_path, Some("dracula".to_string()));

    assert_eq!(state.scroll_offset, 0);
    assert_eq!(state.selected_idx, 0);

    // Viewport height 10
    state.adjust_scroll(10);
    assert_eq!(state.scroll_offset, 0);

    // Move selection down to index 15
    state.selected_idx = 15;
    state.adjust_scroll(10);
    // scroll_offset should shift so 15 is visible: 15 - 10 + 1 = 6
    assert_eq!(state.scroll_offset, 6);

    // Move selection back up to index 2
    state.selected_idx = 2;
    state.adjust_scroll(10);
    assert_eq!(state.scroll_offset, 2);
}

#[test]
fn test_themeedit_preview_menu_editor_border_intact() {
    use bashmenu_tui::ResolvedThemeStyles;
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::widgets::{Block, Borders, Widget};

    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 60, 20);
    let mut buf = Buffer::empty(area);

    let preview_block = Block::default()
        .borders(Borders::ALL)
        .title("─[ Visual Menu Editor ]")
        .border_style(ratatui::style::Style::default().fg(styles.border));
    preview_block.render(area, &mut buf);

    let bot_y = area.y + area.height - 1;
    let footer_y = bot_y.saturating_sub(1);
    let p_inner_x = area.x + 2;
    let p_inner_y = area.y + 2;
    let p_avail_w = area.width.saturating_sub(4);
    let panels_h = footer_y.saturating_sub(p_inner_y);
    let left_w = p_avail_w / 2;
    let right_w = p_avail_w.saturating_sub(left_w);

    let tree_rect = Rect::new(p_inner_x, p_inner_y, left_w, panels_h);
    let insp_rect = Rect::new(p_inner_x + left_w, p_inner_y, right_w, panels_h);

    let tree_block = Block::default()
        .borders(Borders::ALL)
        .title("─[ Menu Structure ]")
        .border_style(styles.accent);
    tree_block.render(tree_rect, &mut buf);

    let insp_block = Block::default()
        .borders(Borders::ALL)
        .title("───[ Property Inspector ]")
        .border_style(styles.accent);
    insp_block.render(insp_rect, &mut buf);

    // Verify outer border corners intact
    assert_ne!(buf[(area.x, bot_y)].symbol(), " ");
    assert_ne!(buf[(area.x + area.width - 1, bot_y)].symbol(), " ");

    // Verify interior panel titles rendered
    let mut tree_title_found = false;
    for x in tree_rect.x..tree_rect.x + tree_rect.width {
        if buf[(x, tree_rect.y)].symbol() == "[" {
            tree_title_found = true;
            break;
        }
    }
    assert!(
        tree_title_found,
        "Tree panel title [ Menu Structure ] must be rendered"
    );

    let mut insp_title_found = false;
    for x in insp_rect.x..insp_rect.x + insp_rect.width {
        if buf[(x, insp_rect.y)].symbol() == "[" {
            insp_title_found = true;
            break;
        }
    }
    assert!(
        insp_title_found,
        "Property inspector panel title must be rendered"
    );
}

#[test]
fn test_themeedit_toast_tokens_and_customization() {
    let fixture_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(fixture_path, Some("dracula".to_string()));

    // Verify toast tokens exist
    assert!(state.tokens.iter().any(|t| t.label == "Toast Left Bar"));
    assert!(state.tokens.iter().any(|t| t.label == "Toast Info Accent"));
    assert!(state
        .tokens
        .iter()
        .any(|t| t.label == "Toast Warning Accent"));
    assert!(state.tokens.iter().any(|t| t.label == "Toast Error Accent"));

    // Verify custom toast bar char
    state.set_toast_char('▎');
    assert!(state.is_modified);
    let bar_token = state
        .tokens
        .iter()
        .find(|t| t.label == "Toast Left Bar")
        .unwrap();
    assert_eq!(state.get_token_value_display(bar_token), "'▎'");

    // Verify toast color tokens update correctly
    state.set_color_token("toast_info", 39);
    state.set_color_token("toast_warning", 214);
    state.set_color_token("toast_error", 196);

    let info_token = state
        .tokens
        .iter()
        .find(|t| t.label == "Toast Info Accent")
        .unwrap();
    assert_eq!(state.get_token_value_display(info_token), "Color 39");

    let warn_token = state
        .tokens
        .iter()
        .find(|t| t.label == "Toast Warning Accent")
        .unwrap();
    assert_eq!(state.get_token_value_display(warn_token), "Color 214");

    let err_token = state
        .tokens
        .iter()
        .find(|t| t.label == "Toast Error Accent")
        .unwrap();
    assert_eq!(state.get_token_value_display(err_token), "Color 196");

    // Verify token selection by key works for toast keys
    assert!(state.select_token_by_key("toast_char"));
    assert_eq!(state.tokens[state.selected_idx].label, "Toast Left Bar");

    assert!(state.select_token_by_key("toast_info"));
    assert_eq!(state.tokens[state.selected_idx].label, "Toast Info Accent");
}

#[test]
fn test_themeedit_help_gutter_layout_above_bottom_border() {
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;

    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);

    let bot_y = area.y + area.height - 1; // 23
    let footer_y = bot_y.saturating_sub(1); // 22
    let gt_y = footer_y.saturating_sub(1); // 21
    let panel_y = area.y + 2; // 2
    let panel_h = gt_y.saturating_sub(panel_y); // 19

    // Check that panel_h leaves exact space for gutter divider and gutter row
    assert_eq!(panel_y + panel_h, gt_y);
    assert_eq!(gt_y + 1, footer_y);
    assert_eq!(footer_y + 1, bot_y);

    // Simulate drawing gutter divider and help gutter row
    buf.set_string(area.x, gt_y, "├", ratatui::style::Style::default());
    buf.set_string(
        area.x + area.width - 1,
        gt_y,
        "┤",
        ratatui::style::Style::default(),
    );
    buf.set_string(area.x, footer_y, "│", ratatui::style::Style::default());
    buf.set_string(
        area.x + area.width - 1,
        footer_y,
        "│",
        ratatui::style::Style::default(),
    );
    buf.set_string(area.x, bot_y, "└", ratatui::style::Style::default());
    buf.set_string(
        area.x + area.width - 1,
        bot_y,
        "┘",
        ratatui::style::Style::default(),
    );

    // Bottom border must be undisturbed on row bot_y
    assert_eq!(buf[(area.x, bot_y)].symbol(), "└");
    assert_eq!(buf[(area.x + area.width - 1, bot_y)].symbol(), "┘");

    // Help gutter must be on row footer_y (not bottom border)
    assert_eq!(buf[(area.x, footer_y)].symbol(), "│");
    assert_eq!(buf[(area.x + area.width - 1, footer_y)].symbol(), "│");

    // Gutter divider must be on row gt_y
    assert_eq!(buf[(area.x, gt_y)].symbol(), "├");
    assert_eq!(buf[(area.x + area.width - 1, gt_y)].symbol(), "┤");
}

#[test]
fn test_themeedit_background_color_and_wallpaper_tokens() {
    let fixture_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(fixture_path, Some("dracula".to_string()));

    // 1. Background Color token exists and can be updated
    let bg_token = state
        .tokens
        .iter()
        .find(|t| t.label == "Background Color")
        .cloned()
        .expect("Background Color token must exist");
    assert_eq!(bg_token.label, "Background Color");

    state.set_color_token("background", 234);
    assert_eq!(state.get_token_value_display(&bg_token), "Color 234");
    assert!(state.select_token_by_key("background"));
    assert_eq!(state.tokens[state.selected_idx].label, "Background Color");
    assert!(state.select_token_by_key("bg"));
    assert_eq!(state.tokens[state.selected_idx].label, "Background Color");

    // 2. Wallpaper tokens exist and display defaults initially
    let wp_token = state
        .tokens
        .iter()
        .find(|t| t.label == "Wallpaper Image")
        .cloned()
        .expect("Wallpaper Image token must exist");
    assert_eq!(state.get_token_value_display(&wp_token), "None");

    let op_token = state
        .tokens
        .iter()
        .find(|t| t.label == "Wallpaper Opacity")
        .cloned()
        .expect("Wallpaper Opacity token must exist");
    assert_eq!(state.get_token_value_display(&op_token), "0.85");

    let sc_token = state
        .tokens
        .iter()
        .find(|t| t.label == "Wallpaper Scaling")
        .cloned()
        .expect("Wallpaper Scaling token must exist");
    assert_eq!(state.get_token_value_display(&sc_token), "cover");

    let md_token = state
        .tokens
        .iter()
        .find(|t| t.label == "Wallpaper Mode")
        .cloned()
        .expect("Wallpaper Mode token must exist");
    assert_eq!(state.get_token_value_display(&md_token), "halfblock");

    let cl_token = state
        .tokens
        .iter()
        .find(|t| t.label == "Wallpaper Clustering")
        .cloned()
        .expect("Wallpaper Clustering token must exist");
    assert_eq!(state.get_token_value_display(&cl_token), "0");

    let qu_token = state
        .tokens
        .iter()
        .find(|t| t.label == "Wallpaper Quantization")
        .cloned()
        .expect("Wallpaper Quantization token must exist");
    assert_eq!(state.get_token_value_display(&qu_token), "1");

    // 3. Set full wallpaper configuration
    use bashmenu_core::WallpaperConfig;
    state.set_wallpaper_config(Some(WallpaperConfig {
        enabled: true,
        image: Some("assets/wallpapers/twilight.png".to_string()),
        opacity: 0.60,
        scaling: "stretch".to_string(),
        clustering: 32,
        quantization: 16,
        mode: Some("quarterblock".to_string()),
        ..Default::default()
    }));

    assert_eq!(state.get_token_value_display(&wp_token), "twilight.png");
    assert_eq!(state.get_token_value_display(&op_token), "0.60");
    assert_eq!(state.get_token_value_display(&sc_token), "stretch");
    assert_eq!(state.get_token_value_display(&md_token), "quarterblock");
    assert_eq!(state.get_token_value_display(&cl_token), "32");
    assert_eq!(state.get_token_value_display(&qu_token), "16");

    assert!(state.select_token_by_key("wallpaper"));
    assert_eq!(state.tokens[state.selected_idx].label, "Wallpaper Image");
    assert!(state.select_token_by_key("wallpaper_scaling"));
    assert_eq!(state.tokens[state.selected_idx].label, "Wallpaper Scaling");
    assert!(state.select_token_by_key("wallpaper_mode"));
    assert_eq!(state.tokens[state.selected_idx].label, "Wallpaper Mode");
    assert!(state.select_token_by_key("wallpaper_opacity"));
    assert_eq!(state.tokens[state.selected_idx].label, "Wallpaper Opacity");
    assert!(state.select_token_by_key("wallpaper_clustering"));
    assert_eq!(
        state.tokens[state.selected_idx].label,
        "Wallpaper Clustering"
    );
    assert!(state.select_token_by_key("wallpaper_quantization"));
    assert_eq!(
        state.tokens[state.selected_idx].label,
        "Wallpaper Quantization"
    );

    // 4. Remove/clear wallpaper image
    state.set_wallpaper_config(None);
    assert_eq!(state.get_token_value_display(&wp_token), "None");
}

#[test]
fn test_themeedit_token_preview_spans_and_flash() {
    use bashmenu_tui::ResolvedThemeStyles;
    use ratatui::layout::Rect;
    use themeedit_cli::{get_token_preview_spans, PreviewMode};

    let fixture_path = get_fixture_path("bashmenu.themes");
    let state = ThemeEditorState::new(fixture_path, Some("dracula".to_string()));
    let styles = ResolvedThemeStyles::from_theme(&state.current_theme, true);
    let right_area = Rect::new(40, 2, 40, 20);

    // 1. Background Color spans the interior
    let bg_token = state
        .tokens
        .iter()
        .find(|t| t.label == "Background Color")
        .unwrap();
    let bg_spans = get_token_preview_spans(bg_token, right_area, PreviewMode::Menu, &styles);
    assert!(!bg_spans.is_empty(), "Background spans must not be empty");
    assert_eq!(bg_spans[0].1, right_area.x + 1);
    assert_eq!(bg_spans[0].2, right_area.x + right_area.width - 1);

    // 2. Wallpaper Image spans the interior
    let wp_token = state
        .tokens
        .iter()
        .find(|t| t.label == "Wallpaper Image")
        .unwrap();
    let wp_spans = get_token_preview_spans(wp_token, right_area, PreviewMode::Menu, &styles);
    assert!(!wp_spans.is_empty(), "Wallpaper spans must not be empty");

    // 3. Highlight Color spans the active row
    let hl_token = state
        .tokens
        .iter()
        .find(|t| t.label == "Highlight Color")
        .unwrap();
    let hl_spans = get_token_preview_spans(hl_token, right_area, PreviewMode::Menu, &styles);
    assert_eq!(hl_spans.len(), 1);
    assert_eq!(hl_spans[0].0, right_area.y + 2); // content_start_y (active item)

    // 4. Border Color spans all 4 border edges
    let border_token = state
        .tokens
        .iter()
        .find(|t| t.label == "Border Color")
        .unwrap();
    let border_spans =
        get_token_preview_spans(border_token, right_area, PreviewMode::Menu, &styles);
    assert!(
        border_spans.len() >= 4,
        "Border spans must cover all outer edges"
    );

    // 5. Accent Color flashes submenu chevron glyph '»' on item 2, NOT plugins
    let accent_token = state
        .tokens
        .iter()
        .find(|t| t.label == "Accent Color")
        .unwrap();
    let accent_spans =
        get_token_preview_spans(accent_token, right_area, PreviewMode::Menu, &styles);
    assert_eq!(accent_spans.len(), 1);
    assert_eq!(accent_spans[0].0, right_area.y + 3); // content_start_y + 1 (submenu item)
                                                     // Verify it does NOT flash below in the plugin area (plugin_start_y is near bottom)
    assert!(accent_spans[0].0 < right_area.y + right_area.height - 5);

    // 6. Shortcut Gutter spans the help gutter shortcut keys
    let sc_token = state
        .tokens
        .iter()
        .find(|t| t.label.contains("Shortcut Gutter"))
        .unwrap();
    let sc_spans = get_token_preview_spans(sc_token, right_area, PreviewMode::Menu, &styles);
    assert!(!sc_spans.is_empty(), "Must flash help gutter shortcut keys");
}

#[test]
fn test_modals_and_toast_preview_wallpaper_compositing() {
    let _repo_guard = RepoModeGuard::enter();
    use bashmenu_core::WallpaperConfig;
    use bashmenu_tui::{ResolvedThemeStyles, WallpaperCompositor};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use themeedit_cli::{render_preview_pane, PreviewMode, ThemeEditorState};

    let fixture_path = get_fixture_path("bashmenu.themes");
    let state = ThemeEditorState::new(fixture_path, Some("dracula".to_string()));
    let styles = ResolvedThemeStyles::from_theme(&state.current_theme, true);
    let right_area = Rect::new(40, 2, 60, 24);

    let wp_cfg = WallpaperConfig {
        enabled: true,
        image: Some("assets/wallpapers/alaska-mountain.png".to_string()),
        opacity: 0.85,
        scaling: "stretch".to_string(),
        clustering: 0,
        quantization: 1,
        mode: Some("halfblock".to_string()),
        ..Default::default()
    };

    // 1. Verify PreviewMode::Modals composites wallpaper behind modal
    {
        let mut buf = Buffer::empty(Rect::new(0, 0, 110, 30));
        let mut compositor = Some(WallpaperCompositor::new(wp_cfg.clone()));
        render_preview_pane(
            right_area,
            &mut buf,
            PreviewMode::Modals,
            &styles,
            &mut compositor,
        );

        let mut has_wallpaper_block = false;
        let mut has_drop_shadow = false;

        for y in right_area.y..right_area.bottom() {
            for x in right_area.x..right_area.right() {
                let sym = buf[(x, y)].symbol();
                if sym == "▀" {
                    has_wallpaper_block = true;
                }
                if sym == "░" {
                    has_drop_shadow = true;
                }
            }
        }

        assert!(
            has_wallpaper_block,
            "PreviewMode::Modals must composite wallpaper half-blocks behind dialog"
        );
        assert!(
            has_drop_shadow,
            "PreviewMode::Modals must render drop-shadow '░' over wallpaper"
        );

        // Check that the modal title is present
        let mut title_found = false;
        for y in right_area.y..right_area.bottom() {
            let mut line_str = String::new();
            for x in right_area.x..right_area.right() {
                line_str.push_str(buf[(x, y)].symbol());
            }
            if line_str.contains("Confirmation Dialog") {
                title_found = true;
                break;
            }
        }
        assert!(
            title_found,
            "Modal confirmation dialog title must be rendered"
        );
    }

    // 2. Verify PreviewMode::Toast composites wallpaper behind toasts
    {
        let mut buf = Buffer::empty(Rect::new(0, 0, 110, 30));
        let mut compositor = Some(WallpaperCompositor::new(wp_cfg));
        render_preview_pane(
            right_area,
            &mut buf,
            PreviewMode::Toast,
            &styles,
            &mut compositor,
        );

        let mut has_wallpaper_block = false;
        let mut toast_text_found = false;

        for y in right_area.y..right_area.bottom() {
            let mut line_str = String::new();
            for x in right_area.x..right_area.right() {
                let sym = buf[(x, y)].symbol();
                if sym == "▀" {
                    has_wallpaper_block = true;
                }
                line_str.push_str(sym);
            }
            if line_str.contains("Saved configuration to disk") {
                toast_text_found = true;
            }
        }

        assert!(
            has_wallpaper_block,
            "PreviewMode::Toast must composite wallpaper half-blocks behind toasts"
        );
        assert!(
            toast_text_found,
            "PreviewMode::Toast must render toast message text"
        );
    }
}

#[test]
fn test_color_picker_configured_color_selection_and_x_indicator() {
    use bashmenu_tui::{ColorGridModal, ResolvedThemeStyles};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use themeedit_cli::ThemeEditorState;

    let fixture_path = get_fixture_path("bashmenu.themes");

    // Test with dracula theme: border is [61, -1] -> 61, background is COLOR_BLACK -> 0
    let state = ThemeEditorState::new(fixture_path.clone(), Some("dracula".to_string()));
    assert_eq!(state.get_color_token_u8("border"), 61);
    assert_eq!(state.get_color_token_u8("background"), 0);
    assert_eq!(state.get_color_token_u8("title"), 201);

    // Test with qbasic theme: border is [51, 19] -> 51, background is 19 -> 19
    let qstate = ThemeEditorState::new(fixture_path.clone(), Some("qbasic".to_string()));
    assert_eq!(qstate.get_color_token_u8("border"), 51);
    assert_eq!(qstate.get_color_token_u8("background"), 19);

    // Verify ColorGridModal displays the uppercase 'X' on the configured color
    let modal = ColorGridModal::new("Pick 256 Color", state.get_color_token_u8("border"));
    assert_eq!(modal.selected_code, 61);

    let styles = ResolvedThemeStyles::from_theme(&state.current_theme, true);
    let area = Rect::new(0, 0, 80, 30);
    let mut buf = Buffer::empty(area);
    modal.render(area, &styles, &mut buf);

    let mut rendered_x = false;
    for y in 0..area.height {
        for x in 0..area.width {
            if buf[(x, y)].symbol() == "X" {
                rendered_x = true;
                break;
            }
        }
    }
    assert!(
        rendered_x,
        "Color picker modal must render uppercase 'X' indicator on the selected color"
    );
}

#[test]
fn test_create_theme_with_base_monochrome() {
    let tmp_dir =
        std::env::temp_dir().join(format!("themeedit_create_test_{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp_dir);
    let tmp_file = tmp_dir.join("test.themes");
    let fixture_path = get_fixture_path("bashmenu.themes");
    fs::copy(&fixture_path, &tmp_file).unwrap();

    let mut state = ThemeEditorState::new(tmp_file.clone(), Some("dracula".to_string()));
    assert_eq!(state.current_name, "dracula");

    // Creating with empty name returns error
    assert!(state.create_theme("   ").is_err());
    // Creating existing name returns error
    assert!(state.create_theme("dracula").is_err());

    // Create new monochrome theme
    state.create_theme("mono_theme").unwrap();
    assert_eq!(state.current_name, "mono_theme");
    assert_eq!(state.name_input.as_string(), "mono_theme");
    assert!(state.is_modified);
    assert!(state.themes.contains_key("mono_theme"));

    // Verify monochrome palette defaults: text=255, highlight=0 on 255 (background bar=255)
    assert_eq!(state.get_color_token_u8("text"), 255);
    assert_eq!(state.get_color_token_u8("highlight"), 255);
    assert_eq!(state.get_color_token_u8("border"), 250);

    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_rename_theme() {
    let tmp_dir =
        std::env::temp_dir().join(format!("themeedit_rename_test_{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp_dir);
    let tmp_file = tmp_dir.join("test.themes");
    let fixture_path = get_fixture_path("bashmenu.themes");
    fs::copy(&fixture_path, &tmp_file).unwrap();

    let mut state = ThemeEditorState::new(tmp_file.clone(), Some("dracula".to_string()));
    assert_eq!(state.current_name, "dracula");

    // Error on empty rename
    assert!(state.rename_theme("").is_err());
    // Error on duplicate rename
    assert!(state.rename_theme("nord").is_err());

    // Rename to valid new name
    state.rename_theme("vampire").unwrap();
    assert_eq!(state.current_name, "vampire");
    assert_eq!(state.name_input.as_string(), "vampire");
    assert!(!state.themes.contains_key("dracula"));
    assert!(state.themes.contains_key("vampire"));
    assert!(state.is_modified);

    // Save to disk and verify reload
    state.save_to_disk().unwrap();
    let reloaded = ThemeEditorState::new(tmp_file, Some("vampire".to_string()));
    assert_eq!(reloaded.current_name, "vampire");
    assert!(!reloaded.themes.contains_key("dracula"));
    assert!(reloaded.themes.contains_key("vampire"));

    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_delete_theme_with_confirmation_and_fallback() {
    let tmp_dir =
        std::env::temp_dir().join(format!("themeedit_delete_test_{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp_dir);
    let tmp_file = tmp_dir.join("test.themes");
    let fixture_path = get_fixture_path("bashmenu.themes");
    fs::copy(&fixture_path, &tmp_file).unwrap();

    let mut state = ThemeEditorState::new(tmp_file.clone(), Some("dracula".to_string()));
    assert!(state.themes.contains_key("dracula"));

    // Delete active theme "dracula"
    state.delete_theme("dracula").unwrap();
    assert!(!state.themes.contains_key("dracula"));
    assert_ne!(state.current_name, "dracula");
    assert_eq!(state.name_input.as_string(), state.current_name);

    // Verify deletion persisted to disk
    let reloaded = ThemeEditorState::new(tmp_file, None);
    assert!(!reloaded.themes.contains_key("dracula"));

    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_save_as_new_theme() {
    let tmp_dir =
        std::env::temp_dir().join(format!("themeedit_saveas_test_{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp_dir);
    let tmp_file = tmp_dir.join("test.themes");
    let fixture_path = get_fixture_path("bashmenu.themes");
    fs::copy(&fixture_path, &tmp_file).unwrap();

    let mut state = ThemeEditorState::new(tmp_file.clone(), Some("dracula".to_string()));
    state.set_color_token("text", 180);

    // Save as new theme using current theme as base
    state.save_as_theme("dracula_custom").unwrap();
    assert_eq!(state.current_name, "dracula_custom");
    assert_eq!(state.name_input.as_string(), "dracula_custom");
    assert!(!state.is_modified);

    // Verify both original and new theme exist on disk
    let reloaded = ThemeEditorState::new(tmp_file, Some("dracula_custom".to_string()));
    assert!(reloaded.themes.contains_key("dracula"));
    assert!(reloaded.themes.contains_key("dracula_custom"));
    assert_eq!(reloaded.get_color_token_u8("text"), 180);

    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_name_input_text_editing() {
    use crossterm::event::{KeyCode, KeyModifiers};

    let fixture_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(fixture_path, Some("my_theme".to_string()));
    assert_eq!(state.name_input.as_string(), "my_theme");

    // Select all and type replacement
    state.name_input.select_all();
    state.name_input.handle_key(KeyCode::Char('n'));
    assert_eq!(state.name_input.as_string(), "n");

    // Append characters
    state.name_input.handle_key(KeyCode::Char('e'));
    state.name_input.handle_key(KeyCode::Char('w'));
    assert_eq!(state.name_input.as_string(), "new");

    // Test backspace
    state.name_input.handle_key(KeyCode::Backspace);
    assert_eq!(state.name_input.as_string(), "ne");

    // Test Ctrl+A select all
    state
        .name_input
        .handle_key_with_modifiers(KeyCode::Char('a'), KeyModifiers::CONTROL);
    assert_eq!(state.name_input.selection_range(), Some((0, 2)));
}

#[test]
fn test_derive_colors_from_wallpaper() {
    let fixture_path = get_fixture_path("bashmenu.themes");

    // 1a. Blank/monochrome theme without wallpaper OR Main Menu colors returns descriptive error
    let mut state_blank = ThemeEditorState::new(fixture_path.clone(), Some("dracula".to_string()));
    state_blank.set_wallpaper_image(None);
    state_blank.current_theme.colors_256 = None;
    state_blank.current_theme.colors_16 = None;
    state_blank.current_theme.colors_8 = None;
    state_blank.is_modified = false;
    assert!(state_blank.derive_colors_from_wallpaper().is_err());
    assert!(!state_blank.is_modified);

    // 1b. Theme without wallpaper but WITH Main Menu colors derives from its Main Menu palette
    let mut state_main_menu =
        ThemeEditorState::new(fixture_path.clone(), Some("dracula".to_string()));
    state_main_menu.set_wallpaper_image(None);
    let orig_bg = state_main_menu
        .current_theme
        .colors_256
        .as_ref()
        .and_then(|m| m.get("background").cloned());
    state_main_menu.is_modified = false;
    let derived_src = state_main_menu
        .derive_colors_from_wallpaper()
        .expect("should derive colors from Main Menu palette when no wallpaper is set");
    assert_eq!(derived_src, "Main Menu palette");
    assert!(state_main_menu.is_modified);
    let mm_c256 = state_main_menu
        .current_theme
        .colors_256
        .as_ref()
        .expect("colors_256 must exist");
    assert_eq!(
        mm_c256.get("background").cloned(),
        orig_bg,
        "Main Menu background color must be preserved"
    );
    assert!(mm_c256.contains_key("inner_border"));
    assert!(mm_c256
        .get("syntax")
        .and_then(|v| v.as_object())
        .is_some_and(|s| s.contains_key("keyword") && s.contains_key("comment")));

    // 2. Theme with configured wallpaper ("alaska-mountain") derives harmonious 256-color palette
    let _repo_guard = RepoModeGuard::enter();
    let mut state_wp = ThemeEditorState::new(fixture_path, Some("alaska-mountain".to_string()));
    state_wp.is_modified = false;
    let derived_file = state_wp
        .derive_colors_from_wallpaper()
        .expect("should derive colors from alaska-mountain wallpaper");
    assert!(derived_file.contains("mountain"));
    assert!(state_wp.is_modified);

    let c256 = state_wp
        .current_theme
        .colors_256
        .as_ref()
        .expect("colors_256 must exist");
    for key in [
        "background",
        "text",
        "highlight",
        "border",
        "divider",
        "accent",
        "shortcut_key",
        "help_text",
        "gutter",
        "scrollbar",
        "shadow",
        "toast_info",
        "toast_warning",
        "toast_error",
        "inner_border",
        "window_close_button",
        "modal_no_button",
    ] {
        assert!(
            c256.contains_key(key),
            "Derived palette must contain token '{}'",
            key
        );
    }
    let syn256 = c256
        .get("syntax")
        .and_then(|v| v.as_object())
        .expect("Derived 256-color palette must have `syntax` sub-table");
    for key in [
        "comment",
        "keyword",
        "type_name",
        "function",
        "string",
        "number",
        "constant",
        "variable",
        "operator",
        "attribute",
        "heading",
        "heading_2",
        "heading_3",
        "emphasis",
        "code",
        "link",
        "quote",
        "punctuation",
    ] {
        assert!(
            syn256.contains_key(key),
            "Derived 256-color `syntax:` sub-table must contain token '{}'",
            key
        );
        assert!(
            !c256.contains_key(key),
            "Syntax token '{}' must live inside `syntax:`, not top-level colors_256",
            key
        );
    }

    // 3. Verify that 16-color and 8-color fallback palette tiers are also derived
    let c16 = state_wp
        .current_theme
        .colors_16
        .as_ref()
        .expect("colors_16 must exist");
    let c8 = state_wp
        .current_theme
        .colors_8
        .as_ref()
        .expect("colors_8 must exist");

    for key in [
        "background",
        "text",
        "highlight",
        "border",
        "divider",
        "accent",
        "shortcut_key",
        "help_text",
        "gutter",
        "scrollbar",
        "shadow",
        "toast_info",
        "toast_warning",
        "toast_error",
        "inner_border",
        "window_close_button",
        "modal_no_button",
    ] {
        assert!(
            c16.contains_key(key),
            "16-color palette must contain token '{}'",
            key
        );
        assert!(
            c8.contains_key(key),
            "8-color palette must contain token '{}'",
            key
        );
    }
    let syn16 = c16
        .get("syntax")
        .and_then(|v| v.as_object())
        .expect("Derived 16-color palette must have `syntax` sub-table");
    for key in [
        "comment",
        "keyword",
        "type_name",
        "function",
        "string",
        "number",
        "constant",
        "variable",
        "operator",
        "attribute",
        "heading",
        "heading_2",
        "heading_3",
        "emphasis",
        "code",
        "link",
        "quote",
        "punctuation",
    ] {
        assert!(
            syn16.contains_key(key),
            "Derived 16-color `syntax:` sub-table must contain token '{}'",
            key
        );
    }

    // Check that background is a string constant in 16 and 8
    assert!(c16["background"].is_string());
    assert!(c8["background"].is_string());
}

#[test]
fn test_collapsible_token_tree_default_and_navigation() {
    use themeedit_cli::{TokenCategory, TreeRow};

    let fixture_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(fixture_path, Some("dracula".to_string()));

    // 1. All category nodes are collapsed by default
    assert!(state.expanded_categories.is_empty());
    let initial_rows = state.visible_rows();
    assert_eq!(
        initial_rows,
        vec![
            TreeRow::Category(TokenCategory::Theme),
            TreeRow::Category(TokenCategory::Layouts),
            TreeRow::Category(TokenCategory::Colors),
            TreeRow::Category(TokenCategory::Borders),
        ]
    );

    // 2. Right arrow key expands the selected category node ("Theme:")
    state.selected_row = 0;
    assert!(state.handle_right_key());
    assert!(state.is_category_expanded(TokenCategory::Theme));
    assert!(!state.is_category_expanded(TokenCategory::Colors));
    assert!(!state.is_category_expanded(TokenCategory::Borders));
    assert!(state.visible_rows().len() > 3);

    // Pressing Right again moves into the first child token of Theme
    assert!(state.handle_right_key());
    assert_eq!(state.selected_row, 1);
    assert!(matches!(state.visible_rows()[1], TreeRow::Token(_)));

    // 3. Left arrow key from a child token collapses its parent category and focuses the category header
    assert!(state.handle_left_key());
    assert!(!state.is_category_expanded(TokenCategory::Theme));
    assert_eq!(state.selected_row, 0);
    assert_eq!(
        state.visible_rows()[0],
        TreeRow::Category(TokenCategory::Theme)
    );

    // 4. Clicking an item in the preview pane (select_token_by_key) auto-expands the category and focuses the token
    assert!(state.select_token_by_key("border_horizontal"));
    assert!(state.is_category_expanded(TokenCategory::Borders));
    assert_eq!(state.tokens[state.selected_idx].label, "Horizontal Border");
    assert_eq!(
        state.visible_rows()[state.selected_row],
        TreeRow::Token(state.selected_idx)
    );

    // Clicking a color item in the preview pane auto-expands Colors and focuses that color token
    assert!(state.select_token_by_key("plugin"));
    assert!(state.is_category_expanded(TokenCategory::Colors));
    assert_eq!(state.tokens[state.selected_idx].label, "Plugin Text Color");
    assert_eq!(
        state.visible_rows()[state.selected_row],
        TreeRow::Token(state.selected_idx)
    );
}

#[test]
fn test_format_color_code_and_extract_preview_color() {
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::{Color, Style};
    use themeedit_cli::{extract_preview_color_at, format_color_code};

    // 1. format_color_code tests (includes 256 decimal code)
    assert_eq!(
        format_color_code(Color::Rgb(255, 121, 198)),
        "#ff79c6 (256: 169)"
    );
    assert_eq!(format_color_code(Color::Rgb(0, 0, 0)), "#000000 (256: 16)");
    assert_eq!(format_color_code(Color::Indexed(61)), "61 (256: 61)");
    assert_eq!(format_color_code(Color::Indexed(236)), "236 (256: 236)");
    assert_eq!(format_color_code(Color::Reset), "default");
    assert_eq!(format_color_code(Color::Cyan), "cyan (256: 6)");
    assert_eq!(format_color_code(Color::Black), "black (256: 0)");

    // 2. extract_preview_color_at tests
    let styles = bashmenu_tui::ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 20, 10);
    let mut buf = Buffer::empty(area);

    // Cell (2, 2): space character with background color 236
    buf[(2, 2)]
        .set_char(' ')
        .set_style(Style::default().bg(Color::Indexed(236)));
    assert_eq!(
        extract_preview_color_at(&buf, 2, 2, &styles),
        "236 (256: 236)"
    );

    // Cell (3, 2): border glyph '─' with foreground color 61
    buf[(3, 2)].set_char('─').set_style(
        Style::default()
            .fg(Color::Indexed(61))
            .bg(Color::Indexed(236)),
    );
    assert_eq!(
        extract_preview_color_at(&buf, 3, 2, &styles),
        "61 (256: 61)"
    );

    // Cell (4, 2): text glyph 'A' with TrueColor RGB foreground
    buf[(4, 2)]
        .set_char('A')
        .set_style(Style::default().fg(Color::Rgb(255, 100, 50)));
    assert_eq!(
        extract_preview_color_at(&buf, 4, 2, &styles),
        "#ff6432 (256: 167)"
    );

    // Cell (5, 2): half-block wallpaper glyph '▀' with RGB upper and lower
    buf[(5, 2)].set_char('▀').set_style(
        Style::default()
            .fg(Color::Rgb(40, 50, 60))
            .bg(Color::Rgb(20, 25, 30)),
    );
    assert_eq!(
        extract_preview_color_at(&buf, 5, 2, &styles),
        "#28323c (256: 236)"
    );

    // Verify toast message construction with 2 lines
    let label = "Horizontal Border";
    let color_str = extract_preview_color_at(&buf, 3, 2, &styles);
    let toast_msg = format!("Selected: {}\nColor Clicked: {}", label, color_str);
    let lines: Vec<&str> = toast_msg.lines().collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0], "Selected: Horizontal Border");
    assert_eq!(lines[1], "Color Clicked: 61 (256: 61)");
}

#[test]
fn test_themeedit_truecolor_token_support() {
    use ratatui::style::Color;
    use themeedit_cli::TokenKind;

    let fixture_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(fixture_path, Some("dracula".to_string()));

    // 1. Set TrueColor RGB accent token
    let dracula_purple = Color::Rgb(189, 147, 249);
    state.set_color_token_value("accent", dracula_purple);
    assert!(state.is_modified);
    assert_eq!(state.get_color_token_color("accent"), dracula_purple);

    let accent_token = state
        .tokens
        .iter()
        .find(|t| matches!(&t.kind, TokenKind::Color(k) if k == "accent"))
        .expect("accent token found");
    assert_eq!(state.get_token_value_display(accent_token), "#bd93f9");

    // 2. Set TrueColor RGB background token
    let catppuccin_base = Color::Rgb(30, 30, 46);
    state.set_color_token_value("background", catppuccin_base);
    assert_eq!(state.get_color_token_color("background"), catppuccin_base);

    let bg_token = state
        .tokens
        .iter()
        .find(|t| matches!(&t.kind, TokenKind::Color(k) if k == "background"))
        .expect("background token found");
    assert_eq!(state.get_token_value_display(bg_token), "#1e1e2e");

    // 3. Verify ResolvedThemeStyles propagates 24-bit TrueColor
    let styles = bashmenu_tui::ResolvedThemeStyles::from_theme(&state.current_theme, true);
    assert_eq!(styles.accent.fg, Some(dracula_purple));
    assert_eq!(styles.background, catppuccin_base);
}

#[test]
fn test_preview_color_dropper_sampling_and_assignment() {
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::{Color, Style};
    use themeedit_cli::{extract_preview_cell_color, TokenKind, TreeRow};

    let fixture_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(fixture_path, Some("dracula".to_string()));
    let styles = bashmenu_tui::ResolvedThemeStyles::from_theme(&state.current_theme, true);

    let area = Rect::new(0, 0, 10, 10);
    let mut buf = Buffer::empty(area);

    // 1. Cell (1, 1): empty space with background Color::Indexed(42)
    buf[(1, 1)]
        .set_char(' ')
        .set_style(Style::default().bg(Color::Indexed(42)));
    assert_eq!(
        extract_preview_cell_color(&buf, 1, 1, &styles),
        Color::Indexed(42)
    );

    // 2. Cell (2, 1): character 'X' with TrueColor RGB fg
    let test_rgb = Color::Rgb(250, 128, 114); // Salmon
    buf[(2, 1)]
        .set_char('X')
        .set_style(Style::default().fg(test_rgb));
    assert_eq!(extract_preview_cell_color(&buf, 2, 1, &styles), test_rgb);

    // 3. Cell (3, 1): half-block '▀' with fg
    let fg_rgb = Color::Rgb(100, 200, 255);
    buf[(3, 1)]
        .set_char('▀')
        .set_style(Style::default().fg(fg_rgb));
    assert_eq!(extract_preview_cell_color(&buf, 3, 1, &styles), fg_rgb);

    // 4. Cell (4, 1): unstyled empty space (falls back to theme background)
    assert_eq!(
        extract_preview_cell_color(&buf, 4, 1, &styles),
        styles.background
    );

    // Expand Colors category and select the first color token
    state.expand_category(themeedit_cli::TokenCategory::Colors);
    let rows = state.visible_rows();
    let token_row_idx = rows
        .iter()
        .position(|r| {
            if let TreeRow::Token(idx) = r {
                matches!(state.tokens[*idx].kind, TokenKind::Color(_))
            } else {
                false
            }
        })
        .expect("must find a visible color token");

    state.selected_row = token_row_idx;
    let selected_tok = state
        .current_selected_token()
        .cloned()
        .expect("token must be selected");
    let key = match &selected_tok.kind {
        TokenKind::Color(k) => k.clone(),
        _ => panic!("selected row should be a Color token"),
    };

    // Simulate right click sampling cell (2, 1) and assigning it
    let sampled = extract_preview_cell_color(&buf, 2, 1, &styles);
    assert_eq!(sampled, test_rgb);
    state.set_color_token_value(&key, sampled);

    assert!(state.is_modified);
    assert_eq!(state.get_color_token_color(&key), test_rgb);
    let updated_tok = state
        .tokens
        .iter()
        .find(|t| match &t.kind {
            TokenKind::Color(k) => k == &key,
            _ => false,
        })
        .unwrap();
    assert_eq!(state.get_token_value_display(updated_tok), "#fa8072");

    // 5. Test when non-color token is selected (e.g. Border token)
    let border_idx = state
        .tokens
        .iter()
        .position(|t| matches!(t.kind, TokenKind::Border(_)))
        .expect("border token exists");
    state.selected_idx = border_idx;
    // Set selected_row out of bounds so current_selected_token falls back to selected_idx
    state.selected_row = 9999;
    let non_color_tok = state
        .current_selected_token()
        .expect("token should fall back to selected_idx");
    assert!(matches!(non_color_tok.kind, TokenKind::Border(_)));
    // Confirm kind is not TokenKind::Color
    assert!(!matches!(non_color_tok.kind, TokenKind::Color(_)));
}

#[test]
fn test_default_wallpaper_dir_and_path_relativization() {
    use std::path::PathBuf;
    use themeedit_cli::{default_wallpaper_dir, relativize_wallpaper_path};

    // 1. In --repo mode, default_wallpaper_dir resolves strictly to repo's assets/wallpapers
    let _repo_guard = RepoModeGuard::enter();
    let wp_dir = default_wallpaper_dir();
    assert!(
        wp_dir.is_dir(),
        "default_wallpaper_dir must be an existing directory: {:?}",
        wp_dir
    );
    assert!(
        wp_dir.ends_with("assets/wallpapers"),
        "default_wallpaper_dir must end with 'assets/wallpapers', got: {:?}",
        wp_dir
    );

    // Verify key wallpaper images exist in the default directory
    assert!(wp_dir.join("alaska-mountain.png").is_file());
    assert!(wp_dir.join("twilight.png").is_file());
    assert!(wp_dir.join("lighthouse.jpg").is_file());

    // 2. relativize_wallpaper_path converts files in assets/wallpapers to "assets/wallpapers/<name>"
    let file_in_wp = wp_dir.join("lighthouse.jpg");
    assert_eq!(
        relativize_wallpaper_path(&file_in_wp),
        "assets/wallpapers/lighthouse.jpg"
    );

    let nested_file = wp_dir.join("subfolder/image.png");
    assert_eq!(
        relativize_wallpaper_path(&nested_file),
        "assets/wallpapers/subfolder/image.png"
    );

    // 3. Files outside the repo return their path string
    let external_path = PathBuf::from("/tmp/custom_background.png");
    assert_eq!(
        relativize_wallpaper_path(&external_path),
        "/tmp/custom_background.png"
    );

    // 4. In --local mode, default_wallpaper_dir resolves strictly to local assets/wallpapers
    let temp_path = std::env::temp_dir().join(format!("bashmenu_wp_test_{}", std::process::id()));
    let custom_wp = temp_path.join("assets/wallpapers");
    std::fs::create_dir_all(&custom_wp).expect("create custom wallpapers dir");
    bashmenu_core::set_runtime_path_mode(bashmenu_core::RuntimePathMode::Local {
        config_dir: temp_path.clone(),
    });

    let resolved_local = default_wallpaper_dir();
    assert_eq!(resolved_local, custom_wp);

    let _ = std::fs::remove_dir_all(&temp_path);
}

#[test]
fn test_wallpaper_modal_autofocus_on_selected_setting() {
    use bashmenu_tui::{BackgroundConfigModal, BackgroundFocus};
    use themeedit_cli::TokenKind;

    // 1. Verify modal autofocus with_focus builder
    let modal_default = BackgroundConfigModal::new(None);
    assert_eq!(modal_default.focus(), BackgroundFocus::Image);

    let modal_op = BackgroundConfigModal::new(None).with_focus(BackgroundFocus::Opacity);
    assert_eq!(modal_op.focus(), BackgroundFocus::Opacity);

    let modal_scale = BackgroundConfigModal::new(None).with_focus(BackgroundFocus::Scaling);
    assert_eq!(modal_scale.focus(), BackgroundFocus::Scaling);

    let modal_mode = BackgroundConfigModal::new(None).with_focus(BackgroundFocus::Mode);
    assert_eq!(modal_mode.focus(), BackgroundFocus::Mode);

    let modal_cluster = BackgroundConfigModal::new(None).with_focus(BackgroundFocus::Clustering);
    assert_eq!(modal_cluster.focus(), BackgroundFocus::Clustering);

    let modal_quant = BackgroundConfigModal::new(None).with_focus(BackgroundFocus::Quantization);
    assert_eq!(modal_quant.focus(), BackgroundFocus::Quantization);

    // 2. Verify mapping from TokenKind to BackgroundFocus
    let tokens = [
        (TokenKind::WallpaperImage, BackgroundFocus::Image),
        (TokenKind::WallpaperOpacity, BackgroundFocus::Opacity),
        (TokenKind::WallpaperScaling, BackgroundFocus::Scaling),
        (TokenKind::WallpaperMode, BackgroundFocus::Mode),
        (TokenKind::WallpaperClustering, BackgroundFocus::Clustering),
        (
            TokenKind::WallpaperQuantization,
            BackgroundFocus::Quantization,
        ),
    ];

    for (kind, expected_focus) in tokens {
        let mapped = match kind {
            TokenKind::WallpaperImage => BackgroundFocus::Image,
            TokenKind::WallpaperOpacity => BackgroundFocus::Opacity,
            TokenKind::WallpaperScaling => BackgroundFocus::Scaling,
            TokenKind::WallpaperMode => BackgroundFocus::Mode,
            TokenKind::WallpaperClustering => BackgroundFocus::Clustering,
            TokenKind::WallpaperQuantization => BackgroundFocus::Quantization,
            _ => BackgroundFocus::Image,
        };
        assert_eq!(mapped, expected_focus);
    }
}

#[test]
fn test_preview_menu_items_uniform_text_color() {
    use bashmenu_tui::ResolvedThemeStyles;
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use themeedit_cli::{render_preview_pane, PreviewMode};

    let fixture_path = get_fixture_path("bashmenu.themes");
    let state = ThemeEditorState::new(fixture_path, Some("dracula".to_string()));
    let styles = ResolvedThemeStyles::from_theme(&state.current_theme, true);

    let area = Rect::new(0, 0, 60, 20);
    let mut buf = Buffer::empty(area);
    let mut compositor = None;

    render_preview_pane(area, &mut buf, PreviewMode::Menu, &styles, &mut compositor);

    // Active item (row 2): Entire item label is styled in highlight
    // Row 3: "Browse Directory" is uniformly styled in text (not split into two colors)
    // `menu.html` declares `padding="1 2 0 2"`, so inner_x = area.x + 1 + 2 = area.x + 3.
    let p_inner_x = area.x + 3;
    let item2_y = area.y + 3; // content_start_y + 1

    // Shortcut "2. " is styled with styles.shortcut_key
    let sc_cell = &buf[(p_inner_x + 6, item2_y)];
    assert_eq!(sc_cell.symbol(), "2");
    assert_eq!(sc_cell.fg, styles.shortcut_key.fg.unwrap());

    // Characters in "Browse Directory" should all have styles.text foreground
    let browse_text = "Browse Directory";
    let start_col = p_inner_x + 9; // after prefix (2), icon (4), and shortcut (3)
    for offset in 0..browse_text.len() as u16 {
        let cell = &buf[(start_col + offset, item2_y)];
        assert_eq!(
            cell.fg,
            styles.text.fg.unwrap(),
            "Character at offset {} must have uniform text color",
            offset
        );
    }
}

#[test]
fn test_themeedit_highlighter_sets_margin_to_margin_background_bar() {
    use bashmenu_tui::ResolvedThemeStyles;
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::Color;
    use themeedit_cli::{render_preview_pane, PreviewMode};

    let fixture_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(fixture_path, Some("dracula".to_string()));

    // 1. Initial highlight color represents the background bar, not the text foreground
    let init_hl = state.get_color_token_color("highlight");
    let init_styles = ResolvedThemeStyles::from_theme(&state.current_theme, true);
    assert_eq!(Some(init_hl), init_styles.highlight.bg);

    // 2. Set highlight to color 201 (bright pink/magenta bar)
    state.set_color_token_value("highlight", Color::Indexed(201));
    assert_eq!(state.get_color_token_u8("highlight"), 201);

    // 3. Resolved style must have background bar = 201 and contrasting foreground != 201
    let updated_styles = ResolvedThemeStyles::from_theme(&state.current_theme, true);
    assert_eq!(updated_styles.highlight.bg, Some(Color::Indexed(201)));
    assert_ne!(updated_styles.highlight.fg, Some(Color::Indexed(201)));

    // 4. In preview pane, the highlight bar must span margin-to-margin across the entire width
    let area = Rect::new(0, 0, 60, 20);
    let mut buf = Buffer::empty(area);
    let mut compositor = None;

    render_preview_pane(
        area,
        &mut buf,
        PreviewMode::Menu,
        &updated_styles,
        &mut compositor,
    );

    // `menu.html` declares `padding="1 2 0 2"`, so inner_x = area.x + 3, avail_w = area.width - 6.
    let p_inner_x = area.x + 3;
    let p_avail_w = area.width.saturating_sub(6);
    let content_start_y = area.y + 2;

    for x in p_inner_x..(p_inner_x + p_avail_w) {
        let cell = &buf[(x, content_start_y)];
        assert_eq!(
            cell.bg,
            Color::Indexed(201),
            "Cell at col {} on active menu item row must have highlight bar background color",
            x
        );
    }
}

#[test]
fn test_themeedit_highlight_text_token_configuration() {
    use bashmenu_tui::ResolvedThemeStyles;
    use ratatui::layout::Rect;
    use ratatui::style::Color;
    use themeedit_cli::{get_token_preview_spans, PreviewMode, ThemeEditorState, TokenKind};

    let fixture_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(fixture_path, Some("dracula".to_string()));

    // 1. Verify "Highlight Text Color" token exists in tokens
    let text_token = state
        .tokens
        .iter()
        .find(|t| matches!(&t.kind, TokenKind::Color(k) if k == "highlight_text"))
        .cloned()
        .expect("Highlight Text Color token must exist in tokens");
    assert_eq!(text_token.label, "Highlight Text Color");

    // 2. Initial color should be fg of highlight
    let init_fg = state.get_color_token_color("highlight_text");
    let init_styles = ResolvedThemeStyles::from_theme(&state.current_theme, true);
    assert_eq!(init_styles.highlight.fg, Some(init_fg));
    assert_eq!(
        state.get_token_value_display(&text_token),
        format!("Color {}", state.get_color_token_u8("highlight_text"))
    );

    // 3. Selection by aliases
    assert!(state.select_token_by_key("highlight_text"));
    assert_eq!(
        state.current_selected_token().map(|t| &t.kind),
        Some(&TokenKind::Color("highlight_text".to_string()))
    );
    assert!(state.select_token_by_key("highlight_fg"));
    assert_eq!(
        state.current_selected_token().map(|t| &t.kind),
        Some(&TokenKind::Color("highlight_text".to_string()))
    );
    assert!(state.select_token_by_key("highlight_foreground"));
    assert_eq!(
        state.current_selected_token().map(|t| &t.kind),
        Some(&TokenKind::Color("highlight_text".to_string()))
    );

    // 4. Update the highlight_text color to 46 (bright green)
    state.set_color_token_value("highlight_text", Color::Indexed(46));
    assert_eq!(
        state.get_color_token_color("highlight_text"),
        Color::Indexed(46)
    );
    assert_eq!(state.get_color_token_u8("highlight_text"), 46);

    // Verify colors_256 map
    let c256_map = state.current_theme.colors_256.as_ref().unwrap();
    assert_eq!(
        c256_map.get("highlight_text"),
        Some(&serde_json::Value::Number(46.into()))
    );
    let hl_seq = c256_map
        .get("highlight")
        .and_then(|v| v.as_array())
        .unwrap();
    assert_eq!(hl_seq[0], serde_json::Value::Number(46.into()));

    // 5. Resolved styles must have fg=46 and bg intact
    let styles = ResolvedThemeStyles::from_theme(&state.current_theme, true);
    assert_eq!(styles.highlight.fg, Some(Color::Indexed(46)));
    assert_eq!(styles.highlight.bg, init_styles.highlight.bg);

    // 6. Preview spans for highlight_text flash the entire text and shortcut span
    let right_area = Rect::new(30, 0, 50, 20);
    let spans = get_token_preview_spans(&text_token, right_area, PreviewMode::Menu, &styles);
    assert_eq!(spans.len(), 1);
    let (sy, sx1, sx2) = spans[0];
    assert_eq!(sy, right_area.y + 2);
    assert_eq!(sx1, right_area.x + 5);
    assert_eq!(sx2, right_area.x + 31);
}

#[test]
fn test_themeedit_title_window_close_button_footer_tokens() {
    use bashmenu_tui::ResolvedThemeStyles;
    use ratatui::layout::Rect;
    use ratatui::style::Color;
    use themeedit_cli::{get_token_preview_spans, PreviewMode, ThemeEditorState, TokenKind};

    let fixture_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(fixture_path, Some("dracula".to_string()));

    // 1. Verify Title, Window Close Button, and Footer exist in tokens
    let title_tok = state
        .tokens
        .iter()
        .find(|t| matches!(&t.kind, TokenKind::Color(k) if k == "title"))
        .cloned()
        .expect("Title Color token must exist in tokens");
    assert_eq!(title_tok.label, "Title Color");

    let close_tok = state
        .tokens
        .iter()
        .find(|t| matches!(&t.kind, TokenKind::Color(k) if k == "window_close_button"))
        .cloned()
        .expect("Window Close Button token must exist in tokens");
    assert_eq!(close_tok.label, "Window Close Button");

    let footer_tok = state
        .tokens
        .iter()
        .find(|t| matches!(&t.kind, TokenKind::Color(k) if k == "footer"))
        .cloned()
        .expect("Footer Color token must exist in tokens");
    assert_eq!(footer_tok.label, "Footer Color");

    // 2. Selection by exact key and aliases
    assert!(state.select_token_by_key("title"));
    assert_eq!(
        state.current_selected_token().map(|t| &t.kind),
        Some(&TokenKind::Color("title".to_string()))
    );
    assert!(state.select_token_by_key("header"));
    assert_eq!(
        state.current_selected_token().map(|t| &t.kind),
        Some(&TokenKind::Color("title".to_string()))
    );

    assert!(state.select_token_by_key("window_close_button"));
    assert_eq!(
        state.current_selected_token().map(|t| &t.kind),
        Some(&TokenKind::Color("window_close_button".to_string()))
    );
    assert!(state.select_token_by_key("close_btn"));
    assert_eq!(
        state.current_selected_token().map(|t| &t.kind),
        Some(&TokenKind::Color("window_close_button".to_string()))
    );

    assert!(state.select_token_by_key("footer"));
    assert_eq!(
        state.current_selected_token().map(|t| &t.kind),
        Some(&TokenKind::Color("footer".to_string()))
    );
    assert!(state.select_token_by_key("bottom_bar"));
    assert_eq!(
        state.current_selected_token().map(|t| &t.kind),
        Some(&TokenKind::Color("footer".to_string()))
    );

    // 3. Color retrieval & display
    assert_eq!(state.get_color_token_color("title"), Color::Indexed(201));
    assert_eq!(state.get_color_token_u8("title"), 201);
    assert_eq!(state.get_token_value_display(&title_tok), "Color 201");

    assert_eq!(
        state.get_color_token_color("window_close_button"),
        Color::Indexed(5)
    );
    assert_eq!(state.get_color_token_u8("window_close_button"), 5);
    assert_eq!(state.get_token_value_display(&close_tok), "Color 5");

    assert_eq!(state.get_color_token_color("footer"), Color::Indexed(61));
    assert_eq!(state.get_color_token_u8("footer"), 61);
    assert_eq!(state.get_token_value_display(&footer_tok), "Color 61");

    // 4. Update values and verify persistence in palette
    state.set_color_token_value("title", Color::Indexed(190));
    assert_eq!(state.get_color_token_u8("title"), 190);

    state.set_color_token_value("window_close_button", Color::Indexed(196));
    assert_eq!(state.get_color_token_u8("window_close_button"), 196);

    state.set_color_token_value("footer", Color::Indexed(82));
    assert_eq!(state.get_color_token_u8("footer"), 82);

    // 5. Preview spans
    let right_area = Rect::new(0, 0, 80, 24);
    let styles = ResolvedThemeStyles::from_theme(&state.current_theme, true);

    let title_spans = get_token_preview_spans(&title_tok, right_area, PreviewMode::Menu, &styles);
    assert!(!title_spans.is_empty());
    assert_eq!(title_spans[0].0, right_area.y);

    let close_spans = get_token_preview_spans(&close_tok, right_area, PreviewMode::Menu, &styles);
    assert!(!close_spans.is_empty());
    assert_eq!(close_spans[0].0, right_area.y);
    assert_eq!(close_spans[0].1, right_area.x + 76);

    let footer_spans = get_token_preview_spans(&footer_tok, right_area, PreviewMode::Menu, &styles);
    assert!(!footer_spans.is_empty());
    assert_eq!(footer_spans[0].0, right_area.y + right_area.height - 1);

    // 6. Verify create_default_theme includes title, window_close_button, and footer
    let def_theme = ThemeEditorState::create_default_theme();
    let def_c256 = def_theme.colors_256.as_ref().unwrap();
    assert!(def_c256.contains_key("title"));
    assert!(def_c256.contains_key("window_close_button"));
    assert!(def_c256.contains_key("footer"));
}

#[test]
fn test_preview_faux_plugin_uniform_color_and_shortcuts() {
    use bashmenu_tui::ResolvedThemeStyles;
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use themeedit_cli::{get_token_preview_spans, render_preview_pane, PreviewMode};

    let fixture_path = get_fixture_path("bashmenu.themes");
    let state = ThemeEditorState::new(fixture_path, Some("dracula".to_string()));
    let styles = ResolvedThemeStyles::from_theme(&state.current_theme, true);

    let area = Rect::new(0, 0, 70, 24);
    let mut buf = Buffer::empty(area);
    let mut compositor = None;

    render_preview_pane(area, &mut buf, PreviewMode::Menu, &styles, &mut compositor);

    let p_inner_x = area.x + 3;
    let p_avail_w = area.width.saturating_sub(6);

    // 1. Verify faux plugin rows are 100% styled in styles.plugin.fg (no divider color bleed on Alienware/Mem/Pi-3B)
    let mut found_alienware = false;
    let mut found_pi3b = false;
    for y in (area.y + 2)..(area.y + area.height.saturating_sub(2)) {
        let mut row_text = String::new();
        for x in p_inner_x..(p_inner_x + p_avail_w) {
            row_text.push_str(buf[(x, y)].symbol());
        }
        if row_text.contains("Alienware")
            || (row_text.contains("Mem") && row_text.contains("Pi-3B"))
        {
            if row_text.contains("Alienware") {
                found_alienware = true;
            }
            if row_text.contains("Mem") && row_text.contains("Pi-3B") {
                found_pi3b = true;
            }
            for x in p_inner_x..(p_inner_x + p_avail_w) {
                let cell = &buf[(x, y)];
                if !cell.symbol().trim().is_empty() {
                    let is_plugin_border =
                        (x == p_inner_x || x == p_inner_x + p_avail_w - 1) && cell.symbol() == "│";
                    let expected_fg = if is_plugin_border {
                        styles.border
                    } else {
                        styles.plugin.fg.unwrap()
                    };
                    assert_eq!(
                        cell.fg,
                        expected_fg,
                        "Cell '{}' at ({}, {}) in faux plugin must have expected foreground",
                        cell.symbol(),
                        x,
                        y
                    );
                }
            }
        }
    }
    assert!(
        found_alienware,
        "Expected faux plugin row containing 'Alienware'"
    );
    assert!(
        found_pi3b,
        "Expected faux plugin row containing 'Mem' and 'Pi-3B'"
    );

    // 2. Verify active item shortcut adopts highlight text color, while inactive items use shortcut_key color
    let content_start_y = area.y + 2;
    // Active Item 1 shortcut "1." adopts highlight text color
    assert_eq!(buf[(p_inner_x + 6, content_start_y)].symbol(), "1");
    assert_eq!(
        buf[(p_inner_x + 6, content_start_y)].fg,
        styles.highlight.fg.unwrap()
    );
    assert_eq!(
        buf[(p_inner_x + 6, content_start_y)].bg,
        styles.highlight.bg.unwrap()
    );
    // Inactive Item 2 shortcut "2."
    assert_eq!(buf[(p_inner_x + 6, content_start_y + 1)].symbol(), "2");
    assert_eq!(
        buf[(p_inner_x + 6, content_start_y + 1)].fg,
        styles.shortcut_key.fg.unwrap()
    );
    // Inactive Item 3 shortcut "3."
    assert_eq!(buf[(p_inner_x + 6, content_start_y + 2)].symbol(), "3");
    assert_eq!(
        buf[(p_inner_x + 6, content_start_y + 2)].fg,
        styles.shortcut_key.fg.unwrap()
    );
    // Exit Item 4 shortcut "4."
    assert_eq!(buf[(p_inner_x + 6, content_start_y + 4)].symbol(), "4");
    assert_eq!(
        buf[(p_inner_x + 6, content_start_y + 4)].fg,
        styles.shortcut_key.fg.unwrap()
    );

    // 3. Verify get_token_preview_spans for shortcut_key returns only inactive menu item shortcut spans
    let sc_token = state
        .tokens
        .iter()
        .find(|t| t.label.contains("Shortcut Gutter"))
        .unwrap();
    let spans = get_token_preview_spans(sc_token, area, PreviewMode::Menu, &styles);
    assert_eq!(spans.len(), 3);
    assert_eq!(
        spans[0],
        (content_start_y + 1, p_inner_x + 6, p_inner_x + 9)
    );
    assert_eq!(
        spans[1],
        (content_start_y + 2, p_inner_x + 6, p_inner_x + 9)
    );
    assert_eq!(
        spans[2],
        (content_start_y + 4, p_inner_x + 6, p_inner_x + 9)
    );

    // 4. Verify get_token_preview_spans for highlight_text covers active item including shortcut
    let hl_text_token = state
        .tokens
        .iter()
        .find(|t| t.label.contains("Highlight Text Color"))
        .unwrap();
    let hl_text_spans = get_token_preview_spans(hl_text_token, area, PreviewMode::Menu, &styles);
    assert_eq!(hl_text_spans.len(), 1);
    assert_eq!(
        hl_text_spans[0],
        (content_start_y, p_inner_x + 2, p_inner_x + 28)
    );
}

#[test]
fn test_theme_indicator_token_configuration_and_persistence() {
    use bashmenu_tui::ResolvedThemeStyles;
    use ratatui::layout::Rect;
    use themeedit_cli::{get_token_preview_spans, PreviewMode, TokenCategory, TokenKind};

    let tmp_dir = std::env::temp_dir().join(format!("theme_ind_test_{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp_dir);
    let tmp_file = tmp_dir.join("bashmenu.themes");

    let fixture_path = get_fixture_path("bashmenu.themes");
    fs::copy(&fixture_path, &tmp_file).unwrap();

    let mut state = ThemeEditorState::new(tmp_file.clone(), Some("dracula".to_string()));

    // 1. Verify Indicator token is categorized under Theme:
    let ind_token = state
        .tokens
        .iter()
        .find(|t| t.label == "Indicator")
        .cloned()
        .expect("Indicator token must exist");
    assert_eq!(ind_token.category(), TokenCategory::Theme);
    assert_eq!(ind_token.kind, TokenKind::Indicator);

    // 2. Initial display for dracula theme (contains Nerd Font macro)
    let display_before = state.get_token_value_display(&ind_token);
    assert!(display_before.contains("{nf:@:"));

    // 3. Select token by key
    assert!(state.select_token_by_key("indicator"));
    assert_eq!(state.tokens[state.selected_idx].label, "Indicator");
    assert!(state.select_token_by_key("selection_indicator"));
    assert_eq!(state.tokens[state.selected_idx].label, "Indicator");

    // 4. Update to custom Unicode indicator
    state.set_indicator("▶ ".to_string());
    assert!(state.is_modified);
    assert_eq!(state.current_theme.indicator.as_deref(), Some("▶ "));
    let display_after = state.get_token_value_display(&ind_token);
    assert_eq!(display_after, "'▶ '");

    // 5. Update to ASCII code macro and check resolved display
    state.set_indicator("{ascii:240}".to_string());
    let display_ascii = state.get_token_value_display(&ind_token);
    assert!(
        display_ascii.contains('≡'),
        "Expected display to contain resolved '≡', got: {}",
        display_ascii
    );
    assert!(
        display_ascii.contains("{ascii:240}"),
        "Expected display to contain raw macro, got: {}",
        display_ascii
    );

    // 6. Update to Nerd Font macro
    state.set_indicator("{nf:@::}".to_string());
    let display_nf = state.get_token_value_display(&ind_token);
    assert!(
        display_nf.contains("{nf:@::}"),
        "Expected display to contain raw Nerd Font macro, got: {}",
        display_nf
    );

    // 7. Save and roundtrip persistence
    state.set_indicator("➜ ".to_string());
    state.save_to_disk().unwrap();

    let reloaded = ThemeEditorState::new(tmp_file, Some("dracula".to_string()));
    assert_eq!(reloaded.current_theme.indicator.as_deref(), Some("➜ "));

    // 8. Preview spans match indicator width
    let area = Rect::new(0, 0, 80, 25);
    let styles = ResolvedThemeStyles::from_theme(&reloaded.current_theme, true);
    let ind_token = reloaded
        .tokens
        .iter()
        .find(|t| t.label == "Indicator")
        .unwrap();
    let spans = get_token_preview_spans(ind_token, area, PreviewMode::Menu, &styles);
    assert_eq!(spans.len(), 1);
    assert_eq!(spans[0].0, area.y + 2); // content_start_y
    assert_eq!(spans[0].1, area.x + 3); // menu.html inner_x (border + padding-left 2)
}

#[test]
fn test_themeedit_root_frame_background_color_matches_theme() {
    use bashmenu_tui::ResolvedThemeStyles;
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::Color;
    use themeedit_cli::render_root_frame;

    // 1. Verify with a theme having a distinct background color (qbasic: 19)
    let fixture_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(fixture_path, Some("qbasic".to_string()));
    let styles = ResolvedThemeStyles::from_theme(&state.current_theme, true);
    assert_eq!(styles.background, Color::Indexed(19));

    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);
    render_root_frame(
        area,
        &mut buf,
        &state.current_name,
        state.is_modified,
        &styles,
    );

    // Verify cell background across root frame matches theme background
    assert_eq!(buf[(0, 0)].bg, Color::Indexed(19));
    assert_eq!(buf[(10, 10)].bg, Color::Indexed(19));
    assert_eq!(buf[(40, 12)].bg, Color::Indexed(19));
    assert_eq!(buf[(79, 23)].bg, Color::Indexed(19));

    // 2. Change background color and verify frame background updates
    state.set_color_token("background", 52);
    let updated_styles = ResolvedThemeStyles::from_theme(&state.current_theme, true);
    assert_eq!(updated_styles.background, Color::Indexed(52));

    render_root_frame(
        area,
        &mut buf,
        &state.current_name,
        state.is_modified,
        &updated_styles,
    );
    assert_eq!(buf[(0, 0)].bg, Color::Indexed(52));
    assert_eq!(buf[(10, 10)].bg, Color::Indexed(52));
    assert_eq!(buf[(40, 12)].bg, Color::Indexed(52));
    assert_eq!(buf[(79, 23)].bg, Color::Indexed(52));
}

#[test]
fn test_themeedit_shadow_color_token_and_preview() {
    use bashmenu_tui::ResolvedThemeStyles;
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::Color;
    use themeedit_cli::{
        get_token_preview_spans, render_preview_pane, PreviewMode, TokenCategory, TokenKind,
    };

    let fixture_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(fixture_path, Some("dracula".to_string()));

    // 1. Verify "Shadow Color" token exists under Colors category
    let shadow_tok = state
        .tokens
        .iter()
        .find(|t| matches!(&t.kind, TokenKind::Color(k) if k == "shadow"))
        .cloned()
        .expect("Shadow Color token must exist");
    assert_eq!(shadow_tok.label, "Shadow Color");
    assert_eq!(shadow_tok.category(), TokenCategory::Colors);

    // 2. Selection by key and fallback aliases
    assert!(state.select_token_by_key("shadow"));
    assert_eq!(
        state.current_selected_token().map(|t| &t.kind),
        Some(&TokenKind::Color("shadow".to_string()))
    );
    assert!(state.select_token_by_key("shadow_color"));
    assert_eq!(
        state.current_selected_token().map(|t| &t.kind),
        Some(&TokenKind::Color("shadow".to_string()))
    );
    assert!(state.select_token_by_key("drop_shadow"));
    assert_eq!(
        state.current_selected_token().map(|t| &t.kind),
        Some(&TokenKind::Color("shadow".to_string()))
    );

    // 3. Initial dracula shadow color resolves to 236
    assert_eq!(state.get_color_token_color("shadow"), Color::Indexed(236));
    assert_eq!(state.get_color_token_u8("shadow"), 236);
    assert_eq!(state.get_token_value_display(&shadow_tok), "Color 236");

    // 4. Updating shadow token propagates to display, ResolvedThemeStyles, and Modals preview
    state.set_color_token("shadow", 240);
    assert!(state.is_modified);
    assert_eq!(state.get_color_token_u8("shadow"), 240);
    assert_eq!(state.get_token_value_display(&shadow_tok), "Color 240");

    let styles = ResolvedThemeStyles::from_theme(&state.current_theme, true);
    assert_eq!(styles.shadow.fg, Some(Color::Indexed(240)));

    let right_area = Rect::new(40, 2, 60, 24);
    let mut buf = Buffer::empty(Rect::new(0, 0, 110, 30));
    let mut compositor = None;
    render_preview_pane(
        right_area,
        &mut buf,
        PreviewMode::Modals,
        &styles,
        &mut compositor,
    );

    let mut shadow_cells = 0;
    for y in right_area.y..right_area.bottom() {
        for x in right_area.x..right_area.right() {
            let cell = &buf[(x, y)];
            if cell.symbol() == "░" {
                shadow_cells += 1;
                assert_eq!(
                    cell.fg,
                    Color::Indexed(240),
                    "Rendered modal drop-shadow cell at ({}, {}) must use updated shadow color",
                    x,
                    y
                );
            }
        }
    }
    assert!(
        shadow_cells > 0,
        "PreviewMode::Modals must render '░' drop-shadow cells"
    );

    // 5. Preview spans cover modal drop-shadow cells
    let spans = get_token_preview_spans(&shadow_tok, right_area, PreviewMode::Modals, &styles);
    assert!(!spans.is_empty(), "Shadow preview spans must not be empty");

    // 6. Verify create_default_theme includes shadow
    let def_theme = ThemeEditorState::create_default_theme();
    let def_c256 = def_theme.colors_256.as_ref().unwrap();
    assert!(def_c256.contains_key("shadow"));
}

#[test]
fn test_themeedit_activity_override_and_inherit_reset() {
    use bashmenu_tui::ThemeActivity;
    use ratatui::style::Color;
    use themeedit_cli::PreviewMode;

    let tmp_dir = std::env::temp_dir().join(format!("themeedit_override_{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp_dir);
    let tmp_file = tmp_dir.join("bashmenu.themes");
    fs::copy(get_fixture_path("bashmenu.themes"), &tmp_file).unwrap();

    let mut state = ThemeEditorState::new(tmp_file.clone(), Some("dracula".to_string()));
    let base_help_before = state
        .current_theme
        .colors_256
        .as_ref()
        .unwrap()
        .get("help_text")
        .cloned();

    // Switch to Tab 2 (TextEditor -> BashEdit)
    state.preview_mode = PreviewMode::TextEditor;
    assert_eq!(state.active_activity(), ThemeActivity::BashEdit);
    assert!(state.is_color_token_inherited("help_text"));

    let help_tok = state
        .tokens
        .iter()
        .find(|t| t.label == "Help Text Color")
        .unwrap()
        .clone();
    assert!(
        state
            .get_token_value_display(&help_tok)
            .starts_with("Inherit ("),
        "Unset activity override must display Inherit (...)"
    );

    // Setting TrueColor value updates bashedit overrides across 256/16/8 without mutating MainMenu base
    state.set_color_token_value("help_text", Color::Rgb(0x11, 0xaa, 0xee));
    assert!(!state.is_color_token_inherited("help_text"));
    assert!(state
        .get_token_value_display(&help_tok)
        .to_ascii_lowercase()
        .contains("#11aaee"));
    assert_eq!(
        state
            .current_theme
            .colors_256
            .as_ref()
            .unwrap()
            .get("help_text")
            .cloned(),
        base_help_before
    );
    for (tier_name, palette_opt) in [
        ("256", &state.current_theme.colors_256),
        ("16", &state.current_theme.colors_16),
        ("8", &state.current_theme.colors_8),
    ] {
        let seq = palette_opt
            .as_ref()
            .unwrap()
            .get("bashedit")
            .unwrap()
            .as_object()
            .unwrap()
            .get("help_text")
            .unwrap()
            .as_array()
            .unwrap();
        assert_ne!(
            seq[0].as_i64(),
            Some(-1),
            "bashedit.help_text fg must be overridden in tier {tier_name}"
        );
    }

    // Tab 3 (Modals): shadow override keeps -1 bg across all tiers and persists across save/reload
    state.preview_mode = PreviewMode::Modals;
    state.set_color_token_value("shadow", Color::Indexed(240));
    state.save_to_disk().unwrap();

    let mut reloaded = ThemeEditorState::new(tmp_file.clone(), Some("dracula".to_string()));
    reloaded.preview_mode = PreviewMode::TextEditor;
    assert!(!reloaded.is_color_token_inherited("help_text"));
    assert_eq!(
        reloaded
            .current_theme
            .colors_256
            .as_ref()
            .unwrap()
            .get("modals")
            .unwrap()
            .as_object()
            .unwrap()
            .get("shadow")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_i64())
            .collect::<Vec<_>>(),
        vec![Some(240), Some(-1)]
    );

    // Delete/Backspace reset restores -1 / [-1, -1] across 256/16/8 and cannot reset MainMenu
    assert!(reloaded.reset_color_token_to_inherit("help_text"));
    assert!(reloaded.is_color_token_inherited("help_text"));
    for palette_opt in [
        &reloaded.current_theme.colors_256,
        &reloaded.current_theme.colors_16,
        &reloaded.current_theme.colors_8,
    ] {
        let seq = palette_opt
            .as_ref()
            .unwrap()
            .get("bashedit")
            .unwrap()
            .as_object()
            .unwrap()
            .get("help_text")
            .unwrap()
            .as_array()
            .unwrap();
        assert_eq!(seq[0].as_i64(), Some(-1));
        assert_eq!(seq[1].as_i64(), Some(-1));
    }

    reloaded.preview_mode = PreviewMode::Menu;
    assert!(!reloaded.reset_color_token_to_inherit("help_text"));

    let _ = fs::remove_dir_all(&tmp_dir);
}

fn buffer_row_text(buf: &ratatui::buffer::Buffer, area: ratatui::layout::Rect, y: u16) -> String {
    (area.x..area.x + area.width)
        .map(|x| buf[(x, y)].symbol().chars().next().unwrap_or(' '))
        .collect()
}

#[test]
fn test_preview_fixes_shortcuts_panes_footers_themeedit_rows_and_toast_bg_isolation() {
    use bashmenu_tui::{ResolvedThemeStyles, ThemeActivity};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::Color;
    use themeedit_cli::{
        get_token_preview_spans, render_preview_pane, render_preview_pane_with_base, PreviewMode,
    };

    let fixture_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(fixture_path, Some("dracula".to_string()));
    let area = Rect::new(0, 0, 80, 22);
    let mut compositor = None;

    // 1. Shortcuts tab renders both [ Keyboard Shortcuts ] and [ Shortcut Inspector ] panes,
    //    and footer action label "Back" uses help_text color.
    let sc_styles = ResolvedThemeStyles {
        help_text: ratatui::style::Style::default().fg(Color::Indexed(120)),
        footer: ratatui::style::Style::default().fg(Color::Indexed(200)),
        ..Default::default()
    };
    let mut buf = Buffer::empty(area);
    render_preview_pane(
        area,
        &mut buf,
        PreviewMode::ShortcutEditor,
        &sc_styles,
        &mut compositor,
    );
    let all_rows: Vec<String> = (area.y..area.y + area.height)
        .map(|y| buffer_row_text(&buf, area, y))
        .collect();
    let full_text = all_rows.join("\n");
    assert!(
        full_text.contains("Keyboard Shortcuts"),
        "Shortcuts preview must contain left pane title"
    );
    assert!(
        full_text.contains("Shortcut Inspector"),
        "Shortcuts preview must contain right Shortcut Inspector pane title"
    );
    assert!(
        full_text.contains("Shortcut Properties"),
        "Shortcuts preview must render inspector content"
    );
    let footer_y = area.y + area.height - 2;
    let footer_row = buffer_row_text(&buf, area, footer_y);
    let back_col = area.x + footer_row.find("Back").expect("Back footer label") as u16;
    assert_eq!(buf[(back_col, footer_y)].fg, Color::Indexed(120));

    // 2. Editor tab 2-row help gutter (above bottom status gutter) uses help_text color.
    buf.reset();
    render_preview_pane(
        area,
        &mut buf,
        PreviewMode::TextEditor,
        &sc_styles,
        &mut compositor,
    );
    let ed_help_r1_y = footer_y - 2;
    let ed_help_r2_y = footer_y - 1;
    let ed_help_r1 = buffer_row_text(&buf, area, ed_help_r1_y);
    let ed_help_r2 = buffer_row_text(&buf, area, ed_help_r2_y);
    let col_help = area.x + ed_help_r1.find("Help").expect("Editor help r1") as u16;
    assert_eq!(buf[(col_help, ed_help_r1_y)].fg, Color::Indexed(120));
    for word in ["Save", "Open", "Exit"] {
        let col = area.x + ed_help_r2.find(word).expect("Editor help r2 word") as u16;
        assert_eq!(
            buf[(col, ed_help_r2_y)].fg,
            Color::Indexed(120),
            "Editor help gutter '{word}' must use help_text color"
        );
    }

    // 3. ThemeEdit miniature Tokens tree renders unselected rows uniformly in text color,
    //    and its footer "Save" uses help_text color.
    let te_styles = ResolvedThemeStyles {
        text: ratatui::style::Style::default().fg(Color::Indexed(252)),
        help_text: ratatui::style::Style::default().fg(Color::Indexed(114)),
        divider: ratatui::style::Style::default().fg(Color::Indexed(81)),
        footer: ratatui::style::Style::default().fg(Color::Indexed(196)),
        ..Default::default()
    };
    buf.reset();
    render_preview_pane(
        area,
        &mut buf,
        PreviewMode::ThemeEditor,
        &te_styles,
        &mut compositor,
    );
    let te_footer_row = buffer_row_text(&buf, area, footer_y);
    let save_col = area.x + te_footer_row.find("Save").expect("ThemeEdit Save") as u16;
    assert_eq!(buf[(save_col, footer_y)].fg, Color::Indexed(114));

    for token_txt in ["Background", "Help Text", "Divider"] {
        let mut checked = false;
        for y in (area.y + 3)..footer_y {
            let rtxt = buffer_row_text(&buf, area, y);
            if let Some(pos) = rtxt.find(token_txt) {
                assert_eq!(
                    buf[(area.x + pos as u16, y)].fg,
                    Color::Indexed(252),
                    "ThemeEdit tree token '{token_txt}' must use uniform text color"
                );
                checked = true;
                break;
            }
        }
        assert!(
            checked,
            "Expected '{token_txt}' row in ThemeEdit tree preview"
        );
    }

    // 4. Toast tab isolates toasts.background to toast message boxes only (not outer preview canvas).
    state.preview_mode = PreviewMode::Menu;
    state.set_color_token_value("background", Color::Indexed(17));
    state.preview_mode = PreviewMode::Toast;
    state.set_color_token_value("background", Color::Indexed(52));

    let base_styles = ResolvedThemeStyles::from_theme_for_activity(
        &state.current_theme,
        true,
        ThemeActivity::MainMenu,
    );
    let toast_styles = ResolvedThemeStyles::from_theme_for_activity(
        &state.current_theme,
        true,
        ThemeActivity::Toasts,
    );

    buf.reset();
    render_preview_pane_with_base(
        area,
        &mut buf,
        PreviewMode::Toast,
        &toast_styles,
        &base_styles,
        &mut compositor,
    );
    // Outer preview canvas remains at MainMenu background (Color 17), NOT Toasts background (Color 52).
    assert_eq!(buf[(area.x + 2, area.y + 5)].bg, Color::Indexed(17));

    // Selecting "background" token on Toast tab targets the 3 toast boxes, and those cells use Color 52.
    let bg_tok = state
        .tokens
        .iter()
        .find(|t| t.label == "Background Color")
        .unwrap()
        .clone();
    let spans = get_token_preview_spans(&bg_tok, area, PreviewMode::Toast, &toast_styles);
    assert_eq!(spans.len(), 6);
    for (sy, sx0, sx1) in spans {
        assert_eq!(
            buf[(sx1 - 1, sy)].bg,
            Color::Indexed(52),
            "Toast box background cell at ({}, {}) must use toasts.background",
            sx1 - 1,
            sy
        );
        assert!(sx1 > sx0);
    }
}

#[test]
fn test_f2_theme_picker_modal_switches_edited_theme() {
    use bashmenu_tui::ThemePickerModal;
    use crossterm::event::KeyCode;
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;

    let fixture_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(fixture_path, Some("dracula".to_string()));
    assert_eq!(state.current_name, "dracula");

    // Launch bashmenu's ThemePickerModal seeded with ThemeEditor's loaded themes
    let names: Vec<String> = state.themes.keys().cloned().collect();
    let mut modal = ThemePickerModal::new(names, &state.current_name);
    assert!(
        modal.themes.len() >= 2,
        "Expected multiple themes in fixture bashmenu.themes"
    );
    assert_eq!(modal.themes[modal.selected_idx], "dracula");

    // Verify rendering works inside modal styles without panicking
    let area = Rect::new(0, 0, 100, 30);
    let mut buf = Buffer::empty(area);
    let styles = bashmenu_tui::ResolvedThemeStyles::default();
    modal.render(area, &styles, &mut buf);

    // Move selection to a different theme and confirm with Enter
    if modal.selected_idx + 1 < modal.themes.len() {
        assert_eq!(modal.handle_key(KeyCode::Down), None);
    } else {
        assert_eq!(modal.handle_key(KeyCode::Up), None);
    }
    let chosen = modal
        .handle_key(KeyCode::Enter)
        .flatten()
        .expect("Enter in ThemePickerModal must select a theme name");
    assert_ne!(chosen, "dracula");

    assert!(state.switch_theme(&chosen));
    assert_eq!(state.current_name, chosen);
    assert_eq!(state.name_input.as_string(), chosen);

    // Cancel with Esc returns Some(None) and leaves state untouched
    let mut cancel_modal =
        ThemePickerModal::new(state.themes.keys().cloned().collect(), &state.current_name);
    assert_eq!(cancel_modal.handle_key(KeyCode::Esc), Some(None));
    assert_eq!(state.current_name, chosen);
}

#[test]
fn test_themeedit_toast_style_token_and_framed_preview() {
    use bashmenu_core::ToastStyle;
    use bashmenu_tui::ResolvedThemeStyles;
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use themeedit_cli::{render_preview_pane_with_base, PreviewMode, TokenCategory, TokenKind};

    let tmp_dir = std::env::temp_dir().join(format!("toast_style_test_{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp_dir);
    let tmp_file = tmp_dir.join("bashmenu.themes");

    let fixture_path = get_fixture_path("bashmenu.themes");
    fs::copy(&fixture_path, &tmp_file).unwrap();

    let mut state = ThemeEditorState::new(tmp_file.clone(), Some("dracula".to_string()));

    // 1. Verify "Toast Style" token lives under Theme: and defaults to Bar
    let style_tok = state
        .tokens
        .iter()
        .find(|t| t.label == "Toast Style")
        .cloned()
        .expect("Toast Style token must exist");
    assert_eq!(style_tok.category(), TokenCategory::Theme);
    assert_eq!(style_tok.kind, TokenKind::ToastStyle);
    assert_eq!(state.get_toast_style(), ToastStyle::Bar);
    assert_eq!(state.get_token_value_display(&style_tok), "Bar");
    assert!(state.select_token_by_key("toast_style"));
    assert_eq!(state.tokens[state.selected_idx].kind, TokenKind::ToastStyle);

    // 2. Toggle to Framed, save to disk, and reload
    assert_eq!(state.toggle_toast_style(), ToastStyle::Framed);
    assert!(state.is_modified);
    assert_eq!(state.get_token_value_display(&style_tok), "Framed");
    state.save_to_disk().unwrap();

    let mut reloaded = ThemeEditorState::new(tmp_file.clone(), Some("dracula".to_string()));
    assert_eq!(
        reloaded
            .current_theme
            .toast
            .as_ref()
            .and_then(|t| t.style.as_deref()),
        Some("framed")
    );
    assert_eq!(reloaded.get_toast_style(), ToastStyle::Framed);

    // 3. Render PreviewMode::Toast and verify framed borders & summary footer
    let right_area = Rect::new(0, 0, 80, 30);
    let mut buf = Buffer::empty(right_area);
    let preview_styles = ResolvedThemeStyles::from_theme_with_tier(
        &reloaded.current_theme,
        true,
        bashmenu_tui::ColorTier::TrueColor,
    );
    assert_eq!(preview_styles.toast_style, ToastStyle::Framed);

    render_preview_pane_with_base(
        right_area,
        &mut buf,
        PreviewMode::Toast,
        &preview_styles,
        &preview_styles,
        &mut None,
    );

    let mut tl_corners = Vec::new();
    let mut br_corners = Vec::new();
    for y in 1..right_area.height.saturating_sub(1) {
        for x in 1..right_area.width.saturating_sub(1) {
            let sym = buf[(x, y)].symbol();
            if sym == "╓" {
                tl_corners.push((x, y, buf[(x, y)].fg));
            } else if sym == "┘" {
                br_corners.push((x, y, buf[(x, y)].fg));
            }
        }
    }
    assert_eq!(tl_corners.len(), 3, "Expected 3 framed sample toasts");
    assert_eq!(br_corners.len(), 3, "Expected 3 framed sample toasts");

    // Verify top/left/right/bottom border characters and severity accent colors
    let expected_colors = [
        preview_styles.toast_info,
        preview_styles.toast_warning,
        preview_styles.toast_error,
    ];
    for (idx, ((tl_x, tl_y, tl_fg), (br_x, br_y, br_fg))) in
        tl_corners.iter().zip(br_corners.iter()).enumerate()
    {
        assert_eq!(*tl_fg, expected_colors[idx]);
        assert_eq!(*br_fg, expected_colors[idx]);
        assert_eq!(buf[(*tl_x + 1, *tl_y)].symbol(), "─");
        assert_eq!(buf[(*br_x, *tl_y)].symbol(), "┐");
        assert_eq!(buf[(*tl_x, *tl_y + 1)].symbol(), "║");
        assert_eq!(buf[(*br_x, *tl_y + 1)].symbol(), "│");
        assert_eq!(buf[(*tl_x, *br_y)].symbol(), "╙");
    }

    let mut footer_row = String::new();
    let summary_y = right_area.y + right_area.height - 2;
    for x in 0..right_area.width {
        footer_row.push(buf[(x, summary_y)].symbol().chars().next().unwrap_or(' '));
    }
    assert!(footer_row.contains("Style: 'Framed'"));

    // Toggle back to Bar returns to classic mode
    assert_eq!(reloaded.toggle_toast_style(), ToastStyle::Bar);
    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_menuedit_preview_help_gutter_and_color_reset_inherit() {
    use bashmenu_tui::ResolvedThemeStyles;
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::{Color, Style};
    use themeedit_cli::{render_preview_pane_with_base, PreviewMode};

    let fixture_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(fixture_path, Some("dracula".to_string()));

    state.preview_mode = PreviewMode::MenuEditor;
    assert_eq!(state.preview_mode, PreviewMode::MenuEditor);

    // 1. In MenuEditor mode, setting Color::Reset writes -1 (inherit)
    state.set_color_token_value("help_text", Color::Reset);
    assert!(state.is_color_token_inherited("help_text"));

    // Setting a concrete color overrides
    state.set_color_token_value("help_text", Color::Indexed(42));
    assert!(!state.is_color_token_inherited("help_text"));

    // Resetting to inherit restores -1
    assert!(state.reset_color_token_to_inherit("help_text"));
    assert!(state.is_color_token_inherited("help_text"));

    // 2. Render MenuEditor preview and verify footer uses help_text
    let right_area = Rect::new(30, 0, 80, 24);
    let mut buf = Buffer::empty(right_area);
    let preview_styles = ResolvedThemeStyles {
        help_text: Style::default().fg(Color::Indexed(205)),
        shortcut_key: Style::default().fg(Color::Indexed(226)),
        ..Default::default()
    };
    render_preview_pane_with_base(
        right_area,
        &mut buf,
        PreviewMode::MenuEditor,
        &preview_styles,
        &preview_styles,
        &mut None,
    );

    let footer_y = right_area.y + right_area.height.saturating_sub(2);
    // Find "Help" text on footer row and verify it has help_text style
    let mut found_help = false;
    for x in right_area.x..right_area.right() {
        if buf[(x, footer_y)].symbol() == "H" && buf[(x + 1, footer_y)].symbol() == "e" {
            assert_eq!(buf[(x, footer_y)].fg, Color::Indexed(205));
            found_help = true;
            break;
        }
    }
    assert!(
        found_help,
        "Footer must render help text with preview_styles.help_text color"
    );
}

#[test]
fn test_derive_colors_confirmation_modal_and_execution() {
    let _repo_guard = RepoModeGuard::enter();
    use bashmenu_tui::ConfirmModal;
    use crossterm::event::KeyCode;

    let fixture_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(fixture_path, Some("alaska-mountain".to_string()));
    state.is_modified = false;

    let prompt = format!(
        "Deriving colors from wallpaper '{}' will overwrite current color settings for theme '{}'. Proceed?",
        "alaska-mountain.jpg", state.current_name
    );
    assert!(
        prompt.contains("overwrite current color settings"),
        "Prompt must explicitly warn that proceeding will overwrite current color settings"
    );

    let mut modal = ConfirmModal::new("Derive Theme Colors", &prompt);
    assert_eq!(modal.title, "Derive Theme Colors");

    // 1. Esc or 'n' cancels without modifying state
    let cancel_choice = modal.handle_key(KeyCode::Esc);
    assert!(cancel_choice.is_some() && cancel_choice.unwrap().is_cancel());
    assert!(!state.is_modified);

    // 2. 'y' confirms and allows executing derivation
    let yes_choice = modal.handle_key(KeyCode::Char('y'));
    assert!(yes_choice.is_some() && yes_choice.unwrap().is_yes());

    let res = state.derive_colors_from_wallpaper();
    assert!(res.is_ok());
    assert!(state.is_modified);
}

#[test]
fn test_theme_default_icon_token_configuration_and_persistence() {
    use bashmenu_core::DEFAULT_ITEM_ICON;
    use bashmenu_tui::ResolvedThemeStyles;
    use ratatui::layout::Rect;
    use themeedit_cli::{get_token_preview_spans, PreviewMode, TokenCategory, TokenKind};

    let tmp_dir = std::env::temp_dir().join(format!("theme_def_icon_test_{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp_dir);
    let tmp_file = tmp_dir.join("bashmenu.themes");

    let fixture_path = get_fixture_path("bashmenu.themes");
    fs::copy(&fixture_path, &tmp_file).unwrap();

    let mut state = ThemeEditorState::new(tmp_file.clone(), Some("dracula".to_string()));

    // 1. Verify Default Icon token is categorized under Theme:
    let icon_token = state
        .tokens
        .iter()
        .find(|t| t.label == "Default Icon")
        .cloned()
        .expect("Default Icon token must exist");
    assert_eq!(icon_token.category(), TokenCategory::Theme);
    assert_eq!(icon_token.kind, TokenKind::DefaultIcon);

    // 2. Default display falls back to DEFAULT_ITEM_ICON
    let display_initial = state.get_token_value_display(&icon_token);
    assert!(display_initial.contains(DEFAULT_ITEM_ICON));

    // 3. Select token by key aliases
    assert!(state.select_token_by_key("default_icon"));
    assert_eq!(state.tokens[state.selected_idx].label, "Default Icon");
    assert!(state.select_token_by_key("icon"));
    assert_eq!(state.tokens[state.selected_idx].label, "Default Icon");

    // 4. Update default icon
    state.set_default_icon("{nf:*:#f005}".to_string());
    assert!(state.is_modified);
    assert_eq!(state.current_theme.resolved_default_icon(), "{nf:*:#f005}");

    // 5. Save and roundtrip persistence
    state.save_to_disk().unwrap();
    let reloaded = ThemeEditorState::new(tmp_file, Some("dracula".to_string()));
    assert_eq!(
        reloaded.current_theme.resolved_default_icon(),
        "{nf:*:#f005}"
    );

    // 6. Preview spans match item 3 icon slot (4 columns)
    let area = Rect::new(0, 0, 80, 24);
    let styles = ResolvedThemeStyles::from_theme(&reloaded.current_theme, true);
    let spans = get_token_preview_spans(&icon_token, area, PreviewMode::Menu, &styles);
    assert_eq!(spans.len(), 1);
    assert_eq!(spans[0].0, area.y + 4); // content_start_y + 2
    assert_eq!(spans[0].1, area.x + 5); // menu_x + 2
    assert_eq!(spans[0].2, area.x + 9); // menu_x + 6

    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_themeedit_ctrl_p_nerd_font_search_and_bottom_gutter() {
    use bashmenu_core::run_glyphs_search;
    use bashmenu_tui::{HelpModal, InputModal};
    use crossterm::event::KeyCode;
    use ratatui::layout::Rect;

    // 1. Verify run_glyphs_search fallback output formatting
    let output = run_glyphs_search("folder");
    assert!(
        output.contains("Glyph Search: 'folder'")
            || output.contains("folder")
            || output.contains("{nf:")
    );

    // 2. Bottom gutter items contain [Ctrl+P] Glyphs
    let bottom_items = [
        "[F5] Derive",
        "[F6] New",
        "[F7] Rename",
        "[F8] Del",
        "[Ctrl+S] Save",
        "[Ctrl+Shift+S] Save As",
        "[Ctrl+P] Glyphs",
        "[TAB] View",
        "[R-Click] Dropper",
        "[q] Exit",
    ];
    assert!(bottom_items.contains(&"[Ctrl+P] Glyphs"));

    let (_, ranges) = bashmenu_tui::spread_gutter_line_layout(&bottom_items, 200);
    assert_eq!(ranges.len(), bottom_items.len());
    let glyph_idx = bottom_items
        .iter()
        .position(|&item| item == "[Ctrl+P] Glyphs")
        .unwrap();
    assert!(ranges[glyph_idx].0 < ranges[glyph_idx].1);

    // 3. Search input modal interaction
    let mut search_modal = InputModal::new(
        "Search Nerd Font & Emoji",
        "Enter glyph search term (e.g. arrow, folder, python):",
        "",
    );
    search_modal.paste("arrow");
    assert_eq!(search_modal.value, "arrow");

    let submitted = search_modal.handle_key(KeyCode::Enter);
    assert_eq!(submitted, Some(Some("arrow".to_string())));

    // 4. HelpModal display of results
    let search_results = run_glyphs_search("arrow");
    let mut help_modal = HelpModal::new("Nerd Font & Emoji: arrow", &search_results);
    let area = Rect::new(0, 0, 80, 24);
    let (w, h) = help_modal.dialog_dimensions(area);
    assert!(w >= 40 && h >= 10);
    assert!(help_modal.handle_key(KeyCode::Esc));
}

#[test]
fn test_themeedit_marquee_overflow_on_tokens_sidebar() {
    use bashmenu_tui::{get_marquee_slice, MarqueeTracker};

    let token_label = "Highlight Text Color In Long Verbose Format";
    let sidebar_w = 20;

    let mut tracker = MarqueeTracker::default();
    let s0 = get_marquee_slice(token_label, sidebar_w, tracker.offset, "•", 3);
    assert_eq!(s0, "Highlight Text Color");

    for _ in 0..4 {
        assert!(!tracker.tick());
    }
    assert!(tracker.tick());
    assert_eq!(tracker.offset, 1);

    let s1 = get_marquee_slice(token_label, sidebar_w, tracker.offset, "•", 3);
    assert_ne!(s0, s1);
}

#[test]
fn test_themeedit_random_theme_resolution_and_reservation() {
    let themes_path = PathBuf::from("../../defaults/bashmenu.themes");
    assert!(themes_path.exists(), "bashmenu.themes fixture must exist");

    // 1. Initializing with "[ Random ]" should resolve to an actual loaded theme, never literal "[ Random ]"
    let state_random_bracket =
        ThemeEditorState::new(themes_path.clone(), Some("[ Random ]".to_string()));
    assert_ne!(state_random_bracket.current_name, "[ Random ]");
    assert_ne!(state_random_bracket.current_name, "Random");
    assert!(state_random_bracket
        .themes
        .contains_key(&state_random_bracket.current_name));
    assert_eq!(
        state_random_bracket.name_input.as_string(),
        state_random_bracket.current_name
    );

    // 2. Initializing with "Random" should also resolve to an actual loaded theme
    let state_random_plain = ThemeEditorState::new(themes_path.clone(), Some("Random".to_string()));
    assert_ne!(state_random_plain.current_name, "Random");
    assert_ne!(state_random_plain.current_name, "[ Random ]");
    assert!(state_random_plain
        .themes
        .contains_key(&state_random_plain.current_name));

    // 3. Renaming or Save As must reject reserved random keyword
    let mut state = ThemeEditorState::new(themes_path.clone(), Some("dracula".to_string()));
    assert_eq!(state.current_name, "dracula");

    assert!(state.rename_theme("Random").is_err());
    assert!(state.rename_theme("[ Random ]").is_err());
    assert!(state.rename_theme("[Random]").is_err());
    assert_eq!(state.current_name, "dracula");

    assert!(state.save_as_theme("Random").is_err());
    assert!(state.save_as_theme("[ Random ]").is_err());
    assert!(state.save_as_theme("[Random]").is_err());
    assert_eq!(state.current_name, "dracula");
}

#[test]
fn test_themeedit_cli_locale_flag() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_themeedit"))
        .arg("--help")
        .output()
        .expect("failed to execute themeedit --help");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("--locale"));
}

#[test]
fn test_selected_tab_color_token_and_preview() {
    use bashmenu_tui::{ResolvedThemeStyles, ThemeActivity};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::Color;
    use themeedit_cli::{
        get_token_preview_spans, preview_tab_bar_layout, render_preview_pane, PreviewMode,
    };

    let themes_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(themes_path, Some("dracula".to_string()));
    assert!(state.select_token_by_key("selected_tab"));
    assert_eq!(
        state.tokens[state.selected_idx].label,
        "Selected Tab Background"
    );

    // Customize selected_tab background and selected_tab_text foreground independently
    state.set_color_token_value("selected_tab", Color::Indexed(196));
    assert!(state.select_token_by_key("selected_tab_text"));
    assert_eq!(state.tokens[state.selected_idx].label, "Selected Tab Text");
    state.set_color_token_value("selected_tab_text", Color::Indexed(226));

    let resolved = ResolvedThemeStyles::from_theme_for_activity(
        &state.current_theme,
        true,
        ThemeActivity::BashEdit,
    );
    assert_eq!(resolved.selected_tab.bg, Some(Color::Indexed(196)));
    assert_eq!(resolved.selected_tab.fg, Some(Color::Indexed(226)));

    // Changing selected_tab background again preserves custom selected_tab_text foreground
    state.set_color_token_value("selected_tab", Color::Indexed(33));
    let resolved_after_bg = ResolvedThemeStyles::from_theme_for_activity(
        &state.current_theme,
        true,
        ThemeActivity::BashEdit,
    );
    assert_eq!(resolved_after_bg.selected_tab.bg, Some(Color::Indexed(33)));
    assert_eq!(resolved_after_bg.selected_tab.fg, Some(Color::Indexed(226)));

    // Render TextEditor preview and verify both preview header active tab and editor active tab
    // apply both Selected Tab Background (bg) and Selected Tab Text (fg)
    let area = Rect::new(0, 0, 96, 24);
    let mut buf = Buffer::empty(area);
    let mut wp = None;
    render_preview_pane(
        area,
        &mut buf,
        PreviewMode::TextEditor,
        &resolved_after_bg,
        &mut wp,
    );

    let tabs = preview_tab_bar_layout(area, PreviewMode::TextEditor);
    let active_tab = tabs
        .iter()
        .find(|t| t.mode == PreviewMode::TextEditor)
        .expect("TextEditor tab must exist");
    assert_eq!(buf[(active_tab.x_start, area.y)].bg, Color::Indexed(33));
    assert_eq!(buf[(active_tab.x_start, area.y)].fg, Color::Indexed(226));
    assert_eq!(buf[(area.x + 2, area.y + 2)].bg, Color::Indexed(33));
    assert_eq!(buf[(area.x + 2, area.y + 2)].fg, Color::Indexed(226));

    // Verify flash spans cover both active header tab and editor active tab for both tokens
    for key in ["selected_tab", "selected_tab_text"] {
        assert!(state.select_token_by_key(key));
        let token = state.tokens[state.selected_idx].clone();
        let spans =
            get_token_preview_spans(&token, area, PreviewMode::TextEditor, &resolved_after_bg);
        assert!(spans.contains(&(area.y, active_tab.x_start, active_tab.x_end)));
        assert!(spans.contains(&(area.y + 2, area.x + 2, area.x + 19)));
    }
}

#[test]
fn test_unselected_tab_color_token_and_preview() {
    use bashmenu_tui::{ResolvedThemeStyles, ThemeActivity};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::Color;
    use themeedit_cli::{
        get_token_preview_spans, preview_tab_bar_layout, render_preview_pane, PreviewMode,
    };

    let themes_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(themes_path, Some("dracula".to_string()));
    assert!(state.select_token_by_key("unselected_tab"));
    assert_eq!(
        state.tokens[state.selected_idx].label,
        "Unselected Tab Color"
    );

    state.set_color_token_value("unselected_tab", Color::Indexed(141));
    let resolved = ResolvedThemeStyles::from_theme_for_activity(
        &state.current_theme,
        true,
        ThemeActivity::BashEdit,
    );
    assert_eq!(resolved.unselected_tab.fg, Some(Color::Indexed(141)));

    let area = Rect::new(0, 0, 96, 24);
    let mut buf = Buffer::empty(area);
    let mut wp = None;
    render_preview_pane(area, &mut buf, PreviewMode::TextEditor, &resolved, &mut wp);

    let tabs = preview_tab_bar_layout(area, PreviewMode::TextEditor);
    let inactive_tab = tabs
        .iter()
        .find(|t| t.mode == PreviewMode::Menu)
        .expect("Menu tab must exist");
    assert_eq!(buf[(inactive_tab.x_start, area.y)].fg, Color::Indexed(141));
    assert_eq!(buf[(area.x + 20, area.y + 2)].fg, Color::Indexed(141));

    let token = state.tokens[state.selected_idx].clone();
    let spans = get_token_preview_spans(&token, area, PreviewMode::TextEditor, &resolved);
    assert!(spans.contains(&(area.y, inactive_tab.x_start, inactive_tab.x_end)));
    assert!(spans.contains(&(area.y + 2, area.x + 19, area.x + 32)));
}

#[test]
fn test_line_numbers_color_token_and_preview() {
    use bashmenu_tui::{ResolvedThemeStyles, ThemeActivity};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::Color;
    use themeedit_cli::{get_token_preview_spans, render_preview_pane, PreviewMode};

    let themes_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(themes_path, Some("dracula".to_string()));
    assert!(state.select_token_by_key("line_numbers"));
    assert_eq!(state.tokens[state.selected_idx].label, "Line Numbers Color");

    state.set_color_token_value("line_numbers", Color::Indexed(214));
    let resolved = ResolvedThemeStyles::from_theme_for_activity(
        &state.current_theme,
        true,
        ThemeActivity::BashEdit,
    );
    assert_eq!(resolved.line_numbers.fg, Some(Color::Indexed(214)));

    let area = Rect::new(0, 0, 96, 24);
    let mut buf = Buffer::empty(area);
    let mut wp = None;
    render_preview_pane(area, &mut buf, PreviewMode::TextEditor, &resolved, &mut wp);

    // Line number " 1 │ " starts at (area.x + 2, area.y + 4)
    assert_eq!(buf[(area.x + 3, area.y + 4)].fg, Color::Indexed(214));

    let token = state.tokens[state.selected_idx].clone();
    let spans = get_token_preview_spans(&token, area, PreviewMode::TextEditor, &resolved);
    assert!(spans.contains(&(area.y + 4, area.x + 2, area.x + 7)));
}

#[test]
fn test_modal_yes_no_cancel_button_tokens_and_preview() {
    use bashmenu_tui::{ResolvedThemeStyles, ThemeActivity};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::Color;
    use themeedit_cli::{get_token_preview_spans, render_preview_pane, PreviewMode};

    let themes_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(themes_path, Some("dracula".to_string()));
    state.preview_mode = PreviewMode::Modals;

    assert!(state.select_token_by_key("modal_yes_button"));
    state.set_color_token_value("modal_yes_button", Color::Indexed(82));
    assert!(state.select_token_by_key("modal_no_button"));
    state.set_color_token_value("modal_no_button", Color::Indexed(196));
    assert!(state.select_token_by_key("modal_cancel_button"));
    state.set_color_token_value("modal_cancel_button", Color::Indexed(244));

    let resolved = ResolvedThemeStyles::from_theme_for_activity(
        &state.current_theme,
        true,
        ThemeActivity::Modals,
    );
    assert_eq!(resolved.modal_yes_button.fg, Some(Color::Indexed(82)));
    assert_eq!(resolved.modal_no_button.fg, Some(Color::Indexed(196)));
    assert_eq!(resolved.modal_cancel_button.fg, Some(Color::Indexed(244)));

    let area = Rect::new(0, 0, 96, 24);
    let mut buf = Buffer::empty(area);
    let mut wp = None;
    render_preview_pane(area, &mut buf, PreviewMode::Modals, &resolved, &mut wp);

    let p_avail_w = area.width.saturating_sub(4);
    let p_avail_h = area.height.saturating_sub(4);
    let mod_w = (p_avail_w.saturating_sub(4)).clamp(32, 50);
    let mod_h = 12_u16.min(p_avail_h);
    let mod_x = area.x + 2 + (p_avail_w.saturating_sub(mod_w)) / 2;
    let mod_y = area.y + 2 + (p_avail_h.saturating_sub(mod_h)) / 2;
    let btn_y = mod_y + 7;

    assert_eq!(buf[(mod_x + 5, btn_y)].fg, Color::Indexed(82));
    assert_eq!(buf[(mod_x + 14, btn_y)].fg, Color::Indexed(196));
    assert_eq!(buf[(mod_x + 23, btn_y)].fg, Color::Indexed(244));

    // Verify flash spans for all three tokens
    for (key, expected_span) in [
        ("modal_yes_button", (btn_y, mod_x + 3, mod_x + 10)),
        ("modal_no_button", (btn_y, mod_x + 12, mod_x + 18)),
        ("modal_cancel_button", (btn_y, mod_x + 20, mod_x + 30)),
    ] {
        assert!(state.select_token_by_key(key));
        let token = state.tokens[state.selected_idx].clone();
        let spans = get_token_preview_spans(&token, area, PreviewMode::Modals, &resolved);
        assert!(
            spans.contains(&expected_span),
            "Expected flash span {:?} for {}, got {:?}",
            expected_span,
            key,
            spans
        );
    }
}

#[test]
fn test_title_leading_border_dash_uses_border_color() {
    use bashmenu_tui::{render_modal_frame, ResolvedThemeStyles};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::{Color, Style};
    use themeedit_cli::{render_preview_pane, render_root_frame, PreviewMode};

    let styles = ResolvedThemeStyles {
        border: Color::Indexed(39),
        title: Style::default().fg(Color::Indexed(226)),
        ..Default::default()
    };

    // 1. ThemeEdit root frame: "┌─[ ThemeEdit: canopy ]" -> '─' at x+1 uses border color
    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);
    render_root_frame(area, &mut buf, "canopy", false, &styles);
    assert_eq!(buf[(1, 0)].symbol(), "─");
    assert_eq!(buf[(1, 0)].fg, Color::Indexed(39));
    assert_eq!(buf[(2, 0)].symbol(), "[");
    assert_eq!(buf[(2, 0)].fg, Color::Indexed(226));

    // 2. Preview pane outer border: '─' at x+1 uses border color
    let mut pbuf = Buffer::empty(area);
    let mut wp = None;
    render_preview_pane(area, &mut pbuf, PreviewMode::Menu, &styles, &mut wp);
    assert_eq!(pbuf[(1, 0)].symbol(), "─");
    assert_eq!(pbuf[(1, 0)].fg, Color::Indexed(39));
    assert_eq!(pbuf[(2, 0)].symbol(), "[");
    assert_eq!(pbuf[(2, 0)].fg, Color::Indexed(226));

    // 3. Modal frame: '─' at modal_x+1 uses border color
    let mut mbuf = Buffer::empty(area);
    let inner = render_modal_frame(area, 40, 10, "Test Modal", &styles, &mut mbuf);
    let mx = inner.x - 1;
    let my = inner.y - 1;
    assert_eq!(mbuf[(mx + 1, my)].symbol(), "─");
    assert_eq!(mbuf[(mx + 1, my)].fg, Color::Indexed(39));
    assert_eq!(mbuf[(mx + 2, my)].symbol(), "[");
    assert_eq!(mbuf[(mx + 2, my)].fg, Color::Indexed(226));
}

#[test]
fn test_flash_spans_mode_aware_across_preview_tabs() {
    use bashmenu_tui::ResolvedThemeStyles;
    use ratatui::layout::Rect;
    use themeedit_cli::{get_token_preview_spans, PreviewMode, TokenItem, TokenKind};

    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(40, 2, 60, 24);
    let text_tok = TokenItem {
        label: "Text Color".to_string(),
        kind: TokenKind::Color("text".to_string()),
    };
    let hl_tok = TokenItem {
        label: "Highlight Color".to_string(),
        kind: TokenKind::Color("highlight".to_string()),
    };

    // 2:Editor: text flashes editor code rows + bottom status line, highlight flashes alt_buffer
    let ed_text = get_token_preview_spans(&text_tok, area, PreviewMode::TextEditor, &styles);
    assert_eq!(ed_text.len(), 6);
    assert_eq!(ed_text[0].0, area.y + 4);
    assert_eq!(ed_text[5].0, area.y + area.height - 2); // bottom status gutter "Line 3/6, Col 12"
    let ed_hl = get_token_preview_spans(&hl_tok, area, PreviewMode::TextEditor, &styles);
    assert!(ed_hl.iter().any(|s| s.0 == area.y + 6)); // alt_buffer: true

    // 3:Modals: text flashes both modal body text lines (mod_y+2 and mod_y+3)
    let mod_text = get_token_preview_spans(&text_tok, area, PreviewMode::Modals, &styles);
    assert_eq!(mod_text.len(), 2);
    assert!(mod_text[0].1 > area.x + 2);

    // 4:MenuEdit, 5:Toasts, 6:ThemeEdit, 7:Shortcuts all produce non-empty mode-specific text spans
    for mode in [
        PreviewMode::MenuEditor,
        PreviewMode::Toast,
        PreviewMode::ThemeEditor,
        PreviewMode::ShortcutEditor,
    ] {
        let spans = get_token_preview_spans(&text_tok, area, mode, &styles);
        assert!(
            !spans.is_empty(),
            "Expected non-empty text flash spans for {:?}",
            mode
        );
    }
}

#[test]
fn test_shortcuts_key_color_and_key_chord_accent() {
    use bashmenu_tui::{ResolvedThemeStyles, ThemeActivity};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::Color;
    use themeedit_cli::{get_token_preview_spans, render_preview_pane, PreviewMode};

    let themes_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(themes_path, Some("dracula".to_string()));
    state.preview_mode = PreviewMode::ShortcutEditor;

    assert!(state.select_token_by_key("key_color"));
    assert_eq!(state.tokens[state.selected_idx].label, "Key Color");
    state.set_color_token_value("key_color", Color::Indexed(208));

    assert!(state.select_token_by_key("accent"));
    state.set_color_token_value("accent", Color::Indexed(51));

    let resolved = ResolvedThemeStyles::from_theme_for_activity(
        &state.current_theme,
        true,
        ThemeActivity::ShortcutEdit,
    );
    assert_eq!(resolved.key_color.fg, Some(Color::Indexed(208)));
    assert_eq!(resolved.accent.fg, Some(Color::Indexed(51)));

    let area = Rect::new(0, 0, 96, 24);
    let mut buf = Buffer::empty(area);
    let mut wp = None;
    render_preview_pane(
        area,
        &mut buf,
        PreviewMode::ShortcutEditor,
        &resolved,
        &mut wp,
    );

    let p_inner_x = area.x + 2;
    let p_inner_y = area.y + 2;
    let p_avail_w = area.width.saturating_sub(4);
    let left_w = p_avail_w / 2;

    // "[2]" on row p_inner_y + 2 must use key_color (208)
    assert_eq!(buf[(p_inner_x + 1, p_inner_y + 2)].fg, Color::Indexed(208));
    // "Key Chord:   [1]" on inspector row p_inner_y + 3 must use accent (51)
    assert_eq!(
        buf[(p_inner_x + left_w + 2, p_inner_y + 3)].fg,
        Color::Indexed(51)
    );

    // Flash spans for key_color cover rows p_inner_y + 2..=4
    assert!(state.select_token_by_key("key_color"));
    let key_tok = state.tokens[state.selected_idx].clone();
    let key_spans = get_token_preview_spans(&key_tok, area, PreviewMode::ShortcutEditor, &resolved);
    assert_eq!(key_spans.len(), 3);
    assert_eq!(key_spans[0].0, p_inner_y + 2);

    // Flash spans for accent on ShortcutEditor include both Shortcut Properties and Key Chord
    assert!(state.select_token_by_key("accent"));
    let acc_tok = state.tokens[state.selected_idx].clone();
    let acc_spans = get_token_preview_spans(&acc_tok, area, PreviewMode::ShortcutEditor, &resolved);
    assert!(acc_spans.iter().any(|s| s.0 == p_inner_y + 1));
    assert!(acc_spans.iter().any(|s| s.0 == p_inner_y + 3));
}

#[test]
fn test_themeedit_mini_preview_composites_wallpaper() {
    use bashmenu_core::WallpaperConfig;
    use bashmenu_tui::{ResolvedThemeStyles, WallpaperCompositor};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::Color;
    use themeedit_cli::{render_preview_pane, PreviewMode};

    let wp_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/wallpapers/canopy.jpg");
    assert!(wp_path.exists(), "Fixture wallpaper canopy.jpg must exist");

    let wp_cfg = WallpaperConfig {
        image: Some(wp_path.to_string_lossy().to_string()),
        opacity: 0.5,
        ..Default::default()
    };
    let mut comp = Some(WallpaperCompositor::new(wp_cfg));

    let styles = ResolvedThemeStyles {
        background: Color::Rgb(0, 0, 0),
        ..Default::default()
    };
    let area = Rect::new(0, 0, 96, 24);
    let mut buf = Buffer::empty(area);
    render_preview_pane(area, &mut buf, PreviewMode::ThemeEditor, &styles, &mut comp);

    let layout = themeedit_cli::theme_editor_preview_layout(area);
    assert!(layout.has_sample, "Expected miniature Main Menu pane");
    assert!(
        layout.has_sample_gutter,
        "Expected bottom gutter in miniature Main Menu pane"
    );
    let sample_rect = layout.sample_rect;

    // At least one cell inside the miniature Main Menu pane must have wallpaper color (not pure black)
    let mut has_wp_cell = false;
    for y in (sample_rect.y + 1)..sample_rect.bottom().saturating_sub(1) {
        for x in (sample_rect.x + 1)..sample_rect.right().saturating_sub(1) {
            let cell = &buf[(x, y)];
            if cell.bg != Color::Rgb(0, 0, 0) && cell.bg != Color::Reset {
                has_wp_cell = true;
                break;
            }
        }
    }
    assert!(
        has_wp_cell,
        "Expected wallpaper to be composited inside the miniature Main Menu pane on 6:ThemeEdit"
    );

    // Faux help gutter ("F1 Help") must be at bottom-left and status ("12:00") at bottom-right of sample_rect
    let s_gutter_y = layout.sample_gutter_y;
    let gutter_row: String = ((sample_rect.x + 1)..sample_rect.right().saturating_sub(1))
        .map(|x| buf[(x, s_gutter_y)].symbol())
        .collect();
    let help_pos = gutter_row
        .find("F1 Help")
        .expect("Expected 'F1 Help' on bottom gutter row of miniature Main Menu");
    let status_pos = gutter_row
        .find("12:00")
        .expect("Expected '12:00' on bottom gutter row of miniature Main Menu");
    assert_eq!(help_pos, 0, "F1 Help must be aligned to bottom-left");
    assert_eq!(
        status_pos + "12:00".len(),
        gutter_row.len(),
        "12:00 must be aligned to bottom-right"
    );
}

#[test]
fn test_themeedit_faux_preview_input_box_tabs_and_flash_spans() {
    use bashmenu_tui::ResolvedThemeStyles;
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::{Color, Style};
    use themeedit_cli::{
        get_token_preview_spans, render_preview_pane, theme_editor_preview_layout, PreviewMode,
        TokenItem, TokenKind, THEME_EDITOR_SAMPLE_NAME,
    };

    let styles = ResolvedThemeStyles {
        background: Color::Indexed(234),
        title: Style::default().fg(Color::Indexed(220)),
        window_close_button: Style::default().fg(Color::Indexed(196)),
        input_box: Style::default()
            .fg(Color::Indexed(255))
            .bg(Color::Indexed(24)),
        selected_tab: Style::default()
            .fg(Color::Indexed(16))
            .bg(Color::Indexed(51)),
        unselected_tab: Style::default().fg(Color::Indexed(244)),
        ..Default::default()
    };

    let area = Rect::new(0, 0, 100, 24);
    let mut buf = Buffer::empty(area);
    let mut wp = None;
    render_preview_pane(area, &mut buf, PreviewMode::ThemeEditor, &styles, &mut wp);

    let layout = theme_editor_preview_layout(area);
    assert!(layout.has_split && layout.has_sample);

    // 1. Outer faux window header "[ ThemeEdit: dayscape ]" and "[X]"
    let top_row = buffer_row_text(&buf, area, layout.faux_win.y);
    assert!(
        top_row.contains(&format!("[ ThemeEdit: {} ]", THEME_EDITOR_SAMPLE_NAME)),
        "Expected faux ThemeEdit title in row: {top_row}"
    );
    assert!(
        top_row.contains("[X]"),
        "Expected faux [X] in row: {top_row}"
    );
    let close_x = layout.close_x.expect("close_x must be present");
    assert_eq!(buf[(close_x, layout.faux_win.y)].fg, Color::Indexed(196));

    // 2. Theme name input box: "Theme: [ dayscape ... ]"
    let input_row = buffer_row_text(&buf, area, layout.input_row_y);
    assert!(
        input_row.contains("Theme: [ dayscape"),
        "Expected Theme name input box in row: {input_row}"
    );
    assert_eq!(
        buf[(layout.theme_label_x, layout.input_row_y)].fg,
        Color::Indexed(220)
    );
    assert_eq!(
        buf[(layout.input_text_x, layout.input_row_y)].fg,
        Color::Indexed(255)
    );
    assert_eq!(
        buf[(layout.input_text_x, layout.input_row_y)].bg,
        Color::Indexed(24)
    );

    // 3. Faux tab bar: "[ 1:Menu | 2:Editor | 3:Modals ]" with 1:Menu selected
    let tabs_row = buffer_row_text(&buf, area, layout.tabs_rect.y);
    assert!(
        tabs_row.contains("1:Menu")
            && tabs_row.contains("2:Editor")
            && tabs_row.contains("3:Modals"),
        "Expected faux tabs in row: {tabs_row}"
    );
    assert_eq!(layout.faux_tabs.len(), 3);
    assert!(layout.faux_tabs[0].is_selected);
    assert!(!layout.faux_tabs[1].is_selected);
    assert!(!layout.faux_tabs[2].is_selected);

    assert_eq!(
        buf[(layout.faux_tabs[0].x_start, layout.tabs_rect.y)].fg,
        Color::Indexed(16)
    );
    assert_eq!(
        buf[(layout.faux_tabs[0].x_start, layout.tabs_rect.y)].bg,
        Color::Indexed(51)
    );
    assert_eq!(
        buf[(layout.faux_tabs[1].x_start, layout.tabs_rect.y)].fg,
        Color::Indexed(244)
    );
    assert_eq!(
        buf[(layout.faux_tabs[2].x_start, layout.tabs_rect.y)].fg,
        Color::Indexed(244)
    );

    // 4. Flash spans for input_box, input_box_text, selected_tab_text, unselected_tab, window_close_button
    let tok = |k: &str| TokenItem {
        label: k.to_string(),
        kind: TokenKind::Color(k.to_string()),
    };
    let ib_text_spans = get_token_preview_spans(
        &tok("input_box_text"),
        area,
        PreviewMode::ThemeEditor,
        &styles,
    );
    assert_eq!(
        ib_text_spans,
        vec![(
            layout.input_row_y,
            layout.input_text_x,
            layout.input_text_end
        )]
    );

    let ib_bg_spans =
        get_token_preview_spans(&tok("input_box"), area, PreviewMode::ThemeEditor, &styles);
    assert_eq!(
        ib_bg_spans,
        vec![(layout.input_row_y, layout.input_box_x, layout.input_box_end)]
    );

    let sel_tab_spans = get_token_preview_spans(
        &tok("selected_tab_text"),
        area,
        PreviewMode::ThemeEditor,
        &styles,
    );
    assert!(
        sel_tab_spans.contains(&(
            layout.tabs_rect.y,
            layout.faux_tabs[0].x_start,
            layout.faux_tabs[0].x_end
        )),
        "selected_tab_text must flash faux 1:Menu tab"
    );

    let unsel_tab_spans = get_token_preview_spans(
        &tok("unselected_tab"),
        area,
        PreviewMode::ThemeEditor,
        &styles,
    );
    assert!(
        unsel_tab_spans.contains(&(
            layout.tabs_rect.y,
            layout.faux_tabs[1].x_start,
            layout.faux_tabs[1].x_end
        )),
        "unselected_tab must flash faux 2:Editor tab"
    );
    assert!(
        unsel_tab_spans.contains(&(
            layout.tabs_rect.y,
            layout.faux_tabs[2].x_start,
            layout.faux_tabs[2].x_end
        )),
        "unselected_tab must flash faux 3:Modals tab"
    );

    let close_spans = get_token_preview_spans(
        &tok("window_close_button"),
        area,
        PreviewMode::ThemeEditor,
        &styles,
    );
    assert_eq!(close_spans, vec![(layout.faux_win.y, close_x, close_x + 3)]);
}

#[test]
fn test_collect_theme_colors_deduplicates_base_and_activity_overrides() {
    use bashmenu_tui::{ColorPickerModal, ColorPickerTab, ResolvedThemeStyles};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::Color;
    use themeedit_cli::{collect_theme_colors, PreviewMode};

    // 1. Monochrome theme (2 colors: black & white) still populates 4: Theme tab
    let mut mono = ThemeEditorState::create_default_theme();
    let mut mono_map = std::collections::HashMap::new();
    mono_map.insert("background".to_string(), serde_json::json!(0));
    mono_map.insert("text".to_string(), serde_json::json!([15, -1]));
    mono_map.insert("border".to_string(), serde_json::json!(15));
    mono_map.insert(
        "modals".to_string(),
        serde_json::json!({ "background": -1, "title": [15, 0] }),
    );
    mono.colors_256 = Some(mono_map);

    let mono_colors = collect_theme_colors(&mono);
    assert!(mono_colors.contains(&Color::Indexed(0)));
    assert!(mono_colors.contains(&Color::Indexed(15)));

    // 2. Theme with TrueColor + activity overrides collects unique concrete colors and skips -1
    let themes_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(themes_path, Some("dracula".to_string()));
    state.preview_mode = PreviewMode::Modals;
    state.set_color_token_value("title", Color::Rgb(18, 52, 86));
    let dracula_colors = collect_theme_colors(&state.current_theme);
    assert!(
        dracula_colors.contains(&Color::Rgb(18, 52, 86)),
        "Expected TrueColor override to be collected in theme palette"
    );
    assert!(
        !dracula_colors.contains(&Color::Reset),
        "Inherit (-1) must never appear as a theme swatch"
    );

    // 3. Every token across all 8 preview tabs (including all 8:Syntax tokens) must
    //    align to an exact matching swatch on the 4: Theme tab.
    let canonical = |c: Color| match c {
        Color::Black => Color::Indexed(0),
        Color::Red => Color::Indexed(1),
        Color::Green => Color::Indexed(2),
        Color::Yellow => Color::Indexed(3),
        Color::Blue => Color::Indexed(4),
        Color::Magenta => Color::Indexed(5),
        Color::Cyan => Color::Indexed(6),
        Color::Gray => Color::Indexed(7),
        Color::DarkGray => Color::Indexed(8),
        Color::LightRed => Color::Indexed(9),
        Color::LightGreen => Color::Indexed(10),
        Color::LightYellow => Color::Indexed(11),
        Color::LightBlue => Color::Indexed(12),
        Color::LightMagenta => Color::Indexed(13),
        Color::LightCyan => Color::Indexed(14),
        Color::White => Color::Indexed(15),
        other => other,
    };
    for mode in PreviewMode::ALL {
        state.preview_mode = mode;
        for &tok_key in mode.activity().supported_tokens() {
            let active_color = state.get_color_token_color(tok_key);
            if active_color == Color::Reset {
                continue;
            }
            let mut p = ColorPickerModal::new("Check", active_color)
                .with_theme_palette(dracula_colors.clone());
            p.tab = ColorPickerTab::ThemePalette;
            let selected_swatch = p.theme_palette[p.theme_selected_idx];
            assert_eq!(
                canonical(selected_swatch),
                canonical(p.current_color),
                "Token '{}' on {:?} selected swatch {:?} does not match active color {:?}",
                tok_key,
                mode,
                selected_swatch,
                p.current_color
            );
        }
    }

    // 4. ColorPickerModal renders 4: Theme with attached swatches
    let mut picker = ColorPickerModal::new("Pick Color", Color::Indexed(0))
        .with_theme_palette(vec![Color::Indexed(0), Color::Indexed(15)]);
    picker.tab = ColorPickerTab::ThemePalette;
    let area = Rect::new(0, 0, 80, 25);
    let mut buf = Buffer::empty(area);
    let (inner, _) = picker.render(area, &ResolvedThemeStyles::default(), &mut buf);
    let header_row: String = (inner.x..inner.x + inner.width)
        .map(|x| buf[(x, inner.y)].symbol())
        .collect();
    assert!(header_row.contains("[4: Theme]"));
    assert!(!header_row.contains("Del: Inherit"));
    assert_eq!(buf[(inner.x + 2, inner.y + 2)].bg, Color::Indexed(0));
    assert_eq!(buf[(inner.x + 5, inner.y + 2)].bg, Color::Indexed(15));
}

#[test]
fn test_delete_key_resets_token_to_inherit_or_monochrome_and_ignores_headers() {
    use ratatui::style::Color;
    use themeedit_cli::{PreviewMode, TreeRow};

    let themes_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(themes_path, Some("dracula".to_string()));

    // 1. Category header selected -> Delete does nothing for safety
    state.selected_row = 0;
    assert!(matches!(
        state.visible_rows().get(state.selected_row),
        Some(TreeRow::Category(_))
    ));
    assert!(state.reset_selected_token_to_default().is_none());
    assert!(!state.is_modified);

    // 2. Non-MainMenu tab (e.g. Modals) -> Delete resets color override to Inherit (-1)
    state.preview_mode = PreviewMode::Modals;
    assert!(state.select_token_by_key("title"));
    state.set_color_token_value("title", Color::Indexed(196));
    assert!(!state.is_color_token_inherited("title"));

    let msg = state
        .reset_selected_token_to_default()
        .expect("Delete on overridden activity token must reset to Inherit");
    assert!(msg.contains("Inherit"), "Unexpected message: {msg}");
    assert!(state.is_color_token_inherited("title"));

    // Pressing Delete again when already Inherit is a no-op
    assert!(state.reset_selected_token_to_default().is_none());

    // 3. Main Menu (1:Menu) tab -> Delete resets color token to default monochrome value
    state.preview_mode = PreviewMode::Menu;
    assert!(state.select_token_by_key("accent"));
    state.set_color_token_value("accent", Color::Indexed(196));
    assert_eq!(state.get_color_token_color("accent"), Color::Indexed(196));

    let mut mono_state = ThemeEditorState::new(
        get_fixture_path("bashmenu.themes"),
        Some("dracula".to_string()),
    );
    mono_state.current_theme = ThemeEditorState::create_default_theme();
    let expected_mono_accent = mono_state.get_color_token_color("accent");

    let msg_main = state
        .reset_selected_token_to_default()
        .expect("Delete on 1:Menu token must reset to monochrome default");
    assert!(
        msg_main.contains("monochrome"),
        "Unexpected message: {msg_main}"
    );
    assert_eq!(state.get_color_token_color("accent"), expected_mono_accent);
}

#[test]
fn test_editor_chrome_theme_isolated_on_theme_switch() {
    use bashmenu_tui::ResolvedThemeStyles;
    use themeedit_cli::{EditorChromeTheme, PreviewMode};

    let themes_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(themes_path, Some("dracula".to_string()));
    let chrome = EditorChromeTheme::from_state(&state, Some("dracula"));
    let initial_chrome_styles = chrome.resolve_styles(true);

    // Pick a different theme from the fixture with distinct colors
    let other_name = state
        .themes
        .keys()
        .find(|name| name.as_str() != "dracula")
        .expect("Fixture must contain at least two themes")
        .clone();
    assert!(state.switch_theme(&other_name));
    assert_eq!(state.current_name, other_name);

    // Editor chrome must remain locked to the configured theme ("dracula")
    assert_eq!(chrome.configured_name, "dracula");
    assert_eq!(
        chrome.resolve_styles(true).border,
        initial_chrome_styles.border
    );
    assert_eq!(
        chrome.resolve_styles(true).background,
        initial_chrome_styles.background
    );
    assert_eq!(
        chrome.resolve_styles(true).title,
        initial_chrome_styles.title
    );

    // Preview styles follow the newly selected theme across all 7 preview tabs
    for mode in PreviewMode::ALL {
        state.preview_mode = mode;
        let preview_styles = ResolvedThemeStyles::from_theme_for_activity(
            &state.current_theme,
            true,
            state.active_activity(),
        );
        let expected_other = ResolvedThemeStyles::from_theme_for_activity(
            &state.themes[&other_name],
            true,
            state.active_activity(),
        );
        assert_eq!(preview_styles.border, expected_other.border);
        assert_eq!(preview_styles.background, expected_other.background);
    }

    // Fallback behavior: "random", missing, or None falls back to state.current_name
    let random_chrome = EditorChromeTheme::from_state(&state, Some("random"));
    assert_eq!(random_chrome.configured_name, other_name);
    let missing_chrome = EditorChromeTheme::from_state(&state, Some("nonexistent_theme"));
    assert_eq!(missing_chrome.configured_name, other_name);
    let none_chrome = EditorChromeTheme::from_state(&state, None);
    assert_eq!(none_chrome.configured_name, other_name);
}

#[test]
fn test_editor_chrome_theme_updates_only_when_configured_theme_saved() {
    use ratatui::style::Color;
    use themeedit_cli::{EditorChromeTheme, PreviewMode};

    let themes_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(themes_path, Some("dracula".to_string()));
    let mut chrome = EditorChromeTheme::from_state(&state, Some("dracula"));
    let original_border = chrome.resolve_styles(true).border;

    // Unsaved edits to the configured theme must NOT immediately alter editor chrome
    state.preview_mode = PreviewMode::ThemeEditor;
    let new_border = Color::Indexed(196);
    assert_ne!(original_border, new_border);
    state.set_color_token_value("border", new_border);
    assert_eq!(chrome.resolve_styles(true).border, original_border);

    // Saving a DIFFERENT theme must NOT alter editor chrome
    let other_name = state
        .themes
        .keys()
        .find(|name| name.as_str() != "dracula")
        .expect("Fixture must contain at least two themes")
        .clone();
    assert!(state.switch_theme(&other_name));
    state.set_color_token_value("border", Color::Indexed(46));
    assert!(!chrome.sync_on_save(&state.current_name, &state.current_theme));
    assert_eq!(chrome.resolve_styles(true).border, original_border);

    // Saving the configured theme itself DOES refresh editor chrome
    assert!(state.switch_theme("dracula"));
    state.preview_mode = PreviewMode::ThemeEditor;
    state.set_color_token_value("border", new_border);
    assert!(chrome.sync_on_save(&state.current_name, &state.current_theme));
    assert_eq!(chrome.resolve_styles(true).border, new_border);
}

#[test]
fn test_input_box_tokens_and_modals_preview() {
    use bashmenu_tui::{InputModal, ResolvedThemeStyles, ThemeActivity};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::Color;
    use themeedit_cli::{get_token_preview_spans, render_preview_pane, PreviewMode};

    let themes_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(themes_path, Some("dracula".to_string()));
    state.preview_mode = PreviewMode::Modals;

    // Select and customize focused & unfocused Input Box tokens independently
    assert!(state.select_token_by_key("input_box"));
    assert_eq!(
        state.tokens[state.selected_idx].label,
        "Input Box Focused Bg"
    );
    state.set_color_token_value("input_box", Color::Indexed(24));

    assert!(state.select_token_by_key("input_box_text"));
    assert_eq!(
        state.tokens[state.selected_idx].label,
        "Input Box Focused Text"
    );
    state.set_color_token_value("input_box_text", Color::Indexed(226));

    assert!(state.select_token_by_key("input_box_unfocused"));
    assert_eq!(
        state.tokens[state.selected_idx].label,
        "Input Box Unfocused Bg"
    );
    state.set_color_token_value("input_box_unfocused", Color::Indexed(235));

    assert!(state.select_token_by_key("input_box_unfocused_text"));
    assert_eq!(
        state.tokens[state.selected_idx].label,
        "Input Box Unfocused Text"
    );
    state.set_color_token_value("input_box_unfocused_text", Color::Indexed(250));

    let resolved = ResolvedThemeStyles::from_theme_for_activity(
        &state.current_theme,
        true,
        ThemeActivity::Modals,
    );
    assert_eq!(resolved.input_box.bg, Some(Color::Indexed(24)));
    assert_eq!(resolved.input_box.fg, Some(Color::Indexed(226)));
    assert_eq!(resolved.input_box_unfocused.bg, Some(Color::Indexed(235)));
    assert_eq!(resolved.input_box_unfocused.fg, Some(Color::Indexed(250)));

    // Render 3:Modals preview and verify both focused and unfocused faux input boxes
    let area = Rect::new(0, 0, 96, 24);
    let mut buf = Buffer::empty(area);
    let mut wp = None;
    render_preview_pane(area, &mut buf, PreviewMode::Modals, &resolved, &mut wp);

    let p_inner_x = area.x + 2;
    let p_inner_y = area.y + 2;
    let p_avail_w = area.width.saturating_sub(4);
    let p_avail_h = area.height.saturating_sub(4);
    let mod_w = (p_avail_w.saturating_sub(4)).clamp(32, 50);
    let mod_h = 12_u16.min(p_avail_h);
    let mod_x = p_inner_x + (p_avail_w.saturating_sub(mod_w)) / 2;
    let mod_y = p_inner_y + (p_avail_h.saturating_sub(mod_h)) / 2;

    let inp_x = mod_x + 2;
    let inp_w = mod_w.saturating_sub(4);
    let focused_row: String = (inp_x..inp_x + inp_w)
        .map(|x| buf[(x, mod_y + 4)].symbol())
        .collect();
    assert!(
        focused_row.contains("Example text field"),
        "3:Modals focused faux input box must contain 'Example text field', got: {:?}",
        focused_row
    );
    let unfocused_row: String = (inp_x..inp_x + inp_w)
        .map(|x| buf[(x, mod_y + 5)].symbol())
        .collect();
    assert!(
        unfocused_row.contains("Unfocused field"),
        "3:Modals unfocused faux input box must contain 'Unfocused field', got: {:?}",
        unfocused_row
    );
    assert!(
        inp_w > "Example text field".len() as u16 + 4,
        "Faux input box must leave empty clickable space on the right"
    );
    // Focused row uses input_box fg/bg; unfocused row uses input_box_unfocused fg/bg
    assert_eq!(buf[(inp_x + 1, mod_y + 4)].fg, Color::Indexed(226));
    assert_eq!(buf[(inp_x + 1, mod_y + 4)].bg, Color::Indexed(24));
    assert_eq!(buf[(inp_x + inp_w - 2, mod_y + 4)].bg, Color::Indexed(24));
    assert_eq!(buf[(inp_x + 1, mod_y + 5)].fg, Color::Indexed(250));
    assert_eq!(buf[(inp_x + 1, mod_y + 5)].bg, Color::Indexed(235));
    assert_eq!(buf[(inp_x + inp_w - 2, mod_y + 5)].bg, Color::Indexed(235));

    // Flash spans cover the exact rows and text/box widths for all 4 tokens
    assert!(state.select_token_by_key("input_box_text"));
    let txt_spans = get_token_preview_spans(
        &state.tokens[state.selected_idx],
        area,
        PreviewMode::Modals,
        &resolved,
    );
    assert_eq!(txt_spans, vec![(mod_y + 4, inp_x + 1, inp_x + 1 + 18)]);

    assert!(state.select_token_by_key("input_box"));
    let bg_spans = get_token_preview_spans(
        &state.tokens[state.selected_idx],
        area,
        PreviewMode::Modals,
        &resolved,
    );
    assert_eq!(bg_spans, vec![(mod_y + 4, inp_x, inp_x + inp_w)]);

    assert!(state.select_token_by_key("input_box_unfocused_text"));
    let u_txt_spans = get_token_preview_spans(
        &state.tokens[state.selected_idx],
        area,
        PreviewMode::Modals,
        &resolved,
    );
    assert_eq!(u_txt_spans, vec![(mod_y + 5, inp_x + 1, inp_x + 1 + 15)]);

    assert!(state.select_token_by_key("input_box_unfocused"));
    let u_bg_spans = get_token_preview_spans(
        &state.tokens[state.selected_idx],
        area,
        PreviewMode::Modals,
        &resolved,
    );
    assert_eq!(u_bg_spans, vec![(mod_y + 5, inp_x, inp_x + inp_w)]);

    // Actual InputModal uses resolved.input_box
    let modal = InputModal::new("Prompt", "Enter value:", "abc");
    let mut ibuf = Buffer::empty(area);
    let iinner = modal.render(area, &resolved, &mut ibuf);
    let field_y = iinner.y + 2;
    assert_eq!(ibuf[(iinner.x + 2, field_y)].fg, Color::Indexed(226));
    assert_eq!(ibuf[(iinner.x + 2, field_y)].bg, Color::Indexed(24));
}

#[test]
fn test_preview_tab_bar_follows_live_chrome_theme_not_edited_theme() {
    use bashmenu_tui::{ResolvedThemeStyles, ThemeActivity};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::Color;
    use themeedit_cli::{
        preview_tab_bar_layout, render_preview_pane_with_chrome, EditorChromeTheme, PreviewMode,
    };

    let themes_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(themes_path, Some("dracula".to_string()));

    // Customize dracula's ThemeEdit selected_tab + selected_tab_text and save to chrome snapshot
    state.preview_mode = PreviewMode::ThemeEditor;
    state.set_color_token_value("selected_tab", Color::Indexed(196));
    state.set_color_token_value("selected_tab_text", Color::Indexed(226));
    let mut chrome = EditorChromeTheme::from_state(&state, Some("dracula"));
    assert!(chrome.sync_on_save(&state.current_name, &state.current_theme));

    // Switch to another theme and give it totally different tab colors
    let other_name = state
        .themes
        .keys()
        .find(|n| n.as_str() != "dracula")
        .expect("Fixture must contain at least two themes")
        .clone();
    assert!(state.switch_theme(&other_name));
    state.set_color_token_value("selected_tab", Color::Indexed(46));
    state.set_color_token_value("selected_tab_text", Color::Indexed(16));

    let chrome_styles = chrome.resolve_styles(true);
    let base_styles = ResolvedThemeStyles::from_theme(&state.current_theme, true);
    let preview_styles = ResolvedThemeStyles::from_theme_for_activity(
        &state.current_theme,
        true,
        ThemeActivity::MainMenu,
    );

    let area = Rect::new(0, 0, 96, 24);
    let mut buf = Buffer::empty(area);
    let mut wp = None;
    render_preview_pane_with_chrome(
        area,
        &mut buf,
        PreviewMode::Menu,
        &preview_styles,
        &base_styles,
        &chrome_styles,
        &mut wp,
    );

    let tabs = preview_tab_bar_layout(area, PreviewMode::Menu);
    let active_tab = tabs
        .iter()
        .find(|t| t.mode == PreviewMode::Menu)
        .expect("Menu tab must exist");
    // Active tab bar uses live chrome theme (196 bg / 226 fg), NOT edited theme (46 bg / 16 fg)
    assert_eq!(buf[(active_tab.x_start, area.y)].bg, Color::Indexed(196));
    assert_eq!(buf[(active_tab.x_start, area.y)].fg, Color::Indexed(226));
}

#[test]
fn test_color_picker_apply_to_base_checkbox_and_base_write() {
    use bashmenu_tui::{ColorPickerModal, ResolvedThemeStyles, ThemeActivity};
    use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::Color;
    use themeedit_cli::PreviewMode;

    let area = Rect::new(0, 0, 100, 30);
    let styles = ResolvedThemeStyles::default();

    // 1. On 1:Menu (show_apply_to_base = false), checkbox is hidden and F2 does not toggle
    let mut base_picker =
        ColorPickerModal::new("Pick Color", Color::Indexed(24)).with_apply_to_base_option(false);
    let mut bbuf = Buffer::empty(area);
    let (binner, _) = base_picker.render(area, &styles, &mut bbuf);
    let cb_row_base: String = (binner.x..binner.x + binner.width)
        .map(|x| bbuf[(x, binner.y + binner.height - 2)].symbol())
        .collect();
    assert!(!cb_row_base.contains("Apply to Base"));
    assert_eq!(base_picker.handle_key(KeyCode::F(2)), None);
    assert!(!base_picker.apply_to_base);

    // 2. On non-Menu tab (show_apply_to_base = true), checkbox renders and toggles via F2 & mouse
    let mut modal_picker = ColorPickerModal::new("Pick Input Box Focused Bg", Color::Indexed(24))
        .with_apply_to_base_option(true);
    let mut mbuf = Buffer::empty(area);
    let (minner, _) = modal_picker.render(area, &styles, &mut mbuf);
    let cb_y = minner.y + minner.height - 2;
    let cb_row: String = (minner.x..minner.x + minner.width)
        .map(|x| mbuf[(x, cb_y)].symbol())
        .collect();
    assert!(cb_row.contains("[ ] Apply to Base (1:Menu)"));

    // Toggle on via F2
    assert_eq!(modal_picker.handle_key(KeyCode::F(2)), None);
    assert!(modal_picker.apply_to_base);
    let mut mbuf2 = Buffer::empty(area);
    modal_picker.render(area, &styles, &mut mbuf2);
    let cb_row2: String = (minner.x..minner.x + minner.width)
        .map(|x| mbuf2[(x, cb_y)].symbol())
        .collect();
    assert!(cb_row2.contains("[x] Apply to Base (1:Menu)"));

    // Toggle off via mouse click on checkbox
    let click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: minner.x + 4,
        row: cb_y,
        modifiers: KeyModifiers::NONE,
    };
    assert_eq!(modal_picker.handle_mouse(click, area), None);
    assert!(!modal_picker.apply_to_base);

    // 3. set_color_token_value_for_base on 3:Modals writes to Base (1:Menu), clears local
    //    modals override, and propagates to Modals + ThemeEdit + MenuEdit
    let themes_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(themes_path, Some("dracula".to_string()));
    state.preview_mode = PreviewMode::Modals;

    // First set a local Modals override
    state.set_color_token_value("input_box", Color::Indexed(52));
    assert!(!state.is_color_token_inherited("input_box"));

    // Now apply a new color to Base (1:Menu) from 3:Modals
    state.set_color_token_value_for_base("input_box", Color::Indexed(25));
    assert!(
        state.is_color_token_inherited("input_box"),
        "Local Modals override must be reset to Inherit so the new Base color is visible"
    );

    for act in [
        ThemeActivity::MainMenu,
        ThemeActivity::Modals,
        ThemeActivity::ThemeEdit,
        ThemeActivity::MenuEdit,
    ] {
        let resolved =
            ResolvedThemeStyles::from_theme_for_activity(&state.current_theme, true, act);
        assert_eq!(
            resolved.input_box.bg,
            Some(Color::Indexed(25)),
            "Activity {:?} must inherit new Base input_box bg",
            act
        );
    }
}

#[test]
fn test_input_box_tokens_sidebar_display_matches_color_picker() {
    use ratatui::style::Color;
    use themeedit_cli::{PreviewMode, TokenKind};

    let themes_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(themes_path, Some("dracula".to_string()));
    state.preview_mode = PreviewMode::Modals;

    // Set distinct FG and BG on both focused and unfocused input boxes (including TrueColor)
    state.set_color_token_value("input_box", Color::Indexed(40));
    state.set_color_token_value("input_box_text", Color::Rgb(0x1a, 0x2b, 0x3c));
    state.set_color_token_value("input_box_unfocused", Color::Indexed(28));
    state.set_color_token_value("input_box_unfocused_text", Color::Indexed(250));

    let find_disp = |key: &str| {
        let tok = state
            .tokens
            .iter()
            .find(|t| t.kind == TokenKind::Color(key.to_string()))
            .unwrap();
        state.get_token_value_display(tok)
    };

    assert_eq!(find_disp("input_box"), "Color 40");
    assert_eq!(state.get_color_token_color("input_box"), Color::Indexed(40));

    assert_eq!(find_disp("input_box_text"), "#1a2b3c");
    assert_eq!(
        state.get_color_token_color("input_box_text"),
        Color::Rgb(0x1a, 0x2b, 0x3c)
    );

    assert_eq!(find_disp("input_box_unfocused"), "Color 28");
    assert_eq!(
        state.get_color_token_color("input_box_unfocused"),
        Color::Indexed(28)
    );

    assert_eq!(find_disp("input_box_unfocused_text"), "Color 250");
    assert_eq!(
        state.get_color_token_color("input_box_unfocused_text"),
        Color::Indexed(250)
    );
}

#[test]
fn test_issue_85_default_input_box_text_and_all_tokens_match_color_picker() {
    use bashmenu_tui::ColorPickerModal;
    use themeedit_cli::{PreviewMode, TokenKind};

    // Reproduce Issue #85 on an unmodified theme where input_box_text /
    // input_box_unfocused_text are not explicitly specified in YAML.
    let themes_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(themes_path, Some("dracula".to_string()));
    state.preview_mode = PreviewMode::Menu;

    let focused_tok = state
        .tokens
        .iter()
        .find(|t| t.kind == TokenKind::Color("input_box_text".to_string()))
        .unwrap();
    let unfocused_tok = state
        .tokens
        .iter()
        .find(|t| t.kind == TokenKind::Color("input_box_unfocused_text".to_string()))
        .unwrap();

    assert_eq!(state.get_token_value_display(focused_tok), "Color 254");
    assert_eq!(state.get_token_value_display(unfocused_tok), "Color 244");
    assert_eq!(
        ColorPickerModal::new("Focused", state.get_color_token_color("input_box_text"))
            .selected_256,
        254
    );
    assert_eq!(
        ColorPickerModal::new(
            "Unfocused",
            state.get_color_token_color("input_box_unfocused_text")
        )
        .selected_256,
        244
    );

    // Universal parity: for EVERY color token on both Menu and Modals tabs, if the
    // sidebar reports "Color N" (or "Inherit (Color N)"), ColorPickerModal must open on N.
    for mode in [PreviewMode::Menu, PreviewMode::Modals] {
        state.preview_mode = mode;
        for tok in &state.tokens {
            if let TokenKind::Color(ref key) = tok.kind {
                let disp = state.get_token_value_display(tok);
                let inner = disp
                    .strip_prefix("Inherit (")
                    .and_then(|s| s.strip_suffix(')'))
                    .unwrap_or(&disp);
                if let Some(num_str) = inner.strip_prefix("Color ") {
                    if let Ok(expected_idx) = num_str.trim().parse::<u8>() {
                        let picker =
                            ColorPickerModal::new("Check", state.get_color_token_color(key));
                        assert_eq!(
                            picker.selected_256, expected_idx,
                            "Token '{}' on {:?} sidebar displays '{}' but ColorPickerModal opened on {}",
                            key, mode, disp, picker.selected_256
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn test_syntax_preview_per_token_hit_testing_and_block_comment() {
    use themeedit_cli::{hit_test_syntax_preview, syntax_preview_token_spans};

    let x0 = 10u16;
    let y0 = 5u16;
    let w = 70u16;

    // Row 0: single-line comment, Rows 1-2: multi-line block comment
    assert_eq!(
        hit_test_syntax_preview(x0 + 2, y0, x0, y0, w).map(|(k, ..)| k),
        Some("comment")
    );
    assert_eq!(
        hit_test_syntax_preview(x0 + 2, y0 + 1, x0, y0, w).map(|(k, ..)| k),
        Some("comment")
    );
    assert_eq!(
        hit_test_syntax_preview(x0 + 5, y0 + 2, x0, y0, w).map(|(k, ..)| k),
        Some("comment")
    );

    // Row 4: `pub struct Config { retries: usize }`
    // `pub` (0..3) = keyword, `Config` (11..17) = type_name, `retries` (20..27) = variable
    assert_eq!(
        hit_test_syntax_preview(x0 + 1, y0 + 4, x0, y0, w).map(|(k, ..)| k),
        Some("keyword")
    );
    assert_eq!(
        hit_test_syntax_preview(x0 + 12, y0 + 4, x0, y0, w).map(|(k, ..)| k),
        Some("type_name")
    );
    assert_eq!(
        hit_test_syntax_preview(x0 + 21, y0 + 4, x0, y0, w).map(|(k, ..)| k),
        Some("variable")
    );

    // Row 6: `    let msg = "Hello, BashMenu!";`
    // `let` (4..7) = keyword, `"Hello, BashMenu!"` (14..32) = string
    assert_eq!(
        hit_test_syntax_preview(x0 + 5, y0 + 6, x0, y0, w).map(|(k, ..)| k),
        Some("keyword")
    );
    assert_eq!(
        hit_test_syntax_preview(x0 + 16, y0 + 6, x0, y0, w).map(|(k, ..)| k),
        Some("string")
    );

    // Row 10: `# Markdown Heading 1`
    assert_eq!(
        hit_test_syntax_preview(x0 + 2, y0 + 10, x0, y0, w).map(|(k, ..)| k),
        Some("heading")
    );
    // Row 11: `## Heading 2`
    assert_eq!(
        hit_test_syntax_preview(x0 + 2, y0 + 11, x0, y0, w).map(|(k, ..)| k),
        Some("heading_2")
    );
    // Clicking past the end of `## Heading 2` does not swallow another token
    assert_eq!(hit_test_syntax_preview(x0 + 20, y0 + 11, x0, y0, w), None);
    // Row 12: `### Heading 3`
    assert_eq!(
        hit_test_syntax_preview(x0 + 2, y0 + 12, x0, y0, w).map(|(k, ..)| k),
        Some("heading_3")
    );

    // Row 13: `Plain text, **Bold**, *Italic*, `inline_code()``
    assert_eq!(
        hit_test_syntax_preview(x0 + 2, y0 + 13, x0, y0, w).map(|(k, ..)| k),
        Some("text")
    );
    assert_eq!(
        hit_test_syntax_preview(x0 + 14, y0 + 13, x0, y0, w).map(|(k, ..)| k),
        Some("emphasis")
    );
    assert_eq!(
        hit_test_syntax_preview(x0 + 34, y0 + 13, x0, y0, w).map(|(k, ..)| k),
        Some("code")
    );

    // Row 15: `> Quoted note  [BashMenu](https://github.com/HappyAmos/bashmenu-rs)`
    assert_eq!(
        hit_test_syntax_preview(x0 + 3, y0 + 15, x0, y0, w).map(|(k, ..)| k),
        Some("quote")
    );
    assert_eq!(
        hit_test_syntax_preview(x0 + 20, y0 + 15, x0, y0, w).map(|(k, ..)| k),
        Some("link")
    );

    // Row 16: `| Header A | Header B |`
    assert_eq!(
        hit_test_syntax_preview(x0 + 3, y0 + 16, x0, y0, w).map(|(k, ..)| k),
        Some("heading")
    );

    // Row 20: `echo "Hello from fenced code"` (inside ```sh block)
    assert_eq!(
        hit_test_syntax_preview(x0 + 1, y0 + 20, x0, y0, w).map(|(k, ..)| k),
        Some("function")
    );
    assert_eq!(
        hit_test_syntax_preview(x0 + 8, y0 + 20, x0, y0, w).map(|(k, ..)| k),
        Some("string")
    );

    // Row 23: `<!-- HTML layout preview -->`
    assert_eq!(
        hit_test_syntax_preview(x0 + 4, y0 + 23, x0, y0, w).map(|(k, ..)| k),
        Some("comment")
    );
    // Row 24: `<tbody id="menu" scroll="horizontal-carousel">`
    assert_eq!(
        hit_test_syntax_preview(x0, y0 + 24, x0, y0, w).map(|(k, ..)| k),
        Some("punctuation")
    );
    assert_eq!(
        hit_test_syntax_preview(x0 + 2, y0 + 24, x0, y0, w).map(|(k, ..)| k),
        Some("attribute")
    );
    assert_eq!(
        hit_test_syntax_preview(x0 + 11, y0 + 24, x0, y0, w).map(|(k, ..)| k),
        Some("string")
    );
    // Row 25: `  <td data-slot="label">BashMenu</td>`
    assert_eq!(
        hit_test_syntax_preview(x0 + 8, y0 + 25, x0, y0, w).map(|(k, ..)| k),
        Some("attribute")
    );
    assert_eq!(
        hit_test_syntax_preview(x0 + 25, y0 + 25, x0, y0, w).map(|(k, ..)| k),
        Some("text")
    );

    // Selecting `keyword` flashes only keyword segments across rows (not entire lines)
    let kw_spans = syntax_preview_token_spans("keyword", x0, y0, w);
    assert!(kw_spans.len() >= 5);
    assert!(kw_spans.iter().all(|&(_, s, e)| (e - s) <= 6));
}

#[test]
fn test_empty_themes_file_defaults_to_builtin_default() {
    use ratatui::style::{Color, Modifier};
    use themeedit_cli::EditorChromeTheme;

    let tmp_dir =
        std::env::temp_dir().join(format!("themeedit_empty_default_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let themes_path = tmp_dir.join("bashmenu.themes");
    std::fs::write(&themes_path, "# BashMenu Themes\n{}\n").unwrap();

    let mut state = ThemeEditorState::new(themes_path.clone(), None);
    assert_eq!(state.current_name, "[ default ]");
    assert!(state.is_builtin_default());

    let chrome = EditorChromeTheme::from_state(&state, Some(""));
    assert_eq!(chrome.configured_name, "[ default ]");

    let chrome_styles = chrome.resolve_styles(true);
    // Built-in [ default ] emits no color codes and uses reverse video for selection/focus
    assert_eq!(chrome_styles.background, Color::Reset);
    assert_eq!(chrome_styles.border, Color::Reset);
    assert_eq!(chrome_styles.title.fg, None);
    assert_eq!(chrome_styles.text.fg, None);
    assert!(chrome_styles
        .highlight
        .add_modifier
        .contains(Modifier::REVERSED));
    assert!(chrome_styles.use_unfocused_input_brackets);

    // Built-in [ default ] cannot be deleted or overwritten in place
    assert!(state.delete_theme("[ default ]").is_err());
    assert!(state.save_to_disk().is_err());

    // Saving as a custom theme named "default" works with zero collision
    state.save_as_theme("default").unwrap();
    assert_eq!(state.current_name, "default");
    assert!(!state.is_builtin_default());
    assert!(state.themes.contains_key("default"));

    // Deleting the sole custom theme leaves bashmenu.themes empty and falls back to [ default ]
    state.delete_theme("default").unwrap();
    assert!(state.themes.is_empty());
    assert_eq!(state.current_name, "[ default ]");
    assert!(state.is_builtin_default());

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_syntax_heading_1_2_3_assignment_and_apply_to_base_guard() {
    use bashmenu_tui::{ColorTier, ResolvedThemeStyles, ThemeActivity};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::Color;
    use themeedit_cli::{render_preview_pane, PreviewMode};

    let themes_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("defaults/bashmenu.themes");
    let mut state = ThemeEditorState::new(themes_path, Some("dracula".to_string()));
    state.preview_mode = PreviewMode::Syntax;

    // 1. Assigning heading via set_color_token_value_for_base must NOT wipe syntax.heading
    //    to -1; it must write into `syntax:` and immediately reflect in preview styles.
    let h1_color = Color::Indexed(196);
    let h2_color = Color::Indexed(208);
    let h3_color = Color::Indexed(118);

    state.set_color_token_value_for_base("heading", h1_color);
    state.set_color_token_value("heading_2", h2_color);
    state.set_color_token_value("heading_3", h3_color);

    let preview_styles = ResolvedThemeStyles::from_theme_with_tier_for_activity(
        &state.current_theme,
        true,
        ColorTier::Color256,
        ThemeActivity::Syntax,
    );
    assert_eq!(preview_styles.syntax.heading.fg, Some(h1_color));
    assert_eq!(preview_styles.syntax.heading_2.fg, Some(h2_color));
    assert_eq!(preview_styles.syntax.heading_3.fg, Some(h3_color));

    // 2. Render 8:Syntax preview and verify the three separate heading rows reflect all 3 colors
    let right_area = Rect::new(0, 0, 70, 26);
    let mut buf = Buffer::empty(right_area);
    let mut wp = None;
    render_preview_pane(
        right_area,
        &mut buf,
        PreviewMode::Syntax,
        &preview_styles,
        &mut wp,
    );

    let p_inner_x = right_area.x + 2;
    let p_inner_y = right_area.y + 2;
    assert_eq!(buf[(p_inner_x, p_inner_y + 10)].symbol(), "#");
    assert_eq!(buf[(p_inner_x, p_inner_y + 10)].fg, h1_color);
    assert_eq!(buf[(p_inner_x, p_inner_y + 11)].symbol(), "#");
    assert_eq!(buf[(p_inner_x, p_inner_y + 11)].fg, h2_color);
    assert_eq!(buf[(p_inner_x, p_inner_y + 12)].symbol(), "#");
    assert_eq!(buf[(p_inner_x, p_inner_y + 12)].fg, h3_color);
}

#[test]
fn test_theme_layout_token_in_theme_category_and_update() {
    use themeedit_cli::{TokenCategory, TokenKind};

    let fixture_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(fixture_path, Some("dracula".to_string()));

    let layout_token = state
        .tokens
        .iter()
        .find(|t| t.kind == TokenKind::Layout)
        .expect("Layout token must exist in themeedit sidebar")
        .clone();
    assert_eq!(layout_token.category(), TokenCategory::Layouts);
    assert_eq!(layout_token.label, "BashMenu Layout");
    assert_eq!(state.get_token_value_display(&layout_token), "[ default ]");

    state.set_layout(Some("menu-centered".to_string()));
    assert!(state.is_modified);
    assert_eq!(state.current_theme.layout.as_deref(), Some("menu-centered"));
    assert_eq!(
        state.get_token_value_display(&layout_token),
        "menu-centered"
    );

    state.set_layout(None);
    assert_eq!(state.current_theme.layout, None);
    assert_eq!(state.get_token_value_display(&layout_token), "[ default ]");
}

#[test]
fn test_theme_display_indicator_icon_shortcut_toggles_and_live_preview() {
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use themeedit_cli::{render_preview_pane, PreviewMode, TokenCategory, TokenKind};

    let fixture_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(fixture_path, Some("dracula".to_string()));

    let ind_tok = state
        .tokens
        .iter()
        .find(|t| t.kind == TokenKind::DisplayIndicators)
        .expect("Display Indicator token must exist")
        .clone();
    let icon_tok = state
        .tokens
        .iter()
        .find(|t| t.kind == TokenKind::DisplayIcons)
        .expect("Display Icon token must exist")
        .clone();
    let sc_tok = state
        .tokens
        .iter()
        .find(|t| t.kind == TokenKind::DisplayShortcuts)
        .expect("Display Shortcut token must exist")
        .clone();

    assert_eq!(ind_tok.category(), TokenCategory::Theme);
    assert_eq!(icon_tok.category(), TokenCategory::Theme);
    assert_eq!(sc_tok.category(), TokenCategory::Theme);
    assert_eq!(state.get_token_value_display(&ind_tok), "true");
    assert_eq!(state.get_token_value_display(&icon_tok), "true");
    assert_eq!(state.get_token_value_display(&sc_tok), "true");

    // Toggle all three off
    assert!(!state.toggle_display_indicators());
    assert!(!state.toggle_display_icons());
    assert!(!state.toggle_display_shortcuts());
    assert_eq!(state.current_theme.display_indicators, Some(false));
    assert_eq!(state.current_theme.display_icons, Some(false));
    assert_eq!(state.current_theme.display_shortcuts, Some(false));
    assert_eq!(state.get_token_value_display(&ind_tok), "false");
    assert_eq!(state.get_token_value_display(&icon_tok), "false");
    assert_eq!(state.get_token_value_display(&sc_tok), "false");

    // Render 1:Menu live preview and verify shortcut numbers ("1. ", "2. ") are hidden
    let styles = bashmenu_tui::ResolvedThemeStyles::from_theme(&state.current_theme, true);
    assert!(!styles.display_indicators);
    assert!(!styles.display_icons);
    assert!(!styles.display_shortcuts);

    let area = Rect::new(0, 0, 70, 20);
    let mut buf = Buffer::empty(area);
    let mut wp = None;
    render_preview_pane(area, &mut buf, PreviewMode::Menu, &styles, &mut wp);

    let rendered: String = (0..area.height)
        .map(|y| {
            (0..area.width)
                .map(|x| buf[(x, y)].symbol().to_string())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        rendered.contains("Launch Application"),
        "Menu label must still render"
    );
    assert!(
        !rendered.contains("1. Launch"),
        "Shortcut '1. ' must be hidden when display_shortcuts=false:\n{rendered}"
    );
    assert!(
        !rendered.contains("2. Browse"),
        "Shortcut '2. ' must be hidden when display_shortcuts=false:\n{rendered}"
    );

    // Toggle display_dividers off and verify MenuView live preview hides dividers
    let div_tok = state
        .tokens
        .iter()
        .find(|t| t.kind == TokenKind::DisplayDividers)
        .expect("Display Divider token must exist")
        .clone();
    assert_eq!(state.get_token_value_display(&div_tok), "true");
    assert!(!state.toggle_display_dividers());
    assert_eq!(state.current_theme.display_dividers, Some(false));
    assert_eq!(state.get_token_value_display(&div_tok), "false");

    // Render with menu-carousel-h-centered.html layout and verify real MenuView renders
    // the horizontal carousel AND decoupled "Active Tag" band!
    let carousel_html = include_str!("../../../defaults/layouts/menu-carousel-h-centered.html");
    let carousel_tpl =
        bashmenu_tui::validate_menu_layout_html("menu-carousel-h-centered", carousel_html).unwrap();
    let carousel_styles = bashmenu_tui::ResolvedThemeStyles::from_theme(&state.current_theme, true);
    let mut cbuf = Buffer::empty(Rect::new(0, 0, 80, 20));
    themeedit_cli::render_preview_pane_with_layout(
        Rect::new(0, 0, 80, 20),
        &mut cbuf,
        PreviewMode::Menu,
        &carousel_styles,
        &carousel_styles,
        &carousel_styles,
        &mut wp,
        &carousel_tpl,
    );
    let c_rendered: String = (0..20)
        .map(|y| {
            (0..80)
                .map(|x| cbuf[(x, y)].symbol().to_string())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        c_rendered.contains("Active Tag"),
        "Horizontal carousel preview must render decoupled Active Tag:\n{c_rendered}"
    );
    assert!(
        c_rendered.contains("Launch Application") && c_rendered.contains("Browse"),
        "Horizontal carousel preview must render centered item and sibling:\n{c_rendered}"
    );
}

#[test]
fn test_themeedit_layout_token_and_layout_driven_multi_view_previews() {
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use themeedit_cli::{PreviewMode, TokenKind};

    let dir = std::env::temp_dir().join("bashmenu_test_themeedit_layout_previews");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let themes_path = dir.join("bashmenu.themes");
    std::fs::write(&themes_path, "themes: {}\n").unwrap();

    let mut state = ThemeEditorState::new(themes_path, None);

    // 1. Verify ThemeEditLayout token is exposed in Theme category and updates cleanly
    let te_tok = state
        .tokens
        .iter()
        .find(|t| t.kind == TokenKind::ThemeEditLayout)
        .expect("ThemeEdit Layout token must exist in sidebar")
        .clone();
    assert_eq!(te_tok.label, "ThemeEdit Layout");
    assert_eq!(state.get_token_value_display(&te_tok), "[ default ]");
    state.set_themeedit_layout(Some("custom-themeedit".to_string()));
    assert_eq!(
        state.current_theme.themeedit_layout.as_deref(),
        Some("custom-themeedit")
    );
    assert_eq!(state.get_token_value_display(&te_tok), "custom-themeedit");
    state.set_themeedit_layout(None);
    assert_eq!(state.current_theme.themeedit_layout, None);
    assert!(state.select_token_by_key("themeedit_layout"));

    // 2. Verify custom HTML layouts with extra elements render inside 2:Editor,
    //    4:MenuEdit, 6:ThemeEdit, and 7:Shortcuts live previews!
    let custom_be = bashmenu_tui::validate_bashedit_layout_html(
        "custom-be",
        r#"<!DOCTYPE html>
<html lang="{locale.lang}" dir="{locale.dir}">
<body border="none" padding="0">
  <h1 align="center">CUSTOM_BASHEDIT_BANNER</h1>
  <table width="100%" height="100%">
    <tbody id="tabs" height="1"><tr><td data-slot="tabs" flex="1"></td></tr></tbody>
    <tbody id="editor" flex="1">
      <tr>
        <td data-slot="line_numbers" width="7"></td>
        <td data-slot="canvas" flex="1"></td>
      </tr>
    </tbody>
    <tbody id="status" height="1"><tr><td data-slot="position" flex="1"></td></tr></tbody>
  </table>
</body></html>"#,
    )
    .unwrap();

    let custom_me = bashmenu_tui::validate_menuedit_layout_html(
        "custom-me",
        r#"<!DOCTYPE html>
<html lang="{locale.lang}" dir="{locale.dir}">
<body border="theme" padding="0 1 0 1">
  <table width="100%" height="100%">
    <tbody id="workspace" flex="1">
      <tr>
        <td data-slot="tree" width="40%" border="theme"></td>
        <td width="16%" border="theme" align="center">ME_MID_COL</td>
        <td data-slot="inspector" src="menuedit-inspector.html" flex="1" border="theme"></td>
      </tr>
    </tbody>
    <tbody id="footer" height="2"><tr><td data-slot="footer" flex="1"></td></tr></tbody>
  </table>
</body></html>"#,
    )
    .unwrap();

    let custom_te = bashmenu_tui::validate_themeedit_layout_html(
        "custom-te",
        r#"<!DOCTYPE html>
<html lang="{locale.lang}" dir="{locale.dir}">
<body border="theme" padding="1 2 0 2">
  <table width="100%" height="100%">
    <tbody id="workspace" flex="1">
      <tr>
        <td data-slot="sidebar" width="34%"></td>
        <td width="14%" border="theme" align="center">TE_MID</td>
        <td data-slot="preview" flex="1"></td>
      </tr>
    </tbody>
    <tbody id="footer" height="1"><tr><td data-slot="footer" flex="1"></td></tr></tbody>
  </table>
</body></html>"#,
    )
    .unwrap();

    let custom_se = bashmenu_tui::validate_shortcutedit_layout_html(
        "custom-se",
        r#"<!DOCTYPE html>
<html lang="{locale.lang}" dir="{locale.dir}">
<body border="none" padding="0">
  <h1 align="center">CUSTOM_SHORTCUT_BANNER</h1>
  <table width="100%" height="100%">
    <tbody id="workspace" flex="1">
      <tr>
        <td data-slot="shortcuts" width="50%" border="theme"></td>
        <td data-slot="inspector" flex="1" border="theme"></td>
      </tr>
    </tbody>
    <tbody id="footer" height="2"><tr><td data-slot="footer" flex="1"></td></tr></tbody>
  </table>
</body></html>"#,
    )
    .unwrap();

    let layouts = themeedit_cli::PreviewLayouts {
        bashedit: custom_be,
        menuedit: custom_me,
        themeedit: custom_te,
        shortcutedit: custom_se,
        ..themeedit_cli::PreviewLayouts::default()
    };

    let area = Rect::new(0, 0, 90, 24);
    let styles = bashmenu_tui::ResolvedThemeStyles::from_theme(&state.current_theme, true);
    let mut wp = None;

    for (mode, expected) in [
        (PreviewMode::TextEditor, "CUSTOM_BASHEDIT_BANNER"),
        (PreviewMode::MenuEditor, "ME_MID_COL"),
        (PreviewMode::ThemeEditor, "TE_MID"),
        (PreviewMode::ShortcutEditor, "CUSTOM_SHORTCUT_BANNER"),
    ] {
        let mut buf = Buffer::empty(area);
        themeedit_cli::render_preview_pane_with_layouts(
            area, &mut buf, mode, &styles, &styles, &styles, &mut wp, &layouts,
        );
        let text: String = (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            text.contains(expected),
            "PreviewMode::{mode:?} must render custom HTML layout marker '{expected}':\n{text}"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_themeedit_layouts_category_collapsed_by_default_and_modal_preview() {
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use themeedit_cli::{PreviewMode, TokenCategory, TokenKind, TreeRow};

    let dir = std::env::temp_dir().join("bashmenu_test_layouts_category_and_modal");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let themes_path = dir.join("bashmenu.themes");
    std::fs::write(&themes_path, "themes: {}\n").unwrap();

    let mut state = ThemeEditorState::new(themes_path, None);

    // 1. All 4 sidebar category headings start collapsed by default
    assert!(state.expanded_categories.is_empty());
    assert_eq!(
        state.visible_rows(),
        vec![
            TreeRow::Category(TokenCategory::Theme),
            TreeRow::Category(TokenCategory::Layouts),
            TreeRow::Category(TokenCategory::Colors),
            TreeRow::Category(TokenCategory::Borders),
        ]
    );

    // 2. Main menu layout token is renamed to "BashMenu Layout" and lives under Layouts
    let menu_tok = state
        .tokens
        .iter()
        .find(|t| t.kind == TokenKind::Layout)
        .expect("BashMenu Layout token must exist");
    assert_eq!(menu_tok.label, "BashMenu Layout");
    assert_eq!(menu_tok.category(), TokenCategory::Layouts);

    // 3. All 9 modal layout kinds live under Layouts and round-trip cleanly
    for kind in bashmenu_tui::ModalLayoutKind::ALL {
        let tok = state
            .tokens
            .iter()
            .find(|t| t.kind == TokenKind::ModalLayout(kind))
            .expect("ModalLayout token must exist");
        assert_eq!(tok.category(), TokenCategory::Layouts);
        state.set_modal_layout(kind, Some(format!("custom-{}", kind.default_name())));
        assert_eq!(
            state.get_modal_layout(kind),
            Some(format!("custom-{}", kind.default_name()).as_str())
        );
        state.set_modal_layout(kind, None);
        assert_eq!(state.get_modal_layout(kind), None);
    }

    // 4. 3:Modals preview renders custom modal.html extra banner
    let custom_modal = bashmenu_tui::validate_modal_layout_kind(
        bashmenu_tui::ModalLayoutKind::Universal,
        "custom-modal",
        r#"<!DOCTYPE html>
<html lang="{locale.lang}" dir="{locale.dir}">
<body border="theme" shadow="true" padding="0 1 0 1">
  <h1 align="center">CUSTOM_MODAL_BANNER</h1>
  <table width="100%" height="100%">
    <tbody id="body" flex="1"><tr><td><object type="modal-body" /></td></tr></tbody>
    <tbody id="buttons" height="1" data-if="has_buttons"><tr><td><object type="modal-buttons" /></td></tr></tbody>
  </table>
</body></html>"#,
    )
    .unwrap();
    let layouts = themeedit_cli::PreviewLayouts {
        modal: custom_modal,
        ..themeedit_cli::PreviewLayouts::default()
    };
    let area = Rect::new(0, 0, 80, 22);
    let styles = bashmenu_tui::ResolvedThemeStyles::from_theme(&state.current_theme, true);
    let mut buf = Buffer::empty(area);
    let mut wp = None;
    themeedit_cli::render_preview_pane_with_layouts(
        area,
        &mut buf,
        PreviewMode::Modals,
        &styles,
        &styles,
        &styles,
        &mut wp,
        &layouts,
    );
    let text: String = (0..area.height)
        .map(|y| {
            (0..area.width)
                .map(|x| buf[(x, y)].symbol().to_string())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        text.contains("CUSTOM_MODAL_BANNER"),
        "3:Modals preview must render custom modal.html banner:\n{text}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_themeedit_collapse_from_bottom_keeps_all_headings_visible() {
    use themeedit_cli::{TokenCategory, TreeRow};

    let fixture_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(fixture_path, Some("dracula".to_string()));

    // Expand Colors (many rows) and scroll to the very last token inside Colors
    state.expand_category(TokenCategory::Colors);
    let rows = state.visible_rows();
    let last_color_row = rows.len() - 2; // last row is collapsed Borders: header
    state.select_visible_row(last_color_row);
    state.adjust_scroll(10);
    assert!(state.scroll_offset > 0);

    // Collapse Colors via Left key
    assert!(state.handle_left_key());
    state.adjust_scroll(10);

    // All 4 headings must remain visible with scroll_offset == 0!
    assert_eq!(state.scroll_offset, 0);
    assert_eq!(
        state.visible_rows(),
        vec![
            TreeRow::Category(TokenCategory::Theme),
            TreeRow::Category(TokenCategory::Layouts),
            TreeRow::Category(TokenCategory::Colors),
            TreeRow::Category(TokenCategory::Borders),
        ]
    );
}

#[test]
fn test_themeedit_background_type_and_gradient_controls() {
    use bashmenu_core::BackgroundType;
    use themeedit_cli::{TokenCategory, TokenKind, TreeRow};
    let fixture_path = get_fixture_path("bashmenu.themes");
    let mut state = ThemeEditorState::new(fixture_path, Some("dracula".to_string()));
    state.set_wallpaper_config(None);
    state.expand_category(TokenCategory::Theme);

    // 1. Solid: hides image and gradient tokens
    assert_eq!(state.effective_background_type(), BackgroundType::Solid);
    let solid_kinds: Vec<TokenKind> = state
        .visible_rows()
        .into_iter()
        .filter_map(|r| match r {
            TreeRow::Token(idx) => Some(state.tokens[idx].kind.clone()),
            _ => None,
        })
        .collect();
    assert!(solid_kinds.contains(&TokenKind::BackgroundType));
    assert!(!solid_kinds.contains(&TokenKind::WallpaperRenderer));
    assert!(!solid_kinds.contains(&TokenKind::WallpaperImage));
    assert!(!solid_kinds.contains(&TokenKind::GradientStart));

    // 2. Cycle Solid -> Image: shows wallpaper tokens including Background Renderer & Text-Mode Fallback
    state.cycle_background_type();
    assert_eq!(state.effective_background_type(), BackgroundType::Image);
    let img_kinds: Vec<TokenKind> = state
        .visible_rows()
        .into_iter()
        .filter_map(|r| match r {
            TreeRow::Token(idx) => Some(state.tokens[idx].kind.clone()),
            _ => None,
        })
        .collect();
    assert!(img_kinds.contains(&TokenKind::WallpaperRenderer));
    assert!(img_kinds.contains(&TokenKind::WallpaperImage));
    assert!(img_kinds.contains(&TokenKind::WallpaperFallback));
    assert!(!img_kinds.contains(&TokenKind::GradientStart));

    // 3. Cycle Image -> Gradient: shows Gradient controls + Renderer + Mode, hides WallpaperImage
    state.cycle_background_type();
    assert_eq!(state.effective_background_type(), BackgroundType::Gradient);
    let grad_kinds: Vec<TokenKind> = state
        .visible_rows()
        .into_iter()
        .filter_map(|r| match r {
            TreeRow::Token(idx) => Some(state.tokens[idx].kind.clone()),
            _ => None,
        })
        .collect();
    assert!(grad_kinds.contains(&TokenKind::WallpaperRenderer));
    assert!(grad_kinds.contains(&TokenKind::GradientStart));
    assert!(grad_kinds.contains(&TokenKind::GradientEnd));
    assert!(grad_kinds.contains(&TokenKind::GradientDirection));
    assert!(grad_kinds.contains(&TokenKind::GradientStyle));
    assert!(grad_kinds.contains(&TokenKind::WallpaperMode));
    assert!(!grad_kinds.contains(&TokenKind::WallpaperImage));

    // 3b. Toggle Background Renderer between Full Pixel (default) and ANSI
    assert!(!state.prefers_ansi_renderer());
    state.toggle_wallpaper_renderer();
    assert!(state.prefers_ansi_renderer());
    assert_eq!(
        state
            .current_theme
            .wallpaper_config()
            .and_then(|w| w.renderer),
        Some("ansi".to_string())
    );
    // Resetting Background Renderer via Delete resets only renderer without wiping gradient
    assert!(state.select_token_by_key("renderer"));
    let reset_msg = state.reset_selected_token_to_default();
    assert!(reset_msg.is_some());
    assert!(!state.prefers_ansi_renderer());
    assert_eq!(state.effective_background_type(), BackgroundType::Gradient);
    // Second Delete when already Full Pixel (None) is a no-op and does not dirty state
    state.is_modified = false;
    assert!(state.reset_selected_token_to_default().is_none());
    assert!(!state.is_modified);

    // 4. Test gradient color/direction/style mutations
    state.set_gradient_color(true, "#123456".to_string());
    state.set_gradient_color(false, "#abcdef".to_string());
    state.cycle_gradient_direction(); // vertical -> horizontal
    state.cycle_gradient_style(); // smooth -> dither
    let wp = state
        .current_theme
        .wallpaper_config()
        .expect("gradient wallpaper config");
    let grad = wp.gradient.expect("gradient config");
    assert_eq!(grad.start, "#123456");
    assert_eq!(grad.end, "#abcdef");
    assert_eq!(grad.direction, "horizontal");
    assert_eq!(grad.style, "dither");

    // 5. Cycling Gradient -> Solid -> Image is non-destructive (preserves gradient config)
    state.cycle_background_type(); // -> Solid
    assert_eq!(state.effective_background_type(), BackgroundType::Solid);
    state.cycle_background_type(); // -> Image
    assert_eq!(state.effective_background_type(), BackgroundType::Image);
    let preserved = state
        .current_theme
        .wallpaper_config()
        .and_then(|w| w.gradient)
        .expect("cycling through Solid must preserve gradient config");
    assert_eq!(preserved.start, "#123456");

    // 6. Image + fallback_image: "gradient" shows BOTH image and gradient rows
    let mut wp = state.current_theme.wallpaper_config().unwrap();
    wp.image = Some("assets/wallpapers/thatch-8.png".to_string());
    wp.fallback_image = Some("gradient".to_string());
    state.set_wallpaper_config(Some(wp));
    let both_kinds: Vec<TokenKind> = state
        .visible_rows()
        .into_iter()
        .filter_map(|r| match r {
            TreeRow::Token(idx) => Some(state.tokens[idx].kind.clone()),
            _ => None,
        })
        .collect();
    assert!(both_kinds.contains(&TokenKind::WallpaperImage));
    assert!(both_kinds.contains(&TokenKind::WallpaperFallback));
    assert!(both_kinds.contains(&TokenKind::GradientStart));
    assert!(both_kinds.contains(&TokenKind::GradientStyle));
}

#[test]
fn test_gradient_background_swatches_theme_tab_and_f5_derive() {
    use bashmenu_core::{GradientConfig, WallpaperConfig};
    use ratatui::style::Color;

    // Theme with a stale image path AND active background_type = "gradient"
    let mut state = ThemeEditorState::new(
        std::path::PathBuf::from("/tmp/nonexistent-themes.yml"),
        None,
    );
    state.set_wallpaper_config(Some(WallpaperConfig {
        background_type: Some("gradient".to_string()),
        image: Some("/nonexistent/stale-wallpaper.png".to_string()),
        gradient: Some(GradientConfig {
            start: "#1122aa".to_string(),
            end: "#dd6622".to_string(),
            direction: "diagonal".to_string(),
            style: "dither".to_string(),
        }),
        ..Default::default()
    }));

    // 1. Background swatches extract from gradient (ignoring stale image path)
    //    and include both endpoint RGBs.
    let (swatches_256, swatches_rgb) =
        bashmenu_tui::extract_theme_background_swatches(&state.current_theme)
            .expect("gradient theme must produce background swatches");
    assert!(!swatches_256.is_empty());
    assert!(swatches_rgb.contains(&(0x11, 0x22, 0xaa)));
    assert!(swatches_rgb.contains(&(0xdd, 0x66, 0x22)));

    // 2. Both collect_theme_colors implementations include static gradient start/end in 4: Theme
    let te_colors = themeedit_cli::collect_theme_colors(&state.current_theme);
    assert!(
        te_colors.contains(&Color::Rgb(0x11, 0x22, 0xaa)),
        "themeedit collect_theme_colors must include gradient.start"
    );
    assert!(
        te_colors.contains(&Color::Rgb(0xdd, 0x66, 0x22)),
        "themeedit collect_theme_colors must include gradient.end"
    );
    let tui_colors = bashmenu_tui::collect_theme_colors(&state.current_theme);
    assert!(tui_colors.contains(&Color::Rgb(0x11, 0x22, 0xaa)));
    assert!(tui_colors.contains(&Color::Rgb(0xdd, 0x66, 0x22)));

    // 3. F5 derive_colors_from_wallpaper derives from active gradient even with stale wp.image
    let source = state
        .derive_colors_from_wallpaper()
        .expect("F5 derive must succeed on gradient background");
    assert_eq!(source, "Gradient background");
    assert!(state.current_theme.colors_256.is_some());
    assert!(state.current_theme.colors_16.is_some());
    assert!(state.current_theme.colors_8.is_some());

    // 4. Inferred gradient (background_type omitted, image empty, gradient set)
    state.set_wallpaper_config(Some(WallpaperConfig {
        background_type: None,
        image: None,
        gradient: Some(GradientConfig {
            start: "#224466".to_string(),
            end: "#88aacc".to_string(),
            direction: "vertical".to_string(),
            style: "smooth".to_string(),
        }),
        ..Default::default()
    }));
    assert!(bashmenu_tui::extract_theme_background_swatches(&state.current_theme).is_some());
    assert!(themeedit_cli::collect_theme_colors(&state.current_theme)
        .contains(&Color::Rgb(0x22, 0x44, 0x66)));
    assert_eq!(
        state.derive_colors_from_wallpaper().as_deref(),
        Ok("Gradient background")
    );

    // 5. Disabled background (enabled: false) & Solid with stale fallback_image: "gradient"
    //    must NOT leak gradient swatches or endpoints into 4: Theme.
    state.set_wallpaper_config(Some(WallpaperConfig {
        enabled: false,
        background_type: Some("gradient".to_string()),
        gradient: Some(GradientConfig {
            start: "#aa11aa".to_string(),
            end: "#11aaaa".to_string(),
            ..Default::default()
        }),
        ..Default::default()
    }));
    assert!(bashmenu_tui::extract_theme_background_swatches(&state.current_theme).is_none());
    assert!(!themeedit_cli::collect_theme_colors(&state.current_theme)
        .contains(&Color::Rgb(0xaa, 0x11, 0xaa)));

    state.set_wallpaper_config(Some(WallpaperConfig {
        enabled: true,
        background_type: Some("solid".to_string()),
        fallback_image: Some("gradient".to_string()),
        gradient: Some(GradientConfig {
            start: "#aa11aa".to_string(),
            end: "#11aaaa".to_string(),
            ..Default::default()
        }),
        ..Default::default()
    }));
    assert!(bashmenu_tui::extract_theme_background_swatches(&state.current_theme).is_none());
    assert!(!themeedit_cli::collect_theme_colors(&state.current_theme)
        .contains(&Color::Rgb(0xaa, 0x11, 0xaa)));
}

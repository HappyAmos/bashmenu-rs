use bashmenu_core::WallpaperConfig;
use bashmenu_tui::{
    BackgroundConfigAction, BackgroundConfigModal, BackgroundFocus, ResolvedThemeStyles,
    MODE_OPTIONS, SCALING_OPTIONS,
};
use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

#[test]
fn test_background_config_modal_initial_state_and_defaults() {
    let modal = BackgroundConfigModal::new(None);
    assert_eq!(modal.title, "Configure Background Wallpaper");
    assert_eq!(modal.focus, BackgroundFocus::Image);
    assert_eq!(modal.image_input.as_string(), "");
    assert_eq!(modal.opacity_input.as_string(), "0.35");
    assert_eq!(modal.scaling_idx, 0); // "cover"
    assert_eq!(modal.mode_idx, 0); // "halfblock"
    assert_eq!(modal.clustering_input.as_string(), "0");
    assert_eq!(modal.quantization_input.as_string(), "1");

    let cfg = modal.build_config();
    assert!(!cfg.enabled);
    assert_eq!(cfg.image, None);
    assert_eq!(cfg.scaling, "cover");
    assert_eq!(cfg.mode, Some("halfblock".to_string()));
}

#[test]
fn test_background_config_modal_from_existing_config() {
    let existing = WallpaperConfig {
        enabled: true,
        image: Some("assets/wallpapers/twilight.png".to_string()),
        opacity: 0.65,
        scaling: "stretch".to_string(),
        clustering: 24,
        quantization: 16,
        mode: Some("quarterblock".to_string()),
        ..Default::default()
    };

    let modal = BackgroundConfigModal::new(Some(&existing));
    assert_eq!(
        modal.image_input.as_string(),
        "assets/wallpapers/twilight.png"
    );
    assert_eq!(modal.opacity_input.as_string(), "0.65");
    assert_eq!(SCALING_OPTIONS[modal.scaling_idx].0, "stretch");
    assert_eq!(MODE_OPTIONS[modal.mode_idx].0, "quarterblock");
    assert_eq!(modal.clustering_input.as_string(), "24");
    assert_eq!(modal.quantization_input.as_string(), "16");

    let rebuilt = modal.build_config();
    assert!(rebuilt.enabled);
    assert_eq!(
        rebuilt.image.as_deref(),
        Some("assets/wallpapers/twilight.png")
    );
    assert!((rebuilt.opacity - 0.65).abs() < 0.01);
    assert_eq!(rebuilt.scaling, "stretch");
    assert_eq!(rebuilt.mode.as_deref(), Some("quarterblock"));
    assert_eq!(rebuilt.clustering, 24);
    assert_eq!(rebuilt.quantization, 16);
}

#[test]
fn test_background_config_modal_keyboard_navigation_and_cycling() {
    let mut modal = BackgroundConfigModal::new(None);
    assert_eq!(modal.focus, BackgroundFocus::Image);

    // Tab moves focus through all controls
    assert_eq!(modal.handle_key(KeyCode::Tab), BackgroundConfigAction::None);
    assert_eq!(modal.focus, BackgroundFocus::Browse);

    assert_eq!(modal.handle_key(KeyCode::Tab), BackgroundConfigAction::None);
    assert_eq!(modal.focus, BackgroundFocus::Opacity);

    assert_eq!(modal.handle_key(KeyCode::Tab), BackgroundConfigAction::None);
    assert_eq!(modal.focus, BackgroundFocus::Scaling);

    // Right / Left cycles scaling mode
    assert_eq!(modal.scaling_idx, 0); // cover
    modal.handle_key(KeyCode::Right);
    assert_eq!(modal.scaling_idx, 1); // stretch
    modal.handle_key(KeyCode::Right);
    assert_eq!(modal.scaling_idx, 2); // fit
    modal.handle_key(KeyCode::Left);
    assert_eq!(modal.scaling_idx, 1); // stretch

    // Move to Mode selector
    assert_eq!(modal.handle_key(KeyCode::Tab), BackgroundConfigAction::None);
    assert_eq!(modal.focus, BackgroundFocus::Mode);
    assert_eq!(modal.mode_idx, 0); // halfblock
    modal.handle_key(KeyCode::Right);
    assert_eq!(modal.mode_idx, 1); // quarterblock
    modal.handle_key(KeyCode::Left);
    assert_eq!(modal.mode_idx, 0); // halfblock

    // Move to Clustering
    assert_eq!(modal.handle_key(KeyCode::Tab), BackgroundConfigAction::None);
    assert_eq!(modal.focus, BackgroundFocus::Clustering);

    // Move to Quantization
    assert_eq!(modal.handle_key(KeyCode::Tab), BackgroundConfigAction::None);
    assert_eq!(modal.focus, BackgroundFocus::Quantization);

    // Move to FallbackMode selector
    assert_eq!(modal.handle_key(KeyCode::Tab), BackgroundConfigAction::None);
    assert_eq!(modal.focus, BackgroundFocus::FallbackMode);
    assert_eq!(modal.fallback_mode_idx, 0);
    modal.handle_key(KeyCode::Right);
    assert_eq!(modal.fallback_mode_idx, 1);
    modal.handle_key(KeyCode::Left);
    assert_eq!(modal.fallback_mode_idx, 0);

    // Move to FallbackImage input
    assert_eq!(modal.handle_key(KeyCode::Tab), BackgroundConfigAction::None);
    assert_eq!(modal.focus, BackgroundFocus::FallbackImage);

    // Move to BrowseFallback button
    assert_eq!(modal.handle_key(KeyCode::Tab), BackgroundConfigAction::None);
    assert_eq!(modal.focus, BackgroundFocus::BrowseFallback);

    // Move to Apply button
    assert_eq!(modal.handle_key(KeyCode::Tab), BackgroundConfigAction::None);
    assert_eq!(modal.focus, BackgroundFocus::Apply);

    // Move to Remove button
    assert_eq!(modal.handle_key(KeyCode::Tab), BackgroundConfigAction::None);
    assert_eq!(modal.focus, BackgroundFocus::Remove);

    // Move to Cancel button
    assert_eq!(modal.handle_key(KeyCode::Tab), BackgroundConfigAction::None);
    assert_eq!(modal.focus, BackgroundFocus::Cancel);

    // Tab wraps around to Image
    assert_eq!(modal.handle_key(KeyCode::Tab), BackgroundConfigAction::None);
    assert_eq!(modal.focus, BackgroundFocus::Image);

    // BackTab moves in reverse
    assert_eq!(
        modal.handle_key_with_modifiers(KeyCode::BackTab, KeyModifiers::NONE),
        BackgroundConfigAction::None
    );
    assert_eq!(modal.focus, BackgroundFocus::Cancel);
}

#[test]
fn test_background_config_modal_actions() {
    let mut modal = BackgroundConfigModal::new(None);
    modal.set_image_path("assets/wallpapers/twilight.png");

    // Esc produces Cancel
    assert_eq!(
        modal.handle_key(KeyCode::Esc),
        BackgroundConfigAction::Cancel
    );

    // Browse action when focused on Browse button
    modal.focus = BackgroundFocus::Browse;
    assert_eq!(
        modal.handle_key(KeyCode::Enter),
        BackgroundConfigAction::Browse
    );

    // Remove action when focused on Remove button
    modal.focus = BackgroundFocus::Remove;
    assert_eq!(
        modal.handle_key(KeyCode::Enter),
        BackgroundConfigAction::Remove
    );

    // Apply action when focused on Apply button
    modal.focus = BackgroundFocus::Apply;
    match modal.handle_key(KeyCode::Enter) {
        BackgroundConfigAction::Apply(cfg) => {
            assert_eq!(cfg.image.as_deref(), Some("assets/wallpapers/twilight.png"));
            assert!(cfg.enabled);
        }
        other => panic!("Expected Apply action, got {:?}", other),
    }

    // Ctrl+S triggers Apply from anywhere
    modal.focus = BackgroundFocus::Image;
    match modal.handle_key_with_modifiers(KeyCode::Char('s'), KeyModifiers::CONTROL) {
        BackgroundConfigAction::Apply(cfg) => {
            assert_eq!(cfg.image.as_deref(), Some("assets/wallpapers/twilight.png"));
        }
        other => panic!("Expected Apply action on Ctrl+S, got {:?}", other),
    }
}

#[test]
fn test_background_config_modal_render() {
    let modal = BackgroundConfigModal::new(None);
    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);
    let styles = ResolvedThemeStyles::default();

    modal.render(area, &styles, &mut buf);

    // Check title was rendered
    let title = "Configure Background Wallpaper";
    let mut found_title = false;
    for y in 0..24 {
        let mut row_str = String::new();
        for x in 0..80 {
            row_str.push_str(buf[(x, y)].symbol());
        }
        if row_str.contains(title) {
            found_title = true;
            break;
        }
    }
    assert!(found_title, "Modal title must be rendered in buffer");
}

#[test]
fn test_background_config_modal_mouse_interaction() {
    let mut modal = BackgroundConfigModal::new(None);
    let area = Rect::new(0, 0, 80, 24);
    let styles = ResolvedThemeStyles::default();
    let mut buf = Buffer::empty(area);
    modal.render(area, &styles, &mut buf);

    // Locate the rendered `[x]` close button on the top modal border
    let mut close_pos = None;
    for y in 0..area.height {
        let row_str: String = (0..area.width).map(|x| buf[(x, y)].symbol()).collect();
        if let Some(byte_idx) = row_str.find("[x]").or_else(|| row_str.find("[X]")) {
            let col = row_str[..byte_idx].chars().count() as u16 + 1;
            close_pos = Some((col, y));
            break;
        }
    }
    let (close_col, close_row) = close_pos.expect("Rendered modal must include [x] close button");

    let close_mouse = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: close_col,
        row: close_row,
        modifiers: KeyModifiers::NONE,
    };
    let act = modal.handle_mouse(close_mouse, area);
    assert_eq!(
        act,
        BackgroundConfigAction::Cancel,
        "Clicking [x] close button must return Cancel"
    );
}

#[test]
fn test_background_config_modal_focused_input_cursor() {
    use ratatui::style::Modifier;
    let modal = BackgroundConfigModal::new(None);
    let area = Rect::new(0, 0, 80, 24);
    let styles = ResolvedThemeStyles::default();
    let mut buf = Buffer::empty(area);
    modal.render(area, &styles, &mut buf);

    // Scan the buffer for a cell with Modifier::REVERSED representing the cursor
    let mut reversed_cursor_found = false;
    for y in 0..24 {
        for x in 0..80 {
            if buf[(x, y)].modifier.contains(Modifier::REVERSED) {
                reversed_cursor_found = true;
                break;
            }
        }
        if reversed_cursor_found {
            break;
        }
    }
    assert!(
        reversed_cursor_found,
        "Focused input field must display a cell with inverted cursor"
    );
}

#[test]
fn test_background_config_modal_fallback_controls_and_preservation() {
    use bashmenu_core::GradientConfig;
    use bashmenu_tui::FALLBACK_MODE_OPTIONS;

    let existing = WallpaperConfig {
        enabled: true,
        background_type: Some("image".to_string()),
        image: Some("assets/wallpapers/thatch-8.png".to_string()),
        fallback_image: Some("gradient".to_string()),
        gradient: Some(GradientConfig {
            start: "#102030".to_string(),
            end: "#405060".to_string(),
            direction: "diagonal".to_string(),
            style: "halftone".to_string(),
        }),
        ..Default::default()
    };

    let mut modal = BackgroundConfigModal::new(Some(&existing));
    assert_eq!(FALLBACK_MODE_OPTIONS[modal.fallback_mode_idx].0, "gradient");

    // Clicking BrowseFallback switches mode to Custom Image and returns BrowseFallback
    modal.focus = BackgroundFocus::BrowseFallback;
    assert_eq!(
        modal.handle_key(KeyCode::Enter),
        BackgroundConfigAction::BrowseFallback
    );
    assert_eq!(FALLBACK_MODE_OPTIONS[modal.fallback_mode_idx].0, "custom");

    // Setting fallback image path populates input & builds config while preserving gradient
    modal.set_fallback_image_path("assets/wallpapers/soft.png");
    let built = modal.build_config();
    assert_eq!(
        built.fallback_image.as_deref(),
        Some("assets/wallpapers/soft.png")
    );
    assert_eq!(
        built.gradient.as_ref().map(|g| g.style.as_str()),
        Some("halftone"),
        "existing gradient settings must be preserved across modal apply"
    );

    // Cycle fallback mode to "none" and verify build_config emits Some("none")
    modal.focus = BackgroundFocus::FallbackMode;
    modal.fallback_mode_idx = 0; // "same"
    modal.handle_key(KeyCode::Right); // "none"
    assert_eq!(modal.build_config().fallback_image.as_deref(), Some("none"));

    // Providing a primary image on a Gradient theme switches background_type to "image"
    let grad_only = WallpaperConfig {
        enabled: true,
        background_type: Some("gradient".to_string()),
        gradient: Some(GradientConfig::default()),
        ..Default::default()
    };
    let mut grad_modal = BackgroundConfigModal::new(Some(&grad_only));
    grad_modal.set_image_path("assets/wallpapers/thatch-8.png");
    let switched = grad_modal.build_config();
    assert_eq!(switched.background_type.as_deref(), Some("image"));
}

#[test]
fn test_background_config_modal_narrow_short_render_and_arrows() {
    let styles = ResolvedThemeStyles::default();
    let modal = BackgroundConfigModal::new(None);

    // 1. Standard 80x24: all three cycler controls must render both ◀ and ▶ arrows
    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);
    modal.render(area, &styles, &mut buf);
    let mut right_arrows = 0usize;
    for y in 0..area.height {
        for x in 0..area.width {
            if buf[(x, y)].symbol() == "▶" {
                right_arrows += 1;
            }
        }
    }
    assert_eq!(
        right_arrows, 3,
        "Scaling, Mode, and Text-Mode Fallback cyclers must all show trailing ▶"
    );

    // 2. Narrow + short terminals must never panic on UTF-8 boundaries or buffer bounds
    for (w, h) in [(46, 12), (44, 10), (30, 8), (16, 6)] {
        let small = Rect::new(0, 0, w, h);
        let mut small_buf = Buffer::empty(small);
        modal.render(small, &styles, &mut small_buf);
    }
}

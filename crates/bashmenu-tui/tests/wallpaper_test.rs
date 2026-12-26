use bashmenu_core::{load_themes, MenuItem, MenuItemType, MenuSchema, WallpaperConfig};
use bashmenu_tui::{
    color_to_rgb, composite_buffer, resolve_wallpaper_path, MenuView, ResolvedThemeStyles,
    WallpaperCell, WallpaperCompositor, WallpaperGrid,
};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;
use std::path::PathBuf;

static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct RepoModeGuard {
    _lock: std::sync::MutexGuard<'static, ()>,
    prev: bashmenu_core::RuntimePathMode,
}

impl RepoModeGuard {
    fn enter() -> (Self, PathBuf) {
        let lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let prev = bashmenu_core::get_runtime_path_mode();
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../");
        bashmenu_core::set_runtime_path_mode(bashmenu_core::RuntimePathMode::Repo {
            dev_dir: repo_root.clone(),
        });
        (Self { _lock: lock, prev }, repo_root)
    }
}

impl Drop for RepoModeGuard {
    fn drop(&mut self) {
        bashmenu_core::set_runtime_path_mode(self.prev.clone());
    }
}

#[test]
fn test_color_to_rgb() {
    assert_eq!(color_to_rgb(Color::Rgb(10, 20, 30)), (10, 20, 30));
    assert_eq!(color_to_rgb(Color::Black), (0, 0, 0));
    // Index 235 is 24-step grayscale: 8 + (235 - 232) * 10 = 38
    assert_eq!(color_to_rgb(Color::Indexed(235)), (38, 38, 38));
}

#[test]
fn test_resolve_wallpaper_path() {
    let (_guard, _repo_root) = RepoModeGuard::enter();
    let resolved = resolve_wallpaper_path("assets/wallpapers/alaska-mountain.png");
    assert!(resolved.is_some(), "alaska-mountain.png should be resolved");
    let p = resolved.unwrap();
    assert!(p.is_file(), "Resolved path must be an actual file: {:?}", p);

    let nonexistent = resolve_wallpaper_path("assets/wallpapers/nonexistent_image_123.png");
    assert!(
        nonexistent.is_none(),
        "Non-existent path should resolve to None"
    );
}

#[test]
fn test_wallpaper_compositor_get_grid_and_caching() {
    let (_guard, _repo_root) = RepoModeGuard::enter();
    let config = WallpaperConfig {
        enabled: true,
        image: Some("assets/wallpapers/alaska-mountain.png".to_string()),
        opacity: 0.85,
        scaling: "stretch".to_string(),
        clustering: 0,
        quantization: 1,
        mode: Some("halfblock".to_string()),
        ..Default::default()
    };

    let mut compositor = WallpaperCompositor::new(config);
    let theme_bg = Color::Indexed(235);

    let cell0 = {
        let grid = compositor.get_grid(40, 20, theme_bg);
        assert!(grid.is_some(), "Grid should be computed successfully");
        let grid_ref = grid.unwrap();
        assert_eq!(grid_ref.width, 40);
        assert_eq!(grid_ref.height, 20);
        assert_eq!(grid_ref.cells.len(), 40 * 20);
        grid_ref.cells[0]
    };

    // Verify subsequent call uses cache and produces identical cell
    let grid2 = compositor.get_grid(40, 20, theme_bg);
    assert!(grid2.is_some());
    assert_eq!(grid2.unwrap().cells[0], cell0);
}

#[test]
fn test_composite_buffer_padding_and_glyphs() {
    let area = Rect::new(0, 0, 10, 3);
    let mut buf = Buffer::empty(area);

    let theme_bg = Color::Rgb(20, 20, 20);
    let highlight_bg = Color::Rgb(250, 250, 250);

    // Row 0: all padding spaces
    for x in 0..10 {
        buf[(x, 0)].set_symbol(" ");
        buf[(x, 0)].set_bg(theme_bg);
    }

    // Row 1: "  Abc   " with padding on sides and text in center
    buf[(0, 1)].set_symbol(" ");
    buf[(1, 1)].set_symbol(" ");
    buf[(2, 1)].set_symbol("A").set_fg(Color::Yellow);
    buf[(3, 1)].set_symbol("b").set_fg(Color::Yellow);
    buf[(4, 1)].set_symbol("c").set_fg(Color::Yellow);
    buf[(5, 1)].set_symbol(" ");
    buf[(6, 1)].set_symbol(" ");
    buf[(7, 1)].set_symbol(" ");
    buf[(8, 1)].set_symbol(" ");
    buf[(9, 1)].set_symbol(" ");

    // Row 2: Selected row with explicit highlight background
    for x in 0..10 {
        buf[(x, 2)]
            .set_symbol("X")
            .set_bg(highlight_bg)
            .set_fg(Color::Black);
    }

    let default_cell = WallpaperCell {
        symbol: "▀",
        upper: Color::Rgb(100, 150, 200),
        lower: Color::Rgb(50, 75, 100),
        avg_bg: Color::Rgb(75, 112, 150),
    };

    let grid = WallpaperGrid {
        width: 10,
        height: 3,
        cells: vec![default_cell; 10 * 3],
    };

    composite_buffer(area, &mut buf, &grid, theme_bg);

    // Row 0: Padding spaces should have become '▀' with upper/lower colors
    for x in 0..10 {
        assert_eq!(buf[(x, 0)].symbol(), "▀");
        assert_eq!(buf[(x, 0)].fg, default_cell.upper);
        assert_eq!(buf[(x, 0)].bg, default_cell.lower);
    }

    // Row 1: Leading padding (x=0,1) became '▀'
    assert_eq!(buf[(0, 1)].symbol(), "▀");
    assert_eq!(buf[(1, 1)].symbol(), "▀");

    // Row 1: Text glyphs kept symbol and fg, while bg became avg_bg
    assert_eq!(buf[(2, 1)].symbol(), "A");
    assert_eq!(buf[(2, 1)].fg, Color::Yellow);
    assert_eq!(buf[(2, 1)].bg, default_cell.avg_bg);

    // Row 1: Trailing padding (x=5..9) became '▀'
    for x in 5..10 {
        assert_eq!(buf[(x, 1)].symbol(), "▀");
    }

    // Row 2: Selected row kept explicit highlight bg and symbol
    for x in 0..10 {
        assert_eq!(buf[(x, 2)].symbol(), "X");
        assert_eq!(buf[(x, 2)].bg, highlight_bg);
        assert_eq!(buf[(x, 2)].fg, Color::Black);
    }
}

#[test]
fn test_menu_view_renders_with_wallpaper() {
    let (_guard, repo_root) = RepoModeGuard::enter();

    let themes_path = repo_root.join("defaults/bashmenu.themes");
    let themes = load_themes(&themes_path).expect("load themes");
    let theme = themes
        .get("alaska-mountain")
        .expect("alaska-mountain theme");

    let wp_config = theme.wallpaper_config();
    assert!(
        wp_config.is_some(),
        "alaska-mountain must have wallpaper_config"
    );

    let styles = ResolvedThemeStyles::from_theme(theme, true);
    let menu = MenuSchema {
        version: "0.0.1".to_string(),
        title: "Test Wallpaper Menu".to_string(),
        icon: None,
        items: vec![
            MenuItem {
                label: "Applications".to_string(),
                r#type: MenuItemType::Submenu,
                icon: Some("🚀".to_string()),
                ..Default::default()
            },
            MenuItem {
                label: "Exit".to_string(),
                r#type: MenuItemType::Command,
                icon: Some("❌".to_string()),
                ..Default::default()
            },
        ],
        extra: Default::default(),
    };

    let mut menu_view = MenuView::new(menu, styles.clone(), true, "Status | Gutter".to_string())
        .with_wallpaper(wp_config);

    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);

    menu_view.render(area, &mut buf);

    // Check that half-block compositing was applied in buffer
    let mut halfblock_count = 0;
    for y in 0..24 {
        for x in 0..80 {
            if buf[(x, y)].symbol() == "▀" {
                halfblock_count += 1;
            }
        }
    }

    assert!(
        halfblock_count > 100,
        "Buffer must contain halfblock TrueColor wallpaper cells (found {})",
        halfblock_count
    );

    // Verify active row (row 2) has unbroken highlight background across inner_x..inner_x+avail_w
    let hl_bg = styles.highlight.bg.unwrap();
    for x in 3..77 {
        assert_ne!(
            buf[(x, 2)].symbol(),
            "▀",
            "Active row cell at x={} must not be replaced by wallpaper halfblock",
            x
        );
        assert_eq!(
            buf[(x, 2)].bg,
            hl_bg,
            "Active row cell at x={} must have highlight background",
            x
        );
    }
}

#[test]
fn test_wallpaper_scaling_modes() {
    let (_guard, _repo_root) = RepoModeGuard::enter();

    let modes = ["cover", "fit", "stretch", "center", "tile"];
    for mode in modes {
        let config = WallpaperConfig {
            enabled: true,
            image: Some("assets/wallpapers/alaska-mountain.png".to_string()),
            opacity: 0.5,
            scaling: mode.to_string(),
            clustering: 0,
            quantization: 1,
            mode: Some("halfblock".to_string()),
            ..Default::default()
        };

        let mut comp = WallpaperCompositor::new(config);
        let grid = comp.get_grid(30, 15, Color::Black);
        assert!(
            grid.is_some(),
            "Scaling mode {} must produce a valid WallpaperGrid",
            mode
        );
        let g = grid.unwrap();
        assert_eq!(g.width, 30);
        assert_eq!(g.height, 15);
    }
}

#[test]
fn test_resolve_wallpaper_user_overrides() {
    let (_guard, repo_root) = RepoModeGuard::enter();

    let themes = load_themes(repo_root.join("defaults/bashmenu.themes")).expect("load themes");
    let theme = themes
        .get("alaska-mountain")
        .expect("alaska-mountain theme");

    let mut config = bashmenu_core::BashMenuConfig::default();

    // 1. By default, theme wallpaper resolves
    let resolved = config.resolve_wallpaper(Some(theme));
    assert!(resolved.is_some());
    assert_eq!(
        resolved.as_ref().unwrap().image.as_deref(),
        Some("assets/wallpapers/alaska-mountain.png")
    );

    // 2. User explicitly disables wallpaper in settings
    config.settings.background = Some(bashmenu_core::WallpaperSetting::Config(WallpaperConfig {
        enabled: false,
        ..Default::default()
    }));
    assert!(config.resolve_wallpaper(Some(theme)).is_none());

    // 3. User overrides image and opacity
    config.settings.background = Some(bashmenu_core::WallpaperSetting::Config(WallpaperConfig {
        enabled: true,
        image: Some("assets/wallpapers/twilight.png".to_string()),
        opacity: 0.9,
        ..Default::default()
    }));
    let overridden = config.resolve_wallpaper(Some(theme)).unwrap();
    assert_eq!(
        overridden.image.as_deref(),
        Some("assets/wallpapers/twilight.png")
    );
    assert!((overridden.opacity - 0.9).abs() < f32::EPSILON);
}

#[test]
fn test_downsample_palette_to_16_and_8() {
    use bashmenu_tui::{
        downsample_palette_to_16, downsample_palette_to_8, rgb_to_ansi16_name, rgb_to_ansi8_name,
    };
    use std::collections::HashMap;

    // Test ANSI mapping functions
    assert_eq!(rgb_to_ansi16_name(0, 0, 0), "COLOR_BLACK");
    assert_eq!(rgb_to_ansi8_name(0, 0, 0), "COLOR_BLACK");
    assert_eq!(rgb_to_ansi16_name(255, 0, 0), "COLOR_BRIGHT_RED");
    assert_eq!(rgb_to_ansi8_name(255, 0, 0), "COLOR_RED");
    assert_eq!(rgb_to_ansi16_name(255, 255, 255), "COLOR_BRIGHT_WHITE");
    assert_eq!(rgb_to_ansi8_name(255, 255, 255), "COLOR_WHITE");

    let mut pal256 = HashMap::new();
    pal256.insert(
        "background".to_string(),
        serde_json::Value::Number(16.into()),
    );
    pal256.insert(
        "title".to_string(),
        serde_json::Value::Array(vec![
            serde_json::Value::Number(201.into()),
            serde_json::Value::Number((-1).into()),
        ]),
    );
    pal256.insert(
        "text".to_string(),
        serde_json::Value::Array(vec![
            serde_json::Value::Number(255.into()),
            serde_json::Value::Number((-1).into()),
        ]),
    );

    let pal16 = downsample_palette_to_16(&pal256);
    let pal8 = downsample_palette_to_8(&pal256);

    assert_eq!(
        pal16.get("background"),
        Some(&serde_json::Value::String("COLOR_BLACK".to_string()))
    );
    assert_eq!(
        pal8.get("background"),
        Some(&serde_json::Value::String("COLOR_BLACK".to_string()))
    );

    let title16 = pal16.get("title").and_then(|v| v.as_array()).unwrap();
    assert_eq!(title16[0].as_str(), Some("COLOR_BRIGHT_MAGENTA"));
    assert_eq!(title16[1].as_i64(), Some(-1));

    let title8 = pal8.get("title").and_then(|v| v.as_array()).unwrap();
    assert_eq!(title8[0].as_str(), Some("COLOR_MAGENTA"));
    assert_eq!(title8[1].as_i64(), Some(-1));
}

#[test]
fn test_wallpaper_compositor_quarterblock_mode() {
    let (_guard, _repo_root) = RepoModeGuard::enter();
    std::env::set_var("BASHMENU_QUADRANT_BLOCKS", "1");

    let config = WallpaperConfig {
        enabled: true,
        image: Some("assets/wallpapers/alaska-mountain.png".to_string()),
        opacity: 0.85,
        scaling: "stretch".to_string(),
        clustering: 0,
        quantization: 1,
        mode: Some("quarterblock".to_string()),
        ..Default::default()
    };

    let mut compositor = WallpaperCompositor::new(config);
    let theme_bg = Color::Indexed(235);

    let grid = compositor.get_grid(30, 15, theme_bg);
    assert!(grid.is_some(), "Grid should compute in quarterblock mode");
    let grid_ref = grid.unwrap();
    assert_eq!(grid_ref.width, 30);
    assert_eq!(grid_ref.height, 15);
    assert_eq!(grid_ref.cells.len(), 30 * 15);

    // Verify quadrant glyphs are used
    let valid_quadrants = [
        " ", "▘", "▝", "▀", "▖", "▌", "▞", "▛", "▗", "▚", "▐", "▜", "▄", "▙", "▟", "█",
    ];
    let mut non_halfblock_quadrant_found = false;
    for cell in &grid_ref.cells {
        assert!(
            valid_quadrants.contains(&cell.symbol),
            "Cell symbol '{}' must be a valid quadrant glyph",
            cell.symbol
        );
        if cell.symbol != "▀" && cell.symbol != " " && cell.symbol != "█" {
            non_halfblock_quadrant_found = true;
        }
    }
    assert!(
        non_halfblock_quadrant_found,
        "Quarterblock mode should generate authentic quadrant characters across a photographic texture"
    );
}

#[test]
fn test_wallpaper_compositor_console_fallback_to_halfblock() {
    let (_guard, _repo_root) = RepoModeGuard::enter();
    // Explicitly simulate Linux console lacking Unicode quadrant blocks
    std::env::set_var("BASHMENU_QUADRANT_BLOCKS", "0");

    let config = WallpaperConfig {
        enabled: true,
        image: Some("assets/wallpapers/alaska-mountain.png".to_string()),
        opacity: 0.85,
        scaling: "stretch".to_string(),
        clustering: 0,
        quantization: 1,
        mode: Some("quarterblock".to_string()),
        ..Default::default()
    };

    let mut compositor = WallpaperCompositor::new(config);
    let theme_bg = Color::Indexed(235);

    let grid = compositor.get_grid(20, 10, theme_bg);
    assert!(grid.is_some());
    let grid_ref = grid.unwrap();

    // Verify fallback only uses standard halfblock "▀" and space " "
    for cell in &grid_ref.cells {
        assert!(
            cell.symbol == "▀" || cell.symbol == " ",
            "Fallback mode must only use '▀' and ' ', found: '{}'",
            cell.symbol
        );
    }

    std::env::remove_var("BASHMENU_QUADRANT_BLOCKS");
}

#[test]
fn test_wallpaper_compositor_color_tier_downsampling() {
    let (_guard, _repo_root) = RepoModeGuard::enter();

    let config = WallpaperConfig {
        enabled: true,
        image: Some("assets/wallpapers/alaska-mountain.png".to_string()),
        opacity: 0.85,
        scaling: "stretch".to_string(),
        clustering: 0,
        quantization: 1,
        mode: Some("halfblock".to_string()),
        ..Default::default()
    };

    // Test Color8 downsampling
    let mut comp8 = WallpaperCompositor::new(config.clone());
    comp8.color_tier = Some(bashmenu_tui::ColorTier::Color8);
    let g8 = comp8.get_grid(10, 5, Color::Black).unwrap();
    for cell in &g8.cells {
        match cell.avg_bg {
            Color::Black
            | Color::Red
            | Color::Green
            | Color::Yellow
            | Color::Blue
            | Color::Magenta
            | Color::Cyan
            | Color::White => {}
            other => panic!(
                "Color8 tier must emit standard 8 ANSI colors, got {:?}",
                other
            ),
        }
    }

    // Test Color256 downsampling
    let mut comp256 = WallpaperCompositor::new(config);
    comp256.color_tier = Some(bashmenu_tui::ColorTier::Color256);
    let g256 = comp256.get_grid(10, 5, Color::Black).unwrap();
    for cell in &g256.cells {
        match cell.avg_bg {
            Color::Indexed(_) => {}
            other => panic!("Color256 tier must emit Color::Indexed, got {:?}", other),
        }
    }
}

#[test]
fn test_color_tier_detect_priority() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // Basic virtual console must take precedence over inherited COLORTERM=truecolor
    std::env::remove_var("BASHMENU_COLOR_TIER");
    std::env::set_var("COLORTERM", "truecolor");
    std::env::set_var("TERM", "linux");
    assert_eq!(
        bashmenu_tui::ColorTier::detect(),
        bashmenu_tui::ColorTier::Color8
    );

    std::env::set_var("TERM", "console");
    assert_eq!(
        bashmenu_tui::ColorTier::detect(),
        bashmenu_tui::ColorTier::Color8
    );

    // Modern emulator with COLORTERM=truecolor
    std::env::set_var("TERM", "xterm-256color");
    assert_eq!(
        bashmenu_tui::ColorTier::detect(),
        bashmenu_tui::ColorTier::TrueColor
    );

    // Clean up environment variables
    std::env::remove_var("COLORTERM");
    std::env::remove_var("TERM");
}

#[test]
fn test_wallpaper_compositor_clustering() {
    let (_guard, _repo_root) = RepoModeGuard::enter();

    let unclustered_cfg = WallpaperConfig {
        enabled: true,
        image: Some("assets/wallpapers/alaska-mountain.png".to_string()),
        opacity: 0.85,
        scaling: "stretch".to_string(),
        clustering: 0,
        quantization: 1,
        mode: Some("halfblock".to_string()),
        ..Default::default()
    };
    let mut comp_unclustered = WallpaperCompositor::new(unclustered_cfg);

    let clustered_cfg = WallpaperConfig {
        enabled: true,
        image: Some("assets/wallpapers/alaska-mountain.png".to_string()),
        opacity: 0.85,
        scaling: "stretch".to_string(),
        clustering: 60,
        quantization: 1,
        mode: Some("halfblock".to_string()),
        ..Default::default()
    };
    let mut comp_clustered = WallpaperCompositor::new(clustered_cfg);

    let theme_bg = Color::Indexed(235);
    let g_unclustered = comp_unclustered.get_grid(40, 20, theme_bg).unwrap();
    let g_clustered = comp_clustered.get_grid(40, 20, theme_bg).unwrap();

    // In the clustered grid, there should be consecutive identical adjacent cells in runs <= 4
    let mut cluster_runs_found = 0;
    for y in 0..20 {
        for x in 1..40 {
            if g_clustered.get(x, y) == g_clustered.get(x - 1, y)
                && g_unclustered.get(x, y) != g_unclustered.get(x - 1, y)
            {
                cluster_runs_found += 1;
            }
        }
    }
    assert!(
        cluster_runs_found > 0,
        "Clustering threshold should merge near-identical adjacent cells"
    );
}

#[test]
fn test_resolve_wallpaper_path_repo_mode_isolation() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    let prev_mode = bashmenu_core::get_runtime_path_mode();
    let prev_home = std::env::var("HOME").ok();

    let tmp_root =
        std::env::temp_dir().join(format!("bashmenu_wp_repo_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_root);
    let fake_repo = tmp_root.join("repo");
    let fake_home = tmp_root.join("home");
    std::fs::create_dir_all(fake_repo.join("assets/wallpapers")).unwrap();
    std::fs::create_dir_all(fake_home.join(".config/bashmenu/assets/wallpapers")).unwrap();

    let repo_img = fake_repo.join("assets/wallpapers/repo_only.png");
    let home_img = fake_home.join(".config/bashmenu/assets/wallpapers/home_only.png");
    std::fs::write(&repo_img, b"fake").unwrap();
    std::fs::write(&home_img, b"fake").unwrap();

    std::env::set_var("HOME", &fake_home);
    bashmenu_core::set_runtime_path_mode(bashmenu_core::RuntimePathMode::Repo {
        dev_dir: fake_repo.clone(),
    });

    // Must resolve from dev_dir regardless of CWD and without ~/.config/bashmenu
    let resolved_repo = resolve_wallpaper_path("assets/wallpapers/repo_only.png");
    assert_eq!(resolved_repo.as_deref(), Some(repo_img.as_path()));

    // Must NOT leak into ~/.config/bashmenu in --repo mode
    let leaked_home = resolve_wallpaper_path("assets/wallpapers/home_only.png");
    assert!(
        leaked_home.is_none(),
        "--repo mode must not fall back to ~/.config/bashmenu, got {:?}",
        leaked_home
    );

    // Restore process-wide state
    bashmenu_core::set_runtime_path_mode(prev_mode);
    match prev_home {
        Some(v) => std::env::set_var("HOME", v),
        None => std::env::remove_var("HOME"),
    }
    let _ = std::fs::remove_dir_all(&tmp_root);
}

#[test]
fn test_derive_palette_from_image_uses_only_image_colors_and_covers_syntax() {
    use bashmenu_tui::derive_palette_from_image;

    let tmp_path = std::env::temp_dir().join(format!(
        "bashmenu_derive_blue_only_{}.png",
        std::process::id()
    ));
    // Create a 16x16 PNG with 4 distinct blue tones (dark navy, mid blue, bright cyan-blue, ice blue)
    let mut img = image::RgbImage::new(16, 16);
    for y in 0..16 {
        for x in 0..16 {
            let rgb = match (y / 4) % 4 {
                0 => image::Rgb([0, 0, 95]),      // xterm 17 (dark navy)
                1 => image::Rgb([0, 95, 175]),    // xterm 25 (mid blue)
                2 => image::Rgb([0, 175, 255]),   // xterm 39 (sky blue)
                _ => image::Rgb([175, 215, 255]), // xterm 153 (ice blue)
            };
            img.put_pixel(x, y, rgb);
        }
    }
    img.save(&tmp_path).expect("save synthetic png");

    let derived = derive_palette_from_image(&tmp_path).expect("derive palette");
    let _ = std::fs::remove_file(&tmp_path);

    // Every derived color must be one of the 4 quantized blue shades from the image (or -1 inherit)
    // and never any of the old hardcoded non-image fallbacks (196, 203, 214, 234, 236, 255).
    let allowed: std::collections::HashSet<i64> = [
        -1,
        bashmenu_tui::rgb_to_xterm256(0, 0, 95) as i64,
        bashmenu_tui::rgb_to_xterm256(0, 95, 175) as i64,
        bashmenu_tui::rgb_to_xterm256(0, 175, 255) as i64,
        bashmenu_tui::rgb_to_xterm256(175, 215, 255) as i64,
    ]
    .into_iter()
    .collect();
    for (k, v) in &derived {
        if v.is_object() {
            continue; // activity override sub-tables
        }
        if let Some(n) = v.as_i64() {
            assert!(
                allowed.contains(&n),
                "Token '{}' used non-image color {} (allowed: {:?})",
                k,
                n,
                allowed
            );
        } else if let Some(arr) = v.as_array() {
            for elem in arr {
                if let Some(n) = elem.as_i64() {
                    assert!(
                        allowed.contains(&n),
                        "Token '{}' used non-image color {} in {:?} (allowed: {:?})",
                        k,
                        n,
                        arr,
                        allowed
                    );
                }
            }
        }
    }

    // Verify YES and NO buttons match each other and window_close_button matches scrollbar fg
    assert_eq!(
        derived.get("modal_yes_button"),
        derived.get("modal_no_button"),
        "Derived modal_yes_button and modal_no_button must match"
    );
    assert_eq!(
        derived
            .get("window_close_button")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first()),
        derived
            .get("scrollbar")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first()),
        "Derived window_close_button must match scrollbar foreground color"
    );

    // Verify all 18 syntax tokens live inside the `syntax:` sub-table (NOT at top-level)
    // and use strictly image-derived colors.
    let syn_obj = derived
        .get("syntax")
        .and_then(|v| v.as_object())
        .expect("derived palette must contain `syntax` sub-table");
    for syn_key in [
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
            !derived.contains_key(syn_key),
            "Syntax token '{}' must live inside `syntax:`, not top-level",
            syn_key
        );
        let val = syn_obj
            .get(syn_key)
            .unwrap_or_else(|| panic!("Missing syntax token '{}' inside `syntax:`", syn_key));
        let arr = val.as_array().expect("syntax token must be [fg, bg] pair");
        for elem in arr {
            if let Some(n) = elem.as_i64() {
                assert!(
                    allowed.contains(&n),
                    "Syntax token '{}' used non-image color {} (allowed: {:?})",
                    syn_key,
                    n,
                    allowed
                );
            }
        }
    }
}

#[test]
fn test_gradient_directions_and_styles() {
    use bashmenu_core::GradientConfig;
    use bashmenu_tui::render_gradient_image;

    let dirs = ["vertical", "horizontal", "diagonal", "radial"];
    let styles = ["smooth", "dither", "halftone", "scanlines"];

    for dir in dirs {
        for style in styles {
            let grad = GradientConfig {
                start: "#ff0000".to_string(),
                end: "#0000ff".to_string(),
                direction: dir.to_string(),
                style: style.to_string(),
            };
            let img = render_gradient_image(32, 16, &grad);
            assert_eq!(img.dimensions(), (32, 16));
            if style == "smooth" {
                let top_left = img.get_pixel(0, 0);
                let bot_right = img.get_pixel(31, 15);
                if dir == "radial" {
                    // Radial starts at center and ends at corners
                    let center = img.get_pixel(16, 8);
                    assert!(
                        center[0] > center[2],
                        "radial center must favor start color"
                    );
                    assert!(
                        bot_right[2] > bot_right[0],
                        "radial corner must favor end color"
                    );
                } else {
                    assert!(
                        top_left[0] > top_left[2],
                        "{dir} smooth start must favor red"
                    );
                    assert!(
                        bot_right[2] > bot_right[0],
                        "{dir} smooth end must favor blue"
                    );
                }
            }
        }
    }

    // Verify scanlines dims odd rows relative to even rows
    let scan = GradientConfig {
        start: "#646464".to_string(),
        end: "#646464".to_string(),
        direction: "vertical".to_string(),
        style: "scanlines".to_string(),
    };
    let scan_img = render_gradient_image(8, 6, &scan);
    assert!(
        scan_img.get_pixel(0, 1)[0] < scan_img.get_pixel(0, 0)[0],
        "scanlines style must dim odd rows"
    );
}

#[test]
fn test_wallpaper_text_mode_fallback_modes() {
    use bashmenu_core::{BackgroundSource, BackgroundType, GradientConfig};
    let (_guard, _repo_root) = RepoModeGuard::enter();

    // 1. fallback_image: "none" -> pixel mode still sees image, text mode sees None
    let cfg_none = WallpaperConfig {
        enabled: true,
        background_type: Some("image".to_string()),
        image: Some("assets/wallpapers/alaska-mountain.png".to_string()),
        fallback_image: Some("none".to_string()),
        ..Default::default()
    };
    assert_eq!(cfg_none.effective_type(), BackgroundType::Image);
    assert!(matches!(
        cfg_none.effective_pixel_mode_source(),
        BackgroundSource::Image("assets/wallpapers/alaska-mountain.png")
    ));
    assert_eq!(
        cfg_none.effective_text_mode_source(),
        BackgroundSource::None
    );
    let mut comp_none = WallpaperCompositor::new(cfg_none);
    assert!(
        comp_none.get_grid(20, 10, Color::Black).is_none(),
        "fallback_image: none must suppress text-mode wallpaper grid"
    );

    // 2. fallback_image: "gradient" -> text mode renders gradient at full color (ignoring 0.35 opacity)
    let grad = GradientConfig {
        start: "#ff0000".to_string(),
        end: "#0000ff".to_string(),
        direction: "vertical".to_string(),
        style: "smooth".to_string(),
    };
    let cfg_grad = WallpaperConfig {
        enabled: true,
        background_type: Some("image".to_string()),
        image: Some("assets/wallpapers/nonexistent-kitty-only.png".to_string()),
        fallback_image: Some("gradient".to_string()),
        gradient: Some(grad.clone()),
        opacity: 0.35,
        ..Default::default()
    };
    assert_eq!(
        cfg_grad.effective_text_mode_source(),
        BackgroundSource::Gradient(grad)
    );
    let mut comp_grad = WallpaperCompositor::new(cfg_grad);
    comp_grad.color_tier = Some(bashmenu_tui::ColorTier::TrueColor);
    let grid = comp_grad
        .get_grid(20, 10, Color::Rgb(0, 0, 0))
        .expect("gradient fallback must produce a text-mode grid");
    assert_eq!(grid.width, 20);
    assert_eq!(grid.height, 10);
    assert_eq!(
        grid.get(0, 0).unwrap().upper,
        Color::Rgb(255, 0, 0),
        "fallback gradient must render at full strength without image 0.35 opacity washout"
    );

    // 2b. Explicit fallback_image: "same" overrides theme fallback back to primary image
    let cfg_same = WallpaperConfig {
        enabled: true,
        background_type: Some("image".to_string()),
        image: Some("assets/wallpapers/alaska-mountain.png".to_string()),
        fallback_image: Some("same".to_string()),
        ..Default::default()
    };
    assert!(matches!(
        cfg_same.effective_text_mode_source(),
        BackgroundSource::Image("assets/wallpapers/alaska-mountain.png")
    ));

    // 3. fallback_image: custom image path
    let cfg_custom = WallpaperConfig {
        enabled: true,
        background_type: Some("image".to_string()),
        image: Some("assets/wallpapers/nonexistent-kitty-only.png".to_string()),
        fallback_image: Some("assets/wallpapers/alaska-mountain.png".to_string()),
        ..Default::default()
    };
    assert!(matches!(
        cfg_custom.effective_text_mode_source(),
        BackgroundSource::Image("assets/wallpapers/alaska-mountain.png")
    ));
    let mut comp_custom = WallpaperCompositor::new(cfg_custom);
    assert!(
        comp_custom.get_grid(20, 10, Color::Black).is_some(),
        "custom fallback image must render in text mode"
    );

    // 4. Primary background_type: "gradient" -> both pixel and text modes see Gradient
    let cfg_primary_grad = WallpaperConfig {
        enabled: true,
        background_type: Some("gradient".to_string()),
        gradient: Some(GradientConfig::default()),
        ..Default::default()
    };
    assert_eq!(cfg_primary_grad.effective_type(), BackgroundType::Gradient);
    assert!(matches!(
        cfg_primary_grad.effective_pixel_mode_source(),
        BackgroundSource::Gradient(_)
    ));
    assert!(matches!(
        cfg_primary_grad.effective_text_mode_source(),
        BackgroundSource::Gradient(_)
    ));
}

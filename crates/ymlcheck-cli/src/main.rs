//! ymlcheck - Theme and YAML Configuration Validator for BashMenu.
//!
//! Validates YAML files for syntax or specific schema rules (themes, config, menu).

mod imh;

use bashmenu_core::{
    activity_override_tokens, get_notes, load_config, load_menu, load_notebook, load_shortcuts,
    load_themes, parse_and_flatten_yaml, validate_key_spec, LocaleCatalog, ACTIVITY_OVERRIDE_KEYS,
};
use clap::{ArgGroup, Parser};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;

/// Canonical names for 16-color ANSI terminal palette colors.
const VALID_16_COLORS: &[&str] = &[
    "COLOR_BLACK",
    "COLOR_RED",
    "COLOR_GREEN",
    "COLOR_YELLOW",
    "COLOR_BLUE",
    "COLOR_MAGENTA",
    "COLOR_CYAN",
    "COLOR_WHITE",
    "COLOR_GREY",
    "COLOR_GRAY",
    "COLOR_BRIGHT_BLACK",
    "COLOR_BRIGHT_RED",
    "COLOR_BRIGHT_GREEN",
    "COLOR_BRIGHT_YELLOW",
    "COLOR_BRIGHT_BLUE",
    "COLOR_BRIGHT_MAGENTA",
    "COLOR_BRIGHT_CYAN",
    "COLOR_BRIGHT_WHITE",
    "COLOR_ORANGE",
    "COLOR_PURPLE",
    "COLOR_PINK",
    "COLOR_BROWN",
];

/// Canonical names for 8-color ANSI terminal palette colors.
const VALID_8_COLORS: &[&str] = &[
    "COLOR_BLACK",
    "COLOR_RED",
    "COLOR_GREEN",
    "COLOR_YELLOW",
    "COLOR_BLUE",
    "COLOR_MAGENTA",
    "COLOR_CYAN",
    "COLOR_WHITE",
];

/// Canonical top-level color tokens supported inside each palette tier.
const VALID_BASE_COLOR_TOKENS: &[&str] = &[
    "background",
    "title",
    "text",
    "highlight",
    "highlight_text",
    "border",
    "inner_border",
    "divider",
    "accent",
    "selection",
    "selected_tab",
    "selected_tab_text",
    "unselected_tab",
    "input_box",
    "input_box_text",
    "input_box_unfocused",
    "input_box_unfocused_text",
    "line_numbers",
    "whitespace",
    "column_ruler",
    "shortcut_key",
    "key_color",
    "help_text",
    "plugin",
    "gutter",
    "footer",
    "window_close_button",
    "scrollbar",
    "shadow",
    "modal_yes_button",
    "modal_no_button",
    "modal_cancel_button",
    "toast_info",
    "toast_warning",
    "toast_error",
];

/// Valid field keys permitted in a theme's `window:` border configuration map.
const VALID_WINDOW_BORDER_KEYS: &[&str] = &[
    "border_horizontal",
    "border_vertical",
    "border_horizontal_top",
    "border_horizontal_bottom",
    "border_vertical_left",
    "border_vertical_right",
    "border_top_left",
    "border_top_right",
    "border_bottom_left",
    "border_bottom_right",
    "left_tee",
    "right_tee",
    "top_tee",
    "bottom_tee",
    "title_left_cap",
    "title_right_cap",
    "shadow_char",
    "gutter_border",
    "gutter_separator",
    "gutter_left_tee",
    "gutter_right_tee",
    "gutter_top_tee",
    "gutter_bottom_tee",
];

/// Valid option type string descriptors permitted in menu items and shortcuts.
const VALID_OPTION_TYPES: &[&str] = &[
    "command",
    "script",
    "submenu",
    "menu",
    "config",
    "toggle",
    "editor",
    "radio",
    "config_radio",
    "confirm",
    "message",
    "popup",
    "info",
    "imarkdown",
    "imh",
    "ihtml",
    "inject_block",
    "theme_selector",
    "layout_picker",
    "note_layout_picker",
    "notebook",
    "toast",
    "builtin",
    "{divider}",
    "back",
    "exit",
    "action",
];

/// Valid `settings.transition` effect identifiers in `bashmenu.yml`.
const VALID_TRANSITIONS: &[&str] = &[
    "fade",
    "curtain",
    "dissolve",
    "dither",
    "pixel",
    "matrix",
    "rain",
    "cyber",
    "slide_left",
    "slideleft",
    "slide",
    "slide_right",
    "slideright",
    "blinds",
    "venetian",
    "slats",
    "iris",
    "zoom",
    "box",
    "wipedown",
    "wipe_down",
    "blind",
    "roll",
    "shatter",
    "explode",
    "explosion",
    "blast",
    "vortex",
    "swirl",
    "spiral",
    "blackhole",
    "crt",
    "tv",
    "beam",
    "glitch",
    "static",
    "tear",
    "instant",
    "none",
    "disabled",
    "off",
    "0",
    "false",
];

/// Valid `settings.modal_animation` identifiers in `bashmenu.yml`.
const VALID_MODAL_ANIMATIONS: &[&str] = &[
    "zoom",
    "shrink",
    "grow",
    "scale",
    "explode",
    "explosion",
    "implode",
    "shatter",
    "blast",
    "crt",
    "tv",
    "beam",
    "drop",
    "bounce",
    "gravity",
    "vortex",
    "swirl",
    "spiral",
    "blackhole",
    "glitch",
    "static",
    "tear",
    "none",
    "disabled",
    "off",
    "false",
    "0",
    "instant",
];

/// Valid wallpaper scaling modes in `WallpaperConfig`.
const VALID_WALLPAPER_SCALINGS: &[&str] = &["cover", "stretch", "fit", "center", "tile"];

/// Valid wallpaper rendering modes in `WallpaperConfig`.
const VALID_WALLPAPER_MODES: &[&str] = &["halfblock", "quarterblock", "quadrant", "auto"];

/// Valid wallpaper renderer preferences in `WallpaperConfig`.
const VALID_WALLPAPER_RENDERERS: &[&str] = &["pixel", "ansi", "auto"];

/// Command-line argument configuration for the `ymlcheck` schema linter.
#[derive(Parser, Debug)]
#[command(
    name = "ymlcheck",
    version = bashmenu_core::FULL_VERSION,
    about = "YAML and layout validator / schema linter for BashMenu"
)]
#[command(group(
    ArgGroup::new("mode")
        .args([
            "themes",
            "config",
            "menu",
            "shortcuts",
            "notebook",
            "cheat",
            "layout",
            "imh",
            "locale",
            "yaml",
        ])
))]
struct Cli {
    /// Path to one or more YAML or layout HTML files to validate
    #[arg(required = true)]
    files: Vec<PathBuf>,

    /// Validate as a theme palette file (bashmenu.themes)
    #[arg(short = 't', long = "themes", alias = "theme")]
    themes: bool,

    /// Validate as a settings configuration file (bashmenu.yml)
    #[arg(short = 'c', long = "config")]
    config: bool,

    /// Validate as a menu structure file (bashmenu.mnu)
    #[arg(short = 'm', long = "menu")]
    menu: bool,

    /// Validate as a custom keyboard shortcuts file (shortcuts.yml)
    #[arg(short = 's', long = "shortcuts", alias = "shortcut")]
    shortcuts: bool,

    /// Validate as a folder-based Markdown notebook directory
    #[arg(short = 'n', long = "notebook", alias = "notes")]
    notebook: bool,

    /// Validate as a cheat configuration file (cheat.yml)
    #[arg(short = 'C', long = "cheat")]
    cheat: bool,

    /// Validate as a menu layout HTML template (layouts/*.html)
    #[arg(short = 'H', long = "layout", alias = "html")]
    layout: bool,

    /// Validate as an Interactive Markdown/HTML document (imh/*.md, imh/*.html)
    #[arg(short = 'i', long = "imh", aliases = ["imarkdown", "ihtml"])]
    imh: bool,

    /// Skip external syntax/static linters on embedded IMH script blocks
    #[arg(long = "no-lint-scripts")]
    no_lint_scripts: bool,

    /// Allow running `perl -c` on embedded Perl IMH script blocks (executes BEGIN/use blocks)
    #[arg(long = "allow-perl-check")]
    allow_perl_check: bool,

    /// Validate as a translation locale string table (e.g. locales/es_es.yml)
    #[arg(short = 'l', long = "locale")]
    locale: bool,

    /// Validate YAML syntax only with no schema enforcement (default)
    #[arg(short = 'y', long = "yaml")]
    yaml: bool,
}

/// Validates pure YAML parsing syntax without evaluating BashMenu-specific schemas.
fn validate_yaml_syntax(path: &Path) -> bool {
    println!("Checking YAML syntax for {}...", path.display());
    match fs::read_to_string(path) {
        Ok(content) => match serde_saphyr::from_str::<serde_json::Value>(&content) {
            Ok(_) => {
                println!("SUCCESS: '{}' contains valid YAML syntax!", path.display());
                true
            }
            Err(e) => {
                println!(
                    "\n[ERROR] YAML Syntax Error in '{}':\n{}",
                    path.display(),
                    e
                );
                false
            }
        },
        Err(e) => {
            println!("\n[ERROR] Could not read file '{}': {}", path.display(), e);
            false
        }
    }
}

/// Validates a single palette color element (number, `-1` inherit, hex, or ANSI constant).
fn validate_palette_scalar(
    elem: &serde_json::Value,
    tier_name: &str,
    valid_constants: Option<&HashSet<&str>>,
    ctx: &str,
    errors: &mut Vec<String>,
) {
    match elem {
        serde_json::Value::Number(n) => {
            let Some(i) = n.as_i64() else {
                errors.push(format!("{}: Color value must be an integer", ctx));
                return;
            };
            if i == -1 {
                return;
            }
            let max_idx = match tier_name {
                "8" => 7,
                "16" => 15,
                _ => 255,
            };
            if !(0..=max_idx).contains(&i) {
                errors.push(format!(
                    "{}: Color index {} out of range (expected -1 or 0..={})",
                    ctx, i, max_idx
                ));
            }
        }
        serde_json::Value::String(s) => {
            let s_trim = s.trim();
            if s_trim == "-1" {
                return;
            }
            if tier_name == "256" {
                let is_hex = s_trim
                    .strip_prefix('#')
                    .is_some_and(|h| h.len() == 6 && h.chars().all(|c| c.is_ascii_hexdigit()));
                let is_idx = s_trim
                    .parse::<i64>()
                    .is_ok_and(|i| i == -1 || (0..=255).contains(&i));
                if !is_hex && !is_idx {
                    if let Some(valid16) = valid_constants {
                        if !valid16.contains(s_trim) {
                            errors.push(format!("{}: Invalid 256/TrueColor token '{}'", ctx, s));
                        }
                    } else {
                        errors.push(format!("{}: Invalid 256/TrueColor token '{}'", ctx, s));
                    }
                }
            } else if let Some(allowed) = valid_constants {
                if !allowed.contains(s_trim) {
                    errors.push(format!("{}: Invalid color constant '{}'", ctx, s));
                }
            }
        }
        _ => {
            errors.push(format!(
                "{}: Expected color integer or string constant",
                ctx
            ));
        }
    }
}

/// Validates a palette entry inside a tier (`256`, `16`, or `8`), including nested
/// activity override sub-maps.
#[allow(clippy::too_many_arguments)]
fn validate_palette_entry(
    key: &str,
    val: &serde_json::Value,
    theme_name: &str,
    tier_name: &str,
    activity_scope: Option<&str>,
    valid_base: &HashSet<&str>,
    valid_activities: &HashSet<&str>,
    valid_16: &HashSet<&str>,
    valid_8: &HashSet<&str>,
    errors: &mut Vec<String>,
) {
    let tier_constants = match tier_name {
        "8" => Some(valid_8),
        "16" => Some(valid_16),
        _ => Some(valid_16),
    };
    let path_ctx = match activity_scope {
        Some(act) => format!("'{}.{}.{}.{}'", theme_name, tier_name, act, key),
        None => format!("'{}.{}.{}'", theme_name, tier_name, key),
    };

    if let Some(act) = activity_scope {
        let allowed_sub = activity_override_tokens(act);
        if !allowed_sub.contains(&key) {
            errors.push(format!(
                "{}: Unknown or unsupported token '{}' in activity '{}'",
                path_ctx, key, act
            ));
            return;
        }
        if matches!(val, serde_json::Value::Object(_)) {
            errors.push(format!(
                "{}: Nested mappings are not allowed inside activity overrides",
                path_ctx
            ));
            return;
        }
    } else if valid_activities.contains(key) {
        let Some(sub_map) = val.as_object() else {
            errors.push(format!(
                "{}: Activity override section must be a YAML map",
                path_ctx
            ));
            return;
        };
        for (sk, sv) in sub_map {
            validate_palette_entry(
                sk.as_str(),
                sv,
                theme_name,
                tier_name,
                Some(key),
                valid_base,
                valid_activities,
                valid_16,
                valid_8,
                errors,
            );
        }
        return;
    } else if !valid_base.contains(key) {
        errors.push(format!(
            "{}: Unknown or legacy palette key '{}'",
            path_ctx, key
        ));
        return;
    }

    match val {
        serde_json::Value::Array(seq) => {
            if seq.len() != 2 {
                errors.push(format!("{}: Must be a 2-element list [fg, bg]", path_ctx));
                return;
            }
            for (i, elem) in seq.iter().enumerate() {
                let layer = if i == 0 { "fg" } else { "bg" };
                let elem_ctx = format!(
                    "'{}.{}.{}.{}.{}'",
                    theme_name,
                    tier_name,
                    activity_scope.unwrap_or_default(),
                    key,
                    layer
                )
                .replace("..", ".");
                validate_palette_scalar(elem, tier_name, tier_constants, &elem_ctx, errors);
            }
        }
        serde_json::Value::Number(_) | serde_json::Value::String(_) => {
            validate_palette_scalar(val, tier_name, tier_constants, &path_ctx, errors);
        }
        _ => {
            errors.push(format!("{}: Invalid color value type", path_ctx));
        }
    }
}

/// Validates a `bashmenu.themes` theme file against schema rules, palette color ranges, and border keys.
fn validate_theme_file(path: &Path) -> bool {
    println!("Validating theme file {}...", path.display());
    let themes = match load_themes(path) {
        Ok(t) => t,
        Err(e) => {
            println!("\n[ERROR] Theme File is Malformed!\n{}", e);
            return false;
        }
    };

    let mut errors = Vec::new();
    let valid_16: HashSet<&str> = VALID_16_COLORS.iter().copied().collect();
    let valid_8: HashSet<&str> = VALID_8_COLORS.iter().copied().collect();
    let valid_base: HashSet<&str> = VALID_BASE_COLOR_TOKENS.iter().copied().collect();
    let valid_activities: HashSet<&str> = ACTIVITY_OVERRIDE_KEYS.iter().copied().collect();
    let valid_borders: HashSet<&str> = VALID_WINDOW_BORDER_KEYS.iter().copied().collect();

    for (name, theme) in &themes {
        for (tier_name, palette_opt) in [
            ("256", &theme.colors_256),
            ("16", &theme.colors_16),
            ("8", &theme.colors_8),
        ] {
            if let Some(pal) = palette_opt {
                for (key, val) in pal {
                    validate_palette_entry(
                        key,
                        val,
                        name,
                        tier_name,
                        None,
                        &valid_base,
                        &valid_activities,
                        &valid_16,
                        &valid_8,
                        &mut errors,
                    );
                }
            }
        }

        // Validate window borders
        if let Some(borders) = &theme.window {
            if let Some(horiz) = &borders.border_horizontal {
                if horiz.is_empty() {
                    errors.push(format!(
                        "'{}.window.border_horizontal': cannot be empty",
                        name
                    ));
                }
            }
        }

        // Validate extra unknown border keys
        for key in theme.extra.keys() {
            if key.starts_with("border_") && !valid_borders.contains(key.as_str()) {
                errors.push(format!(
                    "'{}.window': Unknown border property '{}'",
                    name, key
                ));
            }
        }

        // Validate spinner style override if configured
        if let Some(ref sp_style) = theme.spinner_style {
            if bashmenu_tui::SpinnerStyle::parse(sp_style).is_none() {
                errors.push(format!(
                    "'{}.spinner_style': Unknown spinner style '{}' (expected one of: {})",
                    name,
                    sp_style,
                    bashmenu_tui::SpinnerStyle::VALID_NAMES.join(", ")
                ));
            }
        }

        // Validate background wallpaper settings if configured
        if let Some(wp) = theme.wallpaper_config() {
            if let Some(ref renderer) = wp.renderer {
                let r = renderer.trim().to_ascii_lowercase();
                if !VALID_WALLPAPER_RENDERERS.contains(&r.as_str()) {
                    errors.push(format!(
                        "'{}.background.renderer': Unknown renderer '{}' (expected pixel, ansi, or auto)",
                        name, renderer
                    ));
                }
            }
        }

        // Validate toast style if configured
        if let Some(toast) = &theme.toast {
            if let Some(style) = &toast.style {
                let norm = style.trim().to_ascii_lowercase();
                if !matches!(
                    norm.as_str(),
                    "bar" | "classic" | "default" | "framed" | "box" | "border"
                ) {
                    errors.push(format!(
                        "'{}.toast.style': Unknown toast style '{}' (expected 'bar' or 'framed')",
                        name, style
                    ));
                }
            }
        }

        // Validate widget-clocks overrides if configured
        if let Some(wc_map) = &theme.widget_clocks {
            for (clock_id, wc) in wc_map {
                if let Some(fmt) = &wc.format {
                    let norm = fmt.trim().to_ascii_lowercase();
                    if !matches!(norm.as_str(), "12h" | "24h") {
                        errors.push(format!(
                            "'{}.widget-clocks.{}.format': Unknown format '{}' (expected '12h' or '24h')",
                            name, clock_id, fmt
                        ));
                    }
                }
                if let Some(font) = &wc.font {
                    if bashmenu_tui::big_font::BigFontStyle::parse(font).is_none() {
                        errors.push(format!(
                            "'{}.widget-clocks.{}.font': Unknown font '{}' (expected system, mini, thin, retro, led, led-bold, block, compact, tall, or a valid Unicode font name)",
                            name, clock_id, font
                        ));
                    }
                }
                if let Some(df) = &wc.date_font {
                    if bashmenu_tui::big_font::parse_clock_date_font(df).is_none() {
                        errors.push(format!(
                            "'{}.widget-clocks.{}.date-font': Unknown date-font '{}' (expected plain or a valid Unicode font name)",
                            name, clock_id, df
                        ));
                    }
                }
                if let Some(align) = &wc.align {
                    let norm = align.trim().to_ascii_lowercase();
                    if !matches!(
                        norm.as_str(),
                        "left"
                            | "center"
                            | "centre"
                            | "middle"
                            | "right"
                            | "start"
                            | "end"
                            | "auto"
                    ) {
                        errors.push(format!(
                            "'{}.widget-clocks.{}.align': Unknown align '{}' (expected left, center, right, start, end, or auto)",
                            name, clock_id, align
                        ));
                    }
                }
                if let Some(tok) = &wc.color_token {
                    let norm = tok.trim().to_ascii_lowercase();
                    if bashmenu_tui::layout::canonical_layout_token_key(Some(norm.as_str()))
                        .is_none()
                        && !valid_base.contains(norm.as_str())
                    {
                        errors.push(format!(
                            "'{}.widget-clocks.{}.color-token': Unknown color token '{}'",
                            name, clock_id, tok
                        ));
                    }
                }
                if let Some(tz) = &wc.timezone {
                    if !bashmenu_core::is_valid_timezone(tz) {
                        errors.push(format!(
                            "'{}.widget-clocks.{}.timezone': Unknown or invalid timezone '{}' (expected 'local', 'UTC', 'UTC±H[:MM]', or an IANA zone name)",
                            name, clock_id, tz
                        ));
                    }
                }
                if let Some(stz) = &wc.show_timezone {
                    if bashmenu_tui::ClockShowTimezone::parse(stz).is_none() {
                        errors.push(format!(
                            "'{}.widget-clocks.{}.show-timezone': Invalid value '{}' (expected 'auto', 'true', or 'false')",
                            name, clock_id, stz
                        ));
                    }
                }
                if let Some(lp) = &wc.label_pos {
                    if bashmenu_tui::ClockLabelPos::parse(lp).is_none() {
                        errors.push(format!(
                            "'{}.widget-clocks.{}.label-pos': Invalid value '{}' (expected inline, top, bottom, left, right, start, or end)",
                            name, clock_id, lp
                        ));
                    }
                }
            }
        }

        // Validate widget-plugins overrides if configured
        if let Some(wp_map) = &theme.widget_plugins {
            for (plugin_id, wp) in wp_map {
                for (attr, val) in &wp.attrs {
                    let key_norm = attr.trim().to_ascii_lowercase();
                    let val_norm = val.trim().to_ascii_lowercase();
                    match key_norm.as_str() {
                        "token" | "color-token" | "active-token" => {
                            if bashmenu_tui::layout::canonical_layout_token_key(Some(
                                val_norm.as_str(),
                            ))
                            .is_none()
                                && !valid_base.contains(val_norm.as_str())
                            {
                                errors.push(format!(
                                    "'{}.widget-plugins.{}.{}': Unknown color token '{}'",
                                    name, plugin_id, attr, val
                                ));
                            }
                        }
                        "tint" | "tint-opacity" => {
                            let stripped = val_norm.strip_suffix('%').unwrap_or(&val_norm).trim();
                            match stripped.parse::<u16>() {
                                Ok(pct) if pct <= 100 => {}
                                _ => errors.push(format!(
                                    "'{}.widget-plugins.{}.{}': Invalid tint percentage '{}' (expected 0%-100%)",
                                    name, plugin_id, attr, val
                                )),
                            }
                        }
                        "tint-borders" => {
                            if !matches!(val_norm.as_str(), "true" | "false") {
                                errors.push(format!(
                                    "'{}.widget-plugins.{}.{}': Invalid boolean '{}' (expected true or false)",
                                    name, plugin_id, attr, val
                                ));
                            }
                        }
                        "refresh" => {
                            if val_norm.parse::<u64>().is_err() {
                                errors.push(format!(
                                    "'{}.widget-plugins.{}.refresh': Invalid interval '{}' (expected non-negative integer seconds)",
                                    name, plugin_id, val
                                ));
                            }
                        }
                        "align"
                            if !matches!(
                                val_norm.as_str(),
                                "left"
                                    | "center"
                                    | "centre"
                                    | "middle"
                                    | "right"
                                    | "start"
                                    | "end"
                                    | "auto"
                            ) =>
                        {
                            errors.push(format!(
                                "'{}.widget-plugins.{}.align': Unknown align '{}'",
                                name, plugin_id, val
                            ));
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    if !errors.is_empty() {
        println!("\n[ERROR] Found {} validation issue(s):\n", errors.len());
        for e in &errors {
            println!("  - {}", e);
        }
        return false;
    }

    println!("SUCCESS: Theme file is valid!");
    true
}

/// Returns `true` if `raw` is a valid speed preset or positive millisecond value.
fn is_valid_speed_setting(raw: &str, allow_extra_presets: bool) -> bool {
    let norm = raw.trim().to_ascii_lowercase();
    if matches!(norm.as_str(), "fast" | "normal" | "slow") {
        return true;
    }
    if allow_extra_presets && matches!(norm.as_str(), "quick" | "medium" | "default") {
        return true;
    }
    norm.parse::<u64>().is_ok_and(|ms| ms > 0)
}

/// Validates a `bashmenu.yml` configuration file against schema fields and
/// setting bounds.
fn validate_config_file(path: &Path) -> bool {
    println!("Validating configuration file {}...", path.display());
    let config = match load_config(path) {
        Ok(c) => c,
        Err(e) => {
            println!("\n[ERROR] Configuration File is Malformed: {}", e);
            return false;
        }
    };

    let mut errors = Vec::new();
    if config.theme.trim().is_empty() {
        errors.push("'theme' cannot be empty".to_string());
    }

    let s = &config.settings;
    if let Some(tabstop) = s.tabstop {
        if tabstop == 0 || tabstop > 16 {
            errors.push(format!(
                "'settings.tabstop' must be between 1 and 16, got {}",
                tabstop
            ));
        }
    }
    if let Some(t) = s.toast_timeout {
        if !t.is_finite() || t <= 0.0 {
            errors.push(format!("'settings.toast_timeout' must be > 0.0, got {}", t));
        }
    }
    if let Some(d) = s.help_gutter_delay {
        if !d.is_finite() || d < 0.0 {
            errors.push(format!(
                "'settings.help_gutter_delay' must be >= 0.0, got {}",
                d
            ));
        }
    }
    if let Some(ref tr) = s.transition {
        let norm = tr.trim().to_ascii_lowercase();
        if !VALID_TRANSITIONS.contains(&norm.as_str()) {
            errors.push(format!("'settings.transition': unknown effect '{}'", tr));
        }
    }
    if let Some(ref sp) = s.transition_speed {
        if !is_valid_speed_setting(sp, true) {
            errors.push(format!(
                "'settings.transition_speed': invalid speed '{}'",
                sp
            ));
        }
    }
    if let Some(ref ma) = s.modal_animation {
        let norm = ma.trim().to_ascii_lowercase();
        if !VALID_MODAL_ANIMATIONS.contains(&norm.as_str()) {
            errors.push(format!(
                "'settings.modal_animation': unknown animation '{}'",
                ma
            ));
        }
    }
    if let Some(ref sp) = s.modal_animation_speed {
        if !is_valid_speed_setting(sp, true) {
            errors.push(format!(
                "'settings.modal_animation_speed': invalid speed '{}'",
                sp
            ));
        }
    }
    if let Some(ref ms) = s.marquee_speed {
        if !is_valid_speed_setting(ms, false) {
            errors.push(format!(
                "'settings.marquee_speed': invalid speed '{}' (expected fast|normal|slow or ms)",
                ms
            ));
        }
    }
    if let Some(ref sp_style) = s.spinner_style {
        if bashmenu_tui::SpinnerStyle::parse(sp_style).is_none() {
            errors.push(format!(
                "'settings.spinner_style': unknown spinner style '{}' (expected one of: {})",
                sp_style,
                bashmenu_tui::SpinnerStyle::VALID_NAMES.join(", ")
            ));
        }
    }
    if let Some(ref fb) = s.framebuffer {
        let norm = fb.trim().to_ascii_lowercase();
        if !matches!(
            norm.as_str(),
            "auto" | "true" | "false" | "image" | "1" | "0" | "yes" | "no" | "on" | "off"
        ) {
            errors.push(format!(
                "'settings.framebuffer': invalid mode '{}' (expected auto|true|false|image)",
                fb
            ));
        }
    }
    if let Some(ref fbf) = s.framebuffer_font {
        if fbf.trim().is_empty() {
            errors.push(
                "'settings.framebuffer_font': must not be empty (expected auto, none, or a .ttf/.otf font name/path)"
                    .to_string(),
            );
        }
    }
    if let Some(ref nfw) = s.nerd_font_width {
        let norm = nfw.trim().to_ascii_lowercase();
        if !matches!(norm.as_str(), "auto" | "fixed" | "1" | "2") {
            errors.push(format!(
                "'settings.nerd_font_width': invalid mode '{}' (expected auto|fixed|1|2)",
                nfw
            ));
        }
    }
    if let Some(ref bg) = s.background {
        let wp = bg.to_config();
        if !wp.opacity.is_finite() || !(0.0..=1.0).contains(&wp.opacity) {
            errors.push(format!(
                "'settings.background.opacity' must be 0.0..=1.0, got {}",
                wp.opacity
            ));
        }
        let sc = wp.scaling.trim().to_ascii_lowercase();
        if !VALID_WALLPAPER_SCALINGS.contains(&sc.as_str()) {
            errors.push(format!(
                "'settings.background.scaling': unknown scaling '{}'",
                wp.scaling
            ));
        }
        if wp.clustering > 128 {
            errors.push(format!(
                "'settings.background.clustering' must be 0..=128, got {}",
                wp.clustering
            ));
        }
        if wp.quantization == 0 {
            errors.push("'settings.background.quantization' must be >= 1".to_string());
        }
        if let Some(ref mode) = wp.mode {
            let m = mode.trim().to_ascii_lowercase();
            if !VALID_WALLPAPER_MODES.contains(&m.as_str()) {
                errors.push(format!(
                    "'settings.background.mode': unknown mode '{}'",
                    mode
                ));
            }
        }
        if let Some(ref renderer) = wp.renderer {
            let r = renderer.trim().to_ascii_lowercase();
            if !VALID_WALLPAPER_RENDERERS.contains(&r.as_str()) {
                errors.push(format!(
                    "'settings.background.renderer': unknown renderer '{}' (expected pixel, ansi, or auto)",
                    renderer
                ));
            }
        }
    }
    if let Some(ref plugins) = s.plugins {
        if let Some(map) = plugins.as_object() {
            if let Some(t) = map.get("type").and_then(|v| v.as_str()) {
                let norm = t.trim().to_ascii_lowercase();
                if !matches!(norm.as_str(), "list" | "table") {
                    errors.push(format!(
                        "'settings.plugins.type': expected 'list' or 'table', got '{}'",
                        t
                    ));
                }
            }
            for count_key in ["entries", "columns"] {
                if let Some(val) = map.get(count_key) {
                    if !val.as_u64().is_some_and(|n| n >= 1) {
                        errors.push(format!(
                            "'settings.plugins.{}' must be an integer >= 1",
                            count_key
                        ));
                    }
                }
            }
        } else {
            errors.push("'settings.plugins' must be a YAML mapping".to_string());
        }
    }

    if !errors.is_empty() {
        println!(
            "\n[ERROR] Found {} config validation issue(s):\n",
            errors.len()
        );
        for e in &errors {
            println!("  - {}", e);
        }
        return false;
    }

    println!("SUCCESS: Configuration file is valid!");
    true
}

/// Validates a `bashmenu.mnu` menu schema file, recursively checking items and submenus.
fn validate_menu_file(path: &Path) -> bool {
    println!("Validating menu file {}...", path.display());
    let menu = match load_menu(path) {
        Ok(m) => m,
        Err(e) => {
            println!("\n[ERROR] Menu File is Malformed: {}", e);
            return false;
        }
    };

    let mut errors = Vec::new();
    let valid_types: HashSet<&str> = VALID_OPTION_TYPES.iter().copied().collect();

    if menu.items.is_empty() {
        errors.push("Menu definition has no items".to_string());
    }

    /// Recursively checks each menu item for type validity and submenu structure.
    fn check_items(
        items: &[bashmenu_core::MenuItem],
        path_prefix: &str,
        valid_types: &HashSet<&str>,
        errors: &mut Vec<String>,
    ) {
        for (idx, item) in items.iter().enumerate() {
            let item_path = format!("{}[{}]", path_prefix, idx);
            if item.is_divider() {
                continue;
            }

            // Check item type and type-specific required fields
            match &item.r#type {
                bashmenu_core::MenuItemType::Other(s) => {
                    if !valid_types.contains(s.as_str()) {
                        errors.push(format!(
                            "'{}.{}': Unknown option type '{}'",
                            item_path, item.label, s
                        ));
                    } else if s == "inject_block" {
                        let has_tmpl = item
                            .extra
                            .get("template")
                            .and_then(|v| v.as_str())
                            .is_some_and(|v| !v.trim().is_empty());
                        let has_target = item
                            .extra
                            .get("target")
                            .and_then(|v| v.as_str())
                            .is_some_and(|v| !v.trim().is_empty());
                        if !has_tmpl || !has_target {
                            errors.push(format!(
                                "'{}.{}': inject_block requires non-empty 'template' and 'target'",
                                item_path, item.label
                            ));
                        }
                    }
                }
                bashmenu_core::MenuItemType::Radio => {
                    if !item.extra.contains_key("key") && item.action.is_none() {
                        errors.push(format!(
                            "'{}.{}': Radio item requires a 'key' property",
                            item_path, item.label
                        ));
                    }
                }
                bashmenu_core::MenuItemType::Submenu => {
                    if let Some(sub) = &item.submenu {
                        check_items(
                            &sub.items,
                            &format!("{}.submenu", item_path),
                            valid_types,
                            errors,
                        );
                    } else {
                        errors.push(format!(
                            "'{}.{}': Submenu item is missing a 'submenu' block",
                            item_path, item.label
                        ));
                    }
                }
                _ => {}
            }

            if let Some(mode_val) = item.extra.get("execution_mode") {
                let valid = mode_val.as_str().is_some_and(|m| {
                    matches!(
                        m.trim().to_ascii_lowercase().as_str(),
                        "console" | "streaming" | "interactive" | "kitty_console"
                    )
                });
                if !valid {
                    errors.push(format!(
                        "'{}.{}': Invalid execution_mode (expected console|streaming|interactive|kitty_console)",
                        item_path, item.label
                    ));
                }
            }
            if let Some(pct_val) = item.extra.get("window_percent") {
                let valid = pct_val.as_u64().is_some_and(|p| (20..=100).contains(&p));
                if !valid {
                    errors.push(format!(
                        "'{}.{}': 'window_percent' must be an integer between 20 and 100",
                        item_path, item.label
                    ));
                }
            }
            if let Some(ts) = item.tabstop {
                if ts == 0 || ts > 16 {
                    errors.push(format!(
                        "'{}.{}': 'tabstop' must be between 1 and 16, got {}",
                        item_path, item.label, ts
                    ));
                }
            }
        }
    }

    check_items(&menu.items, "items", &valid_types, &mut errors);

    if !errors.is_empty() {
        println!(
            "\n[ERROR] Found {} menu validation issue(s):\n",
            errors.len()
        );
        for e in &errors {
            println!("  - {}", e);
        }
        return false;
    }

    println!("SUCCESS: Menu file is valid!");
    true
}

/// Validates a `shortcuts.yml` keyboard shortcut definitions file.
fn validate_shortcuts_file(path: &Path) -> bool {
    println!("Validating shortcuts file {}...", path.display());
    let cfg = match load_shortcuts(path) {
        Ok(c) => c,
        Err(e) => {
            println!(
                "[ERROR] Shortcuts schema error in '{}': {}",
                path.display(),
                e
            );
            return false;
        }
    };

    let mut errors = Vec::new();
    if let Err(err) = validate_key_spec(&cfg.leader_key, true) {
        errors.push(format!("Invalid leader_key '{}': {}", cfg.leader_key, err));
    }

    let mut seen_keys = HashSet::new();
    for (idx, entry) in cfg.shortcuts.iter().enumerate() {
        let loc = format!("shortcuts[{}] ('{}')", idx, entry.resolved_description());
        if entry.description.trim().is_empty() && entry.builtin_macro().is_none() {
            errors.push(format!("{}: 'description' must not be empty.", loc));
        }
        match validate_key_spec(&entry.key, false) {
            Ok(norm) => {
                if entry.enabled && !seen_keys.insert(norm.clone()) {
                    errors.push(format!("{}: Duplicate active key binding '{}'.", loc, norm));
                }
            }
            Err(err) => {
                errors.push(format!("{}: Invalid key '{}': {}", loc, entry.key, err));
            }
        }
        if let Some(pct) = entry.window_percent {
            if !(20..=100).contains(&pct) {
                errors.push(format!(
                    "{}: 'window_percent' ({}) must be between 20 and 100.",
                    loc, pct
                ));
            }
        }
    }

    if !errors.is_empty() {
        println!(
            "\n[ERROR] Found {} shortcuts validation issue(s):\n",
            errors.len()
        );
        for e in &errors {
            println!("  - {}", e);
        }
        return false;
    }

    println!(
        "SUCCESS: Shortcuts file is valid ({} shortcut(s), leader_key: '{}')!",
        cfg.shortcuts.len(),
        cfg.leader_key
    );
    true
}

/// Validates a locale string table YAML against the canonical English schema and variable placeholders.
fn validate_locale_file(path: &Path) -> bool {
    println!("Validating locale string table: {}...", path.display());
    let content = match fs::read_to_string(path) {
        Ok(c) => c,
        Err(e) => {
            println!("\n[ERROR] Could not read file '{}': {}", path.display(), e);
            return false;
        }
    };

    let target_map = match parse_and_flatten_yaml(&content) {
        Ok(m) => m,
        Err(e) => {
            println!(
                "\n[ERROR] YAML Syntax Error in '{}':\n{}",
                path.display(),
                e
            );
            return false;
        }
    };

    let catalog = LocaleCatalog::new();
    let default_map = catalog.default_strings();

    let mut missing_keys: Vec<&String> = Vec::new();
    let mut variable_mismatches: Vec<String> = Vec::new();

    let extract_vars = |s: &str| -> HashSet<String> {
        let mut vars = HashSet::new();
        let mut chars = s.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '{' {
                let mut var_name = String::new();
                for inner in chars.by_ref() {
                    if inner == '}' {
                        if !var_name.is_empty() {
                            vars.insert(var_name);
                        }
                        break;
                    }
                    var_name.push(inner);
                }
            }
        }
        vars
    };

    for (key, default_val) in default_map {
        if let Some(target_val) = target_map.get(key) {
            let def_vars = extract_vars(default_val);
            let target_vars = extract_vars(target_val);
            if def_vars != target_vars {
                variable_mismatches.push(format!(
                    "Key '{}': expected placeholder variables {:?}, found {:?}",
                    key, def_vars, target_vars
                ));
            }
        } else {
            missing_keys.push(key);
        }
    }

    missing_keys.sort();
    variable_mismatches.sort();

    let mut passed = true;
    if !missing_keys.is_empty() {
        println!(
            "\n[ERROR] Locale file '{}' is missing {} canonical key(s):",
            path.display(),
            missing_keys.len()
        );
        for k in &missing_keys {
            println!("  - {}", k);
        }
        passed = false;
    }

    if !variable_mismatches.is_empty() {
        println!(
            "\n[ERROR] Locale file '{}' has {} variable interpolation mismatch(es):",
            path.display(),
            variable_mismatches.len()
        );
        for mismatch in &variable_mismatches {
            println!("  - {}", mismatch);
        }
        passed = false;
    }

    let extra_keys: Vec<&String> = target_map
        .keys()
        .filter(|k| !default_map.contains_key(*k))
        .collect();
    if !extra_keys.is_empty() {
        println!(
            "\n[WARNING] Locale file '{}' defines {} unknown key(s) not in canonical en_us.yml:",
            path.display(),
            extra_keys.len()
        );
        for k in extra_keys {
            println!("  + {}", k);
        }
    }

    if passed {
        println!(
            "SUCCESS: '{}' is a valid locale string table with 100% key parity ({} keys validated)!",
            path.display(),
            target_map.len()
        );
    }

    passed
}

/// Validates a single folder-based Markdown notebook directory (and recurses
/// into any nested subfolders, skipping hidden dotfiles and `attachments/`).
fn validate_notebook_dir_recursive(
    path: &Path,
    prefix: &str,
    seen_ids: &mut HashSet<String>,
    errors: &mut Vec<String>,
    total_notes: &mut usize,
    total_folders: &mut usize,
) {
    let nb = match load_notebook(path) {
        Ok(n) => n,
        Err(e) => {
            let loc = if prefix.is_empty() {
                path.display().to_string()
            } else {
                prefix.to_string()
            };
            errors.push(format!("'{}': malformed notebook ({})", loc, e));
            return;
        }
    };

    if nb.meta.title.trim().is_empty() {
        let meta_loc = if prefix.is_empty() {
            ".notebook.yml".to_string()
        } else {
            format!("{}/.notebook.yml", prefix)
        };
        errors.push(format!("'{}': 'title' cannot be empty", meta_loc));
    }
    let mut seen_live_titles = HashSet::new();
    for (idx, note) in nb.notes.iter().enumerate() {
        let label = note.filename.as_deref().unwrap_or("note");
        let loc = if prefix.is_empty() {
            label.to_string()
        } else {
            format!("{}/{}", prefix, label)
        };
        if let Some(ref fm_err) = note.frontmatter_error {
            errors.push(format!("'{}': {}", loc, fm_err));
        }
        if note.title.trim().is_empty() {
            errors.push(format!("'{}' (#{}): note title cannot be empty", loc, idx));
        } else if note.deleted_at.is_none() && !seen_live_titles.insert(note.title.clone()) {
            errors.push(format!(
                "'{}': duplicate live note title '{}'",
                loc, note.title
            ));
        }
        if let Some(ref id) = note.id {
            if !seen_ids.insert(id.clone()) {
                errors.push(format!("'{}': duplicate note id '{}'", loc, id));
            }
        }
    }
    *total_notes += get_notes(&nb).len();
    *total_folders += 1;

    if let Ok(subfolders) = bashmenu_core::list_notebook_subfolders(path) {
        for sf in subfolders {
            if let Ok(meta) = fs::symlink_metadata(&sf.path) {
                if meta.file_type().is_symlink() {
                    continue;
                }
            }
            let child_prefix = if prefix.is_empty() {
                sf.dir_name.clone()
            } else {
                format!("{}/{}", prefix, sf.dir_name)
            };
            validate_notebook_dir_recursive(
                &sf.path,
                &child_prefix,
                seen_ids,
                errors,
                total_notes,
                total_folders,
            );
        }
    }
}

/// Validates a folder-based Markdown notebook directory (or notebooks root
/// directory containing notebook subfolders) recursively.
fn validate_notebook_file(path: &Path) -> bool {
    println!("Validating notebook directory {}...", path.display());
    if !path.is_dir() {
        println!(
            "\n[ERROR] Expected a folder-based notebook directory, found a file: {}",
            path.display()
        );
        return false;
    }

    let has_meta = path.join(bashmenu_core::NOTEBOOK_META_FILE).is_file();
    let subfolders = bashmenu_core::list_notebook_subfolders(path).unwrap_or_default();
    let has_top_md = fs::read_dir(path)
        .ok()
        .map(|rd| {
            rd.flatten().any(|e| {
                let p = e.path();
                p.is_file()
                    && e.file_name()
                        .to_str()
                        .map(|n| !n.starts_with('.') && n.to_ascii_lowercase().ends_with(".md"))
                        .unwrap_or(false)
            })
        })
        .unwrap_or(false);

    let mut seen_ids = HashSet::new();
    let mut errors = Vec::new();
    let mut total_notes = 0usize;
    let mut total_folders = 0usize;

    if !has_meta && !has_top_md && !subfolders.is_empty() {
        // Notebooks root directory (e.g. defaults/notebooks or ~/.config/bashmenu/notebooks)
        for sf in &subfolders {
            if let Ok(meta) = fs::symlink_metadata(&sf.path) {
                if meta.file_type().is_symlink() {
                    continue;
                }
            }
            validate_notebook_dir_recursive(
                &sf.path,
                &sf.dir_name,
                &mut seen_ids,
                &mut errors,
                &mut total_notes,
                &mut total_folders,
            );
        }
    } else {
        validate_notebook_dir_recursive(
            path,
            "",
            &mut seen_ids,
            &mut errors,
            &mut total_notes,
            &mut total_folders,
        );
    }

    if !errors.is_empty() {
        println!(
            "\n[ERROR] Found {} notebook validation issue(s):\n",
            errors.len()
        );
        for e in &errors {
            println!("  - {}", e);
        }
        return false;
    }

    println!(
        "SUCCESS: Notebook is valid ({} note(s) across {} folder(s))!",
        total_notes, total_folders
    );
    true
}

/// Validates a `cheat.yml` configuration file for the required `dir:` key.
fn validate_cheat_file(path: &Path) -> bool {
    println!("Validating cheat config {}...", path.display());
    let content = match fs::read_to_string(path) {
        Ok(c) => c,
        Err(e) => {
            println!("\n[ERROR] Could not read file '{}': {}", path.display(), e);
            return false;
        }
    };
    let val: serde_json::Value = match serde_saphyr::from_str(&content) {
        Ok(v) => v,
        Err(e) => {
            println!(
                "\n[ERROR] YAML Syntax Error in '{}':\n{}",
                path.display(),
                e
            );
            return false;
        }
    };

    let Some(map) = val.as_object() else {
        println!(
            "\n[ERROR] '{}' must be a YAML mapping containing 'dir'",
            path.display()
        );
        return false;
    };
    match map.get("dir").and_then(|v| v.as_str()) {
        Some(dir) if !dir.trim().is_empty() => {
            println!("SUCCESS: Cheat config is valid (dir: '{}')!", dir.trim());
            true
        }
        _ => {
            println!(
                "\n[ERROR] '{}': Missing or empty required string key 'dir'",
                path.display()
            );
            false
        }
    }
}

/// Validates an HTML layout template (`layouts/*.html`) across all supported
/// BashMenu layout families (menu, note, menuedit shell, and menuedit
/// inspector).
fn validate_layout_file(path: &Path) -> bool {
    println!("Validating layout HTML {}...", path.display());
    let content = match fs::read_to_string(path) {
        Ok(c) => c,
        Err(e) => {
            println!("\n[ERROR] Could not read file '{}': {}", path.display(), e);
            return false;
        }
    };
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("layout");
    if let Ok(tpl) = bashmenu_tui::validate_menu_layout_html(name, &content) {
        println!(
            "SUCCESS: Menu layout '{}' is valid ({} section(s))!",
            tpl.name,
            tpl.body.sections.len()
        );
        return true;
    }
    if let Ok(tpl) = bashmenu_tui::validate_note_layout_html(name, &content) {
        println!(
            "SUCCESS: Note layout '{}' is valid ({} section(s))!",
            tpl.name,
            tpl.body.sections.len()
        );
        return true;
    }
    if let Ok(tpl) = bashmenu_tui::validate_menuedit_layout_html(name, &content) {
        println!(
            "SUCCESS: MenuEdit layout '{}' is valid ({} section(s))!",
            tpl.name,
            tpl.body.sections.len()
        );
        return true;
    }
    if let Ok(tpl) = bashmenu_tui::validate_menuedit_inspector_layout_html(name, &content) {
        println!(
            "SUCCESS: MenuEdit inspector layout '{}' is valid ({} section(s))!",
            tpl.name,
            tpl.body.sections.len()
        );
        return true;
    }
    if let Ok(tpl) = bashmenu_tui::validate_shortcutedit_layout_html(name, &content) {
        println!(
            "SUCCESS: ShortcutEdit layout '{}' is valid ({} section(s))!",
            tpl.name,
            tpl.body.sections.len()
        );
        return true;
    }
    if let Ok(tpl) = bashmenu_tui::validate_bashedit_layout_html(name, &content) {
        println!(
            "SUCCESS: BashEdit layout '{}' is valid ({} section(s))!",
            tpl.name,
            tpl.body.sections.len()
        );
        return true;
    }
    if let Ok(tpl) = bashmenu_tui::validate_themeedit_layout_html(name, &content) {
        println!(
            "SUCCESS: ThemeEdit layout '{}' is valid ({} section(s))!",
            tpl.name,
            tpl.body.sections.len()
        );
        return true;
    }
    for kind in bashmenu_tui::ModalLayoutKind::ALL {
        if let Ok(tpl) = bashmenu_tui::validate_modal_layout_kind(kind, name, &content) {
            println!(
                "SUCCESS: {} layout '{}' is valid ({} section(s))!",
                kind.display_name(),
                tpl.name,
                tpl.body.sections.len()
            );
            return true;
        }
    }
    match bashmenu_tui::validate_menu_layout_html(name, &content) {
        Ok(_) => true,
        Err(e) => {
            println!("\n[ERROR] Invalid layout HTML '{}': {}", path.display(), e);
            false
        }
    }
}

/// Builds the localized `clap::Command` for `ymlcheck`.
fn build_cli_command() -> clap::Command {
    use bashmenu_core::t;
    use clap::CommandFactory;
    Cli::command()
        .about(t!("cli.ymlcheck.about"))
        .help_template(t!("cli.help_template"))
        .disable_help_flag(true)
        .disable_version_flag(true)
        .mut_arg("files", |a| a.help(t!("cli.ymlcheck.files")))
        .mut_arg("themes", |a| a.help(t!("cli.ymlcheck.themes")))
        .mut_arg("config", |a| a.help(t!("cli.ymlcheck.config")))
        .mut_arg("menu", |a| a.help(t!("cli.ymlcheck.menu")))
        .mut_arg("shortcuts", |a| a.help(t!("cli.ymlcheck.shortcuts")))
        .mut_arg("notebook", |a| a.help(t!("cli.ymlcheck.notebook")))
        .mut_arg("cheat", |a| a.help(t!("cli.ymlcheck.cheat")))
        .mut_arg("layout", |a| a.help(t!("cli.ymlcheck.layout")))
        .mut_arg("imh", |a| a.help(t!("cli.ymlcheck.imh")))
        .mut_arg("no_lint_scripts", |a| {
            a.help(t!("cli.ymlcheck.no_lint_scripts"))
        })
        .mut_arg("allow_perl_check", |a| {
            a.help(t!("cli.ymlcheck.allow_perl_check"))
        })
        .mut_arg("locale", |a| a.help(t!("cli.ymlcheck.locale")))
        .mut_arg("yaml", |a| a.help(t!("cli.ymlcheck.yaml")))
        .arg(
            clap::Arg::new("help")
                .short('h')
                .long("help")
                .action(clap::ArgAction::Help)
                .help(t!("cli.common.help")),
        )
        .arg(
            clap::Arg::new("version")
                .short('V')
                .long("version")
                .action(clap::ArgAction::Version)
                .help(t!("cli.common.version")),
        )
}

/// CLI entrypoint for `ymlcheck`.
fn main() {
    bashmenu_core::preinit_locale_from_args(false);
    let cfg_path = bashmenu_core::resolve_app_path("bashmenu.yml");
    let cfg_locale = bashmenu_core::load_config(&cfg_path)
        .ok()
        .and_then(|c| c.settings.locale);
    bashmenu_core::init_locale_from_env(None, cfg_locale.as_deref());

    let matches = build_cli_command().get_matches();
    let cli =
        <Cli as clap::FromArgMatches>::from_arg_matches(&matches).unwrap_or_else(|e| e.exit());

    let imh_opts = imh::ImhLintOptions {
        lint_scripts: !cli.no_lint_scripts,
        allow_perl_check: cli.allow_perl_check,
    };

    let mut all_passed = true;
    for file in &cli.files {
        if !file.exists() {
            println!("[ERROR] File not found: '{}'", file.display());
            all_passed = false;
            continue;
        }

        let passed = if cli.themes {
            validate_theme_file(file)
        } else if cli.config {
            validate_config_file(file)
        } else if cli.menu {
            validate_menu_file(file)
        } else if cli.shortcuts {
            validate_shortcuts_file(file)
        } else if cli.notebook {
            validate_notebook_file(file)
        } else if cli.cheat {
            validate_cheat_file(file)
        } else if cli.layout {
            validate_layout_file(file)
        } else if cli.imh {
            imh::validate_imh_file(file, imh_opts)
        } else if cli.locale {
            validate_locale_file(file)
        } else if !cli.yaml
            && fs::read_to_string(file)
                .ok()
                .is_some_and(|content| imh::is_imh_file(file, &content))
        {
            imh::validate_imh_file(file, imh_opts)
        } else {
            validate_yaml_syntax(file)
        };

        if !passed {
            all_passed = false;
        }
    }

    if !all_passed {
        process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_valid_option_types_contains_toast_and_inject_block() {
        assert!(
            VALID_OPTION_TYPES.contains(&"toast"),
            "VALID_OPTION_TYPES must contain toast"
        );
        assert!(
            VALID_OPTION_TYPES.contains(&"inject_block"),
            "VALID_OPTION_TYPES must contain inject_block"
        );
        assert!(
            VALID_OPTION_TYPES.contains(&"message"),
            "VALID_OPTION_TYPES must contain message"
        );
    }

    #[test]
    fn test_validate_menu_schema_with_toast_and_inject_block() {
        let raw_yaml = r#"
title: Test Menu
items:
  - label: Show Toast
    type: toast
    message: "Operation completed successfully"
  - label: Setup Environment
    type: inject_block
    template: "{templates_dir}/env.tmpl"
    target: "~/.bashrc"
    block_id: "my_env"
"#;
        let menu: bashmenu_core::MenuSchema =
            serde_saphyr::from_str(raw_yaml).expect("Must parse test menu");
        let valid_types: std::collections::HashSet<&str> =
            VALID_OPTION_TYPES.iter().copied().collect();
        let mut errors = Vec::new();

        for (idx, item) in menu.items.iter().enumerate() {
            if let bashmenu_core::MenuItemType::Other(ref s) = item.r#type {
                if !valid_types.contains(s.as_str()) {
                    errors.push(format!("Unknown option type: {s} at index {idx}"));
                }
            }
        }
        assert!(
            errors.is_empty(),
            "Validation must pass without unknown option type errors: {:?}",
            errors
        );
    }

    #[test]
    fn test_validate_config_menu_notebook_cheat_and_layout() {
        let dir = std::env::temp_dir().join(format!("ymlcheck_ext_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let bad_cfg = dir.join("bad_cfg.yml");
        fs::write(
            &bad_cfg,
            "theme: dracula\nsettings:\n  transition: bogus_fx\n  marquee_speed: warp9\n",
        )
        .unwrap();
        assert!(!validate_config_file(&bad_cfg));

        let good_cfg = dir.join("good_cfg.yml");
        fs::write(
            &good_cfg,
            "theme: dracula\nsettings:\n  transition: blinds\n  marquee_speed: normal\n  framebuffer: auto\n",
        )
        .unwrap();
        assert!(validate_config_file(&good_cfg));

        let bad_mnu = dir.join("bad.mnu");
        fs::write(
            &bad_mnu,
            "title: T\nitems:\n  - Bad:\n      type: command\n      action: ls\n      execution_mode: bogus\n      window_percent: 5\n",
        )
        .unwrap();
        assert!(!validate_menu_file(&bad_mnu));

        let nb_root = dir.join("notebooks");
        let good_nb = nb_root.join("Notes");
        let nested_sub = good_nb.join("Work");
        fs::create_dir_all(&nested_sub).unwrap();
        fs::write(
            good_nb.join(".notebook.yml"),
            "title: Notes\nformat: markdown\nsort: alpha\n",
        )
        .unwrap();
        fs::write(
            good_nb.join("hi.md"),
            "---\nid: 11111111-1111-4111-8111-111111111111\ntitle: Hi\ncreated: 2026-01-01T00:00:00Z\nmodified: 2026-01-01T00:00:00Z\n---\n\nhello\n",
        )
        .unwrap();
        fs::write(
            nested_sub.join("sub.md"),
            "---\nid: 22222222-2222-4222-8222-222222222222\ntitle: Sub\ncreated: 2026-01-01T00:00:00Z\nmodified: 2026-01-01T00:00:00Z\n---\n\nnested\n",
        )
        .unwrap();
        assert!(validate_notebook_file(&good_nb));
        assert!(validate_notebook_file(&nb_root));
        // Malformed frontmatter in nested subfolder must fail recursive validation
        fs::write(
            nested_sub.join("broken.md"),
            "---\ntitle: [unclosed\n---\nbody\n",
        )
        .unwrap();
        assert!(!validate_notebook_file(&nb_root));

        let bad_cheat = dir.join("bad_cheat.yml");
        fs::write(&bad_cheat, "dir: \"\"\n").unwrap();
        assert!(!validate_cheat_file(&bad_cheat));

        let good_cheat = dir.join("good_cheat.yml");
        fs::write(&good_cheat, "dir: ~/cheat\n").unwrap();
        assert!(validate_cheat_file(&good_cheat));

        let bad_html = dir.join("bad.html");
        fs::write(&bad_html, "<html><body><p>Not a layout</p></body></html>").unwrap();
        assert!(!validate_layout_file(&bad_html));

        let good_html = dir.join("good.html");
        fs::write(&good_html, bashmenu_tui::BUILTIN_DEFAULT_MENU_LAYOUT).unwrap();
        assert!(validate_layout_file(&good_html));

        let _ = fs::remove_dir_all(&dir);
    }
}

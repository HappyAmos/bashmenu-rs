//! Declarative HTML-template TUI layout engine.
//!
//! Compiles lightweight semantic HTML layout documents (using
//! `bashmenu_core::tokenize_html`, with no CSS engine or external crates) into
//! reusable [`LayoutTemplate`] ASTs, solves 2D Ratatui `Rect` constraints with
//! LTR/RTL mirroring, and records screen-space [`HitMap`] targets for mouse
//! interaction.

pub mod ast;
pub mod hit_map;
pub mod parser;
pub mod solver;

pub use ast::{
    BodyDef, BorderSpec, CellDef, GutterLayoutMode, HrDef, LayoutTemplate, OverflowMode, Padding,
    RowTemplate, ScrollMode, SectionDef, SectionKind, SizeSpec,
};
pub use hit_map::{HitMap, HitTarget};
pub use parser::{
    load_default_menu_layout, load_layout_with_fallback, parse_layout_template,
    validate_menu_layout_html, LayoutParseError, BUILTIN_DEFAULT_MENU_LAYOUT,
};
pub use solver::{
    solve_inner_rect, solve_row_cells, solve_vertical_sections, solve_window_rect, CellEval,
    SectionEval,
};

use crate::style::ResolvedThemeStyles;
use ratatui::style::Style;
use std::path::{Path, PathBuf};

/// Resolves a named layout theme token (e.g. `"text"`, `"highlight"`,
/// `"help_text"`, `"gutter"`, `"divider"`, `"plugin"`) against
/// [`ResolvedThemeStyles`].
pub fn resolve_layout_token(styles: &ResolvedThemeStyles, token: Option<&str>) -> Style {
    match token.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
        Some("highlight") | Some("highlight_text") | Some("selected") => styles.highlight,
        Some("title") => styles.title,
        Some("border") => Style::default().fg(styles.border).bg(styles.background),
        Some("inner_border") => Style::default()
            .fg(styles.inner_border)
            .bg(styles.background),
        Some("divider") => styles.divider,
        Some("accent") => styles.accent,
        Some("selection") => styles.selection,
        Some("selected_tab") | Some("selected_tab_text") => styles.selected_tab,
        Some("unselected_tab") => styles.unselected_tab,
        Some("input_box") | Some("input_box_text") => styles.input_box,
        Some("input_box_unfocused") | Some("input_box_unfocused_text") => {
            styles.input_box_unfocused
        }
        Some("line_numbers") => styles.line_numbers,
        Some("whitespace") => styles.whitespace,
        Some("shortcut_key") => styles.shortcut_key,
        Some("key_color") => styles.key_color,
        Some("help_text") => styles.help_text,
        Some("plugin") => styles.plugin,
        Some("gutter") | Some("status_text") => styles.gutter,
        Some("footer") => styles.footer,
        Some("window_close_button") => styles.window_close_button,
        Some("scrollbar") => styles.scrollbar,
        Some("shadow") => styles.shadow,
        Some("modal_yes_button") => styles.modal_yes_button,
        Some("modal_no_button") => styles.modal_no_button,
        Some("modal_cancel_button") => styles.modal_cancel_button,
        Some("background") => Style::default().bg(styles.background),
        _ => styles.text,
    }
}

/// Discovers and loads a named `.html` layout file from user or repository
/// `layouts/` directories, falling back to the compiled-in default menu layout
/// on missing files or parse errors.
///
/// Search order:
/// 1. `<user_config_dir>/layouts/<name>.html` (or `<name>` if it already ends
///    with `.html`)
/// 2. `<defaults_dir>/layouts/<name>.html`
/// 3. Compiled-in `defaults/layouts/menu.html`
pub fn load_named_menu_layout(
    layout_name: Option<&str>,
    user_config_dir: Option<&Path>,
    defaults_dir: Option<&Path>,
) -> (LayoutTemplate, Option<String>) {
    let raw_name = layout_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("menu");

    let file_name = if raw_name.ends_with(".html") {
        raw_name.to_string()
    } else {
        format!("{raw_name}.html")
    };

    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(user_dir) = user_config_dir {
        candidates.push(user_dir.join("layouts").join(&file_name));
    }
    if let Some(def_dir) = defaults_dir {
        candidates.push(def_dir.join("layouts").join(&file_name));
    }

    for path in candidates {
        if path.is_file() {
            match std::fs::read_to_string(&path) {
                Ok(src) => return load_layout_with_fallback(raw_name, Some(&src)),
                Err(err) => {
                    return (
                        load_default_menu_layout(),
                        Some(format!(
                            "Could not read layout '{}': {err}; fell back to built-in default",
                            path.display()
                        )),
                    );
                }
            }
        }
    }

    if raw_name.eq_ignore_ascii_case("menu") || raw_name.eq_ignore_ascii_case("menu.html") {
        (load_default_menu_layout(), None)
    } else {
        (
            load_default_menu_layout(),
            Some(format!(
                "Layout '{raw_name}' not found; fell back to built-in default"
            )),
        )
    }
}

/// Scans `layouts/` directories for `.html` files, runs the cursory layout
/// linter ([`validate_menu_layout_html`]) on each candidate, and returns a
/// deduplicated, alphabetically sorted list of valid layout names (without the
/// `.html` extension).
///
/// Any non-layout or malformed `.html` file is silently excluded. Always
/// includes `"menu"` (the compiled-in default layout).
pub fn discover_valid_menu_layouts(
    user_config_dir: Option<&Path>,
    defaults_dir: Option<&Path>,
) -> Vec<String> {
    let mut found = std::collections::BTreeSet::new();
    found.insert("menu".to_string());

    let dirs: Vec<PathBuf> = [user_config_dir, defaults_dir]
        .into_iter()
        .flatten()
        .map(|d| d.join("layouts"))
        .collect();

    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let is_html = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("html"));
            if !is_html {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let trimmed = stem.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(src) = std::fs::read_to_string(&path) {
                if validate_menu_layout_html(trimmed, &src).is_ok() {
                    found.insert(trimmed.to_string());
                }
            }
        }
    }

    found.into_iter().collect()
}

/// Builds a shared HTML layout picker [`crate::RadioModal`] populated with
/// `"[ default ] (inherit)"` at index 0 followed by all valid discovered
/// layouts under `user_config_dir` / `defaults_dir`.
pub fn build_layout_picker_modal(
    title: impl Into<String>,
    prompt: impl Into<String>,
    current_layout: Option<&str>,
    user_config_dir: Option<&Path>,
    defaults_dir: Option<&Path>,
) -> crate::RadioModal {
    let layouts = discover_valid_menu_layouts(user_config_dir, defaults_dir);
    let mut options = Vec::with_capacity(layouts.len() + 1);
    options.push((String::new(), "[ default ] (inherit)".to_string()));
    for name in layouts {
        options.push((name.clone(), name));
    }
    let current_val = current_layout
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("");
    crate::RadioModal::new(title, prompt, options, current_val)
}

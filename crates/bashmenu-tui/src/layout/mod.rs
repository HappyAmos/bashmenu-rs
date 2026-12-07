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
    ActiveTagPosition, BodyDef, BorderSpec, CellDef, GutterLayoutMode, HrDef, LayoutTemplate,
    MenuSlotKind, OverflowMode, Padding, RowTemplate, ScrollMode, SectionBorder, SectionDef,
    SectionKind, SizeSpec,
};
pub use hit_map::{HitMap, HitTarget};
pub use parser::{
    load_default_menu_layout, load_default_note_layout, load_layout_with_fallback,
    load_note_layout_with_fallback, parse_layout_template, validate_menu_layout_html,
    validate_note_layout_html, LayoutParseError, BUILTIN_DEFAULT_MENU_LAYOUT,
    BUILTIN_DEFAULT_NOTE_LAYOUT,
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
        Some("column_ruler") => styles.column_ruler,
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

/// Discovers and loads a named `.html` note layout file from the active
/// `layouts/` directory, falling back strictly to the compiled-in default
/// `note-layout.html` on missing files or parse errors.
pub fn load_named_note_layout(
    layout_name: Option<&str>,
    user_config_dir: Option<&Path>,
    defaults_dir: Option<&Path>,
) -> (LayoutTemplate, Option<String>) {
    let raw_name = layout_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("note-layout");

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
                Ok(src) => return load_note_layout_with_fallback(raw_name, Some(&src)),
                Err(err) => {
                    return (
                        load_default_note_layout(),
                        Some(format!(
                            "Could not read note layout '{}': {err}; fell back to built-in default",
                            path.display()
                        )),
                    );
                }
            }
        }
    }

    if raw_name.eq_ignore_ascii_case("note-layout")
        || raw_name.eq_ignore_ascii_case("note-layout.html")
    {
        (load_default_note_layout(), None)
    } else {
        (
            load_default_note_layout(),
            Some(format!(
                "Note layout '{raw_name}' not found; fell back to built-in default"
            )),
        )
    }
}

/// Scans `layouts/` directories for `.html` files matching
/// [`validate_note_layout_html`] and returns a deduplicated, sorted list of
/// valid note layout names (always including `"note-layout"`).
pub fn discover_valid_note_layouts(
    user_config_dir: Option<&Path>,
    defaults_dir: Option<&Path>,
) -> Vec<String> {
    let mut found = std::collections::BTreeSet::new();
    found.insert("note-layout".to_string());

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
                if validate_note_layout_html(trimmed, &src).is_ok() {
                    found.insert(trimmed.to_string());
                }
            }
        }
    }

    found.into_iter().collect()
}

/// Builds a shared HTML note layout picker [`crate::RadioModal`] populated with
/// `"[ default ] (inherit)"` at index 0 followed by all valid discovered note
/// layouts.
pub fn build_note_layout_picker_modal(
    title: impl Into<String>,
    prompt: impl Into<String>,
    current_layout: Option<&str>,
    user_config_dir: Option<&Path>,
    defaults_dir: Option<&Path>,
) -> crate::RadioModal {
    let layouts = discover_valid_note_layouts(user_config_dir, defaults_dir);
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

/// Solved screen-space regions for a note modal (`NoteViewerModal` or
/// `NoteEditorModal`) computed from a compiled [`LayoutTemplate`].
#[derive(Debug, Clone)]
pub struct NoteLayoutGeometry {
    /// Outer modal dialog width (columns).
    pub dialog_w: u16,
    /// Outer modal dialog height (rows).
    pub dialog_h: u16,
    /// Optional metadata header band (`<tbody id="header">`).
    pub header_rect: Option<ratatui::layout::Rect>,
    /// Primary scrollable content viewport (`<tbody id="content">`).
    pub content_rect: ratatui::layout::Rect,
    /// Optional horizontal divider row (`<tbody id="divider">`).
    pub divider_rect: Option<ratatui::layout::Rect>,
    /// Optional clickable action footer band (`<tbody id="footer">`).
    pub footer_rect: Option<ratatui::layout::Rect>,
    /// Optional theme token override on the footer cell (defaults to `"help_text"`).
    pub footer_token: Option<String>,
    /// Optional theme token override on the header cell (defaults to `"gutter"`).
    pub header_token: Option<String>,
    /// Optional custom divider character from `<hr char="..." />`.
    pub divider_char: Option<String>,
}

/// Evaluates `data-if` predicates for note layout sections.
fn eval_note_data_if(cond: Option<&str>, is_viewer: bool, has_meta: bool) -> bool {
    let Some(raw) = cond.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    match raw.to_ascii_lowercase().as_str() {
        "is_viewer" | "viewer" => is_viewer,
        "is_editor" | "editor" => !is_viewer,
        "has_meta" | "meta" => has_meta,
        _ => true,
    }
}

/// Computes outer dialog dimensions and solved vertical bands (`header`,
/// `content`, `divider`, `footer`) for a note modal from `layout`.
#[allow(clippy::too_many_arguments)]
pub fn solve_note_layout(
    area: ratatui::layout::Rect,
    inner: ratatui::layout::Rect,
    layout: &LayoutTemplate,
    is_viewer: bool,
    footer_height: u16,
    has_meta: bool,
    default_w: u16,
    default_h: u16,
) -> NoteLayoutGeometry {
    let max_avail_w = area.width.saturating_sub(4).max(20);
    let max_avail_h = area.height.saturating_sub(4).max(10);
    let dialog_w = layout
        .body
        .max_width
        .unwrap_or(default_w)
        .min(max_avail_w)
        .max(20.min(max_avail_w));
    let dialog_h = layout
        .body
        .max_height
        .unwrap_or(default_h)
        .min(max_avail_h)
        .max(10.min(max_avail_h));

    // Apply top/bottom body padding inside the modal inner rect (clamping safely)
    let pad_top = layout.body.padding.top.min(inner.height.saturating_sub(1));
    let pad_bottom = layout
        .body
        .padding
        .bottom
        .min(inner.height.saturating_sub(pad_top + 1));
    let usable = ratatui::layout::Rect::new(
        inner.x,
        inner.y.saturating_add(pad_top),
        inner.width,
        inner.height.saturating_sub(pad_top + pad_bottom),
    );

    let solved = solve_vertical_sections(usable, &layout.body.sections, |sec| {
        let visible = eval_note_data_if(sec.data_if.as_deref(), is_viewer, has_meta);
        let id_lower = sec
            .id
            .as_deref()
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let content_height = match id_lower.as_str() {
            "footer" => footer_height.max(1),
            "header" | "divider" => 1,
            _ => 1,
        };
        SectionEval {
            visible,
            content_height,
            expanded: false,
        }
    });

    let mut header_rect = None;
    let mut content_rect = usable;
    let mut divider_rect = None;
    let mut footer_rect = None;
    let mut footer_token = None;
    let mut header_token = None;
    let mut divider_char = None;

    for (sec_idx, rect) in solved {
        if rect.height == 0 {
            continue;
        }
        let sec = &layout.body.sections[sec_idx];
        let id_lower = sec
            .id
            .as_deref()
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        match id_lower.as_str() {
            "header" => {
                header_rect = Some(rect);
                if let SectionKind::TableBody(rows) = &sec.kind {
                    header_token = rows
                        .first()
                        .and_then(|r| r.cells.first())
                        .and_then(|c| c.token.clone())
                        .or_else(|| sec.token.clone());
                }
            }
            "content" => {
                content_rect = rect;
            }
            "divider" => {
                divider_rect = Some(rect);
                if let SectionKind::TableBody(rows) = &sec.kind {
                    divider_char = rows
                        .first()
                        .and_then(|r| r.cells.first())
                        .and_then(|c| c.hr.as_ref())
                        .and_then(|hr| hr.char_expr.clone());
                }
            }
            "footer" => {
                footer_rect = Some(rect);
                if let SectionKind::TableBody(rows) = &sec.kind {
                    footer_token = rows
                        .first()
                        .and_then(|r| r.cells.first())
                        .and_then(|c| c.token.clone())
                        .or_else(|| sec.token.clone());
                }
            }
            _ => {}
        }
    }

    NoteLayoutGeometry {
        dialog_w,
        dialog_h,
        header_rect,
        content_rect,
        divider_rect,
        footer_rect,
        footer_token,
        header_token,
        divider_char,
    }
}

#[cfg(test)]
mod note_layout_tests {
    use super::*;
    use ratatui::layout::Rect;

    #[test]
    fn test_note_layout_validation_isolation_and_data_if_solving() {
        // Default note layout parses and validates as a note layout, NOT a menu layout
        let tpl = load_default_note_layout();
        assert_eq!(tpl.name, "note-layout");
        assert!(validate_note_layout_html("note-layout", BUILTIN_DEFAULT_NOTE_LAYOUT).is_ok());
        assert!(validate_menu_layout_html("note-layout", BUILTIN_DEFAULT_NOTE_LAYOUT).is_err());
        assert!(validate_note_layout_html("menu", BUILTIN_DEFAULT_MENU_LAYOUT).is_err());

        // Custom layout with data-if="is_viewer" header and data-if="is_editor" footer
        let custom_html = r#"<!DOCTYPE html>
<html><body max-width="70" max-height="22" padding="1 2 0 2">
  <table>
    <tbody id="header" height="1" data-if="is_viewer"><tr><td data-slot="meta"></td></tr></tbody>
    <tbody id="content" flex="1" scroll="vertical"><tr><td data-slot="body" flex="1"></td></tr></tbody>
    <tbody id="footer" height="1" data-if="is_editor"><tr><td data-slot="actions" flex="1"></td></tr></tbody>
  </table>
</body></html>"#;
        let custom = validate_note_layout_html("custom-note", custom_html).unwrap();
        let area = Rect::new(0, 0, 100, 30);
        let inner = Rect::new(16, 5, 68, 20);

        let viewer_geom = solve_note_layout(area, inner, &custom, true, 1, true, 78, 28);
        assert_eq!(viewer_geom.dialog_w, 70);
        assert_eq!(viewer_geom.dialog_h, 22);
        assert!(viewer_geom.header_rect.is_some());
        assert!(viewer_geom.footer_rect.is_none());

        let editor_geom = solve_note_layout(area, inner, &custom, false, 1, true, 84, 28);
        assert!(editor_geom.header_rect.is_none());
        assert!(editor_geom.footer_rect.is_some());
    }
}

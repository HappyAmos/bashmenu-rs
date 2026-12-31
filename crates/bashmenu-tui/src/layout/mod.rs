//! Declarative HTML-template TUI layout engine.
//!
//! Compiles lightweight semantic HTML layout documents (using
//! `bashmenu_core::tokenize_html`, with no CSS engine or external crates) into
//! reusable [`LayoutTemplate`] ASTs, solves 2D Ratatui `Rect` constraints with
//! LTR/RTL mirroring, and records screen-space [`HitMap`] targets for mouse
//! interaction.

pub mod ast;
pub mod hit_map;
pub mod modal_layouts;
pub mod parser;
pub mod solver;

pub use modal_layouts::{
    active_modal_layout, build_modal_layout_picker_modal, discover_valid_modal_layouts,
    init_active_modal_layouts, load_default_modal_layout_kind,
    load_modal_layout_kind_with_fallback, load_named_modal_layout_kind, measure_wrapped_text_rows,
    set_active_modal_layout, solve_modal_layout_slots, validate_modal_layout_kind, ModalEvalFlags,
    ModalLayoutGeometry, ModalLayoutKind, BUILTIN_DEFAULT_MODAL_BACKGROUND_LAYOUT,
    BUILTIN_DEFAULT_MODAL_CALCULATOR_LAYOUT, BUILTIN_DEFAULT_MODAL_CLOCK_LAYOUT,
    BUILTIN_DEFAULT_MODAL_COLORPICKER_LAYOUT, BUILTIN_DEFAULT_MODAL_DATEPICKER_LAYOUT,
    BUILTIN_DEFAULT_MODAL_DATETIMEPICKER_LAYOUT, BUILTIN_DEFAULT_MODAL_FILEPICKER_LAYOUT,
    BUILTIN_DEFAULT_MODAL_GRIDPICKER_LAYOUT, BUILTIN_DEFAULT_MODAL_ITEMEDIT_LAYOUT,
    BUILTIN_DEFAULT_MODAL_LAYOUT, BUILTIN_DEFAULT_MODAL_LEADERS_LAYOUT,
    BUILTIN_DEFAULT_MODAL_MOUSE_LAYOUT, BUILTIN_DEFAULT_MODAL_SHORTCUTEDIT_LAYOUT,
    BUILTIN_DEFAULT_MODAL_SPELLCHECK_LAYOUT, BUILTIN_DEFAULT_MODAL_TIMEPICKER_LAYOUT,
};

pub use ast::{
    is_plugin_var_valid_attr, ActiveTagPosition, BodyDef, BorderSpec, CellDef, ClockLabelPos,
    ClockShowTimezone, ClockWidgetMeta, GutterLayoutMode, HrDef, LayoutTemplate, MenuSlotKind,
    OverflowMode, Padding, PluginWidgetMeta, RowTemplate, ScrollMode, SectionBorder,
    SectionBorderStyle, SectionDef, SectionKind, SizeSpec, TintableRegionMeta,
};
pub use hit_map::{HitMap, HitTarget};
pub use parser::{
    load_bashedit_layout_with_fallback, load_default_bashedit_layout, load_default_menu_layout,
    load_default_menuedit_inspector_layout, load_default_menuedit_layout, load_default_note_layout,
    load_default_shortcutedit_layout, load_default_themeedit_layout, load_layout_with_fallback,
    load_layout_with_fallback_dirs, load_menuedit_inspector_layout_with_fallback,
    load_menuedit_layout_with_fallback, load_note_layout_with_fallback,
    load_shortcutedit_layout_with_fallback, load_themeedit_layout_with_fallback,
    parse_layout_template, parse_layout_template_with_dirs, validate_bashedit_layout_html,
    validate_menu_layout_html, validate_menuedit_inspector_layout_html,
    validate_menuedit_layout_html, validate_note_layout_html, validate_shortcutedit_layout_html,
    validate_themeedit_layout_html, LayoutParseError, BUILTIN_DEFAULT_BASHEDIT_LAYOUT,
    BUILTIN_DEFAULT_MENUEDIT_INSPECTOR_LAYOUT, BUILTIN_DEFAULT_MENUEDIT_LAYOUT,
    BUILTIN_DEFAULT_MENU_LAYOUT, BUILTIN_DEFAULT_NOTE_LAYOUT, BUILTIN_DEFAULT_SHORTCUTEDIT_LAYOUT,
    BUILTIN_DEFAULT_THEMEEDIT_LAYOUT,
};
pub use solver::inset_by_padding;
pub use solver::{
    inset_by_section_border, section_border_horizontal_overhead, section_border_vertical_overhead,
    solve_inner_rect, solve_row_cells, solve_section_tree, solve_section_tree_with_styles,
    solve_section_tree_with_width, solve_vertical_sections, solve_window_rect, CellEval,
    SectionEval, SolvedTreeNode,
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

/// Returns all HTML layout `token="..."` attribute names recognized by
/// [`resolve_layout_token`] that map to the given theme color token key.
///
/// Returns an empty slice for color keys not directly exposed as HTML layout
/// tokens (for example, syntax highlighting `syn_*` colors).
pub fn layout_tokens_for_color_key(color_key: &str) -> &'static [&'static str] {
    match color_key.trim().to_ascii_lowercase().as_str() {
        "highlight" | "highlight_text" => &["highlight", "highlight_text", "selected"],
        "title" => &["title"],
        "border" => &["border"],
        "inner_border" => &["inner_border"],
        "divider" => &["divider"],
        "accent" => &["accent"],
        "selection" => &["selection"],
        "selected_tab" | "selected_tab_text" => &["selected_tab", "selected_tab_text"],
        "unselected_tab" => &["unselected_tab"],
        "input_box" | "input_box_text" => &["input_box", "input_box_text"],
        "input_box_unfocused" | "input_box_unfocused_text" => {
            &["input_box_unfocused", "input_box_unfocused_text"]
        }
        "line_numbers" => &["line_numbers"],
        "whitespace" => &["whitespace"],
        "column_ruler" => &["column_ruler"],
        "shortcut_key" => &["shortcut_key"],
        "key_color" => &["key_color"],
        "help_text" => &["help_text"],
        "plugin" => &["plugin"],
        "gutter" => &["gutter", "status_text"],
        "footer" => &["footer"],
        "window_close_button" => &["window_close_button"],
        "scrollbar" => &["scrollbar"],
        "shadow" => &["shadow"],
        "modal_yes_button" => &["modal_yes_button"],
        "modal_no_button" => &["modal_no_button"],
        "modal_cancel_button" => &["modal_cancel_button"],
        "background" => &["background"],
        "text" => &["text"],
        _ => &[],
    }
}

/// Normalizes an HTML layout `token="..."` attribute name to the canonical
/// theme color key used by `themeedit` (for example, `"selected"` maps to
/// `"highlight"`, and `"status_text"` maps to `"gutter"`).
pub fn canonical_layout_token_key(token: Option<&str>) -> Option<&'static str> {
    match token.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
        Some("highlight") | Some("selected") => Some("highlight"),
        Some("highlight_text") => Some("highlight_text"),
        Some("title") => Some("title"),
        Some("border") => Some("border"),
        Some("inner_border") => Some("inner_border"),
        Some("divider") => Some("divider"),
        Some("accent") => Some("accent"),
        Some("selection") => Some("selection"),
        Some("selected_tab") => Some("selected_tab"),
        Some("selected_tab_text") => Some("selected_tab_text"),
        Some("unselected_tab") => Some("unselected_tab"),
        Some("input_box") => Some("input_box"),
        Some("input_box_text") => Some("input_box_text"),
        Some("input_box_unfocused") => Some("input_box_unfocused"),
        Some("input_box_unfocused_text") => Some("input_box_unfocused_text"),
        Some("line_numbers") => Some("line_numbers"),
        Some("whitespace") => Some("whitespace"),
        Some("column_ruler") => Some("column_ruler"),
        Some("shortcut_key") => Some("shortcut_key"),
        Some("key_color") => Some("key_color"),
        Some("help_text") => Some("help_text"),
        Some("plugin") => Some("plugin"),
        Some("gutter") | Some("status_text") => Some("gutter"),
        Some("footer") => Some("footer"),
        Some("window_close_button") => Some("window_close_button"),
        Some("scrollbar") => Some("scrollbar"),
        Some("shadow") => Some("shadow"),
        Some("modal_yes_button") => Some("modal_yes_button"),
        Some("modal_no_button") => Some("modal_no_button"),
        Some("modal_cancel_button") => Some("modal_cancel_button"),
        Some("background") => Some("background"),
        Some("text") => Some("text"),
        _ => None,
    }
}

/// Resolves an HTML section `tint-color="..."` value against the active theme.
///
/// Defaults to `styles.background` when omitted or set to `"background"`.
/// Recognizes named theme tokens (e.g. `"shadow"`, `"accent"`, `"border"`) as
/// well as literal `#rrggbb`, ANSI color names, and xterm-256 indices.
pub fn resolve_tint_color(
    styles: &ResolvedThemeStyles,
    tint_color: Option<&str>,
) -> ratatui::style::Color {
    let Some(raw) = tint_color.map(str::trim).filter(|s| !s.is_empty()) else {
        return styles.background;
    };
    let lower = raw.to_ascii_lowercase();
    if lower == "background" || lower == "bg" {
        return styles.background;
    }
    if canonical_layout_token_key(Some(&lower)).is_some() {
        let st = resolve_layout_token(styles, Some(&lower));
        if let Some(fg) = st.fg.filter(|c| *c != ratatui::style::Color::Reset) {
            return fg;
        }
        if let Some(bg) = st.bg.filter(|c| *c != ratatui::style::Color::Reset) {
            return bg;
        }
    }
    let val = serde_json::Value::String(raw.to_string());
    crate::style::parse_color_value_with_tier(&val, styles.tier).unwrap_or(styles.background)
}

/// A solved extra generic HTML element (section or leaf cell) emitted by
/// [`solve_section_tree`] that does not map to an app-specific named slot.
#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
pub enum ExtraLayoutItem {
    /// A standalone generic section (e.g. `<h1>`, `<p>`, `<div>`, `<tbody>`, `<hr>`).
    Section {
        /// Cloned section definition.
        section: SectionDef,
        /// Solved screen-space rectangle.
        rect: ratatui::layout::Rect,
    },
    /// A leaf `<td>` cell inside a multi-column container row alongside nested tables.
    LeafCell {
        /// Cloned cell definition.
        cell: CellDef,
        /// Optional parent row theme token fallback.
        row_token: Option<String>,
        /// Optional parent section theme token fallback.
        section_token: Option<String>,
        /// Solved screen-space rectangle.
        rect: ratatui::layout::Rect,
    },
    /// A border-only container box (e.g. `<tbody border="theme">` wrapping
    /// known slots or nested tables).
    BorderBox {
        /// Border style to draw around `rect`.
        border: SectionBorder,
        /// Outer screen-space rectangle.
        rect: ratatui::layout::Rect,
    },
}

/// Recorded vertical border span `(x, y_start, height, vert_glyph)` used by
/// [`VerticalBorderSpanScope`] to connect T-junctions and 4-way crosses after
/// all borders (gutter/window/dividers) have been drawn.
#[derive(Debug, Clone)]
struct VerticalBorderSpan {
    x: u16,
    y_start: u16,
    height: u16,
    vert_glyph: String,
    connect_top: bool,
    connect_bottom: bool,
}

/// Recorded horizontal border span `(x_start, y, width, horiz_glyph)` used by
/// [`VerticalBorderSpanScope`] to connect left/right T-junctions and 4-way
/// crosses after all vertical borders have been drawn.
#[derive(Debug, Clone)]
struct HorizontalBorderSpan {
    x_start: u16,
    y: u16,
    width: u16,
    horiz_glyph: String,
    connect_left: bool,
    connect_right: bool,
}

thread_local! {
    static ACTIVE_VERTICAL_SPANS: std::cell::RefCell<Option<Vec<VerticalBorderSpan>>> =
        const { std::cell::RefCell::new(None) };
    static ACTIVE_HORIZONTAL_SPANS: std::cell::RefCell<Option<Vec<HorizontalBorderSpan>>> =
        const { std::cell::RefCell::new(None) };
}

/// RAII scope guard that records `Left`/`Right` vertical border spans and
/// `Top`/`Bottom` horizontal border spans during a render pass and connects
/// their T-junctions and 4-way crosses in [`Self::finish`].
pub(crate) struct VerticalBorderSpanScope;

impl VerticalBorderSpanScope {
    /// Begins recording border spans on the current thread.
    pub(crate) fn begin() -> Self {
        ACTIVE_VERTICAL_SPANS.with(|cell| {
            *cell.borrow_mut() = Some(Vec::new());
        });
        ACTIVE_HORIZONTAL_SPANS.with(|cell| {
            *cell.borrow_mut() = Some(Vec::new());
        });
        Self
    }

    /// Connects all recorded vertical and horizontal border spans against `buf`
    /// using `borders` and clears the thread-local recorders.
    pub(crate) fn finish(
        self,
        buf: &mut ratatui::buffer::Buffer,
        borders: &crate::borders::ResolvedWindowBorders,
    ) {
        let v_spans = ACTIVE_VERTICAL_SPANS.with(|cell| cell.borrow_mut().take());
        let h_spans = ACTIVE_HORIZONTAL_SPANS.with(|cell| cell.borrow_mut().take());
        if let Some(spans) = v_spans {
            for span in spans {
                connect_vertical_border_tees_ends(
                    buf,
                    span.x,
                    span.y_start,
                    span.height,
                    &span.vert_glyph,
                    borders,
                    span.connect_top,
                    span.connect_bottom,
                );
            }
        }
        if let Some(spans) = h_spans {
            for span in spans {
                connect_horizontal_border_tees_ends(
                    buf,
                    span.x_start,
                    span.y,
                    span.width,
                    &span.horiz_glyph,
                    borders,
                    span.connect_left,
                    span.connect_right,
                );
            }
        }
    }
}

impl Drop for VerticalBorderSpanScope {
    fn drop(&mut self) {
        ACTIVE_VERTICAL_SPANS.with(|cell| {
            *cell.borrow_mut() = None;
        });
        ACTIVE_HORIZONTAL_SPANS.with(|cell| {
            *cell.borrow_mut() = None;
        });
    }
}

/// Records a vertical border span if a [`VerticalBorderSpanScope`] is active on
/// this thread, and immediately connects any already-drawn horizontal borders.
pub(crate) fn record_and_connect_vertical_border_tees(
    buf: &mut ratatui::buffer::Buffer,
    x: u16,
    y_start: u16,
    height: u16,
    vert_glyph: &str,
    borders: &crate::borders::ResolvedWindowBorders,
) {
    record_and_connect_vertical_border_tees_ends(
        buf, x, y_start, height, vert_glyph, borders, true, true,
    );
}

/// Endpoint-gated variant of [`record_and_connect_vertical_border_tees`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn record_and_connect_vertical_border_tees_ends(
    buf: &mut ratatui::buffer::Buffer,
    x: u16,
    y_start: u16,
    height: u16,
    vert_glyph: &str,
    borders: &crate::borders::ResolvedWindowBorders,
    connect_top: bool,
    connect_bottom: bool,
) {
    if !connect_top && !connect_bottom {
        return;
    }
    connect_vertical_border_tees_ends(
        buf,
        x,
        y_start,
        height,
        vert_glyph,
        borders,
        connect_top,
        connect_bottom,
    );
    if !vert_glyph.trim().is_empty() && height > 0 {
        ACTIVE_VERTICAL_SPANS.with(|cell| {
            if let Some(ref mut spans) = *cell.borrow_mut() {
                spans.push(VerticalBorderSpan {
                    x,
                    y_start,
                    height,
                    vert_glyph: vert_glyph.to_string(),
                    connect_top,
                    connect_bottom,
                });
            }
        });
    }
}

/// Records a horizontal border span if a [`VerticalBorderSpanScope`] is active
/// on this thread, and immediately connects any already-drawn vertical borders.
pub(crate) fn record_and_connect_horizontal_border_tees(
    buf: &mut ratatui::buffer::Buffer,
    x_start: u16,
    y: u16,
    width: u16,
    horiz_glyph: &str,
    borders: &crate::borders::ResolvedWindowBorders,
) {
    record_and_connect_horizontal_border_tees_ends(
        buf,
        x_start,
        y,
        width,
        horiz_glyph,
        borders,
        true,
        true,
    );
}

/// Endpoint-gated variant of [`record_and_connect_horizontal_border_tees`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn record_and_connect_horizontal_border_tees_ends(
    buf: &mut ratatui::buffer::Buffer,
    x_start: u16,
    y: u16,
    width: u16,
    horiz_glyph: &str,
    borders: &crate::borders::ResolvedWindowBorders,
    connect_left: bool,
    connect_right: bool,
) {
    if !connect_left && !connect_right {
        return;
    }
    connect_horizontal_border_tees_ends(
        buf,
        x_start,
        y,
        width,
        horiz_glyph,
        borders,
        connect_left,
        connect_right,
    );
    if !horiz_glyph.trim().is_empty() && width > 0 {
        ACTIVE_HORIZONTAL_SPANS.with(|cell| {
            if let Some(ref mut spans) = *cell.borrow_mut() {
                spans.push(HorizontalBorderSpan {
                    x_start,
                    y,
                    width,
                    horiz_glyph: horiz_glyph.to_string(),
                    connect_left,
                    connect_right,
                });
            }
        });
    }
}

fn is_horizontal_border_glyph(sym: &str, borders: &crate::borders::ResolvedWindowBorders) -> bool {
    let s = sym.trim();
    matches!(s, "─" | "═" | "━" | "-")
        || (!s.is_empty()
            && (s == borders.border_horizontal_top.trim()
                || s == borders.border_horizontal_bottom.trim()
                || s == borders.gutter_border.trim()))
}

fn is_vertical_border_glyph(sym: &str, borders: &crate::borders::ResolvedWindowBorders) -> bool {
    let s = sym.trim();
    matches!(s, "│" | "║" | "┃" | "|")
        || (!s.is_empty()
            && (s == borders.border_vertical_left.trim()
                || s == borders.border_vertical_right.trim()))
}

fn bottom_tee_horiz_stroke<'a>(
    sym: &str,
    borders: &'a crate::borders::ResolvedWindowBorders,
) -> Option<&'a str> {
    let s = sym.trim();
    match s {
        "┴" | "╨" | "┸" => Some("─"),
        "╧" | "╩" => Some("═"),
        "┷" | "┻" => Some("━"),
        _ if !s.is_empty() && s == borders.bottom_tee.trim() => {
            Some(borders.border_horizontal_bottom.trim())
        }
        _ => None,
    }
}

fn top_tee_horiz_stroke<'a>(
    sym: &str,
    borders: &'a crate::borders::ResolvedWindowBorders,
) -> Option<&'a str> {
    let s = sym.trim();
    match s {
        "┬" | "╥" | "┰" => Some("─"),
        "╤" | "╦" => Some("═"),
        "┯" | "┳" => Some("━"),
        _ if !s.is_empty() && s == borders.top_tee.trim() => {
            Some(borders.border_horizontal_top.trim())
        }
        _ => None,
    }
}

fn right_tee_vert_stroke<'a>(
    sym: &str,
    borders: &'a crate::borders::ResolvedWindowBorders,
) -> Option<&'a str> {
    let s = sym.trim();
    match s {
        "┤" | "╡" | "┥" => Some("│"),
        "╢" | "╣" => Some("║"),
        "┫" | "┨" => Some("┃"),
        _ if !s.is_empty() && s == borders.right_tee.trim() => {
            Some(borders.border_vertical_left.trim())
        }
        _ => None,
    }
}

fn left_tee_vert_stroke<'a>(
    sym: &str,
    borders: &'a crate::borders::ResolvedWindowBorders,
) -> Option<&'a str> {
    let s = sym.trim();
    match s {
        "├" | "╞" | "┝" => Some("│"),
        "╟" | "╠" => Some("║"),
        "┣" | "┠" => Some("┃"),
        _ if !s.is_empty() && s == borders.left_tee.trim() => {
            Some(borders.border_vertical_right.trim())
        }
        _ => None,
    }
}

/// Connects a vertical border at column `x` spanning `y_start..y_start+height`
/// to any horizontal border glyph immediately above (`y_start - 1`) or below
/// (`y_start + height`) using the matching themed T-junction, or upgrades an
/// opposing T-junction (`┴` above / `┬` below) into a 4-way cross (`┼`).
///
/// Preserves each existing horizontal cell's `Style` so outer window/gutter
/// colors remain intact.
#[cfg(test)]
pub(crate) fn connect_vertical_border_tees(
    buf: &mut ratatui::buffer::Buffer,
    x: u16,
    y_start: u16,
    height: u16,
    vert_glyph: &str,
    borders: &crate::borders::ResolvedWindowBorders,
) {
    connect_vertical_border_tees_ends(buf, x, y_start, height, vert_glyph, borders, true, true);
}

#[allow(clippy::too_many_arguments)]
fn connect_vertical_border_tees_ends(
    buf: &mut ratatui::buffer::Buffer,
    x: u16,
    y_start: u16,
    height: u16,
    vert_glyph: &str,
    borders: &crate::borders::ResolvedWindowBorders,
    connect_top: bool,
    connect_bottom: bool,
) {
    if vert_glyph.trim().is_empty() || x < buf.area.x || x >= buf.area.right() || height == 0 {
        return;
    }
    // Only connect when `y_start` itself is inside `buf.area` so a touching vertical cell exists.
    if connect_top && y_start > buf.area.y && y_start < buf.area.bottom() {
        let above_y = y_start - 1;
        let above_sym = buf[(x, above_y)].symbol().to_string();
        if is_horizontal_border_glyph(&above_sym, borders) {
            let tee = crate::borders::ResolvedWindowBorders::resolve_top_tee(
                &above_sym,
                vert_glyph,
                &borders.top_tee,
            );
            if !tee.trim().is_empty() {
                let st = buf[(x, above_y)].style();
                buf.set_string(x, above_y, tee, st);
            }
        } else if let Some(horiz) = bottom_tee_horiz_stroke(&above_sym, borders) {
            let cross =
                crate::borders::ResolvedWindowBorders::resolve_cross(horiz, vert_glyph, "+");
            if !cross.trim().is_empty() {
                let st = buf[(x, above_y)].style();
                buf.set_string(x, above_y, cross, st);
            }
        }
    }
    if connect_bottom {
        if let Some(bot_y) = y_start.checked_add(height) {
            if y_start < buf.area.bottom() && bot_y > buf.area.y && bot_y < buf.area.bottom() {
                let below_sym = buf[(x, bot_y)].symbol().to_string();
                if is_horizontal_border_glyph(&below_sym, borders) {
                    let tee = crate::borders::ResolvedWindowBorders::resolve_bottom_tee(
                        &below_sym,
                        vert_glyph,
                        &borders.bottom_tee,
                    );
                    if !tee.trim().is_empty() {
                        let st = buf[(x, bot_y)].style();
                        buf.set_string(x, bot_y, tee, st);
                    }
                } else if let Some(horiz) = top_tee_horiz_stroke(&below_sym, borders) {
                    let cross = crate::borders::ResolvedWindowBorders::resolve_cross(
                        horiz, vert_glyph, "+",
                    );
                    if !cross.trim().is_empty() {
                        let st = buf[(x, bot_y)].style();
                        buf.set_string(x, bot_y, cross, st);
                    }
                }
            }
        }
    }
}

/// Connects a horizontal border at row `y` spanning `x_start..x_start+width`
/// to any vertical border glyph immediately to its left (`x_start - 1`) or
/// right (`x_start + width`) using the matching themed T-junction (`├` / `┤`),
/// or upgrades an opposing T-junction (`┤` on left / `├` on right) into a
/// 4-way cross (`┼`).
///
/// Preserves each existing vertical cell's `Style` so outer border colors
/// remain intact.
#[allow(clippy::too_many_arguments)]
fn connect_horizontal_border_tees_ends(
    buf: &mut ratatui::buffer::Buffer,
    x_start: u16,
    y: u16,
    width: u16,
    horiz_glyph: &str,
    borders: &crate::borders::ResolvedWindowBorders,
    connect_left: bool,
    connect_right: bool,
) {
    if horiz_glyph.trim().is_empty() || y < buf.area.y || y >= buf.area.bottom() || width == 0 {
        return;
    }
    if connect_left && x_start > buf.area.x && x_start < buf.area.right() {
        let left_x = x_start - 1;
        let left_sym = buf[(left_x, y)].symbol().to_string();
        if is_vertical_border_glyph(&left_sym, borders) {
            let tee = crate::borders::ResolvedWindowBorders::resolve_left_tee(
                &left_sym,
                horiz_glyph,
                &borders.left_tee,
            );
            if !tee.trim().is_empty() {
                let st = buf[(left_x, y)].style();
                buf.set_string(left_x, y, tee, st);
            }
        } else if let Some(vert) = right_tee_vert_stroke(&left_sym, borders) {
            let cross =
                crate::borders::ResolvedWindowBorders::resolve_cross(horiz_glyph, vert, "+");
            if !cross.trim().is_empty() {
                let st = buf[(left_x, y)].style();
                buf.set_string(left_x, y, cross, st);
            }
        }
    }
    if connect_right {
        if let Some(right_x) = x_start.checked_add(width) {
            if x_start < buf.area.right() && right_x > buf.area.x && right_x < buf.area.right() {
                let right_sym = buf[(right_x, y)].symbol().to_string();
                if is_vertical_border_glyph(&right_sym, borders) {
                    let tee = crate::borders::ResolvedWindowBorders::resolve_right_tee(
                        &right_sym,
                        horiz_glyph,
                        &borders.right_tee,
                    );
                    if !tee.trim().is_empty() {
                        let st = buf[(right_x, y)].style();
                        buf.set_string(right_x, y, tee, st);
                    }
                } else if let Some(vert) = left_tee_vert_stroke(&right_sym, borders) {
                    let cross = crate::borders::ResolvedWindowBorders::resolve_cross(
                        horiz_glyph,
                        vert,
                        "+",
                    );
                    if !cross.trim().is_empty() {
                        let st = buf[(right_x, y)].style();
                        buf.set_string(right_x, y, cross, st);
                    }
                }
            }
        }
    }
}

/// Renders a [`SectionBorder`] box around `rect` (using actual `styles.borders`
/// characters when `border == SectionBorder::Theme`) and returns the inner rect.
pub fn render_section_border_box(
    rect: ratatui::layout::Rect,
    border: SectionBorder,
    styles: &ResolvedThemeStyles,
    buf: &mut ratatui::buffer::Buffer,
) -> ratatui::layout::Rect {
    use ratatui::style::Style;
    use ratatui::widgets::{Block, BorderType, Borders, Widget};

    if rect.width == 0 || rect.height == 0 {
        return rect;
    }

    match border {
        SectionBorder::None => rect,
        SectionBorder::Top => {
            let horiz = if styles.borders.border_horizontal_top.trim().is_empty() {
                "─"
            } else {
                styles.borders.border_horizontal_top.as_str()
            };
            buf.set_string(
                rect.x,
                rect.y,
                horiz.repeat(rect.width as usize),
                Style::default().fg(styles.inner_border),
            );
            record_and_connect_horizontal_border_tees(
                buf,
                rect.x,
                rect.y,
                rect.width,
                horiz,
                &styles.borders,
            );
            ratatui::layout::Rect::new(
                rect.x,
                rect.y.saturating_add(1),
                rect.width,
                rect.height.saturating_sub(1),
            )
        }
        SectionBorder::Bottom => {
            let horiz = if styles.borders.border_horizontal_bottom.trim().is_empty() {
                "─"
            } else {
                styles.borders.border_horizontal_bottom.as_str()
            };
            let bot_y = rect.y + rect.height.saturating_sub(1);
            buf.set_string(
                rect.x,
                bot_y,
                horiz.repeat(rect.width as usize),
                Style::default().fg(styles.inner_border),
            );
            record_and_connect_horizontal_border_tees(
                buf,
                rect.x,
                bot_y,
                rect.width,
                horiz,
                &styles.borders,
            );
            ratatui::layout::Rect::new(rect.x, rect.y, rect.width, rect.height.saturating_sub(1))
        }
        SectionBorder::Left => {
            let st = Style::default().fg(styles.inner_border);
            for y in rect.y..rect.y.saturating_add(rect.height) {
                buf.set_string(rect.x, y, &styles.borders.border_vertical_left, st);
            }
            record_and_connect_vertical_border_tees(
                buf,
                rect.x,
                rect.y,
                rect.height,
                &styles.borders.border_vertical_left,
                &styles.borders,
            );
            ratatui::layout::Rect::new(
                rect.x.saturating_add(1),
                rect.y,
                rect.width.saturating_sub(1),
                rect.height,
            )
        }
        SectionBorder::Right => {
            let st = Style::default().fg(styles.inner_border);
            let right_x = rect.x + rect.width.saturating_sub(1);
            for y in rect.y..rect.y.saturating_add(rect.height) {
                buf.set_string(right_x, y, &styles.borders.border_vertical_right, st);
            }
            record_and_connect_vertical_border_tees(
                buf,
                right_x,
                rect.y,
                rect.height,
                &styles.borders.border_vertical_right,
                &styles.borders,
            );
            ratatui::layout::Rect::new(rect.x, rect.y, rect.width.saturating_sub(1), rect.height)
        }
        SectionBorder::Theme => {
            let border_st = Style::default()
                .fg(styles.inner_border)
                .bg(styles.background);
            let b = &styles.borders;
            if rect.width >= 2 && rect.height >= 2 {
                let right_x = rect.x + rect.width - 1;
                let bot_y = rect.y + rect.height - 1;
                let h_span = rect.width.saturating_sub(2) as usize;
                buf.set_string(rect.x, rect.y, &b.border_top_left, border_st);
                buf.set_string(right_x, rect.y, &b.border_top_right, border_st);
                buf.set_string(rect.x, bot_y, &b.border_bottom_left, border_st);
                buf.set_string(right_x, bot_y, &b.border_bottom_right, border_st);
                if h_span > 0 {
                    buf.set_string(
                        rect.x + 1,
                        rect.y,
                        b.border_horizontal_top.repeat(h_span),
                        border_st,
                    );
                    buf.set_string(
                        rect.x + 1,
                        bot_y,
                        b.border_horizontal_bottom.repeat(h_span),
                        border_st,
                    );
                }
                for y in (rect.y + 1)..bot_y {
                    buf.set_string(rect.x, y, &b.border_vertical_left, border_st);
                    buf.set_string(right_x, y, &b.border_vertical_right, border_st);
                }
            }
            ratatui::layout::Rect::new(
                rect.x.saturating_add(1),
                rect.y.saturating_add(1),
                rect.width.saturating_sub(2),
                rect.height.saturating_sub(2),
            )
        }
        SectionBorder::Single | SectionBorder::Double | SectionBorder::Rounded => {
            let btype = match border {
                SectionBorder::Double => BorderType::Double,
                SectionBorder::Rounded => BorderType::Rounded,
                _ => BorderType::Plain,
            };
            let blk = Block::default()
                .borders(Borders::ALL)
                .border_type(btype)
                .border_style(Style::default().fg(styles.inner_border))
                .style(Style::default().bg(styles.background));
            blk.render(rect, buf);
            ratatui::layout::Rect::new(
                rect.x.saturating_add(1),
                rect.y.saturating_add(1),
                rect.width.saturating_sub(2),
                rect.height.saturating_sub(2),
            )
        }
        SectionBorder::Edges {
            style,
            top,
            bottom,
            left,
            right,
        } => {
            let b = &styles.borders;
            let (tl, tr, bl, br, ht, hb, vl, vr) = match style {
                SectionBorderStyle::Single => ("┌", "┐", "└", "┘", "─", "─", "│", "│"),
                SectionBorderStyle::Double => ("╔", "╗", "╚", "╝", "═", "═", "║", "║"),
                SectionBorderStyle::Rounded => ("╭", "╮", "╰", "╯", "─", "─", "│", "│"),
                SectionBorderStyle::Theme => (
                    if b.border_top_left.trim().is_empty() {
                        "┌"
                    } else {
                        b.border_top_left.as_str()
                    },
                    if b.border_top_right.trim().is_empty() {
                        "┐"
                    } else {
                        b.border_top_right.as_str()
                    },
                    if b.border_bottom_left.trim().is_empty() {
                        "└"
                    } else {
                        b.border_bottom_left.as_str()
                    },
                    if b.border_bottom_right.trim().is_empty() {
                        "┘"
                    } else {
                        b.border_bottom_right.as_str()
                    },
                    if b.border_horizontal_top.trim().is_empty() {
                        "─"
                    } else {
                        b.border_horizontal_top.as_str()
                    },
                    if b.border_horizontal_bottom.trim().is_empty() {
                        "─"
                    } else {
                        b.border_horizontal_bottom.as_str()
                    },
                    if b.border_vertical_left.trim().is_empty() {
                        "│"
                    } else {
                        b.border_vertical_left.as_str()
                    },
                    if b.border_vertical_right.trim().is_empty() {
                        "│"
                    } else {
                        b.border_vertical_right.as_str()
                    },
                ),
            };
            let st = Style::default().fg(styles.inner_border);
            let right_x = rect.x + rect.width.saturating_sub(1);
            let bot_y = rect.y + rect.height.saturating_sub(1);

            if top {
                buf.set_string(rect.x, rect.y, ht.repeat(rect.width as usize), st);
                record_and_connect_horizontal_border_tees_ends(
                    buf, rect.x, rect.y, rect.width, ht, b, !left, !right,
                );
            }
            if bottom && (rect.height > 1 || !top) {
                buf.set_string(rect.x, bot_y, hb.repeat(rect.width as usize), st);
                record_and_connect_horizontal_border_tees_ends(
                    buf, rect.x, bot_y, rect.width, hb, b, !left, !right,
                );
            }
            if left {
                for y in rect.y..rect.y.saturating_add(rect.height) {
                    buf.set_string(rect.x, y, vl, st);
                }
                record_and_connect_vertical_border_tees_ends(
                    buf,
                    rect.x,
                    rect.y,
                    rect.height,
                    vl,
                    b,
                    !top,
                    !bottom,
                );
            }
            if right && (rect.width > 1 || !left) {
                for y in rect.y..rect.y.saturating_add(rect.height) {
                    buf.set_string(right_x, y, vr, st);
                }
                record_and_connect_vertical_border_tees_ends(
                    buf,
                    right_x,
                    rect.y,
                    rect.height,
                    vr,
                    b,
                    !top,
                    !bottom,
                );
            }
            if top && left {
                buf.set_string(rect.x, rect.y, tl, st);
            }
            if top && right && (rect.width > 1 || !left) {
                buf.set_string(right_x, rect.y, tr, st);
            }
            if bottom && left && (rect.height > 1 || !top) {
                buf.set_string(rect.x, bot_y, bl, st);
            }
            if bottom && right && (rect.width > 1 || !left) && (rect.height > 1 || !top) {
                buf.set_string(right_x, bot_y, br, st);
            }

            inset_by_section_border(rect, border)
        }
    }
}

/// Renders a horizontal `<hr />` divider.
///
/// When `hr.connects_to_window()` is `true` (`length="window"` or
/// `length="border"`) and a valid `window_rect` is supplied, the divider spans
/// across `<body>` padding to the outer window's left and right walls and draws
/// matching T-junction connectors (`├`/`┤`, `╟`/`╢`, `╞`/`╡`, `╠`/`╣`, `+`,
/// etc.) whenever `body_border` is not [`BorderSpec::None`].
///
/// Otherwise, the divider renders inside `div_rect` (centering percentage
/// lengths `< 100%`, or spanning full `div_rect.width` for `"100%"` / unset).
pub fn render_hr_divider(
    div_rect: ratatui::layout::Rect,
    hr: &HrDef,
    window_rect: Option<ratatui::layout::Rect>,
    body_border: BorderSpec,
    token: Option<&str>,
    styles: &ResolvedThemeStyles,
    buf: &mut ratatui::buffer::Buffer,
) {
    if div_rect.width == 0 || div_rect.height == 0 {
        return;
    }

    let ch = hr
        .char_expr
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('{'))
        .unwrap_or("─");

    let mut line_style = resolve_layout_token(styles, token.or(Some("divider")));
    if line_style.bg.is_none() || line_style.bg == Some(ratatui::style::Color::Reset) {
        line_style = line_style.bg(styles.background);
    }

    if hr.connects_to_window() {
        if let Some(win_r) = window_rect.filter(|r| r.width > 0 && r.height > 0) {
            if !matches!(body_border, BorderSpec::None) && win_r.width >= 2 {
                let b = &styles.borders;
                let border_style = Style::default().fg(styles.border).bg(styles.background);
                let lt = crate::borders::ResolvedWindowBorders::resolve_left_tee(
                    &b.border_vertical_left,
                    ch,
                    &b.left_tee,
                );
                let rt = crate::borders::ResolvedWindowBorders::resolve_right_tee(
                    &b.border_vertical_right,
                    ch,
                    &b.right_tee,
                );
                buf.set_string(win_r.x, div_rect.y, lt, border_style);
                buf.set_string(win_r.x + win_r.width - 1, div_rect.y, rt, border_style);
                let span = win_r.width.saturating_sub(2) as usize;
                if span > 0 {
                    let rep = ch.repeat(span);
                    let clipped: String = rep.chars().take(span).collect();
                    buf.set_string(win_r.x + 1, div_rect.y, &clipped, line_style);
                }
            } else {
                let span = win_r.width as usize;
                let rep = ch.repeat(span);
                let clipped: String = rep.chars().take(span).collect();
                buf.set_string(win_r.x, div_rect.y, &clipped, line_style);
            }
            return;
        }
    }

    let pct_opt = hr
        .length_expr
        .as_deref()
        .and_then(|s| s.trim().strip_suffix('%'))
        .and_then(|n| n.trim().parse::<u16>().ok());
    let (draw_x, draw_w) = match pct_opt {
        Some(pct) if pct < 100 => {
            let w = ((u32::from(div_rect.width) * u32::from(pct)) / 100).max(1) as u16;
            let x = div_rect
                .x
                .saturating_add(div_rect.width.saturating_sub(w) / 2);
            (x, w)
        }
        _ => (div_rect.x, div_rect.width),
    };
    let rep = ch.repeat(draw_w as usize);
    let clipped: String = rep.chars().take(draw_w as usize).collect();
    buf.set_string(draw_x, div_rect.y, &clipped, line_style);
}

/// Renders all [`ExtraLayoutItem`]s produced by a layout geometry solver.
pub fn render_extra_layout_items(
    items: &[ExtraLayoutItem],
    dir: bashmenu_core::TextDir,
    styles: &ResolvedThemeStyles,
    buf: &mut ratatui::buffer::Buffer,
) {
    render_extra_layout_items_in_window(items, dir, None, BorderSpec::None, styles, buf);
}

/// Renders all [`ExtraLayoutItem`]s with outer window context so any `<hr
/// length="window" />` divider inside extra sections or leaf cells can span
/// across `<body>` padding and connect to the outer window frame with matching
/// T-junctions.
pub fn render_extra_layout_items_in_window(
    items: &[ExtraLayoutItem],
    dir: bashmenu_core::TextDir,
    window_rect: Option<ratatui::layout::Rect>,
    body_border: BorderSpec,
    styles: &ResolvedThemeStyles,
    buf: &mut ratatui::buffer::Buffer,
) {
    render_extra_layout_items_in_window_with_context(
        items,
        dir,
        window_rect,
        body_border,
        styles,
        None,
        buf,
    );
}

/// Like [`render_extra_layout_items_in_window`], threading an optional
/// [`LayoutTextContext`] into every nested section and leaf cell so `{menu.*}`,
/// `{version}`, `{build}`, `{plugin:...}`, and `overflow="marquee"` work
/// identically inside nested layout trees.
#[allow(clippy::too_many_arguments)]
pub fn render_extra_layout_items_in_window_with_context(
    items: &[ExtraLayoutItem],
    dir: bashmenu_core::TextDir,
    window_rect: Option<ratatui::layout::Rect>,
    body_border: BorderSpec,
    styles: &ResolvedThemeStyles,
    text_ctx: Option<&LayoutTextContext<'_>>,
    buf: &mut ratatui::buffer::Buffer,
) {
    for item in items {
        match item {
            ExtraLayoutItem::Section { section, rect } => {
                render_generic_layout_section_in_window(
                    *rect,
                    section,
                    dir,
                    window_rect,
                    body_border,
                    styles,
                    text_ctx,
                    None,
                    buf,
                );
            }
            ExtraLayoutItem::LeafCell {
                cell,
                row_token,
                section_token,
                rect,
            } => {
                render_generic_leaf_cell_in_window(
                    *rect,
                    cell,
                    row_token.as_deref(),
                    section_token.as_deref(),
                    dir,
                    window_rect,
                    body_border,
                    styles,
                    text_ctx,
                    buf,
                );
            }
            ExtraLayoutItem::BorderBox { border, rect } => {
                let _ = render_section_border_box(*rect, *border, styles, buf);
            }
        }
    }
}

/// Renders a single leaf `<td>` cell emitted by [`solve_section_tree`] inside
/// its solved `rect` (supporting borders, `<hr />`, and static text).
pub fn render_generic_leaf_cell(
    rect: ratatui::layout::Rect,
    cell: &CellDef,
    row_token: Option<&str>,
    section_token: Option<&str>,
    dir: bashmenu_core::TextDir,
    styles: &ResolvedThemeStyles,
    buf: &mut ratatui::buffer::Buffer,
) {
    render_generic_leaf_cell_with_context(
        rect,
        cell,
        row_token,
        section_token,
        dir,
        styles,
        None,
        buf,
    );
}

/// Like [`render_generic_leaf_cell`], with dynamic `{menu.*}`, `{locale.*}`,
/// `{plugin:...}`, safe BashMenu placeholder expansion, and marquee support.
#[allow(clippy::too_many_arguments)]
pub fn render_generic_leaf_cell_with_context(
    rect: ratatui::layout::Rect,
    cell: &CellDef,
    row_token: Option<&str>,
    section_token: Option<&str>,
    dir: bashmenu_core::TextDir,
    styles: &ResolvedThemeStyles,
    text_ctx: Option<&LayoutTextContext<'_>>,
    buf: &mut ratatui::buffer::Buffer,
) {
    render_generic_leaf_cell_in_window(
        rect,
        cell,
        row_token,
        section_token,
        dir,
        None,
        BorderSpec::None,
        styles,
        text_ctx,
        buf,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_generic_leaf_cell_in_window(
    rect: ratatui::layout::Rect,
    cell: &CellDef,
    row_token: Option<&str>,
    section_token: Option<&str>,
    dir: bashmenu_core::TextDir,
    window_rect: Option<ratatui::layout::Rect>,
    body_border: BorderSpec,
    styles: &ResolvedThemeStyles,
    text_ctx: Option<&LayoutTextContext<'_>>,
    buf: &mut ratatui::buffer::Buffer,
) {
    if rect.width == 0 || rect.height == 0 {
        return;
    }

    let inner = match cell.border {
        SectionBorder::None => rect,
        _ => render_section_border_box(rect, cell.border, styles, buf),
    };
    let inner = inset_by_padding(inner, cell.padding);

    if inner.width == 0 || inner.height == 0 {
        return;
    }

    if let Some(ref hr) = cell.hr {
        let tok = cell.token.as_deref().or(row_token).or(section_token);
        let hr_y = inner.y.saturating_add(bashmenu_core::valign_offset(
            cell.valign.unwrap_or(bashmenu_core::VAlign::Top),
            inner.height,
            1,
        ));
        let hr_rect = ratatui::layout::Rect::new(inner.x, hr_y, inner.width, 1);
        render_hr_divider(hr_rect, hr, window_rect, body_border, tok, styles, buf);
    } else if cell.slot.as_deref().is_some_and(|s| {
        s.eq_ignore_ascii_case("clock")
            || s.eq_ignore_ascii_case("banner")
            || s.eq_ignore_ascii_case("spinner")
    }) {
        let tok = cell.token.as_deref().or(row_token).or(section_token);
        render_big_object_cell(
            inner,
            cell,
            tok,
            None,
            cell.valign,
            dir,
            styles,
            text_ctx,
            buf,
        );
    } else if let Some(ref txt) = cell.static_text {
        let st = resolve_layout_token(
            styles,
            cell.token.as_deref().or(row_token).or(section_token),
        );
        let eff_valign = cell.valign.unwrap_or(bashmenu_core::VAlign::Top);
        let plugin_outputs = text_ctx.and_then(|c| c.plugin_outputs);
        let plugin_in_flight = text_ctx.and_then(|c| c.plugin_in_flight);
        let spinner_style = text_ctx.map(|c| c.spinner_style).unwrap_or_default();
        if let Some(expanded) =
            expand_plugin_lines_with_loading(txt, plugin_outputs, plugin_in_flight, spinner_style)
        {
            let total_rows =
                measure_expanded_lines_rows(&expanded, inner.width, cell.overflow, st, text_ctx)
                    .min(inner.height);
            let mut cur_y = inner.y.saturating_add(bashmenu_core::valign_offset(
                eff_valign,
                inner.height,
                total_rows,
            ));
            let cell_max_y = inner.bottom();
            for line in expanded {
                if cur_y >= cell_max_y {
                    break;
                }
                let rem_h = cell_max_y - cur_y;
                let line_rect = ratatui::layout::Rect::new(
                    inner.x,
                    cur_y,
                    inner.width,
                    if cell.overflow == OverflowMode::Wrap {
                        rem_h
                    } else {
                        1
                    },
                );
                let used = render_styled_static_text(
                    line_rect,
                    &line,
                    cell.align,
                    cell.overflow,
                    dir,
                    st,
                    text_ctx,
                    buf,
                );
                cur_y = cur_y.saturating_add(used.max(1));
            }
        } else {
            render_styled_static_text_valigned(
                inner,
                txt,
                cell.align,
                eff_valign,
                cell.overflow,
                dir,
                st,
                text_ctx,
                buf,
            );
        }
    }
}

/// Trims trailing whitespace from the end of a styled span line, popping spans
/// that become empty so center/right alignment measures visible content only.
fn trim_trailing_ws(line: &mut Vec<ratatui::text::Span<'static>>) {
    while let Some(last) = line.last_mut() {
        let trimmed_len = last.content.trim_end().len();
        if trimmed_len == 0 {
            line.pop();
        } else {
            if trimmed_len < last.content.len() {
                last.content.to_mut().truncate(trimmed_len);
            }
            break;
        }
    }
}

/// Appends `(text, style)` to `line`, merging with the previous span if styles match.
fn push_styled_span(
    line: &mut Vec<ratatui::text::Span<'static>>,
    text: String,
    style: ratatui::style::Style,
) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = line.last_mut() {
        if last.style == style {
            last.content.to_mut().push_str(&text);
            return;
        }
    }
    line.push(ratatui::text::Span::styled(text, style));
}

/// Word-wraps a single line of styled spans to `max_width` terminal columns,
/// preserving styles across wrapped lines and hard-breaking oversized tokens.
fn wrap_styled_spans(
    spans: Vec<ratatui::text::Span<'static>>,
    max_width: u16,
) -> Vec<Vec<ratatui::text::Span<'static>>> {
    use unicode_width::UnicodeWidthChar;

    let max_w = max_width as usize;
    if max_w == 0 {
        return vec![Vec::new()];
    }

    // Split spans into alternating whitespace / non-whitespace styled tokens.
    #[derive(Clone)]
    struct StyledChunk {
        text: String,
        style: ratatui::style::Style,
    }
    struct Token {
        is_ws: bool,
        width: usize,
        chunks: Vec<StyledChunk>,
    }

    let mut tokens: Vec<Token> = Vec::new();
    let mut cur_ws: Option<bool> = None;
    let mut cur_chunks: Vec<StyledChunk> = Vec::new();
    let mut cur_tok_w: usize = 0;

    for sp in spans {
        let style = sp.style;
        let mut buf = String::new();
        let mut buf_w = 0usize;
        for ch in sp.content.chars() {
            let is_ws = ch.is_whitespace();
            let cw = UnicodeWidthChar::width(ch).unwrap_or(0);
            match cur_ws {
                Some(prev_ws) if prev_ws == is_ws => {
                    buf.push(ch);
                    buf_w += cw;
                }
                Some(prev_ws) => {
                    if !buf.is_empty() {
                        cur_chunks.push(StyledChunk {
                            text: std::mem::take(&mut buf),
                            style,
                        });
                        cur_tok_w += buf_w;
                    }
                    tokens.push(Token {
                        is_ws: prev_ws,
                        width: cur_tok_w,
                        chunks: std::mem::take(&mut cur_chunks),
                    });
                    cur_tok_w = 0;
                    cur_ws = Some(is_ws);
                    buf.push(ch);
                    buf_w = cw;
                }
                None => {
                    cur_ws = Some(is_ws);
                    buf.push(ch);
                    buf_w = cw;
                }
            }
        }
        if !buf.is_empty() {
            cur_chunks.push(StyledChunk { text: buf, style });
            cur_tok_w += buf_w;
        }
    }
    if let Some(is_ws) = cur_ws {
        tokens.push(Token {
            is_ws,
            width: cur_tok_w,
            chunks: cur_chunks,
        });
    }

    if tokens.is_empty() {
        return vec![Vec::new()];
    }

    let mut lines: Vec<Vec<ratatui::text::Span<'static>>> = Vec::new();
    let mut cur_line: Vec<ratatui::text::Span<'static>> = Vec::new();
    let mut cur_w: usize = 0;

    for tok in tokens {
        if tok.is_ws {
            // Preserve intentional leading indentation on the first output line,
            // while still stripping inter-word spaces at the start of wrapped
            // continuation lines.
            if cur_w == 0 && !lines.is_empty() {
                continue;
            }
            if cur_w + tok.width <= max_w {
                for ch in tok.chunks {
                    push_styled_span(&mut cur_line, ch.text, ch.style);
                }
                cur_w += tok.width;
            } else if cur_w > 0 {
                trim_trailing_ws(&mut cur_line);
                if !cur_line.is_empty() {
                    lines.push(std::mem::take(&mut cur_line));
                }
                cur_w = 0;
            }
            continue;
        }

        if tok.width <= max_w {
            if cur_w > 0 && cur_w + tok.width > max_w {
                trim_trailing_ws(&mut cur_line);
                if !cur_line.is_empty() {
                    lines.push(std::mem::take(&mut cur_line));
                }
                cur_w = 0;
            }
            for ch in tok.chunks {
                push_styled_span(&mut cur_line, ch.text, ch.style);
            }
            cur_w += tok.width;
        } else {
            // Oversized token: start on a fresh line if needed, then break char-by-char.
            if cur_w > 0 {
                trim_trailing_ws(&mut cur_line);
                if !cur_line.is_empty() {
                    lines.push(std::mem::take(&mut cur_line));
                }
                cur_w = 0;
            }
            for chunk in tok.chunks {
                let mut part = String::new();
                let mut part_w = 0usize;
                for c in chunk.text.chars() {
                    let cw = UnicodeWidthChar::width(c).unwrap_or(0);
                    if cur_w + part_w + cw > max_w && (cur_w + part_w) > 0 {
                        push_styled_span(&mut cur_line, std::mem::take(&mut part), chunk.style);
                        lines.push(std::mem::take(&mut cur_line));
                        cur_w = 0;
                        part_w = 0;
                    }
                    part.push(c);
                    part_w += cw;
                }
                if !part.is_empty() {
                    push_styled_span(&mut cur_line, part, chunk.style);
                    cur_w += part_w;
                }
            }
        }
    }

    if !cur_line.is_empty() || lines.is_empty() {
        lines.push(cur_line);
    }
    lines
}

/// Renders one clipped line of styled spans at `(area.x..area.x+area.width, y)`.
fn render_styled_span_line(
    area_x: u16,
    area_width: u16,
    y: u16,
    spans: &[ratatui::text::Span<'_>],
    align: bashmenu_core::Align,
    dir: bashmenu_core::TextDir,
    buf: &mut ratatui::buffer::Buffer,
) {
    use unicode_width::UnicodeWidthStr;

    let total_vis: u16 = spans
        .iter()
        .map(|sp| UnicodeWidthStr::width(sp.content.as_ref()) as u16)
        .sum();
    let shown_vis = total_vis.min(area_width);
    let mut x = match bashmenu_core::resolve_align(align, dir) {
        bashmenu_core::ResolvedAlign::Left => area_x,
        bashmenu_core::ResolvedAlign::Center => {
            area_x.saturating_add(area_width.saturating_sub(shown_vis) / 2)
        }
        bashmenu_core::ResolvedAlign::Right => {
            area_x.saturating_add(area_width.saturating_sub(shown_vis))
        }
    };
    let max_x = area_x.saturating_add(area_width);
    for sp in spans {
        if x >= max_x {
            break;
        }
        let avail = (max_x - x) as usize;
        let mut clipped = String::new();
        let mut used = 0usize;
        for ch in sp.content.chars() {
            let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
            if used + cw > avail {
                break;
            }
            clipped.push(ch);
            used += cw;
        }
        if !clipped.is_empty() {
            buf.set_string(x, y, &clipped, sp.style);
            x = x.saturating_add(used as u16);
        }
    }
}

/// Renders static layout text with BBCode (and translated inline HTML) styling,
/// respecting horizontal alignment and `overflow` (`Wrap`, `Marquee`, or
/// single-line clip). Returns the number of terminal rows rendered.
#[allow(clippy::too_many_arguments)]
/// Measures how many terminal rows a slice of expanded plugin/static lines will
/// occupy inside `width` columns under `overflow`.
fn measure_expanded_lines_rows(
    lines: &[String],
    width: u16,
    overflow: OverflowMode,
    base_style: ratatui::style::Style,
    text_ctx: Option<&LayoutTextContext<'_>>,
) -> u16 {
    if width == 0 {
        return 0;
    }
    if overflow != OverflowMode::Wrap {
        return lines.len().min(u16::MAX as usize) as u16;
    }
    let mut total: u16 = 0;
    for raw_line in lines {
        let resolved = resolve_layout_text(raw_line, text_ctx);
        for seg in resolved.split('\n') {
            let spans = crate::bbcode::parse_bbcode_spans(seg, base_style)
                .into_iter()
                .map(|sp| ratatui::text::Span::styled(sp.content.into_owned(), sp.style))
                .collect();
            let wrapped = wrap_styled_spans(spans, width);
            total = total.saturating_add((wrapped.len().max(1)).min(u16::MAX as usize) as u16);
        }
    }
    total
}

#[allow(clippy::too_many_arguments)]
fn render_styled_static_text(
    area: ratatui::layout::Rect,
    txt: &str,
    align: bashmenu_core::Align,
    overflow: OverflowMode,
    dir: bashmenu_core::TextDir,
    base_style: ratatui::style::Style,
    text_ctx: Option<&LayoutTextContext<'_>>,
    buf: &mut ratatui::buffer::Buffer,
) -> u16 {
    render_styled_static_text_valigned(
        area,
        txt,
        align,
        bashmenu_core::VAlign::Top,
        overflow,
        dir,
        base_style,
        text_ctx,
        buf,
    )
}

#[allow(clippy::too_many_arguments)]
fn render_styled_static_text_valigned(
    area: ratatui::layout::Rect,
    txt: &str,
    align: bashmenu_core::Align,
    valign: bashmenu_core::VAlign,
    overflow: OverflowMode,
    dir: bashmenu_core::TextDir,
    base_style: ratatui::style::Style,
    text_ctx: Option<&LayoutTextContext<'_>>,
    buf: &mut ratatui::buffer::Buffer,
) -> u16 {
    if area.width == 0 || area.height == 0 {
        return 0;
    }
    let resolved = resolve_layout_text(txt, text_ctx);
    if overflow == OverflowMode::Wrap {
        let mut wrapped_lines: Vec<Vec<ratatui::text::Span<'static>>> = Vec::new();
        for raw_line in resolved.split('\n') {
            let spans = crate::bbcode::parse_bbcode_spans(raw_line, base_style)
                .into_iter()
                .map(|sp| ratatui::text::Span::styled(sp.content.into_owned(), sp.style))
                .collect();
            wrapped_lines.extend(wrap_styled_spans(spans, area.width));
        }
        let count = wrapped_lines.len().min(area.height as usize);
        let start_y = area.y.saturating_add(bashmenu_core::valign_offset(
            valign,
            area.height,
            count as u16,
        ));
        for (idx, line_spans) in wrapped_lines.into_iter().take(count).enumerate() {
            render_styled_span_line(
                area.x,
                area.width,
                start_y.saturating_add(idx as u16),
                &line_spans,
                align,
                dir,
                buf,
            );
        }
        return count as u16;
    }

    let y = area
        .y
        .saturating_add(bashmenu_core::valign_offset(valign, area.height, 1));
    if overflow == OverflowMode::Marquee {
        let single_line = resolved.replace(['\r', '\n'], " ");
        let stripped = crate::bbcode::strip_bbcode(&single_line);
        let vis_w = unicode_width::UnicodeWidthStr::width(stripped.as_str());
        if vis_w > area.width as usize {
            if let Some(ctx) = text_ctx {
                if let Some(flag) = ctx.marquee_overflow {
                    flag.set(true);
                }
            }
            let offset = text_ctx.map(|c| c.marquee_offset).unwrap_or(0);
            let mq_char = text_ctx.and_then(|c| c.marquee_char).unwrap_or(" ");
            let mq_gap = text_ctx.and_then(|c| c.marquee_gap).unwrap_or(3);
            let sliced = crate::marquee::get_marquee_slice(
                &stripped,
                area.width as usize,
                offset,
                mq_char,
                mq_gap,
            );
            let spans = vec![ratatui::text::Span::styled(sliced, base_style)];
            render_styled_span_line(area.x, area.width, y, &spans, align, dir, buf);
            return 1;
        }
    }

    let spans = crate::bbcode::parse_bbcode_spans(&resolved, base_style);
    render_styled_span_line(area.x, area.width, y, &spans, align, dir, buf);
    1
}

/// Returns the vertical border overhead (top/bottom rows) for a [`SectionBorder`].
const fn section_border_rows(border: SectionBorder) -> u16 {
    section_border_vertical_overhead(border)
}

/// Computes the intrinsic vertical content height (in terminal rows, excluding
/// the section's own outer border) of a generic HTML layout section.
///
/// Effective `<object type="clock" ... />` settings after applying theme
/// `widget-clock:` overrides over HTML layout attributes and built-in defaults.
#[derive(Debug, Clone)]
struct ResolvedClockSettings<'a> {
    use_12h: bool,
    show_seconds: bool,
    blink: bool,
    font: crate::big_font::BigFontStyle,
    show_date: bool,
    date_font: Option<crate::unicode_font::UnicodeFont>,
    align: bashmenu_core::Align,
    align_explicit: bool,
    color_token: Option<&'a str>,
    timezone: Option<&'a str>,
    label: Option<&'a str>,
    show_timezone: ClockShowTimezone,
    label_pos: ClockLabelPos,
}

fn parse_clock_align_str(s: &str) -> Option<bashmenu_core::Align> {
    match s.trim().to_ascii_lowercase().as_str() {
        "left" | "start" => Some(bashmenu_core::Align::Left),
        "center" | "centre" | "middle" => Some(bashmenu_core::Align::Center),
        "right" | "end" => Some(bashmenu_core::Align::Right),
        _ => None,
    }
}

fn format_clock_label_text(clock: &ResolvedClockSettings<'_>) -> Option<String> {
    let tz_info = bashmenu_core::resolve_timezone_display_info(clock.timezone);
    let custom = clock.label.map(str::trim).filter(|s| !s.is_empty());
    let show_offset = match clock.show_timezone {
        ClockShowTimezone::Auto => {
            tz_info.is_explicit_tz
                && (clock.show_date || custom.is_some() || clock.label_pos != ClockLabelPos::Inline)
        }
        ClockShowTimezone::True => true,
        ClockShowTimezone::False => false,
    };
    match (custom, show_offset) {
        (Some(lbl), true) => {
            if lbl
                .to_ascii_uppercase()
                .contains(&tz_info.offset_label.to_ascii_uppercase())
            {
                Some(lbl.to_string())
            } else {
                Some(format!("{lbl} ({})", tz_info.offset_label))
            }
        }
        (Some(lbl), false) => Some(lbl.to_string()),
        (None, true) => {
            if tz_info.place_name.is_empty() {
                Some(tz_info.offset_label)
            } else {
                Some(format!("{} ({})", tz_info.place_name, tz_info.offset_label))
            }
        }
        (None, false) => None,
    }
}

/// Computes the natural row height for a resolved `<object type="clock" />`
/// including optional date and `top`/`bottom`/`inline` label rows.
fn clock_natural_height(clock: &ResolvedClockSettings<'_>) -> u16 {
    let has_label = format_clock_label_text(clock).is_some();
    let extra_rows = match (clock.show_date, has_label, clock.label_pos) {
        (true, true, ClockLabelPos::Top | ClockLabelPos::Bottom) => 2u16,
        (true, _, _) => 1u16,
        (false, true, ClockLabelPos::Inline | ClockLabelPos::Top | ClockLabelPos::Bottom) => 1u16,
        _ => 0u16,
    };
    (clock.font.row_height() as u16).saturating_add(extra_rows)
}

fn resolve_clock_settings<'a>(
    styles: Option<&'a ResolvedThemeStyles>,
    cell: &'a CellDef,
    inherited_token: Option<&'a str>,
) -> ResolvedClockSettings<'a> {
    let clock_id = cell.clock_id.as_deref().or(cell.id.as_deref());
    let wc = styles.and_then(|s| s.widget_clock_for(clock_id));
    let use_12h = wc
        .and_then(|c| c.format.as_deref())
        .or_else(|| cell.object_attrs.get("format").map(String::as_str))
        .map(|v| v.trim().eq_ignore_ascii_case("12h"))
        .unwrap_or(false);
    let show_seconds = wc.and_then(|c| c.seconds).unwrap_or_else(|| {
        cell.object_attrs
            .get("seconds")
            .map(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "false" | "0" | "no"))
            .unwrap_or(true)
    });
    let blink = wc.and_then(|c| c.blink).unwrap_or_else(|| {
        cell.object_attrs
            .get("blink")
            .map(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "false" | "0" | "no"))
            .unwrap_or(true)
    });
    let font_attr = wc.and_then(|c| c.font.as_deref()).or_else(|| {
        cell.object_attrs
            .get("font")
            .or_else(|| cell.object_attrs.get("style"))
            .map(String::as_str)
    });
    let font = crate::big_font::BigFontStyle::parse_or_default(
        font_attr,
        crate::big_font::BigFontStyle::Led,
    );
    let show_date = wc.and_then(|c| c.date).unwrap_or_else(|| {
        cell.object_attrs
            .get("date")
            .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes"))
            .unwrap_or(false)
    });
    let date_font = wc
        .and_then(|c| c.date_font.as_deref())
        .or_else(|| cell.object_attrs.get("date-font").map(String::as_str))
        .and_then(crate::big_font::parse_clock_date_font)
        .flatten();
    let theme_align = wc
        .and_then(|c| c.align.as_deref())
        .and_then(parse_clock_align_str);
    let align_explicit = theme_align.is_some() || cell.align_explicit;
    let align = theme_align.unwrap_or(cell.align);
    let color_token = wc
        .and_then(|c| c.color_token.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(inherited_token);
    let timezone = wc
        .and_then(|c| c.timezone.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            cell.object_attrs
                .get("timezone")
                .map(String::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        });
    let label = wc
        .and_then(|c| c.label.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            cell.object_attrs
                .get("label")
                .map(String::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        });
    let show_timezone = wc
        .and_then(|c| c.show_timezone.as_deref())
        .and_then(ClockShowTimezone::parse)
        .or_else(|| {
            cell.object_attrs
                .get("show-timezone")
                .and_then(|s| ClockShowTimezone::parse(s))
        })
        .unwrap_or_default();
    let label_pos = wc
        .and_then(|c| c.label_pos.as_deref())
        .and_then(ClockLabelPos::parse)
        .or_else(|| {
            cell.object_attrs
                .get("label-pos")
                .and_then(|s| ClockLabelPos::parse(s))
        })
        .unwrap_or_default();

    ResolvedClockSettings {
        use_12h,
        show_seconds,
        blink,
        font,
        show_date,
        date_font,
        align,
        align_explicit,
        color_token,
        timezone,
        label,
        show_timezone,
        label_pos,
    }
}

/// Big-font `<object type="clock" ... />` and `<object type="banner" ... />`
/// cells report their font's real row height (plus 1 row for `date="true"` on
/// clocks) instead of collapsing to 1 row when `height="auto"` is used.
pub fn natural_section_content_height(sec: &SectionDef) -> u16 {
    natural_section_content_height_with_styles(sec, None)
}

/// Like [`natural_section_content_height`], but also applies per-theme
/// `widget-clock:` overrides from `styles` when measuring `<object type="clock" />`.
pub fn natural_section_content_height_with_styles(
    sec: &SectionDef,
    styles: Option<&ResolvedThemeStyles>,
) -> u16 {
    natural_section_content_height_with_context(sec, styles, None)
}

/// Measures the number of terminal rows a static/plugin text cell needs at `max_width`.
fn measure_static_cell_rows(
    txt: &str,
    overflow: OverflowMode,
    max_width: Option<u16>,
    text_ctx: Option<&LayoutTextContext<'_>>,
) -> u16 {
    let base = ratatui::style::Style::default();
    let plugin_outputs = text_ctx.and_then(|c| c.plugin_outputs);
    let plugin_in_flight = text_ctx.and_then(|c| c.plugin_in_flight);
    let spinner_style = text_ctx.map(|c| c.spinner_style).unwrap_or_default();
    if let Some(lines) =
        expand_plugin_lines_with_loading(txt, plugin_outputs, plugin_in_flight, spinner_style)
    {
        if overflow != OverflowMode::Wrap {
            return lines.len() as u16;
        }
        let Some(w) = max_width.filter(|&w| w > 0) else {
            return lines.len() as u16;
        };
        let mut total: u16 = 0;
        for line in lines {
            let resolved = resolve_layout_text(&line, text_ctx);
            for raw_line in resolved.split('\n') {
                let spans = crate::bbcode::parse_bbcode_spans(raw_line, base)
                    .into_iter()
                    .map(|sp| ratatui::text::Span::styled(sp.content.into_owned(), sp.style))
                    .collect();
                total = total.saturating_add(wrap_styled_spans(spans, w).len() as u16);
            }
        }
        return total;
    }

    if overflow != OverflowMode::Wrap {
        return 1;
    }
    let Some(w) = max_width.filter(|&w| w > 0) else {
        return 1;
    };
    let resolved = resolve_layout_text(txt, text_ctx);
    let mut total: u16 = 0;
    for raw_line in resolved.split('\n') {
        let spans = crate::bbcode::parse_bbcode_spans(raw_line, base)
            .into_iter()
            .map(|sp| ratatui::text::Span::styled(sp.content.into_owned(), sp.style))
            .collect();
        total = total.saturating_add(wrap_styled_spans(spans, w).len() as u16);
    }
    total.max(1)
}

/// Like [`natural_section_content_height_with_styles`], but also expands `{plugin:...}`
/// placeholders using `plugin_outputs` when measuring `height="auto"` plugin sections.
pub fn natural_section_content_height_with_context(
    sec: &SectionDef,
    styles: Option<&ResolvedThemeStyles>,
    plugin_outputs: Option<&std::collections::HashMap<String, Vec<String>>>,
) -> u16 {
    let ctx = plugin_outputs.map(|po| LayoutTextContext {
        plugin_outputs: Some(po),
        ..LayoutTextContext::default()
    });
    natural_section_content_height_for_width(sec, styles, ctx.as_ref(), None)
}

/// Like [`natural_section_content_height_with_context`], and when `avail_width` is
/// `Some(w)`, measures wrapped row counts for `OverflowMode::Wrap` static/plugin cells.
pub fn natural_section_content_height_for_width(
    sec: &SectionDef,
    styles: Option<&ResolvedThemeStyles>,
    text_ctx: Option<&LayoutTextContext<'_>>,
    avail_width: Option<u16>,
) -> u16 {
    fn cell_height(
        cell: &CellDef,
        styles: Option<&ResolvedThemeStyles>,
        text_ctx: Option<&LayoutTextContext<'_>>,
        avail_width: Option<u16>,
    ) -> u16 {
        let border_h =
            section_border_rows(cell.border).saturating_add(cell.padding.vertical_overhead());
        let inner_w = avail_width.map(|w| {
            w.saturating_sub(section_border_cols(cell.border))
                .saturating_sub(cell.padding.horizontal_overhead())
        });
        if !cell.children.is_empty() {
            let children_h: u16 = cell
                .children
                .iter()
                .fold(0u16, |acc, child| {
                    let child_h = match child.height {
                        SizeSpec::Fixed(n) => n.saturating_add(section_border_rows(child.border)),
                        _ => natural_section_content_height_for_width(
                            child, styles, text_ctx, inner_w,
                        )
                        .saturating_add(section_border_rows(child.border)),
                    };
                    acc.saturating_add(child_h)
                })
                .max(1);
            return children_h.saturating_add(border_h);
        }

        let font_attr = cell
            .object_attrs
            .get("font")
            .or_else(|| cell.object_attrs.get("style"))
            .map(String::as_str);

        let inner_h = match cell.slot.as_deref() {
            Some("clock") => {
                let clock = resolve_clock_settings(styles, cell, None);
                clock_natural_height(&clock)
            }
            Some("banner") => {
                let font = crate::big_font::BigFontStyle::parse_or_default(
                    font_attr,
                    crate::big_font::BigFontStyle::Block,
                );
                font.row_height() as u16
            }
            _ => {
                if let Some(txt) = cell.static_text.as_deref() {
                    return measure_static_cell_rows(txt, cell.overflow, inner_w, text_ctx)
                        .saturating_add(border_h);
                }
                1
            }
        };
        inner_h.saturating_add(border_h)
    }

    match &sec.kind {
        SectionKind::TableBody(rows) if !rows.is_empty() => rows
            .iter()
            .fold(0u16, |acc, row| {
                let row_w = avail_width.map(|w| {
                    w.saturating_sub(section_border_cols(sec.border))
                        .saturating_sub(sec.padding.horizontal_overhead())
                        .saturating_sub(row.padding.horizontal_overhead())
                });
                let row_h = match row_w {
                    Some(rw) if rw > 0 => {
                        let solved = solver::solve_row_cells_2d_with_ctx(
                            ratatui::layout::Rect::new(0, 0, rw, 1),
                            &row.cells,
                            bashmenu_core::TextDir::Ltr,
                            styles,
                            text_ctx,
                        );
                        solved
                            .into_iter()
                            .map(|(idx, rect)| {
                                cell_height(&row.cells[idx], styles, text_ctx, Some(rect.width))
                            })
                            .max()
                            .unwrap_or(0)
                    }
                    Some(_) => row
                        .cells
                        .iter()
                        .map(|c| cell_height(c, styles, text_ctx, Some(0)))
                        .max()
                        .unwrap_or(0),
                    None => row
                        .cells
                        .iter()
                        .map(|c| cell_height(c, styles, text_ctx, None))
                        .max()
                        .unwrap_or(0),
                }
                .saturating_add(row.padding.vertical_overhead());
                acc.saturating_add(row_h)
            })
            .saturating_add(sec.padding.vertical_overhead()),
        SectionKind::TableBody(_) | SectionKind::Widget { .. } => {
            1u16.saturating_add(sec.padding.vertical_overhead())
        }
    }
}

/// Returns the horizontal border overhead (left/right columns) for a [`SectionBorder`].
const fn section_border_cols(border: SectionBorder) -> u16 {
    section_border_horizontal_overhead(border)
}

/// Computes the intrinsic horizontal display width (in terminal columns,
/// including the cell's own border overhead) for a rigid HTML layout cell.
///
/// Returns `Some(width)` for rigid content (big-font `<object type="clock" />`,
/// `<object type="banner" />`, static text, or nested tables composed solely of
/// rigid content) so `width="auto"` columns claim their real natural width
/// first instead of blindly splitting 50/50 or eating 100% of the row.
///
/// Returns `None` for flexible/dynamic cells (columns containing `#menu`,
/// `#plugins`, `#active_tag`, `<hr>`, scrollable sections, or empty spacers)
/// so they expand to share the remaining horizontal width.
pub fn natural_cell_content_width(
    cell: &CellDef,
    text_ctx: Option<&LayoutTextContext<'_>>,
) -> Option<u16> {
    natural_cell_content_width_with_styles(cell, text_ctx, None)
}

/// Like [`natural_cell_content_width`], but applies per-theme `widget-clock:`
/// overrides from `styles` when measuring `<object type="clock" />`.
pub fn natural_cell_content_width_with_styles(
    cell: &CellDef,
    text_ctx: Option<&LayoutTextContext<'_>>,
    styles: Option<&ResolvedThemeStyles>,
) -> Option<u16> {
    use unicode_width::UnicodeWidthStr;

    let border_w =
        section_border_cols(cell.border).saturating_add(cell.padding.horizontal_overhead());

    if !cell.children.is_empty() {
        let mut max_child_w: u16 = 0;
        for child in &cell.children {
            let is_dynamic_id = child.id.as_deref().is_some_and(|id| {
                id.eq_ignore_ascii_case("menu")
                    || id.eq_ignore_ascii_case("plugins")
                    || id.eq_ignore_ascii_case("active_tag")
            });
            if is_dynamic_id
                || !matches!(child.scroll, ScrollMode::None)
                || child.standalone_hr().is_some()
            {
                return None;
            }
            let SectionKind::TableBody(rows) = &child.kind else {
                return None;
            };
            let mut sec_w: u16 = 0;
            for row in rows {
                let mut row_w: u16 = 0;
                for c in &row.cells {
                    let cw = match c.width {
                        SizeSpec::Fixed(w) => w,
                        SizeSpec::Auto | SizeSpec::Flex(_) => {
                            natural_cell_content_width_with_styles(c, text_ctx, styles)?
                        }
                        SizeSpec::Percent(_) => return None,
                    };
                    row_w = row_w.saturating_add(cw);
                }
                sec_w = sec_w.max(row_w.saturating_add(row.padding.horizontal_overhead()));
            }
            let total_sec_w = sec_w
                .saturating_add(section_border_cols(child.border))
                .saturating_add(child.padding.horizontal_overhead());
            max_child_w = max_child_w.max(total_sec_w);
        }
        return if max_child_w > 0 {
            Some(max_child_w.saturating_add(border_w))
        } else {
            None
        };
    }

    if cell.hr.is_some() {
        return None;
    }

    let font_attr = cell
        .object_attrs
        .get("font")
        .or_else(|| cell.object_attrs.get("style"))
        .map(String::as_str);

    match cell.slot.as_deref() {
        Some("clock") => {
            let clock = resolve_clock_settings(styles, cell, None);
            // Use a fixed widest sample string so the column width never jitters as time ticks.
            let sample = match (clock.use_12h, clock.show_seconds) {
                (true, true) => "12:00:00 PM",
                (true, false) => "12:00 PM",
                (false, true) => "23:59:59",
                (false, false) => "23:59",
            };
            let clock_w = crate::big_font::render_big_text(sample, clock.font)
                .iter()
                .map(|line| UnicodeWidthStr::width(line.as_str()) as u16)
                .max()
                .unwrap_or(sample.len() as u16);
            let label_text = format_clock_label_text(&clock);
            let label_w = label_text
                .as_deref()
                .map(|s| UnicodeWidthStr::width(s) as u16)
                .unwrap_or(0);
            let date_w = if clock.show_date {
                let raw_date =
                    bashmenu_core::current_clock_in_timezone(clock.timezone).format_date_line();
                let date_line = match clock.date_font {
                    Some(uf) if crate::unicode_font::unicode_fonts_enabled() => {
                        crate::big_font::format_clock_date_with_unicode_font(&raw_date, uf)
                    }
                    _ => raw_date,
                };
                let base_w = (UnicodeWidthStr::width(date_line.as_str()) as u16).max(24);
                if label_w > 0 && clock.label_pos == ClockLabelPos::Inline {
                    base_w.saturating_add(3).saturating_add(label_w)
                } else {
                    base_w
                }
            } else {
                0
            };
            let content_w = if label_w > 0
                && matches!(
                    clock.label_pos,
                    ClockLabelPos::Left
                        | ClockLabelPos::Right
                        | ClockLabelPos::Start
                        | ClockLabelPos::End
                ) {
                clock_w
                    .max(date_w)
                    .saturating_add(2)
                    .saturating_add(label_w)
            } else {
                clock_w.max(date_w).max(label_w)
            };
            Some(content_w.saturating_add(border_w))
        }
        Some("banner") => {
            let font = crate::big_font::BigFontStyle::parse_or_default(
                font_attr,
                crate::big_font::BigFontStyle::Block,
            );
            let raw = cell
                .object_attrs
                .get("text")
                .map(String::as_str)
                .unwrap_or("BASHMENU");
            let resolved = resolve_layout_text(raw, text_ctx);
            let banner_w = crate::big_font::render_big_text(&resolved, font)
                .iter()
                .map(|line| UnicodeWidthStr::width(line.as_str()) as u16)
                .max()
                .unwrap_or(resolved.len() as u16);
            Some(banner_w.max(1).saturating_add(border_w))
        }
        Some(s) if s.eq_ignore_ascii_case("spinner") => {
            let default_style = text_ctx.map(|c| c.spinner_style).unwrap_or_default();
            let sp_style = cell
                .object_attrs
                .get("style")
                .and_then(|v| crate::spinner::SpinnerStyle::parse(v))
                .unwrap_or(default_style);
            let frame_w =
                sp_style.max_display_width(crate::unicode_font::unicode_fonts_enabled()) as u16;
            let raw_label = cell
                .object_attrs
                .get("label")
                .or_else(|| cell.object_attrs.get("text"))
                .or(cell.object_data.as_ref())
                .or(cell.static_text.as_ref())
                .map(String::as_str)
                .unwrap_or("");
            let label_w = if raw_label.is_empty() {
                0u16
            } else {
                let resolved = resolve_layout_text(raw_label, text_ctx);
                (UnicodeWidthStr::width(resolved.as_str()) as u16).saturating_add(1)
            };
            Some(
                frame_w
                    .saturating_add(label_w)
                    .max(1)
                    .saturating_add(border_w),
            )
        }
        Some(_) => None,
        None => cell
            .static_text
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .map(|t| {
                let resolved = resolve_layout_text(t, text_ctx);
                let visible = crate::bbcode::strip_bbcode(&resolved);
                (UnicodeWidthStr::width(visible.as_str()) as u16)
                    .max(1)
                    .saturating_add(border_w)
            }),
    }
}

/// Dynamic text-expansion context passed into generic HTML layout sections
/// (`<object type="banner" text="..." />` and static `<td>...</td>` cells).
#[derive(Debug, Default)]
pub struct LayoutTextContext<'a> {
    /// Active menu or submenu title (`{menu.title}`).
    pub menu_title: Option<String>,
    /// Currently selected item's clean label (`{menu.item}`).
    pub menu_item: Option<String>,
    /// Currently selected item's `[...]` right-aligned tag text without outer brackets (`{menu.data}`).
    pub menu_data: Option<String>,
    /// Breadcrumb trail across the navigation stack (`{menu.path}`).
    pub menu_path: Option<String>,
    /// Currently selected item's shortcut key (`{menu.shortcut}`).
    pub menu_shortcut: Option<String>,
    /// 1-based position of the selected item among selectable items (`{menu.index}`).
    pub menu_index: Option<usize>,
    /// Total selectable items in the current menu (`{menu.count}`).
    pub menu_count: Option<usize>,
    /// Submenu nesting depth, `0` at root (`{menu.depth}`).
    pub menu_depth: Option<usize>,
    /// Optional safe macro context for standard BashMenu placeholders (`{user}`, `{host}`, `{theme}`, etc.).
    pub macro_ctx: Option<&'a bashmenu_core::MacroContext<'a>>,
    /// Cached output lines for `{plugin:<script>}` placeholders.
    pub plugin_outputs: Option<&'a std::collections::HashMap<String, Vec<String>>>,
    /// Plugin command keys currently executing in background threads.
    pub plugin_in_flight: Option<&'a std::collections::HashSet<String>>,
    /// Active spinner animation style for loading placeholders and `<object type="spinner">`.
    pub spinner_style: crate::spinner::SpinnerStyle,
    /// Current marquee column scroll offset (used by `overflow="marquee"` cells).
    pub marquee_offset: usize,
    /// Spacer character used between marquee cycles (defaults to `" "` when `None`).
    pub marquee_char: Option<&'a str>,
    /// Spacer repetition count between marquee cycles (defaults to `3` when `None`).
    pub marquee_gap: Option<usize>,
    /// Optional flag set to `true` when an `overflow="marquee"` cell overflows
    /// its available width, signaling the caller to keep ticking the marquee timer.
    pub marquee_overflow: Option<&'a std::cell::Cell<bool>>,
}

/// Expands `{plugin:<script>}` placeholders in `raw` using cached plugin output lines.
///
/// Returns `None` when `raw` does not contain any `{plugin:...}` placeholder.
pub fn expand_plugin_lines(
    raw: &str,
    plugin_outputs: Option<&std::collections::HashMap<String, Vec<String>>>,
) -> Option<Vec<String>> {
    expand_plugin_lines_with_loading(
        raw,
        plugin_outputs,
        None,
        crate::spinner::SpinnerStyle::Braille,
    )
}

/// Expands `{plugin:<script>}` placeholders in `raw`, showing an animated
/// `<spinner> Loading...` placeholder for uncached plugins that are currently
/// executing in the background.
pub fn expand_plugin_lines_with_loading(
    raw: &str,
    plugin_outputs: Option<&std::collections::HashMap<String, Vec<String>>>,
    plugin_in_flight: Option<&std::collections::HashSet<String>>,
    spinner_style: crate::spinner::SpinnerStyle,
) -> Option<Vec<String>> {
    fn find_next_plugin(s: &str) -> Option<(usize, usize, &str)> {
        let start = s.find("{plugin:")?;
        let after = &s[start + "{plugin:".len()..];
        let mut depth = 1usize;
        let mut end_rel = None;
        for (idx, ch) in after.char_indices() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        end_rel = Some(idx);
                        break;
                    }
                }
                _ => {}
            }
        }
        let end = end_rel?;
        let key = after[..end].trim();
        let full_end = start + "{plugin:".len() + end + 1;
        Some((start, full_end, key))
    }

    let (first_start, first_end, first_key) = find_next_plugin(raw)?;
    let prefix = &raw[..first_start];
    let rest = &raw[first_end..];
    if prefix.is_empty() && rest.is_empty() {
        let cached = plugin_outputs
            .and_then(|map| map.get(first_key))
            .filter(|v| !v.is_empty())
            .cloned();
        if let Some(lines) = cached {
            return Some(lines);
        }
        if plugin_in_flight.is_some_and(|set| set.contains(first_key)) {
            return Some(vec![format!(
                "[dim]{} Loading...[/dim]",
                spinner_style.current_frame()
            )]);
        }
        return Some(Vec::new());
    }

    let mut current = raw.to_string();
    let mut any_non_empty = false;
    while let Some((start, end, key)) = find_next_plugin(&current) {
        let replacement = plugin_outputs
            .and_then(|map| map.get(key))
            .filter(|v| !v.is_empty())
            .map(|v| {
                any_non_empty = true;
                v.join("\n")
            })
            .unwrap_or_else(|| {
                if plugin_in_flight.is_some_and(|set| set.contains(key)) {
                    any_non_empty = true;
                    format!("[dim]{} Loading...[/dim]", spinner_style.current_frame())
                } else {
                    String::new()
                }
            });
        current.replace_range(start..end, &replacement);
    }
    if !any_non_empty && current.trim().is_empty() {
        Some(Vec::new())
    } else {
        Some(current.lines().map(str::to_string).collect())
    }
}

/// Resolves `{locale.<key>}`, `{menu.*}`, and safe BashMenu placeholders in
/// HTML layout text (`<object type="banner" text="..." />` and static `<td>` cells).
pub fn resolve_layout_text(raw: &str, text_ctx: Option<&LayoutTextContext<'_>>) -> String {
    let mut out = crate::big_font::resolve_banner_text(raw);
    if let Some(ctx) = text_ctx {
        if out.contains("{menu.") {
            if let Some(ref title) = ctx.menu_title {
                out = out.replace("{menu.title}", title);
            }
            if let Some(ref item) = ctx.menu_item {
                out = out.replace("{menu.item}", item);
            }
            if let Some(ref data) = ctx.menu_data {
                out = out.replace("{menu.data}", data);
            }
            if let Some(ref path) = ctx.menu_path {
                out = out.replace("{menu.path}", path);
            }
            if let Some(ref shortcut) = ctx.menu_shortcut {
                out = out.replace("{menu.shortcut}", shortcut);
            }
            if let Some(index) = ctx.menu_index {
                out = out.replace("{menu.index}", &index.to_string());
            }
            if let Some(count) = ctx.menu_count {
                out = out.replace("{menu.count}", &count.to_string());
            }
            if let Some(depth) = ctx.menu_depth {
                out = out.replace("{menu.depth}", &depth.to_string());
            }
        }
        if let Some(mctx) = ctx.macro_ctx {
            if out.contains('{') {
                out = bashmenu_core::interpolate_placeholders(&out, mctx);
            }
        }
    }
    out
}

/// Renders any generic/non-specialized layout `<tbody>` section (spacers,
/// standalone `<hr />` dividers, bordered boxes, or static `<td>` text rows)
/// inside its solved `rect`.
pub fn render_generic_layout_section(
    rect: ratatui::layout::Rect,
    sec: &SectionDef,
    dir: bashmenu_core::TextDir,
    styles: &ResolvedThemeStyles,
    buf: &mut ratatui::buffer::Buffer,
) {
    render_generic_layout_section_in_window(
        rect,
        sec,
        dir,
        None,
        BorderSpec::None,
        styles,
        None,
        None,
        buf,
    );
}

/// Renders any generic/non-specialized layout `<tbody>` section with dynamic
/// `{menu.*}`, `{locale.*}`, and safe BashMenu placeholder expansion.
pub fn render_generic_layout_section_with_context(
    rect: ratatui::layout::Rect,
    sec: &SectionDef,
    dir: bashmenu_core::TextDir,
    styles: &ResolvedThemeStyles,
    text_ctx: Option<&LayoutTextContext<'_>>,
    buf: &mut ratatui::buffer::Buffer,
) {
    render_generic_layout_section_in_window(
        rect,
        sec,
        dir,
        None,
        BorderSpec::None,
        styles,
        text_ctx,
        None,
        buf,
    );
}

/// Like [`render_generic_layout_section_with_context`], and also records per-cell
/// `(rect, Option<clock_id>, canonical_token_key)` entries for hit-testing and
/// `themeedit` token overlays.
#[allow(clippy::too_many_arguments)]
pub fn render_generic_layout_section_with_hits(
    rect: ratatui::layout::Rect,
    sec: &SectionDef,
    dir: bashmenu_core::TextDir,
    styles: &ResolvedThemeStyles,
    text_ctx: Option<&LayoutTextContext<'_>>,
    out_cell_hits: &mut Vec<(ratatui::layout::Rect, Option<String>, &'static str)>,
    buf: &mut ratatui::buffer::Buffer,
) {
    render_generic_layout_section_in_window(
        rect,
        sec,
        dir,
        None,
        BorderSpec::None,
        styles,
        text_ctx,
        Some(out_cell_hits),
        buf,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_generic_layout_section_in_window(
    rect: ratatui::layout::Rect,
    sec: &SectionDef,
    dir: bashmenu_core::TextDir,
    window_rect: Option<ratatui::layout::Rect>,
    body_border: BorderSpec,
    styles: &ResolvedThemeStyles,
    text_ctx: Option<&LayoutTextContext<'_>>,
    mut out_cell_hits: Option<&mut Vec<(ratatui::layout::Rect, Option<String>, &'static str)>>,
    buf: &mut ratatui::buffer::Buffer,
) {
    if rect.width == 0 || rect.height == 0 {
        return;
    }

    let plugin_id = sec.plugin_widget_id.as_deref();
    let effective_sec_token = plugin_id
        .and_then(|pid| {
            styles
                .plugin_widget_attr(pid, "token")
                .or_else(|| styles.plugin_widget_attr(pid, "color-token"))
        })
        .or(sec.token.as_deref());
    let theme_sec_align = plugin_id
        .and_then(|pid| styles.plugin_widget_attr(pid, "align"))
        .and_then(bashmenu_core::parse_align_value);
    let effective_sec_align = theme_sec_align.or(sec.align);
    let effective_border = plugin_id
        .and_then(|pid| styles.plugin_widget_attr(pid, "border"))
        .map(|raw| parser::parse_section_border(Some(raw)))
        .unwrap_or(sec.border);

    if let Some(hr) = sec.standalone_hr() {
        let hr_valign = match &sec.kind {
            SectionKind::TableBody(rows) => rows
                .first()
                .and_then(|r| {
                    r.cells
                        .iter()
                        .find(|c| c.hr.is_some())
                        .and_then(|c| c.valign)
                        .or(r.valign)
                })
                .or(sec.valign)
                .unwrap_or(bashmenu_core::VAlign::Top),
            SectionKind::Widget { .. } => sec.valign.unwrap_or(bashmenu_core::VAlign::Top),
        };
        let hr_y = rect
            .y
            .saturating_add(bashmenu_core::valign_offset(hr_valign, rect.height, 1));
        let hr_rect = ratatui::layout::Rect::new(rect.x, hr_y, rect.width, 1);
        render_hr_divider(
            hr_rect,
            hr,
            window_rect,
            body_border,
            effective_sec_token,
            styles,
            buf,
        );
        return;
    }

    let inner = match effective_border {
        SectionBorder::None => rect,
        _ => render_section_border_box(rect, effective_border, styles, buf),
    };
    let inner = inset_by_padding(inner, sec.padding);

    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let SectionKind::TableBody(rows) = &sec.kind else {
        return;
    };

    let single_row_big_obj = rows.len() == 1
        && rows[0]
            .cells
            .iter()
            .any(|c| matches!(c.slot.as_deref(), Some("clock") | Some("banner")));

    let plugin_outputs = text_ctx.and_then(|c| c.plugin_outputs);
    let plugin_in_flight = text_ctx.and_then(|c| c.plugin_in_flight);
    let spinner_style = text_ctx.map(|c| c.spinner_style).unwrap_or_default();
    let measure_row_height = |r: &RowTemplate| -> u16 {
        let mut max_cell_h: u16 = 1;
        let row_w = inner.width.saturating_sub(r.padding.horizontal_overhead());
        for c in &r.cells {
            let cw = match c.width {
                SizeSpec::Fixed(fw) => fw.min(row_w),
                SizeSpec::Percent(p) => ((row_w as u32 * p as u32) / 100) as u16,
                _ => row_w,
            };
            let c_inner_w = cw
                .saturating_sub(section_border_cols(c.border))
                .saturating_sub(c.padding.horizontal_overhead());
            let c_content_h = if let Some(txt) = c.static_text.as_deref() {
                if let Some(expanded) = expand_plugin_lines_with_loading(
                    txt,
                    plugin_outputs,
                    plugin_in_flight,
                    spinner_style,
                ) {
                    expanded
                        .iter()
                        .map(|l| measure_static_cell_rows(l, c.overflow, Some(c_inner_w), text_ctx))
                        .fold(0u16, u16::saturating_add)
                } else {
                    measure_static_cell_rows(txt, c.overflow, Some(c_inner_w), text_ctx)
                }
            } else if c
                .slot
                .as_deref()
                .is_some_and(|s| s.eq_ignore_ascii_case("clock"))
            {
                let clock = resolve_clock_settings(Some(styles), c, None);
                clock_natural_height(&clock)
            } else if c
                .slot
                .as_deref()
                .is_some_and(|s| s.eq_ignore_ascii_case("banner"))
            {
                let font_attr = c
                    .object_attrs
                    .get("font")
                    .or_else(|| c.object_attrs.get("style"))
                    .map(String::as_str);
                crate::big_font::BigFontStyle::parse_or_default(
                    font_attr,
                    crate::big_font::BigFontStyle::Block,
                )
                .row_height() as u16
            } else {
                1
            };
            let ch = c_content_h
                .saturating_add(section_border_rows(c.border))
                .saturating_add(c.padding.vertical_overhead());
            max_cell_h = max_cell_h.max(ch);
        }
        max_cell_h.saturating_add(r.padding.vertical_overhead())
    };
    let max_y = inner.y.saturating_add(inner.height);
    let mut cursor_y = if rows.len() > 1 {
        let eff_sec_valign = sec.valign.unwrap_or(bashmenu_core::VAlign::Top);
        if eff_sec_valign != bashmenu_core::VAlign::Top {
            let total_rows_h = rows
                .iter()
                .map(&measure_row_height)
                .fold(0u16, u16::saturating_add);
            inner.y.saturating_add(bashmenu_core::valign_offset(
                eff_sec_valign,
                inner.height,
                total_rows_h.min(inner.height),
            ))
        } else {
            inner.y
        }
    } else {
        inner.y
    };

    for row in rows {
        if cursor_y >= max_y {
            break;
        }
        let avail_h = max_y - cursor_y;
        let row_h = if single_row_big_obj || rows.len() == 1 {
            avail_h
        } else {
            measure_row_height(row).min(avail_h)
        };
        let row_rect = ratatui::layout::Rect::new(inner.x, cursor_y, inner.width, row_h);
        let row_inner = inset_by_padding(row_rect, row.padding);
        if row_inner.width == 0 || row_inner.height == 0 {
            cursor_y = cursor_y.saturating_add(row_h);
            continue;
        }
        let solved_cells = solve_row_cells(row_inner, &row.cells, dir, |cell| {
            let cw = natural_cell_content_width_with_styles(cell, text_ctx, Some(styles))
                .unwrap_or(row_inner.width);
            CellEval {
                visible: true,
                content_width: cw,
            }
        });
        let mut consumed_rows: u16 = 0;
        let mut has_non_plugin_cell = false;
        for (c_idx, raw_c_rect) in solved_cells {
            if raw_c_rect.width == 0 {
                continue;
            }
            let cell = &row.cells[c_idx];
            let border_inner = if cell.border != SectionBorder::None {
                render_section_border_box(raw_c_rect, cell.border, styles, buf)
            } else {
                raw_c_rect
            };
            let c_rect = inset_by_padding(border_inner, cell.padding);
            if c_rect.width == 0 || c_rect.height == 0 {
                continue;
            }
            let cell_bot_overhead = u16::from(cell.border.has_bottom())
                .saturating_add(cell.padding.bottom)
                .saturating_add(row.padding.bottom);
            if let Some(hits) = out_cell_hits.as_deref_mut() {
                if cell.slot.as_deref() == Some("clock") {
                    let cid = cell
                        .clock_id
                        .as_deref()
                        .or(cell.id.as_deref())
                        .unwrap_or("clock")
                        .to_string();
                    let raw_tok = styles
                        .widget_clock_for(Some(&cid))
                        .and_then(|c| c.color_token.as_deref())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .or_else(|| {
                            cell.token
                                .as_deref()
                                .or(row.token.as_deref())
                                .or(effective_sec_token)
                        });
                    let key = canonical_layout_token_key(raw_tok).unwrap_or("accent");
                    hits.push((c_rect, Some(cid), key));
                }
            }
            let eff_valign = cell.valign.or(row.valign).or(sec.valign);
            if let Some(ref hr) = cell.hr {
                has_non_plugin_cell = true;
                let tok = cell
                    .token
                    .as_deref()
                    .or(row.token.as_deref())
                    .or(effective_sec_token);
                let hr_y = c_rect.y.saturating_add(bashmenu_core::valign_offset(
                    eff_valign.unwrap_or(bashmenu_core::VAlign::Top),
                    c_rect.height,
                    1,
                ));
                let hr_rect = ratatui::layout::Rect::new(c_rect.x, hr_y, c_rect.width, 1);
                render_hr_divider(hr_rect, hr, window_rect, body_border, tok, styles, buf);
                consumed_rows = consumed_rows.max(
                    c_rect
                        .y
                        .saturating_sub(row_rect.y)
                        .saturating_add(1)
                        .saturating_add(cell_bot_overhead),
                );
            } else if cell.slot.as_deref().is_some_and(|s| {
                s.eq_ignore_ascii_case("clock")
                    || s.eq_ignore_ascii_case("banner")
                    || s.eq_ignore_ascii_case("spinner")
            }) {
                has_non_plugin_cell = true;
                let tok = cell
                    .token
                    .as_deref()
                    .or(row.token.as_deref())
                    .or(effective_sec_token);
                render_big_object_cell(
                    c_rect,
                    cell,
                    tok,
                    effective_sec_align,
                    eff_valign,
                    dir,
                    styles,
                    text_ctx,
                    buf,
                );
                consumed_rows = consumed_rows.max(
                    c_rect
                        .bottom()
                        .saturating_sub(row_rect.y)
                        .saturating_add(cell_bot_overhead),
                );
            } else if let Some(ref txt) = cell.static_text {
                let st = resolve_layout_token(
                    styles,
                    cell.token
                        .as_deref()
                        .or(row.token.as_deref())
                        .or(effective_sec_token),
                );
                let align = theme_sec_align.unwrap_or_else(|| {
                    if cell.align_explicit {
                        cell.align
                    } else {
                        row.align.or(sec.align).unwrap_or(cell.align)
                    }
                });
                let cell_valign = eff_valign.unwrap_or(bashmenu_core::VAlign::Top);
                if let Some(expanded) = expand_plugin_lines_with_loading(
                    txt,
                    plugin_outputs,
                    plugin_in_flight,
                    spinner_style,
                ) {
                    let cell_max_y = c_rect.bottom().min(max_y);
                    let avail_h = cell_max_y.saturating_sub(c_rect.y);
                    let total_rows = measure_expanded_lines_rows(
                        &expanded,
                        c_rect.width,
                        cell.overflow,
                        st,
                        text_ctx,
                    )
                    .min(avail_h);
                    let mut cur_y = c_rect.y.saturating_add(bashmenu_core::valign_offset(
                        cell_valign,
                        avail_h,
                        total_rows,
                    ));
                    for line in expanded {
                        if cur_y >= cell_max_y {
                            break;
                        }
                        let rem_h = cell_max_y - cur_y;
                        let line_rect = ratatui::layout::Rect::new(
                            c_rect.x,
                            cur_y,
                            c_rect.width,
                            if cell.overflow == OverflowMode::Wrap {
                                rem_h
                            } else {
                                1
                            },
                        );
                        let used = render_styled_static_text(
                            line_rect,
                            &line,
                            align,
                            cell.overflow,
                            dir,
                            st,
                            text_ctx,
                            buf,
                        );
                        cur_y = cur_y.saturating_add(used.max(1));
                    }
                    let total_used = cur_y
                        .saturating_sub(row_rect.y)
                        .saturating_add(cell_bot_overhead);
                    if total_used > 0 {
                        consumed_rows = consumed_rows.max(total_used);
                    }
                } else {
                    has_non_plugin_cell = true;
                    let text_rect = ratatui::layout::Rect::new(
                        c_rect.x,
                        c_rect.y,
                        c_rect.width,
                        c_rect.bottom().min(max_y).saturating_sub(c_rect.y),
                    );
                    let used = render_styled_static_text_valigned(
                        text_rect,
                        txt,
                        align,
                        cell_valign,
                        cell.overflow,
                        dir,
                        st,
                        text_ctx,
                        buf,
                    );
                    let total_used = c_rect
                        .y
                        .saturating_sub(row_rect.y)
                        .saturating_add(used)
                        .saturating_add(cell_bot_overhead);
                    consumed_rows = consumed_rows.max(total_used);
                }
            }
        }
        if consumed_rows == 0 && has_non_plugin_cell {
            consumed_rows = 1;
        }
        cursor_y = cursor_y.saturating_add(consumed_rows);
    }
}

/// Renders an `<object type="clock" ... />`, `<object type="banner" ... />`,
/// or `<object type="spinner" ... />` widget inside `rect`.
#[allow(clippy::too_many_arguments)]
fn render_big_object_cell(
    rect: ratatui::layout::Rect,
    cell: &CellDef,
    token: Option<&str>,
    section_align: Option<bashmenu_core::Align>,
    section_valign: Option<bashmenu_core::VAlign>,
    dir: bashmenu_core::TextDir,
    styles: &ResolvedThemeStyles,
    text_ctx: Option<&LayoutTextContext<'_>>,
    buf: &mut ratatui::buffer::Buffer,
) {
    if rect.width == 0 || rect.height == 0 {
        return;
    }

    use unicode_width::UnicodeWidthStr;
    let font_attr = cell
        .object_attrs
        .get("font")
        .or_else(|| cell.object_attrs.get("style"))
        .map(String::as_str);
    match cell.slot.as_deref().map(str::to_ascii_lowercase).as_deref() {
        Some("clock") => {
            let clock = resolve_clock_settings(Some(styles), cell, token);
            let st = resolve_layout_token(styles, clock.color_token.or(Some("accent")));
            let now = bashmenu_core::current_clock_in_timezone(clock.timezone);
            let time_str = now.format_time(clock.use_12h, clock.show_seconds, false);
            let hide_colons = clock.blink && now.second % 2 == 1;
            let label_text = format_clock_label_text(&clock);
            let eff_clock_align = if clock.align_explicit {
                clock.align
            } else {
                section_align.unwrap_or(clock.align)
            };

            let aligned_x = |area: ratatui::layout::Rect, vis: u16| -> u16 {
                match bashmenu_core::resolve_align(eff_clock_align, dir) {
                    bashmenu_core::ResolvedAlign::Left => area.x,
                    bashmenu_core::ResolvedAlign::Center => {
                        area.x.saturating_add(area.width.saturating_sub(vis) / 2)
                    }
                    bashmenu_core::ResolvedAlign::Right => {
                        area.x.saturating_add(area.width.saturating_sub(vis))
                    }
                }
            };
            let clip_to_cols = |s: &str, max_cols: u16| -> (String, u16) {
                let mut out = String::new();
                let mut used = 0u16;
                for ch in s.chars() {
                    let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0) as u16;
                    if used.saturating_add(cw) > max_cols {
                        break;
                    }
                    out.push(ch);
                    used = used.saturating_add(cw);
                }
                (out, used)
            };

            // Resolve Start/End logical positions to physical Left/Right.
            let physical_pos = match clock.label_pos {
                ClockLabelPos::Start => {
                    if dir == bashmenu_core::TextDir::Rtl {
                        ClockLabelPos::Right
                    } else {
                        ClockLabelPos::Left
                    }
                }
                ClockLabelPos::End => {
                    if dir == bashmenu_core::TextDir::Rtl {
                        ClockLabelPos::Left
                    } else {
                        ClockLabelPos::Right
                    }
                }
                other => other,
            };

            // Check if a Left/Right side-by-side label fits alongside the active font;
            // otherwise fall back cleanly to Inline.
            const SIDE_GAP: u16 = 2;
            let (effective_pos, clock_area, side_label_area) = if let Some(ref lbl) = label_text {
                if matches!(physical_pos, ClockLabelPos::Left | ClockLabelPos::Right) {
                    let lbl_w = UnicodeWidthStr::width(lbl.as_str()) as u16;
                    let natural_clock_w = crate::big_font::render_big_text(&time_str, clock.font)
                        .iter()
                        .map(|line| UnicodeWidthStr::width(line.as_str()) as u16)
                        .max()
                        .unwrap_or(time_str.len() as u16);
                    let needed = lbl_w
                        .saturating_add(SIDE_GAP)
                        .saturating_add(natural_clock_w);
                    if lbl_w > 0 && rect.width >= needed {
                        let cw = rect.width.saturating_sub(lbl_w + SIDE_GAP);
                        if physical_pos == ClockLabelPos::Left {
                            (
                                ClockLabelPos::Left,
                                ratatui::layout::Rect::new(
                                    rect.x.saturating_add(lbl_w + SIDE_GAP),
                                    rect.y,
                                    cw,
                                    rect.height,
                                ),
                                Some(ratatui::layout::Rect::new(
                                    rect.x,
                                    rect.y,
                                    lbl_w,
                                    rect.height,
                                )),
                            )
                        } else {
                            (
                                ClockLabelPos::Right,
                                ratatui::layout::Rect::new(rect.x, rect.y, cw, rect.height),
                                Some(ratatui::layout::Rect::new(
                                    rect.x.saturating_add(cw + SIDE_GAP),
                                    rect.y,
                                    lbl_w,
                                    rect.height,
                                )),
                            )
                        }
                    } else {
                        (ClockLabelPos::Inline, rect, None)
                    }
                } else {
                    (physical_pos, rect, None)
                }
            } else {
                (ClockLabelPos::Inline, rect, None)
            };

            let min_sub_container_h = (clock.font.row_height().min(3) as u16).saturating_add(1);
            let want_top_label = label_text.is_some() && effective_pos == ClockLabelPos::Top;
            let want_bottom_label = label_text.is_some() && effective_pos == ClockLabelPos::Bottom;
            let want_inline_row =
                clock.show_date || (label_text.is_some() && effective_pos == ClockLabelPos::Inline);

            let top_label_rows: u16 = if want_top_label && clock_area.height >= min_sub_container_h
            {
                1
            } else {
                0
            };
            let rem_after_top = clock_area.height.saturating_sub(top_label_rows);
            let date_rows: u16 = if want_inline_row && rem_after_top >= min_sub_container_h {
                1
            } else {
                0
            };
            let rem_after_date = rem_after_top.saturating_sub(date_rows);
            let bot_label_rows: u16 = if want_bottom_label && rem_after_date >= min_sub_container_h
            {
                1
            } else {
                0
            };

            let clock_h = clock_area
                .height
                .saturating_sub(top_label_rows + date_rows + bot_label_rows);
            let lines = crate::big_font::render_big_text_fit_with_blink(
                &time_str,
                clock.font,
                clock_area.width,
                clock_h,
                hide_colons,
            );
            let total_h = top_label_rows + (lines.len() as u16) + date_rows + bot_label_rows;
            let eff_valign = cell
                .valign
                .or(section_valign)
                .unwrap_or(bashmenu_core::VAlign::Middle);
            let start_y = clock_area.y.saturating_add(bashmenu_core::valign_offset(
                eff_valign,
                clock_area.height,
                total_h,
            ));

            if top_label_rows == 1 {
                if let Some(ref lbl) = label_text {
                    let (clipped, vis) = clip_to_cols(lbl, clock_area.width);
                    let x = aligned_x(clock_area, vis);
                    buf.set_string(x, start_y, &clipped, styles.help_text);
                }
            }

            let digits_y = start_y + top_label_rows;
            for (i, line) in lines.iter().enumerate() {
                let y = digits_y + i as u16;
                if y >= clock_area.y + clock_area.height {
                    break;
                }
                let (clipped, vis) = clip_to_cols(line, clock_area.width);
                let x = aligned_x(clock_area, vis);
                buf.set_string(x, y, &clipped, st);
            }

            if date_rows == 1 {
                let date_y = digits_y + lines.len() as u16;
                if date_y < clock_area.y + clock_area.height {
                    let style_date = |raw: String, max_w: usize| -> String {
                        if let Some(uf) = clock.date_font {
                            if crate::unicode_font::unicode_fonts_enabled() {
                                let styled =
                                    crate::big_font::format_clock_date_with_unicode_font(&raw, uf);
                                if UnicodeWidthStr::width(styled.as_str()) <= max_w {
                                    return styled;
                                }
                            }
                        }
                        raw
                    };
                    let max_w = clock_area.width as usize;
                    let line_text = match (
                        clock.show_date,
                        label_text.as_deref(),
                        effective_pos == ClockLabelPos::Inline,
                    ) {
                        (true, Some(lbl), true) => {
                            let sep_lbl_w =
                                UnicodeWidthStr::width(" • ") + UnicodeWidthStr::width(lbl);
                            let avail_date_w = max_w.saturating_sub(sep_lbl_w);
                            let full_date = style_date(now.format_date_line(), avail_date_w);
                            let full = format!("{full_date} • {lbl}");
                            if UnicodeWidthStr::width(full.as_str()) <= max_w {
                                full
                            } else {
                                let short_date =
                                    style_date(now.format_short_date_line(), avail_date_w);
                                let short = format!("{short_date} • {lbl}");
                                if UnicodeWidthStr::width(short.as_str()) <= max_w {
                                    short
                                } else {
                                    lbl.to_string()
                                }
                            }
                        }
                        (true, _, _) => style_date(now.format_date_line(), max_w),
                        (false, Some(lbl), true) => lbl.to_string(),
                        (false, _, _) => String::new(),
                    };
                    if !line_text.is_empty() {
                        let (clipped, vis) = clip_to_cols(&line_text, clock_area.width);
                        let x = aligned_x(clock_area, vis);
                        buf.set_string(x, date_y, &clipped, styles.help_text);
                    }
                }
            }

            if bot_label_rows == 1 {
                let bot_y = digits_y + lines.len() as u16 + date_rows;
                if bot_y < clock_area.y + clock_area.height {
                    if let Some(ref lbl) = label_text {
                        let (clipped, vis) = clip_to_cols(lbl, clock_area.width);
                        let x = aligned_x(clock_area, vis);
                        buf.set_string(x, bot_y, &clipped, styles.help_text);
                    }
                }
            }

            if let (Some(side_rect), Some(ref lbl)) = (side_label_area, label_text) {
                let label_y = digits_y.saturating_add((lines.len() as u16) / 2);
                if label_y < side_rect.y + side_rect.height {
                    let (clipped, _) = clip_to_cols(lbl, side_rect.width);
                    buf.set_string(side_rect.x, label_y, &clipped, styles.help_text);
                }
            }
        }
        Some("banner") => {
            let st = resolve_layout_token(styles, token.or(Some("accent")));
            let font = crate::big_font::BigFontStyle::parse_or_default(
                font_attr,
                crate::big_font::BigFontStyle::Block,
            );
            let raw = cell
                .object_attrs
                .get("text")
                .or(cell.object_data.as_ref())
                .or(cell.static_text.as_ref())
                .map(String::as_str)
                .unwrap_or("");
            let resolved = resolve_layout_text(raw, text_ctx);
            let lines =
                crate::big_font::render_big_text_fit(&resolved, font, rect.width, rect.height);
            let eff_valign = cell
                .valign
                .or(section_valign)
                .unwrap_or(bashmenu_core::VAlign::Middle);
            let start_y = rect.y.saturating_add(bashmenu_core::valign_offset(
                eff_valign,
                rect.height,
                lines.len() as u16,
            ));
            for (i, line) in lines.iter().enumerate() {
                let y = start_y + i as u16;
                if y >= rect.y + rect.height {
                    break;
                }
                let clipped: String = line.chars().take(rect.width as usize).collect();
                let vis = UnicodeWidthStr::width(clipped.as_str()) as u16;
                let eff_align = if cell.align_explicit {
                    cell.align
                } else {
                    section_align.unwrap_or(cell.align)
                };
                let x = match bashmenu_core::resolve_align(eff_align, dir) {
                    bashmenu_core::ResolvedAlign::Left => rect.x,
                    bashmenu_core::ResolvedAlign::Center => {
                        rect.x.saturating_add(rect.width.saturating_sub(vis) / 2)
                    }
                    bashmenu_core::ResolvedAlign::Right => {
                        rect.x.saturating_add(rect.width.saturating_sub(vis))
                    }
                };
                buf.set_string(x, y, &clipped, st);
            }
        }
        Some("spinner") => {
            let st = resolve_layout_token(styles, token.or(Some("accent")));
            let default_style = text_ctx.map(|c| c.spinner_style).unwrap_or_default();
            let sp_style = cell
                .object_attrs
                .get("style")
                .and_then(|s| crate::spinner::SpinnerStyle::parse(s))
                .unwrap_or(default_style);
            let frame = sp_style.current_frame();
            let raw_label = cell
                .object_attrs
                .get("label")
                .or_else(|| cell.object_attrs.get("text"))
                .or(cell.object_data.as_ref())
                .or(cell.static_text.as_ref())
                .map(String::as_str)
                .unwrap_or("");
            let resolved_label = if raw_label.is_empty() {
                String::new()
            } else {
                resolve_layout_text(raw_label, text_ctx)
            };
            let display = if resolved_label.is_empty() {
                frame.to_string()
            } else {
                format!("{frame} {resolved_label}")
            };
            let eff_align = if cell.align_explicit {
                cell.align
            } else {
                section_align.unwrap_or(cell.align)
            };
            let eff_valign = cell
                .valign
                .or(section_valign)
                .unwrap_or(bashmenu_core::VAlign::Middle);
            let y = rect
                .y
                .saturating_add(bashmenu_core::valign_offset(eff_valign, rect.height, 1));
            if y < rect.y + rect.height {
                let mut clipped = String::new();
                let mut vis: u16 = 0;
                for ch in display.chars() {
                    let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0) as u16;
                    if vis.saturating_add(cw) > rect.width {
                        break;
                    }
                    clipped.push(ch);
                    vis = vis.saturating_add(cw);
                }
                let x = match bashmenu_core::resolve_align(eff_align, dir) {
                    bashmenu_core::ResolvedAlign::Left => rect.x,
                    bashmenu_core::ResolvedAlign::Center => {
                        rect.x.saturating_add(rect.width.saturating_sub(vis) / 2)
                    }
                    bashmenu_core::ResolvedAlign::Right => {
                        rect.x.saturating_add(rect.width.saturating_sub(vis))
                    }
                };
                buf.set_string(x, y, &clipped, st);
            }
        }
        _ => {}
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
                Ok(src) => {
                    return load_layout_with_fallback_dirs(
                        raw_name,
                        Some(&src),
                        user_config_dir,
                        defaults_dir,
                    );
                }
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
    /// Any additional generic HTML sections or leaf cells declared in the note layout.
    pub extra_items: Vec<ExtraLayoutItem>,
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

    // Apply body padding inside the modal inner rect (clamping safely)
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

    let dir = layout.effective_dir(bashmenu_core::active_locale_dir());
    let eval_sec = |sec: &SectionDef| -> SectionEval {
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
    };

    let solved_nodes = solve_section_tree(usable, &layout.body.sections, dir, &eval_sec);

    let mut header_rect = None;
    let mut content_rect = usable;
    let mut divider_rect = None;
    let mut footer_rect = None;
    let mut footer_token = None;
    let mut header_token = None;
    let mut divider_char = None;
    let mut extra_items = Vec::new();

    for node in solved_nodes {
        match node {
            SolvedTreeNode::BorderBox { border, rect, .. } => {
                if border != SectionBorder::None && rect.width > 0 && rect.height > 0 {
                    extra_items.push(ExtraLayoutItem::BorderBox { border, rect });
                }
            }
            SolvedTreeNode::LeafCell {
                cell,
                row_token,
                section_token,
                rect,
            } => {
                if rect.width > 0 && rect.height > 0 {
                    extra_items.push(ExtraLayoutItem::LeafCell {
                        cell: cell.clone(),
                        row_token: row_token.map(str::to_string),
                        section_token: section_token.map(str::to_string),
                        rect,
                    });
                }
            }
            SolvedTreeNode::Section { section: sec, rect } => {
                if rect.height == 0 || rect.width == 0 {
                    continue;
                }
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
                    _ => {
                        extra_items.push(ExtraLayoutItem::Section {
                            section: sec.clone(),
                            rect,
                        });
                    }
                }
            }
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
        extra_items,
    }
}

/// Resolves the active configuration directory whose `layouts/` subdirectory
/// should be searched, strictly honoring `--repo`, `--local`, and `--no-config`
/// isolation modes.
pub fn active_layouts_config_dir() -> Option<PathBuf> {
    match bashmenu_core::get_runtime_path_mode() {
        bashmenu_core::RuntimePathMode::Standard => Some(bashmenu_core::get_user_config_dir()),
        bashmenu_core::RuntimePathMode::Repo { dev_dir } => Some(dev_dir.join("defaults")),
        bashmenu_core::RuntimePathMode::Local { config_dir } => Some(config_dir),
        bashmenu_core::RuntimePathMode::NoConfig { .. } => None,
    }
}

/// Discovers and loads a named `.html` `menuedit` shell layout file from the
/// active `layouts/` directory, falling back to the compiled-in default
/// `menuedit.html` on missing files or validation errors.
pub fn load_named_menuedit_layout(
    layout_name: Option<&str>,
    user_config_dir: Option<&Path>,
    defaults_dir: Option<&Path>,
) -> (LayoutTemplate, Option<String>) {
    let raw_name = layout_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("menuedit");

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
                Ok(src) => return load_menuedit_layout_with_fallback(raw_name, Some(&src)),
                Err(err) => {
                    return (
                        load_default_menuedit_layout(),
                        Some(format!(
                            "Could not read menuedit layout '{}': {err}; fell back to built-in default",
                            path.display()
                        )),
                    );
                }
            }
        }
    }

    if raw_name.eq_ignore_ascii_case("menuedit") || raw_name.eq_ignore_ascii_case("menuedit.html") {
        (load_default_menuedit_layout(), None)
    } else {
        (
            load_default_menuedit_layout(),
            Some(format!(
                "MenuEdit layout '{raw_name}' not found; fell back to built-in default"
            )),
        )
    }
}

/// Scans `layouts/` directories for `.html` files matching
/// [`validate_menuedit_layout_html`] and returns a deduplicated, sorted list of
/// valid `menuedit` layout names (always including `"menuedit"`).
pub fn discover_valid_menuedit_layouts(
    user_config_dir: Option<&Path>,
    defaults_dir: Option<&Path>,
) -> Vec<String> {
    let mut found = std::collections::BTreeSet::new();
    found.insert("menuedit".to_string());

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
                if validate_menuedit_layout_html(trimmed, &src).is_ok() {
                    found.insert(trimmed.to_string());
                }
            }
        }
    }

    found.into_iter().collect()
}

/// Discovers and loads the named `.html` property inspector sub-layout
/// referenced by a `menuedit` layout's `<td data-slot="inspector" src="...">`.
pub fn load_named_menuedit_inspector_layout(
    layout_name: &str,
    user_config_dir: Option<&Path>,
    defaults_dir: Option<&Path>,
) -> (LayoutTemplate, Option<String>) {
    let raw_name = layout_name.trim();
    if raw_name.is_empty() {
        return (
            load_default_menuedit_inspector_layout(),
            Some("Empty menuedit inspector layout src; fell back to built-in default".to_string()),
        );
    }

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
                Ok(src) => {
                    return load_menuedit_inspector_layout_with_fallback(raw_name, Some(&src));
                }
                Err(err) => {
                    return (
                        load_default_menuedit_inspector_layout(),
                        Some(format!(
                            "Could not read menuedit inspector layout '{}': {err}; fell back to built-in default",
                            path.display()
                        )),
                    );
                }
            }
        }
    }

    if raw_name.eq_ignore_ascii_case("menuedit-inspector")
        || raw_name.eq_ignore_ascii_case("menuedit-inspector.html")
    {
        (load_default_menuedit_inspector_layout(), None)
    } else {
        (
            load_default_menuedit_inspector_layout(),
            Some(format!(
                "MenuEdit inspector layout '{raw_name}' not found; fell back to built-in default"
            )),
        )
    }
}

/// Solved screen-space regions for the `menuedit` outer shell computed from a
/// compiled [`LayoutTemplate`].
#[derive(Debug, Clone)]
pub struct MenuEditLayoutGeometry {
    /// Outer root window [`ratatui::layout::Rect`].
    pub window_rect: ratatui::layout::Rect,
    /// Inner content [`ratatui::layout::Rect`] after root border and padding.
    pub inner_rect: ratatui::layout::Rect,
    /// Outer window border specification.
    pub body_border: BorderSpec,
    /// Whether the outer window draws a drop shadow.
    pub body_shadow: bool,
    /// Solved rectangle for the menu structure tree pane.
    pub tree_rect: ratatui::layout::Rect,
    /// Border style for the tree pane.
    pub tree_border: SectionBorder,
    /// Optional theme token for tree rows.
    pub tree_token: Option<String>,
    /// Optional active/selected theme token for the selected tree row.
    pub tree_active_token: Option<String>,
    /// Optional custom title override for the tree pane.
    pub tree_title: Option<String>,
    /// Solved rectangle for the property inspector pane.
    pub inspector_rect: ratatui::layout::Rect,
    /// Border style for the property inspector pane.
    pub inspector_border: SectionBorder,
    /// Required sub-layout filename declared via `src="..."` on the inspector cell.
    pub inspector_src: String,
    /// Optional theme token for the inspector pane.
    pub inspector_token: Option<String>,
    /// Optional custom title override for the inspector pane.
    pub inspector_title: Option<String>,
    /// Optional solved rectangle for the footer help gutter.
    pub footer_rect: Option<ratatui::layout::Rect>,
    /// Optional theme token for the footer help gutter.
    pub footer_token: Option<String>,
    /// Any additional generic HTML sections or leaf cells declared in the shell layout.
    pub extra_items: Vec<ExtraLayoutItem>,
}

/// Solves outer window, tree pane, property inspector pane, and footer
/// rectangles for `menuedit` from `layout`.
///
/// Supports both side-by-side (`<tr>` with `tree` and `inspector` cells) and
/// vertically stacked (separate `<tbody>` sections) templates, as well as
/// automatic `dir="rtl"` mirroring.
pub fn solve_menuedit_layout(
    area: ratatui::layout::Rect,
    layout: &LayoutTemplate,
    locale_dir: bashmenu_core::TextDir,
    footer_expanded: bool,
) -> MenuEditLayoutGeometry {
    let dir = layout.effective_dir(locale_dir);
    let window_rect = solve_window_rect(area, &layout.body, dir);
    let inner_rect = solve_inner_rect(window_rect, &layout.body);

    let eval_sec = |sec: &SectionDef| -> SectionEval {
        let id_lower = sec
            .id
            .as_deref()
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let is_footer = id_lower == "footer" || sec.contains_slot("footer");
        let content_height = if is_footer {
            if footer_expanded {
                3
            } else {
                2
            }
        } else {
            1
        };
        SectionEval {
            visible: true,
            content_height,
            expanded: is_footer && footer_expanded,
        }
    };
    let solved_nodes = solve_section_tree(inner_rect, &layout.body.sections, dir, &eval_sec);

    let mut tree_rect = ratatui::layout::Rect::default();
    let mut tree_border = SectionBorder::Theme;
    let mut tree_token = None;
    let mut tree_active_token = None;
    let mut tree_title = None;

    let mut inspector_rect = ratatui::layout::Rect::default();
    let mut inspector_border = SectionBorder::Theme;
    let mut inspector_src = String::new();
    let mut inspector_token = None;
    let mut inspector_title = None;

    let mut footer_rect = None;
    let mut footer_token = None;
    let mut extra_items = Vec::new();

    for node in solved_nodes {
        match node {
            SolvedTreeNode::BorderBox { border, rect, .. } => {
                if border != SectionBorder::None && rect.width > 0 && rect.height > 0 {
                    extra_items.push(ExtraLayoutItem::BorderBox { border, rect });
                }
            }
            SolvedTreeNode::LeafCell {
                cell,
                row_token,
                section_token,
                rect,
            } => {
                if rect.height == 0 || rect.width == 0 {
                    continue;
                }
                let slot_lower = cell
                    .slot
                    .as_deref()
                    .map(str::to_ascii_lowercase)
                    .unwrap_or_default();
                match slot_lower.as_str() {
                    "tree" => {
                        tree_rect = rect;
                        tree_border = cell.border;
                        tree_token = cell
                            .token
                            .clone()
                            .or_else(|| row_token.map(str::to_string))
                            .or_else(|| section_token.map(str::to_string));
                        tree_active_token = cell.active_token.clone();
                        tree_title = cell.title.clone();
                    }
                    "inspector" => {
                        inspector_rect = rect;
                        inspector_border = cell.border;
                        if let Some(ref src) = cell.src {
                            inspector_src = src.clone();
                        }
                        inspector_token = cell
                            .token
                            .clone()
                            .or_else(|| row_token.map(str::to_string))
                            .or_else(|| section_token.map(str::to_string));
                        inspector_title = cell.title.clone();
                    }
                    "footer" => {
                        footer_rect = Some(rect);
                        footer_token = cell
                            .token
                            .clone()
                            .or_else(|| row_token.map(str::to_string))
                            .or_else(|| section_token.map(str::to_string));
                    }
                    _ => {
                        extra_items.push(ExtraLayoutItem::LeafCell {
                            cell: cell.clone(),
                            row_token: row_token.map(str::to_string),
                            section_token: section_token.map(str::to_string),
                            rect,
                        });
                    }
                }
            }
            SolvedTreeNode::Section {
                section: sec,
                rect: sec_rect,
            } => {
                if sec_rect.height == 0 || sec_rect.width == 0 {
                    continue;
                }
                let SectionKind::TableBody(rows) = &sec.kind else {
                    extra_items.push(ExtraLayoutItem::Section {
                        section: sec.clone(),
                        rect: sec_rect,
                    });
                    continue;
                };
                let Some(row) = rows.first() else {
                    extra_items.push(ExtraLayoutItem::Section {
                        section: sec.clone(),
                        rect: sec_rect,
                    });
                    continue;
                };
                let solved_cells = solve_row_cells(sec_rect, &row.cells, dir, |_| CellEval {
                    visible: true,
                    content_width: sec_rect.width,
                });
                let mut matched_known = false;
                let mut extra_row_cells = Vec::new();
                for (cell_idx, cell_rect) in solved_cells {
                    let cell = &row.cells[cell_idx];
                    let slot_lower = cell
                        .slot
                        .as_deref()
                        .map(str::to_ascii_lowercase)
                        .unwrap_or_default();
                    match slot_lower.as_str() {
                        "tree" => {
                            matched_known = true;
                            tree_rect = cell_rect;
                            tree_border = if cell.border != SectionBorder::None {
                                cell.border
                            } else if sec.border != SectionBorder::None {
                                sec.border
                            } else {
                                SectionBorder::None
                            };
                            tree_token = cell
                                .token
                                .clone()
                                .or_else(|| row.token.clone())
                                .or_else(|| sec.token.clone());
                            tree_active_token = cell
                                .active_token
                                .clone()
                                .or_else(|| row.active_token.clone());
                            tree_title = cell.title.clone();
                        }
                        "inspector" => {
                            matched_known = true;
                            inspector_rect = cell_rect;
                            inspector_border = if cell.border != SectionBorder::None {
                                cell.border
                            } else if sec.border != SectionBorder::None {
                                sec.border
                            } else {
                                SectionBorder::None
                            };
                            if let Some(ref src) = cell.src {
                                inspector_src = src.clone();
                            }
                            inspector_token = cell
                                .token
                                .clone()
                                .or_else(|| row.token.clone())
                                .or_else(|| sec.token.clone());
                            inspector_title = cell.title.clone();
                        }
                        "footer" => {
                            matched_known = true;
                            footer_rect = Some(cell_rect);
                            footer_token = cell
                                .token
                                .clone()
                                .or_else(|| row.token.clone())
                                .or_else(|| sec.token.clone());
                        }
                        _ => {
                            if cell_rect.width > 0 && cell_rect.height > 0 {
                                extra_row_cells.push(ExtraLayoutItem::LeafCell {
                                    cell: cell.clone(),
                                    row_token: row.token.clone(),
                                    section_token: sec.token.clone(),
                                    rect: cell_rect,
                                });
                            }
                        }
                    }
                }
                if matched_known {
                    if matches!(
                        sec.border,
                        SectionBorder::Theme
                            | SectionBorder::Single
                            | SectionBorder::Double
                            | SectionBorder::Rounded
                            | SectionBorder::Edges { .. }
                    ) {
                        extra_items.push(ExtraLayoutItem::BorderBox {
                            border: sec.border,
                            rect: sec_rect,
                        });
                    }
                    extra_items.extend(extra_row_cells);
                } else {
                    extra_items.push(ExtraLayoutItem::Section {
                        section: sec.clone(),
                        rect: sec_rect,
                    });
                }
            }
        }
    }

    MenuEditLayoutGeometry {
        window_rect,
        inner_rect,
        body_border: layout.body.border,
        body_shadow: layout.body.shadow,
        tree_rect,
        tree_border,
        tree_token,
        tree_active_token,
        tree_title,
        inspector_rect,
        inspector_border,
        inspector_src,
        inspector_token,
        inspector_title,
        footer_rect,
        footer_token,
        extra_items,
    }
}

/// Solved screen-space regions inside the `menuedit` property inspector panel
/// computed from the included inspector [`LayoutTemplate`].
#[derive(Debug, Clone)]
pub struct MenuEditInspectorGeometry {
    /// Effective reading direction for inspector cells.
    pub dir: bashmenu_core::TextDir,
    /// Optional type header band (`<tbody id="header">`).
    pub header_rect: Option<ratatui::layout::Rect>,
    /// Theme token for the type header cell.
    pub header_token: Option<String>,
    /// Optional divider row between bands.
    pub divider_rect: Option<ratatui::layout::Rect>,
    /// Optional custom divider character from `<hr char="..." />`.
    pub divider_char: Option<String>,
    /// Scrollable properties viewport (`<tbody id="properties">`).
    pub properties_rect: ratatui::layout::Rect,
    /// Repeating `<tr data-for="property">` cell template for each row.
    pub property_cells: Vec<CellDef>,
    /// Optional row-level default token on `<tr data-for="property">`.
    pub property_row_token: Option<String>,
    /// Optional live preview band (`<tbody id="preview">`).
    pub preview_rect: Option<ratatui::layout::Rect>,
    /// Optional theme token for preview label.
    pub preview_label_token: Option<String>,
    /// Optional theme token for preview content.
    pub preview_token: Option<String>,
    /// Optional empty-state band (`<tbody id="empty">`).
    pub empty_rect: Option<ratatui::layout::Rect>,
    /// Optional theme token for the empty-state message.
    pub empty_token: Option<String>,
    /// Any additional generic HTML sections or leaf cells declared in the inspector layout.
    pub extra_items: Vec<ExtraLayoutItem>,
}

/// Evaluates `data-if` predicates for `menuedit-inspector` sections.
fn eval_inspector_data_if(cond: Option<&str>, has_selection: bool, has_preview: bool) -> bool {
    let Some(raw) = cond.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    match raw.to_ascii_lowercase().as_str() {
        "has_selection" | "selection" => has_selection,
        "no_selection" | "empty" => !has_selection,
        "has_preview" | "preview" => has_selection && has_preview,
        _ => true,
    }
}

/// Solves vertical bands and repeating property row templates inside the
/// `menuedit` property inspector's inner content area.
pub fn solve_menuedit_inspector_layout(
    inner: ratatui::layout::Rect,
    layout: &LayoutTemplate,
    locale_dir: bashmenu_core::TextDir,
    has_selection: bool,
    preview_rows: u16,
) -> MenuEditInspectorGeometry {
    let dir = layout.effective_dir(locale_dir);
    let has_preview = preview_rows > 0;

    let pad_top = layout.body.padding.top.min(inner.height);
    let pad_bottom = layout
        .body
        .padding
        .bottom
        .min(inner.height.saturating_sub(pad_top));
    let pad_left = layout.body.padding.left.min(inner.width);
    let pad_right = layout
        .body
        .padding
        .right
        .min(inner.width.saturating_sub(pad_left));

    let usable = ratatui::layout::Rect::new(
        inner.x.saturating_add(pad_left),
        inner.y.saturating_add(pad_top),
        inner.width.saturating_sub(pad_left + pad_right),
        inner.height.saturating_sub(pad_top + pad_bottom),
    );

    let eval_sec = |sec: &SectionDef| -> SectionEval {
        let visible = eval_inspector_data_if(sec.data_if.as_deref(), has_selection, has_preview);
        let id_lower = sec
            .id
            .as_deref()
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let content_height = match id_lower.as_str() {
            "preview" => preview_rows.saturating_add(1).max(1),
            _ => 1,
        };
        SectionEval {
            visible,
            content_height,
            expanded: false,
        }
    };
    let solved_nodes = solve_section_tree(usable, &layout.body.sections, dir, &eval_sec);

    let mut header_rect = None;
    let mut header_token = None;
    let mut divider_rect = None;
    let mut divider_char = None;
    let mut properties_rect = ratatui::layout::Rect::default();
    let mut property_cells = Vec::new();
    let mut property_row_token = None;
    let mut preview_rect = None;
    let mut preview_label_token = None;
    let mut preview_token = None;
    let mut empty_rect = None;
    let mut empty_token = None;
    let mut extra_items = Vec::new();

    for node in solved_nodes {
        match node {
            SolvedTreeNode::BorderBox { border, rect, .. } => {
                if border != SectionBorder::None && rect.width > 0 && rect.height > 0 {
                    extra_items.push(ExtraLayoutItem::BorderBox { border, rect });
                }
            }
            SolvedTreeNode::LeafCell {
                cell,
                row_token,
                section_token,
                rect,
            } => {
                if rect.height > 0 && rect.width > 0 {
                    extra_items.push(ExtraLayoutItem::LeafCell {
                        cell: cell.clone(),
                        row_token: row_token.map(str::to_string),
                        section_token: section_token.map(str::to_string),
                        rect,
                    });
                }
            }
            SolvedTreeNode::Section { section: sec, rect } => {
                if rect.height == 0 || rect.width == 0 {
                    continue;
                }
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
                    "properties" => {
                        properties_rect = rect;
                        if let SectionKind::TableBody(rows) = &sec.kind {
                            if let Some(prop_row) = rows.iter().find(|r| {
                                r.data_for
                                    .as_deref()
                                    .is_some_and(|f| f.eq_ignore_ascii_case("property"))
                            }) {
                                property_cells = prop_row.cells.clone();
                                property_row_token =
                                    prop_row.token.clone().or_else(|| sec.token.clone());
                            }
                        }
                    }
                    "preview" => {
                        preview_rect = Some(rect);
                        if let SectionKind::TableBody(rows) = &sec.kind {
                            for row in rows {
                                for cell in &row.cells {
                                    if cell
                                        .slot
                                        .as_deref()
                                        .is_some_and(|s| s.eq_ignore_ascii_case("preview_label"))
                                    {
                                        preview_label_token =
                                            cell.token.clone().or_else(|| row.token.clone());
                                    } else if cell
                                        .slot
                                        .as_deref()
                                        .is_some_and(|s| s.eq_ignore_ascii_case("preview"))
                                    {
                                        preview_token =
                                            cell.token.clone().or_else(|| row.token.clone());
                                    }
                                }
                            }
                        }
                    }
                    "empty" => {
                        empty_rect = Some(rect);
                        if let SectionKind::TableBody(rows) = &sec.kind {
                            empty_token = rows
                                .first()
                                .and_then(|r| r.cells.first())
                                .and_then(|c| c.token.clone())
                                .or_else(|| sec.token.clone());
                        }
                    }
                    _ => {
                        extra_items.push(ExtraLayoutItem::Section {
                            section: sec.clone(),
                            rect,
                        });
                    }
                }
            }
        }
    }

    MenuEditInspectorGeometry {
        dir,
        header_rect,
        header_token,
        divider_rect,
        divider_char,
        properties_rect,
        property_cells,
        property_row_token,
        preview_rect,
        preview_label_token,
        preview_token,
        empty_rect,
        empty_token,
        extra_items,
    }
}

/// Discovers and loads a named `.html` `shortcutedit` layout file from the
/// active `layouts/` directory, falling back to compiled-in `shortcutedit.html`.
pub fn load_named_shortcutedit_layout(
    layout_name: Option<&str>,
    user_config_dir: Option<&Path>,
    defaults_dir: Option<&Path>,
) -> (LayoutTemplate, Option<String>) {
    let raw_name = layout_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("shortcutedit");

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
                Ok(src) => return load_shortcutedit_layout_with_fallback(raw_name, Some(&src)),
                Err(err) => {
                    return (
                        load_default_shortcutedit_layout(),
                        Some(format!(
                            "Could not read shortcutedit layout '{}': {err}; fell back to built-in default",
                            path.display()
                        )),
                    );
                }
            }
        }
    }

    if raw_name.eq_ignore_ascii_case("shortcutedit")
        || raw_name.eq_ignore_ascii_case("shortcutedit.html")
    {
        (load_default_shortcutedit_layout(), None)
    } else {
        (
            load_default_shortcutedit_layout(),
            Some(format!(
                "ShortcutEdit layout '{raw_name}' not found; fell back to built-in default"
            )),
        )
    }
}

/// Scans `layouts/` directories for valid `shortcutedit` layout names.
pub fn discover_valid_shortcutedit_layouts(
    user_config_dir: Option<&Path>,
    defaults_dir: Option<&Path>,
) -> Vec<String> {
    let mut found = std::collections::BTreeSet::new();
    found.insert("shortcutedit".to_string());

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
                if validate_shortcutedit_layout_html(trimmed, &src).is_ok() {
                    found.insert(trimmed.to_string());
                }
            }
        }
    }

    found.into_iter().collect()
}

/// Solved screen-space regions for `shortcutedit` computed recursively via
/// [`solve_section_tree`].
#[derive(Debug, Clone)]
pub struct ShortcutEditLayoutGeometry {
    /// Effective reading direction.
    pub dir: bashmenu_core::TextDir,
    /// Outer root window [`ratatui::layout::Rect`].
    pub window_rect: ratatui::layout::Rect,
    /// Inner content [`ratatui::layout::Rect`].
    pub inner_rect: ratatui::layout::Rect,
    /// Outer window border specification.
    pub body_border: BorderSpec,
    /// Whether the outer window draws a drop shadow.
    pub body_shadow: bool,
    /// Solved rectangle for the shortcuts list pane (`data-slot="shortcuts"`).
    pub shortcuts_rect: ratatui::layout::Rect,
    /// Border style for the shortcuts pane.
    pub shortcuts_border: SectionBorder,
    /// Optional theme token for shortcuts rows.
    pub shortcuts_token: Option<String>,
    /// Optional active/selected theme token.
    pub shortcuts_active_token: Option<String>,
    /// Optional custom title override for the shortcuts pane.
    pub shortcuts_title: Option<String>,
    /// Optional standalone leader bar rectangle (`data-slot="leader"`).
    pub leader_rect: Option<ratatui::layout::Rect>,
    /// Solved rectangle for the shortcut inspector pane (`data-slot="inspector"`).
    pub inspector_rect: ratatui::layout::Rect,
    /// Border style for the inspector pane.
    pub inspector_border: SectionBorder,
    /// Optional theme token for inspector rows.
    pub inspector_token: Option<String>,
    /// Optional custom title override for the inspector pane.
    pub inspector_title: Option<String>,
    /// Optional solved rectangle for the bottom help gutter (`data-slot="footer"`).
    pub footer_rect: Option<ratatui::layout::Rect>,
    /// Border style for the footer section.
    pub footer_border: SectionBorder,
    /// Optional theme token for the footer help gutter.
    pub footer_token: Option<String>,
    /// Any additional generic HTML sections or nested leaf `<td>` cells.
    pub extra_items: Vec<ExtraLayoutItem>,
}

/// Recursively solves outer window, shortcuts pane, inspector pane, footer,
/// and any extra HTML elements/nested tables for `shortcutedit`.
pub fn solve_shortcutedit_layout(
    area: ratatui::layout::Rect,
    layout: &LayoutTemplate,
    locale_dir: bashmenu_core::TextDir,
    footer_normal_h: u16,
    footer_expanded: bool,
) -> ShortcutEditLayoutGeometry {
    let dir = layout.effective_dir(locale_dir);
    let window_rect = solve_window_rect(area, &layout.body, dir);
    let inner_rect = solve_inner_rect(window_rect, &layout.body);

    let eval_sec = |sec: &SectionDef| -> SectionEval {
        let id_lower = sec
            .id
            .as_deref()
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let is_footer = id_lower == "footer" || sec.contains_slot("footer");
        let content_height = if is_footer {
            if footer_expanded {
                (footer_normal_h + 1).min(3)
            } else {
                footer_normal_h.max(1)
            }
        } else {
            1
        };
        SectionEval {
            visible: true,
            content_height,
            expanded: is_footer && footer_expanded,
        }
    };

    // For footer sections with a border, bump max_height / expanded_max_height by border_extra
    let mut eff_sections = layout.body.sections.clone();
    for sec in &mut eff_sections {
        let is_footer = sec
            .id
            .as_deref()
            .is_some_and(|id| id.eq_ignore_ascii_case("footer"))
            || sec.contains_slot("footer");
        if is_footer {
            let border_extra: u16 = section_border_vertical_overhead(sec.border);
            if border_extra > 0 {
                if let Some(SizeSpec::Fixed(n)) = sec.max_height {
                    sec.max_height = Some(SizeSpec::Fixed(n.saturating_add(border_extra)));
                }
                if let Some(SizeSpec::Fixed(n)) = sec.expanded_max_height {
                    sec.expanded_max_height = Some(SizeSpec::Fixed(n.saturating_add(border_extra)));
                }
            }
        }
    }

    let solved_nodes = solve_section_tree(inner_rect, &eff_sections, dir, &eval_sec);

    let mut shortcuts_rect = ratatui::layout::Rect::default();
    let mut shortcuts_border = SectionBorder::Theme;
    let mut shortcuts_token = None;
    let mut shortcuts_active_token = None;
    let mut shortcuts_title = None;
    let mut leader_rect = None;

    let mut inspector_rect = ratatui::layout::Rect::default();
    let mut inspector_border = SectionBorder::Theme;
    let mut inspector_token = None;
    let mut inspector_title = None;

    let mut footer_rect = None;
    let mut footer_border = SectionBorder::None;
    let mut footer_token = None;
    let mut extra_items = Vec::new();

    for node in solved_nodes {
        match node {
            SolvedTreeNode::BorderBox { border, rect, .. } => {
                if border != SectionBorder::None && rect.width > 0 && rect.height > 0 {
                    extra_items.push(ExtraLayoutItem::BorderBox { border, rect });
                }
            }
            SolvedTreeNode::LeafCell {
                cell,
                row_token,
                section_token,
                rect,
            } => {
                if rect.height == 0 || rect.width == 0 {
                    continue;
                }
                let slot_lower = cell
                    .slot
                    .as_deref()
                    .map(str::to_ascii_lowercase)
                    .unwrap_or_default();
                match slot_lower.as_str() {
                    "shortcuts" => {
                        shortcuts_rect = rect;
                        shortcuts_border = cell.border;
                        shortcuts_token = cell
                            .token
                            .clone()
                            .or_else(|| row_token.map(str::to_string))
                            .or_else(|| section_token.map(str::to_string));
                        shortcuts_active_token = cell.active_token.clone();
                        shortcuts_title = cell.title.clone();
                    }
                    "leader" => {
                        leader_rect = Some(rect);
                    }
                    "inspector" => {
                        inspector_rect = rect;
                        inspector_border = cell.border;
                        inspector_token = cell
                            .token
                            .clone()
                            .or_else(|| row_token.map(str::to_string))
                            .or_else(|| section_token.map(str::to_string));
                        inspector_title = cell.title.clone();
                    }
                    "footer" => {
                        footer_rect = Some(rect);
                        footer_border = cell.border;
                        footer_token = cell
                            .token
                            .clone()
                            .or_else(|| row_token.map(str::to_string))
                            .or_else(|| section_token.map(str::to_string));
                    }
                    _ => {
                        extra_items.push(ExtraLayoutItem::LeafCell {
                            cell: cell.clone(),
                            row_token: row_token.map(str::to_string),
                            section_token: section_token.map(str::to_string),
                            rect,
                        });
                    }
                }
            }
            SolvedTreeNode::Section {
                section: sec,
                rect: sec_rect,
            } => {
                if sec_rect.height == 0 || sec_rect.width == 0 {
                    continue;
                }
                let SectionKind::TableBody(rows) = &sec.kind else {
                    extra_items.push(ExtraLayoutItem::Section {
                        section: sec.clone(),
                        rect: sec_rect,
                    });
                    continue;
                };
                let Some(row) = rows.first() else {
                    extra_items.push(ExtraLayoutItem::Section {
                        section: sec.clone(),
                        rect: sec_rect,
                    });
                    continue;
                };
                let solved_cells = solve_row_cells(sec_rect, &row.cells, dir, |_| CellEval {
                    visible: true,
                    content_width: sec_rect.width,
                });
                let mut matched_known = false;
                let mut extra_row_cells = Vec::new();
                for (cell_idx, cell_rect) in solved_cells {
                    let cell = &row.cells[cell_idx];
                    let slot_lower = cell
                        .slot
                        .as_deref()
                        .map(str::to_ascii_lowercase)
                        .unwrap_or_default();
                    match slot_lower.as_str() {
                        "shortcuts" => {
                            matched_known = true;
                            shortcuts_rect = cell_rect;
                            shortcuts_border = if cell.border != SectionBorder::None {
                                cell.border
                            } else {
                                sec.border
                            };
                            shortcuts_token = cell
                                .token
                                .clone()
                                .or_else(|| row.token.clone())
                                .or_else(|| sec.token.clone());
                            shortcuts_active_token = cell
                                .active_token
                                .clone()
                                .or_else(|| row.active_token.clone());
                            shortcuts_title = cell.title.clone();
                        }
                        "leader" => {
                            matched_known = true;
                            leader_rect = Some(cell_rect);
                        }
                        "inspector" => {
                            matched_known = true;
                            inspector_rect = cell_rect;
                            inspector_border = if cell.border != SectionBorder::None {
                                cell.border
                            } else {
                                sec.border
                            };
                            inspector_token = cell
                                .token
                                .clone()
                                .or_else(|| row.token.clone())
                                .or_else(|| sec.token.clone());
                            inspector_title = cell.title.clone();
                        }
                        "footer" => {
                            matched_known = true;
                            footer_rect = Some(cell_rect);
                            footer_border = if cell.border != SectionBorder::None {
                                cell.border
                            } else {
                                sec.border
                            };
                            footer_token = cell
                                .token
                                .clone()
                                .or_else(|| row.token.clone())
                                .or_else(|| sec.token.clone());
                        }
                        _ => {
                            if cell_rect.width > 0 && cell_rect.height > 0 {
                                extra_row_cells.push(ExtraLayoutItem::LeafCell {
                                    cell: cell.clone(),
                                    row_token: row.token.clone(),
                                    section_token: sec.token.clone(),
                                    rect: cell_rect,
                                });
                            }
                        }
                    }
                }
                if matched_known {
                    if matches!(
                        sec.border,
                        SectionBorder::Theme
                            | SectionBorder::Single
                            | SectionBorder::Double
                            | SectionBorder::Rounded
                            | SectionBorder::Edges { .. }
                    ) {
                        extra_items.push(ExtraLayoutItem::BorderBox {
                            border: sec.border,
                            rect: sec_rect,
                        });
                    }
                    extra_items.extend(extra_row_cells);
                } else {
                    extra_items.push(ExtraLayoutItem::Section {
                        section: sec.clone(),
                        rect: sec_rect,
                    });
                }
            }
        }
    }

    ShortcutEditLayoutGeometry {
        dir,
        window_rect,
        inner_rect,
        body_border: layout.body.border,
        body_shadow: layout.body.shadow,
        shortcuts_rect,
        shortcuts_border,
        shortcuts_token,
        shortcuts_active_token,
        shortcuts_title,
        leader_rect,
        inspector_rect,
        inspector_border,
        inspector_token,
        inspector_title,
        footer_rect,
        footer_border,
        footer_token,
        extra_items,
    }
}

/// Discovers and loads a named `.html` `bashedit` layout file from the active
/// `layouts/` directory, falling back to compiled-in `bashedit.html`.
pub fn load_named_bashedit_layout(
    layout_name: Option<&str>,
    user_config_dir: Option<&Path>,
    defaults_dir: Option<&Path>,
) -> (LayoutTemplate, Option<String>) {
    let raw_name = layout_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("bashedit");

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
                Ok(src) => return load_bashedit_layout_with_fallback(raw_name, Some(&src)),
                Err(err) => {
                    return (
                        load_default_bashedit_layout(),
                        Some(format!(
                            "Could not read bashedit layout '{}': {err}; fell back to built-in default",
                            path.display()
                        )),
                    );
                }
            }
        }
    }

    if raw_name.eq_ignore_ascii_case("bashedit") || raw_name.eq_ignore_ascii_case("bashedit.html") {
        (load_default_bashedit_layout(), None)
    } else {
        (
            load_default_bashedit_layout(),
            Some(format!(
                "BashEdit layout '{raw_name}' not found; fell back to built-in default"
            )),
        )
    }
}

/// Scans `layouts/` directories for valid `bashedit` layout names.
pub fn discover_valid_bashedit_layouts(
    user_config_dir: Option<&Path>,
    defaults_dir: Option<&Path>,
) -> Vec<String> {
    let mut found = std::collections::BTreeSet::new();
    found.insert("bashedit".to_string());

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
                if validate_bashedit_layout_html(trimmed, &src).is_ok() {
                    found.insert(trimmed.to_string());
                }
            }
        }
    }

    found.into_iter().collect()
}

/// Solved screen-space regions for `bashedit` computed recursively via
/// [`solve_section_tree`].
#[derive(Debug, Clone)]
pub struct BashEditLayoutGeometry {
    /// Effective reading direction.
    pub dir: bashmenu_core::TextDir,
    /// Outer root window [`ratatui::layout::Rect`].
    pub window_rect: ratatui::layout::Rect,
    /// Inner content [`ratatui::layout::Rect`].
    pub inner_rect: ratatui::layout::Rect,
    /// Outer window border specification.
    pub body_border: BorderSpec,
    /// Whether the outer window draws a drop shadow.
    pub body_shadow: bool,
    /// Optional header bar rectangle (`data-slot="header"`).
    pub header_rect: Option<ratatui::layout::Rect>,
    /// Optional theme token for header bar.
    pub header_token: Option<String>,
    /// Optional tab bar rectangle (`data-slot="tabs"`).
    pub tabs_rect: Option<ratatui::layout::Rect>,
    /// Optional theme token for tab bar.
    pub tabs_token: Option<String>,
    /// Solved editor band rectangle containing line numbers + canvas.
    pub editor_rect: ratatui::layout::Rect,
    /// Optional line-number gutter rectangle (`data-slot="line_numbers"`).
    pub line_numbers_rect: Option<ratatui::layout::Rect>,
    /// Optional theme token for line numbers.
    pub line_numbers_token: Option<String>,
    /// Solved text canvas rectangle (`data-slot="canvas"`).
    pub canvas_rect: ratatui::layout::Rect,
    /// Optional theme token for editor canvas.
    pub canvas_token: Option<String>,
    /// Optional horizontal divider rectangle (`<tbody id="divider">`).
    pub divider_rect: Option<ratatui::layout::Rect>,
    /// Optional custom divider character from `<hr char="..." />`.
    pub divider_char: Option<String>,
    /// Optional help legend rectangle (`data-slot="help"`).
    pub help_rect: Option<ratatui::layout::Rect>,
    /// Optional theme token for help legend.
    pub help_token: Option<String>,
    /// Optional status bar rectangle (`<tbody id="status">`).
    pub status_rect: Option<ratatui::layout::Rect>,
    /// Optional position indicator cell rectangle (`data-slot="position"`).
    pub position_rect: Option<ratatui::layout::Rect>,
    /// Optional status badges cell rectangle (`data-slot="badges"`).
    pub badges_rect: Option<ratatui::layout::Rect>,
    /// Any additional generic HTML sections or nested leaf `<td>` cells.
    pub extra_items: Vec<ExtraLayoutItem>,
}

/// Evaluates `data-if` predicates for `bashedit` sections and cells.
fn eval_bashedit_data_if(
    cond: Option<&str>,
    show_line_numbers: bool,
    show_help_gutter: bool,
) -> bool {
    let Some(raw) = cond.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    match raw.to_ascii_lowercase().as_str() {
        "show_line_numbers" | "line_numbers" | "lineno" => show_line_numbers,
        "show_help_gutter" | "help_gutter" | "help" => show_help_gutter,
        _ => true,
    }
}

/// Recursively solves every region of `bashedit` (`header`, `tabs`,
/// `line_numbers`, `canvas`, `divider`, `help`, `status`/`position`/`badges`,
/// and any extra HTML elements/nested tables).
pub fn solve_bashedit_layout(
    area: ratatui::layout::Rect,
    layout: &LayoutTemplate,
    locale_dir: bashmenu_core::TextDir,
    show_line_numbers: bool,
    show_help_gutter: bool,
    position_w: u16,
) -> BashEditLayoutGeometry {
    let dir = layout.effective_dir(locale_dir);
    let window_rect = solve_window_rect(area, &layout.body, dir);
    let inner_rect = solve_inner_rect(window_rect, &layout.body);

    let eval_sec = |sec: &SectionDef| -> SectionEval {
        let visible =
            eval_bashedit_data_if(sec.data_if.as_deref(), show_line_numbers, show_help_gutter);
        let id_lower = sec
            .id
            .as_deref()
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let content_height = match id_lower.as_str() {
            "help" => 2,
            _ => 1,
        };
        SectionEval {
            visible,
            content_height,
            expanded: false,
        }
    };

    let solved_nodes = solve_section_tree(inner_rect, &layout.body.sections, dir, &eval_sec);

    let mut header_rect = None;
    let mut header_token = None;
    let mut tabs_rect = None;
    let mut tabs_token = None;
    let mut editor_rect = ratatui::layout::Rect::default();
    let mut line_numbers_rect = None;
    let mut line_numbers_token = None;
    let mut canvas_rect = ratatui::layout::Rect::default();
    let mut canvas_token = None;
    let mut divider_rect = None;
    let mut divider_char = None;
    let mut help_rect = None;
    let mut help_token = None;
    let mut status_rect = None;
    let mut position_rect = None;
    let mut badges_rect = None;
    let mut extra_items = Vec::new();

    for node in solved_nodes {
        match node {
            SolvedTreeNode::BorderBox { border, rect, .. } => {
                if border != SectionBorder::None && rect.width > 0 && rect.height > 0 {
                    extra_items.push(ExtraLayoutItem::BorderBox { border, rect });
                }
            }
            SolvedTreeNode::LeafCell {
                cell,
                row_token,
                section_token,
                rect,
            } => {
                if rect.height == 0 || rect.width == 0 {
                    continue;
                }
                if !eval_bashedit_data_if(
                    cell.data_if.as_deref(),
                    show_line_numbers,
                    show_help_gutter,
                ) {
                    continue;
                }
                let slot_lower = cell
                    .slot
                    .as_deref()
                    .map(str::to_ascii_lowercase)
                    .unwrap_or_default();
                let tok = cell
                    .token
                    .clone()
                    .or_else(|| row_token.map(str::to_string))
                    .or_else(|| section_token.map(str::to_string));
                match slot_lower.as_str() {
                    "header" => {
                        header_rect = Some(rect);
                        header_token = tok;
                    }
                    "tabs" => {
                        tabs_rect = Some(rect);
                        tabs_token = tok;
                    }
                    "line_numbers" => {
                        line_numbers_rect = Some(rect);
                        line_numbers_token = tok;
                    }
                    "canvas" => {
                        canvas_rect = rect;
                        canvas_token = tok;
                        if editor_rect.width == 0 {
                            editor_rect = rect;
                        }
                    }
                    "help" => {
                        help_rect = Some(rect);
                        help_token = tok;
                    }
                    "position" => {
                        position_rect = Some(rect);
                        if status_rect.is_none() {
                            status_rect = Some(rect);
                        }
                    }
                    "badges" => {
                        badges_rect = Some(rect);
                        if status_rect.is_none() {
                            status_rect = Some(rect);
                        }
                    }
                    _ => {
                        extra_items.push(ExtraLayoutItem::LeafCell {
                            cell: cell.clone(),
                            row_token: row_token.map(str::to_string),
                            section_token: section_token.map(str::to_string),
                            rect,
                        });
                    }
                }
            }
            SolvedTreeNode::Section {
                section: sec,
                rect: sec_rect,
            } => {
                if sec_rect.height == 0 || sec_rect.width == 0 {
                    continue;
                }
                let id_lower = sec
                    .id
                    .as_deref()
                    .map(str::to_ascii_lowercase)
                    .unwrap_or_default();
                if id_lower == "divider" {
                    divider_rect = Some(sec_rect);
                    if let SectionKind::TableBody(rows) = &sec.kind {
                        divider_char = rows
                            .first()
                            .and_then(|r| r.cells.first())
                            .and_then(|c| c.hr.as_ref())
                            .and_then(|hr| hr.char_expr.clone());
                    }
                    continue;
                }
                let SectionKind::TableBody(rows) = &sec.kind else {
                    extra_items.push(ExtraLayoutItem::Section {
                        section: sec.clone(),
                        rect: sec_rect,
                    });
                    continue;
                };
                let Some(row) = rows.first() else {
                    extra_items.push(ExtraLayoutItem::Section {
                        section: sec.clone(),
                        rect: sec_rect,
                    });
                    continue;
                };
                let solved_cells = solve_row_cells(sec_rect, &row.cells, dir, |cell| {
                    let visible = eval_bashedit_data_if(
                        cell.data_if.as_deref(),
                        show_line_numbers,
                        show_help_gutter,
                    );
                    let slot_lower = cell
                        .slot
                        .as_deref()
                        .map(str::to_ascii_lowercase)
                        .unwrap_or_default();
                    let content_width = match slot_lower.as_str() {
                        "position" => position_w,
                        _ => sec_rect.width,
                    };
                    CellEval {
                        visible,
                        content_width,
                    }
                });
                let mut matched_known = false;
                let mut extra_row_cells = Vec::new();
                for (cell_idx, cell_rect) in solved_cells {
                    let cell = &row.cells[cell_idx];
                    let slot_lower = cell
                        .slot
                        .as_deref()
                        .map(str::to_ascii_lowercase)
                        .unwrap_or_default();
                    let tok = cell
                        .token
                        .clone()
                        .or_else(|| row.token.clone())
                        .or_else(|| sec.token.clone());
                    match slot_lower.as_str() {
                        "header" => {
                            matched_known = true;
                            header_rect = Some(cell_rect);
                            header_token = tok;
                        }
                        "tabs" => {
                            matched_known = true;
                            tabs_rect = Some(cell_rect);
                            tabs_token = tok;
                        }
                        "line_numbers" => {
                            matched_known = true;
                            editor_rect = sec_rect;
                            line_numbers_rect = Some(cell_rect);
                            line_numbers_token = tok;
                        }
                        "canvas" => {
                            matched_known = true;
                            editor_rect = sec_rect;
                            canvas_rect = cell_rect;
                            canvas_token = tok;
                        }
                        "help" => {
                            matched_known = true;
                            help_rect = Some(cell_rect);
                            help_token = tok;
                        }
                        "position" => {
                            matched_known = true;
                            status_rect = Some(sec_rect);
                            position_rect = Some(cell_rect);
                        }
                        "badges" => {
                            matched_known = true;
                            status_rect = Some(sec_rect);
                            badges_rect = Some(cell_rect);
                        }
                        _ => {
                            if cell_rect.width > 0 && cell_rect.height > 0 {
                                extra_row_cells.push(ExtraLayoutItem::LeafCell {
                                    cell: cell.clone(),
                                    row_token: row.token.clone(),
                                    section_token: sec.token.clone(),
                                    rect: cell_rect,
                                });
                            }
                        }
                    }
                }
                if matched_known {
                    if matches!(
                        sec.border,
                        SectionBorder::Theme
                            | SectionBorder::Single
                            | SectionBorder::Double
                            | SectionBorder::Rounded
                            | SectionBorder::Edges { .. }
                    ) {
                        extra_items.push(ExtraLayoutItem::BorderBox {
                            border: sec.border,
                            rect: sec_rect,
                        });
                    }
                    extra_items.extend(extra_row_cells);
                } else {
                    extra_items.push(ExtraLayoutItem::Section {
                        section: sec.clone(),
                        rect: sec_rect,
                    });
                }
            }
        }
    }

    BashEditLayoutGeometry {
        dir,
        window_rect,
        inner_rect,
        body_border: layout.body.border,
        body_shadow: layout.body.shadow,
        header_rect,
        header_token,
        tabs_rect,
        tabs_token,
        editor_rect,
        line_numbers_rect,
        line_numbers_token,
        canvas_rect,
        canvas_token,
        divider_rect,
        divider_char,
        help_rect,
        help_token,
        status_rect,
        position_rect,
        badges_rect,
        extra_items,
    }
}

/// Builds a shared HTML `menuedit` layout picker [`crate::RadioModal`]
/// populated with `"[ default ] (inherit)"` followed by all valid discovered
/// `menuedit` layouts.
pub fn build_menuedit_layout_picker_modal(
    title: impl Into<String>,
    prompt: impl Into<String>,
    current_layout: Option<&str>,
    user_config_dir: Option<&Path>,
    defaults_dir: Option<&Path>,
) -> crate::RadioModal {
    let layouts = discover_valid_menuedit_layouts(user_config_dir, defaults_dir);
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

/// Builds a shared HTML `shortcutedit` layout picker [`crate::RadioModal`]
/// populated with `"[ default ] (inherit)"` followed by all valid discovered
/// `shortcutedit` layouts.
pub fn build_shortcutedit_layout_picker_modal(
    title: impl Into<String>,
    prompt: impl Into<String>,
    current_layout: Option<&str>,
    user_config_dir: Option<&Path>,
    defaults_dir: Option<&Path>,
) -> crate::RadioModal {
    let layouts = discover_valid_shortcutedit_layouts(user_config_dir, defaults_dir);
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

/// Builds a shared HTML `bashedit` layout picker [`crate::RadioModal`]
/// populated with `"[ default ] (inherit)"` followed by all valid discovered
/// `bashedit` layouts.
pub fn build_bashedit_layout_picker_modal(
    title: impl Into<String>,
    prompt: impl Into<String>,
    current_layout: Option<&str>,
    user_config_dir: Option<&Path>,
    defaults_dir: Option<&Path>,
) -> crate::RadioModal {
    let layouts = discover_valid_bashedit_layouts(user_config_dir, defaults_dir);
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

/// Discovers and loads a named `.html` `themeedit` layout file from the active
/// `layouts/` directory, falling back to compiled-in `themeedit.html`.
pub fn load_named_themeedit_layout(
    layout_name: Option<&str>,
    user_config_dir: Option<&Path>,
    defaults_dir: Option<&Path>,
) -> (LayoutTemplate, Option<String>) {
    let raw_name = layout_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("themeedit");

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
                Ok(src) => return load_themeedit_layout_with_fallback(raw_name, Some(&src)),
                Err(err) => {
                    return (
                        load_default_themeedit_layout(),
                        Some(format!(
                            "Could not read themeedit layout '{}': {err}; fell back to built-in default",
                            path.display()
                        )),
                    );
                }
            }
        }
    }

    if raw_name.eq_ignore_ascii_case("themeedit") || raw_name.eq_ignore_ascii_case("themeedit.html")
    {
        (load_default_themeedit_layout(), None)
    } else {
        (
            load_default_themeedit_layout(),
            Some(format!(
                "ThemeEdit layout '{raw_name}' not found; fell back to built-in default"
            )),
        )
    }
}

/// Scans `layouts/` directories for valid `themeedit` layout names.
pub fn discover_valid_themeedit_layouts(
    user_config_dir: Option<&Path>,
    defaults_dir: Option<&Path>,
) -> Vec<String> {
    let mut found = std::collections::BTreeSet::new();
    found.insert("themeedit".to_string());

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
                if validate_themeedit_layout_html(trimmed, &src).is_ok() {
                    found.insert(trimmed.to_string());
                }
            }
        }
    }

    found.into_iter().collect()
}

/// Builds a shared HTML `themeedit` layout picker [`crate::RadioModal`]
/// populated with `"[ default ] (inherit)"` followed by all valid discovered
/// `themeedit` layouts.
pub fn build_themeedit_layout_picker_modal(
    title: impl Into<String>,
    prompt: impl Into<String>,
    current_layout: Option<&str>,
    user_config_dir: Option<&Path>,
    defaults_dir: Option<&Path>,
) -> crate::RadioModal {
    let layouts = discover_valid_themeedit_layouts(user_config_dir, defaults_dir);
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

/// Solved screen-space regions for `themeedit` computed recursively via
/// [`solve_section_tree`].
#[derive(Debug, Clone)]
pub struct ThemeEditLayoutGeometry {
    /// Effective reading direction.
    pub dir: bashmenu_core::TextDir,
    /// Outer root window [`ratatui::layout::Rect`].
    pub window_rect: ratatui::layout::Rect,
    /// Inner content [`ratatui::layout::Rect`].
    pub inner_rect: ratatui::layout::Rect,
    /// Outer window border specification.
    pub body_border: BorderSpec,
    /// Whether the outer window draws a drop shadow.
    pub body_shadow: bool,
    /// Solved rectangle for the token list sidebar (`data-slot="sidebar"`).
    pub sidebar_rect: ratatui::layout::Rect,
    /// Solved rectangle for the live preview pane (`data-slot="preview"`).
    pub preview_rect: ratatui::layout::Rect,
    /// Optional horizontal divider rectangle (`<tbody id="divider">`).
    pub divider_rect: Option<ratatui::layout::Rect>,
    /// Optional custom divider character from `<hr char="..." />`.
    pub divider_char: Option<String>,
    /// Optional footer help gutter rectangle (`data-slot="footer"`).
    pub footer_rect: Option<ratatui::layout::Rect>,
    /// Optional theme token for the footer help gutter.
    pub footer_token: Option<String>,
    /// Any additional generic HTML sections or nested/sibling leaf `<td>` cells.
    pub extra_items: Vec<ExtraLayoutItem>,
}

/// Recursively solves every region of `themeedit` (`sidebar`, `preview`,
/// `divider`, `footer`, and any extra HTML elements/nested tables).
pub fn solve_themeedit_layout(
    area: ratatui::layout::Rect,
    layout: &LayoutTemplate,
    locale_dir: bashmenu_core::TextDir,
    footer_expanded: bool,
) -> ThemeEditLayoutGeometry {
    let dir = layout.effective_dir(locale_dir);
    let window_rect = solve_window_rect(area, &layout.body, dir);
    let inner_rect = solve_inner_rect(window_rect, &layout.body);

    let eval_sec = |sec: &SectionDef| -> SectionEval {
        let id_lower = sec
            .id
            .as_deref()
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let is_footer = id_lower == "footer" || sec.contains_slot("footer");
        let content_height = if is_footer {
            if footer_expanded {
                2
            } else {
                1
            }
        } else {
            1
        };
        SectionEval {
            visible: true,
            content_height,
            expanded: is_footer && footer_expanded,
        }
    };

    let solved_nodes = solve_section_tree(inner_rect, &layout.body.sections, dir, &eval_sec);

    let mut sidebar_rect = ratatui::layout::Rect::default();
    let mut preview_rect = ratatui::layout::Rect::default();
    let mut divider_rect = None;
    let mut divider_char = None;
    let mut footer_rect = None;
    let mut footer_token = None;
    let mut extra_items = Vec::new();

    for node in solved_nodes {
        match node {
            SolvedTreeNode::BorderBox { border, rect, .. } => {
                if border != SectionBorder::None && rect.width > 0 && rect.height > 0 {
                    extra_items.push(ExtraLayoutItem::BorderBox { border, rect });
                }
            }
            SolvedTreeNode::LeafCell {
                cell,
                row_token,
                section_token,
                rect,
            } => {
                if rect.height == 0 || rect.width == 0 {
                    continue;
                }
                let slot_lower = cell
                    .slot
                    .as_deref()
                    .map(str::to_ascii_lowercase)
                    .unwrap_or_default();
                match slot_lower.as_str() {
                    "sidebar" => sidebar_rect = rect,
                    "preview" => preview_rect = rect,
                    "footer" => {
                        footer_rect = Some(rect);
                        footer_token = cell
                            .token
                            .clone()
                            .or_else(|| row_token.map(str::to_string))
                            .or_else(|| section_token.map(str::to_string));
                    }
                    _ => {
                        extra_items.push(ExtraLayoutItem::LeafCell {
                            cell: cell.clone(),
                            row_token: row_token.map(str::to_string),
                            section_token: section_token.map(str::to_string),
                            rect,
                        });
                    }
                }
            }
            SolvedTreeNode::Section {
                section: sec,
                rect: sec_rect,
            } => {
                if sec_rect.height == 0 || sec_rect.width == 0 {
                    continue;
                }
                let id_lower = sec
                    .id
                    .as_deref()
                    .map(str::to_ascii_lowercase)
                    .unwrap_or_default();
                if id_lower == "divider" {
                    divider_rect = Some(sec_rect);
                    if let SectionKind::TableBody(rows) = &sec.kind {
                        divider_char = rows
                            .first()
                            .and_then(|r| r.cells.first())
                            .and_then(|c| c.hr.as_ref())
                            .and_then(|hr| hr.char_expr.clone());
                    }
                    continue;
                }
                let SectionKind::TableBody(rows) = &sec.kind else {
                    extra_items.push(ExtraLayoutItem::Section {
                        section: sec.clone(),
                        rect: sec_rect,
                    });
                    continue;
                };
                let Some(row) = rows.first() else {
                    extra_items.push(ExtraLayoutItem::Section {
                        section: sec.clone(),
                        rect: sec_rect,
                    });
                    continue;
                };
                let solved_cells = solve_row_cells(sec_rect, &row.cells, dir, |_| CellEval {
                    visible: true,
                    content_width: sec_rect.width,
                });
                let mut matched_known = false;
                let mut extra_row_cells = Vec::new();
                for (cell_idx, cell_rect) in solved_cells {
                    let cell = &row.cells[cell_idx];
                    let slot_lower = cell
                        .slot
                        .as_deref()
                        .map(str::to_ascii_lowercase)
                        .unwrap_or_default();
                    match slot_lower.as_str() {
                        "sidebar" => {
                            matched_known = true;
                            sidebar_rect = cell_rect;
                        }
                        "preview" => {
                            matched_known = true;
                            preview_rect = cell_rect;
                        }
                        "footer" => {
                            matched_known = true;
                            footer_rect = Some(cell_rect);
                            footer_token = cell
                                .token
                                .clone()
                                .or_else(|| row.token.clone())
                                .or_else(|| sec.token.clone());
                        }
                        _ => {
                            if cell_rect.width > 0 && cell_rect.height > 0 {
                                extra_row_cells.push(ExtraLayoutItem::LeafCell {
                                    cell: cell.clone(),
                                    row_token: row.token.clone(),
                                    section_token: sec.token.clone(),
                                    rect: cell_rect,
                                });
                            }
                        }
                    }
                }
                if matched_known {
                    if matches!(
                        sec.border,
                        SectionBorder::Theme
                            | SectionBorder::Single
                            | SectionBorder::Double
                            | SectionBorder::Rounded
                            | SectionBorder::Edges { .. }
                    ) {
                        extra_items.push(ExtraLayoutItem::BorderBox {
                            border: sec.border,
                            rect: sec_rect,
                        });
                    }
                    extra_items.extend(extra_row_cells);
                } else {
                    extra_items.push(ExtraLayoutItem::Section {
                        section: sec.clone(),
                        rect: sec_rect,
                    });
                }
            }
        }
    }

    ThemeEditLayoutGeometry {
        dir,
        window_rect,
        inner_rect,
        body_border: layout.body.border,
        body_shadow: layout.body.shadow,
        sidebar_rect,
        preview_rect,
        divider_rect,
        divider_char,
        footer_rect,
        footer_token,
        extra_items,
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

    #[test]
    fn test_menuedit_layout_validation_isolation_and_required_inspector_src() {
        let shell = load_default_menuedit_layout();
        assert_eq!(shell.name, "menuedit");
        let insp = load_default_menuedit_inspector_layout();
        assert_eq!(insp.name, "menuedit-inspector");

        // Strict mutual exclusion across all 4 layout families
        assert!(validate_menuedit_layout_html("menuedit", BUILTIN_DEFAULT_MENUEDIT_LAYOUT).is_ok());
        assert!(validate_menu_layout_html("menuedit", BUILTIN_DEFAULT_MENUEDIT_LAYOUT).is_err());
        assert!(validate_note_layout_html("menuedit", BUILTIN_DEFAULT_MENUEDIT_LAYOUT).is_err());
        assert!(validate_menuedit_inspector_layout_html(
            "menuedit",
            BUILTIN_DEFAULT_MENUEDIT_LAYOUT
        )
        .is_err());

        assert!(validate_menuedit_inspector_layout_html(
            "menuedit-inspector",
            BUILTIN_DEFAULT_MENUEDIT_INSPECTOR_LAYOUT
        )
        .is_ok());
        assert!(validate_menu_layout_html(
            "menuedit-inspector",
            BUILTIN_DEFAULT_MENUEDIT_INSPECTOR_LAYOUT
        )
        .is_err());
        assert!(validate_note_layout_html(
            "menuedit-inspector",
            BUILTIN_DEFAULT_MENUEDIT_INSPECTOR_LAYOUT
        )
        .is_err());
        assert!(validate_menuedit_layout_html(
            "menuedit-inspector",
            BUILTIN_DEFAULT_MENUEDIT_INSPECTOR_LAYOUT
        )
        .is_err());

        // Menu and Note defaults must NOT pass menuedit validators
        assert!(validate_menuedit_layout_html("menu", BUILTIN_DEFAULT_MENU_LAYOUT).is_err());
        assert!(validate_menuedit_layout_html("note", BUILTIN_DEFAULT_NOTE_LAYOUT).is_err());

        // Missing src="..." on data-slot="inspector" MUST fail validation
        let missing_src = r#"<!DOCTYPE html>
<html><body border="theme">
  <table>
    <tbody id="workspace" flex="1">
      <tr>
        <td data-slot="tree" width="50%"></td>
        <td data-slot="inspector" flex="1"></td>
      </tr>
    </tbody>
  </table>
</body></html>"#;
        assert!(validate_menuedit_layout_html("bad-menuedit", missing_src).is_err());
    }

    #[test]
    fn test_menuedit_shell_and_inspector_solving_ltr_rtl_and_stacked() {
        let shell = load_default_menuedit_layout();
        let area = Rect::new(0, 0, 80, 24);

        // Default LTR 80x24: border=1 + padding(0,1,0,1) => inner x=2, y=1, w=76, h=22
        let ltr = solve_menuedit_layout(area, &shell, bashmenu_core::TextDir::Ltr, false);
        assert_eq!(ltr.window_rect, area);
        assert_eq!(ltr.inspector_src, "menuedit-inspector.html");
        assert_eq!(ltr.tree_rect.x, 2);
        assert_eq!(ltr.tree_rect.width, 38);
        assert_eq!(ltr.inspector_rect.x, 40);
        assert_eq!(ltr.inspector_rect.width, 38);
        assert_eq!(ltr.footer_rect.unwrap().height, 2);
        assert_eq!(ltr.tree_rect.height, 20);

        // Expanded footer shrinks workspace by 1 row
        let exp = solve_menuedit_layout(area, &shell, bashmenu_core::TextDir::Ltr, true);
        assert_eq!(exp.footer_rect.unwrap().height, 3);
        assert_eq!(exp.tree_rect.height, 19);

        // RTL mirrors tree to right and inspector to left
        let rtl = solve_menuedit_layout(area, &shell, bashmenu_core::TextDir::Rtl, false);
        assert!(rtl.tree_rect.x > rtl.inspector_rect.x);

        // Vertically stacked custom layout
        let stacked_html = r#"<!DOCTYPE html>
<html lang="{locale.lang}" dir="{locale.dir}">
<body border="theme" padding="0">
  <table>
    <tbody id="top" flex="1"><tr><td data-slot="tree" flex="1" border="theme"></td></tr></tbody>
    <tbody id="bot" flex="1"><tr><td data-slot="inspector" src="custom-insp.html" flex="1" border="theme"></td></tr></tbody>
    <tbody id="footer" height="2"><tr><td data-slot="footer" flex="1"></td></tr></tbody>
  </table>
</body></html>"#;
        let stacked = validate_menuedit_layout_html("stacked", stacked_html).unwrap();
        let sg = solve_menuedit_layout(area, &stacked, bashmenu_core::TextDir::Ltr, false);
        assert_eq!(sg.inspector_src, "custom-insp.html");
        assert!(sg.inspector_rect.y > sg.tree_rect.y);
        assert_eq!(sg.tree_rect.width, sg.inspector_rect.width);

        // Inspector sub-layout solving (selection vs empty)
        let insp = load_default_menuedit_inspector_layout();
        let insp_area = Rect::new(0, 0, 36, 18);
        let with_sel =
            solve_menuedit_inspector_layout(insp_area, &insp, bashmenu_core::TextDir::Ltr, true, 1);
        assert!(with_sel.header_rect.is_some());
        assert!(with_sel.properties_rect.height > 0);
        assert_eq!(with_sel.property_cells.len(), 2);
        assert!(with_sel.preview_rect.is_some());
        assert!(with_sel.empty_rect.is_none());

        let no_sel = solve_menuedit_inspector_layout(
            insp_area,
            &insp,
            bashmenu_core::TextDir::Ltr,
            false,
            0,
        );
        assert!(no_sel.header_rect.is_none());
        assert!(no_sel.preview_rect.is_none());
        assert!(no_sel.empty_rect.is_some());
    }

    #[test]
    fn test_inline_html_and_bbcode_static_layout_text() {
        let html = r#"<!DOCTYPE html>
<html>
<body border="none" padding="0">
  <table>
    <tbody id="menu" flex="1">
      <tr data-for="item"><td data-slot="label" flex="1"></td></tr>
    </tbody>
    <tbody height="auto">
      <tr>
        <td>
          <p><b>User:</b> andrew</p>
          <p><i>Host:</i> box</p>
          <p>[u]Line[/u] plain</p>
        </td>
      </tr>
    </tbody>
  </table>
</body>
</html>"#;
        let layout = validate_menu_layout_html("inline-fmt", html).unwrap();
        let info_sec = &layout.body.sections[1];
        let SectionKind::TableBody(rows) = &info_sec.kind else {
            panic!("expected TableBody");
        };
        let parent_cell = &rows[0].cells[0];
        assert_eq!(parent_cell.children.len(), 3);

        let line_text = |idx: usize| -> String {
            let SectionKind::TableBody(r) = &parent_cell.children[idx].kind else {
                panic!("expected TableBody child");
            };
            r[0].cells[0].static_text.clone().unwrap()
        };
        assert_eq!(line_text(0), "[b]User:[/b] andrew");
        assert_eq!(line_text(1), "[i]Host:[/i] box");
        assert_eq!(line_text(2), "[u]Line[/u] plain");

        // Natural width ignores BBCode tags
        let SectionKind::TableBody(r0) = &parent_cell.children[0].kind else {
            panic!("expected TableBody");
        };
        assert_eq!(
            natural_cell_content_width(&r0[0].cells[0], None),
            Some("User: andrew".len() as u16)
        );

        // Render styled text and verify BOLD/ITALIC/UNDERLINED modifiers apply
        let mut buf = ratatui::buffer::Buffer::empty(Rect::new(0, 0, 20, 3));
        let base = ratatui::style::Style::default();
        render_styled_static_text(
            Rect::new(0, 0, 20, 1),
            &line_text(0),
            bashmenu_core::Align::Start,
            OverflowMode::Wrap,
            bashmenu_core::TextDir::Ltr,
            base,
            None,
            &mut buf,
        );
        let row0: String = (0..12)
            .map(|x| buf[(x, 0)].symbol())
            .collect::<Vec<_>>()
            .join("");
        assert_eq!(row0, "User: andrew");
        assert!(buf[(0, 0)]
            .modifier
            .contains(ratatui::style::Modifier::BOLD));
        assert!(!buf[(6, 0)]
            .modifier
            .contains(ratatui::style::Modifier::BOLD));

        render_styled_static_text(
            Rect::new(0, 1, 20, 1),
            &line_text(1),
            bashmenu_core::Align::Start,
            OverflowMode::Wrap,
            bashmenu_core::TextDir::Ltr,
            base,
            None,
            &mut buf,
        );
        assert!(buf[(0, 1)]
            .modifier
            .contains(ratatui::style::Modifier::ITALIC));
        assert!(!buf[(6, 1)]
            .modifier
            .contains(ratatui::style::Modifier::ITALIC));

        render_styled_static_text(
            Rect::new(0, 2, 20, 1),
            &line_text(2),
            bashmenu_core::Align::Start,
            OverflowMode::Wrap,
            bashmenu_core::TextDir::Ltr,
            base,
            None,
            &mut buf,
        );
        assert!(buf[(0, 2)]
            .modifier
            .contains(ratatui::style::Modifier::UNDERLINED));
        assert!(!buf[(5, 2)]
            .modifier
            .contains(ratatui::style::Modifier::UNDERLINED));
    }

    #[test]
    fn test_static_and_plugin_text_wrap_by_default() {
        // Default <p> wraps across multiple rows; overflow="truncate" stays on 1 row.
        let html = r#"
            <html><body><table><tbody><tr>
              <td width="30">
                <p><b>Vitals:</b> CPU 50% | RAM 2.5/15.5G | Disk 19% | Temp 133°F</p>
                <p overflow="truncate"><b>Clip:</b> This text should stay on one line</p>
              </td>
            </tr></tbody></table></body></html>
        "#;
        let tpl = parse_layout_template("wrap-test", html).expect("parse");
        let SectionKind::TableBody(rows) = &tpl.body.sections[0].kind else {
            panic!("expected TableBody");
        };
        let children = &rows[0].cells[0].children;
        let SectionKind::TableBody(r0) = &children[0].kind else {
            panic!("expected p0");
        };
        let SectionKind::TableBody(r1) = &children[1].kind else {
            panic!("expected p1");
        };
        assert_eq!(r0[0].cells[0].overflow, OverflowMode::Wrap);
        assert_eq!(r1[0].cells[0].overflow, OverflowMode::Truncate);

        let mut buf = ratatui::buffer::Buffer::empty(Rect::new(0, 0, 30, 5));
        let base = ratatui::style::Style::default();
        let used_wrap = render_styled_static_text(
            Rect::new(0, 0, 30, 4),
            r0[0].cells[0].static_text.as_deref().unwrap(),
            bashmenu_core::Align::Start,
            r0[0].cells[0].overflow,
            bashmenu_core::TextDir::Ltr,
            base,
            None,
            &mut buf,
        );
        assert!(
            used_wrap >= 2,
            "expected wrapped output >= 2 rows, got {used_wrap}"
        );
        let used_trunc = render_styled_static_text(
            Rect::new(0, 4, 30, 1),
            r1[0].cells[0].static_text.as_deref().unwrap(),
            bashmenu_core::Align::Start,
            r1[0].cells[0].overflow,
            bashmenu_core::TextDir::Ltr,
            base,
            None,
            &mut buf,
        );
        assert_eq!(used_trunc, 1);

        // Verify width-aware height measurement allocates >= 2 rows for wrapped <p>
        assert!(natural_section_content_height_for_width(&children[0], None, None, Some(30)) >= 2);
        assert_eq!(
            natural_section_content_height_for_width(&children[1], None, None, Some(30)),
            1
        );
    }

    #[test]
    fn test_layout_tokens_for_color_key() {
        assert_eq!(
            layout_tokens_for_color_key("highlight"),
            &["highlight", "highlight_text", "selected"]
        );
        assert_eq!(
            layout_tokens_for_color_key("highlight_text"),
            &["highlight", "highlight_text", "selected"]
        );
        assert_eq!(
            layout_tokens_for_color_key("gutter"),
            &["gutter", "status_text"]
        );
        assert_eq!(
            layout_tokens_for_color_key("selected_tab"),
            &["selected_tab", "selected_tab_text"]
        );
        assert_eq!(
            layout_tokens_for_color_key("input_box_unfocused"),
            &["input_box_unfocused", "input_box_unfocused_text"]
        );
        assert_eq!(layout_tokens_for_color_key("text"), &["text"]);
        assert!(layout_tokens_for_color_key("syn_keyword").is_empty());

        // Every alias returned must resolve cleanly without panicking.
        let styles = ResolvedThemeStyles::default();
        for key in [
            "highlight",
            "highlight_text",
            "title",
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
            "background",
            "text",
        ] {
            let tokens = layout_tokens_for_color_key(key);
            assert!(
                !tokens.is_empty(),
                "expected at least one layout token for '{key}'"
            );
            for tok in tokens {
                let _ = resolve_layout_token(&styles, Some(tok));
            }
        }
    }

    #[test]
    fn test_section_tint_attrs_and_resolve_tint_color() {
        let html = r#"
<!DOCTYPE html>
<html>
<body>
  <tbody id="menu" border="theme" tint="45%" tint-color="accent">
    <tr data-for="item"><td data-slot="label" flex="1"></td></tr>
  </tbody>
  <tbody id="footer" tint-opacity="150">
    <tr><td>ok</td></tr>
  </tbody>
</body>
</html>
"#;
        let tpl = parse_layout_template("tint-test", html).expect("parse tint layout");
        let menu = tpl
            .body
            .sections
            .iter()
            .find(|s| s.id.as_deref() == Some("menu"))
            .expect("menu section");
        assert_eq!(menu.tint, Some(45));
        assert_eq!(menu.tint_color.as_deref(), Some("accent"));

        let footer = tpl
            .body
            .sections
            .iter()
            .find(|s| s.id.as_deref() == Some("footer"))
            .expect("footer section");
        assert_eq!(footer.tint, Some(100)); // clamped
        assert_eq!(footer.tint_color, None);

        let styles = ResolvedThemeStyles {
            tier: crate::style::ColorTier::TrueColor,
            background: ratatui::style::Color::Rgb(12, 34, 56),
            accent: ratatui::style::Style::default().fg(ratatui::style::Color::Rgb(200, 100, 50)),
            ..ResolvedThemeStyles::default()
        };

        assert_eq!(
            resolve_tint_color(&styles, None),
            ratatui::style::Color::Rgb(12, 34, 56)
        );
        assert_eq!(
            resolve_tint_color(&styles, Some("background")),
            ratatui::style::Color::Rgb(12, 34, 56)
        );
        assert_eq!(
            resolve_tint_color(&styles, Some("accent")),
            ratatui::style::Color::Rgb(200, 100, 50)
        );
        assert_eq!(
            resolve_tint_color(&styles, Some("#ff8800")),
            ratatui::style::Color::Rgb(255, 136, 0)
        );
    }

    #[test]
    fn test_body_tr_td_tint_attrs() {
        let html = r##"
<!DOCTYPE html>
<html>
<body tint="20%" tint-color="#000000">
  <tbody id="split">
    <tr tint="30%" tint-color="accent">
      <td width="50%" tint="60%" tint-color="#112233">left</td>
      <td width="50%">right</td>
    </tr>
  </tbody>
</body>
</html>
"##;
        let tpl = parse_layout_template("tint-elements", html).expect("parse tint elements");
        assert_eq!(tpl.body.tint, Some(20));
        assert_eq!(tpl.body.tint_color.as_deref(), Some("#000000"));
        let SectionKind::TableBody(rows) = &tpl.body.sections[0].kind else {
            panic!("expected TableBody");
        };
        assert_eq!(rows[0].tint, Some(30));
        assert_eq!(rows[0].tint_color.as_deref(), Some("accent"));
        assert_eq!(rows[0].cells[0].tint, Some(60));
        assert_eq!(rows[0].cells[0].tint_color.as_deref(), Some("#112233"));
        assert_eq!(rows[0].cells[1].tint, None);
    }

    #[test]
    fn test_fallback_tint_ids_and_theme_override_precedence() {
        let html = r##"
<!DOCTYPE html>
<html>
<body tint="0%">
  <tbody id="clock" tint="0%"><tr><td><object type="clock" /></td></tr></tbody>
  <tbody flex="1" tint="25%">
    <tr>
      <td width="50%" tint-color="accent">left</td>
      <td width="50%" data-slot="menu"></td>
    </tr>
  </tbody>
</body>
</html>
"##;
        let tpl = parse_layout_template("tint-ids", html).expect("parse tint ids");
        let regions = tpl.tintable_regions();
        let ids: Vec<&str> = regions.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, vec!["body", "clock", "tint_1", "tint_2"]);

        let mut theme = bashmenu_core::Theme::default();
        let mut tints = std::collections::HashMap::new();
        tints.insert(
            "clock".to_string(),
            bashmenu_core::TintConfig {
                opacity: Some(55),
                color: Some("#112233".to_string()),
                tint_borders: Some(false),
            },
        );
        theme.tints = Some(tints);
        let styles = crate::ResolvedThemeStyles::from_theme(&theme, true);
        assert!(
            styles.tint_borders,
            "global tint_borders should default to true"
        );

        let (op, col, borders) = styles.resolve_tint_for_id(Some("clock"), Some(0), None);
        assert_eq!(op, 55);
        assert_eq!(col, ratatui::style::Color::Rgb(0x11, 0x22, 0x33));
        assert!(!borders);
    }

    #[test]
    fn clock_widget_meta_and_theme_override_sizing() {
        let html = r##"
<!DOCTYPE html>
<html><body><table>
  <tbody id="clock" height="auto">
    <tr><td><object type="clock" format="12h" seconds="false" blink="false" font="mini" date="false" align="center" token="title" /></td></tr>
  </tbody>
  <tbody id="menu" flex="1"></tbody>
</table></body></html>
"##;
        let tpl = parse_layout_template("clock-test", html).expect("parse clock layout");
        let clocks = tpl.clock_widgets();
        assert_eq!(clocks.len(), 1);
        let meta = &clocks[0];
        assert_eq!(meta.id, "clock");
        assert_eq!(meta.default_format, "12h");
        assert!(!meta.default_seconds);
        assert!(!meta.default_blink);
        assert_eq!(meta.default_font, "mini");
        assert!(!meta.default_date);
        assert_eq!(meta.default_align, "center");
        assert_eq!(meta.default_color_token, "title");
        assert_eq!(meta.default_timezone, None);

        let clock_sec = tpl.section_by_id("clock").expect("clock section");
        // HTML mini (3 rows) + no date (0) = 3 rows
        assert_eq!(natural_section_content_height(clock_sec), 3);

        // Theme `widget-clocks.clock` overrides font to `tall` (7 rows) and `date: true` (+1 row) = 8 rows
        let mut wc_map = std::collections::BTreeMap::new();
        wc_map.insert(
            "clock".to_string(),
            bashmenu_core::WidgetClockConfig {
                format: Some("24h".to_string()),
                seconds: Some(true),
                blink: Some(true),
                font: Some("tall".to_string()),
                date: Some(true),
                align: Some("right".to_string()),
                color_token: Some("highlight".to_string()),
                timezone: Some("UTC".to_string()),
                ..Default::default()
            },
        );
        let theme = bashmenu_core::Theme {
            widget_clocks: Some(wc_map),
            ..Default::default()
        };
        let styles = crate::ResolvedThemeStyles::from_theme(&theme, true);
        assert_eq!(
            natural_section_content_height_with_styles(clock_sec, Some(&styles)),
            8
        );
    }

    #[test]
    fn multi_clock_ids_and_system_font_sizing() {
        let html = r##"
<!DOCTYPE html>
<html><body><table>
  <tbody id="c1" height="auto">
    <tr><td><object type="clock" font="system" date="true" timezone="UTC" /></td></tr>
  </tbody>
  <tbody id="c2" height="auto">
    <tr><td><object id="tokyo" type="clock" font="system" date="false" timezone="Asia/Tokyo" /></td></tr>
  </tbody>
  <tbody id="c3" height="auto">
    <tr><td><object type="clock" font="mini" /></td></tr>
  </tbody>
  <tbody id="menu" flex="1"></tbody>
</table></body></html>
"##;
        let tpl = parse_layout_template("multi-clock", html).expect("parse");
        let clocks = tpl.clock_widgets();
        assert_eq!(clocks.len(), 3);
        assert_eq!(clocks[0].id, "clock");
        assert_eq!(clocks[0].default_font, "system");
        assert_eq!(clocks[0].default_timezone.as_deref(), Some("UTC"));
        assert_eq!(clocks[1].id, "tokyo");
        assert_eq!(clocks[1].default_timezone.as_deref(), Some("Asia/Tokyo"));
        assert_eq!(clocks[2].id, "clock_2");

        // System font: 1 row + date (1 row) = 2 rows; without date = 1 row
        assert_eq!(
            natural_section_content_height(tpl.section_by_id("c1").unwrap()),
            2
        );
        assert_eq!(
            natural_section_content_height(tpl.section_by_id("c2").unwrap()),
            1
        );
    }

    #[test]
    fn plugin_object_fragment_injection_and_overrides() {
        let tmp = std::env::temp_dir().join("bashmenu_plugin_fragment_test");
        let plugin_dir = tmp.join("plugins").join("otd");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&plugin_dir).expect("create plugin dir");
        std::fs::write(
            plugin_dir.join("otd.html"),
            r#"<div id="otd" height="auto" tint="0%" token="text" refresh="3600">
  <br/>
  <p>{plugin:{plugin_dir}/otd.sh}</p>
  <br/>
</div>"#,
        )
        .expect("write otd.html");

        let layout_html = r##"<!DOCTYPE html>
<html><body><table>
  <tbody id="menu" flex="1"></tbody>
  <object type="plugin" name="otd"/>
</table></body></html>"##;
        let tpl = parse_layout_template_with_dirs("plugin-test", layout_html, Some(&tmp), None)
            .expect("parse layout with plugin");

        // Plugin widget metadata collected with all <div> attributes (excluding id)
        assert_eq!(tpl.plugin_widgets().len(), 1);
        let pw = &tpl.plugin_widgets()[0];
        assert_eq!(pw.id, "otd");
        assert_eq!(pw.name, "otd");
        assert_eq!(
            pw.attrs,
            vec![
                ("height".to_string(), "auto".to_string()),
                ("tint".to_string(), "0%".to_string()),
                ("token".to_string(), "text".to_string()),
                ("refresh".to_string(), "3600".to_string()),
            ]
        );
        let canon_dir = plugin_dir.canonicalize().expect("canonicalize plugin dir");
        assert_eq!(pw.plugin_dir.as_deref(), Some(canon_dir.as_path()));
        let expected_script = "{plugin_dir:otd}/otd.sh".to_string();
        assert_eq!(pw.scripts, vec![expected_script.clone()]);

        // Plugin sections are excluded from Colors -> Tinted (kept separated under Widgets:)
        assert!(tpl.tintable_regions().is_empty());

        // Dynamic height expands {plugin:...} lines + surrounding <br/> rows
        let otd_sec = tpl.section_by_id("otd").expect("otd section");
        let mut outputs = std::collections::HashMap::new();
        outputs.insert(
            expected_script.clone(),
            vec![
                "Line 1".to_string(),
                "Line 2".to_string(),
                "Line 3".to_string(),
            ],
        );
        assert_eq!(
            natural_section_content_height_with_context(otd_sec, None, Some(&outputs)),
            5
        );

        // Theme widget-plugins.otd.refresh overrides fragment's 3600
        let mut wp_attrs = std::collections::BTreeMap::new();
        wp_attrs.insert("refresh".to_string(), "900".to_string());
        let mut wp_map = std::collections::BTreeMap::new();
        wp_map.insert(
            "otd".to_string(),
            bashmenu_core::WidgetPluginConfig { attrs: wp_attrs },
        );
        let cmds = tpl.plugin_commands(Some(&wp_map));
        assert_eq!(cmds.len(), 1);
        assert_eq!(cmds[0].script, expected_script);
        assert_eq!(cmds[0].plugin_dir.as_deref(), Some(canon_dir.as_path()));
        assert_eq!(cmds[0].refresh_secs, 900);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn clock_timezone_labels_narrow_fallback_and_label_positions() {
        // UTC offset formatting
        assert_eq!(bashmenu_core::format_utc_offset(0), "UTC");
        assert_eq!(bashmenu_core::format_utc_offset(-18_000), "UTC-5");
        assert_eq!(bashmenu_core::format_utc_offset(19_800), "UTC+5:30");

        let utc_info = bashmenu_core::resolve_timezone_display_info(Some("UTC"));
        assert!(utc_info.is_explicit_tz);
        assert_eq!(utc_info.offset_label, "UTC");
        assert_eq!(utc_info.place_name, "");

        let fixed_info = bashmenu_core::resolve_timezone_display_info(Some("UTC-5"));
        assert!(fixed_info.is_explicit_tz);
        assert_eq!(fixed_info.offset_label, "UTC-5");
        assert_eq!(fixed_info.place_name, "");

        let local_info = bashmenu_core::resolve_timezone_display_info(Some("local"));
        assert!(!local_info.is_explicit_tz);
        assert_eq!(local_info.place_name, "Local");

        // Validation rejects invalid label-pos and show-timezone values
        let bad_pos = r#"<!DOCTYPE html><html><body><table>
            <tbody id="clock"><tr><td><object type="clock" label-pos="diagonal" /></td></tr></tbody>
            <tbody id="menu"><tr data-for="item"><td data-slot="label"></td></tr></tbody>
        </table></body></html>"#;
        assert!(validate_menu_layout_html("bad-pos", bad_pos).is_err());

        let bad_show = r#"<!DOCTYPE html><html><body><table>
            <tbody id="clock"><tr><td><object type="clock" show-timezone="maybe" /></td></tr></tbody>
            <tbody id="menu"><tr data-for="item"><td data-slot="label"></td></tr></tbody>
        </table></body></html>"#;
        assert!(validate_menu_layout_html("bad-show", bad_show).is_err());

        let bad_date_font = r#"<!DOCTYPE html><html><body><table>
            <tbody id="clock"><tr><td><object type="clock" date="true" date-font="comic-sans" /></td></tr></tbody>
            <tbody id="menu"><tr data-for="item"><td data-slot="label"></td></tr></tbody>
        </table></body></html>"#;
        assert!(validate_menu_layout_html("bad-date-font", bad_date_font).is_err());

        // Valid `date-font` parses into `ClockWidgetMeta` and styles the rendered date line.
        {
            let _lock = crate::unicode_font::UNICODE_TEST_LOCK
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            struct ResetGuard;
            impl Drop for ResetGuard {
                fn drop(&mut self) {
                    crate::unicode_font::set_unicode_fonts_override(None);
                }
            }
            let _guard = ResetGuard;
            crate::unicode_font::set_unicode_fonts_override(Some(true));

            let df_html = r#"<!DOCTYPE html><html><body><table>
                <tbody id="c1"><tr><td><object id="c_sup" type="clock" font="system" date="true" date-font="sup" /></td></tr></tbody>
                <tbody id="menu"><tr data-for="item"><td data-slot="label"></td></tr></tbody>
            </table></body></html>"#;
            let df_tpl = validate_menu_layout_html("date-font-ok", df_html).unwrap();
            let df_clocks = df_tpl.clock_widgets();
            assert_eq!(df_clocks[0].default_date_font, "sup");

            let c1_sec = df_tpl.section_by_id("c1").unwrap();
            let df_styles = ResolvedThemeStyles::default();
            let mut buf_df =
                ratatui::buffer::Buffer::empty(ratatui::layout::Rect::new(0, 0, 48, 2));
            render_generic_layout_section_with_context(
                ratatui::layout::Rect::new(0, 0, 48, 2),
                c1_sec,
                bashmenu_core::TextDir::Ltr,
                &df_styles,
                None,
                &mut buf_df,
            );
            let date_row: String = (0..48).map(|x| buf_df[(x, 1)].symbol()).collect();
            assert!(
                !date_row.contains(','),
                "sup clock date-font should drop commas: {date_row:?}"
            );
            assert!(
                date_row.chars().any(|c| "⁰¹²³⁴⁵⁶⁷⁸⁹".contains(c)),
                "sup clock date-font should render superscript digits: {date_row:?}"
            );

            // `date-font="wide"` widens `width="auto"` clock cells so fullwidth dates don't downgrade.
            let wide_html = r#"<!DOCTYPE html><html><body><table>
                <tbody id="c1"><tr><td><object id="c_wide" type="clock" font="system" date="true" date-font="wide" /></td></tr></tbody>
                <tbody id="menu"><tr data-for="item"><td data-slot="label"></td></tr></tbody>
            </table></body></html>"#;
            let wide_tpl = validate_menu_layout_html("date-font-wide", wide_html).unwrap();
            let SectionKind::TableBody(sup_rows) = &df_tpl.section_by_id("c1").unwrap().kind else {
                panic!("expected TableBody");
            };
            let SectionKind::TableBody(wide_rows) = &wide_tpl.section_by_id("c1").unwrap().kind
            else {
                panic!("expected TableBody");
            };
            let sup_w = natural_cell_content_width_with_styles(
                &sup_rows[0].cells[0],
                None,
                Some(&df_styles),
            )
            .unwrap();
            let wide_w = natural_cell_content_width_with_styles(
                &wide_rows[0].cells[0],
                None,
                Some(&df_styles),
            )
            .unwrap();
            assert!(
                wide_w > sup_w,
                "wide date-font ({wide_w}) should widen auto clock cell beyond single-width ({sup_w})"
            );
        }

        // ClockWidgetMeta captures label, show-timezone, and label-pos
        let html = r#"<!DOCTYPE html><html><body><table>
            <tbody id="c1"><tr><td><object id="east" type="clock" font="system" date="true" timezone="UTC-5" label="Eastern" show-timezone="auto" label-pos="top" /></td></tr></tbody>
            <tbody id="c2"><tr><td><object id="west" type="clock" font="system" date="true" timezone="UTC-8" label="Pacific" label-pos="inline" /></td></tr></tbody>
            <tbody id="c3"><tr><td><object id="side" type="clock" font="system" date="false" timezone="UTC" label="Zulu" label-pos="start" /></td></tr></tbody>
            <tbody id="menu"><tr data-for="item"><td data-slot="label"></td></tr></tbody>
        </table></body></html>"#;
        let tpl = validate_menu_layout_html("clock-labels", html).expect("valid clock labels");
        let clocks = tpl.clock_widgets();
        assert_eq!(clocks.len(), 3);
        assert_eq!(clocks[0].default_label.as_deref(), Some("Eastern"));
        assert_eq!(clocks[0].default_show_timezone, "auto");
        assert_eq!(clocks[0].default_label_pos, "top");

        // Top label adds +1 row on top of system font (1) + date (1) = 3 rows
        let c1_sec = tpl.section_by_id("c1").unwrap();
        assert_eq!(natural_section_content_height(c1_sec), 3);

        // Render top label above digits
        let styles = ResolvedThemeStyles::default();
        let mut buf_top = ratatui::buffer::Buffer::empty(ratatui::layout::Rect::new(0, 0, 30, 3));
        render_generic_layout_section_with_context(
            ratatui::layout::Rect::new(0, 0, 30, 3),
            c1_sec,
            bashmenu_core::TextDir::Ltr,
            &styles,
            None,
            &mut buf_top,
        );
        let row0: String = (0..30).map(|x| buf_top[(x, 0)].symbol()).collect();
        assert!(row0.contains("Eastern (UTC-5)"), "row0 was: {row0}");

        // Narrow inline fallback preserves the timezone label instead of chopping it
        let c2_sec = tpl.section_by_id("c2").unwrap();
        let mut buf_narrow =
            ratatui::buffer::Buffer::empty(ratatui::layout::Rect::new(0, 0, 18, 2));
        render_generic_layout_section_with_context(
            ratatui::layout::Rect::new(0, 0, 18, 2),
            c2_sec,
            bashmenu_core::TextDir::Ltr,
            &styles,
            None,
            &mut buf_narrow,
        );
        let narrow_row1: String = (0..18).map(|x| buf_narrow[(x, 1)].symbol()).collect();
        assert!(
            narrow_row1.contains("Pacific (UTC-8)"),
            "narrow fallback should keep label intact, got: {narrow_row1}"
        );

        // Start label mirrors in RTL (appears on the right side in RTL, left side in LTR)
        let c3_sec = tpl.section_by_id("c3").unwrap();
        let mut buf_ltr = ratatui::buffer::Buffer::empty(ratatui::layout::Rect::new(0, 0, 30, 1));
        render_generic_layout_section_with_context(
            ratatui::layout::Rect::new(0, 0, 30, 1),
            c3_sec,
            bashmenu_core::TextDir::Ltr,
            &styles,
            None,
            &mut buf_ltr,
        );
        let ltr_row: String = (0..30).map(|x| buf_ltr[(x, 0)].symbol()).collect();
        assert!(ltr_row.starts_with("Zulu (UTC)"), "LTR start: {ltr_row}");

        let mut buf_rtl = ratatui::buffer::Buffer::empty(ratatui::layout::Rect::new(0, 0, 30, 1));
        render_generic_layout_section_with_context(
            ratatui::layout::Rect::new(0, 0, 30, 1),
            c3_sec,
            bashmenu_core::TextDir::Rtl,
            &styles,
            None,
            &mut buf_rtl,
        );
        let rtl_row: String = (0..30).map(|x| buf_rtl[(x, 0)].symbol()).collect();
        assert!(rtl_row.ends_with("Zulu (UTC)"), "RTL start: {rtl_row}");

        // Big-font LED clock with label-pos="left" on a 35-col pane falls back to Inline instead of squishing LED digits
        let led_left_html = r#"<!DOCTYPE html><html><body><table>
            <tbody id="led"><tr><td><object type="clock" font="led" date="true" timezone="UTC-5" label="Eastern" label-pos="left" /></td></tr></tbody>
            <tbody id="menu"><tr data-for="item"><td data-slot="label"></td></tr></tbody>
        </table></body></html>"#;
        let led_tpl = validate_menu_layout_html("led-left", led_left_html).unwrap();
        let led_sec = led_tpl.section_by_id("led").unwrap();
        let mut buf_led = ratatui::buffer::Buffer::empty(ratatui::layout::Rect::new(0, 0, 35, 5));
        render_generic_layout_section_with_context(
            ratatui::layout::Rect::new(0, 0, 35, 5),
            led_sec,
            bashmenu_core::TextDir::Ltr,
            &styles,
            None,
            &mut buf_led,
        );
        let led_bot: String = (0..35).map(|x| buf_led[(x, 4)].symbol()).collect();
        assert!(
            led_bot.contains("Eastern (UTC-5)"),
            "narrow LED left label should fall back to inline bottom row, got: {led_bot}"
        );

        // Multi-row <tbody> with label-pos="top" clock reserves its full 3 rows without clipping row 2
        let multi_row_clock_html = r#"<!DOCTYPE html><html><body><table>
            <tbody id="multi">
              <tr><td><object type="clock" font="system" date="true" timezone="UTC-5" label="Eastern" label-pos="top" /></td></tr>
              <tr><td>ROW2</td></tr>
            </tbody>
            <tbody id="menu"><tr data-for="item"><td data-slot="label"></td></tr></tbody>
        </table></body></html>"#;
        let mr_tpl = validate_menu_layout_html("mr-clock", multi_row_clock_html).unwrap();
        let mr_sec = mr_tpl.section_by_id("multi").unwrap();
        let mut buf_mr = ratatui::buffer::Buffer::empty(ratatui::layout::Rect::new(0, 0, 30, 5));
        render_generic_layout_section_with_context(
            ratatui::layout::Rect::new(0, 0, 30, 5),
            mr_sec,
            bashmenu_core::TextDir::Ltr,
            &styles,
            None,
            &mut buf_mr,
        );
        let mr_row0: String = (0..30).map(|x| buf_mr[(x, 0)].symbol()).collect();
        let mr_row3: String = (0..30).map(|x| buf_mr[(x, 3)].symbol()).collect();
        assert!(mr_row0.contains("Eastern (UTC-5)"), "mr_row0: {mr_row0}");
        assert!(mr_row3.contains("ROW2"), "mr_row3: {mr_row3}");
    }

    #[test]
    fn test_wrap_styled_spans_preserves_leading_indentation() {
        let base = ratatui::style::Style::default();
        let flatten = |lines: Vec<Vec<ratatui::text::Span<'static>>>| -> Vec<String> {
            lines
                .into_iter()
                .map(|line| {
                    line.into_iter()
                        .map(|sp| sp.content.into_owned())
                        .collect::<String>()
                })
                .collect()
        };

        // Calendar-style leading spaces must stay intact on line 0.
        let cal_row1 = vec![ratatui::text::Span::styled("       1  2  3  4  5", base)];
        assert_eq!(
            flatten(wrap_styled_spans(cal_row1, 30)),
            vec!["       1  2  3  4  5"]
        );
        let cal_row2 = vec![ratatui::text::Span::styled(" 6  7  8  9 10 11 12", base)];
        assert_eq!(
            flatten(wrap_styled_spans(cal_row2, 30)),
            vec![" 6  7  8  9 10 11 12"]
        );

        // Wrapped continuation lines must still NOT begin with stray whitespace.
        let prose = vec![ratatui::text::Span::styled("  alpha beta gamma", base)];
        assert_eq!(
            flatten(wrap_styled_spans(prose, 12)),
            vec!["  alpha beta", "gamma"]
        );

        // Narrow pane where leading spaces + first word exceed max_w must not emit a blank line.
        let narrow = vec![ratatui::text::Span::styled("    hello", base)];
        assert_eq!(flatten(wrap_styled_spans(narrow, 6)), vec!["hello"]);

        // Narrow pane where leading spaces alone exceed max_w must not emit a blank line.
        let super_narrow = vec![ratatui::text::Span::styled("       1", base)];
        assert_eq!(flatten(wrap_styled_spans(super_narrow, 5)), vec!["1"]);
    }

    #[test]
    fn test_section_align_fallback_and_spinner_object_and_loading_placeholder() {
        // 1. expand_plugin_lines_with_loading shows spinner placeholder while in-flight & uncached
        let empty_outputs = std::collections::HashMap::new();
        let mut in_flight = std::collections::HashSet::new();
        in_flight.insert("cal".to_string());
        let loading = expand_plugin_lines_with_loading(
            "{plugin:cal}",
            Some(&empty_outputs),
            Some(&in_flight),
            crate::spinner::SpinnerStyle::Ascii,
        )
        .expect("plugin placeholder should expand");
        assert_eq!(loading.len(), 1);
        assert!(
            loading[0].contains("Loading..."),
            "expected loading placeholder, got {:?}",
            loading
        );

        // Once cached, cached output takes precedence over in-flight loading placeholder
        let mut cached = std::collections::HashMap::new();
        cached.insert("cal".to_string(), vec!["Cached Calendar".to_string()]);
        let done = expand_plugin_lines_with_loading(
            "{plugin:cal}",
            Some(&cached),
            Some(&in_flight),
            crate::spinner::SpinnerStyle::Ascii,
        )
        .expect("cached plugin should expand");
        assert_eq!(done, vec!["Cached Calendar"]);

        // 2. <object type="spinner" ... /> is detected by has_spinner_object() and renders aligned
        let html = r#"<html><body>
            <tbody id="hdr"><tr><td><object type="spinner" style="ascii" label="Syncing" align="center" /></td></tr></tbody>
            <tbody id="menu"><tr data-for="item in menu.items"><td data-slot="label"></td></tr></tbody>
        </body></html>"#;
        let tpl =
            parse_layout_template("spinner-test", html).expect("valid layout with spinner object");
        assert!(tpl.has_spinner_object());

        let styles = ResolvedThemeStyles::default();
        let area = ratatui::layout::Rect::new(0, 0, 40, 5);
        let mut buf = ratatui::buffer::Buffer::empty(area);
        let hdr = tpl.section_by_id("hdr").expect("hdr section");
        render_generic_layout_section_with_context(
            ratatui::layout::Rect::new(0, 0, 40, 1),
            hdr,
            bashmenu_core::TextDir::Ltr,
            &styles,
            None,
            &mut buf,
        );
        let row: String = (0..40).map(|x| buf[(x, 0)].symbol()).collect::<String>();
        assert!(
            row.contains("Syncing"),
            "expected spinner label in row, got {row:?}"
        );
        let start_col = row.find("Syncing").unwrap();
        assert!(
            start_col > 5,
            "expected centered spinner label, got col {start_col} in {row:?}"
        );

        // 3. Section-level align="center" applies to child static/plugin text cells
        let html_align = r#"<html><body>
            <tbody id="box" align="center"><tr><td flex="1">Centered</td></tr></tbody>
            <tbody id="menu"><tr data-for="item in menu.items"><td data-slot="label"></td></tr></tbody>
        </body></html>"#;
        let tpl_align =
            parse_layout_template("align-test", html_align).expect("valid aligned section");
        let box_sec = tpl_align.section_by_id("box").expect("box section");
        let mut buf2 = ratatui::buffer::Buffer::empty(area);
        render_generic_layout_section_with_context(
            ratatui::layout::Rect::new(0, 0, 40, 1),
            box_sec,
            bashmenu_core::TextDir::Ltr,
            &styles,
            None,
            &mut buf2,
        );
        let row2: String = (0..40).map(|x| buf2[(x, 0)].symbol()).collect::<String>();
        let col2 = row2.find("Centered").expect("Centered should render");
        assert!(
            (14..=18).contains(&col2),
            "expected Centered near column 16, got col {col2} in {row2:?}"
        );

        // 4. Plugin fragment with align="center" centers its <p> rows
        let (mut plugin_sec, _) =
            parser::parse_plugin_fragment("cal", r#"<div><p>December 2026</p></div>"#);
        plugin_sec.align = Some(bashmenu_core::Align::Center);
        let mut buf3 = ratatui::buffer::Buffer::empty(area);
        render_generic_layout_section_with_context(
            ratatui::layout::Rect::new(0, 0, 40, 1),
            &plugin_sec,
            bashmenu_core::TextDir::Ltr,
            &styles,
            None,
            &mut buf3,
        );
        let row3: String = (0..40).map(|x| buf3[(x, 0)].symbol()).collect::<String>();
        let col3 = row3
            .find("December 2026")
            .expect("December 2026 should render");
        assert!(
            (12..=15).contains(&col3),
            "expected December 2026 near column 13, got col {col3} in {row3:?}"
        );
    }

    #[test]
    fn test_container_align_valign_scoping_and_vertical_rendering() {
        let styles = ResolvedThemeStyles::default();
        let html = r#"<html><body max-width="40" max-height="10" align="right" valign="bottom">
            <tbody id="row_test" height="5">
                <tr align="center" valign="bottom">
                    <td width="50%" align="left" valign="top">TopLeft</td>
                    <td width="50%">BotCenter</td>
                </tr>
            </tbody>
            <tbody id="nested_test" align="center" valign="middle" height="3">
                <tr>
                    <td flex="1">
                        <table><tbody><tr><td flex="1">InnerDefault</td></tr></tbody></table>
                    </td>
                </tr>
            </tbody>
            <tbody id="menu"><tr data-for="item in menu.items"><td data-slot="label"></td></tr></tbody>
        </body></html>"#;
        let tpl = parse_layout_template("valign-test", html).expect("valid valign layout");
        assert_eq!(tpl.body.align, bashmenu_core::Align::Right);
        assert_eq!(tpl.body.valign, Some(bashmenu_core::VAlign::Bottom));

        let win = solver::solve_window_rect(
            ratatui::layout::Rect::new(0, 0, 80, 24),
            &tpl.body,
            bashmenu_core::TextDir::Ltr,
        );
        assert_eq!(win, ratatui::layout::Rect::new(40, 14, 40, 10));

        // Direct child override (<td align="left" valign="top">) vs inherited (<tr align="center" valign="bottom">)
        let row_sec = tpl.section_by_id("row_test").expect("row_test");
        let area = ratatui::layout::Rect::new(0, 0, 40, 5);
        let mut buf = ratatui::buffer::Buffer::empty(area);
        render_generic_layout_section_with_context(
            area,
            row_sec,
            bashmenu_core::TextDir::Ltr,
            &styles,
            None,
            &mut buf,
        );
        let top_row: String = (0..40).map(|x| buf[(x, 0)].symbol()).collect();
        let bot_row: String = (0..40).map(|x| buf[(x, 4)].symbol()).collect();
        assert_eq!(
            top_row.find("TopLeft"),
            Some(0),
            "explicit align=left valign=top must stay at (0,0), got {top_row:?}"
        );
        let bc_col = bot_row
            .find("BotCenter")
            .expect("inherited valign=bottom must render on bottom row");
        assert!(
            (24..=27).contains(&bc_col),
            "inherited align=center in right 20-col half expected near 25, got {bc_col} in {bot_row:?}"
        );

        // Nested <table> inside aligned <tbody> must NOT inherit outer alignment (stays top-left)
        let nested_sec = tpl.section_by_id("nested_test").expect("nested_test");
        if let SectionKind::TableBody(rows) = &nested_sec.kind {
            let inner_sec = &rows[0].cells[0].children[0];
            if let SectionKind::TableBody(inner_rows) = &inner_sec.kind {
                let inner_cell = &inner_rows[0].cells[0];
                assert!(!inner_cell.align_explicit);
                assert_eq!(inner_cell.align, bashmenu_core::Align::Start);
                assert_eq!(inner_cell.valign, None);
            } else {
                panic!("expected inner TableBody");
            }
        } else {
            panic!("expected outer TableBody");
        }

        // Multi-row tbody with valign="bottom" containing a big banner + text row must not clip
        let html_multi = r#"<html><body>
            <tbody id="multi_bot" valign="bottom" height="10">
                <tr><td flex="1"><object type="banner" font="slim" text="HI" /></td></tr>
                <tr><td flex="1">Caption</td></tr>
            </tbody>
            <tbody id="menu"><tr data-for="item in menu.items"><td data-slot="label"></td></tr></tbody>
        </body></html>"#;
        let tpl_multi = parse_layout_template("multi-bot", html_multi).expect("valid multi-row");
        let multi_sec = tpl_multi.section_by_id("multi_bot").expect("multi_bot");
        let area_m = ratatui::layout::Rect::new(0, 0, 40, 10);
        let mut buf_m = ratatui::buffer::Buffer::empty(area_m);
        render_generic_layout_section_with_context(
            area_m,
            multi_sec,
            bashmenu_core::TextDir::Ltr,
            &styles,
            None,
            &mut buf_m,
        );
        let cap_row: String = (0..40).map(|x| buf_m[(x, 9)].symbol()).collect();
        assert!(
            cap_row.contains("Caption"),
            "expected Caption unclipped on bottom row 9, got {cap_row:?}"
        );
    }
}

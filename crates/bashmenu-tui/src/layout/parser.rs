//! Zero-dependency HTML template parser for BashMenu TUI layouts.

use super::ast::{
    BodyDef, BorderSpec, CellDef, HrDef, LayoutTemplate, OverflowMode, Padding, RowTemplate,
    ScrollMode, SectionBorder, SectionDef, SectionKind, SizeSpec,
};
use bashmenu_core::{extract_html_align, extract_html_dir, html_attr, tokenize_html, HtmlToken};
use std::fmt;

/// Compiled-in primary menu layout used as the immutable built-in fallback.
pub const BUILTIN_DEFAULT_MENU_LAYOUT: &str =
    include_str!("../../../../defaults/layouts/menu.html");

/// Compiled-in primary note layout used as the immutable built-in fallback for
/// `NoteViewerModal` and `NoteEditorModal`.
pub const BUILTIN_DEFAULT_NOTE_LAYOUT: &str =
    include_str!("../../../../defaults/layouts/note-layout.html");

/// Error returned when parsing an HTML layout template fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutParseError {
    /// Human-readable description of the syntax or structural issue.
    pub message: String,
}

impl LayoutParseError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for LayoutParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for LayoutParseError {}

/// Parses a `SizeSpec` from explicit `size` and optional `flex` attributes.
fn parse_size_spec(size_attr: Option<&str>, flex_attr: Option<&str>) -> SizeSpec {
    if let Some(flex_raw) = flex_attr {
        if let Ok(weight) = flex_raw.trim().parse::<u16>() {
            if weight > 0 {
                return SizeSpec::Flex(weight);
            }
        }
    }
    let Some(raw) = size_attr.map(str::trim).filter(|s| !s.is_empty()) else {
        return SizeSpec::Auto;
    };
    if raw.eq_ignore_ascii_case("auto") {
        return SizeSpec::Auto;
    }
    if let Some(pct_str) = raw.strip_suffix('%') {
        if let Ok(pct) = pct_str.trim().parse::<u8>() {
            return SizeSpec::Percent(pct.min(100));
        }
    }
    if let Ok(fixed) = raw.parse::<u16>() {
        return SizeSpec::Fixed(fixed);
    }
    SizeSpec::Auto
}

fn parse_optional_size(attr: Option<&str>) -> Option<SizeSpec> {
    attr.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|raw| parse_size_spec(Some(raw), None))
}

fn parse_border_spec(attr: Option<&str>) -> BorderSpec {
    match attr.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
        Some("none") | Some("false") | Some("0") => BorderSpec::None,
        Some("single") => BorderSpec::Single,
        Some("double") => BorderSpec::Double,
        Some("rounded") | Some("round") => BorderSpec::Rounded,
        _ => BorderSpec::Theme,
    }
}

fn parse_section_border(attr: Option<&str>) -> SectionBorder {
    match attr.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
        Some("theme") | Some("true") | Some("1") | Some("box") => SectionBorder::Theme,
        Some("single") => SectionBorder::Single,
        Some("double") => SectionBorder::Double,
        Some("rounded") | Some("round") => SectionBorder::Rounded,
        Some("top") => SectionBorder::Top,
        Some("bottom") => SectionBorder::Bottom,
        _ => SectionBorder::None,
    }
}

fn parse_overflow(attr: Option<&str>) -> OverflowMode {
    match attr.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
        Some("marquee") => OverflowMode::Marquee,
        Some("wrap") => OverflowMode::Wrap,
        _ => OverflowMode::Truncate,
    }
}

fn parse_scroll(attr: Option<&str>) -> ScrollMode {
    match attr.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
        Some("vertical") | Some("y") | Some("auto") => ScrollMode::Vertical,
        Some("vertical-carousel") | Some("carousel-v") => ScrollMode::VerticalCarousel,
        Some("horizontal-carousel") | Some("carousel-h") => ScrollMode::HorizontalCarousel,
        _ => ScrollMode::None,
    }
}

fn parse_optional_bool_attr(attr: Option<&str>) -> Option<bool> {
    match attr.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
        Some("true") | Some("1") | Some("yes") => Some(true),
        Some("false") | Some("0") | Some("no") => Some(false),
        _ => None,
    }
}

fn parse_bool_attr(attr: Option<&str>, default: bool) -> bool {
    match attr.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
        Some("true") | Some("1") | Some("yes") | Some("theme") => true,
        Some("false") | Some("0") | Some("no") | Some("none") => false,
        _ => default,
    }
}

fn non_empty_attr(attrs: &[(String, String)], key: &str) -> Option<String> {
    html_attr(attrs, key)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

/// Parses an HTML layout template string into a compiled [`LayoutTemplate`].
pub fn parse_layout_template(
    name: impl Into<String>,
    html: &str,
) -> Result<LayoutTemplate, LayoutParseError> {
    let name = name.into();
    let tokens = tokenize_html(html);

    let mut lang: Option<String> = None;
    let mut html_dir = None;
    let mut title: Option<String> = None;
    let mut in_title = false;
    let mut title_buf = String::new();

    let mut saw_body = false;
    let mut body = BodyDef {
        border: BorderSpec::Theme,
        shadow: true,
        ..BodyDef::default()
    };

    let mut current_tbody: Option<SectionDef> = None;
    let mut current_row: Option<RowTemplate> = None;
    let mut current_cell: Option<CellDef> = None;
    let mut cell_text_buf = String::new();

    for token in tokens {
        match token {
            HtmlToken::StartTag {
                name: tag,
                attrs,
                self_closing,
            } => match tag.as_str() {
                "html" => {
                    lang = non_empty_attr(&attrs, "lang");
                    html_dir = extract_html_dir(&attrs);
                }
                "title" => {
                    if !self_closing {
                        in_title = true;
                        title_buf.clear();
                    }
                }
                "body" => {
                    saw_body = true;
                    body.dir = extract_html_dir(&attrs);
                    body.border = parse_border_spec(html_attr(&attrs, "border"));
                    body.shadow = parse_bool_attr(html_attr(&attrs, "shadow"), true);
                    if let Some(pad_raw) = html_attr(&attrs, "padding") {
                        body.padding = Padding::parse(pad_raw).ok_or_else(|| {
                            LayoutParseError::new(format!(
                                "invalid padding attribute on <body>: '{pad_raw}'"
                            ))
                        })?;
                    }
                    body.max_width =
                        html_attr(&attrs, "max-width").and_then(|v| v.trim().parse::<u16>().ok());
                    body.max_height =
                        html_attr(&attrs, "max-height").and_then(|v| v.trim().parse::<u16>().ok());
                    if let Some(a) = extract_html_align(&attrs) {
                        body.align = a;
                    }
                    body.title = non_empty_attr(&attrs, "title");
                }
                "tbody" => {
                    if let Some(prev) = current_tbody.take() {
                        body.sections.push(prev);
                    }
                    let sec = SectionDef {
                        id: non_empty_attr(&attrs, "id"),
                        kind: SectionKind::TableBody(Vec::new()),
                        height: parse_size_spec(
                            html_attr(&attrs, "height"),
                            html_attr(&attrs, "flex"),
                        ),
                        min_height: html_attr(&attrs, "min-height")
                            .and_then(|v| v.trim().parse::<u16>().ok()),
                        max_height: parse_optional_size(html_attr(&attrs, "max-height")),
                        expanded_max_height: parse_optional_size(html_attr(
                            &attrs,
                            "expanded-max-height",
                        )),
                        scroll: parse_scroll(html_attr(&attrs, "scroll")),
                        wrap: parse_optional_bool_attr(html_attr(&attrs, "wrap")),
                        item_width: html_attr(&attrs, "item-width")
                            .and_then(|v| v.trim().parse::<u16>().ok()),
                        visible_siblings: html_attr(&attrs, "visible-siblings")
                            .or_else(|| html_attr(&attrs, "siblings"))
                            .and_then(|v| v.trim().parse::<usize>().ok()),
                        border: parse_section_border(html_attr(&attrs, "border")),
                        align: extract_html_align(&attrs),
                        data_if: non_empty_attr(&attrs, "data-if"),
                        token: non_empty_attr(&attrs, "token"),
                    };
                    if self_closing {
                        body.sections.push(sec);
                    } else {
                        current_tbody = Some(sec);
                    }
                }
                "widget" => {
                    if let Some(prev) = current_tbody.take() {
                        body.sections.push(prev);
                    }
                    let widget_id = non_empty_attr(&attrs, "id").ok_or_else(|| {
                        LayoutParseError::new("<widget> requires a non-empty id attribute")
                    })?;
                    body.sections.push(SectionDef {
                        id: Some(widget_id.clone()),
                        kind: SectionKind::Widget { id: widget_id },
                        height: parse_size_spec(
                            html_attr(&attrs, "height"),
                            html_attr(&attrs, "flex"),
                        ),
                        min_height: html_attr(&attrs, "min-height")
                            .and_then(|v| v.trim().parse::<u16>().ok()),
                        max_height: parse_optional_size(html_attr(&attrs, "max-height")),
                        expanded_max_height: parse_optional_size(html_attr(
                            &attrs,
                            "expanded-max-height",
                        )),
                        scroll: ScrollMode::None,
                        wrap: None,
                        item_width: None,
                        visible_siblings: None,
                        border: parse_section_border(html_attr(&attrs, "border")),
                        align: extract_html_align(&attrs),
                        data_if: non_empty_attr(&attrs, "data-if"),
                        token: non_empty_attr(&attrs, "token"),
                    });
                }
                "row" => {
                    // Shorthand standalone single-row section outside <tbody>
                    if current_tbody.is_none() {
                        let sec = SectionDef {
                            id: non_empty_attr(&attrs, "id"),
                            kind: SectionKind::TableBody(Vec::new()),
                            height: parse_size_spec(
                                html_attr(&attrs, "height"),
                                html_attr(&attrs, "flex"),
                            ),
                            min_height: html_attr(&attrs, "min-height")
                                .and_then(|v| v.trim().parse::<u16>().ok()),
                            max_height: parse_optional_size(html_attr(&attrs, "max-height")),
                            expanded_max_height: parse_optional_size(html_attr(
                                &attrs,
                                "expanded-max-height",
                            )),
                            scroll: ScrollMode::None,
                            wrap: None,
                            item_width: None,
                            visible_siblings: None,
                            border: parse_section_border(html_attr(&attrs, "border")),
                            align: extract_html_align(&attrs),
                            data_if: non_empty_attr(&attrs, "data-if"),
                            token: non_empty_attr(&attrs, "token"),
                        };
                        current_tbody = Some(sec);
                        current_row = Some(RowTemplate {
                            id: non_empty_attr(&attrs, "id"),
                            data_for: non_empty_attr(&attrs, "data-for"),
                            data_when: non_empty_attr(&attrs, "data-when"),
                            data_if: non_empty_attr(&attrs, "data-if"),
                            token: non_empty_attr(&attrs, "token"),
                            active_token: non_empty_attr(&attrs, "active-token"),
                            cells: Vec::new(),
                        });
                    }
                }
                "tr" => {
                    if current_tbody.is_none() {
                        current_tbody = Some(SectionDef {
                            id: None,
                            kind: SectionKind::TableBody(Vec::new()),
                            height: SizeSpec::Auto,
                            min_height: None,
                            max_height: None,
                            expanded_max_height: None,
                            scroll: ScrollMode::None,
                            wrap: None,
                            item_width: None,
                            visible_siblings: None,
                            border: SectionBorder::None,
                            align: None,
                            data_if: None,
                            token: None,
                        });
                    }
                    let row = RowTemplate {
                        id: non_empty_attr(&attrs, "id"),
                        data_for: non_empty_attr(&attrs, "data-for"),
                        data_when: non_empty_attr(&attrs, "data-when"),
                        data_if: non_empty_attr(&attrs, "data-if"),
                        token: non_empty_attr(&attrs, "token"),
                        active_token: non_empty_attr(&attrs, "active-token"),
                        cells: Vec::new(),
                    };
                    if !self_closing {
                        current_row = Some(row);
                    }
                }
                "td" | "th" | "col" => {
                    let cell = CellDef {
                        id: non_empty_attr(&attrs, "id"),
                        slot: non_empty_attr(&attrs, "data-slot"),
                        colspan: html_attr(&attrs, "colspan")
                            .and_then(|v| v.trim().parse::<u16>().ok())
                            .filter(|&n| n > 0)
                            .unwrap_or(1),
                        width: parse_size_spec(
                            html_attr(&attrs, "width"),
                            html_attr(&attrs, "flex"),
                        ),
                        max_width: parse_optional_size(html_attr(&attrs, "max-width")),
                        align: extract_html_align(&attrs).unwrap_or_default(),
                        overflow: parse_overflow(html_attr(&attrs, "overflow")),
                        priority_high: html_attr(&attrs, "priority")
                            .is_some_and(|p| p.trim().eq_ignore_ascii_case("high")),
                        data_if: non_empty_attr(&attrs, "data-if"),
                        token: non_empty_attr(&attrs, "token"),
                        hr: None,
                        static_text: None,
                    };
                    if self_closing {
                        if let Some(row) = current_row.as_mut() {
                            row.cells.push(cell);
                        }
                    } else {
                        current_cell = Some(cell);
                        cell_text_buf.clear();
                    }
                }
                "hr" => {
                    let hr = HrDef {
                        char_expr: non_empty_attr(&attrs, "char"),
                        length_expr: non_empty_attr(&attrs, "length"),
                    };
                    if let Some(cell) = current_cell.as_mut() {
                        cell.hr = Some(hr);
                    }
                }
                _ => {}
            },
            HtmlToken::EndTag { name: tag } => match tag.as_str() {
                "title" => {
                    in_title = false;
                    let trimmed = title_buf.trim();
                    if !trimmed.is_empty() {
                        title = Some(trimmed.to_string());
                    }
                }
                "td" | "th" | "col" => {
                    if let Some(mut cell) = current_cell.take() {
                        let trimmed = cell_text_buf.trim();
                        if !trimmed.is_empty() && cell.slot.is_none() && cell.hr.is_none() {
                            cell.static_text = Some(trimmed.to_string());
                        }
                        cell_text_buf.clear();
                        if let Some(row) = current_row.as_mut() {
                            row.cells.push(cell);
                        }
                    }
                }
                "tr" => {
                    if let Some(row) = current_row.take() {
                        if let Some(SectionDef {
                            kind: SectionKind::TableBody(rows),
                            ..
                        }) = current_tbody.as_mut()
                        {
                            rows.push(row);
                        }
                    }
                }
                "row" => {
                    if let Some(row) = current_row.take() {
                        if let Some(mut sec) = current_tbody.take() {
                            if let SectionKind::TableBody(rows) = &mut sec.kind {
                                rows.push(row);
                            }
                            body.sections.push(sec);
                        }
                    }
                }
                "tbody" => {
                    if let Some(sec) = current_tbody.take() {
                        body.sections.push(sec);
                    }
                }
                _ => {}
            },
            HtmlToken::Text(text) => {
                if in_title {
                    title_buf.push_str(&text);
                } else if current_cell.is_some() {
                    cell_text_buf.push_str(&text);
                }
            }
            HtmlToken::Comment(_) => {}
        }
    }

    if let Some(sec) = current_tbody.take() {
        body.sections.push(sec);
    }

    if !saw_body {
        return Err(LayoutParseError::new(format!(
            "layout '{name}' is missing a <body> element"
        )));
    }
    if body.sections.is_empty() {
        return Err(LayoutParseError::new(format!(
            "layout '{name}' contains no layout sections (<tbody>, <row>, or <widget>)"
        )));
    }

    Ok(LayoutTemplate {
        name,
        lang,
        dir: html_dir,
        title,
        body,
    })
}

/// Performs a cursory structural lint verifying that `html` is a valid
/// BashMenu layout template (not an arbitrary HTML document).
///
/// Requires a parseable `<body>` containing either a `menu` section
/// (`<tbody id="menu">` with at least one row defining `data-for` or a
/// `data-slot` cell) or at least one `<widget id="..." />` mount point.
pub fn validate_menu_layout_html(
    name: impl Into<String>,
    html: &str,
) -> Result<LayoutTemplate, LayoutParseError> {
    let tpl = parse_layout_template(name, html)?;

    let has_menu_section = tpl
        .section_by_id("menu")
        .is_some_and(|sec| match &sec.kind {
            SectionKind::TableBody(rows) => rows.iter().any(|r| {
                r.data_for.is_some() || r.cells.iter().any(|c| c.slot.is_some() || c.hr.is_some())
            }),
            SectionKind::Widget { .. } => true,
        });
    let has_widget_section = tpl
        .body
        .sections
        .iter()
        .any(|sec| matches!(sec.kind, SectionKind::Widget { .. }));

    if !has_menu_section && !has_widget_section {
        return Err(LayoutParseError::new(format!(
            "layout '{}' must define a <tbody id=\"menu\"> section with data-for/data-slot rows or a <widget> mount",
            tpl.name
        )));
    }

    Ok(tpl)
}

/// Loads the compiled-in default menu layout template.
pub fn load_default_menu_layout() -> LayoutTemplate {
    parse_layout_template("menu", BUILTIN_DEFAULT_MENU_LAYOUT)
        .expect("compiled-in defaults/layouts/menu.html must be valid")
}

/// Performs a cursory structural lint verifying that `html` is a valid
/// BashMenu note layout template (distinct from main menu layouts).
///
/// Requires a parseable `<body>` containing a `<tbody id="content">` section
/// with at least one cell defining `data-slot="body"`.
pub fn validate_note_layout_html(
    name: impl Into<String>,
    html: &str,
) -> Result<LayoutTemplate, LayoutParseError> {
    let tpl = parse_layout_template(name, html)?;

    let has_content_section = tpl
        .section_by_id("content")
        .is_some_and(|sec| match &sec.kind {
            SectionKind::TableBody(rows) => rows.iter().any(|r| {
                r.cells.iter().any(|c| {
                    c.slot
                        .as_deref()
                        .is_some_and(|s| s.eq_ignore_ascii_case("body"))
                })
            }),
            SectionKind::Widget { .. } => true,
        });

    if !has_content_section {
        return Err(LayoutParseError::new(format!(
            "note layout '{}' must define a <tbody id=\"content\"> section with a data-slot=\"body\" cell",
            tpl.name
        )));
    }

    Ok(tpl)
}

/// Loads the compiled-in default note layout template.
pub fn load_default_note_layout() -> LayoutTemplate {
    validate_note_layout_html("note-layout", BUILTIN_DEFAULT_NOTE_LAYOUT)
        .expect("compiled-in defaults/layouts/note-layout.html must be valid")
}

/// Parses an optional custom note layout HTML string, falling back cleanly to
/// the compiled-in default note layout if parsing or validation fails.
pub fn load_note_layout_with_fallback(
    name: &str,
    custom_html: Option<&str>,
) -> (LayoutTemplate, Option<String>) {
    let Some(html) = custom_html else {
        return (load_default_note_layout(), None);
    };
    match validate_note_layout_html(name, html) {
        Ok(tpl) => (tpl, None),
        Err(err) => (
            load_default_note_layout(),
            Some(format!(
                "Note layout '{name}' error ({err}); fell back to built-in default"
            )),
        ),
    }
}

/// Parses an optional custom layout HTML string, falling back cleanly to the
/// compiled-in default menu layout if parsing fails.
///
/// Returns `(template, Some(warning))` when fallback occurred so callers can
/// display a non-blocking toast notification.
pub fn load_layout_with_fallback(
    name: &str,
    custom_html: Option<&str>,
) -> (LayoutTemplate, Option<String>) {
    let Some(html) = custom_html else {
        return (load_default_menu_layout(), None);
    };
    match parse_layout_template(name, html) {
        Ok(tpl) => (tpl, None),
        Err(err) => (
            load_default_menu_layout(),
            Some(format!(
                "Layout '{name}' error ({err}); fell back to built-in default"
            )),
        ),
    }
}

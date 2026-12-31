//! Zero-dependency HTML template parser for BashMenu TUI layouts.

use super::ast::{
    split_attr_tokens, BodyDef, BorderSpec, CellDef, ClockLabelPos, ClockShowTimezone, HrDef,
    LayoutTemplate, OverflowMode, Padding, RowTemplate, ScrollMode, SectionBorder,
    SectionBorderStyle, SectionDef, SectionKind, SizeSpec,
};
use bashmenu_core::{
    extract_html_align, extract_html_dir, extract_html_valign, html_attr, tokenize_html, HtmlToken,
};
use std::fmt;

/// Compiled-in primary menu layout used as the immutable built-in fallback.
pub const BUILTIN_DEFAULT_MENU_LAYOUT: &str =
    include_str!("../../../../defaults/layouts/menu.html");

/// Compiled-in primary note layout used as the immutable built-in fallback for
/// `NoteViewerModal` and `NoteEditorModal`.
pub const BUILTIN_DEFAULT_NOTE_LAYOUT: &str =
    include_str!("../../../../defaults/layouts/note-layout.html");

/// Compiled-in primary visual menu editor layout (`menuedit.html`).
pub const BUILTIN_DEFAULT_MENUEDIT_LAYOUT: &str =
    include_str!("../../../../defaults/layouts/menuedit.html");

/// Compiled-in property inspector sub-layout for `menuedit`
/// (`menuedit-inspector.html`).
pub const BUILTIN_DEFAULT_MENUEDIT_INSPECTOR_LAYOUT: &str =
    include_str!("../../../../defaults/layouts/menuedit-inspector.html");

/// Compiled-in primary keyboard shortcuts editor layout (`shortcutedit.html`).
pub const BUILTIN_DEFAULT_SHORTCUTEDIT_LAYOUT: &str =
    include_str!("../../../../defaults/layouts/shortcutedit.html");

/// Compiled-in primary text editor layout (`bashedit.html`).
pub const BUILTIN_DEFAULT_BASHEDIT_LAYOUT: &str =
    include_str!("../../../../defaults/layouts/bashedit.html");

/// Compiled-in primary theme editor layout (`themeedit.html`).
pub const BUILTIN_DEFAULT_THEMEEDIT_LAYOUT: &str =
    include_str!("../../../../defaults/layouts/themeedit.html");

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

fn parse_padding_attr(attrs: &[(String, String)], tag: &str) -> Result<Padding, LayoutParseError> {
    if let Some(raw) = html_attr(attrs, "padding") {
        Padding::parse(raw).ok_or_else(|| {
            LayoutParseError::new(format!("invalid padding attribute on <{tag}>: '{raw}'"))
        })
    } else {
        Ok(Padding::default())
    }
}

/// Parses a non-empty HTML `border` attribute value into a [`SectionBorder`],
/// accepting tokens delimited by ASCII whitespace, commas, or semicolons.
///
/// Supports full-box styles (`theme`, `single`, `double`, `rounded`, `box`, `all`,
/// `true`, `1`), explicit edge combinations (`top`, `bottom`, `left`, `right`),
/// optional style + edge combinations (`double, top, bottom`), and `none`/`false`/`0`.
pub(crate) fn parse_section_border_str(raw: &str) -> Result<SectionBorder, String> {
    let mut saw_none = false;
    let mut saw_all = false;
    let mut style: Option<SectionBorderStyle> = None;
    let mut top = false;
    let mut bottom = false;
    let mut left = false;
    let mut right = false;
    let mut count = 0usize;

    for tok in split_attr_tokens(raw) {
        count += 1;
        let lower = tok.to_ascii_lowercase();
        match lower.as_str() {
            "none" | "false" | "0" => saw_none = true,
            "all" | "box" | "true" | "1" => saw_all = true,
            "theme" => {
                if let Some(prev) = style {
                    if prev != SectionBorderStyle::Theme {
                        return Err(format!("conflicting border styles in '{raw}'"));
                    }
                }
                style = Some(SectionBorderStyle::Theme);
            }
            "single" => {
                if let Some(prev) = style {
                    if prev != SectionBorderStyle::Single {
                        return Err(format!("conflicting border styles in '{raw}'"));
                    }
                }
                style = Some(SectionBorderStyle::Single);
            }
            "double" => {
                if let Some(prev) = style {
                    if prev != SectionBorderStyle::Double {
                        return Err(format!("conflicting border styles in '{raw}'"));
                    }
                }
                style = Some(SectionBorderStyle::Double);
            }
            "rounded" | "round" => {
                if let Some(prev) = style {
                    if prev != SectionBorderStyle::Rounded {
                        return Err(format!("conflicting border styles in '{raw}'"));
                    }
                }
                style = Some(SectionBorderStyle::Rounded);
            }
            "top" => top = true,
            "bottom" => bottom = true,
            "left" => left = true,
            "right" => right = true,
            _ => return Err(format!("unknown border token '{tok}' in '{raw}'")),
        }
    }

    if count == 0 {
        return Err(format!("empty border value '{raw}'"));
    }

    let any_edge = top || bottom || left || right;
    if saw_none {
        if saw_all || style.is_some() || any_edge {
            return Err(format!(
                "'none' cannot be combined with other border tokens in '{raw}'"
            ));
        }
        return Ok(SectionBorder::None);
    }

    let resolved_style = style.unwrap_or(SectionBorderStyle::Theme);
    if saw_all || !any_edge {
        Ok(SectionBorder::from_edges(
            resolved_style,
            true,
            true,
            true,
            true,
        ))
    } else {
        Ok(SectionBorder::from_edges(
            resolved_style,
            top,
            bottom,
            left,
            right,
        ))
    }
}

/// Parses an optional HTML `border` attribute on `<tag>` into a [`SectionBorder`],
/// returning a [`LayoutParseError`] when an explicit attribute contains invalid
/// or contradictory tokens.
fn parse_section_border_attr(
    attrs: &[(String, String)],
    tag: &str,
) -> Result<SectionBorder, LayoutParseError> {
    if let Some(raw) = html_attr(attrs, "border") {
        parse_section_border_str(raw).map_err(|reason| {
            LayoutParseError::new(format!("invalid border attribute on <{tag}>: {reason}"))
        })
    } else {
        Ok(SectionBorder::None)
    }
}

/// Parses an HTML `border` attribute value into a [`SectionBorder`] without
/// returning an error (for non-fallible plugin override callers).
pub(crate) fn parse_section_border(attr: Option<&str>) -> SectionBorder {
    attr.and_then(|raw| parse_section_border_str(raw).ok())
        .unwrap_or(SectionBorder::None)
}

/// Parses an HTML `overflow` attribute into an [`OverflowMode`], returning `None`
/// when absent or unrecognized. Accepts `"truncate"` or `"nowrap"` as [`OverflowMode::Truncate`].
fn parse_overflow_opt(attr: Option<&str>) -> Option<OverflowMode> {
    match attr.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
        Some("marquee") => Some(OverflowMode::Marquee),
        Some("wrap") => Some(OverflowMode::Wrap),
        Some("truncate") | Some("nowrap") => Some(OverflowMode::Truncate),
        _ => None,
    }
}

fn parse_overflow(attr: Option<&str>) -> OverflowMode {
    parse_overflow_opt(attr).unwrap_or(OverflowMode::Truncate)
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

/// Parses an HTML `tint` or `tint-opacity` percentage attribute (`"0%"`..`"100%"`),
/// clamping values above `100` down to `100`.
fn parse_tint_percent(attr: Option<&str>) -> Option<u8> {
    let raw = attr?.trim();
    let trimmed = raw.strip_suffix('%').unwrap_or(raw).trim();
    let val = trimmed.parse::<u32>().ok()?;
    Some(val.min(100) as u8)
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
    parse_layout_template_with_dirs(name, html, None, None)
}

/// Parses an HTML layout template and resolves any `<object type="plugin" ... />`
/// fragment references from `<user_config_dir>/plugins/` or `<defaults_dir>/plugins/`.
pub fn parse_layout_template_with_dirs(
    name: impl Into<String>,
    html: &str,
    user_config_dir: Option<&std::path::Path>,
    defaults_dir: Option<&std::path::Path>,
) -> Result<LayoutTemplate, LayoutParseError> {
    let name = name.into();
    let tokens = tokenize_html(html);

    let mut lang: Option<String> = None;
    let mut html_dir = None;
    let mut title: Option<String> = None;
    let mut in_title = false;
    let mut title_buf = String::new();
    let mut plugin_widgets: Vec<super::ast::PluginWidgetMeta> = Vec::new();

    let mut saw_body = false;
    let mut body = BodyDef {
        border: BorderSpec::Theme,
        shadow: true,
        ..BodyDef::default()
    };

    struct PendingDirectPlugin {
        sec: SectionDef,
        object_attrs: Vec<(String, String)>,
        plugin_id: String,
    }

    #[derive(Default)]
    struct ParseFrame {
        is_nested_table: bool,
        sections: Vec<SectionDef>,
        current_tbody: Option<SectionDef>,
        current_tbody_raw_attrs: Vec<(String, String)>,
        pending_direct_plugins: Vec<PendingDirectPlugin>,
        current_block_tag: Option<String>,
        block_overflow: Option<OverflowMode>,
        block_font: Option<String>,
        block_text_buf: String,
        current_row: Option<RowTemplate>,
        current_cell: Option<CellDef>,
        cell_overflow_explicit: bool,
        cell_font: Option<String>,
        cell_text_buf: String,
        font_tag_stack: Vec<bool>,
    }

    impl ParseFrame {
        fn flush_cell(&mut self) {
            if let Some(mut cell) = self.current_cell.take() {
                let cell_font = self.cell_font.take();
                let trimmed = self.cell_text_buf.trim();
                if !trimmed.is_empty()
                    && cell.slot.is_none()
                    && cell.hr.is_none()
                    && cell.children.is_empty()
                {
                    cell.static_text = Some(match cell_font {
                        Some(f) => format!("[font={f}]{trimmed}[/font]"),
                        None => trimmed.to_string(),
                    });
                    if !self.cell_overflow_explicit {
                        cell.overflow = OverflowMode::Wrap;
                    }
                }
                self.cell_overflow_explicit = false;
                self.cell_text_buf.clear();
                self.font_tag_stack.clear();
                if let Some(row) = self.current_row.as_mut() {
                    row.cells.push(cell);
                }
            }
        }

        fn flush_row(&mut self) {
            self.flush_cell();
            if let Some(row) = self.current_row.take() {
                if let Some(SectionDef {
                    kind: SectionKind::TableBody(rows),
                    ..
                }) = self.current_tbody.as_mut()
                {
                    rows.push(row);
                }
            }
        }

        fn flush_section(&mut self, plugin_widgets: &mut [super::ast::PluginWidgetMeta]) {
            self.flush_row();
            let tbody_raw_attrs = std::mem::take(&mut self.current_tbody_raw_attrs);
            let mut direct_plugins = std::mem::take(&mut self.pending_direct_plugins);
            let block_overflow = self.block_overflow.take();
            let block_font = self.block_font.take();
            if let Some(mut sec) = self.current_tbody.take() {
                let trimmed = self.block_text_buf.trim();
                if !trimmed.is_empty() {
                    if let SectionKind::TableBody(rows) = &mut sec.kind {
                        if rows.is_empty() {
                            let static_text = match block_font {
                                Some(f) => format!("[font={f}]{trimmed}[/font]"),
                                None => trimmed.to_string(),
                            };
                            rows.push(RowTemplate {
                                token: sec.token.clone(),
                                cells: vec![CellDef {
                                    colspan: 1,
                                    width: SizeSpec::Flex(1),
                                    align: sec.align.unwrap_or_default(),
                                    align_explicit: sec.align.is_some(),
                                    valign: sec.valign,
                                    overflow: block_overflow.unwrap_or(OverflowMode::Wrap),
                                    token: sec.token.clone(),
                                    static_text: Some(static_text),
                                    ..CellDef::default()
                                }],
                                ..RowTemplate::default()
                            });
                        }
                    }
                }
                self.block_text_buf.clear();
                self.font_tag_stack.clear();
                self.current_block_tag = None;
                let has_existing_rows =
                    matches!(&sec.kind, SectionKind::TableBody(rows) if !rows.is_empty());
                if !has_existing_rows && direct_plugins.len() == 1 {
                    let mut pending = direct_plugins.pop().unwrap();
                    apply_plugin_attr_overrides(&mut pending.sec, &tbody_raw_attrs);
                    apply_plugin_attr_overrides(&mut pending.sec, &pending.object_attrs);
                    if let Some(meta) = plugin_widgets
                        .iter_mut()
                        .find(|m| m.id == pending.plugin_id)
                    {
                        merge_plugin_meta_attrs(&mut meta.attrs, &tbody_raw_attrs);
                        merge_plugin_meta_attrs(&mut meta.attrs, &pending.object_attrs);
                    }
                    self.sections.push(pending.sec);
                    return;
                }
                if !direct_plugins.is_empty() {
                    if let SectionKind::TableBody(rows) = &mut sec.kind {
                        for mut pending in direct_plugins {
                            apply_plugin_attr_overrides(&mut pending.sec, &pending.object_attrs);
                            if let Some(meta) = plugin_widgets
                                .iter_mut()
                                .find(|m| m.id == pending.plugin_id)
                            {
                                merge_plugin_meta_attrs(&mut meta.attrs, &pending.object_attrs);
                            }
                            rows.push(RowTemplate {
                                cells: vec![CellDef {
                                    colspan: 1,
                                    width: SizeSpec::Flex(1),
                                    children: vec![pending.sec],
                                    ..CellDef::default()
                                }],
                                ..RowTemplate::default()
                            });
                        }
                    }
                }
                // Propagate container align/valign to direct child cells that
                // omitted them, without touching nested child sections (`cell.children`).
                if let SectionKind::TableBody(rows) = &mut sec.kind {
                    for row in rows.iter_mut() {
                        let row_eff_align = row.align.or(sec.align);
                        let row_eff_valign = row.valign.or(sec.valign);
                        for cell in row.cells.iter_mut() {
                            if !cell.align_explicit {
                                if let Some(a) = row_eff_align {
                                    cell.align = a;
                                    cell.align_explicit = true;
                                }
                            }
                            if cell.valign.is_none() {
                                cell.valign = row_eff_valign;
                            }
                        }
                    }
                }
                self.sections.push(sec);
            } else {
                self.block_text_buf.clear();
                self.current_block_tag = None;
                for mut pending in direct_plugins {
                    apply_plugin_attr_overrides(&mut pending.sec, &pending.object_attrs);
                    if let Some(meta) = plugin_widgets
                        .iter_mut()
                        .find(|m| m.id == pending.plugin_id)
                    {
                        merge_plugin_meta_attrs(&mut meta.attrs, &pending.object_attrs);
                    }
                    self.sections.push(pending.sec);
                }
            }
        }
    }

    let mut stack: Vec<ParseFrame> = vec![ParseFrame::default()];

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
                    body.valign = extract_html_valign(&attrs);
                    body.title = non_empty_attr(&attrs, "title");
                    body.tint = parse_tint_percent(
                        html_attr(&attrs, "tint").or_else(|| html_attr(&attrs, "tint-opacity")),
                    );
                    body.tint_color = non_empty_attr(&attrs, "tint-color");
                }
                "table" => {
                    if let Some(frame) = stack.last() {
                        if frame.current_cell.is_some() && !self_closing {
                            stack.push(ParseFrame {
                                is_nested_table: true,
                                ..ParseFrame::default()
                            });
                        }
                    }
                }
                "tbody" | "thead" | "tfoot" => {
                    let Some(frame) = stack.last_mut() else {
                        continue;
                    };
                    // Strict HTML: <tbody> cannot live directly inside <td> without a <table>.
                    if frame.current_cell.is_some() {
                        continue;
                    }
                    frame.flush_section(&mut plugin_widgets);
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
                        border: parse_section_border_attr(&attrs, &tag)?,
                        padding: parse_padding_attr(&attrs, &tag)?,
                        align: extract_html_align(&attrs),
                        valign: extract_html_valign(&attrs),
                        data_if: non_empty_attr(&attrs, "data-if"),
                        token: non_empty_attr(&attrs, "token"),
                        tint: parse_tint_percent(
                            html_attr(&attrs, "tint").or_else(|| html_attr(&attrs, "tint-opacity")),
                        ),
                        tint_color: non_empty_attr(&attrs, "tint-color"),
                        tint_id: None,
                        plugin_widget_id: None,
                    };
                    if self_closing {
                        frame.sections.push(sec);
                    } else {
                        frame.current_tbody = Some(sec);
                        frame.current_tbody_raw_attrs = attrs;
                    }
                }
                "widget" => {
                    let Some(frame) = stack.last_mut() else {
                        continue;
                    };
                    let widget_id = non_empty_attr(&attrs, "id").ok_or_else(|| {
                        LayoutParseError::new("<widget> requires a non-empty id attribute")
                    })?;
                    let sec = SectionDef {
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
                        border: parse_section_border_attr(&attrs, &tag)?,
                        padding: parse_padding_attr(&attrs, &tag)?,
                        align: extract_html_align(&attrs),
                        valign: extract_html_valign(&attrs),
                        data_if: non_empty_attr(&attrs, "data-if"),
                        token: non_empty_attr(&attrs, "token"),
                        tint: parse_tint_percent(
                            html_attr(&attrs, "tint").or_else(|| html_attr(&attrs, "tint-opacity")),
                        ),
                        tint_color: non_empty_attr(&attrs, "tint-color"),
                        tint_id: None,
                        plugin_widget_id: None,
                    };
                    if let Some(cell) = frame.current_cell.as_mut() {
                        cell.children.push(sec);
                    } else {
                        frame.flush_section(&mut plugin_widgets);
                        frame.sections.push(sec);
                    }
                }
                "row" => {
                    let Some(frame) = stack.last_mut() else {
                        continue;
                    };
                    if frame.current_cell.is_none() && frame.current_tbody.is_none() {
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
                            border: parse_section_border_attr(&attrs, &tag)?,
                            padding: parse_padding_attr(&attrs, &tag)?,
                            align: extract_html_align(&attrs),
                            valign: extract_html_valign(&attrs),
                            data_if: non_empty_attr(&attrs, "data-if"),
                            token: non_empty_attr(&attrs, "token"),
                            tint: parse_tint_percent(
                                html_attr(&attrs, "tint")
                                    .or_else(|| html_attr(&attrs, "tint-opacity")),
                            ),
                            tint_color: non_empty_attr(&attrs, "tint-color"),
                            tint_id: None,
                            plugin_widget_id: None,
                        };
                        frame.current_tbody = Some(sec);
                        frame.current_row = Some(RowTemplate {
                            id: non_empty_attr(&attrs, "id"),
                            data_for: non_empty_attr(&attrs, "data-for"),
                            data_when: non_empty_attr(&attrs, "data-when"),
                            data_if: non_empty_attr(&attrs, "data-if"),
                            token: non_empty_attr(&attrs, "token"),
                            active_token: non_empty_attr(&attrs, "active-token"),
                            tint: None,
                            tint_color: None,
                            tint_id: None,
                            padding: Padding::default(),
                            align: extract_html_align(&attrs),
                            valign: extract_html_valign(&attrs),
                            cells: Vec::new(),
                        });
                    }
                }
                "tr" => {
                    let Some(frame) = stack.last_mut() else {
                        continue;
                    };
                    if frame.current_cell.is_some() {
                        continue;
                    }
                    if frame.current_tbody.is_none() {
                        frame.current_tbody = Some(SectionDef {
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
                            padding: Padding::default(),
                            align: None,
                            valign: None,
                            data_if: None,
                            token: None,
                            tint: None,
                            tint_color: None,
                            tint_id: None,
                            plugin_widget_id: None,
                        });
                    }
                    let row = RowTemplate {
                        id: non_empty_attr(&attrs, "id"),
                        data_for: non_empty_attr(&attrs, "data-for"),
                        data_when: non_empty_attr(&attrs, "data-when"),
                        data_if: non_empty_attr(&attrs, "data-if"),
                        token: non_empty_attr(&attrs, "token"),
                        active_token: non_empty_attr(&attrs, "active-token"),
                        tint: parse_tint_percent(
                            html_attr(&attrs, "tint").or_else(|| html_attr(&attrs, "tint-opacity")),
                        ),
                        tint_color: non_empty_attr(&attrs, "tint-color"),
                        tint_id: None,
                        padding: parse_padding_attr(&attrs, "tr")?,
                        align: extract_html_align(&attrs),
                        valign: extract_html_valign(&attrs),
                        cells: Vec::new(),
                    };
                    if !self_closing {
                        frame.current_row = Some(row);
                    }
                }
                "td" | "th" | "col" => {
                    let Some(frame) = stack.last_mut() else {
                        continue;
                    };
                    let td_align = extract_html_align(&attrs);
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
                        align: td_align.unwrap_or_default(),
                        align_explicit: td_align.is_some(),
                        valign: extract_html_valign(&attrs),
                        overflow: parse_overflow(html_attr(&attrs, "overflow")),
                        priority_high: html_attr(&attrs, "priority")
                            .is_some_and(|p| p.trim().eq_ignore_ascii_case("high")),
                        data_if: non_empty_attr(&attrs, "data-if"),
                        token: non_empty_attr(&attrs, "token"),
                        active_token: non_empty_attr(&attrs, "active-token"),
                        border: parse_section_border_attr(&attrs, &tag)?,
                        padding: parse_padding_attr(&attrs, &tag)?,
                        title: non_empty_attr(&attrs, "title"),
                        src: non_empty_attr(&attrs, "src"),
                        object_data: None,
                        object_attrs: std::collections::BTreeMap::new(),
                        scrollbar: parse_optional_bool_attr(html_attr(&attrs, "scrollbar")),
                        hr: None,
                        static_text: None,
                        tint: parse_tint_percent(
                            html_attr(&attrs, "tint").or_else(|| html_attr(&attrs, "tint-opacity")),
                        ),
                        tint_color: non_empty_attr(&attrs, "tint-color"),
                        tint_id: None,
                        clock_id: None,
                        children: Vec::new(),
                    };
                    if self_closing {
                        if let Some(row) = frame.current_row.as_mut() {
                            row.cells.push(cell);
                        }
                    } else {
                        frame.cell_overflow_explicit =
                            parse_overflow_opt(html_attr(&attrs, "overflow")).is_some();
                        frame.cell_font = html_attr(&attrs, "font")
                            .or_else(|| html_attr(&attrs, "unicode-font"))
                            .and_then(crate::unicode_font::UnicodeFont::parse)
                            .map(|uf| uf.name().to_string());
                        frame.current_cell = Some(cell);
                        frame.cell_text_buf.clear();
                        frame.font_tag_stack.clear();
                    }
                }
                "object" => {
                    let Some(frame) = stack.last_mut() else {
                        continue;
                    };
                    let obj_type = non_empty_attr(&attrs, "type")
                        .or_else(|| non_empty_attr(&attrs, "data-slot"));
                    let obj_data = non_empty_attr(&attrs, "data");
                    if obj_type
                        .as_deref()
                        .is_some_and(|t| t.eq_ignore_ascii_case("plugin"))
                    {
                        let plugin_ref = non_empty_attr(&attrs, "name")
                            .or_else(|| non_empty_attr(&attrs, "src"))
                            .or(obj_data);
                        let _ = parse_section_border_attr(&attrs, "object")?;
                        let _ = parse_padding_attr(&attrs, "object")?;
                        if let Some(ref_name) = plugin_ref {
                            if let Some((mut sec, mut meta)) = load_and_parse_plugin_fragment(
                                &ref_name,
                                user_config_dir,
                                defaults_dir,
                            ) {
                                let plugin_id = meta.id.clone();
                                if let Some(cell) = frame.current_cell.as_mut() {
                                    apply_plugin_attr_overrides(&mut sec, &attrs);
                                    merge_plugin_meta_attrs(&mut meta.attrs, &attrs);
                                    if !plugin_widgets.iter().any(|p| p.id == meta.id) {
                                        plugin_widgets.push(meta);
                                    } else if let Some(existing) =
                                        plugin_widgets.iter_mut().find(|p| p.id == plugin_id)
                                    {
                                        merge_plugin_meta_attrs(&mut existing.attrs, &attrs);
                                    }
                                    cell.children.push(sec);
                                } else if frame.current_tbody.is_some() {
                                    if !plugin_widgets.iter().any(|p| p.id == meta.id) {
                                        plugin_widgets.push(meta);
                                    }
                                    frame.pending_direct_plugins.push(PendingDirectPlugin {
                                        sec,
                                        object_attrs: attrs,
                                        plugin_id,
                                    });
                                } else if saw_body {
                                    frame.flush_section(&mut plugin_widgets);
                                    apply_plugin_attr_overrides(&mut sec, &attrs);
                                    merge_plugin_meta_attrs(&mut meta.attrs, &attrs);
                                    if !plugin_widgets.iter().any(|p| p.id == meta.id) {
                                        plugin_widgets.push(meta);
                                    } else if let Some(existing) =
                                        plugin_widgets.iter_mut().find(|p| p.id == plugin_id)
                                    {
                                        merge_plugin_meta_attrs(&mut existing.attrs, &attrs);
                                    }
                                    frame.sections.push(sec);
                                }
                            }
                        }
                        continue;
                    }
                    let obj_width =
                        parse_size_spec(html_attr(&attrs, "width"), html_attr(&attrs, "flex"));
                    let obj_height =
                        parse_size_spec(html_attr(&attrs, "height"), html_attr(&attrs, "flex"));
                    let obj_max_w = parse_optional_size(html_attr(&attrs, "max-width"));
                    let obj_align = extract_html_align(&attrs);
                    let obj_valign = extract_html_valign(&attrs);
                    let obj_overflow = parse_overflow(html_attr(&attrs, "overflow"));
                    let obj_data_if = non_empty_attr(&attrs, "data-if");
                    let obj_token = non_empty_attr(&attrs, "token")
                        .or_else(|| non_empty_attr(&attrs, "color-token"));
                    let obj_active_token = non_empty_attr(&attrs, "active-token");
                    let obj_border = parse_section_border_attr(&attrs, "object")?;
                    let obj_padding = parse_padding_attr(&attrs, "object")?;
                    let obj_title = non_empty_attr(&attrs, "title");
                    let obj_id = non_empty_attr(&attrs, "id");
                    let obj_scrollbar = parse_optional_bool_attr(html_attr(&attrs, "scrollbar"));
                    let obj_tint = parse_tint_percent(
                        html_attr(&attrs, "tint").or_else(|| html_attr(&attrs, "tint-opacity")),
                    );
                    let obj_tint_color = non_empty_attr(&attrs, "tint-color");
                    let mut obj_attrs = std::collections::BTreeMap::new();
                    for key in [
                        "font",
                        "style",
                        "text",
                        "format",
                        "seconds",
                        "blink",
                        "date",
                        "date-font",
                        "timezone",
                        "label",
                        "show-timezone",
                        "label-pos",
                    ] {
                        if let Some(val) = html_attr(&attrs, key) {
                            obj_attrs.insert(key.to_string(), val.to_string());
                        }
                    }
                    if obj_type
                        .as_deref()
                        .is_some_and(|t| t.eq_ignore_ascii_case("clock"))
                    {
                        if let Some(raw_pos) = obj_attrs.get("label-pos") {
                            if ClockLabelPos::parse(raw_pos).is_none() {
                                return Err(LayoutParseError::new(format!(
                                    "invalid label-pos attribute on <object type=\"clock\">: '{raw_pos}' (expected inline, top, bottom, left, right, start, or end)"
                                )));
                            }
                        }
                        if let Some(raw_df) = obj_attrs.get("date-font") {
                            if crate::big_font::parse_clock_date_font(raw_df).is_none() {
                                return Err(LayoutParseError::new(format!(
                                    "invalid date-font attribute on <object type=\"clock\">: '{raw_df}' (expected plain or a valid Unicode font name)"
                                )));
                            }
                        }
                        if let Some(raw_show_tz) = obj_attrs.get("show-timezone") {
                            if ClockShowTimezone::parse(raw_show_tz).is_none() {
                                return Err(LayoutParseError::new(format!(
                                    "invalid show-timezone attribute on <object type=\"clock\">: '{raw_show_tz}' (expected auto, true, or false)"
                                )));
                            }
                        }
                    }

                    if let Some(cell) = frame.current_cell.as_mut() {
                        let no_tint_or_id_conflict = (obj_id.is_none() || cell.id.is_none())
                            && (obj_tint.is_none() || cell.tint.is_none())
                            && (obj_tint_color.is_none() || cell.tint_color.is_none())
                            && (obj_padding == Padding::default()
                                || cell.padding == Padding::default());
                        if cell.slot.is_none()
                            && cell.children.is_empty()
                            && frame.cell_text_buf.trim().is_empty()
                            && no_tint_or_id_conflict
                        {
                            cell.slot = obj_type;
                            cell.object_data = obj_data;
                            cell.object_attrs = obj_attrs;
                            if cell.id.is_none() {
                                cell.id = obj_id;
                            }
                            if cell.width == SizeSpec::Auto {
                                cell.width = if obj_width == SizeSpec::Auto {
                                    SizeSpec::Flex(1)
                                } else {
                                    obj_width
                                };
                            }
                            if cell.max_width.is_none() {
                                cell.max_width = obj_max_w;
                            }
                            if let Some(a) = obj_align {
                                cell.align = a;
                                cell.align_explicit = true;
                            }
                            if let Some(v) = obj_valign {
                                cell.valign = Some(v);
                            }
                            if cell.overflow == OverflowMode::Truncate
                                && obj_overflow != OverflowMode::Truncate
                            {
                                cell.overflow = obj_overflow;
                            }
                            if cell.data_if.is_none() {
                                cell.data_if = obj_data_if;
                            }
                            if cell.token.is_none() {
                                cell.token = obj_token;
                            }
                            if cell.active_token.is_none() {
                                cell.active_token = obj_active_token;
                            }
                            if cell.border == SectionBorder::None
                                && obj_border != SectionBorder::None
                            {
                                cell.border = obj_border;
                            }
                            if cell.padding == Padding::default()
                                && obj_padding != Padding::default()
                            {
                                cell.padding = obj_padding;
                            }
                            if cell.title.is_none() {
                                cell.title = obj_title;
                            }
                            if let Some(sb) = obj_scrollbar {
                                cell.scrollbar = Some(sb);
                            }
                            if cell.tint.is_none() {
                                cell.tint = obj_tint;
                            }
                            if cell.tint_color.is_none() {
                                cell.tint_color = obj_tint_color;
                            }
                        } else {
                            let child_cell = CellDef {
                                id: obj_id.clone(),
                                slot: obj_type,
                                object_data: obj_data,
                                object_attrs: obj_attrs,
                                scrollbar: obj_scrollbar.or(cell.scrollbar),
                                colspan: 1,
                                width: if obj_width == SizeSpec::Auto {
                                    SizeSpec::Flex(1)
                                } else {
                                    obj_width
                                },
                                max_width: obj_max_w,
                                align: obj_align.unwrap_or_default(),
                                align_explicit: obj_align.is_some(),
                                valign: obj_valign,
                                overflow: obj_overflow,
                                data_if: obj_data_if.clone(),
                                token: obj_token.clone(),
                                active_token: obj_active_token,
                                border: obj_border,
                                padding: obj_padding,
                                title: obj_title,
                                tint: obj_tint,
                                tint_color: obj_tint_color.clone(),
                                ..CellDef::default()
                            };
                            cell.children.push(SectionDef {
                                id: obj_id,
                                kind: SectionKind::TableBody(vec![RowTemplate {
                                    token: obj_token.clone(),
                                    cells: vec![child_cell],
                                    ..RowTemplate::default()
                                }]),
                                height: obj_height,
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
                                border: SectionBorder::None,
                                padding: Padding::default(),
                                align: obj_align,
                                valign: obj_valign,
                                data_if: obj_data_if,
                                token: obj_token,
                                tint: None,
                                tint_color: None,
                                tint_id: None,
                                plugin_widget_id: None,
                            });
                        }
                    } else if saw_body {
                        frame.flush_section(&mut plugin_widgets);
                        let standalone_cell = CellDef {
                            id: obj_id.clone(),
                            slot: obj_type,
                            object_data: obj_data,
                            object_attrs: obj_attrs,
                            colspan: 1,
                            width: if obj_width == SizeSpec::Auto {
                                SizeSpec::Flex(1)
                            } else {
                                obj_width
                            },
                            max_width: obj_max_w,
                            align: obj_align.unwrap_or_default(),
                            align_explicit: obj_align.is_some(),
                            valign: obj_valign,
                            overflow: obj_overflow,
                            data_if: obj_data_if.clone(),
                            token: obj_token.clone(),
                            active_token: obj_active_token,
                            border: obj_border,
                            padding: obj_padding,
                            title: obj_title,
                            tint: None,
                            tint_color: None,
                            ..CellDef::default()
                        };
                        frame.sections.push(SectionDef {
                            id: obj_id,
                            kind: SectionKind::TableBody(vec![RowTemplate {
                                token: obj_token.clone(),
                                cells: vec![standalone_cell],
                                ..RowTemplate::default()
                            }]),
                            height: obj_height,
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
                            border: SectionBorder::None,
                            padding: Padding::default(),
                            align: obj_align,
                            valign: obj_valign,
                            data_if: obj_data_if,
                            token: obj_token,
                            tint: obj_tint,
                            tint_color: obj_tint_color,
                            tint_id: None,
                            plugin_widget_id: None,
                        });
                    }
                }
                "hr" => {
                    let Some(frame) = stack.last_mut() else {
                        continue;
                    };
                    let hr = HrDef {
                        char_expr: non_empty_attr(&attrs, "char"),
                        length_expr: non_empty_attr(&attrs, "length"),
                    };
                    if let Some(cell) = frame.current_cell.as_mut() {
                        if cell.children.is_empty() && frame.cell_text_buf.trim().is_empty() {
                            cell.hr = Some(hr);
                            if let Some(v) = extract_html_valign(&attrs) {
                                cell.valign = Some(v);
                            }
                        } else {
                            let tok = non_empty_attr(&attrs, "token");
                            cell.children.push(SectionDef {
                                id: non_empty_attr(&attrs, "id"),
                                kind: SectionKind::TableBody(vec![RowTemplate {
                                    token: tok.clone(),
                                    cells: vec![CellDef {
                                        colspan: 1,
                                        width: SizeSpec::Flex(1),
                                        token: tok.clone(),
                                        hr: Some(hr),
                                        ..CellDef::default()
                                    }],
                                    ..RowTemplate::default()
                                }]),
                                height: SizeSpec::Fixed(1),
                                min_height: None,
                                max_height: None,
                                expanded_max_height: None,
                                scroll: ScrollMode::None,
                                wrap: None,
                                item_width: None,
                                visible_siblings: None,
                                border: SectionBorder::None,
                                padding: Padding::default(),
                                align: None,
                                valign: extract_html_valign(&attrs),
                                data_if: non_empty_attr(&attrs, "data-if"),
                                token: tok,
                                tint: None,
                                tint_color: None,
                                tint_id: None,
                                plugin_widget_id: None,
                            });
                        }
                    } else if saw_body {
                        frame.flush_section(&mut plugin_widgets);
                        let tok = non_empty_attr(&attrs, "token");
                        frame.sections.push(SectionDef {
                            id: non_empty_attr(&attrs, "id"),
                            kind: SectionKind::TableBody(vec![RowTemplate {
                                token: tok.clone(),
                                cells: vec![CellDef {
                                    colspan: 1,
                                    width: SizeSpec::Flex(1),
                                    token: tok.clone(),
                                    valign: extract_html_valign(&attrs),
                                    hr: Some(hr),
                                    ..CellDef::default()
                                }],
                                ..RowTemplate::default()
                            }]),
                            height: SizeSpec::Fixed(1),
                            min_height: None,
                            max_height: None,
                            expanded_max_height: None,
                            scroll: ScrollMode::None,
                            wrap: None,
                            item_width: None,
                            visible_siblings: None,
                            border: SectionBorder::None,
                            padding: Padding::default(),
                            align: None,
                            valign: extract_html_valign(&attrs),
                            data_if: non_empty_attr(&attrs, "data-if"),
                            token: tok,
                            tint: None,
                            tint_color: None,
                            tint_id: None,
                            plugin_widget_id: None,
                        });
                    }
                }
                "br" => {
                    let Some(frame) = stack.last_mut() else {
                        continue;
                    };
                    if saw_body {
                        let br_sec = SectionDef {
                            id: None,
                            kind: SectionKind::TableBody(Vec::new()),
                            height: SizeSpec::Fixed(1),
                            min_height: None,
                            max_height: None,
                            expanded_max_height: None,
                            scroll: ScrollMode::None,
                            wrap: None,
                            item_width: None,
                            visible_siblings: None,
                            border: SectionBorder::None,
                            padding: Padding::default(),
                            align: None,
                            valign: None,
                            data_if: non_empty_attr(&attrs, "data-if"),
                            token: None,
                            tint: None,
                            tint_color: None,
                            tint_id: None,
                            plugin_widget_id: None,
                        };
                        if let Some(cell) = frame.current_cell.as_mut() {
                            cell.children.push(br_sec);
                        } else {
                            frame.flush_section(&mut plugin_widgets);
                            frame.sections.push(br_sec);
                        }
                    }
                }
                "font" => {
                    if !self_closing {
                        if let Some(frame) = stack.last_mut() {
                            let valid_font = html_attr(&attrs, "face")
                                .or_else(|| html_attr(&attrs, "name"))
                                .or_else(|| html_attr(&attrs, "font"))
                                .and_then(crate::unicode_font::UnicodeFont::parse);
                            if let Some(uf) = valid_font {
                                let marker = format!("[font={}]", uf.name());
                                if frame.current_cell.is_some() {
                                    frame.cell_text_buf.push_str(&marker);
                                    frame.font_tag_stack.push(true);
                                } else if frame.current_block_tag.is_some() {
                                    frame.block_text_buf.push_str(&marker);
                                    frame.font_tag_stack.push(true);
                                }
                            } else if frame.current_cell.is_some()
                                || frame.current_block_tag.is_some()
                            {
                                frame.font_tag_stack.push(false);
                            }
                        }
                    }
                }
                "b" | "strong" | "i" | "em" | "u" | "s" | "del" | "strike" => {
                    if !self_closing {
                        if let Some(marker) = inline_html_to_bbcode(tag.as_str(), false) {
                            if let Some(frame) = stack.last_mut() {
                                if frame.current_cell.is_some() {
                                    frame.cell_text_buf.push_str(marker);
                                } else if frame.current_block_tag.is_some() {
                                    frame.block_text_buf.push_str(marker);
                                }
                            }
                        }
                    }
                }
                "head" | "meta" | "link" | "style" | "script" | "colgroup" | "ul" | "ol"
                | "span" | "small" | "code" | "a" => {}
                other_tag => {
                    if !saw_body {
                        continue;
                    }
                    let default_tok =
                        if matches!(other_tag, "h1" | "h2" | "h3" | "h4" | "h5" | "h6") {
                            Some("title".to_string())
                        } else {
                            None
                        };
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
                        border: parse_section_border_attr(&attrs, &tag)?,
                        padding: parse_padding_attr(&attrs, &tag)?,
                        align: extract_html_align(&attrs).or_else(|| {
                            if other_tag == "center" {
                                Some(bashmenu_core::Align::Center)
                            } else {
                                None
                            }
                        }),
                        valign: extract_html_valign(&attrs),
                        data_if: non_empty_attr(&attrs, "data-if"),
                        token: non_empty_attr(&attrs, "token").or(default_tok),
                        tint: parse_tint_percent(
                            html_attr(&attrs, "tint").or_else(|| html_attr(&attrs, "tint-opacity")),
                        ),
                        tint_color: non_empty_attr(&attrs, "tint-color"),
                        tint_id: None,
                        plugin_widget_id: None,
                    };
                    let in_cell = stack.last().is_some_and(|f| f.current_cell.is_some());
                    if in_cell {
                        if self_closing {
                            if let Some(cell) =
                                stack.last_mut().and_then(|f| f.current_cell.as_mut())
                            {
                                cell.children.push(sec);
                            }
                        } else {
                            stack.push(ParseFrame {
                                is_nested_table: false,
                                current_tbody: Some(sec),
                                current_block_tag: Some(other_tag.to_string()),
                                block_overflow: parse_overflow_opt(html_attr(&attrs, "overflow")),
                                block_font: html_attr(&attrs, "font")
                                    .or_else(|| html_attr(&attrs, "unicode-font"))
                                    .and_then(crate::unicode_font::UnicodeFont::parse)
                                    .map(|uf| uf.name().to_string()),
                                ..ParseFrame::default()
                            });
                        }
                    } else if let Some(frame) = stack.last_mut() {
                        frame.flush_section(&mut plugin_widgets);
                        if self_closing {
                            frame.sections.push(sec);
                        } else {
                            frame.current_tbody = Some(sec);
                            frame.current_block_tag = Some(other_tag.to_string());
                            frame.block_overflow =
                                parse_overflow_opt(html_attr(&attrs, "overflow"));
                            frame.block_font = html_attr(&attrs, "font")
                                .or_else(|| html_attr(&attrs, "unicode-font"))
                                .and_then(crate::unicode_font::UnicodeFont::parse)
                                .map(|uf| uf.name().to_string());
                            frame.block_text_buf.clear();
                            frame.font_tag_stack.clear();
                        }
                    }
                }
            },
            HtmlToken::EndTag { name: tag } => match tag.as_str() {
                "title" => {
                    in_title = false;
                    let trimmed = title_buf.trim();
                    if !trimmed.is_empty() {
                        title = Some(trimmed.to_string());
                    }
                }
                "table" => {
                    if stack.len() > 1 && stack.last().is_some_and(|f| f.is_nested_table) {
                        if let Some(mut child) = stack.pop() {
                            child.flush_section(&mut plugin_widgets);
                            if let Some(parent_cell) =
                                stack.last_mut().and_then(|f| f.current_cell.as_mut())
                            {
                                parent_cell.children.extend(child.sections);
                            }
                        }
                    }
                }
                "td" | "th" | "col" => {
                    while stack.len() > 1 && stack.last().is_some_and(|f| !f.is_nested_table) {
                        if let Some(mut child) = stack.pop() {
                            child.flush_section(&mut plugin_widgets);
                            if let Some(parent_cell) =
                                stack.last_mut().and_then(|f| f.current_cell.as_mut())
                            {
                                parent_cell.children.extend(child.sections);
                            }
                        }
                    }
                    if let Some(frame) = stack.last_mut() {
                        frame.flush_cell();
                    }
                }
                "tr" => {
                    if let Some(frame) = stack.last_mut() {
                        frame.flush_row();
                    }
                }
                "row" => {
                    if let Some(frame) = stack.last_mut() {
                        frame.flush_section(&mut plugin_widgets);
                    }
                }
                "tbody" | "thead" | "tfoot" => {
                    if let Some(frame) = stack.last_mut() {
                        if frame.current_cell.is_none() {
                            frame.flush_section(&mut plugin_widgets);
                        }
                    }
                }
                "font" => {
                    if let Some(frame) = stack.last_mut() {
                        if frame.font_tag_stack.pop() == Some(true) {
                            if frame.current_cell.is_some() {
                                frame.cell_text_buf.push_str("[/font]");
                            } else if frame.current_block_tag.is_some() {
                                frame.block_text_buf.push_str("[/font]");
                            }
                        }
                    }
                }
                "b" | "strong" | "i" | "em" | "u" | "s" | "del" | "strike" => {
                    if let Some(marker) = inline_html_to_bbcode(tag.as_str(), true) {
                        if let Some(frame) = stack.last_mut() {
                            if frame.current_cell.is_some() {
                                frame.cell_text_buf.push_str(marker);
                            } else if frame.current_block_tag.is_some() {
                                frame.block_text_buf.push_str(marker);
                            }
                        }
                    }
                }
                other_end => {
                    if stack
                        .last()
                        .and_then(|f| f.current_block_tag.as_deref())
                        .is_some_and(|open| open == other_end)
                    {
                        if stack.len() > 1 && stack.last().is_some_and(|f| !f.is_nested_table) {
                            if let Some(mut child) = stack.pop() {
                                child.flush_section(&mut plugin_widgets);
                                if let Some(parent_cell) =
                                    stack.last_mut().and_then(|f| f.current_cell.as_mut())
                                {
                                    parent_cell.children.extend(child.sections);
                                }
                            }
                        } else if let Some(frame) = stack.last_mut() {
                            frame.flush_section(&mut plugin_widgets);
                        }
                    }
                }
            },
            HtmlToken::Text(text) => {
                if in_title {
                    title_buf.push_str(&text);
                } else if let Some(frame) = stack.last_mut() {
                    if frame.current_cell.is_some() {
                        frame.cell_text_buf.push_str(&text);
                    } else if frame.current_block_tag.is_some() {
                        frame.block_text_buf.push_str(&text);
                    }
                }
            }
            HtmlToken::Comment(_) => {}
        }
    }

    while stack.len() > 1 {
        if let Some(mut child) = stack.pop() {
            child.flush_section(&mut plugin_widgets);
            if let Some(parent_cell) = stack.last_mut().and_then(|f| f.current_cell.as_mut()) {
                parent_cell.children.extend(child.sections);
            } else if let Some(parent) = stack.last_mut() {
                parent.sections.extend(child.sections);
            }
        }
    }
    if let Some(mut root) = stack.pop() {
        root.flush_section(&mut plugin_widgets);
        body.sections = root.sections;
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

    assign_fallback_tint_ids(&mut body);
    assign_clock_ids(&mut body);

    Ok(LayoutTemplate {
        name,
        lang,
        dir: html_dir,
        title,
        body,
        plugin_widgets,
    })
}

/// Extracts `{plugin:...}` script commands from a text string.
fn extract_plugin_scripts(text: &str, out: &mut Vec<String>) {
    let mut rest = text;
    while let Some(start) = rest.find("{plugin:") {
        let after = &rest[start + "{plugin:".len()..];
        let mut depth = 1usize;
        let mut end_idx = None;
        for (idx, ch) in after.char_indices() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        end_idx = Some(idx);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(end) = end_idx else {
            break;
        };
        let script = after[..end].trim();
        if !script.is_empty() && !out.iter().any(|s| s == script) {
            out.push(script.to_string());
        }
        rest = &after[end + 1..];
    }
}

/// Resolves `<object type="plugin" name="..." />` from `<user_config_dir>/plugins/<name>/`
/// or `<defaults_dir>/plugins/<name>/` (`<name>.html`, falling back to `index.html`),
/// scopes `{plugin_dir}` to `{plugin_dir:<name>}`, stores the canonical plugin directory in
/// [`super::ast::PluginWidgetMeta::plugin_dir`], and parses its `<div>` wrapper and inner elements.
fn load_and_parse_plugin_fragment(
    raw_name: &str,
    user_config_dir: Option<&std::path::Path>,
    defaults_dir: Option<&std::path::Path>,
) -> Option<(SectionDef, super::ast::PluginWidgetMeta)> {
    let trimmed = raw_name.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.contains('{')
        || trimmed.contains('}')
    {
        return None;
    }
    let mut comps = std::path::Path::new(trimmed).components();
    match (comps.next(), comps.next()) {
        (Some(std::path::Component::Normal(_)), None) => {}
        _ => return None,
    }

    let primary_file = format!("{trimmed}.html");
    let mut path_found: Option<(std::path::PathBuf, std::path::PathBuf)> = None;
    for dir in [user_config_dir, defaults_dir].into_iter().flatten() {
        let plugins_dir = dir.join("plugins");
        let plugin_folder = plugins_dir.join(trimmed);
        if !plugin_folder.is_dir() {
            continue;
        }
        let Ok(canon_plugins_dir) = plugins_dir.canonicalize() else {
            continue;
        };
        for file_name in [primary_file.as_str(), "index.html"] {
            let candidate = plugin_folder.join(file_name);
            if candidate.is_file() {
                if let (Ok(canon_folder), Ok(canon_cand)) =
                    (plugin_folder.canonicalize(), candidate.canonicalize())
                {
                    if canon_folder.starts_with(&canon_plugins_dir)
                        && canon_cand.starts_with(&canon_folder)
                    {
                        path_found = Some((canon_folder, canon_cand));
                        break;
                    }
                }
            }
        }
        if path_found.is_some() {
            break;
        }
    }
    let (plugin_dir, path) = path_found?;
    let html = std::fs::read_to_string(&path).ok()?;
    let scoped_token = format!("{{plugin_dir:{trimmed}}}");
    let scoped_html = html.replace("{plugin_dir}", &scoped_token);
    let (sec, mut meta) = parse_plugin_fragment(trimmed, &scoped_html);
    meta.plugin_dir = Some(plugin_dir);
    Some((sec, meta))
}

/// Parses an HTML plugin fragment (typically `<div id="..." ...>...</div>`) into a
/// [`SectionDef`] and [`super::ast::PluginWidgetMeta`].
pub fn parse_plugin_fragment(
    plugin_name: &str,
    fragment_html: &str,
) -> (SectionDef, super::ast::PluginWidgetMeta) {
    let tokens = tokenize_html(fragment_html);
    let trimmed_name = plugin_name.trim();
    let stem = trimmed_name
        .strip_suffix(".html")
        .or_else(|| trimmed_name.strip_suffix(".HTML"))
        .unwrap_or(trimmed_name)
        .trim()
        .to_ascii_lowercase();
    let stem = if stem.is_empty() {
        "plugin".to_string()
    } else {
        stem
    };

    let mut plugin_id = stem.clone();
    let mut div_attrs: Vec<(String, String)> = Vec::new();
    let mut raw_attr_pairs: Vec<(String, String)> = Vec::new();
    let mut saw_div = false;
    let mut div_overflow: Option<OverflowMode> = None;
    let mut div_font: Option<String> = None;

    let mut rows: Vec<RowTemplate> = Vec::new();
    let mut scripts: Vec<String> = Vec::new();
    let mut in_p = false;
    let mut p_buf = String::new();
    let mut p_token: Option<String> = None;
    let mut p_align: Option<bashmenu_core::Align> = None;
    let mut p_valign: Option<bashmenu_core::VAlign> = None;
    let mut p_overflow: Option<OverflowMode> = None;
    let mut p_font: Option<String> = None;
    let mut font_tag_stack: Vec<bool> = Vec::new();
    let mut loose_buf = String::new();

    let flush_loose = |buf: &mut String,
                       rows: &mut Vec<RowTemplate>,
                       scripts: &mut Vec<String>,
                       default_ov: OverflowMode,
                       default_font: Option<&str>| {
        let trimmed = buf.trim();
        if !trimmed.is_empty() {
            extract_plugin_scripts(trimmed, scripts);
            let static_text = match default_font {
                Some(f) => format!("[font={f}]{trimmed}[/font]"),
                None => trimmed.to_string(),
            };
            rows.push(RowTemplate {
                cells: vec![CellDef {
                    static_text: Some(static_text),
                    width: SizeSpec::Flex(1),
                    overflow: default_ov,
                    ..CellDef::default()
                }],
                ..RowTemplate::default()
            });
        }
        buf.clear();
    };

    for tok in tokens {
        match tok {
            HtmlToken::StartTag {
                name,
                attrs,
                self_closing,
            } => match name.as_str() {
                "div" if !saw_div => {
                    saw_div = true;
                    div_overflow = parse_overflow_opt(html_attr(&attrs, "overflow"));
                    div_font = html_attr(&attrs, "font")
                        .or_else(|| html_attr(&attrs, "unicode-font"))
                        .and_then(crate::unicode_font::UnicodeFont::parse)
                        .map(|uf| uf.name().to_string());
                    if let Some(id_val) = non_empty_attr(&attrs, "id") {
                        plugin_id = id_val.to_ascii_lowercase();
                    }
                    for (k, v) in &attrs {
                        if !k.eq_ignore_ascii_case("id") {
                            div_attrs.push((k.clone(), v.clone()));
                        }
                    }
                    raw_attr_pairs = attrs;
                }
                "br" => {
                    if in_p {
                        p_buf.push('\n');
                    } else {
                        flush_loose(
                            &mut loose_buf,
                            &mut rows,
                            &mut scripts,
                            div_overflow.unwrap_or(OverflowMode::Wrap),
                            div_font.as_deref(),
                        );
                        rows.push(RowTemplate {
                            cells: vec![CellDef {
                                static_text: Some(String::new()),
                                width: SizeSpec::Flex(1),
                                ..CellDef::default()
                            }],
                            ..RowTemplate::default()
                        });
                    }
                }
                "hr" => {
                    flush_loose(
                        &mut loose_buf,
                        &mut rows,
                        &mut scripts,
                        div_overflow.unwrap_or(OverflowMode::Wrap),
                        div_font.as_deref(),
                    );
                    rows.push(RowTemplate {
                        cells: vec![CellDef {
                            hr: Some(HrDef {
                                char_expr: non_empty_attr(&attrs, "char"),
                                length_expr: non_empty_attr(&attrs, "length"),
                            }),
                            width: SizeSpec::Flex(1),
                            ..CellDef::default()
                        }],
                        ..RowTemplate::default()
                    });
                }
                "font" => {
                    if !self_closing {
                        let valid_font = html_attr(&attrs, "face")
                            .or_else(|| html_attr(&attrs, "name"))
                            .or_else(|| html_attr(&attrs, "font"))
                            .and_then(crate::unicode_font::UnicodeFont::parse);
                        if let Some(uf) = valid_font {
                            let marker = format!("[font={}]", uf.name());
                            if in_p {
                                p_buf.push_str(&marker);
                            } else {
                                loose_buf.push_str(&marker);
                            }
                            font_tag_stack.push(true);
                        } else {
                            font_tag_stack.push(false);
                        }
                    }
                }
                "p" => {
                    flush_loose(
                        &mut loose_buf,
                        &mut rows,
                        &mut scripts,
                        div_overflow.unwrap_or(OverflowMode::Wrap),
                        div_font.as_deref(),
                    );
                    if !self_closing {
                        in_p = true;
                        p_buf.clear();
                        font_tag_stack.clear();
                        p_token = non_empty_attr(&attrs, "token")
                            .or_else(|| non_empty_attr(&attrs, "color-token"));
                        p_align = extract_html_align(&attrs);
                        p_valign = extract_html_valign(&attrs);
                        p_overflow = parse_overflow_opt(html_attr(&attrs, "overflow"));
                        p_font = html_attr(&attrs, "font")
                            .or_else(|| html_attr(&attrs, "unicode-font"))
                            .and_then(crate::unicode_font::UnicodeFont::parse)
                            .map(|uf| uf.name().to_string());
                    }
                }
                _ => {}
            },
            HtmlToken::EndTag { name } => match name.as_str() {
                "font" => {
                    if font_tag_stack.pop() == Some(true) {
                        if in_p {
                            p_buf.push_str("[/font]");
                        } else {
                            loose_buf.push_str("[/font]");
                        }
                    }
                }
                "p" if in_p => {
                    in_p = false;
                    let trimmed = p_buf.trim();
                    let active_font = p_font.take().or_else(|| div_font.clone());
                    if !trimmed.is_empty() {
                        extract_plugin_scripts(trimmed, &mut scripts);
                        let static_text = match active_font {
                            Some(f) => format!("[font={f}]{trimmed}[/font]"),
                            None => trimmed.to_string(),
                        };
                        let cell_align = p_align.take();
                        rows.push(RowTemplate {
                            cells: vec![CellDef {
                                static_text: Some(static_text),
                                width: SizeSpec::Flex(1),
                                token: p_token.take(),
                                align: cell_align.unwrap_or_default(),
                                align_explicit: cell_align.is_some(),
                                valign: p_valign.take(),
                                overflow: p_overflow
                                    .take()
                                    .or(div_overflow)
                                    .unwrap_or(OverflowMode::Wrap),
                                ..CellDef::default()
                            }],
                            ..RowTemplate::default()
                        });
                    } else {
                        p_token = None;
                        p_align = None;
                        p_valign = None;
                        p_overflow = None;
                    }
                    p_buf.clear();
                    font_tag_stack.clear();
                }
                "div" => {
                    if in_p {
                        in_p = false;
                        let trimmed = p_buf.trim();
                        let active_font = p_font.take().or_else(|| div_font.clone());
                        if !trimmed.is_empty() {
                            extract_plugin_scripts(trimmed, &mut scripts);
                            let static_text = match active_font {
                                Some(f) => format!("[font={f}]{trimmed}[/font]"),
                                None => trimmed.to_string(),
                            };
                            let cell_align = p_align.take();
                            rows.push(RowTemplate {
                                cells: vec![CellDef {
                                    static_text: Some(static_text),
                                    width: SizeSpec::Flex(1),
                                    token: p_token.take(),
                                    align: cell_align.unwrap_or_default(),
                                    align_explicit: cell_align.is_some(),
                                    valign: p_valign.take(),
                                    overflow: p_overflow
                                        .take()
                                        .or(div_overflow)
                                        .unwrap_or(OverflowMode::Wrap),
                                    ..CellDef::default()
                                }],
                                ..RowTemplate::default()
                            });
                        } else {
                            p_token = None;
                            p_align = None;
                            p_valign = None;
                            p_overflow = None;
                        }
                        p_buf.clear();
                    }
                    flush_loose(
                        &mut loose_buf,
                        &mut rows,
                        &mut scripts,
                        div_overflow.unwrap_or(OverflowMode::Wrap),
                        div_font.as_deref(),
                    );
                }
                _ => {}
            },
            HtmlToken::Text(text) => {
                if in_p {
                    p_buf.push_str(&text);
                } else {
                    loose_buf.push_str(&text);
                }
            }
            HtmlToken::Comment(_) => {}
        }
    }
    flush_loose(
        &mut loose_buf,
        &mut rows,
        &mut scripts,
        div_overflow.unwrap_or(OverflowMode::Wrap),
        div_font.as_deref(),
    );

    let height = parse_size_spec(
        html_attr(&raw_attr_pairs, "height"),
        html_attr(&raw_attr_pairs, "flex"),
    );
    let min_height =
        html_attr(&raw_attr_pairs, "min-height").and_then(|v| v.trim().parse::<u16>().ok());
    let max_height = parse_optional_size(html_attr(&raw_attr_pairs, "max-height"));
    let border = parse_section_border(html_attr(&raw_attr_pairs, "border"));
    let align = extract_html_align(&raw_attr_pairs);
    let valign = extract_html_valign(&raw_attr_pairs);
    let data_if = non_empty_attr(&raw_attr_pairs, "data-if");
    let token = non_empty_attr(&raw_attr_pairs, "token")
        .or_else(|| non_empty_attr(&raw_attr_pairs, "color-token"));
    let tint = parse_tint_percent(
        html_attr(&raw_attr_pairs, "tint").or_else(|| html_attr(&raw_attr_pairs, "tint-opacity")),
    );
    let tint_color = non_empty_attr(&raw_attr_pairs, "tint-color");

    let sec = SectionDef {
        id: Some(plugin_id.clone()),
        kind: SectionKind::TableBody(rows),
        height,
        min_height,
        max_height,
        expanded_max_height: None,
        scroll: ScrollMode::None,
        wrap: None,
        item_width: None,
        visible_siblings: None,
        border,
        padding: parse_padding_attr(&raw_attr_pairs, "plugin").unwrap_or_default(),
        align,
        valign,
        data_if,
        token,
        tint,
        tint_color,
        tint_id: Some(plugin_id.clone()),
        plugin_widget_id: Some(plugin_id.clone()),
    };

    let meta = super::ast::PluginWidgetMeta {
        id: plugin_id,
        name: plugin_name.to_string(),
        attrs: div_attrs,
        scripts,
        plugin_dir: None,
    };

    (sec, meta)
}

/// Applies explicit layout/style attribute overrides (from an enclosing `<tbody>`
/// or `<object type="plugin" ... />`) onto a parsed plugin [`SectionDef`].
fn apply_plugin_attr_overrides(sec: &mut SectionDef, attrs: &[(String, String)]) {
    if let Some(raw) = html_attr(attrs, "border") {
        sec.border = parse_section_border(Some(raw));
    }
    if let Some(raw) = html_attr(attrs, "padding") {
        if let Some(p) = Padding::parse(raw) {
            sec.padding = p;
        }
    }
    if html_attr(attrs, "height").is_some() || html_attr(attrs, "flex").is_some() {
        sec.height = parse_size_spec(html_attr(attrs, "height"), html_attr(attrs, "flex"));
    }
    if let Some(v) = html_attr(attrs, "min-height").and_then(|v| v.trim().parse::<u16>().ok()) {
        sec.min_height = Some(v);
    }
    if html_attr(attrs, "max-height").is_some() {
        sec.max_height = parse_optional_size(html_attr(attrs, "max-height"));
    }
    if html_attr(attrs, "expanded-max-height").is_some() {
        sec.expanded_max_height = parse_optional_size(html_attr(attrs, "expanded-max-height"));
    }
    if let Some(a) = extract_html_align(attrs) {
        sec.align = Some(a);
    }
    if let Some(v) = extract_html_valign(attrs) {
        sec.valign = Some(v);
    }
    if let Some(v) = non_empty_attr(attrs, "data-if") {
        sec.data_if = Some(v);
    }
    if let Some(v) = non_empty_attr(attrs, "token").or_else(|| non_empty_attr(attrs, "color-token"))
    {
        sec.token = Some(v);
    }
    if let Some(v) =
        parse_tint_percent(html_attr(attrs, "tint").or_else(|| html_attr(attrs, "tint-opacity")))
    {
        sec.tint = Some(v);
    }
    if let Some(v) = non_empty_attr(attrs, "tint-color") {
        sec.tint_color = Some(v);
    }
    if let Some(ov) = parse_overflow_opt(html_attr(attrs, "overflow")) {
        if let SectionKind::TableBody(rows) = &mut sec.kind {
            for row in rows.iter_mut() {
                for cell in row.cells.iter_mut() {
                    cell.overflow = ov;
                }
            }
        }
    }
}

/// Merges explicit layout/style attributes into [`PluginWidgetMeta::attrs`],
/// skipping structural tags (`id`, `type`, `name`, `src`, `data`, `width`).
fn merge_plugin_meta_attrs(meta_attrs: &mut Vec<(String, String)>, attrs: &[(String, String)]) {
    for (k, v) in attrs {
        if matches!(
            k.to_ascii_lowercase().as_str(),
            "id" | "type" | "name" | "src" | "data" | "width"
        ) {
            continue;
        }
        if let Some(existing) = meta_attrs
            .iter_mut()
            .find(|(ek, _)| ek.eq_ignore_ascii_case(k))
        {
            existing.1 = v.clone();
        } else {
            meta_attrs.push((k.clone(), v.clone()));
        }
    }
}

/// Assigns deterministic `tint_id` values (`"body"`, explicit lowercase `id`, or
/// `"tint_1"`, `"tint_2"`, ...) to every HTML element that declares `tint`,
/// `tint-opacity`, or `tint-color`.
fn assign_fallback_tint_ids(body: &mut BodyDef) {
    if body.tint.is_some() || body.tint_color.is_some() {
        body.tint_id = Some("body".to_string());
    }
    let mut next_idx = 1usize;
    fn resolve_tint_id(
        explicit_id: Option<&str>,
        has_tint: bool,
        next_idx: &mut usize,
    ) -> Option<String> {
        if !has_tint {
            return None;
        }
        if let Some(id) = explicit_id.map(str::trim).filter(|s| !s.is_empty()) {
            return Some(id.to_ascii_lowercase());
        }
        let fallback = format!("tint_{}", *next_idx);
        *next_idx += 1;
        Some(fallback)
    }
    fn walk(sections: &mut [SectionDef], next_idx: &mut usize) {
        for sec in sections {
            sec.tint_id = resolve_tint_id(
                sec.id.as_deref(),
                sec.tint.is_some() || sec.tint_color.is_some(),
                next_idx,
            );
            if let SectionKind::TableBody(rows) = &mut sec.kind {
                for row in rows {
                    row.tint_id = resolve_tint_id(
                        row.id.as_deref(),
                        row.tint.is_some() || row.tint_color.is_some(),
                        next_idx,
                    );
                    for cell in &mut row.cells {
                        cell.tint_id = resolve_tint_id(
                            cell.id.as_deref(),
                            cell.tint.is_some() || cell.tint_color.is_some(),
                            next_idx,
                        );
                        walk(&mut cell.children, next_idx);
                    }
                }
            }
        }
    }
    walk(&mut body.sections, &mut next_idx);
}

/// Assigns deterministic, unique `clock_id` values (explicit lowercase `id`,
/// or `"clock"`, `"clock_2"`, ...) to every `<object type="clock" ... />` cell.
fn assign_clock_ids(body: &mut BodyDef) {
    let mut used = std::collections::HashSet::<String>::new();
    let mut next_unnamed = 1usize;

    fn walk(
        sections: &mut [SectionDef],
        used: &mut std::collections::HashSet<String>,
        next_unnamed: &mut usize,
    ) {
        for sec in sections {
            if let SectionKind::TableBody(rows) = &mut sec.kind {
                for row in rows {
                    for cell in &mut row.cells {
                        if cell.slot.as_deref() == Some("clock") {
                            let base = cell
                                .id
                                .as_deref()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_ascii_lowercase);
                            let resolved = match base {
                                Some(b) => {
                                    if used.insert(b.clone()) {
                                        b
                                    } else {
                                        let mut suffix = 2usize;
                                        loop {
                                            let cand = format!("{b}_{suffix}");
                                            if used.insert(cand.clone()) {
                                                break cand;
                                            }
                                            suffix += 1;
                                        }
                                    }
                                }
                                None => loop {
                                    let cand = if *next_unnamed == 1 {
                                        "clock".to_string()
                                    } else {
                                        format!("clock_{}", *next_unnamed)
                                    };
                                    *next_unnamed += 1;
                                    if used.insert(cand.clone()) {
                                        break cand;
                                    }
                                },
                            };
                            cell.clock_id = Some(resolved);
                        }
                        walk(&mut cell.children, used, next_unnamed);
                    }
                }
            }
        }
    }

    walk(&mut body.sections, &mut used, &mut next_unnamed);
}

/// Maps supported inline HTML formatting tags to BBCode markers so both
/// HTML tags (`<b>`, `<i>`, `<u>`, `<s>`, etc.) and BBCode (`[b]`, `[i]`,
/// `[u]`, `[s]`) render consistently through `crate::bbcode::parse_bbcode_spans`.
fn inline_html_to_bbcode(tag: &str, closing: bool) -> Option<&'static str> {
    match (tag, closing) {
        ("b" | "strong", false) => Some("[b]"),
        ("b" | "strong", true) => Some("[/b]"),
        ("i" | "em", false) => Some("[i]"),
        ("i" | "em", true) => Some("[/i]"),
        ("u", false) => Some("[u]"),
        ("u", true) => Some("[/u]"),
        ("s" | "del" | "strike", false) => Some("[s]"),
        ("s" | "del" | "strike", true) => Some("[/s]"),
        _ => None,
    }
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
    load_layout_with_fallback_dirs(name, custom_html, None, None)
}

/// Like [`load_layout_with_fallback`], but resolves `<object type="plugin" ... />`
/// fragments from `<user_config_dir>/plugins/` and `<defaults_dir>/plugins/`.
pub fn load_layout_with_fallback_dirs(
    name: &str,
    custom_html: Option<&str>,
    user_config_dir: Option<&std::path::Path>,
    defaults_dir: Option<&std::path::Path>,
) -> (LayoutTemplate, Option<String>) {
    let Some(html) = custom_html else {
        return (load_default_menu_layout(), None);
    };
    match parse_layout_template_with_dirs(name, html, user_config_dir, defaults_dir) {
        Ok(tpl) => (tpl, None),
        Err(err) => (
            load_default_menu_layout(),
            Some(format!(
                "Layout '{name}' error ({err}); fell back to built-in default"
            )),
        ),
    }
}

/// Helper checking whether any cell across all sections (recursively including
/// nested `<td>` children) matches `slot_name` (case-insensitive) and returning
/// a reference to the first matching cell.
fn find_cell_by_slot_in<'a>(sections: &'a [SectionDef], slot_name: &str) -> Option<&'a CellDef> {
    for sec in sections {
        if let SectionKind::TableBody(rows) = &sec.kind {
            for row in rows {
                for cell in &row.cells {
                    if cell
                        .slot
                        .as_deref()
                        .is_some_and(|s| s.eq_ignore_ascii_case(slot_name))
                    {
                        return Some(cell);
                    }
                    if let Some(found) = find_cell_by_slot_in(&cell.children, slot_name) {
                        return Some(found);
                    }
                }
            }
        }
    }
    None
}

fn find_cell_by_slot<'a>(tpl: &'a LayoutTemplate, slot_name: &str) -> Option<&'a CellDef> {
    find_cell_by_slot_in(&tpl.body.sections, slot_name)
}

/// Performs structural validation verifying that `html` is a valid `menuedit`
/// shell layout template (mutually disjoint from menu, note, and inspector
/// layouts).
///
/// Requires:
/// - A `data-slot="tree"` cell
/// - A `data-slot="inspector"` cell with a non-empty `src="..."` attribute
///   pointing to the property inspector layout file
pub fn validate_menuedit_layout_html(
    name: impl Into<String>,
    html: &str,
) -> Result<LayoutTemplate, LayoutParseError> {
    let tpl = parse_layout_template(name, html)?;

    if tpl.section_by_id("menu").is_some() {
        return Err(LayoutParseError::new(format!(
            "menuedit layout '{}' cannot define a <tbody id=\"menu\"> section",
            tpl.name
        )));
    }
    if find_cell_by_slot(&tpl, "tree").is_none() {
        return Err(LayoutParseError::new(format!(
            "menuedit layout '{}' must define a data-slot=\"tree\" cell",
            tpl.name
        )));
    }
    let Some(insp_cell) = find_cell_by_slot(&tpl, "inspector") else {
        return Err(LayoutParseError::new(format!(
            "menuedit layout '{}' must define a data-slot=\"inspector\" cell",
            tpl.name
        )));
    };
    if insp_cell
        .src
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .is_none()
    {
        return Err(LayoutParseError::new(format!(
            "menuedit layout '{}' must specify a non-empty src=\"...\" attribute on data-slot=\"inspector\"",
            tpl.name
        )));
    }

    Ok(tpl)
}

/// Loads the compiled-in default `menuedit` shell layout template.
pub fn load_default_menuedit_layout() -> LayoutTemplate {
    validate_menuedit_layout_html("menuedit", BUILTIN_DEFAULT_MENUEDIT_LAYOUT)
        .expect("compiled-in defaults/layouts/menuedit.html must be valid")
}

/// Parses an optional custom `menuedit` layout HTML string, falling back
/// cleanly to the compiled-in default on error.
pub fn load_menuedit_layout_with_fallback(
    name: &str,
    custom_html: Option<&str>,
) -> (LayoutTemplate, Option<String>) {
    let Some(html) = custom_html else {
        return (load_default_menuedit_layout(), None);
    };
    match validate_menuedit_layout_html(name, html) {
        Ok(tpl) => (tpl, None),
        Err(err) => (
            load_default_menuedit_layout(),
            Some(format!(
                "MenuEdit layout '{name}' error ({err}); fell back to built-in default"
            )),
        ),
    }
}

/// Performs structural validation verifying that `html` is a valid `menuedit`
/// property inspector sub-layout template.
///
/// Requires a `<tbody id="properties">` section containing a repeating
/// `<tr data-for="property">` template row.
pub fn validate_menuedit_inspector_layout_html(
    name: impl Into<String>,
    html: &str,
) -> Result<LayoutTemplate, LayoutParseError> {
    let tpl = parse_layout_template(name, html)?;

    if tpl.section_by_id("menu").is_some() {
        return Err(LayoutParseError::new(format!(
            "menuedit inspector layout '{}' cannot define a <tbody id=\"menu\"> section",
            tpl.name
        )));
    }
    let has_props = tpl
        .section_by_id("properties")
        .is_some_and(|sec| match &sec.kind {
            SectionKind::TableBody(rows) => rows.iter().any(|r| {
                r.data_for
                    .as_deref()
                    .is_some_and(|f| f.eq_ignore_ascii_case("property"))
            }),
            SectionKind::Widget { .. } => false,
        });

    if !has_props {
        return Err(LayoutParseError::new(format!(
            "menuedit inspector layout '{}' must define a <tbody id=\"properties\"> section with a <tr data-for=\"property\"> row",
            tpl.name
        )));
    }

    Ok(tpl)
}

/// Loads the compiled-in default `menuedit` property inspector layout template.
pub fn load_default_menuedit_inspector_layout() -> LayoutTemplate {
    validate_menuedit_inspector_layout_html(
        "menuedit-inspector",
        BUILTIN_DEFAULT_MENUEDIT_INSPECTOR_LAYOUT,
    )
    .expect("compiled-in defaults/layouts/menuedit-inspector.html must be valid")
}

/// Parses an optional custom `menuedit` inspector layout HTML string, falling
/// back cleanly to the compiled-in default on error.
pub fn load_menuedit_inspector_layout_with_fallback(
    name: &str,
    custom_html: Option<&str>,
) -> (LayoutTemplate, Option<String>) {
    let Some(html) = custom_html else {
        return (load_default_menuedit_inspector_layout(), None);
    };
    match validate_menuedit_inspector_layout_html(name, html) {
        Ok(tpl) => (tpl, None),
        Err(err) => (
            load_default_menuedit_inspector_layout(),
            Some(format!(
                "MenuEdit inspector layout '{name}' error ({err}); fell back to built-in default"
            )),
        ),
    }
}

/// Performs structural validation verifying that `html` is a valid
/// `shortcutedit` layout template (mutually disjoint from all other families).
///
/// Requires both a `data-slot="shortcuts"` cell and a `data-slot="inspector"`
/// cell (recursively across nested tables).
pub fn validate_shortcutedit_layout_html(
    name: impl Into<String>,
    html: &str,
) -> Result<LayoutTemplate, LayoutParseError> {
    let tpl = parse_layout_template(name, html)?;

    if tpl.section_by_id("menu").is_some() {
        return Err(LayoutParseError::new(format!(
            "shortcutedit layout '{}' cannot define a <tbody id=\"menu\"> section",
            tpl.name
        )));
    }
    if find_cell_by_slot(&tpl, "shortcuts").is_none() {
        return Err(LayoutParseError::new(format!(
            "shortcutedit layout '{}' must define a data-slot=\"shortcuts\" cell",
            tpl.name
        )));
    }
    if find_cell_by_slot(&tpl, "inspector").is_none() {
        return Err(LayoutParseError::new(format!(
            "shortcutedit layout '{}' must define a data-slot=\"inspector\" cell",
            tpl.name
        )));
    }

    Ok(tpl)
}

/// Loads the compiled-in default `shortcutedit` layout template.
pub fn load_default_shortcutedit_layout() -> LayoutTemplate {
    validate_shortcutedit_layout_html("shortcutedit", BUILTIN_DEFAULT_SHORTCUTEDIT_LAYOUT)
        .expect("compiled-in defaults/layouts/shortcutedit.html must be valid")
}

/// Parses an optional custom `shortcutedit` layout HTML string, falling back
/// cleanly to the compiled-in default on error.
pub fn load_shortcutedit_layout_with_fallback(
    name: &str,
    custom_html: Option<&str>,
) -> (LayoutTemplate, Option<String>) {
    let Some(html) = custom_html else {
        return (load_default_shortcutedit_layout(), None);
    };
    match validate_shortcutedit_layout_html(name, html) {
        Ok(tpl) => (tpl, None),
        Err(err) => (
            load_default_shortcutedit_layout(),
            Some(format!(
                "ShortcutEdit layout '{name}' error ({err}); fell back to built-in default"
            )),
        ),
    }
}

/// Performs structural validation verifying that `html` is a valid `bashedit`
/// layout template (mutually disjoint from all other families).
///
/// Requires a `data-slot="canvas"` cell (recursively across nested tables).
pub fn validate_bashedit_layout_html(
    name: impl Into<String>,
    html: &str,
) -> Result<LayoutTemplate, LayoutParseError> {
    let tpl = parse_layout_template(name, html)?;

    if tpl.section_by_id("menu").is_some() {
        return Err(LayoutParseError::new(format!(
            "bashedit layout '{}' cannot define a <tbody id=\"menu\"> section",
            tpl.name
        )));
    }
    if find_cell_by_slot(&tpl, "canvas").is_none() {
        return Err(LayoutParseError::new(format!(
            "bashedit layout '{}' must define a data-slot=\"canvas\" cell",
            tpl.name
        )));
    }

    Ok(tpl)
}

/// Loads the compiled-in default `bashedit` layout template.
pub fn load_default_bashedit_layout() -> LayoutTemplate {
    validate_bashedit_layout_html("bashedit", BUILTIN_DEFAULT_BASHEDIT_LAYOUT)
        .expect("compiled-in defaults/layouts/bashedit.html must be valid")
}

/// Parses an optional custom `bashedit` layout HTML string, falling back
/// cleanly to the compiled-in default on error.
pub fn load_bashedit_layout_with_fallback(
    name: &str,
    custom_html: Option<&str>,
) -> (LayoutTemplate, Option<String>) {
    let Some(html) = custom_html else {
        return (load_default_bashedit_layout(), None);
    };
    match validate_bashedit_layout_html(name, html) {
        Ok(tpl) => (tpl, None),
        Err(err) => (
            load_default_bashedit_layout(),
            Some(format!(
                "BashEdit layout '{name}' error ({err}); fell back to built-in default"
            )),
        ),
    }
}

/// Performs structural validation verifying that `html` is a valid `themeedit`
/// layout template (mutually disjoint from all other layout families).
///
/// Requires both a `data-slot="sidebar"` cell and a `data-slot="preview"` cell
/// (recursively across nested tables).
pub fn validate_themeedit_layout_html(
    name: impl Into<String>,
    html: &str,
) -> Result<LayoutTemplate, LayoutParseError> {
    let tpl = parse_layout_template(name, html)?;

    if tpl.section_by_id("menu").is_some() {
        return Err(LayoutParseError::new(format!(
            "themeedit layout '{}' cannot define a <tbody id=\"menu\"> section",
            tpl.name
        )));
    }
    if find_cell_by_slot(&tpl, "sidebar").is_none() {
        return Err(LayoutParseError::new(format!(
            "themeedit layout '{}' must define a data-slot=\"sidebar\" cell",
            tpl.name
        )));
    }
    if find_cell_by_slot(&tpl, "preview").is_none() {
        return Err(LayoutParseError::new(format!(
            "themeedit layout '{}' must define a data-slot=\"preview\" cell",
            tpl.name
        )));
    }

    Ok(tpl)
}

/// Loads the compiled-in default `themeedit` layout template.
pub fn load_default_themeedit_layout() -> LayoutTemplate {
    validate_themeedit_layout_html("themeedit", BUILTIN_DEFAULT_THEMEEDIT_LAYOUT)
        .expect("compiled-in defaults/layouts/themeedit.html must be valid")
}

/// Parses an optional custom `themeedit` layout HTML string, falling back
/// cleanly to the compiled-in default on error.
pub fn load_themeedit_layout_with_fallback(
    name: &str,
    custom_html: Option<&str>,
) -> (LayoutTemplate, Option<String>) {
    let Some(html) = custom_html else {
        return (load_default_themeedit_layout(), None);
    };
    match validate_themeedit_layout_html(name, html) {
        Ok(tpl) => (tpl, None),
        Err(err) => (
            load_default_themeedit_layout(),
            Some(format!(
                "ThemeEdit layout '{name}' error ({err}); fell back to built-in default"
            )),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_temp_plugin(dir: &std::path::Path, plugin_name: &str, file_name: &str, html: &str) {
        let plugin_dir = dir.join("plugins").join(plugin_name);
        std::fs::create_dir_all(&plugin_dir).unwrap();
        std::fs::write(plugin_dir.join(file_name), html).unwrap();
    }

    #[test]
    fn tbody_plugin_merges_border_and_precedence() {
        let tmp = std::env::temp_dir().join(format!(
            "bashmenu_parser_plugin_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        write_temp_plugin(
            &tmp,
            "otd",
            "otd.html",
            r#"<div id="otd" height="3" tint="0%" token="text"><p>Hello</p></div>"#,
        );
        write_temp_plugin(
            &tmp,
            "sys",
            "sys.html",
            r#"<div id="sys" height="auto"><p>Sys</p></div>"#,
        );

        // 1. Single <object type="plugin"> inside <tbody id="plugins" width="auto" border="theme">
        //    collapses into the plugin section with border=Theme, id="otd" (not "plugins"),
        //    preserves div height="3" (since tbody omitted height), and exposes border in meta.attrs.
        let html_single = r#"
        <html><body><table>
          <tbody id="plugins" width="auto" border="theme">
            <object type="plugin" name="otd" />
          </tbody>
        </table></body></html>"#;
        let tpl = parse_layout_template_with_dirs("test", html_single, Some(&tmp), None).unwrap();
        assert_eq!(tpl.body.sections.len(), 1);
        let sec = &tpl.body.sections[0];
        assert_eq!(sec.id.as_deref(), Some("otd"));
        assert_eq!(sec.plugin_widget_id.as_deref(), Some("otd"));
        assert_eq!(sec.border, SectionBorder::Theme);
        assert_eq!(sec.height, SizeSpec::Fixed(3));
        assert_eq!(sec.tint, Some(0));
        let meta = tpl.plugin_widgets.iter().find(|p| p.id == "otd").unwrap();
        assert!(meta
            .attrs
            .iter()
            .any(|(k, v)| k == "border" && v == "theme"));
        assert!(!meta.attrs.iter().any(|(k, _)| k == "id" || k == "width"));

        // 2. <object> overrides <tbody>, and explicit <tbody height="auto"> overrides <div height="3">.
        let html_override = r#"
        <html><body><table>
          <tbody id="plugins" height="auto" border="theme">
            <object type="plugin" name="otd" border="none" tint="25%" />
          </tbody>
        </table></body></html>"#;
        let tpl2 =
            parse_layout_template_with_dirs("test2", html_override, Some(&tmp), None).unwrap();
        let sec2 = &tpl2.body.sections[0];
        assert_eq!(sec2.border, SectionBorder::None);
        assert_eq!(sec2.height, SizeSpec::Auto);
        assert_eq!(sec2.tint, Some(25));
        let meta2 = tpl2.plugin_widgets.iter().find(|p| p.id == "otd").unwrap();
        assert!(meta2
            .attrs
            .iter()
            .any(|(k, v)| k == "border" && v == "none"));
        assert!(meta2.attrs.iter().any(|(k, v)| k == "tint" && v == "25%"));

        // 3. Multiple <object type="plugin"> inside one <tbody id="plugins" border="theme">
        //    keep one outer <tbody> border and wrap both plugins as nested children.
        let html_multi = r#"
        <html><body><table>
          <tbody id="plugins" border="theme">
            <object type="plugin" name="otd" />
            <object type="plugin" name="sys" />
          </tbody>
        </table></body></html>"#;
        let tpl3 = parse_layout_template_with_dirs("test3", html_multi, Some(&tmp), None).unwrap();
        assert_eq!(tpl3.body.sections.len(), 1);
        let outer = &tpl3.body.sections[0];
        assert_eq!(outer.id.as_deref(), Some("plugins"));
        assert_eq!(outer.border, SectionBorder::Theme);
        assert!(outer.has_nested_children());
        let meta_otd3 = tpl3.plugin_widgets.iter().find(|p| p.id == "otd").unwrap();
        assert!(!meta_otd3.attrs.iter().any(|(k, _)| k == "border"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn plugin_folder_resolution_index_fallback_no_flat_and_plugin_dir() {
        let tmp = std::env::temp_dir().join(format!(
            "bashmenu_parser_plugin_folder_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("plugins")).unwrap();

        // Legacy flat file MUST NOT load.
        std::fs::write(
            tmp.join("plugins").join("legacy.html"),
            r#"<div id="legacy" height="1"><p>Old</p></div>"#,
        )
        .unwrap();

        // Folder with index.html fallback + {plugin_dir} placeholder.
        write_temp_plugin(
            &tmp,
            "weather",
            "index.html",
            r#"<div height="auto" refresh="60"><p>{plugin:{plugin_dir}/weather.sh}</p></div>"#,
        );

        let html = r#"
        <html><body><table>
          <object type="plugin" name="legacy" />
          <object type="plugin" name="legacy.html" />
          <object type="plugin" name="weather" />
        </table></body></html>"#;
        let tpl = parse_layout_template_with_dirs("folder_test", html, Some(&tmp), None).unwrap();

        // Only `weather` should have resolved; legacy flat plugin must be ignored.
        assert_eq!(tpl.plugin_widgets.len(), 1);
        let pw = &tpl.plugin_widgets[0];
        assert_eq!(pw.id, "weather");
        assert_eq!(pw.name, "weather");
        let canon_weather_dir = tmp.join("plugins").join("weather").canonicalize().unwrap();
        assert_eq!(pw.plugin_dir.as_deref(), Some(canon_weather_dir.as_path()));
        let expected_script = "{plugin_dir:weather}/weather.sh".to_string();
        assert_eq!(pw.scripts, vec![expected_script.clone()]);

        // Verify {plugin_dir} was scoped identically in the rendered cell text so cache lookup matches.
        let sec = tpl.section_by_id("weather").unwrap();
        let SectionKind::TableBody(rows) = &sec.kind else {
            panic!("expected TableBody");
        };
        assert_eq!(
            rows[0].cells[0].static_text.as_deref(),
            Some(format!("{{plugin:{expected_script}}}").as_str())
        );

        // Traversal names, slashes, dot, and defaults_dir fallback
        let defaults_tmp = std::env::temp_dir().join(format!(
            "bashmenu_parser_plugin_defaults_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&defaults_tmp);
        write_temp_plugin(
            &defaults_tmp,
            "fallback",
            "fallback.html",
            r#"<div id="fallback" height="1"><p>{plugin:{plugin_dir}/run.sh}</p></div>"#,
        );
        let html_sec = r#"
        <html><body><table>
          <object type="plugin" name="../escape" />
          <object type="plugin" name="a/b" />
          <object type="plugin" name="." />
          <object type="plugin" name="fallback" />
        </table></body></html>"#;
        let tpl_sec =
            parse_layout_template_with_dirs("sec_test", html_sec, Some(&tmp), Some(&defaults_tmp))
                .unwrap();
        assert_eq!(tpl_sec.plugin_widgets.len(), 1);
        assert_eq!(tpl_sec.plugin_widgets[0].id, "fallback");

        #[cfg(unix)]
        {
            let outside_file = defaults_tmp.join("outside.html");
            std::fs::write(&outside_file, r#"<div id="evil"><p>Nope</p></div>"#).unwrap();
            let evil_dir = tmp.join("plugins").join("evil");
            std::fs::create_dir_all(&evil_dir).unwrap();
            let _ = std::os::unix::fs::symlink(&outside_file, evil_dir.join("evil.html"));
            let html_evil = r#"<html><body><table><tbody id="menu" flex="1"></tbody><object type="plugin" name="evil" /></table></body></html>"#;
            let tpl_evil =
                parse_layout_template_with_dirs("evil_test", html_evil, Some(&tmp), None).unwrap();
            assert!(tpl_evil.plugin_widgets.is_empty());
        }

        let _ = std::fs::remove_dir_all(&defaults_tmp);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn parse_and_render_left_right_cell_borders() {
        let html = r#"
        <html><body><table>
          <tbody>
            <tr>
              <td width="50%" border="right">Left</td>
              <td width="50%" border="left">Right</td>
            </tr>
          </tbody>
        </table></body></html>"#;
        let tpl = parse_layout_template_with_dirs("lr_test", html, None, None).unwrap();
        let SectionKind::TableBody(rows) = &tpl.body.sections[0].kind else {
            panic!("expected TableBody");
        };
        assert_eq!(rows[0].cells[0].border, SectionBorder::Right);
        assert_eq!(rows[0].cells[1].border, SectionBorder::Left);

        let styles = crate::ResolvedThemeStyles::default();
        let mut buf = ratatui::buffer::Buffer::empty(ratatui::layout::Rect::new(0, 0, 10, 3));
        let inner_r = crate::layout::render_section_border_box(
            ratatui::layout::Rect::new(0, 0, 5, 3),
            SectionBorder::Right,
            &styles,
            &mut buf,
        );
        assert_eq!(inner_r, ratatui::layout::Rect::new(0, 0, 4, 3));
        assert_eq!(buf[(4, 0)].symbol(), styles.borders.border_vertical_right);
        assert_eq!(buf[(4, 2)].symbol(), styles.borders.border_vertical_right);

        let inner_l = crate::layout::render_section_border_box(
            ratatui::layout::Rect::new(5, 0, 5, 3),
            SectionBorder::Left,
            &styles,
            &mut buf,
        );
        assert_eq!(inner_l, ratatui::layout::Rect::new(6, 0, 4, 3));
        assert_eq!(buf[(5, 0)].symbol(), styles.borders.border_vertical_left);
        assert_eq!(buf[(5, 2)].symbol(), styles.borders.border_vertical_left);

        // Surrounding Theme box connects to Left/Right vertical divider via top/bottom T-junctions
        let mut box_buf = ratatui::buffer::Buffer::empty(ratatui::layout::Rect::new(0, 0, 12, 5));
        let box_inner = crate::layout::render_section_border_box(
            ratatui::layout::Rect::new(0, 0, 12, 5),
            SectionBorder::Theme,
            &styles,
            &mut box_buf,
        );
        crate::layout::render_section_border_box(
            ratatui::layout::Rect::new(box_inner.x, box_inner.y, 5, box_inner.height),
            SectionBorder::Right,
            &styles,
            &mut box_buf,
        );
        let div_x = box_inner.x + 4;
        assert_eq!(box_buf[(div_x, 0)].symbol(), "┬");
        assert_eq!(box_buf[(div_x, 4)].symbol(), "┴");

        // Left border inside surrounding Theme box also connects via ┬ / ┴
        crate::layout::render_section_border_box(
            ratatui::layout::Rect::new(box_inner.x + 5, box_inner.y, 5, box_inner.height),
            SectionBorder::Left,
            &styles,
            &mut box_buf,
        );
        let left_div_x = box_inner.x + 5;
        assert_eq!(box_buf[(left_div_x, 0)].symbol(), "┬");
        assert_eq!(box_buf[(left_div_x, 4)].symbol(), "┴");

        // Double-line horizontal + single-line vertical connects via ╤ / ╧,
        // and VerticalBorderSpanScope post-pass connects horizontal borders drawn later
        // WITHOUT touching unrelated `"A | B"` or `"A │ B"` text above horizontal borders.
        let mut dbl_styles = styles.clone();
        dbl_styles.borders.border_horizontal_top = "═".to_string();
        dbl_styles.borders.border_horizontal_bottom = "═".to_string();
        let mut dbl_buf = ratatui::buffer::Buffer::empty(ratatui::layout::Rect::new(0, 0, 10, 4));
        dbl_buf.set_string(0, 0, "══════════", ratatui::style::Style::default());
        let scope = crate::layout::VerticalBorderSpanScope::begin();
        crate::layout::render_section_border_box(
            ratatui::layout::Rect::new(0, 1, 4, 2),
            SectionBorder::Right,
            &dbl_styles,
            &mut dbl_buf,
        );
        assert_eq!(dbl_buf[(3, 0)].symbol(), "╤");
        // Text containing pipes directly above the bottom border must NOT create tees
        dbl_buf.set_string(5, 2, "A|B│C", ratatui::style::Style::default());
        dbl_buf.set_string(0, 3, "══════════", ratatui::style::Style::default());
        scope.finish(&mut dbl_buf, &dbl_styles.borders);
        assert_eq!(dbl_buf[(3, 3)].symbol(), "╧");
        assert_eq!(dbl_buf[(6, 3)].symbol(), "═");
        assert_eq!(dbl_buf[(8, 3)].symbol(), "═");

        // Empty vert_glyph (e.g. BorderSpec::None) must not punch holes in horizontal borders
        crate::layout::connect_vertical_border_tees(
            &mut dbl_buf,
            5,
            1,
            2,
            " ",
            &dbl_styles.borders,
        );
        assert_eq!(dbl_buf[(5, 0)].symbol(), "═");
        assert_eq!(dbl_buf[(5, 3)].symbol(), "═");

        // Out-of-bounds y_start == buf.area.bottom() must not stamp orphaned tee
        crate::layout::connect_vertical_border_tees(
            &mut dbl_buf,
            6,
            4,
            1,
            "│",
            &dbl_styles.borders,
        );
        assert_eq!(dbl_buf[(6, 3)].symbol(), "═");
    }

    #[test]
    fn parse_and_render_padding_on_tbody_tr_td() {
        let html = r#"
        <html><body><table>
          <tbody padding="1 0">
            <tr padding="0 1">
              <td width="50%" border="right" padding="1 2">Hi</td>
              <td width="50%" padding="1 2">Yo</td>
            </tr>
          </tbody>
        </table></body></html>"#;
        let tpl = parse_layout_template_with_dirs("pad_test", html, None, None).unwrap();
        let sec = &tpl.body.sections[0];
        assert_eq!(
            sec.padding,
            Padding {
                top: 1,
                right: 0,
                bottom: 1,
                left: 0
            }
        );
        let SectionKind::TableBody(rows) = &sec.kind else {
            panic!("expected TableBody");
        };
        assert_eq!(
            rows[0].padding,
            Padding {
                top: 0,
                right: 1,
                bottom: 0,
                left: 1
            }
        );
        assert_eq!(
            rows[0].cells[0].padding,
            Padding {
                top: 1,
                right: 2,
                bottom: 1,
                left: 2
            }
        );

        let bad_html = r#"<html><body><table><tbody><tr><td padding="bad">X</td></tr></tbody></table></body></html>"#;
        assert!(parse_layout_template_with_dirs("bad_pad", bad_html, None, None).is_err());

        // Render into a 20x6 buffer and check that:
        // - tbody top padding leaves y=0 empty
        // - tr left padding starts td[0] at x=1 (with border="right" at x=9)
        // - td[0] padding="1 2" puts "Hi" at (1+2, 1+1) = (3, 2)
        let styles = crate::ResolvedThemeStyles::default();
        let mut buf = ratatui::buffer::Buffer::empty(ratatui::layout::Rect::new(0, 0, 20, 6));
        crate::layout::render_generic_layout_section_with_context(
            ratatui::layout::Rect::new(0, 0, 20, 6),
            sec,
            bashmenu_core::TextDir::Ltr,
            &styles,
            None,
            &mut buf,
        );
        assert_eq!(buf[(9, 1)].symbol(), styles.borders.border_vertical_right);
        assert_eq!(buf[(3, 2)].symbol(), "H");
        assert_eq!(buf[(4, 2)].symbol(), "i");
        assert_eq!(buf[(12, 2)].symbol(), "Y");
        assert_eq!(buf[(13, 2)].symbol(), "o");

        // <row padding="1 2"> must apply padding once (not twice), and <object padding="0 2">
        // merges into empty <td> cleanly.
        let row_html = r#"
        <html><body><table>
          <row padding="1 2">
            <td width="auto" padding="0 1">A</td>
            <td flex="1"><object type="clock" padding="0 2" /></td>
          </row>
        </table></body></html>"#;
        let row_tpl = parse_layout_template_with_dirs("row_pad", row_html, None, None).unwrap();
        assert_eq!(
            row_tpl.body.sections[0].padding,
            Padding {
                top: 1,
                right: 2,
                bottom: 1,
                left: 2
            }
        );
        let SectionKind::TableBody(r_rows) = &row_tpl.body.sections[0].kind else {
            panic!("expected TableBody");
        };
        assert_eq!(r_rows[0].padding, Padding::default());
        assert_eq!(
            r_rows[0].cells[1].padding,
            Padding {
                top: 0,
                right: 2,
                bottom: 0,
                left: 2
            }
        );

        // Multi-row <tbody> with cell border + padding renders both rows without clipping
        let multi_html = r#"
        <html><body><table>
          <tbody>
            <tr><td border="theme" padding="0 1">R1</td></tr>
            <tr><td padding="1 1">R2</td></tr>
          </tbody>
        </table></body></html>"#;
        let multi_tpl =
            parse_layout_template_with_dirs("multi_pad", multi_html, None, None).unwrap();
        let mut multi_buf = ratatui::buffer::Buffer::empty(ratatui::layout::Rect::new(0, 0, 12, 8));
        crate::layout::render_generic_layout_section_with_context(
            ratatui::layout::Rect::new(0, 0, 12, 8),
            &multi_tpl.body.sections[0],
            bashmenu_core::TextDir::Ltr,
            &styles,
            None,
            &mut multi_buf,
        );
        assert_eq!(multi_buf[(2, 1)].symbol(), "R");
        assert_eq!(multi_buf[(3, 1)].symbol(), "1");
        // R1 takes rows 0..=2 (top border, content, bottom border), R2 starts at y=3 with top pad 1 -> y=4
        assert_eq!(multi_buf[(1, 4)].symbol(), "R");
        assert_eq!(multi_buf[(2, 4)].symbol(), "2");
    }

    #[test]
    fn multi_edge_borders_and_unified_delimiters_parse_and_render() {
        // Space, comma, comma+space, and semicolon delimiters all work for padding
        let expected_pad = Padding {
            top: 1,
            right: 2,
            bottom: 0,
            left: 2,
        };
        assert_eq!(Padding::parse("1 2 0 2"), Some(expected_pad));
        assert_eq!(Padding::parse("1,2,0,2"), Some(expected_pad));
        assert_eq!(Padding::parse("1, 2, 0, 2"), Some(expected_pad));
        assert_eq!(Padding::parse("1; 2; 0; 2;"), Some(expected_pad));
        assert_eq!(Padding::parse("1, 2, 3"), None);

        // Multi-edge borders with space, comma, comma+space, and semicolon delimiters
        assert_eq!(
            parse_section_border_str("top bottom"),
            Ok(SectionBorder::Edges {
                style: SectionBorderStyle::Theme,
                top: true,
                bottom: true,
                left: false,
                right: false,
            })
        );
        assert_eq!(
            parse_section_border_str("top,bottom,right"),
            Ok(SectionBorder::Edges {
                style: SectionBorderStyle::Theme,
                top: true,
                bottom: true,
                left: false,
                right: true,
            })
        );
        assert_eq!(
            parse_section_border_str("double; top; left;"),
            Ok(SectionBorder::Edges {
                style: SectionBorderStyle::Double,
                top: true,
                bottom: false,
                left: true,
                right: false,
            })
        );
        // All four edges canonicalize to full-box variants
        assert_eq!(
            parse_section_border_str("top, bottom, left, right"),
            Ok(SectionBorder::Theme)
        );
        assert_eq!(
            parse_section_border_str("rounded; top; bottom; left; right"),
            Ok(SectionBorder::Rounded)
        );
        // Invalid or contradictory values fail validation instead of silently becoming None
        assert!(parse_section_border_str("top, botom").is_err());
        assert!(parse_section_border_str("none, top").is_err());
        assert!(parse_section_border_str("single, double, top").is_err());
        assert!(parse_section_border_str(" , ; ").is_err());

        // HTML layout validation rejects bad border attributes
        let bad_html = r#"<!DOCTYPE html><html><body><table>
            <tbody id="menu" border="top, bogustoken">
              <tr data-for="item"><td data-slot="label"></td></tr>
            </tbody>
        </table></body></html>"#;
        let err = validate_menu_layout_html("bad-border", bad_html).unwrap_err();
        assert!(err.message.contains("invalid border attribute"));

        // Valid multi-edge border + comma-delimited padding parses and renders corners + tees
        let good_html = r#"<!DOCTYPE html><html><body><table width="100%" height="100%">
            <tbody id="menu" border="top, bottom, right" padding="1, 2, 0, 2">
              <tr data-for="item"><td data-slot="label"></td></tr>
            </tbody>
        </table></body></html>"#;
        let tpl = validate_menu_layout_html("multi-edge", good_html).unwrap();
        let sec = &tpl.body.sections[0];
        assert_eq!(
            sec.border,
            SectionBorder::Edges {
                style: SectionBorderStyle::Theme,
                top: true,
                bottom: true,
                left: false,
                right: true,
            }
        );
        assert_eq!(sec.padding, expected_pad);

        // Render check: top + bottom + right draws ┐ and ┘ corners and insets by (0,1,1,1)
        let styles = crate::ResolvedThemeStyles::default();
        let mut buf = ratatui::buffer::Buffer::empty(ratatui::layout::Rect::new(0, 0, 6, 4));
        let inner = crate::layout::render_section_border_box(
            ratatui::layout::Rect::new(0, 0, 6, 4),
            sec.border,
            &styles,
            &mut buf,
        );
        assert_eq!(inner, ratatui::layout::Rect::new(0, 1, 5, 2));
        assert_eq!(buf[(0, 0)].symbol(), "─");
        assert_eq!(buf[(5, 0)].symbol(), "┐");
        assert_eq!(buf[(5, 1)].symbol(), "│");
        assert_eq!(buf[(5, 3)].symbol(), "┘");
        assert_eq!(buf[(0, 3)].symbol(), "─");

        // Plugin <object type="plugin" border="top, botom" /> must fail validation too
        let bad_plugin_html = r#"<!DOCTYPE html><html><body><table>
            <tbody id="menu"><tr data-for="item"><td data-slot="label"></td></tr></tbody>
            <tbody id="plugins"><tr><td>
                <object type="plugin" name="nonexistent" border="top, botom" />
            </td></tr></tbody>
        </table></body></html>"#;
        let plugin_err =
            validate_menu_layout_html("bad-plugin-border", bad_plugin_html).unwrap_err();
        assert!(plugin_err.message.contains("invalid border attribute"));

        // Multi-row <tbody> with a cell having border="top, bottom" must not clip/overwrite its bottom border
        let multi_edge_html = r#"
        <html><body><table>
          <tbody>
            <tr><td border="top, bottom">R1</td></tr>
            <tr><td>R2</td></tr>
          </tbody>
        </table></body></html>"#;
        let multi_edge_tpl =
            parse_layout_template_with_dirs("multi_edge_row", multi_edge_html, None, None).unwrap();
        let mut multi_edge_buf =
            ratatui::buffer::Buffer::empty(ratatui::layout::Rect::new(0, 0, 8, 5));
        crate::layout::render_generic_layout_section_with_context(
            ratatui::layout::Rect::new(0, 0, 8, 5),
            &multi_edge_tpl.body.sections[0],
            bashmenu_core::TextDir::Ltr,
            &styles,
            None,
            &mut multi_edge_buf,
        );
        assert_eq!(multi_edge_buf[(0, 0)].symbol(), "─");
        assert_eq!(multi_edge_buf[(0, 1)].symbol(), "R");
        assert_eq!(multi_edge_buf[(0, 2)].symbol(), "─");
        assert_eq!(multi_edge_buf[(0, 3)].symbol(), "R");
        assert_eq!(multi_edge_buf[(1, 3)].symbol(), "2");

        // Edges corner flush inside a Theme outer box must NOT stamp bogus tees outside the corner
        let mut box_buf = ratatui::buffer::Buffer::empty(ratatui::layout::Rect::new(0, 0, 8, 6));
        let outer_inner = crate::layout::render_section_border_box(
            ratatui::layout::Rect::new(0, 0, 8, 6),
            SectionBorder::Theme,
            &styles,
            &mut box_buf,
        );
        let scope = crate::layout::VerticalBorderSpanScope::begin();
        crate::layout::render_section_border_box(
            outer_inner,
            SectionBorder::Edges {
                style: SectionBorderStyle::Theme,
                top: true,
                bottom: false,
                left: true,
                right: false,
            },
            &styles,
            &mut box_buf,
        );
        scope.finish(&mut box_buf, &styles.borders);
        // Left outer wall next to ┌ stays │ (not ├), top outer wall above ┌ stays ─ (not ┬)
        assert_eq!(box_buf[(0, 1)].symbol(), "│");
        assert_eq!(box_buf[(1, 0)].symbol(), "─");
        // Open right end of top edge connects to right outer wall as ┤; open bottom end of left edge connects to bottom wall as ┴
        assert_eq!(box_buf[(7, 1)].symbol(), "┤");
        assert_eq!(box_buf[(1, 5)].symbol(), "┴");
        assert_eq!(box_buf[(1, 1)].symbol(), "┌");

        // 1x1, 1x3, and 3x1 tiny rects do not panic
        for (w, h) in [(1, 1), (1, 3), (3, 1)] {
            let mut tiny = ratatui::buffer::Buffer::empty(ratatui::layout::Rect::new(0, 0, w, h));
            let _ = crate::layout::render_section_border_box(
                ratatui::layout::Rect::new(0, 0, w, h),
                SectionBorder::Edges {
                    style: SectionBorderStyle::Double,
                    top: true,
                    bottom: true,
                    left: true,
                    right: false,
                },
                &styles,
                &mut tiny,
            );
        }
    }

    #[test]
    fn test_html_unicode_font_tags_and_attrs() {
        let html = r#"
        <html><body>
          <h1 font="runic">Hello</h1>
          <table><tbody>
            <tr>
              <td font="double">ABC</td>
              <td>Go <font face="fraktur">Fast</font> <font face="unknown">Safe</font></td>
            </tr>
          </tbody></table>
        </body></html>
        "#;
        let tpl = parse_layout_template("ufont-test", html).expect("layout parses");
        assert!(tpl.body.sections.len() >= 2);
        let SectionKind::TableBody(h1_rows) = &tpl.body.sections[0].kind else {
            panic!("expected heading table body");
        };
        assert_eq!(
            h1_rows[0].cells[0].static_text.as_deref(),
            Some("[font=runic]Hello[/font]")
        );
        let SectionKind::TableBody(rows) = &tpl.body.sections[1].kind else {
            panic!("expected table body");
        };
        assert_eq!(
            rows[0].cells[0].static_text.as_deref(),
            Some("[font=double]ABC[/font]")
        );
        assert_eq!(
            rows[0].cells[1].static_text.as_deref(),
            Some("Go [font=fraktur]Fast[/font] Safe")
        );
        assert_eq!(
            crate::bbcode::strip_bbcode(rows[0].cells[0].static_text.as_deref().unwrap()),
            "𝔸𝔹ℂ"
        );

        // Plugin fragments also support <font face="..."> and font= attributes.
        let (psec, _) = parse_plugin_fragment(
            "demo",
            r#"<div id="demo"><p font="smallcaps">Hi</p><p>Go <font face="braille">ok</font></p></div>"#,
        );
        let SectionKind::TableBody(prows) = psec.kind else {
            panic!("expected plugin table body");
        };
        assert_eq!(
            prows[0].cells[0].static_text.as_deref(),
            Some("[font=smallcaps]Hi[/font]")
        );
        assert_eq!(
            prows[1].cells[0].static_text.as_deref(),
            Some("Go [font=braille]ok[/font]")
        );
    }
}

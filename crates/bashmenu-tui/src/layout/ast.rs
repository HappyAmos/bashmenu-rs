//! Compiled AST types for declarative HTML TUI layout templates.

use bashmenu_core::{Align, TextDir};

/// Dimension specification parsed from HTML `width`, `height`, or `flex`
/// attributes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SizeSpec {
    /// Automatically size based on content.
    #[default]
    Auto,
    /// Exact column or row count (e.g. `width="4"`).
    Fixed(u16),
    /// Percentage of parent container dimension (`0..=100`, e.g. `"50%"`).
    Percent(u8),
    /// Proportional share of remaining space (e.g. `flex="1"`).
    Flex(u16),
}

/// Four-sided inner padding in terminal cells (`top right bottom left`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Padding {
    /// Top padding rows.
    pub top: u16,
    /// Right padding columns.
    pub right: u16,
    /// Bottom padding rows.
    pub bottom: u16,
    /// Left padding columns.
    pub left: u16,
}

/// Splits a multi-token HTML layout attribute value on ASCII whitespace,
/// commas, or semicolons, ignoring empty segments.
pub(crate) fn split_attr_tokens(raw: &str) -> impl Iterator<Item = &str> {
    raw.split(|c: char| c.is_ascii_whitespace() || c == ',' || c == ';')
        .filter(|s| !s.is_empty())
}

impl Padding {
    /// Parses 1, 2, or 4 unsigned integers separated by whitespace, commas, or
    /// semicolons (`top [right [bottom left]]`).
    pub fn parse(raw: &str) -> Option<Self> {
        let vals: Vec<u16> = split_attr_tokens(raw)
            .map(|tok| tok.parse::<u16>().ok())
            .collect::<Option<Vec<_>>>()?;
        match vals.as_slice() {
            [all] => Some(Self {
                top: *all,
                right: *all,
                bottom: *all,
                left: *all,
            }),
            [v, h] => Some(Self {
                top: *v,
                right: *h,
                bottom: *v,
                left: *h,
            }),
            [t, r, b, l] => Some(Self {
                top: *t,
                right: *r,
                bottom: *b,
                left: *l,
            }),
            _ => None,
        }
    }

    /// Total horizontal padding columns (`left + right`).
    pub const fn horizontal_overhead(self) -> u16 {
        self.left.saturating_add(self.right)
    }

    /// Total vertical padding rows (`top + bottom`).
    pub const fn vertical_overhead(self) -> u16 {
        self.top.saturating_add(self.bottom)
    }
}

/// Border rendering mode for the root window container.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BorderSpec {
    /// Use the active theme's configured window borders.
    #[default]
    Theme,
    /// Render a lightweight single-line Unicode box border (`┌─┐`).
    Single,
    /// Render a double-line Unicode box border (`╔═╗`).
    Double,
    /// Render a rounded single-line Unicode box border (`╭─╮`).
    Rounded,
    /// Omit outer window borders.
    None,
}

/// Line-drawing glyph style for per-section or per-cell borders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SectionBorderStyle {
    /// Active theme's border glyphs (`border="theme"` or omitted style).
    #[default]
    Theme,
    /// Single-line Unicode glyphs (`┌─┐│└┘`).
    Single,
    /// Double-line Unicode glyphs (`╔═╗║╚╝`).
    Double,
    /// Rounded single-line Unicode glyphs (`╭─╮│╰╯`).
    Rounded,
}

/// Optional border or edge separator style for an individual `<tbody>` section or `<td>` cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SectionBorder {
    /// No per-section border (default).
    #[default]
    None,
    /// Framed box around the section using the active theme's border glyphs (`border="theme"`).
    Theme,
    /// Framed box around the section using single-line Unicode glyphs (`border="single"`).
    Single,
    /// Framed box around the section using double-line Unicode glyphs (`border="double"`).
    Double,
    /// Framed box around the section using rounded Unicode glyphs (`border="rounded"`).
    Rounded,
    /// Single horizontal tee-divider drawn directly above the section (`border="top"`).
    Top,
    /// Single horizontal tee-divider drawn directly below the section (`border="bottom"`).
    Bottom,
    /// Single vertical line drawn along the left edge (`border="left"`).
    Left,
    /// Single vertical line drawn along the right edge (`border="right"`).
    Right,
    /// Arbitrary subset of border edges with an explicit or themed line style
    /// (e.g. `border="top, bottom"`, `border="top bottom right"`, `border="double; top; bottom"`).
    Edges {
        style: SectionBorderStyle,
        top: bool,
        bottom: bool,
        left: bool,
        right: bool,
    },
}

impl SectionBorder {
    /// Returns `(top, bottom, left, right)` edge presence flags.
    pub const fn edges(self) -> (bool, bool, bool, bool) {
        match self {
            Self::None => (false, false, false, false),
            Self::Theme | Self::Single | Self::Double | Self::Rounded => (true, true, true, true),
            Self::Top => (true, false, false, false),
            Self::Bottom => (false, true, false, false),
            Self::Left => (false, false, true, false),
            Self::Right => (false, false, false, true),
            Self::Edges {
                top,
                bottom,
                left,
                right,
                ..
            } => (top, bottom, left, right),
        }
    }

    /// Returns the line style to use for this border.
    pub const fn style(self) -> SectionBorderStyle {
        match self {
            Self::Single => SectionBorderStyle::Single,
            Self::Double => SectionBorderStyle::Double,
            Self::Rounded => SectionBorderStyle::Rounded,
            Self::Edges { style, .. } => style,
            Self::None | Self::Theme | Self::Top | Self::Bottom | Self::Left | Self::Right => {
                SectionBorderStyle::Theme
            }
        }
    }

    /// Canonicalizes an edge mask and style into the minimal [`SectionBorder`] variant.
    pub const fn from_edges(
        style: SectionBorderStyle,
        top: bool,
        bottom: bool,
        left: bool,
        right: bool,
    ) -> Self {
        match (style, top, bottom, left, right) {
            (_, false, false, false, false) => Self::None,
            (SectionBorderStyle::Theme, true, true, true, true) => Self::Theme,
            (SectionBorderStyle::Single, true, true, true, true) => Self::Single,
            (SectionBorderStyle::Double, true, true, true, true) => Self::Double,
            (SectionBorderStyle::Rounded, true, true, true, true) => Self::Rounded,
            (SectionBorderStyle::Theme, true, false, false, false) => Self::Top,
            (SectionBorderStyle::Theme, false, true, false, false) => Self::Bottom,
            (SectionBorderStyle::Theme, false, false, true, false) => Self::Left,
            (SectionBorderStyle::Theme, false, false, false, true) => Self::Right,
            _ => Self::Edges {
                style,
                top,
                bottom,
                left,
                right,
            },
        }
    }

    /// Returns `true` if the top edge is drawn.
    pub const fn has_top(self) -> bool {
        self.edges().0
    }

    /// Returns `true` if the bottom edge is drawn.
    pub const fn has_bottom(self) -> bool {
        self.edges().1
    }

    /// Returns `true` if the left edge is drawn.
    pub const fn has_left(self) -> bool {
        self.edges().2
    }

    /// Returns `true` if the right edge is drawn.
    pub const fn has_right(self) -> bool {
        self.edges().3
    }

    /// Returns `true` if all four edges are drawn.
    pub const fn is_full_box(self) -> bool {
        let (t, b, l, r) = self.edges();
        t && b && l && r
    }
}

/// Ordered logical slot inside a `<tbody id="menu">` item row (`<td data-slot="...">`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuSlotKind {
    /// Selection indicator (`data-slot="indicator"`).
    Indicator,
    /// Item icon (`data-slot="icon"`).
    Icon,
    /// Keyboard shortcut key (`data-slot="shortcut"`).
    Shortcut,
    /// Primary item label (`data-slot="label"`).
    Label,
    /// Inline `[...]` bracket tag (`data-slot="tag"`).
    Tag,
}

/// Overflow handling behavior for text cells exceeding their solved width.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OverflowMode {
    /// Truncate overflowing text with an ellipsis (`…`).
    #[default]
    Truncate,
    /// Scroll overflowing text horizontally via `MarqueeTracker`.
    Marquee,
    /// Wrap overflowing text across multiple rows within the cell.
    Wrap,
}

/// Scrolling and viewport presentation mode for dynamic container sections.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScrollMode {
    /// Non-scrolling section.
    #[default]
    None,
    /// Standard vertically scrollable viewport (e.g. menu item list).
    Vertical,
    /// Vertically centered carousel where the selected item stays pinned in the
    /// middle and siblings roll past above and below.
    VerticalCarousel,
    /// Horizontally centered carousel where the selected item stays pinned in
    /// the middle and siblings extend to the left and right.
    HorizontalCarousel,
}

impl ScrollMode {
    /// Returns `true` for either vertical or horizontal carousel modes.
    pub fn is_carousel(self) -> bool {
        matches!(self, Self::VerticalCarousel | Self::HorizontalCarousel)
    }
}

/// Horizontal rule definition (`<hr char="..." length="..." />`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HrDef {
    /// Optional fill character or macro expression (e.g.
    /// `"{theme.divider.char}"`).
    pub char_expr: Option<String>,
    /// Optional length expression (e.g. `"{theme.divider.length}"`, `"100%"`,
    /// `"80%"`, or `"window"` / `"border"` to span across body padding and
    /// connect to the outer window frame with matching T-junctions).
    pub length_expr: Option<String>,
}

impl HrDef {
    /// Returns `true` when this divider should span across `<body>` padding
    /// from the outer window's left border to its right border with matching
    /// T-junction connectors (`length="window"` or `length="border"`).
    pub fn connects_to_window(&self) -> bool {
        self.length_expr
            .as_deref()
            .map(str::trim)
            .is_some_and(|s| s.eq_ignore_ascii_case("window") || s.eq_ignore_ascii_case("border"))
    }
}

/// Single cell definition (`<td>`) within a template row (`<tr>`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CellDef {
    /// Optional DOM identifier (`id="..."`).
    pub id: Option<String>,
    /// Named data slot bound at render time (`data-slot="..."`).
    pub slot: Option<String>,
    /// Number of logical columns spanned (`colspan="..."`, default `1`).
    pub colspan: u16,
    /// Requested horizontal width constraint.
    pub width: SizeSpec,
    /// Optional maximum width cap (`max-width="..."`).
    pub max_width: Option<SizeSpec>,
    /// Logical or physical horizontal text alignment.
    pub align: Align,
    /// Whether `align` was explicitly specified on this cell (or its direct
    /// `<object>` / `<tr>` / `<tbody>` container), distinguishing an explicit
    /// `align="left"`/`"start"` from an omitted attribute.
    pub align_explicit: bool,
    /// Optional vertical alignment within this cell (`valign="top|middle|bottom"`).
    pub valign: Option<bashmenu_core::VAlign>,
    /// Overflow behavior when content exceeds solved width.
    pub overflow: OverflowMode,
    /// High-priority cells reserve width before lower-priority flex siblings
    /// in narrow terminals (`priority="high"`).
    pub priority_high: bool,
    /// Conditional visibility predicate (`data-if="has_tag"`).
    pub data_if: Option<String>,
    /// Theme color token name (`token="help_text"`).
    pub token: Option<String>,
    /// Active/selected theme color token (`active-token="highlight"`).
    pub active_token: Option<String>,
    /// Optional per-cell border style (`border="theme|single|double|rounded|top|bottom|left|right|none"`).
    pub border: SectionBorder,
    /// Optional inner padding (`padding="top right bottom left"`).
    pub padding: Padding,
    /// Optional pane title override (`title="..."`).
    pub title: Option<String>,
    /// Optional sub-layout filename reference (`src="menuedit-inspector.html"`).
    pub src: Option<String>,
    /// Optional W3C `<object data="..." />` payload/hint associated with this slot.
    pub object_data: Option<String>,
    /// Extra widget-specific attributes captured from `<object ... />` tags
    /// (e.g. `font`, `style`, `text`, `format`, `seconds`, `blink`, `date`).
    pub object_attrs: std::collections::BTreeMap<String, String>,
    /// Optional explicit scrollbar visibility override (`scrollbar="true|false"`).
    /// When `None`, the rendering widget uses its own default.
    pub scrollbar: Option<bool>,
    /// Optional embedded `<hr />` divider definition.
    pub hr: Option<HrDef>,
    /// Literal static text inside `<td>...</td>` when no slot or `<hr>` is set.
    pub static_text: Option<String>,
    /// Optional background tint strength percentage (`0..=100`, from `tint="..."` or `tint-opacity="..."`).
    pub tint: Option<u8>,
    /// Optional background tint color token or literal (`tint-color="..."`). Defaults to `"background"`.
    pub tint_color: Option<String>,
    /// Resolved tint identifier (`id="..."` or fallback `"tint_N"`) when tint attributes are present.
    pub tint_id: Option<String>,
    /// Resolved clock identifier (`id="..."` lowercased, or `"clock"` / `"clock_N"`).
    pub clock_id: Option<String>,
    /// Nested child sections (e.g. a `<table>` or block elements inside `<td>`).
    pub children: Vec<SectionDef>,
}

/// Row template (`<tr>`) inside a `<tbody>` or standalone `<row>`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RowTemplate {
    /// Optional DOM identifier (`id="..."`).
    pub id: Option<String>,
    /// Iteration binding name (`data-for="item"` or `data-for="plugin"`).
    pub data_for: Option<String>,
    /// Item-kind discriminator (`data-when="item"` or `data-when="divider"`).
    pub data_when: Option<String>,
    /// Conditional visibility predicate (`data-if="..."`).
    pub data_if: Option<String>,
    /// Default theme color token for cells in this row.
    pub token: Option<String>,
    /// Active/selected theme color token when this row is highlighted.
    pub active_token: Option<String>,
    /// Optional background tint strength percentage (`0..=100`, from `tint="..."` or `tint-opacity="..."`).
    pub tint: Option<u8>,
    /// Optional background tint color token or literal (`tint-color="..."`). Defaults to `"background"`.
    pub tint_color: Option<String>,
    /// Resolved tint identifier (`id="..."` or fallback `"tint_N"`) when tint attributes are present.
    pub tint_id: Option<String>,
    /// Optional inner padding (`padding="top right bottom left"`).
    pub padding: Padding,
    /// Optional row-level horizontal alignment (`align="left|center|right|start|end"`).
    pub align: Option<Align>,
    /// Optional row-level vertical alignment (`valign="top|middle|bottom"`).
    pub valign: Option<bashmenu_core::VAlign>,
    /// Ordered cell definitions (in logical LTR order; mirrored in RTL).
    pub cells: Vec<CellDef>,
}

/// Kind of vertical section inside a layout `<body>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SectionKind {
    /// Tabular band containing one or more row templates (`<tbody>`).
    TableBody(Vec<RowTemplate>),
    /// Named native interactive widget mount point (`<widget id="..." />`).
    Widget {
        /// Unique widget mount identifier (e.g. `"editor"`, `"color_grid"`).
        id: String,
    },
}

/// Vertical band within the root layout container.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionDef {
    /// Optional DOM identifier (`id="menu"`, `id="plugins"`, `id="gutter"`).
    pub id: Option<String>,
    /// Structural section kind.
    pub kind: SectionKind,
    /// Primary vertical height constraint (`height` or `flex`).
    pub height: SizeSpec,
    /// Optional minimum height in rows (`min-height="..."`).
    pub min_height: Option<u16>,
    /// Optional maximum height cap in normal state (`max-height="..."`).
    pub max_height: Option<SizeSpec>,
    /// Optional maximum height cap when expanded (`expanded-max-height="..."`).
    pub expanded_max_height: Option<SizeSpec>,
    /// Scrolling / carousel mode (`scroll="vertical|vertical-carousel|horizontal-carousel"`).
    pub scroll: ScrollMode,
    /// Optional explicit wrap-around navigation override (`wrap="true|false"`).
    /// Defaults to `true` for carousel modes and `false` for standard lists.
    pub wrap: Option<bool>,
    /// Optional per-item column width for horizontal carousels (`item-width="24"`).
    pub item_width: Option<u16>,
    /// Optional number of visible siblings on each side of the centered item
    /// in carousel modes (`visible-siblings="2"` or `siblings="2"`).
    pub visible_siblings: Option<usize>,
    /// Optional per-section border or edge divider (`border="theme|single|double|rounded|top|bottom|left|right|none"`).
    pub border: SectionBorder,
    /// Optional inner padding (`padding="top right bottom left"`).
    pub padding: Padding,
    /// Optional section-level horizontal alignment (`align="left|center|right|start|end"`).
    pub align: Option<Align>,
    /// Optional section-level vertical alignment (`valign="top|middle|bottom"`).
    pub valign: Option<bashmenu_core::VAlign>,
    /// Conditional visibility predicate (`data-if="has_plugins"`).
    pub data_if: Option<String>,
    /// Optional section-level theme color token.
    pub token: Option<String>,
    /// Optional background tint strength percentage (`0..=100`, from `tint="..."` or `tint-opacity="..."`).
    pub tint: Option<u8>,
    /// Optional background tint color token or literal (`tint-color="..."`). Defaults to `"background"`.
    pub tint_color: Option<String>,
    /// Resolved tint identifier (`id="..."` or fallback `"tint_N"`) when tint attributes are present.
    pub tint_id: Option<String>,
    /// Set when this section is the root wrapper of an injected `<object type="plugin" />` fragment.
    pub plugin_widget_id: Option<String>,
}

impl SectionDef {
    /// Returns `true` if this section or any nested child cell contains an
    /// `<object type="clock" />` widget.
    pub fn contains_clock_object(&self) -> bool {
        fn cell_has_clock(c: &CellDef) -> bool {
            c.slot.as_deref() == Some("clock")
                || c.children.iter().any(SectionDef::contains_clock_object)
        }
        match &self.kind {
            SectionKind::TableBody(rows) => rows.iter().any(|r| r.cells.iter().any(cell_has_clock)),
            SectionKind::Widget { id } => id == "clock",
        }
    }
    /// Returns `true` if any cell in this section contains nested child
    /// sections (e.g. `<td><table>...</table></td>`).
    pub fn has_nested_children(&self) -> bool {
        let SectionKind::TableBody(rows) = &self.kind else {
            return false;
        };
        rows.iter()
            .any(|row| row.cells.iter().any(|c| !c.children.is_empty()))
    }

    /// Recursively searches this section and any nested `cell.children` for a
    /// section with `id` matching `target` (case-insensitive).
    pub fn find_by_id(&self, target: &str) -> Option<&SectionDef> {
        if self
            .id
            .as_deref()
            .is_some_and(|sid| sid.eq_ignore_ascii_case(target))
        {
            return Some(self);
        }
        if let SectionKind::TableBody(rows) = &self.kind {
            for row in rows {
                for cell in &row.cells {
                    for child in &cell.children {
                        if let Some(found) = child.find_by_id(target) {
                            return Some(found);
                        }
                    }
                }
            }
        }
        None
    }

    /// Recursively returns `true` if any cell in this section (or any nested
    /// `cell.children`) declares `data-slot` matching `slot_name`.
    pub fn contains_slot(&self, slot_name: &str) -> bool {
        let SectionKind::TableBody(rows) = &self.kind else {
            return false;
        };
        rows.iter().any(|row| {
            row.cells.iter().any(|cell| {
                cell.slot
                    .as_deref()
                    .is_some_and(|s| s.eq_ignore_ascii_case(slot_name))
                    || cell.children.iter().any(|c| c.contains_slot(slot_name))
            })
        })
    }

    /// Returns the `<hr />` definition if this section is a standalone
    /// horizontal divider band (a `<tbody>` without `data-for` containing an `<hr />`).
    pub fn standalone_hr(&self) -> Option<&HrDef> {
        let SectionKind::TableBody(rows) = &self.kind else {
            return None;
        };
        let row = rows.first()?;
        if row.data_for.is_some() {
            return None;
        }
        row.cells.iter().find_map(|c| c.hr.as_ref())
    }
}

/// Root `<body>` container configuration and ordered vertical sections.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BodyDef {
    /// Optional explicit reading direction override (`dir="ltr"` / `"rtl"`).
    pub dir: Option<TextDir>,
    /// Outer window border mode (`border="theme|single|none"`).
    pub border: BorderSpec,
    /// Whether to draw the theme drop shadow (`shadow="theme|true|false"`).
    pub shadow: bool,
    /// Inner content padding inside the window border.
    pub padding: Padding,
    /// Optional maximum outer window width (`max-width="..."`).
    pub max_width: Option<u16>,
    /// Optional maximum outer window height (`max-height="..."`).
    pub max_height: Option<u16>,
    /// Horizontal placement when `max-width` is smaller than terminal width.
    pub align: Align,
    /// Optional vertical placement when `max-height` is smaller than terminal height.
    pub valign: Option<bashmenu_core::VAlign>,
    /// Optional title override (`title="{menu.title}"`).
    pub title: Option<String>,
    /// Optional background tint strength percentage (`0..=100`, from `tint="..."` or `tint-opacity="..."`).
    pub tint: Option<u8>,
    /// Optional background tint color token or literal (`tint-color="..."`). Defaults to `"background"`.
    pub tint_color: Option<String>,
    /// Resolved tint identifier (`"body"` when `<body>` has tint attributes).
    pub tint_id: Option<String>,
    /// Ordered vertical layout sections.
    pub sections: Vec<SectionDef>,
}

/// Metadata for an `<object type="clock" ... />` widget discovered in a [`LayoutTemplate`].
/// Placement of the optional `<object type="clock" />` label relative to the digits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClockLabelPos {
    /// Combined with the date line (`Sun, Dec 27, 2026 • Eastern (UTC-5)`),
    /// or alone underneath the digits when `date="false"`.
    #[default]
    Inline,
    /// Dedicated 1-row header above the clock digits.
    Top,
    /// Dedicated 1-row footer below the date line (or below the digits if `date="false"`).
    Bottom,
    /// Vertically centered to the left of the clock block.
    Left,
    /// Vertically centered to the right of the clock block.
    Right,
    /// Logical start side (`Left` in LTR, `Right` in RTL).
    Start,
    /// Logical end side (`Right` in LTR, `Left` in RTL).
    End,
}

impl ClockLabelPos {
    /// All canonical string values accepted by `label-pos="..."`.
    pub const ALL_NAMES: [&'static str; 7] =
        ["inline", "top", "bottom", "left", "right", "start", "end"];

    /// Parses a `label-pos` attribute value (case-insensitive).
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "inline" => Some(Self::Inline),
            "top" | "above" => Some(Self::Top),
            "bottom" | "below" => Some(Self::Bottom),
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            "start" => Some(Self::Start),
            "end" => Some(Self::End),
            _ => None,
        }
    }

    /// Returns the canonical lowercase name for this placement.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Inline => "inline",
            Self::Top => "top",
            Self::Bottom => "bottom",
            Self::Left => "left",
            Self::Right => "right",
            Self::Start => "start",
            Self::End => "end",
        }
    }
}

/// Controls whether a clock widget appends/derives a live timezone tag (`UTC±H`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClockShowTimezone {
    /// Automatically show timezone info when an explicit non-local `timezone="..."` is set.
    #[default]
    Auto,
    /// Always show timezone info (including for `local` clocks).
    True,
    /// Never append `(UTC±H)` or auto-derive a timezone label.
    False,
}

impl ClockShowTimezone {
    /// Parses a `show-timezone` attribute value (case-insensitive).
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "true" | "1" | "yes" => Some(Self::True),
            "false" | "0" | "no" => Some(Self::False),
            _ => None,
        }
    }

    /// Returns the canonical lowercase string (`"auto"`, `"true"`, `"false"`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::True => "true",
            Self::False => "false",
        }
    }
}

/// Metadata for a `<object type="clock" ... />` widget discovered in a [`LayoutTemplate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClockWidgetMeta {
    /// Resolved clock identifier (`id="..."` lowercased, or `"clock"` / `"clock_N"`).
    pub id: String,
    /// HTML default time format (`"12h"` or `"24h"`).
    pub default_format: String,
    /// HTML default seconds visibility (`true`/`false`).
    pub default_seconds: bool,
    /// HTML default colon blink (`true`/`false`).
    pub default_blink: bool,
    /// HTML default font style name (`"system"`, `"led"`, `"mini"`, etc.).
    pub default_font: String,
    /// HTML default date line visibility (`true`/`false`).
    pub default_date: bool,
    /// HTML default date line font (`"plain"` or a canonical `UnicodeFont` name).
    pub default_date_font: String,
    /// HTML default horizontal alignment (`"left"`, `"center"`, `"right"`).
    pub default_align: String,
    /// HTML default color token name (e.g., `"accent"`, `"title"`).
    pub default_color_token: String,
    /// HTML default timezone (`"local"`, `"UTC"`, `"UTC-5"`, `"America/New_York"`, etc.).
    pub default_timezone: Option<String>,
    /// HTML default custom label (`label="..."`), if specified.
    pub default_label: Option<String>,
    /// HTML default `show-timezone` mode (`"auto"`, `"true"`, `"false"`).
    pub default_show_timezone: String,
    /// HTML default `label-pos` placement (`"inline"`, `"top"`, `"bottom"`, `"left"`, `"right"`, `"start"`, `"end"`).
    pub default_label_pos: String,
}

/// Metadata for a tintable HTML region discovered in a [`LayoutTemplate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TintableRegionMeta {
    /// Resolved tint identifier (`id="..."` or fallback `"body"` / `"tint_1"`).
    pub id: String,
    /// HTML default opacity (`0..=100`, defaulting to `0` if only `tint-color` was set).
    pub default_opacity: u8,
    /// HTML default `tint-color` attribute, if specified.
    pub default_color: Option<String>,
}

/// Returns `true` when `attr` is a plugin variable validation metadata attribute
/// (`data-<name>-valid`, case-insensitive, with a non-empty `<name>`).
pub fn is_plugin_var_valid_attr(attr: &str) -> bool {
    let lower = attr.trim().to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("data-") {
        if let Some(name) = rest.strip_suffix("-valid") {
            return !name.is_empty();
        }
    }
    false
}

/// Metadata for an `<object type="plugin" ... />` fragment discovered in a [`LayoutTemplate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginWidgetMeta {
    /// Plugin identifier (`<div id="...">` or fallback folder name, e.g. `"otd"`).
    pub id: String,
    /// Plugin folder name from `name="..."` / `src="..."` (e.g. `"otd"`).
    pub name: String,
    /// Ordered attributes declared on the plugin fragment's root `<div>` wrapper (excluding `id`).
    pub attrs: Vec<(String, String)>,
    /// Script commands discovered inside `{plugin:...}` placeholders within the fragment.
    pub scripts: Vec<String>,
    /// Canonical directory containing the resolved plugin bundle (for safe `{plugin_dir}` expansion).
    pub plugin_dir: Option<std::path::PathBuf>,
}

/// Compiled, immutable HTML TUI layout template ready for per-frame binding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutTemplate {
    /// Logical template name (e.g. `"menu"`, `"menu-rtl"`).
    pub name: String,
    /// Optional `<html lang="...">` attribute.
    pub lang: Option<String>,
    /// Optional `<html dir="...">` reading direction override.
    pub dir: Option<TextDir>,
    /// Optional `<title>...</title>` expression.
    pub title: Option<String>,
    /// Root `<body>` definition and vertical sections.
    pub body: BodyDef,
    /// Discovered `<object type="plugin" ... />` fragments in document order.
    pub plugin_widgets: Vec<PluginWidgetMeta>,
}

impl LayoutTemplate {
    /// Returns all `<object type="plugin" ... />` fragments discovered in this layout.
    pub fn plugin_widgets(&self) -> &[PluginWidgetMeta] {
        &self.plugin_widgets
    }

    /// Collects `{plugin:...}` commands from all plugin fragments in this layout,
    /// resolving each plugin's `refresh` interval from `widget-plugins.<id>.refresh`
    /// -> `<div>` `refresh` attribute -> default `300` seconds, and collecting any
    /// `data-*` plugin variables (`theme override > <object> > <div>`, excluding `data-if`).
    pub fn plugin_commands(
        &self,
        theme_plugins: Option<
            &std::collections::BTreeMap<String, bashmenu_core::WidgetPluginConfig>,
        >,
    ) -> Vec<bashmenu_core::HtmlPluginCommand> {
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for pw in &self.plugin_widgets {
            let html_refresh = pw
                .attrs
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("refresh"))
                .and_then(|(_, v)| v.trim().parse::<u64>().ok());
            let theme_cfg = theme_plugins.and_then(|m| m.get(&pw.id.to_ascii_lowercase()));
            let theme_refresh = theme_cfg.and_then(|cfg| {
                cfg.attrs
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("refresh"))
                    .and_then(|(_, v)| v.trim().parse::<u64>().ok())
            });
            let refresh_secs = theme_refresh.or(html_refresh).unwrap_or(300);

            let mut vars = std::collections::BTreeMap::new();
            for (k, v) in &pw.attrs {
                let lower = k.trim().to_ascii_lowercase();
                if lower == "data-if" || is_plugin_var_valid_attr(&lower) {
                    continue;
                }
                if let Some(var_name) = lower.strip_prefix("data-") {
                    if !var_name.is_empty() {
                        vars.insert(var_name.to_string(), v.clone());
                    }
                }
            }
            if let Some(cfg) = theme_cfg {
                for (k, v) in &cfg.attrs {
                    let lower = k.trim().to_ascii_lowercase();
                    if lower == "data-if" || is_plugin_var_valid_attr(&lower) {
                        continue;
                    }
                    if let Some(var_name) = lower.strip_prefix("data-") {
                        if !var_name.is_empty() {
                            vars.insert(var_name.to_string(), v.clone());
                        }
                    }
                }
            }

            for script in &pw.scripts {
                let trimmed = script.trim();
                if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
                    out.push(bashmenu_core::HtmlPluginCommand {
                        script: trimmed.to_string(),
                        refresh_secs,
                        plugin_dir: pw.plugin_dir.clone(),
                        vars: vars.clone(),
                    });
                }
            }
        }
        out
    }

    /// Returns all tintable regions declared in this layout in document order,
    /// deduplicated by lowercase `id`.
    ///
    /// Plugin widget sections (`plugin_widget_id.is_some()`) are intentionally excluded
    /// so widget configuration stays separated under `Widgets:` rather than `Colors: -> Tinted:`.
    pub fn tintable_regions(&self) -> Vec<TintableRegionMeta> {
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut push = |id: Option<&str>, opacity: Option<u8>, color: Option<&str>| {
            let Some(raw) = id.map(str::trim).filter(|s| !s.is_empty()) else {
                return;
            };
            let key = raw.to_ascii_lowercase();
            if seen.insert(key.clone()) {
                out.push(TintableRegionMeta {
                    id: key,
                    default_opacity: opacity.unwrap_or(0).min(100),
                    default_color: color.map(str::to_string),
                });
            }
        };
        push(
            self.body.tint_id.as_deref(),
            self.body.tint,
            self.body.tint_color.as_deref(),
        );
        fn walk_sections<F: FnMut(Option<&str>, Option<u8>, Option<&str>)>(
            sections: &[SectionDef],
            push: &mut F,
        ) {
            for sec in sections {
                if sec.plugin_widget_id.is_some() {
                    continue;
                }
                push(sec.tint_id.as_deref(), sec.tint, sec.tint_color.as_deref());
                if let SectionKind::TableBody(rows) = &sec.kind {
                    for row in rows {
                        push(row.tint_id.as_deref(), row.tint, row.tint_color.as_deref());
                        for cell in &row.cells {
                            push(
                                cell.tint_id.as_deref(),
                                cell.tint,
                                cell.tint_color.as_deref(),
                            );
                            walk_sections(&cell.children, push);
                        }
                    }
                }
            }
        }
        walk_sections(&self.body.sections, &mut push);
        out
    }

    /// Returns metadata for all `<object type="clock" ... />` widgets declared in
    /// this layout, in document order.
    pub fn clock_widgets(&self) -> Vec<ClockWidgetMeta> {
        fn collect(sections: &[SectionDef], out: &mut Vec<ClockWidgetMeta>) {
            for sec in sections {
                if let SectionKind::TableBody(rows) = &sec.kind {
                    for row in rows {
                        for cell in &row.cells {
                            if cell.slot.as_deref() == Some("clock") {
                                let id = cell
                                    .clock_id
                                    .clone()
                                    .or_else(|| {
                                        cell.id
                                            .as_deref()
                                            .map(str::trim)
                                            .filter(|s| !s.is_empty())
                                            .map(str::to_ascii_lowercase)
                                    })
                                    .unwrap_or_else(|| "clock".to_string());
                                let default_format = cell
                                    .object_attrs
                                    .get("format")
                                    .map(|v| {
                                        if v.trim().eq_ignore_ascii_case("12h") {
                                            "12h".to_string()
                                        } else {
                                            "24h".to_string()
                                        }
                                    })
                                    .unwrap_or_else(|| "24h".to_string());
                                let default_seconds = cell
                                    .object_attrs
                                    .get("seconds")
                                    .map(|v| {
                                        !matches!(
                                            v.trim().to_ascii_lowercase().as_str(),
                                            "false" | "0" | "no"
                                        )
                                    })
                                    .unwrap_or(true);
                                let default_blink = cell
                                    .object_attrs
                                    .get("blink")
                                    .map(|v| {
                                        !matches!(
                                            v.trim().to_ascii_lowercase().as_str(),
                                            "false" | "0" | "no"
                                        )
                                    })
                                    .unwrap_or(true);
                                let default_font = cell
                                    .object_attrs
                                    .get("font")
                                    .or_else(|| cell.object_attrs.get("style"))
                                    .and_then(|v| crate::big_font::BigFontStyle::parse(v))
                                    .unwrap_or(crate::big_font::BigFontStyle::Led)
                                    .name()
                                    .to_string();
                                let default_date = cell
                                    .object_attrs
                                    .get("date")
                                    .map(|v| {
                                        matches!(
                                            v.trim().to_ascii_lowercase().as_str(),
                                            "true" | "1" | "yes"
                                        )
                                    })
                                    .unwrap_or(false);
                                let default_date_font = cell
                                    .object_attrs
                                    .get("date-font")
                                    .and_then(|s| crate::big_font::parse_clock_date_font(s))
                                    .flatten()
                                    .map(|uf| uf.name().to_string())
                                    .unwrap_or_else(|| "plain".to_string());
                                let default_align = match cell.align {
                                    Align::Center => "center",
                                    Align::Right | Align::End => "right",
                                    Align::Left | Align::Start => "left",
                                }
                                .to_string();
                                let default_color_token = cell
                                    .token
                                    .as_deref()
                                    .or(row.token.as_deref())
                                    .or(sec.token.as_deref())
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or("accent")
                                    .to_ascii_lowercase();
                                let default_timezone = cell
                                    .object_attrs
                                    .get("timezone")
                                    .map(|s| s.trim())
                                    .filter(|s| !s.is_empty())
                                    .map(str::to_string);
                                let default_label = cell
                                    .object_attrs
                                    .get("label")
                                    .map(|s| s.trim())
                                    .filter(|s| !s.is_empty())
                                    .map(str::to_string);
                                let default_show_timezone = cell
                                    .object_attrs
                                    .get("show-timezone")
                                    .and_then(|s| ClockShowTimezone::parse(s))
                                    .unwrap_or_default()
                                    .as_str()
                                    .to_string();
                                let default_label_pos = cell
                                    .object_attrs
                                    .get("label-pos")
                                    .and_then(|s| ClockLabelPos::parse(s))
                                    .unwrap_or_default()
                                    .as_str()
                                    .to_string();
                                out.push(ClockWidgetMeta {
                                    id,
                                    default_format,
                                    default_seconds,
                                    default_blink,
                                    default_font,
                                    default_date,
                                    default_date_font,
                                    default_align,
                                    default_color_token,
                                    default_timezone,
                                    default_label,
                                    default_show_timezone,
                                    default_label_pos,
                                });
                            }
                            collect(&cell.children, out);
                        }
                    }
                }
            }
        }
        let mut out = Vec::new();
        collect(&self.body.sections, &mut out);
        out
    }
}

/// Placement of the decoupled active-item `[...]` tag readout band
/// (`<tbody id="active_tag">`) relative to `<tbody id="menu">`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActiveTagPosition {
    /// No dedicated active-tag band declared.
    #[default]
    None,
    /// Declared above `<tbody id="menu">`.
    AboveMenu,
    /// Declared below `<tbody id="menu">`.
    BelowMenu,
}

/// Gutter arrangement derived from the HTML template's `<tbody>` sections.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GutterLayoutMode {
    /// Traditional split bottom gutter (`<tbody id="gutter">` sharing help and
    /// status side-by-side).
    #[default]
    SplitBottom,
    /// Full-width status gutter on top (`<tbody id="status">` before `#menu`)
    /// and full-width help gutter on bottom (`<tbody id="help">` after
    /// `#menu`).
    TopStatusBottomHelp,
}

impl LayoutTemplate {
    /// Resolves the effective reading direction (`body.dir` > `html.dir` >
    /// `locale_dir`).
    pub fn effective_dir(&self, locale_dir: TextDir) -> TextDir {
        self.body.dir.or(self.dir).unwrap_or(locale_dir)
    }

    /// Finds a section by its `id` attribute (case-insensitive), searching
    /// recursively through nested `<td>` child tables/sections.
    pub fn section_by_id(&self, id: &str) -> Option<&SectionDef> {
        self.body.sections.iter().find_map(|s| s.find_by_id(id))
    }

    /// Returns the pre-order document index of a section by its `id` attribute
    /// (case-insensitive), searching recursively through nested `<td>` children.
    pub fn section_index_by_id(&self, id: &str) -> Option<usize> {
        fn walk(sections: &[SectionDef], target: &str, counter: &mut usize) -> Option<usize> {
            for sec in sections {
                let idx = *counter;
                *counter += 1;
                if sec
                    .id
                    .as_deref()
                    .is_some_and(|sid| sid.eq_ignore_ascii_case(target))
                {
                    return Some(idx);
                }
                if let SectionKind::TableBody(rows) = &sec.kind {
                    for row in rows {
                        for cell in &row.cells {
                            if let Some(found) = walk(&cell.children, target, counter) {
                                return Some(found);
                            }
                        }
                    }
                }
            }
            None
        }
        let mut counter = 0usize;
        walk(&self.body.sections, id, &mut counter)
    }

    /// Returns `true` if any cell across all sections (including nested `<td>`
    /// children) declares `data-slot` matching `slot_name` (case-insensitive).
    pub fn has_slot(&self, slot_name: &str) -> bool {
        self.body
            .sections
            .iter()
            .any(|s| s.contains_slot(slot_name))
    }

    /// Returns `true` if the template declares a help gutter (`<tbody id="help">`
    /// or any cell with `data-slot="help"`).
    pub fn has_help_gutter(&self) -> bool {
        self.section_by_id("help").is_some() || self.has_slot("help")
    }

    /// Returns `true` if the template declares a status gutter
    /// (`<tbody id="status">` or any cell with `data-slot="status"`).
    pub fn has_status_gutter(&self) -> bool {
        self.section_by_id("status").is_some() || self.has_slot("status")
    }

    /// Returns `true` if the template declares a plugins section
    /// (`<tbody id="plugins">` or any cell with `data-slot="plugin_row"`).
    pub fn has_plugins_section(&self) -> bool {
        self.section_by_id("plugins").is_some() || self.has_slot("plugin_row")
    }

    /// Returns `true` if this layout declares at least one `<object type="clock" />`.
    pub fn has_clock_object(&self) -> bool {
        self.has_slot("clock")
            || self
                .body
                .sections
                .iter()
                .any(SectionDef::contains_clock_object)
    }

    /// Returns `true` if this layout declares at least one `<object type="spinner" />`.
    pub fn has_spinner_object(&self) -> bool {
        self.has_slot("spinner")
    }

    /// Returns the ordered list of menu item slots declared in `<tbody id="menu">`
    /// (`indicator`, `icon`, `shortcut`, `label`, `tag`) in exact HTML document order.
    ///
    /// Defaults to `[Indicator, Icon, Shortcut, Label, Tag]` when no explicit
    /// `data-slot` cells are present.
    pub fn menu_slot_order(&self) -> Vec<MenuSlotKind> {
        let default_order = vec![
            MenuSlotKind::Indicator,
            MenuSlotKind::Icon,
            MenuSlotKind::Shortcut,
            MenuSlotKind::Label,
            MenuSlotKind::Tag,
        ];
        let Some(menu_sec) = self.section_by_id("menu") else {
            return default_order;
        };
        let SectionKind::TableBody(rows) = &menu_sec.kind else {
            return default_order;
        };
        let item_row = rows.iter().find(|r| {
            r.data_for
                .as_deref()
                .is_some_and(|f| f.eq_ignore_ascii_case("item"))
                && r.data_when
                    .as_deref()
                    .is_none_or(|w| w.eq_ignore_ascii_case("item"))
        });
        let Some(row) = item_row else {
            return default_order;
        };
        if !row.cells.iter().any(|c| c.slot.is_some()) {
            return default_order;
        }
        let mut order = Vec::new();
        for cell in &row.cells {
            let Some(slot_name) = cell.slot.as_deref() else {
                continue;
            };
            let kind = match slot_name.trim().to_ascii_lowercase().as_str() {
                "indicator" => MenuSlotKind::Indicator,
                "icon" => MenuSlotKind::Icon,
                "shortcut" => MenuSlotKind::Shortcut,
                "label" => MenuSlotKind::Label,
                "tag" => MenuSlotKind::Tag,
                _ => continue,
            };
            if !order.contains(&kind) {
                order.push(kind);
            }
        }
        order
    }

    /// Returns `true` if the `<tbody id="menu">` item template declares a cell
    /// with `data-slot` matching `slot_name` (e.g. `indicator`, `icon`,
    /// `shortcut`, `label`, `tag`).
    ///
    /// Defaults to `true` when the template has no `<tbody id="menu">` item row
    /// with explicit `data-slot` cells (such as `<widget>` mount layouts).
    pub fn has_menu_slot(&self, slot_name: &str) -> bool {
        let Some(menu_sec) = self.section_by_id("menu") else {
            return true;
        };
        let SectionKind::TableBody(rows) = &menu_sec.kind else {
            return true;
        };
        let item_row = rows.iter().find(|r| {
            r.data_for
                .as_deref()
                .is_some_and(|f| f.eq_ignore_ascii_case("item"))
                && r.data_when
                    .as_deref()
                    .is_none_or(|w| w.eq_ignore_ascii_case("item"))
        });
        let Some(row) = item_row else {
            return true;
        };
        if !row.cells.iter().any(|c| c.slot.is_some()) {
            return true;
        }
        row.cells.iter().any(|c| {
            c.slot
                .as_deref()
                .is_some_and(|s| s.eq_ignore_ascii_case(slot_name))
        })
    }

    /// Determines the gutter arrangement declared by this template.
    pub fn gutter_mode(&self) -> GutterLayoutMode {
        let status_idx = self.section_index_by_id("status");
        let menu_idx = self.section_index_by_id("menu");
        if let (Some(s_idx), Some(m_idx)) = (status_idx, menu_idx) {
            if s_idx < m_idx {
                return GutterLayoutMode::TopStatusBottomHelp;
            }
        }
        GutterLayoutMode::SplitBottom
    }

    /// Returns the scrolling/carousel mode declared on `<tbody id="menu">`.
    pub fn menu_scroll_mode(&self) -> ScrollMode {
        self.section_by_id("menu")
            .map(|s| s.scroll)
            .unwrap_or(ScrollMode::Vertical)
    }

    /// Returns whether navigation should wrap continuously across the first
    /// and last selectable items.
    ///
    /// Defaults to `true` for carousel modes and `false` for standard lists,
    /// unless explicitly overridden via `wrap="true|false"` on `<tbody id="menu">`.
    pub fn menu_wrap(&self) -> bool {
        let Some(sec) = self.section_by_id("menu") else {
            return false;
        };
        sec.wrap.unwrap_or_else(|| sec.scroll.is_carousel())
    }

    /// Returns the target slot width (in columns) for horizontal carousel items
    /// (`item-width="..."`, minimum 6, default 24).
    pub fn menu_item_width(&self) -> u16 {
        self.section_by_id("menu")
            .and_then(|s| s.item_width)
            .filter(|&w| w >= 6)
            .unwrap_or(24)
    }

    /// Returns the optional cap on visible siblings on each side of the
    /// centered carousel item (`visible-siblings="..."` / `siblings="..."`).
    ///
    /// When `None`, the carousel auto-fills as many siblings as fit in the viewport.
    pub fn menu_visible_siblings(&self) -> Option<usize> {
        self.section_by_id("menu").and_then(|s| s.visible_siblings)
    }

    /// Returns whether `<tbody id="active_tag">` is declared above or below
    /// `<tbody id="menu">`.
    pub fn active_tag_position(&self) -> ActiveTagPosition {
        let Some(tag_idx) = self.section_index_by_id("active_tag") else {
            return ActiveTagPosition::None;
        };
        let Some(menu_idx) = self.section_index_by_id("menu") else {
            return ActiveTagPosition::BelowMenu;
        };
        if tag_idx < menu_idx {
            ActiveTagPosition::AboveMenu
        } else {
            ActiveTagPosition::BelowMenu
        }
    }

    /// Returns `(token, align)` styling metadata for `<tbody id="active_tag">`.
    ///
    /// Defaults to `(Some("accent"), Align::Center)` when not explicitly set.
    pub fn active_tag_style_meta(&self) -> (Option<&str>, Align) {
        let Some(sec) = self.section_by_id("active_tag") else {
            return (Some("accent"), Align::Center);
        };
        if let SectionKind::TableBody(rows) = &sec.kind {
            if let Some(cell) = rows.first().and_then(|r| r.cells.first()) {
                let token = cell
                    .token
                    .as_deref()
                    .or(sec.token.as_deref())
                    .or(Some("accent"));
                let align = if cell.align_explicit {
                    cell.align
                } else {
                    sec.align.unwrap_or(cell.align)
                };
                return (token, align);
            }
        }
        (
            sec.token.as_deref().or(Some("accent")),
            sec.align.unwrap_or(Align::Center),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_commands_collects_data_vars_with_theme_override_and_skips_data_if() {
        let tpl = LayoutTemplate {
            name: "test".to_string(),
            lang: None,
            dir: None,
            title: None,
            body: BodyDef::default(),
            plugin_widgets: vec![PluginWidgetMeta {
                id: "top-procs".to_string(),
                name: "top-procs".to_string(),
                attrs: vec![
                    ("refresh".to_string(), "10".to_string()),
                    ("data-limit".to_string(), "4".to_string()),
                    ("data-limit-valid".to_string(), "1..20".to_string()),
                    ("data-sort".to_string(), "cpu".to_string()),
                    ("data-sort-valid".to_string(), "cpu,mem".to_string()),
                    ("data-if".to_string(), "always".to_string()),
                ],
                scripts: vec![
                    "{plugin_dir:top-procs}/top-procs.sh --limit {var:limit} --sort {var:sort}"
                        .to_string(),
                ],
                plugin_dir: None,
            }],
        };

        let mut theme_plugins = std::collections::BTreeMap::new();
        let mut override_attrs = std::collections::BTreeMap::new();
        override_attrs.insert("data-limit".to_string(), "8".to_string());
        override_attrs.insert("data-if".to_string(), "ignored".to_string());
        theme_plugins.insert(
            "top-procs".to_string(),
            bashmenu_core::WidgetPluginConfig {
                attrs: override_attrs,
            },
        );

        let cmds = tpl.plugin_commands(Some(&theme_plugins));
        assert_eq!(cmds.len(), 1);
        assert_eq!(cmds[0].refresh_secs, 10);
        assert_eq!(cmds[0].vars.get("limit").map(String::as_str), Some("8"));
        assert_eq!(cmds[0].vars.get("sort").map(String::as_str), Some("cpu"));
        assert!(!cmds[0].vars.contains_key("if"));
        assert!(!cmds[0].vars.contains_key("limit-valid"));
        assert!(!cmds[0].vars.contains_key("sort-valid"));
    }
}

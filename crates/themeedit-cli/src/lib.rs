//! Library module for ThemeEdit core state, actions, and theme manipulation.

pub mod preview;
pub use preview::{
    build_menu_preview_view, extract_preview_cell_color, extract_preview_color_at,
    format_color_code, hit_test_menu_preview, hit_test_menu_preview_ex, hit_test_syntax_preview,
    menu_preview_canvas, preview_tab_bar_layout, render_preview_pane,
    render_preview_pane_with_base, render_preview_pane_with_chrome,
    render_preview_pane_with_layout, render_preview_pane_with_layouts, syntax_preview_token_spans,
    theme_editor_preview_layout, theme_editor_preview_layout_with_template, toast_preview_boxes,
    FauxTabSpan, MenuPreviewGeometry, MenuPreviewHit, PreviewLayouts, PreviewTabSpan,
    ThemeEditorPreviewLayout, SYNTAX_PREVIEW_ROWS, THEME_EDITOR_SAMPLE_NAME,
};

use anyhow::Result;
use bashmenu_core::{
    default_activity_overrides_map, is_scalar_color_token, load_themes, save_themes,
    BackgroundType, DividerConfig, GradientConfig, MarqueeConfig, Theme, ThemeCollection,
    ToastStyle, WallpaperSetting, WindowBorders,
};
use bashmenu_tui::{is_inherited_color_value, ResolvedThemeStyles, TextInput, ThemeActivity};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Widget};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use unicode_width::UnicodeWidthStr;

/// Category grouping for theme attributes in the editor sidebar tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TokenCategory {
    /// Global theme metadata, wallpaper, and marquee settings
    Theme,
    /// Declarative HTML layout templates for programs and modals
    Layouts,
    /// Auto-detected HTML widget settings (e.g. `<object type="clock" />`)
    Widgets,
    /// Color token palette mappings
    Colors,
    /// Box drawing and window frame border glyphs
    Borders,
}

impl TokenCategory {
    /// Array containing all five category variants.
    pub const ALL: [TokenCategory; 5] = [
        TokenCategory::Theme,
        TokenCategory::Layouts,
        TokenCategory::Widgets,
        TokenCategory::Colors,
        TokenCategory::Borders,
    ];

    /// Display header label for this category.
    pub fn label(self) -> &'static str {
        match self {
            TokenCategory::Theme => "Theme:",
            TokenCategory::Layouts => "Layouts:",
            TokenCategory::Widgets => "Widgets:",
            TokenCategory::Colors => "Colors:",
            TokenCategory::Borders => "Borders:",
        }
    }
}

/// Represents a row in the theme editor's sidebar hierarchy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeRow {
    /// Category header row (expandable/collapsible)
    Category(TokenCategory),
    /// Collapsible `Tinted` sub-group header under `Colors:`
    TintGroup,
    /// Collapsible `<clock-id>` sub-group header under `Widgets:` (index into `clock_widgets`)
    ClockGroup(usize),
    /// Collapsible `<plugin-id>` sub-group header under `Widgets:` (index into `plugin_widgets`)
    PluginGroup(usize),
    /// Non-selectable visual divider separating `Tinted` items from regular `Colors:`
    Divider,
    /// Individual token item row referencing an index in `tokens`
    Token(usize),
}

/// The specific theme token or attribute being edited.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    /// Color palette token name (e.g., "background", "text", "highlight")
    Color(String),
    /// Border glyph field name (e.g., "border_horizontal", "border_top_left")
    Border(String),
    /// HTML layout template name associated with this theme (e.g., `"menu"`, `"menu-centered"`)
    Layout,
    /// Active selection indicator symbol
    Indicator,
    /// Optional HTML note layout template name associated with this theme (`note_layout: ...`)
    NoteLayout,
    /// Optional HTML `menuedit` layout template name (`menuedit_layout: ...`)
    MenuEditLayout,
    /// Optional HTML `shortcutedit` layout template name (`shortcutedit_layout: ...`)
    ShortcutEditLayout,
    /// Optional HTML `bashedit` layout template name (`bashedit_layout: ...`)
    BashEditLayout,
    /// Optional HTML `themeedit` layout template name (`themeedit_layout: ...`)
    ThemeEditLayout,
    /// Optional HTML modal layout template name (`modal_layout`, `modal-filepicker`, etc.)
    ModalLayout(bashmenu_tui::ModalLayoutKind),
    /// Default menu item icon glyph definition (e.g., "{nf:>:#f105}")
    DefaultIcon,
    /// Per-theme status gutter template (e.g., "| Theme: {theme} | {user} | ...")
    StatusGutter,
    /// Whether menu selection indicators are displayed by default for this theme
    DisplayIndicators,
    /// Whether menu item icons are displayed by default for this theme
    DisplayIcons,
    /// Whether menu hotkey shortcuts are displayed by default for this theme
    DisplayShortcuts,
    /// Whether menu dividers are displayed by default for this theme
    DisplayDividers,
    /// Whether HTML section `tint` overlays also cover section border glyphs (defaults to `true`)
    TintBorders,
    /// Per-ID tint opacity percentage (`0..=100`) under `Colors -> Tinted`
    TintOpacity(String),
    /// Per-ID tint color under `Colors -> Tinted`
    TintColor(String),
    /// Per-ID `tint_borders` override (`Auto`/`On`/`Off`) under `Colors -> Tinted`
    TintBordersFor(String),
    /// Per-theme `<object type="clock" />` attribute override under `Widgets -> <clock-id>`
    WidgetClockAttr {
        /// Clock identifier (`<object id="...">` lowercased, or `"clock"`).
        clock_id: String,
        /// Attribute name (`format`, `seconds`, `blink`, `font`, `date`, `align`, `color-token`, `timezone`).
        attr: String,
    },
    /// Per-theme `<object type="plugin" />` attribute override under `Widgets -> <plugin-id>`
    WidgetPluginAttr {
        /// Plugin identifier (`<div id="...">` lowercase).
        plugin_id: String,
        /// Attribute name declared on the plugin `<div>` wrapper (e.g. `height`, `tint`, `token`, `refresh`).
        attr: String,
    },
    /// Section divider rule character
    DividerChar,
    /// Section divider rule length expression
    DividerLength,
    /// Horizontal marquee ticker scroll delimiter character
    MarqueeChar,
    /// Marquee scroll repeat gap in spaces
    MarqueeGap,
    /// Visual layout style for toast notifications ("Bar" or "Framed")
    ToastStyle,
    /// Toast notification vertical indicator glyph
    ToastChar,
    /// Primary background type ("Solid", "Image", or "Gradient")
    BackgroundType,
    /// Background renderer preference ("Full Pixel" or "ANSI")
    WallpaperRenderer,
    /// Background wallpaper image path
    WallpaperImage,
    /// Background wallpaper opacity factor
    WallpaperOpacity,
    /// Background wallpaper scaling algorithm
    WallpaperScaling,
    /// Background wallpaper rendering mode
    WallpaperMode,
    /// Background wallpaper color clustering distance
    WallpaperClustering,
    /// Background wallpaper palette color quantization step
    WallpaperQuantization,
    /// Text-mode fallback for non-Kitty / non-framebuffer terminals
    WallpaperFallback,
    /// Two-color gradient start color
    GradientStart,
    /// Two-color gradient end color
    GradientEnd,
    /// Two-color gradient direction (vertical, horizontal, diagonal, radial)
    GradientDirection,
    /// Two-color gradient style (smooth, dither, halftone, scanlines)
    GradientStyle,
}

/// An individual editable theme token entry in the sidebar.
#[derive(Debug, Clone)]
pub struct TokenItem {
    /// Display label in the tree list
    pub label: String,
    /// Classification kind of the token
    pub kind: TokenKind,
}

impl TokenItem {
    /// Returns the category under which this token is grouped.
    pub fn category(&self) -> TokenCategory {
        match &self.kind {
            TokenKind::Color(_)
            | TokenKind::TintOpacity(_)
            | TokenKind::TintColor(_)
            | TokenKind::TintBordersFor(_) => TokenCategory::Colors,
            TokenKind::WidgetClockAttr { .. } | TokenKind::WidgetPluginAttr { .. } => {
                TokenCategory::Widgets
            }
            TokenKind::Border(_) => TokenCategory::Borders,
            TokenKind::Layout
            | TokenKind::NoteLayout
            | TokenKind::MenuEditLayout
            | TokenKind::ShortcutEditLayout
            | TokenKind::BashEditLayout
            | TokenKind::ThemeEditLayout
            | TokenKind::ModalLayout(_) => TokenCategory::Layouts,
            TokenKind::BackgroundType
            | TokenKind::WallpaperRenderer
            | TokenKind::WallpaperImage
            | TokenKind::WallpaperOpacity
            | TokenKind::WallpaperScaling
            | TokenKind::WallpaperMode
            | TokenKind::WallpaperClustering
            | TokenKind::WallpaperQuantization
            | TokenKind::WallpaperFallback
            | TokenKind::GradientStart
            | TokenKind::GradientEnd
            | TokenKind::GradientDirection
            | TokenKind::GradientStyle
            | TokenKind::Indicator
            | TokenKind::DefaultIcon
            | TokenKind::StatusGutter
            | TokenKind::DisplayIndicators
            | TokenKind::DisplayIcons
            | TokenKind::DisplayShortcuts
            | TokenKind::DisplayDividers
            | TokenKind::TintBorders
            | TokenKind::DividerChar
            | TokenKind::DividerLength
            | TokenKind::MarqueeChar
            | TokenKind::MarqueeGap
            | TokenKind::ToastStyle
            | TokenKind::ToastChar => TokenCategory::Theme,
        }
    }

    /// Returns `true` if this token belongs to the collapsible `Colors -> Tinted` sub-group.
    pub fn is_tinted_group(&self) -> bool {
        matches!(
            self.kind,
            TokenKind::TintOpacity(_) | TokenKind::TintColor(_) | TokenKind::TintBordersFor(_)
        )
    }

    /// Returns `true` if this token edits a percentage tint opacity (`Colors -> Tinted` or `Widgets -> tint`).
    pub fn is_tint_opacity_stepper(&self) -> bool {
        match &self.kind {
            TokenKind::TintOpacity(_) => true,
            TokenKind::WidgetPluginAttr { attr, .. } => {
                let norm = attr.trim();
                norm.eq_ignore_ascii_case("tint") || norm.eq_ignore_ascii_case("tint-opacity")
            }
            _ => false,
        }
    }
}

/// Validation and UI-control constraint parsed from a `data-<name>-valid="..."` attribute.
///
/// Supported formats:
/// - **Choice list** (Radio modal): `"cpu,mem"` or `"cpu:CPU %,mem:Memory %"`
/// - **Integer range** (stepper + validated input): `"1..20"` or `"5..60:5"`
/// - **Float range** (stepper + validated input): `"0.0..1.0"` or `"0.0..1.0:0.25"`
#[derive(Debug, Clone, PartialEq)]
pub enum PluginVarConstraint {
    /// Enumerated radio choices as `(value, display_label)` pairs.
    Choices(Vec<(String, String)>),
    /// Inclusive integer range with step size (`step >= 1`).
    IntRange {
        /// Inclusive lower bound
        min: i64,
        /// Inclusive upper bound
        max: i64,
        /// Step increment for `[-]` / `[+]` controls
        step: i64,
    },
    /// Inclusive floating-point range with step size and display precision.
    FloatRange {
        /// Inclusive lower bound
        min: f64,
        /// Inclusive upper bound
        max: f64,
        /// Step increment for `[-]` / `[+]` controls
        step: f64,
        /// Fractional digits to display when formatting stepped/validated values
        decimals: usize,
    },
}

impl PluginVarConstraint {
    /// Parses a `data-<name>-valid` specification string into a [`PluginVarConstraint`].
    /// Returns `None` if the specification is empty or malformed.
    pub fn parse(spec: &str) -> Option<Self> {
        let trimmed = spec.trim();
        if trimmed.is_empty() {
            return None;
        }

        if let Some((min_raw, rest_raw)) = trimmed.split_once("..") {
            let min_s = min_raw.trim();
            let (max_s, step_opt) = match rest_raw.split_once(':') {
                Some((m, s)) => (m.trim(), Some(s.trim())),
                None => (rest_raw.trim(), None),
            };
            if min_s.is_empty() || max_s.is_empty() {
                return None;
            }
            let is_float = min_s.contains('.')
                || max_s.contains('.')
                || step_opt.is_some_and(|s| s.contains('.'));
            if is_float {
                let min: f64 = min_s.parse().ok()?;
                let max: f64 = max_s.parse().ok()?;
                if !min.is_finite() || !max.is_finite() || min > max {
                    return None;
                }
                let frac_len = |s: &str| s.split_once('.').map(|(_, f)| f.len()).unwrap_or(0);
                let inferred_dec = frac_len(min_s)
                    .max(frac_len(max_s))
                    .max(step_opt.map(frac_len).unwrap_or(0))
                    .clamp(1, 6);
                let step = match step_opt {
                    Some(s) => {
                        let parsed: f64 = s.parse().ok()?;
                        if !parsed.is_finite() || parsed <= 0.0 {
                            return None;
                        }
                        parsed
                    }
                    None => 10f64.powi(-(inferred_dec as i32)),
                };
                return Some(Self::FloatRange {
                    min,
                    max,
                    step,
                    decimals: inferred_dec,
                });
            } else {
                let min: i64 = min_s.parse().ok()?;
                let max: i64 = max_s.parse().ok()?;
                if min > max {
                    return None;
                }
                let step = match step_opt {
                    Some(s) => {
                        let parsed: i64 = s.parse().ok()?;
                        if parsed <= 0 {
                            return None;
                        }
                        parsed
                    }
                    None => 1,
                };
                return Some(Self::IntRange { min, max, step });
            }
        }

        let mut choices = Vec::new();
        for part in trimmed.split(',') {
            let item = part.trim();
            if item.is_empty() {
                continue;
            }
            let (val, label) = match item.split_once(':') {
                Some((v, l)) => {
                    let v = v.trim();
                    let l = l.trim();
                    if v.is_empty() {
                        continue;
                    }
                    (
                        v.to_string(),
                        if l.is_empty() {
                            v.to_string()
                        } else {
                            l.to_string()
                        },
                    )
                }
                None => (item.to_string(), item.to_string()),
            };
            if !choices
                .iter()
                .any(|(existing, _): &(String, String)| existing == &val)
            {
                choices.push((val, label));
            }
        }
        if choices.is_empty() {
            None
        } else {
            Some(Self::Choices(choices))
        }
    }

    /// Validates a user-entered string against this constraint, returning the canonical
    /// formatted value on success or a human-readable error message on failure.
    pub fn validate(&self, input: &str) -> Result<String, String> {
        let trimmed = input.trim();
        match self {
            Self::Choices(opts) => {
                if let Some((canonical, _)) =
                    opts.iter().find(|(v, _)| v.eq_ignore_ascii_case(trimmed))
                {
                    Ok(canonical.clone())
                } else {
                    let list = opts
                        .iter()
                        .map(|(v, _)| v.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    Err(format!("Must be one of: {list}"))
                }
            }
            Self::IntRange { min, max, .. } => match trimmed.parse::<i64>() {
                Ok(v) if (*min..=*max).contains(&v) => Ok(v.to_string()),
                _ => Err(format!("Must be an integer between {min} and {max}")),
            },
            Self::FloatRange {
                min, max, decimals, ..
            } => match trimmed.parse::<f64>() {
                Ok(v) if v.is_finite() && v >= *min - 1e-9 && v <= *max + 1e-9 => {
                    let mut clamped = v.clamp(*min, *max);
                    if clamped == 0.0 {
                        clamped = 0.0; // avoid "-0.0"
                    }
                    Ok(format!("{clamped:.decimals$}"))
                }
                _ => Err(format!(
                    "Must be a number between {min:.decimals$} and {max:.decimals$}"
                )),
            },
        }
    }

    /// Steps `current` by one increment (`direction > 0` up, `direction < 0` down).
    pub fn step_value(&self, current: &str, direction: i8) -> String {
        let trimmed = current.trim();
        match self {
            Self::Choices(opts) => {
                if opts.is_empty() {
                    return trimmed.to_string();
                }
                let cur_idx = opts
                    .iter()
                    .position(|(v, _)| v.eq_ignore_ascii_case(trimmed))
                    .unwrap_or(0);
                let next_idx = if direction >= 0 {
                    (cur_idx + 1) % opts.len()
                } else {
                    (cur_idx + opts.len() - 1) % opts.len()
                };
                opts[next_idx].0.clone()
            }
            Self::IntRange { min, max, step } => {
                let cur = trimmed.parse::<i64>().unwrap_or(*min);
                let next = if direction >= 0 {
                    cur.saturating_add(*step)
                } else {
                    cur.saturating_sub(*step)
                };
                next.clamp(*min, *max).to_string()
            }
            Self::FloatRange {
                min,
                max,
                step,
                decimals,
            } => {
                let cur = trimmed
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite())
                    .unwrap_or(*min);
                let delta = if direction >= 0 { *step } else { -*step };
                let mut next = (cur + delta).clamp(*min, *max);
                if next.abs() < 1e-12 {
                    next = 0.0;
                }
                format!("{next:.decimals$}")
            }
        }
    }

    /// Short human-readable range or choice hint for modal prompts.
    pub fn hint(&self) -> String {
        match self {
            Self::Choices(opts) => opts
                .iter()
                .map(|(v, _)| v.as_str())
                .collect::<Vec<_>>()
                .join(", "),
            Self::IntRange { min, max, .. } => format!("{min}..{max}"),
            Self::FloatRange {
                min, max, decimals, ..
            } => format!("{min:.decimals$}..{max:.decimals$}"),
        }
    }
}

/// Returns a user-facing label for a `<div ...>` plugin attribute in ThemeEdit.
///
/// Strips the `data-` prefix from custom plugin variable attributes (e.g. `data-limit` -> `limit`),
/// while preserving `data-if` and standard layout/style attributes verbatim.
pub fn plugin_attr_display_label(attr: &str) -> String {
    let trimmed = attr.trim();
    if trimmed.eq_ignore_ascii_case("data-if") {
        return trimmed.to_string();
    }
    if trimmed.len() > 5
        && trimmed
            .get(..5)
            .is_some_and(|p| p.eq_ignore_ascii_case("data-"))
    {
        if let Some(rest) = trimmed.get(5..) {
            if !rest.is_empty() {
                return rest.to_string();
            }
        }
    }
    trimmed.to_string()
}

/// Active preview mode displaying different BashMenu screens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PreviewMode {
    /// Main menu interactive preview (edits base theme palette)
    #[default]
    Menu,
    /// Text editor (`bashedit`) preview
    TextEditor,
    /// Modal dialogs and alert popups preview
    Modals,
    /// Visual menu hierarchy editor (`menuedit`) preview
    MenuEditor,
    /// Toast notification popups preview
    Toast,
    /// Visual theme editor (`themeedit`) preview
    ThemeEditor,
    /// Shortcuts editor (`shortcutedit`) preview
    ShortcutEditor,
    /// Syntax highlighting (`bashedit` & `bmpager`) preview
    Syntax,
}

impl PreviewMode {
    /// Ordered list of all eight preview tabs (`1` through `8`).
    pub const ALL: [PreviewMode; 8] = [
        PreviewMode::Menu,
        PreviewMode::TextEditor,
        PreviewMode::Modals,
        PreviewMode::MenuEditor,
        PreviewMode::Toast,
        PreviewMode::ThemeEditor,
        PreviewMode::ShortcutEditor,
        PreviewMode::Syntax,
    ];

    /// Cycles to the next preview mode screen.
    pub fn next(self) -> Self {
        match self {
            PreviewMode::Menu => PreviewMode::TextEditor,
            PreviewMode::TextEditor => PreviewMode::Modals,
            PreviewMode::Modals => PreviewMode::MenuEditor,
            PreviewMode::MenuEditor => PreviewMode::Toast,
            PreviewMode::Toast => PreviewMode::ThemeEditor,
            PreviewMode::ThemeEditor => PreviewMode::ShortcutEditor,
            PreviewMode::ShortcutEditor => PreviewMode::Syntax,
            PreviewMode::Syntax => PreviewMode::Menu,
        }
    }

    /// Cycles to the previous preview mode screen (`Shift+Tab`).
    pub fn prev(self) -> Self {
        match self {
            PreviewMode::Menu => PreviewMode::Syntax,
            PreviewMode::TextEditor => PreviewMode::Menu,
            PreviewMode::Modals => PreviewMode::TextEditor,
            PreviewMode::MenuEditor => PreviewMode::Modals,
            PreviewMode::Toast => PreviewMode::MenuEditor,
            PreviewMode::ThemeEditor => PreviewMode::Toast,
            PreviewMode::ShortcutEditor => PreviewMode::ThemeEditor,
            PreviewMode::Syntax => PreviewMode::ShortcutEditor,
        }
    }

    /// Returns the `ThemeActivity` associated with this preview tab.
    pub fn activity(self) -> ThemeActivity {
        match self {
            PreviewMode::Menu => ThemeActivity::MainMenu,
            PreviewMode::TextEditor => ThemeActivity::BashEdit,
            PreviewMode::Modals => ThemeActivity::Modals,
            PreviewMode::MenuEditor => ThemeActivity::MenuEdit,
            PreviewMode::Toast => ThemeActivity::Toasts,
            PreviewMode::ThemeEditor => ThemeActivity::ThemeEdit,
            PreviewMode::ShortcutEditor => ThemeActivity::ShortcutEdit,
            PreviewMode::Syntax => ThemeActivity::Syntax,
        }
    }

    /// Title string of the current preview screen mode.
    pub fn title(self) -> &'static str {
        match self {
            PreviewMode::Menu => "Main Menu",
            PreviewMode::TextEditor => "Text Editor",
            PreviewMode::Modals => "Popup Windows / Modals",
            PreviewMode::MenuEditor => "Visual Menu Editor",
            PreviewMode::Toast => "Toast Notifications",
            PreviewMode::ThemeEditor => "Theme Editor",
            PreviewMode::ShortcutEditor => "Shortcuts Editor",
            PreviewMode::Syntax => "Syntax Highlighting",
        }
    }

    /// Compact numbered tab label for the preview pane header bar.
    pub fn tab_label(self) -> &'static str {
        match self {
            PreviewMode::Menu => "1:Menu",
            PreviewMode::TextEditor => "2:Editor",
            PreviewMode::Modals => "3:Modals",
            PreviewMode::MenuEditor => "4:MenuEdit",
            PreviewMode::Toast => "5:Toasts",
            PreviewMode::ThemeEditor => "6:ThemeEdit",
            PreviewMode::ShortcutEditor => "7:Shortcuts",
            PreviewMode::Syntax => "8:Syntax",
        }
    }

    /// Ultra-compact numbered label used on narrow split panes.
    pub fn short_label(self) -> &'static str {
        match self {
            PreviewMode::Menu => "1:Menu",
            PreviewMode::TextEditor => "2:Edit",
            PreviewMode::Modals => "3:Mod",
            PreviewMode::MenuEditor => "4:MEd",
            PreviewMode::Toast => "5:Tst",
            PreviewMode::ThemeEditor => "6:Thm",
            PreviewMode::ShortcutEditor => "7:Keys",
            PreviewMode::Syntax => "8:Syn",
        }
    }
}

/// Interactive state for the `themeedit` TUI.
pub struct ThemeEditorState {
    /// All loaded themes mapped by theme name
    pub themes: ThemeCollection,
    /// File path to `bashmenu.themes`
    pub themes_path: PathBuf,
    /// Name of currently active theme
    pub current_name: String,
    /// Active theme definition schema
    pub current_theme: Theme,
    /// Dirty flag indicating unsaved modifications
    pub is_modified: bool,
    /// List of all discoverable token items
    pub tokens: Vec<TokenItem>,
    /// Currently highlighted token index
    pub selected_idx: usize,
    /// Currently highlighted visual tree row index
    pub selected_row: usize,
    /// Set of expanded sidebar categories
    pub expanded_categories: HashSet<TokenCategory>,
    /// Whether the `Colors -> Tinted` sub-group is expanded
    pub tinted_expanded: bool,
    /// Layout default `(opacity, tint_color)` per tintable HTML `id`
    pub tint_layout_defaults: HashMap<String, (u8, Option<String>)>,
    /// Discovered `<object type="clock" />` widgets from the active menu layout
    pub clock_widgets: Vec<bashmenu_tui::ClockWidgetMeta>,
    /// Set of expanded clock widget IDs under `Widgets:`
    pub expanded_clocks: HashSet<String>,
    /// Discovered `<object type="plugin" />` fragments from the active menu layout
    pub plugin_widgets: Vec<bashmenu_tui::PluginWidgetMeta>,
    /// Set of expanded plugin widget IDs under `Widgets:`
    pub expanded_plugins: HashSet<String>,
    /// Vertical scroll offset in lines for sidebar tree
    pub scroll_offset: usize,
    /// When true, `adjust_scroll` keeps `selected_row` inside the viewport
    pub scroll_follow_selection: bool,
    /// Transient status notification message
    pub status_message: String,
    /// Active preview pane mode
    pub preview_mode: PreviewMode,
    /// Text input buffer for theme name editing
    pub name_input: TextInput,
}

/// Converts a Ratatui Color to an ANSI 256 color index (0..=255)
pub fn color_to_u8(color: ratatui::style::Color) -> u8 {
    match color {
        ratatui::style::Color::Reset => 0,
        ratatui::style::Color::Black => 0,
        ratatui::style::Color::Red => 1,
        ratatui::style::Color::Green => 2,
        ratatui::style::Color::Yellow => 3,
        ratatui::style::Color::Blue => 4,
        ratatui::style::Color::Magenta => 5,
        ratatui::style::Color::Cyan => 6,
        ratatui::style::Color::Gray => 7,
        ratatui::style::Color::DarkGray => 8,
        ratatui::style::Color::LightRed => 9,
        ratatui::style::Color::LightGreen => 10,
        ratatui::style::Color::LightYellow => 11,
        ratatui::style::Color::LightBlue => 12,
        ratatui::style::Color::LightMagenta => 13,
        ratatui::style::Color::LightCyan => 14,
        ratatui::style::Color::White => 15,
        ratatui::style::Color::Indexed(code) => code,
        ratatui::style::Color::Rgb(r, g, b) => {
            if r == g && g == b {
                if r < 8 {
                    16
                } else if r > 248 {
                    231
                } else {
                    ((r as u16 - 8) * 24 / 247) as u8 + 232
                }
            } else {
                let qr = (r as u16 * 5 / 255) as u8;
                let qg = (g as u16 * 5 / 255) as u8;
                let qb = (b as u16 * 5 / 255) as u8;
                16 + 36 * qr + 6 * qg + qb
            }
        }
    }
}

impl ThemeEditorState {
    /// Initializes theme editor state from `bashmenu.themes` targeting the selected or default theme.
    pub fn new(themes_path: PathBuf, target_theme: Option<String>) -> Self {
        let themes = if themes_path.exists() {
            load_themes(&themes_path).unwrap_or_default()
        } else {
            ThemeCollection::default()
        };

        let target_is_random = target_theme
            .as_deref()
            .map(bashmenu_core::is_random_theme_spec)
            .unwrap_or(false);

        let initial_name = if target_is_random {
            bashmenu_core::pick_random_theme(&themes)
                .map(|(n, _)| n.to_string())
                .or_else(|| {
                    if themes.contains_key("dracula") {
                        Some("dracula".to_string())
                    } else {
                        let mut sorted: Vec<_> = themes.keys().cloned().collect();
                        sorted.sort_by(|a, b| {
                            a.to_ascii_lowercase()
                                .cmp(&b.to_ascii_lowercase())
                                .then_with(|| a.cmp(b))
                        });
                        sorted.into_iter().next()
                    }
                })
        } else {
            target_theme.filter(|n| !n.trim().is_empty())
        }
        .or_else(|| {
            let check_cfg = |cfg: &bashmenu_core::BashMenuConfig| -> Option<String> {
                if bashmenu_core::is_default_theme_spec(&cfg.theme) {
                    Some(bashmenu_core::DEFAULT_THEME_LABEL.to_string())
                } else if bashmenu_core::is_random_theme_spec(&cfg.theme) {
                    bashmenu_core::pick_random_theme(&themes).map(|(n, _)| n.to_string())
                } else if themes.contains_key(&cfg.theme) {
                    Some(cfg.theme.clone())
                } else {
                    None
                }
            };

            // Try reading active theme from bashmenu.yml strictly respecting active RuntimePathMode
            let cfg_path = bashmenu_core::resolve_app_path(Path::new("bashmenu.yml"));
            if !cfg_path.as_os_str().is_empty() {
                if let Ok(cfg) = bashmenu_core::load_config(&cfg_path) {
                    if let Some(name) = check_cfg(&cfg) {
                        return Some(name);
                    }
                }
            }
            if themes.contains_key("dracula") {
                Some("dracula".to_string())
            } else {
                let mut sorted: Vec<_> = themes.keys().cloned().collect();
                sorted.sort_by(|a, b| {
                    a.to_ascii_lowercase()
                        .cmp(&b.to_ascii_lowercase())
                        .then_with(|| a.cmp(b))
                });
                sorted.into_iter().next()
            }
        })
        .unwrap_or_else(|| bashmenu_core::DEFAULT_THEME_LABEL.to_string());

        let current_theme = if bashmenu_core::is_default_theme_spec(&initial_name) {
            Theme::builtin_default()
        } else {
            themes
                .get(&initial_name)
                .cloned()
                .unwrap_or_else(Theme::builtin_default)
        };

        let tokens = vec![
            // Layouts: Program & Modal HTML Layout Templates
            TokenItem {
                label: "BashMenu Layout".to_string(),
                kind: TokenKind::Layout,
            },
            TokenItem {
                label: "Note Layout".to_string(),
                kind: TokenKind::NoteLayout,
            },
            TokenItem {
                label: "MenuEdit Layout".to_string(),
                kind: TokenKind::MenuEditLayout,
            },
            TokenItem {
                label: "ShortcutEdit Layout".to_string(),
                kind: TokenKind::ShortcutEditLayout,
            },
            TokenItem {
                label: "BashEdit Layout".to_string(),
                kind: TokenKind::BashEditLayout,
            },
            TokenItem {
                label: "ThemeEdit Layout".to_string(),
                kind: TokenKind::ThemeEditLayout,
            },
            TokenItem {
                label: "Modal Layout".to_string(),
                kind: TokenKind::ModalLayout(bashmenu_tui::ModalLayoutKind::Universal),
            },
            TokenItem {
                label: "Grid Picker Layout".to_string(),
                kind: TokenKind::ModalLayout(bashmenu_tui::ModalLayoutKind::GridPicker),
            },
            TokenItem {
                label: "Color Picker Layout".to_string(),
                kind: TokenKind::ModalLayout(bashmenu_tui::ModalLayoutKind::ColorPicker),
            },
            TokenItem {
                label: "File Picker Layout".to_string(),
                kind: TokenKind::ModalLayout(bashmenu_tui::ModalLayoutKind::FilePicker),
            },
            TokenItem {
                label: "Wallpaper Modal Layout".to_string(),
                kind: TokenKind::ModalLayout(bashmenu_tui::ModalLayoutKind::Background),
            },
            TokenItem {
                label: "SpellCheck Modal Layout".to_string(),
                kind: TokenKind::ModalLayout(bashmenu_tui::ModalLayoutKind::SpellCheck),
            },
            TokenItem {
                label: "Item Edit Modal Layout".to_string(),
                kind: TokenKind::ModalLayout(bashmenu_tui::ModalLayoutKind::ItemEdit),
            },
            TokenItem {
                label: "Leader Settings Layout".to_string(),
                kind: TokenKind::ModalLayout(bashmenu_tui::ModalLayoutKind::Leaders),
            },
            TokenItem {
                label: "Shortcut Modal Layout".to_string(),
                kind: TokenKind::ModalLayout(bashmenu_tui::ModalLayoutKind::ShortcutEdit),
            },
            TokenItem {
                label: "Mouse Settings Layout".to_string(),
                kind: TokenKind::ModalLayout(bashmenu_tui::ModalLayoutKind::Mouse),
            },
            TokenItem {
                label: "Calculator Layout".to_string(),
                kind: TokenKind::ModalLayout(bashmenu_tui::ModalLayoutKind::Calculator),
            },
            TokenItem {
                label: "Clock Layout".to_string(),
                kind: TokenKind::ModalLayout(bashmenu_tui::ModalLayoutKind::Clock),
            },
            TokenItem {
                label: "Date Picker Layout".to_string(),
                kind: TokenKind::ModalLayout(bashmenu_tui::ModalLayoutKind::DatePicker),
            },
            TokenItem {
                label: "Time Picker Layout".to_string(),
                kind: TokenKind::ModalLayout(bashmenu_tui::ModalLayoutKind::TimePicker),
            },
            TokenItem {
                label: "Date & Time Picker Layout".to_string(),
                kind: TokenKind::ModalLayout(bashmenu_tui::ModalLayoutKind::DateTimePicker),
            },
            TokenItem {
                label: "Indicator".to_string(),
                kind: TokenKind::Indicator,
            },
            TokenItem {
                label: "Default Icon".to_string(),
                kind: TokenKind::DefaultIcon,
            },
            TokenItem {
                label: "Status Gutter".to_string(),
                kind: TokenKind::StatusGutter,
            },
            TokenItem {
                label: "Display Indicator".to_string(),
                kind: TokenKind::DisplayIndicators,
            },
            TokenItem {
                label: "Display Icon".to_string(),
                kind: TokenKind::DisplayIcons,
            },
            TokenItem {
                label: "Display Shortcut".to_string(),
                kind: TokenKind::DisplayShortcuts,
            },
            TokenItem {
                label: "Display Divider".to_string(),
                kind: TokenKind::DisplayDividers,
            },
            TokenItem {
                label: "Tint Borders".to_string(),
                kind: TokenKind::TintBorders,
            },
            TokenItem {
                label: "Background Type".to_string(),
                kind: TokenKind::BackgroundType,
            },
            TokenItem {
                label: "Background Renderer".to_string(),
                kind: TokenKind::WallpaperRenderer,
            },
            TokenItem {
                label: "Wallpaper Image".to_string(),
                kind: TokenKind::WallpaperImage,
            },
            TokenItem {
                label: "Wallpaper Opacity".to_string(),
                kind: TokenKind::WallpaperOpacity,
            },
            TokenItem {
                label: "Wallpaper Scaling".to_string(),
                kind: TokenKind::WallpaperScaling,
            },
            TokenItem {
                label: "Wallpaper Mode".to_string(),
                kind: TokenKind::WallpaperMode,
            },
            TokenItem {
                label: "Wallpaper Clustering".to_string(),
                kind: TokenKind::WallpaperClustering,
            },
            TokenItem {
                label: "Wallpaper Quantization".to_string(),
                kind: TokenKind::WallpaperQuantization,
            },
            TokenItem {
                label: "Text-Mode Fallback".to_string(),
                kind: TokenKind::WallpaperFallback,
            },
            TokenItem {
                label: "Gradient Color 1".to_string(),
                kind: TokenKind::GradientStart,
            },
            TokenItem {
                label: "Gradient Color 2".to_string(),
                kind: TokenKind::GradientEnd,
            },
            TokenItem {
                label: "Gradient Direction".to_string(),
                kind: TokenKind::GradientDirection,
            },
            TokenItem {
                label: "Gradient Style".to_string(),
                kind: TokenKind::GradientStyle,
            },
            // Divider
            TokenItem {
                label: "Divider Character".to_string(),
                kind: TokenKind::DividerChar,
            },
            TokenItem {
                label: "Divider Width Mode".to_string(),
                kind: TokenKind::DividerLength,
            },
            // Marquee
            TokenItem {
                label: "Marquee Character".to_string(),
                kind: TokenKind::MarqueeChar,
            },
            TokenItem {
                label: "Marquee Gap Count".to_string(),
                kind: TokenKind::MarqueeGap,
            },
            // Colors
            TokenItem {
                label: "Background Color".to_string(),
                kind: TokenKind::Color("background".to_string()),
            },
            TokenItem {
                label: "Title Color".to_string(),
                kind: TokenKind::Color("title".to_string()),
            },
            TokenItem {
                label: "Text Color".to_string(),
                kind: TokenKind::Color("text".to_string()),
            },
            TokenItem {
                label: "Highlight Color".to_string(),
                kind: TokenKind::Color("highlight".to_string()),
            },
            TokenItem {
                label: "Highlight Text Color".to_string(),
                kind: TokenKind::Color("highlight_text".to_string()),
            },
            TokenItem {
                label: "Selection Color".to_string(),
                kind: TokenKind::Color("selection".to_string()),
            },
            TokenItem {
                label: "Selected Tab Background".to_string(),
                kind: TokenKind::Color("selected_tab".to_string()),
            },
            TokenItem {
                label: "Selected Tab Text".to_string(),
                kind: TokenKind::Color("selected_tab_text".to_string()),
            },
            TokenItem {
                label: "Unselected Tab Color".to_string(),
                kind: TokenKind::Color("unselected_tab".to_string()),
            },
            TokenItem {
                label: "Border Color".to_string(),
                kind: TokenKind::Color("border".to_string()),
            },
            TokenItem {
                label: "Inner Border".to_string(),
                kind: TokenKind::Color("inner_border".to_string()),
            },
            TokenItem {
                label: "Divider Color".to_string(),
                kind: TokenKind::Color("divider".to_string()),
            },
            TokenItem {
                label: "Accent Color".to_string(),
                kind: TokenKind::Color("accent".to_string()),
            },
            TokenItem {
                label: "Shortcut Gutter".to_string(),
                kind: TokenKind::Color("shortcut_key".to_string()),
            },
            TokenItem {
                label: "Key Color".to_string(),
                kind: TokenKind::Color("key_color".to_string()),
            },
            TokenItem {
                label: "Help Text Color".to_string(),
                kind: TokenKind::Color("help_text".to_string()),
            },
            TokenItem {
                label: "Plugin Text Color".to_string(),
                kind: TokenKind::Color("plugin".to_string()),
            },
            TokenItem {
                label: "Gutter Color".to_string(),
                kind: TokenKind::Color("gutter".to_string()),
            },
            TokenItem {
                label: "Footer Color".to_string(),
                kind: TokenKind::Color("footer".to_string()),
            },
            TokenItem {
                label: "Window Close Button".to_string(),
                kind: TokenKind::Color("window_close_button".to_string()),
            },
            TokenItem {
                label: "Scrollbar Color".to_string(),
                kind: TokenKind::Color("scrollbar".to_string()),
            },
            TokenItem {
                label: "Shadow Color".to_string(),
                kind: TokenKind::Color("shadow".to_string()),
            },
            TokenItem {
                label: "Modal Yes Button".to_string(),
                kind: TokenKind::Color("modal_yes_button".to_string()),
            },
            TokenItem {
                label: "Modal No Button".to_string(),
                kind: TokenKind::Color("modal_no_button".to_string()),
            },
            TokenItem {
                label: "Modal Cancel Button".to_string(),
                kind: TokenKind::Color("modal_cancel_button".to_string()),
            },
            TokenItem {
                label: "Input Box Focused Bg".to_string(),
                kind: TokenKind::Color("input_box".to_string()),
            },
            TokenItem {
                label: "Input Box Focused Text".to_string(),
                kind: TokenKind::Color("input_box_text".to_string()),
            },
            TokenItem {
                label: "Input Box Unfocused Bg".to_string(),
                kind: TokenKind::Color("input_box_unfocused".to_string()),
            },
            TokenItem {
                label: "Input Box Unfocused Text".to_string(),
                kind: TokenKind::Color("input_box_unfocused_text".to_string()),
            },
            TokenItem {
                label: "Line Numbers Color".to_string(),
                kind: TokenKind::Color("line_numbers".to_string()),
            },
            TokenItem {
                label: "Whitespace Color".to_string(),
                kind: TokenKind::Color("whitespace".to_string()),
            },
            TokenItem {
                label: "Column Ruler".to_string(),
                kind: TokenKind::Color("column_ruler".to_string()),
            },
            // Syntax Highlighting Tokens
            TokenItem {
                label: "Comment".to_string(),
                kind: TokenKind::Color("comment".to_string()),
            },
            TokenItem {
                label: "Keyword".to_string(),
                kind: TokenKind::Color("keyword".to_string()),
            },
            TokenItem {
                label: "Type Name".to_string(),
                kind: TokenKind::Color("type_name".to_string()),
            },
            TokenItem {
                label: "Function".to_string(),
                kind: TokenKind::Color("function".to_string()),
            },
            TokenItem {
                label: "String Literal".to_string(),
                kind: TokenKind::Color("string".to_string()),
            },
            TokenItem {
                label: "Number Literal".to_string(),
                kind: TokenKind::Color("number".to_string()),
            },
            TokenItem {
                label: "Constant".to_string(),
                kind: TokenKind::Color("constant".to_string()),
            },
            TokenItem {
                label: "Variable".to_string(),
                kind: TokenKind::Color("variable".to_string()),
            },
            TokenItem {
                label: "Operator".to_string(),
                kind: TokenKind::Color("operator".to_string()),
            },
            TokenItem {
                label: "Attribute / Tag".to_string(),
                kind: TokenKind::Color("attribute".to_string()),
            },
            TokenItem {
                label: "Heading 1 (MD)".to_string(),
                kind: TokenKind::Color("heading".to_string()),
            },
            TokenItem {
                label: "Heading 2 (MD)".to_string(),
                kind: TokenKind::Color("heading_2".to_string()),
            },
            TokenItem {
                label: "Heading 3 (MD)".to_string(),
                kind: TokenKind::Color("heading_3".to_string()),
            },
            TokenItem {
                label: "Emphasis (MD)".to_string(),
                kind: TokenKind::Color("emphasis".to_string()),
            },
            TokenItem {
                label: "Inline Code (MD)".to_string(),
                kind: TokenKind::Color("code".to_string()),
            },
            TokenItem {
                label: "Link / URL (MD)".to_string(),
                kind: TokenKind::Color("link".to_string()),
            },
            TokenItem {
                label: "Quote (MD)".to_string(),
                kind: TokenKind::Color("quote".to_string()),
            },
            TokenItem {
                label: "Punctuation".to_string(),
                kind: TokenKind::Color("punctuation".to_string()),
            },
            // Borders
            TokenItem {
                label: "Horizontal Border".to_string(),
                kind: TokenKind::Border("border_horizontal".to_string()),
            },
            TokenItem {
                label: "Vertical Border".to_string(),
                kind: TokenKind::Border("border_vertical".to_string()),
            },
            TokenItem {
                label: "Top Left Corner".to_string(),
                kind: TokenKind::Border("border_top_left".to_string()),
            },
            TokenItem {
                label: "Top Right Corner".to_string(),
                kind: TokenKind::Border("border_top_right".to_string()),
            },
            TokenItem {
                label: "Bottom Left Corner".to_string(),
                kind: TokenKind::Border("border_bottom_left".to_string()),
            },
            TokenItem {
                label: "Bottom Right Corner".to_string(),
                kind: TokenKind::Border("border_bottom_right".to_string()),
            },
            TokenItem {
                label: "Left T-Connector".to_string(),
                kind: TokenKind::Border("left_tee".to_string()),
            },
            TokenItem {
                label: "Right T-Connector".to_string(),
                kind: TokenKind::Border("right_tee".to_string()),
            },
            TokenItem {
                label: "Top T-Connector".to_string(),
                kind: TokenKind::Border("top_tee".to_string()),
            },
            TokenItem {
                label: "Bottom T-Connector".to_string(),
                kind: TokenKind::Border("bottom_tee".to_string()),
            },
            TokenItem {
                label: "Gutter Border".to_string(),
                kind: TokenKind::Border("gutter_border".to_string()),
            },
            TokenItem {
                label: "Gutter Separator".to_string(),
                kind: TokenKind::Border("gutter_separator".to_string()),
            },
            TokenItem {
                label: "Gutter Left Tee".to_string(),
                kind: TokenKind::Border("gutter_left_tee".to_string()),
            },
            TokenItem {
                label: "Gutter Right Tee".to_string(),
                kind: TokenKind::Border("gutter_right_tee".to_string()),
            },
            TokenItem {
                label: "Gutter Top Tee".to_string(),
                kind: TokenKind::Border("gutter_top_tee".to_string()),
            },
            TokenItem {
                label: "Gutter Bottom Tee".to_string(),
                kind: TokenKind::Border("gutter_bottom_tee".to_string()),
            },
            // Toast Notifications
            TokenItem {
                label: "Toast Style".to_string(),
                kind: TokenKind::ToastStyle,
            },
            TokenItem {
                label: "Toast Left Bar".to_string(),
                kind: TokenKind::ToastChar,
            },
            TokenItem {
                label: "Toast Info Accent".to_string(),
                kind: TokenKind::Color("toast_info".to_string()),
            },
            TokenItem {
                label: "Toast Warning Accent".to_string(),
                kind: TokenKind::Color("toast_warning".to_string()),
            },
            TokenItem {
                label: "Toast Error Accent".to_string(),
                kind: TokenKind::Color("toast_error".to_string()),
            },
        ];

        let name_input = TextInput::new(&initial_name);

        Self {
            themes,
            themes_path,
            current_name: initial_name,
            current_theme,
            is_modified: false,
            tokens,
            selected_idx: 0,
            selected_row: 0,
            expanded_categories: HashSet::new(),
            tinted_expanded: false,
            tint_layout_defaults: HashMap::new(),
            clock_widgets: Vec::new(),
            expanded_clocks: HashSet::new(),
            plugin_widgets: Vec::new(),
            expanded_plugins: HashSet::new(),
            scroll_offset: 0,
            scroll_follow_selection: true,
            status_message: "Ready".to_string(),
            preview_mode: PreviewMode::default(),
            name_input,
        }
    }

    /// Creates a base fallback monochrome theme with standard borders and all palette depths.
    pub fn create_default_theme() -> Theme {
        let mut t = Theme::monochrome();
        if let Some(ref colors) = t.colors_256 {
            t.colors_16 = Some(bashmenu_tui::downsample_palette_to_16(colors));
            t.colors_8 = Some(bashmenu_tui::downsample_palette_to_8(colors));
        }
        t
    }

    /// Returns a human-readable display string representing the token's current value.
    pub fn get_token_value_display(&self, token: &TokenItem) -> String {
        match &token.kind {
            TokenKind::Color(key) => {
                if self.is_color_token_inherited(key) {
                    let base =
                        resolve_activity_display(&self.current_theme, ThemeActivity::MainMenu, key);
                    return format!("Inherit ({})", base);
                }
                resolve_activity_display(&self.current_theme, self.active_activity(), key)
            }
            TokenKind::Border(key) => {
                if let Some(win) = &self.current_theme.window {
                    let s = match key.as_str() {
                        "border_horizontal" => win.border_horizontal.as_deref(),
                        "border_vertical" => win.border_vertical.as_deref(),
                        "border_top_left" => win.border_top_left.as_deref(),
                        "border_top_right" => win.border_top_right.as_deref(),
                        "border_bottom_left" => win.border_bottom_left.as_deref(),
                        "border_bottom_right" => win.border_bottom_right.as_deref(),
                        "left_tee" => win.left_tee.as_deref(),
                        "right_tee" => win.right_tee.as_deref(),
                        "top_tee" => win.top_tee.as_deref(),
                        "bottom_tee" => win.bottom_tee.as_deref(),
                        "gutter_border" => win.gutter_border.as_deref(),
                        "gutter_separator" => win.gutter_separator.as_deref(),
                        "gutter_left_tee" => win.gutter_left_tee.as_deref(),
                        "gutter_right_tee" => win.gutter_right_tee.as_deref(),
                        "gutter_top_tee" => win.gutter_top_tee.as_deref(),
                        "gutter_bottom_tee" => win.gutter_bottom_tee.as_deref(),
                        _ => None,
                    };
                    if let Some(ch) = s {
                        return format!("'{}'", ch);
                    }
                }
                "Default".to_string()
            }
            TokenKind::Layout => self
                .current_theme
                .layout
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("[ default ]")
                .to_string(),
            TokenKind::NoteLayout => self
                .current_theme
                .note_layout
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("[ default ]")
                .to_string(),
            TokenKind::MenuEditLayout => self
                .current_theme
                .menuedit_layout
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("[ default ]")
                .to_string(),
            TokenKind::ShortcutEditLayout => self
                .current_theme
                .shortcutedit_layout
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("[ default ]")
                .to_string(),
            TokenKind::BashEditLayout => self
                .current_theme
                .bashedit_layout
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("[ default ]")
                .to_string(),
            TokenKind::ThemeEditLayout => self
                .current_theme
                .themeedit_layout
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("[ default ]")
                .to_string(),
            TokenKind::ModalLayout(kind) => self
                .get_modal_layout(*kind)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("[ default ]")
                .to_string(),
            TokenKind::Indicator => {
                let raw = self.current_theme.indicator.as_deref().unwrap_or("> ");
                let resolved = bashmenu_core::resolve_glyph(raw, true);
                if resolved != raw {
                    format!("'{}' ({})", resolved, raw)
                } else {
                    format!("'{}'", raw)
                }
            }
            TokenKind::DefaultIcon => {
                let raw = self.current_theme.resolved_default_icon();
                let resolved = bashmenu_core::resolve_glyph(raw, true);
                if resolved != raw {
                    format!("'{}' ({})", resolved, raw)
                } else {
                    format!("'{}'", raw)
                }
            }
            TokenKind::StatusGutter => match self.current_theme.status_gutter.as_deref() {
                Some("") => "(hidden)".to_string(),
                Some(s) => s.to_string(),
                None => "(default)".to_string(),
            },
            TokenKind::DisplayIndicators => {
                if self.current_theme.display_indicators.unwrap_or(true) {
                    "true".to_string()
                } else {
                    "false".to_string()
                }
            }
            TokenKind::DisplayIcons => {
                if self.current_theme.display_icons.unwrap_or(true) {
                    "true".to_string()
                } else {
                    "false".to_string()
                }
            }
            TokenKind::DisplayShortcuts => {
                if self.current_theme.display_shortcuts.unwrap_or(true) {
                    "true".to_string()
                } else {
                    "false".to_string()
                }
            }
            TokenKind::DisplayDividers => {
                if self.current_theme.display_dividers.unwrap_or(true) {
                    "true".to_string()
                } else {
                    "false".to_string()
                }
            }
            TokenKind::TintBorders => {
                if self.current_theme.tint_borders.unwrap_or(true) {
                    "true".to_string()
                } else {
                    "false".to_string()
                }
            }
            TokenKind::TintOpacity(id) => {
                let theme_op = self
                    .current_theme
                    .tints
                    .as_ref()
                    .and_then(|m| m.get(id))
                    .and_then(|c| c.opacity);
                if let Some(op) = theme_op {
                    format!("{}%", op.min(100))
                } else if let Some((def_op, _)) = self.tint_layout_defaults.get(id) {
                    format!("{}% (auto)", (*def_op).min(100))
                } else {
                    "0% (auto)".to_string()
                }
            }
            TokenKind::TintColor(id) => {
                if let Some(c) = self
                    .current_theme
                    .tints
                    .as_ref()
                    .and_then(|m| m.get(id))
                    .and_then(|c| c.color.as_deref())
                {
                    c.to_string()
                } else if let Some((_, Some(def_c))) = self.tint_layout_defaults.get(id) {
                    format!("{def_c} (auto)")
                } else {
                    "background (auto)".to_string()
                }
            }
            TokenKind::TintBordersFor(id) => {
                match self
                    .current_theme
                    .tints
                    .as_ref()
                    .and_then(|m| m.get(id))
                    .and_then(|c| c.tint_borders)
                {
                    Some(true) => "true".to_string(),
                    Some(false) => "false".to_string(),
                    None => format!("auto ({})", self.current_theme.tint_borders.unwrap_or(true)),
                }
            }
            TokenKind::WidgetClockAttr {
                ref clock_id,
                ref attr,
            } => {
                if let Some(v) = self.widget_clock_override(clock_id, attr) {
                    v
                } else if let Some(def) = self.widget_clock_layout_default(clock_id, attr) {
                    format!("{def} (auto)")
                } else {
                    "auto".to_string()
                }
            }
            TokenKind::WidgetPluginAttr {
                ref plugin_id,
                ref attr,
            } => {
                if let Some(v) = self.widget_plugin_override(plugin_id, attr) {
                    v.to_string()
                } else if let Some(def) = self.widget_plugin_layout_default(plugin_id, attr) {
                    format!("{def} (layout)")
                } else {
                    "unset".to_string()
                }
            }
            TokenKind::DividerChar => {
                let raw = self
                    .current_theme
                    .divider
                    .as_ref()
                    .and_then(|d| d.char.as_deref())
                    .unwrap_or("─");
                let parsed = bashmenu_core::parse_ascii_val(raw);
                format!("'{}'", parsed)
            }
            TokenKind::DividerLength => self
                .current_theme
                .divider
                .as_ref()
                .and_then(|d| d.length.as_deref())
                .unwrap_or("{window_width}")
                .to_string(),
            TokenKind::MarqueeChar => {
                let raw = self
                    .current_theme
                    .marquee
                    .as_ref()
                    .map(|m| m.char.as_str())
                    .unwrap_or("•");
                let parsed = bashmenu_core::parse_ascii_val(raw);
                format!("'{}'", parsed)
            }
            TokenKind::MarqueeGap => {
                let gap = self
                    .current_theme
                    .marquee
                    .as_ref()
                    .map(|m| m.gap)
                    .unwrap_or(4);
                format!("{}", gap)
            }
            TokenKind::ToastStyle => self.get_toast_style().display_label().to_string(),
            TokenKind::ToastChar => {
                let c = self
                    .current_theme
                    .toast
                    .as_ref()
                    .and_then(|t| t.char.clone())
                    .unwrap_or_else(|| "▌".to_string());
                let parsed = bashmenu_core::parse_ascii_val(&c);
                format!("'{}'", if parsed.is_empty() { c } else { parsed })
            }
            TokenKind::BackgroundType => match self.effective_background_type() {
                BackgroundType::Solid => "Solid".to_string(),
                BackgroundType::Image => "Image".to_string(),
                BackgroundType::Gradient => "Gradient".to_string(),
            },
            TokenKind::WallpaperRenderer => {
                if self.prefers_ansi_renderer() {
                    "ANSI".to_string()
                } else {
                    "Full Pixel".to_string()
                }
            }
            TokenKind::WallpaperImage => {
                if let Some(wp) = self.current_theme.wallpaper_config() {
                    if let Some(img) = &wp.image {
                        if !img.is_empty() {
                            let p = std::path::Path::new(img);
                            return p
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or(img)
                                .to_string();
                        }
                    }
                }
                "None".to_string()
            }
            TokenKind::WallpaperOpacity => {
                if let Some(wp) = self.current_theme.wallpaper_config() {
                    format!("{:.2}", wp.opacity)
                } else {
                    "0.85".to_string()
                }
            }
            TokenKind::WallpaperScaling => {
                if let Some(wp) = self.current_theme.wallpaper_config() {
                    wp.scaling.clone()
                } else {
                    "cover".to_string()
                }
            }
            TokenKind::WallpaperMode => {
                if let Some(wp) = self.current_theme.wallpaper_config() {
                    wp.mode.clone().unwrap_or_else(|| "halfblock".to_string())
                } else {
                    "halfblock".to_string()
                }
            }
            TokenKind::WallpaperClustering => {
                if let Some(wp) = self.current_theme.wallpaper_config() {
                    format!("{}", wp.clustering)
                } else {
                    "0".to_string()
                }
            }
            TokenKind::WallpaperQuantization => {
                if let Some(wp) = self.current_theme.wallpaper_config() {
                    format!("{}", wp.quantization)
                } else {
                    "1".to_string()
                }
            }
            TokenKind::WallpaperFallback => {
                let fb = self
                    .current_theme
                    .wallpaper_config()
                    .and_then(|wp| wp.fallback_image);
                match fb.as_deref().map(str::trim) {
                    None | Some("") => "Same Image".to_string(),
                    Some(s) if s.eq_ignore_ascii_case("none") => "None (Solid BG)".to_string(),
                    Some(s) if s.eq_ignore_ascii_case("gradient") => "Gradient".to_string(),
                    Some(path) => std::path::Path::new(path)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(path)
                        .to_string(),
                }
            }
            TokenKind::GradientStart => self
                .current_theme
                .wallpaper_config()
                .and_then(|wp| wp.gradient)
                .map(|g| g.start)
                .unwrap_or_else(|| GradientConfig::default().start),
            TokenKind::GradientEnd => self
                .current_theme
                .wallpaper_config()
                .and_then(|wp| wp.gradient)
                .map(|g| g.end)
                .unwrap_or_else(|| GradientConfig::default().end),
            TokenKind::GradientDirection => self
                .current_theme
                .wallpaper_config()
                .and_then(|wp| wp.gradient)
                .map(|g| g.direction)
                .unwrap_or_else(|| GradientConfig::default().direction),
            TokenKind::GradientStyle => self
                .current_theme
                .wallpaper_config()
                .and_then(|wp| wp.gradient)
                .map(|g| g.style)
                .unwrap_or_else(|| GradientConfig::default().style),
        }
    }

    /// Returns the resolved color for a color token's sidebar swatch (`Some(Color::Reset)`
    /// for transparent/default tokens, `None` for non-color tokens).
    pub fn get_token_swatch_color(&self, token: &TokenItem) -> Option<Color> {
        if let TokenKind::TintColor(id) = &token.kind {
            return Some(self.get_tint_color_for(id));
        }
        if matches!(token.kind, TokenKind::GradientStart) {
            return Some(self.get_gradient_color(true));
        }
        if matches!(token.kind, TokenKind::GradientEnd) {
            return Some(self.get_gradient_color(false));
        }
        let color_key_owned;
        let key: &str = match &token.kind {
            TokenKind::Color(k) => k.as_str(),
            TokenKind::WidgetClockAttr {
                ref clock_id,
                ref attr,
            } if attr.eq_ignore_ascii_case("color-token") => {
                color_key_owned = self
                    .widget_clock_override(clock_id, attr)
                    .or_else(|| self.widget_clock_layout_default(clock_id, attr))
                    .unwrap_or_else(|| "accent".to_string());
                &color_key_owned
            }
            TokenKind::WidgetPluginAttr {
                ref plugin_id,
                ref attr,
            } => {
                let norm = attr.trim().to_ascii_lowercase();
                if norm == "tint-color" {
                    let raw = self
                        .widget_plugin_override(plugin_id, attr)
                        .or_else(|| self.widget_plugin_layout_default(plugin_id, attr))
                        .unwrap_or("background")
                        .to_string();
                    let resolved =
                        bashmenu_tui::ResolvedThemeStyles::from_theme(&self.current_theme, false);
                    return Some(bashmenu_tui::layout::resolve_tint_color(
                        &resolved,
                        Some(&raw),
                    ));
                }
                if matches!(norm.as_str(), "token" | "color-token" | "active-token") {
                    color_key_owned = self
                        .widget_plugin_override(plugin_id, attr)
                        .or_else(|| self.widget_plugin_layout_default(plugin_id, attr))
                        .unwrap_or("text")
                        .to_string();
                    &color_key_owned
                } else {
                    return None;
                }
            }
            _ => return None,
        };
        let raw_disp = if self.is_color_token_inherited(key) {
            resolve_activity_display(&self.current_theme, ThemeActivity::MainMenu, key)
        } else {
            resolve_activity_display(&self.current_theme, self.active_activity(), key)
        };
        if raw_disp.eq_ignore_ascii_case("Transparent") || raw_disp.eq_ignore_ascii_case("Default")
        {
            return Some(Color::Reset);
        }
        Some(resolve_activity_color(
            &self.current_theme,
            self.active_activity(),
            key,
        ))
    }

    /// Updates a 256-color palette token entry with the specified color index.
    pub fn set_color_token(&mut self, key: &str, color_idx: u8) {
        self.set_color_token_value(key, Color::Indexed(color_idx));
    }

    /// Returns the `ThemeActivity` edited on the current preview tab.
    pub fn active_activity(&self) -> ThemeActivity {
        self.preview_mode.activity()
    }

    /// Returns `true` if `key` currently inherits from `MainMenu` (`-1`).
    ///
    /// Always returns `false` on `PreviewMode::Menu` because tab 1 edits the
    /// base `bashmenu` palette itself.
    pub fn is_color_token_inherited(&self, key: &str) -> bool {
        let activity = self.active_activity();
        if activity == ThemeActivity::MainMenu {
            return false;
        }
        let Some(c_map) = &self.current_theme.colors_256 else {
            return true;
        };
        let scalar_inherited = match find_tier_token_value(c_map, activity, key) {
            None => true,
            Some(val) => is_token_value_inherited_for_key(key, val),
        };
        if !scalar_inherited {
            return false;
        }
        // Paired `*_text` tokens also inherit from their paired array's fg slot (`seq[0]`)
        // in the same activity map if that slot is concrete.
        let pair_key = match key {
            "highlight_text" => Some("highlight"),
            "selected_tab_text" => Some("selected_tab"),
            "input_box_text" => Some("input_box"),
            "input_box_unfocused_text" => Some("input_box_unfocused"),
            _ => None,
        };
        if let Some(pk) = pair_key {
            if let Some(val) = find_tier_token_value(c_map, activity, pk) {
                if let Some(fg) = val.as_array().and_then(|s| s.first()) {
                    if !is_inherited_color_value(fg) {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// Resets an activity override token to `-1` (or `[-1, -1]`) across tiers.
    ///
    /// Returns `true` when an override was cleared; returns `false` on Tab 1
    /// (`MainMenu`) or if the token already inherits from the base palette.
    pub fn reset_color_token_to_inherit(&mut self, key: &str) -> bool {
        let activity = self.active_activity();
        if activity == ThemeActivity::MainMenu || self.is_color_token_inherited(key) {
            return false;
        }
        let inherit_val = if is_scalar_color_token(key) {
            serde_json::Value::Number((-1).into())
        } else {
            serde_json::Value::Array(vec![
                serde_json::Value::Number((-1).into()),
                serde_json::Value::Number((-1).into()),
            ])
        };

        if let Some(c_map) = &mut self.current_theme.colors_256 {
            reset_tier_token_entry(c_map, activity, key, &inherit_val);
        }
        if let Some(c16) = &mut self.current_theme.colors_16 {
            reset_tier_token_entry(c16, activity, key, &inherit_val);
        }
        if let Some(c8) = &mut self.current_theme.colors_8 {
            reset_tier_token_entry(c8, activity, key, &inherit_val);
        }

        self.is_modified = true;
        self.status_message = format!(
            "Reset {} ({}) to inherit (-1)",
            key,
            self.preview_mode.title()
        );
        true
    }

    /// Resets the currently selected sidebar token when the user presses `Delete`.
    ///
    /// - If a category header row (`TreeRow::Category`) is currently selected,
    ///   does nothing and returns `None` for safety.
    /// - On non-`1:Menu` tabs (`BashEdit`, `Modals`, `MenuEdit`, `Toasts`,
    ///   `ThemeEdit`, `ShortcutEdit`, `Syntax`), resets color tokens to Inherit
    ///   (`-1`) if an override is set.
    /// - On the main `1:Menu` tab, resets color tokens to their default
    ///   monochrome values from `Self::create_default_theme()`.
    /// - Non-color tokens (borders, indicator, default icon, divider, marquee,
    ///   toast style/char, wallpaper) reset to their monochrome defaults.
    pub fn reset_selected_token_to_default(&mut self) -> Option<String> {
        let rows = self.visible_rows();
        let tok_idx = match rows.get(self.selected_row).copied() {
            Some(TreeRow::Token(idx)) => idx,
            _ => return None,
        };
        let token = self.tokens.get(tok_idx)?.clone();
        match token.kind {
            TokenKind::Color(ref key) => {
                if self.active_activity() != ThemeActivity::MainMenu {
                    if self.reset_color_token_to_inherit(key) {
                        return Some(format!("Reset '{}' to Inherit (-1)", token.label));
                    }
                    None
                } else {
                    let mono = Self::create_default_theme();
                    let default_color = resolve_activity_color(&mono, ThemeActivity::MainMenu, key);
                    self.set_color_token_value(key, default_color);
                    Some(format!("Reset '{}' to monochrome default", token.label))
                }
            }
            // Reset only the renderer override (`Full Pixel` default, omitting
            // the YAML key) rather than wiping the entire wallpaper/gradient.
            TokenKind::WallpaperRenderer => {
                if let Some(mut cfg) = self.current_theme.wallpaper_config() {
                    if cfg.renderer.is_some() {
                        cfg.renderer = None;
                        self.current_theme.background = Some(WallpaperSetting::Config(cfg));
                        self.is_modified = true;
                        return Some("Background renderer reset to Full Pixel".to_string());
                    }
                }
                None
            }
            TokenKind::BackgroundType
            | TokenKind::WallpaperImage
            | TokenKind::WallpaperOpacity
            | TokenKind::WallpaperScaling
            | TokenKind::WallpaperMode
            | TokenKind::WallpaperClustering
            | TokenKind::WallpaperQuantization
            | TokenKind::WallpaperFallback
            | TokenKind::GradientStart
            | TokenKind::GradientEnd
            | TokenKind::GradientDirection
            | TokenKind::GradientStyle => {
                self.set_wallpaper_config(None);
                Some("Background reset to Solid".to_string())
            }
            TokenKind::Layout => {
                self.set_layout(None);
                Some("Layout reset to default".to_string())
            }
            TokenKind::NoteLayout => {
                self.set_note_layout(None);
                Some("Note layout reset to default".to_string())
            }
            TokenKind::MenuEditLayout => {
                self.set_menuedit_layout(None);
                Some("MenuEdit layout reset to default".to_string())
            }
            TokenKind::ShortcutEditLayout => {
                self.set_shortcutedit_layout(None);
                Some("ShortcutEdit layout reset to default".to_string())
            }
            TokenKind::BashEditLayout => {
                self.set_bashedit_layout(None);
                Some("BashEdit layout reset to default".to_string())
            }
            TokenKind::ThemeEditLayout => {
                self.set_themeedit_layout(None);
                Some("ThemeEdit layout reset to default".to_string())
            }
            TokenKind::ModalLayout(kind) => {
                self.set_modal_layout(kind, None);
                Some(format!("{} layout reset to default", kind.display_name()))
            }
            TokenKind::Indicator => {
                let default_ind = Self::create_default_theme()
                    .indicator
                    .unwrap_or_else(|| "> ".to_string());
                self.set_indicator(default_ind.clone());
                Some(format!("Indicator reset to default '{}'", default_ind))
            }
            TokenKind::DefaultIcon => {
                self.set_default_icon(bashmenu_core::DEFAULT_ITEM_ICON.to_string());
                Some(format!(
                    "Default icon reset to '{}'",
                    bashmenu_core::DEFAULT_ITEM_ICON
                ))
            }
            TokenKind::StatusGutter => {
                self.current_theme.status_gutter = None;
                self.is_modified = true;
                Some("Status gutter reset to default".to_string())
            }
            TokenKind::DisplayIndicators => {
                self.current_theme.display_indicators = None;
                self.is_modified = true;
                Some("Display Indicator reset to default (true)".to_string())
            }
            TokenKind::DisplayIcons => {
                self.current_theme.display_icons = None;
                self.is_modified = true;
                Some("Display Icon reset to default (true)".to_string())
            }
            TokenKind::DisplayShortcuts => {
                self.current_theme.display_shortcuts = None;
                self.is_modified = true;
                Some("Display Shortcut reset to default (true)".to_string())
            }
            TokenKind::DisplayDividers => {
                self.current_theme.display_dividers = None;
                self.is_modified = true;
                Some("Display Divider reset to default (true)".to_string())
            }
            TokenKind::TintBorders => {
                self.current_theme.tint_borders = None;
                self.is_modified = true;
                Some("Tint Borders reset to default (true)".to_string())
            }
            TokenKind::TintOpacity(ref id) => {
                let id = id.clone();
                if let Some(m) = self.current_theme.tints.as_mut() {
                    if let Some(c) = m.get_mut(&id) {
                        c.opacity = None;
                        if c.opacity.is_none() && c.color.is_none() && c.tint_borders.is_none() {
                            m.remove(&id);
                        }
                    }
                    if m.is_empty() {
                        self.current_theme.tints = None;
                    }
                }
                self.is_modified = true;
                Some(format!("Tint '{id}' opacity reset to layout default"))
            }
            TokenKind::TintColor(ref id) => {
                let id = id.clone();
                if let Some(m) = self.current_theme.tints.as_mut() {
                    if let Some(c) = m.get_mut(&id) {
                        c.color = None;
                        if c.opacity.is_none() && c.color.is_none() && c.tint_borders.is_none() {
                            m.remove(&id);
                        }
                    }
                    if m.is_empty() {
                        self.current_theme.tints = None;
                    }
                }
                self.is_modified = true;
                Some(format!("Tint '{id}' color reset to layout default"))
            }
            TokenKind::TintBordersFor(ref id) => {
                let id = id.clone();
                if let Some(m) = self.current_theme.tints.as_mut() {
                    if let Some(c) = m.get_mut(&id) {
                        c.tint_borders = None;
                        if c.opacity.is_none() && c.color.is_none() && c.tint_borders.is_none() {
                            m.remove(&id);
                        }
                    }
                    if m.is_empty() {
                        self.current_theme.tints = None;
                    }
                }
                self.is_modified = true;
                Some(format!("Tint '{id}' borders reset to theme default"))
            }
            TokenKind::WidgetClockAttr {
                ref clock_id,
                ref attr,
            } => {
                let cid = clock_id.clone();
                let attr_name = attr.clone();
                self.set_widget_clock_attr(&cid, &attr_name, None);
                Some(format!("Clock '{cid}.{attr_name}' reset to layout default"))
            }
            TokenKind::WidgetPluginAttr {
                ref plugin_id,
                ref attr,
            } => {
                let pid = plugin_id.clone();
                let attr_name = attr.clone();
                self.set_widget_plugin_attr(&pid, &attr_name, None);
                Some(format!(
                    "Plugin '{pid}.{attr_name}' reset to layout default"
                ))
            }
            TokenKind::Border(ref key) => {
                let mono = Self::create_default_theme();
                let default_str = mono.window.as_ref().and_then(|win| match key.as_str() {
                    "border_horizontal" => win.border_horizontal.as_deref(),
                    "border_vertical" => win.border_vertical.as_deref(),
                    "border_top_left" => win.border_top_left.as_deref(),
                    "border_top_right" => win.border_top_right.as_deref(),
                    "border_bottom_left" => win.border_bottom_left.as_deref(),
                    "border_bottom_right" => win.border_bottom_right.as_deref(),
                    "left_tee" => win.left_tee.as_deref(),
                    "right_tee" => win.right_tee.as_deref(),
                    "top_tee" => win.top_tee.as_deref(),
                    "bottom_tee" => win.bottom_tee.as_deref(),
                    "gutter_border" => win.gutter_border.as_deref(),
                    "gutter_separator" => win.gutter_separator.as_deref(),
                    "gutter_left_tee" => win.gutter_left_tee.as_deref(),
                    "gutter_right_tee" => win.gutter_right_tee.as_deref(),
                    "gutter_top_tee" => win.gutter_top_tee.as_deref(),
                    "gutter_bottom_tee" => win.gutter_bottom_tee.as_deref(),
                    _ => None,
                });
                if let Some(ch) = default_str.and_then(|s| s.chars().next()) {
                    self.set_border_token(key, ch);
                } else if let Some(win) = &mut self.current_theme.window {
                    match key.as_str() {
                        "border_horizontal" => win.border_horizontal = None,
                        "border_vertical" => win.border_vertical = None,
                        "border_top_left" => win.border_top_left = None,
                        "border_top_right" => win.border_top_right = None,
                        "border_bottom_left" => win.border_bottom_left = None,
                        "border_bottom_right" => win.border_bottom_right = None,
                        "left_tee" => win.left_tee = None,
                        "right_tee" => win.right_tee = None,
                        "top_tee" => win.top_tee = None,
                        "bottom_tee" => win.bottom_tee = None,
                        "gutter_border" => win.gutter_border = None,
                        "gutter_separator" => win.gutter_separator = None,
                        "gutter_left_tee" => win.gutter_left_tee = None,
                        "gutter_right_tee" => win.gutter_right_tee = None,
                        "gutter_top_tee" => win.gutter_top_tee = None,
                        "gutter_bottom_tee" => win.gutter_bottom_tee = None,
                        _ => {}
                    }
                    self.is_modified = true;
                }
                Some(format!("Reset '{}' to monochrome default", token.label))
            }
            TokenKind::DividerChar => {
                let default_ch = Self::create_default_theme()
                    .divider
                    .and_then(|d| d.char)
                    .and_then(|s| s.chars().next())
                    .unwrap_or('─');
                self.set_divider_char(default_ch);
                Some(format!("Divider char reset to '{}'", default_ch))
            }
            TokenKind::DividerLength => {
                let default_len = Self::create_default_theme()
                    .divider
                    .and_then(|d| d.length)
                    .unwrap_or_else(|| "{window_width}".to_string());
                if self.current_theme.divider.is_none() {
                    self.current_theme.divider = Some(DividerConfig::default());
                }
                if let Some(div) = &mut self.current_theme.divider {
                    div.length = Some(default_len.clone());
                    self.is_modified = true;
                    self.status_message = format!("Updated divider length to {}", default_len);
                }
                Some(format!("Divider length reset to '{}'", default_len))
            }
            TokenKind::MarqueeChar => {
                let default_ch = Self::create_default_theme()
                    .marquee
                    .and_then(|m| m.char.chars().next())
                    .unwrap_or('•');
                self.set_marquee_char(default_ch);
                Some(format!("Marquee char reset to '{}'", default_ch))
            }
            TokenKind::MarqueeGap => {
                let default_gap = Self::create_default_theme()
                    .marquee
                    .map(|m| m.gap)
                    .unwrap_or(5);
                if self.current_theme.marquee.is_none() {
                    self.current_theme.marquee = Some(MarqueeConfig::default());
                }
                if let Some(marq) = &mut self.current_theme.marquee {
                    marq.gap = default_gap;
                    self.is_modified = true;
                    self.status_message = format!("Updated marquee gap to {}", default_gap);
                }
                Some(format!("Marquee gap reset to {}", default_gap))
            }
            TokenKind::ToastStyle => {
                self.set_toast_style(ToastStyle::Bar);
                Some("Toast style reset to 'Bar'".to_string())
            }
            TokenKind::ToastChar => {
                self.set_toast_char('▌');
                Some("Toast bar char reset to '▌'".to_string())
            }
        }
    }

    /// Updates a color token entry with a specified Ratatui Color (Indexed, RGB, or named).
    pub fn set_color_token_value(&mut self, key: &str, color: Color) {
        let activity = self.active_activity();
        self.set_color_token_value_for_activity(key, color, activity);
    }

    /// Writes `color` to the Base (`1:Menu`) palette instead of the active tab,
    /// and resets any local override on the current tab to `Inherit` (`-1`) so
    /// the new base color is immediately visible in the current preview pane.
    ///
    /// For activity-only tokens that do not exist on `1:Menu` (such as syntax
    /// highlighting tokens on `8:Syntax`), writes directly to the active tab.
    pub fn set_color_token_value_for_base(&mut self, key: &str, color: Color) {
        if !ThemeActivity::MainMenu.supported_tokens().contains(&key) {
            self.set_color_token_value(key, color);
            return;
        }
        self.set_color_token_value_for_activity(key, color, ThemeActivity::MainMenu);
        if self.active_activity() != ThemeActivity::MainMenu {
            self.reset_color_token_to_inherit(key);
        }
    }

    /// Internal helper to write a color token to a specific `ThemeActivity`.
    fn set_color_token_value_for_activity(
        &mut self,
        key: &str,
        color: Color,
        activity: ThemeActivity,
    ) {
        if self.current_theme.colors_256.is_none() {
            self.current_theme.colors_256 = Some(HashMap::new());
        }
        let raw_val = match color {
            Color::Reset => serde_json::Value::Number((-1).into()),
            Color::Indexed(code) => serde_json::Value::Number((code as i64).into()),
            Color::Rgb(r, g, b) => serde_json::Value::String(format!("#{r:02x}{g:02x}{b:02x}")),
            _ => {
                let (r, g, b) = bashmenu_tui::color_to_rgb(color);
                serde_json::Value::String(format!("#{r:02x}{g:02x}{b:02x}"))
            }
        };

        if let Some(c_map) = &mut self.current_theme.colors_256 {
            write_color_token_to_tier(
                c_map,
                activity,
                key,
                color,
                &raw_val,
                PaletteTierTarget::Color256,
            );
        }
        if let Some(c16) = &mut self.current_theme.colors_16 {
            write_color_token_to_tier(
                c16,
                activity,
                key,
                color,
                &raw_val,
                PaletteTierTarget::Color16,
            );
        }
        if let Some(c8) = &mut self.current_theme.colors_8 {
            write_color_token_to_tier(
                c8,
                activity,
                key,
                color,
                &raw_val,
                PaletteTierTarget::Color8,
            );
        }

        self.is_modified = true;
        let display_str = match color {
            Color::Reset => "inherit (-1)".to_string(),
            Color::Indexed(code) => format!("color {}", code),
            Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
            _ => format_color_code(color),
        };
        if activity == ThemeActivity::MainMenu {
            self.status_message = format!("Updated {} to {}", key, display_str);
        } else {
            self.status_message = format!(
                "Updated {} ({}) to {}",
                key,
                self.preview_mode.title(),
                display_str
            );
        }
    }

    /// Retrieves the current Ratatui Color for a palette token key.
    pub fn get_color_token_color(&self, key: &str) -> Color {
        resolve_activity_color(&self.current_theme, self.active_activity(), key)
    }

    /// Returns the effective primary background type for the active theme.
    pub fn effective_background_type(&self) -> BackgroundType {
        self.current_theme
            .wallpaper_config()
            .map(|wp| wp.effective_type())
            .unwrap_or(BackgroundType::Solid)
    }

    /// Returns `true` when the active theme locks its wallpaper/gradient to
    /// ANSI character-cell block rendering (`renderer: ansi`).
    pub fn prefers_ansi_renderer(&self) -> bool {
        self.current_theme
            .wallpaper_config()
            .is_some_and(|wp| wp.prefers_ansi_renderer())
    }

    /// Toggles the active theme's background renderer between Full Pixel
    /// (default, YAML key omitted) and ANSI character-cell block rendering
    /// (`renderer: ansi`).
    pub fn toggle_wallpaper_renderer(&mut self) {
        let mut cfg = self.current_theme.wallpaper_config().unwrap_or_default();
        if cfg.prefers_ansi_renderer() {
            cfg.renderer = None;
            self.status_message = "Background Renderer: Full Pixel".to_string();
        } else {
            cfg.renderer = Some("ansi".to_string());
            self.status_message = "Background Renderer: ANSI".to_string();
        }
        self.current_theme.background = Some(WallpaperSetting::Config(cfg));
        self.is_modified = true;
    }

    /// Returns whether the active theme uses a gradient either as primary background
    /// or as text-mode fallback for an image wallpaper.
    pub fn uses_gradient_background(&self) -> bool {
        match self.effective_background_type() {
            BackgroundType::Gradient => true,
            BackgroundType::Image => self
                .current_theme
                .wallpaper_config()
                .and_then(|wp| wp.fallback_image)
                .is_some_and(|fb| fb.trim().eq_ignore_ascii_case("gradient")),
            BackgroundType::Solid => false,
        }
    }

    /// Cycles the active theme's primary background type (`Solid` -> `Image` -> `Gradient`).
    /// Non-destructive: preserves configured image/gradient settings across cycles so
    /// switching through `Solid` does not wipe existing wallpaper or gradient fields.
    pub fn cycle_background_type(&mut self) {
        let next = match self.effective_background_type() {
            BackgroundType::Solid => BackgroundType::Image,
            BackgroundType::Image => BackgroundType::Gradient,
            BackgroundType::Gradient => BackgroundType::Solid,
        };
        match next {
            BackgroundType::Solid => {
                if let Some(mut cfg) = self.current_theme.wallpaper_config() {
                    cfg.background_type = Some("solid".to_string());
                    self.current_theme.background = Some(WallpaperSetting::Config(cfg));
                    self.is_modified = true;
                }
                self.status_message = "Background Type: Solid".to_string();
            }
            BackgroundType::Image => {
                let mut cfg = self.current_theme.wallpaper_config().unwrap_or_default();
                cfg.enabled = true;
                cfg.background_type = Some("image".to_string());
                self.current_theme.background = Some(WallpaperSetting::Config(cfg));
                self.is_modified = true;
                self.status_message = "Background Type: Image".to_string();
            }
            BackgroundType::Gradient => {
                let mut cfg = self.current_theme.wallpaper_config().unwrap_or_default();
                cfg.enabled = true;
                cfg.background_type = Some("gradient".to_string());
                if cfg.gradient.is_none() {
                    cfg.gradient = Some(GradientConfig::default());
                }
                self.current_theme.background = Some(WallpaperSetting::Config(cfg));
                self.is_modified = true;
                self.status_message = "Background Type: Gradient".to_string();
            }
        }
    }

    /// Returns the resolved `ratatui::style::Color` for gradient start (`is_start == true`)
    /// or end (`is_start == false`).
    pub fn get_gradient_color(&self, is_start: bool) -> Color {
        let grad = self
            .current_theme
            .wallpaper_config()
            .and_then(|wp| wp.gradient)
            .unwrap_or_default();
        let spec = if is_start { &grad.start } else { &grad.end };
        bashmenu_tui::bbcode::parse_color(spec).unwrap_or(if is_start {
            Color::Rgb(30, 41, 59)
        } else {
            Color::Rgb(15, 23, 42)
        })
    }

    /// Sets the gradient start or end color on the active theme.
    pub fn set_gradient_color(&mut self, is_start: bool, color: String) {
        let mut cfg = self.current_theme.wallpaper_config().unwrap_or_default();
        cfg.enabled = true;
        if cfg.background_type.is_none() && cfg.image.is_none() {
            cfg.background_type = Some("gradient".to_string());
        }
        let mut grad = cfg.gradient.unwrap_or_default();
        if is_start {
            grad.start = color.clone();
            self.status_message = format!("Gradient Color 1: {}", color);
        } else {
            grad.end = color.clone();
            self.status_message = format!("Gradient Color 2: {}", color);
        }
        cfg.gradient = Some(grad);
        self.current_theme.background = Some(WallpaperSetting::Config(cfg));
        self.is_modified = true;
    }

    /// Cycles the gradient direction (`vertical` -> `horizontal` -> `diagonal` -> `radial`).
    pub fn cycle_gradient_direction(&mut self) {
        const DIRS: [&str; 4] = ["vertical", "horizontal", "diagonal", "radial"];
        let mut cfg = self.current_theme.wallpaper_config().unwrap_or_default();
        cfg.enabled = true;
        if cfg.background_type.is_none() && cfg.image.is_none() {
            cfg.background_type = Some("gradient".to_string());
        }
        let mut grad = cfg.gradient.unwrap_or_default();
        let cur = grad.direction.trim().to_ascii_lowercase();
        let idx = DIRS.iter().position(|&d| d == cur).unwrap_or(0);
        let next = DIRS[(idx + 1) % DIRS.len()];
        grad.direction = next.to_string();
        cfg.gradient = Some(grad);
        self.current_theme.background = Some(WallpaperSetting::Config(cfg));
        self.is_modified = true;
        self.status_message = format!("Gradient Direction: {}", next);
    }

    /// Cycles the gradient style (`smooth` -> `dither` -> `halftone` -> `scanlines`).
    pub fn cycle_gradient_style(&mut self) {
        const STYLES: [&str; 4] = ["smooth", "dither", "halftone", "scanlines"];
        let mut cfg = self.current_theme.wallpaper_config().unwrap_or_default();
        cfg.enabled = true;
        if cfg.background_type.is_none() && cfg.image.is_none() {
            cfg.background_type = Some("gradient".to_string());
        }
        let mut grad = cfg.gradient.unwrap_or_default();
        let cur = grad.style.trim().to_ascii_lowercase();
        let idx = STYLES.iter().position(|&s| s == cur).unwrap_or(0);
        let next = STYLES[(idx + 1) % STYLES.len()];
        grad.style = next.to_string();
        cfg.gradient = Some(grad);
        self.current_theme.background = Some(WallpaperSetting::Config(cfg));
        self.is_modified = true;
        self.status_message = format!("Gradient Style: {}", next);
    }

    /// Applies or clears full background wallpaper configuration.
    pub fn set_wallpaper_config(&mut self, config: Option<bashmenu_core::WallpaperConfig>) {
        match config {
            Some(mut cfg) => {
                let eff = cfg.effective_type();
                let has_img = cfg
                    .image
                    .as_deref()
                    .map(|s| !s.trim().is_empty())
                    .unwrap_or(false);
                if eff == BackgroundType::Gradient {
                    cfg.enabled = true;
                    cfg.background_type = Some("gradient".to_string());
                    if cfg.gradient.is_none() {
                        cfg.gradient = Some(GradientConfig::default());
                    }
                    self.current_theme.background = Some(WallpaperSetting::Config(cfg));
                    self.is_modified = true;
                    self.status_message = "Configured gradient background".to_string();
                } else if has_img {
                    cfg.enabled = true;
                    let display_name = cfg
                        .image
                        .as_deref()
                        .and_then(|p| std::path::Path::new(p).file_name())
                        .and_then(|n| n.to_str())
                        .unwrap_or("image")
                        .to_string();
                    self.current_theme.background = Some(WallpaperSetting::Config(cfg));
                    self.is_modified = true;
                    self.status_message = format!("Configured wallpaper: {}", display_name);
                } else {
                    self.current_theme.background = None;
                    self.current_theme.extra.remove("wallpaper");
                    self.current_theme.extra.remove("theme_background");
                    self.is_modified = true;
                    self.status_message = "Removed wallpaper image".to_string();
                }
            }
            None => {
                self.current_theme.background = None;
                self.current_theme.extra.remove("wallpaper");
                self.current_theme.extra.remove("theme_background");
                self.is_modified = true;
                self.status_message = "Removed wallpaper image".to_string();
            }
        }
    }

    /// Configures or removes the background wallpaper image file path.
    pub fn set_wallpaper_image(&mut self, path: Option<String>) {
        match path {
            Some(p) => {
                let mut cfg = self.current_theme.wallpaper_config().unwrap_or_default();
                cfg.image = Some(p);
                self.set_wallpaper_config(Some(cfg));
            }
            None => {
                self.set_wallpaper_config(None);
            }
        }
    }

    /// Returns `true` if the current theme has Main Menu color tokens configured
    /// that can be used as a fallback derivation source when no wallpaper image is set.
    pub fn has_main_menu_colors(&self) -> bool {
        bashmenu_tui::theme_has_main_menu_colors(&self.current_theme)
    }

    /// Auto-derives theme colors from the configured background (procedural
    /// gradient or wallpaper image, resolved via
    /// [`bashmenu_core::WallpaperConfig::effective_type()`]), or falls back to
    /// deriving from the theme's existing Main Menu color palette when no
    /// background is active.
    pub fn derive_colors_from_wallpaper(&mut self) -> std::result::Result<String, String> {
        let wp_opt = self.current_theme.wallpaper_config();
        let eff_type = wp_opt
            .as_ref()
            .map(bashmenu_core::WallpaperConfig::effective_type)
            .unwrap_or(bashmenu_core::BackgroundType::Solid);

        let (mut derived, source_label) = match eff_type {
            bashmenu_core::BackgroundType::Gradient => {
                let grad = wp_opt.and_then(|wp| wp.gradient).unwrap_or_default();
                let derived = bashmenu_tui::derive_palette_from_gradient(&grad)?;
                (derived, "Gradient background".to_string())
            }
            bashmenu_core::BackgroundType::Solid => {
                if self.has_main_menu_colors() {
                    let derived = bashmenu_tui::derive_palette_from_main_menu(&self.current_theme)?;
                    (derived, "Main Menu palette".to_string())
                } else {
                    return Err(
                        "No background wallpaper image configured on this theme".to_string()
                    );
                }
            }
            bashmenu_core::BackgroundType::Image => {
                let img_opt = wp_opt
                    .as_ref()
                    .and_then(|wp| wp.image.as_deref())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
                let fallback_is_grad = wp_opt
                    .as_ref()
                    .and_then(|wp| wp.fallback_image.as_deref())
                    .is_some_and(|fb| fb.trim().eq_ignore_ascii_case("gradient"));

                if let Some(img_str) = img_opt {
                    if let Some(resolved_path) = bashmenu_tui::resolve_wallpaper_path(&img_str) {
                        let derived = bashmenu_tui::derive_palette_from_image(&resolved_path)?;
                        let fname = resolved_path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or(&img_str)
                            .to_string();
                        (derived, fname)
                    } else if fallback_is_grad {
                        let grad = wp_opt.and_then(|wp| wp.gradient).unwrap_or_default();
                        let derived = bashmenu_tui::derive_palette_from_gradient(&grad)?;
                        (derived, "Gradient background".to_string())
                    } else {
                        return Err(format!("Wallpaper image file not found: {}", img_str));
                    }
                } else if fallback_is_grad {
                    let grad = wp_opt.and_then(|wp| wp.gradient).unwrap_or_default();
                    let derived = bashmenu_tui::derive_palette_from_gradient(&grad)?;
                    (derived, "Gradient background".to_string())
                } else if self.has_main_menu_colors() {
                    let derived = bashmenu_tui::derive_palette_from_main_menu(&self.current_theme)?;
                    (derived, "Main Menu palette".to_string())
                } else {
                    return Err(
                        "No background wallpaper image configured on this theme".to_string()
                    );
                }
            }
        };

        // Replace colors_256 wholesale so no stale tokens from the prior theme leak through,
        // while preserving any populated activity sub-table (e.g. `syntax:`).
        for (act_key, act_map) in default_activity_overrides_map() {
            derived.entry(act_key).or_insert(act_map);
        }
        // Also derive harmonious 16-color and 8-color fallback palette tiers
        let c_map_16 = bashmenu_tui::downsample_palette_to_16(&derived);
        let c_map_8 = bashmenu_tui::downsample_palette_to_8(&derived);
        self.current_theme.colors_256 = Some(derived);
        self.current_theme.colors_16 = Some(c_map_16);
        self.current_theme.colors_8 = Some(c_map_8);

        self.is_modified = true;
        self.status_message = format!("Derived theme colors from '{}'", source_label);
        Ok(source_label)
    }

    /// Retrieves the current 8-bit color index for a palette token key.
    pub fn get_color_token_u8(&self, key: &str) -> u8 {
        color_to_u8(self.get_color_token_color(key))
    }

    /// Sets the border glyph character for a specific window frame element.
    pub fn set_border_token(&mut self, key: &str, ch: char) {
        if self.current_theme.window.is_none() {
            self.current_theme.window = Some(WindowBorders::default());
        }
        if let Some(win) = &mut self.current_theme.window {
            let str_val = Some(ch.to_string());
            match key {
                "border_horizontal" => win.border_horizontal = str_val,
                "border_vertical" => win.border_vertical = str_val,
                "border_top_left" => win.border_top_left = str_val,
                "border_top_right" => win.border_top_right = str_val,
                "border_bottom_left" => win.border_bottom_left = str_val,
                "border_bottom_right" => win.border_bottom_right = str_val,
                "left_tee" => win.left_tee = str_val,
                "right_tee" => win.right_tee = str_val,
                "top_tee" => win.top_tee = str_val,
                "bottom_tee" => win.bottom_tee = str_val,
                "gutter_border" => win.gutter_border = str_val,
                "gutter_separator" => win.gutter_separator = str_val,
                "gutter_left_tee" => win.gutter_left_tee = str_val,
                "gutter_right_tee" => win.gutter_right_tee = str_val,
                "gutter_top_tee" => win.gutter_top_tee = str_val,
                "gutter_bottom_tee" => win.gutter_bottom_tee = str_val,
                _ => {}
            }
            self.is_modified = true;
            self.status_message = format!("Updated {} to '{}'", key, ch);
        }
    }

    /// Updates the HTML layout template associated with this theme (`None` clears
    /// the override so the theme inherits the default/configured layout).
    pub fn set_layout(&mut self, layout: Option<String>) {
        let cleaned = layout
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("[ default ]"));
        self.current_theme.layout = cleaned.clone();
        self.is_modified = true;
        self.status_message = match cleaned {
            Some(name) => format!("Updated layout to '{}'", name),
            None => "Reset layout to [ default ]".to_string(),
        };
    }

    /// Updates the HTML note layout template associated with this theme (`None`
    /// clears the override so the theme inherits the default/configured note layout).
    pub fn set_note_layout(&mut self, note_layout: Option<String>) {
        let cleaned = note_layout
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("[ default ]"));
        self.current_theme.note_layout = cleaned.clone();
        self.is_modified = true;
        self.status_message = match cleaned {
            Some(name) => format!("Updated note layout to '{}'", name),
            None => "Reset note layout to [ default ]".to_string(),
        };
    }

    /// Updates the HTML `menuedit` layout template associated with this theme.
    pub fn set_menuedit_layout(&mut self, layout: Option<String>) {
        let cleaned = layout
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("[ default ]"));
        self.current_theme.menuedit_layout = cleaned.clone();
        self.is_modified = true;
        self.status_message = match cleaned {
            Some(name) => format!("Updated menuedit layout to '{}'", name),
            None => "Reset menuedit layout to [ default ]".to_string(),
        };
    }

    /// Updates the HTML `shortcutedit` layout template associated with this theme.
    pub fn set_shortcutedit_layout(&mut self, layout: Option<String>) {
        let cleaned = layout
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("[ default ]"));
        self.current_theme.shortcutedit_layout = cleaned.clone();
        self.is_modified = true;
        self.status_message = match cleaned {
            Some(name) => format!("Updated shortcutedit layout to '{}'", name),
            None => "Reset shortcutedit layout to [ default ]".to_string(),
        };
    }

    /// Updates the HTML `bashedit` layout template associated with this theme.
    pub fn set_bashedit_layout(&mut self, layout: Option<String>) {
        let cleaned = layout
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("[ default ]"));
        self.current_theme.bashedit_layout = cleaned.clone();
        self.is_modified = true;
        self.status_message = match cleaned {
            Some(name) => format!("Updated bashedit layout to '{}'", name),
            None => "Reset bashedit layout to [ default ]".to_string(),
        };
    }

    /// Updates the HTML `themeedit` layout template associated with this theme.
    pub fn set_themeedit_layout(&mut self, layout: Option<String>) {
        let cleaned = layout
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("[ default ]"));
        self.current_theme.themeedit_layout = cleaned.clone();
        self.is_modified = true;
        self.status_message = match cleaned {
            Some(name) => format!("Updated themeedit layout to '{}'", name),
            None => "Reset themeedit layout to [ default ]".to_string(),
        };
    }

    /// Reads the configured HTML modal layout template name for `kind` on the active theme.
    pub fn get_modal_layout(&self, kind: bashmenu_tui::ModalLayoutKind) -> Option<&str> {
        use bashmenu_tui::ModalLayoutKind as K;
        match kind {
            K::Universal => self.current_theme.modal_layout.as_deref(),
            K::GridPicker => self.current_theme.gridpicker_layout.as_deref(),
            K::ColorPicker => self.current_theme.colorpicker_layout.as_deref(),
            K::FilePicker => self.current_theme.filepicker_layout.as_deref(),
            K::Background => self.current_theme.background_layout.as_deref(),
            K::SpellCheck => self.current_theme.spellcheck_layout.as_deref(),
            K::ItemEdit => self.current_theme.itemedit_layout.as_deref(),
            K::Leaders => self.current_theme.leaders_layout.as_deref(),
            K::ShortcutEdit => self.current_theme.shortcut_modal_layout.as_deref(),
            K::Mouse => self.current_theme.mouse_layout.as_deref(),
            K::Calculator => self.current_theme.calculator_layout.as_deref(),
            K::Clock => self.current_theme.clock_layout.as_deref(),
            K::DatePicker => self.current_theme.datepicker_layout.as_deref(),
            K::TimePicker => self.current_theme.timepicker_layout.as_deref(),
            K::DateTimePicker => self.current_theme.datetimepicker_layout.as_deref(),
        }
    }

    /// Updates the HTML modal layout template associated with `kind` on the active theme.
    pub fn set_modal_layout(
        &mut self,
        kind: bashmenu_tui::ModalLayoutKind,
        layout: Option<String>,
    ) {
        use bashmenu_tui::ModalLayoutKind as K;
        let cleaned = layout
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("[ default ]"));
        match kind {
            K::Universal => self.current_theme.modal_layout = cleaned.clone(),
            K::GridPicker => self.current_theme.gridpicker_layout = cleaned.clone(),
            K::ColorPicker => self.current_theme.colorpicker_layout = cleaned.clone(),
            K::FilePicker => self.current_theme.filepicker_layout = cleaned.clone(),
            K::Background => self.current_theme.background_layout = cleaned.clone(),
            K::SpellCheck => self.current_theme.spellcheck_layout = cleaned.clone(),
            K::ItemEdit => self.current_theme.itemedit_layout = cleaned.clone(),
            K::Leaders => self.current_theme.leaders_layout = cleaned.clone(),
            K::ShortcutEdit => self.current_theme.shortcut_modal_layout = cleaned.clone(),
            K::Mouse => self.current_theme.mouse_layout = cleaned.clone(),
            K::Calculator => self.current_theme.calculator_layout = cleaned.clone(),
            K::Clock => self.current_theme.clock_layout = cleaned.clone(),
            K::DatePicker => self.current_theme.datepicker_layout = cleaned.clone(),
            K::TimePicker => self.current_theme.timepicker_layout = cleaned.clone(),
            K::DateTimePicker => self.current_theme.datetimepicker_layout = cleaned.clone(),
        }
        self.is_modified = true;
        self.status_message = match cleaned {
            Some(name) => format!("Updated {} layout to '{}'", kind.display_name(), name),
            None => format!("Reset {} layout to [ default ]", kind.display_name()),
        };
    }

    /// Updates the selection indicator string (e.g., `"> "`, `"▶ "`, `"{ascii:240}"`, `"{nf:...}"`).
    pub fn set_indicator(&mut self, indicator: String) {
        let val = if indicator.is_empty() {
            "> ".to_string()
        } else {
            indicator
        };
        self.current_theme.indicator = Some(val.clone());
        self.is_modified = true;
        self.status_message = format!("Updated indicator symbol to '{}'", val);
    }

    /// Updates default menu item icon (e.g. `"{nf:>:#f105}"`).
    pub fn set_default_icon(&mut self, icon: String) {
        let trimmed = icon.trim().to_string();
        self.current_theme.default_icon = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.clone())
        };
        self.is_modified = true;
        self.status_message = format!("Updated default icon to '{}'", trimmed);
    }

    /// Updates the per-theme status gutter template string.
    /// An empty string explicitly hides the status gutter for this theme.
    pub fn set_status_gutter(&mut self, gutter: String) {
        self.current_theme.status_gutter = Some(gutter.clone());
        self.is_modified = true;
        self.status_message = if gutter.is_empty() {
            "Status gutter hidden for this theme".to_string()
        } else {
            "Updated theme status gutter".to_string()
        };
    }

    /// Updates the character glyph used for divider rules.
    pub fn set_divider_char(&mut self, ch: char) {
        if self.current_theme.divider.is_none() {
            self.current_theme.divider = Some(DividerConfig::default());
        }
        if let Some(div) = &mut self.current_theme.divider {
            div.char = Some(ch.to_string());
            self.is_modified = true;
            self.status_message = format!("Updated divider character to '{}'", ch);
        }
    }

    /// Toggles divider length setting between `{window_width}` and `{screen_width}`.
    pub fn toggle_divider_length(&mut self) {
        if self.current_theme.divider.is_none() {
            self.current_theme.divider = Some(DividerConfig::default());
        }
        if let Some(div) = &mut self.current_theme.divider {
            let current = div.length.as_deref().unwrap_or("{window_width}");
            let new_len = if current == "{screen_width}" {
                "{window_width}"
            } else {
                "{screen_width}"
            };
            div.length = Some(new_len.to_string());
            self.is_modified = true;
            self.status_message = format!("Updated divider length to {}", new_len);
        }
    }

    /// Updates delimiter glyph character used in marquee tickers.
    pub fn set_marquee_char(&mut self, ch: char) {
        if self.current_theme.marquee.is_none() {
            self.current_theme.marquee = Some(MarqueeConfig::default());
        }
        if let Some(marq) = &mut self.current_theme.marquee {
            marq.char = ch.to_string();
            self.is_modified = true;
            self.status_message = format!("Updated marquee character to '{}'", ch);
        }
    }

    /// Cycles the marquee repetition spacing gap (1..10 spaces).
    pub fn cycle_marquee_gap(&mut self) {
        if self.current_theme.marquee.is_none() {
            self.current_theme.marquee = Some(MarqueeConfig::default());
        }
        if let Some(marq) = &mut self.current_theme.marquee {
            let gaps = [1, 2, 3, 4, 5, 6, 8, 10];
            let next_gap = match gaps.iter().position(|&g| g == marq.gap) {
                Some(idx) => gaps[(idx + 1) % gaps.len()],
                None => 4,
            };
            marq.gap = next_gap;
            self.is_modified = true;
            self.status_message = format!("Updated marquee gap to {}", next_gap);
        }
    }

    /// Returns the configured toast layout style for the current theme.
    pub fn get_toast_style(&self) -> ToastStyle {
        self.current_theme
            .toast
            .as_ref()
            .and_then(|t| t.style.as_deref())
            .map(ToastStyle::from_str_name)
            .unwrap_or_default()
    }

    /// Sets the toast layout style for the current theme.
    pub fn set_toast_style(&mut self, style: ToastStyle) {
        if self.current_theme.toast.is_none() {
            self.current_theme.toast = Some(bashmenu_core::ToastConfig::default());
        }
        if let Some(t) = &mut self.current_theme.toast {
            t.style = Some(style.as_str().to_string());
            self.is_modified = true;
            self.status_message = format!("Updated toast style to '{}'", style.display_label());
        }
    }

    /// Toggles `display_indicators` default on the active theme.
    pub fn toggle_display_indicators(&mut self) -> bool {
        let next = !self.current_theme.display_indicators.unwrap_or(true);
        self.current_theme.display_indicators = Some(next);
        self.is_modified = true;
        self.status_message = format!("Display Indicator set to {next}");
        next
    }

    /// Toggles `display_icons` default on the active theme.
    pub fn toggle_display_icons(&mut self) -> bool {
        let next = !self.current_theme.display_icons.unwrap_or(true);
        self.current_theme.display_icons = Some(next);
        self.is_modified = true;
        self.status_message = format!("Display Icon set to {next}");
        next
    }

    /// Toggles `display_shortcuts` default on the active theme.
    pub fn toggle_display_shortcuts(&mut self) -> bool {
        let next = !self.current_theme.display_shortcuts.unwrap_or(true);
        self.current_theme.display_shortcuts = Some(next);
        self.is_modified = true;
        self.status_message = format!("Display Shortcut set to {next}");
        next
    }

    /// Toggles `display_dividers` default on the active theme.
    pub fn toggle_display_dividers(&mut self) -> bool {
        let next = !self.current_theme.display_dividers.unwrap_or(true);
        self.current_theme.display_dividers = Some(next);
        self.is_modified = true;
        self.status_message = format!("Display Divider set to {next}");
        next
    }

    /// Toggles the toast layout style between Bar and Framed.
    pub fn toggle_toast_style(&mut self) -> ToastStyle {
        let next = self.get_toast_style().toggle();
        self.set_toast_style(next);
        next
    }

    /// Updates left vertical accent bar character for toast popups.
    pub fn set_toast_char(&mut self, ch: char) {
        if self.current_theme.toast.is_none() {
            self.current_theme.toast = Some(bashmenu_core::ToastConfig::default());
        }
        if let Some(t) = &mut self.current_theme.toast {
            t.char = Some(ch.to_string());
            self.is_modified = true;
            self.status_message = format!("Updated toast left bar character to '{}'", ch);
        }
    }

    /// Toggles global `tint_borders` default on the active theme.
    pub fn toggle_tint_borders(&mut self) -> bool {
        let next = !self.current_theme.tint_borders.unwrap_or(true);
        self.current_theme.tint_borders = Some(next);
        self.is_modified = true;
        self.status_message = format!("Tint Borders set to {next}");
        next
    }

    /// Synchronizes dynamic `Colors -> Tinted` tokens from the active menu layout
    /// and any extra IDs already stored in `self.current_theme.tints`.
    pub fn sync_tinted_tokens(&mut self, regions: &[bashmenu_tui::TintableRegionMeta]) {
        // Normalize any mixed-case keys in `current_theme.tints` so all
        // theme lookups/edits consistently operate on lowercase IDs.
        if let Some(existing) = self.current_theme.tints.take() {
            let mut normalized = HashMap::new();
            for (k, v) in existing {
                let low = k.trim().to_ascii_lowercase();
                if !low.is_empty() {
                    normalized.entry(low).or_insert(v);
                }
            }
            if !normalized.is_empty() {
                self.current_theme.tints = Some(normalized);
            }
        }
        let prev_kind = self.current_selected_token().map(|t| t.kind.clone());
        self.tokens.retain(|t| !t.is_tinted_group());
        self.tint_layout_defaults.clear();

        let mut ordered_ids: Vec<String> = Vec::new();
        for r in regions {
            let id = r.id.to_ascii_lowercase();
            self.tint_layout_defaults
                .insert(id.clone(), (r.default_opacity, r.default_color.clone()));
            if !ordered_ids.contains(&id) {
                ordered_ids.push(id);
            }
        }
        if let Some(theme_tints) = &self.current_theme.tints {
            let mut extra: Vec<String> = theme_tints
                .keys()
                .map(|k| k.to_ascii_lowercase())
                .filter(|k| !ordered_ids.contains(k))
                .collect();
            extra.sort();
            extra.dedup();
            ordered_ids.extend(extra);
        }

        for id in ordered_ids {
            self.tokens.push(TokenItem {
                label: format!("{id} Opacity"),
                kind: TokenKind::TintOpacity(id.clone()),
            });
            self.tokens.push(TokenItem {
                label: format!("{id} Color"),
                kind: TokenKind::TintColor(id.clone()),
            });
            self.tokens.push(TokenItem {
                label: format!("{id} Borders"),
                kind: TokenKind::TintBordersFor(id),
            });
        }

        if let Some(k) = prev_kind {
            if let Some(idx) = self.tokens.iter().position(|t| t.kind == k) {
                self.selected_idx = idx;
                let rows = self.visible_rows();
                if let Some(r_idx) = rows.iter().position(|r| *r == TreeRow::Token(idx)) {
                    self.selected_row = r_idx;
                }
            }
        }
        let rows = self.visible_rows();
        if self.selected_row >= rows.len() {
            self.selected_row = rows.len().saturating_sub(1);
        }
        if self.selected_idx >= self.tokens.len() {
            self.selected_idx = 0;
        }
        self.sync_selected_idx_from_row(&rows);
    }

    /// Returns the number of distinct tintable IDs in the `Tinted` group.
    pub fn tinted_id_count(&self) -> usize {
        self.tokens
            .iter()
            .filter(|t| matches!(t.kind, TokenKind::TintOpacity(_)))
            .count()
    }

    /// Toggles the collapsible `Colors -> Tinted` sub-group.
    pub fn toggle_tinted_group(&mut self) {
        self.tinted_expanded = !self.tinted_expanded;
        let rows = self.visible_rows();
        if self.selected_row >= rows.len() {
            self.selected_row = rows.len().saturating_sub(1);
        }
        self.sync_selected_idx_from_row(&rows);
    }

    /// Adjusts per-ID tint opacity by `delta` percentage points (clamped `0..=100`).
    pub fn adjust_tint_opacity(&mut self, id: &str, delta: i16) -> u8 {
        let key = id.to_ascii_lowercase();
        let cur = self
            .current_theme
            .tints
            .as_ref()
            .and_then(|m| m.get(&key))
            .and_then(|c| c.opacity)
            .or_else(|| self.tint_layout_defaults.get(&key).map(|(op, _)| *op))
            .unwrap_or(0) as i16;
        let next = (cur + delta).clamp(0, 100) as u8;
        let map = self.current_theme.tints.get_or_insert_with(HashMap::new);
        let entry = map.entry(key.clone()).or_default();
        entry.opacity = Some(next);
        self.is_modified = true;
        self.status_message = format!("Tint '{key}' opacity set to {next}%");
        next
    }

    /// Cycles per-ID tint opacity in 5% increments (`0 -> 5 -> ... -> 100 -> 0`).
    pub fn cycle_tint_opacity(&mut self, id: &str) -> u8 {
        let key = id.to_ascii_lowercase();
        let cur = self
            .current_theme
            .tints
            .as_ref()
            .and_then(|m| m.get(&key))
            .and_then(|c| c.opacity)
            .or_else(|| self.tint_layout_defaults.get(&key).map(|(op, _)| *op))
            .unwrap_or(0);
        let next = if cur >= 100 { 0 } else { (cur + 5).min(100) };
        let map = self.current_theme.tints.get_or_insert_with(HashMap::new);
        map.entry(key.clone()).or_default().opacity = Some(next);
        self.is_modified = true;
        self.status_message = format!("Tint '{key}' opacity set to {next}%");
        next
    }

    /// Sets per-ID tint color from a picked Ratatui `Color`.
    pub fn set_tint_color(&mut self, id: &str, color: Color) {
        let key = id.to_ascii_lowercase();
        let color_str = match color {
            Color::Reset => {
                if let Some(m) = self.current_theme.tints.as_mut() {
                    if let Some(c) = m.get_mut(&key) {
                        c.color = None;
                        if c.opacity.is_none() && c.color.is_none() && c.tint_borders.is_none() {
                            m.remove(&key);
                        }
                    }
                    if m.is_empty() {
                        self.current_theme.tints = None;
                    }
                }
                self.is_modified = true;
                self.status_message = format!("Tint '{key}' color reset to auto");
                return;
            }
            Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
            other => format!("{}", color_to_u8(other)),
        };
        let map = self.current_theme.tints.get_or_insert_with(HashMap::new);
        map.entry(key.clone()).or_default().color = Some(color_str.clone());
        self.is_modified = true;
        self.status_message = format!("Tint '{key}' color set to {color_str}");
    }

    /// Cycles per-ID `tint_borders` override (`auto -> false -> true -> auto`).
    pub fn cycle_tint_borders_for(&mut self, id: &str) {
        let key = id.to_ascii_lowercase();
        let cur = self
            .current_theme
            .tints
            .as_ref()
            .and_then(|m| m.get(&key))
            .and_then(|c| c.tint_borders);
        let next = match cur {
            None => Some(false),
            Some(false) => Some(true),
            Some(true) => None,
        };
        let map = self.current_theme.tints.get_or_insert_with(HashMap::new);
        let entry = map.entry(key.clone()).or_default();
        entry.tint_borders = next;
        if entry.opacity.is_none() && entry.color.is_none() && entry.tint_borders.is_none() {
            map.remove(&key);
            if map.is_empty() {
                self.current_theme.tints = None;
            }
        }
        self.is_modified = true;
        self.status_message = format!(
            "Tint '{key}' borders set to {}",
            next.map_or("auto".to_string(), |b| b.to_string())
        );
    }

    /// Resolves the preview swatch `Color` for a per-ID tint color token.
    pub fn get_tint_color_for(&self, id: &str) -> Color {
        let styles = bashmenu_tui::ResolvedThemeStyles::from_theme_with_tier(
            &self.current_theme,
            true,
            bashmenu_tui::ColorTier::TrueColor,
        );
        let key = id.to_ascii_lowercase();
        let (html_op, html_col) = self
            .tint_layout_defaults
            .get(&key)
            .map(|(op, c)| (Some(*op), c.as_deref()))
            .unwrap_or((None, None));
        let (_, col, _) = styles.resolve_tint_for_id(Some(&key), html_op, html_col);
        col
    }

    /// Expands `Colors -> Tinted` and selects `<id> Opacity` in the sidebar tree.
    pub fn select_tint_id(&mut self, id: &str) -> bool {
        let key = id.to_ascii_lowercase();
        let Some(idx) = self
            .tokens
            .iter()
            .position(|t| matches!(&t.kind, TokenKind::TintOpacity(tid) if tid == &key))
        else {
            return false;
        };
        self.expanded_categories.insert(TokenCategory::Colors);
        self.tinted_expanded = true;
        let rows = self.visible_rows();
        if let Some(r_idx) = rows.iter().position(|r| *r == TreeRow::Token(idx)) {
            self.selected_row = r_idx;
            self.selected_idx = idx;
            self.scroll_follow_selection = true;
            return true;
        }
        false
    }

    /// Synchronizes dynamic `Widgets:` tokens from the active menu layout
    /// (`widget-clocks.<id>` and `widget-plugins.<id>`).
    pub fn sync_widget_tokens(
        &mut self,
        clock_metas: &[bashmenu_tui::ClockWidgetMeta],
        plugin_metas: &[bashmenu_tui::PluginWidgetMeta],
    ) {
        // Normalize any mixed-case keys in `widget_clocks` and `widget_plugins`
        // so all lookups/edits consistently operate on lowercase IDs.
        if let Some(existing) = self.current_theme.widget_clocks.take() {
            let mut normalized = std::collections::BTreeMap::new();
            for (k, v) in existing {
                let low = k.trim().to_ascii_lowercase();
                if !low.is_empty() {
                    normalized.entry(low).or_insert(v);
                }
            }
            if !normalized.is_empty() {
                self.current_theme.widget_clocks = Some(normalized);
            }
        }
        if let Some(existing) = self.current_theme.widget_plugins.take() {
            let mut normalized = std::collections::BTreeMap::new();
            for (k, v) in existing {
                let low = k.trim().to_ascii_lowercase();
                if !low.is_empty() {
                    normalized.entry(low).or_insert(v);
                }
            }
            if !normalized.is_empty() {
                self.current_theme.widget_plugins = Some(normalized);
            }
        }

        let mut merged_clocks: Vec<bashmenu_tui::ClockWidgetMeta> = clock_metas.to_vec();
        if let Some(wc_map) = &self.current_theme.widget_clocks {
            for cid in wc_map.keys() {
                let norm = cid.trim().to_ascii_lowercase();
                if norm.is_empty() {
                    continue;
                }
                if !merged_clocks.iter().any(|c| c.id == norm) {
                    merged_clocks.push(bashmenu_tui::ClockWidgetMeta {
                        id: norm,
                        default_format: "24h".to_string(),
                        default_seconds: true,
                        default_blink: true,
                        default_font: "led".to_string(),
                        default_date: false,
                        default_date_font: "plain".to_string(),
                        default_align: "left".to_string(),
                        default_color_token: "accent".to_string(),
                        default_timezone: None,
                        default_label: None,
                        default_show_timezone: "auto".to_string(),
                        default_label_pos: "inline".to_string(),
                    });
                }
            }
        }
        self.clock_widgets = merged_clocks;

        let mut merged_plugins: Vec<bashmenu_tui::PluginWidgetMeta> = plugin_metas.to_vec();
        if let Some(wp_map) = &self.current_theme.widget_plugins {
            for (pid, cfg) in wp_map {
                let norm = pid.trim().to_ascii_lowercase();
                if norm.is_empty() {
                    continue;
                }
                if let Some(existing) = merged_plugins.iter_mut().find(|p| p.id == norm) {
                    for (k, v) in &cfg.attrs {
                        if !existing
                            .attrs
                            .iter()
                            .any(|(ek, _)| ek.eq_ignore_ascii_case(k))
                        {
                            existing.attrs.push((k.clone(), v.clone()));
                        }
                    }
                } else {
                    merged_plugins.push(bashmenu_tui::PluginWidgetMeta {
                        id: norm.clone(),
                        name: norm.clone(),
                        attrs: cfg
                            .attrs
                            .iter()
                            .map(|(k, v)| (k.clone(), v.clone()))
                            .collect(),
                        scripts: Vec::new(),
                        plugin_dir: None,
                    });
                }
            }
        }
        self.plugin_widgets = merged_plugins;

        let prev_kind = self.current_selected_token().map(|t| t.kind.clone());
        let prev_clock_group_id = match self.visible_rows().get(self.selected_row).copied() {
            Some(TreeRow::ClockGroup(idx)) => self.clock_widgets.get(idx).map(|c| c.id.clone()),
            _ => None,
        };
        let prev_plugin_group_id = match self.visible_rows().get(self.selected_row).copied() {
            Some(TreeRow::PluginGroup(idx)) => self.plugin_widgets.get(idx).map(|p| p.id.clone()),
            _ => None,
        };
        self.tokens
            .retain(|t| t.category() != TokenCategory::Widgets);

        for cw in &self.clock_widgets {
            for (label, attr) in [
                ("Format", "format"),
                ("Seconds", "seconds"),
                ("Blink", "blink"),
                ("Font", "font"),
                ("Date", "date"),
                ("Date Font", "date-font"),
                ("Align", "align"),
                ("Color Token", "color-token"),
                ("Timezone", "timezone"),
                ("Label", "label"),
                ("Show Timezone", "show-timezone"),
                ("Label Position", "label-pos"),
            ] {
                self.tokens.push(TokenItem {
                    label: label.to_string(),
                    kind: TokenKind::WidgetClockAttr {
                        clock_id: cw.id.clone(),
                        attr: attr.to_string(),
                    },
                });
            }
        }

        for pw in &self.plugin_widgets {
            for (attr_name, _) in &pw.attrs {
                if bashmenu_tui::is_plugin_var_valid_attr(attr_name) {
                    continue;
                }
                self.tokens.push(TokenItem {
                    label: plugin_attr_display_label(attr_name),
                    kind: TokenKind::WidgetPluginAttr {
                        plugin_id: pw.id.clone(),
                        attr: attr_name.clone(),
                    },
                });
            }
        }

        if let Some(cid) = prev_clock_group_id {
            if let Some(c_idx) = self.clock_widgets.iter().position(|c| c.id == cid) {
                let rows = self.visible_rows();
                if let Some(r_idx) = rows.iter().position(|r| *r == TreeRow::ClockGroup(c_idx)) {
                    self.selected_row = r_idx;
                }
            }
        } else if let Some(pid) = prev_plugin_group_id {
            if let Some(p_idx) = self.plugin_widgets.iter().position(|p| p.id == pid) {
                let rows = self.visible_rows();
                if let Some(r_idx) = rows.iter().position(|r| *r == TreeRow::PluginGroup(p_idx)) {
                    self.selected_row = r_idx;
                }
            }
        } else if let Some(k) = prev_kind {
            if let Some(idx) = self.tokens.iter().position(|t| t.kind == k) {
                self.selected_idx = idx;
                let rows = self.visible_rows();
                if let Some(r_idx) = rows.iter().position(|r| *r == TreeRow::Token(idx)) {
                    self.selected_row = r_idx;
                }
            }
        }
        let rows = self.visible_rows();
        if self.selected_row >= rows.len() {
            self.selected_row = rows.len().saturating_sub(1);
        }
        if self.selected_idx >= self.tokens.len() {
            self.selected_idx = 0;
        }
        self.sync_selected_idx_from_row(&rows);
    }

    /// Returns `true` when at least one widget token, clock group, or plugin group is populated under `Widgets:`.
    pub fn has_widget_tokens(&self) -> bool {
        !self.clock_widgets.is_empty()
            || !self.plugin_widgets.is_empty()
            || self
                .tokens
                .iter()
                .any(|t| t.category() == TokenCategory::Widgets)
    }

    /// Toggles the collapsible `<clock-id>` sub-group under `Widgets:`.
    pub fn toggle_clock_group(&mut self, clock_idx: usize) {
        if let Some(cw) = self.clock_widgets.get(clock_idx) {
            let id = cw.id.clone();
            if !self.expanded_clocks.remove(&id) {
                self.expanded_clocks.insert(id);
            }
            self.scroll_follow_selection = true;
        }
    }

    /// Toggles the collapsible `<plugin-id>` sub-group under `Widgets:`.
    pub fn toggle_plugin_group(&mut self, plugin_idx: usize) {
        if let Some(pw) = self.plugin_widgets.get(plugin_idx) {
            let id = pw.id.clone();
            if !self.expanded_plugins.remove(&id) {
                self.expanded_plugins.insert(id);
            }
            self.scroll_follow_selection = true;
        }
    }

    /// Expands `Widgets:` and the `<plugin-id>` sub-group and selects its first attribute (or group header).
    pub fn select_widget_plugin(&mut self, plugin_id: &str) -> bool {
        let norm = plugin_id.trim().to_ascii_lowercase();
        let Some(p_idx) = self.plugin_widgets.iter().position(|p| p.id == norm) else {
            return false;
        };
        self.expanded_categories.insert(TokenCategory::Widgets);
        self.expanded_plugins.insert(norm.clone());
        let rows = self.visible_rows();
        if let Some(first_tok_idx) = self.tokens.iter().position(|t| {
            matches!(&t.kind, TokenKind::WidgetPluginAttr { plugin_id: pid, .. } if pid == &norm)
        }) {
            if let Some(r_idx) = rows
                .iter()
                .position(|r| *r == TreeRow::Token(first_tok_idx))
            {
                self.selected_row = r_idx;
                self.selected_idx = first_tok_idx;
                self.scroll_follow_selection = true;
                return true;
            }
        }
        if let Some(r_idx) = rows.iter().position(|r| *r == TreeRow::PluginGroup(p_idx)) {
            self.selected_row = r_idx;
            self.scroll_follow_selection = true;
            return true;
        }
        false
    }

    /// Returns the theme override value for `widget-plugins.<plugin_id>.<attr>`, if set.
    pub fn widget_plugin_override(&self, plugin_id: &str, attr: &str) -> Option<&str> {
        let norm_id = plugin_id.trim().to_ascii_lowercase();
        let wp = self.current_theme.widget_plugins.as_ref()?.get(&norm_id)?;
        wp.attrs
            .get(attr)
            .or_else(|| {
                wp.attrs
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(attr))
                    .map(|(_, v)| v)
            })
            .map(String::as_str)
    }

    /// Returns the layout `<div>` default value for `<plugin_id>.<attr>`, if declared.
    pub fn widget_plugin_layout_default(&self, plugin_id: &str, attr: &str) -> Option<&str> {
        let norm_id = plugin_id.trim().to_ascii_lowercase();
        let pw = self.plugin_widgets.iter().find(|p| p.id == norm_id)?;
        pw.attrs
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(attr))
            .map(|(_, v)| v.as_str())
    }

    /// Returns the parsed [`PluginVarConstraint`] from a sibling `data-<name>-valid`
    /// attribute on `<plugin_id>`, if declared.
    pub fn widget_plugin_var_constraint(
        &self,
        plugin_id: &str,
        attr: &str,
    ) -> Option<PluginVarConstraint> {
        let lower = attr.trim().to_ascii_lowercase();
        if lower == "data-if"
            || !lower.starts_with("data-")
            || lower.len() <= 5
            || bashmenu_tui::is_plugin_var_valid_attr(&lower)
        {
            return None;
        }
        let valid_attr = format!("{lower}-valid");
        let spec = self.widget_plugin_layout_default(plugin_id, &valid_attr)?;
        PluginVarConstraint::parse(spec)
    }

    /// Returns `true` when `token` supports inline `[-]` / `[+]` stepping in the sidebar.
    pub fn is_stepper_token(&self, token: &TokenItem) -> bool {
        if token.is_tint_opacity_stepper() {
            return true;
        }
        if let TokenKind::WidgetPluginAttr { plugin_id, attr } = &token.kind {
            return self.widget_plugin_var_constraint(plugin_id, attr).is_some();
        }
        false
    }

    /// Steps a constrained `data-*` plugin variable up (`direction > 0`) or down (`direction < 0`).
    pub fn step_widget_plugin_constrained_attr(
        &mut self,
        plugin_id: &str,
        attr: &str,
        direction: i8,
    ) -> bool {
        let Some(constraint) = self.widget_plugin_var_constraint(plugin_id, attr) else {
            return false;
        };
        let current = self
            .widget_plugin_override(plugin_id, attr)
            .or_else(|| self.widget_plugin_layout_default(plugin_id, attr))
            .unwrap_or("");
        let next = constraint.step_value(current, direction);
        self.set_widget_plugin_attr(plugin_id, attr, Some(next));
        true
    }

    /// Sets or clears (`None`) `widget-plugins.<plugin_id>.<attr>`, pruning empty maps.
    pub fn set_widget_plugin_attr(&mut self, plugin_id: &str, attr: &str, value: Option<String>) {
        let norm_id = plugin_id.trim().to_ascii_lowercase();
        if norm_id.is_empty() {
            return;
        }
        match value {
            Some(v) => {
                let map = self
                    .current_theme
                    .widget_plugins
                    .get_or_insert_with(Default::default);
                let cfg = map.entry(norm_id).or_default();
                cfg.attrs.insert(attr.to_string(), v);
            }
            None => {
                if let Some(map) = self.current_theme.widget_plugins.as_mut() {
                    if let Some(cfg) = map.get_mut(&norm_id) {
                        let exact_keys: Vec<String> = cfg
                            .attrs
                            .keys()
                            .filter(|k| k.eq_ignore_ascii_case(attr))
                            .cloned()
                            .collect();
                        for k in exact_keys {
                            cfg.attrs.remove(&k);
                        }
                        if cfg.is_empty() {
                            map.remove(&norm_id);
                        }
                    }
                    if map.is_empty() {
                        self.current_theme.widget_plugins = None;
                    }
                }
            }
        }
        self.is_modified = true;
    }

    /// Resolves the effective percentage (`0..=100`) for a plugin `tint` / `tint-opacity` attribute.
    fn effective_widget_plugin_tint_pct(&self, plugin_id: &str, attr: &str) -> u8 {
        self.widget_plugin_override(plugin_id, attr)
            .or_else(|| self.widget_plugin_layout_default(plugin_id, attr))
            .and_then(|s| {
                s.trim()
                    .strip_suffix('%')
                    .unwrap_or(s.trim())
                    .trim()
                    .parse::<u16>()
                    .ok()
            })
            .unwrap_or(0)
            .min(100) as u8
    }

    /// Adjusts a plugin `tint` / `tint-opacity` attribute by `delta` percentage points (clamped `0..=100`).
    pub fn adjust_widget_plugin_tint(&mut self, plugin_id: &str, attr: &str, delta: i16) -> u8 {
        let cur = self.effective_widget_plugin_tint_pct(plugin_id, attr) as i16;
        let next = (cur + delta).clamp(0, 100) as u8;
        self.set_widget_plugin_attr(plugin_id, attr, Some(format!("{next}%")));
        self.status_message = format!("Plugin '{plugin_id}' {attr} set to {next}%");
        next
    }

    /// Cycles cyclable plugin `<div>` attributes (`tint`, `tint-borders`, `token`, `align`, `border`).
    pub fn cycle_widget_plugin_attr(&mut self, plugin_id: &str, attr: &str) {
        let norm = attr.trim().to_ascii_lowercase();
        let cur = self
            .widget_plugin_override(plugin_id, attr)
            .map(str::to_string);
        match norm.as_str() {
            "tint" | "tint-opacity" => {
                let cur_pct = self.effective_widget_plugin_tint_pct(plugin_id, attr);
                let next = if cur_pct >= 100 {
                    0
                } else {
                    (cur_pct + 5).min(100)
                };
                self.set_widget_plugin_attr(plugin_id, attr, Some(format!("{next}%")));
                self.status_message = format!("Plugin '{plugin_id}' {attr} set to {next}%");
            }
            "tint-borders" => {
                let next = match cur.as_deref().map(str::to_ascii_lowercase).as_deref() {
                    None => Some("true".to_string()),
                    Some("true") => Some("false".to_string()),
                    _ => None,
                };
                self.set_widget_plugin_attr(plugin_id, attr, next);
            }
            "token" | "color-token" | "active-token" => {
                let candidates = [
                    "text",
                    "accent",
                    "title",
                    "highlight",
                    "footer",
                    "gutter",
                    "help_text",
                    "plugin",
                    "divider",
                ];
                let next = match cur.as_deref() {
                    None => Some(candidates[0].to_string()),
                    Some(c) => {
                        let pos = candidates.iter().position(|x| x.eq_ignore_ascii_case(c));
                        match pos {
                            Some(i) if i + 1 < candidates.len() => {
                                Some(candidates[i + 1].to_string())
                            }
                            _ => None,
                        }
                    }
                };
                self.set_widget_plugin_attr(plugin_id, attr, next);
            }
            "align" => {
                let candidates = ["left", "center", "right"];
                let next = match cur.as_deref() {
                    None => Some(candidates[0].to_string()),
                    Some(c) => {
                        let pos = candidates.iter().position(|x| x.eq_ignore_ascii_case(c));
                        match pos {
                            Some(i) if i + 1 < candidates.len() => {
                                Some(candidates[i + 1].to_string())
                            }
                            _ => None,
                        }
                    }
                };
                self.set_widget_plugin_attr(plugin_id, attr, next);
            }
            "border" => {
                let candidates = [
                    "none", "theme", "single", "double", "rounded", "top", "bottom",
                ];
                let next = match cur.as_deref() {
                    None => Some(candidates[0].to_string()),
                    Some(c) => {
                        let pos = candidates.iter().position(|x| x.eq_ignore_ascii_case(c));
                        match pos {
                            Some(i) if i + 1 < candidates.len() => {
                                Some(candidates[i + 1].to_string())
                            }
                            _ => None,
                        }
                    }
                };
                self.set_widget_plugin_attr(plugin_id, attr, next);
            }
            _ => {}
        }
    }

    /// Expands `Widgets:` and the `<clock-id>` sub-group and selects its first attribute (or group header).
    pub fn select_widget_clock(&mut self, clock_id: &str) -> bool {
        let norm = clock_id.trim().to_ascii_lowercase();
        let Some(c_idx) = self.clock_widgets.iter().position(|c| c.id == norm) else {
            return false;
        };
        self.expanded_categories.insert(TokenCategory::Widgets);
        self.expanded_clocks.insert(norm.clone());
        let rows = self.visible_rows();
        if let Some(first_tok_idx) = self.tokens.iter().position(
            |t| matches!(&t.kind, TokenKind::WidgetClockAttr { clock_id: cid, .. } if cid == &norm),
        ) {
            if let Some(r_idx) = rows
                .iter()
                .position(|r| *r == TreeRow::Token(first_tok_idx))
            {
                self.selected_row = r_idx;
                self.selected_idx = first_tok_idx;
                self.scroll_follow_selection = true;
                return true;
            }
        }
        if let Some(r_idx) = rows.iter().position(|r| *r == TreeRow::ClockGroup(c_idx)) {
            self.selected_row = r_idx;
            self.scroll_follow_selection = true;
            return true;
        }
        false
    }

    /// Returns the theme override value for `widget-clocks.<clock_id>.<attr>`, if set.
    pub fn widget_clock_override(&self, clock_id: &str, attr: &str) -> Option<String> {
        let norm_id = clock_id.trim().to_ascii_lowercase();
        let wc = self.current_theme.widget_clocks.as_ref()?.get(&norm_id)?;
        match attr.trim().to_ascii_lowercase().as_str() {
            "format" => wc.format.clone(),
            "seconds" => wc.seconds.map(|b| b.to_string()),
            "blink" => wc.blink.map(|b| b.to_string()),
            "font" => wc.font.clone(),
            "date" => wc.date.map(|b| b.to_string()),
            "date-font" => wc.date_font.clone(),
            "align" => wc.align.clone(),
            "color-token" => wc.color_token.clone(),
            "timezone" => wc.timezone.clone(),
            "label" => wc.label.clone(),
            "show-timezone" => wc.show_timezone.clone(),
            "label-pos" => wc.label_pos.clone(),
            _ => None,
        }
    }

    /// Returns the HTML layout default for `<object type="clock" id="<clock_id>" ...>` attribute `<attr>`.
    pub fn widget_clock_layout_default(&self, clock_id: &str, attr: &str) -> Option<String> {
        let norm_id = clock_id.trim().to_ascii_lowercase();
        let cw = self.clock_widgets.iter().find(|c| c.id == norm_id)?;
        match attr.trim().to_ascii_lowercase().as_str() {
            "format" => Some(cw.default_format.clone()),
            "seconds" => Some(cw.default_seconds.to_string()),
            "blink" => Some(cw.default_blink.to_string()),
            "font" => Some(cw.default_font.clone()),
            "date" => Some(cw.default_date.to_string()),
            "date-font" => Some(cw.default_date_font.clone()),
            "align" => Some(cw.default_align.clone()),
            "color-token" => Some(cw.default_color_token.clone()),
            "timezone" => Some(
                cw.default_timezone
                    .as_deref()
                    .unwrap_or("local")
                    .to_string(),
            ),
            "label" => Some(cw.default_label.as_deref().unwrap_or("(auto)").to_string()),
            "show-timezone" => Some(cw.default_show_timezone.clone()),
            "label-pos" => Some(cw.default_label_pos.clone()),
            _ => None,
        }
    }

    /// Sets or clears (`None`) `widget-clocks.<clock_id>.<attr>`, pruning empty maps.
    pub fn set_widget_clock_attr(&mut self, clock_id: &str, attr: &str, value: Option<String>) {
        let norm_id = clock_id.trim().to_ascii_lowercase();
        if norm_id.is_empty() {
            return;
        }
        let norm_attr = attr.trim().to_ascii_lowercase();
        let parse_bool_opt = |v: &str| match v.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => Some(true),
            "false" | "0" | "no" => Some(false),
            _ => None,
        };
        match value.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(v) => {
                let map = self
                    .current_theme
                    .widget_clocks
                    .get_or_insert_with(Default::default);
                let entry = map.entry(norm_id.clone()).or_default();
                match norm_attr.as_str() {
                    "format" => entry.format = Some(v.to_string()),
                    "seconds" => entry.seconds = parse_bool_opt(v),
                    "blink" => entry.blink = parse_bool_opt(v),
                    "font" => entry.font = Some(v.to_string()),
                    "date" => entry.date = parse_bool_opt(v),
                    "date-font" => entry.date_font = Some(v.to_string()),
                    "align" => entry.align = Some(v.to_string()),
                    "color-token" => entry.color_token = Some(v.to_string()),
                    "timezone" => entry.timezone = Some(v.to_string()),
                    "label" => entry.label = Some(v.to_string()),
                    "show-timezone" => entry.show_timezone = Some(v.to_string()),
                    "label-pos" => entry.label_pos = Some(v.to_string()),
                    _ => {}
                }
                if entry.is_empty() {
                    map.remove(&norm_id);
                }
                if map.is_empty() {
                    self.current_theme.widget_clocks = None;
                }
                self.status_message = format!("Clock '{norm_id}.{norm_attr}' set to '{v}'");
            }
            None => {
                if let Some(map) = self.current_theme.widget_clocks.as_mut() {
                    if let Some(entry) = map.get_mut(&norm_id) {
                        match norm_attr.as_str() {
                            "format" => entry.format = None,
                            "seconds" => entry.seconds = None,
                            "blink" => entry.blink = None,
                            "font" => entry.font = None,
                            "date" => entry.date = None,
                            "date-font" => entry.date_font = None,
                            "align" => entry.align = None,
                            "color-token" => entry.color_token = None,
                            "timezone" => entry.timezone = None,
                            "label" => entry.label = None,
                            "show-timezone" => entry.show_timezone = None,
                            "label-pos" => entry.label_pos = None,
                            _ => {}
                        }
                        if entry.is_empty() {
                            map.remove(&norm_id);
                        }
                    }
                    if map.is_empty() {
                        self.current_theme.widget_clocks = None;
                    }
                }
                self.status_message =
                    format!("Clock '{norm_id}.{norm_attr}' reset to auto (layout default)");
            }
        }
        self.is_modified = true;
    }

    /// Cycles a `widget-clocks.<clock_id>.<attr>` override for discrete attributes.
    pub fn cycle_widget_clock_attr(&mut self, clock_id: &str, attr: &str) {
        let norm_attr = attr.trim().to_ascii_lowercase();
        let cur = self.widget_clock_override(clock_id, &norm_attr);
        let def = self.widget_clock_layout_default(clock_id, &norm_attr);
        let cycle_list = |candidates: &[&str], fallback_def: &str| -> Option<String> {
            match cur.as_deref() {
                None => {
                    let d = def.as_deref().unwrap_or(fallback_def);
                    let idx = candidates
                        .iter()
                        .position(|c| c.eq_ignore_ascii_case(d))
                        .unwrap_or(0);
                    Some(candidates[(idx + 1) % candidates.len()].to_string())
                }
                Some(v) => match candidates.iter().position(|c| c.eq_ignore_ascii_case(v)) {
                    Some(i) if i + 1 < candidates.len() => Some(candidates[i + 1].to_string()),
                    Some(_) => None,
                    None => Some(candidates[0].to_string()),
                },
            }
        };
        let cycle_bool = |fallback_def: bool| -> Option<String> {
            let def_b = def
                .as_deref()
                .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes"))
                .unwrap_or(fallback_def);
            let cur_b = cur
                .as_deref()
                .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes"));
            match cur_b {
                None => Some((!def_b).to_string()),
                Some(v) if v != def_b => Some(def_b.to_string()),
                Some(_) => None,
            }
        };
        let next = match norm_attr.as_str() {
            "format" => cycle_list(&["12h", "24h"], "24h"),
            "seconds" => cycle_bool(true),
            "blink" => cycle_bool(true),
            "font" => {
                let clock_fonts: Vec<&'static str> =
                    bashmenu_tui::big_font::BigFontStyle::CLOCK_CYCLE
                        .iter()
                        .map(|s| s.name())
                        .collect();
                cycle_list(&clock_fonts, "led")
            }
            "date" => cycle_bool(false),
            "date-font" => {
                let date_fonts: Vec<&'static str> = std::iter::once("plain")
                    .chain(
                        bashmenu_tui::unicode_font::UnicodeFont::ALL
                            .iter()
                            .map(|u| u.name()),
                    )
                    .collect();
                cycle_list(&date_fonts, "plain")
            }
            "align" => cycle_list(&["left", "center", "right"], "left"),
            "color-token" => cycle_list(
                &[
                    "accent",
                    "title",
                    "text",
                    "highlight",
                    "shortcut_key",
                    "plugin",
                    "help_text",
                    "gutter",
                    "footer",
                ],
                "accent",
            ),
            "show-timezone" => cycle_list(&["auto", "true", "false"], "auto"),
            "label-pos" => cycle_list(
                &["inline", "top", "bottom", "left", "right", "start", "end"],
                "inline",
            ),
            _ => return,
        };
        self.set_widget_clock_attr(clock_id, &norm_attr, next);
    }

    /// Computes the list of currently visible sidebar rows based on expanded categories.
    pub fn visible_rows(&self) -> Vec<TreeRow> {
        let mut rows = Vec::new();
        for cat in TokenCategory::ALL {
            if cat == TokenCategory::Widgets && !self.has_widget_tokens() {
                continue;
            }
            rows.push(TreeRow::Category(cat));
            if self.expanded_categories.contains(&cat) {
                if cat == TokenCategory::Colors && self.tinted_id_count() > 0 {
                    rows.push(TreeRow::TintGroup);
                    if self.tinted_expanded {
                        let mut pushed_tinted = false;
                        for (idx, token) in self.tokens.iter().enumerate() {
                            if token.is_tinted_group() {
                                rows.push(TreeRow::Token(idx));
                                pushed_tinted = true;
                            }
                        }
                        if pushed_tinted {
                            rows.push(TreeRow::Divider);
                        }
                    }
                }
                let bg_type = self.effective_background_type();
                let show_grad = self.uses_gradient_background();
                for (idx, token) in self.tokens.iter().enumerate() {
                    if token.category() == cat
                        && !token.is_tinted_group()
                        && !matches!(
                            token.kind,
                            TokenKind::WidgetClockAttr { .. } | TokenKind::WidgetPluginAttr { .. }
                        )
                    {
                        let visible = match token.kind {
                            TokenKind::WallpaperImage
                            | TokenKind::WallpaperOpacity
                            | TokenKind::WallpaperScaling
                            | TokenKind::WallpaperClustering
                            | TokenKind::WallpaperQuantization
                            | TokenKind::WallpaperFallback => bg_type == BackgroundType::Image,
                            TokenKind::WallpaperRenderer | TokenKind::WallpaperMode => {
                                bg_type == BackgroundType::Image
                                    || bg_type == BackgroundType::Gradient
                            }
                            TokenKind::GradientStart
                            | TokenKind::GradientEnd
                            | TokenKind::GradientDirection
                            | TokenKind::GradientStyle => show_grad,
                            _ => true,
                        };
                        if visible {
                            rows.push(TreeRow::Token(idx));
                        }
                    }
                }
                if cat == TokenCategory::Widgets {
                    for (c_idx, cw) in self.clock_widgets.iter().enumerate() {
                        rows.push(TreeRow::ClockGroup(c_idx));
                        if self.expanded_clocks.contains(&cw.id) {
                            for (idx, token) in self.tokens.iter().enumerate() {
                                if matches!(
                                    &token.kind,
                                    TokenKind::WidgetClockAttr { clock_id, .. } if clock_id == &cw.id
                                ) {
                                    rows.push(TreeRow::Token(idx));
                                }
                            }
                        }
                    }
                    for (p_idx, pw) in self.plugin_widgets.iter().enumerate() {
                        rows.push(TreeRow::PluginGroup(p_idx));
                        if self.expanded_plugins.contains(&pw.id) {
                            for (idx, token) in self.tokens.iter().enumerate() {
                                if matches!(
                                    &token.kind,
                                    TokenKind::WidgetPluginAttr { plugin_id, .. } if plugin_id == &pw.id
                                ) {
                                    rows.push(TreeRow::Token(idx));
                                }
                            }
                        }
                    }
                }
            }
        }
        rows
    }

    /// Returns `true` if the specified category section is currently expanded.
    pub fn is_category_expanded(&self, cat: TokenCategory) -> bool {
        self.expanded_categories.contains(&cat)
    }

    /// Expands the specified category in the sidebar tree.
    pub fn expand_category(&mut self, cat: TokenCategory) {
        self.expanded_categories.insert(cat);
        self.scroll_follow_selection = true;
    }

    /// Collapses the specified category in the sidebar tree.
    pub fn collapse_category(&mut self, cat: TokenCategory) {
        self.expanded_categories.remove(&cat);
        let rows = self.visible_rows();
        if self.selected_row >= rows.len() {
            self.selected_row = rows.len().saturating_sub(1);
        }
        if self.expanded_categories.is_empty() {
            self.selected_idx = 0;
            self.scroll_offset = 0;
        } else if self.scroll_offset > self.selected_row {
            self.scroll_offset = self.selected_row;
        }
        self.scroll_follow_selection = true;
        self.sync_selected_idx_from_row(&rows);
    }

    /// Toggles the expansion state of the specified category.
    pub fn toggle_category(&mut self, cat: TokenCategory) {
        if self.expanded_categories.contains(&cat) {
            self.collapse_category(cat);
        } else {
            self.expand_category(cat);
        }
    }

    /// Synchronizes `selected_idx` to the token pointed to by the currently selected tree row.
    fn sync_selected_idx_from_row(&mut self, rows: &[TreeRow]) {
        if let Some(TreeRow::Token(idx)) = rows.get(self.selected_row) {
            self.selected_idx = *idx;
        }
    }

    /// Selects the visible row at the given index, synchronizing selected token index.
    /// If `row_idx` points to a non-selectable `TreeRow::Divider`, nudges to the nearest
    /// selectable row.
    pub fn select_visible_row(&mut self, row_idx: usize) {
        let rows = self.visible_rows();
        if rows.is_empty() {
            return;
        }
        let mut target = row_idx.min(rows.len().saturating_sub(1));
        if matches!(rows.get(target), Some(TreeRow::Divider)) {
            if target + 1 < rows.len() {
                target += 1;
            } else {
                target = target.saturating_sub(1);
            }
        }
        self.selected_row = target;
        self.scroll_follow_selection = true;
        self.sync_selected_idx_from_row(&rows);
    }

    /// Moves `selected_row` by `delta` (positive or negative), skipping over
    /// non-selectable `TreeRow::Divider` rows in the direction of movement.
    pub fn move_selected_row(&mut self, delta: isize) {
        let rows = self.visible_rows();
        if rows.is_empty() {
            return;
        }
        let max_idx = rows.len() - 1;
        let mut target = (self.selected_row as isize + delta).clamp(0, max_idx as isize) as usize;
        if matches!(rows.get(target), Some(TreeRow::Divider)) {
            if delta < 0 {
                while target > 0 && matches!(rows.get(target), Some(TreeRow::Divider)) {
                    target -= 1;
                }
            } else {
                while target < max_idx && matches!(rows.get(target), Some(TreeRow::Divider)) {
                    target += 1;
                }
            }
        }
        if !matches!(rows.get(target), Some(TreeRow::Divider)) {
            self.selected_row = target;
            self.scroll_follow_selection = true;
            self.sync_selected_idx_from_row(&rows);
        }
    }

    /// Scrolls the sidebar viewport upward by `lines` without moving `selected_row`.
    pub fn scroll_sidebar_up(&mut self, lines: usize) {
        self.scroll_offset = self.scroll_offset.saturating_sub(lines);
        self.scroll_follow_selection = false;
    }

    /// Scrolls the sidebar viewport downward by `lines` without moving `selected_row`.
    pub fn scroll_sidebar_down(&mut self, lines: usize, viewport_h: usize) {
        let max_scroll = self.visible_rows().len().saturating_sub(viewport_h);
        self.scroll_offset = (self.scroll_offset + lines).min(max_scroll);
        self.scroll_follow_selection = false;
    }

    /// Returns the currently selected TokenItem, if the active tree row points to a token
    /// (or falls back to `self.tokens[self.selected_idx]`).
    pub fn current_selected_token(&self) -> Option<&TokenItem> {
        let rows = self.visible_rows();
        if let Some(TreeRow::Token(idx)) = rows.get(self.selected_row) {
            self.tokens.get(*idx)
        } else {
            self.tokens.get(self.selected_idx)
        }
    }

    /// Handles Right arrow key navigation (expanding categories or descending into tokens).
    pub fn handle_right_key(&mut self) -> bool {
        let rows = self.visible_rows();
        match rows.get(self.selected_row).copied() {
            Some(TreeRow::Category(cat)) => {
                if !self.expanded_categories.contains(&cat) {
                    self.expand_category(cat);
                    return true;
                } else if self.selected_row + 1 < self.visible_rows().len() {
                    self.select_visible_row(self.selected_row + 1);
                    return true;
                }
            }
            Some(TreeRow::TintGroup) => {
                if !self.tinted_expanded {
                    self.tinted_expanded = true;
                    self.scroll_follow_selection = true;
                    return true;
                } else if self.selected_row + 1 < self.visible_rows().len() {
                    self.select_visible_row(self.selected_row + 1);
                    return true;
                }
            }
            Some(TreeRow::ClockGroup(c_idx)) => {
                if let Some(cw) = self.clock_widgets.get(c_idx) {
                    let id = cw.id.clone();
                    if !self.expanded_clocks.contains(&id) {
                        self.expanded_clocks.insert(id);
                        self.scroll_follow_selection = true;
                        return true;
                    } else if self.selected_row + 1 < self.visible_rows().len() {
                        self.select_visible_row(self.selected_row + 1);
                        return true;
                    }
                }
            }
            Some(TreeRow::PluginGroup(p_idx)) => {
                if let Some(pw) = self.plugin_widgets.get(p_idx) {
                    let id = pw.id.clone();
                    if !self.expanded_plugins.contains(&id) {
                        self.expanded_plugins.insert(id);
                        self.scroll_follow_selection = true;
                        return true;
                    } else if self.selected_row + 1 < self.visible_rows().len() {
                        self.select_visible_row(self.selected_row + 1);
                        return true;
                    }
                }
            }
            _ => {}
        }
        false
    }

    /// Handles Left arrow key navigation (collapsing categories or ascending to header).
    pub fn handle_left_key(&mut self) -> bool {
        let rows = self.visible_rows();
        match rows.get(self.selected_row).copied() {
            Some(TreeRow::Category(cat)) => {
                if self.expanded_categories.contains(&cat) {
                    self.collapse_category(cat);
                    return true;
                }
            }
            Some(TreeRow::TintGroup) => {
                if self.tinted_expanded {
                    self.tinted_expanded = false;
                    self.scroll_follow_selection = true;
                    return true;
                } else {
                    self.collapse_category(TokenCategory::Colors);
                    let new_rows = self.visible_rows();
                    if let Some(pos) = new_rows
                        .iter()
                        .position(|r| *r == TreeRow::Category(TokenCategory::Colors))
                    {
                        self.selected_row = pos;
                    }
                    self.scroll_follow_selection = true;
                    return true;
                }
            }
            Some(TreeRow::ClockGroup(c_idx)) => {
                if let Some(cw) = self.clock_widgets.get(c_idx) {
                    let id = cw.id.clone();
                    if self.expanded_clocks.remove(&id) {
                        self.scroll_follow_selection = true;
                        return true;
                    }
                }
                self.collapse_category(TokenCategory::Widgets);
                let new_rows = self.visible_rows();
                if let Some(pos) = new_rows
                    .iter()
                    .position(|r| *r == TreeRow::Category(TokenCategory::Widgets))
                {
                    self.selected_row = pos;
                }
                self.scroll_follow_selection = true;
                return true;
            }
            Some(TreeRow::PluginGroup(p_idx)) => {
                if let Some(pw) = self.plugin_widgets.get(p_idx) {
                    let id = pw.id.clone();
                    if self.expanded_plugins.remove(&id) {
                        self.scroll_follow_selection = true;
                        return true;
                    }
                }
                self.collapse_category(TokenCategory::Widgets);
                let new_rows = self.visible_rows();
                if let Some(pos) = new_rows
                    .iter()
                    .position(|r| *r == TreeRow::Category(TokenCategory::Widgets))
                {
                    self.selected_row = pos;
                }
                self.scroll_follow_selection = true;
                return true;
            }
            Some(TreeRow::Token(idx)) => {
                if let TokenKind::WidgetClockAttr { ref clock_id, .. } = self.tokens[idx].kind {
                    let cid = clock_id.clone();
                    self.expanded_clocks.remove(&cid);
                    if let Some(c_idx) = self.clock_widgets.iter().position(|c| c.id == cid) {
                        let new_rows = self.visible_rows();
                        if let Some(pos) = new_rows
                            .iter()
                            .position(|r| *r == TreeRow::ClockGroup(c_idx))
                        {
                            self.selected_row = pos;
                        }
                    }
                    self.scroll_follow_selection = true;
                    return true;
                }
                if let TokenKind::WidgetPluginAttr { ref plugin_id, .. } = self.tokens[idx].kind {
                    let pid = plugin_id.clone();
                    self.expanded_plugins.remove(&pid);
                    if let Some(p_idx) = self.plugin_widgets.iter().position(|p| p.id == pid) {
                        let new_rows = self.visible_rows();
                        if let Some(pos) = new_rows
                            .iter()
                            .position(|r| *r == TreeRow::PluginGroup(p_idx))
                        {
                            self.selected_row = pos;
                        }
                    }
                    self.scroll_follow_selection = true;
                    return true;
                }
                if self.tokens[idx].is_tinted_group() {
                    self.tinted_expanded = false;
                    let new_rows = self.visible_rows();
                    if let Some(pos) = new_rows.iter().position(|r| *r == TreeRow::TintGroup) {
                        self.selected_row = pos;
                    }
                    self.scroll_follow_selection = true;
                    return true;
                }
                let cat = self.tokens[idx].category();
                self.collapse_category(cat);
                let new_rows = self.visible_rows();
                if let Some(cat_pos) = new_rows.iter().position(|r| *r == TreeRow::Category(cat)) {
                    self.selected_row = cat_pos;
                }
                self.scroll_follow_selection = true;
                return true;
            }
            Some(TreeRow::Divider) | None => {}
        }
        false
    }

    /// Adjusts viewport scroll offset so selected row remains visible when following selection.
    pub fn adjust_scroll(&mut self, viewport_h: usize) {
        if viewport_h == 0 {
            return;
        }
        let rows = self.visible_rows();
        if self.scroll_follow_selection {
            let active_pos = if self.expanded_categories.is_empty() && self.selected_idx > 0 {
                // Backward compatibility when tests set selected_idx directly without expanding tree
                self.selected_idx
            } else {
                self.selected_row.min(rows.len().saturating_sub(1))
            };
            if active_pos < self.scroll_offset {
                self.scroll_offset = active_pos;
            } else if active_pos >= self.scroll_offset + viewport_h {
                self.scroll_offset = active_pos.saturating_sub(viewport_h - 1);
            }
        }
        if !self.expanded_categories.is_empty() || !self.scroll_follow_selection {
            let max_scroll = rows.len().saturating_sub(viewport_h);
            if self.scroll_offset > max_scroll {
                self.scroll_offset = max_scroll;
            }
        }
    }

    /// Returns `true` when the hardcoded, non-deletable built-in `[ default ]`
    /// theme is currently selected in the editor.
    pub fn is_builtin_default(&self) -> bool {
        bashmenu_core::is_default_theme_spec(&self.current_name)
    }

    /// Saves all loaded themes to `bashmenu.themes` on disk in alphabetical order.
    pub fn save_to_disk(&mut self) -> Result<()> {
        if self.is_builtin_default() {
            anyhow::bail!("Cannot overwrite built-in '[ default ]' theme; use Save As");
        }
        self.themes
            .insert(self.current_name.clone(), self.current_theme.clone());
        save_themes(&self.themes_path, &self.themes)?;
        self.is_modified = false;
        self.status_message = format!("Saved theme '{}' directly to disk", self.current_name);
        Ok(())
    }

    /// Constructs a clean monochrome baseline theme.
    pub fn create_monochrome_theme() -> Theme {
        Theme::monochrome()
    }

    /// Creates a new theme using the given name and monochrome baseline.
    pub fn create_theme(&mut self, name: &str) -> std::result::Result<(), String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("Theme name cannot be empty".to_string());
        }
        if self.themes.contains_key(trimmed) {
            return Err(format!("Theme '{}' already exists", trimmed));
        }
        if self.is_modified && !self.is_builtin_default() {
            self.themes
                .insert(self.current_name.clone(), self.current_theme.clone());
        }
        let new_theme = Theme::monochrome();
        self.themes.insert(trimmed.to_string(), new_theme.clone());
        self.current_name = trimmed.to_string();
        self.current_theme = new_theme;
        self.name_input.set_text(&self.current_name);
        self.is_modified = true;
        self.status_message = format!(
            "Created new theme '{}' (monochrome base)",
            self.current_name
        );
        Ok(())
    }

    /// Deletes the named theme from the collection and updates disk storage.
    ///
    /// Users may delete all custom themes from `bashmenu.themes`; the built-in
    /// `[ default ]` theme cannot be deleted and serves as the automatic fallback.
    pub fn delete_theme(&mut self, name: &str) -> std::result::Result<(), String> {
        if bashmenu_core::is_default_theme_spec(name) {
            return Err("Cannot delete the built-in '[ default ]' theme".to_string());
        }
        self.themes.remove(name);
        if self.current_name == name {
            let next_name = if self.themes.contains_key("dracula") {
                "dracula".to_string()
            } else {
                let mut sorted: Vec<_> = self.themes.keys().cloned().collect();
                sorted.sort_by(|a, b| {
                    a.to_ascii_lowercase()
                        .cmp(&b.to_ascii_lowercase())
                        .then_with(|| a.cmp(b))
                });
                sorted
                    .into_iter()
                    .next()
                    .unwrap_or_else(|| bashmenu_core::DEFAULT_THEME_LABEL.to_string())
            };
            self.current_name = next_name.clone();
            self.current_theme = if bashmenu_core::is_default_theme_spec(&next_name) {
                Theme::builtin_default()
            } else {
                self.themes
                    .get(&next_name)
                    .cloned()
                    .unwrap_or_else(Theme::builtin_default)
            };
            self.name_input.set_text(&self.current_name);
        }
        save_themes(&self.themes_path, &self.themes)
            .map_err(|e| format!("Failed to save themes after deletion: {}", e))?;
        self.is_modified = false;
        self.status_message = format!("Deleted theme '{}'", name);
        Ok(())
    }

    /// Renames the active theme in memory.
    pub fn rename_theme(&mut self, new_name: &str) -> std::result::Result<(), String> {
        if self.is_builtin_default() {
            return Err(
                "Cannot rename the built-in '[ default ]' theme; use Save As instead".to_string(),
            );
        }
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return Err("Theme name cannot be empty".to_string());
        }
        if bashmenu_core::is_random_theme_spec(trimmed) {
            return Err("Theme name cannot be reserved keyword 'Random'".to_string());
        }
        if bashmenu_core::is_default_theme_spec(trimmed) {
            return Err("Theme name cannot be reserved '[ default ]'".to_string());
        }
        if trimmed == self.current_name {
            self.name_input.set_text(&self.current_name);
            return Ok(());
        }
        if self.themes.contains_key(trimmed) {
            return Err(format!("Theme '{}' already exists", trimmed));
        }
        self.themes.remove(&self.current_name);
        self.themes
            .insert(trimmed.to_string(), self.current_theme.clone());
        self.current_name = trimmed.to_string();
        self.name_input.set_text(&self.current_name);
        self.is_modified = true;
        self.status_message = format!("Renamed theme to '{}'", trimmed);
        Ok(())
    }

    /// Saves the active theme under a new name and commits to disk.
    pub fn save_as_theme(&mut self, new_name: &str) -> std::result::Result<(), String> {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return Err("Theme name cannot be empty".to_string());
        }
        if bashmenu_core::is_random_theme_spec(trimmed) {
            return Err("Theme name cannot be reserved keyword 'Random'".to_string());
        }
        if bashmenu_core::is_default_theme_spec(trimmed) {
            return Err("Theme name cannot be reserved '[ default ]'".to_string());
        }
        self.themes
            .insert(trimmed.to_string(), self.current_theme.clone());
        self.current_name = trimmed.to_string();
        self.name_input.set_text(&self.current_name);
        save_themes(&self.themes_path, &self.themes)
            .map_err(|e| format!("Failed to save theme: {}", e))?;
        self.is_modified = false;
        self.status_message = format!("Saved as new theme '{}'", trimmed);
        Ok(())
    }

    /// Switches the active editing target to the specified theme.
    pub fn switch_theme(&mut self, name: &str) -> bool {
        if bashmenu_core::is_default_theme_spec(name) {
            if self.is_modified && !self.is_builtin_default() {
                self.themes
                    .insert(self.current_name.clone(), self.current_theme.clone());
            }
            self.current_name = bashmenu_core::DEFAULT_THEME_LABEL.to_string();
            self.current_theme = Theme::builtin_default();
            self.name_input.set_text(&self.current_name);
            self.is_modified = false;
            self.status_message = format!("Switched to theme '{}'", self.current_name);
            return true;
        }
        if let Some(th) = self.themes.get(name).cloned() {
            if self.is_modified && !self.is_builtin_default() {
                self.themes
                    .insert(self.current_name.clone(), self.current_theme.clone());
            }
            self.current_name = name.to_string();
            self.current_theme = th;
            self.name_input.set_text(&self.current_name);
            self.is_modified = false;
            self.status_message = format!("Switched to theme '{}'", name);
            true
        } else {
            false
        }
    }

    /// Cycles forward or backward through `[ default ]` and alphabetically sorted themes.
    pub fn cycle_theme(&mut self, forward: bool) {
        let mut sorted: Vec<_> = self
            .themes
            .keys()
            .filter(|k| !bashmenu_core::is_default_theme_spec(k))
            .cloned()
            .collect();
        sorted.sort_by(|a, b| {
            a.to_ascii_lowercase()
                .cmp(&b.to_ascii_lowercase())
                .then_with(|| a.cmp(b))
        });
        sorted.insert(0, bashmenu_core::DEFAULT_THEME_LABEL.to_string());
        if let Some(pos) = sorted.iter().position(|k| k == &self.current_name) {
            let next_idx = if forward {
                (pos + 1) % sorted.len()
            } else if pos == 0 {
                sorted.len().saturating_sub(1)
            } else {
                pos - 1
            };
            self.switch_theme(&sorted[next_idx]);
        } else if let Some(first) = sorted.first() {
            self.switch_theme(first);
        }
    }

    /// Focuses/selects the token corresponding to the given style or border key,
    /// automatically expanding its parent category node and focusing the row in the tree.
    pub fn select_token_by_key(&mut self, key: &str) -> bool {
        // 1. Exact match first
        let matched_idx = self
            .tokens
            .iter()
            .position(|t| match &t.kind {
                TokenKind::Color(k) => k == key,
                TokenKind::Border(k) => k == key,
                TokenKind::Layout => key == "layout",
                TokenKind::NoteLayout => key == "note_layout",
                TokenKind::MenuEditLayout => key == "menuedit_layout",
                TokenKind::ShortcutEditLayout => key == "shortcutedit_layout",
                TokenKind::BashEditLayout => key == "bashedit_layout",
                TokenKind::ThemeEditLayout => key == "themeedit_layout",
                TokenKind::ModalLayout(kind) => match kind {
                    bashmenu_tui::ModalLayoutKind::Universal => key == "modal_layout",
                    bashmenu_tui::ModalLayoutKind::GridPicker => key == "gridpicker_layout",
                    bashmenu_tui::ModalLayoutKind::ColorPicker => key == "colorpicker_layout",
                    bashmenu_tui::ModalLayoutKind::FilePicker => key == "filepicker_layout",
                    bashmenu_tui::ModalLayoutKind::Background => key == "background_layout",
                    bashmenu_tui::ModalLayoutKind::SpellCheck => key == "spellcheck_layout",
                    bashmenu_tui::ModalLayoutKind::ItemEdit => key == "itemedit_layout",
                    bashmenu_tui::ModalLayoutKind::Leaders => key == "leaders_layout",
                    bashmenu_tui::ModalLayoutKind::ShortcutEdit => key == "shortcut_modal_layout",
                    bashmenu_tui::ModalLayoutKind::Mouse => key == "mouse_layout",
                    bashmenu_tui::ModalLayoutKind::Calculator => key == "calculator_layout",
                    bashmenu_tui::ModalLayoutKind::Clock => key == "clock_layout",
                    bashmenu_tui::ModalLayoutKind::DatePicker => key == "datepicker_layout",
                    bashmenu_tui::ModalLayoutKind::TimePicker => key == "timepicker_layout",
                    bashmenu_tui::ModalLayoutKind::DateTimePicker => key == "datetimepicker_layout",
                },
                TokenKind::Indicator => {
                    key == "indicator" || key == "selection_indicator" || key == "cursor_indicator"
                }
                TokenKind::DefaultIcon => {
                    key == "default_icon" || key == "icon" || key == "menu_icon"
                }
                TokenKind::StatusGutter => key == "status_gutter",
                TokenKind::DisplayIndicators => key == "display_indicators",
                TokenKind::DisplayIcons => key == "display_icons",
                TokenKind::DisplayShortcuts => key == "display_shortcuts",
                TokenKind::DisplayDividers => key == "display_dividers",
                TokenKind::TintBorders => key == "tint_borders",
                TokenKind::TintOpacity(_)
                | TokenKind::TintColor(_)
                | TokenKind::TintBordersFor(_)
                | TokenKind::WidgetClockAttr { .. } => false,
                TokenKind::DividerChar => key == "divider_char",
                TokenKind::DividerLength => key == "divider_length",
                TokenKind::MarqueeChar => key == "marquee_char",
                TokenKind::MarqueeGap => key == "marquee_gap",
                TokenKind::ToastStyle => key == "toast_style",
                TokenKind::ToastChar => key == "toast_char",
                TokenKind::BackgroundType => key == "background_type" || key == "bg_type",
                TokenKind::WallpaperRenderer => {
                    key == "wallpaper_renderer" || key == "background_renderer" || key == "renderer"
                }
                TokenKind::WallpaperImage => key == "wallpaper" || key == "wallpaper_image",
                TokenKind::WallpaperOpacity => key == "wallpaper_opacity" || key == "opacity",
                TokenKind::WallpaperScaling => key == "wallpaper_scaling" || key == "scaling",
                TokenKind::WallpaperMode => key == "wallpaper_mode" || key == "mode",
                TokenKind::WallpaperClustering => {
                    key == "wallpaper_clustering" || key == "clustering"
                }
                TokenKind::WallpaperQuantization => {
                    key == "wallpaper_quantization" || key == "quantization"
                }
                TokenKind::WallpaperFallback => {
                    key == "wallpaper_fallback" || key == "fallback_image"
                }
                TokenKind::GradientStart => key == "gradient_start",
                TokenKind::GradientEnd => key == "gradient_end",
                TokenKind::GradientDirection => key == "gradient_direction",
                TokenKind::GradientStyle => key == "gradient_style",
                TokenKind::WidgetPluginAttr { .. } => false,
            })
            .or_else(|| {
                // 2. Fallback aliases
                self.tokens.iter().position(|t| match &t.kind {
                    TokenKind::Color(k) => {
                        (k == "shortcut_key" && (key == "shortcut_gutter" || key == "shortcut"))
                            || (k == "key_color"
                                && (key == "key_assignment" || key == "shortcut_key_color"))
                            || (k == "text" && key == "content")
                            || (k == "plugin" && (key == "plugin_text" || key == "plugins"))
                            || (k == "highlight_text"
                                && (key == "highlight_fg" || key == "highlight_foreground"))
                            || (k == "background"
                                && (key == "bg" || key == "bg_color" || key == "background_color"))
                            || (k == "window_close_button"
                                && (key == "close_button" || key == "close_btn" || key == "close"))
                            || (k == "title" && key == "header")
                            || (k == "footer" && key == "bottom_bar")
                            || (k == "selection"
                                && (key == "sel" || key == "selection_color" || key == "select"))
                            || (k == "selected_tab"
                                && (key == "active_tab"
                                    || key == "selected_tab_color"
                                    || key == "selected_tab_bg"
                                    || key == "selected_tab_background"))
                            || (k == "selected_tab_text"
                                && (key == "selected_tab_fg"
                                    || key == "selected_tab_foreground"
                                    || key == "active_tab_text"))
                            || (k == "unselected_tab"
                                && (key == "inactive_tab" || key == "unselected_tab_color"))
                            || (k == "line_numbers"
                                && (key == "line_number"
                                    || key == "linenumbers"
                                    || key == "line_numbers_color"))
                            || (k == "whitespace"
                                && (key == "ws"
                                    || key == "whitespace_color"
                                    || key == "indent_guide"))
                            || (k == "column_ruler"
                                && (key == "column_ruler"
                                    || key == "ruler"
                                    || key == "colorcolumn"))
                            || (k == "shadow" && (key == "shadow_color" || key == "drop_shadow"))
                            || (k == "modal_yes_button"
                                && (key == "yes_button" || key == "modal_yes"))
                            || (k == "modal_no_button" && (key == "no_button" || key == "modal_no"))
                            || (k == "modal_cancel_button"
                                && (key == "cancel_button" || key == "modal_cancel"))
                            || (k == "input_box"
                                && (key == "input_box_bg"
                                    || key == "input_box_background"
                                    || key == "input_bg"))
                            || (k == "input_box_text"
                                && (key == "input_box_fg"
                                    || key == "input_box_foreground"
                                    || key == "input_text"))
                            || (k == "input_box_unfocused"
                                && (key == "input_box_unfocused_bg" || key == "unfocused_input_bg"))
                            || (k == "input_box_unfocused_text"
                                && (key == "input_box_unfocused_fg"
                                    || key == "unfocused_input_text"))
                    }
                    TokenKind::Border(k) => {
                        (k == "top_tee" && key == "gutter_top_tee")
                            || (k == "bottom_tee" && key == "gutter_bottom_tee")
                            || (k == "gutter_top_tee" && key == "top_tee")
                            || (k == "gutter_bottom_tee" && key == "bottom_tee")
                            || (k == "left_tee" && key == "gutter_left_tee")
                            || (k == "right_tee" && key == "gutter_right_tee")
                            || (k == "gutter_left_tee" && key == "left_tee")
                            || (k == "gutter_right_tee" && key == "right_tee")
                            || (k == "border_horizontal"
                                && (key == "border_bottom" || key == "border_top"))
                    }
                    TokenKind::DividerChar => key == "divider",
                    TokenKind::MarqueeChar => key == "marquee",
                    TokenKind::ToastStyle => key == "toast_style" || key == "toast_mode",
                    TokenKind::ToastChar => {
                        key == "toast_char" || key == "toast_bar" || key == "toast"
                    }
                    TokenKind::WallpaperImage => {
                        key == "wallpaper" || key == "wallpaper_image" || key == "bg_image"
                    }
                    _ => false,
                })
            });

        if let Some(idx) = matched_idx {
            let cat = self.tokens[idx].category();
            self.expanded_categories.insert(cat);
            self.selected_idx = idx;
            let rows = self.visible_rows();
            if let Some(r_idx) = rows.iter().position(|r| *r == TreeRow::Token(idx)) {
                self.selected_row = r_idx;
            }
            self.scroll_follow_selection = true;
            self.status_message.clear();
            return true;
        }
        false
    }
}

/// Internal tier target used when writing palette overrides uniformly.
#[derive(Clone, Copy)]
enum PaletteTierTarget {
    Color256,
    Color16,
    Color8,
}

/// Mutable view into either a top-level palette map or an activity sub-map.
enum TierMapMut<'a> {
    Top(&'a mut HashMap<String, serde_json::Value>),
    Sub(&'a mut serde_json::Map<String, serde_json::Value>),
}

impl<'a> TierMapMut<'a> {
    fn get(&self, key: &str) -> Option<&serde_json::Value> {
        match self {
            Self::Top(m) => m.get(key),
            Self::Sub(m) => m.get(key),
        }
    }

    fn insert(&mut self, key: &str, val: serde_json::Value) {
        match self {
            Self::Top(m) => {
                m.insert(key.to_string(), val);
            }
            Self::Sub(m) => {
                m.insert(key.to_string(), val);
            }
        }
    }
}

/// Looks up a token's raw YAML value for `activity` inside a tier map.
fn find_tier_token_value<'a>(
    c_map: &'a HashMap<String, serde_json::Value>,
    activity: ThemeActivity,
    key: &str,
) -> Option<&'a serde_json::Value> {
    if activity == ThemeActivity::MainMenu {
        return c_map.get(key);
    }
    if let Some(val) = c_map
        .get(activity.yaml_key())
        .and_then(|v| v.as_object())
        .and_then(|m| m.get(key))
    {
        return Some(val);
    }
    for leg in activity.legacy_yaml_keys() {
        if let Some(val) = c_map
            .get(*leg)
            .and_then(|v| v.as_object())
            .and_then(|m| m.get(key))
        {
            return Some(val);
        }
    }
    None
}

/// Returns `true` when `val` represents `-1` inheritance for `key`.
fn is_token_value_inherited_for_key(key: &str, val: &serde_json::Value) -> bool {
    if is_inherited_color_value(val) {
        return true;
    }
    if matches!(
        key,
        "highlight" | "selection" | "selected_tab" | "input_box" | "input_box_unfocused"
    ) {
        if let Some(seq) = val.as_array() {
            return seq.get(1).is_none_or(is_inherited_color_value);
        }
    }
    false
}

/// Formats a scalar YAML color value (`i64` or string) for display.
fn format_yaml_scalar_value(val: &serde_json::Value) -> Option<String> {
    if is_inherited_color_value(val) {
        return None;
    }
    if let Some(n) = val.as_i64() {
        return Some(format!("Color {}", n));
    }
    if let Some(s) = val.as_str() {
        return Some(s.to_string());
    }
    None
}

/// Extracts the display string for `key` within `activity` in `c_map`.
fn format_yaml_token_display(
    c_map: &HashMap<String, serde_json::Value>,
    activity: ThemeActivity,
    key: &str,
) -> Option<String> {
    if let Some(val) = find_tier_token_value(c_map, activity, key) {
        if let Some(seq) = val.as_array() {
            if matches!(
                key,
                "highlight" | "selection" | "selected_tab" | "input_box" | "input_box_unfocused"
            ) {
                if let Some(bg_val) = seq.get(1) {
                    if let Some(s) = format_yaml_scalar_value(bg_val) {
                        return Some(s);
                    }
                }
                return None;
            }
            if let Some(fg_val) = seq.first() {
                if let Some(s) = format_yaml_scalar_value(fg_val) {
                    return Some(s);
                }
            }
        } else if let Some(s) = format_yaml_scalar_value(val) {
            return Some(s);
        }
    }
    if key == "highlight_text"
        || key == "selected_tab_text"
        || key == "input_box_text"
        || key == "input_box_unfocused_text"
    {
        let pair_key = match key {
            "highlight_text" => "highlight",
            "selected_tab_text" => "selected_tab",
            "input_box_text" => "input_box",
            _ => "input_box_unfocused",
        };
        if let Some(pair_val) = find_tier_token_value(c_map, activity, pair_key) {
            if let Some(fg_val) = pair_val.as_array().and_then(|s| s.first()) {
                if let Some(s) = format_yaml_scalar_value(fg_val) {
                    return Some(s);
                }
            }
        }
    }
    None
}

/// Resolves the display string for `key` under `activity`.
fn resolve_activity_display(theme: &Theme, activity: ThemeActivity, key: &str) -> String {
    if let Some(c_map) = &theme.colors_256 {
        if let Some(disp) = format_yaml_token_display(c_map, activity, key) {
            return disp;
        }
        if activity != ThemeActivity::MainMenu {
            if let Some(disp) = format_yaml_token_display(c_map, ThemeActivity::MainMenu, key) {
                return disp;
            }
        }
    }
    let col = resolve_activity_color(theme, activity, key);
    match col {
        Color::Reset => "Default".to_string(),
        Color::Rgb(r, g, b) => format!("#{:02x}{:02x}{:02x}", r, g, b),
        _ => format!("Color {}", color_to_u8(col)),
    }
}

/// Resolves the Ratatui `Color` for `key` under `activity`.
fn resolve_activity_color(theme: &Theme, activity: ThemeActivity, key: &str) -> Color {
    let styles = ResolvedThemeStyles::from_theme_for_activity(theme, true, activity);
    if let Some(c_map) = &theme.colors_256 {
        let check_act = |act: ThemeActivity| -> Option<Color> {
            if key == "highlight_text"
                || key == "selected_tab_text"
                || key == "input_box_text"
                || key == "input_box_unfocused_text"
            {
                let pair_key = match key {
                    "highlight_text" => "highlight",
                    "selected_tab_text" => "selected_tab",
                    "input_box_text" => "input_box",
                    _ => "input_box_unfocused",
                };
                if let Some(val) = find_tier_token_value(c_map, act, key) {
                    if !is_inherited_color_value(val) {
                        if let Some(c) = bashmenu_tui::parse_color_value(val) {
                            if c != Color::Reset {
                                return Some(c);
                            }
                        }
                    }
                }
                if let Some(val) = find_tier_token_value(c_map, act, pair_key) {
                    if let Some(fg) = val.as_array().and_then(|s| s.first()) {
                        if !is_inherited_color_value(fg) {
                            if let Some(c) = bashmenu_tui::parse_color_value(fg) {
                                if c != Color::Reset {
                                    return Some(c);
                                }
                            }
                        }
                    }
                }
                return None;
            }
            if key == "highlight"
                || key == "selection"
                || key == "selected_tab"
                || key == "input_box"
                || key == "input_box_unfocused"
            {
                if let Some(val) = find_tier_token_value(c_map, act, key) {
                    if let Some(seq) = val.as_array() {
                        if let Some(bg) = seq.get(1) {
                            if !is_inherited_color_value(bg) {
                                if let Some(c) = bashmenu_tui::parse_color_value(bg) {
                                    if c != Color::Reset {
                                        return Some(c);
                                    }
                                }
                            }
                        }
                    }
                }
                return None;
            }
            if let Some(val) = find_tier_token_value(c_map, act, key) {
                if !is_inherited_color_value(val) {
                    if let Some(c) = bashmenu_tui::parse_color_value(val) {
                        if c != Color::Reset {
                            return Some(c);
                        }
                    }
                }
            }
            None
        };

        if let Some(c) = check_act(activity) {
            return c;
        }
        if activity != ThemeActivity::MainMenu {
            if let Some(c) = check_act(ThemeActivity::MainMenu) {
                return c;
            }
        }
    }

    match key {
        "background" => styles.background,
        "title" => styles.title.fg.unwrap_or(Color::Reset),
        "text" => styles.text.fg.unwrap_or(Color::Reset),
        "highlight" => styles.highlight.bg.unwrap_or(Color::Reset),
        "highlight_text" => styles.highlight.fg.unwrap_or(Color::Reset),
        "selection" => styles
            .selection
            .bg
            .or(styles.selection.fg)
            .unwrap_or(Color::Reset),
        "selected_tab" => styles
            .selected_tab
            .bg
            .or(styles.selected_tab.fg)
            .unwrap_or(Color::Reset),
        "selected_tab_text" => styles.selected_tab.fg.unwrap_or(Color::Reset),
        "input_box" => styles.input_box.bg.unwrap_or(Color::Reset),
        "input_box_text" => styles.input_box.fg.unwrap_or(Color::Reset),
        "input_box_unfocused" => styles.input_box_unfocused.bg.unwrap_or(Color::Reset),
        "input_box_unfocused_text" => styles.input_box_unfocused.fg.unwrap_or(Color::Reset),
        "unselected_tab" => styles.unselected_tab.fg.unwrap_or(Color::Reset),
        "line_numbers" => styles.line_numbers.fg.unwrap_or(Color::Reset),
        "whitespace" => styles.whitespace.fg.unwrap_or(Color::Reset),
        "column_ruler" => styles
            .column_ruler
            .fg
            .or(styles.column_ruler.bg)
            .unwrap_or(Color::Reset),
        "border" => styles.border,
        "inner_border" => styles.inner_border,
        "divider" => styles.divider.fg.unwrap_or(Color::Reset),
        "accent" => styles.accent.fg.unwrap_or(Color::Reset),
        "shortcut_key" => styles.shortcut_key.fg.unwrap_or(Color::Reset),
        "key_color" => styles.key_color.fg.unwrap_or(Color::Reset),
        "help_text" => styles.help_text.fg.unwrap_or(Color::Reset),
        "plugin" => styles.plugin.fg.unwrap_or(Color::Reset),
        "gutter" => styles.gutter.fg.unwrap_or(Color::Reset),
        "footer" => styles.footer.fg.unwrap_or(Color::Reset),
        "window_close_button" => styles.window_close_button.fg.unwrap_or(Color::Reset),
        "scrollbar" => styles.scrollbar.fg.unwrap_or(Color::Reset),
        "shadow" => styles.shadow.fg.unwrap_or(Color::Reset),
        "modal_yes_button" => styles.modal_yes_button.fg.unwrap_or(Color::Reset),
        "modal_no_button" => styles.modal_no_button.fg.unwrap_or(Color::Reset),
        "modal_cancel_button" => styles.modal_cancel_button.fg.unwrap_or(Color::Reset),
        "toast_info" => styles.toast_info,
        "toast_warning" => styles.toast_warning,
        "toast_error" => styles.toast_error,
        "comment" => styles.syntax.comment.fg.unwrap_or(Color::Reset),
        "keyword" => styles.syntax.keyword.fg.unwrap_or(Color::Reset),
        "type_name" => styles.syntax.type_name.fg.unwrap_or(Color::Reset),
        "function" => styles.syntax.function.fg.unwrap_or(Color::Reset),
        "string" => styles.syntax.string.fg.unwrap_or(Color::Reset),
        "number" => styles.syntax.number.fg.unwrap_or(Color::Reset),
        "constant" => styles.syntax.constant.fg.unwrap_or(Color::Reset),
        "variable" => styles.syntax.variable.fg.unwrap_or(Color::Reset),
        "operator" => styles.syntax.operator.fg.unwrap_or(Color::Reset),
        "attribute" => styles.syntax.attribute.fg.unwrap_or(Color::Reset),
        "heading" => styles.syntax.heading.fg.unwrap_or(Color::Reset),
        "heading_2" => styles.syntax.heading_2.fg.unwrap_or(Color::Reset),
        "heading_3" => styles.syntax.heading_3.fg.unwrap_or(Color::Reset),
        "emphasis" => styles.syntax.emphasis.fg.unwrap_or(Color::Reset),
        "code" => styles.syntax.code.fg.unwrap_or(Color::Reset),
        "link" => styles.syntax.link.fg.unwrap_or(Color::Reset),
        "quote" => styles.syntax.quote.fg.unwrap_or(Color::Reset),
        "punctuation" => styles.syntax.punctuation.fg.unwrap_or(Color::Reset),
        _ => Color::Reset,
    }
}

/// Computes a high-contrast foreground color YAML value for a background color.
fn contrast_fg_value(color: Color, tier: PaletteTierTarget) -> serde_json::Value {
    let (r, g, b) = bashmenu_tui::color_to_rgb(color);
    let lum = (r as u32 * 299 + g as u32 * 587 + b as u32 * 114) / 1000;
    match tier {
        PaletteTierTarget::Color256 => {
            serde_json::Value::Number(if lum > 128 { 16 } else { 255 }.into())
        }
        PaletteTierTarget::Color16 | PaletteTierTarget::Color8 => serde_json::Value::String(
            if lum > 128 {
                "COLOR_BLACK"
            } else {
                "COLOR_WHITE"
            }
            .to_string(),
        ),
    }
}

/// Gets or initializes the activity override YAML mapping inside `tier_map`.
fn get_or_init_activity_mapping(
    tier_map: &mut HashMap<String, serde_json::Value>,
    activity: ThemeActivity,
) -> Option<&mut serde_json::Map<String, serde_json::Value>> {
    let key = activity.yaml_key();
    let needs_seed = !matches!(tier_map.get(key), Some(serde_json::Value::Object(_)));
    if needs_seed {
        let mut migrated = None;
        for leg in activity.legacy_yaml_keys() {
            if let Some(val) = tier_map.remove(*leg) {
                if val.is_object() {
                    migrated = Some(val);
                    break;
                }
            }
        }
        let val = migrated.unwrap_or_else(|| {
            let mut m = serde_json::Map::new();
            for tok in bashmenu_core::activity_override_tokens(key) {
                let default_v = if is_scalar_color_token(tok) {
                    serde_json::Value::Number((-1).into())
                } else {
                    serde_json::Value::Array(vec![
                        serde_json::Value::Number((-1).into()),
                        serde_json::Value::Number((-1).into()),
                    ])
                };
                m.insert((*tok).to_string(), default_v);
            }
            serde_json::Value::Object(m)
        });
        tier_map.insert(key.to_string(), val);
    }
    match tier_map.get_mut(key) {
        Some(serde_json::Value::Object(m)) => Some(m),
        _ => None,
    }
}

/// Writes `key` with `raw_val` (downsampled for `tier`) into top-level or activity map.
fn write_color_token_to_tier(
    tier_map: &mut HashMap<String, serde_json::Value>,
    activity: ThemeActivity,
    key: &str,
    color: Color,
    raw_val: &serde_json::Value,
    tier: PaletteTierTarget,
) {
    let val = match tier {
        PaletteTierTarget::Color256 => raw_val.clone(),
        PaletteTierTarget::Color16 => bashmenu_tui::downsample_color_value_to_16(raw_val),
        PaletteTierTarget::Color8 => bashmenu_tui::downsample_color_value_to_8(raw_val),
    };
    let is_override = activity != ThemeActivity::MainMenu;
    let mut target = if is_override {
        match get_or_init_activity_mapping(tier_map, activity) {
            Some(m) => TierMapMut::Sub(m),
            None => return,
        }
    } else {
        TierMapMut::Top(tier_map)
    };

    if key == "background" {
        target.insert(key, val);
    } else if key == "highlight"
        || key == "selected_tab"
        || key == "input_box"
        || key == "input_box_unfocused"
    {
        let text_key = match key {
            "highlight" => "highlight_text",
            "selected_tab" => "selected_tab_text",
            "input_box" => "input_box_text",
            _ => "input_box_unfocused_text",
        };
        let existing_fg = target
            .get(text_key)
            .filter(|v| !is_inherited_color_value(v))
            .cloned()
            .or_else(|| {
                target
                    .get(key)
                    .and_then(|v| v.as_array())
                    .and_then(|seq| seq.first())
                    .filter(|v| !is_inherited_color_value(v))
                    .cloned()
            });
        let fg_val = if let Some(efg) = existing_fg {
            if bashmenu_tui::parse_color_value(&efg).is_some_and(|c| c != Color::Reset) {
                efg
            } else if is_override {
                serde_json::Value::Number((-1).into())
            } else {
                contrast_fg_value(color, tier)
            }
        } else if is_override {
            serde_json::Value::Number((-1).into())
        } else {
            contrast_fg_value(color, tier)
        };
        target.insert(key, serde_json::Value::Array(vec![fg_val, val]));
    } else if key == "selection" {
        let fg_val = contrast_fg_value(color, tier);
        target.insert(key, serde_json::Value::Array(vec![fg_val, val]));
    } else if key == "highlight_text"
        || key == "selected_tab_text"
        || key == "input_box_text"
        || key == "input_box_unfocused_text"
    {
        let pair_key = match key {
            "highlight_text" => "highlight",
            "selected_tab_text" => "selected_tab",
            "input_box_text" => "input_box",
            _ => "input_box_unfocused",
        };
        if is_override {
            target.insert(key, val);
        } else {
            let existing_bg = target
                .get(pair_key)
                .and_then(|v| v.as_array())
                .and_then(|seq| seq.get(1))
                .cloned()
                .unwrap_or_else(|| match tier {
                    PaletteTierTarget::Color256 => serde_json::Value::Number(201.into()),
                    PaletteTierTarget::Color16 | PaletteTierTarget::Color8 => {
                        serde_json::Value::String("COLOR_BLUE".to_string())
                    }
                });
            target.insert(
                pair_key,
                serde_json::Value::Array(vec![val.clone(), existing_bg]),
            );
            target.insert(key, val);
        }
    } else {
        target.insert(
            key,
            serde_json::Value::Array(vec![val, serde_json::Value::Number((-1).into())]),
        );
    }
}

/// Resets an override token inside `tier_map` to `-1` / `[-1, -1]`.
fn reset_tier_token_entry(
    tier_map: &mut HashMap<String, serde_json::Value>,
    activity: ThemeActivity,
    key: &str,
    inherit_val: &serde_json::Value,
) {
    let Some(sub) = get_or_init_activity_mapping(tier_map, activity) else {
        return;
    };
    sub.insert(key.to_string(), inherit_val.clone());
    if key == "highlight_text"
        || key == "selected_tab_text"
        || key == "input_box_text"
        || key == "input_box_unfocused_text"
    {
        let pair_key = match key {
            "highlight_text" => "highlight",
            "selected_tab_text" => "selected_tab",
            "input_box_text" => "input_box",
            _ => "input_box_unfocused",
        };
        if let Some(serde_json::Value::Array(seq)) = sub.get_mut(pair_key) {
            if !seq.is_empty() {
                seq[0] = serde_json::Value::Number((-1).into());
            }
        }
    }
}

/// Calculates visual rectangular spans `(y, x_start, x_end)` in the preview pane corresponding
/// to a theme token so the UI can flash them when selected or clicked.
pub fn get_token_preview_spans(
    token: &TokenItem,
    right_area: Rect,
    mode: PreviewMode,
    preview_styles: &ResolvedThemeStyles,
) -> Vec<(u16, u16, u16)> {
    let mut spans = Vec::new();
    if right_area.width < 6 || right_area.height < 6 {
        return spans;
    }
    let w = right_area.width as usize;
    let avail_both = (w.saturating_sub(6)).max(4);
    let left_gutter_w = avail_both / 2;
    let sep_x = (right_area.x + 2 + left_gutter_w as u16)
        .min(right_area.x + right_area.width.saturating_sub(2));
    let gt_y = right_area.y + right_area.height.saturating_sub(3);
    let p_inner_x = right_area.x + 2;
    let p_avail_w = right_area.width.saturating_sub(4);
    let content_start_y = right_area.y + 2;
    let content_avail_h = gt_y.saturating_sub(content_start_y);
    let plugin_start_y = gt_y.saturating_sub(if content_avail_h >= 8 { 3 } else { 1 });
    let bot_y = right_area.y + right_area.height.saturating_sub(1);

    match &token.kind {
        TokenKind::Color(key) if key == "background" => {
            if mode == PreviewMode::Toast {
                let (toast_x, toast_w, boxes) =
                    preview::toast_preview_boxes(right_area, preview_styles.toast_style);
                let is_framed = preview_styles.toast_style == ToastStyle::Framed;
                let end_x = if is_framed {
                    toast_x + toast_w.saturating_sub(1)
                } else {
                    toast_x + toast_w
                };
                for (ty, th) in boxes {
                    let (y_start, y_end) = if is_framed {
                        (ty + 1, ty + th.saturating_sub(1))
                    } else {
                        (ty, ty + th)
                    };
                    for y in y_start..y_end {
                        spans.push((y, toast_x + 1, end_x));
                    }
                }
            } else {
                for y in (right_area.y + 1)..bot_y {
                    spans.push((
                        y,
                        right_area.x + 1,
                        right_area.x + right_area.width.saturating_sub(1),
                    ));
                }
            }
        }
        TokenKind::BackgroundType
        | TokenKind::WallpaperRenderer
        | TokenKind::WallpaperImage
        | TokenKind::WallpaperOpacity
        | TokenKind::WallpaperScaling
        | TokenKind::WallpaperMode
        | TokenKind::WallpaperClustering
        | TokenKind::WallpaperQuantization
        | TokenKind::WallpaperFallback
        | TokenKind::GradientStart
        | TokenKind::GradientEnd
        | TokenKind::GradientDirection
        | TokenKind::GradientStyle => {
            for y in (right_area.y + 1)..bot_y {
                spans.push((
                    y,
                    right_area.x + 1,
                    right_area.x + right_area.width.saturating_sub(1),
                ));
            }
        }
        TokenKind::Color(key) if key == "border" => {
            spans.push((right_area.y, right_area.x, right_area.x + right_area.width));
            spans.push((bot_y, right_area.x, right_area.x + right_area.width));
            for y in (right_area.y + 1)..bot_y {
                spans.push((y, right_area.x, right_area.x + 1));
                spans.push((
                    y,
                    right_area.x + right_area.width.saturating_sub(1),
                    right_area.x + right_area.width,
                ));
            }
        }
        TokenKind::Color(key) if key == "inner_border" => {
            let push_box = |spans: &mut Vec<(u16, u16, u16)>, r: Rect| {
                if r.width < 2 || r.height < 2 {
                    return;
                }
                let by = r.bottom().saturating_sub(1);
                spans.push((r.y, r.x, r.right()));
                spans.push((by, r.x, r.right()));
                for y in (r.y + 1)..by {
                    spans.push((y, r.x, r.x + 1));
                    spans.push((y, r.right().saturating_sub(1), r.right()));
                }
            };
            match mode {
                PreviewMode::MenuEditor => {
                    let footer_y = bot_y.saturating_sub(1);
                    let panels_y = content_start_y;
                    let panels_h = footer_y.saturating_sub(panels_y);
                    let left_w = p_avail_w / 2;
                    let right_w = p_avail_w.saturating_sub(left_w);
                    push_box(&mut spans, Rect::new(p_inner_x, panels_y, left_w, panels_h));
                    push_box(
                        &mut spans,
                        Rect::new(p_inner_x + left_w, panels_y, right_w, panels_h),
                    );
                }
                PreviewMode::ThemeEditor => {
                    let layout = preview::theme_editor_preview_layout(right_area);
                    if layout.has_split {
                        push_box(&mut spans, layout.tree_rect);
                        push_box(&mut spans, layout.tabs_rect);
                        if layout.has_sample {
                            push_box(&mut spans, layout.sample_rect);
                        }
                    }
                }
                _ => {}
            }
        }
        TokenKind::Border(key) if key == "border_horizontal" => {
            spans.push((
                right_area.y,
                right_area.x + 1,
                right_area.x + right_area.width.saturating_sub(1),
            ));
            spans.push((
                bot_y,
                right_area.x + 1,
                right_area.x + right_area.width.saturating_sub(1),
            ));
        }
        TokenKind::Border(key) if key == "border_vertical" => {
            for y in (right_area.y + 1)..bot_y {
                spans.push((y, right_area.x, right_area.x + 1));
                spans.push((
                    y,
                    right_area.x + right_area.width.saturating_sub(1),
                    right_area.x + right_area.width,
                ));
            }
        }
        TokenKind::Border(key) if key == "border_top_left" => {
            spans.push((right_area.y, right_area.x, right_area.x + 1));
        }
        TokenKind::Border(key) if key == "border_top_right" => {
            spans.push((
                right_area.y,
                right_area.x + right_area.width.saturating_sub(1),
                right_area.x + right_area.width,
            ));
        }
        TokenKind::Border(key) if key == "border_bottom_left" => {
            spans.push((bot_y, right_area.x, right_area.x + 1));
        }
        TokenKind::Border(key) if key == "border_bottom_right" => {
            spans.push((
                bot_y,
                right_area.x + right_area.width.saturating_sub(1),
                right_area.x + right_area.width,
            ));
        }
        TokenKind::Border(key) if key == "left_tee" || key == "gutter_left_tee" => {
            spans.push((gt_y, right_area.x, right_area.x + 1));
        }
        TokenKind::Border(key) if key == "right_tee" || key == "gutter_right_tee" => {
            spans.push((
                gt_y,
                right_area.x + right_area.width.saturating_sub(1),
                right_area.x + right_area.width,
            ));
        }
        TokenKind::Border(key) if key == "top_tee" || key == "gutter_top_tee" => {
            spans.push((gt_y, sep_x, sep_x + 1));
        }
        TokenKind::Border(key) if key == "bottom_tee" || key == "gutter_bottom_tee" => {
            spans.push((bot_y, sep_x, sep_x + 1));
        }
        TokenKind::Border(key) if key == "gutter_border" => {
            spans.push((
                gt_y,
                right_area.x + 1,
                right_area.x + right_area.width.saturating_sub(1),
            ));
        }
        TokenKind::Border(key) if key == "gutter_separator" => {
            spans.push((gt_y + 1, sep_x, sep_x + 1));
        }
        TokenKind::Color(key) if key == "title" => match mode {
            PreviewMode::Modals => {
                let p_avail_h = right_area.height.saturating_sub(4);
                let mod_w = (p_avail_w.saturating_sub(4)).clamp(32, 50);
                let mod_h = 12_u16.min(p_avail_h);
                let mod_x = p_inner_x + (p_avail_w.saturating_sub(mod_w)) / 2;
                let mod_y = content_start_y + (p_avail_h.saturating_sub(mod_h)) / 2;
                spans.push((mod_y, mod_x + 2, (mod_x + 27).min(mod_x + mod_w - 4)));
            }
            PreviewMode::MenuEditor => {
                let left_w = p_avail_w / 2;
                spans.push((content_start_y + 1, p_inner_x + 1, p_inner_x + left_w - 1));
            }
            PreviewMode::ThemeEditor => {
                let layout = preview::theme_editor_preview_layout(right_area);
                if layout.faux_title_end > layout.faux_title_x {
                    spans.push((
                        layout.faux_win.y,
                        layout.faux_title_x,
                        layout.faux_title_end,
                    ));
                }
                if layout.has_split {
                    if layout.theme_label_end > layout.theme_label_x {
                        spans.push((
                            layout.input_row_y,
                            layout.theme_label_x,
                            layout.theme_label_end,
                        ));
                    }
                    if layout.tree_rect.height >= 3 && layout.tree_title_end > layout.tree_title_x {
                        spans.push((
                            layout.tree_rect.y,
                            layout.tree_title_x,
                            layout.tree_title_end,
                        ));
                    }
                    if layout.has_sample && layout.sample_title_end > layout.sample_title_x {
                        spans.push((
                            layout.sample_rect.y,
                            layout.sample_title_x,
                            layout.sample_title_end,
                        ));
                    }
                }
            }
            PreviewMode::ShortcutEditor => {
                let left_w = p_avail_w / 2;
                let right_w = p_avail_w.saturating_sub(left_w);
                let insp_x = p_inner_x + left_w;
                spans.push((
                    content_start_y,
                    p_inner_x + 2,
                    (p_inner_x + 24).min(p_inner_x + left_w - 1),
                ));
                if right_w >= 6 {
                    spans.push((
                        content_start_y,
                        insp_x + 2,
                        (insp_x + 24).min(insp_x + right_w - 1),
                    ));
                }
            }
            _ => {
                spans.push((
                    right_area.y,
                    right_area.x + 2,
                    right_area.x + right_area.width.saturating_sub(2),
                ));
            }
        },
        TokenKind::Color(key) if key == "highlight" || key == "highlight_text" => match mode {
            PreviewMode::TextEditor => {
                let max_x = p_inner_x + p_avail_w;
                spans.push((
                    content_start_y + 4,
                    p_inner_x + 7,
                    (p_inner_x + 23).min(max_x),
                ));
            }
            PreviewMode::MenuEditor => {
                let left_w = p_avail_w / 2;
                spans.push((content_start_y + 3, p_inner_x + 1, p_inner_x + left_w - 1));
            }
            PreviewMode::ThemeEditor => {
                let layout = preview::theme_editor_preview_layout(right_area);
                if layout.has_split {
                    let tree_rect = layout.tree_rect;
                    let tree_hl_y = tree_rect.y + 4;
                    if tree_hl_y < tree_rect.bottom().saturating_sub(1) {
                        let tree_inner_start = tree_rect.x + 1;
                        let tree_inner_end = tree_rect.right().saturating_sub(1);
                        if key == "highlight_text" {
                            let token_text_end = (tree_inner_start + 25).min(tree_inner_end);
                            spans.push((tree_hl_y, tree_inner_start, token_text_end));
                        } else {
                            spans.push((tree_hl_y, tree_inner_start, tree_inner_end));
                        }
                    }
                    if layout.has_sample {
                        let sample_rect = layout.sample_rect;
                        let sample_hl_y = sample_rect.y + 1;
                        if sample_hl_y < layout.sample_menu_max_y {
                            let sample_inner_start = sample_rect.x + 1;
                            let sample_inner_end = sample_rect.right().saturating_sub(1);
                            if key == "highlight_text" {
                                let sample_text_end =
                                    (sample_inner_start + 13).min(sample_inner_end);
                                spans.push((sample_hl_y, sample_inner_start, sample_text_end));
                            } else {
                                spans.push((sample_hl_y, sample_inner_start, sample_inner_end));
                            }
                        }
                    }
                }
            }
            PreviewMode::ShortcutEditor => {
                let left_w = p_avail_w / 2;
                spans.push((content_start_y + 1, p_inner_x + 1, p_inner_x + left_w - 1));
            }
            _ => {
                let menu_x = right_area.x + 3;
                let menu_w = right_area.width.saturating_sub(6);
                if key == "highlight_text" {
                    spans.push((content_start_y, menu_x + 2, menu_x + 28));
                } else {
                    spans.push((content_start_y, menu_x, menu_x + menu_w));
                }
            }
        },
        TokenKind::Color(key) if key == "selection" => {
            if mode == PreviewMode::TextEditor {
                let max_x = p_inner_x + p_avail_w;
                spans.push((
                    content_start_y + 5,
                    p_inner_x + 24,
                    (p_inner_x + 28).min(max_x),
                ));
            } else {
                spans.push((content_start_y, p_inner_x, p_inner_x + p_avail_w));
            }
        }
        TokenKind::Color(key)
            if key == "input_box"
                || key == "input_box_text"
                || key == "input_box_unfocused"
                || key == "input_box_unfocused_text" =>
        {
            if mode == PreviewMode::Modals {
                let p_avail_h = right_area.height.saturating_sub(4);
                let mod_w = (p_avail_w.saturating_sub(4)).clamp(32, 50);
                let mod_h = 12_u16.min(p_avail_h);
                let mod_x = p_inner_x + (p_avail_w.saturating_sub(mod_w)) / 2;
                let mod_y = content_start_y + (p_avail_h.saturating_sub(mod_h)) / 2;
                let inp_x = mod_x + 2;
                let inp_end = mod_x + mod_w.saturating_sub(2);
                match key.as_str() {
                    "input_box_text" => {
                        let text_start = inp_x + 1;
                        let text_end = (text_start + 18).min(inp_end);
                        spans.push((mod_y + 4, text_start, text_end));
                    }
                    "input_box" => {
                        spans.push((mod_y + 4, inp_x, inp_end));
                    }
                    "input_box_unfocused_text" => {
                        let text_start = inp_x + 1;
                        let text_end = (text_start + 15).min(inp_end);
                        spans.push((mod_y + 5, text_start, text_end));
                    }
                    _ => {
                        spans.push((mod_y + 5, inp_x, inp_end));
                    }
                }
            } else if mode == PreviewMode::ThemeEditor {
                let layout = preview::theme_editor_preview_layout(right_area);
                if layout.has_split && layout.input_box_end > layout.input_box_x {
                    match key.as_str() {
                        "input_box_text" | "input_box_unfocused_text" => {
                            if layout.input_text_end > layout.input_text_x {
                                spans.push((
                                    layout.input_row_y,
                                    layout.input_text_x,
                                    layout.input_text_end,
                                ));
                            }
                        }
                        _ => {
                            spans.push((
                                layout.input_row_y,
                                layout.input_box_x,
                                layout.input_box_end,
                            ));
                        }
                    }
                }
            }
        }
        TokenKind::Color(key) if key == "selected_tab" || key == "selected_tab_text" => {
            if let Some(active_tab) = preview_tab_bar_layout(right_area, mode)
                .into_iter()
                .find(|t| t.mode == mode)
            {
                spans.push((right_area.y, active_tab.x_start, active_tab.x_end));
            }
            if mode == PreviewMode::TextEditor {
                spans.push((content_start_y, p_inner_x, p_inner_x + 17));
            } else if mode == PreviewMode::ThemeEditor {
                let layout = preview::theme_editor_preview_layout(right_area);
                if layout.has_split {
                    for tab in &layout.faux_tabs {
                        if tab.is_selected {
                            spans.push((layout.tabs_rect.y, tab.x_start, tab.x_end));
                        }
                    }
                }
            }
        }
        TokenKind::Color(key) if key == "unselected_tab" => {
            for tab in preview_tab_bar_layout(right_area, mode) {
                if tab.mode != mode {
                    spans.push((right_area.y, tab.x_start, tab.x_end));
                }
            }
            if mode == PreviewMode::TextEditor {
                spans.push((content_start_y, p_inner_x + 17, p_inner_x + 30));
            } else if mode == PreviewMode::ThemeEditor {
                let layout = preview::theme_editor_preview_layout(right_area);
                if layout.has_split {
                    for tab in &layout.faux_tabs {
                        if !tab.is_selected {
                            spans.push((layout.tabs_rect.y, tab.x_start, tab.x_end));
                        }
                    }
                }
            }
        }
        TokenKind::Color(key) if key == "line_numbers" => {
            if mode == PreviewMode::TextEditor {
                let rows_end = bot_y.saturating_sub(4);
                for row in 0..7_u16 {
                    let y = content_start_y + 2 + row;
                    if y >= rows_end {
                        break;
                    }
                    spans.push((y, p_inner_x, p_inner_x + 5));
                }
            }
        }
        TokenKind::Color(key) if key == "whitespace" => {
            if mode == PreviewMode::TextEditor {
                let rows_end = bot_y.saturating_sub(4);
                for row in [2_u16, 3, 5] {
                    let y = content_start_y + 2 + row;
                    if y < rows_end {
                        spans.push((y, p_inner_x + 5, p_inner_x + 7));
                    }
                }
            } else {
                spans.push((
                    gt_y + 1,
                    sep_x + 1,
                    right_area.x + right_area.width.saturating_sub(2),
                ));
            }
        }
        TokenKind::Color(key) if key == "column_ruler" => {
            if mode == PreviewMode::TextEditor {
                let rows_end = bot_y.saturating_sub(4);
                let ruler_x = p_inner_x + 40u16.min(p_avail_w.saturating_sub(2));
                if ruler_x > p_inner_x + 5 && ruler_x < p_inner_x + p_avail_w {
                    for y in (content_start_y + 2)..rows_end {
                        spans.push((y, ruler_x, ruler_x + 1));
                    }
                }
            }
        }
        TokenKind::Color(key) if key == "text" => match mode {
            PreviewMode::TextEditor => {
                let max_x = p_inner_x + p_avail_w;
                let rows_end = bot_y.saturating_sub(4);
                let text_rows: [(u16, u16, u16); 5] =
                    [(0, 5, 21), (1, 5, 14), (3, 7, 24), (4, 5, 10), (5, 7, 30)];
                for (r, x0, x1) in text_rows {
                    let y = content_start_y + 2 + r;
                    if y < rows_end {
                        spans.push((y, p_inner_x + x0, (p_inner_x + x1).min(max_x)));
                    }
                }
                let status_y = bot_y.saturating_sub(1);
                spans.push((status_y, p_inner_x, (p_inner_x + 18).min(max_x)));
            }
            PreviewMode::Modals => {
                let p_avail_h = right_area.height.saturating_sub(4);
                let mod_w = (p_avail_w.saturating_sub(4)).clamp(32, 50);
                let mod_h = 12_u16.min(p_avail_h);
                let mod_x = p_inner_x + (p_avail_w.saturating_sub(mod_w)) / 2;
                let mod_y = content_start_y + (p_avail_h.saturating_sub(mod_h)) / 2;
                spans.push((mod_y + 2, mod_x + 2, (mod_x + 35).min(mod_x + mod_w - 1)));
                spans.push((mod_y + 3, mod_x + 2, (mod_x + 36).min(mod_x + mod_w - 1)));
            }
            PreviewMode::MenuEditor => {
                let left_w = p_avail_w / 2;
                let right_w = p_avail_w.saturating_sub(left_w);
                let insp_x = p_inner_x + left_w;
                for r in [2_u16, 4, 5] {
                    spans.push((content_start_y + r, p_inner_x + 1, p_inner_x + left_w - 1));
                }
                if right_w > 2 {
                    for r in [2_u16, 5] {
                        spans.push((content_start_y + r, insp_x + 1, insp_x + right_w - 1));
                    }
                }
            }
            PreviewMode::Toast => {
                let (toast_x, toast_w, boxes) =
                    preview::toast_preview_boxes(right_area, preview_styles.toast_style);
                let is_framed = preview_styles.toast_style == ToastStyle::Framed;
                for (ty, _th) in boxes {
                    let msg_y = if is_framed { ty + 2 } else { ty + 1 };
                    let end_x = if is_framed {
                        toast_x + toast_w.saturating_sub(1)
                    } else {
                        toast_x + toast_w
                    };
                    spans.push((msg_y, toast_x + 2, end_x));
                }
            }
            PreviewMode::ThemeEditor => {
                let layout = preview::theme_editor_preview_layout(right_area);
                if layout.has_split {
                    let tree_rect = layout.tree_rect;
                    let tree_max_y = tree_rect.bottom().saturating_sub(1);
                    for r in [3_u16, 5, 6] {
                        let y = tree_rect.y + r;
                        if y < tree_max_y {
                            spans.push((y, tree_rect.x + 1, tree_rect.right().saturating_sub(1)));
                        }
                    }
                    if layout.has_sample {
                        let sample_rect = layout.sample_rect;
                        for r in [2_u16, 4] {
                            let y = sample_rect.y + r;
                            if y < layout.sample_menu_max_y {
                                spans.push((
                                    y,
                                    sample_rect.x + 1,
                                    sample_rect.right().saturating_sub(1),
                                ));
                            }
                        }
                    }
                }
            }
            PreviewMode::ShortcutEditor => {
                let left_w = p_avail_w / 2;
                let right_w = p_avail_w.saturating_sub(left_w);
                let insp_x = p_inner_x + left_w;
                for r in 2..=4_u16 {
                    let start = (p_inner_x + 10).min(p_inner_x + left_w - 1);
                    spans.push((content_start_y + r, start, p_inner_x + left_w - 1));
                }
                if right_w > 4 {
                    for r in [2_u16, 4] {
                        spans.push((content_start_y + r, insp_x + 2, insp_x + right_w - 2));
                    }
                }
            }
            PreviewMode::Menu => {
                spans.push((content_start_y + 1, p_inner_x + 2, p_inner_x + 22));
                spans.push((content_start_y + 2, p_inner_x + 2, p_inner_x + 28));
                spans.push((content_start_y + 4, p_inner_x + 2, p_inner_x + 24));
            }
            PreviewMode::Syntax => {
                spans.extend(syntax_preview_token_spans(
                    "text",
                    p_inner_x,
                    content_start_y,
                    p_avail_w,
                ));
            }
        },
        TokenKind::Color(key)
            if mode == PreviewMode::Syntax
                && matches!(
                    key.as_str(),
                    "comment"
                        | "keyword"
                        | "type_name"
                        | "function"
                        | "string"
                        | "number"
                        | "constant"
                        | "variable"
                        | "operator"
                        | "attribute"
                        | "heading"
                        | "heading_2"
                        | "heading_3"
                        | "emphasis"
                        | "code"
                        | "link"
                        | "quote"
                        | "punctuation"
                ) =>
        {
            spans.extend(syntax_preview_token_spans(
                key.as_str(),
                p_inner_x,
                content_start_y,
                p_avail_w,
            ));
        }
        TokenKind::Color(key) if key == "accent" => match mode {
            PreviewMode::TextEditor => {
                let max_x = p_inner_x + p_avail_w;
                spans.push((content_start_y, p_inner_x + 30, (p_inner_x + 35).min(max_x)));
                let status_y = bot_y.saturating_sub(1);
                let total_badges_w: u16 = 17;
                if max_x > p_inner_x + 19 + total_badges_w {
                    let b0 = max_x.saturating_sub(total_badges_w + 1);
                    spans.push((status_y, b0, b0 + 3));
                    spans.push((status_y, b0 + 5, b0 + 8));
                }
            }
            PreviewMode::MenuEditor => {
                let left_w = p_avail_w / 2;
                let right_w = p_avail_w.saturating_sub(left_w);
                let insp_x = p_inner_x + left_w;
                if right_w > 2 {
                    spans.push((content_start_y + 1, insp_x + 1, insp_x + right_w - 1));
                    spans.push((content_start_y + 4, insp_x + 1, insp_x + right_w - 1));
                }
            }
            PreviewMode::ThemeEditor => {
                let layout = preview::theme_editor_preview_layout(right_area);
                if layout.has_split {
                    let tree_rect = layout.tree_rect;
                    let tree_max_y = tree_rect.bottom().saturating_sub(1);
                    for r in [1_u16, 2, 7] {
                        let y = tree_rect.y + r;
                        if y < tree_max_y {
                            spans.push((y, tree_rect.x + 1, tree_rect.right().saturating_sub(1)));
                        }
                    }
                    if layout.has_sample {
                        let chev_y = layout.sample_rect.y + 2;
                        let chev_x = layout.sample_rect.x + 12; // "  2. Files »"
                        if chev_y < layout.sample_menu_max_y
                            && chev_x < layout.sample_rect.right().saturating_sub(1)
                        {
                            spans.push((chev_y, chev_x, chev_x + 1));
                        }
                    }
                }
            }
            PreviewMode::ShortcutEditor => {
                let left_w = p_avail_w / 2;
                let right_w = p_avail_w.saturating_sub(left_w);
                let insp_x = p_inner_x + left_w;
                if right_w > 4 {
                    spans.push((content_start_y + 1, insp_x + 2, insp_x + right_w - 2));
                    spans.push((content_start_y + 3, insp_x + 2, insp_x + right_w - 2));
                }
            }
            _ => {
                // Accent is the submenu chevron indicator glyph '»' on inactive submenu item 2
                spans.push((content_start_y + 1, p_inner_x + 25, p_inner_x + 28));
            }
        },
        TokenKind::Color(key) if key == "key_color" => {
            if mode == PreviewMode::ShortcutEditor {
                let left_w = p_avail_w / 2;
                for r in 2..=4_u16 {
                    spans.push((
                        content_start_y + r,
                        p_inner_x + 1,
                        (p_inner_x + 9).min(p_inner_x + left_w - 1),
                    ));
                }
            }
        }
        TokenKind::Color(key) if key == "shortcut_key" => match mode {
            PreviewMode::TextEditor => {}
            PreviewMode::MenuEditor => {
                let left_w = p_avail_w / 2;
                let right_w = p_avail_w.saturating_sub(left_w);
                let insp_x = p_inner_x + left_w;
                if right_w > 2 {
                    spans.push((content_start_y + 3, insp_x + 1, insp_x + right_w - 1));
                }
            }
            PreviewMode::ThemeEditor => {
                let layout = preview::theme_editor_preview_layout(right_area);
                let max_x = p_inner_x + p_avail_w;
                for (off, w) in [(0_u16, 5_u16), (12, 5), (28, 8)] {
                    let x0 = p_inner_x + off;
                    let x1 = (x0 + w).min(max_x);
                    if x1 > x0 {
                        spans.push((layout.footer_y, x0, x1));
                    }
                }
                if layout.has_sample {
                    let sx = layout.sample_rect.x + 3; // "  2." / "  3."
                    let s_end = (sx + 2).min(layout.sample_rect.right().saturating_sub(1));
                    if s_end > sx {
                        for r in [2_u16, 4] {
                            let y = layout.sample_rect.y + r;
                            if y < layout.sample_menu_max_y {
                                spans.push((y, sx, s_end));
                            }
                        }
                    }
                }
            }
            _ => {
                // Shortcut keys in inactive menu items (active item shortcut adopts highlight_text)
                // `menu.html` uses padding="1 2 0 2" -> inner_x = right_area.x + 3
                let menu_x = right_area.x + 3;
                spans.push((content_start_y + 1, menu_x + 6, menu_x + 9));
                spans.push((content_start_y + 2, menu_x + 6, menu_x + 9));
                spans.push((content_start_y + 4, menu_x + 6, menu_x + 9));
            }
        },
        TokenKind::Indicator | TokenKind::DisplayIndicators => {
            if preview_styles.display_indicators {
                let menu_x = right_area.x + 3;
                let ind_w = preview_styles.indicator_symbol.width().max(2) as u16;
                spans.push((content_start_y, menu_x, menu_x + ind_w));
            }
        }
        TokenKind::DefaultIcon | TokenKind::DisplayIcons => {
            if preview_styles.display_icons {
                let menu_x = right_area.x + 3;
                spans.push((content_start_y + 2, menu_x + 2, menu_x + 6));
            }
        }
        TokenKind::DisplayShortcuts => {
            if preview_styles.display_shortcuts {
                let menu_x = right_area.x + 3;
                spans.push((content_start_y + 1, menu_x + 6, menu_x + 9));
                spans.push((content_start_y + 2, menu_x + 6, menu_x + 9));
                spans.push((content_start_y + 4, menu_x + 6, menu_x + 9));
            }
        }
        TokenKind::DisplayDividers => {
            if preview_styles.display_dividers {
                spans.push((content_start_y + 3, p_inner_x, p_inner_x + p_avail_w));
            }
        }
        TokenKind::TintBorders
        | TokenKind::TintOpacity(_)
        | TokenKind::TintColor(_)
        | TokenKind::TintBordersFor(_)
        | TokenKind::WidgetClockAttr { .. } => {}
        TokenKind::Color(key) if key == "divider" => match mode {
            PreviewMode::TextEditor => {
                spans.push((content_start_y + 1, p_inner_x, p_inner_x + p_avail_w));
                let divider_y = bot_y.saturating_sub(4);
                if divider_y > content_start_y + 1 {
                    spans.push((divider_y, p_inner_x, p_inner_x + p_avail_w));
                }
            }
            PreviewMode::Modals => {
                let p_avail_h = right_area.height.saturating_sub(4);
                let mod_w = (p_avail_w.saturating_sub(4)).clamp(32, 50);
                let mod_h = 12_u16.min(p_avail_h);
                let mod_x = p_inner_x + (p_avail_w.saturating_sub(mod_w)) / 2;
                let mod_y = content_start_y + (p_avail_h.saturating_sub(mod_h)) / 2;
                spans.push((
                    mod_y + mod_h.saturating_sub(3),
                    mod_x + 1,
                    mod_x + mod_w - 1,
                ));
            }
            PreviewMode::ThemeEditor => {
                let layout = preview::theme_editor_preview_layout(right_area);
                spans.push((layout.div_y, p_inner_x, p_inner_x + p_avail_w));
                if layout.has_sample {
                    let s_div = layout.sample_rect.y + 3;
                    if s_div < layout.sample_menu_max_y {
                        spans.push((
                            s_div,
                            layout.sample_rect.x + 1,
                            layout.sample_rect.right().saturating_sub(1),
                        ));
                    }
                }
            }
            PreviewMode::ShortcutEditor => {
                let div_y = bot_y.saturating_sub(2);
                spans.push((div_y, p_inner_x, p_inner_x + p_avail_w));
            }
            _ => {
                spans.push((content_start_y + 3, p_inner_x, p_inner_x + p_avail_w));
                if content_avail_h >= 8 {
                    spans.push((plugin_start_y, p_inner_x, p_inner_x + p_avail_w));
                }
            }
        },
        TokenKind::DividerChar | TokenKind::DividerLength => {
            spans.push((content_start_y + 3, p_inner_x, p_inner_x + p_avail_w));
        }
        TokenKind::MarqueeChar | TokenKind::MarqueeGap => {
            spans.push((
                content_start_y + 1,
                p_inner_x + 10,
                right_area.x + right_area.width.saturating_sub(6),
            ));
        }
        TokenKind::Color(key) if key == "help_text" => match mode {
            PreviewMode::Modals => {
                let p_avail_h = right_area.height.saturating_sub(4);
                let mod_w = (p_avail_w.saturating_sub(4)).clamp(32, 50);
                let mod_h = 12_u16.min(p_avail_h);
                let mod_x = p_inner_x + (p_avail_w.saturating_sub(mod_w)) / 2;
                let mod_y = content_start_y + (p_avail_h.saturating_sub(mod_h)) / 2;
                spans.push((mod_y + 3, mod_x + 2, (mod_x + 36).min(mod_x + mod_w - 1)));
                spans.push((
                    mod_y + mod_h.saturating_sub(2),
                    mod_x + 2,
                    mod_x + mod_w.saturating_sub(12),
                ));
            }
            PreviewMode::ThemeEditor => {
                let layout = preview::theme_editor_preview_layout(right_area);
                spans.push((layout.footer_y, p_inner_x, p_inner_x + p_avail_w));
                if layout.has_sample_gutter {
                    let sx = layout.sample_rect.x + 1;
                    if layout.sample_sep_col > sx {
                        spans.push((layout.sample_gutter_y, sx, layout.sample_sep_col));
                    }
                }
            }
            PreviewMode::TextEditor => {
                let help_r1_y = bot_y.saturating_sub(3);
                let help_r2_y = bot_y.saturating_sub(2);
                if help_r1_y > content_start_y + 1 {
                    spans.push((help_r1_y, p_inner_x, p_inner_x + p_avail_w));
                }
                if help_r2_y > content_start_y + 1 {
                    spans.push((help_r2_y, p_inner_x, p_inner_x + p_avail_w));
                }
            }
            PreviewMode::MenuEditor | PreviewMode::ShortcutEditor => {
                let footer_y = bot_y.saturating_sub(1);
                spans.push((footer_y, p_inner_x, p_inner_x + p_avail_w));
            }
            _ => {
                spans.push((gt_y + 1, right_area.x + 2, sep_x));
            }
        },
        TokenKind::Color(key) if key == "plugin" => {
            if content_avail_h >= 8 {
                spans.push((plugin_start_y + 1, p_inner_x, p_inner_x + p_avail_w));
                spans.push((plugin_start_y + 2, p_inner_x, p_inner_x + p_avail_w));
            } else if content_avail_h >= 6 {
                spans.push((gt_y.saturating_sub(1), p_inner_x, p_inner_x + p_avail_w));
            }
        }
        TokenKind::Color(key) if key == "gutter" => match mode {
            PreviewMode::TextEditor => {
                let max_x = p_inner_x + p_avail_w;
                let status_y = bot_y.saturating_sub(1);
                let total_badges_w: u16 = 17;
                if max_x > p_inner_x + 19 + total_badges_w {
                    let b0 = max_x.saturating_sub(total_badges_w + 1);
                    spans.push((status_y, b0 + 10, b0 + 12));
                }
            }
            PreviewMode::Modals => {
                let p_avail_h = right_area.height.saturating_sub(4);
                let mod_w = (p_avail_w.saturating_sub(4)).clamp(32, 50);
                let mod_h = 12_u16.min(p_avail_h);
                let mod_x = p_inner_x + (p_avail_w.saturating_sub(mod_w)) / 2;
                let mod_y = content_start_y + (p_avail_h.saturating_sub(mod_h)) / 2;
                spans.push((
                    mod_y + mod_h.saturating_sub(2),
                    mod_x + mod_w.saturating_sub(12),
                    mod_x + mod_w - 1,
                ));
            }
            PreviewMode::ThemeEditor => {
                let layout = preview::theme_editor_preview_layout(right_area);
                if layout.has_sample_gutter {
                    let start_x = layout.sample_sep_col + 1;
                    let end_x = layout.sample_rect.right().saturating_sub(1);
                    if end_x > start_x {
                        spans.push((layout.sample_gutter_y, start_x, end_x));
                    }
                }
            }
            _ => {
                spans.push((
                    gt_y + 1,
                    sep_x + 1,
                    right_area.x + right_area.width.saturating_sub(2),
                ));
            }
        },
        TokenKind::Color(key) if key == "footer" => {
            spans.push((
                bot_y,
                right_area.x + 1,
                right_area.x + right_area.width.saturating_sub(1),
            ));
        }
        TokenKind::Color(key) if key == "window_close_button" => {
            if mode == PreviewMode::Modals {
                let p_avail_h = right_area.height.saturating_sub(4);
                let mod_w = (p_avail_w.saturating_sub(4)).clamp(32, 50);
                let mod_h = 12_u16.min(p_avail_h);
                let mod_x = p_inner_x + (p_avail_w.saturating_sub(mod_w)) / 2;
                let mod_y = content_start_y + (p_avail_h.saturating_sub(mod_h)) / 2;
                let close_x = mod_x + mod_w.saturating_sub(4);
                spans.push((mod_y, close_x, close_x + 3));
            } else if mode == PreviewMode::ThemeEditor {
                let layout = preview::theme_editor_preview_layout(right_area);
                if let Some(close_x) = layout.close_x {
                    spans.push((layout.faux_win.y, close_x, close_x + 3));
                }
            } else {
                let close_x = right_area.x + right_area.width.saturating_sub(4);
                spans.push((right_area.y, close_x, close_x + 3));
            }
        }
        TokenKind::Color(key) if key == "scrollbar" => match mode {
            PreviewMode::Modals => {
                let p_avail_h = right_area.height.saturating_sub(4);
                let mod_w = (p_avail_w.saturating_sub(4)).clamp(32, 50);
                let mod_h = 12_u16.min(p_avail_h);
                let mod_x = p_inner_x + (p_avail_w.saturating_sub(mod_w)) / 2;
                let mod_y = content_start_y + (p_avail_h.saturating_sub(mod_h)) / 2;
                for y in (mod_y + 3)..=(mod_y + 5) {
                    spans.push((y, mod_x + mod_w - 1, mod_x + mod_w));
                }
            }
            PreviewMode::ThemeEditor => {
                let layout = preview::theme_editor_preview_layout(right_area);
                if layout.has_split && layout.tree_rect.height > 4 {
                    spans.push((
                        layout.tree_rect.y + 2,
                        layout.tree_rect.right().saturating_sub(1),
                        layout.tree_rect.right(),
                    ));
                }
            }
            PreviewMode::ShortcutEditor => {
                let left_w = p_avail_w / 2;
                spans.push((
                    content_start_y + 1,
                    p_inner_x + left_w - 1,
                    p_inner_x + left_w,
                ));
            }
            _ => {
                let top_sb = (right_area.y + 3).min(bot_y);
                let bot_sb = (right_area.y + 6).min(bot_y);
                for y in top_sb..=bot_sb {
                    spans.push((
                        y,
                        right_area.x + right_area.width.saturating_sub(1),
                        right_area.x + right_area.width,
                    ));
                }
            }
        },
        TokenKind::Color(key)
            if key == "modal_yes_button"
                || key == "modal_no_button"
                || key == "modal_cancel_button" =>
        {
            if mode == PreviewMode::Modals {
                let p_avail_h = right_area.height.saturating_sub(4);
                let mod_w = (p_avail_w.saturating_sub(4)).clamp(32, 50);
                let mod_h = 12_u16.min(p_avail_h);
                let mod_x = p_inner_x + (p_avail_w.saturating_sub(mod_w)) / 2;
                let mod_y = content_start_y + (p_avail_h.saturating_sub(mod_h)) / 2;
                let btn_y = mod_y + 7;
                if key == "modal_yes_button" {
                    spans.push((btn_y, mod_x + 3, mod_x + 10));
                } else if key == "modal_no_button" {
                    spans.push((btn_y, mod_x + 12, mod_x + 18));
                } else {
                    spans.push((btn_y, mod_x + 20, mod_x + 30));
                }
            }
        }
        TokenKind::Color(key) if key == "shadow" => {
            let p_avail_h = right_area.height.saturating_sub(4);
            let mod_w = (p_avail_w.saturating_sub(4)).clamp(32, 50);
            let mod_h = 12_u16.min(p_avail_h);
            let mod_x = p_inner_x + (p_avail_w.saturating_sub(mod_w)) / 2;
            let mod_y = content_start_y + (p_avail_h.saturating_sub(mod_h)) / 2;
            let max_x = right_area.x + right_area.width.saturating_sub(1);
            let max_y = right_area.y + right_area.height.saturating_sub(1);
            for y in (mod_y + 1)..(mod_y + mod_h + 1) {
                if y < max_y && mod_x + mod_w < max_x {
                    spans.push((y, mod_x + mod_w, (mod_x + mod_w + 2).min(max_x)));
                }
            }
            let bottom_y = mod_y + mod_h;
            if bottom_y < max_y && mod_x + 2 < max_x {
                spans.push((bottom_y, mod_x + 2, (mod_x + mod_w + 2).min(max_x)));
            }
        }
        TokenKind::ToastStyle => {
            let (toast_x, toast_w, boxes) =
                preview::toast_preview_boxes(right_area, preview_styles.toast_style);
            for (ty, th) in boxes {
                for y in ty..(ty + th) {
                    spans.push((y, toast_x, toast_x + toast_w));
                }
            }
        }
        TokenKind::ToastChar => {
            let (toast_x, _toast_w, boxes) =
                preview::toast_preview_boxes(right_area, preview_styles.toast_style);
            for (ty, th) in boxes {
                for y in ty..(ty + th) {
                    spans.push((y, toast_x, toast_x + 2));
                }
            }
        }
        TokenKind::Color(key) if key.starts_with("toast_") => {
            let (toast_x, toast_w, boxes) =
                preview::toast_preview_boxes(right_area, preview_styles.toast_style);
            for (ty, th) in boxes {
                for y in ty..(ty + th) {
                    spans.push((y, toast_x, toast_x + toast_w));
                }
            }
        }
        _ => {
            spans.push((content_start_y, p_inner_x, p_inner_x + p_avail_w));
        }
    }
    spans
}

/// Returns the default directory when looking for wallpaper images.
/// Returns the default directory to open in the wallpaper file picker,
/// strictly respecting the active [`bashmenu_core::RuntimePathMode`]:
/// - `--repo`: `<dev_dir>/assets/wallpapers`
/// - `--local`: `<config_dir>/assets/wallpapers` (or `<config_dir>/wallpapers`, else `<config_dir>`)
/// - `--no-config`: `<cwd>`
/// - Standard: `~/.config/bashmenu/assets/wallpapers` (or `~/.config/bashmenu/wallpapers`,
///   `/usr/local/share/bashmenu/assets/wallpapers`, `/opt/bashmenu/assets/wallpapers`,
///   else `~/.config/bashmenu`).
pub fn default_wallpaper_dir() -> PathBuf {
    match bashmenu_core::get_runtime_path_mode() {
        bashmenu_core::RuntimePathMode::Repo { dev_dir } => {
            let repo_wp = dev_dir.join("assets/wallpapers");
            if repo_wp.is_dir() {
                return repo_wp;
            }
            let defaults_wp = dev_dir.join("defaults/assets/wallpapers");
            if defaults_wp.is_dir() {
                return defaults_wp;
            }
            dev_dir.join("defaults")
        }
        bashmenu_core::RuntimePathMode::Local { config_dir } => {
            let local_wp = config_dir.join("assets/wallpapers");
            if local_wp.is_dir() {
                return local_wp;
            }
            let alt_local_wp = config_dir.join("wallpapers");
            if alt_local_wp.is_dir() {
                return alt_local_wp;
            }
            config_dir
        }
        bashmenu_core::RuntimePathMode::NoConfig { cwd } => cwd,
        bashmenu_core::RuntimePathMode::Standard => {
            let user_cfg = bashmenu_core::get_user_config_dir();
            let user_wp = user_cfg.join("assets/wallpapers");
            if user_wp.is_dir() {
                return user_wp;
            }
            let alt_user_wp = user_cfg.join("wallpapers");
            if alt_user_wp.is_dir() {
                return alt_user_wp;
            }
            let share_wp = PathBuf::from("/usr/local/share/bashmenu/assets/wallpapers");
            if share_wp.is_dir() {
                return share_wp;
            }
            let opt_wp = PathBuf::from("/opt/bashmenu/assets/wallpapers");
            if opt_wp.is_dir() {
                return opt_wp;
            }
            user_cfg
        }
    }
}

/// Formats a picked image path into an appropriate representation for storing in a theme.
///
/// If the file is inside the repository's `assets/wallpapers` directory (or any ancestor
/// containing `assets/wallpapers`), formats it as `assets/wallpapers/<filename>`.
/// If the file is inside CWD, strips CWD prefix.
/// Otherwise returns the path as a string.
pub fn relativize_wallpaper_path(path: &std::path::Path) -> String {
    // Check if path is inside assets/wallpapers
    let default_dir = default_wallpaper_dir();
    if let Ok(rel) = path.strip_prefix(&default_dir) {
        return format!("assets/wallpapers/{}", rel.to_string_lossy());
    }
    if let Some(repo_root) = default_dir.parent() {
        if let Ok(rel) = path.strip_prefix(repo_root) {
            return rel.to_string_lossy().to_string();
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        if let Ok(rel) = path.strip_prefix(&cwd) {
            return rel.to_string_lossy().to_string();
        }
    }
    path.to_string_lossy().to_string()
}

/// Tracks the isolated theme used to style `themeedit`'s own UI chrome.
///
/// Selecting or editing another theme updates only the preview pane; chrome
/// styles refresh only when the configured theme itself is saved to disk.
#[derive(Debug, Clone)]
pub struct EditorChromeTheme {
    /// Name of the configured theme that owns the editor's UI chrome.
    pub configured_name: String,
    /// Snapshot of the configured theme used to render editor chrome.
    pub theme: Theme,
}

impl EditorChromeTheme {
    /// Initializes editor chrome from `configured_name` when present in
    /// `state.themes` (and not `"random"`), falling back to the initial
    /// active theme in `state`.
    pub fn from_state(state: &ThemeEditorState, configured_name: Option<&str>) -> Self {
        if let Some(name) = configured_name
            .map(str::trim)
            .filter(|n| !n.is_empty() && !bashmenu_core::is_random_theme_spec(n))
        {
            if bashmenu_core::is_default_theme_spec(name) {
                return Self {
                    configured_name: bashmenu_core::DEFAULT_THEME_LABEL.to_string(),
                    theme: Theme::builtin_default(),
                };
            }
            if let Some(theme) = state.themes.get(name) {
                return Self {
                    configured_name: name.to_string(),
                    theme: theme.clone(),
                };
            }
        }
        Self {
            configured_name: state.current_name.clone(),
            theme: state.current_theme.clone(),
        }
    }

    /// Refreshes the chrome theme snapshot if the theme just saved to disk
    /// is the configured theme. Returns `true` if chrome was updated.
    pub fn sync_on_save(&mut self, saved_name: &str, saved_theme: &Theme) -> bool {
        if saved_name == self.configured_name {
            self.theme = saved_theme.clone();
            true
        } else {
            false
        }
    }

    /// Resolves `ThemeEdit` activity styles from the isolated chrome theme.
    pub fn resolve_styles(&self, truecolor: bool) -> ResolvedThemeStyles {
        self.resolve_activity_styles(truecolor, ThemeActivity::ThemeEdit)
    }

    /// Resolves styles for a specific `activity` from the isolated chrome theme.
    pub fn resolve_activity_styles(
        &self,
        truecolor: bool,
        activity: ThemeActivity,
    ) -> ResolvedThemeStyles {
        ResolvedThemeStyles::from_theme_for_activity(&self.theme, truecolor, activity)
    }
}

/// Renders the root window frame and background fill for the Theme Editor.
///
/// Fills all cells in `area` with `styles.background` and renders the outer
/// border block styled with the theme's background color.
pub fn render_root_frame(
    area: Rect,
    buf: &mut Buffer,
    theme_name: &str,
    is_modified: bool,
    styles: &ResolvedThemeStyles,
) {
    for y in area.y..area.y + area.height {
        for x in area.x..area.x + area.width {
            buf[(x, y)].reset();
            buf[(x, y)].set_bg(styles.background);
        }
    }

    let border_style = Style::default().fg(styles.border);
    let root_block = Block::default()
        .borders(Borders::ALL)
        .title(Line::from(vec![
            Span::styled("─", border_style),
            Span::styled(
                format!(
                    "[ ThemeEdit: {}{} ]",
                    theme_name,
                    if is_modified { " (Modified)" } else { "" }
                ),
                styles.title,
            ),
        ]))
        .border_style(border_style)
        .style(Style::default().bg(styles.background));
    root_block.render(area, buf);
}

/// Normalizes named ANSI `Color::Black..=Color::White` variants to canonical
/// `Color::Indexed(0..=15)` so theme swatches match `ColorPickerModal` indices.
fn normalize_swatch_color(color: Color) -> Option<Color> {
    match color {
        Color::Reset => None,
        Color::Indexed(c) => Some(Color::Indexed(c)),
        Color::Rgb(r, g, b) => Some(Color::Rgb(r, g, b)),
        Color::Black => Some(Color::Indexed(0)),
        Color::Red => Some(Color::Indexed(1)),
        Color::Green => Some(Color::Indexed(2)),
        Color::Yellow => Some(Color::Indexed(3)),
        Color::Blue => Some(Color::Indexed(4)),
        Color::Magenta => Some(Color::Indexed(5)),
        Color::Cyan => Some(Color::Indexed(6)),
        Color::Gray => Some(Color::Indexed(7)),
        Color::DarkGray => Some(Color::Indexed(8)),
        Color::LightRed => Some(Color::Indexed(9)),
        Color::LightGreen => Some(Color::Indexed(10)),
        Color::LightYellow => Some(Color::Indexed(11)),
        Color::LightBlue => Some(Color::Indexed(12)),
        Color::LightMagenta => Some(Color::Indexed(13)),
        Color::LightCyan => Some(Color::Indexed(14)),
        Color::White => Some(Color::Indexed(15)),
    }
}

/// Recursively collects concrete (non-inherit) colors from a JSON theme value.
fn collect_colors_from_json(
    val: &serde_json::Value,
    seen: &mut HashSet<Color>,
    out: &mut Vec<Color>,
) {
    match val {
        serde_json::Value::Object(map) => {
            for v in map.values() {
                collect_colors_from_json(v, seen, out);
            }
        }
        serde_json::Value::Array(arr) => {
            for item in arr {
                collect_colors_from_json(item, seen, out);
            }
        }
        _ => {
            if let Some(raw) =
                bashmenu_tui::parse_color_value_with_tier(val, bashmenu_tui::ColorTier::TrueColor)
            {
                if let Some(norm) = normalize_swatch_color(raw) {
                    if seen.insert(norm) {
                        out.push(norm);
                    }
                }
            }
        }
    }
}

/// Collects all unique concrete colors utilized in `theme` across the base
/// palette, all activity override sub-maps, and every resolved token across all
/// `ThemeActivity` tabs (including `8:Syntax`), skipping `-1` / inherit values
/// and sorting visually (grayscale dark-to-light, then chromatic by hue bucket
/// and luminance).
pub fn collect_theme_colors(theme: &Theme) -> Vec<Color> {
    let mut seen = HashSet::new();
    let mut colors = Vec::new();

    // 1. Explicit non-inherit colors stored in the theme's palette & activity maps
    let palette_map = theme
        .colors_256
        .as_ref()
        .or(theme.colors_16.as_ref())
        .or(theme.colors_8.as_ref());
    if let Some(map) = palette_map {
        for v in map.values() {
            collect_colors_from_json(v, &mut seen, &mut colors);
        }
    }

    // 2. Every actively resolved token color across all ThemeActivity tabs
    //    (MainMenu, BashEdit, Modals, MenuEdit, Toasts, ThemeEdit, ShortcutEdit, Syntax)
    for mode in PreviewMode::ALL {
        let activity = mode.activity();
        for &tok in activity.supported_tokens() {
            if let Some(norm) = normalize_swatch_color(resolve_activity_color(theme, activity, tok))
            {
                if seen.insert(norm) {
                    colors.push(norm);
                }
            }
        }
    }

    // 3. Static gradient endpoint colors when the theme uses an active gradient background
    if let Some(grad) = bashmenu_tui::active_gradient_config(theme) {
        for spec in [&grad.start, &grad.end] {
            let val = serde_json::Value::String(spec.clone());
            collect_colors_from_json(&val, &mut seen, &mut colors);
        }
    }

    colors.sort_by_key(|&c| {
        let (r, g, b) = bashmenu_tui::color_to_rgb(c);
        let (h, s, _v) = bashmenu_tui::modals::color_picker::rgb_to_hsv(r, g, b);
        let lum = (r as u32 * 299 + g as u32 * 587 + b as u32 * 114) / 1000;
        let is_chromatic = u8::from(s >= 0.08);
        let hue_bucket = if is_chromatic == 1 {
            ((h / 15.0).floor() as u16) % 24
        } else {
            0
        };
        (is_chromatic, hue_bucket, lum, r, g, b)
    });
    colors
}

#[cfg(test)]
mod tint_ui_tests {
    use super::*;
    use ratatui::layout::Rect;

    #[test]
    fn test_tinted_group_and_empty_bg_click_to_focus() {
        let html = r##"
<!DOCTYPE html>
<html>
<body>
  <tbody id="clock" height="5" border="single" tint="0%">
    <tr><td><object type="clock" /></td></tr>
  </tbody>
  <tbody id="menu" flex="1" scroll="vertical">
    <tr data-for="item"><td data-slot="label" /></tr>
  </tbody>
</body>
</html>
"##;
        let tpl =
            bashmenu_tui::parse_layout_template("menu-tint-test", html).expect("parse layout");
        let theme = bashmenu_core::Theme::default();
        let styles = bashmenu_tui::ResolvedThemeStyles::from_theme_with_tier(
            &theme,
            true,
            bashmenu_tui::ColorTier::TrueColor,
        );
        let area = Rect::new(0, 0, 60, 20);
        // Click empty background inside `#clock` (row 2, right edge inside border)
        let hit = hit_test_menu_preview_ex(55, 3, area, &styles, &tpl);
        assert!(
            matches!(hit, Some(MenuPreviewHit::Tint(ref id, _, _, _)) if id == "clock"),
            "expected Tint(\"clock\") hit on empty space inside #clock, got {hit:?}"
        );

        // Verify ThemeEditorState `Colors -> Tinted` dropdown sync & `select_tint_id`
        let mut state =
            ThemeEditorState::new(PathBuf::from("/tmp/bashmenu-nonexistent-themes.yml"), None);
        state.sync_tinted_tokens(&tpl.tintable_regions());
        assert_eq!(state.tinted_id_count(), 1);
        assert!(state.select_tint_id("clock"));
        assert!(state.expanded_categories.contains(&TokenCategory::Colors));
        assert!(state.tinted_expanded);
        assert!(matches!(
            state.current_selected_token().map(|t| &t.kind),
            Some(TokenKind::TintOpacity(id)) if id == "clock"
        ));

        // Verify `Tinted` group appears immediately under `Colors`, and a non-selectable
        // `Divider` separates the last tinted token from `Background Color` when expanded.
        let rows = state.visible_rows();
        let colors_pos = rows
            .iter()
            .position(|r| *r == TreeRow::Category(TokenCategory::Colors))
            .expect("Colors category visible");
        assert_eq!(rows.get(colors_pos + 1), Some(&TreeRow::TintGroup));
        let div_pos = rows
            .iter()
            .position(|r| *r == TreeRow::Divider)
            .expect("Divider after expanded Tinted items");
        assert_eq!(div_pos, colors_pos + 5); // TintGroup + 3 tokens for "clock" + Divider
        state.select_visible_row(div_pos - 1);
        state.move_selected_row(1);
        assert_eq!(state.selected_row, div_pos + 1);
        state.move_selected_row(-1);
        assert_eq!(state.selected_row, div_pos - 1);

        // Verify mouse-wheel viewport scrolling does not snap back to `selected_row`
        state.select_visible_row(rows.len().saturating_sub(1));
        state.adjust_scroll(10);
        assert!(state.scroll_offset > 0);
        let prev_offset = state.scroll_offset;
        state.scroll_sidebar_up(prev_offset);
        state.adjust_scroll(10);
        assert_eq!(state.scroll_offset, 0);

        // Keyboard selection re-enables following selection
        state.select_visible_row(rows.len().saturating_sub(1));
        state.adjust_scroll(10);
        assert!(state.scroll_offset > 0);
    }

    #[test]
    fn widgets_clock_auto_detection_and_overrides() {
        let mut state =
            ThemeEditorState::new(PathBuf::from("/tmp/bashmenu-nonexistent-themes.yml"), None);
        // Without a clock widget in layout or `widget-clock` in theme, `Widgets:` is hidden
        state.sync_widget_tokens(&[], &[]);
        assert!(!state.has_widget_tokens());
        assert!(!state
            .visible_rows()
            .contains(&TreeRow::Category(TokenCategory::Widgets)));

        let no_clock_html = r##"<!DOCTYPE html><html><body><table><tbody id="menu" flex="1"></tbody></table></body></html>"##;
        let no_clock_tpl =
            bashmenu_tui::parse_layout_template("no-clock", no_clock_html).expect("parse");
        assert!(no_clock_tpl.clock_widgets().is_empty());

        let clock_html = r##"<!DOCTYPE html><html><body><table>
            <tbody height="auto">
                <tr><td><object id="utc-clock" type="clock" format="12h" seconds="true" blink="false" font="led" date="true" align="center" token="title" timezone="UTC" /></td></tr>
            </tbody>
            <tbody id="menu" flex="1"></tbody>
        </table></body></html>"##;
        let clock_tpl =
            bashmenu_tui::parse_layout_template("with-clock", clock_html).expect("parse");
        let clocks = clock_tpl.clock_widgets();
        assert_eq!(clocks.len(), 1);
        assert_eq!(clocks[0].id, "utc-clock");
        state.sync_widget_tokens(&clocks, &[]);
        assert!(state.has_widget_tokens());
        assert!(state
            .visible_rows()
            .contains(&TreeRow::Category(TokenCategory::Widgets)));

        // Layout defaults show as `(auto)` until overridden
        assert_eq!(
            state.get_token_value_display(&TokenItem {
                label: "Format".to_string(),
                kind: TokenKind::WidgetClockAttr {
                    clock_id: "utc-clock".to_string(),
                    attr: "format".to_string(),
                }
            }),
            "12h (auto)"
        );
        assert_eq!(
            state.get_token_value_display(&TokenItem {
                label: "Blink".to_string(),
                kind: TokenKind::WidgetClockAttr {
                    clock_id: "utc-clock".to_string(),
                    attr: "blink".to_string(),
                }
            }),
            "false (auto)"
        );
        assert_eq!(
            state.get_token_value_display(&TokenItem {
                label: "Timezone".to_string(),
                kind: TokenKind::WidgetClockAttr {
                    clock_id: "utc-clock".to_string(),
                    attr: "timezone".to_string(),
                }
            }),
            "UTC (auto)"
        );

        // Select and cycle clock fields
        assert!(state.select_widget_clock("utc-clock"));
        assert!(state.expanded_categories.contains(&TokenCategory::Widgets));
        assert!(state.expanded_clocks.contains("utc-clock"));
        assert!(matches!(
            state.current_selected_token().map(|t| &t.kind),
            Some(TokenKind::WidgetClockAttr { clock_id, attr }) if clock_id == "utc-clock" && attr == "format"
        ));

        for attr in [
            "format",
            "seconds",
            "blink",
            "font",
            "date",
            "date-font",
            "align",
            "color-token",
        ] {
            state.cycle_widget_clock_attr("utc-clock", attr);
        }
        state.set_widget_clock_attr("utc-clock", "timezone", Some("UTC-5".to_string()));

        let wc = state
            .current_theme
            .widget_clocks
            .as_ref()
            .and_then(|m| m.get("utc-clock"))
            .expect("widget-clocks.utc-clock populated");
        assert_eq!(wc.format.as_deref(), Some("24h"));
        assert_eq!(wc.seconds, Some(false));
        assert_eq!(wc.blink, Some(true));
        assert_eq!(wc.font.as_deref(), Some("led-bold"));
        assert_eq!(wc.date, Some(false));
        assert_eq!(wc.date_font.as_deref(), Some("serif-bold"));
        assert_eq!(wc.align.as_deref(), Some("right"));
        assert_eq!(wc.color_token.as_deref(), Some("text"));
        assert_eq!(wc.timezone.as_deref(), Some("UTC-5"));

        // Resetting all 9 fields prunes `widget_clocks` back to `None`
        for attr in [
            "format",
            "seconds",
            "blink",
            "font",
            "date",
            "date-font",
            "align",
            "color-token",
            "timezone",
        ] {
            state.select_widget_clock("utc-clock");
            let target_kind = TokenKind::WidgetClockAttr {
                clock_id: "utc-clock".to_string(),
                attr: attr.to_string(),
            };
            if let Some(idx) = state.tokens.iter().position(|t| t.kind == target_kind) {
                let rows = state.visible_rows();
                if let Some(r_idx) = rows.iter().position(|r| *r == TreeRow::Token(idx)) {
                    state.select_visible_row(r_idx);
                    assert!(state.reset_selected_token_to_default().is_some());
                }
            }
        }
        assert!(state.current_theme.widget_clocks.is_none());
    }

    #[test]
    fn widgets_plugin_auto_detection_and_overrides() {
        let mut state =
            ThemeEditorState::new(PathBuf::from("/tmp/bashmenu-nonexistent-themes.yml"), None);
        let plugin_meta = bashmenu_tui::PluginWidgetMeta {
            id: "otd".to_string(),
            name: "otd".to_string(),
            attrs: vec![
                ("height".to_string(), "auto".to_string()),
                ("tint".to_string(), "0%".to_string()),
                ("token".to_string(), "text".to_string()),
                ("refresh".to_string(), "3600".to_string()),
            ],
            scripts: vec!["{plugin_dir:otd}/otd.sh".to_string()],
            plugin_dir: None,
        };
        state.sync_widget_tokens(&[], &[plugin_meta]);
        assert!(state.has_widget_tokens());
        assert!(state.select_widget_plugin("otd"));
        assert!(state.expanded_categories.contains(&TokenCategory::Widgets));
        assert!(state.expanded_plugins.contains("otd"));

        // Layout default shows `(layout)` until overridden
        assert_eq!(
            state.get_token_value_display(&TokenItem {
                label: "refresh".to_string(),
                kind: TokenKind::WidgetPluginAttr {
                    plugin_id: "otd".to_string(),
                    attr: "refresh".to_string(),
                }
            }),
            "3600 (layout)"
        );

        // Cycle tint (5% steps from layout default 0%) and +/- adjust
        state.cycle_widget_plugin_attr("otd", "tint");
        assert_eq!(state.widget_plugin_override("otd", "tint"), Some("5%"));
        state.cycle_widget_plugin_attr("otd", "tint");
        assert_eq!(state.widget_plugin_override("otd", "tint"), Some("10%"));
        assert_eq!(state.adjust_widget_plugin_tint("otd", "tint", -5), 5);
        assert_eq!(state.adjust_widget_plugin_tint("otd", "tint", -10), 0);
        assert_eq!(state.adjust_widget_plugin_tint("otd", "tint", 105), 100);
        state.cycle_widget_plugin_attr("otd", "tint");
        assert_eq!(state.widget_plugin_override("otd", "tint"), Some("0%"));

        // Verify Colors -> Tinted cycle matches 5% step & 100% -> 0% wrap
        assert_eq!(state.cycle_tint_opacity("clock"), 5);
        assert_eq!(state.adjust_tint_opacity("clock", 95), 100);
        assert_eq!(state.cycle_tint_opacity("clock"), 0);

        state.set_widget_plugin_attr("otd", "refresh", Some("600".to_string()));
        assert_eq!(state.widget_plugin_override("otd", "refresh"), Some("600"));

        state.set_widget_plugin_attr("otd", "tint", None);
        state.set_widget_plugin_attr("otd", "refresh", None);
        assert!(state.current_theme.widget_plugins.is_none());
    }

    #[test]
    fn plugin_attr_display_label_strips_data_prefix_except_data_if() {
        assert_eq!(plugin_attr_display_label("data-limit"), "limit");
        assert_eq!(plugin_attr_display_label("DATA-max-ts"), "max-ts");
        assert_eq!(plugin_attr_display_label("data-if"), "data-if");
        assert_eq!(plugin_attr_display_label("refresh"), "refresh");
        assert_eq!(plugin_attr_display_label("data-"), "data-");
        assert_eq!(plugin_attr_display_label("ééé"), "ééé");
    }

    #[test]
    fn plugin_var_constraint_parsing_validation_and_stepping() {
        // 1. Choices (plain and value:Label)
        let choices = PluginVarConstraint::parse("cpu, mem").unwrap();
        assert_eq!(
            choices,
            PluginVarConstraint::Choices(vec![
                ("cpu".to_string(), "cpu".to_string()),
                ("mem".to_string(), "mem".to_string()),
            ])
        );
        assert_eq!(choices.validate("MEM"), Ok("mem".to_string()));
        assert!(choices.validate("disk").is_err());
        assert_eq!(choices.step_value("cpu", 1), "mem");
        assert_eq!(choices.step_value("mem", 1), "cpu");
        assert_eq!(choices.step_value("cpu", -1), "mem");

        let labeled = PluginVarConstraint::parse("cpu:CPU %, mem:Memory %").unwrap();
        assert_eq!(
            labeled,
            PluginVarConstraint::Choices(vec![
                ("cpu".to_string(), "CPU %".to_string()),
                ("mem".to_string(), "Memory %".to_string()),
            ])
        );

        // 2. Integer range (default step 1 and explicit step)
        let int_range = PluginVarConstraint::parse("1..20").unwrap();
        assert_eq!(
            int_range,
            PluginVarConstraint::IntRange {
                min: 1,
                max: 20,
                step: 1
            }
        );
        assert_eq!(int_range.validate("12"), Ok("12".to_string()));
        assert!(int_range.validate("0").is_err());
        assert!(int_range.validate("21").is_err());
        assert!(int_range.validate("abc").is_err());
        assert_eq!(int_range.step_value("20", 1), "20");
        assert_eq!(int_range.step_value("1", -1), "1");
        assert_eq!(int_range.step_value("4", 1), "5");

        let int_step = PluginVarConstraint::parse("0..100:5").unwrap();
        assert_eq!(int_step.step_value("10", 1), "15");
        assert_eq!(int_step.step_value("0", -1), "0");

        // 3. Float range (inferred decimals & explicit step)
        let float_range = PluginVarConstraint::parse("0.0..1.0").unwrap();
        assert_eq!(
            float_range,
            PluginVarConstraint::FloatRange {
                min: 0.0,
                max: 1.0,
                step: 0.1,
                decimals: 1
            }
        );
        assert_eq!(float_range.validate("0.5"), Ok("0.5".to_string()));
        assert!(float_range.validate("1.5").is_err());
        assert_eq!(float_range.step_value("0.0", 1), "0.1");
        assert_eq!(float_range.step_value("1.0", 1), "1.0");
        assert_eq!(float_range.step_value("0.0", -1), "0.0");

        let float_step = PluginVarConstraint::parse("0.0..1.0:0.25").unwrap();
        assert_eq!(float_step.step_value("0.00", 1), "0.25");
        assert_eq!(float_step.step_value("0.25", 1), "0.50");

        // 4. Negative ranges & non-finite / malformed inputs
        let neg_int = PluginVarConstraint::parse("-10..10:2").unwrap();
        assert_eq!(neg_int.validate("-4"), Ok("-4".to_string()));
        assert_eq!(neg_int.step_value("-10", -1), "-10");
        assert_eq!(neg_int.step_value("-2", 1), "0");

        let neg_float = PluginVarConstraint::parse("-1.0..1.0:0.5").unwrap();
        assert_eq!(neg_float.step_value("-0.5", 1), "0.0");
        assert!(neg_float.validate("NaN").is_err());
        assert!(neg_float.validate("inf").is_err());
        assert!(neg_float.validate("-inf").is_err());

        // 5. Malformed ranges return None
        assert!(PluginVarConstraint::parse("").is_none());
        assert!(PluginVarConstraint::parse("foo..bar").is_none());
        assert!(PluginVarConstraint::parse("20..1").is_none());
        assert!(PluginVarConstraint::parse("1..20:0").is_none());
        assert!(PluginVarConstraint::parse("1.0..0.0").is_none());
        assert!(PluginVarConstraint::parse("0.0..1.0:-0.1").is_none());
    }

    #[test]
    fn themeedit_hides_data_valid_attrs_and_steps_constrained_plugin_vars() {
        let mut state =
            ThemeEditorState::new(PathBuf::from("/tmp/bashmenu-nonexistent-themes.yml"), None);
        let plugin_meta = bashmenu_tui::PluginWidgetMeta {
            id: "top-procs".to_string(),
            name: "top-procs".to_string(),
            attrs: vec![
                ("data-limit".to_string(), "4".to_string()),
                ("data-limit-valid".to_string(), "1..20".to_string()),
                ("data-sort".to_string(), "cpu".to_string()),
                ("data-sort-valid".to_string(), "cpu,mem".to_string()),
            ],
            scripts: vec![],
            plugin_dir: None,
        };
        state.sync_widget_tokens(&[], &[plugin_meta]);

        let plugin_attrs: Vec<&str> = state
            .tokens
            .iter()
            .filter_map(|t| match &t.kind {
                TokenKind::WidgetPluginAttr { attr, .. } => Some(attr.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(plugin_attrs, vec!["data-limit", "data-sort"]);

        // Both constrained tokens advertise inline steppers
        let limit_tok = state
            .tokens
            .iter()
            .find(|t| t.label == "limit")
            .unwrap()
            .clone();
        let sort_tok = state
            .tokens
            .iter()
            .find(|t| t.label == "sort")
            .unwrap()
            .clone();
        assert!(state.is_stepper_token(&limit_tok));
        assert!(state.is_stepper_token(&sort_tok));

        assert!(state.step_widget_plugin_constrained_attr("top-procs", "data-limit", 1));
        assert_eq!(
            state.widget_plugin_override("top-procs", "data-limit"),
            Some("5")
        );
        assert!(state.step_widget_plugin_constrained_attr("top-procs", "data-sort", 1));
        assert_eq!(
            state.widget_plugin_override("top-procs", "data-sort"),
            Some("mem")
        );
    }
}

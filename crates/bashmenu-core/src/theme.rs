//! Theme definitions and palette mapping for `bashmenu.themes`.

use crate::error::{BashMenuError, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// Default status gutter template when neither the active theme nor legacy
/// `bashmenu.yml` specifies a custom `status_gutter`.
pub const DEFAULT_STATUS_GUTTER: &str = "| Theme: {theme} | {user} | Battery: {battery} ({battery_stat}) | Version: {version} | {localip} | [b]{date_time_24_short}[/b]";

/// Canonical activity override section keys stored inside a theme palette.
pub const ACTIVITY_OVERRIDE_KEYS: [&str; 7] = [
    "bashedit",
    "modals",
    "menuedit",
    "toasts",
    "themeedit",
    "shortcutedit",
    "syntax",
];

/// Returns `true` if `token` stores a single scalar color rather than a `[fg, bg]` pair.
pub fn is_scalar_color_token(token: &str) -> bool {
    matches!(
        token,
        "background"
            | "highlight_text"
            | "selected_tab_text"
            | "input_box_text"
            | "input_box_unfocused_text"
    )
}

/// Returns the supported color override token keys for a given activity section name.
pub fn activity_override_tokens(activity_key: &str) -> &'static [&'static str] {
    match activity_key {
        "bashedit" => &[
            "background",
            "title",
            "text",
            "highlight",
            "highlight_text",
            "border",
            "divider",
            "accent",
            "selection",
            "selected_tab",
            "selected_tab_text",
            "unselected_tab",
            "line_numbers",
            "whitespace",
            "column_ruler",
            "gutter",
            "help_text",
            "footer",
            "shortcut_key",
            "scrollbar",
            "window_close_button",
        ],
        "modals" => &[
            "background",
            "title",
            "text",
            "highlight",
            "highlight_text",
            "border",
            "divider",
            "accent",
            "selection",
            "input_box",
            "input_box_text",
            "input_box_unfocused",
            "input_box_unfocused_text",
            "shortcut_key",
            "help_text",
            "gutter",
            "footer",
            "scrollbar",
            "shadow",
            "modal_yes_button",
            "modal_no_button",
            "modal_cancel_button",
            "window_close_button",
        ],
        "menuedit" => &[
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
            "input_box",
            "input_box_text",
            "input_box_unfocused",
            "input_box_unfocused_text",
            "shortcut_key",
            "help_text",
            "gutter",
            "footer",
            "scrollbar",
            "window_close_button",
        ],
        "shortcutedit" => &[
            "background",
            "title",
            "text",
            "highlight",
            "highlight_text",
            "border",
            "divider",
            "accent",
            "selection",
            "input_box",
            "input_box_text",
            "input_box_unfocused",
            "input_box_unfocused_text",
            "shortcut_key",
            "key_color",
            "help_text",
            "gutter",
            "footer",
            "scrollbar",
            "window_close_button",
        ],
        "themeedit" => &[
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
            "shortcut_key",
            "help_text",
            "gutter",
            "footer",
            "scrollbar",
            "window_close_button",
        ],
        "toasts" => &[
            "background",
            "title",
            "text",
            "gutter",
            "help_text",
            "toast_info",
            "toast_warning",
            "toast_error",
        ],
        "syntax" => &[
            "text",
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
        ],
        _ => &[],
    }
}

/// Builds default `-1` (inherit from base theme) activity override sub-maps for
/// `bashedit`, `modals`, `menuedit`, `toasts`, `themeedit`, and `shortcutedit`.
pub fn default_activity_overrides_map() -> HashMap<String, serde_json::Value> {
    let inherit_val = || serde_json::Value::Number((-1).into());
    let inherit_pair = || {
        serde_json::Value::Array(vec![
            serde_json::Value::Number((-1).into()),
            serde_json::Value::Number((-1).into()),
        ])
    };

    let mut overrides = HashMap::new();
    for &activity in &ACTIVITY_OVERRIDE_KEYS {
        let mut sub_map = serde_json::Map::new();
        for &tok in activity_override_tokens(activity) {
            let val = if is_scalar_color_token(tok) {
                inherit_val()
            } else {
                inherit_pair()
            };
            sub_map.insert(tok.to_string(), val);
        }
        overrides.insert(activity.to_string(), serde_json::Value::Object(sub_map));
    }
    overrides
}

/// Theme marquee scroll configuration
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MarqueeConfig {
    /// Separator character or string between scroll cycles
    #[serde(default = "default_marquee_char")]
    pub char: String,
    /// Number of separator repetitions
    #[serde(default = "default_marquee_gap")]
    pub gap: usize,
}

/// Default separator glyph for marquee scrolling (`"•"`).
fn default_marquee_char() -> String {
    "•".to_string()
}

/// Default spacing count between marquee repetitions (5).
fn default_marquee_gap() -> usize {
    5
}

impl Default for MarqueeConfig {
    /// Returns default marquee configuration with bullet separator and 5-column gap.
    fn default() -> Self {
        Self {
            char: default_marquee_char(),
            gap: default_marquee_gap(),
        }
    }
}

/// Window border and box drawing character definitions.
///
/// Each optional field allows overriding specific border characters (such as
/// single-line, double-line, or rounded corners) for window frames, gutters, and tees.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct WindowBorders {
    /// Horizontal border character (e.g., '─' or '═')
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_horizontal: Option<String>,
    /// Vertical border character (e.g., '│' or '║')
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_vertical: Option<String>,
    /// Top horizontal border override
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_horizontal_top: Option<String>,
    /// Bottom horizontal border override
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_horizontal_bottom: Option<String>,
    /// Left vertical border override
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_vertical_left: Option<String>,
    /// Right vertical border override
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_vertical_right: Option<String>,
    /// Top-left corner character (e.g., '┌')
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_top_left: Option<String>,
    /// Top-right corner character (e.g., '┐')
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_top_right: Option<String>,
    /// Bottom-left corner character (e.g., '└')
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_bottom_left: Option<String>,
    /// Bottom-right corner character (e.g., '┘')
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_bottom_right: Option<String>,
    /// Left T-junction connector ('├')
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_tee: Option<String>,
    /// Right T-junction connector ('┤')
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right_tee: Option<String>,
    /// Top T-junction connector ('┬')
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_tee: Option<String>,
    /// Bottom T-junction connector ('┴')
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bottom_tee: Option<String>,
    /// Left title decoration cap bracket (e.g., '[')
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_left_cap: Option<String>,
    /// Right title decoration cap bracket (e.g., ']')
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_right_cap: Option<String>,
    /// Horizontal border character for status/help gutter
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gutter_border: Option<String>,
    /// Vertical separator character within gutter columns
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gutter_separator: Option<String>,
    /// Left T-junction connector connecting gutter border to window frame
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gutter_left_tee: Option<String>,
    /// Right T-junction connector connecting gutter border to window frame
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gutter_right_tee: Option<String>,
    /// Top T-junction connector on gutter border
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gutter_top_tee: Option<String>,
    /// Bottom T-junction connector on gutter border
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gutter_bottom_tee: Option<String>,
    /// Shadow character used for modal backdrop effects (e.g., '▒' or '░')
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadow_char: Option<String>,
}

/// Theme divider configuration for separating menu sections.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct DividerConfig {
    /// Character repeated across the divider rule (e.g., '─' or '=')
    #[serde(skip_serializing_if = "Option::is_none")]
    pub char: Option<String>,
    /// Length of divider: either a fixed number or dynamic macro like `"{window_width}"`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length: Option<String>,
}

/// Visual layout style for toast notification popups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToastStyle {
    /// Classic toast with solid or glyph vertical left accent bar.
    #[default]
    Bar,
    /// Framed toast with double left border and single top/right/bottom frame.
    Framed,
}

impl ToastStyle {
    /// Parses a toast style name (defaults to `ToastStyle::Bar`).
    pub fn from_str_name(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "framed" | "box" | "border" => Self::Framed,
            _ => Self::Bar,
        }
    }

    /// Returns canonical lowercase YAML string representation.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Bar => "bar",
            Self::Framed => "framed",
        }
    }

    /// Returns user-facing display label for theme editor UI.
    pub fn display_label(&self) -> &'static str {
        match self {
            Self::Bar => "Bar",
            Self::Framed => "Framed",
        }
    }

    /// Toggles between `Bar` and `Framed` toast styles.
    pub fn toggle(self) -> Self {
        match self {
            Self::Bar => Self::Framed,
            Self::Framed => Self::Bar,
        }
    }
}

/// Theme toast notification configuration.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ToastConfig {
    /// Visual layout style (`"bar"` or `"framed"`, defaults to `"bar"`)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    /// Left accent indicator glyph (defaults to left half block `▌`)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub char: Option<String>,
    /// Optional legacy theme display duration in seconds before auto-dismissal
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout: Option<f64>,
}

/// Default boolean true for serde field defaults.
fn default_true() -> bool {
    true
}

/// Default wallpaper blending opacity (0.35).
fn default_opacity() -> f32 {
    0.35
}

/// Default wallpaper scaling mode (`"cover"`).
fn default_scaling() -> String {
    "cover".to_string()
}

/// Default wallpaper color quantization step (1).
fn default_quantization() -> usize {
    1
}

/// Default gradient start color (`"#1e293b"`).
fn default_gradient_start() -> String {
    "#1e293b".to_string()
}

/// Default gradient end color (`"#0f172a"`).
fn default_gradient_end() -> String {
    "#0f172a".to_string()
}

/// Default gradient direction (`"vertical"`).
fn default_gradient_direction() -> String {
    "vertical".to_string()
}

/// Default gradient rendering style (`"smooth"`).
fn default_gradient_style() -> String {
    "smooth".to_string()
}

/// Effective primary background type resolved from [`WallpaperConfig`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundType {
    /// Solid theme background color (no image or gradient).
    Solid,
    /// Image wallpaper file (with optional text-mode fallback).
    Image,
    /// Procedurally generated two-color gradient.
    Gradient,
}

/// Resolved background source for either pixel-mode or text-mode rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackgroundSource<'a> {
    /// Render no wallpaper (solid theme background).
    None,
    /// Render the specified image file path.
    Image(&'a str),
    /// Render a procedurally generated two-color gradient.
    Gradient(GradientConfig),
}

/// Configuration for a procedurally generated two-color gradient background.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GradientConfig {
    /// Starting color (hex `#RRGGBB` or named color)
    #[serde(default = "default_gradient_start")]
    pub start: String,

    /// Ending color (hex `#RRGGBB` or named color)
    #[serde(default = "default_gradient_end")]
    pub end: String,

    /// Gradient direction: `"vertical"`, `"horizontal"`, `"diagonal"`, or `"radial"`
    #[serde(default = "default_gradient_direction")]
    pub direction: String,

    /// Gradient style: `"smooth"`, `"dither"` (Floyd-Steinberg), `"halftone"` (ordered), or `"scanlines"`
    #[serde(default = "default_gradient_style")]
    pub style: String,
}

impl Default for GradientConfig {
    fn default() -> Self {
        Self {
            start: default_gradient_start(),
            end: default_gradient_end(),
            direction: default_gradient_direction(),
            style: default_gradient_style(),
        }
    }
}

/// Configuration for background wallpapers (theme or user settings)
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WallpaperConfig {
    /// Master switch for background wallpaper compositing
    #[serde(default = "default_true")]
    pub enabled: bool,

    /// Explicit primary background type: `"solid"`, `"image"`, or `"gradient"`.
    /// When omitted, inferred from `image` / `gradient` / `enabled`.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub background_type: Option<String>,

    /// Image path (e.g. assets/wallpapers/alaska-mountain.png or {config_dir}/...)
    #[serde(default)]
    pub image: Option<String>,

    /// Text-mode fallback when primary type is `"image"` and the terminal does
    /// not support Kitty Graphics or `/dev/fb0` pixel mode:
    /// - `None` (or empty): render the same `image` in halfblock/quarterblock mode
    /// - `Some("none")`: solid background (no wallpaper in text-cell terminals)
    /// - `Some("gradient")`: render `gradient` in text-cell terminals
    /// - `Some("<path>")`: render a custom fallback image file
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_image: Option<String>,

    /// Two-color gradient parameters (used when `type` is `"gradient"` or
    /// `fallback_image` is `"gradient"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gradient: Option<GradientConfig>,

    /// Opacity factor between 0.0 and 1.0 (blends wallpaper with theme background)
    #[serde(default = "default_opacity")]
    pub opacity: f32,

    /// Scaling mode: "cover", "stretch", "fit", "center", "tile"
    #[serde(default = "default_scaling")]
    pub scaling: String,

    /// Horizontal delta clustering threshold (0..128)
    #[serde(default)]
    pub clustering: usize,

    /// Color channel quantization (>= 1)
    #[serde(default = "default_quantization")]
    pub quantization: usize,

    /// Rendering mode (e.g. "halfblock", "quarterblock")
    #[serde(default)]
    pub mode: Option<String>,

    /// Background renderer preference:
    /// - `None` / `"auto"` / `"pixel"`: use full-pixel rendering (Kitty Graphics
    ///   Protocol or `/dev/fb0 -i`) when supported by the terminal, falling back
    ///   to ANSI character-cell rendering otherwise.
    /// - `"ansi"`: lock this theme to ANSI character-cell block rendering even
    ///   on full-pixel-capable terminals (preserves dither/halftone/scanline
    ///   character aesthetics).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub renderer: Option<String>,
}

impl Default for WallpaperConfig {
    /// Returns default wallpaper configuration enabled with 0.35 opacity and cover scaling.
    fn default() -> Self {
        Self {
            enabled: true,
            background_type: None,
            image: None,
            fallback_image: None,
            gradient: None,
            opacity: 0.35,
            scaling: "cover".to_string(),
            clustering: 0,
            quantization: 1,
            mode: Some("halfblock".to_string()),
            renderer: None,
        }
    }
}

impl WallpaperConfig {
    /// Resolves the effective primary background type (`Solid`, `Image`, or `Gradient`).
    pub fn effective_type(&self) -> BackgroundType {
        if !self.enabled {
            return BackgroundType::Solid;
        }
        match self
            .background_type
            .as_deref()
            .map(|s| s.trim().to_ascii_lowercase())
            .as_deref()
        {
            Some("solid") | Some("none") => BackgroundType::Solid,
            Some("gradient") => BackgroundType::Gradient,
            Some("image") => BackgroundType::Image,
            _ => {
                if self.image.as_deref().is_some_and(|s| !s.trim().is_empty()) {
                    BackgroundType::Image
                } else if self.gradient.is_some() {
                    BackgroundType::Gradient
                } else {
                    BackgroundType::Solid
                }
            }
        }
    }

    /// Returns `true` when this wallpaper is explicitly locked to ANSI
    /// character-cell rendering (`renderer: ansi`) rather than full-pixel
    /// Kitty Graphics / `/dev/fb0 -i` mode.
    pub fn prefers_ansi_renderer(&self) -> bool {
        self.renderer
            .as_deref()
            .map(str::trim)
            .is_some_and(|r| r.eq_ignore_ascii_case("ansi"))
    }

    /// Resolves the background source for full-pixel backends (Kitty Graphics / `/dev/fb0 -i`).
    pub fn effective_pixel_mode_source(&self) -> BackgroundSource<'_> {
        if self.prefers_ansi_renderer() {
            return BackgroundSource::None;
        }
        match self.effective_type() {
            BackgroundType::Solid => BackgroundSource::None,
            BackgroundType::Gradient => {
                BackgroundSource::Gradient(self.gradient.clone().unwrap_or_default())
            }
            BackgroundType::Image => match self.image.as_deref().map(str::trim) {
                Some(path) if !path.is_empty() => BackgroundSource::Image(path),
                _ => BackgroundSource::None,
            },
        }
    }

    /// Resolves the background source for non-pixel (character-cell) terminals,
    /// applying `fallback_image` when primary type is `Image`.
    pub fn effective_text_mode_source(&self) -> BackgroundSource<'_> {
        match self.effective_type() {
            BackgroundType::Solid => BackgroundSource::None,
            BackgroundType::Gradient => {
                BackgroundSource::Gradient(self.gradient.clone().unwrap_or_default())
            }
            BackgroundType::Image => match self.fallback_image.as_deref().map(str::trim) {
                None | Some("") => match self.image.as_deref().map(str::trim) {
                    Some(path) if !path.is_empty() => BackgroundSource::Image(path),
                    _ => BackgroundSource::None,
                },
                Some(fb) if fb.eq_ignore_ascii_case("same") => {
                    match self.image.as_deref().map(str::trim) {
                        Some(path) if !path.is_empty() => BackgroundSource::Image(path),
                        _ => BackgroundSource::None,
                    }
                }
                Some(fb) if fb.eq_ignore_ascii_case("none") => BackgroundSource::None,
                Some(fb) if fb.eq_ignore_ascii_case("gradient") => {
                    BackgroundSource::Gradient(self.gradient.clone().unwrap_or_default())
                }
                Some(custom_path) => BackgroundSource::Image(custom_path),
            },
        }
    }
}

/// Per-theme configuration for an `<object type="clock" ... />` widget (`widget-clocks.<id>`).
///
/// Any field left `None` inherits the attribute declared in the active HTML layout
/// (or the built-in clock default when omitted in the layout as well).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct WidgetClockConfig {
    /// Time format (`"12h"` or `"24h"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,

    /// Whether to display seconds (`true`/`false`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seconds: Option<bool>,

    /// Whether colons blink on odd seconds (`true`/`false`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blink: Option<bool>,

    /// Font style name (`"system"`, `"mini"`, `"thin"`, `"retro"`, `"led"`, `"led-bold"`, `"block"`, `"compact"`, `"tall"`, or any single-row Unicode font).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,

    /// Whether to display the date line underneath the clock (`true`/`false`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<bool>,

    /// Optional single-row Unicode font for the clock date line (`"plain"` or any Unicode font name).
    #[serde(rename = "date-font", skip_serializing_if = "Option::is_none")]
    pub date_font: Option<String>,

    /// Horizontal alignment (`"left"`, `"center"`, `"right"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<String>,

    /// Theme color token name for the clock digits (e.g., `"accent"`, `"title"`, `"text"`).
    #[serde(rename = "color-token", skip_serializing_if = "Option::is_none")]
    pub color_token: Option<String>,

    /// Timezone override (`"local"`, `"UTC"`, `"UTC-5"`, `"America/New_York"`, etc.).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,

    /// Optional custom label for the clock (e.g., `"Eastern"`, `"Tokyo HQ"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,

    /// Controls whether the live UTC offset / auto timezone tag is shown (`"auto"`, `"true"`, `"false"`).
    #[serde(
        rename = "show-timezone",
        default,
        deserialize_with = "deserialize_opt_string_scalar",
        skip_serializing_if = "Option::is_none"
    )]
    pub show_timezone: Option<String>,

    /// Placement of the clock label relative to the digits (`"inline"`, `"top"`, `"bottom"`, `"left"`, `"right"`, `"start"`, `"end"`).
    #[serde(rename = "label-pos", skip_serializing_if = "Option::is_none")]
    pub label_pos: Option<String>,
}

impl WidgetClockConfig {
    /// Returns `true` when no clock overrides are configured.
    pub fn is_empty(&self) -> bool {
        self.format.is_none()
            && self.seconds.is_none()
            && self.blink.is_none()
            && self.font.is_none()
            && self.date.is_none()
            && self.date_font.is_none()
            && self.align.is_none()
            && self.color_token.is_none()
            && self.timezone.is_none()
            && self.label.is_none()
            && self.show_timezone.is_none()
            && self.label_pos.is_none()
    }
}

/// Deserializes an optional YAML/JSON scalar (string, bool, number, or null)
/// into `Option<String>` so hand-edited unquoted booleans like `show-timezone: true`
/// parse cleanly alongside `"auto"`.
fn deserialize_opt_string_scalar<'de, D>(
    deserializer: D,
) -> std::result::Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let val = Option::<serde_json::Value>::deserialize(deserializer)?;
    match val {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(s)) => Ok(Some(s)),
        Some(serde_json::Value::Bool(b)) => Ok(Some(b.to_string())),
        Some(serde_json::Value::Number(n)) => Ok(Some(n.to_string())),
        Some(other) => Err(serde::de::Error::custom(format!(
            "expected scalar string/bool/number, got {other}"
        ))),
    }
}

/// Deserializes a YAML/JSON map whose values may be strings, numbers, or booleans into
/// `BTreeMap<String, String>`.
fn deserialize_string_scalar_map<'de, D>(
    deserializer: D,
) -> std::result::Result<std::collections::BTreeMap<String, String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = std::collections::BTreeMap::<String, serde_json::Value>::deserialize(deserializer)?;
    let mut out = std::collections::BTreeMap::new();
    for (k, v) in raw {
        let s = match v {
            serde_json::Value::String(s) => s,
            serde_json::Value::Number(n) => n.to_string(),
            serde_json::Value::Bool(b) => b.to_string(),
            serde_json::Value::Null => continue,
            other => {
                return Err(serde::de::Error::custom(format!(
                    "expected scalar string/number/bool for plugin attribute '{k}', got {other}"
                )));
            }
        };
        out.insert(k, s);
    }
    Ok(out)
}

/// Per-theme overrides for a `<object type="plugin" ... />` fragment (`widget-plugins.<id>`).
///
/// Keys match attributes declared on the plugin fragment's root `<div>` wrapper
/// (e.g. `height`, `tint`, `tint-color`, `tint-borders`, `token`, `refresh`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(transparent)]
pub struct WidgetPluginConfig {
    /// Attribute overrides keyed by attribute name (accepts YAML strings, numbers, or bools).
    #[serde(deserialize_with = "deserialize_string_scalar_map")]
    pub attrs: std::collections::BTreeMap<String, String>,
}

impl WidgetPluginConfig {
    /// Returns `true` when no plugin attribute overrides are configured.
    pub fn is_empty(&self) -> bool {
        self.attrs.is_empty()
    }
}

/// Per-ID HTML section tint overrides (`tints.<id>`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct TintConfig {
    /// Tint opacity percentage (`0..=100`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<u8>,

    /// Tint color token name or literal color string (e.g. `"shadow"`, `"#000000"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,

    /// Per-section override for whether the tint also covers section border glyphs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tint_borders: Option<bool>,
}

/// Wallpaper configuration setting representation in YAML (string path or full config map)
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum WallpaperSetting {
    /// Direct string path to image
    Simple(String),
    /// Structured configuration map
    Config(WallpaperConfig),
}

impl WallpaperSetting {
    /// Convert setting to concrete `WallpaperConfig`
    pub fn to_config(&self) -> WallpaperConfig {
        match self {
            WallpaperSetting::Simple(path) => WallpaperConfig {
                enabled: true,
                image: Some(path.clone()),
                ..WallpaperConfig::default()
            },
            WallpaperSetting::Config(cfg) => cfg.clone(),
        }
    }
}

/// A single theme palette and border definition.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Theme {
    /// Marquee scroll configuration
    #[serde(skip_serializing_if = "Option::is_none")]
    pub marquee: Option<MarqueeConfig>,

    /// Optional HTML layout template name associated with this theme (e.g.
    /// `"menu"`, `"menu-rtl"`, `"menu-compact"`, `"menu-centered"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<String>,

    /// Optional HTML note layout template name associated with this theme
    /// (e.g. `"note-layout"`). Can be overridden by `settings.note_layout`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note_layout: Option<String>,

    /// Optional HTML layout template name for `menuedit` associated with this
    /// theme (e.g. `"menuedit"`). Can be overridden by
    /// `settings.menuedit_layout`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub menuedit_layout: Option<String>,

    /// Optional HTML layout template name for `shortcutedit` associated with
    /// this theme (e.g. `"shortcutedit"`). Can be overridden by
    /// `settings.shortcutedit_layout`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shortcutedit_layout: Option<String>,

    /// Optional HTML layout template name for `bashedit` associated with this
    /// theme (e.g. `"bashedit"`). Can be overridden by
    /// `settings.bashedit_layout`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bashedit_layout: Option<String>,

    /// Optional HTML layout template name for `themeedit` associated with this
    /// theme (e.g. `"themeedit"`). Can be overridden by
    /// `settings.themeedit_layout`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub themeedit_layout: Option<String>,

    /// Optional HTML layout template name for the universal modal shell (`modal.html`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modal_layout: Option<String>,

    /// Optional HTML layout template name for 16x16 grid picker modals (`modal-gridpicker.html`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gridpicker_layout: Option<String>,

    /// Optional HTML layout template name for the color picker modal (`modal-colorpicker.html`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colorpicker_layout: Option<String>,

    /// Optional HTML layout template name for the file picker modal (`modal-filepicker.html`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filepicker_layout: Option<String>,

    /// Optional HTML layout template name for the wallpaper config modal (`modal-background.html`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_layout: Option<String>,

    /// Optional HTML layout template name for the spellcheck modal (`modal-spellcheck.html`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spellcheck_layout: Option<String>,

    /// Optional HTML layout template name for the menu item edit modal (`modal-itemedit.html`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub itemedit_layout: Option<String>,

    /// Optional HTML layout template name for the leader settings modal (`modal-leaders.html`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leaders_layout: Option<String>,

    /// Optional HTML layout template name for the shortcut edit modal (`modal-shortcutedit.html`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shortcut_modal_layout: Option<String>,

    /// Optional HTML layout template name for the Linux TTY mouse settings modal (`modal-mouse.html`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mouse_layout: Option<String>,

    /// Optional HTML layout template name for the built-in calculator modal (`modal-calculator.html`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calculator_layout: Option<String>,

    /// Optional HTML layout template name for the built-in clock/stopwatch/timer modal (`modal-clock.html`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_layout: Option<String>,

    /// Optional HTML layout template name for the Date Picker modal (`modal-datepicker.html`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datepicker_layout: Option<String>,

    /// Optional HTML layout template name for the Time Picker modal (`modal-timepicker.html`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timepicker_layout: Option<String>,

    /// Optional HTML layout template name for the Date & Time Picker modal (`modal-datetimepicker.html`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datetimepicker_layout: Option<String>,

    /// Selection indicator symbol
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indicator: Option<String>,

    /// Default menu item icon for items without an explicitly configured icon
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_icon: Option<String>,

    /// Optional loading spinner style override for this theme
    /// (`"braille"`, `"dots"`, `"arc"`, `"quarter"`, `"bounce"`, `"blocks"`,
    /// `"clock"`, `"moon"`, `"ascii"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spinner_style: Option<String>,

    /// Optional per-theme status gutter template (supports placeholders like
    /// `{theme}`, `{user}`, `{battery}`, `{date_time_24_short}`, BBCode, etc.).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_gutter: Option<String>,

    /// Whether menu selection indicators are displayed by default for this theme (defaults to `true`)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_indicators: Option<bool>,

    /// Whether menu item icons are displayed by default for this theme (defaults to `true`)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_icons: Option<bool>,

    /// Whether menu hotkey shortcuts are displayed by default for this theme (defaults to `true`)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_shortcuts: Option<bool>,

    /// Whether menu dividers are displayed by default for this theme (defaults to `true`)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_dividers: Option<bool>,

    /// Whether section `tint` overlays also cover section border glyphs (defaults to `true`)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tint_borders: Option<bool>,

    /// Per-ID HTML section tint overrides (`tints.<id>.opacity`, `color`, `tint_borders`)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tints: Option<HashMap<String, TintConfig>>,

    /// Per-theme `<object type="clock" />` widget overrides (`widget-clocks.<id>`)
    #[serde(
        rename = "widget-clocks",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub widget_clocks: Option<std::collections::BTreeMap<String, WidgetClockConfig>>,

    /// Per-theme `<object type="plugin" />` widget overrides (`widget-plugins.<id>`)
    #[serde(
        rename = "widget-plugins",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub widget_plugins: Option<std::collections::BTreeMap<String, WidgetPluginConfig>>,

    /// Window borders and frame glyphs
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<WindowBorders>,

    /// Divider styling
    #[serde(skip_serializing_if = "Option::is_none")]
    pub divider: Option<DividerConfig>,

    /// Toast notification settings
    #[serde(skip_serializing_if = "Option::is_none")]
    pub toast: Option<ToastConfig>,

    /// 256-color palette tier mapping token names to [fg, bg] or color identifiers
    #[serde(rename = "256", skip_serializing_if = "Option::is_none")]
    pub colors_256: Option<HashMap<String, serde_json::Value>>,

    /// 16-color ANSI fallback palette tier
    #[serde(rename = "16", skip_serializing_if = "Option::is_none")]
    pub colors_16: Option<HashMap<String, serde_json::Value>>,

    /// 8-color ANSI fallback palette tier
    #[serde(rename = "8", skip_serializing_if = "Option::is_none")]
    pub colors_8: Option<HashMap<String, serde_json::Value>>,

    /// Background wallpaper configuration
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<WallpaperSetting>,

    /// Additional arbitrary theme fields
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

impl Theme {
    /// Resolves wallpaper configuration from `background`, `theme_background`, or `wallpaper`
    pub fn wallpaper_config(&self) -> Option<WallpaperConfig> {
        if let Some(bg) = &self.background {
            return Some(bg.to_config());
        }
        if let Some(val) = self
            .extra
            .get("theme_background")
            .or_else(|| self.extra.get("wallpaper"))
        {
            if let Ok(setting) = serde_json::from_value::<WallpaperSetting>(val.clone()) {
                return Some(setting.to_config());
            }
        }
        None
    }

    /// Resolves the default icon for menu items, falling back to
    /// `DEFAULT_ITEM_ICON`.
    pub fn resolved_default_icon(&self) -> &str {
        self.default_icon
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(DEFAULT_ITEM_ICON)
    }

    /// Returns `true` when this theme defines no color palettes (256, 16, or 8),
    /// indicating the built-in no-color terminal-default theme.
    pub fn has_no_color_palettes(&self) -> bool {
        self.colors_256.is_none() && self.colors_16.is_none() && self.colors_8.is_none()
    }

    /// Creates the hardcoded, non-deletable built-in `[ default ]` theme.
    ///
    /// Emits no ANSI color codes so the terminal's native foreground and
    /// background colors are used throughout, with clean single-line borders.
    pub fn builtin_default() -> Self {
        let mut t = Self::default();
        let borders = WindowBorders {
            border_horizontal: Some("─".to_string()),
            border_vertical: Some("│".to_string()),
            border_top_left: Some("┌".to_string()),
            border_top_right: Some("┐".to_string()),
            border_bottom_left: Some("└".to_string()),
            border_bottom_right: Some("┘".to_string()),
            left_tee: Some("├".to_string()),
            right_tee: Some("┤".to_string()),
            top_tee: Some("┬".to_string()),
            bottom_tee: Some("┴".to_string()),
            ..Default::default()
        };
        t.window = Some(borders);
        t.indicator = Some("> ".to_string());
        t.default_icon = Some(DEFAULT_ITEM_ICON.to_string());
        t.divider = Some(DividerConfig {
            char: Some("─".to_string()),
            length: Some("{window_width}".to_string()),
        });
        t.marquee = Some(MarqueeConfig {
            char: "•".to_string(),
            gap: 4,
        });
        t.toast = Some(ToastConfig {
            style: None,
            char: Some("▌".to_string()),
            timeout: Some(2.0),
        });
        t
    }

    /// Creates a base monochrome theme with clean single-line borders,
    /// white-on-black/transparent text, and standard indicators.
    pub fn monochrome() -> Self {
        let mut t = Self::default();
        let borders = WindowBorders {
            border_horizontal: Some("─".to_string()),
            border_vertical: Some("│".to_string()),
            border_top_left: Some("┌".to_string()),
            border_top_right: Some("┐".to_string()),
            border_bottom_left: Some("└".to_string()),
            border_bottom_right: Some("┘".to_string()),
            left_tee: Some("├".to_string()),
            right_tee: Some("┤".to_string()),
            top_tee: Some("┬".to_string()),
            bottom_tee: Some("┴".to_string()),
            ..Default::default()
        };
        t.window = Some(borders);
        t.indicator = Some("> ".to_string());
        t.default_icon = Some(DEFAULT_ITEM_ICON.to_string());
        t.divider = Some(DividerConfig {
            char: Some("─".to_string()),
            length: Some("{window_width}".to_string()),
        });
        t.marquee = Some(MarqueeConfig {
            char: "•".to_string(),
            gap: 4,
        });
        t.toast = Some(ToastConfig {
            style: None,
            char: Some("▌".to_string()),
            timeout: Some(2.0),
        });

        let mut colors = HashMap::new();
        let make_pair = |fg: i64, bg: i64| -> serde_json::Value {
            serde_json::Value::Array(vec![
                serde_json::Value::Number(fg.into()),
                serde_json::Value::Number(bg.into()),
            ])
        };
        colors.insert(
            "background".to_string(),
            serde_json::Value::Number(0.into()),
        );
        colors.insert("title".to_string(), make_pair(255, -1));
        colors.insert("text".to_string(), make_pair(255, -1));
        colors.insert("highlight".to_string(), make_pair(0, 255));
        colors.insert(
            "highlight_text".to_string(),
            serde_json::Value::Number(0.into()),
        );
        colors.insert("border".to_string(), make_pair(250, -1));
        colors.insert("divider".to_string(), make_pair(245, -1));
        colors.insert("accent".to_string(), make_pair(255, -1));
        colors.insert("shortcut_key".to_string(), make_pair(255, -1));
        colors.insert("key_color".to_string(), make_pair(255, -1));
        colors.insert("selection".to_string(), make_pair(0, 255));
        colors.insert("selected_tab".to_string(), make_pair(0, 255));
        colors.insert(
            "selected_tab_text".to_string(),
            serde_json::Value::Number(0.into()),
        );
        colors.insert("unselected_tab".to_string(), make_pair(245, -1));
        colors.insert("line_numbers".to_string(), make_pair(242, -1));
        colors.insert("whitespace".to_string(), make_pair(242, -1));
        colors.insert("column_ruler".to_string(), make_pair(238, 236));
        colors.insert("gutter".to_string(), make_pair(242, -1));
        colors.insert("footer".to_string(), make_pair(245, -1));
        colors.insert("help_text".to_string(), make_pair(250, -1));
        colors.insert("plugin".to_string(), make_pair(250, -1));
        colors.insert("window_close_button".to_string(), make_pair(255, -1));
        colors.insert("scrollbar".to_string(), make_pair(245, -1));
        colors.insert("shadow".to_string(), make_pair(236, -1));
        colors.insert("modal_yes_button".to_string(), make_pair(255, -1));
        colors.insert("input_box".to_string(), make_pair(255, 236));
        colors.insert(
            "input_box_text".to_string(),
            serde_json::Value::Number(255.into()),
        );
        colors.insert("input_box_unfocused".to_string(), make_pair(248, 234));
        colors.insert(
            "input_box_unfocused_text".to_string(),
            serde_json::Value::Number(248.into()),
        );
        colors.insert("modal_no_button".to_string(), make_pair(250, -1));
        colors.insert("modal_cancel_button".to_string(), make_pair(245, -1));
        colors.insert("toast_info".to_string(), make_pair(255, -1));
        colors.insert("toast_warning".to_string(), make_pair(250, -1));
        colors.insert("toast_error".to_string(), make_pair(245, -1));
        colors.extend(default_activity_overrides_map());
        t.colors_256 = Some(colors);
        t
    }
}

/// Default menu item glyph for items without an explicitly configured icon.
pub const DEFAULT_ITEM_ICON: &str = "{nf:>:#f105}";

/// Special identifier constant for the hardcoded built-in default theme.
/// Uses terminal default foreground/background with no color codes.
pub const DEFAULT_THEME_LABEL: &str = "[ default ]";

/// Checks if a theme string specifies the hardcoded built-in default theme.
/// Matches `"[ default ]"` or `"[default]"` (case-insensitively).
pub fn is_default_theme_spec(name: &str) -> bool {
    let trimmed = name.trim();
    trimmed.eq_ignore_ascii_case(DEFAULT_THEME_LABEL) || trimmed.eq_ignore_ascii_case("[default]")
}

/// Special identifier constant for pseudo-random theme selection.
pub const RANDOM_THEME_LABEL: &str = "[ random ]";

/// Checks if a theme string specifies random theme selection.
/// Matches `"[ random ]"`, `"[Random]"`, or `"Random"` (case-insensitively).
pub fn is_random_theme_spec(name: &str) -> bool {
    let trimmed = name.trim();
    trimmed.eq_ignore_ascii_case(RANDOM_THEME_LABEL)
        || trimmed.eq_ignore_ascii_case("[Random]")
        || trimmed.eq_ignore_ascii_case("Random")
}

/// Type alias for all loaded themes mapped by theme name
pub type ThemeCollection = HashMap<String, Theme>;

/// Selects a pseudo-random theme from available themes, skipping random specs.
pub fn pick_random_theme(themes: &ThemeCollection) -> Option<(&str, &Theme)> {
    let eligible: Vec<(&str, &Theme)> = themes
        .iter()
        .filter(|(k, _)| !is_random_theme_spec(k) && !is_default_theme_spec(k))
        .map(|(k, v)| (k.as_str(), v))
        .collect();
    if eligible.is_empty() {
        return None;
    }
    let seed = if let Ok(mut f) = fs::File::open("/dev/urandom") {
        use std::io::Read;
        let mut buf = [0u8; 8];
        if f.read_exact(&mut buf).is_ok() {
            u64::from_ne_bytes(buf)
        } else {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(42)
        }
    } else {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(42)
    };
    let idx = (seed as usize) % eligible.len();
    Some(eligible[idx])
}

/// Loads and parses theme definitions from `bashmenu.themes`.
pub fn load_themes<P: AsRef<Path>>(path: P) -> Result<ThemeCollection> {
    let p = path.as_ref();
    let content = fs::read_to_string(p).map_err(|e| BashMenuError::Io {
        path: p.to_path_buf(),
        source: e,
    })?;
    let themes: ThemeCollection = serde_saphyr::from_str(&content)?;
    Ok(themes)
}

/// Saves theme collection to disk in alphabetical order.
pub fn save_themes<P: AsRef<Path>>(path: P, themes: &ThemeCollection) -> Result<()> {
    if crate::is_no_save_mode() {
        return Err(BashMenuError::NoSaveMode);
    }
    let p = path.as_ref();
    let mut entries: Vec<(&String, &Theme)> = themes.iter().collect();
    entries.sort_by(|(a, _), (b, _)| {
        a.to_ascii_lowercase()
            .cmp(&b.to_ascii_lowercase())
            .then_with(|| a.cmp(b))
    });
    let mut map = serde_json::Map::new();
    for (k, v) in entries {
        map.insert(k.clone(), serde_json::to_value(v)?);
    }
    let yaml_body = serde_saphyr::to_string(&map)?.replace(": =\n", ": '='\n");
    fs::write(p, yaml_body).map_err(|e| BashMenuError::Io {
        path: p.to_path_buf(),
        source: e,
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_load_themes_fixture() {
        let fixture_path = Path::new("../../defaults/bashmenu.themes");
        if fixture_path.exists() {
            let themes = load_themes(fixture_path).expect("Failed to load bashmenu.themes");
            assert!(themes.contains_key("dracula"), "dracula theme must exist");
            assert!(
                themes.contains_key("alaska-mountain"),
                "alaska-mountain theme must exist"
            );

            let dracula = &themes["dracula"];
            assert_eq!(dracula.marquee.as_ref().map(|m| m.gap), Some(4));
            assert!(dracula.colors_256.is_some());
            assert!(dracula.window.is_some());
        }
    }

    #[test]
    fn test_theme_default_icon_resolution() {
        let mut theme = Theme::default();
        assert_eq!(theme.default_icon, None);
        assert_eq!(theme.resolved_default_icon(), DEFAULT_ITEM_ICON);
        assert_eq!(DEFAULT_ITEM_ICON, "{nf:>:#f105}");

        theme.default_icon = Some("{nf:*:#f005}".to_string());
        assert_eq!(theme.resolved_default_icon(), "{nf:*:#f005}");

        // Empty or whitespace falls back to default
        theme.default_icon = Some("   ".to_string());
        assert_eq!(theme.resolved_default_icon(), DEFAULT_ITEM_ICON);

        let mono = Theme::monochrome();
        assert_eq!(mono.resolved_default_icon(), DEFAULT_ITEM_ICON);
        assert_eq!(mono.default_icon.as_deref(), Some(DEFAULT_ITEM_ICON));
    }

    #[test]
    fn test_pick_random_theme_skips_random_specs() {
        let mut themes = ThemeCollection::new();
        themes.insert("[ Random ]".to_string(), Theme::default());
        themes.insert("Random".to_string(), Theme::default());
        themes.insert("[Random]".to_string(), Theme::default());

        // When only random specs are present, none should be eligible
        assert!(pick_random_theme(&themes).is_none());

        themes.insert("dracula".to_string(), Theme::default());
        let picked = pick_random_theme(&themes);
        assert!(picked.is_some());
        let (name, _) = picked.unwrap();
        assert_eq!(name, "dracula");
    }

    #[test]
    fn test_wallpaper_renderer_preference() {
        let mut cfg = WallpaperConfig {
            enabled: true,
            background_type: Some("gradient".to_string()),
            gradient: Some(GradientConfig::default()),
            ..WallpaperConfig::default()
        };

        // Default (None): full-pixel mode enabled
        assert!(!cfg.prefers_ansi_renderer());
        assert!(matches!(
            cfg.effective_pixel_mode_source(),
            BackgroundSource::Gradient(_)
        ));
        assert!(matches!(
            cfg.effective_text_mode_source(),
            BackgroundSource::Gradient(_)
        ));

        // Explicit "pixel" or "auto": full-pixel mode enabled
        cfg.renderer = Some("pixel".to_string());
        assert!(!cfg.prefers_ansi_renderer());
        assert!(matches!(
            cfg.effective_pixel_mode_source(),
            BackgroundSource::Gradient(_)
        ));
        cfg.renderer = Some("auto".to_string());
        assert!(!cfg.prefers_ansi_renderer());
        assert!(matches!(
            cfg.effective_pixel_mode_source(),
            BackgroundSource::Gradient(_)
        ));

        // Locked to "ansi" (case/whitespace-insensitive): pixel mode suppressed, text mode intact
        cfg.renderer = Some("  ANSI ".to_string());
        assert!(cfg.prefers_ansi_renderer());
        assert!(matches!(
            cfg.effective_pixel_mode_source(),
            BackgroundSource::None
        ));
        assert!(matches!(
            cfg.effective_text_mode_source(),
            BackgroundSource::Gradient(_)
        ));

        // Same for Image background
        let img_cfg = WallpaperConfig {
            enabled: true,
            background_type: Some("image".to_string()),
            image: Some("assets/wallpapers/alaska-mountain.png".to_string()),
            renderer: Some("ansi".to_string()),
            ..WallpaperConfig::default()
        };
        assert!(img_cfg.prefers_ansi_renderer());
        assert!(matches!(
            img_cfg.effective_pixel_mode_source(),
            BackgroundSource::None
        ));
        assert!(matches!(
            img_cfg.effective_text_mode_source(),
            BackgroundSource::Image("assets/wallpapers/alaska-mountain.png")
        ));
    }
}

//! Theme color mapping and Ratatui style conversion.

use crate::borders::ResolvedWindowBorders;
use crate::wallpaper::{color_to_rgb, rgb_to_ansi16_name, rgb_to_ansi8_name, rgb_to_xterm256};
use bashmenu_core::{activity_override_tokens, SyntaxSpan, SyntaxToken, Theme};
use ratatui::style::{Color, Modifier, Style};
use std::collections::HashMap;

/// Logical UI activity or program context for per-activity theme overrides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ThemeActivity {
    /// Primary `bashmenu` interactive menu screen (base theme palette).
    #[default]
    MainMenu,
    /// Built-in `bashedit` text editor.
    BashEdit,
    /// Modal dialog overlays across all BashMenu apps.
    Modals,
    /// Visual `menuedit` menu tree editor.
    MenuEdit,
    /// Popup toast notification banners.
    Toasts,
    /// Visual `themeedit` theme and palette editor.
    ThemeEdit,
    /// Custom keybinding and `shortcutedit` shortcuts screen.
    ShortcutEdit,
    /// Syntax highlighting token palette for `bashedit` and `bmpager`.
    Syntax,
}

impl ThemeActivity {
    /// Canonical YAML sub-map key for this activity inside a tier palette.
    pub fn yaml_key(self) -> &'static str {
        match self {
            Self::MainMenu => "bashmenu",
            Self::BashEdit => "bashedit",
            Self::Modals => "modals",
            Self::MenuEdit => "menuedit",
            Self::Toasts => "toasts",
            Self::ThemeEdit => "themeedit",
            Self::ShortcutEdit => "shortcutedit",
            Self::Syntax => "syntax",
        }
    }

    /// Legacy YAML sub-map aliases checked as read fallbacks when migrating themes.
    pub fn legacy_yaml_keys(self) -> &'static [&'static str] {
        match self {
            Self::BashEdit => &["editor"],
            Self::MenuEdit => &["menu_editor"],
            _ => &[],
        }
    }

    /// Returns all seven override activity variants excluding `MainMenu`.
    pub fn all_override_activities() -> &'static [ThemeActivity] {
        &[
            Self::BashEdit,
            Self::Modals,
            Self::MenuEdit,
            Self::Toasts,
            Self::ThemeEdit,
            Self::ShortcutEdit,
            Self::Syntax,
        ]
    }

    /// Returns the supported color token names for this activity.
    pub fn supported_tokens(self) -> &'static [&'static str] {
        match self {
            Self::MainMenu => &[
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
                "input_box",
                "input_box_text",
                "input_box_unfocused",
                "input_box_unfocused_text",
                "toast_info",
                "toast_warning",
                "toast_error",
            ],
            _ => activity_override_tokens(self.yaml_key()),
        }
    }
}

/// Returns `true` if a YAML color token or `[fg, bg]` pair represents `-1` inheritance.
pub fn is_inherited_color_value(val: &serde_json::Value) -> bool {
    match val {
        serde_json::Value::Null => true,
        serde_json::Value::Number(n) => n.as_i64().is_some_and(|i| i < 0),
        serde_json::Value::String(s) => s.trim().parse::<i64>().is_ok_and(|i| i < 0),
        serde_json::Value::Array(seq) => {
            !seq.is_empty() && seq.iter().all(is_inherited_color_value)
        }
        _ => false,
    }
}

/// Terminal color depth capability tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum ColorTier {
    /// 8 standard basic ANSI colors (e.g. Linux VT console TERM=linux)
    Color8,
    /// 16 high-intensity ANSI colors
    Color16,
    /// 256 indexed colors (xterm-256color)
    Color256,
    /// 24-bit TrueColor / RGB
    #[default]
    TrueColor,
}

impl ColorTier {
    /// Detects the active terminal color capability tier from environment
    /// variables.
    pub fn detect() -> Self {
        // 1. Explicit user override takes highest precedence
        if let Ok(tier) = std::env::var("BASHMENU_COLOR_TIER") {
            match tier.trim().to_ascii_lowercase().as_str() {
                "8" | "color8" | "basic" => return Self::Color8,
                "16" | "color16" => return Self::Color16,
                "256" | "color256" => return Self::Color256,
                "truecolor" | "24bit" | "rgb" => return Self::TrueColor,
                _ => {}
            }
        }

        // 2. Linux VT consoles lack TrueColor; check linux/console before COLORTERM
        // so inherited COLORTERM variables do not override basic Linux console.
        if let Ok(term) = std::env::var("TERM") {
            let t = term.trim().to_ascii_lowercase();
            if t == "linux" || t == "console" {
                return Self::Color8;
            }
            if t == "linux-16color" {
                return Self::Color16;
            }
        }

        // 3. Check COLORTERM for TrueColor support in modern terminal emulators
        if let Ok(colorterm) = std::env::var("COLORTERM") {
            let ct = colorterm.trim().to_ascii_lowercase();
            if ct == "truecolor" || ct == "24bit" {
                return Self::TrueColor;
            }
        }

        // 4. Inspect remaining TERM capabilities
        if let Ok(term) = std::env::var("TERM") {
            let t = term.trim().to_ascii_lowercase();
            if t == "vt100" || t == "vt102" || t == "dumb" {
                return Self::Color8;
            }
            if t.contains("16color") {
                return Self::Color16;
            }
            if t.contains("kitty")
                || t.contains("alacritty")
                || t.contains("ghostty")
                || t.contains("foot")
                || t.contains("wezterm")
            {
                return Self::TrueColor;
            }
            if t.contains("256color") {
                return Self::Color256;
            }
        }

        Self::TrueColor
    }
}

/// Downsamples a Ratatui `Color` to the closest standard ANSI 8-color.
pub fn downsample_color_to_8(color: Color) -> Color {
    if color == Color::Reset {
        return Color::Reset;
    }
    match color {
        Color::LightRed => Color::Red,
        Color::LightGreen => Color::Green,
        Color::LightYellow => Color::Yellow,
        Color::LightBlue => Color::Blue,
        Color::LightMagenta => Color::Magenta,
        Color::LightCyan => Color::Cyan,
        Color::DarkGray => Color::Black,
        Color::Gray => Color::White,
        Color::Black
        | Color::Red
        | Color::Green
        | Color::Yellow
        | Color::Blue
        | Color::Magenta
        | Color::Cyan
        | Color::White => color,
        _ => {
            let (r, g, b) = color_to_rgb(color);
            let name = rgb_to_ansi8_name(r, g, b);
            ansi_name_to_color(name)
        }
    }
}

/// Downsamples a Ratatui `Color` to the closest standard ANSI 16-color.
pub fn downsample_color_to_16(color: Color) -> Color {
    if color == Color::Reset {
        return Color::Reset;
    }
    match color {
        Color::Black
        | Color::Red
        | Color::Green
        | Color::Yellow
        | Color::Blue
        | Color::Magenta
        | Color::Cyan
        | Color::Gray
        | Color::DarkGray
        | Color::LightRed
        | Color::LightGreen
        | Color::LightYellow
        | Color::LightBlue
        | Color::LightMagenta
        | Color::LightCyan
        | Color::White => color,
        Color::Indexed(idx) if idx < 16 => ansi_index_to_color(idx),
        _ => {
            let (r, g, b) = color_to_rgb(color);
            let name = rgb_to_ansi16_name(r, g, b);
            ansi_name_to_color(name)
        }
    }
}

/// Downsamples a Ratatui `Color` according to the specified terminal `ColorTier`.
pub fn downsample_color_to_tier(color: Color, tier: ColorTier) -> Color {
    match tier {
        ColorTier::Color8 => downsample_color_to_8(color),
        ColorTier::Color16 => downsample_color_to_16(color),
        ColorTier::Color256 => {
            if color == Color::Reset {
                return Color::Reset;
            }
            match color {
                Color::Indexed(_) => color,
                Color::Rgb(r, g, b) => Color::Indexed(rgb_to_xterm256(r, g, b)),
                other => other,
            }
        }
        ColorTier::TrueColor => color,
    }
}

/// Maps a canonical ANSI color token name to a Ratatui `Color`.
pub fn ansi_name_to_color(name: &str) -> Color {
    match name {
        "COLOR_BLACK" | "BLACK" => Color::Black,
        "COLOR_RED" | "RED" => Color::Red,
        "COLOR_GREEN" | "GREEN" => Color::Green,
        "COLOR_YELLOW" | "YELLOW" => Color::Yellow,
        "COLOR_BLUE" | "BLUE" => Color::Blue,
        "COLOR_MAGENTA" | "MAGENTA" => Color::Magenta,
        "COLOR_CYAN" | "CYAN" => Color::Cyan,
        "COLOR_WHITE" | "WHITE" => Color::White,
        "COLOR_GREY" | "COLOR_GRAY" | "GRAY" => Color::DarkGray,
        "COLOR_BRIGHT_BLACK" => Color::DarkGray,
        "COLOR_BRIGHT_RED" => Color::LightRed,
        "COLOR_BRIGHT_GREEN" => Color::LightGreen,
        "COLOR_BRIGHT_YELLOW" => Color::LightYellow,
        "COLOR_BRIGHT_BLUE" => Color::LightBlue,
        "COLOR_BRIGHT_MAGENTA" => Color::LightMagenta,
        "COLOR_BRIGHT_CYAN" => Color::LightCyan,
        "COLOR_BRIGHT_WHITE" => Color::White,
        _ => Color::White,
    }
}

/// Maps an ANSI 0..15 index to a Ratatui `Color`.
pub fn ansi_index_to_color(idx: u8) -> Color {
    match idx {
        0 => Color::Black,
        1 => Color::Red,
        2 => Color::Green,
        3 => Color::Yellow,
        4 => Color::Blue,
        5 => Color::Magenta,
        6 => Color::Cyan,
        7 => Color::Gray,
        8 => Color::DarkGray,
        9 => Color::LightRed,
        10 => Color::LightGreen,
        11 => Color::LightYellow,
        12 => Color::LightBlue,
        13 => Color::LightMagenta,
        14 => Color::LightCyan,
        15 => Color::White,
        _ => Color::White,
    }
}

/// Resolved active theme styles for TUI rendering
#[derive(Debug, Clone)]
pub struct ResolvedThemeStyles {
    /// Window background color fill
    pub background: Color,
    /// Window frame and border line color
    pub border: Color,
    /// Interior panel/frame border color (e.g. nested panes in MenuEdit / ThemeEdit)
    pub inner_border: Color,
    /// Header/title bar style
    pub title: Style,
    /// Standard body text style
    pub text: Style,
    /// Highlighted/selected item style
    pub highlight: Style,
    /// Accent color style (e.g., active elements or key markers)
    pub accent: Style,
    /// Footer bar text style
    pub footer: Style,
    /// Status/help gutter bar style
    pub gutter: Style,
    /// Contextual help text style
    pub help_text: Style,
    /// Plugin status display row style
    pub plugin: Style,
    /// Text selection highlight style
    pub selection: Style,
    /// Shortcut key indicator style (e.g., `[1]` or `<F1>`)
    pub shortcut_key: Style,
    /// Key assignment badge color in shortcuts lists
    pub key_color: Style,
    /// Divider rule style
    pub divider: Style,
    /// Divider rule character
    pub divider_char: String,
    /// Whether divider spans the full screen width
    pub divider_is_screen_width: bool,
    /// Character used as delimiter in horizontal marquee tickers
    pub marquee_char: String,
    /// Space padding gap between marquee repetitions
    pub marquee_gap: usize,
    /// Window close button indicator style (e.g. `[X]`)
    pub window_close_button: Style,
    /// Selection indicator symbol (e.g. `> `)
    pub indicator_symbol: String,
    /// Default menu item icon glyph definition (e.g. `"{nf:>:#f105}"`)
    pub default_icon: String,
    /// Whether menu selection indicators are shown by default for this theme
    pub display_indicators: bool,
    /// Whether menu item icons are shown by default for this theme
    pub display_icons: bool,
    /// Whether menu hotkey shortcuts are shown by default for this theme
    pub display_shortcuts: bool,
    /// Whether menu dividers are shown by default for this theme
    pub display_dividers: bool,
    /// Whether HTML section `tint` overlays also cover section border glyphs (defaults to `true`)
    pub tint_borders: bool,
    /// Per-ID HTML section tint overrides resolved from `Theme::tints` (lowercase keys)
    pub tints: HashMap<String, bashmenu_core::TintConfig>,
    /// Per-theme `<object type="clock" />` widget overrides resolved from `Theme::widget_clocks` (lowercase keys)
    pub widget_clocks: std::collections::BTreeMap<String, bashmenu_core::WidgetClockConfig>,
    /// Per-theme `<object type="plugin" />` widget overrides resolved from `Theme::widget_plugins` (lowercase keys)
    pub widget_plugins: std::collections::BTreeMap<String, bashmenu_core::WidgetPluginConfig>,
    /// Resolved box-drawing glyphs for window borders
    pub borders: ResolvedWindowBorders,
    /// Visual layout style for toast notification popups
    pub toast_style: bashmenu_core::ToastStyle,
    /// Toast notification vertical accent indicator bar glyph
    pub toast_bar_char: String,
    /// Default display duration in seconds for toast popups
    pub toast_timeout: f64,
    /// Toast informational severity color
    pub toast_info: Color,
    /// Toast warning severity color
    pub toast_warning: Color,
    /// Toast error severity color
    pub toast_error: Color,
    /// Scrollbar track and thumb styling
    pub scrollbar: Style,
    /// Modal dialog drop-shadow style
    pub shadow: Style,
    /// Affirmative / Yes button style in modal dialogs
    pub modal_yes_button: Style,
    /// Negative / No button style in modal dialogs
    pub modal_no_button: Style,
    /// Cancel button style in modal dialogs
    pub modal_cancel_button: Style,
    /// Focused text input box style (fg = input_box_text, bg = input_box)
    pub input_box: Style,
    /// Unfocused text input box style (fg = input_box_unfocused_text, bg = input_box_unfocused)
    pub input_box_unfocused: Style,
    /// Active / selected tab style in tabbed interfaces
    pub selected_tab: Style,
    /// Inactive / unselected tab style in tabbed interfaces
    pub unselected_tab: Style,
    /// Line number gutter style in text editors
    pub line_numbers: Style,
    /// Visible whitespace glyph style in text editors
    pub whitespace: Style,
    /// Vertical 80-column ruler style in text editors (renders behind text)
    pub column_ruler: Style,
    /// Resolved syntax highlighting token palette for `bashedit` and `bmpager`
    pub syntax: ResolvedSyntaxPalette,
    /// Active terminal color capability tier
    pub tier: ColorTier,
    /// When `true` (built-in `[ default ]` no-color theme), unfocused text
    /// inputs render with `[` and `]` brackets so field bounds remain visible.
    pub use_unfocused_input_brackets: bool,
}

impl Default for ResolvedThemeStyles {
    /// Returns default fallback TUI styles when no custom theme is loaded.
    fn default() -> Self {
        Self {
            background: Color::Reset,
            border: Color::Cyan,
            inner_border: Color::Cyan,
            title: Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
            text: Style::default().fg(Color::White),
            highlight: Style::default()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
            accent: Style::default().fg(Color::LightCyan),
            footer: Style::default().fg(Color::DarkGray),
            gutter: Style::default().fg(Color::DarkGray),
            help_text: Style::default().fg(Color::Cyan),
            plugin: Style::default().fg(Color::Cyan),
            selection: Style::default().fg(Color::Black).bg(Color::Cyan),
            shortcut_key: Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
            key_color: Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
            divider: Style::default().fg(Color::Cyan),
            divider_char: "─".to_string(),
            divider_is_screen_width: false,
            marquee_char: "•".to_string(),
            marquee_gap: 4,
            window_close_button: Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
            indicator_symbol: "► ".to_string(),
            default_icon: bashmenu_core::DEFAULT_ITEM_ICON.to_string(),
            display_indicators: true,
            display_icons: true,
            display_shortcuts: true,
            display_dividers: true,
            tint_borders: true,
            tints: HashMap::new(),
            widget_clocks: std::collections::BTreeMap::new(),
            widget_plugins: std::collections::BTreeMap::new(),
            borders: ResolvedWindowBorders::default(),
            toast_style: bashmenu_core::ToastStyle::default(),
            toast_bar_char: "▌".to_string(),
            toast_timeout: 2.0,
            toast_info: Color::Rgb(78, 191, 113),
            toast_warning: Color::Rgb(255, 184, 108),
            toast_error: Color::Rgb(255, 85, 85),
            scrollbar: Style::default().fg(Color::Cyan),
            shadow: Style::default().fg(Color::DarkGray).bg(Color::Black),
            modal_yes_button: Style::default()
                .fg(Color::LightCyan)
                .add_modifier(Modifier::BOLD),
            modal_no_button: Style::default().fg(Color::LightRed),
            modal_cancel_button: Style::default().fg(Color::DarkGray),
            input_box: Style::default()
                .fg(Color::Indexed(254))
                .bg(Color::Indexed(236)),
            input_box_unfocused: Style::default()
                .fg(Color::Indexed(244))
                .bg(Color::Indexed(234)),
            selected_tab: Style::default()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
            unselected_tab: Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::DIM),
            line_numbers: Style::default().fg(Color::DarkGray),
            whitespace: Style::default().fg(Color::DarkGray),
            column_ruler: Style::default().fg(Color::DarkGray),
            syntax: ResolvedSyntaxPalette::default(),
            tier: ColorTier::TrueColor,
            use_unfocused_input_brackets: false,
        }
    }
}

impl ResolvedThemeStyles {
    /// Returns the hardcoded built-in `[ default ]` theme styles with zero
    /// ANSI color codes, inheriting the terminal's native foreground and
    /// background colors and using reverse video for selection/focus.
    pub fn builtin_default() -> Self {
        Self {
            background: Color::Reset,
            border: Color::Reset,
            inner_border: Color::Reset,
            title: Style::default().add_modifier(Modifier::BOLD),
            text: Style::default(),
            highlight: Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD),
            accent: Style::default(),
            footer: Style::default().add_modifier(Modifier::DIM),
            gutter: Style::default().add_modifier(Modifier::DIM),
            help_text: Style::default(),
            plugin: Style::default(),
            selection: Style::default().add_modifier(Modifier::REVERSED),
            shortcut_key: Style::default().add_modifier(Modifier::BOLD),
            key_color: Style::default().add_modifier(Modifier::BOLD),
            divider: Style::default().add_modifier(Modifier::DIM),
            divider_char: "─".to_string(),
            divider_is_screen_width: false,
            marquee_char: "•".to_string(),
            marquee_gap: 4,
            window_close_button: Style::default().add_modifier(Modifier::BOLD),
            indicator_symbol: "> ".to_string(),
            default_icon: bashmenu_core::DEFAULT_ITEM_ICON.to_string(),
            display_indicators: true,
            display_icons: true,
            display_shortcuts: true,
            display_dividers: true,
            tint_borders: true,
            tints: HashMap::new(),
            widget_clocks: std::collections::BTreeMap::new(),
            widget_plugins: std::collections::BTreeMap::new(),
            borders: ResolvedWindowBorders::default(),
            toast_style: bashmenu_core::ToastStyle::default(),
            toast_bar_char: "▌".to_string(),
            toast_timeout: 2.0,
            toast_info: Color::Reset,
            toast_warning: Color::Reset,
            toast_error: Color::Reset,
            scrollbar: Style::default(),
            shadow: Style::default().add_modifier(Modifier::DIM),
            modal_yes_button: Style::default().add_modifier(Modifier::BOLD),
            modal_no_button: Style::default(),
            modal_cancel_button: Style::default().add_modifier(Modifier::DIM),
            input_box: Style::default().add_modifier(Modifier::REVERSED),
            input_box_unfocused: Style::default(),
            selected_tab: Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD),
            unselected_tab: Style::default().add_modifier(Modifier::DIM),
            line_numbers: Style::default().add_modifier(Modifier::DIM),
            whitespace: Style::default().add_modifier(Modifier::DIM),
            column_ruler: Style::default().add_modifier(Modifier::DIM),
            syntax: ResolvedSyntaxPalette::builtin_default(),
            tier: ColorTier::detect(),
            use_unfocused_input_brackets: true,
        }
    }

    /// Returns a cursor style that contrasts with `base_style` by toggling
    /// `Modifier::REVERSED` (removing it if already reversed, adding it otherwise).
    pub fn cursor_style_for(base_style: Style) -> Style {
        if base_style.add_modifier.contains(Modifier::REVERSED) {
            base_style.remove_modifier(Modifier::REVERSED)
        } else {
            base_style.add_modifier(Modifier::REVERSED)
        }
    }

    /// Resolves effective `(opacity, color, tint_borders)` for an HTML tintable
    /// `id`, letting theme overrides (`self.tints`) win over HTML attributes.
    pub fn resolve_tint_for_id(
        &self,
        tint_id: Option<&str>,
        html_opacity: Option<u8>,
        html_color: Option<&str>,
    ) -> (u8, Color, bool) {
        let ov = tint_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .and_then(|id| self.tints.get(&id.to_ascii_lowercase()));
        let opacity = ov
            .and_then(|c| c.opacity)
            .or(html_opacity)
            .unwrap_or(0)
            .min(100);
        let color_str = ov.and_then(|c| c.color.as_deref()).or(html_color);
        let color = crate::layout::resolve_tint_color(self, color_str);
        let tint_borders = ov.and_then(|c| c.tint_borders).unwrap_or(self.tint_borders);
        (opacity, color, tint_borders)
    }

    /// Looks up per-theme overrides for a clock widget (`widget-clocks.<id>`).
    pub fn widget_clock_for(
        &self,
        clock_id: Option<&str>,
    ) -> Option<&bashmenu_core::WidgetClockConfig> {
        let key = clock_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("clock")
            .to_ascii_lowercase();
        self.widget_clocks.get(&key)
    }

    /// Looks up a per-theme attribute override for a plugin widget (`widget-plugins.<id>.<attr>`).
    pub fn plugin_widget_attr(&self, plugin_id: &str, attr: &str) -> Option<&str> {
        let wp = self
            .widget_plugins
            .get(&plugin_id.trim().to_ascii_lowercase())?;
        if let Some(val) = wp.attrs.get(attr) {
            return Some(val.as_str());
        }
        wp.attrs
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(attr))
            .map(|(_, v)| v.as_str())
    }

    /// Resolves effective `(opacity, tint_color, tint_borders)` for a plugin widget section,
    /// letting `widget-plugins.<id>` overrides win over the HTML fragment `<div>` defaults.
    pub fn resolve_plugin_tint_for_id(
        &self,
        plugin_id: &str,
        html_opacity: Option<u8>,
        html_color: Option<&str>,
    ) -> (u8, Color, bool) {
        let ov_opacity = self
            .plugin_widget_attr(plugin_id, "tint")
            .or_else(|| self.plugin_widget_attr(plugin_id, "tint-opacity"))
            .and_then(|raw| {
                let s = raw.trim().strip_suffix('%').unwrap_or(raw).trim();
                s.parse::<u16>().ok().map(|v| v.min(100) as u8)
            });
        let opacity = ov_opacity.or(html_opacity).unwrap_or(0).min(100);
        let color_str = self
            .plugin_widget_attr(plugin_id, "tint-color")
            .or(html_color);
        let color = crate::layout::resolve_tint_color(self, color_str);
        let tint_borders = self
            .plugin_widget_attr(plugin_id, "tint-borders")
            .and_then(|raw| match raw.trim().to_ascii_lowercase().as_str() {
                "true" => Some(true),
                "false" => Some(false),
                _ => None,
            })
            .unwrap_or(self.tint_borders);
        (opacity, color, tint_borders)
    }

    /// Returns a crisp monochrome fallback theme (white/gray/black only) used
    /// when no theme configurations are found.
    pub fn monochrome() -> Self {
        Self {
            background: Color::Reset,
            border: Color::Gray,
            inner_border: Color::Gray,
            title: Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
            text: Style::default().fg(Color::White),
            highlight: Style::default()
                .fg(Color::Black)
                .bg(Color::White)
                .add_modifier(Modifier::BOLD),
            accent: Style::default().fg(Color::White),
            footer: Style::default().fg(Color::DarkGray),
            gutter: Style::default().fg(Color::DarkGray),
            help_text: Style::default().fg(Color::Gray),
            plugin: Style::default().fg(Color::Gray),
            selection: Style::default().fg(Color::Black).bg(Color::White),
            shortcut_key: Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
            key_color: Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
            divider: Style::default().fg(Color::DarkGray),
            window_close_button: Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
            toast_info: Color::White,
            toast_warning: Color::Gray,
            toast_error: Color::White,
            scrollbar: Style::default().fg(Color::Gray),
            shadow: Style::default().fg(Color::DarkGray).bg(Color::Black),
            modal_yes_button: Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
            modal_no_button: Style::default().fg(Color::Gray),
            modal_cancel_button: Style::default().fg(Color::DarkGray),
            input_box: Style::default().fg(Color::White).bg(Color::DarkGray),
            input_box_unfocused: Style::default().fg(Color::Gray).bg(Color::Black),
            selected_tab: Style::default()
                .fg(Color::Black)
                .bg(Color::White)
                .add_modifier(Modifier::BOLD),
            unselected_tab: Style::default().fg(Color::Gray),
            syntax: ResolvedSyntaxPalette::monochrome(),
            ..Self::default()
        }
    }
}

/// Parses a color identifier (number, hex string, or named constant) into a
/// Ratatui Color respecting the given terminal color tier.
pub fn parse_color_value_with_tier(val: &serde_json::Value, tier: ColorTier) -> Option<Color> {
    let raw_color = match val {
        serde_json::Value::Array(seq) => seq
            .first()
            .and_then(|v| parse_color_value_with_tier(v, tier)),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                if i < 0 {
                    Some(Color::Reset)
                } else if i <= 255 {
                    Some(Color::Indexed(i as u8))
                } else {
                    None
                }
            } else {
                None
            }
        }
        serde_json::Value::String(s) => {
            let s_trim = s.trim();
            if s_trim == "-1" {
                return Some(Color::Reset);
            }
            if let Ok(i) = s_trim.parse::<i64>() {
                if i < 0 {
                    return Some(Color::Reset);
                } else if i <= 255 {
                    return Some(Color::Indexed(i as u8));
                }
            }
            if let Some(hex_rgb) = s_trim
                .strip_prefix('#')
                .filter(|h| h.len() == 6)
                .and_then(|h| u32::from_str_radix(h, 16).ok())
            {
                let r = ((hex_rgb >> 16) & 0xFF) as u8;
                let g = ((hex_rgb >> 8) & 0xFF) as u8;
                let b = (hex_rgb & 0xFF) as u8;
                Some(Color::Rgb(r, g, b))
            } else {
                match s_trim.to_uppercase().as_str() {
                    "COLOR_BLACK" | "BLACK" => Some(Color::Black),
                    "COLOR_RED" | "RED" => Some(Color::Red),
                    "COLOR_GREEN" | "GREEN" => Some(Color::Green),
                    "COLOR_YELLOW" | "YELLOW" => Some(Color::Yellow),
                    "COLOR_BLUE" | "BLUE" => Some(Color::Blue),
                    "COLOR_MAGENTA" | "MAGENTA" => Some(Color::Magenta),
                    "COLOR_CYAN" | "CYAN" => Some(Color::Cyan),
                    "COLOR_WHITE" | "WHITE" => Some(Color::White),
                    "COLOR_GREY" | "COLOR_GRAY" | "GRAY" | "GREY" => Some(Color::DarkGray),
                    "COLOR_BRIGHT_BLACK" => Some(Color::DarkGray),
                    "COLOR_BRIGHT_RED" => Some(Color::LightRed),
                    "COLOR_BRIGHT_GREEN" => Some(Color::LightGreen),
                    "COLOR_BRIGHT_YELLOW" => Some(Color::LightYellow),
                    "COLOR_BRIGHT_BLUE" => Some(Color::LightBlue),
                    "COLOR_BRIGHT_MAGENTA" => Some(Color::LightMagenta),
                    "COLOR_BRIGHT_CYAN" => Some(Color::LightCyan),
                    "COLOR_BRIGHT_WHITE" => Some(Color::White),
                    _ => None,
                }
            }
        }
        _ => None,
    }?;

    Some(downsample_color_to_tier(raw_color, tier))
}

/// Parses a color identifier (number, hex string, or named constant) into a
/// Ratatui Color using the detected environment color tier.
pub fn parse_color_value(val: &serde_json::Value) -> Option<Color> {
    parse_color_value_with_tier(val, ColorTier::detect())
}

/// Resolves a pair [fg, bg] into a Ratatui Style respecting the color tier.
pub fn parse_style_pair_with_tier(
    val: Option<&serde_json::Value>,
    tier: ColorTier,
) -> Option<Style> {
    let v = val?;
    match v {
        serde_json::Value::Array(seq) => {
            let mut style = Style::default();
            if let Some(fg_val) = seq.first() {
                if let Some(fg) = parse_color_value_with_tier(fg_val, tier) {
                    if fg != Color::Reset {
                        style = style.fg(fg);
                    }
                }
            }
            if let Some(bg_val) = seq.get(1) {
                if let Some(bg) = parse_color_value_with_tier(bg_val, tier) {
                    if bg != Color::Reset {
                        style = style.bg(bg);
                    }
                }
            }
            Some(style)
        }
        other => parse_color_value_with_tier(other, tier).and_then(|c| {
            if c != Color::Reset {
                Some(Style::default().fg(c))
            } else {
                None
            }
        }),
    }
}

/// Resolves a pair [fg, bg] into a Ratatui Style using detected environment
/// color tier.
pub fn parse_style_pair(val: Option<&serde_json::Value>) -> Option<Style> {
    parse_style_pair_with_tier(val, ColorTier::detect())
}

/// Finds the override sub-map matching `activity`'s canonical key or legacy alias.
fn find_activity_map(
    p: &HashMap<String, serde_json::Value>,
    activity: ThemeActivity,
) -> Option<&serde_json::Map<String, serde_json::Value>> {
    p.get(activity.yaml_key())
        .and_then(|v| v.as_object())
        .or_else(|| {
            activity
                .legacy_yaml_keys()
                .iter()
                .find_map(|k| p.get(*k).and_then(|v| v.as_object()))
        })
}

/// Merges a resolved style pair onto `base`, keeping `base.fg` when `st.fg` is `-1`.
fn merge_style_pair(base: Style, st: Style, extra_mod: Option<Modifier>) -> Style {
    let fg = st.fg.or(base.fg);
    let bg = st.bg.or(base.bg);
    let mut out = Style::default();
    if let Some(c) = fg {
        out = out.fg(c);
    }
    if let Some(c) = bg {
        out = out.bg(c);
    }
    if let Some(m) = extra_mod {
        out = out.add_modifier(m);
    }
    out
}

impl ResolvedThemeStyles {
    /// Applies palette token entries from `p` onto `self`.
    ///
    /// When `is_override` is `true`, `-1` / `[-1, -1]` values leave the inherited base
    /// styles unchanged and automatic fallback propagation (`text` -> `plugin`,
    /// `gutter` -> `whitespace`) is skipped.
    fn apply_palette_map(
        &mut self,
        p: &HashMap<String, serde_json::Value>,
        tier: ColorTier,
        is_override: bool,
    ) {
        if let Some(bg) = p
            .get("background")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_color_value_with_tier(v, tier))
        {
            if bg != Color::Reset {
                self.background = bg;
            }
        }
        let has_concrete =
            |key: &str| -> bool { p.get(key).is_some_and(|v| !is_inherited_color_value(v)) };
        if let Some(st) = p
            .get("border")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_style_pair_with_tier(Some(v), tier))
        {
            if let Some(fg) = st.fg {
                self.border = fg;
                if !is_override && !has_concrete("inner_border") {
                    self.inner_border = fg;
                }
            }
        }
        if let Some(st) = p
            .get("inner_border")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_style_pair_with_tier(Some(v), tier))
        {
            if let Some(fg) = st.fg {
                self.inner_border = fg;
            }
        }
        if let Some(st) = p
            .get("title")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_style_pair_with_tier(Some(v), tier))
        {
            self.title = merge_style_pair(self.title, st, Some(Modifier::BOLD));
        }
        if let Some(st) = p
            .get("text")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_style_pair_with_tier(Some(v), tier))
        {
            let merged = merge_style_pair(self.text, st, None);
            self.text = merged;
            if !is_override && !has_concrete("plugin") {
                self.plugin = merged;
            }
            if !is_override && !has_concrete("unselected_tab") {
                self.unselected_tab = merged.add_modifier(Modifier::DIM);
            }
        }
        if let Some(st) = p
            .get("highlight")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_style_pair_with_tier(Some(v), tier))
        {
            self.highlight = merge_style_pair(self.highlight, st, Some(Modifier::BOLD));
        }
        if let Some(st) = p
            .get("highlight_text")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_style_pair_with_tier(Some(v), tier))
        {
            if let Some(fg) = st.fg {
                self.highlight = self.highlight.fg(fg);
            }
        }
        if let Some(st) = p
            .get("accent")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_style_pair_with_tier(Some(v), tier))
        {
            let merged = merge_style_pair(self.accent, st, None);
            self.accent = merged;
            if !is_override && !has_concrete("modal_yes_button") {
                self.modal_yes_button = merged.add_modifier(Modifier::BOLD);
            }
        }
        if let Some(st) = p
            .get("footer")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_style_pair_with_tier(Some(v), tier))
        {
            self.footer = merge_style_pair(self.footer, st, None);
        }
        if let Some(st) = p
            .get("gutter")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_style_pair_with_tier(Some(v), tier))
        {
            let merged = merge_style_pair(self.gutter, st, None);
            self.gutter = merged;
            if !is_override && !has_concrete("whitespace") {
                self.whitespace = merged;
            }
            if !is_override && !has_concrete("line_numbers") {
                self.line_numbers = merged;
            }
            if !is_override && !has_concrete("column_ruler") {
                self.column_ruler = merged;
            }
        }
        if let Some(st) = p
            .get("line_numbers")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_style_pair_with_tier(Some(v), tier))
        {
            self.line_numbers = merge_style_pair(self.line_numbers, st, None);
        }
        if let Some(st) = p
            .get("whitespace")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_style_pair_with_tier(Some(v), tier))
        {
            self.whitespace = merge_style_pair(self.whitespace, st, None);
        }
        if let Some(st) = p
            .get("column_ruler")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_style_pair_with_tier(Some(v), tier))
        {
            self.column_ruler = merge_style_pair(self.column_ruler, st, None);
        }
        if let Some(st) = p
            .get("help_text")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_style_pair_with_tier(Some(v), tier))
        {
            self.help_text = merge_style_pair(self.help_text, st, None);
        }
        if let Some(st) = p
            .get("plugin")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_style_pair_with_tier(Some(v), tier))
        {
            self.plugin = merge_style_pair(self.plugin, st, None);
        }
        if let Some(st) = p
            .get("selection")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_style_pair_with_tier(Some(v), tier))
        {
            let merged = merge_style_pair(self.selection, st, None);
            self.selection = merged;
            if !is_override && !has_concrete("selected_tab") {
                self.selected_tab = merged.add_modifier(Modifier::BOLD);
            }
        }
        if let Some(st) = p
            .get("selected_tab")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_style_pair_with_tier(Some(v), tier))
        {
            self.selected_tab = merge_style_pair(self.selected_tab, st, Some(Modifier::BOLD));
        }
        if let Some(fg) = p
            .get("selected_tab_text")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_color_value_with_tier(v, tier))
        {
            if fg != Color::Reset {
                self.selected_tab = self.selected_tab.fg(fg);
            }
        }
        if let Some(st) = p
            .get("input_box")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_style_pair_with_tier(Some(v), tier))
        {
            let merged = merge_style_pair(self.input_box, st, None);
            self.input_box = merged;
            if !is_override && !has_concrete("input_box_unfocused") {
                self.input_box_unfocused = merged.add_modifier(Modifier::DIM);
            }
        }
        if let Some(fg) = p
            .get("input_box_text")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_color_value_with_tier(v, tier))
        {
            if fg != Color::Reset {
                self.input_box = self.input_box.fg(fg);
                if !is_override && !has_concrete("input_box_unfocused_text") {
                    self.input_box_unfocused =
                        self.input_box_unfocused.fg(fg).add_modifier(Modifier::DIM);
                }
            }
        }
        if let Some(st) = p
            .get("input_box_unfocused")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_style_pair_with_tier(Some(v), tier))
        {
            self.input_box_unfocused = merge_style_pair(self.input_box_unfocused, st, None);
        }
        if let Some(fg) = p
            .get("input_box_unfocused_text")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_color_value_with_tier(v, tier))
        {
            if fg != Color::Reset {
                self.input_box_unfocused = self.input_box_unfocused.fg(fg);
            }
        }
        if let Some(st) = p
            .get("unselected_tab")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_style_pair_with_tier(Some(v), tier))
        {
            self.unselected_tab = merge_style_pair(self.unselected_tab, st, None);
        }
        if let Some(st) = p
            .get("shortcut_key")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_style_pair_with_tier(Some(v), tier))
        {
            let merged = merge_style_pair(self.shortcut_key, st, Some(Modifier::BOLD));
            self.shortcut_key = merged;
            if !is_override && !has_concrete("key_color") {
                self.key_color = merged;
            }
        }
        if let Some(st) = p
            .get("key_color")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_style_pair_with_tier(Some(v), tier))
        {
            self.key_color = merge_style_pair(self.key_color, st, Some(Modifier::BOLD));
        }
        if let Some(st) = p
            .get("divider")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_style_pair_with_tier(Some(v), tier))
        {
            self.divider = merge_style_pair(self.divider, st, None);
        }
        if let Some(st) = p
            .get("window_close_button")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_style_pair_with_tier(Some(v), tier))
        {
            self.window_close_button =
                merge_style_pair(self.window_close_button, st, Some(Modifier::BOLD));
        }
        if let Some(st) = p
            .get("scrollbar")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_style_pair_with_tier(Some(v), tier))
        {
            self.scrollbar = merge_style_pair(self.scrollbar, st, None);
        }
        if let Some(st) = p
            .get("shadow")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_style_pair_with_tier(Some(v), tier))
        {
            let fg_color = st
                .fg
                .unwrap_or_else(|| self.shadow.fg.unwrap_or(Color::DarkGray));
            let bg_color = st.bg.unwrap_or(fg_color);
            self.shadow = Style::default().fg(fg_color).bg(bg_color);
        }
        if let Some(st) = p
            .get("modal_yes_button")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_style_pair_with_tier(Some(v), tier))
        {
            self.modal_yes_button =
                merge_style_pair(self.modal_yes_button, st, Some(Modifier::BOLD));
        }
        if let Some(st) = p
            .get("modal_no_button")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_style_pair_with_tier(Some(v), tier))
        {
            self.modal_no_button = merge_style_pair(self.modal_no_button, st, None);
        }
        if let Some(st) = p
            .get("modal_cancel_button")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_style_pair_with_tier(Some(v), tier))
        {
            self.modal_cancel_button = merge_style_pair(self.modal_cancel_button, st, None);
        }
        if let Some(c) = p
            .get("toast_info")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_color_value_with_tier(v, tier))
        {
            if c != Color::Reset {
                self.toast_info = c;
            }
        }
        if let Some(c) = p
            .get("toast_warning")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_color_value_with_tier(v, tier))
        {
            if c != Color::Reset {
                self.toast_warning = c;
            }
        }
        if let Some(c) = p
            .get("toast_error")
            .filter(|v| !is_inherited_color_value(v))
            .and_then(|v| parse_color_value_with_tier(v, tier))
        {
            if c != Color::Reset {
                self.toast_error = c;
            }
        }
    }

    /// Resolves theme palette from Theme struct using a specific color tier.
    pub fn from_theme_with_tier(theme: &Theme, use_nerd_fonts: bool, tier: ColorTier) -> Self {
        let no_colors = theme.has_no_color_palettes();
        let mut resolved = if no_colors {
            let mut d = Self::builtin_default();
            d.tier = tier;
            d
        } else {
            let mut r = Self {
                tier,
                ..Default::default()
            };
            if matches!(tier, ColorTier::Color8 | ColorTier::Color16) {
                let ds = |c: Color| downsample_color_to_tier(c, tier);
                let ds_st = |s: Style| {
                    let mut out = s;
                    if let Some(fg) = out.fg {
                        out = out.fg(ds(fg));
                    }
                    if let Some(bg) = out.bg {
                        out = out.bg(ds(bg));
                    }
                    out
                };
                r.border = ds(r.border);
                r.inner_border = ds(r.inner_border);
                r.accent = ds_st(r.accent);
                r.footer = ds_st(r.footer);
                r.gutter = ds_st(r.gutter);
                r.shadow = ds_st(r.shadow);
                r.input_box = ds_st(r.input_box);
                r.input_box_unfocused = ds_st(r.input_box_unfocused);
                r.unselected_tab = ds_st(r.unselected_tab);
                r.line_numbers = ds_st(r.line_numbers);
                r.whitespace = ds_st(r.whitespace);
                r.modal_yes_button = ds_st(r.modal_yes_button);
                r.modal_no_button = ds_st(r.modal_no_button);
                r.modal_cancel_button = ds_st(r.modal_cancel_button);
                if tier == ColorTier::Color8 {
                    r.border = Color::Cyan;
                    r.inner_border = Color::Cyan;
                    r.toast_info = Color::Green;
                    r.toast_warning = Color::Yellow;
                    r.toast_error = Color::Red;
                    r.accent = Style::default().fg(Color::Cyan);
                } else {
                    r.toast_info = Color::LightGreen;
                    r.toast_warning = Color::LightYellow;
                    r.toast_error = Color::LightRed;
                }
            }
            r
        };

        // Indicator symbol
        if let Some(ind) = &theme.indicator {
            let resolved_sym = bashmenu_core::resolve_glyph(ind, use_nerd_fonts);
            if !resolved_sym.is_empty() {
                resolved.indicator_symbol = if resolved_sym.ends_with(' ') {
                    resolved_sym
                } else {
                    format!("{} ", resolved_sym)
                };
            }
        }

        resolved.default_icon = theme.resolved_default_icon().to_string();
        resolved.display_indicators = theme.display_indicators.unwrap_or(true);
        resolved.display_icons = theme.display_icons.unwrap_or(true);
        resolved.display_shortcuts = theme.display_shortcuts.unwrap_or(true);
        resolved.display_dividers = theme.display_dividers.unwrap_or(true);
        resolved.tint_borders = theme.tint_borders.unwrap_or(true);
        if let Some(tints) = &theme.tints {
            for (k, v) in tints {
                let key = k.trim().to_ascii_lowercase();
                if !key.is_empty() {
                    resolved.tints.insert(key, v.clone());
                }
            }
        }
        if let Some(wc_map) = &theme.widget_clocks {
            for (clock_id, wc) in wc_map {
                let norm = clock_id.trim().to_ascii_lowercase();
                if !norm.is_empty() && !wc.is_empty() {
                    resolved.widget_clocks.insert(norm, wc.clone());
                }
            }
        }
        if let Some(wp_map) = &theme.widget_plugins {
            for (plugin_id, wp) in wp_map {
                let norm = plugin_id.trim().to_ascii_lowercase();
                if !norm.is_empty() && !wp.is_empty() {
                    resolved.widget_plugins.insert(norm, wp.clone());
                }
            }
        }

        // Divider configuration
        if let Some(div) = &theme.divider {
            if let Some(ch) = &div.char {
                let parsed = bashmenu_core::parse_ascii_val(ch);
                if !parsed.is_empty() {
                    resolved.divider_char = parsed;
                }
            }
            if let Some(len) = &div.length {
                resolved.divider_is_screen_width = len.contains("screen_width");
            }
        }

        // Marquee configuration
        if let Some(marq) = &theme.marquee {
            let parsed = bashmenu_core::parse_ascii_val(&marq.char);
            if !parsed.is_empty() {
                resolved.marquee_char = parsed;
            }
            resolved.marquee_gap = marq.gap;
        }

        // Palette resolution respecting terminal color tier
        let palette = match tier {
            ColorTier::Color8 => theme
                .colors_8
                .as_ref()
                .or(theme.colors_16.as_ref())
                .or(theme.colors_256.as_ref()),
            ColorTier::Color16 => theme
                .colors_16
                .as_ref()
                .or(theme.colors_256.as_ref())
                .or(theme.colors_8.as_ref()),
            ColorTier::Color256 | ColorTier::TrueColor => theme
                .colors_256
                .as_ref()
                .or(theme.colors_16.as_ref())
                .or(theme.colors_8.as_ref()),
        };

        if let Some(p) = palette {
            resolved.apply_palette_map(p, tier, false);
        }

        // Toast configuration
        if let Some(t_cfg) = &theme.toast {
            if let Some(style_str) = &t_cfg.style {
                resolved.toast_style = bashmenu_core::ToastStyle::from_str_name(style_str);
            }
            if let Some(ch) = &t_cfg.char {
                let parsed = bashmenu_core::parse_ascii_val(ch);
                if !parsed.is_empty() {
                    resolved.toast_bar_char = parsed;
                }
            }
            if let Some(timeout) = t_cfg.timeout {
                if timeout > 0.0 {
                    resolved.toast_timeout = timeout;
                }
            }
        }

        resolved.borders = ResolvedWindowBorders::from_theme_borders(theme.window.as_ref());
        resolved.syntax = if no_colors {
            ResolvedSyntaxPalette::builtin_default()
        } else {
            ResolvedSyntaxPalette::from_base_and_theme(&resolved, theme, tier)
        };

        resolved
    }

    /// Resolves theme palette for a specific UI activity using a explicit color tier.
    pub fn from_theme_with_tier_for_activity(
        theme: &Theme,
        use_nerd_fonts: bool,
        tier: ColorTier,
        activity: ThemeActivity,
    ) -> Self {
        let mut resolved = Self::from_theme_with_tier(theme, use_nerd_fonts, tier);
        if activity == ThemeActivity::MainMenu {
            return resolved;
        }

        let palette_candidates: [Option<&HashMap<String, serde_json::Value>>; 3] = match tier {
            ColorTier::Color8 => [
                theme.colors_8.as_ref(),
                theme.colors_16.as_ref(),
                theme.colors_256.as_ref(),
            ],
            ColorTier::Color16 => [
                theme.colors_16.as_ref(),
                theme.colors_256.as_ref(),
                theme.colors_8.as_ref(),
            ],
            ColorTier::Color256 | ColorTier::TrueColor => [
                theme.colors_256.as_ref(),
                theme.colors_16.as_ref(),
                theme.colors_8.as_ref(),
            ],
        };

        if let Some(sub_mapping) = palette_candidates
            .into_iter()
            .flatten()
            .find_map(|p| find_activity_map(p, activity))
        {
            let mut override_map = HashMap::new();
            for (k, v) in sub_mapping {
                override_map.insert(k.clone(), v.clone());
            }
            resolved.apply_palette_map(&override_map, tier, true);
        }

        resolved
    }

    /// Resolves theme palette from Theme struct using detected environment
    /// color tier.
    pub fn from_theme(theme: &Theme, use_nerd_fonts: bool) -> Self {
        Self::from_theme_with_tier(theme, use_nerd_fonts, ColorTier::detect())
    }

    /// Resolves theme palette for a specific UI activity using the detected color tier.
    pub fn from_theme_for_activity(
        theme: &Theme,
        use_nerd_fonts: bool,
        activity: ThemeActivity,
    ) -> Self {
        Self::from_theme_with_tier_for_activity(
            theme,
            use_nerd_fonts,
            ColorTier::detect(),
            activity,
        )
    }

    /// Sets the runtime toast notification timeout (from global settings).
    pub fn with_toast_timeout(mut self, timeout: Option<f64>) -> Self {
        if let Some(t) = timeout {
            if t > 0.0 {
                self.toast_timeout = t;
            }
        }
        self
    }
}

/// Converts a Ratatui `Color` into an ANSI SGR foreground parameter string (without `\x1b[` / `m`).
pub fn color_to_ansi_fg_param(color: Color) -> Option<String> {
    match color {
        Color::Reset => None,
        Color::Black => Some("30".to_string()),
        Color::Red => Some("31".to_string()),
        Color::Green => Some("32".to_string()),
        Color::Yellow => Some("33".to_string()),
        Color::Blue => Some("34".to_string()),
        Color::Magenta => Some("35".to_string()),
        Color::Cyan => Some("36".to_string()),
        Color::Gray => Some("37".to_string()),
        Color::DarkGray => Some("90".to_string()),
        Color::LightRed => Some("91".to_string()),
        Color::LightGreen => Some("92".to_string()),
        Color::LightYellow => Some("93".to_string()),
        Color::LightBlue => Some("94".to_string()),
        Color::LightMagenta => Some("95".to_string()),
        Color::LightCyan => Some("96".to_string()),
        Color::White => Some("97".to_string()),
        Color::Indexed(idx) => Some(format!("38;5;{}", idx)),
        Color::Rgb(r, g, b) => Some(format!("38;2;{};{};{}", r, g, b)),
    }
}

/// Converts a Ratatui `Color` into an ANSI SGR background parameter string (without `\x1b[` / `m`).
pub fn color_to_ansi_bg_param(color: Color) -> Option<String> {
    match color {
        Color::Reset => None,
        Color::Black => Some("40".to_string()),
        Color::Red => Some("41".to_string()),
        Color::Green => Some("42".to_string()),
        Color::Yellow => Some("43".to_string()),
        Color::Blue => Some("44".to_string()),
        Color::Magenta => Some("45".to_string()),
        Color::Cyan => Some("46".to_string()),
        Color::Gray => Some("47".to_string()),
        Color::DarkGray => Some("100".to_string()),
        Color::LightRed => Some("101".to_string()),
        Color::LightGreen => Some("102".to_string()),
        Color::LightYellow => Some("103".to_string()),
        Color::LightBlue => Some("104".to_string()),
        Color::LightMagenta => Some("105".to_string()),
        Color::LightCyan => Some("106".to_string()),
        Color::White => Some("107".to_string()),
        Color::Indexed(idx) => Some(format!("48;5;{}", idx)),
        Color::Rgb(r, g, b) => Some(format!("48;2;{};{};{}", r, g, b)),
    }
}

/// Resolved semantic syntax-highlighting palette derived from the active `Theme`
/// and its per-theme `syntax:` overrides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedSyntaxPalette {
    pub comment: Style,
    pub keyword: Style,
    pub type_name: Style,
    pub function: Style,
    pub string: Style,
    pub number: Style,
    pub constant: Style,
    pub variable: Style,
    pub operator: Style,
    pub attribute: Style,
    pub heading: Style,
    pub heading_2: Style,
    pub heading_3: Style,
    pub emphasis: Style,
    pub code: Style,
    pub link: Style,
    pub quote: Style,
    pub punctuation: Style,
    pub plain: Style,
}

impl Default for ResolvedSyntaxPalette {
    fn default() -> Self {
        Self {
            comment: Style::default().fg(Color::DarkGray),
            keyword: Style::default().fg(Color::Magenta),
            type_name: Style::default().fg(Color::Yellow),
            function: Style::default().fg(Color::LightBlue),
            string: Style::default().fg(Color::Green),
            number: Style::default().fg(Color::LightRed),
            constant: Style::default().fg(Color::LightMagenta),
            variable: Style::default().fg(Color::White),
            operator: Style::default().fg(Color::Cyan),
            attribute: Style::default().fg(Color::LightYellow),
            heading: Style::default().fg(Color::Cyan),
            heading_2: Style::default().fg(Color::Cyan),
            heading_3: Style::default().fg(Color::LightYellow),
            emphasis: Style::default().fg(Color::LightYellow),
            code: Style::default().fg(Color::Green),
            link: Style::default().fg(Color::LightBlue),
            quote: Style::default().fg(Color::DarkGray),
            punctuation: Style::default().fg(Color::Gray),
            plain: Style::default(),
        }
    }
}

impl ResolvedSyntaxPalette {
    /// Returns a no-color syntax palette for the built-in `[ default ]` theme,
    /// using only terminal text modifiers (`BOLD`, `DIM`, `ITALIC`, `UNDERLINED`).
    pub fn builtin_default() -> Self {
        Self {
            comment: Style::default().add_modifier(Modifier::DIM),
            keyword: Style::default().add_modifier(Modifier::BOLD),
            type_name: Style::default(),
            function: Style::default(),
            string: Style::default(),
            number: Style::default(),
            constant: Style::default(),
            variable: Style::default(),
            operator: Style::default(),
            attribute: Style::default().add_modifier(Modifier::DIM),
            heading: Style::default().add_modifier(Modifier::BOLD),
            heading_2: Style::default().add_modifier(Modifier::BOLD),
            heading_3: Style::default().add_modifier(Modifier::BOLD),
            emphasis: Style::default().add_modifier(Modifier::ITALIC),
            code: Style::default(),
            link: Style::default().add_modifier(Modifier::UNDERLINED),
            quote: Style::default().add_modifier(Modifier::DIM),
            punctuation: Style::default().add_modifier(Modifier::DIM),
            plain: Style::default(),
        }
    }

    /// Returns a crisp monochrome syntax palette (white/gray/dark-gray only).
    pub fn monochrome() -> Self {
        Self {
            comment: Style::default().fg(Color::DarkGray),
            keyword: Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
            type_name: Style::default().fg(Color::White),
            function: Style::default().fg(Color::White),
            string: Style::default().fg(Color::Gray),
            number: Style::default().fg(Color::White),
            constant: Style::default().fg(Color::White),
            variable: Style::default().fg(Color::White),
            operator: Style::default().fg(Color::Gray),
            attribute: Style::default().fg(Color::Gray),
            heading: Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
            heading_2: Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
            heading_3: Style::default()
                .fg(Color::Gray)
                .add_modifier(Modifier::BOLD),
            emphasis: Style::default().fg(Color::White),
            code: Style::default().fg(Color::Gray),
            link: Style::default().fg(Color::White),
            quote: Style::default().fg(Color::DarkGray),
            punctuation: Style::default().fg(Color::DarkGray),
            plain: Style::default().fg(Color::White),
        }
    }
    /// Resolves syntax token colors from an already-resolved base style plus `theme`'s `syntax:` overrides.
    pub fn from_base_and_theme(base: &ResolvedThemeStyles, theme: &Theme, tier: ColorTier) -> Self {
        let ds = |c: Color| downsample_color_to_tier(c, tier);

        let mut pal = Self {
            comment: Style::default().fg(ds(Color::DarkGray)),
            keyword: Style::default().fg(ds(Color::Magenta)),
            type_name: Style::default().fg(ds(Color::Yellow)),
            function: Style::default().fg(ds(Color::LightBlue)),
            string: Style::default().fg(ds(Color::Green)),
            number: Style::default().fg(ds(Color::LightRed)),
            constant: Style::default().fg(ds(Color::LightMagenta)),
            variable: Style::default().fg(base.text.fg.unwrap_or_else(|| ds(Color::White))),
            operator: Style::default().fg(ds(Color::Cyan)),
            attribute: Style::default().fg(ds(Color::LightYellow)),
            heading: Style::default().fg(base
                .title
                .fg
                .or(base.accent.fg)
                .unwrap_or_else(|| ds(Color::Cyan))),
            heading_2: Style::default().fg(base
                .title
                .fg
                .or(base.accent.fg)
                .unwrap_or_else(|| ds(Color::Cyan))),
            heading_3: Style::default().fg(ds(Color::LightYellow)),
            emphasis: Style::default().fg(ds(Color::LightYellow)),
            code: Style::default().fg(ds(Color::Green)),
            link: Style::default().fg(base.shortcut_key.fg.unwrap_or_else(|| ds(Color::LightBlue))),
            quote: Style::default().fg(base.gutter.fg.unwrap_or_else(|| ds(Color::DarkGray))),
            punctuation: Style::default().fg(ds(Color::Gray)),
            plain: base.text,
        };

        let palette_candidates: [Option<&HashMap<String, serde_json::Value>>; 3] = match tier {
            ColorTier::Color8 => [
                theme.colors_8.as_ref(),
                theme.colors_16.as_ref(),
                theme.colors_256.as_ref(),
            ],
            ColorTier::Color16 => [
                theme.colors_16.as_ref(),
                theme.colors_256.as_ref(),
                theme.colors_8.as_ref(),
            ],
            ColorTier::Color256 | ColorTier::TrueColor => [
                theme.colors_256.as_ref(),
                theme.colors_16.as_ref(),
                theme.colors_8.as_ref(),
            ],
        };

        // Fallback: if a legacy top-level `heading` key exists on the tier map, honor it
        // before applying `syntax:` overrides (which take precedence).
        if let Some(legacy_heading) = palette_candidates
            .iter()
            .flatten()
            .find_map(|p| p.get("heading"))
        {
            if !is_inherited_color_value(legacy_heading) {
                if let Some(st) = parse_style_pair_with_tier(Some(legacy_heading), tier) {
                    pal.heading = merge_style_pair(pal.heading, st, None);
                    pal.heading_2 = pal.heading;
                }
            }
        }

        if let Some(sub) = palette_candidates
            .into_iter()
            .flatten()
            .find_map(|p| find_activity_map(p, ThemeActivity::Syntax))
        {
            let apply_tok = |target: &mut Style, key: &str| -> bool {
                if let Some(val) = sub.get(key) {
                    if !is_inherited_color_value(val) {
                        if let Some(st) = parse_style_pair_with_tier(Some(val), tier) {
                            *target = merge_style_pair(*target, st, None);
                            return true;
                        }
                    }
                }
                false
            };
            apply_tok(&mut pal.plain, "text");
            apply_tok(&mut pal.comment, "comment");
            apply_tok(&mut pal.keyword, "keyword");
            apply_tok(&mut pal.type_name, "type_name");
            apply_tok(&mut pal.function, "function");
            apply_tok(&mut pal.string, "string");
            apply_tok(&mut pal.number, "number");
            apply_tok(&mut pal.constant, "constant");
            apply_tok(&mut pal.variable, "variable");
            apply_tok(&mut pal.operator, "operator");
            let has_attr = apply_tok(&mut pal.attribute, "attribute");
            apply_tok(&mut pal.heading, "heading");
            if !apply_tok(&mut pal.heading_2, "heading_2") {
                pal.heading_2 = pal.heading;
            }
            if !apply_tok(&mut pal.heading_3, "heading_3") && has_attr {
                pal.heading_3 = pal.attribute;
            }
            apply_tok(&mut pal.emphasis, "emphasis");
            apply_tok(&mut pal.code, "code");
            apply_tok(&mut pal.link, "link");
            apply_tok(&mut pal.quote, "quote");
            apply_tok(&mut pal.punctuation, "punctuation");
        }

        pal
    }

    /// Resolves syntax token colors from `theme` for an explicit `ColorTier`.
    /// Any `-1` (inherited) token uses theme-derived or readable ANSI defaults.
    pub fn from_theme_with_tier(theme: &Theme, tier: ColorTier) -> Self {
        ResolvedThemeStyles::from_theme_with_tier(theme, false, tier).syntax
    }

    /// Resolves syntax token colors from `theme` using the detected terminal color tier.
    pub fn from_theme(theme: &Theme) -> Self {
        Self::from_theme_with_tier(theme, ColorTier::detect())
    }

    /// Returns the base `Style` for a `SyntaxToken`.
    pub fn style_for_token(&self, token: SyntaxToken) -> Style {
        match token {
            SyntaxToken::Plain => self.plain,
            SyntaxToken::Comment => self.comment,
            SyntaxToken::Keyword => self.keyword,
            SyntaxToken::TypeName => self.type_name,
            SyntaxToken::Function => self.function,
            SyntaxToken::String => self.string,
            SyntaxToken::Number => self.number,
            SyntaxToken::Constant => self.constant,
            SyntaxToken::Variable => self.variable,
            SyntaxToken::Operator => self.operator,
            SyntaxToken::Attribute => self.attribute,
            SyntaxToken::Heading => self.heading,
            SyntaxToken::Heading2 => self.heading_2,
            SyntaxToken::Heading3 => self.heading_3,
            SyntaxToken::Emphasis => self.emphasis,
            SyntaxToken::Code => self.code,
            SyntaxToken::Link => self.link,
            SyntaxToken::Quote => self.quote,
            SyntaxToken::Punctuation => self.punctuation,
        }
    }

    /// Returns the resolved `Style` for a `SyntaxSpan`, layering token colors and modifiers
    /// over `base_bg` when the token does not specify an explicit background.
    pub fn style_for_span(&self, span: &SyntaxSpan, base_bg: Option<Color>) -> Style {
        let mut st = self.style_for_token(span.token);
        if st.bg.is_none() {
            if let Some(bg) = base_bg {
                st = st.bg(bg);
            }
        }
        if span.bold {
            st = st.add_modifier(Modifier::BOLD);
        }
        if span.italic {
            st = st.add_modifier(Modifier::ITALIC);
        }
        if span.underline {
            st = st.add_modifier(Modifier::UNDERLINED);
        }
        if span.dim {
            st = st.add_modifier(Modifier::DIM);
        }
        st
    }

    /// Returns an ANSI SGR escape sequence (`\x1b[...m`) for a `SyntaxToken` plus optional modifiers.
    pub fn ansi_escape_for_token(
        &self,
        token: SyntaxToken,
        bold: bool,
        italic: bool,
        underline: bool,
        dim: bool,
    ) -> String {
        let st = self.style_for_token(token);
        let mut params: Vec<String> = Vec::new();
        if bold {
            params.push("1".to_string());
        }
        if dim {
            params.push("2".to_string());
        }
        if italic {
            params.push("3".to_string());
        }
        if underline {
            params.push("4".to_string());
        }
        if let Some(fg) = st.fg.and_then(color_to_ansi_fg_param) {
            params.push(fg);
        }
        if let Some(bg) = st.bg.and_then(color_to_ansi_bg_param) {
            params.push(bg);
        }
        if params.is_empty() {
            String::new()
        } else {
            format!("\x1b[{}m", params.join(";"))
        }
    }

    /// Formats a `SyntaxSpan` prefix ANSI sequence (`\x1b[...m`).
    pub fn ansi_escape_for_span(&self, span: &SyntaxSpan) -> String {
        self.ansi_escape_for_token(span.token, span.bold, span.italic, span.underline, span.dim)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_color_tier_fallback_mapping() {
        // RGB truecolor downsampled to 8-color
        let bright_red = Color::Rgb(255, 30, 30);
        let c8 = downsample_color_to_8(bright_red);
        assert_eq!(c8, Color::Red);

        // LightCyan downsampled to 8-color
        let c8_cyan = downsample_color_to_8(Color::LightCyan);
        assert_eq!(c8_cyan, Color::Cyan);

        // 16-color downsampling
        let c16 = downsample_color_to_16(Color::Rgb(255, 30, 30));
        assert_eq!(c16, Color::LightRed);

        // Reset preserved
        assert_eq!(downsample_color_to_8(Color::Reset), Color::Reset);
        assert_eq!(downsample_color_to_16(Color::Reset), Color::Reset);
    }

    #[test]
    fn test_from_theme_with_8_color_tier() {
        let mut theme = Theme::default();
        let mut c8_map = std::collections::HashMap::new();
        c8_map.insert(
            "title".to_string(),
            serde_json::Value::Array(vec![
                serde_json::Value::String("COLOR_MAGENTA".to_string()),
                serde_json::Value::Number((-1).into()),
            ]),
        );
        theme.colors_8 = Some(c8_map);

        let styles = ResolvedThemeStyles::from_theme_with_tier(&theme, false, ColorTier::Color8);
        assert_eq!(styles.title.fg, Some(Color::Magenta));
        assert_eq!(styles.border, Color::Cyan);
    }

    #[test]
    fn test_resolved_theme_styles_default_icon() {
        let styles = ResolvedThemeStyles::default();
        assert_eq!(styles.default_icon, bashmenu_core::DEFAULT_ITEM_ICON);

        let theme = Theme {
            default_icon: Some("{nf:*:#f005}".to_string()),
            ..Default::default()
        };
        let resolved = ResolvedThemeStyles::from_theme(&theme, true);
        assert_eq!(resolved.default_icon, "{nf:*:#f005}");
    }

    #[test]
    fn test_resolved_syntax_palette_per_theme_override_and_inheritance() {
        let mut theme_a = Theme::default();
        let mut c256_a = std::collections::HashMap::new();
        let mut syn_a = serde_json::Map::new();
        syn_a.insert(
            "keyword".to_string(),
            serde_json::Value::Array(vec![
                serde_json::Value::Number(196.into()),
                serde_json::Value::Number((-1).into()),
            ]),
        );
        c256_a.insert("syntax".to_string(), serde_json::Value::Object(syn_a));
        theme_a.colors_256 = Some(c256_a);

        let theme_b = Theme::default();

        let pal_a = ResolvedSyntaxPalette::from_theme_with_tier(&theme_a, ColorTier::Color256);
        let pal_b = ResolvedSyntaxPalette::from_theme_with_tier(&theme_b, ColorTier::Color256);

        assert_eq!(pal_a.keyword.fg, Some(Color::Indexed(196)));
        assert_ne!(pal_b.keyword.fg, Some(Color::Indexed(196)));
        assert_eq!(
            pal_a.ansi_escape_for_token(SyntaxToken::Keyword, true, false, false, false),
            "\x1b[1;38;5;196m"
        );
    }
}

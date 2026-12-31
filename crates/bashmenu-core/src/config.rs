//! Configuration definitions and persistence for `bashmenu.yml`.

use crate::error::{BashMenuError, Result};
use crate::theme::{Theme, WallpaperConfig, WallpaperSetting};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Canonical header comments preserved at the top of bashmenu.yml.
pub const CONFIG_HEADER: &str = r#"# ==============================================================================
# BashMenu Configuration (bashmenu.yml)
# All keys defined in this file can be referenced via placeholders using the
# '{app.<key>}' namespace (e.g. {app.theme}, {app.settings.tabstop}, {app.user.postal_code}),
# or shorthand shortcuts ({theme}, {user.<key>}, {settings.<key>}).
# ==============================================================================
"#;

/// Inactivity timeout settings
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct InactivityTimeout {
    /// Inactivity threshold in milliseconds
    #[serde(skip_serializing_if = "Option::is_none")]
    pub milliseconds: Option<u64>,
    /// Shell command to execute when idle threshold is reached
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// Execution mode (`"console"` default, or `"kitty_console"` / `"bm-kitty"`)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exec_mode: Option<String>,
    /// Forward-compatible storage for unrecognized sub-keys inside
    /// `inactivity_timeout:` so they never shadow the section as a duplicate key.
    #[serde(flatten, default, skip_serializing_if = "HashMap::is_empty")]
    pub extra: HashMap<String, serde_json::Value>,
}

/// Tri-state boolean setting in `bashmenu.yml` that can either inherit the
/// active theme's default (`"theme"`) or explicitly force `true` / `false`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeBoolSetting {
    /// Inherit the active theme's configured default (`"theme"`).
    #[default]
    Theme,
    /// Explicitly force enabled (`true`), overriding the theme.
    True,
    /// Explicitly force disabled (`false`), overriding the theme.
    False,
}

impl ThemeBoolSetting {
    /// Parses a JSON/YAML value (`true`, `false`, or `"theme"`/`"default"`/`"inherit"`).
    pub fn from_json_value(value: &serde_json::Value) -> Option<Self> {
        match value {
            serde_json::Value::Bool(true) => Some(Self::True),
            serde_json::Value::Bool(false) => Some(Self::False),
            serde_json::Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
                "true" | "1" | "yes" | "on" => Some(Self::True),
                "false" | "0" | "no" | "off" => Some(Self::False),
                "theme" | "default" | "inherit" | "" => Some(Self::Theme),
                _ => None,
            },
            _ => None,
        }
    }

    /// Resolves the effective boolean given the active theme's optional default
    /// and a built-in fallback.
    pub fn resolve(self, theme_default: Option<bool>, fallback: bool) -> bool {
        match self {
            Self::True => true,
            Self::False => false,
            Self::Theme => theme_default.unwrap_or(fallback),
        }
    }
}

impl Serialize for ThemeBoolSetting {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match self {
            Self::Theme => serializer.serialize_str("theme"),
            Self::True => serializer.serialize_bool(true),
            Self::False => serializer.serialize_bool(false),
        }
    }
}

impl<'de> Deserialize<'de> for ThemeBoolSetting {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct ThemeBoolVisitor;

        impl<'de> serde::de::Visitor<'de> for ThemeBoolVisitor {
            type Value = ThemeBoolSetting;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a boolean (true/false) or the string \"theme\"")
            }

            fn visit_bool<E>(self, v: bool) -> std::result::Result<Self::Value, E> {
                Ok(if v {
                    ThemeBoolSetting::True
                } else {
                    ThemeBoolSetting::False
                })
            }

            fn visit_str<E>(self, v: &str) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                match v.trim().to_ascii_lowercase().as_str() {
                    "true" | "1" | "yes" | "on" => Ok(ThemeBoolSetting::True),
                    "false" | "0" | "no" | "off" => Ok(ThemeBoolSetting::False),
                    "theme" | "default" | "inherit" | "" => Ok(ThemeBoolSetting::Theme),
                    other => Err(E::custom(format!(
                        "invalid display setting '{other}': expected true, false, or \"theme\""
                    ))),
                }
            }
        }

        deserializer.deserialize_any(ThemeBoolVisitor)
    }
}

/// Application settings section in bashmenu.yml
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Settings {
    /// Directory for cache files
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_dir: Option<String>,

    /// Whether to check for upstream updates on launch
    #[serde(skip_serializing_if = "Option::is_none")]
    pub check_for_updates: Option<bool>,

    /// Templates directory
    #[serde(skip_serializing_if = "Option::is_none")]
    pub templates_dir: Option<String>,

    /// Extension scripts directory
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scripts_dir: Option<String>,

    /// Target host or IP for ping checks
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ping_target: Option<String>,

    /// Default toast notification timeout in seconds
    #[serde(skip_serializing_if = "Option::is_none")]
    pub toast_timeout: Option<f64>,

    /// Delay in seconds before stationary mouse hover expands the help gutter (default: 4.0)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub help_gutter_delay: Option<f64>,

    /// Convert tabs to spaces in text editor
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tab_to_spaces: Option<bool>,

    /// Tab stop width in spaces
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tabstop: Option<usize>,

    /// Show menu selection indicator (`true`, `false`, or `"theme"` to inherit)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_indicators: Option<ThemeBoolSetting>,

    /// Show menu item icons (`true`, `false`, or `"theme"` to inherit)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_icons: Option<ThemeBoolSetting>,

    /// Show menu hotkey shortcuts (`true`, `false`, or `"theme"` to inherit)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_shortcuts: Option<ThemeBoolSetting>,

    /// Show menu dividers (`true`, `false`, or `"theme"` to inherit)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_dividers: Option<ThemeBoolSetting>,

    /// Optional HTML layout template name (e.g. `"menu"`, `"menu-rtl"`,
    /// `"menu-compact"`, `"menu-centered"`, or a custom file in `layouts/`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<String>,

    /// Optional HTML note layout template name (e.g. `"note-layout"` or a
    /// custom note layout file in `layouts/`). Overrides theme `note_layout`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note_layout: Option<String>,

    /// Optional HTML layout template name for `menuedit` (e.g. `"menuedit"` or
    /// a custom menuedit layout file in `layouts/`). Overrides theme
    /// `menuedit_layout`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub menuedit_layout: Option<String>,

    /// Optional HTML layout template name for `shortcutedit` (e.g.
    /// `"shortcutedit"` or a custom file in `layouts/`). Overrides theme
    /// `shortcutedit_layout`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shortcutedit_layout: Option<String>,

    /// Optional HTML layout template name for `bashedit` (e.g. `"bashedit"` or
    /// a custom file in `layouts/`). Overrides theme `bashedit_layout`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bashedit_layout: Option<String>,

    /// Optional HTML layout template name for `themeedit` (e.g. `"themeedit"`
    /// or a custom file in `layouts/`). Overrides theme `themeedit_layout`.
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

    /// Enable Nerd Fonts rendering
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_nerd_fonts: Option<bool>,

    /// Nerd font width calculation mode (e.g. "auto", "fixed")
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nerd_font_width: Option<String>,

    /// Template string for bottom status gutter
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_gutter: Option<String>,

    /// Screensaver / idle timeout configuration
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inactivity_timeout: Option<InactivityTimeout>,

    /// Periodic refresh rate in seconds
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_interval: Option<serde_json::Value>,

    /// Pager / editor executable (e.g. "vim", "nano")
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pager_editor: Option<String>,

    /// Plugin configuration table or mappings
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugins: Option<serde_json::Value>,

    /// Background wallpaper configuration
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<WallpaperSetting>,

    /// Menu return transition effect ("instant", "fade", "curtain", "none")
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transition: Option<String>,

    /// Animation transition speed ("fast", "normal", "slow", or milliseconds)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transition_speed: Option<String>,

    /// Modal popup animation effect ("zoom", "none")
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modal_animation: Option<String>,

    /// Modal popup animation speed ("fast", "normal", "slow", or milliseconds)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modal_animation_speed: Option<String>,

    /// Horizontal scrolling marquee speed ("fast", "normal", "slow", or milliseconds)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub marquee_speed: Option<String>,

    /// Default loading spinner style ("braille", "dots", "arc", "quarter",
    /// "bounce", "blocks", "clock", "moon", "ascii")
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spinner_style: Option<String>,

    /// Direct Linux framebuffer (/dev/fb0) rendering ("auto", "true", "false")
    #[serde(skip_serializing_if = "Option::is_none")]
    pub framebuffer: Option<String>,

    /// Optional TrueType/OpenType Nerd Font for `/dev/fb0` framebuffer mode
    /// ("auto", "none", a font filename, or an absolute `.ttf`/`.otf` path).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub framebuffer_font: Option<String>,

    /// Enable Linux virtual console (true TTY) mouse support (default: `true`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tty_mouse_enabled: Option<bool>,

    /// Enable Linux `evdev` multi-touch touchpad support (pixel-smooth pointer
    /// and 2-finger vertical scrolling) on true TTYs (default: `true`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tty_touchpad_enabled: Option<bool>,

    /// Pointer speed multiplier for Linux TTY mouse/touchpad (`0.25`..=`3.0`, default: `1.0`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tty_mouse_speed: Option<f32>,

    /// Invert 2-finger touchpad vertical scroll direction ("natural scrolling", default: `false`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tty_mouse_natural_scroll: Option<bool>,

    /// Active locale identifier (e.g. "en_US", "es_ES")
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locale: Option<String>,

    /// Maximum allowed nesting depth for linked external menus and submenus (default: 16)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_menu_depth: Option<usize>,

    /// Additional arbitrary user-defined settings preserved across saves
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

impl Settings {
    /// Returns the effective maximum menu nesting depth (default `16`, minimum `1`).
    pub fn effective_max_menu_depth(&self) -> usize {
        self.max_menu_depth.unwrap_or(16).max(1)
    }

    /// Returns the configured marquee scroll step interval duration.
    ///
    /// Presets:
    /// - `"fast"`: ~125ms (~8 steps/sec, snappy scroll)
    /// - `"normal"` (or default): ~250ms (~4 steps/sec, standard scroll)
    /// - `"slow"`: ~500ms (~2 steps/sec, relaxed scroll)
    /// - Numeric string (e.g. `"100"`): custom milliseconds clamped between 50ms and 2000ms.
    pub fn marquee_speed_duration(&self) -> std::time::Duration {
        match self
            .marquee_speed
            .as_deref()
            .map(|s| s.trim().to_ascii_lowercase())
            .as_deref()
        {
            Some("fast") => std::time::Duration::from_millis(125),
            Some("slow") => std::time::Duration::from_millis(500),
            Some("normal") | None => std::time::Duration::from_millis(250),
            Some(val) => {
                if let Ok(ms) = val.parse::<u64>() {
                    std::time::Duration::from_millis(ms.clamp(50, 2000))
                } else {
                    std::time::Duration::from_millis(250)
                }
            }
        }
    }
}

/// Root configuration structure corresponding to `bashmenu.yml`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BashMenuConfig {
    /// Schema / configuration version
    #[serde(default = "default_version")]
    pub version: String,

    /// Active theme name
    #[serde(default = "default_theme")]
    pub theme: String,

    /// User-defined custom variables accessible via `{user.<key>}`
    #[serde(default)]
    pub user: HashMap<String, serde_json::Value>,

    /// Global application settings
    #[serde(default)]
    pub settings: Settings,

    /// Additional arbitrary top-level fields preserved across saves
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// Default configuration schema version string (`"0.0.1"`).
fn default_version() -> String {
    "0.0.1".to_string()
}

/// Default active theme name (`"dracula"`).
fn default_theme() -> String {
    "dracula".to_string()
}

impl Default for BashMenuConfig {
    /// Returns default application configuration with default theme.
    fn default() -> Self {
        Self {
            version: default_version(),
            theme: default_theme(),
            user: HashMap::new(),
            settings: Settings::default(),
            extra: HashMap::new(),
        }
    }
}

impl BashMenuConfig {
    /// Returns effective wallpaper config, combining settings with theme.
    pub fn resolve_wallpaper(&self, theme: Option<&Theme>) -> Option<WallpaperConfig> {
        let user_bg = self.settings.background.as_ref().map(|s| s.to_config());
        let theme_bg = theme.and_then(|t| t.wallpaper_config());

        match (user_bg, theme_bg) {
            (Some(user), Some(theme)) => {
                if !user.enabled {
                    return None;
                }
                Some(WallpaperConfig {
                    enabled: user.enabled,
                    background_type: user.background_type.or(theme.background_type),
                    image: user.image.or(theme.image),
                    fallback_image: user.fallback_image.or(theme.fallback_image),
                    gradient: user.gradient.or(theme.gradient),
                    opacity: if (user.opacity - 0.35).abs() > f32::EPSILON {
                        user.opacity
                    } else {
                        theme.opacity
                    },
                    scaling: if user.scaling != "cover" {
                        user.scaling
                    } else {
                        theme.scaling
                    },
                    clustering: if user.clustering != 0 {
                        user.clustering
                    } else {
                        theme.clustering
                    },
                    quantization: if user.quantization != 1 {
                        user.quantization
                    } else {
                        theme.quantization
                    },
                    mode: user.mode.or(theme.mode),
                    renderer: user
                        .renderer
                        .filter(|r| !r.trim().is_empty())
                        .or(theme.renderer),
                })
            }
            (Some(user), None) => {
                if !user.enabled {
                    None
                } else {
                    Some(user)
                }
            }
            (None, Some(theme)) => {
                if !theme.enabled {
                    None
                } else {
                    Some(theme)
                }
            }
            (None, None) => None,
        }
    }

    /// Resolves the effective status gutter template.
    ///
    /// Precedence:
    /// 1. Active theme's `status_gutter` (if set, including explicit `""` to hide).
    /// 2. Legacy `settings.status_gutter` from `bashmenu.yml` (silent backwards-compat fallback).
    /// 3. Built-in [`crate::theme::DEFAULT_STATUS_GUTTER`].
    pub fn resolve_status_gutter<'a>(&'a self, theme: Option<&'a Theme>) -> Option<&'a str> {
        if let Some(t_gutter) = theme.and_then(|t| t.status_gutter.as_deref()) {
            return Some(t_gutter);
        }
        if let Some(cfg_gutter) = self.settings.status_gutter.as_deref() {
            return Some(cfg_gutter);
        }
        Some(crate::theme::DEFAULT_STATUS_GUTTER)
    }

    /// Returns the effective help gutter hover delay in seconds (defaulting to 4.0s).
    pub fn help_gutter_delay(&self) -> f64 {
        self.settings.help_gutter_delay.unwrap_or(4.0)
    }

    /// Sanitizes configuration by migrating legacy or flattened settings keys.
    pub fn sanitize(&mut self) {
        if let Some(val) = self
            .settings
            .extra
            .remove("inactivity_timeout.milliseconds")
        {
            let ms = match &val {
                serde_json::Value::Number(n) => n
                    .as_u64()
                    .or_else(|| {
                        n.as_i64()
                            .and_then(|v| if v >= 0 { Some(v as u64) } else { None })
                    })
                    .or_else(|| {
                        n.as_f64()
                            .and_then(|v| if v >= 0.0 { Some(v as u64) } else { None })
                    }),
                serde_json::Value::String(s) => s.trim().parse::<u64>().ok(),
                _ => None,
            };
            if let Some(ms_val) = ms {
                self.settings
                    .inactivity_timeout
                    .get_or_insert_with(Default::default)
                    .milliseconds = Some(ms_val);
            }
        }
        if let Some(val) = self.settings.extra.remove("inactivity_timeout.command") {
            let cmd = match &val {
                serde_json::Value::String(s) => {
                    let trimmed = s.trim();
                    if trimmed.is_empty() {
                        None
                    } else {
                        Some(trimmed.to_string())
                    }
                }
                serde_json::Value::Number(n) => Some(n.to_string()),
                _ => None,
            };
            if cmd.is_some() {
                self.settings
                    .inactivity_timeout
                    .get_or_insert_with(Default::default)
                    .command = cmd;
            }
        }
        if let Some(val) = self.settings.extra.remove("inactivity_timeout.exec_mode") {
            let mode = match &val {
                serde_json::Value::String(s) => {
                    let trimmed = s.trim();
                    if trimmed.is_empty() {
                        None
                    } else {
                        Some(trimmed.to_string())
                    }
                }
                _ => None,
            };
            if mode.is_some() {
                self.settings
                    .inactivity_timeout
                    .get_or_insert_with(Default::default)
                    .exec_mode = mode;
            }
        }
        self.extra
            .remove("settings.inactivity_timeout.milliseconds");
        self.extra.remove("settings.inactivity_timeout.command");
        self.extra.remove("settings.inactivity_timeout.exec_mode");
        self.extra.remove("inactivity_timeout.milliseconds");
        self.extra.remove("inactivity_timeout.command");
        self.extra.remove("inactivity_timeout.exec_mode");

        // Migrate any stray dotted flat keys in settings.extra into nested mappings
        let stray_settings_keys: Vec<(String, serde_json::Value)> = self
            .settings
            .extra
            .iter()
            .filter(|(k, _)| k.contains('.'))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        for (k, v) in stray_settings_keys {
            self.settings.extra.remove(&k);
            if let Some(sub) = k.strip_prefix("inactivity_timeout.") {
                let timeout = self
                    .settings
                    .inactivity_timeout
                    .get_or_insert_with(Default::default);
                insert_nested_yaml_value(&mut timeout.extra, sub, v);
            } else if !is_typed_settings_field(k.split('.').next().unwrap_or("")) {
                insert_nested_yaml_value(&mut self.settings.extra, &k, v);
            }
        }

        // Never allow settings.extra to shadow typed Settings fields (prevents duplicate YAML keys)
        self.settings
            .extra
            .retain(|k, _| !is_typed_settings_field(k));

        // Migrate any stray dotted flat keys in self.extra into nested mappings
        let stray_extra_keys: Vec<(String, serde_json::Value)> = self
            .extra
            .iter()
            .filter(|(k, _)| k.contains('.'))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        for (k, v) in stray_extra_keys {
            self.extra.remove(&k);
            if !is_typed_root_field(k.split('.').next().unwrap_or("")) {
                insert_nested_yaml_value(&mut self.extra, &k, v);
            }
        }
        self.extra.retain(|k, _| !is_typed_root_field(k));

        // Ensure user.units is always populated, inferring from system locale
        // (US/LR/MM -> imperial; everything else -> metric) when absent.
        let needs_units = match self.user.get("units") {
            None | Some(serde_json::Value::Null) => true,
            Some(serde_json::Value::String(s)) => s.trim().is_empty(),
            _ => false,
        };
        if needs_units {
            self.user.insert(
                "units".to_string(),
                serde_json::Value::String(infer_default_units().to_string()),
            );
        }
    }

    /// Retrieve value from nested configuration using dot-notation string.
    pub fn get_value(&self, key_path: &str) -> Option<String> {
        let val = serde_json::to_value(self).ok()?;
        crate::macro_engine::resolve_config_dot_path(&val, key_path)
    }

    /// Set value in configuration using dot-notation string.
    pub fn set_value(&mut self, key_path: &str, value: serde_json::Value) -> bool {
        let norm = if let Some(stripped) = key_path.strip_prefix("app.") {
            stripped
        } else if let Some(stripped) = key_path.strip_prefix("bashmenu.") {
            stripped
        } else {
            key_path
        };

        match norm {
            "settings.use_nerd_fonts" => {
                self.settings.use_nerd_fonts = match &value {
                    serde_json::Value::Bool(b) => Some(*b),
                    serde_json::Value::String(s) => Some(s.eq_ignore_ascii_case("true")),
                    _ => None,
                };
            }
            "settings.check_for_updates" => {
                self.settings.check_for_updates = match &value {
                    serde_json::Value::Bool(b) => Some(*b),
                    serde_json::Value::String(s) => Some(s.eq_ignore_ascii_case("true")),
                    _ => None,
                };
            }
            "settings.tab_to_spaces" => {
                self.settings.tab_to_spaces = match &value {
                    serde_json::Value::Bool(b) => Some(*b),
                    serde_json::Value::String(s) => Some(s.eq_ignore_ascii_case("true")),
                    _ => None,
                };
            }
            "settings.display_indicators" => {
                self.settings.display_indicators = ThemeBoolSetting::from_json_value(&value);
            }
            "settings.display_icons" => {
                self.settings.display_icons = ThemeBoolSetting::from_json_value(&value);
            }
            "settings.display_shortcuts" => {
                self.settings.display_shortcuts = ThemeBoolSetting::from_json_value(&value);
            }
            "settings.display_dividers" => {
                self.settings.display_dividers = ThemeBoolSetting::from_json_value(&value);
            }
            "settings.nerd_font_width" => {
                self.settings.nerd_font_width = match &value {
                    serde_json::Value::String(s) => Some(s.clone()),
                    serde_json::Value::Number(n) => Some(n.to_string()),
                    _ => None,
                };
            }
            "settings.tabstop" => {
                self.settings.tabstop = match &value {
                    serde_json::Value::Number(n) => n.as_u64().map(|v| v as usize),
                    serde_json::Value::String(s) => s.parse::<usize>().ok(),
                    _ => None,
                };
            }
            "settings.pager_editor" => {
                self.settings.pager_editor = match &value {
                    serde_json::Value::String(s) => Some(s.clone()),
                    _ => None,
                };
            }
            "settings.ping_target" => {
                self.settings.ping_target = match &value {
                    serde_json::Value::String(s) => Some(s.clone()),
                    _ => None,
                };
            }
            "settings.toast_timeout" | "settings.toast.timeout" => {
                self.settings.toast_timeout = match &value {
                    serde_json::Value::Number(n) => {
                        n.as_f64().or_else(|| n.as_u64().map(|v| v as f64))
                    }
                    serde_json::Value::String(s) => s.parse::<f64>().ok(),
                    _ => None,
                };
            }
            "settings.help_gutter_delay" | "settings.help_gutter_hover_delay" => {
                self.settings.help_gutter_delay = match &value {
                    serde_json::Value::Number(n) => {
                        n.as_f64().or_else(|| n.as_u64().map(|v| v as f64))
                    }
                    serde_json::Value::String(s) => s.parse::<f64>().ok(),
                    _ => None,
                };
            }
            "settings.status_gutter" => {
                self.settings.status_gutter = match &value {
                    serde_json::Value::String(s) => Some(s.clone()),
                    _ => None,
                };
            }
            "settings.inactivity_timeout.milliseconds" | "inactivity_timeout.milliseconds" => {
                let ms = match &value {
                    serde_json::Value::Number(n) => n
                        .as_u64()
                        .or_else(|| {
                            n.as_i64()
                                .and_then(|v| if v >= 0 { Some(v as u64) } else { None })
                        })
                        .or_else(|| {
                            n.as_f64()
                                .and_then(|v| if v >= 0.0 { Some(v as u64) } else { None })
                        }),
                    serde_json::Value::String(s) => s.trim().parse::<u64>().ok(),
                    _ => None,
                };
                let timeout = self
                    .settings
                    .inactivity_timeout
                    .get_or_insert_with(Default::default);
                timeout.milliseconds = ms;
                self.settings
                    .extra
                    .remove("inactivity_timeout.milliseconds");
                self.extra
                    .remove("settings.inactivity_timeout.milliseconds");
                self.extra.remove("inactivity_timeout.milliseconds");
            }
            "settings.inactivity_timeout.command" | "inactivity_timeout.command" => {
                let cmd = match &value {
                    serde_json::Value::String(s) => {
                        let trimmed = s.trim();
                        if trimmed.is_empty() {
                            None
                        } else {
                            Some(trimmed.to_string())
                        }
                    }
                    serde_json::Value::Number(n) => Some(n.to_string()),
                    _ => None,
                };
                let timeout = self
                    .settings
                    .inactivity_timeout
                    .get_or_insert_with(Default::default);
                timeout.command = cmd;
                self.settings.extra.remove("inactivity_timeout.command");
                self.extra.remove("settings.inactivity_timeout.command");
                self.extra.remove("inactivity_timeout.command");
            }
            "settings.inactivity_timeout.exec_mode" | "inactivity_timeout.exec_mode" => {
                let mode = match &value {
                    serde_json::Value::String(s) => {
                        let trimmed = s.trim();
                        if trimmed.is_empty() {
                            None
                        } else {
                            Some(trimmed.to_string())
                        }
                    }
                    _ => None,
                };
                let timeout = self
                    .settings
                    .inactivity_timeout
                    .get_or_insert_with(Default::default);
                timeout.exec_mode = mode;
                self.settings.extra.remove("inactivity_timeout.exec_mode");
                self.extra.remove("settings.inactivity_timeout.exec_mode");
                self.extra.remove("inactivity_timeout.exec_mode");
            }
            "settings.inactivity_timeout" | "inactivity_timeout" => {
                if let Ok(timeout) = serde_json::from_value::<InactivityTimeout>(value) {
                    self.settings.inactivity_timeout = Some(timeout);
                    self.settings.extra.remove("inactivity_timeout");
                    self.extra.remove("settings.inactivity_timeout");
                    self.extra.remove("inactivity_timeout");
                }
            }
            "settings.transition" => {
                self.settings.transition = match &value {
                    serde_json::Value::String(s) => Some(s.clone()),
                    _ => None,
                };
            }
            "settings.transition_speed" => {
                self.settings.transition_speed = match &value {
                    serde_json::Value::String(s) => Some(s.clone()),
                    serde_json::Value::Number(n) => Some(n.to_string()),
                    _ => None,
                };
            }
            "settings.modal_animation" => {
                self.settings.modal_animation = match &value {
                    serde_json::Value::String(s) => Some(s.clone()),
                    serde_json::Value::Bool(b) => {
                        Some(if *b { "zoom" } else { "none" }.to_string())
                    }
                    _ => None,
                };
            }
            "settings.modal_animation_speed" => {
                self.settings.modal_animation_speed = match &value {
                    serde_json::Value::String(s) => Some(s.clone()),
                    serde_json::Value::Number(n) => Some(n.to_string()),
                    _ => None,
                };
            }
            "settings.marquee_speed" => {
                self.settings.marquee_speed = match &value {
                    serde_json::Value::String(s) => Some(s.clone()),
                    serde_json::Value::Number(n) => Some(n.to_string()),
                    _ => None,
                };
            }
            "settings.spinner_style" => {
                self.settings.spinner_style = match &value {
                    serde_json::Value::String(s) => Some(s.clone()),
                    _ => None,
                };
            }
            "settings.framebuffer" => {
                self.settings.framebuffer = match &value {
                    serde_json::Value::String(s) => Some(s.clone()),
                    serde_json::Value::Bool(b) => Some(b.to_string()),
                    _ => None,
                };
            }
            "settings.framebuffer_font" => {
                self.settings.framebuffer_font = match &value {
                    serde_json::Value::String(s) => {
                        let trimmed = s.trim();
                        if trimmed.is_empty() {
                            None
                        } else {
                            Some(trimmed.to_string())
                        }
                    }
                    _ => None,
                };
            }
            "settings.locale" | "locale" => {
                self.settings.locale = match &value {
                    serde_json::Value::String(s) => {
                        let trimmed = s.trim();
                        if trimmed.is_empty() {
                            None
                        } else {
                            Some(trimmed.to_string())
                        }
                    }
                    _ => None,
                };
            }
            "settings.refresh_interval" => {
                self.settings.refresh_interval = Some(value);
            }
            "settings.cache_dir" => {
                self.settings.cache_dir = match &value {
                    serde_json::Value::String(s) => Some(s.clone()),
                    _ => None,
                };
            }
            "settings.scripts_dir" => {
                self.settings.scripts_dir = match &value {
                    serde_json::Value::String(s) => Some(s.clone()),
                    _ => None,
                };
            }
            "settings.templates_dir" => {
                self.settings.templates_dir = match &value {
                    serde_json::Value::String(s) => Some(s.clone()),
                    _ => None,
                };
            }
            "theme" => {
                if let serde_json::Value::String(s) = value {
                    self.theme = s;
                }
            }
            _ => {
                if let Some(key) = norm.strip_prefix("settings.") {
                    if let Some(sub) = key.strip_prefix("inactivity_timeout.") {
                        let timeout = self
                            .settings
                            .inactivity_timeout
                            .get_or_insert_with(Default::default);
                        insert_nested_yaml_value(&mut timeout.extra, sub, value);
                    } else if let Some(sub) = key.strip_prefix("plugins.") {
                        let root = self.settings.plugins.get_or_insert_with(|| {
                            serde_json::Value::Object(serde_json::Map::new())
                        });
                        insert_nested_json_value(root, sub, value);
                    } else if is_typed_settings_field(key.split('.').next().unwrap_or("")) {
                        return false;
                    } else {
                        insert_nested_yaml_value(&mut self.settings.extra, key, value);
                    }
                } else if let Some(key) = norm.strip_prefix("user.") {
                    insert_nested_yaml_value(&mut self.user, key, value);
                } else if is_typed_root_field(norm.split('.').next().unwrap_or("")) {
                    return false;
                } else {
                    insert_nested_yaml_value(&mut self.extra, norm, value);
                }
            }
        }
        true
    }
}

/// Returns `true` if `key` matches a typed field name on [`BashMenuConfig`]
/// that must never be shadowed in `BashMenuConfig::extra`.
fn is_typed_root_field(key: &str) -> bool {
    matches!(key, "version" | "theme" | "user" | "settings")
}

/// Returns `true` if `key` matches a typed field name on [`Settings`]
/// that must never be shadowed in `Settings::extra` (which would emit
/// duplicate YAML keys via `#[serde(flatten)]`).
fn is_typed_settings_field(key: &str) -> bool {
    matches!(
        key,
        "cache_dir"
            | "check_for_updates"
            | "templates_dir"
            | "scripts_dir"
            | "ping_target"
            | "toast_timeout"
            | "help_gutter_delay"
            | "tab_to_spaces"
            | "tabstop"
            | "display_indicators"
            | "display_icons"
            | "display_shortcuts"
            | "display_dividers"
            | "layout"
            | "note_layout"
            | "menuedit_layout"
            | "shortcutedit_layout"
            | "bashedit_layout"
            | "themeedit_layout"
            | "modal_layout"
            | "gridpicker_layout"
            | "colorpicker_layout"
            | "filepicker_layout"
            | "background_layout"
            | "spellcheck_layout"
            | "itemedit_layout"
            | "leaders_layout"
            | "shortcut_modal_layout"
            | "mouse_layout"
            | "calculator_layout"
            | "clock_layout"
            | "datepicker_layout"
            | "timepicker_layout"
            | "datetimepicker_layout"
            | "use_nerd_fonts"
            | "nerd_font_width"
            | "status_gutter"
            | "inactivity_timeout"
            | "refresh_interval"
            | "pager_editor"
            | "plugins"
            | "background"
            | "transition"
            | "transition_speed"
            | "modal_animation"
            | "modal_animation_speed"
            | "marquee_speed"
            | "spinner_style"
            | "framebuffer"
            | "framebuffer_font"
            | "tty_mouse_enabled"
            | "tty_touchpad_enabled"
            | "tty_mouse_speed"
            | "tty_mouse_natural_scroll"
            | "locale"
    )
}

/// Inserts a value into a nested [`serde_json::Value::Object`] using a
/// dot-separated path.
fn insert_nested_json_value(root: &mut serde_json::Value, path: &str, value: serde_json::Value) {
    let parts: Vec<&str> = path.split('.').filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return;
    }
    if !root.is_object() {
        *root = serde_json::Value::Object(serde_json::Map::new());
    }
    let mut curr = root;
    for &part in &parts[..parts.len() - 1] {
        if !curr.is_object() {
            *curr = serde_json::Value::Object(serde_json::Map::new());
        }
        let Some(map) = curr.as_object_mut() else {
            return;
        };
        if !map.get(part).is_some_and(|v| v.is_object()) {
            map.insert(
                part.to_string(),
                serde_json::Value::Object(serde_json::Map::new()),
            );
        }
        let Some(next) = map.get_mut(part) else {
            return;
        };
        curr = next;
    }
    if let Some(map) = curr.as_object_mut() {
        map.insert(parts[parts.len() - 1].to_string(), value);
    }
}

/// Inserts a value into a YAML map, decomposing dot-separated paths into nested mappings
/// to guarantee that dotted flat keys are never emitted in configuration YAML.
fn insert_nested_yaml_value(
    map: &mut HashMap<String, serde_json::Value>,
    path: &str,
    value: serde_json::Value,
) {
    let parts: Vec<&str> = path.split('.').collect();
    if parts.is_empty() {
        return;
    }
    if parts.len() == 1 {
        map.insert(parts[0].to_string(), value);
        return;
    }

    let top_key = parts[0].to_string();
    let entry = map
        .entry(top_key)
        .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));

    let mut curr = entry;
    for &part in &parts[1..parts.len() - 1] {
        if !curr.is_object() {
            *curr = serde_json::Value::Object(serde_json::Map::new());
        }
        let Some(mapping) = curr.as_object_mut() else {
            return;
        };
        if !mapping.contains_key(part) || !mapping.get(part).is_some_and(|v| v.is_object()) {
            mapping.insert(
                part.to_string(),
                serde_json::Value::Object(serde_json::Map::new()),
            );
        }
        let Some(next) = mapping.get_mut(part) else {
            return;
        };
        curr = next;
    }

    if !curr.is_object() {
        *curr = serde_json::Value::Object(serde_json::Map::new());
    }
    if let (Some(mapping), Some(&leaf_key)) = (curr.as_object_mut(), parts.last()) {
        mapping.insert(leaf_key.to_string(), value);
    }
}

/// Resolves a configuration/menu/theme file path, honoring `--local` mode
/// (keeping relative paths in the current working directory) when `local` is true.
pub fn resolve_path_with_local<P: AsRef<Path>>(target: P, local: bool) -> PathBuf {
    let target = target.as_ref();
    if local {
        if target.is_absolute() {
            target.to_path_buf()
        } else {
            std::env::current_dir()
                .map(|cwd| cwd.join(target))
                .unwrap_or_else(|_| target.to_path_buf())
        }
    } else {
        resolve_app_path(target)
    }
}

/// Locates a sibling companion binary (e.g. `menuedit`, `themeedit`, `bmpager`)
/// next to the current executable, in `~/.local/bin`, or falling back to `PATH`.
pub fn locate_companion_tool(name: &str) -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join(name);
            if candidate.exists() {
                return candidate;
            }
            if let Some(parent) = dir.parent() {
                let candidate2 = parent.join(name);
                if candidate2.exists() {
                    return candidate2;
                }
            }
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let local_bin = PathBuf::from(home).join(".local/bin").join(name);
        if local_bin.exists() {
            return local_bin;
        }
    }
    PathBuf::from(name)
}

/// Returns the canonical BashMenu user configuration directory:
/// `~/.config/bashmenu` (or `$XDG_CONFIG_HOME/bashmenu`).
pub fn get_user_config_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("bashmenu");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".config/bashmenu");
    }
    PathBuf::from(".config/bashmenu")
}

/// Resolves a configuration, menu, or theme file path according to the strict
/// BashMenu 4-mode isolation rules (with zero silent fallbacks):
///
/// 1. If `target` is absolute, return it directly.
/// 2. If `target` contains directory components (e.g. `./local.yml`),
///    treat it as an explicit relative path.
/// 3. `--repo` (`RuntimePathMode::Repo`):
///    Look strictly in `<dev_dir>/defaults/<target>`, `<dev_dir>/assets/<target>`,
///    or `<dev_dir>/<target>` (defaulting to `<dev_dir>/defaults/<target>`).
/// 4. `--local` (`RuntimePathMode::Local`):
///    Return `<config_dir>/<target>` strictly (no fallback to `~/.config/bashmenu`
///    or `{dev_dir}`).
/// 5. `--no-config` (`RuntimePathMode::NoConfig`):
///    Return an empty non-existent path so no disk configuration is read or written.
/// 6. Standard (`RuntimePathMode::Standard`):
///    Return `get_user_config_dir().join(target)` strictly (`~/.config/bashmenu/<target>`),
///    with zero fallback to CWD or `{dev_dir}`.
pub fn resolve_app_path<P: AsRef<Path>>(target: P) -> PathBuf {
    let target = target.as_ref();
    if target.is_absolute() {
        return target.to_path_buf();
    }
    if target.components().count() > 1 && target.exists() {
        return target.to_path_buf();
    }

    match crate::macro_engine::get_runtime_path_mode() {
        crate::macro_engine::RuntimePathMode::Repo { dev_dir } => {
            let defaults_path = dev_dir.join("defaults").join(target);
            if defaults_path.exists() {
                return defaults_path;
            }
            let assets_path = dev_dir.join("assets").join(target);
            if assets_path.exists() {
                return assets_path;
            }
            let dev_path = dev_dir.join(target);
            if dev_path.exists() {
                return dev_path;
            }
            defaults_path
        }
        crate::macro_engine::RuntimePathMode::Local { config_dir } => config_dir.join(target),
        crate::macro_engine::RuntimePathMode::NoConfig { .. } => PathBuf::new(),
        crate::macro_engine::RuntimePathMode::Standard => get_user_config_dir().join(target),
    }
}

/// Canonical configuration filenames checked for local workspace initialization.
const LOCAL_CONFIG_FILES: &[&str] = &[
    "bashmenu.yml",
    "bashmenu.mnu",
    "bashmenu.themes",
    "shortcuts.yml",
    "cheat.yml",
];

/// Returns `true` if `dir` already contains at least one BashMenu configuration file.
pub fn has_any_local_config(dir: &Path) -> bool {
    LOCAL_CONFIG_FILES
        .iter()
        .any(|name| dir.join(name).is_file())
}

/// Recursively copies files from `src` into `dst` as real directories/files
/// (never symlinks), preserving any files that already exist in `dst`.
fn copy_dir_no_clobber(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst).map_err(|e| BashMenuError::Io {
        path: dst.to_path_buf(),
        source: e,
    })?;
    let entries = fs::read_dir(src).map_err(|e| BashMenuError::Io {
        path: src.to_path_buf(),
        source: e,
    })?;
    for entry in entries {
        let entry = entry.map_err(|e| BashMenuError::Io {
            path: src.to_path_buf(),
            source: e,
        })?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if src_path.is_dir() {
            copy_dir_no_clobber(&src_path, &dst_path)?;
        } else if src_path.is_file() && !dst_path.exists() {
            fs::copy(&src_path, &dst_path).map_err(|e| BashMenuError::Io {
                path: dst_path.clone(),
                source: e,
            })?;
        }
    }
    Ok(())
}

/// Seeds a `--local` directory from `{defaults_dir}` with all default configuration
/// files and real `scripts/`, `templates/`, `layouts/`, `plugins/`, `imh/`, and
/// `notebooks/` directories (never symlinks), preserving any files that already exist
/// in `local_dir`.
pub fn seed_local_dir_from_defaults(local_dir: &Path, defaults_dir: &Path) -> Result<()> {
    fs::create_dir_all(local_dir).map_err(|e| BashMenuError::Io {
        path: local_dir.to_path_buf(),
        source: e,
    })?;

    for name in LOCAL_CONFIG_FILES {
        let src = defaults_dir.join(name);
        let dst = local_dir.join(name);
        if !dst.exists() && src.is_file() {
            fs::copy(&src, &dst).map_err(|e| BashMenuError::Io {
                path: dst.clone(),
                source: e,
            })?;
        }
    }

    let scripts_src = defaults_dir.join("scripts");
    let scripts_dst = local_dir.join("scripts");
    if scripts_src.is_dir() {
        copy_dir_no_clobber(&scripts_src, &scripts_dst)?;
    } else {
        fs::create_dir_all(&scripts_dst).map_err(|e| BashMenuError::Io {
            path: scripts_dst,
            source: e,
        })?;
    }

    let templates_src = defaults_dir.join("templates");
    let templates_dst = local_dir.join("templates");
    if templates_src.is_dir() {
        copy_dir_no_clobber(&templates_src, &templates_dst)?;
    } else {
        fs::create_dir_all(&templates_dst).map_err(|e| BashMenuError::Io {
            path: templates_dst,
            source: e,
        })?;
    }

    let plugins_src = defaults_dir.join("plugins");
    let plugins_dst = local_dir.join("plugins");
    if plugins_src.is_dir() {
        copy_dir_no_clobber(&plugins_src, &plugins_dst)?;
    } else {
        fs::create_dir_all(&plugins_dst).map_err(|e| BashMenuError::Io {
            path: plugins_dst,
            source: e,
        })?;
    }

    let layouts_src = defaults_dir.join("layouts");
    let layouts_dst = local_dir.join("layouts");
    if layouts_src.is_dir() {
        copy_dir_no_clobber(&layouts_src, &layouts_dst)?;
    } else {
        fs::create_dir_all(&layouts_dst).map_err(|e| BashMenuError::Io {
            path: layouts_dst,
            source: e,
        })?;
    }

    let imh_src = defaults_dir.join("imh");
    let imh_dst = local_dir.join("imh");
    if imh_src.is_dir() {
        copy_dir_no_clobber(&imh_src, &imh_dst)?;
    } else {
        fs::create_dir_all(&imh_dst).map_err(|e| BashMenuError::Io {
            path: imh_dst,
            source: e,
        })?;
    }

    let notebooks_src = defaults_dir.join("notebooks");
    let notebooks_dst = local_dir.join("notebooks");
    if notebooks_src.is_dir() {
        copy_dir_no_clobber(&notebooks_src, &notebooks_dst)?;
    } else {
        fs::create_dir_all(&notebooks_dst).map_err(|e| BashMenuError::Io {
            path: notebooks_dst,
            source: e,
        })?;
    }

    Ok(())
}

/// Seeds a `--local` directory with a minimalist configuration set:
/// - Minimal `bashmenu.yml` (no plugins, no status gutter, built-in `[ default ]` theme)
/// - Minimal `bashmenu.mnu` containing the complete `Options & Settings` submenu from
///   `{defaults_dir}/bashmenu.mnu`, `Help`, and `Exit Menu`
/// - Blank `shortcuts.yml`, blank `bashmenu.themes`, blank `cheat.yml`
/// - Empty real `scripts/`, `templates/`, `layouts/`, `plugins/`, `imh/`, and `notebooks/` directories
pub fn seed_local_dir_minimal(local_dir: &Path, defaults_dir: &Path) -> Result<()> {
    fs::create_dir_all(local_dir).map_err(|e| BashMenuError::Io {
        path: local_dir.to_path_buf(),
        source: e,
    })?;

    for sub in [
        "scripts",
        "templates",
        "layouts",
        "plugins",
        "imh",
        "notebooks",
    ] {
        let sub_dir = local_dir.join(sub);
        fs::create_dir_all(&sub_dir).map_err(|e| BashMenuError::Io {
            path: sub_dir,
            source: e,
        })?;
    }

    // 1. Minimalist bashmenu.yml (no plugins, no status gutter, built-in [ default ] theme)
    let cfg_dst = local_dir.join("bashmenu.yml");
    if !cfg_dst.exists() {
        let minimal_cfg = BashMenuConfig {
            version: default_version(),
            theme: crate::theme::DEFAULT_THEME_LABEL.to_string(),
            settings: Settings {
                scripts_dir: Some("{config_dir}/scripts".to_string()),
                templates_dir: Some("{config_dir}/templates".to_string()),
                cache_dir: Some("{home}/.cache/bashmenu".to_string()),
                plugins: None,
                status_gutter: None,
                ..Default::default()
            },
            ..Default::default()
        };
        save_config(&cfg_dst, &minimal_cfg)?;
    }

    // 2. Minimalist bashmenu.mnu: Options & Settings submenu (from defaults) + Help + Exit
    let menu_dst = local_dir.join("bashmenu.mnu");
    if !menu_dst.exists() {
        let defaults_menu = crate::menu::load_menu(defaults_dir.join("bashmenu.mnu")).ok();
        let mut items = Vec::new();

        if let Some(ref def_menu) = defaults_menu {
            if let Some(opts) = def_menu.items.iter().find(|i| {
                i.r#type == crate::menu::MenuItemType::Submenu
                    && i.label.contains("Options & Settings")
            }) {
                items.push(opts.clone());
            }
            if let Some(help) = def_menu.items.iter().find(|i| {
                i.r#type != crate::menu::MenuItemType::Divider
                    && i.r#type != crate::menu::MenuItemType::Submenu
                    && i.label.contains("Help")
            }) {
                items.push(help.clone());
            } else {
                items.push(crate::menu::MenuItem {
                    label: "Help".to_string(),
                    r#type: crate::menu::MenuItemType::Command,
                    action: Some("{help}".to_string()),
                    ..Default::default()
                });
            }
            if let Some(exit_item) = def_menu
                .items
                .iter()
                .find(|i| i.r#type == crate::menu::MenuItemType::Exit)
            {
                items.push(exit_item.clone());
            } else {
                items.push(crate::menu::MenuItem {
                    label: "Exit Menu".to_string(),
                    r#type: crate::menu::MenuItemType::Exit,
                    ..Default::default()
                });
            }
        } else {
            items.push(crate::menu::MenuItem {
                label: "Help".to_string(),
                r#type: crate::menu::MenuItemType::Command,
                action: Some("{help}".to_string()),
                ..Default::default()
            });
            items.push(crate::menu::MenuItem {
                label: "Exit Menu".to_string(),
                r#type: crate::menu::MenuItemType::Exit,
                ..Default::default()
            });
        }

        let minimal_menu = crate::menu::MenuSchema {
            version: default_version(),
            title: "BashMenu".to_string(),
            icon: None,
            items,
            extra: HashMap::new(),
        };
        crate::menu::save_menu(&menu_dst, &minimal_menu)?;
    }

    // 3. Blank shortcuts.yml
    let shortcuts_dst = local_dir.join("shortcuts.yml");
    if !shortcuts_dst.exists() {
        crate::shortcuts::save_shortcuts(
            &shortcuts_dst,
            &crate::shortcuts::ShortcutsConfig::default(),
        )?;
    }

    // 4. Blank bashmenu.themes (empty map; built-in [ default ] theme is always available)
    let themes_dst = local_dir.join("bashmenu.themes");
    if !themes_dst.exists() {
        fs::write(&themes_dst, "# BashMenu Themes\n{}\n").map_err(|e| BashMenuError::Io {
            path: themes_dst,
            source: e,
        })?;
    }

    // 5. Blank cheat.yml
    let cheat_dst = local_dir.join("cheat.yml");
    if !cheat_dst.exists() {
        fs::write(&cheat_dst, "# BashMenu Cheat Configuration\n").map_err(|e| {
            BashMenuError::Io {
                path: cheat_dst,
                source: e,
            }
        })?;
    }

    Ok(())
}

/// Infers the default measurement system (`"imperial"` or `"metric"`) from a
/// POSIX or BCP-47 locale identifier.
///
/// Only territories `US`, `LR`, and `MM` default to `"imperial"`; all other
/// locales (including `C`, `POSIX`, `en_GB`, `en_CA`, and empty strings)
/// default to `"metric"`.
pub fn infer_units_from_locale(locale: &str) -> &'static str {
    let base = locale
        .trim()
        .split('.')
        .next()
        .unwrap_or("")
        .split('@')
        .next()
        .unwrap_or("");
    let territory = base.split(['_', '-']).nth(1).unwrap_or("");
    if territory.eq_ignore_ascii_case("US")
        || territory.eq_ignore_ascii_case("LR")
        || territory.eq_ignore_ascii_case("MM")
    {
        "imperial"
    } else {
        "metric"
    }
}

/// Infers the default measurement system from `LC_ALL`, `LC_MEASUREMENT`, or
/// `LANG` in POSIX priority order, falling back to `"metric"`.
pub fn infer_default_units() -> &'static str {
    for var in ["LC_ALL", "LC_MEASUREMENT", "LANG"] {
        if let Ok(val) = std::env::var(var) {
            if !val.trim().is_empty() {
                return infer_units_from_locale(&val);
            }
        }
    }
    "metric"
}

/// Loads and parses `bashmenu.yml` from the specified path.
pub fn load_config<P: AsRef<Path>>(path: P) -> Result<BashMenuConfig> {
    let p = path.as_ref();
    let content = fs::read_to_string(p).map_err(|e| BashMenuError::Io {
        path: p.to_path_buf(),
        source: e,
    })?;
    let mut config: BashMenuConfig = serde_saphyr::from_str(&content)?;
    config.sanitize();
    Ok(config)
}

/// Persists configuration to `bashmenu.yml` preserving comment header.
///
/// Refuses to overwrite an existing non-empty file that fails YAML parsing,
/// writing a `.yml.bak` backup copy first so user edits are not lost.
pub fn save_config<P: AsRef<Path>>(path: P, config: &BashMenuConfig) -> Result<()> {
    if crate::is_no_save_mode() {
        return Err(BashMenuError::NoSaveMode);
    }
    let p = path.as_ref();
    if p.exists() {
        let existing = fs::read_to_string(p).map_err(|e| BashMenuError::Io {
            path: p.to_path_buf(),
            source: e,
        })?;
        if !existing.trim().is_empty() {
            if let Err(parse_err) = serde_saphyr::from_str::<BashMenuConfig>(&existing) {
                let backup_path = p.with_extension("yml.bak");
                let backup_note = match fs::write(&backup_path, &existing) {
                    Ok(()) => format!("backup saved to {}", backup_path.display()),
                    Err(backup_err) => format!(
                        "failed to write backup {}: {}",
                        backup_path.display(),
                        backup_err
                    ),
                };
                return Err(BashMenuError::Schema(format!(
                    "Refusing to overwrite unparseable {} ({}): {}",
                    p.display(),
                    backup_note,
                    parse_err
                )));
            }
        }
    }
    let yaml_body = serde_saphyr::to_string(config)?;
    let output = format!("{}\n{}", CONFIG_HEADER.trim(), yaml_body);
    fs::write(p, output).map_err(|e| BashMenuError::Io {
        path: p.to_path_buf(),
        source: e,
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_load_and_save_config_roundtrip() {
        let _guard = crate::macro_engine::RUNTIME_MODE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let fixture_path = Path::new("../../defaults/bashmenu.yml");
        if fixture_path.exists() {
            let config = load_config(fixture_path).expect("Failed to load bashmenu.yml");
            assert!(!config.version.is_empty());
            assert_eq!(config.theme, "dracula");
            assert_eq!(config.settings.tabstop, Some(4));
            assert_eq!(config.settings.use_nerd_fonts, Some(true));

            // Verify serialization retains the header
            let temp_dir = std::env::temp_dir();
            let test_out = temp_dir.join("test_save_bashmenu.yml");
            save_config(&test_out, &config).expect("Failed to save config");
            let saved_content = fs::read_to_string(&test_out).expect("Read saved");
            assert!(saved_content.starts_with("# ===================================="));
            let _ = fs::remove_file(test_out);
        }
    }

    #[test]
    fn test_help_gutter_delay_config_and_set_value() {
        let mut config = BashMenuConfig::default();
        assert_eq!(config.help_gutter_delay(), 4.0);

        // Test set_value with float number
        assert!(config.set_value(
            "settings.help_gutter_delay",
            serde_json::to_value(2.5).unwrap(),
        ));
        assert_eq!(config.settings.help_gutter_delay, Some(2.5));
        assert_eq!(config.help_gutter_delay(), 2.5);

        // Test set_value with string
        assert!(config.set_value(
            "app.settings.help_gutter_delay",
            serde_json::Value::String("0.0".to_string()),
        ));
        assert_eq!(config.settings.help_gutter_delay, Some(0.0));
        assert_eq!(config.help_gutter_delay(), 0.0);

        // Test get_value via dot-path
        let val_str = config.get_value("settings.help_gutter_delay");
        assert_eq!(val_str, Some("0.0".to_string()));
    }

    #[test]
    fn test_inactivity_timeout_set_value_and_sanitize() {
        let _guard = crate::macro_engine::RUNTIME_MODE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut config = BashMenuConfig::default();

        // Initially inactivity_timeout is None
        assert_eq!(config.settings.inactivity_timeout, None);

        // Set milliseconds via app.settings.inactivity_timeout.milliseconds
        assert!(config.set_value(
            "app.settings.inactivity_timeout.milliseconds",
            serde_json::Value::Number(serde_json::Number::from(60000)),
        ));
        assert_eq!(
            config
                .settings
                .inactivity_timeout
                .as_ref()
                .and_then(|t| t.milliseconds),
            Some(60000)
        );
        assert_eq!(
            config.get_value("app.settings.inactivity_timeout.milliseconds"),
            Some("60000".to_string())
        );

        // Set command via settings.inactivity_timeout.command
        assert!(config.set_value(
            "settings.inactivity_timeout.command",
            serde_json::Value::String("kcchase".to_string()),
        ));
        assert_eq!(
            config
                .settings
                .inactivity_timeout
                .as_ref()
                .and_then(|t| t.command.as_deref()),
            Some("kcchase")
        );
        assert_eq!(
            config.get_value("settings.inactivity_timeout.command"),
            Some("kcchase".to_string())
        );

        // Ensure extra maps are clean (no long flattened string keys)
        assert!(!config
            .settings
            .extra
            .contains_key("inactivity_timeout.milliseconds"));
        assert!(!config
            .settings
            .extra
            .contains_key("inactivity_timeout.command"));

        // Verify save_config does not output flattened extra keys
        let temp_dir = std::env::temp_dir();
        let test_out = temp_dir.join("test_save_inactivity_timeout.yml");
        save_config(&test_out, &config).expect("Save config");
        let saved_str = fs::read_to_string(&test_out).expect("Read config");
        assert!(
            saved_str.contains("milliseconds: 60000") && saved_str.contains("command: kcchase")
        );
        assert!(!saved_str.contains("inactivity_timeout.milliseconds:"));
        assert!(!saved_str.contains("inactivity_timeout.command:"));
        let _ = fs::remove_file(test_out);

        // Test sanitize migration from legacy/stray flattened keys in extra
        let mut legacy_config = BashMenuConfig::default();
        legacy_config.settings.extra.insert(
            "inactivity_timeout.milliseconds".to_string(),
            serde_json::Value::Number(serde_json::Number::from(120000)),
        );
        legacy_config.settings.extra.insert(
            "inactivity_timeout.command".to_string(),
            serde_json::Value::String("cmatrix -s".to_string()),
        );
        legacy_config.sanitize();
        assert_eq!(
            legacy_config
                .settings
                .inactivity_timeout
                .as_ref()
                .and_then(|t| t.milliseconds),
            Some(120000)
        );
        assert_eq!(
            legacy_config
                .settings
                .inactivity_timeout
                .as_ref()
                .and_then(|t| t.command.as_deref()),
            Some("cmatrix -s")
        );
        assert!(!legacy_config
            .settings
            .extra
            .contains_key("inactivity_timeout.milliseconds"));
        assert!(!legacy_config
            .settings
            .extra
            .contains_key("inactivity_timeout.command"));
    }

    #[test]
    fn test_arbitrary_nested_dot_paths_never_flatten() {
        let _guard = crate::macro_engine::RUNTIME_MODE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut config = BashMenuConfig::default();

        // Set arbitrary nested dotted path under user
        assert!(config.set_value(
            "user.profile.contact.email",
            serde_json::Value::String("user@example.com".to_string()),
        ));

        // Set arbitrary nested dotted path under settings
        assert!(config.set_value(
            "settings.custom_feature.sub_option.enabled",
            serde_json::Value::Bool(true),
        ));

        // Set arbitrary nested dotted path in extra
        assert!(config.set_value(
            "experimental.flags.speed",
            serde_json::Value::String("ludicrous".to_string()),
        ));

        // Verify none of the maps contain literal keys with dots
        assert!(!config.user.contains_key("profile.contact.email"));
        assert!(!config
            .settings
            .extra
            .contains_key("custom_feature.sub_option.enabled"));
        assert!(!config.extra.contains_key("experimental.flags.speed"));

        // Verify get_value resolves them via dot path navigation
        assert_eq!(
            config.get_value("user.profile.contact.email"),
            Some("user@example.com".to_string())
        );
        assert_eq!(
            config.get_value("settings.custom_feature.sub_option.enabled"),
            Some("true".to_string())
        );
        assert_eq!(
            config.get_value("experimental.flags.speed"),
            Some("ludicrous".to_string())
        );

        // Verify YAML output is properly structured and contains no flat dotted keys
        let temp_dir = std::env::temp_dir();
        let test_out = temp_dir.join("test_save_nested_paths.yml");
        save_config(&test_out, &config).expect("Save config");
        let saved_str = fs::read_to_string(&test_out).expect("Read config");

        assert!(!saved_str.contains("profile.contact.email:"));
        assert!(!saved_str.contains("custom_feature.sub_option.enabled:"));
        assert!(!saved_str.contains("flags.speed:"));
        assert!(saved_str.contains("email: user@example.com"));
        let _ = fs::remove_file(test_out);
    }

    #[test]
    fn test_save_config_preserves_unparseable_file_and_writes_backup() {
        let _guard = crate::macro_engine::RUNTIME_MODE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let temp_dir = std::env::temp_dir();
        let tmp = temp_dir.join("test_preserve_unparseable_bashmenu.yml");
        let bak = tmp.with_extension("yml.bak");
        let _ = fs::remove_file(&tmp);
        let _ = fs::remove_file(&bak);

        let broken_yaml = concat!(
            "theme: default\n",
            "user:\n",
            "  localip:{cmd: \"ip -4 route get 1.1.1.1 | awk '{print $7; exit}'\"}\n",
            "settings:\n",
            "  display_shortcuts: theme\n",
        );
        fs::write(&tmp, broken_yaml).expect("Write broken YAML");

        assert!(load_config(&tmp).is_err());

        let save_res = save_config(&tmp, &BashMenuConfig::default());
        assert!(save_res.is_err());

        let intact = fs::read_to_string(&tmp).expect("Read original YAML");
        assert_eq!(intact, broken_yaml);

        let backup = fs::read_to_string(&bak).expect("Read backup YAML");
        assert_eq!(backup, broken_yaml);

        let _ = fs::remove_file(&tmp);
        let _ = fs::remove_file(&bak);
    }

    #[test]
    fn test_marquee_speed_config_and_duration() {
        let mut config = BashMenuConfig::default();
        assert_eq!(
            config.settings.marquee_speed_duration(),
            std::time::Duration::from_millis(250)
        );

        config.set_value(
            "settings.marquee_speed",
            serde_json::Value::String("fast".to_string()),
        );
        assert_eq!(config.settings.marquee_speed.as_deref(), Some("fast"));
        assert_eq!(
            config.settings.marquee_speed_duration(),
            std::time::Duration::from_millis(125)
        );
        assert_eq!(
            config.get_value("settings.marquee_speed"),
            Some("fast".to_string())
        );

        config.set_value(
            "settings.marquee_speed",
            serde_json::Value::String("slow".to_string()),
        );
        assert_eq!(
            config.settings.marquee_speed_duration(),
            std::time::Duration::from_millis(500)
        );

        config.set_value(
            "settings.marquee_speed",
            serde_json::Value::String("150".to_string()),
        );
        assert_eq!(
            config.settings.marquee_speed_duration(),
            std::time::Duration::from_millis(150)
        );
    }

    #[test]
    fn test_local_seeding_from_defaults_and_minimal() {
        let _guard = crate::macro_engine::RUNTIME_MODE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let defaults_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../defaults");
        assert!(defaults_dir.is_dir());

        // 1. Full default seeding
        let full_dir = std::env::temp_dir().join(format!("bm_local_full_{}", std::process::id()));
        let _ = fs::remove_dir_all(&full_dir);
        fs::create_dir_all(&full_dir).unwrap();
        assert!(!has_any_local_config(&full_dir));

        seed_local_dir_from_defaults(&full_dir, &defaults_dir).unwrap();
        assert!(has_any_local_config(&full_dir));
        for f in LOCAL_CONFIG_FILES {
            assert!(full_dir.join(f).is_file(), "expected {f} to be seeded");
        }
        assert!(
            full_dir.join("layouts").is_dir(),
            "expected layouts dir to be seeded"
        );
        assert!(
            full_dir.join("imh").is_dir(),
            "expected imh dir to be seeded"
        );
        assert!(full_dir.join("scripts").is_dir() && !full_dir.join("scripts").is_symlink());
        assert!(full_dir.join("templates").is_dir() && !full_dir.join("templates").is_symlink());
        assert!(
            full_dir.join("notebooks/Notes/.notebook.yml").is_file()
                && !full_dir.join("notebooks").is_symlink()
        );
        let full_cfg = load_config(full_dir.join("bashmenu.yml")).unwrap();
        assert_eq!(full_cfg.theme, "dracula");
        let _ = fs::remove_dir_all(&full_dir);

        // 2. Minimal seeding (<No> choice)
        let min_dir = std::env::temp_dir().join(format!("bm_local_minimal_{}", std::process::id()));
        let _ = fs::remove_dir_all(&min_dir);
        fs::create_dir_all(&min_dir).unwrap();
        assert!(!has_any_local_config(&min_dir));

        seed_local_dir_minimal(&min_dir, &defaults_dir).unwrap();
        assert!(has_any_local_config(&min_dir));
        for sub in [
            "scripts",
            "templates",
            "layouts",
            "plugins",
            "imh",
            "notebooks",
        ] {
            assert!(min_dir.join(sub).is_dir() && !min_dir.join(sub).is_symlink());
        }

        let cfg = load_config(min_dir.join("bashmenu.yml")).unwrap();
        assert_eq!(cfg.theme, crate::theme::DEFAULT_THEME_LABEL);
        assert!(cfg.settings.plugins.is_none());
        assert!(cfg.settings.status_gutter.is_none());
        assert_eq!(
            cfg.settings.scripts_dir.as_deref(),
            Some("{config_dir}/scripts")
        );

        let mnu = crate::menu::load_menu(min_dir.join("bashmenu.mnu")).unwrap();
        assert_eq!(mnu.items.len(), 3);
        assert!(mnu.items[0].label.contains("Options & Settings"));
        assert_eq!(mnu.items[0].r#type, crate::menu::MenuItemType::Submenu);
        assert!(mnu.items[0]
            .submenu
            .as_ref()
            .is_some_and(|s| !s.items.is_empty()));
        assert!(mnu.items[1].label.contains("Help"));
        assert_eq!(mnu.items[2].r#type, crate::menu::MenuItemType::Exit);

        let sc = crate::shortcuts::load_shortcuts(min_dir.join("shortcuts.yml")).unwrap();
        assert!(sc.shortcuts.is_empty());
        let themes = crate::theme::load_themes(min_dir.join("bashmenu.themes")).unwrap();
        assert!(themes.is_empty());
        assert!(min_dir.join("cheat.yml").is_file());

        let _ = fs::remove_dir_all(&min_dir);
    }

    #[test]
    fn test_theme_bool_setting_serde_and_resolution() {
        let yaml = r#"
theme: dracula
settings:
  display_indicators: theme
  display_icons: false
  display_shortcuts: true
"#;
        let cfg: BashMenuConfig = serde_saphyr::from_str(yaml).unwrap();
        assert_eq!(
            cfg.settings.display_indicators,
            Some(ThemeBoolSetting::Theme)
        );
        assert_eq!(cfg.settings.display_icons, Some(ThemeBoolSetting::False));
        assert_eq!(cfg.settings.display_shortcuts, Some(ThemeBoolSetting::True));

        // Theme inherits when set to Theme, overrides when True/False
        assert!(!ThemeBoolSetting::Theme.resolve(Some(false), true));
        assert!(ThemeBoolSetting::Theme.resolve(Some(true), false));
        assert!(ThemeBoolSetting::Theme.resolve(None, true));
        assert!(ThemeBoolSetting::True.resolve(Some(false), false));
        assert!(!ThemeBoolSetting::False.resolve(Some(true), true));

        // Round-trip serialization preserves `theme`, `false`, `true`
        let serialized = serde_saphyr::to_string(&cfg).unwrap();
        assert!(serialized.contains("display_indicators: theme"));
        assert!(serialized.contains("display_icons: false"));
        assert!(serialized.contains("display_shortcuts: true"));

        // Dynamic set_value handles both booleans and "theme"
        let mut cfg2 = cfg;
        cfg2.set_value("settings.display_indicators", serde_json::json!(false));
        cfg2.set_value("settings.display_icons", serde_json::json!("theme"));
        assert_eq!(
            cfg2.settings.display_indicators,
            Some(ThemeBoolSetting::False)
        );
        assert_eq!(cfg2.settings.display_icons, Some(ThemeBoolSetting::Theme));
    }

    #[test]
    fn test_no_save_mode_blocks_all_core_saves() {
        let _guard = crate::macro_engine::RUNTIME_MODE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = std::env::temp_dir().join(format!("bm_no_save_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&tmp);
        let cfg_p = tmp.join("bashmenu.yml");
        let thm_p = tmp.join("bashmenu.themes");
        let mnu_p = tmp.join("bashmenu.mnu");
        let sc_p = tmp.join("shortcuts.yml");
        let nb_p = tmp.join("Notes");

        struct NoSaveGuard;
        impl Drop for NoSaveGuard {
            fn drop(&mut self) {
                crate::set_no_save_mode(false);
            }
        }
        crate::set_no_save_mode(true);
        let _no_save_guard = NoSaveGuard;
        assert!(crate::is_no_save_mode());

        assert!(matches!(
            save_config(&cfg_p, &BashMenuConfig::default()),
            Err(BashMenuError::NoSaveMode)
        ));
        assert!(matches!(
            crate::save_themes(&thm_p, &crate::ThemeCollection::new()),
            Err(BashMenuError::NoSaveMode)
        ));
        assert!(matches!(
            crate::save_menu(&mnu_p, &crate::MenuSchema::default()),
            Err(BashMenuError::NoSaveMode)
        ));
        assert!(matches!(
            crate::save_shortcuts(&sc_p, &crate::ShortcutsConfig::default()),
            Err(BashMenuError::NoSaveMode)
        ));
        assert!(matches!(
            crate::save_notebook(&nb_p, &crate::Notebook::new("Test")),
            Err(BashMenuError::NoSaveMode)
        ));

        assert!(!cfg_p.exists());
        assert!(!thm_p.exists());
        assert!(!mnu_p.exists());
        assert!(!sc_p.exists());
        assert!(!nb_p.exists());

        crate::set_no_save_mode(false);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_set_value_never_emits_duplicate_yaml_keys() {
        let _guard = crate::macro_engine::RUNTIME_MODE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut cfg = BashMenuConfig::default();
        assert!(cfg.set_value(
            "settings.inactivity_timeout.milliseconds",
            serde_json::json!(300000)
        ));
        assert!(cfg.set_value(
            "settings.inactivity_timeout.command",
            serde_json::json!("kcchase --keyboard")
        ));
        assert!(cfg.set_value(
            "settings.inactivity_timeout.exec_mode",
            serde_json::json!("bm-kitty")
        ));
        // Forward-compatible unknown sub-key under inactivity_timeout goes inside
        // inactivity_timeout.extra, NOT settings.extra (no duplicate block).
        assert!(cfg.set_value(
            "settings.inactivity_timeout.future_opt",
            serde_json::json!("enabled")
        ));
        // Sub-key under plugins goes inside settings.plugins, NOT settings.extra.
        assert!(cfg.set_value("settings.plugins.width", serde_json::json!(90)));
        // Attempting to shadow another typed field with an unknown sub-key is rejected.
        assert!(!cfg.set_value("settings.background.unknown_key", serde_json::json!("x")));
        assert!(!cfg.set_value("version.sub", serde_json::json!("1.0")));

        let tmp =
            std::env::temp_dir().join(format!("bashmenu_no_dup_keys_{}.yml", std::process::id()));
        let _ = fs::remove_file(&tmp);
        save_config(&tmp, &cfg).expect("save_config must succeed");

        let saved = fs::read_to_string(&tmp).expect("read saved config");
        assert_eq!(
            saved.matches("inactivity_timeout:").count(),
            1,
            "inactivity_timeout must appear exactly once in bashmenu.yml:\n{saved}"
        );
        assert_eq!(
            saved.matches("plugins:").count(),
            1,
            "plugins must appear exactly once in bashmenu.yml:\n{saved}"
        );

        let reloaded = load_config(&tmp).expect("reloaded config must parse cleanly");
        assert_eq!(
            reloaded
                .get_value("settings.inactivity_timeout.exec_mode")
                .as_deref(),
            Some("bm-kitty")
        );
        assert_eq!(
            reloaded
                .get_value("settings.inactivity_timeout.future_opt")
                .as_deref(),
            Some("enabled")
        );
        assert_eq!(
            reloaded.get_value("settings.plugins.width").as_deref(),
            Some("90")
        );

        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn test_infer_units_from_locale() {
        assert_eq!(infer_units_from_locale("en_US.UTF-8"), "imperial");
        assert_eq!(infer_units_from_locale("en-US"), "imperial");
        assert_eq!(infer_units_from_locale("en_US@euro"), "imperial");
        assert_eq!(infer_units_from_locale("en_LR.UTF-8"), "imperial");
        assert_eq!(infer_units_from_locale("my_MM.UTF-8"), "imperial");
        assert_eq!(infer_units_from_locale("en_GB.UTF-8"), "metric");
        assert_eq!(infer_units_from_locale("en_CA.UTF-8"), "metric");
        assert_eq!(infer_units_from_locale("es_ES.UTF-8"), "metric");
        assert_eq!(infer_units_from_locale("ar_SA.UTF-8"), "metric");
        assert_eq!(infer_units_from_locale("C"), "metric");
        assert_eq!(infer_units_from_locale("POSIX"), "metric");
        assert_eq!(infer_units_from_locale(""), "metric");
    }

    #[test]
    fn test_sanitize_populates_missing_user_units_and_preserves_explicit() {
        let mut cfg = BashMenuConfig::default();
        assert!(!cfg.user.contains_key("units"));
        cfg.sanitize();
        let inferred = cfg.get_value("user.units").expect("user.units populated");
        assert!(
            inferred == "metric" || inferred == "imperial",
            "Expected metric or imperial, got {inferred}"
        );

        let mut explicit = BashMenuConfig::default();
        explicit.user.insert(
            "units".to_string(),
            serde_json::Value::String("metric".to_string()),
        );
        explicit.sanitize();
        assert_eq!(explicit.get_value("user.units").as_deref(), Some("metric"));
    }

    #[test]
    fn test_resolve_status_gutter_precedence() {
        let mut cfg = BashMenuConfig::default();
        assert_eq!(
            cfg.resolve_status_gutter(None),
            Some(crate::theme::DEFAULT_STATUS_GUTTER)
        );

        // Legacy bashmenu.yml fallback when theme has no status_gutter
        cfg.settings.status_gutter = Some("legacy gutter".to_string());
        let mut theme = Theme::default();
        assert_eq!(
            cfg.resolve_status_gutter(Some(&theme)),
            Some("legacy gutter")
        );

        // Theme status_gutter overrides legacy config
        theme.status_gutter = Some("theme gutter".to_string());
        assert_eq!(
            cfg.resolve_status_gutter(Some(&theme)),
            Some("theme gutter")
        );

        // Explicit empty theme status_gutter intentionally hides the gutter
        theme.status_gutter = Some(String::new());
        assert_eq!(cfg.resolve_status_gutter(Some(&theme)), Some(""));
    }
}

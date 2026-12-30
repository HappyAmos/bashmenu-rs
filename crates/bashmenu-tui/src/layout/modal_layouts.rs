//! Declarative W3C `<object>`-driven HTML layout support for all 25 Ratatui
//! modal dialogs across the `bashmenu-rs` workspace.
//!
//! Provides a unified [`ModalLayoutKind`] registry covering the universal
//! `modal.html` shell (Tiers 1–4) plus the 8 specialized Tier 5 templates
//! (`modal-gridpicker.html`, `modal-colorpicker.html`, `modal-filepicker.html`,
//! `modal-background.html`, `modal-spellcheck.html`, `modal-itemedit.html`,
//! `modal-leaders.html`, `modal-shortcutedit.html`), along with mutually
//! disjoint validators, named file loaders, picker builders, and the recursive
//! [`solve_modal_layout_slots`] geometry solver.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use ratatui::layout::Rect;

use super::ast::{BorderSpec, LayoutTemplate, SectionDef, SectionKind};
use super::parser::parse_layout_template;
use super::solver::{
    solve_inner_rect, solve_section_tree, solve_window_rect, SectionEval, SolvedTreeNode,
};
use super::ExtraLayoutItem;

/// Compiled-in default universal modal layout (`defaults/layouts/modal.html`).
pub const BUILTIN_DEFAULT_MODAL_LAYOUT: &str =
    include_str!("../../../../defaults/layouts/modal.html");
/// Compiled-in default 16x16 grid picker modal layout (`defaults/layouts/modal-gridpicker.html`).
pub const BUILTIN_DEFAULT_MODAL_GRIDPICKER_LAYOUT: &str =
    include_str!("../../../../defaults/layouts/modal-gridpicker.html");
/// Compiled-in default color picker modal layout (`defaults/layouts/modal-colorpicker.html`).
pub const BUILTIN_DEFAULT_MODAL_COLORPICKER_LAYOUT: &str =
    include_str!("../../../../defaults/layouts/modal-colorpicker.html");
/// Compiled-in default file picker modal layout (`defaults/layouts/modal-filepicker.html`).
pub const BUILTIN_DEFAULT_MODAL_FILEPICKER_LAYOUT: &str =
    include_str!("../../../../defaults/layouts/modal-filepicker.html");
/// Compiled-in default wallpaper config modal layout (`defaults/layouts/modal-background.html`).
pub const BUILTIN_DEFAULT_MODAL_BACKGROUND_LAYOUT: &str =
    include_str!("../../../../defaults/layouts/modal-background.html");
/// Compiled-in default spellcheck modal layout (`defaults/layouts/modal-spellcheck.html`).
pub const BUILTIN_DEFAULT_MODAL_SPELLCHECK_LAYOUT: &str =
    include_str!("../../../../defaults/layouts/modal-spellcheck.html");
/// Compiled-in default menu item edit modal layout (`defaults/layouts/modal-itemedit.html`).
pub const BUILTIN_DEFAULT_MODAL_ITEMEDIT_LAYOUT: &str =
    include_str!("../../../../defaults/layouts/modal-itemedit.html");
/// Compiled-in default leader settings modal layout (`defaults/layouts/modal-leaders.html`).
pub const BUILTIN_DEFAULT_MODAL_LEADERS_LAYOUT: &str =
    include_str!("../../../../defaults/layouts/modal-leaders.html");
/// Compiled-in default shortcut edit modal layout (`defaults/layouts/modal-shortcutedit.html`).
pub const BUILTIN_DEFAULT_MODAL_SHORTCUTEDIT_LAYOUT: &str =
    include_str!("../../../../defaults/layouts/modal-shortcutedit.html");
/// Compiled-in default Linux TTY mouse settings modal layout (`defaults/layouts/modal-mouse.html`).
pub const BUILTIN_DEFAULT_MODAL_MOUSE_LAYOUT: &str =
    include_str!("../../../../defaults/layouts/modal-mouse.html");
/// Compiled-in default built-in calculator modal layout (`defaults/layouts/modal-calculator.html`).
pub const BUILTIN_DEFAULT_MODAL_CALCULATOR_LAYOUT: &str =
    include_str!("../../../../defaults/layouts/modal-calculator.html");

/// Compiled-in default built-in clock/stopwatch/timer modal layout (`defaults/layouts/modal-clock.html`).
pub const BUILTIN_DEFAULT_MODAL_CLOCK_LAYOUT: &str =
    include_str!("../../../../defaults/layouts/modal-clock.html");
/// Compiled-in default Date Picker modal layout (`defaults/layouts/modal-datepicker.html`).
pub const BUILTIN_DEFAULT_MODAL_DATEPICKER_LAYOUT: &str =
    include_str!("../../../../defaults/layouts/modal-datepicker.html");
/// Compiled-in default Time Picker modal layout (`defaults/layouts/modal-timepicker.html`).
pub const BUILTIN_DEFAULT_MODAL_TIMEPICKER_LAYOUT: &str =
    include_str!("../../../../defaults/layouts/modal-timepicker.html");
/// Compiled-in default Date & Time Picker modal layout (`defaults/layouts/modal-datetimepicker.html`).
pub const BUILTIN_DEFAULT_MODAL_DATETIMEPICKER_LAYOUT: &str =
    include_str!("../../../../defaults/layouts/modal-datetimepicker.html");

/// Discriminator for every declarative HTML modal layout family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModalLayoutKind {
    /// Universal modal shell (`modal.html`, Tiers 1–4).
    Universal,
    /// 16x16 grid pickers (`modal-gridpicker.html`: `ColorGridModal`, `AsciiGridModal`).
    GridPicker,
    /// 4-tab color picker (`modal-colorpicker.html`: `ColorPickerModal`).
    ColorPicker,
    /// File / directory browser & Save-As dialog (`modal-filepicker.html`: `FilePickerModal`).
    FilePicker,
    /// Wallpaper background config modal (`modal-background.html`: `BackgroundConfigModal`).
    Background,
    /// Spellcheck dialog (`modal-spellcheck.html`: `SpellCheckModal`).
    SpellCheck,
    /// Menu item editor dialog (`modal-itemedit.html`: `ItemEditModal`).
    ItemEdit,
    /// Leader key settings dialog (`modal-leaders.html`: `LeaderSettingsModal`).
    Leaders,
    /// Shortcut edit dialog (`modal-shortcutedit.html`: `ShortcutEditModal`).
    ShortcutEdit,
    /// Linux TTY mouse & touchpad settings dialog (`modal-mouse.html`: `MouseConfigModal`).
    Mouse,
    /// Built-in Standard & Programmer calculator dialog (`modal-calculator.html`: `CalculatorModal`).
    Calculator,
    /// Built-in Clock, Stopwatch & Countdown Timer dialog (`modal-clock.html`: `ClockModal`).
    Clock,
    /// Modular Date Picker dialog (`modal-datepicker.html`: `DatePickerModal`).
    DatePicker,
    /// Modular Time Picker dialog (`modal-timepicker.html`: `TimePickerModal`).
    TimePicker,
    /// Modular Date & Time Picker dialog (`modal-datetimepicker.html`: `DateTimePickerModal`).
    DateTimePicker,
}

impl ModalLayoutKind {
    /// All 15 modal layout families in canonical order.
    pub const ALL: [Self; 15] = [
        Self::Universal,
        Self::GridPicker,
        Self::ColorPicker,
        Self::FilePicker,
        Self::Background,
        Self::SpellCheck,
        Self::ItemEdit,
        Self::Leaders,
        Self::ShortcutEdit,
        Self::Mouse,
        Self::Calculator,
        Self::Clock,
        Self::DatePicker,
        Self::TimePicker,
        Self::DateTimePicker,
    ];

    /// Default template stem name (without `.html`).
    pub const fn default_name(self) -> &'static str {
        match self {
            Self::Universal => "modal",
            Self::GridPicker => "modal-gridpicker",
            Self::ColorPicker => "modal-colorpicker",
            Self::FilePicker => "modal-filepicker",
            Self::Background => "modal-background",
            Self::SpellCheck => "modal-spellcheck",
            Self::ItemEdit => "modal-itemedit",
            Self::Leaders => "modal-leaders",
            Self::ShortcutEdit => "modal-shortcutedit",
            Self::Mouse => "modal-mouse",
            Self::Calculator => "modal-calculator",
            Self::Clock => "modal-clock",
            Self::DatePicker => "modal-datepicker",
            Self::TimePicker => "modal-timepicker",
            Self::DateTimePicker => "modal-datetimepicker",
        }
    }

    /// Human-readable display label for `ymlcheck` and picker dialogs.
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Universal => "Modal",
            Self::GridPicker => "Grid Picker Modal",
            Self::ColorPicker => "Color Picker Modal",
            Self::FilePicker => "File Picker Modal",
            Self::Background => "Wallpaper Config Modal",
            Self::SpellCheck => "SpellCheck Modal",
            Self::ItemEdit => "Item Edit Modal",
            Self::Leaders => "Leader Settings Modal",
            Self::ShortcutEdit => "Shortcut Edit Modal",
            Self::Mouse => "Mouse Settings Modal",
            Self::Calculator => "Calculator Modal",
            Self::Clock => "Clock Modal",
            Self::DatePicker => "Date Picker Modal",
            Self::TimePicker => "Time Picker Modal",
            Self::DateTimePicker => "Date & Time Picker Modal",
        }
    }

    /// Compiled-in default HTML source for this modal layout family.
    pub const fn builtin_html(self) -> &'static str {
        match self {
            Self::Universal => BUILTIN_DEFAULT_MODAL_LAYOUT,
            Self::GridPicker => BUILTIN_DEFAULT_MODAL_GRIDPICKER_LAYOUT,
            Self::ColorPicker => BUILTIN_DEFAULT_MODAL_COLORPICKER_LAYOUT,
            Self::FilePicker => BUILTIN_DEFAULT_MODAL_FILEPICKER_LAYOUT,
            Self::Background => BUILTIN_DEFAULT_MODAL_BACKGROUND_LAYOUT,
            Self::SpellCheck => BUILTIN_DEFAULT_MODAL_SPELLCHECK_LAYOUT,
            Self::ItemEdit => BUILTIN_DEFAULT_MODAL_ITEMEDIT_LAYOUT,
            Self::Leaders => BUILTIN_DEFAULT_MODAL_LEADERS_LAYOUT,
            Self::ShortcutEdit => BUILTIN_DEFAULT_MODAL_SHORTCUTEDIT_LAYOUT,
            Self::Mouse => BUILTIN_DEFAULT_MODAL_MOUSE_LAYOUT,
            Self::Calculator => BUILTIN_DEFAULT_MODAL_CALCULATOR_LAYOUT,
            Self::Clock => BUILTIN_DEFAULT_MODAL_CLOCK_LAYOUT,
            Self::DatePicker => BUILTIN_DEFAULT_MODAL_DATEPICKER_LAYOUT,
            Self::TimePicker => BUILTIN_DEFAULT_MODAL_TIMEPICKER_LAYOUT,
            Self::DateTimePicker => BUILTIN_DEFAULT_MODAL_DATETIMEPICKER_LAYOUT,
        }
    }

    /// Required `<object type="..." />` (or `data-slot="..."`) slots for this modal kind.
    pub const fn required_slots(self) -> &'static [&'static str] {
        match self {
            Self::Universal => &["modal-body"],
            Self::GridPicker => &["grid-surface", "grid-status"],
            Self::ColorPicker => &[
                "color-tabs",
                "color-surface",
                "color-swatch",
                "color-footer",
            ],
            Self::FilePicker => &["file-path", "file-list"],
            Self::Background => &[
                "bg-image",
                "bg-opacity",
                "bg-scaling",
                "bg-mode",
                "bg-clustering",
                "bg-quantization",
            ],
            Self::SpellCheck => &["spell-word", "spell-context", "spell-suggestions"],
            Self::ItemEdit => &["item-type-bar", "item-form"],
            Self::Leaders => &["leader-key", "leader-timeout", "leader-popup-toggle"],
            Self::ShortcutEdit => &[
                "sc-desc",
                "sc-key",
                "sc-type",
                "sc-target",
                "sc-mode",
                "sc-flags",
            ],
            Self::Mouse => &[
                "mouse-enabled",
                "mouse-touchpad",
                "mouse-speed",
                "mouse-natural-scroll",
                "mouse-status",
            ],
            Self::Calculator => &["calc-mode", "calc-tape", "calc-display", "calc-keypad"],
            Self::Clock => &[
                "clock-mode",
                "clock-display",
                "clock-controls",
                "clock-list",
            ],
            Self::DatePicker => &["datepicker-preview", "datepicker-calendar"],
            Self::TimePicker => &["timepicker-preview", "timepicker-spinner"],
            Self::DateTimePicker => &[
                "datetimepicker-preview",
                "datetimepicker-calendar",
                "datetimepicker-time",
            ],
        }
    }

    /// Unique primary signature slot that identifies this modal kind and is
    /// rejected by every other modal kind's validator.
    pub const fn signature_slot(self) -> &'static str {
        self.required_slots()[0]
    }
}

/// Validates that `html` is a well-formed modal layout template of the given
/// [`ModalLayoutKind`], enforcing mutual exclusion against all other layout
/// families (menu, note, menuedit, menuedit-inspector, shortcutedit, bashedit,
/// themeedit, and all sibling [`ModalLayoutKind`] variants).
pub fn validate_modal_layout_kind(
    kind: ModalLayoutKind,
    name: &str,
    html: &str,
) -> Result<LayoutTemplate, String> {
    let tpl = parse_layout_template(name, html).map_err(|e| e.to_string())?;

    // Reject full-screen app layout signatures
    if tpl.section_by_id("menu").is_some()
        || tpl
            .body
            .sections
            .iter()
            .any(|s| matches!(s.kind, SectionKind::Widget { .. }))
    {
        return Err(format!(
            "{} layout '{}' cannot contain a main menu <tbody id=\"menu\"> or <widget>",
            kind.display_name(),
            name
        ));
    }
    if tpl.section_by_id("content").is_some() && tpl.has_slot("body") {
        return Err(format!(
            "{} layout '{}' looks like a note layout (<tbody id=\"content\"> + data-slot=\"body\")",
            kind.display_name(),
            name
        ));
    }
    for (forbidden, label) in [
        ("tree", "menuedit"),
        ("shortcuts", "shortcutedit"),
        ("canvas", "bashedit"),
        ("sidebar", "themeedit"),
    ] {
        if tpl.has_slot(forbidden) {
            return Err(format!(
                "{} layout '{}' cannot contain {} slot '{}'",
                kind.display_name(),
                name,
                label,
                forbidden
            ));
        }
    }
    if tpl.section_by_id("properties").is_some() {
        return Err(format!(
            "{} layout '{}' looks like a menuedit-inspector layout (<tbody id=\"properties\">)",
            kind.display_name(),
            name
        ));
    }

    // Reject other modal layout families' signature slots
    for other in ModalLayoutKind::ALL {
        if other != kind && tpl.has_slot(other.signature_slot()) {
            return Err(format!(
                "{} layout '{}' contains {} slot '{}'",
                kind.display_name(),
                name,
                other.display_name(),
                other.signature_slot()
            ));
        }
    }

    // Verify all required <object type="..." /> / data-slot="..." markers are present
    for &req in kind.required_slots() {
        if !tpl.has_slot(req) {
            return Err(format!(
                "{} layout '{}' must declare <object type=\"{}\" /> (or data-slot=\"{}\")",
                kind.display_name(),
                name,
                req,
                req
            ));
        }
    }

    Ok(tpl)
}

/// Loads and validates the compiled-in default HTML template for `kind`.
pub fn load_default_modal_layout_kind(kind: ModalLayoutKind) -> LayoutTemplate {
    validate_modal_layout_kind(kind, kind.default_name(), kind.builtin_html())
        .expect("compiled-in default modal layout HTML must always be valid")
}

/// Validates a modal layout HTML string of `kind`, falling back to the
/// compiled-in default on error and returning an optional warning message.
pub fn load_modal_layout_kind_with_fallback(
    kind: ModalLayoutKind,
    name: &str,
    html: Option<&str>,
) -> (LayoutTemplate, Option<String>) {
    let Some(raw) = html else {
        return (load_default_modal_layout_kind(kind), None);
    };
    match validate_modal_layout_kind(kind, name, raw) {
        Ok(tpl) => (tpl, None),
        Err(err) => (
            load_default_modal_layout_kind(kind),
            Some(format!(
                "Invalid {} layout '{}': {} (falling back to '{}')",
                kind.display_name(),
                name,
                err,
                kind.default_name()
            )),
        ),
    }
}

/// Discovers and loads a named `.html` modal layout of `kind` from the active
/// `layouts/` directory, falling back to the compiled-in default.
pub fn load_named_modal_layout_kind(
    kind: ModalLayoutKind,
    layout_name: Option<&str>,
    user_config_dir: Option<&Path>,
    defaults_dir: Option<&Path>,
) -> (LayoutTemplate, Option<String>) {
    let raw_name = layout_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| kind.default_name());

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
                Ok(src) => return load_modal_layout_kind_with_fallback(kind, raw_name, Some(&src)),
                Err(e) => {
                    return (
                        load_default_modal_layout_kind(kind),
                        Some(format!(
                            "Could not read {} layout '{}': {} (falling back to '{}')",
                            kind.display_name(),
                            path.display(),
                            e,
                            kind.default_name()
                        )),
                    );
                }
            }
        }
    }

    if raw_name.eq_ignore_ascii_case(kind.default_name())
        || raw_name.eq_ignore_ascii_case(&format!("{}.html", kind.default_name()))
    {
        (load_default_modal_layout_kind(kind), None)
    } else {
        (
            load_default_modal_layout_kind(kind),
            Some(format!(
                "{} layout '{}' not found (falling back to '{}')",
                kind.display_name(),
                raw_name,
                kind.default_name()
            )),
        )
    }
}

/// Discovers all valid `.html` templates matching `kind` in the active
/// `layouts/` directories.
pub fn discover_valid_modal_layouts(
    kind: ModalLayoutKind,
    user_config_dir: Option<&Path>,
    defaults_dir: Option<&Path>,
) -> Vec<String> {
    let mut found = BTreeSet::new();
    found.insert(kind.default_name().to_string());

    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(u) = user_config_dir {
        dirs.push(u.join("layouts"));
    }
    if let Some(d) = defaults_dir {
        dirs.push(d.join("layouts"));
    }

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
                if validate_modal_layout_kind(kind, trimmed, &src).is_ok() {
                    found.insert(trimmed.to_string());
                }
            }
        }
    }

    found.into_iter().collect()
}

/// Builds a shared [`crate::RadioModal`] layout picker for `kind` populated
/// with `"[ default ] (inherit)"` followed by all valid discovered templates.
pub fn build_modal_layout_picker_modal(
    kind: ModalLayoutKind,
    title: impl Into<String>,
    prompt: impl Into<String>,
    current_layout: Option<&str>,
    user_config_dir: Option<&Path>,
    defaults_dir: Option<&Path>,
) -> crate::RadioModal {
    let layouts = discover_valid_modal_layouts(kind, user_config_dir, defaults_dir);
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

/// Runtime registry of active resolved modal layouts (populated by each CLI app
/// from `settings.*_layout` > `theme.*_layout` > compiled-in defaults).
static ACTIVE_MODAL_LAYOUTS: RwLock<Option<HashMap<ModalLayoutKind, LayoutTemplate>>> =
    RwLock::new(None);

/// Installs an active modal [`LayoutTemplate`] for `kind` in the global
/// runtime registry so all modals of that kind render with the active layout.
pub fn set_active_modal_layout(kind: ModalLayoutKind, tpl: LayoutTemplate) {
    if let Ok(mut guard) = ACTIVE_MODAL_LAYOUTS.write() {
        guard.get_or_insert_with(HashMap::new).insert(kind, tpl);
    }
}

/// Configures all 9 active modal layouts from optional `Settings` and `Theme`
/// overrides using the active `layouts/` directory.
pub fn init_active_modal_layouts(
    settings: Option<&bashmenu_core::Settings>,
    theme: Option<&bashmenu_core::Theme>,
) {
    let dir = super::active_layouts_config_dir();
    let pairs: [(ModalLayoutKind, Option<&str>); 15] = [
        (
            ModalLayoutKind::Universal,
            settings
                .and_then(|s| s.modal_layout.as_deref())
                .or_else(|| theme.and_then(|t| t.modal_layout.as_deref())),
        ),
        (
            ModalLayoutKind::GridPicker,
            settings
                .and_then(|s| s.gridpicker_layout.as_deref())
                .or_else(|| theme.and_then(|t| t.gridpicker_layout.as_deref())),
        ),
        (
            ModalLayoutKind::ColorPicker,
            settings
                .and_then(|s| s.colorpicker_layout.as_deref())
                .or_else(|| theme.and_then(|t| t.colorpicker_layout.as_deref())),
        ),
        (
            ModalLayoutKind::FilePicker,
            settings
                .and_then(|s| s.filepicker_layout.as_deref())
                .or_else(|| theme.and_then(|t| t.filepicker_layout.as_deref())),
        ),
        (
            ModalLayoutKind::Background,
            settings
                .and_then(|s| s.background_layout.as_deref())
                .or_else(|| theme.and_then(|t| t.background_layout.as_deref())),
        ),
        (
            ModalLayoutKind::SpellCheck,
            settings
                .and_then(|s| s.spellcheck_layout.as_deref())
                .or_else(|| theme.and_then(|t| t.spellcheck_layout.as_deref())),
        ),
        (
            ModalLayoutKind::ItemEdit,
            settings
                .and_then(|s| s.itemedit_layout.as_deref())
                .or_else(|| theme.and_then(|t| t.itemedit_layout.as_deref())),
        ),
        (
            ModalLayoutKind::Leaders,
            settings
                .and_then(|s| s.leaders_layout.as_deref())
                .or_else(|| theme.and_then(|t| t.leaders_layout.as_deref())),
        ),
        (
            ModalLayoutKind::ShortcutEdit,
            settings
                .and_then(|s| s.shortcut_modal_layout.as_deref())
                .or_else(|| theme.and_then(|t| t.shortcut_modal_layout.as_deref())),
        ),
        (
            ModalLayoutKind::Mouse,
            settings
                .and_then(|s| s.mouse_layout.as_deref())
                .or_else(|| theme.and_then(|t| t.mouse_layout.as_deref())),
        ),
        (
            ModalLayoutKind::Calculator,
            settings
                .and_then(|s| s.calculator_layout.as_deref())
                .or_else(|| theme.and_then(|t| t.calculator_layout.as_deref())),
        ),
        (
            ModalLayoutKind::Clock,
            settings
                .and_then(|s| s.clock_layout.as_deref())
                .or_else(|| theme.and_then(|t| t.clock_layout.as_deref())),
        ),
        (
            ModalLayoutKind::DatePicker,
            settings
                .and_then(|s| s.datepicker_layout.as_deref())
                .or_else(|| theme.and_then(|t| t.datepicker_layout.as_deref())),
        ),
        (
            ModalLayoutKind::TimePicker,
            settings
                .and_then(|s| s.timepicker_layout.as_deref())
                .or_else(|| theme.and_then(|t| t.timepicker_layout.as_deref())),
        ),
        (
            ModalLayoutKind::DateTimePicker,
            settings
                .and_then(|s| s.datetimepicker_layout.as_deref())
                .or_else(|| theme.and_then(|t| t.datetimepicker_layout.as_deref())),
        ),
    ];

    for (kind, name_opt) in pairs {
        let (tpl, _) = load_named_modal_layout_kind(kind, name_opt, dir.as_deref(), None);
        set_active_modal_layout(kind, tpl);
    }
}

/// Returns the active [`LayoutTemplate`] for `kind`, falling back to its
/// compiled-in default if none was configured.
pub fn active_modal_layout(kind: ModalLayoutKind) -> LayoutTemplate {
    if let Ok(guard) = ACTIVE_MODAL_LAYOUTS.read() {
        if let Some(tpl) = guard.as_ref().and_then(|m| m.get(&kind)) {
            return tpl.clone();
        }
    }
    load_default_modal_layout_kind(kind)
}

/// Measures how many display rows `text` occupies when word-wrapped to
/// `max_width` terminal columns. Returns `0` for empty/whitespace-only text.
pub fn measure_wrapped_text_rows(text: &str, max_width: u16) -> u16 {
    use unicode_width::UnicodeWidthStr;

    let trimmed = text.trim();
    if trimmed.is_empty() {
        return 0;
    }
    let width = max_width.max(1) as usize;
    let mut rows: u16 = 0;
    for raw_line in trimmed.split('\n') {
        let line = raw_line.trim();
        if line.is_empty() {
            rows = rows.saturating_add(1);
            continue;
        }
        let mut cur_w: usize = 0;
        let mut line_rows: u16 = 1;
        for word in line.split_whitespace() {
            let ww = UnicodeWidthStr::width(word).max(1);
            if cur_w == 0 {
                if ww > width {
                    line_rows = line_rows.saturating_add(((ww - 1) / width) as u16);
                    cur_w = ((ww - 1) % width) + 1;
                } else {
                    cur_w = ww;
                }
            } else if cur_w + 1 + ww <= width {
                cur_w += 1 + ww;
            } else {
                line_rows = line_rows.saturating_add(1);
                if ww > width {
                    line_rows = line_rows.saturating_add(((ww - 1) / width) as u16);
                    cur_w = ((ww - 1) % width) + 1;
                } else {
                    cur_w = ww;
                }
            }
        }
        rows = rows.saturating_add(line_rows);
    }
    rows
}

/// Dynamic visibility flags and intrinsic section heights supplied by a modal
/// when solving its HTML layout via [`solve_modal_layout_slots`].
#[derive(Debug, Clone, Default)]
pub struct ModalEvalFlags {
    /// Boolean `data-if="..."` predicates (e.g. `"has_header"`, `"has_buttons"`,
    /// `"has_divider"`, `"has_footer"`, `"is_save_as"`, `"has_checkboxes"`).
    pub flags: HashMap<String, bool>,
    /// Intrinsic `height="auto"` row counts keyed by section `id` or slot name
    /// (e.g. `"header" => 1`, `"footer" => 2`).
    pub heights: HashMap<String, u16>,
    /// Dynamic text payloads for `height="auto"` sections whose wrapped row
    /// count should be measured automatically against the section's available
    /// inner width (accounting for any `border="..."` horizontal inset).
    pub texts: HashMap<String, String>,
}

impl ModalEvalFlags {
    /// Sets a boolean `data-if` predicate.
    pub fn with_flag(mut self, name: impl Into<String>, value: bool) -> Self {
        self.flags.insert(name.into(), value);
        self
    }

    /// Sets the intrinsic row height for a `height="auto"` section or slot.
    pub fn with_height(mut self, name: impl Into<String>, rows: u16) -> Self {
        self.heights.insert(name.into(), rows);
        self
    }

    /// Registers a text payload for a `height="auto"` section or slot so its
    /// intrinsic row height is measured automatically by word-wrapping to the
    /// solved inner width (minus any section border walls).
    pub fn with_wrapped_text(mut self, name: impl Into<String>, text: impl Into<String>) -> Self {
        self.texts.insert(name.into(), text.into());
        self
    }

    fn is_visible(&self, data_if: Option<&str>) -> bool {
        let Some(cond) = data_if.map(str::trim).filter(|s| !s.is_empty()) else {
            return true;
        };
        if let Some(inner) = cond.strip_prefix('!') {
            !self.flags.get(inner.trim()).copied().unwrap_or(false)
        } else {
            self.flags.get(cond).copied().unwrap_or(false)
        }
    }

    fn section_height(&self, sec: &SectionDef, avail_width: u16) -> u16 {
        let content_w = avail_width
            .saturating_sub(super::solver::section_border_horizontal_overhead(
                sec.border,
            ))
            .max(1);
        if let Some(id) = sec.id.as_deref() {
            if let Some(txt) = self.texts.get(id) {
                return measure_wrapped_text_rows(txt, content_w);
            }
            if let Some(&h) = self.heights.get(id) {
                return h;
            }
        }
        if let SectionKind::TableBody(rows) = &sec.kind {
            for row in rows {
                for cell in &row.cells {
                    if let Some(slot) = cell.slot.as_deref() {
                        if let Some(txt) = self.texts.get(slot) {
                            return measure_wrapped_text_rows(txt, content_w);
                        }
                        if let Some(&h) = self.heights.get(slot) {
                            return h;
                        }
                    }
                }
            }
        }
        1
    }
}

/// Solved screen-space regions for any `<object>`-driven modal layout.
#[derive(Debug, Clone)]
pub struct ModalLayoutGeometry {
    /// Effective reading direction.
    pub dir: bashmenu_core::TextDir,
    /// Outer dialog [`Rect`].
    pub window_rect: Rect,
    /// Inner content [`Rect`] (after border and `<body>` padding).
    pub inner_rect: Rect,
    /// Outer border specification from `<body>`.
    pub body_border: BorderSpec,
    /// Whether the modal draws a drop shadow.
    pub body_shadow: bool,
    /// Solved [`Rect`] for every `<object type="..." />` / `data-slot="..."` marker.
    pub slots: HashMap<String, Rect>,
    /// Optional theme token attached to each solved slot.
    pub slot_tokens: HashMap<String, Option<String>>,
    /// Optional `scrollbar="true|false"` override attached to each solved slot.
    pub slot_scrollbars: HashMap<String, Option<bool>>,
    /// Optional explicit horizontal alignment (`align="..."`) attached to each solved slot.
    pub slot_aligns: HashMap<String, Option<bashmenu_core::Align>>,
    /// Optional explicit vertical alignment (`valign="..."`) attached to each solved slot.
    pub slot_valigns: HashMap<String, Option<bashmenu_core::VAlign>>,
    /// Any `<hr />` divider rows with their full [`super::ast::HrDef`] and
    /// optional theme token.
    pub dividers: Vec<(Rect, super::ast::HrDef, Option<String>)>,
    /// Any additional generic HTML sections or nested/sibling leaf `<td>` cells
    /// to render via [`super::render_extra_layout_items`].
    pub extra_items: Vec<ExtraLayoutItem>,
}

impl ModalLayoutGeometry {
    /// Looks up the solved [`Rect`] for a named `<object type="..." />` slot.
    pub fn slot(&self, name: &str) -> Option<Rect> {
        self.slots.get(&name.to_ascii_lowercase()).copied()
    }

    /// Looks up the optional theme token for a named slot.
    pub fn slot_token(&self, name: &str) -> Option<&str> {
        self.slot_tokens
            .get(&name.to_ascii_lowercase())
            .and_then(|o| o.as_deref())
    }

    /// Returns whether a scrollbar should be rendered for `name`, honoring any
    /// explicit `scrollbar="true|false"` HTML attribute on the slot's `<td>` or
    /// `<object>` and falling back to `default` when omitted.
    pub fn slot_scrollbar(&self, name: &str, default: bool) -> bool {
        self.slot_scrollbars
            .get(&name.to_ascii_lowercase())
            .and_then(|o| *o)
            .unwrap_or(default)
    }

    /// Looks up the explicit horizontal alignment (`align="..."`) for a named slot.
    pub fn slot_align(&self, name: &str) -> Option<bashmenu_core::Align> {
        self.slot_aligns
            .get(&name.to_ascii_lowercase())
            .and_then(|o| *o)
    }

    /// Looks up the explicit vertical alignment (`valign="..."`) for a named slot.
    pub fn slot_valign(&self, name: &str) -> Option<bashmenu_core::VAlign> {
        self.slot_valigns
            .get(&name.to_ascii_lowercase())
            .and_then(|o| *o)
    }
}

/// Recursively solves every `<object>` / `data-slot` region, `<hr />` divider,
/// and arbitrary extra HTML element inside `dialog_rect` using `layout`.
pub fn solve_modal_layout_slots(
    dialog_rect: Rect,
    layout: &LayoutTemplate,
    locale_dir: bashmenu_core::TextDir,
    eval_flags: &ModalEvalFlags,
) -> ModalLayoutGeometry {
    let dir = layout.effective_dir(locale_dir);
    let window_rect = solve_window_rect(dialog_rect, &layout.body, dir);
    let inner_rect = solve_inner_rect(window_rect, &layout.body);

    let eval_sec = |sec: &SectionDef| -> SectionEval {
        let visible = eval_flags.is_visible(sec.data_if.as_deref());
        SectionEval {
            visible,
            content_height: eval_flags.section_height(sec, inner_rect.width),
            expanded: false,
        }
    };

    let solved_nodes = solve_section_tree(inner_rect, &layout.body.sections, dir, &eval_sec);

    let mut slots: HashMap<String, Rect> = HashMap::new();
    let mut slot_tokens: HashMap<String, Option<String>> = HashMap::new();
    let mut slot_scrollbars: HashMap<String, Option<bool>> = HashMap::new();
    let mut slot_aligns: HashMap<String, Option<bashmenu_core::Align>> = HashMap::new();
    let mut slot_valigns: HashMap<String, Option<bashmenu_core::VAlign>> = HashMap::new();
    let mut dividers: Vec<(Rect, super::ast::HrDef, Option<String>)> = Vec::new();
    let mut extra_items: Vec<ExtraLayoutItem> = Vec::new();

    for node in solved_nodes {
        match node {
            SolvedTreeNode::LeafCell {
                cell,
                row_token,
                section_token,
                rect,
            } => {
                if rect.width == 0 || rect.height == 0 {
                    continue;
                }
                if let Some(slot_name) = cell.slot.as_deref() {
                    let key = slot_name.to_ascii_lowercase();
                    let tok = cell
                        .token
                        .clone()
                        .or_else(|| row_token.map(str::to_string))
                        .or_else(|| section_token.map(str::to_string));
                    slots.insert(key.clone(), rect);
                    slot_tokens.insert(key.clone(), tok);
                    slot_scrollbars.insert(key.clone(), cell.scrollbar);
                    slot_aligns.insert(key.clone(), cell.align_explicit.then_some(cell.align));
                    slot_valigns.insert(key, cell.valign);
                    if let Some(id_name) = cell.id.as_deref() {
                        let id_key = id_name.to_ascii_lowercase();
                        slot_scrollbars.entry(id_key).or_insert(cell.scrollbar);
                    }
                } else if let Some(hr) = &cell.hr {
                    let tok = cell
                        .token
                        .clone()
                        .or_else(|| row_token.map(str::to_string))
                        .or_else(|| section_token.map(str::to_string));
                    dividers.push((rect, hr.clone(), tok));
                } else {
                    extra_items.push(ExtraLayoutItem::LeafCell {
                        cell: cell.clone(),
                        row_token: row_token.map(str::to_string),
                        section_token: section_token.map(str::to_string),
                        rect,
                    });
                }
            }
            SolvedTreeNode::BorderBox { border, rect, .. } => {
                if border != super::SectionBorder::None && rect.width > 0 && rect.height > 0 {
                    extra_items.push(ExtraLayoutItem::BorderBox { border, rect });
                }
            }
            SolvedTreeNode::Section {
                section: sec,
                rect: sec_rect,
            } => {
                if sec_rect.width == 0 || sec_rect.height == 0 {
                    continue;
                }
                let SectionKind::TableBody(rows) = &sec.kind else {
                    continue;
                };
                let Some(row) = rows.first() else {
                    extra_items.push(ExtraLayoutItem::Section {
                        section: sec.clone(),
                        rect: sec_rect,
                    });
                    continue;
                };
                if row.cells.len() == 1 && row.cells[0].hr.is_some() {
                    if let Some(hr) = &row.cells[0].hr {
                        let tok = row.cells[0]
                            .token
                            .clone()
                            .or_else(|| row.token.clone())
                            .or_else(|| sec.token.clone());
                        let eff_valign = row.cells[0]
                            .valign
                            .or(row.valign)
                            .or(sec.valign)
                            .unwrap_or(bashmenu_core::VAlign::Top);
                        let hr_y = sec_rect.y.saturating_add(bashmenu_core::valign_offset(
                            eff_valign,
                            sec_rect.height,
                            1,
                        ));
                        let hr_rect = Rect::new(sec_rect.x, hr_y, sec_rect.width, 1);
                        dividers.push((hr_rect, hr.clone(), tok));
                    }
                    continue;
                }
                let content_rect = if sec.border != super::ast::SectionBorder::None {
                    super::solver::inset_by_section_border(sec_rect, sec.border)
                } else {
                    sec_rect
                };
                let solved_cells = super::solver::solve_row_cells(
                    content_rect,
                    &row.cells,
                    dir,
                    |c: &super::ast::CellDef| super::solver::CellEval {
                        visible: eval_flags.is_visible(c.data_if.as_deref()),
                        content_width: 0,
                    },
                );
                let mut matched_known = false;
                let mut extra_row_cells = Vec::new();
                for (c_idx, cell_rect) in solved_cells {
                    let cell = &row.cells[c_idx];
                    if cell_rect.width == 0 || cell_rect.height == 0 {
                        continue;
                    }
                    if let Some(slot_name) = cell.slot.as_deref() {
                        matched_known = true;
                        let key = slot_name.to_ascii_lowercase();
                        let tok = cell
                            .token
                            .clone()
                            .or_else(|| row.token.clone())
                            .or_else(|| sec.token.clone());
                        slots.insert(key.clone(), cell_rect);
                        slot_tokens.insert(key.clone(), tok);
                        slot_scrollbars.insert(key.clone(), cell.scrollbar);
                        slot_aligns.insert(key.clone(), cell.align_explicit.then_some(cell.align));
                        slot_valigns.insert(key, cell.valign);
                        if let Some(id_name) = cell.id.as_deref() {
                            let id_key = id_name.to_ascii_lowercase();
                            slot_scrollbars.entry(id_key).or_insert(cell.scrollbar);
                        }
                    } else if let Some(hr) = &cell.hr {
                        matched_known = true;
                        let tok = cell
                            .token
                            .clone()
                            .or_else(|| row.token.clone())
                            .or_else(|| sec.token.clone());
                        dividers.push((cell_rect, hr.clone(), tok));
                    } else {
                        extra_row_cells.push(ExtraLayoutItem::LeafCell {
                            cell: cell.clone(),
                            row_token: row.token.clone(),
                            section_token: sec.token.clone(),
                            rect: cell_rect,
                        });
                    }
                }
                if matched_known {
                    if sec.border != super::ast::SectionBorder::None {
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

    ModalLayoutGeometry {
        dir,
        window_rect,
        inner_rect,
        body_border: layout.body.border,
        body_shadow: layout.body.shadow,
        slots,
        slot_tokens,
        slot_scrollbars,
        slot_aligns,
        slot_valigns,
        dividers,
        extra_items,
    }
}

//! Visual Theme Editor for `bashmenu.themes`.
//!
//! Provides a side-by-side terminal interface for editing theme colors,
//! window borders, and indicators with live preview switching across
//! Main Menu, Text Editor, Popup Windows, and Visual Menu Editor.

use anyhow::Result;
use bashmenu_core::{run_glyphs_search, t, ToastNotification, ToastSeverity, ToastStyle};
use bashmenu_tui::{
    build_layout_picker_modal, get_marquee_slice, install_panic_hook, load_default_menu_layout,
    load_named_menu_layout, AsciiGridModal, BackgroundConfigAction, BackgroundConfigModal,
    BackgroundFocus, ColorPickerModal, ConfirmModal, FilePickerModal, HelpModal, InputModal,
    LayoutTemplate, MarqueeTracker, RadioModal, ResolvedThemeStyles, TerminalGuard, ThemeActivity,
    ThemePickerModal, ToastRack, WallpaperCompositor,
};
use clap::Parser;
use crossterm::event::{Event, KeyCode, KeyModifiers, MouseButton, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use std::path::{Path, PathBuf};
use std::time::Duration;
use themeedit_cli::{
    default_wallpaper_dir, extract_preview_cell_color, extract_preview_color_at, format_color_code,
    get_token_preview_spans, hit_test_menu_preview, hit_test_menu_preview_ex,
    preview_tab_bar_layout, relativize_wallpaper_path, render_preview_pane_with_layouts,
    render_root_frame, theme_editor_preview_layout_with_template, toast_preview_boxes,
    EditorChromeTheme, MenuPreviewHit, PreviewLayouts, PreviewMode, ThemeEditorState, TokenKind,
    TreeRow,
};

/// Command-line argument configuration for the Theme Editor (`themeedit`).
#[derive(Parser, Debug)]
#[command(
    name = "themeedit",
    author,
    version = bashmenu_core::FULL_VERSION,
    about = "Interactive visual theme editor with side-by-side token editing and multi-view previews"
)]
struct Cli {
    /// Path to theme definition file
    #[arg(short, long)]
    file: Option<PathBuf>,

    /// Name of specific theme to edit
    #[arg(short, long)]
    theme: Option<String>,

    /// Load and save theme files in current working directory
    #[arg(long)]
    local: bool,

    /// Load and save theme files strictly in repository defaults directory
    #[arg(long)]
    repo: bool,

    /// HTML layout template name (e.g. themeedit or custom file in layouts/)
    #[arg(long)]
    layout: Option<String>,

    /// Override interface display locale
    #[arg(short = 'L', long = "locale")]
    locale: Option<String>,

    /// Debug mode: load configuration normally, but block all saves
    #[arg(short = 'N', long = "no-save")]
    no_save: bool,
}

fn resolve_themes_path(target: &Path, local: bool) -> PathBuf {
    bashmenu_core::resolve_path_with_local(target, local)
}

/// Resolves the active HTML layout templates for every program's live preview
/// tab (`1:Menu`, `2:Editor`, `4:MenuEdit`, `5:Toasts`, `6:ThemeEdit`,
/// `7:Shortcuts`), respecting strict `--repo` / `--local` / user-config
/// directory isolation.
fn resolve_preview_layouts(
    state: &ThemeEditorState,
    cfg: Option<&bashmenu_core::BashMenuConfig>,
) -> PreviewLayouts {
    let layouts_base = bashmenu_tui::active_layouts_config_dir();
    let dir = layouts_base.as_deref();
    let menu_name = state
        .current_theme
        .layout
        .as_deref()
        .or_else(|| cfg.and_then(|c| c.settings.layout.as_deref()));
    let bashedit_name = state
        .current_theme
        .bashedit_layout
        .as_deref()
        .or_else(|| cfg.and_then(|c| c.settings.bashedit_layout.as_deref()));
    let menuedit_name = state
        .current_theme
        .menuedit_layout
        .as_deref()
        .or_else(|| cfg.and_then(|c| c.settings.menuedit_layout.as_deref()));
    let shortcutedit_name = state
        .current_theme
        .shortcutedit_layout
        .as_deref()
        .or_else(|| cfg.and_then(|c| c.settings.shortcutedit_layout.as_deref()));
    let themeedit_name = state
        .current_theme
        .themeedit_layout
        .as_deref()
        .or_else(|| cfg.and_then(|c| c.settings.themeedit_layout.as_deref()));

    let (menu, _) = load_named_menu_layout(menu_name, dir, None);
    let (bashedit, _) = bashmenu_tui::load_named_bashedit_layout(bashedit_name, dir, None);
    let (menuedit, _) = bashmenu_tui::load_named_menuedit_layout(menuedit_name, dir, None);
    let me_probe = bashmenu_tui::solve_menuedit_layout(
        Rect::new(0, 0, 80, 24),
        &menuedit,
        bashmenu_core::TextDir::Ltr,
        false,
    );
    let (menuedit_inspector, _) = bashmenu_tui::load_named_menuedit_inspector_layout(
        me_probe.inspector_src.as_str(),
        dir,
        None,
    );
    let (themeedit, _) = bashmenu_tui::load_named_themeedit_layout(themeedit_name, dir, None);
    let (shortcutedit, _) =
        bashmenu_tui::load_named_shortcutedit_layout(shortcutedit_name, dir, None);
    let modal_name = state
        .current_theme
        .modal_layout
        .as_deref()
        .or_else(|| cfg.and_then(|c| c.settings.modal_layout.as_deref()));
    let (modal, _) = bashmenu_tui::load_named_modal_layout_kind(
        bashmenu_tui::ModalLayoutKind::Universal,
        modal_name,
        dir,
        None,
    );

    PreviewLayouts {
        menu,
        bashedit,
        menuedit,
        menuedit_inspector,
        themeedit,
        shortcutedit,
        modal,
    }
}

/// Active popup modal dialog in the theme editor.
#[allow(clippy::large_enum_variant)]
enum ActiveModal {
    /// No modal active; tree editor and preview pane interactions enabled.
    None,
    /// Color picker dialog (ANSI 256 + TrueColor HSV + Hex).
    ColorPicker(String, ColorPickerModal),
    /// Color picker dialog for a per-ID HTML tint (`Colors -> Tinted -> <id> Color`).
    TintColorPicker(String, ColorPickerModal),
    /// Color picker dialog for gradient start (`true`) or end (`false`) color.
    GradientColorPicker(bool, ColorPickerModal),
    /// Color picker dialog for a plugin widget `tint-color` (`Widgets -> <id> -> tint-color`).
    WidgetPluginTintColorPicker(String, String, ColorPickerModal),
    /// Text input dialog for a plugin widget `<div>` attribute (`Widgets -> <id> -> <attr>`).
    WidgetPluginInput(String, String, InputModal),
    /// Radio selection dialog for a constrained `data-*` plugin variable (`data-*-valid="a,b"`).
    WidgetPluginRadio(String, String, RadioModal),
    /// Text input dialog for a clock widget attribute (`Widgets -> <id> -> timezone`).
    WidgetClockInput(String, String, InputModal),
    /// ASCII symbol picker grid dialog.
    AsciiPicker(String, AsciiGridModal),
    /// Interactive HTML layout template picker dialog.
    LayoutPicker(RadioModal),
    /// HTML note layout template picker modal (`note_layout` token in Theme category)
    NoteLayoutPicker(RadioModal),
    /// HTML `menuedit` layout template picker modal (`menuedit_layout` token)
    MenuEditLayoutPicker(RadioModal),
    /// HTML `shortcutedit` layout template picker modal (`shortcutedit_layout` token)
    ShortcutEditLayoutPicker(RadioModal),
    /// HTML `bashedit` layout template picker modal (`bashedit_layout` token)
    BashEditLayoutPicker(RadioModal),
    /// HTML `themeedit` layout template picker modal (`themeedit_layout` token)
    ThemeEditLayoutPicker(RadioModal),
    /// HTML modal layout template picker (`modal_layout`, `modal-filepicker`, etc.)
    ModalLayoutPicker(bashmenu_tui::ModalLayoutKind, RadioModal),
    /// Selection indicator configuration dialog.
    IndicatorInput(InputModal),
    /// Default menu item icon configuration dialog.
    DefaultIconInput(InputModal),
    /// Per-theme status gutter template configuration dialog.
    StatusGutterInput(InputModal),
    /// "Save As" theme name input dialog.
    SaveAs(InputModal),
    /// "New Theme" name input dialog.
    NewTheme(InputModal),
    /// Delete theme confirmation dialog.
    ConfirmDelete(ConfirmModal),
    /// Derive theme colors confirmation dialog.
    ConfirmDerive(ConfirmModal),
    /// Unsaved changes exit confirmation dialog.
    ConfirmExit(ConfirmModal),
    /// Background wallpaper configuration modal dialog.
    BackgroundConfig(BackgroundConfigModal),
    /// Wallpaper file browser launched from background configuration modal.
    BackgroundBrowse(Box<BackgroundConfigModal>, FilePickerModal),
    /// Fallback wallpaper file browser launched from background configuration modal.
    BackgroundBrowseFallback(Box<BackgroundConfigModal>, FilePickerModal),
    /// Search modal for glyphs / nerd fonts.
    GlyphSearch(InputModal),
    /// Interactive theme selector modal dialog (`F2`).
    ThemePicker(ThemePickerModal),
    /// Help / search results modal dialog.
    Help(HelpModal),
}

/// Visual flash highlight entry: (start time instant, list of
/// `(x, y, length)` spans).
type FlashHighlight = (std::time::Instant, Vec<(u16, u16, u16)>);

/// Computes the left sidebar outer width (including borders) from total terminal width.
#[cfg_attr(not(test), allow(dead_code))]
fn sidebar_width(total_width: u16) -> u16 {
    (total_width * 45 / 100).clamp(30, 50)
}

/// Truncates `text` to at most `max_cols` visual columns, appending `'…'` when clipped,
/// and right-pads with spaces to exactly `max_cols` visual columns.
fn fit_text_to_width(text: &str, max_cols: usize, use_ellipsis: bool) -> String {
    if max_cols == 0 {
        return String::new();
    }
    let vis = unicode_width::UnicodeWidthStr::width(text);
    if vis <= max_cols {
        return format!("{}{}", text, " ".repeat(max_cols - vis));
    }
    let mut clipped = String::new();
    let mut used = 0usize;
    let limit = if use_ellipsis && max_cols > 1 {
        max_cols - 1
    } else {
        max_cols
    };
    for ch in text.chars() {
        let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + cw > limit {
            break;
        }
        clipped.push(ch);
        used += cw;
    }
    if use_ellipsis && max_cols > 1 {
        clipped.push('…');
        used += 1;
    }
    if used < max_cols {
        clipped.push_str(&" ".repeat(max_cols - used));
    }
    clipped
}

/// Builds a sidebar token row `Line` with a fixed-alignment value column, label-only
/// marquee/truncation, and an optional right-pinned 2-cell color swatch (`██` or `░░`).
#[allow(clippy::too_many_arguments)]
/// Relative column spans `[start, end)` for `[-]` and `[+]` buttons on a stepper token row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StepperHitBounds {
    minus_start: u16,
    minus_end: u16,
    plus_start: u16,
    plus_end: u16,
}

/// Computes `(cursor_w, label_col_w, val_col_w)` for a sidebar token row within `max_width`.
fn compute_sidebar_col_widths(
    cursor: &str,
    val_str: &str,
    max_width: usize,
    has_swatch: bool,
) -> (usize, usize, usize) {
    const BASE_VAL_COL_W: usize = 11;
    const MIN_LABEL_W: usize = 6;

    let cursor_w = unicode_width::UnicodeWidthStr::width(cursor);
    let val_vis = unicode_width::UnicodeWidthStr::width(val_str);
    let swatch_w = if has_swatch { 3 } else { 0 }; // " " + "██"

    let max_val_w = max_width.saturating_sub(cursor_w + MIN_LABEL_W + 1 + swatch_w);
    let val_col_w = val_vis.max(BASE_VAL_COL_W).min(max_val_w);
    let label_col_w = max_width.saturating_sub(cursor_w + 1 + val_col_w + swatch_w);
    (cursor_w, label_col_w, val_col_w)
}

/// Returns relative `[-]` / `[+]` column bounds for a stepper row, or `None` if `max_width`
/// is too narrow to display both buttons without truncation.
fn tint_stepper_hit_bounds(
    cursor: &str,
    val_str: &str,
    max_width: usize,
) -> Option<StepperHitBounds> {
    let full_val = format!("[-] {val_str} [+]");
    let (cursor_w, label_col_w, val_col_w) =
        compute_sidebar_col_widths(cursor, &full_val, max_width, false);
    let full_w = unicode_width::UnicodeWidthStr::width(full_val.as_str());
    if val_col_w < full_w {
        return None;
    }
    let val_start = cursor_w + label_col_w + 1;
    let val_vis = unicode_width::UnicodeWidthStr::width(val_str);
    let minus_start = val_start as u16;
    let minus_end = minus_start + 3;
    let plus_start = (val_start + 4 + val_vis + 1) as u16;
    let plus_end = plus_start + 3;
    Some(StepperHitBounds {
        minus_start,
        minus_end,
        plus_start,
        plus_end,
    })
}

#[allow(clippy::too_many_arguments)]
fn build_sidebar_token_line(
    cursor: &str,
    label: &str,
    val_str: &str,
    max_width: usize,
    is_sel: bool,
    marquee_offset: usize,
    marquee_char: &str,
    marquee_gap: usize,
    row_style: Style,
    swatch_color: Option<Color>,
    stepper_style: Option<Style>,
) -> Line<'static> {
    let display_val = if stepper_style.is_some() {
        format!("[-] {val_str} [+]")
    } else {
        val_str.to_string()
    };
    let (_cursor_w, label_col_w, val_col_w) =
        compute_sidebar_col_widths(cursor, &display_val, max_width, swatch_color.is_some());

    let label_vis = unicode_width::UnicodeWidthStr::width(label);
    let fitted_label = if is_sel && label_vis > label_col_w && label_col_w > 0 {
        let sliced = get_marquee_slice(
            label,
            label_col_w,
            marquee_offset,
            marquee_char,
            marquee_gap,
        );
        fit_text_to_width(&sliced, label_col_w, false)
    } else {
        fit_text_to_width(label, label_col_w, true)
    };

    let full_val_w = unicode_width::UnicodeWidthStr::width(display_val.as_str());
    let mut spans = if let Some(btn_style) = stepper_style.filter(|_| full_val_w <= val_col_w) {
        let pad = " ".repeat(val_col_w.saturating_sub(full_val_w));
        vec![
            Span::styled(format!("{}{} ", cursor, fitted_label), row_style),
            Span::styled("[-]", btn_style),
            Span::styled(format!(" {val_str} "), row_style),
            Span::styled("[+]", btn_style),
            Span::styled(pad, row_style),
        ]
    } else {
        let fitted_val = fit_text_to_width(&display_val, val_col_w, true);
        let prefix = format!("{}{} {}", cursor, fitted_label, fitted_val);
        vec![Span::styled(prefix, row_style)]
    };

    if let Some(col) = swatch_color {
        spans.push(Span::styled(" ", row_style));
        if col == Color::Reset {
            spans.push(Span::styled("░░", row_style.add_modifier(Modifier::DIM)));
        } else {
            spans.push(Span::styled("██", row_style.fg(col)));
        }
    }
    Line::from(spans)
}

/// Formats an unselected sidebar token row so `val_str` (color code/value) is
/// preserved intact instead of being clipped mid-code when `label` is long.
#[cfg(test)]
fn format_sidebar_row_preserving_value(
    cursor: &str,
    label: &str,
    val_str: &str,
    max_width: usize,
) -> String {
    let line = build_sidebar_token_line(
        cursor,
        label,
        val_str,
        max_width,
        false,
        0,
        " ",
        4,
        Style::default(),
        None,
        None,
    );
    line.spans
        .into_iter()
        .map(|s| s.content.into_owned())
        .collect::<String>()
        .trim_end()
        .to_string()
}

/// Triggers confirmation dialog or diagnostic toast for deriving theme colors from wallpaper.
fn trigger_derive_colors(
    state: &ThemeEditorState,
    active_modal: &mut ActiveModal,
    toast_rack: &mut ToastRack,
) {
    let wp_opt = state.current_theme.wallpaper_config();
    let eff_type = wp_opt
        .as_ref()
        .map(bashmenu_core::WallpaperConfig::effective_type)
        .unwrap_or(bashmenu_core::BackgroundType::Solid);

    match eff_type {
        bashmenu_core::BackgroundType::Gradient => {
            *active_modal = ActiveModal::ConfirmDerive(ConfirmModal::new(
                t!("themeedit.derive_colors_title"),
                t!(
                    "themeedit.derive_colors_confirm",
                    file => "Gradient background",
                    theme => &state.current_name
                ),
            ));
        }
        bashmenu_core::BackgroundType::Solid => {
            if state.has_main_menu_colors() {
                *active_modal = ActiveModal::ConfirmDerive(ConfirmModal::new(
                    t!("themeedit.derive_colors_title"),
                    t!(
                        "themeedit.derive_colors_confirm",
                        file => "Main Menu palette",
                        theme => &state.current_name
                    ),
                ));
            } else {
                toast_rack.add(ToastNotification {
                    title: Some(t!("themeedit.derive_colors_title")),
                    message: t!("themeedit.no_wallpaper_configured"),
                    severity: ToastSeverity::Warning,
                    timeout_secs: 3.0,
                });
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
                if let Some(path) = bashmenu_tui::resolve_wallpaper_path(&img_str) {
                    let fname = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(&img_str)
                        .to_string();
                    *active_modal = ActiveModal::ConfirmDerive(ConfirmModal::new(
                        t!("themeedit.derive_colors_title"),
                        t!(
                            "themeedit.derive_colors_confirm",
                            file => &fname,
                            theme => &state.current_name
                        ),
                    ));
                } else if fallback_is_grad {
                    *active_modal = ActiveModal::ConfirmDerive(ConfirmModal::new(
                        t!("themeedit.derive_colors_title"),
                        t!(
                            "themeedit.derive_colors_confirm",
                            file => "Gradient background",
                            theme => &state.current_name
                        ),
                    ));
                } else {
                    toast_rack.add(ToastNotification {
                        title: Some(t!("themeedit.derive_colors_title")),
                        message: t!("themeedit.wallpaper_not_found", path => &img_str),
                        severity: ToastSeverity::Warning,
                        timeout_secs: 3.0,
                    });
                }
            } else if fallback_is_grad {
                *active_modal = ActiveModal::ConfirmDerive(ConfirmModal::new(
                    t!("themeedit.derive_colors_title"),
                    t!(
                        "themeedit.derive_colors_confirm",
                        file => "Gradient background",
                        theme => &state.current_name
                    ),
                ));
            } else if state.has_main_menu_colors() {
                *active_modal = ActiveModal::ConfirmDerive(ConfirmModal::new(
                    t!("themeedit.derive_colors_title"),
                    t!(
                        "themeedit.derive_colors_confirm",
                        file => "Main Menu palette",
                        theme => &state.current_name
                    ),
                ));
            } else {
                toast_rack.add(ToastNotification {
                    title: Some(t!("themeedit.derive_colors_title")),
                    message: t!("themeedit.no_wallpaper_configured"),
                    severity: ToastSeverity::Warning,
                    timeout_secs: 3.0,
                });
            }
        }
    }
}

/// Resolves which preview tab (if any) was clicked on the preview header row.
fn resolve_clicked_preview_tab(
    col: u16,
    row: u16,
    right_area: Rect,
    current: PreviewMode,
) -> Option<PreviewMode> {
    if row != right_area.y {
        return None;
    }
    preview_tab_bar_layout(right_area, current)
        .into_iter()
        .find(|t| col >= t.x_start && col < t.x_end)
        .map(|t| t.mode)
}

/// Opens the interactive theme picker modal populated with loaded themes.
fn open_theme_picker(state: &ThemeEditorState) -> ThemePickerModal {
    let names: Vec<String> = state.themes.keys().cloned().collect();
    ThemePickerModal::new(names, &state.current_name)
}

/// Applies the result of a theme picker modal interaction.
fn apply_theme_picker_result(
    chosen: Option<String>,
    state: &mut ThemeEditorState,
    toast_rack: &mut ToastRack,
) {
    if let Some(theme_name) = chosen {
        if state.switch_theme(&theme_name) {
            toast_rack.add(ToastNotification {
                title: Some(t!("bashmenu.theme_picker_title")),
                message: t!("themeedit.theme_switched", theme => &state.current_name),
                severity: ToastSeverity::Information,
                timeout_secs: 1.5,
            });
        }
    }
}

fn get_bottom_items() -> [String; 12] {
    [
        format!("[F1] {}", t!("common.gutters.help")),
        format!("[F2] {}", t!("themeedit.gutter_themes")),
        format!("[F5] {}", t!("themeedit.gutter_derive")),
        format!("[F6] {}", t!("themeedit.gutter_new")),
        format!("[F7] {}", t!("themeedit.gutter_rename")),
        format!("[F8] {}", t!("themeedit.gutter_del")),
        format!("[Ctrl+S] {}", t!("common.buttons.save")),
        format!("[Ctrl+Shift+S] {}", t!("common.buttons.save_as")),
        format!("[Ctrl+P] {}", t!("themeedit.gutter_glyphs")),
        format!("[TAB] {}", t!("themeedit.gutter_view")),
        format!("[R-Click] {}", t!("themeedit.gutter_dropper")),
        format!("[q] {}", t!("common.gutters.quit")),
    ]
}

/// Returns `true` when the key event matches the Save As shortcut (`Ctrl+Shift+S`).
fn is_save_as_shortcut(code: KeyCode, modifiers: KeyModifiers) -> bool {
    match code {
        KeyCode::Char('S') if modifiers.contains(KeyModifiers::CONTROL) => true,
        KeyCode::Char('s')
            if modifiers.contains(KeyModifiers::CONTROL)
                && modifiers.contains(KeyModifiers::SHIFT) =>
        {
            true
        }
        _ => false,
    }
}

/// Computes preview flash spans for a sidebar token, suppressing flashes for
/// `Theme` and `Layouts` metadata headings so navigating them stays clean.
fn sidebar_token_flash(
    token: &themeedit_cli::TokenItem,
    right_area: Rect,
    preview_mode: PreviewMode,
    preview_styles: &ResolvedThemeStyles,
) -> Option<FlashHighlight> {
    if matches!(
        token.category(),
        themeedit_cli::TokenCategory::Theme | themeedit_cli::TokenCategory::Layouts
    ) {
        return None;
    }
    let spans = get_token_preview_spans(token, right_area, preview_mode, preview_styles);
    if spans.is_empty() {
        None
    } else {
        Some((std::time::Instant::now(), spans))
    }
}

/// Builds the localized `clap::Command` for `themeedit`.
fn build_cli_command() -> clap::Command {
    use clap::CommandFactory;
    Cli::command()
        .about(t!("cli.themeedit.about"))
        .help_template(t!("cli.help_template"))
        .disable_help_flag(true)
        .disable_version_flag(true)
        .mut_arg("file", |a| a.help(t!("cli.themeedit.file")))
        .mut_arg("theme", |a| a.help(t!("cli.themeedit.theme")))
        .mut_arg("local", |a| a.help(t!("cli.themeedit.local")))
        .mut_arg("repo", |a| a.help(t!("cli.bashmenu.repo")))
        .mut_arg("layout", |a| a.help(t!("cli.themeedit.layout")))
        .mut_arg("locale", |a| a.help(t!("cli.themeedit.locale")))
        .arg(
            clap::Arg::new("help")
                .short('h')
                .long("help")
                .action(clap::ArgAction::Help)
                .help(t!("cli.common.help")),
        )
        .arg(
            clap::Arg::new("version")
                .short('V')
                .long("version")
                .action(clap::ArgAction::Version)
                .help(t!("cli.common.version")),
        )
}

/// Entry point for the theme editor TUI application (`themeedit`).
fn main() -> Result<()> {
    install_panic_hook();

    bashmenu_core::preinit_locale_from_args(false);
    let matches = build_cli_command().get_matches();
    let cli =
        <Cli as clap::FromArgMatches>::from_arg_matches(&matches).unwrap_or_else(|e| e.exit());
    bashmenu_core::init_runtime_path_mode(cli.local, cli.repo);
    bashmenu_core::init_no_save_mode(cli.no_save);
    let cfg_path = bashmenu_core::resolve_app_path(Path::new("bashmenu.yml"));
    let cfg = bashmenu_core::load_config(&cfg_path).ok();
    bashmenu_core::init_locale_from_env(
        cli.locale.as_deref(),
        cfg.as_ref().and_then(|c| c.settings.locale.as_deref()),
    );

    let themes_path = if let Some(ref f) = cli.file {
        resolve_themes_path(f, cli.local)
    } else {
        bashmenu_core::resolve_app_path(Path::new("bashmenu.themes"))
    };
    let mut state = ThemeEditorState::new(themes_path, cli.theme);
    let mut chrome_theme =
        EditorChromeTheme::from_state(&state, cfg.as_ref().map(|c| c.theme.as_str()));

    let layouts_base = bashmenu_tui::active_layouts_config_dir();
    let requested_themeedit_layout = cli
        .layout
        .as_deref()
        .or_else(|| {
            cfg.as_ref()
                .and_then(|c| c.settings.themeedit_layout.as_deref())
        })
        .or(chrome_theme.theme.themeedit_layout.as_deref());
    let (themeedit_layout, themeedit_layout_warn) = bashmenu_tui::load_named_themeedit_layout(
        requested_themeedit_layout,
        layouts_base.as_deref(),
        None,
    );
    bashmenu_tui::init_active_modal_layouts(
        cfg.as_ref().map(|c| &c.settings),
        Some(&chrome_theme.theme),
    );

    let mut guard = TerminalGuard::init()?;
    let mut active_modal = ActiveModal::None;
    let mut last_grid_origin = (0, 0);
    let mut wp_compositor = state
        .current_theme
        .wallpaper_config()
        .map(WallpaperCompositor::new);
    let mut need_redraw = true;
    let mut click_flash: Option<FlashHighlight> = None;
    let mut toast_rack = ToastRack::new();
    if let Some(warn) = themeedit_layout_warn {
        toast_rack.add(ToastNotification {
            title: Some("Layout Fallback".to_string()),
            message: warn,
            severity: ToastSeverity::Warning,
            timeout_secs: 4.0,
        });
    }
    let mut is_editing_name = false;
    let mut preview_buffer = Buffer::empty(Rect::default());
    let delay_secs = cfg.as_ref().map(|c| c.help_gutter_delay()).unwrap_or(4.0);
    let mut footer_hover = bashmenu_tui::HelpGutterHover::with_duration(
        std::time::Duration::from_secs_f64(delay_secs.max(0.0)),
    );
    let marquee_interval = cfg
        .as_ref()
        .map(|c| c.settings.marquee_speed_duration())
        .unwrap_or_else(|| Duration::from_millis(250));
    let mut last_marquee_tick = std::time::Instant::now();
    let mut marquee_tracker = MarqueeTracker::default();
    let mut last_selected_row = state.selected_row;

    loop {
        if state.selected_row != last_selected_row {
            marquee_tracker.reset();
            last_marquee_tick = std::time::Instant::now();
            last_selected_row = state.selected_row;
            need_redraw = true;
        }
        let size = guard.terminal_mut().size()?;
        let area = Rect::new(0, 0, size.width, size.height);

        // Solve active HTML layout once per frame for both rendering and mouse hit-testing
        let bottom_items = get_bottom_items();
        let bottom_items_str: Vec<&str> = bottom_items.iter().map(|s| s.as_str()).collect();
        let locale_dir = bashmenu_core::active_locale_dir();
        let probe_geom =
            bashmenu_tui::solve_themeedit_layout(area, &themeedit_layout, locale_dir, false);
        let bottom_avail_w = probe_geom
            .footer_rect
            .map(|r| r.width as usize)
            .unwrap_or_else(|| area.width.saturating_sub(4) as usize);
        let has_hidden = bashmenu_tui::has_hidden_gutter_text(&bottom_items_str, bottom_avail_w, 1);
        let is_expanded = footer_hover.is_expanded() && has_hidden && area.height >= 12;
        let geom = if is_expanded {
            bashmenu_tui::solve_themeedit_layout(area, &themeedit_layout, locale_dir, true)
        } else {
            probe_geom
        };
        let win_rect = geom.window_rect;
        let left_area = if geom.sidebar_rect.width > 12
            && geom.sidebar_rect.x + geom.sidebar_rect.width == geom.preview_rect.x
        {
            Rect::new(
                geom.sidebar_rect.x,
                geom.sidebar_rect.y,
                geom.sidebar_rect.width.saturating_sub(1),
                geom.sidebar_rect.height,
            )
        } else {
            geom.sidebar_rect
        };
        let (right_area, token_hint_rect) = if geom.preview_rect.height >= 8 {
            let preview = Rect::new(
                geom.preview_rect.x,
                geom.preview_rect.y,
                geom.preview_rect.width,
                geom.preview_rect.height.saturating_sub(1),
            );
            let hint = Rect::new(
                geom.preview_rect.x,
                geom.preview_rect.y + preview.height,
                geom.preview_rect.width,
                1,
            );
            (preview, Some(hint))
        } else {
            (geom.preview_rect, None)
        };

        // Derive preview styles from edited theme; isolate editor chrome to configured theme
        let base_styles = ResolvedThemeStyles::from_theme(&state.current_theme, true);
        let preview_styles = ResolvedThemeStyles::from_theme_for_activity(
            &state.current_theme,
            true,
            state.active_activity(),
        );
        let themeedit_styles = chrome_theme.resolve_styles(true);
        let toast_styles = chrome_theme.resolve_activity_styles(true, ThemeActivity::Toasts);
        let modal_styles = chrome_theme.resolve_activity_styles(true, ThemeActivity::Modals);

        if need_redraw {
            let wp_cfg = state.current_theme.wallpaper_config();
            match (&mut wp_compositor, wp_cfg) {
                (Some(c), Some(cfg)) => c.set_config(cfg),
                (None, Some(cfg)) => wp_compositor = Some(WallpaperCompositor::new(cfg)),
                (Some(_), None) => wp_compositor = None,
                (None, None) => {}
            }

            guard.draw(|f| {
                let buf = f.buffer_mut();

                if !matches!(geom.body_border, bashmenu_tui::BorderSpec::None) {
                    render_root_frame(
                        win_rect,
                        buf,
                        &state.current_name,
                        state.is_modified,
                        &themeedit_styles,
                    );
                } else {
                    for y in win_rect.y..win_rect.y + win_rect.height {
                        for x in win_rect.x..win_rect.x + win_rect.width {
                            buf[(x, y)].reset();
                            buf[(x, y)].set_bg(themeedit_styles.background);
                        }
                    }
                }

                // Universal close button [X] on top right just left of border
                if win_rect.width > 6 {
                    let close_x = win_rect.x + win_rect.width - 4;
                    buf.set_string(
                        close_x,
                        win_rect.y,
                        "[X]",
                        themeedit_styles.window_close_button,
                    );
                }

                if area.width < 50 || area.height < 15 {
                    return;
                }

                // Render any custom HTML sections / nested tables / extra sibling <td> cells
                bashmenu_tui::render_extra_layout_items_in_window(
                    &geom.extra_items,
                    geom.dir,
                    Some(geom.window_rect),
                    geom.body_border,
                    &themeedit_styles,
                    buf,
                );

                // 1. Render Left Panel: Editable Theme Name & Token List
                let theme_label = "Theme: ";
                buf.set_string(
                    left_area.x,
                    left_area.y,
                    theme_label,
                    themeedit_styles.title.add_modifier(Modifier::BOLD),
                );
                let input_box_x = left_area.x + theme_label.len() as u16;
                let input_box_w = (left_area.width.saturating_sub(theme_label.len() as u16)).max(8);

                let name_str = state.name_input.as_string();
                let box_style = if is_editing_name {
                    themeedit_styles.input_box
                } else {
                    themeedit_styles.input_box_unfocused
                };
                let inner_w = (input_box_w.saturating_sub(4)) as usize;
                let chars: Vec<char> = name_str.chars().collect();
                let scroll = state.name_input.scroll_for_width(inner_w);
                let vis_chars: String = chars.iter().skip(scroll).take(inner_w).collect();
                let padded = format!("[ {:<width$} ]", vis_chars, width = inner_w);
                buf.set_string(input_box_x, left_area.y, &padded, box_style);

                if is_editing_name {
                    let sel_range = state.name_input.selection_range();
                    let text_start_x = input_box_x + 2;
                    let rel_cursor = state.name_input.cursor.saturating_sub(scroll);
                    for (c_idx, ch) in vis_chars.chars().enumerate() {
                        let cx = text_start_x + c_idx as u16;
                        let global_idx = scroll + c_idx;
                        let mut char_style = box_style;
                        if let Some((s_start, s_end)) = sel_range {
                            if global_idx >= s_start && global_idx < s_end {
                                char_style = char_style.add_modifier(Modifier::REVERSED);
                            }
                        }
                        if global_idx == state.name_input.cursor {
                            char_style = char_style.add_modifier(Modifier::REVERSED);
                        }
                        buf.set_string(cx, left_area.y, ch.to_string(), char_style);
                    }
                    if state.name_input.cursor >= chars.len() && rel_cursor < inner_w {
                        let cursor_col = text_start_x + rel_cursor as u16;
                        if let Some(cell) = buf.cell_mut((cursor_col, left_area.y)) {
                            cell.set_char(' ');
                            cell.set_style(box_style.add_modifier(Modifier::REVERSED));
                        }
                    }
                }

                // Sub-divider under theme name
                let sep_style = themeedit_styles.divider;
                let div_w = left_area.width as usize;
                buf.set_string(left_area.x, left_area.y + 1, "─".repeat(div_w), sep_style);

                // Sync dynamic `Colors -> Tinted` and `Widgets` tokens from active menu layout
                let preview_layouts = resolve_preview_layouts(&state, cfg.as_ref());
                state.sync_tinted_tokens(&preview_layouts.menu.tintable_regions());
                state.sync_widget_tokens(
                    &preview_layouts.menu.clock_widgets(),
                    preview_layouts.menu.plugin_widgets(),
                );

                // Tokens header
                let visible_rows = (left_area.height.saturating_sub(3)) as usize;
                state.adjust_scroll(visible_rows);
                let tree_rows = state.visible_rows();

                let scroll_up_ind = if state.scroll_offset > 0 { " ▲" } else { "" };
                let scroll_dn_ind = if state.scroll_offset + visible_rows < tree_rows.len() {
                    " ▼"
                } else {
                    ""
                };
                let list_title = format!(
                    " {}{}{}",
                    t!("themeedit.theme_tokens_title"),
                    scroll_up_ind,
                    scroll_dn_ind
                );
                buf.set_string(
                    left_area.x,
                    left_area.y + 2,
                    list_title,
                    themeedit_styles.title.add_modifier(Modifier::BOLD),
                );

                for (v_idx, tree_row) in tree_rows
                    .iter()
                    .enumerate()
                    .skip(state.scroll_offset)
                    .take(visible_rows)
                {
                    let row_y = left_area.y + 3 + (v_idx - state.scroll_offset) as u16;
                    let is_sel = !is_editing_name && v_idx == state.selected_row;

                    match *tree_row {
                        TreeRow::Category(cat) => {
                            let expanded = state.is_category_expanded(cat);
                            let icon = if expanded { "▾ " } else { "▸ " };
                            let row_style = if is_sel {
                                themeedit_styles.highlight.add_modifier(Modifier::BOLD)
                            } else {
                                themeedit_styles.accent.add_modifier(Modifier::BOLD)
                            };
                            let label_text = format!(" {}{:<25}", icon, cat.label());
                            buf.set_line(
                                left_area.x,
                                row_y,
                                &Line::from(vec![Span::styled(label_text, row_style)]),
                                left_area.width,
                            );
                        }
                        TreeRow::TintGroup => {
                            let icon = if state.tinted_expanded {
                                "▾ "
                            } else {
                                "▸ "
                            };
                            let row_style = if is_sel {
                                themeedit_styles.highlight.add_modifier(Modifier::BOLD)
                            } else {
                                themeedit_styles.accent.add_modifier(Modifier::BOLD)
                            };
                            let label_text =
                                format!("   {}Tinted ({}):", icon, state.tinted_id_count());
                            buf.set_line(
                                left_area.x,
                                row_y,
                                &Line::from(vec![Span::styled(label_text, row_style)]),
                                left_area.width,
                            );
                        }
                        TreeRow::ClockGroup(c_idx) => {
                            if let Some(cw) = state.clock_widgets.get(c_idx) {
                                let expanded = state.expanded_clocks.contains(&cw.id);
                                let icon = if expanded { "▾ " } else { "▸ " };
                                let row_style = if is_sel {
                                    themeedit_styles.highlight.add_modifier(Modifier::BOLD)
                                } else {
                                    themeedit_styles.accent.add_modifier(Modifier::BOLD)
                                };
                                let label_text = format!("   {}{} (8):", icon, cw.id);
                                buf.set_line(
                                    left_area.x,
                                    row_y,
                                    &Line::from(vec![Span::styled(label_text, row_style)]),
                                    left_area.width,
                                );
                            }
                        }
                        TreeRow::PluginGroup(p_idx) => {
                            if let Some(pw) = state.plugin_widgets.get(p_idx) {
                                let expanded = state.expanded_plugins.contains(&pw.id);
                                let icon = if expanded { "▾ " } else { "▸ " };
                                let row_style = if is_sel {
                                    themeedit_styles.highlight.add_modifier(Modifier::BOLD)
                                } else {
                                    themeedit_styles.accent.add_modifier(Modifier::BOLD)
                                };
                                let visible_cnt = pw
                                    .attrs
                                    .iter()
                                    .filter(|(k, _)| !bashmenu_tui::is_plugin_var_valid_attr(k))
                                    .count();
                                let label_text = format!("   {}{} ({}):", icon, pw.id, visible_cnt);
                                buf.set_line(
                                    left_area.x,
                                    row_y,
                                    &Line::from(vec![Span::styled(label_text, row_style)]),
                                    left_area.width,
                                );
                            }
                        }
                        TreeRow::Divider => {
                            let rule = "─".repeat(left_area.width.saturating_sub(4) as usize);
                            let line = format!("   {rule}");
                            buf.set_line(
                                left_area.x,
                                row_y,
                                &Line::from(vec![Span::styled(line, themeedit_styles.divider)]),
                                left_area.width,
                            );
                        }
                        TreeRow::Token(t_idx) => {
                            let token = &state.tokens[t_idx];
                            let val_str = state.get_token_value_display(token);
                            let swatch_color = state.get_token_swatch_color(token);
                            let cursor = if is_sel { "  ▶ " } else { "    " };
                            let row_style = if is_sel {
                                themeedit_styles.highlight
                            } else {
                                themeedit_styles.text
                            };
                            let stepper_style = if state.is_stepper_token(token) {
                                Some(themeedit_styles.accent.add_modifier(Modifier::BOLD))
                            } else {
                                None
                            };
                            let line = build_sidebar_token_line(
                                cursor,
                                &token.label,
                                &val_str,
                                left_area.width as usize,
                                is_sel,
                                marquee_tracker.offset,
                                &themeedit_styles.marquee_char,
                                themeedit_styles.marquee_gap,
                                row_style,
                                swatch_color,
                                stepper_style,
                            );
                            buf.set_line(left_area.x, row_y, &line, left_area.width);
                        }
                    }
                }

                // 2. Render Right Panel: Live Multi-View Preview Block
                //    (navigable tab bar styled with live configured theme,
                //     each tab driven by that program's active HTML layout)
                render_preview_pane_with_layouts(
                    right_area,
                    buf,
                    state.preview_mode,
                    &preview_styles,
                    &base_styles,
                    &themeedit_styles,
                    &mut wp_compositor,
                    &preview_layouts,
                );

                preview_buffer = Buffer::empty(right_area);
                for y in right_area.y..right_area.y + right_area.height {
                    for x in right_area.x..right_area.x + right_area.width {
                        if let Some(cell) = buf.cell((x, y)) {
                            preview_buffer[(x, y)] = cell.clone();
                        }
                    }
                }

                // Single-line HTML layout token reference strip below the preview pane
                if let Some(hint_rect) = token_hint_rect {
                    let hint_style = themeedit_styles.help_text;
                    let bg_style = Style::default().bg(themeedit_styles.background);
                    for x in hint_rect.x..hint_rect.x + hint_rect.width {
                        buf[(x, hint_rect.y)].set_symbol(" ").set_style(bg_style);
                    }
                    if let Some(TokenKind::Color(color_key)) =
                        state.current_selected_token().map(|t| &t.kind)
                    {
                        let tokens = bashmenu_tui::layout_tokens_for_color_key(color_key);
                        let line_text = if tokens.is_empty() {
                            "HTML tokens: (none)".to_string()
                        } else {
                            format!("HTML tokens: {}", tokens.join(", "))
                        };
                        let (tx, max_w) = if hint_rect.width >= 3 {
                            (hint_rect.x + 1, hint_rect.width.saturating_sub(2) as usize)
                        } else {
                            (hint_rect.x, hint_rect.width as usize)
                        };
                        buf.set_stringn(tx, hint_rect.y, &line_text, max_w, hint_style);
                    }
                }

                // 3. Render Bottom Help Gutter with dedicated divider from HTML layout
                let b = &themeedit_styles.borders;
                let border_style = Style::default().fg(themeedit_styles.border);

                if let Some(div_rect) = geom.divider_rect {
                    let div_ch = geom
                        .divider_char
                        .as_deref()
                        .filter(|s| !s.is_empty() && !s.contains("{theme.divider.char}"))
                        .unwrap_or(&b.border_horizontal_bottom);
                    if !matches!(geom.body_border, bashmenu_tui::BorderSpec::None)
                        && win_rect.width >= 2
                    {
                        buf.set_string(win_rect.x, div_rect.y, &b.left_tee, border_style);
                        buf.set_string(
                            win_rect.x + win_rect.width - 1,
                            div_rect.y,
                            &b.right_tee,
                            border_style,
                        );
                        let div_w = win_rect.width.saturating_sub(2) as usize;
                        buf.set_string(
                            win_rect.x + 1,
                            div_rect.y,
                            div_ch.repeat(div_w),
                            border_style,
                        );
                    } else {
                        buf.set_string(
                            div_rect.x,
                            div_rect.y,
                            div_ch.repeat(div_rect.width as usize),
                            border_style,
                        );
                    }
                }

                if let Some(f_rect) = geom.footer_rect {
                    let f_avail_w = f_rect.width as usize;
                    let f_style = geom
                        .footer_token
                        .as_deref()
                        .map(|tok| bashmenu_tui::resolve_layout_token(&themeedit_styles, Some(tok)))
                        .unwrap_or(themeedit_styles.help_text);
                    if is_expanded && f_rect.height >= 2 {
                        let lines =
                            bashmenu_tui::wrap_spread_help_gutter(&bottom_items_str, f_avail_w, 2);
                        for (r_idx, line) in lines.iter().enumerate() {
                            let y = f_rect.y + r_idx as u16;
                            if y < f_rect.y + f_rect.height {
                                buf.set_string(f_rect.x, y, line, f_style);
                            }
                        }
                    } else if f_rect.height > 0 {
                        let bottom_spread =
                            bashmenu_tui::format_spread_gutter_line(&bottom_items_str, f_avail_w);
                        buf.set_string(f_rect.x, f_rect.y, bottom_spread, f_style);
                    }
                }

                // 4. Render Active Toasts (using configured theme's Toasts activity)
                toast_rack.render(area, &toast_styles, buf);

                // 4. Render Active Modal if present (using configured theme's Modals activity)
                match &mut active_modal {
                    ActiveModal::ColorPicker(_, modal)
                    | ActiveModal::TintColorPicker(_, modal)
                    | ActiveModal::GradientColorPicker(_, modal)
                    | ActiveModal::WidgetPluginTintColorPicker(_, _, modal) => {
                        let (_, origin) = modal.render(area, &modal_styles, buf);
                        last_grid_origin = origin;
                    }
                    ActiveModal::AsciiPicker(_, modal) => {
                        let (_, origin) = modal.render(area, &modal_styles, buf);
                        last_grid_origin = origin;
                    }
                    ActiveModal::LayoutPicker(modal)
                    | ActiveModal::NoteLayoutPicker(modal)
                    | ActiveModal::MenuEditLayoutPicker(modal)
                    | ActiveModal::ShortcutEditLayoutPicker(modal)
                    | ActiveModal::BashEditLayoutPicker(modal)
                    | ActiveModal::ThemeEditLayoutPicker(modal)
                    | ActiveModal::ModalLayoutPicker(_, modal)
                    | ActiveModal::WidgetPluginRadio(_, _, modal) => {
                        modal.render(area, &modal_styles, buf);
                    }
                    ActiveModal::IndicatorInput(modal)
                    | ActiveModal::WidgetPluginInput(_, _, modal)
                    | ActiveModal::WidgetClockInput(_, _, modal) => {
                        modal.render(area, &modal_styles, buf);
                    }
                    ActiveModal::DefaultIconInput(modal)
                    | ActiveModal::StatusGutterInput(modal) => {
                        modal.render(area, &modal_styles, buf);
                    }
                    ActiveModal::SaveAs(modal) => {
                        modal.render(area, &modal_styles, buf);
                    }
                    ActiveModal::NewTheme(modal) => {
                        modal.render(area, &modal_styles, buf);
                    }
                    ActiveModal::ConfirmDelete(modal) => {
                        modal.render(area, &modal_styles, buf);
                    }
                    ActiveModal::ConfirmDerive(modal) => {
                        modal.render(area, &modal_styles, buf);
                    }
                    ActiveModal::ConfirmExit(modal) => {
                        modal.render(area, &modal_styles, buf);
                    }
                    ActiveModal::BackgroundConfig(modal) => {
                        modal.render(area, &modal_styles, buf);
                    }
                    ActiveModal::BackgroundBrowse(_, modal)
                    | ActiveModal::BackgroundBrowseFallback(_, modal) => {
                        modal.render(area, &modal_styles, buf);
                    }
                    ActiveModal::GlyphSearch(modal) => {
                        modal.render(area, &modal_styles, buf);
                    }
                    ActiveModal::ThemePicker(modal) => {
                        modal.render(area, &modal_styles, buf);
                    }
                    ActiveModal::Help(modal) => {
                        modal.render(area, &modal_styles, buf);
                    }
                    ActiveModal::None => {}
                }

                // 5. Visual/Haptic feedback flash for preview panel clicks & inspector token selection (Modifier::REVERSED for 200ms)
                if let Some((flash_start, ref spans)) = click_flash {
                    if flash_start.elapsed() < Duration::from_millis(200) {
                        for &(fy, fx_start, fx_end) in spans {
                            for x in fx_start..fx_end {
                                if let Some(cell) = buf.cell_mut((x, fy)) {
                                    cell.modifier |= Modifier::REVERSED;
                                }
                            }
                        }
                    } else {
                        click_flash = None;
                    }
                }
            })?;
            need_redraw = false;
        }

        toast_rack.tick();
        if !toast_rack.is_empty() {
            need_redraw = true;
        }

        let poll_dur = if click_flash.is_some() || !toast_rack.is_empty() {
            Duration::from_millis(30)
        } else {
            Duration::from_millis(50)
        };

        if bashmenu_tui::poll_event(poll_dur)? {
            let ev = bashmenu_tui::read_event()?;

            if let Event::Mouse(m) = &ev {
                if m.kind == MouseEventKind::Moved {
                    let in_gutter = geom
                        .footer_rect
                        .is_some_and(|r| m.row >= r.y && m.row < r.y + r.height);
                    if matches!(active_modal, ActiveModal::None)
                        && footer_hover.handle_mouse_move(m.column, m.row, in_gutter && has_hidden)
                    {
                        need_redraw = true;
                    }
                    if bashmenu_tui::tty_mouse::is_active() {
                        need_redraw = true;
                    }
                    continue;
                }
                footer_hover.handle_interaction();
            }
            if let Event::Key(k) = &ev {
                let is_ctrl_g = matches!(active_modal, ActiveModal::None)
                    && !is_editing_name
                    && k.modifiers.contains(KeyModifiers::CONTROL)
                    && matches!(k.code, KeyCode::Char('g') | KeyCode::Char('G'));
                if !is_ctrl_g {
                    footer_hover.handle_interaction();
                }
            }

            need_redraw = true;

            // Modal interaction handles events first
            match &mut active_modal {
                ActiveModal::GradientColorPicker(is_start, modal) => match ev {
                    Event::Key(k) => {
                        if let Some(res) = modal.handle_key(k.code) {
                            if let Some(color) = res {
                                let (r, g, b) = bashmenu_tui::color_to_rgb(color);
                                state.set_gradient_color(
                                    *is_start,
                                    format!("#{r:02x}{g:02x}{b:02x}"),
                                );
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    Event::Mouse(m) => {
                        if let Some(res) = modal.handle_mouse(m, area) {
                            if let Some(color) = res {
                                let (r, g, b) = bashmenu_tui::color_to_rgb(color);
                                state.set_gradient_color(
                                    *is_start,
                                    format!("#{r:02x}{g:02x}{b:02x}"),
                                );
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    _ => {}
                },
                ActiveModal::TintColorPicker(id, modal) => match ev {
                    Event::Key(k) => {
                        if let Some(res) = modal.handle_key(k.code) {
                            if let Some(color) = res {
                                state.set_tint_color(id, color);
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    Event::Mouse(m) => {
                        if let Some(res) = modal.handle_mouse(m, area) {
                            if let Some(color) = res {
                                state.set_tint_color(id, color);
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    _ => {}
                },
                ActiveModal::WidgetPluginTintColorPicker(pid, attr, modal) => match ev {
                    Event::Key(k) => {
                        if let Some(res) = modal.handle_key(k.code) {
                            if let Some(color) = res {
                                let formatted = match color {
                                    ratatui::style::Color::Reset => None,
                                    ratatui::style::Color::Rgb(r, g, b) => {
                                        Some(format!("#{r:02x}{g:02x}{b:02x}"))
                                    }
                                    ratatui::style::Color::Indexed(idx) => Some(idx.to_string()),
                                    other => Some(other.to_string().to_ascii_lowercase()),
                                };
                                state.set_widget_plugin_attr(pid, attr, formatted);
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    Event::Mouse(m) => {
                        if let Some(res) = modal.handle_mouse(m, area) {
                            if let Some(color) = res {
                                let formatted = match color {
                                    ratatui::style::Color::Reset => None,
                                    ratatui::style::Color::Rgb(r, g, b) => {
                                        Some(format!("#{r:02x}{g:02x}{b:02x}"))
                                    }
                                    ratatui::style::Color::Indexed(idx) => Some(idx.to_string()),
                                    other => Some(other.to_string().to_ascii_lowercase()),
                                };
                                state.set_widget_plugin_attr(pid, attr, formatted);
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    _ => {}
                },
                ActiveModal::ColorPicker(key, modal) => match ev {
                    Event::Key(k) => {
                        if let Some(res) = modal.handle_key(k.code) {
                            if let Some(color) = res {
                                if modal.apply_to_base {
                                    state.set_color_token_value_for_base(key, color);
                                } else {
                                    state.set_color_token_value(key, color);
                                }
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    Event::Mouse(m) => {
                        if let Some(res) = modal.handle_mouse(m, area) {
                            if let Some(color) = res {
                                if modal.apply_to_base {
                                    state.set_color_token_value_for_base(key, color);
                                } else {
                                    state.set_color_token_value(key, color);
                                }
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    _ => {}
                },
                ActiveModal::AsciiPicker(key, modal) => match ev {
                    Event::Key(k) => {
                        if let Some(res) = modal.handle_key(k.code) {
                            if let Some(ch) = res {
                                if key == "divider_char" {
                                    state.set_divider_char(ch);
                                } else if key == "marquee_char" {
                                    state.set_marquee_char(ch);
                                } else if key == "toast_char" {
                                    state.set_toast_char(ch);
                                } else {
                                    state.set_border_token(key, ch);
                                }
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    Event::Mouse(m) => {
                        if let Some(res) = modal.handle_mouse(m, last_grid_origin) {
                            if let Some(ch) = res {
                                if key == "divider_char" {
                                    state.set_divider_char(ch);
                                } else if key == "marquee_char" {
                                    state.set_marquee_char(ch);
                                } else if key == "toast_char" {
                                    state.set_toast_char(ch);
                                } else {
                                    state.set_border_token(key, ch);
                                }
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    _ => {}
                },
                ActiveModal::LayoutPicker(modal) => match ev {
                    Event::Key(k) => {
                        if let Some(res) = modal.handle_key(k.code) {
                            if let Some(val) = res {
                                let opt = if val.is_empty() { None } else { Some(val) };
                                state.set_layout(opt);
                                let display = state
                                    .current_theme
                                    .layout
                                    .as_deref()
                                    .unwrap_or("[ default ]");
                                toast_rack.add(ToastNotification {
                                    title: Some("Theme Editor".to_string()),
                                    message: format!("Layout set to '{}'", display),
                                    severity: ToastSeverity::Information,
                                    timeout_secs: 2.0,
                                });
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    Event::Mouse(m) => {
                        if let Some(res) = modal.handle_mouse(m, area) {
                            if let Some(val) = res {
                                let opt = if val.is_empty() { None } else { Some(val) };
                                state.set_layout(opt);
                                let display = state
                                    .current_theme
                                    .layout
                                    .as_deref()
                                    .unwrap_or("[ default ]");
                                toast_rack.add(ToastNotification {
                                    title: Some("Theme Editor".to_string()),
                                    message: format!("Layout set to '{}'", display),
                                    severity: ToastSeverity::Information,
                                    timeout_secs: 2.0,
                                });
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    _ => {}
                },
                ActiveModal::NoteLayoutPicker(modal) => match ev {
                    Event::Key(k) => {
                        if let Some(res) = modal.handle_key(k.code) {
                            if let Some(val) = res {
                                let opt = if val.is_empty() { None } else { Some(val) };
                                state.set_note_layout(opt);
                                let display = state
                                    .current_theme
                                    .note_layout
                                    .as_deref()
                                    .unwrap_or("[ default ]");
                                toast_rack.add(ToastNotification {
                                    title: Some("Theme Editor".to_string()),
                                    message: format!("Note layout set to '{}'", display),
                                    severity: ToastSeverity::Information,
                                    timeout_secs: 2.0,
                                });
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    Event::Mouse(m) => {
                        if let Some(res) = modal.handle_mouse(m, area) {
                            if let Some(val) = res {
                                let opt = if val.is_empty() { None } else { Some(val) };
                                state.set_note_layout(opt);
                                let display = state
                                    .current_theme
                                    .note_layout
                                    .as_deref()
                                    .unwrap_or("[ default ]");
                                toast_rack.add(ToastNotification {
                                    title: Some("Theme Editor".to_string()),
                                    message: format!("Note layout set to '{}'", display),
                                    severity: ToastSeverity::Information,
                                    timeout_secs: 2.0,
                                });
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    _ => {}
                },
                ActiveModal::MenuEditLayoutPicker(modal) => {
                    let chosen = match ev {
                        Event::Key(k) => modal.handle_key(k.code),
                        Event::Mouse(m) => modal.handle_mouse(m, area),
                        _ => None,
                    };
                    if let Some(res) = chosen {
                        if let Some(val) = res {
                            let opt = if val.is_empty() { None } else { Some(val) };
                            state.set_menuedit_layout(opt);
                            let display = state
                                .current_theme
                                .menuedit_layout
                                .as_deref()
                                .unwrap_or("[ default ]");
                            toast_rack.add(ToastNotification {
                                title: Some("Theme Editor".to_string()),
                                message: format!("MenuEdit layout set to '{}'", display),
                                severity: ToastSeverity::Information,
                                timeout_secs: 2.0,
                            });
                        }
                        active_modal = ActiveModal::None;
                    }
                }
                ActiveModal::ShortcutEditLayoutPicker(modal) => {
                    let chosen = match ev {
                        Event::Key(k) => modal.handle_key(k.code),
                        Event::Mouse(m) => modal.handle_mouse(m, area),
                        _ => None,
                    };
                    if let Some(res) = chosen {
                        if let Some(val) = res {
                            let opt = if val.is_empty() { None } else { Some(val) };
                            state.set_shortcutedit_layout(opt);
                            let display = state
                                .current_theme
                                .shortcutedit_layout
                                .as_deref()
                                .unwrap_or("[ default ]");
                            toast_rack.add(ToastNotification {
                                title: Some("Theme Editor".to_string()),
                                message: format!("ShortcutEdit layout set to '{}'", display),
                                severity: ToastSeverity::Information,
                                timeout_secs: 2.0,
                            });
                        }
                        active_modal = ActiveModal::None;
                    }
                }
                ActiveModal::BashEditLayoutPicker(modal) => {
                    let chosen = match ev {
                        Event::Key(k) => modal.handle_key(k.code),
                        Event::Mouse(m) => modal.handle_mouse(m, area),
                        _ => None,
                    };
                    if let Some(res) = chosen {
                        if let Some(val) = res {
                            let opt = if val.is_empty() { None } else { Some(val) };
                            state.set_bashedit_layout(opt);
                            let display = state
                                .current_theme
                                .bashedit_layout
                                .as_deref()
                                .unwrap_or("[ default ]");
                            toast_rack.add(ToastNotification {
                                title: Some("Theme Editor".to_string()),
                                message: format!("BashEdit layout set to '{}'", display),
                                severity: ToastSeverity::Information,
                                timeout_secs: 2.0,
                            });
                        }
                        active_modal = ActiveModal::None;
                    }
                }
                ActiveModal::ThemeEditLayoutPicker(modal) => {
                    let chosen = match ev {
                        Event::Key(k) => modal.handle_key(k.code),
                        Event::Mouse(m) => modal.handle_mouse(m, area),
                        _ => None,
                    };
                    if let Some(res) = chosen {
                        if let Some(val) = res {
                            let opt = if val.is_empty() { None } else { Some(val) };
                            state.set_themeedit_layout(opt);
                            let display = state
                                .current_theme
                                .themeedit_layout
                                .as_deref()
                                .unwrap_or("[ default ]");
                            toast_rack.add(ToastNotification {
                                title: Some("Theme Editor".to_string()),
                                message: format!("ThemeEdit layout set to '{}'", display),
                                severity: ToastSeverity::Information,
                                timeout_secs: 2.0,
                            });
                        }
                        active_modal = ActiveModal::None;
                    }
                }
                ActiveModal::ModalLayoutPicker(kind, modal) => {
                    let kind = *kind;
                    let chosen = match ev {
                        Event::Key(k) => modal.handle_key(k.code),
                        Event::Mouse(m) => modal.handle_mouse(m, area),
                        _ => None,
                    };
                    if let Some(res) = chosen {
                        if let Some(val) = res {
                            let opt = if val.is_empty() { None } else { Some(val) };
                            state.set_modal_layout(kind, opt);
                            let display = state.get_modal_layout(kind).unwrap_or("[ default ]");
                            toast_rack.add(ToastNotification {
                                title: Some("Theme Editor".to_string()),
                                message: format!(
                                    "{} layout set to '{}'",
                                    kind.display_name(),
                                    display
                                ),
                                severity: ToastSeverity::Information,
                                timeout_secs: 2.0,
                            });
                        }
                        active_modal = ActiveModal::None;
                    }
                }
                ActiveModal::WidgetPluginRadio(pid, attr, modal) => {
                    let chosen = match ev {
                        Event::Key(k) => modal.handle_key(k.code),
                        Event::Mouse(m) => modal.handle_mouse(m, area),
                        _ => None,
                    };
                    if let Some(res) = chosen {
                        if let Some(val) = res {
                            let trimmed = val.trim().to_string();
                            state.set_widget_plugin_attr(
                                pid,
                                attr,
                                (!trimmed.is_empty()).then_some(trimmed),
                            );
                        }
                        active_modal = ActiveModal::None;
                    }
                }
                ActiveModal::WidgetPluginInput(pid, attr, modal) => {
                    let submitted = match ev {
                        Event::Key(k) => modal.handle_key_with_modifiers(k.code, k.modifiers),
                        Event::Mouse(m) => modal.handle_mouse(m, area),
                        _ => None,
                    };
                    if let Some(res) = submitted {
                        if let Some(val) = res {
                            let trimmed = val.trim().to_string();
                            if trimmed.is_empty() {
                                state.set_widget_plugin_attr(pid, attr, None);
                            } else if let Some(constraint) =
                                state.widget_plugin_var_constraint(pid, attr)
                            {
                                match constraint.validate(&trimmed) {
                                    Ok(canonical) => {
                                        state.set_widget_plugin_attr(pid, attr, Some(canonical));
                                    }
                                    Err(err_msg) => {
                                        let display_name =
                                            themeedit_cli::plugin_attr_display_label(attr);
                                        state.status_message =
                                            format!("Invalid '{display_name}': {err_msg}");
                                        toast_rack.add(ToastNotification {
                                            title: Some("Theme Editor".to_string()),
                                            message: format!(
                                                "Invalid '{display_name}' ('{trimmed}'): {err_msg}"
                                            ),
                                            severity: ToastSeverity::Warning,
                                            timeout_secs: 3.0,
                                        });
                                    }
                                }
                            } else {
                                state.set_widget_plugin_attr(pid, attr, Some(trimmed));
                            }
                        }
                        active_modal = ActiveModal::None;
                    }
                }
                ActiveModal::WidgetClockInput(cid, attr, modal) => match ev {
                    Event::Key(k) => {
                        if let Some(res) = modal.handle_key_with_modifiers(k.code, k.modifiers) {
                            if let Some(val) = res {
                                let trimmed = val.trim().to_string();
                                if attr.eq_ignore_ascii_case("timezone")
                                    && !trimmed.is_empty()
                                    && !bashmenu_core::is_valid_timezone(&trimmed)
                                {
                                    state.status_message = format!("Invalid timezone '{trimmed}'");
                                    toast_rack.add(ToastNotification {
                                        title: Some("Theme Editor".to_string()),
                                        message: format!(
                                            "Invalid timezone '{trimmed}' (try 'local', 'UTC', 'UTC-5', or 'America/New_York')"
                                        ),
                                        severity: ToastSeverity::Warning,
                                        timeout_secs: 3.0,
                                    });
                                } else {
                                    state.set_widget_clock_attr(
                                        cid,
                                        attr,
                                        (!trimmed.is_empty()).then_some(trimmed),
                                    );
                                }
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    Event::Mouse(m) => {
                        if let Some(res) = modal.handle_mouse(m, area) {
                            if let Some(val) = res {
                                let trimmed = val.trim().to_string();
                                if attr.eq_ignore_ascii_case("timezone")
                                    && !trimmed.is_empty()
                                    && !bashmenu_core::is_valid_timezone(&trimmed)
                                {
                                    state.status_message = format!("Invalid timezone '{trimmed}'");
                                    toast_rack.add(ToastNotification {
                                        title: Some("Theme Editor".to_string()),
                                        message: format!(
                                            "Invalid timezone '{trimmed}' (try 'local', 'UTC', 'UTC-5', or 'America/New_York')"
                                        ),
                                        severity: ToastSeverity::Warning,
                                        timeout_secs: 3.0,
                                    });
                                } else {
                                    state.set_widget_clock_attr(
                                        cid,
                                        attr,
                                        (!trimmed.is_empty()).then_some(trimmed),
                                    );
                                }
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    _ => {}
                },
                ActiveModal::IndicatorInput(modal) => match ev {
                    Event::Key(k) => {
                        if k.modifiers.contains(KeyModifiers::CONTROL)
                            && (k.code == KeyCode::Char('p') || k.code == KeyCode::Char('P'))
                        {
                            active_modal = ActiveModal::GlyphSearch(InputModal::new(
                                t!("common.dialogs.search_glyphs_title"),
                                t!("common.dialogs.search_glyphs_prompt"),
                                "",
                            ));
                            continue;
                        }
                        if let Some(res) = modal.handle_key_with_modifiers(k.code, k.modifiers) {
                            if let Some(val) = res {
                                state.set_indicator(val);
                                toast_rack.add(ToastNotification {
                                    title: Some("Theme Editor".to_string()),
                                    message: format!(
                                        "Indicator set to '{}'",
                                        state.current_theme.indicator.as_deref().unwrap_or("> ")
                                    ),
                                    severity: ToastSeverity::Information,
                                    timeout_secs: 2.0,
                                });
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    Event::Mouse(m) => {
                        if let Some(res) = modal.handle_mouse(m, area) {
                            if let Some(val) = res {
                                state.set_indicator(val);
                                toast_rack.add(ToastNotification {
                                    title: Some("Theme Editor".to_string()),
                                    message: format!(
                                        "Indicator set to '{}'",
                                        state.current_theme.indicator.as_deref().unwrap_or("> ")
                                    ),
                                    severity: ToastSeverity::Information,
                                    timeout_secs: 2.0,
                                });
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    _ => {}
                },
                ActiveModal::DefaultIconInput(modal) => match ev {
                    Event::Key(k) => {
                        if k.modifiers.contains(KeyModifiers::CONTROL)
                            && (k.code == KeyCode::Char('p') || k.code == KeyCode::Char('P'))
                        {
                            active_modal = ActiveModal::GlyphSearch(InputModal::new(
                                t!("common.dialogs.search_glyphs_title"),
                                t!("common.dialogs.search_glyphs_prompt"),
                                "",
                            ));
                            continue;
                        }
                        if let Some(res) = modal.handle_key_with_modifiers(k.code, k.modifiers) {
                            if let Some(val) = res {
                                state.set_default_icon(val);
                                toast_rack.add(ToastNotification {
                                    title: Some("Theme Editor".to_string()),
                                    message: format!(
                                        "Default icon set to '{}'",
                                        state.current_theme.resolved_default_icon()
                                    ),
                                    severity: ToastSeverity::Information,
                                    timeout_secs: 2.0,
                                });
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    Event::Mouse(m) => {
                        if let Some(res) = modal.handle_mouse(m, area) {
                            if let Some(val) = res {
                                state.set_default_icon(val);
                                toast_rack.add(ToastNotification {
                                    title: Some("Theme Editor".to_string()),
                                    message: format!(
                                        "Default icon set to '{}'",
                                        state.current_theme.resolved_default_icon()
                                    ),
                                    severity: ToastSeverity::Information,
                                    timeout_secs: 2.0,
                                });
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    _ => {}
                },
                ActiveModal::StatusGutterInput(modal) => match ev {
                    Event::Key(k) => {
                        if let Some(res) = modal.handle_key_with_modifiers(k.code, k.modifiers) {
                            if let Some(val) = res {
                                state.set_status_gutter(val);
                                toast_rack.add(ToastNotification {
                                    title: Some("Theme Editor".to_string()),
                                    message: state.status_message.clone(),
                                    severity: ToastSeverity::Information,
                                    timeout_secs: 2.0,
                                });
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    Event::Mouse(m) => {
                        if let Some(res) = modal.handle_mouse(m, area) {
                            if let Some(val) = res {
                                state.set_status_gutter(val);
                                toast_rack.add(ToastNotification {
                                    title: Some("Theme Editor".to_string()),
                                    message: state.status_message.clone(),
                                    severity: ToastSeverity::Information,
                                    timeout_secs: 2.0,
                                });
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    Event::Paste(text) => {
                        modal.paste(text.as_str());
                    }
                    _ => {}
                },
                ActiveModal::SaveAs(modal) => match ev {
                    Event::Key(k) => {
                        if let Some(res) = modal.handle_key_with_modifiers(k.code, k.modifiers) {
                            if let Some(new_name) = res {
                                let trimmed = new_name.trim();
                                if !trimmed.is_empty() {
                                    match state.save_as_theme(trimmed) {
                                        Ok(_) => {
                                            chrome_theme.sync_on_save(
                                                &state.current_name,
                                                &state.current_theme,
                                            );
                                            toast_rack.add(ToastNotification {
                                                title: Some(t!("themeedit.save_as_title")),
                                                message: t!("themeedit.theme_saved_as", theme => &state.current_name),
                                                severity: ToastSeverity::Information,
                                                timeout_secs: 2.0,
                                            });
                                        }
                                        Err(e) => {
                                            let err_str = e.to_string();
                                            toast_rack.add(ToastNotification {
                                                title: Some(t!("common.dialogs.error_title")),
                                                message: t!("themeedit.save_failed", err => &err_str),
                                                severity: ToastSeverity::Error,
                                                timeout_secs: 3.0,
                                            });
                                        }
                                    }
                                }
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    Event::Mouse(m) => {
                        if let Some(res) = modal.handle_mouse(m, area) {
                            if let Some(new_name) = res {
                                let trimmed = new_name.trim();
                                if !trimmed.is_empty() {
                                    match state.save_as_theme(trimmed) {
                                        Ok(_) => {
                                            chrome_theme.sync_on_save(
                                                &state.current_name,
                                                &state.current_theme,
                                            );
                                            toast_rack.add(ToastNotification {
                                                title: Some(t!("themeedit.save_as_title")),
                                                message: t!("themeedit.theme_saved_as", theme => &state.current_name),
                                                severity: ToastSeverity::Information,
                                                timeout_secs: 2.0,
                                            });
                                        }
                                        Err(e) => {
                                            let err_str = e.to_string();
                                            toast_rack.add(ToastNotification {
                                                title: Some(t!("common.dialogs.error_title")),
                                                message: t!("themeedit.save_failed", err => &err_str),
                                                severity: ToastSeverity::Error,
                                                timeout_secs: 3.0,
                                            });
                                        }
                                    }
                                }
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    _ => {}
                },
                ActiveModal::NewTheme(modal) => match ev {
                    Event::Key(k) => {
                        if let Some(res) = modal.handle_key_with_modifiers(k.code, k.modifiers) {
                            if let Some(new_name) = res {
                                let trimmed = new_name.trim();
                                if !trimmed.is_empty() {
                                    match state.create_theme(trimmed) {
                                        Ok(_) => {
                                            toast_rack.add(ToastNotification {
                                                title: Some(t!("themeedit.title")),
                                                message: t!("themeedit.theme_created", theme => &state.current_name),
                                                severity: ToastSeverity::Information,
                                                timeout_secs: 2.0,
                                            });
                                        }
                                        Err(e) => {
                                            toast_rack.add(ToastNotification {
                                                title: Some(t!("common.dialogs.error_title")),
                                                message: e,
                                                severity: ToastSeverity::Error,
                                                timeout_secs: 3.0,
                                            });
                                        }
                                    }
                                }
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    Event::Mouse(m) => {
                        if let Some(res) = modal.handle_mouse(m, area) {
                            if let Some(new_name) = res {
                                let trimmed = new_name.trim();
                                if !trimmed.is_empty() {
                                    match state.create_theme(trimmed) {
                                        Ok(_) => {
                                            toast_rack.add(ToastNotification {
                                                title: Some(t!("themeedit.title")),
                                                message: t!("themeedit.theme_created", theme => &state.current_name),
                                                severity: ToastSeverity::Information,
                                                timeout_secs: 2.0,
                                            });
                                        }
                                        Err(e) => {
                                            toast_rack.add(ToastNotification {
                                                title: Some(t!("common.dialogs.error_title")),
                                                message: e,
                                                severity: ToastSeverity::Error,
                                                timeout_secs: 3.0,
                                            });
                                        }
                                    }
                                }
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    _ => {}
                },
                ActiveModal::ConfirmDelete(modal) => match ev {
                    Event::Key(k) => {
                        if let Some(choice) = modal.handle_key(k.code) {
                            if choice.is_yes() {
                                let to_del = state.current_name.clone();
                                match state.delete_theme(&to_del) {
                                    Ok(_) => {
                                        toast_rack.add(ToastNotification {
                                            title: Some(t!("themeedit.title")),
                                            message: t!("themeedit.theme_deleted", theme => &to_del),
                                            severity: ToastSeverity::Information,
                                            timeout_secs: 2.0,
                                        });
                                    }
                                    Err(e) => {
                                        toast_rack.add(ToastNotification {
                                            title: Some(t!("common.dialogs.error_title")),
                                            message: e,
                                            severity: ToastSeverity::Error,
                                            timeout_secs: 3.0,
                                        });
                                    }
                                }
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    Event::Mouse(m) => {
                        if let Some(choice) = modal.handle_mouse(m, area) {
                            if choice.is_yes() {
                                let to_del = state.current_name.clone();
                                match state.delete_theme(&to_del) {
                                    Ok(_) => {
                                        toast_rack.add(ToastNotification {
                                            title: Some(t!("themeedit.title")),
                                            message: t!("themeedit.theme_deleted", theme => &to_del),
                                            severity: ToastSeverity::Information,
                                            timeout_secs: 2.0,
                                        });
                                    }
                                    Err(e) => {
                                        toast_rack.add(ToastNotification {
                                            title: Some(t!("common.dialogs.error_title")),
                                            message: e,
                                            severity: ToastSeverity::Error,
                                            timeout_secs: 3.0,
                                        });
                                    }
                                }
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    _ => {}
                },
                ActiveModal::ConfirmDerive(modal) => match ev {
                    Event::Key(k) => {
                        if let Some(choice) = modal.handle_key(k.code) {
                            if choice.is_yes() {
                                match state.derive_colors_from_wallpaper() {
                                    Ok(fname) => {
                                        toast_rack.add(ToastNotification {
                                            title: Some(t!("themeedit.derive_colors_title")),
                                            message: t!("themeedit.colors_derived", file => &fname),
                                            severity: ToastSeverity::Information,
                                            timeout_secs: 2.5,
                                        });
                                    }
                                    Err(err) => {
                                        toast_rack.add(ToastNotification {
                                            title: Some(t!("themeedit.derive_colors_title")),
                                            message: err,
                                            severity: ToastSeverity::Warning,
                                            timeout_secs: 3.0,
                                        });
                                    }
                                }
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    Event::Mouse(m) => {
                        if let Some(choice) = modal.handle_mouse(m, area) {
                            if choice.is_yes() {
                                match state.derive_colors_from_wallpaper() {
                                    Ok(fname) => {
                                        toast_rack.add(ToastNotification {
                                            title: Some(t!("themeedit.derive_colors_title")),
                                            message: t!("themeedit.colors_derived", file => &fname),
                                            severity: ToastSeverity::Information,
                                            timeout_secs: 2.5,
                                        });
                                    }
                                    Err(err) => {
                                        toast_rack.add(ToastNotification {
                                            title: Some(t!("themeedit.derive_colors_title")),
                                            message: err,
                                            severity: ToastSeverity::Warning,
                                            timeout_secs: 3.0,
                                        });
                                    }
                                }
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    _ => {}
                },
                ActiveModal::ConfirmExit(modal) => {
                    let choice = match ev {
                        Event::Key(k) => modal.handle_key(k.code),
                        Event::Mouse(m) => modal.handle_mouse(m, area),
                        _ => None,
                    };
                    if let Some(c) = choice {
                        match c {
                            bashmenu_tui::ConfirmChoice::Yes => {
                                if state.current_name.trim().is_empty() {
                                    active_modal = ActiveModal::SaveAs(InputModal::new(
                                        t!("themeedit.save_as_title"),
                                        t!("themeedit.save_as_prompt"),
                                        &state.name_input.as_string(),
                                    ));
                                } else {
                                    match state.save_to_disk() {
                                        Ok(_) => {
                                            chrome_theme.sync_on_save(
                                                &state.current_name,
                                                &state.current_theme,
                                            );
                                            break;
                                        }
                                        Err(e) => {
                                            toast_rack.add(ToastNotification {
                                                title: Some("Save Failed".to_string()),
                                                message: format!("Error saving theme: {}", e),
                                                severity: ToastSeverity::Error,
                                                timeout_secs: 4.0,
                                            });
                                            active_modal = ActiveModal::None;
                                        }
                                    }
                                }
                            }
                            bashmenu_tui::ConfirmChoice::No => break,
                            bashmenu_tui::ConfirmChoice::Cancel => {
                                active_modal = ActiveModal::None;
                            }
                        }
                    }
                }
                ActiveModal::BackgroundConfig(ref mut modal) => {
                    let action = match ev {
                        Event::Key(k) => modal.handle_key_with_modifiers(k.code, k.modifiers),
                        Event::Mouse(m) => modal.handle_mouse(m, area),
                        _ => BackgroundConfigAction::None,
                    };
                    match action {
                        BackgroundConfigAction::None => {}
                        BackgroundConfigAction::Browse => {
                            let existing_img = modal.build_config().image.unwrap_or_default();
                            let start_dir = if !existing_img.trim().is_empty() {
                                if let Some(resolved) =
                                    bashmenu_tui::resolve_wallpaper_path(&existing_img)
                                {
                                    if let Some(parent) = resolved.parent() {
                                        if parent.is_dir() {
                                            parent.to_path_buf()
                                        } else {
                                            default_wallpaper_dir()
                                        }
                                    } else {
                                        default_wallpaper_dir()
                                    }
                                } else {
                                    default_wallpaper_dir()
                                }
                            } else {
                                default_wallpaper_dir()
                            };
                            let file_picker = FilePickerModal::new(
                                t!("themeedit.choose_wallpaper_title"),
                                &start_dir,
                                false,
                            );
                            active_modal =
                                ActiveModal::BackgroundBrowse(Box::new(modal.clone()), file_picker);
                        }
                        BackgroundConfigAction::BrowseFallback => {
                            let cur_img = modal.fallback_image_input.as_string();
                            let start_dir = if !cur_img.trim().is_empty() {
                                if let Some(res) = bashmenu_tui::resolve_wallpaper_path(&cur_img) {
                                    if let Some(parent) = res.parent() {
                                        parent.to_path_buf()
                                    } else {
                                        default_wallpaper_dir()
                                    }
                                } else {
                                    default_wallpaper_dir()
                                }
                            } else {
                                default_wallpaper_dir()
                            };
                            let file_picker = FilePickerModal::new(
                                "Choose Fallback Wallpaper Image",
                                &start_dir,
                                false,
                            );
                            active_modal = ActiveModal::BackgroundBrowseFallback(
                                Box::new(modal.clone()),
                                file_picker,
                            );
                        }
                        BackgroundConfigAction::Apply(cfg) => {
                            state.set_wallpaper_config(Some(cfg));
                            toast_rack.add(ToastNotification {
                                title: Some("Theme Editor".to_string()),
                                message: "Wallpaper configured".to_string(),
                                severity: ToastSeverity::Information,
                                timeout_secs: 2.0,
                            });
                            active_modal = ActiveModal::None;
                        }
                        BackgroundConfigAction::Remove => {
                            state.set_wallpaper_config(None);
                            toast_rack.add(ToastNotification {
                                title: Some("Theme Editor".to_string()),
                                message: "Wallpaper removed".to_string(),
                                severity: ToastSeverity::Information,
                                timeout_secs: 2.0,
                            });
                            active_modal = ActiveModal::None;
                        }
                        BackgroundConfigAction::Cancel => {
                            active_modal = ActiveModal::None;
                        }
                    }
                }
                ActiveModal::BackgroundBrowse(ref mut bg_modal, ref mut file_picker) => {
                    let picked = match ev {
                        Event::Key(k) => file_picker.handle_key_with_modifiers(k.code, k.modifiers),
                        Event::Mouse(m) => file_picker.handle_mouse(m, area),
                        _ => None,
                    };
                    if let Some(res) = picked {
                        if let Some(path) = res {
                            if path.is_file() {
                                let rel_path = relativize_wallpaper_path(&path);
                                bg_modal.set_image_path(&rel_path);
                            }
                        }
                        active_modal = ActiveModal::BackgroundConfig(*bg_modal.clone());
                    }
                }
                ActiveModal::BackgroundBrowseFallback(ref mut bg_modal, ref mut file_picker) => {
                    let picked = match ev {
                        Event::Key(k) => file_picker.handle_key_with_modifiers(k.code, k.modifiers),
                        Event::Mouse(m) => file_picker.handle_mouse(m, area),
                        _ => None,
                    };
                    if let Some(res) = picked {
                        if let Some(path) = res {
                            if path.is_file() {
                                let rel_path = relativize_wallpaper_path(&path);
                                bg_modal.set_fallback_image_path(&rel_path);
                            }
                        }
                        active_modal = ActiveModal::BackgroundConfig(*bg_modal.clone());
                    }
                }
                ActiveModal::GlyphSearch(modal) => match ev {
                    Event::Key(k) => {
                        if let Some(res) = modal.handle_key_with_modifiers(k.code, k.modifiers) {
                            if let Some(term) = res {
                                let output_text = run_glyphs_search(&term);
                                active_modal = ActiveModal::Help(HelpModal::new(
                                    t!("themeedit.glyph_search_heading", term => &term),
                                    &output_text,
                                ));
                            } else {
                                active_modal = ActiveModal::None;
                            }
                        }
                    }
                    Event::Mouse(m) => {
                        if let Some(res) = modal.handle_mouse(m, area) {
                            if let Some(term) = res {
                                let output_text = run_glyphs_search(&term);
                                active_modal = ActiveModal::Help(HelpModal::new(
                                    t!("themeedit.glyph_search_heading", term => &term),
                                    &output_text,
                                ));
                            } else {
                                active_modal = ActiveModal::None;
                            }
                        }
                    }
                    _ => {}
                },
                ActiveModal::ThemePicker(modal) => {
                    let picked = match ev {
                        Event::Key(k) => modal.handle_key(k.code),
                        Event::Mouse(m) => modal.handle_mouse(m, area),
                        _ => None,
                    };
                    if let Some(res) = picked {
                        apply_theme_picker_result(res, &mut state, &mut toast_rack);
                        active_modal = ActiveModal::None;
                    }
                }
                ActiveModal::Help(modal) => match ev {
                    Event::Key(k) if modal.handle_key(k.code) => {
                        active_modal = ActiveModal::None;
                    }
                    Event::Mouse(m) if modal.handle_mouse(m, area) => {
                        active_modal = ActiveModal::None;
                    }
                    _ => {}
                },
                ActiveModal::None => {
                    match ev {
                        Event::Mouse(m) => {
                            if toast_rack.handle_mouse(m.column, m.row) {
                                continue;
                            }

                            if m.kind == MouseEventKind::ScrollUp {
                                if m.column >= left_area.x
                                    && m.column < left_area.x + left_area.width
                                {
                                    state.scroll_sidebar_up(3);
                                    need_redraw = true;
                                }
                                continue;
                            }
                            if m.kind == MouseEventKind::ScrollDown {
                                if m.column >= left_area.x
                                    && m.column < left_area.x + left_area.width
                                {
                                    let visible_rows =
                                        (left_area.height.saturating_sub(3)) as usize;
                                    state.scroll_sidebar_down(3, visible_rows);
                                    need_redraw = true;
                                }
                                continue;
                            }

                            if m.kind == MouseEventKind::Down(MouseButton::Left) {
                                // Universal close button [X]
                                if m.row == win_rect.y
                                    && win_rect.width > 5
                                    && m.column >= win_rect.x + win_rect.width - 5
                                    && m.column < win_rect.x + win_rect.width
                                {
                                    if state.is_modified {
                                        active_modal = ActiveModal::ConfirmExit(
                                            ConfirmModal::new(
                                                t!("common.dialogs.unsaved_changes_title"),
                                                t!("common.dialogs.unsaved_changes_msg"),
                                            )
                                            .with_default_cancel(),
                                        );
                                    } else {
                                        break;
                                    }
                                    continue;
                                }

                                // Click on Theme Name field
                                if m.row == left_area.y
                                    && m.column >= left_area.x
                                    && m.column < left_area.x + left_area.width
                                {
                                    is_editing_name = true;
                                    let theme_label_len = 7_u16;
                                    let input_box_x = left_area.x + theme_label_len;
                                    let input_box_w =
                                        (left_area.width.saturating_sub(theme_label_len)).max(8);
                                    let inner_w = (input_box_w.saturating_sub(4)) as usize;
                                    let scroll = state.name_input.scroll_for_width(inner_w);
                                    let click_inner =
                                        m.column.saturating_sub(input_box_x + 2) as usize;
                                    state.name_input.cursor =
                                        (scroll + click_inner).min(state.name_input.len());
                                    state.name_input.clear_selection();
                                    state.name_input.ensure_cursor_visible(inner_w);
                                    continue;
                                }

                                // If clicked elsewhere while editing name, commit rename
                                if is_editing_name {
                                    let new_name = state.name_input.as_string();
                                    if let Err(e) = state.rename_theme(&new_name) {
                                        toast_rack.add(ToastNotification {
                                            title: Some(t!("themeedit.title")),
                                            message: format!("Rename failed: {}", e),
                                            severity: ToastSeverity::Warning,
                                            timeout_secs: 3.0,
                                        });
                                    }
                                    is_editing_name = false;
                                }

                                // 1. Click on left token list
                                let visible_rows = (left_area.height.saturating_sub(3)) as usize;
                                if m.column >= left_area.x
                                    && m.column < left_area.x + left_area.width
                                    && m.row >= left_area.y + 3
                                    && m.row < left_area.y + 3 + visible_rows as u16
                                {
                                    let clicked_row_idx =
                                        state.scroll_offset + (m.row - (left_area.y + 3)) as usize;
                                    let rows = state.visible_rows();
                                    if let Some(&clicked_row) = rows.get(clicked_row_idx) {
                                        if matches!(clicked_row, TreeRow::Divider) {
                                            continue;
                                        }
                                        let was_selected = clicked_row_idx == state.selected_row;
                                        state.select_visible_row(clicked_row_idx);

                                        match clicked_row {
                                            TreeRow::Category(cat) => {
                                                state.toggle_category(cat);
                                                need_redraw = true;
                                            }
                                            TreeRow::TintGroup => {
                                                state.toggle_tinted_group();
                                                need_redraw = true;
                                            }
                                            TreeRow::ClockGroup(c_idx) => {
                                                state.toggle_clock_group(c_idx);
                                                need_redraw = true;
                                            }
                                            TreeRow::PluginGroup(p_idx) => {
                                                state.toggle_plugin_group(p_idx);
                                                need_redraw = true;
                                            }
                                            TreeRow::Divider => {}
                                            TreeRow::Token(t_idx) => {
                                                let token = state.tokens[t_idx].clone();
                                                toast_rack.add(ToastNotification {
                                                    title: Some("Theme Editor".to_string()),
                                                    message: format!("Selected: {}", token.label),
                                                    severity: ToastSeverity::Information,
                                                    timeout_secs: 1.5,
                                                });
                                                if matches!(token.kind, TokenKind::ToastChar)
                                                    || matches!(
                                                        &token.kind,
                                                        TokenKind::Color(ref k) if k.starts_with("toast_")
                                                    )
                                                {
                                                    state.preview_mode = PreviewMode::Toast;
                                                } else if matches!(
                                                    &token.kind,
                                                    TokenKind::Color(ref k)
                                                        if k == "shadow"
                                                            || k == "modal_yes_button"
                                                            || k == "modal_no_button"
                                                            || k == "modal_cancel_button"
                                                ) {
                                                    state.preview_mode = PreviewMode::Modals;
                                                }
                                                click_flash = sidebar_token_flash(
                                                    &token,
                                                    right_area,
                                                    state.preview_mode,
                                                    &preview_styles,
                                                );
                                                need_redraw = true;

                                                let rel_col = m.column.saturating_sub(left_area.x);
                                                let stepper_hit = if state.is_stepper_token(&token)
                                                {
                                                    let val_str =
                                                        state.get_token_value_display(&token);
                                                    let cursor = if was_selected {
                                                        "  ▶ "
                                                    } else {
                                                        "    "
                                                    };
                                                    tint_stepper_hit_bounds(
                                                        cursor,
                                                        &val_str,
                                                        left_area.width as usize,
                                                    )
                                                } else {
                                                    None
                                                };

                                                if let Some(bounds) = stepper_hit {
                                                    if rel_col >= bounds.minus_start
                                                        && rel_col < bounds.minus_end
                                                    {
                                                        adjust_tint_stepper_token(
                                                            &mut state, &token, -5,
                                                        );
                                                    } else if rel_col >= bounds.plus_start
                                                        && rel_col < bounds.plus_end
                                                    {
                                                        adjust_tint_stepper_token(
                                                            &mut state, &token, 5,
                                                        );
                                                    } else if was_selected || rel_col >= 24 {
                                                        open_selected_token_picker(
                                                            &mut state,
                                                            &mut active_modal,
                                                        );
                                                    }
                                                } else if was_selected
                                                    || m.column >= left_area.x + 24
                                                {
                                                    open_selected_token_picker(
                                                        &mut state,
                                                        &mut active_modal,
                                                    );
                                                }
                                            }
                                        }
                                    }
                                    continue;
                                }

                                // 2. Click on preview mode tab header -> switch directly to clicked tab
                                if let Some(clicked_mode) = resolve_clicked_preview_tab(
                                    m.column,
                                    m.row,
                                    right_area,
                                    state.preview_mode,
                                ) {
                                    state.preview_mode = clicked_mode;
                                    need_redraw = true;
                                    continue;
                                }

                                // 3. Click on preview pane to focus clicked element and trigger haptic flash
                                if m.column >= right_area.x
                                    && m.column < right_area.x + right_area.width
                                    && m.row >= right_area.y
                                    && m.row < right_area.y + right_area.height
                                {
                                    let click_layouts =
                                        resolve_preview_layouts(&state, cfg.as_ref());
                                    if state.preview_mode == PreviewMode::Menu {
                                        if let Some(hit) = hit_test_menu_preview_ex(
                                            m.column,
                                            m.row,
                                            right_area,
                                            &preview_styles,
                                            &click_layouts.menu,
                                        ) {
                                            match hit {
                                                MenuPreviewHit::Tint(
                                                    tint_id,
                                                    fy,
                                                    fx_start,
                                                    fx_end,
                                                ) => {
                                                    let color_str = extract_preview_color_at(
                                                        &preview_buffer,
                                                        m.column,
                                                        m.row,
                                                        &preview_styles,
                                                    );
                                                    state.select_tint_id(&tint_id);
                                                    toast_rack.add(ToastNotification {
                                                        title: Some("Theme Editor".to_string()),
                                                        message: format!(
                                                            "Selected: Tinted -> {}\nColor Clicked: {}",
                                                            tint_id, color_str
                                                        ),
                                                        severity: ToastSeverity::Information,
                                                        timeout_secs: 1.5,
                                                    });
                                                    click_flash = Some((
                                                        std::time::Instant::now(),
                                                        vec![(fy, fx_start, fx_end)],
                                                    ));
                                                    need_redraw = true;
                                                    continue;
                                                }
                                                MenuPreviewHit::ClockWidget(
                                                    cid,
                                                    _,
                                                    fy,
                                                    fx_start,
                                                    fx_end,
                                                ) => {
                                                    state.select_widget_clock(&cid);
                                                    toast_rack.add(ToastNotification {
                                                        title: Some("Theme Editor".to_string()),
                                                        message: format!(
                                                            "Selected: Widgets -> {}",
                                                            cid
                                                        ),
                                                        severity: ToastSeverity::Information,
                                                        timeout_secs: 1.5,
                                                    });
                                                    click_flash = Some((
                                                        std::time::Instant::now(),
                                                        vec![(fy, fx_start, fx_end)],
                                                    ));
                                                    need_redraw = true;
                                                    continue;
                                                }
                                                MenuPreviewHit::PluginWidget(
                                                    pid,
                                                    fy,
                                                    fx_start,
                                                    fx_end,
                                                ) => {
                                                    state.select_widget_plugin(&pid);
                                                    toast_rack.add(ToastNotification {
                                                        title: Some("Theme Editor".to_string()),
                                                        message: format!(
                                                            "Selected: Widgets -> {}",
                                                            pid
                                                        ),
                                                        severity: ToastSeverity::Information,
                                                        timeout_secs: 1.5,
                                                    });
                                                    click_flash = Some((
                                                        std::time::Instant::now(),
                                                        vec![(fy, fx_start, fx_end)],
                                                    ));
                                                    need_redraw = true;
                                                    continue;
                                                }
                                                MenuPreviewHit::Token(
                                                    key,
                                                    fy,
                                                    fx_start,
                                                    fx_end,
                                                ) => {
                                                    let color_str = extract_preview_color_at(
                                                        &preview_buffer,
                                                        m.column,
                                                        m.row,
                                                        &preview_styles,
                                                    );
                                                    let label = if state.select_token_by_key(key) {
                                                        state.tokens[state.selected_idx]
                                                            .label
                                                            .clone()
                                                    } else {
                                                        key.to_string()
                                                    };
                                                    toast_rack.add(ToastNotification {
                                                        title: Some("Theme Editor".to_string()),
                                                        message: format!(
                                                            "Selected: {}\nColor Clicked: {}",
                                                            label, color_str
                                                        ),
                                                        severity: ToastSeverity::Information,
                                                        timeout_secs: 1.5,
                                                    });
                                                    click_flash = Some((
                                                        std::time::Instant::now(),
                                                        vec![(fy, fx_start, fx_end)],
                                                    ));
                                                    need_redraw = true;
                                                    continue;
                                                }
                                            }
                                        }
                                    } else if let Some((key, fy, fx_start, fx_end)) =
                                        hit_test_preview_with_layouts(
                                            m.column,
                                            m.row,
                                            right_area,
                                            state.preview_mode,
                                            &preview_styles,
                                            &click_layouts,
                                        )
                                    {
                                        let color_str = extract_preview_color_at(
                                            &preview_buffer,
                                            m.column,
                                            m.row,
                                            &preview_styles,
                                        );
                                        let label = if state.select_token_by_key(key) {
                                            state.tokens[state.selected_idx].label.clone()
                                        } else {
                                            key.to_string()
                                        };
                                        toast_rack.add(ToastNotification {
                                            title: Some("Theme Editor".to_string()),
                                            message: format!(
                                                "Selected: {}\nColor Clicked: {}",
                                                label, color_str
                                            ),
                                            severity: ToastSeverity::Information,
                                            timeout_secs: 1.5,
                                        });
                                        click_flash = Some((
                                            std::time::Instant::now(),
                                            vec![(fy, fx_start, fx_end)],
                                        ));
                                        need_redraw = true;
                                    }
                                    continue;
                                }

                                // 4. Click on bottom gutter bar items
                                if let Some(f_rect) = geom.footer_rect {
                                    if m.row >= f_rect.y
                                        && m.row < f_rect.y + f_rect.height
                                        && m.column >= f_rect.x
                                        && m.column < f_rect.x + f_rect.width
                                    {
                                        let rel_col = (m.column - f_rect.x) as usize;
                                        let f_avail_w = f_rect.width as usize;
                                        let (_, ranges) = bashmenu_tui::spread_gutter_line_layout(
                                            &bottom_items_str,
                                            f_avail_w,
                                        );
                                        if let Some(idx) = ranges
                                            .iter()
                                            .position(|&(s, e)| rel_col >= s && rel_col < e)
                                        {
                                            if let Some(item_str) = bottom_items_str.get(idx) {
                                                if item_str.contains("[F1]") {
                                                    if !bashmenu_tui::open_tool_doc_in_bmpager(
                                                        &mut guard,
                                                        "themeedit.md",
                                                        cfg.as_ref().map(|c| c.theme.as_str()),
                                                    ) {
                                                        let doc =
                                                            bashmenu_core::load_tool_doc_markdown(
                                                                "themeedit.md",
                                                            );
                                                        active_modal =
                                                            ActiveModal::Help(HelpModal::new(
                                                                "ThemeEdit Documentation",
                                                                &doc,
                                                            ));
                                                    }
                                                    need_redraw = true;
                                                    continue;
                                                } else if item_str.contains("[F2]") {
                                                    // [F2] Themes
                                                    active_modal = ActiveModal::ThemePicker(
                                                        open_theme_picker(&state),
                                                    );
                                                    continue;
                                                } else if item_str.contains("[F5]") {
                                                    // [F5] Derive
                                                    trigger_derive_colors(
                                                        &state,
                                                        &mut active_modal,
                                                        &mut toast_rack,
                                                    );
                                                    continue;
                                                } else if item_str.contains("[Ctrl+P]") {
                                                    active_modal =
                                                        ActiveModal::GlyphSearch(InputModal::new(
                                                            t!("common.dialogs.search_glyphs_title"),
                                                            t!(
                                                                "common.dialogs.search_glyphs_prompt"
                                                            ),
                                                            "",
                                                        ));
                                                    continue;
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                            if m.kind == MouseEventKind::Down(MouseButton::Right) {
                                // Color Dropper: right-click in preview pane samples pixel color and assigns it to selected token
                                if m.column >= right_area.x
                                    && m.column < right_area.x + right_area.width
                                    && m.row >= right_area.y
                                    && m.row < right_area.y + right_area.height
                                {
                                    let sampled_color = extract_preview_cell_color(
                                        &preview_buffer,
                                        m.column,
                                        m.row,
                                        &preview_styles,
                                    );
                                    let color_str = format_color_code(sampled_color);
                                    let clipboard_val = match sampled_color {
                                        Color::Indexed(code) => format!("{}", code),
                                        Color::Rgb(r, g, b) => {
                                            format!("#{r:02x}{g:02x}{b:02x}")
                                        }
                                        _ => {
                                            let (r, g, b) =
                                                bashmenu_tui::color_to_rgb(sampled_color);
                                            format!("#{r:02x}{g:02x}{b:02x}")
                                        }
                                    };
                                    bashmenu_tui::set_clipboard_text(&clipboard_val);

                                    let token = state.current_selected_token().cloned();
                                    if let Some(tok) = token {
                                        if let TokenKind::Color(ref key) = tok.kind {
                                            state.set_color_token_value(key, sampled_color);
                                            toast_rack.add(ToastNotification {
                                                title: Some("Color Dropper".to_string()),
                                                message: format!(
                                                    "Sampled: {}\nAssigned to: {}",
                                                    color_str, tok.label
                                                ),
                                                severity: ToastSeverity::Information,
                                                timeout_secs: 1.5,
                                            });
                                        } else if let TokenKind::TintColor(ref id) = tok.kind {
                                            state.set_tint_color(id, sampled_color);
                                            toast_rack.add(ToastNotification {
                                                title: Some("Color Dropper".to_string()),
                                                message: format!(
                                                    "Sampled: {}\nAssigned to: {}",
                                                    color_str, tok.label
                                                ),
                                                severity: ToastSeverity::Information,
                                                timeout_secs: 1.5,
                                            });
                                        } else if matches!(
                                            tok.kind,
                                            TokenKind::GradientStart | TokenKind::GradientEnd
                                        ) {
                                            let (r, g, b) =
                                                bashmenu_tui::color_to_rgb(sampled_color);
                                            state.set_gradient_color(
                                                matches!(tok.kind, TokenKind::GradientStart),
                                                format!("#{r:02x}{g:02x}{b:02x}"),
                                            );
                                            toast_rack.add(ToastNotification {
                                                title: Some("Color Dropper".to_string()),
                                                message: format!(
                                                    "Sampled: {}\nAssigned to: {}",
                                                    color_str, tok.label
                                                ),
                                                severity: ToastSeverity::Information,
                                                timeout_secs: 1.5,
                                            });
                                        } else {
                                            toast_rack.add(ToastNotification {
                                                title: Some("Color Dropper".to_string()),
                                                message: format!(
                                                    "Sampled: {}\n'{}' is not a color setting",
                                                    color_str, tok.label
                                                ),
                                                severity: ToastSeverity::Information,
                                                timeout_secs: 1.5,
                                            });
                                        }
                                    }
                                    click_flash = Some((
                                        std::time::Instant::now(),
                                        vec![(m.row, m.column, m.column + 1)],
                                    ));
                                    need_redraw = true;
                                    continue;
                                }
                            }
                        }
                        Event::Key(k) => {
                            if is_editing_name {
                                // Allow Ctrl+S / Ctrl+Q / Ctrl+C to exit name editing and run normally
                                if k.modifiers.contains(KeyModifiers::CONTROL)
                                    && matches!(k.code, KeyCode::Char('s' | 'q' | 'c'))
                                {
                                    let new_name = state.name_input.as_string();
                                    if state.is_builtin_default()
                                        || state.rename_theme(&new_name).is_err()
                                    {
                                        state.name_input.set_text(&state.current_name);
                                    }
                                    is_editing_name = false;
                                } else {
                                    match k.code {
                                        KeyCode::F(2) => {
                                            // F2 opens theme picker even while focused on title input
                                            let new_name = state.name_input.as_string();
                                            if state.is_builtin_default()
                                                || state.rename_theme(&new_name).is_err()
                                            {
                                                state.name_input.set_text(&state.current_name);
                                            }
                                            is_editing_name = false;
                                            active_modal =
                                                ActiveModal::ThemePicker(open_theme_picker(&state));
                                            continue;
                                        }
                                        KeyCode::Enter => {
                                            let new_name = state.name_input.as_string();
                                            match state.rename_theme(&new_name) {
                                                Ok(_) => {
                                                    is_editing_name = false;
                                                    toast_rack.add(ToastNotification {
                                                        title: Some("Theme Editor".to_string()),
                                                        message: format!(
                                                            "Renamed theme to '{}'",
                                                            state.current_name
                                                        ),
                                                        severity: ToastSeverity::Information,
                                                        timeout_secs: 2.0,
                                                    });
                                                }
                                                Err(err) => {
                                                    // Always release focus and restore valid name so
                                                    // the user is never trapped in the title input.
                                                    state.name_input.set_text(&state.current_name);
                                                    is_editing_name = false;
                                                    toast_rack.add(ToastNotification {
                                                        title: Some("Rename Error".to_string()),
                                                        message: err,
                                                        severity: ToastSeverity::Error,
                                                        timeout_secs: 3.0,
                                                    });
                                                }
                                            }
                                            continue;
                                        }
                                        KeyCode::Esc => {
                                            state.name_input.set_text(&state.current_name);
                                            is_editing_name = false;
                                            continue;
                                        }
                                        KeyCode::Tab => {
                                            // Tab consistently cycles preview pane tabs
                                            let new_name = state.name_input.as_string();
                                            if state.is_builtin_default()
                                                || state.rename_theme(&new_name).is_err()
                                            {
                                                state.name_input.set_text(&state.current_name);
                                            }
                                            is_editing_name = false;
                                            state.preview_mode = state.preview_mode.next();
                                            continue;
                                        }
                                        KeyCode::BackTab => {
                                            let new_name = state.name_input.as_string();
                                            if state.is_builtin_default()
                                                || state.rename_theme(&new_name).is_err()
                                            {
                                                state.name_input.set_text(&state.current_name);
                                            }
                                            is_editing_name = false;
                                            state.preview_mode = state.preview_mode.prev();
                                            continue;
                                        }
                                        KeyCode::Down => {
                                            let new_name = state.name_input.as_string();
                                            if state.is_builtin_default()
                                                || state.rename_theme(&new_name).is_err()
                                            {
                                                state.name_input.set_text(&state.current_name);
                                            }
                                            is_editing_name = false;
                                            continue;
                                        }
                                        _ => {
                                            state
                                                .name_input
                                                .handle_key_with_modifiers(k.code, k.modifiers);
                                            continue;
                                        }
                                    }
                                }
                            }

                            // Invariant: Ctrl+S saves directly whenever theme_name is set; only untitled diverts to Save As
                            if is_save_as_shortcut(k.code, k.modifiers) {
                                // Ctrl+Shift+S opens Save As dialog
                                let prefill = if state.is_builtin_default() {
                                    ""
                                } else {
                                    state.current_name.as_str()
                                };
                                active_modal = ActiveModal::SaveAs(InputModal::new(
                                    t!("themeedit.save_as_title"),
                                    t!("themeedit.new_theme_prompt"),
                                    prefill,
                                ));
                                continue;
                            }
                            if k.modifiers.contains(KeyModifiers::CONTROL) {
                                match k.code {
                                    KeyCode::Char('g') | KeyCode::Char('G') => {
                                        if has_hidden && area.height >= 12 {
                                            footer_hover.toggle_expanded();
                                        } else if footer_hover.is_expanded() {
                                            footer_hover.reset();
                                        }
                                        continue;
                                    }
                                    KeyCode::Char('s') => {
                                        if state.current_name.is_empty()
                                            || state.current_name == "untitled"
                                            || state.is_builtin_default()
                                        {
                                            let prefill = if state.is_builtin_default() {
                                                ""
                                            } else {
                                                state.current_name.as_str()
                                            };
                                            active_modal = ActiveModal::SaveAs(InputModal::new(
                                                t!("themeedit.save_as_title"),
                                                t!("themeedit.save_as_prompt"),
                                                prefill,
                                            ));
                                        } else {
                                            match state.save_to_disk() {
                                                Ok(_) => {
                                                    chrome_theme.sync_on_save(
                                                        &state.current_name,
                                                        &state.current_theme,
                                                    );
                                                    toast_rack.add(ToastNotification {
                                                        title: Some("Save Theme".to_string()),
                                                        message: format!(
                                                            "Saved theme '{}' to disk",
                                                            state.current_name
                                                        ),
                                                        severity: ToastSeverity::Information,
                                                        timeout_secs: 2.0,
                                                    });
                                                }
                                                Err(e) => {
                                                    toast_rack.add(ToastNotification {
                                                        title: Some("Error".to_string()),
                                                        message: format!(
                                                            "Failed to save theme: {}",
                                                            e
                                                        ),
                                                        severity: ToastSeverity::Error,
                                                        timeout_secs: 3.0,
                                                    });
                                                }
                                            }
                                        }
                                        continue;
                                    }
                                    KeyCode::Char('n') => {
                                        // Ctrl+N creates new theme with base monochrome theme
                                        active_modal = ActiveModal::NewTheme(InputModal::new(
                                            t!("themeedit.new_theme_title"),
                                            t!("themeedit.new_theme_prompt"),
                                            "",
                                        ));
                                        continue;
                                    }
                                    KeyCode::Char('r') => {
                                        // Ctrl+R renames theme (or opens Save As for built-in [ default ])
                                        if state.is_builtin_default() {
                                            active_modal = ActiveModal::SaveAs(InputModal::new(
                                                t!("themeedit.save_as_title"),
                                                t!("themeedit.save_as_prompt"),
                                                "",
                                            ));
                                            continue;
                                        }
                                        is_editing_name = true;
                                        state.name_input.set_text(&state.current_name);
                                        state.name_input.select_all();
                                        toast_rack.add(ToastNotification {
                                            title: Some("Theme Editor".to_string()),
                                            message:
                                                "Editing theme name (Enter to apply, Esc to cancel)"
                                                    .to_string(),
                                            severity: ToastSeverity::Information,
                                            timeout_secs: 1.5,
                                        });
                                        continue;
                                    }
                                    KeyCode::Char('p') | KeyCode::Char('P') => {
                                        // Ctrl+P opens Nerd Font / Emoji glyph search tool
                                        active_modal = ActiveModal::GlyphSearch(InputModal::new(
                                            t!("common.dialogs.search_glyphs_title"),
                                            t!("common.dialogs.search_glyphs_prompt"),
                                            "",
                                        ));
                                        continue;
                                    }
                                    _ => {}
                                }
                            }

                            match k.code {
                                KeyCode::F(1) => {
                                    // F1 opens ThemeEdit Markdown documentation in bmpager
                                    if !bashmenu_tui::open_tool_doc_in_bmpager(
                                        &mut guard,
                                        "themeedit.md",
                                        cfg.as_ref().map(|c| c.theme.as_str()),
                                    ) {
                                        let doc =
                                            bashmenu_core::load_tool_doc_markdown("themeedit.md");
                                        active_modal = ActiveModal::Help(HelpModal::new(
                                            "ThemeEdit Documentation",
                                            &doc,
                                        ));
                                    }
                                    need_redraw = true;
                                }
                                KeyCode::F(2) => {
                                    // F2 opens interactive theme selector modal
                                    active_modal =
                                        ActiveModal::ThemePicker(open_theme_picker(&state));
                                }
                                KeyCode::F(5) => {
                                    // F5 confirms auto-derivation of theme colors from wallpaper
                                    trigger_derive_colors(
                                        &state,
                                        &mut active_modal,
                                        &mut toast_rack,
                                    );
                                }
                                KeyCode::F(6) => {
                                    // F6 creates new theme
                                    active_modal = ActiveModal::NewTheme(InputModal::new(
                                        t!("themeedit.new_theme_title"),
                                        t!("themeedit.new_theme_prompt"),
                                        "",
                                    ));
                                }
                                KeyCode::F(7) => {
                                    // F7 renames theme (or opens Save As for built-in [ default ])
                                    if state.is_builtin_default() {
                                        active_modal = ActiveModal::SaveAs(InputModal::new(
                                            t!("themeedit.save_as_title"),
                                            t!("themeedit.save_as_prompt"),
                                            "",
                                        ));
                                    } else {
                                        is_editing_name = true;
                                        state.name_input.set_text(&state.current_name);
                                        state.name_input.select_all();
                                        toast_rack.add(ToastNotification {
                                            title: Some("Theme Editor".to_string()),
                                            message:
                                                "Editing theme name (Enter to apply, Esc to cancel)"
                                                    .to_string(),
                                            severity: ToastSeverity::Information,
                                            timeout_secs: 1.5,
                                        });
                                    }
                                }
                                KeyCode::F(8) => {
                                    // F8 deletes current theme with confirmation (built-in [ default ] cannot be deleted)
                                    if state.is_builtin_default() {
                                        toast_rack.add(ToastNotification {
                                            title: Some(t!("themeedit.title")),
                                            message:
                                                "Cannot delete the built-in '[ default ]' theme"
                                                    .to_string(),
                                            severity: ToastSeverity::Warning,
                                            timeout_secs: 2.5,
                                        });
                                    } else {
                                        active_modal =
                                            ActiveModal::ConfirmDelete(ConfirmModal::new(
                                                t!("themeedit.delete_theme_title"),
                                                t!(
                                                    "themeedit.delete_theme_confirm",
                                                    theme => &state.current_name
                                                ),
                                            ));
                                    }
                                }
                                KeyCode::Char('[') => {
                                    state.cycle_theme(false);
                                    toast_rack.add(ToastNotification {
                                        title: Some(t!("bashmenu.theme_picker_title")),
                                        message: t!("themeedit.theme_switched", theme => &state.current_name),
                                        severity: ToastSeverity::Information,
                                        timeout_secs: 1.5,
                                    });
                                }
                                KeyCode::Char(']') => {
                                    state.cycle_theme(true);
                                    toast_rack.add(ToastNotification {
                                        title: Some(t!("bashmenu.theme_picker_title")),
                                        message: t!("themeedit.theme_switched", theme => &state.current_name),
                                        severity: ToastSeverity::Information,
                                        timeout_secs: 1.5,
                                    });
                                }
                                KeyCode::Tab | KeyCode::Char('p') | KeyCode::Char('P') => {
                                    state.preview_mode = state.preview_mode.next();
                                }
                                KeyCode::BackTab => {
                                    state.preview_mode = state.preview_mode.prev();
                                }
                                KeyCode::Char('1') => {
                                    state.preview_mode = PreviewMode::Menu;
                                }
                                KeyCode::Char('2') => {
                                    state.preview_mode = PreviewMode::TextEditor;
                                }
                                KeyCode::Char('3') => {
                                    state.preview_mode = PreviewMode::Modals;
                                }
                                KeyCode::Char('4') => {
                                    state.preview_mode = PreviewMode::MenuEditor;
                                }
                                KeyCode::Char('5') => {
                                    state.preview_mode = PreviewMode::Toast;
                                }
                                KeyCode::Left | KeyCode::Char('h') => {
                                    if state.handle_left_key() {
                                        need_redraw = true;
                                    }
                                }
                                KeyCode::Right | KeyCode::Char('l') => {
                                    if state.handle_right_key() {
                                        need_redraw = true;
                                    }
                                }
                                KeyCode::Up | KeyCode::Char('k') => {
                                    if state.selected_row == 0 {
                                        is_editing_name = true;
                                        state.name_input.select_all();
                                    } else {
                                        state.move_selected_row(-1);
                                        if let Some(TreeRow::Token(t_idx)) =
                                            state.visible_rows().get(state.selected_row).copied()
                                        {
                                            click_flash = sidebar_token_flash(
                                                &state.tokens[t_idx],
                                                right_area,
                                                state.preview_mode,
                                                &preview_styles,
                                            );
                                        }
                                    }
                                }
                                KeyCode::Down | KeyCode::Char('j') => {
                                    let total_rows = state.visible_rows().len();
                                    if state.selected_row + 1 < total_rows {
                                        state.move_selected_row(1);
                                        if let Some(TreeRow::Token(t_idx)) =
                                            state.visible_rows().get(state.selected_row).copied()
                                        {
                                            click_flash = sidebar_token_flash(
                                                &state.tokens[t_idx],
                                                right_area,
                                                state.preview_mode,
                                                &preview_styles,
                                            );
                                        }
                                    }
                                }
                                KeyCode::PageUp => {
                                    state.move_selected_row(-5);
                                    if let Some(TreeRow::Token(t_idx)) =
                                        state.visible_rows().get(state.selected_row).copied()
                                    {
                                        click_flash = sidebar_token_flash(
                                            &state.tokens[t_idx],
                                            right_area,
                                            state.preview_mode,
                                            &preview_styles,
                                        );
                                    }
                                }
                                KeyCode::PageDown => {
                                    state.move_selected_row(5);
                                    if let Some(TreeRow::Token(t_idx)) =
                                        state.visible_rows().get(state.selected_row).copied()
                                    {
                                        click_flash = sidebar_token_flash(
                                            &state.tokens[t_idx],
                                            right_area,
                                            state.preview_mode,
                                            &preview_styles,
                                        );
                                    }
                                }
                                KeyCode::Home => {
                                    state.select_visible_row(0);
                                    if let Some(TreeRow::Token(t_idx)) =
                                        state.visible_rows().get(state.selected_row).copied()
                                    {
                                        click_flash = sidebar_token_flash(
                                            &state.tokens[t_idx],
                                            right_area,
                                            state.preview_mode,
                                            &preview_styles,
                                        );
                                    }
                                }
                                KeyCode::End => {
                                    let max_row = state.visible_rows().len().saturating_sub(1);
                                    state.select_visible_row(max_row);
                                    if let Some(TreeRow::Token(t_idx)) =
                                        state.visible_rows().get(state.selected_row).copied()
                                    {
                                        click_flash = sidebar_token_flash(
                                            &state.tokens[t_idx],
                                            right_area,
                                            state.preview_mode,
                                            &preview_styles,
                                        );
                                    }
                                }
                                KeyCode::F(4) | KeyCode::Char('b') => {
                                    let wp_cfg = state.current_theme.wallpaper_config();
                                    let focus = state
                                        .current_selected_token()
                                        .map(|t| match t.kind {
                                            TokenKind::WallpaperImage => BackgroundFocus::Image,
                                            TokenKind::WallpaperOpacity => BackgroundFocus::Opacity,
                                            TokenKind::WallpaperScaling => BackgroundFocus::Scaling,
                                            TokenKind::WallpaperMode => BackgroundFocus::Mode,
                                            TokenKind::WallpaperClustering => {
                                                BackgroundFocus::Clustering
                                            }
                                            TokenKind::WallpaperQuantization => {
                                                BackgroundFocus::Quantization
                                            }
                                            TokenKind::WallpaperFallback => {
                                                BackgroundFocus::FallbackMode
                                            }
                                            _ => BackgroundFocus::Image,
                                        })
                                        .unwrap_or(BackgroundFocus::Image);
                                    active_modal = ActiveModal::BackgroundConfig(
                                        BackgroundConfigModal::new(wp_cfg.as_ref())
                                            .with_focus(focus),
                                    );
                                }
                                KeyCode::Delete => {
                                    if let Some(msg) = state.reset_selected_token_to_default() {
                                        toast_rack.add(ToastNotification {
                                            title: Some("Theme Editor".to_string()),
                                            message: msg,
                                            severity: ToastSeverity::Information,
                                            timeout_secs: 2.0,
                                        });
                                    }
                                }
                                KeyCode::Backspace => {
                                    if state.current_selected_token().is_some_and(|tok| {
                                        matches!(
                                            tok.kind,
                                            TokenKind::WallpaperRenderer | TokenKind::StatusGutter
                                        )
                                    }) {
                                        if let Some(msg) = state.reset_selected_token_to_default() {
                                            toast_rack.add(ToastNotification {
                                                title: Some("Theme Editor".to_string()),
                                                message: msg,
                                                severity: ToastSeverity::Information,
                                                timeout_secs: 2.0,
                                            });
                                        }
                                    } else if state.current_selected_token().is_some_and(|tok| {
                                        matches!(
                                            tok.kind,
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
                                                | TokenKind::GradientStyle
                                        )
                                    }) {
                                        state.set_wallpaper_config(None);
                                        toast_rack.add(ToastNotification {
                                            title: Some("Theme Editor".to_string()),
                                            message: "Wallpaper removed".to_string(),
                                            severity: ToastSeverity::Information,
                                            timeout_secs: 2.0,
                                        });
                                    }
                                }
                                KeyCode::Char('+') | KeyCode::Char('=') => {
                                    if let Some(TreeRow::Token(t_idx)) =
                                        state.visible_rows().get(state.selected_row).copied()
                                    {
                                        let tok = state.tokens[t_idx].clone();
                                        adjust_tint_stepper_token(&mut state, &tok, 5);
                                    }
                                }
                                KeyCode::Char('-') | KeyCode::Char('_') => {
                                    if let Some(TreeRow::Token(t_idx)) =
                                        state.visible_rows().get(state.selected_row).copied()
                                    {
                                        let tok = state.tokens[t_idx].clone();
                                        adjust_tint_stepper_token(&mut state, &tok, -5);
                                    }
                                }
                                KeyCode::Enter | KeyCode::Char(' ') => {
                                    let rows = state.visible_rows();
                                    match rows.get(state.selected_row).copied() {
                                        Some(TreeRow::Category(cat)) => {
                                            state.toggle_category(cat);
                                        }
                                        Some(TreeRow::TintGroup) => {
                                            state.toggle_tinted_group();
                                        }
                                        Some(TreeRow::ClockGroup(c_idx)) => {
                                            state.toggle_clock_group(c_idx);
                                        }
                                        Some(TreeRow::PluginGroup(p_idx)) => {
                                            state.toggle_plugin_group(p_idx);
                                        }
                                        Some(TreeRow::Token(_)) => {
                                            open_selected_token_picker(
                                                &mut state,
                                                &mut active_modal,
                                            );
                                        }
                                        Some(TreeRow::Divider) | None => {}
                                    }
                                }
                                KeyCode::Esc | KeyCode::Char('q') => {
                                    if state.is_modified {
                                        active_modal = ActiveModal::ConfirmExit(
                                            ConfirmModal::new(
                                                t!("common.dialogs.unsaved_changes_title"),
                                                t!("common.dialogs.unsaved_changes_msg"),
                                            )
                                            .with_default_cancel(),
                                        );
                                    } else {
                                        break;
                                    }
                                }
                                _ => {}
                            }
                        }
                        _ => {}
                    }
                }
            }
        } else {
            if matches!(active_modal, ActiveModal::None)
                && footer_hover.check_hover_timeout(has_hidden && area.height >= 12)
            {
                need_redraw = true;
            }
            if let Some((flash_start, _)) = click_flash {
                if flash_start.elapsed() >= Duration::from_millis(200) {
                    click_flash = None;
                    need_redraw = true;
                }
            }
        }

        if last_marquee_tick.elapsed() >= marquee_interval {
            match &mut active_modal {
                ActiveModal::None => {
                    if marquee_tracker.tick() {
                        need_redraw = true;
                    }
                }
                ActiveModal::LayoutPicker(modal)
                | ActiveModal::NoteLayoutPicker(modal)
                | ActiveModal::MenuEditLayoutPicker(modal)
                | ActiveModal::ShortcutEditLayoutPicker(modal)
                | ActiveModal::BashEditLayoutPicker(modal)
                | ActiveModal::ThemeEditLayoutPicker(modal)
                | ActiveModal::ModalLayoutPicker(_, modal)
                | ActiveModal::WidgetPluginRadio(_, _, modal) => {
                    if modal.tick_marquee() {
                        need_redraw = true;
                    }
                }
                _ => {}
            }
            last_marquee_tick = std::time::Instant::now();
        }
    }

    Ok(())
}

fn adjust_tint_stepper_token(
    state: &mut ThemeEditorState,
    token: &themeedit_cli::TokenItem,
    delta: i16,
) -> bool {
    match &token.kind {
        TokenKind::TintOpacity(id) => {
            state.adjust_tint_opacity(id, delta);
            true
        }
        // `+`/`-` toggles the binary Full Pixel <-> ANSI switch.
        TokenKind::WallpaperRenderer => {
            state.toggle_wallpaper_renderer();
            true
        }
        TokenKind::WidgetPluginAttr { plugin_id, attr } if token.is_tint_opacity_stepper() => {
            state.adjust_widget_plugin_tint(plugin_id, attr, delta);
            true
        }
        TokenKind::WidgetPluginAttr { plugin_id, attr } => state
            .step_widget_plugin_constrained_attr(plugin_id, attr, if delta >= 0 { 1 } else { -1 }),
        _ => false,
    }
}

/// Opens the appropriate interactive picker modal for the currently selected theme token
/// (e.g., ColorGridModal for colors, AsciiGridModal for glyphs, or cycles toggle values).
fn open_selected_token_picker(state: &mut ThemeEditorState, active_modal: &mut ActiveModal) {
    let token = state
        .current_selected_token()
        .cloned()
        .unwrap_or_else(|| state.tokens[state.selected_idx].clone());
    match token.kind {
        TokenKind::Color(key) => {
            let initial_color = state.get_color_token_color(&key);
            let title = if key == "background" {
                "Pick Background Color"
            } else if key == "highlight_text" {
                "Pick Highlight Text Color"
            } else if key == "highlight" {
                "Pick Highlight Bar Color"
            } else if key == "title" {
                "Pick Title Color"
            } else if key == "window_close_button" {
                "Pick Window Close Button Color"
            } else if key == "footer" {
                "Pick Footer Color"
            } else if key == "shadow" {
                "Pick Shadow Color"
            } else if key == "modal_yes_button" {
                "Pick Modal Yes Button Color"
            } else if key == "modal_no_button" {
                "Pick Modal No Button Color"
            } else if key == "modal_cancel_button" {
                "Pick Modal Cancel Button Color"
            } else if key == "input_box" {
                "Pick Input Box Focused Background Color"
            } else if key == "input_box_text" {
                "Pick Input Box Focused Text Color"
            } else if key == "input_box_unfocused" {
                "Pick Input Box Unfocused Background Color"
            } else if key == "input_box_unfocused_text" {
                "Pick Input Box Unfocused Text Color"
            } else if key == "selected_tab" {
                "Pick Selected Tab Background Color"
            } else if key == "selected_tab_text" {
                "Pick Selected Tab Text Color"
            } else if key == "unselected_tab" {
                "Pick Unselected Tab Color"
            } else if key == "line_numbers" {
                "Pick Line Numbers Color"
            } else if key == "key_color" {
                "Pick Key Color"
            } else if key == "heading" {
                "Pick Heading 1 (MD) Color"
            } else if key == "heading_2" {
                "Pick Heading 2 (MD) Color"
            } else if key == "heading_3" {
                "Pick Heading 3 (MD) Color"
            } else {
                "Pick Theme Color"
            };
            let show_base_opt = state.preview_mode != PreviewMode::Menu
                && ThemeActivity::MainMenu
                    .supported_tokens()
                    .contains(&key.as_str());
            let mut picker = ColorPickerModal::new(title, initial_color)
                .with_apply_to_base_option(show_base_opt)
                .with_theme_palette(themeedit_cli::collect_theme_colors(&state.current_theme));
            if let Some((swatches_256, swatches_rgb)) =
                bashmenu_tui::extract_theme_background_swatches(&state.current_theme)
            {
                picker = picker.with_background_palette(swatches_256, swatches_rgb);
            }
            *active_modal = ActiveModal::ColorPicker(key, picker);
        }
        TokenKind::BackgroundType => {
            state.cycle_background_type();
        }
        TokenKind::WallpaperRenderer => {
            state.toggle_wallpaper_renderer();
        }
        TokenKind::WallpaperImage
        | TokenKind::WallpaperOpacity
        | TokenKind::WallpaperScaling
        | TokenKind::WallpaperMode
        | TokenKind::WallpaperClustering
        | TokenKind::WallpaperQuantization
        | TokenKind::WallpaperFallback => {
            let wp_cfg = state.current_theme.wallpaper_config();
            let focus = match token.kind {
                TokenKind::WallpaperImage => BackgroundFocus::Image,
                TokenKind::WallpaperOpacity => BackgroundFocus::Opacity,
                TokenKind::WallpaperScaling => BackgroundFocus::Scaling,
                TokenKind::WallpaperMode => BackgroundFocus::Mode,
                TokenKind::WallpaperClustering => BackgroundFocus::Clustering,
                TokenKind::WallpaperQuantization => BackgroundFocus::Quantization,
                TokenKind::WallpaperFallback => BackgroundFocus::FallbackMode,
                _ => BackgroundFocus::Image,
            };
            *active_modal = ActiveModal::BackgroundConfig(
                BackgroundConfigModal::new(wp_cfg.as_ref()).with_focus(focus),
            );
        }
        TokenKind::GradientStart => {
            let initial_color = state.get_gradient_color(true);
            let mut picker = ColorPickerModal::new("Pick Gradient Color 1", initial_color)
                .with_theme_palette(themeedit_cli::collect_theme_colors(&state.current_theme));
            if let Some((swatches_256, swatches_rgb)) =
                bashmenu_tui::extract_theme_background_swatches(&state.current_theme)
            {
                picker = picker.with_background_palette(swatches_256, swatches_rgb);
            }
            *active_modal = ActiveModal::GradientColorPicker(true, picker);
        }
        TokenKind::GradientEnd => {
            let initial_color = state.get_gradient_color(false);
            let mut picker = ColorPickerModal::new("Pick Gradient Color 2", initial_color)
                .with_theme_palette(themeedit_cli::collect_theme_colors(&state.current_theme));
            if let Some((swatches_256, swatches_rgb)) =
                bashmenu_tui::extract_theme_background_swatches(&state.current_theme)
            {
                picker = picker.with_background_palette(swatches_256, swatches_rgb);
            }
            *active_modal = ActiveModal::GradientColorPicker(false, picker);
        }
        TokenKind::GradientDirection => {
            state.cycle_gradient_direction();
        }
        TokenKind::GradientStyle => {
            state.cycle_gradient_style();
        }
        TokenKind::Border(key) => {
            *active_modal = ActiveModal::AsciiPicker(
                key,
                AsciiGridModal::new(t!("themeedit.border_char_title"), 196),
            );
        }
        TokenKind::Layout => {
            let layouts_base = match bashmenu_core::get_runtime_path_mode() {
                bashmenu_core::RuntimePathMode::Repo { dev_dir } => Some(dev_dir.join("defaults")),
                bashmenu_core::RuntimePathMode::Local { config_dir } => Some(config_dir),
                bashmenu_core::RuntimePathMode::NoConfig { .. } => None,
                bashmenu_core::RuntimePathMode::Standard => {
                    Some(bashmenu_core::get_user_config_dir())
                }
            };
            *active_modal = ActiveModal::LayoutPicker(build_layout_picker_modal(
                "Select Theme Layout",
                "Choose an HTML layout template for this theme:",
                state.current_theme.layout.as_deref(),
                layouts_base.as_deref(),
                None,
            ));
        }
        TokenKind::NoteLayout => {
            let layouts_base = bashmenu_tui::active_layouts_config_dir();
            *active_modal =
                ActiveModal::NoteLayoutPicker(bashmenu_tui::build_note_layout_picker_modal(
                    "Select Note Layout",
                    "Choose an HTML note layout template for this theme:",
                    state.current_theme.note_layout.as_deref(),
                    layouts_base.as_deref(),
                    None,
                ));
        }
        TokenKind::MenuEditLayout => {
            let layouts_base = bashmenu_tui::active_layouts_config_dir();
            *active_modal = ActiveModal::MenuEditLayoutPicker(
                bashmenu_tui::build_menuedit_layout_picker_modal(
                    "Select MenuEdit Layout",
                    "Choose an HTML layout template for menuedit:",
                    state.current_theme.menuedit_layout.as_deref(),
                    layouts_base.as_deref(),
                    None,
                ),
            );
        }
        TokenKind::ShortcutEditLayout => {
            let layouts_base = bashmenu_tui::active_layouts_config_dir();
            *active_modal = ActiveModal::ShortcutEditLayoutPicker(
                bashmenu_tui::build_shortcutedit_layout_picker_modal(
                    "Select ShortcutEdit Layout",
                    "Choose an HTML layout template for shortcutedit:",
                    state.current_theme.shortcutedit_layout.as_deref(),
                    layouts_base.as_deref(),
                    None,
                ),
            );
        }
        TokenKind::BashEditLayout => {
            let layouts_base = bashmenu_tui::active_layouts_config_dir();
            *active_modal = ActiveModal::BashEditLayoutPicker(
                bashmenu_tui::build_bashedit_layout_picker_modal(
                    "Select BashEdit Layout",
                    "Choose an HTML layout template for bashedit:",
                    state.current_theme.bashedit_layout.as_deref(),
                    layouts_base.as_deref(),
                    None,
                ),
            );
        }
        TokenKind::ThemeEditLayout => {
            let layouts_base = bashmenu_tui::active_layouts_config_dir();
            *active_modal = ActiveModal::ThemeEditLayoutPicker(
                bashmenu_tui::build_themeedit_layout_picker_modal(
                    "Select ThemeEdit Layout",
                    "Choose an HTML layout template for themeedit:",
                    state.current_theme.themeedit_layout.as_deref(),
                    layouts_base.as_deref(),
                    None,
                ),
            );
        }
        TokenKind::ModalLayout(kind) => {
            let layouts_base = bashmenu_tui::active_layouts_config_dir();
            *active_modal = ActiveModal::ModalLayoutPicker(
                kind,
                bashmenu_tui::build_modal_layout_picker_modal(
                    kind,
                    format!("Select {} Layout", kind.display_name()),
                    format!(
                        "Choose an HTML layout template for {}:",
                        kind.display_name()
                    ),
                    state.get_modal_layout(kind),
                    layouts_base.as_deref(),
                    None,
                ),
            );
        }
        TokenKind::Indicator => {
            let current_val = state.current_theme.indicator.as_deref().unwrap_or("> ");
            *active_modal = ActiveModal::IndicatorInput(InputModal::new(
                t!("themeedit.config_indicator_title"),
                t!("themeedit.config_indicator_prompt"),
                current_val,
            ));
        }
        TokenKind::DefaultIcon => {
            let current_val = state.current_theme.resolved_default_icon();
            *active_modal = ActiveModal::DefaultIconInput(InputModal::new(
                t!("themeedit.config_icon_title"),
                t!("themeedit.config_icon_prompt"),
                current_val,
            ));
        }
        TokenKind::StatusGutter => {
            let current_val = state
                .current_theme
                .status_gutter
                .as_deref()
                .unwrap_or(bashmenu_core::DEFAULT_STATUS_GUTTER);
            *active_modal = ActiveModal::StatusGutterInput(InputModal::new(
                "Configure Status Gutter",
                "Enter status gutter format (empty to hide, Delete/Backspace on token to reset to default):",
                current_val,
            ));
        }
        TokenKind::DisplayIndicators => {
            state.toggle_display_indicators();
        }
        TokenKind::DisplayIcons => {
            state.toggle_display_icons();
        }
        TokenKind::DisplayShortcuts => {
            state.toggle_display_shortcuts();
        }
        TokenKind::DisplayDividers => {
            state.toggle_display_dividers();
        }
        TokenKind::TintBorders => {
            state.toggle_tint_borders();
        }
        TokenKind::TintOpacity(id) => {
            state.cycle_tint_opacity(&id);
        }
        TokenKind::TintColor(id) => {
            let initial_color = state.get_tint_color_for(&id);
            let mut picker =
                ColorPickerModal::new(format!("Pick Tint Color ({id})"), initial_color)
                    .with_theme_palette(themeedit_cli::collect_theme_colors(&state.current_theme));
            if let Some((swatches_256, swatches_rgb)) =
                bashmenu_tui::extract_theme_background_swatches(&state.current_theme)
            {
                picker = picker.with_background_palette(swatches_256, swatches_rgb);
            }
            *active_modal = ActiveModal::TintColorPicker(id, picker);
        }
        TokenKind::TintBordersFor(id) => {
            state.cycle_tint_borders_for(&id);
        }
        TokenKind::WidgetClockAttr { clock_id, attr } => {
            if attr.eq_ignore_ascii_case("timezone") {
                let current_val = state
                    .widget_clock_override(&clock_id, &attr)
                    .or_else(|| state.widget_clock_layout_default(&clock_id, &attr))
                    .unwrap_or_else(|| "local".to_string());
                *active_modal = ActiveModal::WidgetClockInput(
                    clock_id.clone(),
                    attr,
                    InputModal::new(
                        format!("Clock '{clock_id}' Timezone"),
                        "Timezone (local, UTC, UTC-5, America/New_York):",
                        &current_val,
                    ),
                );
            } else if attr.eq_ignore_ascii_case("label") {
                let current_val = state
                    .widget_clock_override(&clock_id, &attr)
                    .or_else(|| {
                        state
                            .clock_widgets
                            .iter()
                            .find(|c| c.id == clock_id.trim().to_ascii_lowercase())
                            .and_then(|c| c.default_label.clone())
                    })
                    .unwrap_or_default();
                *active_modal = ActiveModal::WidgetClockInput(
                    clock_id.clone(),
                    attr,
                    InputModal::new(
                        format!("Clock '{clock_id}' Label"),
                        "Custom clock label (blank = layout default / auto):",
                        &current_val,
                    ),
                );
            } else {
                state.cycle_widget_clock_attr(&clock_id, &attr);
            }
        }
        TokenKind::WidgetPluginAttr { plugin_id, attr } => {
            let norm = attr.trim().to_ascii_lowercase();
            if norm == "tint-color" {
                let current_val = state
                    .widget_plugin_override(&plugin_id, &attr)
                    .or_else(|| state.widget_plugin_layout_default(&plugin_id, &attr))
                    .unwrap_or("background");
                let resolved =
                    bashmenu_tui::ResolvedThemeStyles::from_theme(&state.current_theme, false);
                let initial_color =
                    bashmenu_tui::layout::resolve_tint_color(&resolved, Some(current_val));
                let mut picker = ColorPickerModal::new(
                    format!("Plugin '{}' Tint Color", plugin_id),
                    initial_color,
                )
                .with_theme_palette(themeedit_cli::collect_theme_colors(&state.current_theme));
                if let Some((swatches_256, swatches_rgb)) =
                    bashmenu_tui::extract_theme_background_swatches(&state.current_theme)
                {
                    picker = picker.with_background_palette(swatches_256, swatches_rgb);
                }
                *active_modal = ActiveModal::WidgetPluginTintColorPicker(plugin_id, attr, picker);
            } else if matches!(
                norm.as_str(),
                "tint"
                    | "tint-opacity"
                    | "tint-borders"
                    | "token"
                    | "color-token"
                    | "active-token"
                    | "align"
                    | "border"
            ) {
                state.cycle_widget_plugin_attr(&plugin_id, &attr);
            } else {
                let current_val = state
                    .widget_plugin_override(&plugin_id, &attr)
                    .or_else(|| state.widget_plugin_layout_default(&plugin_id, &attr))
                    .unwrap_or("");
                let display_name = themeedit_cli::plugin_attr_display_label(&attr);
                match state.widget_plugin_var_constraint(&plugin_id, &attr) {
                    Some(themeedit_cli::PluginVarConstraint::Choices(options)) => {
                        *active_modal = ActiveModal::WidgetPluginRadio(
                            plugin_id.clone(),
                            attr.clone(),
                            RadioModal::new(
                                format!("Plugin '{}' — {}", plugin_id, display_name),
                                format!("Select value for '{display_name}':"),
                                options,
                                current_val,
                            ),
                        );
                    }
                    Some(constraint) => {
                        let hint = constraint.hint();
                        *active_modal = ActiveModal::WidgetPluginInput(
                            plugin_id.clone(),
                            attr.clone(),
                            InputModal::new(
                                format!("Plugin '{}' — {}", plugin_id, display_name),
                                format!(
                                    "Value for '{display_name}' ({hint}, leave blank to reset to layout default):"
                                ),
                                current_val,
                            ),
                        );
                    }
                    None => {
                        *active_modal = ActiveModal::WidgetPluginInput(
                            plugin_id.clone(),
                            attr.clone(),
                            InputModal::new(
                                format!("Plugin '{}' — {}", plugin_id, display_name),
                                format!(
                                    "Value for '{display_name}' (leave blank to reset to layout default):"
                                ),
                                current_val,
                            ),
                        );
                    }
                }
            }
        }
        TokenKind::DividerChar => {
            *active_modal = ActiveModal::AsciiPicker(
                "divider_char".to_string(),
                AsciiGridModal::new(t!("themeedit.divider_char_title"), 196),
            );
        }
        TokenKind::DividerLength => {
            state.toggle_divider_length();
        }
        TokenKind::MarqueeChar => {
            *active_modal = ActiveModal::AsciiPicker(
                "marquee_char".to_string(),
                AsciiGridModal::new(t!("themeedit.marquee_char_title"), 7),
            );
        }
        TokenKind::MarqueeGap => {
            state.cycle_marquee_gap();
        }
        TokenKind::ToastStyle => {
            state.toggle_toast_style();
        }
        TokenKind::ToastChar => {
            *active_modal = ActiveModal::AsciiPicker(
                "toast_char".to_string(),
                AsciiGridModal::new(t!("themeedit.toast_char_title"), 221),
            );
        }
    }
}

/// Maps mouse coordinates within the preview area to a theme token key and highlight span.
/// Returns `Some((token_key, y, x_start, x_end))` if a clickable theme element was hit.
#[cfg_attr(not(test), allow(dead_code))]
fn hit_test_preview(
    col: u16,
    row: u16,
    right_area: Rect,
    mode: PreviewMode,
    is_screen_width: bool,
) -> Option<(&'static str, u16, u16, u16)> {
    hit_test_preview_with_style(col, row, right_area, mode, is_screen_width, ToastStyle::Bar)
}

/// Maps mouse coordinates within the preview area, aware of the active toast layout style.
#[cfg_attr(not(test), allow(dead_code))]
fn hit_test_preview_with_style(
    col: u16,
    row: u16,
    right_area: Rect,
    mode: PreviewMode,
    is_screen_width: bool,
    toast_style: ToastStyle,
) -> Option<(&'static str, u16, u16, u16)> {
    let default_layout = load_default_menu_layout();
    hit_test_preview_with_layout(
        col,
        row,
        right_area,
        mode,
        is_screen_width,
        toast_style,
        &default_layout,
    )
}

/// Maps mouse coordinates within the preview area, aware of both the active
/// toast layout style and the theme's active HTML [`LayoutTemplate`].
#[allow(dead_code)]
fn hit_test_preview_with_layout(
    col: u16,
    row: u16,
    right_area: Rect,
    mode: PreviewMode,
    is_screen_width: bool,
    toast_style: ToastStyle,
    menu_layout: &LayoutTemplate,
) -> Option<(&'static str, u16, u16, u16)> {
    let styles = ResolvedThemeStyles {
        divider_is_screen_width: is_screen_width,
        toast_style,
        ..Default::default()
    };
    hit_test_preview_with_styles(col, row, right_area, mode, &styles, menu_layout)
}

/// Maps mouse coordinates within the preview area using the live resolved theme
/// styles and active HTML [`LayoutTemplate`] for `1:Menu`.
#[allow(dead_code)]
fn hit_test_preview_with_styles(
    col: u16,
    row: u16,
    right_area: Rect,
    mode: PreviewMode,
    preview_styles: &ResolvedThemeStyles,
    menu_layout: &LayoutTemplate,
) -> Option<(&'static str, u16, u16, u16)> {
    let layouts = PreviewLayouts {
        menu: menu_layout.clone(),
        ..PreviewLayouts::default()
    };
    hit_test_preview_with_layouts(col, row, right_area, mode, preview_styles, &layouts)
}

/// Maps mouse coordinates within the preview area using the live resolved theme
/// styles and active [`PreviewLayouts`] bundle.
fn hit_test_preview_with_layouts(
    col: u16,
    row: u16,
    right_area: Rect,
    mode: PreviewMode,
    preview_styles: &ResolvedThemeStyles,
    layouts: &PreviewLayouts,
) -> Option<(&'static str, u16, u16, u16)> {
    let p_inner_x = right_area.x + 2;
    let p_inner_y = right_area.y + 2;
    let p_avail_w = right_area.width.saturating_sub(4);
    let toast_style = preview_styles.toast_style;
    let locale_dir = bashmenu_core::active_locale_dir();

    // Shared outer preview border hit-testing for framed preview tabs (all 4 sides + 4 corners)
    if !matches!(mode, PreviewMode::Menu | PreviewMode::Toast)
        && right_area.width >= 2
        && right_area.height >= 2
    {
        let bot_y = right_area.y + right_area.height - 1;
        let right_x = right_area.x + right_area.width - 1;
        if row == right_area.y {
            if col == right_area.x {
                return Some(("border_top_left", row, col, col + 1));
            }
            if col == right_x {
                return Some(("border_top_right", row, col, col + 1));
            }
            return Some(("border_horizontal", row, right_area.x + 1, right_x));
        }
        if row == bot_y {
            if col == right_area.x {
                return Some(("border_bottom_left", row, col, col + 1));
            }
            if col == right_x {
                return Some(("border_bottom_right", row, col, col + 1));
            }
            return Some(("border_horizontal", row, right_area.x + 1, right_x));
        }
        if col == right_area.x || col == right_x {
            return Some(("border_vertical", row, col, col + 1));
        }
    }

    match mode {
        PreviewMode::Menu => {
            hit_test_menu_preview(col, row, right_area, preview_styles, &layouts.menu)
        }
        PreviewMode::Modals => {
            let p_avail_w = right_area.width.saturating_sub(4);
            let p_avail_h = right_area.height.saturating_sub(4);
            let mod_w = (p_avail_w.saturating_sub(4)).clamp(32, 50);
            let mod_h = 12_u16.min(p_avail_h);
            let mod_x = p_inner_x + (p_avail_w.saturating_sub(mod_w)) / 2;
            let mod_y = p_inner_y + (p_avail_h.saturating_sub(mod_h)) / 2;
            let m_div_y = mod_y + mod_h.saturating_sub(3);
            let m_gutter_y = mod_y + mod_h.saturating_sub(2);

            if col >= mod_x && col < mod_x + mod_w && row >= mod_y && row < mod_y + mod_h {
                if row == mod_y {
                    let close_x = mod_x + mod_w.saturating_sub(4);
                    if col >= close_x && col < close_x + 3 {
                        return Some(("window_close_button", row, close_x, close_x + 3));
                    }
                    if col >= mod_x + 2 && col < mod_x + 27 {
                        return Some(("title", row, mod_x + 2, mod_x + 27));
                    }
                    if col == mod_x {
                        return Some(("border_top_left", row, col, col + 1));
                    }
                    if col == mod_x + mod_w - 1 {
                        return Some(("border_top_right", row, col, col + 1));
                    }
                    return Some(("border_horizontal", row, mod_x + 1, mod_x + mod_w - 1));
                }
                if row == mod_y + mod_h - 1 {
                    if col == mod_x {
                        return Some(("border_bottom_left", row, col, col + 1));
                    }
                    if col == mod_x + mod_w - 1 {
                        return Some(("border_bottom_right", row, col, col + 1));
                    }
                    return Some(("border_horizontal", row, mod_x + 1, mod_x + mod_w - 1));
                }
                if col == mod_x {
                    if row == m_div_y {
                        return Some(("left_tee", row, col, col + 1));
                    }
                    return Some(("border_vertical", row, col, col + 1));
                }
                if col == mod_x + mod_w - 1 {
                    if row == m_div_y {
                        return Some(("right_tee", row, col, col + 1));
                    }
                    if row >= mod_y + 3 && row <= mod_y + 5 {
                        return Some(("scrollbar", row, col, col + 1));
                    }
                    return Some(("border_vertical", row, col, col + 1));
                }
                if row == m_div_y {
                    return Some(("divider", row, mod_x + 1, mod_x + mod_w - 1));
                }
                if row == m_gutter_y {
                    return Some(("help_text", row, mod_x + 2, mod_x + mod_w.saturating_sub(2)));
                }
                if row == mod_y + 2 {
                    let end = (mod_x + 2 + 33).min(mod_x + mod_w - 1);
                    if col >= mod_x + 2 && col < end {
                        return Some(("text", row, mod_x + 2, end));
                    }
                    return Some(("background", row, mod_x + 1, mod_x + mod_w - 1));
                }
                if row == mod_y + 3 {
                    let end = (mod_x + 2 + 34).min(mod_x + mod_w - 1);
                    if col >= mod_x + 2 && col < end {
                        return Some(("text", row, mod_x + 2, end));
                    }
                    return Some(("background", row, mod_x + 1, mod_x + mod_w - 1));
                }
                if row == mod_y + 4 {
                    let inp_x = mod_x + 2;
                    let inp_end = mod_x + mod_w.saturating_sub(2);
                    if col >= inp_x && col < inp_end {
                        const DEMO_TEXT_W: u16 = 18; // "Example text field"
                        let text_start = inp_x + 1;
                        let text_end = (text_start + DEMO_TEXT_W).min(inp_end);
                        if col >= text_start && col < text_end {
                            return Some(("input_box_text", row, text_start, text_end));
                        }
                        return Some(("input_box", row, inp_x, inp_end));
                    }
                    return Some(("background", row, mod_x + 1, mod_x + mod_w - 1));
                }
                if row == mod_y + 5 {
                    let inp_x = mod_x + 2;
                    let inp_end = mod_x + mod_w.saturating_sub(2);
                    if col >= inp_x && col < inp_end {
                        const UNFOCUSED_TEXT_W: u16 = 15; // "Unfocused field"
                        let text_start = inp_x + 1;
                        let text_end = (text_start + UNFOCUSED_TEXT_W).min(inp_end);
                        if col >= text_start && col < text_end {
                            return Some(("input_box_unfocused_text", row, text_start, text_end));
                        }
                        return Some(("input_box_unfocused", row, inp_x, inp_end));
                    }
                    return Some(("background", row, mod_x + 1, mod_x + mod_w - 1));
                }
                if row == mod_y + 7 {
                    if col >= mod_x + 3 && col < mod_x + 10 {
                        return Some(("modal_yes_button", row, mod_x + 3, mod_x + 10));
                    }
                    if col >= mod_x + 12 && col < mod_x + 18 {
                        return Some(("modal_no_button", row, mod_x + 12, mod_x + 18));
                    }
                    if col >= mod_x + 20 && col < mod_x + 30 {
                        return Some(("modal_cancel_button", row, mod_x + 20, mod_x + 30));
                    }
                    return Some(("background", row, mod_x + 1, mod_x + mod_w - 1));
                }
                return Some(("background", row, mod_x + 1, mod_x + mod_w - 1));
            }
            let max_bound_x = right_area.x + right_area.width.saturating_sub(1);
            let max_bound_y = right_area.y + right_area.height.saturating_sub(1);
            let right_shadow_end = (mod_x + mod_w + 2).min(max_bound_x);
            if col >= mod_x + mod_w
                && col < right_shadow_end
                && row > mod_y
                && row < (mod_y + mod_h + 1).min(max_bound_y)
            {
                return Some(("shadow", row, mod_x + mod_w, right_shadow_end));
            }
            let bottom_shadow_end = (mod_x + mod_w + 2).min(max_bound_x);
            if row == mod_y + mod_h
                && row < max_bound_y
                && col >= mod_x + 2
                && col < bottom_shadow_end
            {
                return Some(("shadow", row, mod_x + 2, bottom_shadow_end));
            }
            Some((
                "background",
                row,
                right_area.x + 1,
                right_area.x + right_area.width.saturating_sub(1),
            ))
        }
        PreviewMode::TextEditor => {
            let bot_y = right_area.y + right_area.height.saturating_sub(1);
            let max_x = p_inner_x + p_avail_w;

            if row == right_area.y {
                if col == right_area.x {
                    return Some(("border_top_left", row, col, col + 1));
                }
                if col == right_area.x + right_area.width - 1 {
                    return Some(("border_top_right", row, col, col + 1));
                }
                return Some((
                    "border_horizontal",
                    row,
                    right_area.x + 1,
                    right_area.x + right_area.width - 1,
                ));
            }
            if row == bot_y {
                if col == right_area.x {
                    return Some(("border_bottom_left", row, col, col + 1));
                }
                if col == right_area.x + right_area.width - 1 {
                    return Some(("border_bottom_right", row, col, col + 1));
                }
                return Some((
                    "border_horizontal",
                    row,
                    right_area.x + 1,
                    right_area.x + right_area.width - 1,
                ));
            }
            if col == right_area.x || col == right_area.x + right_area.width - 1 {
                return Some(("border_vertical", row, col, col + 1));
            }

            let be_canvas = Rect::new(
                p_inner_x,
                right_area.y + 1,
                p_avail_w,
                right_area.height.saturating_sub(2),
            );
            let geom = bashmenu_tui::solve_bashedit_layout(
                be_canvas,
                &layouts.bashedit,
                locale_dir,
                true,
                true,
                18,
            );

            if let Some(hdr) = geom.header_rect {
                if row == hdr.y && col >= hdr.x && col < hdr.x + hdr.width {
                    return Some(("title", row, hdr.x, hdr.x + hdr.width));
                }
            }
            if let Some(tabs_r) = geom.tabs_rect {
                if row == tabs_r.y && col >= tabs_r.x && col < tabs_r.x + tabs_r.width {
                    if col >= tabs_r.x && col < tabs_r.x + 17 {
                        return Some(("selected_tab", row, tabs_r.x, tabs_r.x + 17));
                    }
                    if col >= tabs_r.x + 17 && col < tabs_r.x + 30 {
                        return Some(("unselected_tab", row, tabs_r.x + 17, tabs_r.x + 30));
                    }
                    if col >= tabs_r.x + 30 && col < tabs_r.x + 35 {
                        return Some(("accent", row, tabs_r.x + 30, tabs_r.x + 35));
                    }
                    return Some(("background", row, tabs_r.x, tabs_r.x + tabs_r.width));
                }
            }
            if let Some(div_r) = geom.divider_rect {
                if row == div_r.y && col >= div_r.x && col < div_r.x + div_r.width {
                    return Some(("divider", row, div_r.x, div_r.x + div_r.width));
                }
            }
            if let Some(help_r) = geom.help_rect {
                if row >= help_r.y
                    && row < help_r.y + help_r.height
                    && col >= help_r.x
                    && col < help_r.x + help_r.width
                {
                    return Some(("help_text", row, help_r.x, help_r.x + help_r.width));
                }
            }
            if let Some(pos_r) = geom.position_rect {
                if row == pos_r.y && col >= pos_r.x && col < pos_r.x + pos_r.width {
                    let pos_end = (pos_r.x + 18).min(pos_r.x + pos_r.width);
                    if col < pos_end {
                        return Some(("text", row, pos_r.x, pos_end));
                    }
                }
            }
            if let Some(bdg_r) = geom.badges_rect {
                if row == bdg_r.y && col >= bdg_r.x && col < bdg_r.x + bdg_r.width {
                    let total_badges_w: u16 = 17; // "SYN  IND  WS  MOD"
                    if bdg_r.width >= total_badges_w {
                        let b0 = (bdg_r.x + bdg_r.width)
                            .saturating_sub(total_badges_w + 1)
                            .max(bdg_r.x);
                        if col >= b0 && col < b0 + 3 {
                            return Some(("accent", row, b0, b0 + 3));
                        }
                        if col >= b0 + 5 && col < b0 + 8 {
                            return Some(("accent", row, b0 + 5, b0 + 8));
                        }
                        if col >= b0 + 10 && col < b0 + 12 {
                            return Some(("gutter", row, b0 + 10, b0 + 12));
                        }
                        if col >= b0 + 14 && col < b0 + 17 {
                            return Some(("toast_warning", row, b0 + 14, b0 + 17));
                        }
                    }
                    return Some(("background", row, bdg_r.x, bdg_r.x + bdg_r.width));
                }
            }
            if let Some(ln_r) = geom.line_numbers_rect {
                if row >= ln_r.y
                    && row < ln_r.y + ln_r.height
                    && col >= ln_r.x
                    && col < ln_r.x + ln_r.width
                {
                    return Some(("line_numbers", row, ln_r.x, ln_r.x + ln_r.width));
                }
            }
            let canvas_r = geom.canvas_rect;
            if row >= canvas_r.y
                && row < canvas_r.y + canvas_r.height
                && col >= canvas_r.x
                && col < canvas_r.x + canvas_r.width
            {
                let c_max_x = canvas_r.x + canvas_r.width;
                let ruler_x = canvas_r.x + 35u16.min(canvas_r.width.saturating_sub(2));
                if ruler_x > canvas_r.x && ruler_x < c_max_x && col == ruler_x {
                    return Some(("column_ruler", row, ruler_x, ruler_x + 1));
                }
                let line_idx = row - canvas_r.y;
                match line_idx {
                    0 => {
                        let end = (canvas_r.x + 16).min(c_max_x);
                        if col < end {
                            return Some(("text", row, canvas_r.x, end));
                        }
                    }
                    1 => {
                        let end = (canvas_r.x + 9).min(c_max_x);
                        if col < end {
                            return Some(("text", row, canvas_r.x, end));
                        }
                    }
                    2 => {
                        if col < canvas_r.x + 2 {
                            return Some(("whitespace", row, canvas_r.x, canvas_r.x + 2));
                        }
                        let end = (canvas_r.x + 2 + 16).min(c_max_x);
                        if col >= canvas_r.x + 2 && col < end {
                            return Some(("highlight", row, canvas_r.x + 2, end));
                        }
                    }
                    3 => {
                        if col < canvas_r.x + 2 {
                            return Some(("whitespace", row, canvas_r.x, canvas_r.x + 2));
                        }
                        let txt_end = (canvas_r.x + 2 + 17).min(c_max_x);
                        if col >= canvas_r.x + 2 && col < txt_end {
                            return Some(("text", row, canvas_r.x + 2, txt_end));
                        }
                        let sel_end = (canvas_r.x + 19 + 4).min(c_max_x);
                        if col >= canvas_r.x + 19 && col < sel_end {
                            return Some(("selection", row, canvas_r.x + 19, sel_end));
                        }
                    }
                    4 => {
                        let end = (canvas_r.x + 5).min(c_max_x);
                        if col < end {
                            return Some(("text", row, canvas_r.x, end));
                        }
                    }
                    5 => {
                        if col < canvas_r.x + 2 {
                            return Some(("whitespace", row, canvas_r.x, canvas_r.x + 2));
                        }
                        let end = (canvas_r.x + 2 + 23).min(c_max_x);
                        if col >= canvas_r.x + 2 && col < end {
                            return Some(("text", row, canvas_r.x + 2, end));
                        }
                    }
                    _ => {}
                }
            }
            Some(("background", row, p_inner_x, max_x))
        }
        PreviewMode::MenuEditor => {
            let bot_y = right_area.y + right_area.height.saturating_sub(1);
            if row == bot_y {
                return Some((
                    "border_horizontal",
                    row,
                    right_area.x,
                    right_area.x + right_area.width,
                ));
            }

            let geom = bashmenu_tui::solve_menuedit_layout(
                right_area,
                &layouts.menuedit,
                locale_dir,
                false,
            );
            let tree_rect = geom.tree_rect;
            let insp_rect = geom.inspector_rect;

            if let Some(f_rect) = geom.footer_rect {
                if row >= f_rect.y
                    && row < f_rect.y + f_rect.height
                    && col >= f_rect.x
                    && col < f_rect.x + f_rect.width
                {
                    return Some(("footer", row, f_rect.x, f_rect.x + f_rect.width));
                }
            }

            // Interior panel borders & clickable pane titles
            for (pane_idx, pane) in [tree_rect, insp_rect].into_iter().enumerate() {
                if pane.width >= 2
                    && pane.height >= 2
                    && row >= pane.y
                    && row < pane.y + pane.height
                    && col >= pane.x
                    && col < pane.x + pane.width
                {
                    if row == pane.y {
                        let (title_start, title_len) = if pane_idx == 0 {
                            (pane.x + 2, 18u16) // "[ Menu Structure ]"
                        } else {
                            (pane.x + 4, 22u16) // "[ Property Inspector ]"
                        };
                        let title_end = (title_start + title_len).min(pane.x + pane.width - 1);
                        if col >= title_start && col < title_end {
                            return Some(("title", row, title_start, title_end));
                        }
                        return Some(("inner_border", row, pane.x, pane.x + pane.width));
                    }
                    if row == pane.y + pane.height - 1 {
                        return Some(("inner_border", row, pane.x, pane.x + pane.width));
                    }
                    if col == pane.x || col == pane.x + pane.width - 1 {
                        return Some(("inner_border", row, col, col + 1));
                    }
                }
            }

            // Inside Tree panel
            if col > tree_rect.x
                && col < tree_rect.x + tree_rect.width.saturating_sub(1)
                && row > tree_rect.y
                && row < tree_rect.y + tree_rect.height.saturating_sub(1)
            {
                if row == tree_rect.y + 1 {
                    return Some((
                        "title",
                        row,
                        tree_rect.x + 1,
                        tree_rect.x + tree_rect.width.saturating_sub(1),
                    ));
                }
                if row == tree_rect.y + 3 {
                    return Some((
                        "highlight",
                        row,
                        tree_rect.x + 1,
                        tree_rect.x + tree_rect.width.saturating_sub(1),
                    ));
                }
                return Some((
                    "text",
                    row,
                    tree_rect.x + 1,
                    tree_rect.x + tree_rect.width.saturating_sub(1),
                ));
            }

            // Inside Inspector panel
            if col > insp_rect.x
                && col < insp_rect.x + insp_rect.width.saturating_sub(1)
                && row > insp_rect.y
                && row < insp_rect.y + insp_rect.height.saturating_sub(1)
            {
                let insp_inner = Rect::new(
                    insp_rect.x + 1,
                    insp_rect.y + 1,
                    insp_rect.width.saturating_sub(2),
                    insp_rect.height.saturating_sub(2),
                );
                let insp_geom = bashmenu_tui::solve_menuedit_inspector_layout(
                    insp_inner,
                    &layouts.menuedit_inspector,
                    locale_dir,
                    true,
                    4,
                );
                let py = insp_geom.properties_rect.y;
                if row == py || row == py + 3 {
                    return Some((
                        "accent",
                        row,
                        insp_rect.x + 1,
                        insp_rect.x + insp_rect.width.saturating_sub(1),
                    ));
                }
                if row == py + 2 {
                    return Some((
                        "shortcut_key",
                        row,
                        insp_rect.x + 1,
                        insp_rect.x + insp_rect.width.saturating_sub(1),
                    ));
                }
                return Some((
                    "text",
                    row,
                    insp_rect.x + 1,
                    insp_rect.x + insp_rect.width.saturating_sub(1),
                ));
            }

            Some(("background", row, p_inner_x, p_inner_x + p_avail_w))
        }
        PreviewMode::Toast => {
            let (toast_x, toast_w, boxes) = toast_preview_boxes(right_area, toast_style);
            let summary_y = right_area.y + right_area.height - 2;

            if row == summary_y {
                if col < p_inner_x + 16 {
                    return Some((
                        "toast_style",
                        row,
                        p_inner_x,
                        (p_inner_x + 15).min(p_inner_x + p_avail_w),
                    ));
                }
                return Some(("toast_char", row, p_inner_x, p_inner_x + p_avail_w));
            }

            let metas = [
                ("toast_info", 11_u16, 27_u16),
                ("toast_warning", 7_u16, 29_u16),
                ("toast_error", 5_u16, 30_u16),
            ];
            if toast_style == ToastStyle::Framed {
                for ((ty, th), (kind_key, title_len, msg_len)) in boxes.into_iter().zip(metas) {
                    if row >= ty && row < ty + th && col >= toast_x && col < toast_x + toast_w {
                        if row == ty
                            || row == ty + th.saturating_sub(1)
                            || col == toast_x
                            || col == toast_x + toast_w.saturating_sub(1)
                        {
                            return Some((kind_key, row, toast_x, toast_x + toast_w));
                        }
                        let title_y = ty + 1;
                        let msg_y = ty + 2;
                        if row == title_y {
                            let title_end =
                                (toast_x + 2 + title_len).min(toast_x + toast_w.saturating_sub(2));
                            if col >= toast_x + 2 && col < title_end {
                                return Some((kind_key, row, toast_x + 2, title_end));
                            }
                        } else if row == msg_y {
                            let msg_end =
                                (toast_x + 2 + msg_len).min(toast_x + toast_w.saturating_sub(2));
                            if col >= toast_x + 2 && col < msg_end {
                                return Some(("text", row, toast_x + 2, msg_end));
                            }
                        }
                        return Some((
                            "background",
                            row,
                            toast_x + 1,
                            toast_x + toast_w.saturating_sub(1),
                        ));
                    }
                }
            } else {
                for ((ty, _th), (kind_key, title_len, msg_len)) in boxes.into_iter().zip(metas) {
                    if (row == ty || row == ty + 1) && col >= toast_x && col < toast_x + toast_w {
                        if col < toast_x + 2 {
                            return Some(("toast_char", row, toast_x, toast_x + 2));
                        }
                        if row == ty {
                            let title_end = (toast_x + 2 + title_len).min(toast_x + toast_w);
                            if col < title_end {
                                return Some((kind_key, row, toast_x + 2, title_end));
                            }
                        } else {
                            let msg_end = (toast_x + 2 + msg_len).min(toast_x + toast_w);
                            if col < msg_end {
                                return Some(("text", row, toast_x + 2, msg_end));
                            }
                        }
                        return Some(("background", row, toast_x + 1, toast_x + toast_w));
                    }
                }
            }

            // Outer frame & canvas display base menu backdrop, not toast tokens.
            None
        }
        PreviewMode::ThemeEditor => {
            let layout = theme_editor_preview_layout_with_template(right_area, &layouts.themeedit);
            if row == layout.div_y {
                return Some(("divider", row, p_inner_x, p_inner_x + p_avail_w));
            }
            if row == layout.footer_y {
                let max_x = p_inner_x + p_avail_w;
                for (off, w) in [(0_u16, 5_u16), (12, 5), (28, 8)] {
                    let x0 = p_inner_x + off;
                    let x1 = (x0 + w).min(max_x);
                    if col >= x0 && col < x1 {
                        return Some(("shortcut_key", row, x0, x1));
                    }
                }
                return Some(("help_text", row, p_inner_x, p_inner_x + p_avail_w));
            }

            let fw = layout.faux_win;
            if fw.width >= 8 && fw.height >= 3 {
                if row == fw.y && col >= fw.x && col < fw.right() {
                    if let Some(close_x) = layout.close_x {
                        if col >= close_x && col < close_x + 3 {
                            return Some(("window_close_button", row, close_x, close_x + 3));
                        }
                    }
                    if col >= layout.faux_title_x && col < layout.faux_title_end {
                        return Some(("title", row, layout.faux_title_x, layout.faux_title_end));
                    }
                    return Some(("border", row, fw.x, fw.right()));
                }
                if row == fw.bottom().saturating_sub(1) && col >= fw.x && col < fw.right() {
                    return Some(("border", row, fw.x, fw.right()));
                }
                if row > fw.y && row < fw.bottom().saturating_sub(1) {
                    if col == fw.x {
                        return Some(("border", row, fw.x, fw.x + 1));
                    }
                    if col == fw.right().saturating_sub(1) {
                        return Some(("border", row, fw.right() - 1, fw.right()));
                    }
                }
            }

            if layout.has_split {
                // 1. Theme name label + faux input box row
                if row == layout.input_row_y {
                    if col >= layout.theme_label_x && col < layout.theme_label_end {
                        return Some(("title", row, layout.theme_label_x, layout.theme_label_end));
                    }
                    if col >= layout.input_box_x && col < layout.input_box_end {
                        if col >= layout.input_text_x && col < layout.input_text_end {
                            return Some((
                                "input_box_text",
                                row,
                                layout.input_text_x,
                                layout.input_text_end,
                            ));
                        }
                        return Some(("input_box", row, layout.input_box_x, layout.input_box_end));
                    }
                }

                // 2. Left [ Tokens ] box
                let tree_rect = layout.tree_rect;
                if tree_rect.height >= 3
                    && row >= tree_rect.y
                    && row < tree_rect.bottom()
                    && col >= tree_rect.x
                    && col < tree_rect.right()
                {
                    if row == tree_rect.y {
                        if col >= layout.tree_title_x && col < layout.tree_title_end {
                            return Some((
                                "title",
                                row,
                                layout.tree_title_x,
                                layout.tree_title_end,
                            ));
                        }
                        return Some(("inner_border", row, tree_rect.x, tree_rect.right()));
                    }
                    if tree_rect.height > 4
                        && row == tree_rect.y + 2
                        && col == tree_rect.right().saturating_sub(1)
                    {
                        return Some((
                            "scrollbar",
                            row,
                            tree_rect.right().saturating_sub(1),
                            tree_rect.right(),
                        ));
                    }
                    if row == tree_rect.bottom().saturating_sub(1)
                        || col == tree_rect.x
                        || col == tree_rect.right().saturating_sub(1)
                    {
                        return Some(("inner_border", row, col, col + 1));
                    }

                    // Inner rows of [ Tokens ]:
                    // +1: "▾ Theme:"                   (accent)
                    // +2: "▾ Colors:"                  (accent)
                    // +3: "  Background    Color 234"  (text)
                    // +4: "▶ Text Color    Color 255"  (highlight_text on text, highlight on trailing space)
                    // +5: "  Help Text     Inherit"    (text)
                    // +6: "  Divider       Color 81"   (text)
                    // +7: "▸ Borders:"                 (accent)
                    let inner_start = tree_rect.x + 1;
                    let inner_end = tree_rect.right().saturating_sub(1);
                    if row == tree_rect.y + 1 || row == tree_rect.y + 2 || row == tree_rect.y + 7 {
                        return Some(("accent", row, inner_start, inner_end));
                    }
                    if row == tree_rect.y + 4 {
                        const HIGHLIGHT_TOKEN_TEXT_W: u16 = 25; // "▶ Text Color    Color 255"
                        let text_end = (inner_start + HIGHLIGHT_TOKEN_TEXT_W).min(inner_end);
                        if col < text_end {
                            return Some(("highlight_text", row, inner_start, text_end));
                        }
                        return Some(("highlight", row, text_end, inner_end));
                    }
                    if row == tree_rect.y + 3 || row == tree_rect.y + 5 || row == tree_rect.y + 6 {
                        return Some(("text", row, inner_start, inner_end));
                    }
                    return Some(("background", row, inner_start, inner_end));
                }

                // 3. Right faux preview frame with faux tab bar
                let tabs_rect = layout.tabs_rect;
                if row >= tabs_rect.y
                    && row < tabs_rect.bottom()
                    && col >= tabs_rect.x
                    && col < tabs_rect.right()
                {
                    if row == tabs_rect.y {
                        for tab in &layout.faux_tabs {
                            if col >= tab.x_start && col < tab.x_end {
                                let key = if tab.is_selected {
                                    "selected_tab_text"
                                } else {
                                    "unselected_tab"
                                };
                                return Some((key, row, tab.x_start, tab.x_end));
                            }
                        }
                        if col >= layout.tabs_bracket_x && col < layout.tabs_bracket_end {
                            return Some((
                                "title",
                                row,
                                layout.tabs_bracket_x,
                                layout.tabs_bracket_end,
                            ));
                        }
                        return Some(("inner_border", row, tabs_rect.x, tabs_rect.right()));
                    }
                    if row == tabs_rect.bottom().saturating_sub(1)
                        || col == tabs_rect.x
                        || col == tabs_rect.right().saturating_sub(1)
                    {
                        return Some(("inner_border", row, col, col + 1));
                    }

                    // 4. Nested miniature [ Main Menu ] inside tabs_rect
                    if layout.has_sample {
                        let sample_rect = layout.sample_rect;
                        if row >= sample_rect.y
                            && row < sample_rect.bottom()
                            && col >= sample_rect.x
                            && col < sample_rect.right()
                        {
                            if row == sample_rect.y {
                                if col >= layout.sample_title_x && col < layout.sample_title_end {
                                    return Some((
                                        "title",
                                        row,
                                        layout.sample_title_x,
                                        layout.sample_title_end,
                                    ));
                                }
                                return Some((
                                    "inner_border",
                                    row,
                                    sample_rect.x,
                                    sample_rect.right(),
                                ));
                            }
                            if row == sample_rect.bottom().saturating_sub(1)
                                || col == sample_rect.x
                                || col == sample_rect.right().saturating_sub(1)
                            {
                                return Some(("inner_border", row, col, col + 1));
                            }

                            let inner_start = sample_rect.x + 1;
                            let inner_end = sample_rect.right().saturating_sub(1);
                            if row < layout.sample_menu_max_y {
                                if row == sample_rect.y + 1 {
                                    const ACTIVE_ITEM_TEXT_W: u16 = 13; // "► 1. Terminal"
                                    let text_end =
                                        (inner_start + ACTIVE_ITEM_TEXT_W).min(inner_end);
                                    if col < text_end {
                                        return Some((
                                            "highlight_text",
                                            row,
                                            inner_start,
                                            text_end,
                                        ));
                                    }
                                    return Some(("highlight", row, text_end, inner_end));
                                }
                                if row == sample_rect.y + 2 {
                                    let key_start = inner_start + 2;
                                    let key_end = (key_start + 2).min(inner_end);
                                    if col >= key_start && col < key_end {
                                        return Some(("shortcut_key", row, key_start, key_end));
                                    }
                                    let chev_x = inner_start + 11;
                                    if col == chev_x && chev_x < inner_end {
                                        return Some(("accent", row, chev_x, chev_x + 1));
                                    }
                                    return Some(("text", row, inner_start, inner_end));
                                }
                                if row == sample_rect.y + 3 {
                                    return Some(("divider", row, inner_start, inner_end));
                                }
                                if row == sample_rect.y + 4 {
                                    let key_start = inner_start + 2;
                                    let key_end = (key_start + 2).min(inner_end);
                                    if col >= key_start && col < key_end {
                                        return Some(("shortcut_key", row, key_start, key_end));
                                    }
                                    return Some(("text", row, inner_start, inner_end));
                                }
                            } else if layout.has_sample_gutter {
                                if row == layout.sample_div_y {
                                    return Some(("accent", row, inner_start, inner_end));
                                }
                                if row == layout.sample_gutter_y {
                                    if col < layout.sample_sep_col {
                                        return Some((
                                            "help_text",
                                            row,
                                            inner_start,
                                            layout.sample_sep_col,
                                        ));
                                    }
                                    if col > layout.sample_sep_col {
                                        return Some((
                                            "gutter",
                                            row,
                                            layout.sample_sep_col + 1,
                                            inner_end,
                                        ));
                                    }
                                    return Some((
                                        "accent",
                                        row,
                                        layout.sample_sep_col,
                                        layout.sample_sep_col + 1,
                                    ));
                                }
                            }
                            return Some(("background", row, inner_start, inner_end));
                        }
                    }
                }
            }
            Some((
                "background",
                row,
                right_area.x + 1,
                right_area.x + right_area.width.saturating_sub(1),
            ))
        }
        PreviewMode::ShortcutEditor => {
            let p_avail_h = right_area.height.saturating_sub(2);
            let se_canvas = Rect::new(p_inner_x, p_inner_y, p_avail_w, p_avail_h);
            let geom = bashmenu_tui::solve_shortcutedit_layout(
                se_canvas,
                &layouts.shortcutedit,
                locale_dir,
                2,
                false,
            );

            if let Some(f_rect) = geom.footer_rect {
                if f_rect.height >= 2 && row == f_rect.y {
                    return Some(("divider", row, f_rect.x, f_rect.x + f_rect.width));
                }
                if row >= f_rect.y
                    && row < f_rect.y + f_rect.height
                    && col >= f_rect.x
                    && col < f_rect.x + f_rect.width
                {
                    return Some(("help_text", row, f_rect.x, f_rect.x + f_rect.width));
                }
            }

            let list_rect = geom.shortcuts_rect;
            let insp_rect = geom.inspector_rect;

            if row == list_rect.y {
                let left_title_end = (list_rect.x + 24).min(list_rect.right().saturating_sub(1));
                if col > list_rect.x && col < left_title_end {
                    return Some(("title", row, list_rect.x + 1, left_title_end));
                }
            }
            if row == insp_rect.y {
                let right_title_end = (insp_rect.x + 24).min(insp_rect.right().saturating_sub(1));
                if col > insp_rect.x && col < right_title_end {
                    return Some(("title", row, insp_rect.x + 1, right_title_end));
                }
            }
            if row > list_rect.y
                && row < list_rect.bottom().saturating_sub(1)
                && col > list_rect.x
                && col < list_rect.right().saturating_sub(1)
            {
                if row == list_rect.y + 1 {
                    return Some((
                        "highlight",
                        row,
                        list_rect.x + 1,
                        list_rect.right().saturating_sub(1),
                    ));
                }
                if col > list_rect.x && col < list_rect.x + 10 {
                    return Some(("key_color", row, list_rect.x + 1, list_rect.x + 10));
                }
                return Some((
                    "text",
                    row,
                    list_rect.x + 10,
                    list_rect.right().saturating_sub(1),
                ));
            }
            if row > insp_rect.y
                && row < insp_rect.bottom().saturating_sub(1)
                && col > insp_rect.x
                && col < insp_rect.right().saturating_sub(1)
            {
                if row == insp_rect.y + 1 || row == insp_rect.y + 3 {
                    return Some((
                        "accent",
                        row,
                        insp_rect.x + 2,
                        insp_rect.right().saturating_sub(2),
                    ));
                }
                if row == insp_rect.y + 5 {
                    return Some((
                        "help_text",
                        row,
                        insp_rect.x + 2,
                        insp_rect.right().saturating_sub(2),
                    ));
                }
                return Some((
                    "text",
                    row,
                    insp_rect.x + 2,
                    insp_rect.right().saturating_sub(2),
                ));
            }
            Some((
                "background",
                row,
                right_area.x + 1,
                right_area.x + right_area.width.saturating_sub(1),
            ))
        }
        PreviewMode::Syntax => {
            themeedit_cli::hit_test_syntax_preview(col, row, p_inner_x, p_inner_y, p_avail_w)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use themeedit_cli::render_preview_pane_with_layout;

    #[test]
    fn test_tint_stepper_hit_bounds_align_with_rendered_buttons() {
        let width = 42usize;
        let line = build_sidebar_token_line(
            "  ▶ ",
            "  tint",
            "15%",
            width,
            true,
            0,
            " ",
            4,
            Style::default(),
            None,
            Some(Style::default()),
        );
        let rendered: String = line
            .spans
            .into_iter()
            .map(|s| s.content.into_owned())
            .collect();
        let bounds = tint_stepper_hit_bounds("  ▶ ", "15%", width).expect("stepper bounds");
        let slice_cols = |s: &str, start: u16, end: u16| -> String {
            s.chars()
                .skip(start as usize)
                .take((end - start) as usize)
                .collect()
        };
        assert_eq!(
            slice_cols(&rendered, bounds.minus_start, bounds.minus_end),
            "[-]"
        );
        assert_eq!(
            slice_cols(&rendered, bounds.plus_start, bounds.plus_end),
            "[+]"
        );

        // Unselected row with longer `(layout)` label still aligns `[-]` and `[+]`
        let line_unsel = build_sidebar_token_line(
            "    ",
            "  tint",
            "15% (layout)",
            width,
            false,
            0,
            " ",
            4,
            Style::default(),
            None,
            Some(Style::default()),
        );
        let rendered_unsel: String = line_unsel
            .spans
            .into_iter()
            .map(|s| s.content.into_owned())
            .collect();
        let bounds_unsel =
            tint_stepper_hit_bounds("    ", "15% (layout)", width).expect("unsel stepper bounds");
        assert_eq!(
            slice_cols(
                &rendered_unsel,
                bounds_unsel.minus_start,
                bounds_unsel.minus_end
            ),
            "[-]"
        );
        assert_eq!(
            slice_cols(
                &rendered_unsel,
                bounds_unsel.plus_start,
                bounds_unsel.plus_end
            ),
            "[+]"
        );

        // Ultra-narrow sidebar falls back cleanly without stepper hit bounds
        assert_eq!(tint_stepper_hit_bounds("    ", "15% (layout)", 18), None);
    }

    #[test]
    fn test_hit_test_preview_toast_shortcuts_and_theme_editor() {
        let right_area = Rect::new(40, 1, 80, 22);
        let p_inner_x = right_area.x + 2;
        let p_inner_y = right_area.y + 2;
        let p_avail_w = right_area.width.saturating_sub(4);

        // 1. Toast tab: empty background area inside toast box -> "background"
        let toast_w = (p_avail_w.saturating_sub(6)).clamp(28, 48);
        let toast_x = right_area.x + right_area.width.saturating_sub(toast_w + 3);
        let bot_y = right_area.y + right_area.height.saturating_sub(3);
        let t3_y = bot_y.saturating_sub(3);
        let t2_y = t3_y.saturating_sub(3);
        let t1_y = t2_y.saturating_sub(3);

        assert_eq!(
            hit_test_preview(toast_x, t1_y, right_area, PreviewMode::Toast, false).map(|r| r.0),
            Some("toast_char")
        );
        assert_eq!(
            hit_test_preview(toast_x + 3, t1_y, right_area, PreviewMode::Toast, false).map(|r| r.0),
            Some("toast_info")
        );
        assert_eq!(
            hit_test_preview(toast_x + 3, t2_y, right_area, PreviewMode::Toast, false).map(|r| r.0),
            Some("toast_warning")
        );
        assert_eq!(
            hit_test_preview(toast_x + 3, t3_y, right_area, PreviewMode::Toast, false).map(|r| r.0),
            Some("toast_error")
        );
        assert_eq!(
            hit_test_preview(toast_x + 4, t1_y + 1, right_area, PreviewMode::Toast, false)
                .map(|r| r.0),
            Some("text")
        );
        assert_eq!(
            hit_test_preview(
                toast_x + toast_w - 2,
                t1_y,
                right_area,
                PreviewMode::Toast,
                false
            )
            .map(|r| r.0),
            Some("background")
        );
        assert_eq!(
            hit_test_preview(
                toast_x + toast_w - 2,
                t3_y + 1,
                right_area,
                PreviewMode::Toast,
                false
            )
            .map(|r| r.0),
            Some("background")
        );

        // 2. Shortcuts tab: title headers -> "title", descriptions -> "text", inspector -> fields
        let left_w = p_avail_w / 2;
        assert_eq!(
            hit_test_preview(
                p_inner_x + 5,
                p_inner_y,
                right_area,
                PreviewMode::ShortcutEditor,
                false
            )
            .map(|r| r.0),
            Some("title")
        );
        assert_eq!(
            hit_test_preview(
                p_inner_x + left_w + 5,
                p_inner_y,
                right_area,
                PreviewMode::ShortcutEditor,
                false
            )
            .map(|r| r.0),
            Some("title")
        );
        assert_eq!(
            hit_test_preview(
                p_inner_x + 3,
                p_inner_y + 2,
                right_area,
                PreviewMode::ShortcutEditor,
                false
            )
            .map(|r| r.0),
            Some("key_color")
        );
        assert_eq!(
            hit_test_preview(
                p_inner_x + 15,
                p_inner_y + 2,
                right_area,
                PreviewMode::ShortcutEditor,
                false
            )
            .map(|r| r.0),
            Some("text")
        );
        assert_eq!(
            hit_test_preview(
                p_inner_x + left_w + 5,
                p_inner_y + 1,
                right_area,
                PreviewMode::ShortcutEditor,
                false
            )
            .map(|r| r.0),
            Some("accent")
        );
        assert_eq!(
            hit_test_preview(
                p_inner_x + left_w + 5,
                p_inner_y + 2,
                right_area,
                PreviewMode::ShortcutEditor,
                false
            )
            .map(|r| r.0),
            Some("text")
        );

        // 3. ThemeEdit tab: faux outer window, theme name input box, faux tab bar,
        //    [ Tokens ] tree, and nested [ Main Menu ] preview
        let te_layout = themeedit_cli::theme_editor_preview_layout(right_area);
        assert!(te_layout.has_split);
        assert!(te_layout.has_sample);

        // Outer faux ThemeEdit title -> "title" and [X] -> "window_close_button"
        assert_eq!(
            hit_test_preview(
                te_layout.faux_title_x + 2,
                te_layout.faux_win.y,
                right_area,
                PreviewMode::ThemeEditor,
                false
            )
            .map(|r| r.0),
            Some("title")
        );
        let close_x = te_layout.close_x.expect("faux close button must exist");
        assert_eq!(
            hit_test_preview(
                close_x + 1,
                te_layout.faux_win.y,
                right_area,
                PreviewMode::ThemeEditor,
                false
            )
            .map(|r| r.0),
            Some("window_close_button")
        );

        // "Theme: " label -> "title", "dayscape" text -> "input_box_text", trailing input bg -> "input_box"
        assert_eq!(
            hit_test_preview(
                te_layout.theme_label_x + 2,
                te_layout.input_row_y,
                right_area,
                PreviewMode::ThemeEditor,
                false
            )
            .map(|r| r.0),
            Some("title")
        );
        assert_eq!(
            hit_test_preview(
                te_layout.input_text_x + 2,
                te_layout.input_row_y,
                right_area,
                PreviewMode::ThemeEditor,
                false
            )
            .map(|r| r.0),
            Some("input_box_text")
        );
        assert_eq!(
            hit_test_preview(
                te_layout.input_box_end - 1,
                te_layout.input_row_y,
                right_area,
                PreviewMode::ThemeEditor,
                false
            )
            .map(|r| r.0),
            Some("input_box")
        );

        // [ Tokens ] title -> "title", category rows -> "accent", text rows -> "text"
        assert_eq!(
            hit_test_preview(
                te_layout.tree_title_x + 2,
                te_layout.tree_rect.y,
                right_area,
                PreviewMode::ThemeEditor,
                false
            )
            .map(|r| r.0),
            Some("title")
        );
        for cat_offset in [1_u16, 2, 7] {
            assert_eq!(
                hit_test_preview(
                    te_layout.tree_rect.x + 3,
                    te_layout.tree_rect.y + cat_offset,
                    right_area,
                    PreviewMode::ThemeEditor,
                    false
                )
                .map(|r| r.0),
                Some("accent"),
                "Category row offset {} must map to accent",
                cat_offset
            );
        }
        assert_eq!(
            hit_test_preview(
                te_layout.tree_rect.x + 4,
                te_layout.tree_rect.y + 3,
                right_area,
                PreviewMode::ThemeEditor,
                false
            )
            .map(|r| r.0),
            Some("text")
        );

        // Faux tab bar: selected tab (1:Menu) -> "selected_tab_text", unselected tabs -> "unselected_tab"
        assert!(
            te_layout.faux_tabs.len() >= 2,
            "Expected multiple faux tabs in ThemeEdit preview"
        );
        for tab in &te_layout.faux_tabs {
            let mid_x = tab.x_start + (tab.x_end - tab.x_start) / 2;
            let expected = if tab.is_selected {
                Some("selected_tab_text")
            } else {
                Some("unselected_tab")
            };
            assert_eq!(
                hit_test_preview(
                    mid_x,
                    te_layout.tabs_rect.y,
                    right_area,
                    PreviewMode::ThemeEditor,
                    false
                )
                .map(|r| r.0),
                expected,
                "Faux tab '{}' must map to {:?}",
                tab.label,
                expected
            );
        }

        // Wide preview so both text and trailing highlight background exist on both panes
        let wide_area = Rect::new(43, 2, 100, 24);
        let wide_layout = themeedit_cli::theme_editor_preview_layout(wide_area);
        assert!(wide_layout.has_split && wide_layout.has_sample);

        // "▶ Text Color    Color 255" text -> highlight_text; trailing space -> highlight
        assert_eq!(
            hit_test_preview(
                wide_layout.tree_rect.x + 5,
                wide_layout.tree_rect.y + 4,
                wide_area,
                PreviewMode::ThemeEditor,
                false
            )
            .map(|r| r.0),
            Some("highlight_text")
        );
        assert_eq!(
            hit_test_preview(
                wide_layout.tree_rect.right() - 2,
                wide_layout.tree_rect.y + 4,
                wide_area,
                PreviewMode::ThemeEditor,
                false
            )
            .map(|r| r.0),
            Some("highlight")
        );

        // "► 1. Terminal" text -> highlight_text; trailing space -> highlight
        assert_eq!(
            hit_test_preview(
                wide_layout.sample_rect.x + 4,
                wide_layout.sample_rect.y + 1,
                wide_area,
                PreviewMode::ThemeEditor,
                false
            )
            .map(|r| r.0),
            Some("highlight_text")
        );
        assert_eq!(
            hit_test_preview(
                wide_layout.sample_rect.right() - 2,
                wide_layout.sample_rect.y + 1,
                wide_area,
                PreviewMode::ThemeEditor,
                false
            )
            .map(|r| r.0),
            Some("highlight")
        );

        // Nested [ Main Menu ] title, divider, gutter help_text & status gutter
        assert_eq!(
            hit_test_preview(
                wide_layout.sample_title_x + 2,
                wide_layout.sample_rect.y,
                wide_area,
                PreviewMode::ThemeEditor,
                false
            )
            .map(|r| r.0),
            Some("title")
        );
        assert_eq!(
            hit_test_preview(
                wide_layout.sample_rect.x + 4,
                wide_layout.sample_rect.y + 3,
                wide_area,
                PreviewMode::ThemeEditor,
                false
            )
            .map(|r| r.0),
            Some("divider")
        );
        assert!(wide_layout.has_sample_gutter);
        assert_eq!(
            hit_test_preview(
                wide_layout.sample_rect.x + 2,
                wide_layout.sample_gutter_y,
                wide_area,
                PreviewMode::ThemeEditor,
                false
            )
            .map(|r| r.0),
            Some("help_text")
        );
        assert_eq!(
            hit_test_preview(
                wide_layout.sample_rect.right() - 2,
                wide_layout.sample_gutter_y,
                wide_area,
                PreviewMode::ThemeEditor,
                false
            )
            .map(|r| r.0),
            Some("gutter")
        );
    }

    #[test]
    fn test_resolve_clicked_preview_tab_switches_to_exact_tab() {
        for width in [60u16, 92, 100, 110] {
            let right_area = Rect::new(43, 2, width, 24);
            let tabs = preview_tab_bar_layout(right_area, PreviewMode::Menu);
            assert_eq!(tabs.len(), PreviewMode::ALL.len());
            for tab in &tabs {
                assert!(
                    tab.x_end > tab.x_start && tab.x_end < right_area.x + right_area.width,
                    "Tab {:?} ({:?}) must fit inside width={width} (got {}..{}, right={})",
                    tab.mode,
                    tab.label,
                    tab.x_start,
                    tab.x_end,
                    right_area.x + right_area.width
                );
                let mid_x = tab.x_start + (tab.x_end - tab.x_start) / 2;
                assert_eq!(
                    resolve_clicked_preview_tab(mid_x, right_area.y, right_area, PreviewMode::Menu),
                    Some(tab.mode),
                    "Clicking tab {:?} at x={} (width={width}) must switch directly to {:?}",
                    tab.mode,
                    mid_x,
                    tab.mode
                );
            }
            // Clicking a non-header row returns None
            assert_eq!(
                resolve_clicked_preview_tab(
                    tabs[0].x_start,
                    right_area.y + 1,
                    right_area,
                    PreviewMode::Menu
                ),
                None
            );
        }
    }

    #[test]
    fn test_modals_faux_input_box_hit_testing() {
        let right_area = Rect::new(43, 2, 100, 24);
        let p_inner_x = right_area.x + 2;
        let p_inner_y = right_area.y + 2;
        let p_avail_w = right_area.width.saturating_sub(4);
        let p_avail_h = right_area.height.saturating_sub(4);
        let mod_w = (p_avail_w.saturating_sub(4)).clamp(32, 50);
        let mod_h = 12_u16.min(p_avail_h);
        let mod_x = p_inner_x + (p_avail_w.saturating_sub(mod_w)) / 2;
        let mod_y = p_inner_y + (p_avail_h.saturating_sub(mod_h)) / 2;

        let inp_x = mod_x + 2;
        let inp_end = mod_x + mod_w.saturating_sub(2);
        // Row mod_y + 4: focused input box ("Example text field" -> input_box_text, right -> input_box)
        assert_eq!(
            hit_test_preview(inp_x + 3, mod_y + 4, right_area, PreviewMode::Modals, false)
                .map(|r| r.0),
            Some("input_box_text")
        );
        assert_eq!(
            hit_test_preview(
                inp_end - 2,
                mod_y + 4,
                right_area,
                PreviewMode::Modals,
                false
            )
            .map(|r| r.0),
            Some("input_box")
        );
        // Row mod_y + 5: unfocused input box ("Unfocused field" -> input_box_unfocused_text, right -> input_box_unfocused)
        assert_eq!(
            hit_test_preview(inp_x + 3, mod_y + 5, right_area, PreviewMode::Modals, false)
                .map(|r| r.0),
            Some("input_box_unfocused_text")
        );
        assert_eq!(
            hit_test_preview(
                inp_end - 2,
                mod_y + 5,
                right_area,
                PreviewMode::Modals,
                false
            )
            .map(|r| r.0),
            Some("input_box_unfocused")
        );
    }

    #[test]
    fn test_bottom_gutter_includes_f2_themes_shortcut() {
        let items = get_bottom_items();
        assert!(
            items[0].starts_with("[F1] "),
            "Expected [F1] Help as first gutter item, got: {:?}",
            items
        );
        assert!(
            items[1].starts_with("[F2] "),
            "Expected [F2] Themes as second gutter item, got: {:?}",
            items
        );
        assert!(items.iter().any(|s| s.starts_with("[F5] ")));
        assert!(items.iter().any(|s| s.starts_with("[F7] ")));
    }

    #[test]
    fn test_open_and_apply_theme_picker() {
        let defaults_themes =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../defaults/bashmenu.themes");
        let mut state = ThemeEditorState::new(defaults_themes, Some("dracula".to_string()));
        assert_eq!(state.current_name, "dracula");

        let mut modal = open_theme_picker(&state);
        assert_eq!(modal.themes[modal.selected_idx], "dracula");
        assert!(modal.themes.len() >= 2);

        // Selecting a different theme via modal switches state and emits toast
        if modal.selected_idx + 1 < modal.themes.len() {
            assert_eq!(modal.handle_key(KeyCode::Down), None);
        } else {
            assert_eq!(modal.handle_key(KeyCode::Up), None);
        }
        let chosen = modal.handle_key(KeyCode::Enter).flatten();
        assert!(chosen.is_some());
        let chosen_name = chosen.clone().unwrap();
        assert_ne!(chosen_name, "dracula");

        let mut toast_rack = ToastRack::new();
        apply_theme_picker_result(chosen, &mut state, &mut toast_rack);
        assert_eq!(state.current_name, chosen_name);
        assert!(!toast_rack.is_empty());

        // Cancelling leaves active theme unchanged and emits no toast
        let mut cancel_rack = ToastRack::new();
        apply_theme_picker_result(None, &mut state, &mut cancel_rack);
        assert_eq!(state.current_name, chosen_name);
        assert!(cancel_rack.is_empty());
    }

    #[test]
    fn test_editor_and_modals_preview_hit_testing_fixes() {
        let right_area = Rect::new(43, 2, 56, 20);
        let p_inner_x = right_area.x + 2;
        let p_inner_y = right_area.y + 2;

        let be_canvas = Rect::new(
            p_inner_x,
            right_area.y + 1,
            right_area.width.saturating_sub(4),
            right_area.height.saturating_sub(2),
        );
        let be_geom = bashmenu_tui::solve_bashedit_layout(
            be_canvas,
            &bashmenu_tui::load_default_bashedit_layout(),
            bashmenu_core::TextDir::Ltr,
            true,
            true,
            18,
        );
        let cx = be_geom.canvas_rect.x;
        let cy = be_geom.canvas_rect.y;

        // 2:Editor tab: line 1 "theme: \"dracula\"" -> text
        assert_eq!(
            hit_test_preview(cx + 1, cy, right_area, PreviewMode::TextEditor, false).map(|r| r.0),
            Some("text")
        );
        // 2:Editor tab: line 2 "terminal:" -> text
        assert_eq!(
            hit_test_preview(cx + 1, cy + 1, right_area, PreviewMode::TextEditor, false)
                .map(|r| r.0),
            Some("text")
        );
        // 2:Editor tab: line 3 "alt_buffer: true" -> highlight
        assert_eq!(
            hit_test_preview(cx + 5, cy + 2, right_area, PreviewMode::TextEditor, false)
                .map(|r| r.0),
            Some("highlight")
        );
        // 2:Editor tab: line 4 "show_whitespace: " -> text, "true" -> selection
        assert_eq!(
            hit_test_preview(cx + 5, cy + 3, right_area, PreviewMode::TextEditor, false)
                .map(|r| r.0),
            Some("text")
        );
        assert_eq!(
            hit_test_preview(cx + 20, cy + 3, right_area, PreviewMode::TextEditor, false)
                .map(|r| r.0),
            Some("selection")
        );
        // 2:Editor tab: line 5 "menu:" and line 6 "preferred_width_pct: 90" -> text
        assert_eq!(
            hit_test_preview(cx + 1, cy + 4, right_area, PreviewMode::TextEditor, false)
                .map(|r| r.0),
            Some("text")
        );
        assert_eq!(
            hit_test_preview(cx + 5, cy + 5, right_area, PreviewMode::TextEditor, false)
                .map(|r| r.0),
            Some("text")
        );
        // 2:Editor tab: bottom divider, 2-row help gutter, and bottom status gutter + badges
        let bot_y = right_area.y + right_area.height - 1;
        let status_y = bot_y - 1;
        let help_r2_y = status_y - 1;
        let help_r1_y = help_r2_y - 1;
        let divider_y = help_r1_y - 1;
        let p_avail_w_ed = right_area.width.saturating_sub(4);
        let max_x_ed = p_inner_x + p_avail_w_ed;
        let b0 = max_x_ed.saturating_sub(18);
        assert_eq!(
            hit_test_preview(
                p_inner_x + 2,
                divider_y,
                right_area,
                PreviewMode::TextEditor,
                false
            )
            .map(|r| r.0),
            Some("divider")
        );
        assert_eq!(
            hit_test_preview(
                p_inner_x + 2,
                help_r1_y,
                right_area,
                PreviewMode::TextEditor,
                false
            )
            .map(|r| r.0),
            Some("help_text")
        );
        assert_eq!(
            hit_test_preview(
                p_inner_x + 2,
                help_r2_y,
                right_area,
                PreviewMode::TextEditor,
                false
            )
            .map(|r| r.0),
            Some("help_text")
        );
        assert_eq!(
            hit_test_preview(
                p_inner_x + 2,
                status_y,
                right_area,
                PreviewMode::TextEditor,
                false
            )
            .map(|r| r.0),
            Some("text")
        );
        assert_eq!(
            hit_test_preview(b0, status_y, right_area, PreviewMode::TextEditor, false).map(|r| r.0),
            Some("accent")
        );
        assert_eq!(
            hit_test_preview(
                b0 + 10,
                status_y,
                right_area,
                PreviewMode::TextEditor,
                false
            )
            .map(|r| r.0),
            Some("gutter")
        );
        assert_eq!(
            hit_test_preview(
                b0 + 14,
                status_y,
                right_area,
                PreviewMode::TextEditor,
                false
            )
            .map(|r| r.0),
            Some("toast_warning")
        );

        // 3:Modals tab: empty interior row inside faux modal -> background
        let p_avail_w = right_area.width.saturating_sub(4);
        let p_avail_h = right_area.height.saturating_sub(4);
        let mod_w = (p_avail_w.saturating_sub(4)).clamp(32, 50);
        let mod_h = 12_u16.min(p_avail_h);
        let mod_x = p_inner_x + (p_avail_w.saturating_sub(mod_w)) / 2;
        let mod_y = p_inner_y + (p_avail_h.saturating_sub(mod_h)) / 2;
        assert_eq!(
            hit_test_preview(mod_x + 5, mod_y + 1, right_area, PreviewMode::Modals, false)
                .map(|r| r.0),
            Some("background")
        );
        assert_eq!(
            hit_test_preview(mod_x + 5, mod_y + 6, right_area, PreviewMode::Modals, false)
                .map(|r| r.0),
            Some("background")
        );
    }

    #[test]
    fn test_sidebar_row_preserves_color_code_for_long_input_box_labels() {
        // Issue #85: long labels like "Input Box Focused Text" / "Input Box Unfocused Text"
        // must truncate the label with '…' instead of chopping the color code on the right.
        let row_256 = format_sidebar_row_preserving_value(
            "    ",
            "Input Box Unfocused Text",
            "Color 234",
            36,
        );
        assert!(
            row_256.ends_with("Color 234"),
            "Color code must remain intact (got: {:?})",
            row_256
        );
        assert!(unicode_width::UnicodeWidthStr::width(row_256.as_str()) <= 36);

        let row_hex =
            format_sidebar_row_preserving_value("    ", "Input Box Focused Text", "#1a2b3c", 32);
        assert!(
            row_hex.ends_with("#1a2b3c"),
            "Hex code must remain intact (got: {:?})",
            row_hex
        );
        assert!(unicode_width::UnicodeWidthStr::width(row_hex.as_str()) <= 32);
    }

    #[test]
    fn test_sidebar_token_line_alignment_marquee_and_swatch() {
        assert_eq!(sidebar_width(80), 36);
        assert_eq!(sidebar_width(120), 50);

        let max_w = 39;
        let line_short = build_sidebar_token_line(
            "    ",
            "Modal Cancel Button",
            "Color 8",
            max_w,
            false,
            0,
            " ",
            4,
            Style::default(),
            Some(Color::Indexed(8)),
            None,
        );
        let line_long_unsel = build_sidebar_token_line(
            "    ",
            "Input Box Unfocused Text",
            "Color 244",
            max_w,
            false,
            0,
            " ",
            4,
            Style::default(),
            Some(Color::Indexed(244)),
            None,
        );
        let line_long_sel_t0 = build_sidebar_token_line(
            "  ▶ ",
            "Input Box Unfocused Text",
            "Color 244",
            max_w,
            true,
            0,
            " ",
            4,
            Style::default(),
            Some(Color::Indexed(244)),
            None,
        );
        let line_long_sel_t5 = build_sidebar_token_line(
            "  ▶ ",
            "Input Box Unfocused Text",
            "Color 244",
            max_w,
            true,
            5,
            " ",
            4,
            Style::default(),
            Some(Color::Indexed(244)),
            None,
        );

        let text_of = |l: &Line| -> String { l.spans.iter().map(|s| s.content.as_ref()).collect() };
        let s_short = text_of(&line_short);
        let s_unsel = text_of(&line_long_unsel);
        let s_sel0 = text_of(&line_long_sel_t0);
        let s_sel5 = text_of(&line_long_sel_t5);

        // Values start at the exact same visual column across short and long labels
        let vis_col = |s: &str, needle: &str| -> usize {
            let idx = s.find(needle).expect("needle not found");
            unicode_width::UnicodeWidthStr::width(&s[..idx])
        };
        assert_eq!(
            vis_col(&s_short, "Color 8"),
            vis_col(&s_unsel, "Color 244"),
            "Color values must align vertically:\n{}\n{}",
            s_short,
            s_unsel
        );
        // Selected marquee scrolls ONLY the label; cursor, value, and swatch stay fixed
        assert_eq!(vis_col(&s_sel0, "Color 244"), vis_col(&s_sel5, "Color 244"));
        assert!(s_sel0.starts_with("  ▶ ") && s_sel5.starts_with("  ▶ "));
        assert!(s_sel0.ends_with(" ██") && s_sel5.ends_with(" ██"));
        assert_ne!(s_sel0, s_sel5, "Selected long label should marquee");

        // Swatch span carries the token's resolved foreground color
        let swatch_span = line_long_sel_t0.spans.last().unwrap();
        assert_eq!(swatch_span.content.as_ref(), "██");
        assert_eq!(swatch_span.style.fg, Some(Color::Indexed(244)));

        // Transparent (Color::Reset) renders ░░
        let line_trans = build_sidebar_token_line(
            "    ",
            "Background",
            "Transparent",
            max_w,
            false,
            0,
            " ",
            4,
            Style::default(),
            Some(Color::Reset),
            None,
        );
        assert_eq!(line_trans.spans.last().unwrap().content.as_ref(), "░░");
    }

    #[test]
    fn test_menu_preview_and_hit_test_follow_selected_html_layout() {
        let defaults_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../defaults");
        let area = Rect::new(30, 0, 64, 24);
        let styles = ResolvedThemeStyles::default();
        let mut wp = None;

        let find_substr = |buf: &Buffer, needle: &str| -> (u16, u16) {
            for y in area.y..area.y + area.height {
                let mut row_str = String::new();
                let mut col_starts: Vec<(usize, u16)> = Vec::new();
                for x in area.x..area.x + area.width {
                    col_starts.push((row_str.len(), x));
                    row_str.push_str(buf[(x, y)].symbol());
                }
                if let Some(byte_idx) = row_str.find(needle) {
                    let x = col_starts
                        .iter()
                        .rev()
                        .find(|(b, _)| *b <= byte_idx)
                        .map(|(_, x)| *x)
                        .unwrap_or(area.x);
                    return (x, y);
                }
            }
            panic!("Could not find {needle:?} in rendered preview buffer");
        };

        // 1. RTL layout: indicator mirrors to the right side, « mirrors to left
        let (rtl, warn) =
            load_named_menu_layout(Some("menu-rtl"), Some(defaults_dir.as_path()), None);
        assert!(warn.is_none());
        let mut rtl_buf = Buffer::empty(area);
        render_preview_pane_with_layout(
            area,
            &mut rtl_buf,
            PreviewMode::Menu,
            &styles,
            &styles,
            &styles,
            &mut wp,
            &rtl,
        );
        let (arrow_x, arrow_y) = find_substr(&rtl_buf, "«");
        assert_eq!(
            hit_test_preview_with_styles(arrow_x, arrow_y, area, PreviewMode::Menu, &styles, &rtl)
                .map(|(k, ..)| k),
            Some("accent")
        );
        let ind_sym = styles.indicator_symbol.trim();
        let (ind_x, ind_y) = find_substr(&rtl_buf, ind_sym);
        assert_eq!(
            hit_test_preview_with_styles(ind_x, ind_y, area, PreviewMode::Menu, &styles, &rtl)
                .map(|(k, ..)| k),
            Some("indicator")
        );
        let (status_x, status_y) = find_substr(&rtl_buf, "16:56:00");
        assert_eq!(
            hit_test_preview_with_styles(
                status_x,
                status_y,
                area,
                PreviewMode::Menu,
                &styles,
                &rtl
            )
            .map(|(k, ..)| k),
            Some("gutter")
        );
        let (help_x, help_y) = find_substr(&rtl_buf, "[ENTER]");
        assert_eq!(
            hit_test_preview_with_styles(help_x, help_y, area, PreviewMode::Menu, &styles, &rtl)
                .map(|(k, ..)| k),
            Some("help_text")
        );

        // 2. Centered layout: inset card hits background outside, indicator inside
        let (centered, warn) =
            load_named_menu_layout(Some("menu-centered"), Some(defaults_dir.as_path()), None);
        assert!(warn.is_none());
        let wide_area = Rect::new(30, 0, 100, 30);
        let mut c_buf = Buffer::empty(wide_area);
        render_preview_pane_with_layout(
            wide_area,
            &mut c_buf,
            PreviewMode::Menu,
            &styles,
            &styles,
            &styles,
            &mut wp,
            &centered,
        );
        let mut c_ind_pos = None;
        for y in wide_area.y..wide_area.y + wide_area.height {
            let row_str: String = (wide_area.x..wide_area.x + wide_area.width)
                .map(|x| c_buf[(x, y)].symbol())
                .collect();
            if let Some(byte_idx) = row_str.find(ind_sym) {
                let col_off = row_str[..byte_idx].chars().count() as u16;
                c_ind_pos = Some((wide_area.x + col_off, y));
                break;
            }
        }
        let (c_ind_x, c_ind_y) = c_ind_pos.expect("indicator must render inside centered card");
        assert_eq!(
            hit_test_preview_with_styles(
                wide_area.x + 2,
                c_ind_y,
                wide_area,
                PreviewMode::Menu,
                &styles,
                &centered,
            )
            .map(|(k, ..)| k),
            Some("background")
        );
        assert_eq!(
            hit_test_preview_with_styles(
                c_ind_x,
                c_ind_y,
                wide_area,
                PreviewMode::Menu,
                &styles,
                &centered,
            )
            .map(|(k, ..)| k),
            Some("indicator")
        );

        // 3. Compact layout: 0 top padding puts active item at area.y + 1
        let (compact, warn) =
            load_named_menu_layout(Some("menu-compact"), Some(defaults_dir.as_path()), None);
        assert!(warn.is_none());
        let mut cmp_buf = Buffer::empty(area);
        render_preview_pane_with_layout(
            area,
            &mut cmp_buf,
            PreviewMode::Menu,
            &styles,
            &styles,
            &styles,
            &mut wp,
            &compact,
        );
        let (cmp_ind_x, cmp_ind_y) = find_substr(&cmp_buf, ind_sym);
        assert_eq!(cmp_ind_y, area.y + 1);
        assert_eq!(
            hit_test_preview_with_styles(
                cmp_ind_x,
                cmp_ind_y,
                area,
                PreviewMode::Menu,
                &styles,
                &compact,
            )
            .map(|(k, ..)| k),
            Some("indicator")
        );

        // 4. Top-status layout: full-width status on top, full-width help on bottom
        let (top_status, warn) =
            load_named_menu_layout(Some("menu-top-status"), Some(defaults_dir.as_path()), None);
        assert!(warn.is_none());
        let mut ts_buf = Buffer::empty(area);
        render_preview_pane_with_layout(
            area,
            &mut ts_buf,
            PreviewMode::Menu,
            &styles,
            &styles,
            &styles,
            &mut wp,
            &top_status,
        );
        let (ts_status_x, ts_status_y) = find_substr(&ts_buf, "16:56:00");
        assert_eq!(ts_status_y, area.y + 1);
        assert_eq!(
            hit_test_preview_with_styles(
                ts_status_x,
                ts_status_y,
                area,
                PreviewMode::Menu,
                &styles,
                &top_status,
            )
            .map(|(k, ..)| k),
            Some("gutter")
        );
        let (ts_ind_x, ts_ind_y) = find_substr(&ts_buf, ind_sym);
        assert_eq!(
            hit_test_preview_with_styles(
                ts_ind_x,
                ts_ind_y,
                area,
                PreviewMode::Menu,
                &styles,
                &top_status,
            )
            .map(|(k, ..)| k),
            Some("indicator")
        );
        let (ts_help_x, ts_help_y) = find_substr(&ts_buf, "[ENTER]");
        assert_eq!(
            hit_test_preview_with_styles(
                ts_help_x,
                ts_help_y,
                area,
                PreviewMode::Menu,
                &styles,
                &top_status,
            )
            .map(|(k, ..)| k),
            Some("help_text")
        );

        // 5. Horizontal carousel layout: active item, decoupled Active Tag, and │ divider
        let (carousel_h, warn) = load_named_menu_layout(
            Some("menu-carousel-h-centered"),
            Some(defaults_dir.as_path()),
            None,
        );
        assert!(warn.is_none());
        let mut ch_buf = Buffer::empty(area);
        render_preview_pane_with_layout(
            area,
            &mut ch_buf,
            PreviewMode::Menu,
            &styles,
            &styles,
            &styles,
            &mut wp,
            &carousel_h,
        );
        let (ch_hl_x, ch_hl_y) = find_substr(&ch_buf, "Launch");
        assert_eq!(
            hit_test_preview_with_styles(
                ch_hl_x,
                ch_hl_y,
                area,
                PreviewMode::Menu,
                &styles,
                &carousel_h,
            )
            .map(|(k, ..)| k),
            Some("highlight_text")
        );
        let (ch_tag_x, ch_tag_y) = find_substr(&ch_buf, "Active Tag");
        assert_eq!(
            hit_test_preview_with_styles(
                ch_tag_x,
                ch_tag_y,
                area,
                PreviewMode::Menu,
                &styles,
                &carousel_h,
            )
            .map(|(k, ..)| k),
            Some("accent")
        );
    }

    #[test]
    fn test_big_font_widget_hit_test_returns_token_not_background() {
        let html = r#"<!DOCTYPE html>
<html lang="en" dir="ltr">
<head><meta charset="UTF-8" /><title>Test</title></head>
<body border="theme" shadow="false" padding="0">
  <table width="100%" height="100%">
    <tbody id="clock" height="3">
      <tr>
        <td align="center"><object type="clock" format="24h" seconds="false" font="mini" date="false" token="title" /></td>
      </tr>
    </tbody>
    <tbody id="banner" height="3">
      <tr>
        <td align="center"><object type="banner" font="mini" text="HI" /></td>
      </tr>
    </tbody>
    <tbody id="menu" flex="1">
      <tr data-for="item">
        <td data-slot="icon" width="4"></td>
        <td data-slot="label" flex="1"></td>
        <td data-slot="shortcut" width="8"></td>
      </tr>
    </tbody>
    <tbody id="gutter" height="1">
      <tr><td data-slot="help" flex="1"></td></tr>
    </tbody>
  </table>
</body>
</html>"#;
        let tpl = bashmenu_tui::parse_layout_template("menu-big-hit", html)
            .expect("custom big-font layout must parse");
        let styles = ResolvedThemeStyles::default();
        let area = Rect::new(0, 0, 72, 20);

        // Inside the clock section (row 2 is inside the top 3-row clock band)
        let clock_hit = hit_test_preview_with_styles(
            area.x + 20,
            area.y + 2,
            area,
            PreviewMode::Menu,
            &styles,
            &tpl,
        )
        .map(|(k, ..)| k);
        assert_eq!(clock_hit, Some("title"));
        let clock_ex_hit =
            themeedit_cli::hit_test_menu_preview_ex(area.x + 20, area.y + 2, area, &styles, &tpl);
        assert!(
            matches!(
                clock_ex_hit,
                Some(themeedit_cli::MenuPreviewHit::ClockWidget(ref cid, "title", ..)) if cid == "clock"
            ),
            "expected ClockWidget(\"clock\", \"title\", ..) hit even for title-colored clock, got {clock_ex_hit:?}"
        );

        // Inside the banner section without explicit token defaults to "accent"
        let banner_hit = hit_test_preview_with_styles(
            area.x + 20,
            area.y + 5,
            area,
            PreviewMode::Menu,
            &styles,
            &tpl,
        )
        .map(|(k, ..)| k);
        assert_eq!(banner_hit, Some("accent"));
    }

    #[test]
    fn multi_clock_in_single_tbody_hits_distinct_ids() {
        let html = r##"<!DOCTYPE html><html><body><table>
            <tbody height="auto">
                <tr>
                    <td><object id="nyc" type="clock" font="system" token="title" timezone="America/New_York" /></td>
                    <td><object id="tokyo" type="clock" font="system" token="highlight" timezone="Asia/Tokyo" /></td>
                </tr>
            </tbody>
            <tbody id="menu" flex="1"></tbody>
        </table></body></html>"##;
        let tpl = bashmenu_tui::parse_layout_template("multi-clock-hit", html).expect("parse");
        let styles = ResolvedThemeStyles::default();
        let area = Rect::new(0, 0, 72, 20);

        let left_hit =
            themeedit_cli::hit_test_menu_preview_ex(area.x + 6, area.y + 1, area, &styles, &tpl);
        let right_hit =
            themeedit_cli::hit_test_menu_preview_ex(area.x + 50, area.y + 1, area, &styles, &tpl);
        assert!(
            matches!(
                left_hit,
                Some(themeedit_cli::MenuPreviewHit::ClockWidget(ref cid, "title", ..)) if cid == "nyc"
            ),
            "expected left clock hit 'nyc', got {left_hit:?}"
        );
        assert!(
            matches!(
                right_hit,
                Some(themeedit_cli::MenuPreviewHit::ClockWidget(ref cid, "highlight", ..)) if cid == "tokyo"
            ),
            "expected right clock hit 'tokyo', got {right_hit:?}"
        );
    }
}

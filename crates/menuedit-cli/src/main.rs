//! Visual split-screen menu tree editor for `bashmenu.mnu`.

use anyhow::Result;
use bashmenu_core::{
    interpolate_placeholders, load_config, load_menu, render_placeholder_help_text,
    run_glyphs_search, save_menu, t, MacroContext, MenuItem, MenuSchema, ToastNotification,
    ToastSeverity,
};
use bashmenu_tui::{
    active_layouts_config_dir, compute_modal_inner, draw_box_drop_shadow, get_marquee_slice,
    install_panic_hook, load_named_menuedit_inspector_layout, load_named_menuedit_layout,
    resolve_layout_token, solve_menuedit_inspector_layout, solve_menuedit_layout, solve_row_cells,
    AsciiGridModal, BorderSpec, CellEval, ConfirmModal, FilePickerModal, HelpModal, InputModal,
    MarqueeTracker, OverflowMode, RadioModal, ResolvedThemeStyles, SectionBorder, TerminalGuard,
    ThemeActivity, ToastRack,
};
use clap::Parser;
use crossterm::event::{Event, KeyCode, KeyModifiers, MouseButton, MouseEventKind};
use menuedit_cli::{
    build_inspector_data, delete_item, export_menu_schema, find_item_mut, find_node_path,
    flatten_tree, get_type_badge, import_menu_schema, indent_item, insert_item_after,
    insert_item_into_submenu, move_down_sibling, move_up_sibling, mutate_item_type, outdent_item,
    slugify_export_filename, toggle_all_nodes, truncate_left_with_ellipsis, BrowseTarget,
    ExportScope, ImportPlacement, ImportWrapMode, InspectorPropertyKind, ItemEditModal,
    ItemEditResult, ItemTypePickerModal,
};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Widget};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;
use unicode_width::UnicodeWidthStr;

/// Action identifiers triggered via keyboard shortcuts or mouse clicks on the footer gutter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MenuEditFooterAction {
    /// Show contextual help dialog
    Help,
    /// Toggle expansion of all submenu containers
    ToggleAll,
    /// Open ASCII table symbol picker
    Ascii,
    /// Open glyphs / Nerd Fonts search dialog
    Glyphs,
    /// Open dynamic macro placeholders reference
    Placeholders,
    /// Import menu items from an external `.mnu` file (F6)
    Import,
    /// Export selected folder/item or entire menu to a `.mnu` file (F7)
    Export,
    /// Add a new menu item
    Add,
    /// Duplicate selected menu item in-place below it
    Duplicate,
    /// Edit the selected menu item properties
    Edit,
    /// Change selected menu item type
    Type,
    /// Expand or collapse current submenu node
    Toggle,
    /// Delete selected menu item
    Delete,
    /// Move selected item downward in sibling order
    MoveDown,
    /// Move selected item upward in sibling order
    MoveUp,
    /// Indent selected item (nest under previous sibling)
    Indent,
    /// Outdent selected item (promote to parent container)
    Outdent,
    /// Save menu configuration to disk
    Save,
    /// Exit the menu editor
    Exit,
}

/// Hit-testing region for mouse clicks on the footer help gutter.
#[derive(Clone, Copy)]
struct FooterHitRegion {
    /// Zero-based vertical row index
    row: u16,
    /// Starting terminal column index (inclusive)
    start_x: u16,
    /// Ending terminal column index (exclusive)
    end_x: u16,
    /// Target action triggered by clicking inside this region
    action: MenuEditFooterAction,
}

/// Command-line argument configuration for the Menu Editor (`menuedit`).
#[derive(Parser, Debug)]
#[command(
    name = "menuedit",
    author,
    version = bashmenu_core::FULL_VERSION,
    about = "Interactive visual menu editor with side-by-side tree and property inspector"
)]
struct Cli {
    /// Path to menu definition file
    #[arg(short, long)]
    file: Option<PathBuf>,

    /// Load and save menu files in current working directory
    #[arg(long)]
    local: bool,

    /// Load and save menu files strictly in repository defaults directory
    #[arg(long)]
    repo: bool,

    /// Selected item path (comma-separated indices, e.g. "0,2")
    #[arg(long)]
    select_path: Option<String>,

    /// Selected item label or title to focus
    #[arg(long)]
    select_title: Option<String>,

    /// Hierarchical title chain for deep node resolution (comma or > separated)
    #[arg(long)]
    title_chain: Option<String>,

    /// Launch in Keyboard Shortcuts editor mode (`shortcuts.yml`)
    #[arg(long)]
    shortcuts: bool,

    /// Interactively merge a user menu with an upstream vanilla template
    #[arg(long)]
    merge: bool,

    /// User menu file for merge mode (defaults to user's bashmenu.mnu)
    #[arg(long)]
    user_menu: Option<PathBuf>,

    /// Vanilla / upstream template menu file for merge mode (defaults to repo or installed vanilla bashmenu.mnu)
    #[arg(long)]
    vanilla_menu: Option<PathBuf>,

    /// Destination file for merged menu (defaults to user_menu)
    #[arg(long)]
    output_menu: Option<PathBuf>,

    /// Create a backup file at this path before writing merged menu
    #[arg(long)]
    backup: Option<PathBuf>,

    /// Automatically accept defaults in non-interactive mode
    #[arg(short = 'y', long = "yes")]
    yes: bool,

    /// HTML layout template name (e.g. `menuedit` or custom file in `layouts/`)
    #[arg(long)]
    layout: Option<String>,

    /// Override interface display locale
    #[arg(short = 'L', long = "locale")]
    locale: Option<String>,

    /// Debug mode: load configuration normally, but block all saves
    #[arg(short = 'N', long = "no-save")]
    no_save: bool,
}

/// Computes the usable inner content area of a pane given its `SectionBorder`.
fn pane_inner_rect(rect: Rect, border: SectionBorder) -> Rect {
    match border {
        SectionBorder::None => rect,
        SectionBorder::Top => Rect::new(
            rect.x,
            rect.y.saturating_add(1),
            rect.width,
            rect.height.saturating_sub(1),
        ),
        SectionBorder::Bottom => {
            Rect::new(rect.x, rect.y, rect.width, rect.height.saturating_sub(1))
        }
        SectionBorder::Left => Rect::new(
            rect.x.saturating_add(1),
            rect.y,
            rect.width.saturating_sub(1),
            rect.height,
        ),
        SectionBorder::Right => {
            Rect::new(rect.x, rect.y, rect.width.saturating_sub(1), rect.height)
        }
        SectionBorder::Theme
        | SectionBorder::Single
        | SectionBorder::Double
        | SectionBorder::Rounded => Rect::new(
            rect.x.saturating_add(1),
            rect.y.saturating_add(1),
            rect.width.saturating_sub(2),
            rect.height.saturating_sub(2),
        ),
    }
}

/// Renders a pane border box (if enabled) around `rect`.
fn render_pane_border(
    rect: Rect,
    border: SectionBorder,
    title: &str,
    styles: &ResolvedThemeStyles,
    buf: &mut ratatui::buffer::Buffer,
) {
    if rect.width == 0 || rect.height == 0 {
        return;
    }
    let border_type = match border {
        SectionBorder::None => return,
        SectionBorder::Top => {
            buf.set_string(
                rect.x,
                rect.y,
                "─".repeat(rect.width as usize),
                Style::default().fg(styles.inner_border),
            );
            return;
        }
        SectionBorder::Bottom => {
            buf.set_string(
                rect.x,
                rect.y + rect.height.saturating_sub(1),
                "─".repeat(rect.width as usize),
                Style::default().fg(styles.inner_border),
            );
            return;
        }
        SectionBorder::Left => {
            let st = Style::default().fg(styles.inner_border);
            for y in rect.y..rect.y.saturating_add(rect.height) {
                buf.set_string(rect.x, y, &styles.borders.border_vertical_left, st);
            }
            return;
        }
        SectionBorder::Right => {
            let st = Style::default().fg(styles.inner_border);
            let right_x = rect.x + rect.width.saturating_sub(1);
            for y in rect.y..rect.y.saturating_add(rect.height) {
                buf.set_string(right_x, y, &styles.borders.border_vertical_right, st);
            }
            return;
        }
        SectionBorder::Theme | SectionBorder::Single => BorderType::Plain,
        SectionBorder::Double => BorderType::Double,
        SectionBorder::Rounded => BorderType::Rounded,
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(border_type)
        .title(title)
        .title_style(styles.title)
        .border_style(Style::default().fg(styles.inner_border));
    block.render(rect, buf);
}

fn resolve_menu_path(target: &Path, local: bool) -> PathBuf {
    bashmenu_core::resolve_path_with_local(target, local)
}

/// Represents the active child modal spawned within an item editor modal.
enum ChildModal {
    /// Item type selection modal.
    TypePicker(ItemTypePickerModal),
    /// File / directory picker modal with target field indicator.
    FilePicker(FilePickerModal, BrowseTarget),
    /// Contextual help display modal.
    Help(HelpModal),
    /// ASCII table character picker modal.
    AsciiPicker(AsciiGridModal),
    /// Search modal for glyphs / nerd fonts.
    GlyphSearch(InputModal),
}

/// Represents the top-level active modal dialog currently being presented in the menu editor.
enum ActiveModal {
    /// No modal active; tree editor interaction enabled.
    None,
    /// Type picker modal with optional target item path.
    TypePicker(ItemTypePickerModal, Option<Vec<usize>>), // (modal, target_path)
    /// Full item configuration and editing modal.
    ItemEdit(Box<ItemEditModal>, Vec<usize>, Option<Box<ChildModal>>),
    /// Delete item confirmation modal.
    ConfirmDelete(ConfirmModal, Vec<usize>), // (modal, target_path)
    /// Unsaved changes exit confirmation modal.
    ConfirmExit(ConfirmModal),
    /// Global help dialog modal.
    Help(HelpModal),
    /// ASCII symbol picker modal.
    AsciiPicker(AsciiGridModal),
    /// Glyph search input modal.
    GlyphSearch(InputModal),
    /// Export scope chooser (`SelectedNode` vs `EntireMenu`).
    ExportScopePicker(RadioModal),
    /// Export destination Save As file picker with staged schema.
    ExportFilePicker(FilePickerModal, MenuSchema),
    /// Export overwrite confirmation when the chosen destination file already exists.
    ExportOverwriteConfirm(ConfirmModal, PathBuf, MenuSchema),
    /// Import source `.mnu` file picker.
    ImportFilePicker(FilePickerModal),
    /// Import placement & wrap mode chooser with parsed schema.
    ImportPlacementPicker(RadioModal, MenuSchema),
}

fn get_footer_items() -> [(String, MenuEditFooterAction); 19] {
    [
        (
            format!("[F1] {}", t!("common.gutters.help")),
            MenuEditFooterAction::Help,
        ),
        (
            format!("[F2] {}", t!("menuedit.gutter_toggle_all")),
            MenuEditFooterAction::ToggleAll,
        ),
        (
            format!("[F3] {}", t!("menuedit.gutter_ascii")),
            MenuEditFooterAction::Ascii,
        ),
        (
            format!("[F4] {}", t!("menuedit.gutter_glyphs")),
            MenuEditFooterAction::Glyphs,
        ),
        (
            format!("[F5] {}", t!("menuedit.gutter_placeholders")),
            MenuEditFooterAction::Placeholders,
        ),
        (
            format!("[F6] {}", t!("menuedit.gutter_import")),
            MenuEditFooterAction::Import,
        ),
        (
            format!("[F7] {}", t!("menuedit.gutter_export")),
            MenuEditFooterAction::Export,
        ),
        (
            format!("[a] {}", t!("menuedit.gutter_add")),
            MenuEditFooterAction::Add,
        ),
        (
            format!("[d] {}", t!("menuedit.gutter_duplicate")),
            MenuEditFooterAction::Duplicate,
        ),
        (
            format!("[e/ENTER] {}", t!("common.gutters.edit")),
            MenuEditFooterAction::Edit,
        ),
        (
            format!("[t] {}", t!("menuedit.gutter_type")),
            MenuEditFooterAction::Type,
        ),
        (
            format!("[SPACE] {}", t!("menuedit.gutter_toggle")),
            MenuEditFooterAction::Toggle,
        ),
        (
            format!("[DEL] {}", t!("common.buttons.delete")),
            MenuEditFooterAction::Delete,
        ),
        (
            format!("[m] {}", t!("menuedit.gutter_move_down")),
            MenuEditFooterAction::MoveDown,
        ),
        (
            format!("[M] {}", t!("menuedit.gutter_move_up")),
            MenuEditFooterAction::MoveUp,
        ),
        (
            format!("[>] {}", t!("menuedit.gutter_indent")),
            MenuEditFooterAction::Indent,
        ),
        (
            format!("[<] {}", t!("menuedit.gutter_outdent")),
            MenuEditFooterAction::Outdent,
        ),
        (
            format!("[s] {}", t!("common.buttons.save")),
            MenuEditFooterAction::Save,
        ),
        (
            format!("[ESC/q] {}", t!("common.gutters.quit")),
            MenuEditFooterAction::Exit,
        ),
    ]
}

/// Builds the localized `clap::Command` for `menuedit`.
fn build_cli_command() -> clap::Command {
    use clap::CommandFactory;
    Cli::command()
        .about(t!("cli.menuedit.about"))
        .help_template(t!("cli.help_template"))
        .disable_help_flag(true)
        .disable_version_flag(true)
        .mut_arg("file", |a| a.help(t!("cli.menuedit.file")))
        .mut_arg("local", |a| a.help(t!("cli.menuedit.local")))
        .mut_arg("repo", |a| a.help(t!("cli.bashmenu.repo")))
        .mut_arg("select_path", |a| a.help(t!("cli.menuedit.select_path")))
        .mut_arg("select_title", |a| a.help(t!("cli.menuedit.select_title")))
        .mut_arg("title_chain", |a| a.help(t!("cli.menuedit.title_chain")))
        .mut_arg("shortcuts", |a| a.help(t!("cli.menuedit.shortcuts")))
        .mut_arg("merge", |a| a.help(t!("cli.menuedit.merge")))
        .mut_arg("user_menu", |a| a.help(t!("cli.menuedit.user_menu")))
        .mut_arg("vanilla_menu", |a| a.help(t!("cli.menuedit.vanilla_menu")))
        .mut_arg("output_menu", |a| a.help(t!("cli.menuedit.output_menu")))
        .mut_arg("backup", |a| a.help(t!("cli.menuedit.backup")))
        .mut_arg("yes", |a| a.help(t!("cli.menuedit.yes")))
        .mut_arg("layout", |a| a.help(t!("cli.menuedit.layout")))
        .mut_arg("locale", |a| a.help(t!("cli.menuedit.locale")))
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

/// Entry point for the Menu Editor TUI application (`menuedit`).
fn main() -> Result<()> {
    install_panic_hook();

    bashmenu_core::preinit_locale_from_args(false);
    let matches = build_cli_command().get_matches();
    let cli =
        <Cli as clap::FromArgMatches>::from_arg_matches(&matches).unwrap_or_else(|e| e.exit());
    bashmenu_core::init_runtime_path_mode(cli.local, cli.repo);
    bashmenu_core::init_no_save_mode(cli.no_save);
    let cfg_path = bashmenu_core::resolve_app_path(Path::new("bashmenu.yml"));
    let cfg = load_config(&cfg_path).ok();

    bashmenu_core::init_locale_from_env(
        cli.locale.as_deref(),
        cfg.as_ref().and_then(|c| c.settings.locale.as_deref()),
    );

    if cli.merge {
        let user_menu = if let Some(ref u) = cli.user_menu {
            resolve_menu_path(u, cli.local)
        } else if let Some(ref f) = cli.file {
            resolve_menu_path(f, cli.local)
        } else {
            bashmenu_core::resolve_app_path("bashmenu.mnu")
        };

        let vanilla_menu = if let Some(ref v) = cli.vanilla_menu {
            resolve_menu_path(v, cli.local)
        } else {
            bashmenu_core::resolve_app_path("bashmenu.mnu")
        };

        let output_menu = cli
            .output_menu
            .as_ref()
            .map(|o| resolve_menu_path(o, cli.local))
            .unwrap_or_else(|| user_menu.clone());

        let backup_menu = cli.backup.as_ref().map(|b| resolve_menu_path(b, cli.local));

        return menuedit_cli::run_merge_wizard(
            &user_menu,
            &vanilla_menu,
            &output_menu,
            backup_menu.as_deref(),
            cli.yes,
        );
    }

    if cli.shortcuts {
        let sp = if let Some(ref f) = cli.file {
            resolve_menu_path(f, cli.local)
        } else {
            bashmenu_core::resolve_shortcuts_path(cli.local)
        };
        return menuedit_cli::run_shortcut_editor_with_layout(sp, cli.layout.as_deref());
    }
    let menu_path = if let Some(ref f) = cli.file {
        resolve_menu_path(f, cli.local)
    } else {
        bashmenu_core::resolve_app_path("bashmenu.mnu")
    };
    let mut menu = if menu_path.exists() {
        load_menu(&menu_path).unwrap_or_default()
    } else {
        MenuSchema::default()
    };

    let themes_path = bashmenu_core::resolve_app_path(Path::new("bashmenu.themes"));
    let themes = bashmenu_core::load_themes(&themes_path).ok();
    let use_nerd = cfg
        .as_ref()
        .and_then(|c| c.settings.use_nerd_fonts)
        .unwrap_or(true);
    let active_theme = cfg.as_ref().and_then(|c| {
        if bashmenu_core::is_default_theme_spec(&c.theme) {
            None
        } else {
            themes.as_ref()?.get(&c.theme)
        }
    });
    let styles = active_theme
        .map(|t| ResolvedThemeStyles::from_theme_for_activity(t, use_nerd, ThemeActivity::MenuEdit))
        .unwrap_or_else(ResolvedThemeStyles::builtin_default);
    let modal_styles = active_theme
        .map(|t| ResolvedThemeStyles::from_theme_for_activity(t, use_nerd, ThemeActivity::Modals))
        .unwrap_or_else(ResolvedThemeStyles::builtin_default);
    let toast_styles = active_theme
        .map(|t| ResolvedThemeStyles::from_theme_for_activity(t, use_nerd, ThemeActivity::Toasts))
        .unwrap_or_else(ResolvedThemeStyles::builtin_default);
    let mut guard = TerminalGuard::init()?;

    let mut toast_rack = ToastRack::new();
    let requested_layout = cli
        .layout
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            cfg.as_ref()
                .and_then(|c| c.settings.menuedit_layout.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .or_else(|| {
            active_theme
                .and_then(|t| t.menuedit_layout.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        });
    let layouts_dir = active_layouts_config_dir();
    let (active_layout, layout_warn) =
        load_named_menuedit_layout(requested_layout, layouts_dir.as_deref(), None);
    bashmenu_tui::init_active_modal_layouts(cfg.as_ref().map(|c| &c.settings), active_theme);
    if let Some(warn) = layout_warn {
        toast_rack.add(ToastNotification {
            title: Some("Layout Warning".to_string()),
            message: warn,
            severity: ToastSeverity::Warning,
            timeout_secs: 4.0,
        });
    }
    let probe_geom = solve_menuedit_layout(
        Rect::new(0, 0, 120, 40),
        &active_layout,
        bashmenu_core::active_locale_dir(),
        false,
    );
    let (active_inspector_layout, inspector_warn) = load_named_menuedit_inspector_layout(
        &probe_geom.inspector_src,
        layouts_dir.as_deref(),
        None,
    );
    if let Some(warn) = inspector_warn {
        toast_rack.add(ToastNotification {
            title: Some("Inspector Layout Warning".to_string()),
            message: warn,
            severity: ToastSeverity::Warning,
            timeout_secs: 4.0,
        });
    }
    let mut expanded_paths = HashSet::new();
    let mut selected_node_idx = 0;

    // Resolve initial focus if specified via CLI flags
    if let Some(target_path) = find_node_path(
        &menu,
        cli.select_path.as_deref(),
        cli.select_title.as_deref(),
        cli.title_chain.as_deref(),
    ) {
        for len in 1..target_path.len() {
            expanded_paths.insert(target_path[..len].to_vec());
        }
        let init_nodes = flatten_tree(&menu, &expanded_paths);
        if let Some(pos) = init_nodes.iter().position(|n| n.path == target_path) {
            selected_node_idx = pos;
        }
    }
    let mut tree_scroll = 0;
    let mut inspector_scroll = 0;
    let mut is_modified = false;
    let mut active_modal = ActiveModal::None;
    let hover_duration = std::time::Duration::from_secs_f64(
        cfg.as_ref()
            .map(|c| c.help_gutter_delay())
            .unwrap_or(4.0)
            .max(0.0),
    );
    let mut footer_hover = bashmenu_tui::HelpGutterHover::with_duration(hover_duration);
    let marquee_interval = cfg
        .as_ref()
        .map(|c| c.settings.marquee_speed_duration())
        .unwrap_or_else(|| Duration::from_millis(250));
    let mut last_marquee_tick = std::time::Instant::now();
    let mut marquee_tracker = MarqueeTracker::default();
    let mut last_selected_idx = selected_node_idx;
    let mut need_redraw = true;
    let mut coalesced_events: usize = 0;
    let mut last_size = (0u16, 0u16);
    let mut footer_hit_regions: Vec<FooterHitRegion> = Vec::new();
    let mut visible_nodes = Vec::new();
    let mut cached_area = Rect::default();
    let mut cached_geom = solve_menuedit_layout(
        Rect::new(0, 0, 80, 24),
        &active_layout,
        bashmenu_core::active_locale_dir(),
        false,
    );
    let mut cached_has_hidden = false;
    let mut cached_tree_inner = pane_inner_rect(cached_geom.tree_rect, cached_geom.tree_border);
    let mut cached_max_tree_rows = cached_tree_inner.height as usize;

    loop {
        if selected_node_idx != last_selected_idx {
            marquee_tracker.reset();
            last_marquee_tick = std::time::Instant::now();
            last_selected_idx = selected_node_idx;
            need_redraw = true;
        }
        let size = guard.terminal_mut().size()?;
        if (size.width, size.height) != last_size {
            last_size = (size.width, size.height);
            need_redraw = true;
        }

        if need_redraw {
            let area = Rect::new(0, 0, size.width, size.height);
            let locale_dir = bashmenu_core::active_locale_dir();

            visible_nodes = flatten_tree(&menu, &expanded_paths);
            if !visible_nodes.is_empty() && selected_node_idx >= visible_nodes.len() {
                selected_node_idx = visible_nodes.len() - 1;
            }

            let items_all = get_footer_items();
            let all_labels: Vec<&str> = items_all.iter().map(|(lbl, _)| lbl.as_str()).collect();
            let normal_geom = solve_menuedit_layout(area, &active_layout, locale_dir, false);
            let normal_footer_w = normal_geom.footer_rect.map_or(0, |r| r.width as usize);
            let has_hidden = normal_footer_w > 0
                && bashmenu_tui::has_hidden_gutter_text(&all_labels, normal_footer_w, 2);
            let is_expanded = footer_hover.is_expanded() && has_hidden && area.height >= 12;
            let geom = if is_expanded {
                solve_menuedit_layout(area, &active_layout, locale_dir, true)
            } else {
                normal_geom
            };

            let tree_inner = pane_inner_rect(geom.tree_rect, geom.tree_border);
            let max_tree_rows = tree_inner.height as usize;
            if selected_node_idx < tree_scroll {
                tree_scroll = selected_node_idx;
            } else if selected_node_idx >= tree_scroll + max_tree_rows && max_tree_rows > 0 {
                tree_scroll = selected_node_idx.saturating_sub(max_tree_rows - 1);
            }

            cached_area = area;
            cached_geom = geom;
            cached_has_hidden = has_hidden;
            cached_tree_inner = tree_inner;
            cached_max_tree_rows = max_tree_rows;
        }

        let area = cached_area;
        let geom = &cached_geom;
        let has_hidden = cached_has_hidden;
        let tree_inner = cached_tree_inner;
        let max_tree_rows = cached_max_tree_rows;

        let defer_redraw = need_redraw
            && coalesced_events < 12
            && bashmenu_tui::poll_event(Duration::ZERO).unwrap_or(false);

        if defer_redraw {
            coalesced_events += 1;
        } else if need_redraw {
            coalesced_events = 0;
            need_redraw = false;
            let locale_dir = bashmenu_core::active_locale_dir();
            let items_all = get_footer_items();
            let all_labels: Vec<&str> = items_all.iter().map(|(lbl, _)| lbl.as_str()).collect();
            footer_hit_regions.clear();

            guard.draw(|f| {
                let buf = f.buffer_mut();

                for y in area.y..area.y + area.height {
                    for x in area.x..area.x + area.width {
                        buf[(x, y)].reset();
                        buf[(x, y)].set_bg(styles.background);
                    }
                }

                let win_rect = geom.window_rect;
                if win_rect.width == 0 || win_rect.height == 0 {
                    return;
                }

                if geom.body_shadow {
                    draw_box_drop_shadow(win_rect, area, &styles, buf);
                }

                // Root window title & border driven by menuedit.html
                let file_name = menu_path
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "bashmenu.mnu".to_string());
                let mod_str = if is_modified { " (Modified)" } else { "" };
                let title_raw = active_layout
                    .title
                    .as_deref()
                    .map(|tpl| {
                        let rendered = tpl.replace("{file}", &file_name);
                        format!("─[ {}{} ]", rendered, mod_str)
                    })
                    .unwrap_or_else(|| {
                        format!("─[ Visual Menu Editor - {}{} ]", file_name, mod_str)
                    });
                let title_max_w = (win_rect.width as usize).saturating_sub(6);
                let title_vis = UnicodeWidthStr::width(title_raw.as_str());
                let title = if title_vis > title_max_w && title_max_w > 0 {
                    get_marquee_slice(
                        &title_raw,
                        title_max_w,
                        marquee_tracker.offset,
                        &styles.marquee_char,
                        styles.marquee_gap,
                    )
                } else {
                    title_raw
                };

                if geom.body_border != BorderSpec::None {
                    let border_type = match geom.body_border {
                        BorderSpec::Double => BorderType::Double,
                        BorderSpec::Rounded => BorderType::Rounded,
                        BorderSpec::Theme | BorderSpec::Single | BorderSpec::None => {
                            BorderType::Plain
                        }
                    };
                    let root_block = Block::default()
                        .borders(Borders::ALL)
                        .border_type(border_type)
                        .title(title)
                        .title_style(styles.title)
                        .border_style(Style::default().fg(styles.border))
                        .style(Style::default().bg(styles.background));
                    root_block.render(win_rect, buf);
                }

                // Universal [X] close button on top right of the root editor window
                if win_rect.width > 6 {
                    let close_x = win_rect.x + win_rect.width - 4;
                    buf.set_string(close_x, win_rect.y, "[X]", styles.window_close_button);
                }

                if win_rect.width < 20 || win_rect.height < 8 {
                    return;
                }

                // Tree Panel (100% positioned & bordered via menuedit.html)
                let tree_title = geom
                    .tree_title
                    .as_deref()
                    .map(|t| format!("─[ {} ]", t))
                    .unwrap_or_else(|| "─[ Menu Structure ]".to_string());
                render_pane_border(geom.tree_rect, geom.tree_border, &tree_title, &styles, buf);

                let tree_text_style = resolve_layout_token(&styles, geom.tree_token.as_deref());
                let tree_active_style = resolve_layout_token(
                    &styles,
                    geom.tree_active_token.as_deref().or(Some("highlight")),
                )
                .add_modifier(Modifier::BOLD);

                let tree_content_w = tree_inner.width;
                let tree_macro_ctx = cfg
                    .as_ref()
                    .map(|c| MacroContext::new(c).with_allow_command_macros(false));
                for (idx, node) in visible_nodes
                    .iter()
                    .skip(tree_scroll)
                    .take(max_tree_rows)
                    .enumerate()
                {
                    let global_idx = tree_scroll + idx;
                    let row_y = tree_inner.y + idx as u16;
                    let is_sel = global_idx == selected_node_idx;

                    let indent = "  ".repeat(node.depth);
                    let expand_icon = if node.has_children {
                        if node.is_expanded {
                            "▼ "
                        } else {
                            "▶ "
                        }
                    } else {
                        "  "
                    };

                    let badge = get_type_badge(&node.item);
                    let row_style = if is_sel {
                        tree_active_style
                    } else {
                        tree_text_style
                    };

                    let (icon_span, label_text) = if node.item.is_divider() {
                        (Span::raw(""), "──────────────── [Divider]".to_string())
                    } else {
                        let default_icon_str = styles.default_icon.as_str();
                        let raw_icon = node
                            .item
                            .icon
                            .as_deref()
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or(default_icon_str);
                        let exp_icon = if let Some(ref ctx) = tree_macro_ctx {
                            interpolate_placeholders(raw_icon, ctx)
                        } else {
                            raw_icon.to_string()
                        };
                        let icon_slot = bashmenu_core::format_icon_slot(Some(&exp_icon), use_nerd);
                        (
                            Span::styled(icon_slot, if is_sel { row_style } else { styles.accent }),
                            node.item.label.clone(),
                        )
                    };

                    let prefix_vis =
                        node.depth * 2 + 2 + 6 + if node.item.is_divider() { 0 } else { 4 };
                    let avail_for_label = (tree_content_w as usize).saturating_sub(prefix_vis);
                    let label_vis = UnicodeWidthStr::width(label_text.as_str());
                    let disp_label = if is_sel && label_vis > avail_for_label && avail_for_label > 0
                    {
                        get_marquee_slice(
                            &label_text,
                            avail_for_label,
                            marquee_tracker.offset,
                            &styles.marquee_char,
                            styles.marquee_gap,
                        )
                    } else {
                        label_text
                    };

                    let line = Line::from(vec![
                        Span::styled(indent, row_style),
                        Span::styled(expand_icon, if is_sel { row_style } else { styles.accent }),
                        Span::styled(
                            format!("{:<5} ", badge),
                            if is_sel {
                                row_style
                            } else {
                                styles.shortcut_key
                            },
                        ),
                        icon_span,
                        Span::styled(disp_label, row_style),
                    ]);

                    buf.set_line(tree_inner.x, row_y, &line, tree_content_w);
                }

                // Property Inspector Panel (shell from menuedit.html, inner bands from src="menuedit-inspector.html")
                let insp_title = geom
                    .inspector_title
                    .as_deref()
                    .map(|t| format!("───[ {} ]", t))
                    .unwrap_or_else(|| format!("───[ {} ]", t!("menuedit.inspector_title")));
                render_pane_border(
                    geom.inspector_rect,
                    geom.inspector_border,
                    &insp_title,
                    &styles,
                    buf,
                );

                let insp_inner = pane_inner_rect(geom.inspector_rect, geom.inspector_border);
                if insp_inner.width > 0 && insp_inner.height > 0 {
                    let insp_data = visible_nodes.get(selected_node_idx).map(|node| {
                        build_inspector_data(&node.item, cfg.as_ref(), insp_inner.width as usize)
                    });
                    let preview_rows = insp_data
                        .as_ref()
                        .map_or(0, |d| d.preview_lines.len() as u16);
                    let insp_geom = solve_menuedit_inspector_layout(
                        insp_inner,
                        &active_inspector_layout,
                        locale_dir,
                        insp_data.is_some(),
                        preview_rows,
                    );

                    if let Some(ref data) = insp_data {
                        // Header band
                        if let Some(hdr_rect) = insp_geom.header_rect {
                            let hdr_style = resolve_layout_token(
                                &styles,
                                insp_geom.header_token.as_deref().or(Some("title")),
                            )
                            .add_modifier(Modifier::BOLD);
                            let hdr_w = hdr_rect.width as usize;
                            let hdr_vis = UnicodeWidthStr::width(data.type_header.as_str());
                            let disp_hdr = if hdr_vis > hdr_w && hdr_w > 0 {
                                get_marquee_slice(
                                    &data.type_header,
                                    hdr_w,
                                    marquee_tracker.offset,
                                    &styles.marquee_char,
                                    styles.marquee_gap,
                                )
                            } else {
                                data.type_header.clone()
                            };
                            buf.set_string(hdr_rect.x, hdr_rect.y, &disp_hdr, hdr_style);
                        }

                        // Optional divider band
                        if let Some(div_rect) = insp_geom.divider_rect {
                            let div_ch = insp_geom
                                .divider_char
                                .as_deref()
                                .filter(|s| !s.is_empty() && !s.starts_with('{'))
                                .unwrap_or("─");
                            let rep = div_ch.repeat(div_rect.width as usize);
                            let clipped: String =
                                rep.chars().take(div_rect.width as usize).collect();
                            buf.set_string(div_rect.x, div_rect.y, &clipped, styles.divider);
                        }

                        // Scrollable repeating property rows
                        let props_rect = insp_geom.properties_rect;
                        let props_h = props_rect.height as usize;
                        for (i, prop) in data
                            .properties
                            .iter()
                            .skip(inspector_scroll)
                            .take(props_h)
                            .enumerate()
                        {
                            let row_y = props_rect.y + i as u16;
                            let row_rect = Rect::new(props_rect.x, row_y, props_rect.width, 1);
                            let kind_style = match prop.kind {
                                InspectorPropertyKind::Text => styles.text,
                                InspectorPropertyKind::Accent => styles.accent,
                                InspectorPropertyKind::Action => styles.shortcut_key,
                                InspectorPropertyKind::Help => styles.help_text,
                            };
                            let key_text = format!("{}: ", prop.key);
                            let combined_text = format!("{}: {}", prop.key, prop.value);

                            if insp_geom.property_cells.is_empty() {
                                let w = row_rect.width as usize;
                                let disp = if UnicodeWidthStr::width(combined_text.as_str()) > w
                                    && w > 0
                                {
                                    get_marquee_slice(
                                        &combined_text,
                                        w,
                                        marquee_tracker.offset,
                                        &styles.marquee_char,
                                        styles.marquee_gap,
                                    )
                                } else {
                                    combined_text
                                };
                                buf.set_string(row_rect.x, row_y, &disp, kind_style);
                            } else {
                                let solved_cells = solve_row_cells(
                                    row_rect,
                                    &insp_geom.property_cells,
                                    insp_geom.dir,
                                    |cell| {
                                        let slot = cell
                                            .slot
                                            .as_deref()
                                            .map(str::to_ascii_lowercase)
                                            .unwrap_or_default();
                                        let content_width = match slot.as_str() {
                                            "key" => {
                                                UnicodeWidthStr::width(key_text.as_str()) as u16
                                            }
                                            "value" => {
                                                UnicodeWidthStr::width(prop.value.as_str()) as u16
                                            }
                                            _ => UnicodeWidthStr::width(combined_text.as_str())
                                                as u16,
                                        };
                                        CellEval {
                                            visible: true,
                                            content_width,
                                        }
                                    },
                                );

                                for (c_idx, c_rect) in solved_cells {
                                    if c_rect.width == 0 {
                                        continue;
                                    }
                                    let cell = &insp_geom.property_cells[c_idx];
                                    let slot = cell
                                        .slot
                                        .as_deref()
                                        .map(str::to_ascii_lowercase)
                                        .unwrap_or_default();
                                    let (raw_text, cell_style) = match slot.as_str() {
                                        "key" => {
                                            let st = if prop.kind == InspectorPropertyKind::Text {
                                                resolve_layout_token(
                                                    &styles,
                                                    cell.token.as_deref().or(insp_geom
                                                        .property_row_token
                                                        .as_deref()),
                                                )
                                            } else {
                                                kind_style
                                            };
                                            (key_text.as_str(), st)
                                        }
                                        "value" => {
                                            let st = if prop.kind == InspectorPropertyKind::Text {
                                                resolve_layout_token(
                                                    &styles,
                                                    cell.token.as_deref().or(insp_geom
                                                        .property_row_token
                                                        .as_deref()),
                                                )
                                            } else {
                                                kind_style
                                            };
                                            (prop.value.as_str(), st)
                                        }
                                        _ => (combined_text.as_str(), kind_style),
                                    };
                                    let cw = c_rect.width as usize;
                                    let vis_w = UnicodeWidthStr::width(raw_text);
                                    let disp = if vis_w > cw && cw > 0 {
                                        if cell.overflow == OverflowMode::Marquee {
                                            get_marquee_slice(
                                                raw_text,
                                                cw,
                                                marquee_tracker.offset,
                                                &styles.marquee_char,
                                                styles.marquee_gap,
                                            )
                                        } else {
                                            raw_text.chars().take(cw).collect()
                                        }
                                    } else {
                                        raw_text.to_string()
                                    };
                                    buf.set_string(c_rect.x, c_rect.y, &disp, cell_style);
                                }
                            }
                        }

                        // Live preview band
                        if let Some(prev_rect) = insp_geom.preview_rect {
                            let lbl_style = resolve_layout_token(
                                &styles,
                                insp_geom.preview_label_token.as_deref().or(Some("accent")),
                            )
                            .add_modifier(Modifier::BOLD);
                            let val_style = resolve_layout_token(
                                &styles,
                                insp_geom.preview_token.as_deref().or(Some("text")),
                            );
                            let pw = prev_rect.width as usize;
                            let lbl_disp: String = data.preview_label.chars().take(pw).collect();
                            buf.set_string(prev_rect.x, prev_rect.y, &lbl_disp, lbl_style);
                            for (pi, pline) in data
                                .preview_lines
                                .iter()
                                .take(prev_rect.height.saturating_sub(1) as usize)
                                .enumerate()
                            {
                                let py = prev_rect.y + 1 + pi as u16;
                                let pdisp: String = pline.chars().take(pw).collect();
                                buf.set_string(prev_rect.x, py, &pdisp, val_style);
                            }
                        }
                    } else if let Some(empty_rect) = insp_geom.empty_rect {
                        let empty_style = resolve_layout_token(
                            &styles,
                            insp_geom.empty_token.as_deref().or(Some("text")),
                        );
                        buf.set_string(
                            empty_rect.x.saturating_add(1),
                            empty_rect.y.saturating_add(1).min(
                                empty_rect
                                    .y
                                    .saturating_add(empty_rect.height.saturating_sub(1)),
                            ),
                            t!("menuedit.no_item_selected"),
                            empty_style,
                        );
                    }
                    bashmenu_tui::render_extra_layout_items(
                        &insp_geom.extra_items,
                        insp_geom.dir,
                        &styles,
                        buf,
                    );
                }

                // Render any additional generic HTML sections or leaf cells declared in menuedit.html
                let shell_dir = active_layout.effective_dir(locale_dir);
                bashmenu_tui::render_extra_layout_items_in_window(
                    &geom.extra_items,
                    shell_dir,
                    Some(geom.window_rect),
                    geom.body_border,
                    &styles,
                    buf,
                );

                // Footer (100% positioned via menuedit.html)
                if let Some(footer_rect) = geom.footer_rect {
                    let footer_w = footer_rect.width as usize;
                    let footer_rows = footer_rect.height as usize;
                    let footer_base_style = resolve_layout_token(
                        &styles,
                        geom.footer_token.as_deref().or(Some("footer")),
                    );
                    let gutter_layouts = bashmenu_tui::wrap_spread_help_gutter_layout(
                        &all_labels,
                        footer_w,
                        footer_rows.max(1),
                    );

                    for (r_idx, (line_str, ranges)) in gutter_layouts.into_iter().enumerate() {
                        let row_y = footer_rect.y + r_idx as u16;
                        if row_y >= footer_rect.y + footer_rect.height {
                            break;
                        }
                        let clipped_line = if line_str.len() > footer_w {
                            line_str.chars().take(footer_w).collect::<String>()
                        } else {
                            line_str
                        };
                        buf.set_string(footer_rect.x, row_y, &clipped_line, footer_base_style);
                        for (tok_label, start, end) in ranges {
                            if let Some((_, action)) =
                                items_all.iter().find(|(lbl, _)| lbl.as_str() == tok_label)
                            {
                                let screen_start = footer_rect.x + start as u16;
                                let screen_end = footer_rect.x + end as u16;
                                if screen_start < footer_rect.x + footer_rect.width {
                                    let max_tok_w =
                                        (footer_rect.x + footer_rect.width - screen_start) as usize;
                                    let display_tok = if tok_label.chars().count() > max_tok_w {
                                        tok_label.chars().take(max_tok_w).collect::<String>()
                                    } else {
                                        tok_label.to_string()
                                    };
                                    buf.set_string(
                                        screen_start,
                                        row_y,
                                        &display_tok,
                                        styles.help_text,
                                    );
                                    footer_hit_regions.push(FooterHitRegion {
                                        row: row_y,
                                        start_x: screen_start,
                                        end_x: screen_end.min(footer_rect.x + footer_rect.width),
                                        action: *action,
                                    });
                                }
                            }
                        }
                    }
                }

                // Render Active Modals
                match &mut active_modal {
                    ActiveModal::None => {}
                    ActiveModal::TypePicker(modal, _) => {
                        modal.render(area, &modal_styles, buf);
                    }
                    ActiveModal::ItemEdit(modal, _, child_opt) => {
                        modal.render(area, &modal_styles, buf);
                        if let Some(child) = child_opt {
                            match child.as_mut() {
                                ChildModal::TypePicker(m) => {
                                    m.render(area, &modal_styles, buf);
                                }
                                ChildModal::FilePicker(m, _) => {
                                    m.render(area, &modal_styles, buf);
                                }
                                ChildModal::Help(m) => {
                                    m.render(area, &modal_styles, buf);
                                }
                                ChildModal::AsciiPicker(m) => {
                                    m.render(area, &modal_styles, buf);
                                }
                                ChildModal::GlyphSearch(m) => {
                                    m.render(area, &modal_styles, buf);
                                }
                            }
                        }
                    }
                    ActiveModal::ConfirmDelete(modal, _) => {
                        modal.render(area, &modal_styles, buf);
                    }
                    ActiveModal::ConfirmExit(modal) => {
                        modal.render(area, &modal_styles, buf);
                    }
                    ActiveModal::Help(modal) => {
                        modal.render(area, &modal_styles, buf);
                    }
                    ActiveModal::AsciiPicker(modal) => {
                        modal.render(area, &modal_styles, buf);
                    }
                    ActiveModal::GlyphSearch(modal) => {
                        modal.render(area, &modal_styles, buf);
                    }
                    ActiveModal::ExportScopePicker(modal) => {
                        modal.render(area, &modal_styles, buf);
                    }
                    ActiveModal::ExportFilePicker(modal, _) => {
                        modal.render(area, &modal_styles, buf);
                    }
                    ActiveModal::ExportOverwriteConfirm(modal, _, _) => {
                        modal.render(area, &modal_styles, buf);
                    }
                    ActiveModal::ImportFilePicker(modal) => {
                        modal.render(area, &modal_styles, buf);
                    }
                    ActiveModal::ImportPlacementPicker(modal, _) => {
                        modal.render(area, &modal_styles, buf);
                    }
                }

                // Render floating toast notifications atop everything
                toast_rack.render(area, &toast_styles, buf);
            })?;
        }

        let had_toasts = !toast_rack.is_empty();
        toast_rack.tick();
        if had_toasts && toast_rack.is_empty() {
            need_redraw = true;
        }

        if bashmenu_tui::poll_event(Duration::from_millis(50))? {
            let ev = bashmenu_tui::read_event()?;
            if let Event::Mouse(m) = &ev {
                if m.kind == MouseEventKind::Moved {
                    let in_footer = geom.footer_rect.is_some_and(|fr| {
                        m.column >= fr.x
                            && m.column < fr.x + fr.width
                            && m.row >= fr.y
                            && m.row < fr.y + fr.height
                    });
                    if matches!(active_modal, ActiveModal::None)
                        && footer_hover.handle_mouse_move(m.column, m.row, in_footer && has_hidden)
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
            if let Event::Key(_) = &ev {
                footer_hover.handle_interaction();
            }
            need_redraw = true;

            match &mut active_modal {
                ActiveModal::TypePicker(modal, target_path_opt) => {
                    let picker_res = match ev {
                        Event::Key(k) => modal.handle_key(k.code),
                        Event::Mouse(m) => modal.handle_mouse(m, area),
                        _ => None,
                    };
                    if let Some(res) = picker_res {
                        if let Some(chosen_type) = res {
                            if let Some(path) = target_path_opt.take() {
                                if let Some(item) = find_item_mut(&mut menu, &path) {
                                    mutate_item_type(item, &chosen_type);
                                    is_modified = true;
                                    toast_rack.add(ToastNotification {
                                        title: Some("Menu Editor".to_string()),
                                        message: format!("Mutated type to {}", chosen_type),
                                        severity: ToastSeverity::Information,
                                        timeout_secs: 1.5,
                                    });
                                }
                            } else {
                                let new_item = if chosen_type == "{divider}" {
                                    MenuItem::divider()
                                } else {
                                    let mut it = MenuItem {
                                        label: format!("New {}", chosen_type),
                                        icon: Some(styles.default_icon.clone()),
                                        ..Default::default()
                                    };
                                    mutate_item_type(&mut it, &chosen_type);
                                    it
                                };

                                let (cur_path, insert_into_expanded_sub) = visible_nodes
                                    .get(selected_node_idx)
                                    .map(|n| {
                                        let is_exp_sub =
                                            n.has_children && expanded_paths.contains(&n.path);
                                        (n.path.clone(), is_exp_sub)
                                    })
                                    .unwrap_or_default();
                                let new_path = if insert_into_expanded_sub {
                                    insert_item_into_submenu(&mut menu, &cur_path, new_item.clone())
                                } else {
                                    insert_item_after(&mut menu, &cur_path, new_item.clone())
                                };
                                is_modified = true;
                                toast_rack.add(ToastNotification {
                                    title: Some("Menu Editor".to_string()),
                                    message: format!("Added new {}", chosen_type),
                                    severity: ToastSeverity::Information,
                                    timeout_secs: 1.5,
                                });
                                active_modal = ActiveModal::ItemEdit(
                                    Box::new(ItemEditModal::new(&new_item)),
                                    new_path,
                                    None,
                                );
                                continue;
                            }
                        }
                        active_modal = ActiveModal::None;
                    }
                }
                ActiveModal::ItemEdit(modal, path, child_opt) => {
                    if let Some(child) = child_opt {
                        // Handle events for stacked child modal
                        match child.as_mut() {
                            ChildModal::TypePicker(m) => match ev {
                                Event::Key(k) => {
                                    if let Some(res) = m.handle_key(k.code) {
                                        if let Some(chosen) = res {
                                            modal.apply_type_change(&chosen);
                                        }
                                        *child_opt = None;
                                    }
                                }
                                Event::Mouse(mouse) => {
                                    if let Some(res) = m.handle_mouse(mouse, area) {
                                        if let Some(chosen) = res {
                                            modal.apply_type_change(&chosen);
                                        }
                                        *child_opt = None;
                                    }
                                }
                                _ => {}
                            },
                            ChildModal::FilePicker(m, target) => match ev {
                                Event::Key(k) => {
                                    if let Some(res) = m.handle_key(k.code) {
                                        if let Some(picked) = res {
                                            modal.set_browse_result(
                                                *target,
                                                &picked.to_string_lossy(),
                                            );
                                        }
                                        *child_opt = None;
                                    }
                                }
                                Event::Mouse(mouse) => {
                                    if let Some(res) = m.handle_mouse(mouse, area) {
                                        if let Some(picked) = res {
                                            modal.set_browse_result(
                                                *target,
                                                &picked.to_string_lossy(),
                                            );
                                        }
                                        *child_opt = None;
                                    }
                                }
                                _ => {}
                            },
                            ChildModal::Help(m) => match ev {
                                Event::Key(k) if m.handle_key(k.code) => {
                                    *child_opt = None;
                                }
                                Event::Mouse(mouse) if m.handle_mouse(mouse, area) => {
                                    *child_opt = None;
                                }
                                _ => {}
                            },
                            ChildModal::AsciiPicker(m) => match ev {
                                Event::Key(k) => {
                                    if let Some(opt_char) = m.handle_key(k.code) {
                                        if opt_char.is_some() {
                                            let s = format!("{{ascii:{}}}", m.selected_code);
                                            modal.char_input.set_text(&s);
                                        }
                                        *child_opt = None;
                                    }
                                }
                                Event::Mouse(mouse) => {
                                    let inner = compute_modal_inner(area, 56, 22);
                                    let grid_start = (inner.x + 2, inner.y + 1);
                                    if let Some(opt_char) = m.handle_mouse(mouse, grid_start) {
                                        if opt_char.is_some() {
                                            let s = format!("{{ascii:{}}}", m.selected_code);
                                            modal.char_input.set_text(&s);
                                        }
                                        *child_opt = None;
                                    }
                                }
                                _ => {}
                            },
                            ChildModal::GlyphSearch(m) => match ev {
                                Event::Key(k) => {
                                    if let Some(res) =
                                        m.handle_key_with_modifiers(k.code, k.modifiers)
                                    {
                                        if let Some(term) = res {
                                            let output_text = run_glyphs_search(&term);
                                            *child_opt =
                                                Some(Box::new(ChildModal::Help(HelpModal::new(
                                                    format!("Nerd Font & Emoji: {}", term),
                                                    &output_text,
                                                ))));
                                        } else {
                                            *child_opt = None;
                                        }
                                    }
                                }
                                Event::Mouse(mouse) => {
                                    if let Some(res) = m.handle_mouse(mouse, area) {
                                        if let Some(term) = res {
                                            let output_text = run_glyphs_search(&term);
                                            *child_opt =
                                                Some(Box::new(ChildModal::Help(HelpModal::new(
                                                    format!("Nerd Font & Emoji: {}", term),
                                                    &output_text,
                                                ))));
                                        } else {
                                            *child_opt = None;
                                        }
                                    }
                                }
                                _ => {}
                            },
                        }
                    } else {
                        // Handle events for ItemEditModal itself
                        let edit_res = match ev {
                            Event::Key(k) => modal.handle_key(k.code, k.modifiers),
                            Event::Mouse(m) => modal.handle_mouse(m, area),
                            _ => ItemEditResult::Continue,
                        };

                        match edit_res {
                            ItemEditResult::Continue => {}
                            ItemEditResult::Save(updated) => {
                                if let Some(item_slot) = find_item_mut(&mut menu, path) {
                                    *item_slot = *updated;
                                    is_modified = true;
                                    toast_rack.add(ToastNotification {
                                        title: Some("Menu Editor".to_string()),
                                        message: "Updated item properties".to_string(),
                                        severity: ToastSeverity::Information,
                                        timeout_secs: 1.5,
                                    });
                                }
                                active_modal = ActiveModal::None;
                            }
                            ItemEditResult::Cancel => {
                                active_modal = ActiveModal::None;
                            }
                            ItemEditResult::ChangeType => {
                                *child_opt = Some(Box::new(ChildModal::TypePicker(
                                    ItemTypePickerModal::new(&modal.current_type),
                                )));
                            }
                            ItemEditResult::ShowHelp => {
                                if !bashmenu_tui::open_tool_doc_in_bmpager(
                                    &mut guard,
                                    "menuedit.md",
                                    cfg.as_ref().map(|c| c.theme.as_str()),
                                ) {
                                    let doc = bashmenu_core::load_tool_doc_markdown("menuedit.md");
                                    *child_opt = Some(Box::new(ChildModal::Help(HelpModal::new(
                                        "Visual Menu Editor Guide",
                                        &doc,
                                    ))));
                                }
                            }
                            ItemEditResult::ShowAscii => {
                                *child_opt =
                                    Some(Box::new(ChildModal::AsciiPicker(AsciiGridModal::new(
                                        t!("common.dialogs.ascii_table_title"),
                                        196,
                                    ))));
                            }
                            ItemEditResult::ShowGlyphs => {
                                *child_opt =
                                    Some(Box::new(ChildModal::GlyphSearch(InputModal::new(
                                        t!("common.dialogs.search_glyphs_title"),
                                        t!("common.dialogs.search_glyphs_prompt"),
                                        "",
                                    ))));
                            }
                            ItemEditResult::ShowPlaceholders => {
                                let ph_cfg = cfg.clone().unwrap_or_default();
                                let ph_ctx =
                                    MacroContext::new(&ph_cfg).with_allow_command_macros(false);
                                let ph_text = render_placeholder_help_text(&ph_ctx);
                                *child_opt = Some(Box::new(ChildModal::Help(
                                    HelpModal::new(t!("bashedit.placeholders_title"), &ph_text)
                                        .with_value_marquee(true),
                                )));
                            }
                            ItemEditResult::Browse(target) => {
                                let (title, only_dirs) = match target {
                                    BrowseTarget::Action => ("Select Action File", false),
                                    BrowseTarget::Template => ("Select Template File", false),
                                    BrowseTarget::Target => ("Select Target File", false),
                                    BrowseTarget::StartDir => ("Select Start Directory", true),
                                    BrowseTarget::OnYes => ("Select On-Yes File/Script", false),
                                    BrowseTarget::OnNo => ("Select On-No File/Script", false),
                                };
                                *child_opt = Some(Box::new(ChildModal::FilePicker(
                                    FilePickerModal::new(title, &PathBuf::from("."), only_dirs),
                                    target,
                                )));
                            }
                        }
                    }
                }
                ActiveModal::ConfirmDelete(modal, path) => match ev {
                    Event::Key(k) => {
                        if let Some(choice) = modal.handle_key(k.code) {
                            if choice.is_yes() {
                                if let Some(deleted) = delete_item(&mut menu, path) {
                                    is_modified = true;
                                    toast_rack.add(ToastNotification {
                                        title: Some("Menu Editor".to_string()),
                                        message: format!("Deleted '{}'", deleted.label),
                                        severity: ToastSeverity::Information,
                                        timeout_secs: 1.5,
                                    });
                                    selected_node_idx = selected_node_idx.saturating_sub(1);
                                }
                            }
                            active_modal = ActiveModal::None;
                        }
                    }
                    Event::Mouse(m) => {
                        if let Some(choice) = modal.handle_mouse(m, area) {
                            if choice.is_yes() {
                                if let Some(deleted) = delete_item(&mut menu, path) {
                                    is_modified = true;
                                    toast_rack.add(ToastNotification {
                                        title: Some("Menu Editor".to_string()),
                                        message: format!("Deleted '{}'", deleted.label),
                                        severity: ToastSeverity::Information,
                                        timeout_secs: 1.5,
                                    });
                                    selected_node_idx = selected_node_idx.saturating_sub(1);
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
                    if let Some(choice) = choice {
                        match choice {
                            bashmenu_tui::ConfirmChoice::Yes => {
                                match save_menu(&menu_path, &menu) {
                                    Ok(()) => break,
                                    Err(e) => {
                                        toast_rack.add(ToastNotification {
                                            title: Some("Error".to_string()),
                                            message: format!("Failed to save menu: {}", e),
                                            severity: ToastSeverity::Error,
                                            timeout_secs: 4.0,
                                        });
                                        active_modal = ActiveModal::None;
                                    }
                                }
                            }
                            bashmenu_tui::ConfirmChoice::No => {
                                break;
                            }
                            bashmenu_tui::ConfirmChoice::Cancel => {
                                active_modal = ActiveModal::None;
                            }
                        }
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
                ActiveModal::AsciiPicker(modal) => match ev {
                    Event::Key(k) => {
                        if modal.handle_key(k.code).is_some() {
                            active_modal = ActiveModal::None;
                        }
                    }
                    Event::Mouse(m) => {
                        let inner = compute_modal_inner(area, 56, 22);
                        let grid_start = (inner.x + 2, inner.y + 1);
                        if modal.handle_mouse(m, grid_start).is_some() {
                            active_modal = ActiveModal::None;
                        }
                    }
                    _ => {}
                },
                ActiveModal::GlyphSearch(modal) => match ev {
                    Event::Key(k) => {
                        if let Some(res) = modal.handle_key_with_modifiers(k.code, k.modifiers) {
                            if let Some(term) = res {
                                let output_text = run_glyphs_search(&term);
                                active_modal = ActiveModal::Help(HelpModal::new(
                                    format!("Nerd Font & Emoji: {}", term),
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
                                    format!("Nerd Font & Emoji: {}", term),
                                    &output_text,
                                ));
                            } else {
                                active_modal = ActiveModal::None;
                            }
                        }
                    }
                    _ => {}
                },
                ActiveModal::ExportScopePicker(modal) => {
                    let chosen = match ev {
                        Event::Key(k) => modal.handle_key(k.code),
                        Event::Mouse(m) => modal.handle_mouse(m, area),
                        _ => None,
                    };
                    if let Some(opt_scope) = chosen {
                        if let Some(scope_val) = opt_scope {
                            let scope = if scope_val == "entire" {
                                ExportScope::EntireMenu
                            } else {
                                ExportScope::SelectedNode
                            };
                            let sel_path = visible_nodes
                                .get(selected_node_idx)
                                .map(|n| n.path.as_slice())
                                .unwrap_or(&[]);
                            let schema = export_menu_schema(&menu, sel_path, scope);
                            let default_fname = slugify_export_filename(&schema.title);
                            let start_dir = menu_path
                                .parent()
                                .filter(|p| !p.as_os_str().is_empty())
                                .map(Path::to_path_buf)
                                .unwrap_or_else(|| {
                                    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
                                });
                            let picker = FilePickerModal::new(
                                t!("menuedit.export_file_title"),
                                &start_dir,
                                false,
                            )
                            .with_save_as(true)
                            .with_file_name(&default_fname);
                            active_modal = ActiveModal::ExportFilePicker(picker, schema);
                        } else {
                            active_modal = ActiveModal::None;
                        }
                    }
                }
                ActiveModal::ExportFilePicker(modal, schema) => {
                    let chosen = match ev {
                        Event::Key(k) => modal.handle_key_with_modifiers(k.code, k.modifiers),
                        Event::Mouse(m) => modal.handle_mouse(m, area),
                        Event::Paste(text) => {
                            modal.handle_paste(&text);
                            None
                        }
                        _ => None,
                    };
                    if let Some(opt_path) = chosen {
                        if let Some(mut target_path) = opt_path {
                            if target_path.extension().is_none() {
                                target_path.set_extension("mnu");
                            }
                            if target_path.exists() {
                                let fname = target_path
                                    .file_name()
                                    .map(|n| n.to_string_lossy().to_string())
                                    .unwrap_or_else(|| target_path.display().to_string());
                                let full_path_str = target_path.display().to_string();
                                let hard_max = area.width.saturating_sub(4);
                                let min_pct_w = (area.width as u32 * 50 / 100) as u16;
                                let target_w = 70_u16
                                    .max(min_pct_w)
                                    .min(hard_max)
                                    .max(40_u16.min(hard_max));
                                let max_path_w = target_w.saturating_sub(4) as usize;
                                let display_path =
                                    truncate_left_with_ellipsis(&full_path_str, max_path_w);
                                let prompt = format!(
                                    "{}\n{}",
                                    t!("menuedit.export_overwrite_prompt", file => &fname),
                                    display_path
                                );
                                let confirm =
                                    ConfirmModal::new(t!("menuedit.export_title"), prompt)
                                        .with_min_width_percent(50);
                                let schema_owned = schema.clone();
                                active_modal = ActiveModal::ExportOverwriteConfirm(
                                    confirm,
                                    target_path,
                                    schema_owned,
                                );
                            } else {
                                let count = schema.items.len();
                                match save_menu(&target_path, schema) {
                                    Ok(_) => {
                                        let count_s = count.to_string();
                                        let fname = target_path
                                            .file_name()
                                            .map(|n| n.to_string_lossy().to_string())
                                            .unwrap_or_else(|| target_path.display().to_string());
                                        toast_rack.add(ToastNotification::new(
                                            t!(
                                                "menuedit.export_success",
                                                count => &count_s,
                                                file => &fname
                                            ),
                                            Some(t!("menuedit.export_title")),
                                            3.0,
                                        ));
                                    }
                                    Err(e) => {
                                        let err_s = e.to_string();
                                        let mut toast = ToastNotification::new(
                                            t!("menuedit.export_failed", err => &err_s),
                                            Some(t!("menuedit.export_title")),
                                            4.0,
                                        );
                                        toast.severity = ToastSeverity::Error;
                                        toast_rack.add(toast);
                                    }
                                }
                                active_modal = ActiveModal::None;
                            }
                        } else {
                            active_modal = ActiveModal::None;
                        }
                    }
                }
                ActiveModal::ExportOverwriteConfirm(modal, target_path, schema) => {
                    let choice = match ev {
                        Event::Key(k) => modal.handle_key(k.code),
                        Event::Mouse(m) => modal.handle_mouse(m, area),
                        _ => None,
                    };
                    if let Some(choice) = choice {
                        if choice == bashmenu_tui::ConfirmChoice::Yes {
                            let count = schema.items.len();
                            match save_menu(&*target_path, schema) {
                                Ok(_) => {
                                    let count_s = count.to_string();
                                    let fname = target_path
                                        .file_name()
                                        .map(|n| n.to_string_lossy().to_string())
                                        .unwrap_or_else(|| target_path.display().to_string());
                                    toast_rack.add(ToastNotification::new(
                                        t!(
                                            "menuedit.export_success",
                                            count => &count_s,
                                            file => &fname
                                        ),
                                        Some(t!("menuedit.export_title")),
                                        3.0,
                                    ));
                                }
                                Err(e) => {
                                    let err_s = e.to_string();
                                    let mut toast = ToastNotification::new(
                                        t!("menuedit.export_failed", err => &err_s),
                                        Some(t!("menuedit.export_title")),
                                        4.0,
                                    );
                                    toast.severity = ToastSeverity::Error;
                                    toast_rack.add(toast);
                                }
                            }
                        }
                        active_modal = ActiveModal::None;
                    }
                }
                ActiveModal::ImportFilePicker(modal) => {
                    let chosen = match ev {
                        Event::Key(k) => modal.handle_key_with_modifiers(k.code, k.modifiers),
                        Event::Mouse(m) => modal.handle_mouse(m, area),
                        Event::Paste(text) => {
                            modal.handle_paste(&text);
                            None
                        }
                        _ => None,
                    };
                    if let Some(opt_path) = chosen {
                        if let Some(src_path) = opt_path {
                            match load_menu(&src_path) {
                                Ok(imported) => {
                                    if imported.items.is_empty() {
                                        let mut toast = ToastNotification::new(
                                            t!("menuedit.import_empty"),
                                            Some(t!("menuedit.import_title")),
                                            3.0,
                                        );
                                        toast.severity = ToastSeverity::Warning;
                                        toast_rack.add(toast);
                                        active_modal = ActiveModal::None;
                                    } else {
                                        let imp_title = if imported.title.trim().is_empty() {
                                            src_path
                                                .file_stem()
                                                .map(|s| s.to_string_lossy().to_string())
                                                .unwrap_or_else(|| "Imported".to_string())
                                        } else {
                                            imported.title.clone()
                                        };
                                        let count_s = imported.items.len().to_string();
                                        let prompt = t!(
                                            "menuedit.import_placement_prompt",
                                            title => &imp_title,
                                            count => &count_s
                                        );
                                        let mut options: Vec<(String, String)> = Vec::new();
                                        if let Some(sel) = visible_nodes.get(selected_node_idx) {
                                            let target_lbl = sel.item.label.clone();
                                            if sel.item.submenu.is_some() {
                                                options.push((
                                                    "into_unwrap".to_string(),
                                                    t!(
                                                        "menuedit.import_opt_into_items",
                                                        target => &target_lbl
                                                    ),
                                                ));
                                                options.push((
                                                    "into_wrap".to_string(),
                                                    t!(
                                                        "menuedit.import_opt_into_folder",
                                                        target => &target_lbl,
                                                        folder => &imp_title
                                                    ),
                                                ));
                                            }
                                            options.push((
                                                "below_unwrap".to_string(),
                                                t!(
                                                    "menuedit.import_opt_below_items",
                                                    target => &target_lbl
                                                ),
                                            ));
                                            options.push((
                                                "below_wrap".to_string(),
                                                t!(
                                                    "menuedit.import_opt_below_folder",
                                                    target => &target_lbl,
                                                    folder => &imp_title
                                                ),
                                            ));
                                        } else {
                                            options.push((
                                                "below_unwrap".to_string(),
                                                t!("menuedit.import_opt_root_items"),
                                            ));
                                            options.push((
                                                "below_wrap".to_string(),
                                                t!(
                                                    "menuedit.import_opt_root_folder",
                                                    folder => &imp_title
                                                ),
                                            ));
                                        }
                                        let default_opt = if let Some(node) =
                                            visible_nodes.get(selected_node_idx)
                                        {
                                            if node.has_children {
                                                if expanded_paths.contains(&node.path) {
                                                    "into_unwrap".to_string()
                                                } else {
                                                    "below_unwrap".to_string()
                                                }
                                            } else {
                                                options[0].0.clone()
                                            }
                                        } else {
                                            options[0].0.clone()
                                        };
                                        active_modal = ActiveModal::ImportPlacementPicker(
                                            RadioModal::new(
                                                t!("menuedit.import_title"),
                                                prompt,
                                                options,
                                                default_opt,
                                            ),
                                            imported,
                                        );
                                    }
                                }
                                Err(e) => {
                                    let err_s = e.to_string();
                                    let mut toast = ToastNotification::new(
                                        t!("menuedit.import_failed", err => &err_s),
                                        Some(t!("menuedit.import_title")),
                                        4.0,
                                    );
                                    toast.severity = ToastSeverity::Error;
                                    toast_rack.add(toast);
                                    active_modal = ActiveModal::None;
                                }
                            }
                        } else {
                            active_modal = ActiveModal::None;
                        }
                    }
                }
                ActiveModal::ImportPlacementPicker(modal, imported) => {
                    let chosen = match ev {
                        Event::Key(k) => modal.handle_key(k.code),
                        Event::Mouse(m) => modal.handle_mouse(m, area),
                        _ => None,
                    };
                    if let Some(opt_mode) = chosen {
                        if let Some(mode_val) = opt_mode {
                            let (placement, wrap) = match mode_val.as_str() {
                                "into_unwrap" => {
                                    (ImportPlacement::IntoSubmenu, ImportWrapMode::UnwrapItems)
                                }
                                "into_wrap" => {
                                    (ImportPlacement::IntoSubmenu, ImportWrapMode::WrapAsSubmenu)
                                }
                                "below_wrap" => (
                                    ImportPlacement::BelowSelected,
                                    ImportWrapMode::WrapAsSubmenu,
                                ),
                                _ => (ImportPlacement::BelowSelected, ImportWrapMode::UnwrapItems),
                            };
                            let sel_path = visible_nodes
                                .get(selected_node_idx)
                                .map(|n| n.path.clone())
                                .unwrap_or_default();
                            if placement == ImportPlacement::IntoSubmenu && !sel_path.is_empty() {
                                expanded_paths.insert(sel_path.clone());
                            }
                            let (first_path, count) = import_menu_schema(
                                &mut menu,
                                &sel_path,
                                imported.clone(),
                                placement,
                                wrap,
                            );
                            if count > 0 {
                                is_modified = true;
                                let updated_nodes = flatten_tree(&menu, &expanded_paths);
                                if let Some(new_idx) =
                                    updated_nodes.iter().position(|n| n.path == first_path)
                                {
                                    selected_node_idx = new_idx;
                                }
                                let count_s = count.to_string();
                                toast_rack.add(ToastNotification::new(
                                    t!("menuedit.import_success", count => &count_s),
                                    Some(t!("menuedit.import_title")),
                                    3.0,
                                ));
                            }
                        }
                        active_modal = ActiveModal::None;
                    }
                }
                ActiveModal::None => {
                    match ev {
                        Event::Mouse(m) => {
                            if m.kind == MouseEventKind::Down(MouseButton::Left) {
                                // Dismiss active toast on direct click
                                if toast_rack.handle_mouse(m.column, m.row) {
                                    continue;
                                }

                                // Close button [X] at top right of solved window rect
                                let win_rect = geom.window_rect;
                                if win_rect.width > 6
                                    && m.row == win_rect.y
                                    && m.column >= win_rect.x + win_rect.width - 5
                                    && m.column < win_rect.x + win_rect.width
                                {
                                    if is_modified {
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

                                // Interactive footer clicks
                                if let Some(hit) = footer_hit_regions.iter().find(|r| {
                                    r.row == m.row && m.column >= r.start_x && m.column < r.end_x
                                }) {
                                    match hit.action {
                                        MenuEditFooterAction::Help => {
                                            if !bashmenu_tui::open_tool_doc_in_bmpager(
                                                &mut guard,
                                                "menuedit.md",
                                                cfg.as_ref().map(|c| c.theme.as_str()),
                                            ) {
                                                let doc = bashmenu_core::load_tool_doc_markdown(
                                                    "menuedit.md",
                                                );
                                                active_modal = ActiveModal::Help(HelpModal::new(
                                                    "Visual Menu Editor Guide",
                                                    &doc,
                                                ));
                                            }
                                        }
                                        MenuEditFooterAction::ToggleAll => {
                                            toggle_all_nodes(&menu, &mut expanded_paths);
                                            toast_rack.add(ToastNotification {
                                                title: Some("Menu Editor".to_string()),
                                                message: "Toggled all branches".to_string(),
                                                severity: ToastSeverity::Information,
                                                timeout_secs: 1.5,
                                            });
                                        }
                                        MenuEditFooterAction::Ascii => {
                                            active_modal =
                                                ActiveModal::AsciiPicker(AsciiGridModal::new(
                                                    t!("common.dialogs.ascii_table_title"),
                                                    196,
                                                ));
                                        }
                                        MenuEditFooterAction::Glyphs => {
                                            active_modal =
                                                ActiveModal::GlyphSearch(InputModal::new(
                                                    t!("common.dialogs.search_glyphs_title"),
                                                    t!("common.dialogs.search_glyphs_prompt"),
                                                    "",
                                                ));
                                        }
                                        MenuEditFooterAction::Placeholders => {
                                            let ph_cfg = cfg.clone().unwrap_or_default();
                                            let ph_ctx = MacroContext::new(&ph_cfg)
                                                .with_allow_command_macros(false);
                                            let ph_text = render_placeholder_help_text(&ph_ctx);
                                            active_modal = ActiveModal::Help(
                                                HelpModal::new(
                                                    t!("bashedit.placeholders_title"),
                                                    &ph_text,
                                                )
                                                .with_value_marquee(true),
                                            );
                                        }
                                        MenuEditFooterAction::Import => {
                                            let start_dir = menu_path
                                                .parent()
                                                .filter(|p| !p.as_os_str().is_empty())
                                                .map(Path::to_path_buf)
                                                .unwrap_or_else(|| {
                                                    std::env::current_dir()
                                                        .unwrap_or_else(|_| PathBuf::from("."))
                                                });
                                            active_modal = ActiveModal::ImportFilePicker(
                                                FilePickerModal::new(
                                                    t!("menuedit.import_file_title"),
                                                    &start_dir,
                                                    false,
                                                ),
                                            );
                                        }
                                        MenuEditFooterAction::Export => {
                                            if let Some(sel) = visible_nodes.get(selected_node_idx)
                                            {
                                                let lbl = sel.item.label.clone();
                                                let selected_opt_label = if sel
                                                    .item
                                                    .submenu
                                                    .is_some()
                                                {
                                                    t!("menuedit.export_opt_folder", name => &lbl)
                                                } else {
                                                    t!("menuedit.export_opt_item", name => &lbl)
                                                };
                                                let options = vec![
                                                    ("selected".to_string(), selected_opt_label),
                                                    (
                                                        "entire".to_string(),
                                                        t!("menuedit.export_opt_entire"),
                                                    ),
                                                ];
                                                active_modal = ActiveModal::ExportScopePicker(
                                                    RadioModal::new(
                                                        t!("menuedit.export_title"),
                                                        t!("menuedit.export_scope_prompt"),
                                                        options,
                                                        "selected",
                                                    ),
                                                );
                                            } else {
                                                let default_fname =
                                                    slugify_export_filename(&menu.title);
                                                let start_dir = menu_path
                                                    .parent()
                                                    .filter(|p| !p.as_os_str().is_empty())
                                                    .map(Path::to_path_buf)
                                                    .unwrap_or_else(|| {
                                                        std::env::current_dir()
                                                            .unwrap_or_else(|_| PathBuf::from("."))
                                                    });
                                                let picker = FilePickerModal::new(
                                                    t!("menuedit.export_file_title"),
                                                    &start_dir,
                                                    false,
                                                )
                                                .with_save_as(true)
                                                .with_file_name(&default_fname);
                                                active_modal = ActiveModal::ExportFilePicker(
                                                    picker,
                                                    menu.clone(),
                                                );
                                            }
                                        }
                                        MenuEditFooterAction::Add => {
                                            active_modal = ActiveModal::TypePicker(
                                                ItemTypePickerModal::new("command"),
                                                None,
                                            );
                                        }
                                        MenuEditFooterAction::Edit => {
                                            if let Some(node) = visible_nodes.get(selected_node_idx)
                                            {
                                                active_modal = ActiveModal::ItemEdit(
                                                    Box::new(ItemEditModal::new(&node.item)),
                                                    node.path.clone(),
                                                    None,
                                                );
                                            }
                                        }
                                        MenuEditFooterAction::Type => {
                                            if let Some(node) = visible_nodes.get(selected_node_idx)
                                            {
                                                active_modal = ActiveModal::TypePicker(
                                                    ItemTypePickerModal::new("command"),
                                                    Some(node.path.clone()),
                                                );
                                            }
                                        }
                                        MenuEditFooterAction::Toggle => {
                                            if let Some(node) = visible_nodes.get(selected_node_idx)
                                            {
                                                if node.has_children {
                                                    if expanded_paths.contains(&node.path) {
                                                        expanded_paths.remove(&node.path);
                                                    } else {
                                                        expanded_paths.insert(node.path.clone());
                                                    }
                                                }
                                            }
                                        }
                                        MenuEditFooterAction::Duplicate => {
                                            if let Some(node) = visible_nodes.get(selected_node_idx)
                                            {
                                                if let Some(new_p) = menuedit_cli::duplicate_item(
                                                    &mut menu,
                                                    &node.path,
                                                    &mut expanded_paths,
                                                ) {
                                                    is_modified = true;
                                                    toast_rack.add(ToastNotification {
                                                        title: Some("Menu Editor".to_string()),
                                                        message: "Duplicated item".to_string(),
                                                        severity: ToastSeverity::Information,
                                                        timeout_secs: 1.5,
                                                    });
                                                    let new_vis =
                                                        flatten_tree(&menu, &expanded_paths);
                                                    if let Some(pos) =
                                                        new_vis.iter().position(|n| n.path == new_p)
                                                    {
                                                        selected_node_idx = pos;
                                                    }
                                                }
                                            }
                                        }
                                        MenuEditFooterAction::Delete => {
                                            if let Some(node) = visible_nodes.get(selected_node_idx)
                                            {
                                                active_modal = ActiveModal::ConfirmDelete(
                                                    ConfirmModal::new(
                                                        t!("menuedit.delete_item_title"),
                                                        t!(
                                                            "menuedit.delete_item_confirm",
                                                            label => &node.item.label
                                                        ),
                                                    ),
                                                    node.path.clone(),
                                                );
                                            }
                                        }
                                        MenuEditFooterAction::MoveDown => {
                                            if let Some(node) = visible_nodes.get(selected_node_idx)
                                            {
                                                if let Some(new_p) =
                                                    move_down_sibling(&mut menu, &node.path)
                                                {
                                                    is_modified = true;
                                                    toast_rack.add(ToastNotification {
                                                        title: Some("Menu Editor".to_string()),
                                                        message: "Moved item down".to_string(),
                                                        severity: ToastSeverity::Information,
                                                        timeout_secs: 1.5,
                                                    });
                                                    let new_vis =
                                                        flatten_tree(&menu, &expanded_paths);
                                                    if let Some(pos) =
                                                        new_vis.iter().position(|n| n.path == new_p)
                                                    {
                                                        selected_node_idx = pos;
                                                    }
                                                }
                                            }
                                        }
                                        MenuEditFooterAction::MoveUp => {
                                            if let Some(node) = visible_nodes.get(selected_node_idx)
                                            {
                                                if let Some(new_p) =
                                                    move_up_sibling(&mut menu, &node.path)
                                                {
                                                    is_modified = true;
                                                    toast_rack.add(ToastNotification {
                                                        title: Some("Menu Editor".to_string()),
                                                        message: "Moved item up".to_string(),
                                                        severity: ToastSeverity::Information,
                                                        timeout_secs: 1.5,
                                                    });
                                                    let new_vis =
                                                        flatten_tree(&menu, &expanded_paths);
                                                    if let Some(pos) =
                                                        new_vis.iter().position(|n| n.path == new_p)
                                                    {
                                                        selected_node_idx = pos;
                                                    }
                                                }
                                            }
                                        }
                                        MenuEditFooterAction::Indent => {
                                            if let Some(node) = visible_nodes.get(selected_node_idx)
                                            {
                                                if let Some(new_p) = indent_item(
                                                    &mut menu,
                                                    &node.path,
                                                    &mut expanded_paths,
                                                ) {
                                                    is_modified = true;
                                                    toast_rack.add(ToastNotification {
                                                        title: Some("Menu Editor".to_string()),
                                                        message: "Indented item into submenu"
                                                            .to_string(),
                                                        severity: ToastSeverity::Information,
                                                        timeout_secs: 1.5,
                                                    });
                                                    let new_vis =
                                                        flatten_tree(&menu, &expanded_paths);
                                                    if let Some(pos) =
                                                        new_vis.iter().position(|n| n.path == new_p)
                                                    {
                                                        selected_node_idx = pos;
                                                    }
                                                }
                                            }
                                        }
                                        MenuEditFooterAction::Outdent => {
                                            if let Some(node) = visible_nodes.get(selected_node_idx)
                                            {
                                                if let Some(new_p) =
                                                    outdent_item(&mut menu, &node.path)
                                                {
                                                    is_modified = true;
                                                    toast_rack.add(ToastNotification {
                                                        title: Some("Menu Editor".to_string()),
                                                        message: "Outdented item to parent level"
                                                            .to_string(),
                                                        severity: ToastSeverity::Information,
                                                        timeout_secs: 1.5,
                                                    });
                                                    let new_vis =
                                                        flatten_tree(&menu, &expanded_paths);
                                                    if let Some(pos) =
                                                        new_vis.iter().position(|n| n.path == new_p)
                                                    {
                                                        selected_node_idx = pos;
                                                    }
                                                }
                                            }
                                        }
                                        MenuEditFooterAction::Save => {
                                            if let Err(e) = save_menu(&menu_path, &menu) {
                                                toast_rack.add(ToastNotification {
                                                    title: Some("Error".to_string()),
                                                    message: format!("Failed to save menu: {}", e),
                                                    severity: ToastSeverity::Error,
                                                    timeout_secs: 3.0,
                                                });
                                            } else {
                                                is_modified = false;
                                                toast_rack.add(ToastNotification {
                                                    title: Some("Save Menu".to_string()),
                                                    message: "Saved menu to disk".to_string(),
                                                    severity: ToastSeverity::Information,
                                                    timeout_secs: 2.0,
                                                });
                                            }
                                        }
                                        MenuEditFooterAction::Exit => {
                                            if is_modified {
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
                                    }
                                    continue;
                                }

                                // Tree panel clicks (100% from solved tree_inner rect)
                                if m.column >= tree_inner.x
                                    && m.column < tree_inner.x + tree_inner.width
                                    && m.row >= tree_inner.y
                                    && m.row < tree_inner.y + tree_inner.height
                                {
                                    let clicked_row = (m.row - tree_inner.y) as usize;
                                    let global_idx = tree_scroll + clicked_row;
                                    if global_idx < visible_nodes.len() {
                                        selected_node_idx = global_idx;
                                        if let Some(node) = visible_nodes.get(global_idx) {
                                            if node.has_children {
                                                if expanded_paths.contains(&node.path) {
                                                    expanded_paths.remove(&node.path);
                                                } else {
                                                    expanded_paths.insert(node.path.clone());
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        Event::Key(k) => {
                            if k.modifiers.contains(KeyModifiers::CONTROL) {
                                match k.code {
                                    KeyCode::Char('s') => {
                                        if let Err(e) = save_menu(&menu_path, &menu) {
                                            toast_rack.add(ToastNotification {
                                                title: Some("Error".to_string()),
                                                message: format!("Failed to save menu: {}", e),
                                                severity: ToastSeverity::Error,
                                                timeout_secs: 3.0,
                                            });
                                        } else {
                                            is_modified = false;
                                            toast_rack.add(ToastNotification {
                                                title: Some("Save Menu".to_string()),
                                                message: "Saved menu to disk".to_string(),
                                                severity: ToastSeverity::Information,
                                                timeout_secs: 2.0,
                                            });
                                        }
                                        continue;
                                    }
                                    KeyCode::Char('a') => {
                                        active_modal =
                                            ActiveModal::AsciiPicker(AsciiGridModal::new(
                                                t!("common.dialogs.ascii_table_title"),
                                                196,
                                            ));
                                        continue;
                                    }
                                    KeyCode::Char('n') => {
                                        active_modal = ActiveModal::GlyphSearch(InputModal::new(
                                            t!("common.dialogs.search_glyphs_title"),
                                            t!("common.dialogs.search_glyphs_prompt"),
                                            "",
                                        ));
                                        continue;
                                    }
                                    KeyCode::Char('p') => {
                                        let ph_cfg = cfg.clone().unwrap_or_default();
                                        let ph_ctx = MacroContext::new(&ph_cfg)
                                            .with_allow_command_macros(false);
                                        let ph_text = render_placeholder_help_text(&ph_ctx);
                                        active_modal = ActiveModal::Help(
                                            HelpModal::new(
                                                t!("bashedit.placeholders_title"),
                                                &ph_text,
                                            )
                                            .with_value_marquee(true),
                                        );
                                        continue;
                                    }
                                    KeyCode::Char('t') => {
                                        if let Some(node) = visible_nodes.get(selected_node_idx) {
                                            active_modal = ActiveModal::TypePicker(
                                                ItemTypePickerModal::new("command"),
                                                Some(node.path.clone()),
                                            );
                                        }
                                        continue;
                                    }
                                    _ => {}
                                }
                            }

                            match k.code {
                                KeyCode::Up | KeyCode::Char('k') => {
                                    if selected_node_idx > 0 {
                                        selected_node_idx -= 1;
                                        inspector_scroll = 0;
                                    }
                                }
                                KeyCode::Down | KeyCode::Char('j') => {
                                    if selected_node_idx + 1 < visible_nodes.len() {
                                        selected_node_idx += 1;
                                        inspector_scroll = 0;
                                    }
                                }
                                KeyCode::Char(' ') | KeyCode::Right => {
                                    if let Some(node) = visible_nodes.get(selected_node_idx) {
                                        if node.has_children {
                                            if expanded_paths.contains(&node.path) {
                                                expanded_paths.remove(&node.path);
                                            } else {
                                                expanded_paths.insert(node.path.clone());
                                            }
                                        }
                                    }
                                }
                                KeyCode::Left => {
                                    if let Some(node) = visible_nodes.get(selected_node_idx) {
                                        if node.has_children && expanded_paths.contains(&node.path)
                                        {
                                            expanded_paths.remove(&node.path);
                                        } else if node.path.len() > 1 {
                                            let parent_path = &node.path[..node.path.len() - 1];
                                            if let Some(p_idx) = visible_nodes
                                                .iter()
                                                .position(|n| n.path == parent_path)
                                            {
                                                selected_node_idx = p_idx;
                                            }
                                        }
                                    }
                                }
                                KeyCode::F(1) => {
                                    if !bashmenu_tui::open_tool_doc_in_bmpager(
                                        &mut guard,
                                        "menuedit.md",
                                        cfg.as_ref().map(|c| c.theme.as_str()),
                                    ) {
                                        let doc =
                                            bashmenu_core::load_tool_doc_markdown("menuedit.md");
                                        active_modal = ActiveModal::Help(HelpModal::new(
                                            "Visual Menu Editor Guide",
                                            &doc,
                                        ));
                                    }
                                }
                                KeyCode::F(2) => {
                                    toggle_all_nodes(&menu, &mut expanded_paths);
                                    toast_rack.add(ToastNotification {
                                        title: Some("Menu Editor".to_string()),
                                        message: "Toggled all branches".to_string(),
                                        severity: ToastSeverity::Information,
                                        timeout_secs: 1.5,
                                    });
                                }
                                KeyCode::F(3) => {
                                    active_modal = ActiveModal::AsciiPicker(AsciiGridModal::new(
                                        t!("common.dialogs.ascii_table_title"),
                                        196,
                                    ));
                                }
                                KeyCode::F(4) => {
                                    active_modal = ActiveModal::GlyphSearch(InputModal::new(
                                        t!("common.dialogs.search_glyphs_title"),
                                        t!("common.dialogs.search_glyphs_prompt"),
                                        "",
                                    ));
                                }
                                KeyCode::F(5) => {
                                    let ph_cfg = cfg.clone().unwrap_or_default();
                                    let ph_ctx =
                                        MacroContext::new(&ph_cfg).with_allow_command_macros(false);
                                    let ph_text = render_placeholder_help_text(&ph_ctx);
                                    active_modal = ActiveModal::Help(
                                        HelpModal::new(t!("bashedit.placeholders_title"), &ph_text)
                                            .with_value_marquee(true),
                                    );
                                }
                                KeyCode::F(6) => {
                                    let start_dir = menu_path
                                        .parent()
                                        .filter(|p| !p.as_os_str().is_empty())
                                        .map(Path::to_path_buf)
                                        .unwrap_or_else(|| {
                                            std::env::current_dir()
                                                .unwrap_or_else(|_| PathBuf::from("."))
                                        });
                                    active_modal =
                                        ActiveModal::ImportFilePicker(FilePickerModal::new(
                                            t!("menuedit.import_file_title"),
                                            &start_dir,
                                            false,
                                        ));
                                }
                                KeyCode::F(7) => {
                                    if let Some(sel) = visible_nodes.get(selected_node_idx) {
                                        let lbl = sel.item.label.clone();
                                        let selected_opt_label = if sel.item.submenu.is_some() {
                                            t!("menuedit.export_opt_folder", name => &lbl)
                                        } else {
                                            t!("menuedit.export_opt_item", name => &lbl)
                                        };
                                        let options = vec![
                                            ("selected".to_string(), selected_opt_label),
                                            (
                                                "entire".to_string(),
                                                t!("menuedit.export_opt_entire"),
                                            ),
                                        ];
                                        active_modal =
                                            ActiveModal::ExportScopePicker(RadioModal::new(
                                                t!("menuedit.export_title"),
                                                t!("menuedit.export_scope_prompt"),
                                                options,
                                                "selected",
                                            ));
                                    } else {
                                        let default_fname = slugify_export_filename(&menu.title);
                                        let start_dir = menu_path
                                            .parent()
                                            .filter(|p| !p.as_os_str().is_empty())
                                            .map(Path::to_path_buf)
                                            .unwrap_or_else(|| {
                                                std::env::current_dir()
                                                    .unwrap_or_else(|_| PathBuf::from("."))
                                            });
                                        let picker = FilePickerModal::new(
                                            t!("menuedit.export_file_title"),
                                            &start_dir,
                                            false,
                                        )
                                        .with_save_as(true)
                                        .with_file_name(&default_fname);
                                        active_modal =
                                            ActiveModal::ExportFilePicker(picker, menu.clone());
                                    }
                                }
                                KeyCode::Char('a') | KeyCode::Char('A') | KeyCode::Insert => {
                                    active_modal = ActiveModal::TypePicker(
                                        ItemTypePickerModal::new("command"),
                                        None,
                                    );
                                }
                                KeyCode::Char('e') | KeyCode::Enter => {
                                    if let Some(node) = visible_nodes.get(selected_node_idx) {
                                        active_modal = ActiveModal::ItemEdit(
                                            Box::new(ItemEditModal::new(&node.item)),
                                            node.path.clone(),
                                            None,
                                        );
                                    }
                                }
                                KeyCode::Char('t') => {
                                    if let Some(node) = visible_nodes.get(selected_node_idx) {
                                        active_modal = ActiveModal::TypePicker(
                                            ItemTypePickerModal::new("command"),
                                            Some(node.path.clone()),
                                        );
                                    }
                                }
                                KeyCode::Char('d') | KeyCode::Char('D') => {
                                    if let Some(node) = visible_nodes.get(selected_node_idx) {
                                        if let Some(new_p) = menuedit_cli::duplicate_item(
                                            &mut menu,
                                            &node.path,
                                            &mut expanded_paths,
                                        ) {
                                            is_modified = true;
                                            toast_rack.add(ToastNotification {
                                                title: Some("Menu Editor".to_string()),
                                                message: "Duplicated item".to_string(),
                                                severity: ToastSeverity::Information,
                                                timeout_secs: 1.5,
                                            });
                                            let new_vis = flatten_tree(&menu, &expanded_paths);
                                            if let Some(pos) =
                                                new_vis.iter().position(|n| n.path == new_p)
                                            {
                                                selected_node_idx = pos;
                                            }
                                        }
                                    }
                                }
                                KeyCode::Delete => {
                                    if let Some(node) = visible_nodes.get(selected_node_idx) {
                                        active_modal = ActiveModal::ConfirmDelete(
                                            ConfirmModal::new(
                                                t!("menuedit.delete_item_title"),
                                                t!(
                                                    "menuedit.delete_item_confirm",
                                                    label => &node.item.label
                                                ),
                                            ),
                                            node.path.clone(),
                                        );
                                    }
                                }
                                KeyCode::Char('m') => {
                                    if let Some(node) = visible_nodes.get(selected_node_idx) {
                                        if let Some(new_p) =
                                            move_down_sibling(&mut menu, &node.path)
                                        {
                                            is_modified = true;
                                            toast_rack.add(ToastNotification {
                                                title: Some("Menu Editor".to_string()),
                                                message: "Moved item down".to_string(),
                                                severity: ToastSeverity::Information,
                                                timeout_secs: 1.5,
                                            });
                                            let new_vis = flatten_tree(&menu, &expanded_paths);
                                            if let Some(pos) =
                                                new_vis.iter().position(|n| n.path == new_p)
                                            {
                                                selected_node_idx = pos;
                                            }
                                        }
                                    }
                                }
                                KeyCode::Char('M') => {
                                    if let Some(node) = visible_nodes.get(selected_node_idx) {
                                        if let Some(new_p) = move_up_sibling(&mut menu, &node.path)
                                        {
                                            is_modified = true;
                                            toast_rack.add(ToastNotification {
                                                title: Some("Menu Editor".to_string()),
                                                message: "Moved item up".to_string(),
                                                severity: ToastSeverity::Information,
                                                timeout_secs: 1.5,
                                            });
                                            let new_vis = flatten_tree(&menu, &expanded_paths);
                                            if let Some(pos) =
                                                new_vis.iter().position(|n| n.path == new_p)
                                            {
                                                selected_node_idx = pos;
                                            }
                                        }
                                    }
                                }
                                KeyCode::Char('>') => {
                                    if let Some(node) = visible_nodes.get(selected_node_idx) {
                                        if let Some(new_p) =
                                            indent_item(&mut menu, &node.path, &mut expanded_paths)
                                        {
                                            is_modified = true;
                                            toast_rack.add(ToastNotification {
                                                title: Some("Menu Editor".to_string()),
                                                message: "Indented item into submenu".to_string(),
                                                severity: ToastSeverity::Information,
                                                timeout_secs: 1.5,
                                            });
                                            let new_vis = flatten_tree(&menu, &expanded_paths);
                                            if let Some(pos) =
                                                new_vis.iter().position(|n| n.path == new_p)
                                            {
                                                selected_node_idx = pos;
                                            }
                                        }
                                    }
                                }
                                KeyCode::Char('<') => {
                                    if let Some(node) = visible_nodes.get(selected_node_idx) {
                                        if let Some(new_p) = outdent_item(&mut menu, &node.path) {
                                            is_modified = true;
                                            toast_rack.add(ToastNotification {
                                                title: Some("Menu Editor".to_string()),
                                                message: "Outdented item to parent level"
                                                    .to_string(),
                                                severity: ToastSeverity::Information,
                                                timeout_secs: 1.5,
                                            });
                                            let new_vis = flatten_tree(&menu, &expanded_paths);
                                            if let Some(pos) =
                                                new_vis.iter().position(|n| n.path == new_p)
                                            {
                                                selected_node_idx = pos;
                                            }
                                        }
                                    }
                                }
                                KeyCode::Char('s') => {
                                    if let Err(e) = save_menu(&menu_path, &menu) {
                                        toast_rack.add(ToastNotification {
                                            title: Some("Error".to_string()),
                                            message: format!("Failed to save menu: {}", e),
                                            severity: ToastSeverity::Error,
                                            timeout_secs: 3.0,
                                        });
                                    } else {
                                        is_modified = false;
                                        toast_rack.add(ToastNotification {
                                            title: Some("Save Menu".to_string()),
                                            message: "Saved menu to disk".to_string(),
                                            severity: ToastSeverity::Information,
                                            timeout_secs: 2.0,
                                        });
                                    }
                                }
                                KeyCode::Esc | KeyCode::Char('q') => {
                                    if is_modified {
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
        } else if matches!(active_modal, ActiveModal::None)
            && footer_hover.check_hover_timeout(has_hidden && area.height >= 12)
        {
            need_redraw = true;
        }

        if last_marquee_tick.elapsed() >= marquee_interval {
            match &mut active_modal {
                ActiveModal::None => {
                    marquee_tracker.tick();
                    need_redraw = true;
                }
                ActiveModal::Help(modal) => {
                    if modal.tick_marquee() {
                        need_redraw = true;
                    }
                }
                ActiveModal::TypePicker(modal, _) => {
                    if modal.tick_marquee() {
                        need_redraw = true;
                    }
                }
                ActiveModal::ExportScopePicker(modal)
                | ActiveModal::ImportPlacementPicker(modal, _) => {
                    if modal.tick_marquee() {
                        need_redraw = true;
                    }
                }
                ActiveModal::ItemEdit(_, _, Some(child)) => match child.as_mut() {
                    ChildModal::Help(modal) => {
                        if modal.tick_marquee() {
                            need_redraw = true;
                        }
                    }
                    ChildModal::TypePicker(modal) => {
                        if modal.tick_marquee() {
                            need_redraw = true;
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
            last_marquee_tick = std::time::Instant::now();
        }
    }

    Ok(())
}

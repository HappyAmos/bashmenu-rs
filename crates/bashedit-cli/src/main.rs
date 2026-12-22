//! Full-screen terminal text editor with tab support, colocated swap files,
//! and crash recovery.

use anyhow::Result;
use bashedit_cli::spell::{
    compute_fenced_code_flags, is_col_in_spans, replace_all_prose_occurrences,
    replace_span_in_line, SpellCheckModal, SpellChecker, SpellModalAction,
};
use bashedit_cli::{
    build_bashedit_status_badges, compute_visual_lines, cursor_to_visual, get_swap_path,
    is_pid_running, move_visual_down, move_visual_end, move_visual_home, move_visual_up,
    page_visual_down, page_visual_up, read_swap_file, remove_swap_file, EditorBuffer,
    EditorStatusSnapshot, KeyboardLockState, StatusBadge, StatusBadgeKind, SwapHeader, VisualLine,
};
use bashmenu_core::{
    interpolate_placeholders, load_config, load_themes, load_tool_doc_markdown,
    markdown_reference_text, render_placeholder_help_text, t, BashMenuConfig, MacroContext, Theme,
    ToastNotification, ToastSeverity,
};
use bashmenu_tui::{
    collect_theme_colors, format_picker_color_code, install_panic_hook, AsciiGridModal,
    ColorPickerModal, ConfirmModal, FilePickerModal, HelpModal, InputModal, ResolvedThemeStyles,
    TerminalGuard, ThemeActivity, ToastRack,
};
use clap::Parser;
use crossterm::event::{
    Event, KeyCode, KeyEventKind, KeyEventState, KeyModifiers, MouseButton, MouseEventKind,
};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// Command-line argument configuration for the `bashedit` text editor.
#[derive(Parser, Debug)]
#[command(
    name = "bashedit",
    author,
    version = bashmenu_core::FULL_VERSION,
    about = "Terminal text editor with crash recovery, tabs, and colocated swap files"
)]
struct Cli {
    /// File to edit (leave blank for empty unsaved buffer)
    #[arg(value_name = "FILE")]
    file: Option<PathBuf>,

    /// Open in read-only mode
    #[arg(short, long)]
    read_only: bool,

    /// Tab stop width (spaces per tab)
    #[arg(long, default_value = "4")]
    tabstop: usize,

    /// Display visible glyphs for space and tab characters
    #[arg(long)]
    show_whitespace: bool,

    /// Soft-wrap long lines to fit terminal viewport
    #[arg(long)]
    wrap: bool,

    /// Convert tab keypresses to spaces instead of raw tab characters
    #[arg(long, default_value = "true", action = clap::ArgAction::Set)]
    tab_to_spaces: bool,

    /// Disable automatic indentation on Enter
    #[arg(long)]
    no_auto_indent: bool,

    /// Explicit syntax highlighting language (e.g. "rust", "markdown", "bash", "plain")
    #[arg(long)]
    syntax: Option<String>,

    /// Disable syntax highlighting
    #[arg(long)]
    no_syntax: bool,

    /// Initial line number to jump to
    #[arg(short, long, default_value = "1")]
    line: usize,

    /// Theme override name
    #[arg(short, long)]
    theme: Option<String>,

    /// Load and save configuration files in current working directory
    #[arg(long)]
    local: bool,

    /// Load configuration files strictly from repository defaults directory
    #[arg(long)]
    repo: bool,

    /// HTML layout template name (e.g. `bashedit` or custom file in `layouts/`)
    #[arg(long)]
    layout: Option<String>,

    /// Override active locale (e.g. "en_US", "es_ES", or path to YAML locale file)
    #[arg(short = 'L', long = "locale")]
    locale: Option<String>,

    /// Enable live inline spell checking on startup (defaults to off; toggle with F10)
    #[arg(long)]
    spell: bool,

    /// Debug mode: load configuration normally, but block all file and config saves
    #[arg(short = 'N', long = "no-save")]
    no_save: bool,
}

/// Action identifiers triggered by keyboard shortcuts or clicking in
/// the footer help gutter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FooterAction {
    /// Open full editor help and manual
    HelpManual,
    /// Toggle whitespace glyph visibility
    ToggleWhitespace,
    /// Open ASCII table character picker modal
    AsciiTable,
    /// Open 256-color palette viewer modal
    ViewColors,
    /// Open dynamic macro placeholders reference
    PlaceholdersHelp,
    /// Launch markdown preview pager (safe, F6)
    MarkdownPreview,
    /// Launch markdown preview pager with command macros enabled (unsafe, Shift+F6)
    MarkdownPreviewUnsafe,
    /// Toggle line number gutter display
    ToggleLineno,
    /// Toggle soft-wrap text display
    ToggleWrap,
    /// Toggle live inline spell checking (F10)
    ToggleSpell,
    /// Open interactive spell check fix modal (F12)
    SpellFix,
    /// Open Markdown syntax reference modal (F8)
    MarkdownReference,
    /// Open HTML & Layout reference documentation (Shift+F8)
    HtmlLayoutReference,
    /// Create a new untitled editor tab
    NewTab,
    /// Open file browser modal
    OpenFile,
    /// Save current active tab to disk
    SaveFile,
    /// Open Save As file browser dialog
    SaveFileAs,
    /// Open text search input prompt (`Ctrl+F`)
    Search,
    /// Toggle 80-column vertical ruler (`Alt+|`)
    ToggleColumnRuler,
    /// Undo last editing action
    Undo,
    /// Switch focus to the next open tab
    NextTab,
    /// Close buffer or exit the editor
    Exit,
}

/// Hit-testing region for mouse clicks on the footer help gutter.
struct FooterHitRegion {
    /// Zero-based vertical row index
    row: u16,
    /// Starting terminal column index (inclusive)
    start_x: u16,
    /// Ending terminal column index (exclusive)
    end_x: u16,
    /// Target action triggered by clicking inside this region
    action: FooterAction,
}

/// Active popup modal dialog currently being presented in the text editor.
enum ActiveModal {
    /// No modal active; text editor buffer receives keyboard and mouse input.
    None,
    /// Swap file recovery dialog for recovering crash files.
    SwapRecovery {
        /// Header metadata read from the colocated `.swp` file
        header: SwapHeader,
        /// Recovered text lines extracted from the swap payload
        recovered_lines: Vec<String>,
        /// Index of the editor tab undergoing recovery
        tab_idx: usize,
    },
    /// Confirmation dialog before closing a tab with unsaved modifications.
    ConfirmCloseTab {
        /// Index of the editor tab to be closed
        tab_idx: usize,
        /// Confirm dialog modal state
        modal: ConfirmModal,
    },
    /// Confirmation dialog before exiting editor with unsaved modifications
    /// across any tabs.
    ConfirmExit(ConfirmModal),
    /// File picker modal for Save As target path selection.
    SaveAs(FilePickerModal),
    /// Search query text input prompt modal.
    Search(InputModal),
    /// File picker modal for opening an existing file into a new tab.
    OpenFile(FilePickerModal),
    /// Interactive help and manual viewer modal.
    HelpManual(HelpModal),
    /// Dynamic macro placeholders reference modal.
    PlaceholdersHelp(HelpModal),
    /// Markdown formatting cheatsheet modal.
    MarkdownReference(HelpModal),
    /// ASCII table character picker modal.
    AsciiTable(AsciiGridModal),
    /// Interactive TrueColor / 256-color / Hex / Theme picker modal.
    ViewColors(ColorPickerModal),
    /// Interactive spell check fix/suggestions modal (F12).
    SpellCheck(SpellCheckModal),
}

/// Generates a 128-bit unpredictable hex token for temporary filenames.
fn generate_random_hex_token() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut bytes = [0u8; 16];

    #[cfg(unix)]
    let filled_from_os = std::fs::File::open("/dev/urandom")
        .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut bytes))
        .is_ok();
    #[cfg(not(unix))]
    let filled_from_os = false;

    if !filled_from_os {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let mut h1 = RandomState::new().build_hasher();
        h1.write_u32(std::process::id());
        h1.write_u128(nanos);
        h1.write_u64(seq);
        let mut h2 = RandomState::new().build_hasher();
        h2.write_u64(h1.finish());
        h2.write_u64(seq.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        bytes[..8].copy_from_slice(&h1.finish().to_ne_bytes());
        bytes[8..].copy_from_slice(&h2.finish().to_ne_bytes());
    }

    let mut hex = String::with_capacity(32);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

/// Resolves the preferred temporary directory for Markdown preview files,
/// favoring `$XDG_RUNTIME_DIR` when available and falling back to `temp_dir()`.
fn preview_base_dir() -> PathBuf {
    if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR") {
        let trimmed = runtime_dir.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if p.is_dir() {
                return p;
            }
        }
    }
    std::env::temp_dir()
}

/// Creates an exclusive (`O_EXCL`), owner-only (`0600` on Unix) temporary
/// Markdown file with an unpredictable random suffix and writes `md_text`.
fn create_secure_preview_file(md_text: &str) -> std::io::Result<PathBuf> {
    use std::io::Write;
    #[cfg(unix)]
    use std::os::unix::fs::OpenOptionsExt;

    let base_dir = preview_base_dir();
    for _ in 0..16 {
        let token = generate_random_hex_token();
        let candidate = base_dir.join(format!("bashedit_md_preview_{token}.md"));
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        opts.mode(0o600);
        match opts.open(&candidate) {
            Ok(mut file) => {
                file.write_all(md_text.as_bytes())?;
                file.flush()?;
                return Ok(candidate);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "failed to allocate unique preview temp file",
    ))
}

/// Expands BashMenu macro placeholders in `raw_md` for Markdown preview.
///
/// Expands BashMenu placeholders for `bashedit` Markdown Preview.
///
/// External `{command:...}` / `{cmd:...}` macros stay blocked in safe preview
/// (`F6`) and are only executed when `allow_commands` is explicitly enabled
/// (`Shift+F6` / `F18`).
fn render_markdown_preview_text(
    raw_md: &str,
    config: &BashMenuConfig,
    allow_commands: bool,
) -> String {
    let mut ctx = MacroContext::new(config);
    ctx.allow_command_macros = allow_commands;
    interpolate_placeholders(raw_md, &ctx)
}

/// Constructs the interactive [`ColorPickerModal`] configured identically to
/// `themeedit` (256 Palette, TrueColor HSV, Hex Code, and active Theme tabs,
/// plus background-derived swatches when the active theme has a wallpaper).
fn build_color_picker_modal(active_theme: Option<&Theme>) -> ColorPickerModal {
    let mut picker =
        ColorPickerModal::new(t!("common.dialogs.color_grid_title"), Color::Indexed(7));
    if let Some(theme) = active_theme {
        picker = picker.with_theme_palette(collect_theme_colors(theme));
        if let Some(resolved_wp) = theme
            .wallpaper_config()
            .and_then(|wp| wp.image)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .and_then(|s| bashmenu_tui::resolve_wallpaper_path(&s))
        {
            if let Ok((swatches_256, swatches_rgb)) =
                bashmenu_tui::extract_image_swatches(&resolved_wp)
            {
                picker = picker.with_background_palette(swatches_256, swatches_rgb);
            }
        }
    }
    picker
}

/// Spawns `bmpager` in markdown mode via `TerminalGuard::suspend_keep_alt`
/// to preview document.
fn launch_markdown_preview(
    guard: &mut TerminalGuard,
    tab: &EditorBuffer,
    config: &BashMenuConfig,
    active_theme: Option<&str>,
    allow_commands: bool,
) {
    let pager_bin = bashmenu_core::locate_companion_tool("bmpager");
    let raw_md = tab.lines.join("\n");
    let md_text = render_markdown_preview_text(&raw_md, config, allow_commands);
    let base_dir = tab
        .file_path
        .as_ref()
        .and_then(|p| p.parent())
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .or_else(|| std::env::current_dir().ok());
    if let Ok(temp_file) = create_secure_preview_file(&md_text) {
        let _ = guard.suspend_keep_alt(|| {
            let mut cmd = Command::new(&pager_bin);
            bashmenu_core::apply_runtime_mode_args(&mut cmd);
            cmd.arg("--markdown")
                .arg("--no-file")
                .arg("--remote-images");
            if let Some(theme) = active_theme.map(str::trim).filter(|s| !s.is_empty()) {
                cmd.arg("--theme").arg(theme);
            }
            if let Some(ref dir) = base_dir {
                cmd.arg("--base-dir").arg(dir);
            }
            let _ = cmd.arg(&temp_file).status();
            Ok(())
        });
        let _ = std::fs::remove_file(&temp_file);
    }
}

/// Expands a leading `~/` prefix in a filesystem path to the user's home
/// directory.
fn resolve_path_tilde(path: &Path) -> PathBuf {
    if let Some(stripped) = path.to_str().and_then(|s| s.strip_prefix("~/")) {
        if let Ok(home) = std::env::var("HOME") {
            PathBuf::from(home).join(stripped)
        } else {
            path.to_path_buf()
        }
    } else {
        path.to_path_buf()
    }
}

/// Constructs a file picker modal configured for 'Save As' destination
/// selection.
/// Returns `true` when the key chord should open the Save As dialog:
/// `Ctrl+Shift+S` (modern terminals) or `Alt+S` (universal fallback for
/// terminals/TTYs that cannot distinguish `Ctrl+Shift+S` from `Ctrl+S`).
fn is_save_as_shortcut(code: KeyCode, modifiers: KeyModifiers) -> bool {
    let has_ctrl = modifiers.contains(KeyModifiers::CONTROL);
    let has_shift = modifiers.contains(KeyModifiers::SHIFT);
    let has_alt = modifiers.contains(KeyModifiers::ALT);
    match code {
        KeyCode::Char('S') if has_ctrl => true,
        KeyCode::Char('s') if has_ctrl && has_shift => true,
        KeyCode::Char('s') | KeyCode::Char('S') if has_alt && !has_ctrl => true,
        _ => false,
    }
}

fn make_save_as_modal(tab: &EditorBuffer) -> FilePickerModal {
    let home_dir = std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    let start_dir = tab
        .file_path
        .as_ref()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf())
        .unwrap_or(home_dir);
    let mut picker = FilePickerModal::new(t!("common.dialogs.save_as_title"), &start_dir, false)
        .with_save_as(true);
    if let Some(ref path) = tab.file_path {
        picker = picker.with_initial_selection(path);
        if let Some(fname) = path.file_name().and_then(|s| s.to_str()) {
            picker = picker.with_file_name(fname);
        }
    }
    picker
}

/// Builds the localized `clap::Command` for `bashedit`.
fn build_cli_command() -> clap::Command {
    use clap::CommandFactory;
    Cli::command()
        .about(t!("cli.bashedit.about"))
        .help_template(t!("cli.help_template"))
        .disable_help_flag(true)
        .disable_version_flag(true)
        .mut_arg("file", |a| a.help(t!("cli.bashedit.file")))
        .mut_arg("read_only", |a| a.help(t!("cli.bashedit.read_only")))
        .mut_arg("tabstop", |a| a.help(t!("cli.bashedit.tabstop")))
        .mut_arg("show_whitespace", |a| {
            a.help(t!("cli.bashedit.show_whitespace"))
        })
        .mut_arg("wrap", |a| a.help(t!("cli.bashedit.wrap")))
        .mut_arg("tab_to_spaces", |a| {
            a.help(t!("cli.bashedit.tab_to_spaces"))
        })
        .mut_arg("no_auto_indent", |a| {
            a.help(t!("cli.bashedit.no_auto_indent"))
        })
        .mut_arg("syntax", |a| a.help(t!("cli.bashedit.syntax")))
        .mut_arg("no_syntax", |a| a.help(t!("cli.bashedit.no_syntax")))
        .mut_arg("line", |a| a.help(t!("cli.bashedit.line")))
        .mut_arg("theme", |a| a.help(t!("cli.bashedit.theme")))
        .mut_arg("local", |a| a.help(t!("cli.bashedit.local")))
        .mut_arg("repo", |a| a.help(t!("cli.bashmenu.repo")))
        .mut_arg("layout", |a| a.help(t!("cli.bashedit.layout")))
        .mut_arg("locale", |a| a.help(t!("cli.bashedit.locale")))
        .mut_arg("spell", |a| a.help(t!("cli.bashedit.spell")))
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

/// Main application entrypoint for `bashedit`.
fn main() -> Result<()> {
    install_panic_hook();

    bashmenu_core::preinit_locale_from_args(false);
    let matches = build_cli_command().get_matches();
    let cli =
        <Cli as clap::FromArgMatches>::from_arg_matches(&matches).unwrap_or_else(|e| e.exit());
    bashmenu_core::init_runtime_path_mode(cli.local, cli.repo);
    bashmenu_core::init_no_save_mode(cli.no_save);
    let mut guard = TerminalGuard::init()?;

    // Load active theme configuration respecting --local / --repo / standard inheritance
    let config_path = bashmenu_core::resolve_app_path(Path::new("bashmenu.yml"));
    let themes_path = bashmenu_core::resolve_app_path(Path::new("bashmenu.themes"));
    let config = load_config(&config_path).unwrap_or_default();

    bashmenu_core::init_locale_from_env(cli.locale.as_deref(), config.settings.locale.as_deref());

    let themes = load_themes(&themes_path).unwrap_or_default();
    let use_nerd = config.settings.use_nerd_fonts.unwrap_or(false);

    let active_theme_name = cli.theme.as_deref().unwrap_or(&config.theme);
    let active_theme = if bashmenu_core::is_default_theme_spec(active_theme_name) {
        None
    } else {
        themes.get(active_theme_name)
    };

    let styles = active_theme
        .map(|t| ResolvedThemeStyles::from_theme_for_activity(t, use_nerd, ThemeActivity::BashEdit))
        .unwrap_or_else(ResolvedThemeStyles::builtin_default);
    let modal_styles = active_theme
        .map(|t| ResolvedThemeStyles::from_theme_for_activity(t, use_nerd, ThemeActivity::Modals))
        .unwrap_or_else(ResolvedThemeStyles::builtin_default);
    let toast_styles = active_theme
        .map(|t| ResolvedThemeStyles::from_theme_for_activity(t, use_nerd, ThemeActivity::Toasts))
        .unwrap_or_else(ResolvedThemeStyles::builtin_default);

    // Initialize document tabs
    let mut tabs: Vec<EditorBuffer> = Vec::new();
    let mut pending_recovery = None;

    if let Some(ref path) = cli.file {
        let actual_path = resolve_path_tilde(path);
        let swp_path = get_swap_path(&actual_path);
        let recovery = if swp_path.exists() {
            read_swap_file(&swp_path)
        } else {
            None
        };
        let mut buf = EditorBuffer::open(&actual_path)?;
        if cli.read_only {
            buf.is_read_only = true;
        }
        if cli.line > 1 && cli.line <= buf.lines.len() {
            buf.cursor_row = cli.line - 1;
        }
        tabs.push(buf);
        if let Some((header, lines)) = recovery {
            pending_recovery = Some((header, lines, 0));
        }
    } else {
        tabs.push(EditorBuffer::new_empty());
    }
    if let Some(ref syn) = cli.syntax {
        tabs[0].set_syntax_override(Some(syn.clone()));
    }

    let mut active_tab_idx = 0;
    let mut show_line_numbers = true;
    let mut show_whitespace = cli.show_whitespace;
    let mut soft_wrap = cli.wrap;
    let mut show_column_ruler = false;
    let tab_to_spaces = cli.tab_to_spaces;
    let mut auto_indent = !cli.no_auto_indent;
    let mut syntax_enabled = !cli.no_syntax;
    let mut show_help_gutter = true;
    let mut spell_enabled = cli.spell;
    let mut spell_checker: Option<SpellChecker> = if spell_enabled {
        Some(SpellChecker::load_default())
    } else {
        None
    };
    let mut spell_skipped: std::collections::HashSet<(usize, usize)> =
        std::collections::HashSet::new();
    let mut shared_cutbuffer: Vec<String> = Vec::new();

    let mut active_modal = if let Some((header, lines, tab_idx)) = pending_recovery {
        ActiveModal::SwapRecovery {
            header,
            recovered_lines: lines,
            tab_idx,
        }
    } else {
        ActiveModal::None
    };

    let mut last_grid_origin = (0, 0);
    let mut toast_rack = ToastRack::new();
    let mut fallback_locks = KeyboardLockState::default();
    let mut last_marquee_tick = std::time::Instant::now();
    let marquee_interval = Duration::from_millis(250);

    // Clear initial static status text ("Ready" / "New Buffer") so startup doesn't pop a toast
    for t in &mut tabs {
        t.status_message.clear();
    }

    // Resolve active HTML layout template for bashedit
    let requested_layout = cli
        .layout
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            config
                .settings
                .bashedit_layout
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .or_else(|| {
            active_theme
                .and_then(|t| t.bashedit_layout.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        });
    let layouts_dir = bashmenu_tui::active_layouts_config_dir();
    let (active_layout, layout_warn) =
        bashmenu_tui::load_named_bashedit_layout(requested_layout, layouts_dir.as_deref(), None);
    bashmenu_tui::init_active_modal_layouts(Some(&config.settings), active_theme);
    if let Some(warn) = layout_warn {
        let mut toast = ToastNotification::new(
            warn,
            Some("Layout Warning".to_string()),
            toast_styles.toast_timeout,
        );
        toast.severity = ToastSeverity::Warning;
        toast_rack.add(toast);
    }

    let mut need_redraw = true;
    let mut coalesced_events: usize = 0;
    let mut last_size = (0u16, 0u16);
    let mut tab_click_regions: Vec<(usize, u16, u16)> = Vec::new();
    let mut tab_close_regions: Vec<(usize, u16, u16)> = Vec::new();
    let mut add_tab_region: Option<(u16, u16)> = None;
    let mut footer_hit_regions: Vec<FooterHitRegion> = Vec::new();

    loop {
        // Forward any transient editor status messages to toast notifications so the
        // bottom status bar stays strictly reserved for permanent status indicators.
        let pending_msg = std::mem::take(&mut tabs[active_tab_idx].status_message);
        if !pending_msg.is_empty() && pending_msg != "Ready" && pending_msg != "New Buffer" {
            let lower = pending_msg.to_ascii_lowercase();
            let sev = if lower.contains("error") || lower.contains("failed") {
                ToastSeverity::Error
            } else if lower.contains("read-only")
                || lower.contains("not found")
                || lower.contains("nothing to")
            {
                ToastSeverity::Warning
            } else {
                ToastSeverity::Information
            };
            let mut toast = ToastNotification::new(
                pending_msg,
                Some(t!("common.dialogs.info_title")),
                toast_styles.toast_timeout,
            );
            toast.severity = sev;
            toast_rack.add(toast);
        }

        let sys_locks = KeyboardLockState::read_system();
        let active_locks = KeyboardLockState {
            caps: sys_locks.caps.or(fallback_locks.caps),
            num: sys_locks.num.or(fallback_locks.num),
            scroll: sys_locks.scroll.or(fallback_locks.scroll),
        };

        let size = guard.terminal_mut().size()?;
        if (size.width, size.height) != last_size {
            last_size = (size.width, size.height);
            need_redraw = true;
        }
        let area = Rect::new(0, 0, size.width, size.height);
        let locale_dir = bashmenu_core::active_locale_dir();

        // Ensure active tab bounds
        if active_tab_idx >= tabs.len() {
            active_tab_idx = tabs.len().saturating_sub(1);
        }

        let cur_line_str = (tabs[active_tab_idx].cursor_row + 1).to_string();
        let total_l_str = tabs[active_tab_idx].lines.len().to_string();
        let cur_col_str = (tabs[active_tab_idx].cursor_col + 1).to_string();
        let pos_str = format!(
            "  {}  ",
            t!(
                "bashedit.line_col_indicator",
                line => &cur_line_str,
                total => &total_l_str,
                col => &cur_col_str
            )
        );
        let geom = bashmenu_tui::solve_bashedit_layout(
            area,
            &active_layout,
            locale_dir,
            show_line_numbers,
            show_help_gutter,
            pos_str.chars().count() as u16,
        );

        let editor_canvas_y = geom.canvas_rect.y;
        let editor_canvas_h = geom.canvas_rect.height as usize;
        let text_start_x = geom
            .canvas_rect
            .x
            .saturating_add(if geom.line_numbers_rect.is_none() {
                1
            } else {
                0
            });
        let text_w = geom
            .canvas_rect
            .width
            .saturating_sub(if geom.line_numbers_rect.is_none() {
                2
            } else {
                1
            }) as usize;

        let v_lines: Vec<VisualLine> = if soft_wrap {
            compute_visual_lines(&tabs[active_tab_idx].lines, text_w.max(1))
        } else {
            Vec::new()
        };

        // Adjust scrolling for active tab
        {
            let active_tab = &mut tabs[active_tab_idx];
            if soft_wrap {
                let (cursor_vrow, _) =
                    cursor_to_visual(&v_lines, active_tab.cursor_row, active_tab.cursor_col);
                if cursor_vrow < active_tab.scroll_row {
                    active_tab.scroll_row = cursor_vrow;
                } else if cursor_vrow >= active_tab.scroll_row + editor_canvas_h
                    && editor_canvas_h > 0
                {
                    active_tab.scroll_row = cursor_vrow.saturating_sub(editor_canvas_h - 1);
                }
                active_tab.scroll_col = 0;
            } else {
                if active_tab.cursor_row < active_tab.scroll_row {
                    active_tab.scroll_row = active_tab.cursor_row;
                } else if active_tab.cursor_row >= active_tab.scroll_row + editor_canvas_h
                    && editor_canvas_h > 0
                {
                    active_tab.scroll_row =
                        active_tab.cursor_row.saturating_sub(editor_canvas_h - 1);
                }

                if active_tab.cursor_col < active_tab.scroll_col {
                    active_tab.scroll_col = active_tab.cursor_col;
                } else if active_tab.cursor_col >= active_tab.scroll_col + text_w && text_w > 0 {
                    active_tab.scroll_col = active_tab.cursor_col.saturating_sub(text_w - 1);
                }
            }
        }

        let defer_redraw = need_redraw
            && coalesced_events < 12
            && bashmenu_tui::poll_event(Duration::ZERO).unwrap_or(false);

        if defer_redraw {
            coalesced_events += 1;
        } else if need_redraw {
            coalesced_events = 0;
            need_redraw = false;
            tab_click_regions.clear();
            tab_close_regions.clear();
            add_tab_region = None;
            footer_hit_regions.clear();

            guard.draw(|f| {
                let buf = f.buffer_mut();

                // Clear screen area with background style
                for y in area.y..area.y + area.height {
                    for x in area.x..area.x + area.width {
                        buf[(x, y)].reset();
                        buf[(x, y)].set_bg(styles.background);
                    }
                }

                if area.width < 10 || area.height < 6 {
                    return;
                }

                // Optional outer window frame & shadow when body border != none
                if geom.body_shadow {
                    bashmenu_tui::draw_box_drop_shadow(geom.window_rect, area, &styles, buf);
                }
                if geom.body_border != bashmenu_tui::BorderSpec::None {
                    use ratatui::widgets::{Block, BorderType, Borders, Widget};
                    let btype = match geom.body_border {
                        bashmenu_tui::BorderSpec::Double => BorderType::Double,
                        bashmenu_tui::BorderSpec::Rounded => BorderType::Rounded,
                        _ => BorderType::Plain,
                    };
                    let blk = Block::default()
                        .borders(Borders::ALL)
                        .border_type(btype)
                        .border_style(Style::default().fg(styles.border).bg(styles.background))
                        .style(Style::default().bg(styles.background));
                    blk.render(geom.window_rect, buf);
                }

                // 1. Header Bar (driven by bashedit.html)
                if let Some(hdr_rect) = geom.header_rect {
                    let active_name = tabs[active_tab_idx]
                        .file_path
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "Untitled".to_string());
                    let header_title = active_layout
                        .title
                        .as_deref()
                        .map(|tpl| format!("  {}  ", tpl.replace("{file}", &active_name)))
                        .unwrap_or_else(|| format!("  BashEdit - {}  ", active_name));

                    let base_hdr = bashmenu_tui::resolve_layout_token(
                        &styles,
                        geom.header_token.as_deref().or(Some("title")),
                    );
                    let header_bg = base_hdr.bg.unwrap_or(styles.background);
                    let header_bg_style = base_hdr.bg(header_bg).add_modifier(Modifier::BOLD);

                    for x in hdr_rect.x..hdr_rect.x + hdr_rect.width {
                        buf[(x, hdr_rect.y)].set_style(header_bg_style);
                    }

                    let title_x = hdr_rect.x
                        + (hdr_rect
                            .width
                            .saturating_sub(header_title.chars().count() as u16))
                            / 2;
                    let clipped_title: String =
                        header_title.chars().take(hdr_rect.width as usize).collect();
                    buf.set_string(title_x, hdr_rect.y, &clipped_title, header_bg_style);

                    let close_btn_label = " [X] ";
                    if hdr_rect.width >= close_btn_label.len() as u16 {
                        let close_btn_x =
                            hdr_rect.x + hdr_rect.width - close_btn_label.len() as u16;
                        buf.set_string(
                            close_btn_x,
                            hdr_rect.y,
                            close_btn_label,
                            styles
                                .window_close_button
                                .bg(header_bg)
                                .add_modifier(Modifier::BOLD),
                        );
                    }
                }

                // 2. Tab Bar (driven by bashedit.html)
                if let Some(tab_rect) = geom.tabs_rect {
                    let tab_bar_style = bashmenu_tui::resolve_layout_token(
                        &styles,
                        geom.tabs_token.as_deref().or(Some("unselected_tab")),
                    )
                    .bg(styles.background);

                    for x in tab_rect.x..tab_rect.x + tab_rect.width {
                        buf[(x, tab_rect.y)].set_style(tab_bar_style);
                    }

                    let tab_right = tab_rect.x + tab_rect.width;
                    let mut tab_x = tab_rect.x + 1;
                    for (idx, tab) in tabs.iter().enumerate() {
                        if tab_x >= tab_right {
                            break;
                        }
                        let name = tab
                            .file_path
                            .as_ref()
                            .and_then(|p| p.file_name())
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| "Untitled".to_string());
                        let mod_str = if tab.is_modified { " *" } else { "" };
                        let tab_label = format!(" {}: {}{} ", idx + 1, name, mod_str);
                        let rem = (tab_right - tab_x) as usize;
                        let clipped_lbl: String = tab_label.chars().take(rem).collect();
                        let label_len = clipped_lbl.chars().count() as u16;

                        let is_active = idx == active_tab_idx;
                        let tab_style = if is_active {
                            styles.selected_tab.add_modifier(Modifier::BOLD)
                        } else {
                            styles.unselected_tab
                        };

                        buf.set_string(tab_x, tab_rect.y, &clipped_lbl, tab_style);
                        let start_x = tab_x;
                        tab_x += label_len;
                        tab_click_regions.push((idx, start_x, tab_x));

                        if tabs.len() > 1 && tab_x + 3 <= tab_right {
                            let close_x = tab_x;
                            buf.set_string(close_x, tab_rect.y, " ✕ ", styles.window_close_button);
                            tab_x += 3;
                            tab_close_regions.push((idx, close_x, tab_x));
                        }
                    }

                    if tab_x + 7 <= tab_right {
                        let add_x = tab_x;
                        buf.set_string(add_x, tab_rect.y, " [ + ] ", styles.accent);
                        tab_x += 7;
                        add_tab_region = Some((add_x, tab_x));
                    }
                }

                // 3. Editor Canvas (driven by bashedit.html line_numbers + canvas rects)
                let tilde_x = geom
                    .line_numbers_rect
                    .map_or(text_start_x, |r| r.x.saturating_add(1));
                let (vis_doc_start, vis_doc_end) = if soft_wrap {
                    let first_v = tabs[active_tab_idx].scroll_row;
                    let last_v = (first_v + editor_canvas_h).min(v_lines.len());
                    if first_v < last_v {
                        (v_lines[first_v].doc_row, v_lines[last_v - 1].doc_row + 1)
                    } else {
                        (0, 0)
                    }
                } else {
                    let s = tabs[active_tab_idx].scroll_row;
                    let e = (s + editor_canvas_h).min(tabs[active_tab_idx].lines.len());
                    (s, e)
                };
                if syntax_enabled && vis_doc_start < vis_doc_end {
                    tabs[active_tab_idx].ensure_syntax_highlighted(vis_doc_end);
                }

                let active_tab = &tabs[active_tab_idx];
                let selection_range = active_tab.get_selection_range();
                let text_base_bg = styles.text.bg.unwrap_or(styles.background);
                type WrappedRowCache = (usize, Vec<char>, Vec<Option<Style>>, Vec<(usize, usize)>);
                let mut cached_wrapped_row: Option<WrappedRowCache> = None;
                let spell_fenced = if spell_enabled {
                    compute_fenced_code_flags(&active_tab.lines)
                } else {
                    Vec::new()
                };
                let spell_err_fg = styles.toast_error;
                let mut ch_buf = [0u8; 4];

                for view_row in 0..editor_canvas_h {
                    let screen_y = editor_canvas_y + view_row as u16;

                    if soft_wrap {
                        let v_idx = active_tab.scroll_row + view_row;

                        if v_idx >= v_lines.len() {
                            buf.set_string(tilde_x, screen_y, "~", styles.line_numbers);
                            continue;
                        }

                        let vl = &v_lines[v_idx];
                        let doc_row = vl.doc_row;

                        if let Some(ln_rect) = geom.line_numbers_rect {
                            let ln_style = bashmenu_tui::resolve_layout_token(
                                &styles,
                                geom.line_numbers_token.as_deref().or(Some("line_numbers")),
                            );
                            let l_num_str = if vl.is_first_chunk {
                                format!("{:>4} │ ", doc_row + 1)
                            } else {
                                "     │ ".to_string()
                            };
                            let clipped_ln: String =
                                l_num_str.chars().take(ln_rect.width as usize).collect();
                            buf.set_string(ln_rect.x, screen_y, &clipped_ln, ln_style);
                        }

                        let need_refresh = cached_wrapped_row
                            .as_ref()
                            .is_none_or(|(r, _, _, _)| *r != doc_row);
                        if need_refresh {
                            let line_str = &active_tab.lines[doc_row];
                            let chars: Vec<char> = line_str.chars().collect();
                            let row_styles = if syntax_enabled {
                                active_tab
                                    .cached_syntax_line(doc_row)
                                    .map(|spans| {
                                        build_line_char_styles(
                                            line_str,
                                            spans,
                                            &styles.syntax,
                                            text_base_bg,
                                        )
                                    })
                                    .unwrap_or_default()
                            } else {
                                Vec::new()
                            };
                            let row_spell = if spell_enabled {
                                spell_checker
                                    .as_ref()
                                    .map(|sc| {
                                        sc.find_misspelled_spans_in_line(
                                            line_str,
                                            spell_fenced.get(doc_row).copied().unwrap_or(false),
                                        )
                                    })
                                    .unwrap_or_default()
                            } else {
                                Vec::new()
                            };
                            cached_wrapped_row = Some((doc_row, chars, row_styles, row_spell));
                        }
                        let (_, chars, row_char_styles, row_spell_spans) =
                            cached_wrapped_row.as_ref().unwrap();
                        let slice_len = vl.end_col.saturating_sub(vl.start_col);

                        for view_col in 0..text_w {
                            let doc_col = vl.start_col + view_col;
                            let screen_x = text_start_x + view_col as u16;

                            if view_col < slice_len {
                                let raw_ch = chars.get(doc_col).copied().unwrap_or(' ');
                                let is_cursor = doc_row == active_tab.cursor_row
                                    && doc_col == active_tab.cursor_col;
                                let is_selected =
                                    is_cell_selected(selection_range, doc_row, doc_col);
                                let syn_style = row_char_styles.get(doc_col).copied().flatten();
                                let (display_ch, mut style) = editor_cell_appearance(
                                    raw_ch,
                                    doc_col,
                                    chars.len(),
                                    is_cursor,
                                    is_selected,
                                    show_whitespace,
                                    syn_style,
                                    &styles,
                                );
                                if spell_enabled
                                    && !is_cursor
                                    && !is_selected
                                    && is_col_in_spans(row_spell_spans, doc_col)
                                {
                                    if spell_err_fg != Color::Reset {
                                        style = style.fg(spell_err_fg);
                                    }
                                    style = style.add_modifier(Modifier::UNDERLINED);
                                }

                                buf.set_string(
                                    screen_x,
                                    screen_y,
                                    display_ch.encode_utf8(&mut ch_buf),
                                    style,
                                );
                            }
                        }

                        // Trailing cursor on wrapped row if at end of logical line
                        if vl.is_last_chunk
                            && doc_row == active_tab.cursor_row
                            && active_tab.cursor_col >= vl.end_col
                        {
                            let cursor_view_col = slice_len;
                            if cursor_view_col < text_w {
                                let cursor_style =
                                    ResolvedThemeStyles::cursor_style_for(styles.text);
                                let screen_x = text_start_x + cursor_view_col as u16;
                                buf.set_string(screen_x, screen_y, " ", cursor_style);
                            }
                        }
                    } else {
                        let doc_row = active_tab.scroll_row + view_row;

                        if doc_row >= active_tab.lines.len() {
                            buf.set_string(tilde_x, screen_y, "~", styles.line_numbers);
                            continue;
                        }

                        if let Some(ln_rect) = geom.line_numbers_rect {
                            let ln_style = bashmenu_tui::resolve_layout_token(
                                &styles,
                                geom.line_numbers_token.as_deref().or(Some("line_numbers")),
                            );
                            let l_num_str = format!("{:>4} │ ", doc_row + 1);
                            let clipped_ln: String =
                                l_num_str.chars().take(ln_rect.width as usize).collect();
                            buf.set_string(ln_rect.x, screen_y, &clipped_ln, ln_style);
                        }

                        let line_str = &active_tab.lines[doc_row];
                        let chars: Vec<char> = line_str.chars().collect();
                        let row_char_styles = if syntax_enabled {
                            active_tab
                                .cached_syntax_line(doc_row)
                                .map(|spans| {
                                    build_line_char_styles(
                                        line_str,
                                        spans,
                                        &styles.syntax,
                                        text_base_bg,
                                    )
                                })
                                .unwrap_or_default()
                        } else {
                            Vec::new()
                        };
                        let row_spell_spans = if spell_enabled {
                            spell_checker
                                .as_ref()
                                .map(|sc| {
                                    sc.find_misspelled_spans_in_line(
                                        line_str,
                                        spell_fenced.get(doc_row).copied().unwrap_or(false),
                                    )
                                })
                                .unwrap_or_default()
                        } else {
                            Vec::new()
                        };
                        for view_col in 0..text_w {
                            let doc_col = active_tab.scroll_col + view_col;
                            let screen_x = text_start_x + view_col as u16;

                            let raw_ch = chars.get(doc_col).copied().unwrap_or(' ');
                            let is_cursor = doc_row == active_tab.cursor_row
                                && doc_col == active_tab.cursor_col;
                            let is_selected = is_cell_selected(selection_range, doc_row, doc_col);
                            let syn_style = row_char_styles.get(doc_col).copied().flatten();
                            let (display_ch, mut style) = editor_cell_appearance(
                                raw_ch,
                                doc_col,
                                chars.len(),
                                is_cursor,
                                is_selected,
                                show_whitespace,
                                syn_style,
                                &styles,
                            );
                            if spell_enabled
                                && !is_cursor
                                && !is_selected
                                && is_col_in_spans(&row_spell_spans, doc_col)
                            {
                                if spell_err_fg != Color::Reset {
                                    style = style.fg(spell_err_fg);
                                }
                                style = style.add_modifier(Modifier::UNDERLINED);
                            }

                            buf.set_string(
                                screen_x,
                                screen_y,
                                display_ch.encode_utf8(&mut ch_buf),
                                style,
                            );
                        }

                        // Cursor rendered at trailing end of line
                        if doc_row == active_tab.cursor_row && active_tab.cursor_col >= chars.len()
                        {
                            let cursor_view_col =
                                active_tab.cursor_col.saturating_sub(active_tab.scroll_col);
                            if cursor_view_col < text_w {
                                let cursor_style =
                                    ResolvedThemeStyles::cursor_style_for(styles.text);
                                let screen_x = text_start_x + cursor_view_col as u16;
                                buf.set_string(screen_x, screen_y, " ", cursor_style);
                            }
                        }
                    }
                }

                if show_column_ruler {
                    const COLUMN_RULER_COL: usize = 80;
                    let ruler_doc_col = COLUMN_RULER_COL - 1;
                    let scroll_col = if soft_wrap { 0 } else { active_tab.scroll_col };
                    if ruler_doc_col >= scroll_col {
                        let view_col = ruler_doc_col - scroll_col;
                        if view_col < text_w {
                            let ruler_x = text_start_x + view_col as u16;
                            let ruler_style = styles.column_ruler;
                            let ruler_bg = ruler_style
                                .bg
                                .filter(|&c| c != Color::Reset)
                                .or_else(|| ruler_style.fg.filter(|&c| c != Color::Reset));
                            let sel_bg = styles.selection.bg;
                            for r_idx in 0..editor_canvas_h {
                                let y = editor_canvas_y + r_idx as u16;
                                let cell = &mut buf[(ruler_x, y)];
                                if cell.modifier.contains(Modifier::REVERSED)
                                    || (sel_bg.is_some()
                                        && sel_bg != Some(Color::Reset)
                                        && Some(cell.bg) == sel_bg)
                                {
                                    continue;
                                }
                                if cell.symbol().trim().is_empty() {
                                    let mut st = ruler_style;
                                    if st.bg.is_none() || st.bg == Some(Color::Reset) {
                                        st = st.bg(styles.background);
                                    }
                                    cell.set_symbol("│");
                                    cell.set_style(st);
                                } else if let Some(bg) = ruler_bg {
                                    cell.set_bg(bg);
                                }
                            }
                        }
                    }
                }

                // 4. Divider Line (driven by bashedit.html)
                if let Some(div_rect) = geom.divider_rect {
                    let div_ch = geom
                        .divider_char
                        .as_deref()
                        .filter(|s| !s.is_empty() && !s.starts_with('{'))
                        .unwrap_or("─");
                    let rep = div_ch.repeat(div_rect.width as usize);
                    let clipped: String = rep.chars().take(div_rect.width as usize).collect();
                    buf.set_string(div_rect.x, div_rect.y, &clipped, styles.divider);
                }

                // 5. Help Gutter / Legend (driven by bashedit.html)
                if let Some(help_rect) = geom.help_rect {
                    let help_inner_x = help_rect.x.saturating_add(1);
                    let legend_avail_w = help_rect.width.saturating_sub(2) as usize;
                    let help_tok_style = bashmenu_tui::resolve_layout_token(
                        &styles,
                        geom.help_token.as_deref().or(Some("help_text")),
                    );

                    if help_rect.height >= 1 && legend_avail_w > 0 {
                        let row1_y = help_rect.y;
                        let items_r1 = [
                            ("F1 Help", FooterAction::HelpManual),
                            ("F2 Whitespace", FooterAction::ToggleWhitespace),
                            ("F3 ASCII", FooterAction::AsciiTable),
                            ("F4 Colors", FooterAction::ViewColors),
                            ("F5 Macros", FooterAction::PlaceholdersHelp),
                            ("F6 MD", FooterAction::MarkdownPreview),
                            ("⇧F6 MD!", FooterAction::MarkdownPreviewUnsafe),
                            ("F7 Lineno", FooterAction::ToggleLineno),
                            ("F8 MD Ref", FooterAction::MarkdownReference),
                            ("⇧F8 HTML", FooterAction::HtmlLayoutReference),
                            ("F9 Wrap", FooterAction::ToggleWrap),
                        ];
                        let labels_r1: Vec<&str> = items_r1.iter().map(|(lbl, _)| *lbl).collect();
                        let (line_r1, ranges_r1) =
                            bashmenu_tui::spread_gutter_line_layout(&labels_r1, legend_avail_w);
                        buf.set_string(help_inner_x, row1_y, &line_r1, styles.footer);

                        for (idx, (start, end)) in ranges_r1.into_iter().enumerate() {
                            if idx < items_r1.len() {
                                let (label, action) = items_r1[idx];
                                let screen_start = help_inner_x + start as u16;
                                let screen_end = help_inner_x + end as u16;
                                buf.set_string(screen_start, row1_y, label, help_tok_style);
                                footer_hit_regions.push(FooterHitRegion {
                                    row: row1_y,
                                    start_x: screen_start,
                                    end_x: screen_end,
                                    action,
                                });
                            }
                        }
                    }

                    if help_rect.height >= 2 && legend_avail_w > 0 {
                        let row2_y = help_rect.y + 1;
                        let items_r2 = [
                            ("F10 Spell", FooterAction::ToggleSpell),
                            ("F12 Fix", FooterAction::SpellFix),
                            ("^N Tab", FooterAction::NewTab),
                            ("^O Open", FooterAction::OpenFile),
                            ("^S Save", FooterAction::SaveFile),
                            ("^⇧S SaveAs", FooterAction::SaveFileAs),
                            ("^F Find", FooterAction::Search),
                            ("Alt+| Ruler", FooterAction::ToggleColumnRuler),
                            ("^Z Undo", FooterAction::Undo),
                            ("Alt+←/→ Tab", FooterAction::NextTab),
                            ("^Q/ESC Exit", FooterAction::Exit),
                        ];
                        let labels_r2: Vec<&str> = items_r2.iter().map(|(lbl, _)| *lbl).collect();
                        let (line_r2, ranges_r2) =
                            bashmenu_tui::spread_gutter_line_layout(&labels_r2, legend_avail_w);
                        buf.set_string(help_inner_x, row2_y, &line_r2, styles.footer);

                        for (idx, (start, end)) in ranges_r2.into_iter().enumerate() {
                            if idx < items_r2.len() {
                                let (label, action) = items_r2[idx];
                                let screen_start = help_inner_x + start as u16;
                                let screen_end = help_inner_x + end as u16;
                                buf.set_string(screen_start, row2_y, label, help_tok_style);
                                footer_hit_regions.push(FooterHitRegion {
                                    row: row2_y,
                                    start_x: screen_start,
                                    end_x: screen_end,
                                    action,
                                });
                            }
                        }
                    }
                }

                // 6. Status Gutter (driven by bashedit.html position + badges cells)
                if let Some(pos_rect) = geom.position_rect {
                    let clipped_pos: String =
                        pos_str.chars().take(pos_rect.width as usize).collect();
                    buf.set_string(pos_rect.x, pos_rect.y, &clipped_pos, styles.text);
                }

                if let Some(badges_rect) = geom.badges_rect.or(geom.status_rect) {
                    let status_snap = EditorStatusSnapshot {
                        show_whitespace,
                        auto_indent,
                        soft_wrap,
                        syntax_enabled,
                        syntax_name: active_tab.syntax_name(),
                        locks: active_locks,
                        is_read_only: active_tab.is_read_only,
                        is_modified: active_tab.is_modified,
                    };
                    let right_budget = badges_rect.width.saturating_sub(2) as usize;
                    let mut badges =
                        build_bashedit_status_badges(status_snap, badges_rect.width < 80);
                    if spell_enabled {
                        badges.insert(
                            0,
                            StatusBadge {
                                text: if badges_rect.width < 80 {
                                    "SPL".to_string()
                                } else {
                                    "SPELL".to_string()
                                },
                                kind: StatusBadgeKind::Active,
                            },
                        );
                    }
                    let measure_badges = |items: &[bashedit_cli::StatusBadge]| -> usize {
                        items.iter().map(|b| b.text.chars().count()).sum::<usize>()
                            + items.len().saturating_sub(1) * 2
                    };
                    if measure_badges(&badges) > right_budget {
                        badges = build_bashedit_status_badges(status_snap, true);
                    }

                    let total_badges_w = measure_badges(&badges);
                    let mut bx = (badges_rect.x + badges_rect.width)
                        .saturating_sub(total_badges_w as u16 + 2)
                        .max(badges_rect.x);
                    let max_bx = badges_rect.x + badges_rect.width.saturating_sub(1);
                    for (idx, badge) in badges.iter().enumerate() {
                        if idx > 0 {
                            bx = bx.saturating_add(2);
                        }
                        if bx >= max_bx {
                            break;
                        }
                        let b_style = match badge.kind {
                            StatusBadgeKind::Active => styles.accent.add_modifier(Modifier::BOLD),
                            StatusBadgeKind::Inactive => styles.gutter.add_modifier(Modifier::DIM),
                            StatusBadgeKind::FileClean => Style::default()
                                .fg(styles.toast_info)
                                .add_modifier(Modifier::BOLD),
                            StatusBadgeKind::FileModified => Style::default()
                                .fg(styles.toast_warning)
                                .add_modifier(Modifier::BOLD),
                            StatusBadgeKind::FileReadOnly => Style::default()
                                .fg(styles.toast_error)
                                .add_modifier(Modifier::BOLD),
                        };
                        let rem = (max_bx - bx) as usize;
                        let clipped: String = badge.text.chars().take(rem).collect();
                        let w = clipped.chars().count() as u16;
                        buf.set_string(bx, badges_rect.y, &clipped, b_style);
                        bx = bx.saturating_add(w);
                    }
                }

                // Render every extra HTML element and nested leaf <td>
                bashmenu_tui::render_extra_layout_items_in_window(
                    &geom.extra_items,
                    geom.dir,
                    Some(geom.window_rect),
                    geom.body_border,
                    &styles,
                    buf,
                );

                // 7. Active Toasts
                toast_rack.render(area, &toast_styles, buf);

                // 8. Modals
                if let Some(orig) = render_modal(&mut active_modal, area, &modal_styles, &tabs, buf)
                {
                    last_grid_origin = orig;
                }
            })?;
        }

        let had_toasts = !toast_rack.is_empty();
        toast_rack.tick();
        if had_toasts && toast_rack.is_empty() {
            need_redraw = true;
        }
        for tab in &mut tabs {
            tab.flush_swap_if_idle(Duration::from_secs(2));
        }
        if last_marquee_tick.elapsed() >= marquee_interval {
            if let ActiveModal::PlaceholdersHelp(ref mut modal) = active_modal {
                if modal.tick_marquee() {
                    need_redraw = true;
                }
            }
            last_marquee_tick = std::time::Instant::now();
        }

        let poll_dur = if !toast_rack.is_empty() {
            Duration::from_millis(30)
        } else {
            Duration::from_millis(50)
        };

        // 9. Event Handling
        if bashmenu_tui::poll_event(poll_dur)? {
            let ev = bashmenu_tui::read_event()?;

            // Ignore mouse movement and key release events to eliminate latency and tearing
            if let Event::Mouse(m) = &ev {
                if m.kind == MouseEventKind::Moved {
                    if bashmenu_tui::tty_mouse::is_active() {
                        need_redraw = true;
                    }
                    continue;
                }
                if toast_rack.handle_mouse(m.column, m.row) {
                    need_redraw = true;
                    continue;
                }
            }
            if let Event::Key(k) = &ev {
                if k.kind == KeyEventKind::Release {
                    continue;
                }
                if k.state.contains(KeyEventState::CAPS_LOCK) {
                    fallback_locks.caps = Some(true);
                } else if fallback_locks.caps == Some(true) {
                    fallback_locks.caps = Some(false);
                }
                if k.state.contains(KeyEventState::NUM_LOCK) {
                    fallback_locks.num = Some(true);
                } else if fallback_locks.num == Some(true) {
                    fallback_locks.num = Some(false);
                }
            }
            need_redraw = true;

            // Handle active modal
            let handled_modal = handle_active_modal(
                &mut active_modal,
                &mut tabs,
                &mut active_tab_idx,
                &ev,
                area,
                cli.read_only,
                last_grid_origin,
                &mut toast_rack,
                &mut spell_checker,
                &mut spell_skipped,
            );

            if handled_modal {
                if tabs.is_empty() {
                    break;
                }
                continue;
            }

            if let Event::Paste(text) = &ev {
                if matches!(active_modal, ActiveModal::None) {
                    let active_tab = &mut tabs[active_tab_idx];
                    active_tab.paste_text(text);
                    continue;
                }
            }

            // If exit was chosen from exit modal:
            if let Event::Key(k) = &ev {
                if matches!(active_modal, ActiveModal::None) {
                    // Handle main editor key events
                    match k.code {
                        KeyCode::F(1) => {
                            if !bashmenu_tui::open_tool_doc_in_bmpager(
                                &mut guard,
                                "bashedit.md",
                                Some(active_theme_name),
                            ) {
                                let doc = load_tool_doc_markdown("bashedit.md");
                                active_modal = ActiveModal::HelpManual(HelpModal::new(
                                    t!("bashedit.help_manual_title"),
                                    &doc,
                                ));
                            }
                            continue;
                        }
                        KeyCode::F(2) => {
                            show_whitespace = !show_whitespace;
                            tabs[active_tab_idx].status_message = t!(
                                "bashedit.whitespace_display",
                                status => if show_whitespace {
                                    t!("bashedit.status_enabled")
                                } else {
                                    t!("bashedit.status_disabled")
                                }
                            );
                            continue;
                        }
                        KeyCode::F(3) => {
                            active_modal = ActiveModal::AsciiTable(AsciiGridModal::new(
                                t!("common.dialogs.ascii_table_title"),
                                65,
                            ));
                            continue;
                        }
                        KeyCode::F(4) => {
                            active_modal =
                                ActiveModal::ViewColors(build_color_picker_modal(active_theme));
                            continue;
                        }
                        KeyCode::F(5) => {
                            let ph_ctx =
                                MacroContext::new(&config).with_allow_command_macros(false);
                            let ph_text = render_placeholder_help_text(&ph_ctx);
                            active_modal = ActiveModal::PlaceholdersHelp(
                                HelpModal::new(t!("bashedit.placeholders_title"), &ph_text)
                                    .with_value_marquee(true),
                            );
                            continue;
                        }
                        KeyCode::F(6)
                            if k.modifiers == KeyModifiers::NONE
                                || k.modifiers == KeyModifiers::SHIFT =>
                        {
                            let allow_cmds = k.modifiers.contains(KeyModifiers::SHIFT);
                            launch_markdown_preview(
                                &mut guard,
                                &tabs[active_tab_idx],
                                &config,
                                Some(active_theme_name),
                                allow_cmds,
                            );
                            continue;
                        }
                        KeyCode::F(16) | KeyCode::F(18) => {
                            // Legacy terminal / TTY fallbacks for Shift+F6 (unsafe preview):
                            // - Linux virtual console default keymap sends F16 (\x1b[29~, 6 + 10)
                            // - xterm / VT220 keymap sends F18 (\x1b[32~, 6 + 12)
                            launch_markdown_preview(
                                &mut guard,
                                &tabs[active_tab_idx],
                                &config,
                                Some(active_theme_name),
                                true,
                            );
                            continue;
                        }
                        KeyCode::F(7) => {
                            show_line_numbers = !show_line_numbers;
                            tabs[active_tab_idx].status_message = t!(
                                "bashedit.line_numbers_display",
                                status => if show_line_numbers {
                                    t!("bashedit.status_enabled")
                                } else {
                                    t!("bashedit.status_disabled")
                                }
                            );
                            continue;
                        }
                        KeyCode::F(8)
                            if k.modifiers == KeyModifiers::NONE
                                || k.modifiers == KeyModifiers::SHIFT =>
                        {
                            if k.modifiers.contains(KeyModifiers::SHIFT) {
                                if !bashmenu_tui::open_tool_doc_in_bmpager(
                                    &mut guard,
                                    "layouts.md",
                                    Some(active_theme_name),
                                ) {
                                    let doc = load_tool_doc_markdown("layouts.md");
                                    active_modal = ActiveModal::HelpManual(HelpModal::new(
                                        t!("bashedit.html_layout_ref_title"),
                                        &doc,
                                    ));
                                }
                            } else {
                                active_modal = ActiveModal::MarkdownReference(
                                    HelpModal::new(
                                        t!("bashedit.markdown_ref_title"),
                                        &markdown_reference_text(),
                                    )
                                    .with_last_col_bbcode(true),
                                );
                            }
                            continue;
                        }
                        KeyCode::F(20) => {
                            // Legacy terminal / VT220 / xterm fallback for Shift+F8 (8 + 12):
                            // On bare Linux virtual consoles, `linux_tty_input` already normalizes
                            // both modern offset-12 (\x1b[34~) and legacy offset-10 (\x1b[32~)
                            // directly to `KeyCode::F(8)` + `KeyModifiers::SHIFT`.
                            if !bashmenu_tui::open_tool_doc_in_bmpager(
                                &mut guard,
                                "layouts.md",
                                Some(active_theme_name),
                            ) {
                                let doc = load_tool_doc_markdown("layouts.md");
                                active_modal = ActiveModal::HelpManual(HelpModal::new(
                                    t!("bashedit.html_layout_ref_title"),
                                    &doc,
                                ));
                            }
                            continue;
                        }
                        KeyCode::F(9) => {
                            soft_wrap = !soft_wrap;
                            tabs[active_tab_idx].status_message = t!(
                                "bashedit.soft_wrap_display",
                                status => if soft_wrap {
                                    t!("bashedit.status_enabled")
                                } else {
                                    t!("bashedit.status_disabled")
                                }
                            );
                            continue;
                        }
                        KeyCode::F(10) => {
                            spell_enabled = !spell_enabled;
                            if spell_enabled && spell_checker.is_none() {
                                spell_checker = Some(SpellChecker::load_default());
                            }
                            tabs[active_tab_idx].status_message = t!(
                                "bashedit.spell_display",
                                status => if spell_enabled {
                                    t!("bashedit.status_enabled")
                                } else {
                                    t!("bashedit.status_disabled")
                                }
                            );
                            continue;
                        }
                        KeyCode::F(12) => {
                            let checker =
                                spell_checker.get_or_insert_with(SpellChecker::load_default);
                            spell_skipped.clear();
                            let tab = &mut tabs[active_tab_idx];
                            if let Some(m) = checker.find_next_misspelling(
                                &tab.lines,
                                tab.cursor_row,
                                tab.cursor_col,
                                &spell_skipped,
                            ) {
                                tab.cursor_row = m.row;
                                tab.cursor_col = m.start_col;
                                let ctx_line = tab.lines.get(m.row).cloned().unwrap_or_default();
                                let sugs = checker.suggest(&m.word, 8);
                                active_modal = ActiveModal::SpellCheck(SpellCheckModal::new(
                                    m, ctx_line, sugs,
                                ));
                            } else {
                                tab.status_message = t!("bashedit.spell_no_issues");
                            }
                            continue;
                        }
                        _ => {}
                    }

                    if is_save_as_shortcut(k.code, k.modifiers) {
                        active_modal =
                            ActiveModal::SaveAs(make_save_as_modal(&tabs[active_tab_idx]));
                        continue;
                    }

                    // Universal sticky mark-mode toggle (Ctrl+Space or Null in legacy TTYs)
                    if k.code == KeyCode::Null
                        || (k.modifiers.contains(KeyModifiers::CONTROL)
                            && k.code == KeyCode::Char(' '))
                    {
                        tabs[active_tab_idx].toggle_mark();
                        continue;
                    }

                    // Ctrl key combinations
                    if k.modifiers.contains(KeyModifiers::CONTROL) {
                        match k.code {
                            KeyCode::Char('s') => {
                                let tab = &mut tabs[active_tab_idx];
                                if tab.file_path.is_none() {
                                    active_modal = ActiveModal::SaveAs(make_save_as_modal(tab));
                                } else {
                                    let res = tab.save_to_disk();
                                    show_save_toast(&mut toast_rack, res, tab);
                                }
                                continue;
                            }
                            KeyCode::Char('a') | KeyCode::Char('A') => {
                                tabs[active_tab_idx].select_all();
                                tabs[active_tab_idx].status_message = t!("bashedit.selected_all");
                                continue;
                            }
                            KeyCode::Char('n') | KeyCode::Char('e') => {
                                tabs.push(EditorBuffer::new_empty());
                                active_tab_idx = tabs.len() - 1;
                                continue;
                            }
                            KeyCode::Char('o') | KeyCode::Char('r') => {
                                let current_dir = tabs[active_tab_idx]
                                    .file_path
                                    .as_ref()
                                    .and_then(|p| p.parent())
                                    .map(|p| p.to_path_buf())
                                    .unwrap_or_else(|| {
                                        std::env::current_dir()
                                            .unwrap_or_else(|_| PathBuf::from("."))
                                    });
                                active_modal = ActiveModal::OpenFile(FilePickerModal::new(
                                    t!("bashedit.open_file_title"),
                                    &current_dir,
                                    false,
                                ));
                                continue;
                            }
                            KeyCode::Char('g') | KeyCode::Char('G') => {
                                show_help_gutter = !show_help_gutter;
                                tabs[active_tab_idx].status_message = t!(
                                    "bashedit.help_gutter_display",
                                    status => if show_help_gutter {
                                        t!("bashedit.status_enabled")
                                    } else {
                                        t!("bashedit.status_disabled")
                                    }
                                );
                                continue;
                            }
                            KeyCode::Char('f') => {
                                active_modal = ActiveModal::Search(InputModal::new(
                                    t!("bashedit.search_title"),
                                    t!("bashedit.search_prompt"),
                                    "",
                                ));
                                continue;
                            }
                            KeyCode::Char('x') => {
                                tabs[active_tab_idx].cut(&mut shared_cutbuffer);
                                continue;
                            }
                            KeyCode::Char('c') => {
                                tabs[active_tab_idx].copy_selection(&mut shared_cutbuffer);
                                tabs[active_tab_idx].status_message =
                                    "Selection Copied".to_string();
                                continue;
                            }
                            KeyCode::Char('v') => {
                                tabs[active_tab_idx].paste(&shared_cutbuffer);
                                continue;
                            }
                            KeyCode::Char('z') => {
                                tabs[active_tab_idx].undo();
                                continue;
                            }
                            KeyCode::Char('y') => {
                                tabs[active_tab_idx].redo();
                                continue;
                            }
                            KeyCode::Char('q') => {
                                let has_modified = tabs.iter().any(|t| t.is_modified);
                                if has_modified {
                                    active_modal = ActiveModal::ConfirmExit(
                                        ConfirmModal::new(
                                            t!("common.dialogs.unsaved_changes_title"),
                                            t!("common.dialogs.unsaved_changes_msg"),
                                        )
                                        .with_default_cancel(),
                                    );
                                } else {
                                    for t in &tabs {
                                        t.cleanup_swap();
                                    }
                                    break;
                                }
                                continue;
                            }
                            KeyCode::Tab => {
                                if tabs.len() > 1 {
                                    active_tab_idx = (active_tab_idx + 1) % tabs.len();
                                }
                                continue;
                            }
                            KeyCode::BackTab => {
                                if tabs.len() > 1 {
                                    active_tab_idx = (active_tab_idx + tabs.len() - 1) % tabs.len();
                                }
                                continue;
                            }
                            KeyCode::Left => {
                                if k.modifiers.contains(KeyModifiers::SHIFT)
                                    || tabs[active_tab_idx].mark_locked
                                {
                                    if !tabs[active_tab_idx].mark_active {
                                        tabs[active_tab_idx].mark_active = true;
                                        tabs[active_tab_idx].mark_row =
                                            tabs[active_tab_idx].cursor_row;
                                        tabs[active_tab_idx].mark_col =
                                            tabs[active_tab_idx].cursor_col;
                                    }
                                } else {
                                    tabs[active_tab_idx].mark_active = false;
                                }
                                tabs[active_tab_idx].move_word_left();
                                continue;
                            }
                            KeyCode::Right => {
                                if k.modifiers.contains(KeyModifiers::SHIFT)
                                    || tabs[active_tab_idx].mark_locked
                                {
                                    if !tabs[active_tab_idx].mark_active {
                                        tabs[active_tab_idx].mark_active = true;
                                        tabs[active_tab_idx].mark_row =
                                            tabs[active_tab_idx].cursor_row;
                                        tabs[active_tab_idx].mark_col =
                                            tabs[active_tab_idx].cursor_col;
                                    }
                                } else {
                                    tabs[active_tab_idx].mark_active = false;
                                }
                                tabs[active_tab_idx].move_word_right();
                                continue;
                            }
                            KeyCode::Home => {
                                if k.modifiers.contains(KeyModifiers::SHIFT)
                                    || tabs[active_tab_idx].mark_locked
                                {
                                    if !tabs[active_tab_idx].mark_active {
                                        tabs[active_tab_idx].mark_active = true;
                                        tabs[active_tab_idx].mark_row =
                                            tabs[active_tab_idx].cursor_row;
                                        tabs[active_tab_idx].mark_col =
                                            tabs[active_tab_idx].cursor_col;
                                    }
                                } else {
                                    tabs[active_tab_idx].mark_active = false;
                                }
                                tabs[active_tab_idx].cursor_row = 0;
                                tabs[active_tab_idx].cursor_col = 0;
                                continue;
                            }
                            KeyCode::End => {
                                if k.modifiers.contains(KeyModifiers::SHIFT)
                                    || tabs[active_tab_idx].mark_locked
                                {
                                    if !tabs[active_tab_idx].mark_active {
                                        tabs[active_tab_idx].mark_active = true;
                                        tabs[active_tab_idx].mark_row =
                                            tabs[active_tab_idx].cursor_row;
                                        tabs[active_tab_idx].mark_col =
                                            tabs[active_tab_idx].cursor_col;
                                    }
                                } else {
                                    tabs[active_tab_idx].mark_active = false;
                                }
                                let last_row = tabs[active_tab_idx].lines.len().saturating_sub(1);
                                tabs[active_tab_idx].cursor_row = last_row;
                                tabs[active_tab_idx].cursor_col =
                                    tabs[active_tab_idx].lines[last_row].chars().count();
                                continue;
                            }
                            KeyCode::Up => {
                                tabs[active_tab_idx].move_paragraph_up();
                                continue;
                            }
                            KeyCode::Down => {
                                tabs[active_tab_idx].move_paragraph_down();
                                continue;
                            }
                            _ => {}
                        }
                    }

                    // Alt key combinations
                    if k.modifiers.contains(KeyModifiers::ALT) {
                        match k.code {
                            KeyCode::Char(']') | KeyCode::Right => {
                                if tabs.len() > 1 {
                                    active_tab_idx = (active_tab_idx + 1) % tabs.len();
                                }
                                continue;
                            }
                            KeyCode::Char('[') | KeyCode::Left => {
                                if tabs.len() > 1 {
                                    active_tab_idx = (active_tab_idx + tabs.len() - 1) % tabs.len();
                                }
                                continue;
                            }
                            KeyCode::Char('n') => {
                                show_line_numbers = !show_line_numbers;
                                tabs[active_tab_idx].status_message = t!(
                                    "bashedit.line_numbers_display",
                                    status => if show_line_numbers {
                                        t!("bashedit.status_enabled")
                                    } else {
                                        t!("bashedit.status_disabled")
                                    }
                                );
                                continue;
                            }
                            KeyCode::Char('g') | KeyCode::Char('G') => {
                                show_help_gutter = !show_help_gutter;
                                tabs[active_tab_idx].status_message = t!(
                                    "bashedit.help_gutter_display",
                                    status => if show_help_gutter {
                                        t!("bashedit.status_enabled")
                                    } else {
                                        t!("bashedit.status_disabled")
                                    }
                                );
                                continue;
                            }
                            KeyCode::Char('|') | KeyCode::Char('\\') => {
                                show_column_ruler = !show_column_ruler;
                                tabs[active_tab_idx].status_message = if show_column_ruler {
                                    "80-column ruler: ON".to_string()
                                } else {
                                    "80-column ruler: OFF".to_string()
                                };
                                continue;
                            }
                            KeyCode::Char('w') => {
                                soft_wrap = !soft_wrap;
                                tabs[active_tab_idx].status_message = t!(
                                    "bashedit.soft_wrap_display",
                                    status => if soft_wrap {
                                        t!("bashedit.status_enabled")
                                    } else {
                                        t!("bashedit.status_disabled")
                                    }
                                );
                                continue;
                            }
                            KeyCode::Char('i') | KeyCode::Char('I') => {
                                auto_indent = !auto_indent;
                                tabs[active_tab_idx].status_message = t!(
                                    "bashedit.auto_indent_display",
                                    status => if auto_indent {
                                        t!("bashedit.status_enabled")
                                    } else {
                                        t!("bashedit.status_disabled")
                                    }
                                );
                                continue;
                            }
                            KeyCode::Char('h') | KeyCode::Char('H') => {
                                syntax_enabled = !syntax_enabled;
                                tabs[active_tab_idx].status_message = t!(
                                    "bashedit.syntax_display",
                                    status => if syntax_enabled {
                                        t!("bashedit.status_enabled")
                                    } else {
                                        t!("bashedit.status_disabled")
                                    }
                                );
                                continue;
                            }
                            _ => {}
                        }
                    }

                    // Standard editing keys
                    let active_tab = &mut tabs[active_tab_idx];
                    let is_shift = k.modifiers.contains(KeyModifiers::SHIFT);

                    match k.code {
                        KeyCode::Left
                        | KeyCode::Right
                        | KeyCode::Up
                        | KeyCode::Down
                        | KeyCode::Home
                        | KeyCode::End
                        | KeyCode::PageUp
                        | KeyCode::PageDown => {
                            if is_shift || active_tab.mark_locked {
                                if !active_tab.mark_active {
                                    active_tab.mark_active = true;
                                    active_tab.mark_row = active_tab.cursor_row;
                                    active_tab.mark_col = active_tab.cursor_col;
                                }
                            } else {
                                active_tab.mark_active = false;
                            }
                        }
                        _ => {}
                    }

                    match k.code {
                        KeyCode::Esc => {
                            if active_tab.mark_locked {
                                active_tab.mark_locked = false;
                                active_tab.mark_active = false;
                                active_tab.status_message = "Mark cleared".to_string();
                                continue;
                            }
                            let has_modified = tabs.iter().any(|t| t.is_modified);
                            if has_modified {
                                active_modal = ActiveModal::ConfirmExit(
                                    ConfirmModal::new(
                                        t!("common.dialogs.unsaved_changes_title"),
                                        t!("common.dialogs.unsaved_changes_msg"),
                                    )
                                    .with_default_cancel(),
                                );
                            } else {
                                for t in &tabs {
                                    t.cleanup_swap();
                                }
                                break;
                            }
                        }
                        KeyCode::Left => active_tab.move_left(),
                        KeyCode::Right => active_tab.move_right(),
                        KeyCode::Up => {
                            if soft_wrap {
                                move_visual_up(
                                    &v_lines,
                                    &mut active_tab.cursor_row,
                                    &mut active_tab.cursor_col,
                                );
                            } else {
                                active_tab.move_up();
                            }
                        }
                        KeyCode::Down => {
                            if soft_wrap {
                                move_visual_down(
                                    &v_lines,
                                    &mut active_tab.cursor_row,
                                    &mut active_tab.cursor_col,
                                );
                            } else {
                                active_tab.move_down();
                            }
                        }
                        KeyCode::Home => {
                            if soft_wrap {
                                move_visual_home(
                                    &v_lines,
                                    active_tab.cursor_row,
                                    &mut active_tab.cursor_col,
                                );
                            } else {
                                active_tab.move_home();
                            }
                        }
                        KeyCode::End => {
                            if soft_wrap {
                                let line_len =
                                    active_tab.lines[active_tab.cursor_row].chars().count();
                                move_visual_end(
                                    &v_lines,
                                    active_tab.cursor_row,
                                    &mut active_tab.cursor_col,
                                    line_len,
                                );
                            } else {
                                active_tab.move_end();
                            }
                        }
                        KeyCode::PageUp => {
                            if soft_wrap {
                                page_visual_up(
                                    &v_lines,
                                    &mut active_tab.cursor_row,
                                    &mut active_tab.cursor_col,
                                    editor_canvas_h,
                                );
                            } else {
                                active_tab.page_up(editor_canvas_h);
                            }
                        }
                        KeyCode::PageDown => {
                            if soft_wrap {
                                page_visual_down(
                                    &v_lines,
                                    &mut active_tab.cursor_row,
                                    &mut active_tab.cursor_col,
                                    editor_canvas_h,
                                );
                            } else {
                                active_tab.page_down(editor_canvas_h);
                            }
                        }
                        KeyCode::Backspace => active_tab.delete_backspace(),
                        KeyCode::Delete => active_tab.delete_char(),
                        KeyCode::Enter => active_tab.insert_newline_with_indent(auto_indent),
                        KeyCode::Tab => {
                            if tab_to_spaces {
                                for _ in 0..cli.tabstop {
                                    active_tab.insert_char(' ');
                                }
                            } else {
                                active_tab.insert_char('\t');
                            }
                        }
                        KeyCode::BackTab => {
                            active_tab.unindent(cli.tabstop);
                        }
                        KeyCode::Char(ch) => {
                            active_tab.insert_char(ch);
                        }
                        _ => {}
                    }
                }
            } else if let Event::Mouse(m) = &ev {
                if let MouseEventKind::Down(MouseButton::Left) = m.kind {
                    // Immediate mouse interaction handling (100% from solved HTML layout rects)
                    if let Some(hdr_rect) = geom
                        .header_rect
                        .filter(|r| m.row == r.y && m.column >= r.x && m.column < r.x + r.width)
                    {
                        let close_btn_label = " [X] ";
                        let close_btn_x = hdr_rect.x
                            + hdr_rect.width.saturating_sub(close_btn_label.len() as u16);
                        if m.column >= close_btn_x {
                            let has_modified = tabs.iter().any(|t| t.is_modified);
                            if has_modified {
                                active_modal = ActiveModal::ConfirmExit(
                                    ConfirmModal::new(
                                        t!("common.dialogs.unsaved_changes_title"),
                                        t!("common.dialogs.unsaved_changes_msg"),
                                    )
                                    .with_default_cancel(),
                                );
                            } else {
                                for t in &tabs {
                                    t.cleanup_swap();
                                }
                                break;
                            }
                        }
                    } else if geom.tabs_rect.is_some_and(|r| {
                        m.row == r.y && m.column >= r.x && m.column < r.x + r.width
                    }) {
                        if let Some((add_s, add_e)) = add_tab_region {
                            if m.column >= add_s && m.column < add_e {
                                tabs.push(EditorBuffer::new_empty());
                                active_tab_idx = tabs.len() - 1;
                                continue;
                            }
                        }
                        let mut tab_closed = false;
                        for (idx, cs, ce) in &tab_close_regions {
                            if m.column >= *cs && m.column < *ce {
                                let target_idx = *idx;
                                if tabs[target_idx].is_modified {
                                    let tab_name = tabs[target_idx]
                                        .file_path
                                        .as_ref()
                                        .and_then(|p| p.file_name())
                                        .map(|n| n.to_string_lossy().to_string())
                                        .unwrap_or_else(|| t!("common.dialogs.untitled"));
                                    active_modal = ActiveModal::ConfirmCloseTab {
                                        tab_idx: target_idx,
                                        modal: ConfirmModal::new(
                                            t!("bashedit.save_modified_tab_title"),
                                            t!("bashedit.save_modified_tab_msg", tab => &tab_name),
                                        ),
                                    };
                                } else {
                                    tabs[target_idx].cleanup_swap();
                                    if tabs.len() == 1 {
                                        tabs[0] = EditorBuffer::new_empty();
                                        active_tab_idx = 0;
                                    } else {
                                        tabs.remove(target_idx);
                                        if active_tab_idx >= tabs.len() {
                                            active_tab_idx = tabs.len() - 1;
                                        }
                                    }
                                }
                                tab_closed = true;
                                break;
                            }
                        }
                        if !tab_closed {
                            for (idx, ts, te) in &tab_click_regions {
                                if m.column >= *ts && m.column < *te {
                                    active_tab_idx = *idx;
                                    break;
                                }
                            }
                        }
                    } else if m.row >= editor_canvas_y
                        && m.row < editor_canvas_y + editor_canvas_h as u16
                        && m.column >= text_start_x
                        && m.column < geom.canvas_rect.x + geom.canvas_rect.width
                    {
                        let click_v_row = (m.row - editor_canvas_y) as usize;
                        let active_tab = &mut tabs[active_tab_idx];
                        let v_col = (m.column - text_start_x) as usize;
                        if soft_wrap {
                            let target_v_idx = active_tab.scroll_row + click_v_row;
                            if target_v_idx < v_lines.len() {
                                let vl = &v_lines[target_v_idx];
                                active_tab.cursor_row = vl.doc_row;
                                let max_col = if vl.is_last_chunk {
                                    vl.end_col
                                } else {
                                    vl.end_col.saturating_sub(1)
                                };
                                active_tab.cursor_col = (vl.start_col + v_col).min(max_col);
                                active_tab.clamp_cursor();
                            }
                        } else {
                            let target_row = active_tab.scroll_row + click_v_row;
                            if target_row < active_tab.lines.len() {
                                active_tab.cursor_row = target_row;
                                active_tab.cursor_col = active_tab.scroll_col + v_col;
                                active_tab.clamp_cursor();
                            }
                        }
                    } else {
                        // Check footer region clicks
                        for r in &footer_hit_regions {
                            if m.row == r.row && m.column >= r.start_x && m.column < r.end_x {
                                match r.action {
                                    FooterAction::HelpManual => {
                                        if !bashmenu_tui::open_tool_doc_in_bmpager(
                                            &mut guard,
                                            "bashedit.md",
                                            Some(active_theme_name),
                                        ) {
                                            let doc = load_tool_doc_markdown("bashedit.md");
                                            active_modal = ActiveModal::HelpManual(HelpModal::new(
                                                t!("bashedit.help_manual_title"),
                                                &doc,
                                            ));
                                        }
                                    }
                                    FooterAction::ToggleWhitespace => {
                                        show_whitespace = !show_whitespace;
                                        tabs[active_tab_idx].status_message = t!(
                                            "bashedit.whitespace_display",
                                            status => if show_whitespace {
                                                t!("bashedit.status_enabled")
                                            } else {
                                                t!("bashedit.status_disabled")
                                            }
                                        );
                                    }
                                    FooterAction::AsciiTable => {
                                        active_modal =
                                            ActiveModal::AsciiTable(AsciiGridModal::new(
                                                t!("common.dialogs.ascii_table_title"),
                                                65,
                                            ));
                                    }
                                    FooterAction::ViewColors => {
                                        active_modal = ActiveModal::ViewColors(
                                            build_color_picker_modal(active_theme),
                                        );
                                    }
                                    FooterAction::PlaceholdersHelp => {
                                        let ph_ctx = MacroContext::new(&config)
                                            .with_allow_command_macros(false);
                                        let ph_text = render_placeholder_help_text(&ph_ctx);
                                        active_modal = ActiveModal::PlaceholdersHelp(
                                            HelpModal::new(
                                                t!("bashedit.placeholders_title"),
                                                &ph_text,
                                            )
                                            .with_value_marquee(true),
                                        );
                                    }
                                    FooterAction::MarkdownPreview => {
                                        launch_markdown_preview(
                                            &mut guard,
                                            &tabs[active_tab_idx],
                                            &config,
                                            Some(active_theme_name),
                                            false,
                                        );
                                    }
                                    FooterAction::MarkdownPreviewUnsafe => {
                                        launch_markdown_preview(
                                            &mut guard,
                                            &tabs[active_tab_idx],
                                            &config,
                                            Some(active_theme_name),
                                            true,
                                        );
                                    }
                                    FooterAction::ToggleLineno => {
                                        show_line_numbers = !show_line_numbers;
                                        tabs[active_tab_idx].status_message = t!(
                                            "bashedit.line_numbers_display",
                                            status => if show_line_numbers {
                                                t!("bashedit.status_enabled")
                                            } else {
                                                t!("bashedit.status_disabled")
                                            }
                                        );
                                    }
                                    FooterAction::ToggleWrap => {
                                        soft_wrap = !soft_wrap;
                                        tabs[active_tab_idx].status_message = t!(
                                            "bashedit.soft_wrap_display",
                                            status => if soft_wrap {
                                                t!("bashedit.status_enabled")
                                            } else {
                                                t!("bashedit.status_disabled")
                                            }
                                        );
                                    }
                                    FooterAction::ToggleSpell => {
                                        spell_enabled = !spell_enabled;
                                        if spell_enabled && spell_checker.is_none() {
                                            spell_checker = Some(SpellChecker::load_default());
                                        }
                                        tabs[active_tab_idx].status_message = t!(
                                            "bashedit.spell_display",
                                            status => if spell_enabled {
                                                t!("bashedit.status_enabled")
                                            } else {
                                                t!("bashedit.status_disabled")
                                            }
                                        );
                                    }
                                    FooterAction::SpellFix => {
                                        let checker = spell_checker
                                            .get_or_insert_with(SpellChecker::load_default);
                                        spell_skipped.clear();
                                        let tab = &mut tabs[active_tab_idx];
                                        if let Some(m) = checker.find_next_misspelling(
                                            &tab.lines,
                                            tab.cursor_row,
                                            tab.cursor_col,
                                            &spell_skipped,
                                        ) {
                                            tab.cursor_row = m.row;
                                            tab.cursor_col = m.start_col;
                                            let ctx_line =
                                                tab.lines.get(m.row).cloned().unwrap_or_default();
                                            let sugs = checker.suggest(&m.word, 8);
                                            active_modal = ActiveModal::SpellCheck(
                                                SpellCheckModal::new(m, ctx_line, sugs),
                                            );
                                        } else {
                                            tab.status_message = t!("bashedit.spell_no_issues");
                                        }
                                    }
                                    FooterAction::MarkdownReference => {
                                        active_modal = ActiveModal::MarkdownReference(
                                            HelpModal::new(
                                                t!("bashedit.markdown_ref_title"),
                                                &markdown_reference_text(),
                                            )
                                            .with_last_col_bbcode(true),
                                        );
                                    }
                                    FooterAction::HtmlLayoutReference => {
                                        if !bashmenu_tui::open_tool_doc_in_bmpager(
                                            &mut guard,
                                            "layouts.md",
                                            Some(active_theme_name),
                                        ) {
                                            let doc = load_tool_doc_markdown("layouts.md");
                                            active_modal = ActiveModal::HelpManual(HelpModal::new(
                                                t!("bashedit.html_layout_ref_title"),
                                                &doc,
                                            ));
                                        }
                                    }
                                    FooterAction::NewTab => {
                                        tabs.push(EditorBuffer::new_empty());
                                        active_tab_idx = tabs.len() - 1;
                                    }
                                    FooterAction::OpenFile => {
                                        let current_dir = tabs[active_tab_idx]
                                            .file_path
                                            .as_ref()
                                            .and_then(|p| p.parent())
                                            .map(|p| p.to_path_buf())
                                            .unwrap_or_else(|| {
                                                std::env::current_dir()
                                                    .unwrap_or_else(|_| PathBuf::from("."))
                                            });
                                        active_modal = ActiveModal::OpenFile(FilePickerModal::new(
                                            "Open File",
                                            &current_dir,
                                            false,
                                        ));
                                    }
                                    FooterAction::SaveFile => {
                                        let tab = &mut tabs[active_tab_idx];
                                        if tab.file_path.is_none() {
                                            active_modal =
                                                ActiveModal::SaveAs(make_save_as_modal(tab));
                                        } else {
                                            let res = tab.save_to_disk();
                                            show_save_toast(&mut toast_rack, res, tab);
                                        }
                                    }
                                    FooterAction::SaveFileAs => {
                                        active_modal = ActiveModal::SaveAs(make_save_as_modal(
                                            &tabs[active_tab_idx],
                                        ));
                                    }
                                    FooterAction::Search => {
                                        active_modal = ActiveModal::Search(InputModal::new(
                                            t!("bashedit.search_title"),
                                            t!("bashedit.search_prompt"),
                                            "",
                                        ));
                                    }
                                    FooterAction::ToggleColumnRuler => {
                                        show_column_ruler = !show_column_ruler;
                                        tabs[active_tab_idx].status_message = if show_column_ruler {
                                            "80-column ruler: ON".to_string()
                                        } else {
                                            "80-column ruler: OFF".to_string()
                                        };
                                    }
                                    FooterAction::Undo => {
                                        tabs[active_tab_idx].undo();
                                    }
                                    FooterAction::NextTab => {
                                        if tabs.len() > 1 {
                                            active_tab_idx = (active_tab_idx + 1) % tabs.len();
                                        }
                                    }
                                    FooterAction::Exit => {
                                        let has_modified = tabs.iter().any(|t| t.is_modified);
                                        if has_modified {
                                            active_modal = ActiveModal::ConfirmExit(
                                                ConfirmModal::new(
                                                    t!("common.dialogs.unsaved_changes_title"),
                                                    t!("common.dialogs.unsaved_changes_msg"),
                                                )
                                                .with_default_cancel(),
                                            );
                                        } else {
                                            for t in &tabs {
                                                t.cleanup_swap();
                                            }
                                            return Ok(());
                                        }
                                    }
                                }
                                break;
                            }
                        }
                    }
                } else if let MouseEventKind::ScrollDown = m.kind {
                    let active_tab = &mut tabs[active_tab_idx];
                    if soft_wrap {
                        for _ in 0..3 {
                            move_visual_down(
                                &v_lines,
                                &mut active_tab.cursor_row,
                                &mut active_tab.cursor_col,
                            );
                        }
                    } else {
                        active_tab.cursor_row = (active_tab.cursor_row + 3)
                            .min(active_tab.lines.len().saturating_sub(1));
                        active_tab.clamp_cursor();
                    }
                } else if let MouseEventKind::ScrollUp = m.kind {
                    let active_tab = &mut tabs[active_tab_idx];
                    if soft_wrap {
                        for _ in 0..3 {
                            move_visual_up(
                                &v_lines,
                                &mut active_tab.cursor_row,
                                &mut active_tab.cursor_col,
                            );
                        }
                    } else {
                        active_tab.cursor_row = active_tab.cursor_row.saturating_sub(3);
                        active_tab.clamp_cursor();
                    }
                }
            }
        }
    }

    Ok(())
}

/// Returns `true` if `(doc_row, doc_col)` lies within `selection_range`.
fn is_cell_selected(
    selection_range: Option<((usize, usize), (usize, usize))>,
    doc_row: usize,
    doc_col: usize,
) -> bool {
    let Some(((sy, sx), (ey, ex))) = selection_range else {
        return false;
    };
    if sy == ey {
        doc_row == sy && doc_col >= sx && doc_col < ex
    } else if doc_row == sy {
        doc_col >= sx
    } else if doc_row == ey {
        doc_col < ex
    } else {
        doc_row > sy && doc_row < ey
    }
}

/// Maps byte-indexed `SyntaxSpan` slices for a line onto a per-char `Option<Style>` vector.
fn build_line_char_styles(
    line: &str,
    spans: &[bashmenu_core::SyntaxSpan],
    palette: &bashmenu_tui::ResolvedSyntaxPalette,
    base_bg: Color,
) -> Vec<Option<Style>> {
    if spans.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(line.chars().count());
    let mut span_idx = 0usize;
    for (byte_idx, _) in line.char_indices() {
        while span_idx < spans.len() && spans[span_idx].end <= byte_idx {
            span_idx += 1;
        }
        let st = spans.get(span_idx).and_then(|sp| {
            if byte_idx >= sp.start
                && byte_idx < sp.end
                && (sp.token != bashmenu_core::SyntaxToken::Plain
                    || sp.bold
                    || sp.italic
                    || sp.underline
                    || sp.dim)
            {
                Some(palette.style_for_span(sp, Some(base_bg)))
            } else {
                None
            }
        });
        out.push(st);
    }
    out
}

/// Resolves display character and style for one canvas cell in `bashedit`.
#[allow(clippy::too_many_arguments)]
fn editor_cell_appearance(
    raw_ch: char,
    doc_col: usize,
    line_len: usize,
    is_cursor: bool,
    is_selected: bool,
    show_whitespace: bool,
    syntax_style: Option<Style>,
    styles: &ResolvedThemeStyles,
) -> (char, Style) {
    let is_ws = show_whitespace && doc_col < line_len && (raw_ch == ' ' || raw_ch == '\t');
    let display_ch = if is_ws {
        if raw_ch == ' ' {
            '·'
        } else {
            '→'
        }
    } else {
        raw_ch
    };
    let style = if is_cursor {
        ResolvedThemeStyles::cursor_style_for(styles.text).add_modifier(Modifier::BOLD)
    } else if is_selected {
        styles.selection
    } else if is_ws {
        styles.whitespace
    } else if let Some(syn_st) = syntax_style {
        syn_st
    } else {
        styles.text
    };
    (display_ch, style)
}

/// Left-truncates `text` with `"..."` when its character count exceeds `max_w`.
fn truncate_left_ellipsis(text: &str, max_w: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_w {
        return text.to_string();
    }
    if max_w <= 3 {
        return ".".repeat(max_w);
    }
    let keep = max_w - 3;
    let tail: String = chars[chars.len() - keep..].iter().collect();
    format!("...{}", tail)
}

/// Computes the dynamic `(dialog_w, dialog_h, info_line1, info_lines2, opt_lines)` layout
/// for the `SwapRecovery` modal so nothing ever clips and long filenames left-truncate with `...`.
fn compute_swap_recovery_layout(
    area: Rect,
    file_display: &str,
    pid: u32,
    is_running: bool,
) -> (u16, u16, String, Vec<String>, Vec<String>) {
    let pid_str = pid.to_string();
    let status_str = if is_running { "RUNNING" } else { "TERMINATED" };
    let info_line2 = t!("bashedit.swap_pid_info", pid => &pid_str, status => status_str);
    let options_line = t!("bashedit.swap_options_prompt");
    let raw_line1 = t!("bashedit.swap_exists_info", file => file_display);

    let hard_max_w = area.width.saturating_sub(4).max(20);
    let max_w = 76_u16.min(hard_max_w);
    let natural_w = [
        raw_line1.chars().count(),
        info_line2.chars().count(),
        options_line.chars().count(),
    ]
    .into_iter()
    .max()
    .unwrap_or(40) as u16
        + 6; // 2 border cols + 2 left/right padding cols + breathing room
    let dialog_w = natural_w.clamp(44_u16.min(max_w), max_w);
    let avail_w = dialog_w.saturating_sub(4) as usize;

    // Left-truncate the filename inside info_line1 with "..." if it exceeds avail_w
    let info_line1 = if raw_line1.chars().count() > avail_w {
        let empty_template = t!("bashedit.swap_exists_info", file => "");
        let overhead = empty_template.chars().count();
        let max_file_w = avail_w.saturating_sub(overhead);
        let trunc_file = truncate_left_ellipsis(file_display, max_file_w);
        let fitted = t!("bashedit.swap_exists_info", file => &trunc_file);
        if fitted.chars().count() > avail_w {
            truncate_left_ellipsis(&fitted, avail_w)
        } else {
            fitted
        }
    } else {
        raw_line1
    };

    let info_lines2 = bashmenu_tui::wrap_prompt_text(&info_line2, avail_w.max(1));
    let opt_lines = bashmenu_tui::wrap_prompt_text(&options_line, avail_w.max(1));

    // Top border(1) + top pad(1) + line1(1) + lines2 + blank(1) + opt_lines + bottom pad(1) + bottom border(1)
    let needed_h = (5 + 1 + info_lines2.len() + opt_lines.len()) as u16;
    let max_h = area.height.saturating_sub(2).max(8);
    let dialog_h = needed_h.clamp(9_u16.min(max_h), max_h);

    (dialog_w, dialog_h, info_line1, info_lines2, opt_lines)
}

/// Renders the currently active modal overlay dialog.
fn render_modal(
    active_modal: &mut ActiveModal,
    area: Rect,
    styles: &ResolvedThemeStyles,
    tabs: &[EditorBuffer],
    buf: &mut Buffer,
) -> Option<(u16, u16)> {
    match active_modal {
        ActiveModal::SwapRecovery {
            header, tab_idx, ..
        } => {
            let is_running = is_pid_running(header.pid);
            let raw_title = if is_running {
                t!("bashedit.swap_collision_title")
            } else {
                t!("bashedit.swap_recovery_title")
            };
            let prompt_title = format!(" {} ", raw_title);

            let file_display = tabs[*tab_idx]
                .file_path
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "buffer".to_string());
            let (dialog_w, dialog_h, info_line1, info_lines2, opt_lines) =
                compute_swap_recovery_layout(area, &file_display, header.pid, is_running);

            let modal_layout =
                bashmenu_tui::active_modal_layout(bashmenu_tui::ModalLayoutKind::Universal);
            let modal_flags = bashmenu_tui::ModalEvalFlags::default();
            let geom = bashmenu_tui::render_modal_with_layout(
                area,
                dialog_w,
                dialog_h,
                &prompt_title,
                styles,
                buf,
                &modal_layout,
                &modal_flags,
            );
            let inner = geom.slot("modal-body").unwrap_or(geom.inner_rect);

            let avail_w = inner.width.saturating_sub(2) as usize;
            let max_y = inner.y + inner.height.saturating_sub(1);
            let mut cur_y = inner.y + 1;

            if cur_y < max_y {
                let clipped1: String = info_line1.chars().take(avail_w).collect();
                buf.set_string(inner.x + 1, cur_y, &clipped1, styles.text);
                cur_y += 1;
            }
            let pid_style = Style::default().fg(if is_running {
                styles.toast_error
            } else {
                styles.toast_warning
            });
            for line in &info_lines2 {
                if cur_y >= max_y {
                    break;
                }
                let clipped: String = line.chars().take(avail_w).collect();
                buf.set_string(inner.x + 1, cur_y, &clipped, pid_style);
                cur_y += 1;
            }
            cur_y += 1; // blank separator row
            for line in &opt_lines {
                if cur_y >= max_y {
                    break;
                }
                let clipped: String = line.chars().take(avail_w).collect();
                buf.set_string(
                    inner.x + 1,
                    cur_y,
                    &clipped,
                    styles.highlight.add_modifier(Modifier::BOLD),
                );
                cur_y += 1;
            }
            None
        }
        ActiveModal::ConfirmCloseTab { modal, .. } => {
            modal.render(area, styles, buf);
            None
        }
        ActiveModal::ConfirmExit(modal) => {
            modal.render(area, styles, buf);
            None
        }
        ActiveModal::SaveAs(modal) => {
            modal.render(area, styles, buf);
            None
        }
        ActiveModal::Search(modal) => {
            modal.render(area, styles, buf);
            None
        }
        ActiveModal::OpenFile(modal) => {
            modal.render(area, styles, buf);
            None
        }
        ActiveModal::HelpManual(modal) => {
            modal.render(area, styles, buf);
            None
        }
        ActiveModal::PlaceholdersHelp(modal) => {
            modal.render(area, styles, buf);
            None
        }
        ActiveModal::MarkdownReference(modal) => {
            modal.render(area, styles, buf);
            None
        }
        ActiveModal::AsciiTable(modal) => {
            let (_, origin) = modal.render(area, styles, buf);
            Some(origin)
        }
        ActiveModal::ViewColors(modal) => {
            let (_, origin) = modal.render(area, styles, buf);
            Some(origin)
        }
        ActiveModal::SpellCheck(modal) => {
            modal.render(area, styles, buf);
            None
        }
        ActiveModal::None => None,
    }
}

/// Dispatches a single transient toast notification reflecting save file
/// success or failure, consuming `tab.status_message` so the main loop does
/// not emit a duplicate toast on the next frame.
fn show_save_toast(toast_rack: &mut ToastRack, res: Result<()>, tab: &mut EditorBuffer) {
    let status_msg = std::mem::take(&mut tab.status_message);
    let name = tab
        .file_path
        .as_ref()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".to_string());
    match res {
        Ok(_) => {
            let message = if !status_msg.is_empty() {
                status_msg
            } else {
                t!("bashedit.saved_file", file => &name)
            };
            toast_rack.add(ToastNotification {
                title: Some(t!("common.dialogs.info_title")),
                message,
                severity: ToastSeverity::Information,
                timeout_secs: 2.0,
            });
        }
        Err(e) => {
            let err_str = e.to_string();
            toast_rack.add(ToastNotification {
                title: Some(t!("common.dialogs.error_title")),
                message: t!("bashedit.save_failed", err => &err_str),
                severity: ToastSeverity::Error,
                timeout_secs: 3.0,
            });
        }
    }
}

/// Processes keyboard and mouse events targeted at the active modal dialog.
#[allow(clippy::too_many_arguments)]
fn handle_active_modal(
    active_modal: &mut ActiveModal,
    tabs: &mut Vec<EditorBuffer>,
    active_tab_idx: &mut usize,
    ev: &Event,
    area: Rect,
    is_cli_read_only: bool,
    last_grid_origin: (u16, u16),
    toast_rack: &mut ToastRack,
    spell_checker: &mut Option<SpellChecker>,
    spell_skipped: &mut std::collections::HashSet<(usize, usize)>,
) -> bool {
    match active_modal {
        ActiveModal::SwapRecovery {
            header,
            recovered_lines,
            tab_idx,
            ..
        } => {
            match ev {
                Event::Key(k) => match k.code {
                    KeyCode::Char('r') | KeyCode::Char('R') => {
                        let tab = &mut tabs[*tab_idx];
                        tab.lines = recovered_lines.clone();
                        tab.is_modified = true;
                        let count_str = tab.lines.len().to_string();
                        tab.status_message =
                            t!("bashedit.swap_status_recovered", count => &count_str);
                        *active_modal = ActiveModal::None;
                        return true;
                    }
                    KeyCode::Char('d') | KeyCode::Char('D') => {
                        let tab = &mut tabs[*tab_idx];
                        remove_swap_file(&tab.swap_path);
                        tab.status_message = t!("bashedit.swap_status_deleted");
                        *active_modal = ActiveModal::None;
                        return true;
                    }
                    KeyCode::Char('o') | KeyCode::Char('O') => {
                        let tab = &mut tabs[*tab_idx];
                        tab.is_read_only = true;
                        tab.status_message = t!("bashedit.swap_status_readonly");
                        *active_modal = ActiveModal::None;
                        return true;
                    }
                    KeyCode::Char('q') | KeyCode::Char('Q') | KeyCode::Esc => {
                        tabs[*tab_idx].cleanup_swap();
                        if tabs.len() == 1 {
                            tabs.clear();
                            *active_modal = ActiveModal::None;
                            return true;
                        } else {
                            tabs.remove(*tab_idx);
                            if *active_tab_idx >= tabs.len() {
                                *active_tab_idx = tabs.len() - 1;
                            }
                            *active_modal = ActiveModal::None;
                            return true;
                        }
                    }
                    _ => return true,
                },
                Event::Mouse(m)
                    if m.kind
                        == crossterm::event::MouseEventKind::Down(
                            crossterm::event::MouseButton::Left,
                        ) =>
                {
                    let file_display = tabs[*tab_idx]
                        .file_path
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "buffer".to_string());
                    let is_running = is_pid_running(header.pid);
                    let (dialog_w, dialog_h, _, info_lines2, opt_lines) =
                        compute_swap_recovery_layout(area, &file_display, header.pid, is_running);
                    let modal_layout =
                        bashmenu_tui::active_modal_layout(bashmenu_tui::ModalLayoutKind::Universal);
                    let modal_flags = bashmenu_tui::ModalEvalFlags::default();
                    let geom = bashmenu_tui::solve_modal_in_area(
                        area,
                        dialog_w,
                        dialog_h,
                        &modal_layout,
                        &modal_flags,
                    );
                    if bashmenu_tui::is_window_close_button_clicked(
                        geom.window_rect,
                        m.row,
                        m.column,
                    ) {
                        tabs[*tab_idx].cleanup_swap();
                        if tabs.len() == 1 {
                            tabs.clear();
                            *active_modal = ActiveModal::None;
                            return true;
                        } else {
                            tabs.remove(*tab_idx);
                            if *active_tab_idx >= tabs.len() {
                                *active_tab_idx = tabs.len() - 1;
                            }
                            *active_modal = ActiveModal::None;
                            return true;
                        }
                    }
                    let inner = geom.slot("modal-body").unwrap_or(geom.inner_rect);
                    let opt_start_y = inner.y + 3 + info_lines2.len() as u16;
                    let opt_end_y = opt_start_y + opt_lines.len() as u16;
                    if m.row >= opt_start_y
                        && m.row < opt_end_y
                        && m.column > inner.x
                        && m.column < inner.x + inner.width.saturating_sub(1)
                    {
                        let opt_row = (m.row - opt_start_y) as usize;
                        let rel_x = (m.column - (inner.x + 1)) as usize;
                        let opts = opt_lines.get(opt_row).map(|s| s.as_str()).unwrap_or("");
                        if let Some(pos) = opts.find("[R]") {
                            if rel_x >= pos && rel_x < pos + 16 {
                                let tab = &mut tabs[*tab_idx];
                                tab.lines = recovered_lines.clone();
                                tab.is_modified = true;
                                let count_str = tab.lines.len().to_string();
                                tab.status_message =
                                    t!("bashedit.swap_status_recovered", count => &count_str);
                                *active_modal = ActiveModal::None;
                                return true;
                            }
                        }
                        if let Some(pos) = opts.find("[D]") {
                            if rel_x >= pos && rel_x < pos + 13 {
                                let tab = &mut tabs[*tab_idx];
                                remove_swap_file(&tab.swap_path);
                                tab.status_message = t!("bashedit.swap_status_deleted");
                                *active_modal = ActiveModal::None;
                                return true;
                            }
                        }
                        if let Some(pos) = opts.find("[O]") {
                            if rel_x >= pos && rel_x < pos + 17 {
                                let tab = &mut tabs[*tab_idx];
                                tab.is_read_only = true;
                                tab.status_message = t!("bashedit.swap_status_readonly");
                                *active_modal = ActiveModal::None;
                                return true;
                            }
                        }
                        if let Some(pos) = opts.find("[Q]") {
                            if rel_x >= pos && rel_x < pos + 6 {
                                tabs[*tab_idx].cleanup_swap();
                                if tabs.len() == 1 {
                                    tabs.clear();
                                    *active_modal = ActiveModal::None;
                                    return true;
                                } else {
                                    tabs.remove(*tab_idx);
                                    if *active_tab_idx >= tabs.len() {
                                        *active_tab_idx = tabs.len() - 1;
                                    }
                                    *active_modal = ActiveModal::None;
                                    return true;
                                }
                            }
                        }
                    }
                }
                _ => return true,
            }
            true
        }
        ActiveModal::ConfirmCloseTab { tab_idx, modal } => {
            let choice = match ev {
                Event::Key(k) => modal.handle_key(k.code),
                Event::Mouse(m) => modal.handle_mouse(*m, area),
                _ => None,
            };
            if let Some(c) = choice {
                let target_idx = *tab_idx;
                match c {
                    bashmenu_tui::ConfirmChoice::Yes => {
                        let tab = &mut tabs[target_idx];
                        if tab.file_path.is_none() {
                            *active_modal = ActiveModal::SaveAs(make_save_as_modal(tab));
                            return true;
                        }
                        let res = tab.save_to_disk();
                        show_save_toast(toast_rack, res, tab);
                        tabs[target_idx].cleanup_swap();
                        if tabs.len() == 1 {
                            tabs[0] = EditorBuffer::new_empty();
                            *active_tab_idx = 0;
                        } else {
                            tabs.remove(target_idx);
                            if *active_tab_idx >= tabs.len() {
                                *active_tab_idx = tabs.len() - 1;
                            }
                        }
                        *active_modal = ActiveModal::None;
                    }
                    bashmenu_tui::ConfirmChoice::No => {
                        tabs[target_idx].cleanup_swap();
                        if tabs.len() == 1 {
                            tabs[0] = EditorBuffer::new_empty();
                            *active_tab_idx = 0;
                        } else {
                            tabs.remove(target_idx);
                            if *active_tab_idx >= tabs.len() {
                                *active_tab_idx = tabs.len() - 1;
                            }
                        }
                        *active_modal = ActiveModal::None;
                    }
                    bashmenu_tui::ConfirmChoice::Cancel => {
                        *active_modal = ActiveModal::None;
                    }
                }
            }
            true
        }
        ActiveModal::ConfirmExit(modal) => {
            let choice = match ev {
                Event::Key(k) => modal.handle_key(k.code),
                Event::Mouse(m) => modal.handle_mouse(*m, area),
                _ => None,
            };
            if let Some(c) = choice {
                match c {
                    bashmenu_tui::ConfirmChoice::Yes => {
                        let mut untitled_idx: Option<usize> = None;
                        let mut save_failed = false;
                        for (i, tab) in tabs.iter_mut().enumerate() {
                            if !tab.is_modified {
                                continue;
                            }
                            if tab.file_path.is_none() {
                                untitled_idx = Some(i);
                                break;
                            }
                            if let Err(e) = tab.save_to_disk() {
                                toast_rack.add(ToastNotification {
                                    title: Some("Save Failed".to_string()),
                                    message: format!("Error saving file: {}", e),
                                    severity: ToastSeverity::Error,
                                    timeout_secs: 4.0,
                                });
                                save_failed = true;
                                break;
                            }
                        }
                        if let Some(idx) = untitled_idx {
                            *active_tab_idx = idx;
                            let cwd =
                                std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
                            *active_modal = ActiveModal::SaveAs(
                                FilePickerModal::new("Save File As", &cwd, false)
                                    .with_save_as(true),
                            );
                        } else if save_failed {
                            *active_modal = ActiveModal::None;
                        } else {
                            for t in tabs.iter() {
                                t.cleanup_swap();
                            }
                            tabs.clear();
                            *active_modal = ActiveModal::None;
                        }
                    }
                    bashmenu_tui::ConfirmChoice::No => {
                        for t in tabs.iter() {
                            t.cleanup_swap();
                        }
                        tabs.clear();
                        *active_modal = ActiveModal::None;
                    }
                    bashmenu_tui::ConfirmChoice::Cancel => {
                        *active_modal = ActiveModal::None;
                    }
                }
            }
            true
        }
        ActiveModal::SaveAs(modal) => {
            let submitted = match ev {
                Event::Key(k) => modal.handle_key_with_modifiers(k.code, k.modifiers),
                Event::Mouse(m) => modal.handle_mouse(*m, area),
                Event::Paste(text) => {
                    modal.handle_paste(text);
                    None
                }
                _ => None,
            };
            if let Some(opt_path) = submitted {
                if let Some(path) = opt_path {
                    let tab = &mut tabs[*active_tab_idx];
                    tab.set_file_path(path);
                    let res = tab.save_to_disk();
                    show_save_toast(toast_rack, res, tab);
                }
                *active_modal = ActiveModal::None;
            }
            true
        }
        ActiveModal::Search(modal) => {
            let submitted = match ev {
                Event::Key(k) => modal.handle_key_with_modifiers(k.code, k.modifiers),
                Event::Mouse(m) => modal.handle_mouse(*m, area),
                Event::Paste(text) => {
                    modal.paste(text);
                    None
                }
                _ => None,
            };
            if let Some(opt_query) = submitted {
                if let Some(query) = opt_query {
                    let trimmed = query.trim();
                    if !trimmed.is_empty() {
                        tabs[*active_tab_idx].search(trimmed);
                    }
                }
                *active_modal = ActiveModal::None;
            }
            true
        }
        ActiveModal::OpenFile(modal) => {
            let chosen = match ev {
                Event::Key(k) => modal.handle_key_with_modifiers(k.code, k.modifiers),
                Event::Mouse(m) => modal.handle_mouse(*m, area),
                Event::Paste(text) => {
                    modal.handle_paste(text);
                    None
                }
                _ => None,
            };
            if let Some(opt_path) = chosen {
                if let Some(path) = opt_path {
                    let swp_path = get_swap_path(&path);
                    let recovery = if swp_path.exists() {
                        read_swap_file(&swp_path)
                    } else {
                        None
                    };
                    if let Ok(mut new_buf) = EditorBuffer::open(&path) {
                        if is_cli_read_only {
                            new_buf.is_read_only = true;
                        }
                        if tabs.len() == 1
                            && tabs[0].file_path.is_none()
                            && !tabs[0].is_modified
                            && tabs[0].lines == vec![""]
                        {
                            tabs[0] = new_buf;
                            *active_tab_idx = 0;
                        } else {
                            tabs.push(new_buf);
                            *active_tab_idx = tabs.len() - 1;
                        }
                        if let Some((header, lines)) = recovery {
                            *active_modal = ActiveModal::SwapRecovery {
                                header,
                                recovered_lines: lines,
                                tab_idx: *active_tab_idx,
                            };
                            return true;
                        }
                    }
                }
                *active_modal = ActiveModal::None;
            }
            true
        }
        ActiveModal::HelpManual(modal) => {
            let dismiss = match ev {
                Event::Key(k) => modal.handle_key(k.code),
                Event::Mouse(m) => modal.handle_mouse(*m, area),
                _ => false,
            };
            if dismiss {
                *active_modal = ActiveModal::None;
            }
            true
        }
        ActiveModal::PlaceholdersHelp(modal) => {
            let dismiss = match ev {
                Event::Key(k) => modal.handle_key(k.code),
                Event::Mouse(m) => modal.handle_mouse(*m, area),
                _ => false,
            };
            if dismiss {
                *active_modal = ActiveModal::None;
            }
            true
        }
        ActiveModal::MarkdownReference(modal) => {
            let dismiss = match ev {
                Event::Key(k) => modal.handle_key(k.code),
                Event::Mouse(m) => modal.handle_mouse(*m, area),
                _ => false,
            };
            if dismiss {
                *active_modal = ActiveModal::None;
            }
            true
        }
        ActiveModal::AsciiTable(modal) => {
            let selected = match ev {
                Event::Key(k) => modal.handle_key(k.code),
                Event::Mouse(m) => modal.handle_mouse(*m, last_grid_origin),
                _ => None,
            };
            if let Some(opt_ch) = selected {
                if let Some(ch) = opt_ch {
                    tabs[*active_tab_idx].insert_char(ch);
                }
                *active_modal = ActiveModal::None;
            }
            true
        }
        ActiveModal::ViewColors(modal) => {
            let selected = match ev {
                Event::Key(k) => modal.handle_key(k.code),
                Event::Mouse(m) => modal.handle_mouse(*m, area),
                Event::Paste(text) => {
                    modal.paste_hex(text);
                    None
                }
                _ => None,
            };
            if let Some(opt_color) = selected {
                if let Some(color) = opt_color {
                    let code = format_picker_color_code(color);
                    tabs[*active_tab_idx].paste_text(&code);
                }
                *active_modal = ActiveModal::None;
            }
            true
        }
        ActiveModal::SpellCheck(modal) => {
            let action = match ev {
                Event::Key(k) => modal.handle_key_with_modifiers(k.code, k.modifiers),
                Event::Mouse(m) => modal.handle_mouse(*m, area),
                _ => None,
            };
            if let Some(act) = action {
                let m = modal.misspelling.clone();
                let tab = &mut tabs[*active_tab_idx];
                let checker = spell_checker.get_or_insert_with(SpellChecker::load_default);
                let mut advance_from = (m.row, m.end_col);
                match act {
                    SpellModalAction::Replace(replacement) => {
                        if tab.is_read_only || is_cli_read_only {
                            tab.status_message = t!("bashedit.read_only_warning");
                            *active_modal = ActiveModal::None;
                            return true;
                        }
                        if m.row < tab.lines.len() {
                            tab.push_undo();
                            tab.lines[m.row] = replace_span_in_line(
                                &tab.lines[m.row],
                                m.start_col,
                                m.end_col,
                                &replacement,
                            );
                            tab.is_modified = true;
                            tab.invalidate_syntax_from(m.row);
                            advance_from = (m.row, m.start_col + replacement.chars().count());
                        }
                    }
                    SpellModalAction::ReplaceAll(replacement) => {
                        if tab.is_read_only || is_cli_read_only {
                            tab.status_message = t!("bashedit.read_only_warning");
                            *active_modal = ActiveModal::None;
                            return true;
                        }
                        tab.push_undo();
                        let count =
                            replace_all_prose_occurrences(&mut tab.lines, &m.word, &replacement);
                        if count > 0 {
                            tab.is_modified = true;
                            tab.invalidate_syntax_from(0);
                        }
                        advance_from = (m.row, m.start_col + replacement.chars().count());
                    }
                    SpellModalAction::IgnoreOnce => {
                        spell_skipped.insert((m.row, m.start_col));
                    }
                    SpellModalAction::IgnoreAll => {
                        checker.ignore_all(&m.word);
                    }
                    SpellModalAction::AddToDict => {
                        let _ = checker.add_to_user_dict(&m.word);
                        toast_rack.add(ToastNotification {
                            title: Some(t!("bashedit.spell_modal_title")),
                            message: t!("bashedit.spell_added_dict", word => &m.word),
                            severity: ToastSeverity::Information,
                            timeout_secs: 2.5,
                        });
                    }
                    SpellModalAction::Close => {
                        *active_modal = ActiveModal::None;
                        return true;
                    }
                }

                if let Some(next) = checker.find_next_misspelling(
                    &tab.lines,
                    advance_from.0,
                    advance_from.1,
                    spell_skipped,
                ) {
                    tab.cursor_row = next.row;
                    tab.cursor_col = next.start_col;
                    let ctx_line = tab.lines.get(next.row).cloned().unwrap_or_default();
                    let sugs = checker.suggest(&next.word, 8);
                    *active_modal =
                        ActiveModal::SpellCheck(SpellCheckModal::new(next, ctx_line, sugs));
                } else {
                    tab.status_message = t!("bashedit.spell_complete");
                    *active_modal = ActiveModal::None;
                }
            }
            true
        }
        ActiveModal::None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_secure_preview_file_random_exclusive_0600_issue_93() {
        let p1 = create_secure_preview_file("# Secret Draft 1").expect("create preview 1");
        let p2 = create_secure_preview_file("# Secret Draft 2").expect("create preview 2");

        assert_ne!(p1, p2, "preview filenames must be unique and unpredictable");
        let predictable = format!("bashedit_md_preview_{}.md", std::process::id());
        assert_ne!(
            p1.file_name().and_then(|n| n.to_str()),
            Some(predictable.as_str())
        );
        assert_eq!(
            std::fs::read_to_string(&p1).expect("read preview 1"),
            "# Secret Draft 1"
        );
        assert_eq!(
            std::fs::read_to_string(&p2).expect("read preview 2"),
            "# Secret Draft 2"
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&p1)
                .expect("metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "preview file must be owner-only (0600)");
        }

        let _ = std::fs::remove_file(&p1);
        let _ = std::fs::remove_file(&p2);
    }

    #[test]
    fn test_is_save_as_shortcut_variants() {
        // Modern terminals: Kitty CSI u sends lowercase 's' + CONTROL|SHIFT;
        // xterm modifyOtherKeys / Windows may send uppercase 'S' + CONTROL(|SHIFT).
        assert!(is_save_as_shortcut(
            KeyCode::Char('s'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT
        ));
        assert!(is_save_as_shortcut(
            KeyCode::Char('S'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT
        ));
        assert!(is_save_as_shortcut(
            KeyCode::Char('S'),
            KeyModifiers::CONTROL
        ));

        // Universal fallback for legacy terminals / Linux TTY
        assert!(is_save_as_shortcut(KeyCode::Char('s'), KeyModifiers::ALT));
        assert!(is_save_as_shortcut(KeyCode::Char('S'), KeyModifiers::ALT));
        assert!(is_save_as_shortcut(
            KeyCode::Char('S'),
            KeyModifiers::ALT | KeyModifiers::SHIFT
        ));

        // Plain Ctrl+s must remain regular Save (not Save As)
        assert!(!is_save_as_shortcut(
            KeyCode::Char('s'),
            KeyModifiers::CONTROL
        ));
        // Plain typing must not trigger Save As
        assert!(!is_save_as_shortcut(KeyCode::Char('s'), KeyModifiers::NONE));
        assert!(!is_save_as_shortcut(
            KeyCode::Char('S'),
            KeyModifiers::SHIFT
        ));
    }

    #[test]
    fn test_swap_recovery_layout_fits_options_and_left_truncates_filename() {
        let area80 = Rect::new(0, 0, 80, 24);
        let (w, _h, line1, _lines2, opt_lines) =
            compute_swap_recovery_layout(area80, "test.md", 393876, false);
        let avail_w = w.saturating_sub(4) as usize;
        assert!(line1.contains("test.md"));
        assert!(
            opt_lines.join(" ").contains("[Q]uit"),
            "Full options prompt including [Q]uit must be preserved: {opt_lines:?}"
        );
        assert!(
            opt_lines.iter().all(|l| l.chars().count() <= avail_w),
            "Every wrapped option line must fit within avail_w={avail_w}: {opt_lines:?}"
        );

        // Very long filename left-truncates with "..." keeping the trailing filename visible
        let long_name =
            "super_duper_extraordinarily_long_configuration_document_filename_2026_final.md";
        let (w2, _h2, trunc_line1, _, _) =
            compute_swap_recovery_layout(area80, long_name, 1234, false);
        let avail_w2 = w2.saturating_sub(4) as usize;
        assert!(
            trunc_line1.chars().count() <= avail_w2,
            "Truncated line1 must fit within avail_w={avail_w2}: {trunc_line1:?}"
        );
        assert!(
            trunc_line1.contains("..."),
            "Long filename must left-truncate with '...': {trunc_line1:?}"
        );
        assert!(
            trunc_line1.contains("final.md"),
            "Trailing end of filename must remain visible: {trunc_line1:?}"
        );

        // Narrow terminal wraps options cleanly without clipping [Q]uit
        let area50 = Rect::new(0, 0, 50, 24);
        let (w3, _h3, _, _, opt_lines_narrow) =
            compute_swap_recovery_layout(area50, "test.md", 1234, false);
        let avail_w3 = w3.saturating_sub(4) as usize;
        assert!(opt_lines_narrow.len() >= 2);
        assert!(opt_lines_narrow.join(" ").contains("[Q]uit"));
        assert!(opt_lines_narrow
            .iter()
            .all(|l| l.chars().count() <= avail_w3));
    }

    #[test]
    fn test_render_markdown_preview_expands_placeholders_and_gates_commands() {
        let config = BashMenuConfig {
            theme: "cyberpunk".to_string(),
            ..Default::default()
        };

        let sample = "Theme: {theme}\nCmd: {command:printf 'ALLOWED'}\n";

        // Safe preview (F6): standard placeholders expand; {command:...} stays blocked
        let rendered_safe = render_markdown_preview_text(sample, &config, false);
        assert!(
            rendered_safe.contains("Theme: cyberpunk"),
            "Expected {{theme}} placeholder to expand, got: {rendered_safe}"
        );
        assert!(
            rendered_safe.contains("{command:printf 'ALLOWED'}"),
            "Expected {{command:...}} to stay blocked in safe preview, got: {rendered_safe}"
        );

        // Unsafe preview (Shift+F6 / F18): {command:...} executes
        let rendered_allowed = render_markdown_preview_text(sample, &config, true);
        assert!(rendered_allowed.contains("Theme: cyberpunk"));
        assert!(
            rendered_allowed.contains("Cmd: ALLOWED"),
            "Expected {{command:...}} to execute when allow_commands=true, got: {rendered_allowed}"
        );
    }

    #[test]
    fn test_color_picker_selection_formats_and_inserts_at_cursor() {
        assert_eq!(format_picker_color_code(Color::Indexed(196)), "196");
        assert_eq!(
            format_picker_color_code(Color::Rgb(0xff, 0x55, 0x00)),
            "#ff5500"
        );
        assert_eq!(format_picker_color_code(Color::Reset), "-1");

        let mut tab = EditorBuffer::new_empty();
        tab.lines = vec!["color:  # end".to_string()];
        tab.cursor_row = 0;
        tab.cursor_col = 7;

        let mut modal = build_color_picker_modal(None);
        modal.current_color = Color::Rgb(0x12, 0xab, 0xef);
        let picked = modal.handle_key(KeyCode::Enter);
        assert_eq!(picked, Some(Some(Color::Rgb(0x12, 0xab, 0xef))));
        if let Some(Some(color)) = picked {
            let code = format_picker_color_code(color);
            tab.paste_text(&code);
        }
        assert_eq!(tab.lines[0], "color: #12abef # end");
        assert_eq!(tab.cursor_col, 14);
    }

    #[test]
    fn test_load_html_layout_reference_markdown() {
        let doc = load_tool_doc_markdown("layouts.md");
        assert!(
            doc.contains("BashMenu HTML Layouts Reference"),
            "Expected layouts.md heading, got: {}",
            doc.lines().next().unwrap_or_default()
        );
    }
}

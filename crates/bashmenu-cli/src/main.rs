//! Main executable entrypoint for BashMenu in Rust.
//!
//! # Architecture & Event Loop
//! The primary application loop in `bashmenu` coordinates between:
//! 1. [`MenuView`]: Renders the menu item hierarchy, 4-column icon slots,
//!    status gutters, and background wallpaper composites.
//! 2. [`ActiveModal`]: A state machine managing modal popups (theme
//!    selectors, help dialogs, confirm prompts, parameter inputs, markdown
//!    note viewers, and live streaming outputs).
//! 3. [`ShortcutDispatcher`]: Evaluates global `<leader>` key chords
//!    (e.g. `<Ctrl+Space>`), direct shortcuts, and renders the compact
//!    *which-key* overlay.
//! 4. [`PluginEngine`]: Periodically runs background shell scripts without
//!    blocking the UI, signaling the main thread over an MPSC channel on
//!    output arrival.
//! 5. [`TerminalGuard`]: Safely suspends raw mode when running external
//!    shell commands or launching companion tools (`bashedit`, `menuedit`,
//!    `themeedit`, `bmpager`).
//! 6. [`ToastRack`]: Displays and auto-dismisses non-blocking bottom-right
//!    notifications.

mod sync_cli;
mod ui_rpc;

use anyhow::Result;
use bashmenu_core::pick_random_theme;
use bashmenu_core::{
    add_or_update_note, build_notebook_submenu, build_notebooks_root_submenu, clear_command_cache,
    count_notebook_folder_contents, create_notebook_folder, delete_note, delete_notebook_folder,
    extract_toasts, get_note_by_title, interpolate_placeholders, is_notebooks_root, load_config,
    load_menu, load_notebook, load_shortcuts, load_themes, markdown_reference_text,
    merge_note_content, rename_note, rename_notebook_folder, resolve_notebook_path,
    resolve_shortcuts_path, save_config, save_notebook, soft_delete_note, t, BashMenuConfig,
    ConfirmAction, DateTimePickerKind, ExecutionMode, MacroContext, MenuItem, MenuItemType,
    MenuSchema, NoteItem, NoteSwapFile, PluginEngine, ShortcutsConfig, ToastNotification,
    ToastSeverity,
};
use bashmenu_tui::{
    install_panic_hook, is_framebuffer_available, CalculatorAction, CalculatorModal, ClockAction,
    ClockModal, ClockRuntimeState, ColorTier, ConfirmChoice, ConfirmModal, DatePickerModal,
    DateTimePickerAction, DateTimePickerModal, FilePickerModal, FirstWeekday, FramebufferDevice,
    HelpModal, InputModal, MenuAction, MenuView, MessageModal, ModalAnimation, MouseConfigAction,
    MouseConfigModal, NoteConflictChoice, NoteConflictModal, NoteEditorAction, NoteEditorModal,
    NoteViewerAction, NoteViewerModal, RadioModal, ResolvedThemeStyles, ShortcutDispatchResult,
    ShortcutDispatcher, StreamOutputAction, StreamOutputModal, TerminalGuard, ThemeActivity,
    ThemePickerModal, TimePickerModal, ToastRack, ToggleChoice, ToggleModal, TransitionEffect,
    TransitionSpeed, TtyMouseConfig,
};
use clap::Parser;
use crossterm::event::{Event, KeyCode};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Adds a red error toast notification to `toast_rack`.
fn push_error_toast(toast_rack: &mut ToastRack, title: &str, message: String, timeout_secs: f64) {
    toast_rack.add(ToastNotification {
        message,
        title: Some(title.to_string()),
        severity: ToastSeverity::Error,
        timeout_secs,
    });
}

/// Persists `config` to `path`, surfacing any save block or I/O failure as an
/// error toast.
fn save_config_or_toast(path: &Path, config: &BashMenuConfig, toast_rack: &mut ToastRack) {
    if path.as_os_str().is_empty() {
        return;
    }
    if let Err(e) = save_config(path, config) {
        let title = t!("bashmenu.toast_config_save_blocked");
        push_error_toast(toast_rack, &title, e.to_string(), 6.0);
    }
}

/// Saves a notebook to disk, surfacing any failure (including `--no-save`) as a toast.
fn save_notebook_or_toast(
    path: impl AsRef<Path>,
    nb: &bashmenu_core::Notebook,
    toast_rack: &mut ToastRack,
) -> bool {
    match save_notebook(path, nb) {
        Ok(()) => true,
        Err(e) => {
            let title = t!("bashmenu.toast_config_save_blocked");
            push_error_toast(toast_rack, &title, e.to_string(), 6.0);
            false
        }
    }
}

/// Builds the list of radio modal options for language / locale selection,
/// combining system auto-detection with dynamically discovered locale files.
fn build_locale_radio_options() -> Vec<(String, String)> {
    let mut options = Vec::new();
    let current = bashmenu_core::current_locale();
    options.push((
        "auto".to_string(),
        format!("Auto (System Default) [{}]", current),
    ));

    for loc in bashmenu_core::discover_locales() {
        options.push((loc.code.clone(), format!("{} [{}]", loc.name, loc.code)));
    }

    options
}

/// Builds the list of radio modal options for `/dev/fb0` TrueType Nerd Font
/// selection, combining `auto`, `none`, and dynamically discovered installed
/// Nerd Font `.ttf`/`.otf` files.
fn build_framebuffer_font_radio_options() -> Vec<(String, String)> {
    let mut options = vec![
        (
            "auto".to_string(),
            "Auto (Detect best installed Nerd Font Mono)".to_string(),
        ),
        (
            "none".to_string(),
            "Disabled (Use built-in 8x16 bitmap font)".to_string(),
        ),
        (
            "__browse__".to_string(),
            "Browse for custom .ttf / .otf file...".to_string(),
        ),
    ];

    let mut seen = std::collections::HashSet::new();
    for path in bashmenu_tui::list_installed_nerd_fonts() {
        if let Some(fname) = path.file_name().and_then(|n| n.to_str()) {
            let key = fname.to_ascii_lowercase();
            if seen.insert(key) {
                options.push((fname.to_string(), fname.to_string()));
            }
        }
    }

    options
}

/// Computes the effective runtime Nerd Font rendering capability.
///
/// On a desktop terminal, honors `config.settings.use_nerd_fonts`.
/// On `/dev/fb0`, enables Nerd Fonts whenever a TrueType Nerd Font was loaded.
/// On a bare Linux virtual console without `/dev/fb0`, forces ASCII fallbacks
/// while leaving `config.settings.use_nerd_fonts` intact for `{settings.use_nerd_fonts}`.
fn effective_use_nerd_fonts(
    config: &BashMenuConfig,
    on_linux_console: bool,
    has_framebuffer: bool,
    has_fb_nerd_font: bool,
) -> bool {
    let want = config.settings.use_nerd_fonts.unwrap_or(true);
    let can_render = if has_framebuffer {
        has_fb_nerd_font
    } else {
        !on_linux_console
    };
    want && can_render
}

/// Resolves `MainMenu`, `Modals`, and `Toasts` styles from an optional theme.
/// When `theme` is `None` (e.g., built-in `[ default ]` or no themes loaded),
/// uses the no-color built-in `[ default ]` theme styles.
fn resolve_bashmenu_styles(
    theme: Option<&bashmenu_core::Theme>,
    use_nerd: bool,
    toast_timeout: Option<f64>,
) -> (
    ResolvedThemeStyles,
    ResolvedThemeStyles,
    ResolvedThemeStyles,
) {
    if let Some(t) = theme {
        (
            ResolvedThemeStyles::from_theme_for_activity(t, use_nerd, ThemeActivity::MainMenu)
                .with_toast_timeout(toast_timeout),
            ResolvedThemeStyles::from_theme_for_activity(t, use_nerd, ThemeActivity::Modals)
                .with_toast_timeout(toast_timeout),
            ResolvedThemeStyles::from_theme_for_activity(t, use_nerd, ThemeActivity::Toasts)
                .with_toast_timeout(toast_timeout),
        )
    } else {
        (
            ResolvedThemeStyles::builtin_default().with_toast_timeout(toast_timeout),
            ResolvedThemeStyles::builtin_default().with_toast_timeout(toast_timeout),
            ResolvedThemeStyles::builtin_default().with_toast_timeout(toast_timeout),
        )
    }
}

/// Resolves a configured theme name against `themes`, honoring the built-in
/// `[ default ]` and `[ Random ]` specs.
fn resolve_configured_theme<'a>(
    themes: &'a bashmenu_core::ThemeCollection,
    configured: &str,
) -> (String, Option<&'a bashmenu_core::Theme>) {
    if bashmenu_core::is_default_theme_spec(configured) {
        (bashmenu_core::DEFAULT_THEME_LABEL.to_string(), None)
    } else if bashmenu_core::is_random_theme_spec(configured) {
        if let Some((name, t)) = pick_random_theme(themes) {
            (name.to_string(), Some(t))
        } else {
            (bashmenu_core::DEFAULT_THEME_LABEL.to_string(), None)
        }
    } else {
        (configured.to_string(), themes.get(configured))
    }
}

/// Command-line argument schema for the main `bashmenu` executable.
#[derive(Parser, Debug)]
#[command(
    name = "bashmenu",
    author,
    version = bashmenu_core::FULL_VERSION,
    about = "Modern, high-performance terminal menu system in Rust"
)]
struct Cli {
    /// Path to menu definition file
    #[arg(short, long)]
    menu: Option<PathBuf>,

    /// Path to configuration file
    #[arg(short, long)]
    config: Option<PathBuf>,

    /// Override active theme
    #[arg(short, long)]
    theme: Option<String>,

    /// Path to custom keyboard shortcuts file (shortcuts.yml)
    #[arg(short, long)]
    shortcuts: Option<PathBuf>,

    /// Load and save configuration files in current working directory
    #[arg(long)]
    local: bool,

    /// Load configuration files from the repository defaults directory
    #[arg(short, long)]
    repo: bool,

    /// Start with zero configuration files (in-memory defaults and monochrome `[ default ]` theme)
    #[arg(long = "no-config", conflicts_with_all = ["repo", "local"])]
    no_config: bool,

    /// Debug mode: load configuration normally, but block all saves across bashmenu and child apps
    #[arg(short = 'N', long = "no-save")]
    no_save: bool,

    /// Export entire active configuration directory to a `.zip` bundle and exit
    #[arg(long = "export", value_name = "FILE", conflicts_with = "import")]
    export: Option<PathBuf>,

    /// Import a configuration `.zip` bundle into the active configuration directory and exit
    #[arg(long = "import", value_name = "FILE", conflicts_with = "export")]
    import: Option<PathBuf>,

    /// Automatically confirm overwrite prompts (e.g. for `--import`)
    #[arg(short = 'y', long = "yes")]
    yes: bool,

    /// Pair the active configuration directory with a `bmserver` instance and run initial sync
    #[arg(
        long = "sync-init",
        value_name = "URL",
        conflicts_with_all = [
            "sync", "sync_status", "export", "import", "update", "no_config",
            "calc", "clock", "date_picker", "time_picker", "datetime_picker",
            "spinner", "imarkdown", "imh"
        ]
    )]
    sync_init: Option<String>,

    /// One-time 6-digit pairing code for `--sync-init` (omit to prompt interactively)
    #[arg(long = "sync-code", value_name = "CODE", requires = "sync_init")]
    sync_code: Option<String>,

    /// Custom device label for `--sync-init` (defaults to system hostname)
    #[arg(long = "device-name", value_name = "NAME", requires = "sync_init")]
    device_name: Option<String>,

    /// Synchronize the active configuration directory with the configured `bmserver`
    #[arg(
        long = "sync",
        conflicts_with_all = [
            "sync_init", "sync_status", "export", "import", "update", "no_config",
            "calc", "clock", "date_picker", "time_picker", "datetime_picker",
            "spinner", "imarkdown", "imh"
        ]
    )]
    sync: bool,

    /// Preview pending sync actions (dry-run) without modifying local or remote files
    #[arg(
        long = "sync-status",
        conflicts_with_all = [
            "sync_init", "sync", "export", "import", "update", "no_config",
            "calc", "clock", "date_picker", "time_picker", "datetime_picker",
            "spinner", "imarkdown", "imh"
        ]
    )]
    sync_status: bool,

    /// Render full-resolution TrueColor background images directly via framebuffer
    #[arg(short, long)]
    image: bool,

    /// Override active locale (e.g. "en_US", "es_ES", or path to YAML locale file)
    #[arg(short, long)]
    locale: Option<String>,

    /// Run an interactive Markdown/HTML (`[IMH]`) document directly as a standalone TUI
    #[arg(long = "imarkdown", value_name = "FILE", conflicts_with = "imh")]
    imarkdown: Option<PathBuf>,

    /// Alias for --imarkdown (run an interactive Markdown/HTML document)
    #[arg(long = "imh", value_name = "FILE", conflicts_with = "imarkdown")]
    imh: Option<PathBuf>,

    /// With --imarkdown/--imh: allow `{command:...}` / `{cmd:...}` placeholder execution
    #[arg(long = "allow-commands")]
    allow_commands: bool,

    /// With --imarkdown/--imh: pass read-only `{var:<name>}` parameter overrides (`KEY=VALUE`, repeatable)
    #[arg(long = "var", value_name = "KEY=VALUE", action = clap::ArgAction::Append)]
    imh_vars: Vec<String>,

    /// Update BashMenu-RS in-place (auto-detects binary vs git-clone vs dpkg install)
    #[arg(long = "update")]
    update: bool,

    /// With --update: pull the rolling `testing` build channel (built from `exp`)
    #[arg(long = "testing", conflicts_with_all = ["nightly", "weekly"])]
    testing: bool,

    /// With --update: pull the rolling `nightly` pre-release channel
    #[arg(long = "nightly", conflicts_with_all = ["testing", "weekly"])]
    nightly: bool,

    /// With --update: pull the latest weekly/stable release channel (default)
    #[arg(long = "weekly", visible_alias = "stable", conflicts_with_all = ["testing", "nightly"])]
    weekly: bool,

    /// With --update: install a specific release tag (e.g. `v0.1.15`)
    #[arg(long = "update-version", value_name = "TAG")]
    update_version: Option<String>,

    /// With --update: interactively merge newly added default menu items into bashmenu.mnu
    #[arg(long = "merge", visible_alias = "merge-menu")]
    merge: bool,

    /// With --update: replace user menu with latest vanilla template (saves .bak backup)
    #[arg(long = "update-menu")]
    update_menu: bool,

    /// With --update: install updated upstream scripts into ~/.config/bashmenu/scripts (saves .bak for modified copies)
    #[arg(long = "update-scripts")]
    update_scripts: bool,

    /// With --update: install updated upstream layouts into ~/.config/bashmenu/layouts (saves .bak for modified copies)
    #[arg(long = "update-layouts")]
    update_layouts: bool,

    /// With --update: install updated upstream plugins into ~/.config/bashmenu/plugins (saves .bak for modified copies)
    #[arg(long = "update-plugins")]
    update_plugins: bool,

    /// With --update: install updated upstream templates into ~/.config/bashmenu/templates (saves .bak for modified copies)
    #[arg(long = "update-templates")]
    update_templates: bool,

    /// With --update: install updated upstream IMH documents into ~/.config/bashmenu/imh (saves .bak for modified copies)
    #[arg(long = "update-imh")]
    update_imh: bool,

    /// With --update: install updated upstream bundled fonts into ~/.config/bashmenu/fonts (saves .bak for modified copies)
    #[arg(long = "update-fonts")]
    update_fonts: bool,

    /// With --update: force pre-built binary update even if a git-clone install is detected
    #[arg(long = "force-binary")]
    force_binary: bool,

    /// Launch the built-in popup calculator directly (Standard & Programmer modes)
    #[arg(long = "calc", visible_alias = "calculator")]
    calc: bool,

    /// Launch the built-in popup Clock / Stopwatch / Countdown Timer directly
    #[arg(long = "clock")]
    clock: bool,

    /// Launch the modular Date Picker directly and print the selected date (`YYYY-MM-DD`) to stdout
    #[arg(
        long = "date-picker",
        conflicts_with_all = ["time_picker", "datetime_picker", "calc", "clock", "imarkdown", "imh", "export", "import", "update"]
    )]
    date_picker: bool,

    /// Launch the modular Time Picker directly and print the selected time to stdout
    #[arg(
        long = "time-picker",
        conflicts_with_all = ["date_picker", "datetime_picker", "calc", "clock", "imarkdown", "imh", "export", "import", "update"]
    )]
    time_picker: bool,

    /// Launch the modular Date & Time Picker directly and print the selection to stdout
    #[arg(
        long = "datetime-picker",
        conflicts_with_all = ["date_picker", "time_picker", "calc", "clock", "imarkdown", "imh", "export", "import", "update"]
    )]
    datetime_picker: bool,

    /// Use 24-hour format initially in `--time-picker` / `--datetime-picker` (default: 12-hour AM/PM)
    #[arg(long = "24h")]
    picker_24h: bool,

    /// Show seconds column initially in `--time-picker` / `--datetime-picker`
    #[arg(long = "seconds")]
    picker_seconds: bool,

    /// Start calendar weeks on Monday in `--date-picker` / `--datetime-picker` (default: Sunday)
    #[arg(long = "monday-first")]
    picker_monday_first: bool,

    /// Fill leading/trailing calendar slots with dimmed adjacent-month dates in `--date-picker` / `--datetime-picker` (default: enabled)
    #[arg(long = "adjacent-days", conflicts_with = "picker_no_adjacent_days")]
    picker_adjacent_days: bool,

    /// Leave leading/trailing calendar slots blank in `--date-picker` / `--datetime-picker`
    #[arg(long = "no-adjacent-days", conflicts_with = "picker_adjacent_days")]
    picker_no_adjacent_days: bool,

    /// Run a command with an animated loading spinner on stderr and exit with its status code
    #[arg(
        long = "spinner",
        value_name = "LABEL",
        conflicts_with_all = ["date_picker", "time_picker", "datetime_picker", "calc", "clock", "imarkdown", "imh", "export", "import", "update"]
    )]
    spinner: Option<String>,

    /// Spinner animation style for `--spinner` (braille, dots, arc, quarter, bounce, blocks, clock, moon, ascii)
    #[arg(long = "style", value_name = "STYLE", requires = "spinner")]
    spinner_style: Option<String>,

    /// Optional message printed to stderr when `--spinner` command exits with status 0
    #[arg(long = "success", value_name = "TEXT", requires = "spinner")]
    spinner_success: Option<String>,

    /// Optional message printed to stderr when `--spinner` command exits with a non-zero status
    #[arg(long = "fail", value_name = "TEXT", requires = "spinner")]
    spinner_fail: Option<String>,

    /// Command and arguments to execute under `--spinner` (pass after `--`)
    #[arg(last = true, value_name = "CMD", requires = "spinner")]
    spinner_cmd: Vec<String>,
}

/// Detected installation provenance recorded by `install.sh` in `.install-meta`.
#[derive(Debug, Clone, PartialEq, Eq)]
enum InstallSource {
    /// Pre-built release bundle installed via `get.sh`.
    Binary,
    /// Local git repository checkout at `PathBuf`.
    Git(PathBuf),
    /// Non-git local source build.
    Source,
    /// System package managed by `dpkg`/`apt`.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Dpkg,
}

/// Parses `~/.config/bashmenu/.install-meta` contents into an [`InstallSource`].
fn parse_install_meta(content: &str) -> InstallSource {
    let mut mode = None;
    let mut repo_dir = None;
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(v) = trimmed.strip_prefix("mode=") {
            mode = Some(v.trim());
        } else if let Some(v) = trimmed.strip_prefix("repo_dir=") {
            let p = v.trim();
            if !p.is_empty() {
                repo_dir = Some(PathBuf::from(p));
            }
        }
    }
    match mode {
        Some("git") => match repo_dir {
            Some(dir) => InstallSource::Git(dir),
            None => InstallSource::Source,
        },
        Some("source") => InstallSource::Source,
        _ => InstallSource::Binary,
    }
}

/// Builds the argument list passed to `get.sh` for a binary self-update.
#[allow(clippy::too_many_arguments)]
fn build_get_sh_args(
    testing: bool,
    nightly: bool,
    version: Option<&str>,
    merge: bool,
    update_menu: bool,
    update_scripts: bool,
    update_layouts: bool,
    update_plugins: bool,
    update_templates: bool,
    update_imh: bool,
    update_fonts: bool,
    yes: bool,
) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(tag) = version.filter(|s| !s.trim().is_empty()) {
        args.push("--version".to_string());
        args.push(tag.trim().to_string());
    } else if testing {
        args.push("--testing".to_string());
    } else if nightly {
        args.push("--nightly".to_string());
    } else {
        args.push("--weekly".to_string());
    }
    if merge {
        args.push("--merge".to_string());
    } else if update_menu {
        args.push("--update-menu".to_string());
    } else {
        args.push("--binaries-only".to_string());
    }
    if update_scripts {
        args.push("--update-scripts".to_string());
    }
    if update_layouts {
        args.push("--update-layouts".to_string());
    }
    if update_plugins {
        args.push("--update-plugins".to_string());
    }
    if update_templates {
        args.push("--update-templates".to_string());
    }
    if update_imh {
        args.push("--update-imh".to_string());
    }
    if update_fonts {
        args.push("--update-fonts".to_string());
    }
    if yes {
        args.push("-y".to_string());
    }
    args
}

/// Detects whether this BashMenu-RS installation came from `dpkg`, a local git
/// clone, or a pre-built release bundle.
fn detect_install_source() -> InstallSource {
    #[cfg(target_os = "linux")]
    {
        if let Ok(exe) = std::env::current_exe() {
            if exe.starts_with("/usr/bin") {
                if let Ok(status) = std::process::Command::new("dpkg")
                    .arg("-S")
                    .arg(&exe)
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status()
                {
                    if status.success() {
                        return InstallSource::Dpkg;
                    }
                }
            }
        }
    }

    let meta_path = bashmenu_core::get_user_config_dir().join(".install-meta");
    if let Ok(content) = std::fs::read_to_string(&meta_path) {
        return parse_install_meta(&content);
    }
    InstallSource::Binary
}

/// Executes `bm --update` according to the detected installation provenance.
fn run_self_update(cli: &Cli) -> Result<()> {
    let source = detect_install_source();
    match source {
        InstallSource::Dpkg => {
            println!("BashMenu-RS appears to be installed as a system Debian package (dpkg/apt).");
            println!(
                "Please update it using your system package manager or install a newer .deb release."
            );
            return Ok(());
        }
        InstallSource::Git(ref repo_dir) if !cli.force_binary => {
            if !repo_dir.join(".git").exists() {
                eprintln!(
                    "Recorded git checkout at '{}' no longer exists. Re-run with --force-binary to switch to pre-built binaries.",
                    repo_dir.display()
                );
                std::process::exit(1);
            }
            println!(
                "==> Detected git-clone installation at {}",
                repo_dir.display()
            );
            println!("==> Running git pull --ff-only...");
            let pull = std::process::Command::new("git")
                .arg("-C")
                .arg(repo_dir)
                .args(["pull", "--ff-only"])
                .status()?;
            if !pull.success() {
                eprintln!(
                    "git pull failed (local uncommitted changes or diverged branch). Resolve in '{}' or run with --force-binary.",
                    repo_dir.display()
                );
                std::process::exit(1);
            }
            let mut install_args: Vec<&str> = Vec::new();
            if cli.merge {
                install_args.push("--merge");
            } else if cli.update_menu {
                install_args.push("--update-menu");
            } else {
                install_args.push("--binaries-only");
            }
            if cli.update_scripts {
                install_args.push("--update-scripts");
            }
            if cli.update_layouts {
                install_args.push("--update-layouts");
            }
            if cli.update_plugins {
                install_args.push("--update-plugins");
            }
            if cli.update_templates {
                install_args.push("--update-templates");
            }
            if cli.update_imh {
                install_args.push("--update-imh");
            }
            if cli.update_fonts {
                install_args.push("--update-fonts");
            }
            if cli.yes {
                install_args.push("-y");
            }
            println!(
                "==> Running {}/install.sh {}...",
                repo_dir.display(),
                install_args.join(" ")
            );
            let status = std::process::Command::new("sh")
                .arg(repo_dir.join("install.sh"))
                .args(&install_args)
                .status()?;
            if !status.success() {
                std::process::exit(status.code().unwrap_or(1));
            }
            return Ok(());
        }
        _ => {}
    }

    // Pre-built binary update via get.sh (uses `exp` for --testing, `dev` for --nightly).
    let repo =
        std::env::var("BASHMENU_REPO").unwrap_or_else(|_| "HappyAmos/bashmenu-rs".to_string());
    let script_branch = if cli.testing {
        "exp"
    } else if cli.nightly {
        "dev"
    } else {
        "main"
    };
    let script_url = format!(
        "https://raw.githubusercontent.com/{}/{}/get.sh",
        repo, script_branch
    );
    let tmp_path = std::env::temp_dir().join(format!("bashmenu-update-{}.sh", std::process::id()));

    println!("==> Fetching updater from {}...", script_url);
    let dl_ok = std::process::Command::new("curl")
        .args(["--proto", "=https", "--tlsv1.2", "-fsSL", &script_url, "-o"])
        .arg(&tmp_path)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
        || std::process::Command::new("wget")
            .args(["--https-only", "-qO"])
            .arg(&tmp_path)
            .arg(&script_url)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);

    if !dl_ok || !tmp_path.exists() {
        let _ = std::fs::remove_file(&tmp_path);
        eprintln!(
            "Failed to download updater script from {} (ensure curl or wget is installed and online).",
            script_url
        );
        std::process::exit(1);
    }

    let args = build_get_sh_args(
        cli.testing,
        cli.nightly,
        cli.update_version.as_deref(),
        cli.merge,
        cli.update_menu,
        cli.update_scripts,
        cli.update_layouts,
        cli.update_plugins,
        cli.update_templates,
        cli.update_imh,
        cli.update_fonts,
        cli.yes,
    );
    let status = std::process::Command::new("sh")
        .arg(&tmp_path)
        .args(&args)
        .status();
    let _ = std::fs::remove_file(&tmp_path);

    let exit_status = status?;
    if !exit_status.success() {
        std::process::exit(exit_status.code().unwrap_or(1));
    }
    Ok(())
}

/// Resolves the effective [`bashmenu_tui::SpinnerStyle`] with precedence:
/// CLI `--style` > active `theme.spinner_style` > `settings.spinner_style` > `Braille`.
///
/// Returns `Err(bad_name)` only when an explicit CLI `--style` is invalid.
fn resolve_spinner_style(
    cli_style: Option<&str>,
    config: &BashMenuConfig,
    themes: &std::collections::HashMap<String, bashmenu_core::Theme>,
) -> std::result::Result<bashmenu_tui::SpinnerStyle, String> {
    if let Some(raw) = cli_style {
        return bashmenu_tui::SpinnerStyle::parse(raw).ok_or_else(|| raw.to_string());
    }
    if let Some(theme) = themes.get(&config.theme) {
        if let Some(ref ts) = theme.spinner_style {
            if let Some(parsed) = bashmenu_tui::SpinnerStyle::parse(ts) {
                return Ok(parsed);
            }
        }
    }
    Ok(bashmenu_tui::SpinnerStyle::parse_or_default(
        config.settings.spinner_style.as_deref(),
    ))
}

/// Signal number recorded by [`spinner_signal_handler`] (`0` = none).
#[cfg(unix)]
static SPINNER_SIGNAL: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

/// Async-signal-safe handler for `SIGINT`, `SIGTERM`, and `SIGHUP` during
/// standalone `--spinner` execution. Only performs an atomic store.
#[cfg(unix)]
extern "C" fn spinner_signal_handler(sig: libc::c_int) {
    let _ = SPINNER_SIGNAL.compare_exchange(
        0,
        sig,
        std::sync::atomic::Ordering::SeqCst,
        std::sync::atomic::Ordering::SeqCst,
    );
}

/// RAII guard installing POSIX `sigaction` handlers for `SIGINT`, `SIGTERM`,
/// and `SIGHUP` (skipping any signal already set to `SIG_IGN`) and restoring
/// the original dispositions on drop.
#[cfg(unix)]
struct SpinnerSignalGuard {
    saved: [(libc::c_int, Option<libc::sigaction>); 3],
}

#[cfg(unix)]
impl SpinnerSignalGuard {
    /// Installs handlers for `SIGINT`, `SIGTERM`, and `SIGHUP`.
    fn install() -> Self {
        SPINNER_SIGNAL.store(0, std::sync::atomic::Ordering::SeqCst);
        let signals = [libc::SIGINT, libc::SIGTERM, libc::SIGHUP];
        let mut saved = [
            (libc::SIGINT, None),
            (libc::SIGTERM, None),
            (libc::SIGHUP, None),
        ];
        for (slot, &sig) in saved.iter_mut().zip(signals.iter()) {
            // SAFETY: `zeroed()` is valid for C `sigaction`; we inspect `old`
            // and install only an async-signal-safe `extern "C"` handler.
            unsafe {
                let mut old: libc::sigaction = std::mem::zeroed();
                if libc::sigaction(sig, std::ptr::null(), &mut old) != 0 {
                    continue;
                }
                if old.sa_sigaction == libc::SIG_IGN {
                    continue;
                }
                let mut new: libc::sigaction = std::mem::zeroed();
                new.sa_sigaction = spinner_signal_handler as *const () as usize;
                libc::sigemptyset(&mut new.sa_mask);
                new.sa_flags = 0;
                if libc::sigaction(sig, &new, std::ptr::null_mut()) == 0 {
                    slot.1 = Some(old);
                }
            }
        }
        Self { saved }
    }
}

#[cfg(unix)]
impl Drop for SpinnerSignalGuard {
    fn drop(&mut self) {
        for &(sig, ref old_opt) in &self.saved {
            if let Some(old) = old_opt {
                // SAFETY: Restoring a previously captured valid `sigaction`.
                unsafe {
                    let _ = libc::sigaction(sig, old, std::ptr::null_mut());
                }
            }
        }
    }
}

/// RAII guard that hides the terminal cursor on stderr during spinner playback
/// and unconditionally clears the line and restores the cursor on drop.
struct SpinnerStderrGuard;

impl SpinnerStderrGuard {
    /// Hides the terminal cursor on stderr until dropped.
    fn enter() -> Self {
        use std::io::Write;
        let mut err = std::io::stderr();
        let _ = write!(err, "\x1b[?25l");
        let _ = err.flush();
        Self
    }
}

impl Drop for SpinnerStderrGuard {
    fn drop(&mut self) {
        use std::io::Write;
        let mut err = std::io::stderr();
        let _ = write!(err, "\r\x1b[2K\x1b[?25h");
        let _ = err.flush();
    }
}

/// Converts a child [`std::process::ExitStatus`] into a POSIX-style exit code
/// (`128 + signal` when terminated by a Unix signal, `1` fallback).
fn exit_status_to_code(status: std::process::ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = status.signal() {
            return 128 + sig;
        }
    }
    1
}

/// Sanitizes a spinner label to a single line so `\r\x1b[2K` always clears it.
fn sanitize_spinner_label(label: &str) -> String {
    label.replace(['\r', '\n'], " ").trim().to_string()
}

/// Executes `bm --spinner <LABEL> [--style ...] [--success ...] [--fail ...] -- <CMD...>`.
///
/// Animates on `stderr` when attached to a TTY (silent passthrough when piped).
/// Child `stderr` is inherited so interactive prompts remain functional; commands
/// that emit concurrent `stderr` lines may interleave with the spinner line.
#[allow(clippy::too_many_arguments)]
fn run_standalone_spinner(
    label: &str,
    cli_style: Option<&str>,
    success_msg: Option<&str>,
    fail_msg: Option<&str>,
    cmd: &[String],
    config: &BashMenuConfig,
    themes: &std::collections::HashMap<String, bashmenu_core::Theme>,
) -> i32 {
    use std::io::{IsTerminal, Write};

    if cmd.is_empty() {
        eprintln!(
            "Error: --spinner requires a command after '--' (e.g. bashmenu --spinner \"Working...\" -- sleep 2)"
        );
        return 2;
    }

    let style = match resolve_spinner_style(cli_style, config, themes) {
        Ok(s) => s,
        Err(bad) => {
            eprintln!(
                "Error: unknown spinner style '{}' (valid styles: {})",
                bad,
                bashmenu_tui::SpinnerStyle::VALID_NAMES.join(", ")
            );
            return 2;
        }
    };

    let is_tty = std::io::stderr().is_terminal();
    let unicode_ok = bashmenu_tui::unicode_fonts_enabled();
    let clean_label = sanitize_spinner_label(label);

    // Install Unix signal handlers BEFORE spawning the child so SIGINT/SIGTERM/
    // SIGHUP can never race past spawn and leave the cursor hidden.
    #[cfg(unix)]
    let _sig_guard = if is_tty {
        Some(SpinnerSignalGuard::install())
    } else {
        None
    };

    let mut child = match std::process::Command::new(&cmd[0]).args(&cmd[1..]).spawn() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Error: failed to execute '{}': {}", cmd[0], e);
            return match e.kind() {
                std::io::ErrorKind::NotFound => 127,
                std::io::ErrorKind::PermissionDenied => 126,
                _ => 1,
            };
        }
    };

    let status = if !is_tty {
        match child.wait() {
            Ok(s) => s,
            Err(e) => {
                eprintln!("Error: failed waiting for '{}': {}", cmd[0], e);
                return 1;
            }
        }
    } else {
        // Fast-path check before hiding the cursor to avoid flicker on instant commands.
        match child.try_wait() {
            Ok(Some(s)) => s,
            Ok(None) => {
                let _stderr_guard = SpinnerStderrGuard::enter();
                let spinner = bashmenu_tui::Spinner::new(style, clean_label.as_str());
                let poll_step = style.tick_interval().min(Duration::from_millis(25));
                let mut last_frame: Option<&str> = None;

                loop {
                    let frame = spinner.frame_with_unicode(unicode_ok);
                    if last_frame != Some(frame) {
                        let mut err = std::io::stderr();
                        if clean_label.is_empty() {
                            let _ = write!(err, "\r\x1b[2K{}", frame);
                        } else {
                            let _ = write!(err, "\r\x1b[2K{} {}", frame, clean_label);
                        }
                        let _ = err.flush();
                        last_frame = Some(frame);
                    }

                    match child.try_wait() {
                        Ok(Some(s)) => break s,
                        Ok(None) => {}
                        Err(e) => {
                            drop(_stderr_guard);
                            eprintln!("Error: failed waiting for '{}': {}", cmd[0], e);
                            return 1;
                        }
                    }

                    #[cfg(unix)]
                    {
                        let sig = SPINNER_SIGNAL.load(std::sync::atomic::Ordering::SeqCst);
                        if sig != 0 {
                            // Forward signal and allow a 1s grace period for child cleanup
                            // traps before escalating to SIGKILL.
                            let pid = child.id() as libc::pid_t;
                            if pid > 0 {
                                // SAFETY: `pid` is our live child process; `sig` is SIGINT/SIGTERM/SIGHUP.
                                unsafe {
                                    let _ = libc::kill(pid, sig);
                                }
                            }
                            let deadline = Instant::now() + Duration::from_secs(1);
                            let mut exited = false;
                            while Instant::now() < deadline {
                                if let Ok(Some(_)) = child.try_wait() {
                                    exited = true;
                                    break;
                                }
                                std::thread::sleep(Duration::from_millis(25));
                            }
                            if !exited {
                                let _ = child.kill();
                                let _ = child.wait();
                            }
                            drop(_stderr_guard);
                            return 128 + sig;
                        }
                    }

                    std::thread::sleep(poll_step);
                }
            }
            Err(e) => {
                eprintln!("Error: failed waiting for '{}': {}", cmd[0], e);
                return 1;
            }
        }
    };

    let code = exit_status_to_code(status);
    if is_tty {
        if status.success() {
            if let Some(msg) = success_msg {
                let prefix = if unicode_ok { "✓" } else { "[+]" };
                if msg.is_empty() {
                    eprintln!("{}", prefix);
                } else {
                    eprintln!("{} {}", prefix, msg);
                }
            }
        } else if let Some(msg) = fail_msg {
            let prefix = if unicode_ok { "✗" } else { "[!]" };
            if msg.is_empty() {
                eprintln!("{}", prefix);
            } else {
                eprintln!("{} {}", prefix, msg);
            }
        }
    }
    code
}

/// Navigation action executed once a suspended interactive Markdown script completes.
enum PostScriptNav {
    /// Close the modal (or show static output if any) once the script completes.
    Close,
    /// Remain on the current page and drain any remaining `{run:...}` directives.
    StayOnPage,
    /// Advance to the next page, or close if already on the final page.
    AdvanceOrClose,
    /// Navigate to the previous page (or remain on page 0).
    PrevPage,
    /// Navigate to the next page (or remain on the final page).
    NextPage,
    /// Jump to a named `{page: id="..."}` page (or remain if not found).
    GoToPage(String),
}

/// Tracks whether an `[IMH]` reserved script is running in the background while
/// `ActiveModal::InteractiveForm` remains visible on screen.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ImhInPlaceRunMode {
    /// No in-place background script is running.
    None,
    /// Periodic frontmatter `refresh:` tick (blocks interactive popups & page jumps).
    AutoRefresh,
    /// User-triggered `type="action"` (`RunInPlace`) button running without hiding the modal.
    ManualAction { block_id: String },
}

impl ImhInPlaceRunMode {
    fn is_active(&self) -> bool {
        !matches!(self, Self::None)
    }

    fn is_auto_refresh(&self) -> bool {
        matches!(self, Self::AutoRefresh)
    }
}

/// Arms the scoped background countdown timer alarm guard on the currently
/// active [`bashmenu_tui::ClockRuntimeState`] (whether stored in
/// `clock_runtime` or currently open inside `ActiveModal::Clock`) for the
/// duration of a blocking child process or `/dev/fb0` console command.
fn arm_clock_alarm_for_child<'a>(
    active_modal: &'a mut ActiveModal,
    clock_runtime: &'a mut bashmenu_tui::ClockRuntimeState,
) -> bashmenu_tui::BackgroundTimerAlarmGuard<'a> {
    let state = match active_modal {
        ActiveModal::Clock(m) => &mut m.state,
        _ => clock_runtime,
    };
    state.arm_background_alarm(t!("clock.title"), t!("clock.timer_done"))
}

/// Lazily parks the visible `ActiveModal::InteractiveForm` into `suspended_interactive_form`
/// when an in-place `ManualAction` script requests an interactive `RpcParam` or `RpcMessage`.
fn suspend_in_place_manual_action(
    imh_in_place_run: &mut ImhInPlaceRunMode,
    active_modal: &mut ActiveModal,
    suspended_interactive_form: &mut Option<SuspendedInteractiveForm>,
) {
    if let ImhInPlaceRunMode::ManualAction { block_id } =
        std::mem::replace(imh_in_place_run, ImhInPlaceRunMode::None)
    {
        if let ActiveModal::InteractiveForm {
            modal,
            reserved_scripts,
            frontmatter,
            fallback_title,
        } = std::mem::replace(active_modal, ActiveModal::None)
        {
            *suspended_interactive_form = Some(SuspendedInteractiveForm {
                modal,
                reserved_scripts,
                frontmatter,
                fallback_title,
                post_nav: PostScriptNav::StayOnPage,
                running_block_id: Some(block_id),
                is_auto_run: false,
                pending_runs: std::collections::VecDeque::new(),
            });
        }
    }
}

/// State preserved while an interactive Markdown form's reserved script runs.
struct SuspendedInteractiveForm {
    modal: Box<bashmenu_tui::InteractiveMarkdownModal>,
    reserved_scripts: std::collections::HashMap<String, bashmenu_core::ScriptBlock>,
    frontmatter: bashmenu_core::MarkdownFrontmatter,
    fallback_title: String,
    post_nav: PostScriptNav,
    /// Block ID currently executing (used for error reporting on non-zero exit).
    running_block_id: Option<String>,
    /// True when executing a page-load `{run:...}` directive.
    is_auto_run: bool,
    /// Remaining `{run:...}` `(block_id, optional_raw_args)` pairs queued for the active page.
    pending_runs: std::collections::VecDeque<(String, Option<String>)>,
}

/// Parses repeatable `--var KEY=VALUE` CLI flags into a canonically normalized `BTreeMap`.
fn parse_cli_imh_vars(raw_vars: &[String]) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    for entry in raw_vars {
        if let Some((k, v)) = entry.split_once('=') {
            let norm = bashmenu_core::normalize_var_key(k);
            if !norm.is_empty() {
                out.insert(norm, v.to_string());
            }
        }
    }
    out
}

/// Extracts optional `vars:` mapping from a `bashmenu.mnu` [`MenuItem`], interpolating
/// trusted menu-file placeholders in scalar values against `ctx`.
fn extract_menu_item_vars(
    item: &MenuItem,
    ctx: &MacroContext<'_>,
) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    if let Some(obj) = item.extra.get("vars").and_then(|v| v.as_object()) {
        for (k, v) in obj {
            let norm = bashmenu_core::normalize_var_key(k);
            if norm.is_empty() {
                continue;
            }
            let raw_val = match v {
                serde_json::Value::String(s) => Some(s.clone()),
                serde_json::Value::Number(n) => Some(n.to_string()),
                serde_json::Value::Bool(b) => Some(b.to_string()),
                serde_json::Value::Null => Some(String::new()),
                _ => None,
            };
            if let Some(s) = raw_val {
                out.insert(norm, interpolate_placeholders(&s, ctx));
            }
        }
    }
    out
}

/// Builds an [`bashmenu_tui::InteractiveMarkdownModal`] from an interactive Markdown
/// body by resolving `{var:<name>}` parameters (`frontmatter.vars < <body data-*> < caller_vars`)
/// and interpolating static placeholders across pages and page metadata.
///
/// Updates `fm.vars` in place with the final resolved parameter map so downstream
/// script runners export the effective `BASHMENU_VAR_*` and `BASHMENU_VARS_JSON` values.
fn build_interactive_form_modal(
    body: &str,
    fm: &mut bashmenu_core::MarkdownFrontmatter,
    fallback_title: &str,
    safe_ctx: &MacroContext,
    caller_vars: &std::collections::BTreeMap<String, String>,
) -> (
    bashmenu_tui::InteractiveMarkdownModal,
    std::collections::HashMap<String, bashmenu_core::ScriptBlock>,
) {
    let doc_vars = bashmenu_core::resolve_frontmatter_and_vars(fm, body, caller_vars, safe_ctx);

    let expand_static = |raw: &str| -> String {
        bashmenu_core::interpolate_placeholders_with_doc_vars(raw, safe_ctx, &doc_vars)
    };

    let form_title = fm
        .title
        .clone()
        .unwrap_or_else(|| fallback_title.to_string());
    let doc = bashmenu_core::parse_interactive_markdown_doc_with_vars(body, &doc_vars);
    fn interpolate_form_block(
        b: bashmenu_core::MarkdownFormBlock,
        safe_ctx: &MacroContext<'_>,
        doc_vars: &std::collections::BTreeMap<String, String>,
    ) -> bashmenu_core::MarkdownFormBlock {
        let expand =
            |s: &str| bashmenu_core::interpolate_placeholders_with_doc_vars(s, safe_ctx, doc_vars);
        match b {
            bashmenu_core::MarkdownFormBlock::Text(t) => {
                bashmenu_core::MarkdownFormBlock::Text(expand(&t))
            }
            bashmenu_core::MarkdownFormBlock::AlignedText { text, align, dir } => {
                bashmenu_core::MarkdownFormBlock::AlignedText {
                    text: expand(&text),
                    align,
                    dir,
                }
            }
            bashmenu_core::MarkdownFormBlock::Input { prefix, mut spec } => {
                let prefix = prefix.map(|p| expand(&p));
                if spec.default_value.contains('{') {
                    spec.default_value = expand(&spec.default_value);
                }
                bashmenu_core::MarkdownFormBlock::Input { prefix, spec }
            }
            bashmenu_core::MarkdownFormBlock::Radio(mut spec) => {
                for opt in &mut spec.options {
                    if opt.contains('{') {
                        *opt = expand(opt);
                    }
                }
                bashmenu_core::MarkdownFormBlock::Radio(spec)
            }
            bashmenu_core::MarkdownFormBlock::Checkbox(mut spec) => {
                if spec.label.contains('{') {
                    spec.label = expand(&spec.label);
                }
                bashmenu_core::MarkdownFormBlock::Checkbox(spec)
            }
            bashmenu_core::MarkdownFormBlock::Buttons(mut btns) => {
                for btn in &mut btns {
                    if let Some(ref mut lbl) = btn.label {
                        if lbl.contains('{') {
                            *lbl = expand(lbl);
                        }
                    }
                    // Keep `{var:...}` unexpanded in `args` and `data` so `activate_button`
                    // expands `{var:...}` and `{id:...}` in a single pass without splitting
                    // spaces in `args` or double-expanding `data`.
                    if let Some(ref mut raw_args) = btn.args {
                        if raw_args.contains('{') {
                            *raw_args = interpolate_placeholders(raw_args, safe_ctx);
                        }
                    }
                    if let Some(ref mut raw_data) = btn.data {
                        if raw_data.contains('{') {
                            *raw_data = interpolate_placeholders(raw_data, safe_ctx);
                        }
                    }
                }
                bashmenu_core::MarkdownFormBlock::Buttons(btns)
            }
            bashmenu_core::MarkdownFormBlock::Run { id, mut args } => {
                if let Some(ref mut raw_args) = args {
                    if raw_args.contains('{') {
                        *raw_args = interpolate_placeholders(raw_args, safe_ctx);
                    }
                }
                bashmenu_core::MarkdownFormBlock::Run { id, args }
            }
            bashmenu_core::MarkdownFormBlock::AlignedGroup {
                align,
                dir,
                children,
            } => bashmenu_core::MarkdownFormBlock::AlignedGroup {
                align,
                dir,
                children: children
                    .into_iter()
                    .map(|c| interpolate_form_block(c, safe_ctx, doc_vars))
                    .collect(),
            },
            bashmenu_core::MarkdownFormBlock::Fieldset {
                legend,
                align,
                dir,
                children,
            } => bashmenu_core::MarkdownFormBlock::Fieldset {
                legend: legend.map(|l| expand(&l)),
                align,
                dir,
                children: children
                    .into_iter()
                    .map(|c| interpolate_form_block(c, safe_ctx, doc_vars))
                    .collect(),
            },
            bashmenu_core::MarkdownFormBlock::Row {
                gap,
                stack_below,
                align,
                valign,
                dir,
                cols,
            } => bashmenu_core::MarkdownFormBlock::Row {
                gap,
                stack_below,
                align,
                valign,
                dir,
                cols: cols
                    .into_iter()
                    .map(|col| bashmenu_core::ColumnBlock {
                        width: col.width,
                        align: col.align,
                        valign: col.valign,
                        children: col
                            .children
                            .into_iter()
                            .map(|c| interpolate_form_block(c, safe_ctx, doc_vars))
                            .collect(),
                    })
                    .collect(),
            },
        }
    }
    let interpolated_pages: Vec<Vec<bashmenu_core::MarkdownFormBlock>> = doc
        .pages
        .into_iter()
        .map(|page| {
            page.into_iter()
                .map(|b| interpolate_form_block(b, safe_ctx, &doc_vars))
                .collect()
        })
        .collect();
    let interpolated_meta: Vec<bashmenu_core::PageMeta> = doc
        .page_meta
        .into_iter()
        .map(|mut m| {
            if let Some(ref title) = m.title {
                if title.contains('{') {
                    m.title = Some(expand_static(title));
                }
            }
            m
        })
        .collect();
    let modal = bashmenu_tui::InteractiveMarkdownModal::from_pages(form_title, interpolated_pages)
        .with_page_meta(interpolated_meta)
        .with_doc_vars(doc_vars)
        .with_dimensions(fm.width, fm.height);
    (modal, doc.reserved_scripts)
}

/// Drains any unexecuted `{run:...}` directives on `modal`'s current page before
/// presenting the modal to the user. Spawns the next pending script if one exists,
/// or activates `ActiveModal::InteractiveForm` once all page-load runs finish.
#[allow(clippy::too_many_arguments)]
fn activate_or_run_form_page(
    mut modal: Box<bashmenu_tui::InteractiveMarkdownModal>,
    reserved_scripts: std::collections::HashMap<String, bashmenu_core::ScriptBlock>,
    frontmatter: bashmenu_core::MarkdownFrontmatter,
    fallback_title: String,
    mut pending_runs: std::collections::VecDeque<(String, Option<String>)>,
    active_modal: &mut ActiveModal,
    active_interactive_md: &mut Option<ui_rpc::InteractiveMdSession>,
    suspended_interactive_form: &mut Option<SuspendedInteractiveForm>,
    toast_rack: &mut ToastRack,
) {
    for item in modal.take_pending_runs() {
        pending_runs.push_back(item);
    }

    while let Some((block_id, raw_args)) = pending_runs.pop_front() {
        if let Some(script) = reserved_scripts.get(&block_id).cloned() {
            let vars = modal.committed_vars.clone();
            let expanded_args = bashmenu_core::expand_script_args_with_doc_vars(
                raw_args.as_deref(),
                &vars,
                &modal.doc_vars,
            );
            match ui_rpc::spawn_reserved_script_block(
                script,
                frontmatter.clone(),
                fallback_title.clone(),
                ui_rpc::current_bashmenu_exe(),
                vars,
                expanded_args,
            ) {
                Ok(session) => {
                    *active_interactive_md = Some(session);
                    *suspended_interactive_form = Some(SuspendedInteractiveForm {
                        modal,
                        reserved_scripts,
                        frontmatter,
                        fallback_title,
                        post_nav: PostScriptNav::StayOnPage,
                        running_block_id: Some(block_id),
                        is_auto_run: true,
                        pending_runs,
                    });
                    return;
                }
                Err(err) => {
                    let msg = format!("Error: Exit Code 1 - {err}");
                    push_error_toast(toast_rack, "Interactive Markdown", msg.clone(), 6.0);
                    modal.push_error_banner(msg);
                }
            }
        } else {
            let msg = format!("Error: Exit Code 127 - Unknown run block '{block_id}'");
            push_error_toast(toast_rack, "Interactive Markdown", msg.clone(), 6.0);
            modal.push_error_banner(msg);
        }
    }

    *active_modal = ActiveModal::InteractiveForm {
        modal,
        reserved_scripts,
        frontmatter,
        fallback_title,
    };
}

/// Active popup modal dialog currently being presented in the main menu loop.
enum ActiveModal {
    /// No modal active; main menu receives keyboard and mouse input.
    None,
    /// Contextual help overlay dialog.
    Help(HelpModal),
    /// Interactive theme selection dialog.
    ThemePicker(ThemePickerModal),
    /// Interactive HTML layout selection dialog.
    LayoutPicker(RadioModal),
    /// Interactive HTML note layout template picker modal (`{note_layout_picker}`)
    NoteLayoutPicker(RadioModal),
    /// Interactive Linux TTY mouse & touchpad settings modal (`{mouse_settings}`)
    MouseConfig(MouseConfigModal),
    /// Built-in Standard & Programmer calculator modal (`{calculator}` / `--calc`)
    Calculator(CalculatorModal),
    /// Built-in Clock / Stopwatch / Countdown Timer modal (`{clock}` / `--clock`)
    Clock(ClockModal),
    /// Single-line generic text input modal.
    Input(InputModal),
    /// Notebook note viewer modal with interactive markdown checklist support.
    NoteViewer(NoteViewerModal),
    /// Notebook note text editor modal.
    NoteEditor(NoteEditorModal),
    /// Markdown syntax reference overlay opened from the note editor.
    NoteMarkdownRef {
        /// Suspended note editor state restored when the reference closes.
        editor: Box<NoteEditorModal>,
        /// Markdown reference help modal.
        help: HelpModal,
    },
    /// Input prompt modal for creating a new note title.
    NewNoteTitle(String, InputModal),
    /// Input prompt modal for creating a new notebook (root) or subfolder.
    NewNotebookFolder {
        parent_dir: String,
        is_root: bool,
        modal: InputModal,
    },
    /// Input prompt modal for renaming an existing note title.
    RenameNoteTitle(String, String, InputModal),
    /// Input prompt modal for renaming a notebook or subfolder.
    RenameNotebookFolder {
        parent_dir: String,
        folder_path: String,
        old_title: String,
        is_root: bool,
        modal: InputModal,
    },
    /// Confirmation dialog for deleting an existing note.
    ConfirmDeleteNote(String, String, ConfirmModal),
    /// Confirmation dialog for deleting a notebook or subfolder.
    ConfirmDeleteNotebookFolder {
        parent_dir: String,
        folder_path: String,
        is_root: bool,
        modal: ConfirmModal,
    },
    /// Confirmation dialog before executing a menu item action.
    ConfirmItem(Box<bashmenu_core::MenuItem>, ConfirmModal),
    /// Confirmation dialog for modular code block injection/removal.
    ConfirmInjectBlock {
        /// Confirmation dialog modal widget.
        modal: ConfirmModal,
        /// Absolute destination path of the target profile or script.
        target_path: PathBuf,
        /// Formatted code block with delimiters to inject.
        block_to_inject: String,
        /// Start delimiter string.
        start_marker: String,
        /// End delimiter string.
        end_marker: String,
        /// Unique block identifier.
        block_id: String,
        /// Whether the code block is already present in target file.
        block_present: bool,
    },
    /// Informational message popup dialog.
    Message(MessageModal),
    /// Interactive `{message:"..."}` popup dialog with optional remaining item continuation.
    ItemMessage(Box<bashmenu_core::MenuItem>, MessageModal),
    /// Live UI-RPC `{param:...}` input modal triggered by an interactive Markdown script.
    RpcParam(
        std::sync::mpsc::Sender<bashmenu_core::UiRpcResponse>,
        InputModal,
    ),
    /// Live UI-RPC `{message:...}` popup modal triggered by an interactive Markdown script.
    RpcMessage(
        std::sync::mpsc::Sender<bashmenu_core::UiRpcResponse>,
        MessageModal,
    ),
    /// Interactive Markdown form modal with embedded `{input:...}` and `{button:...}` widgets.
    InteractiveForm {
        modal: Box<bashmenu_tui::InteractiveMarkdownModal>,
        reserved_scripts: std::collections::HashMap<String, bashmenu_core::ScriptBlock>,
        frontmatter: bashmenu_core::MarkdownFrontmatter,
        fallback_title: String,
    },
    /// Toggle setting value selection dialog.
    Toggle(String, ToggleModal),
    /// Config value text input dialog.
    ConfigInput(String, InputModal),
    /// Parameter input dialog for parameterized menu command execution.
    ParamInput(Box<bashmenu_core::MenuItem>, InputModal),
    /// Radio setting choice selection dialog.
    Radio(String, RadioModal),
    /// File or directory browser modal for items requiring path selection.
    ItemFilePicker(Box<bashmenu_core::MenuItem>, bool, FilePickerModal),
    /// Save-As file browser for exporting the entire configuration to a `.zip` bundle.
    ExportConfigPicker(FilePickerModal),
    /// File browser for selecting a configuration `.zip` bundle to import.
    ImportConfigPicker(FilePickerModal),
    /// File browser for selecting a custom `.ttf`/`.otf` Nerd Font for `/dev/fb0`.
    FramebufferFontPicker(FilePickerModal),
    /// Overwrite warning confirmation before importing a configuration `.zip` bundle.
    ConfirmImportConfig(PathBuf, ConfirmModal),
    /// Live process streaming output modal.
    StreamOutput(StreamOutputModal),
    /// Concurrent editing conflict resolution modal.
    NoteConflict(NoteConflictModal),
    /// Modular Date Picker modal (`None` = standalone CLI, `Some(item)` = `.mnu` macro).
    DatePicker(Option<Box<bashmenu_core::MenuItem>>, DatePickerModal),
    /// Modular Time Picker modal (`None` = standalone CLI, `Some(item)` = `.mnu` macro).
    TimePicker(Option<Box<bashmenu_core::MenuItem>>, TimePickerModal),
    /// Modular Date & Time Picker modal (`None` = standalone CLI, `Some(item)` = `.mnu` macro).
    DateTimePicker(Option<Box<bashmenu_core::MenuItem>>, DateTimePickerModal),
}

impl ActiveModal {
    /// Calculates the outer frame rectangle for this modal if one is active.
    fn dialog_rect(&self, area: ratatui::layout::Rect) -> Option<ratatui::layout::Rect> {
        let (w, h) = match self {
            ActiveModal::None => return None,
            ActiveModal::Help(m) => m.dialog_dimensions(area),
            ActiveModal::ThemePicker(m) => m.dialog_dimensions(area),
            ActiveModal::LayoutPicker(m) | ActiveModal::NoteLayoutPicker(m) => {
                m.dialog_dimensions(area)
            }
            ActiveModal::MouseConfig(m) => return Some(m.dialog_rect(area)),
            ActiveModal::Calculator(m) => return Some(m.dialog_rect(area)),
            ActiveModal::Clock(m) => return Some(m.dialog_rect(area)),
            ActiveModal::DatePicker(_, m) => return Some(m.dialog_rect(area)),
            ActiveModal::TimePicker(_, m) => return Some(m.dialog_rect(area)),
            ActiveModal::DateTimePicker(_, m) => return Some(m.dialog_rect(area)),
            ActiveModal::Input(m)
            | ActiveModal::NewNoteTitle(_, m)
            | ActiveModal::NewNotebookFolder { modal: m, .. }
            | ActiveModal::RenameNoteTitle(_, _, m)
            | ActiveModal::RenameNotebookFolder { modal: m, .. }
            | ActiveModal::ConfigInput(_, m)
            | ActiveModal::ParamInput(_, m)
            | ActiveModal::RpcParam(_, m) => m.dialog_dimensions(area),
            ActiveModal::NoteViewer(m) => m.dialog_dimensions(area),
            ActiveModal::NoteEditor(m) => m.dialog_dimensions(area),
            ActiveModal::NoteMarkdownRef { help, .. } => help.dialog_dimensions(area),
            ActiveModal::ConfirmDeleteNote(_, _, m)
            | ActiveModal::ConfirmDeleteNotebookFolder { modal: m, .. }
            | ActiveModal::ConfirmItem(_, m)
            | ActiveModal::ConfirmImportConfig(_, m)
            | ActiveModal::ConfirmInjectBlock { modal: m, .. } => m.dialog_dimensions(area),
            ActiveModal::Message(m)
            | ActiveModal::ItemMessage(_, m)
            | ActiveModal::RpcMessage(_, m) => m.dialog_dimensions(area),
            ActiveModal::InteractiveForm { modal: m, .. } => {
                if m.is_fullscreen() {
                    return Some(area);
                }
                m.dialog_dimensions(area)
            }
            ActiveModal::Toggle(_, m) => m.dialog_dimensions(area),
            ActiveModal::Radio(_, m) => m.dialog_dimensions(area),
            ActiveModal::ItemFilePicker(_, _, m)
            | ActiveModal::ExportConfigPicker(m)
            | ActiveModal::ImportConfigPicker(m)
            | ActiveModal::FramebufferFontPicker(m) => m.dialog_dimensions(area),
            ActiveModal::StreamOutput(m) => m.dialog_dimensions(area),
            ActiveModal::NoteConflict(m) => m.dialog_dimensions(area),
        };
        Some(bashmenu_tui::compute_modal_rect(area, w, h))
    }
}

/// Resolves the effective HTML layout name with precedence:
/// user `settings.layout` (when non-empty) > active `theme.layout` > `None`
/// (which falls back to the built-in `"menu"` layout).
/// Resolves and applies the effective menu display flags (`display_indicators`,
/// `display_icons`, `display_shortcuts`) from user settings with theme fallback.
fn apply_menu_display_flags(
    menu_view: &mut MenuView,
    config: &BashMenuConfig,
    theme: Option<&bashmenu_core::Theme>,
) {
    let show_ind = config
        .settings
        .display_indicators
        .unwrap_or_default()
        .resolve(theme.and_then(|t| t.display_indicators), true);
    let show_icon = config
        .settings
        .display_icons
        .unwrap_or_default()
        .resolve(theme.and_then(|t| t.display_icons), true);
    let show_sc = config
        .settings
        .display_shortcuts
        .unwrap_or_default()
        .resolve(theme.and_then(|t| t.display_shortcuts), true);
    let show_div = config
        .settings
        .display_dividers
        .unwrap_or_default()
        .resolve(theme.and_then(|t| t.display_dividers), true);
    menu_view.set_show_indicator(show_ind);
    menu_view.set_show_icon(show_icon);
    menu_view.set_show_shortcuts(show_sc);
    menu_view.set_show_dividers(show_div);
}

fn resolve_layout_name<'a>(
    cfg: &'a BashMenuConfig,
    theme: Option<&'a bashmenu_core::Theme>,
) -> Option<&'a str> {
    cfg.settings
        .layout
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            theme
                .and_then(|t| t.layout.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
}

/// Resolves the effective HTML note layout template name using precedence:
/// user `settings.note_layout` (when non-empty) > active `theme.note_layout` > `None`
/// (which falls back to the built-in `"note-layout"` template).
fn resolve_note_layout_name<'a>(
    cfg: &'a BashMenuConfig,
    theme: Option<&'a bashmenu_core::Theme>,
) -> Option<&'a str> {
    cfg.settings
        .note_layout
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            theme
                .and_then(|t| t.note_layout.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
}

/// Resolves a configuration or asset file path, choosing between local
/// directory or `~/.config/bashmenu/`.
fn resolve_file_path(target: &Path, local: bool) -> PathBuf {
    bashmenu_core::resolve_path_with_local(target, local)
}

/// Discovers the path to companion tools (`menuedit`, `themeedit`, `bashedit`,
/// `bmpager`) across the executable directory and `~/.local/bin`.
fn locate_tool(name: &str) -> PathBuf {
    bashmenu_core::locate_companion_tool(name)
}

/// Builds the localized `clap::Command` for `bashmenu`.
fn build_cli_command() -> clap::Command {
    use clap::CommandFactory;
    Cli::command()
        .about(t!("cli.bashmenu.about"))
        .help_template(t!("cli.help_template"))
        .disable_help_flag(true)
        .disable_version_flag(true)
        .mut_arg("menu", |a| a.help(t!("cli.bashmenu.menu")))
        .mut_arg("config", |a| a.help(t!("cli.bashmenu.config")))
        .mut_arg("theme", |a| a.help(t!("cli.bashmenu.theme")))
        .mut_arg("shortcuts", |a| a.help(t!("cli.bashmenu.shortcuts")))
        .mut_arg("local", |a| a.help(t!("cli.bashmenu.local")))
        .mut_arg("repo", |a| a.help(t!("cli.bashmenu.repo")))
        .mut_arg("no_config", |a| a.help(t!("cli.bashmenu.no_config")))
        .mut_arg("image", |a| a.help(t!("cli.bashmenu.image")))
        .mut_arg("locale", |a| a.help(t!("cli.bashmenu.locale")))
        .mut_arg("imarkdown", |a| a.help(t!("cli.bashmenu.imarkdown")))
        .mut_arg("imh", |a| a.help(t!("cli.bashmenu.imh")))
        .mut_arg("allow_commands", |a| {
            a.help(t!("cli.bashmenu.allow_commands"))
        })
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

/// Main application entrypoint for `bashmenu`.
fn main() -> Result<()> {
    // 0. Fast-path UI-RPC client mode (invoked by interactive Markdown scripts)
    let raw_args: Vec<String> = std::env::args().collect();
    if let Some(code) = ui_rpc::maybe_run_ui_rpc_client(&raw_args) {
        std::process::exit(code);
    }

    bashmenu_core::preinit_locale_from_args(true);
    let matches = build_cli_command().get_matches();
    let mut cli =
        <Cli as clap::FromArgMatches>::from_arg_matches(&matches).unwrap_or_else(|e| e.exit());
    if cli.imarkdown.is_none() {
        cli.imarkdown = cli.imh.take();
    }

    let repo_dir = if cli.repo {
        let home = std::env::var("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("/"));
        let user_cfg_dir = bashmenu_core::get_user_config_dir();
        Some(bashmenu_core::resolve_dev_dir(&home, &user_cfg_dir))
    } else {
        None
    };

    if let Some(ref rdir) = repo_dir {
        bashmenu_core::set_runtime_path_mode(bashmenu_core::RuntimePathMode::Repo {
            dev_dir: rdir.clone(),
        });
        std::env::set_var("BASHMENU_REPO_DIR", rdir);
        std::env::remove_var("BASHMENU_LOCAL_DIR");
        std::env::remove_var("BASHMENU_NO_CONFIG_DIR");
    } else if cli.local {
        let local_cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        bashmenu_core::set_runtime_path_mode(bashmenu_core::RuntimePathMode::Local {
            config_dir: local_cwd.clone(),
        });
        std::env::set_var("BASHMENU_LOCAL_DIR", &local_cwd);
        std::env::remove_var("BASHMENU_REPO_DIR");
        std::env::remove_var("BASHMENU_NO_CONFIG_DIR");
    } else if cli.no_config {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        bashmenu_core::set_runtime_path_mode(bashmenu_core::RuntimePathMode::NoConfig {
            cwd: cwd.clone(),
        });
        std::env::set_var("BASHMENU_NO_CONFIG_DIR", &cwd);
        std::env::remove_var("BASHMENU_REPO_DIR");
        std::env::remove_var("BASHMENU_LOCAL_DIR");
    } else {
        bashmenu_core::set_runtime_path_mode(bashmenu_core::RuntimePathMode::Standard);
        std::env::remove_var("BASHMENU_REPO_DIR");
        std::env::remove_var("BASHMENU_LOCAL_DIR");
        std::env::remove_var("BASHMENU_NO_CONFIG_DIR");
    }

    bashmenu_core::init_no_save_mode(cli.no_save);

    // Handle headless --update CLI self-updater before launching TUI
    if cli.update {
        return run_self_update(&cli);
    }

    // Handle headless --sync-init / --sync / --sync-status before launching TUI
    if cli.sync_init.is_some() || cli.sync || cli.sync_status {
        let target_cfg_dir = if let Some(ref rdir) = repo_dir {
            rdir.join("defaults")
        } else if cli.local {
            std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
        } else if cli.no_config {
            eprintln!("Error: sync commands cannot be used with --no-config.");
            std::process::exit(1);
        } else {
            bashmenu_core::get_user_config_dir()
        };

        let res = if let Some(ref url) = cli.sync_init {
            sync_cli::run_sync_init(
                &target_cfg_dir,
                url,
                cli.sync_code.as_deref(),
                cli.device_name.as_deref(),
                cli.yes,
            )
        } else {
            sync_cli::run_sync(&target_cfg_dir, cli.sync_status)
        };
        if let Err(e) = res {
            eprintln!("Sync failed: {e}");
            std::process::exit(1);
        }
        return Ok(());
    }

    // Handle headless --export / --import CLI operations before launching TUI
    if cli.export.is_some() || cli.import.is_some() {
        let target_cfg_dir = if let Some(ref rdir) = repo_dir {
            rdir.join("defaults")
        } else if cli.local {
            std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
        } else if cli.no_config {
            eprintln!("Error: --export and --import cannot be used with --no-config.");
            std::process::exit(1);
        } else {
            bashmenu_core::get_user_config_dir()
        };

        if let Some(ref dest_raw) = cli.export {
            let mut dest = dest_raw.clone();
            if dest.extension().is_none() {
                dest.set_extension("zip");
            }
            match bashmenu_core::export_config_bundle(&target_cfg_dir, &dest) {
                Ok(report) => {
                    println!(
                        "Exported {} file(s) from {} to {}",
                        report.file_count,
                        target_cfg_dir.display(),
                        report.archive_path.display()
                    );
                    return Ok(());
                }
                Err(e) => {
                    eprintln!("Export failed: {e}");
                    std::process::exit(1);
                }
            }
        }

        if let Some(ref src) = cli.import {
            let count = match bashmenu_core::inspect_config_bundle(src) {
                Ok(n) => n,
                Err(e) => {
                    eprintln!("Import failed: {e}");
                    std::process::exit(1);
                }
            };
            if !cli.yes {
                use std::io::Write;
                eprint!(
                    "WARNING: Continuing will overwrite all existing settings and files in {} ({} file(s) in archive). Continue? [y/N]: ",
                    target_cfg_dir.display(),
                    count
                );
                let _ = std::io::stderr().flush();
                let mut answer = String::new();
                if std::io::stdin().read_line(&mut answer).is_err() {
                    eprintln!("Import cancelled.");
                    std::process::exit(1);
                }
                let trimmed = answer.trim().to_ascii_lowercase();
                if trimmed != "y" && trimmed != "yes" {
                    println!("Import cancelled.");
                    return Ok(());
                }
            }
            match bashmenu_core::import_config_bundle(src, &target_cfg_dir) {
                Ok(report) => {
                    println!(
                        "Imported {} file(s) from {} into {}",
                        report.file_count,
                        report.archive_path.display(),
                        target_cfg_dir.display()
                    );
                    return Ok(());
                }
                Err(e) => {
                    eprintln!("Import failed: {e}");
                    std::process::exit(1);
                }
            }
        }
    }

    // 2. Load Configuration and Menus (strictly from the active mode — zero fallbacks)
    let config_path = if cli.no_config {
        PathBuf::new()
    } else if let Some(ref cp) = cli.config {
        resolve_file_path(cp, cli.local)
    } else if let Some(ref rdir) = repo_dir {
        rdir.join("defaults/bashmenu.yml")
    } else if cli.local {
        PathBuf::from("./bashmenu.yml")
    } else {
        bashmenu_core::get_user_config_dir().join("bashmenu.yml")
    };
    let mut startup_config_err: Option<String> = None;
    let mut config = if cli.no_config {
        BashMenuConfig::default()
    } else if config_path.exists() {
        match load_config(&config_path) {
            Ok(c) => c,
            Err(e) => {
                startup_config_err =
                    Some(format!("Failed to parse {}: {}", config_path.display(), e));
                BashMenuConfig::default()
            }
        }
    } else {
        BashMenuConfig::default()
    };

    bashmenu_core::init_locale_from_env(cli.locale.as_deref(), config.settings.locale.as_deref());

    if let Some(t) = cli.theme {
        config.theme = t;
    }

    // Fast-path standalone `--spinner` mode (avoids loading menus/shortcuts and
    // avoids installing the TUI stdout panic hook before headless execution).
    if let Some(ref label) = cli.spinner {
        let spinner_themes = if cli.no_config || cli.spinner_style.is_some() {
            Default::default()
        } else {
            let tpath = if let Some(ref rdir) = repo_dir {
                rdir.join("defaults/bashmenu.themes")
            } else if cli.local {
                PathBuf::from("./bashmenu.themes")
            } else {
                bashmenu_core::get_user_config_dir().join("bashmenu.themes")
            };
            if tpath.exists() {
                load_themes(&tpath).unwrap_or_default()
            } else {
                Default::default()
            }
        };
        let code = run_standalone_spinner(
            label,
            cli.spinner_style.as_deref(),
            cli.spinner_success.as_deref(),
            cli.spinner_fail.as_deref(),
            &cli.spinner_cmd,
            &config,
            &spinner_themes,
        );
        std::process::exit(code);
    }

    // 1. Terminal Panic Recovery Hook Invariant (installed before any TUI / raw mode)
    install_panic_hook();

    let menu_path = if cli.no_config && cli.menu.is_none() {
        PathBuf::new()
    } else if let Some(ref mp) = cli.menu {
        resolve_file_path(mp, cli.local)
    } else if let Some(ref rdir) = repo_dir {
        rdir.join("defaults/bashmenu.mnu")
    } else if cli.local {
        PathBuf::from("./bashmenu.mnu")
    } else {
        bashmenu_core::get_user_config_dir().join("bashmenu.mnu")
    };
    let menu = if cli.no_config && cli.menu.is_none() {
        MenuSchema::default()
    } else if menu_path.exists() {
        load_menu(&menu_path).unwrap_or_default()
    } else {
        MenuSchema::default()
    };

    let shortcuts_path = if cli.no_config && cli.shortcuts.is_none() {
        PathBuf::new()
    } else if let Some(ref sp) = cli.shortcuts {
        resolve_file_path(sp, cli.local)
    } else if let Some(ref rdir) = repo_dir {
        rdir.join("defaults/shortcuts.yml")
    } else {
        resolve_shortcuts_path(cli.local)
    };
    let shortcuts_cfg = if cli.no_config && cli.shortcuts.is_none() {
        ShortcutsConfig::default()
    } else if shortcuts_path.exists() {
        load_shortcuts(&shortcuts_path).unwrap_or_default()
    } else {
        ShortcutsConfig::default()
    };
    let mut shortcut_dispatcher = ShortcutDispatcher::new(shortcuts_cfg.clone());

    // 3. Load Themes
    let themes_path = if cli.no_config {
        PathBuf::new()
    } else if let Some(ref rdir) = repo_dir {
        rdir.join("defaults/bashmenu.themes")
    } else if cli.local {
        PathBuf::from("./bashmenu.themes")
    } else {
        bashmenu_core::get_user_config_dir().join("bashmenu.themes")
    };
    let mut themes = if cli.no_config {
        Default::default()
    } else if themes_path.exists() {
        load_themes(&themes_path).unwrap_or_default()
    } else {
        Default::default()
    };

    let cheat_path = if cli.no_config {
        PathBuf::new()
    } else if let Some(ref rdir) = repo_dir {
        rdir.join("defaults/cheat.yml")
    } else if cli.local {
        PathBuf::from("./cheat.yml")
    } else {
        bashmenu_core::get_user_config_dir().join("cheat.yml")
    };

    // Direct Linux Framebuffer (/dev/fb0) detection, desktop terminal guard, & setup
    let fb_mode = config.settings.framebuffer.as_deref().unwrap_or("auto");
    let on_linux_console = bashmenu_tui::is_linux_console();
    let in_desktop_term = bashmenu_tui::is_desktop_terminal();
    let force_fb = std::env::var("BASHMENU_FORCE_FB").as_deref() == Ok("1")
        || (fb_mode == "true" && !in_desktop_term);
    let use_fb_image_mode = cli.image || fb_mode == "image";
    let want_fb =
        fb_mode != "false" && is_framebuffer_available() && (force_fb || on_linux_console);

    let mut fb_perm_denied = false;
    let mut fb_device = if want_fb {
        if let Some(fb) = FramebufferDevice::open() {
            Some(fb)
        } else if bashmenu_tui::is_framebuffer_permission_denied() {
            if bashmenu_tui::ensure_framebuffer_access_interactive() {
                FramebufferDevice::open()
            } else {
                fb_perm_denied = true;
                None
            }
        } else {
            None
        }
    } else {
        None
    };

    if (fb_device.is_some() || cli.image) && std::env::var("BASHMENU_COLOR_TIER").is_err() {
        std::env::set_var("BASHMENU_COLOR_TIER", "truecolor");
    }

    if let Some(ref mut fb) = fb_device {
        fb.set_font(config.settings.framebuffer_font.as_deref());
    }

    bashmenu_tui::tty_mouse::apply_config(TtyMouseConfig {
        enabled: config.settings.tty_mouse_enabled.unwrap_or(true),
        touchpad_enabled: config.settings.tty_touchpad_enabled.unwrap_or(true),
        speed: config.settings.tty_mouse_speed.unwrap_or(1.0),
        natural_scroll: config.settings.tty_mouse_natural_scroll.unwrap_or(false),
    });

    let mut use_nerd = effective_use_nerd_fonts(
        &config,
        on_linux_console,
        fb_device.is_some(),
        fb_device.as_ref().is_some_and(|fb| fb.has_nerd_font()),
    );
    let (mut active_theme_name, active_theme) = resolve_configured_theme(&themes, &config.theme);
    let (mut styles, mut modal_styles, mut toast_styles) =
        resolve_bashmenu_styles(active_theme, use_nerd, config.settings.toast_timeout);

    let active_color_mode = match styles.tier {
        ColorTier::Color8 => "3-bit (8 color)",
        ColorTier::Color16 => "16 color",
        ColorTier::Color256 => "256 color",
        ColorTier::TrueColor => "truecolor",
    };
    let active_tty_mode = if fb_device.is_some() || on_linux_console {
        "virtual console (tty)".to_string()
    } else {
        bashmenu_core::detect_tty_mode()
    };

    // 4. Macro Context & Status Gutter
    let active_config_dir = if let Some(ref rdir) = repo_dir {
        rdir.join("defaults")
    } else if cli.local {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
    } else {
        bashmenu_core::get_user_config_dir()
    };

    let resolve_layout = |cfg: &BashMenuConfig, theme: Option<&bashmenu_core::Theme>| {
        if cli.no_config {
            return (bashmenu_tui::load_default_menu_layout(), None);
        }
        let layout_name = resolve_layout_name(cfg, theme);
        // Strict mode isolation:
        // - Normal mode: ~/.config/bashmenu/layouts/
        // - --repo mode: <repo>/defaults/layouts/
        // - --local mode: <cwd>/layouts/ (falls back to compiled-in default if absent)
        bashmenu_tui::load_named_menu_layout(layout_name, Some(active_config_dir.as_path()), None)
    };
    let (initial_layout, initial_layout_warn) = resolve_layout(&config, active_theme);
    let mut active_layout_name = initial_layout.name.clone();

    let resolve_note_layout = |cfg: &BashMenuConfig, theme: Option<&bashmenu_core::Theme>| {
        if cli.no_config {
            return (bashmenu_tui::load_default_note_layout(), None);
        }
        let note_layout_name = resolve_note_layout_name(cfg, theme);
        bashmenu_tui::load_named_note_layout(
            note_layout_name,
            Some(active_config_dir.as_path()),
            None,
        )
    };
    let (mut active_note_layout, _initial_note_layout_warn) =
        resolve_note_layout(&config, active_theme);
    let mut active_note_layout_name = active_note_layout.name.clone();
    bashmenu_tui::init_active_modal_layouts(Some(&config.settings), active_theme);

    macro_rules! make_macro_ctx {
        ($cfg:expr) => {{
            let mut ctx = MacroContext::new($cfg)
                .with_config_dir(active_config_dir.clone())
                .with_repo_mode(cli.repo)
                .with_local_mode(cli.local)
                .with_paths(
                    config_path.clone(),
                    menu_path.clone(),
                    themes_path.clone(),
                    shortcuts_path.clone(),
                    cheat_path.clone(),
                )
                .with_color_mode(active_color_mode)
                .with_tty_mode(active_tty_mode.clone())
                .with_layout(active_layout_name.clone())
                .with_note_layout(active_note_layout_name.clone())
                .with_use_nerd_fonts(use_nerd);
            if let Some(ref rdir) = repo_dir {
                ctx = ctx.with_dev_dir(rdir.clone());
            }
            ctx
        }};
    }
    let status_gutter = {
        let initial_ctx = make_macro_ctx!(&config);
        config
            .resolve_status_gutter(active_theme)
            .map(|tmpl| interpolate_placeholders(tmpl, &initial_ctx))
            .unwrap_or_default()
    };

    let standalone_picker = cli.date_picker || cli.time_picker || cli.datetime_picker;
    let standalone_imarkdown = cli.imarkdown.is_some();

    // 5. Initialize Plugin Engine (driven by HTML <object type="plugin" /> fragments; settings.plugins is ignored)
    let (plugin_tx, plugin_rx) = mpsc::channel();
    let plugin_engine = PluginEngine::new().with_sender(plugin_tx);
    if !standalone_picker && !standalone_imarkdown {
        plugin_engine.trigger_html_plugins(
            &config,
            &make_macro_ctx!(&config),
            &initial_layout.plugin_commands(Some(&styles.widget_plugins)),
            false,
        );
    }

    // 6. Initialize Terminal Guard (use /dev/tty or stderr in standalone picker mode so stdout stays clean)
    if let Some(ref mut fb) = fb_device {
        fb.set_image_mode(use_fb_image_mode);
    }

    let mut guard = if standalone_picker {
        TerminalGuard::init_on_tty_with_framebuffer(fb_device)?
    } else {
        TerminalGuard::init_with_framebuffer(fb_device)?
    };
    let mut cached_base_gutter = status_gutter.clone();
    let mut menu_view = MenuView::new(menu, styles.clone(), use_nerd, status_gutter)
        .with_layout(initial_layout)
        .with_config(config.clone())
        .with_shortcuts(shortcuts_cfg.shortcuts.clone())
        .with_leader_key(shortcuts_cfg.leader_key.clone())
        .with_allow_command_macros(!cli.local);
    let root_menu_canonical = std::fs::canonicalize(&menu_path)
        .unwrap_or_else(|_| menu_path.clone())
        .to_string_lossy()
        .to_string();
    menu_view.set_root_source_file(root_menu_canonical);
    let initial_wallpaper = config.resolve_wallpaper(active_theme);
    menu_view.set_wallpaper(initial_wallpaper.clone());
    apply_menu_display_flags(&mut menu_view, &config, active_theme);
    let mut clock_runtime = ClockRuntimeState::default();
    let mut last_clock_second: u32 = 99;
    let mut standalone_picker_output: Option<String> = None;
    let mut standalone_picker_cancelled = false;
    let first_weekday = if cli.picker_monday_first {
        FirstWeekday::Monday
    } else {
        FirstWeekday::Sunday
    };
    let mut active_modal = if cli.calc {
        ActiveModal::Calculator(
            CalculatorModal::new(t!("calculator.title")).with_footer(t!("calculator.footer")),
        )
    } else if cli.clock {
        ActiveModal::Clock(
            ClockModal::new(t!("clock.title"), std::mem::take(&mut clock_runtime))
                .with_footer(t!("clock.footer")),
        )
    } else if cli.date_picker {
        ActiveModal::DatePicker(
            None,
            DatePickerModal::new("Select Date")
                .with_first_weekday(first_weekday)
                .with_adjacent_days(!cli.picker_no_adjacent_days),
        )
    } else if cli.time_picker {
        ActiveModal::TimePicker(
            None,
            TimePickerModal::new("Select Time")
                .with_24h(cli.picker_24h)
                .with_seconds(cli.picker_seconds),
        )
    } else if cli.datetime_picker {
        ActiveModal::DateTimePicker(
            None,
            DateTimePickerModal::new("Select Date & Time")
                .with_first_weekday(first_weekday)
                .with_adjacent_days(!cli.picker_no_adjacent_days)
                .with_24h(cli.picker_24h)
                .with_seconds(cli.picker_seconds),
        )
    } else {
        ActiveModal::None
    };
    let mut active_interactive_md: Option<ui_rpc::InteractiveMdSession> = None;
    let mut active_interactive_allow_commands = false;
    let mut suspended_interactive_form: Option<SuspendedInteractiveForm> = None;
    let mut imh_in_place_run = ImhInPlaceRunMode::None;
    let mut last_imh_auto_refresh: Option<Instant> = None;
    let mut pending_action: Option<MenuAction> = None;
    let mut last_plugin_check = Instant::now();
    let mut last_marquee_tick = Instant::now();
    let mut last_spinner_tick = Instant::now();
    let mut last_interaction = Instant::now();
    let mut toast_rack = ToastRack::new();
    let allow_bg_sync = !bashmenu_core::is_no_save_mode()
        && !cli.no_config
        && !cli.repo
        && !standalone_picker
        && !standalone_imarkdown
        && !cli.calc
        && !cli.clock;
    let mut sync_manager =
        sync_cli::BackgroundSyncManager::new(active_config_dir.clone(), allow_bg_sync);
    menu_view.set_sync_badge(sync_manager.badge_text(use_nerd));
    if let Some(sync_err_toast) = sync_manager.take_config_error_toast() {
        toast_rack.add(sync_err_toast);
    }
    if let Some(err_msg) = startup_config_err {
        let title = t!("bashmenu.toast_config_syntax_title");
        let msg = t!("bashmenu.toast_config_syntax_msg", err => &err_msg);
        push_error_toast(&mut toast_rack, &title, msg, 8.0);
    }
    if let Some(warn_msg) = initial_layout_warn {
        push_error_toast(&mut toast_rack, "Layout", warn_msg, 6.0);
    }

    if let Some(fb) = guard.framebuffer_mut() {
        fb.set_image_mode(use_fb_image_mode);
        if use_fb_image_mode {
            fb.set_wallpaper(initial_wallpaper.as_ref(), styles.background);
            menu_view.set_framebuffer_image_mode(true);
        }
    } else if guard.supports_kitty_wallpaper() {
        guard.set_kitty_wallpaper(initial_wallpaper.as_ref(), styles.background);
        menu_view.set_framebuffer_image_mode(true);
    } else if fb_perm_denied {
        toast_rack.add(ToastNotification::new(
            t!("bashmenu.toast_fb_perm_msg"),
            Some(t!("bashmenu.toast_fb_perm_title")),
            6.0,
        ));
    } else if use_fb_image_mode && in_desktop_term {
        toast_rack.add(ToastNotification::new(
            t!("bashmenu.toast_fb_desktop_msg"),
            Some(t!("bashmenu.toast_fb_desktop_title")),
            4.5,
        ));
    }
    guard.set_default_bg(if cli.imarkdown.is_some() {
        ratatui::style::Color::Reset
    } else {
        styles.background
    });

    // 6b. Optional standalone `--imarkdown <FILE>` mode
    let standalone_imarkdown = cli.imarkdown.is_some();
    let mut standalone_cancelled = false;
    if let Some(ref io_path) = cli.imarkdown {
        let init_size = guard.terminal_mut().size()?;
        let mut init_ctx = make_macro_ctx!(&config);
        init_ctx.window_width = init_size.width as usize;
        init_ctx.window_height = init_size.height as usize;
        init_ctx.screen_width = init_size.width as usize;

        let raw_str = io_path.to_string_lossy();
        let resolved = if io_path.is_file() {
            io_path.clone()
        } else {
            init_ctx.resolve_info_file_path(&raw_str)
        };
        let raw_content = match fs::read_to_string(&resolved) {
            Ok(c) => c,
            Err(e) => {
                drop(guard);
                eprintln!("bashmenu: failed to read '{}': {}", resolved.display(), e);
                std::process::exit(1);
            }
        };
        let fallback_title = resolved
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Markdown")
            .to_string();
        let (mut fm, body) = bashmenu_core::parse_markdown_frontmatter_full(&raw_content);
        let allow_cmds = cli.allow_commands;
        active_interactive_allow_commands = allow_cmds;
        let safe_ctx = init_ctx.clone().with_allow_command_macros(allow_cmds);
        let caller_vars = parse_cli_imh_vars(&cli.imh_vars);

        if fm.interactive && bashmenu_core::has_unnamed_inline_scripts(body) {
            let _doc_vars =
                bashmenu_core::resolve_frontmatter_and_vars(&mut fm, body, &caller_vars, &safe_ctx);
            match ui_rpc::spawn_interactive_markdown(
                fm,
                fallback_title,
                body.to_string(),
                ui_rpc::current_bashmenu_exe(),
                std::collections::HashMap::new(),
            ) {
                Ok(session) => {
                    active_interactive_md = Some(session);
                }
                Err(err) => {
                    drop(guard);
                    eprintln!("bashmenu: interactive markdown error: {err}");
                    std::process::exit(1);
                }
            }
        } else {
            let (form_modal, mut reserved_scripts) = build_interactive_form_modal(
                body,
                &mut fm,
                &fallback_title,
                &safe_ctx,
                &caller_vars,
            );
            if !fm.interactive {
                reserved_scripts.clear();
                fm.refresh = None;
            }
            activate_or_run_form_page(
                Box::new(form_modal),
                reserved_scripts,
                fm,
                fallback_title,
                std::collections::VecDeque::new(),
                &mut active_modal,
                &mut active_interactive_md,
                &mut suspended_interactive_form,
                &mut toast_rack,
            );
        }
    }

    // 7. Interactive Event Loop
    let mut need_redraw = true;
    let mut coalesced_events: usize = 0;
    let mut pending_transition = !standalone_imarkdown && !standalone_picker;
    let mut modal_anchor: (u16, u16) = (0, 0);
    let mut pending_modal_grow = false;
    loop {
        if imh_in_place_run.is_active()
            && !matches!(active_modal, ActiveModal::InteractiveForm { .. })
            && suspended_interactive_form.is_none()
        {
            active_interactive_md = None;
            imh_in_place_run = ImhInPlaceRunMode::None;
            last_imh_auto_refresh = None;
        }
        if standalone_imarkdown
            && matches!(active_modal, ActiveModal::None)
            && active_interactive_md.is_none()
            && suspended_interactive_form.is_none()
        {
            break;
        }
        let size = guard.terminal_mut().size()?;
        let area = ratatui::layout::Rect::new(0, 0, size.width, size.height);
        let trans_speed = TransitionSpeed::parse(config.settings.transition_speed.as_deref());
        let modal_speed_str = config
            .settings
            .modal_animation_speed
            .as_deref()
            .or(config.settings.transition_speed.as_deref())
            .unwrap_or("fast");
        let modal_speed = TransitionSpeed::parse(Some(modal_speed_str));
        let modal_anim = ModalAnimation::parse(config.settings.modal_animation.as_deref());
        let modal_anim_enabled = !standalone_imarkdown
            && modal_anim != ModalAnimation::None
            && modal_speed != TransitionSpeed::Custom(0);

        // Drain plugin background updates
        let mut plugins_updated = false;
        while plugin_rx.try_recv().is_ok() {
            plugins_updated = true;
        }
        if plugins_updated {
            menu_view.set_plugin_outputs(plugin_engine.cached_snapshot());
            need_redraw = true;
        }

        // Poll background profile sync worker & timers
        let (sync_toasts, sync_badge_changed) = sync_manager.poll();
        for toast in sync_toasts {
            toast_rack.add(toast);
            need_redraw = true;
        }
        if sync_badge_changed && menu_view.set_sync_badge(sync_manager.badge_text(use_nerd)) {
            need_redraw = true;
        }
        if sync_manager.pending_reload
            && matches!(active_modal, ActiveModal::None)
            && !shortcut_dispatcher.is_leader_pending()
            && pending_action.is_none()
        {
            sync_manager.pending_reload = false;
            pending_action = Some(MenuAction::Reload);
            need_redraw = true;
        }

        // Poll active interactive Markdown runner for UI-RPC modal requests or completion
        if let Some(ref session) = active_interactive_md {
            let can_poll_rpc = matches!(active_modal, ActiveModal::None)
                || (imh_in_place_run.is_active()
                    && matches!(active_modal, ActiveModal::InteractiveForm { .. }));
            if can_poll_rpc {
                while let Ok(pending) = session.rpc_rx.try_recv() {
                    match pending.request {
                        bashmenu_core::UiRpcRequest::Param {
                            title,
                            text,
                            default_value,
                            masked,
                        } => {
                            if imh_in_place_run.is_auto_refresh() {
                                let _ = pending.reply_tx.send(bashmenu_core::UiRpcResponse {
                                    ok: false,
                                    value: String::new(),
                                    cancelled: true,
                                });
                                continue;
                            }
                            suspend_in_place_manual_action(
                                &mut imh_in_place_run,
                                &mut active_modal,
                                &mut suspended_interactive_form,
                            );
                            let mut ctx = make_macro_ctx!(&config);
                            ctx.window_width = size.width as usize;
                            ctx.window_height = size.height as usize;
                            ctx.screen_width = size.width as usize;
                            let t = if title.is_empty() {
                                String::new()
                            } else {
                                interpolate_placeholders(&title, &ctx)
                            };
                            let p = if text.is_empty() {
                                String::new()
                            } else {
                                interpolate_placeholders(&text, &ctx)
                            };
                            let d = if default_value.is_empty() {
                                String::new()
                            } else {
                                interpolate_placeholders(&default_value, &ctx)
                            };
                            active_modal = ActiveModal::RpcParam(
                                pending.reply_tx,
                                InputModal::new(t, p, &d).with_masked(masked),
                            );
                            need_redraw = true;
                            break;
                        }
                        bashmenu_core::UiRpcRequest::Message { title, text } => {
                            if imh_in_place_run.is_auto_refresh() {
                                let _ = pending.reply_tx.send(bashmenu_core::UiRpcResponse {
                                    ok: false,
                                    value: String::new(),
                                    cancelled: true,
                                });
                                continue;
                            }
                            suspend_in_place_manual_action(
                                &mut imh_in_place_run,
                                &mut active_modal,
                                &mut suspended_interactive_form,
                            );
                            let mut ctx = make_macro_ctx!(&config);
                            ctx.window_width = size.width as usize;
                            ctx.window_height = size.height as usize;
                            ctx.screen_width = size.width as usize;
                            let t = if title.is_empty() {
                                String::new()
                            } else {
                                interpolate_placeholders(&title, &ctx)
                            };
                            let body = interpolate_placeholders(&text, &ctx);
                            active_modal = ActiveModal::RpcMessage(
                                pending.reply_tx,
                                MessageModal::new(t, body),
                            );
                            need_redraw = true;
                            break;
                        }
                        bashmenu_core::UiRpcRequest::Toast {
                            text,
                            duration_secs,
                        } => {
                            let mut ctx = make_macro_ctx!(&config);
                            ctx.window_width = size.width as usize;
                            ctx.window_height = size.height as usize;
                            ctx.screen_width = size.width as usize;
                            let msg = interpolate_placeholders(&text, &ctx);
                            toast_rack.add(ToastNotification::new(
                                msg,
                                None,
                                duration_secs.unwrap_or(styles.toast_timeout),
                            ));
                            let _ = pending.reply_tx.send(bashmenu_core::UiRpcResponse {
                                ok: true,
                                value: String::new(),
                                cancelled: false,
                            });
                            need_redraw = true;
                        }
                        bashmenu_core::UiRpcRequest::Placeholder { text } => {
                            let mut ctx = make_macro_ctx!(&config);
                            ctx.window_width = size.width as usize;
                            ctx.window_height = size.height as usize;
                            ctx.screen_width = size.width as usize;
                            let expanded = interpolate_placeholders(&text, &ctx);
                            let _ = pending.reply_tx.send(bashmenu_core::UiRpcResponse {
                                ok: true,
                                value: expanded,
                                cancelled: false,
                            });
                        }
                        bashmenu_core::UiRpcRequest::SetVar { id, value } => {
                            let mut ok = false;
                            if bashmenu_core::is_valid_bash_identifier(&id) {
                                if let Some(ref mut suspended) = suspended_interactive_form {
                                    suspended.modal.set_var(id, value);
                                    ok = true;
                                } else if let ActiveModal::InteractiveForm {
                                    ref mut modal, ..
                                } = active_modal
                                {
                                    modal.set_var(id, value);
                                    ok = true;
                                }
                            }
                            let _ = pending.reply_tx.send(bashmenu_core::UiRpcResponse {
                                ok,
                                value: String::new(),
                                cancelled: false,
                            });
                            if ok {
                                need_redraw = true;
                            }
                        }
                        bashmenu_core::UiRpcRequest::ClipboardCopy { text } => {
                            if imh_in_place_run.is_auto_refresh() {
                                let _ = pending.reply_tx.send(bashmenu_core::UiRpcResponse {
                                    ok: false,
                                    value: String::new(),
                                    cancelled: true,
                                });
                                continue;
                            }
                            bashmenu_tui::set_clipboard_text(&text);
                            toast_rack.add(ToastNotification {
                                message: "Copied to clipboard".to_string(),
                                title: Some("Clipboard".to_string()),
                                severity: ToastSeverity::Information,
                                timeout_secs: 2.5,
                            });
                            let _ = pending.reply_tx.send(bashmenu_core::UiRpcResponse {
                                ok: true,
                                value: String::new(),
                                cancelled: false,
                            });
                            need_redraw = true;
                        }
                        bashmenu_core::UiRpcRequest::GotoPage { page } => {
                            if imh_in_place_run.is_auto_refresh() {
                                let _ = pending.reply_tx.send(bashmenu_core::UiRpcResponse {
                                    ok: false,
                                    value: String::new(),
                                    cancelled: true,
                                });
                                continue;
                            }
                            let ok = if let Some(ref mut suspended) = suspended_interactive_form {
                                suspended.modal.goto_page_by_id(&page)
                            } else if let ActiveModal::InteractiveForm { ref mut modal, .. } =
                                active_modal
                            {
                                modal.goto_page_by_id(&page)
                            } else {
                                false
                            };
                            let _ = pending.reply_tx.send(bashmenu_core::UiRpcResponse {
                                ok,
                                value: String::new(),
                                cancelled: false,
                            });
                            if ok {
                                need_redraw = true;
                            }
                        }
                        bashmenu_core::UiRpcRequest::SetContent { id, content } => {
                            let mut ok = false;
                            if bashmenu_core::is_valid_bash_identifier(&id) {
                                if let Some(ref mut suspended) = suspended_interactive_form {
                                    suspended.modal.set_var(id, content);
                                    ok = true;
                                } else if let ActiveModal::InteractiveForm {
                                    ref mut modal, ..
                                } = active_modal
                                {
                                    modal.set_var(id, content);
                                    ok = true;
                                }
                            }
                            let _ = pending.reply_tx.send(bashmenu_core::UiRpcResponse {
                                ok,
                                value: String::new(),
                                cancelled: false,
                            });
                            if ok {
                                need_redraw = true;
                            }
                        }
                    }
                }
            }
        }
        let finished_md = active_interactive_md
            .as_ref()
            .and_then(|s| s.done_rx.try_recv().ok());
        if let Some(done) = finished_md {
            active_interactive_md = None;
            if let Some(mut suspended) = suspended_interactive_form.take() {
                imh_in_place_run = ImhInPlaceRunMode::None;
                last_imh_auto_refresh = Some(Instant::now());
                if done.exit_code != 0
                    && (suspended.is_auto_run
                        || matches!(suspended.post_nav, PostScriptNav::StayOnPage))
                {
                    let first_err = done
                        .stderr
                        .lines()
                        .map(str::trim)
                        .find(|l| !l.is_empty())
                        .map(String::from)
                        .unwrap_or_else(|| {
                            let name = suspended.running_block_id.as_deref().unwrap_or("script");
                            format!("Block '{name}' failed")
                        });
                    let err_msg = format!("Error: Exit Code {} - {}", done.exit_code, first_err);
                    push_error_toast(
                        &mut toast_rack,
                        "Interactive Markdown",
                        err_msg.clone(),
                        6.0,
                    );
                    if suspended.is_auto_run {
                        suspended.modal.push_error_banner(err_msg);
                    }
                }

                let show_form = match suspended.post_nav {
                    PostScriptNav::StayOnPage => true,
                    PostScriptNav::AdvanceOrClose => suspended.modal.advance_page(),
                    PostScriptNav::PrevPage => {
                        suspended.modal.prev_page();
                        true
                    }
                    PostScriptNav::NextPage => {
                        suspended.modal.advance_page();
                        true
                    }
                    PostScriptNav::GoToPage(ref page_id) => {
                        if !suspended.modal.go_to_page_id(page_id) {
                            push_error_toast(
                                &mut toast_rack,
                                "Interactive Markdown",
                                format!("Unknown page '{page_id}'"),
                                5.0,
                            );
                        }
                        true
                    }
                    PostScriptNav::Close => false,
                };

                if show_form {
                    activate_or_run_form_page(
                        suspended.modal,
                        suspended.reserved_scripts,
                        suspended.frontmatter,
                        suspended.fallback_title,
                        suspended.pending_runs,
                        &mut active_modal,
                        &mut active_interactive_md,
                        &mut suspended_interactive_form,
                        &mut toast_rack,
                    );
                } else {
                    let mut ctx = make_macro_ctx!(&config);
                    ctx.allow_command_macros = active_interactive_allow_commands;
                    ctx.window_width = size.width as usize;
                    ctx.window_height = size.height as usize;
                    ctx.screen_width = size.width as usize;
                    let title = done.frontmatter.title.unwrap_or(done.fallback_title);
                    let rendered_body = bashmenu_core::interpolate_placeholders_with_doc_vars(
                        &done.markdown_body,
                        &ctx,
                        &done.frontmatter.vars,
                    );
                    if !rendered_body.trim().is_empty() {
                        active_modal = ActiveModal::Message(
                            MessageModal::new(title, rendered_body)
                                .with_dimensions(done.frontmatter.width, done.frontmatter.height),
                        );
                    }
                }
            } else if imh_in_place_run.is_active() {
                let finished_mode =
                    std::mem::replace(&mut imh_in_place_run, ImhInPlaceRunMode::None);
                last_imh_auto_refresh = Some(Instant::now());
                if let ImhInPlaceRunMode::ManualAction { block_id } = finished_mode {
                    if done.exit_code != 0 {
                        let first_err = done
                            .stderr
                            .lines()
                            .map(str::trim)
                            .find(|l| !l.is_empty())
                            .map(String::from)
                            .unwrap_or_else(|| format!("Block '{block_id}' failed"));
                        let err_msg =
                            format!("Error: Exit Code {} - {}", done.exit_code, first_err);
                        push_error_toast(&mut toast_rack, "Interactive Markdown", err_msg, 6.0);
                    }
                }
            } else {
                let mut ctx = make_macro_ctx!(&config);
                ctx.allow_command_macros = active_interactive_allow_commands;
                ctx.window_width = size.width as usize;
                ctx.window_height = size.height as usize;
                ctx.screen_width = size.width as usize;
                let title = done.frontmatter.title.unwrap_or(done.fallback_title);
                let rendered_body = bashmenu_core::interpolate_placeholders_with_doc_vars(
                    &done.markdown_body,
                    &ctx,
                    &done.frontmatter.vars,
                );
                if !rendered_body.trim().is_empty() {
                    active_modal = ActiveModal::Message(
                        MessageModal::new(title, rendered_body)
                            .with_dimensions(done.frontmatter.width, done.frontmatter.height),
                    );
                }
            }
            need_redraw = true;
        }

        // Periodic check to trigger expired plugins and refresh status gutter
        let refresh_sec = config
            .settings
            .refresh_interval
            .as_ref()
            .and_then(|v| v.as_u64())
            .unwrap_or(1)
            .max(1);
        let active_theme_for_gutter = if bashmenu_core::is_default_theme_spec(&active_theme_name) {
            None
        } else {
            themes.get(&active_theme_name)
        };
        let active_gutter_tmpl = config.resolve_status_gutter(active_theme_for_gutter);
        let has_seconds = active_gutter_tmpl
            .map(|s| {
                s.contains("{date_time_24}")
                    || s.contains("{date_time_12}")
                    || s.contains("{utc_seconds}")
            })
            .unwrap_or(false);
        let gutter_interval = if has_seconds {
            Duration::from_secs(1)
        } else {
            Duration::from_secs(refresh_sec.min(5))
        };

        if last_plugin_check.elapsed() >= gutter_interval {
            if !standalone_picker && !standalone_imarkdown {
                plugin_engine.trigger_html_plugins(
                    &config,
                    &make_macro_ctx!(&config),
                    &menu_view
                        .layout()
                        .plugin_commands(Some(&styles.widget_plugins)),
                    false,
                );
            }
            if let Some(gutter_tmpl) = active_gutter_tmpl {
                let mut ctx = make_macro_ctx!(&config);
                ctx.window_width = size.width as usize;
                ctx.window_height = size.height as usize;
                ctx.screen_width = size.width as usize;
                cached_base_gutter = interpolate_placeholders(gutter_tmpl, &ctx);
            }
            last_plugin_check = Instant::now();
        }

        let active_spinner_style =
            resolve_spinner_style(None, &config, &themes).unwrap_or_default();
        let plugins_in_flight =
            !standalone_picker && !standalone_imarkdown && plugin_engine.has_any_in_flight();
        menu_view.set_spinner_style(active_spinner_style);
        if plugins_in_flight {
            menu_view.set_plugin_in_flight(plugin_engine.in_flight_keys());
        } else {
            menu_view.set_plugin_in_flight(std::collections::HashSet::new());
        }

        // Sync busy spinner state on active IMH modal (manual action or background refresh)
        if let ActiveModal::InteractiveForm { ref mut modal, .. } = active_modal {
            match &imh_in_place_run {
                ImhInPlaceRunMode::ManualAction { .. } => {
                    if modal.set_busy_if_changed("Running...", active_spinner_style) {
                        need_redraw = true;
                    }
                }
                ImhInPlaceRunMode::AutoRefresh => {
                    if modal.set_busy_if_changed("Refreshing...", active_spinner_style) {
                        need_redraw = true;
                    }
                }
                ImhInPlaceRunMode::None => {
                    if modal.is_busy() {
                        modal.clear_busy();
                        need_redraw = true;
                    }
                }
            }
        }

        // Keep status gutter refresh spinner in sync using the cached base gutter (no per-tick macro re-eval)
        if active_gutter_tmpl.is_some() {
            let effective_gutter = if plugins_in_flight {
                let frame = active_spinner_style.current_frame();
                if cached_base_gutter.is_empty() {
                    frame.to_string()
                } else {
                    format!("{frame} {cached_base_gutter}")
                }
            } else {
                cached_base_gutter.clone()
            };
            if menu_view.update_status_gutter(effective_gutter) {
                need_redraw = true;
            }
        }

        // Advance spinner animation only when a spinner is actually in-flight or visible on screen
        let spinner_active = plugins_in_flight
            || (matches!(active_modal, ActiveModal::None) && menu_view.has_spinner_widget())
            || matches!(
                active_modal,
                ActiveModal::InteractiveForm { ref modal, .. }
                    if modal.is_busy() || modal.has_inline_spinner()
            );
        let spinner_interval = active_spinner_style.tick_interval();
        if spinner_active && last_spinner_tick.elapsed() >= spinner_interval {
            need_redraw = true;
            last_spinner_tick = Instant::now();
        }

        // Periodic check to advance marquee ticker (only when a visible row or radio modal overflows)
        let marquee_interval = config.settings.marquee_speed_duration();
        let radio_modal_open = matches!(
            active_modal,
            ActiveModal::Radio(_, _)
                | ActiveModal::LayoutPicker(_)
                | ActiveModal::NoteLayoutPicker(_)
        );
        let marquee_active = (matches!(active_modal, ActiveModal::None)
            && !shortcut_dispatcher.is_leader_pending()
            && menu_view.has_active_marquee())
            || radio_modal_open;
        if marquee_active && last_marquee_tick.elapsed() >= marquee_interval {
            let ticked = match &mut active_modal {
                ActiveModal::None => menu_view.tick_marquee(),
                ActiveModal::Radio(_, modal)
                | ActiveModal::LayoutPicker(modal)
                | ActiveModal::NoteLayoutPicker(modal) => modal.tick_marquee(),
                _ => false,
            };
            if ticked {
                need_redraw = true;
            }
            last_marquee_tick = Instant::now();
        }

        // Periodic check to expire leader-key pending timeout
        let prev_leader_rect = if modal_anim_enabled && matches!(active_modal, ActiveModal::None) {
            shortcut_dispatcher.leader_popup_rect(area)
        } else {
            None
        };
        if shortcut_dispatcher.poll_timeout() {
            if let Some(source_rect) = prev_leader_rect {
                let _ = guard.animate_modal_close(
                    modal_anim,
                    modal_anchor,
                    source_rect,
                    &modal_styles,
                    modal_speed,
                    |f| menu_view.render(f.area(), f.buffer_mut()),
                );
            }
            need_redraw = true;
        }

        // Periodic check to advance toast rack expiration
        if toast_rack.tick() {
            need_redraw = true;
        }

        // Periodic check to expire calculator pressed-key flash before drawing
        if let ActiveModal::Calculator(ref mut c) = active_modal {
            if c.tick_flash() {
                need_redraw = true;
            }
        }

        // Background & modal Clock / Stopwatch / Timer tick + completion alert
        let (timer_finished, timer_muted, timer_bg_fired) = match active_modal {
            ActiveModal::Clock(ref mut m) => {
                let finished = m.state.poll_timer_finished();
                let bg_fired = finished && m.state.take_background_audio_fired();
                (finished, m.state.sound_muted, bg_fired)
            }
            _ => {
                let finished = clock_runtime.poll_timer_finished();
                let bg_fired = finished && clock_runtime.take_background_audio_fired();
                (finished, clock_runtime.sound_muted, bg_fired)
            }
        };
        if timer_finished {
            let title = t!("clock.title");
            let message = t!("clock.timer_done");
            bashmenu_tui::trigger_timer_alert_ex(&title, &message, timer_muted, timer_bg_fired);
            toast_rack.add(ToastNotification {
                message,
                title: Some(title),
                severity: ToastSeverity::Information,
                timeout_secs: 8.0,
            });
            need_redraw = true;
        }
        let clock_badge = match active_modal {
            ActiveModal::Clock(ref m) => m.state.status_badge(),
            _ => clock_runtime.status_badge(),
        };
        if menu_view.set_clock_badge(clock_badge) {
            need_redraw = true;
        }
        if matches!(active_modal, ActiveModal::Clock(ref m) if m.state.tab == bashmenu_tui::ClockTab::Stopwatch && m.state.is_stopwatch_running())
        {
            need_redraw = true;
        } else if matches!(active_modal, ActiveModal::Clock(_))
            || menu_view.has_clock_widget()
            || clock_runtime.has_active_background_task()
        {
            let cur_sec = bashmenu_core::current_local_clock().second;
            if cur_sec != last_clock_second {
                last_clock_second = cur_sec;
                need_redraw = true;
            }
        }

        // Periodic non-blocking auto-refresh for Interactive Markdown/HTML (`refresh: <seconds>`)
        if let ActiveModal::InteractiveForm {
            ref modal,
            ref reserved_scripts,
            ref frontmatter,
            ref fallback_title,
        } = active_modal
        {
            if let Some(refresh_secs) = frontmatter.refresh {
                let now = Instant::now();
                let anchor = *last_imh_auto_refresh.get_or_insert(now);
                if active_interactive_md.is_none()
                    && suspended_interactive_form.is_none()
                    && now.saturating_duration_since(anchor) >= Duration::from_secs(refresh_secs)
                {
                    let target = frontmatter
                        .refresh_action
                        .as_ref()
                        .map(|id| (id.clone(), None))
                        .or_else(|| modal.default_refresh_run_block());
                    if let Some((block_id, raw_args)) = target {
                        if let Some(script) = reserved_scripts.get(&block_id).cloned() {
                            let vars = modal.committed_vars.clone();
                            let mut expanded_args = bashmenu_core::expand_script_args_with_doc_vars(
                                raw_args.as_deref(),
                                &vars,
                                &modal.doc_vars,
                            );
                            expanded_args.push("--auto-refresh".to_string());
                            if let Ok(session) = ui_rpc::spawn_reserved_script_block(
                                script,
                                frontmatter.clone(),
                                fallback_title.clone(),
                                ui_rpc::current_bashmenu_exe(),
                                vars,
                                expanded_args,
                            ) {
                                active_interactive_md = Some(session);
                                imh_in_place_run = ImhInPlaceRunMode::AutoRefresh;
                            }
                        }
                    }
                    last_imh_auto_refresh = Some(now);
                }
            }
        } else if suspended_interactive_form.is_none() {
            last_imh_auto_refresh = None;
            if imh_in_place_run.is_active() {
                active_interactive_md = None;
                imh_in_place_run = ImhInPlaceRunMode::None;
            }
        }

        // Periodic poll for streaming command output
        if let ActiveModal::StreamOutput(ref mut modal) = active_modal {
            if modal.poll_output() {
                need_redraw = true;
            }
        }

        // Periodic check for help gutter hover tooltip expansion (4 seconds)
        if matches!(active_modal, ActiveModal::None)
            && !shortcut_dispatcher.is_leader_pending()
            && menu_view.check_hover_timeout(area)
        {
            need_redraw = true;
        }

        // Detect Linux VT switch return (e.g. tty1 -> tty7 -> tty1) or display
        // wake (lid open, DPMS/console unblank, suspend/resume) on /dev/fb0
        // and force a full repaint so the user does not have to press F5.
        if guard.poll_vt_switch_returned() {
            need_redraw = true;
        }

        let defer_redraw_for_queued_input = need_redraw
            && pending_action.is_none()
            && !pending_transition
            && !pending_modal_grow
            && matches!(
                active_modal,
                ActiveModal::None
                    | ActiveModal::InteractiveForm { .. }
                    | ActiveModal::Message(_)
                    | ActiveModal::ItemMessage(_, _)
                    | ActiveModal::RpcMessage(_, _)
                    | ActiveModal::Help(_)
                    | ActiveModal::NoteViewer(_)
                    | ActiveModal::StreamOutput(_)
            )
            && coalesced_events < 12
            && bashmenu_tui::poll_event(Duration::ZERO).unwrap_or(false);

        if defer_redraw_for_queued_input {
            coalesced_events += 1;
        } else if need_redraw {
            coalesced_events = 0;
            let transition_effect = if pending_transition {
                pending_transition = false;
                TransitionEffect::parse(config.settings.transition.as_deref())
            } else {
                TransitionEffect::None
            };

            let modal_grow_rect = if pending_modal_grow && modal_anim_enabled {
                active_modal
                    .dialog_rect(area)
                    .or_else(|| shortcut_dispatcher.leader_popup_rect(area))
            } else {
                None
            };

            if let Some(target_rect) = modal_grow_rect {
                pending_modal_grow = false;
                let _ = guard.animate_modal_open(
                    modal_anim,
                    modal_anchor,
                    target_rect,
                    &modal_styles,
                    modal_speed,
                    |f| menu_view.render(f.area(), f.buffer_mut()),
                    |f| {
                        render_active_modal_into(
                            &mut active_modal,
                            &shortcut_dispatcher,
                            &active_note_layout,
                            &modal_styles,
                            f.area(),
                            f.buffer_mut(),
                        );
                    },
                );
            }

            let render_fn = |f: &mut ratatui::Frame<'_>| {
                if standalone_imarkdown {
                    let bg_style =
                        ratatui::style::Style::default().bg(ratatui::style::Color::Reset);
                    let area = f.area();
                    let buf = f.buffer_mut();
                    for y in area.y..area.y + area.height {
                        for x in area.x..area.x + area.width {
                            buf[(x, y)].set_char(' ').set_style(bg_style);
                        }
                    }
                } else {
                    menu_view.render(f.area(), f.buffer_mut());
                }
                render_active_modal_into(
                    &mut active_modal,
                    &shortcut_dispatcher,
                    &active_note_layout,
                    &modal_styles,
                    f.area(),
                    f.buffer_mut(),
                );
                // Render non-blocking toast notifications on top
                toast_rack.render(f.area(), &toast_styles, f.buffer_mut());
            };

            if transition_effect != TransitionEffect::None {
                guard.draw_with_transition(transition_effect, trans_speed, render_fn)?;
                last_marquee_tick = Instant::now();
            } else {
                guard.draw(render_fn)?;
            }
            need_redraw = false;
        }

        // Periodic check for inactivity timeout
        if let Some(timeout) = (!standalone_picker)
            .then_some(&config.settings.inactivity_timeout)
            .and_then(|o| o.as_ref())
        {
            if let (Some(ms), Some(cmd_raw)) = (timeout.milliseconds, timeout.command.as_deref()) {
                if ms > 0 && last_interaction.elapsed().as_millis() >= ms as u128 {
                    last_interaction = Instant::now();
                    let mut ctx = make_macro_ctx!(&config);
                    ctx.window_width = size.width as usize;
                    ctx.window_height = size.height as usize;
                    let cmd = interpolate_placeholders(cmd_raw, &ctx);
                    if !cmd.trim().is_empty() {
                        let eff = TransitionEffect::parse(config.settings.transition.as_deref());
                        if eff != TransitionEffect::None && eff != TransitionEffect::Instant {
                            let _ = guard.draw_with_transition_out(eff, trans_speed, |f| {
                                menu_view.render(f.area(), f.buffer_mut());
                            });
                        }
                        let is_kitty_console = timeout
                            .exec_mode
                            .as_deref()
                            .map(|s| s.trim().to_ascii_lowercase())
                            .is_some_and(|m| {
                                matches!(
                                    m.as_str(),
                                    "kitty_console" | "bm-kitty" | "bm_kitty" | "kitty"
                                )
                            });
                        let use_fb_kitty = is_kitty_console
                            && guard.has_framebuffer()
                            && bashmenu_tui::should_use_fb_kitty_console(true);
                        {
                            let _timer_alarm =
                                arm_clock_alarm_for_child(&mut active_modal, &mut clock_runtime);
                            if use_fb_kitty {
                                if let Some(fb) = guard.framebuffer_mut() {
                                    let _ = bashmenu_tui::run_kitty_fb_console_with_fb(
                                        &cmd,
                                        None,
                                        fb,
                                        styles.background,
                                    );
                                    fb.invalidate_cache();
                                }
                            } else {
                                let _ = guard.suspend_keep_alt(|| {
                                    let _ = Command::new("sh").arg("-c").arg(&cmd).status();
                                    Ok(())
                                });
                            }
                        }
                        last_interaction = Instant::now();
                        pending_transition = true;
                        need_redraw = true;
                    }
                }
            }
        }

        let gutter_remaining = gutter_interval.saturating_sub(last_plugin_check.elapsed());
        let marquee_remaining = if (matches!(active_modal, ActiveModal::None)
            && !shortcut_dispatcher.is_leader_pending()
            && menu_view.has_active_marquee())
            || matches!(
                active_modal,
                ActiveModal::Radio(_, _)
                    | ActiveModal::LayoutPicker(_)
                    | ActiveModal::NoteLayoutPicker(_)
            ) {
            Some(marquee_interval.saturating_sub(last_marquee_tick.elapsed()))
        } else {
            None
        };
        let leader_remaining = shortcut_dispatcher.leader_timeout_remaining();
        let hover_remaining = if matches!(active_modal, ActiveModal::None)
            && !shortcut_dispatcher.is_leader_pending()
        {
            menu_view.hover_timeout_remaining()
        } else {
            None
        };
        let inactivity_remaining = config
            .settings
            .inactivity_timeout
            .as_ref()
            .and_then(|t| t.milliseconds.filter(|&ms| ms > 0))
            .map(|ms| Duration::from_millis(ms).saturating_sub(last_interaction.elapsed()));
        let has_fast_activity = !toast_rack.is_empty()
            || matches!(active_modal, ActiveModal::StreamOutput(_))
            || matches!(active_modal, ActiveModal::Calculator(ref c) if c.has_active_flash())
            || active_interactive_md.is_some();
        let has_plugins = !menu_view.layout().plugin_widgets().is_empty();
        let mut poll_timeout = compute_idle_poll_timeout(
            gutter_remaining,
            marquee_remaining,
            leader_remaining,
            hover_remaining,
            inactivity_remaining,
            has_fast_activity,
            has_plugins,
        );
        if let Some(sync_rem) = sync_manager.next_poll_timeout() {
            poll_timeout = poll_timeout.min(sync_rem);
        }
        if matches!(active_modal, ActiveModal::Calculator(ref c) if c.has_active_flash()) {
            poll_timeout = poll_timeout.min(Duration::from_millis(15));
        } else if let ActiveModal::Clock(ref m) = active_modal {
            poll_timeout = poll_timeout.min(m.poll_interval());
        } else if spinner_active {
            let rem = spinner_interval.saturating_sub(last_spinner_tick.elapsed());
            poll_timeout = poll_timeout.min(rem.max(Duration::from_millis(16)));
        } else if matches!(
            active_modal,
            ActiveModal::InteractiveForm { ref frontmatter, .. } if frontmatter.refresh.is_some()
        ) || menu_view.has_clock_widget()
            || clock_runtime.has_active_background_task()
        {
            poll_timeout = poll_timeout.min(Duration::from_millis(250));
        }
        if guard.has_framebuffer() {
            poll_timeout = poll_timeout.min(Duration::from_millis(200));
        }

        if pending_action.is_some() || bashmenu_tui::poll_event(poll_timeout)? {
            let ev = if pending_action.is_some() {
                Event::FocusGained
            } else {
                bashmenu_tui::read_event()?
            };
            if matches!(ev, Event::Key(_) | Event::Mouse(_) | Event::FocusGained) {
                last_interaction = Instant::now();
            }
            if let Event::Mouse(m) = &ev {
                if m.kind == crossterm::event::MouseEventKind::Moved {
                    if matches!(active_modal, ActiveModal::None)
                        && !shortcut_dispatcher.is_leader_pending()
                        && menu_view.handle_mouse_move(m.column, m.row, area)
                    {
                        need_redraw = true;
                    }
                    if bashmenu_tui::tty_mouse::is_active() {
                        need_redraw = true;
                    }
                    continue;
                }
                menu_view.handle_interaction();
                if m.kind
                    == crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left)
                    && toast_rack.handle_mouse(m.column, m.row)
                {
                    need_redraw = true;
                    continue;
                }
            }
            if let Event::Key(k) = &ev {
                if k.kind == crossterm::event::KeyEventKind::Release
                    || matches!(k.code, KeyCode::Modifier(_))
                {
                    continue;
                }
                let is_ctrl_g = matches!(active_modal, ActiveModal::None)
                    && !shortcut_dispatcher.is_leader_pending()
                    && matches!(k.code, KeyCode::Char('g') | KeyCode::Char('G'))
                    && k.modifiers
                        .contains(crossterm::event::KeyModifiers::CONTROL);
                if !is_ctrl_g {
                    menu_view.handle_interaction();
                }
            }
            let prev_need_redraw = need_redraw;
            need_redraw = true;
            let prev_levels = menu_view.menu_level_titles();
            let prev_scroll = menu_view.current_scroll_offset();
            let prev_in_modal = !matches!(active_modal, ActiveModal::None);
            let prev_leader_popup = !prev_in_modal && shortcut_dispatcher.is_leader_popup_visible();
            let prev_modal_rect = active_modal
                .dialog_rect(area)
                .or_else(|| shortcut_dispatcher.leader_popup_rect(area));
            let mut leader_closed_animated = false;

            if !prev_in_modal && !prev_leader_popup {
                match ev {
                    Event::Key(key) => {
                        if key.code == KeyCode::F(1) || key.code == KeyCode::F(2) {
                            modal_anchor = (area.x + area.width / 2, area.y + area.height / 2);
                        } else {
                            modal_anchor = menu_view.selected_item_anchor(area);
                        }
                    }
                    Event::Mouse(mouse) => {
                        let gutter_border_y = area.y + area.height.saturating_sub(4);
                        if mouse.row >= gutter_border_y {
                            modal_anchor = (area.x + area.width / 2, area.y + area.height / 2);
                        } else {
                            modal_anchor = menu_view.selected_item_anchor(area);
                        }
                    }
                    _ => {}
                }
            }

            match &mut active_modal {
                ActiveModal::Help(modal) => {
                    let dismiss = match ev {
                        Event::Key(key) => modal.handle_key(key.code),
                        Event::Mouse(mouse) => {
                            let is_scroll = matches!(
                                mouse.kind,
                                crossterm::event::MouseEventKind::ScrollUp
                                    | crossterm::event::MouseEventKind::ScrollDown
                            );
                            let prev_scroll = modal.scroll_offset;
                            let d = modal.handle_mouse(mouse, area);
                            if is_scroll && !d && modal.scroll_offset == prev_scroll {
                                need_redraw = prev_need_redraw;
                            }
                            d
                        }
                        _ => false,
                    };
                    if dismiss {
                        active_modal = ActiveModal::None;
                    }
                }
                ActiveModal::ThemePicker(modal) => {
                    let chosen = match ev {
                        Event::Key(key) => modal.handle_key(key.code),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        _ => None,
                    };
                    if let Some(opt_theme) = chosen {
                        if let Some(new_theme) = opt_theme {
                            config.theme = new_theme;
                            save_config_or_toast(&config_path, &config, &mut toast_rack);
                            menu_view.set_config(config.clone());
                            let (resolved_name, resolved_t) =
                                resolve_configured_theme(&themes, &config.theme);
                            active_theme_name = resolved_name;
                            (styles, modal_styles, toast_styles) = resolve_bashmenu_styles(
                                resolved_t,
                                use_nerd,
                                config.settings.toast_timeout,
                            );
                            menu_view.set_styles(styles.clone());
                            apply_menu_display_flags(&mut menu_view, &config, resolved_t);
                            let (new_layout, layout_warn) =
                                resolve_layout(&config, themes.get(&active_theme_name));
                            active_layout_name = new_layout.name.clone();
                            menu_view.set_layout(new_layout);
                            plugin_engine.trigger_html_plugins(
                                &config,
                                &make_macro_ctx!(&config),
                                &menu_view
                                    .layout()
                                    .plugin_commands(Some(&styles.widget_plugins)),
                                false,
                            );
                            let (new_note_layout, _) =
                                resolve_note_layout(&config, themes.get(&active_theme_name));
                            active_note_layout_name = new_note_layout.name.clone();
                            active_note_layout = new_note_layout;
                            bashmenu_tui::init_active_modal_layouts(
                                Some(&config.settings),
                                themes.get(&active_theme_name),
                            );
                            plugin_engine.trigger_html_plugins(
                                &config,
                                &make_macro_ctx!(&config),
                                &menu_view
                                    .layout()
                                    .plugin_commands(Some(&styles.widget_plugins)),
                                false,
                            );
                            if let Some(tmpl) = config.resolve_status_gutter(resolved_t) {
                                let mut ctx = make_macro_ctx!(&config);
                                ctx.window_width = size.width as usize;
                                ctx.window_height = size.height as usize;
                                ctx.screen_width = size.width as usize;
                                cached_base_gutter = interpolate_placeholders(tmpl, &ctx);
                                menu_view.set_status_gutter(cached_base_gutter.clone());
                            }
                            if let Some(warn_msg) = layout_warn {
                                push_error_toast(&mut toast_rack, "Layout", warn_msg, 6.0);
                            }
                            guard.set_default_bg(if cli.imarkdown.is_some() {
                                ratatui::style::Color::Reset
                            } else {
                                styles.background
                            });
                            let wp_config = config.resolve_wallpaper(resolved_t);
                            if let Some(fb) = guard.framebuffer_mut() {
                                fb.set_wallpaper(wp_config.as_ref(), styles.background);
                            } else if guard.supports_kitty_wallpaper() {
                                guard.set_kitty_wallpaper(wp_config.as_ref(), styles.background);
                            }
                            menu_view.set_wallpaper(wp_config);
                        }
                        active_modal = ActiveModal::None;
                    }
                }
                ActiveModal::Calculator(modal) => {
                    let action = match ev {
                        Event::Key(key) => modal.handle_key(key.code, key.modifiers),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        _ => CalculatorAction::None,
                    };
                    match action {
                        CalculatorAction::None => {}
                        CalculatorAction::Copy(val) => {
                            bashmenu_tui::set_clipboard_text(&val);
                        }
                        CalculatorAction::Close => {
                            active_modal = ActiveModal::None;
                            if cli.calc {
                                break;
                            }
                        }
                    }
                }
                ActiveModal::Clock(modal) => {
                    let action = match ev {
                        Event::Key(key) => modal.handle_key(key.code, key.modifiers),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        _ => ClockAction::None,
                    };
                    match action {
                        ClockAction::None => {}
                        ClockAction::Copy(val) => {
                            bashmenu_tui::set_clipboard_text(&val);
                        }
                        ClockAction::Close => {
                            if let ActiveModal::Clock(closed) =
                                std::mem::replace(&mut active_modal, ActiveModal::None)
                            {
                                clock_runtime = closed.into_state();
                            }
                            if cli.clock {
                                break;
                            }
                        }
                    }
                }
                ActiveModal::DatePicker(item_opt, modal) => {
                    let action = match ev {
                        Event::Key(key) => modal.handle_key(key.code, key.modifiers),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        _ => DateTimePickerAction::None,
                    };
                    match action {
                        DateTimePickerAction::None => {}
                        DateTimePickerAction::Confirmed(val) => {
                            if let Some(item) = item_opt.take() {
                                let mut ctx = make_macro_ctx!(&config);
                                ctx.window_width = size.width as usize;
                                ctx.window_height = size.height as usize;
                                ctx.screen_width = size.width as usize;
                                let mut resolved_item = item;
                                resolved_item
                                    .apply_datetime_picker_result(DateTimePickerKind::Date, &val);
                                if resolved_item.first_datetime_picker_spec().is_none()
                                    && resolved_item.first_picker_spec(&ctx).is_none()
                                {
                                    resolved_item.interpolate_template_macros(&ctx);
                                }
                                active_modal = ActiveModal::None;
                                pending_action = Some(MenuAction::Execute(resolved_item));
                            } else {
                                standalone_picker_output = Some(val);
                                break;
                            }
                        }
                        DateTimePickerAction::Cancelled => {
                            let is_standalone = item_opt.is_none();
                            active_modal = ActiveModal::None;
                            if is_standalone {
                                standalone_picker_cancelled = true;
                                break;
                            }
                        }
                    }
                }
                ActiveModal::TimePicker(item_opt, modal) => {
                    let action = match ev {
                        Event::Key(key) => modal.handle_key(key.code, key.modifiers),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        _ => DateTimePickerAction::None,
                    };
                    match action {
                        DateTimePickerAction::None => {}
                        DateTimePickerAction::Confirmed(val) => {
                            if let Some(item) = item_opt.take() {
                                let mut ctx = make_macro_ctx!(&config);
                                ctx.window_width = size.width as usize;
                                ctx.window_height = size.height as usize;
                                ctx.screen_width = size.width as usize;
                                let mut resolved_item = item;
                                resolved_item
                                    .apply_datetime_picker_result(DateTimePickerKind::Time, &val);
                                if resolved_item.first_datetime_picker_spec().is_none()
                                    && resolved_item.first_picker_spec(&ctx).is_none()
                                {
                                    resolved_item.interpolate_template_macros(&ctx);
                                }
                                active_modal = ActiveModal::None;
                                pending_action = Some(MenuAction::Execute(resolved_item));
                            } else {
                                standalone_picker_output = Some(val);
                                break;
                            }
                        }
                        DateTimePickerAction::Cancelled => {
                            let is_standalone = item_opt.is_none();
                            active_modal = ActiveModal::None;
                            if is_standalone {
                                standalone_picker_cancelled = true;
                                break;
                            }
                        }
                    }
                }
                ActiveModal::DateTimePicker(item_opt, modal) => {
                    let action = match ev {
                        Event::Key(key) => modal.handle_key(key.code, key.modifiers),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        _ => DateTimePickerAction::None,
                    };
                    match action {
                        DateTimePickerAction::None => {}
                        DateTimePickerAction::Confirmed(val) => {
                            if let Some(item) = item_opt.take() {
                                let mut ctx = make_macro_ctx!(&config);
                                ctx.window_width = size.width as usize;
                                ctx.window_height = size.height as usize;
                                ctx.screen_width = size.width as usize;
                                let mut resolved_item = item;
                                resolved_item.apply_datetime_picker_result(
                                    DateTimePickerKind::DateTime,
                                    &val,
                                );
                                if resolved_item.first_datetime_picker_spec().is_none()
                                    && resolved_item.first_picker_spec(&ctx).is_none()
                                {
                                    resolved_item.interpolate_template_macros(&ctx);
                                }
                                active_modal = ActiveModal::None;
                                pending_action = Some(MenuAction::Execute(resolved_item));
                            } else {
                                standalone_picker_output = Some(val);
                                break;
                            }
                        }
                        DateTimePickerAction::Cancelled => {
                            let is_standalone = item_opt.is_none();
                            active_modal = ActiveModal::None;
                            if is_standalone {
                                standalone_picker_cancelled = true;
                                break;
                            }
                        }
                    }
                }
                ActiveModal::MouseConfig(modal) => {
                    let action = match ev {
                        Event::Key(key) => modal.handle_key(key.code),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        _ => MouseConfigAction::None,
                    };
                    match action {
                        MouseConfigAction::None => {}
                        MouseConfigAction::Cancel => {
                            active_modal = ActiveModal::None;
                        }
                        MouseConfigAction::Apply(new_cfg) => {
                            config.settings.tty_mouse_enabled = Some(new_cfg.enabled);
                            config.settings.tty_touchpad_enabled = Some(new_cfg.touchpad_enabled);
                            config.settings.tty_mouse_speed = Some(new_cfg.speed);
                            config.settings.tty_mouse_natural_scroll = Some(new_cfg.natural_scroll);
                            save_config_or_toast(&config_path, &config, &mut toast_rack);
                            menu_view.set_config(config.clone());
                            bashmenu_tui::tty_mouse::apply_config(new_cfg);
                            toast_rack.add(ToastNotification::new(
                                format!(
                                    "Mouse settings saved (speed {:.2}x, touchpad {})",
                                    new_cfg.speed,
                                    if new_cfg.touchpad_enabled {
                                        "on"
                                    } else {
                                        "off"
                                    }
                                ),
                                Some("Mouse Settings".to_string()),
                                toast_styles.toast_timeout,
                            ));
                            active_modal = ActiveModal::None;
                        }
                    }
                }
                ActiveModal::LayoutPicker(modal) => {
                    let chosen = match ev {
                        Event::Key(key) => modal.handle_key(key.code),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        _ => None,
                    };
                    if let Some(opt_layout) = chosen {
                        if let Some(selected) = opt_layout {
                            let trimmed = selected.trim();
                            config.settings.layout = if trimmed.is_empty() {
                                None
                            } else {
                                Some(trimmed.to_string())
                            };
                            save_config_or_toast(&config_path, &config, &mut toast_rack);
                            menu_view.set_config(config.clone());
                            let (new_layout, layout_warn) =
                                resolve_layout(&config, themes.get(&active_theme_name));
                            active_layout_name = new_layout.name.clone();
                            menu_view.set_layout(new_layout);
                            plugin_engine.trigger_html_plugins(
                                &config,
                                &make_macro_ctx!(&config),
                                &menu_view
                                    .layout()
                                    .plugin_commands(Some(&styles.widget_plugins)),
                                false,
                            );
                            let (new_note_layout, _) =
                                resolve_note_layout(&config, themes.get(&active_theme_name));
                            active_note_layout_name = new_note_layout.name.clone();
                            active_note_layout = new_note_layout;
                            bashmenu_tui::init_active_modal_layouts(
                                Some(&config.settings),
                                themes.get(&active_theme_name),
                            );
                            plugin_engine.trigger_html_plugins(
                                &config,
                                &make_macro_ctx!(&config),
                                &menu_view
                                    .layout()
                                    .plugin_commands(Some(&styles.widget_plugins)),
                                false,
                            );
                            let resolved_t =
                                if bashmenu_core::is_default_theme_spec(&active_theme_name) {
                                    None
                                } else {
                                    themes.get(&active_theme_name)
                                };
                            if let Some(tmpl) = config.resolve_status_gutter(resolved_t) {
                                let mut ctx = make_macro_ctx!(&config);
                                ctx.window_width = size.width as usize;
                                ctx.window_height = size.height as usize;
                                ctx.screen_width = size.width as usize;
                                cached_base_gutter = interpolate_placeholders(tmpl, &ctx);
                                menu_view.set_status_gutter(cached_base_gutter.clone());
                            }
                            if let Some(warn_msg) = layout_warn {
                                push_error_toast(&mut toast_rack, "Layout", warn_msg, 6.0);
                            } else {
                                let display_name = if trimmed.is_empty() {
                                    format!("[ default ] ({active_layout_name}.html)")
                                } else {
                                    format!("{active_layout_name}.html")
                                };
                                toast_rack.add(ToastNotification::new(
                                    t!(
                                        "bashmenu.layout_updated",
                                        layout => display_name
                                    ),
                                    Some(t!("bashmenu.layout_picker_title")),
                                    config.settings.toast_timeout.unwrap_or(3.0),
                                ));
                            }
                        }
                        active_modal = ActiveModal::None;
                    }
                }
                ActiveModal::NoteLayoutPicker(modal) => {
                    let chosen = match ev {
                        Event::Key(key) => modal.handle_key(key.code),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        _ => None,
                    };
                    if let Some(opt_layout) = chosen {
                        if let Some(selected) = opt_layout {
                            let trimmed = selected.trim();
                            config.settings.note_layout = if trimmed.is_empty() {
                                None
                            } else {
                                Some(trimmed.to_string())
                            };
                            save_config_or_toast(&config_path, &config, &mut toast_rack);
                            menu_view.set_config(config.clone());
                            let (new_note_layout, layout_warn) =
                                resolve_note_layout(&config, themes.get(&active_theme_name));
                            active_note_layout_name = new_note_layout.name.clone();
                            active_note_layout = new_note_layout;
                            plugin_engine.trigger_html_plugins(
                                &config,
                                &make_macro_ctx!(&config),
                                &menu_view
                                    .layout()
                                    .plugin_commands(Some(&styles.widget_plugins)),
                                false,
                            );
                            if let Some(warn_msg) = layout_warn {
                                push_error_toast(&mut toast_rack, "Note Layout", warn_msg, 6.0);
                            } else {
                                let display_name = if trimmed.is_empty() {
                                    format!("[ default ] ({active_note_layout_name}.html)")
                                } else {
                                    format!("{active_note_layout_name}.html")
                                };
                                toast_rack.add(ToastNotification::new(
                                    format!("Note layout set to {display_name}"),
                                    Some("Select Note Layout".to_string()),
                                    config.settings.toast_timeout.unwrap_or(3.0),
                                ));
                            }
                        }
                        active_modal = ActiveModal::None;
                    }
                }
                ActiveModal::Input(modal) => {
                    let submitted = match ev {
                        Event::Key(key) => modal.handle_key_with_modifiers(key.code, key.modifiers),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        Event::Paste(text) => {
                            modal.paste(text.as_str());
                            None
                        }
                        _ => None,
                    };
                    if let Some(opt_val) = submitted {
                        if let Some(new_gutter) = opt_val {
                            let mut saved_ok = true;
                            if !bashmenu_core::is_default_theme_spec(&active_theme_name)
                                && themes.contains_key(&active_theme_name)
                            {
                                let prev = themes
                                    .get(&active_theme_name)
                                    .and_then(|t| t.status_gutter.clone());
                                if let Some(t) = themes.get_mut(&active_theme_name) {
                                    t.status_gutter = Some(new_gutter.clone());
                                }
                                if let Err(e) = bashmenu_core::save_themes(&themes_path, &themes) {
                                    if let Some(t) = themes.get_mut(&active_theme_name) {
                                        t.status_gutter = prev;
                                    }
                                    let title = t!("bashmenu.toast_config_save_blocked");
                                    push_error_toast(&mut toast_rack, &title, e.to_string(), 6.0);
                                    saved_ok = false;
                                }
                            } else {
                                config.settings.status_gutter = Some(new_gutter.clone());
                                save_config_or_toast(&config_path, &config, &mut toast_rack);
                                menu_view.set_config(config.clone());
                            }
                            if saved_ok {
                                let mut ctx = make_macro_ctx!(&config);
                                ctx.window_width = size.width as usize;
                                ctx.window_height = size.height as usize;
                                ctx.screen_width = size.width as usize;
                                let gutter_str = interpolate_placeholders(&new_gutter, &ctx);
                                cached_base_gutter = gutter_str.clone();
                                menu_view.set_status_gutter(gutter_str);
                            }
                        }
                        active_modal = ActiveModal::None;
                    }
                }
                ActiveModal::NoteViewer(modal) => {
                    let prev_content = modal.content.clone();
                    let action = match ev {
                        Event::Key(key) => modal.handle_key(key.code),
                        Event::Mouse(mouse) => {
                            let is_scroll = matches!(
                                mouse.kind,
                                crossterm::event::MouseEventKind::ScrollUp
                                    | crossterm::event::MouseEventKind::ScrollDown
                            );
                            let prev_scroll = modal.scroll_offset;
                            let act = modal.handle_mouse(mouse, area);
                            if is_scroll
                                && matches!(act, NoteViewerAction::None)
                                && modal.scroll_offset == prev_scroll
                            {
                                need_redraw = prev_need_redraw;
                            }
                            act
                        }
                        _ => NoteViewerAction::None,
                    };
                    match action {
                        NoteViewerAction::Close => {
                            active_modal = ActiveModal::None;
                        }
                        NoteViewerAction::ContentModified(new_content) => {
                            if let Ok(mut nb) = load_notebook(&modal.filepath) {
                                let disk_content = get_note_by_title(&nb, &modal.title)
                                    .map(|n| n.content)
                                    .unwrap_or_default();
                                if disk_content != prev_content {
                                    active_modal =
                                        ActiveModal::NoteConflict(NoteConflictModal::new(
                                            &modal.title,
                                            &modal.filepath,
                                            &new_content,
                                            &disk_content,
                                            &prev_content,
                                        ));
                                } else {
                                    add_or_update_note(
                                        &mut nb,
                                        NoteItem {
                                            title: modal.title.clone(),
                                            content: new_content,
                                            ..Default::default()
                                        },
                                    );
                                    if save_notebook_or_toast(&modal.filepath, &nb, &mut toast_rack)
                                    {
                                        sync_manager.schedule_debounced_save();
                                    }
                                }
                            }
                        }
                        NoteViewerAction::Edit => {
                            let p = Path::new(&modal.filepath);
                            if let Some(existing_swp) = NoteSwapFile::load(p, &modal.title) {
                                if existing_swp.pid != std::process::id() {
                                    toast_rack.add(ToastNotification::new(
                                        t!("bashmenu.notes_swap_detected", pid => existing_swp.pid),
                                        Some(t!("common.dialogs.warning_title")),
                                        4.0,
                                    ));
                                }
                            }
                            NoteSwapFile::create(p, &modal.title, &modal.content);
                            active_modal = ActiveModal::NoteEditor(
                                NoteEditorModal::new(&modal.title, &modal.filepath, &modal.content)
                                    .with_cursor_at_screen_row(
                                        modal.selected_line,
                                        0,
                                        modal.selected_screen_row(),
                                    )
                                    .with_show_completed(modal.show_completed),
                            );
                        }
                        NoteViewerAction::FullEdit => {
                            let p = Path::new(&modal.filepath);
                            if let Some(existing_swp) = NoteSwapFile::load(p, &modal.title) {
                                if existing_swp.pid != std::process::id() {
                                    toast_rack.add(ToastNotification::new(
                                        t!("bashmenu.notes_swap_detected", pid => existing_swp.pid),
                                        Some(t!("common.dialogs.warning_title")),
                                        4.0,
                                    ));
                                }
                            }
                            NoteSwapFile::create(p, &modal.title, &modal.content);
                            let editor_bin = locate_tool("bashedit");
                            let temp_dir = std::env::temp_dir();
                            let sanitized_title: String = modal
                                .title
                                .chars()
                                .map(|c| {
                                    if c.is_alphanumeric() || c == '-' || c == '_' {
                                        c
                                    } else {
                                        '_'
                                    }
                                })
                                .collect();
                            let temp_file = temp_dir.join(format!(
                                "note_{}_{}.md",
                                std::process::id(),
                                sanitized_title
                            ));

                            if fs::write(&temp_file, &modal.content).is_ok() {
                                let original_content = modal.content.clone();
                                let eff =
                                    TransitionEffect::parse(config.settings.transition.as_deref());
                                if eff != TransitionEffect::None && eff != TransitionEffect::Instant
                                {
                                    let _ = guard.draw_with_transition_out(eff, trans_speed, |f| {
                                        menu_view.render(f.area(), f.buffer_mut());
                                    });
                                }
                                {
                                    let _timer_alarm = clock_runtime.arm_background_alarm(
                                        t!("clock.title"),
                                        t!("clock.timer_done"),
                                    );
                                    let _ = guard.suspend(|| {
                                        let mut cmd = Command::new(&editor_bin);
                                        bashmenu_core::apply_runtime_mode_args(&mut cmd);
                                        cmd.arg(&temp_file);
                                        let _ = cmd.status();
                                        Ok(())
                                    });
                                }
                                last_interaction = Instant::now();
                                pending_transition = true;

                                if let Ok(new_content) = fs::read_to_string(&temp_file) {
                                    if new_content != original_content {
                                        match load_notebook(&modal.filepath) {
                                            Ok(mut nb) => {
                                                let disk_content =
                                                    get_note_by_title(&nb, &modal.title)
                                                        .map(|n| n.content)
                                                        .unwrap_or_default();

                                                if disk_content != original_content {
                                                    active_modal = ActiveModal::NoteConflict(
                                                        NoteConflictModal::new(
                                                            &modal.title,
                                                            &modal.filepath,
                                                            &new_content,
                                                            &disk_content,
                                                            &original_content,
                                                        ),
                                                    );
                                                } else {
                                                    add_or_update_note(
                                                        &mut nb,
                                                        NoteItem {
                                                            title: modal.title.clone(),
                                                            content: new_content.clone(),
                                                            ..Default::default()
                                                        },
                                                    );
                                                    if save_notebook_or_toast(
                                                        &modal.filepath,
                                                        &nb,
                                                        &mut toast_rack,
                                                    ) {
                                                        NoteSwapFile::remove(p, &modal.title);
                                                        let sub = build_notebook_submenu(
                                                            &modal.filepath,
                                                            &nb,
                                                        );
                                                        menu_view.reload_current_notebook(
                                                            sub.items,
                                                            Some(modal.title.as_str()),
                                                        );
                                                        modal.content = new_content;
                                                        modal.selected_line = 0;
                                                        modal.scroll_offset = 0;
                                                        sync_manager.schedule_debounced_save();
                                                        toast_rack.add(ToastNotification::new(
                                                            t!("bashmenu.notes_saved_from_editor"),
                                                            Some(t!("common.dialogs.info_title")),
                                                            3.0,
                                                        ));
                                                    }
                                                }
                                            }
                                            Err(e) => {
                                                push_error_toast(
                                                    &mut toast_rack,
                                                    &t!("common.dialogs.error_title"),
                                                    format!("Failed to load notebook: {}", e),
                                                    6.0,
                                                );
                                            }
                                        }
                                    } else {
                                        NoteSwapFile::remove(p, &modal.title);
                                    }
                                } else {
                                    NoteSwapFile::remove(p, &modal.title);
                                }
                                let _ = fs::remove_file(&temp_file);
                            } else {
                                NoteSwapFile::remove(p, &modal.title);
                            }
                            need_redraw = true;
                        }
                        NoteViewerAction::Rename => {
                            active_modal = ActiveModal::RenameNoteTitle(
                                modal.filepath.clone(),
                                modal.title.clone(),
                                InputModal::new(
                                    "Rename Note",
                                    "Enter new note title:",
                                    &modal.title,
                                ),
                            );
                        }
                        NoteViewerAction::Delete => {
                            active_modal = ActiveModal::ConfirmDeleteNote(
                                modal.filepath.clone(),
                                modal.title.clone(),
                                ConfirmModal::new(
                                    "Delete Note",
                                    format!(
                                        "Are you sure you want to delete note '{}'?",
                                        modal.title
                                    ),
                                ),
                            );
                        }
                        NoteViewerAction::None => {}
                    }
                }
                ActiveModal::NoteEditor(modal) => {
                    let action = match ev {
                        Event::Key(key) => modal.handle_key(key.code, key.modifiers),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        Event::Paste(text) => {
                            modal.paste_text(text.as_str());
                            NoteEditorAction::None
                        }
                        _ => NoteEditorAction::None,
                    };
                    match action {
                        NoteEditorAction::Save(saved_content) => {
                            let p = Path::new(&modal.filepath);
                            match load_notebook(modal.filepath.as_str()) {
                                Ok(mut nb) => {
                                    let disk_content = get_note_by_title(&nb, &modal.title)
                                        .map(|n| n.content)
                                        .unwrap_or_default();

                                    if !modal.base_content.is_empty()
                                        && disk_content != modal.base_content
                                    {
                                        active_modal =
                                            ActiveModal::NoteConflict(NoteConflictModal::new(
                                                &modal.title,
                                                &modal.filepath,
                                                &saved_content,
                                                &disk_content,
                                                &modal.base_content,
                                            ));
                                    } else {
                                        add_or_update_note(
                                            &mut nb,
                                            NoteItem {
                                                title: modal.title.clone(),
                                                content: saved_content.clone(),
                                                ..Default::default()
                                            },
                                        );
                                        if save_notebook_or_toast(
                                            modal.filepath.as_str(),
                                            &nb,
                                            &mut toast_rack,
                                        ) {
                                            NoteSwapFile::remove(p, &modal.title);
                                            let sub = build_notebook_submenu(
                                                modal.filepath.as_str(),
                                                &nb,
                                            );
                                            menu_view.reload_current_notebook(
                                                sub.items,
                                                Some(modal.title.as_str()),
                                            );
                                            sync_manager.schedule_debounced_save();
                                            active_modal = ActiveModal::NoteViewer(
                                                NoteViewerModal::new(
                                                    &modal.title,
                                                    &modal.filepath,
                                                    &saved_content,
                                                )
                                                .with_show_completed(modal.viewer_show_completed)
                                                .with_position(
                                                    modal.cursor_row,
                                                    modal.cursor_screen_row(),
                                                ),
                                            );
                                        }
                                    }
                                }
                                Err(e) => {
                                    push_error_toast(
                                        &mut toast_rack,
                                        &t!("common.dialogs.error_title"),
                                        format!("Failed to load notebook: {}", e),
                                        6.0,
                                    );
                                }
                            }
                        }
                        NoteEditorAction::Cancel => {
                            let p = Path::new(&modal.filepath);
                            NoteSwapFile::remove(p, &modal.title);
                            active_modal = ActiveModal::NoteViewer(
                                NoteViewerModal::new(
                                    &modal.title,
                                    &modal.filepath,
                                    &modal.lines.join("\n"),
                                )
                                .with_show_completed(modal.viewer_show_completed)
                                .with_position(modal.cursor_row, modal.cursor_screen_row()),
                            );
                        }
                        NoteEditorAction::MarkdownReference => {
                            let editor_snapshot = modal.clone();
                            active_modal = ActiveModal::NoteMarkdownRef {
                                editor: Box::new(editor_snapshot),
                                help: HelpModal::new(
                                    t!("bashedit.markdown_ref_title"),
                                    &markdown_reference_text(),
                                )
                                .with_last_col_bbcode(true),
                            };
                        }
                        NoteEditorAction::None => {}
                    }
                }
                ActiveModal::NoteMarkdownRef { editor, help } => {
                    let dismissed = match ev {
                        Event::Key(key) => help.handle_key(key.code),
                        Event::Mouse(mouse) => help.handle_mouse(mouse, area),
                        _ => false,
                    };
                    if dismissed {
                        let restored = (**editor).clone();
                        active_modal = ActiveModal::NoteEditor(restored);
                    }
                }
                ActiveModal::NewNoteTitle(filepath, modal) => {
                    let submitted = match ev {
                        Event::Key(key) => modal.handle_key_with_modifiers(key.code, key.modifiers),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        Event::Paste(text) => {
                            modal.paste(text.as_str());
                            None
                        }
                        _ => None,
                    };
                    if let Some(opt_val) = submitted {
                        if let Some(title) = opt_val {
                            let trimmed = title.trim();
                            if !trimmed.is_empty() {
                                active_modal = ActiveModal::NoteEditor(NoteEditorModal::new(
                                    trimmed,
                                    filepath.as_str(),
                                    "",
                                ));
                                continue;
                            }
                        }
                        active_modal = ActiveModal::None;
                    }
                }
                ActiveModal::RenameNoteTitle(filepath, old_title, modal) => {
                    let submitted = match ev {
                        Event::Key(key) => modal.handle_key_with_modifiers(key.code, key.modifiers),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        Event::Paste(text) => {
                            modal.paste(text.as_str());
                            None
                        }
                        _ => None,
                    };
                    if let Some(opt_val) = submitted {
                        if let Some(new_title) = opt_val {
                            let trimmed = new_title.trim();
                            if !trimmed.is_empty() && trimmed != old_title.as_str() {
                                match load_notebook(filepath.as_str()) {
                                    Ok(mut nb) => {
                                        if rename_note(&mut nb, old_title.as_str(), trimmed)
                                            && save_notebook_or_toast(
                                                filepath.as_str(),
                                                &nb,
                                                &mut toast_rack,
                                            )
                                        {
                                            let sub =
                                                build_notebook_submenu(filepath.as_str(), &nb);
                                            menu_view
                                                .reload_current_notebook(sub.items, Some(trimmed));
                                            sync_manager.schedule_debounced_save();
                                        }
                                    }
                                    Err(e) => {
                                        push_error_toast(
                                            &mut toast_rack,
                                            "Notebook Error",
                                            format!("Failed to load notebook: {}", e),
                                            6.0,
                                        );
                                    }
                                }
                            }
                        }
                        active_modal = ActiveModal::None;
                    }
                }
                ActiveModal::ConfirmDeleteNote(filepath, note_title, modal) => {
                    let confirmed = match ev {
                        Event::Key(key) => modal.handle_key(key.code),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        _ => None,
                    };
                    if let Some(choice) = confirmed {
                        if choice.is_yes() {
                            match load_notebook(filepath.as_str()) {
                                Ok(mut nb) => {
                                    let deleted = if sync_manager.should_soft_delete_notes() {
                                        soft_delete_note(&mut nb, note_title.as_str())
                                    } else {
                                        delete_note(&mut nb, note_title.as_str())
                                    };
                                    if deleted
                                        && save_notebook_or_toast(
                                            filepath.as_str(),
                                            &nb,
                                            &mut toast_rack,
                                        )
                                    {
                                        let sub = build_notebook_submenu(filepath.as_str(), &nb);
                                        menu_view.reload_current_notebook(sub.items, None);
                                        sync_manager.schedule_debounced_save();
                                    }
                                }
                                Err(e) => {
                                    push_error_toast(
                                        &mut toast_rack,
                                        "Notebook Error",
                                        format!("Failed to load notebook: {}", e),
                                        6.0,
                                    );
                                }
                            }
                        }
                        active_modal = ActiveModal::None;
                    }
                }
                ActiveModal::NewNotebookFolder {
                    parent_dir,
                    is_root,
                    modal,
                } => {
                    let submitted = match ev {
                        Event::Key(key) => modal.handle_key_with_modifiers(key.code, key.modifiers),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        Event::Paste(text) => {
                            modal.paste(text.as_str());
                            None
                        }
                        _ => None,
                    };
                    if let Some(opt_val) = submitted {
                        if let Some(folder_name) = opt_val {
                            let trimmed = folder_name.trim();
                            if !trimmed.is_empty() {
                                match create_notebook_folder(Path::new(&parent_dir), trimmed) {
                                    Ok(entry) => {
                                        if *is_root {
                                            if let Ok(sub) = build_notebooks_root_submenu(
                                                Path::new(&parent_dir),
                                                menu_view.current_level_title(),
                                            ) {
                                                menu_view.reload_current_notebook(
                                                    sub.items,
                                                    Some(&entry.title),
                                                );
                                            }
                                        } else if let Ok(nb) = load_notebook(parent_dir.as_str()) {
                                            let sub =
                                                build_notebook_submenu(parent_dir.as_str(), &nb);
                                            menu_view.reload_current_notebook(
                                                sub.items,
                                                Some(&entry.title),
                                            );
                                        }
                                    }
                                    Err(e) => {
                                        push_error_toast(
                                            &mut toast_rack,
                                            "Notebook Error",
                                            format!("Failed to create folder: {}", e),
                                            6.0,
                                        );
                                    }
                                }
                            }
                        }
                        active_modal = ActiveModal::None;
                    }
                }
                ActiveModal::RenameNotebookFolder {
                    parent_dir,
                    folder_path,
                    old_title,
                    is_root,
                    modal,
                } => {
                    let submitted = match ev {
                        Event::Key(key) => modal.handle_key_with_modifiers(key.code, key.modifiers),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        Event::Paste(text) => {
                            modal.paste(text.as_str());
                            None
                        }
                        _ => None,
                    };
                    if let Some(opt_val) = submitted {
                        if let Some(new_name) = opt_val {
                            let trimmed = new_name.trim();
                            if !trimmed.is_empty() && trimmed != old_title.as_str() {
                                match rename_notebook_folder(
                                    Path::new(&parent_dir),
                                    Path::new(&folder_path),
                                    trimmed,
                                ) {
                                    Ok(entry) => {
                                        if *is_root {
                                            if let Ok(sub) = build_notebooks_root_submenu(
                                                Path::new(&parent_dir),
                                                menu_view.current_level_title(),
                                            ) {
                                                menu_view.reload_current_notebook(
                                                    sub.items,
                                                    Some(&entry.title),
                                                );
                                            }
                                        } else if let Ok(nb) = load_notebook(parent_dir.as_str()) {
                                            let sub =
                                                build_notebook_submenu(parent_dir.as_str(), &nb);
                                            menu_view.reload_current_notebook(
                                                sub.items,
                                                Some(&entry.title),
                                            );
                                        }
                                    }
                                    Err(e) => {
                                        push_error_toast(
                                            &mut toast_rack,
                                            "Notebook Error",
                                            format!("Failed to rename folder: {}", e),
                                            6.0,
                                        );
                                    }
                                }
                            }
                        }
                        active_modal = ActiveModal::None;
                    }
                }
                ActiveModal::ConfirmDeleteNotebookFolder {
                    parent_dir,
                    folder_path,
                    is_root,
                    modal,
                } => {
                    let confirmed = match ev {
                        Event::Key(key) => modal.handle_key(key.code),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        _ => None,
                    };
                    if let Some(choice) = confirmed {
                        if choice.is_yes() {
                            match delete_notebook_folder(
                                Path::new(&parent_dir),
                                Path::new(&folder_path),
                            ) {
                                Ok(()) => {
                                    if *is_root {
                                        if let Ok(sub) = build_notebooks_root_submenu(
                                            Path::new(&parent_dir),
                                            menu_view.current_level_title(),
                                        ) {
                                            menu_view.reload_current_notebook(sub.items, None);
                                        }
                                    } else if let Ok(nb) = load_notebook(parent_dir.as_str()) {
                                        let sub = build_notebook_submenu(parent_dir.as_str(), &nb);
                                        menu_view.reload_current_notebook(sub.items, None);
                                    }
                                }
                                Err(e) => {
                                    push_error_toast(
                                        &mut toast_rack,
                                        "Notebook Error",
                                        format!("Failed to delete folder: {}", e),
                                        6.0,
                                    );
                                }
                            }
                        }
                        active_modal = ActiveModal::None;
                    }
                }
                ActiveModal::ConfirmItem(item, modal) => {
                    let choice = match ev {
                        Event::Key(key) => modal.handle_key(key.code),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        _ => None,
                    };
                    if let Some(c) = choice {
                        let selected_action = match c {
                            ConfirmChoice::Yes => item.on_yes_action().cloned(),
                            ConfirmChoice::No => item.on_no_action().cloned(),
                            ConfirmChoice::Cancel => None,
                        };
                        let item_label = item.label.clone();
                        let item_interactive = item.interactive;
                        let item_quiet = item.quiet;
                        let item_alt_buffer = item.alt_buffer;
                        let item_start_dir = item.start_dir.clone();
                        active_modal = ActiveModal::None;
                        if let Some(action_obj) = selected_action {
                            match action_obj {
                                ConfirmAction::Simple(cmd) => {
                                    let trimmed = cmd.trim();
                                    if !trimmed.is_empty() {
                                        let next_item = MenuItem {
                                            label: item_label,
                                            action: Some(trimmed.to_string()),
                                            command: Some(trimmed.to_string()),
                                            r#type: MenuItemType::Command,
                                            interactive: item_interactive,
                                            quiet: item_quiet,
                                            alt_buffer: item_alt_buffer,
                                            start_dir: item_start_dir,
                                            ..Default::default()
                                        };
                                        pending_action =
                                            Some(MenuAction::Execute(Box::new(next_item)));
                                    }
                                }
                                ConfirmAction::Structured(details) => {
                                    let act_type = details.r#type.as_deref().unwrap_or("command");
                                    if act_type == "message" {
                                        let msg_title =
                                            details.title.unwrap_or_else(|| "Message".to_string());
                                        let msg_body =
                                            details.message.or(details.prompt).unwrap_or_default();
                                        active_modal = ActiveModal::Message(MessageModal::new(
                                            &msg_title, &msg_body,
                                        ));
                                    } else {
                                        let cmd = details
                                            .action
                                            .or(details.command)
                                            .or(details.script)
                                            .unwrap_or_default();
                                        let trimmed = cmd.trim();
                                        if !trimmed.is_empty() {
                                            let next_item = MenuItem {
                                                label: details.title.unwrap_or(item_label),
                                                action: Some(trimmed.to_string()),
                                                command: Some(trimmed.to_string()),
                                                r#type: if act_type == "script" {
                                                    MenuItemType::Script
                                                } else {
                                                    MenuItemType::Command
                                                },
                                                interactive: item_interactive,
                                                quiet: item_quiet,
                                                alt_buffer: item_alt_buffer,
                                                start_dir: item_start_dir,
                                                extra: details.extra,
                                                ..Default::default()
                                            };
                                            pending_action =
                                                Some(MenuAction::Execute(Box::new(next_item)));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                ActiveModal::ConfirmInjectBlock {
                    modal,
                    target_path,
                    block_to_inject,
                    start_marker,
                    end_marker,
                    block_id,
                    block_present,
                } => {
                    let choice = match ev {
                        Event::Key(key) => modal.handle_key(key.code),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        _ => None,
                    };
                    if let Some(c) = choice {
                        let target_path_clone = target_path.clone();
                        let block_to_inject_clone = block_to_inject.clone();
                        let start_marker_clone = start_marker.clone();
                        let end_marker_clone = end_marker.clone();
                        let block_id_clone = block_id.clone();
                        let is_present = *block_present;
                        active_modal = ActiveModal::None;
                        match c {
                            ConfirmChoice::Yes => {
                                let target_content = if target_path_clone.exists() {
                                    std::fs::read_to_string(&target_path_clone).unwrap_or_default()
                                } else {
                                    String::new()
                                };

                                let new_content = if is_present {
                                    if let (Some(s_idx), Some(e_idx)) = (
                                        target_content.find(start_marker_clone.as_str()),
                                        target_content.find(end_marker_clone.as_str()),
                                    ) {
                                        let e_end = e_idx + end_marker_clone.len();
                                        format!(
                                            "{}{}{}",
                                            &target_content[..s_idx],
                                            block_to_inject_clone.trim(),
                                            &target_content[e_end..]
                                        )
                                    } else {
                                        target_content
                                    }
                                } else {
                                    let mut s = target_content;
                                    if !s.is_empty() && !s.ends_with('\n') {
                                        s.push('\n');
                                    }
                                    s.push_str(block_to_inject_clone.as_str());
                                    s
                                };

                                if let Some(parent) = target_path_clone.parent() {
                                    let _ = std::fs::create_dir_all(parent);
                                }
                                match std::fs::write(&target_path_clone, new_content) {
                                    Ok(_) => {
                                        #[cfg(unix)]
                                        if target_path_clone.extension().and_then(|e| e.to_str())
                                            == Some("sh")
                                            || target_path_clone
                                                .to_string_lossy()
                                                .contains("autoexec.sh")
                                        {
                                            use std::os::unix::fs::PermissionsExt;
                                            let _ = std::fs::set_permissions(
                                                &target_path_clone,
                                                std::fs::Permissions::from_mode(0o755),
                                            );
                                        }
                                        active_modal = ActiveModal::Message(MessageModal::new(
                                            "Success",
                                            format!(
                                                "Code block '{}' installed in:\n{}",
                                                block_id_clone,
                                                target_path_clone.display()
                                            ),
                                        ));
                                    }
                                    Err(e) => {
                                        active_modal = ActiveModal::Message(MessageModal::new(
                                            "Write Error",
                                            format!("Failed to write target file:\n{}", e),
                                        ));
                                    }
                                }
                            }
                            ConfirmChoice::No => {
                                if is_present {
                                    let target_content = if target_path_clone.exists() {
                                        std::fs::read_to_string(&target_path_clone)
                                            .unwrap_or_default()
                                    } else {
                                        String::new()
                                    };
                                    if let (Some(s_idx), Some(e_idx)) = (
                                        target_content.find(start_marker_clone.as_str()),
                                        target_content.find(end_marker_clone.as_str()),
                                    ) {
                                        let e_end = e_idx + end_marker_clone.len();
                                        let mut s_cut = s_idx;
                                        if s_cut > 0
                                            && target_content.as_bytes()[s_cut - 1] == b'\n'
                                        {
                                            s_cut -= 1;
                                        }
                                        let mut e_cut = e_end;
                                        if e_cut < target_content.len()
                                            && target_content.as_bytes()[e_cut] == b'\n'
                                        {
                                            e_cut += 1;
                                        }
                                        let new_content = format!(
                                            "{}{}",
                                            &target_content[..s_cut],
                                            &target_content[e_cut..]
                                        );
                                        match std::fs::write(&target_path_clone, new_content) {
                                            Ok(_) => {
                                                active_modal =
                                                    ActiveModal::Message(MessageModal::new(
                                                        "Success",
                                                        format!(
                                                            "Code block '{}' removed from:\n{}",
                                                            block_id_clone,
                                                            target_path_clone.display()
                                                        ),
                                                    ));
                                            }
                                            Err(e) => {
                                                active_modal =
                                                    ActiveModal::Message(MessageModal::new(
                                                        "Write Error",
                                                        format!(
                                                            "Failed to write target file:\n{}",
                                                            e
                                                        ),
                                                    ));
                                            }
                                        }
                                    }
                                }
                            }
                            ConfirmChoice::Cancel => {}
                        }
                    }
                }
                ActiveModal::Message(modal) => {
                    let dismiss = match ev {
                        Event::Key(key) => modal.handle_key(key.code),
                        Event::Mouse(mouse) => {
                            let is_scroll = matches!(
                                mouse.kind,
                                crossterm::event::MouseEventKind::ScrollUp
                                    | crossterm::event::MouseEventKind::ScrollDown
                            );
                            let prev_scroll = modal.scroll_offset;
                            let d = modal.handle_mouse(mouse, area);
                            if is_scroll && !d && modal.scroll_offset == prev_scroll {
                                need_redraw = prev_need_redraw;
                            }
                            d
                        }
                        _ => false,
                    };
                    if dismiss {
                        active_modal = ActiveModal::None;
                    }
                }
                ActiveModal::ItemMessage(item, modal) => {
                    let is_esc = matches!(ev, Event::Key(key) if key.code == KeyCode::Esc);
                    let dismiss = match ev {
                        Event::Key(key) => modal.handle_key(key.code),
                        Event::Mouse(mouse) => {
                            let is_scroll = matches!(
                                mouse.kind,
                                crossterm::event::MouseEventKind::ScrollUp
                                    | crossterm::event::MouseEventKind::ScrollDown
                            );
                            let prev_scroll = modal.scroll_offset;
                            let d = modal.handle_mouse(mouse, area);
                            if is_scroll && !d && modal.scroll_offset == prev_scroll {
                                need_redraw = prev_need_redraw;
                            }
                            d
                        }
                        _ => false,
                    };
                    if dismiss {
                        let next_item = item.clone();
                        active_modal = ActiveModal::None;
                        if !is_esc && next_item.has_remaining_payload() {
                            pending_action = Some(MenuAction::Execute(next_item));
                        }
                    }
                }
                ActiveModal::RpcMessage(reply_tx, modal) => {
                    let is_esc = matches!(ev, Event::Key(key) if key.code == KeyCode::Esc);
                    let dismiss = match ev {
                        Event::Key(key) => modal.handle_key(key.code),
                        Event::Mouse(mouse) => {
                            let is_scroll = matches!(
                                mouse.kind,
                                crossterm::event::MouseEventKind::ScrollUp
                                    | crossterm::event::MouseEventKind::ScrollDown
                            );
                            let prev_scroll = modal.scroll_offset;
                            let d = modal.handle_mouse(mouse, area);
                            if is_scroll && !d && modal.scroll_offset == prev_scroll {
                                need_redraw = prev_need_redraw;
                            }
                            d
                        }
                        _ => false,
                    };
                    if dismiss {
                        let _ = reply_tx.send(bashmenu_core::UiRpcResponse {
                            ok: !is_esc,
                            value: String::new(),
                            cancelled: is_esc,
                        });
                        active_modal = ActiveModal::None;
                    }
                }
                ActiveModal::RpcParam(reply_tx, modal) => {
                    let submitted = match ev {
                        Event::Key(key) => modal.handle_key_with_modifiers(key.code, key.modifiers),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        Event::Paste(text) => {
                            modal.paste(text.as_str());
                            None
                        }
                        _ => None,
                    };
                    if let Some(opt_val) = submitted {
                        let resp = match opt_val {
                            Some(val) => bashmenu_core::UiRpcResponse {
                                ok: true,
                                value: val,
                                cancelled: false,
                            },
                            None => bashmenu_core::UiRpcResponse {
                                ok: false,
                                value: String::new(),
                                cancelled: true,
                            },
                        };
                        let _ = reply_tx.send(resp);
                        active_modal = ActiveModal::None;
                    }
                }
                ActiveModal::InteractiveForm { modal, .. } => {
                    let action = match ev {
                        Event::Key(key) => modal.handle_key_with_modifiers(key.code, key.modifiers),
                        Event::Mouse(mouse) => {
                            let is_scroll = matches!(
                                mouse.kind,
                                crossterm::event::MouseEventKind::ScrollUp
                                    | crossterm::event::MouseEventKind::ScrollDown
                            );
                            let before = if is_scroll {
                                Some(modal.scroll_snapshot())
                            } else {
                                None
                            };
                            let act = modal.handle_mouse(mouse, area);
                            if let Some(prev_snap) = before {
                                if act.is_none() && modal.scroll_snapshot() == prev_snap {
                                    need_redraw = prev_need_redraw;
                                }
                            }
                            act
                        }
                        Event::Paste(text) => {
                            modal.paste(text.as_str());
                            None
                        }
                        _ => None,
                    };
                    if let Some(act) = action {
                        if imh_in_place_run.is_active() {
                            active_interactive_md = None;
                            imh_in_place_run = ImhInPlaceRunMode::None;
                        }
                        if let ActiveModal::InteractiveForm {
                            mut modal,
                            reserved_scripts,
                            frontmatter,
                            fallback_title,
                        } = std::mem::replace(&mut active_modal, ActiveModal::None)
                        {
                            match act {
                                bashmenu_tui::InteractiveFormAction::Continue {
                                    action,
                                    args,
                                    vars,
                                } => {
                                    let script_opt = match action.as_deref() {
                                        Some(id) => match reserved_scripts.get(id).cloned() {
                                            Some(s) => Some((id.to_string(), s)),
                                            None => {
                                                push_error_toast(
                                                    &mut toast_rack,
                                                    "Interactive Markdown",
                                                    format!("Unknown action block '{id}'"),
                                                    5.0,
                                                );
                                                None
                                            }
                                        },
                                        None => None,
                                    };
                                    if let Some((block_id, script)) = script_opt {
                                        match ui_rpc::spawn_reserved_script_block(
                                            script,
                                            frontmatter.clone(),
                                            fallback_title.clone(),
                                            ui_rpc::current_bashmenu_exe(),
                                            vars,
                                            args,
                                        ) {
                                            Ok(session) => {
                                                let post_nav = if modal.has_next_page() {
                                                    PostScriptNav::AdvanceOrClose
                                                } else {
                                                    PostScriptNav::Close
                                                };
                                                active_interactive_md = Some(session);
                                                suspended_interactive_form =
                                                    Some(SuspendedInteractiveForm {
                                                        modal,
                                                        reserved_scripts,
                                                        frontmatter,
                                                        fallback_title,
                                                        post_nav,
                                                        running_block_id: Some(block_id),
                                                        is_auto_run: false,
                                                        pending_runs:
                                                            std::collections::VecDeque::new(),
                                                    });
                                            }
                                            Err(err) => {
                                                active_modal =
                                                    ActiveModal::Message(MessageModal::new(
                                                        "Interactive Markdown Error",
                                                        err.to_string(),
                                                    ));
                                            }
                                        }
                                    } else if modal.advance_page() {
                                        activate_or_run_form_page(
                                            modal,
                                            reserved_scripts,
                                            frontmatter,
                                            fallback_title,
                                            std::collections::VecDeque::new(),
                                            &mut active_modal,
                                            &mut active_interactive_md,
                                            &mut suspended_interactive_form,
                                            &mut toast_rack,
                                        );
                                    }
                                }
                                bashmenu_tui::InteractiveFormAction::RunInPlace {
                                    action,
                                    args,
                                    vars,
                                } => {
                                    let script_opt = match action.as_deref() {
                                        Some(id) => match reserved_scripts.get(id).cloned() {
                                            Some(s) => Some((id.to_string(), s)),
                                            None => {
                                                push_error_toast(
                                                    &mut toast_rack,
                                                    "Interactive Markdown",
                                                    format!("Unknown action block '{id}'"),
                                                    5.0,
                                                );
                                                None
                                            }
                                        },
                                        None => None,
                                    };
                                    if let Some((block_id, script)) = script_opt {
                                        match ui_rpc::spawn_reserved_script_block(
                                            script,
                                            frontmatter.clone(),
                                            fallback_title.clone(),
                                            ui_rpc::current_bashmenu_exe(),
                                            vars,
                                            args,
                                        ) {
                                            Ok(session) => {
                                                active_interactive_md = Some(session);
                                                imh_in_place_run =
                                                    ImhInPlaceRunMode::ManualAction { block_id };
                                                active_modal = ActiveModal::InteractiveForm {
                                                    modal,
                                                    reserved_scripts,
                                                    frontmatter,
                                                    fallback_title,
                                                };
                                            }
                                            Err(err) => {
                                                active_modal =
                                                    ActiveModal::Message(MessageModal::new(
                                                        "Interactive Markdown Error",
                                                        err.to_string(),
                                                    ));
                                            }
                                        }
                                    } else {
                                        active_modal = ActiveModal::InteractiveForm {
                                            modal,
                                            reserved_scripts,
                                            frontmatter,
                                            fallback_title,
                                        };
                                    }
                                }
                                bashmenu_tui::InteractiveFormAction::NavigateBack {
                                    action,
                                    args,
                                    vars,
                                } => {
                                    let script_opt = match action.as_deref() {
                                        Some(id) => match reserved_scripts.get(id).cloned() {
                                            Some(s) => Some((id.to_string(), s)),
                                            None => {
                                                push_error_toast(
                                                    &mut toast_rack,
                                                    "Interactive Markdown",
                                                    format!("Unknown action block '{id}'"),
                                                    5.0,
                                                );
                                                None
                                            }
                                        },
                                        None => None,
                                    };
                                    if let Some((block_id, script)) = script_opt {
                                        match ui_rpc::spawn_reserved_script_block(
                                            script,
                                            frontmatter.clone(),
                                            fallback_title.clone(),
                                            ui_rpc::current_bashmenu_exe(),
                                            vars,
                                            args,
                                        ) {
                                            Ok(session) => {
                                                active_interactive_md = Some(session);
                                                suspended_interactive_form =
                                                    Some(SuspendedInteractiveForm {
                                                        modal,
                                                        reserved_scripts,
                                                        frontmatter,
                                                        fallback_title,
                                                        post_nav: PostScriptNav::PrevPage,
                                                        running_block_id: Some(block_id),
                                                        is_auto_run: false,
                                                        pending_runs:
                                                            std::collections::VecDeque::new(),
                                                    });
                                            }
                                            Err(err) => {
                                                active_modal =
                                                    ActiveModal::Message(MessageModal::new(
                                                        "Interactive Markdown Error",
                                                        err.to_string(),
                                                    ));
                                            }
                                        }
                                    } else {
                                        modal.prev_page();
                                        activate_or_run_form_page(
                                            modal,
                                            reserved_scripts,
                                            frontmatter,
                                            fallback_title,
                                            std::collections::VecDeque::new(),
                                            &mut active_modal,
                                            &mut active_interactive_md,
                                            &mut suspended_interactive_form,
                                            &mut toast_rack,
                                        );
                                    }
                                }
                                bashmenu_tui::InteractiveFormAction::NavigateForward {
                                    action,
                                    args,
                                    vars,
                                } => {
                                    let script_opt = match action.as_deref() {
                                        Some(id) => match reserved_scripts.get(id).cloned() {
                                            Some(s) => Some((id.to_string(), s)),
                                            None => {
                                                push_error_toast(
                                                    &mut toast_rack,
                                                    "Interactive Markdown",
                                                    format!("Unknown action block '{id}'"),
                                                    5.0,
                                                );
                                                None
                                            }
                                        },
                                        None => None,
                                    };
                                    if let Some((block_id, script)) = script_opt {
                                        match ui_rpc::spawn_reserved_script_block(
                                            script,
                                            frontmatter.clone(),
                                            fallback_title.clone(),
                                            ui_rpc::current_bashmenu_exe(),
                                            vars,
                                            args,
                                        ) {
                                            Ok(session) => {
                                                active_interactive_md = Some(session);
                                                suspended_interactive_form =
                                                    Some(SuspendedInteractiveForm {
                                                        modal,
                                                        reserved_scripts,
                                                        frontmatter,
                                                        fallback_title,
                                                        post_nav: PostScriptNav::NextPage,
                                                        running_block_id: Some(block_id),
                                                        is_auto_run: false,
                                                        pending_runs:
                                                            std::collections::VecDeque::new(),
                                                    });
                                            }
                                            Err(err) => {
                                                active_modal =
                                                    ActiveModal::Message(MessageModal::new(
                                                        "Interactive Markdown Error",
                                                        err.to_string(),
                                                    ));
                                            }
                                        }
                                    } else {
                                        modal.advance_page();
                                        activate_or_run_form_page(
                                            modal,
                                            reserved_scripts,
                                            frontmatter,
                                            fallback_title,
                                            std::collections::VecDeque::new(),
                                            &mut active_modal,
                                            &mut active_interactive_md,
                                            &mut suspended_interactive_form,
                                            &mut toast_rack,
                                        );
                                    }
                                }
                                bashmenu_tui::InteractiveFormAction::NavigateToPage {
                                    page_id,
                                    action,
                                    args,
                                    vars,
                                } => {
                                    let script_opt = match action.as_deref() {
                                        Some(id) => match reserved_scripts.get(id).cloned() {
                                            Some(s) => Some((id.to_string(), s)),
                                            None => {
                                                push_error_toast(
                                                    &mut toast_rack,
                                                    "Interactive Markdown",
                                                    format!("Unknown action block '{id}'"),
                                                    5.0,
                                                );
                                                None
                                            }
                                        },
                                        None => None,
                                    };
                                    if let Some((block_id, script)) = script_opt {
                                        match ui_rpc::spawn_reserved_script_block(
                                            script,
                                            frontmatter.clone(),
                                            fallback_title.clone(),
                                            ui_rpc::current_bashmenu_exe(),
                                            vars,
                                            args,
                                        ) {
                                            Ok(session) => {
                                                active_interactive_md = Some(session);
                                                suspended_interactive_form =
                                                    Some(SuspendedInteractiveForm {
                                                        modal,
                                                        reserved_scripts,
                                                        frontmatter,
                                                        fallback_title,
                                                        post_nav: PostScriptNav::GoToPage(page_id),
                                                        running_block_id: Some(block_id),
                                                        is_auto_run: false,
                                                        pending_runs:
                                                            std::collections::VecDeque::new(),
                                                    });
                                            }
                                            Err(err) => {
                                                active_modal =
                                                    ActiveModal::Message(MessageModal::new(
                                                        "Interactive Markdown Error",
                                                        err.to_string(),
                                                    ));
                                            }
                                        }
                                    } else {
                                        if !modal.go_to_page_id(&page_id) {
                                            push_error_toast(
                                                &mut toast_rack,
                                                "Interactive Markdown",
                                                format!("Unknown page '{page_id}'"),
                                                5.0,
                                            );
                                        }
                                        activate_or_run_form_page(
                                            modal,
                                            reserved_scripts,
                                            frontmatter,
                                            fallback_title,
                                            std::collections::VecDeque::new(),
                                            &mut active_modal,
                                            &mut active_interactive_md,
                                            &mut suspended_interactive_form,
                                            &mut toast_rack,
                                        );
                                    }
                                }
                                bashmenu_tui::InteractiveFormAction::ClipboardCopy {
                                    data,
                                    action,
                                    args,
                                    vars,
                                } => {
                                    bashmenu_tui::set_clipboard_text(&data);
                                    toast_rack.add(ToastNotification {
                                        message: "Copied to clipboard".to_string(),
                                        title: Some("Clipboard".to_string()),
                                        severity: ToastSeverity::Information,
                                        timeout_secs: 2.5,
                                    });
                                    let script_opt = match action.as_deref() {
                                        Some(id) => match reserved_scripts.get(id).cloned() {
                                            Some(s) => Some((id.to_string(), s)),
                                            None => {
                                                push_error_toast(
                                                    &mut toast_rack,
                                                    "Interactive Markdown",
                                                    format!("Unknown action block '{id}'"),
                                                    5.0,
                                                );
                                                None
                                            }
                                        },
                                        None => None,
                                    };
                                    if let Some((block_id, script)) = script_opt {
                                        match ui_rpc::spawn_reserved_script_block(
                                            script,
                                            frontmatter.clone(),
                                            fallback_title.clone(),
                                            ui_rpc::current_bashmenu_exe(),
                                            vars,
                                            args,
                                        ) {
                                            Ok(session) => {
                                                active_interactive_md = Some(session);
                                                imh_in_place_run =
                                                    ImhInPlaceRunMode::ManualAction { block_id };
                                                active_modal = ActiveModal::InteractiveForm {
                                                    modal,
                                                    reserved_scripts,
                                                    frontmatter,
                                                    fallback_title,
                                                };
                                            }
                                            Err(err) => {
                                                active_modal =
                                                    ActiveModal::Message(MessageModal::new(
                                                        "Interactive Markdown Error",
                                                        err.to_string(),
                                                    ));
                                            }
                                        }
                                    } else {
                                        active_modal = ActiveModal::InteractiveForm {
                                            modal,
                                            reserved_scripts,
                                            frontmatter,
                                            fallback_title,
                                        };
                                    }
                                }
                                bashmenu_tui::InteractiveFormAction::Cancel {
                                    action,
                                    args,
                                    vars,
                                } => {
                                    if standalone_imarkdown {
                                        standalone_cancelled = true;
                                    }
                                    if let Some(id) = action.as_deref() {
                                        if let Some(script) = reserved_scripts.get(id).cloned() {
                                            match ui_rpc::spawn_reserved_script_block(
                                                script,
                                                frontmatter.clone(),
                                                fallback_title.clone(),
                                                ui_rpc::current_bashmenu_exe(),
                                                vars,
                                                args,
                                            ) {
                                                Ok(session) => {
                                                    active_interactive_md = Some(session);
                                                    suspended_interactive_form =
                                                        Some(SuspendedInteractiveForm {
                                                            modal,
                                                            reserved_scripts,
                                                            frontmatter,
                                                            fallback_title,
                                                            post_nav: PostScriptNav::Close,
                                                            running_block_id: Some(id.to_string()),
                                                            is_auto_run: false,
                                                            pending_runs:
                                                                std::collections::VecDeque::new(),
                                                        });
                                                }
                                                Err(err) => {
                                                    active_modal =
                                                        ActiveModal::Message(MessageModal::new(
                                                            "Interactive Markdown Error",
                                                            err.to_string(),
                                                        ));
                                                }
                                            }
                                        } else {
                                            push_error_toast(
                                                &mut toast_rack,
                                                "Interactive Markdown",
                                                format!("Unknown action block '{id}'"),
                                                5.0,
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                ActiveModal::Toggle(key_path, modal) => {
                    let choice = match ev {
                        Event::Key(key) => modal.handle_key(key.code),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        _ => None,
                    };
                    if let Some(c) = choice {
                        if c == ToggleChoice::True || c == ToggleChoice::False {
                            let val = c == ToggleChoice::True;
                            config.set_value(key_path.as_str(), serde_json::Value::Bool(val));
                            save_config_or_toast(&config_path, &config, &mut toast_rack);
                            menu_view.set_config(config.clone());
                            if key_path == "settings.use_nerd_fonts" {
                                let unf = effective_use_nerd_fonts(
                                    &config,
                                    on_linux_console,
                                    guard.has_framebuffer(),
                                    guard.has_framebuffer_nerd_font(),
                                );
                                use_nerd = unf;
                                menu_view.set_use_nerd_fonts(unf);
                                menu_view.set_sync_badge(sync_manager.badge_text(use_nerd));
                                let resolved_t =
                                    if bashmenu_core::is_default_theme_spec(&active_theme_name) {
                                        None
                                    } else {
                                        themes.get(&active_theme_name)
                                    };
                                (styles, modal_styles, toast_styles) = resolve_bashmenu_styles(
                                    resolved_t,
                                    use_nerd,
                                    config.settings.toast_timeout,
                                );
                                menu_view.set_styles(styles.clone());
                                let (new_layout, layout_warn) =
                                    resolve_layout(&config, themes.get(&active_theme_name));
                                active_layout_name = new_layout.name.clone();
                                menu_view.set_layout(new_layout);
                                if let Some(warn_msg) = layout_warn {
                                    push_error_toast(&mut toast_rack, "Layout", warn_msg, 6.0);
                                }
                            }
                            if matches!(
                                key_path.as_str(),
                                "settings.display_indicators"
                                    | "settings.display_icons"
                                    | "settings.display_shortcuts"
                                    | "settings.display_dividers"
                            ) {
                                let resolved_t =
                                    if bashmenu_core::is_default_theme_spec(&active_theme_name) {
                                        None
                                    } else {
                                        themes.get(&active_theme_name)
                                    };
                                apply_menu_display_flags(&mut menu_view, &config, resolved_t);
                            }
                            if key_path == "settings.status_gutter" {
                                let resolved_t =
                                    if bashmenu_core::is_default_theme_spec(&active_theme_name) {
                                        None
                                    } else {
                                        themes.get(&active_theme_name)
                                    };
                                let new_gutter =
                                    config.resolve_status_gutter(resolved_t).unwrap_or("");
                                let mut ctx = make_macro_ctx!(&config);
                                ctx.window_width = size.width as usize;
                                ctx.window_height = size.height as usize;
                                ctx.screen_width = size.width as usize;
                                let gutter_str = interpolate_placeholders(new_gutter, &ctx);
                                cached_base_gutter = gutter_str.clone();
                                menu_view.set_status_gutter(gutter_str);
                            }
                        }
                        active_modal = ActiveModal::None;
                    }
                }
                ActiveModal::ConfigInput(key_path, modal) => {
                    let submitted = match ev {
                        Event::Key(key) => modal.handle_key_with_modifiers(key.code, key.modifiers),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        Event::Paste(text) => {
                            modal.paste(text.as_str());
                            None
                        }
                        _ => None,
                    };
                    if let Some(opt_val) = submitted {
                        if let Some(new_val) = opt_val {
                            let trimmed = new_val.trim();
                            let parsed: serde_json::Value = if trimmed.eq_ignore_ascii_case("true")
                            {
                                serde_json::Value::Bool(true)
                            } else if trimmed.eq_ignore_ascii_case("false") {
                                serde_json::Value::Bool(false)
                            } else if let Ok(num) = trimmed.parse::<i64>() {
                                serde_json::Value::Number(serde_json::Number::from(num))
                            } else if let Ok(f) = trimmed.parse::<f64>() {
                                serde_json::to_value(f).unwrap_or_else(|_| {
                                    serde_json::Value::String(trimmed.to_string())
                                })
                            } else {
                                serde_json::Value::String(trimmed.to_string())
                            };
                            config.set_value(key_path.as_str(), parsed);
                            save_config_or_toast(&config_path, &config, &mut toast_rack);
                            menu_view.set_config(config.clone());
                            if key_path == "settings.toast_timeout"
                                || key_path == "settings.toast.timeout"
                                || key_path == "app.settings.toast_timeout"
                                || key_path == "app.settings.toast.timeout"
                            {
                                let resolved_t =
                                    if bashmenu_core::is_default_theme_spec(&active_theme_name) {
                                        None
                                    } else {
                                        themes.get(&active_theme_name)
                                    };
                                (styles, modal_styles, toast_styles) = resolve_bashmenu_styles(
                                    resolved_t,
                                    use_nerd,
                                    config.settings.toast_timeout,
                                );
                                menu_view.set_styles(styles.clone());
                                let (new_layout, layout_warn) =
                                    resolve_layout(&config, themes.get(&active_theme_name));
                                active_layout_name = new_layout.name.clone();
                                menu_view.set_layout(new_layout);
                                if let Some(warn_msg) = layout_warn {
                                    push_error_toast(&mut toast_rack, "Layout", warn_msg, 6.0);
                                }
                            }
                            if matches!(
                                key_path.as_str(),
                                "settings.display_indicators"
                                    | "settings.display_icons"
                                    | "settings.display_shortcuts"
                                    | "settings.display_dividers"
                            ) {
                                let resolved_t =
                                    if bashmenu_core::is_default_theme_spec(&active_theme_name) {
                                        None
                                    } else {
                                        themes.get(&active_theme_name)
                                    };
                                apply_menu_display_flags(&mut menu_view, &config, resolved_t);
                            }
                            if key_path == "settings.status_gutter" {
                                let resolved_t =
                                    if bashmenu_core::is_default_theme_spec(&active_theme_name) {
                                        None
                                    } else {
                                        themes.get(&active_theme_name)
                                    };
                                let new_gutter =
                                    config.resolve_status_gutter(resolved_t).unwrap_or("");
                                let mut ctx = make_macro_ctx!(&config);
                                ctx.window_width = size.width as usize;
                                ctx.window_height = size.height as usize;
                                ctx.screen_width = size.width as usize;
                                let gutter_str = interpolate_placeholders(new_gutter, &ctx);
                                cached_base_gutter = gutter_str.clone();
                                menu_view.set_status_gutter(gutter_str);
                            }
                        }
                        active_modal = ActiveModal::None;
                    }
                }
                ActiveModal::ParamInput(item, modal) => {
                    let submitted = match ev {
                        Event::Key(key) => modal.handle_key_with_modifiers(key.code, key.modifiers),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        Event::Paste(text) => {
                            modal.paste(text.as_str());
                            None
                        }
                        _ => None,
                    };
                    if let Some(opt_val) = submitted {
                        if let Some(val) = opt_val {
                            let mut ctx = make_macro_ctx!(&config);
                            ctx.window_width = size.width as usize;
                            ctx.window_height = size.height as usize;
                            ctx.screen_width = size.width as usize;

                            let mut resolved_item = item.clone();
                            resolved_item.interpolate_template_macros(&ctx);
                            resolved_item.apply_param_placeholder(&val);
                            active_modal = ActiveModal::None;
                            pending_action = Some(MenuAction::Execute(resolved_item));
                        } else {
                            active_modal = ActiveModal::None;
                        }
                    }
                }
                ActiveModal::Radio(key_path, modal) => {
                    let submitted = match ev {
                        Event::Key(key) => modal.handle_key(key.code),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        _ => None,
                    };
                    if let Some(opt_val) = submitted {
                        if let Some(selected) = opt_val {
                            if (key_path == "settings.framebuffer_font"
                                || key_path == "app.settings.framebuffer_font")
                                && selected == "__browse__"
                            {
                                let start_dir = config
                                    .settings
                                    .framebuffer_font
                                    .as_deref()
                                    .map(str::trim)
                                    .filter(|s| {
                                        !s.is_empty()
                                            && !s.eq_ignore_ascii_case("auto")
                                            && !s.eq_ignore_ascii_case("none")
                                    })
                                    .map(PathBuf::from)
                                    .and_then(|p| p.parent().map(Path::to_path_buf))
                                    .filter(|p| p.is_dir())
                                    .unwrap_or_else(|| make_macro_ctx!(&config).fonts_dir());
                                let picker = FilePickerModal::new(
                                    "Select Nerd Font .ttf/.otf (/dev/fb0 framebuffer mode only)",
                                    &start_dir,
                                    false,
                                );
                                active_modal = ActiveModal::FramebufferFontPicker(picker);
                                continue;
                            }
                            config.set_value(
                                key_path.as_str(),
                                serde_json::Value::String(selected.clone()),
                            );
                            save_config_or_toast(&config_path, &config, &mut toast_rack);
                            menu_view.set_config(config.clone());
                            if key_path == "settings.locale"
                                || key_path == "app.settings.locale"
                                || key_path == "locale"
                            {
                                let clean = if selected.eq_ignore_ascii_case("auto") {
                                    "auto"
                                } else {
                                    &selected
                                };
                                let _ = bashmenu_core::set_locale(clean);
                                if let Ok(new_menu) = load_menu(&menu_path) {
                                    menu_view.reload_menu(new_menu);
                                }
                                toast_rack.add(ToastNotification {
                                    title: Some(t!("common.status.saved")),
                                    message: format!("Locale: {}", clean),
                                    severity: ToastSeverity::Information,
                                    timeout_secs: 2.0,
                                });
                            }
                            if key_path == "settings.framebuffer"
                                || key_path == "app.settings.framebuffer"
                            {
                                let fb_m = config.settings.framebuffer.as_deref().unwrap_or("auto");
                                let use_img = cli.image || fb_m == "image";
                                let force_fb_now = std::env::var("BASHMENU_FORCE_FB").as_deref()
                                    == Ok("1")
                                    || (fb_m == "true" && !in_desktop_term);
                                let want_fb = fb_m != "false"
                                    && is_framebuffer_available()
                                    && (force_fb_now || on_linux_console);
                                if want_fb {
                                    if !guard.has_framebuffer() {
                                        if let Some(mut new_fb) = FramebufferDevice::open() {
                                            new_fb.set_font(
                                                config.settings.framebuffer_font.as_deref(),
                                            );
                                            new_fb.set_image_mode(use_img);
                                            let wp_cfg = config
                                                .resolve_wallpaper(themes.get(&active_theme_name));
                                            new_fb
                                                .set_wallpaper(wp_cfg.as_ref(), styles.background);
                                            guard.set_framebuffer(Some(new_fb));
                                        } else if bashmenu_tui::is_framebuffer_permission_denied() {
                                            toast_rack.add(ToastNotification::new(
                                                t!("bashmenu.toast_fb_perm_msg"),
                                                Some(t!("bashmenu.toast_fb_perm_title")),
                                                5.0,
                                            ));
                                        }
                                    } else if let Some(fb) = guard.framebuffer_mut() {
                                        fb.set_image_mode(use_img);
                                        let wp_cfg = config
                                            .resolve_wallpaper(themes.get(&active_theme_name));
                                        fb.set_wallpaper(wp_cfg.as_ref(), styles.background);
                                    }
                                    menu_view.set_framebuffer_image_mode(
                                        guard.has_framebuffer() && use_img,
                                    );
                                } else {
                                    guard.set_framebuffer(None);
                                    menu_view.set_framebuffer_image_mode(false);
                                    guard.request_clear();
                                    if (fb_m == "true" || fb_m == "image") && in_desktop_term {
                                        toast_rack.add(ToastNotification::new(
                                            t!("bashmenu.toast_fb_desktop_guard_msg"),
                                            Some(t!("bashmenu.toast_fb_desktop_guard_title")),
                                            4.5,
                                        ));
                                    }
                                }
                                let unf = effective_use_nerd_fonts(
                                    &config,
                                    on_linux_console,
                                    guard.has_framebuffer(),
                                    guard.has_framebuffer_nerd_font(),
                                );
                                if unf != use_nerd {
                                    use_nerd = unf;
                                    menu_view.set_use_nerd_fonts(use_nerd);
                                    menu_view.set_sync_badge(sync_manager.badge_text(use_nerd));
                                    let resolved_t =
                                        if bashmenu_core::is_default_theme_spec(&active_theme_name)
                                        {
                                            None
                                        } else {
                                            themes.get(&active_theme_name)
                                        };
                                    (styles, modal_styles, toast_styles) = resolve_bashmenu_styles(
                                        resolved_t,
                                        use_nerd,
                                        config.settings.toast_timeout,
                                    );
                                    menu_view.set_styles(styles.clone());
                                }
                            }
                            if key_path == "settings.framebuffer_font"
                                || key_path == "app.settings.framebuffer_font"
                            {
                                if let Some(fb) = guard.framebuffer_mut() {
                                    fb.set_font(config.settings.framebuffer_font.as_deref());
                                }
                                let unf = effective_use_nerd_fonts(
                                    &config,
                                    on_linux_console,
                                    guard.has_framebuffer(),
                                    guard.has_framebuffer_nerd_font(),
                                );
                                if unf != use_nerd {
                                    use_nerd = unf;
                                    menu_view.set_use_nerd_fonts(use_nerd);
                                    menu_view.set_sync_badge(sync_manager.badge_text(use_nerd));
                                    let resolved_t =
                                        if bashmenu_core::is_default_theme_spec(&active_theme_name)
                                        {
                                            None
                                        } else {
                                            themes.get(&active_theme_name)
                                        };
                                    (styles, modal_styles, toast_styles) = resolve_bashmenu_styles(
                                        resolved_t,
                                        use_nerd,
                                        config.settings.toast_timeout,
                                    );
                                    menu_view.set_styles(styles.clone());
                                }
                            }
                        }
                        active_modal = ActiveModal::None;
                    }
                }
                ActiveModal::ItemFilePicker(item, is_dir, modal) => {
                    let chosen = match ev {
                        Event::Key(key) => modal.handle_key_with_modifiers(key.code, key.modifiers),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        Event::Paste(text) => {
                            modal.handle_paste(text.as_str());
                            None
                        }
                        _ => None,
                    };
                    if let Some(opt_path) = chosen {
                        if let Some(target_path) = opt_path {
                            let mut ctx = make_macro_ctx!(&config);
                            ctx.window_width = size.width as usize;
                            ctx.window_height = size.height as usize;
                            ctx.screen_width = size.width as usize;

                            let mut resolved_item = item.clone();
                            resolved_item.interpolate_template_macros(&ctx);
                            resolved_item.apply_picker_result(&target_path, *is_dir, Some(&ctx));
                            active_modal = ActiveModal::None;
                            pending_action = Some(MenuAction::Execute(resolved_item));
                        } else {
                            active_modal = ActiveModal::None;
                        }
                    }
                }
                ActiveModal::ExportConfigPicker(modal) => {
                    let chosen = match ev {
                        Event::Key(key) => modal.handle_key_with_modifiers(key.code, key.modifiers),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        Event::Paste(text) => {
                            modal.handle_paste(text.as_str());
                            None
                        }
                        _ => None,
                    };
                    if let Some(opt_path) = chosen {
                        active_modal = ActiveModal::None;
                        if let Some(mut dest) = opt_path {
                            if dest.extension().is_none() {
                                dest.set_extension("zip");
                            }
                            match bashmenu_core::export_config_bundle(&active_config_dir, &dest) {
                                Ok(report) => {
                                    toast_rack.add(ToastNotification {
                                        title: Some("Export Configuration".to_string()),
                                        message: format!(
                                            "Exported {} file(s) to {}",
                                            report.file_count,
                                            report.archive_path.display()
                                        ),
                                        severity: ToastSeverity::Information,
                                        timeout_secs: config.settings.toast_timeout.unwrap_or(5.0),
                                    });
                                }
                                Err(e) => {
                                    push_error_toast(
                                        &mut toast_rack,
                                        "Export Failed",
                                        e.to_string(),
                                        6.0,
                                    );
                                }
                            }
                        }
                    }
                }
                ActiveModal::ImportConfigPicker(modal) => {
                    let chosen = match ev {
                        Event::Key(key) => modal.handle_key_with_modifiers(key.code, key.modifiers),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        Event::Paste(text) => {
                            modal.handle_paste(text.as_str());
                            None
                        }
                        _ => None,
                    };
                    if let Some(opt_path) = chosen {
                        if let Some(src_path) = opt_path {
                            match bashmenu_core::inspect_config_bundle(&src_path) {
                                Ok(count) => {
                                    let msg = format!(
                                        "Continuing will overwrite all existing settings and files in:\n{}\n\nArchive contains {} file(s). Continue?",
                                        active_config_dir.display(),
                                        count
                                    );
                                    active_modal = ActiveModal::ConfirmImportConfig(
                                        src_path,
                                        ConfirmModal::new("Import Configuration", msg),
                                    );
                                }
                                Err(e) => {
                                    active_modal = ActiveModal::None;
                                    push_error_toast(
                                        &mut toast_rack,
                                        "Invalid Backup Archive",
                                        e.to_string(),
                                        6.0,
                                    );
                                }
                            }
                        } else {
                            active_modal = ActiveModal::None;
                        }
                    }
                }
                ActiveModal::FramebufferFontPicker(modal) => {
                    let chosen = match ev {
                        Event::Key(key) => modal.handle_key_with_modifiers(key.code, key.modifiers),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        Event::Paste(text) => {
                            modal.handle_paste(text.as_str());
                            None
                        }
                        _ => None,
                    };
                    if let Some(opt_path) = chosen {
                        if let Some(font_path) = opt_path {
                            let path_str = font_path.to_string_lossy().to_string();
                            config.set_value(
                                "settings.framebuffer_font",
                                serde_json::Value::String(path_str),
                            );
                            save_config_or_toast(&config_path, &config, &mut toast_rack);
                            menu_view.set_config(config.clone());
                            if let Some(fb) = guard.framebuffer_mut() {
                                fb.set_font(config.settings.framebuffer_font.as_deref());
                            }
                            let unf = effective_use_nerd_fonts(
                                &config,
                                on_linux_console,
                                guard.has_framebuffer(),
                                guard.has_framebuffer_nerd_font(),
                            );
                            if unf != use_nerd {
                                use_nerd = unf;
                                menu_view.set_use_nerd_fonts(use_nerd);
                                menu_view.set_sync_badge(sync_manager.badge_text(use_nerd));
                                let resolved_t =
                                    if bashmenu_core::is_default_theme_spec(&active_theme_name) {
                                        None
                                    } else {
                                        themes.get(&active_theme_name)
                                    };
                                (styles, modal_styles, toast_styles) = resolve_bashmenu_styles(
                                    resolved_t,
                                    use_nerd,
                                    config.settings.toast_timeout,
                                );
                                menu_view.set_styles(styles.clone());
                            }
                        }
                        active_modal = ActiveModal::None;
                    }
                }
                ActiveModal::ConfirmImportConfig(src_path, modal) => {
                    let choice = match ev {
                        Event::Key(key) => modal.handle_key(key.code),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        _ => None,
                    };
                    if let Some(c) = choice {
                        let import_path = src_path.clone();
                        active_modal = ActiveModal::None;
                        if c.is_yes() {
                            match bashmenu_core::import_config_bundle(
                                &import_path,
                                &active_config_dir,
                            ) {
                                Ok(report) => {
                                    toast_rack.add(ToastNotification {
                                        title: Some("Import Configuration".to_string()),
                                        message: format!(
                                            "Imported {} file(s) from {}",
                                            report.file_count,
                                            report.archive_path.display()
                                        ),
                                        severity: ToastSeverity::Information,
                                        timeout_secs: config.settings.toast_timeout.unwrap_or(5.0),
                                    });
                                    pending_action = Some(MenuAction::Reload);
                                }
                                Err(e) => {
                                    push_error_toast(
                                        &mut toast_rack,
                                        "Import Failed",
                                        e.to_string(),
                                        6.0,
                                    );
                                }
                            }
                        }
                    }
                }
                ActiveModal::StreamOutput(modal) => {
                    let action = match ev {
                        Event::Key(key) => modal.handle_key(key),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        Event::Paste(text) => {
                            modal.handle_paste(&text);
                            StreamOutputAction::None
                        }
                        Event::Resize(w, h) => {
                            modal.resize_for_area(ratatui::layout::Rect::new(0, 0, w, h));
                            StreamOutputAction::None
                        }
                        _ => StreamOutputAction::None,
                    };
                    if action == StreamOutputAction::Close {
                        active_modal = ActiveModal::None;
                        last_interaction = Instant::now();
                    }
                }
                ActiveModal::NoteConflict(modal) => {
                    let choice = match ev {
                        Event::Key(key) => modal.handle_key(key.code),
                        Event::Mouse(mouse) => modal.handle_mouse(mouse, area),
                        _ => None,
                    };
                    if let Some(ch) = choice {
                        match ch {
                            NoteConflictChoice::Merge => {
                                let merge_res = merge_note_content(
                                    &modal.base_content,
                                    &modal.disk_content,
                                    &modal.local_content,
                                );
                                let mut ed = NoteEditorModal::new(
                                    &modal.note_title,
                                    &modal.filepath,
                                    &merge_res.content,
                                );
                                ed.is_modified = true;
                                if merge_res.has_conflicts {
                                    toast_rack.add(ToastNotification::new(
                                        t!("bashmenu.notes_merged_conflicts"),
                                        Some(t!("common.dialogs.warning_title")),
                                        4.0,
                                    ));
                                } else {
                                    toast_rack.add(ToastNotification::new(
                                        t!("bashmenu.notes_merged_clean"),
                                        Some(t!("common.dialogs.info_title")),
                                        3.0,
                                    ));
                                }
                                active_modal = ActiveModal::NoteEditor(ed);
                            }
                            NoteConflictChoice::Overwrite => {
                                let mut saved_ok = false;
                                if let Ok(mut nb) = load_notebook(&modal.filepath) {
                                    add_or_update_note(
                                        &mut nb,
                                        NoteItem {
                                            title: modal.note_title.clone(),
                                            content: modal.local_content.clone(),
                                            ..Default::default()
                                        },
                                    );
                                    match save_notebook(&modal.filepath, &nb) {
                                        Ok(()) => {
                                            saved_ok = true;
                                            NoteSwapFile::remove(
                                                Path::new(&modal.filepath),
                                                &modal.note_title,
                                            );
                                            let sub = build_notebook_submenu(&modal.filepath, &nb);
                                            menu_view.reload_current_notebook(
                                                sub.items,
                                                Some(modal.note_title.as_str()),
                                            );
                                            sync_manager.schedule_debounced_save();
                                        }
                                        Err(e) => {
                                            toast_rack.add(ToastNotification {
                                                title: Some(t!("common.dialogs.error_title")),
                                                message: format!("Failed to save notebook: {}", e),
                                                severity: ToastSeverity::Error,
                                                timeout_secs: 4.0,
                                            });
                                        }
                                    }
                                }
                                if saved_ok {
                                    toast_rack.add(ToastNotification::new(
                                        t!("bashmenu.notes_overwritten"),
                                        Some(t!("common.dialogs.info_title")),
                                        3.0,
                                    ));
                                }
                                active_modal = ActiveModal::NoteViewer(NoteViewerModal::new(
                                    &modal.note_title,
                                    &modal.filepath,
                                    &modal.local_content,
                                ));
                            }
                            NoteConflictChoice::Reload => {
                                NoteSwapFile::remove(Path::new(&modal.filepath), &modal.note_title);
                                toast_rack.add(ToastNotification::new(
                                    t!("bashmenu.notes_reloaded"),
                                    Some(t!("common.dialogs.info_title")),
                                    3.0,
                                ));
                                active_modal = ActiveModal::NoteViewer(NoteViewerModal::new(
                                    &modal.note_title,
                                    &modal.filepath,
                                    &modal.disk_content,
                                ));
                            }
                            NoteConflictChoice::SaveAsCopy => {
                                let copy_title = format!("{} (User Copy)", modal.note_title);
                                let mut saved_ok = false;
                                if let Ok(mut nb) = load_notebook(&modal.filepath) {
                                    add_or_update_note(
                                        &mut nb,
                                        NoteItem {
                                            title: copy_title.clone(),
                                            content: modal.local_content.clone(),
                                            ..Default::default()
                                        },
                                    );
                                    match save_notebook(&modal.filepath, &nb) {
                                        Ok(()) => {
                                            saved_ok = true;
                                            NoteSwapFile::remove(
                                                Path::new(&modal.filepath),
                                                &modal.note_title,
                                            );
                                            let sub = build_notebook_submenu(&modal.filepath, &nb);
                                            menu_view.reload_current_notebook(
                                                sub.items,
                                                Some(copy_title.as_str()),
                                            );
                                            sync_manager.schedule_debounced_save();
                                        }
                                        Err(e) => {
                                            toast_rack.add(ToastNotification {
                                                title: Some(t!("common.dialogs.error_title")),
                                                message: format!("Failed to save notebook: {}", e),
                                                severity: ToastSeverity::Error,
                                                timeout_secs: 4.0,
                                            });
                                        }
                                    }
                                }
                                if saved_ok {
                                    toast_rack.add(ToastNotification::new(
                                        t!("bashmenu.notes_saved_copy", title => &copy_title),
                                        Some(t!("common.dialogs.info_title")),
                                        3.0,
                                    ));
                                }
                                active_modal = ActiveModal::NoteViewer(NoteViewerModal::new(
                                    &copy_title,
                                    &modal.filepath,
                                    &modal.local_content,
                                ));
                            }
                            NoteConflictChoice::Cancel => {
                                let mut ed = NoteEditorModal::new(
                                    &modal.note_title,
                                    &modal.filepath,
                                    &modal.local_content,
                                );
                                ed.is_modified = true;
                                active_modal = ActiveModal::NoteEditor(ed);
                            }
                        }
                        need_redraw = true;
                    }
                }
                ActiveModal::None => {
                    macro_rules! close_leader_popup_if_needed {
                        () => {
                            if prev_leader_popup
                                && !leader_closed_animated
                                && !shortcut_dispatcher.is_leader_popup_visible()
                            {
                                if let Some(source_rect) = prev_modal_rect {
                                    if modal_anim_enabled {
                                        let _ = guard.animate_modal_close(
                                            modal_anim,
                                            modal_anchor,
                                            source_rect,
                                            &modal_styles,
                                            modal_speed,
                                            |f| menu_view.render(f.area(), f.buffer_mut()),
                                        );
                                    }
                                }
                                leader_closed_animated = true;
                                need_redraw = true;
                            }
                        };
                    }

                    let action = if let Some(act) = pending_action.take() {
                        act
                    } else {
                        match ev {
                            Event::Key(key) => match shortcut_dispatcher.handle_key(key) {
                                ShortcutDispatchResult::PassThrough => {
                                    let swallowed_by_select = key.code == KeyCode::Enter
                                        && !menu_view.is_current_notebook()
                                        && shortcut_dispatcher.has_active_builtin("{select}");
                                    let swallowed_by_back =
                                        matches!(key.code, KeyCode::Esc | KeyCode::Backspace)
                                            && !menu_view.is_current_notebook()
                                            && shortcut_dispatcher.has_active_builtin("{back}");
                                    let will_transition = match key.code {
                                        KeyCode::Enter => {
                                            !swallowed_by_select
                                                && menu_view
                                                    .selected_item()
                                                    .is_some_and(|item| item.submenu.is_some())
                                        }
                                        KeyCode::Esc | KeyCode::Backspace => {
                                            !swallowed_by_back && menu_view.stack_depth() > 1
                                        }
                                        KeyCode::Char('q') => {
                                            !key.modifiers.intersects(
                                                crossterm::event::KeyModifiers::ALT
                                                    | crossterm::event::KeyModifiers::CONTROL,
                                            ) && menu_view.stack_depth() > 1
                                        }
                                        _ => menu_view
                                            .arrow_key_will_transition(key.code, key.modifiers),
                                    };
                                    if will_transition {
                                        let eff = TransitionEffect::parse(
                                            config.settings.transition.as_deref(),
                                        );
                                        if eff != TransitionEffect::None
                                            && eff != TransitionEffect::Instant
                                        {
                                            let _ = guard.draw_with_transition_out(
                                                eff,
                                                trans_speed,
                                                |f| {
                                                    menu_view.render(f.area(), f.buffer_mut());
                                                },
                                            );
                                        }
                                    }
                                    if key.code == KeyCode::Char('c')
                                        && key
                                            .modifiers
                                            .contains(crossterm::event::KeyModifiers::CONTROL)
                                    {
                                        MenuAction::Exit
                                    } else if swallowed_by_select || swallowed_by_back {
                                        MenuAction::None
                                    } else {
                                        menu_view.handle_key_with_modifiers(key.code, key.modifiers)
                                    }
                                }
                                ShortcutDispatchResult::LeaderActivated
                                | ShortcutDispatchResult::LeaderCancelled => MenuAction::None,
                                ShortcutDispatchResult::LeaderUnbound(unbound) => {
                                    let unbound_str = unbound.to_string();
                                    toast_rack.add(ToastNotification::new(
                                        t!("bashmenu.toast_unbound_leader_msg", key => &unbound_str),
                                        Some(t!("bashmenu.toast_unbound_leader_title")),
                                        2.0,
                                    ));
                                    MenuAction::None
                                }
                                ShortcutDispatchResult::Matched(entry) => {
                                    close_leader_popup_if_needed!();
                                    if let Some(m) = entry.builtin_macro() {
                                        let will_transition = match m {
                                            "{select}" => {
                                                if let Some(item) = menu_view.selected_item() {
                                                    item.submenu.is_some()
                                                } else {
                                                    false
                                                }
                                            }
                                            "{back}" => menu_view.stack_depth() > 1,
                                            _ => false,
                                        };
                                        if will_transition {
                                            let eff = TransitionEffect::parse(
                                                config.settings.transition.as_deref(),
                                            );
                                            if eff != TransitionEffect::None
                                                && eff != TransitionEffect::Instant
                                            {
                                                let _ = guard.draw_with_transition_out(
                                                    eff,
                                                    trans_speed,
                                                    |f| {
                                                        menu_view.render(f.area(), f.buffer_mut());
                                                    },
                                                );
                                            }
                                        }
                                        menu_view
                                            .action_for_builtin_macro(m)
                                            .unwrap_or(MenuAction::None)
                                    } else {
                                        let item = entry.to_menu_item();
                                        let is_ext_menu = item.r#type == MenuItemType::Menu
                                            || item
                                                .action
                                                .as_deref()
                                                .and_then(bashmenu_core::extract_menu_macro_path)
                                                .is_some()
                                            || item
                                                .command
                                                .as_deref()
                                                .and_then(bashmenu_core::extract_menu_macro_path)
                                                .is_some();
                                        if item.r#type == MenuItemType::Notebook {
                                            MenuAction::OpenNotebook(Box::new(item))
                                        } else if is_ext_menu {
                                            MenuAction::OpenExternalMenu(Box::new(item))
                                        } else {
                                            MenuAction::Execute(Box::new(item))
                                        }
                                    }
                                }
                            },
                            Event::Mouse(mouse) => {
                                if shortcut_dispatcher.is_leader_pending() {
                                    match shortcut_dispatcher.handle_mouse(mouse, area) {
                                        ShortcutDispatchResult::Matched(entry) => {
                                            close_leader_popup_if_needed!();
                                            if let Some(m) = entry.builtin_macro() {
                                                menu_view
                                                    .action_for_builtin_macro(m)
                                                    .unwrap_or(MenuAction::None)
                                            } else {
                                                let item = entry.to_menu_item();
                                                let is_ext_menu = item.r#type == MenuItemType::Menu
                                                    || item
                                                        .action
                                                        .as_deref()
                                                        .and_then(
                                                            bashmenu_core::extract_menu_macro_path,
                                                        )
                                                        .is_some()
                                                    || item
                                                        .command
                                                        .as_deref()
                                                        .and_then(
                                                            bashmenu_core::extract_menu_macro_path,
                                                        )
                                                        .is_some();
                                                if item.r#type == MenuItemType::Notebook {
                                                    MenuAction::OpenNotebook(Box::new(item))
                                                } else if is_ext_menu {
                                                    MenuAction::OpenExternalMenu(Box::new(item))
                                                } else {
                                                    MenuAction::Execute(Box::new(item))
                                                }
                                            }
                                        }
                                        _ => MenuAction::None,
                                    }
                                } else if matches!(
                                    mouse.kind,
                                    crossterm::event::MouseEventKind::ScrollUp
                                        | crossterm::event::MouseEventKind::ScrollDown
                                ) {
                                    let prev_sel = menu_view.selected_index();
                                    let act = menu_view.handle_mouse(mouse, area);
                                    if matches!(act, MenuAction::None)
                                        && menu_view.selected_index() == prev_sel
                                    {
                                        need_redraw = prev_need_redraw;
                                    }
                                    act
                                } else {
                                    let prev_levels = menu_view.menu_level_titles();
                                    let prev_snapshot = guard.last_drawn_buffer_clone();
                                    let act = menu_view.handle_mouse(mouse, area);
                                    let curr_levels = menu_view.menu_level_titles();
                                    if prev_levels != curr_levels {
                                        if let Some(snap) = prev_snapshot {
                                            let eff = TransitionEffect::parse(
                                                config.settings.transition.as_deref(),
                                            );
                                            if eff != TransitionEffect::None
                                                && eff != TransitionEffect::Instant
                                            {
                                                let _ = guard.draw_snapshot_with_transition_out(
                                                    eff,
                                                    trans_speed,
                                                    snap,
                                                );
                                            }
                                        }
                                    }
                                    act
                                }
                            }
                            Event::Resize(_, _) => MenuAction::None,
                            _ => MenuAction::None,
                        }
                    };

                    close_leader_popup_if_needed!();

                    match action {
                        MenuAction::Help => {
                            let ctx = make_macro_ctx!(&config);
                            let doc_path = if cli.repo {
                                ctx.dev_dir.join("assets/docs/index.md")
                            } else if cli.no_config {
                                PathBuf::new()
                            } else {
                                ctx.effective_config_dir().join("assets/docs/index.md")
                            };
                            if doc_path.exists() {
                                let pager_bin = locate_tool("bmpager");
                                let eff =
                                    TransitionEffect::parse(config.settings.transition.as_deref());
                                if eff != TransitionEffect::None && eff != TransitionEffect::Instant
                                {
                                    let _ = guard.draw_with_transition_out(eff, trans_speed, |f| {
                                        menu_view.render(f.area(), f.buffer_mut());
                                    });
                                }
                                {
                                    let _timer_alarm = arm_clock_alarm_for_child(
                                        &mut active_modal,
                                        &mut clock_runtime,
                                    );
                                    let _ = guard.suspend_keep_alt(|| {
                                        let mut cmd = Command::new(&pager_bin);
                                        bashmenu_core::apply_runtime_mode_args(&mut cmd);
                                        cmd.arg("--markdown").arg("--remote-images");
                                        if !active_theme_name.trim().is_empty() {
                                            cmd.arg("--theme").arg(&active_theme_name);
                                        }
                                        let _ = cmd.arg(&doc_path).status();
                                        Ok(())
                                    });
                                }
                                last_interaction = Instant::now();
                                pending_transition = true;
                            } else {
                                let help_content = "BashMenu Documentation\n\nNavigation:\n  Up/Down: Navigate items\n  Enter: Select item\n  Esc/q: Back or exit\n\nFunction Keys:\n  F1: Help manual\n  F2: Theme picker\n  F3: Text editor\n  F4: Menu editor\n  F5: Reload config and menus\n  F6: Toggle shortcut numbers\n  F7: Configure status gutter\n  F8: Theme editor\n  F9: Keyboard shortcut editor".to_string();
                                active_modal = ActiveModal::Help(HelpModal::new(
                                    "BashMenu Help",
                                    &help_content,
                                ));
                            }
                        }
                        MenuAction::ThemeSelector => {
                            let theme_names: Vec<String> = themes.keys().cloned().collect();
                            active_modal = ActiveModal::ThemePicker(
                                ThemePickerModal::new(theme_names, &config.theme)
                                    .with_random_option(),
                            );
                        }
                        MenuAction::LayoutPicker => {
                            active_modal =
                                ActiveModal::LayoutPicker(bashmenu_tui::build_layout_picker_modal(
                                    t!("bashmenu.layout_picker_title"),
                                    t!("bashmenu.layout_picker_prompt"),
                                    config.settings.layout.as_deref(),
                                    Some(active_config_dir.as_path()),
                                    None,
                                ));
                        }
                        MenuAction::NoteLayoutPicker => {
                            active_modal = ActiveModal::NoteLayoutPicker(
                                bashmenu_tui::build_note_layout_picker_modal(
                                    "Select Note Layout",
                                    "Choose an HTML layout template for notes:",
                                    config.settings.note_layout.as_deref(),
                                    Some(active_config_dir.as_path()),
                                    None,
                                ),
                            );
                        }
                        MenuAction::MouseSettings => {
                            let cur_cfg = TtyMouseConfig {
                                enabled: config.settings.tty_mouse_enabled.unwrap_or(true),
                                touchpad_enabled: config
                                    .settings
                                    .tty_touchpad_enabled
                                    .unwrap_or(true),
                                speed: config.settings.tty_mouse_speed.unwrap_or(1.0),
                                natural_scroll: config
                                    .settings
                                    .tty_mouse_natural_scroll
                                    .unwrap_or(false),
                            };
                            active_modal = ActiveModal::MouseConfig(MouseConfigModal::new(
                                "Linux TTY Mouse & Touchpad Settings",
                                cur_cfg,
                            ));
                        }
                        MenuAction::Calculator => {
                            active_modal = ActiveModal::Calculator(
                                CalculatorModal::new(t!("calculator.title"))
                                    .with_footer(t!("calculator.footer")),
                            );
                        }
                        MenuAction::Clock => {
                            active_modal = ActiveModal::Clock(
                                ClockModal::new(
                                    t!("clock.title"),
                                    std::mem::take(&mut clock_runtime),
                                )
                                .with_footer(t!("clock.footer")),
                            );
                        }
                        MenuAction::Sync => {
                            if let Some(toast) = sync_manager.trigger_manual() {
                                toast_rack.add(toast);
                            }
                            menu_view.set_sync_badge(sync_manager.badge_text(use_nerd));
                        }
                        MenuAction::ExportConfig => {
                            if cli.no_config {
                                push_error_toast(
                                    &mut toast_rack,
                                    "Export Configuration",
                                    "Unavailable in --no-config mode.".to_string(),
                                    5.0,
                                );
                            } else {
                                let start_dir = std::env::var("HOME")
                                    .map(PathBuf::from)
                                    .unwrap_or_else(|_| PathBuf::from("."));
                                let picker = FilePickerModal::new(
                                    "Export Configuration (.zip)",
                                    &start_dir,
                                    false,
                                )
                                .with_save_as(true)
                                .with_file_name("bashmenu-config.zip");
                                active_modal = ActiveModal::ExportConfigPicker(picker);
                            }
                        }
                        MenuAction::ImportConfig => {
                            if cli.no_config {
                                push_error_toast(
                                    &mut toast_rack,
                                    "Import Configuration",
                                    "Unavailable in --no-config mode.".to_string(),
                                    5.0,
                                );
                            } else {
                                let start_dir = std::env::var("HOME")
                                    .map(PathBuf::from)
                                    .unwrap_or_else(|_| PathBuf::from("."));
                                let picker = FilePickerModal::new(
                                    "Import Configuration (.zip)",
                                    &start_dir,
                                    false,
                                );
                                active_modal = ActiveModal::ImportConfigPicker(picker);
                            }
                        }
                        MenuAction::LaunchEditor => {
                            let editor_bin = locate_tool("bashedit");
                            let eff =
                                TransitionEffect::parse(config.settings.transition.as_deref());
                            if eff != TransitionEffect::None && eff != TransitionEffect::Instant {
                                let _ = guard.draw_with_transition_out(eff, trans_speed, |f| {
                                    menu_view.render(f.area(), f.buffer_mut());
                                });
                            }
                            {
                                let _timer_alarm = arm_clock_alarm_for_child(
                                    &mut active_modal,
                                    &mut clock_runtime,
                                );
                                let _ = guard.suspend_keep_alt(|| {
                                    let mut cmd = Command::new(&editor_bin);
                                    bashmenu_core::apply_runtime_mode_args(&mut cmd);
                                    let _ = cmd.status();
                                    Ok(())
                                });
                            }
                            last_interaction = Instant::now();
                            pending_transition = true;
                            pending_action = Some(MenuAction::Reload);
                        }
                        MenuAction::EditMenu => {
                            let menuedit_bin = locate_tool("menuedit");
                            let target_menu_path = menu_view
                                .current_source_menu_file()
                                .map(PathBuf::from)
                                .unwrap_or_else(|| menu_path.clone());
                            let path_indices = menu_view.selected_path_within_current_file();
                            let path_str = path_indices
                                .iter()
                                .map(|i| i.to_string())
                                .collect::<Vec<_>>()
                                .join(",");
                            let sel_title = menu_view.selected_item().map(|it| it.label.clone());
                            let title_chain = menu_view
                                .active_title_chain_within_current_file()
                                .join(" > ");
                            let eff =
                                TransitionEffect::parse(config.settings.transition.as_deref());
                            if eff != TransitionEffect::None && eff != TransitionEffect::Instant {
                                let _ = guard.draw_with_transition_out(eff, trans_speed, |f| {
                                    menu_view.render(f.area(), f.buffer_mut());
                                });
                            }
                            {
                                let _timer_alarm = arm_clock_alarm_for_child(
                                    &mut active_modal,
                                    &mut clock_runtime,
                                );
                                let _ = guard.suspend_keep_alt(|| {
                                    let mut cmd = Command::new(&menuedit_bin);
                                    bashmenu_core::apply_runtime_mode_args(&mut cmd);
                                    cmd.arg("-f").arg(&target_menu_path);
                                    if !path_str.is_empty() {
                                        cmd.arg("--select-path").arg(&path_str);
                                    }
                                    if let Some(ref t) = sel_title {
                                        cmd.arg("--select-title").arg(t);
                                    }
                                    if !title_chain.is_empty() {
                                        cmd.arg("--title-chain").arg(&title_chain);
                                    }
                                    let _ = cmd.status();
                                    Ok(())
                                });
                            }
                            last_interaction = Instant::now();
                            pending_transition = true;
                            pending_action = Some(MenuAction::Reload);
                        }
                        MenuAction::Reload => {
                            last_interaction = Instant::now();
                            clear_command_cache();

                            match load_config(&config_path) {
                                Ok(new_config) => {
                                    config = new_config;
                                }
                                Err(e) => {
                                    let title = t!("bashmenu.toast_config_reload_title");
                                    let err_str = e.to_string();
                                    let msg =
                                        t!("bashmenu.toast_config_reload_msg", err => &err_str);
                                    push_error_toast(&mut toast_rack, &title, msg, 8.0);
                                }
                            }
                            if let Some(fb) = guard.framebuffer_mut() {
                                fb.set_font(config.settings.framebuffer_font.as_deref());
                            }
                            use_nerd = effective_use_nerd_fonts(
                                &config,
                                on_linux_console,
                                guard.has_framebuffer(),
                                guard.has_framebuffer_nerd_font(),
                            );
                            menu_view.set_use_nerd_fonts(use_nerd);
                            menu_view.set_config(config.clone());
                            sync_manager.reload_config();
                            menu_view.set_sync_badge(sync_manager.badge_text(use_nerd));
                            if let Some(sync_err_toast) = sync_manager.take_config_error_toast() {
                                toast_rack.add(sync_err_toast);
                            }

                            if let Ok(new_menu) = load_menu(&menu_path) {
                                menu_view.reload_menu(new_menu);
                            }

                            if shortcuts_path.exists() {
                                if let Ok(new_shortcuts) = load_shortcuts(&shortcuts_path) {
                                    menu_view.set_shortcuts_config(&new_shortcuts);
                                    shortcut_dispatcher.set_config(new_shortcuts);
                                }
                            }

                            if let Ok(new_themes) = load_themes(&themes_path) {
                                themes = new_themes;
                            }
                            let (resolved_name, active_theme) =
                                resolve_configured_theme(&themes, &config.theme);
                            active_theme_name = resolved_name;
                            (styles, modal_styles, toast_styles) = resolve_bashmenu_styles(
                                active_theme,
                                use_nerd,
                                config.settings.toast_timeout,
                            );
                            menu_view.set_styles(styles.clone());
                            apply_menu_display_flags(&mut menu_view, &config, active_theme);
                            let (new_layout, layout_warn) =
                                resolve_layout(&config, themes.get(&active_theme_name));
                            active_layout_name = new_layout.name.clone();
                            menu_view.set_layout(new_layout);
                            plugin_engine.trigger_html_plugins(
                                &config,
                                &make_macro_ctx!(&config),
                                &menu_view
                                    .layout()
                                    .plugin_commands(Some(&styles.widget_plugins)),
                                false,
                            );
                            let (new_note_layout, _) =
                                resolve_note_layout(&config, themes.get(&active_theme_name));
                            active_note_layout_name = new_note_layout.name.clone();
                            active_note_layout = new_note_layout;
                            bashmenu_tui::init_active_modal_layouts(
                                Some(&config.settings),
                                themes.get(&active_theme_name),
                            );
                            plugin_engine.trigger_html_plugins(
                                &config,
                                &make_macro_ctx!(&config),
                                &menu_view
                                    .layout()
                                    .plugin_commands(Some(&styles.widget_plugins)),
                                false,
                            );
                            if let Some(warn_msg) = layout_warn {
                                push_error_toast(&mut toast_rack, "Layout", warn_msg, 6.0);
                            }
                            guard.set_default_bg(if cli.imarkdown.is_some() {
                                ratatui::style::Color::Reset
                            } else {
                                styles.background
                            });

                            let wp_config = config.resolve_wallpaper(active_theme);
                            if let Some(fb) = guard.framebuffer_mut() {
                                fb.set_wallpaper(wp_config.as_ref(), styles.background);
                            } else if guard.supports_kitty_wallpaper() {
                                guard.set_kitty_wallpaper(wp_config.as_ref(), styles.background);
                            }
                            menu_view.set_wallpaper(wp_config);

                            let mut ctx = make_macro_ctx!(&config);
                            ctx.window_width = size.width as usize;
                            ctx.window_height = size.height as usize;
                            ctx.screen_width = size.width as usize;
                            let gutter_str = config
                                .resolve_status_gutter(active_theme)
                                .map(|tmpl| interpolate_placeholders(tmpl, &ctx))
                                .unwrap_or_default();
                            cached_base_gutter = gutter_str.clone();
                            menu_view.set_status_gutter(gutter_str);

                            menu_view.set_plugin_outputs(plugin_engine.cached_snapshot());
                            plugin_engine.trigger_html_plugins(
                                &config,
                                &make_macro_ctx!(&config),
                                &menu_view
                                    .layout()
                                    .plugin_commands(Some(&styles.widget_plugins)),
                                true,
                            );

                            if !pending_transition {
                                guard.request_clear();
                            }
                            need_redraw = true;
                        }
                        MenuAction::ToggleShortcuts => {
                            let _ = menu_view.toggle_shortcuts();
                        }
                        MenuAction::ConfigureGutter => {
                            let eff =
                                TransitionEffect::parse(config.settings.transition.as_deref());
                            if eff != TransitionEffect::None && eff != TransitionEffect::Instant {
                                let _ = guard.draw_with_transition_out(eff, trans_speed, |f| {
                                    menu_view.render(f.area(), f.buffer_mut());
                                });
                            }
                            let active_t =
                                if bashmenu_core::is_default_theme_spec(&active_theme_name) {
                                    None
                                } else {
                                    themes.get(&active_theme_name)
                                };
                            let current_gutter = config
                                .resolve_status_gutter(active_t)
                                .unwrap_or(bashmenu_core::DEFAULT_STATUS_GUTTER);
                            let prompt = "Enter status gutter format. Available options: {user}, {battery}, {date}, {date_time_24}, {date_time_24_short}, {date_time_12}, {date_time_12_short}, {host}, {user-mode}, {version}, {utc_seconds}";
                            active_modal = ActiveModal::Input(InputModal::new(
                                "Configure Status Gutter",
                                prompt,
                                current_gutter,
                            ));
                        }
                        MenuAction::LaunchThemeEditor => {
                            let themeedit_bin = locate_tool("themeedit");
                            let eff =
                                TransitionEffect::parse(config.settings.transition.as_deref());
                            if eff != TransitionEffect::None && eff != TransitionEffect::Instant {
                                let _ = guard.draw_with_transition_out(eff, trans_speed, |f| {
                                    menu_view.render(f.area(), f.buffer_mut());
                                });
                            }
                            {
                                let _timer_alarm = arm_clock_alarm_for_child(
                                    &mut active_modal,
                                    &mut clock_runtime,
                                );
                                let _ = guard.suspend_keep_alt(|| {
                                    let mut cmd = Command::new(&themeedit_bin);
                                    bashmenu_core::apply_runtime_mode_args(&mut cmd);
                                    cmd.arg("-f").arg(&themes_path);
                                    if !active_theme_name.is_empty() {
                                        cmd.arg("-t").arg(&active_theme_name);
                                    }
                                    let _ = cmd.status();
                                    Ok(())
                                });
                            }
                            last_interaction = Instant::now();
                            pending_transition = true;
                            pending_action = Some(MenuAction::Reload);
                        }
                        MenuAction::LaunchShortcutEditor => {
                            if shortcuts_path.as_os_str().is_empty() {
                                push_error_toast(
                                    &mut toast_rack,
                                    "Shortcut Editor",
                                    "Unavailable in --no-config mode (no shortcuts.yml path)."
                                        .to_string(),
                                    4.0,
                                );
                            } else {
                                let shortcutedit_bin = locate_tool("shortcutedit");
                                let menuedit_bin = locate_tool("menuedit");
                                let eff =
                                    TransitionEffect::parse(config.settings.transition.as_deref());
                                if eff != TransitionEffect::None && eff != TransitionEffect::Instant
                                {
                                    let _ = guard.draw_with_transition_out(eff, trans_speed, |f| {
                                        menu_view.render(f.area(), f.buffer_mut());
                                    });
                                }
                                {
                                    let _timer_alarm = arm_clock_alarm_for_child(
                                        &mut active_modal,
                                        &mut clock_runtime,
                                    );
                                    let _ = guard.suspend_keep_alt(|| {
                                        let mut cmd = Command::new(&shortcutedit_bin);
                                        bashmenu_core::apply_runtime_mode_args(&mut cmd);
                                        let status = cmd.arg("-f").arg(&shortcuts_path).status();
                                        if status.is_err() {
                                            let mut fallback = Command::new(&menuedit_bin);
                                            bashmenu_core::apply_runtime_mode_args(&mut fallback);
                                            let _ = fallback
                                                .arg("--shortcuts")
                                                .arg("-f")
                                                .arg(&shortcuts_path)
                                                .status();
                                        }
                                        Ok(())
                                    });
                                }
                                last_interaction = Instant::now();
                                pending_transition = true;
                                pending_action = Some(MenuAction::Reload);
                            }
                        }
                        MenuAction::ShowEnv => {
                            let mut ctx = make_macro_ctx!(&config);
                            let size = guard.terminal_mut().size()?;
                            ctx.window_width = size.width as usize;
                            ctx.window_height = size.height as usize;
                            ctx.screen_width = size.width as usize;
                            let (fm, env_info) = ctx.render_env_about_full();
                            let env_title = fm
                                .title
                                .unwrap_or_else(|| "Current Bashmenu Environment".to_string());
                            active_modal = ActiveModal::Message(
                                MessageModal::new(env_title, env_info)
                                    .with_dimensions(fm.width, fm.height),
                            );
                        }
                        MenuAction::OpenExternalMenu(item) => {
                            let max_depth = config.settings.effective_max_menu_depth();
                            if menu_view.stack_depth() >= max_depth {
                                let title = t!("bashmenu.menu_link_error_title");
                                let depth_str = max_depth.to_string();
                                let msg = t!("bashmenu.menu_link_max_depth", max => &depth_str);
                                push_error_toast(&mut toast_rack, &title, msg, 6.0);
                            } else {
                                let mut ctx = make_macro_ctx!(&config);
                                ctx.window_width = size.width as usize;
                                ctx.window_height = size.height as usize;
                                ctx.screen_width = size.width as usize;
                                let raw_path = item
                                    .action
                                    .as_deref()
                                    .and_then(bashmenu_core::extract_menu_macro_path)
                                    .or_else(|| {
                                        item.command
                                            .as_deref()
                                            .and_then(bashmenu_core::extract_menu_macro_path)
                                    })
                                    .or_else(|| item.file.clone())
                                    .or_else(|| item.action.clone())
                                    .or_else(|| item.command.clone())
                                    .unwrap_or_default();
                                let parent_dir = menu_view
                                    .current_source_menu_file()
                                    .and_then(|p| Path::new(p).parent())
                                    .or_else(|| menu_path.parent());
                                let resolved = bashmenu_core::resolve_linked_menu_path(
                                    &raw_path, parent_dir, &ctx,
                                );
                                let canonical = std::fs::canonicalize(&resolved)
                                    .unwrap_or_else(|_| resolved.clone());
                                let canonical_str = canonical.to_string_lossy().to_string();

                                if menu_view.contains_source_file(&canonical_str) {
                                    let title = t!("bashmenu.menu_link_error_title");
                                    let msg =
                                        t!("bashmenu.menu_link_cycle", path => &canonical_str);
                                    push_error_toast(&mut toast_rack, &title, msg, 6.0);
                                } else {
                                    match load_menu(&resolved) {
                                        Ok(ext_menu) => {
                                            let eff = TransitionEffect::parse(
                                                config.settings.transition.as_deref(),
                                            );
                                            if eff != TransitionEffect::None
                                                && eff != TransitionEffect::Instant
                                            {
                                                let _ = guard.draw_with_transition_out(
                                                    eff,
                                                    trans_speed,
                                                    |f| {
                                                        menu_view.render(f.area(), f.buffer_mut());
                                                    },
                                                );
                                            }
                                            let title = if ext_menu.title.trim().is_empty() {
                                                item.label.clone()
                                            } else {
                                                ext_menu.title
                                            };
                                            menu_view.push_external_menu(
                                                title,
                                                ext_menu.items,
                                                canonical_str,
                                            );
                                        }
                                        Err(e) => {
                                            let title = t!("bashmenu.menu_link_error_title");
                                            let path_str = resolved.display().to_string();
                                            let err_str = e.to_string();
                                            let msg = t!(
                                                "bashmenu.menu_link_load_failed",
                                                path => &path_str,
                                                err => &err_str
                                            );
                                            active_modal =
                                                ActiveModal::Help(HelpModal::new(&title, &msg));
                                        }
                                    }
                                }
                            }
                        }
                        MenuAction::OpenNotebook(item) => {
                            let mut ctx = make_macro_ctx!(&config);
                            ctx.window_width = size.width as usize;
                            ctx.window_height = size.height as usize;
                            ctx.screen_width = size.width as usize;
                            let raw_path = item.file.as_deref().or(item.action.as_deref());
                            let resolved = resolve_notebook_path(raw_path, &ctx);
                            if is_notebooks_root(&resolved, &ctx.notebooks_dir()) {
                                let clean_title = bashmenu_tui::split_label_brackets(&item.label).0;
                                let root_title = if clean_title.trim().is_empty() {
                                    "Notebooks".to_string()
                                } else {
                                    clean_title.trim().to_string()
                                };
                                match build_notebooks_root_submenu(&resolved, &root_title) {
                                    Ok(sub) => {
                                        let eff = TransitionEffect::parse(
                                            config.settings.transition.as_deref(),
                                        );
                                        if eff != TransitionEffect::None
                                            && eff != TransitionEffect::Instant
                                        {
                                            let _ = guard.draw_with_transition_out(
                                                eff,
                                                trans_speed,
                                                |f| {
                                                    menu_view.render(f.area(), f.buffer_mut());
                                                },
                                            );
                                        }
                                        menu_view.push_notebooks_root(
                                            sub.title,
                                            sub.items,
                                            resolved.to_string_lossy().to_string(),
                                        );
                                    }
                                    Err(e) => {
                                        active_modal = ActiveModal::Help(HelpModal::new(
                                            "Notebook Error",
                                            &format!(
                                                "Failed to scan notebooks root '{}':\n\n{}",
                                                resolved.display(),
                                                e
                                            ),
                                        ));
                                    }
                                }
                            } else {
                                match load_notebook(&resolved) {
                                    Ok(nb) => {
                                        let eff = TransitionEffect::parse(
                                            config.settings.transition.as_deref(),
                                        );
                                        if eff != TransitionEffect::None
                                            && eff != TransitionEffect::Instant
                                        {
                                            let _ = guard.draw_with_transition_out(
                                                eff,
                                                trans_speed,
                                                |f| {
                                                    menu_view.render(f.area(), f.buffer_mut());
                                                },
                                            );
                                        }
                                        let sub = build_notebook_submenu(
                                            &resolved.to_string_lossy(),
                                            &nb,
                                        );
                                        menu_view.push_notebook(
                                            sub.title,
                                            sub.items,
                                            resolved.to_string_lossy().to_string(),
                                        );
                                    }
                                    Err(e) => {
                                        active_modal = ActiveModal::Help(HelpModal::new(
                                            "Notebook Error",
                                            &format!(
                                                "Failed to load notebook '{}':\n\n{}",
                                                resolved.display(),
                                                e
                                            ),
                                        ));
                                    }
                                }
                            }
                        }
                        MenuAction::ViewNote {
                            filepath,
                            note_title,
                        } => match load_notebook(&filepath) {
                            Ok(nb) => {
                                if let Some(note) = get_note_by_title(&nb, &note_title) {
                                    active_modal = ActiveModal::NoteViewer(NoteViewerModal::new(
                                        &note.title,
                                        &filepath,
                                        &note.content,
                                    ));
                                }
                            }
                            Err(e) => {
                                active_modal = ActiveModal::Help(HelpModal::new(
                                    "Note Error",
                                    &format!("Failed to load note file '{}':\n\n{}", filepath, e),
                                ));
                            }
                        },
                        MenuAction::NewNote(filepath) => {
                            let title = bashmenu_core::t!("bashmenu.new_note_title");
                            let prompt = bashmenu_core::t!("bashmenu.new_note_prompt");
                            active_modal = ActiveModal::NewNoteTitle(
                                filepath,
                                InputModal::new(&title, &prompt, ""),
                            );
                        }
                        MenuAction::NewNotebookFolder(parent_dir) => {
                            let is_root = menu_view.is_current_notebooks_root();
                            let (title, prompt) = if is_root {
                                (
                                    bashmenu_core::t!("bashmenu.new_notebook_title"),
                                    bashmenu_core::t!("bashmenu.new_notebook_prompt"),
                                )
                            } else {
                                (
                                    bashmenu_core::t!("bashmenu.new_folder_title"),
                                    bashmenu_core::t!("bashmenu.new_folder_prompt"),
                                )
                            };
                            active_modal = ActiveModal::NewNotebookFolder {
                                parent_dir,
                                is_root,
                                modal: InputModal::new(&title, &prompt, ""),
                            };
                        }
                        MenuAction::RenameNote(old_title) => {
                            if let Some(filepath) = menu_view.current_notebook_file() {
                                let title = bashmenu_core::t!("bashmenu.rename_note_title");
                                let prompt = bashmenu_core::t!("bashmenu.rename_note_prompt");
                                active_modal = ActiveModal::RenameNoteTitle(
                                    filepath.to_string(),
                                    old_title.clone(),
                                    InputModal::new(&title, &prompt, &old_title),
                                );
                            }
                        }
                        MenuAction::RenameNotebookFolder {
                            folder_path,
                            current_title,
                        } => {
                            if let Some(parent_dir) = menu_view.current_notebook_file() {
                                let is_root = menu_view.is_current_notebooks_root();
                                let (title, prompt) = if is_root {
                                    (
                                        bashmenu_core::t!("bashmenu.rename_notebook_title"),
                                        bashmenu_core::t!("bashmenu.rename_notebook_prompt"),
                                    )
                                } else {
                                    (
                                        bashmenu_core::t!("bashmenu.rename_folder_title"),
                                        bashmenu_core::t!("bashmenu.rename_folder_prompt"),
                                    )
                                };
                                active_modal = ActiveModal::RenameNotebookFolder {
                                    parent_dir: parent_dir.to_string(),
                                    folder_path,
                                    old_title: current_title.clone(),
                                    is_root,
                                    modal: InputModal::new(&title, &prompt, &current_title),
                                };
                            }
                        }
                        MenuAction::DeleteNote(note_title) => {
                            if let Some(filepath) = menu_view.current_notebook_file() {
                                let title = bashmenu_core::t!("bashmenu.delete_note_title");
                                let msg = bashmenu_core::t!(
                                    "bashmenu.delete_note_confirm",
                                    title => &note_title
                                );
                                active_modal = ActiveModal::ConfirmDeleteNote(
                                    filepath.to_string(),
                                    note_title.clone(),
                                    ConfirmModal::new(&title, msg),
                                );
                            }
                        }
                        MenuAction::DeleteNotebookFolder {
                            folder_path,
                            title: folder_title,
                        } => {
                            if let Some(parent_dir) = menu_view.current_notebook_file() {
                                let is_root = menu_view.is_current_notebooks_root();
                                let (notes_cnt, folders_cnt) =
                                    count_notebook_folder_contents(Path::new(&folder_path));
                                let notes_s = notes_cnt.to_string();
                                let folders_s = folders_cnt.to_string();
                                let modal_title = if is_root {
                                    bashmenu_core::t!("bashmenu.delete_notebook_title")
                                } else {
                                    bashmenu_core::t!("bashmenu.delete_folder_title")
                                };
                                let msg = if notes_cnt == 0 && folders_cnt == 0 {
                                    bashmenu_core::t!(
                                        "bashmenu.delete_folder_confirm_empty",
                                        title => &folder_title
                                    )
                                } else {
                                    bashmenu_core::t!(
                                        "bashmenu.delete_folder_confirm_contents",
                                        title => &folder_title,
                                        notes => &notes_s,
                                        folders => &folders_s
                                    )
                                };
                                active_modal = ActiveModal::ConfirmDeleteNotebookFolder {
                                    parent_dir: parent_dir.to_string(),
                                    folder_path,
                                    is_root,
                                    modal: ConfirmModal::new(&modal_title, msg),
                                };
                            }
                        }
                        MenuAction::ToggleHelpGutter => {
                            menu_view.toggle_help_gutter(area);
                        }
                        MenuAction::ActivateLeader => {
                            shortcut_dispatcher.activate_leader();
                        }
                        MenuAction::Execute(mut item) => {
                            let builtin_target = item
                                .action
                                .as_deref()
                                .or(item.command.as_deref())
                                .or(item.script.as_deref())
                                .map(str::trim)
                                .filter(|s| bashmenu_core::builtin_action_locale_key(s).is_some());
                            if let Some(m) = builtin_target {
                                pending_action = menu_view.action_for_builtin_macro(m);
                                continue;
                            }

                            let mut ctx = make_macro_ctx!(&config);
                            ctx.window_width = size.width as usize;
                            ctx.window_height = size.height as usize;
                            ctx.screen_width = size.width as usize;

                            let has_env = item
                                .action
                                .as_deref()
                                .map(|s| s.contains("{env}") || s.contains("{environment}"))
                                .unwrap_or(false)
                                || item
                                    .command
                                    .as_deref()
                                    .map(|s| s.contains("{env}") || s.contains("{environment}"))
                                    .unwrap_or(false)
                                || item
                                    .script
                                    .as_deref()
                                    .map(|s| s.contains("{env}") || s.contains("{environment}"))
                                    .unwrap_or(false)
                                || item
                                    .message()
                                    .map(|s| s.contains("{env}") || s.contains("{environment}"))
                                    .unwrap_or(false)
                                || item
                                    .prompt
                                    .as_deref()
                                    .map(|s| s.contains("{env}") || s.contains("{environment}"))
                                    .unwrap_or(false)
                                || matches!(item.r#type, MenuItemType::Other(ref s) if s == "env" || s == "environment");

                            let info_macro_path = item
                                .action
                                .as_deref()
                                .and_then(bashmenu_core::extract_info_macro_path)
                                .or_else(|| {
                                    item.command
                                        .as_deref()
                                        .and_then(bashmenu_core::extract_info_macro_path)
                                })
                                .or_else(|| {
                                    item.script
                                        .as_deref()
                                        .and_then(bashmenu_core::extract_info_macro_path)
                                })
                                .or_else(|| {
                                    item.message()
                                        .and_then(bashmenu_core::extract_info_macro_path)
                                })
                                .or_else(|| {
                                    item.prompt
                                        .as_deref()
                                        .and_then(bashmenu_core::extract_info_macro_path)
                                })
                                .or_else(|| {
                                    if matches!(
                                        item.r#type,
                                        MenuItemType::Other(ref s)
                                            if s == "imarkdown"
                                                || s == "imh"
                                                || s == "ihtml"
                                                || s == "info"
                                    ) {
                                        item.action
                                            .as_deref()
                                            .or(item.message())
                                            .or(item.command.as_deref())
                                            .or(item.script.as_deref())
                                            .or(item.prompt.as_deref())
                                            .map(str::trim)
                                            .filter(|s| {
                                                !s.is_empty()
                                                    && (s.ends_with(".md")
                                                        || s.ends_with(".html")
                                                        || ctx.resolve_info_file_path(s).is_file())
                                            })
                                            .map(String::from)
                                    } else {
                                        None
                                    }
                                });

                            if has_env {
                                let (fm, env_info) = ctx.render_env_about_full();
                                let env_title = fm
                                    .title
                                    .unwrap_or_else(|| "Current Bashmenu Environment".to_string());
                                active_modal = ActiveModal::Message(
                                    MessageModal::new(env_title, env_info)
                                        .with_dimensions(fm.width, fm.height),
                                );
                            } else if let Some(info_path) = info_macro_path {
                                let (clean_info_path, macro_allow_commands) =
                                    bashmenu_core::split_info_macro_allow_commands(&info_path);
                                let resolved_info = ctx.resolve_info_file_path(clean_info_path);
                                let interactive_launch = if ctx.allow_command_macros {
                                    std::fs::read_to_string(&resolved_info)
                                        .ok()
                                        .and_then(|raw| {
                                            let (fm, body) =
                                                bashmenu_core::parse_markdown_frontmatter_full(
                                                    &raw,
                                                );
                                            if fm.interactive {
                                                let fallback_title = resolved_info
                                                    .file_name()
                                                    .and_then(|n| n.to_str())
                                                    .unwrap_or("Info")
                                                    .to_string();
                                                Some((fm, fallback_title, body.to_string()))
                                            } else {
                                                None
                                            }
                                        })
                                } else {
                                    None
                                };
                                if let Some((mut fm, fallback_title, body)) = interactive_launch {
                                    let effective_allow_cmds =
                                        ctx.allow_command_macros && macro_allow_commands;
                                    active_interactive_allow_commands = effective_allow_cmds;
                                    let safe_ctx =
                                        ctx.clone().with_allow_command_macros(effective_allow_cmds);
                                    let caller_vars = extract_menu_item_vars(&item, &safe_ctx);
                                    if bashmenu_core::has_unnamed_inline_scripts(&body) {
                                        let _doc_vars = bashmenu_core::resolve_frontmatter_and_vars(
                                            &mut fm,
                                            &body,
                                            &caller_vars,
                                            &safe_ctx,
                                        );
                                        match ui_rpc::spawn_interactive_markdown(
                                            fm,
                                            fallback_title,
                                            body,
                                            ui_rpc::current_bashmenu_exe(),
                                            std::collections::HashMap::new(),
                                        ) {
                                            Ok(session) => {
                                                active_interactive_md = Some(session);
                                            }
                                            Err(err) => {
                                                active_modal =
                                                    ActiveModal::Message(MessageModal::new(
                                                        "Interactive Markdown Error",
                                                        err.to_string(),
                                                    ));
                                            }
                                        }
                                    } else {
                                        let (form_modal, reserved_scripts) =
                                            build_interactive_form_modal(
                                                &body,
                                                &mut fm,
                                                &fallback_title,
                                                &safe_ctx,
                                                &caller_vars,
                                            );
                                        activate_or_run_form_page(
                                            Box::new(form_modal),
                                            reserved_scripts,
                                            fm,
                                            fallback_title,
                                            std::collections::VecDeque::new(),
                                            &mut active_modal,
                                            &mut active_interactive_md,
                                            &mut suspended_interactive_form,
                                            &mut toast_rack,
                                        );
                                    }
                                } else {
                                    let caller_vars = extract_menu_item_vars(&item, &ctx);
                                    match ctx.render_info_file_with_vars(&info_path, &caller_vars) {
                                        Ok((fm, body)) => {
                                            let title =
                                                fm.title.unwrap_or_else(|| "Info".to_string());
                                            active_modal = ActiveModal::Message(
                                                MessageModal::new(title, body)
                                                    .with_dimensions(fm.width, fm.height),
                                            );
                                        }
                                        Err(err) => {
                                            active_modal = ActiveModal::Message(MessageModal::new(
                                                "Info Error",
                                                err,
                                            ));
                                        }
                                    }
                                }
                            } else if item.r#type == MenuItemType::Toggle
                                || matches!(item.r#type, MenuItemType::Other(ref s) if s == "toggle" || s == "config_toggle")
                            {
                                if let Some(key_path) = item.key() {
                                    let raw_title = item.title().unwrap_or("Toggle Setting");
                                    let raw_msg = item.message().unwrap_or("Configure option:");
                                    let title = interpolate_placeholders(raw_title, &ctx);
                                    let msg = interpolate_placeholders(raw_msg, &ctx);
                                    active_modal = ActiveModal::Toggle(
                                        key_path.to_string(),
                                        ToggleModal::new(title, msg),
                                    );
                                }
                            } else if item.r#type == MenuItemType::Radio
                                || matches!(item.r#type, MenuItemType::Other(ref s) if s == "radio" || s == "config_radio")
                            {
                                if let Some(key_path) = item.key() {
                                    let raw_title = item.title().unwrap_or("Choose Setting");
                                    let raw_msg = item.message().unwrap_or("Configure option:");
                                    let title = interpolate_placeholders(raw_title, &ctx);
                                    let msg = interpolate_placeholders(raw_msg, &ctx);
                                    let mut options = item.options();
                                    if key_path == "settings.locale"
                                        || key_path == "app.settings.locale"
                                        || key_path == "locale"
                                    {
                                        options = build_locale_radio_options();
                                    } else if key_path == "settings.framebuffer_font"
                                        || key_path == "app.settings.framebuffer_font"
                                    {
                                        options = build_framebuffer_font_radio_options();
                                    }
                                    let curr_val = config
                                        .get_value(key_path)
                                        .unwrap_or_else(|| "auto".to_string());
                                    active_modal = ActiveModal::Radio(
                                        key_path.to_string(),
                                        RadioModal::new(title, msg, options, curr_val),
                                    );
                                }
                            } else if item.r#type == MenuItemType::Config
                                || matches!(item.r#type, MenuItemType::Other(ref s) if s == "config")
                            {
                                if let Some(key_path) = item.key() {
                                    let raw_title = item.title().unwrap_or("Edit Setting");
                                    let raw_prompt = item
                                        .prompt
                                        .as_deref()
                                        .or_else(|| item.message())
                                        .unwrap_or("Enter new value:");
                                    let title = interpolate_placeholders(raw_title, &ctx);
                                    let prompt = interpolate_placeholders(raw_prompt, &ctx);
                                    let curr_val = config.get_value(key_path).unwrap_or_default();
                                    active_modal = ActiveModal::ConfigInput(
                                        key_path.to_string(),
                                        InputModal::new(title, prompt, &curr_val)
                                            .with_masked(item.masked()),
                                    );
                                }
                            } else if item.r#type == MenuItemType::ThemeSelector
                                || matches!(item.r#type, MenuItemType::Other(ref s) if s == "theme_selector")
                            {
                                let theme_names: Vec<String> = themes.keys().cloned().collect();
                                active_modal = ActiveModal::ThemePicker(
                                    ThemePickerModal::new(theme_names, &config.theme)
                                        .with_random_option(),
                                );
                            } else if item.r#type == MenuItemType::LayoutPicker
                                || matches!(item.r#type, MenuItemType::Other(ref s) if s == "layout_picker")
                            {
                                active_modal = ActiveModal::LayoutPicker(
                                    bashmenu_tui::build_layout_picker_modal(
                                        t!("bashmenu.layout_picker_title"),
                                        t!("bashmenu.layout_picker_prompt"),
                                        config.settings.layout.as_deref(),
                                        Some(active_config_dir.as_path()),
                                        None,
                                    ),
                                );
                            } else if item.r#type == MenuItemType::NoteLayoutPicker
                                || matches!(item.r#type, MenuItemType::Other(ref s) if s == "note_layout_picker")
                            {
                                active_modal = ActiveModal::NoteLayoutPicker(
                                    bashmenu_tui::build_note_layout_picker_modal(
                                        "Select Note Layout",
                                        "Choose an HTML layout template for notes:",
                                        config.settings.note_layout.as_deref(),
                                        Some(active_config_dir.as_path()),
                                        None,
                                    ),
                                );
                            } else if item.r#type == MenuItemType::Confirm
                                || matches!(item.r#type, MenuItemType::Other(ref s) if s == "confirm")
                            {
                                let raw_title = item.title().unwrap_or("Confirm");
                                let raw_msg = item
                                    .message()
                                    .or(item.prompt.as_deref())
                                    .unwrap_or("Are you sure?");
                                let title = interpolate_placeholders(raw_title, &ctx);
                                let msg = interpolate_placeholders(raw_msg, &ctx);
                                active_modal =
                                    ActiveModal::ConfirmItem(item, ConfirmModal::new(title, msg));
                            } else if matches!(
                                item.r#type,
                                MenuItemType::Other(ref s)
                                    if s == "message"
                                        || s == "popup"
                                        || s == "info"
                                        || s == "imarkdown"
                                        || s == "imh"
                                        || s == "ihtml"
                            ) {
                                let raw_title = item.title().unwrap_or("Message");
                                let raw_msg = item
                                    .message()
                                    .or(item.prompt.as_deref())
                                    .or(item.action.as_deref())
                                    .or(item.command.as_deref())
                                    .or(item.script.as_deref())
                                    .unwrap_or_default();
                                let title = interpolate_placeholders(raw_title, &ctx);
                                let msg = interpolate_placeholders(raw_msg, &ctx);
                                active_modal =
                                    ActiveModal::Message(MessageModal::new(&title, &msg));
                            } else if matches!(
                                item.r#type,
                                MenuItemType::Other(ref s) if s == "inject_block"
                            ) {
                                let target_raw = item
                                    .extra
                                    .get("target")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or_default();
                                let template_raw = item
                                    .extra
                                    .get("template")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or_default();
                                let block_id_raw = item
                                    .extra
                                    .get("block_id")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("default");
                                let target_str = interpolate_placeholders(target_raw, &ctx);
                                let template_str = interpolate_placeholders(template_raw, &ctx);
                                let block_id = interpolate_placeholders(block_id_raw, &ctx);

                                if target_str.is_empty() || template_str.is_empty() {
                                    active_modal = ActiveModal::Message(MessageModal::new(
                                        "Configuration Error",
                                        "Both 'target' and 'template' paths must be specified.",
                                    ));
                                } else {
                                    let target_path =
                                        if let Some(stripped) = target_str.strip_prefix("~/") {
                                            ctx.home_dir.join(stripped)
                                        } else if target_str == "~" {
                                            ctx.home_dir.clone()
                                        } else {
                                            PathBuf::from(&target_str)
                                        };

                                    let template_path =
                                        if let Some(stripped) = template_str.strip_prefix("~/") {
                                            ctx.home_dir.join(stripped)
                                        } else if Path::new(&template_str).is_absolute() {
                                            PathBuf::from(&template_str)
                                        } else {
                                            ctx.effective_config_dir().join(&template_str)
                                        };

                                    if !template_path.exists() {
                                        active_modal = ActiveModal::Message(MessageModal::new(
                                            "Template Error",
                                            format!(
                                                "Template file not found:\n{}",
                                                template_path.display()
                                            ),
                                        ));
                                    } else {
                                        match std::fs::read_to_string(&template_path) {
                                            Ok(tmpl_content) => {
                                                let interpolated =
                                                    interpolate_placeholders(&tmpl_content, &ctx);
                                                let start_marker =
                                                    format!("# CODEBLOCK:{}:START", block_id);
                                                let end_marker =
                                                    format!("# CODEBLOCK:{}:END", block_id);
                                                let block_to_inject = format!(
                                                    "\n{}\n{}\n{}\n",
                                                    start_marker,
                                                    interpolated.trim(),
                                                    end_marker
                                                );

                                                let target_content = if target_path.exists() {
                                                    std::fs::read_to_string(&target_path)
                                                        .unwrap_or_default()
                                                } else {
                                                    String::new()
                                                };
                                                let block_present = target_content
                                                    .contains(&start_marker)
                                                    && target_content.contains(&end_marker);

                                                let (title, msg) = if block_present {
                                                    (
                                                        "Update or Uninstall Block",
                                                        format!(
                                                            "Code block '{}' is already present in:\n{}\n\n- Press YES to reinstall/update.\n- Press NO to uninstall/remove.\n- Press [C / ESC] Cancel to abort.",
                                                            block_id,
                                                            target_path.display()
                                                        ),
                                                    )
                                                } else {
                                                    (
                                                        "Install Code Block",
                                                        format!(
                                                            "Would you like to inject code block '{}' into:\n{}?",
                                                            block_id,
                                                            target_path.display()
                                                        ),
                                                    )
                                                };

                                                active_modal = ActiveModal::ConfirmInjectBlock {
                                                    modal: ConfirmModal::new(title, msg),
                                                    target_path,
                                                    block_to_inject,
                                                    start_marker,
                                                    end_marker,
                                                    block_id,
                                                    block_present,
                                                };
                                            }
                                            Err(e) => {
                                                active_modal =
                                                    ActiveModal::Message(MessageModal::new(
                                                        "Read Error",
                                                        format!("Failed to read template:\n{}", e),
                                                    ));
                                            }
                                        }
                                    }
                                }
                            } else if let Some(msg_data) = item.take_first_message_macro(&ctx) {
                                let title = msg_data
                                    .title
                                    .or_else(|| {
                                        item.extra
                                            .get("title")
                                            .and_then(|v| v.as_str())
                                            .filter(|s| !s.trim().is_empty())
                                            .map(|t| interpolate_placeholders(t, &ctx))
                                    })
                                    .unwrap_or_default();
                                active_modal = ActiveModal::ItemMessage(
                                    item,
                                    MessageModal::new(title, msg_data.text),
                                );
                            } else if item.has_param_placeholder() {
                                let raw_title = item.param_modal_title();
                                let title = if raw_title.is_empty() {
                                    String::new()
                                } else {
                                    interpolate_placeholders(&raw_title, &ctx)
                                };
                                let raw_prompt = item.param_modal_prompt();
                                let prompt = if raw_prompt.is_empty() {
                                    String::new()
                                } else {
                                    interpolate_placeholders(&raw_prompt, &ctx)
                                };
                                let raw_default = item.param_modal_default();
                                let default_val = if raw_default.is_empty() {
                                    String::new()
                                } else {
                                    interpolate_placeholders(&raw_default, &ctx)
                                };
                                let modal = InputModal::new(title, prompt, &default_val)
                                    .with_masked(item.masked());
                                active_modal = ActiveModal::ParamInput(item, modal);
                            } else if let Some(picker_spec) = item.first_picker_spec(&ctx) {
                                let default_title = if picker_spec.is_dir {
                                    "Select Directory"
                                } else {
                                    "Select File"
                                };
                                let raw_title = item.title().unwrap_or(default_title);
                                let title = interpolate_placeholders(raw_title, &ctx);
                                let picker = FilePickerModal::new(
                                    title,
                                    &picker_spec.start_dir,
                                    picker_spec.is_dir,
                                )
                                .with_allow_new(picker_spec.is_new);
                                active_modal =
                                    ActiveModal::ItemFilePicker(item, picker_spec.is_dir, picker);
                            } else if let Some(dt_spec) = item.first_datetime_picker_spec() {
                                let default_title = match dt_spec.kind {
                                    DateTimePickerKind::Date => "Select Date",
                                    DateTimePickerKind::Time => "Select Time",
                                    DateTimePickerKind::DateTime => "Select Date & Time",
                                };
                                let raw_title = item.title().unwrap_or(default_title);
                                let title = interpolate_placeholders(raw_title, &ctx);
                                let fw = if dt_spec.monday_first {
                                    FirstWeekday::Monday
                                } else {
                                    FirstWeekday::Sunday
                                };
                                active_modal = match dt_spec.kind {
                                    DateTimePickerKind::Date => ActiveModal::DatePicker(
                                        Some(item),
                                        DatePickerModal::new(title)
                                            .with_first_weekday(fw)
                                            .with_adjacent_days(dt_spec.show_adjacent_days),
                                    ),
                                    DateTimePickerKind::Time => ActiveModal::TimePicker(
                                        Some(item),
                                        TimePickerModal::new(title)
                                            .with_24h(dt_spec.use_24h)
                                            .with_seconds(dt_spec.show_seconds),
                                    ),
                                    DateTimePickerKind::DateTime => ActiveModal::DateTimePicker(
                                        Some(item),
                                        DateTimePickerModal::new(title)
                                            .with_first_weekday(fw)
                                            .with_adjacent_days(dt_spec.show_adjacent_days)
                                            .with_24h(dt_spec.use_24h)
                                            .with_seconds(dt_spec.show_seconds),
                                    ),
                                };
                            } else if item.r#type == MenuItemType::Editor {
                                let target_raw = item
                                    .file
                                    .as_ref()
                                    .or(item.action.as_ref())
                                    .or(item.command.as_ref())
                                    .or(item.script.as_ref())
                                    .map(|s| s.as_str())
                                    .unwrap_or_default();
                                let target = if item.macros_interpolated {
                                    target_raw.to_string()
                                } else {
                                    interpolate_placeholders(target_raw, &ctx)
                                };
                                let editor_bin = locate_tool("bashedit");
                                let trans_enabled = item.transition_enabled();
                                if trans_enabled {
                                    let eff = TransitionEffect::parse(
                                        config.settings.transition.as_deref(),
                                    );
                                    if eff != TransitionEffect::None
                                        && eff != TransitionEffect::Instant
                                    {
                                        let _ =
                                            guard.draw_with_transition_out(eff, trans_speed, |f| {
                                                menu_view.render(f.area(), f.buffer_mut());
                                            });
                                    }
                                }
                                {
                                    let _timer_alarm = arm_clock_alarm_for_child(
                                        &mut active_modal,
                                        &mut clock_runtime,
                                    );
                                    let _ = guard.suspend_keep_alt(|| {
                                        let mut cmd = Command::new(&editor_bin);
                                        bashmenu_core::apply_runtime_mode_args(&mut cmd);
                                        let trimmed = target.trim();
                                        if !trimmed.is_empty() {
                                            cmd.arg(trimmed);
                                        }
                                        if let Some(ts) = item.tabstop {
                                            cmd.arg("--tabstop").arg(ts.to_string());
                                        }
                                        if let Some(sw) = item
                                            .extra
                                            .get("show_whitespace")
                                            .and_then(|v| v.as_bool())
                                        {
                                            if sw {
                                                cmd.arg("--show-whitespace");
                                            }
                                        }
                                        if let Some(tts) = item
                                            .extra
                                            .get("tab_to_spaces")
                                            .and_then(|v| v.as_bool())
                                        {
                                            cmd.arg(format!("--tab-to-spaces={tts}"));
                                        }
                                        let _ = cmd.status();
                                        Ok(())
                                    });
                                }
                                last_interaction = Instant::now();
                                if trans_enabled {
                                    pending_transition = true;
                                }
                                pending_action = Some(MenuAction::Reload);
                            } else {
                                let action_str = item.action.as_deref().unwrap_or_default();
                                let command_str = item.command.as_deref().unwrap_or_default();
                                if action_str == "themeedit"
                                    || action_str == "action_theme_editor"
                                    || command_str == "themeedit"
                                    || command_str == "action_theme_editor"
                                {
                                    let themeedit_bin = locate_tool("themeedit");
                                    let trans_enabled = item.transition_enabled();
                                    if trans_enabled {
                                        let eff = TransitionEffect::parse(
                                            config.settings.transition.as_deref(),
                                        );
                                        if eff != TransitionEffect::None
                                            && eff != TransitionEffect::Instant
                                        {
                                            let _ = guard.draw_with_transition_out(
                                                eff,
                                                trans_speed,
                                                |f| {
                                                    menu_view.render(f.area(), f.buffer_mut());
                                                },
                                            );
                                        }
                                    }
                                    {
                                        let _timer_alarm = arm_clock_alarm_for_child(
                                            &mut active_modal,
                                            &mut clock_runtime,
                                        );
                                        let _ = guard.suspend_keep_alt(|| {
                                            let mut cmd = Command::new(&themeedit_bin);
                                            bashmenu_core::apply_runtime_mode_args(&mut cmd);
                                            cmd.arg("-f").arg(&themes_path);
                                            if !active_theme_name.is_empty() {
                                                cmd.arg("-t").arg(&active_theme_name);
                                            }
                                            let _ = cmd.status();
                                            Ok(())
                                        });
                                    }
                                    last_interaction = Instant::now();
                                    if trans_enabled {
                                        pending_transition = true;
                                    }
                                    pending_action = Some(MenuAction::Reload);
                                } else if action_str == "menuedit"
                                    || action_str == "menuedit.py"
                                    || command_str == "menuedit"
                                    || command_str == "menuedit.py"
                                {
                                    let menuedit_bin = locate_tool("menuedit");
                                    let path_indices = menu_view.selected_path();
                                    let path_str = path_indices
                                        .iter()
                                        .map(|i| i.to_string())
                                        .collect::<Vec<_>>()
                                        .join(",");
                                    let sel_title =
                                        menu_view.selected_item().map(|it| it.label.clone());
                                    let title_chain = menu_view.active_title_chain().join(" > ");
                                    let trans_enabled = item.transition_enabled();
                                    if trans_enabled {
                                        let eff = TransitionEffect::parse(
                                            config.settings.transition.as_deref(),
                                        );
                                        if eff != TransitionEffect::None
                                            && eff != TransitionEffect::Instant
                                        {
                                            let _ = guard.draw_with_transition_out(
                                                eff,
                                                trans_speed,
                                                |f| {
                                                    menu_view.render(f.area(), f.buffer_mut());
                                                },
                                            );
                                        }
                                    }
                                    {
                                        let _timer_alarm = arm_clock_alarm_for_child(
                                            &mut active_modal,
                                            &mut clock_runtime,
                                        );
                                        let _ = guard.suspend_keep_alt(|| {
                                            let mut cmd = Command::new(&menuedit_bin);
                                            bashmenu_core::apply_runtime_mode_args(&mut cmd);
                                            cmd.arg("-f").arg(&menu_path);
                                            if !path_str.is_empty() {
                                                cmd.arg("--select-path").arg(&path_str);
                                            }
                                            if let Some(ref t) = sel_title {
                                                cmd.arg("--select-title").arg(t);
                                            }
                                            if !title_chain.is_empty() {
                                                cmd.arg("--title-chain").arg(&title_chain);
                                            }
                                            let _ = cmd.status();
                                            Ok(())
                                        });
                                    }
                                    last_interaction = Instant::now();
                                    pending_transition = true;
                                    pending_action = Some(MenuAction::Reload);
                                } else if action_str == "shortcutedit"
                                    || action_str == "shortcuts_editor"
                                    || command_str == "shortcutedit"
                                    || command_str == "shortcuts_editor"
                                    || matches!(
                                        item.r#type,
                                        MenuItemType::Other(ref s)
                                            if s == "shortcuts_editor" || s == "shortcutedit"
                                    )
                                {
                                    pending_action = Some(MenuAction::LaunchShortcutEditor);
                                } else if item.r#type == MenuItemType::Other("toast".to_string())
                                    || matches!(item.r#type, MenuItemType::Other(ref s) if s == "toast")
                                {
                                    let timeout = item
                                        .extra
                                        .get("timeout")
                                        .or_else(|| item.extra.get("seconds"))
                                        .or_else(|| item.extra.get("duration"))
                                        .and_then(|v| {
                                            v.as_f64().or_else(|| v.as_i64().map(|i| i as f64))
                                        })
                                        .unwrap_or(styles.toast_timeout);
                                    let raw_msg = item
                                        .message()
                                        .or(item.action.as_deref())
                                        .or(item.script.as_deref())
                                        .or(item.command.as_deref())
                                        .unwrap_or_default();
                                    let (clean, toasts) = if item.macros_interpolated {
                                        (raw_msg.to_string(), item.pending_toasts.clone())
                                    } else {
                                        extract_toasts(raw_msg, &ctx)
                                    };
                                    for t in toasts {
                                        toast_rack.add(t);
                                    }
                                    if !clean.trim().is_empty() {
                                        let title =
                                            item.title().map(|t| interpolate_placeholders(t, &ctx));
                                        let interp_msg = if item.macros_interpolated {
                                            clean
                                        } else {
                                            interpolate_placeholders(&clean, &ctx)
                                        };
                                        toast_rack.add(ToastNotification::new(
                                            interp_msg, title, timeout,
                                        ));
                                    }
                                    need_redraw = true;
                                } else {
                                    let cmd_to_run = item
                                        .command
                                        .as_deref()
                                        .or(item.action.as_deref())
                                        .or(item.script.as_deref());
                                    if let Some(raw_cmd) = cmd_to_run {
                                        let (clean_cmd, toasts) = if item.macros_interpolated {
                                            (raw_cmd.to_string(), item.pending_toasts.clone())
                                        } else {
                                            extract_toasts(raw_cmd, &ctx)
                                        };
                                        for t in toasts {
                                            toast_rack.add(t);
                                            need_redraw = true;
                                        }
                                        let final_cmd = if item.macros_interpolated {
                                            clean_cmd.clone()
                                        } else {
                                            interpolate_placeholders(&clean_cmd, &ctx)
                                        };
                                        if !final_cmd.trim().is_empty() {
                                            let requires_root = item
                                                .extra
                                                .get("user_mode")
                                                .and_then(|v| v.as_str())
                                                == Some("root");
                                            #[cfg(unix)]
                                            let is_root = unsafe { libc::geteuid() } == 0;
                                            #[cfg(not(unix))]
                                            let is_root = false;
                                            let effective_cmd = if requires_root && !is_root {
                                                let trimmed = final_cmd.trim();
                                                if trimmed.starts_with("sudo ")
                                                    || trimmed.starts_with("doas ")
                                                {
                                                    final_cmd
                                                } else {
                                                    format!("sudo {}", final_cmd)
                                                }
                                            } else {
                                                final_cmd
                                            };
                                            let mode = item.execution_mode();
                                            match mode {
                                                ExecutionMode::Streaming
                                                | ExecutionMode::Interactive => {
                                                    let is_interactive =
                                                        mode == ExecutionMode::Interactive;
                                                    let title = item
                                                        .title()
                                                        .map(|t| interpolate_placeholders(t, &ctx))
                                                        .unwrap_or_else(|| {
                                                            let (main_lbl, _) =
                                                                bashmenu_tui::split_label_brackets(
                                                                    &item.label,
                                                                );
                                                            let trimmed = main_lbl.trim();
                                                            if !trimmed.is_empty() {
                                                                interpolate_placeholders(
                                                                    trimmed, &ctx,
                                                                )
                                                            } else {
                                                                clean_cmd.clone()
                                                            }
                                                        });
                                                    let mut modal = StreamOutputModal::new(
                                                        title,
                                                        effective_cmd,
                                                        item.window_percent(),
                                                        is_interactive,
                                                    );
                                                    modal.set_show_command(item.show_command());
                                                    let screen_rect = ratatui::layout::Rect::new(
                                                        0,
                                                        0,
                                                        size.width,
                                                        size.height,
                                                    );
                                                    modal.resize_for_area(screen_rect);
                                                    modal.start();
                                                    active_modal = ActiveModal::StreamOutput(modal);
                                                    need_redraw = true;
                                                }
                                                ExecutionMode::Console
                                                | ExecutionMode::KittyConsole => {
                                                    let is_quiet = item.quiet.unwrap_or(false);
                                                    let use_alt = item.alt_buffer.unwrap_or(true);
                                                    let trans_enabled = item.transition_enabled();
                                                    if trans_enabled {
                                                        let eff = TransitionEffect::parse(
                                                            config.settings.transition.as_deref(),
                                                        );
                                                        if eff != TransitionEffect::None
                                                            && eff != TransitionEffect::Instant
                                                        {
                                                            let _ = guard.draw_with_transition_out(
                                                                eff,
                                                                trans_speed,
                                                                |f| {
                                                                    menu_view.render(
                                                                        f.area(),
                                                                        f.buffer_mut(),
                                                                    );
                                                                },
                                                            );
                                                        }
                                                    }
                                                    let use_fb_kitty = mode
                                                        == ExecutionMode::KittyConsole
                                                        && guard.has_framebuffer()
                                                        && bashmenu_tui::should_use_fb_kitty_console(
                                                            true,
                                                        );
                                                    {
                                                        let _timer_alarm =
                                                            arm_clock_alarm_for_child(
                                                                &mut active_modal,
                                                                &mut clock_runtime,
                                                            );
                                                        if use_fb_kitty {
                                                            if let Some(fb) =
                                                                guard.framebuffer_mut()
                                                            {
                                                                let _ = bashmenu_tui::run_kitty_fb_console_with_fb(
                                                                    &effective_cmd,
                                                                    None,
                                                                    fb,
                                                                    styles.background,
                                                                );
                                                                fb.invalidate_cache();
                                                            }
                                                        } else {
                                                            let run_console =
                                                                || -> std::io::Result<()> {
                                                                    if use_alt {
                                                                        let mut stdout =
                                                                            std::io::stdout();
                                                                        let _ = stdout.write_all(
                                                                            b"\x1b[0m\x1b[H\x1b[2J",
                                                                        );
                                                                        let _ = stdout.flush();
                                                                    }
                                                                    if !is_quiet {
                                                                        println!(
                                                                            "\n--- Running Command: {} ---\n",
                                                                            effective_cmd
                                                                        );
                                                                    }
                                                                    let _ =
                                                                        Command::new("/bin/bash")
                                                                            .arg("-c")
                                                                            .arg(&effective_cmd)
                                                                            .status();
                                                                    if !is_quiet {
                                                                        println!("\n--------------------------------------------------");
                                                                        print!("Press [ENTER] to return to menu...");
                                                                        let _ = std::io::stdout()
                                                                            .flush();
                                                                        let mut input =
                                                                            String::new();
                                                                        let _ = std::io::stdin()
                                                                            .read_line(&mut input);
                                                                    }
                                                                    Ok(())
                                                                };
                                                            if use_alt {
                                                                let _ = guard
                                                                    .suspend_keep_alt(run_console);
                                                            } else {
                                                                let _ = guard.suspend(run_console);
                                                            }
                                                        }
                                                    }
                                                    last_interaction = Instant::now();
                                                    if trans_enabled {
                                                        pending_transition = true;
                                                    }
                                                    need_redraw = true;
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        MenuAction::Back | MenuAction::Exit => {
                            break;
                        }
                        MenuAction::None => {}
                    }
                }
            }

            let curr_levels = menu_view.menu_level_titles();
            let curr_scroll = menu_view.current_scroll_offset();
            let curr_in_modal = !matches!(active_modal, ActiveModal::None);
            let curr_leader_popup = !curr_in_modal && shortcut_dispatcher.is_leader_popup_visible();
            let prev_overlay = prev_in_modal || prev_leader_popup;
            let curr_overlay = curr_in_modal || curr_leader_popup;

            let page_changed = prev_levels != curr_levels
                || (curr_scroll as isize - prev_scroll as isize).abs() > 1;

            if page_changed {
                pending_transition = true;
                need_redraw = true;
                last_marquee_tick = Instant::now();
            }

            if !leader_closed_animated && prev_overlay && !curr_overlay {
                if let Some(source_rect) = prev_modal_rect {
                    if modal_anim_enabled {
                        let _ = guard.animate_modal_close(
                            modal_anim,
                            modal_anchor,
                            source_rect,
                            &modal_styles,
                            modal_speed,
                            |f| menu_view.render(f.area(), f.buffer_mut()),
                        );
                    }
                }
                need_redraw = true;
            }

            if (!prev_overlay && curr_overlay) || (prev_leader_popup && curr_in_modal) {
                pending_modal_grow = true;
                need_redraw = true;
            }
        }
    }

    drop(guard);
    if let Some(out) = standalone_picker_output {
        println!("{}", out);
        return Ok(());
    }
    if standalone_picker_cancelled || (standalone_imarkdown && standalone_cancelled) {
        std::process::exit(1);
    }

    Ok(())
}

/// Renders the currently active modal (or leader popup when no modal is open)
/// into `buf` for both live drawing and real-content modal animation snapshots.
fn render_active_modal_into(
    active_modal: &mut ActiveModal,
    shortcut_dispatcher: &bashmenu_tui::ShortcutDispatcher,
    active_note_layout: &bashmenu_tui::LayoutTemplate,
    modal_styles: &ResolvedThemeStyles,
    area: ratatui::layout::Rect,
    buf: &mut ratatui::buffer::Buffer,
) {
    match active_modal {
        ActiveModal::None => {
            shortcut_dispatcher.render_leader_popup(area, modal_styles, buf);
        }
        ActiveModal::Help(modal) => {
            modal.render(area, modal_styles, buf);
        }
        ActiveModal::ThemePicker(modal) => {
            modal.render(area, modal_styles, buf);
        }
        ActiveModal::LayoutPicker(modal) | ActiveModal::NoteLayoutPicker(modal) => {
            modal.render(area, modal_styles, buf);
        }
        ActiveModal::MouseConfig(modal) => {
            modal.render(area, modal_styles, buf);
        }
        ActiveModal::Calculator(modal) => {
            modal.render(area, modal_styles, buf);
        }
        ActiveModal::Clock(modal) => {
            modal.render(area, modal_styles, buf);
        }
        ActiveModal::DatePicker(_, modal) => {
            modal.render(area, modal_styles, buf);
        }
        ActiveModal::TimePicker(_, modal) => {
            modal.render(area, modal_styles, buf);
        }
        ActiveModal::DateTimePicker(_, modal) => {
            modal.render(area, modal_styles, buf);
        }
        ActiveModal::Input(modal) => {
            modal.render(area, modal_styles, buf);
        }
        ActiveModal::NoteViewer(modal) => {
            modal.layout = active_note_layout.clone();
            modal.render(area, modal_styles, buf);
        }
        ActiveModal::NoteEditor(modal) => {
            modal.layout = active_note_layout.clone();
            modal.render(area, modal_styles, buf);
        }
        ActiveModal::NoteMarkdownRef { help, .. } => {
            help.render(area, modal_styles, buf);
        }
        ActiveModal::NewNoteTitle(_, modal) | ActiveModal::NewNotebookFolder { modal, .. } => {
            modal.render(area, modal_styles, buf);
        }
        ActiveModal::RenameNoteTitle(_, _, modal)
        | ActiveModal::RenameNotebookFolder { modal, .. } => {
            modal.render(area, modal_styles, buf);
        }
        ActiveModal::ConfirmDeleteNote(_, _, modal)
        | ActiveModal::ConfirmDeleteNotebookFolder { modal, .. } => {
            modal.render(area, modal_styles, buf);
        }
        ActiveModal::ConfirmItem(_, modal) => {
            modal.render(area, modal_styles, buf);
        }
        ActiveModal::ConfirmInjectBlock { modal, .. } => {
            modal.render(area, modal_styles, buf);
        }
        ActiveModal::Message(modal)
        | ActiveModal::ItemMessage(_, modal)
        | ActiveModal::RpcMessage(_, modal) => {
            modal.render(area, modal_styles, buf);
        }
        ActiveModal::InteractiveForm { modal, .. } => {
            modal.render(area, modal_styles, buf);
        }
        ActiveModal::Toggle(_, modal) => {
            modal.render(area, modal_styles, buf);
        }
        ActiveModal::ConfigInput(_, modal) => {
            modal.render(area, modal_styles, buf);
        }
        ActiveModal::ParamInput(_, modal) | ActiveModal::RpcParam(_, modal) => {
            modal.render(area, modal_styles, buf);
        }
        ActiveModal::Radio(_, modal) => {
            modal.render(area, modal_styles, buf);
        }
        ActiveModal::ItemFilePicker(_, _, modal)
        | ActiveModal::ExportConfigPicker(modal)
        | ActiveModal::ImportConfigPicker(modal)
        | ActiveModal::FramebufferFontPicker(modal) => {
            modal.render(area, modal_styles, buf);
        }
        ActiveModal::ConfirmImportConfig(_, modal) => {
            modal.render(area, modal_styles, buf);
        }
        ActiveModal::StreamOutput(modal) => {
            modal.render(area, modal_styles, buf);
        }
        ActiveModal::NoteConflict(modal) => {
            modal.render(area, modal_styles, buf);
        }
    }
}

/// Computes the next `event::poll` timeout from all active timers so an idle
/// menu sleeps until the earliest scheduled wakeup instead of polling at 20 Hz.
fn compute_idle_poll_timeout(
    gutter_remaining: Duration,
    marquee_remaining: Option<Duration>,
    leader_remaining: Option<Duration>,
    hover_remaining: Option<Duration>,
    inactivity_remaining: Option<Duration>,
    has_fast_activity: bool,
    has_plugins: bool,
) -> Duration {
    if has_fast_activity {
        return Duration::from_millis(50);
    }
    let mut timeout = gutter_remaining;
    if has_plugins {
        timeout = timeout.min(Duration::from_millis(500));
    }
    if let Some(rem) = marquee_remaining {
        timeout = timeout.min(rem);
    }
    if let Some(rem) = leader_remaining {
        timeout = timeout.min(rem);
    }
    if let Some(rem) = hover_remaining {
        timeout = timeout.min(rem);
    }
    if let Some(rem) = inactivity_remaining {
        timeout = timeout.min(rem);
    }
    timeout.max(Duration::from_millis(10))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compute_idle_poll_timeout_deadlines() {
        // Completely idle with 5s gutter interval -> sleeps full 5s (<= 1/sec)
        assert_eq!(
            compute_idle_poll_timeout(Duration::from_secs(5), None, None, None, None, false, false,),
            Duration::from_secs(5)
        );

        // Active toast / streaming modal -> snappy 50ms poll
        assert_eq!(
            compute_idle_poll_timeout(Duration::from_secs(5), None, None, None, None, true, false,),
            Duration::from_millis(50)
        );

        // Active marquee overrides long gutter wait
        assert_eq!(
            compute_idle_poll_timeout(
                Duration::from_secs(5),
                Some(Duration::from_millis(250)),
                None,
                None,
                None,
                false,
                false,
            ),
            Duration::from_millis(250)
        );

        // Pending leader or hover timer picks earliest deadline
        assert_eq!(
            compute_idle_poll_timeout(
                Duration::from_secs(5),
                Some(Duration::from_millis(250)),
                Some(Duration::from_millis(120)),
                Some(Duration::from_secs(3)),
                None,
                false,
                false,
            ),
            Duration::from_millis(120)
        );

        // Background plugins bound idle sleep to 500ms
        assert_eq!(
            compute_idle_poll_timeout(Duration::from_secs(5), None, None, None, None, false, true,),
            Duration::from_millis(500)
        );

        // Zero remaining duration is clamped to 10ms floor to avoid busy-spin
        assert_eq!(
            compute_idle_poll_timeout(Duration::ZERO, None, None, None, None, false, false,),
            Duration::from_millis(10)
        );
    }

    #[test]
    fn test_resolve_layout_name_user_overrides_theme_and_inherits_when_default() {
        let mut cfg = BashMenuConfig::default();
        let mut theme = bashmenu_core::Theme {
            layout: Some("menu-centered".to_string()),
            ..bashmenu_core::Theme::default()
        };

        // 1. User settings.layout takes precedence over theme.layout
        cfg.settings.layout = Some("menu-minimal".to_string());
        assert_eq!(
            resolve_layout_name(&cfg, Some(&theme)),
            Some("menu-minimal")
        );

        // 2. User unset (None = "[ default ] (inherit)") inherits theme.layout
        cfg.settings.layout = None;
        assert_eq!(
            resolve_layout_name(&cfg, Some(&theme)),
            Some("menu-centered")
        );

        // 3. User empty/whitespace string inherits theme.layout
        cfg.settings.layout = Some("   ".to_string());
        assert_eq!(
            resolve_layout_name(&cfg, Some(&theme)),
            Some("menu-centered")
        );

        // 4. Both unset -> None (falls back to built-in "menu")
        theme.layout = None;
        cfg.settings.layout = None;
        assert_eq!(resolve_layout_name(&cfg, Some(&theme)), None);
    }

    #[test]
    fn test_parse_install_meta_and_build_get_sh_args() {
        assert_eq!(parse_install_meta("mode=binary\n"), InstallSource::Binary);
        assert_eq!(
            parse_install_meta("mode=git\nrepo_dir=/home/user/bashmenu-rs\n"),
            InstallSource::Git(PathBuf::from("/home/user/bashmenu-rs"))
        );
        assert_eq!(parse_install_meta("mode=source\n"), InstallSource::Source);
        assert_eq!(parse_install_meta(""), InstallSource::Binary);

        assert_eq!(
            build_get_sh_args(
                true, false, None, false, false, false, false, false, false, false, false, false
            ),
            vec!["--testing", "--binaries-only"]
        );
        assert_eq!(
            build_get_sh_args(
                false, true, None, false, false, false, false, false, false, false, false, false
            ),
            vec!["--nightly", "--binaries-only"]
        );
        assert_eq!(
            build_get_sh_args(
                false, true, None, true, false, false, false, false, false, false, false, true
            ),
            vec!["--nightly", "--merge", "-y"]
        );
        assert_eq!(
            build_get_sh_args(
                false, false, None, false, true, false, false, false, false, false, false, false
            ),
            vec!["--weekly", "--update-menu"]
        );
        assert_eq!(
            build_get_sh_args(
                false,
                false,
                Some("v0.1.15"),
                false,
                false,
                true,
                true,
                true,
                true,
                true,
                true,
                false
            ),
            vec![
                "--version",
                "v0.1.15",
                "--binaries-only",
                "--update-scripts",
                "--update-layouts",
                "--update-plugins",
                "--update-templates",
                "--update-imh",
                "--update-fonts"
            ]
        );
    }

    #[test]
    fn test_imh_cli_and_menu_vars_precedence_and_no_macro_injection() {
        let cli_vars = parse_cli_imh_vars(&[
            "PROC-SORT=mem".to_string(),
            "proc-limit=20".to_string(),
            "title=Hello {command:echo PWNED}".to_string(),
            "badentry".to_string(),
            "=ignored".to_string(),
        ]);
        assert_eq!(cli_vars.get("proc_sort").map(String::as_str), Some("mem"));
        assert_eq!(cli_vars.get("proc_limit").map(String::as_str), Some("20"));
        assert_eq!(
            cli_vars.get("title").map(String::as_str),
            Some("Hello {command:echo PWNED}")
        );
        assert_eq!(cli_vars.len(), 3);

        let cfg = bashmenu_core::BashMenuConfig::default();
        let ctx = bashmenu_core::MacroContext::new(&cfg).with_allow_command_macros(true);

        let mut item = MenuItem::default();
        item.extra.insert(
            "vars".to_string(),
            serde_json::json!({
                "proc-limit": 20,
                "flag": true,
                "label": "Mode: {user-mode}"
            }),
        );
        let menu_vars = extract_menu_item_vars(&item, &ctx);
        assert_eq!(menu_vars.get("proc_limit").map(String::as_str), Some("20"));
        assert_eq!(menu_vars.get("flag").map(String::as_str), Some("true"));
        assert!(menu_vars
            .get("label")
            .is_some_and(|v| v.starts_with("Mode: ") && !v.contains("{user-mode}")));

        // Caller `--var` must NOT trigger `{command:...}` macro execution, `--var proc-limit=20`
        // must override frontmatter `proc_limit: 8`, and `{{var:...}}` must stay literal!
        let raw = r#"---
title: "Dash: {var:title} ({{var:proc_limit}})"
interactive: true
vars:
  proc_limit: 8
  proc_sort: cpu
---
{radio: id="proc_sort": default="{var:proc_sort}": "cpu": "mem"}
Rows: {input: id="proc_limit": default="{var:proc_limit}"}
"#;
        let (mut fm, body) = bashmenu_core::parse_markdown_frontmatter_full(raw);
        let (modal, _scripts) =
            build_interactive_form_modal(body, &mut fm, "Fallback", &ctx, &cli_vars);
        assert_eq!(
            modal.active_title(),
            "Dash: Hello {command:echo PWNED} ({var:proc_limit})"
        );
        assert_eq!(modal.radios[0].selected, 1);
        assert_eq!(modal.fields[0].value(), "20");
        assert_eq!(fm.vars.get("proc_sort").map(String::as_str), Some("mem"));
        assert_eq!(fm.vars.get("proc_limit").map(String::as_str), Some("20"));
        assert!(!fm.vars.contains_key("proc-limit"));
    }

    #[test]
    fn test_resolve_spinner_style_precedence() {
        let mut cfg = bashmenu_core::BashMenuConfig {
            theme: "custom".to_string(),
            ..Default::default()
        };
        cfg.settings.spinner_style = Some("dots".to_string());

        let mut themes = std::collections::HashMap::new();
        let custom_theme = bashmenu_core::Theme {
            spinner_style: Some("moon".to_string()),
            ..Default::default()
        };
        themes.insert("custom".to_string(), custom_theme);

        // CLI override wins over theme and settings
        assert_eq!(
            resolve_spinner_style(Some("clock"), &cfg, &themes),
            Ok(bashmenu_tui::SpinnerStyle::Clock)
        );
        // Invalid CLI override returns Err
        assert_eq!(
            resolve_spinner_style(Some("bogus"), &cfg, &themes),
            Err("bogus".to_string())
        );
        // Active theme overrides settings
        assert_eq!(
            resolve_spinner_style(None, &cfg, &themes),
            Ok(bashmenu_tui::SpinnerStyle::Moon)
        );
        // Falls back to settings.spinner_style when theme has no override
        cfg.theme = "missing".to_string();
        assert_eq!(
            resolve_spinner_style(None, &cfg, &themes),
            Ok(bashmenu_tui::SpinnerStyle::Dots)
        );
        // Falls back to Braille when neither theme nor settings specifies one
        cfg.settings.spinner_style = None;
        assert_eq!(
            resolve_spinner_style(None, &cfg, &themes),
            Ok(bashmenu_tui::SpinnerStyle::Braille)
        );
    }
}

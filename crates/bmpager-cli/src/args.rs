//! Command line arguments parser for bmpager.

use std::path::PathBuf;

/// Parsed command line options for `bmpager`.
#[derive(Debug, Clone)]
pub struct PagerArgs {
    /// File paths passed as command-line arguments to view
    pub files: Vec<PathBuf>,
    /// Whether to strip all ANSI colors and escape codes
    pub strip_colors: bool,
    /// Whether to show the bottom help status hints
    pub show_help_hints: bool,
    /// Whether editing and external opening of the file is allowed
    pub allow_file: bool,
    /// Specific text editor executable or command override
    pub editor_mode: Option<String>,
    /// Maximum line threshold before spooling to disk
    pub max_lines: usize,
    /// Associated underlying file path for piped or spool inputs
    pub associated_file: Option<PathBuf>,
    /// Shell command executed to reload document contents
    pub reload_cmd: Option<String>,
    /// Initial line number to jump to on launch
    pub start_line: Option<usize>,
    /// Initial search pattern to find and jump to on launch
    pub start_pattern: Option<String>,
    /// Whether to render input source with Markdown formatting
    pub markdown: bool,
    /// Print formatted/highlighted output directly to stdout and exit (skip interactive pager)
    pub tty: bool,
    /// Whether to soft-wrap non-markdown plain/ANSI text to terminal width
    pub wrap_text: bool,
    /// Whether to download and cache remote `http(s)://` Markdown images (opt-in)
    pub remote_images: bool,
    /// Optional base directory for resolving relative Markdown images and links
    pub base_dir: Option<PathBuf>,
    /// Explicit syntax highlighting language (e.g. "rust", "markdown", "bash", "plain")
    pub syntax: Option<String>,
    /// Disable syntax highlighting for code files and Markdown fenced code blocks
    pub no_syntax: bool,
    /// Optional theme override name from `bashmenu.themes`
    pub theme: Option<String>,
    /// Override active locale (e.g. "en_US", "es_ES")
    pub locale: Option<String>,
    /// Load configuration and theme files from current working directory
    pub local: bool,
    /// Load configuration and theme files strictly from repository defaults directory
    pub repo: bool,
    /// Disable reading on-disk configuration and theme files
    pub no_config: bool,
    /// Debug mode: load configuration normally, but block all saves
    pub no_save: bool,
}

impl Default for PagerArgs {
    /// Returns default pager arguments with color formatting and help hints enabled.
    fn default() -> Self {
        Self {
            files: Vec::new(),
            strip_colors: false,
            show_help_hints: true,
            allow_file: true,
            editor_mode: None,
            max_lines: 1_000_000,
            associated_file: None,
            reload_cmd: None,
            start_line: None,
            start_pattern: None,
            markdown: false,
            tty: false,
            wrap_text: false,
            remote_images: false,
            base_dir: None,
            syntax: None,
            no_syntax: false,
            theme: None,
            locale: None,
            local: false,
            repo: false,
            no_config: false,
            no_save: false,
        }
    }
}

/// Prints the CLI usage instructions and command-line options for `bmpager`.
pub fn print_usage() {
    println!("{}", bashmenu_core::t!("cli.bmpager.usage"));
}

/// Parses command-line arguments into structured `PagerArgs`.
pub fn parse_cli_args() -> Result<PagerArgs, String> {
    bashmenu_core::preinit_locale_from_args(true);
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let mut args = PagerArgs::default();
    let mut i = 0;

    while i < raw_args.len() {
        let arg = &raw_args[i];

        if arg == "-h" || arg == "--help" {
            print_usage();
            std::process::exit(0);
        } else if arg == "-V" || arg == "--version" {
            println!("bmpager {}", bashmenu_core::FULL_VERSION);
            std::process::exit(0);
        } else if arg == "-i"
            || arg == "--imh"
            || arg == "--markdown"
            || arg == "--html"
            || arg == "-m"
        {
            args.markdown = true;
        } else if arg == "-t" || arg == "--tty" {
            args.tty = true;
        } else if arg == "-w" || arg == "--wrap" || arg == "--wrap-text" {
            args.wrap_text = true;
        } else if arg == "--remote-images" {
            args.remote_images = true;
        } else if let Some(val) = arg.strip_prefix("--base-dir=") {
            args.base_dir = Some(PathBuf::from(val));
        } else if arg == "--base-dir" {
            i += 1;
            if i >= raw_args.len() {
                return Err(bashmenu_core::t!("bmpager.arg_needs_value", flag => "--base-dir"));
            }
            args.base_dir = Some(PathBuf::from(&raw_args[i]));
        } else if arg == "--no-syntax" {
            args.no_syntax = true;
        } else if let Some(val) = arg.strip_prefix("--syntax=") {
            args.syntax = Some(val.to_string());
        } else if arg == "--syntax" {
            i += 1;
            if i >= raw_args.len() {
                return Err(bashmenu_core::t!("bmpager.arg_needs_value", flag => "--syntax"));
            }
            args.syntax = Some(raw_args[i].clone());
        } else if let Some(val) = arg.strip_prefix("--theme=") {
            args.theme = Some(val.to_string());
        } else if arg == "--theme" {
            i += 1;
            if i >= raw_args.len() {
                return Err(bashmenu_core::t!("bmpager.arg_needs_value", flag => "--theme"));
            }
            args.theme = Some(raw_args[i].clone());
        } else if arg == "-c" || arg == "--no-color" || arg == "--no-colour" {
            args.strip_colors = true;
        } else if arg == "--no-help" {
            args.show_help_hints = false;
        } else if arg == "--no-file" || arg == "--no-edit" || arg == "--view-only" {
            args.allow_file = false;
        } else if arg == "--builtin-editor" || arg == "--bm-editor" {
            args.editor_mode = Some("builtin".to_string());
        } else if arg == "--system-editor" || arg == "--default-editor" {
            args.editor_mode = Some("default".to_string());
        } else if let Some(val) = arg.strip_prefix("--editor=") {
            args.editor_mode = Some(val.to_string());
        } else if arg == "--editor" {
            i += 1;
            if i >= raw_args.len() {
                return Err(bashmenu_core::t!("bmpager.arg_needs_value", flag => "--editor"));
            }
            args.editor_mode = Some(raw_args[i].clone());
        } else if let Some(val) = arg.strip_prefix("--max-lines=") {
            args.max_lines = val
                .parse::<usize>()
                .map_err(|_| bashmenu_core::t!("bmpager.arg_invalid_line_limit", value => val))?;
        } else if arg == "--max-lines" {
            i += 1;
            if i >= raw_args.len() {
                return Err(bashmenu_core::t!("bmpager.arg_needs_value", flag => "--max-lines"));
            }
            args.max_lines = raw_args[i].parse::<usize>().map_err(
                |_| bashmenu_core::t!("bmpager.arg_invalid_line_limit", value => &raw_args[i]),
            )?;
        } else if let Some(val) = arg.strip_prefix("--file=") {
            args.associated_file = Some(PathBuf::from(val));
        } else if arg == "--file" {
            i += 1;
            if i >= raw_args.len() {
                return Err(bashmenu_core::t!("bmpager.arg_needs_value", flag => "--file"));
            }
            args.associated_file = Some(PathBuf::from(&raw_args[i]));
        } else if let Some(val) = arg.strip_prefix("--edit-target=") {
            args.associated_file = Some(PathBuf::from(val));
        } else if arg == "--edit-target" {
            i += 1;
            if i >= raw_args.len() {
                return Err(bashmenu_core::t!("bmpager.arg_needs_value", flag => "--edit-target"));
            }
            args.associated_file = Some(PathBuf::from(&raw_args[i]));
        } else if let Some(val) = arg.strip_prefix("--reload-cmd=") {
            args.reload_cmd = Some(val.to_string());
        } else if arg == "--reload-cmd" {
            i += 1;
            if i >= raw_args.len() {
                return Err(bashmenu_core::t!("bmpager.arg_needs_value", flag => "--reload-cmd"));
            }
            args.reload_cmd = Some(raw_args[i].clone());
        } else if arg == "--local" {
            args.local = true;
        } else if arg == "--repo" {
            args.repo = true;
        } else if arg == "--no-config" {
            args.no_config = true;
        } else if arg == "-N" || arg == "--no-save" {
            args.no_save = true;
        } else if let Some(val) = arg.strip_prefix("--locale=") {
            args.locale = Some(val.to_string());
        } else if arg == "-l" || arg == "--locale" {
            i += 1;
            if i >= raw_args.len() {
                return Err(bashmenu_core::t!("bmpager.arg_needs_value", flag => "--locale"));
            }
            args.locale = Some(raw_args[i].clone());
        } else if let Some(pat) = arg.strip_prefix("+/") {
            args.start_pattern = Some(pat.to_string());
        } else if let Some(line_str) = arg.strip_prefix('+') {
            if line_str.is_empty() {
                return Err(bashmenu_core::t!("bmpager.arg_invalid_plus"));
            }
            let n = line_str.parse::<usize>().map_err(
                |_| bashmenu_core::t!("bmpager.arg_invalid_line_number", value => line_str),
            )?;
            args.start_line = Some(n);
        } else if arg == "--" {
            i += 1;
            while i < raw_args.len() {
                args.files.push(PathBuf::from(&raw_args[i]));
                i += 1;
            }
            break;
        } else if arg.starts_with('-') {
            return Err(bashmenu_core::t!("bmpager.arg_unknown_option", option => arg));
        } else {
            args.files.push(PathBuf::from(arg));
        }

        i += 1;
    }

    Ok(args)
}

//! Standalone `bm-kitty` CLI wrapper for running Kitty Graphics Protocol
//! applications (such as `terminal-browser`, `yazi`, `chafa`, or `timg`) on
//! bare Linux TTYs via `/dev/fb0`, with zero-overhead native passthrough when
//! already inside Kitty, Ghostty, or WezTerm.

use std::path::PathBuf;
use std::process;

use bashmenu_core::{get_user_config_dir, load_config};
use bashmenu_tui::{run_kitty_fb_console, tty_mouse, KittyConsoleOptions};
use clap::Parser;
use ratatui::style::Color;

/// Run a Kitty Graphics Protocol application on a bare Linux TTY (`/dev/fb0`)
/// or pass through natively on Kitty-capable terminals.
#[derive(Parser, Debug)]
#[command(
    name = "bm-kitty",
    version = bashmenu_core::FULL_VERSION,
    about = "Run Kitty Graphics Protocol apps on Linux /dev/fb0 TTYs (or natively in Kitty/Ghostty/WezTerm)"
)]
struct Args {
    /// Optional Nerd Font / TrueType font specification for /dev/fb0 rendering
    #[arg(long)]
    font: Option<String>,

    /// Optional path to bashmenu.yml (defaults to ~/.config/bashmenu/bashmenu.yml)
    #[arg(short, long)]
    config: Option<PathBuf>,

    /// Command and arguments to execute
    #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
    command: Vec<String>,
}

fn main() {
    let args = Args::parse();

    let mut fb_font = args.font;
    let cfg_path = args
        .config
        .unwrap_or_else(|| get_user_config_dir().join("bashmenu.yml"));
    if let Ok(cfg) = load_config(&cfg_path) {
        if fb_font.is_none() {
            fb_font = cfg.settings.framebuffer_font.clone();
        }
        tty_mouse::apply_config(tty_mouse::TtyMouseConfig {
            enabled: cfg.settings.tty_mouse_enabled.unwrap_or(true),
            touchpad_enabled: cfg.settings.tty_touchpad_enabled.unwrap_or(true),
            speed: cfg.settings.tty_mouse_speed.unwrap_or(1.0),
            natural_scroll: cfg.settings.tty_mouse_natural_scroll.unwrap_or(false),
        });
    }

    let opts = KittyConsoleOptions {
        fb_font,
        default_bg: Color::Black,
    };

    let (program, rest) = match args.command.split_first() {
        Some((p, r)) => (p.as_str(), r),
        None => process::exit(2),
    };

    match run_kitty_fb_console(program, Some(rest), &opts) {
        Ok(code) => process::exit(code),
        Err(e) => {
            eprintln!("bm-kitty: failed to run '{}': {}", program, e);
            process::exit(1);
        }
    }
}

//! Standalone `bm-kitty` Linux framebuffer (`/dev/fb0`) terminal emulator and
//! Kitty Graphics Protocol runner.
//!
//! Launches an interactive shell (`$SHELL` / `/bin/bash`) when invoked with no
//! command, or runs any command/application (such as `terminal-browser`, `yazi`,
//! `chafa`, or `timg`) on bare Linux TTYs via `/dev/fb0` with visible cursor,
//! alternate-screen image isolation, scrollback history, incremental dirty-row
//! repaints, clean shell job control, and global `shortcuts.yml` leader-key
//! interception (with double-tap passthrough). Automatically passes through
//! natively with zero overhead when already inside Kitty, Ghostty, or WezTerm.

use std::path::{Path, PathBuf};
use std::process::{self, Command};

use bashmenu_core::{
    get_user_config_dir, load_config, load_shortcuts, MenuItemType, ShortcutEntry,
};
use bashmenu_tui::{
    run_kitty_fb_console_with_handler, tty_mouse, KittyConsoleOptions, DEFAULT_SCROLLBACK_LINES,
};
use clap::Parser;
use ratatui::style::Color;

/// Standalone Linux `/dev/fb0` terminal emulator with Kitty Graphics Protocol
/// support (or native passthrough in Kitty/Ghostty/WezTerm).
#[derive(Parser, Debug)]
#[command(
    name = "bm-kitty",
    version = bashmenu_core::FULL_VERSION,
    about = "Standalone Linux /dev/fb0 terminal emulator with Kitty Graphics Protocol support"
)]
struct Args {
    /// Optional Nerd Font / TrueType font specification for /dev/fb0 rendering
    #[arg(long)]
    font: Option<String>,

    /// Optional path to bashmenu.yml (defaults to ~/.config/bashmenu/bashmenu.yml)
    #[arg(short, long)]
    config: Option<PathBuf>,

    /// Optional path to shortcuts.yml (defaults to ~/.config/bashmenu/shortcuts.yml)
    #[arg(long)]
    shortcuts: Option<PathBuf>,

    /// Disable global leader-key shortcut interception from shortcuts.yml
    #[arg(long)]
    no_shortcuts: bool,

    /// Number of normal-screen scrollback history lines to retain (0 disables scrollback)
    #[arg(long, default_value_t = DEFAULT_SCROLLBACK_LINES)]
    scrollback: usize,

    /// Command and arguments to execute (defaults to interactive $SHELL or /bin/bash)
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    command: Vec<String>,
}

/// Resolves the interactive shell to launch when `bm-kitty` is invoked with no command.
fn resolve_default_shell() -> String {
    if let Ok(shell) = std::env::var("SHELL") {
        let trimmed = shell.trim();
        if !trimmed.is_empty() && Path::new(trimmed).is_file() {
            return trimmed.to_string();
        }
    }
    "/bin/bash".to_string()
}

/// Locates a sibling BashMenu suite binary (`bashmenu`, `bashedit`, `bmpager`, etc.)
/// next to the running `bm-kitty` executable, falling back to `PATH`.
fn locate_suite_tool(name: &str) -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    PathBuf::from(name)
}

/// Expands simple non-interactive path/env placeholders commonly found in
/// `shortcuts.yml` entries (`{config_dir}`, `{scripts_dir}`, `{home}`,
/// `{env:VAR}`, and leading `~/`).
fn expand_shortcut_placeholders(raw: &str, config_dir: &Path) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    let scripts_dir = config_dir.join("scripts");
    let mut out = raw
        .replace("{config_dir}", &config_dir.to_string_lossy())
        .replace("{scripts_dir}", &scripts_dir.to_string_lossy())
        .replace("{home}", &home);

    // Expand `{env:VAR}` tokens.
    while let Some(start) = out.find("{env:") {
        if let Some(rel_end) = out[start + 5..].find('}') {
            let end = start + 5 + rel_end;
            let var_name = &out[start + 5..end];
            let val = std::env::var(var_name).unwrap_or_default();
            out.replace_range(start..=end, &val);
        } else {
            break;
        }
    }

    if let Some(rest) = out.strip_prefix("~/") {
        if !home.is_empty() {
            out = format!("{}/{}", home.trim_end_matches('/'), rest);
        }
    }
    out
}

/// Builds the `(program, args)` command line for launching a `shortcuts.yml`
/// entry from `bm-kitty`'s global leader-key handler.
fn build_shortcut_command(
    entry: &ShortcutEntry,
    config_dir: &Path,
) -> Option<(PathBuf, Vec<String>)> {
    if let Some(macro_name) = entry.builtin_macro() {
        let lower = macro_name.to_ascii_lowercase();
        let cmd = match lower.as_str() {
            "{text_editor}" | "{editor}" | "{bashedit}" => {
                (locate_suite_tool("bashedit"), Vec::new())
            }
            "{menu_editor}" | "{menuedit}" => (
                locate_suite_tool("menuedit"),
                vec![
                    "-f".to_string(),
                    config_dir
                        .join("bashmenu.mnu")
                        .to_string_lossy()
                        .into_owned(),
                ],
            ),
            "{theme_editor}" | "{themeedit}" => (
                locate_suite_tool("themeedit"),
                vec![
                    "-f".to_string(),
                    config_dir
                        .join("bashmenu.themes")
                        .to_string_lossy()
                        .into_owned(),
                ],
            ),
            "{shortcut_editor}" | "{shortcutedit}" => (
                locate_suite_tool("shortcutedit"),
                vec![
                    "-f".to_string(),
                    config_dir
                        .join("shortcuts.yml")
                        .to_string_lossy()
                        .into_owned(),
                ],
            ),
            "{help}" => {
                let doc = config_dir.join("assets").join("docs").join("index.md");
                if doc.is_file() {
                    (
                        locate_suite_tool("bmpager"),
                        vec![
                            "--markdown".to_string(),
                            "--remote-images".to_string(),
                            doc.to_string_lossy().into_owned(),
                        ],
                    )
                } else {
                    (locate_suite_tool("bashmenu"), Vec::new())
                }
            }
            "{calculator}" | "{calc}" => {
                (locate_suite_tool("bashmenu"), vec!["--calc".to_string()])
            }
            "{clock}" => (locate_suite_tool("bashmenu"), vec!["--clock".to_string()]),
            "{theme_picker}"
            | "{layout_picker}"
            | "{note_layout_picker}"
            | "{mouse_settings}"
            | "{menu}"
            | "{bashmenu}"
            | "{notes}"
            | "{notebooks}" => (locate_suite_tool("bashmenu"), Vec::new()),
            _ => return None,
        };
        return Some(cmd);
    }

    if matches!(entry.r#type, MenuItemType::Notebook) {
        return Some((locate_suite_tool("bashmenu"), Vec::new()));
    }

    if matches!(entry.r#type, MenuItemType::Editor) {
        let target = entry
            .file
            .as_deref()
            .or(entry.action.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let mut args = Vec::new();
        if let Some(tabstop) = entry.tabstop {
            args.push("--tabstop".to_string());
            args.push(tabstop.to_string());
        }
        if let Some(raw) = target {
            // Skip interactive BashMenu picker macros (e.g. `{file_picker:...}`)
            // that cannot run standalone without the menu UI.
            if !raw.contains("{file_picker") && !raw.contains("{param") {
                args.push(expand_shortcut_placeholders(raw, config_dir));
            }
        }
        return Some((locate_suite_tool("bashedit"), args));
    }

    let raw = match entry.r#type {
        MenuItemType::Script => entry.script.as_deref().or(entry.action.as_deref()),
        _ => entry
            .command
            .as_deref()
            .or(entry.action.as_deref())
            .or(entry.script.as_deref()),
    }
    .map(str::trim)
    .filter(|s| !s.is_empty())?;

    // Skip commands requiring interactive BashMenu-only prompt macros.
    if raw.contains("{param") || raw.contains("{file_picker") || raw.contains("{dir_picker") {
        return None;
    }

    let expanded = expand_shortcut_placeholders(raw, config_dir);
    if expanded.ends_with(".md") || expanded.ends_with(".html") {
        let path = Path::new(&expanded);
        if path.is_file() {
            return Some((
                locate_suite_tool("bashmenu"),
                vec!["--imh".to_string(), expanded],
            ));
        }
    }

    Some((PathBuf::from("/bin/bash"), vec!["-c".to_string(), expanded]))
}

fn launch_shortcut_entry(entry: &ShortcutEntry, config_dir: &Path) {
    if let Some((prog, args)) = build_shortcut_command(entry, config_dir) {
        let _ = Command::new(prog).args(args).status();
    }
}

fn main() {
    let args = Args::parse();

    let mut fb_font = args.font;
    let (config_dir, cfg_path) = if let Some(custom_cfg) = args.config {
        let dir = custom_cfg
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(get_user_config_dir);
        (dir, custom_cfg)
    } else {
        let dir = get_user_config_dir();
        let path = dir.join("bashmenu.yml");
        (dir, path)
    };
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

    let shortcuts = if args.no_shortcuts {
        None
    } else {
        let sc_path = args
            .shortcuts
            .unwrap_or_else(|| config_dir.join("shortcuts.yml"));
        load_shortcuts(&sc_path).ok()
    };

    let opts = KittyConsoleOptions {
        fb_font,
        default_bg: Color::Black,
        scrollback_lines: args.scrollback,
        shortcuts,
    };

    let default_shell;
    let (program, rest): (&str, &[String]) = match args.command.split_first() {
        Some((p, r)) => (p.as_str(), r),
        None => {
            default_shell = resolve_default_shell();
            (default_shell.as_str(), &[])
        }
    };

    let sc_config_dir = config_dir.clone();
    let handler = move |entry: &ShortcutEntry| {
        launch_shortcut_entry(entry, &sc_config_dir);
    };

    match run_kitty_fb_console_with_handler(program, Some(rest), &opts, Some(handler)) {
        Ok(code) => process::exit(code),
        Err(e) => {
            eprintln!("bm-kitty: failed to run '{}': {}", program, e);
            process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_shortcut_command_builtins_and_shell() {
        let cfg_dir = Path::new("/tmp/bm-test-cfg");

        let editor = ShortcutEntry {
            key: "<leader> e".to_string(),
            r#type: MenuItemType::Builtin,
            action: Some("{text_editor}".to_string()),
            enabled: true,
            ..Default::default()
        };
        let (prog, args) = build_shortcut_command(&editor, cfg_dir).expect("editor cmd");
        assert_eq!(prog.file_name().and_then(|s| s.to_str()), Some("bashedit"));
        assert!(args.is_empty());

        let calc = ShortcutEntry {
            key: "<leader> c".to_string(),
            r#type: MenuItemType::Builtin,
            action: Some("{calculator}".to_string()),
            enabled: true,
            ..Default::default()
        };
        let (prog, args) = build_shortcut_command(&calc, cfg_dir).expect("calc cmd");
        assert_eq!(prog.file_name().and_then(|s| s.to_str()), Some("bashmenu"));
        assert_eq!(args, vec!["--calc"]);

        let clock = ShortcutEntry {
            key: "<leader> w".to_string(),
            r#type: MenuItemType::Builtin,
            action: Some("{clock}".to_string()),
            enabled: true,
            ..Default::default()
        };
        let (prog, args) = build_shortcut_command(&clock, cfg_dir).expect("clock cmd");
        assert_eq!(prog.file_name().and_then(|s| s.to_str()), Some("bashmenu"));
        assert_eq!(args, vec!["--clock"]);

        let menu_ed = ShortcutEntry {
            key: "<leader> m".to_string(),
            r#type: MenuItemType::Builtin,
            action: Some("{menu_editor}".to_string()),
            enabled: true,
            ..Default::default()
        };
        let (prog, args) = build_shortcut_command(&menu_ed, cfg_dir).expect("menuedit cmd");
        assert_eq!(prog.file_name().and_then(|s| s.to_str()), Some("menuedit"));
        assert_eq!(args, vec!["-f", "/tmp/bm-test-cfg/bashmenu.mnu"]);

        let shell_cmd = ShortcutEntry {
            key: "<leader> s".to_string(),
            r#type: MenuItemType::Command,
            command: Some("echo {config_dir}".to_string()),
            enabled: true,
            ..Default::default()
        };
        let (prog, args) = build_shortcut_command(&shell_cmd, cfg_dir).expect("shell cmd");
        assert_eq!(prog, PathBuf::from("/bin/bash"));
        assert_eq!(args, vec!["-c", "echo /tmp/bm-test-cfg"]);
    }

    #[test]
    fn test_resolve_default_shell_non_empty() {
        let sh = resolve_default_shell();
        assert!(!sh.is_empty());
    }
}

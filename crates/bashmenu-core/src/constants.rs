//! Shared localized documentation, help texts, and reference tables.
//!
//! All multi-line help modal bodies live in the YAML locale files
//! (`locales/en_us.yml`, `locales/es_es.yml`, etc.) under the `help.*` keys.

use crate::config::get_user_config_dir;
use crate::macro_engine::{
    get_runtime_path_mode, interpolate_placeholders, MacroContext, RuntimePathMode,
};
use crate::t;
use std::path::PathBuf;

/// Resolves the on-disk path for a documentation file in `assets/docs/<filename>`,
/// strictly respecting the active runtime path mode (`--repo`, `--local`,
/// `--no-config`, or standard).
pub fn resolve_tool_doc_path(filename: &str) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    match get_runtime_path_mode() {
        RuntimePathMode::Repo { dev_dir } => {
            candidates.push(dev_dir.join("assets/docs").join(filename));
        }
        RuntimePathMode::Local { config_dir } => {
            candidates.push(config_dir.join("assets/docs").join(filename));
        }
        RuntimePathMode::NoConfig { .. } => {
            return None;
        }
        RuntimePathMode::Standard => {
            candidates.push(get_user_config_dir().join("assets/docs").join(filename));
            candidates.push(PathBuf::from("/usr/local/share/bashmenu/assets/docs").join(filename));
            candidates.push(PathBuf::from("/opt/bashmenu/assets/docs").join(filename));
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

/// Loads a tool's Markdown manual from `assets/docs/<filename>` (honoring the
/// active runtime path mode) with a compile-time embedded fallback so `F1` help
/// works identically in `--repo`, `--local`, `--no-config`, and installed modes.
pub fn load_tool_doc_markdown(filename: &str) -> String {
    if let Some(path) = resolve_tool_doc_path(filename) {
        if let Ok(content) = std::fs::read_to_string(path) {
            return content;
        }
    }
    match filename {
        "bashedit.md" => include_str!("../../../assets/docs/bashedit.md").to_string(),
        "menuedit.md" => include_str!("../../../assets/docs/menuedit.md").to_string(),
        "themeedit.md" => include_str!("../../../assets/docs/themeedit.md").to_string(),
        "shortcutedit.md" => include_str!("../../../assets/docs/shortcutedit.md").to_string(),
        "layouts.md" => include_str!("../../../assets/docs/layouts.md").to_string(),
        _ => format!("# Documentation\n\nManual `{filename}` not found."),
    }
}

/// Returns the localized placeholder reference body (`help.placeholders_body`).
pub fn placeholder_help_text() -> String {
    t!("help.placeholders_body")
}

/// Returns the localized Markdown syntax reference (`help.markdown_reference`).
pub fn markdown_reference_text() -> String {
    t!("help.markdown_reference")
}

/// Returns `true` when running inside a Termux Android environment.
fn is_termux_env() -> bool {
    std::env::var("TERMUX_VERSION").is_ok()
        || std::env::var("PREFIX")
            .map(|p| p.contains("com.termux"))
            .unwrap_or(false)
}

/// Returns `true` if a placeholder token does not apply to the current OS/environment.
fn is_placeholder_na(token: &str) -> bool {
    match token {
        "{termux_properties}" | "{termux_storage}" => !is_termux_env(),
        "{powershell_profile}" => !cfg!(windows) && std::env::var("PROFILE").is_err(),
        "{appdata}" => !cfg!(windows) && std::env::var("APPDATA").is_err(),
        "{userprofile}" => !cfg!(windows) && std::env::var("USERPROFILE").is_err(),
        "{prefix}" => cfg!(windows) && std::env::var("PREFIX").is_err(),
        "{bashrc}" | "{bash_aliases}" | "{zshrc}" | "{profile}" | "{bash_profile}"
        | "{zprofile}" | "{shell_profile}" | "{vimrc}" | "{nanorc}" => cfg!(windows),
        _ => false,
    }
}

/// Renders [`placeholder_help_text`] with live expanded values in 3-column tables.
///
/// Platform-unavailable placeholders display `na`; empty/unset values display `null`.
pub fn render_placeholder_help_text(ctx: &MacroContext) -> String {
    let raw = placeholder_help_text();
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('|') && trimmed.ends_with('|') {
            let parts: Vec<&str> = trimmed.split('|').collect();
            if parts.len() == 5 {
                let c0 = parts[1].trim();
                let c1 = parts[2].trim();
                let c2 = parts[3].trim();
                let is_delim = parts[1..4]
                    .iter()
                    .all(|p| p.trim().chars().all(|ch| ch == '-' || ch == ':'));
                let is_header = !c0.contains('{') && !c2.contains('{');
                if is_delim || is_header {
                    out.push(line.to_string());
                    continue;
                }

                let col0 = interpolate_placeholders(c0, ctx);
                let col1 = interpolate_placeholders(c1, ctx);
                let col2 = if is_placeholder_na(c2) {
                    "na".to_string()
                } else {
                    let expanded = interpolate_placeholders(c2, ctx);
                    let clean = expanded.replace(['\r', '\n'], " ").replace('|', "/");
                    if matches!(c2, "{battery}" | "{battery_stat}" | "{battery_status}")
                        && clean.trim().eq_ignore_ascii_case("n/a")
                    {
                        "na".to_string()
                    } else if clean.trim().is_empty() {
                        "null".to_string()
                    } else {
                        clean
                    }
                };
                out.push(format!("| {} | {} | {} |", col0, col1, col2));
                continue;
            }
        }
        out.push(interpolate_placeholders(line, ctx));
    }
    out.join("\n")
}

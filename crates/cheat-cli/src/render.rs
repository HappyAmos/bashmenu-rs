//! Cheatsheet rendering via `bmpager` or terminal stdout fallback.

use bashmenu_core::t;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{exit, Command};

/// Locates `bmpager` binary in executable directory, user bin, or PATH.
pub fn find_bmpager() -> Option<PathBuf> {
    let companion = bashmenu_core::locate_companion_tool("bmpager");
    if companion.is_file() {
        return Some(companion);
    }
    find_in_path("bmpager")
}

/// Searches directories in `$PATH` for a given binary name.
fn find_in_path(binary_name: &str) -> Option<PathBuf> {
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let full_path = dir.join(binary_name);
            if full_path.is_file() {
                return Some(full_path);
            }
        }
    }
    None
}

/// Displays a Markdown file via `bmpager` with terminal stdout fallback.
pub fn display_markdown(file_path: &Path) {
    // 1. Try to render via native bmpager
    if let Some(bmpager) = find_bmpager() {
        let mut cmd = Command::new(bmpager);
        bashmenu_core::apply_runtime_mode_args(&mut cmd);
        cmd.arg("--markdown");
        cmd.arg(file_path);

        if let Ok(status) = cmd.status() {
            if !status.success() {
                let code = status.code().unwrap_or(130);
                exit(code);
            }
            return;
        }
    }

    // 2. Fallback: print raw file contents to stdout
    match fs::read_to_string(file_path) {
        Ok(content) => {
            print!("{content}");
        }
        Err(err) => {
            let path_str = file_path.display().to_string();
            let err_str = err.to_string();
            eprintln!(
                "{}",
                t!("cheat.error_reading", path => &path_str, err => &err_str)
            );
            exit(1);
        }
    }
}

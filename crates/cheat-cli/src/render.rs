//! Cheatsheet rendering via `bmpager` or terminal stdout fallback.

use bashmenu_core::t;
use std::fs;
use std::io::{stdout, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{exit, Command, Stdio};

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
///
/// - When `formatted_tty` is `true` (`-T` / `--ttyf`), invokes `bmpager --markdown --tty`
///   to print formatted ANSI Markdown/HTML directly to stdout and exit.
/// - When `raw_tty` is `true` (`-t` / `--tty`), bypasses `bmpager` and prints
///   the raw file contents directly to stdout.
/// - Otherwise, opens the file interactively in `bmpager --markdown`.
pub fn display_markdown(file_path: &Path, raw_tty: bool, formatted_tty: bool) {
    // 1. Try to render via native bmpager unless raw --tty/-t was requested (without --ttyf)
    if formatted_tty || !raw_tty {
        if let Some(bmpager) = find_bmpager() {
            let mut cmd = Command::new(bmpager);
            bashmenu_core::apply_runtime_mode_args(&mut cmd);
            cmd.arg("--markdown");
            if formatted_tty {
                cmd.arg("--tty");
            }
            cmd.arg(file_path);

            if let Ok(status) = cmd.status() {
                if !status.success() {
                    let code = status.code().unwrap_or(130);
                    exit(code);
                }
                return;
            }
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

/// Builds the `https://cheat.sh` URL for an optional cheatsheet query.
///
/// When `query` is `None` or empty, returns `"https://cheat.sh/"` to fetch the
/// standard landing document. Whitespace inside a query is encoded as `+` per
/// `cheat.sh` conventions.
pub fn build_cheat_sh_url(query: Option<&str>) -> String {
    let trimmed = query
        .map(str::trim)
        .map(|s| s.trim_start_matches('/'))
        .unwrap_or("");
    if trimmed.is_empty() {
        return "https://cheat.sh/".to_string();
    }
    let encoded = trimmed.split_whitespace().collect::<Vec<_>>().join("+");
    format!("https://cheat.sh/{encoded}")
}

const WEB_CONNECT_TIMEOUT_SECS: &str = "5";
const WEB_MAX_TIME_SECS: &str = "15";

/// Fetches a cheatsheet from `https://cheat.sh` via `curl` and displays it
/// through `bmpager` (when attached to a TTY and `force_tty` is `false`) or
/// writes directly to stdout.
pub fn fetch_and_display_web_cheatsheet(query: Option<&str>, force_tty: bool) {
    let url = build_cheat_sh_url(query);
    let output = match Command::new("curl")
        .args([
            "-fsSL",
            "--connect-timeout",
            WEB_CONNECT_TIMEOUT_SECS,
            "--max-time",
            WEB_MAX_TIME_SECS,
            &url,
        ])
        .output()
    {
        Ok(out) => out,
        Err(err) => {
            let err_str = err.to_string();
            eprintln!("{}", t!("cheat.curl_not_found", err => &err_str));
            exit(1);
        }
    };

    if !output.status.success() {
        let code = output.status.code().unwrap_or(1).to_string();
        let err_str = String::from_utf8_lossy(&output.stderr).trim().to_string();
        eprintln!(
            "{}",
            t!("cheat.web_fetch_failed", url => &url, code => &code, err => &err_str)
        );
        exit(1);
    }

    if !force_tty && stdout().is_terminal() {
        if let Some(bmpager) = find_bmpager() {
            let mut cmd = Command::new(bmpager);
            bashmenu_core::apply_runtime_mode_args(&mut cmd);
            cmd.stdin(Stdio::piped());

            if let Ok(mut child) = cmd.spawn() {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(&output.stdout);
                }
                if let Ok(status) = child.wait() {
                    if !status.success() {
                        let code = status.code().unwrap_or(130);
                        exit(code);
                    }
                    return;
                }
            }
        }
    }

    let _ = stdout().write_all(&output.stdout);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_cheat_sh_url_defaults_and_queries() {
        assert_eq!(build_cheat_sh_url(None), "https://cheat.sh/");
        assert_eq!(build_cheat_sh_url(Some("")), "https://cheat.sh/");
        assert_eq!(build_cheat_sh_url(Some("   ")), "https://cheat.sh/");
        assert_eq!(build_cheat_sh_url(Some("/")), "https://cheat.sh/");
        assert_eq!(build_cheat_sh_url(Some("curl")), "https://cheat.sh/curl");
        assert_eq!(
            build_cheat_sh_url(Some("/python/list")),
            "https://cheat.sh/python/list"
        );
        assert_eq!(
            build_cheat_sh_url(Some("rust read file")),
            "https://cheat.sh/rust+read+file"
        );
    }
}

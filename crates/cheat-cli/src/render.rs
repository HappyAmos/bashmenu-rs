//! Cheatsheet rendering via `bmpager` or terminal stdout fallback.

use bashmenu_core::{t, Spinner, SpinnerStyle};
use std::fs;
use std::io::{stderr, stdout, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{exit, Command, Stdio};
use std::thread;
use std::time::Duration;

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

/// Resolves the configured [`SpinnerStyle`] from user settings and active theme,
/// falling back to [`SpinnerStyle::Braille`].
fn resolve_cheat_spinner_style() -> SpinnerStyle {
    let cfg_path = bashmenu_core::resolve_app_path("bashmenu.yml");
    let cfg = bashmenu_core::load_config(&cfg_path).ok();
    let theme_style = cfg.as_ref().and_then(|c| {
        let themes_path = bashmenu_core::resolve_app_path("bashmenu.themes");
        let themes = bashmenu_core::load_themes(&themes_path).ok()?;
        themes
            .get(&c.theme)
            .and_then(|th| th.spinner_style.as_deref())
            .and_then(SpinnerStyle::parse)
    });
    theme_style
        .or_else(|| {
            cfg.as_ref()
                .and_then(|c| c.settings.spinner_style.as_deref())
                .and_then(SpinnerStyle::parse)
        })
        .unwrap_or_default()
}

/// RAII guard that hides the terminal cursor while a stderr spinner is active
/// and clears the spinner line + restores the cursor on drop.
struct CheatSpinnerGuard {
    active: bool,
}

impl CheatSpinnerGuard {
    fn enter() -> Self {
        let _ = write!(stderr(), "\x1b[?25l");
        let _ = stderr().flush();
        Self { active: true }
    }
}

impl Drop for CheatSpinnerGuard {
    fn drop(&mut self) {
        if self.active {
            let _ = write!(stderr(), "\r\x1b[2K\x1b[?25h");
            let _ = stderr().flush();
        }
    }
}

/// Fetches a cheatsheet from `https://cheat.sh` via `curl` and displays it
/// through `bmpager` (when attached to a TTY and `force_tty` is `false`) or
/// writes directly to stdout.
pub fn fetch_and_display_web_cheatsheet(query: Option<&str>, force_tty: bool) {
    let url = build_cheat_sh_url(query);
    #[cfg(unix)]
    let sig_guard = bashmenu_core::spinner::SpinnerSignalGuard::install();

    let mut child = match Command::new("curl")
        .args([
            "-fsSL",
            "--connect-timeout",
            WEB_CONNECT_TIMEOUT_SECS,
            "--max-time",
            WEB_MAX_TIME_SECS,
            &url,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(err) => {
            let err_str = err.to_string();
            eprintln!("{}", t!("cheat.curl_not_found", err => &err_str));
            exit(1);
        }
    };

    // Drain stdout and stderr in background threads so curl never blocks on full pipes.
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let stdout_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut r) = stdout_pipe {
            let _ = r.read_to_end(&mut buf);
        }
        buf
    });
    let stderr_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut r) = stderr_pipe {
            let _ = r.read_to_end(&mut buf);
        }
        buf
    });

    let show_spinner = stderr().is_terminal();
    let wait_result: std::io::Result<std::process::ExitStatus> = if show_spinner {
        let style = resolve_cheat_spinner_style();
        let safe_label =
            bashmenu_core::spinner::sanitize_spinner_label(&format!("Fetching {url}..."));
        let spinner = Spinner::new(style, safe_label);
        let poll_step = style.tick_interval().min(Duration::from_millis(50));
        let mut guard: Option<CheatSpinnerGuard> = None;
        let mut last_line = String::new();
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut interrupted_sig: i32 = 0;
        let res = loop {
            #[cfg(unix)]
            {
                let sig = sig_guard.received_signal();
                if sig != 0 {
                    bashmenu_core::spinner::SpinnerSignalGuard::terminate_child(&mut child, sig);
                    interrupted_sig = sig;
                    break child.wait();
                }
            }
            match child.try_wait() {
                Ok(Some(st)) => break Ok(st),
                Ok(None) => {
                    if guard.is_none() {
                        guard = Some(CheatSpinnerGuard::enter());
                    }
                    let line = spinner.render_plain();
                    if line != last_line {
                        let _ = write!(stderr(), "\r\x1b[2K{line}");
                        let _ = stderr().flush();
                        last_line = line;
                    }
                    thread::sleep(poll_step);
                }
                Err(e) => break Err(e),
            }
        };
        drop(guard);
        if interrupted_sig != 0 {
            let _ = stdout_handle.join();
            let _ = stderr_handle.join();
            #[cfg(unix)]
            drop(sig_guard);
            exit(128 + interrupted_sig);
        }
        res
    } else {
        child.wait()
    };

    #[cfg(unix)]
    drop(sig_guard);

    let status = match wait_result {
        Ok(st) => st,
        Err(err) => {
            let _ = stdout_handle.join();
            let _ = stderr_handle.join();
            let err_str = err.to_string();
            eprintln!("{}", t!("cheat.curl_not_found", err => &err_str));
            exit(1);
        }
    };

    let stdout_bytes = stdout_handle.join().unwrap_or_default();
    let stderr_bytes = stderr_handle.join().unwrap_or_default();

    if !status.success() {
        let code = status.code().unwrap_or(1).to_string();
        let err_str = String::from_utf8_lossy(&stderr_bytes).trim().to_string();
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
                    let _ = stdin.write_all(&stdout_bytes);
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

    let _ = stdout().write_all(&stdout_bytes);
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

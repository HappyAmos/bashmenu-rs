//! Local Unix-domain-socket UI-RPC client/server and interactive Markdown
//! script runner for `interactive: true` Markdown documents (`bashmenu-bash`).

#[cfg(unix)]
use bashmenu_core::{
    is_valid_bash_identifier, parse_interactive_markdown, MarkdownSegment, UI_RPC_BIN_ENV,
    UI_RPC_SOCKET_ENV,
};
use bashmenu_core::{MarkdownFrontmatter, ScriptBlock, UiRpcRequest, UiRpcResponse};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

/// A single UI-RPC request awaiting handling by the BashMenu TUI event loop.
pub struct PendingUiRpc {
    /// Deserialized request payload from the running script.
    pub request: UiRpcRequest,
    /// One-shot reply channel to unblock the script once the user responds.
    pub reply_tx: mpsc::Sender<UiRpcResponse>,
}

/// Final result produced once an interactive Markdown session finishes running.
pub struct InteractiveMdResult {
    /// Parsed YAML frontmatter from the Markdown document.
    pub frontmatter: MarkdownFrontmatter,
    /// Fallback title (filename) when `frontmatter.title` is `None`.
    pub fallback_title: String,
    /// Combined Markdown body (static segments + captured script stdout).
    pub markdown_body: String,
    /// Exit code of the last executed script block (`0` on success).
    pub exit_code: i32,
    /// Captured standard error output from executed script blocks.
    pub stderr: String,
}

/// Live background session running an `interactive: true` Markdown document.
pub struct InteractiveMdSession {
    /// Incoming modal/toast/placeholder requests from the running script.
    pub rpc_rx: mpsc::Receiver<PendingUiRpc>,
    /// Final rendered Markdown notification once all segments complete.
    pub done_rx: mpsc::Receiver<InteractiveMdResult>,
    /// Cancellation flag shared with the runner & socket listener threads.
    cancel_flag: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Drop for InteractiveMdSession {
    fn drop(&mut self) {
        self.cancel_flag
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Handles `--ui-rpc-*` client invocations from inside a running
/// `bashmenu-<lang>` script. Returns `Some(exit_code)` if a UI-RPC flag was
/// handled (so `main()` should exit immediately without initializing the TUI).
pub fn maybe_run_ui_rpc_client(args: &[String]) -> Option<i32> {
    let flag = args.get(1)?.as_str();
    let req = match flag {
        "--ui-rpc-param" => UiRpcRequest::Param {
            title: args.get(2).cloned().unwrap_or_default(),
            text: args.get(3).cloned().unwrap_or_default(),
            default_value: args.get(4).cloned().unwrap_or_default(),
            masked: args
                .get(5)
                .map(|s| s == "1" || s == "true")
                .unwrap_or(false),
        },
        "--ui-rpc-message" => UiRpcRequest::Message {
            title: args.get(2).cloned().unwrap_or_default(),
            text: args.get(3).cloned().unwrap_or_default(),
        },
        "--ui-rpc-toast" => UiRpcRequest::Toast {
            duration_secs: args.get(2).and_then(|s| s.parse::<f64>().ok()),
            text: args.get(3).cloned().unwrap_or_default(),
        },
        "--ui-rpc-placeholder" => UiRpcRequest::Placeholder {
            text: args.get(2).cloned().unwrap_or_default(),
        },
        "--ui-rpc-set-var" => UiRpcRequest::SetVar {
            id: args.get(2).cloned().unwrap_or_default(),
            value: args.get(3).cloned().unwrap_or_default(),
        },
        "--ui-rpc-clipboard-copy" => UiRpcRequest::ClipboardCopy {
            text: args.get(2).cloned().unwrap_or_default(),
        },
        "--ui-rpc-goto" => UiRpcRequest::GotoPage {
            page: args.get(2).cloned().unwrap_or_default(),
        },
        "--ui-rpc-set-content" => UiRpcRequest::SetContent {
            id: args.get(2).cloned().unwrap_or_default(),
            content: args.get(3).cloned().unwrap_or_default(),
        },
        _ => return None,
    };

    Some(send_ui_rpc_request(&req))
}

#[cfg(unix)]
fn send_ui_rpc_request(req: &UiRpcRequest) -> i32 {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;

    let Ok(sock_path) = std::env::var(UI_RPC_SOCKET_ENV) else {
        return 1;
    };
    let Ok(mut stream) = UnixStream::connect(&sock_path) else {
        return 1;
    };
    let Ok(line) = serde_json::to_string(req) else {
        return 1;
    };
    if writeln!(stream, "{line}").is_err() || stream.flush().is_err() {
        return 1;
    }

    let mut reader = BufReader::new(stream);
    let mut resp_line = String::new();
    if reader.read_line(&mut resp_line).is_err() {
        return 1;
    }
    let Ok(resp) = serde_json::from_str::<UiRpcResponse>(&resp_line) else {
        return 1;
    };
    if !resp.value.is_empty() {
        print!("{}", resp.value);
        let _ = std::io::stdout().flush();
    }
    if resp.ok && !resp.cancelled {
        0
    } else {
        1
    }
}

#[cfg(not(unix))]
fn send_ui_rpc_request(_req: &UiRpcRequest) -> i32 {
    1
}

/// Generates a 128-bit unpredictable hex token for socket and temp script names.
#[cfg(unix)]
fn random_hex_token() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut bytes = [0u8; 16];
    let filled = std::fs::File::open("/dev/urandom")
        .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut bytes))
        .is_ok();
    if !filled {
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

#[cfg(unix)]
fn runtime_base_dir() -> PathBuf {
    if let Ok(rt) = std::env::var("XDG_RUNTIME_DIR") {
        let trimmed = rt.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if p.is_dir() {
                return p;
            }
        }
    }
    std::env::temp_dir()
}

/// Validates that a `bashmenu-<lang>` identifier contains only safe filename/command
/// characters (no path separators or traversal).
#[cfg(unix)]
fn is_safe_language_token(lang: &str) -> bool {
    !lang.is_empty()
        && !lang.contains("..")
        && lang
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'+' | b'.'))
}

/// Locates an executable by absolute path or `$PATH` lookup.
#[cfg(unix)]
fn find_executable_in_path(name: &str) -> Option<PathBuf> {
    let p = Path::new(name);
    if p.is_absolute() {
        return p.is_file().then(|| p.to_path_buf());
    }
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let cand = dir.join(name);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

/// Resolved execution plan for a `bashmenu-<lang>` script block.
#[cfg(unix)]
struct ScriptExecutionPlan {
    /// Interpreter executable path, or `None` when executing a `#!` script directly.
    interpreter: Option<PathBuf>,
    /// Extra flags inserted before the script path (e.g. `["-f"]` for `awk`).
    extra_args: Vec<&'static str>,
    /// Temp script file extension (without leading dot).
    extension: &'static str,
    /// Prepared script source written to disk.
    source: String,
    /// File mode bits (`0o600` for interpreter-run scripts, `0o700` for shebang scripts).
    mode: u32,
}

/// Resolves how to execute a `bashmenu-<lang>` code block via `BASHMENU_BIN`
/// and `BASHMENU_IPC_SOCK`.
#[cfg(unix)]
fn build_script_execution_plan(language: &str, code: &str) -> Result<ScriptExecutionPlan, String> {
    if !is_safe_language_token(language) {
        return Err(format!(
            "Invalid interactive block language identifier: `bashmenu-{language}`"
        ));
    }

    let (candidates, extra_args, extension, prepend_php): (&[&str], &[&str], &str, bool) =
        match language {
            "bash" => (&["/bin/bash", "bash"], &[], "sh", false),
            "sh" => (&["/bin/sh", "sh"], &[], "sh", false),
            "zsh" => (&["zsh"], &[], "zsh", false),
            "fish" => (&["fish"], &[], "fish", false),
            "js" | "javascript" | "node" => (&["node", "nodejs"], &[], "js", false),
            "mjs" => (&["node", "nodejs"], &[], "mjs", false),
            "cjs" => (&["node", "nodejs"], &[], "cjs", false),
            "ts" | "typescript" => (&["tsx", "ts-node", "bun", "node"], &[], "ts", false),
            "py" | "python" | "python3" => (&["python3", "python"], &[], "py", false),
            "pl" | "perl" => (&["perl"], &[], "pl", false),
            "php" => (&["php"], &[], "php", true),
            "rb" | "ruby" => (&["ruby"], &[], "rb", false),
            "lua" => (&["lua", "luajit"], &[], "lua", false),
            "awk" => (&["awk"], &["-f"], "awk", false),
            "pwsh" | "powershell" => (&["pwsh", "powershell"], &[], "ps1", false),
            "r" | "rscript" => (&["Rscript"], &[], "R", false),
            _ => (&[], &[], "script", false),
        };

    // Unknown language with explicit shebang: execute directly via chmod 0700.
    if candidates.is_empty() && code.starts_with("#!") {
        return Ok(ScriptExecutionPlan {
            interpreter: None,
            extra_args: Vec::new(),
            extension,
            source: code.to_string(),
            mode: 0o700,
        });
    }

    let resolved = if candidates.is_empty() {
        find_executable_in_path(language).ok_or_else(|| {
            format!("Interpreter for `bashmenu-{language}` not found in PATH (tried: {language})")
        })?
    } else {
        candidates
            .iter()
            .find_map(|cand| find_executable_in_path(cand))
            .ok_or_else(|| {
                format!(
                    "Interpreter for `bashmenu-{language}` not found in PATH (tried: {})",
                    candidates.join(", ")
                )
            })?
    };

    let source = if prepend_php {
        let trimmed = code.trim_start();
        if trimmed.starts_with("<?") || trimmed.starts_with("#!") {
            code.to_string()
        } else {
            format!("<?php\n{code}")
        }
    } else {
        code.to_string()
    };

    Ok(ScriptExecutionPlan {
        interpreter: Some(resolved),
        extra_args: extra_args.to_vec(),
        extension,
        source,
        mode: 0o600,
    })
}

/// Spawns a background runner for an `interactive: true` Markdown document.
///
/// Executes each `bashmenu-bash` code block in order while relaying live UI-RPC
/// modal requests (`{param}`, `{message}`, `{toast}`) back to the TUI event loop.
pub fn spawn_interactive_markdown(
    frontmatter: MarkdownFrontmatter,
    fallback_title: String,
    raw_body: String,
    self_bin: PathBuf,
    initial_vars: HashMap<String, String>,
) -> std::io::Result<InteractiveMdSession> {
    spawn_interactive_markdown_with_args(
        frontmatter,
        fallback_title,
        raw_body,
        self_bin,
        initial_vars,
        Vec::new(),
    )
}

/// Spawns a background runner for an `interactive: true` Markdown document with
/// explicit positional CLI arguments (`$1`, `$2`, ...) passed to `bashmenu-bash`.
#[cfg(unix)]
pub fn spawn_interactive_markdown_with_args(
    frontmatter: MarkdownFrontmatter,
    fallback_title: String,
    raw_body: String,
    self_bin: PathBuf,
    initial_vars: HashMap<String, String>,
    script_args: Vec<String>,
) -> std::io::Result<InteractiveMdSession> {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    use std::os::unix::net::UnixListener;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    let base_dir = runtime_base_dir();
    let sock_path = base_dir.join(format!("bashmenu_ui_rpc_{}.sock", random_hex_token()));
    let _ = std::fs::remove_file(&sock_path);
    let listener = UnixListener::bind(&sock_path)?;
    let _ = std::fs::set_permissions(&sock_path, std::fs::Permissions::from_mode(0o600));
    let _ = listener.set_nonblocking(true);

    let (rpc_tx, rpc_rx) = mpsc::channel::<PendingUiRpc>();
    let (done_tx, done_rx) = mpsc::channel::<InteractiveMdResult>();
    let stop_flag = Arc::new(AtomicBool::new(false));
    let stop_listener = Arc::clone(&stop_flag);
    let sock_for_listener = sock_path.clone();

    // 1. Socket listener thread
    let listener_handle = std::thread::spawn(move || {
        while !stop_listener.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let mut line = String::new();
                    let read_ok = {
                        let mut reader = BufReader::new(&stream);
                        reader.read_line(&mut line).is_ok()
                    };
                    if !read_ok || line.trim().is_empty() {
                        continue;
                    }
                    let resp = match serde_json::from_str::<UiRpcRequest>(&line) {
                        Ok(request) => {
                            let (reply_tx, reply_rx) = mpsc::channel();
                            if rpc_tx.send(PendingUiRpc { request, reply_tx }).is_ok() {
                                reply_rx.recv().unwrap_or(UiRpcResponse {
                                    ok: false,
                                    value: String::new(),
                                    cancelled: true,
                                })
                            } else {
                                UiRpcResponse {
                                    ok: false,
                                    value: String::new(),
                                    cancelled: true,
                                }
                            }
                        }
                        Err(_) => UiRpcResponse {
                            ok: false,
                            value: String::new(),
                            cancelled: false,
                        },
                    };
                    if let Ok(json) = serde_json::to_string(&resp) {
                        let _ = writeln!(stream, "{json}");
                        let _ = stream.flush();
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
        let _ = std::fs::remove_file(&sock_for_listener);
    });

    // 2. Script execution thread
    let cancel_for_session = Arc::clone(&stop_flag);
    std::thread::spawn(move || {
        let segments = parse_interactive_markdown(&raw_body);
        let mut combined_md = String::new();
        let mut last_exit_code: i32 = 0;
        let mut combined_stderr = String::new();

        for seg in segments {
            if stop_flag.load(Ordering::Relaxed) {
                break;
            }
            match seg {
                MarkdownSegment::Markdown(md) => {
                    combined_md.push_str(&md);
                }
                MarkdownSegment::Script { language, code } => {
                    match build_script_execution_plan(&language, &code) {
                        Ok(plan) => {
                            let script_path = base_dir.join(format!(
                                "bashmenu_md_script_{}.{}",
                                random_hex_token(),
                                plan.extension
                            ));
                            let write_res = std::fs::OpenOptions::new()
                                .write(true)
                                .create_new(true)
                                .mode(plan.mode)
                                .open(&script_path)
                                .and_then(|mut f| {
                                    f.write_all(plan.source.as_bytes())?;
                                    f.flush()
                                });
                            match write_res {
                                Ok(()) => {
                                    let mut cmd = match plan.interpreter {
                                        Some(ref interp) => {
                                            let mut c = std::process::Command::new(interp);
                                            for flag in &plan.extra_args {
                                                c.arg(flag);
                                            }
                                            c.arg(&script_path);
                                            c
                                        }
                                        None => std::process::Command::new(&script_path),
                                    };
                                    cmd.args(&script_args)
                                        .env(UI_RPC_SOCKET_ENV, &sock_path)
                                        .env(UI_RPC_BIN_ENV, &self_bin);
                                    if let Ok(form_json) = serde_json::to_string(&initial_vars) {
                                        cmd.env(bashmenu_core::UI_RPC_FORM_JSON_ENV, form_json);
                                    }
                                    if let Ok(vars_json) = serde_json::to_string(&frontmatter.vars)
                                    {
                                        cmd.env(bashmenu_core::UI_RPC_VARS_JSON_ENV, vars_json);
                                    }
                                    for (k, v) in &frontmatter.vars {
                                        if let Some(env_key) = bashmenu_core::var_name_to_env_key(k)
                                        {
                                            let safe_val = if v.contains('\0') {
                                                v.replace('\0', "")
                                            } else {
                                                v.clone()
                                            };
                                            cmd.env(env_key, safe_val);
                                        }
                                    }
                                    for (k, v) in &initial_vars {
                                        if is_valid_bash_identifier(k) {
                                            cmd.env(k, v);
                                        }
                                    }
                                    cmd.stdin(std::process::Stdio::null())
                                        .stdout(std::process::Stdio::piped())
                                        .stderr(std::process::Stdio::piped());
                                    let out = cmd.spawn().and_then(|mut child| {
                                        let stdout_pipe = child.stdout.take();
                                        let stderr_pipe = child.stderr.take();
                                        let stdout_handle = std::thread::spawn(move || {
                                            let mut buf = Vec::new();
                                            if let Some(mut r) = stdout_pipe {
                                                let _ =
                                                    std::io::Read::read_to_end(&mut r, &mut buf);
                                            }
                                            buf
                                        });
                                        let stderr_handle = std::thread::spawn(move || {
                                            let mut buf = Vec::new();
                                            if let Some(mut r) = stderr_pipe {
                                                let _ =
                                                    std::io::Read::read_to_end(&mut r, &mut buf);
                                            }
                                            buf
                                        });
                                        let status = loop {
                                            if stop_flag.load(Ordering::Relaxed) {
                                                let _ = child.kill();
                                                break child.wait()?;
                                            }
                                            if let Some(st) = child.try_wait()? {
                                                break st;
                                            }
                                            std::thread::sleep(std::time::Duration::from_millis(
                                                25,
                                            ));
                                        };
                                        let stdout = stdout_handle.join().unwrap_or_default();
                                        let stderr = stderr_handle.join().unwrap_or_default();
                                        Ok(std::process::Output {
                                            status,
                                            stdout,
                                            stderr,
                                        })
                                    });
                                    let _ = std::fs::remove_file(&script_path);
                                    match out {
                                        Ok(output) => {
                                            last_exit_code = output.status.code().unwrap_or(1);
                                            let stderr_text =
                                                String::from_utf8_lossy(&output.stderr);
                                            if !stderr_text.trim().is_empty() {
                                                if !combined_stderr.is_empty()
                                                    && !combined_stderr.ends_with('\n')
                                                {
                                                    combined_stderr.push('\n');
                                                }
                                                combined_stderr.push_str(&stderr_text);
                                            }
                                            let stdout = String::from_utf8_lossy(&output.stdout);
                                            if !stdout.trim().is_empty() {
                                                if !combined_md.is_empty()
                                                    && !combined_md.ends_with('\n')
                                                {
                                                    combined_md.push('\n');
                                                }
                                                combined_md.push_str(&stdout);
                                                if !combined_md.ends_with('\n') {
                                                    combined_md.push('\n');
                                                }
                                            }
                                        }
                                        Err(err) => {
                                            last_exit_code = 1;
                                            if !combined_stderr.is_empty() {
                                                combined_stderr.push('\n');
                                            }
                                            combined_stderr.push_str(&err.to_string());
                                        }
                                    }
                                }
                                Err(err) => {
                                    last_exit_code = 1;
                                    if !combined_stderr.is_empty() {
                                        combined_stderr.push('\n');
                                    }
                                    combined_stderr.push_str(&err.to_string());
                                }
                            }
                        }
                        Err(err_msg) => {
                            last_exit_code = 1;
                            if !combined_stderr.is_empty() && !combined_stderr.ends_with('\n') {
                                combined_stderr.push('\n');
                            }
                            combined_stderr.push_str(&err_msg);
                            combined_md.push_str(&format!("\n> {err_msg}\n"));
                        }
                    }
                }
            }
        }

        stop_flag.store(true, Ordering::Relaxed);
        let _ = listener_handle.join();
        let _ = std::fs::remove_file(&sock_path);

        let _ = done_tx.send(InteractiveMdResult {
            frontmatter,
            fallback_title,
            markdown_body: combined_md,
            exit_code: last_exit_code,
            stderr: combined_stderr,
        });
    });

    Ok(InteractiveMdSession {
        rpc_rx,
        done_rx,
        cancel_flag: cancel_for_session,
    })
}

#[cfg(not(unix))]
pub fn spawn_interactive_markdown_with_args(
    frontmatter: MarkdownFrontmatter,
    fallback_title: String,
    raw_body: String,
    _self_bin: PathBuf,
    _initial_vars: HashMap<String, String>,
    _script_args: Vec<String>,
) -> std::io::Result<InteractiveMdSession> {
    let (_rpc_tx, rpc_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    let _ = done_tx.send(InteractiveMdResult {
        frontmatter,
        fallback_title,
        markdown_body: raw_body,
        exit_code: 0,
        stderr: String::new(),
    });
    Ok(InteractiveMdSession {
        rpc_rx,
        done_rx,
        cancel_flag: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
    })
}

/// Spawns a background runner for a single named reserved `bashmenu-<lang>:id="..."`
/// script block triggered by a `{button: action="..."}` press or `{run:...}` directive.
pub fn spawn_reserved_script_block(
    script: ScriptBlock,
    frontmatter: MarkdownFrontmatter,
    fallback_title: String,
    self_bin: PathBuf,
    initial_vars: HashMap<String, String>,
    script_args: Vec<String>,
) -> std::io::Result<InteractiveMdSession> {
    let wrapped = format!("````bashmenu-{}\n{}\n````\n", script.language, script.code);
    spawn_interactive_markdown_with_args(
        frontmatter,
        fallback_title,
        wrapped,
        self_bin,
        initial_vars,
        script_args,
    )
}

/// Resolves the path to the currently running `bashmenu` executable for UI-RPC callbacks.
pub fn current_bashmenu_exe() -> PathBuf {
    std::env::current_exe().unwrap_or_else(|_| Path::new("bashmenu").to_path_buf())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn test_is_safe_language_token_rejects_traversal_and_slashes() {
        assert!(is_safe_language_token("bash"));
        assert!(is_safe_language_token("python3"));
        assert!(is_safe_language_token("javascript"));
        assert!(is_safe_language_token("c++"));
        assert!(!is_safe_language_token(""));
        assert!(!is_safe_language_token("../sh"));
        assert!(!is_safe_language_token("/bin/sh"));
        assert!(!is_safe_language_token("python;rm"));
    }

    #[test]
    fn test_build_script_execution_plan_bash_sh_missing_and_shebang() {
        // Bash and POSIX sh both run verbatim via the unified interpreter table
        let bash_plan =
            build_script_execution_plan("bash", "echo hi\n").expect("bash should resolve on unix");
        assert_eq!(bash_plan.extension, "sh");
        assert_eq!(bash_plan.source, "echo hi\n");
        assert_eq!(bash_plan.mode, 0o600);

        let sh_plan =
            build_script_execution_plan("sh", "echo hi\n").expect("sh should resolve on unix");
        assert_eq!(sh_plan.extension, "sh");
        assert_eq!(sh_plan.source, "echo hi\n");
        assert_eq!(sh_plan.mode, 0o600);

        // Missing interpreter returns a clear error message
        let missing = build_script_execution_plan("nonexistent_interp_xyz", "print(1)");
        assert!(missing.is_err());
        let err = missing.err().unwrap_or_default();
        assert!(err.contains("not found in PATH"));

        // Unknown language with explicit shebang executes directly with 0o700
        let shebang_plan =
            build_script_execution_plan("customlang", "#!/bin/sh\necho from-shebang\n")
                .expect("shebang fallback should succeed");
        assert!(shebang_plan.interpreter.is_none());
        assert_eq!(shebang_plan.mode, 0o700);
    }

    #[test]
    fn test_spawn_interactive_markdown_option_a_exports_env_and_args() {
        let fake_bin = PathBuf::from("/usr/local/bin/bashmenu");
        let mut initial_vars = HashMap::new();
        initial_vars.insert("studentName".to_string(), "Ada".to_string());

        let doc = "\
````bashmenu-sh
printf 'BIN=%s|SOCK=%s|NAME=%s|ARG=%s\n' \"$BASHMENU_BIN\" \"${BASHMENU_IPC_SOCK:+set}\" \"$studentName\" \"$1\"
````
";

        let session = spawn_interactive_markdown_with_args(
            MarkdownFrontmatter::default(),
            "test.md".to_string(),
            doc.to_string(),
            fake_bin.clone(),
            initial_vars.clone(),
            vec!["arg1".to_string()],
        )
        .expect("spawn sh interactive md");

        let res = session
            .done_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("receive completion result");
        assert_eq!(res.exit_code, 0);
        assert!(
            res.markdown_body
                .contains("BIN=/usr/local/bin/bashmenu|SOCK=set|NAME=Ada|ARG=arg1"),
            "unexpected stdout: {}",
            res.markdown_body
        );

        // Also test bashmenu-python if python3 is installed on this host
        if find_executable_in_path("python3").is_some() {
            let py_doc = "\
````bashmenu-python
import os, sys
print(f\"PY:{os.environ['BASHMENU_BIN']}:{os.environ.get('studentName')}:{sys.argv[1]}\")
````
";
            let py_session = spawn_interactive_markdown_with_args(
                MarkdownFrontmatter::default(),
                "py.md".to_string(),
                py_doc.to_string(),
                fake_bin,
                initial_vars,
                vec!["pyarg".to_string()],
            )
            .expect("spawn python interactive md");

            let py_res = py_session
                .done_rx
                .recv_timeout(std::time::Duration::from_secs(5))
                .expect("receive python completion result");
            assert_eq!(py_res.exit_code, 0);
            assert!(
                py_res
                    .markdown_body
                    .contains("PY:/usr/local/bin/bashmenu:Ada:pyarg"),
                "unexpected python stdout: {}",
                py_res.markdown_body
            );
        }
    }
}

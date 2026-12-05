//! External and built-in editor integration for bmpager.

use bashmenu_core::t;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Resolved editor invocation (executable + argument list).
#[derive(Debug, Clone, PartialEq, Eq)]
struct EditorInvocation {
    program: OsString,
    args: Vec<OsString>,
}

/// Returns `true` if `program` refers to the built-in `bashedit` binary.
fn is_bashedit_program(program: &str) -> bool {
    let base = Path::new(program)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(program);
    base.eq_ignore_ascii_case("bashedit") || base.eq_ignore_ascii_case("bashedit.exe")
}

/// Returns `true` if `spec` contains any `pager_editor` template directive.
fn has_editor_placeholder(spec: &str) -> bool {
    spec.contains("{file}")
        || spec.contains("{line_number}")
        || spec.contains("{line}")
        || spec.contains("{dir}")
        || spec.contains("{filename}")
}

/// Splits a command template into argv tokens, honoring single quotes, double
/// quotes, and backslash escapes outside single quotes.
fn split_command_tokens(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut has_token = false;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_single {
            if ch == '\'' {
                in_single = false;
            } else {
                cur.push(ch);
            }
            continue;
        }
        if in_double {
            if ch == '"' {
                in_double = false;
            } else if ch == '\\' {
                if let Some(&next) = chars.peek() {
                    if matches!(next, '"' | '\\' | '$' | '`') {
                        cur.push(chars.next().unwrap_or('\\'));
                    } else {
                        cur.push('\\');
                    }
                } else {
                    cur.push('\\');
                }
            } else {
                cur.push(ch);
            }
            continue;
        }

        match ch {
            '\'' => {
                in_single = true;
                has_token = true;
            }
            '"' => {
                in_double = true;
                has_token = true;
            }
            '\\' => {
                has_token = true;
                if let Some(next) = chars.next() {
                    cur.push(next);
                }
            }
            c if c.is_ascii_whitespace() => {
                if has_token {
                    tokens.push(std::mem::take(&mut cur));
                    has_token = false;
                }
            }
            other => {
                cur.push(other);
                has_token = true;
            }
        }
    }

    if has_token {
        tokens.push(cur);
    }
    tokens
}

/// Substitutes `{file}`, `{line_number}`, `{line}`, `{dir}`, and `{filename}`
/// within a single argv token without invoking a shell.
fn expand_editor_token(token: &str, file_path: &Path, line_no: usize) -> OsString {
    let dir_path = file_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let filename = file_path.file_name().unwrap_or(file_path.as_os_str());

    match token {
        "{file}" => return file_path.as_os_str().to_os_string(),
        "{dir}" => return dir_path.as_os_str().to_os_string(),
        "{filename}" => return filename.to_os_string(),
        "{line_number}" | "{line}" => return OsString::from(line_no.to_string()),
        _ => {}
    }

    let line_str = line_no.to_string();
    let file_str = file_path.to_string_lossy();
    let dir_str = dir_path.to_string_lossy();
    let name_str = filename.to_string_lossy();

    let expanded = token
        .replace("{line_number}", &line_str)
        .replace("{line}", &line_str)
        .replace("{file}", &file_str)
        .replace("{dir}", &dir_str)
        .replace("{filename}", &name_str);
    OsString::from(expanded)
}

/// Builds the executable and argument list for launching an editor command string
/// (either a template using `{file}` / `{line_number}` / `{line}` / `{dir}` /
/// `{filename}`, or a bare command such as `"vim"`, `"nano"`, `"vim -R"`, or
/// `"/usr/local/bin/bashedit"`) at `line_no` on `file_path`.
fn build_editor_invocation(
    editor_spec: &str,
    file_path: &Path,
    line_no: usize,
) -> Option<EditorInvocation> {
    let tokens = split_command_tokens(editor_spec);
    let mut iter = tokens.into_iter();
    let program_raw = iter.next()?;

    if has_editor_placeholder(editor_spec) {
        let mut saw_file = program_raw.contains("{file}");
        let program = expand_editor_token(&program_raw, file_path, line_no);
        let mut args = Vec::new();
        for tok in iter {
            if tok.contains("{file}") {
                saw_file = true;
            }
            args.push(expand_editor_token(&tok, file_path, line_no));
        }
        if !saw_file {
            args.push(file_path.as_os_str().to_os_string());
        }
        return Some(EditorInvocation { program, args });
    }

    let mut args: Vec<OsString> = iter.map(OsString::from).collect();
    if is_bashedit_program(&program_raw) {
        args.push(OsString::from("--line"));
        args.push(OsString::from(line_no.to_string()));
    } else {
        args.push(OsString::from(format!("+{}", line_no)));
    }
    args.push(file_path.as_os_str().to_os_string());
    Some(EditorInvocation {
        program: OsString::from(program_raw),
        args,
    })
}

/// Launches the configured or default text editor positioned at `line_no` on `file_path`.
pub fn open_editor(
    file_path: &Path,
    line_no: usize,
    editor_override: Option<&str>,
) -> anyhow::Result<Option<String>> {
    let mode = resolve_editor_mode(editor_override);
    let mode_trimmed = mode.trim();
    let mode_lower = mode_trimmed.to_ascii_lowercase();

    let mut invocation = if matches!(mode_lower.as_str(), "builtin" | "bm" | "bashedit") {
        let Some(exe_path) = find_bashedit_exe() else {
            return Ok(Some(t!("bmpager.editor_builtin_missing")));
        };
        EditorInvocation {
            program: exe_path.into_os_string(),
            args: vec![
                OsString::from("--line"),
                OsString::from(line_no.to_string()),
                file_path.as_os_str().to_os_string(),
            ],
        }
    } else if matches!(mode_lower.as_str(), "" | "default" | "system" | "auto") {
        let Some(ed) = get_system_editor() else {
            return Ok(Some(t!("bmpager.editor_not_found")));
        };
        match build_editor_invocation(&ed, file_path, line_no) {
            Some(inv) => inv,
            None => return Ok(Some(t!("bmpager.editor_not_found"))),
        }
    } else {
        match build_editor_invocation(mode_trimmed, file_path, line_no) {
            Some(inv) => inv,
            None => return Ok(Some(t!("bmpager.editor_not_found"))),
        }
    };

    // If a template or $EDITOR specified bare `bashedit`, resolve the sibling
    // companion binary so it works even when `~/.local/bin` is not in `$PATH`.
    if invocation.program == OsStr::new("bashedit") {
        if let Some(exe_path) = find_bashedit_exe() {
            invocation.program = exe_path.into_os_string();
        }
    }

    let mut cmd = Command::new(&invocation.program);
    if is_bashedit_program(&invocation.program.to_string_lossy()) {
        bashmenu_core::apply_runtime_mode_args(&mut cmd);
    }
    let status = cmd.args(&invocation.args).status();
    if let Err(e) = status {
        let prog = invocation.program.to_string_lossy();
        let err = e.to_string();
        return Ok(Some(t!(
            "bmpager.editor_launch_error",
            program => prog.as_ref(),
            err => &err
        )));
    }

    Ok(None)
}

/// Determines the configured editor command or mode (`"bashedit"`, `"vim"`,
/// `"nano"`, `"default"`, etc.) from CLI flags, environment variables, and
/// `bashmenu.yml`'s `settings.pager_editor`.
fn resolve_editor_mode(override_mode: Option<&str>) -> String {
    if let Some(m) = override_mode {
        let trimmed = m.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    if let Ok(v) = std::env::var("BMPAGER_EDITOR") {
        if !v.trim().is_empty() {
            return v.trim().to_string();
        }
    }
    if let Ok(v) = std::env::var("PAGER_EDITOR") {
        if !v.trim().is_empty() {
            return v.trim().to_string();
        }
    }

    // Read settings.pager_editor cleanly via bashmenu_core::load_config
    let cfg_path = bashmenu_core::config::resolve_app_path("bashmenu.yml");
    if let Ok(cfg) = bashmenu_core::load_config(&cfg_path) {
        if let Some(ed) = cfg.settings.pager_editor {
            let trimmed = ed.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }

    "default".to_string()
}

/// Locates the `bashedit` executable across companion binary locations and PATH.
fn find_bashedit_exe() -> Option<PathBuf> {
    let companion = bashmenu_core::locate_companion_tool("bashedit");
    if companion.is_file() {
        return Some(companion);
    }
    if let Ok(p) = which::which("bashedit") {
        return Some(p);
    }
    let target = PathBuf::from("target/release/bashedit");
    if target.is_file() {
        return Some(target);
    }
    None
}

/// Discovers system text editor configured via `$VISUAL`, `$EDITOR`, or fallbacks (`nano`, `vim`, `vi`).
fn get_system_editor() -> Option<String> {
    if let Ok(v) = std::env::var("VISUAL") {
        if !v.trim().is_empty() {
            return Some(v.trim().to_string());
        }
    }
    if let Ok(v) = std::env::var("EDITOR") {
        if !v.trim().is_empty() {
            return Some(v.trim().to_string());
        }
    }
    for fallback in &["nano", "vim", "vi"] {
        if which::which(fallback).is_ok() {
            return Some((*fallback).to_string());
        }
    }
    None
}

mod which {
    use std::path::PathBuf;

    /// Searches PATH for the named executable file.
    pub fn which(name: &str) -> Result<PathBuf, ()> {
        let path_var = std::env::var("PATH").map_err(|_| ())?;
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
        Err(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_editor_invocation_bashedit_uses_line_flag() {
        let inv = build_editor_invocation("bashedit", Path::new("README.md"), 42)
            .expect("valid bashedit invocation");
        assert_eq!(inv.program, OsString::from("bashedit"));
        assert_eq!(
            inv.args,
            vec![
                OsString::from("--line"),
                OsString::from("42"),
                OsString::from("README.md"),
            ]
        );
    }

    #[test]
    fn test_build_editor_invocation_vim_and_extra_args() {
        let inv =
            build_editor_invocation("vim", Path::new("README.md"), 15).expect("valid vim inv");
        assert_eq!(inv.program, OsString::from("vim"));
        assert_eq!(
            inv.args,
            vec![OsString::from("+15"), OsString::from("README.md")]
        );

        let inv_args = build_editor_invocation("nvim -R", Path::new("notes.md"), 7)
            .expect("valid nvim -R inv");
        assert_eq!(inv_args.program, OsString::from("nvim"));
        assert_eq!(
            inv_args.args,
            vec![
                OsString::from("-R"),
                OsString::from("+7"),
                OsString::from("notes.md"),
            ]
        );
    }

    #[test]
    fn test_build_editor_invocation_template_directives() {
        let path = Path::new("/tmp/My Notes/test doc (1).md");

        let be = build_editor_invocation("bashedit -l {line_number} {file}", path, 42)
            .expect("bashedit template");
        assert_eq!(be.program, OsString::from("bashedit"));
        assert_eq!(
            be.args,
            vec![
                OsString::from("-l"),
                OsString::from("42"),
                OsString::from("/tmp/My Notes/test doc (1).md"),
            ]
        );

        let vscode = build_editor_invocation("code --wait -g {file}:{line_number}", path, 19)
            .expect("vscode template");
        assert_eq!(vscode.program, OsString::from("code"));
        assert_eq!(
            vscode.args,
            vec![
                OsString::from("--wait"),
                OsString::from("-g"),
                OsString::from("/tmp/My Notes/test doc (1).md:19"),
            ]
        );

        let quoted = build_editor_invocation(
            r#"vim -c "set titlestring={filename}" --cmd "cd {dir}" +{line} {file}"#,
            path,
            8,
        )
        .expect("quoted vim template");
        assert_eq!(quoted.program, OsString::from("vim"));
        assert_eq!(
            quoted.args,
            vec![
                OsString::from("-c"),
                OsString::from("set titlestring=test doc (1).md"),
                OsString::from("--cmd"),
                OsString::from("cd /tmp/My Notes"),
                OsString::from("+8"),
                OsString::from("/tmp/My Notes/test doc (1).md"),
            ]
        );

        // Template specifying {line_number} without {file} still appends the file path
        let implicit_file = build_editor_invocation("nano +{line_number}", path, 3)
            .expect("implicit file template");
        assert_eq!(implicit_file.program, OsString::from("nano"));
        assert_eq!(
            implicit_file.args,
            vec![
                OsString::from("+3"),
                OsString::from("/tmp/My Notes/test doc (1).md"),
            ]
        );
    }
}

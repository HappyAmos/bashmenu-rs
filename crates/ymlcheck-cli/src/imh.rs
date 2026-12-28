//! Interactive Markdown/HTML (`[IMH]`) document validator and polyglot script linter.
//!
//! Validates IMH frontmatter, structural HTML/BBCode balance, page/script/control
//! cross-references, `{var:<name>}` parameter declarations, and embedded
//! `bashmenu-<lang>` / `<script>` code blocks using available system linters.

use bashmenu_core::{
    extract_imh_body_vars, find_button_macro_span, find_checkbox_macro_span, find_input_macro_span,
    find_radio_macro_span, find_run_macro_span, html_attr, is_valid_bash_identifier,
    normalize_var_key, parse_markdown_frontmatter_full, parse_page_directive, slugify_heading,
    tokenize_html, var_name_to_env_key, HtmlToken,
};
use bashmenu_tui::{is_bbcode_tag, parse_color};
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Options controlling `[IMH]` validation and embedded script linting.
#[derive(Debug, Clone, Copy)]
pub struct ImhLintOptions {
    /// Run external syntax/static linters on embedded script blocks (default: `true`).
    pub lint_scripts: bool,
    /// Allow invoking `perl -c` for Perl script blocks (opt-in because `perl -c`
    /// executes `BEGIN` and `use` blocks).
    pub allow_perl_check: bool,
}

impl Default for ImhLintOptions {
    fn default() -> Self {
        Self {
            lint_scripts: true,
            allow_perl_check: false,
        }
    }
}

/// Known top-level keys supported in `[IMH]` YAML frontmatter.
const KNOWN_FRONTMATTER_KEYS: &[&str] = &[
    "title",
    "width",
    "height",
    "interactive",
    "refresh",
    "refresh_action",
    "vars",
];

/// Structural IMH HTML container tags that must be strictly balanced (LIFO).
/// `<form>` is checked separately for open/close balance because IMH allows
/// `<form>` to span across `<col>` / `<fieldset>` boundaries.
const STRICT_CONTAINER_TAGS: &[&str] = &[
    "section", "row", "col", "fieldset", "textarea", "body", "center",
];

/// An extracted executable script block from an IMH file with its source location.
#[derive(Debug, Clone)]
struct ExtractedScript {
    /// Optional block identifier (`id="..."`).
    id: Option<String>,
    /// Normalized lowercase language tag (e.g. `"bash"`, `"python"`).
    language: String,
    /// 1-based line number of the opening fence or `<script>` tag.
    header_line: usize,
    /// 1-based line number where `code` line 1 begins in the source file.
    body_start_line: usize,
    /// Raw script source code.
    code: String,
}

/// A collected cross-reference to a script ID or page ID with its source line.
#[derive(Debug, Clone)]
struct IdRef {
    target: String,
    line: usize,
    context: &'static str,
}

/// Result of a single `[IMH]` validation run.
#[derive(Debug, Default)]
struct ImhReport {
    errors: Vec<String>,
    warnings: Vec<String>,
    skips: Vec<String>,
    scripts_checked: usize,
    pages_found: usize,
}

/// Counter for unique temporary file names during external linter invocations.
static TMP_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Returns `true` if `path` + `content` looks like an Interactive Markdown/HTML
/// (`[IMH]`) document suitable for auto-detection when no explicit mode flag is set.
pub fn is_imh_file(path: &Path, content: &str) -> bool {
    let ext_ok = path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        e.eq_ignore_ascii_case("md")
            || e.eq_ignore_ascii_case("html")
            || e.eq_ignore_ascii_case("htm")
    });
    if !ext_ok {
        return false;
    }

    let stripped = content.strip_prefix('\u{feff}').unwrap_or(content);
    if let Some(first_line) = stripped.lines().next() {
        if first_line.starts_with("#!")
            && first_line.contains("bashmenu")
            && (first_line.contains("--imh")
                || first_line.contains("--imarkdown")
                || first_line.contains("--ihtml"))
        {
            return true;
        }
    }

    let (fm, _) = parse_markdown_frontmatter_full(content);
    fm.interactive
}

/// Validates an Interactive Markdown/HTML (`[IMH]`) file, printing structured
/// diagnostics and returning `true` if no errors were found.
pub fn validate_imh_file(path: &Path, opts: ImhLintOptions) -> bool {
    println!("Validating IMH document {}...", path.display());
    let content = match fs::read_to_string(path) {
        Ok(c) => c,
        Err(e) => {
            println!("  [ERROR] Failed to read file: {}", e);
            return false;
        }
    };

    let report = lint_imh_content(&content, opts);

    for skip in &report.skips {
        println!("  [SKIP] {}", skip);
    }
    for warn in &report.warnings {
        println!("  [WARNING] {}", warn);
    }
    for err in &report.errors {
        println!("  [ERROR] {}", err);
    }

    if report.errors.is_empty() {
        println!(
            "SUCCESS: IMH document is valid ({} page(s), {} script block(s), {} warning(s))!",
            report.pages_found,
            report.scripts_checked,
            report.warnings.len()
        );
        true
    } else {
        println!(
            "FAILED: IMH validation found {} error(s) and {} warning(s).",
            report.errors.len(),
            report.warnings.len()
        );
        false
    }
}

/// Active fenced code block parser state.
struct ActiveFence {
    fence_char: char,
    fence_len: usize,
    open_line: usize,
    imh_script: Option<(String, Option<String>, Vec<String>)>,
}

/// Active `<script>` block parser state.
struct ActiveScript {
    language: String,
    id: Option<String>,
    header_line: usize,
    body_start_line: usize,
    code_lines: Vec<String>,
}

/// Runs native IMH checks and optional polyglot script linting on `content`.
fn lint_imh_content(content: &str, opts: ImhLintOptions) -> ImhReport {
    let mut report = ImhReport::default();
    let stripped = content.strip_prefix('\u{feff}').unwrap_or(content);
    let lines: Vec<&str> = stripped.lines().collect();

    // -------------------------------------------------------------------------
    // 1. Shebang & YAML Frontmatter validation
    // -------------------------------------------------------------------------
    let mut idx = 0usize;
    if idx < lines.len() && lines[idx].starts_with("#!") {
        idx += 1;
    }

    let mut declared_vars: BTreeSet<String> = BTreeSet::new();
    let mut refresh_action_ref: Option<(String, usize)> = None;

    if idx < lines.len() && lines[idx].trim_end() == "---" {
        let fm_open_line = idx + 1;
        let fm_yaml_start = idx + 1; // 0-based index of first YAML line
        let mut fm_close_idx = None;
        for (j, line) in lines.iter().enumerate().skip(fm_yaml_start) {
            if line.trim_end() == "---" {
                fm_close_idx = Some(j);
                break;
            }
        }

        match fm_close_idx {
            None => {
                report.errors.push(format!(
                    "Line {}: Unclosed YAML frontmatter block (missing closing '---').",
                    fm_open_line
                ));
                return report;
            }
            Some(close_idx) => {
                let yaml_block = lines[fm_yaml_start..close_idx].join("\n");
                validate_frontmatter(
                    &yaml_block,
                    fm_open_line,
                    &mut declared_vars,
                    &mut refresh_action_ref,
                    &mut report,
                );
                idx = close_idx + 1;
            }
        }
    }

    // Collect `<body data-*>` declared vars from the body portion.
    let body_text = if idx < lines.len() {
        lines[idx..].join("\n")
    } else {
        String::new()
    };
    for key in extract_imh_body_vars(&body_text).into_keys() {
        declared_vars.insert(key);
    }

    // -------------------------------------------------------------------------
    // 2. Single-pass body scan (fences, <script>, IDs, tags, BBCode, refs)
    // -------------------------------------------------------------------------
    let mut scripts: Vec<ExtractedScript> = Vec::new();
    let mut script_ids: HashMap<String, usize> = HashMap::new();
    let mut page_ids: HashMap<String, usize> = HashMap::new();
    let mut heading_slugs: HashSet<String> = HashSet::new();
    let mut control_ids: HashMap<String, usize> = HashMap::new();
    let mut all_control_ids: BTreeSet<String> = BTreeSet::new();
    let mut script_refs: Vec<IdRef> = Vec::new();
    let mut page_refs: Vec<IdRef> = Vec::new();
    let mut var_refs: Vec<(String, usize)> = Vec::new();

    if let Some((target, line)) = refresh_action_ref {
        script_refs.push(IdRef {
            target,
            line,
            context: "frontmatter 'refresh_action'",
        });
    }

    let mut tag_stack: Vec<(String, usize)> = Vec::new();
    let mut form_stack: Vec<usize> = Vec::new();
    let mut bbcode_stack: Vec<(String, usize)> = Vec::new();
    let mut explicit_pages = 0usize;

    let mut active_fence: Option<ActiveFence> = None;
    let mut active_script: Option<ActiveScript> = None;

    for (line_idx, &line) in lines.iter().enumerate().skip(idx) {
        let line_num = line_idx + 1;

        // --- Inside a fenced code block ---
        if let Some(ref mut fence) = active_fence {
            if is_fence_close(line, fence.fence_char, fence.fence_len) {
                let finished_fence = active_fence.take().unwrap();
                if let Some((lang, id, code_lines)) = finished_fence.imh_script {
                    let code = code_lines.join("\n");
                    record_script(
                        ExtractedScript {
                            id,
                            language: lang,
                            header_line: finished_fence.open_line,
                            body_start_line: finished_fence.open_line + 1,
                            code,
                        },
                        &mut scripts,
                        &mut script_ids,
                        &mut report,
                    );
                }
            } else if let Some((_, _, ref mut code_lines)) = fence.imh_script {
                code_lines.push(line.to_string());
            }
            continue;
        }

        // --- Inside a `<script ...>` block ---
        if let Some(ref mut active) = active_script {
            if let Some(close_pos) = find_ascii_ci(line, "</script>") {
                let before = &line[..close_pos];
                if !before.is_empty() {
                    active.code_lines.push(before.to_string());
                }
                let finished = active_script.take().unwrap();
                let finished_script = ExtractedScript {
                    id: finished.id,
                    language: finished.language,
                    header_line: finished.header_line,
                    body_start_line: finished.body_start_line,
                    code: finished.code_lines.join("\n"),
                };
                record_script(finished_script, &mut scripts, &mut script_ids, &mut report);
            } else {
                active.code_lines.push(line.to_string());
            }
            continue;
        }

        // --- Check for opening fenced code block ---
        if let Some((fchar, flen, info)) = detect_fence_open(line) {
            let imh_spec = parse_bashmenu_fence_info(info);
            active_fence = Some(ActiveFence {
                fence_char: fchar,
                fence_len: flen,
                open_line: line_num,
                imh_script: imh_spec.map(|(lang, id)| (lang, id, Vec::new())),
            });
            continue;
        }

        // --- Check for `<script ...>` tag on this line (ignoring inline `` `<script>` `` prose) ---
        // `mask_inline_code_spans` preserves exact byte offsets, so we locate the
        // `<script` opening on the masked line and slice the tag + body from the
        // unmodified `line` (preserving JS template literals and bash backticks).
        let masked_for_script = mask_inline_code_spans(line);
        if let Some(script_open_pos) = find_script_open_pos(&masked_for_script) {
            let after_lt_raw = &line[script_open_pos..];
            if let Some(gt_rel) = after_lt_raw.find('>') {
                let open_tag = &after_lt_raw[..=gt_rel];
                let (lang, id) = parse_script_open_tag(open_tag);
                let rest = &after_lt_raw[gt_rel + 1..];
                if let Some(close_rel) = find_ascii_ci(rest, "</script>") {
                    let inline_code = &rest[..close_rel];
                    record_script(
                        ExtractedScript {
                            id,
                            language: lang,
                            header_line: line_num,
                            body_start_line: line_num,
                            code: inline_code.to_string(),
                        },
                        &mut scripts,
                        &mut script_ids,
                        &mut report,
                    );
                } else {
                    let mut code_lines = Vec::new();
                    let body_start = if rest.trim().is_empty() {
                        line_num + 1
                    } else {
                        code_lines.push(rest.to_string());
                        line_num
                    };
                    active_script = Some(ActiveScript {
                        language: lang,
                        id,
                        header_line: line_num,
                        body_start_line: body_start,
                        code_lines,
                    });
                }
                continue;
            }
        }

        // --- Markdown heading slug collection (for `<a href="#heading">` validation) ---
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') {
            let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
            if (1..=6).contains(&hashes)
                && trimmed.as_bytes().get(hashes).is_some_and(|&b| b == b' ')
            {
                let heading_text = trimmed[hashes..].trim().trim_end_matches('#').trim();
                let slug = slugify_heading(heading_text);
                if !slug.is_empty() {
                    heading_slugs.insert(slug);
                }
            }
        }

        // --- `{page:...}` directive ---
        if let Some(meta) = parse_page_directive(line) {
            explicit_pages += 1;
            if let Some(pid) = meta.id {
                if let Some(&prev) = page_ids.get(&pid) {
                    report.errors.push(format!(
                        "Line {}: Duplicate page/section ID '{}' (first defined at line {}).",
                        line_num, pid, prev
                    ));
                } else {
                    page_ids.insert(pid, line_num);
                }
            }
        }

        // --- `{run:...}`, `{button:...}`, `{input:...}`, `{radio:...}`, `{checkbox:...}` ---
        scan_line_macros(
            line,
            line_num,
            &mut control_ids,
            &mut all_control_ids,
            &mut script_refs,
            &mut page_refs,
            &mut report,
        );

        // --- `{var:<name>}` references (outside inline code spans and `{{var:...}}`) ---
        scan_line_var_refs(line, line_num, &mut var_refs);

        // --- HTML tag balance, `<section>`, `<form>`, `<button>`, `<a href>`, `<input>` ---
        scan_line_html_tokens(
            line,
            line_num,
            &mut tag_stack,
            &mut form_stack,
            &mut explicit_pages,
            &mut page_ids,
            &mut control_ids,
            &mut all_control_ids,
            &mut script_refs,
            &mut page_refs,
            &mut report,
        );

        // --- BBCode tag balance (outside inline code spans) ---
        scan_line_bbcode(line, line_num, &mut bbcode_stack, &mut report);
    }

    // -------------------------------------------------------------------------
    // 3. EOF unclosed-block checks
    // -------------------------------------------------------------------------
    if let Some(fence) = active_fence {
        report.errors.push(format!(
            "Line {}: Unclosed fenced code block (missing closing fence before EOF).",
            fence.open_line
        ));
    }
    if let Some(active) = active_script {
        report.errors.push(format!(
            "Line {}: Unclosed '<script>' block (missing '</script>' before EOF).",
            active.header_line
        ));
    }
    for (tag, open_line) in tag_stack.into_iter().rev() {
        report.errors.push(format!(
            "Line {}: Unclosed '<{}>' tag (missing '</{}>' before EOF).",
            open_line, tag, tag
        ));
    }
    for open_line in form_stack.into_iter().rev() {
        report.errors.push(format!(
            "Line {}: Unclosed '<form>' tag (missing '</form>' before EOF).",
            open_line
        ));
    }
    for (tag, open_line) in bbcode_stack.into_iter().rev() {
        report.errors.push(format!(
            "Line {}: Unclosed BBCode '[{}]' tag (missing '[/{}]' before EOF).",
            open_line, tag, tag
        ));
    }

    report.pages_found = explicit_pages.max(usize::from(!body_text.trim().is_empty()));

    // -------------------------------------------------------------------------
    // 4. Cross-reference & `{var:<name>}` checks
    // -------------------------------------------------------------------------
    for r in &script_refs {
        if !script_ids.contains_key(&r.target) {
            report.errors.push(format!(
                "Line {}: {} references undefined script block '{}'.",
                r.line, r.context, r.target
            ));
        }
    }

    for r in &page_refs {
        if !page_ids.contains_key(&r.target) && !heading_slugs.contains(&r.target) {
            report.errors.push(format!(
                "Line {}: {} references undefined page/section '{}'.",
                r.line, r.context, r.target
            ));
        }
    }

    for (raw_name, line_num) in var_refs {
        let norm = normalize_var_key(&raw_name);
        if !norm.is_empty() && !declared_vars.contains(&norm) {
            report.warnings.push(format!(
                "Line {}: Undeclared parameter '{{var:{}}}' (add '{}' to frontmatter 'vars:' or '<body data-{}=\"...\">').",
                line_num, raw_name, norm, norm
            ));
        }
    }

    // -------------------------------------------------------------------------
    // 5. Polyglot script linting
    // -------------------------------------------------------------------------
    report.scripts_checked = scripts.len();
    if opts.lint_scripts {
        let mut env_vars_for_shellcheck: BTreeSet<String> = all_control_ids;
        for var_key in &declared_vars {
            if let Some(env_key) = var_name_to_env_key(var_key) {
                env_vars_for_shellcheck.insert(env_key);
            }
        }
        for script in &scripts {
            if script.code.trim().is_empty() {
                continue;
            }
            lint_script_block(script, &env_vars_for_shellcheck, opts, &mut report);
        }
    }

    report
}

/// Validates the YAML frontmatter block and populates `declared_vars` and
/// optional `refresh_action_ref`.
fn validate_frontmatter(
    yaml_block: &str,
    fm_open_line: usize,
    declared_vars: &mut BTreeSet<String>,
    refresh_action_ref: &mut Option<(String, usize)>,
    report: &mut ImhReport,
) {
    if yaml_block.trim().is_empty() {
        return;
    }

    let parsed = match serde_saphyr::from_str::<serde_json::Value>(yaml_block) {
        Ok(v) => v,
        Err(e) => {
            report.errors.push(format!(
                "Line {}: Invalid YAML frontmatter: {}",
                fm_open_line, e
            ));
            return;
        }
    };

    let Some(map) = parsed.as_object() else {
        if !parsed.is_null() {
            report.errors.push(format!(
                "Line {}: YAML frontmatter must be a key/value mapping.",
                fm_open_line
            ));
        }
        return;
    };

    for (key, val) in map {
        if !KNOWN_FRONTMATTER_KEYS.contains(&key.as_str()) {
            report.warnings.push(format!(
                "Line {}: Unknown frontmatter key '{}'.",
                fm_open_line, key
            ));
            continue;
        }

        match key.as_str() {
            "title" => {
                if let Some(s) = val.as_str() {
                    if !s.trim().is_empty() {
                        declared_vars.insert("title".to_string());
                    }
                } else if !val.is_null() {
                    report.errors.push(format!(
                        "Line {}: Frontmatter 'title' must be a string.",
                        fm_open_line
                    ));
                }
            }
            "interactive" => {
                if val.is_boolean() {
                    declared_vars.insert("interactive".to_string());
                } else {
                    report.errors.push(format!(
                        "Line {}: Frontmatter 'interactive' must be a boolean (true/false).",
                        fm_open_line
                    ));
                }
            }
            "width" | "height" => {
                if is_valid_percent_value(val) {
                    declared_vars.insert(key.clone());
                } else {
                    report.errors.push(format!(
                        "Line {}: Frontmatter '{}' must be a percentage between 1 and 100 (e.g. 85 or \"85%\").",
                        fm_open_line, key
                    ));
                }
            }
            "refresh" => {
                if is_valid_refresh_value(val) {
                    declared_vars.insert("refresh".to_string());
                } else {
                    report.errors.push(format!(
                        "Line {}: Frontmatter 'refresh' must be a positive integer in seconds >= 1 (e.g. 5 or \"5s\").",
                        fm_open_line
                    ));
                }
            }
            "refresh_action" => match val.as_str() {
                Some(s) if !s.trim().trim_start_matches('#').is_empty() => {
                    let target = s.trim().trim_start_matches('#').to_string();
                    *refresh_action_ref = Some((target, fm_open_line));
                    declared_vars.insert("refresh_action".to_string());
                }
                _ => {
                    report.errors.push(format!(
                        "Line {}: Frontmatter 'refresh_action' must be a non-empty script block ID string.",
                        fm_open_line
                    ));
                }
            },
            "vars" => match val.as_object() {
                Some(vars_map) => {
                    for (vk, vv) in vars_map {
                        let norm = normalize_var_key(vk);
                        if norm.is_empty() {
                            report.errors.push(format!(
                                "Line {}: Frontmatter 'vars' contains an empty parameter name.",
                                fm_open_line
                            ));
                            continue;
                        }
                        if vv.is_array() || vv.is_object() {
                            report.errors.push(format!(
                                "Line {}: Frontmatter 'vars.{}' must be a scalar value (string, number, or boolean).",
                                fm_open_line, vk
                            ));
                        } else {
                            declared_vars.insert(norm);
                        }
                    }
                }
                None if val.is_null() => {}
                None => {
                    report.errors.push(format!(
                        "Line {}: Frontmatter 'vars' must be a key/value mapping of scalars.",
                        fm_open_line
                    ));
                }
            },
            _ => {}
        }
    }
}

fn is_valid_percent_value(val: &serde_json::Value) -> bool {
    if let Some(n) = val.as_u64() {
        return (1..=100).contains(&n);
    }
    if let Some(n) = val.as_i64() {
        return (1..=100).contains(&n);
    }
    if let Some(s) = val.as_str() {
        let cleaned = s.trim().trim_end_matches('%').trim();
        if let Ok(n) = cleaned.parse::<u64>() {
            return (1..=100).contains(&n);
        }
    }
    false
}

fn is_valid_refresh_value(val: &serde_json::Value) -> bool {
    if let Some(n) = val.as_u64() {
        return n >= 1;
    }
    if let Some(n) = val.as_i64() {
        return n >= 1;
    }
    if let Some(s) = val.as_str() {
        let trimmed = s.trim();
        let cleaned = trimmed
            .strip_suffix('s')
            .or_else(|| trimmed.strip_suffix('S'))
            .unwrap_or(trimmed)
            .trim();
        if let Ok(n) = cleaned.parse::<u64>() {
            return n >= 1;
        }
    }
    false
}

/// Records an extracted script block, checking for empty code and duplicate IDs.
fn record_script(
    script: ExtractedScript,
    scripts: &mut Vec<ExtractedScript>,
    script_ids: &mut HashMap<String, usize>,
    report: &mut ImhReport,
) {
    if script.code.trim().is_empty() {
        report.warnings.push(format!(
            "Line {}: Empty '{}' script block{}.",
            script.header_line,
            script.language,
            script
                .id
                .as_deref()
                .map(|id| format!(" (id='{}')", id))
                .unwrap_or_default()
        ));
    }

    if let Some(ref id) = script.id {
        if let Some(&prev) = script_ids.get(id) {
            report.errors.push(format!(
                "Line {}: Duplicate script ID '{}' (first defined at line {}).",
                script.header_line, id, prev
            ));
        } else {
            script_ids.insert(id.clone(), script.header_line);
        }
    }

    scripts.push(script);
}

/// CommonMark §4.5 opening fence detector (up to 3 leading spaces, 3+ `` ` `` or `~`).
fn detect_fence_open(line: &str) -> Option<(char, usize, &str)> {
    let leading_spaces = line.bytes().take_while(|&b| b == b' ').count();
    if leading_spaces > 3 {
        return None;
    }
    let rest = &line[leading_spaces..];
    let first = rest.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let len = rest.bytes().take_while(|&b| b == first as u8).count();
    if len < 3 {
        return None;
    }
    let info = rest[len..].trim();
    if first == '`' && info.contains('`') {
        return None;
    }
    Some((first, len, info))
}

/// CommonMark §4.5 closing fence detector.
fn is_fence_close(line: &str, fence_char: char, min_len: usize) -> bool {
    let leading_spaces = line.bytes().take_while(|&b| b == b' ').count();
    if leading_spaces > 3 {
        return false;
    }
    let rest = &line[leading_spaces..];
    let len = rest.bytes().take_while(|&b| b == fence_char as u8).count();
    len >= min_len && rest[len..].trim().is_empty()
}

/// Parses a `bashmenu-<lang>` fence info string (with optional `: id="..."`).
fn parse_bashmenu_fence_info(info: &str) -> Option<(String, Option<String>)> {
    let lower = info.to_ascii_lowercase();
    let rest_raw = if lower.starts_with("bashmenu-") {
        &info["bashmenu-".len()..]
    } else {
        return None;
    };

    if let Some(colon) = rest_raw.find(':') {
        let lang = rest_raw[..colon].trim().to_ascii_lowercase();
        let meta = rest_raw[colon + 1..].trim();
        let id = extract_quoted_id(meta);
        if lang.is_empty() {
            return None;
        }
        Some((lang, id))
    } else {
        let lang = rest_raw
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if lang.is_empty() {
            return None;
        }
        Some((lang, None))
    }
}

fn extract_quoted_id(meta: &str) -> Option<String> {
    let lower = meta.to_ascii_lowercase();
    let idx = lower.find("id=")?;
    let after = meta[idx + 3..].trim_start();
    if let Some(q) = after.chars().next() {
        if q == '"' || q == '\'' {
            let inner = &after[1..];
            let end = inner.find(q)?;
            let id = inner[..end].trim();
            return (!id.is_empty()).then(|| id.to_string());
        }
    }
    let token = after
        .split(|c: char| c.is_whitespace() || c == ':' || c == ';')
        .next()
        .unwrap_or("")
        .trim();
    (!token.is_empty()).then(|| token.to_string())
}

fn find_ascii_ci(haystack: &str, needle_lower: &str) -> Option<usize> {
    haystack.to_ascii_lowercase().find(needle_lower)
}

fn find_script_open_pos(line: &str) -> Option<usize> {
    let lower = line.to_ascii_lowercase();
    let mut search_from = 0;
    while let Some(rel) = lower[search_from..].find("<script") {
        let pos = search_from + rel;
        let next = lower.as_bytes().get(pos + 7).copied();
        if matches!(next, Some(b'>') | Some(b' ') | Some(b'\t') | Some(b'/')) {
            return Some(pos);
        }
        search_from = pos + 7;
    }
    None
}

fn parse_script_open_tag(open_tag: &str) -> (String, Option<String>) {
    let attrs = tokenize_html(open_tag)
        .into_iter()
        .find_map(|tok| match tok {
            HtmlToken::StartTag { name, attrs, .. } if name == "script" => Some(attrs),
            _ => None,
        })
        .unwrap_or_default();

    let id = html_attr(&attrs, "id")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let raw_lang = html_attr(&attrs, "lang")
        .or_else(|| html_attr(&attrs, "language"))
        .or_else(|| html_attr(&attrs, "type"))
        .unwrap_or("bash");

    let mut lang = raw_lang.trim().to_ascii_lowercase();
    for prefix in ["text/x-", "text/", "application/x-", "application/"] {
        if let Some(stripped) = lang.strip_prefix(prefix) {
            lang = stripped.to_string();
            break;
        }
    }
    if lang.is_empty() {
        lang = "bash".to_string();
    }
    (lang, id)
}

/// Scans a single non-code line for `{run:...}`, `{button:...}`, `{input:...}`,
/// `{radio:...}`, and `{checkbox:...}` macros.
fn scan_line_macros(
    line: &str,
    line_num: usize,
    control_ids: &mut HashMap<String, usize>,
    all_control_ids: &mut BTreeSet<String>,
    script_refs: &mut Vec<IdRef>,
    page_refs: &mut Vec<IdRef>,
    report: &mut ImhReport,
) {
    // `{run:...}`
    let mut rest = line;
    while let Some((_, end, id, _)) = find_run_macro_span(rest) {
        script_refs.push(IdRef {
            target: id,
            line: line_num,
            context: "'{run:...}' directive",
        });
        rest = &rest[end..];
    }

    // `{button:...}`
    let mut rest = line;
    while let Some((_, end, spec)) = find_button_macro_span(rest) {
        if let Some(action) = spec.action {
            let target = action.trim().trim_start_matches('#').to_string();
            if !target.is_empty() {
                script_refs.push(IdRef {
                    target,
                    line: line_num,
                    context: "'{button: action=...}'",
                });
            }
        }
        if let Some(page) = spec.page {
            let target = page.trim().trim_start_matches('#').to_string();
            if !target.is_empty() {
                page_refs.push(IdRef {
                    target,
                    line: line_num,
                    context: "'{button: page=...}'",
                });
            }
        }
        rest = &rest[end..];
    }

    // `{input:...}`
    let mut rest = line;
    while let Some((_, end, spec)) = find_input_macro_span(rest) {
        if !spec.id.is_empty() {
            record_control_id(
                &spec.id,
                line_num,
                false,
                control_ids,
                all_control_ids,
                report,
            );
        }
        rest = &rest[end..];
    }

    // `{radio:...}`
    let mut rest = line;
    while let Some((_, end, spec)) = find_radio_macro_span(rest) {
        if !spec.id.is_empty() {
            record_control_id(
                &spec.id,
                line_num,
                false,
                control_ids,
                all_control_ids,
                report,
            );
        }
        rest = &rest[end..];
    }

    // `{checkbox:...}`
    let mut rest = line;
    while let Some((_, end, spec)) = find_checkbox_macro_span(rest) {
        if !spec.id.is_empty() {
            record_control_id(
                &spec.id,
                line_num,
                false,
                control_ids,
                all_control_ids,
                report,
            );
        }
        rest = &rest[end..];
    }
}

fn record_control_id(
    id: &str,
    line_num: usize,
    allow_shared: bool,
    control_ids: &mut HashMap<String, usize>,
    all_control_ids: &mut BTreeSet<String>,
    report: &mut ImhReport,
) {
    if is_valid_bash_identifier(id) {
        all_control_ids.insert(id.to_string());
    }
    if allow_shared {
        control_ids.entry(id.to_string()).or_insert(line_num);
        return;
    }
    if let Some(&prev) = control_ids.get(id) {
        report.errors.push(format!(
            "Line {}: Duplicate form control ID '{}' (first defined at line {}).",
            line_num, id, prev
        ));
    } else {
        control_ids.insert(id.to_string(), line_num);
    }
}

/// Scans a single non-code line for `{var:<name>}` references, skipping inline
/// `` `...` `` / `` ``...`` `` code spans and `{{var:...}}` escaped braces.
fn scan_line_var_refs(line: &str, line_num: usize, var_refs: &mut Vec<(String, usize)>) {
    let masked = mask_inline_code_spans(line);
    let bytes = masked.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        // Skip `{{` escaped brace pairs
        if bytes[i] == b'{' && i + 1 < len && bytes[i + 1] == b'{' {
            i += 2;
            continue;
        }

        if bytes[i] == b'{' && masked[i..].starts_with("{var:") {
            let start = i + 5;
            if let Some(close_rel) = masked[start..].find('}') {
                let raw_name = masked[start..start + close_rel].trim();
                if !raw_name.is_empty() && !raw_name.contains('{') {
                    var_refs.push((raw_name.to_string(), line_num));
                }
                i = start + close_rel + 1;
                continue;
            }
        }
        i += 1;
    }
}

/// Replaces closed inline backtick code spans (`` `...` ``, `` ``...`` ``, etc.)
/// with an **exact byte-length-preserving** run of ASCII `' '` characters so:
/// 1. HTML/BBCode/`{var:...}` scanners do not false-positive on code prose, and
/// 2. Byte offsets computed on the masked string index identically into `line`.
fn mask_inline_code_spans(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '`' {
            let mut ticks = 1usize;
            while chars.peek() == Some(&'`') {
                chars.next();
                ticks += 1;
            }
            let mut buf = String::new();
            let mut closed = false;
            while let Some(nc) = chars.next() {
                if nc == '`' {
                    let mut run = 1usize;
                    while chars.peek() == Some(&'`') {
                        chars.next();
                        run += 1;
                    }
                    if run == ticks {
                        closed = true;
                        break;
                    }
                    for _ in 0..run {
                        buf.push('`');
                    }
                } else {
                    buf.push(nc);
                }
            }
            if closed {
                // Preserve exact byte length (opening ticks + inner bytes + closing ticks).
                let total_bytes = ticks + buf.len() + ticks;
                for _ in 0..total_bytes {
                    out.push(' ');
                }
            } else {
                // Unclosed backtick — emit original text untouched.
                for _ in 0..ticks {
                    out.push('`');
                }
                out.push_str(&buf);
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Scans HTML tokens on a single non-code line for structural balance,
/// `<section>`/`<form>`/`<button>`/`<a href>`/`<input>` semantics, and the
/// `<a href="#...">` inside `<center>` trap.
#[allow(clippy::too_many_arguments)]
fn scan_line_html_tokens(
    line: &str,
    line_num: usize,
    tag_stack: &mut Vec<(String, usize)>,
    form_stack: &mut Vec<usize>,
    explicit_pages: &mut usize,
    page_ids: &mut HashMap<String, usize>,
    control_ids: &mut HashMap<String, usize>,
    all_control_ids: &mut BTreeSet<String>,
    script_refs: &mut Vec<IdRef>,
    page_refs: &mut Vec<IdRef>,
    report: &mut ImhReport,
) {
    let masked = mask_inline_code_spans(line);
    for token in tokenize_html(&masked) {
        match token {
            HtmlToken::StartTag {
                name,
                attrs,
                self_closing,
            } => {
                // Section / page IDs
                if name == "section" {
                    *explicit_pages += 1;
                    if let Some(id) = html_attr(&attrs, "id") {
                        let id = id.trim().to_string();
                        if !id.is_empty() {
                            if let Some(&prev) = page_ids.get(&id) {
                                report.errors.push(format!(
                                    "Line {}: Duplicate page/section ID '{}' (first defined at line {}).",
                                    line_num, id, prev
                                ));
                            } else {
                                page_ids.insert(id, line_num);
                            }
                        }
                    }
                }

                // `<form action="#...">`
                if name == "form" {
                    if let Some(action) = html_attr(&attrs, "action") {
                        let target = action.trim().trim_start_matches('#').to_string();
                        if !target.is_empty() {
                            script_refs.push(IdRef {
                                target,
                                line: line_num,
                                context: "'<form action=...>'",
                            });
                        }
                    }
                    if !self_closing {
                        form_stack.push(line_num);
                    }
                }

                // `<button action="#...">`
                if name == "button" {
                    if let Some(action) = html_attr(&attrs, "action") {
                        let target = action.trim().trim_start_matches('#').to_string();
                        if !target.is_empty() {
                            script_refs.push(IdRef {
                                target,
                                line: line_num,
                                context: "'<button action=...>'",
                            });
                        }
                    }
                }

                // `<a href="#...">`
                if name == "a" {
                    if let Some(href) = html_attr(&attrs, "href") {
                        let trimmed = href.trim();
                        if let Some(target) = trimmed.strip_prefix('#') {
                            if !target.is_empty() {
                                if tag_stack.iter().any(|(t, _)| t == "center") {
                                    report.warnings.push(format!(
                                        "Line {}: Internal anchor '<a href=\"#{}\">' is nested inside '<center>', which can prevent clickable link registration; place the anchor outside '<center>' or use align=\"center\".",
                                        line_num, target
                                    ));
                                }
                                page_refs.push(IdRef {
                                    target: target.to_string(),
                                    line: line_num,
                                    context: "'<a href=\"#...\">'",
                                });
                            }
                        }
                    }
                }

                // HTML form controls: `<input>`, `<textarea>`, `<select>`
                if name == "input" || name == "textarea" || name == "select" {
                    let input_type = html_attr(&attrs, "type")
                        .unwrap_or_default()
                        .to_ascii_lowercase();
                    if input_type != "submit" && input_type != "button" && input_type != "reset" {
                        let allow_shared = name == "input" && input_type == "radio";
                        if let Some(cid) =
                            html_attr(&attrs, "id").or_else(|| html_attr(&attrs, "name"))
                        {
                            let cid = cid.trim();
                            if !cid.is_empty() {
                                record_control_id(
                                    cid,
                                    line_num,
                                    allow_shared,
                                    control_ids,
                                    all_control_ids,
                                    report,
                                );
                            }
                        }
                    }
                }

                // Structural container stack push (`<col>` is an HTML5 void tag in
                // `tokenize_html`, but in IMH `<col>...</col>` is always a paired container).
                let is_paired = !self_closing || name == "col";
                if is_paired && STRICT_CONTAINER_TAGS.contains(&name.as_str()) {
                    tag_stack.push((name, line_num));
                }
            }
            HtmlToken::EndTag { name } => {
                if name == "form" {
                    if form_stack.pop().is_none() {
                        report.errors.push(format!(
                            "Line {}: Unexpected closing '</form>' with no matching '<form>'.",
                            line_num
                        ));
                    }
                    continue;
                }

                if STRICT_CONTAINER_TAGS.contains(&name.as_str()) {
                    match tag_stack.last() {
                        Some((top, _)) if top == &name => {
                            tag_stack.pop();
                        }
                        Some((top, top_line)) => {
                            report.errors.push(format!(
                                "Line {}: Mismatched closing '</{}>' (expected '</{}>' opened at line {}).",
                                line_num, name, top, top_line
                            ));
                            if let Some(pos) = tag_stack.iter().rposition(|(t, _)| t == &name) {
                                tag_stack.truncate(pos);
                            }
                        }
                        None => {
                            report.errors.push(format!(
                                "Line {}: Unexpected closing '</{}>' with no matching opening tag.",
                                line_num, name
                            ));
                        }
                    }
                }
            }
            HtmlToken::Text(_) | HtmlToken::Comment(_) => {}
        }
    }
}

/// Canonicalizes a BBCode tag name for stack matching (e.g. `b` -> `bold`).
fn canonical_bbcode_name(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    match lower.as_str() {
        "b" | "bold" => "bold".to_string(),
        "i" | "italic" => "italic".to_string(),
        "u" | "underline" => "underline".to_string(),
        "s" | "strike" => "strike".to_string(),
        "reverse" | "reversed" | "invert" => "reverse".to_string(),
        "fg" | "color" => "color".to_string(),
        "bg" | "on" => "on".to_string(),
        _ => lower,
    }
}

/// Scans a single non-code line for BashMenu BBCode tag balance using the
/// canonical `bashmenu_tui::is_bbcode_tag` classifier, supporting universal
/// `[/]` reset, `[/on]`/`[/color]`/`[/fg]`/`[/bg]`, and ignoring Markdown URL
/// links, escaped `\[`, and inline backtick code spans.
fn scan_line_bbcode(
    line: &str,
    line_num: usize,
    bbcode_stack: &mut Vec<(String, usize)>,
    report: &mut ImhReport,
) {
    let masked = mask_inline_code_spans(line);
    let bytes = masked.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        if bytes[i] == b'\\' && i + 1 < len && bytes[i + 1] == b'[' {
            i += 2;
            continue;
        }
        if bytes[i] != b'[' {
            i += 1;
            continue;
        }

        let Some(close_rel) = masked[i + 1..].find(']') else {
            break;
        };
        let close_idx = i + 1 + close_rel;

        // Ignore Markdown links `[text](url)` when the parenthesized target looks
        // like a URL/anchor (so `[dim]({user-mode})[/dim]` is still parsed as BBCode).
        if bytes.get(close_idx + 1) == Some(&b'(') {
            let after_paren = &masked[close_idx + 2..];
            let looks_like_link = after_paren.starts_with("http://")
                || after_paren.starts_with("https://")
                || after_paren.starts_with("mailto:")
                || after_paren.starts_with('#')
                || after_paren.starts_with('/')
                || after_paren.starts_with("./")
                || after_paren.starts_with("../");
            if looks_like_link {
                i = close_idx + 1;
                continue;
            }
        }

        let inner = masked[i + 1..close_idx].trim();
        if !is_bbcode_tag(inner) {
            i = close_idx + 1;
            continue;
        }

        if inner == "/" {
            // Universal BBCode reset `[/]` closes all currently open formatting tags.
            bbcode_stack.clear();
        } else if let Some(closing) = inner.strip_prefix('/') {
            let tag = canonical_bbcode_name(closing);
            let matches_top = |top: &str| {
                top == tag
                    || (tag == "color" && parse_color(top).is_some())
                    || (tag == "on" && top == "on")
            };
            match bbcode_stack.last() {
                Some((top, _)) if matches_top(top) => {
                    bbcode_stack.pop();
                }
                Some((top, top_line)) => {
                    report.errors.push(format!(
                        "Line {}: Mismatched BBCode '[/{}]' (expected '[/{}]' opened at line {}).",
                        line_num,
                        closing.trim(),
                        top,
                        top_line
                    ));
                    if let Some(pos) = bbcode_stack.iter().rposition(|(t, _)| matches_top(t)) {
                        bbcode_stack.truncate(pos);
                    }
                }
                None => {
                    report.errors.push(format!(
                        "Line {}: Unexpected closing BBCode '[/{}]' with no matching opening tag.",
                        line_num,
                        closing.trim()
                    ));
                }
            }
        } else {
            let lower = inner.to_ascii_lowercase();
            // `[reset]` and `[default]` reset style in-place without requiring a close tag.
            if lower == "reset" || lower == "default" {
                i = close_idx + 1;
                continue;
            }
            let pushed = if lower.starts_with("on ") || lower.starts_with("bg=") {
                "on".to_string()
            } else if lower.starts_with("color=") || lower.starts_with("fg=") {
                "color".to_string()
            } else {
                canonical_bbcode_name(&lower)
            };
            bbcode_stack.push((pushed, line_num));
        }

        i = close_idx + 1;
    }
}

// =============================================================================
// Polyglot Script Linting
// =============================================================================

/// Dispatches an extracted script block to the appropriate language linter(s).
fn lint_script_block(
    script: &ExtractedScript,
    declared_shell_vars: &BTreeSet<String>,
    opts: ImhLintOptions,
    report: &mut ImhReport,
) {
    let label = script
        .id
        .as_deref()
        .map(|id| format!("script '{}'", id))
        .unwrap_or_else(|| format!("anonymous {} script", script.language));

    match script.language.as_str() {
        "bash" | "sh" | "shell" | "dash" | "ksh" | "zsh" => {
            lint_shell_script(script, &label, declared_shell_vars, report);
        }
        "python" | "python3" | "py" => {
            lint_python_script(script, &label, report);
        }
        "node" | "js" | "javascript" | "mjs" | "cjs" => {
            lint_node_script(script, &label, report);
        }
        "php" => {
            lint_php_script(script, &label, report);
        }
        "lua" => {
            lint_lua_script(script, &label, report);
        }
        "ruby" | "rb" => {
            lint_ruby_script(script, &label, report);
        }
        "fish" => {
            lint_fish_script(script, &label, report);
        }
        "perl" | "pl" => {
            lint_perl_script(script, &label, opts.allow_perl_check, report);
        }
        other => {
            report.skips.push(format!(
                "Line {}: No external linter configured for '{}' ({}).",
                script.header_line, other, label
            ));
        }
    }
}

/// Runs `<shell> -n` and optional `shellcheck -s <dialect> -f json -` with a
/// virtual preamble declaring BashMenu runtime & form variables.
fn lint_shell_script(
    script: &ExtractedScript,
    label: &str,
    declared_shell_vars: &BTreeSet<String>,
    report: &mut ImhReport,
) {
    let shell_bin = match script.language.as_str() {
        "sh" => "sh",
        "dash" => "dash",
        "ksh" => "ksh",
        "zsh" => "zsh",
        _ => "bash",
    };

    match run_tool_with_stdin(shell_bin, &["-n"], &script.code) {
        ToolRun::NotFound => {
            report.skips.push(format!(
                "Line {}: '{}' not found in PATH; skipping syntax check for {}.",
                script.header_line, shell_bin, label
            ));
        }
        ToolRun::Ran {
            success: false,
            stderr,
            stdout,
        } => {
            let combined = if !stderr.trim().is_empty() {
                stderr
            } else {
                stdout
            };
            for raw_line in combined.lines().filter(|l| !l.trim().is_empty()) {
                let remapped =
                    remap_first_line_number(raw_line, "line ", script.body_start_line, 0);
                report
                    .errors
                    .push(format!("[{} -n] ({}): {}", shell_bin, label, remapped));
            }
        }
        ToolRun::Ran { success: true, .. } => {}
    }

    // Optional shellcheck static analysis (skip zsh because shellcheck has no zsh dialect)
    if script.language == "zsh" {
        report.skips.push(format!(
            "Line {}: 'shellcheck' does not support zsh dialect; skipping static analysis for {}.",
            script.header_line, label
        ));
        return;
    }

    let sc_dialect = match script.language.as_str() {
        "sh" => "sh",
        "dash" => "dash",
        "ksh" => "ksh",
        _ => "bash",
    };

    let mut preamble = String::new();
    preamble.push_str(&format!("# shellcheck shell={}\n", sc_dialect));
    preamble.push_str("# shellcheck disable=SC2034\n");
    let builtin_vars = [
        "BASHMENU_BIN",
        "BASHMENU_IPC_SOCK",
        "BASHMENU_FORM_JSON",
        "BASHMENU_VARS_JSON",
        "BASHMENU_LOCAL_DIR",
        "BASHMENU_REPO_DIR",
    ];
    for var in builtin_vars {
        preamble.push_str(&format!("{}=\"\"\n", var));
    }
    for var in declared_shell_vars {
        if is_valid_bash_identifier(var) && !builtin_vars.contains(&var.as_str()) {
            preamble.push_str(&format!("{}=\"\"\n", var));
        }
    }
    let preamble_lines = preamble.lines().count();

    // Strip leading shebang from script.code when prepending our virtual preamble
    // so shellcheck does not complain about SC1128 (shebang not on line 1).
    let (sc_body, stripped_shebang_lines) = if script.code.starts_with("#!") {
        if let Some(nl) = script.code.find('\n') {
            (&script.code[nl + 1..], 1usize)
        } else {
            ("", 1usize)
        }
    } else {
        (script.code.as_str(), 0usize)
    };

    let mut payload = preamble;
    payload.push_str(sc_body);

    match run_tool_with_stdin(
        "shellcheck",
        &["-s", sc_dialect, "-f", "json", "-"],
        &payload,
    ) {
        ToolRun::NotFound => {
            report.skips.push(format!(
                "Line {}: 'shellcheck' not found in PATH; skipping static analysis for {}.",
                script.header_line, label
            ));
        }
        ToolRun::Ran { stdout, .. } => {
            if let Ok(items) = serde_json::from_str::<Vec<serde_json::Value>>(&stdout) {
                for item in items {
                    let sc_line = item.get("line").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                    if sc_line <= preamble_lines {
                        continue;
                    }
                    let src_line = script.body_start_line
                        + stripped_shebang_lines
                        + (sc_line - preamble_lines)
                        - 1;
                    let level = item
                        .get("level")
                        .and_then(|v| v.as_str())
                        .unwrap_or("warning");
                    let code = item.get("code").and_then(|v| v.as_u64()).unwrap_or(0);
                    let msg = item
                        .get("message")
                        .and_then(|v| v.as_str())
                        .unwrap_or("shellcheck finding");
                    let formatted = format!(
                        "Line {}: [shellcheck SC{}] ({}): {}",
                        src_line, code, label, msg
                    );
                    if level == "error" {
                        report.errors.push(formatted);
                    } else {
                        report.warnings.push(formatted);
                    }
                }
            }
        }
    }
}

/// Runs pure AST syntax checking via `python3 -c 'import ast, sys; ...'` and optional `ruff`.
fn lint_python_script(script: &ExtractedScript, label: &str, report: &mut ImhReport) {
    let checker = "import ast, sys\ntry:\n    ast.parse(sys.stdin.read(), filename='<imh>')\nexcept SyntaxError as e:\n    print(f'line {e.lineno or 1}: {e.msg}', file=sys.stderr)\n    sys.exit(1)\n";
    match run_tool_with_stdin("python3", &["-c", checker], &script.code) {
        ToolRun::NotFound => {
            report.skips.push(format!(
                "Line {}: 'python3' not found in PATH; skipping syntax check for {}.",
                script.header_line, label
            ));
            return;
        }
        ToolRun::Ran {
            success: false,
            stderr,
            stdout,
        } => {
            let msg = if !stderr.trim().is_empty() {
                stderr
            } else {
                stdout
            };
            for raw_line in msg.lines().filter(|l| !l.trim().is_empty()) {
                let remapped =
                    remap_first_line_number(raw_line, "line ", script.body_start_line, 0);
                report
                    .errors
                    .push(format!("[python3 ast] ({}): {}", label, remapped));
            }
        }
        ToolRun::Ran { success: true, .. } => {}
    }

    // Optional ruff linter
    if let ToolRun::Ran { stdout, .. } = run_tool_with_stdin(
        "ruff",
        &[
            "check",
            "--stdin-filename",
            "imh.py",
            "--output-format",
            "json",
            "-",
        ],
        &script.code,
    ) {
        if let Ok(items) = serde_json::from_str::<Vec<serde_json::Value>>(&stdout) {
            for item in items {
                let row = item
                    .pointer("/location/row")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(1) as usize;
                let src_line = script.body_start_line + row.saturating_sub(1);
                let code = item.get("code").and_then(|v| v.as_str()).unwrap_or("RUFF");
                let msg = item
                    .get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("ruff finding");
                report.warnings.push(format!(
                    "Line {}: [ruff {}] ({}): {}",
                    src_line, code, label, msg
                ));
            }
        }
    }
}

/// Creates an exclusively-owned (`O_CREAT | O_EXCL`, `0600` on Unix) temp file
/// in `$XDG_RUNTIME_DIR` (or `std::env::temp_dir()`) with a randomized suffix.
fn create_secure_temp_file(ext: &str, contents: &str) -> std::io::Result<std::path::PathBuf> {
    let base_dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_dir())
        .unwrap_or_else(std::env::temp_dir);

    for attempt in 0..32u32 {
        let mut hasher = DefaultHasher::new();
        std::process::id().hash(&mut hasher);
        TMP_COUNTER
            .fetch_add(1, Ordering::Relaxed)
            .hash(&mut hasher);
        attempt.hash(&mut hasher);
        if let Ok(dur) = SystemTime::now().duration_since(UNIX_EPOCH) {
            dur.as_nanos().hash(&mut hasher);
        }
        let token = hasher.finish();
        let path = base_dir.join(format!("ymlcheck_imh_{:016x}.{}", token, ext));

        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }

        match opts.open(&path) {
            Ok(mut file) => {
                if let Err(e) = file.write_all(contents.as_bytes()) {
                    let _ = fs::remove_file(&path);
                    return Err(e);
                }
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }

    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "Unable to allocate unique temporary file for linter",
    ))
}

/// Runs `node --check <tmpfile>` for JavaScript/Node script blocks.
fn lint_node_script(script: &ExtractedScript, label: &str, report: &mut ImhReport) {
    let ext = match script.language.as_str() {
        "mjs" => "mjs",
        "cjs" => "cjs",
        _ => "js",
    };
    let tmp_path = match create_secure_temp_file(ext, &script.code) {
        Ok(p) => p,
        Err(e) => {
            report.warnings.push(format!(
                "Line {}: Could not create temp file for node syntax check ({}): {}",
                script.header_line, label, e
            ));
            return;
        }
    };

    let res = Command::new("node").arg("--check").arg(&tmp_path).output();
    let _ = fs::remove_file(&tmp_path);

    match res {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            report.skips.push(format!(
                "Line {}: 'node' not found in PATH; skipping syntax check for {}.",
                script.header_line, label
            ));
        }
        Err(e) => {
            report.warnings.push(format!(
                "Line {}: Failed to invoke 'node --check' for {}: {}",
                script.header_line, label, e
            ));
        }
        Ok(out) if !out.status.success() => {
            let stderr = String::from_utf8_lossy(&out.stderr);
            let first = stderr
                .lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("JavaScript syntax error");
            report.errors.push(format!(
                "Line {}: [node --check] ({}): {}",
                script.body_start_line,
                label,
                first.trim()
            ));
        }
        Ok(_) => {}
    }
}

/// Runs `php -l` (auto-prepending `<?php\n` if omitted).
fn lint_php_script(script: &ExtractedScript, label: &str, report: &mut ImhReport) {
    let trimmed = script.code.trim_start();
    let (payload, offset) = if trimmed.starts_with("<?php") || trimmed.starts_with("<?") {
        (script.code.clone(), 0usize)
    } else {
        (format!("<?php\n{}", script.code), 1usize)
    };

    match run_tool_with_stdin("php", &["-l"], &payload) {
        ToolRun::NotFound => {
            report.skips.push(format!(
                "Line {}: 'php' not found in PATH; skipping syntax check for {}.",
                script.header_line, label
            ));
        }
        ToolRun::Ran {
            success: false,
            stderr,
            stdout,
        } => {
            let combined = if !stderr.trim().is_empty() {
                stderr
            } else {
                stdout
            };
            for raw_line in combined.lines().filter(|l| !l.trim().is_empty()) {
                let remapped =
                    remap_first_line_number(raw_line, "on line ", script.body_start_line, offset);
                report
                    .errors
                    .push(format!("[php -l] ({}): {}", label, remapped));
            }
        }
        ToolRun::Ran { success: true, .. } => {}
    }
}

/// Runs `luac -p -` (and optional `luacheck`).
fn lint_lua_script(script: &ExtractedScript, label: &str, report: &mut ImhReport) {
    match run_tool_with_stdin("luac", &["-p", "-"], &script.code) {
        ToolRun::NotFound => {
            report.skips.push(format!(
                "Line {}: 'luac' not found in PATH; skipping syntax check for {}.",
                script.header_line, label
            ));
        }
        ToolRun::Ran {
            success: false,
            stderr,
            stdout,
        } => {
            let combined = if !stderr.trim().is_empty() {
                stderr
            } else {
                stdout
            };
            for raw_line in combined.lines().filter(|l| !l.trim().is_empty()) {
                report.errors.push(format!(
                    "Line {}: [luac -p] ({}): {}",
                    script.body_start_line,
                    label,
                    raw_line.trim()
                ));
            }
        }
        ToolRun::Ran { success: true, .. } => {}
    }
}

/// Runs `ruby -c -`.
fn lint_ruby_script(script: &ExtractedScript, label: &str, report: &mut ImhReport) {
    match run_tool_with_stdin("ruby", &["-c", "-"], &script.code) {
        ToolRun::NotFound => {
            report.skips.push(format!(
                "Line {}: 'ruby' not found in PATH; skipping syntax check for {}.",
                script.header_line, label
            ));
        }
        ToolRun::Ran {
            success: false,
            stderr,
            stdout,
        } => {
            let combined = if !stderr.trim().is_empty() {
                stderr
            } else {
                stdout
            };
            for raw_line in combined.lines().filter(|l| !l.trim().is_empty()) {
                report.errors.push(format!(
                    "Line {}: [ruby -c] ({}): {}",
                    script.body_start_line,
                    label,
                    raw_line.trim()
                ));
            }
        }
        ToolRun::Ran { success: true, .. } => {}
    }
}

/// Runs `fish --no-execute`.
fn lint_fish_script(script: &ExtractedScript, label: &str, report: &mut ImhReport) {
    match run_tool_with_stdin("fish", &["--no-execute"], &script.code) {
        ToolRun::NotFound => {
            report.skips.push(format!(
                "Line {}: 'fish' not found in PATH; skipping syntax check for {}.",
                script.header_line, label
            ));
        }
        ToolRun::Ran {
            success: false,
            stderr,
            stdout,
        } => {
            let combined = if !stderr.trim().is_empty() {
                stderr
            } else {
                stdout
            };
            for raw_line in combined.lines().filter(|l| !l.trim().is_empty()) {
                let remapped =
                    remap_first_line_number(raw_line, "line ", script.body_start_line, 0);
                report
                    .errors
                    .push(format!("[fish --no-execute] ({}): {}", label, remapped));
            }
        }
        ToolRun::Ran { success: true, .. } => {}
    }
}

/// Runs `perlcritic` (safe static AST analysis) if installed, and `perl -c -`
/// ONLY when `allow_perl_check` is explicitly enabled.
fn lint_perl_script(
    script: &ExtractedScript,
    label: &str,
    allow_perl_check: bool,
    report: &mut ImhReport,
) {
    let mut ran_any = false;

    match run_tool_with_stdin("perlcritic", &["--quiet"], &script.code) {
        ToolRun::NotFound => {}
        ToolRun::Ran {
            success: false,
            stdout,
            stderr,
        } => {
            ran_any = true;
            let combined = if !stdout.trim().is_empty() {
                stdout
            } else {
                stderr
            };
            for raw_line in combined.lines().filter(|l| !l.trim().is_empty()) {
                let remapped =
                    remap_first_line_number(raw_line, "at line ", script.body_start_line, 0);
                report
                    .warnings
                    .push(format!("[perlcritic] ({}): {}", label, remapped));
            }
        }
        ToolRun::Ran { success: true, .. } => {
            ran_any = true;
        }
    }

    if allow_perl_check {
        match run_tool_with_stdin("perl", &["-c", "-"], &script.code) {
            ToolRun::NotFound => {
                report.skips.push(format!(
                    "Line {}: 'perl' not found in PATH; skipping syntax check for {}.",
                    script.header_line, label
                ));
            }
            ToolRun::Ran {
                success: false,
                stderr,
                stdout,
            } => {
                let combined = if !stderr.trim().is_empty() {
                    stderr
                } else {
                    stdout
                };
                for raw_line in combined.lines().filter(|l| !l.trim().is_empty()) {
                    let remapped =
                        remap_first_line_number(raw_line, "line ", script.body_start_line, 0);
                    report
                        .errors
                        .push(format!("[perl -c] ({}): {}", label, remapped));
                }
            }
            ToolRun::Ran { success: true, .. } => {}
        }
    } else if !ran_any {
        report.skips.push(format!(
            "Line {}: Skipping 'perl -c' for {} (pass --allow-perl-check to opt in, or install 'perlcritic').",
            script.header_line, label
        ));
    }
}

enum ToolRun {
    NotFound,
    Ran {
        success: bool,
        stdout: String,
        stderr: String,
    },
}

fn run_tool_with_stdin(program: &str, args: &[&str], stdin_data: &str) -> ToolRun {
    let mut child = match Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return ToolRun::NotFound,
        Err(e) => {
            return ToolRun::Ran {
                success: false,
                stdout: String::new(),
                stderr: format!("Failed to launch '{}': {}", program, e),
            };
        }
    };

    let writer_handle = child.stdin.take().map(|mut stdin| {
        let payload = stdin_data.as_bytes().to_vec();
        std::thread::spawn(move || {
            let _ = stdin.write_all(&payload);
        })
    });

    let output = child.wait_with_output();
    if let Some(handle) = writer_handle {
        let _ = handle.join();
    }

    match output {
        Ok(out) => ToolRun::Ran {
            success: out.status.success(),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        },
        Err(e) => ToolRun::Ran {
            success: false,
            stdout: String::new(),
            stderr: format!("Failed waiting for '{}': {}", program, e),
        },
    }
}

/// Finds the first `<marker><digits>` occurrence in `text` and remaps `<digits>`
/// from script-local 1-based line numbers into the parent IMH file's 1-based
/// line numbers (`body_start_line + (n - subtract_offset) - 1`).
fn remap_first_line_number(
    text: &str,
    marker: &str,
    body_start_line: usize,
    subtract_offset: usize,
) -> String {
    if let Some(pos) = text.find(marker) {
        let num_start = pos + marker.len();
        let digits_len = text[num_start..]
            .bytes()
            .take_while(|b| b.is_ascii_digit())
            .count();
        if digits_len > 0 {
            if let Ok(local_line) = text[num_start..num_start + digits_len].parse::<usize>() {
                let adjusted = local_line.saturating_sub(subtract_offset).max(1);
                let mapped = body_start_line + adjusted - 1;
                let mut out = String::with_capacity(text.len() + 8);
                out.push_str(&text[..num_start]);
                out.push_str(&mapped.to_string());
                out.push_str(&text[num_start + digits_len..]);
                return out;
            }
        }
    }
    format!("Line {}: {}", body_start_line, text.trim())
}

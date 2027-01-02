//! Folder-based Markdown notebook engine for BashMenu.
//!
//! Each notebook is a directory (for example `notebooks/Notes/`) containing:
//! - `.notebook.yml` — notebook metadata (`title`, `format`, `sort`, plus any
//!   preserved foreign/future keys such as sync config).
//! - `<note-slug>.md` — one Markdown file per note with optional YAML
//!   frontmatter (`id`, `title`, `created`, `modified`, `tags`, `icon`,
//!   `deleted_at`, plus preserved foreign keys).
//! - `attachments/<note-slug>/` — per-note sidecar attachments folder.
//!
//! Plain `.md` files dropped into a notebook folder are read with zero disk
//! writes (title falls back to the first `# Heading` or filename stem;
//! timestamps fall back read-only to OS metadata) and are adopted with YAML
//! frontmatter on first edit and save.

use crate::error::{BashMenuError, Result};
use crate::macro_engine::{interpolate_placeholders, MacroContext};
use crate::menu::{MenuItem, MenuItemType, Submenu};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Metadata file inside every notebook folder.
pub const NOTEBOOK_META_FILE: &str = ".notebook.yml";

/// Subdirectory inside a notebook folder storing per-note attachments.
pub const ATTACHMENTS_DIR_NAME: &str = "attachments";

/// Monotonic counter for unique atomic temp filenames.
static TMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Default note sort order for a notebook.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum NotebookSort {
    /// Case-insensitive alphanumeric (`Aa–Zz`, `0–9`, symbols), `#`-pinned first.
    #[default]
    Alpha,
    /// Newest UTC `created` timestamp first, `#`-pinned first.
    Created,
    /// Newest UTC `modified` timestamp first, `#`-pinned first.
    Modified,
}

/// Notebook-level metadata stored in `.notebook.yml`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NotebookMeta {
    /// Human-readable display title of the notebook.
    pub title: String,
    /// Default note format (typically `"markdown"`).
    #[serde(default = "default_format")]
    pub format: String,
    /// Default sort order for notes in this notebook.
    #[serde(default)]
    pub sort: NotebookSort,
    /// Preserved unknown / future metadata keys (e.g., per-notebook sync config).
    #[serde(flatten, default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, serde_json::Value>,
}

/// Default note format string (`"markdown"`).
fn default_format() -> String {
    "markdown".to_string()
}

/// Ordered on-disk filesystem operations queued by `rename_note` / `delete_note`
/// and executed in chronological order by `save_notebook`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PendingFsOp {
    Rename {
        old_filename: String,
        new_filename: String,
        old_slug: String,
        new_slug: String,
    },
    Delete {
        filename: String,
        slug: String,
    },
}

/// In-memory representation of a folder-based BashMenu notebook.
#[derive(Debug, Clone, PartialEq)]
pub struct Notebook {
    /// Notebook-level metadata from `.notebook.yml`.
    pub meta: NotebookMeta,
    /// All loaded notes (including any soft-deleted tombstones).
    pub notes: Vec<NoteItem>,
    /// Whether `.notebook.yml` needs to be written on save.
    pub(crate) meta_dirty: bool,
    /// Ordered pending filesystem renames and deletions to execute on save.
    pub(crate) pending_ops: Vec<PendingFsOp>,
}

impl Notebook {
    /// Creates a new empty notebook with the given title.
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            meta: NotebookMeta {
                title: title.into(),
                format: default_format(),
                sort: NotebookSort::Alpha,
                extra: BTreeMap::new(),
            },
            notes: Vec::new(),
            meta_dirty: true,
            pending_ops: Vec::new(),
        }
    }
}

/// A parsed Markdown note entry.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct NoteItem {
    /// Stable UUID v4 identifier (persists across renames/moves).
    /// `None` only for unadopted drop-in `.md` files before first edit/save.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Human-readable display title (preserves leading `#` pinning).
    pub title: String,
    /// Immutable UTC ISO-8601 creation timestamp (`YYYY-MM-DDTHH:MM:SSZ`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created: Option<String>,
    /// UTC ISO-8601 last-modified timestamp (`YYYY-MM-DDTHH:MM:SSZ`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<String>,
    /// Optional list of tags (omitted in YAML when empty).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Optional leading visual icon or glyph.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Soft-delete tombstone UTC ISO-8601 timestamp for future multi-device sync.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleted_at: Option<String>,
    /// Markdown body content (without YAML frontmatter).
    #[serde(default)]
    pub content: String,
    /// Actual `.md` filename on disk (e.g., `"testing-checklist.md"`).
    #[serde(skip)]
    pub filename: Option<String>,
    /// `true` when loaded from a plain `.md` file without YAML frontmatter.
    #[serde(skip)]
    pub is_dropin: bool,
    /// Unknown/foreign frontmatter keys (e.g., Joplin/Obsidian fields) preserved verbatim.
    #[serde(skip)]
    pub extra_frontmatter: BTreeMap<String, serde_json::Value>,
    /// Non-`None` when a file had `---` frontmatter delimiters whose YAML failed to parse.
    #[serde(skip)]
    pub frontmatter_error: Option<String>,
    /// Tracks whether this note was created/modified in memory and must be written on save.
    #[serde(skip)]
    pub dirty: bool,
}

impl NoteItem {
    /// Returns the note's filename stem / slug (e.g. `"testing-checklist"`).
    pub fn slug(&self) -> String {
        if let Some(ref fname) = self.filename {
            note_slug_from_filename(fname)
        } else {
            slugify_title(&self.title)
        }
    }
}

/// Generates a new RFC 4122 UUID v4 string.
pub fn generate_note_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Formats a `SystemTime` as a UTC ISO-8601 timestamp (`YYYY-MM-DDTHH:MM:SSZ`).
pub fn format_system_time_utc(t: SystemTime) -> Option<String> {
    let secs = t.duration_since(UNIX_EPOCH).ok()?.as_secs();
    Some(format_unix_secs_utc(secs))
}

/// Returns the current wall-clock time as UTC ISO-8601 (`YYYY-MM-DDTHH:MM:SSZ`).
pub fn now_utc_iso8601() -> String {
    format_system_time_utc(SystemTime::now()).unwrap_or_else(|| "1970-01-01T00:00:00Z".to_string())
}

/// Converts Unix epoch seconds to `YYYY-MM-DDTHH:MM:SSZ` using Howard Hinnant's
/// `civil_from_days` algorithm (exact across all leap years, zero external crate).
fn format_unix_secs_utc(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };

    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Converts a note title into a clean lowercase ASCII dash-slug.
///
/// Examples:
/// - `"# Testing Checklist"` -> `"testing-checklist"`
/// - `"TODO:"` -> `"todo"`
/// - `"C++ & Rust Notes!"` -> `"c-rust-notes"`
pub fn slugify_title(title: &str) -> String {
    let trimmed = title.trim().trim_start_matches('#').trim();
    let mut slug = String::with_capacity(trimmed.len());
    let mut prev_dash = false;

    for ch in trimmed.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }

    while slug.ends_with('-') {
        slug.pop();
    }

    if slug.is_empty() {
        "untitled".to_string()
    } else {
        slug
    }
}

/// Strips the `.md` extension from a note filename to produce its slug.
pub fn note_slug_from_filename(filename: &str) -> String {
    Path::new(filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| "untitled".to_string())
}

/// Allocates a collision-free `<slug>.md` filename within a notebook folder.
fn unique_note_filename(
    used_filenames: &HashSet<String>,
    desired_slug: &str,
    own_filename: Option<&str>,
) -> String {
    let base = if desired_slug.is_empty() {
        "untitled"
    } else {
        desired_slug
    };
    let candidate = format!("{base}.md");
    if own_filename == Some(candidate.as_str()) || !used_filenames.contains(&candidate) {
        return candidate;
    }
    let mut suffix = 2u32;
    loop {
        let next = format!("{base}-{suffix}.md");
        if own_filename == Some(next.as_str()) || !used_filenames.contains(&next) {
            return next;
        }
        suffix += 1;
    }
}

/// Returns the per-note attachment directory (`<notebook_dir>/attachments/<note_slug>`).
pub fn note_attachments_dir(notebook_dir: impl AsRef<Path>, note_slug: &str) -> PathBuf {
    notebook_dir
        .as_ref()
        .join(ATTACHMENTS_DIR_NAME)
        .join(note_slug)
}

/// Safely resolves a relative attachment path inside `notebook_dir`, blocking
/// absolute paths and directory traversal (`..`) outside the notebook folder.
pub fn resolve_attachment_path(notebook_dir: impl AsRef<Path>, rel_path: &str) -> Option<PathBuf> {
    let rel = Path::new(rel_path.trim());
    if rel.as_os_str().is_empty() || rel.is_absolute() {
        return None;
    }

    let mut clean_parts: Vec<std::ffi::OsString> = Vec::new();
    for comp in rel.components() {
        match comp {
            Component::CurDir => {}
            Component::Normal(part) => clean_parts.push(part.to_os_string()),
            Component::ParentDir => {
                clean_parts.pop()?;
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if clean_parts.is_empty() {
        return None;
    }

    let root = notebook_dir.as_ref();
    let mut resolved = root.to_path_buf();
    for part in clean_parts {
        resolved.push(part);
    }

    // If root exists on disk, walk up resolved to its deepest existing entry
    // using symlink_metadata() (does NOT follow symlinks, so dangling symlinks
    // are caught and rejected rather than walked past).
    if let Ok(canon_root) = fs::canonicalize(root) {
        let mut probe = resolved.as_path();
        while probe.symlink_metadata().is_err() {
            match probe.parent() {
                Some(p) if !p.as_os_str().is_empty() => probe = p,
                _ => break,
            }
        }
        if let Ok(meta) = probe.symlink_metadata() {
            if meta.file_type().is_symlink() {
                // Dangling symlinks or symlinks escaping root are rejected.
                let canon_link = fs::canonicalize(probe).ok()?;
                if !canon_link.starts_with(&canon_root) {
                    return None;
                }
            } else if let Ok(canon_ancestor) = fs::canonicalize(probe) {
                if !canon_ancestor.starts_with(&canon_root) {
                    return None;
                }
            }
        }
    }

    Some(resolved)
}

/// Rewrites relative attachment links referencing `attachments/<old_slug>/`
/// inside a note's Markdown body when the note is renamed.
fn rewrite_attachment_links(content: &str, old_slug: &str, new_slug: &str) -> String {
    if old_slug == new_slug || old_slug.is_empty() || new_slug.is_empty() {
        return content.to_string();
    }
    let old_rel = format!("{ATTACHMENTS_DIR_NAME}/{old_slug}/");
    let new_rel = format!("{ATTACHMENTS_DIR_NAME}/{new_slug}/");
    content.replace(&old_rel, &new_rel)
}

/// Resolves a notebook folder path, checking `{notebooks_dir}/` first.
pub fn resolve_notebook_path(raw_path: Option<&str>, ctx: &MacroContext) -> PathBuf {
    let cfg_dir = ctx.effective_config_dir();
    let notebooks_dir = ctx.notebooks_dir();
    let raw = match raw_path {
        Some(s) if !s.trim().is_empty() => s.trim(),
        _ => return notebooks_dir.join("Notes"),
    };

    let interpolated = interpolate_placeholders(raw, ctx);
    let expanded = if let Some(stripped) = interpolated.strip_prefix("~/") {
        ctx.home_dir.join(stripped).to_string_lossy().into_owned()
    } else {
        interpolated
    };
    let p = PathBuf::from(&expanded);

    // In isolated mode (--repo or --local), never inspect or return ~/.config/bashmenu
    if ctx.is_repo_mode() || ctx.is_local_mode() {
        let user_cfg = ctx.home_dir.join(".config/bashmenu");

        if p.is_absolute() {
            if let Ok(rel) = p.strip_prefix(&user_cfg) {
                let rel_stripped = rel.strip_prefix("notebooks").unwrap_or(rel);
                let re_rooted_nb = notebooks_dir.join(rel_stripped);
                if re_rooted_nb.exists() {
                    return re_rooted_nb;
                }
                let re_rooted_root = cfg_dir.join(rel);
                if re_rooted_root.exists() {
                    return re_rooted_root;
                }
                return re_rooted_nb;
            }

            if p.exists() {
                return p;
            }

            if let Some(name) = p.file_name() {
                let cand_nb = notebooks_dir.join(name);
                if cand_nb.exists() {
                    return cand_nb;
                }
            }

            return p;
        }

        let cand1 = notebooks_dir.join(&p);
        if cand1.exists() {
            return cand1;
        }
        let cand2 = cfg_dir.join(&p);
        if cand2.exists() {
            return cand2;
        }
        return cand1;
    }

    if p.is_absolute() && p.exists() {
        return p;
    }

    // 1st Priority: ~/.config/bashmenu/notebooks/<name>
    if !p.is_absolute() {
        let user_cfg_nb = ctx.home_dir.join(".config/bashmenu/notebooks").join(&p);
        if user_cfg_nb.exists() {
            return user_cfg_nb;
        }
    }

    // 2nd Priority: {notebooks_dir}/<name> or {config_dir}/<name>
    let cand1 = notebooks_dir.join(&p);
    if cand1.exists() {
        return cand1;
    }
    let cand2 = cfg_dir.join(&p);
    if cand2.exists() {
        return cand2;
    }

    if p.is_absolute() {
        return p;
    }

    cand1
}

/// Converts whitespace-separated string into Title Case.
fn title_case(s: &str) -> String {
    s.split_whitespace()
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect::<String>(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Splits optional leading YAML frontmatter (`---` ... `---` or `...`) from a
/// Markdown document. Returns `(Some(frontmatter_yaml), body)` if valid
/// frontmatter delimiters are present, or `(None, original_text)` otherwise.
fn split_yaml_frontmatter(raw: &str) -> (Option<&str>, &str) {
    let raw = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let after_open = if let Some(rest) = raw.strip_prefix("---\r\n") {
        rest
    } else if let Some(rest) = raw.strip_prefix("---\n") {
        rest
    } else {
        // Allow trailing spaces/tabs on the opening `---` line
        let Some(first_nl) = raw.find('\n') else {
            return (None, raw);
        };
        let first_line = raw[..first_nl].trim_end_matches('\r');
        if first_line.trim_end_matches([' ', '\t']) != "---" {
            return (None, raw);
        }
        &raw[first_nl + 1..]
    };

    let mut offset = 0usize;
    while offset <= after_open.len() {
        let rest = &after_open[offset..];
        let (line, line_len) = match rest.find('\n') {
            Some(nl) => (&rest[..nl], nl + 1),
            None => (rest, rest.len()),
        };
        let trimmed = line.trim_end_matches('\r').trim_end_matches([' ', '\t']);
        if trimmed == "---" || trimmed == "..." {
            let fm = &after_open[..offset];
            let body_raw = &after_open[offset + line_len..];
            // Strip a single optional blank separator line after closing `---`
            let body = body_raw
                .strip_prefix("\r\n")
                .or_else(|| body_raw.strip_prefix('\n'))
                .unwrap_or(body_raw);
            return (Some(fm), body);
        }
        if line_len == 0 {
            break;
        }
        offset += line_len;
    }

    (None, raw)
}

/// Extracts the first ATX level-1 `# Heading` from a Markdown body, ignoring
/// fenced code blocks (` ``` ` / `~~~`) and only stripping trailing `#` hashes
/// preceded by whitespace per CommonMark (so `# C#` stays `"C#"`).
fn extract_first_heading(body: &str) -> Option<String> {
    let mut in_fence: Option<char> = None;
    for line in body.lines() {
        let trimmed = line.trim_start();
        if let Some(fence_ch) = in_fence {
            if (fence_ch == '`' && trimmed.starts_with("```"))
                || (fence_ch == '~' && trimmed.starts_with("~~~"))
            {
                in_fence = None;
            }
            continue;
        }
        if trimmed.starts_with("```") {
            in_fence = Some('`');
            continue;
        }
        if trimmed.starts_with("~~~") {
            in_fence = Some('~');
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("# ")
            .or_else(|| trimmed.strip_prefix("#\t"))
        {
            let mut heading = rest.trim();
            let without_hashes = heading.trim_end_matches('#');
            if without_hashes.len() < heading.len()
                && (without_hashes.is_empty() || without_hashes.ends_with([' ', '\t']))
            {
                heading = without_hashes.trim_end();
            }
            if !heading.is_empty() {
                return Some(heading.to_string());
            }
        }
    }
    None
}

/// Converts a YAML scalar value (string, number, bool) into a non-empty string.
fn scalar_to_nonempty_string(v: &serde_json::Value) -> Option<String> {
    match v {
        serde_json::Value::String(s) if !s.trim().is_empty() => Some(s.clone()),
        serde_json::Value::Number(n) => Some(n.to_string()),
        serde_json::Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// Parses `tags` from either a YAML sequence or a comma-separated string.
fn parse_tags_value(val: &serde_json::Value) -> Vec<String> {
    match val {
        serde_json::Value::Array(arr) => arr
            .iter()
            .filter_map(|v| match v {
                serde_json::Value::String(s) => {
                    let t = s.trim();
                    if t.is_empty() {
                        None
                    } else {
                        Some(t.to_string())
                    }
                }
                serde_json::Value::Number(n) => Some(n.to_string()),
                serde_json::Value::Bool(b) => Some(b.to_string()),
                _ => None,
            })
            .collect(),
        serde_json::Value::String(s) => s
            .split(',')
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(String::from)
            .collect(),
        _ => Vec::new(),
    }
}

/// Parses a single `.md` note file from disk (zero-touch: never writes to disk).
pub fn parse_note_file(path: &Path) -> Result<NoteItem> {
    let raw = fs::read_to_string(path).map_err(|source| BashMenuError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let filename = path
        .file_name()
        .and_then(|s| s.to_str())
        .map(String::from)
        .unwrap_or_else(|| "untitled.md".to_string());
    let stem = note_slug_from_filename(&filename);

    let meta = fs::metadata(path).ok();
    let os_modified = meta
        .as_ref()
        .and_then(|m| m.modified().ok())
        .and_then(format_system_time_utc);
    let os_created = meta
        .as_ref()
        .and_then(|m| m.created().ok())
        .and_then(format_system_time_utc)
        .or_else(|| os_modified.clone());

    let (fm_opt, body) = split_yaml_frontmatter(&raw);

    if let Some(fm_str) = fm_opt {
        match serde_saphyr::from_str::<serde_json::Value>(fm_str) {
            Ok(serde_json::Value::Object(map)) => {
                let mut id = None;
                let mut title = None;
                let mut created = None;
                let mut modified = None;
                let mut tags = Vec::new();
                let mut icon = None;
                let mut deleted_at = None;
                let mut extra = BTreeMap::new();

                for (k, v) in map {
                    match k.as_str() {
                        "id" => {
                            if let Some(s) = scalar_to_nonempty_string(&v) {
                                id = Some(s.trim().to_string());
                            }
                        }
                        "title" => {
                            if let Some(s) = scalar_to_nonempty_string(&v) {
                                title = Some(s);
                            }
                        }
                        "created" => {
                            if let Some(s) = scalar_to_nonempty_string(&v) {
                                created = Some(s.trim().to_string());
                            }
                        }
                        "modified" => {
                            if let Some(s) = scalar_to_nonempty_string(&v) {
                                modified = Some(s.trim().to_string());
                            }
                        }
                        "tags" => {
                            tags = parse_tags_value(&v);
                        }
                        "icon" => {
                            if let Some(s) = scalar_to_nonempty_string(&v) {
                                icon = Some(s);
                            }
                        }
                        "deleted_at" => {
                            if let Some(s) = scalar_to_nonempty_string(&v) {
                                deleted_at = Some(s.trim().to_string());
                            }
                        }
                        _ => {
                            extra.insert(k, v);
                        }
                    }
                }

                let resolved_title = title
                    .or_else(|| extract_first_heading(body))
                    .unwrap_or(stem);

                return Ok(NoteItem {
                    id,
                    title: resolved_title,
                    created: created.or(os_created),
                    modified: modified.or(os_modified),
                    tags,
                    icon,
                    deleted_at,
                    content: body.to_string(),
                    filename: Some(filename),
                    is_dropin: false,
                    extra_frontmatter: extra,
                    frontmatter_error: None,
                    dirty: false,
                });
            }
            Ok(_) => {
                let fallback_title = extract_first_heading(body).unwrap_or(stem);
                return Ok(NoteItem {
                    id: None,
                    title: fallback_title,
                    created: os_created,
                    modified: os_modified,
                    tags: Vec::new(),
                    icon: None,
                    deleted_at: None,
                    content: raw,
                    filename: Some(filename),
                    is_dropin: false,
                    extra_frontmatter: BTreeMap::new(),
                    frontmatter_error: Some(
                        "YAML frontmatter must be a key-value mapping".to_string(),
                    ),
                    dirty: false,
                });
            }
            Err(e) => {
                let fallback_title = extract_first_heading(body).unwrap_or(stem);
                return Ok(NoteItem {
                    id: None,
                    title: fallback_title,
                    created: os_created,
                    modified: os_modified,
                    tags: Vec::new(),
                    icon: None,
                    deleted_at: None,
                    content: raw,
                    filename: Some(filename),
                    is_dropin: false,
                    extra_frontmatter: BTreeMap::new(),
                    frontmatter_error: Some(format!("Malformed YAML frontmatter: {e}")),
                    dirty: false,
                });
            }
        }
    }

    // Plain drop-in `.md` file without YAML frontmatter (zero-touch on read)
    let body_no_bom = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
    let fallback_title = extract_first_heading(body_no_bom).unwrap_or(stem);
    Ok(NoteItem {
        id: None,
        title: fallback_title,
        created: os_created,
        modified: os_modified,
        tags: Vec::new(),
        icon: None,
        deleted_at: None,
        content: body_no_bom.to_string(),
        filename: Some(filename),
        is_dropin: true,
        extra_frontmatter: BTreeMap::new(),
        frontmatter_error: None,
        dirty: false,
    })
}

/// Renders a `NoteItem` into Markdown with standard YAML frontmatter, preserving
/// any unknown/foreign frontmatter keys.
pub fn serialize_note_markdown(note: &NoteItem) -> Result<String> {
    let mut map = serde_json::Map::new();
    if let Some(ref id) = note.id {
        map.insert("id".to_string(), serde_json::Value::String(id.clone()));
    }
    map.insert(
        "title".to_string(),
        serde_json::Value::String(note.title.clone()),
    );
    if let Some(ref created) = note.created {
        map.insert(
            "created".to_string(),
            serde_json::Value::String(created.clone()),
        );
    }
    if let Some(ref modified) = note.modified {
        map.insert(
            "modified".to_string(),
            serde_json::Value::String(modified.clone()),
        );
    }
    if !note.tags.is_empty() {
        map.insert(
            "tags".to_string(),
            serde_json::Value::Array(
                note.tags
                    .iter()
                    .map(|t| serde_json::Value::String(t.clone()))
                    .collect(),
            ),
        );
    }
    if let Some(ref icon) = note.icon {
        map.insert("icon".to_string(), serde_json::Value::String(icon.clone()));
    }
    if let Some(ref deleted_at) = note.deleted_at {
        map.insert(
            "deleted_at".to_string(),
            serde_json::Value::String(deleted_at.clone()),
        );
    }
    for (k, v) in &note.extra_frontmatter {
        if !map.contains_key(k) {
            map.insert(k.clone(), v.clone());
        }
    }

    let fm_yaml = serde_saphyr::to_string(&serde_json::Value::Object(map))?;
    let mut out = String::with_capacity(fm_yaml.len() + note.content.len() + 16);
    out.push_str("---\n");
    out.push_str(&fm_yaml);
    if !fm_yaml.ends_with('\n') {
        out.push('\n');
    }
    out.push_str("---\n");
    if !note.content.is_empty() {
        out.push('\n');
        out.push_str(&note.content);
        if !note.content.ends_with('\n') {
            out.push('\n');
        }
    }
    Ok(out)
}

/// Atomically writes `data` to `target` using an exclusively-created
/// same-directory temp file, preserving existing Unix permissions, calling
/// `sync_all()`, and renaming into place.
fn atomic_write_file(target: &Path, data: &str) -> Result<()> {
    use std::io::Write;
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|source| BashMenuError::Io {
        path: parent.to_path_buf(),
        source,
    })?;

    let existing_perms = fs::metadata(target).ok().map(|m| m.permissions());
    let seq = TMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_path = parent.join(format!(".tmp.{}.{}.md", std::process::id(), seq));

    let write_res = (|| -> std::io::Result<()> {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        if let Some(perms) = existing_perms {
            let _ = f.set_permissions(perms);
        }
        f.write_all(data.as_bytes())?;
        f.sync_all()?;
        Ok(())
    })();

    if let Err(source) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(BashMenuError::Io {
            path: tmp_path,
            source,
        });
    }

    if let Err(source) = fs::rename(&tmp_path, target) {
        let _ = fs::remove_file(&tmp_path);
        return Err(BashMenuError::Io {
            path: target.to_path_buf(),
            source,
        });
    }

    Ok(())
}

/// Returns `true` if a directory entry is a visible `.md` note file (not a dotfile).
fn is_note_markdown_file(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    if name.starts_with('.') {
        return false;
    }
    path.is_file()
        && path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
}

/// Loads a folder-based notebook from `path`, or initializes an empty notebook
/// directory if `path` does not exist yet.
///
/// Never modifies existing drop-in `.md` files on read.
pub fn load_notebook(path: impl AsRef<Path>) -> Result<Notebook> {
    let dir = path.as_ref();

    if dir.is_file() {
        return Err(BashMenuError::Io {
            path: dir.to_path_buf(),
            source: std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Expected a folder-based notebook directory, found a file (run yamlfoldermenuconvert.sh to convert legacy .yml notebooks)",
            ),
        });
    }

    if !dir.exists() {
        let base_name = dir
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Notebook");
        let formatted_title = title_case(&base_name.replace(['_', '-'], " "));
        let nb = Notebook::new(formatted_title);
        if !crate::is_no_save_mode() {
            save_notebook(dir, &nb)?;
        }
        return Ok(nb);
    }

    let meta_path = dir.join(NOTEBOOK_META_FILE);
    let meta = if meta_path.is_file() {
        let raw = fs::read_to_string(&meta_path).map_err(|source| BashMenuError::Io {
            path: meta_path.clone(),
            source,
        })?;
        if raw.trim().is_empty() {
            let base_name = dir
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Notebook");
            NotebookMeta {
                title: title_case(&base_name.replace(['_', '-'], " ")),
                format: default_format(),
                sort: NotebookSort::Alpha,
                extra: BTreeMap::new(),
            }
        } else {
            serde_saphyr::from_str(&raw)?
        }
    } else {
        let base_name = dir
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Notebook");
        NotebookMeta {
            title: title_case(&base_name.replace(['_', '-'], " ")),
            format: default_format(),
            sort: NotebookSort::Alpha,
            extra: BTreeMap::new(),
        }
    };

    let mut note_paths: Vec<PathBuf> = Vec::new();
    let entries = fs::read_dir(dir).map_err(|source| BashMenuError::Io {
        path: dir.to_path_buf(),
        source,
    })?;
    for entry in entries.flatten() {
        let p = entry.path();
        if is_note_markdown_file(&p) {
            note_paths.push(p);
        }
    }
    note_paths.sort();

    let mut notes = Vec::with_capacity(note_paths.len());
    for np in note_paths {
        notes.push(parse_note_file(&np)?);
    }

    Ok(Notebook {
        meta,
        notes,
        meta_dirty: false,
        pending_ops: Vec::new(),
    })
}

/// Saves notebook metadata and any created/modified/renamed/deleted notes to disk.
///
/// Executes pending deletes and renames in exact chronological order, never
/// touches unmodified drop-in `.md` files, and refuses to double-wrap notes
/// with malformed frontmatter. Callers should reload before saving again.
pub fn save_notebook(path: impl AsRef<Path>, nb: &Notebook) -> Result<()> {
    if crate::is_no_save_mode() {
        return Err(BashMenuError::NoSaveMode);
    }
    let dir = path.as_ref();
    fs::create_dir_all(dir).map_err(|source| BashMenuError::Io {
        path: dir.to_path_buf(),
        source,
    })?;

    for note in &nb.notes {
        if note.dirty {
            if let Some(ref err) = note.frontmatter_error {
                return Err(BashMenuError::Io {
                    path: dir.join(note.filename.as_deref().unwrap_or("note.md")),
                    source: std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        format!("Refusing to overwrite note with {err}"),
                    ),
                });
            }
        }
    }

    // 1. Write `.notebook.yml` if newly created or modified
    let meta_path = dir.join(NOTEBOOK_META_FILE);
    if nb.meta_dirty || !meta_path.exists() {
        let yaml = serde_saphyr::to_string(&nb.meta)?;
        atomic_write_file(&meta_path, &yaml)?;
    }

    // 2. Execute pending deletes and renames in exact chronological order
    for op in &nb.pending_ops {
        match op {
            PendingFsOp::Delete { filename, slug } => {
                let md_path = dir.join(filename);
                if md_path.is_file() {
                    fs::remove_file(&md_path).map_err(|source| BashMenuError::Io {
                        path: md_path,
                        source,
                    })?;
                }
                let att_dir = note_attachments_dir(dir, slug);
                if att_dir.is_dir() {
                    let _ = fs::remove_dir_all(&att_dir);
                }
            }
            PendingFsOp::Rename {
                old_filename,
                new_filename,
                old_slug,
                new_slug,
            } => {
                let old_md = dir.join(old_filename);
                let new_md = dir.join(new_filename);
                if old_md != new_md && old_md.is_file() {
                    if new_md.exists() {
                        return Err(BashMenuError::Io {
                            path: new_md,
                            source: std::io::Error::new(
                                std::io::ErrorKind::AlreadyExists,
                                format!(
                                    "Cannot rename '{old_filename}' over existing '{new_filename}'"
                                ),
                            ),
                        });
                    }
                    fs::rename(&old_md, &new_md).map_err(|source| BashMenuError::Io {
                        path: new_md.clone(),
                        source,
                    })?;
                }
                if old_slug != new_slug {
                    let old_att = note_attachments_dir(dir, old_slug);
                    let new_att = note_attachments_dir(dir, new_slug);
                    if old_att.is_dir() {
                        if new_att.exists() {
                            return Err(BashMenuError::Io {
                                path: new_att,
                                source: std::io::Error::new(
                                    std::io::ErrorKind::AlreadyExists,
                                    format!("Attachment folder '{new_slug}' already exists"),
                                ),
                            });
                        }
                        if let Some(parent) = new_att.parent() {
                            let _ = fs::create_dir_all(parent);
                        }
                        fs::rename(&old_att, &new_att).map_err(|source| BashMenuError::Io {
                            path: new_att.clone(),
                            source,
                        })?;
                    }
                }
            }
        }
    }

    // 3. Write only dirty notes (zero-touch for unmodified drop-ins!)
    let mut used_filenames: HashSet<String> =
        nb.notes.iter().filter_map(|n| n.filename.clone()).collect();

    for note in &nb.notes {
        if !note.dirty {
            continue;
        }
        let fname = match &note.filename {
            Some(f) if !f.is_empty() => f.clone(),
            _ => {
                let desired = slugify_title(&note.title);
                let allocated = unique_note_filename(&used_filenames, &desired, None);
                used_filenames.insert(allocated.clone());
                allocated
            }
        };
        let mut to_write = note.clone();
        if to_write.id.is_none() {
            to_write.id = Some(generate_note_id());
        }
        let now = now_utc_iso8601();
        if to_write.created.is_none() {
            to_write.created = Some(now.clone());
        }
        if to_write.modified.is_none() {
            to_write.modified = Some(now);
        }
        let serialized = serialize_note_markdown(&to_write)?;
        atomic_write_file(&dir.join(&fname), &serialized)?;
    }

    Ok(())
}

/// ASCII character rank for `alpha` sorting: letters (`a-z`) < digits (`0-9`) < symbols.
fn alpha_char_key(ch: char) -> (u8, char) {
    if ch.is_ascii_alphabetic() {
        (0, ch.to_ascii_lowercase())
    } else if ch.is_ascii_digit() {
        (1, ch)
    } else {
        (2, ch.to_ascii_lowercase())
    }
}

/// Compares two note titles using case-insensitive ASCII `Aa–Zz`, `0–9`, symbols.
fn cmp_titles_alpha(a: &str, b: &str) -> std::cmp::Ordering {
    let a_trimmed = a.trim_start_matches('#').trim_start();
    let b_trimmed = b.trim_start_matches('#').trim_start();
    for (ca, cb) in a_trimmed.chars().zip(b_trimmed.chars()) {
        let ord = alpha_char_key(ca).cmp(&alpha_char_key(cb));
        if ord != std::cmp::Ordering::Equal {
            return ord;
        }
    }
    a_trimmed
        .chars()
        .count()
        .cmp(&b_trimmed.chars().count())
        .then_with(|| a.cmp(b))
}

/// Normalizes UTC ISO-8601 timestamps so fractional seconds compare accurately
/// (`2026-01-01T12:00:00.500Z` > `2026-01-01T12:00:00Z`), matching `notes-digest.sh`.
fn normalize_utc_ts(ts: &str) -> String {
    let stripped = ts
        .trim()
        .strip_suffix('Z')
        .or_else(|| ts.trim().strip_suffix('z'))
        .or_else(|| ts.trim().strip_suffix("+00:00"))
        .unwrap_or(ts.trim());
    let (base, frac) = match stripped.split_once('.') {
        Some((b, f)) => (b, f),
        None => (stripped, ""),
    };
    let mut padded = frac.to_string();
    while padded.len() < 9 {
        padded.push('0');
    }
    padded.truncate(9);
    format!("{base}.{padded}")
}

/// Sorts notes with `#`-prefixed titles pinned to the top, applying `sort_mode`
/// within both pinned and unpinned groups.
pub fn sort_notes(notes: &mut [NoteItem], sort_mode: NotebookSort) {
    notes.sort_by(|a, b| {
        let a_pinned = a.title.starts_with('#');
        let b_pinned = b.title.starts_with('#');
        b_pinned.cmp(&a_pinned).then_with(|| match sort_mode {
            NotebookSort::Alpha => cmp_titles_alpha(&a.title, &b.title),
            NotebookSort::Created => match (&a.created, &b.created) {
                (Some(ta), Some(tb)) => normalize_utc_ts(tb)
                    .cmp(&normalize_utc_ts(ta))
                    .then_with(|| cmp_titles_alpha(&a.title, &b.title)),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => cmp_titles_alpha(&a.title, &b.title),
            },
            NotebookSort::Modified => match (&a.modified, &b.modified) {
                (Some(ta), Some(tb)) => normalize_utc_ts(tb)
                    .cmp(&normalize_utc_ts(ta))
                    .then_with(|| cmp_titles_alpha(&a.title, &b.title)),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => cmp_titles_alpha(&a.title, &b.title),
            },
        })
    });
}

/// Returns all live (non-tombstoned) notes in the notebook, sorted according to
/// the notebook's `.notebook.yml` sort order with `#`-pinned notes first.
pub fn get_notes(nb: &Notebook) -> Vec<NoteItem> {
    let mut live: Vec<NoteItem> = nb
        .notes
        .iter()
        .filter(|n| n.deleted_at.is_none())
        .cloned()
        .collect();
    sort_notes(&mut live, nb.meta.sort);
    live
}

/// Finds a live note by display title.
pub fn get_note_by_title(nb: &Notebook, title: &str) -> Option<NoteItem> {
    nb.notes
        .iter()
        .find(|n| n.deleted_at.is_none() && n.title == title)
        .cloned()
}

/// Adds a new note or updates an existing note by title.
///
/// Updating an existing note preserves its `id`, `created`, `filename`,
/// `extra_frontmatter`, and existing `tags`/`icon` (unless the incoming `note`
/// explicitly provides non-empty `tags` or `Some(icon)`). Editing a drop-in
/// note adopts it with a UUID v4 `id` and UTC timestamps on save.
pub fn add_or_update_note(nb: &mut Notebook, mut note: NoteItem) {
    let now = now_utc_iso8601();

    if let Some(existing) = nb
        .notes
        .iter_mut()
        .find(|n| n.deleted_at.is_none() && n.title == note.title)
    {
        if existing.id.is_none() {
            existing.id = Some(note.id.unwrap_or_else(generate_note_id));
        }
        if existing.created.is_none() {
            existing.created = Some(note.created.unwrap_or_else(|| now.clone()));
        }
        existing.modified = Some(now);
        existing.content = note.content;
        if !note.tags.is_empty() {
            existing.tags = note.tags;
        }
        if note.icon.is_some() {
            existing.icon = note.icon;
        }
        if !note.extra_frontmatter.is_empty() {
            for (k, v) in note.extra_frontmatter {
                existing.extra_frontmatter.insert(k, v);
            }
        }
        existing.is_dropin = false;
        existing.dirty = true;
        return;
    }

    let used: HashSet<String> = nb.notes.iter().filter_map(|n| n.filename.clone()).collect();
    let slug = slugify_title(&note.title);
    let fname = unique_note_filename(&used, &slug, None);

    if note.id.is_none() {
        note.id = Some(generate_note_id());
    }
    if note.created.is_none() {
        note.created = Some(now.clone());
    }
    note.modified = Some(now);
    note.filename = Some(fname);
    note.is_dropin = false;
    note.dirty = true;
    nb.notes.push(note);
}

/// Renames a note in the notebook, updating its `title`, target `<slug>.md`
/// filename, relative `attachments/<slug>/` links, and queuing the on-disk
/// rename of both the `.md` file and `attachments/<slug>/` folder while keeping
/// its `id` UUID intact.
pub fn rename_note(nb: &mut Notebook, old_title: &str, new_title: &str) -> bool {
    let trimmed_new = new_title.trim();
    if trimmed_new.is_empty() || trimmed_new == old_title {
        return false;
    }
    // Prevent duplicate live titles
    if nb
        .notes
        .iter()
        .any(|n| n.deleted_at.is_none() && n.title == trimmed_new)
    {
        return false;
    }

    let Some(idx) = nb
        .notes
        .iter()
        .position(|n| n.deleted_at.is_none() && n.title == old_title)
    else {
        return false;
    };

    let used: HashSet<String> = nb
        .notes
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != idx)
        .filter_map(|(_, n)| n.filename.clone())
        .collect();

    let now = now_utc_iso8601();
    let note = &mut nb.notes[idx];
    let existing_filename = note.filename.clone();
    let old_slug = existing_filename
        .as_deref()
        .map(note_slug_from_filename)
        .unwrap_or_else(|| slugify_title(&note.title));

    let desired_slug = slugify_title(trimmed_new);
    let new_filename = unique_note_filename(&used, &desired_slug, existing_filename.as_deref());
    let new_slug = note_slug_from_filename(&new_filename);

    if note.id.is_none() {
        note.id = Some(generate_note_id());
    }
    if note.created.is_none() {
        note.created = Some(now.clone());
    }
    note.title = trimmed_new.to_string();
    note.modified = Some(now);
    note.content = rewrite_attachment_links(&note.content, &old_slug, &new_slug);
    note.filename = Some(new_filename.clone());
    note.is_dropin = false;
    note.dirty = true;

    if let Some(old_filename) = existing_filename {
        if old_filename != new_filename {
            nb.pending_ops.push(PendingFsOp::Rename {
                old_filename,
                new_filename,
                old_slug,
                new_slug,
            });
        }
    }

    true
}

/// Deletes a note by title and queues removal of its `.md` file and
/// `attachments/<slug>/` folder on `save_notebook`.
pub fn delete_note(nb: &mut Notebook, title: &str) -> bool {
    let Some(idx) = nb
        .notes
        .iter()
        .position(|n| n.deleted_at.is_none() && n.title == title)
    else {
        return false;
    };

    let removed = nb.notes.remove(idx);
    if let Some(filename) = removed.filename {
        let slug = note_slug_from_filename(&filename);
        nb.pending_ops.push(PendingFsOp::Delete { filename, slug });
    }
    true
}

/// Soft-deletes a note by writing a `deleted_at` UTC tombstone timestamp into
/// its frontmatter instead of hard-deleting the file immediately.
///
/// Used when profile sync is enabled so deletions propagate cleanly across
/// devices without resurrecting from offline peers. Active note queries
/// (`get_notes`, `get_note_by_title`, `build_notebook_submenu`) automatically
/// hide notes with `deleted_at.is_some()`.
pub fn soft_delete_note(nb: &mut Notebook, title: &str) -> bool {
    let Some(idx) = nb
        .notes
        .iter()
        .position(|n| n.deleted_at.is_none() && n.title == title)
    else {
        return false;
    };

    // If the note was never persisted to disk yet, simply remove it from memory.
    if nb.notes[idx].filename.is_none() {
        nb.notes.remove(idx);
        return true;
    }

    let now = now_utc_iso8601();
    let note = &mut nb.notes[idx];
    if note.id.is_none() {
        note.id = Some(generate_note_id());
    }
    if note.created.is_none() {
        note.created = Some(now.clone());
    }
    note.deleted_at = Some(now.clone());
    note.modified = Some(now);
    note.is_dropin = false;
    note.dirty = true;
    true
}

/// A discovered notebook or subfolder entry inside a notebooks root or notebook directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotebookFolderEntry {
    /// Display title (from `.notebook.yml` `title` if present, otherwise directory name).
    pub title: String,
    /// Directory basename on disk (e.g. `"Notes"`).
    pub dir_name: String,
    /// Full path to the subfolder.
    pub path: PathBuf,
}

/// Returns `true` if `dir` refers to the configured notebooks root directory
/// (e.g. `~/.config/bashmenu/notebooks/`), where only notebook subfolders live.
pub fn is_notebooks_root(dir: &Path, notebooks_root: &Path) -> bool {
    if dir == notebooks_root {
        return true;
    }
    if let (Ok(c_dir), Ok(c_root)) = (fs::canonicalize(dir), fs::canonicalize(notebooks_root)) {
        return c_dir == c_root;
    }
    false
}

/// Returns `true` if a directory name is reserved or unsafe for notebook subfolders
/// (hidden dotfiles, `.`, `..`, `attachments`, or containing path separators/control chars).
pub fn is_reserved_subfolder_name(name: &str) -> bool {
    name.is_empty()
        || name == "."
        || name == ".."
        || name.starts_with('.')
        || name.eq_ignore_ascii_case(ATTACHMENTS_DIR_NAME)
        || name.contains('/')
        || name.contains('\\')
        || name.contains('\0')
        || name.chars().any(char::is_control)
}

/// Validates and trims a proposed notebook or subfolder name.
pub fn validate_notebook_folder_name(name: &str) -> Result<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(BashMenuError::Io {
            path: PathBuf::from(name),
            source: std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Folder name cannot be empty",
            ),
        });
    }
    if is_reserved_subfolder_name(trimmed) {
        return Err(BashMenuError::Io {
            path: PathBuf::from(trimmed),
            source: std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("Invalid or reserved folder name '{trimmed}'"),
            ),
        });
    }
    Ok(trimmed.to_string())
}

/// Lists direct notebook subfolders inside `dir`, skipping hidden dotfiles and
/// the reserved `attachments/` directory.
///
/// Subfolders are sorted with `#`-pinned titles first, then case-insensitive
/// ASCII alphabetical order (matching note sorting).
pub fn list_notebook_subfolders(dir: &Path) -> Result<Vec<NotebookFolderEntry>> {
    if !dir.exists() || !dir.is_dir() {
        return Ok(Vec::new());
    }

    let entries = fs::read_dir(dir).map_err(|source| BashMenuError::Io {
        path: dir.to_path_buf(),
        source,
    })?;

    let mut folders = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|source| BashMenuError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        let fname_os = entry.file_name();
        let Some(dir_name) = fname_os.to_str() else {
            continue;
        };
        if is_reserved_subfolder_name(dir_name) {
            continue;
        }
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }

        let meta_path = path.join(NOTEBOOK_META_FILE);
        let title = if meta_path.is_file() {
            fs::read_to_string(&meta_path)
                .ok()
                .and_then(|raw| serde_saphyr::from_str::<NotebookMeta>(&raw).ok())
                .map(|m| m.title.trim().to_string())
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| dir_name.to_string())
        } else {
            dir_name.to_string()
        };

        folders.push(NotebookFolderEntry {
            title,
            dir_name: dir_name.to_string(),
            path,
        });
    }

    folders.sort_by(|a, b| {
        let a_pin = a.title.starts_with('#');
        let b_pin = b.title.starts_with('#');
        match (a_pin, b_pin) {
            (true, false) => return std::cmp::Ordering::Less,
            (false, true) => return std::cmp::Ordering::Greater,
            _ => {}
        }
        cmp_titles_alpha(&a.title, &b.title).then_with(|| a.dir_name.cmp(&b.dir_name))
    });

    Ok(folders)
}

/// Creates a new notebook or subfolder under `parent_dir` with a `.notebook.yml`
/// metadata file.
pub fn create_notebook_folder(parent_dir: &Path, name: &str) -> Result<NotebookFolderEntry> {
    if crate::is_no_save_mode() {
        return Err(BashMenuError::NoSaveMode);
    }
    let clean_name = validate_notebook_folder_name(name)?;
    fs::create_dir_all(parent_dir).map_err(|source| BashMenuError::Io {
        path: parent_dir.to_path_buf(),
        source,
    })?;

    // Reject duplicate folder name or display title (case-insensitive)
    let existing = list_notebook_subfolders(parent_dir)?;
    if existing.iter().any(|e| {
        e.dir_name.eq_ignore_ascii_case(&clean_name) || e.title.eq_ignore_ascii_case(&clean_name)
    }) {
        return Err(BashMenuError::Io {
            path: parent_dir.join(&clean_name),
            source: std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                format!("A notebook or folder named '{clean_name}' already exists"),
            ),
        });
    }

    let target = parent_dir.join(&clean_name);
    if fs::symlink_metadata(&target).is_ok() {
        return Err(BashMenuError::Io {
            path: target,
            source: std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                format!("Path '{clean_name}' already exists"),
            ),
        });
    }

    fs::create_dir(&target).map_err(|source| BashMenuError::Io {
        path: target.clone(),
        source,
    })?;

    let meta = NotebookMeta {
        title: clean_name.clone(),
        format: default_format(),
        sort: NotebookSort::Alpha,
        extra: BTreeMap::new(),
    };
    let yaml = serde_saphyr::to_string(&meta)?;
    atomic_write_file(&target.join(NOTEBOOK_META_FILE), &yaml)?;

    Ok(NotebookFolderEntry {
        title: clean_name.clone(),
        dir_name: clean_name,
        path: target,
    })
}

/// Verifies that `folder_path` is a direct child of `parent_dir` and not reserved.
fn ensure_direct_child_folder(parent_dir: &Path, folder_path: &Path) -> Result<()> {
    let fname = folder_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    if is_reserved_subfolder_name(fname) {
        return Err(BashMenuError::Io {
            path: folder_path.to_path_buf(),
            source: std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("Refusing to modify reserved folder '{fname}'"),
            ),
        });
    }
    let Some(actual_parent) = folder_path.parent() else {
        return Err(BashMenuError::Io {
            path: folder_path.to_path_buf(),
            source: std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Folder path has no parent directory",
            ),
        });
    };
    let c_expected = fs::canonicalize(parent_dir).map_err(|source| BashMenuError::Io {
        path: parent_dir.to_path_buf(),
        source,
    })?;
    let c_actual = fs::canonicalize(actual_parent).map_err(|source| BashMenuError::Io {
        path: actual_parent.to_path_buf(),
        source,
    })?;
    if c_expected != c_actual {
        return Err(BashMenuError::Io {
            path: folder_path.to_path_buf(),
            source: std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "Target folder is not a direct child of the active directory",
            ),
        });
    }
    Ok(())
}

/// Renames a notebook or subfolder under `parent_dir`, updating its directory
/// name and `.notebook.yml` `title`.
pub fn rename_notebook_folder(
    parent_dir: &Path,
    folder_path: &Path,
    new_name: &str,
) -> Result<NotebookFolderEntry> {
    if crate::is_no_save_mode() {
        return Err(BashMenuError::NoSaveMode);
    }
    let clean_name = validate_notebook_folder_name(new_name)?;
    ensure_direct_child_folder(parent_dir, folder_path)?;

    let existing = list_notebook_subfolders(parent_dir)?;
    let old_dir_name = folder_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    if existing.iter().any(|e| {
        e.dir_name != old_dir_name
            && (e.dir_name.eq_ignore_ascii_case(&clean_name)
                || e.title.eq_ignore_ascii_case(&clean_name))
    }) {
        return Err(BashMenuError::Io {
            path: parent_dir.join(&clean_name),
            source: std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                format!("A notebook or folder named '{clean_name}' already exists"),
            ),
        });
    }

    let is_symlink = fs::symlink_metadata(folder_path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false);
    let new_path = parent_dir.join(&clean_name);
    if new_path != folder_path {
        if fs::symlink_metadata(&new_path).is_ok()
            && !old_dir_name.eq_ignore_ascii_case(&clean_name)
        {
            return Err(BashMenuError::Io {
                path: new_path,
                source: std::io::Error::new(
                    std::io::ErrorKind::AlreadyExists,
                    format!("Cannot rename over existing '{clean_name}'"),
                ),
            });
        }
        fs::rename(folder_path, &new_path).map_err(|source| BashMenuError::Io {
            path: new_path.clone(),
            source,
        })?;
    }

    // Never write `.notebook.yml` through a symlink into an external target directory
    if !is_symlink {
        let meta_path = new_path.join(NOTEBOOK_META_FILE);
        let mut meta = if meta_path.is_file() {
            fs::read_to_string(&meta_path)
                .ok()
                .and_then(|raw| serde_saphyr::from_str::<NotebookMeta>(&raw).ok())
                .unwrap_or_else(|| NotebookMeta {
                    title: clean_name.clone(),
                    format: default_format(),
                    sort: NotebookSort::Alpha,
                    extra: BTreeMap::new(),
                })
        } else {
            NotebookMeta {
                title: clean_name.clone(),
                format: default_format(),
                sort: NotebookSort::Alpha,
                extra: BTreeMap::new(),
            }
        };
        meta.title = clean_name.clone();
        let yaml = serde_saphyr::to_string(&meta)?;
        atomic_write_file(&meta_path, &yaml)?;
    }

    Ok(NotebookFolderEntry {
        title: clean_name.clone(),
        dir_name: clean_name,
        path: new_path,
    })
}

/// Deletes a notebook or subfolder under `parent_dir`.
///
/// If `folder_path` is a symlink, removes only the symlink without following it.
/// Otherwise removes the directory tree recursively.
pub fn delete_notebook_folder(parent_dir: &Path, folder_path: &Path) -> Result<()> {
    if crate::is_no_save_mode() {
        return Err(BashMenuError::NoSaveMode);
    }
    ensure_direct_child_folder(parent_dir, folder_path)?;

    let meta = fs::symlink_metadata(folder_path).map_err(|source| BashMenuError::Io {
        path: folder_path.to_path_buf(),
        source,
    })?;
    if meta.file_type().is_symlink() {
        fs::remove_file(folder_path).map_err(|source| BashMenuError::Io {
            path: folder_path.to_path_buf(),
            source,
        })?;
    } else if meta.is_dir() {
        fs::remove_dir_all(folder_path).map_err(|source| BashMenuError::Io {
            path: folder_path.to_path_buf(),
            source,
        })?;
    } else {
        return Err(BashMenuError::Io {
            path: folder_path.to_path_buf(),
            source: std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Target path is not a notebook folder",
            ),
        });
    }
    Ok(())
}

/// Recursively counts `(note_count, subfolder_count)` inside `folder_path`
/// without following directory symlinks (skipping dotfiles and `attachments/`).
///
/// Returns `(0, 0)` if `folder_path` itself is a symlink (since deleting a
/// symlinked folder only removes the symlink, not its target's contents).
pub fn count_notebook_folder_contents(folder_path: &Path) -> (usize, usize) {
    if fs::symlink_metadata(folder_path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
    {
        return (0, 0);
    }
    fn walk(dir: &Path, notes: &mut usize, folders: &mut usize) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let fname_os = entry.file_name();
            let Some(name) = fname_os.to_str() else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                if name.eq_ignore_ascii_case(ATTACHMENTS_DIR_NAME) {
                    continue;
                }
                *folders += 1;
                walk(&path, notes, folders);
            } else if meta.is_file() && name.to_ascii_lowercase().ends_with(".md") {
                *notes += 1;
            }
        }
    }

    let mut notes = 0;
    let mut folders = 0;
    walk(folder_path, &mut notes, &mut folders);
    (notes, folders)
}

/// Constructs a dynamic submenu for the root notebooks directory, listing only
/// notebook subfolders (no loose notes are shown in the root).
pub fn build_notebooks_root_submenu(root_dir: &Path, title: &str) -> Result<Submenu> {
    let mut items = vec![MenuItem::divider()];
    let root_str = root_dir.to_string_lossy().to_string();
    let subfolders = list_notebook_subfolders(root_dir)?;

    if subfolders.is_empty() {
        items.push(MenuItem {
            label: "(No notebooks yet — press [INS] to create)".to_string(),
            r#type: MenuItemType::NotebookEmpty,
            file: Some(root_str),
            icon: Some("    ".to_string()),
            ..Default::default()
        });
    } else {
        for sf in subfolders {
            let path_str = sf.path.to_string_lossy().to_string();
            items.push(MenuItem {
                label: sf.title,
                icon: Some("{nf:󰠮:#f039e}".to_string()),
                r#type: MenuItemType::Notebook,
                file: Some(path_str.clone()),
                action: Some(path_str),
                ..Default::default()
            });
        }
    }

    items.push(MenuItem::divider());
    items.push(MenuItem {
        label: "Back".to_string(),
        icon: Some("{nf:󰁮:#f048}".to_string()),
        r#type: MenuItemType::Back,
        ..Default::default()
    });

    Ok(Submenu {
        title: title.to_string(),
        items,
    })
}

/// Constructs a dynamic submenu from a loaded notebook, pinning subfolders
/// above notes.
pub fn build_notebook_submenu(notebook_path: &str, nb: &Notebook) -> Submenu {
    let mut items = vec![MenuItem::divider()];

    let subfolders = list_notebook_subfolders(Path::new(notebook_path)).unwrap_or_default();
    let notes = get_notes(nb);

    if subfolders.is_empty() && notes.is_empty() {
        items.push(MenuItem {
            label: "(No notes yet — press [INS] to create)".to_string(),
            r#type: MenuItemType::NotebookEmpty,
            file: Some(notebook_path.to_string()),
            icon: Some("    ".to_string()),
            ..Default::default()
        });
    } else {
        for sf in subfolders {
            let path_str = sf.path.to_string_lossy().to_string();
            items.push(MenuItem {
                label: sf.title,
                icon: Some("{nf:󰉋:#e0af68}".to_string()),
                r#type: MenuItemType::Notebook,
                file: Some(path_str.clone()),
                action: Some(path_str),
                ..Default::default()
            });
        }
        for note in notes {
            let note_icon = note.icon.unwrap_or_else(|| "{nf:󰎞:#f039e}".to_string());
            items.push(MenuItem {
                label: note.title.clone(),
                icon: Some(note_icon),
                r#type: MenuItemType::NotebookNote,
                file: Some(notebook_path.to_string()),
                action: Some(note.title),
                ..Default::default()
            });
        }
    }

    items.push(MenuItem::divider());
    items.push(MenuItem {
        label: "Back".to_string(),
        icon: Some("{nf:󰁮:#f048}".to_string()),
        r#type: MenuItemType::Back,
        ..Default::default()
    });

    Submenu {
        title: nb.meta.title.clone(),
        items,
    }
}

/// Swap file metadata for concurrent editing protection.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NoteSwapFile {
    /// Process ID holding the edit session.
    pub pid: u32,
    /// Unix timestamp when session began.
    pub timestamp: u64,
    /// Note title being edited.
    pub note_title: String,
    /// Original base content of the note when editing began.
    pub base_content: String,
}

impl NoteSwapFile {
    /// Computes canonical dotfile swap path inside a notebook directory
    /// (e.g., `<notebook_dir>/.testing-checklist.md.swp`).
    pub fn swap_path(notebook_path: &Path, note_key: &str) -> PathBuf {
        let slug = slugify_title(note_key);
        if notebook_path.is_file() {
            let parent = notebook_path.parent().unwrap_or_else(|| Path::new("."));
            parent.join(format!(".{slug}.md.swp"))
        } else {
            notebook_path.join(format!(".{slug}.md.swp"))
        }
    }

    /// Creates and writes the swap file to disk.
    pub fn create(notebook_path: &Path, note_title: &str, base_content: &str) -> Option<PathBuf> {
        let path = Self::swap_path(notebook_path, note_title);
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let swap = Self {
            pid: std::process::id(),
            timestamp: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
            note_title: note_title.to_string(),
            base_content: base_content.to_string(),
        };
        let yaml = serde_saphyr::to_string(&swap).ok()?;
        fs::write(&path, yaml).ok()?;
        Some(path)
    }

    /// Reads existing swap file if present.
    pub fn load(notebook_path: &Path, note_title: &str) -> Option<Self> {
        let path = Self::swap_path(notebook_path, note_title);
        if path.exists() {
            let data = fs::read_to_string(&path).ok()?;
            serde_saphyr::from_str(&data).ok()
        } else {
            None
        }
    }

    /// Removes swap file from disk.
    pub fn remove(notebook_path: &Path, note_title: &str) {
        let path = Self::swap_path(notebook_path, note_title);
        let _ = fs::remove_file(path);
    }
}

/// Result of a 3-way merge attempt on note content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteMergeResult {
    /// Merged content string.
    pub content: String,
    /// Whether any line conflicts were detected and marked with conflict markers.
    pub has_conflicts: bool,
}

/// Performs a 3-way line merge between base, disk (external), and local changes.
pub fn merge_note_content(base: &str, disk: &str, local: &str) -> NoteMergeResult {
    if local == disk {
        return NoteMergeResult {
            content: local.to_string(),
            has_conflicts: false,
        };
    }
    if disk == base {
        return NoteMergeResult {
            content: local.to_string(),
            has_conflicts: false,
        };
    }
    if local == base {
        return NoteMergeResult {
            content: disk.to_string(),
            has_conflicts: false,
        };
    }

    let base_lines: Vec<&str> = base.lines().collect();
    let disk_lines: Vec<&str> = disk.lines().collect();
    let local_lines: Vec<&str> = local.lines().collect();

    let mut merged = Vec::new();
    let mut has_conflicts = false;

    let mut b_idx = 0;
    let mut d_idx = 0;
    let mut l_idx = 0;

    while d_idx < disk_lines.len() || l_idx < local_lines.len() {
        let b_line = base_lines.get(b_idx).copied();
        let d_line = disk_lines.get(d_idx).copied();
        let l_line = local_lines.get(l_idx).copied();

        if d_line == l_line {
            if let Some(line) = d_line {
                merged.push(line.to_string());
            }
            b_idx += 1;
            d_idx += 1;
            l_idx += 1;
        } else if d_line == b_line {
            if let Some(line) = l_line {
                merged.push(line.to_string());
            }
            b_idx += 1;
            d_idx += 1;
            l_idx += 1;
        } else if l_line == b_line {
            if let Some(line) = d_line {
                merged.push(line.to_string());
            }
            b_idx += 1;
            d_idx += 1;
            l_idx += 1;
        } else if b_line.is_none() {
            if let Some(ll) = l_line {
                merged.push(ll.to_string());
                l_idx += 1;
            }
            if let Some(dl) = d_line {
                if d_line != l_line {
                    merged.push(dl.to_string());
                }
                d_idx += 1;
            }
        } else {
            has_conflicts = true;
            merged.push("<<<<<<< Local Edits".to_string());
            if let Some(ll) = l_line {
                merged.push(ll.to_string());
            }
            merged.push("=======".to_string());
            if let Some(dl) = d_line {
                merged.push(dl.to_string());
            }
            merged.push(">>>>>>> Disk Version".to_string());
            b_idx += 1;
            d_idx += 1;
            l_idx += 1;
        }
    }

    NoteMergeResult {
        content: merged.join("\n"),
        has_conflicts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_tmp_dir(tag: &str) -> PathBuf {
        let seq = TMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("bm_nb_{tag}_{}_{seq}", std::process::id()))
    }

    #[test]
    fn test_slugify_and_utc_formatting() {
        assert_eq!(slugify_title("# Testing Checklist"), "testing-checklist");
        assert_eq!(slugify_title("TODO:"), "todo");
        assert_eq!(slugify_title("C++ & Rust Notes!"), "c-rust-notes");
        assert_eq!(slugify_title("   ###   "), "untitled");
        assert_eq!(format_unix_secs_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_unix_secs_utc(1_767_115_200), "2025-12-30T17:20:00Z");
    }

    #[test]
    fn test_folder_notebook_crud_rename_and_attachments() {
        let _guard = crate::macro_engine::RUNTIME_MODE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let nb_dir = unique_tmp_dir("crud");

        let mut nb = load_notebook(&nb_dir).unwrap();
        assert!(nb_dir.join(NOTEBOOK_META_FILE).is_file());
        assert!(get_notes(&nb).is_empty());

        // Add a note with tags
        add_or_update_note(
            &mut nb,
            NoteItem {
                title: "# Tasks".to_string(),
                content: "- [ ] Step 1\n![pic](attachments/tasks/photo.png)".to_string(),
                tags: vec!["linux".to_string(), "work".to_string()],
                ..Default::default()
            },
        );
        save_notebook(&nb_dir, &nb).unwrap();

        assert!(nb_dir.join("tasks.md").is_file());

        // Create a real attachment under attachments/tasks/
        let att_dir = note_attachments_dir(&nb_dir, "tasks");
        fs::create_dir_all(&att_dir).unwrap();
        fs::write(att_dir.join("photo.png"), b"png").unwrap();

        // Reload and verify frontmatter round-trip
        let mut reloaded = load_notebook(&nb_dir).unwrap();
        let notes = get_notes(&reloaded);
        assert_eq!(notes.len(), 1);
        let original_id = notes[0].id.clone().expect("UUID must be assigned");
        assert_eq!(notes[0].title, "# Tasks");
        assert_eq!(notes[0].tags, vec!["linux", "work"]);
        assert!(notes[0].created.is_some());
        assert!(notes[0].modified.is_some());

        // Rename note -> updates title, .md filename, attachments/<slug>/, and links while keeping UUID
        assert!(rename_note(&mut reloaded, "# Tasks", "Project Tasks"));
        save_notebook(&nb_dir, &reloaded).unwrap();

        assert!(!nb_dir.join("tasks.md").exists());
        assert!(nb_dir.join("project-tasks.md").is_file());
        assert!(!note_attachments_dir(&nb_dir, "tasks").exists());
        assert!(note_attachments_dir(&nb_dir, "project-tasks")
            .join("photo.png")
            .is_file());

        let after_rename = load_notebook(&nb_dir).unwrap();
        let renamed_notes = get_notes(&after_rename);
        assert_eq!(renamed_notes.len(), 1);
        assert_eq!(renamed_notes[0].id.as_deref(), Some(original_id.as_str()));
        assert_eq!(renamed_notes[0].title, "Project Tasks");
        assert!(renamed_notes[0]
            .content
            .contains("attachments/project-tasks/photo.png"));

        // Submenu generation
        let sub = build_notebook_submenu(nb_dir.to_str().unwrap(), &after_rename);
        assert_eq!(sub.items.len(), 4);
        assert_eq!(sub.items[1].label, "Project Tasks");
        assert_eq!(sub.items[1].r#type, MenuItemType::NotebookNote);

        // Delete note -> removes .md file and attachments/project-tasks/
        let mut for_delete = after_rename;
        assert!(delete_note(&mut for_delete, "Project Tasks"));
        save_notebook(&nb_dir, &for_delete).unwrap();
        assert!(!nb_dir.join("project-tasks.md").exists());
        assert!(!note_attachments_dir(&nb_dir, "project-tasks").exists());

        let _ = fs::remove_dir_all(&nb_dir);
    }

    #[test]
    fn test_dropin_zero_touch_and_adopt_on_write_and_foreign_keys() {
        let _guard = crate::macro_engine::RUNTIME_MODE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let nb_dir = unique_tmp_dir("dropin");
        fs::create_dir_all(&nb_dir).unwrap();

        // Plain drop-in without frontmatter
        let plain_path = nb_dir.join("quick-ideas.md");
        let plain_raw = "# Quick Ideas\n\nJust a plain markdown file.\n";
        fs::write(&plain_path, plain_raw).unwrap();

        // Foreign Joplin/Obsidian note with comma-separated tags and extra keys
        let foreign_path = nb_dir.join("joplin-note.md");
        fs::write(
            &foreign_path,
            "---\ntitle: Joplin Import\ntags: alpha, beta\nsource_url: https://example.com\n---\n\nHello from Joplin.\n",
        )
        .unwrap();

        // Ignored dotfile, subdir, and non-.md file
        fs::write(nb_dir.join(".hidden.md"), "# Secret").unwrap();
        fs::write(nb_dir.join("readme.txt"), "not markdown").unwrap();
        fs::create_dir_all(nb_dir.join("attachments/quick-ideas")).unwrap();

        // Load and verify zero-touch on read
        let mut nb = load_notebook(&nb_dir).unwrap();
        assert_eq!(get_notes(&nb).len(), 2);
        assert_eq!(fs::read_to_string(&plain_path).unwrap(), plain_raw);

        let dropin = get_note_by_title(&nb, "Quick Ideas").unwrap();
        assert!(dropin.is_dropin);
        assert!(dropin.id.is_none());

        let foreign = get_note_by_title(&nb, "Joplin Import").unwrap();
        assert_eq!(foreign.tags, vec!["alpha", "beta"]);
        assert_eq!(
            foreign
                .extra_frontmatter
                .get("source_url")
                .and_then(|v| v.as_str()),
            Some("https://example.com")
        );

        // Edit ONLY the Joplin note -> plain drop-in must remain untouched on disk!
        add_or_update_note(
            &mut nb,
            NoteItem {
                title: "Joplin Import".to_string(),
                content: "Updated body.".to_string(),
                ..Default::default()
            },
        );
        save_notebook(&nb_dir, &nb).unwrap();
        assert_eq!(fs::read_to_string(&plain_path).unwrap(), plain_raw);

        // Foreign key preserved on save
        let foreign_reloaded = load_notebook(&nb_dir).unwrap();
        let f2 = get_note_by_title(&foreign_reloaded, "Joplin Import").unwrap();
        assert!(f2.id.is_some());
        assert_eq!(
            f2.extra_frontmatter
                .get("source_url")
                .and_then(|v| v.as_str()),
            Some("https://example.com")
        );

        // Now edit the plain drop-in -> adopted with YAML frontmatter
        let mut nb2 = foreign_reloaded;
        add_or_update_note(
            &mut nb2,
            NoteItem {
                title: "Quick Ideas".to_string(),
                content: "# Quick Ideas\n\nEdited once.\n".to_string(),
                ..Default::default()
            },
        );
        save_notebook(&nb_dir, &nb2).unwrap();
        let adopted_disk = fs::read_to_string(&plain_path).unwrap();
        assert!(adopted_disk.starts_with("---\n"));
        assert!(adopted_disk.contains("id:"));
        assert!(adopted_disk.contains("title: Quick Ideas"));

        let _ = fs::remove_dir_all(&nb_dir);
    }

    #[test]
    fn test_pinning_sorting_and_tombstone_filtering() {
        let mut nb = Notebook::new("Sorting Test");
        nb.notes.push(NoteItem {
            title: "zebra".to_string(),
            created: Some("2026-01-01T00:00:00Z".to_string()),
            modified: Some("2026-01-05T00:00:00Z".to_string()),
            ..Default::default()
        });
        nb.notes.push(NoteItem {
            title: "Alpha".to_string(),
            created: Some("2026-01-03T00:00:00Z".to_string()),
            modified: Some("2026-01-02T00:00:00Z".to_string()),
            ..Default::default()
        });
        nb.notes.push(NoteItem {
            title: "# Pinned".to_string(),
            created: Some("2025-12-01T00:00:00Z".to_string()),
            modified: Some("2025-12-01T00:00:00Z".to_string()),
            ..Default::default()
        });
        nb.notes.push(NoteItem {
            title: "Deleted".to_string(),
            deleted_at: Some("2026-01-04T00:00:00Z".to_string()),
            ..Default::default()
        });

        let alpha = get_notes(&nb);
        let titles: Vec<&str> = alpha.iter().map(|n| n.title.as_str()).collect();
        assert_eq!(titles, vec!["# Pinned", "Alpha", "zebra"]);

        nb.meta.sort = NotebookSort::Modified;
        let by_mod: Vec<String> = get_notes(&nb).into_iter().map(|n| n.title).collect();
        assert_eq!(by_mod, vec!["# Pinned", "zebra", "Alpha"]);
    }

    #[test]
    fn test_attachment_path_traversal_blocked() {
        let nb_dir = unique_tmp_dir("att_sec");
        fs::create_dir_all(nb_dir.join("attachments/note")).unwrap();

        assert!(resolve_attachment_path(&nb_dir, "attachments/note/pic.png").is_some());
        assert!(resolve_attachment_path(&nb_dir, "./images/pic.png").is_some());
        assert!(resolve_attachment_path(&nb_dir, "../secret.txt").is_none());
        assert!(resolve_attachment_path(&nb_dir, "attachments/../../etc/passwd").is_none());
        assert!(resolve_attachment_path(&nb_dir, "/etc/passwd").is_none());

        let _ = fs::remove_dir_all(&nb_dir);
    }

    #[test]
    fn test_note_swap_file_and_3way_merge() {
        let nb_dir = unique_tmp_dir("swp");
        fs::create_dir_all(&nb_dir).unwrap();

        let base_content = "Line 1\nLine 2\nLine 3";
        let swp_path = NoteSwapFile::create(&nb_dir, "My Note", base_content);
        assert!(swp_path.is_some());
        assert!(swp_path
            .as_ref()
            .unwrap()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with('.'));
        let swp = NoteSwapFile::load(&nb_dir, "My Note").unwrap();
        assert_eq!(swp.note_title, "My Note");
        assert_eq!(swp.base_content, base_content);

        let disk_content = "Line 1\nLine 2\nLine 3\nDisk Appended";
        let local_content = "Line 1\nLine 2\nLine 3\nLocal Appended";
        let merge_res = merge_note_content(base_content, disk_content, local_content);
        assert!(!merge_res.has_conflicts);
        assert!(merge_res.content.contains("Local Appended"));
        assert!(merge_res.content.contains("Disk Appended"));

        let disk_conflict = "Line 1\nLine 2 Changed By Disk\nLine 3";
        let local_conflict = "Line 1\nLine 2 Changed By Local\nLine 3";
        let conflict_res = merge_note_content(base_content, disk_conflict, local_conflict);
        assert!(conflict_res.has_conflicts);

        NoteSwapFile::remove(&nb_dir, "My Note");
        assert!(NoteSwapFile::load(&nb_dir, "My Note").is_none());
        let _ = fs::remove_dir_all(&nb_dir);
    }

    #[test]
    fn test_resolve_notebook_path_repo_and_local_isolation() {
        let tmp_root = unique_tmp_dir("iso");
        let user_home = tmp_root.join("home");
        let user_cfg = user_home.join(".config/bashmenu/notebooks/Notes");
        let repo_dir = tmp_root.join("repo");
        let local_dir = tmp_root.join("local");

        fs::create_dir_all(&user_cfg).unwrap();
        fs::create_dir_all(repo_dir.join("defaults/notebooks/Notes")).unwrap();
        fs::create_dir_all(local_dir.join("notebooks/Notes")).unwrap();

        let cfg = crate::BashMenuConfig::default();
        let mut repo_ctx = MacroContext::new(&cfg)
            .with_dev_dir(repo_dir.clone())
            .with_repo_mode(true);
        repo_ctx.home_dir = user_home.clone();
        repo_ctx.config_dir = repo_dir.join("defaults");
        let resolved_repo = resolve_notebook_path(Some("{notebooks_dir}/Notes"), &repo_ctx);
        assert_eq!(resolved_repo, repo_dir.join("defaults/notebooks/Notes"));

        let mut local_ctx = MacroContext::new(&cfg).with_local_mode(true);
        local_ctx.home_dir = user_home;
        local_ctx.config_dir = local_dir.clone();
        let resolved_local = resolve_notebook_path(Some("{notebooks_dir}/Notes"), &local_ctx);
        assert_eq!(resolved_local, local_dir.join("notebooks/Notes"));

        let _ = fs::remove_dir_all(&tmp_root);
    }

    #[test]
    fn test_delete_then_rename_reuses_slug_without_wiping_attachments() {
        let _guard = crate::macro_engine::RUNTIME_MODE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let nb_dir = unique_tmp_dir("del_ren");
        let mut nb = load_notebook(&nb_dir).unwrap();
        add_or_update_note(
            &mut nb,
            NoteItem {
                title: "Foo".to_string(),
                content: "old foo".to_string(),
                ..Default::default()
            },
        );
        add_or_update_note(
            &mut nb,
            NoteItem {
                title: "Bar".to_string(),
                content: "![img](attachments/bar/pic.png)".to_string(),
                ..Default::default()
            },
        );
        save_notebook(&nb_dir, &nb).unwrap();
        fs::create_dir_all(note_attachments_dir(&nb_dir, "foo")).unwrap();
        fs::write(note_attachments_dir(&nb_dir, "foo").join("old.png"), b"old").unwrap();
        fs::create_dir_all(note_attachments_dir(&nb_dir, "bar")).unwrap();
        fs::write(note_attachments_dir(&nb_dir, "bar").join("pic.png"), b"bar").unwrap();

        let mut nb2 = load_notebook(&nb_dir).unwrap();
        assert!(delete_note(&mut nb2, "Foo"));
        assert!(rename_note(&mut nb2, "Bar", "Foo"));
        save_notebook(&nb_dir, &nb2).unwrap();

        // Bar's attachment must survive under attachments/foo/pic.png, while Foo's old.png is gone
        assert!(note_attachments_dir(&nb_dir, "foo")
            .join("pic.png")
            .is_file());
        assert!(!note_attachments_dir(&nb_dir, "foo")
            .join("old.png")
            .exists());
        assert!(!note_attachments_dir(&nb_dir, "bar").exists());

        let _ = fs::remove_dir_all(&nb_dir);
    }

    #[test]
    fn test_malformed_frontmatter_bom_c_sharp_heading_and_fractional_sort() {
        let _guard = crate::macro_engine::RUNTIME_MODE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let nb_dir = unique_tmp_dir("edge");
        fs::create_dir_all(&nb_dir).unwrap();

        // BOM + valid frontmatter
        fs::write(
            nb_dir.join("bom.md"),
            "\u{feff}---\ntitle: 2026\n---\n\nBody\n",
        )
        .unwrap();
        // Malformed frontmatter
        fs::write(
            nb_dir.join("broken.md"),
            "---\ntitle: [unclosed\n---\n\n# Fallback\n",
        )
        .unwrap();
        // Fenced code comment before real `# C#` heading
        fs::write(
            nb_dir.join("csharp.md"),
            "```bash\n# not a title\n```\n\n# C#\n",
        )
        .unwrap();

        let mut nb = load_notebook(&nb_dir).unwrap();
        let bom = get_note_by_title(&nb, "2026").expect("numeric title with BOM must parse");
        assert!(bom.frontmatter_error.is_none());

        let csharp = get_note_by_title(&nb, "C#").expect("# C# must not strip trailing #");
        assert!(csharp.is_dropin);

        let broken = nb
            .notes
            .iter()
            .find(|n| n.filename.as_deref() == Some("broken.md"))
            .unwrap();
        assert!(broken.frontmatter_error.is_some());

        // Refuses to double-wrap malformed frontmatter on save
        nb.notes
            .iter_mut()
            .find(|n| n.filename.as_deref() == Some("broken.md"))
            .unwrap()
            .dirty = true;
        assert!(save_notebook(&nb_dir, &nb).is_err());

        // Fractional-second UTC timestamp sort: .500Z > whole-second Z
        let mut s_notes = vec![
            NoteItem {
                title: "Whole".to_string(),
                modified: Some("2026-01-01T12:00:00Z".to_string()),
                ..Default::default()
            },
            NoteItem {
                title: "Half".to_string(),
                modified: Some("2026-01-01T12:00:00.500Z".to_string()),
                ..Default::default()
            },
        ];
        sort_notes(&mut s_notes, NotebookSort::Modified);
        assert_eq!(s_notes[0].title, "Half");

        let _ = fs::remove_dir_all(&nb_dir);
    }

    #[cfg(unix)]
    #[test]
    fn test_attachment_symlink_escape_on_nonexistent_target_blocked() {
        use std::os::unix::fs::symlink;
        let nb_dir = unique_tmp_dir("sym_nb");
        let outside = unique_tmp_dir("sym_out");
        fs::create_dir_all(nb_dir.join("attachments")).unwrap();
        fs::create_dir_all(&outside).unwrap();
        symlink(&outside, nb_dir.join("attachments/evil")).unwrap();
        symlink(
            outside.join("does-not-exist.png"),
            nb_dir.join("attachments/dangling"),
        )
        .unwrap();

        assert!(resolve_attachment_path(&nb_dir, "attachments/evil/not-yet-created.png").is_none());
        assert!(resolve_attachment_path(&nb_dir, "attachments/dangling").is_none());
        assert!(resolve_attachment_path(&nb_dir, "attachments/dangling/sub.png").is_none());

        let _ = fs::remove_dir_all(&nb_dir);
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn test_notebooks_root_subfolders_crud_and_pinning() {
        let _guard = crate::macro_engine::RUNTIME_MODE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let root = unique_tmp_dir("nb_root");
        fs::create_dir_all(&root).unwrap();

        // Loose .md file in root must be ignored by root submenu
        fs::write(root.join("stray.md"), "# Stray\n").unwrap();
        // Hidden folder and reserved attachments folder must be skipped
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::create_dir_all(root.join("attachments")).unwrap();

        // Reserved/invalid names rejected
        assert!(create_notebook_folder(&root, "").is_err());
        assert!(create_notebook_folder(&root, ".secret").is_err());
        assert!(create_notebook_folder(&root, "attachments").is_err());
        assert!(create_notebook_folder(&root, "Attachments").is_err());
        assert!(create_notebook_folder(&root, "a/b").is_err());
        assert!(create_notebook_folder(&root, "..").is_err());

        // Create notebooks (including a pinned one)
        let work = create_notebook_folder(&root, "Work").unwrap();
        let personal = create_notebook_folder(&root, "Personal").unwrap();
        let pinned = create_notebook_folder(&root, "# Inbox").unwrap();
        assert!(work.path.join(NOTEBOOK_META_FILE).is_file());
        // Duplicate rejected (case-insensitive)
        assert!(create_notebook_folder(&root, "work").is_err());

        assert!(is_notebooks_root(&root, &root));
        assert!(!is_notebooks_root(&work.path, &root));

        let root_sub = build_notebooks_root_submenu(&root, "Notes").unwrap();
        let nb_labels: Vec<&str> = root_sub
            .items
            .iter()
            .filter(|i| i.r#type == MenuItemType::Notebook)
            .map(|i| i.label.as_str())
            .collect();
        assert_eq!(nb_labels, vec!["# Inbox", "Personal", "Work"]);
        assert!(
            !root_sub
                .items
                .iter()
                .any(|i| i.r#type == MenuItemType::NotebookNote),
            "Root notebooks view must never list loose notes"
        );

        // Nested subfolder + note inside Work: subfolders must be pinned above notes
        let sub_proj = create_notebook_folder(&work.path, "Projects").unwrap();
        fs::write(sub_proj.path.join("alpha.md"), "# Alpha\n").unwrap();
        fs::write(work.path.join("aaa-note.md"), "# AAA Note\n").unwrap();

        let (note_cnt, folder_cnt) = count_notebook_folder_contents(&work.path);
        assert_eq!(note_cnt, 2);
        assert_eq!(folder_cnt, 1);

        let nb = load_notebook(&work.path).unwrap();
        let sub = build_notebook_submenu(&work.path.to_string_lossy(), &nb);
        let content_items: Vec<(&str, &MenuItemType)> = sub
            .items
            .iter()
            .filter(|i| {
                matches!(
                    i.r#type,
                    MenuItemType::Notebook | MenuItemType::NotebookNote
                )
            })
            .map(|i| (i.label.as_str(), &i.r#type))
            .collect();
        assert_eq!(
            content_items,
            vec![
                ("Projects", &MenuItemType::Notebook),
                ("AAA Note", &MenuItemType::NotebookNote),
            ]
        );

        // Rename Personal -> Journal
        let renamed = rename_notebook_folder(&root, &personal.path, "Journal").unwrap();
        assert_eq!(renamed.title, "Journal");
        assert!(renamed.path.is_dir());
        assert!(!personal.path.exists());

        // Delete # Inbox
        delete_notebook_folder(&root, &pinned.path).unwrap();
        assert!(!pinned.path.exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn test_delete_notebook_folder_symlink_does_not_delete_target() {
        use std::os::unix::fs::symlink;
        let _guard = crate::macro_engine::RUNTIME_MODE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let root = unique_tmp_dir("nb_sym_root");
        let external = unique_tmp_dir("nb_sym_ext");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&external).unwrap();
        fs::write(external.join("precious.md"), "# Keep Me\n").unwrap();

        let link = root.join("LinkedVault");
        symlink(&external, &link).unwrap();

        delete_notebook_folder(&root, &link).unwrap();
        assert!(!link.exists());
        assert!(external.join("precious.md").is_file());

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&external);
    }

    #[test]
    fn test_soft_delete_note_writes_tombstone_and_hides_from_active_queries() {
        let _guard = crate::macro_engine::RUNTIME_MODE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = unique_tmp_dir("nb_soft_delete");
        fs::create_dir_all(&dir).unwrap();

        let mut nb = Notebook::new("SyncNotes");
        add_or_update_note(
            &mut nb,
            NoteItem {
                title: "Ephemeral".to_string(),
                content: "Sync me then delete me".to_string(),
                ..Default::default()
            },
        );
        save_notebook(&dir, &nb).unwrap();

        let mut loaded = load_notebook(&dir).unwrap();
        assert_eq!(get_notes(&loaded).len(), 1);
        let filename = loaded.notes[0].filename.clone().unwrap();

        assert!(soft_delete_note(&mut loaded, "Ephemeral"));
        assert!(get_notes(&loaded).is_empty());
        assert!(get_note_by_title(&loaded, "Ephemeral").is_none());

        save_notebook(&dir, &loaded).unwrap();
        // File remains on disk as a tombstone with deleted_at frontmatter.
        assert!(dir.join(&filename).is_file());

        let reloaded = load_notebook(&dir).unwrap();
        assert!(get_notes(&reloaded).is_empty());
        assert_eq!(reloaded.notes.len(), 1);
        assert!(reloaded.notes[0].deleted_at.is_some());
        assert!(reloaded.notes[0].id.is_some());

        let _ = fs::remove_dir_all(&dir);
    }
}

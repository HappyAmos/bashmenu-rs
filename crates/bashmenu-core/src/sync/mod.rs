//! Transport-agnostic 3-way profile sync engine for BashMenu-RS.
//!
//! Coordinates full configuration directory synchronization (menus, themes,
//! layouts, notebooks, shortcuts, cheat sheets, plugins, scripts, templates,
//! and IMH documents) across devices via pluggable [`SyncBackend`] adapters.
//!
//! - **Local config:** `<config_dir>/sync.yml` (never synced)
//! - **Device token:** `<config_dir>/.sync-token` (`0600`, never synced)
//! - **Last-synced state:** `~/.cache/bashmenu/sync/<hash>.json`
//! - **Deleted-file safety net:** `~/.cache/bashmenu/sync-trash/<hash>/<ts>/`

pub mod bmserver_client;

use crate::error::{BashMenuError, Result};
use crate::macro_engine::is_no_save_mode;
use crate::notebook::{generate_note_id, note_slug_from_filename, ATTACHMENTS_DIR_NAME};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufReader, Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub use bmserver_client::{pair_with_bmserver, BmServerBackend, PairResponse};

/// Default listening port for `bmserver` (`2274` = `B-A-S-H` on a keypad).
pub const DEFAULT_BMSERVER_PORT: u16 = 2274;

/// Local-only sync configuration filename inside the active config directory.
pub const SYNC_CONFIG_FILE: &str = "sync.yml";

/// Local-only device bearer token filename (`0600`, never synced).
pub const SYNC_TOKEN_FILE: &str = ".sync-token";

/// Current manifest schema version.
pub const SYNC_MANIFEST_VERSION: u32 = 1;

/// Monotonic counter used to disambiguate atomic temporary filenames.
static TMP_COUNTER: AtomicU64 = AtomicU64::new(1);

fn io_err(path: impl Into<PathBuf>, source: std::io::Error) -> BashMenuError {
    BashMenuError::Io {
        path: path.into(),
        source,
    }
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Supported sync transport backends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SyncBackendKind {
    /// Dedicated lightweight `bmserver` HTTP/HTTPS sync daemon.
    #[default]
    BmServer,
}

/// Optimistic concurrency precondition for [`SyncBackend::put_file`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PutCondition {
    /// Unconditional write.
    Any,
    /// Succeed only if remote file matches this SHA-256 (`If-Match`).
    IfMatch(String),
    /// Succeed only if remote file does not yet exist (`If-None-Match: *`).
    IfNoneMatch,
}

/// Optional per-category sync toggles stored in `sync.yml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncCategories {
    /// Sync `bashmenu.yml`.
    pub config: bool,
    /// Sync `bashmenu.mnu` and other top-level `*.mnu` files.
    pub menus: bool,
    /// Sync `bashmenu.themes`.
    pub themes: bool,
    /// Sync `shortcuts.yml`.
    pub shortcuts: bool,
    /// Sync `cheat.yml` and `cheat/` directory.
    pub cheat: bool,
    /// Sync `layouts/` directory.
    pub layouts: bool,
    /// Sync `notebooks/` directory (Markdown notes + attachments).
    pub notebooks: bool,
    /// Sync `plugins/` directory.
    pub plugins: bool,
    /// Sync `scripts/` directory.
    pub scripts: bool,
    /// Sync `templates/` directory.
    pub templates: bool,
    /// Sync `imh/` directory.
    pub imh: bool,
}

impl Default for SyncCategories {
    fn default() -> Self {
        Self {
            config: true,
            menus: true,
            themes: true,
            shortcuts: true,
            cheat: true,
            layouts: true,
            notebooks: true,
            plugins: true,
            scripts: true,
            templates: true,
            imh: true,
        }
    }
}

/// Local-only per-config-directory sync settings (`<config_dir>/sync.yml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncConfig {
    /// Active sync backend kind.
    #[serde(default)]
    pub backend: SyncBackendKind,
    /// Base URL of the sync server (e.g. `http://homelab:2274`).
    pub url: String,
    /// Server account / user identifier.
    pub user: String,
    /// Named profile under `user` (default `"default"`).
    #[serde(default = "default_profile_name")]
    pub profile: String,
    /// Unique server-assigned device identifier.
    pub device_id: String,
    /// Human-readable device label (e.g. hostname).
    pub device_name: String,
    /// Whether to run a non-blocking background sync when launching BashMenu.
    #[serde(default)]
    pub sync_on_startup: bool,
    /// Periodic background sync interval in seconds while the TUI is open (`0` = disabled).
    #[serde(default)]
    pub auto_sync_interval_secs: u64,
    /// Trigger a debounced background sync after saving or deleting a note in the TUI.
    #[serde(default = "default_true")]
    pub sync_on_save: bool,
    /// Move remotely deleted non-notebook files into local `sync-trash/`.
    #[serde(default = "default_true")]
    pub trash_remote_deletes: bool,
    /// Category include toggles.
    #[serde(default)]
    pub categories: SyncCategories,
}

fn default_profile_name() -> String {
    "default".to_string()
}

fn default_true() -> bool {
    true
}

/// Health response returned by a [`SyncBackend`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerHealth {
    /// Service name (e.g. `"bmserver"`).
    pub service: String,
    /// Server software version.
    pub version: String,
    /// Protocol API version.
    pub api_version: u32,
}

/// Metadata for one tracked file in a [`SyncManifest`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncFileEntry {
    /// Normalized forward-slash relative path inside the config root.
    pub path: String,
    /// Lowercase hex SHA-256 digest of file contents.
    pub sha256: String,
    /// File length in bytes.
    pub size: u64,
    /// Last modification timestamp in UTC seconds since Unix epoch.
    pub mtime: u64,
    /// Optional stable UUID from YAML frontmatter (`notebooks/**/*.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note_id: Option<String>,
    /// Optional soft-delete tombstone timestamp (`notebooks/**/*.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleted_at: Option<String>,
    /// Whether Unix owner-executable bit (`+x`) is set (e.g. `scripts/*.sh`).
    #[serde(default, skip_serializing_if = "is_false")]
    pub executable: bool,
}

/// Snapshot of all syncable files in a profile directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncManifest {
    /// Manifest format version.
    #[serde(default = "default_manifest_version")]
    pub version: u32,
    /// Map of normalized relative path -> file metadata.
    #[serde(default)]
    pub entries: BTreeMap<String, SyncFileEntry>,
}

fn default_manifest_version() -> u32 {
    SYNC_MANIFEST_VERSION
}

impl Default for SyncManifest {
    fn default() -> Self {
        Self {
            version: SYNC_MANIFEST_VERSION,
            entries: BTreeMap::new(),
        }
    }
}

/// Which side won a 2-sided conflict resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictWinner {
    /// Local copy stayed canonical; remote copy saved as `.conflict-*`.
    Local,
    /// Remote copy became canonical; local copy saved as `.conflict-*`.
    Remote,
}

/// A single planned reconciliation operation produced by [`plan_sync`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncAction {
    /// Upload a new or modified local file to the remote backend.
    Upload {
        /// Relative path to upload.
        path: String,
        /// Optimistic concurrency precondition (`If-Match` / `If-None-Match`).
        condition: PutCondition,
    },
    /// Download a new or modified remote file to the local config directory.
    Download {
        /// Relative path to download.
        path: String,
        /// Whether downloaded file should be marked executable on Unix.
        executable: bool,
    },
    /// Rename a remote file in place (e.g. UUID-matched notebook rename).
    RenameRemote {
        /// Previous remote relative path.
        from: String,
        /// New remote relative path.
        to: String,
    },
    /// Rename a local file in place (e.g. UUID-matched notebook rename).
    RenameLocal {
        /// Previous local relative path.
        from: String,
        /// New local relative path.
        to: String,
    },
    /// Delete a file on the remote backend (deleted locally since last sync).
    DeleteRemote {
        /// Relative path to delete remotely.
        path: String,
        /// Expected remote SHA-256 for optimistic concurrency (`If-Match`).
        expected_remote_sha256: Option<String>,
    },
    /// Delete (or move to `sync-trash/`) a local file deleted remotely.
    DeleteLocal {
        /// Relative path to remove locally.
        path: String,
    },
    /// Resolve a 2-sided edit conflict without data loss.
    Conflict {
        /// Canonical relative path.
        path: String,
        /// Conflict copy path preserving the losing version.
        conflict_copy: String,
        /// Which side remains at `path`.
        winner: ConflictWinner,
        /// Previous remote SHA-256 for `If-Match` when uploading local winner.
        expected_remote_sha256: Option<String>,
        /// Whether remote winning copy should be marked executable on Unix.
        remote_executable: bool,
    },
}

/// Ordered set of sync operations computed by [`plan_sync`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncPlan {
    /// Actions to execute in order.
    pub actions: Vec<SyncAction>,
}

impl SyncPlan {
    /// Returns `true` if local and remote are already fully in sync.
    pub fn is_empty(&self) -> bool {
        self.actions.is_empty()
    }
}

/// Summary returned after executing (or dry-running) a sync pass.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncReport {
    /// Whether this run was a dry run (`--sync-status`).
    pub dry_run: bool,
    /// Number of files uploaded.
    pub uploaded: usize,
    /// Number of files downloaded.
    pub downloaded: usize,
    /// Number of remote renames performed.
    pub renamed_remote: usize,
    /// Number of local renames performed.
    pub renamed_local: usize,
    /// Number of remote files deleted.
    pub deleted_remote: usize,
    /// Number of local files deleted or trashed.
    pub deleted_local: usize,
    /// Number of conflicts preserved as `.conflict-*` copies.
    pub conflicts: usize,
    /// Planned actions executed (or previewed in dry-run mode).
    pub actions: Vec<SyncAction>,
}

/// Transport-agnostic backend contract for BashMenu profile synchronization.
pub trait SyncBackend {
    /// Checks server reachability and API compatibility.
    fn health(&self) -> Result<ServerHealth>;

    /// Fetches the current remote file manifest for the configured profile.
    fn manifest(&self) -> Result<SyncManifest>;

    /// Downloads raw bytes for `rel_path`.
    fn get_file(&self, rel_path: &str) -> Result<Vec<u8>>;

    /// Atomically uploads `bytes` to `rel_path`, enforcing `condition` and
    /// preserving the Unix executable flag when `executable` is `true`.
    fn put_file(
        &self,
        rel_path: &str,
        bytes: &[u8],
        condition: &PutCondition,
        executable: bool,
    ) -> Result<SyncFileEntry>;

    /// Atomically moves/renames a remote file from `from` to `to`.
    fn move_file(&self, from: &str, to: &str) -> Result<()>;

    /// Deletes a remote file, optionally guarded by `expected_sha256`.
    fn delete_file(&self, rel_path: &str, expected_sha256: Option<&str>) -> Result<()>;
}

/// Computes lowercase hex SHA-256 of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    finalize_sha256_hex(hasher)
}

/// Computes lowercase hex SHA-256 by streaming from `reader` in 8 KiB chunks.
pub fn sha256_hex_reader<R: Read>(mut reader: R) -> std::io::Result<(String, u64)> {
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 8192];
    let mut total = 0u64;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total += n as u64;
    }
    Ok((finalize_sha256_hex(hasher), total))
}

fn finalize_sha256_hex(hasher: Sha256) -> String {
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{:02x}", b);
    }
    out
}

/// Validates a `user` or `profile` identifier (`[A-Za-z0-9._-]`, 1..=64).
pub fn validate_sync_identifier(name: &str, label: &str) -> Result<()> {
    if name.is_empty() || name.len() > 64 {
        return Err(BashMenuError::Sync(format!(
            "{label} must be between 1 and 64 characters"
        )));
    }
    if name.starts_with('.') || name == "." || name == ".." {
        return Err(BashMenuError::Sync(format!(
            "{label} cannot start with '.'"
        )));
    }
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return Err(BashMenuError::Sync(format!(
            "{label} may only contain ASCII letters, digits, '.', '_', or '-'"
        )));
    }
    Ok(())
}

/// Returns `true` if a path is always excluded from BashMenu sync (case-
/// insensitive to protect macOS/Windows filesystems).
pub fn is_excluded_sync_path(rel_path: &str) -> bool {
    let segments: Vec<&str> = rel_path.split('/').collect();
    let first_lower = segments.first().copied().unwrap_or("").to_ascii_lowercase();
    if matches!(
        first_lower.as_str(),
        "assets" | "locales" | "fonts" | ".git" | ".install-meta" | "sync.yml" | ".sync-token"
    ) {
        return true;
    }

    let file_lower = segments.last().copied().unwrap_or("").to_ascii_lowercase();
    if file_lower.ends_with(".bak")
        || file_lower.ends_with(".swp")
        || file_lower.ends_with(".tmp")
        || file_lower == ".ds_store"
        || file_lower == "thumbs.db"
    {
        return true;
    }

    // Ignore dotfiles/dotdirs everywhere, allowing `.notebook.yml` strictly
    // as a leaf file inside `notebooks/`.
    let last_idx = segments.len().saturating_sub(1);
    for (idx, seg) in segments.iter().enumerate() {
        if seg.starts_with('.') {
            let is_valid_notebook_meta = idx == last_idx
                && first_lower == "notebooks"
                && seg.eq_ignore_ascii_case(".notebook.yml");
            if !is_valid_notebook_meta {
                return true;
            }
        }
    }

    false
}

/// Validates a normalized forward-slash relative sync path against traversal,
/// absolute paths, control characters, colons, and always-excluded roots.
pub fn validate_sync_rel_path(rel: &str) -> Result<()> {
    if rel.is_empty() {
        return Err(BashMenuError::Sync("sync path cannot be empty".into()));
    }
    if rel.len() > 1024 {
        return Err(BashMenuError::Sync(
            "sync path exceeds maximum length (1024)".into(),
        ));
    }
    if rel.starts_with('/') || rel.ends_with('/') || rel.contains('\\') || rel.contains(':') {
        return Err(BashMenuError::Sync(format!(
            "invalid sync path '{rel}': must be a clean relative forward-slash path"
        )));
    }
    if rel.bytes().any(|b| b == 0 || b < 0x20 || b == 0x7f) {
        return Err(BashMenuError::Sync(format!(
            "invalid sync path '{rel}': contains control characters"
        )));
    }
    for seg in rel.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err(BashMenuError::Sync(format!(
                "invalid sync path '{rel}': contains empty or traversal segment"
            )));
        }
    }
    if is_excluded_sync_path(rel) {
        return Err(BashMenuError::Sync(format!(
            "sync path '{rel}' is excluded from synchronization"
        )));
    }
    Ok(())
}

/// Returns `true` when `rel_path` matches the enabled `categories`.
pub fn matches_sync_categories(rel_path: &str, categories: &SyncCategories) -> bool {
    if is_excluded_sync_path(rel_path) {
        return false;
    }
    if let Some((top, _rest)) = rel_path.split_once('/') {
        match top {
            "cheat" => categories.cheat,
            "layouts" => categories.layouts,
            "notebooks" => categories.notebooks,
            "plugins" => categories.plugins,
            "scripts" => categories.scripts,
            "templates" => categories.templates,
            "imh" => categories.imh,
            _ => false,
        }
    } else {
        match rel_path {
            "bashmenu.yml" => categories.config,
            "bashmenu.themes" => categories.themes,
            "shortcuts.yml" => categories.shortcuts,
            "cheat.yml" => categories.cheat,
            other if other.ends_with(".mnu") => categories.menus,
            _ => false,
        }
    }
}

/// Returns `true` if `url` is HTTPS, loopback, or on a Tailscale Tailnet
/// (`100.64.0.0/10`, `fd7a:115c:a1e0::/48`, or `*.ts.net`).
pub fn is_encrypted_or_local_url(url: &str) -> bool {
    let trimmed = url.trim();
    let lower_scheme = trimmed.to_ascii_lowercase();
    if lower_scheme.starts_with("https://") {
        return true;
    }
    if !lower_scheme.starts_with("http://") {
        return false;
    }
    let rest = &trimmed[7..];
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    let host = if let Some(bracketed) = host_port.strip_prefix('[') {
        bracketed.split(']').next().unwrap_or("")
    } else {
        host_port.split(':').next().unwrap_or("")
    };
    let host_lower = host.to_ascii_lowercase();
    if host_lower == "localhost" || host_lower.ends_with(".ts.net") {
        return true;
    }
    if let Ok(ip) = host_lower.parse::<Ipv4Addr>() {
        let [a, b, _, _] = ip.octets();
        return ip.is_loopback() || (a == 100 && (64..=127).contains(&b));
    }
    if let Ok(ip6) = host_lower.parse::<Ipv6Addr>() {
        if ip6.is_loopback() {
            return true;
        }
        if let Some(v4) = ip6.to_ipv4_mapped() {
            let [a, b, _, _] = v4.octets();
            if v4.is_loopback() || (a == 100 && (64..=127).contains(&b)) {
                return true;
            }
        }
        // Tailscale IPv6 ULA prefix: fd7a:115c:a1e0::/48
        let segs = ip6.segments();
        if segs[0] == 0xfd7a && segs[1] == 0x115c && segs[2] == 0xa1e0 {
            return true;
        }
    }
    false
}

/// Atomically writes `bytes` to `path` via a same-directory temp file
/// created with `create_new(true)` + initial Unix mode (`0600`, `0755`, or
/// `0644`), `sync_all()`, and rename.
pub fn atomic_write_file(path: &Path, bytes: &[u8], mode_0600: bool) -> Result<()> {
    let mode = if mode_0600 { 0o600 } else { 0o644 };
    atomic_write_file_mode(path, bytes, mode)
}

/// Atomically writes `bytes` to `path` with explicit Unix file mode `unix_mode`.
pub fn atomic_write_file_mode(path: &Path, bytes: &[u8], unix_mode: u32) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| io_err(parent, e))?;
    }
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let fname = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("syncfile");
    let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_path = parent.join(format!(".{fname}.{}.{seq}.tmp", std::process::id()));

    let write_res = (|| -> std::io::Result<()> {
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(unix_mode);
        }
        #[cfg(not(unix))]
        let _ = unix_mode;
        let mut f = opts.open(&tmp_path)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        Ok(())
    })();

    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(io_err(&tmp_path, e));
    }

    if let Err(e) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(io_err(path, e));
    }

    Ok(())
}

/// Rejects any symlink component along `rel_path` inside `root`.
fn reject_local_symlinks(root: &Path, rel_path: &str) -> Result<()> {
    let mut cur = root.to_path_buf();
    for seg in rel_path.split('/') {
        cur.push(seg);
        if let Ok(meta) = fs::symlink_metadata(&cur) {
            if meta.file_type().is_symlink() {
                return Err(BashMenuError::Sync(format!(
                    "refusing to sync through symlink '{}'",
                    cur.display()
                )));
            }
        }
    }
    Ok(())
}

/// Returns `true` if `<config_dir>/sync.yml` exists on disk.
pub fn has_sync_config(config_dir: &Path) -> bool {
    config_dir.join(SYNC_CONFIG_FILE).is_file()
}

/// Loads `<config_dir>/sync.yml` if present, returning `Ok(None)` when absent.
pub fn load_sync_config_if_present(config_dir: &Path) -> Result<Option<SyncConfig>> {
    if !has_sync_config(config_dir) {
        return Ok(None);
    }
    load_sync_config(config_dir).map(Some)
}

/// Loads `<config_dir>/sync.yml` if present.
pub fn load_sync_config(config_dir: &Path) -> Result<SyncConfig> {
    let path = config_dir.join(SYNC_CONFIG_FILE);
    let content = fs::read_to_string(&path).map_err(|e| {
        BashMenuError::Sync(format!(
            "Could not read {}: {e} (run `bm --sync-init <url>` first)",
            path.display()
        ))
    })?;
    let cfg: SyncConfig = serde_saphyr::from_str(&content)
        .map_err(|e| BashMenuError::Sync(format!("Invalid {}: {e}", path.display())))?;
    validate_sync_identifier(&cfg.user, "user")?;
    validate_sync_identifier(&cfg.profile, "profile")?;
    Ok(cfg)
}

/// Saves `<config_dir>/sync.yml` atomically (respects `--no-save`).
pub fn save_sync_config(config_dir: &Path, cfg: &SyncConfig) -> Result<()> {
    if is_no_save_mode() {
        return Err(BashMenuError::NoSaveMode);
    }
    validate_sync_identifier(&cfg.user, "user")?;
    validate_sync_identifier(&cfg.profile, "profile")?;
    let yaml = serde_saphyr::to_string(cfg)
        .map_err(|e| BashMenuError::Sync(format!("Failed to serialize sync.yml: {e}")))?;
    let header = "# BashMenu-RS local sync configuration (never synced)\n";
    let body = format!("{header}{yaml}");
    atomic_write_file(&config_dir.join(SYNC_CONFIG_FILE), body.as_bytes(), false)
}

/// Loads the device bearer token from `<config_dir>/.sync-token`.
pub fn load_sync_token(config_dir: &Path) -> Result<String> {
    let path = config_dir.join(SYNC_TOKEN_FILE);
    let raw = fs::read_to_string(&path).map_err(|e| {
        BashMenuError::Sync(format!(
            "Could not read {}: {e} (run `bm --sync-init <url>` to pair)",
            path.display()
        ))
    })?;
    let token = raw.trim().to_string();
    if token.is_empty() {
        return Err(BashMenuError::Sync(format!(
            "{} is empty (run `bm --sync-init <url>` to re-pair)",
            path.display()
        )));
    }
    Ok(token)
}

/// Saves the device bearer token to `<config_dir>/.sync-token` (`0600`).
pub fn save_sync_token(config_dir: &Path, token: &str) -> Result<()> {
    if is_no_save_mode() {
        return Err(BashMenuError::NoSaveMode);
    }
    let content = format!("{}\n", token.trim());
    atomic_write_file(&config_dir.join(SYNC_TOKEN_FILE), content.as_bytes(), true)
}

/// Resolves the base cache directory (`$XDG_CACHE_HOME/bashmenu` or
/// `~/.cache/bashmenu`).
pub fn resolve_sync_cache_root() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CACHE_HOME") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join("bashmenu");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        if !home.trim().is_empty() {
            return PathBuf::from(home).join(".cache").join("bashmenu");
        }
    }
    #[cfg(windows)]
    if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
        if !local_app.trim().is_empty() {
            return PathBuf::from(local_app).join("bashmenu").join("cache");
        }
    }
    std::env::temp_dir().join("bashmenu-cache")
}

/// Computes a collision-free 24-hex-char profile key isolating multiple local
/// config directories, servers, users, and profiles on the same machine.
pub fn sync_profile_cache_key(config_dir: &Path, cfg: &SyncConfig) -> String {
    let canon = fs::canonicalize(config_dir).unwrap_or_else(|_| config_dir.to_path_buf());
    let norm_url = cfg.url.trim().trim_end_matches('/').to_ascii_lowercase();
    let key_material = format!(
        "{}\0{}\0{}\0{}",
        canon.to_string_lossy(),
        norm_url,
        cfg.user,
        cfg.profile
    );
    let digest = sha256_hex(key_material.as_bytes());
    digest[..24].to_string()
}

/// Computes the local base-manifest cache path for `(config_dir, cfg)`.
pub fn sync_state_cache_path(config_dir: &Path, cfg: &SyncConfig) -> PathBuf {
    let key = sync_profile_cache_key(config_dir, cfg);
    resolve_sync_cache_root()
        .join("sync")
        .join(format!("{key}.json"))
}

/// Loads the last-synced base manifest from `cache_path` (empty if absent).
pub fn load_base_manifest(cache_path: &Path) -> Result<SyncManifest> {
    if !cache_path.exists() {
        return Ok(SyncManifest::default());
    }
    let raw = fs::read_to_string(cache_path).map_err(|e| io_err(cache_path, e))?;
    let manifest: SyncManifest = serde_json::from_str(&raw).map_err(|e| {
        BashMenuError::Sync(format!(
            "Corrupted sync state cache {}: {e}",
            cache_path.display()
        ))
    })?;
    Ok(manifest)
}

/// Saves the updated last-synced base manifest atomically.
pub fn save_base_manifest(cache_path: &Path, manifest: &SyncManifest) -> Result<()> {
    if is_no_save_mode() {
        return Err(BashMenuError::NoSaveMode);
    }
    let json = serde_json::to_vec_pretty(manifest)
        .map_err(|e| BashMenuError::Sync(format!("Failed to serialize sync manifest: {e}")))?;
    atomic_write_file(cache_path, &json, true)
}

/// Scans `root` recursively and builds a [`SyncManifest`].
///
/// When `categories` is `Some`, filters entries by enabled categories.
/// When `categories` is `None`, includes all valid non-excluded syncable
/// files (used by `bmserver` to build the profile manifest).
/// Symlinks are skipped to prevent directory traversal escapes.
pub fn scan_directory_manifest(
    root: &Path,
    categories: Option<&SyncCategories>,
) -> Result<SyncManifest> {
    let mut manifest = SyncManifest::default();
    if !root.exists() {
        return Ok(manifest);
    }
    scan_dir_recursive(root, root, categories, &mut manifest.entries)?;
    Ok(manifest)
}

fn scan_dir_recursive(
    root: &Path,
    current: &Path,
    categories: Option<&SyncCategories>,
    out: &mut BTreeMap<String, SyncFileEntry>,
) -> Result<()> {
    let entries = fs::read_dir(current).map_err(|e| io_err(current, e))?;
    for entry in entries {
        let entry = entry.map_err(|e| io_err(current, e))?;
        let file_type = entry.file_type().map_err(|e| io_err(entry.path(), e))?;
        if file_type.is_symlink() {
            continue;
        }
        let full_path = entry.path();
        let Ok(rel_os) = full_path.strip_prefix(root) else {
            continue;
        };
        let mut parts = Vec::new();
        let mut valid_utf8 = true;
        for comp in rel_os.components() {
            if let Some(s) = comp.as_os_str().to_str() {
                parts.push(s);
            } else {
                valid_utf8 = false;
                break;
            }
        }
        if !valid_utf8 || parts.is_empty() {
            continue;
        }
        let rel = parts.join("/");
        if is_excluded_sync_path(&rel) {
            continue;
        }
        if file_type.is_dir() {
            if let Some(cats) = categories {
                if parts.len() == 1 && !dir_enabled_in_categories(parts[0], cats) {
                    continue;
                }
            }
            scan_dir_recursive(root, &full_path, categories, out)?;
        } else if file_type.is_file() {
            if validate_sync_rel_path(&rel).is_err() {
                continue;
            }
            if let Some(cats) = categories {
                if !matches_sync_categories(&rel, cats) {
                    continue;
                }
            }
            let entry_meta = build_file_entry(&full_path, &rel)?;
            out.insert(rel, entry_meta);
        }
    }
    Ok(())
}

fn dir_enabled_in_categories(top_dir: &str, cats: &SyncCategories) -> bool {
    match top_dir {
        "cheat" => cats.cheat,
        "layouts" => cats.layouts,
        "notebooks" => cats.notebooks,
        "plugins" => cats.plugins,
        "scripts" => cats.scripts,
        "templates" => cats.templates,
        "imh" => cats.imh,
        _ => false,
    }
}

/// Builds a [`SyncFileEntry`] from a file on disk using streaming SHA-256
/// (8 KiB buffer — never loads multi-megabyte files into RAM).
pub fn build_file_entry(full_path: &Path, rel: &str) -> Result<SyncFileEntry> {
    let meta = fs::metadata(full_path).map_err(|e| io_err(full_path, e))?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);

    #[cfg(unix)]
    let executable = {
        use std::os::unix::fs::PermissionsExt;
        (meta.permissions().mode() & 0o111) != 0
    };
    #[cfg(not(unix))]
    let executable = false;

    let file = fs::File::open(full_path).map_err(|e| io_err(full_path, e))?;
    let (sha256, size) =
        sha256_hex_reader(BufReader::new(file)).map_err(|e| io_err(full_path, e))?;

    let (note_id, deleted_at) = if rel.starts_with("notebooks/") && rel.ends_with(".md") {
        // Read only the first 16 KiB to parse YAML frontmatter cleanly.
        let mut prefix = Vec::new();
        if let Ok(f) = fs::File::open(full_path) {
            let _ = f.take(16 * 1024).read_to_end(&mut prefix);
        }
        extract_note_sync_fields(rel, &prefix)
    } else {
        (None, None)
    };

    Ok(SyncFileEntry {
        path: rel.to_string(),
        sha256,
        size,
        mtime,
        note_id,
        deleted_at,
        executable,
    })
}

fn extract_note_sync_fields(rel: &str, bytes: &[u8]) -> (Option<String>, Option<String>) {
    if !rel.starts_with("notebooks/") || !rel.ends_with(".md") {
        return (None, None);
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return (None, None);
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Some(after_open) = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))
    else {
        return (None, None);
    };
    let Some(end_idx) = after_open
        .find("\n---\n")
        .or_else(|| after_open.find("\n---\r\n"))
        .or_else(|| {
            if after_open.ends_with("\n---") {
                Some(after_open.len() - 4)
            } else {
                None
            }
        })
    else {
        return (None, None);
    };
    let fm_str = &after_open[..end_idx];
    let Ok(raw_map) = serde_saphyr::from_str::<BTreeMap<String, serde_json::Value>>(fm_str) else {
        return (None, None);
    };
    let note_id = raw_map
        .get("id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let deleted_at = raw_map
        .get("deleted_at")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    (note_id, deleted_at)
}

/// Rewrites `id:` in YAML frontmatter of a notebook conflict copy with a
/// fresh UUID v4 so conflict copies never duplicate a live note's `id`.
fn rewrite_note_conflict_uuid(rel_path: &str, bytes: &[u8]) -> Vec<u8> {
    if !rel_path.starts_with("notebooks/") || !rel_path.ends_with(".md") {
        return bytes.to_vec();
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return bytes.to_vec();
    };
    let (bom, stripped) = match text.strip_prefix('\u{feff}') {
        Some(rest) => ("\u{feff}", rest),
        None => ("", text),
    };
    let (open_delim, after_open) = if let Some(r) = stripped.strip_prefix("---\r\n") {
        ("---\r\n", r)
    } else if let Some(r) = stripped.strip_prefix("---\n") {
        ("---\n", r)
    } else {
        return bytes.to_vec();
    };
    let Some(end_idx) = after_open
        .find("\n---\n")
        .or_else(|| after_open.find("\n---\r\n"))
        .or_else(|| {
            if after_open.ends_with("\n---") {
                Some(after_open.len() - 4)
            } else {
                None
            }
        })
    else {
        return bytes.to_vec();
    };
    let fm_str = &after_open[..end_idx];
    let rest = &after_open[end_idx..];
    let new_id = generate_note_id();
    let mut replaced = false;
    let mut new_fm = String::with_capacity(fm_str.len() + 48);
    for (i, line) in fm_str.lines().enumerate() {
        if i > 0 {
            new_fm.push('\n');
        }
        if !replaced && line.starts_with("id:") {
            new_fm.push_str(&format!("id: {new_id}"));
            replaced = true;
        } else {
            new_fm.push_str(line);
        }
    }
    if !replaced {
        return bytes.to_vec();
    }
    format!("{bom}{open_delim}{new_fm}{rest}").into_bytes()
}

/// Formats a UTC timestamp `YYYYMMDD-HHMMSS` for conflict copies and trash.
pub fn utc_compact_timestamp(now: SystemTime) -> String {
    let secs = now
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (y, m, d, hh, mm, ss) = unix_secs_to_ymd_hms(secs);
    format!("{y:04}{m:02}{d:02}-{hh:02}{mm:02}{ss:02}")
}

fn unix_secs_to_ymd_hms(secs: u64) -> (i64, u32, u32, u32, u32, u32) {
    let days = (secs / 86_400) as i64;
    let rem = (secs % 86_400) as u32;
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let ss = rem % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m as u32, d as u32, hh, mm, ss)
}

/// Builds a conflict copy relative path preserving directory and extension.
pub fn conflict_copy_path(rel_path: &str, stamp: &str) -> String {
    let (dir, fname) = match rel_path.rsplit_once('/') {
        Some((d, f)) => (Some(d), f),
        None => (None, rel_path),
    };
    let conflict_name = match fname.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem}.conflict-{stamp}.{ext}"),
        _ => format!("{fname}.conflict-{stamp}"),
    };
    match dir {
        Some(d) => format!("{d}/{conflict_name}"),
        None => conflict_name,
    }
}

fn unique_conflict_copy_path(
    rel_path: &str,
    stamp: &str,
    local: &SyncManifest,
    remote: &SyncManifest,
    reserved: &mut BTreeSet<String>,
) -> String {
    let base_candidate = conflict_copy_path(rel_path, stamp);
    if !local.entries.contains_key(&base_candidate)
        && !remote.entries.contains_key(&base_candidate)
        && !reserved.contains(&base_candidate)
    {
        reserved.insert(base_candidate.clone());
        return base_candidate;
    }
    for idx in 2..10_000u32 {
        let numbered = conflict_copy_path(rel_path, &format!("{stamp}-{idx}"));
        if !local.entries.contains_key(&numbered)
            && !remote.entries.contains_key(&numbered)
            && !reserved.contains(&numbered)
        {
            reserved.insert(numbered.clone());
            return numbered;
        }
    }
    reserved.insert(base_candidate.clone());
    base_candidate
}

/// Returns a map of `note_id -> entry` containing ONLY UUIDs that appear
/// uniquely (count == 1) in `manifest`, preventing duplicate-UUID rename bugs.
fn unique_notes_by_id(manifest: &SyncManifest) -> BTreeMap<&str, &SyncFileEntry> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for entry in manifest.entries.values() {
        if let Some(ref id) = entry.note_id {
            *counts.entry(id.as_str()).or_insert(0) += 1;
        }
    }
    let mut unique = BTreeMap::new();
    for entry in manifest.entries.values() {
        if let Some(ref id) = entry.note_id {
            if counts.get(id.as_str()) == Some(&1) {
                unique.insert(id.as_str(), entry);
            }
        }
    }
    unique
}

/// Computes a 3-way reconciliation [`SyncPlan`] from `local`, `base` (last
/// synced), and `remote` manifests.
///
/// Phase A detects unique-UUID notebook renames (plus sibling attachments)
/// while still emitting [`SyncAction::Conflict`] if both sides edited the
/// note content concurrently. Phase B reconciles all remaining paths.
pub fn plan_sync(
    local: &SyncManifest,
    base: &SyncManifest,
    remote: &SyncManifest,
    conflict_stamp: &str,
) -> SyncPlan {
    let mut actions = Vec::new();
    let mut handled: BTreeSet<String> = BTreeSet::new();
    let mut reserved_conflicts: BTreeSet<String> = BTreeSet::new();

    // Phase A: UUID-aware notebook rename detection (unique UUIDs only).
    let base_by_id = unique_notes_by_id(base);
    let local_by_id = unique_notes_by_id(local);
    let remote_by_id = unique_notes_by_id(remote);

    for (id, base_entry) in &base_by_id {
        let base_path = &base_entry.path;
        let (Some(l), Some(r)) = (local_by_id.get(id).copied(), remote_by_id.get(id).copied())
        else {
            continue;
        };

        if l.path != *base_path && r.path == *base_path {
            // Renamed locally, untouched path remotely.
            if !remote.entries.contains_key(&l.path) {
                actions.push(SyncAction::RenameRemote {
                    from: r.path.clone(),
                    to: l.path.clone(),
                });
                handled.insert(r.path.clone());
                handled.insert(l.path.clone());
                plan_attachment_renames(
                    &r.path,
                    &l.path,
                    local,
                    base,
                    remote,
                    true,
                    conflict_stamp,
                    &mut actions,
                    &mut handled,
                    &mut reserved_conflicts,
                );
                let local_edited = l.sha256 != base_entry.sha256;
                let remote_edited = r.sha256 != base_entry.sha256;
                if l.sha256 != r.sha256 {
                    match (local_edited, remote_edited) {
                        (true, false) => actions.push(SyncAction::Upload {
                            path: l.path.clone(),
                            condition: PutCondition::IfMatch(r.sha256.clone()),
                        }),
                        (false, true) => actions.push(SyncAction::Download {
                            path: l.path.clone(),
                            executable: r.executable,
                        }),
                        _ => {
                            let winner = if l.mtime > r.mtime {
                                ConflictWinner::Local
                            } else {
                                ConflictWinner::Remote
                            };
                            let copy = unique_conflict_copy_path(
                                &l.path,
                                conflict_stamp,
                                local,
                                remote,
                                &mut reserved_conflicts,
                            );
                            actions.push(SyncAction::Conflict {
                                path: l.path.clone(),
                                conflict_copy: copy,
                                winner,
                                expected_remote_sha256: Some(r.sha256.clone()),
                                remote_executable: r.executable,
                            });
                        }
                    }
                }
            }
        } else if r.path != *base_path && l.path == *base_path {
            // Renamed remotely, untouched path locally.
            if !local.entries.contains_key(&r.path) {
                actions.push(SyncAction::RenameLocal {
                    from: l.path.clone(),
                    to: r.path.clone(),
                });
                handled.insert(l.path.clone());
                handled.insert(r.path.clone());
                plan_attachment_renames(
                    &l.path,
                    &r.path,
                    remote,
                    base,
                    local,
                    false,
                    conflict_stamp,
                    &mut actions,
                    &mut handled,
                    &mut reserved_conflicts,
                );
                let local_edited = l.sha256 != base_entry.sha256;
                let remote_edited = r.sha256 != base_entry.sha256;
                if l.sha256 != r.sha256 {
                    match (local_edited, remote_edited) {
                        (true, false) => actions.push(SyncAction::Upload {
                            path: r.path.clone(),
                            condition: PutCondition::IfMatch(r.sha256.clone()),
                        }),
                        (false, true) => actions.push(SyncAction::Download {
                            path: r.path.clone(),
                            executable: r.executable,
                        }),
                        _ => {
                            let winner = if l.mtime > r.mtime {
                                ConflictWinner::Local
                            } else {
                                ConflictWinner::Remote
                            };
                            let copy = unique_conflict_copy_path(
                                &r.path,
                                conflict_stamp,
                                local,
                                remote,
                                &mut reserved_conflicts,
                            );
                            actions.push(SyncAction::Conflict {
                                path: r.path.clone(),
                                conflict_copy: copy,
                                winner,
                                expected_remote_sha256: Some(r.sha256.clone()),
                                remote_executable: r.executable,
                            });
                        }
                    }
                }
            }
        }
    }

    // Phase B: Per-path 3-way reconciliation for all remaining paths.
    let mut all_paths: BTreeSet<String> = BTreeSet::new();
    all_paths.extend(local.entries.keys().cloned());
    all_paths.extend(base.entries.keys().cloned());
    all_paths.extend(remote.entries.keys().cloned());

    for path in all_paths {
        if handled.contains(&path) {
            continue;
        }
        let l = local.entries.get(&path);
        let b = base.entries.get(&path);
        let r = remote.entries.get(&path);

        match (l, b, r) {
            (Some(le), _, Some(re)) if le.sha256 == re.sha256 => {}
            (None, _, None) => {}

            (Some(_), None, None) => {
                actions.push(SyncAction::Upload {
                    path,
                    condition: PutCondition::IfNoneMatch,
                });
            }
            (Some(le), Some(be), None) => {
                if le.sha256 == be.sha256 {
                    actions.push(SyncAction::DeleteLocal { path });
                } else {
                    actions.push(SyncAction::Upload {
                        path,
                        condition: PutCondition::IfNoneMatch,
                    });
                }
            }

            (None, None, Some(re)) => {
                actions.push(SyncAction::Download {
                    path,
                    executable: re.executable,
                });
            }
            (None, Some(be), Some(re)) => {
                if re.sha256 == be.sha256 {
                    actions.push(SyncAction::DeleteRemote {
                        path,
                        expected_remote_sha256: Some(re.sha256.clone()),
                    });
                } else {
                    actions.push(SyncAction::Download {
                        path,
                        executable: re.executable,
                    });
                }
            }

            (Some(le), Some(be), Some(re)) => {
                let local_changed = le.sha256 != be.sha256;
                let remote_changed = re.sha256 != be.sha256;
                match (local_changed, remote_changed) {
                    (true, false) => actions.push(SyncAction::Upload {
                        path,
                        condition: PutCondition::IfMatch(re.sha256.clone()),
                    }),
                    (false, true) => actions.push(SyncAction::Download {
                        path,
                        executable: re.executable,
                    }),
                    _ => {
                        let winner = if le.mtime > re.mtime {
                            ConflictWinner::Local
                        } else {
                            ConflictWinner::Remote
                        };
                        let copy = unique_conflict_copy_path(
                            &path,
                            conflict_stamp,
                            local,
                            remote,
                            &mut reserved_conflicts,
                        );
                        actions.push(SyncAction::Conflict {
                            path,
                            conflict_copy: copy,
                            winner,
                            expected_remote_sha256: Some(re.sha256.clone()),
                            remote_executable: re.executable,
                        });
                    }
                }
            }
            (Some(le), None, Some(re)) => {
                let winner = if le.mtime > re.mtime {
                    ConflictWinner::Local
                } else {
                    ConflictWinner::Remote
                };
                let copy = unique_conflict_copy_path(
                    &path,
                    conflict_stamp,
                    local,
                    remote,
                    &mut reserved_conflicts,
                );
                actions.push(SyncAction::Conflict {
                    path,
                    conflict_copy: copy,
                    winner,
                    expected_remote_sha256: Some(re.sha256.clone()),
                    remote_executable: re.executable,
                });
            }
        }
    }

    SyncPlan { actions }
}

/// Detects sibling `attachments/<old_slug>/...` renames when a notebook note
/// moves, and reconciles content divergence if an attachment was also edited.
#[allow(clippy::too_many_arguments)]
fn plan_attachment_renames(
    old_note_path: &str,
    new_note_path: &str,
    moved_side: &SyncManifest,
    base: &SyncManifest,
    target_side: &SyncManifest,
    rename_remote: bool,
    conflict_stamp: &str,
    actions: &mut Vec<SyncAction>,
    handled: &mut BTreeSet<String>,
    reserved_conflicts: &mut BTreeSet<String>,
) {
    let (Some((old_dir, old_file)), Some((new_dir, new_file))) = (
        old_note_path.rsplit_once('/'),
        new_note_path.rsplit_once('/'),
    ) else {
        return;
    };
    let old_slug = note_slug_from_filename(old_file);
    let new_slug = note_slug_from_filename(new_file);
    if old_dir == new_dir && old_slug == new_slug {
        return;
    }
    let old_prefix = format!("{old_dir}/{ATTACHMENTS_DIR_NAME}/{old_slug}/");
    let new_prefix = format!("{new_dir}/{ATTACHMENTS_DIR_NAME}/{new_slug}/");

    for (target_path, target_entry) in &target_side.entries {
        if let Some(rest) = target_path.strip_prefix(&old_prefix) {
            let new_att = format!("{new_prefix}{rest}");
            if let Some(moved_entry) = moved_side.entries.get(&new_att) {
                if !target_side.entries.contains_key(&new_att) {
                    if rename_remote {
                        actions.push(SyncAction::RenameRemote {
                            from: target_path.clone(),
                            to: new_att.clone(),
                        });
                    } else {
                        actions.push(SyncAction::RenameLocal {
                            from: target_path.clone(),
                            to: new_att.clone(),
                        });
                    }
                    handled.insert(target_path.clone());
                    handled.insert(new_att.clone());

                    if moved_entry.sha256 != target_entry.sha256 {
                        let base_sha = base.entries.get(target_path).map(|e| e.sha256.as_str());
                        let (loc_entry, rem_entry) = if rename_remote {
                            (moved_entry, target_entry)
                        } else {
                            (target_entry, moved_entry)
                        };
                        let loc_changed = base_sha != Some(loc_entry.sha256.as_str());
                        let rem_changed = base_sha != Some(rem_entry.sha256.as_str());
                        match (loc_changed, rem_changed) {
                            (true, false) => actions.push(SyncAction::Upload {
                                path: new_att,
                                condition: PutCondition::IfMatch(rem_entry.sha256.clone()),
                            }),
                            (false, true) => actions.push(SyncAction::Download {
                                path: new_att,
                                executable: rem_entry.executable,
                            }),
                            _ => {
                                let winner = if loc_entry.mtime > rem_entry.mtime {
                                    ConflictWinner::Local
                                } else {
                                    ConflictWinner::Remote
                                };
                                let (loc_m, rem_m) = if rename_remote {
                                    (moved_side, target_side)
                                } else {
                                    (target_side, moved_side)
                                };
                                let copy = unique_conflict_copy_path(
                                    &new_att,
                                    conflict_stamp,
                                    loc_m,
                                    rem_m,
                                    reserved_conflicts,
                                );
                                actions.push(SyncAction::Conflict {
                                    path: new_att,
                                    conflict_copy: copy,
                                    winner,
                                    expected_remote_sha256: Some(rem_entry.sha256.clone()),
                                    remote_executable: rem_entry.executable,
                                });
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Executes a full 3-way sync (or dry-run preview when `dry_run` is `true`).
///
/// Updates the base manifest incrementally as each action completes so
/// mid-sync local edits are never swallowed and partial progress is preserved.
pub fn execute_sync(
    config_dir: &Path,
    cfg: &SyncConfig,
    backend: &dyn SyncBackend,
    dry_run: bool,
) -> Result<SyncReport> {
    if !dry_run && is_no_save_mode() {
        return Err(BashMenuError::NoSaveMode);
    }

    let profile_key = sync_profile_cache_key(config_dir, cfg);
    let cache_path = sync_state_cache_path(config_dir, cfg);
    let local = scan_directory_manifest(config_dir, Some(&cfg.categories))?;
    let mut base = load_base_manifest(&cache_path)?;
    let remote_raw = backend.manifest()?;

    let mut remote = SyncManifest::default();
    for (k, v) in remote_raw.entries {
        if validate_sync_rel_path(&k).is_ok() && matches_sync_categories(&k, &cfg.categories) {
            remote.entries.insert(k, v);
        }
    }

    let stamp = utc_compact_timestamp(SystemTime::now());
    let plan = plan_sync(&local, &base, &remote, &stamp);

    let mut report = SyncReport {
        dry_run,
        actions: plan.actions.clone(),
        ..Default::default()
    };

    for action in &plan.actions {
        match action {
            SyncAction::Upload { .. } => report.uploaded += 1,
            SyncAction::Download { .. } => report.downloaded += 1,
            SyncAction::RenameRemote { .. } => report.renamed_remote += 1,
            SyncAction::RenameLocal { .. } => report.renamed_local += 1,
            SyncAction::DeleteRemote { .. } => report.deleted_remote += 1,
            SyncAction::DeleteLocal { .. } => report.deleted_local += 1,
            SyncAction::Conflict { .. } => report.conflicts += 1,
        }
    }

    if dry_run {
        return Ok(report);
    }

    // Seed unchanged files that match on both sides into `base`.
    for (k, le) in &local.entries {
        if let Some(re) = remote.entries.get(k) {
            if le.sha256 == re.sha256 {
                base.entries.insert(k.clone(), le.clone());
            }
        }
    }

    let trash_root = resolve_sync_cache_root()
        .join("sync-trash")
        .join(&profile_key)
        .join(&stamp);

    let exec_result: Result<()> = (|| {
        for action in &plan.actions {
            match action {
                SyncAction::Upload { path, condition } => {
                    reject_local_symlinks(config_dir, path)?;
                    let p = config_dir.join(path);
                    let bytes = fs::read(&p).map_err(|e| io_err(&p, e))?;
                    let exec = is_local_executable(&p);
                    let entry = backend.put_file(path, &bytes, condition, exec)?;
                    base.entries.insert(path.clone(), entry);
                }
                SyncAction::Download { path, executable } => {
                    reject_local_symlinks(config_dir, path)?;
                    let bytes = backend.get_file(path)?;
                    let mode = if *executable { 0o755 } else { 0o644 };
                    let dst = config_dir.join(path);
                    atomic_write_file_mode(&dst, &bytes, mode)?;
                    let entry = build_file_entry(&dst, path)?;
                    base.entries.insert(path.clone(), entry);
                }
                SyncAction::RenameRemote { from, to } => {
                    backend.move_file(from, to)?;
                    if let Some(mut entry) = base.entries.remove(from) {
                        entry.path = to.clone();
                        base.entries.insert(to.clone(), entry);
                    }
                }
                SyncAction::RenameLocal { from, to } => {
                    reject_local_symlinks(config_dir, from)?;
                    reject_local_symlinks(config_dir, to)?;
                    let src = config_dir.join(from);
                    let dst = config_dir.join(to);
                    if let Some(parent) = dst.parent() {
                        fs::create_dir_all(parent).map_err(|e| io_err(parent, e))?;
                    }
                    fs::rename(&src, &dst).map_err(|e| io_err(&dst, e))?;
                    cleanup_empty_parents(config_dir, src.parent());
                    if let Some(mut entry) = base.entries.remove(from) {
                        entry.path = to.clone();
                        base.entries.insert(to.clone(), entry);
                    }
                }
                SyncAction::DeleteRemote {
                    path,
                    expected_remote_sha256,
                } => {
                    backend.delete_file(path, expected_remote_sha256.as_deref())?;
                    base.entries.remove(path);
                }
                SyncAction::DeleteLocal { path } => {
                    reject_local_symlinks(config_dir, path)?;
                    let target = config_dir.join(path);
                    if target.exists() {
                        let is_notebook = path.starts_with("notebooks/");
                        if cfg.trash_remote_deletes && !is_notebook {
                            let trash_dest = trash_root.join(path);
                            if let Some(parent) = trash_dest.parent() {
                                fs::create_dir_all(parent).map_err(|e| io_err(parent, e))?;
                            }
                            if fs::rename(&target, &trash_dest).is_err() {
                                let bytes = fs::read(&target).map_err(|e| io_err(&target, e))?;
                                atomic_write_file(&trash_dest, &bytes, true)?;
                                fs::remove_file(&target).map_err(|e| io_err(&target, e))?;
                            }
                        } else {
                            fs::remove_file(&target).map_err(|e| io_err(&target, e))?;
                        }
                        cleanup_empty_parents(config_dir, target.parent());
                    }
                    base.entries.remove(path);
                }
                SyncAction::Conflict {
                    path,
                    conflict_copy,
                    winner,
                    expected_remote_sha256,
                    remote_executable,
                } => {
                    reject_local_symlinks(config_dir, path)?;
                    reject_local_symlinks(config_dir, conflict_copy)?;
                    match winner {
                        ConflictWinner::Local => {
                            // Fetch losing remote bytes first, then upload winning local
                            // copy with If-Match BEFORE writing conflict_copy so a 409
                            // leaves no orphan conflict copy behind.
                            let remote_bytes = backend.get_file(path)?;
                            let p = config_dir.join(path);
                            let local_bytes = fs::read(&p).map_err(|e| io_err(&p, e))?;
                            let exec = is_local_executable(&p);
                            let cond = match expected_remote_sha256 {
                                Some(sha) => PutCondition::IfMatch(sha.clone()),
                                None => PutCondition::IfNoneMatch,
                            };
                            let canon_entry = backend.put_file(path, &local_bytes, &cond, exec)?;
                            base.entries.insert(path.clone(), canon_entry);

                            let safe_conflict =
                                rewrite_note_conflict_uuid(conflict_copy, &remote_bytes);
                            let conflict_path = config_dir.join(conflict_copy);
                            atomic_write_file(&conflict_path, &safe_conflict, false)?;
                            let copy_entry = backend.put_file(
                                conflict_copy,
                                &safe_conflict,
                                &PutCondition::IfNoneMatch,
                                false,
                            )?;
                            base.entries.insert(conflict_copy.clone(), copy_entry);
                        }
                        ConflictWinner::Remote => {
                            let p = config_dir.join(path);
                            let local_bytes = fs::read(&p).map_err(|e| io_err(&p, e))?;
                            let safe_conflict =
                                rewrite_note_conflict_uuid(conflict_copy, &local_bytes);
                            let conflict_path = config_dir.join(conflict_copy);
                            atomic_write_file(&conflict_path, &safe_conflict, false)?;
                            let copy_entry = backend.put_file(
                                conflict_copy,
                                &safe_conflict,
                                &PutCondition::IfNoneMatch,
                                false,
                            )?;
                            base.entries.insert(conflict_copy.clone(), copy_entry);

                            let remote_bytes = backend.get_file(path)?;
                            let mode = if *remote_executable { 0o755 } else { 0o644 };
                            atomic_write_file_mode(&p, &remote_bytes, mode)?;
                            let canon_entry = build_file_entry(&p, path)?;
                            base.entries.insert(path.clone(), canon_entry);
                        }
                    }
                }
            }
        }
        Ok(())
    })();

    // Always checkpoint completed actions even if a later action failed.
    let save_res = save_base_manifest(&cache_path, &base);
    exec_result?;
    save_res?;

    Ok(report)
}

fn is_local_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path)
            .map(|m| (m.permissions().mode() & 0o111) != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        false
    }
}

fn cleanup_empty_parents(root: &Path, mut dir: Option<&Path>) {
    while let Some(d) = dir {
        if d == root || !d.starts_with(root) {
            break;
        }
        let is_empty = fs::read_dir(d)
            .map(|mut it| it.next().is_none())
            .unwrap_or(false);
        if is_empty {
            let _ = fs::remove_dir(d);
            dir = d.parent();
        } else {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct MockBackend {
        files: RefCell<BTreeMap<String, Vec<u8>>>,
    }

    impl MockBackend {
        fn new() -> Self {
            Self {
                files: RefCell::new(BTreeMap::new()),
            }
        }

        fn insert(&self, path: &str, data: &[u8]) {
            self.files
                .borrow_mut()
                .insert(path.to_string(), data.to_vec());
        }
    }

    impl SyncBackend for MockBackend {
        fn health(&self) -> Result<ServerHealth> {
            Ok(ServerHealth {
                service: "bmserver".into(),
                version: "test".into(),
                api_version: 1,
            })
        }

        fn manifest(&self) -> Result<SyncManifest> {
            let mut m = SyncManifest::default();
            for (k, v) in self.files.borrow().iter() {
                let (note_id, deleted_at) = extract_note_sync_fields(k, v);
                m.entries.insert(
                    k.clone(),
                    SyncFileEntry {
                        path: k.clone(),
                        sha256: sha256_hex(v),
                        size: v.len() as u64,
                        mtime: 1_700_000_000,
                        note_id,
                        deleted_at,
                        executable: false,
                    },
                );
            }
            Ok(m)
        }

        fn get_file(&self, rel_path: &str) -> Result<Vec<u8>> {
            self.files
                .borrow()
                .get(rel_path)
                .cloned()
                .ok_or_else(|| BashMenuError::Sync(format!("missing {rel_path}")))
        }

        fn put_file(
            &self,
            rel_path: &str,
            bytes: &[u8],
            condition: &PutCondition,
            executable: bool,
        ) -> Result<SyncFileEntry> {
            let mut map = self.files.borrow_mut();
            match condition {
                PutCondition::Any => {}
                PutCondition::IfMatch(exp) => {
                    let cur = map.get(rel_path).map(|b| sha256_hex(b));
                    if cur.as_deref() != Some(exp.as_str()) {
                        return Err(BashMenuError::Sync("409 conflict".into()));
                    }
                }
                PutCondition::IfNoneMatch => {
                    if map.contains_key(rel_path) {
                        return Err(BashMenuError::Sync("409 already exists".into()));
                    }
                }
            }
            map.insert(rel_path.to_string(), bytes.to_vec());
            let (note_id, deleted_at) = extract_note_sync_fields(rel_path, bytes);
            Ok(SyncFileEntry {
                path: rel_path.to_string(),
                sha256: sha256_hex(bytes),
                size: bytes.len() as u64,
                mtime: 1_700_000_000,
                note_id,
                deleted_at,
                executable,
            })
        }

        fn move_file(&self, from: &str, to: &str) -> Result<()> {
            let mut map = self.files.borrow_mut();
            if map.contains_key(to) {
                return Err(BashMenuError::Sync("409 destination exists".into()));
            }
            let data = map
                .remove(from)
                .ok_or_else(|| BashMenuError::Sync(format!("missing {from}")))?;
            map.insert(to.to_string(), data);
            Ok(())
        }

        fn delete_file(&self, rel_path: &str, expected_sha256: Option<&str>) -> Result<()> {
            let mut map = self.files.borrow_mut();
            if let Some(exp) = expected_sha256 {
                let cur = map.get(rel_path).map(|b| sha256_hex(b));
                if cur.as_deref() != Some(exp) {
                    return Err(BashMenuError::Sync("409 conflict".into()));
                }
            }
            map.remove(rel_path);
            Ok(())
        }
    }

    #[test]
    fn test_validate_sync_rel_path_blocks_traversal_and_excluded() {
        assert!(validate_sync_rel_path("bashmenu.yml").is_ok());
        assert!(validate_sync_rel_path("cheat/git.md").is_ok());
        assert!(matches_sync_categories(
            "cheat/git.md",
            &SyncCategories::default()
        ));
        assert!(validate_sync_rel_path("notebooks/Notes/todo.md").is_ok());
        assert!(validate_sync_rel_path("notebooks/Notes/.notebook.yml").is_ok());

        assert!(validate_sync_rel_path("../etc/passwd").is_err());
        assert!(validate_sync_rel_path("notebooks/../secret").is_err());
        assert!(validate_sync_rel_path("/etc/passwd").is_err());
        assert!(validate_sync_rel_path("assets/docs/index.md").is_err());
        assert!(validate_sync_rel_path("ASSETS/docs/index.md").is_err());
        assert!(validate_sync_rel_path("fonts/foo.ttf").is_err());
        assert!(validate_sync_rel_path("locales/en_us.yml").is_err());
        assert!(validate_sync_rel_path("sync.yml").is_err());
        assert!(validate_sync_rel_path("Sync.YML").is_err());
        assert!(validate_sync_rel_path(".sync-token").is_err());
        assert!(validate_sync_rel_path("bashmenu.mnu.BAK").is_err());
        assert!(validate_sync_rel_path("notebooks/Notes/.todo.md.swp").is_err());
        assert!(validate_sync_rel_path("notebooks/.notebook.yml/evil.md").is_err());
        assert!(validate_sync_rel_path("scripts/a:b.sh").is_err());
    }

    #[test]
    fn test_is_encrypted_or_local_url_tailscale_and_https() {
        assert!(is_encrypted_or_local_url("https://nas.example.com:2274"));
        assert!(is_encrypted_or_local_url("HTTPS://nas.example.com:2274"));
        assert!(is_encrypted_or_local_url("http://127.0.0.1:2274"));
        assert!(is_encrypted_or_local_url("http://localhost:2274"));
        assert!(is_encrypted_or_local_url("http://[::1]:2274"));
        assert!(is_encrypted_or_local_url("http://100.64.1.5:2274"));
        assert!(is_encrypted_or_local_url("http://100.127.255.1:2274"));
        assert!(is_encrypted_or_local_url("http://[fd7a:115c:a1e0::1]:2274"));
        assert!(is_encrypted_or_local_url(
            "http://homelab.tail1234.ts.net:2274"
        ));
        assert!(!is_encrypted_or_local_url("http://127.evil.com:2274"));
        assert!(!is_encrypted_or_local_url("http://192.168.1.50:2274"));
        assert!(!is_encrypted_or_local_url("http://100.128.0.1:2274"));
        assert!(!is_encrypted_or_local_url("http://example.com:2274"));
    }

    #[test]
    fn test_plan_sync_uuid_rename_with_two_sided_edit_creates_conflict() {
        let mut base = SyncManifest::default();
        let mut local = SyncManifest::default();
        let mut remote = SyncManifest::default();

        let note_base = SyncFileEntry {
            path: "notebooks/Notes/old.md".into(),
            sha256: "base_sha".into(),
            size: 10,
            mtime: 100,
            note_id: Some("uuid-1".into()),
            deleted_at: None,
            executable: false,
        };
        base.entries.insert(note_base.path.clone(), note_base);

        // Remote edited the note in place.
        remote.entries.insert(
            "notebooks/Notes/old.md".into(),
            SyncFileEntry {
                path: "notebooks/Notes/old.md".into(),
                sha256: "rem_edit".into(),
                size: 12,
                mtime: 200,
                note_id: Some("uuid-1".into()),
                deleted_at: None,
                executable: false,
            },
        );

        // Local BOTH renamed AND edited the note.
        local.entries.insert(
            "notebooks/Notes/new.md".into(),
            SyncFileEntry {
                path: "notebooks/Notes/new.md".into(),
                sha256: "loc_edit".into(),
                size: 14,
                mtime: 300,
                note_id: Some("uuid-1".into()),
                deleted_at: None,
                executable: false,
            },
        );

        let plan = plan_sync(&local, &base, &remote, "20270101-120000");
        assert!(plan.actions.contains(&SyncAction::RenameRemote {
            from: "notebooks/Notes/old.md".into(),
            to: "notebooks/Notes/new.md".into(),
        }));
        assert!(plan.actions.contains(&SyncAction::Conflict {
            path: "notebooks/Notes/new.md".into(),
            conflict_copy: "notebooks/Notes/new.conflict-20270101-120000.md".into(),
            winner: ConflictWinner::Local,
            expected_remote_sha256: Some("rem_edit".into()),
            remote_executable: false,
        }));
    }

    #[test]
    fn test_rewrite_note_conflict_uuid_assigns_fresh_id() {
        let orig = b"---\nid: 11111111-1111-4111-8111-111111111111\ntitle: Hi\n---\nBody\n";
        let rewritten = rewrite_note_conflict_uuid("notebooks/Notes/hi.conflict-1.md", orig);
        let text = std::str::from_utf8(&rewritten).unwrap();
        assert!(!text.contains("11111111-1111-4111-8111-111111111111"));
        assert!(text.contains("id: "));
        assert!(text.contains("title: Hi\n---\nBody\n"));
    }

    #[test]
    fn test_execute_sync_roundtrip_and_trash() {
        let tmp = std::env::temp_dir().join(format!(
            "bm-sync-test-{}-{}",
            std::process::id(),
            TMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("scripts")).unwrap();
        fs::write(tmp.join("bashmenu.yml"), b"theme: default\n").unwrap();
        fs::write(tmp.join("scripts/hi.sh"), b"#!/bin/sh\necho hi\n").unwrap();

        let backend = MockBackend::new();
        backend.insert("cheat.yml", b"title: Cheat\n");

        let cfg = SyncConfig {
            backend: SyncBackendKind::BmServer,
            url: "http://127.0.0.1:2274".into(),
            user: "andrew".into(),
            profile: "testprof".into(),
            device_id: "dev1".into(),
            device_name: "box".into(),
            sync_on_startup: false,
            auto_sync_interval_secs: 0,
            sync_on_save: true,
            trash_remote_deletes: true,
            categories: SyncCategories::default(),
        };

        let r1 = execute_sync(&tmp, &cfg, &backend, false).unwrap();
        assert_eq!(r1.uploaded, 2);
        assert_eq!(r1.downloaded, 1);
        assert!(tmp.join("cheat.yml").exists());
        assert!(backend.files.borrow().contains_key("bashmenu.yml"));

        // Second sync should be a no-op.
        let r2 = execute_sync(&tmp, &cfg, &backend, false).unwrap();
        assert!(r2.actions.is_empty());

        // Remote delete of scripts/hi.sh moves it into profile-scoped sync-trash.
        backend.files.borrow_mut().remove("scripts/hi.sh");
        let r3 = execute_sync(&tmp, &cfg, &backend, false).unwrap();
        assert_eq!(r3.deleted_local, 1);
        assert!(!tmp.join("scripts/hi.sh").exists());

        let trash_profile_dir = resolve_sync_cache_root()
            .join("sync-trash")
            .join(sync_profile_cache_key(&tmp, &cfg));
        let trashed_exists = fs::read_dir(&trash_profile_dir)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| e.path().join("scripts/hi.sh").is_file());
        assert!(trashed_exists, "expected scripts/hi.sh in sync-trash");

        let _ = fs::remove_dir_all(&trash_profile_dir);
        let _ = fs::remove_file(sync_state_cache_path(&tmp, &cfg));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_sync_config_phase2_defaults_backward_compat() {
        let legacy_yaml = r#"
backend: bmserver
url: "http://127.0.0.1:2274"
user: andrew
profile: default
device_id: dev1
device_name: laptop
sync_on_startup: true
"#;
        let cfg: SyncConfig = serde_saphyr::from_str(legacy_yaml).expect("parse legacy sync.yml");
        assert!(cfg.sync_on_startup);
        assert_eq!(cfg.auto_sync_interval_secs, 0);
        assert!(cfg.sync_on_save);
        assert!(cfg.trash_remote_deletes);
    }
}

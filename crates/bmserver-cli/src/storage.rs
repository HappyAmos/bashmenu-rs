//! Disk-backed multi-user, multi-profile storage, cross-process locking, and
//! device pairing for `bmserver`.

use bashmenu_core::{
    atomic_write_file, build_file_entry, scan_directory_manifest, sha256_hex, sha256_hex_reader,
    validate_sync_identifier, validate_sync_rel_path, PairResponse, PutCondition, SyncFileEntry,
    SyncManifest,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

/// Maximum consecutive wrong pairing attempts before burning active codes.
pub const MAX_PAIR_ATTEMPTS: u32 = 5;

/// Default one-time pairing code lifetime in seconds.
pub const DEFAULT_PAIR_TTL_SECS: u64 = 120;

/// Minimum and maximum allowed pairing code TTL in seconds.
pub const MIN_PAIR_TTL_SECS: u64 = 15;
pub const MAX_PAIR_TTL_SECS: u64 = 3600;

/// Maximum upload size enforced while streaming a `PUT` body (64 MiB).
pub const MAX_UPLOAD_BYTES: u64 = 64 * 1024 * 1024;

static UPLOAD_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Typed storage error mapped cleanly to HTTP status codes without leaking
/// internal server filesystem paths to clients.
#[derive(Debug)]
pub enum StorageError {
    /// `400 Bad Request` — client input or path validation failure.
    BadRequest(String),
    /// `401 Unauthorized` — invalid/expired pairing code or token.
    Unauthorized(String),
    /// `404 Not Found` — target file does not exist.
    NotFound(String),
    /// `408 Request Timeout` — client timed out while uploading.
    Timeout(String),
    /// `409 Conflict` — `If-Match`, `If-None-Match`, or move destination clash.
    Conflict(String),
    /// `413 Payload Too Large` — upload exceeds `MAX_UPLOAD_BYTES`.
    PayloadTooLarge(String),
    /// `429 Too Many Requests` — pairing attempts throttled or burned.
    RateLimited(String),
    /// `500 Internal Server Error` — logged on stderr, sanitized for client.
    Internal(String),
}

impl StorageError {
    /// Returns the HTTP status code for this error.
    pub fn http_status(&self) -> u16 {
        match self {
            Self::BadRequest(_) => 400,
            Self::Unauthorized(_) => 401,
            Self::NotFound(_) => 404,
            Self::Timeout(_) => 408,
            Self::Conflict(_) => 409,
            Self::PayloadTooLarge(_) => 413,
            Self::RateLimited(_) => 429,
            Self::Internal(_) => 500,
        }
    }

    /// Returns a client-safe message (omitting internal server paths).
    pub fn client_message(&self) -> &str {
        match self {
            Self::BadRequest(m)
            | Self::Unauthorized(m)
            | Self::NotFound(m)
            | Self::Timeout(m)
            | Self::Conflict(m)
            | Self::PayloadTooLarge(m)
            | Self::RateLimited(m) => m,
            Self::Internal(_) => "internal server error",
        }
    }
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadRequest(m)
            | Self::Unauthorized(m)
            | Self::NotFound(m)
            | Self::Timeout(m)
            | Self::Conflict(m)
            | Self::PayloadTooLarge(m)
            | Self::RateLimited(m)
            | Self::Internal(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for StorageError {}

/// Convenience result alias for storage operations.
pub type StorageResult<T> = std::result::Result<T, StorageError>;

/// Stored metadata for one paired client device (contains token hash only).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceRecord {
    /// Server-assigned unique device identifier.
    pub device_id: String,
    /// Human-readable device label.
    pub device_name: String,
    /// Profile name this token is strictly scoped to.
    pub profile: String,
    /// Lowercase hex SHA-256 of the bearer token (never raw token).
    pub token_sha256: String,
    /// Unix epoch seconds when paired.
    pub created_at: u64,
    /// Unix epoch seconds of last authenticated request.
    pub last_seen: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct DevicesFile {
    #[serde(default)]
    devices: Vec<DeviceRecord>,
}

/// Short-lived pending pairing ticket written by `bmserver pair`.
/// Stored under `<data_dir>/.pairing/<sha256(code)>.json` (never plaintext code).
#[derive(Debug, Serialize, Deserialize)]
struct PendingPairTicket {
    user: String,
    profile: String,
    expires_at: u64,
    #[serde(default)]
    failed_attempts: u32,
}

/// Authenticated caller context derived from a valid bearer token.
#[derive(Debug, Clone)]
pub struct AuthContext {
    /// Authenticated user name.
    pub user: String,
    /// Strictly scoped profile name.
    pub profile: String,
    /// Authenticated device ID.
    pub device_id: String,
}

/// Open file handle + metadata returned for streaming `GET /v1/files/*`.
pub struct OpenProfileFile {
    /// Open file handle (valid on Unix even if concurrently replaced).
    pub file: File,
    /// File length in bytes.
    pub size: u64,
    /// Lowercase hex SHA-256 ETag.
    pub sha256: String,
}

/// RAII cross-process advisory file lock (`flock(LOCK_EX)` on Unix).
struct CrossProcessLock {
    _file: File,
}

impl CrossProcessLock {
    fn acquire(lock_path: &Path) -> StorageResult<Self> {
        if let Some(parent) = lock_path.parent() {
            create_private_dir_all(parent)?;
        }
        let mut opts = OpenOptions::new();
        opts.create(true).read(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let file = opts
            .open(lock_path)
            .map_err(|e| StorageError::Internal(format!("lock open failed: {e}")))?;

        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;
            let fd = file.as_raw_fd();
            loop {
                // SAFETY: `fd` is an open file descriptor owned by `file`.
                let rc = unsafe { libc::flock(fd, libc::LOCK_EX) };
                if rc == 0 {
                    break;
                }
                let err = std::io::Error::last_os_error();
                if err.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(StorageError::Internal(format!("flock failed: {err}")));
            }
        }

        Ok(Self { _file: file })
    }
}

/// Creates a directory tree with `0700` permissions on Unix.
fn create_private_dir_all(path: &Path) -> StorageResult<()> {
    fs::create_dir_all(path).map_err(|e| StorageError::Internal(format!("mkdir failed: {e}")))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

/// Thread-safe, cross-process-locked storage manager for `bmserver`.
pub struct ServerStorage {
    data_dir: PathBuf,
    canon_data_dir: PathBuf,
    user_locks: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    pair_lock: Mutex<()>,
}

impl ServerStorage {
    /// Initializes storage at `data_dir` with `0700` permissions on Unix.
    pub fn new(data_dir: PathBuf) -> StorageResult<Self> {
        create_private_dir_all(&data_dir)?;
        create_private_dir_all(&data_dir.join("users"))?;
        create_private_dir_all(&data_dir.join(".pairing"))?;
        let canon_data_dir = fs::canonicalize(&data_dir)
            .map_err(|e| StorageError::Internal(format!("canonicalize data_dir failed: {e}")))?;
        Ok(Self {
            data_dir,
            canon_data_dir,
            user_locks: Mutex::new(HashMap::new()),
            pair_lock: Mutex::new(()),
        })
    }

    /// Returns the base data directory.
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    fn lock_user_inproc(&self, user: &str) -> Arc<Mutex<()>> {
        let mut map = self.user_locks.lock().unwrap_or_else(|e| e.into_inner());
        map.entry(user.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }

    fn acquire_user_file_lock(&self, user: &str) -> StorageResult<CrossProcessLock> {
        let lock_path = self.data_dir.join("users").join(user).join(".lock");
        CrossProcessLock::acquire(&lock_path)
    }

    fn acquire_pair_file_lock(&self) -> StorageResult<CrossProcessLock> {
        let lock_path = self.data_dir.join(".pairing").join(".lock");
        CrossProcessLock::acquire(&lock_path)
    }

    /// Returns `<data_dir>/users/<user>/profiles/<profile>`.
    pub fn profile_root(&self, user: &str, profile: &str) -> StorageResult<PathBuf> {
        validate_sync_identifier(user, "user")
            .map_err(|e| StorageError::BadRequest(e.to_string()))?;
        validate_sync_identifier(profile, "profile")
            .map_err(|e| StorageError::BadRequest(e.to_string()))?;
        Ok(self
            .data_dir
            .join("users")
            .join(user)
            .join("profiles")
            .join(profile))
    }

    /// Resolves and validates a relative sync path strictly inside the
    /// user's profile directory, blocking traversal and symlinks.
    fn resolve_profile_file(
        &self,
        user: &str,
        profile: &str,
        rel_path: &str,
    ) -> StorageResult<PathBuf> {
        validate_sync_rel_path(rel_path).map_err(|e| StorageError::BadRequest(e.to_string()))?;
        let user_dir = self.data_dir.join("users").join(user);
        let profiles_dir = user_dir.join("profiles");
        let root = profiles_dir.join(profile);
        create_private_dir_all(&user_dir)?;
        create_private_dir_all(&profiles_dir)?;
        create_private_dir_all(&root)?;

        let canon_root = fs::canonicalize(&root)
            .map_err(|e| StorageError::Internal(format!("canonicalize root failed: {e}")))?;
        if !canon_root.starts_with(&self.canon_data_dir) {
            return Err(StorageError::BadRequest(
                "profile root escapes server data directory".into(),
            ));
        }

        let mut cur = canon_root.clone();
        for seg in rel_path.split('/') {
            cur.push(seg);
            if let Ok(meta) = fs::symlink_metadata(&cur) {
                if meta.file_type().is_symlink() {
                    return Err(StorageError::BadRequest(
                        "symlinks are not permitted in synced profiles".into(),
                    ));
                }
            }
        }
        if !cur.starts_with(&canon_root) {
            return Err(StorageError::BadRequest("path escapes profile root".into()));
        }
        Ok(cur)
    }

    /// Generates a one-time 6-digit pairing code for `user` / `profile`,
    /// storing only its SHA-256 hash as the ticket filename.
    pub fn create_pairing_code(
        &self,
        user: &str,
        profile: &str,
        ttl_secs: u64,
    ) -> StorageResult<(String, u64)> {
        validate_sync_identifier(user, "user")
            .map_err(|e| StorageError::BadRequest(e.to_string()))?;
        validate_sync_identifier(profile, "profile")
            .map_err(|e| StorageError::BadRequest(e.to_string()))?;
        let clamped_ttl = ttl_secs.clamp(MIN_PAIR_TTL_SECS, MAX_PAIR_TTL_SECS);

        let _inproc = self.pair_lock.lock().unwrap_or_else(|e| e.into_inner());
        let _flock = self.acquire_pair_file_lock()?;
        self.prune_expired_pairings();

        let pairing_dir = self.data_dir.join(".pairing");
        let (code, ticket_path) = loop {
            let candidate = generate_six_digit_code()?;
            let hash = sha256_hex(candidate.as_bytes());
            let p = pairing_dir.join(format!("{hash}.json"));
            if !p.exists() {
                break (candidate, p);
            }
        };

        let now = now_unix_secs();
        let expires_at = now.saturating_add(clamped_ttl);
        let ticket = PendingPairTicket {
            user: user.to_string(),
            profile: profile.to_string(),
            expires_at,
            failed_attempts: 0,
        };
        let bytes = serde_json::to_vec_pretty(&ticket)
            .map_err(|e| StorageError::Internal(format!("ticket serialize failed: {e}")))?;
        atomic_write_file(&ticket_path, &bytes, true)
            .map_err(|e| StorageError::Internal(format!("ticket write failed: {e}")))?;
        Ok((format_pairing_code(&code), expires_at))
    }

    /// Redeems a 6-digit pairing code and issues a scoped device token.
    pub fn redeem_pairing_code(
        &self,
        raw_code: &str,
        device_name: &str,
    ) -> StorageResult<PairResponse> {
        // Only digits, spaces, and hyphens are valid in a pairing code.
        if !raw_code
            .chars()
            .all(|c| c.is_ascii_digit() || c == '-' || c == ' ')
        {
            return Err(StorageError::Unauthorized(
                "invalid or expired pairing code".into(),
            ));
        }
        let digits: String = raw_code.chars().filter(|c| c.is_ascii_digit()).collect();
        let clean_name = sanitize_device_name(device_name);

        let _inproc = self.pair_lock.lock().unwrap_or_else(|e| e.into_inner());
        let _flock = self.acquire_pair_file_lock()?;
        self.prune_expired_pairings();

        let pairing_dir = self.data_dir.join(".pairing");
        let code_hash = sha256_hex(digits.as_bytes());
        let ticket_path = pairing_dir.join(format!("{code_hash}.json"));

        if digits.len() != 6 || !ticket_path.exists() {
            let burned = self.record_failed_pairing_guess();
            if burned {
                return Err(StorageError::RateLimited(
                    "too many failed pairing attempts; active code burned".into(),
                ));
            }
            return Err(StorageError::Unauthorized(
                "invalid or expired pairing code".into(),
            ));
        }

        let raw = fs::read_to_string(&ticket_path)
            .map_err(|e| StorageError::Internal(format!("read ticket failed: {e}")))?;
        let ticket: PendingPairTicket = serde_json::from_str(&raw).map_err(|e| {
            let _ = fs::remove_file(&ticket_path);
            StorageError::Internal(format!("corrupt ticket removed: {e}"))
        })?;
        let _ = fs::remove_file(&ticket_path);

        let now = now_unix_secs();
        if now > ticket.expires_at {
            return Err(StorageError::Unauthorized(
                "invalid or expired pairing code".into(),
            ));
        }

        let token_hex = generate_random_hex(32)?;
        let token = format!("bm_live_{token_hex}");
        let device_id = format!("dev_{}", generate_random_hex(8)?);
        let token_sha256 = sha256_hex(token.as_bytes());

        let user_lock = self.lock_user_inproc(&ticket.user);
        let _ug = user_lock.lock().unwrap_or_else(|e| e.into_inner());
        let _uflock = self.acquire_user_file_lock(&ticket.user)?;

        let mut df = self.load_devices_file(&ticket.user)?;
        df.devices.push(DeviceRecord {
            device_id: device_id.clone(),
            device_name: clean_name.clone(),
            profile: ticket.profile.clone(),
            token_sha256,
            created_at: now,
            last_seen: now,
        });
        self.save_devices_file(&ticket.user, &df)?;
        let root = self.profile_root(&ticket.user, &ticket.profile)?;
        create_private_dir_all(&root)?;

        Ok(PairResponse {
            user: ticket.user,
            profile: ticket.profile,
            device_id,
            device_name: clean_name,
            token,
        })
    }

    fn prune_expired_pairings(&self) {
        let now = now_unix_secs();
        let Ok(entries) = fs::read_dir(self.data_dir.join(".pairing")) else {
            return;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            match fs::read_to_string(&p)
                .ok()
                .and_then(|raw| serde_json::from_str::<PendingPairTicket>(&raw).ok())
            {
                Some(ticket) if now <= ticket.expires_at => {}
                _ => {
                    // Remove expired OR unreadable/corrupt ticket files.
                    let _ = fs::remove_file(&p);
                }
            }
        }
    }

    fn record_failed_pairing_guess(&self) -> bool {
        let mut burned_any = false;
        let Ok(entries) = fs::read_dir(self.data_dir.join(".pairing")) else {
            return false;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            if let Ok(raw) = fs::read_to_string(&p) {
                if let Ok(mut ticket) = serde_json::from_str::<PendingPairTicket>(&raw) {
                    ticket.failed_attempts = ticket.failed_attempts.saturating_add(1);
                    if ticket.failed_attempts >= MAX_PAIR_ATTEMPTS {
                        let _ = fs::remove_file(&p);
                        burned_any = true;
                    } else if let Ok(bytes) = serde_json::to_vec_pretty(&ticket) {
                        let _ = atomic_write_file(&p, &bytes, true);
                    }
                } else {
                    let _ = fs::remove_file(&p);
                }
            }
        }
        burned_any
    }

    /// Validates a bearer token under per-user cross-process lock and returns
    /// the scoped [`AuthContext`].
    pub fn authenticate_token(&self, raw_token: &str) -> Option<AuthContext> {
        let token = raw_token.trim();
        if token.is_empty() {
            return None;
        }
        let target_hash = sha256_hex(token.as_bytes());
        let users_dir = self.data_dir.join("users");
        let entries = fs::read_dir(users_dir).ok()?;

        for entry in entries.flatten() {
            let user_name = entry.file_name().to_string_lossy().to_string();
            if validate_sync_identifier(&user_name, "user").is_err() {
                continue;
            }
            let user_lock = self.lock_user_inproc(&user_name);
            let _ug = user_lock.lock().unwrap_or_else(|e| e.into_inner());
            let Ok(_uflock) = self.acquire_user_file_lock(&user_name) else {
                continue;
            };
            let Ok(mut df) = self.load_devices_file(&user_name) else {
                continue;
            };
            for dev in &mut df.devices {
                if constant_time_eq(dev.token_sha256.as_bytes(), target_hash.as_bytes()) {
                    let ctx = AuthContext {
                        user: user_name.clone(),
                        profile: dev.profile.clone(),
                        device_id: dev.device_id.clone(),
                    };
                    let now = now_unix_secs();
                    if now.saturating_sub(dev.last_seen) >= 30 {
                        dev.last_seen = now;
                        let _ = self.save_devices_file(&user_name, &df);
                    }
                    return Some(ctx);
                }
            }
        }
        None
    }

    /// Lists all paired devices for `user`.
    pub fn list_devices(&self, user: &str) -> StorageResult<Vec<DeviceRecord>> {
        validate_sync_identifier(user, "user")
            .map_err(|e| StorageError::BadRequest(e.to_string()))?;
        let user_lock = self.lock_user_inproc(user);
        let _ug = user_lock.lock().unwrap_or_else(|e| e.into_inner());
        let _uflock = self.acquire_user_file_lock(user)?;
        Ok(self.load_devices_file(user)?.devices)
    }

    /// Revokes devices matching `id_or_name` for `user`. Returns count removed.
    pub fn revoke_device(&self, user: &str, id_or_name: &str) -> StorageResult<usize> {
        validate_sync_identifier(user, "user")
            .map_err(|e| StorageError::BadRequest(e.to_string()))?;
        let user_lock = self.lock_user_inproc(user);
        let _ug = user_lock.lock().unwrap_or_else(|e| e.into_inner());
        let _uflock = self.acquire_user_file_lock(user)?;
        let mut df = self.load_devices_file(user)?;
        let before = df.devices.len();
        df.devices
            .retain(|d| d.device_id != id_or_name && d.device_name != id_or_name);
        let removed = before.saturating_sub(df.devices.len());
        if removed > 0 {
            self.save_devices_file(user, &df)?;
        }
        Ok(removed)
    }

    /// Builds the full [`SyncManifest`] for `ctx.user` / `ctx.profile`.
    pub fn get_manifest(&self, ctx: &AuthContext) -> StorageResult<SyncManifest> {
        let user_lock = self.lock_user_inproc(&ctx.user);
        let _ug = user_lock.lock().unwrap_or_else(|e| e.into_inner());
        let _uflock = self.acquire_user_file_lock(&ctx.user)?;
        let root = self.profile_root(&ctx.user, &ctx.profile)?;
        scan_directory_manifest(&root, None)
            .map_err(|e| StorageError::Internal(format!("manifest scan failed: {e}")))
    }

    /// Opens `rel_path` for streaming `GET /v1/files/*`, computing its
    /// streaming SHA-256 and releasing the user lock before the caller
    /// streams bytes over the network.
    pub fn open_file_for_read(
        &self,
        ctx: &AuthContext,
        rel_path: &str,
    ) -> StorageResult<Option<OpenProfileFile>> {
        let user_lock = self.lock_user_inproc(&ctx.user);
        let _ug = user_lock.lock().unwrap_or_else(|e| e.into_inner());
        let _uflock = self.acquire_user_file_lock(&ctx.user)?;
        let full = self.resolve_profile_file(&ctx.user, &ctx.profile, rel_path)?;
        if !full.is_file() {
            return Ok(None);
        }
        let mut file = File::open(&full)
            .map_err(|e| StorageError::Internal(format!("open for read failed: {e}")))?;
        let (sha256, size) = sha256_hex_reader(BufReader::new(&mut file))
            .map_err(|e| StorageError::Internal(format!("hash read failed: {e}")))?;
        file.seek(SeekFrom::Start(0))
            .map_err(|e| StorageError::Internal(format!("seek failed: {e}")))?;
        Ok(Some(OpenProfileFile { file, size, sha256 }))
    }

    /// Streams `content_len` bytes from `reader` directly into a `0600`/`0700`
    /// temp file (never buffering 64 MiB in RAM), then atomically commits it to
    /// `rel_path` under the user lock with `condition` (`If-Match` / `If-None-Match`).
    pub fn put_file_streaming<R: Read>(
        &self,
        ctx: &AuthContext,
        rel_path: &str,
        reader: &mut R,
        content_len: u64,
        condition: &PutCondition,
        executable: bool,
    ) -> StorageResult<SyncFileEntry> {
        if content_len > MAX_UPLOAD_BYTES {
            return Err(StorageError::PayloadTooLarge(
                "payload exceeds 64 MiB limit".into(),
            ));
        }
        // Validate path before touching disk or reading body.
        validate_sync_rel_path(rel_path).map_err(|e| StorageError::BadRequest(e.to_string()))?;

        // Stage upload into a `0600` (or `0700` if executable) temp file inside
        // `<data_dir>/users/<user>/` so server files stay owner-private while
        // preserving Unix `+x` metadata in `get_manifest()`.
        let user_dir = self.data_dir.join("users").join(&ctx.user);
        create_private_dir_all(&user_dir)?;
        let seq = UPLOAD_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let stage_path = user_dir.join(format!(".upload.{}.{seq}.tmp", std::process::id()));

        let stage_res = (|| -> std::io::Result<()> {
            let mut opts = OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(if executable { 0o700 } else { 0o600 });
            }
            #[cfg(not(unix))]
            let _ = executable;
            let mut f = opts.open(&stage_path)?;
            let mut remaining = content_len;
            let mut buf = [0u8; 16 * 1024];
            while remaining > 0 {
                let to_read = (remaining as usize).min(buf.len());
                let n = match reader.read(&mut buf[..to_read]) {
                    Ok(n) => n,
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(e),
                };
                if n == 0 {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        "unexpected EOF while reading upload body",
                    ));
                }
                f.write_all(&buf[..n])?;
                remaining -= n as u64;
            }
            f.sync_all()?;
            Ok(())
        })();

        if let Err(e) = stage_res {
            let _ = fs::remove_file(&stage_path);
            if e.kind() == std::io::ErrorKind::UnexpectedEof {
                return Err(StorageError::BadRequest(
                    "request body truncated before Content-Length".into(),
                ));
            }
            if e.kind() == std::io::ErrorKind::TimedOut {
                return Err(StorageError::Timeout(
                    "request timed out while uploading".into(),
                ));
            }
            return Err(StorageError::Internal(format!("stage write failed: {e}")));
        }

        let commit_res = (|| -> StorageResult<SyncFileEntry> {
            let user_lock = self.lock_user_inproc(&ctx.user);
            let _ug = user_lock.lock().unwrap_or_else(|e| e.into_inner());
            let _uflock = self.acquire_user_file_lock(&ctx.user)?;
            let full = self.resolve_profile_file(&ctx.user, &ctx.profile, rel_path)?;

            match condition {
                PutCondition::Any => {}
                PutCondition::IfNoneMatch => {
                    if full.exists() {
                        return Err(StorageError::Conflict("destination already exists".into()));
                    }
                }
                PutCondition::IfMatch(expected) => {
                    let current = if full.is_file() {
                        let f = File::open(&full).map_err(|e| {
                            StorageError::Internal(format!("open for If-Match failed: {e}"))
                        })?;
                        let (sha, _) = sha256_hex_reader(BufReader::new(f)).map_err(|e| {
                            StorageError::Internal(format!("hash for If-Match failed: {e}"))
                        })?;
                        Some(sha)
                    } else {
                        None
                    };
                    if current.as_deref() != Some(expected.as_str()) {
                        return Err(StorageError::Conflict("If-Match SHA-256 mismatch".into()));
                    }
                }
            }

            if let Some(parent) = full.parent() {
                create_private_dir_all(parent)?;
            }
            fs::rename(&stage_path, &full)
                .map_err(|e| StorageError::Internal(format!("atomic commit failed: {e}")))?;

            build_file_entry(&full, rel_path)
                .map_err(|e| StorageError::Internal(format!("entry build failed: {e}")))
        })();

        if commit_res.is_err() {
            let _ = fs::remove_file(&stage_path);
        }
        commit_res
    }

    /// Atomically moves/renames a file inside `ctx.user` / `ctx.profile`.
    /// Refuses to silently overwrite an existing destination file (`409`).
    pub fn move_file(&self, ctx: &AuthContext, from: &str, to: &str) -> StorageResult<()> {
        let user_lock = self.lock_user_inproc(&ctx.user);
        let _ug = user_lock.lock().unwrap_or_else(|e| e.into_inner());
        let _uflock = self.acquire_user_file_lock(&ctx.user)?;
        let src = self.resolve_profile_file(&ctx.user, &ctx.profile, from)?;
        let dst = self.resolve_profile_file(&ctx.user, &ctx.profile, to)?;
        if !src.is_file() {
            return Err(StorageError::NotFound("source file not found".into()));
        }
        if from == to {
            return Ok(());
        }
        if dst.exists() {
            return Err(StorageError::Conflict(
                "destination file already exists".into(),
            ));
        }
        if let Some(parent) = dst.parent() {
            create_private_dir_all(parent)?;
        }
        fs::rename(&src, &dst)
            .map_err(|e| StorageError::Internal(format!("rename failed: {e}")))?;
        let root = self.profile_root(&ctx.user, &ctx.profile)?;
        cleanup_empty_parents(&root, src.parent());
        Ok(())
    }

    /// Deletes `rel_path` inside `ctx.user` / `ctx.profile` with optional
    /// `If-Match` concurrency check.
    pub fn delete_file(
        &self,
        ctx: &AuthContext,
        rel_path: &str,
        expected_sha256: Option<&str>,
    ) -> StorageResult<bool> {
        let user_lock = self.lock_user_inproc(&ctx.user);
        let _ug = user_lock.lock().unwrap_or_else(|e| e.into_inner());
        let _uflock = self.acquire_user_file_lock(&ctx.user)?;
        let full = self.resolve_profile_file(&ctx.user, &ctx.profile, rel_path)?;
        if !full.is_file() {
            return Ok(false);
        }
        if let Some(expected) = expected_sha256 {
            let f = File::open(&full)
                .map_err(|e| StorageError::Internal(format!("open for delete hash failed: {e}")))?;
            let (current, _) = sha256_hex_reader(BufReader::new(f))
                .map_err(|e| StorageError::Internal(format!("delete hash failed: {e}")))?;
            if current != expected {
                return Err(StorageError::Conflict("If-Match SHA-256 mismatch".into()));
            }
        }
        fs::remove_file(&full)
            .map_err(|e| StorageError::Internal(format!("delete failed: {e}")))?;
        let root = self.profile_root(&ctx.user, &ctx.profile)?;
        cleanup_empty_parents(&root, full.parent());
        Ok(true)
    }

    fn devices_file_path(&self, user: &str) -> PathBuf {
        self.data_dir.join("users").join(user).join("devices.json")
    }

    fn load_devices_file(&self, user: &str) -> StorageResult<DevicesFile> {
        let path = self.devices_file_path(user);
        if !path.exists() {
            return Ok(DevicesFile::default());
        }
        let raw = fs::read_to_string(&path)
            .map_err(|e| StorageError::Internal(format!("read devices.json failed: {e}")))?;
        serde_json::from_str(&raw)
            .map_err(|e| StorageError::Internal(format!("parse devices.json failed: {e}")))
    }

    fn save_devices_file(&self, user: &str, df: &DevicesFile) -> StorageResult<()> {
        let path = self.devices_file_path(user);
        if let Some(parent) = path.parent() {
            create_private_dir_all(parent)?;
        }
        let bytes = serde_json::to_vec_pretty(df)
            .map_err(|e| StorageError::Internal(format!("serialize devices.json failed: {e}")))?;
        atomic_write_file(&path, &bytes, true)
            .map_err(|e| StorageError::Internal(format!("write devices.json failed: {e}")))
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

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn generate_random_hex(num_bytes: usize) -> StorageResult<String> {
    let mut buf = vec![0u8; num_bytes];
    getrandom::fill(&mut buf)
        .map_err(|e| StorageError::Internal(format!("CSPRNG failure: {e}")))?;
    let mut out = String::with_capacity(num_bytes * 2);
    for b in buf {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    Ok(out)
}

fn generate_six_digit_code() -> StorageResult<String> {
    let limit = (u32::MAX / 1_000_000) * 1_000_000;
    loop {
        let mut buf = [0u8; 4];
        getrandom::fill(&mut buf)
            .map_err(|e| StorageError::Internal(format!("CSPRNG failure: {e}")))?;
        let val = u32::from_be_bytes(buf);
        if val < limit {
            return Ok(format!("{:06}", val % 1_000_000));
        }
    }
}

fn format_pairing_code(digits: &str) -> String {
    if digits.len() == 6 {
        format!("{}-{}", &digits[..3], &digits[3..])
    } else {
        digits.to_string()
    }
}

fn sanitize_device_name(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ' '))
        .take(48)
        .collect();
    if cleaned.trim().is_empty() {
        "unnamed-device".to_string()
    } else {
        cleaned.trim().to_string()
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

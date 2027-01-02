//! Headless CLI handlers (`--sync-init`, `--sync`, `--sync-status`) and
//! non-blocking background TUI sync manager.

use anyhow::Result;
use bashmenu_core::{
    execute_sync, has_sync_config, is_encrypted_or_local_url, is_no_save_mode, load_sync_config,
    load_sync_config_if_present, load_sync_token, pair_with_bmserver, save_sync_config,
    save_sync_token, scan_directory_manifest, BashMenuError, BmServerBackend, ConflictWinner,
    SyncAction, SyncBackend, SyncBackendKind, SyncCategories, SyncConfig, SyncReport,
    ToastNotification, ToastSeverity,
};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

fn detect_hostname() -> String {
    #[cfg(unix)]
    {
        let mut buf = [0u8; 256];
        // SAFETY: `gethostname` writes a NUL-terminated string within `buf.len()`.
        let rc = unsafe { libc::gethostname(buf.as_mut_ptr() as *mut libc::c_char, buf.len()) };
        if rc == 0 {
            let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
            if let Ok(s) = std::str::from_utf8(&buf[..end]) {
                let trimmed = s.trim();
                if !trimmed.is_empty() {
                    return trimmed.to_string();
                }
            }
        }
    }
    if let Ok(h) = std::env::var("HOSTNAME") {
        if !h.trim().is_empty() {
            return h.trim().to_string();
        }
    }
    if let Ok(h) = std::fs::read_to_string("/etc/hostname") {
        let t = h.trim();
        if !t.is_empty() {
            return t.to_string();
        }
    }
    "bashmenu-device".to_string()
}

fn prompt_line(prompt: &str) -> Result<String> {
    eprint!("{prompt}");
    let _ = io::stderr().flush();
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(line.trim().to_string())
}

fn warn_if_plain_http(url: &str) {
    if !is_encrypted_or_local_url(url) {
        eprintln!(
            "Warning: {url} uses plain HTTP on a non-loopback/non-Tailscale host. \
             Consider Tailscale or --tls-cert/--tls-key on untrusted networks."
        );
    }
}

/// Runs `bm --sync-init <URL>` to pair this config directory with `bmserver`.
pub fn run_sync_init(
    config_dir: &Path,
    raw_url: &str,
    code_arg: Option<&str>,
    device_name_arg: Option<&str>,
    auto_yes: bool,
) -> Result<()> {
    // Check `--no-save` BEFORE hitting the network so we never burn a one-time
    // pairing code when local writes are disabled.
    if is_no_save_mode() {
        return Err(BashMenuError::NoSaveMode.into());
    }

    let url = raw_url.trim().trim_end_matches('/').to_string();
    let lower_url = url.to_ascii_lowercase();
    if !lower_url.starts_with("http://") && !lower_url.starts_with("https://") {
        anyhow::bail!("Sync URL must start with http:// or https:// (got '{url}')");
    }
    warn_if_plain_http(&url);

    let code = match code_arg {
        Some(c) if !c.trim().is_empty() => c.trim().to_string(),
        _ => prompt_line("Enter 6-digit pairing code from `bmserver pair`: ")?,
    };
    if code.is_empty() {
        anyhow::bail!("Pairing cancelled (empty code).");
    }

    let default_dev = detect_hostname();
    let device_name = match device_name_arg {
        Some(d) if !d.trim().is_empty() => d.trim().to_string(),
        _ if auto_yes => default_dev,
        _ => {
            let entered = prompt_line(&format!("Device name [{default_dev}]: "))?;
            if entered.is_empty() {
                default_dev
            } else {
                entered
            }
        }
    };

    let pair = pair_with_bmserver(&url, &code, &device_name)?;
    let cfg = SyncConfig {
        backend: SyncBackendKind::BmServer,
        url: url.clone(),
        user: pair.user.clone(),
        profile: pair.profile.clone(),
        device_id: pair.device_id.clone(),
        device_name: pair.device_name.clone(),
        sync_on_startup: false,
        auto_sync_interval_secs: 0,
        sync_on_save: true,
        trash_remote_deletes: true,
        categories: SyncCategories::default(),
    };

    std::fs::create_dir_all(config_dir)?;
    save_sync_config(config_dir, &cfg)?;
    save_sync_token(config_dir, &pair.token)?;

    println!(
        "Paired '{}' ({}) with {}/{} at {}",
        cfg.device_name, cfg.device_id, cfg.user, cfg.profile, cfg.url
    );

    let backend = BmServerBackend::new(&cfg.url, &pair.token);
    if !auto_yes {
        let local_manifest = scan_directory_manifest(config_dir, Some(&cfg.categories))?;
        if !local_manifest.entries.is_empty() {
            let remote_manifest = backend.manifest()?;
            if !remote_manifest.entries.is_empty() {
                let preview = execute_sync(config_dir, &cfg, &backend, true)?;
                print_sync_report(&preview);
                let ans = prompt_line(
                    "Both local and remote profiles already contain files. Proceed with initial merge? [y/N]: ",
                )?;
                let low = ans.to_ascii_lowercase();
                if low != "y" && low != "yes" {
                    println!("Initial sync skipped. Run `bm --sync` whenever you are ready.");
                    return Ok(());
                }
            }
        }
    }

    let report = execute_sync(config_dir, &cfg, &backend, false)?;
    print_sync_report(&report);
    Ok(())
}

/// Runs `bm --sync` (or dry-run `bm --sync-status`) for `config_dir`.
pub fn run_sync(config_dir: &Path, dry_run: bool) -> Result<()> {
    if !dry_run && is_no_save_mode() {
        return Err(BashMenuError::NoSaveMode.into());
    }
    let cfg = load_sync_config(config_dir)?;
    let token = load_sync_token(config_dir)?;
    warn_if_plain_http(&cfg.url);

    let backend = BmServerBackend::new(&cfg.url, &token);
    let report = execute_sync(config_dir, &cfg, &backend, dry_run)?;
    print_sync_report(&report);
    Ok(())
}

fn print_sync_report(report: &SyncReport) {
    if report.actions.is_empty() {
        if report.dry_run {
            println!("Sync status: up to date (0 pending changes).");
        } else {
            println!("Already up to date.");
        }
        return;
    }

    let verb = if report.dry_run {
        "Pending sync actions"
    } else {
        "Sync complete"
    };
    println!(
        "{verb}: {} upload(s), {} download(s), {} remote rename(s), {} local rename(s), {} remote delete(s), {} local delete(s), {} conflict(s)",
        report.uploaded,
        report.downloaded,
        report.renamed_remote,
        report.renamed_local,
        report.deleted_remote,
        report.deleted_local,
        report.conflicts
    );

    for action in &report.actions {
        match action {
            SyncAction::Upload { path, .. } => println!("  [UP]       {path}"),
            SyncAction::Download { path, .. } => println!("  [DOWN]     {path}"),
            SyncAction::RenameRemote { from, to } => println!("  [MV-REM]   {from} -> {to}"),
            SyncAction::RenameLocal { from, to } => println!("  [MV-LOC]   {from} -> {to}"),
            SyncAction::DeleteRemote { path, .. } => println!("  [DEL-REM]  {path}"),
            SyncAction::DeleteLocal { path } => println!("  [DEL-LOC]  {path}"),
            SyncAction::Conflict {
                path,
                conflict_copy,
                winner,
                ..
            } => {
                let side = match winner {
                    ConflictWinner::Local => "local kept",
                    ConflictWinner::Remote => "remote kept",
                };
                println!("  [CONFLICT] {path} ({side}; saved copy: {conflict_copy})");
            }
        }
    }
}

/// Debounce window before triggering a background sync after a note save/delete.
const SAVE_SYNC_DEBOUNCE: Duration = Duration::from_secs(3);

/// What initiated a background TUI sync run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncTrigger {
    Startup,
    Manual,
    Periodic,
    DebouncedSave,
}

/// Result delivered from the background sync worker thread back to the TUI loop.
#[derive(Debug)]
struct SyncOutcome {
    generation: u64,
    trigger: SyncTrigger,
    result: std::result::Result<SyncReport, String>,
}

/// Current visual badge state for the TUI status gutter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncBadgeState {
    Hidden,
    Syncing,
    Synced,
    Conflict(usize),
    Offline,
}

/// Returns `true` if `report` modified any local files in the active config directory.
fn sync_report_changed_local(report: &SyncReport) -> bool {
    report.downloaded > 0
        || report.renamed_local > 0
        || report.deleted_local > 0
        || report.conflicts > 0
}

/// Formats a concise one-line summary suitable for a TUI toast notification.
fn format_sync_toast(report: &SyncReport) -> String {
    if report.actions.is_empty() {
        return "Profile already up to date.".to_string();
    }
    let mut parts = Vec::new();
    let up = report.uploaded + report.renamed_remote + report.deleted_remote;
    let down = report.downloaded + report.renamed_local + report.deleted_local;
    if up > 0 {
        parts.push(format!("{up}↑"));
    }
    if down > 0 {
        parts.push(format!("{down}↓"));
    }
    if report.conflicts > 0 {
        parts.push(format!("{} conflict(s)", report.conflicts));
    }
    format!("Synced: {}", parts.join(" "))
}

/// Non-blocking single-flight background sync coordinator for the interactive TUI.
pub struct BackgroundSyncManager {
    config_dir: PathBuf,
    allow_sync: bool,
    sync_cfg: Option<SyncConfig>,
    /// True whenever `sync.yml` exists on disk, even if parsing failed (fail-safe for tombstones).
    sync_config_present: bool,
    /// Pending startup/reload parse error toast when `sync.yml` exists but is invalid.
    config_error_toast: Option<ToastNotification>,
    /// Monotonic generation bumped on `reload_config()` to discard stale in-flight outcomes.
    config_generation: u64,
    tx: mpsc::Sender<SyncOutcome>,
    rx: mpsc::Receiver<SyncOutcome>,
    in_flight: bool,
    pending_followup: bool,
    pending_save_at: Option<Instant>,
    last_completed: Option<Instant>,
    unresolved_conflicts: usize,
    badge_state: SyncBadgeState,
    /// Set to `true` when a completed sync updated local files and the TUI should reload.
    pub pending_reload: bool,
}

impl BackgroundSyncManager {
    /// Creates a new manager for `config_dir`. When `allow_sync` is `true` and
    /// `sync.yml` exists with `sync_on_startup: true`, kicks off a non-blocking
    /// startup sync immediately.
    pub fn new(config_dir: PathBuf, allow_sync: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        let (sync_cfg, sync_config_present, config_error_toast) = if allow_sync {
            match load_sync_config_if_present(&config_dir) {
                Ok(Some(cfg)) => (Some(cfg), true, None),
                Ok(None) => (None, false, None),
                Err(e) => (
                    None,
                    has_sync_config(&config_dir),
                    Some(ToastNotification {
                        title: Some("Sync Configuration Error".to_string()),
                        message: e.to_string(),
                        severity: ToastSeverity::Error,
                        timeout_secs: 6.0,
                    }),
                ),
            }
        } else {
            (None, false, None)
        };
        let has_cfg = sync_cfg.is_some();
        let run_startup = sync_cfg.as_ref().is_some_and(|c| c.sync_on_startup);

        let initial_badge = if has_cfg {
            SyncBadgeState::Synced
        } else if sync_config_present {
            SyncBadgeState::Offline
        } else {
            SyncBadgeState::Hidden
        };

        let mut mgr = Self {
            config_dir,
            allow_sync,
            sync_cfg,
            sync_config_present,
            config_error_toast,
            config_generation: 0,
            tx,
            rx,
            in_flight: false,
            pending_followup: false,
            pending_save_at: None,
            last_completed: if has_cfg { Some(Instant::now()) } else { None },
            unresolved_conflicts: 0,
            badge_state: initial_badge,
            pending_reload: false,
        };
        if run_startup {
            mgr.spawn_worker(SyncTrigger::Startup);
        }
        mgr
    }

    /// Takes any pending `sync.yml` parse-error toast generated at startup or reload.
    pub fn take_config_error_toast(&mut self) -> Option<ToastNotification> {
        self.config_error_toast.take()
    }

    /// Re-reads `sync.yml` (e.g. after `MenuAction::Reload`).
    pub fn reload_config(&mut self) {
        self.config_generation = self.config_generation.wrapping_add(1);
        if !self.allow_sync {
            self.sync_cfg = None;
            self.sync_config_present = false;
            self.config_error_toast = None;
            self.badge_state = SyncBadgeState::Hidden;
            return;
        }
        match load_sync_config_if_present(&self.config_dir) {
            Ok(Some(cfg)) => {
                self.sync_cfg = Some(cfg);
                self.sync_config_present = true;
                self.config_error_toast = None;
                if self.badge_state == SyncBadgeState::Hidden {
                    self.badge_state = SyncBadgeState::Synced;
                }
                if self.last_completed.is_none() {
                    self.last_completed = Some(Instant::now());
                }
            }
            Ok(None) => {
                self.sync_cfg = None;
                self.sync_config_present = false;
                self.config_error_toast = None;
                self.badge_state = SyncBadgeState::Hidden;
                self.pending_save_at = None;
                self.pending_followup = false;
                self.pending_reload = false;
                self.unresolved_conflicts = 0;
            }
            Err(e) => {
                self.sync_cfg = None;
                self.sync_config_present = has_sync_config(&self.config_dir);
                self.pending_save_at = None;
                self.pending_followup = false;
                self.badge_state = if self.sync_config_present {
                    SyncBadgeState::Offline
                } else {
                    SyncBadgeState::Hidden
                };
                self.config_error_toast = Some(ToastNotification {
                    title: Some("Sync Configuration Error".to_string()),
                    message: e.to_string(),
                    severity: ToastSeverity::Error,
                    timeout_secs: 6.0,
                });
            }
        }
    }

    /// Returns `true` if notebook deletions should write `deleted_at` tombstones
    /// instead of hard-deleting `.md` files immediately.
    ///
    /// Fails safe to `true` when `sync.yml` exists on disk but has a syntax error
    /// so a temporary typo never causes a permanent hard-delete.
    pub fn should_soft_delete_notes(&self) -> bool {
        if !self.allow_sync {
            return false;
        }
        match &self.sync_cfg {
            Some(cfg) => cfg.categories.notebooks,
            None => self.sync_config_present,
        }
    }

    /// Schedules a debounced background sync after a notebook save or delete.
    pub fn schedule_debounced_save(&mut self) {
        if !self.allow_sync {
            return;
        }
        let enabled = self.sync_cfg.as_ref().is_some_and(|cfg| cfg.sync_on_save);
        if !enabled {
            return;
        }
        if self.in_flight {
            self.pending_followup = true;
        } else {
            self.pending_save_at = Some(Instant::now() + SAVE_SYNC_DEBOUNCE);
        }
    }

    /// Triggers a manual background sync (`{sync}` / `MenuAction::Sync`).
    /// Returns an immediate toast if sync cannot be started right now.
    pub fn trigger_manual(&mut self) -> Option<ToastNotification> {
        if !self.allow_sync || is_no_save_mode() {
            return Some(ToastNotification {
                title: Some("Profile Sync".to_string()),
                message: "Profile sync is unavailable in this mode.".to_string(),
                severity: ToastSeverity::Warning,
                timeout_secs: 4.0,
            });
        }
        if self.sync_cfg.is_none() {
            self.reload_config();
        }
        if self.sync_cfg.is_none() {
            let msg = if has_sync_config(&self.config_dir) {
                "Invalid sync.yml — check configuration and try again."
            } else {
                "Sync is not configured. Run `bm --sync-init <url>` first."
            };
            return Some(ToastNotification {
                title: Some("Profile Sync".to_string()),
                message: msg.to_string(),
                severity: ToastSeverity::Error,
                timeout_secs: 5.0,
            });
        }
        if self.in_flight {
            return Some(ToastNotification::new(
                "Sync already in progress…",
                Some("Profile Sync".to_string()),
                2.5,
            ));
        }
        self.pending_save_at = None;
        self.spawn_worker(SyncTrigger::Manual);
        None
    }

    /// Polls for completed background syncs and fires due debounced/periodic syncs.
    /// Returns any toast notifications to display and whether the badge changed.
    pub fn poll(&mut self) -> (Vec<ToastNotification>, bool) {
        let mut toasts = Vec::new();
        let prev_badge = self.badge_state;

        while let Ok(outcome) = self.rx.try_recv() {
            self.in_flight = false;
            // Discard stale worker outcomes if sync.yml was reloaded/removed mid-flight.
            if outcome.generation != self.config_generation
                || !self.allow_sync
                || self.sync_cfg.is_none()
            {
                if self.allow_sync
                    && self.sync_cfg.is_some()
                    && self.badge_state == SyncBadgeState::Syncing
                {
                    self.badge_state = if self.unresolved_conflicts > 0 {
                        SyncBadgeState::Conflict(self.unresolved_conflicts)
                    } else {
                        SyncBadgeState::Synced
                    };
                }
                continue;
            }
            self.last_completed = Some(Instant::now());
            match outcome.result {
                Ok(report) => {
                    if sync_report_changed_local(&report) {
                        self.pending_reload = true;
                    }
                    if report.conflicts > 0 {
                        self.unresolved_conflicts =
                            self.unresolved_conflicts.saturating_add(report.conflicts);
                        self.badge_state = SyncBadgeState::Conflict(self.unresolved_conflicts);
                        let first_copy = report.actions.iter().find_map(|a| match a {
                            SyncAction::Conflict { conflict_copy, .. } => {
                                Some(conflict_copy.as_str())
                            }
                            _ => None,
                        });
                        let msg = match first_copy {
                            Some(copy) => {
                                format!("{} conflict(s) detected (saved {copy}).", report.conflicts)
                            }
                            None => format!("{} sync conflict(s) detected.", report.conflicts),
                        };
                        toasts.push(ToastNotification {
                            title: Some("Sync Conflict".to_string()),
                            message: msg,
                            severity: ToastSeverity::Warning,
                            timeout_secs: 6.0,
                        });
                    } else {
                        if outcome.trigger == SyncTrigger::Manual {
                            self.unresolved_conflicts = 0;
                        }
                        self.badge_state = if self.unresolved_conflicts > 0 {
                            SyncBadgeState::Conflict(self.unresolved_conflicts)
                        } else {
                            SyncBadgeState::Synced
                        };
                        if outcome.trigger == SyncTrigger::Manual
                            || sync_report_changed_local(&report)
                        {
                            toasts.push(ToastNotification::new(
                                format_sync_toast(&report),
                                Some("Profile Sync".to_string()),
                                3.0,
                            ));
                        }
                    }
                }
                Err(err_msg) => {
                    self.badge_state = SyncBadgeState::Offline;
                    if self.pending_followup {
                        // Avoid hammering an offline server with zero delay.
                        self.pending_followup = false;
                        self.pending_save_at = Some(Instant::now() + SAVE_SYNC_DEBOUNCE);
                    }
                    if outcome.trigger == SyncTrigger::Manual {
                        toasts.push(ToastNotification {
                            title: Some("Sync Failed".to_string()),
                            message: err_msg,
                            severity: ToastSeverity::Error,
                            timeout_secs: 6.0,
                        });
                    }
                }
            }
        }

        if self.allow_sync && !self.in_flight && self.sync_cfg.is_some() {
            if self.pending_followup {
                self.pending_followup = false;
                self.pending_save_at = None;
                self.spawn_worker(SyncTrigger::DebouncedSave);
            } else if let Some(due) = self.pending_save_at {
                if Instant::now() >= due {
                    self.pending_save_at = None;
                    self.spawn_worker(SyncTrigger::DebouncedSave);
                }
            } else if let Some(interval_secs) = self
                .sync_cfg
                .as_ref()
                .map(|c| c.auto_sync_interval_secs)
                .filter(|&s| s > 0)
            {
                let due = self
                    .last_completed
                    .is_none_or(|t| t.elapsed() >= Duration::from_secs(interval_secs));
                if due {
                    self.spawn_worker(SyncTrigger::Periodic);
                }
            }
        }

        (toasts, self.badge_state != prev_badge)
    }

    /// Returns the maximum duration the event loop should sleep before polling
    /// sync again, or `None` when no sync work or timer is pending.
    pub fn next_poll_timeout(&self) -> Option<Duration> {
        if !self.allow_sync || self.sync_cfg.is_none() {
            return None;
        }
        if self.in_flight || self.pending_followup {
            return Some(Duration::from_millis(100));
        }
        if let Some(due) = self.pending_save_at {
            return Some(
                due.saturating_duration_since(Instant::now())
                    .max(Duration::from_millis(50)),
            );
        }
        if let Some(interval_secs) = self
            .sync_cfg
            .as_ref()
            .map(|c| c.auto_sync_interval_secs)
            .filter(|&s| s > 0)
        {
            let interval = Duration::from_secs(interval_secs);
            let rem = self
                .last_completed
                .map(|t| interval.saturating_sub(t.elapsed()))
                .unwrap_or(Duration::ZERO);
            return Some(rem.max(Duration::from_millis(250)));
        }
        None
    }

    /// Formats the status gutter badge text, or `None` when sync is not configured.
    pub fn badge_text(&self, use_nerd: bool) -> Option<String> {
        match self.badge_state {
            SyncBadgeState::Hidden => None,
            SyncBadgeState::Syncing => Some(if use_nerd {
                "󰑐 Syncing…".to_string()
            } else {
                "[Sync...]".to_string()
            }),
            SyncBadgeState::Synced => Some(if use_nerd {
                "󰅠 Synced".to_string()
            } else {
                "[Synced]".to_string()
            }),
            SyncBadgeState::Conflict(n) => Some(if use_nerd {
                format!("󰀦 Sync: !{n}")
            } else {
                format!("[Sync: !{n}]")
            }),
            SyncBadgeState::Offline => Some(if use_nerd {
                "󰅤 Offline".to_string()
            } else {
                "[Offline]".to_string()
            }),
        }
    }

    fn spawn_worker(&mut self, trigger: SyncTrigger) {
        self.in_flight = true;
        self.badge_state = SyncBadgeState::Syncing;
        let config_dir = self.config_dir.clone();
        let generation = self.config_generation;
        let tx = self.tx.clone();

        let spawn_res = std::thread::Builder::new()
            .name("bm-sync".to_string())
            .spawn(move || {
                // Drop guard guarantees the main loop never stays wedged in
                // `in_flight = true` if the worker unwinds unexpectedly.
                struct PanicGuard {
                    tx: Option<mpsc::Sender<SyncOutcome>>,
                    generation: u64,
                    trigger: SyncTrigger,
                }
                impl Drop for PanicGuard {
                    fn drop(&mut self) {
                        if let Some(tx) = self.tx.take() {
                            let _ = tx.send(SyncOutcome {
                                generation: self.generation,
                                trigger: self.trigger,
                                result: Err("Sync worker terminated unexpectedly".to_string()),
                            });
                        }
                    }
                }
                let mut guard = PanicGuard {
                    tx: Some(tx),
                    generation,
                    trigger,
                };
                let result = (|| -> std::result::Result<SyncReport, String> {
                    if is_no_save_mode() {
                        return Err(BashMenuError::NoSaveMode.to_string());
                    }
                    let cfg = load_sync_config(&config_dir).map_err(|e| e.to_string())?;
                    let token = load_sync_token(&config_dir).map_err(|e| e.to_string())?;
                    let backend = BmServerBackend::new(&cfg.url, &token);
                    execute_sync(&config_dir, &cfg, &backend, false).map_err(|e| e.to_string())
                })();
                if let Some(tx) = guard.tx.take() {
                    let _ = tx.send(SyncOutcome {
                        generation,
                        trigger,
                        result,
                    });
                }
            });

        if let Err(e) = spawn_res {
            self.in_flight = false;
            self.badge_state = SyncBadgeState::Offline;
            let _ = self.tx.send(SyncOutcome {
                generation,
                trigger,
                result: Err(format!("Failed to start sync thread: {e}")),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bashmenu_core::SYNC_CONFIG_FILE;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "bm_sync_mgr_{}_{}_{}",
            name,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_valid_sync_yml(dir: &Path) {
        let yml = r#"
backend: bmserver
url: "http://127.0.0.1:2274"
user: andrew
profile: default
device_id: dev1
device_name: testbox
sync_on_startup: false
auto_sync_interval_secs: 0
sync_on_save: true
"#;
        std::fs::write(dir.join(SYNC_CONFIG_FILE), yml).unwrap();
    }

    #[test]
    fn test_unconfigured_manager_hides_badge_and_sleeps_indefinitely() {
        let dir = temp_dir("unconfigured");
        let mgr = BackgroundSyncManager::new(dir.clone(), true);
        assert_eq!(mgr.badge_text(true), None);
        assert_eq!(mgr.badge_text(false), None);
        assert_eq!(mgr.next_poll_timeout(), None);
        assert!(!mgr.should_soft_delete_notes());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_malformed_sync_yml_fails_safe_to_soft_delete_and_surfaces_toast() {
        let dir = temp_dir("malformed");
        std::fs::write(dir.join(SYNC_CONFIG_FILE), "backend: [broken_yaml\n").unwrap();

        let mut mgr = BackgroundSyncManager::new(dir.clone(), true);
        assert!(
            mgr.should_soft_delete_notes(),
            "malformed sync.yml must fail safe to soft-delete tombstones"
        );
        assert_eq!(mgr.badge_text(false).as_deref(), Some("[Offline]"));
        assert!(mgr.take_config_error_toast().is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_reload_removing_sync_yml_discards_stale_inflight_outcome() {
        let dir = temp_dir("stale_worker");
        write_valid_sync_yml(&dir);
        let mut mgr = BackgroundSyncManager::new(dir.clone(), true);
        mgr.in_flight = true;
        let stale_gen = mgr.config_generation;

        // Remove sync.yml and reload while worker is in flight.
        std::fs::remove_file(dir.join(SYNC_CONFIG_FILE)).unwrap();
        mgr.reload_config();
        assert_eq!(mgr.badge_text(false), None);

        // Stale worker finishes with a download.
        let report = SyncReport {
            dry_run: false,
            downloaded: 2,
            ..Default::default()
        };
        mgr.tx
            .send(SyncOutcome {
                generation: stale_gen,
                trigger: SyncTrigger::Periodic,
                result: Ok(report),
            })
            .unwrap();

        let (toasts, _changed) = mgr.poll();
        assert!(toasts.is_empty());
        assert_eq!(mgr.badge_text(false), None);
        assert!(!mgr.pending_reload);
        assert!(!mgr.in_flight);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_sticky_conflict_badge_persists_until_manual_sync() {
        let dir = temp_dir("sticky_conflict");
        write_valid_sync_yml(&dir);
        let mut mgr = BackgroundSyncManager::new(dir.clone(), true);
        let gen = mgr.config_generation;

        // 1. Background sync produces 1 conflict.
        mgr.in_flight = true;
        mgr.tx
            .send(SyncOutcome {
                generation: gen,
                trigger: SyncTrigger::Periodic,
                result: Ok(SyncReport {
                    conflicts: 1,
                    ..Default::default()
                }),
            })
            .unwrap();
        let (toasts, _) = mgr.poll();
        assert_eq!(toasts.len(), 1);
        assert_eq!(mgr.badge_text(false).as_deref(), Some("[Sync: !1]"));

        // 2. Subsequent background clean sync must NOT clear the conflict badge.
        mgr.in_flight = true;
        mgr.tx
            .send(SyncOutcome {
                generation: gen,
                trigger: SyncTrigger::Periodic,
                result: Ok(SyncReport::default()),
            })
            .unwrap();
        let _ = mgr.poll();
        assert_eq!(mgr.badge_text(false).as_deref(), Some("[Sync: !1]"));

        // 3. Manual clean sync clears the sticky conflict badge.
        mgr.in_flight = true;
        mgr.tx
            .send(SyncOutcome {
                generation: gen,
                trigger: SyncTrigger::Manual,
                result: Ok(SyncReport::default()),
            })
            .unwrap();
        let _ = mgr.poll();
        assert_eq!(mgr.badge_text(false).as_deref(), Some("[Synced]"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_debounced_save_coalesces_and_offline_toasts_manual_only() {
        let dir = temp_dir("debounce_offline");
        write_valid_sync_yml(&dir);
        let mut mgr = BackgroundSyncManager::new(dir.clone(), true);
        let gen = mgr.config_generation;

        // Scheduling save while in-flight sets pending_followup instead of spawning.
        mgr.in_flight = true;
        mgr.schedule_debounced_save();
        assert!(mgr.pending_followup);

        // Background offline error produces zero toasts and re-arms debounced timer.
        mgr.tx
            .send(SyncOutcome {
                generation: gen,
                trigger: SyncTrigger::DebouncedSave,
                result: Err("connection refused".into()),
            })
            .unwrap();
        let (toasts, _) = mgr.poll();
        assert!(toasts.is_empty());
        assert_eq!(mgr.badge_text(false).as_deref(), Some("[Offline]"));
        assert!(!mgr.pending_followup);
        assert!(mgr.pending_save_at.is_some());

        // Manual offline error DOES surface an error toast.
        mgr.in_flight = true;
        mgr.tx
            .send(SyncOutcome {
                generation: gen,
                trigger: SyncTrigger::Manual,
                result: Err("connection refused".into()),
            })
            .unwrap();
        let (toasts, _) = mgr.poll();
        assert_eq!(toasts.len(), 1);
        assert_eq!(toasts[0].severity, ToastSeverity::Error);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_reload_with_valid_sync_yml_mid_flight_restores_badge_from_syncing() {
        let dir = temp_dir("reload_mid_flight");
        write_valid_sync_yml(&dir);
        let mut mgr = BackgroundSyncManager::new(dir.clone(), true);
        mgr.in_flight = true;
        mgr.badge_state = SyncBadgeState::Syncing;
        let stale_gen = mgr.config_generation;

        // Pressing F5 reloads valid sync.yml, bumping config_generation while still syncing.
        mgr.reload_config();
        assert_eq!(mgr.badge_text(false).as_deref(), Some("[Sync...]"));

        // Stale worker completes; badge must not stay stuck on Syncing.
        mgr.tx
            .send(SyncOutcome {
                generation: stale_gen,
                trigger: SyncTrigger::Periodic,
                result: Ok(SyncReport::default()),
            })
            .unwrap();
        let (_toasts, changed) = mgr.poll();
        assert!(changed);
        assert!(!mgr.in_flight);
        assert_eq!(mgr.badge_text(false).as_deref(), Some("[Synced]"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

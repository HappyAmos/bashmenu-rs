//! `bmserver` — Lightweight, init-agnostic sync daemon for BashMenu-RS.

mod http_server;
mod storage;

use anyhow::{Context, Result};
use bashmenu_core::{atomic_write_file, is_encrypted_or_local_url, DEFAULT_BMSERVER_PORT};
use clap::{Parser, Subcommand};
use std::fs;
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use storage::{ServerStorage, DEFAULT_PAIR_TTL_SECS};

/// Global shutdown flag toggled by `SIGTERM` / `SIGINT` on Unix.
static GLOBAL_SHUTDOWN: AtomicBool = AtomicBool::new(false);

#[cfg(unix)]
extern "C" fn handle_termination_signal(_sig: libc::c_int) {
    GLOBAL_SHUTDOWN.store(true, Ordering::Relaxed);
}

#[cfg(unix)]
fn install_signal_handlers() {
    // SAFETY: `sigaction` with a handler performing only an atomic store is
    // async-signal-safe.
    unsafe {
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction = handle_termination_signal as *const () as usize;
        libc::sigemptyset(&mut sa.sa_mask);
        sa.sa_flags = 0;
        libc::sigaction(libc::SIGTERM, &sa, std::ptr::null_mut());
        libc::sigaction(libc::SIGINT, &sa, std::ptr::null_mut());
    }
}

#[cfg(not(unix))]
fn install_signal_handlers() {}

/// Lightweight sync API daemon for BashMenu-RS profiles.
#[derive(Parser, Debug)]
#[command(
    name = "bmserver",
    author,
    version = bashmenu_core::FULL_VERSION,
    about = "Lightweight, init-agnostic sync daemon for BashMenu-RS"
)]
struct Cli {
    /// Directory where user profiles and device metadata are stored
    /// (also reads `BMSERVER_DATA_DIR`)
    #[arg(long, global = true)]
    data_dir: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Start the HTTP/HTTPS sync server in the foreground
    Serve {
        /// Address and port to bind (default: 0.0.0.0:2274; also reads `BMSERVER_BIND`)
        #[arg(long)]
        bind: Option<String>,

        /// Optional PEM TLS certificate chain for HTTPS
        #[arg(long, requires = "tls_key")]
        tls_cert: Option<PathBuf>,

        /// Optional PEM TLS private key for HTTPS
        #[arg(long, requires = "tls_cert")]
        tls_key: Option<PathBuf>,

        /// Optional path to write the server PID file (useful for SysVinit/OpenRC)
        #[arg(long)]
        pid_file: Option<PathBuf>,
    },

    /// Generate a one-time 6-digit pairing code for a user/profile
    Pair {
        /// User account name
        user: String,

        /// Profile name under the user (default: "default")
        #[arg(long, default_value = "default")]
        profile: String,

        /// Code lifetime in seconds (clamped to 15..=3600, default: 120)
        #[arg(long, default_value_t = DEFAULT_PAIR_TTL_SECS)]
        ttl: u64,
    },

    /// List all paired devices for a user
    Devices {
        /// User account name
        user: String,
    },

    /// Revoke a paired device by device ID or device name
    Revoke {
        /// User account name
        user: String,

        /// Device ID (e.g. dev_...) or device name
        device: String,
    },
}

fn default_data_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join("bmserver");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        if !home.trim().is_empty() {
            return PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("bmserver");
        }
    }
    PathBuf::from("./bmserver-data")
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let data_dir = cli
        .data_dir
        .or_else(|| {
            std::env::var("BMSERVER_DATA_DIR")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .map(PathBuf::from)
        })
        .unwrap_or_else(default_data_dir);
    let storage = Arc::new(ServerStorage::new(data_dir)?);

    match cli.command {
        Commands::Serve {
            bind,
            tls_cert,
            tls_key,
            pid_file,
        } => {
            let bind_addr = bind
                .or_else(|| {
                    std::env::var("BMSERVER_BIND")
                        .ok()
                        .filter(|s| !s.trim().is_empty())
                })
                .unwrap_or_else(|| format!("0.0.0.0:{DEFAULT_BMSERVER_PORT}"));
            let tls_cfg = match (tls_cert.as_deref(), tls_key.as_deref()) {
                (Some(cert), Some(key)) => {
                    Some(http_server::load_tls_config(http_server::TlsFiles {
                        cert_path: cert,
                        key_path: key,
                    })?)
                }
                _ => None,
            };

            let listener = TcpListener::bind(&bind_addr)
                .with_context(|| format!("failed binding bmserver to {bind_addr}"))?;
            let local_addr = listener.local_addr()?;

            // Install signal handlers BEFORE writing `--pid-file` so early
            // SIGTERM always cleans up the PID file cleanly.
            install_signal_handlers();

            let my_pid = std::process::id().to_string();
            if let Some(ref pid_path) = pid_file {
                atomic_write_file(pid_path, format!("{my_pid}\n").as_bytes(), false)?;
            }

            let shutdown = Arc::new(AtomicBool::new(false));
            let shutdown_poll = Arc::clone(&shutdown);
            std::thread::spawn(move || {
                while !GLOBAL_SHUTDOWN.load(Ordering::Relaxed) {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                shutdown_poll.store(true, Ordering::Relaxed);
            });

            let scheme = if tls_cfg.is_some() { "https" } else { "http" };
            let url_preview = format!("{scheme}://{local_addr}");
            if tls_cfg.is_none() && !is_encrypted_or_local_url(&url_preview) {
                eprintln!(
                    "[bmserver] Warning: serving plain HTTP on {local_addr}. \
                     Bind to your Tailscale IP (100.x.y.z) or pass --tls-cert/--tls-key on untrusted networks."
                );
            }
            println!(
                "bmserver {} listening on {url_preview} (data: {})",
                bashmenu_core::FULL_VERSION,
                storage.data_dir().display()
            );

            let res = http_server::run_server(listener, storage, tls_cfg, shutdown);
            if let Some(ref pid_path) = pid_file {
                if fs::read_to_string(pid_path)
                    .map(|s| s.trim() == my_pid)
                    .unwrap_or(false)
                {
                    let _ = fs::remove_file(pid_path);
                }
            }
            println!("bmserver stopped cleanly.");
            res
        }

        Commands::Pair { user, profile, ttl } => {
            let (code, _exp) = storage.create_pairing_code(&user, &profile, ttl)?;
            println!("One-time pairing code for {user}/{profile}:");
            println!();
            println!("    {code}");
            println!();
            println!(
                "Expires in {}s (single-use, max 5 failed guesses).",
                ttl.clamp(storage::MIN_PAIR_TTL_SECS, storage::MAX_PAIR_TTL_SECS)
            );
            println!(
                "Run on your client:  bm --sync-init http://<server-ip>:{DEFAULT_BMSERVER_PORT}"
            );
            Ok(())
        }

        Commands::Devices { user } => {
            let devices = storage.list_devices(&user)?;
            if devices.is_empty() {
                println!("No paired devices for user '{user}'.");
            } else {
                println!(
                    "{:<22} {:<20} {:<14} LAST SEEN (UTC)",
                    "DEVICE ID", "NAME", "PROFILE"
                );
                for d in devices {
                    println!(
                        "{:<22} {:<20} {:<14} {}",
                        d.device_id, d.device_name, d.profile, d.last_seen
                    );
                }
            }
            Ok(())
        }

        Commands::Revoke { user, device } => {
            let removed = storage.revoke_device(&user, &device)?;
            if removed == 0 {
                println!("No device matching '{device}' found for user '{user}'.");
            } else {
                println!("Revoked {removed} device(s) matching '{device}' for user '{user}'.");
            }
            Ok(())
        }
    }
}

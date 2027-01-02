# Profile Sync & `bmserver`

<a id="index"></a>
## Index

- [← Documentation Index](index.md)
- [Overview](#overview)
- [Running `bmserver`](#running-bmserver)
- [Init Templates](#init-templates)
- [LAN, Tailscale & TLS](#network-security)
- [Multi-User & Multi-Profile Isolation](#isolation)
- [Pairing Flow (6-Digit Codes)](#pairing)
- [Client Configuration (`sync.yml`)](#sync-yml)
- [What Gets Synced (and Excluded)](#sync-scope)
- [CLI Sync Commands](#cli-commands)
- [TUI Background Sync, Badges & `{sync}`](#tui-sync)
- [Tombstones, Conflicts & Trash Recovery](#safety)
- [HTTP API Summary](#http-api)

---

<a id="overview"></a>
## Overview

`bmserver` is a lightweight, init-agnostic HTTP/HTTPS sync daemon for
BashMenu-RS. It synchronizes your active configuration directory—menus, themes,
shortcuts, cheatsheets (`cheat.yml` and `cheat/`), layouts, notebooks, plugins,
scripts, templates, and Interactive Markdown/HTML (`[IMH]`) documents—across
devices using a 3-way reconciliation engine (`bashmenu-core::sync`).

Key design choices:

- **Default port:** `2274` (`B-A-S-H` on a phone keypad).
- **Low memory footprint:** Streams uploads and downloads in small chunks
  (64 MiB per-file limit, max 32 concurrent connections).
- **Zero database required:** Stores plain files per user and profile on disk,
  protected by cross-process advisory locks (`flock(LOCK_EX)` on Unix).
- **Transport-agnostic engine:** `bmserver` is the first `SyncBackend`
  adapter; additional adapters (such as OpenCloud WebDAV or SSH/SFTP) can plug
  into the same reconciliation logic.

---

<a id="running-bmserver"></a>
## Running `bmserver`

Global option:

- `--data-dir <PATH>`: Directory holding user profiles, device records, and
  pending pairing tickets. Also reads `BMSERVER_DATA_DIR`. Defaults to
  `$XDG_DATA_HOME/bmserver` (or `~/.local/share/bmserver`, falling back to
  `./bmserver-data`).

Subcommands:

| Subcommand | Options | Purpose |
| :--- | :--- | :--- |
| `serve` | `--bind <ADDR>`, `--tls-cert <PEM>`, `--tls-key <PEM>`, `--pid-file <PATH>` | Run the HTTP/HTTPS daemon in the foreground. `--bind` defaults to `0.0.0.0:2274` (also reads `BMSERVER_BIND`). `--tls-cert` and `--tls-key` must be passed together. |
| `pair <USER>` | `--profile <NAME>` (default `"default"`), `--ttl <SECS>` (default `120`, clamped `15..=3600`) | Generate a single-use 6-digit pairing code for `<USER>/<PROFILE>`. |
| `devices <USER>` | — | List paired device IDs, names, profiles, and last-seen UTC timestamps. |
| `revoke <USER> <DEVICE>` | — | Revoke paired device(s) matching a device ID (`dev_...`) or device name. |

Start a server quickly in the foreground:

```bash
bmserver serve --bind 0.0.0.0:2274 --data-dir /var/lib/bmserver
```

On Unix, `SIGTERM` and `SIGINT` stop the accept loop cleanly, wait up to 5
seconds for in-flight writes, and remove `--pid-file` (if it still contains
the server's PID).

---

<a id="init-templates"></a>
## Init Templates

Five ready-to-adapt service templates ship in `assets/examples/bmserver/`:

| Init System | Template File | Notes |
| :--- | :--- | :--- |
| systemd | `assets/examples/bmserver/bmserver.service` | Hardened `simple` unit (`ProtectSystem=strict`, `NoNewPrivileges=true`). |
| OpenRC | `assets/examples/bmserver/bmserver.openrc` | Background service with PID file and log output. |
| runit | `assets/examples/bmserver/run` | Foreground script using `chpst -u bmserver:bmserver`. |
| SysVinit | `assets/examples/bmserver/bmserver.init` | Uses `start-stop-daemon` (or `nohup` fallback) and `--pid-file`. |
| launchd (macOS) | `assets/examples/bmserver/com.bashmenu.bmserver.plist` | Runs as `_bmserver` with `RunAtLoad` and `KeepAlive`. |

All five templates default to `/usr/local/bin/bmserver`,
`BMSERVER_BIND=0.0.0.0:2274`, and `BMSERVER_DATA_DIR=/var/lib/bmserver`.
Adjust the binary path (for example, `~/.local/bin/bmserver`), service user,
and `--bind` address for your host.

---

<a id="network-security"></a>
## LAN, Tailscale & TLS

Both `bmserver` and the `bashmenu` client accept plain HTTP on encrypted or
local destinations without warning:

- `https://...` (TLS enabled via `--tls-cert` / `--tls-key` or reverse proxy)
- `http://localhost`, `http://127.0.0.0/8`, and `http://[::1]`
- Tailscale Tailnet addresses: `100.64.0.0/10`, `fd7a:115c:a1e0::/48`, and
  `*.ts.net`

Plain HTTP on a regular LAN or public address (for example,
`http://192.168.1.50:2274`) still works, but prints a warning reminding you to
use Tailscale or TLS on untrusted networks.

For direct HTTPS (pure-Rust `rustls` with `ring`), pass both PEM files:

```bash
bmserver serve \
  --bind 0.0.0.0:2274 \
  --data-dir /var/lib/bmserver \
  --tls-cert /etc/bmserver/fullchain.pem \
  --tls-key /etc/bmserver/privkey.pem
```

For Tailscale-only access without managing certificates, bind directly to your
node's `100.x.y.z` address:

```bash
bmserver serve --bind 100.x.y.z:2274 --data-dir /var/lib/bmserver
```

---

<a id="isolation"></a>
## Multi-User & Multi-Profile Isolation

On disk, `bmserver` isolates every user and profile under `--data-dir`:

```text
<data_dir>/
├── .pairing/                    # Short-lived SHA-256 hashed pairing tickets
└── users/
    └── <user>/
        ├── .lock                # Cross-process flock(LOCK_EX) lock
        ├── devices.json         # Device metadata + SHA-256 token hashes only
        └── profiles/
            └── <profile>/       # Synced config files for this profile
```

- **Identifier rules:** User and profile names must be 1–64 ASCII characters
  matching `[A-Za-z0-9._-]` and cannot start with `.`.
- **Token scoping:** Each paired device receives a bearer token
  (`bm_live_<hex>`) scoped strictly to one `(user, profile)` pair. The server
  stores only the SHA-256 hash in `devices.json` and compares hashes in
  constant time.
- **Permissions:** Server directories are created with mode `0700`; files are
  written with mode `0600` (`0700` when the client sends
  `X-BashMenu-Executable: 1`, keeping files owner-private while preserving
  Unix `+x` metadata in the manifest).

---

<a id="pairing"></a>
## Pairing Flow (6-Digit Codes)

1. Generate a one-time code on the server (using the same `--data-dir` as the
   running daemon):

   ```bash
   bmserver --data-dir /var/lib/bmserver pair alice --profile default --ttl 120
   ```

   Only the SHA-256 hash of the code is stored under `.pairing/`. Each code is
   single-use and expires after `--ttl` seconds (default `120`, clamped to
   `15..=3600`). Five failed guesses across active codes burn them immediately.
   A per-IP rate limiter also blocks an address after 10 failed pairing attempts
   within 120 seconds (HTTP `429`).

2. Pair your client device:

   ```bash
   bm --sync-init http://<server-ip-or-tailnet>:2274
   ```

   You will be prompted for the 6-digit code and a device name (defaulting to
   your system hostname). For non-interactive setup, pass `--sync-code` and
   `--device-name` (plus `-y` / `--yes` to skip the initial merge prompt when
   both local and remote profiles already contain files):

   ```bash
   bm --sync-init http://homelab.ts.net:2274 \
     --sync-code 123-456 --device-name laptop --yes
   ```

3. Pairing writes two local-only files inside the active config directory:
   - `<config_dir>/sync.yml` (never synced)
   - `<config_dir>/.sync-token` (mode `0600`, never synced)

4. Inspect or revoke devices on the server at any time:

   ```bash
   bmserver --data-dir /var/lib/bmserver devices alice
   bmserver --data-dir /var/lib/bmserver revoke alice laptop
   ```

---

<a id="sync-yml"></a>
## Client Configuration (`sync.yml`)

`bm --sync-init` creates `<config_dir>/sync.yml` with the settings below:

```yaml
# BashMenu-RS local sync configuration (never synced)
backend: bmserver
url: http://homelab.ts.net:2274
user: alice
profile: default
device_id: dev_0123456789abcdef
device_name: laptop
sync_on_startup: false
auto_sync_interval_secs: 0
sync_on_save: true
trash_remote_deletes: true
categories:
  config: true
  menus: true
  themes: true
  shortcuts: true
  cheat: true
  layouts: true
  notebooks: true
  plugins: true
  scripts: true
  templates: true
  imh: true
```

| Key | Default | Description |
| :--- | :--- | :--- |
| `backend` | `bmserver` | Active sync backend adapter. |
| `url` | *(required)* | Base URL of the sync server. |
| `user` | *(required)* | Server user account name. |
| `profile` | `"default"` | Named profile under `user`. |
| `device_id` | *(required)* | Server-assigned device ID (`dev_...`). |
| `device_name` | *(required)* | Human-readable label shown by `bmserver devices`. |
| `sync_on_startup` | `false` | Run a non-blocking sync when `bashmenu` launches. |
| `auto_sync_interval_secs` | `0` | Periodic background sync interval in seconds (`0` disables). |
| `sync_on_save` | `true` | Trigger a 3-second debounced sync after saving or deleting a note. |
| `trash_remote_deletes` | `true` | Move remotely deleted non-notebook files to `sync-trash/` instead of deleting them permanently. |
| `categories.*` | `true` | Per-category include toggles (all 11 enabled by default). |

Press `F5` in `bashmenu` after editing `sync.yml` to reload it live.

---

<a id="sync-scope"></a>
## What Gets Synced (and Excluded)

Category mapping inside the active config directory:

| Category | Paths |
| :--- | :--- |
| `config` | `bashmenu.yml` |
| `menus` | Top-level `*.mnu` files (including `bashmenu.mnu`) |
| `themes` | `bashmenu.themes` |
| `shortcuts` | `shortcuts.yml` |
| `cheat` | `cheat.yml` and `cheat/` (default `dir: "{config}/cheat"`) |
| `layouts` | `layouts/` |
| `notebooks` | `notebooks/` (Markdown notes, attachments, and `.notebook.yml`) |
| `plugins` | `plugins/` |
| `scripts` | `scripts/` |
| `templates` | `templates/` |
| `imh` | `imh/` |

Always excluded (case-insensitive):

- `assets/`, `locales/`, `fonts/`, `.git/`, `.install-meta`
- `sync.yml` and `.sync-token`
- `*.bak`, `*.swp`, `*.tmp`, `.DS_Store`, `Thumbs.db`
- All dotfiles and dotdirs except `.notebook.yml` as a leaf file inside
  `notebooks/`
- Symlinks (skipped during scan and rejected during transfer)

Local state and recovery caches live outside the config directory under
`$XDG_CACHE_HOME/bashmenu` (default `~/.cache/bashmenu`), keyed by a
24-character SHA-256 hash of `(config_dir, url, user, profile)` so multiple
configs and profiles stay isolated on the same machine:

- **Base manifest:** `~/.cache/bashmenu/sync/<hash>.json`
- **Trash backups:** `~/.cache/bashmenu/sync-trash/<hash>/<YYYYMMDD-HHMMSS>/`

---

<a id="cli-commands"></a>
## CLI Sync Commands

| Flag | Description |
| :--- | :--- |
| `--sync-init <URL>` | Pair the active config directory with `bmserver` and run initial sync. |
| `--sync-code <CODE>` | Provide the 6-digit pairing code non-interactively (requires `--sync-init`). |
| `--device-name <NAME>` | Override device name during pairing (requires `--sync-init`). |
| `--sync` | Execute a 3-way profile sync now. |
| `--sync-status` | Dry-run preview of pending sync actions without changing local or remote files. |
| `-y`, `--yes` | Skip confirmation prompt during initial merge on `--sync-init`. |

All CLI sync commands honor `--repo`, `--local`, and standard config paths.
They cannot be combined with `--no-config`. Under `-N` / `--no-save`,
`--sync-init` and `--sync` exit immediately before touching the network (so a
one-time pairing code is never burned), while `--sync-status` still previews
pending changes.

Report lines printed by `--sync` and `--sync-status`:

- `[UP]` / `[DOWN]`: Upload or download (preserving Unix `+x` mode `0755`).
- `[MV-REM]` / `[MV-LOC]`: UUID-matched notebook or attachment rename.
- `[DEL-REM]` / `[DEL-LOC]`: Remote delete or local delete/trash move.
- `[CONFLICT]`: Two-sided edit preserved with a `.conflict-<ts>` copy.

---

<a id="tui-sync"></a>
## TUI Background Sync, Badges & `{sync}`

When `sync.yml` is present in the active config directory, `bashmenu` starts a
single-flight `BackgroundSyncManager` worker thread (`bm-sync`):

- **Disable guards:** Background sync is disabled under `--no-save`,
  `--no-config`, `--repo`, standalone pickers, `--imarkdown`/`--imh`, `--calc`,
  and `--clock`.
- **Automatic triggers:**
  - Startup sync when `sync_on_startup: true`.
  - Periodic sync every `auto_sync_interval_secs` seconds (when `> 0`).
  - Debounced sync 3 seconds after saving or deleting a note when
    `sync_on_save: true` (coalescing rapid edits if a sync is already running).
- **Manual trigger (`{sync}`):** Bind `{sync}` as a `type: builtin` shortcut
  or menu item. `defaults/shortcuts.yml` ships `<leader> s` pointing to
  `{sync}` with `enabled: false` and `show_in_gutter: false`. Enable it in
  `shortcutedit` (`F9`) or `shortcuts.yml`.
- **Roaming hot-reload:** When a completed sync downloads files, renames or
  deletes local files, or writes a conflict copy, `bashmenu` automatically
  reloads menus, configs, themes, shortcuts, and layouts once you return to the
  main menu with no modal or leader chord open.
- **Status gutter badges** (hidden when `sync.yml` is absent):

| State | Nerd Font Badge | ASCII Fallback | Notes |
| :--- | :--- | :--- | :--- |
| Syncing | `󰑐 Syncing…` | `[Sync...]` | Worker thread is active. |
| Synced | `󰅠 Synced` | `[Synced]` | Clean state with no unresolved conflicts. |
| Conflict | `󰀦 Sync: !N` | `[Sync: !N]` | Sticky across background clean syncs; clears after a clean manual `{sync}`. |
| Offline | `󰅤 Offline` | `[Offline]` | Background errors stay quiet; manual `{sync}` shows an error toast. |

If `sync.yml` exists on disk but fails to parse, `bashmenu` displays a **Sync
Configuration Error** toast, shows `[Offline]`, and fails safe to soft-delete
tombstones so a typo never permanently hard-deletes a note.

---

<a id="safety"></a>
## Tombstones, Conflicts & Trash Recovery

- **Notebook tombstones (`deleted_at`):** When sync is enabled for `notebooks`
  (or `sync.yml` is present but malformed), deleting a note in the TUI writes a
  `deleted_at` UTC ISO-8601 timestamp into the note's YAML frontmatter instead
  of hard-deleting the `.md` file. Other devices see the tombstone and hide the
  note instead of re-uploading it.
- **UUID-aware renames:** Unique `id:` UUIDs in `notebooks/**/*.md` let the
  planner emit `RenameLocal` or `RenameRemote` (along with matching sibling
  `attachments/<slug>/...` files). If both devices edited the note content
  concurrently, it still emits a conflict copy.
- **Conflict resolution:** When both sides change the same file since the last
  sync, the side with the newer `mtime` remains at the canonical path and the
  losing copy is saved alongside it as `<stem>.conflict-<YYYYMMDD-HHMMSS>.<ext>`
  (adding `-2`, `-3`, ... on collision). Notebook conflict copies automatically
  receive a fresh UUID v4 `id:` so they never collide with the live note.
- **Optimistic concurrency:** Uploads and deletes pass `If-Match` (SHA-256) or
  `If-None-Match: *`. Downloads verify the server `ETag` SHA-256 before
  replacing local files. Partial sync failures still checkpoint completed
  actions to the base manifest cache.
- **Remote delete safety net:** When a non-notebook file is deleted remotely
  and `trash_remote_deletes: true`, BashMenu moves the local copy to
  `~/.cache/bashmenu/sync-trash/<hash>/<YYYYMMDD-HHMMSS>/` instead of removing
  it permanently.

---

<a id="http-api"></a>
## HTTP API Summary

| Method & Path | Auth | Purpose |
| :--- | :--- | :--- |
| `GET /v1/health` | Public | Service name, version, and API version (`1`). |
| `POST /v1/pair` | Public (rate-limited) | Redeem a 6-digit pairing code (`{ code, device_name }`). |
| `GET /v1/manifest` | Bearer | Fetch `SyncManifest` for the token's `(user, profile)`. |
| `GET /v1/files/<path>` | Bearer | Stream file bytes with SHA-256 `ETag`. |
| `PUT /v1/files/<path>` | Bearer | Stream upload (max 64 MiB); honors `If-Match`, `If-None-Match: *`, and `X-BashMenu-Executable: 1`. |
| `POST /v1/move` | Bearer | Atomic rename (`{ from, to }`); returns `409` if destination exists. |
| `DELETE /v1/files/<path>` | Bearer | Delete file; honors optional `If-Match` SHA-256. |

Server guardrails enforce a 4 KiB request line cap, 16 KiB header/JSON limit,
30-second request deadline, no `Transfer-Encoding` (`501`), zero redirects on
the client, and no internal filesystem path leaks in error responses.

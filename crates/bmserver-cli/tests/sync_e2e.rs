//! End-to-end integration tests for `bmserver` + `BmServerBackend`.

use bashmenu_core::{
    execute_sync, pair_with_bmserver, sync_state_cache_path, BmServerBackend, PutCondition,
    SyncBackend, SyncBackendKind, SyncCategories, SyncConfig,
};
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

static TEST_SEQ: AtomicU64 = AtomicU64::new(1);

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "bmserver-e2e-{tag}-{}-{}",
        std::process::id(),
        TEST_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

struct ServerGuard {
    child: Child,
}

impl Drop for ServerGuard {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start_server(data_dir: &Path, port: u16) -> ServerGuard {
    let bin = env!("CARGO_BIN_EXE_bmserver");
    let child = Command::new(bin)
        .args([
            "--data-dir",
            data_dir.to_str().unwrap(),
            "serve",
            "--bind",
            &format!("127.0.0.1:{port}"),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn bmserver");

    let guard = ServerGuard { child };
    let url = format!("http://127.0.0.1:{port}");
    let probe = BmServerBackend::new(&url, "");
    for _ in 0..40 {
        if probe.health().is_ok() {
            return guard;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("bmserver did not become healthy on {url}");
}

fn create_pair_code(data_dir: &Path, user: &str, profile: &str) -> String {
    let bin = env!("CARGO_BIN_EXE_bmserver");
    let out = Command::new(bin)
        .args([
            "--data-dir",
            data_dir.to_str().unwrap(),
            "pair",
            user,
            "--profile",
            profile,
        ])
        .output()
        .expect("run bmserver pair");
    assert!(out.status.success(), "pair cmd failed: {:?}", out);
    let stdout = String::from_utf8_lossy(&out.stdout);
    stdout
        .lines()
        .map(str::trim)
        .find(|l| l.len() == 7 && l.as_bytes()[3] == b'-')
        .expect("pairing code in stdout")
        .to_string()
}

fn revoke_device(data_dir: &Path, user: &str, device: &str) {
    let bin = env!("CARGO_BIN_EXE_bmserver");
    let out = Command::new(bin)
        .args([
            "--data-dir",
            data_dir.to_str().unwrap(),
            "revoke",
            user,
            device,
        ])
        .output()
        .expect("run bmserver revoke");
    assert!(out.status.success());
}

fn send_raw_http(port: u16, raw_req: &str) -> String {
    let mut stream = TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
    stream.write_all(raw_req.as_bytes()).unwrap();
    stream.flush().unwrap();
    let mut resp = String::new();
    let _ = stream.read_to_string(&mut resp);
    resp
}

#[test]
fn test_bmserver_multi_device_multi_profile_and_revoke() {
    let server_data = temp_dir("srv");
    let box_a = temp_dir("box-a");
    let box_b = temp_dir("box-b");
    let box_work = temp_dir("box-work");

    let port = free_port();
    let _guard = start_server(&server_data, port);
    let url = format!("http://127.0.0.1:{port}");

    // Pair Box A -> andrew/default
    let code_a = create_pair_code(&server_data, "andrew", "default");
    let pair_a = pair_with_bmserver(&url, &code_a, "box-a").expect("pair box-a");
    assert_eq!(pair_a.user, "andrew");
    assert_eq!(pair_a.profile, "default");

    // Reusing the same one-time code must fail.
    assert!(pair_with_bmserver(&url, &code_a, "replay").is_err());

    // Pair Box B -> andrew/default
    let code_b = create_pair_code(&server_data, "andrew", "default");
    let pair_b = pair_with_bmserver(&url, &code_b, "box-b").expect("pair box-b");

    // Pair Work config -> andrew/work (separate profile on same user!)
    let code_w = create_pair_code(&server_data, "andrew", "work");
    let pair_w = pair_with_bmserver(&url, &code_w, "box-work").expect("pair box-work");
    assert_eq!(pair_w.profile, "work");

    // Pair separate user `bob` -> verify strict multi-user isolation!
    let code_bob = create_pair_code(&server_data, "bob", "default");
    let pair_bob = pair_with_bmserver(&url, &code_bob, "bob-box").expect("pair bob");
    let backend_bob = BmServerBackend::new(&url, &pair_bob.token);

    // Seed Box A with config, script, and a UUID-bearing Markdown note.
    fs::create_dir_all(box_a.join("notebooks/Notes")).unwrap();
    fs::create_dir_all(box_a.join("scripts")).unwrap();
    fs::write(box_a.join("bashmenu.yml"), b"theme: default\n").unwrap();
    fs::write(box_a.join("scripts/deploy.sh"), b"#!/bin/sh\necho ok\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(
            box_a.join("scripts/deploy.sh"),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }
    fs::write(
        box_a.join("notebooks/Notes/alpha.md"),
        b"---\nid: 11111111-1111-4111-8111-111111111111\ntitle: Alpha\ncreated: 2027-01-01T00:00:00Z\nmodified: 2027-01-01T00:00:00Z\n---\nHello\n",
    )
    .unwrap();

    // Seed Work config with its own distinct bashmenu.yml.
    fs::write(box_work.join("bashmenu.yml"), b"theme: work-only\n").unwrap();

    let cfg_a = SyncConfig {
        backend: SyncBackendKind::BmServer,
        url: url.clone(),
        user: pair_a.user.clone(),
        profile: pair_a.profile.clone(),
        device_id: pair_a.device_id.clone(),
        device_name: pair_a.device_name.clone(),
        sync_on_startup: false,
        auto_sync_interval_secs: 0,
        sync_on_save: true,
        trash_remote_deletes: true,
        categories: SyncCategories::default(),
    };
    let cfg_b = SyncConfig {
        device_id: pair_b.device_id.clone(),
        device_name: pair_b.device_name.clone(),
        ..cfg_a.clone()
    };
    let cfg_w = SyncConfig {
        profile: pair_w.profile.clone(),
        device_id: pair_w.device_id.clone(),
        device_name: pair_w.device_name.clone(),
        ..cfg_a.clone()
    };

    let backend_a = BmServerBackend::new(&url, &pair_a.token);
    let backend_b = BmServerBackend::new(&url, &pair_b.token);
    let backend_w = BmServerBackend::new(&url, &pair_w.token);

    // 1. Box A pushes to andrew/default.
    let r_a1 = execute_sync(&box_a, &cfg_a, &backend_a, false).unwrap();
    assert_eq!(r_a1.uploaded, 3);

    // Bob's manifest must remain completely empty (multi-user isolation).
    assert!(backend_bob.manifest().unwrap().entries.is_empty());

    // 2. Work profile pushes independently without touching andrew/default.
    let r_w1 = execute_sync(&box_work, &cfg_w, &backend_w, false).unwrap();
    assert_eq!(r_w1.uploaded, 1);
    assert_eq!(r_w1.downloaded, 0);

    // 3. Box B pulls from andrew/default — gets Box A's 3 files, NOT work's!
    let r_b1 = execute_sync(&box_b, &cfg_b, &backend_b, false).unwrap();
    assert_eq!(r_b1.downloaded, 3);
    assert_eq!(
        fs::read_to_string(box_b.join("bashmenu.yml")).unwrap(),
        "theme: default\n"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(box_b.join("scripts/deploy.sh"))
            .unwrap()
            .permissions()
            .mode();
        assert_ne!(
            mode & 0o111,
            0,
            "expected +x preserved on scripts/deploy.sh"
        );
    }

    // 4. Rename note on Box A -> Box B renames locally via UUID match!
    fs::rename(
        box_a.join("notebooks/Notes/alpha.md"),
        box_a.join("notebooks/Notes/beta.md"),
    )
    .unwrap();
    let r_a2 = execute_sync(&box_a, &cfg_a, &backend_a, false).unwrap();
    assert_eq!(r_a2.renamed_remote, 1);

    let r_b2 = execute_sync(&box_b, &cfg_b, &backend_b, false).unwrap();
    assert_eq!(r_b2.renamed_local, 1);
    assert!(!box_b.join("notebooks/Notes/alpha.md").exists());
    assert!(box_b.join("notebooks/Notes/beta.md").exists());

    // 5. Two-sided conflict on beta.md creates a conflict copy with a FRESH UUID.
    fs::write(
        box_a.join("notebooks/Notes/beta.md"),
        b"---\nid: 11111111-1111-4111-8111-111111111111\ntitle: Beta\n---\nFrom A\n",
    )
    .unwrap();
    fs::write(
        box_b.join("notebooks/Notes/beta.md"),
        b"---\nid: 11111111-1111-4111-8111-111111111111\ntitle: Beta\n---\nFrom B\n",
    )
    .unwrap();
    let r_a3 = execute_sync(&box_a, &cfg_a, &backend_a, false).unwrap();
    assert_eq!(r_a3.uploaded, 1);
    let r_b3 = execute_sync(&box_b, &cfg_b, &backend_b, false).unwrap();
    assert_eq!(r_b3.conflicts, 1);

    let conflict_file = fs::read_dir(box_b.join("notebooks/Notes"))
        .unwrap()
        .flatten()
        .find(|e| e.file_name().to_string_lossy().contains(".conflict-"))
        .expect("conflict copy created")
        .path();
    let conflict_text = fs::read_to_string(&conflict_file).unwrap();
    assert!(!conflict_text.contains("11111111-1111-4111-8111-111111111111"));

    // 6. Optimistic concurrency: If-None-Match on existing file & move overwrite -> 409.
    assert!(backend_a
        .put_file("bashmenu.yml", b"x", &PutCondition::IfNoneMatch, false)
        .is_err());
    assert!(backend_a
        .put_file(
            "bashmenu.yml",
            b"x",
            &PutCondition::IfMatch("deadbeef".into()),
            false
        )
        .is_err());
    assert!(backend_a
        .move_file("scripts/deploy.sh", "bashmenu.yml")
        .is_err());

    // 7. Revoke Box B -> Box B immediately gets 401 while Box A still works.
    revoke_device(&server_data, "andrew", "box-b");
    assert!(backend_b.manifest().is_err());
    assert!(backend_a.manifest().is_ok());

    let _ = fs::remove_file(sync_state_cache_path(&box_a, &cfg_a));
    let _ = fs::remove_file(sync_state_cache_path(&box_b, &cfg_b));
    let _ = fs::remove_file(sync_state_cache_path(&box_work, &cfg_w));
    let _ = fs::remove_dir_all(&server_data);
    let _ = fs::remove_dir_all(&box_a);
    let _ = fs::remove_dir_all(&box_b);
    let _ = fs::remove_dir_all(&box_work);
}

#[test]
fn test_bmserver_security_hardening_http_and_pairing_burn() {
    let server_data = temp_dir("sec");
    let port = free_port();
    let _guard = start_server(&server_data, port);
    let url = format!("http://127.0.0.1:{port}");

    // 1. Malformed Content-Length -> 400 (never silently coerced to 0).
    let resp_bad_cl = send_raw_http(
        port,
        "PUT /v1/files/bashmenu.yml HTTP/1.1\r\nHost: localhost\r\nContent-Length: nope\r\n\r\n",
    );
    assert!(resp_bad_cl.starts_with("HTTP/1.1 400"));

    // 2. Transfer-Encoding: chunked -> 501 Not Implemented (never 0-byte truncation).
    let resp_chunked = send_raw_http(
        port,
        "PUT /v1/files/bashmenu.yml HTTP/1.1\r\nHost: localhost\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
    );
    assert!(resp_chunked.starts_with("HTTP/1.1 501"));

    // 3. Unauthenticated large PUT rejected with 401 before reading body.
    let resp_unauth = send_raw_http(
        port,
        "PUT /v1/files/bashmenu.yml HTTP/1.1\r\nHost: localhost\r\nContent-Length: 999999\r\n\r\n",
    );
    assert!(resp_unauth.starts_with("HTTP/1.1 401"));

    // 4. 5-strike pairing burn destroys active code and returns 429.
    let code = create_pair_code(&server_data, "andrew", "default");
    let wrong = if code == "000-000" {
        "111-111"
    } else {
        "000-000"
    };
    for _ in 0..4 {
        assert!(pair_with_bmserver(&url, wrong, "attacker").is_err());
    }
    let fifth = pair_with_bmserver(&url, wrong, "attacker").unwrap_err();
    assert!(
        fifth.to_string().contains("too many attempts"),
        "expected 429 burn message, got: {fifth}"
    );
    // Even the real code is now burned.
    assert!(pair_with_bmserver(&url, &code, "legit").is_err());

    let _ = fs::remove_dir_all(&server_data);
}

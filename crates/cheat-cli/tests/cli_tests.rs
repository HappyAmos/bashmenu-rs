//! Integration tests for `cheat-cli`.

use std::fs;
use std::process::Command;
use tempfile::tempdir;

#[test]
fn test_cheat_cli_directory_and_listing() {
    let dir = tempdir().expect("tempdir");
    let cheats_dir = dir.path().join("cheats");
    fs::create_dir_all(&cheats_dir).expect("create cheats dir");

    let config_file = dir.path().join("cheat.yml");
    fs::write(&config_file, format!("dir: {}\n", cheats_dir.display())).expect("write config");

    let cheat_md = cheats_dir.join("test-tool.md");
    fs::write(
        &cheat_md,
        "---\ntitle: Test Tool\ntags: [tool, automation]\n---\n# Test Tool\nUsage guide.",
    )
    .expect("write markdown");

    // Build path to binary
    let bin_path = env!("CARGO_BIN_EXE_cheat");

    // Test -d / --directory
    let output = Command::new(bin_path)
        .env("CHEAT_CONFIG", &config_file)
        .arg("-d")
        .output()
        .expect("run -d");

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.trim().ends_with("cheats"));

    // Test -l (unfiltered list)
    let output = Command::new(bin_path)
        .env("CHEAT_CONFIG", &config_file)
        .arg("-l")
        .output()
        .expect("run -l");

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("test-tool.md"));
    assert!(stdout.contains("[tool, automation]"));

    // Test -l with query matching tag
    let output = Command::new(bin_path)
        .env("CHEAT_CONFIG", &config_file)
        .args(["-l", "automation"])
        .output()
        .expect("run -l automation");

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("test-tool.md"));

    // Test -s with query matching full text
    let output = Command::new(bin_path)
        .env("CHEAT_CONFIG", &config_file)
        .args(["-s", "guide"])
        .output()
        .expect("run -s guide");

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("test-tool.md"));

    // Test non-existent search exits 1
    let output = Command::new(bin_path)
        .env("CHEAT_CONFIG", &config_file)
        .args(["-l", "nonexistent"])
        .output()
        .expect("run -l nonexistent");

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("No markdown file matched 'nonexistent'"));

    // Test no arguments exits 1 and prints help
    let output = Command::new(bin_path)
        .env("CHEAT_CONFIG", &config_file)
        .output()
        .expect("run with no args");

    assert!(!output.status.success());
}

#[test]
fn test_cheat_localized_help_output() {
    let bin_path = env!("CARGO_BIN_EXE_cheat");

    let repo_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let es = Command::new(bin_path)
        .env("BASHMENU_REPO_DIR", &repo_root)
        .args(["--repo", "--locale", "es_es", "--help"])
        .output()
        .expect("run cheat --repo --locale es_es --help");
    assert!(es.status.success());
    let es_stdout = String::from_utf8_lossy(&es.stdout);
    assert!(
        es_stdout.contains("Consultar y mostrar hojas de trucos")
            && es_stdout.contains("Mostrar ayuda")
            && es_stdout.contains("Uso:"),
        "Expected Spanish --help output, got:\n{}",
        es_stdout
    );

    let en = Command::new(bin_path)
        .args(["--locale", "en_us", "--help"])
        .output()
        .expect("run cheat --locale en_us --help");
    assert!(en.status.success());
    let en_stdout = String::from_utf8_lossy(&en.stdout);
    assert!(
        en_stdout.contains("Query and display cheatsheets.")
            && en_stdout.contains("Print help")
            && en_stdout.contains("Usage:")
            && en_stdout.contains("-w, --web")
            && en_stdout.contains("-t, --tty")
            && en_stdout.contains("https://cheat.sh"),
        "Expected English --help output documenting -w/--web, -t/--tty, and https://cheat.sh, got:\n{}",
        en_stdout
    );
    assert!(
        es_stdout.contains("-w, --web")
            && es_stdout.contains("-t, --tty")
            && es_stdout.contains("https://cheat.sh"),
        "Expected Spanish --help output documenting -w/--web, -t/--tty, and https://cheat.sh, got:\n{}",
        es_stdout
    );
}

#[test]
fn test_cheat_tty_flag_prints_local_file_directly_to_stdout() {
    let dir = tempdir().expect("tempdir");
    let cheats_dir = dir.path().join("cheats");
    fs::create_dir_all(&cheats_dir).expect("create cheats dir");

    let config_file = dir.path().join("cheat.yml");
    fs::write(&config_file, format!("dir: {}\n", cheats_dir.display())).expect("write config");

    let raw_md = "# Direct TTY\nPlain stdout output.\n";
    fs::write(cheats_dir.join("direct.md"), raw_md).expect("write direct.md");

    let bin_path = env!("CARGO_BIN_EXE_cheat");
    let output = Command::new(bin_path)
        .env("CHEAT_CONFIG", &config_file)
        .args(["-t", "direct"])
        .output()
        .expect("run cheat -t direct");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout, raw_md);
}

#[cfg(unix)]
#[test]
fn test_cheat_web_flag_invokes_curl_with_cheat_sh_url() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempdir().expect("tempdir");
    let fake_curl = dir.path().join("curl");
    // Mock curl prints all arguments so we can verify timeout flags and exact cheat.sh requests offline
    fs::write(&fake_curl, "#!/bin/sh\necho \"MOCK_CURL:$*\"\n").expect("write mock curl");
    let mut perms = fs::metadata(&fake_curl).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&fake_curl, perms).unwrap();

    let bin_path = env!("CARGO_BIN_EXE_cheat");

    // 1. `cheat --web curl` -> https://cheat.sh/curl with explicit timeouts
    let out_query = Command::new(bin_path)
        .env("PATH", dir.path())
        .args(["--web", "curl"])
        .output()
        .expect("run cheat --web curl");
    assert!(out_query.status.success());
    let stdout_query = String::from_utf8_lossy(&out_query.stdout);
    assert!(
        stdout_query.contains("--connect-timeout 5") && stdout_query.contains("--max-time 15"),
        "Expected --connect-timeout 5 and --max-time 15, got: {stdout_query}"
    );
    assert!(
        stdout_query.trim().ends_with("https://cheat.sh/curl"),
        "Expected https://cheat.sh/curl, got: {stdout_query}"
    );

    // 2. `cheat -w` (no arguments) -> standard document https://cheat.sh/
    let out_bare = Command::new(bin_path)
        .env("PATH", dir.path())
        .arg("-w")
        .output()
        .expect("run cheat -w");
    assert!(out_bare.status.success());
    let stdout_bare = String::from_utf8_lossy(&out_bare.stdout);
    assert!(
        stdout_bare.contains("--connect-timeout 5") && stdout_bare.contains("--max-time 15"),
        "Expected --connect-timeout 5 and --max-time 15, got: {stdout_bare}"
    );
    assert!(
        stdout_bare.trim().ends_with("https://cheat.sh/"),
        "Expected https://cheat.sh/ for bare -w, got: {stdout_bare}"
    );
}

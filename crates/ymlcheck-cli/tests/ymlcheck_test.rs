use std::process::Command;

#[test]
fn test_ymlcheck_help_contains_locale_flag() {
    let bin = env!("CARGO_BIN_EXE_ymlcheck");
    let output = Command::new(bin)
        .arg("--help")
        .output()
        .expect("ymlcheck --help must run");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("-l, --locale") || stdout.contains("--locale"),
        "Help must document -l / --locale flag: {}",
        stdout
    );
}

#[test]
fn test_ymlcheck_locale_validation_success() {
    let bin = env!("CARGO_BIN_EXE_ymlcheck");
    let locales_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../locales");
    let mut locale_files: Vec<std::path::PathBuf> = std::fs::read_dir(&locales_dir)
        .expect("locales/ directory must exist")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("yml"))
        })
        .collect();
    locale_files.sort();
    assert!(
        locale_files.len() >= 3,
        "Expected at least en_us.yml, es_es.yml, and ar_sa.yml"
    );

    let mut cmd = Command::new(bin);
    cmd.arg("-l");
    for path in &locale_files {
        cmd.arg(path);
    }
    let output = cmd.output().expect("ymlcheck -l must run");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "All locale files must pass validation. Output: {}",
        stdout
    );
    assert!(stdout.contains("100% key parity"));
    assert!(
        !stdout.contains("[WARNING]"),
        "Locale files must not define unknown keys. Output: {}",
        stdout
    );
}

#[test]
fn test_ymlcheck_locale_validation_missing_key() {
    let bin = env!("CARGO_BIN_EXE_ymlcheck");
    let tmp_dir = std::env::temp_dir().join(format!("ymlcheck_test_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp_dir);
    let incomplete_locale = tmp_dir.join("incomplete.yml");
    std::fs::write(&incomplete_locale, "common:\n  buttons:\n    ok: 'OK'\n")
        .expect("must write incomplete locale");

    let output = Command::new(bin)
        .arg("-l")
        .arg(&incomplete_locale)
        .output()
        .expect("ymlcheck -l must run");
    assert!(
        !output.status.success(),
        "Incomplete locale must fail validation"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("missing"));

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

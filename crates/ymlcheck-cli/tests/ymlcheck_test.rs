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

#[test]
fn test_ymlcheck_help_contains_imh_flags() {
    let bin = env!("CARGO_BIN_EXE_ymlcheck");
    let output = Command::new(bin)
        .arg("--help")
        .output()
        .expect("ymlcheck --help must run");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("--imh"),
        "Help must document --imh: {}",
        stdout
    );
    assert!(
        stdout.contains("--no-lint-scripts"),
        "Help must document --no-lint-scripts: {}",
        stdout
    );
    assert!(
        stdout.contains("--allow-perl-check"),
        "Help must document --allow-perl-check: {}",
        stdout
    );
}

#[test]
fn test_ymlcheck_bundled_imh_files_pass_explicit_and_autodetect() {
    let bin = env!("CARGO_BIN_EXE_ymlcheck");
    let imh_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../defaults/imh");
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(&imh_dir)
        .expect("defaults/imh/ must exist")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file())
        .collect();
    files.sort();
    assert!(!files.is_empty(), "Expected bundled IMH files");

    // Explicit --imh mode
    let mut cmd = Command::new(bin);
    cmd.arg("--imh");
    for f in &files {
        cmd.arg(f);
    }
    let output = cmd.output().expect("ymlcheck --imh must run");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "All bundled IMH files must pass --imh. Output:\n{}",
        stdout
    );

    // Auto-detection without --imh flag
    let mut auto_cmd = Command::new(bin);
    for f in &files {
        auto_cmd.arg(f);
    }
    let auto_out = auto_cmd.output().expect("ymlcheck auto-detect must run");
    let auto_stdout = String::from_utf8_lossy(&auto_out.stdout);
    assert!(
        auto_out.status.success(),
        "All bundled IMH files must pass auto-detection. Output:\n{}",
        auto_stdout
    );
    assert!(
        auto_stdout.contains("Validating IMH document"),
        "Auto-detection must dispatch to IMH validator: {}",
        auto_stdout
    );
}

#[test]
fn test_ymlcheck_imh_structural_and_crossref_errors() {
    let bin = env!("CARGO_BIN_EXE_ymlcheck");
    let tmp_dir = std::env::temp_dir().join(format!("ymlcheck_imh_struct_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();

    let bad_doc = tmp_dir.join("broken.html");
    std::fs::write(
        &bad_doc,
        r##"---
title: Broken IMH
interactive: true
width: 150%
refresh: 0
refresh_action: ghost_refresh
bogus_key: 123
vars:
  good_var: 10
  bad_var: [1, 2]
---
<section id="p1">
<center><a href="#missing_page">Tab</a></center>
{run: missing_script}
<row><col>
[bold]Unclosed BBCode
<input type="text" name="dup_field" />
<input type="text" name="dup_field" />
</row></col>
{var:good_var} {var:undeclared_var}
</section>
<section id="p1">
</section>
<script id="dup_script" type="bash">
echo ok
</script>
<script id="dup_script" type="bash">
echo ok2
</script>
"##,
    )
    .unwrap();

    let output = Command::new(bin)
        .args(["--imh", "--no-lint-scripts"])
        .arg(&bad_doc)
        .output()
        .expect("ymlcheck --imh must run");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(!output.status.success(), "Broken IMH doc must fail");
    assert!(
        stdout.contains("Frontmatter 'width'"),
        "stdout:\n{}",
        stdout
    );
    assert!(
        stdout.contains("Frontmatter 'refresh'"),
        "stdout:\n{}",
        stdout
    );
    assert!(
        stdout.contains("Unknown frontmatter key 'bogus_key'"),
        "stdout:\n{}",
        stdout
    );
    assert!(stdout.contains("vars.bad_var"), "stdout:\n{}", stdout);
    assert!(stdout.contains("ghost_refresh"), "stdout:\n{}", stdout);
    assert!(stdout.contains("missing_script"), "stdout:\n{}", stdout);
    assert!(stdout.contains("missing_page"), "stdout:\n{}", stdout);
    assert!(
        stdout.contains("nested inside '<center>'"),
        "stdout:\n{}",
        stdout
    );
    assert!(
        stdout.contains("Duplicate page/section ID 'p1'"),
        "stdout:\n{}",
        stdout
    );
    assert!(
        stdout.contains("Duplicate form control ID 'dup_field'"),
        "stdout:\n{}",
        stdout
    );
    assert!(
        stdout.contains("Duplicate script ID 'dup_script'"),
        "stdout:\n{}",
        stdout
    );
    assert!(
        stdout.contains("Mismatched closing '</row>'"),
        "stdout:\n{}",
        stdout
    );
    assert!(
        stdout.contains("Unclosed BBCode '[bold]'"),
        "stdout:\n{}",
        stdout
    );
    assert!(
        stdout.contains("Undeclared parameter '{var:undeclared_var}'"),
        "stdout:\n{}",
        stdout
    );
    assert!(!stdout.contains("undeclared_var") || !stdout.contains("{var:good_var}"));

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_ymlcheck_imh_script_syntax_line_remapping_and_opt_out() {
    let bin = env!("CARGO_BIN_EXE_ymlcheck");
    let tmp_dir = std::env::temp_dir().join(format!("ymlcheck_imh_scripts_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();

    // Line 1..4: frontmatter
    // Line 5: blank
    // Line 6: ```bashmenu-bash:id="bad_sh"
    // Line 7: echo ok
    // Line 8: if [ 1 -eq 1 ]; then
    // Line 9:   echo missing fi
    // Line 10: ```
    // Line 11: <script id="bad_py" type="python">
    // Line 12: x = 1
    // Line 13: def broken(
    // Line 14: </script>
    let doc = tmp_dir.join("bad_scripts.md");
    std::fs::write(
        &doc,
        "---\ntitle: Script Errors\ninteractive: true\n---\n\n```bashmenu-bash:id=\"bad_sh\"\necho ok\nif [ 1 -eq 1 ]; then\n  echo missing fi\n```\n<script id=\"bad_py\" type=\"python\">\nx = 1\ndef broken(\n</script>\n",
    )
    .unwrap();

    // With script linting enabled (default): must fail on bash + python syntax errors
    let out_lint = Command::new(bin)
        .arg("--imh")
        .arg(&doc)
        .output()
        .expect("ymlcheck --imh must run");
    let stdout_lint = String::from_utf8_lossy(&out_lint.stdout);
    assert!(
        !out_lint.status.success(),
        "Broken bash/python scripts must fail validation. Output:\n{}",
        stdout_lint
    );
    assert!(
        stdout_lint.contains("[bash -n] (script 'bad_sh')"),
        "Must report bash -n error. Output:\n{}",
        stdout_lint
    );
    assert!(
        stdout_lint.contains("[python3 ast] (script 'bad_py')"),
        "Must report python3 ast error. Output:\n{}",
        stdout_lint
    );
    // `def broken(` is on source line 13 (frontmatter is lines 1..4, blank=5, fence=6, echo=7, if=8, echo=9, close=10, script=11, x=12, def=13)
    assert!(
        stdout_lint.contains("line 13"),
        "Python syntax error line must be remapped to source line 13. Output:\n{}",
        stdout_lint
    );

    // With --no-lint-scripts: structural validation passes
    let out_skip = Command::new(bin)
        .args(["--imh", "--no-lint-scripts"])
        .arg(&doc)
        .output()
        .expect("ymlcheck --imh --no-lint-scripts must run");
    let stdout_skip = String::from_utf8_lossy(&out_skip.stdout);
    assert!(
        out_skip.status.success(),
        "--no-lint-scripts must skip script syntax errors. Output:\n{}",
        stdout_skip
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_ymlcheck_imh_perl_requires_opt_in() {
    let bin = env!("CARGO_BIN_EXE_ymlcheck");
    let tmp_dir = std::env::temp_dir().join(format!("ymlcheck_imh_perl_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();

    let doc = tmp_dir.join("perl_check.md");
    std::fs::write(
        &doc,
        "---\ntitle: Perl Test\ninteractive: true\n---\n\n```bashmenu-perl:id=\"p\"\nmy $x = (;\n```\n",
    )
    .unwrap();

    // Default: perl -c is NOT executed without --allow-perl-check
    let out_default = Command::new(bin)
        .arg("--imh")
        .arg(&doc)
        .output()
        .expect("ymlcheck --imh must run");
    let stdout_default = String::from_utf8_lossy(&out_default.stdout);
    assert!(
        out_default.status.success(),
        "Default mode must skip perl -c safely. Output:\n{}",
        stdout_default
    );
    assert!(
        stdout_default.contains("--allow-perl-check") || stdout_default.contains("perlcritic"),
        "Default mode must note perl opt-in or perlcritic. Output:\n{}",
        stdout_default
    );

    // Opt-in: --allow-perl-check catches the syntax error (when perl is installed)
    let out_optin = Command::new(bin)
        .args(["--imh", "--allow-perl-check"])
        .arg(&doc)
        .output()
        .expect("ymlcheck --imh --allow-perl-check must run");
    let stdout_optin = String::from_utf8_lossy(&out_optin.stdout);
    if !stdout_optin.contains("'perl' not found in PATH") {
        assert!(
            !out_optin.status.success(),
            "--allow-perl-check must catch Perl syntax error. Output:\n{}",
            stdout_optin
        );
        assert!(
            stdout_optin.contains("[perl -c]"),
            "Output must cite [perl -c]. Output:\n{}",
            stdout_optin
        );
    }

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_ymlcheck_imh_bbcode_prose_universal_reset_and_double_backticks() {
    let bin = env!("CARGO_BIN_EXE_ymlcheck");
    let tmp_dir = std::env::temp_dir().join(format!("ymlcheck_imh_bbcode_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();

    let doc = tmp_dir.join("prose_and_bbcode.md");
    std::fs::write(
        &doc,
        "---\ntitle: Prose & BBCode\ninteractive: true\n---\n\n[INFO] Service ready\n[WARNING] Check disk\n[bold]Universal reset works[/]\n[on blue]bg[/on]\nInline ``{var:not_a_real_var}`` must be ignored.\n",
    )
    .unwrap();

    let out = Command::new(bin)
        .arg("--imh")
        .arg(&doc)
        .output()
        .expect("ymlcheck --imh must run");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "Prose brackets, [/], [on ...][/on], and double-backtick vars must pass. Output:\n{}",
        stdout
    );
    assert!(
        !stdout.contains("[WARNING]"),
        "Double-backtick {{var:...}} must not emit warnings. Output:\n{}",
        stdout
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_ymlcheck_imh_frontmatter_keys_declared_as_vars() {
    let bin = env!("CARGO_BIN_EXE_ymlcheck");
    let tmp_dir = std::env::temp_dir().join(format!("ymlcheck_imh_fm_vars_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();

    let doc = tmp_dir.join("fm_vars.md");
    std::fs::write(
        &doc,
        concat!(
            "---\n",
            "title: \"FM Vars Test\"\n",
            "interactive: true\n",
            "width: 80%\n",
            "height: 85%\n",
            "refresh: 30\n",
            "refresh_action: tick\n",
            "---\n\n",
            "```bashmenu-bash: id=\"tick\"\n",
            "#!/usr/bin/env bash\n",
            "echo \"ok\"\n",
            "```\n\n",
            "# {var:title}\n",
            "Size: {var:width}x{var:height} | Interactive: {var:interactive} | Refresh: {var:refresh}s ({var:refresh_action})\n",
        ),
    )
    .unwrap();

    let out = Command::new(bin)
        .arg("--imh")
        .arg(&doc)
        .output()
        .expect("ymlcheck --imh must run");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "Frontmatter keys recalled via {{var:...}} must pass ymlcheck --imh. Output:\n{}",
        stdout
    );
    assert!(
        !stdout.contains("[WARNING]"),
        "Frontmatter keys recalled via {{var:...}} must not emit undeclared warnings. Output:\n{}",
        stdout
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

//! Integration tests for standalone `bashmenu --spinner` CLI mode.

use std::process::Command;

#[test]
#[cfg(unix)]
fn spinner_cli_forwards_exit_codes_and_stays_silent_on_non_tty() {
    let bin = env!("CARGO_BIN_EXE_bashmenu");

    // Exit 0: stdout preserved, stderr completely silent on non-TTY
    let out = Command::new(bin)
        .args([
            "--no-config",
            "--spinner",
            "Testing...",
            "--style",
            "moon",
            "--success",
            "Done",
            "--",
            "sh",
            "-c",
            "printf 'hello\\n'",
        ])
        .output()
        .expect("spawn bashmenu --spinner");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "hello\n");
    assert!(
        out.stderr.is_empty(),
        "expected silent stderr when non-TTY, got: {:?}",
        String::from_utf8_lossy(&out.stderr)
    );

    // Non-zero exit code preserved verbatim
    let out = Command::new(bin)
        .args([
            "--no-config",
            "--spinner",
            "Failing...",
            "--fail",
            "Oops",
            "--",
            "sh",
            "-c",
            "exit 42",
        ])
        .output()
        .expect("spawn bashmenu --spinner exit 42");
    assert_eq!(out.status.code(), Some(42));
}

#[test]
fn spinner_cli_rejects_missing_command_and_invalid_style() {
    let bin = env!("CARGO_BIN_EXE_bashmenu");

    let missing_cmd = Command::new(bin)
        .args(["--no-config", "--spinner", "Nothing"])
        .output()
        .expect("spawn bashmenu --spinner without command");
    assert_eq!(missing_cmd.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&missing_cmd.stderr).contains("requires a command"));

    let bad_style = Command::new(bin)
        .args([
            "--no-config",
            "--spinner",
            "Bad",
            "--style",
            "totally_invalid",
            "--",
            "true",
        ])
        .output()
        .expect("spawn bashmenu --spinner bad style");
    assert_eq!(bad_style.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&bad_style.stderr);
    assert!(stderr.contains("unknown spinner style"));
    assert!(stderr.contains("braille"));
    assert!(stderr.contains("moon"));

    // Stray `-- <cmd>` without `--spinner` must be rejected by clap
    let stray_cmd = Command::new(bin)
        .args(["--no-config", "--", "echo", "hi"])
        .output()
        .expect("spawn bashmenu -- echo hi");
    assert_eq!(stray_cmd.status.code(), Some(2));

    // Missing executable returns POSIX 127
    let not_found = Command::new(bin)
        .args([
            "--no-config",
            "--spinner",
            "",
            "--",
            "/nonexistent_bashmenu_spinner_cmd_xyz",
        ])
        .output()
        .expect("spawn bashmenu --spinner missing binary");
    assert_eq!(not_found.status.code(), Some(127));
}

//! Build script stamping compile-time build channel (`Weekly`, `Nightly`, or
//! `Dev`) and short Git commit hash into `bashmenu-core` so `{build}` and
//! `--version` / `-V` always identify the exact build.

use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=BASHMENU_BUILD_CHANNEL");
    println!("cargo:rerun-if-env-changed=BASHMENU_GIT_SHA");
    println!("cargo:rerun-if-changed=../../.git/HEAD");
    println!("cargo:rerun-if-changed=../../.git/packed-refs");

    let channel = std::env::var("BASHMENU_BUILD_CHANNEL")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Dev".to_string());

    let commit = std::env::var("BASHMENU_GIT_SHA")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            Command::new("git")
                .args(["rev-parse", "--short=7", "HEAD"])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| "unknown".to_string());

    let pkg_ver = env!("CARGO_PKG_VERSION");
    let build_info = format!("{}: {}", channel, commit);
    let full_version = format!("{} | {}", pkg_ver, build_info);

    println!("cargo:rustc-env=BASHMENU_BUILD_CHANNEL={}", channel);
    println!("cargo:rustc-env=BASHMENU_BUILD_COMMIT={}", commit);
    println!("cargo:rustc-env=BASHMENU_BUILD_INFO={}", build_info);
    println!("cargo:rustc-env=BASHMENU_FULL_VERSION={}", full_version);
}

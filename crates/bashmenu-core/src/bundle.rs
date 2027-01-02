//! Full-configuration `.zip` export and import bundle engine for BashMenu-RS.
//!
//! Exports the active configuration directory (YAML configs, themes, menus,
//! shortcuts, layouts, scripts, notebooks, wallpapers, locales, and personal
//! dictionary) into a standard `.zip` archive that users can inspect or edit
//! directly in any file explorer, and imports `.zip` bundles safely back into
//! the active configuration directory.

use crate::error::{BashMenuError, Result};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// Metadata manifest stored at the root of exported BashMenu `.zip` bundles.
pub const BUNDLE_MANIFEST_NAME: &str = "manifest.json";

/// Metadata stored inside [`BUNDLE_MANIFEST_NAME`] when exporting a bundle.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BundleManifest {
    /// Application identifier (`"bashmenu-rs"`).
    pub app: String,
    /// Workspace package version that produced the archive.
    pub version: String,
    /// Export timestamp as seconds since the Unix epoch.
    pub exported_at: u64,
    /// Relative paths (forward-slash normalized) included at export time.
    pub files: Vec<String>,
}

/// Summary returned after exporting or importing a configuration `.zip` bundle.
#[derive(Debug, Clone)]
pub struct BundleReport {
    /// Number of configuration/asset files written or extracted (excluding `manifest.json`).
    pub file_count: usize,
    /// Path to the `.zip` archive that was written or read.
    pub archive_path: PathBuf,
}

/// Returns `true` if a file or directory name should be skipped during export.
fn should_skip_export_entry(name: &str) -> bool {
    name == ".git"
        || name == BUNDLE_MANIFEST_NAME
        || name.ends_with(".swp")
        || name.ends_with(".bak")
        || name.starts_with(".bashmenu_tmp")
}

/// Recursively collects `(relative_forward_slash_path, absolute_path)` pairs
/// inside `root`, skipping transient files and `skip_canonical` (the output
/// `.zip` path if located inside `root`).
fn collect_export_files(
    root: &Path,
    cur: &Path,
    skip_canonical: Option<&Path>,
    out: &mut Vec<(String, PathBuf)>,
) -> Result<()> {
    let entries = fs::read_dir(cur).map_err(|source| BashMenuError::Io {
        path: cur.to_path_buf(),
        source,
    })?;

    for entry_res in entries {
        let entry = entry_res.map_err(|source| BashMenuError::Io {
            path: cur.to_path_buf(),
            source,
        })?;
        let path = entry.path();
        let file_name = entry.file_name();
        let name_str = file_name.to_string_lossy();
        if should_skip_export_entry(&name_str) {
            continue;
        }
        if let Some(skip) = skip_canonical {
            if let Ok(canon) = fs::canonicalize(&path) {
                if canon == skip {
                    continue;
                }
            }
        }
        let ftype = entry.file_type().map_err(|source| BashMenuError::Io {
            path: path.clone(),
            source,
        })?;
        // Skip symlinks to avoid cycles or pulling outside files unintentionally
        if ftype.is_symlink() {
            continue;
        }
        if ftype.is_dir() {
            collect_export_files(root, &path, skip_canonical, out)?;
        } else if ftype.is_file() {
            let rel = path.strip_prefix(root).map_err(|_| {
                BashMenuError::Schema("Failed to compute relative export path".into())
            })?;
            let rel_slash = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            if !rel_slash.is_empty() {
                out.push((rel_slash, path));
            }
        }
    }
    Ok(())
}

/// Exports the entire active configuration directory `config_dir` into a
/// standard `.zip` archive at `dest_zip`, preserving Unix permissions (such as
/// `+x` on `scripts/*.sh`) and writing a root `manifest.json`.
///
/// Blocked when `--no-save` (`-N`) mode is active.
pub fn export_config_bundle(config_dir: &Path, dest_zip: &Path) -> Result<BundleReport> {
    if crate::is_no_save_mode() {
        return Err(BashMenuError::NoSaveMode);
    }
    if !config_dir.is_dir() {
        return Err(BashMenuError::Schema(format!(
            "Configuration directory does not exist: {}",
            config_dir.display()
        )));
    }
    if let Some(parent) = dest_zip.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            fs::create_dir_all(parent).map_err(|source| BashMenuError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
    }

    let skip_canon = fs::canonicalize(dest_zip).ok();
    let mut files = Vec::new();
    collect_export_files(config_dir, config_dir, skip_canon.as_deref(), &mut files)?;
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let out_file = File::create(dest_zip).map_err(|source| BashMenuError::Io {
        path: dest_zip.to_path_buf(),
        source,
    })?;
    let mut writer = ZipWriter::new(out_file);

    let mut manifest_files = Vec::with_capacity(files.len());
    let mut buf = Vec::new();

    for (rel_slash, abs_path) in &files {
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        #[cfg(unix)]
        let opts = {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(meta) = fs::metadata(abs_path) {
                opts.unix_permissions(meta.permissions().mode() & 0o777)
            } else {
                opts
            }
        };
        writer.start_file(rel_slash, opts).map_err(|e| {
            BashMenuError::Schema(format!("Failed to add '{rel_slash}' to zip: {e}"))
        })?;
        buf.clear();
        File::open(abs_path)
            .and_then(|mut f| f.read_to_end(&mut buf))
            .map_err(|source| BashMenuError::Io {
                path: abs_path.clone(),
                source,
            })?;
        writer.write_all(&buf).map_err(|source| BashMenuError::Io {
            path: dest_zip.to_path_buf(),
            source,
        })?;
        manifest_files.push(rel_slash.clone());
    }

    let exported_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let manifest = BundleManifest {
        app: "bashmenu-rs".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        exported_at,
        files: manifest_files,
    };
    let manifest_json = serde_json::to_string_pretty(&manifest)?;
    writer
        .start_file(
            BUNDLE_MANIFEST_NAME,
            SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
        )
        .map_err(|e| BashMenuError::Schema(format!("Failed to write manifest to zip: {e}")))?;
    writer
        .write_all(manifest_json.as_bytes())
        .map_err(|source| BashMenuError::Io {
            path: dest_zip.to_path_buf(),
            source,
        })?;
    writer
        .finish()
        .map_err(|e| BashMenuError::Schema(format!("Failed to finalize zip archive: {e}")))?;

    Ok(BundleReport {
        file_count: files.len(),
        archive_path: dest_zip.to_path_buf(),
    })
}

/// Validates that `src_zip` is a safe, readable BashMenu configuration archive
/// (no path traversal, no unsafe absolute paths, and contains either
/// `manifest.json` or at least one recognized BashMenu config/asset entry).
///
/// Users are free to edit, add, or remove files inside the `.zip` archive in
/// their file explorer prior to importing.
///
/// Returns the number of extractable files (excluding `manifest.json`).
pub fn inspect_config_bundle(src_zip: &Path) -> Result<usize> {
    let file = File::open(src_zip).map_err(|source| BashMenuError::Io {
        path: src_zip.to_path_buf(),
        source,
    })?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| BashMenuError::Schema(format!("Invalid zip archive: {e}")))?;

    let mut has_recognized = false;
    let mut file_count = 0usize;

    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|e| BashMenuError::Schema(format!("Corrupt zip entry #{i}: {e}")))?;
        let Some(rel) = entry.enclosed_name() else {
            return Err(BashMenuError::Schema(format!(
                "Refusing unsafe path in zip archive: '{}'",
                entry.name().as_deref().unwrap_or("<invalid utf-8>")
            )));
        };
        if entry.is_dir() {
            continue;
        }
        let rel_str = rel.to_string_lossy();
        if rel_str == BUNDLE_MANIFEST_NAME {
            has_recognized = true;
            continue;
        }
        if is_recognized_bashmenu_entry(&rel_str) {
            has_recognized = true;
        }
        file_count += 1;
    }

    if !has_recognized {
        return Err(BashMenuError::Schema(
            "Archive does not appear to be a BashMenu configuration bundle (no manifest.json or recognized config files found).".into(),
        ));
    }
    if file_count == 0 {
        return Err(BashMenuError::Schema(
            "Archive contains no configuration files to import.".into(),
        ));
    }

    Ok(file_count)
}

fn is_recognized_bashmenu_entry(rel: &str) -> bool {
    matches!(
        rel,
        "bashmenu.yml" | "bashmenu.themes" | "bashmenu.mnu" | "shortcuts.yml" | "cheat.yml"
    ) || rel.starts_with("cheat/")
        || rel.starts_with("layouts/")
        || rel.starts_with("plugins/")
        || rel.starts_with("scripts/")
        || rel.starts_with("templates/")
        || rel.starts_with("imh/")
        || rel.starts_with("notebooks/")
        || rel.starts_with("wallpapers/")
        || rel.starts_with("locales/")
        || rel.ends_with(".mnu")
}

/// Imports all files from `src_zip` into `target_dir`, overwriting existing
/// files while preserving Unix executable permissions (such as `+x` on
/// `scripts/*.sh`).
///
/// Validates the entire archive before writing any files and refuses to write
/// when `--no-save` (`-N`) mode is active.
pub fn import_config_bundle(src_zip: &Path, target_dir: &Path) -> Result<BundleReport> {
    if crate::is_no_save_mode() {
        return Err(BashMenuError::NoSaveMode);
    }

    // Validate full archive before touching target_dir
    let _expected = inspect_config_bundle(src_zip)?;

    if !target_dir.exists() {
        fs::create_dir_all(target_dir).map_err(|source| BashMenuError::Io {
            path: target_dir.to_path_buf(),
            source,
        })?;
    }

    let file = File::open(src_zip).map_err(|source| BashMenuError::Io {
        path: src_zip.to_path_buf(),
        source,
    })?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| BashMenuError::Schema(format!("Invalid zip archive: {e}")))?;

    let mut extracted = 0usize;
    let mut buf = Vec::new();

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| BashMenuError::Schema(format!("Corrupt zip entry #{i}: {e}")))?;
        let Some(rel) = entry.enclosed_name() else {
            return Err(BashMenuError::Schema(format!(
                "Refusing unsafe path in zip archive: '{}'",
                entry.name().as_deref().unwrap_or("<invalid utf-8>")
            )));
        };
        if entry.is_dir() {
            continue;
        }
        if rel.to_string_lossy() == BUNDLE_MANIFEST_NAME {
            continue;
        }
        let out_path = target_dir.join(&rel);
        if let Some(parent) = out_path.parent() {
            if !parent.exists() {
                fs::create_dir_all(parent).map_err(|source| BashMenuError::Io {
                    path: parent.to_path_buf(),
                    source,
                })?;
            }
        }
        buf.clear();
        entry
            .read_to_end(&mut buf)
            .map_err(|source| BashMenuError::Io {
                path: src_zip.to_path_buf(),
                source,
            })?;
        fs::write(&out_path, &buf).map_err(|source| BashMenuError::Io {
            path: out_path.clone(),
            source,
        })?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Some(mode) = entry.unix_mode() {
                let perm_bits = mode & 0o777;
                if perm_bits != 0 {
                    let _ = fs::set_permissions(&out_path, fs::Permissions::from_mode(perm_bits));
                }
            }
        }
        extracted += 1;
    }

    Ok(BundleReport {
        file_count: extracted,
        archive_path: src_zip.to_path_buf(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_export_and_import_config_bundle_roundtrip_and_safety() {
        let _guard = crate::macro_engine::RUNTIME_MODE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        crate::set_no_save_mode(false);

        let base = std::env::temp_dir().join(format!("bm_bundle_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let src_dir = base.join("src_cfg");
        let dst_dir = base.join("dst_cfg");
        fs::create_dir_all(src_dir.join("layouts")).unwrap();
        fs::create_dir_all(src_dir.join("scripts")).unwrap();

        fs::write(src_dir.join("bashmenu.yml"), "theme: default\n").unwrap();
        fs::write(src_dir.join("layouts/modal.html"), "<html></html>").unwrap();
        let script_p = src_dir.join("scripts/hello.sh");
        fs::write(&script_p, "#!/usr/bin/env bash\necho hi\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&script_p, fs::Permissions::from_mode(0o755)).unwrap();
        }
        // Transient junk files must be skipped on export
        fs::write(src_dir.join("bashmenu.yml.bak"), "old").unwrap();
        fs::write(src_dir.join("notes.swp"), "swap").unwrap();

        let zip_path = base.join("backup.zip");
        let exp = export_config_bundle(&src_dir, &zip_path).expect("export must succeed");
        assert_eq!(exp.file_count, 3);
        assert_eq!(inspect_config_bundle(&zip_path).unwrap(), 3);

        // Pre-populate dst_dir with an old config to confirm overwrite works cleanly
        fs::create_dir_all(&dst_dir).unwrap();
        fs::write(dst_dir.join("bashmenu.yml"), "theme: old_theme\n").unwrap();

        let imp = import_config_bundle(&zip_path, &dst_dir).expect("import must succeed");
        assert_eq!(imp.file_count, 3);
        assert_eq!(
            fs::read_to_string(dst_dir.join("bashmenu.yml")).unwrap(),
            "theme: default\n"
        );
        assert!(dst_dir.join("layouts/modal.html").is_file());
        assert!(!dst_dir.join("manifest.json").exists());
        assert!(!dst_dir.join("bashmenu.yml.bak").exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dst_dir.join("scripts/hello.sh"))
                .unwrap()
                .permissions()
                .mode();
            assert_ne!(mode & 0o111, 0, "script +x bit must be preserved on Unix");
        }

        // Reject zip with path traversal
        let evil_zip = base.join("evil.zip");
        {
            let f = File::create(&evil_zip).unwrap();
            let mut w = ZipWriter::new(f);
            w.start_file("../escape.txt", SimpleFileOptions::default())
                .unwrap();
            w.write_all(b"nope").unwrap();
            w.finish().unwrap();
        }
        assert!(inspect_config_bundle(&evil_zip).is_err());
        assert!(import_config_bundle(&evil_zip, &dst_dir).is_err());

        // Reject unrelated zip with no manifest or BashMenu files
        let random_zip = base.join("random.zip");
        {
            let f = File::create(&random_zip).unwrap();
            let mut w = ZipWriter::new(f);
            w.start_file("readme.txt", SimpleFileOptions::default())
                .unwrap();
            w.write_all(b"hello").unwrap();
            w.finish().unwrap();
        }
        assert!(inspect_config_bundle(&random_zip).is_err());

        // Block export and import when --no-save is active
        struct NoSaveGuard;
        impl Drop for NoSaveGuard {
            fn drop(&mut self) {
                crate::set_no_save_mode(false);
            }
        }
        crate::set_no_save_mode(true);
        let _no_save_guard = NoSaveGuard;
        assert!(matches!(
            export_config_bundle(&src_dir, &base.join("blocked.zip")),
            Err(BashMenuError::NoSaveMode)
        ));
        assert!(matches!(
            import_config_bundle(&zip_path, &dst_dir),
            Err(BashMenuError::NoSaveMode)
        ));
        drop(_no_save_guard);

        let _ = fs::remove_dir_all(&base);
    }
}

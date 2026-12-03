//! Hyperlink discovery, navigation, and modal selector.

use regex::Regex;
use std::process::Command;
use std::sync::LazyLock;

/// Regular expression matching OSC 8 terminal hyperlink sequences.
static OSC8_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\x1b\]8;[^\x1b\x07]*;([^\x1b\x07]+)\x1b\\(.*?)\x1b\]8;;\x1b\\").unwrap()
});

/// Regular expression matching inline Markdown hyperlink syntax `[text](url)`.
static MD_LINK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[([^\]]+)\]\(([^)]+)\)").unwrap());

/// Regular expression matching bare HTTP and HTTPS web URLs.
static BARE_URL_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"https?://[^\s)\]]+").unwrap());

/// Discovered hyperlink within document lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentLink {
    /// Target destination URL or file path
    pub url: String,
    /// Human-readable link label or anchor text
    pub text: String,
    /// 1-based line number where the link is located
    pub line_no: usize,
}

/// Scans document lines for OSC 8 hyperlinks, Markdown links, and bare URLs.
pub fn extract_links(lines: &[String]) -> Vec<DocumentLink> {
    let mut links = Vec::new();

    // 1. First scan for OSC 8 hyperlinks
    for (idx, line) in lines.iter().enumerate() {
        let line_no = idx + 1;
        for cap in OSC8_RE.captures_iter(line) {
            let url = cap[1].trim().to_string();
            let raw_text = &cap[2];
            let clean = crate::ansi::strip_ansi(raw_text).trim().to_string();
            let text = if clean.is_empty() { url.clone() } else { clean };
            links.push(DocumentLink { url, text, line_no });
        }
    }

    // 2. If no OSC 8 links found, scan for Markdown and bare URLs
    if links.is_empty() {
        for (idx, line) in lines.iter().enumerate() {
            let line_no = idx + 1;
            let clean = crate::ansi::strip_ansi(line);
            for cap in MD_LINK_RE.captures_iter(&clean) {
                let text = cap[1].trim().to_string();
                let url = cap[2].trim().to_string();
                links.push(DocumentLink { url, text, line_no });
            }
            for cap in BARE_URL_RE.captures_iter(&clean) {
                let url = cap[0].trim().to_string();
                links.push(DocumentLink {
                    url: url.clone(),
                    text: url,
                    line_no,
                });
            }
        }
    }

    // Deduplicate / consolidate consecutive identical URLs on the same or adjacent lines
    let mut consolidated: Vec<DocumentLink> = Vec::new();
    for link in links {
        if let Some(last) = consolidated.last_mut() {
            if last.url == link.url
                && (last.line_no == link.line_no || link.line_no == last.line_no + 1)
            {
                last.text = format!("{} {}", last.text, link.text)
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                continue;
            }
        }
        consolidated.push(link);
    }

    consolidated
}

/// Normalizes text for fuzzy heading/anchor matching.
pub fn normalize_for_anchor(s: &str) -> String {
    let clean = crate::ansi::strip_ansi(s);
    let mut result = String::new();
    for c in clean.chars() {
        if c.is_alphanumeric() {
            result.push(c.to_ascii_lowercase());
        } else {
            result.push(' ');
        }
    }
    result.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Resolves an internal anchor link `#target` using an exact anchor map first
/// (`<a id="...">`, `<a name="...">`, `{#short-id}`, and heading slugs),
/// falling back to fuzzy heading-text matching via [`resolve_anchor`].
pub fn resolve_anchor_with_map(
    lines: &[String],
    anchors: &std::collections::HashMap<String, usize>,
    anchor: &str,
    chosen_text: &str,
    source_line: usize,
) -> Option<usize> {
    let key = anchor.trim().trim_start_matches('#').to_ascii_lowercase();
    if !key.is_empty() {
        if let Some(&line_no) = anchors.get(&key) {
            if line_no >= 1 && line_no <= lines.len() {
                return Some(line_no);
            }
        }
    }
    resolve_anchor(lines, anchor, chosen_text, source_line)
}

/// Resolves an internal anchor link `#target` or label `chosen_text` to a 1-indexed line number in the document.
pub fn resolve_anchor(
    lines: &[String],
    anchor: &str,
    chosen_text: &str,
    source_line: usize,
) -> Option<usize> {
    let norm_anchor = normalize_for_anchor(anchor.trim_start_matches('#'));
    let norm_text = normalize_for_anchor(chosen_text);

    if norm_anchor.is_empty() && norm_text.is_empty() {
        return None;
    }

    let mut best_line = None;
    let mut best_score = -1;

    // Search from source_line forward first, then from beginning
    let ranges: [Box<dyn Iterator<Item = (usize, &String)>>; 2] = [
        Box::new(lines.iter().enumerate().skip(source_line)),
        Box::new(lines.iter().enumerate().take(source_line)),
    ];

    for range in ranges {
        for (idx, line) in range {
            let clean = crate::ansi::strip_ansi(line).trim().to_string();
            if clean.starts_with('•') || clean.starts_with('-') || clean.is_empty() {
                continue;
            }

            let norm_line = normalize_for_anchor(&clean);
            if norm_line.is_empty() {
                continue;
            }

            let mut score = 0;
            // 1. Text label match (highest priority, e.g. "3.1 Main Menu Engine (bashmenu.py)")
            if !norm_text.is_empty()
                && (norm_line.starts_with(&norm_text) || norm_text.starts_with(&norm_line))
            {
                score += 100;
            } else if !norm_anchor.is_empty()
                && (norm_line.starts_with(&norm_anchor) || norm_anchor.starts_with(&norm_line))
            {
                score += 90;
            } else {
                let tw: Vec<&str> = if !norm_text.is_empty() {
                    norm_text.split_whitespace().collect()
                } else {
                    norm_anchor.split_whitespace().collect()
                };
                let lw: Vec<&str> = norm_line.split_whitespace().collect();
                if tw.len() >= 2 && lw.len() >= 2 && tw[..2] == lw[..2] {
                    score += 80;
                } else if !tw.is_empty() && !lw.is_empty() && tw[0] == lw[0] {
                    score += 40;
                }
                let common_count = tw.iter().filter(|w| lw.contains(w)).count();
                score += (common_count * 5) as i32;
            }

            if score > best_score && score >= 40 {
                best_score = score;
                best_line = Some(idx + 1);
                if score >= 90 {
                    return best_line;
                }
            }
        }
    }

    best_line
}

/// Splits a local link target into `(file_path, optional_anchor_fragment)`.
///
/// For example, `"guide.md#install"` returns `("guide.md", Some("#install"))`.
pub fn split_link_fragment(url: &str) -> (&str, Option<&str>) {
    let clean = url.trim_start_matches("file://");
    if let Some(hash_idx) = clean.find('#') {
        let path_part = &clean[..hash_idx];
        let frag = &clean[hash_idx..];
        (path_part, if frag.len() > 1 { Some(frag) } else { None })
    } else {
        (clean, None)
    }
}

/// Resolves a local file path referenced in a link.
///
/// Checks absolute paths directly, then resolves relative paths against
/// `base_dir` (the parent directory of the currently viewed file) before
/// falling back to the process working directory. Returns `(resolved_path,
/// optional_anchor)` when the target exists as a regular file.
pub fn resolve_local_file(
    url: &str,
    base_dir: Option<&std::path::Path>,
) -> Option<(std::path::PathBuf, Option<String>)> {
    let (path_part, anchor) = split_link_fragment(url);
    if path_part.is_empty() {
        return None;
    }

    let p = std::path::Path::new(path_part);
    let resolved = if p.is_absolute() {
        if p.is_file() {
            Some(p.to_path_buf())
        } else {
            None
        }
    } else {
        let from_base = base_dir.and_then(|dir| {
            let cand = dir.join(p);
            if cand.is_file() {
                Some(cand)
            } else {
                None
            }
        });
        from_base.or_else(|| {
            if p.is_file() {
                Some(p.to_path_buf())
            } else if let Ok(root) = std::env::current_dir() {
                let cand = root.join(p);
                if cand.is_file() {
                    Some(cand)
                } else {
                    None
                }
            } else {
                None
            }
        })
    };

    resolved.map(|path| (path, anchor.map(str::to_string)))
}

/// Opens an external URL or file in a background process.
pub fn open_external_url(url: &str) -> anyhow::Result<()> {
    if url.starts_with("http://") || url.starts_with("https://") {
        if let Some(script_path) = bashmenu_core::resolve_script_path("webopen.sh") {
            let _ = Command::new(script_path).arg(url).spawn();
        } else if let Ok(mut child) = Command::new("xdg-open").arg(url).spawn() {
            let _ = child.wait();
        } else {
            let _ = Command::new("python3")
                .arg("-m")
                .arg("webbrowser")
                .arg(url)
                .spawn();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_local_file_relative_to_base_dir_and_fragment() {
        let dir = std::env::temp_dir().join(format!("bmpager_links_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let target = dir.join("test2.md");
        std::fs::write(&target, "# Test 2\n\n## Details\n").unwrap();

        let (resolved, frag) =
            resolve_local_file("test2.md", Some(&dir)).expect("should resolve via base_dir");
        assert_eq!(resolved, target);
        assert_eq!(frag, None);

        let (resolved_frag, frag2) = resolve_local_file("test2.md#details", Some(&dir))
            .expect("should resolve with fragment");
        assert_eq!(resolved_frag, target);
        assert_eq!(frag2.as_deref(), Some("#details"));

        assert!(resolve_local_file("missing.md", Some(&dir)).is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }
}

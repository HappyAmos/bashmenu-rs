//! HTTP/HTTPS client adapter for the dedicated `bmserver` sync daemon.

use super::{
    sha256_hex, validate_sync_rel_path, PutCondition, ServerHealth, SyncBackend, SyncFileEntry,
    SyncManifest,
};
use crate::error::{BashMenuError, Result};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Response returned by `bmserver` `POST /v1/pair` upon valid 6-digit pairing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairResponse {
    /// Authenticated server user.
    pub user: String,
    /// Scoped profile name under `user`.
    pub profile: String,
    /// Server-assigned unique device identifier.
    pub device_id: String,
    /// Human-readable device label.
    pub device_name: String,
    /// One-time raw bearer token (store `0600` locally, never log).
    pub token: String,
}

#[derive(Serialize)]
struct PairRequest<'a> {
    code: &'a str,
    device_name: &'a str,
}

#[derive(Serialize)]
struct MoveRequest<'a> {
    from: &'a str,
    to: &'a str,
}

/// [`SyncBackend`] implementation speaking the `bmserver` v1 HTTP/HTTPS API.
pub struct BmServerBackend {
    base_url: String,
    token: String,
    agent: ureq::Agent,
}

impl BmServerBackend {
    /// Creates a new `bmserver` client targeting `base_url` with `token`.
    pub fn new(base_url: impl Into<String>, token: impl Into<String>) -> Self {
        let cfg = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .max_redirects(0)
            .http_status_as_error(false)
            .build();
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            token: token.into(),
            agent: ureq::Agent::new_with_config(cfg),
        }
    }

    fn auth_header(&self) -> String {
        format!("Bearer {}", self.token)
    }

    fn file_url(&self, rel_path: &str) -> Result<String> {
        validate_sync_rel_path(rel_path)?;
        let encoded = rel_path
            .split('/')
            .map(percent_encode_segment)
            .collect::<Vec<_>>()
            .join("/");
        Ok(format!("{}/v1/files/{encoded}", self.base_url))
    }
}

/// Pairs this device with `bmserver` using a one-time 6-digit code.
pub fn pair_with_bmserver(base_url: &str, code: &str, device_name: &str) -> Result<PairResponse> {
    let cfg = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .max_redirects(0)
        .http_status_as_error(false)
        .build();
    let agent = ureq::Agent::new_with_config(cfg);
    let url = format!("{}/v1/pair", base_url.trim_end_matches('/'));
    let body = serde_json::to_vec(&PairRequest { code, device_name })
        .map_err(|e| BashMenuError::Sync(format!("JSON encode failed: {e}")))?;

    let mut resp = agent
        .post(&url)
        .header("Content-Type", "application/json")
        .send(body)
        .map_err(|e| BashMenuError::Sync(format!("Failed to reach {url}: {e}")))?;

    let status = resp.status().as_u16();
    let resp_text = resp.body_mut().read_to_string().unwrap_or_default();
    if status != 200 {
        return Err(map_http_error(status, &resp_text, "Pairing failed"));
    }

    serde_json::from_str::<PairResponse>(&resp_text)
        .map_err(|e| BashMenuError::Sync(format!("Invalid pair response JSON: {e}")))
}

impl SyncBackend for BmServerBackend {
    fn health(&self) -> Result<ServerHealth> {
        let url = format!("{}/v1/health", self.base_url);
        let mut resp = self
            .agent
            .get(&url)
            .call()
            .map_err(|e| BashMenuError::Sync(format!("Failed to reach {url}: {e}")))?;
        let status = resp.status().as_u16();
        let text = resp.body_mut().read_to_string().unwrap_or_default();
        if status != 200 {
            return Err(map_http_error(status, &text, "Health check failed"));
        }
        serde_json::from_str(&text)
            .map_err(|e| BashMenuError::Sync(format!("Invalid health JSON: {e}")))
    }

    fn manifest(&self) -> Result<SyncManifest> {
        let url = format!("{}/v1/manifest", self.base_url);
        let mut resp = self
            .agent
            .get(&url)
            .header("Authorization", &self.auth_header())
            .call()
            .map_err(|e| BashMenuError::Sync(format!("Manifest request failed: {e}")))?;
        let status = resp.status().as_u16();
        let text = resp.body_mut().read_to_string().unwrap_or_default();
        if status != 200 {
            return Err(map_http_error(status, &text, "Manifest fetch failed"));
        }
        serde_json::from_str(&text)
            .map_err(|e| BashMenuError::Sync(format!("Invalid manifest JSON: {e}")))
    }

    fn get_file(&self, rel_path: &str) -> Result<Vec<u8>> {
        let url = self.file_url(rel_path)?;
        let mut resp = self
            .agent
            .get(&url)
            .header("Authorization", &self.auth_header())
            .call()
            .map_err(|e| BashMenuError::Sync(format!("Download failed for '{rel_path}': {e}")))?;
        let status = resp.status().as_u16();
        if status != 200 {
            let text = resp.body_mut().read_to_string().unwrap_or_default();
            return Err(map_http_error(
                status,
                &text,
                &format!("Download failed for '{rel_path}'"),
            ));
        }
        let expected_etag = resp
            .headers()
            .get("etag")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.trim().trim_matches('"').to_ascii_lowercase());
        let bytes = resp
            .body_mut()
            .with_config()
            .limit(64 * 1024 * 1024)
            .read_to_vec()
            .map_err(|e| {
                BashMenuError::Sync(format!("Failed reading body for '{rel_path}': {e}"))
            })?;
        if let Some(etag) = expected_etag {
            let actual = sha256_hex(&bytes);
            if actual != etag {
                return Err(BashMenuError::Sync(format!(
                    "Integrity check failed for '{rel_path}': ETag mismatch"
                )));
            }
        }
        Ok(bytes)
    }

    fn put_file(
        &self,
        rel_path: &str,
        bytes: &[u8],
        condition: &PutCondition,
        executable: bool,
    ) -> Result<SyncFileEntry> {
        let url = self.file_url(rel_path)?;
        let mut req = self
            .agent
            .put(&url)
            .header("Authorization", &self.auth_header())
            .header("Content-Type", "application/octet-stream");
        if executable {
            req = req.header("X-BashMenu-Executable", "1");
        }
        match condition {
            PutCondition::Any => {}
            PutCondition::IfMatch(sha) => {
                req = req.header("If-Match", sha);
            }
            PutCondition::IfNoneMatch => {
                req = req.header("If-None-Match", "*");
            }
        }
        let mut resp = req
            .send(bytes)
            .map_err(|e| BashMenuError::Sync(format!("Upload failed for '{rel_path}': {e}")))?;
        let status = resp.status().as_u16();
        let text = resp.body_mut().read_to_string().unwrap_or_default();
        if status != 200 && status != 201 {
            return Err(map_http_error(
                status,
                &text,
                &format!("Upload failed for '{rel_path}'"),
            ));
        }
        serde_json::from_str(&text)
            .map_err(|e| BashMenuError::Sync(format!("Invalid upload response JSON: {e}")))
    }

    fn move_file(&self, from: &str, to: &str) -> Result<()> {
        validate_sync_rel_path(from)?;
        validate_sync_rel_path(to)?;
        let url = format!("{}/v1/move", self.base_url);
        let body = serde_json::to_vec(&MoveRequest { from, to })
            .map_err(|e| BashMenuError::Sync(format!("JSON encode failed: {e}")))?;
        let mut resp = self
            .agent
            .post(&url)
            .header("Authorization", &self.auth_header())
            .header("Content-Type", "application/json")
            .send(body)
            .map_err(|e| BashMenuError::Sync(format!("Move failed ({from} -> {to}): {e}")))?;
        let status = resp.status().as_u16();
        let text = resp.body_mut().read_to_string().unwrap_or_default();
        if status != 200 {
            return Err(map_http_error(
                status,
                &text,
                &format!("Move failed ({from} -> {to})"),
            ));
        }
        Ok(())
    }

    fn delete_file(&self, rel_path: &str, expected_sha256: Option<&str>) -> Result<()> {
        let url = self.file_url(rel_path)?;
        let mut req = self
            .agent
            .delete(&url)
            .header("Authorization", &self.auth_header());
        if let Some(sha) = expected_sha256 {
            req = req.header("If-Match", sha);
        }
        let mut resp = req
            .call()
            .map_err(|e| BashMenuError::Sync(format!("Delete failed for '{rel_path}': {e}")))?;
        let status = resp.status().as_u16();
        let text = resp.body_mut().read_to_string().unwrap_or_default();
        if status != 200 && status != 204 && status != 404 {
            return Err(map_http_error(
                status,
                &text,
                &format!("Delete failed for '{rel_path}'"),
            ));
        }
        Ok(())
    }
}

fn map_http_error(status: u16, body: &str, context: &str) -> BashMenuError {
    let detail = body.trim();
    match status {
        401 => BashMenuError::Sync(format!(
            "{context}: unauthorized (device token rejected or revoked)"
        )),
        409 => BashMenuError::Sync(format!(
            "{context}: remote file changed concurrently (re-run `bm --sync`)"
        )),
        429 => BashMenuError::Sync(format!(
            "{context}: too many attempts — generate a fresh pairing code on the server"
        )),
        _ if detail.is_empty() => BashMenuError::Sync(format!("{context}: HTTP {status}")),
        _ => BashMenuError::Sync(format!("{context}: HTTP {status} ({detail})")),
    }
}

fn percent_encode_segment(seg: &str) -> String {
    let mut out = String::with_capacity(seg.len());
    for b in seg.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            use std::fmt::Write as _;
            let _ = write!(&mut out, "%{b:02X}");
        }
    }
    out
}

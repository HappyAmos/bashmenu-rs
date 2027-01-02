//! Minimal, bounded, low-memory HTTP/1.1 (+ optional TLS) server for `bmserver`.

use crate::storage::{ServerStorage, StorageError, MAX_UPLOAD_BYTES};
use anyhow::{anyhow, Context, Result};
use bashmenu_core::{PutCondition, ServerHealth};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use serde::Deserialize;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// Maximum concurrent client connections to keep RSS tiny.
const MAX_CONCURRENT_CONNS: usize = 32;
/// Maximum HTTP request line length (4 KiB), enforced *during* read.
const MAX_REQUEST_LINE_BYTES: usize = 4096;
/// Maximum total HTTP header block size (16 KiB), enforced *during* read.
const MAX_HEADER_BYTES: usize = 16 * 1024;
/// Maximum JSON request body size for `/v1/pair` and `/v1/move` (16 KiB).
const MAX_JSON_BODY_BYTES: u64 = 16 * 1024;
/// Overall deadline for a single HTTP request to defeat Slowloris stalls.
const REQUEST_DEADLINE: Duration = Duration::from_secs(30);
/// Per-IP failed pairing window and strike cap.
const PAIR_IP_WINDOW: Duration = Duration::from_secs(120);
const PAIR_IP_MAX_FAILS: u32 = 10;

/// Optional TLS certificate/key pair for `bmserver serve`.
pub struct TlsFiles<'a> {
    /// Path to PEM certificate chain.
    pub cert_path: &'a Path,
    /// Path to PEM private key.
    pub key_path: &'a Path,
}

/// Per-IP failed pairing rate limiter.
#[derive(Default)]
struct PairRateLimiter {
    entries: Mutex<HashMap<IpAddr, (u32, Instant)>>,
}

impl PairRateLimiter {
    fn is_throttled(&self, ip: IpAddr) -> bool {
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        map.retain(|_, (_, started)| now.duration_since(*started) < PAIR_IP_WINDOW);
        map.get(&ip)
            .map(|(count, _)| *count >= PAIR_IP_MAX_FAILS)
            .unwrap_or(false)
    }

    fn record_failure(&self, ip: IpAddr) {
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let entry = map.entry(ip).or_insert((0, now));
        if now.duration_since(entry.1) >= PAIR_IP_WINDOW {
            *entry = (1, now);
        } else {
            entry.0 = entry.0.saturating_add(1);
        }
    }

    fn clear(&self, ip: IpAddr) {
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        map.remove(&ip);
    }
}

/// Builds a `rustls::ServerConfig` from PEM files.
pub fn load_tls_config(tls: TlsFiles<'_>) -> Result<Arc<rustls::ServerConfig>> {
    let certs: Vec<CertificateDer<'static>> = CertificateDer::pem_file_iter(tls.cert_path)
        .with_context(|| format!("failed opening TLS cert {}", tls.cert_path.display()))?
        .collect::<std::result::Result<Vec<_>, _>>()
        .with_context(|| format!("invalid PEM cert in {}", tls.cert_path.display()))?;
    if certs.is_empty() {
        return Err(anyhow!(
            "no certificates found in {}",
            tls.cert_path.display()
        ));
    }
    let key = PrivateKeyDer::from_pem_file(tls.key_path)
        .with_context(|| format!("failed reading TLS key {}", tls.key_path.display()))?;

    // `ring` is already linked by `ureq` and keeps builds pure-Rust/CMake-free.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .context("failed configuring TLS protocol versions")?
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .context("TLS certificate and private key do not match")?;
    Ok(Arc::new(config))
}

/// Runs the `bmserver` accept loop until `shutdown` becomes `true`.
pub fn run_server(
    listener: TcpListener,
    storage: Arc<ServerStorage>,
    tls_config: Option<Arc<rustls::ServerConfig>>,
    shutdown: Arc<AtomicBool>,
) -> Result<()> {
    listener.set_nonblocking(true)?;
    let active_conns = Arc::new(AtomicUsize::new(0));
    let pair_limiter = Arc::new(PairRateLimiter::default());

    while !shutdown.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, peer)) => {
                let prev = active_conns.fetch_add(1, Ordering::AcqRel);
                if prev >= MAX_CONCURRENT_CONNS {
                    active_conns.fetch_sub(1, Ordering::AcqRel);
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_write_timeout(Some(Duration::from_millis(250)));
                    let mut s = stream;
                    let _ = write_response(&mut s, 503, "text/plain", b"server busy", &[]);
                    continue;
                }
                let storage = Arc::clone(&storage);
                let tls = tls_config.clone();
                let counter = Arc::clone(&active_conns);
                let limiter = Arc::clone(&pair_limiter);
                thread::spawn(move || {
                    let _ = handle_connection(stream, peer, &storage, tls, &limiter);
                    counter.fetch_sub(1, Ordering::AcqRel);
                });
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(25));
            }
            Err(e) => {
                eprintln!("[bmserver] accept error: {e}");
                thread::sleep(Duration::from_millis(50));
            }
        }
    }

    // Wait up to 5 seconds for in-flight atomic writes to finish cleanly.
    for _ in 0..200 {
        if active_conns.load(Ordering::Acquire) == 0 {
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }
    Ok(())
}

/// Wrapper enforcing an overall wall-clock deadline on every socket read.
struct DeadlineStream<S> {
    inner: S,
    deadline: Instant,
}

impl<S: Read> Read for DeadlineStream<S> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if Instant::now() >= self.deadline {
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "request deadline exceeded",
            ));
        }
        self.inner.read(buf)
    }
}

impl<S: Write> Write for DeadlineStream<S> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.inner.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

fn handle_connection(
    stream: TcpStream,
    peer: SocketAddr,
    storage: &ServerStorage,
    tls_config: Option<Arc<rustls::ServerConfig>>,
    pair_limiter: &PairRateLimiter,
) -> Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(15)))?;
    let deadline = Instant::now() + REQUEST_DEADLINE;

    if let Some(cfg) = tls_config {
        let conn = rustls::ServerConnection::new(cfg)?;
        let tls_stream = rustls::StreamOwned::new(conn, stream);
        let mut wrapped = DeadlineStream {
            inner: tls_stream,
            deadline,
        };
        process_single_request(&mut wrapped, peer.ip(), storage, pair_limiter)
    } else {
        let mut wrapped = DeadlineStream {
            inner: stream,
            deadline,
        };
        process_single_request(&mut wrapped, peer.ip(), storage, pair_limiter)
    }
}

/// Reads a single LF-terminated line while strictly capping bytes allocated.
fn read_bounded_line<R: BufRead>(
    reader: &mut R,
    max_bytes: usize,
) -> std::result::Result<Option<String>, (u16, &'static str)> {
    let mut buf = Vec::new();
    loop {
        let avail = match reader.fill_buf() {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {
                return Err((408, "request timeout"));
            }
            Err(_) => return Err((400, "malformed request")),
        };
        if avail.is_empty() {
            if buf.is_empty() {
                return Ok(None);
            }
            break;
        }
        if let Some(nl) = avail.iter().position(|&b| b == b'\n') {
            let take = nl + 1;
            if buf.len() + take > max_bytes {
                return Err((431, "request line or header too large"));
            }
            buf.extend_from_slice(&avail[..take]);
            reader.consume(take);
            break;
        } else {
            let take = avail.len();
            if buf.len() + take > max_bytes {
                return Err((431, "request line or header too large"));
            }
            buf.extend_from_slice(avail);
            reader.consume(take);
        }
    }
    String::from_utf8(buf)
        .map(Some)
        .map_err(|_| (400, "invalid UTF-8 in HTTP header"))
}

struct ParsedHeaders {
    method: String,
    target: String,
    headers: HashMap<String, String>,
    content_length: u64,
}

fn read_http_headers<R: BufRead>(
    reader: &mut R,
) -> std::result::Result<Option<ParsedHeaders>, (u16, &'static str)> {
    let Some(request_line) =
        read_bounded_line(reader, MAX_REQUEST_LINE_BYTES).map_err(|(c, m)| {
            if c == 431 {
                (414, "request URI too long")
            } else {
                (c, m)
            }
        })?
    else {
        return Ok(None);
    };

    let parts: Vec<&str> = request_line
        .trim_end_matches(['\r', '\n'])
        .split_whitespace()
        .collect();
    if parts.len() < 2 {
        return Err((400, "malformed HTTP request line"));
    }
    let method = parts[0].to_ascii_uppercase();
    let target = parts[1].to_string();

    let mut headers = HashMap::new();
    let mut total_hdr_bytes = request_line.len();
    let mut parsed_content_length: Option<u64> = None;

    loop {
        let remaining = MAX_HEADER_BYTES.saturating_sub(total_hdr_bytes);
        if remaining == 0 {
            return Err((431, "headers too large"));
        }
        let Some(line) = read_bounded_line(reader, remaining)? else {
            break;
        };
        total_hdr_bytes += line.len();
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        let Some((k, v)) = trimmed.split_once(':') else {
            return Err((400, "malformed HTTP header"));
        };
        let key = k.trim().to_ascii_lowercase();
        let val = v.trim().to_string();

        if key == "transfer-encoding" {
            return Err((501, "Transfer-Encoding is not supported"));
        }
        if key == "content-length" {
            if val.is_empty() || !val.bytes().all(|b| b.is_ascii_digit()) {
                return Err((400, "invalid Content-Length header"));
            }
            let cl = val
                .parse::<u64>()
                .map_err(|_| (400, "invalid Content-Length header"))?;
            if let Some(prev) = parsed_content_length {
                if prev != cl {
                    return Err((400, "conflicting duplicate Content-Length headers"));
                }
            } else {
                parsed_content_length = Some(cl);
            }
        }
        headers.insert(key, val);
    }

    Ok(Some(ParsedHeaders {
        method,
        target,
        headers,
        content_length: parsed_content_length.unwrap_or(0),
    }))
}

fn read_small_body<R: Read>(
    reader: &mut R,
    content_length: u64,
    max_bytes: u64,
) -> std::result::Result<Vec<u8>, (u16, &'static str)> {
    if content_length > max_bytes {
        return Err((413, "request payload too large"));
    }
    let mut body = vec![0u8; content_length as usize];
    if content_length > 0 {
        reader.read_exact(&mut body).map_err(|e| {
            if e.kind() == std::io::ErrorKind::TimedOut {
                (408, "request timeout")
            } else {
                (400, "truncated request body")
            }
        })?;
    }
    Ok(body)
}

fn extract_bearer_token(headers: &HashMap<String, String>) -> Option<&str> {
    let val = headers.get("authorization")?;
    let (scheme, rest) = val.split_once(' ')?;
    if scheme.eq_ignore_ascii_case("bearer") {
        let tok = rest.trim();
        if !tok.is_empty() {
            return Some(tok);
        }
    }
    None
}

#[derive(Deserialize)]
struct PairReq {
    code: String,
    device_name: String,
}

#[derive(Deserialize)]
struct MoveReq {
    from: String,
    to: String,
}

fn write_storage_error<W: Write>(stream: &mut W, err: &StorageError) -> std::io::Result<()> {
    if err.http_status() >= 500 {
        eprintln!("[bmserver] internal error: {err}");
    }
    write_response(
        stream,
        err.http_status(),
        "text/plain",
        err.client_message().as_bytes(),
        &[],
    )
}

fn process_single_request<S: Read + Write>(
    stream: &mut S,
    peer_ip: IpAddr,
    storage: &ServerStorage,
    pair_limiter: &PairRateLimiter,
) -> Result<()> {
    let mut reader = BufReader::new(stream);
    let req = match read_http_headers(&mut reader) {
        Ok(Some(r)) => r,
        Ok(None) => return Ok(()),
        Err((code, msg)) => {
            let _ = write_response(reader.get_mut(), code, "text/plain", msg.as_bytes(), &[]);
            return Ok(());
        }
    };

    let path = req.target.split(['?', '#']).next().unwrap_or(&req.target);

    // Public endpoints: /v1/health and /v1/pair (strictly capped bodies).
    if req.method == "GET" && path == "/v1/health" {
        if req.content_length > 0 {
            write_response(
                reader.get_mut(),
                400,
                "text/plain",
                b"GET request must not include body",
                &[],
            )?;
            return Ok(());
        }
        let health = ServerHealth {
            service: "bmserver".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            api_version: 1,
        };
        let body = serde_json::to_vec(&health)?;
        write_response(reader.get_mut(), 200, "application/json", &body, &[])?;
        return Ok(());
    }

    if req.method == "POST" && path == "/v1/pair" {
        if pair_limiter.is_throttled(peer_ip) {
            write_response(
                reader.get_mut(),
                429,
                "text/plain",
                b"too many pairing attempts from this address",
                &[],
            )?;
            return Ok(());
        }
        let body = match read_small_body(&mut reader, req.content_length, MAX_JSON_BODY_BYTES) {
            Ok(b) => b,
            Err((code, msg)) => {
                write_response(reader.get_mut(), code, "text/plain", msg.as_bytes(), &[])?;
                return Ok(());
            }
        };
        let parsed: PairReq = match serde_json::from_slice(&body) {
            Ok(p) => p,
            Err(_) => {
                write_response(
                    reader.get_mut(),
                    400,
                    "text/plain",
                    b"invalid JSON body",
                    &[],
                )?;
                return Ok(());
            }
        };
        match storage.redeem_pairing_code(&parsed.code, &parsed.device_name) {
            Ok(resp) => {
                pair_limiter.clear(peer_ip);
                let out = serde_json::to_vec(&resp)?;
                write_response(reader.get_mut(), 200, "application/json", &out, &[])?;
            }
            Err(err) => {
                pair_limiter.record_failure(peer_ip);
                write_storage_error(reader.get_mut(), &err)?;
            }
        }
        return Ok(());
    }

    // All remaining endpoints require a valid Bearer token BEFORE reading body.
    let Some(ctx) = extract_bearer_token(&req.headers).and_then(|t| storage.authenticate_token(t))
    else {
        write_response(reader.get_mut(), 401, "text/plain", b"unauthorized", &[])?;
        return Ok(());
    };
    let _ = &ctx.device_id;

    if req.method == "GET" && path == "/v1/manifest" {
        match storage.get_manifest(&ctx) {
            Ok(manifest) => {
                let body = serde_json::to_vec(&manifest)?;
                write_response(reader.get_mut(), 200, "application/json", &body, &[])?;
            }
            Err(err) => write_storage_error(reader.get_mut(), &err)?,
        }
        return Ok(());
    }

    if req.method == "POST" && path == "/v1/move" {
        let body = match read_small_body(&mut reader, req.content_length, MAX_JSON_BODY_BYTES) {
            Ok(b) => b,
            Err((code, msg)) => {
                write_response(reader.get_mut(), code, "text/plain", msg.as_bytes(), &[])?;
                return Ok(());
            }
        };
        let parsed: MoveReq = match serde_json::from_slice(&body) {
            Ok(p) => p,
            Err(_) => {
                write_response(
                    reader.get_mut(),
                    400,
                    "text/plain",
                    b"invalid JSON body",
                    &[],
                )?;
                return Ok(());
            }
        };
        match storage.move_file(&ctx, &parsed.from, &parsed.to) {
            Ok(()) => {
                write_response(
                    reader.get_mut(),
                    200,
                    "application/json",
                    b"{\"ok\":true}",
                    &[],
                )?;
            }
            Err(err) => write_storage_error(reader.get_mut(), &err)?,
        }
        return Ok(());
    }

    if let Some(encoded_rel) = path.strip_prefix("/v1/files/") {
        let rel_path = match percent_decode(encoded_rel) {
            Ok(p) => p,
            Err(_) => {
                write_response(
                    reader.get_mut(),
                    400,
                    "text/plain",
                    b"invalid percent encoding",
                    &[],
                )?;
                return Ok(());
            }
        };
        let if_match = req
            .headers
            .get("if-match")
            .map(|s| s.trim().trim_matches('"'));
        let if_none_match = req
            .headers
            .get("if-none-match")
            .map(|s| s.trim() == "*")
            .unwrap_or(false);

        match req.method.as_str() {
            "GET" => match storage.open_file_for_read(&ctx, &rel_path) {
                Ok(Some(mut open_file)) => {
                    write_streaming_file_response(
                        reader.get_mut(),
                        &mut open_file.file,
                        open_file.size,
                        &open_file.sha256,
                    )?;
                }
                Ok(None) => write_response(reader.get_mut(), 404, "text/plain", b"not found", &[])?,
                Err(err) => write_storage_error(reader.get_mut(), &err)?,
            },
            "PUT" => {
                if req.content_length > MAX_UPLOAD_BYTES {
                    write_response(
                        reader.get_mut(),
                        413,
                        "text/plain",
                        b"payload exceeds 64 MiB limit",
                        &[],
                    )?;
                    return Ok(());
                }
                let cond = if if_none_match {
                    PutCondition::IfNoneMatch
                } else if let Some(sha) = if_match {
                    PutCondition::IfMatch(sha.to_string())
                } else {
                    PutCondition::Any
                };
                let executable = req
                    .headers
                    .get("x-bashmenu-executable")
                    .map(|v| v.trim() == "1" || v.trim().eq_ignore_ascii_case("true"))
                    .unwrap_or(false);
                match storage.put_file_streaming(
                    &ctx,
                    &rel_path,
                    &mut reader,
                    req.content_length,
                    &cond,
                    executable,
                ) {
                    Ok(entry) => {
                        let body = serde_json::to_vec(&entry)?;
                        write_response(reader.get_mut(), 200, "application/json", &body, &[])?;
                    }
                    Err(err) => write_storage_error(reader.get_mut(), &err)?,
                }
            }
            "DELETE" => match storage.delete_file(&ctx, &rel_path, if_match) {
                Ok(true) => {
                    write_response(
                        reader.get_mut(),
                        200,
                        "application/json",
                        b"{\"ok\":true}",
                        &[],
                    )?;
                }
                Ok(false) => {
                    write_response(reader.get_mut(), 404, "text/plain", b"not found", &[])?;
                }
                Err(err) => write_storage_error(reader.get_mut(), &err)?,
            },
            _ => write_response(
                reader.get_mut(),
                405,
                "text/plain",
                b"method not allowed",
                &[],
            )?,
        }
        return Ok(());
    }

    write_response(reader.get_mut(), 404, "text/plain", b"not found", &[])?;
    Ok(())
}

fn write_streaming_file_response<W: Write, R: Read>(
    stream: &mut W,
    file: &mut R,
    size: u64,
    etag: &str,
) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {size}\r\nETag: {etag}\r\nConnection: close\r\n\r\n"
    )?;
    let mut buf = [0u8; 16 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        stream.write_all(&buf[..n])?;
    }
    stream.flush()
}

fn write_response<W: Write>(
    stream: &mut W,
    status: u16,
    content_type: &str,
    body: &[u8],
    extra_headers: &[(&str, &str)],
) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        409 => "Conflict",
        413 => "Payload Too Large",
        414 => "URI Too Long",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        503 => "Service Unavailable",
        _ => "Error",
    };
    write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    )?;
    for (k, v) in extra_headers {
        write!(stream, "{k}: {v}\r\n")?;
    }
    stream.write_all(b"\r\n")?;
    stream.write_all(body)?;
    stream.flush()
}

fn percent_decode(input: &str) -> Result<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err(anyhow!("truncated percent escape"));
            }
            let hi = from_hex(bytes[i + 1]).ok_or_else(|| anyhow!("invalid hex"))?;
            let lo = from_hex(bytes[i + 2]).ok_or_else(|| anyhow!("invalid hex"))?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| anyhow!("invalid UTF-8 path"))
}

fn from_hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

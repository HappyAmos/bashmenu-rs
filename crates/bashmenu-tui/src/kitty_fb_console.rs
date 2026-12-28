//! Full-screen `/dev/fb0` Kitty Graphics Protocol terminal wrapper (`bm-kitty`).
//!
//! Spawns an external command inside a real POSIX PTY with `TERM=xterm-kitty`,
//! `COLORTERM=truecolor`, and exact framebuffer pixel dimensions (`ws_xpixel`,
//! `ws_ypixel`). Intercepts Kitty Graphics Protocol APC commands (`\x1b_G...\x1b\\`),
//! decodes raw RGBA/RGB/PNG payloads (via direct base64, file, temp-file, or
//! POSIX shared memory), and composites z-ordered image placements together with
//! the `vt100` text grid and software mouse cursor directly onto `/dev/fb0` in a
//! single pass.

use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::process::Command;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::style::Color;

#[cfg(target_os = "linux")]
use crate::framebuffer::{is_framebuffer_available, is_linux_console};
use crate::framebuffer::{FbKittyOverlay, FramebufferDevice, PreconvertedFbImage};
#[cfg(target_os = "linux")]
use crate::kitty_graphics::supports_kitty_graphics;

/// Configuration options for launching [`run_kitty_fb_console`].
#[derive(Debug, Clone)]
pub struct KittyConsoleOptions {
    /// Optional Nerd Font / TrueType font specification (from `bashmenu.yml`).
    pub fb_font: Option<String>,
    /// Default terminal background color.
    pub default_bg: Color,
}

impl Default for KittyConsoleOptions {
    fn default() -> Self {
        Self {
            fb_font: None,
            default_bg: Color::Black,
        }
    }
}

/// Returns `true` when the current environment should use the `/dev/fb0` Kitty
/// Graphics terminal wrapper rather than native terminal passthrough.
pub fn should_use_fb_kitty_console(fb_enabled: bool) -> bool {
    #[cfg(target_os = "linux")]
    {
        fb_enabled && !supports_kitty_graphics() && is_linux_console() && is_framebuffer_available()
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = fb_enabled;
        false
    }
}

/// Standard Base64 decoder (RFC 4648, ignores ASCII whitespace).
pub fn base64_decode(input: &[u8]) -> Result<Vec<u8>, &'static str> {
    let mut out = Vec::with_capacity((input.len() / 4) * 3);
    let mut buf = [0u8; 4];
    let mut count = 0usize;
    let mut pad = 0usize;

    for &b in input {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            buf[count] = 0;
            count += 1;
            pad += 1;
        } else {
            if pad > 0 {
                return Err("unexpected data after base64 padding");
            }
            let val = match b {
                b'A'..=b'Z' => b - b'A',
                b'a'..=b'z' => b - b'a' + 26,
                b'0'..=b'9' => b - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => return Err("invalid base64 byte"),
            };
            buf[count] = val;
            count += 1;
        }
        if count == 4 {
            out.push((buf[0] << 2) | (buf[1] >> 4));
            if pad < 2 {
                out.push((buf[1] << 4) | (buf[2] >> 2));
            }
            if pad < 1 {
                out.push((buf[2] << 6) | buf[3]);
            }
            count = 0;
            pad = 0;
        }
    }
    if count != 0 {
        return Err("truncated base64 quantum");
    }
    Ok(out)
}

/// Parsed Kitty Graphics Protocol APC command (`\x1b_G<params>;<payload>\x1b\\`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KittyCommand {
    /// Action: `'t'` transmit, `'T'` transmit+place, `'p'` place, `'d'` delete, `'q'` query.
    pub action: Option<char>,
    /// Format: `24` (RGB), `32` (RGBA, default), `100` (PNG).
    pub format: u32,
    /// Transmission medium: `'d'` direct (default), `'f'` file, `'t'` temp file, `'s'` shm.
    pub medium: char,
    /// Source image pixel width (`s`).
    pub width: u32,
    /// Source image pixel height (`v`).
    pub height: u32,
    /// Image ID (`i`).
    pub image_id: u32,
    /// Image number (`I`).
    pub image_number: u32,
    /// Placement ID (`p`).
    pub placement_id: u32,
    /// Quiet level (`q`): `0` all replies, `1` errors only, `2` none.
    pub quiet: u8,
    /// More chunks follow (`m=1`).
    pub more: bool,
    /// Source crop X (`x`).
    pub src_x: u32,
    /// Source crop Y (`y`).
    pub src_y: u32,
    /// Source crop width (`w`).
    pub src_w: u32,
    /// Source crop height (`h`).
    pub src_h: u32,
    /// Sub-cell X pixel offset (`X`).
    pub cell_x_offset: u32,
    /// Sub-cell Y pixel offset (`Y`).
    pub cell_y_offset: u32,
    /// Target columns (`c`).
    pub cols: u32,
    /// Target rows (`r`).
    pub rows: u32,
    /// Z-index (`z`).
    pub z_index: i32,
    /// Do not move cursor (`C=1`).
    pub no_cursor_move: bool,
    /// Delete target selector (`d`).
    pub delete_action: char,
    /// Raw (still base64-encoded) payload bytes.
    pub payload: Vec<u8>,
}

/// Parses the body of a Kitty Graphics APC sequence (the bytes after `\x1b_G`
/// and before `\x1b\\`).
pub fn parse_kitty_apc(body: &[u8]) -> KittyCommand {
    let mut cmd = KittyCommand {
        format: 32,
        medium: 'd',
        delete_action: 'a',
        ..KittyCommand::default()
    };

    let (header, payload) = match body.iter().position(|&b| b == b';') {
        Some(idx) => (&body[..idx], &body[idx + 1..]),
        None => (body, &[][..]),
    };
    cmd.payload = payload.to_vec();

    if let Ok(hdr_str) = std::str::from_utf8(header) {
        for pair in hdr_str.split(',') {
            let Some((k, v)) = pair.split_once('=') else {
                continue;
            };
            match k {
                "a" => cmd.action = v.chars().next(),
                "f" => {
                    if let Ok(n) = v.parse() {
                        cmd.format = n;
                    }
                }
                "t" => {
                    if let Some(c) = v.chars().next() {
                        cmd.medium = c;
                    }
                }
                "s" => {
                    if let Ok(n) = v.parse() {
                        cmd.width = n;
                    }
                }
                "v" => {
                    if let Ok(n) = v.parse() {
                        cmd.height = n;
                    }
                }
                "i" => {
                    if let Ok(n) = v.parse() {
                        cmd.image_id = n;
                    }
                }
                "I" => {
                    if let Ok(n) = v.parse() {
                        cmd.image_number = n;
                    }
                }
                "p" => {
                    if let Ok(n) = v.parse() {
                        cmd.placement_id = n;
                    }
                }
                "q" => {
                    if let Ok(n) = v.parse() {
                        cmd.quiet = n;
                    }
                }
                "m" => cmd.more = v == "1",
                "x" => {
                    if let Ok(n) = v.parse() {
                        cmd.src_x = n;
                    }
                }
                "y" => {
                    if let Ok(n) = v.parse() {
                        cmd.src_y = n;
                    }
                }
                "w" => {
                    if let Ok(n) = v.parse() {
                        cmd.src_w = n;
                    }
                }
                "h" => {
                    if let Ok(n) = v.parse() {
                        cmd.src_h = n;
                    }
                }
                "X" => {
                    if let Ok(n) = v.parse() {
                        cmd.cell_x_offset = n;
                    }
                }
                "Y" => {
                    if let Ok(n) = v.parse() {
                        cmd.cell_y_offset = n;
                    }
                }
                "c" => {
                    if let Ok(n) = v.parse() {
                        cmd.cols = n;
                    }
                }
                "r" => {
                    if let Ok(n) = v.parse() {
                        cmd.rows = n;
                    }
                }
                "z" => {
                    if let Ok(n) = v.parse() {
                        cmd.z_index = n;
                    }
                }
                "C" => cmd.no_cursor_move = v == "1",
                "d" => {
                    if let Some(c) = v.chars().next() {
                        cmd.delete_action = c;
                    }
                }
                _ => {}
            }
        }
    }

    cmd
}

/// Formats a Kitty Graphics Protocol response sequence (`\x1b_Gi=...;...\x1b\\`).
pub fn format_kitty_reply(
    image_id: u32,
    placement_id: u32,
    status: &str,
    quiet: u8,
) -> Option<Vec<u8>> {
    let is_ok = status == "OK";
    if quiet >= 2 || (quiet == 1 && is_ok) {
        return None;
    }
    if image_id == 0 && placement_id == 0 {
        return None;
    }
    let reply = if placement_id > 0 {
        format!("\x1b_Gi={image_id},p={placement_id};{status}\x1b\\")
    } else {
        format!("\x1b_Gi={image_id};{status}\x1b\\")
    };
    Some(reply.into_bytes())
}

/// A decoded, framebuffer-ready Kitty image stored by ID.
#[derive(Debug, Clone)]
pub struct StoredKittyImage {
    pub image: PreconvertedFbImage,
    /// Present only when the image contains translucent pixels (`alpha < 255`).
    pub rgba: Option<Vec<u8>>,
}

/// An active Kitty image placement on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KittyPlacement {
    pub image_id: u32,
    pub placement_id: u32,
    pub dst_x: u32,
    pub dst_y: u32,
    pub src_x: u32,
    pub src_y: u32,
    pub draw_w: u32,
    pub draw_h: u32,
    pub z: i32,
    pub seq: u64,
}

/// In-memory store for Kitty Graphics Protocol images, placements, and chunked transfers.
#[derive(Debug, Default)]
pub struct KittyImageStore {
    pub images: HashMap<u32, StoredKittyImage>,
    pub placements: Vec<KittyPlacement>,
    pending_chunk: Option<KittyCommand>,
    next_auto_id: u32,
    next_seq: u64,
}

impl KittyImageStore {
    /// Creates an empty Kitty image store.
    pub fn new() -> Self {
        Self {
            images: HashMap::new(),
            placements: Vec::new(),
            pending_chunk: None,
            next_auto_id: 1_000_000,
            next_seq: 1,
        }
    }

    fn alloc_id(&mut self, requested: u32) -> u32 {
        if requested > 0 {
            requested
        } else {
            let id = self.next_auto_id;
            self.next_auto_id = self.next_auto_id.wrapping_add(1).max(1_000_000);
            id
        }
    }

    /// Processes a single parsed [`KittyCommand`], updating stored images and
    /// placements, and returns `(optional_reply_bytes, visuals_changed)`.
    pub fn handle_command(
        &mut self,
        cmd: KittyCommand,
        cursor: (u16, u16),
        cell_size: (u32, u32),
        fb: &FramebufferDevice,
    ) -> (Option<Vec<u8>>, bool) {
        // Reassemble multi-chunk transfers (`m=1` .. `m=0`).
        let effective = if let Some(mut acc) = self.pending_chunk.take() {
            acc.payload.extend_from_slice(&cmd.payload);
            if cmd.more {
                self.pending_chunk = Some(acc);
                return (None, false);
            }
            acc
        } else if cmd.more {
            self.pending_chunk = Some(cmd);
            return (None, false);
        } else {
            cmd
        };

        let action = effective.action.unwrap_or('T');
        match action {
            'q' => {
                // Graphics capability / medium query
                let status = match effective.medium {
                    'd' => {
                        if matches!(effective.format, 24 | 32 | 100) {
                            "OK"
                        } else {
                            "EINVAL:unsupported format"
                        }
                    }
                    'f' | 't' => match load_medium_bytes(&effective) {
                        Ok(_) => "OK",
                        Err(_) => "ENOENT:cannot open file",
                    },
                    's' => match load_medium_bytes(&effective) {
                        Ok(_) => "OK",
                        Err(_) => "ENOENT:cannot open shm",
                    },
                    _ => "EINVAL:unsupported medium",
                };
                let reply = format_kitty_reply(
                    effective.image_id,
                    effective.placement_id,
                    status,
                    effective.quiet,
                );
                (reply, false)
            }
            'd' => {
                let changed = self.handle_delete(&effective, cursor, cell_size);
                (None, changed)
            }
            'p' => {
                let changed = self.place_image(&effective, cursor, cell_size);
                let status = if changed {
                    "OK"
                } else {
                    "ENOENT:unknown image"
                };
                let reply = format_kitty_reply(
                    effective.image_id,
                    effective.placement_id,
                    status,
                    effective.quiet,
                );
                (reply, changed)
            }
            't' | 'T' => {
                let id = self.alloc_id(effective.image_id);
                match decode_kitty_image(&effective, fb) {
                    Ok(stored) => {
                        self.images.insert(id, stored);
                        let mut changed = false;
                        if action == 'T' {
                            let mut placed_cmd = effective.clone();
                            placed_cmd.image_id = id;
                            changed = self.place_image(&placed_cmd, cursor, cell_size);
                        }
                        let reply = format_kitty_reply(
                            effective.image_id,
                            effective.placement_id,
                            "OK",
                            effective.quiet,
                        );
                        (reply, changed)
                    }
                    Err(err_msg) => {
                        let reply = format_kitty_reply(
                            effective.image_id,
                            effective.placement_id,
                            err_msg,
                            effective.quiet,
                        );
                        (reply, false)
                    }
                }
            }
            _ => (None, false),
        }
    }

    fn place_image(
        &mut self,
        cmd: &KittyCommand,
        cursor: (u16, u16),
        cell_size: (u32, u32),
    ) -> bool {
        let Some(stored) = self.images.get(&cmd.image_id) else {
            return false;
        };
        let (cell_w, cell_h) = (cell_size.0.max(1), cell_size.1.max(1));
        let dst_x = (cursor.1 as u32)
            .saturating_mul(cell_w)
            .saturating_add(cmd.cell_x_offset);
        let dst_y = (cursor.0 as u32)
            .saturating_mul(cell_h)
            .saturating_add(cmd.cell_y_offset);
        let src_x = cmd.src_x.min(stored.image.width);
        let src_y = cmd.src_y.min(stored.image.height);
        let avail_w = stored.image.width.saturating_sub(src_x);
        let avail_h = stored.image.height.saturating_sub(src_y);
        let draw_w = if cmd.src_w > 0 {
            cmd.src_w.min(avail_w)
        } else if cmd.cols > 0 {
            (cmd.cols.saturating_mul(cell_w)).min(avail_w)
        } else {
            avail_w
        };
        let draw_h = if cmd.src_h > 0 {
            cmd.src_h.min(avail_h)
        } else if cmd.rows > 0 {
            (cmd.rows.saturating_mul(cell_h)).min(avail_h)
        } else {
            avail_h
        };

        // Replace any existing placement with the same (image_id, placement_id) when p > 0
        if cmd.placement_id > 0 {
            self.placements
                .retain(|pl| !(pl.image_id == cmd.image_id && pl.placement_id == cmd.placement_id));
        }
        let seq = self.next_seq;
        self.next_seq += 1;
        self.placements.push(KittyPlacement {
            image_id: cmd.image_id,
            placement_id: cmd.placement_id,
            dst_x,
            dst_y,
            src_x,
            src_y,
            draw_w,
            draw_h,
            z: cmd.z_index,
            seq,
        });
        true
    }

    fn handle_delete(
        &mut self,
        cmd: &KittyCommand,
        cursor: (u16, u16),
        cell_size: (u32, u32),
    ) -> bool {
        let before = self.placements.len();
        let free_data = cmd.delete_action.is_ascii_uppercase();
        match cmd.delete_action.to_ascii_lowercase() {
            'a' => {
                self.placements.clear();
                if free_data {
                    self.images.clear();
                }
            }
            'i' => {
                let target_id = cmd.image_id;
                let target_p = cmd.placement_id;
                self.placements.retain(|pl| {
                    if pl.image_id != target_id {
                        true
                    } else if target_p > 0 {
                        pl.placement_id != target_p
                    } else {
                        false
                    }
                });
                if free_data && !self.placements.iter().any(|pl| pl.image_id == target_id) {
                    self.images.remove(&target_id);
                }
            }
            'z' => {
                let target_z = cmd.z_index;
                self.placements.retain(|pl| pl.z != target_z);
            }
            'c' => {
                let (cw, ch) = (cell_size.0.max(1), cell_size.1.max(1));
                let cx = (cursor.1 as u32) * cw;
                let cy = (cursor.0 as u32) * ch;
                self.placements.retain(|pl| {
                    !(cx >= pl.dst_x
                        && cx < pl.dst_x.saturating_add(pl.draw_w)
                        && cy >= pl.dst_y
                        && cy < pl.dst_y.saturating_add(pl.draw_h))
                });
            }
            _ => {}
        }
        self.placements.len() != before
    }

    /// Collects active overlays sorted by `(z, seq)` for single-pass framebuffer rendering.
    pub fn build_overlays(&self) -> Vec<FbKittyOverlay<'_>> {
        let mut sorted: Vec<&KittyPlacement> = self.placements.iter().collect();
        sorted.sort_by_key(|p| (p.z, p.seq));
        let mut out = Vec::with_capacity(sorted.len());
        for pl in sorted {
            if let Some(stored) = self.images.get(&pl.image_id) {
                out.push(FbKittyOverlay {
                    image: &stored.image,
                    rgba: stored.rgba.as_deref(),
                    dst_x: pl.dst_x,
                    dst_y: pl.dst_y,
                    src_x: pl.src_x,
                    src_y: pl.src_y,
                    draw_w: pl.draw_w,
                    draw_h: pl.draw_h,
                    z: pl.z,
                });
            }
        }
        out
    }
}

/// Loads raw payload bytes according to the Kitty transmission medium (`d`, `f`, `t`, `s`).
fn load_medium_bytes(cmd: &KittyCommand) -> Result<Vec<u8>, &'static str> {
    let decoded = base64_decode(&cmd.payload)?;
    match cmd.medium {
        'd' => Ok(decoded),
        'f' | 't' => {
            let path_str = std::str::from_utf8(&decoded).map_err(|_| "EINVAL:invalid utf8 path")?;
            let path = Path::new(path_str);
            let data = std::fs::read(path).map_err(|_| "ENOENT:failed to read image file")?;
            if cmd.medium == 't' && path_str.contains("tty-graphics-protocol") {
                let _ = std::fs::remove_file(path);
            }
            Ok(data)
        }
        's' => {
            #[cfg(unix)]
            {
                let name_str =
                    std::str::from_utf8(&decoded).map_err(|_| "EINVAL:invalid utf8 shm name")?;
                read_and_unlink_posix_shm(name_str)
            }
            #[cfg(not(unix))]
            {
                Err("EINVAL:shm unsupported on this platform")
            }
        }
        _ => Err("EINVAL:unsupported transmission medium"),
    }
}

#[cfg(unix)]
fn read_and_unlink_posix_shm(name: &str) -> Result<Vec<u8>, &'static str> {
    use std::ffi::CString;

    let norm = if name.starts_with('/') {
        name.to_string()
    } else {
        format!("/{name}")
    };
    let c_name = CString::new(norm).map_err(|_| "EINVAL:nul in shm name")?;
    let fd = unsafe { libc::shm_open(c_name.as_ptr(), libc::O_RDONLY, 0) };
    if fd < 0 {
        return Err("ENOENT:shm_open failed");
    }
    let mut stat: libc::stat = unsafe { std::mem::zeroed() };
    let fstat_ok = unsafe { libc::fstat(fd, &mut stat) } == 0;
    let size = if fstat_ok && stat.st_size > 0 {
        stat.st_size as usize
    } else {
        0
    };
    let result = if size == 0 {
        Ok(Vec::new())
    } else {
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                size,
                libc::PROT_READ,
                libc::MAP_SHARED,
                fd,
                0,
            )
        };
        if ptr == libc::MAP_FAILED {
            Err("EIO:mmap failed")
        } else {
            let slice = unsafe { std::slice::from_raw_parts(ptr as *const u8, size) };
            let bytes = slice.to_vec();
            unsafe {
                libc::munmap(ptr, size);
            }
            Ok(bytes)
        }
    };
    unsafe {
        libc::close(fd);
        libc::shm_unlink(c_name.as_ptr());
    }
    result
}

/// Decodes a Kitty image command into a device-native [`StoredKittyImage`].
fn decode_kitty_image(
    cmd: &KittyCommand,
    fb: &FramebufferDevice,
) -> Result<StoredKittyImage, &'static str> {
    let raw = load_medium_bytes(cmd)?;
    match cmd.format {
        32 => {
            if cmd.width == 0 || cmd.height == 0 {
                return Err("EINVAL:missing s/v for RGBA");
            }
            let (image, has_alpha) = fb.prepare_rgba_image(&raw, cmd.width, cmd.height);
            Ok(StoredKittyImage {
                image,
                rgba: if has_alpha { Some(raw) } else { None },
            })
        }
        24 => {
            if cmd.width == 0 || cmd.height == 0 {
                return Err("EINVAL:missing s/v for RGB");
            }
            let image = fb.prepare_rgb_image(&raw, cmd.width, cmd.height);
            Ok(StoredKittyImage { image, rgba: None })
        }
        100 => {
            let dyn_img = image::load_from_memory_with_format(&raw, image::ImageFormat::Png)
                .map_err(|_| "EINVAL:invalid PNG data")?;
            let rgba_img = dyn_img.to_rgba8();
            let (w, h) = rgba_img.dimensions();
            let raw_rgba = rgba_img.into_raw();
            let (image, has_alpha) = fb.prepare_rgba_image(&raw_rgba, w, h);
            Ok(StoredKittyImage {
                image,
                rgba: if has_alpha { Some(raw_rgba) } else { None },
            })
        }
        _ => Err("EINVAL:unsupported pixel format"),
    }
}

/// Active mouse and input protocol modes requested by the child application.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChildInputModes {
    /// `?1000h` normal mouse button reporting.
    pub mouse_click: bool,
    /// `?1002h` button-event drag reporting.
    pub mouse_drag: bool,
    /// `?1003h` any-event hover motion reporting.
    pub mouse_any_motion: bool,
    /// `?1006h` SGR cell mouse encoding.
    pub mouse_sgr: bool,
    /// `?1016h` SGR-Pixels pixel-coordinate mouse encoding.
    pub mouse_sgr_pixels: bool,
    /// `?2004h` bracketed paste mode.
    pub bracketed_paste: bool,
    /// `?2026h` synchronized output mode (defer `/dev/fb0` flushes until `?2026l`).
    pub synchronized_output: bool,
}

impl ChildInputModes {
    /// Returns `true` if any mouse reporting mode is enabled.
    pub fn wants_mouse(&self) -> bool {
        self.mouse_click || self.mouse_drag || self.mouse_any_motion
    }

    /// Updates mode flags from a DEC private mode sequence (`CSI ? <params> h/l`).
    pub fn apply_dec_private_mode(&mut self, params: &str, enable: bool) {
        for part in params.split(';') {
            match part {
                "1000" => self.mouse_click = enable,
                "1002" => self.mouse_drag = enable,
                "1003" => self.mouse_any_motion = enable,
                "1006" => self.mouse_sgr = enable,
                "1016" => self.mouse_sgr_pixels = enable,
                "2004" => self.bracketed_paste = enable,
                "2026" => self.synchronized_output = enable,
                _ => {}
            }
        }
    }
}

/// Encodes a Crossterm [`MouseEvent`] into SGR (`?1006h`) or SGR-Pixels (`?1016h`)
/// escape bytes for forwarding to the child PTY.
pub fn encode_child_mouse_event(
    ev: MouseEvent,
    modes: &ChildInputModes,
    pixel_pos: (u32, u32),
) -> Option<Vec<u8>> {
    if !modes.wants_mouse() {
        return None;
    }

    let mut mod_bits = 0u8;
    if ev.modifiers.contains(KeyModifiers::SHIFT) {
        mod_bits |= 4;
    }
    if ev.modifiers.contains(KeyModifiers::ALT) {
        mod_bits |= 8;
    }
    if ev.modifiers.contains(KeyModifiers::CONTROL) {
        mod_bits |= 16;
    }

    let (code, release) = match ev.kind {
        MouseEventKind::Down(MouseButton::Left) => (0u8, false),
        MouseEventKind::Down(MouseButton::Middle) => (1u8, false),
        MouseEventKind::Down(MouseButton::Right) => (2u8, false),
        MouseEventKind::Up(MouseButton::Left) => (0u8, true),
        MouseEventKind::Up(MouseButton::Middle) => (1u8, true),
        MouseEventKind::Up(MouseButton::Right) => (2u8, true),
        MouseEventKind::Drag(MouseButton::Left) if modes.mouse_drag || modes.mouse_any_motion => {
            (32u8, false)
        }
        MouseEventKind::Drag(MouseButton::Middle) if modes.mouse_drag || modes.mouse_any_motion => {
            (33u8, false)
        }
        MouseEventKind::Drag(MouseButton::Right) if modes.mouse_drag || modes.mouse_any_motion => {
            (34u8, false)
        }
        MouseEventKind::Moved if modes.mouse_any_motion => (35u8, false),
        MouseEventKind::ScrollUp => (64u8, false),
        MouseEventKind::ScrollDown => (65u8, false),
        MouseEventKind::ScrollLeft => (66u8, false),
        MouseEventKind::ScrollRight => (67u8, false),
        _ => return None,
    };

    let (x, y) = if modes.mouse_sgr_pixels {
        (pixel_pos.0.saturating_add(1), pixel_pos.1.saturating_add(1))
    } else {
        (ev.column as u32 + 1, ev.row as u32 + 1)
    };

    let cb = code | mod_bits;
    let suffix = if release { 'm' } else { 'M' };
    Some(format!("\x1b[<{cb};{x};{y}{suffix}").into_bytes())
}

/// Encodes a Crossterm [`KeyEvent`] into VT100/xterm bytes for the child PTY.
pub fn encode_child_key_event(key: KeyEvent, app_cursor: bool) -> Option<Vec<u8>> {
    match key.code {
        KeyCode::Enter => Some(vec![b'\r']),
        KeyCode::Esc => Some(vec![0x1b]),
        KeyCode::Backspace => Some(vec![0x7f]),
        KeyCode::Tab => Some(vec![b'\t']),
        KeyCode::BackTab => Some(b"\x1b[Z".to_vec()),
        KeyCode::Delete => Some(b"\x1b[3~".to_vec()),
        KeyCode::Insert => Some(b"\x1b[2~".to_vec()),
        KeyCode::Up => Some(if app_cursor { b"\x1bOA" } else { b"\x1b[A" }.to_vec()),
        KeyCode::Down => Some(if app_cursor { b"\x1bOB" } else { b"\x1b[B" }.to_vec()),
        KeyCode::Right => Some(if app_cursor { b"\x1bOC" } else { b"\x1b[C" }.to_vec()),
        KeyCode::Left => Some(if app_cursor { b"\x1bOD" } else { b"\x1b[D" }.to_vec()),
        KeyCode::Home => Some(if app_cursor { b"\x1bOH" } else { b"\x1b[H" }.to_vec()),
        KeyCode::End => Some(if app_cursor { b"\x1bOF" } else { b"\x1b[F" }.to_vec()),
        KeyCode::PageUp => Some(b"\x1b[5~".to_vec()),
        KeyCode::PageDown => Some(b"\x1b[6~".to_vec()),
        KeyCode::F(1) => Some(b"\x1bOP".to_vec()),
        KeyCode::F(2) => Some(b"\x1bOQ".to_vec()),
        KeyCode::F(3) => Some(b"\x1bOR".to_vec()),
        KeyCode::F(4) => Some(b"\x1bOS".to_vec()),
        KeyCode::F(n @ 5..=12) => {
            let code = match n {
                5 => 15,
                6 => 17,
                7 => 18,
                8 => 19,
                9 => 20,
                10 => 21,
                11 => 23,
                12 => 24,
                _ => return None,
            };
            Some(format!("\x1b[{code}~").into_bytes())
        }
        KeyCode::Char(c) => {
            if key.modifiers.contains(KeyModifiers::CONTROL) {
                let lower = c.to_ascii_lowercase();
                if lower.is_ascii_lowercase() {
                    return Some(vec![(lower as u8) - b'a' + 1]);
                }
                match c {
                    ' ' | '@' => Some(vec![0x00]),
                    '[' => Some(vec![0x1b]),
                    '\\' => Some(vec![0x1c]),
                    ']' => Some(vec![0x1d]),
                    '^' => Some(vec![0x1e]),
                    '_' => Some(vec![0x1f]),
                    _ => None,
                }
            } else if key.modifiers.contains(KeyModifiers::ALT) {
                let mut out = vec![0x1b];
                let mut b = [0u8; 4];
                out.extend_from_slice(c.encode_utf8(&mut b).as_bytes());
                Some(out)
            } else {
                let mut b = [0u8; 4];
                Some(c.encode_utf8(&mut b).as_bytes().to_vec())
            }
        }
        _ => None,
    }
}

/// Terminal geometry snapshot used when answering `CSI 14t`/`16t`/`18t` queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConsoleMetrics {
    pub cols: u16,
    pub rows: u16,
    pub width_px: u32,
    pub height_px: u32,
    pub cell_w: u32,
    pub cell_h: u32,
}

/// Stateful stream splitter that separates Kitty APC sequences (`\x1b_G...\x1b\\`),
/// answers terminal queries (`DA1`, `DA2`, `DSR`, `CSI 14t/16t/18t`, `CSI ?u`,
/// `OSC 10/11`), tracks DEC private mouse modes, and forwards clean VT100 bytes.
#[derive(Debug, Default)]
pub struct KittyStreamProcessor {
    tail: Vec<u8>,
    in_apc: bool,
    apc_buf: Vec<u8>,
    apc_esc: bool,
}

/// Events produced by feeding raw PTY output bytes into [`KittyStreamProcessor`].
#[derive(Debug, PartialEq, Eq)]
pub enum StreamItem {
    /// Clean VT100 bytes to feed into `vt100::Parser`.
    VtBytes(Vec<u8>),
    /// A complete Kitty Graphics APC command body (bytes after `\x1b_G` and before `\x1b\\`).
    KittyApc(Vec<u8>),
    /// Reply bytes that must be written back to the child PTY.
    Reply(Vec<u8>),
}

impl KittyStreamProcessor {
    /// Creates a new stream processor.
    pub fn new() -> Self {
        Self::default()
    }

    /// Processes a chunk of raw PTY bytes, updating `modes` and returning ordered
    /// [`StreamItem`]s to handle against `vt100::Parser`, [`KittyImageStore`], and PTY stdin.
    pub fn process(
        &mut self,
        bytes: &[u8],
        metrics: ConsoleMetrics,
        cursor_pos: impl Fn(&[u8]) -> (u16, u16),
        modes: &mut ChildInputModes,
    ) -> Vec<StreamItem> {
        let mut data = if self.tail.is_empty() {
            bytes.to_vec()
        } else {
            let mut combined = std::mem::take(&mut self.tail);
            combined.extend_from_slice(bytes);
            combined
        };

        let mut items = Vec::new();
        let mut vt_chunk = Vec::new();
        let mut i = 0;

        while i < data.len() {
            if self.in_apc {
                let b = data[i];
                i += 1;
                if self.apc_esc {
                    if b == b'\\' {
                        let body = std::mem::take(&mut self.apc_buf);
                        self.in_apc = false;
                        self.apc_esc = false;
                        if let Some(rest) = body.strip_prefix(b"G") {
                            if !vt_chunk.is_empty() {
                                items.push(StreamItem::VtBytes(std::mem::take(&mut vt_chunk)));
                            }
                            items.push(StreamItem::KittyApc(rest.to_vec()));
                        }
                    } else {
                        self.apc_buf.push(0x1b);
                        self.apc_buf.push(b);
                        self.apc_esc = false;
                    }
                } else if b == 0x1b {
                    self.apc_esc = true;
                } else {
                    self.apc_buf.push(b);
                }
                continue;
            }

            if data[i] == 0x1b {
                if i + 1 >= data.len() {
                    self.tail.extend_from_slice(&data[i..]);
                    break;
                }
                if data[i + 1] == b'_' {
                    // Start of APC sequence (`\x1b_ ... \x1b\\`)
                    self.in_apc = true;
                    self.apc_esc = false;
                    self.apc_buf.clear();
                    i += 2;
                    continue;
                }
                if data[i + 1] == b'[' {
                    // Check CSI queries & DEC private modes
                    match parse_csi(&data[i..]) {
                        CsiParse::Incomplete => {
                            self.tail.extend_from_slice(&data[i..]);
                            break;
                        }
                        CsiParse::Complete {
                            len,
                            params,
                            final_byte,
                        } => {
                            let handled_reply = match (params.as_str(), final_byte) {
                                ("6", b'n') => {
                                    let (r, c) = cursor_pos(&vt_chunk);
                                    Some(format!("\x1b[{};{}R", r + 1, c + 1).into_bytes())
                                }
                                ("?6", b'n') => {
                                    let (r, c) = cursor_pos(&vt_chunk);
                                    Some(format!("\x1b[?{};{}R", r + 1, c + 1).into_bytes())
                                }
                                ("5", b'n') => Some(b"\x1b[0n".to_vec()),
                                ("" | "0", b'c') => Some(b"\x1b[?62;22c".to_vec()),
                                (">" | ">0", b'c') => Some(b"\x1b[>0;276;0c".to_vec()),
                                ("14", b't') => Some(
                                    format!("\x1b[4;{};{}t", metrics.height_px, metrics.width_px)
                                        .into_bytes(),
                                ),
                                ("16", b't') => Some(
                                    format!("\x1b[6;{};{}t", metrics.cell_h, metrics.cell_w)
                                        .into_bytes(),
                                ),
                                ("18", b't') => Some(
                                    format!("\x1b[8;{};{}t", metrics.rows, metrics.cols)
                                        .into_bytes(),
                                ),
                                ("?", b'u') => Some(b"\x1b[?0u".to_vec()),
                                _ => None,
                            };

                            if let Some(reply) = handled_reply {
                                if !vt_chunk.is_empty() {
                                    items.push(StreamItem::VtBytes(std::mem::take(&mut vt_chunk)));
                                }
                                items.push(StreamItem::Reply(reply));
                                i += len;
                                continue;
                            }

                            if let Some(priv_params) = params.strip_prefix('?') {
                                if final_byte == b'h' {
                                    modes.apply_dec_private_mode(priv_params, true);
                                } else if final_byte == b'l' {
                                    modes.apply_dec_private_mode(priv_params, false);
                                }
                            }

                            vt_chunk.extend_from_slice(&data[i..i + len]);
                            i += len;
                            continue;
                        }
                        CsiParse::NotCsi => {}
                    }
                } else if data[i + 1] == b']' {
                    // Check OSC 10 / 11 color queries
                    match match_osc_color_query(&data[i..]) {
                        OscMatch::Incomplete => {
                            self.tail.extend_from_slice(&data[i..]);
                            break;
                        }
                        OscMatch::Complete { len, reply } => {
                            if !vt_chunk.is_empty() {
                                items.push(StreamItem::VtBytes(std::mem::take(&mut vt_chunk)));
                            }
                            items.push(StreamItem::Reply(reply));
                            i += len;
                            continue;
                        }
                        OscMatch::NoMatch => {}
                    }
                }
            }

            vt_chunk.push(data[i]);
            i += 1;
        }

        if !vt_chunk.is_empty() {
            items.push(StreamItem::VtBytes(vt_chunk));
        }
        data.clear();
        items
    }
}

enum CsiParse {
    Incomplete,
    Complete {
        len: usize,
        params: String,
        final_byte: u8,
    },
    NotCsi,
}

fn parse_csi(slice: &[u8]) -> CsiParse {
    if slice.len() < 2 || slice[0] != 0x1b || slice[1] != b'[' {
        return CsiParse::NotCsi;
    }
    let mut j = 2;
    while j < slice.len() {
        let b = slice[j];
        if (0x40..=0x7e).contains(&b) {
            let params = String::from_utf8_lossy(&slice[2..j]).into_owned();
            return CsiParse::Complete {
                len: j + 1,
                params,
                final_byte: b,
            };
        }
        if j - 2 > 64 {
            return CsiParse::NotCsi;
        }
        j += 1;
    }
    CsiParse::Incomplete
}

enum OscMatch {
    Incomplete,
    Complete { len: usize, reply: Vec<u8> },
    NoMatch,
}

fn match_osc_color_query(slice: &[u8]) -> OscMatch {
    const OSC_QUERIES: &[(&[u8], &[u8])] = &[
        (b"\x1b]10;?\x07", b"\x1b]10;rgb:ffff/ffff/ffff\x07"),
        (b"\x1b]10;?\x1b\\", b"\x1b]10;rgb:ffff/ffff/ffff\x1b\\"),
        (b"\x1b]11;?\x07", b"\x1b]11;rgb:0000/0000/0000\x07"),
        (b"\x1b]11;?\x1b\\", b"\x1b]11;rgb:0000/0000/0000\x1b\\"),
    ];
    for &(seq, reply) in OSC_QUERIES {
        if slice.starts_with(seq) {
            return OscMatch::Complete {
                len: seq.len(),
                reply: reply.to_vec(),
            };
        }
    }
    for &(seq, _) in OSC_QUERIES {
        if seq.starts_with(slice) {
            return OscMatch::Incomplete;
        }
    }
    OscMatch::NoMatch
}

/// Runs `command` (either via `/bin/bash -c` when `args` is `None`, or directly
/// with `args` when `Some`) inside the `/dev/fb0` Kitty Graphics terminal engine
/// using an already-open [`FramebufferDevice`].
pub fn run_kitty_fb_console_with_fb(
    command: &str,
    args: Option<&[String]>,
    fb: &mut FramebufferDevice,
    default_bg: Color,
) -> io::Result<i32> {
    #[cfg(target_os = "linux")]
    {
        run_linux_kitty_fb_loop(command, args, fb, default_bg)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (fb, default_bg);
        run_passthrough_command(command, args)
    }
}

/// Standalone entry point for `bm-kitty`: uses the `/dev/fb0` Kitty Graphics
/// engine on bare Linux TTYs, or transparently passes through to the native
/// terminal when already in Kitty/Ghostty/WezTerm or on non-Linux platforms.
pub fn run_kitty_fb_console(
    command: &str,
    args: Option<&[String]>,
    opts: &KittyConsoleOptions,
) -> io::Result<i32> {
    #[cfg(target_os = "linux")]
    {
        if should_use_fb_kitty_console(true) {
            if let Some(mut fb) = FramebufferDevice::open() {
                if let Some(ref font) = opts.fb_font {
                    fb.set_font(Some(font));
                }
                let _mouse_guard = crate::tty_mouse::TtyMouseGuard::start();
                crate::tty_mouse::set_framebuffer_active(true);
                let _ = crossterm::terminal::enable_raw_mode();
                let res = run_linux_kitty_fb_loop(command, args, &mut fb, opts.default_bg);
                let _ = crossterm::terminal::disable_raw_mode();
                crate::tty_mouse::set_framebuffer_active(false);
                return res;
            }
        }
    }
    let _ = opts;
    run_passthrough_command(command, args)
}

fn run_passthrough_command(command: &str, args: Option<&[String]>) -> io::Result<i32> {
    let status = if let Some(arg_list) = args {
        Command::new(command).args(arg_list).status()?
    } else {
        #[cfg(unix)]
        {
            Command::new("/bin/bash").arg("-c").arg(command).status()?
        }
        #[cfg(not(unix))]
        {
            Command::new("cmd").args(["/C", command]).status()?
        }
    };
    Ok(status.code().unwrap_or(0))
}

#[cfg(target_os = "linux")]
fn run_linux_kitty_fb_loop(
    command: &str,
    args: Option<&[String]>,
    fb: &mut FramebufferDevice,
    default_bg: Color,
) -> io::Result<i32> {
    use std::io::{Read, Write};
    use std::sync::mpsc;
    use std::thread;
    use std::time::{Duration, Instant};

    use crossterm::event::Event;
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::Modifier;

    let (cols, rows) = crossterm::terminal::size()
        .ok()
        .filter(|&(c, r)| c >= 20 && r >= 4)
        .unwrap_or_else(|| {
            (
                (fb.width / 8).clamp(20, 320) as u16,
                (fb.height / 16).clamp(4, 160) as u16,
            )
        });
    let cell_w = (fb.width / (cols as u32).max(1)).max(1);
    let cell_h = (fb.height / (rows as u32).max(1)).max(1);
    let metrics = ConsoleMetrics {
        cols,
        rows,
        width_px: fb.width,
        height_px: fb.height,
        cell_w,
        cell_h,
    };

    let (mut child, master_file) = spawn_kitty_pty(command, args, metrics)?;
    let mut pty_writer = master_file.try_clone()?;

    enum PtyMsg {
        Bytes(Vec<u8>),
        Exited(i32),
    }

    let (tx, rx) = mpsc::channel::<PtyMsg>();
    let reader_tx = tx.clone();
    thread::spawn(move || {
        let mut reader = master_file;
        let mut buf = [0u8; 65536];
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if reader_tx.send(PtyMsg::Bytes(buf[..n].to_vec())).is_err() {
                        break;
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(0);
        let _ = reader_tx.send(PtyMsg::Exited(code));
    });

    let nz_rows = std::num::NonZeroU16::new(rows).unwrap_or(std::num::NonZeroU16::MIN);
    let nz_cols = std::num::NonZeroU16::new(cols).unwrap_or(std::num::NonZeroU16::MIN);
    let mut parser = vt100::Parser::new(nz_rows, nz_cols, 0);
    let mut stream = KittyStreamProcessor::new();
    let mut store = KittyImageStore::new();
    let mut modes = ChildInputModes::default();
    let mut sync_started: Option<Instant> = None;
    let mut need_redraw = true;
    let mut exit_code: Option<i32> = None;
    const SYNC_OUTPUT_TIMEOUT: Duration = Duration::from_millis(250);

    fb.clear(0, 0, 0);

    while exit_code.is_none() {
        // 1. Drain all pending PTY output chunks
        while let Ok(msg) = rx.try_recv() {
            match msg {
                PtyMsg::Bytes(bytes) => {
                    let cur = parser.screen().cursor_position();
                    let items = stream.process(&bytes, metrics, |_| cur, &mut modes);
                    if modes.synchronized_output {
                        sync_started.get_or_insert_with(Instant::now);
                    } else {
                        sync_started = None;
                    }
                    for item in items {
                        match item {
                            StreamItem::VtBytes(vt) => {
                                parser.process(&vt);
                                need_redraw = true;
                            }
                            StreamItem::KittyApc(body) => {
                                let cmd = parse_kitty_apc(&body);
                                let cur_now = parser.screen().cursor_position();
                                let (reply, changed) = store.handle_command(
                                    cmd,
                                    cur_now,
                                    (metrics.cell_w, metrics.cell_h),
                                    fb,
                                );
                                if let Some(r) = reply {
                                    let _ = pty_writer.write_all(&r);
                                    let _ = pty_writer.flush();
                                }
                                if changed {
                                    need_redraw = true;
                                }
                            }
                            StreamItem::Reply(r) => {
                                let _ = pty_writer.write_all(&r);
                                let _ = pty_writer.flush();
                            }
                        }
                    }
                }
                PtyMsg::Exited(code) => {
                    exit_code = Some(code);
                    break;
                }
            }
        }

        if exit_code.is_some() {
            break;
        }

        // Safety valve: if a child sends `?2026h` and never sends `?2026l`,
        // release synchronized output after SYNC_OUTPUT_TIMEOUT so the screen
        // cannot stay frozen indefinitely.
        if modes.synchronized_output
            && sync_started.is_some_and(|t| t.elapsed() >= SYNC_OUTPUT_TIMEOUT)
        {
            modes.synchronized_output = false;
            sync_started = None;
        }

        // 2. Render composite frame to /dev/fb0 if dirty (deferred during `?2026h`
        //    synchronized output so delete + retransmit swaps atomically with no flash).
        if need_redraw && !modes.synchronized_output {
            let area = Rect::new(0, 0, cols, rows);
            let mut buf = Buffer::empty(area);
            let screen = parser.screen();
            for r in 0..rows {
                for c in 0..cols {
                    if let Some(cell) = screen.cell(r, c) {
                        let dst = &mut buf[(c, r)];
                        let txt = cell.contents();
                        if !txt.is_empty() {
                            dst.set_symbol(txt);
                        }
                        if let Some(fg) = vt100_color_to_ratatui(cell.fgcolor()) {
                            dst.set_fg(fg);
                        }
                        if let Some(bg) = vt100_color_to_ratatui(cell.bgcolor()) {
                            dst.set_bg(bg);
                        }
                        let mut mods = Modifier::empty();
                        if cell.bold() {
                            mods |= Modifier::BOLD;
                        }
                        if cell.italic() {
                            mods |= Modifier::ITALIC;
                        }
                        if cell.underline() {
                            mods |= Modifier::UNDERLINED;
                        }
                        if cell.inverse() {
                            mods |= Modifier::REVERSED;
                        }
                        if !mods.is_empty() {
                            dst.set_style(ratatui::style::Style::default().add_modifier(mods));
                        }
                    }
                }
            }
            let overlays = store.build_overlays();
            fb.render_kitty_frame(&buf, default_bg, &overlays);
            need_redraw = false;
        }

        // 3. Poll keyboard + evdev mouse events (tight 1ms slice while draining a
        //    synchronized frame so multi-chunk Kitty images flush immediately).
        let poll_slice = if modes.synchronized_output {
            Duration::from_millis(1)
        } else {
            Duration::from_millis(8)
        };
        if crate::tty_mouse::poll_event(poll_slice)? {
            for _ in 0..16 {
                let ev = crate::tty_mouse::read_event()?;
                match ev {
                    Event::Key(key) => {
                        if let Some(seq) =
                            encode_child_key_event(key, parser.screen().application_cursor())
                        {
                            let _ = pty_writer.write_all(&seq);
                            let _ = pty_writer.flush();
                        }
                    }
                    Event::Paste(text) => {
                        if modes.bracketed_paste {
                            let _ = pty_writer.write_all(b"\x1b[200~");
                            let _ = pty_writer.write_all(text.as_bytes());
                            let _ = pty_writer.write_all(b"\x1b[201~");
                        } else {
                            let _ = pty_writer.write_all(text.as_bytes());
                        }
                        let _ = pty_writer.flush();
                    }
                    Event::Mouse(m) => {
                        need_redraw = true;
                        let pixel_pos =
                            if let Some((nx, ny)) = crate::tty_mouse::cursor_normalized() {
                                (
                                    ((nx as u32) * fb.width.saturating_sub(1)) / 65535,
                                    ((ny as u32) * fb.height.saturating_sub(1)) / 65535,
                                )
                            } else {
                                (
                                    (m.column as u32).saturating_mul(metrics.cell_w),
                                    (m.row as u32).saturating_mul(metrics.cell_h),
                                )
                            };
                        if let Some(seq) = encode_child_mouse_event(m, &modes, pixel_pos) {
                            let _ = pty_writer.write_all(&seq);
                            let _ = pty_writer.flush();
                        }
                    }
                    _ => {}
                }
                if !crate::tty_mouse::poll_event(Duration::ZERO)? {
                    break;
                }
            }
        }
    }

    Ok(exit_code.unwrap_or(0))
}

#[cfg(target_os = "linux")]
fn vt100_color_to_ratatui(c: vt100::Color) -> Option<Color> {
    match c {
        vt100::Color::Default => None,
        vt100::Color::Idx(i) => Some(Color::Indexed(i)),
        vt100::Color::Rgb(r, g, b) => Some(Color::Rgb(r, g, b)),
    }
}

#[cfg(target_os = "linux")]
fn spawn_kitty_pty(
    command: &str,
    args: Option<&[String]>,
    metrics: ConsoleMetrics,
) -> io::Result<(std::process::Child, std::fs::File)> {
    use std::ffi::{CStr, CString};
    use std::os::unix::io::FromRawFd;
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;

    let master_fd = unsafe { libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY) };
    if master_fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let master_file = unsafe { std::fs::File::from_raw_fd(master_fd) };

    if unsafe { libc::grantpt(master_fd) } != 0 {
        return Err(io::Error::last_os_error());
    }
    if unsafe { libc::unlockpt(master_fd) } != 0 {
        return Err(io::Error::last_os_error());
    }

    let slave_path_ptr = unsafe { libc::ptsname(master_fd) };
    if slave_path_ptr.is_null() {
        return Err(io::Error::last_os_error());
    }
    let slave_path = unsafe { CStr::from_ptr(slave_path_ptr) }.to_owned();
    let slave_cstr = CString::new(slave_path.as_bytes())
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;

    let ws = libc::winsize {
        ws_row: metrics.rows.max(4),
        ws_col: metrics.cols.max(20),
        ws_xpixel: metrics.width_px.min(u16::MAX as u32) as u16,
        ws_ypixel: metrics.height_px.min(u16::MAX as u32) as u16,
    };
    let _ = unsafe { libc::ioctl(master_fd, libc::TIOCSWINSZ as _, &ws) };

    let slave_fd = unsafe { libc::open(slave_cstr.as_ptr(), libc::O_RDWR | libc::O_NOCTTY) };
    if slave_fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let slave_stdin = unsafe { std::fs::File::from_raw_fd(slave_fd) };
    let slave_stdout = slave_stdin.try_clone()?;
    let slave_stderr = slave_stdin.try_clone()?;

    let mut cmd = if let Some(arg_list) = args {
        let mut c = Command::new(command);
        c.args(arg_list);
        c
    } else {
        let mut c = Command::new("/bin/bash");
        c.arg("-c").arg(command);
        c
    };

    cmd.env("TERM", resolve_pty_term())
        .env("COLORTERM", "truecolor")
        .env("TERM_PROGRAM", "bm-kitty")
        .stdin(Stdio::from(slave_stdin))
        .stdout(Stdio::from(slave_stdout))
        .stderr(Stdio::from(slave_stderr));

    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            let _ = libc::ioctl(0, libc::TIOCSCTTY as _, 0);
            Ok(())
        });
    }

    let child = cmd.spawn()?;
    Ok((child, master_file))
}

/// Checks whether a terminfo entry named `term` exists in any of `dirs`
/// (supporting both standard single-char `<c>/<term>` and hex `<xx>/<term>` layouts).
#[cfg(any(target_os = "linux", test))]
fn terminfo_exists_in_dirs(term: &str, dirs: &[std::path::PathBuf]) -> bool {
    let Some(first) = term.as_bytes().first().copied() else {
        return false;
    };
    let sub_char = (first as char).to_string();
    let sub_hex = format!("{first:02x}");
    dirs.iter().any(|dir| {
        dir.join(&sub_char).join(term).is_file() || dir.join(&sub_hex).join(term).is_file()
    })
}

/// Resolves the best `$TERM` value for a `bm-kitty` child PTY from `dirs`:
/// prefers `xterm-kitty` when installed, falling back to `xterm-256color`
/// (shipped in `ncurses-base` on bare Linux consoles), then `xterm`.
#[cfg(any(target_os = "linux", test))]
fn resolve_pty_term_in_dirs(dirs: &[std::path::PathBuf]) -> &'static str {
    for candidate in ["xterm-kitty", "xterm-256color", "xterm"] {
        if terminfo_exists_in_dirs(candidate, dirs) {
            return candidate;
        }
    }
    "xterm"
}

/// Resolves the `$TERM` value for a `bm-kitty` child PTY against standard
/// system and user terminfo search paths so `ncurses`/`tput`/`clear` never
/// fail with `'xterm-kitty': unknown terminal type` on bare Linux TTYs
/// without `kitty-terminfo` installed.
#[cfg(target_os = "linux")]
fn resolve_pty_term() -> &'static str {
    let mut dirs = Vec::new();
    if let Some(ti) = std::env::var_os("TERMINFO") {
        if !ti.is_empty() {
            dirs.push(std::path::PathBuf::from(ti));
        }
    }
    if let Some(ti_dirs) = std::env::var_os("TERMINFO_DIRS") {
        for part in std::env::split_paths(&ti_dirs) {
            if !part.as_os_str().is_empty() {
                dirs.push(part);
            }
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        if !home.is_empty() {
            dirs.push(std::path::PathBuf::from(home).join(".terminfo"));
        }
    }
    for sys in [
        "/etc/terminfo",
        "/lib/terminfo",
        "/usr/share/terminfo",
        "/usr/local/share/terminfo",
    ] {
        dirs.push(std::path::PathBuf::from(sys));
    }
    resolve_pty_term_in_dirs(&dirs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_base64_decode_standard() {
        assert_eq!(base64_decode(b"AAAA").unwrap(), vec![0, 0, 0]);
        assert_eq!(base64_decode(b"aGVsbG8=").unwrap(), b"hello");
        assert_eq!(base64_decode(b"aGk=\n").unwrap(), b"hi");
        assert!(base64_decode(b"!!!").is_err());
    }

    #[test]
    fn test_parse_kitty_apc_probe_and_transmit() {
        let probe = parse_kitty_apc(b"i=4207,a=q,t=d,f=24,s=1,v=1;AAAA");
        assert_eq!(probe.image_id, 4207);
        assert_eq!(probe.action, Some('q'));
        assert_eq!(probe.medium, 'd');
        assert_eq!(probe.format, 24);
        assert_eq!(probe.width, 1);
        assert_eq!(probe.height, 1);
        assert_eq!(probe.payload, b"AAAA");

        let place =
            parse_kitty_apc(b"a=T,f=32,s=100,v=50,t=s,i=7,p=1,C=1,z=2,X=4,Y=6,q=2;L3NobQ==");
        assert_eq!(place.action, Some('T'));
        assert_eq!(place.format, 32);
        assert_eq!(place.medium, 's');
        assert_eq!(place.image_id, 7);
        assert_eq!(place.placement_id, 1);
        assert!(place.no_cursor_move);
        assert_eq!(place.z_index, 2);
        assert_eq!(place.cell_x_offset, 4);
        assert_eq!(place.cell_y_offset, 6);
        assert_eq!(place.quiet, 2);
    }

    #[test]
    fn test_stream_processor_splits_apc_and_answers_queries() {
        let mut proc = KittyStreamProcessor::new();
        let mut modes = ChildInputModes::default();
        let metrics = ConsoleMetrics {
            cols: 120,
            rows: 40,
            width_px: 1920,
            height_px: 1080,
            cell_w: 16,
            cell_h: 27,
        };

        // Split the terminal-browser startup probe across two chunks
        let part1 = b"\x1b[?1003h\x1b[?1016h\x1b_Gi=4207,a=q,";
        let part2 = b"t=d,f=24,s=1,v=1;AAAA\x1b\\\x1b[c\x1b[16t";

        let items1 = proc.process(part1, metrics, |_| (0, 0), &mut modes);
        let items2 = proc.process(part2, metrics, |_| (0, 0), &mut modes);

        assert!(modes.mouse_any_motion);
        assert!(modes.mouse_sgr_pixels);

        let all: Vec<StreamItem> = items1.into_iter().chain(items2).collect();
        assert!(all.contains(&StreamItem::KittyApc(
            b"i=4207,a=q,t=d,f=24,s=1,v=1;AAAA".to_vec()
        )));
        assert!(all.contains(&StreamItem::Reply(b"\x1b[?62;22c".to_vec())));
        assert!(all.contains(&StreamItem::Reply(b"\x1b[6;27;16t".to_vec())));
    }

    #[test]
    fn test_sgr_pixels_mouse_encoding() {
        let modes = ChildInputModes {
            mouse_any_motion: true,
            mouse_sgr: true,
            mouse_sgr_pixels: true,
            ..ChildInputModes::default()
        };
        let click = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 10,
            row: 5,
            modifiers: KeyModifiers::NONE,
        };
        assert_eq!(
            encode_child_mouse_event(click, &modes, (320, 180)),
            Some(b"\x1b[<0;321;181M".to_vec())
        );

        let wheel = MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: 10,
            row: 5,
            modifiers: KeyModifiers::NONE,
        };
        assert_eq!(
            encode_child_mouse_event(wheel, &modes, (320, 180)),
            Some(b"\x1b[<65;321;181M".to_vec())
        );
    }

    #[test]
    fn test_format_kitty_reply_respects_quiet() {
        assert_eq!(
            format_kitty_reply(4207, 0, "OK", 0),
            Some(b"\x1b_Gi=4207;OK\x1b\\".to_vec())
        );
        assert_eq!(format_kitty_reply(4207, 0, "OK", 1), None);
        assert_eq!(
            format_kitty_reply(4207, 0, "ENOENT:missing", 1),
            Some(b"\x1b_Gi=4207;ENOENT:missing\x1b\\".to_vec())
        );
        assert_eq!(format_kitty_reply(4207, 0, "ENOENT:missing", 2), None);
    }

    #[test]
    fn test_resolve_pty_term_in_dirs_fallback_chain() {
        let base = std::env::temp_dir().join(format!(
            "bm_kitty_terminfo_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let x_dir = base.join("x");
        std::fs::create_dir_all(&x_dir).expect("create temp terminfo dir");

        // 1. Empty terminfo dir -> falls back to "xterm"
        assert_eq!(
            resolve_pty_term_in_dirs(std::slice::from_ref(&base)),
            "xterm"
        );

        // 2. Only xterm-256color present (bare Debian ncurses-base) -> "xterm-256color"
        std::fs::write(x_dir.join("xterm-256color"), b"stub").expect("write xterm-256color");
        assert_eq!(
            resolve_pty_term_in_dirs(std::slice::from_ref(&base)),
            "xterm-256color"
        );

        // 3. xterm-kitty installed -> prefers "xterm-kitty"
        std::fs::write(x_dir.join("xterm-kitty"), b"stub").expect("write xterm-kitty");
        assert_eq!(
            resolve_pty_term_in_dirs(std::slice::from_ref(&base)),
            "xterm-kitty"
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn test_synchronized_output_mode_2026_toggles_across_chunks() {
        let mut proc = KittyStreamProcessor::new();
        let mut modes = ChildInputModes::default();
        let metrics = ConsoleMetrics {
            cols: 80,
            rows: 24,
            width_px: 640,
            height_px: 384,
            cell_w: 8,
            cell_h: 16,
        };

        assert!(!modes.synchronized_output);

        // Chunk 1: begin synchronized output + delete old image + first image chunk
        let chunk1 = b"\x1b[?2026h\x1b[HHeader\x1b_Ga=d,d=A,q=2\x1b\\\x1b_Ga=T,m=1;AAAA\x1b\\";
        let _ = proc.process(chunk1, metrics, |_| (0, 0), &mut modes);
        assert!(
            modes.synchronized_output,
            "synchronized_output must stay active between ?2026h and ?2026l"
        );

        // Chunk 2: final image chunk + end synchronized output
        let chunk2 = b"\x1b_Gm=0;BBBB\x1b\\\x1b[?2026l";
        let _ = proc.process(chunk2, metrics, |_| (0, 0), &mut modes);
        assert!(
            !modes.synchronized_output,
            "synchronized_output must clear once ?2026l arrives"
        );
    }
}

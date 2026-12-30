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

use bashmenu_core::{normalize_key_spec, ShortcutEntry, ShortcutsConfig};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};

#[cfg(target_os = "linux")]
use crate::framebuffer::{is_framebuffer_available, is_linux_console};
use crate::framebuffer::{FbKittyOverlay, FramebufferDevice, PreconvertedFbImage};
#[cfg(target_os = "linux")]
use crate::kitty_graphics::supports_kitty_graphics;
use crate::shortcuts_overlay::{key_event_to_token, ShortcutDispatchResult, ShortcutDispatcher};

/// Default scrollback history capacity (in lines) for standalone `bm-kitty`.
pub const DEFAULT_SCROLLBACK_LINES: usize = 2000;

/// Configuration options for launching [`run_kitty_fb_console`].
#[derive(Debug, Clone)]
pub struct KittyConsoleOptions {
    /// Optional Nerd Font / TrueType font specification (from `bashmenu.yml`).
    pub fb_font: Option<String>,
    /// Default terminal background color.
    pub default_bg: Color,
    /// Number of normal-screen scrollback history lines to retain (`0` disables scrollback).
    pub scrollback_lines: usize,
    /// Optional global `shortcuts.yml` configuration for leader-key interception
    /// (with double-tap passthrough).
    pub shortcuts: Option<ShortcutsConfig>,
}

impl Default for KittyConsoleOptions {
    fn default() -> Self {
        Self {
            fb_font: None,
            default_bg: Color::Black,
            scrollback_lines: DEFAULT_SCROLLBACK_LINES,
            shortcuts: None,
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
    /// Total normal-screen scroll row count when this placement was created
    /// (used to scroll inline normal-screen images in lockstep with text).
    pub origin_scroll_row: usize,
}

/// In-memory store for Kitty Graphics Protocol images, placements, and chunked transfers.
///
/// Maintains separate placement lists for the normal shell screen (`placements`)
/// and the alternate screen (`alt_placements`) so full-screen apps never clobber
/// inline shell images and clear cleanly on exit.
#[derive(Debug, Default)]
pub struct KittyImageStore {
    pub images: HashMap<u32, StoredKittyImage>,
    /// Normal-screen placements (scroll with normal shell output).
    pub placements: Vec<KittyPlacement>,
    /// Alternate-screen placements (isolated from normal screen, cleared on alt-screen exit).
    pub alt_placements: Vec<KittyPlacement>,
    active_alt_screen: bool,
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
            alt_placements: Vec::new(),
            active_alt_screen: false,
            pending_chunk: None,
            next_auto_id: 1_000_000,
            next_seq: 1,
        }
    }

    /// Returns `true` if the store is currently targeting the alternate screen.
    pub fn is_alternate_screen(&self) -> bool {
        self.active_alt_screen
    }

    /// Switches between normal-screen and alternate-screen placement layers.
    ///
    /// Exiting the alternate screen clears all alternate-screen placements (and
    /// frees any image data no longer referenced by the normal screen) while
    /// preserving normal-screen placements intact. Returns `true` if visible
    /// placements changed.
    pub fn set_alternate_screen(&mut self, alt: bool) -> bool {
        if self.active_alt_screen == alt {
            return false;
        }
        let had_visible = if self.active_alt_screen {
            !self.alt_placements.is_empty()
        } else {
            !self.placements.is_empty()
        };
        self.active_alt_screen = alt;
        if !alt {
            self.alt_placements.clear();
            self.prune_unreferenced_images();
        }
        let now_visible = if self.active_alt_screen {
            !self.alt_placements.is_empty()
        } else {
            !self.placements.is_empty()
        };
        had_visible || now_visible
    }

    /// Evicts normal-screen placements whose bottom pixel edge has scrolled
    /// completely past `min_retained_scroll_row` (the top of scrollback history).
    pub fn evict_scrolled_normal_placements(
        &mut self,
        min_retained_scroll_row: usize,
        cell_h: u32,
    ) {
        if self.placements.is_empty() {
            return;
        }
        let ch = cell_h.max(1) as i64;
        let cutoff_px = (min_retained_scroll_row as i64).saturating_mul(ch);
        let before = self.placements.len();
        self.placements.retain(|pl| {
            let bottom_px = (pl.origin_scroll_row as i64)
                .saturating_mul(ch)
                .saturating_add(pl.dst_y as i64)
                .saturating_add(pl.draw_h as i64);
            bottom_px > cutoff_px
        });
        if self.placements.len() != before {
            self.prune_unreferenced_images();
        }
    }

    fn prune_unreferenced_images(&mut self) {
        self.images.retain(|id, _| {
            self.placements.iter().any(|p| p.image_id == *id)
                || self.alt_placements.iter().any(|p| p.image_id == *id)
        });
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

    /// Processes a single parsed [`KittyCommand`] at normal scroll row `0`.
    pub fn handle_command(
        &mut self,
        cmd: KittyCommand,
        cursor: (u16, u16),
        cell_size: (u32, u32),
        fb: &FramebufferDevice,
    ) -> (Option<Vec<u8>>, bool) {
        self.handle_command_at_scroll(cmd, cursor, cell_size, fb, 0)
    }

    /// Processes a single parsed [`KittyCommand`], recording `origin_scroll_row`
    /// on normal-screen placements so they scroll in lockstep with shell output.
    pub fn handle_command_at_scroll(
        &mut self,
        cmd: KittyCommand,
        cursor: (u16, u16),
        cell_size: (u32, u32),
        fb: &FramebufferDevice,
        origin_scroll_row: usize,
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
                let changed = self.place_image(&effective, cursor, cell_size, origin_scroll_row);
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
                            changed =
                                self.place_image(&placed_cmd, cursor, cell_size, origin_scroll_row);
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
        origin_scroll_row: usize,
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

        let seq = self.next_seq;
        self.next_seq += 1;
        let target = if self.active_alt_screen {
            &mut self.alt_placements
        } else {
            &mut self.placements
        };
        // Replace any existing placement with the same (image_id, placement_id) when p > 0
        if cmd.placement_id > 0 {
            target
                .retain(|pl| !(pl.image_id == cmd.image_id && pl.placement_id == cmd.placement_id));
        }
        target.push(KittyPlacement {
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
            origin_scroll_row: if self.active_alt_screen {
                0
            } else {
                origin_scroll_row
            },
        });
        true
    }

    fn handle_delete(
        &mut self,
        cmd: &KittyCommand,
        cursor: (u16, u16),
        cell_size: (u32, u32),
    ) -> bool {
        let free_data = cmd.delete_action.is_ascii_uppercase();
        let active_alt = self.active_alt_screen;
        let target = if active_alt {
            &mut self.alt_placements
        } else {
            &mut self.placements
        };
        let before = target.len();
        match cmd.delete_action.to_ascii_lowercase() {
            'a' => {
                target.clear();
            }
            'i' => {
                let target_id = cmd.image_id;
                let target_p = cmd.placement_id;
                target.retain(|pl| {
                    if pl.image_id != target_id {
                        true
                    } else if target_p > 0 {
                        pl.placement_id != target_p
                    } else {
                        false
                    }
                });
            }
            'z' => {
                let target_z = cmd.z_index;
                target.retain(|pl| pl.z != target_z);
            }
            'c' => {
                let (cw, ch) = (cell_size.0.max(1), cell_size.1.max(1));
                let cx = (cursor.1 as u32) * cw;
                let cy = (cursor.0 as u32) * ch;
                target.retain(|pl| {
                    !(cx >= pl.dst_x
                        && cx < pl.dst_x.saturating_add(pl.draw_w)
                        && cy >= pl.dst_y
                        && cy < pl.dst_y.saturating_add(pl.draw_h))
                });
            }
            _ => {}
        }
        let changed = target.len() != before;
        if free_data {
            self.prune_unreferenced_images();
        }
        changed
    }

    /// Collects active overlays sorted by `(z, seq)` for single-pass framebuffer
    /// rendering without vertical scroll offsetting.
    pub fn build_overlays(&self) -> Vec<FbKittyOverlay<'_>> {
        self.build_overlays_for_view(0, 0, 1, u32::MAX)
    }

    /// Collects active overlays for the current screen (normal or alternate),
    /// applying scroll-offset translation and vertical viewport clipping for
    /// normal-screen inline images so they scroll in lockstep with shell text.
    pub fn build_overlays_for_view(
        &self,
        total_normal_scrolls: usize,
        scrollback_offset: usize,
        cell_h: u32,
        viewport_h: u32,
    ) -> Vec<FbKittyOverlay<'_>> {
        let active = if self.active_alt_screen {
            &self.alt_placements
        } else {
            &self.placements
        };
        let mut sorted: Vec<&KittyPlacement> = active.iter().collect();
        sorted.sort_by_key(|p| (p.z, p.seq));
        let mut out = Vec::with_capacity(sorted.len());

        let ch = cell_h.max(1) as i64;
        let viewport_top_row = total_normal_scrolls.saturating_sub(scrollback_offset) as i64;

        for pl in sorted {
            let Some(stored) = self.images.get(&pl.image_id) else {
                continue;
            };
            if self.active_alt_screen {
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
                continue;
            }

            let rel_y = (pl.dst_y as i64).saturating_add(
                ((pl.origin_scroll_row as i64) - viewport_top_row).saturating_mul(ch),
            );
            let bottom_y = rel_y.saturating_add(pl.draw_h as i64);
            if bottom_y <= 0 || rel_y >= viewport_h as i64 {
                continue;
            }
            let (dst_y, src_y, draw_h) = if rel_y < 0 {
                let clip_top = (-rel_y) as u32;
                let rem_h = pl.draw_h.saturating_sub(clip_top);
                (
                    0u32,
                    pl.src_y.saturating_add(clip_top),
                    rem_h.min(viewport_h),
                )
            } else {
                let dy = rel_y as u32;
                (dy, pl.src_y, pl.draw_h.min(viewport_h.saturating_sub(dy)))
            };
            if draw_h == 0 || pl.draw_w == 0 {
                continue;
            }
            out.push(FbKittyOverlay {
                image: &stored.image,
                rgba: stored.rgba.as_deref(),
                dst_x: pl.dst_x,
                dst_y,
                src_x: pl.src_x,
                src_y,
                draw_w: pl.draw_w,
                draw_h,
                z: pl.z,
            });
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

    /// Resets transient child input modes (mouse tracking, bracketed paste,
    /// synchronized output) when a full-screen alternate-screen application
    /// exits back to the normal shell prompt or emits a terminal reset (`RIS` / `DECSTR`).
    pub fn reset_on_alt_screen_exit(&mut self) {
        *self = Self::default();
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
        KeyCode::Null => Some(if key.modifiers.contains(KeyModifiers::ALT) {
            vec![0x1b, 0x00]
        } else {
            vec![0x00]
        }),
        KeyCode::Char(c) => {
            if key.modifiers.contains(KeyModifiers::CONTROL) {
                let lower = c.to_ascii_lowercase();
                if lower.is_ascii_lowercase() {
                    return Some(vec![(lower as u8) - b'a' + 1]);
                }
                match c {
                    ' ' | '@' | '\0' => Some(vec![0x00]),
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
    ris_triggered: bool,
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

    /// Consumes and returns whether a hard terminal reset (`RIS` / `ESC c`) was
    /// observed in the most recent chunk(s).
    pub fn take_ris_triggered(&mut self) -> bool {
        std::mem::take(&mut self.ris_triggered)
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
                if data[i + 1] == b'c' {
                    // RIS (`ESC c`) full terminal reset
                    modes.reset_on_alt_screen_exit();
                    self.ris_triggered = true;
                    vt_chunk.extend_from_slice(&data[i..i + 2]);
                    i += 2;
                    continue;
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

                            if params == "!" && final_byte == b'p' {
                                // DECSTR (`CSI ! p`) soft terminal reset
                                modes.reset_on_alt_screen_exit();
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

/// Outcome of processing a key event through [`LeaderKeyInterceptor`] inside `bm-kitty`.
#[derive(Debug, Clone, PartialEq)]
pub enum LeaderAction {
    /// Forward the keystroke normally to the child PTY.
    PassThrough,
    /// First press of the configured leader key — entered chord-pending mode.
    PendingActivated,
    /// Second press of the configured leader key while pending — cancel pending
    /// mode and forward the leader keystroke straight to the child PTY.
    DoubleTapForward,
    /// Pending mode cancelled (`Esc` or unbound chord key).
    Cancelled,
    /// A bound `<leader> <key>` shortcut matched and should be launched.
    Launch(Box<ShortcutEntry>),
}

/// Global leader-key chord interceptor for standalone `bm-kitty`.
///
/// Only intercepts the configured `leader_key` (default `Ctrl+Space`) so normal
/// single-key inputs (`F1`–`F12`, `q`, arrows, etc.) always pass cleanly to
/// shells and TUIs running inside `bm-kitty`. Pressing the leader key twice
/// forwards it directly to the child application (double-tap passthrough).
#[derive(Debug, Clone)]
pub struct LeaderKeyInterceptor {
    dispatcher: Option<ShortcutDispatcher>,
}

impl LeaderKeyInterceptor {
    /// Creates an interceptor from an optional [`ShortcutsConfig`].
    pub fn new(config: Option<ShortcutsConfig>) -> Self {
        Self {
            dispatcher: config.map(ShortcutDispatcher::new),
        }
    }

    /// Returns `true` while waiting for a follow-up chord key after the leader key.
    pub fn is_pending(&self) -> bool {
        self.dispatcher
            .as_ref()
            .is_some_and(ShortcutDispatcher::is_leader_pending)
    }

    /// Returns the underlying [`ShortcutDispatcher`] when configured.
    pub fn dispatcher(&self) -> Option<&ShortcutDispatcher> {
        self.dispatcher.as_ref()
    }

    /// Polls whether the leader-pending timeout has elapsed.
    pub fn poll_timeout(&mut self) -> bool {
        self.dispatcher
            .as_mut()
            .is_some_and(ShortcutDispatcher::poll_timeout)
    }

    /// Processes a [`KeyEvent`] through the leader-key state machine.
    pub fn handle_key(&mut self, key: KeyEvent) -> LeaderAction {
        if key.kind == crossterm::event::KeyEventKind::Repeat {
            return LeaderAction::PassThrough;
        }
        let Some(ref mut disp) = self.dispatcher else {
            return LeaderAction::PassThrough;
        };
        let leader_norm = normalize_key_spec(&disp.config().leader_key);
        if leader_norm.is_empty() {
            return LeaderAction::PassThrough;
        }
        let Some(token) = key_event_to_token(key) else {
            return if disp.is_leader_pending() {
                disp.cancel_leader();
                LeaderAction::Cancelled
            } else {
                LeaderAction::PassThrough
            };
        };

        if disp.is_leader_pending() {
            // Double-tap passthrough: pressing the leader key again sends it to the child app!
            if leader_norm.eq_ignore_ascii_case(&token) {
                disp.cancel_leader();
                return LeaderAction::DoubleTapForward;
            }
            match disp.handle_key(key) {
                ShortcutDispatchResult::Matched(entry) => LeaderAction::Launch(entry),
                ShortcutDispatchResult::LeaderCancelled
                | ShortcutDispatchResult::LeaderUnbound(_)
                | ShortcutDispatchResult::PassThrough
                | ShortcutDispatchResult::LeaderActivated => LeaderAction::Cancelled,
            }
        } else if leader_norm.eq_ignore_ascii_case(&token) {
            disp.activate_leader();
            LeaderAction::PendingActivated
        } else {
            // Never steal non-leader keys from the interactive shell / child TUI.
            LeaderAction::PassThrough
        }
    }
}

/// Renders a Ratatui [`Buffer`] from a `vt100::Screen`, drawing the visible
/// `/dev/fb0` text cursor (honoring DECTCEM `?25h`/`?25l` and hiding when
/// viewing scrollback) and an optional top-right scrollback indicator badge.
pub fn build_vt100_frame_buffer(
    screen: &vt100::Screen,
    area: Rect,
    default_bg: Color,
    scrollback_offset: usize,
    scrollback_len: usize,
) -> Buffer {
    let mut buf = Buffer::empty(area);
    let rows = area.height;
    let cols = area.width;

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
                    dst.set_style(Style::default().add_modifier(mods));
                }
            }
        }
    }

    // Draw visible /dev/fb0 block text cursor when on live view and DECTCEM visible.
    if scrollback_offset == 0 && !screen.hide_cursor() {
        let (cur_r, cur_c) = screen.cursor_position();
        if cur_r < rows && cur_c < cols {
            let dst = &mut buf[(cur_c, cur_r)];
            if dst.symbol().is_empty() {
                dst.set_symbol(" ");
            }
            let eff_fg = if dst.fg == Color::Reset {
                Color::White
            } else {
                dst.fg
            };
            let eff_bg = if dst.bg == Color::Reset {
                default_bg
            } else {
                dst.bg
            };
            if (dst.fg == Color::Reset && dst.bg == Color::Reset) || eff_fg == eff_bg {
                if eff_bg == Color::White {
                    dst.set_fg(Color::White);
                    dst.set_bg(Color::Black);
                } else {
                    dst.set_fg(Color::Black);
                    dst.set_bg(Color::White);
                }
                dst.modifier.remove(Modifier::REVERSED);
            } else if dst.modifier.contains(Modifier::REVERSED) {
                dst.modifier.remove(Modifier::REVERSED);
            } else {
                dst.modifier.insert(Modifier::REVERSED);
            }
        }
    }

    // Render compact scrollback indicator badge in top-right corner when browsing history.
    if scrollback_offset > 0 && cols >= 16 {
        let badge = format!(" SCROLL -{scrollback_offset}/{scrollback_len} ");
        let badge_len = badge.chars().count().min(cols as usize) as u16;
        let start_x = cols.saturating_sub(badge_len);
        for (i, ch) in badge.chars().take(badge_len as usize).enumerate() {
            let dst = &mut buf[(start_x + i as u16, 0)];
            dst.set_char(ch);
            dst.set_fg(Color::Black);
            dst.set_bg(Color::Yellow);
            dst.set_style(Style::default().add_modifier(Modifier::BOLD));
        }
    }

    buf
}

/// Formats the compact 1-row leader-key hint bar text shared by both `/dev/fb0`
/// and desktop/SSH PTY proxy modes, clipped cleanly by terminal column width.
fn format_leader_hint_text(dispatcher: &ShortcutDispatcher, max_cols: usize) -> String {
    let leader_label = dispatcher.config().leader_key.as_str();
    let mut parts = vec![format!(" [{leader_label}] ")];
    for (chord, entry) in dispatcher.active_leader_entries().into_iter().take(6) {
        let desc = if entry.description.is_empty() {
            entry.action.as_deref().unwrap_or("")
        } else {
            entry.description.as_str()
        };
        parts.push(format!("{chord}:{desc} "));
    }
    parts.push(format!("| {leader_label}x2:send | Esc:cancel "));
    let full = parts.concat();
    let mut out = String::new();
    let mut used = 0usize;
    for ch in full.chars() {
        let w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + w > max_cols {
            break;
        }
        out.push(ch);
        used += w;
    }
    out
}

/// Overlays a compact 1-row leader-key hint bar at the bottom of `buf` while
/// [`LeaderKeyInterceptor`] is waiting for a follow-up chord key.
pub fn render_leader_hint_bar(buf: &mut Buffer, dispatcher: &ShortcutDispatcher) {
    let area = buf.area;
    if area.height == 0 || area.width < 12 {
        return;
    }
    let y = area.height - 1;
    let bar = format_leader_hint_text(dispatcher, area.width as usize);

    for x in 0..area.width {
        let dst = &mut buf[(x, y)];
        dst.set_symbol(" ");
        dst.set_fg(Color::Black);
        dst.set_bg(Color::Cyan);
        dst.set_style(Style::default().add_modifier(Modifier::BOLD));
    }
    for (i, ch) in bar.chars().take(area.width as usize).enumerate() {
        let dst = &mut buf[(i as u16, y)];
        dst.set_char(ch);
    }
}

/// Returns the raw terminal byte sequences that represent `leader_spec`
/// (covering both legacy VT/xterm encodings and Kitty/Ghostty CSI-u encodings).
#[cfg_attr(not(unix), allow(dead_code))]
fn leader_sequences_for_spec(leader_spec: &str) -> Vec<Vec<u8>> {
    let norm = normalize_key_spec(leader_spec);
    if norm.is_empty() {
        return Vec::new();
    }
    if norm.eq_ignore_ascii_case("Ctrl+Space") {
        return vec![vec![0x00], b"\x1b[32;5u".to_vec(), b"\x1b[32;5:1u".to_vec()];
    }
    if let Some(rest) = norm.strip_prefix("Ctrl+") {
        if rest.len() == 1 {
            let b = rest.as_bytes()[0].to_ascii_lowercase();
            if b.is_ascii_lowercase() {
                let ctrl_byte = b - b'a' + 1;
                return vec![
                    vec![ctrl_byte],
                    format!("\x1b[{};5u", b).into_bytes(),
                    format!("\x1b[{};5:1u", b).into_bytes(),
                ];
            }
        }
    }
    if let Some(rest) = norm.strip_prefix("Alt+") {
        if rest.len() == 1 {
            let b = rest.as_bytes()[0].to_ascii_lowercase();
            if b.is_ascii_graphic() {
                return vec![
                    vec![0x1b, b],
                    format!("\x1b[{};3u", b).into_bytes(),
                    format!("\x1b[{};3:1u", b).into_bytes(),
                ];
            }
        }
    }
    match norm.as_str() {
        "F1" => vec![b"\x1bOP".to_vec(), b"\x1b[11~".to_vec()],
        "F2" => vec![b"\x1bOQ".to_vec(), b"\x1b[12~".to_vec()],
        "F3" => vec![b"\x1bOR".to_vec(), b"\x1b[13~".to_vec()],
        "F4" => vec![b"\x1bOS".to_vec(), b"\x1b[14~".to_vec()],
        "F5" => vec![b"\x1b[15~".to_vec()],
        "F6" => vec![b"\x1b[17~".to_vec()],
        "F7" => vec![b"\x1b[18~".to_vec()],
        "F8" => vec![b"\x1b[19~".to_vec()],
        "F9" => vec![b"\x1b[20~".to_vec()],
        "F10" => vec![b"\x1b[21~".to_vec()],
        "F11" => vec![b"\x1b[23~".to_vec()],
        "F12" => vec![b"\x1b[24~".to_vec()],
        _ => Vec::new(),
    }
}

/// Decodes a single follow-up chord key sequence (while leader-pending) into a
/// [`KeyEvent`], returning `(event, bytes_consumed)` or `None` if more bytes
/// are needed for an incomplete CSI/UTF-8 sequence.
#[cfg_attr(not(unix), allow(dead_code))]
fn decode_pending_chord_key(bytes: &[u8]) -> Option<(KeyEvent, usize)> {
    let &first = bytes.first()?;
    if first == 0x1b {
        if bytes.len() == 1 {
            return Some((KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), 1));
        }
        // SS3 function keys: ESC O P/Q/R/S
        if bytes[1] == b'O' {
            if bytes.len() < 3 {
                return None;
            }
            let code = match bytes[2] {
                b'P' => KeyCode::F(1),
                b'Q' => KeyCode::F(2),
                b'R' => KeyCode::F(3),
                b'S' => KeyCode::F(4),
                _ => KeyCode::Esc,
            };
            return Some((KeyEvent::new(code, KeyModifiers::NONE), 3));
        }
        // CSI sequence: ESC [ ... <final 0x40..=0x7e>
        if bytes[1] == b'[' {
            let end_pos = bytes[2..]
                .iter()
                .position(|&b| (0x40..=0x7e).contains(&b))?;
            let consumed = 2 + end_pos + 1;
            let body = std::str::from_utf8(&bytes[2..consumed - 1]).unwrap_or("");
            let final_b = bytes[consumed - 1];
            if final_b == b'u' {
                // Kitty/Ghostty CSI-u: <code>[;mod[:event]]u
                let mut parts = body.split(';');
                let code_num: u32 = parts
                    .next()
                    .and_then(|s| s.split(':').next())
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
                let mod_field = parts.next().unwrap_or("1");
                let mut mod_sub = mod_field.split(':');
                let mod_num: u32 = mod_sub.next().and_then(|s| s.parse().ok()).unwrap_or(1);
                let event_type: u32 = mod_sub.next().and_then(|s| s.parse().ok()).unwrap_or(1);
                let kind = match event_type {
                    2 => crossterm::event::KeyEventKind::Repeat,
                    3 => crossterm::event::KeyEventKind::Release,
                    _ => crossterm::event::KeyEventKind::Press,
                };
                let mut mods = KeyModifiers::NONE;
                let mask = mod_num.saturating_sub(1);
                if mask & 1 != 0 {
                    mods |= KeyModifiers::SHIFT;
                }
                if mask & 2 != 0 {
                    mods |= KeyModifiers::ALT;
                }
                if mask & 4 != 0 {
                    mods |= KeyModifiers::CONTROL;
                }
                let kc = match code_num {
                    27 => KeyCode::Esc,
                    9 => KeyCode::Tab,
                    13 => KeyCode::Enter,
                    127 => KeyCode::Backspace,
                    cp => char::from_u32(cp)
                        .map(KeyCode::Char)
                        .unwrap_or(KeyCode::Esc),
                };
                return Some((KeyEvent::new_with_kind(kc, mods, kind), consumed));
            }
            if final_b == b'~' {
                let kc = match body {
                    "11" => KeyCode::F(1),
                    "12" => KeyCode::F(2),
                    "13" => KeyCode::F(3),
                    "14" => KeyCode::F(4),
                    "15" => KeyCode::F(5),
                    "17" => KeyCode::F(6),
                    "18" => KeyCode::F(7),
                    "19" => KeyCode::F(8),
                    "20" => KeyCode::F(9),
                    "21" => KeyCode::F(10),
                    "23" => KeyCode::F(11),
                    "24" => KeyCode::F(12),
                    _ => KeyCode::Esc,
                };
                return Some((KeyEvent::new(kc, KeyModifiers::NONE), consumed));
            }
            return Some((KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), consumed));
        }
        // Alt+<ascii>
        let b = bytes[1];
        if b.is_ascii_graphic() || b == b' ' {
            return Some((
                KeyEvent::new(KeyCode::Char(b as char), KeyModifiers::ALT),
                2,
            ));
        }
        return Some((KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), 1));
    }

    match first {
        0x00 => Some((KeyEvent::new(KeyCode::Char(' '), KeyModifiers::CONTROL), 1)),
        b'\r' | b'\n' => Some((KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), 1)),
        b'\t' => Some((KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE), 1)),
        0x7f | 0x08 => Some((KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE), 1)),
        1..=26 => {
            let ch = (first - 1 + b'a') as char;
            Some((KeyEvent::new(KeyCode::Char(ch), KeyModifiers::CONTROL), 1))
        }
        b if b < 0x80 => Some((
            KeyEvent::new(KeyCode::Char(b as char), KeyModifiers::NONE),
            1,
        )),
        _ => {
            // Decode UTF-8 char
            let needed = if first & 0xe0 == 0xc0 {
                2
            } else if first & 0xf0 == 0xe0 {
                3
            } else if first & 0xf8 == 0xf0 {
                4
            } else {
                1
            };
            if bytes.len() < needed {
                return None;
            }
            let ch = std::str::from_utf8(&bytes[..needed])
                .ok()
                .and_then(|s| s.chars().next())
                .unwrap_or('\u{FFFD}');
            Some((KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE), needed))
        }
    }
}

/// Output actions produced by [`RawLeaderScanner::feed`] for the desktop/SSH
/// PTY shortcut proxy.
#[cfg_attr(not(unix), allow(dead_code))]
#[derive(Debug, Default)]
struct RawScanOutcome {
    /// Raw bytes to forward verbatim to the child PTY.
    forward_to_pty: Vec<u8>,
    /// Shortcut entries matched by `<leader> <chord>` (in arrival order).
    launch_shortcuts: Vec<ShortcutEntry>,
    /// Whether the leader hint bar should be shown after processing this chunk.
    hint_visible: bool,
}

/// Transparent raw-byte leader-key scanner for desktop/SSH PTY passthrough.
///
/// Streams all non-leader input byte-for-byte to the child PTY without decoding
/// or altering mouse sequences, bracketed paste, or terminal query replies,
/// while intercepting the configured `leader_key` (both legacy VT and CSI-u).
#[cfg_attr(not(unix), allow(dead_code))]
struct RawLeaderScanner {
    leader: LeaderKeyInterceptor,
    leader_seqs: Vec<Vec<u8>>,
    buf: Vec<u8>,
    last_leader_bytes: Vec<u8>,
}

#[cfg_attr(not(unix), allow(dead_code))]
impl RawLeaderScanner {
    fn new(config: ShortcutsConfig) -> Self {
        let leader_seqs = leader_sequences_for_spec(&config.leader_key);
        Self {
            leader: LeaderKeyInterceptor::new(Some(config)),
            leader_seqs,
            buf: Vec::new(),
            last_leader_bytes: Vec::new(),
        }
    }

    fn dispatcher(&self) -> Option<&ShortcutDispatcher> {
        self.leader.dispatcher()
    }

    fn has_buffered_prefix(&self) -> bool {
        !self.buf.is_empty()
    }

    fn poll_timeout(&mut self) -> bool {
        self.leader.poll_timeout()
    }

    /// Flushes any held incomplete multi-byte prefix after a short escape
    /// disambiguation timeout (~25ms):
    /// - When idle, forwards held bytes (e.g. a bare `Esc` press) verbatim to the PTY.
    /// - When leader-pending, resolves a standalone `Esc` (`[0x1b]`) as chord cancel.
    fn flush_stale_prefix(&mut self) -> RawScanOutcome {
        let mut out = RawScanOutcome::default();
        if self.buf.is_empty() {
            out.hint_visible = self.leader.is_pending();
            return out;
        }
        if self.leader.is_pending() {
            let held = std::mem::take(&mut self.buf);
            if let Some((key, _)) = decode_pending_chord_key(&held) {
                match self.leader.handle_key(key) {
                    LeaderAction::Launch(entry) => out.launch_shortcuts.push(*entry),
                    LeaderAction::DoubleTapForward => {
                        out.forward_to_pty
                            .extend_from_slice(&self.last_leader_bytes);
                    }
                    LeaderAction::Cancelled
                    | LeaderAction::PassThrough
                    | LeaderAction::PendingActivated => {}
                }
            }
        } else {
            out.forward_to_pty = std::mem::take(&mut self.buf);
        }
        out.hint_visible = self.leader.is_pending();
        out
    }

    fn match_exact_leader_at(&self, slice: &[u8]) -> Option<usize> {
        self.leader_seqs
            .iter()
            .filter(|seq| !seq.is_empty() && slice.starts_with(seq))
            .map(Vec::len)
            .max()
    }

    fn is_proper_leader_prefix(&self, slice: &[u8]) -> bool {
        !slice.is_empty()
            && self
                .leader_seqs
                .iter()
                .any(|seq| seq.len() > slice.len() && seq.starts_with(slice))
    }

    fn feed(&mut self, incoming: &[u8]) -> RawScanOutcome {
        self.buf.extend_from_slice(incoming);
        let mut out = RawScanOutcome::default();

        while !self.buf.is_empty() {
            if self.leader.is_pending() {
                // Check double-tap leader sequence first (exact match or partial prefix)
                if let Some(len) = self.match_exact_leader_at(&self.buf) {
                    let matched: Vec<u8> = self.buf.drain(..len).collect();
                    let leader_key = decode_pending_chord_key(&matched)
                        .map(|(k, _)| k)
                        .unwrap_or_else(|| {
                            KeyEvent::new(KeyCode::Char(' '), KeyModifiers::CONTROL)
                        });
                    let _ = self.leader.handle_key(leader_key);
                    out.forward_to_pty.extend_from_slice(&matched);
                    continue;
                }
                if self.is_proper_leader_prefix(&self.buf) {
                    break;
                }
                let Some((key, consumed)) = decode_pending_chord_key(&self.buf) else {
                    break;
                };
                self.buf.drain(..consumed);
                // Ignore Kitty/Ghostty CSI-u key-release (:3u) and key-repeat (:2u)
                // events while pending so releasing Ctrl+Space never fires double-tap.
                if matches!(
                    key.kind,
                    crossterm::event::KeyEventKind::Release
                        | crossterm::event::KeyEventKind::Repeat
                ) {
                    continue;
                }
                match self.leader.handle_key(key) {
                    LeaderAction::Launch(entry) => {
                        out.launch_shortcuts.push(*entry);
                        // Stop processing remaining buffered bytes until shortcut finishes
                        self.buf.clear();
                        break;
                    }
                    LeaderAction::DoubleTapForward => {
                        out.forward_to_pty
                            .extend_from_slice(&self.last_leader_bytes);
                    }
                    LeaderAction::Cancelled
                    | LeaderAction::PassThrough
                    | LeaderAction::PendingActivated => {}
                }
            } else {
                if let Some(len) = self.match_exact_leader_at(&self.buf) {
                    let matched: Vec<u8> = self.buf.drain(..len).collect();
                    self.last_leader_bytes = matched;
                    if let Some(disp) = self.leader.dispatcher.as_mut() {
                        disp.activate_leader();
                    }
                    continue;
                }
                if self.is_proper_leader_prefix(&self.buf) {
                    break;
                }
                // Forward contiguous non-leader bytes in O(n) up to the next
                // candidate leader start byte.
                let next_candidate = self.buf[1..]
                    .iter()
                    .position(|&b| self.leader_seqs.iter().any(|seq| seq.first() == Some(&b)))
                    .map(|p| p + 1)
                    .unwrap_or(self.buf.len());
                out.forward_to_pty.extend(self.buf.drain(..next_candidate));
            }
        }

        out.hint_visible = self.leader.is_pending();
        out
    }
}

/// `vt100::Callbacks` implementation that tracks normal-screen lines discarded
/// past `scrollback_capacity` so inline Kitty image scroll offsets remain exact
/// even after thousands of lines of shell output.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Debug, Default)]
struct KittyVtCallbacks {
    discarded_normal_scrolls: usize,
}

impl vt100::Callbacks for KittyVtCallbacks {
    fn on_scroll(&mut self, _contents: vt100::capture::RowContents<'_>, alternate_screen: bool) {
        if !alternate_screen {
            self.discarded_normal_scrolls = self.discarded_normal_scrolls.saturating_add(1);
        }
    }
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
        let opts = KittyConsoleOptions {
            default_bg,
            ..KittyConsoleOptions::default()
        };
        run_linux_kitty_fb_loop::<fn(&ShortcutEntry)>(command, args, fb, &opts, None)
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
    run_kitty_fb_console_with_handler::<fn(&ShortcutEntry)>(command, args, opts, None)
}

/// Standalone entry point for `bm-kitty` with an optional global leader-key
/// shortcut handler (`on_shortcut`) invoked cleanly with `/dev/fb0` paused.
pub fn run_kitty_fb_console_with_handler<F>(
    command: &str,
    args: Option<&[String]>,
    opts: &KittyConsoleOptions,
    on_shortcut: Option<F>,
) -> io::Result<i32>
where
    F: FnMut(&ShortcutEntry),
{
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
                let res = run_linux_kitty_fb_loop(command, args, &mut fb, opts, on_shortcut);
                let _ = crossterm::terminal::disable_raw_mode();
                crate::tty_mouse::set_framebuffer_active(false);
                return res;
            }
        }
    }
    #[cfg(unix)]
    {
        use std::io::IsTerminal;
        if opts.shortcuts.is_some()
            && on_shortcut.is_some()
            && io::stdin().is_terminal()
            && io::stdout().is_terminal()
        {
            return run_unix_pty_shortcut_proxy(command, args, opts, on_shortcut);
        }
    }
    let _ = (opts, on_shortcut);
    run_passthrough_command(command, args)
}

#[cfg(unix)]
fn spawn_passthrough_pty(
    command: &str,
    args: Option<&[String]>,
) -> io::Result<(std::process::Child, std::fs::File)> {
    use std::ffi::{CStr, CString};
    use std::os::unix::io::FromRawFd;
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;

    let master_fd = unsafe { libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY) };
    if master_fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let _ = unsafe { libc::fcntl(master_fd, libc::F_SETFD, libc::FD_CLOEXEC) };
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

    // Mirror host terminal dimensions & pixel metrics onto the child PTY.
    let mut ws = libc::winsize {
        ws_row: 24,
        ws_col: 80,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    let _ = unsafe { libc::ioctl(libc::STDOUT_FILENO, libc::TIOCGWINSZ as _, &mut ws) };
    if ws.ws_row == 0 {
        ws.ws_row = 24;
    }
    if ws.ws_col == 0 {
        ws.ws_col = 80;
    }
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

    cmd.stdin(Stdio::from(slave_stdin))
        .stdout(Stdio::from(slave_stdout))
        .stderr(Stdio::from(slave_stderr));

    unsafe {
        cmd.pre_exec(move || {
            for sig in [
                libc::SIGPIPE,
                libc::SIGINT,
                libc::SIGQUIT,
                libc::SIGTSTP,
                libc::SIGTTIN,
                libc::SIGTTOU,
                libc::SIGCHLD,
            ] {
                libc::signal(sig, libc::SIG_DFL);
            }
            if libc::setsid() < 0 {
                return Err(io::Error::last_os_error());
            }
            if libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }

    let child = cmd.spawn()?;
    Ok((child, master_file))
}

#[cfg(unix)]
fn run_unix_pty_shortcut_proxy<F>(
    command: &str,
    args: Option<&[String]>,
    opts: &KittyConsoleOptions,
    mut on_shortcut: Option<F>,
) -> io::Result<i32>
where
    F: FnMut(&ShortcutEntry),
{
    use std::io::{Read, Write};
    use std::os::unix::io::AsRawFd;
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};

    const MAX_PAUSED_BUF_BYTES: usize = 4 * 1024 * 1024;

    struct ProxyStdoutState {
        paused: bool,
        pending: Vec<u8>,
    }

    let Some(sc_cfg) = opts.shortcuts.clone() else {
        return run_passthrough_command(command, args);
    };
    let mut scanner = RawLeaderScanner::new(sc_cfg);
    if scanner.leader_seqs.is_empty() {
        return run_passthrough_command(command, args);
    }

    struct RawModeGuard;
    impl Drop for RawModeGuard {
        fn drop(&mut self) {
            let _ = crossterm::terminal::disable_raw_mode();
        }
    }

    crossterm::terminal::enable_raw_mode()?;
    let _raw_guard = RawModeGuard;

    let (mut child, master_file) = spawn_passthrough_pty(command, args)?;
    let mut pty_writer = master_file.try_clone()?;
    let master_fd = pty_writer.as_raw_fd();

    let stdout_state = Arc::new(Mutex::new(ProxyStdoutState {
        paused: false,
        pending: Vec::new(),
    }));
    let exit_code_slot: Arc<Mutex<Option<i32>>> = Arc::new(Mutex::new(None));

    let reader_state = Arc::clone(&stdout_state);
    let reader_exit = Arc::clone(&exit_code_slot);
    thread::spawn(move || {
        let mut reader = master_file;
        let mut buf = [0u8; 65536];
        let mut stdout = io::stdout();
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if let Ok(mut st) = reader_state.lock() {
                        if st.paused {
                            let rem = MAX_PAUSED_BUF_BYTES.saturating_sub(st.pending.len());
                            if rem > 0 {
                                st.pending.extend_from_slice(&buf[..n.min(rem)]);
                            }
                        } else {
                            let _ = stdout.write_all(&buf[..n]);
                            let _ = stdout.flush();
                        }
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(0);
        if let Ok(mut slot) = reader_exit.lock() {
            *slot = Some(code);
        }
    });

    let mut last_ws = libc::winsize {
        ws_row: 0,
        ws_col: 0,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    let _ = unsafe { libc::ioctl(libc::STDOUT_FILENO, libc::TIOCGWINSZ as _, &mut last_ws) };

    let mut hint_drawn = false;
    let mut prefix_started: Option<Instant> = None;

    let draw_hint_bar = |scanner: &RawLeaderScanner, state: &Arc<Mutex<ProxyStdoutState>>| {
        let (cols, rows) = crossterm::terminal::size().unwrap_or((80, 24));
        if let Some(disp) = scanner.dispatcher() {
            let text = format_leader_hint_text(disp, cols as usize);
            if let Ok(_guard) = state.lock() {
                let mut out = io::stdout();
                let _ = write!(
                    out,
                    "\x1b7\x1b[{};1H\x1b[1;30;46m{}\x1b[K\x1b[0m\x1b8",
                    rows, text
                );
                let _ = out.flush();
            }
        }
    };

    let clear_hint_bar = |state: &Arc<Mutex<ProxyStdoutState>>| {
        let (_cols, rows) = crossterm::terminal::size().unwrap_or((80, 24));
        if let Ok(_guard) = state.lock() {
            let mut out = io::stdout();
            let _ = write!(out, "\x1b7\x1b[{};1H\x1b[2K\x1b8", rows);
            let _ = out.flush();
        }
    };

    let mut read_buf = [0u8; 4096];
    let exit_code = loop {
        // 1. Check child exit
        if let Ok(slot) = exit_code_slot.lock() {
            if let Some(code) = *slot {
                if hint_drawn {
                    clear_hint_bar(&stdout_state);
                }
                break code;
            }
        }

        // 2. Sync host terminal resize (TIOCGWINSZ -> child PTY TIOCSWINSZ)
        let mut cur_ws = libc::winsize {
            ws_row: 0,
            ws_col: 0,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        if unsafe { libc::ioctl(libc::STDOUT_FILENO, libc::TIOCGWINSZ as _, &mut cur_ws) } == 0
            && (cur_ws.ws_row != last_ws.ws_row
                || cur_ws.ws_col != last_ws.ws_col
                || cur_ws.ws_xpixel != last_ws.ws_xpixel
                || cur_ws.ws_ypixel != last_ws.ws_ypixel)
            && cur_ws.ws_row > 0
            && cur_ws.ws_col > 0
        {
            last_ws = cur_ws;
            let _ = unsafe { libc::ioctl(master_fd, libc::TIOCSWINSZ as _, &cur_ws) };
        }

        // 3. Leader chord timeout
        if scanner.poll_timeout() && hint_drawn {
            clear_hint_bar(&stdout_state);
            hint_drawn = false;
        }

        // 4. Flush stale incomplete multi-byte prefix (e.g. standalone Esc) after 25ms
        if let Some(started) = prefix_started {
            if started.elapsed() >= Duration::from_millis(25) {
                let stale = scanner.flush_stale_prefix();
                if !stale.forward_to_pty.is_empty() {
                    let _ = pty_writer.write_all(&stale.forward_to_pty);
                    let _ = pty_writer.flush();
                }
                if !stale.hint_visible && hint_drawn {
                    clear_hint_bar(&stdout_state);
                    hint_drawn = false;
                }
                prefix_started = None;
            }
        }

        // 5. Poll stdin with a 20ms timeout
        let mut pfd = libc::pollfd {
            fd: libc::STDIN_FILENO,
            events: libc::POLLIN,
            revents: 0,
        };
        let poll_rc = unsafe { libc::poll(&mut pfd, 1, 20) };
        if poll_rc <= 0 || (pfd.revents & libc::POLLIN) == 0 {
            continue;
        }

        let n = unsafe {
            libc::read(
                libc::STDIN_FILENO,
                read_buf.as_mut_ptr() as *mut libc::c_void,
                read_buf.len(),
            )
        };
        if n <= 0 {
            continue;
        }

        let outcome = scanner.feed(&read_buf[..n as usize]);
        if !outcome.forward_to_pty.is_empty() {
            let _ = pty_writer.write_all(&outcome.forward_to_pty);
            let _ = pty_writer.flush();
        }

        if scanner.has_buffered_prefix() {
            prefix_started.get_or_insert_with(Instant::now);
        } else {
            prefix_started = None;
        }

        if !outcome.launch_shortcuts.is_empty() {
            if hint_drawn {
                clear_hint_bar(&stdout_state);
                hint_drawn = false;
            }
            if let Some(ref mut cb) = on_shortcut {
                // Atomically pause reader writes (guaranteed no in-flight stdout write)
                if let Ok(mut st) = stdout_state.lock() {
                    st.paused = true;
                }
                let _ = crossterm::terminal::disable_raw_mode();
                for entry in outcome.launch_shortcuts {
                    cb(&entry);
                }
                // Drain any stray stdin bytes emitted during shortcut TUI teardown
                loop {
                    let mut drain_fd = libc::pollfd {
                        fd: libc::STDIN_FILENO,
                        events: libc::POLLIN,
                        revents: 0,
                    };
                    if unsafe { libc::poll(&mut drain_fd, 1, 0) } <= 0
                        || (drain_fd.revents & libc::POLLIN) == 0
                    {
                        break;
                    }
                    let mut trash = [0u8; 256];
                    if unsafe {
                        libc::read(
                            libc::STDIN_FILENO,
                            trash.as_mut_ptr() as *mut libc::c_void,
                            trash.len(),
                        )
                    } <= 0
                    {
                        break;
                    }
                }
                let _ = crossterm::terminal::enable_raw_mode();
                // Drain buffered output in strict order BEFORE unpausing reader writes
                if let Ok(mut st) = stdout_state.lock() {
                    if !st.pending.is_empty() {
                        let mut out = io::stdout();
                        let _ = out.write_all(&st.pending);
                        let _ = out.flush();
                        st.pending.clear();
                    }
                    st.paused = false;
                }
            }
            continue;
        }

        if outcome.hint_visible && !hint_drawn {
            draw_hint_bar(&scanner, &stdout_state);
            hint_drawn = true;
        } else if !outcome.hint_visible && hint_drawn {
            clear_hint_bar(&stdout_state);
            hint_drawn = false;
        }
    };

    Ok(exit_code)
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
fn run_linux_kitty_fb_loop<F>(
    command: &str,
    args: Option<&[String]>,
    fb: &mut FramebufferDevice,
    opts: &KittyConsoleOptions,
    mut on_shortcut: Option<F>,
) -> io::Result<i32>
where
    F: FnMut(&ShortcutEntry),
{
    use std::io::{Read, Write};
    use std::os::unix::io::AsRawFd;
    use std::sync::mpsc;
    use std::thread;
    use std::time::{Duration, Instant};

    use crossterm::event::Event;

    let default_bg = opts.default_bg;
    let (mut cols, mut rows) = crossterm::terminal::size()
        .ok()
        .filter(|&(c, r)| c >= 20 && r >= 4)
        .unwrap_or_else(|| {
            (
                (fb.width / 8).clamp(20, 320) as u16,
                (fb.height / 16).clamp(4, 160) as u16,
            )
        });
    let mut metrics = ConsoleMetrics {
        cols,
        rows,
        width_px: fb.width,
        height_px: fb.height,
        cell_w: (fb.width / (cols as u32).max(1)).max(1),
        cell_h: (fb.height / (rows as u32).max(1)).max(1),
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
    let mut parser = vt100::Parser::new_with_callbacks(
        nz_rows,
        nz_cols,
        opts.scrollback_lines,
        KittyVtCallbacks::default(),
    );
    let mut stream = KittyStreamProcessor::new();
    let mut store = KittyImageStore::new();
    let mut modes = ChildInputModes::default();
    let mut leader = LeaderKeyInterceptor::new(opts.shortcuts.clone());
    let mut sync_started: Option<Instant> = None;
    let mut was_alt_screen = false;
    let mut scrollback_offset: usize = 0;
    let mut prev_total_scrolls: usize = 0;
    let mut need_redraw = true;
    let mut exit_code: Option<i32> = None;
    const SYNC_OUTPUT_TIMEOUT: Duration = Duration::from_millis(250);

    fb.clear(0, 0, 0);

    while exit_code.is_none() {
        // 1. Drain all pending PTY output chunks
        while let Ok(msg) = rx.try_recv() {
            match msg {
                PtyMsg::Bytes(bytes) => {
                    // Always query cursor position relative to live screen (offset 0)
                    if scrollback_offset > 0 {
                        parser.screen_mut().set_scrollback(0);
                    }
                    let cur = parser.screen().cursor_position();
                    let items = stream.process(&bytes, metrics, |_| cur, &mut modes);
                    if modes.synchronized_output {
                        sync_started.get_or_insert_with(Instant::now);
                    } else {
                        sync_started = None;
                    }
                    if stream.take_ris_triggered() {
                        // Hard reset (`ESC c`): clear all image placements across both
                        // screens and reset scrollback / alt-screen tracking cleanly.
                        store.placements.clear();
                        store.alt_placements.clear();
                        store.images.clear();
                        store.set_alternate_screen(false);
                        was_alt_screen = false;
                        scrollback_offset = 0;
                        sync_started = None;
                        prev_total_scrolls = parser
                            .screen()
                            .scrollback_len()
                            .saturating_add(parser.callbacks().discarded_normal_scrolls);
                        need_redraw = true;
                    }
                    for item in items {
                        match item {
                            StreamItem::VtBytes(vt) => {
                                parser.process(&vt);
                                let now_alt = parser.screen().alternate_screen();
                                if now_alt != was_alt_screen {
                                    store.set_alternate_screen(now_alt);
                                    if was_alt_screen && !now_alt {
                                        // Full-screen TUI exited back to normal shell:
                                        // clear any stale mouse/paste/sync modes.
                                        modes.reset_on_alt_screen_exit();
                                        sync_started = None;
                                    }
                                    if now_alt {
                                        scrollback_offset = 0;
                                    }
                                    was_alt_screen = now_alt;
                                }
                                let total_scrolls = parser
                                    .screen()
                                    .scrollback_len()
                                    .saturating_add(parser.callbacks().discarded_normal_scrolls);
                                if total_scrolls < prev_total_scrolls {
                                    // Scrollback was cleared (e.g. `CSI 3 J` / `clear`):
                                    // drop stale normal-screen inline placements so they
                                    // cannot reappear at negative/shifted offsets.
                                    store.placements.clear();
                                    store.prune_unreferenced_images();
                                    scrollback_offset = 0;
                                }
                                prev_total_scrolls = total_scrolls;
                                let discarded = parser.callbacks().discarded_normal_scrolls;
                                store.evict_scrolled_normal_placements(discarded, metrics.cell_h);
                                need_redraw = true;
                            }
                            StreamItem::KittyApc(body) => {
                                let cmd = parse_kitty_apc(&body);
                                let now_alt = parser.screen().alternate_screen();
                                if now_alt != was_alt_screen {
                                    store.set_alternate_screen(now_alt);
                                    was_alt_screen = now_alt;
                                }
                                let cur_now = parser.screen().cursor_position();
                                let total_scrolls = parser
                                    .screen()
                                    .scrollback_len()
                                    .saturating_add(parser.callbacks().discarded_normal_scrolls);
                                let (reply, changed) = store.handle_command_at_scroll(
                                    cmd,
                                    cur_now,
                                    (metrics.cell_w, metrics.cell_h),
                                    fb,
                                    total_scrolls,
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

        if fb.poll_vt_switch_returned() {
            need_redraw = true;
        }
        if leader.poll_timeout() {
            need_redraw = true;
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
            let max_sb = if parser.screen().alternate_screen() {
                0
            } else {
                parser.screen().scrollback_len()
            };
            scrollback_offset = scrollback_offset.min(max_sb);
            parser.screen_mut().set_scrollback(scrollback_offset);

            let area = Rect::new(0, 0, cols, rows);
            let mut buf = build_vt100_frame_buffer(
                parser.screen(),
                area,
                default_bg,
                scrollback_offset,
                max_sb,
            );
            if leader.is_pending() {
                if let Some(disp) = leader.dispatcher() {
                    render_leader_hint_bar(&mut buf, disp);
                }
            }
            let total_scrolls = parser
                .screen()
                .scrollback_len()
                .saturating_add(parser.callbacks().discarded_normal_scrolls);
            let overlays = store.build_overlays_for_view(
                total_scrolls,
                scrollback_offset,
                metrics.cell_h,
                fb.height,
            );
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
                        if key.kind == crossterm::event::KeyEventKind::Release
                            || matches!(key.code, KeyCode::Modifier(_))
                        {
                            continue;
                        }

                        // Scrollback navigation (`Shift+PgUp` / `Shift+PgDn`) on normal screen
                        // (when not in leader-pending chord state)
                        let is_alt = parser.screen().alternate_screen();
                        if !is_alt
                            && !leader.is_pending()
                            && key.modifiers.contains(KeyModifiers::SHIFT)
                        {
                            let step = (rows / 2).max(1) as usize;
                            let max_sb = parser.screen().scrollback_len();
                            match key.code {
                                KeyCode::PageUp => {
                                    let next = scrollback_offset.saturating_add(step).min(max_sb);
                                    if next != scrollback_offset {
                                        scrollback_offset = next;
                                        need_redraw = true;
                                    }
                                    continue;
                                }
                                KeyCode::PageDown => {
                                    let next = scrollback_offset.saturating_sub(step);
                                    if next != scrollback_offset {
                                        scrollback_offset = next;
                                        need_redraw = true;
                                    }
                                    continue;
                                }
                                _ => {}
                            }
                        }

                        // Global leader-key chord interceptor (with double-tap passthrough)
                        match leader.handle_key(key) {
                            LeaderAction::PendingActivated | LeaderAction::Cancelled => {
                                need_redraw = true;
                                continue;
                            }
                            LeaderAction::Launch(entry) => {
                                if let Some(ref mut handler) = on_shortcut {
                                    // Clean /dev/fb0 handoff to shortcut tool & seamless return
                                    crate::tty_mouse::pause();
                                    let _ = crossterm::terminal::disable_raw_mode();
                                    fb.clear(0, 0, 0);
                                    handler(&entry);
                                    crate::terminal::ensure_terminal_sane();
                                    let _ = crossterm::terminal::enable_raw_mode();
                                    crate::tty_mouse::resume();
                                    crate::tty_mouse::drain_all_events();
                                    while crossterm::event::poll(Duration::ZERO).unwrap_or(false) {
                                        let _ = crossterm::event::read();
                                    }
                                    fb.invalidate_cache();
                                    fb.clear(0, 0, 0);
                                }
                                need_redraw = true;
                                continue;
                            }
                            LeaderAction::DoubleTapForward | LeaderAction::PassThrough => {}
                        }

                        // Snap back to live bottom on normal keystroke while viewing scrollback
                        if scrollback_offset > 0 {
                            scrollback_offset = 0;
                            parser.screen_mut().set_scrollback(0);
                            need_redraw = true;
                        }
                        if let Some(seq) =
                            encode_child_key_event(key, parser.screen().application_cursor())
                        {
                            let _ = pty_writer.write_all(&seq);
                            let _ = pty_writer.flush();
                        }
                    }
                    Event::Paste(text) => {
                        if scrollback_offset > 0 {
                            scrollback_offset = 0;
                            parser.screen_mut().set_scrollback(0);
                            need_redraw = true;
                        }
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
                        // Wheel scrollback on normal screen when child hasn't requested mouse
                        if !modes.wants_mouse() && !parser.screen().alternate_screen() {
                            let max_sb = parser.screen().scrollback_len();
                            match m.kind {
                                MouseEventKind::ScrollUp => {
                                    let next = scrollback_offset.saturating_add(3).min(max_sb);
                                    if next != scrollback_offset {
                                        scrollback_offset = next;
                                        need_redraw = true;
                                    }
                                    continue;
                                }
                                MouseEventKind::ScrollDown => {
                                    let next = scrollback_offset.saturating_sub(3);
                                    if next != scrollback_offset {
                                        scrollback_offset = next;
                                        need_redraw = true;
                                    }
                                    continue;
                                }
                                _ => {}
                            }
                        }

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
                    Event::Resize(new_cols, new_rows) => {
                        let nc = new_cols.max(20);
                        let nr = new_rows.max(4);
                        if nc != cols || nr != rows {
                            cols = nc;
                            rows = nr;
                            metrics.cols = cols;
                            metrics.rows = rows;
                            metrics.cell_w = (fb.width / (cols as u32).max(1)).max(1);
                            metrics.cell_h = (fb.height / (rows as u32).max(1)).max(1);
                            if let (Some(nz_r), Some(nz_c)) = (
                                std::num::NonZeroU16::new(rows),
                                std::num::NonZeroU16::new(cols),
                            ) {
                                parser.set_size(nz_r, nz_c);
                            }
                            let ws = libc::winsize {
                                ws_row: rows,
                                ws_col: cols,
                                ws_xpixel: fb.width.min(u16::MAX as u32) as u16,
                                ws_ypixel: fb.height.min(u16::MAX as u32) as u16,
                            };
                            let _ = unsafe {
                                libc::ioctl(pty_writer.as_raw_fd(), libc::TIOCSWINSZ as _, &ws)
                            };
                            fb.invalidate_cache();
                            need_redraw = true;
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
    let _ = unsafe { libc::fcntl(master_fd, libc::F_SETFD, libc::FD_CLOEXEC) };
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
            // Reset job-control and terminal signals to default so interactive
            // shells (bash, zsh, fish) get clean Ctrl+C / Ctrl+Z / fg / bg behavior.
            for sig in [
                libc::SIGPIPE,
                libc::SIGINT,
                libc::SIGQUIT,
                libc::SIGTSTP,
                libc::SIGTTIN,
                libc::SIGTTOU,
                libc::SIGCHLD,
            ] {
                libc::signal(sig, libc::SIG_DFL);
            }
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

    #[test]
    fn test_visible_cursor_rendering_honors_dectcem_and_scrollback() {
        let mut parser = vt100::Parser::new(
            std::num::NonZeroU16::new(5).unwrap(),
            std::num::NonZeroU16::new(20).unwrap(),
            10,
        );
        parser.process(b"hello");
        let area = Rect::new(0, 0, 20, 5);

        // Live view with cursor visible -> block cursor at (row 0, col 5)
        let buf = build_vt100_frame_buffer(parser.screen(), area, Color::Black, 0, 0);
        assert_eq!(buf[(5, 0)].bg, Color::White);
        assert_eq!(buf[(5, 0)].fg, Color::Black);

        // DECTCEM hide cursor (`?25l`) -> no block cursor drawn
        parser.process(b"\x1b[?25l");
        let buf_hidden = build_vt100_frame_buffer(parser.screen(), area, Color::Black, 0, 0);
        assert_eq!(buf_hidden[(5, 0)].bg, Color::Reset);

        // Re-show cursor (`?25h`), then view scrollback -> cursor hidden + badge shown
        parser.process(b"\x1b[?25h");
        let buf_sb = build_vt100_frame_buffer(parser.screen(), area, Color::Black, 2, 5);
        assert_eq!(buf_sb[(5, 0)].bg, Color::Reset);
        let row0: String = (0..20).map(|c| buf_sb[(c, 0)].symbol()).collect();
        assert!(
            row0.contains("SCROLL -2/5"),
            "expected scrollback badge in row 0, got: {row0:?}"
        );

        // Same fg/bg cell (e.g. Black on Black) still gets a visible high-contrast cursor
        parser.process(b"\x1b[30;40m ");
        parser.process(b"\x08"); // move cursor back onto the Black-on-Black cell
        let buf_same = build_vt100_frame_buffer(parser.screen(), area, Color::Black, 0, 0);
        let (cr, cc) = parser.screen().cursor_position();
        assert_ne!(buf_same[(cc, cr)].fg, buf_same[(cc, cr)].bg);
    }

    #[test]
    fn test_alt_screen_image_isolation_and_normal_scroll_clipping() {
        let mut store = KittyImageStore::new();
        let dummy_img = StoredKittyImage {
            image: PreconvertedFbImage {
                width: 16,
                height: 32,
                stride: 64,
                pixels: vec![0; 64 * 32],
            },
            rgba: None,
        };
        store.images.insert(1, dummy_img.clone());
        store.images.insert(2, dummy_img);

        // Place image 1 on normal screen at row 2 when total_normal_scrolls == 10
        let cmd1 = parse_kitty_apc(b"a=p,i=1");
        assert!(store.place_image(&cmd1, (2, 0), (8, 16), 10));

        // Switch to alternate screen and place image 2
        assert!(store.set_alternate_screen(true));
        assert!(store.build_overlays_for_view(10, 0, 16, 160).is_empty());
        let cmd2 = parse_kitty_apc(b"a=p,i=2");
        assert!(store.place_image(&cmd2, (0, 0), (8, 16), 10));
        assert_eq!(store.build_overlays_for_view(10, 0, 16, 160).len(), 1);

        // Alt-screen delete-all (`d=A`) must NOT wipe normal-screen image 1
        let del_all = parse_kitty_apc(b"a=d,d=A");
        assert!(store.handle_delete(&del_all, (0, 0), (8, 16)));
        assert!(store.images.contains_key(&1));
        assert!(!store.images.contains_key(&2));

        // Exit alternate screen -> normal-screen image 1 is still intact
        assert!(store.set_alternate_screen(false));
        let ov_live = store.build_overlays_for_view(10, 0, 16, 160);
        assert_eq!(ov_live.len(), 1);
        assert_eq!(ov_live[0].dst_y, 32); // row 2 * 16px

        // Scroll normal screen down by 3 rows (total_scrolls 10 -> 13):
        // image originally at y=32 moves up by 48px -> rel_y = -16, top 16px clipped
        let ov_scrolled = store.build_overlays_for_view(13, 0, 16, 160);
        assert_eq!(ov_scrolled.len(), 1);
        assert_eq!(ov_scrolled[0].dst_y, 0);
        assert_eq!(ov_scrolled[0].src_y, 16);
        assert_eq!(ov_scrolled[0].draw_h, 16);

        // User scrolls back 3 rows in scrollback -> image returns to y=32!
        let ov_sb = store.build_overlays_for_view(13, 3, 16, 160);
        assert_eq!(ov_sb.len(), 1);
        assert_eq!(ov_sb[0].dst_y, 32);
        assert_eq!(ov_sb[0].src_y, 0);
        assert_eq!(ov_sb[0].draw_h, 32);

        // Evicting past row 15 removes image 1 (bottom_px = (10*16) + 32 + 32 = 224 <= 15*16 = 240)
        store.evict_scrolled_normal_placements(15, 16);
        assert!(store.placements.is_empty());
        assert!(store.images.is_empty());
    }

    #[test]
    fn test_input_mode_reset_on_decstr_ris_and_alt_exit() {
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

        let _ = proc.process(
            b"\x1b[?1000;1006;2004;2026h",
            metrics,
            |_| (0, 0),
            &mut modes,
        );
        assert!(modes.wants_mouse());
        assert!(modes.bracketed_paste);
        assert!(modes.synchronized_output);

        // Soft reset (`DECSTR`: CSI ! p) clears all transient modes
        let _ = proc.process(b"\x1b[!p", metrics, |_| (0, 0), &mut modes);
        assert!(!modes.wants_mouse());
        assert!(!modes.bracketed_paste);
        assert!(!modes.synchronized_output);

        // Re-enable then hard reset (`RIS`: ESC c)
        let _ = proc.process(b"\x1b[?1003;2004h", metrics, |_| (0, 0), &mut modes);
        assert!(modes.wants_mouse());
        let _ = proc.process(b"\x1bc", metrics, |_| (0, 0), &mut modes);
        assert!(!modes.wants_mouse());
        assert!(!modes.bracketed_paste);
    }

    #[test]
    fn test_leader_key_interceptor_chord_and_double_tap_passthrough() {
        let cfg = ShortcutsConfig {
            leader_key: "ctrl+space".to_string(),
            leader_timeout_ms: 2000,
            show_leader_hint: true,
            shortcuts: vec![
                ShortcutEntry {
                    key: "<leader> e".to_string(),
                    description: "Editor".to_string(),
                    r#type: bashmenu_core::MenuItemType::Builtin,
                    action: Some("{editor}".to_string()),
                    enabled: true,
                    ..Default::default()
                },
                ShortcutEntry {
                    key: "F1".to_string(),
                    description: "Help".to_string(),
                    r#type: bashmenu_core::MenuItemType::Builtin,
                    action: Some("{help}".to_string()),
                    enabled: true,
                    ..Default::default()
                },
            ],
        };
        let mut leader = LeaderKeyInterceptor::new(Some(cfg));

        // 1. Plain non-leader keys (even bound direct keys like F1) pass straight to shell/TUI
        assert_eq!(
            leader.handle_key(KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE)),
            LeaderAction::PassThrough
        );

        // 2. First Ctrl+Space activates pending mode
        let ctrl_space = KeyEvent::new(KeyCode::Char(' '), KeyModifiers::CONTROL);
        assert_eq!(
            leader.handle_key(ctrl_space),
            LeaderAction::PendingActivated
        );
        assert!(leader.is_pending());

        // 3. Second Ctrl+Space triggers double-tap passthrough to child app
        assert_eq!(
            leader.handle_key(ctrl_space),
            LeaderAction::DoubleTapForward
        );
        assert!(!leader.is_pending());

        // 4. Ctrl+Space then 'e' launches bound shortcut
        assert_eq!(
            leader.handle_key(ctrl_space),
            LeaderAction::PendingActivated
        );
        match leader.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE)) {
            LeaderAction::Launch(entry) => {
                assert_eq!(entry.action.as_deref(), Some("{editor}"));
            }
            other => panic!("expected Launch, got {other:?}"),
        }
        assert!(!leader.is_pending());

        // 5. Ctrl+Space then Esc cancels cleanly
        assert_eq!(
            leader.handle_key(ctrl_space),
            LeaderAction::PendingActivated
        );
        assert_eq!(
            leader.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
            LeaderAction::Cancelled
        );
        assert!(!leader.is_pending());

        // 6. KeyCode::Null / Ctrl+'\0' encode to NUL (0x00) for double-tap passthrough on TTYs
        assert_eq!(
            encode_child_key_event(KeyEvent::new(KeyCode::Null, KeyModifiers::NONE), false),
            Some(vec![0x00])
        );
        assert_eq!(
            encode_child_key_event(
                KeyEvent::new(KeyCode::Char('\0'), KeyModifiers::CONTROL),
                false
            ),
            Some(vec![0x00])
        );
    }

    #[test]
    fn test_raw_leader_scanner_desktop_pty_proxy() {
        let cfg = ShortcutsConfig {
            leader_key: "Ctrl+Space".to_string(),
            leader_timeout_ms: 2000,
            show_leader_hint: true,
            shortcuts: vec![ShortcutEntry {
                key: "<leader> c".to_string(),
                description: "Calculator".to_string(),
                r#type: bashmenu_core::MenuItemType::Builtin,
                action: Some("{calculator}".to_string()),
                enabled: true,
                ..Default::default()
            }],
        };
        let mut scanner = RawLeaderScanner::new(cfg);

        // 1. Plain input + SGR mouse sequence pass through byte-for-byte untouched
        let plain = b"ls -la\r\x1b[<0;12;5M";
        let out = scanner.feed(plain);
        assert_eq!(out.forward_to_pty, plain);
        assert!(out.launch_shortcuts.is_empty());
        assert!(!out.hint_visible);

        // 2. Legacy NUL (0x00) activates leader pending, then 'c' launches Calculator
        let out1 = scanner.feed(&[0x00]);
        assert!(out1.forward_to_pty.is_empty());
        assert!(out1.hint_visible);
        let out2 = scanner.feed(b"c");
        assert!(out2.forward_to_pty.is_empty());
        assert!(!out2.hint_visible);
        assert_eq!(out2.launch_shortcuts.len(), 1);
        assert_eq!(
            out2.launch_shortcuts[0].action.as_deref(),
            Some("{calculator}")
        );

        // 3. Ghostty/Kitty CSI-u Ctrl+Space split across two reads + double-tap forwards verbatim
        let split1 = scanner.feed(b"\x1b[32;");
        assert!(split1.forward_to_pty.is_empty());
        assert!(scanner.has_buffered_prefix());
        let split2 = scanner.feed(b"5u");
        assert!(split2.hint_visible);
        let dt = scanner.feed(b"\x1b[32;5u");
        assert!(!dt.hint_visible);
        assert_eq!(dt.forward_to_pty, b"\x1b[32;5u");
        assert!(dt.launch_shortcuts.is_empty());

        // 4. Standalone Esc cancels pending cleanly once escape prefix timeout elapses
        let p = scanner.feed(&[0x00]);
        assert!(p.hint_visible);
        let c1 = scanner.feed(&[0x1b]);
        assert!(scanner.has_buffered_prefix());
        assert!(c1.forward_to_pty.is_empty());
        let c2 = scanner.flush_stale_prefix();
        assert!(!c2.hint_visible);
        assert!(c2.forward_to_pty.is_empty());
        assert!(c2.launch_shortcuts.is_empty());

        // 5. Bare Esc in idle mode flushes verbatim after stale prefix timeout
        let esc = scanner.feed(&[0x1b]);
        assert!(esc.forward_to_pty.is_empty());
        assert!(scanner.has_buffered_prefix());
        assert_eq!(scanner.flush_stale_prefix().forward_to_pty, vec![0x1b]);

        // 6. Kitty/Ghostty CSI-u key-release (:3u) after press (:1u) must NOT fire DoubleTapForward
        let press = scanner.feed(b"\x1b[32;5:1u");
        assert!(press.hint_visible);
        let release = scanner.feed(b"\x1b[32;5:3u");
        assert!(release.hint_visible);
        assert!(release.forward_to_pty.is_empty());
        assert!(release.launch_shortcuts.is_empty());
        let chord = scanner.feed(b"c");
        assert!(!chord.hint_visible);
        assert_eq!(chord.launch_shortcuts.len(), 1);
    }
}

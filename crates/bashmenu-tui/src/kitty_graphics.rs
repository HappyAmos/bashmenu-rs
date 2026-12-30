//! Full-resolution terminal background wallpaper rendering via the
//! **Kitty Graphics Protocol** (supported by Kitty, Ghostty, and WezTerm).
//!
//! Renders the configured wallpaper image behind the TUI text layer (`z=-1`)
//! using PNG-encoded base64 APC chunks (`\x1b_G...;\x1b\\`). Menu background
//! cells with `Color::Reset` become transparent so crisp vector text and Nerd
//! Fonts float directly over the full-resolution image, while modals, toasts,
//! and highlight bars remain opaque on top.

use crate::clipboard::base64_encode;
use crate::wallpaper::{
    blend_rgb_towards, cell_rect_to_pixel_bounds, color_to_rgb, gradient_cache_key,
    render_gradient_image, resolve_wallpaper_path, scale_image, TintRegion,
};
use bashmenu_core::{BackgroundSource, WallpaperConfig};
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ExtendedColorType, ImageEncoder, Rgb, RgbImage};
use ratatui::style::Color;
use std::collections::VecDeque;
use std::io::{self, Write};

/// Fixed Kitty Graphics Protocol image/placement ID reserved for the wallpaper.
pub const KITTY_WALLPAPER_IMAGE_ID: u32 = 1;

/// Kitty Graphics Protocol z-index below `INT32_MIN / 2` (`-1073741824`) so
/// Kitty draws the wallpaper *below* non-default cell background colors.
/// Cells with `Color::Reset` remain transparent over the photo, while modals,
/// toasts, and highlight bars stay 100% solid and opaque on top.
pub const KITTY_WALLPAPER_Z_INDEX: i32 = -1_073_741_825;

/// Maximum base64 payload bytes per Kitty Graphics Protocol chunk (spec limit: 4096).
const KITTY_CHUNK_SIZE: usize = 4096;

/// Maximum number of pre-encoded Kitty Graphics APC wallpaper payloads cached
/// in memory across differing tint layouts (e.g. Main Menu vs shorter submenus).
const KITTY_WALLPAPER_SEQ_CACHE_CAP: usize = 8;

/// Pure helper evaluating whether the terminal environment supports the
/// Kitty Graphics Protocol without mutating global state.
pub fn evaluate_kitty_graphics_env(
    term: Option<&str>,
    term_program: Option<&str>,
    kitty_window_id: Option<&str>,
    ghostty_resources_dir: Option<&str>,
    disable_flag: bool,
    is_linux_console: bool,
) -> bool {
    if disable_flag || is_linux_console {
        return false;
    }
    if kitty_window_id.is_some_and(|v| !v.trim().is_empty()) {
        return true;
    }
    if ghostty_resources_dir.is_some_and(|v| !v.trim().is_empty()) {
        return true;
    }
    if let Some(t) = term {
        let lower = t.trim().to_ascii_lowercase();
        if lower.contains("kitty") || lower.contains("ghostty") {
            return true;
        }
    }
    if let Some(tp) = term_program {
        let lower = tp.trim().to_ascii_lowercase();
        if lower == "ghostty" || lower == "wezterm" || lower == "kitty" {
            return true;
        }
    }
    false
}

/// Returns `true` if the current terminal emulator supports the Kitty Graphics
/// Protocol (Kitty, Ghostty, or WezTerm) and `BASHMENU_KITTY_GRAPHICS_DISABLE`
/// is not set to `"1"`.
pub fn supports_kitty_graphics() -> bool {
    let disable = std::env::var("BASHMENU_KITTY_GRAPHICS_DISABLE").as_deref() == Ok("1");
    let is_console = crate::framebuffer::is_linux_console();
    let term = std::env::var("TERM").ok();
    let term_program = std::env::var("TERM_PROGRAM").ok();
    let kitty_wid = std::env::var("KITTY_WINDOW_ID").ok();
    let ghostty_dir = std::env::var("GHOSTTY_RESOURCES_DIR").ok();
    evaluate_kitty_graphics_env(
        term.as_deref(),
        term_program.as_deref(),
        kitty_wid.as_deref(),
        ghostty_dir.as_deref(),
        disable,
        is_console,
    )
}

/// Encodes `png_bytes` into a Kitty Graphics Protocol APC sequence that
/// transmits and displays the image at cell `(1, 1)` spanning `cols × rows`
/// behind all text (`z=-1`), using `q=2` quiet mode and `C=1` (no cursor move).
pub fn encode_kitty_wallpaper_sequence(png_bytes: &[u8], cols: u16, rows: u16) -> Vec<u8> {
    let b64 = base64_encode(png_bytes);
    let b64_bytes = b64.as_bytes();
    let mut out = Vec::with_capacity(b64_bytes.len() + 256);

    // Save cursor, move to top-left (1,1), emit chunked image, restore cursor.
    out.extend_from_slice(b"\x1b[s\x1b[1;1H");

    if b64_bytes.is_empty() {
        out.extend_from_slice(b"\x1b[u");
        return out;
    }

    let chunks: Vec<&[u8]> = b64_bytes.chunks(KITTY_CHUNK_SIZE).collect();
    let last_idx = chunks.len().saturating_sub(1);
    for (idx, chunk) in chunks.into_iter().enumerate() {
        let more = if idx < last_idx { 1 } else { 0 };
        if idx == 0 {
            let header = format!(
                "\x1b_Ga=T,f=100,i={},p=1,z={},c={},r={},C=1,q=2,m={};",
                KITTY_WALLPAPER_IMAGE_ID, KITTY_WALLPAPER_Z_INDEX, cols, rows, more
            );
            out.extend_from_slice(header.as_bytes());
        } else {
            let header = format!("\x1b_Gm={},q=2;", more);
            out.extend_from_slice(header.as_bytes());
        }
        out.extend_from_slice(chunk);
        out.extend_from_slice(b"\x1b\\");
    }

    out.extend_from_slice(b"\x1b[u");
    out
}

/// Returns the Kitty Graphics Protocol escape sequence that deletes the
/// background wallpaper image (id [`KITTY_WALLPAPER_IMAGE_ID`]).
pub fn kitty_delete_wallpaper_sequence() -> &'static [u8] {
    b"\x1b_Ga=d,d=i,i=1,q=2\x1b\\"
}

/// Transmits `png_bytes` into Kitty's image cache under `image_id` (`a=t`)
/// without displaying it yet, so subsequent scroll placements only send a
/// tiny `a=p` command with zero re-upload.
pub fn encode_kitty_transmit_png(image_id: u32, png_bytes: &[u8]) -> Vec<u8> {
    let b64 = base64_encode(png_bytes);
    let b64_bytes = b64.as_bytes();
    if b64_bytes.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(b64_bytes.len() + 128);
    let chunks: Vec<&[u8]> = b64_bytes.chunks(KITTY_CHUNK_SIZE).collect();
    let last_idx = chunks.len().saturating_sub(1);
    for (idx, chunk) in chunks.into_iter().enumerate() {
        let more = if idx < last_idx { 1 } else { 0 };
        if idx == 0 {
            let header = format!("\x1b_Ga=t,f=100,i={},q=2,m={};", image_id, more);
            out.extend_from_slice(header.as_bytes());
        } else {
            let header = format!("\x1b_Gm={},q=2;", more);
            out.extend_from_slice(header.as_bytes());
        }
        out.extend_from_slice(chunk);
        out.extend_from_slice(b"\x1b\\");
    }
    out
}

/// Places an already-transmitted Kitty image (`image_id`) at 1-based terminal
/// coordinates `(screen_row, screen_col)` with source vertical crop
/// `(crop_y, crop_h)` spanning `(cols, rows)` terminal cells (`C=1`, `q=2`).
#[allow(clippy::too_many_arguments)]
pub fn encode_kitty_place_cropped(
    image_id: u32,
    screen_row_1based: u16,
    screen_col_1based: u16,
    crop_y: u32,
    crop_h: u32,
    img_w: u32,
    cols: u16,
    rows: u16,
) -> Vec<u8> {
    format!(
        "\x1b[s\x1b[{};{}H\x1b_Ga=p,i={},p=1,x=0,y={},w={},h={},c={},r={},C=1,q=2\x1b\\\x1b[u",
        screen_row_1based.max(1),
        screen_col_1based.max(1),
        image_id,
        crop_y,
        img_w.max(1),
        crop_h.max(1),
        cols.max(1),
        rows.max(1),
    )
    .into_bytes()
}

/// Deletes all currently visible Kitty image placements on screen while keeping
/// uploaded PNG data cached in Kitty's memory (lowercase `d=a`).
pub fn kitty_clear_placements_sequence() -> &'static [u8] {
    b"\x1b_Ga=d,d=a,q=2\x1b\\"
}

/// Deletes all Kitty image placements AND frees all uploaded image data from
/// Kitty's memory (uppercase `d=A`).
pub fn kitty_free_all_images_sequence() -> &'static [u8] {
    b"\x1b_Ga=d,d=A,q=2\x1b\\"
}

/// Queries the terminal's cell pixel dimensions `(cell_w_px, cell_h_px)`,
/// falling back to `(10, 20)` when the terminal does not report pixel size.
pub fn query_terminal_cell_pixel_size() -> (u32, u32) {
    if let Ok(ws) = crossterm::terminal::window_size() {
        if ws.width > 0 && ws.height > 0 && ws.columns > 0 && ws.rows > 0 {
            let cw = ((ws.width as u32) / (ws.columns as u32)).clamp(4, 64);
            let ch = ((ws.height as u32) / (ws.rows as u32)).clamp(8, 128);
            return (cw, ch);
        }
    }
    (10, 20)
}

/// Queries the terminal's pixel dimensions `(width_px, height_px)` for the
/// given `(cols, rows)` cell grid, falling back to `cols*10 × rows*20` (capped
/// at 1920×1080) when the terminal does not report pixel dimensions.
fn query_terminal_pixel_size(cols: u16, rows: u16) -> (u32, u32) {
    if let Ok(ws) = crossterm::terminal::window_size() {
        if ws.width > 0 && ws.height > 0 {
            return ((ws.width as u32).min(2560), (ws.height as u32).min(1440));
        }
    }
    let fallback_w = ((cols as u32).max(1) * 10).clamp(320, 1920);
    let fallback_h = ((rows as u32).max(1) * 20).clamp(200, 1080);
    (fallback_w, fallback_h)
}

/// Cache-key representation of a [`TintRegion`]: `(x, y, width, height, rgb, opacity)`.
type TintCacheKey = (u16, u16, u16, u16, (u8, u8, u8), u8);

/// Cache key for the scaled + opacity-blended base wallpaper image (independent
/// of per-frame tint regions so menu height changes never re-decode or rescale).
#[derive(Debug, Clone, PartialEq, Eq)]
struct KittyWallpaperBaseKey {
    image_path: String,
    pixel_w: u32,
    pixel_h: u32,
    theme_bg_rgb: (u8, u8, u8),
    opacity_milli: u32,
    scaling: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct KittyWallpaperCacheKey {
    base: KittyWallpaperBaseKey,
    cols: u16,
    rows: u16,
    tints: Vec<TintCacheKey>,
}

/// Blends cell-coordinate [`TintRegion`]s directly onto a full-resolution RGB
/// wallpaper image so translucent section/cell tints remain visible behind
/// `Color::Reset` terminal text.
pub fn apply_tints_to_rgb_image(img: &mut RgbImage, cols: u16, rows: u16, tints: &[TintRegion]) {
    if tints.is_empty() || cols == 0 || rows == 0 {
        return;
    }
    let w = img.width();
    let h = img.height();

    for region in tints {
        if region.opacity == 0 {
            continue;
        }
        let Some((px0, py0, px1, py1)) = cell_rect_to_pixel_bounds(region.rect, cols, rows, w, h)
        else {
            continue;
        };
        let tint_rgb = color_to_rgb(region.color);
        for y in py0..py1 {
            for x in px0..px1 {
                let p = img.get_pixel(x, y);
                let (r, g, b) = blend_rgb_towards((p[0], p[1], p[2]), tint_rgb, region.opacity);
                img.put_pixel(x, y, Rgb([r, g, b]));
            }
        }
    }
}

/// Stateful Kitty Graphics Protocol wallpaper cache and emitter owned by
/// [`crate::TerminalGuard`].
#[derive(Debug, Default)]
pub struct KittyWallpaperState {
    /// Active wallpaper configuration, if enabled.
    config: Option<WallpaperConfig>,
    /// Theme background color used for opacity pre-blending.
    theme_bg: Color,
    /// Per-frame background tint regions blended into the uploaded PNG.
    tints: Vec<TintRegion>,
    /// Cache key of the last successfully uploaded Kitty wallpaper.
    uploaded_key: Option<KittyWallpaperCacheKey>,
    /// Cached scaled + global-opacity-blended wallpaper image (before tints),
    /// so submenu height/tint changes never re-read or rescale from disk.
    base_image: Option<(KittyWallpaperBaseKey, RgbImage)>,
    /// LRU cache of pre-encoded Kitty Graphics APC sequences (most-recent at
    /// front), preserved across `clear()` so suspend/resume and submenu switches
    /// between different tint layouts avoid re-encoding PNGs.
    cached_seqs: VecDeque<(KittyWallpaperCacheKey, Vec<u8>)>,
    /// Whether an image is currently placed on the terminal screen.
    is_displayed: bool,
    /// `(cols, rows, pixel_w, pixel_h)` of the last successful sync when
    /// `config`, `theme_bg`, and `tints` have not changed since.
    last_sync_dims: Option<(u16, u16, u32, u32)>,
}

impl KittyWallpaperState {
    /// Creates an empty Kitty wallpaper state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns `true` if a Kitty wallpaper is currently configured and enabled.
    pub fn is_enabled(&self) -> bool {
        self.config
            .as_ref()
            .is_some_and(|c| !matches!(c.effective_pixel_mode_source(), BackgroundSource::None))
    }

    /// Returns `true` if a Kitty wallpaper is currently displayed on screen.
    pub fn has_active_wallpaper(&self) -> bool {
        self.is_displayed && self.is_enabled()
    }

    /// Updates the desired wallpaper configuration and theme background color.
    /// Does not write to stdout until [`Self::sync_to_writer`] is called.
    pub fn set_config(&mut self, config: Option<WallpaperConfig>, theme_bg: Color) {
        self.config = config;
        self.theme_bg = theme_bg;
        self.last_sync_dims = None;
    }

    /// Updates the active background [`TintRegion`]s baked into the uploaded
    /// Kitty wallpaper PNG on the next [`Self::sync_to_writer`] call.
    pub fn set_tints(&mut self, tints: &[TintRegion]) {
        if self.tints.as_slice() != tints {
            self.tints.clear();
            self.tints.extend_from_slice(tints);
            self.last_sync_dims = None;
        }
    }

    /// Marks the uploaded image as needing re-upload (e.g. after terminal
    /// suspend/resume).
    pub fn invalidate(&mut self) {
        self.uploaded_key = None;
        self.base_image = None;
        self.cached_seqs.clear();
        self.is_displayed = false;
        self.last_sync_dims = None;
    }

    /// Deletes any displayed Kitty wallpaper image from `writer`.
    pub fn clear<W: Write>(&mut self, writer: &mut W) {
        if self.is_displayed {
            let _ = writer.write_all(kitty_delete_wallpaper_sequence());
            self.is_displayed = false;
            self.uploaded_key = None;
        }
        self.last_sync_dims = None;
    }

    /// Ensures the terminal's `z=-1` Kitty wallpaper matches the current
    /// configuration and `(cols, rows)` dimensions, uploading only on change.
    pub fn sync_to_writer<W: Write>(&mut self, writer: &mut W, cols: u16, rows: u16) {
        if cols == 0 || rows == 0 {
            return;
        }
        let (pixel_w, pixel_h) = query_terminal_pixel_size(cols, rows);
        if self.is_displayed && self.last_sync_dims == Some((cols, rows, pixel_w, pixel_h)) {
            return;
        }

        let Some(ref cfg) = self.config else {
            self.clear(writer);
            return;
        };
        if !cfg.enabled {
            self.clear(writer);
            return;
        }
        let theme_bg_rgb = if self.theme_bg == Color::Reset {
            (0, 0, 0)
        } else {
            color_to_rgb(self.theme_bg)
        };

        enum ResolvedKittySource {
            Image(String),
            Gradient(bashmenu_core::GradientConfig),
        }

        let source_kind = match cfg.effective_pixel_mode_source() {
            BackgroundSource::None => {
                self.clear(writer);
                return;
            }
            BackgroundSource::Gradient(grad) => ResolvedKittySource::Gradient(grad),
            BackgroundSource::Image(img_str) => {
                let Some(resolved_path) = resolve_wallpaper_path(img_str) else {
                    self.clear(writer);
                    return;
                };
                ResolvedKittySource::Image(resolved_path.to_string_lossy().to_string())
            }
        };

        let (op, op_milli, scaling, image_path_key) = match &source_kind {
            ResolvedKittySource::Gradient(grad) => (
                1.0_f32,
                1000_u32,
                "gradient".to_string(),
                gradient_cache_key(grad),
            ),
            ResolvedKittySource::Image(path_str) => {
                let op = cfg.opacity.clamp(0.0, 1.0);
                (
                    op,
                    (op * 1000.0).round() as u32,
                    cfg.scaling.to_ascii_lowercase(),
                    path_str.clone(),
                )
            }
        };

        let tint_key: Vec<TintCacheKey> = self
            .tints
            .iter()
            .filter(|t| t.opacity > 0 && t.rect.width > 0 && t.rect.height > 0)
            .map(|t| {
                (
                    t.rect.x,
                    t.rect.y,
                    t.rect.width,
                    t.rect.height,
                    color_to_rgb(t.color),
                    t.opacity,
                )
            })
            .collect();

        let base_key = KittyWallpaperBaseKey {
            image_path: image_path_key,
            pixel_w,
            pixel_h,
            theme_bg_rgb,
            opacity_milli: op_milli,
            scaling: scaling.clone(),
        };

        let key = KittyWallpaperCacheKey {
            base: base_key.clone(),
            cols,
            rows,
            tints: tint_key,
        };

        if self.is_displayed && self.uploaded_key.as_ref() == Some(&key) {
            self.last_sync_dims = Some((cols, rows, pixel_w, pixel_h));
            return;
        }

        if let Some(hit_idx) = self.cached_seqs.iter().position(|(k, _)| k == &key) {
            if let Some((cached_key, seq)) = self.cached_seqs.remove(hit_idx) {
                let _ = writer.write_all(&seq);
                let _ = writer.flush();
                self.cached_seqs.push_front((cached_key, seq));
                self.uploaded_key = Some(key);
                self.is_displayed = true;
                self.last_sync_dims = Some((cols, rows, pixel_w, pixel_h));
                return;
            }
        }

        let mut scaled = match self.base_image.as_ref() {
            Some((cached_base_key, img)) if cached_base_key == &base_key => img.clone(),
            _ => {
                let img = match &source_kind {
                    ResolvedKittySource::Gradient(grad) => {
                        render_gradient_image(pixel_w, pixel_h, grad)
                    }
                    ResolvedKittySource::Image(path_str) => {
                        let Ok(dyn_img) = image::open(path_str) else {
                            self.clear(writer);
                            return;
                        };
                        let raw_rgb = dyn_img.to_rgb8();
                        let mut img =
                            scale_image(&raw_rgb, pixel_w, pixel_h, &scaling, theme_bg_rgb);

                        if op_milli < 1000 {
                            let inv_op = 1.0 - op;
                            let (bg_r, bg_g, bg_b) = (
                                theme_bg_rgb.0 as f32,
                                theme_bg_rgb.1 as f32,
                                theme_bg_rgb.2 as f32,
                            );
                            for y in 0..img.height() {
                                for x in 0..img.width() {
                                    let p = img.get_pixel(x, y);
                                    let r = ((p[0] as f32) * op + bg_r * inv_op)
                                        .round()
                                        .clamp(0.0, 255.0)
                                        as u8;
                                    let g = ((p[1] as f32) * op + bg_g * inv_op)
                                        .round()
                                        .clamp(0.0, 255.0)
                                        as u8;
                                    let b = ((p[2] as f32) * op + bg_b * inv_op)
                                        .round()
                                        .clamp(0.0, 255.0)
                                        as u8;
                                    img.put_pixel(x, y, Rgb([r, g, b]));
                                }
                            }
                        }
                        img
                    }
                };

                self.base_image = Some((base_key, img.clone()));
                img
            }
        };

        apply_tints_to_rgb_image(&mut scaled, cols, rows, &self.tints);

        let mut png_bytes = Vec::new();
        let encoder = PngEncoder::new_with_quality(
            &mut png_bytes,
            CompressionType::Fast,
            FilterType::NoFilter,
        );
        if encoder
            .write_image(
                scaled.as_raw(),
                scaled.width(),
                scaled.height(),
                ExtendedColorType::Rgb8,
            )
            .is_err()
        {
            return;
        }

        let seq = encode_kitty_wallpaper_sequence(&png_bytes, cols, rows);
        let _ = writer.write_all(&seq);
        let _ = writer.flush();
        self.cached_seqs.push_front((key.clone(), seq));
        while self.cached_seqs.len() > KITTY_WALLPAPER_SEQ_CACHE_CAP {
            self.cached_seqs.pop_back();
        }
        self.uploaded_key = Some(key);
        self.is_displayed = true;
        self.last_sync_dims = Some((cols, rows, pixel_w, pixel_h));
    }
}

/// Convenience helper returning `io::Result<()>` for writing delete sequence.
pub fn write_kitty_delete<W: Write>(writer: &mut W) -> io::Result<()> {
    writer.write_all(kitty_delete_wallpaper_sequence())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_evaluate_kitty_graphics_env_detection() {
        assert!(evaluate_kitty_graphics_env(
            Some("xterm-kitty"),
            None,
            Some("1"),
            None,
            false,
            false
        ));
        assert!(evaluate_kitty_graphics_env(
            Some("xterm-256color"),
            Some("ghostty"),
            None,
            None,
            false,
            false
        ));
        assert!(evaluate_kitty_graphics_env(
            Some("xterm-256color"),
            Some("WezTerm"),
            None,
            None,
            false,
            false
        ));
        // Plain gnome-terminal / xterm must NOT enable Kitty Graphics Protocol
        assert!(!evaluate_kitty_graphics_env(
            Some("xterm-256color"),
            Some("gnome-terminal"),
            None,
            None,
            false,
            false
        ));
        // Disable flag and Linux console always force false
        assert!(!evaluate_kitty_graphics_env(
            Some("xterm-kitty"),
            Some("kitty"),
            Some("1"),
            None,
            true,
            false
        ));
        assert!(!evaluate_kitty_graphics_env(
            Some("xterm-kitty"),
            Some("kitty"),
            Some("1"),
            None,
            false,
            true
        ));
    }

    #[test]
    fn test_encode_kitty_wallpaper_sequence_single_and_multi_chunk() {
        let small = vec![1u8, 2, 3, 4];
        let seq = String::from_utf8(encode_kitty_wallpaper_sequence(&small, 100, 40)).unwrap();
        assert!(seq.starts_with(
            "\x1b[s\x1b[1;1H\x1b_Ga=T,f=100,i=1,p=1,z=-1073741825,c=100,r=40,C=1,q=2,m=0;"
        ));
        assert!(seq.ends_with("\x1b\\\x1b[u"));

        // Multi-chunk (> 4096 base64 bytes -> > 3072 raw bytes)
        let large = vec![0xABu8; 4000];
        let seq_large =
            String::from_utf8(encode_kitty_wallpaper_sequence(&large, 120, 45)).unwrap();
        assert!(seq_large.contains("m=1;"));
        assert!(seq_large.contains("\x1b_Gm=0,q=2;"));
        assert!(seq_large.ends_with("\x1b\\\x1b[u"));
    }

    #[test]
    fn test_kitty_delete_sequence() {
        assert_eq!(
            kitty_delete_wallpaper_sequence(),
            b"\x1b_Ga=d,d=i,i=1,q=2\x1b\\"
        );
        assert_eq!(
            kitty_clear_placements_sequence(),
            b"\x1b_Ga=d,d=a,q=2\x1b\\"
        );
        assert_eq!(kitty_free_all_images_sequence(), b"\x1b_Ga=d,d=A,q=2\x1b\\");
    }

    #[test]
    fn test_encode_kitty_transmit_and_place_cropped() {
        let tx = String::from_utf8(encode_kitty_transmit_png(100, &[1, 2, 3, 4])).unwrap();
        assert!(tx.starts_with("\x1b_Ga=t,f=100,i=100,q=2,m=0;"));
        assert!(tx.ends_with("\x1b\\"));

        let pl =
            String::from_utf8(encode_kitty_place_cropped(100, 3, 1, 40, 120, 400, 40, 6)).unwrap();
        assert_eq!(
            pl,
            "\x1b[s\x1b[3;1H\x1b_Ga=p,i=100,p=1,x=0,y=40,w=400,h=120,c=40,r=6,C=1,q=2\x1b\\\x1b[u"
        );
    }

    #[test]
    fn test_kitty_wallpaper_sync_reuploads_on_maximize_resize() {
        let img_path = std::env::temp_dir().join(format!(
            "bashmenu_kitty_resize_test_{}.png",
            std::process::id()
        ));
        let img = image::RgbImage::from_pixel(16, 16, Rgb([10, 40, 90]));
        img.save(&img_path).expect("save test wallpaper");

        let mut state = KittyWallpaperState::new();
        state.set_config(
            Some(WallpaperConfig {
                enabled: true,
                image: Some(img_path.to_string_lossy().to_string()),
                opacity: 1.0,
                scaling: "fill".to_string(),
                mode: Some("image".to_string()),
                ..Default::default()
            }),
            Color::Black,
        );

        let mut out1 = Vec::new();
        state.sync_to_writer(&mut out1, 80, 24);
        let s1 = String::from_utf8(out1).unwrap();
        assert!(s1.contains("c=80,r=24,"), "initial upload must match 80x24");

        // Same size -> cached no-op
        let mut out_noop = Vec::new();
        state.sync_to_writer(&mut out_noop, 80, 24);
        assert!(out_noop.is_empty(), "unchanged size must not re-upload");

        // Maximize to 220x60 -> must re-upload with new cell dimensions
        let mut out2 = Vec::new();
        state.sync_to_writer(&mut out2, 220, 60);
        let s2 = String::from_utf8(out2).unwrap();
        assert!(
            s2.contains("c=220,r=60,"),
            "maximized resize must re-upload wallpaper for 220x60"
        );

        let _ = std::fs::remove_file(&img_path);
    }

    #[test]
    fn test_apply_tints_to_rgb_image_and_cache_key_invalidation() {
        let mut img = RgbImage::from_pixel(20, 10, Rgb([200, 100, 50]));
        let tints = [TintRegion {
            rect: ratatui::layout::Rect::new(5, 0, 5, 10),
            color: Color::Rgb(0, 0, 0),
            opacity: 50,
        }];
        apply_tints_to_rgb_image(&mut img, 10, 10, &tints);
        assert_eq!(*img.get_pixel(0, 5), Rgb([200, 100, 50])); // untouched
        assert_eq!(*img.get_pixel(12, 5), Rgb([100, 50, 25])); // 50% darkened

        // Ensure set_tints invalidates KittyWallpaperState cache on change
        let tmp = std::env::temp_dir().join(format!(
            "bashmenu-kitty-tint-test-{}.png",
            std::process::id()
        ));
        img.save(&tmp).expect("save temp png");
        let mut state = KittyWallpaperState::new();
        state.set_config(
            Some(WallpaperConfig {
                enabled: true,
                image: Some(tmp.to_string_lossy().to_string()),
                scaling: "stretch".to_string(),
                opacity: 1.0,
                ..Default::default()
            }),
            Color::Black,
        );
        let mut out1 = Vec::new();
        state.sync_to_writer(&mut out1, 10, 10);
        assert!(!out1.is_empty());

        let mut out_cached = Vec::new();
        state.sync_to_writer(&mut out_cached, 10, 10);
        assert!(out_cached.is_empty());

        state.set_tints(&tints);
        let mut out_tinted = Vec::new();
        state.sync_to_writer(&mut out_tinted, 10, 10);
        assert!(!out_tinted.is_empty(), "changed tints must re-upload PNG");

        // Overwriting the file with invalid bytes then calling clear() +
        // sync_to_writer() must reuse the cached encoded Kitty sequence
        // without re-opening/decoding the image from disk.
        std::fs::write(&tmp, b"not-a-png").expect("corrupt temp png");
        let mut del_buf = Vec::new();
        state.clear(&mut del_buf);
        assert!(
            !del_buf.is_empty(),
            "clear() must emit Kitty delete sequence"
        );

        let mut out_reused = Vec::new();
        state.sync_to_writer(&mut out_reused, 10, 10);
        assert_eq!(
            out_reused, out_tinted,
            "sync_to_writer() after clear() must re-emit cached Kitty sequence"
        );

        // Switching to a brand-new tint layout while the disk file is corrupted
        // must reuse the cached scaled base_image without re-opening from disk.
        let tints_short = [TintRegion {
            rect: ratatui::layout::Rect::new(0, 0, 5, 4),
            color: Color::Rgb(0, 0, 0),
            opacity: 20,
        }];
        state.set_tints(&tints_short);
        let mut out_short = Vec::new();
        state.sync_to_writer(&mut out_short, 10, 10);
        assert!(
            !out_short.is_empty(),
            "new tint layout must synthesize from cached base_image without disk decode"
        );
        assert_ne!(out_short, out_tinted);

        // Switching back to the previous tint layout must hit the multi-entry
        // LRU cache and emit the exact same pre-encoded Kitty sequence.
        state.set_tints(&tints);
        let mut out_back = Vec::new();
        state.sync_to_writer(&mut out_back, 10, 10);
        assert_eq!(
            out_back, out_tinted,
            "returning to a previously visited tint layout must hit cached_seqs LRU"
        );

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn test_kitty_wallpaper_gradient_and_solid_clear() {
        let mut state = KittyWallpaperState::new();
        state.set_config(
            Some(WallpaperConfig {
                enabled: true,
                background_type: Some("gradient".to_string()),
                gradient: Some(bashmenu_core::GradientConfig {
                    start: "#112233".to_string(),
                    end: "#445566".to_string(),
                    direction: "diagonal".to_string(),
                    style: "scanlines".to_string(),
                }),
                ..Default::default()
            }),
            Color::Black,
        );
        assert!(state.is_enabled());
        let mut out = Vec::new();
        state.sync_to_writer(&mut out, 40, 20);
        assert!(
            !out.is_empty(),
            "gradient mode must emit Kitty APC sequence"
        );
        assert!(state.has_active_wallpaper());

        // Switching to Solid must clear the displayed Kitty wallpaper
        state.set_config(
            Some(WallpaperConfig {
                enabled: true,
                background_type: Some("solid".to_string()),
                ..Default::default()
            }),
            Color::Black,
        );
        assert!(!state.is_enabled());
        let mut clear_out = Vec::new();
        state.sync_to_writer(&mut clear_out, 40, 20);
        assert!(
            !clear_out.is_empty(),
            "solid mode must emit Kitty delete sequence"
        );
        assert!(!state.has_active_wallpaper());

        // Re-enable gradient, then switch to `renderer: ansi` -> must disable and emit delete APC
        state.set_config(
            Some(WallpaperConfig {
                enabled: true,
                background_type: Some("gradient".to_string()),
                gradient: Some(bashmenu_core::GradientConfig::default()),
                ..Default::default()
            }),
            Color::Black,
        );
        let mut out2 = Vec::new();
        state.sync_to_writer(&mut out2, 40, 20);
        assert!(state.has_active_wallpaper());

        state.set_config(
            Some(WallpaperConfig {
                enabled: true,
                background_type: Some("gradient".to_string()),
                gradient: Some(bashmenu_core::GradientConfig::default()),
                renderer: Some("ansi".to_string()),
                ..Default::default()
            }),
            Color::Black,
        );
        assert!(!state.is_enabled());
        let mut ansi_clear = Vec::new();
        state.sync_to_writer(&mut ansi_clear, 40, 20);
        assert!(
            !ansi_clear.is_empty(),
            "renderer: ansi must emit Kitty delete sequence to clear active pixel wallpaper"
        );
        assert!(!state.has_active_wallpaper());
    }
}

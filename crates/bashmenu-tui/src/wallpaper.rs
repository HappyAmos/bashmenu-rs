//! Half-block TrueColor wallpaper compositing engine.
//!
//! Provides background image loading, aspect-ratio scaling (cover, fit, stretch,
//! center, tile), color blending with theme backgrounds, and half-block (`▀`)
//! TrueColor compositing across Ratatui terminal buffers.

use crate::bbcode::parse_color;
use crate::style::{downsample_color_to_tier, ColorTier};
use bashmenu_core::{
    interpolate_placeholders, BackgroundSource, GradientConfig, MacroContext, WallpaperConfig,
};
use image::{imageops, Rgb, RgbImage};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Maximum proxy width (pixels) retained in memory for character-cell
/// wallpaper compositing (640x360 RGB8 is ~0.69 MiB vs ~25 MiB for 4K).
pub const WALLPAPER_PROXY_MAX_WIDTH: u32 = 640;
/// Maximum proxy height (pixels) retained in memory for character-cell
/// wallpaper compositing.
pub const WALLPAPER_PROXY_MAX_HEIGHT: u32 = 360;

/// Converts a Ratatui `Color` to an approximate RGB triplet `(r, g, b)`.
pub fn color_to_rgb(color: Color) -> (u8, u8, u8) {
    match color {
        Color::Rgb(r, g, b) => (r, g, b),
        Color::Indexed(idx) => indexed_to_rgb(idx),
        Color::Black => (0, 0, 0),
        Color::Red => (205, 0, 0),
        Color::Green => (0, 205, 0),
        Color::Yellow => (205, 205, 0),
        Color::Blue => (0, 0, 238),
        Color::Magenta => (205, 0, 205),
        Color::Cyan => (0, 205, 205),
        Color::Gray | Color::DarkGray => (128, 128, 128),
        Color::LightRed => (255, 0, 0),
        Color::LightGreen => (0, 255, 0),
        Color::LightYellow => (255, 255, 0),
        Color::LightBlue => (92, 92, 255),
        Color::LightMagenta => (255, 0, 255),
        Color::LightCyan => (0, 255, 255),
        Color::White => (229, 229, 229),
        Color::Reset => (15, 20, 32),
    }
}

/// Converts an 8-bit ANSI 256-color index to 24-bit TrueColor RGB.
fn indexed_to_rgb(idx: u8) -> (u8, u8, u8) {
    match idx {
        // Standard 16 colors
        0 => (0, 0, 0),
        1 => (128, 0, 0),
        2 => (0, 128, 0),
        3 => (128, 128, 0),
        4 => (0, 0, 128),
        5 => (128, 0, 128),
        6 => (0, 128, 128),
        7 => (192, 192, 192),
        8 => (128, 128, 128),
        9 => (255, 0, 0),
        10 => (0, 255, 0),
        11 => (255, 255, 0),
        12 => (0, 0, 255),
        13 => (255, 0, 255),
        14 => (0, 255, 255),
        15 => (255, 255, 255),
        // 6x6x6 color cube (indices 16..231)
        16..=231 => {
            let offset = idx - 16;
            let r_idx = (offset / 36) % 6;
            let g_idx = (offset / 6) % 6;
            let b_idx = offset % 6;
            let steps = [0u8, 95, 175, 215, 255, 255];
            (
                steps[r_idx as usize],
                steps[g_idx as usize],
                steps[b_idx as usize],
            )
        }
        // 24 grayscale steps (indices 232..255)
        232..=255 => {
            let gray = 8 + (idx - 232) * 10;
            (gray, gray, gray)
        }
    }
}

/// Resolves an image path by expanding placeholders, tildes, and relative directories.
pub fn resolve_wallpaper_path(path_str: &str) -> Option<PathBuf> {
    if path_str.trim().is_empty() {
        return None;
    }

    // Expand macros like {config_dir} if present
    let cfg = bashmenu_core::BashMenuConfig::default();
    let macro_ctx = MacroContext::new(&cfg).with_allow_command_macros(false);
    let expanded = interpolate_placeholders(path_str.trim(), &macro_ctx);

    // Expand ~ home directory
    let expanded_path = if let Some(rest) = expanded.strip_prefix("~/") {
        if let Ok(home) = std::env::var("HOME") {
            format!("{}/{}", home, rest)
        } else {
            expanded
        }
    } else {
        expanded
    };

    let p = Path::new(&expanded_path);
    if p.is_absolute() && p.is_file() {
        return Some(p.to_path_buf());
    }

    // Check candidate directories for relative paths, respecting runtime isolation mode
    let mut candidates = Vec::new();

    match bashmenu_core::get_runtime_path_mode() {
        bashmenu_core::RuntimePathMode::Repo { dev_dir } => {
            candidates.push(dev_dir.join(&expanded_path));
            candidates.push(dev_dir.join("defaults").join(&expanded_path));
        }
        bashmenu_core::RuntimePathMode::Local { config_dir } => {
            candidates.push(config_dir.join(&expanded_path));
        }
        bashmenu_core::RuntimePathMode::NoConfig { .. } => {
            return None;
        }
        bashmenu_core::RuntimePathMode::Standard => {
            candidates.push(bashmenu_core::get_user_config_dir().join(&expanded_path));
            candidates.push(PathBuf::from("/opt/bashmenu").join(&expanded_path));
            candidates.push(PathBuf::from("/usr/local/share/bashmenu").join(&expanded_path));
        }
    }

    candidates.into_iter().find(|cand| cand.is_file())
}

/// Pre-calculated TrueColor values for a single terminal cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WallpaperCell {
    /// Rendered glyph symbol (e.g. "▀" for halfblock, or quadrant characters
    /// like "▖", "▗", "▞")
    pub symbol: &'static str,
    /// Upper half-pixel or primary foreground color
    pub upper: Color,
    /// Lower half-pixel or secondary background color
    pub lower: Color,
    /// Blended average background color for overlaid characters
    pub avg_bg: Color,
}

impl WallpaperCell {
    /// Constructs a halfblock (`▀`) wallpaper cell with upper foreground
    /// and lower background.
    pub const fn new(upper: Color, lower: Color, avg_bg: Color) -> Self {
        Self {
            symbol: "▀",
            upper,
            lower,
            avg_bg,
        }
    }
}

/// 2D grid of pre-calculated wallpaper cell colors matching terminal dimensions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WallpaperGrid {
    /// Visual column width of the grid
    pub width: usize,
    /// Terminal row height of the grid
    pub height: usize,
    /// Linear buffer of cells indexed as `y * width + x`
    pub cells: Vec<WallpaperCell>,
}

impl WallpaperGrid {
    /// Get cell colors at terminal column `x` and row `y`.
    #[inline]
    pub fn get(&self, x: usize, y: usize) -> Option<&WallpaperCell> {
        if x < self.width && y < self.height {
            Some(&self.cells[y * self.width + x])
        } else {
            None
        }
    }
}

/// Composite cache lookup key matching texture dimensions, background color,
/// and scaling parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
struct CompositorCacheKey {
    /// Image source path or identifier
    image: String,
    /// Terminal viewport column width
    width: usize,
    /// Terminal viewport row height
    height: usize,
    /// RGB color components of the container theme background
    theme_bg_rgb: (u8, u8, u8),
    /// Fixed-point opacity factor representation
    opacity: u32,
    /// Wallpaper scaling algorithm ("cover", "stretch", "fit", "center", "tile")
    scaling: String,
    /// Color quantization step
    quantization: usize,
    /// Color clustering distance threshold
    clustering: usize,
    /// Rendering mode ("halfblock" or "quarterblock")
    mode: String,
    /// Terminal color capability tier
    color_tier: ColorTier,
}

/// Checks whether the current terminal/console environment supports Unicode quadrant blocks.
pub fn supports_quadrant_blocks() -> bool {
    // 1. Explicit environment variable override takes precedence
    if let Ok(val) = std::env::var("BASHMENU_QUADRANT_BLOCKS") {
        match val.trim().to_ascii_lowercase().as_str() {
            "0" | "false" | "off" | "no" => return false,
            "1" | "true" | "on" | "yes" => return true,
            _ => {}
        }
    }
    // 2. Linux VT consoles and basic dumb/vt terminals lack Unicode quadrant characters
    if let Ok(term) = std::env::var("TERM") {
        let t = term.trim().to_ascii_lowercase();
        if t == "linux" || t == "console" || t == "dumb" || t == "vt100" || t == "vt102" {
            return false;
        }
    }
    // 3. Explicitly non-UTF8 locale (POSIX/C)
    if let Ok(lang) = std::env::var("LC_ALL").or_else(|_| std::env::var("LANG")) {
        let l = lang.to_ascii_lowercase();
        if !l.is_empty() && (l == "c" || l == "posix") {
            return false;
        }
    }
    true
}

/// Parses a gradient color string (hex `#RRGGBB` / `#RGB` or named color) into RGB.
fn parse_gradient_rgb(spec: &str, fallback: (u8, u8, u8)) -> (u8, u8, u8) {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return fallback;
    }
    parse_color(trimmed).map(color_to_rgb).unwrap_or(fallback)
}

/// 4x4 cluster-dot halftone threshold matrix (values 0..15).
const HALFTONE_4X4: [[f32; 4]; 4] = [
    [12.0, 5.0, 6.0, 13.0],
    [4.0, 0.0, 1.0, 7.0],
    [11.0, 3.0, 2.0, 8.0],
    [15.0, 10.0, 9.0, 14.0],
];

/// Computes normalized gradient factor `t` in `[0.0, 1.0]` for `(x, y)` in a `w x h` grid.
#[inline]
fn gradient_t(x: u32, y: u32, w: u32, h: u32, direction: &str) -> f32 {
    let fx = if w <= 1 {
        0.0
    } else {
        x as f32 / (w - 1) as f32
    };
    let fy = if h <= 1 {
        0.0
    } else {
        y as f32 / (h - 1) as f32
    };
    match direction {
        "horizontal" => fx,
        "diagonal" => (fx + fy) * 0.5,
        "radial" => {
            let dx = (fx - 0.5) * 2.0;
            let dy = (fy - 0.5) * 2.0;
            (dx * dx + dy * dy).sqrt().min(1.0)
        }
        _ => fy, // "vertical" default
    }
}

/// Generates a procedural two-color gradient `RgbImage` of size `width x height`.
///
/// Supports directions `"vertical"`, `"horizontal"`, `"diagonal"`, and `"radial"`,
/// and styles `"smooth"`, `"dither"` (Floyd-Steinberg error diffusion),
/// `"halftone"` (4x4 cluster-dot matrix), and `"scanlines"` (CRT horizontal lines).
pub fn render_gradient_image(width: u32, height: u32, gradient: &GradientConfig) -> RgbImage {
    let w = width.max(1);
    let h = height.max(1);
    let c1 = parse_gradient_rgb(&gradient.start, (30, 41, 59));
    let c2 = parse_gradient_rgb(&gradient.end, (15, 23, 42));
    let dir = gradient.direction.trim().to_ascii_lowercase();
    let style = gradient.style.trim().to_ascii_lowercase();

    let mut img = RgbImage::new(w, h);

    if style == "dither" {
        // Floyd-Steinberg error-diffusion dithering between c1 and c2.
        let mut err_curr = vec![0.0_f32; w as usize];
        let mut err_next = vec![0.0_f32; w as usize];
        let p1 = Rgb([c1.0, c1.1, c1.2]);
        let p2 = Rgb([c2.0, c2.1, c2.2]);

        for y in 0..h {
            err_next.fill(0.0);
            for x in 0..w {
                let xi = x as usize;
                let t = gradient_t(x, y, w, h, &dir);
                let val = (t + err_curr[xi]).clamp(0.0, 1.0);
                let out = if val >= 0.5 { 1.0 } else { 0.0 };
                img.put_pixel(x, y, if out >= 0.5 { p2 } else { p1 });
                let err = val - out;
                if xi + 1 < w as usize {
                    err_curr[xi + 1] += err * (7.0 / 16.0);
                    err_next[xi + 1] += err * (1.0 / 16.0);
                }
                if xi > 0 {
                    err_next[xi - 1] += err * (3.0 / 16.0);
                }
                err_next[xi] += err * (5.0 / 16.0);
            }
            std::mem::swap(&mut err_curr, &mut err_next);
        }
        return img;
    }

    for y in 0..h {
        let scanline_dim = style == "scanlines" && (y % 2 == 1);
        for x in 0..w {
            let t = gradient_t(x, y, w, h, &dir);
            let rgb = match style.as_str() {
                "halftone" => {
                    let threshold = (HALFTONE_4X4[(y % 4) as usize][(x % 4) as usize] + 0.5) / 16.0;
                    if t >= threshold {
                        c2
                    } else {
                        c1
                    }
                }
                _ => {
                    // "smooth" or "scanlines"
                    let r = (c1.0 as f32 + (c2.0 as f32 - c1.0 as f32) * t)
                        .round()
                        .clamp(0.0, 255.0);
                    let g = (c1.1 as f32 + (c2.1 as f32 - c1.1 as f32) * t)
                        .round()
                        .clamp(0.0, 255.0);
                    let b = (c1.2 as f32 + (c2.2 as f32 - c1.2 as f32) * t)
                        .round()
                        .clamp(0.0, 255.0);
                    if scanline_dim {
                        ((r * 0.72) as u8, (g * 0.72) as u8, (b * 0.72) as u8)
                    } else {
                        (r as u8, g as u8, b as u8)
                    }
                }
            };
            img.put_pixel(x, y, Rgb([rgb.0, rgb.1, rgb.2]));
        }
    }

    img
}

/// Builds a stable cache key string for a [`GradientConfig`].
pub fn gradient_cache_key(grad: &GradientConfig) -> String {
    format!(
        "grad:{}:{}:{}:{}",
        grad.start.trim(),
        grad.end.trim(),
        grad.direction.trim().to_ascii_lowercase(),
        grad.style.trim().to_ascii_lowercase()
    )
}

/// Manages loading, caching, aspect-ratio scaling, and color blending of wallpapers.
#[derive(Clone, Default)]
pub struct WallpaperCompositor {
    /// Active wallpaper configuration settings
    pub config: WallpaperConfig,
    /// Cached filesystem path of the loaded wallpaper image
    cached_path: Option<PathBuf>,
    /// Shared proxy RGB image texture capped at `WALLPAPER_PROXY_MAX_WIDTH`x`HEIGHT`
    raw_image: Option<Arc<RgbImage>>,
    /// Shared pre-rendered wallpaper cell grid
    cached_grid: Option<Arc<WallpaperGrid>>,
    /// Cache validation key matching current dimensions, opacity, and theme background
    cached_key: Option<CompositorCacheKey>,
    /// Optional terminal color tier override. Defaults to auto-detection.
    pub color_tier: Option<ColorTier>,
}

impl WallpaperCompositor {
    /// Creates a new compositor with the specified configuration.
    pub fn new(config: WallpaperConfig) -> Self {
        Self {
            config,
            cached_path: None,
            raw_image: None,
            cached_grid: None,
            cached_key: None,
            color_tier: None,
        }
    }

    /// Update active wallpaper configuration and invalidate cache if parameters changed.
    pub fn set_config(&mut self, config: WallpaperConfig) {
        if self.config != config {
            self.config = config;
            self.cached_key = None;
            self.cached_grid = None;
        }
    }

    /// Returns the dimensions of the cached proxy image, if loaded.
    pub fn cached_image_dimensions(&self) -> Option<(u32, u32)> {
        self.raw_image.as_ref().map(|img| img.dimensions())
    }

    /// Downsamples oversized source images into a compact aspect-preserving
    /// proxy buffer so steady-state wallpaper RAM stays under ~0.7 MiB.
    fn downsample_to_proxy(dyn_img: image::DynamicImage) -> RgbImage {
        if dyn_img.width() > WALLPAPER_PROXY_MAX_WIDTH
            || dyn_img.height() > WALLPAPER_PROXY_MAX_HEIGHT
        {
            dyn_img
                .thumbnail(WALLPAPER_PROXY_MAX_WIDTH, WALLPAPER_PROXY_MAX_HEIGHT)
                .to_rgb8()
        } else {
            dyn_img.to_rgb8()
        }
    }

    /// Ensures the source image is loaded from disk into memory.
    fn ensure_image_loaded(&mut self, img_str: &str) -> bool {
        let Some(resolved) = resolve_wallpaper_path(img_str) else {
            self.raw_image = None;
            self.cached_path = None;
            return false;
        };

        if self.raw_image.is_some() && self.cached_path.as_deref() == Some(&resolved) {
            return true;
        }

        match image::open(&resolved) {
            Ok(dyn_img) => {
                let final_img = Self::downsample_to_proxy(dyn_img);
                self.cached_path = Some(resolved);
                self.raw_image = Some(Arc::new(final_img));
                true
            }
            Err(_) => {
                self.raw_image = None;
                self.cached_path = None;
                false
            }
        }
    }

    /// Retrieve or compute 2D cell grid for the given terminal dimensions and theme background.
    pub fn get_grid(
        &mut self,
        width: usize,
        height: usize,
        theme_bg: Color,
    ) -> Option<&WallpaperGrid> {
        if !self.config.enabled || width == 0 || height == 0 {
            return None;
        }

        enum ResolvedSource {
            Image(String),
            Gradient(GradientConfig),
        }

        let source = match self.config.effective_text_mode_source() {
            BackgroundSource::None => return None,
            BackgroundSource::Image(p) => ResolvedSource::Image(p.to_string()),
            BackgroundSource::Gradient(g) => ResolvedSource::Gradient(g),
        };

        let theme_bg_rgb = color_to_rgb(theme_bg);
        let quant = self.config.quantization.max(1);
        let clustering = self.config.clustering;
        let mode = self
            .config
            .mode
            .as_deref()
            .unwrap_or("halfblock")
            .to_lowercase();

        let is_quarterblock = if mode == "quarterblock" {
            supports_quadrant_blocks()
        } else {
            false
        };

        let tier = self.color_tier.unwrap_or_else(ColorTier::detect);
        let (op, op_int, scaling, source_key) = match &source {
            ResolvedSource::Image(img_path) => {
                if !self.ensure_image_loaded(img_path) {
                    return None;
                }
                let op = self.config.opacity.clamp(0.0, 1.0);
                (
                    op,
                    (op * 1000.0) as u32,
                    self.config.scaling.to_lowercase(),
                    format!("img:{}", img_path),
                )
            }
            ResolvedSource::Gradient(grad) => (
                1.0_f32,
                1000_u32,
                "gradient".to_string(),
                gradient_cache_key(grad),
            ),
        };

        let key = CompositorCacheKey {
            image: source_key,
            width,
            height,
            theme_bg_rgb,
            opacity: op_int,
            scaling: scaling.clone(),
            quantization: quant,
            clustering,
            mode: if is_quarterblock {
                "quarterblock".to_string()
            } else {
                "halfblock".to_string()
            },
            color_tier: tier,
        };

        if self.cached_key.as_ref() == Some(&key) && self.cached_grid.is_some() {
            return self.cached_grid.as_deref();
        }

        let pixel_w = if is_quarterblock {
            (width * 2) as u32
        } else {
            width as u32
        };
        let pixel_h = (height * 2) as u32;

        let scaled = match &source {
            ResolvedSource::Image(_) => {
                let raw = self.raw_image.as_deref()?;
                scale_image(raw, pixel_w, pixel_h, &scaling, theme_bg_rgb)
            }
            ResolvedSource::Gradient(grad) => render_gradient_image(pixel_w, pixel_h, grad),
        };

        let inv_op = 1.0 - op;
        let (t_r, t_g, t_b) = (
            theme_bg_rgb.0 as f32,
            theme_bg_rgb.1 as f32,
            theme_bg_rgb.2 as f32,
        );

        let blend_pixel = |p: &Rgb<u8>| -> (u8, u8, u8) {
            let r = ((p[0] as f32) * op + t_r * inv_op)
                .round()
                .clamp(0.0, 255.0) as u8;
            let g = ((p[1] as f32) * op + t_g * inv_op)
                .round()
                .clamp(0.0, 255.0) as u8;
            let b = ((p[2] as f32) * op + t_b * inv_op)
                .round()
                .clamp(0.0, 255.0) as u8;
            if quant > 1 {
                let q = quant as u8;
                ((r / q) * q, (g / q) * q, (b / q) * q)
            } else {
                (r, g, b)
            }
        };

        let mut cells = Vec::with_capacity(width * height);

        const QUADRANT_GLYPHS: [&str; 16] = [
            " ", "▘", "▝", "▀", "▖", "▌", "▞", "▛", "▗", "▚", "▐", "▜", "▄", "▙", "▟", "█",
        ];

        for row in 0..height {
            let y1 = (row * 2) as u32;
            let y2 = y1 + 1;

            let mut anchor_cell: Option<WallpaperCell> = None;
            let mut anchor_k: Option<(u8, u8, u8, u8, u8, u8)> = None;
            let mut cluster_run = 0;

            for col in 0..width {
                let (cell, k) = if is_quarterblock {
                    let x1 = (col * 2) as u32;
                    let x2 = x1 + 1;
                    let (r_tl, g_tl, b_tl) = blend_pixel(scaled.get_pixel(x1, y1));
                    let (r_tr, g_tr, b_tr) = blend_pixel(scaled.get_pixel(x2, y1));
                    let (r_bl, g_bl, b_bl) = blend_pixel(scaled.get_pixel(x1, y2));
                    let (r_br, g_br, b_br) = blend_pixel(scaled.get_pixel(x2, y2));

                    let avg_r = ((r_tl as u16 + r_tr as u16 + r_bl as u16 + r_br as u16) / 4) as u8;
                    let avg_g = ((g_tl as u16 + g_tr as u16 + g_bl as u16 + g_br as u16) / 4) as u8;
                    let avg_b = ((b_tl as u16 + b_tr as u16 + b_bl as u16 + b_br as u16) / 4) as u8;

                    let lum_tl = 0.299 * r_tl as f32 + 0.587 * g_tl as f32 + 0.114 * b_tl as f32;
                    let lum_tr = 0.299 * r_tr as f32 + 0.587 * g_tr as f32 + 0.114 * b_tr as f32;
                    let lum_bl = 0.299 * r_bl as f32 + 0.587 * g_bl as f32 + 0.114 * b_bl as f32;
                    let lum_br = 0.299 * r_br as f32 + 0.587 * g_br as f32 + 0.114 * b_br as f32;
                    let mean_lum = (lum_tl + lum_tr + lum_bl + lum_br) / 4.0;

                    let lums = [lum_tl, lum_tr, lum_bl, lum_br];
                    let min_lum = lums.iter().copied().fold(f32::INFINITY, f32::min);
                    let max_lum = lums.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                    let lum_spread = max_lum - min_lum;

                    let mut mask = 0usize;
                    let mut fg_count = 0u16;
                    let mut fg_sum = (0u16, 0u16, 0u16);
                    let mut bg_count = 0u16;
                    let mut bg_sum = (0u16, 0u16, 0u16);

                    let mut add_subpixel = |lum: f32, r: u8, g: u8, b: u8, bit: usize| {
                        if lum >= mean_lum {
                            mask |= bit;
                            fg_count += 1;
                            fg_sum.0 += r as u16;
                            fg_sum.1 += g as u16;
                            fg_sum.2 += b as u16;
                        } else {
                            bg_count += 1;
                            bg_sum.0 += r as u16;
                            bg_sum.1 += g as u16;
                            bg_sum.2 += b as u16;
                        }
                    };

                    add_subpixel(lum_tl, r_tl, g_tl, b_tl, 1);
                    add_subpixel(lum_tr, r_tr, g_tr, b_tr, 2);
                    add_subpixel(lum_bl, r_bl, g_bl, b_bl, 4);
                    add_subpixel(lum_br, r_br, g_br, b_br, 8);

                    let raw_avg_bg = Color::Rgb(avg_r, avg_g, avg_b);

                    // When subpixel luminance variance is below edge threshold (smooth gradient
                    // or flat region), or when all subpixels evaluate to same side (mask 0 or 15),
                    // emit space ' ' with uniform background to eliminate dither maze patterns
                    // and character-cell side-bearing advance gaps.
                    let (symbol, raw_fg, raw_bg) = if lum_spread < 12.0 || mask == 0 || mask == 15 {
                        (" ", raw_avg_bg, raw_avg_bg)
                    } else {
                        let fg_col = match std::num::NonZeroU16::new(fg_count) {
                            Some(div) => Color::Rgb(
                                (fg_sum.0 / div) as u8,
                                (fg_sum.1 / div) as u8,
                                (fg_sum.2 / div) as u8,
                            ),
                            None => raw_avg_bg,
                        };
                        let bg_col = match std::num::NonZeroU16::new(bg_count) {
                            Some(div) => Color::Rgb(
                                (bg_sum.0 / div) as u8,
                                (bg_sum.1 / div) as u8,
                                (bg_sum.2 / div) as u8,
                            ),
                            None => raw_avg_bg,
                        };
                        (QUADRANT_GLYPHS[mask], fg_col, bg_col)
                    };

                    let fg = downsample_color_to_tier(raw_fg, tier);
                    let bg = downsample_color_to_tier(raw_bg, tier);
                    let avg_bg = downsample_color_to_tier(raw_avg_bg, tier);

                    let c = WallpaperCell {
                        symbol,
                        upper: fg,
                        lower: bg,
                        avg_bg,
                    };
                    let (fg_r, fg_g, fg_b) = color_to_rgb(fg);
                    let (bg_r, bg_g, bg_b) = color_to_rgb(bg);
                    (c, (fg_r, fg_g, fg_b, bg_r, bg_g, bg_b))
                } else {
                    let x = col as u32;
                    let (r1, g1, b1) = blend_pixel(scaled.get_pixel(x, y1));
                    let (r2, g2, b2) = blend_pixel(scaled.get_pixel(x, y2));

                    let avg_r = ((r1 as u16 + r2 as u16) / 2) as u8;
                    let avg_g = ((g1 as u16 + g2 as u16) / 2) as u8;
                    let avg_b = ((b1 as u16 + b2 as u16) / 2) as u8;

                    let raw_avg_bg = Color::Rgb(avg_r, avg_g, avg_b);

                    // When upper and lower subpixels match, emit space with background color
                    // to prevent glyph bearing gaps on console and bitmap fonts.
                    let (symbol, raw_upper, raw_lower) = if r1 == r2 && g1 == g2 && b1 == b2 {
                        (" ", raw_avg_bg, raw_avg_bg)
                    } else {
                        ("▀", Color::Rgb(r1, g1, b1), Color::Rgb(r2, g2, b2))
                    };

                    let upper = downsample_color_to_tier(raw_upper, tier);
                    let lower = downsample_color_to_tier(raw_lower, tier);
                    let avg_bg = downsample_color_to_tier(raw_avg_bg, tier);

                    let c = WallpaperCell {
                        symbol,
                        upper,
                        lower,
                        avg_bg,
                    };
                    (c, (r1, g1, b1, r2, g2, b2))
                };

                if clustering > 0 && cluster_run < 4 {
                    if let (Some(anch), Some(ak)) = (anchor_cell, anchor_k) {
                        let delta = (k.0 as i32 - ak.0 as i32).abs()
                            + (k.1 as i32 - ak.1 as i32).abs()
                            + (k.2 as i32 - ak.2 as i32).abs()
                            + (k.3 as i32 - ak.3 as i32).abs()
                            + (k.4 as i32 - ak.4 as i32).abs()
                            + (k.5 as i32 - ak.5 as i32).abs();
                        if delta as usize <= clustering {
                            cluster_run += 1;
                            cells.push(anch);
                            continue;
                        }
                    }
                }

                cluster_run = 0;
                anchor_cell = Some(cell);
                anchor_k = Some(k);
                cells.push(cell);
            }
        }

        self.cached_grid = Some(Arc::new(WallpaperGrid {
            width,
            height,
            cells,
        }));
        self.cached_key = Some(key);

        self.cached_grid.as_deref()
    }
}

/// Scales an RGB image to target dimensions according to the specified scaling mode.
pub fn scale_image(
    img: &RgbImage,
    target_w: u32,
    target_h: u32,
    scaling: &str,
    bg_rgb: (u8, u8, u8),
) -> RgbImage {
    let img_w = img.width().max(1);
    let img_h = img.height().max(1);

    match scaling {
        "cover" => {
            let img_ratio = img_w as f64 / img_h as f64;
            let target_ratio = target_w as f64 / target_h.max(1) as f64;

            let (crop_x, crop_y, crop_w, crop_h) = if img_ratio > target_ratio {
                let new_w = (img_h as f64 * target_ratio).round() as u32;
                let left = (img_w.saturating_sub(new_w)) / 2;
                (left, 0, new_w.min(img_w), img_h)
            } else {
                let new_h = (img_w as f64 / target_ratio).round() as u32;
                let top = (img_h.saturating_sub(new_h)) / 2;
                (0, top, img_w, new_h.min(img_h))
            };

            let cropped =
                imageops::crop_imm(img, crop_x, crop_y, crop_w.max(1), crop_h.max(1)).to_image();
            imageops::resize(&cropped, target_w, target_h, imageops::FilterType::Triangle)
        }
        "fit" => {
            let img_ratio = img_w as f64 / img_h as f64;
            let target_ratio = target_w as f64 / target_h.max(1) as f64;

            let (fit_w, fit_h) = if img_ratio > target_ratio {
                let w = target_w;
                let h = ((target_w as f64 / img_ratio).round() as u32).clamp(1, target_h);
                (w, h)
            } else {
                let h = target_h;
                let w = ((target_h as f64 * img_ratio).round() as u32).clamp(1, target_w);
                (w, h)
            };

            let resized = imageops::resize(img, fit_w, fit_h, imageops::FilterType::Triangle);
            let mut canvas =
                RgbImage::from_pixel(target_w, target_h, Rgb([bg_rgb.0, bg_rgb.1, bg_rgb.2]));
            let paste_x = (target_w.saturating_sub(fit_w)) / 2;
            let paste_y = (target_h.saturating_sub(fit_h)) / 2;
            imageops::overlay(&mut canvas, &resized, paste_x as i64, paste_y as i64);
            canvas
        }
        "center" => {
            let mut canvas =
                RgbImage::from_pixel(target_w, target_h, Rgb([bg_rgb.0, bg_rgb.1, bg_rgb.2]));
            let crop_l = (img_w.saturating_sub(target_w)) / 2;
            let crop_t = (img_h.saturating_sub(target_h)) / 2;
            let crop_w = img_w.min(target_w);
            let crop_h = img_h.min(target_h);
            let cropped = imageops::crop_imm(img, crop_l, crop_t, crop_w, crop_h).to_image();

            let paste_x = (target_w.saturating_sub(crop_w)) / 2;
            let paste_y = (target_h.saturating_sub(crop_h)) / 2;
            imageops::overlay(&mut canvas, &cropped, paste_x as i64, paste_y as i64);
            canvas
        }
        "tile" => {
            let mut canvas =
                RgbImage::from_pixel(target_w, target_h, Rgb([bg_rgb.0, bg_rgb.1, bg_rgb.2]));
            let mut y = 0;
            while y < target_h {
                let mut x = 0;
                while x < target_w {
                    imageops::overlay(&mut canvas, img, x as i64, y as i64);
                    x += img_w;
                }
                y += img_h;
            }
            canvas
        }
        _ => {
            // "stretch" (default fallback)
            imageops::resize(img, target_w, target_h, imageops::FilterType::Triangle)
        }
    }
}

/// A rectangular screen-space region to tint with a target color and opacity (`0..=100`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TintRegion {
    /// Screen-space rectangle covered by the tint.
    pub rect: Rect,
    /// Target color to blend toward.
    pub color: Color,
    /// Tint strength percentage (`0` = no tint, `100` = solid tint color).
    pub opacity: u8,
}

impl TintRegion {
    /// Returns `true` if `(x, y)` lies inside this tint region.
    #[inline]
    pub fn contains(&self, x: u16, y: u16) -> bool {
        x >= self.rect.left()
            && x < self.rect.right()
            && y >= self.rect.top()
            && y < self.rect.bottom()
    }
}

/// Linearly blends `base` toward `tint` by `opacity` percent (`0..=100`),
/// downsampling the result to the active [`ColorTier`].
fn blend_color_towards(base: Color, tint: Color, opacity: u8, tier: ColorTier) -> Color {
    let pct = opacity.min(100) as u32;
    if pct == 0 {
        return base;
    }
    if pct == 100 {
        return downsample_color_to_tier(tint, tier);
    }
    let (br, bg, bb) = color_to_rgb(base);
    let (tr, tg, tb) = color_to_rgb(tint);
    let inv = 100 - pct;
    let r = ((br as u32 * inv + tr as u32 * pct + 50) / 100) as u8;
    let g = ((bg as u32 * inv + tg as u32 * pct + 50) / 100) as u8;
    let b = ((bb as u32 * inv + tb as u32 * pct + 50) / 100) as u8;
    downsample_color_to_tier(Color::Rgb(r, g, b), tier)
}

/// Linearly blends an `(r, g, b)` pixel toward `tint_rgb` by `opacity` (`0..=100`).
pub(crate) fn blend_rgb_towards(
    base: (u8, u8, u8),
    tint: (u8, u8, u8),
    opacity: u8,
) -> (u8, u8, u8) {
    let pct = opacity.min(100) as u32;
    let inv = 100 - pct;
    let r = ((base.0 as u32 * inv + tint.0 as u32 * pct + 50) / 100) as u8;
    let g = ((base.1 as u32 * inv + tint.1 as u32 * pct + 50) / 100) as u8;
    let b = ((base.2 as u32 * inv + tint.2 as u32 * pct + 50) / 100) as u8;
    (r, g, b)
}

/// Converts a cell-space [`Rect`] into clamped `(px0, py0, px1, py1)` pixel
/// bounds within a `(px_w, px_h)` surface for a `(cols, rows)` terminal grid.
pub(crate) fn cell_rect_to_pixel_bounds(
    rect: Rect,
    cols: u16,
    rows: u16,
    px_w: u32,
    px_h: u32,
) -> Option<(u32, u32, u32, u32)> {
    if cols == 0 || rows == 0 || rect.width == 0 || rect.height == 0 {
        return None;
    }
    let cols_u32 = cols as u32;
    let rows_u32 = rows as u32;
    let cx0 = (rect.x as u32).min(cols_u32);
    let cx1 = (rect.x.saturating_add(rect.width) as u32).min(cols_u32);
    let cy0 = (rect.y as u32).min(rows_u32);
    let cy1 = (rect.y.saturating_add(rect.height) as u32).min(rows_u32);
    if cx0 >= cx1 || cy0 >= cy1 {
        return None;
    }
    let px0 = ((cx0 * px_w) / cols_u32).min(px_w);
    let px1 = ((cx1 * px_w) / cols_u32).min(px_w);
    let py0 = ((cy0 * px_h) / rows_u32).min(px_h);
    let py1 = ((cy1 * px_h) / rows_u32).min(px_h);
    (px0 < px1 && py0 < py1).then_some((px0, py0, px1, py1))
}

std::thread_local! {
    static PENDING_FRAME_TINTS: std::cell::RefCell<Option<Vec<TintRegion>>> =
        const { std::cell::RefCell::new(None) };
}

/// Publishes the current frame's background tint regions for full-resolution
/// wallpaper backends (Kitty Graphics Protocol and `/dev/fb0` image mode) to
/// consume on the exact same `TerminalGuard::draw*` call.
pub(crate) fn publish_frame_tints(tints: &[TintRegion]) {
    PENDING_FRAME_TINTS.with(|slot| {
        *slot.borrow_mut() = Some(tints.to_vec());
    });
}

/// Takes any tint regions published by `MenuView::render` during the current
/// frame, returning `None` if no full-resolution view rendered.
pub(crate) fn take_frame_tints() -> Option<Vec<TintRegion>> {
    PENDING_FRAME_TINTS.with(|slot| slot.borrow_mut().take())
}

/// Applies `tints` directly onto non-highlighted cells in `buf` when no
/// wallpaper grid is active, blending `theme_bg` toward each matching region's
/// tint color.
pub fn apply_buffer_tints(
    area: Rect,
    buf: &mut Buffer,
    tints: &[TintRegion],
    theme_bg: Color,
    tier: ColorTier,
) {
    if tints.is_empty() {
        return;
    }
    let target = area.intersection(*buf.area());
    if target.width == 0 || target.height == 0 {
        return;
    }
    // Snapshot highlighted cells once before applying tints so outer regions
    // (e.g. <body>) do not cause inner nested regions (<tbody>/<tr>/<td>) to
    // treat the outer-tinted background as a highlight and skip blending.
    let w = target.width as usize;
    let h = target.height as usize;
    let mut is_highlight = vec![false; w * h];
    for dy in 0..target.height {
        for dx in 0..target.width {
            let bg = buf[(target.x + dx, target.y + dy)].bg;
            is_highlight[(dy as usize) * w + (dx as usize)] = bg != theme_bg && bg != Color::Reset;
        }
    }

    for region in tints {
        if region.opacity == 0 {
            continue;
        }
        let clipped = region.rect.intersection(target);
        if clipped.width == 0 || clipped.height == 0 {
            continue;
        }
        for y in clipped.top()..clipped.bottom() {
            let row_off = ((y - target.y) as usize) * w;
            for x in clipped.left()..clipped.right() {
                if is_highlight[row_off + ((x - target.x) as usize)] {
                    continue;
                }
                let cell = &mut buf[(x, y)];
                let base = if cell.bg == Color::Reset {
                    theme_bg
                } else {
                    cell.bg
                };
                cell.bg = blend_color_towards(base, region.color, region.opacity, tier);
            }
        }
    }
}

/// Composites the half-block wallpaper onto a Ratatui `Buffer` across the specified `area`.
///
/// Converts padding spaces into `'▀'` half-blocks with dual TrueColor foreground and
/// background, while setting the background of text characters and window borders
/// to the blended underlying cell color.
pub fn composite_buffer(area: Rect, buf: &mut Buffer, grid: &WallpaperGrid, theme_bg: Color) {
    composite_buffer_with_tints(area, buf, grid, theme_bg, &[], ColorTier::TrueColor);
}

/// Composites the half-block wallpaper onto a Ratatui `Buffer` across `area`,
/// optionally applying per-region color tints (`tints`) to darken or lighten
/// busy wallpaper areas for improved text contrast.
pub fn composite_buffer_with_tints(
    area: Rect,
    buf: &mut Buffer,
    grid: &WallpaperGrid,
    theme_bg: Color,
    tints: &[TintRegion],
    tier: ColorTier,
) {
    let w = area.width as usize;
    let h = area.height as usize;

    for r in 0..h {
        let gy = r;
        let y = area.y + r as u16;

        // 1. Identify padding cells: runs of 2+ spaces, leading spaces, trailing spaces, or blank rows
        let mut is_padding = vec![false; w];
        let mut start_idx = None;

        for c in 0..w {
            let x = area.x + c as u16;
            let sym = buf[(x, y)].symbol();
            let space = sym == " " || sym.is_empty();

            if space {
                if start_idx.is_none() {
                    start_idx = Some(c);
                }
            } else if let Some(s) = start_idx {
                let len = c - s;
                if len >= 2 || s == 0 {
                    is_padding[s..c].fill(true);
                }
                start_idx = None;
            }
        }
        if let Some(s) = start_idx {
            // Trailing spaces to end of row
            is_padding[s..w].fill(true);
        }

        // 2. Composite cells
        for (c, &padding) in is_padding.iter().enumerate().take(w) {
            let gx = c;
            let x = area.x + c as u16;

            let Some(wp) = grid.get(gx, gy) else {
                continue;
            };

            let cell = &mut buf[(x, y)];

            // Check if cell has an explicit highlight background (e.g. selected menu row or button)
            let is_highlight = cell.bg != theme_bg && cell.bg != Color::Reset;

            if is_highlight {
                // Keep explicit highlight background and foreground intact
                continue;
            }

            if padding {
                // Padding space: render wallpaper glyph with upper/fg and lower/bg colors
                let mut upper = wp.upper;
                let mut lower = wp.lower;
                for region in tints {
                    if region.opacity > 0 && region.contains(x, y) {
                        upper = blend_color_towards(upper, region.color, region.opacity, tier);
                        lower = blend_color_towards(lower, region.color, region.opacity, tier);
                    }
                }
                cell.set_symbol(wp.symbol);
                cell.fg = upper;
                cell.bg = lower;
            } else {
                // Text character, border glyph, or intra-word space: set background to blended wallpaper color
                let mut bg = wp.avg_bg;
                for region in tints {
                    if region.opacity > 0 && region.contains(x, y) {
                        bg = blend_color_towards(bg, region.color, region.opacity, tier);
                    }
                }
                cell.bg = bg;
            }
        }
    }
}

/// Converts an RGB triplet to the nearest xterm-256 palette index (16..=255 preferred for accuracy).
pub fn rgb_to_xterm256(r: u8, g: u8, b: u8) -> u8 {
    let mut best_idx = 16u8;
    let mut best_dist = u32::MAX;
    for idx in 16..=255u8 {
        let (pr, pg, pb) = indexed_to_rgb(idx);
        let dr = r as i32 - pr as i32;
        let dg = g as i32 - pg as i32;
        let db = b as i32 - pb as i32;
        let dist = (dr * dr + dg * dg + db * db) as u32;
        if dist < best_dist {
            best_dist = dist;
            best_idx = idx;
            if dist == 0 {
                break;
            }
        }
    }
    best_idx
}

/// Converts sRGB (0..=255) to normalized HSV (`h` in `[0.0, 1.0)`).
fn rgb_to_hsv(r: u8, g: u8, b: u8) -> (f64, f64, f64) {
    let (h_deg, s, v) = crate::modals::color_picker::rgb_to_hsv(r, g, b);
    ((h_deg as f64) / 360.0, s as f64, v as f64)
}

/// Computes the relative perceptual luminance of an sRGB color using standard Rec. 709 coefficients.
fn color_luminance(r: u8, g: u8, b: u8) -> f64 {
    0.2126 * (r as f64) + 0.7152 * (g as f64) + 0.0722 * (b as f64)
}

/// Computes the circular angular difference between two normalized hue values in `[0.0, 1.0)`.
fn hue_distance(h1: f64, h2: f64) -> f64 {
    let diff = (h1 - h2).abs();
    diff.min(1.0 - diff)
}

/// Represents an extracted color candidate with ANSI index and HSV properties.
#[derive(Debug, Clone, Copy)]
struct ExtractedColor {
    /// ANSI 256-color palette index.
    idx: u8,
    /// Hue value in `[0.0, 1.0)`
    h: f64,
    /// Saturation value in `[0.0, 1.0]`
    s: f64,
    /// Relative perceptual luminance
    lum: f64,
    /// Pixel frequency count in the source image
    count: u32,
}

/// Pair of visually sorted `(xterm_256_swatches, truecolor_rgb_swatches)`
/// extracted from a background wallpaper image.
pub type ImageSwatches = (Vec<u8>, Vec<(u8, u8, u8)>);

/// Extracts visually sorted ANSI 256-color and 24-bit TrueColor RGB swatches
/// (up to 256 each) from an in-memory [`RgbImage`] for the interactive color picker.
pub fn extract_swatches_from_rgb_image(rgb_img: &RgbImage) -> ImageSwatches {
    let thumb_owned;
    let thumb = if rgb_img.width() > 160 || rgb_img.height() > 160 {
        thumb_owned = imageops::thumbnail(rgb_img, 160, 160);
        &thumb_owned
    } else {
        rgb_img
    };

    // 1. Collect xterm-256 index frequencies and 5-bit RGB bucket averages
    let mut counts_256 = [0u32; 256];
    let mut rgb_buckets: std::collections::HashMap<u16, (u64, u64, u64, u32)> =
        std::collections::HashMap::new();

    for pixel in thumb.pixels() {
        let (r, g, b) = (pixel[0], pixel[1], pixel[2]);
        let idx = rgb_to_xterm256(r, g, b);
        counts_256[idx as usize] += 1;

        let key = (((r as u16) >> 3) << 10) | (((g as u16) >> 3) << 5) | ((b as u16) >> 3);
        let entry = rgb_buckets.entry(key).or_insert((0, 0, 0, 0));
        entry.0 += r as u64;
        entry.1 += g as u64;
        entry.2 += b as u64;
        entry.3 += 1;
    }

    // Visual sort key: achromatic neutrals first (dark -> light), then 16 hue bands (dark -> light)
    let sort_key = |r: u8, g: u8, b: u8| -> (u8, u8, u32) {
        let (h, s, _) = rgb_to_hsv(r, g, b);
        let lum = (color_luminance(r, g, b) * 100.0) as u32;
        if s < 0.12 {
            (0, 0, lum)
        } else {
            let hue_band = ((h * 16.0).floor() as u8).min(15);
            (1, hue_band, lum)
        }
    };

    // Build sorted 256-color swatch list (prefer 16..=255 xterm cube/grayscale)
    let mut swatches_256: Vec<u8> = (16..=255u8)
        .filter(|&i| counts_256[i as usize] > 0)
        .collect();
    swatches_256.sort_by_key(|&idx| {
        let (r, g, b) = indexed_to_rgb(idx);
        sort_key(r, g, b)
    });

    // Build top-256 TrueColor RGB swatch list sorted visually
    let mut ranked_rgb: Vec<((u8, u8, u8), u32)> = rgb_buckets
        .into_values()
        .map(|(sr, sg, sb, n)| {
            let r = (sr / n as u64).min(255) as u8;
            let g = (sg / n as u64).min(255) as u8;
            let b = (sb / n as u64).min(255) as u8;
            ((r, g, b), n)
        })
        .collect();
    ranked_rgb.sort_by_key(|&(_, count)| std::cmp::Reverse(count));
    ranked_rgb.truncate(256);
    let mut swatches_rgb: Vec<(u8, u8, u8)> = ranked_rgb.into_iter().map(|(rgb, _)| rgb).collect();
    swatches_rgb.sort_by_key(|&(r, g, b)| sort_key(r, g, b));

    (swatches_256, swatches_rgb)
}

/// Extracts visually sorted ANSI 256-color and 24-bit TrueColor RGB swatches
/// (up to 256 each) from an image file for the interactive color picker.
pub fn extract_image_swatches(image_path: &Path) -> Result<ImageSwatches, String> {
    let dyn_img = image::open(image_path)
        .map_err(|e| format!("Failed to open image '{}': {}", image_path.display(), e))?;
    let rgb_img = dyn_img.to_rgb8();
    Ok(extract_swatches_from_rgb_image(&rgb_img))
}

/// Extracts visually sorted ANSI 256-color and 24-bit TrueColor RGB swatches
/// from a procedural [`GradientConfig`], ensuring both endpoint colors are included.
pub fn extract_gradient_swatches(gradient: &GradientConfig) -> ImageSwatches {
    let rgb_img = render_gradient_image(160, 160, gradient);
    let (mut swatches_256, mut swatches_rgb) = extract_swatches_from_rgb_image(&rgb_img);

    let c1 = parse_gradient_rgb(&gradient.start, (30, 41, 59));
    let c2 = parse_gradient_rgb(&gradient.end, (15, 23, 42));
    for rgb in [c1, c2] {
        let idx = rgb_to_xterm256(rgb.0, rgb.1, rgb.2);
        if idx >= 16 && !swatches_256.contains(&idx) {
            swatches_256.push(idx);
        }
        if !swatches_rgb.contains(&rgb) {
            if swatches_rgb.len() >= 256 {
                swatches_rgb.pop();
            }
            swatches_rgb.push(rgb);
        }
    }

    let sort_key = |r: u8, g: u8, b: u8| -> (u8, u8, u32) {
        let (h, s, _) = rgb_to_hsv(r, g, b);
        let lum = (color_luminance(r, g, b) * 100.0) as u32;
        if s < 0.12 {
            (0, 0, lum)
        } else {
            let hue_band = ((h * 16.0).floor() as u8).min(15);
            (1, hue_band, lum)
        }
    };
    swatches_256.sort_by_key(|&idx| {
        let (r, g, b) = indexed_to_rgb(idx);
        sort_key(r, g, b)
    });
    swatches_rgb.sort_by_key(|&(r, g, b)| sort_key(r, g, b));

    (swatches_256, swatches_rgb)
}

/// Returns the active [`GradientConfig`] for `theme` when a gradient is in use
/// (either as the primary [`bashmenu_core::BackgroundType::Gradient`] background
/// or as the `fallback_image: "gradient"` of an active
/// [`bashmenu_core::BackgroundType::Image`] background). Returns `None` when
/// the background is disabled or [`bashmenu_core::BackgroundType::Solid`].
pub fn active_gradient_config(theme: &bashmenu_core::Theme) -> Option<GradientConfig> {
    let wp = theme.wallpaper_config()?;
    match wp.effective_type() {
        bashmenu_core::BackgroundType::Gradient => Some(wp.gradient.unwrap_or_default()),
        bashmenu_core::BackgroundType::Image
            if wp
                .fallback_image
                .as_deref()
                .is_some_and(|fb| fb.trim().eq_ignore_ascii_case("gradient")) =>
        {
            Some(wp.gradient.unwrap_or_default())
        }
        _ => None,
    }
}

/// Resolves the active background swatch palette for `theme` using
/// [`bashmenu_core::WallpaperConfig::effective_type()`] (respecting `enabled`,
/// inferred gradients, `fallback_image: "gradient"`, and `Solid` mode).
pub fn extract_theme_background_swatches(theme: &bashmenu_core::Theme) -> Option<ImageSwatches> {
    let wp = theme.wallpaper_config()?;
    match wp.effective_type() {
        bashmenu_core::BackgroundType::Solid => None,
        bashmenu_core::BackgroundType::Gradient => {
            let grad = wp.gradient.unwrap_or_default();
            Some(extract_gradient_swatches(&grad))
        }
        bashmenu_core::BackgroundType::Image => {
            if let Some(resolved_wp) = wp
                .image
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .and_then(resolve_wallpaper_path)
            {
                if let Ok(swatches) = extract_image_swatches(&resolved_wp) {
                    return Some(swatches);
                }
            }
            if wp
                .fallback_image
                .as_deref()
                .is_some_and(|fb| fb.trim().eq_ignore_ascii_case("gradient"))
            {
                let grad = wp.gradient.unwrap_or_default();
                return Some(extract_gradient_swatches(&grad));
            }
            None
        }
    }
}

/// Auto-derives a harmonious 256-color theme palette (`colors_256` map) from an image file.
pub fn derive_palette_from_image(
    image_path: &Path,
) -> Result<std::collections::HashMap<String, serde_json::Value>, String> {
    let dyn_img = image::open(image_path)
        .map_err(|e| format!("Failed to open image '{}': {}", image_path.display(), e))?;
    let rgb_img = dyn_img.to_rgb8();
    derive_palette_from_rgb_image(&rgb_img)
}

/// Auto-derives a harmonious 256-color theme palette (`colors_256` map) from a
/// procedural [`GradientConfig`].
pub fn derive_palette_from_gradient(
    gradient: &GradientConfig,
) -> Result<std::collections::HashMap<String, serde_json::Value>, String> {
    let rgb_img = render_gradient_image(160, 160, gradient);
    derive_palette_from_rgb_image(&rgb_img)
}

/// Auto-derives a harmonious 256-color theme palette (`colors_256` map) from an
/// in-memory [`RgbImage`].
pub fn derive_palette_from_rgb_image(
    rgb_img: &RgbImage,
) -> Result<std::collections::HashMap<String, serde_json::Value>, String> {
    let thumb_owned;
    let thumb = if rgb_img.width() > 160 || rgb_img.height() > 160 {
        thumb_owned = imageops::thumbnail(rgb_img, 160, 160);
        &thumb_owned
    } else {
        rgb_img
    };

    let mut counts = [0u32; 256];
    let mut total_pixels = 0u32;
    for pixel in thumb.pixels() {
        let idx = rgb_to_xterm256(pixel[0], pixel[1], pixel[2]);
        counts[idx as usize] += 1;
        total_pixels += 1;
    }

    if total_pixels == 0 {
        return Err("Image contains no pixels".to_string());
    }

    let mut ranked: Vec<ExtractedColor> = (16..=255u8)
        .filter(|&i| counts[i as usize] > 0)
        .map(|idx| {
            let (r, g, b) = indexed_to_rgb(idx);
            let (h, s, _) = rgb_to_hsv(r, g, b);
            let lum = color_luminance(r, g, b);
            ExtractedColor {
                idx,
                h,
                s,
                lum,
                count: counts[idx as usize],
            }
        })
        .collect();

    ranked.sort_by_key(|a| std::cmp::Reverse(a.count));
    ranked.truncate(48);

    if ranked.is_empty() {
        return Err("Could not extract any colors from image".to_string());
    }

    // 1. Background color (darkest dominant shade actually present in the image)
    let dark_cands: Vec<ExtractedColor> = ranked.iter().copied().filter(|c| c.lum < 55.0).collect();
    let (bg_color, bg_lum) = if let Some(darkest) = dark_cands.iter().min_by(|a, b| {
        a.lum
            .partial_cmp(&b.lum)
            .unwrap_or(std::cmp::Ordering::Equal)
    }) {
        (darkest.idx, darkest.lum)
    } else if let Some(darkest_any) = ranked.iter().min_by(|a, b| {
        a.lum
            .partial_cmp(&b.lum)
            .unwrap_or(std::cmp::Ordering::Equal)
    }) {
        if darkest_any.lum <= 100.0 {
            (darkest_any.idx, darkest_any.lum)
        } else {
            (16u8, 0.0)
        }
    } else {
        (16u8, 0.0)
    };

    // 2. Dark surface tones from the image (for input boxes, shadow, scrollbar track)
    let pick_closest_lum = |target_lum: f64, exclude: &[u8]| -> Option<u8> {
        ranked
            .iter()
            .filter(|c| !exclude.contains(&c.idx))
            .min_by(|a, b| {
                (a.lum - target_lum)
                    .abs()
                    .partial_cmp(&(b.lum - target_lum).abs())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|c| c.idx)
    };
    let surface_dark = pick_closest_lum((bg_lum + 14.0).min(65.0), &[bg_color]).unwrap_or(bg_color);
    let surface_mid = pick_closest_lum((bg_lum + 28.0).min(85.0), &[bg_color, surface_dark])
        .unwrap_or(surface_dark);

    // 3. Readable light text color from the image (low-to-moderate saturation high-lum tone)
    let text_fg: u8 = ranked
        .iter()
        .copied()
        .filter(|c| c.lum >= 165.0 && c.s <= 0.45)
        .max_by(|a, b| {
            a.lum
                .partial_cmp(&b.lum)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .or_else(|| {
            ranked
                .iter()
                .copied()
                .filter(|c| c.lum >= 150.0)
                .max_by(|a, b| {
                    a.lum
                        .partial_cmp(&b.lum)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
        })
        .map(|c| c.idx)
        .unwrap_or(255);

    // 4. Score candidates for accents (balancing saturation, contrast with background, and prevalence)
    let mut scored: Vec<(ExtractedColor, f64)> = ranked
        .iter()
        .copied()
        .filter(|c| c.idx != bg_color)
        .map(|c| {
            let contrast = (c.lum - bg_lum).abs() / 100.0;
            let freq_bonus = ((c.count as f64) / (total_pixels as f64)).sqrt() * 0.4;
            let score = (c.s * 1.6) + (contrast * 1.2) + freq_bonus;
            (c, score)
        })
        .collect();
    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

    // Greedily select up to 6 distinct accents directly from the image
    let mut accents: Vec<ExtractedColor> = Vec::with_capacity(6);
    if let Some(first) = scored
        .iter()
        .find(|(c, _)| c.lum >= 45.0)
        .or_else(|| scored.first())
        .map(|(c, _)| *c)
    {
        accents.push(first);
    } else {
        accents.push(ranked[0]);
    }
    for (cand, _) in &scored {
        if accents.len() >= 6 {
            break;
        }
        if cand.lum < 45.0 {
            continue;
        }
        let distinct = accents.iter().all(|a| {
            a.idx != cand.idx
                && (hue_distance(cand.h, a.h) > 0.07 || (cand.lum - a.lum).abs() > 22.0)
        });
        if distinct {
            accents.push(*cand);
        }
    }
    // Relax distinctness if image has narrow hue range so we still stay strictly inside image palette
    for (cand, _) in &scored {
        if accents.len() >= 6 {
            break;
        }
        if accents.iter().all(|a| a.idx != cand.idx) {
            accents.push(*cand);
        }
    }

    let primary = accents[0];
    let accent_at = |i: usize| -> u8 { accents[i % accents.len()].idx };
    let primary_accent = accent_at(0);
    let secondary_accent = accent_at(1);
    let tertiary_accent = accent_at(2);
    let accent_3 = accent_at(3);
    let accent_4 = accent_at(4);
    let accent_5 = accent_at(5);

    // 5. Borders and structural lines (mid-tones from the image)
    let mut border_cands: Vec<ExtractedColor> = ranked
        .iter()
        .copied()
        .filter(|c| (45.0..=155.0).contains(&c.lum) && c.idx != bg_color)
        .collect();
    border_cands.sort_by(|a, b| {
        (a.lum - 90.0)
            .abs()
            .partial_cmp(&(b.lum - 90.0).abs())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let border_color = border_cands
        .first()
        .map(|c| c.idx)
        .unwrap_or(primary_accent);

    // 6. Dimmer gutter/whitespace/comment tone from the image
    let mut gutter_cands: Vec<ExtractedColor> = ranked
        .iter()
        .copied()
        .filter(|c| (30.0..=115.0).contains(&c.lum) && c.idx != bg_color && c.idx != border_color)
        .collect();
    gutter_cands.sort_by(|a, b| {
        (a.lum - 60.0)
            .abs()
            .partial_cmp(&(b.lum - 60.0).abs())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let gutter_color = gutter_cands.first().map(|c| c.idx).unwrap_or(border_color);

    // 7. Contrast foreground for selection/highlight
    let selection_fg: u8 = if primary.lum > 135.0 {
        if bg_lum < 40.0 {
            bg_color
        } else {
            16
        }
    } else {
        text_fg
    };

    // 8. Semantic alert/close accents strictly from the image's own palette
    let toast_err = ranked
        .iter()
        .copied()
        .filter(|c| {
            c.idx != bg_color && c.lum >= 55.0 && c.s >= 0.25 && (c.h >= 0.90 || c.h <= 0.08)
        })
        .min_by(|a, b| {
            hue_distance(a.h, 0.0)
                .partial_cmp(&hue_distance(b.h, 0.0))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|c| c.idx)
        .unwrap_or(tertiary_accent);
    let toast_warn = ranked
        .iter()
        .copied()
        .filter(|c| {
            c.idx != bg_color
                && c.idx != toast_err
                && c.lum >= 65.0
                && c.s >= 0.25
                && (0.06..=0.22).contains(&c.h)
        })
        .min_by(|a, b| {
            hue_distance(a.h, 0.12)
                .partial_cmp(&hue_distance(b.h, 0.12))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|c| c.idx)
        .unwrap_or(secondary_accent);

    let make_pair = |fg: i64, bg: i64| -> serde_json::Value {
        serde_json::Value::Array(vec![
            serde_json::Value::Number(fg.into()),
            serde_json::Value::Number(bg.into()),
        ])
    };

    let mut colors = std::collections::HashMap::new();
    colors.insert(
        "background".to_string(),
        serde_json::Value::Number((bg_color as i64).into()),
    );
    colors.insert("title".to_string(), make_pair(primary_accent as i64, -1));
    colors.insert("border".to_string(), make_pair(border_color as i64, -1));
    colors.insert(
        "inner_border".to_string(),
        make_pair(gutter_color as i64, -1),
    );
    colors.insert("text".to_string(), make_pair(text_fg as i64, -1));
    colors.insert(
        "highlight".to_string(),
        make_pair(selection_fg as i64, primary_accent as i64),
    );
    colors.insert(
        "highlight_text".to_string(),
        serde_json::Value::Number((selection_fg as i64).into()),
    );
    colors.insert("accent".to_string(), make_pair(secondary_accent as i64, -1));
    colors.insert("footer".to_string(), make_pair(border_color as i64, -1));
    colors.insert("gutter".to_string(), make_pair(gutter_color as i64, -1));
    colors.insert(
        "selection".to_string(),
        make_pair(selection_fg as i64, primary_accent as i64),
    );
    colors.insert(
        "selected_tab".to_string(),
        make_pair(selection_fg as i64, primary_accent as i64),
    );
    colors.insert(
        "selected_tab_text".to_string(),
        serde_json::Value::Number((selection_fg as i64).into()),
    );
    colors.insert(
        "input_box".to_string(),
        make_pair(text_fg as i64, surface_mid as i64),
    );
    colors.insert(
        "input_box_text".to_string(),
        serde_json::Value::Number((text_fg as i64).into()),
    );
    colors.insert(
        "input_box_unfocused".to_string(),
        make_pair(gutter_color as i64, surface_dark as i64),
    );
    colors.insert(
        "input_box_unfocused_text".to_string(),
        serde_json::Value::Number((gutter_color as i64).into()),
    );
    colors.insert(
        "unselected_tab".to_string(),
        make_pair(gutter_color as i64, -1),
    );
    colors.insert(
        "shortcut_key".to_string(),
        make_pair(secondary_accent as i64, -1),
    );
    colors.insert(
        "key_color".to_string(),
        make_pair(secondary_accent as i64, -1),
    );
    colors.insert("divider".to_string(), make_pair(border_color as i64, -1));
    colors.insert(
        "help_text".to_string(),
        make_pair(secondary_accent as i64, -1),
    );
    colors.insert("plugin".to_string(), make_pair(tertiary_accent as i64, -1));
    // 8b. Modal YES/NO button color: subtly lower luminance than border & scrollbar
    let (br, bg_g, bb) = indexed_to_rgb(border_color);
    let border_lum = color_luminance(br, bg_g, bb);
    let ref_lum = border_lum.min(primary.lum);
    let min_btn_lum = (bg_lum + 35.0).min(55.0);
    let modal_action_btn = ranked
        .iter()
        .copied()
        .filter(|c| {
            c.idx != bg_color
                && c.idx != border_color
                && c.idx != primary_accent
                && c.lum >= min_btn_lum
                && c.lum < ref_lum
        })
        .min_by(|a, b| {
            let target = (ref_lum - 18.0).max(min_btn_lum);
            (a.lum - target)
                .abs()
                .partial_cmp(&(b.lum - target).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|c| c.idx)
        .unwrap_or(secondary_accent);

    colors.insert(
        "window_close_button".to_string(),
        make_pair(primary_accent as i64, -1),
    );
    colors.insert(
        "scrollbar".to_string(),
        make_pair(primary_accent as i64, surface_mid as i64),
    );
    colors.insert("shadow".to_string(), make_pair(surface_dark as i64, -1));
    colors.insert(
        "modal_yes_button".to_string(),
        make_pair(modal_action_btn as i64, -1),
    );
    colors.insert(
        "modal_no_button".to_string(),
        make_pair(modal_action_btn as i64, -1),
    );
    colors.insert(
        "modal_cancel_button".to_string(),
        make_pair(gutter_color as i64, -1),
    );
    colors.insert("whitespace".to_string(), make_pair(gutter_color as i64, -1));
    colors.insert(
        "line_numbers".to_string(),
        make_pair(gutter_color as i64, -1),
    );
    colors.insert(
        "toast_info".to_string(),
        make_pair(primary_accent as i64, -1),
    );
    colors.insert(
        "toast_warning".to_string(),
        make_pair(toast_warn as i64, -1),
    );
    colors.insert("toast_error".to_string(), make_pair(toast_err as i64, -1));

    // 9. Populate default activity override maps (-1 inherit) and fill the `syntax:` sub-table
    //    with all 18 image-derived syntax & Markdown highlighting tokens.
    colors.extend(bashmenu_core::default_activity_overrides_map());
    let mut syn_map = serde_json::Map::new();
    syn_map.insert("text".to_string(), make_pair(text_fg as i64, -1));
    syn_map.insert("comment".to_string(), make_pair(gutter_color as i64, -1));
    syn_map.insert("keyword".to_string(), make_pair(primary_accent as i64, -1));
    syn_map.insert(
        "type_name".to_string(),
        make_pair(secondary_accent as i64, -1),
    );
    syn_map.insert(
        "function".to_string(),
        make_pair(tertiary_accent as i64, -1),
    );
    syn_map.insert("string".to_string(), make_pair(accent_3 as i64, -1));
    syn_map.insert("number".to_string(), make_pair(accent_4 as i64, -1));
    syn_map.insert("constant".to_string(), make_pair(accent_5 as i64, -1));
    syn_map.insert("variable".to_string(), make_pair(text_fg as i64, -1));
    syn_map.insert(
        "operator".to_string(),
        make_pair(secondary_accent as i64, -1),
    );
    syn_map.insert("attribute".to_string(), make_pair(accent_4 as i64, -1));
    syn_map.insert("heading".to_string(), make_pair(primary_accent as i64, -1));
    syn_map.insert(
        "heading_2".to_string(),
        make_pair(secondary_accent as i64, -1),
    );
    syn_map.insert(
        "heading_3".to_string(),
        make_pair(tertiary_accent as i64, -1),
    );
    syn_map.insert("emphasis".to_string(), make_pair(accent_3 as i64, -1));
    syn_map.insert("code".to_string(), make_pair(accent_4 as i64, -1));
    syn_map.insert("link".to_string(), make_pair(accent_5 as i64, -1));
    syn_map.insert("quote".to_string(), make_pair(gutter_color as i64, -1));
    syn_map.insert(
        "punctuation".to_string(),
        make_pair(border_color as i64, -1),
    );
    colors.insert("syntax".to_string(), serde_json::Value::Object(syn_map));

    Ok(colors)
}

/// Core Main Menu color token keys checked when determining whether a theme
/// has an authored Main Menu palette to derive from.
const MAIN_MENU_PALETTE_KEYS: &[&str] = &[
    "background",
    "title",
    "text",
    "highlight",
    "highlight_text",
    "border",
    "divider",
    "accent",
    "shortcut_key",
    "help_text",
    "plugin",
    "gutter",
    "footer",
];

/// Returns `true` if `theme` has at least two concrete (non-inherited) Main Menu
/// color tokens assigned across its palette tiers.
pub fn theme_has_main_menu_colors(theme: &bashmenu_core::Theme) -> bool {
    let tier_map = theme
        .colors_256
        .as_ref()
        .or(theme.colors_16.as_ref())
        .or(theme.colors_8.as_ref());
    let Some(map) = tier_map else {
        return false;
    };
    let mut concrete_count = 0usize;
    for &key in MAIN_MENU_PALETTE_KEYS {
        if let Some(val) = map.get(key) {
            if !crate::is_inherited_color_value(val) {
                concrete_count += 1;
                if concrete_count >= 2 {
                    return true;
                }
            }
        }
    }
    false
}

/// Derives a complete, harmonious 256-color palette (all UI tokens + `syntax:` sub-table)
/// from a theme's existing Main Menu color palette, preserving the Main Menu's own tokens.
pub fn derive_palette_from_main_menu(
    theme: &bashmenu_core::Theme,
) -> Result<std::collections::HashMap<String, serde_json::Value>, String> {
    if !theme_has_main_menu_colors(theme) {
        return Err("No Main Menu colors configured on this theme".to_string());
    }

    let styles = crate::ResolvedThemeStyles::from_theme_for_activity(
        theme,
        true,
        crate::ThemeActivity::MainMenu,
    );

    let to_idx = |c: Color, fallback: u8| -> u8 {
        match c {
            Color::Reset => fallback,
            Color::Indexed(i) => i,
            other => {
                let (r, g, b) = color_to_rgb(other);
                rgb_to_xterm256(r, g, b)
            }
        }
    };

    let bg_color = to_idx(styles.background, 16);
    let text_fg = to_idx(styles.text.fg.unwrap_or(Color::Indexed(255)), 255);
    let title_fg = to_idx(styles.title.fg.unwrap_or(Color::Indexed(text_fg)), text_fg);
    let border_fg = to_idx(styles.border, title_fg);
    let divider_fg = to_idx(
        styles.divider.fg.unwrap_or(Color::Indexed(border_fg)),
        border_fg,
    );
    let accent_fg = to_idx(
        styles.accent.fg.unwrap_or(Color::Indexed(title_fg)),
        title_fg,
    );
    let shortcut_fg = to_idx(
        styles.shortcut_key.fg.unwrap_or(Color::Indexed(accent_fg)),
        accent_fg,
    );
    let help_fg = to_idx(
        styles.help_text.fg.unwrap_or(Color::Indexed(accent_fg)),
        accent_fg,
    );
    let plugin_fg = to_idx(
        styles.plugin.fg.unwrap_or(Color::Indexed(accent_fg)),
        accent_fg,
    );
    let gutter_fg = to_idx(
        styles.gutter.fg.unwrap_or(Color::Indexed(border_fg)),
        border_fg,
    );
    let footer_fg = to_idx(
        styles.footer.fg.unwrap_or(Color::Indexed(gutter_fg)),
        gutter_fg,
    );
    let hl_bg = to_idx(
        styles.highlight.bg.unwrap_or(Color::Indexed(title_fg)),
        title_fg,
    );
    let hl_fg = to_idx(
        styles.highlight.fg.unwrap_or(Color::Indexed(bg_color)),
        bg_color,
    );

    // Subtle background-tinted surface tones derived from bg + border/gutter
    let blend_rgb = |c1: u8, c2: u8, t: f64| -> u8 {
        let (r1, g1, b1) = indexed_to_rgb(c1);
        let (r2, g2, b2) = indexed_to_rgb(c2);
        let r = ((r1 as f64) * (1.0 - t) + (r2 as f64) * t).round() as u8;
        let g = ((g1 as f64) * (1.0 - t) + (g2 as f64) * t).round() as u8;
        let b = ((b1 as f64) * (1.0 - t) + (b2 as f64) * t).round() as u8;
        rgb_to_xterm256(r, g, b)
    };
    let surface_dark = blend_rgb(bg_color, gutter_fg, 0.14);
    let surface_mid = blend_rgb(bg_color, border_fg, 0.24);
    let inner_border_fg = if gutter_fg != border_fg {
        gutter_fg
    } else {
        divider_fg
    };

    // Collect distinct accents from the Main Menu's own palette
    let mut accent_pool: Vec<u8> = Vec::new();
    for cand in [
        title_fg,
        accent_fg,
        shortcut_fg,
        plugin_fg,
        help_fg,
        hl_bg,
        border_fg,
        divider_fg,
    ] {
        if cand != bg_color && !accent_pool.contains(&cand) {
            accent_pool.push(cand);
        }
    }
    if accent_pool.is_empty() {
        accent_pool.push(text_fg);
    }
    let accent_at = |i: usize| -> u8 { accent_pool[i % accent_pool.len()] };

    // Pick warmest / red-closest and yellow-closest accents strictly from the Main Menu palette
    let pick_nearest_hue = |target_h: f64, exclude: Option<u8>, fallback: u8| -> u8 {
        accent_pool
            .iter()
            .copied()
            .filter(|&idx| Some(idx) != exclude)
            .min_by(|&a, &b| {
                let (ra, ga, ba) = indexed_to_rgb(a);
                let (rb, gb, bb) = indexed_to_rgb(b);
                let (ha, sa, _) = rgb_to_hsv(ra, ga, ba);
                let (hb, sb, _) = rgb_to_hsv(rb, gb, bb);
                let da = hue_distance(ha, target_h) + if sa < 0.15 { 0.5 } else { 0.0 };
                let db = hue_distance(hb, target_h) + if sb < 0.15 { 0.5 } else { 0.0 };
                da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
            })
            .unwrap_or(fallback)
    };
    let toast_err = pick_nearest_hue(0.0, None, accent_at(1));
    let toast_warn = pick_nearest_hue(0.12, Some(toast_err), accent_at(2));

    let make_pair = |fg: i64, bg: i64| -> serde_json::Value {
        serde_json::Value::Array(vec![
            serde_json::Value::Number(fg.into()),
            serde_json::Value::Number(bg.into()),
        ])
    };

    let mut colors = std::collections::HashMap::new();
    colors.insert(
        "background".to_string(),
        serde_json::Value::Number((bg_color as i64).into()),
    );
    colors.insert("title".to_string(), make_pair(title_fg as i64, -1));
    colors.insert("border".to_string(), make_pair(border_fg as i64, -1));
    colors.insert(
        "inner_border".to_string(),
        make_pair(inner_border_fg as i64, -1),
    );
    colors.insert("text".to_string(), make_pair(text_fg as i64, -1));
    colors.insert(
        "highlight".to_string(),
        make_pair(hl_fg as i64, hl_bg as i64),
    );
    colors.insert(
        "highlight_text".to_string(),
        serde_json::Value::Number((hl_fg as i64).into()),
    );
    colors.insert("accent".to_string(), make_pair(accent_fg as i64, -1));
    colors.insert("footer".to_string(), make_pair(footer_fg as i64, -1));
    colors.insert("gutter".to_string(), make_pair(gutter_fg as i64, -1));
    colors.insert(
        "selection".to_string(),
        make_pair(hl_fg as i64, hl_bg as i64),
    );
    colors.insert(
        "selected_tab".to_string(),
        make_pair(hl_fg as i64, hl_bg as i64),
    );
    colors.insert(
        "selected_tab_text".to_string(),
        serde_json::Value::Number((hl_fg as i64).into()),
    );
    colors.insert(
        "input_box".to_string(),
        make_pair(text_fg as i64, surface_mid as i64),
    );
    colors.insert(
        "input_box_text".to_string(),
        serde_json::Value::Number((text_fg as i64).into()),
    );
    colors.insert(
        "input_box_unfocused".to_string(),
        make_pair(gutter_fg as i64, surface_dark as i64),
    );
    colors.insert(
        "input_box_unfocused_text".to_string(),
        serde_json::Value::Number((gutter_fg as i64).into()),
    );
    colors.insert(
        "unselected_tab".to_string(),
        make_pair(gutter_fg as i64, -1),
    );
    colors.insert(
        "shortcut_key".to_string(),
        make_pair(shortcut_fg as i64, -1),
    );
    colors.insert("key_color".to_string(), make_pair(shortcut_fg as i64, -1));
    colors.insert("divider".to_string(), make_pair(divider_fg as i64, -1));
    colors.insert("help_text".to_string(), make_pair(help_fg as i64, -1));
    colors.insert("plugin".to_string(), make_pair(plugin_fg as i64, -1));
    // Modal YES/NO button color: subtly lower luminance than border & scrollbar
    let lum_of = |idx: u8| -> f64 {
        let (r, g, b) = indexed_to_rgb(idx);
        color_luminance(r, g, b)
    };
    let bg_lum = lum_of(bg_color);
    let ref_lum = lum_of(border_fg).min(lum_of(title_fg));
    let min_btn_lum = (bg_lum + 35.0).min(55.0);
    let modal_action_btn = accent_pool
        .iter()
        .copied()
        .filter(|&idx| {
            let l = lum_of(idx);
            idx != bg_color
                && idx != border_fg
                && idx != title_fg
                && l >= min_btn_lum
                && l < ref_lum
        })
        .min_by(|&a, &b| {
            let target = (ref_lum - 18.0).max(min_btn_lum);
            (lum_of(a) - target)
                .abs()
                .partial_cmp(&(lum_of(b) - target).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .unwrap_or_else(|| blend_rgb(border_fg, bg_color, 0.20));

    colors.insert(
        "window_close_button".to_string(),
        make_pair(title_fg as i64, -1),
    );
    colors.insert(
        "scrollbar".to_string(),
        make_pair(title_fg as i64, surface_mid as i64),
    );
    colors.insert("shadow".to_string(), make_pair(surface_dark as i64, -1));
    colors.insert(
        "modal_yes_button".to_string(),
        make_pair(modal_action_btn as i64, -1),
    );
    colors.insert(
        "modal_no_button".to_string(),
        make_pair(modal_action_btn as i64, -1),
    );
    colors.insert(
        "modal_cancel_button".to_string(),
        make_pair(gutter_fg as i64, -1),
    );
    colors.insert("whitespace".to_string(), make_pair(gutter_fg as i64, -1));
    colors.insert("line_numbers".to_string(), make_pair(gutter_fg as i64, -1));
    colors.insert("toast_info".to_string(), make_pair(title_fg as i64, -1));
    colors.insert(
        "toast_warning".to_string(),
        make_pair(toast_warn as i64, -1),
    );
    colors.insert("toast_error".to_string(), make_pair(toast_err as i64, -1));

    // Preserve exact authored Main Menu values (e.g. TrueColor `#RRGGBB` or named constants)
    if let Some(orig_256) = &theme.colors_256 {
        for &key in MAIN_MENU_PALETTE_KEYS {
            if let Some(orig_val) = orig_256.get(key) {
                if !crate::is_inherited_color_value(orig_val) {
                    colors.insert(key.to_string(), orig_val.clone());
                }
            }
        }
    }

    // Activity override maps (-1 inherit) + image/main-menu-derived `syntax:` sub-table
    colors.extend(bashmenu_core::default_activity_overrides_map());
    let mut syn_map = serde_json::Map::new();
    syn_map.insert("text".to_string(), make_pair(text_fg as i64, -1));
    syn_map.insert("comment".to_string(), make_pair(gutter_fg as i64, -1));
    syn_map.insert("keyword".to_string(), make_pair(accent_at(0) as i64, -1));
    syn_map.insert("type_name".to_string(), make_pair(accent_at(1) as i64, -1));
    syn_map.insert("function".to_string(), make_pair(accent_at(2) as i64, -1));
    syn_map.insert("string".to_string(), make_pair(accent_at(3) as i64, -1));
    syn_map.insert("number".to_string(), make_pair(accent_at(4) as i64, -1));
    syn_map.insert("constant".to_string(), make_pair(accent_at(5) as i64, -1));
    syn_map.insert("variable".to_string(), make_pair(text_fg as i64, -1));
    syn_map.insert("operator".to_string(), make_pair(accent_at(1) as i64, -1));
    syn_map.insert("attribute".to_string(), make_pair(accent_at(4) as i64, -1));
    syn_map.insert("heading".to_string(), make_pair(accent_at(0) as i64, -1));
    syn_map.insert("heading_2".to_string(), make_pair(accent_at(1) as i64, -1));
    syn_map.insert("heading_3".to_string(), make_pair(accent_at(2) as i64, -1));
    syn_map.insert("emphasis".to_string(), make_pair(accent_at(3) as i64, -1));
    syn_map.insert("code".to_string(), make_pair(accent_at(4) as i64, -1));
    syn_map.insert("link".to_string(), make_pair(accent_at(5) as i64, -1));
    syn_map.insert("quote".to_string(), make_pair(gutter_fg as i64, -1));
    syn_map.insert("punctuation".to_string(), make_pair(border_fg as i64, -1));
    colors.insert("syntax".to_string(), serde_json::Value::Object(syn_map));

    Ok(colors)
}

/// Canonical ANSI 16-color palette names.
pub const ANSI16_NAMES: [&str; 16] = [
    "COLOR_BLACK",
    "COLOR_RED",
    "COLOR_GREEN",
    "COLOR_YELLOW",
    "COLOR_BLUE",
    "COLOR_MAGENTA",
    "COLOR_CYAN",
    "COLOR_WHITE",
    "COLOR_GREY",
    "COLOR_BRIGHT_RED",
    "COLOR_BRIGHT_GREEN",
    "COLOR_BRIGHT_YELLOW",
    "COLOR_BRIGHT_BLUE",
    "COLOR_BRIGHT_MAGENTA",
    "COLOR_BRIGHT_CYAN",
    "COLOR_BRIGHT_WHITE",
];

/// Canonical ANSI 8-color palette names.
pub const ANSI8_NAMES: [&str; 8] = [
    "COLOR_BLACK",
    "COLOR_RED",
    "COLOR_GREEN",
    "COLOR_YELLOW",
    "COLOR_BLUE",
    "COLOR_MAGENTA",
    "COLOR_CYAN",
    "COLOR_WHITE",
];

/// Maps an RGB triplet to the closest canonical ANSI 16-color name.
pub fn rgb_to_ansi16_name(r: u8, g: u8, b: u8) -> &'static str {
    let (h, s, v) = rgb_to_hsv(r, g, b);
    let lum = color_luminance(r, g, b);

    if lum < 18.0 {
        return "COLOR_BLACK";
    }
    if s < 0.18 {
        if lum < 150.0 {
            "COLOR_GREY"
        } else if lum < 225.0 {
            "COLOR_WHITE"
        } else {
            "COLOR_BRIGHT_WHITE"
        }
    } else {
        let is_bright = lum >= 115.0 || v >= 0.75;
        if !(0.05..0.95).contains(&h) {
            if is_bright {
                "COLOR_BRIGHT_RED"
            } else {
                "COLOR_RED"
            }
        } else if h < 0.18 {
            if is_bright {
                "COLOR_BRIGHT_YELLOW"
            } else {
                "COLOR_YELLOW"
            }
        } else if h < 0.42 {
            if is_bright {
                "COLOR_BRIGHT_GREEN"
            } else {
                "COLOR_GREEN"
            }
        } else if h < 0.58 {
            if is_bright {
                "COLOR_BRIGHT_CYAN"
            } else {
                "COLOR_CYAN"
            }
        } else if h < 0.75 {
            if is_bright {
                "COLOR_BRIGHT_BLUE"
            } else {
                "COLOR_BLUE"
            }
        } else if is_bright {
            "COLOR_BRIGHT_MAGENTA"
        } else {
            "COLOR_MAGENTA"
        }
    }
}

/// Maps an RGB triplet to the closest canonical ANSI 8-color name.
pub fn rgb_to_ansi8_name(r: u8, g: u8, b: u8) -> &'static str {
    let (h, s, _v) = rgb_to_hsv(r, g, b);
    let lum = color_luminance(r, g, b);

    if lum < 32.0 {
        return "COLOR_BLACK";
    }
    if s < 0.18 {
        if lum >= 110.0 {
            "COLOR_WHITE"
        } else {
            "COLOR_BLACK"
        }
    } else if !(0.05..0.95).contains(&h) {
        "COLOR_RED"
    } else if h < 0.18 {
        "COLOR_YELLOW"
    } else if h < 0.42 {
        "COLOR_GREEN"
    } else if h < 0.58 {
        "COLOR_CYAN"
    } else if h < 0.75 {
        "COLOR_BLUE"
    } else {
        "COLOR_MAGENTA"
    }
}

/// Downsamples an arbitrary color value (sequence, number, hex string,
/// or named token) into a valid ANSI 16-color representation.
pub fn downsample_color_value_to_16(val: &serde_json::Value) -> serde_json::Value {
    match val {
        serde_json::Value::Array(seq) => {
            serde_json::Value::Array(seq.iter().map(downsample_color_value_to_16).collect())
        }
        serde_json::Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (k, v) in map {
                out.insert(k.clone(), downsample_color_value_to_16(v));
            }
            serde_json::Value::Object(out)
        }
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                if i < 0 {
                    serde_json::Value::Number((-1).into())
                } else if i < 16 {
                    serde_json::Value::String(ANSI16_NAMES[i as usize].to_string())
                } else if i <= 255 {
                    let (r, g, b) = indexed_to_rgb(i as u8);
                    serde_json::Value::String(rgb_to_ansi16_name(r, g, b).to_string())
                } else {
                    val.clone()
                }
            } else {
                val.clone()
            }
        }
        serde_json::Value::String(s) => {
            let s_trim = s.trim();
            if s_trim == "-1" {
                return serde_json::Value::Number((-1).into());
            }
            if let Ok(i) = s_trim.parse::<i64>() {
                return downsample_color_value_to_16(&serde_json::Value::Number(i.into()));
            }
            if s_trim.starts_with('#') {
                let hex = s_trim.trim_start_matches('#');
                if hex.len() == 6 {
                    if let Ok(rgb) = u32::from_str_radix(hex, 16) {
                        let r = ((rgb >> 16) & 0xFF) as u8;
                        let g = ((rgb >> 8) & 0xFF) as u8;
                        let b = (rgb & 0xFF) as u8;
                        return serde_json::Value::String(rgb_to_ansi16_name(r, g, b).to_string());
                    }
                }
            }
            let upper = s_trim.to_uppercase();
            if ANSI16_NAMES.contains(&upper.as_str()) {
                return serde_json::Value::String(upper);
            }
            if let Some(c) = crate::style::parse_color_value(val) {
                if c == ratatui::style::Color::Reset {
                    serde_json::Value::Number((-1).into())
                } else {
                    let (r, g, b) = color_to_rgb(c);
                    serde_json::Value::String(rgb_to_ansi16_name(r, g, b).to_string())
                }
            } else {
                val.clone()
            }
        }
        _ => val.clone(),
    }
}

/// Downsamples an arbitrary color value (sequence, number, hex string,
/// or named token) into a valid ANSI 8-color representation.
pub fn downsample_color_value_to_8(val: &serde_json::Value) -> serde_json::Value {
    match val {
        serde_json::Value::Array(seq) => {
            serde_json::Value::Array(seq.iter().map(downsample_color_value_to_8).collect())
        }
        serde_json::Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (k, v) in map {
                out.insert(k.clone(), downsample_color_value_to_8(v));
            }
            serde_json::Value::Object(out)
        }
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                if i < 0 {
                    serde_json::Value::Number((-1).into())
                } else if i < 8 {
                    serde_json::Value::String(ANSI8_NAMES[i as usize].to_string())
                } else if i < 16 {
                    let name = if i == 8 {
                        "COLOR_BLACK"
                    } else {
                        ANSI8_NAMES[(i % 8) as usize]
                    };
                    serde_json::Value::String(name.to_string())
                } else if i <= 255 {
                    let (r, g, b) = indexed_to_rgb(i as u8);
                    serde_json::Value::String(rgb_to_ansi8_name(r, g, b).to_string())
                } else {
                    val.clone()
                }
            } else {
                val.clone()
            }
        }
        serde_json::Value::String(s) => {
            let s_trim = s.trim();
            if s_trim == "-1" {
                return serde_json::Value::Number((-1).into());
            }
            if let Ok(i) = s_trim.parse::<i64>() {
                return downsample_color_value_to_8(&serde_json::Value::Number(i.into()));
            }
            if s_trim.starts_with('#') {
                let hex = s_trim.trim_start_matches('#');
                if hex.len() == 6 {
                    if let Ok(rgb) = u32::from_str_radix(hex, 16) {
                        let r = ((rgb >> 16) & 0xFF) as u8;
                        let g = ((rgb >> 8) & 0xFF) as u8;
                        let b = (rgb & 0xFF) as u8;
                        return serde_json::Value::String(rgb_to_ansi8_name(r, g, b).to_string());
                    }
                }
            }
            let upper = s_trim.to_uppercase();
            if ANSI8_NAMES.contains(&upper.as_str()) {
                return serde_json::Value::String(upper);
            }
            match upper.as_str() {
                "COLOR_BRIGHT_RED" => return serde_json::Value::String("COLOR_RED".to_string()),
                "COLOR_BRIGHT_GREEN" => {
                    return serde_json::Value::String("COLOR_GREEN".to_string())
                }
                "COLOR_BRIGHT_YELLOW" => {
                    return serde_json::Value::String("COLOR_YELLOW".to_string())
                }
                "COLOR_BRIGHT_BLUE" => return serde_json::Value::String("COLOR_BLUE".to_string()),
                "COLOR_BRIGHT_MAGENTA" => {
                    return serde_json::Value::String("COLOR_MAGENTA".to_string())
                }
                "COLOR_BRIGHT_CYAN" => return serde_json::Value::String("COLOR_CYAN".to_string()),
                "COLOR_BRIGHT_WHITE" => {
                    return serde_json::Value::String("COLOR_WHITE".to_string())
                }
                "COLOR_BRIGHT_BLACK" | "COLOR_GREY" | "COLOR_GRAY" => {
                    return serde_json::Value::String("COLOR_BLACK".to_string())
                }
                _ => {}
            }
            if let Some(c) = crate::style::parse_color_value(val) {
                if c == ratatui::style::Color::Reset {
                    serde_json::Value::Number((-1).into())
                } else {
                    let (r, g, b) = color_to_rgb(c);
                    serde_json::Value::String(rgb_to_ansi8_name(r, g, b).to_string())
                }
            } else {
                val.clone()
            }
        }
        _ => val.clone(),
    }
}

/// Downsamples a 256-color palette map into an ANSI 16-color fallback palette map.
pub fn downsample_palette_to_16(
    palette_256: &std::collections::HashMap<String, serde_json::Value>,
) -> std::collections::HashMap<String, serde_json::Value> {
    let mut out = std::collections::HashMap::new();
    for (k, v) in palette_256 {
        out.insert(k.clone(), downsample_color_value_to_16(v));
    }
    out
}

/// Downsamples a 256-color palette map into an ANSI 8-color fallback palette map.
pub fn downsample_palette_to_8(
    palette_256: &std::collections::HashMap<String, serde_json::Value>,
) -> std::collections::HashMap<String, serde_json::Value> {
    let mut out = std::collections::HashMap::new();
    for (k, v) in palette_256 {
        out.insert(k.clone(), downsample_color_value_to_8(v));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_downsample_to_proxy_caps_large_images_and_preserves_aspect() {
        let large = image::DynamicImage::ImageRgb8(RgbImage::new(1920, 1080));
        let proxy = WallpaperCompositor::downsample_to_proxy(large);
        assert!(proxy.width() <= WALLPAPER_PROXY_MAX_WIDTH);
        assert!(proxy.height() <= WALLPAPER_PROXY_MAX_HEIGHT);
        assert_eq!(proxy.dimensions(), (640, 360));

        // Portrait image preserves aspect ratio within cap
        let portrait = image::DynamicImage::ImageRgb8(RgbImage::new(1080, 1920));
        let portrait_proxy = WallpaperCompositor::downsample_to_proxy(portrait);
        assert!(portrait_proxy.width() <= WALLPAPER_PROXY_MAX_WIDTH);
        assert!(portrait_proxy.height() <= WALLPAPER_PROXY_MAX_HEIGHT);
        assert_eq!(portrait_proxy.height(), 360);
        assert!(portrait_proxy.width() <= 203 && portrait_proxy.width() >= 202);

        // Smaller image is kept at native resolution
        let small = image::DynamicImage::ImageRgb8(RgbImage::new(320, 200));
        let small_proxy = WallpaperCompositor::downsample_to_proxy(small);
        assert_eq!(small_proxy.dimensions(), (320, 200));
    }

    #[test]
    fn test_wallpaper_compositor_clone_shares_arc_buffers() {
        let mut comp = WallpaperCompositor::new(WallpaperConfig::default());
        comp.raw_image = Some(Arc::new(RgbImage::new(32, 16)));
        comp.cached_grid = Some(Arc::new(WallpaperGrid {
            width: 4,
            height: 2,
            cells: Vec::new(),
        }));

        let cloned = comp.clone();
        assert!(Arc::ptr_eq(
            comp.raw_image.as_ref().unwrap(),
            cloned.raw_image.as_ref().unwrap()
        ));
        assert!(Arc::ptr_eq(
            comp.cached_grid.as_ref().unwrap(),
            cloned.cached_grid.as_ref().unwrap()
        ));
        assert_eq!(cloned.cached_image_dimensions(), Some((32, 16)));
    }

    #[test]
    fn test_composite_buffer_with_tints_blends_wallpaper_and_preserves_highlights() {
        let area = Rect::new(0, 0, 3, 1);
        let theme_bg = Color::Rgb(0, 0, 0);
        let mut buf = Buffer::empty(area);
        buf[(0, 0)].set_symbol(" ").set_bg(theme_bg);
        buf[(1, 0)].set_symbol("A").set_bg(theme_bg);
        buf[(2, 0)].set_symbol("H").set_bg(Color::Rgb(10, 20, 30)); // explicit highlight

        let grid = WallpaperGrid {
            width: 3,
            height: 1,
            cells: vec![
                WallpaperCell::new(
                    Color::Rgb(200, 100, 100),
                    Color::Rgb(100, 200, 100),
                    Color::Rgb(100, 100, 200),
                );
                3
            ],
        };
        let tints = [TintRegion {
            rect: area,
            color: Color::Rgb(0, 0, 0),
            opacity: 50,
        }];

        composite_buffer_with_tints(
            area,
            &mut buf,
            &grid,
            theme_bg,
            &tints,
            ColorTier::TrueColor,
        );

        // Padding cell gets half-block symbol with darkened upper/lower colors
        assert_eq!(buf[(0, 0)].symbol(), "▀");
        assert_eq!(buf[(0, 0)].fg, Color::Rgb(100, 50, 50));
        assert_eq!(buf[(0, 0)].bg, Color::Rgb(50, 100, 50));
        // Text cell gets darkened avg_bg
        assert_eq!(buf[(1, 0)].symbol(), "A");
        assert_eq!(buf[(1, 0)].bg, Color::Rgb(50, 50, 100));
        // Highlight cell stays untouched
        assert_eq!(buf[(2, 0)].symbol(), "H");
        assert_eq!(buf[(2, 0)].bg, Color::Rgb(10, 20, 30));
    }

    #[test]
    fn test_apply_buffer_tints_without_wallpaper_and_preserves_highlights() {
        let area = Rect::new(0, 0, 3, 1);
        let theme_bg = Color::Rgb(20, 20, 40);
        let mut buf = Buffer::empty(area);
        buf[(0, 0)].set_symbol(" ").set_bg(theme_bg);
        buf[(1, 0)].set_symbol("B").set_bg(Color::Reset);
        buf[(2, 0)].set_symbol("H").set_bg(Color::Rgb(200, 0, 0));

        let tints = [TintRegion {
            rect: Rect::new(0, 0, 3, 1),
            color: Color::Rgb(220, 220, 240),
            opacity: 50,
        }];

        apply_buffer_tints(area, &mut buf, &tints, theme_bg, ColorTier::TrueColor);

        assert_eq!(buf[(0, 0)].bg, Color::Rgb(120, 120, 140));
        assert_eq!(buf[(1, 0)].bg, Color::Rgb(120, 120, 140));
        assert_eq!(buf[(2, 0)].bg, Color::Rgb(200, 0, 0));
    }

    #[test]
    fn test_apply_buffer_tints_composes_nested_regions_while_preserving_highlights() {
        let area = Rect::new(0, 0, 3, 1);
        let theme_bg = Color::Rgb(0, 0, 0);
        let mut buf = Buffer::empty(area);
        buf[(0, 0)].set_symbol("A").set_bg(theme_bg);
        buf[(1, 0)].set_symbol("B").set_bg(Color::Reset);
        buf[(2, 0)].set_symbol("H").set_bg(Color::Rgb(200, 0, 0));

        // Outer body tint (50% toward 200,0,0 -> 100,0,0), then inner cell tint
        // on x=1 (50% toward 0,200,0 -> 50,100,0) and x=2 (highlighted, untouched).
        let tints = [
            TintRegion {
                rect: Rect::new(0, 0, 3, 1),
                color: Color::Rgb(200, 0, 0),
                opacity: 50,
            },
            TintRegion {
                rect: Rect::new(1, 0, 2, 1),
                color: Color::Rgb(0, 200, 0),
                opacity: 50,
            },
        ];

        apply_buffer_tints(area, &mut buf, &tints, theme_bg, ColorTier::TrueColor);

        assert_eq!(buf[(0, 0)].bg, Color::Rgb(100, 0, 0));
        assert_eq!(buf[(1, 0)].bg, Color::Rgb(50, 100, 0));
        assert_eq!(buf[(2, 0)].bg, Color::Rgb(200, 0, 0));
    }
}

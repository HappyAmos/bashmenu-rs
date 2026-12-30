//! Direct Linux Framebuffer (/dev/fb0) rendering engine.
//!
//! Provides native, self-contained framebuffer detection, ioctl querying
//! (FBIOGET_VSCREENINFO / FBIOGET_FSCREENINFO), memory mapping, and direct
//! 16-bit and 32-bit TrueColor image blitting and Ratatui buffer compositing
//! on minimal Linux consoles.

use crate::fb_font::{draw_bitmap_glyph, draw_procedural_glyph, CellPixelRect, FbTtfFont};
use crate::wallpaper::{
    blend_rgb_towards, cell_rect_to_pixel_bounds, color_to_rgb, gradient_cache_key,
    render_gradient_image, resolve_wallpaper_path, scale_image, TintRegion,
};
use bashmenu_core::WallpaperConfig;
use image::{imageops, Rgb, RgbImage};
use ratatui::buffer::Buffer;
use ratatui::style::{Color, Modifier};
use std::path::Path;

/// Formats a 24-bit RGB pixel into a 32-bit pixel value matching framebuffer
/// bitfields.
pub fn format_pixel_32(
    r: u8,
    g: u8,
    b: u8,
    red_offset: u32,
    green_offset: u32,
    blue_offset: u32,
) -> u32 {
    ((r as u32) << red_offset) | ((g as u32) << green_offset) | ((b as u32) << blue_offset)
}

/// Formats a 24-bit RGB pixel into a standard 16-bit RGB565 pixel value.
pub fn format_pixel_16(r: u8, g: u8, b: u8) -> u16 {
    let r5 = (r >> 3) as u16;
    let g6 = (g >> 2) as u16;
    let b5 = (b >> 3) as u16;
    (r5 << 11) | (g6 << 5) | b5
}

/// Writes a single `(r, g, b)` pixel at `(px, py)` into a framebuffer slice.
#[inline]
#[allow(clippy::too_many_arguments)]
pub fn write_pixel_to_slice(
    target: &mut [u8],
    px: u32,
    py: u32,
    width: u32,
    height: u32,
    line_length: u32,
    bpp: u32,
    red_offset: u32,
    green_offset: u32,
    blue_offset: u32,
    r: u8,
    g: u8,
    b: u8,
) {
    if px >= width || py >= height {
        return;
    }
    let bpp_bytes = (bpp / 8) as usize;
    if bpp_bytes == 0 {
        return;
    }
    let px_offset = (py as usize) * (line_length as usize) + (px as usize) * bpp_bytes;
    if px_offset + bpp_bytes > target.len() {
        return;
    }
    if bpp == 32 {
        let val = format_pixel_32(r, g, b, red_offset, green_offset, blue_offset);
        target[px_offset..px_offset + 4].copy_from_slice(&val.to_ne_bytes());
    } else if bpp == 16 {
        let val = format_pixel_16(r, g, b);
        target[px_offset..px_offset + 2].copy_from_slice(&val.to_ne_bytes());
    } else if bpp == 24 {
        if red_offset == 16 {
            target[px_offset] = b;
            target[px_offset + 1] = g;
            target[px_offset + 2] = r;
        } else {
            target[px_offset] = r;
            target[px_offset + 1] = g;
            target[px_offset + 2] = b;
        }
    }
}

/// Alpha-blends foreground `(r, g, b)` with coverage `alpha` (`0..=255`) onto
/// the existing pixel at `(px, py)` in a framebuffer backbuffer slice.
#[inline]
#[allow(clippy::too_many_arguments)]
pub fn blend_pixel_in_slice(
    target: &mut [u8],
    px: u32,
    py: u32,
    width: u32,
    height: u32,
    line_length: u32,
    bpp: u32,
    red_offset: u32,
    green_offset: u32,
    blue_offset: u32,
    r: u8,
    g: u8,
    b: u8,
    alpha: u8,
) {
    if alpha == 0 || px >= width || py >= height {
        return;
    }
    if alpha == 255 {
        write_pixel_to_slice(
            target,
            px,
            py,
            width,
            height,
            line_length,
            bpp,
            red_offset,
            green_offset,
            blue_offset,
            r,
            g,
            b,
        );
        return;
    }
    let bpp_bytes = (bpp / 8) as usize;
    if bpp_bytes == 0 {
        return;
    }
    let px_offset = (py as usize) * (line_length as usize) + (px as usize) * bpp_bytes;
    if px_offset + bpp_bytes > target.len() {
        return;
    }

    let (bg_r, bg_g, bg_b) = if bpp == 32 {
        let cur = u32::from_ne_bytes([
            target[px_offset],
            target[px_offset + 1],
            target[px_offset + 2],
            target[px_offset + 3],
        ]);
        (
            ((cur >> red_offset) & 0xFF) as u8,
            ((cur >> green_offset) & 0xFF) as u8,
            ((cur >> blue_offset) & 0xFF) as u8,
        )
    } else if bpp == 16 {
        let cur = u16::from_ne_bytes([target[px_offset], target[px_offset + 1]]);
        let r5 = ((cur >> 11) & 0x1F) as u8;
        let g6 = ((cur >> 5) & 0x3F) as u8;
        let b5 = (cur & 0x1F) as u8;
        (
            (r5 << 3) | (r5 >> 2),
            (g6 << 2) | (g6 >> 4),
            (b5 << 3) | (b5 >> 2),
        )
    } else if bpp == 24 {
        if red_offset == 16 {
            (
                target[px_offset + 2],
                target[px_offset + 1],
                target[px_offset],
            )
        } else {
            (
                target[px_offset],
                target[px_offset + 1],
                target[px_offset + 2],
            )
        }
    } else {
        return;
    };

    let a = alpha as u16;
    let inv = 255 - a;
    let out_r = ((r as u16 * a + bg_r as u16 * inv + 127) / 255) as u8;
    let out_g = ((g as u16 * a + bg_g as u16 * inv + 127) / 255) as u8;
    let out_b = ((b as u16 * a + bg_b as u16 * inv + 127) / 255) as u8;

    if bpp == 32 {
        let val = format_pixel_32(out_r, out_g, out_b, red_offset, green_offset, blue_offset);
        target[px_offset..px_offset + 4].copy_from_slice(&val.to_ne_bytes());
    } else if bpp == 16 {
        let val = format_pixel_16(out_r, out_g, out_b);
        target[px_offset..px_offset + 2].copy_from_slice(&val.to_ne_bytes());
    } else if bpp == 24 {
        if red_offset == 16 {
            target[px_offset] = out_b;
            target[px_offset + 1] = out_g;
            target[px_offset + 2] = out_r;
        } else {
            target[px_offset] = out_r;
            target[px_offset + 1] = out_g;
            target[px_offset + 2] = out_b;
        }
    }
}

/// Fills a rectangular pixel region `(x0..x1, y0..y1)` with a solid RGB color
/// using pre-encoded pixel bytes per scanline.
#[inline]
#[allow(clippy::too_many_arguments)]
fn fill_rect_solid(
    target: &mut [u8],
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    width: u32,
    height: u32,
    line_length: u32,
    bpp: u32,
    red_offset: u32,
    green_offset: u32,
    blue_offset: u32,
    r: u8,
    g: u8,
    b: u8,
) {
    let bpp_bytes = (bpp / 8) as usize;
    if bpp_bytes == 0 || x0 >= x1 || y0 >= y1 {
        return;
    }
    let rx1 = x1.min(width);
    let ry1 = y1.min(height);
    if x0 >= rx1 || y0 >= ry1 {
        return;
    }
    let stride = line_length as usize;
    let x_start = (x0 as usize) * bpp_bytes;
    let x_end = (rx1 as usize) * bpp_bytes;

    if bpp == 32 {
        let bytes = format_pixel_32(r, g, b, red_offset, green_offset, blue_offset).to_ne_bytes();
        for py in y0..ry1 {
            let row_start = (py as usize) * stride + x_start;
            let row_end = (py as usize) * stride + x_end;
            if row_end > target.len() {
                break;
            }
            for chunk in target[row_start..row_end].as_chunks_mut::<4>().0 {
                *chunk = bytes;
            }
        }
    } else if bpp == 16 {
        let bytes = format_pixel_16(r, g, b).to_ne_bytes();
        for py in y0..ry1 {
            let row_start = (py as usize) * stride + x_start;
            let row_end = (py as usize) * stride + x_end;
            if row_end > target.len() {
                break;
            }
            for chunk in target[row_start..row_end].as_chunks_mut::<2>().0 {
                *chunk = bytes;
            }
        }
    } else if bpp == 24 {
        let bytes = if red_offset == 16 {
            [b, g, r]
        } else {
            [r, g, b]
        };
        for py in y0..ry1 {
            let row_start = (py as usize) * stride + x_start;
            let row_end = (py as usize) * stride + x_end;
            if row_end > target.len() {
                break;
            }
            for chunk in target[row_start..row_end].as_chunks_mut::<3>().0 {
                *chunk = bytes;
            }
        }
    }
}

/// Copies a rectangular pixel region `(x0..x1, y0..y1)` from `src` (e.g. a
/// pre-scaled wallpaper buffer) into `target`.
#[inline]
#[allow(clippy::too_many_arguments)]
fn copy_rect_from_slice(
    src: &[u8],
    target: &mut [u8],
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    width: u32,
    height: u32,
    line_length: u32,
    bpp: u32,
) {
    let bpp_bytes = (bpp / 8) as usize;
    if bpp_bytes == 0 || x0 >= x1 || y0 >= y1 {
        return;
    }
    let rx1 = x1.min(width);
    let ry1 = y1.min(height);
    if x0 >= rx1 || y0 >= ry1 {
        return;
    }
    let stride = line_length as usize;
    let x_start = (x0 as usize) * bpp_bytes;
    let x_end = (rx1 as usize) * bpp_bytes;
    let max_len = src.len().min(target.len());
    for py in y0..ry1 {
        let row_start = (py as usize) * stride + x_start;
        let row_end = (py as usize) * stride + x_end;
        if row_end > max_len {
            break;
        }
        target[row_start..row_end].copy_from_slice(&src[row_start..row_end]);
    }
}

/// Blits an RGB image into an in-memory buffer using 32-bit or 16-bit layouts.
#[allow(clippy::too_many_arguments)]
pub fn blit_rgb_to_buffer(
    img: &RgbImage,
    target: &mut [u8],
    width: u32,
    height: u32,
    line_length: u32,
    bpp: u32,
    red_offset: u32,
    green_offset: u32,
    blue_offset: u32,
) {
    let scaled = if img.width() != width || img.height() != height {
        imageops::resize(img, width, height, imageops::FilterType::Triangle)
    } else {
        img.clone()
    };

    for y in 0..height {
        for x in 0..width {
            let pixel = scaled.get_pixel(x, y);
            write_pixel_to_slice(
                target,
                x,
                y,
                width,
                height,
                line_length,
                bpp,
                red_offset,
                green_offset,
                blue_offset,
                pixel[0],
                pixel[1],
                pixel[2],
            );
        }
    }
}

/// Renders a Ratatui [`Buffer`] into a raw framebuffer byte slice in TrueColor.
///
/// When `wallpaper_slice` is `Some`, it is copied as the full-resolution base
/// backdrop and preserved wherever `cell.bg == Color::Reset` (and not
/// `Modifier::REVERSED`).
#[allow(clippy::too_many_arguments)]
pub fn render_ratatui_buffer_to_slice(
    buf: &Buffer,
    default_bg: Color,
    wallpaper_slice: Option<&[u8]>,
    target: &mut [u8],
    width: u32,
    height: u32,
    line_length: u32,
    bpp: u32,
    red_offset: u32,
    green_offset: u32,
    blue_offset: u32,
) {
    let _ = render_ratatui_buffer_to_slice_incremental(
        buf,
        None,
        default_bg,
        wallpaper_slice,
        None,
        target,
        width,
        height,
        line_length,
        bpp,
        red_offset,
        green_offset,
        blue_offset,
    );
}

/// Merges `[y0, y1)` into `bands`, maintaining sorted, non-overlapping bands.
fn merge_dirty_band(bands: &mut Vec<(u32, u32)>, y0: u32, y1: u32) {
    if y0 >= y1 {
        return;
    }
    if let Some(last) = bands.last() {
        if y0 > last.1 {
            bands.push((y0, y1));
            return;
        }
    }
    let can_fast_merge = match bands.as_slice() {
        [.., prev, last] => y0 > prev.1 && y0 <= last.1 && y1 >= last.0,
        [last] => y0 <= last.1 && y1 >= last.0,
        [] => false,
    };
    if can_fast_merge {
        if let Some(last) = bands.last_mut() {
            last.0 = last.0.min(y0);
            last.1 = last.1.max(y1);
            return;
        }
    }
    bands.push((y0, y1));
    if bands.len() > 1 {
        bands.sort_unstable_by_key(|b| b.0);
        let mut write = 0usize;
        for read in 1..bands.len() {
            if bands[read].0 <= bands[write].1 {
                bands[write].1 = bands[write].1.max(bands[read].1);
            } else {
                write += 1;
                bands[write] = bands[read];
            }
        }
        bands.truncate(write + 1);
    }
}

/// Incrementally renders a Ratatui [`Buffer`] into a framebuffer backbuffer
/// slice, optionally diffing against `prev_buf` and rasterizing glyphs with an
/// optional [`FbTtfFont`] (with anti-aliased alpha blitting).
///
/// Returns `Some((dirty_y_min, dirty_y_max))` covering the vertical pixel range
/// modified in `target`, or `None` if no cells changed.
#[allow(clippy::too_many_arguments)]
pub fn render_ratatui_buffer_to_slice_incremental(
    buf: &Buffer,
    prev_buf: Option<&Buffer>,
    default_bg: Color,
    wallpaper_slice: Option<&[u8]>,
    ttf_font: Option<&mut FbTtfFont>,
    target: &mut [u8],
    width: u32,
    height: u32,
    line_length: u32,
    bpp: u32,
    red_offset: u32,
    green_offset: u32,
    blue_offset: u32,
) -> Option<(u32, u32)> {
    let mut bands = Vec::new();
    render_ratatui_buffer_to_slice_incremental_bands(
        buf,
        prev_buf,
        default_bg,
        wallpaper_slice,
        ttf_font,
        target,
        width,
        height,
        line_length,
        bpp,
        red_offset,
        green_offset,
        blue_offset,
        &mut bands,
    );
    if bands.is_empty() {
        None
    } else {
        Some((bands[0].0, bands[bands.len() - 1].1))
    }
}

/// Renders `buf` incrementally into `target`, appending coalesced dirty pixel
/// row bands `[y0, y1)` into `out_bands`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_ratatui_buffer_to_slice_incremental_bands(
    buf: &Buffer,
    prev_buf: Option<&Buffer>,
    default_bg: Color,
    wallpaper_slice: Option<&[u8]>,
    mut ttf_font: Option<&mut FbTtfFont>,
    target: &mut [u8],
    width: u32,
    height: u32,
    line_length: u32,
    bpp: u32,
    red_offset: u32,
    green_offset: u32,
    blue_offset: u32,
    out_bands: &mut Vec<(u32, u32)>,
) {
    out_bands.clear();
    let cols = buf.area.width as u32;
    let rows = buf.area.height as u32;
    if cols == 0 || rows == 0 || width == 0 || height == 0 {
        return;
    }

    let can_diff = prev_buf.is_some_and(|p| p.area == buf.area);
    let has_full_res_wallpaper = wallpaper_slice.is_some();

    if !can_diff {
        if let Some(wp) = wallpaper_slice {
            let copy_len = target.len().min(wp.len());
            target[..copy_len].copy_from_slice(&wp[..copy_len]);
        }
    }

    let default_bg_rgb = if default_bg == Color::Reset {
        (0, 0, 0)
    } else {
        color_to_rgb(default_bg)
    };

    for row in 0..rows {
        let y0 = (row * height) / rows;
        let y1 = ((row + 1) * height) / rows;
        if y0 >= y1 {
            continue;
        }

        // Fast row-level skip when diffing against the previous frame.
        if let Some(prev) = prev_buf.filter(|_| can_diff) {
            let mut row_dirty = false;
            for col in 0..cols {
                let pos = (buf.area.x + col as u16, buf.area.y + row as u16);
                if buf[pos] != prev[pos] {
                    row_dirty = true;
                    break;
                }
            }
            if !row_dirty {
                continue;
            }
        }

        if can_diff {
            merge_dirty_band(out_bands, y0, y1);
        }

        let mut skip_next_wide = false;
        for col in 0..cols {
            let x0 = (col * width) / cols;
            let x1 = ((col + 1) * width) / cols;
            if x0 >= x1 {
                continue;
            }

            let pos = (buf.area.x + col as u16, buf.area.y + row as u16);
            let cell = &buf[pos];
            let sym = cell.symbol();
            let ch = sym.chars().next().unwrap_or(' ');
            let is_wide =
                unicode_width::UnicodeWidthChar::width(ch).unwrap_or(1) > 1 && col + 1 < cols;

            if skip_next_wide {
                skip_next_wide = false;
                continue;
            }

            if is_wide {
                skip_next_wide = true;
            }

            // Cell-level skip when diffing (also repaint if previous or adjacent
            // wide cell changed so wide glyphs never leave stale pixels).
            if let Some(prev) = prev_buf.filter(|_| can_diff) {
                let mut cell_dirty = *cell != prev[pos];
                if !cell_dirty && is_wide {
                    let next_pos = (buf.area.x + col as u16 + 1, buf.area.y + row as u16);
                    cell_dirty = buf[next_pos] != prev[next_pos];
                }
                if !cell_dirty && col > 0 {
                    let prev_pos = (buf.area.x + col as u16 - 1, buf.area.y + row as u16);
                    let prev_ch = prev[prev_pos].symbol().chars().next().unwrap_or(' ');
                    if unicode_width::UnicodeWidthChar::width(prev_ch).unwrap_or(1) > 1
                        && buf[prev_pos] != prev[prev_pos]
                    {
                        cell_dirty = true;
                    }
                }
                if !cell_dirty {
                    continue;
                }
            }

            let glyph_x1 = if is_wide {
                ((col + 2) * width) / cols
            } else {
                x1
            };

            let mut fg_rgb = if cell.fg == Color::Reset {
                (255, 255, 255)
            } else {
                color_to_rgb(cell.fg)
            };

            let transparent_bg = has_full_res_wallpaper
                && !cell.modifier.contains(Modifier::REVERSED)
                && cell.bg == Color::Reset;

            let mut bg_rgb = if cell.bg == Color::Reset {
                default_bg_rgb
            } else {
                color_to_rgb(cell.bg)
            };

            if cell.modifier.contains(Modifier::REVERSED) {
                std::mem::swap(&mut fg_rgb, &mut bg_rgb);
            }

            if cell.modifier.contains(Modifier::DIM) {
                fg_rgb = (
                    ((fg_rgb.0 as u16 * 6) / 10) as u8,
                    ((fg_rgb.1 as u16 * 6) / 10) as u8,
                    ((fg_rgb.2 as u16 * 6) / 10) as u8,
                );
            }

            // 1. Paint cell background (or restore wallpaper pixels on incremental update)
            if transparent_bg {
                if can_diff {
                    if let Some(wp) = wallpaper_slice {
                        copy_rect_from_slice(
                            wp,
                            target,
                            x0,
                            y0,
                            glyph_x1,
                            y1,
                            width,
                            height,
                            line_length,
                            bpp,
                        );
                    }
                }
            } else {
                fill_rect_solid(
                    target,
                    x0,
                    y0,
                    glyph_x1,
                    y1,
                    width,
                    height,
                    line_length,
                    bpp,
                    red_offset,
                    green_offset,
                    blue_offset,
                    bg_rgb.0,
                    bg_rgb.1,
                    bg_rgb.2,
                );
            }

            // 2. Paint cell foreground glyph
            if ch != ' ' && ch != '\0' {
                let rect = CellPixelRect {
                    x0,
                    y0,
                    x1: glyph_x1,
                    y1,
                };
                let bold = cell.modifier.contains(Modifier::BOLD);
                let italic = cell.modifier.contains(Modifier::ITALIC);
                let underlined = cell.modifier.contains(Modifier::UNDERLINED);

                let handled = draw_procedural_glyph(ch, rect, bold, |px, py| {
                    write_pixel_to_slice(
                        target,
                        px,
                        py,
                        width,
                        height,
                        line_length,
                        bpp,
                        red_offset,
                        green_offset,
                        blue_offset,
                        fg_rgb.0,
                        fg_rgb.1,
                        fg_rgb.2,
                    );
                });

                if !handled {
                    let ttf_handled = if let Some(font) = ttf_font.as_deref_mut() {
                        font.draw_glyph(ch, rect, bold, italic, underlined, |px, py, alpha| {
                            blend_pixel_in_slice(
                                target,
                                px,
                                py,
                                width,
                                height,
                                line_length,
                                bpp,
                                red_offset,
                                green_offset,
                                blue_offset,
                                fg_rgb.0,
                                fg_rgb.1,
                                fg_rgb.2,
                                alpha,
                            );
                        })
                    } else {
                        false
                    };

                    if !ttf_handled {
                        draw_bitmap_glyph(ch, rect, bold, underlined, |px, py| {
                            write_pixel_to_slice(
                                target,
                                px,
                                py,
                                width,
                                height,
                                line_length,
                                bpp,
                                red_offset,
                                green_offset,
                                blue_offset,
                                fg_rgb.0,
                                fg_rgb.1,
                                fg_rgb.2,
                            );
                        });
                    }
                }
            } else if cell.modifier.contains(Modifier::UNDERLINED) {
                let rect = CellPixelRect {
                    x0,
                    y0,
                    x1: glyph_x1,
                    y1,
                };
                draw_bitmap_glyph(' ', rect, false, true, |px, py| {
                    write_pixel_to_slice(
                        target,
                        px,
                        py,
                        width,
                        height,
                        line_length,
                        bpp,
                        red_offset,
                        green_offset,
                        blue_offset,
                        fg_rgb.0,
                        fg_rgb.1,
                        fg_rgb.2,
                    );
                });
            }
        }
    }

    if !can_diff {
        out_bands.clear();
        out_bands.push((0, height));
    }
}

/// Validates that `path` strictly matches `^/dev/fb[0-9]+$`.
pub fn is_valid_framebuffer_device_name(path: &str) -> bool {
    match path.strip_prefix("/dev/fb") {
        Some(digits) => !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()),
        None => false,
    }
}

/// Validates that a Unix username contains only safe characters (`[a-zA-Z0-9._-]`)
/// and does not start with `-`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn is_valid_unix_username(user: &str) -> bool {
    !user.is_empty()
        && !user.starts_with('-')
        && user
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Verifies that `path` matches `^/dev/fb[0-9]+$`, is not a symlink, and is a
/// real character device on Linux.
#[cfg(target_os = "linux")]
pub fn validate_framebuffer_device_path(path: &str) -> bool {
    use std::os::unix::fs::FileTypeExt;

    if !is_valid_framebuffer_device_name(path) {
        return false;
    }
    match std::fs::symlink_metadata(path) {
        Ok(meta) => !meta.file_type().is_symlink() && meta.file_type().is_char_device(),
        Err(_) => false,
    }
}

/// Returns the validated Linux framebuffer device path from `$FRAMEBUFFER`
/// (defaulting to `/dev/fb0`), or `None` if invalid or not a character device.
#[cfg(target_os = "linux")]
fn validated_framebuffer_path() -> Option<String> {
    let fb_path = std::env::var("FRAMEBUFFER").unwrap_or_else(|_| "/dev/fb0".to_string());
    if validate_framebuffer_device_path(&fb_path) {
        Some(fb_path)
    } else {
        None
    }
}

/// Checks whether a valid Linux framebuffer character device exists on the system.
pub fn is_framebuffer_available() -> bool {
    #[cfg(target_os = "linux")]
    {
        validated_framebuffer_path().is_some()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Checks whether the Linux framebuffer device exists but fails to open due to
/// insufficient user permissions (`EACCES` / `PermissionDenied`, e.g. user not
/// in the `video` group).
pub fn is_framebuffer_permission_denied() -> bool {
    #[cfg(target_os = "linux")]
    {
        let Some(fb_path) = validated_framebuffer_path() else {
            return false;
        };
        match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&fb_path)
        {
            Ok(_) => false,
            Err(e) => e.kind() == std::io::ErrorKind::PermissionDenied,
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Interactively prompts the user (when attached to a TTY) to grant `video`
/// group membership and immediate framebuffer ACL access via `sudo` or `doas`.
/// Returns `true` if the framebuffer device becomes accessible.
pub fn ensure_framebuffer_access_interactive() -> bool {
    #[cfg(target_os = "linux")]
    {
        use std::io::{self, Write};

        if !is_framebuffer_permission_denied() {
            return is_framebuffer_available();
        }
        if std::env::var("BASHMENU_NONINTERACTIVE").as_deref() == Ok("1") {
            return false;
        }
        let is_tty = unsafe {
            libc::isatty(libc::STDIN_FILENO) == 1 && libc::isatty(libc::STDOUT_FILENO) == 1
        };
        if !is_tty {
            return false;
        }

        let Some(fb_path) = validated_framebuffer_path() else {
            return false;
        };
        let user = std::env::var("USER")
            .or_else(|_| std::env::var("LOGNAME"))
            .unwrap_or_default();
        if !is_valid_unix_username(&user) {
            return false;
        }

        let priv_cmd = if Path::new("/usr/bin/sudo").exists() || Path::new("/bin/sudo").exists() {
            "sudo"
        } else if Path::new("/usr/bin/doas").exists() || Path::new("/bin/doas").exists() {
            "doas"
        } else {
            return false;
        };

        let _ = writeln!(
            io::stderr(),
            "\n  [!] Linux framebuffer ({}) permission denied for user '{}'.",
            fb_path,
            user
        );
        let _ = writeln!(
            io::stderr(),
            "      TrueColor & photo-grade console graphics require 'video' group / ACL access."
        );
        let _ = write!(
            io::stderr(),
            "  [?] Grant '{}' access now via {}? [Y/n]: ",
            fb_path,
            priv_cmd
        );
        let _ = io::stderr().flush();

        let mut reply = String::new();
        if io::stdin().read_line(&mut reply).is_err() {
            return false;
        }
        let trimmed = reply.trim().to_ascii_lowercase();
        if !trimmed.is_empty() && trimmed != "y" && trimmed != "yes" {
            return false;
        }

        let script = r#"
usermod -aG video "$1" 2>/dev/null || true
if [ -d /etc/udev/rules.d ]; then
    printf 'SUBSYSTEM=="graphics", KERNEL=="fb[0-9]*", TAG+="uaccess", GROUP="video", MODE="0660"\n' > /etc/udev/rules.d/70-bashmenu-fb.rules 2>/dev/null || true
    udevadm control --reload-rules 2>/dev/null || true
    udevadm trigger --subsystem-match=graphics 2>/dev/null || true
fi
if [ -c "$2" ] && [ ! -L "$2" ] && command -v setfacl >/dev/null 2>&1; then
    setfacl -m "u:$1:rw" "$2" 2>/dev/null || true
fi
"#;
        let _ = std::process::Command::new(priv_cmd)
            .args(["sh", "-c", script, "--", &user, &fb_path])
            .status();

        !is_framebuffer_permission_denied()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Pure helper evaluating `(is_desktop_terminal, is_linux_console)` from
/// environment variables without mutating global state.
pub fn evaluate_console_env(
    term: Option<&str>,
    xdg_session_type: Option<&str>,
    display: Option<&str>,
    wayland_display: Option<&str>,
    force_fb: bool,
    fb_disable: bool,
) -> (bool, bool) {
    if force_fb {
        return (false, true);
    }
    let is_desktop = if let Some(session_type) = xdg_session_type {
        let st = session_type.trim().to_ascii_lowercase();
        if st == "x11" || st == "wayland" {
            true
        } else if st == "tty" {
            false
        } else {
            display.map(|v| !v.trim().is_empty()).unwrap_or(false)
                || wayland_display
                    .map(|v| !v.trim().is_empty())
                    .unwrap_or(false)
        }
    } else if display.map(|v| !v.trim().is_empty()).unwrap_or(false)
        || wayland_display
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false)
    {
        true
    } else if let Some(t_raw) = term {
        let t = t_raw.trim().to_ascii_lowercase();
        !t.is_empty() && t != "linux" && t != "console" && !t.starts_with("linux-")
    } else {
        false
    };

    if fb_disable {
        return (is_desktop, false);
    }

    let term_is_linux = if let Some(t_raw) = term {
        let t = t_raw.trim().to_ascii_lowercase();
        t == "linux" || t == "console" || t.starts_with("linux-")
    } else {
        false
    };

    (is_desktop, term_is_linux && !is_desktop)
}

/// Checks whether the current process is running inside a desktop GUI terminal
/// emulator window (X11/Wayland) rather than a raw Linux virtual console.
pub fn is_desktop_terminal() -> bool {
    let term = std::env::var("TERM").ok();
    let xdg = std::env::var("XDG_SESSION_TYPE").ok();
    let disp = std::env::var("DISPLAY").ok();
    let wayland = std::env::var("WAYLAND_DISPLAY").ok();
    let force_fb = std::env::var("BASHMENU_FORCE_FB").as_deref() == Ok("1");
    let fb_disable = std::env::var("BASHMENU_FB_DISABLE").as_deref() == Ok("1");
    evaluate_console_env(
        term.as_deref(),
        xdg.as_deref(),
        disp.as_deref(),
        wayland.as_deref(),
        force_fb,
        fb_disable,
    )
    .0
}

/// Checks whether the current `$TERM` and session represent a bare Linux
/// virtual console (and not a desktop GUI terminal emulator).
pub fn is_linux_console() -> bool {
    let term = std::env::var("TERM").ok();
    let xdg = std::env::var("XDG_SESSION_TYPE").ok();
    let disp = std::env::var("DISPLAY").ok();
    let wayland = std::env::var("WAYLAND_DISPLAY").ok();
    let force_fb = std::env::var("BASHMENU_FORCE_FB").as_deref() == Ok("1");
    let fb_disable = std::env::var("BASHMENU_FB_DISABLE").as_deref() == Ok("1");
    evaluate_console_env(
        term.as_deref(),
        xdg.as_deref(),
        disp.as_deref(),
        wayland.as_deref(),
        force_fb,
        fb_disable,
    )
    .1
}

#[cfg(target_os = "linux")]
const FBIOGET_VSCREENINFO: libc::Ioctl = 0x4600;
#[cfg(target_os = "linux")]
const FBIOGET_FSCREENINFO: libc::Ioctl = 0x4602;
#[cfg(target_os = "linux")]
const VT_GETSTATE: libc::Ioctl = 0x5603;

#[cfg(target_os = "linux")]
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct VtStat {
    v_active: u16,
    v_signal: u16,
    v_state: u16,
}

#[cfg(target_os = "linux")]
fn query_active_vt(fd: std::os::unix::io::RawFd) -> Option<u16> {
    let mut stat = VtStat::default();
    let rc = unsafe { libc::ioctl(fd, VT_GETSTATE, &mut stat) };
    if rc >= 0 && stat.v_active > 0 {
        Some(stat.v_active)
    } else {
        None
    }
}

/// Pure state machine tracking Linux virtual terminal (VT) ownership for
/// `/dev/fb0` rendering so switching away (e.g. `tty1` -> `tty7`) suppresses
/// framebuffer writes and switching back triggers an automatic full repaint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VtSwitchTracker {
    own_vt: Option<u16>,
    was_away: bool,
}

impl VtSwitchTracker {
    /// Creates a VT-switch tracker pinned to `own_vt`.
    pub fn new(own_vt: Option<u16>) -> Self {
        Self {
            own_vt,
            was_away: false,
        }
    }

    /// Evaluates the currently active VT number (`active_vt`).
    ///
    /// Returns `(is_active_here, just_returned)`:
    /// - `is_active_here` is `false` while another VT is active (caller should
    ///   skip writing into `/dev/fb0` to avoid corrupting other VTs).
    /// - `just_returned` is `true` on the transition from away back to `own_vt`.
    pub fn poll(&mut self, active_vt: Option<u16>) -> (bool, bool) {
        let (Some(own), Some(active)) = (self.own_vt, active_vt) else {
            return (true, false);
        };
        if active != own {
            self.was_away = true;
            (false, false)
        } else if self.was_away {
            self.was_away = false;
            (true, true)
        } else {
            (true, false)
        }
    }

    /// Returns `true` if another VT is currently known to be active.
    pub fn is_away(&self) -> bool {
        self.was_away
    }
}

/// Minimum increase in `CLOCK_BOOTTIME - CLOCK_MONOTONIC` (milliseconds) that
/// indicates the host suspended and resumed between polls.
const SUSPEND_RESUME_THRESHOLD_MS: i64 = 1_000;

/// Minimum interval between sysfs/procfs display-power polls in the main loop.
#[cfg(target_os = "linux")]
const DISPLAY_WAKE_SYSFS_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(250);

/// Snapshot of host display/power state used to detect lid-open, DPMS unblank,
/// framebuffer wake, or system suspend/resume events on `/dev/fb0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DisplayPowerSample {
    /// `CLOCK_BOOTTIME - CLOCK_MONOTONIC` in milliseconds (advances while suspended).
    pub suspend_delta_ms: Option<i64>,
    /// `Some(true)` if any ACPI lid is closed, `Some(false)` if all are open,
    /// or `None` if no ACPI lid interface is present.
    pub lid_closed: Option<bool>,
    /// Number of DRM connectors currently reporting DPMS `"On"`, or `None` if
    /// no DRM DPMS sysfs entries are present.
    pub drm_on_count: Option<usize>,
    /// Integer value of `/sys/class/graphics/fbN/state` (`0` = active/unblanked,
    /// non-zero = suspended/blanked).
    pub fb_state: Option<i32>,
}

/// Pure state machine tracking display wake/unblank transitions on `/dev/fb0`.
///
/// Unlike VT switching (`VtSwitchTracker`), closing a laptop lid, console
/// screen blanking/DPMS, or suspending the host keeps the active Linux VT
/// unchanged while the kernel DRM/fbcon driver clears `/dev/fb0` on wake.
/// Polling this tracker lets callers invalidate the incremental diff cache and
/// repaint the full framebuffer automatically without requiring `F5`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DisplayWakeTracker {
    last_suspend_delta_ms: Option<i64>,
    lid_was_closed: bool,
    last_drm_on_count: Option<usize>,
    fb_was_inactive: bool,
}

impl DisplayWakeTracker {
    /// Creates a new tracker seeded with an initial host snapshot so startup
    /// does not trigger a redundant repaint.
    pub fn new(initial: DisplayPowerSample) -> Self {
        Self {
            last_suspend_delta_ms: initial.suspend_delta_ms,
            lid_was_closed: initial.lid_closed.unwrap_or(false),
            last_drm_on_count: initial.drm_on_count,
            fb_was_inactive: initial.fb_state.is_some_and(|s| s != 0),
        }
    }

    /// Evaluates a new [`DisplayPowerSample`] and returns `true` if the display
    /// or host just woke/unblanked and `/dev/fb0` should be repainted in full.
    pub fn poll(&mut self, sample: DisplayPowerSample) -> bool {
        let mut woke = false;

        if let Some(delta_ms) = sample.suspend_delta_ms {
            if let Some(prev_delta_ms) = self.last_suspend_delta_ms {
                if delta_ms.saturating_sub(prev_delta_ms) >= SUSPEND_RESUME_THRESHOLD_MS {
                    woke = true;
                }
            }
            self.last_suspend_delta_ms = Some(delta_ms);
        }

        if let Some(is_closed) = sample.lid_closed {
            if self.lid_was_closed && !is_closed {
                woke = true;
            }
            self.lid_was_closed = is_closed;
        }

        if let Some(on_count) = sample.drm_on_count {
            if let Some(prev_on_count) = self.last_drm_on_count {
                if on_count > prev_on_count {
                    woke = true;
                }
            }
            self.last_drm_on_count = Some(on_count);
        }

        if let Some(fb_state) = sample.fb_state {
            let is_inactive = fb_state != 0;
            if self.fb_was_inactive && !is_inactive {
                woke = true;
            }
            self.fb_was_inactive = is_inactive;
        }

        woke
    }
}

/// Parses an ACPI lid state file (`/proc/acpi/button/lid/*/state`) returning
/// `Some(true)` for `"closed"`, `Some(false)` for `"open"`, or `None`.
#[cfg(any(target_os = "linux", test))]
fn parse_lid_state_str(raw: &str) -> Option<bool> {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("closed") {
        Some(true)
    } else if lower.contains("open") {
        Some(false)
    } else {
        None
    }
}

/// Parses a DRM DPMS sysfs file (`/sys/class/drm/*/dpms`) returning `true` when
/// the connector is powered `"On"`.
#[cfg(any(target_os = "linux", test))]
fn parse_drm_dpms_is_on(raw: &str) -> bool {
    raw.trim().eq_ignore_ascii_case("on")
}

/// Parses `/sys/class/graphics/fbN/state` into an integer state (`0` = active).
#[cfg(any(target_os = "linux", test))]
fn parse_fb_state_str(raw: &str) -> Option<i32> {
    raw.trim().parse::<i32>().ok()
}

/// Returns `CLOCK_BOOTTIME - CLOCK_MONOTONIC` in milliseconds on Linux.
#[cfg(target_os = "linux")]
#[allow(clippy::unnecessary_cast)] // tv_sec/tv_nsec are i32 on 32-bit Linux targets
fn query_suspend_delta_ms() -> Option<i64> {
    let mut boot = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    let mut mono = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // Safety: both pointers reference initialized stack `timespec` structs.
    let rc_boot = unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut boot) };
    let rc_mono = unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut mono) };
    if rc_boot == 0 && rc_mono == 0 {
        let boot_ms = (boot.tv_sec as i64)
            .saturating_mul(1_000)
            .saturating_add((boot.tv_nsec as i64) / 1_000_000);
        let mono_ms = (mono.tv_sec as i64)
            .saturating_mul(1_000)
            .saturating_add((mono.tv_nsec as i64) / 1_000_000);
        Some(boot_ms.saturating_sub(mono_ms))
    } else {
        None
    }
}

/// Queries ACPI lid state across `/proc/acpi/button/lid/*/state`.
#[cfg(target_os = "linux")]
fn query_lid_closed() -> Option<bool> {
    let entries = std::fs::read_dir("/proc/acpi/button/lid").ok()?;
    let mut saw_any = false;
    let mut any_closed = false;
    for entry in entries.flatten() {
        let state_path = entry.path().join("state");
        if let Ok(raw) = std::fs::read_to_string(state_path) {
            if let Some(closed) = parse_lid_state_str(&raw) {
                saw_any = true;
                if closed {
                    any_closed = true;
                }
            }
        }
    }
    saw_any.then_some(any_closed)
}

/// Counts how many DRM connectors under `/sys/class/drm/*/dpms` currently report `"On"`.
#[cfg(target_os = "linux")]
fn query_drm_dpms_on_count() -> Option<usize> {
    let entries = std::fs::read_dir("/sys/class/drm").ok()?;
    let mut saw_any = false;
    let mut on_count = 0usize;
    for entry in entries.flatten() {
        let dpms_path = entry.path().join("dpms");
        if let Ok(raw) = std::fs::read_to_string(dpms_path) {
            saw_any = true;
            if parse_drm_dpms_is_on(&raw) {
                on_count += 1;
            }
        }
    }
    saw_any.then_some(on_count)
}

/// Queries `/sys/class/graphics/fbN/state` if available.
#[cfg(target_os = "linux")]
fn query_fb_state(state_path: Option<&Path>) -> Option<i32> {
    let path = state_path?;
    let raw = std::fs::read_to_string(path).ok()?;
    parse_fb_state_str(&raw)
}

/// Samples display power state for `/dev/fb0` wake detection.
#[cfg(target_os = "linux")]
fn sample_display_power(fb_state_path: Option<&Path>, include_sysfs: bool) -> DisplayPowerSample {
    DisplayPowerSample {
        suspend_delta_ms: query_suspend_delta_ms(),
        lid_closed: if include_sysfs {
            query_lid_closed()
        } else {
            None
        },
        drm_on_count: if include_sysfs {
            query_drm_dpms_on_count()
        } else {
            None
        },
        fb_state: if include_sysfs {
            query_fb_state(fb_state_path)
        } else {
            None
        },
    }
}

#[cfg(target_os = "linux")]
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct FbBitfield {
    offset: u32,
    length: u32,
    msb_right: u32,
}

#[cfg(target_os = "linux")]
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct FbVarScreeninfo {
    xres: u32,
    yres: u32,
    xres_virtual: u32,
    yres_virtual: u32,
    xoffset: u32,
    yoffset: u32,
    bits_per_pixel: u32,
    grayscale: u32,
    red: FbBitfield,
    green: FbBitfield,
    blue: FbBitfield,
    transp: FbBitfield,
    nonstd: u32,
    activate: u32,
    height: u32,
    width: u32,
    accel_flags: u32,
    pixclock: u32,
    left_margin: u32,
    right_margin: u32,
    upper_margin: u32,
    lower_margin: u32,
    hsync_len: u32,
    vsync_len: u32,
    sync: u32,
    vmode: u32,
    rotate: u32,
    colorspace: u32,
    reserved: [u32; 4],
}

#[cfg(target_os = "linux")]
#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct FbFixScreeninfo {
    id: [u8; 16],
    smem_start: usize,
    smem_len: u32,
    type_: u32,
    type_aux: u32,
    visual: u32,
    xpanstep: u16,
    ypanstep: u16,
    ywrapstep: u16,
    line_length: u32,
    mmio_start: usize,
    mmio_len: u32,
    accel: u32,
    capabilities: u16,
    reserved: [u16; 2],
}

/// Classic 12x17 arrow mouse cursor bitmap for `/dev/fb0` software pointer:
/// `0` = transparent, `1` = black outline, `2` = white fill.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const FB_CURSOR_W: u32 = 12;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const FB_CURSOR_H: u32 = 17;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const FB_CURSOR_BITMAP: [[u8; 12]; 17] = [
    [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [1, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [1, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0],
    [1, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0],
    [1, 2, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0],
    [1, 2, 2, 2, 2, 2, 1, 0, 0, 0, 0, 0],
    [1, 2, 2, 2, 2, 2, 2, 1, 0, 0, 0, 0],
    [1, 2, 2, 2, 2, 2, 2, 2, 1, 0, 0, 0],
    [1, 2, 2, 2, 2, 2, 2, 2, 2, 1, 0, 0],
    [1, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 0],
    [1, 2, 2, 1, 2, 2, 1, 0, 0, 0, 0, 0],
    [1, 2, 1, 0, 1, 2, 2, 1, 0, 0, 0, 0],
    [1, 1, 0, 0, 1, 2, 2, 1, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 1, 2, 2, 1, 0, 0, 0],
    [0, 0, 0, 0, 0, 1, 2, 2, 1, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 1, 1, 0, 0, 0, 0],
];

/// Saved backbuffer pixels underneath the last-drawn `/dev/fb0` software mouse
/// pointer so the pointer can be cleanly erased before the next incremental diff.
#[derive(Debug, Clone)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
struct FbCursorBackup {
    px: u32,
    py: u32,
    w: u32,
    h: u32,
    bytes_per_pixel: usize,
    pixels: Vec<u8>,
}

/// Draws the classic 12x17 arrow cursor at `(px, py)` into `fb_slice`, saving
/// the overwritten pixels into an [`FbCursorBackup`] for lossless restoration.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn draw_software_cursor_to_slice(
    fb_slice: &mut [u8],
    px: u32,
    py: u32,
    width: u32,
    height: u32,
    line_length: u32,
    bpp: u32,
    red_offset: u32,
    green_offset: u32,
    blue_offset: u32,
) -> Option<FbCursorBackup> {
    let bytes_per_pixel = (bpp / 8) as usize;
    if bytes_per_pixel == 0 || px >= width || py >= height {
        return None;
    }
    let draw_w = FB_CURSOR_W.min(width - px);
    let draw_h = FB_CURSOR_H.min(height - py);
    let stride = line_length as usize;
    let row_bytes = (draw_w as usize) * bytes_per_pixel;
    let mut saved = vec![0u8; row_bytes * (draw_h as usize)];

    for dy in 0..draw_h {
        let fb_y = (py + dy) as usize;
        let src_start = fb_y * stride + (px as usize) * bytes_per_pixel;
        let src_end = src_start + row_bytes;
        if src_end > fb_slice.len() {
            break;
        }
        let dst_start = (dy as usize) * row_bytes;
        saved[dst_start..dst_start + row_bytes].copy_from_slice(&fb_slice[src_start..src_end]);
    }

    for dy in 0..draw_h {
        for dx in 0..draw_w {
            let color = match FB_CURSOR_BITMAP[dy as usize][dx as usize] {
                1 => (0u8, 0u8, 0u8),
                2 => (255u8, 255u8, 255u8),
                _ => continue,
            };
            write_pixel_to_slice(
                fb_slice,
                px + dx,
                py + dy,
                width,
                height,
                line_length,
                bpp,
                red_offset,
                green_offset,
                blue_offset,
                color.0,
                color.1,
                color.2,
            );
        }
    }

    Some(FbCursorBackup {
        px,
        py,
        w: draw_w,
        h: draw_h,
        bytes_per_pixel,
        pixels: saved,
    })
}

/// Restores previously saved pixels under the `/dev/fb0` software mouse pointer.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn restore_software_cursor_in_slice(
    fb_slice: &mut [u8],
    line_length: u32,
    backup: &FbCursorBackup,
) {
    let stride = line_length as usize;
    let row_bytes = (backup.w as usize) * backup.bytes_per_pixel;
    for dy in 0..backup.h {
        let fb_y = (backup.py + dy) as usize;
        let dst_start = fb_y * stride + (backup.px as usize) * backup.bytes_per_pixel;
        let dst_end = dst_start + row_bytes;
        let src_start = (dy as usize) * row_bytes;
        let src_end = src_start + row_bytes;
        if dst_end > fb_slice.len() || src_end > backup.pixels.len() {
            break;
        }
        fb_slice[dst_start..dst_end].copy_from_slice(&backup.pixels[src_start..src_end]);
    }
}

/// Pre-scaled, device-format inline image ready for zero-overhead scanline
/// `memcpy` into [`FramebufferDevice`]'s backbuffer.
#[derive(Debug, Clone)]
pub struct PreconvertedFbImage {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Row stride in bytes (`width * (bpp / 8)`).
    pub stride: usize,
    /// Device-native pixel bytes matching the active `/dev/fb0` `bpp` and channel offsets.
    pub pixels: Vec<u8>,
}

/// Borrowed descriptor for a vertically cropped [`PreconvertedFbImage`] region
/// to composite on top of the Ratatui text layer in a single framebuffer pass.
#[derive(Debug, Clone, Copy)]
pub struct FbInlineOverlay<'a> {
    pub image: &'a PreconvertedFbImage,
    pub dst_x: u32,
    pub dst_y: u32,
    pub src_y: u32,
    pub draw_h: u32,
}

/// Borrowed descriptor for a Kitty Graphics Protocol image placement to
/// composite onto [`FramebufferDevice`] in a single atomic pass.
#[derive(Debug, Clone, Copy)]
pub struct FbKittyOverlay<'a> {
    /// Pre-converted device-native pixel buffer (used for fast opaque scanline copies).
    pub image: &'a PreconvertedFbImage,
    /// Optional raw RGBA bytes (`4 * image.width * image.height`) when the image
    /// contains translucent pixels (`alpha < 255`) requiring alpha blending.
    pub rgba: Option<&'a [u8]>,
    pub dst_x: u32,
    pub dst_y: u32,
    pub src_x: u32,
    pub src_y: u32,
    pub draw_w: u32,
    pub draw_h: u32,
    pub z: i32,
}

/// Cache key identifying a pre-scaled full-resolution framebuffer wallpaper.
/// Blends cell-coordinate [`TintRegion`]s directly into a pre-blitted
/// `/dev/fb0` wallpaper byte slice in device pixel format (`16-bit` or `32-bit`).
#[allow(clippy::too_many_arguments)]
pub fn apply_tints_to_fb_slice(
    slice: &mut [u8],
    width: u32,
    height: u32,
    line_length: u32,
    bpp: u32,
    red_offset: u32,
    green_offset: u32,
    blue_offset: u32,
    cols: u16,
    rows: u16,
    tints: &[TintRegion],
) {
    if tints.is_empty() || cols == 0 || rows == 0 || width == 0 || height == 0 {
        return;
    }
    let stride = line_length as usize;
    let bpp_bytes = (bpp / 8) as usize;
    if bpp_bytes != 2 && bpp_bytes != 3 && bpp_bytes != 4 {
        return;
    }

    for region in tints {
        if region.opacity == 0 {
            continue;
        }
        let Some((px0, py0, px1, py1)) =
            cell_rect_to_pixel_bounds(region.rect, cols, rows, width, height)
        else {
            continue;
        };
        let tint_rgb = color_to_rgb(region.color);
        for y in py0..py1 {
            let row_off = (y as usize) * stride;
            for x in px0..px1 {
                let off = row_off + (x as usize) * bpp_bytes;
                if off + bpp_bytes > slice.len() {
                    continue;
                }
                if bpp_bytes == 4 {
                    let px = u32::from_ne_bytes([
                        slice[off],
                        slice[off + 1],
                        slice[off + 2],
                        slice[off + 3],
                    ]);
                    let r = ((px >> red_offset) & 0xff) as u8;
                    let g = ((px >> green_offset) & 0xff) as u8;
                    let b = ((px >> blue_offset) & 0xff) as u8;
                    let (nr, ng, nb) = blend_rgb_towards((r, g, b), tint_rgb, region.opacity);
                    let out = ((nr as u32) << red_offset)
                        | ((ng as u32) << green_offset)
                        | ((nb as u32) << blue_offset);
                    slice[off..off + 4].copy_from_slice(&out.to_ne_bytes());
                } else if bpp_bytes == 3 {
                    let (r, g, b) = if red_offset == 16 {
                        (slice[off + 2], slice[off + 1], slice[off])
                    } else {
                        (slice[off], slice[off + 1], slice[off + 2])
                    };
                    let (nr, ng, nb) = blend_rgb_towards((r, g, b), tint_rgb, region.opacity);
                    if red_offset == 16 {
                        slice[off] = nb;
                        slice[off + 1] = ng;
                        slice[off + 2] = nr;
                    } else {
                        slice[off] = nr;
                        slice[off + 1] = ng;
                        slice[off + 2] = nb;
                    }
                } else {
                    let px = u16::from_ne_bytes([slice[off], slice[off + 1]]) as u32;
                    let r = (((px >> red_offset) & 0x1f) * 255 / 31) as u8;
                    let g = (((px >> green_offset) & 0x3f) * 255 / 63) as u8;
                    let b = (((px >> blue_offset) & 0x1f) * 255 / 31) as u8;
                    let (nr, ng, nb) = blend_rgb_towards((r, g, b), tint_rgb, region.opacity);
                    let out = (((nr as u32 >> 3) << red_offset)
                        | ((ng as u32 >> 2) << green_offset)
                        | ((nb as u32 >> 3) << blue_offset)) as u16;
                    slice[off..off + 2].copy_from_slice(&out.to_ne_bytes());
                }
            }
        }
    }
}

/// Device-format pre-blitted wallpaper cache for `/dev/fb0` image mode.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FbWallpaperCacheKey {
    image_path: String,
    width: u32,
    height: u32,
    theme_bg_rgb: (u8, u8, u8),
    opacity_milli: u32,
    scaling: String,
}

/// Linux Framebuffer device wrapper managing memory-mapped video RAM.
pub struct FramebufferDevice {
    #[cfg(target_os = "linux")]
    _file: std::fs::File,
    #[cfg(target_os = "linux")]
    vt_file: Option<std::fs::File>,
    #[cfg(target_os = "linux")]
    mmap_ptr: *mut u8,
    #[cfg(target_os = "linux")]
    smem_len: usize,
    /// Tracks active Linux VT so switching away/back auto-repaints `/dev/fb0`
    #[allow(dead_code)]
    vt_tracker: VtSwitchTracker,
    /// Tracks lid-open, DPMS unblank, fbdev power state, and suspend/resume so
    /// `/dev/fb0` auto-repaints when the display wakes without requiring `F5`
    #[cfg(target_os = "linux")]
    wake_tracker: DisplayWakeTracker,
    /// Sysfs power state path for this framebuffer device (e.g. `/sys/class/graphics/fb0/state`)
    #[cfg(target_os = "linux")]
    fb_state_path: Option<std::path::PathBuf>,
    /// Timestamp of the last throttled sysfs/procfs display-power poll
    #[cfg(target_os = "linux")]
    last_wake_sysfs_poll: Option<std::time::Instant>,
    /// Off-screen double buffer in system RAM for tear-free frame compositing
    backbuffer: Vec<u8>,
    /// Pre-scaled, opacity-blended full-resolution wallpaper in device format
    wallpaper_fb: Option<Vec<u8>>,
    /// Cached copy of `wallpaper_fb` with active layout [`TintRegion`]s blended
    wallpaper_tinted_fb: Option<Vec<u8>>,
    /// Active layout tint regions used to build `wallpaper_tinted_fb`
    wallpaper_tints: Vec<TintRegion>,
    /// Cell grid dimensions `(cols, rows)` used when building `wallpaper_tinted_fb`
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    wallpaper_tint_grid: (u16, u16),
    /// Cache key for `wallpaper_fb`
    wallpaper_key: Option<FbWallpaperCacheKey>,
    /// Whether full-resolution pixel wallpaper mode (`-i` / `--image`) is active
    image_mode: bool,
    /// Optional pure-Rust TrueType/Nerd Font rasterizer and glyph cache
    ttf_font: Option<FbTtfFont>,
    /// Previous Ratatui buffer rendered into `backbuffer` for incremental cell diffing
    #[allow(dead_code)]
    prev_buffer: Option<Buffer>,
    /// Whether the previous `render_kitty_frame` call drew any Kitty image overlays
    /// (used to switch safely between incremental dirty-row text repaints and full repaints)
    #[allow(dead_code)]
    prev_kitty_had_overlays: bool,
    /// Default background color used when `prev_buffer` was rendered
    #[allow(dead_code)]
    prev_default_bg: Color,
    /// Saved pixels beneath the last-drawn software mouse cursor (if any)
    #[allow(dead_code)]
    cursor_backup: Option<FbCursorBackup>,
    /// Horizontal visible resolution in pixels
    pub width: u32,
    /// Vertical visible resolution in pixels
    pub height: u32,
    /// Pixel bit depth (e.g. 16 or 32)
    pub bpp: u32,
    /// Stride in bytes per scanline
    pub line_length: u32,
    /// Bitfield offset for red channel
    pub red_offset: u32,
    /// Bitfield offset for green channel
    pub green_offset: u32,
    /// Bitfield offset for blue channel
    pub blue_offset: u32,
}

// Safety: FramebufferDevice owns the memory-mapped pointer and file descriptor.
unsafe impl Send for FramebufferDevice {}
unsafe impl Sync for FramebufferDevice {}

impl FramebufferDevice {
    /// Attempts to open and memory-map `/dev/fb0` (or `$FRAMEBUFFER`).
    pub fn open() -> Option<Self> {
        #[cfg(target_os = "linux")]
        {
            use std::fs::OpenOptions;
            use std::os::unix::io::AsRawFd;

            let fb_path = validated_framebuffer_path()?;
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .open(&fb_path)
                .ok()?;
            let fd = file.as_raw_fd();

            let mut vinfo = FbVarScreeninfo::default();
            let mut finfo: FbFixScreeninfo = unsafe { std::mem::zeroed() };

            unsafe {
                if libc::ioctl(fd, FBIOGET_VSCREENINFO, &mut vinfo) < 0 {
                    return None;
                }
                if libc::ioctl(fd, FBIOGET_FSCREENINFO, &mut finfo) < 0 {
                    return None;
                }
            }

            let smem_len = finfo.smem_len as usize;
            if smem_len == 0 {
                return None;
            }

            let mmap_ptr = unsafe {
                libc::mmap(
                    std::ptr::null_mut(),
                    smem_len,
                    libc::PROT_READ | libc::PROT_WRITE,
                    libc::MAP_SHARED,
                    fd,
                    0,
                )
            };

            if mmap_ptr == libc::MAP_FAILED || mmap_ptr.is_null() {
                return None;
            }

            let ttf_font = FbTtfFont::discover_system_nerd_font();
            crate::unicode_font::set_framebuffer_unicode_active(ttf_font.is_some());
            let vt_file = OpenOptions::new().read(true).open("/dev/tty").ok();
            let own_vt = vt_file
                .as_ref()
                .and_then(|f| query_active_vt(f.as_raw_fd()))
                .or_else(|| query_active_vt(libc::STDIN_FILENO))
                .or_else(|| query_active_vt(libc::STDOUT_FILENO));
            let fb_state_path = Path::new(&fb_path)
                .file_name()
                .and_then(|name| name.to_str())
                .map(|name| Path::new("/sys/class/graphics").join(name).join("state"));
            let initial_power = sample_display_power(fb_state_path.as_deref(), true);

            Some(Self {
                _file: file,
                vt_file,
                mmap_ptr: mmap_ptr as *mut u8,
                smem_len,
                vt_tracker: VtSwitchTracker::new(own_vt),
                wake_tracker: DisplayWakeTracker::new(initial_power),
                fb_state_path,
                last_wake_sysfs_poll: Some(std::time::Instant::now()),
                backbuffer: vec![0u8; smem_len],
                wallpaper_fb: None,
                wallpaper_tinted_fb: None,
                wallpaper_tints: Vec::new(),
                wallpaper_tint_grid: (0, 0),
                wallpaper_key: None,
                image_mode: false,
                ttf_font,
                prev_buffer: None,
                prev_kitty_had_overlays: false,
                prev_default_bg: Color::Reset,
                cursor_backup: None,
                width: vinfo.xres,
                height: vinfo.yres,
                bpp: vinfo.bits_per_pixel,
                line_length: finfo.line_length,
                red_offset: vinfo.red.offset,
                green_offset: vinfo.green.offset,
                blue_offset: vinfo.blue.offset,
            })
        }
        #[cfg(not(target_os = "linux"))]
        {
            None
        }
    }

    /// Returns `true` if a TrueType/OpenType Nerd Font was loaded for `/dev/fb0`.
    pub fn has_nerd_font(&self) -> bool {
        self.ttf_font.as_ref().is_some_and(|f| f.has_nerd_glyphs())
    }

    /// Loads or reloads the TrueType/OpenType font used for `/dev/fb0` rendering
    /// according to `settings.framebuffer_font` (`"auto"`, `"none"`, filename,
    /// or path) and invalidates the incremental diff cache.
    pub fn set_font(&mut self, spec: Option<&str>) {
        self.ttf_font = FbTtfFont::load_configured(spec);
        crate::unicode_font::set_framebuffer_unicode_active(self.ttf_font.is_some());
        self.prev_buffer = None;
        self.prev_kitty_had_overlays = false;
        self.cursor_backup = None;
    }

    /// Invalidates the incremental frame diff cache so the next `render_buffer`
    /// repaints and flushes the full framebuffer.
    pub fn invalidate_cache(&mut self) {
        self.prev_buffer = None;
        self.prev_kitty_had_overlays = false;
        self.cursor_backup = None;
    }

    /// Polls Linux VT state (`VT_GETSTATE`) and display power/wake state
    /// (suspend/resume, ACPI lid open, DRM DPMS unblank, and fbdev power state),
    /// returning `true` when the display has returned or woken so the caller
    /// repaints the full `/dev/fb0` screen automatically without requiring `F5`.
    pub fn poll_vt_switch_returned(&mut self) -> bool {
        #[cfg(target_os = "linux")]
        {
            let (is_active_here, just_returned) = self.vt_tracker.poll(self.current_active_vt());
            let now = std::time::Instant::now();
            let poll_sysfs = self.last_wake_sysfs_poll.is_none_or(|prev| {
                now.saturating_duration_since(prev) >= DISPLAY_WAKE_SYSFS_POLL_INTERVAL
            });
            if poll_sysfs {
                self.last_wake_sysfs_poll = Some(now);
            }
            let sample = sample_display_power(self.fb_state_path.as_deref(), poll_sysfs);
            let display_woke = self.wake_tracker.poll(sample);
            if just_returned || (is_active_here && display_woke) {
                self.invalidate_cache();
                return true;
            }
            false
        }
        #[cfg(not(target_os = "linux"))]
        {
            false
        }
    }

    #[cfg(target_os = "linux")]
    fn current_active_vt(&self) -> Option<u16> {
        use std::os::unix::io::AsRawFd;
        self.vt_file
            .as_ref()
            .and_then(|f| query_active_vt(f.as_raw_fd()))
            .or_else(|| query_active_vt(libc::STDIN_FILENO))
            .or_else(|| query_active_vt(libc::STDOUT_FILENO))
    }

    #[cfg(target_os = "linux")]
    fn ensure_active_vt_for_write(&mut self) -> bool {
        let (is_active_here, just_returned) = self.vt_tracker.poll(self.current_active_vt());
        if !is_active_here {
            return false;
        }
        if just_returned {
            self.invalidate_cache();
        }
        true
    }

    /// Drops all cached base and tinted wallpaper buffers and forces a full
    /// repaint when a wallpaper was previously active so stale pixel wallpaper
    /// bands cannot linger after switching to `renderer: ansi` or `Solid`.
    fn clear_wallpaper_cache(&mut self) {
        if self.wallpaper_fb.is_some() || self.wallpaper_tinted_fb.is_some() {
            self.prev_buffer = None;
        }
        self.wallpaper_fb = None;
        self.wallpaper_tinted_fb = None;
        self.wallpaper_key = None;
    }

    /// Enables or disables full-resolution pixel wallpaper mode (`-i` / `--image`).
    pub fn set_image_mode(&mut self, enabled: bool) {
        if self.image_mode != enabled {
            self.prev_buffer = None;
        }
        self.image_mode = enabled;
        if !enabled {
            self.clear_wallpaper_cache();
        }
    }

    /// Returns whether full-resolution pixel wallpaper mode (`-i` / `--image`) is active.
    pub fn is_image_mode(&self) -> bool {
        self.image_mode
    }

    /// Updates and caches the full-resolution wallpaper image for `--image` mode.
    pub fn set_wallpaper(&mut self, config: Option<&WallpaperConfig>, theme_bg: Color) {
        if !self.image_mode || self.width == 0 || self.height == 0 {
            self.clear_wallpaper_cache();
            return;
        }

        let Some(cfg) = config else {
            self.clear_wallpaper_cache();
            return;
        };

        if !cfg.enabled {
            self.clear_wallpaper_cache();
            return;
        }

        let theme_bg_rgb = if theme_bg == Color::Reset {
            (0, 0, 0)
        } else {
            color_to_rgb(theme_bg)
        };

        let scaled = match cfg.effective_pixel_mode_source() {
            bashmenu_core::BackgroundSource::None => {
                self.clear_wallpaper_cache();
                return;
            }
            bashmenu_core::BackgroundSource::Gradient(grad) => {
                let key = FbWallpaperCacheKey {
                    image_path: gradient_cache_key(&grad),
                    width: self.width,
                    height: self.height,
                    theme_bg_rgb,
                    opacity_milli: 1000,
                    scaling: "gradient".to_string(),
                };
                if self.wallpaper_key.as_ref() == Some(&key) && self.wallpaper_fb.is_some() {
                    return;
                }
                let img = render_gradient_image(self.width, self.height, &grad);
                self.wallpaper_key = Some(key);
                img
            }
            bashmenu_core::BackgroundSource::Image(img_str) => {
                let Some(resolved_path) = resolve_wallpaper_path(img_str) else {
                    self.clear_wallpaper_cache();
                    return;
                };
                let path_str = resolved_path.to_string_lossy().to_string();
                let op = cfg.opacity.clamp(0.0, 1.0);
                let op_milli = (op * 1000.0).round() as u32;
                let scaling = cfg.scaling.to_ascii_lowercase();

                let key = FbWallpaperCacheKey {
                    image_path: path_str,
                    width: self.width,
                    height: self.height,
                    theme_bg_rgb,
                    opacity_milli: op_milli,
                    scaling: scaling.clone(),
                };

                if self.wallpaper_key.as_ref() == Some(&key) && self.wallpaper_fb.is_some() {
                    return;
                }

                let Ok(dyn_img) = image::open(&resolved_path) else {
                    self.clear_wallpaper_cache();
                    return;
                };

                let raw_rgb = dyn_img.to_rgb8();
                let mut img =
                    scale_image(&raw_rgb, self.width, self.height, &scaling, theme_bg_rgb);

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
                                .clamp(0.0, 255.0) as u8;
                            let g = ((p[1] as f32) * op + bg_g * inv_op)
                                .round()
                                .clamp(0.0, 255.0) as u8;
                            let b = ((p[2] as f32) * op + bg_b * inv_op)
                                .round()
                                .clamp(0.0, 255.0) as u8;
                            img.put_pixel(x, y, Rgb([r, g, b]));
                        }
                    }
                }
                self.wallpaper_key = Some(key);
                img
            }
        };

        let buf_len = self.backbuffer.len();
        let mut wp_bytes = vec![0u8; buf_len];
        blit_rgb_to_buffer(
            &scaled,
            &mut wp_bytes,
            self.width,
            self.height,
            self.line_length,
            self.bpp,
            self.red_offset,
            self.green_offset,
            self.blue_offset,
        );

        self.wallpaper_fb = Some(wp_bytes);
        self.wallpaper_tinted_fb = None;
        self.prev_buffer = None;
    }

    /// Returns `true` when image-mode framebuffer wallpaper is active.
    pub fn has_active_wallpaper(&self) -> bool {
        self.image_mode && self.wallpaper_fb.is_some()
    }

    /// Pre-builds the tinted framebuffer wallpaper cache for `(cols, rows)` so
    /// Frame 0 of a transition never pays the tinting cost mid-animation.
    pub fn prepare_wallpaper_tints(&mut self, cols: u16, rows: u16) {
        if !self.image_mode || self.wallpaper_tints.is_empty() || cols == 0 || rows == 0 {
            return;
        }
        let grid = (cols, rows);
        if self.wallpaper_tinted_fb.is_some() && self.wallpaper_tint_grid == grid {
            return;
        }
        if let Some(base) = self.wallpaper_fb.as_ref() {
            let mut tinted = base.clone();
            apply_tints_to_fb_slice(
                &mut tinted,
                self.width,
                self.height,
                self.line_length,
                self.bpp,
                self.red_offset,
                self.green_offset,
                self.blue_offset,
                grid.0,
                grid.1,
                &self.wallpaper_tints,
            );
            self.wallpaper_tinted_fb = Some(tinted);
            self.wallpaper_tint_grid = grid;
        }
    }

    /// Updates the active background [`TintRegion`]s for `/dev/fb0` image mode.
    pub fn set_wallpaper_tints(&mut self, tints: &[TintRegion]) {
        if self.wallpaper_tints != tints {
            self.wallpaper_tints.clear();
            self.wallpaper_tints.extend_from_slice(tints);
            self.wallpaper_tinted_fb = None;
            self.prev_buffer = None;
        }
    }

    /// Flushes the dirty scanline range `[y_start, y_end)` of `self.backbuffer`
    /// into `/dev/fb0` via both memory-mapped video RAM and `pwrite()` so DRM
    /// shadow-buffered drivers (`i915drmfb`, `simpledrm`, `amdgpudrmfb`,
    /// `virtio_gpu`) trigger dirty-damage updates without copying the entire
    /// screen when only a few rows changed.
    #[cfg(target_os = "linux")]
    fn flush_backbuffer_rows(&mut self, y_start: u32, y_end: u32) {
        use std::os::unix::io::AsRawFd;

        if self.mmap_ptr.is_null() || self.smem_len == 0 || y_start >= y_end {
            return;
        }
        let copy_len = self.smem_len.min(self.backbuffer.len());
        if copy_len == 0 {
            return;
        }
        let stride = self.line_length as usize;
        let byte_start = ((y_start as usize) * stride).min(copy_len);
        let byte_end = ((y_end as usize) * stride).min(copy_len);
        if byte_start >= byte_end {
            return;
        }
        let dirty_len = byte_end - byte_start;
        let target_slice = unsafe { std::slice::from_raw_parts_mut(self.mmap_ptr, self.smem_len) };
        target_slice[byte_start..byte_end].copy_from_slice(&self.backbuffer[byte_start..byte_end]);
        let _ = unsafe {
            libc::pwrite(
                self._file.as_raw_fd(),
                self.backbuffer.as_ptr().add(byte_start) as *const libc::c_void,
                dirty_len,
                byte_start as libc::off_t,
            )
        };
    }

    /// Flushes the entire `self.backbuffer` into `/dev/fb0`.
    #[cfg(target_os = "linux")]
    fn flush_backbuffer(&mut self) {
        self.flush_backbuffer_rows(0, self.height);
    }

    /// Renders a Ratatui [`Buffer`] into the off-screen backbuffer (diffing
    /// against the previous frame) and flushes only the modified scanlines to
    /// `/dev/fb0` video memory.
    pub fn render_buffer(&mut self, buf: &Buffer, default_bg: Color) {
        self.render_buffer_with_overlays(buf, default_bg, &[]);
    }

    /// Pre-scales `img` to `(target_w, target_h)` and converts it once into this
    /// framebuffer's native pixel format so scrolling only performs raw scanline
    /// `copy_from_slice` operations.
    pub fn prepare_inline_image(
        &self,
        img: &RgbImage,
        target_w: u32,
        target_h: u32,
    ) -> PreconvertedFbImage {
        let w = target_w.max(1);
        let h = target_h.max(1);
        let bytes_per_pixel = (self.bpp / 8).max(1) as usize;
        let stride = (w as usize) * bytes_per_pixel;
        let resized = if img.width() == w && img.height() == h {
            img.clone()
        } else {
            image::imageops::resize(img, w, h, image::imageops::FilterType::Triangle)
        };
        let mut pixels = vec![0u8; stride * (h as usize)];
        blit_rgb_to_buffer(
            &resized,
            &mut pixels,
            w,
            h,
            stride as u32,
            self.bpp,
            self.red_offset,
            self.green_offset,
            self.blue_offset,
        );
        PreconvertedFbImage {
            width: w,
            height: h,
            stride,
            pixels,
        }
    }

    /// Renders a Ratatui [`Buffer`] AND any pre-converted inline pixel overlays
    /// into `self.backbuffer` in **one single pass**, draws the software mouse
    /// pointer on top, and flushes `/dev/fb0` **once** (eliminating double-flush
    /// jitter and per-pixel scaling overhead).
    pub fn render_buffer_with_overlays(
        &mut self,
        buf: &Buffer,
        default_bg: Color,
        overlays: &[FbInlineOverlay<'_>],
    ) {
        #[cfg(target_os = "linux")]
        {
            if self.mmap_ptr.is_null() || self.smem_len == 0 || !self.ensure_active_vt_for_write() {
                return;
            }
            if self.prev_default_bg != default_bg {
                self.prev_buffer = None;
                self.prev_default_bg = default_bg;
            }
            let prev_cursor_pos = self.cursor_backup.as_ref().map(|b| (b.px, b.py));
            let old_cursor_y = if let Some(backup) = self.cursor_backup.take() {
                restore_software_cursor_in_slice(&mut self.backbuffer, self.line_length, &backup);
                Some((backup.py, (backup.py + backup.h).min(self.height)))
            } else {
                None
            };

            let wp_slice = if self.image_mode && self.wallpaper_fb.is_some() {
                if self.wallpaper_tints.is_empty() {
                    self.wallpaper_fb.as_deref()
                } else {
                    let grid = (buf.area.width, buf.area.height);
                    if self.wallpaper_tinted_fb.is_none() || self.wallpaper_tint_grid != grid {
                        if let Some(base) = self.wallpaper_fb.as_ref() {
                            let mut tinted = base.clone();
                            apply_tints_to_fb_slice(
                                &mut tinted,
                                self.width,
                                self.height,
                                self.line_length,
                                self.bpp,
                                self.red_offset,
                                self.green_offset,
                                self.blue_offset,
                                grid.0,
                                grid.1,
                                &self.wallpaper_tints,
                            );
                            self.wallpaper_tinted_fb = Some(tinted);
                            self.wallpaper_tint_grid = grid;
                        }
                    }
                    self.wallpaper_tinted_fb
                        .as_deref()
                        .or(self.wallpaper_fb.as_deref())
                }
            } else {
                None
            };
            let mut dirty_bands = Vec::new();
            render_ratatui_buffer_to_slice_incremental_bands(
                buf,
                self.prev_buffer.as_ref(),
                default_bg,
                wp_slice,
                self.ttf_font.as_mut(),
                &mut self.backbuffer,
                self.width,
                self.height,
                self.line_length,
                self.bpp,
                self.red_offset,
                self.green_offset,
                self.blue_offset,
                &mut dirty_bands,
            );
            self.prev_buffer = Some(buf.clone());

            // Fast scanline memcpy for pre-converted inline PNG overlays
            let bpp_bytes = (self.bpp / 8) as usize;
            let fb_stride = self.line_length as usize;
            if bpp_bytes > 0 {
                for ov in overlays {
                    if ov.draw_h == 0
                        || ov.dst_x >= self.width
                        || ov.dst_y >= self.height
                        || ov.src_y >= ov.image.height
                    {
                        continue;
                    }
                    let copy_w = ov.image.width.min(self.width - ov.dst_x) as usize;
                    let copy_bytes = copy_w * bpp_bytes;
                    let max_h = ov
                        .draw_h
                        .min(self.height - ov.dst_y)
                        .min(ov.image.height - ov.src_y);
                    for dy in 0..max_h {
                        let src_off = ((ov.src_y + dy) as usize) * ov.image.stride;
                        let dst_off = ((ov.dst_y + dy) as usize) * fb_stride
                            + (ov.dst_x as usize) * bpp_bytes;
                        if src_off + copy_bytes <= ov.image.pixels.len()
                            && dst_off + copy_bytes <= self.backbuffer.len()
                        {
                            self.backbuffer[dst_off..dst_off + copy_bytes]
                                .copy_from_slice(&ov.image.pixels[src_off..src_off + copy_bytes]);
                        }
                    }
                    let oy0 = ov.dst_y;
                    let oy1 = (ov.dst_y + max_h).min(self.height);
                    merge_dirty_band(&mut dirty_bands, oy0, oy1);
                }
            }

            let new_cursor_pos = if let Some((nx, ny)) = crate::tty_mouse::cursor_normalized() {
                let px = ((nx as u32) * self.width.saturating_sub(1)) / 65535;
                let py = ((ny as u32) * self.height.saturating_sub(1)) / 65535;
                Some((px, py))
            } else {
                crate::tty_mouse::cursor_cell().map(|(col, row)| {
                    let cols = buf.area.width.max(1) as u32;
                    let rows = buf.area.height.max(1) as u32;
                    let cell_w = (self.width / cols).max(1);
                    let cell_h = (self.height / rows).max(1);
                    let px = (col as u32 * cell_w).min(self.width.saturating_sub(1));
                    let py = (row as u32 * cell_h).min(self.height.saturating_sub(1));
                    (px, py)
                })
            };

            let new_cursor_y = if let Some((px, py)) = new_cursor_pos {
                self.cursor_backup = draw_software_cursor_to_slice(
                    &mut self.backbuffer,
                    px,
                    py,
                    self.width,
                    self.height,
                    self.line_length,
                    self.bpp,
                    self.red_offset,
                    self.green_offset,
                    self.blue_offset,
                );
                self.cursor_backup
                    .as_ref()
                    .map(|b| (b.py, (b.py + b.h).min(self.height)))
            } else {
                None
            };

            let cursor_changed = prev_cursor_pos != new_cursor_pos;
            if !dirty_bands.is_empty() || cursor_changed {
                for extra in [old_cursor_y, new_cursor_y].into_iter().flatten() {
                    merge_dirty_band(&mut dirty_bands, extra.0, extra.1);
                }
                for (y0, y1) in dirty_bands {
                    self.flush_backbuffer_rows(y0, y1);
                }
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (buf, default_bg, overlays);
        }
    }

    /// Converts raw `RGBA` (`4 * width * height` bytes) into a device-native
    /// [`PreconvertedFbImage`]. Returns `(preconverted, true)` if any pixel has
    /// `alpha < 255` (indicating alpha blending is needed), or `(preconverted, false)`
    /// when the image is fully opaque and eligible for fast scanline `memcpy`.
    pub fn prepare_rgba_image(
        &self,
        rgba: &[u8],
        width: u32,
        height: u32,
    ) -> (PreconvertedFbImage, bool) {
        let w = width.max(1);
        let h = height.max(1);
        let bpp_bytes = (self.bpp / 8).max(1) as usize;
        let stride = (w as usize) * bpp_bytes;
        let mut pixels = vec![0u8; stride * (h as usize)];
        let mut has_alpha = false;
        let expected_px = (w as usize).saturating_mul(h as usize);
        let avail_px = (rgba.len() / 4).min(expected_px);

        if self.bpp == 32 {
            for idx in 0..avail_px {
                let s = idx * 4;
                let r = rgba[s];
                let g = rgba[s + 1];
                let b = rgba[s + 2];
                let a = rgba[s + 3];
                if a < 255 {
                    has_alpha = true;
                }
                let px = format_pixel_32(
                    r,
                    g,
                    b,
                    self.red_offset,
                    self.green_offset,
                    self.blue_offset,
                );
                let d = idx * 4;
                pixels[d..d + 4].copy_from_slice(&px.to_ne_bytes());
            }
        } else if self.bpp == 24 {
            for idx in 0..avail_px {
                let s = idx * 4;
                let r = rgba[s];
                let g = rgba[s + 1];
                let b = rgba[s + 2];
                if rgba[s + 3] < 255 {
                    has_alpha = true;
                }
                let d = idx * 3;
                if self.red_offset == 16 {
                    pixels[d] = b;
                    pixels[d + 1] = g;
                    pixels[d + 2] = r;
                } else {
                    pixels[d] = r;
                    pixels[d + 1] = g;
                    pixels[d + 2] = b;
                }
            }
        } else if self.bpp == 16 {
            for idx in 0..avail_px {
                let s = idx * 4;
                let r = rgba[s];
                let g = rgba[s + 1];
                let b = rgba[s + 2];
                if rgba[s + 3] < 255 {
                    has_alpha = true;
                }
                let px = format_pixel_16(r, g, b);
                let d = idx * 2;
                pixels[d..d + 2].copy_from_slice(&px.to_ne_bytes());
            }
        }

        (
            PreconvertedFbImage {
                width: w,
                height: h,
                stride,
                pixels,
            },
            has_alpha,
        )
    }

    /// Converts raw `RGB` (`3 * width * height` bytes) into a device-native
    /// [`PreconvertedFbImage`] ready for fast scanline `memcpy`.
    pub fn prepare_rgb_image(&self, rgb: &[u8], width: u32, height: u32) -> PreconvertedFbImage {
        let w = width.max(1);
        let h = height.max(1);
        let bpp_bytes = (self.bpp / 8).max(1) as usize;
        let stride = (w as usize) * bpp_bytes;
        let mut pixels = vec![0u8; stride * (h as usize)];
        let expected_px = (w as usize).saturating_mul(h as usize);
        let avail_px = (rgb.len() / 3).min(expected_px);

        if self.bpp == 32 {
            for idx in 0..avail_px {
                let s = idx * 3;
                let px = format_pixel_32(
                    rgb[s],
                    rgb[s + 1],
                    rgb[s + 2],
                    self.red_offset,
                    self.green_offset,
                    self.blue_offset,
                );
                let d = idx * 4;
                pixels[d..d + 4].copy_from_slice(&px.to_ne_bytes());
            }
        } else if self.bpp == 24 {
            for idx in 0..avail_px {
                let s = idx * 3;
                let d = idx * 3;
                if self.red_offset == 16 {
                    pixels[d] = rgb[s + 2];
                    pixels[d + 1] = rgb[s + 1];
                    pixels[d + 2] = rgb[s];
                } else {
                    pixels[d] = rgb[s];
                    pixels[d + 1] = rgb[s + 1];
                    pixels[d + 2] = rgb[s + 2];
                }
            }
        } else if self.bpp == 16 {
            for idx in 0..avail_px {
                let s = idx * 3;
                let px = format_pixel_16(rgb[s], rgb[s + 1], rgb[s + 2]);
                let d = idx * 2;
                pixels[d..d + 2].copy_from_slice(&px.to_ne_bytes());
            }
        }

        PreconvertedFbImage {
            width: w,
            height: h,
            stride,
            pixels,
        }
    }

    /// Renders a Ratatui [`Buffer`] AND z-ordered [`FbKittyOverlay`] placements
    /// into `self.backbuffer` in a single pass, draws the software mouse pointer
    /// on top, and flushes `/dev/fb0` once.
    ///
    /// When `overlays` is empty and no overlays were drawn on the previous frame,
    /// uses incremental cell/row diffing and flushes only the dirty scanline
    /// bands so interactive shell typing stays snappy on `/dev/fb0`.
    pub fn render_kitty_frame(
        &mut self,
        buf: &Buffer,
        default_bg: Color,
        overlays: &[FbKittyOverlay<'_>],
    ) {
        #[cfg(target_os = "linux")]
        {
            if self.mmap_ptr.is_null() || self.smem_len == 0 || !self.ensure_active_vt_for_write() {
                return;
            }

            let use_incremental = overlays.is_empty() && !self.prev_kitty_had_overlays;
            if use_incremental {
                if self.prev_default_bg != default_bg {
                    self.prev_buffer = None;
                    self.prev_default_bg = default_bg;
                }
                let prev_cursor_pos = self.cursor_backup.as_ref().map(|b| (b.px, b.py));
                let old_cursor_y = if let Some(backup) = self.cursor_backup.take() {
                    restore_software_cursor_in_slice(
                        &mut self.backbuffer,
                        self.line_length,
                        &backup,
                    );
                    Some((backup.py, (backup.py + backup.h).min(self.height)))
                } else {
                    None
                };

                let mut dirty_bands = Vec::new();
                render_ratatui_buffer_to_slice_incremental_bands(
                    buf,
                    self.prev_buffer.as_ref(),
                    default_bg,
                    None,
                    self.ttf_font.as_mut(),
                    &mut self.backbuffer,
                    self.width,
                    self.height,
                    self.line_length,
                    self.bpp,
                    self.red_offset,
                    self.green_offset,
                    self.blue_offset,
                    &mut dirty_bands,
                );
                self.prev_buffer = Some(buf.clone());

                let new_cursor_pos = if let Some((nx, ny)) = crate::tty_mouse::cursor_normalized() {
                    let px = ((nx as u32) * self.width.saturating_sub(1)) / 65535;
                    let py = ((ny as u32) * self.height.saturating_sub(1)) / 65535;
                    Some((px, py))
                } else {
                    crate::tty_mouse::cursor_cell().map(|(col, row)| {
                        let cols = buf.area.width.max(1) as u32;
                        let rows = buf.area.height.max(1) as u32;
                        let cell_w = (self.width / cols).max(1);
                        let cell_h = (self.height / rows).max(1);
                        let px = (col as u32 * cell_w).min(self.width.saturating_sub(1));
                        let py = (row as u32 * cell_h).min(self.height.saturating_sub(1));
                        (px, py)
                    })
                };

                let new_cursor_y = if let Some((px, py)) = new_cursor_pos {
                    let backup = draw_software_cursor_to_slice(
                        &mut self.backbuffer,
                        px,
                        py,
                        self.width,
                        self.height,
                        self.line_length,
                        self.bpp,
                        self.red_offset,
                        self.green_offset,
                        self.blue_offset,
                    );
                    let band = backup
                        .as_ref()
                        .map(|b| (b.py, (b.py + b.h).min(self.height)));
                    self.cursor_backup = backup;
                    band
                } else {
                    None
                };

                if prev_cursor_pos != new_cursor_pos {
                    if let Some((y0, y1)) = old_cursor_y {
                        merge_dirty_band(&mut dirty_bands, y0, y1);
                    }
                    if let Some((y0, y1)) = new_cursor_y {
                        merge_dirty_band(&mut dirty_bands, y0, y1);
                    }
                } else if !dirty_bands.is_empty() {
                    if let Some((y0, y1)) = new_cursor_y {
                        merge_dirty_band(&mut dirty_bands, y0, y1);
                    }
                }

                for (y0, y1) in dirty_bands {
                    self.flush_backbuffer_rows(y0, y1);
                }
                return;
            }

            // Full repaint guarantees deleted/moved Kitty placements leave no stale pixels.
            self.prev_buffer = None;
            self.prev_default_bg = default_bg;
            self.prev_kitty_had_overlays = !overlays.is_empty();

            if let Some(backup) = self.cursor_backup.take() {
                restore_software_cursor_in_slice(&mut self.backbuffer, self.line_length, &backup);
            }

            let _ = render_ratatui_buffer_to_slice_incremental(
                buf,
                None,
                default_bg,
                None,
                self.ttf_font.as_mut(),
                &mut self.backbuffer,
                self.width,
                self.height,
                self.line_length,
                self.bpp,
                self.red_offset,
                self.green_offset,
                self.blue_offset,
            );

            let bpp_bytes = (self.bpp / 8) as usize;
            let fb_stride = self.line_length as usize;
            if bpp_bytes > 0 {
                for ov in overlays {
                    if ov.draw_w == 0
                        || ov.draw_h == 0
                        || ov.dst_x >= self.width
                        || ov.dst_y >= self.height
                        || ov.src_x >= ov.image.width
                        || ov.src_y >= ov.image.height
                    {
                        continue;
                    }
                    let copy_w = ov
                        .draw_w
                        .min(self.width - ov.dst_x)
                        .min(ov.image.width - ov.src_x);
                    let copy_h = ov
                        .draw_h
                        .min(self.height - ov.dst_y)
                        .min(ov.image.height - ov.src_y);
                    if let Some(rgba) = ov.rgba {
                        let img_w = ov.image.width as usize;
                        for dy in 0..copy_h {
                            let sy = (ov.src_y + dy) as usize;
                            let py = ov.dst_y + dy;
                            for dx in 0..copy_w {
                                let sx = (ov.src_x + dx) as usize;
                                let off = (sy * img_w + sx) * 4;
                                if off + 4 <= rgba.len() {
                                    let a = rgba[off + 3];
                                    if a == 0 {
                                        continue;
                                    }
                                    blend_pixel_in_slice(
                                        &mut self.backbuffer,
                                        ov.dst_x + dx,
                                        py,
                                        self.width,
                                        self.height,
                                        self.line_length,
                                        self.bpp,
                                        self.red_offset,
                                        self.green_offset,
                                        self.blue_offset,
                                        rgba[off],
                                        rgba[off + 1],
                                        rgba[off + 2],
                                        a,
                                    );
                                }
                            }
                        }
                    } else {
                        let copy_bytes = (copy_w as usize) * bpp_bytes;
                        let src_x_bytes = (ov.src_x as usize) * bpp_bytes;
                        let dst_x_bytes = (ov.dst_x as usize) * bpp_bytes;
                        for dy in 0..copy_h {
                            let src_off =
                                ((ov.src_y + dy) as usize) * ov.image.stride + src_x_bytes;
                            let dst_off = ((ov.dst_y + dy) as usize) * fb_stride + dst_x_bytes;
                            if src_off + copy_bytes <= ov.image.pixels.len()
                                && dst_off + copy_bytes <= self.backbuffer.len()
                            {
                                self.backbuffer[dst_off..dst_off + copy_bytes].copy_from_slice(
                                    &ov.image.pixels[src_off..src_off + copy_bytes],
                                );
                            }
                        }
                    }
                }
            }

            let new_cursor_pos = if let Some((nx, ny)) = crate::tty_mouse::cursor_normalized() {
                let px = ((nx as u32) * self.width.saturating_sub(1)) / 65535;
                let py = ((ny as u32) * self.height.saturating_sub(1)) / 65535;
                Some((px, py))
            } else {
                crate::tty_mouse::cursor_cell().map(|(col, row)| {
                    let cols = buf.area.width.max(1) as u32;
                    let rows = buf.area.height.max(1) as u32;
                    let cell_w = (self.width / cols).max(1);
                    let cell_h = (self.height / rows).max(1);
                    let px = (col as u32 * cell_w).min(self.width.saturating_sub(1));
                    let py = (row as u32 * cell_h).min(self.height.saturating_sub(1));
                    (px, py)
                })
            };

            if let Some((px, py)) = new_cursor_pos {
                self.cursor_backup = draw_software_cursor_to_slice(
                    &mut self.backbuffer,
                    px,
                    py,
                    self.width,
                    self.height,
                    self.line_length,
                    self.bpp,
                    self.red_offset,
                    self.green_offset,
                    self.blue_offset,
                );
            }

            self.flush_backbuffer_rows(0, self.height);
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (buf, default_bg, overlays);
        }
    }

    /// Blits a vertically cropped region `(src_y .. src_y + src_h)` of `img`
    /// onto `(dst_x, dst_y)` spanning `(dst_w, dst_h)` pixels in the framebuffer
    /// backbuffer and flushes only those scanlines (preserving the software
    /// mouse pointer on top).
    #[allow(clippy::too_many_arguments)]
    pub fn blit_subrect_cropped(
        &mut self,
        img: &RgbImage,
        dst_x: u32,
        dst_y: u32,
        src_y: u32,
        src_h: u32,
        dst_w: u32,
        dst_h: u32,
    ) {
        #[cfg(target_os = "linux")]
        {
            if self.mmap_ptr.is_null()
                || self.smem_len == 0
                || dst_w == 0
                || dst_h == 0
                || src_h == 0
                || img.width() == 0
                || img.height() == 0
                || dst_x >= self.width
                || dst_y >= self.height
            {
                return;
            }
            // Temporarily erase software pointer so the image doesn't clobber its backup
            let prev_cursor = self.cursor_backup.take();
            if let Some(ref backup) = prev_cursor {
                restore_software_cursor_in_slice(&mut self.backbuffer, self.line_length, backup);
            }

            let draw_w = dst_w.min(self.width - dst_x);
            let draw_h = dst_h.min(self.height - dst_y);
            let src_w = img.width();
            let max_src_y = img.height().saturating_sub(1);

            for dy in 0..draw_h {
                let sy =
                    (src_y + ((dy as u64 * src_h as u64) / (dst_h as u64)) as u32).min(max_src_y);
                let py = dst_y + dy;
                for dx in 0..draw_w {
                    let sx = (((dx as u64 * src_w as u64) / (dst_w as u64)) as u32)
                        .min(src_w.saturating_sub(1));
                    let p = img.get_pixel(sx, sy);
                    write_pixel_to_slice(
                        &mut self.backbuffer,
                        dst_x + dx,
                        py,
                        self.width,
                        self.height,
                        self.line_length,
                        self.bpp,
                        self.red_offset,
                        self.green_offset,
                        self.blue_offset,
                        p[0],
                        p[1],
                        p[2],
                    );
                }
            }

            let mut flush_y0 = dst_y;
            let mut flush_y1 = (dst_y + draw_h).min(self.height);
            if let Some(backup) = prev_cursor {
                self.cursor_backup = draw_software_cursor_to_slice(
                    &mut self.backbuffer,
                    backup.px,
                    backup.py,
                    self.width,
                    self.height,
                    self.line_length,
                    self.bpp,
                    self.red_offset,
                    self.green_offset,
                    self.blue_offset,
                );
                if let Some(ref cur) = self.cursor_backup {
                    flush_y0 = flush_y0.min(cur.py);
                    flush_y1 = flush_y1.max((cur.py + cur.h).min(self.height));
                }
            }
            self.flush_backbuffer_rows(flush_y0, flush_y1);
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (img, dst_x, dst_y, src_y, src_h, dst_w, dst_h);
        }
    }

    /// Blits an image directly onto the mapped framebuffer video memory.
    pub fn blit(&mut self, img: &RgbImage) {
        #[cfg(target_os = "linux")]
        {
            if self.mmap_ptr.is_null() || self.smem_len == 0 || !self.ensure_active_vt_for_write() {
                return;
            }
            self.prev_buffer = None;
            self.prev_kitty_had_overlays = false;
            self.cursor_backup = None;
            blit_rgb_to_buffer(
                img,
                &mut self.backbuffer,
                self.width,
                self.height,
                self.line_length,
                self.bpp,
                self.red_offset,
                self.green_offset,
                self.blue_offset,
            );
            self.flush_backbuffer();
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = img;
        }
    }

    /// Loads an image file from disk and blits it onto the framebuffer.
    pub fn blit_file<P: AsRef<Path>>(&mut self, path: P) -> bool {
        if let Ok(img) = image::open(path) {
            self.blit(&img.to_rgb8());
            true
        } else {
            false
        }
    }

    /// Clears the framebuffer video memory with the specified RGB color.
    pub fn clear(&mut self, r: u8, g: u8, b: u8) {
        #[cfg(target_os = "linux")]
        {
            if self.mmap_ptr.is_null() || self.smem_len == 0 || !self.ensure_active_vt_for_write() {
                return;
            }
            self.prev_buffer = None;
            self.prev_kitty_had_overlays = false;
            self.cursor_backup = None;
            fill_rect_solid(
                &mut self.backbuffer,
                0,
                0,
                self.width,
                self.height,
                self.width,
                self.height,
                self.line_length,
                self.bpp,
                self.red_offset,
                self.green_offset,
                self.blue_offset,
                r,
                g,
                b,
            );
            self.flush_backbuffer();
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (r, g, b);
        }
    }
}

impl Drop for FramebufferDevice {
    fn drop(&mut self) {
        crate::unicode_font::set_framebuffer_unicode_active(false);
        #[cfg(target_os = "linux")]
        {
            if !self.mmap_ptr.is_null() && self.smem_len > 0 {
                unsafe {
                    libc::munmap(self.mmap_ptr as *mut libc::c_void, self.smem_len);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::layout::Rect;
    use ratatui::style::Style;

    #[test]
    fn test_format_pixel_32() {
        let val = format_pixel_32(255, 128, 64, 16, 8, 0);
        assert_eq!(val, (255 << 16) | (128 << 8) | 64);
    }

    #[test]
    fn test_format_pixel_16() {
        let val = format_pixel_16(255, 255, 255);
        assert_eq!(val, 0xFFFF);

        let black = format_pixel_16(0, 0, 0);
        assert_eq!(black, 0x0000);
    }

    #[test]
    fn test_blit_rgb_to_buffer_in_memory() {
        let mut img = RgbImage::new(2, 2);
        img.put_pixel(0, 0, image::Rgb([255, 0, 0]));
        img.put_pixel(1, 0, image::Rgb([0, 255, 0]));
        img.put_pixel(0, 1, image::Rgb([0, 0, 255]));
        img.put_pixel(1, 1, image::Rgb([255, 255, 255]));

        let mut buf = vec![0u8; 2 * 2 * 4];
        blit_rgb_to_buffer(&img, &mut buf, 2, 2, 8, 32, 16, 8, 0);

        let p00 = u32::from_ne_bytes(buf[0..4].try_into().unwrap());
        assert_eq!(p00, 255 << 16);

        let p10 = u32::from_ne_bytes(buf[4..8].try_into().unwrap());
        assert_eq!(p10, 255 << 8);

        let p01 = u32::from_ne_bytes(buf[8..12].try_into().unwrap());
        assert_eq!(p01, 255);
    }

    #[test]
    fn test_render_ratatui_buffer_text_and_full_res_wallpaper() {
        // 2x1 character grid rendered onto a 16x16 32-bit framebuffer
        let mut ratatui_buf = Buffer::empty(Rect::new(0, 0, 2, 1));
        // Cell (0, 0): half-block '▀' with Red upper, Blue lower
        ratatui_buf[(0, 0)].set_symbol("▀").set_style(
            Style::default()
                .fg(Color::Rgb(255, 0, 0))
                .bg(Color::Rgb(0, 0, 255)),
        );
        // Cell (1, 0): transparent background (Color::Reset) over full-res wallpaper
        ratatui_buf[(1, 0)]
            .set_symbol(" ")
            .set_style(Style::default().fg(Color::White).bg(Color::Reset));

        let mut wp_img = RgbImage::new(16, 16);
        for y in 0..16 {
            for x in 0..16 {
                wp_img.put_pixel(x, y, image::Rgb([10, 200, 30]));
            }
        }
        let mut wp_slice = vec![0u8; 16 * 16 * 4];
        blit_rgb_to_buffer(&wp_img, &mut wp_slice, 16, 16, 64, 32, 16, 8, 0);

        let mut fb_out = vec![0u8; 16 * 16 * 4];
        render_ratatui_buffer_to_slice(
            &ratatui_buf,
            Color::Black,
            Some(&wp_slice),
            &mut fb_out,
            16,
            16,
            64,
            32,
            16,
            8,
            0,
        );

        // Cell (0, 0) top half (x=2, y=2) should be Red (255, 0, 0)
        let top_idx = (2 * 16 + 2) * 4;
        let top_px = u32::from_ne_bytes(fb_out[top_idx..top_idx + 4].try_into().unwrap());
        assert_eq!(top_px, format_pixel_32(255, 0, 0, 16, 8, 0));

        // Cell (0, 0) bottom half (x=2, y=12) should be Blue (0, 0, 255)
        let bot_idx = (12 * 16 + 2) * 4;
        let bot_px = u32::from_ne_bytes(fb_out[bot_idx..bot_idx + 4].try_into().unwrap());
        assert_eq!(bot_px, format_pixel_32(0, 0, 255, 16, 8, 0));

        // Cell (1, 0) (x=12, y=8) has Color::Reset bg so full-res wallpaper (10, 200, 30) shines through
        let wp_idx = (8 * 16 + 12) * 4;
        let wp_px = u32::from_ne_bytes(fb_out[wp_idx..wp_idx + 4].try_into().unwrap());
        assert_eq!(wp_px, format_pixel_32(10, 200, 30, 16, 8, 0));
    }

    #[test]
    fn test_evaluate_console_env_desktop_and_linux_vt_guards() {
        // 1. GNOME Terminal on X11 desktop -> desktop=true, linux_console=false
        assert_eq!(
            evaluate_console_env(
                Some("xterm-256color"),
                Some("x11"),
                Some(":0"),
                None,
                false,
                false
            ),
            (true, false)
        );

        // 2. Spoofed TERM=linux inside X11 desktop -> desktop=true, linux_console=false
        assert_eq!(
            evaluate_console_env(Some("linux"), Some("x11"), Some(":0"), None, false, false),
            (true, false)
        );

        // 3. Real Linux VT (Ctrl+Alt+F2, XDG_SESSION_TYPE=tty, TERM=linux) -> desktop=false, linux_console=true
        assert_eq!(
            evaluate_console_env(Some("linux"), Some("tty"), None, None, false, false),
            (false, true)
        );

        // 4. Minimal Debian console without systemd/XDG vars -> desktop=false, linux_console=true
        assert_eq!(
            evaluate_console_env(Some("linux"), None, None, None, false, false),
            (false, true)
        );

        // 5. Explicit BASHMENU_FB_DISABLE=1 disables linux_console
        assert_eq!(
            evaluate_console_env(Some("linux"), Some("tty"), None, None, false, true),
            (false, false)
        );
    }

    #[test]
    fn test_framebuffer_path_and_username_validation_issue_92() {
        // Valid /dev/fb[0-9]+ device names
        assert!(is_valid_framebuffer_device_name("/dev/fb0"));
        assert!(is_valid_framebuffer_device_name("/dev/fb1"));
        assert!(is_valid_framebuffer_device_name("/dev/fb12"));

        // Invalid paths / traversal / arbitrary files
        assert!(!is_valid_framebuffer_device_name(""));
        assert!(!is_valid_framebuffer_device_name("/dev/fb"));
        assert!(!is_valid_framebuffer_device_name("/dev/fb0a"));
        assert!(!is_valid_framebuffer_device_name("/dev/fb0/../sda"));
        assert!(!is_valid_framebuffer_device_name("/etc/shadow"));
        assert!(!is_valid_framebuffer_device_name("dev/fb0"));
        assert!(!is_valid_framebuffer_device_name("/tmp/fb0"));

        // Unix username validation
        assert!(is_valid_unix_username("andrew"));
        assert!(is_valid_unix_username("user_1.test-2"));
        assert!(!is_valid_unix_username(""));
        assert!(!is_valid_unix_username("-bad"));
        assert!(!is_valid_unix_username("user:rw"));
        assert!(!is_valid_unix_username("user;id"));

        // On Linux, real filesystem check rejects non-char-devices and non-fb paths
        #[cfg(target_os = "linux")]
        {
            assert!(!validate_framebuffer_device_path("/etc/passwd"));
            assert!(!validate_framebuffer_device_path("/dev/null"));
            assert!(!validate_framebuffer_device_path("/tmp/fb0"));
        }
    }

    #[test]
    fn test_blend_pixel_in_slice_32bit_and_16bit() {
        // 32-bit BGRA/XRGB (red_offset=16, green_offset=8, blue_offset=0)
        let mut buf32 = vec![0u8; 4 * 4]; // 2x2
        fill_rect_solid(&mut buf32, 0, 0, 2, 2, 2, 2, 8, 32, 16, 8, 0, 20, 40, 60);

        // Alpha 0 leaves background untouched
        blend_pixel_in_slice(&mut buf32, 0, 0, 2, 2, 8, 32, 16, 8, 0, 0, 255, 0, 0);
        let p0 = u32::from_ne_bytes([buf32[0], buf32[1], buf32[2], buf32[3]]);
        assert_eq!(p0, format_pixel_32(20, 40, 60, 16, 8, 0));

        // Alpha 255 writes full foreground green
        blend_pixel_in_slice(&mut buf32, 1, 0, 2, 2, 8, 32, 16, 8, 0, 0, 255, 0, 255);
        let p1 = u32::from_ne_bytes([buf32[4], buf32[5], buf32[6], buf32[7]]);
        assert_eq!(p1, format_pixel_32(0, 255, 0, 16, 8, 0));

        // Alpha 128 blends ~50% red (255, 0, 0) over (20, 40, 60)
        blend_pixel_in_slice(&mut buf32, 0, 1, 2, 2, 8, 32, 16, 8, 0, 255, 0, 0, 128);
        let p2 = u32::from_ne_bytes([buf32[8], buf32[9], buf32[10], buf32[11]]);
        let r = ((p2 >> 16) & 0xFF) as u8;
        let g = ((p2 >> 8) & 0xFF) as u8;
        let b = (p2 & 0xFF) as u8;
        assert!((135..=141).contains(&r), "expected ~138, got {r}");
        assert!((18..=22).contains(&g), "expected ~20, got {g}");
        assert!((28..=32).contains(&b), "expected ~30, got {b}");

        // 16-bit RGB565 alpha blend
        let mut buf16 = vec![0u8; 2 * 2]; // 2x1
        fill_rect_solid(&mut buf16, 0, 0, 2, 1, 2, 1, 4, 16, 11, 5, 0, 0, 0, 0);
        blend_pixel_in_slice(&mut buf16, 0, 0, 2, 1, 4, 16, 11, 5, 0, 0, 255, 0, 255);
        let px16 = u16::from_ne_bytes([buf16[0], buf16[1]]);
        assert_eq!(px16, format_pixel_16(0, 255, 0));
    }

    #[test]
    fn test_incremental_buffer_diff_dirty_rows() {
        use ratatui::layout::Rect;
        use ratatui::style::Style;

        let area = Rect::new(0, 0, 4, 4);
        let mut buf1 = Buffer::empty(area);
        buf1[(0, 0)]
            .set_char('A')
            .set_style(Style::default().fg(Color::Rgb(0, 255, 0)));
        buf1[(0, 1)]
            .set_char('B')
            .set_style(Style::default().fg(Color::Rgb(255, 0, 0)));

        let width = 32u32;
        let height = 64u32;
        let stride = width * 4;
        let mut target = vec![0u8; (stride * height) as usize];

        // First render (no prev_buf) dirties full height
        let dirty1 = render_ratatui_buffer_to_slice_incremental(
            &buf1,
            None,
            Color::Reset,
            None,
            None,
            &mut target,
            width,
            height,
            stride,
            32,
            16,
            8,
            0,
        );
        assert_eq!(dirty1, Some((0, height)));

        // Identical second frame returns None (0 dirty rows)
        let dirty2 = render_ratatui_buffer_to_slice_incremental(
            &buf1,
            Some(&buf1),
            Color::Reset,
            None,
            None,
            &mut target,
            width,
            height,
            stride,
            32,
            16,
            8,
            0,
        );
        assert_eq!(dirty2, None);

        // Changing ONLY row 2 dirties ONLY row 2's pixel band (32..48)
        let mut buf2 = buf1.clone();
        buf2[(1, 2)]
            .set_char('C')
            .set_style(Style::default().fg(Color::Rgb(0, 200, 255)));
        let dirty3 = render_ratatui_buffer_to_slice_incremental(
            &buf2,
            Some(&buf1),
            Color::Reset,
            None,
            None,
            &mut target,
            width,
            height,
            stride,
            32,
            16,
            8,
            0,
        );
        assert_eq!(dirty3, Some((32, 48)));
    }

    #[test]
    fn test_software_cursor_draw_and_restore_is_lossless() {
        let width = 64u32;
        let height = 64u32;
        let stride = width * 4;
        // Fill with a non-trivial pattern so any restore bug is immediately caught.
        let original: Vec<u8> = (0..(stride * height) as usize)
            .map(|i| ((i * 37) & 0xFF) as u8)
            .collect();
        let mut fb = original.clone();

        let backup =
            draw_software_cursor_to_slice(&mut fb, 10, 12, width, height, stride, 32, 16, 8, 0)
                .expect("cursor backup");
        assert_eq!(
            (backup.px, backup.py, backup.w, backup.h),
            (10, 12, FB_CURSOR_W, FB_CURSOR_H)
        );
        // Tip pixel (10, 12) is outline (black = 0,0,0) and interior (11, 14) is fill (white = 255,255,255).
        assert_ne!(fb, original);
        let tip_off = (12 * stride + 10 * 4) as usize;
        assert_eq!(&fb[tip_off..tip_off + 3], &[0, 0, 0]);
        let fill_off = (14 * stride + 11 * 4) as usize;
        assert_eq!(&fb[fill_off..fill_off + 3], &[255, 255, 255]);

        restore_software_cursor_in_slice(&mut fb, stride, &backup);
        assert_eq!(
            fb, original,
            "restoring software cursor must be byte-for-byte lossless"
        );
    }

    #[test]
    fn test_vt_switch_tracker_away_and_return_lifecycle() {
        let mut tracker = VtSwitchTracker::new(Some(1));
        assert!(!tracker.is_away());

        // Staying on tty1: active, no repaint needed
        assert_eq!(tracker.poll(Some(1)), (true, false));
        assert!(!tracker.is_away());

        // Switch to tty7 (X11/Wayland): suppress writes and mark away
        assert_eq!(tracker.poll(Some(7)), (false, false));
        assert!(tracker.is_away());
        assert_eq!(tracker.poll(Some(7)), (false, false));
        assert!(tracker.is_away());

        // Switch back to tty1: active + just_returned == true (once)
        assert_eq!(tracker.poll(Some(1)), (true, true));
        assert!(!tracker.is_away());

        // Subsequent polls on tty1 do not re-trigger return
        assert_eq!(tracker.poll(Some(1)), (true, false));

        // Unknown VT (e.g. non-VT environment) always allows writes
        let mut unknown = VtSwitchTracker::new(None);
        assert_eq!(unknown.poll(Some(7)), (true, false));
        assert_eq!(unknown.poll(None), (true, false));
    }

    #[test]
    fn test_display_wake_tracker_suspend_lid_dpms_and_fb_state() {
        let initial = DisplayPowerSample {
            suspend_delta_ms: Some(10_000),
            lid_closed: Some(false),
            drm_on_count: Some(1),
            fb_state: Some(0),
        };
        let mut tracker = DisplayWakeTracker::new(initial);

        // Steady state: no repaint
        assert!(!tracker.poll(initial));

        // 1. Small clock jitter (<1s) does not trigger; >=1s jump (suspend/resume) does
        assert!(!tracker.poll(DisplayPowerSample {
            suspend_delta_ms: Some(10_250),
            ..Default::default()
        }));
        assert!(tracker.poll(DisplayPowerSample {
            suspend_delta_ms: Some(15_250),
            ..Default::default()
        }));
        assert!(!tracker.poll(DisplayPowerSample {
            suspend_delta_ms: Some(15_250),
            ..Default::default()
        }));

        // 2. ACPI lid closed -> open triggers once on open
        assert!(!tracker.poll(DisplayPowerSample {
            lid_closed: Some(true),
            ..Default::default()
        }));
        assert!(!tracker.poll(DisplayPowerSample {
            lid_closed: Some(true),
            ..Default::default()
        }));
        assert!(tracker.poll(DisplayPowerSample {
            lid_closed: Some(false),
            ..Default::default()
        }));
        assert!(!tracker.poll(DisplayPowerSample {
            lid_closed: Some(false),
            ..Default::default()
        }));

        // 3. DRM DPMS drops 1 -> 0 (screen blank/off), then 0 -> 1 (unblank/on)
        assert!(!tracker.poll(DisplayPowerSample {
            drm_on_count: Some(0),
            ..Default::default()
        }));
        assert!(tracker.poll(DisplayPowerSample {
            drm_on_count: Some(1),
            ..Default::default()
        }));
        assert!(!tracker.poll(DisplayPowerSample {
            drm_on_count: Some(1),
            ..Default::default()
        }));

        // 4. Framebuffer power state 0 -> 1 (blanked) -> 0 (active)
        assert!(!tracker.poll(DisplayPowerSample {
            fb_state: Some(1),
            ..Default::default()
        }));
        assert!(tracker.poll(DisplayPowerSample {
            fb_state: Some(0),
            ..Default::default()
        }));
        assert!(!tracker.poll(DisplayPowerSample {
            fb_state: Some(0),
            ..Default::default()
        }));
    }

    #[test]
    fn test_display_power_parsers() {
        assert_eq!(parse_lid_state_str("state:      closed\n"), Some(true));
        assert_eq!(parse_lid_state_str("state:      open\n"), Some(false));
        assert_eq!(parse_lid_state_str("unknown"), None);

        assert!(parse_drm_dpms_is_on("On\n"));
        assert!(parse_drm_dpms_is_on("on"));
        assert!(!parse_drm_dpms_is_on("Off\n"));
        assert!(!parse_drm_dpms_is_on("Standby\n"));
        assert!(!parse_drm_dpms_is_on("Suspend\n"));

        assert_eq!(parse_fb_state_str("0\n"), Some(0));
        assert_eq!(parse_fb_state_str("1\n"), Some(1));
        assert_eq!(parse_fb_state_str(""), None);
    }

    #[test]
    fn test_apply_tints_to_fb_slice_32bpp() {
        let mut slice = vec![0u8; 4 * 2 * 4];
        let base_px: u32 = (200 << 16) | (100 << 8) | 50;
        for chunk in slice.as_chunks_mut::<4>().0 {
            chunk.copy_from_slice(&base_px.to_ne_bytes());
        }
        let tints = [TintRegion {
            rect: ratatui::layout::Rect::new(2, 0, 2, 2),
            color: Color::Rgb(0, 0, 0),
            opacity: 50,
        }];
        apply_tints_to_fb_slice(&mut slice, 4, 2, 16, 32, 16, 8, 0, 4, 2, &tints);
        let left = u32::from_ne_bytes([slice[0], slice[1], slice[2], slice[3]]);
        assert_eq!(left, base_px);
        let right = u32::from_ne_bytes([slice[8], slice[9], slice[10], slice[11]]);
        assert_eq!(right, (100 << 16) | (50 << 8) | 25);
    }

    #[test]
    fn test_apply_tints_to_fb_slice_16bpp_and_24bpp() {
        // 16bpp RGB565: R=248 (31<<11), G=0, B=0
        let mut slice16 = vec![0u8; 4];
        let red16: u16 = 31 << 11;
        slice16[0..2].copy_from_slice(&red16.to_ne_bytes());
        slice16[2..4].copy_from_slice(&red16.to_ne_bytes());
        let tints16 = [TintRegion {
            rect: ratatui::layout::Rect::new(1, 0, 1, 1),
            color: Color::Rgb(0, 0, 0),
            opacity: 50,
        }];
        apply_tints_to_fb_slice(&mut slice16, 2, 1, 4, 16, 11, 5, 0, 2, 1, &tints16);
        assert_eq!(u16::from_ne_bytes([slice16[0], slice16[1]]), red16);
        let tinted16 = u16::from_ne_bytes([slice16[2], slice16[3]]);
        assert!(tinted16 < red16 && tinted16 > 0);

        // 24bpp BGR (red_offset == 16): B=50, G=100, R=200
        let mut slice24 = vec![50, 100, 200, 50, 100, 200];
        apply_tints_to_fb_slice(&mut slice24, 2, 1, 6, 24, 16, 8, 0, 2, 1, &tints16);
        assert_eq!(&slice24[0..3], &[50, 100, 200]);
        assert_eq!(&slice24[3..6], &[25, 50, 100]);
    }

    #[test]
    fn test_merge_dirty_band_coalesces_bridging_and_unsorted_intervals() {
        let mut bands = Vec::new();
        merge_dirty_band(&mut bands, 10, 20);
        merge_dirty_band(&mut bands, 50, 60);
        // Bridging interval overlaps both existing bands
        merge_dirty_band(&mut bands, 0, 55);
        assert_eq!(bands, vec![(0, 60)]);

        // Unsorted prepend and adjacent merge
        merge_dirty_band(&mut bands, 80, 90);
        merge_dirty_band(&mut bands, 60, 70);
        assert_eq!(bands, vec![(0, 70), (80, 90)]);
    }
}

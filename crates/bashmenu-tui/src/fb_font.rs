//! Bitmap font and procedural box/block glyph rasterizer for Linux framebuffer.
//!
//! Provides a self-contained 8x16 bitmap font table for printable ASCII and
//! common symbols, along with a resolution-independent procedural rasterizer
//! for Unicode Box-Drawing (`U+2500..=U+257F`), Block Elements
//! (`U+2580..=U+259F`), and geometric UI indicators.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Bounds of a character cell in framebuffer pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellPixelRect {
    /// Leftmost pixel column (inclusive).
    pub x0: u32,
    /// Topmost pixel row (inclusive).
    pub y0: u32,
    /// Rightmost pixel column (exclusive).
    pub x1: u32,
    /// Bottommost pixel row (exclusive).
    pub y1: u32,
}

/// Attempts to draw a procedural glyph (box-drawing, block element, or UI icon)
/// into `plot_pixel(px, py)`. Returns `true` if `ch` was handled procedurally.
pub fn draw_procedural_glyph<F>(
    ch: char,
    rect: CellPixelRect,
    bold: bool,
    mut plot_pixel: F,
) -> bool
where
    F: FnMut(u32, u32),
{
    let cw = rect.x1.saturating_sub(rect.x0);
    let ch_px = rect.y1.saturating_sub(rect.y0);
    if cw == 0 || ch_px == 0 {
        return true;
    }

    let xm = rect.x0 + cw / 2;
    let ym = rect.y0 + ch_px / 2;

    // 1. Block Elements (U+2580 ..= U+259F)
    let code = ch as u32;
    if (0x2580..=0x259F).contains(&code) {
        let mut fill_box = |bx0: u32, by0: u32, bx1: u32, by1: u32| {
            for py in by0..by1 {
                for px in bx0..bx1 {
                    plot_pixel(px, py);
                }
            }
        };

        match ch {
            '▀' => fill_box(rect.x0, rect.y0, rect.x1, ym),
            '▁' => fill_box(
                rect.x0,
                rect.y1.saturating_sub((ch_px + 4) / 8),
                rect.x1,
                rect.y1,
            ),
            '▂' => fill_box(
                rect.x0,
                rect.y1.saturating_sub((ch_px * 2) / 8),
                rect.x1,
                rect.y1,
            ),
            '▃' => fill_box(
                rect.x0,
                rect.y1.saturating_sub((ch_px * 3) / 8),
                rect.x1,
                rect.y1,
            ),
            '▄' => fill_box(rect.x0, ym, rect.x1, rect.y1),
            '▅' => fill_box(
                rect.x0,
                rect.y1.saturating_sub((ch_px * 5) / 8),
                rect.x1,
                rect.y1,
            ),
            '▆' => fill_box(
                rect.x0,
                rect.y1.saturating_sub((ch_px * 6) / 8),
                rect.x1,
                rect.y1,
            ),
            '▇' => fill_box(
                rect.x0,
                rect.y1.saturating_sub((ch_px * 7) / 8),
                rect.x1,
                rect.y1,
            ),
            '█' => fill_box(rect.x0, rect.y0, rect.x1, rect.y1),
            '▉' => fill_box(rect.x0, rect.y0, rect.x0 + (cw * 7) / 8, rect.y1),
            '▊' => fill_box(rect.x0, rect.y0, rect.x0 + (cw * 6) / 8, rect.y1),
            '▋' => fill_box(rect.x0, rect.y0, rect.x0 + (cw * 5) / 8, rect.y1),
            '▌' => fill_box(rect.x0, rect.y0, xm, rect.y1),
            '▍' => fill_box(rect.x0, rect.y0, rect.x0 + (cw * 3) / 8, rect.y1),
            '▎' => fill_box(rect.x0, rect.y0, rect.x0 + (cw * 2) / 8, rect.y1),
            '▏' => fill_box(rect.x0, rect.y0, rect.x0 + ((cw + 4) / 8).max(1), rect.y1),
            '▐' => fill_box(xm, rect.y0, rect.x1, rect.y1),
            '▔' => fill_box(
                rect.x0,
                rect.y0,
                rect.x1,
                rect.y0 + ((ch_px + 4) / 8).max(1),
            ),
            '▕' => fill_box(
                rect.x1.saturating_sub(((cw + 4) / 8).max(1)),
                rect.y0,
                rect.x1,
                rect.y1,
            ),
            '░' => {
                for py in rect.y0..rect.y1 {
                    for px in rect.x0..rect.x1 {
                        if (px % 2 == 0) && (py % 2 == 0) {
                            plot_pixel(px, py);
                        }
                    }
                }
            }
            '▒' => {
                for py in rect.y0..rect.y1 {
                    for px in rect.x0..rect.x1 {
                        if (px + py) % 2 == 0 {
                            plot_pixel(px, py);
                        }
                    }
                }
            }
            '▓' => {
                for py in rect.y0..rect.y1 {
                    for px in rect.x0..rect.x1 {
                        if (px % 2 != 0) || (py % 2 != 0) {
                            plot_pixel(px, py);
                        }
                    }
                }
            }
            // Quadrant block characters
            '▖' | '▗' | '▘' | '▝' | '▚' | '▞' | '▛' | '▜' | '▙' | '▟' => {
                let (tl, tr, bl, br) = match ch {
                    '▘' => (true, false, false, false),
                    '▝' => (false, true, false, false),
                    '▖' => (false, false, true, false),
                    '▗' => (false, false, false, true),
                    '▚' => (true, false, false, true),
                    '▞' => (false, true, true, false),
                    '▛' => (true, true, true, false),
                    '▜' => (true, true, false, true),
                    '▙' => (true, false, true, true),
                    '▟' => (false, true, true, true),
                    _ => (false, false, false, false),
                };
                if tl {
                    fill_box(rect.x0, rect.y0, xm, ym);
                }
                if tr {
                    fill_box(xm, rect.y0, rect.x1, ym);
                }
                if bl {
                    fill_box(rect.x0, ym, xm, rect.y1);
                }
                if br {
                    fill_box(xm, ym, rect.x1, rect.y1);
                }
            }
            _ => {}
        }
        return true;
    }

    // 2. Box-Drawing Characters (U+2500 ..= U+257F)
    if (0x2500..=0x257F).contains(&code) {
        // Arm weights: 0 = none, 1 = light, 2 = heavy, 3 = double
        let (left, right, up, down, dashed): (u8, u8, u8, u8, bool) = match ch {
            '─' => (1, 1, 0, 0, false),
            '━' => (2, 2, 0, 0, false),
            '│' => (0, 0, 1, 1, false),
            '┃' => (0, 0, 2, 2, false),
            '┄' | '┈' => (1, 1, 0, 0, true),
            '┅' | '┉' => (2, 2, 0, 0, true),
            '┆' | '┊' => (0, 0, 1, 1, true),
            '┇' | '┋' => (0, 0, 2, 2, true),
            '┌' | '╭' => (0, 1, 0, 1, false),
            '┍' => (0, 2, 0, 1, false),
            '┎' => (0, 1, 0, 2, false),
            '┏' => (0, 2, 0, 2, false),
            '┐' | '╮' => (1, 0, 0, 1, false),
            '┑' => (2, 0, 0, 1, false),
            '┒' => (1, 0, 0, 2, false),
            '┓' => (2, 0, 0, 2, false),
            '└' | '╰' => (0, 1, 1, 0, false),
            '┕' => (0, 2, 1, 0, false),
            '┖' => (0, 1, 2, 0, false),
            '┗' => (0, 2, 2, 0, false),
            '┘' | '╯' => (1, 0, 1, 0, false),
            '┙' => (2, 0, 1, 0, false),
            '┚' => (1, 0, 2, 0, false),
            '┛' => (2, 0, 2, 0, false),
            '├' => (0, 1, 1, 1, false),
            '┝' => (0, 2, 1, 1, false),
            '┞' | '┟' | '┠' | '┡' | '┢' | '┣' => (0, 2, 2, 2, false),
            '┤' => (1, 0, 1, 1, false),
            '┥' => (2, 0, 1, 1, false),
            '┦' | '┧' | '┨' | '┩' | '┪' | '┫' => (2, 0, 2, 2, false),
            '┬' => (1, 1, 0, 1, false),
            '┭' | '┮' | '┯' | '┰' | '┱' | '┲' | '┳' => (2, 2, 0, 2, false),
            '┴' => (1, 1, 1, 0, false),
            '┵' | '┶' | '┷' | '┸' | '┹' | '┺' | '┻' => (2, 2, 2, 0, false),
            '┼' => (1, 1, 1, 1, false),
            '┽' | '┾' | '┿' | '╀' | '╁' | '╂' | '╃' | '╄' | '╅' | '╆' | '╇' | '╈' | '╉' | '╊'
            | '╋' => (2, 2, 2, 2, false),
            '═' => (3, 3, 0, 0, false),
            '║' => (0, 0, 3, 3, false),
            '╒' | '╓' | '╔' => (0, 3, 0, 3, false),
            '╕' | '╖' | '╗' => (3, 0, 0, 3, false),
            '╘' | '╙' | '╚' => (0, 3, 3, 0, false),
            '╛' | '╜' | '╝' => (3, 0, 3, 0, false),
            '╞' => (0, 3, 1, 1, false),
            '╟' | '╠' => (0, 3, 3, 3, false),
            '╡' => (3, 0, 1, 1, false),
            '╢' | '╣' => (3, 0, 3, 3, false),
            '╤' | '╥' | '╦' => (3, 3, 0, 3, false),
            '╧' | '╨' | '╩' => (3, 3, 3, 0, false),
            '╪' | '╫' | '╬' => (3, 3, 3, 3, false),
            '╴' => (1, 0, 0, 0, false),
            '╵' => (0, 0, 1, 0, false),
            '╶' => (0, 1, 0, 0, false),
            '╷' => (0, 0, 0, 1, false),
            '╸' => (2, 0, 0, 0, false),
            '╹' => (0, 0, 2, 0, false),
            '╺' => (0, 2, 0, 0, false),
            '╻' => (0, 0, 0, 2, false),
            '╼' => (1, 2, 0, 0, false),
            '╽' => (0, 0, 1, 2, false),
            '╾' => (2, 1, 0, 0, false),
            '╿' => (0, 0, 2, 1, false),
            _ => (1, 1, 1, 1, false),
        };

        let light_t = ((cw.min(ch_px)) / 10).max(1) + u32::from(bold);
        let heavy_t = (light_t * 2).max(2);
        let sep = (light_t + 1).max(2);

        {
            let mut draw_h = |x_start: u32, x_end: u32, weight: u8| {
                if weight == 0 {
                    return;
                }
                if weight == 3 {
                    let y_top = ym.saturating_sub(sep).max(rect.y0);
                    let y_bot = (ym + sep).min(rect.y1.saturating_sub(1));
                    for px in x_start..x_end {
                        for dy in 0..light_t {
                            if y_top + dy < rect.y1 {
                                plot_pixel(px, y_top + dy);
                            }
                            if y_bot + dy < rect.y1 {
                                plot_pixel(px, y_bot + dy);
                            }
                        }
                    }
                } else {
                    let t = if weight == 2 { heavy_t } else { light_t };
                    let y_s = ym.saturating_sub(t / 2).max(rect.y0);
                    let y_e = (y_s + t).min(rect.y1);
                    for px in x_start..x_end {
                        if dashed && ((px - rect.x0) % 4 == 3) {
                            continue;
                        }
                        for py in y_s..y_e {
                            plot_pixel(px, py);
                        }
                    }
                }
            };

            draw_h(rect.x0, xm + 1, left);
            draw_h(xm, rect.x1, right);
        }

        {
            let mut draw_v = |y_start: u32, y_end: u32, weight: u8| {
                if weight == 0 {
                    return;
                }
                if weight == 3 {
                    let x_left = xm.saturating_sub(sep).max(rect.x0);
                    let x_right = (xm + sep).min(rect.x1.saturating_sub(1));
                    for py in y_start..y_end {
                        for dx in 0..light_t {
                            if x_left + dx < rect.x1 {
                                plot_pixel(x_left + dx, py);
                            }
                            if x_right + dx < rect.x1 {
                                plot_pixel(x_right + dx, py);
                            }
                        }
                    }
                } else {
                    let t = if weight == 2 { heavy_t } else { light_t };
                    let x_s = xm.saturating_sub(t / 2).max(rect.x0);
                    let x_e = (x_s + t).min(rect.x1);
                    for py in y_start..y_end {
                        if dashed && ((py - rect.y0) % 4 == 3) {
                            continue;
                        }
                        for px in x_s..x_e {
                            plot_pixel(px, py);
                        }
                    }
                }
            };

            draw_v(rect.y0, ym + 1, up);
            draw_v(ym, rect.y1, down);
        }
        return true;
    }

    false
}

/// Maps Unicode Fullwidth ASCII (`U+FF01..=U+FF5E`) and Ideographic Space
/// (`U+3000`) to their narrow ASCII equivalents when a font lacks native
/// fullwidth glyph outlines.
#[inline]
fn fullwidth_to_ascii(ch: char) -> Option<char> {
    match ch {
        '\u{3000}' => Some(' '),
        '\u{FF01}'..='\u{FF5E}' => char::from_u32(ch as u32 - 0xFEE0),
        _ => None,
    }
}

/// Returns an 8x16 bitmap array (`[u8; 16]`, MSB on the left) for a character.
pub fn get_glyph_8x16(ch: char) -> [u8; 16] {
    let ch = fullwidth_to_ascii(ch).unwrap_or(ch);
    match ch {
        ' ' => [0x00; 16],
        '!' => [
            0x00, 0x00, 0x18, 0x3C, 0x3C, 0x3C, 0x18, 0x18, 0x18, 0x00, 0x18, 0x18, 0x00, 0x00,
            0x00, 0x00,
        ],
        '"' => [
            0x00, 0x66, 0x66, 0x66, 0x24, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00,
        ],
        '#' => [
            0x00, 0x00, 0x00, 0x6C, 0x6C, 0xFE, 0x6C, 0x6C, 0x6C, 0xFE, 0x6C, 0x6C, 0x00, 0x00,
            0x00, 0x00,
        ],
        '$' => [
            0x18, 0x18, 0x7C, 0xC6, 0xC2, 0xC0, 0x7C, 0x06, 0x06, 0x86, 0xC6, 0x7C, 0x18, 0x18,
            0x00, 0x00,
        ],
        '%' => [
            0x00, 0x00, 0x00, 0x00, 0xC2, 0xC6, 0x0C, 0x18, 0x30, 0x60, 0xC6, 0x86, 0x00, 0x00,
            0x00, 0x00,
        ],
        '&' => [
            0x00, 0x00, 0x38, 0x6C, 0x6C, 0x38, 0x76, 0xDC, 0xCC, 0xCC, 0xCC, 0x76, 0x00, 0x00,
            0x00, 0x00,
        ],
        '\'' => [
            0x00, 0x30, 0x30, 0x30, 0x60, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00,
        ],
        '(' => [
            0x00, 0x00, 0x0C, 0x18, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x18, 0x0C, 0x00, 0x00,
            0x00, 0x00,
        ],
        ')' => [
            0x00, 0x00, 0x30, 0x18, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x18, 0x30, 0x00, 0x00,
            0x00, 0x00,
        ],
        '*' => [
            0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x3C, 0xFF, 0x3C, 0x66, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00,
        ],
        '+' => [
            0x00, 0x00, 0x00, 0x00, 0x00, 0x18, 0x18, 0x7E, 0x18, 0x18, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00,
        ],
        ',' => [
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x18, 0x18, 0x18, 0x30, 0x00,
            0x00, 0x00,
        ],
        '-' => [
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xFE, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00,
        ],
        '.' => [
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x18, 0x18, 0x00, 0x00,
            0x00, 0x00,
        ],
        '/' => [
            0x00, 0x00, 0x00, 0x00, 0x02, 0x06, 0x0C, 0x18, 0x30, 0x60, 0xC0, 0x80, 0x00, 0x00,
            0x00, 0x00,
        ],
        '0' => [
            0x00, 0x00, 0x7C, 0xC6, 0xCE, 0xDE, 0xF6, 0xE6, 0xC6, 0xC6, 0xC6, 0x7C, 0x00, 0x00,
            0x00, 0x00,
        ],
        '1' => [
            0x00, 0x00, 0x18, 0x38, 0x78, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x7E, 0x00, 0x00,
            0x00, 0x00,
        ],
        '2' => [
            0x00, 0x00, 0x7C, 0xC6, 0x06, 0x0C, 0x18, 0x30, 0x60, 0xC0, 0xC6, 0xFE, 0x00, 0x00,
            0x00, 0x00,
        ],
        '3' => [
            0x00, 0x00, 0x7C, 0xC6, 0x06, 0x06, 0x3C, 0x06, 0x06, 0x06, 0xC6, 0x7C, 0x00, 0x00,
            0x00, 0x00,
        ],
        '4' => [
            0x00, 0x00, 0x0C, 0x1C, 0x3C, 0x6C, 0xCC, 0xFE, 0x0C, 0x0C, 0x0C, 0x1E, 0x00, 0x00,
            0x00, 0x00,
        ],
        '5' => [
            0x00, 0x00, 0xFE, 0xC0, 0xC0, 0xC0, 0xFC, 0x06, 0x06, 0x06, 0xC6, 0x7C, 0x00, 0x00,
            0x00, 0x00,
        ],
        '6' => [
            0x00, 0x00, 0x38, 0x60, 0xC0, 0xC0, 0xFC, 0xC6, 0xC6, 0xC6, 0xC6, 0x7C, 0x00, 0x00,
            0x00, 0x00,
        ],
        '7' => [
            0x00, 0x00, 0xFE, 0xC6, 0x06, 0x06, 0x0C, 0x18, 0x30, 0x30, 0x30, 0x30, 0x00, 0x00,
            0x00, 0x00,
        ],
        '8' => [
            0x00, 0x00, 0x7C, 0xC6, 0xC6, 0xC6, 0x7C, 0xC6, 0xC6, 0xC6, 0xC6, 0x7C, 0x00, 0x00,
            0x00, 0x00,
        ],
        '9' => [
            0x00, 0x00, 0x7C, 0xC6, 0xC6, 0xC6, 0x7E, 0x06, 0x06, 0x06, 0x0C, 0x78, 0x00, 0x00,
            0x00, 0x00,
        ],
        ':' => [
            0x00, 0x00, 0x00, 0x00, 0x18, 0x18, 0x00, 0x00, 0x00, 0x18, 0x18, 0x00, 0x00, 0x00,
            0x00, 0x00,
        ],
        ';' => [
            0x00, 0x00, 0x00, 0x00, 0x18, 0x18, 0x00, 0x00, 0x00, 0x18, 0x18, 0x30, 0x00, 0x00,
            0x00, 0x00,
        ],
        '<' => [
            0x00, 0x00, 0x00, 0x06, 0x0C, 0x18, 0x30, 0x60, 0x30, 0x18, 0x0C, 0x06, 0x00, 0x00,
            0x00, 0x00,
        ],
        '=' => [
            0x00, 0x00, 0x00, 0x00, 0x00, 0x7E, 0x00, 0x00, 0x7E, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00,
        ],
        '>' => [
            0x00, 0x00, 0x00, 0x60, 0x30, 0x18, 0x0C, 0x06, 0x0C, 0x18, 0x30, 0x60, 0x00, 0x00,
            0x00, 0x00,
        ],
        '?' => [
            0x00, 0x00, 0x7C, 0xC6, 0xC6, 0x0C, 0x18, 0x18, 0x18, 0x00, 0x18, 0x18, 0x00, 0x00,
            0x00, 0x00,
        ],
        '@' => [
            0x00, 0x00, 0x7C, 0xC6, 0xC6, 0xDE, 0xDE, 0xDE, 0xDC, 0xC0, 0xC6, 0x7C, 0x00, 0x00,
            0x00, 0x00,
        ],
        'A' => [
            0x00, 0x00, 0x10, 0x38, 0x6C, 0xC6, 0xC6, 0xFE, 0xC6, 0xC6, 0xC6, 0xC6, 0x00, 0x00,
            0x00, 0x00,
        ],
        'B' => [
            0x00, 0x00, 0xFC, 0x66, 0x66, 0x66, 0x7C, 0x66, 0x66, 0x66, 0x66, 0xFC, 0x00, 0x00,
            0x00, 0x00,
        ],
        'C' => [
            0x00, 0x00, 0x3C, 0x66, 0xC2, 0xC0, 0xC0, 0xC0, 0xC0, 0xC2, 0x66, 0x3C, 0x00, 0x00,
            0x00, 0x00,
        ],
        'D' => [
            0x00, 0x00, 0xF8, 0x6C, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x6C, 0xF8, 0x00, 0x00,
            0x00, 0x00,
        ],
        'E' => [
            0x00, 0x00, 0xFE, 0x66, 0x62, 0x68, 0x78, 0x68, 0x60, 0x62, 0x66, 0xFE, 0x00, 0x00,
            0x00, 0x00,
        ],
        'F' => [
            0x00, 0x00, 0xFE, 0x66, 0x62, 0x68, 0x78, 0x68, 0x60, 0x60, 0x60, 0xF0, 0x00, 0x00,
            0x00, 0x00,
        ],
        'G' => [
            0x00, 0x00, 0x3C, 0x66, 0xC2, 0xC0, 0xC0, 0xDE, 0xC6, 0xC6, 0x66, 0x3A, 0x00, 0x00,
            0x00, 0x00,
        ],
        'H' => [
            0x00, 0x00, 0xC6, 0xC6, 0xC6, 0xC6, 0xFE, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0x00, 0x00,
            0x00, 0x00,
        ],
        'I' => [
            0x00, 0x00, 0x3C, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x3C, 0x00, 0x00,
            0x00, 0x00,
        ],
        'J' => [
            0x00, 0x00, 0x1E, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0xCC, 0xCC, 0xCC, 0x78, 0x00, 0x00,
            0x00, 0x00,
        ],
        'K' => [
            0x00, 0x00, 0xE6, 0x66, 0x6C, 0x6C, 0x78, 0x78, 0x6C, 0x66, 0x66, 0xE6, 0x00, 0x00,
            0x00, 0x00,
        ],
        'L' => [
            0x00, 0x00, 0xF0, 0x60, 0x60, 0x60, 0x60, 0x60, 0x60, 0x62, 0x66, 0xFE, 0x00, 0x00,
            0x00, 0x00,
        ],
        'M' => [
            0x00, 0x00, 0xC6, 0xEE, 0xFE, 0xFE, 0xD6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0x00, 0x00,
            0x00, 0x00,
        ],
        'N' => [
            0x00, 0x00, 0xC6, 0xE6, 0xF6, 0xFE, 0xDE, 0xCE, 0xC6, 0xC6, 0xC6, 0xC6, 0x00, 0x00,
            0x00, 0x00,
        ],
        'O' => [
            0x00, 0x00, 0x7C, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0x7C, 0x00, 0x00,
            0x00, 0x00,
        ],
        'P' => [
            0x00, 0x00, 0xFC, 0x66, 0x66, 0x66, 0x7C, 0x60, 0x60, 0x60, 0x60, 0xF0, 0x00, 0x00,
            0x00, 0x00,
        ],
        'Q' => [
            0x00, 0x00, 0x7C, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xD6, 0xDE, 0x7C, 0x0C, 0x0E,
            0x00, 0x00,
        ],
        'R' => [
            0x00, 0x00, 0xFC, 0x66, 0x66, 0x66, 0x7C, 0x6C, 0x66, 0x66, 0x66, 0xE6, 0x00, 0x00,
            0x00, 0x00,
        ],
        'S' => [
            0x00, 0x00, 0x7C, 0xC6, 0xC6, 0x60, 0x38, 0x0C, 0x06, 0xC6, 0xC6, 0x7C, 0x00, 0x00,
            0x00, 0x00,
        ],
        'T' => [
            0x00, 0x00, 0x7E, 0x7E, 0x5A, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x3C, 0x00, 0x00,
            0x00, 0x00,
        ],
        'U' => [
            0x00, 0x00, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0x7C, 0x00, 0x00,
            0x00, 0x00,
        ],
        'V' => [
            0x00, 0x00, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0x6C, 0x38, 0x10, 0x00, 0x00,
            0x00, 0x00,
        ],
        'W' => [
            0x00, 0x00, 0xC6, 0xC6, 0xC6, 0xC6, 0xD6, 0xD6, 0xFE, 0xEE, 0xC6, 0xC6, 0x00, 0x00,
            0x00, 0x00,
        ],
        'X' => [
            0x00, 0x00, 0xC6, 0xC6, 0x6C, 0x7C, 0x38, 0x38, 0x7C, 0x6C, 0xC6, 0xC6, 0x00, 0x00,
            0x00, 0x00,
        ],
        'Y' => [
            0x00, 0x00, 0x66, 0x66, 0x66, 0x66, 0x3C, 0x18, 0x18, 0x18, 0x18, 0x3C, 0x00, 0x00,
            0x00, 0x00,
        ],
        'Z' => [
            0x00, 0x00, 0xFE, 0xC6, 0x86, 0x0C, 0x18, 0x30, 0x60, 0xC2, 0xC6, 0xFE, 0x00, 0x00,
            0x00, 0x00,
        ],
        '[' => [
            0x00, 0x00, 0x3C, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x3C, 0x00, 0x00,
            0x00, 0x00,
        ],
        '\\' => [
            0x00, 0x00, 0x00, 0x80, 0xC0, 0xE0, 0x70, 0x38, 0x1C, 0x0E, 0x06, 0x02, 0x00, 0x00,
            0x00, 0x00,
        ],
        ']' => [
            0x00, 0x00, 0x3C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x3C, 0x00, 0x00,
            0x00, 0x00,
        ],
        '^' => [
            0x10, 0x38, 0x6C, 0xC6, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00,
        ],
        '_' => [
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xFF,
            0x00, 0x00,
        ],
        '`' => [
            0x30, 0x30, 0x18, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00,
        ],
        'a' => [
            0x00, 0x00, 0x00, 0x00, 0x00, 0x78, 0x0C, 0x7C, 0xCC, 0xCC, 0xCC, 0x76, 0x00, 0x00,
            0x00, 0x00,
        ],
        'b' => [
            0x00, 0x00, 0xE0, 0x60, 0x60, 0x78, 0x6C, 0x66, 0x66, 0x66, 0x66, 0x7C, 0x00, 0x00,
            0x00, 0x00,
        ],
        'c' => [
            0x00, 0x00, 0x00, 0x00, 0x00, 0x7C, 0xC6, 0xC0, 0xC0, 0xC0, 0xC6, 0x7C, 0x00, 0x00,
            0x00, 0x00,
        ],
        'd' => [
            0x00, 0x00, 0x1C, 0x0C, 0x0C, 0x3C, 0x6C, 0xCC, 0xCC, 0xCC, 0xCC, 0x76, 0x00, 0x00,
            0x00, 0x00,
        ],
        'e' => [
            0x00, 0x00, 0x00, 0x00, 0x00, 0x7C, 0xC6, 0xFE, 0xC0, 0xC0, 0xC6, 0x7C, 0x00, 0x00,
            0x00, 0x00,
        ],
        'f' => [
            0x00, 0x00, 0x38, 0x6C, 0x64, 0x60, 0xF0, 0x60, 0x60, 0x60, 0x60, 0xF0, 0x00, 0x00,
            0x00, 0x00,
        ],
        'g' => [
            0x00, 0x00, 0x00, 0x00, 0x00, 0x76, 0xCC, 0xCC, 0xCC, 0xCC, 0x7C, 0x0C, 0xCC, 0x78,
            0x00, 0x00,
        ],
        'h' => [
            0x00, 0x00, 0xE0, 0x60, 0x60, 0x6C, 0x76, 0x66, 0x66, 0x66, 0x66, 0xE6, 0x00, 0x00,
            0x00, 0x00,
        ],
        'i' => [
            0x00, 0x00, 0x18, 0x18, 0x00, 0x38, 0x18, 0x18, 0x18, 0x18, 0x18, 0x3C, 0x00, 0x00,
            0x00, 0x00,
        ],
        'j' => [
            0x00, 0x00, 0x06, 0x06, 0x00, 0x0E, 0x06, 0x06, 0x06, 0x06, 0x06, 0x66, 0x66, 0x3C,
            0x00, 0x00,
        ],
        'k' => [
            0x00, 0x00, 0xE0, 0x60, 0x60, 0x66, 0x6C, 0x78, 0x78, 0x6C, 0x66, 0xE6, 0x00, 0x00,
            0x00, 0x00,
        ],
        'l' => [
            0x00, 0x00, 0x38, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x3C, 0x00, 0x00,
            0x00, 0x00,
        ],
        'm' => [
            0x00, 0x00, 0x00, 0x00, 0x00, 0xEC, 0xFE, 0xD6, 0xD6, 0xD6, 0xD6, 0xC6, 0x00, 0x00,
            0x00, 0x00,
        ],
        'n' => [
            0x00, 0x00, 0x00, 0x00, 0x00, 0xDC, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x00, 0x00,
            0x00, 0x00,
        ],
        'o' => [
            0x00, 0x00, 0x00, 0x00, 0x00, 0x7C, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0x7C, 0x00, 0x00,
            0x00, 0x00,
        ],
        'p' => [
            0x00, 0x00, 0x00, 0x00, 0x00, 0xDC, 0x66, 0x66, 0x66, 0x66, 0x7C, 0x60, 0x60, 0xF0,
            0x00, 0x00,
        ],
        'q' => [
            0x00, 0x00, 0x00, 0x00, 0x00, 0x76, 0xCC, 0xCC, 0xCC, 0xCC, 0x7C, 0x0C, 0x0C, 0x1E,
            0x00, 0x00,
        ],
        'r' => [
            0x00, 0x00, 0x00, 0x00, 0x00, 0xDC, 0x76, 0x66, 0x60, 0x60, 0x60, 0xF0, 0x00, 0x00,
            0x00, 0x00,
        ],
        's' => [
            0x00, 0x00, 0x00, 0x00, 0x00, 0x7C, 0xC6, 0x60, 0x38, 0x0C, 0xC6, 0x7C, 0x00, 0x00,
            0x00, 0x00,
        ],
        't' => [
            0x00, 0x00, 0x10, 0x30, 0x30, 0xFC, 0x30, 0x30, 0x30, 0x30, 0x36, 0x1C, 0x00, 0x00,
            0x00, 0x00,
        ],
        'u' => [
            0x00, 0x00, 0x00, 0x00, 0x00, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0x76, 0x00, 0x00,
            0x00, 0x00,
        ],
        'v' => [
            0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x66, 0x66, 0x66, 0x66, 0x3C, 0x18, 0x00, 0x00,
            0x00, 0x00,
        ],
        'w' => [
            0x00, 0x00, 0x00, 0x00, 0x00, 0xC6, 0xC6, 0xD6, 0xD6, 0xD6, 0xFE, 0x6C, 0x00, 0x00,
            0x00, 0x00,
        ],
        'x' => [
            0x00, 0x00, 0x00, 0x00, 0x00, 0xC6, 0x6C, 0x38, 0x38, 0x38, 0x6C, 0xC6, 0x00, 0x00,
            0x00, 0x00,
        ],
        'y' => [
            0x00, 0x00, 0x00, 0x00, 0x00, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0x7E, 0x06, 0x0C, 0xF8,
            0x00, 0x00,
        ],
        'z' => [
            0x00, 0x00, 0x00, 0x00, 0x00, 0xFE, 0xCC, 0x18, 0x30, 0x60, 0xC6, 0xFE, 0x00, 0x00,
            0x00, 0x00,
        ],
        '{' => [
            0x00, 0x00, 0x0E, 0x18, 0x18, 0x18, 0x70, 0x18, 0x18, 0x18, 0x18, 0x0E, 0x00, 0x00,
            0x00, 0x00,
        ],
        '|' => [
            0x00, 0x00, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x00, 0x00,
            0x00, 0x00,
        ],
        '}' => [
            0x00, 0x00, 0x70, 0x18, 0x18, 0x18, 0x0E, 0x18, 0x18, 0x18, 0x18, 0x70, 0x00, 0x00,
            0x00, 0x00,
        ],
        '~' => [
            0x00, 0x00, 0x76, 0xDC, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00,
        ],
        // Common UI symbols and arrows
        '►' | '▸' | '▶' => [
            0x00, 0x00, 0x00, 0x40, 0x60, 0x70, 0x78, 0x7C, 0x78, 0x70, 0x60, 0x40, 0x00, 0x00,
            0x00, 0x00,
        ],
        '◄' | '◂' | '◀' => [
            0x00, 0x00, 0x00, 0x04, 0x0C, 0x1C, 0x3C, 0x7C, 0x3C, 0x1C, 0x0C, 0x04, 0x00, 0x00,
            0x00, 0x00,
        ],
        '▲' | '▴' => [
            0x00, 0x00, 0x00, 0x00, 0x18, 0x3C, 0x7E, 0xFF, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00,
        ],
        '▼' | '▾' => [
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xFF, 0x7E, 0x3C, 0x18, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00,
        ],
        '•' | '·' | '∙' => [
            0x00, 0x00, 0x00, 0x00, 0x00, 0x18, 0x3C, 0x3C, 0x18, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00,
        ],
        '…' => [
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xDB, 0xDB, 0x00, 0x00,
            0x00, 0x00,
        ],
        '✕' | '✖' | '×' => [
            0x00, 0x00, 0x00, 0xC3, 0x66, 0x3C, 0x18, 0x18, 0x3C, 0x66, 0xC3, 0x00, 0x00, 0x00,
            0x00, 0x00,
        ],
        '✓' | '✔' => [
            0x00, 0x00, 0x00, 0x01, 0x03, 0x06, 0x8C, 0xD8, 0x70, 0x20, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00,
        ],
        '⚙' => [
            0x00, 0x00, 0x18, 0x5A, 0x3C, 0x66, 0xC3, 0xC3, 0x66, 0x3C, 0x5A, 0x18, 0x00, 0x00,
            0x00, 0x00,
        ],
        'ℹ' => [
            0x00, 0x3C, 0x42, 0x99, 0x81, 0x99, 0x99, 0x99, 0x42, 0x3C, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00,
        ],
        '«' => [
            0x00, 0x00, 0x00, 0x00, 0x33, 0x66, 0xCC, 0x66, 0x33, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00,
        ],
        '»' => [
            0x00, 0x00, 0x00, 0x00, 0xCC, 0x66, 0x33, 0x66, 0xCC, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00,
        ],
        '★' | '☆' | '✦' => [
            0x00, 0x00, 0x18, 0x18, 0xFF, 0x7E, 0x3C, 0x66, 0xC3, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00,
        ],
        _ => [
            // Fallback stylized diamond icon for unmapped Nerd Font / emoji codepoints
            0x00, 0x00, 0x00, 0x18, 0x3C, 0x7E, 0xFF, 0x7E, 0x3C, 0x18, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00,
        ],
    }
}

/// Rasterizes an 8x16 glyph bitmap scaled into `rect` via `plot_pixel(px, py)`.
pub fn draw_bitmap_glyph<F>(
    ch: char,
    rect: CellPixelRect,
    bold: bool,
    underlined: bool,
    mut plot_pixel: F,
) where
    F: FnMut(u32, u32),
{
    let cw = rect.x1.saturating_sub(rect.x0);
    let ch_px = rect.y1.saturating_sub(rect.y0);
    if cw == 0 || ch_px == 0 {
        return;
    }

    let glyph = get_glyph_8x16(ch);
    for dy in 0..ch_px {
        let fy = ((dy * 16) / ch_px).min(15) as usize;
        let row_bits = glyph[fy];
        let is_underline_row = underlined && fy == 14;
        if row_bits == 0 && !is_underline_row {
            continue;
        }
        for dx in 0..cw {
            let fx = ((dx * 8) / cw).min(7);
            let mut on = is_underline_row || ((row_bits >> (7 - fx)) & 1 != 0);
            if !on && bold && fx > 0 {
                on = (row_bits >> (8 - fx)) & 1 != 0;
            }
            if on {
                plot_pixel(rect.x0 + dx, rect.y0 + dy);
            }
        }
    }
}

/// Cached 8-bit grayscale alpha coverage bitmap for a rasterized TrueType glyph.
#[derive(Debug, Clone)]
pub struct RasterizedTtfGlyph {
    /// Rasterized bitmap width in pixels.
    pub width: usize,
    /// Rasterized bitmap height in pixels.
    pub height: usize,
    /// Horizontal bearing offset from cell origin.
    pub xmin: i32,
    /// Vertical bearing offset from baseline (positive = upward).
    pub ymin: i32,
    /// 8-bit alpha coverage (`0` = transparent, `255` = opaque).
    pub bitmap: Vec<u8>,
}

/// Pure-Rust TrueType/OpenType rasterizer and glyph cache for `/dev/fb0`.
///
/// Uses [`fontdue`] to parse `.ttf`/`.otf` fonts (including Nerd Fonts with
/// Supplementary Private Use Area glyphs), automatically loads sibling
/// Bold / Italic / BoldItalic faces when present, and maintains an ordered
/// fallback chain (e.g. bundled `JuliaMono` or system `DejaVuSans` /
/// `NotoSansMath`) for extended Unicode font blocks.
pub struct FbTtfFont {
    font: fontdue::Font,
    bold_font: Option<fontdue::Font>,
    italic_font: Option<fontdue::Font>,
    bold_italic_font: Option<fontdue::Font>,
    fallbacks: Vec<fontdue::Font>,
    has_nerd_glyphs: bool,
    cache: HashMap<(u8, char, u16), Option<RasterizedTtfGlyph>>,
}

/// Maximum number of cached `(char, px_height)` entries kept in RAM.
const MAX_TTF_CACHE_ENTRIES: usize = 4096;

/// Returns `true` if `ch` is in a Unicode Private Use Area typically used by
/// Nerd Font / Powerline icon glyphs.
#[inline]
fn is_nerd_pua(ch: char) -> bool {
    let cp = ch as u32;
    (0xE000..=0xF8FF).contains(&cp) || (0xF0000..=0xFFFFD).contains(&cp)
}

/// Scores a font filename for Nerd Font framebuffer suitability (higher is better).
/// Returns `0` for non-Nerd fonts or non-TTF/OTF files.
fn score_nerd_font_path(path: &Path) -> u32 {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if ext != "ttf" && ext != "otf" {
        return 0;
    }
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if !name.contains("nerd") {
        return 0;
    }
    let mut score: u32 = 10;
    if name.contains("nerdfontmono")
        || name.contains("nerd-font-mono")
        || name.contains("nerd_font_mono")
    {
        score += 50;
    } else if name.contains("mono") && !name.contains("propo") {
        score += 35;
    } else if name.contains("propo") {
        score = score.saturating_sub(5);
    }
    if name.contains("regular") {
        score += 30;
    } else if name.contains("medium") || name.contains("book") {
        score += 15;
    }
    if name.contains("italic") || name.contains("oblique") {
        score = score.saturating_sub(25);
    }
    if name.contains("bold")
        || name.contains("heavy")
        || name.contains("black")
        || name.contains("light")
        || name.contains("thin")
    {
        score = score.saturating_sub(15);
    }
    if name.contains("symbols") {
        // Symbols-only Nerd Fonts lack ASCII text glyphs; keep as fallback behind full Mono fonts.
        score = score.saturating_sub(20);
    }
    score.max(1)
}

/// Recursively collects candidate Nerd Font paths under `dir` up to `max_depth`.
fn collect_nerd_font_candidates(dir: &Path, max_depth: usize, out: &mut Vec<(u32, PathBuf)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_dir() {
            if max_depth > 0 {
                collect_nerd_font_candidates(&path, max_depth - 1, out);
            }
        } else if ft.is_file() || ft.is_symlink() {
            let score = score_nerd_font_path(&path);
            if score > 0 {
                out.push((score, path));
            }
        }
    }
}

/// Returns bundled and BashMenu-managed font directories (`~/.config/bashmenu/fonts`,
/// `BASHMENU_DEFAULTS_DIR/fonts`, `/usr/share/bashmenu/defaults/fonts`, and `./defaults/fonts`).
pub fn bashmenu_font_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(xdg_cfg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg_cfg.trim().is_empty() {
            dirs.push(PathBuf::from(xdg_cfg).join("bashmenu/fonts"));
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        if !home.trim().is_empty() {
            let cfg_fonts = PathBuf::from(home).join(".config/bashmenu/fonts");
            if !dirs.contains(&cfg_fonts) {
                dirs.push(cfg_fonts);
            }
        }
    }
    if let Ok(defaults_dir) = std::env::var("BASHMENU_DEFAULTS_DIR") {
        if !defaults_dir.trim().is_empty() {
            dirs.push(PathBuf::from(defaults_dir).join("fonts"));
        }
    }
    dirs.push(PathBuf::from("/usr/share/bashmenu/defaults/fonts"));
    dirs.push(PathBuf::from("defaults/fonts"));
    dirs
}

/// Returns standard user, system, and BashMenu-bundled font search directories.
fn all_font_search_dirs() -> Vec<PathBuf> {
    let mut search_dirs: Vec<PathBuf> = Vec::new();
    if let Ok(xdg_data) = std::env::var("XDG_DATA_HOME") {
        if !xdg_data.trim().is_empty() {
            search_dirs.push(PathBuf::from(xdg_data).join("fonts"));
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        if !home.trim().is_empty() {
            let h = PathBuf::from(home);
            let local_fonts = h.join(".local/share/fonts");
            if !search_dirs.contains(&local_fonts) {
                search_dirs.push(local_fonts);
            }
            search_dirs.push(h.join(".fonts"));
        }
    }
    for dir in bashmenu_font_dirs() {
        if !search_dirs.contains(&dir) {
            search_dirs.push(dir);
        }
    }
    search_dirs.push(PathBuf::from("/usr/local/share/fonts"));
    search_dirs.push(PathBuf::from("/usr/share/fonts"));
    search_dirs
}

/// Recursively collects all `.ttf`/`.otf` font files under `dir` up to `max_depth`.
fn collect_all_font_files(dir: &Path, max_depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_dir() {
            if max_depth > 0 {
                collect_all_font_files(&path, max_depth - 1, out);
            }
        } else if ft.is_file() || ft.is_symlink() {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if ext == "ttf" || ext == "otf" {
                out.push(path);
            }
        }
    }
}

/// Scores a font filename for Unicode/Math fallback suitability (higher is better).
fn score_unicode_fallback_path(path: &Path) -> u32 {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if name.contains("bold") || name.contains("italic") || name.contains("oblique") {
        return 0;
    }
    if name == "juliamono-regular.ttf" || name == "juliamono-regular.otf" {
        100
    } else if name == "babelstonepseudographica.ttf" || name == "babelstonepseudographica.otf" {
        96
    } else if name == "fairfaxhd.ttf" || name == "fairfaxhd.otf" {
        94
    } else if name.contains("notosansmath") {
        90
    } else if name.contains("stixtwomath") {
        85
    } else if name == "dejavusans.ttf" {
        80
    } else if name.contains("freeserif") || name.contains("freesans") {
        70
    } else if name.contains("notosanssymbols") {
        65
    } else if name.starts_with("symbolsnerdfontmono") {
        60
    } else {
        0
    }
}

/// Discovers sibling Bold / Italic / BoldItalic `.ttf`/`.otf` faces in the same
/// directory as `regular_path`.
fn discover_sibling_variants(
    regular_path: &Path,
) -> (
    Option<fontdue::Font>,
    Option<fontdue::Font>,
    Option<fontdue::Font>,
) {
    let Some(dir) = regular_path.parent() else {
        return (None, None, None);
    };
    let Some(stem) = regular_path.file_stem().and_then(|s| s.to_str()) else {
        return (None, None, None);
    };
    let Some(ext) = regular_path.extension().and_then(|e| e.to_str()) else {
        return (None, None, None);
    };

    let base = stem
        .strip_suffix("-Regular")
        .or_else(|| stem.strip_suffix("-regular"))
        .or_else(|| stem.strip_suffix("_Regular"))
        .unwrap_or(stem);

    let try_load = |suffixes: &[&str]| -> Option<fontdue::Font> {
        for suffix in suffixes {
            let candidate = dir.join(format!("{base}{suffix}.{ext}"));
            if candidate != regular_path && candidate.is_file() {
                if let Ok(bytes) = std::fs::read(&candidate) {
                    if let Ok(f) =
                        fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default())
                    {
                        return Some(f);
                    }
                }
            }
        }
        None
    };

    let bold = try_load(&["-Bold", "_Bold", "Bold"]);
    let italic = try_load(&["-Italic", "-RegularItalic", "-Oblique", "_Italic", "Italic"]);
    let bold_italic = try_load(&["-BoldItalic", "-BoldOblique", "_BoldItalic", "BoldItalic"]);
    (bold, italic, bold_italic)
}

/// Returns candidate Nerd Font `.ttf`/`.otf` files discovered in standard user,
/// system, and BashMenu-bundled font directories, ordered by suitability score
/// (Mono Regular first) and then path.
pub fn list_installed_nerd_fonts() -> Vec<PathBuf> {
    let search_dirs = all_font_search_dirs();

    let mut candidates: Vec<(u32, PathBuf)> = Vec::new();
    for dir in &search_dirs {
        if dir.is_dir() {
            collect_nerd_font_candidates(dir, 4, &mut candidates);
        }
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    candidates.into_iter().map(|(_, p)| p).collect()
}

/// Probes whether a [`fontdue::Font`] contains canonical Nerd Font PUA glyphs.
fn font_has_nerd_glyphs(font: &fontdue::Font) -> bool {
    const PROBE_GLYPHS: [char; 5] = ['\u{f105}', '\u{f031}', '\u{e0b0}', '\u{f015}', '\u{ea77}'];
    PROBE_GLYPHS
        .iter()
        .any(|&ch| font.lookup_glyph_index(ch) != 0)
}

impl FbTtfFont {
    /// Parses a TrueType/OpenType font from raw bytes.
    pub fn from_bytes(data: &[u8]) -> Option<Self> {
        let font = fontdue::Font::from_bytes(data, fontdue::FontSettings::default()).ok()?;
        let has_nerd_glyphs = font_has_nerd_glyphs(&font);
        Some(Self {
            font,
            bold_font: None,
            italic_font: None,
            bold_italic_font: None,
            fallbacks: Vec::new(),
            has_nerd_glyphs,
            cache: HashMap::new(),
        })
    }

    /// Loads a TrueType/OpenType font file from disk, along with any sibling
    /// Bold / Italic / BoldItalic faces in the same directory.
    pub fn from_file(path: &Path) -> Option<Self> {
        let data = std::fs::read(path).ok()?;
        let mut loaded = Self::from_bytes(&data)?;
        let (bold, italic, bold_italic) = discover_sibling_variants(path);
        loaded.bold_font = bold;
        loaded.italic_font = italic;
        loaded.bold_italic_font = bold_italic;
        Some(loaded)
    }

    /// Attaches up to 4 auto-discovered Unicode/Math/Legacy (and Nerd icon, if
    /// missing from the primary) fallback fonts from bundled and system directories.
    fn attach_unicode_fallbacks(&mut self, primary_path: Option<&Path>) {
        let primary_canon = primary_path.and_then(|p| std::fs::canonicalize(p).ok());
        let mut seen_names: Vec<String> = Vec::new();
        if let Some(fname) = primary_path
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .map(|s| s.to_ascii_lowercase())
        {
            seen_names.push(fname);
        }

        let mut all_files = Vec::new();
        for dir in all_font_search_dirs() {
            if dir.is_dir() {
                collect_all_font_files(&dir, 4, &mut all_files);
            }
        }
        let is_primary = |p: &Path| -> bool {
            if primary_path.is_some_and(|pp| pp == p) {
                return true;
            }
            if let Some(ref pc) = primary_canon {
                if std::fs::canonicalize(p).ok().as_ref() == Some(pc) {
                    return true;
                }
            }
            false
        };
        let mut scored: Vec<(u32, PathBuf)> = all_files
            .into_iter()
            .filter(|p| !is_primary(p))
            .filter_map(|p| {
                let s = score_unicode_fallback_path(&p);
                (s > 0).then_some((s, p))
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));

        for (_, path) in scored {
            if self.fallbacks.len() >= 4 {
                break;
            }
            let fname = path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if seen_names.contains(&fname) {
                continue;
            }
            if let Ok(bytes) = std::fs::read(&path) {
                if let Ok(fb) = fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default()) {
                    if font_has_nerd_glyphs(&fb) {
                        self.has_nerd_glyphs = true;
                    }
                    self.fallbacks.push(fb);
                    seen_names.push(fname);
                }
            }
        }

        // If the primary font lacks Nerd Font PUA icons (e.g. user selected JuliaMono),
        // append the best installed/bundled Nerd Font as a final fallback.
        if !self.has_nerd_glyphs {
            for nf_path in list_installed_nerd_fonts().into_iter().take(4) {
                if is_primary(&nf_path) {
                    continue;
                }
                if let Ok(bytes) = std::fs::read(&nf_path) {
                    if let Ok(fb) =
                        fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default())
                    {
                        if font_has_nerd_glyphs(&fb) {
                            self.has_nerd_glyphs = true;
                            self.fallbacks.push(fb);
                            break;
                        }
                    }
                }
            }
        }
    }

    /// Discovers and loads an installed or bundled Nerd Font `.ttf`/`.otf` from
    /// standard user/system/BashMenu font directories (or `BASHMENU_FB_FONT`).
    pub fn discover_system_nerd_font() -> Option<Self> {
        if let Ok(explicit) = std::env::var("BASHMENU_FB_FONT") {
            let trimmed = explicit.trim();
            if !trimmed.is_empty() {
                let p = Path::new(trimmed);
                if let Some(mut f) = Self::from_file(p) {
                    f.attach_unicode_fallbacks(Some(p));
                    return Some(f);
                }
            }
        }

        for path in list_installed_nerd_fonts().into_iter().take(16) {
            let Ok(data) = std::fs::read(&path) else {
                continue;
            };
            let Some(mut loaded) = Self::from_bytes(&data) else {
                continue;
            };
            if loaded.has_nerd_glyphs {
                let (bold, italic, bold_italic) = discover_sibling_variants(&path);
                loaded.bold_font = bold;
                loaded.italic_font = italic;
                loaded.bold_italic_font = bold_italic;
                loaded.attach_unicode_fallbacks(Some(&path));
                return Some(loaded);
            }
        }
        None
    }

    /// Loads a TrueType/OpenType font according to `settings.framebuffer_font`:
    /// - `"none"` / `"false"` / `"disabled"`: disables TTF rendering (built-in 8x16 bitmap)
    /// - `None` / `""` / `"auto"`: auto-discovers the best installed/bundled Nerd Font
    /// - Path or filename / family substring: loads the matching `.ttf`/`.otf` file
    pub fn load_configured(spec: Option<&str>) -> Option<Self> {
        let trimmed = spec.map(str::trim).unwrap_or("");
        let lower = trimmed.to_ascii_lowercase();
        if matches!(lower.as_str(), "none" | "false" | "disabled" | "off") {
            return None;
        }
        if trimmed.is_empty() || lower == "auto" {
            return Self::discover_system_nerd_font();
        }

        // 1. Direct path (with leading ~/ expansion)
        let expanded = if let Some(rest) = trimmed.strip_prefix("~/") {
            std::env::var("HOME")
                .map(|h| PathBuf::from(h).join(rest))
                .unwrap_or_else(|_| PathBuf::from(trimmed))
        } else {
            PathBuf::from(trimmed)
        };
        if expanded.is_file() {
            if let Some(mut loaded) = Self::from_file(&expanded) {
                loaded.attach_unicode_fallbacks(Some(&expanded));
                return Some(loaded);
            }
        }

        // 2. Match against installed/bundled Nerd Fonts by exact filename or substring
        let installed = list_installed_nerd_fonts();
        if let Some(exact) = installed.iter().find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case(trimmed))
        }) {
            if let Some(mut loaded) = Self::from_file(exact) {
                loaded.attach_unicode_fallbacks(Some(exact));
                return Some(loaded);
            }
        }
        if let Some(substr) = installed.iter().find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.to_ascii_lowercase().contains(&lower))
        }) {
            if let Some(mut loaded) = Self::from_file(substr) {
                loaded.attach_unicode_fallbacks(Some(substr));
                return Some(loaded);
            }
        }

        // 3. Match non-Nerd fonts in BashMenu bundled/user dirs (e.g. "JuliaMono")
        let mut extra_fonts = Vec::new();
        for dir in bashmenu_font_dirs() {
            if dir.is_dir() {
                collect_all_font_files(&dir, 4, &mut extra_fonts);
            }
        }
        extra_fonts.sort_by(|a, b| {
            let a_reg = a
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.to_ascii_lowercase().contains("regular"));
            let b_reg = b
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.to_ascii_lowercase().contains("regular"));
            b_reg.cmp(&a_reg).then_with(|| a.cmp(b))
        });
        if let Some(matched) = extra_fonts.iter().find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.to_ascii_lowercase().contains(&lower))
        }) {
            if let Some(mut loaded) = Self::from_file(matched) {
                loaded.attach_unicode_fallbacks(Some(matched));
                return Some(loaded);
            }
        }

        // 4. Fallback to auto-discovery if configured font was uninstalled
        Self::discover_system_nerd_font()
    }

    /// Returns `true` if the loaded font (or any fallback) contains Nerd Font PUA glyphs.
    pub fn has_nerd_glyphs(&self) -> bool {
        self.has_nerd_glyphs
    }

    /// Returns `true` if any loaded primary or fallback face has a glyph outline for `ch`.
    #[inline]
    pub fn has_glyph(&self, ch: char) -> bool {
        self.font.lookup_glyph_index(ch) != 0
            || self
                .fallbacks
                .iter()
                .any(|fb| fb.lookup_glyph_index(ch) != 0)
    }

    /// Selects the `(font_slot, apply_faux_bold)` pair for rendering `ch`.
    ///
    /// Slot indices: `0` = regular, `1` = bold, `2` = italic, `3` = bold_italic,
    /// `4 + i` = `fallbacks[i]`.
    fn resolve_face_slot(&self, ch: char, bold: bool, italic: bool) -> Option<(u8, bool)> {
        let preferred = match (bold, italic) {
            (true, true) => {
                if self.bold_italic_font.is_some() {
                    (3u8, false)
                } else if self.bold_font.is_some() {
                    (1u8, false)
                } else if self.italic_font.is_some() {
                    (2u8, true)
                } else {
                    (0u8, true)
                }
            }
            (true, false) => {
                if self.bold_font.is_some() {
                    (1u8, false)
                } else {
                    (0u8, true)
                }
            }
            (false, true) => {
                if self.italic_font.is_some() {
                    (2u8, false)
                } else {
                    (0u8, false)
                }
            }
            (false, false) => (0u8, false),
        };

        if let Some(f) = self.font_for_slot(preferred.0) {
            if f.lookup_glyph_index(ch) != 0 {
                return Some(preferred);
            }
        }
        if preferred.0 != 0 && self.font.lookup_glyph_index(ch) != 0 {
            return Some((0, bold));
        }
        for (idx, fb) in self.fallbacks.iter().enumerate() {
            if fb.lookup_glyph_index(ch) != 0 {
                let slot = 4u8.saturating_add(idx as u8);
                return Some((slot, bold));
            }
        }
        None
    }

    fn font_for_slot(&self, slot: u8) -> Option<&fontdue::Font> {
        match slot {
            0 => Some(&self.font),
            1 => self.bold_font.as_ref(),
            2 => self.italic_font.as_ref(),
            3 => self.bold_italic_font.as_ref(),
            s => self.fallbacks.get((s - 4) as usize),
        }
    }

    /// Rasterizes (or fetches from cache) `ch` from `slot` at `px_size` pixels.
    fn get_or_rasterize(
        &mut self,
        slot: u8,
        ch: char,
        px_size: u16,
    ) -> Option<&RasterizedTtfGlyph> {
        let key = (slot, ch, px_size);
        if !self.cache.contains_key(&key) {
            if self.cache.len() >= MAX_TTF_CACHE_ENTRIES {
                self.cache.clear();
            }
            let entry = self.font_for_slot(slot).and_then(|f| {
                if f.lookup_glyph_index(ch) == 0 {
                    None
                } else {
                    let (metrics, bitmap) = f.rasterize(ch, px_size as f32);
                    Some(RasterizedTtfGlyph {
                        width: metrics.width,
                        height: metrics.height,
                        xmin: metrics.xmin,
                        ymin: metrics.ymin,
                        bitmap,
                    })
                }
            });
            self.cache.insert(key, entry);
        }
        self.cache.get(&key).and_then(|o| o.as_ref())
    }

    /// Draws `ch` into `rect` via `plot_alpha(px, py, alpha)`.
    ///
    /// Uses real Bold / Italic / BoldItalic sibling faces when available, falls
    /// back through the attached Unicode/Math fallback chain for missing glyphs,
    /// and returns `false` if no loaded font has `ch` so the caller can fall
    /// back to [`draw_bitmap_glyph`].
    pub fn draw_glyph<F>(
        &mut self,
        ch: char,
        rect: CellPixelRect,
        bold: bool,
        italic: bool,
        underlined: bool,
        mut plot_alpha: F,
    ) -> bool
    where
        F: FnMut(u32, u32, u8),
    {
        let cw = rect.x1.saturating_sub(rect.x0);
        let ch_px = rect.y1.saturating_sub(rect.y0);
        if cw == 0 || ch_px == 0 {
            return true;
        }
        if ch == '\u{3000}' {
            if underlined {
                let uy = rect.y1.saturating_sub(2).max(rect.y0);
                for px in rect.x0..rect.x1 {
                    plot_alpha(px, uy, 255);
                }
            }
            return true;
        }
        let (render_ch, slot, faux_bold, center_wide) =
            if let Some((slot, faux_bold)) = self.resolve_face_slot(ch, bold, italic) {
                (ch, slot, faux_bold, false)
            } else if let Some(ascii) = fullwidth_to_ascii(ch) {
                let Some((slot, faux_bold)) = self.resolve_face_slot(ascii, bold, italic) else {
                    return false;
                };
                (ascii, slot, faux_bold, true)
            } else {
                return false;
            };

        // Choose a font pixel size that fits cleanly within the cell height.
        let pua = is_nerd_pua(render_ch);
        let px_size_f = if pua {
            (ch_px as f32 * 0.90).clamp(8.0, 256.0)
        } else {
            (ch_px as f32 * 0.85).clamp(8.0, 256.0)
        };
        let px_size = px_size_f.round() as u16;
        let line_metrics = self
            .font_for_slot(slot)
            .and_then(|f| f.horizontal_line_metrics(px_size as f32));

        let Some(glyph) = self.get_or_rasterize(slot, render_ch, px_size) else {
            return false;
        };

        let gw = glyph.width as i32;
        let gh = glyph.height as i32;

        if gw > 0 && gh > 0 {
            let (origin_x, origin_y) = if pua {
                // Center Nerd Font PUA icons cleanly inside the cell rect.
                let ox = rect.x0 as i32 + ((cw as i32 - gw) / 2);
                let oy = rect.y0 as i32 + ((ch_px as i32 - gh) / 2);
                (ox, oy)
            } else {
                let baseline_y = if let Some(lm) = line_metrics {
                    let total = (lm.ascent - lm.descent).max(1.0);
                    rect.y0 as i32 + ((ch_px as f32) * (lm.ascent / total)).round() as i32
                } else {
                    rect.y0 as i32 + ((ch_px as f32) * 0.80).round() as i32
                };
                let ox = if center_wide {
                    rect.x0 as i32 + ((cw as i32 - gw) / 2)
                } else {
                    rect.x0 as i32 + glyph.xmin.max(0)
                };
                let oy = baseline_y - glyph.ymin - gh;
                (ox, oy)
            };

            let x_min = rect.x0 as i32;
            let x_max = rect.x1 as i32;
            let y_min = rect.y0 as i32;
            let y_max = rect.y1 as i32;

            for gy in 0..glyph.height {
                let py = origin_y + gy as i32;
                if py < y_min || py >= y_max {
                    continue;
                }
                let row_off = gy * glyph.width;
                for gx in 0..glyph.width {
                    let px = origin_x + gx as i32;
                    if px < x_min || px >= x_max {
                        continue;
                    }
                    let mut alpha = glyph.bitmap[row_off + gx];
                    if faux_bold && gx > 0 {
                        alpha = alpha.max(glyph.bitmap[row_off + gx - 1]);
                    }
                    if alpha > 0 {
                        plot_alpha(px as u32, py as u32, alpha);
                    }
                }
            }
        }

        if underlined {
            let uy = rect.y1.saturating_sub(2).max(rect.y0);
            for px in rect.x0..rect.x1 {
                plot_alpha(px, uy, 255);
            }
        }

        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_score_nerd_font_path_prioritizes_mono_regular() {
        let mono_reg = score_nerd_font_path(Path::new("UbuntuMonoNerdFontMono-Regular.ttf"));
        let mono_bold = score_nerd_font_path(Path::new("UbuntuMonoNerdFontMono-Bold.ttf"));
        let mono_italic = score_nerd_font_path(Path::new("UbuntuMonoNerdFontMono-Italic.ttf"));
        let propo_reg = score_nerd_font_path(Path::new("UbuntuMonoNerdFontPropo-Regular.ttf"));
        let non_nerd = score_nerd_font_path(Path::new("DejaVuSansMono.ttf"));
        let non_font = score_nerd_font_path(Path::new("UbuntuMonoNerdFontMono-Regular.txt"));

        assert_eq!(non_nerd, 0);
        assert_eq!(non_font, 0);
        assert!(mono_reg > mono_bold);
        assert!(mono_reg > mono_italic);
        assert!(mono_reg > propo_reg);
    }

    #[test]
    fn test_discover_and_rasterize_nerd_font_if_installed() {
        if let Some(mut font) = FbTtfFont::discover_system_nerd_font() {
            assert!(font.has_nerd_glyphs());
            let rect = CellPixelRect {
                x0: 0,
                y0: 0,
                x1: 12,
                y1: 24,
            };
            let mut non_zero_pixels = 0usize;
            let drawn = font.draw_glyph('\u{f105}', rect, false, false, false, |px, py, alpha| {
                assert!(px < rect.x1 && py < rect.y1);
                if alpha > 0 {
                    non_zero_pixels += 1;
                }
            });
            assert!(drawn);
            assert!(
                non_zero_pixels > 0,
                "Expected rasterized Nerd Font glyph to produce alpha coverage"
            );
        }
    }

    #[test]
    fn test_bundled_variants_and_unicode_fallback() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let jb_reg = manifest_dir.join(
            "../../defaults/fonts/JetBrainsMonoNerdFontMono/JetBrainsMonoNerdFontMono-Regular.ttf",
        );
        let jm_reg = manifest_dir.join("../../defaults/fonts/JuliaMono/JuliaMono-Regular.ttf");
        if !jb_reg.is_file() || !jm_reg.is_file() {
            return;
        }
        let mut jb = FbTtfFont::from_file(&jb_reg).expect("bundled JetBrainsMono loads");
        assert!(
            jb.bold_font.is_some(),
            "JetBrainsMono Bold variant should load"
        );
        assert!(
            jb.italic_font.is_some(),
            "JetBrainsMono Italic variant should load"
        );
        assert!(
            jb.bold_italic_font.is_some(),
            "JetBrainsMono BoldItalic variant should load"
        );
        assert!(jb.has_nerd_glyphs());

        let jm = FbTtfFont::from_file(&jm_reg).expect("bundled JuliaMono loads");
        assert!(jm.bold_font.is_some(), "JuliaMono Bold variant should load");
        assert!(
            jm.italic_font.is_some(),
            "JuliaMono RegularItalic variant should load"
        );
        assert!(
            jm.bold_italic_font.is_some(),
            "JuliaMono BoldItalic variant should load"
        );

        // Attach JuliaMono as fallback and verify Mathematical Fraktur glyph '𝔄' (U+1D504) renders.
        jb.fallbacks.push(jm.font);
        assert!(jb.has_glyph('\u{1D504}'));
        let rect = CellPixelRect {
            x0: 0,
            y0: 0,
            x1: 16,
            y1: 32,
        };
        let mut pixels = 0usize;
        assert!(
            jb.draw_glyph('\u{1D504}', rect, false, false, false, |_, _, a| {
                if a > 0 {
                    pixels += 1;
                }
            })
        );
        assert!(pixels > 0, "Expected fallback glyph U+1D504 to rasterize");

        // Verify attach_unicode_fallbacks deduplicates the primary font filename.
        let mut jm_dedup = FbTtfFont::from_file(&jm_reg).expect("bundled JuliaMono loads");
        jm_dedup.attach_unicode_fallbacks(Some(&jm_reg));
        assert!(
            jm_dedup.has_nerd_glyphs(),
            "JuliaMono should receive a Nerd Font icon fallback"
        );

        // Verify bundled BabelStone Pseudographica & Fairfax HD cover Legacy Computing
        // (U+1FB00..U+1FBFF) and Legacy Computing Supplement (U+1CC00..U+1CEBF).
        for (label, rel) in [
            (
                "BabelStonePseudographica",
                "../../defaults/fonts/BabelStonePseudographica/BabelStonePseudographica.ttf",
            ),
            ("FairfaxHD", "../../defaults/fonts/FairfaxHD/FairfaxHD.ttf"),
        ] {
            let p = manifest_dir.join(rel);
            let mut f = FbTtfFont::from_file(&p)
                .unwrap_or_else(|| panic!("bundled {} should load", label));
            for cp in ['\u{1FBF0}', '\u{1CC00}'] {
                assert!(
                    f.has_glyph(cp),
                    "{} should provide glyph U+{:04X}",
                    label,
                    cp as u32
                );
                let mut px = 0usize;
                assert!(f.draw_glyph(cp, rect, false, false, false, |_, _, a| {
                    if a > 0 {
                        px += 1;
                    }
                }));
                assert!(
                    px > 0,
                    "{} should rasterize non-empty glyph U+{:04X}",
                    label,
                    cp as u32
                );
            }
        }
    }

    #[test]
    fn test_fullwidth_fallback_ttf_and_bitmap() {
        assert_eq!(get_glyph_8x16('\u{3000}'), [0x00; 16]);
        assert_eq!(get_glyph_8x16('\u{FF21}'), get_glyph_8x16('A'));
        assert_eq!(get_glyph_8x16('\u{FF41}'), get_glyph_8x16('a'));
        assert_eq!(get_glyph_8x16('\u{FF10}'), get_glyph_8x16('0'));

        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let jb_reg = manifest_dir.join(
            "../../defaults/fonts/JetBrainsMonoNerdFontMono/JetBrainsMonoNerdFontMono-Regular.ttf",
        );
        if !jb_reg.is_file() {
            return;
        }
        let mut jb = FbTtfFont::from_file(&jb_reg).expect("bundled JetBrainsMono loads");
        let wide_rect = CellPixelRect {
            x0: 0,
            y0: 0,
            x1: 32,
            y1: 32,
        };

        // Fullwidth 'Ａ' (U+FF21) should render via ASCII fallback centered in the 2-cell rect.
        let mut pixels = 0usize;
        let mut min_x = u32::MAX;
        let mut max_x = 0u32;
        assert!(
            jb.draw_glyph('\u{FF21}', wide_rect, false, false, false, |px, _, a| {
                if a > 0 {
                    pixels += 1;
                    min_x = min_x.min(px);
                    max_x = max_x.max(px);
                }
            })
        );
        assert!(pixels > 0, "Expected fullwidth 'Ａ' fallback to rasterize");
        assert!(
            min_x > 2 && max_x < 30,
            "Expected fullwidth 'Ａ' to be horizontally centered in 32px rect (got {min_x}..={max_x})"
        );

        // Fullwidth ideographic space (U+3000) should render blank unless underlined.
        let mut space_pixels = 0usize;
        assert!(
            jb.draw_glyph('\u{3000}', wide_rect, false, false, false, |_, _, a| {
                if a > 0 {
                    space_pixels += 1;
                }
            })
        );
        assert_eq!(space_pixels, 0);

        let mut ul_pixels = 0usize;
        assert!(
            jb.draw_glyph('\u{3000}', wide_rect, false, false, true, |_, _, a| {
                if a > 0 {
                    ul_pixels += 1;
                }
            })
        );
        assert_eq!(ul_pixels, 32);
    }
}

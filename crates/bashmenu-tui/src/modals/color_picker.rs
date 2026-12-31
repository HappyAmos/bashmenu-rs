//! TrueColor (24-bit RGB) and ANSI 256-color interactive picker modal.
//!
//! Provides a 4-mode tabbed interface:
//! 1. 256 Palette: Classic 16x16 ANSI color grid
//! 2. TrueColor (HSV): Continuous Saturation/Value canvas with Hue slider
//! 3. Hex Code: Direct 24-bit `#RRGGBB` hex code editor with live swatch
//! 4. Theme: Swatch grid of all colors currently utilized in the active theme

use crate::style::ResolvedThemeStyles;
use crate::wallpaper::{color_to_rgb, rgb_to_xterm256};
use crossterm::event::{KeyCode, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

/// Active mode tab within the color picker modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorPickerTab {
    /// Classic 16x16 ANSI 256 color palette grid
    Palette256,
    /// 2D HSV canvas (Saturation x Value) with vertical Hue slider
    TrueColorHsv,
    /// Direct 24-bit `#RRGGBB` hexadecimal code text input
    HexInput,
    /// Swatch grid of colors currently utilized in the active theme
    ThemePalette,
}

/// Converts RGB (0..=255) to HSV (h: 0.0..360.0, s: 0.0..1.0, v: 0.0..1.0).
pub fn rgb_to_hsv(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let rf = r as f32 / 255.0;
    let gf = g as f32 / 255.0;
    let bf = b as f32 / 255.0;

    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let delta = max - min;

    let v = max;
    let s = if max > 0.0 { delta / max } else { 0.0 };

    let mut h = if delta <= 1e-5 {
        0.0
    } else if (max - rf).abs() <= 1e-5 {
        60.0 * (((gf - bf) / delta) % 6.0)
    } else if (max - gf).abs() <= 1e-5 {
        60.0 * (((bf - rf) / delta) + 2.0)
    } else {
        60.0 * (((rf - gf) / delta) + 4.0)
    };

    if h < 0.0 {
        h += 360.0;
    }

    (h, s, v)
}

/// Converts HSV (h: 0.0..360.0, s: 0.0..1.0, v: 0.0..1.0) to RGB (0..=255).
pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> (u8, u8, u8) {
    let c = v * s;
    let h_norm = h.rem_euclid(360.0);
    let h_prime = h_norm / 60.0;
    let x = c * (1.0 - ((h_prime % 2.0) - 1.0).abs());
    let m = v - c;

    let (r1, g1, b1) = if (0.0..1.0).contains(&h_prime) {
        (c, x, 0.0)
    } else if (1.0..2.0).contains(&h_prime) {
        (x, c, 0.0)
    } else if (2.0..3.0).contains(&h_prime) {
        (0.0, c, x)
    } else if (3.0..4.0).contains(&h_prime) {
        (0.0, x, c)
    } else if (4.0..5.0).contains(&h_prime) {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };

    (
        ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

/// Parses a 3-digit or 6-digit hexadecimal color string into RGB.
pub fn parse_hex_rgb(s: &str) -> Option<(u8, u8, u8)> {
    let clean = s.trim().trim_start_matches('#');
    if clean.len() == 3 {
        let mut chars = clean.chars();
        let r_ch = chars.next()?;
        let g_ch = chars.next()?;
        let b_ch = chars.next()?;
        let r = u8::from_str_radix(&format!("{}{}", r_ch, r_ch), 16).ok()?;
        let g = u8::from_str_radix(&format!("{}{}", g_ch, g_ch), 16).ok()?;
        let b = u8::from_str_radix(&format!("{}{}", b_ch, b_ch), 16).ok()?;
        return Some((r, g, b));
    }
    if clean.len() != 6 {
        return None;
    }
    let val = u32::from_str_radix(clean, 16).ok()?;
    let r = ((val >> 16) & 0xFF) as u8;
    let g = ((val >> 8) & 0xFF) as u8;
    let b = (val & 0xFF) as u8;
    Some((r, g, b))
}

/// Interactive TrueColor and 256-color picker modal dialog.
#[derive(Debug, Clone)]
pub struct ColorPickerModal {
    /// Dialog title header
    pub title: String,
    /// Currently active mode tab
    pub tab: ColorPickerTab,
    /// Selected ANSI 256-color palette index (0..=255)
    pub selected_256: u8,
    /// Current Hue angle (0.0..=360.0 degrees)
    pub hue: f32,
    /// Current Saturation ratio (0.0..=1.0)
    pub sat: f32,
    /// Current Value / Brightness ratio (0.0..=1.0)
    pub val: f32,
    /// Hex text input buffer
    pub hex_input: String,
    /// Whether hex input is currently selected/highlighted for replacement
    pub hex_selected: bool,
    /// Active cursor position within hex_input (0..=hex_input.len())
    pub hex_cursor: usize,
    /// Currently resolved color value
    pub current_color: Color,
    /// Whether to display the `[ ] Apply to Base (1:Menu)` checkbox
    pub show_apply_to_base: bool,
    /// Whether the user checked `[x] Apply to Base (1:Menu)`
    pub apply_to_base: bool,
    /// Derived ANSI 256-color swatches extracted from the theme's background image
    pub bg_palette_256: Vec<u8>,
    /// Derived 24-bit TrueColor RGB swatches extracted from the theme's background image
    pub bg_palette_rgb: Vec<(u8, u8, u8)>,
    /// Whether the user checked `[x] Derive From Background`
    pub derive_from_bg: bool,
    /// Active selection index inside `bg_palette_256`
    pub bg_selected_256_idx: usize,
    /// Active selection index inside `bg_palette_rgb`
    pub bg_selected_rgb_idx: usize,
    /// Swatches of all colors currently utilized in the active theme
    pub theme_palette: Vec<Color>,
    /// Active selection index inside `theme_palette`
    pub theme_selected_idx: usize,
}

impl ColorPickerModal {
    /// Constructs a color picker initialized with the given target Color.
    pub fn new(title: impl Into<String>, initial_color: Color) -> Self {
        let (r, g, b) = color_to_rgb(initial_color);
        let (h, s, v) = rgb_to_hsv(r, g, b);
        let hex = format!("#{:02x}{:02x}{:02x}", r, g, b);

        let (tab, sel_256) = match initial_color {
            Color::Indexed(code) => (ColorPickerTab::Palette256, code),
            Color::Rgb(_, _, _) => (ColorPickerTab::TrueColorHsv, rgb_to_xterm256(r, g, b)),
            Color::Black => (ColorPickerTab::Palette256, 0),
            Color::Red => (ColorPickerTab::Palette256, 1),
            Color::Green => (ColorPickerTab::Palette256, 2),
            Color::Yellow => (ColorPickerTab::Palette256, 3),
            Color::Blue => (ColorPickerTab::Palette256, 4),
            Color::Magenta => (ColorPickerTab::Palette256, 5),
            Color::Cyan => (ColorPickerTab::Palette256, 6),
            Color::Gray => (ColorPickerTab::Palette256, 7),
            Color::DarkGray => (ColorPickerTab::Palette256, 8),
            Color::LightRed => (ColorPickerTab::Palette256, 9),
            Color::LightGreen => (ColorPickerTab::Palette256, 10),
            Color::LightYellow => (ColorPickerTab::Palette256, 11),
            Color::LightBlue => (ColorPickerTab::Palette256, 12),
            Color::LightMagenta => (ColorPickerTab::Palette256, 13),
            Color::LightCyan => (ColorPickerTab::Palette256, 14),
            Color::White => (ColorPickerTab::Palette256, 15),
            Color::Reset => (ColorPickerTab::Palette256, rgb_to_xterm256(r, g, b)),
        };

        let hex_len = hex.len();
        Self {
            title: title.into(),
            tab,
            selected_256: sel_256,
            hue: h,
            sat: s,
            val: v,
            hex_input: hex,
            hex_selected: false,
            hex_cursor: hex_len,
            current_color: initial_color,
            show_apply_to_base: false,
            apply_to_base: false,
            bg_palette_256: Vec::new(),
            bg_palette_rgb: Vec::new(),
            derive_from_bg: false,
            bg_selected_256_idx: 0,
            bg_selected_rgb_idx: 0,
            theme_palette: Vec::new(),
            theme_selected_idx: 0,
        }
    }

    /// Enables or disables the `[ ] Apply to Base (1:Menu)` checkbox option.
    pub fn with_apply_to_base_option(mut self, enabled: bool) -> Self {
        self.show_apply_to_base = enabled;
        self.apply_to_base = false;
        self
    }

    /// Attaches background-image derived swatches to enable the
    /// `[ ] Derive From Background` checkbox on the 256 and TrueColor tabs.
    pub fn with_background_palette(
        mut self,
        palette_256: Vec<u8>,
        palette_rgb: Vec<(u8, u8, u8)>,
    ) -> Self {
        self.bg_palette_256 = palette_256.into_iter().take(256).collect();
        self.bg_palette_rgb = palette_rgb.into_iter().take(256).collect();
        self.derive_from_bg = false;
        self.bg_selected_256_idx = 0;
        self.bg_selected_rgb_idx = 0;
        self
    }

    /// Attaches the active theme's utilized colors for the `4: Theme` swatch tab.
    pub fn with_theme_palette(mut self, colors: Vec<Color>) -> Self {
        self.theme_palette = colors.into_iter().take(256).collect();
        self.theme_selected_idx = 0;
        self.align_theme_selection_to_current();
        self
    }

    /// Selects the exact or closest swatch in `theme_palette` matching `self.current_color`.
    fn align_theme_selection_to_current(&mut self) {
        if self.theme_palette.is_empty() {
            self.theme_selected_idx = 0;
            return;
        }
        let canonical = |c: Color| match c {
            Color::Black => Color::Indexed(0),
            Color::Red => Color::Indexed(1),
            Color::Green => Color::Indexed(2),
            Color::Yellow => Color::Indexed(3),
            Color::Blue => Color::Indexed(4),
            Color::Magenta => Color::Indexed(5),
            Color::Cyan => Color::Indexed(6),
            Color::Gray => Color::Indexed(7),
            Color::DarkGray => Color::Indexed(8),
            Color::LightRed => Color::Indexed(9),
            Color::LightGreen => Color::Indexed(10),
            Color::LightYellow => Color::Indexed(11),
            Color::LightBlue => Color::Indexed(12),
            Color::LightMagenta => Color::Indexed(13),
            Color::LightCyan => Color::Indexed(14),
            Color::White => Color::Indexed(15),
            other => other,
        };
        let target = canonical(self.current_color);
        if let Some(exact_idx) = self
            .theme_palette
            .iter()
            .position(|&c| canonical(c) == target)
        {
            self.theme_selected_idx = exact_idx;
            return;
        }
        let (cr, cg, cb) = color_to_rgb(self.current_color);
        if let Some((best_idx, _)) = self
            .theme_palette
            .iter()
            .enumerate()
            .min_by_key(|&(_, &c)| {
                let (r, g, b) = color_to_rgb(c);
                let dr = r as i32 - cr as i32;
                let dg = g as i32 - cg as i32;
                let db = b as i32 - cb as i32;
                dr * dr + dg * dg + db * db
            })
        {
            self.theme_selected_idx = best_idx;
        }
    }

    /// Synchronizes current color state from a swatch in `theme_palette`.
    fn sync_from_theme_swatch(&mut self, color: Color) {
        match color {
            Color::Indexed(code) => self.sync_from_256(code),
            Color::Rgb(r, g, b) => self.sync_from_rgb(r, g, b),
            Color::Black => self.sync_from_256(0),
            Color::Red => self.sync_from_256(1),
            Color::Green => self.sync_from_256(2),
            Color::Yellow => self.sync_from_256(3),
            Color::Blue => self.sync_from_256(4),
            Color::Magenta => self.sync_from_256(5),
            Color::Cyan => self.sync_from_256(6),
            Color::Gray => self.sync_from_256(7),
            Color::DarkGray => self.sync_from_256(8),
            Color::LightRed => self.sync_from_256(9),
            Color::LightGreen => self.sync_from_256(10),
            Color::LightYellow => self.sync_from_256(11),
            Color::LightBlue => self.sync_from_256(12),
            Color::LightMagenta => self.sync_from_256(13),
            Color::LightCyan => self.sync_from_256(14),
            Color::White => self.sync_from_256(15),
            Color::Reset => {
                self.current_color = Color::Reset;
            }
        }
    }

    /// Returns true if a background-image swatch palette is available.
    pub fn has_background_palette(&self) -> bool {
        !self.bg_palette_256.is_empty() || !self.bg_palette_rgb.is_empty()
    }

    /// Returns true if `[ ] Derive From Background` should be displayed on the active tab.
    fn shows_derive_checkbox(&self) -> bool {
        self.has_background_palette()
            && matches!(
                self.tab,
                ColorPickerTab::Palette256 | ColorPickerTab::TrueColorHsv
            )
    }

    /// Toggles `[ ] Derive From Background` and aligns selection to the closest background swatch.
    fn toggle_derive_from_bg(&mut self) {
        self.derive_from_bg = !self.derive_from_bg;
        if self.derive_from_bg {
            self.align_bg_selection_to_current();
        }
    }

    /// Selects the closest swatch in the active background-image palette to `self.current_color`.
    fn align_bg_selection_to_current(&mut self) {
        let (cr, cg, cb) = color_to_rgb(self.current_color);
        if !self.bg_palette_256.is_empty() {
            if let Some((best_idx, &code)) =
                self.bg_palette_256
                    .iter()
                    .enumerate()
                    .min_by_key(|&(_, &idx)| {
                        let (r, g, b) = color_to_rgb(Color::Indexed(idx));
                        let dr = r as i32 - cr as i32;
                        let dg = g as i32 - cg as i32;
                        let db = b as i32 - cb as i32;
                        dr * dr + dg * dg + db * db
                    })
            {
                self.bg_selected_256_idx = best_idx;
                if self.tab == ColorPickerTab::Palette256 {
                    self.sync_from_256(code);
                }
            }
        }
        if !self.bg_palette_rgb.is_empty() {
            if let Some((best_idx, &(r, g, b))) =
                self.bg_palette_rgb
                    .iter()
                    .enumerate()
                    .min_by_key(|&(_, &(r, g, b))| {
                        let dr = r as i32 - cr as i32;
                        let dg = g as i32 - cg as i32;
                        let db = b as i32 - cb as i32;
                        dr * dr + dg * dg + db * db
                    })
            {
                self.bg_selected_rgb_idx = best_idx;
                if self.tab == ColorPickerTab::TrueColorHsv {
                    self.sync_from_rgb(r, g, b);
                }
            }
        }
    }

    /// Synchronizes current color from an explicit 24-bit RGB triplet.
    fn sync_from_rgb(&mut self, r: u8, g: u8, b: u8) {
        self.current_color = Color::Rgb(r, g, b);
        let (h, s, v) = rgb_to_hsv(r, g, b);
        self.hue = h;
        self.sat = s;
        self.val = v;
        self.selected_256 = rgb_to_xterm256(r, g, b);
        self.hex_input = format!("#{:02x}{:02x}{:02x}", r, g, b);
        self.hex_cursor = self.hex_input.len();
    }

    /// Synchronizes current color from HSV components into RGB and hex representation.
    fn sync_from_hsv(&mut self) {
        let (r, g, b) = hsv_to_rgb(self.hue, self.sat, self.val);
        self.current_color = Color::Rgb(r, g, b);
        self.selected_256 = rgb_to_xterm256(r, g, b);
        self.hex_input = format!("#{:02x}{:02x}{:02x}", r, g, b);
        self.hex_cursor = self.hex_input.len();
    }

    /// Synchronizes current color from an ANSI 256 index into RGB and HSV.
    fn sync_from_256(&mut self, code: u8) {
        self.selected_256 = code;
        self.current_color = Color::Indexed(code);
        let (r, g, b) = color_to_rgb(Color::Indexed(code));
        let (h, s, v) = rgb_to_hsv(r, g, b);
        self.hue = h;
        self.sat = s;
        self.val = v;
        self.hex_input = format!("#{:02x}{:02x}{:02x}", r, g, b);
        self.hex_cursor = self.hex_input.len();
    }

    /// Synchronizes current color from hex input string if valid.
    fn sync_from_hex(&mut self) {
        if let Some((r, g, b)) = parse_hex_rgb(&self.hex_input) {
            self.current_color = Color::Rgb(r, g, b);
            let (h, s, v) = rgb_to_hsv(r, g, b);
            self.hue = h;
            self.sat = s;
            self.val = v;
            self.selected_256 = rgb_to_xterm256(r, g, b);
        }
    }

    /// Pastes hex string from clipboard or explicit string into `hex_input`.
    pub fn paste_hex(&mut self, s: &str) {
        let clean: String = s
            .trim()
            .trim_start_matches('#')
            .chars()
            .filter(|c| c.is_ascii_hexdigit())
            .take(6)
            .collect();
        if clean.len() == 6 || clean.len() == 3 {
            let full_hex = if clean.len() == 3 {
                let mut expanded = String::with_capacity(6);
                for c in clean.chars() {
                    expanded.push(c);
                    expanded.push(c);
                }
                expanded
            } else {
                clean
            };
            self.hex_input = format!("#{}", full_hex.to_ascii_uppercase());
            self.hex_selected = false;
            self.hex_cursor = self.hex_input.len();
            self.sync_from_hex();
        }
    }

    /// Handles keyboard events across all color picker tabs.
    pub fn handle_key(&mut self, code: KeyCode) -> Option<Option<Color>> {
        match code {
            KeyCode::Esc => Some(None),
            KeyCode::F(2) if self.show_apply_to_base => {
                self.apply_to_base = !self.apply_to_base;
                None
            }
            KeyCode::F(3) if self.shows_derive_checkbox() => {
                self.toggle_derive_from_bg();
                None
            }
            KeyCode::Delete => {
                if self.tab == ColorPickerTab::HexInput {
                    if self.hex_input == "#" {
                        self.current_color = Color::Reset;
                        Some(Some(Color::Reset))
                    } else {
                        self.handle_key_hex(KeyCode::Delete)
                    }
                } else {
                    self.current_color = Color::Reset;
                    Some(Some(Color::Reset))
                }
            }
            KeyCode::Tab => {
                self.tab = match self.tab {
                    ColorPickerTab::Palette256 => ColorPickerTab::TrueColorHsv,
                    ColorPickerTab::TrueColorHsv => {
                        self.hex_selected = true;
                        self.hex_cursor = self.hex_input.len();
                        ColorPickerTab::HexInput
                    }
                    ColorPickerTab::HexInput => {
                        self.align_theme_selection_to_current();
                        ColorPickerTab::ThemePalette
                    }
                    ColorPickerTab::ThemePalette => ColorPickerTab::Palette256,
                };
                None
            }
            KeyCode::BackTab => {
                self.tab = match self.tab {
                    ColorPickerTab::Palette256 => {
                        self.align_theme_selection_to_current();
                        ColorPickerTab::ThemePalette
                    }
                    ColorPickerTab::TrueColorHsv => ColorPickerTab::Palette256,
                    ColorPickerTab::HexInput => ColorPickerTab::TrueColorHsv,
                    ColorPickerTab::ThemePalette => {
                        self.hex_selected = true;
                        self.hex_cursor = self.hex_input.len();
                        ColorPickerTab::HexInput
                    }
                };
                None
            }
            KeyCode::Enter => Some(Some(self.current_color)),
            _ => match self.tab {
                ColorPickerTab::Palette256 => self.handle_key_palette(code),
                ColorPickerTab::TrueColorHsv => self.handle_key_hsv(code),
                ColorPickerTab::HexInput => self.handle_key_hex(code),
                ColorPickerTab::ThemePalette => self.handle_key_theme_palette(code),
            },
        }
    }

    fn handle_key_palette(&mut self, code: KeyCode) -> Option<Option<Color>> {
        if self.derive_from_bg && !self.bg_palette_256.is_empty() {
            let len = self.bg_palette_256.len();
            let mut idx = self.bg_selected_256_idx.min(len - 1);
            let moved = match code {
                KeyCode::Left | KeyCode::Char('h') => {
                    idx = idx.saturating_sub(1);
                    true
                }
                KeyCode::Right | KeyCode::Char('l') => {
                    idx = (idx + 1).min(len - 1);
                    true
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    idx = idx.saturating_sub(16);
                    true
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    if idx + 16 < len {
                        idx += 16;
                    }
                    true
                }
                KeyCode::PageUp => {
                    idx = idx.saturating_sub(64);
                    true
                }
                KeyCode::PageDown => {
                    idx = (idx + 64).min(len - 1);
                    true
                }
                KeyCode::Home => {
                    idx = 0;
                    true
                }
                KeyCode::End => {
                    idx = len - 1;
                    true
                }
                _ => false,
            };
            if moved {
                self.bg_selected_256_idx = idx;
                let code_val = self.bg_palette_256[idx];
                self.sync_from_256(code_val);
                return None;
            }
        }

        match code {
            KeyCode::Left | KeyCode::Char('h') => {
                let new_code = self.selected_256.saturating_sub(1);
                self.sync_from_256(new_code);
                None
            }
            KeyCode::Right | KeyCode::Char('l') => {
                let new_code = self.selected_256.saturating_add(1);
                self.sync_from_256(new_code);
                None
            }
            KeyCode::Up | KeyCode::Char('k') => {
                let new_code = self.selected_256.saturating_sub(16);
                self.sync_from_256(new_code);
                None
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if self.selected_256 <= 239 {
                    let new_code = self.selected_256 + 16;
                    self.sync_from_256(new_code);
                }
                None
            }
            KeyCode::PageUp => {
                let new_code = self.selected_256.saturating_sub(64);
                self.sync_from_256(new_code);
                None
            }
            KeyCode::PageDown => {
                if self.selected_256 <= 191 {
                    let new_code = self.selected_256 + 64;
                    self.sync_from_256(new_code);
                }
                None
            }
            KeyCode::Home => {
                self.sync_from_256(0);
                None
            }
            KeyCode::End => {
                self.sync_from_256(255);
                None
            }
            KeyCode::Char('2') => {
                self.tab = ColorPickerTab::TrueColorHsv;
                None
            }
            KeyCode::Char('3') => {
                self.tab = ColorPickerTab::HexInput;
                self.hex_selected = true;
                None
            }
            KeyCode::Char('4') => {
                self.tab = ColorPickerTab::ThemePalette;
                self.align_theme_selection_to_current();
                None
            }
            KeyCode::Char('0') | KeyCode::Backspace => {
                self.current_color = Color::Reset;
                Some(Some(Color::Reset))
            }
            _ => None,
        }
    }

    fn handle_key_theme_palette(&mut self, code: KeyCode) -> Option<Option<Color>> {
        match code {
            KeyCode::Char('1') => {
                self.tab = ColorPickerTab::Palette256;
                return None;
            }
            KeyCode::Char('2') => {
                self.tab = ColorPickerTab::TrueColorHsv;
                return None;
            }
            KeyCode::Char('3') => {
                self.tab = ColorPickerTab::HexInput;
                self.hex_selected = true;
                return None;
            }
            KeyCode::Char('0') | KeyCode::Backspace => {
                self.current_color = Color::Reset;
                return Some(Some(Color::Reset));
            }
            _ => {}
        }

        if self.theme_palette.is_empty() {
            return None;
        }
        let len = self.theme_palette.len();
        let mut idx = self.theme_selected_idx.min(len - 1);
        let moved = match code {
            KeyCode::Left | KeyCode::Char('h') => {
                idx = idx.saturating_sub(1);
                true
            }
            KeyCode::Right | KeyCode::Char('l') => {
                idx = (idx + 1).min(len - 1);
                true
            }
            KeyCode::Up | KeyCode::Char('k') => {
                idx = idx.saturating_sub(16);
                true
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if idx + 16 < len {
                    idx += 16;
                }
                true
            }
            KeyCode::PageUp => {
                idx = idx.saturating_sub(64);
                true
            }
            KeyCode::PageDown => {
                idx = (idx + 64).min(len - 1);
                true
            }
            KeyCode::Home => {
                idx = 0;
                true
            }
            KeyCode::End => {
                idx = len - 1;
                true
            }
            _ => false,
        };
        if moved {
            self.theme_selected_idx = idx;
            let color = self.theme_palette[idx];
            self.sync_from_theme_swatch(color);
        }
        None
    }

    fn handle_key_hsv(&mut self, code: KeyCode) -> Option<Option<Color>> {
        if self.derive_from_bg && !self.bg_palette_rgb.is_empty() {
            let len = self.bg_palette_rgb.len();
            let mut idx = self.bg_selected_rgb_idx.min(len - 1);
            let moved = match code {
                KeyCode::Left | KeyCode::Char('h') => {
                    idx = idx.saturating_sub(1);
                    true
                }
                KeyCode::Right | KeyCode::Char('l') => {
                    idx = (idx + 1).min(len - 1);
                    true
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    idx = idx.saturating_sub(16);
                    true
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    if idx + 16 < len {
                        idx += 16;
                    }
                    true
                }
                KeyCode::PageUp => {
                    idx = idx.saturating_sub(64);
                    true
                }
                KeyCode::PageDown => {
                    idx = (idx + 64).min(len - 1);
                    true
                }
                KeyCode::Home => {
                    idx = 0;
                    true
                }
                KeyCode::End => {
                    idx = len - 1;
                    true
                }
                _ => false,
            };
            if moved {
                self.bg_selected_rgb_idx = idx;
                let (r, g, b) = self.bg_palette_rgb[idx];
                self.sync_from_rgb(r, g, b);
                return None;
            }
        }

        match code {
            KeyCode::Left | KeyCode::Char('h') => {
                self.sat = (self.sat - 0.032).max(0.0);
                self.sync_from_hsv();
                None
            }
            KeyCode::Right | KeyCode::Char('l') => {
                self.sat = (self.sat + 0.032).min(1.0);
                self.sync_from_hsv();
                None
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.val = (self.val + 0.045).min(1.0);
                self.sync_from_hsv();
                None
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.val = (self.val - 0.045).max(0.0);
                self.sync_from_hsv();
                None
            }
            KeyCode::Char('[') | KeyCode::Char('<') | KeyCode::PageDown => {
                self.hue = (self.hue - 6.0).rem_euclid(360.0);
                self.sync_from_hsv();
                None
            }
            KeyCode::Char(']') | KeyCode::Char('>') | KeyCode::PageUp => {
                self.hue = (self.hue + 6.0).rem_euclid(360.0);
                self.sync_from_hsv();
                None
            }
            KeyCode::Char('1') => {
                self.tab = ColorPickerTab::Palette256;
                None
            }
            KeyCode::Char('3') => {
                self.tab = ColorPickerTab::HexInput;
                self.hex_selected = true;
                None
            }
            KeyCode::Char('4') => {
                self.tab = ColorPickerTab::ThemePalette;
                self.align_theme_selection_to_current();
                None
            }
            KeyCode::Char('0') | KeyCode::Backspace => {
                self.current_color = Color::Reset;
                Some(Some(Color::Reset))
            }
            _ => None,
        }
    }

    fn handle_key_hex(&mut self, code: KeyCode) -> Option<Option<Color>> {
        match code {
            KeyCode::Char('#') => {
                self.hex_input = "#".to_string();
                self.hex_selected = false;
                self.hex_cursor = 1;
                None
            }
            KeyCode::Char(c) if c.is_ascii_hexdigit() => {
                let digit = c.to_ascii_uppercase();
                if self.hex_selected {
                    self.hex_input = format!("#{}", digit);
                    self.hex_selected = false;
                    self.hex_cursor = 2;
                } else if self.hex_cursor < self.hex_input.len() && self.hex_cursor > 0 {
                    // Replace digit at cursor
                    let mut chars: Vec<char> = self.hex_input.chars().collect();
                    chars[self.hex_cursor] = digit;
                    self.hex_input = chars.into_iter().collect();
                    self.hex_cursor = (self.hex_cursor + 1).min(7);
                } else if self.hex_input.len() < 7 {
                    // Append at cursor
                    self.hex_input.push(digit);
                    self.hex_cursor = self.hex_input.len();
                } else {
                    // Buffer is full and cursor is at end: start fresh
                    self.hex_input = format!("#{}", digit);
                    self.hex_cursor = 2;
                }
                self.sync_from_hex();
                None
            }
            KeyCode::Left => {
                self.hex_selected = false;
                self.hex_cursor = self.hex_cursor.saturating_sub(1).max(1);
                None
            }
            KeyCode::Right => {
                self.hex_selected = false;
                self.hex_cursor = (self.hex_cursor + 1).min(self.hex_input.len());
                None
            }
            KeyCode::Home => {
                self.hex_selected = false;
                self.hex_cursor = 1;
                None
            }
            KeyCode::End => {
                self.hex_selected = false;
                self.hex_cursor = self.hex_input.len();
                None
            }
            KeyCode::Backspace => {
                if self.hex_selected {
                    self.hex_input = "#".to_string();
                    self.hex_selected = false;
                    self.hex_cursor = 1;
                } else if self.hex_cursor > 1 && self.hex_cursor <= self.hex_input.len() {
                    let mut chars: Vec<char> = self.hex_input.chars().collect();
                    chars.remove(self.hex_cursor - 1);
                    self.hex_input = chars.into_iter().collect();
                    self.hex_cursor = self.hex_cursor.saturating_sub(1).max(1);
                    self.sync_from_hex();
                }
                None
            }
            KeyCode::Delete => {
                if self.hex_selected {
                    self.hex_input = "#".to_string();
                    self.hex_selected = false;
                    self.hex_cursor = 1;
                } else if self.hex_cursor < self.hex_input.len() && self.hex_cursor > 0 {
                    let mut chars: Vec<char> = self.hex_input.chars().collect();
                    chars.remove(self.hex_cursor);
                    self.hex_input = chars.into_iter().collect();
                    self.sync_from_hex();
                }
                None
            }
            KeyCode::Insert => {
                if let Some(txt) = crate::clipboard::get_clipboard_text() {
                    self.paste_hex(&txt);
                }
                None
            }
            _ => None,
        }
    }

    /// Handles mouse clicks across tabs, grids, canvases, sliders, and close button.
    pub fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) -> Option<Option<Color>> {
        if mouse.kind != MouseEventKind::Down(MouseButton::Left) {
            return None;
        }

        let layout = crate::active_modal_layout(crate::ModalLayoutKind::ColorPicker);
        let flags = crate::ModalEvalFlags::default().with_flag(
            "has_checkboxes",
            self.show_apply_to_base || self.shows_derive_checkbox(),
        );
        let geom = super::frame::solve_modal_in_area(area, 72, 23, &layout, &flags);
        if super::frame::is_window_close_button_clicked(geom.window_rect, mouse.row, mouse.column) {
            return Some(None);
        }

        let inner = geom.inner_rect;
        let ox = inner.x;
        let oy = inner.y;
        let col = mouse.column;
        let row = mouse.row;

        // 1. Tab Bar interaction inside solved color-tabs slot
        let tabs_rect = geom
            .slot("color-tabs")
            .unwrap_or_else(|| Rect::new(ox, oy, inner.width, 1));
        if row == tabs_rect.y && col >= tabs_rect.x && col < tabs_rect.x + tabs_rect.width {
            let right_bound = tabs_rect.x + tabs_rect.width;
            let t1_start = tabs_rect.x;
            let t1_end = (t1_start + 18).min(right_bound);
            let t2_start = t1_end;
            let t2_end = (t2_start + 16).min(right_bound);
            let t3_start = t2_end;
            let t3_end = (t3_start + 15).min(right_bound);
            let t4_start = t3_end;
            let t4_end = (t4_start + 12).min(right_bound);

            if col >= t1_start && col < t1_end {
                self.tab = ColorPickerTab::Palette256;
                return None;
            }
            if col >= t2_start && col < t2_end {
                self.tab = ColorPickerTab::TrueColorHsv;
                return None;
            }
            if col >= t3_start && col < t3_end {
                self.tab = ColorPickerTab::HexInput;
                self.hex_selected = true;
                return None;
            }
            if col >= t4_start && col < t4_end {
                self.tab = ColorPickerTab::ThemePalette;
                self.align_theme_selection_to_current();
                return None;
            }
        }

        // 1b. Optional checkboxes inside solved color-checkboxes slot
        let shows_derive = self.shows_derive_checkbox();
        if (self.show_apply_to_base || shows_derive) && inner.height >= 4 {
            if let Some(cb_rect) = geom.slot("color-checkboxes") {
                if row == cb_rect.y && col >= cb_rect.x && col < cb_rect.x + cb_rect.width {
                    if self.show_apply_to_base && shows_derive {
                        if col < cb_rect.x + 31 {
                            self.apply_to_base = !self.apply_to_base;
                            return None;
                        }
                        if col >= cb_rect.x + 32 && col < cb_rect.x + 63 {
                            self.toggle_derive_from_bg();
                            return None;
                        }
                    } else if self.show_apply_to_base {
                        let cb_x = cb_rect.x + 1;
                        let cb_end = (cb_x + 32).min(cb_rect.x + cb_rect.width);
                        if col >= cb_x && col < cb_end {
                            self.apply_to_base = !self.apply_to_base;
                            return None;
                        }
                    } else if shows_derive {
                        let cb_x = cb_rect.x + 1;
                        let cb_end = (cb_x + 32).min(cb_rect.x + cb_rect.width);
                        if col >= cb_x && col < cb_end {
                            self.toggle_derive_from_bg();
                            return None;
                        }
                    }
                }
            }
        }

        // 2. Mode-specific mouse handlers
        match self.tab {
            ColorPickerTab::Palette256 => {
                let gx = ox + 2;
                let gy = oy + 2;
                if col >= gx && col < gx + (16 * 3) && row >= gy && row < gy + 16 {
                    let cell_x = ((col - gx) / 3) as usize;
                    let cell_y = (row - gy) as usize;
                    let idx = cell_y * 16 + cell_x;
                    if self.derive_from_bg && !self.bg_palette_256.is_empty() {
                        if let Some(&code) = self.bg_palette_256.get(idx) {
                            self.bg_selected_256_idx = idx;
                            self.sync_from_256(code);
                            return Some(Some(self.current_color));
                        }
                        return None;
                    }
                    self.sync_from_256(idx as u8);
                    return Some(Some(self.current_color));
                }
                let info_x = gx + 50;
                let info_y = gy + 2;
                if row == info_y + 8 && col >= info_x && col < info_x + 16 {
                    self.current_color = Color::Reset;
                    return Some(Some(Color::Reset));
                }
            }
            ColorPickerTab::TrueColorHsv => {
                if self.derive_from_bg && !self.bg_palette_rgb.is_empty() {
                    let gx = ox + 2;
                    let gy = oy + 2;
                    if col >= gx && col < gx + (16 * 3) && row >= gy && row < gy + 16 {
                        let cell_x = ((col - gx) / 3) as usize;
                        let cell_y = (row - gy) as usize;
                        let idx = cell_y * 16 + cell_x;
                        if let Some(&(r, g, b)) = self.bg_palette_rgb.get(idx) {
                            self.bg_selected_rgb_idx = idx;
                            self.sync_from_rgb(r, g, b);
                            return Some(Some(self.current_color));
                        }
                        return None;
                    }
                    let info_x = gx + 50;
                    let info_y = gy + 2;
                    if row == info_y + 8 && col >= info_x && col < info_x + 16 {
                        self.current_color = Color::Reset;
                        return Some(Some(Color::Reset));
                    }
                    return None;
                }
                let canvas_x = ox + 2;
                let canvas_y = oy + 2;
                let canvas_w = 32u16;
                let canvas_h = 14u16;

                // Click on Sat/Val canvas
                if col >= canvas_x
                    && col < canvas_x + canvas_w
                    && row >= canvas_y
                    && row < canvas_y + canvas_h
                {
                    let dx = (col - canvas_x) as f32;
                    let dy = (row - canvas_y) as f32;
                    self.sat = (dx / (canvas_w.saturating_sub(1) as f32)).clamp(0.0, 1.0);
                    self.val = (1.0 - (dy / (canvas_h.saturating_sub(1) as f32))).clamp(0.0, 1.0);
                    self.sync_from_hsv();
                    return None;
                }

                // Click on vertical Hue slider
                let hue_x = canvas_x + canvas_w + 3;
                let hue_y = canvas_y;
                let hue_w = 3u16;
                let hue_h = 14u16;

                if col >= hue_x && col < hue_x + hue_w && row >= hue_y && row < hue_y + hue_h {
                    let dy = (row - hue_y) as f32;
                    self.hue = ((dy / (hue_h.saturating_sub(1) as f32)) * 360.0).clamp(0.0, 360.0);
                    self.sync_from_hsv();
                    return None;
                }
            }
            ColorPickerTab::HexInput => {
                let start_y = oy + 3;
                let center_x = ox + (inner.width.saturating_sub(44)) / 2;

                // 1. Text input area & action buttons on row start_y + 2
                if row == start_y + 2 {
                    if col >= center_x && col < center_x + 13 {
                        let clicked_idx = (col.saturating_sub(center_x + 2) as usize)
                            .min(self.hex_input.len())
                            .max(1);
                        self.hex_cursor = clicked_idx;
                        self.hex_selected = false;
                        return None;
                    }
                    if col >= center_x + 14 && col < center_x + 24 {
                        self.hex_input = "#".to_string();
                        self.hex_cursor = 1;
                        self.hex_selected = false;
                        return None;
                    }
                    if col >= center_x + 25 && col < center_x + 35 {
                        if let Some(txt) = crate::clipboard::get_clipboard_text() {
                            self.paste_hex(&txt);
                        }
                        return None;
                    }
                    if col >= center_x + 36 && col < center_x + 47 {
                        return Some(Some(self.current_color));
                    }
                }

                // 2. Clicking swatch area commits color
                let swatch_y = start_y + 6;
                if row >= swatch_y && row <= swatch_y + 1 && col >= center_x && col <= center_x + 26
                {
                    return Some(Some(self.current_color));
                }
            }
            ColorPickerTab::ThemePalette => {
                let gx = ox + 2;
                let gy = oy + 2;
                if col >= gx && col < gx + (16 * 3) && row >= gy && row < gy + 16 {
                    let cell_x = ((col - gx) / 3) as usize;
                    let cell_y = (row - gy) as usize;
                    let idx = cell_y * 16 + cell_x;
                    if let Some(&color) = self.theme_palette.get(idx) {
                        self.theme_selected_idx = idx;
                        self.sync_from_theme_swatch(color);
                        return Some(Some(self.current_color));
                    }
                    return None;
                }
                let info_x = gx + 50;
                let info_y = gy + 2;
                if row == info_y + 8 && col >= info_x && col < info_x + 16 {
                    self.current_color = Color::Reset;
                    return Some(Some(Color::Reset));
                }
            }
        }

        // 3. Status badge / footer interaction on bottom row
        let badge_y = oy + inner.height.saturating_sub(1);
        if row == badge_y && col >= ox && col < ox + inner.width {
            let rel_x = (col - ox) as usize;
            match self.tab {
                ColorPickerTab::Palette256 => {
                    if rel_x >= 48 {
                        return Some(None);
                    } else if rel_x >= 34 {
                        self.tab = ColorPickerTab::TrueColorHsv;
                        return None;
                    } else if rel_x >= 18 {
                        return Some(Some(self.current_color));
                    }
                }
                ColorPickerTab::TrueColorHsv => {
                    if rel_x >= 54 {
                        self.tab = ColorPickerTab::HexInput;
                        return None;
                    } else if rel_x >= 38 {
                        return Some(Some(self.current_color));
                    }
                }
                ColorPickerTab::HexInput => {
                    if rel_x >= 56 {
                        self.tab = ColorPickerTab::ThemePalette;
                        self.align_theme_selection_to_current();
                        return None;
                    } else if rel_x >= 40 {
                        return Some(Some(self.current_color));
                    }
                }
                ColorPickerTab::ThemePalette => {
                    if rel_x >= 54 {
                        self.tab = ColorPickerTab::Palette256;
                        return None;
                    } else if rel_x >= 38 {
                        return Some(Some(self.current_color));
                    }
                }
            }
        }

        None
    }

    /// Renders the color picker modal into `buf`.
    pub fn render(
        &self,
        area: Rect,
        styles: &ResolvedThemeStyles,
        buf: &mut Buffer,
    ) -> (Rect, (u16, u16)) {
        let dialog_w = 72;
        let dialog_h = 23;

        let layout = crate::active_modal_layout(crate::ModalLayoutKind::ColorPicker);
        let flags = crate::ModalEvalFlags::default().with_flag(
            "has_checkboxes",
            self.show_apply_to_base || self.shows_derive_checkbox(),
        );
        let geom = super::frame::render_modal_with_layout(
            area,
            dialog_w,
            dialog_h,
            &self.title,
            styles,
            buf,
            &layout,
            &flags,
        );
        let inner = geom.inner_rect;

        // 1. Render Tab Header Bar
        let t1_active = self.tab == ColorPickerTab::Palette256;
        let t2_active = self.tab == ColorPickerTab::TrueColorHsv;
        let t3_active = self.tab == ColorPickerTab::HexInput;
        let t4_active = self.tab == ColorPickerTab::ThemePalette;

        let active_style = styles.selected_tab.add_modifier(Modifier::BOLD);
        let inactive_style = styles.unselected_tab;

        let t1_s = if t1_active {
            active_style
        } else {
            inactive_style
        };
        let t2_s = if t2_active {
            active_style
        } else {
            inactive_style
        };
        let t3_s = if t3_active {
            active_style
        } else {
            inactive_style
        };
        let t4_s = if t4_active {
            active_style
        } else {
            inactive_style
        };

        let t1_text = " [1: 256 Palette] ";
        let t2_text = " [2: TrueColor] ";
        let t3_text = " [3: Hex Code] ";
        let t4_text = " [4: Theme] ";

        let tabs_rect = geom
            .slot("color-tabs")
            .unwrap_or_else(|| Rect::new(inner.x, inner.y, inner.width, 1));
        let t1_x = tabs_rect.x;
        let t2_x = t1_x + t1_text.len() as u16;
        let t3_x = t2_x + t2_text.len() as u16;
        let t4_x = t3_x + t3_text.len() as u16;

        let right_bound = tabs_rect.x + tabs_rect.width;
        if t1_x < right_bound {
            let max_w = (right_bound - t1_x) as usize;
            let clipped: String = t1_text.chars().take(max_w).collect();
            buf.set_string(t1_x, tabs_rect.y, &clipped, t1_s);
        }
        if t2_x < right_bound {
            let max_w = (right_bound - t2_x) as usize;
            let clipped: String = t2_text.chars().take(max_w).collect();
            buf.set_string(t2_x, tabs_rect.y, &clipped, t2_s);
        }
        if t3_x < right_bound {
            let max_w = (right_bound - t3_x) as usize;
            let clipped: String = t3_text.chars().take(max_w).collect();
            buf.set_string(t3_x, tabs_rect.y, &clipped, t3_s);
        }
        if t4_x < right_bound {
            let max_w = (right_bound - t4_x) as usize;
            let clipped: String = t4_text.chars().take(max_w).collect();
            buf.set_string(t4_x, tabs_rect.y, &clipped, t4_s);
        }

        // Divider under tab bar (only fallback if modal-colorpicker.html omitted <hr />)
        if geom.dividers.is_empty() {
            let div_w = inner.width as usize;
            buf.set_string(inner.x, inner.y + 1, "─".repeat(div_w), styles.divider);
        }

        // 2. Render Active Tab View
        match self.tab {
            ColorPickerTab::Palette256 => self.render_palette_view(inner, styles, buf),
            ColorPickerTab::TrueColorHsv => self.render_hsv_view(inner, styles, buf),
            ColorPickerTab::HexInput => self.render_hex_view(inner, styles, buf),
            ColorPickerTab::ThemePalette => self.render_theme_palette_view(inner, styles, buf),
        }

        // 3. Render optional checkboxes inside solved color-checkboxes slot
        let shows_derive = self.shows_derive_checkbox();
        if (self.show_apply_to_base || shows_derive) && inner.height >= 4 {
            if let Some(cb_rect) = geom.slot("color-checkboxes") {
                let cb_row = cb_rect.y;
                let base_mark = if self.apply_to_base { "x" } else { " " };
                let derive_mark = if self.derive_from_bg { "x" } else { " " };
                let base_style = if self.apply_to_base {
                    styles.accent.add_modifier(Modifier::BOLD)
                } else {
                    styles.text
                };
                let derive_style = if self.derive_from_bg {
                    styles.accent.add_modifier(Modifier::BOLD)
                } else {
                    styles.text
                };
                let right_end = cb_rect.x + cb_rect.width;
                if self.show_apply_to_base && shows_derive {
                    let base_text = format!("[{}] Apply to Base (1:Menu) [F2]", base_mark);
                    let derive_text = format!("[{}] Derive From Background [F3]", derive_mark);
                    buf.set_string(cb_rect.x, cb_row, &base_text, base_style);
                    let dx = cb_rect.x + 32;
                    if dx < right_end {
                        let max_w = (right_end - dx) as usize;
                        let clipped: String = derive_text.chars().take(max_w).collect();
                        buf.set_string(dx, cb_row, &clipped, derive_style);
                    }
                } else if self.show_apply_to_base {
                    let cb_text = format!("[{}] Apply to Base (1:Menu)  [F2]", base_mark);
                    let max_w = cb_rect.width.saturating_sub(2) as usize;
                    let clipped: String = cb_text.chars().take(max_w).collect();
                    buf.set_string(cb_rect.x + 1, cb_row, &clipped, base_style);
                } else if shows_derive {
                    let cb_text = format!("[{}] Derive From Background  [F3]", derive_mark);
                    let max_w = cb_rect.width.saturating_sub(2) as usize;
                    let clipped: String = cb_text.chars().take(max_w).collect();
                    buf.set_string(cb_rect.x + 1, cb_row, &clipped, derive_style);
                }
            }
        }

        (inner, (inner.x, inner.y))
    }

    fn render_palette_view(&self, inner: Rect, styles: &ResolvedThemeStyles, buf: &mut Buffer) {
        let grid_x = inner.x + 2;
        let grid_y = inner.y + 2;
        let use_bg = self.derive_from_bg && !self.bg_palette_256.is_empty();

        for row in 0..16u8 {
            for col in 0..16u8 {
                let slot = (row as usize) * 16 + (col as usize);
                let px = grid_x + (col as u16 * 3);
                let py = grid_y + row as u16;

                let (code, is_selected) = if use_bg {
                    let Some(&c) = self.bg_palette_256.get(slot) else {
                        continue;
                    };
                    (c, slot == self.bg_selected_256_idx)
                } else {
                    let c = slot as u8;
                    (c, c == self.selected_256)
                };

                let (cell_str, cell_style) = if is_selected {
                    let (r, g, b) = color_to_rgb(Color::Indexed(code));
                    let lum = (r as u32 * 299 + g as u32 * 587 + b as u32 * 114) / 1000;
                    let fg_color = if lum > 128 {
                        Color::Black
                    } else {
                        Color::White
                    };
                    (
                        " X",
                        Style::default()
                            .fg(fg_color)
                            .bg(Color::Indexed(code))
                            .add_modifier(Modifier::BOLD),
                    )
                } else {
                    (
                        "  ",
                        Style::default().bg(Color::Indexed(code)).fg(Color::Reset),
                    )
                };

                buf.set_string(px, py, cell_str, cell_style);
            }
        }

        // Side preview & status
        let info_x = grid_x + 50;
        let info_y = grid_y + 2;
        let (r, g, b) = color_to_rgb(Color::Indexed(self.selected_256));

        buf.set_string(
            info_x,
            info_y,
            if use_bg { "Swatch (Bg):" } else { "Swatch:" },
            styles.gutter,
        );
        if self.current_color == Color::Reset {
            buf.set_string(
                info_x,
                info_y + 1,
                "[Inherit]",
                styles.shortcut_key.add_modifier(Modifier::BOLD),
            );
            buf.set_string(
                info_x,
                info_y + 3,
                "Index:  -1",
                styles.accent.add_modifier(Modifier::BOLD),
            );
            buf.set_string(info_x, info_y + 4, "Value: Inherit", styles.text);
        } else {
            buf.set_string(
                info_x,
                info_y + 1,
                "████████",
                Style::default().fg(Color::Indexed(self.selected_256)),
            );
            buf.set_string(
                info_x,
                info_y + 3,
                format!("Index: {:3}", self.selected_256),
                styles.accent.add_modifier(Modifier::BOLD),
            );
            buf.set_string(
                info_x,
                info_y + 4,
                format!("Hex: #{r:02x}{g:02x}{b:02x}"),
                styles.text,
            );
            buf.set_string(
                info_x,
                info_y + 5,
                format!("R:{:<3} G:{:<3}", r, g),
                styles.gutter,
            );
            buf.set_string(info_x, info_y + 6, format!("B:{:<3}", b), styles.gutter);
        }

        let btn_inherit = "[ Inherit (-1) ]";
        buf.set_string(
            info_x,
            info_y + 8,
            btn_inherit,
            styles.shortcut_key.add_modifier(Modifier::BOLD),
        );

        // Bottom status hint
        let badge_y = inner.y + inner.height.saturating_sub(1);
        let badge_line = Line::from(vec![
            Span::styled(" [", styles.border),
            if self.current_color == Color::Reset {
                Span::styled("-1", styles.shortcut_key.add_modifier(Modifier::BOLD))
            } else {
                Span::styled("██", Style::default().fg(Color::Indexed(self.selected_256)))
            },
            Span::styled("] ", styles.border),
            Span::styled(
                if self.current_color == Color::Reset {
                    "Inherit (-1)".to_string()
                } else {
                    format!("Color: {:03}", self.selected_256)
                },
                styles.accent.add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "  (Enter: Select | Del: Inherit (-1) | Tab: Modes | Esc: Cancel) ",
                styles.help_text,
            ),
        ]);
        buf.set_line(
            inner.x + 2,
            badge_y,
            &badge_line,
            inner.width.saturating_sub(3),
        );
    }

    /// Renders the 16x16 swatch grid of colors currently utilized in the active theme.
    fn render_theme_palette_view(
        &self,
        inner: Rect,
        styles: &ResolvedThemeStyles,
        buf: &mut Buffer,
    ) {
        let grid_x = inner.x + 2;
        let grid_y = inner.y + 2;

        if self.theme_palette.is_empty() {
            buf.set_string(grid_x, grid_y, "No theme colors available.", styles.gutter);
        } else {
            for row in 0..16u8 {
                for col in 0..16u8 {
                    let slot = (row as usize) * 16 + (col as usize);
                    let Some(&color) = self.theme_palette.get(slot) else {
                        continue;
                    };
                    let px = grid_x + (col as u16 * 3);
                    let py = grid_y + row as u16;
                    let is_selected = slot == self.theme_selected_idx;
                    let (cell_str, cell_style) = if is_selected {
                        let (r, g, b) = color_to_rgb(color);
                        let lum = (r as u32 * 299 + g as u32 * 587 + b as u32 * 114) / 1000;
                        let fg_color = if lum > 128 {
                            Color::Black
                        } else {
                            Color::White
                        };
                        (
                            " X",
                            Style::default()
                                .fg(fg_color)
                                .bg(color)
                                .add_modifier(Modifier::BOLD),
                        )
                    } else {
                        ("  ", Style::default().bg(color).fg(Color::Reset))
                    };
                    buf.set_string(px, py, cell_str, cell_style);
                }
            }
        }

        // Side preview & info panel
        let info_x = grid_x + 50;
        let info_y = grid_y + 2;
        let (r, g, b) = color_to_rgb(self.current_color);

        buf.set_string(info_x, info_y, "Swatch (Theme):", styles.gutter);
        if self.current_color == Color::Reset {
            buf.set_string(
                info_x,
                info_y + 1,
                "[Inherit]",
                styles.shortcut_key.add_modifier(Modifier::BOLD),
            );
            buf.set_string(info_x, info_y + 3, "Value: Inherit", styles.text);
        } else {
            buf.set_string(
                info_x,
                info_y + 1,
                "████████",
                Style::default().fg(self.current_color),
            );
            buf.set_string(
                info_x,
                info_y + 3,
                format!("Hex: #{r:02x}{g:02x}{b:02x}"),
                styles.accent.add_modifier(Modifier::BOLD),
            );
            buf.set_string(
                info_x,
                info_y + 4,
                format!("R:{:<3} G:{:<3}", r, g),
                styles.gutter,
            );
            buf.set_string(info_x, info_y + 5, format!("B:{:<3}", b), styles.gutter);
            let ansi_label = match self.current_color {
                Color::Indexed(c) => format!("ANSI: {:3}", c),
                _ => format!("ANSI: ~{:3}", self.selected_256),
            };
            buf.set_string(info_x, info_y + 6, ansi_label, styles.gutter);
        }

        buf.set_string(
            info_x,
            info_y + 8,
            "[ Inherit (-1) ]",
            styles.shortcut_key.add_modifier(Modifier::BOLD),
        );

        let badge_y = inner.y + inner.height.saturating_sub(1);
        let hint_line = Line::from(vec![
            Span::styled(" [", styles.border),
            Span::styled("██", Style::default().fg(self.current_color)),
            Span::styled("] ", styles.border),
            Span::styled(
                format!("#{r:02x}{g:02x}{b:02x}"),
                styles.accent.add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "  (Arrows: Swatch | Enter: Select | Del: Inherit | Tab: Modes) ",
                styles.help_text,
            ),
        ]);
        buf.set_line(
            inner.x + 2,
            badge_y,
            &hint_line,
            inner.width.saturating_sub(3),
        );
    }

    /// Renders the 16x16 TrueColor swatch grid derived from the background image.
    fn render_rgb_swatch_grid(&self, inner: Rect, styles: &ResolvedThemeStyles, buf: &mut Buffer) {
        let grid_x = inner.x + 2;
        let grid_y = inner.y + 2;

        for row in 0..16u8 {
            for col in 0..16u8 {
                let slot = (row as usize) * 16 + (col as usize);
                let Some(&(r, g, b)) = self.bg_palette_rgb.get(slot) else {
                    continue;
                };
                let px = grid_x + (col as u16 * 3);
                let py = grid_y + row as u16;
                let bg = Color::Rgb(r, g, b);
                let is_selected = slot == self.bg_selected_rgb_idx;
                let (cell_str, cell_style) = if is_selected {
                    let lum = (r as u32 * 299 + g as u32 * 587 + b as u32 * 114) / 1000;
                    let fg_color = if lum > 128 {
                        Color::Black
                    } else {
                        Color::White
                    };
                    (
                        " X",
                        Style::default()
                            .fg(fg_color)
                            .bg(bg)
                            .add_modifier(Modifier::BOLD),
                    )
                } else {
                    ("  ", Style::default().bg(bg).fg(Color::Reset))
                };
                buf.set_string(px, py, cell_str, cell_style);
            }
        }

        // Side preview & info panel
        let info_x = grid_x + 50;
        let info_y = grid_y + 2;
        let (r, g, b) = color_to_rgb(self.current_color);

        buf.set_string(info_x, info_y, "Swatch (Bg):", styles.gutter);
        if self.current_color == Color::Reset {
            buf.set_string(
                info_x,
                info_y + 1,
                "[Inherit]",
                styles.shortcut_key.add_modifier(Modifier::BOLD),
            );
            buf.set_string(info_x, info_y + 3, "Value: Inherit", styles.text);
        } else {
            buf.set_string(
                info_x,
                info_y + 1,
                "████████",
                Style::default().fg(self.current_color),
            );
            buf.set_string(
                info_x,
                info_y + 3,
                format!("Hex: #{r:02x}{g:02x}{b:02x}"),
                styles.accent.add_modifier(Modifier::BOLD),
            );
            buf.set_string(
                info_x,
                info_y + 4,
                format!("R:{:<3} G:{:<3}", r, g),
                styles.gutter,
            );
            buf.set_string(info_x, info_y + 5, format!("B:{:<3}", b), styles.gutter);
            buf.set_string(
                info_x,
                info_y + 6,
                format!("ANSI: ~{:3}", self.selected_256),
                styles.gutter,
            );
        }

        buf.set_string(
            info_x,
            info_y + 8,
            "[ Inherit (-1) ]",
            styles.shortcut_key.add_modifier(Modifier::BOLD),
        );

        let badge_y = inner.y + inner.height.saturating_sub(1);
        let hint_line = Line::from(vec![
            Span::styled(" [", styles.border),
            Span::styled("██", Style::default().fg(self.current_color)),
            Span::styled("] ", styles.border),
            Span::styled(
                format!("#{r:02x}{g:02x}{b:02x}"),
                styles.accent.add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "  (Arrows: Swatch | Enter: Select | Del: Inherit | Tab: Modes) ",
                styles.help_text,
            ),
        ]);
        buf.set_line(
            inner.x + 2,
            badge_y,
            &hint_line,
            inner.width.saturating_sub(3),
        );
    }

    fn render_hsv_view(&self, inner: Rect, styles: &ResolvedThemeStyles, buf: &mut Buffer) {
        if self.derive_from_bg && !self.bg_palette_rgb.is_empty() {
            self.render_rgb_swatch_grid(inner, styles, buf);
            return;
        }
        let canvas_x = inner.x + 2;
        let canvas_y = inner.y + 2;
        let canvas_w = 32u16;
        let canvas_h = 14u16;

        // 1. Render Saturation x Value canvas with half-blocks (28 vertical resolution steps)
        let cur_cx =
            ((self.sat * (canvas_w.saturating_sub(1) as f32)).round() as u16).min(canvas_w - 1);
        let cur_step = (((1.0 - self.val) * 27.0).round() as u16).min(27);
        let cur_cy = cur_step / 2;

        for cy in 0..canvas_h {
            for cx in 0..canvas_w {
                let px = canvas_x + cx;
                let py = canvas_y + cy;

                let s = cx as f32 / (canvas_w.saturating_sub(1) as f32);
                let v_top = 1.0 - ((cy * 2) as f32 / 27.0);
                let v_bot = 1.0 - ((cy * 2 + 1) as f32 / 27.0);

                let (rt, gt, bt) = hsv_to_rgb(self.hue, s, v_top.clamp(0.0, 1.0));
                let (rb, gb, bb) = hsv_to_rgb(self.hue, s, v_bot.clamp(0.0, 1.0));

                let fg_c = Color::Rgb(rt, gt, bt);
                let bg_c = Color::Rgb(rb, gb, bb);

                if cx == cur_cx && cy == cur_cy {
                    // Contrasting crosshair cursor
                    let (r_cur, g_cur, b_cur) = color_to_rgb(self.current_color);
                    let lum = (r_cur as u32 * 299 + g_cur as u32 * 587 + b_cur as u32 * 114) / 1000;
                    let cursor_fg = if lum > 128 {
                        Color::Black
                    } else {
                        Color::White
                    };
                    buf.set_string(
                        px,
                        py,
                        "+",
                        Style::default()
                            .fg(cursor_fg)
                            .bg(bg_c)
                            .add_modifier(Modifier::BOLD),
                    );
                } else {
                    buf.set_string(px, py, "▀", Style::default().fg(fg_c).bg(bg_c));
                }
            }
        }

        // 2. Render Vertical Hue Slider
        let hue_x = canvas_x + canvas_w + 3;
        let hue_y = canvas_y;
        let hue_w = 3u16;
        let hue_h = 14u16;

        let cur_hue_step = ((self.hue / 360.0) * 27.0).round() as u16;
        let cur_hue_row = (cur_hue_step / 2).min(hue_h - 1);

        for hy in 0..hue_h {
            let h_top = ((hy * 2) as f32 / 27.0) * 360.0;
            let h_bot = ((hy * 2 + 1) as f32 / 27.0) * 360.0;

            let (rt, gt, bt) = hsv_to_rgb(h_top, 1.0, 1.0);
            let (rb, gb, bb) = hsv_to_rgb(h_bot, 1.0, 1.0);

            let style = Style::default()
                .fg(Color::Rgb(rt, gt, bt))
                .bg(Color::Rgb(rb, gb, bb));

            for hx in 0..hue_w {
                buf.set_string(hue_x + hx, hue_y + hy, "▀", style);
            }

            if hy == cur_hue_row {
                buf.set_string(
                    hue_x + hue_w,
                    hue_y + hy,
                    "◀",
                    styles.accent.add_modifier(Modifier::BOLD),
                );
            }
        }

        // 3. Render Color Info Panel
        let (r, g, b) = color_to_rgb(self.current_color);
        let info_x = hue_x + hue_w + 3;
        let info_y = canvas_y;

        buf.set_string(info_x, info_y, "Selected Swatch:", styles.gutter);
        buf.set_string(
            info_x,
            info_y + 1,
            "████████████",
            Style::default().fg(self.current_color),
        );
        buf.set_string(
            info_x,
            info_y + 2,
            "████████████",
            Style::default().fg(self.current_color),
        );

        buf.set_string(
            info_x,
            info_y + 4,
            format!("Hex:  #{r:02x}{g:02x}{b:02x}"),
            styles.accent.add_modifier(Modifier::BOLD),
        );
        buf.set_string(
            info_x,
            info_y + 5,
            format!("R:{:<3} G:{:<3} B:{:<3}", r, g, b),
            styles.text,
        );
        buf.set_string(
            info_x,
            info_y + 7,
            format!("Hue: {:>3.0}°", self.hue),
            styles.gutter,
        );
        buf.set_string(
            info_x,
            info_y + 8,
            format!("Sat: {:>3.0}%", self.sat * 100.0),
            styles.gutter,
        );
        buf.set_string(
            info_x,
            info_y + 9,
            format!("Val: {:>3.0}%", self.val * 100.0),
            styles.gutter,
        );
        buf.set_string(
            info_x,
            info_y + 11,
            format!("ANSI: ~{:3}", self.selected_256),
            styles.gutter,
        );

        // Bottom status line
        let badge_y = inner.y + inner.height.saturating_sub(1);
        let hint_line = Line::from(vec![
            Span::styled(" [", styles.border),
            Span::styled("██", Style::default().fg(self.current_color)),
            Span::styled("] ", styles.border),
            Span::styled(
                format!("#{r:02x}{g:02x}{b:02x}"),
                styles.accent.add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "  (Arrows: S/V | [/]: Hue | Enter: Select | Del: Inherit | Tab: Modes) ",
                styles.help_text,
            ),
        ]);
        buf.set_line(
            inner.x + 2,
            badge_y,
            &hint_line,
            inner.width.saturating_sub(3),
        );
    }

    fn render_hex_view(&self, inner: Rect, styles: &ResolvedThemeStyles, buf: &mut Buffer) {
        let center_x = inner.x + (inner.width.saturating_sub(44)) / 2;
        let start_y = inner.y + 3;

        buf.set_string(
            center_x,
            start_y,
            "Enter 24-bit TrueColor Hex Code:",
            styles.accent.add_modifier(Modifier::BOLD),
        );

        buf.set_string(center_x, start_y + 2, "[ ", styles.border);

        let chars: Vec<char> = self.hex_input.chars().collect();
        for slot in 0..8 {
            let col = center_x + 2 + slot as u16;
            let ch = if slot < chars.len() { chars[slot] } else { ' ' };

            let style = if self.hex_selected {
                if slot < chars.len() {
                    styles
                        .input_box
                        .add_modifier(Modifier::REVERSED | Modifier::BOLD)
                } else {
                    styles.input_box
                }
            } else if slot == self.hex_cursor {
                styles
                    .input_box
                    .add_modifier(Modifier::REVERSED | Modifier::BOLD)
            } else {
                styles.input_box.add_modifier(Modifier::BOLD)
            };

            buf.set_string(col, start_y + 2, ch.to_string(), style);
        }

        buf.set_string(center_x + 10, start_y + 2, " ]", styles.border);

        // Action buttons
        buf.set_string(
            center_x + 14,
            start_y + 2,
            "[ Clear ]",
            styles.modal_cancel_button.add_modifier(Modifier::BOLD),
        );
        buf.set_string(
            center_x + 25,
            start_y + 2,
            "[ Paste ]",
            styles.shortcut_key.add_modifier(Modifier::BOLD),
        );
        buf.set_string(
            center_x + 36,
            start_y + 2,
            "[ Select ]",
            styles.modal_yes_button.add_modifier(Modifier::BOLD),
        );

        let (r, g, b) = color_to_rgb(self.current_color);
        buf.set_string(
            center_x,
            start_y + 5,
            "Color Preview Swatch:",
            styles.gutter,
        );
        buf.set_string(
            center_x,
            start_y + 6,
            "██████████████████████████",
            Style::default().fg(self.current_color),
        );
        buf.set_string(
            center_x,
            start_y + 7,
            "██████████████████████████",
            Style::default().fg(self.current_color),
        );

        buf.set_string(
            center_x,
            start_y + 9,
            format!("RGB Channels:  Red: {:3}  Green: {:3}  Blue: {:3}", r, g, b),
            styles.text,
        );
        buf.set_string(
            center_x,
            start_y + 11,
            format!("Nearest ANSI 256 Index:  {}", self.selected_256),
            styles.gutter,
        );

        // Bottom status line
        let badge_y = inner.y + inner.height.saturating_sub(1);
        let hint_line = Line::from(vec![
            Span::styled(" [", styles.border),
            Span::styled("██", Style::default().fg(self.current_color)),
            Span::styled("] ", styles.border),
            Span::styled(
                format!("#{r:02x}{g:02x}{b:02x}"),
                styles.accent.add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "  (Type 0-9/A-F | Del: Inherit | Click box to edit | Enter: Select) ",
                styles.help_text,
            ),
        ]);
        buf.set_line(
            inner.x + 2,
            badge_y,
            &hint_line,
            inner.width.saturating_sub(3),
        );
    }
}

/// Formats a [`Color`] returned by [`ColorPickerModal`] into its canonical
/// BashMenu color code string for insertion into text/YAML files:
/// - `Color::Indexed(n)` → `"{n}"` (e.g. `"196"`)
/// - `Color::Rgb(r, g, b)` → `"#{r:02x}{g:02x}{b:02x}"` (e.g. `"#ff5500"`)
/// - `Color::Reset` → `"-1"`
/// - Named ANSI colors → canonical 0..=15 index string
pub fn format_picker_color_code(color: Color) -> String {
    match color {
        Color::Reset => "-1".to_string(),
        Color::Indexed(code) => code.to_string(),
        Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
        Color::Black => "0".to_string(),
        Color::Red => "1".to_string(),
        Color::Green => "2".to_string(),
        Color::Yellow => "3".to_string(),
        Color::Blue => "4".to_string(),
        Color::Magenta => "5".to_string(),
        Color::Cyan => "6".to_string(),
        Color::Gray => "7".to_string(),
        Color::DarkGray => "8".to_string(),
        Color::LightRed => "9".to_string(),
        Color::LightGreen => "10".to_string(),
        Color::LightYellow => "11".to_string(),
        Color::LightBlue => "12".to_string(),
        Color::LightMagenta => "13".to_string(),
        Color::LightCyan => "14".to_string(),
        Color::White => "15".to_string(),
    }
}

/// Normalizes named ANSI `Color::Black..=Color::White` variants to canonical
/// `Color::Indexed(0..=15)` so theme swatches match [`ColorPickerModal`] indices.
fn normalize_swatch_color(color: Color) -> Option<Color> {
    match color {
        Color::Reset => None,
        Color::Indexed(c) => Some(Color::Indexed(c)),
        Color::Rgb(r, g, b) => Some(Color::Rgb(r, g, b)),
        Color::Black => Some(Color::Indexed(0)),
        Color::Red => Some(Color::Indexed(1)),
        Color::Green => Some(Color::Indexed(2)),
        Color::Yellow => Some(Color::Indexed(3)),
        Color::Blue => Some(Color::Indexed(4)),
        Color::Magenta => Some(Color::Indexed(5)),
        Color::Cyan => Some(Color::Indexed(6)),
        Color::Gray => Some(Color::Indexed(7)),
        Color::DarkGray => Some(Color::Indexed(8)),
        Color::LightRed => Some(Color::Indexed(9)),
        Color::LightGreen => Some(Color::Indexed(10)),
        Color::LightYellow => Some(Color::Indexed(11)),
        Color::LightBlue => Some(Color::Indexed(12)),
        Color::LightMagenta => Some(Color::Indexed(13)),
        Color::LightCyan => Some(Color::Indexed(14)),
        Color::White => Some(Color::Indexed(15)),
    }
}

/// Recursively collects concrete (non-inherit) colors from a JSON theme value.
fn collect_colors_from_json(
    val: &serde_json::Value,
    seen: &mut std::collections::HashSet<Color>,
    out: &mut Vec<Color>,
) {
    match val {
        serde_json::Value::Object(map) => {
            for v in map.values() {
                collect_colors_from_json(v, seen, out);
            }
        }
        serde_json::Value::Array(arr) => {
            for item in arr {
                collect_colors_from_json(item, seen, out);
            }
        }
        _ => {
            if let Some(raw) =
                crate::style::parse_color_value_with_tier(val, crate::style::ColorTier::TrueColor)
            {
                if let Some(norm) = normalize_swatch_color(raw) {
                    if seen.insert(norm) {
                        out.push(norm);
                    }
                }
            }
        }
    }
}

/// Collects all unique concrete colors defined in `theme` across its primary
/// palette (`colors_256` / `colors_16` / `colors_8`) and all nested activity
/// override maps, skipping `-1` / inherit values and sorting visually
/// (grayscale dark-to-light, then chromatic by hue bucket and luminance).
pub fn collect_theme_colors(theme: &bashmenu_core::Theme) -> Vec<Color> {
    let mut seen = std::collections::HashSet::new();
    let mut colors = Vec::new();

    let palette_map = theme
        .colors_256
        .as_ref()
        .or(theme.colors_16.as_ref())
        .or(theme.colors_8.as_ref());
    if let Some(map) = palette_map {
        for v in map.values() {
            collect_colors_from_json(v, &mut seen, &mut colors);
        }
    }

    // Include static gradient endpoint colors when the theme uses an active gradient background
    if let Some(grad) = crate::wallpaper::active_gradient_config(theme) {
        for spec in [&grad.start, &grad.end] {
            let val = serde_json::Value::String(spec.clone());
            collect_colors_from_json(&val, &mut seen, &mut colors);
        }
    }

    colors.sort_by_key(|&c| {
        let (r, g, b) = color_to_rgb(c);
        let (h, s, _v) = rgb_to_hsv(r, g, b);
        let lum = (r as u32 * 299 + g as u32 * 587 + b as u32 * 114) / 1000;
        let is_chromatic = u8::from(s >= 0.08);
        let hue_bucket = if is_chromatic == 1 {
            ((h / 15.0).floor() as u16) % 24
        } else {
            0
        };
        (is_chromatic, hue_bucket, lum, r, g, b)
    });
    colors
}

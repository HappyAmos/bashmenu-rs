//! Interactive background wallpaper configuration modal dialog.
//!
//! Provides configuration for wallpaper image paths, opacity blending, scaling
//! modes (cover, stretch, fit, center, tile), rendering modes (halfblock and
//! quarterblock), color clustering, and palette quantization.

use crate::style::ResolvedThemeStyles;
use crate::text_input::TextInput;
use bashmenu_core::{t, GradientConfig, WallpaperConfig};
use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Focusable interactive control fields in the background configuration modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundFocus {
    /// Wallpaper file path text input
    Image,
    /// Launch file picker browser button
    Browse,
    /// Opacity factor text input (0.0 to 1.0)
    Opacity,
    /// Wallpaper scaling algorithm selector
    Scaling,
    /// Rendering mode selector (halfblock vs quarterblock)
    Mode,
    /// Color clustering distance text input (0 to 128)
    Clustering,
    /// Palette color quantization step text input (1 to 256)
    Quantization,
    /// Text-mode fallback mode selector (same / none / custom / gradient)
    FallbackMode,
    /// Custom fallback image path text input
    FallbackImage,
    /// Launch file picker browser for fallback image
    BrowseFallback,
    /// Apply and save wallpaper settings button
    Apply,
    /// Remove background wallpaper button
    Remove,
    /// Cancel and discard changes button
    Cancel,
}

impl BackgroundFocus {
    /// Ordered sequence of all focusable controls for tab navigation.
    const ALL: [BackgroundFocus; 13] = [
        BackgroundFocus::Image,
        BackgroundFocus::Browse,
        BackgroundFocus::Opacity,
        BackgroundFocus::Scaling,
        BackgroundFocus::Mode,
        BackgroundFocus::Clustering,
        BackgroundFocus::Quantization,
        BackgroundFocus::FallbackMode,
        BackgroundFocus::FallbackImage,
        BackgroundFocus::BrowseFallback,
        BackgroundFocus::Apply,
        BackgroundFocus::Remove,
        BackgroundFocus::Cancel,
    ];

    /// Advances to the next focusable control.
    pub fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|&f| f == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    /// Moves to the previous focusable control.
    pub fn prev(self) -> Self {
        let idx = Self::ALL.iter().position(|&f| f == self).unwrap_or(0);
        if idx == 0 {
            Self::ALL[Self::ALL.len() - 1]
        } else {
            Self::ALL[idx - 1]
        }
    }
}

/// Resulting user action produced by the background configuration dialog.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum BackgroundConfigAction {
    /// Dialog remains open without external action
    None,
    /// Request to open the filesystem file picker browser
    Browse,
    /// Request to open the filesystem file picker browser for the fallback image
    BrowseFallback,
    /// Confirmed configuration changes to apply to the active theme
    Apply(WallpaperConfig),
    /// Request to remove the background wallpaper completely
    Remove,
    /// Cancel and close dialog without making changes
    Cancel,
}

/// Available wallpaper scaling algorithms.
pub const SCALING_OPTIONS: [(&str, &str); 5] = [
    ("cover", "cover (fill window)"),
    ("stretch", "stretch (exact fit)"),
    ("fit", "fit (proportional)"),
    ("center", "center (original size)"),
    ("tile", "tile (repeat pattern)"),
];

/// Available wallpaper rendering modes.
pub const MODE_OPTIONS: [(&str, &str); 2] = [
    ("halfblock", "halfblock (▀▄ dual-pixel)"),
    ("quarterblock", "quarterblock (▖▗ quad-pixel)"),
];

/// Available non-Kitty / non-framebuffer text-mode fallback modes.
pub const FALLBACK_MODE_OPTIONS: [(&str, &str); 4] = [
    ("same", "Same Image"),
    ("none", "None (Solid BG)"),
    ("custom", "Custom Image"),
    ("gradient", "Gradient"),
];

/// Interactive modal dialog for configuring wallpaper image and background
/// options.
#[derive(Debug, Clone)]
pub struct BackgroundConfigModal {
    /// Dialog title header
    pub title: String,
    /// Currently focused control
    pub focus: BackgroundFocus,
    /// Text input buffer for image file path
    pub image_input: TextInput,
    /// Text input buffer for opacity (0.0 to 1.0)
    pub opacity_input: TextInput,
    /// Selected scaling mode index into `SCALING_OPTIONS`
    pub scaling_idx: usize,
    /// Selected rendering mode index into `MODE_OPTIONS`
    pub mode_idx: usize,
    /// Text input buffer for color clustering threshold
    pub clustering_input: TextInput,
    /// Text input buffer for palette quantization step
    pub quantization_input: TextInput,
    /// Selected fallback mode index into `FALLBACK_MODE_OPTIONS`
    pub fallback_mode_idx: usize,
    /// Text input buffer for custom text-mode fallback image path
    pub fallback_image_input: TextInput,
    /// Preserved primary background type from existing config
    preserved_background_type: Option<String>,
    /// Preserved gradient configuration from existing config
    preserved_gradient: Option<GradientConfig>,
    /// Preserved background renderer preference (`pixel` / `ansi` / `auto`)
    preserved_renderer: Option<String>,
}

impl BackgroundConfigModal {
    /// Creates a new background configuration modal pre-populated from
    /// `WallpaperConfig`.
    pub fn new(current_config: Option<&WallpaperConfig>) -> Self {
        let default_cfg = WallpaperConfig::default();
        let cfg = current_config.unwrap_or(&default_cfg);

        let initial_img = cfg.image.as_deref().unwrap_or("");
        let initial_op = format!("{:.2}", cfg.opacity.clamp(0.0, 1.0));
        let cur_scaling = cfg.scaling.to_lowercase();
        let scaling_idx = SCALING_OPTIONS
            .iter()
            .position(|(val, _)| *val == cur_scaling)
            .unwrap_or(0);

        let cur_mode = cfg.mode.as_deref().unwrap_or("halfblock").to_lowercase();
        let mode_idx = MODE_OPTIONS
            .iter()
            .position(|(val, _)| *val == cur_mode)
            .unwrap_or(0);

        let initial_clustering = format!("{}", cfg.clustering);
        let initial_quantization = format!("{}", cfg.quantization.max(1));

        let (fallback_mode_idx, initial_fallback_img) =
            match cfg.fallback_image.as_deref().map(str::trim) {
                None | Some("") => (0, ""),
                Some(s) if s.eq_ignore_ascii_case("none") => (1, ""),
                Some(s) if s.eq_ignore_ascii_case("gradient") => (3, ""),
                Some(custom_path) => (2, custom_path),
            };

        Self {
            title: t!("themeedit.bg_config_title"),
            focus: BackgroundFocus::Image,
            image_input: TextInput::new(initial_img),
            opacity_input: TextInput::new(&initial_op),
            scaling_idx,
            mode_idx,
            clustering_input: TextInput::new(&initial_clustering),
            quantization_input: TextInput::new(&initial_quantization),
            fallback_mode_idx,
            fallback_image_input: TextInput::new(initial_fallback_img),
            preserved_background_type: cfg.background_type.clone(),
            preserved_gradient: cfg.gradient.clone(),
            preserved_renderer: cfg.renderer.clone(),
        }
    }

    /// Sets the initial focus control field for the modal dialog.
    pub fn with_focus(mut self, focus: BackgroundFocus) -> Self {
        self.focus = focus;
        self
    }

    /// Returns the currently focused interactive control field.
    pub fn focus(&self) -> BackgroundFocus {
        self.focus
    }

    /// Sets the wallpaper image file path input value.
    pub fn set_image_path(&mut self, path: &str) {
        self.image_input.set_text(path);
    }

    /// Sets the custom fallback image path and switches fallback mode to `Custom Image`.
    pub fn set_fallback_image_path(&mut self, path: &str) {
        self.fallback_image_input.set_text(path);
        self.fallback_mode_idx = 2;
    }

    /// Cycle to the next fallback mode option.
    pub fn next_fallback_mode(&mut self) {
        self.fallback_mode_idx = (self.fallback_mode_idx + 1) % FALLBACK_MODE_OPTIONS.len();
    }

    /// Cycle to the previous fallback mode option.
    pub fn prev_fallback_mode(&mut self) {
        if self.fallback_mode_idx == 0 {
            self.fallback_mode_idx = FALLBACK_MODE_OPTIONS.len() - 1;
        } else {
            self.fallback_mode_idx -= 1;
        }
    }

    /// Cycle to the next scaling option.
    pub fn next_scaling(&mut self) {
        self.scaling_idx = (self.scaling_idx + 1) % SCALING_OPTIONS.len();
    }

    /// Cycle to the previous scaling option.
    pub fn prev_scaling(&mut self) {
        if self.scaling_idx == 0 {
            self.scaling_idx = SCALING_OPTIONS.len() - 1;
        } else {
            self.scaling_idx -= 1;
        }
    }

    /// Cycle to the next rendering mode option.
    pub fn next_mode(&mut self) {
        self.mode_idx = (self.mode_idx + 1) % MODE_OPTIONS.len();
    }

    /// Cycle to the previous rendering mode option.
    pub fn prev_mode(&mut self) {
        if self.mode_idx == 0 {
            self.mode_idx = MODE_OPTIONS.len() - 1;
        } else {
            self.mode_idx -= 1;
        }
    }

    /// Constructs the final `WallpaperConfig` based on the dialog's current
    /// inputs.
    pub fn build_config(&self) -> WallpaperConfig {
        let img = self.image_input.as_string().trim().to_string();
        let opacity = self
            .opacity_input
            .as_string()
            .trim()
            .parse::<f32>()
            .unwrap_or(0.85)
            .clamp(0.0, 1.0);
        let scaling = SCALING_OPTIONS[self.scaling_idx].0.to_string();
        let mode = Some(MODE_OPTIONS[self.mode_idx].0.to_string());
        let clustering = self
            .clustering_input
            .as_string()
            .trim()
            .parse::<usize>()
            .unwrap_or(0);
        let quantization = self
            .quantization_input
            .as_string()
            .trim()
            .parse::<usize>()
            .unwrap_or(1)
            .max(1);

        let fallback_image = match FALLBACK_MODE_OPTIONS[self.fallback_mode_idx].0 {
            "none" => Some("none".to_string()),
            "gradient" => Some("gradient".to_string()),
            "custom" => {
                let fb = self.fallback_image_input.as_string().trim().to_string();
                if fb.is_empty() {
                    None
                } else {
                    Some(fb)
                }
            }
            _ => None, // "same"
        };

        let gradient = if fallback_image.as_deref() == Some("gradient") {
            Some(self.preserved_gradient.clone().unwrap_or_default())
        } else {
            self.preserved_gradient.clone()
        };

        let background_type = if !img.is_empty() {
            Some("image".to_string())
        } else {
            self.preserved_background_type.clone()
        };

        WallpaperConfig {
            enabled: !img.is_empty() || background_type.as_deref() == Some("gradient"),
            background_type,
            image: if img.is_empty() { None } else { Some(img) },
            fallback_image,
            gradient,
            opacity,
            scaling,
            clustering,
            quantization,
            mode,
            renderer: self.preserved_renderer.clone(),
        }
    }

    /// Handles keyboard input with explicit modifier keys.
    pub fn handle_key_with_modifiers(
        &mut self,
        code: KeyCode,
        modifiers: KeyModifiers,
    ) -> BackgroundConfigAction {
        let is_shift = modifiers.contains(KeyModifiers::SHIFT);
        let is_ctrl = modifiers.contains(KeyModifiers::CONTROL);

        if is_ctrl {
            match code {
                KeyCode::Char('s') | KeyCode::Char('S') => {
                    return BackgroundConfigAction::Apply(self.build_config());
                }
                _ => {}
            }
        }

        match code {
            KeyCode::Esc => BackgroundConfigAction::Cancel,
            KeyCode::Tab => {
                self.focus = if is_shift {
                    self.focus.prev()
                } else {
                    self.focus.next()
                };
                BackgroundConfigAction::None
            }
            KeyCode::BackTab => {
                self.focus = self.focus.prev();
                BackgroundConfigAction::None
            }
            KeyCode::Down => {
                self.focus = self.focus.next();
                BackgroundConfigAction::None
            }
            KeyCode::Up => {
                self.focus = self.focus.prev();
                BackgroundConfigAction::None
            }
            KeyCode::Left => match self.focus {
                BackgroundFocus::Scaling => {
                    self.prev_scaling();
                    BackgroundConfigAction::None
                }
                BackgroundFocus::Mode => {
                    self.prev_mode();
                    BackgroundConfigAction::None
                }
                BackgroundFocus::FallbackMode => {
                    self.prev_fallback_mode();
                    BackgroundConfigAction::None
                }
                BackgroundFocus::Image => {
                    self.image_input.handle_key_with_modifiers(code, modifiers);
                    BackgroundConfigAction::None
                }
                BackgroundFocus::FallbackImage => {
                    self.fallback_image_input
                        .handle_key_with_modifiers(code, modifiers);
                    BackgroundConfigAction::None
                }
                BackgroundFocus::Opacity => {
                    self.opacity_input
                        .handle_key_with_modifiers(code, modifiers);
                    BackgroundConfigAction::None
                }
                BackgroundFocus::Clustering => {
                    self.clustering_input
                        .handle_key_with_modifiers(code, modifiers);
                    BackgroundConfigAction::None
                }
                BackgroundFocus::Quantization => {
                    self.quantization_input
                        .handle_key_with_modifiers(code, modifiers);
                    BackgroundConfigAction::None
                }
                _ => BackgroundConfigAction::None,
            },
            KeyCode::Right => match self.focus {
                BackgroundFocus::Scaling => {
                    self.next_scaling();
                    BackgroundConfigAction::None
                }
                BackgroundFocus::Mode => {
                    self.next_mode();
                    BackgroundConfigAction::None
                }
                BackgroundFocus::FallbackMode => {
                    self.next_fallback_mode();
                    BackgroundConfigAction::None
                }
                BackgroundFocus::Image => {
                    self.image_input.handle_key_with_modifiers(code, modifiers);
                    BackgroundConfigAction::None
                }
                BackgroundFocus::FallbackImage => {
                    self.fallback_image_input
                        .handle_key_with_modifiers(code, modifiers);
                    BackgroundConfigAction::None
                }
                BackgroundFocus::Opacity => {
                    self.opacity_input
                        .handle_key_with_modifiers(code, modifiers);
                    BackgroundConfigAction::None
                }
                BackgroundFocus::Clustering => {
                    self.clustering_input
                        .handle_key_with_modifiers(code, modifiers);
                    BackgroundConfigAction::None
                }
                BackgroundFocus::Quantization => {
                    self.quantization_input
                        .handle_key_with_modifiers(code, modifiers);
                    BackgroundConfigAction::None
                }
                _ => BackgroundConfigAction::None,
            },
            KeyCode::Enter => match self.focus {
                BackgroundFocus::Browse => BackgroundConfigAction::Browse,
                BackgroundFocus::BrowseFallback => {
                    self.fallback_mode_idx = 2;
                    BackgroundConfigAction::BrowseFallback
                }
                BackgroundFocus::Apply => BackgroundConfigAction::Apply(self.build_config()),
                BackgroundFocus::Remove => BackgroundConfigAction::Remove,
                BackgroundFocus::Cancel => BackgroundConfigAction::Cancel,
                BackgroundFocus::Scaling => {
                    self.next_scaling();
                    BackgroundConfigAction::None
                }
                BackgroundFocus::Mode => {
                    self.next_mode();
                    BackgroundConfigAction::None
                }
                BackgroundFocus::FallbackMode => {
                    self.next_fallback_mode();
                    BackgroundConfigAction::None
                }
                _ => BackgroundConfigAction::Apply(self.build_config()),
            },
            KeyCode::Char(' ') => match self.focus {
                BackgroundFocus::Browse => BackgroundConfigAction::Browse,
                BackgroundFocus::BrowseFallback => {
                    self.fallback_mode_idx = 2;
                    BackgroundConfigAction::BrowseFallback
                }
                BackgroundFocus::Apply => BackgroundConfigAction::Apply(self.build_config()),
                BackgroundFocus::Remove => BackgroundConfigAction::Remove,
                BackgroundFocus::Cancel => BackgroundConfigAction::Cancel,
                BackgroundFocus::Scaling => {
                    self.next_scaling();
                    BackgroundConfigAction::None
                }
                BackgroundFocus::Mode => {
                    self.next_mode();
                    BackgroundConfigAction::None
                }
                BackgroundFocus::FallbackMode => {
                    self.next_fallback_mode();
                    BackgroundConfigAction::None
                }
                BackgroundFocus::Image => {
                    self.image_input.handle_key_with_modifiers(code, modifiers);
                    BackgroundConfigAction::None
                }
                BackgroundFocus::FallbackImage => {
                    self.fallback_mode_idx = 2;
                    self.fallback_image_input
                        .handle_key_with_modifiers(code, modifiers);
                    BackgroundConfigAction::None
                }
                _ => BackgroundConfigAction::None,
            },
            _ => {
                match self.focus {
                    BackgroundFocus::Image => {
                        self.image_input.handle_key_with_modifiers(code, modifiers);
                    }
                    BackgroundFocus::FallbackImage => {
                        self.fallback_mode_idx = 2;
                        self.fallback_image_input
                            .handle_key_with_modifiers(code, modifiers);
                    }
                    BackgroundFocus::Opacity => {
                        self.opacity_input
                            .handle_key_with_modifiers(code, modifiers);
                    }
                    BackgroundFocus::Clustering => {
                        self.clustering_input
                            .handle_key_with_modifiers(code, modifiers);
                    }
                    BackgroundFocus::Quantization => {
                        self.quantization_input
                            .handle_key_with_modifiers(code, modifiers);
                    }
                    _ => {}
                }
                BackgroundConfigAction::None
            }
        }
    }

    /// Handles keyboard input without explicit modifiers.
    pub fn handle_key(&mut self, code: KeyCode) -> BackgroundConfigAction {
        self.handle_key_with_modifiers(code, KeyModifiers::NONE)
    }

    /// Handles mouse clicks on dialog controls.
    pub fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) -> BackgroundConfigAction {
        let (inner_area, dialog_w, dialog_h) = self.compute_layout(area);
        let layout = crate::active_modal_layout(crate::ModalLayoutKind::Background);
        let flags = crate::ModalEvalFlags::default();
        let geom = super::frame::solve_modal_in_area(area, dialog_w, dialog_h, &layout, &flags);

        if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
            let row = mouse.row;
            let col = mouse.column;

            if super::frame::is_window_close_button_clicked(geom.window_rect, row, col) {
                return BackgroundConfigAction::Cancel;
            }

            let img_rect = geom.slot("bg-image").unwrap_or_else(|| {
                Rect::new(
                    inner_area.x + 2,
                    inner_area.y + 1,
                    inner_area.width.saturating_sub(4),
                    2,
                )
            });
            let y_start = img_rect.y;
            let left_x = img_rect.x;
            let avail_w = img_rect.width as usize;
            let col_w = (avail_w.saturating_sub(2)) / 2;
            let col2_x = left_x + col_w as u16 + 2;

            let op_rect = geom
                .slot("bg-opacity")
                .unwrap_or_else(|| Rect::new(left_x, y_start + 2, col_w as u16, 2));
            let sc_rect = geom
                .slot("bg-scaling")
                .unwrap_or_else(|| Rect::new(col2_x, y_start + 2, col_w as u16, 2));
            let md_rect = geom
                .slot("bg-mode")
                .unwrap_or_else(|| Rect::new(left_x, y_start + 4, col_w as u16, 2));
            let cl_rect = geom
                .slot("bg-clustering")
                .unwrap_or_else(|| Rect::new(col2_x, y_start + 4, col_w as u16, 2));
            let qu_rect = geom
                .slot("bg-quantization")
                .unwrap_or_else(|| Rect::new(left_x, y_start + 6, col_w as u16, 2));
            let fbm_rect = geom
                .slot("bg-fallback-mode")
                .unwrap_or_else(|| Rect::new(col2_x, y_start + 6, col_w as u16, 2));
            let fbi_rect = geom
                .slot("bg-fallback-image")
                .unwrap_or_else(|| Rect::new(left_x, y_start + 8, img_rect.width, 2));

            let browse_btn = t!("themeedit.bg_btn_browse");
            let browse_w = UnicodeWidthStr::width(browse_btn.as_str()) as u16;

            // Row 0-1: Wallpaper Image Input + Browse button
            if row == img_rect.y + 1 && col >= img_rect.x && col < img_rect.x + img_rect.width {
                let browse_x = img_rect.x + img_rect.width.saturating_sub(browse_w);
                if col >= browse_x && col < browse_x + browse_w {
                    self.focus = BackgroundFocus::Browse;
                    return BackgroundConfigAction::Browse;
                } else if col < browse_x {
                    self.focus = BackgroundFocus::Image;
                    return BackgroundConfigAction::None;
                }
            }

            // Opacity & Scaling
            if row == op_rect.y + 1 && col >= op_rect.x && col < op_rect.x + op_rect.width {
                self.focus = BackgroundFocus::Opacity;
                return BackgroundConfigAction::None;
            }
            if row == sc_rect.y + 1 && col >= sc_rect.x && col < sc_rect.x + sc_rect.width {
                self.focus = BackgroundFocus::Scaling;
                self.next_scaling();
                return BackgroundConfigAction::None;
            }

            // Mode & Clustering
            if row == md_rect.y + 1 && col >= md_rect.x && col < md_rect.x + md_rect.width {
                self.focus = BackgroundFocus::Mode;
                self.next_mode();
                return BackgroundConfigAction::None;
            }
            if row == cl_rect.y + 1 && col >= cl_rect.x && col < cl_rect.x + cl_rect.width {
                self.focus = BackgroundFocus::Clustering;
                return BackgroundConfigAction::None;
            }

            // Quantization & Text-Mode Fallback
            if row == qu_rect.y + 1 && col >= qu_rect.x && col < qu_rect.x + qu_rect.width {
                self.focus = BackgroundFocus::Quantization;
                return BackgroundConfigAction::None;
            }
            if row == fbm_rect.y + 1 && col >= fbm_rect.x && col < fbm_rect.x + fbm_rect.width {
                self.focus = BackgroundFocus::FallbackMode;
                self.next_fallback_mode();
                return BackgroundConfigAction::None;
            }

            // Fallback Image Input + Browse button
            if row == fbi_rect.y + 1 && col >= fbi_rect.x && col < fbi_rect.x + fbi_rect.width {
                let browse_x = fbi_rect.x + fbi_rect.width.saturating_sub(browse_w);
                if col >= browse_x && col < browse_x + browse_w {
                    self.focus = BackgroundFocus::BrowseFallback;
                    self.fallback_mode_idx = 2;
                    return BackgroundConfigAction::BrowseFallback;
                } else if col < browse_x {
                    self.focus = BackgroundFocus::FallbackImage;
                    self.fallback_mode_idx = 2;
                    return BackgroundConfigAction::None;
                }
            }

            // Action Buttons Row inside solved modal-buttons slot
            if let Some(btn_rect) = geom.slot("modal-buttons") {
                if row == btn_rect.y && col >= btn_rect.x && col < btn_rect.x + btn_rect.width {
                    let w = btn_rect.width;
                    let btn_apply = t!("themeedit.bg_btn_apply");
                    let btn_remove = t!("themeedit.bg_btn_remove");
                    let btn_cancel = t!("themeedit.bg_btn_cancel");

                    let b1_w = UnicodeWidthStr::width(btn_apply.as_str()) as u16;
                    let b2_w = UnicodeWidthStr::width(btn_remove.as_str()) as u16;
                    let b3_w = UnicodeWidthStr::width(btn_cancel.as_str()) as u16;

                    let b1_x = btn_rect.x + 2;
                    let b1_end = b1_x + b1_w;
                    let b2_x = btn_rect.x + (w.saturating_sub(b2_w)) / 2;
                    let b2_end = b2_x + b2_w;
                    let b3_x = btn_rect.x + w.saturating_sub(b3_w + 2);
                    let b3_end = b3_x + b3_w;

                    if col >= b1_x && col < b1_end {
                        self.focus = BackgroundFocus::Apply;
                        return BackgroundConfigAction::Apply(self.build_config());
                    } else if col >= b2_x && col < b2_end {
                        self.focus = BackgroundFocus::Remove;
                        return BackgroundConfigAction::Remove;
                    } else if col >= b3_x && col < b3_end {
                        self.focus = BackgroundFocus::Cancel;
                        return BackgroundConfigAction::Cancel;
                    }
                }
            }
        }

        BackgroundConfigAction::None
    }

    /// Computes the modal inner rect and dimensions.
    fn compute_layout(&self, area: Rect) -> (Rect, u16, u16) {
        let dialog_w = 68.min(area.width.saturating_sub(4));
        let dialog_h = 18.min(area.height.saturating_sub(2));
        let inner = super::frame::compute_modal_inner(area, dialog_w, dialog_h);
        (inner, dialog_w, dialog_h)
    }

    /// Renders the background configuration dialog into `buf` driven by `modal-background.html`.
    pub fn render(&self, area: Rect, styles: &ResolvedThemeStyles, buf: &mut Buffer) {
        let (inner_area, dialog_w, dialog_h) = self.compute_layout(area);
        let layout = crate::active_modal_layout(crate::ModalLayoutKind::Background);
        let flags = crate::ModalEvalFlags::default();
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

        let label_style = styles.accent.add_modifier(Modifier::BOLD);
        let normal_input_style = styles.input_box_unfocused;
        let focused_input_style = styles.input_box.add_modifier(Modifier::BOLD);
        let btn_normal = styles.input_box_unfocused;
        let btn_focused = styles.highlight.add_modifier(Modifier::BOLD);
        let btn_danger = styles.modal_no_button;
        let btn_danger_focused = styles
            .modal_no_button
            .add_modifier(Modifier::REVERSED | Modifier::BOLD);

        let img_rect = geom.slot("bg-image").unwrap_or_else(|| {
            Rect::new(
                inner_area.x + 2,
                inner_area.y + 1,
                inner_area.width.saturating_sub(4),
                2,
            )
        });
        let y_start = img_rect.y;
        let left_x = img_rect.x;
        let avail_w = img_rect.width as usize;
        let col_w = (avail_w.saturating_sub(2)) / 2;
        let col2_x = left_x + col_w as u16 + 2;

        let op_rect = geom
            .slot("bg-opacity")
            .unwrap_or_else(|| Rect::new(left_x, y_start + 2, col_w as u16, 2));
        let sc_rect = geom
            .slot("bg-scaling")
            .unwrap_or_else(|| Rect::new(col2_x, y_start + 2, col_w as u16, 2));
        let md_rect = geom
            .slot("bg-mode")
            .unwrap_or_else(|| Rect::new(left_x, y_start + 4, col_w as u16, 2));
        let cl_rect = geom
            .slot("bg-clustering")
            .unwrap_or_else(|| Rect::new(col2_x, y_start + 4, col_w as u16, 2));
        let qu_rect = geom
            .slot("bg-quantization")
            .unwrap_or_else(|| Rect::new(left_x, y_start + 6, col_w as u16, 2));
        let fbm_rect = geom
            .slot("bg-fallback-mode")
            .unwrap_or_else(|| Rect::new(col2_x, y_start + 6, col_w as u16, 2));
        let fbi_rect = geom
            .slot("bg-fallback-image")
            .unwrap_or_else(|| Rect::new(left_x, y_start + 8, img_rect.width, 2));

        let max_content_y = geom
            .slot("modal-buttons")
            .map(|r| r.y)
            .unwrap_or_else(|| inner_area.bottom())
            .min(buf.area.bottom());

        let browse_btn = t!("themeedit.bg_btn_browse");
        let browse_w = UnicodeWidthStr::width(browse_btn.as_str()) as u16;

        // 1. Wallpaper Image Path + Browse Button
        if img_rect.y < max_content_y {
            let label =
                truncate_to_display_width(&t!("themeedit.bg_image_file"), img_rect.width as usize);
            buf.set_string(img_rect.x, img_rect.y, &label, label_style);
        }
        if img_rect.y + 1 < max_content_y {
            let browse_x = img_rect.x + img_rect.width.saturating_sub(browse_w);
            let inp_w = browse_x.saturating_sub(img_rect.x + 1) as usize;
            let ph = t!("themeedit.bg_image_none");
            render_text_input_field(
                buf,
                img_rect.x,
                img_rect.y + 1,
                inp_w,
                &self.image_input,
                self.focus == BackgroundFocus::Image,
                normal_input_style,
                focused_input_style,
                Some(&ph),
                styles.use_unfocused_input_brackets,
            );
            let browse_st = if self.focus == BackgroundFocus::Browse {
                btn_focused
            } else {
                btn_normal
            };
            let clipped_browse = truncate_to_display_width(&browse_btn, img_rect.width as usize);
            buf.set_string(browse_x, img_rect.y + 1, &clipped_browse, browse_st);
        }

        // 2. Opacity and Scaling Mode
        let op_w = op_rect.width.saturating_sub(1) as usize;
        if op_rect.y < max_content_y {
            let lbl = truncate_to_display_width(&t!("themeedit.bg_opacity"), op_w);
            buf.set_string(op_rect.x, op_rect.y, &lbl, label_style);
        }
        if op_rect.y + 1 < max_content_y {
            render_text_input_field(
                buf,
                op_rect.x,
                op_rect.y + 1,
                op_w,
                &self.opacity_input,
                self.focus == BackgroundFocus::Opacity,
                normal_input_style,
                focused_input_style,
                None,
                styles.use_unfocused_input_brackets,
            );
        }
        let sc_w = sc_rect.width as usize;
        if sc_rect.y < max_content_y {
            let lbl = truncate_to_display_width(&t!("themeedit.bg_scaling"), sc_w);
            buf.set_string(sc_rect.x, sc_rect.y, &lbl, label_style);
        }
        if sc_rect.y + 1 < max_content_y {
            let scaling_disp = format_cycler_display(SCALING_OPTIONS[self.scaling_idx].1, sc_w);
            let sc_st = if self.focus == BackgroundFocus::Scaling {
                btn_focused
            } else {
                btn_normal
            };
            buf.set_string(sc_rect.x, sc_rect.y + 1, &scaling_disp, sc_st);
        }

        // 3. Rendering Mode and Clustering
        let md_w = md_rect.width.saturating_sub(1) as usize;
        if md_rect.y < max_content_y {
            let lbl = truncate_to_display_width(&t!("themeedit.bg_rendering"), md_w);
            buf.set_string(md_rect.x, md_rect.y, &lbl, label_style);
        }
        if md_rect.y + 1 < max_content_y {
            let mode_disp = format_cycler_display(MODE_OPTIONS[self.mode_idx].1, md_w);
            let md_st = if self.focus == BackgroundFocus::Mode {
                btn_focused
            } else {
                btn_normal
            };
            buf.set_string(md_rect.x, md_rect.y + 1, &mode_disp, md_st);
        }
        let cl_w = cl_rect.width as usize;
        if cl_rect.y < max_content_y {
            let lbl = truncate_to_display_width(&t!("themeedit.bg_clustering"), cl_w);
            buf.set_string(cl_rect.x, cl_rect.y, &lbl, label_style);
        }
        if cl_rect.y + 1 < max_content_y {
            render_text_input_field(
                buf,
                cl_rect.x,
                cl_rect.y + 1,
                cl_w,
                &self.clustering_input,
                self.focus == BackgroundFocus::Clustering,
                normal_input_style,
                focused_input_style,
                None,
                styles.use_unfocused_input_brackets,
            );
        }

        // 4. Palette Quantization and Text-Mode Fallback
        let qu_w = qu_rect.width.saturating_sub(1) as usize;
        if qu_rect.y < max_content_y {
            let lbl = truncate_to_display_width(&t!("themeedit.bg_quantization"), qu_w);
            buf.set_string(qu_rect.x, qu_rect.y, &lbl, label_style);
        }
        if qu_rect.y + 1 < max_content_y {
            render_text_input_field(
                buf,
                qu_rect.x,
                qu_rect.y + 1,
                qu_w,
                &self.quantization_input,
                self.focus == BackgroundFocus::Quantization,
                normal_input_style,
                focused_input_style,
                None,
                styles.use_unfocused_input_brackets,
            );
        }
        let fbm_w = fbm_rect.width as usize;
        if fbm_rect.y < max_content_y {
            let lbl = truncate_to_display_width("Text-Mode Fallback:", fbm_w);
            buf.set_string(fbm_rect.x, fbm_rect.y, &lbl, label_style);
        }
        if fbm_rect.y + 1 < max_content_y {
            let fb_mode_disp =
                format_cycler_display(FALLBACK_MODE_OPTIONS[self.fallback_mode_idx].1, fbm_w);
            let fb_st = if self.focus == BackgroundFocus::FallbackMode {
                btn_focused
            } else {
                btn_normal
            };
            buf.set_string(fbm_rect.x, fbm_rect.y + 1, &fb_mode_disp, fb_st);
        }

        // 5. Fallback Image Path + Browse Button
        let fb_custom = self.fallback_mode_idx == 2;
        let fb_label_st = if fb_custom {
            label_style
        } else {
            label_style.add_modifier(Modifier::DIM)
        };
        if fbi_rect.y < max_content_y {
            let lbl = truncate_to_display_width("Fallback Image:", fbi_rect.width as usize);
            buf.set_string(fbi_rect.x, fbi_rect.y, &lbl, fb_label_st);
        }
        if fbi_rect.y + 1 < max_content_y {
            let browse_x = fbi_rect.x + fbi_rect.width.saturating_sub(browse_w);
            let fb_inp_w = browse_x.saturating_sub(fbi_rect.x + 1) as usize;
            let fb_ph = if fb_custom {
                "(blank = Same Image)"
            } else {
                "(select Custom Image mode or click Browse)"
            };
            let fb_inp_normal = if fb_custom {
                normal_input_style
            } else {
                normal_input_style.add_modifier(Modifier::DIM)
            };
            render_text_input_field(
                buf,
                fbi_rect.x,
                fbi_rect.y + 1,
                fb_inp_w,
                &self.fallback_image_input,
                self.focus == BackgroundFocus::FallbackImage,
                fb_inp_normal,
                focused_input_style,
                Some(fb_ph),
                styles.use_unfocused_input_brackets,
            );
            let browse_fb_st = if self.focus == BackgroundFocus::BrowseFallback {
                btn_focused
            } else {
                btn_normal
            };
            let clipped_browse = truncate_to_display_width(&browse_btn, fbi_rect.width as usize);
            buf.set_string(browse_x, fbi_rect.y + 1, &clipped_browse, browse_fb_st);
        }

        // 6. Action Buttons Row inside solved modal-buttons slot
        if let Some(btn_rect) = geom.slot("modal-buttons") {
            let btn_y = btn_rect.y;
            if btn_y < buf.area.bottom() {
                let w = btn_rect.width;

                let b_apply_st = if self.focus == BackgroundFocus::Apply {
                    btn_focused
                } else {
                    styles.modal_yes_button
                };
                let b_remove_st = if self.focus == BackgroundFocus::Remove {
                    btn_danger_focused
                } else {
                    btn_danger
                };
                let b_cancel_st = if self.focus == BackgroundFocus::Cancel {
                    btn_focused
                } else {
                    styles.modal_cancel_button
                };

                let btn_apply = t!("themeedit.bg_btn_apply");
                let btn_remove = t!("themeedit.bg_btn_remove");
                let btn_cancel = t!("themeedit.bg_btn_cancel");

                let b2_w = UnicodeWidthStr::width(btn_remove.as_str()) as u16;
                let b3_w = UnicodeWidthStr::width(btn_cancel.as_str()) as u16;

                let b1_x = btn_rect.x + 2;
                let b2_x = btn_rect.x + (w.saturating_sub(b2_w)) / 2;
                let b3_x = btn_rect.x + w.saturating_sub(b3_w + 2);

                buf.set_string(b1_x, btn_y, &btn_apply, b_apply_st);
                buf.set_string(b2_x, btn_y, &btn_remove, b_remove_st);
                buf.set_string(b3_x, btn_y, &btn_cancel, b_cancel_st);
            }
        }
    }
}

/// Truncates `text` to fit within `max_width` terminal display columns without
/// ever slicing in the middle of a multi-byte UTF-8 character.
fn truncate_to_display_width(text: &str, max_width: usize) -> String {
    let mut out = String::new();
    let mut w = 0usize;
    for ch in text.chars() {
        let cw = UnicodeWidthChar::width(ch).unwrap_or(0);
        if w + cw > max_width {
            break;
        }
        out.push(ch);
        w += cw;
    }
    out
}

/// Formats a `◀ label ▶` cycler control centered within `col_w` terminal display
/// columns so the trailing `▶` is never truncated and multi-byte glyphs never panic.
fn format_cycler_display(label: &str, col_w: usize) -> String {
    if col_w == 0 {
        return String::new();
    }
    if col_w < 4 {
        return truncate_to_display_width(label, col_w);
    }
    let inner_w = col_w - 4; // "◀ " (2 cols) + " ▶" (2 cols)
    let clipped = truncate_to_display_width(label, inner_w);
    let label_w = UnicodeWidthStr::width(clipped.as_str());
    let pad_total = inner_w.saturating_sub(label_w);
    let pad_left = pad_total / 2;
    let pad_right = pad_total - pad_left;
    format!(
        "◀ {}{}{} ▶",
        " ".repeat(pad_left),
        clipped,
        " ".repeat(pad_right)
    )
}

/// Helper to render an interactive TextInput field with an inverted cursor
/// cell when focused, and optional `[` `]` brackets when unfocused under the
/// built-in no-color theme.
#[allow(clippy::too_many_arguments)]
fn render_text_input_field(
    buf: &mut Buffer,
    x: u16,
    y: u16,
    width: usize,
    input: &TextInput,
    is_focused: bool,
    normal_style: Style,
    focused_style: Style,
    placeholder: Option<&str>,
    bracket_unfocused: bool,
) {
    if width == 0 || y < buf.area.y || y >= buf.area.bottom() || x >= buf.area.right() {
        return;
    }
    let avail_w = width.min((buf.area.right() - x) as usize);
    if avail_w == 0 {
        return;
    }
    let raw_text = input.as_string();
    if !is_focused && bracket_unfocused && avail_w >= 2 {
        let inner_w = avail_w - 2;
        let display = if raw_text.is_empty() {
            placeholder.unwrap_or("")
        } else {
            raw_text.as_str()
        };
        let clipped = truncate_to_display_width(display, inner_w);
        let cw = UnicodeWidthStr::width(clipped.as_str());
        let padded = format!("[{}{}]", clipped, " ".repeat(inner_w.saturating_sub(cw)));
        buf.set_string(x, y, &padded, normal_style);
        return;
    }
    if raw_text.is_empty() && !is_focused {
        let ph = placeholder.unwrap_or("");
        let clipped = truncate_to_display_width(ph, avail_w);
        let cw = UnicodeWidthStr::width(clipped.as_str());
        let padded = format!("{}{}", clipped, " ".repeat(avail_w.saturating_sub(cw)));
        buf.set_string(x, y, &padded, normal_style);
        return;
    }

    let chars: Vec<char> = raw_text.chars().collect();
    let cursor = input.cursor.min(chars.len());
    let scroll = input.scroll_for_width(avail_w);

    let vis_chars: Vec<char> = chars.iter().skip(scroll).take(avail_w).copied().collect();
    let relative_cursor = cursor.saturating_sub(scroll);
    let cursor_style = ResolvedThemeStyles::cursor_style_for(focused_style);

    for i in 0..avail_w {
        let ch = if i < vis_chars.len() {
            vis_chars[i]
        } else {
            ' '
        };
        let cell_style = if is_focused {
            if i == relative_cursor {
                cursor_style
            } else {
                focused_style
            }
        } else {
            normal_style
        };

        if let Some(cell) = buf.cell_mut((x + i as u16, y)) {
            cell.set_char(ch);
            cell.set_style(cell_style);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_background_config_modal_preserves_renderer() {
        let orig = WallpaperConfig {
            enabled: true,
            background_type: Some("gradient".to_string()),
            gradient: Some(GradientConfig::default()),
            renderer: Some("ansi".to_string()),
            ..WallpaperConfig::default()
        };
        let modal = BackgroundConfigModal::new(Some(&orig));
        let rebuilt = modal.build_config();
        assert_eq!(rebuilt.renderer.as_deref(), Some("ansi"));
        assert_eq!(rebuilt.background_type.as_deref(), Some("gradient"));
    }
}

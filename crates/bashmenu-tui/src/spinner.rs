//! Re-export of [`bashmenu_core::spinner`] with TUI Unicode detection wiring.

pub use bashmenu_core::spinner::{Spinner, SpinnerStyle};

/// Ensures `bashmenu-core`'s spinner Unicode auto-detector is wired to
/// [`crate::unicode_font::unicode_fonts_enabled`] (which tracks `/dev/fb0`
/// framebuffer TTF rendering and runtime overrides).
pub fn init_tui_spinner_unicode_detector() {
    bashmenu_core::spinner::register_unicode_detector(crate::unicode_font::unicode_fonts_enabled);
}

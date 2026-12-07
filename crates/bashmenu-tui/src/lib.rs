//! Reusable TUI primitives, widgets, terminal guards, modals, and panic hooks.

pub mod ansi;
pub mod bbcode;
pub mod borders;
pub mod clipboard;
pub mod fb_font;
pub mod framebuffer;
pub mod gutter;
pub mod layout;
pub mod markdown;
pub mod marquee;
pub mod menu_view;
pub mod modals;
pub mod shortcuts_overlay;
pub mod style;
pub mod terminal;
pub mod text_input;
pub mod toast;
pub mod transition;
pub mod wallpaper;

pub use ansi::ansi_to_line;
pub use bashmenu_core::ToastStyle;
pub use bbcode::{
    is_bbcode_tag, parse_bbcode_spans, parse_color, split_label_brackets, strip_bbcode,
    truncate_to_width, visible_text_len,
};
pub use borders::ResolvedWindowBorders;
pub use clipboard::{base64_encode, get_clipboard_text, set_clipboard_text};
pub use framebuffer::{
    blit_rgb_to_buffer, ensure_framebuffer_access_interactive, format_pixel_16, format_pixel_32,
    is_desktop_terminal, is_framebuffer_available, is_framebuffer_permission_denied,
    is_linux_console, render_ratatui_buffer_to_slice, write_pixel_to_slice, FramebufferDevice,
};
pub use gutter::{
    format_spread_gutter_line, gutter_text_width, has_hidden_gutter_text, parse_help_tokens,
    spread_gutter_line_layout, truncate_gutter_text, wrap_spread_help_gutter,
    wrap_spread_help_gutter_layout, HelpGutterHover,
};
pub use layout::{
    build_layout_picker_modal, build_note_layout_picker_modal, discover_valid_menu_layouts,
    discover_valid_note_layouts, load_default_menu_layout, load_default_note_layout,
    load_layout_with_fallback, load_named_menu_layout, load_named_note_layout,
    load_note_layout_with_fallback, parse_layout_template, resolve_layout_token, solve_inner_rect,
    solve_note_layout, solve_row_cells, solve_vertical_sections, solve_window_rect,
    validate_menu_layout_html, validate_note_layout_html, BodyDef, BorderSpec, CellDef, CellEval,
    GutterLayoutMode, HitMap, HitTarget, HrDef, LayoutParseError, LayoutTemplate,
    NoteLayoutGeometry, OverflowMode, Padding, RowTemplate, ScrollMode, SectionDef, SectionEval,
    SectionKind, SizeSpec, BUILTIN_DEFAULT_MENU_LAYOUT, BUILTIN_DEFAULT_NOTE_LAYOUT,
};
pub use marquee::{format_marquee_spacer, get_marquee_slice, MarqueeTracker};
pub use menu_view::{MenuAction, MenuView};
pub use modals::{
    compute_modal_inner, compute_modal_rect, draw_box_drop_shadow, is_close_button_clicked,
    render_animated_modal_frame, render_modal_frame, wrap_prompt_text, AsciiGridModal,
    BackgroundConfigAction, BackgroundConfigModal, BackgroundFocus, ColorGridModal,
    ColorPickerModal, ColorPickerTab, ConfirmChoice, ConfirmModal, FilePickerFocus,
    FilePickerModal, FormFocus, HelpModal, InputFieldState, InputModal, InteractiveFormAction,
    InteractiveMarkdownModal, MessageModal, NoteConflictChoice, NoteConflictModal,
    NoteEditorAction, NoteEditorModal, NoteViewerAction, NoteViewerModal, RadioModal,
    StreamOutputAction, StreamOutputModal, StreamOutputMsg, ThemePickerModal, ToggleChoice,
    ToggleModal, MODE_OPTIONS, SCALING_OPTIONS,
};
pub use shortcuts_overlay::{key_event_to_token, ShortcutDispatchResult, ShortcutDispatcher};
pub use style::{
    ansi_index_to_color, ansi_name_to_color, color_to_ansi_bg_param, color_to_ansi_fg_param,
    downsample_color_to_16, downsample_color_to_8, downsample_color_to_tier,
    is_inherited_color_value, parse_color_value, parse_color_value_with_tier, parse_style_pair,
    parse_style_pair_with_tier, ColorTier, ResolvedSyntaxPalette, ResolvedThemeStyles,
    ThemeActivity,
};
pub use terminal::{
    ensure_terminal_sane, open_tool_doc_in_bmpager, pop_window_title, push_window_title,
    runtime_window_title, set_window_title, TerminalGuard, TerminalOutput,
};
pub use text_input::TextInput;
pub use toast::{ActiveToast, ToastRack};
pub use transition::{
    dim_color, interpolate_zoom_rect, ModalAnimation, TransitionEffect, TransitionSpeed,
};
pub use wallpaper::{
    color_to_rgb, composite_buffer, derive_palette_from_image, derive_palette_from_main_menu,
    downsample_color_value_to_16, downsample_color_value_to_8, downsample_palette_to_16,
    downsample_palette_to_8, extract_image_swatches, resolve_wallpaper_path, rgb_to_ansi16_name,
    rgb_to_ansi8_name, rgb_to_xterm256, supports_quadrant_blocks, theme_has_main_menu_colors,
    WallpaperCell, WallpaperCompositor, WallpaperGrid, ANSI16_NAMES, ANSI8_NAMES,
};

use std::io::Write;
use std::panic;

/// Registers global panic hook restoring raw mode and alternate screen
/// before printing panic diagnostics.
pub fn install_panic_hook() {
    let default_hook = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        let _ = crossterm::terminal::disable_raw_mode();
        let _ = crossterm::execute!(
            std::io::stdout(),
            crossterm::event::PopKeyboardEnhancementFlags
        );
        pop_window_title(&mut std::io::stdout());
        let _ = crossterm::execute!(
            std::io::stdout(),
            crossterm::terminal::LeaveAlternateScreen,
            crossterm::cursor::Show
        );
        let _ = std::io::stdout().flush();
        ensure_terminal_sane();
        default_hook(info);
    }));
}

//! Reusable TUI primitives, widgets, terminal guards, modals, and panic hooks.

pub mod ansi;
pub mod bbcode;
pub mod big_font;
pub mod borders;
pub mod clipboard;
pub mod fb_font;
pub mod framebuffer;
pub mod gutter;
pub mod kitty_fb_console;
pub mod kitty_graphics;
pub mod layout;
pub mod linux_tty_input;
pub mod markdown;
pub mod marquee;
pub mod menu_view;
pub mod modals;
pub mod shortcuts_overlay;
pub mod spinner;
pub mod style;
pub mod terminal;
pub mod text_input;
pub mod toast;
pub mod transition;
pub mod tty_mouse;
pub mod unicode_font;
pub mod wallpaper;

pub use ansi::ansi_to_line;
pub use bashmenu_core::ToastStyle;
pub use bbcode::{
    is_bbcode_tag, parse_bbcode_spans, parse_color, split_label_brackets, strip_bbcode,
    truncate_to_width, visible_text_len,
};
pub use borders::ResolvedWindowBorders;
pub use clipboard::{base64_encode, get_clipboard_text, set_clipboard_text};
pub use fb_font::{list_installed_nerd_fonts, FbTtfFont, RasterizedTtfGlyph};
pub use framebuffer::{
    blend_pixel_in_slice, blit_rgb_to_buffer, ensure_framebuffer_access_interactive,
    format_pixel_16, format_pixel_32, is_desktop_terminal, is_framebuffer_available,
    is_framebuffer_permission_denied, is_linux_console, render_ratatui_buffer_to_slice,
    render_ratatui_buffer_to_slice_incremental, write_pixel_to_slice, FbInlineOverlay,
    FbKittyOverlay, FramebufferDevice, PreconvertedFbImage,
};
pub use gutter::{
    format_spread_gutter_line, gutter_text_width, has_hidden_gutter_text, parse_help_tokens,
    spread_gutter_line_layout, truncate_gutter_text, wrap_spread_help_gutter,
    wrap_spread_help_gutter_layout, HelpGutterHover,
};
pub use kitty_fb_console::{
    run_kitty_fb_console, run_kitty_fb_console_with_fb, run_kitty_fb_console_with_handler,
    should_use_fb_kitty_console, KittyConsoleOptions, LeaderAction, LeaderKeyInterceptor,
    DEFAULT_SCROLLBACK_LINES,
};
pub use kitty_graphics::{
    encode_kitty_place_cropped, encode_kitty_transmit_png, encode_kitty_wallpaper_sequence,
    evaluate_kitty_graphics_env, kitty_clear_placements_sequence, kitty_delete_wallpaper_sequence,
    kitty_free_all_images_sequence, query_terminal_cell_pixel_size, supports_kitty_graphics,
    KittyWallpaperState, KITTY_WALLPAPER_IMAGE_ID, KITTY_WALLPAPER_Z_INDEX,
};
pub use layout::{
    active_layouts_config_dir, active_modal_layout, build_bashedit_layout_picker_modal,
    build_layout_picker_modal, build_menuedit_layout_picker_modal, build_modal_layout_picker_modal,
    build_note_layout_picker_modal, build_shortcutedit_layout_picker_modal,
    build_themeedit_layout_picker_modal, canonical_layout_token_key,
    discover_valid_bashedit_layouts, discover_valid_menu_layouts, discover_valid_menuedit_layouts,
    discover_valid_modal_layouts, discover_valid_note_layouts, discover_valid_shortcutedit_layouts,
    discover_valid_themeedit_layouts, init_active_modal_layouts, is_plugin_var_valid_attr,
    layout_tokens_for_color_key, load_bashedit_layout_with_fallback, load_default_bashedit_layout,
    load_default_menu_layout, load_default_menuedit_inspector_layout, load_default_menuedit_layout,
    load_default_modal_layout_kind, load_default_note_layout, load_default_shortcutedit_layout,
    load_default_themeedit_layout, load_layout_with_fallback,
    load_menuedit_inspector_layout_with_fallback, load_menuedit_layout_with_fallback,
    load_modal_layout_kind_with_fallback, load_named_bashedit_layout, load_named_menu_layout,
    load_named_menuedit_inspector_layout, load_named_menuedit_layout, load_named_modal_layout_kind,
    load_named_note_layout, load_named_shortcutedit_layout, load_named_themeedit_layout,
    load_note_layout_with_fallback, load_shortcutedit_layout_with_fallback,
    load_themeedit_layout_with_fallback, measure_wrapped_text_rows, parse_layout_template,
    render_extra_layout_items, render_extra_layout_items_in_window,
    render_extra_layout_items_in_window_with_context, render_generic_layout_section,
    render_generic_layout_section_with_context, render_generic_leaf_cell,
    render_generic_leaf_cell_with_context, render_hr_divider, resolve_layout_text,
    resolve_layout_token, resolve_tint_color, section_border_horizontal_overhead,
    section_border_vertical_overhead, set_active_modal_layout, solve_bashedit_layout,
    solve_inner_rect, solve_menuedit_inspector_layout, solve_menuedit_layout,
    solve_modal_layout_slots, solve_note_layout, solve_row_cells, solve_section_tree,
    solve_section_tree_with_styles, solve_shortcutedit_layout, solve_themeedit_layout,
    solve_vertical_sections, solve_window_rect, validate_bashedit_layout_html,
    validate_menu_layout_html, validate_menuedit_inspector_layout_html,
    validate_menuedit_layout_html, validate_modal_layout_kind, validate_note_layout_html,
    validate_shortcutedit_layout_html, validate_themeedit_layout_html, BashEditLayoutGeometry,
    BodyDef, BorderSpec, CellDef, CellEval, ClockLabelPos, ClockShowTimezone, ClockWidgetMeta,
    ExtraLayoutItem, GutterLayoutMode, HitMap, HitTarget, HrDef, LayoutParseError, LayoutTemplate,
    LayoutTextContext, MenuEditInspectorGeometry, MenuEditLayoutGeometry, ModalEvalFlags,
    ModalLayoutGeometry, ModalLayoutKind, NoteLayoutGeometry, OverflowMode, Padding,
    PluginWidgetMeta, RowTemplate, ScrollMode, SectionBorder, SectionBorderStyle, SectionDef,
    SectionEval, SectionKind, ShortcutEditLayoutGeometry, SizeSpec, SolvedTreeNode,
    ThemeEditLayoutGeometry, TintableRegionMeta, BUILTIN_DEFAULT_BASHEDIT_LAYOUT,
    BUILTIN_DEFAULT_MENUEDIT_INSPECTOR_LAYOUT, BUILTIN_DEFAULT_MENUEDIT_LAYOUT,
    BUILTIN_DEFAULT_MENU_LAYOUT, BUILTIN_DEFAULT_MODAL_BACKGROUND_LAYOUT,
    BUILTIN_DEFAULT_MODAL_CALCULATOR_LAYOUT, BUILTIN_DEFAULT_MODAL_CLOCK_LAYOUT,
    BUILTIN_DEFAULT_MODAL_COLORPICKER_LAYOUT, BUILTIN_DEFAULT_MODAL_DATEPICKER_LAYOUT,
    BUILTIN_DEFAULT_MODAL_DATETIMEPICKER_LAYOUT, BUILTIN_DEFAULT_MODAL_FILEPICKER_LAYOUT,
    BUILTIN_DEFAULT_MODAL_GRIDPICKER_LAYOUT, BUILTIN_DEFAULT_MODAL_ITEMEDIT_LAYOUT,
    BUILTIN_DEFAULT_MODAL_LAYOUT, BUILTIN_DEFAULT_MODAL_LEADERS_LAYOUT,
    BUILTIN_DEFAULT_MODAL_MOUSE_LAYOUT, BUILTIN_DEFAULT_MODAL_SHORTCUTEDIT_LAYOUT,
    BUILTIN_DEFAULT_MODAL_SPELLCHECK_LAYOUT, BUILTIN_DEFAULT_MODAL_TIMEPICKER_LAYOUT,
    BUILTIN_DEFAULT_NOTE_LAYOUT, BUILTIN_DEFAULT_SHORTCUTEDIT_LAYOUT,
    BUILTIN_DEFAULT_THEMEEDIT_LAYOUT,
};
pub use marquee::{format_marquee_spacer, get_marquee_slice, MarqueeTracker};
pub use menu_view::{MenuAction, MenuView};
pub use modals::{
    collect_theme_colors, compute_modal_inner, compute_modal_rect, draw_box_drop_shadow,
    format_picker_color_code, is_close_button_clicked, is_window_close_button_clicked,
    render_animated_modal_frame, render_modal_frame, render_modal_scrollbar,
    render_modal_with_layout, solve_modal_in_area, trigger_timer_alert, trigger_timer_alert_ex,
    wrap_prompt_text, AsciiGridModal, BackgroundConfigAction, BackgroundConfigModal,
    BackgroundFocus, BackgroundTimerAlarmGuard, CalcBase, CalcMode, CalculatorAction,
    CalculatorModal, CalendarEvent, CalendarWidget, ClockAction, ClockModal, ClockRuntimeState,
    ClockTab, ColorGridModal, ColorPickerModal, ColorPickerTab, ConfirmChoice, ConfirmModal,
    DatePickerModal, DateTimeFocus, DateTimePickerAction, DateTimePickerModal, DateValue,
    FilePickerFocus, FilePickerModal, FirstWeekday, FormFocus, HelpModal, InputFieldState,
    InputFocus, InputModal, InteractiveFormAction, InteractiveMarkdownModal, MessageModal,
    MouseConfigAction, MouseConfigModal, MouseFocus, NoteConflictChoice, NoteConflictModal,
    NoteEditorAction, NoteEditorModal, NoteViewerAction, NoteViewerModal, RadioModal,
    StreamOutputAction, StreamOutputModal, StreamOutputMsg, ThemePickerModal, TimeEvent, TimeField,
    TimePickerModal, TimeValue, TimeWidget, ToggleChoice, ToggleModal, FALLBACK_MODE_OPTIONS,
    MODE_OPTIONS, MOUSE_SPEED_PRESETS, SCALING_OPTIONS,
};
pub use shortcuts_overlay::{key_event_to_token, ShortcutDispatchResult, ShortcutDispatcher};
pub use spinner::{Spinner, SpinnerStyle};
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
pub use tty_mouse::{poll_event, read_event, TtyMouseBackend, TtyMouseConfig, TtyMouseGuard};
pub use unicode_font::{
    set_framebuffer_unicode_active, set_unicode_fonts_override, unicode_fonts_enabled, UnicodeFont,
};
pub use wallpaper::{
    active_gradient_config, apply_buffer_tints, color_to_rgb, composite_buffer,
    composite_buffer_with_tints, derive_palette_from_gradient, derive_palette_from_image,
    derive_palette_from_main_menu, downsample_color_value_to_16, downsample_color_value_to_8,
    downsample_palette_to_16, downsample_palette_to_8, extract_gradient_swatches,
    extract_image_swatches, extract_theme_background_swatches, gradient_cache_key,
    render_gradient_image, resolve_wallpaper_path, rgb_to_ansi16_name, rgb_to_ansi8_name,
    rgb_to_xterm256, supports_quadrant_blocks, theme_has_main_menu_colors, TintRegion,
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

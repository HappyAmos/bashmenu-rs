//! Core domain models, configuration loaders, serializers, and macro engine.

/// Release channel stamped at compile time (`Weekly`, `Nightly`, or `Dev`).
pub const BUILD_CHANNEL: &str = env!("BASHMENU_BUILD_CHANNEL");
/// Short Git commit SHA stamped at compile time (e.g. `7fe8957`).
pub const BUILD_COMMIT: &str = env!("BASHMENU_BUILD_COMMIT");
/// Formatted build identifier (`"<Channel>: <sha>"`, e.g. `Weekly: 7fe8957` or `Nightly: 7fe8957`).
pub const BUILD_INFO: &str = env!("BASHMENU_BUILD_INFO");
/// Full CLI version string (`"<version> | <Channel>: <sha>"`, e.g. `0.1.15 | Nightly: 7fe8957`).
pub const FULL_VERSION: &str = env!("BASHMENU_FULL_VERSION");

pub mod bundle;
pub mod config;
pub mod constants;
pub mod error;
pub mod glyph;
pub mod html;
pub mod i18n;
pub mod interactive_md;
pub mod macro_engine;
pub mod menu;
pub mod menu_merge;
pub mod notebook;
pub mod plugin;
pub mod shortcuts;
pub mod spinner;
pub mod sync;
pub mod syntax;
pub mod theme;

pub use bundle::{
    export_config_bundle, import_config_bundle, inspect_config_bundle, BundleManifest,
    BundleReport, BUNDLE_MANIFEST_NAME,
};
pub use config::{
    get_user_config_dir, has_any_local_config, load_config, locate_companion_tool,
    resolve_app_path, resolve_path_with_local, save_config, seed_local_dir_from_defaults,
    seed_local_dir_minimal, BashMenuConfig, Settings, ThemeBoolSetting, CONFIG_HEADER,
};
pub use constants::*;
pub use error::{BashMenuError, Result};
pub use glyph::{
    cp437_to_char, format_icon_slot, normalize_variation_selectors, parse_ascii_val, resolve_glyph,
    resolve_script_path, run_glyphs_search, CP437_TABLE,
};
pub use html::{
    decode_html_entities, extract_html_align, extract_html_dir, extract_html_id,
    extract_html_valign, html_attr, is_void_html_tag, parse_align_value, parse_valign_value,
    resolve_align, slugify_heading, tokenize_html, valign_offset, Align, HtmlToken, ResolvedAlign,
    TextDir, VAlign,
};
pub use i18n::{
    active_locale_dir, current_locale, discover_locales, extract_locale_from_args,
    init_locale_from_env, interpolate_string, parse_and_flatten_yaml, preinit_locale_from_args,
    resolve_locale_path, set_locale, translate, translate_with, LocaleCatalog, LocaleInfo,
    DEFAULT_EN_US_YAML,
};
pub use interactive_md::{
    compute_row_column_widths, expand_script_args, expand_script_args_with_doc_vars,
    extract_imh_body_vars, find_button_macro_span, find_checkbox_macro_span, find_input_macro_span,
    find_radio_macro_span, find_run_macro_span, has_interactive_markdown_form,
    has_markdown_form_inputs, has_unnamed_inline_scripts, is_valid_bash_identifier,
    normalize_var_key, parse_interactive_markdown, parse_interactive_markdown_doc,
    parse_interactive_markdown_doc_with_vars, parse_markdown_form_blocks, parse_page_directive,
    resolve_imh_vars, split_shell_args, strip_imh_body_wrapper_tags, substitute_id_placeholders,
    substitute_var_and_id_placeholders, substitute_var_placeholders, var_name_to_env_key,
    ButtonSpec, ButtonType, CheckboxSpec, ColumnBlock, ColumnWidth, InputFieldSpec,
    InteractiveMarkdownDoc, MarkdownFormBlock, MarkdownSegment, PageMeta, RadioLayout, RadioSpec,
    ScriptBlock, UiRpcRequest, UiRpcResponse, UI_RPC_BIN_ENV, UI_RPC_FORM_JSON_ENV,
    UI_RPC_SOCKET_ENV, UI_RPC_VARS_JSON_ENV,
};
pub use macro_engine::{
    apply_datetime_picker_macros, apply_datetime_picker_macros_raw, apply_dir_picker_macros,
    apply_dir_picker_macros_raw, apply_file_picker_macros, apply_file_picker_macros_raw,
    apply_runtime_mode_args, clear_command_cache, current_clock_in_timezone, current_local_clock,
    detect_color_mode, detect_tty_mode, evaluate_color_mode, evaluate_tty_mode,
    expand_concat_macros, extract_datetime_picker_spec, extract_first_message_macro,
    extract_info_macro_path, extract_menu_macro_path, extract_picker_spec, extract_toasts,
    find_info_macro_span, find_menu_macro_span, find_message_macro_span, format_utc_offset,
    full_file_location, get_runtime_path_mode, init_no_save_mode, init_runtime_path_mode,
    interpolate_placeholders, interpolate_placeholders_with_doc_vars, is_no_save_mode,
    is_valid_timezone, parse_markdown_frontmatter, parse_markdown_frontmatter_full,
    parse_picker_macro, posix_shell_quote, resolve_config_dot_path, resolve_dev_dir,
    resolve_fonts_dir, resolve_frontmatter_and_vars, resolve_timezone_display_info,
    resolve_workspace_version, set_no_save_mode, set_runtime_path_mode, shell_quote_for_context,
    split_info_macro_allow_commands, DateTimePickerKind, DateTimePickerSpec, LocalClockNow,
    MacroContext, MarkdownFrontmatter, MessageMacroData, PickerSpec, RuntimePathMode,
    TimezoneDisplayInfo, ToastNotification, ToastSeverity, ENV_NO_SAVE, NO_SAVE_ERROR_MSG,
};
pub use menu::{
    load_menu, resolve_linked_menu_path, save_menu, ConfirmAction, ConfirmActionDetails,
    ExecutionMode, MenuItem, MenuItemType, MenuSchema, Submenu,
};
pub use menu_merge::{
    apply_merge, compute_menu_diff, compute_property_diffs, items_match, ConflictChoice,
    ItemConflict, ItemPath, MenuMergePlan, MergeDecisions, NewUpstreamItem, PropertyDiff,
};
pub use notebook::{
    add_or_update_note, build_notebook_submenu, build_notebooks_root_submenu,
    count_notebook_folder_contents, create_notebook_folder, delete_note, delete_notebook_folder,
    format_system_time_utc, generate_note_id, get_note_by_title, get_notes, is_notebooks_root,
    is_reserved_subfolder_name, list_notebook_subfolders, load_notebook, merge_note_content,
    note_attachments_dir, note_slug_from_filename, now_utc_iso8601, parse_note_file, rename_note,
    rename_notebook_folder, resolve_attachment_path, resolve_notebook_path, save_notebook,
    serialize_note_markdown, slugify_title, soft_delete_note, sort_notes,
    validate_notebook_folder_name, NoteItem, NoteMergeResult, NoteSwapFile, Notebook,
    NotebookFolderEntry, NotebookMeta, NotebookSort, ATTACHMENTS_DIR_NAME, NOTEBOOK_META_FILE,
};
pub use plugin::{
    HtmlPluginCommand, PluginCacheEntry, PluginConfig, PluginDef, PluginDisplayRow, PluginEngine,
    PluginLayout,
};
pub use shortcuts::{
    builtin_action_locale_key, load_shortcuts, normalize_key_spec, normalize_single_key_token,
    resolve_builtin_description, resolve_shortcuts_path, save_shortcuts, validate_key_spec,
    ShortcutEntry, ShortcutsConfig, BUILTIN_ACTIONS, SHORTCUTS_HEADER,
};
pub use spinner::{register_unicode_detector, spinner_unicode_enabled, Spinner, SpinnerStyle};
pub use sync::{
    atomic_write_file, atomic_write_file_mode, build_file_entry, conflict_copy_path, execute_sync,
    has_sync_config, is_encrypted_or_local_url, is_excluded_sync_path, load_base_manifest,
    load_sync_config, load_sync_config_if_present, load_sync_token, matches_sync_categories,
    pair_with_bmserver, plan_sync, resolve_sync_cache_root, save_base_manifest, save_sync_config,
    save_sync_token, scan_directory_manifest, sha256_hex, sha256_hex_reader,
    sync_profile_cache_key, sync_state_cache_path, utc_compact_timestamp, validate_sync_identifier,
    validate_sync_rel_path, BmServerBackend, ConflictWinner, PairResponse, PutCondition,
    ServerHealth, SyncAction, SyncBackend, SyncBackendKind, SyncCategories, SyncConfig,
    SyncFileEntry, SyncManifest, SyncPlan, SyncReport, DEFAULT_BMSERVER_PORT, SYNC_CONFIG_FILE,
    SYNC_MANIFEST_VERSION, SYNC_TOKEN_FILE,
};
pub use syntax::{
    classify_scope_stack, detect_syntax, global_syntax_set, highlight_text_lines,
    DocumentHighlighter, SyntaxSpan, SyntaxToken, MAX_HIGHLIGHT_LINES, MAX_HIGHLIGHT_LINE_BYTES,
};
pub use theme::{
    activity_override_tokens, default_activity_overrides_map, is_default_theme_spec,
    is_random_theme_spec, is_scalar_color_token, load_themes, pick_random_theme, save_themes,
    BackgroundSource, BackgroundType, DividerConfig, GradientConfig, MarqueeConfig, Theme,
    ThemeCollection, TintConfig, ToastConfig, ToastStyle, WallpaperConfig, WallpaperSetting,
    WidgetClockConfig, WidgetPluginConfig, WindowBorders, ACTIVITY_OVERRIDE_KEYS,
    DEFAULT_ITEM_ICON, DEFAULT_STATUS_GUTTER, DEFAULT_THEME_LABEL, RANDOM_THEME_LABEL,
};

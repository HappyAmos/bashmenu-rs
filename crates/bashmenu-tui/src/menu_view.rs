//! Main menu view rendering, viewport management, and keyboard/mouse interaction.

use crate::bbcode::{
    parse_bbcode_spans, split_label_brackets, strip_bbcode, truncate_to_width, visible_text_len,
};
use crate::borders::ResolvedWindowBorders;
use crate::gutter::{
    has_hidden_gutter_text, wrap_spread_help_gutter, wrap_spread_help_gutter_layout,
    HelpGutterHover,
};
use crate::layout::{
    load_default_menu_layout, resolve_layout_token, solve_window_rect, BorderSpec,
    GutterLayoutMode, HitMap, HitTarget, LayoutTemplate, MenuSlotKind, ScrollMode, SectionBorder,
    SizeSpec,
};
use crate::marquee::{get_marquee_slice, MarqueeTracker};
use crate::modals::draw_box_drop_shadow;
use crate::style::ResolvedThemeStyles;
use crate::wallpaper::{
    apply_buffer_tints, composite_buffer_with_tints, TintRegion, WallpaperCompositor,
};
use bashmenu_core::{
    format_icon_slot, interpolate_placeholders, t, Align, BashMenuConfig, MacroContext, MenuItem,
    MenuItemType, MenuSchema, PluginDisplayRow, ShortcutEntry, TextDir, WallpaperConfig,
};
use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier};
use ratatui::text::{Line, Span};

/// Outcome of handling a user input event
#[derive(Debug, Clone, PartialEq)]
pub enum MenuAction {
    /// No action needed (selection shifted, scroll, etc.)
    None,
    /// Executes a menu command or script
    Execute(Box<MenuItem>),
    /// Return to parent menu or exit application
    Back,
    /// Open help manual (F1)
    Help,
    /// Open theme selector modal (F2)
    ThemeSelector,
    /// Open HTML layout picker modal (`{layout_picker}`)
    LayoutPicker,
    /// Open HTML note layout picker modal (`{note_layout_picker}`)
    NoteLayoutPicker,
    /// Open Linux TTY mouse & touchpad settings modal (`{mouse_settings}`)
    MouseSettings,
    /// Open built-in popup modal calculator (`{calculator}` / `{calc}`)
    Calculator,
    /// Open built-in popup Clock / Stopwatch / Countdown Timer (`{clock}`)
    Clock,
    /// Trigger background profile sync (`{sync}`)
    Sync,
    /// Open configuration `.zip` export file picker (`{export_config}`)
    ExportConfig,
    /// Open configuration `.zip` import file picker (`{import_config}`)
    ImportConfig,
    /// Launch text editor (F3)
    LaunchEditor,
    /// Launch menu editor (F4)
    EditMenu,
    /// Request menu and config reload (F5)
    Reload,
    /// Toggle menu shortcuts (F6)
    ToggleShortcuts,
    /// Configure status gutter format (F7)
    ConfigureGutter,
    /// Launch theme editor (F8)
    LaunchThemeEditor,
    /// Launch keyboard shortcut editor (F9)
    LaunchShortcutEditor,
    /// Display environment & configuration overview modal (`{env}`)
    ShowEnv,
    /// Toggle help gutter expansion (Ctrl+G / `{toggle_gutter}`)
    ToggleHelpGutter,
    /// Activate leader-key chord popup overlay
    ActivateLeader,
    /// Open a notebook menu
    OpenNotebook(Box<MenuItem>),
    /// Open a linked external `.mnu` file as a submenu (`type: menu` or `{menu: <path>}`)
    OpenExternalMenu(Box<MenuItem>),
    /// View/read a notebook note
    ViewNote {
        /// Absolute or relative path to the target notebook YAML file
        filepath: String,
        /// Title header of the selected note item
        note_title: String,
    },
    /// Create a new note inside current notebook
    NewNote(String),
    /// Create a new notebook (in notebooks root) or subfolder (inside a notebook)
    NewNotebookFolder(String),
    /// Rename selected note inside current notebook
    RenameNote(String),
    /// Rename selected notebook or subfolder
    RenameNotebookFolder {
        /// Path to the folder being renamed
        folder_path: String,
        /// Current display title of the folder
        current_title: String,
    },
    /// Delete selected note inside current notebook
    DeleteNote(String),
    /// Delete selected notebook or subfolder (after confirmation)
    DeleteNotebookFolder {
        /// Path to the folder being deleted
        folder_path: String,
        /// Current display title of the folder
        title: String,
    },
    /// Exit the menu application
    Exit,
}

/// Internal navigation stack entry representing an active submenu or notebook level.
#[derive(Debug, Clone)]
struct MenuLevel {
    /// Title string displayed in the menu window frame
    title: String,
    /// List of menu items present at this submenu tier
    items: Vec<MenuItem>,
    /// Index of currently selected/highlighted item
    selected_idx: usize,
    /// Vertical scrolling offset in rows
    scroll_offset: usize,
    /// Whether this navigation level represents a notebook or notebooks-root submenu
    is_notebook: bool,
    /// Whether this navigation level is the root notebooks directory (subfolders only, no notes)
    is_notebooks_root: bool,
    /// Notebook or notebooks-root directory path if this level is a notebook view
    notebook_file: Option<String>,
    /// Whether this navigation level is the root of a linked external `.mnu` file
    is_external_menu: bool,
    /// Canonical source `.mnu` file path owning this level (inherited by inline submenus)
    source_file: Option<String>,
}

/// Shared per-frame rendering context passed to vertical/horizontal item helpers.
struct MenuRenderContext<'a> {
    win: Rect,
    inner_x: u16,
    avail_w: usize,
    dir: TextDir,
    align: Option<Align>,
    slot_order: &'a [MenuSlotKind],
    show_indicator: bool,
    show_icon: bool,
    show_shortcut_slot: bool,
    show_label: bool,
    show_tag: bool,
    full_width_divider: bool,
    borders: &'a ResolvedWindowBorders,
    border_style: ratatui::style::Style,
    macro_ctx: &'a MacroContext<'a>,
}

/// The interactive menu widget and state machine
pub struct MenuView {
    /// Navigation stack holding ancestor menus and current active submenu
    stack: Vec<MenuLevel>,
    /// Theme styling attributes for borders, text, and active highlights
    styles: ResolvedThemeStyles,
    /// Whether Nerd Font glyphs should be rendered for menu item icons
    use_nerd_fonts: bool,
    /// Raw un-interpolated template string for the status gutter
    status_gutter: String,
    /// Optional live background clock/stopwatch/timer badge appended to status gutter
    clock_badge: Option<String>,
    /// Optional live background profile sync badge appended to status gutter
    sync_badge: Option<String>,
    /// Whether to show selection indicator on menu items
    show_indicator: bool,
    /// Whether to show icons on menu items
    show_icon: bool,
    /// Whether to show shortcut keys on menu items
    show_shortcuts: bool,
    /// Whether to show user menu divider items (layout and plugin dividers remain visible)
    show_dividers: bool,
    /// Formatted plugin output rows displayed above the help gutter
    plugin_rows: Vec<PluginDisplayRow>,
    /// Cached `{plugin:<script>}` output lines for `<object type="plugin" />` fragments
    plugin_outputs: std::collections::HashMap<String, Vec<String>>,
    /// Plugin command keys currently executing in background threads
    plugin_in_flight: std::collections::HashSet<String>,
    /// Active spinner animation style for loading placeholders and `<object type="spinner">`
    spinner_style: crate::spinner::SpinnerStyle,
    /// Active runtime configuration parameters
    pub config: BashMenuConfig,
    /// Background wallpaper compositor for full-window backdrop rendering
    wallpaper: Option<WallpaperCompositor>,
    /// When true, skips character-block wallpaper compositing so full-resolution
    /// framebuffer pixel wallpapers shine through transparent cells
    framebuffer_image_mode: bool,
    /// Marquee scroll offset and pause tracker for long selected item labels
    marquee_tracker: MarqueeTracker,
    /// Whether the most recent `render()` encountered any overflowing text
    /// that requires periodic marquee ticking
    has_marquee_overflow: bool,
    /// Configured shortcuts from the shortcut manager
    shortcuts: Vec<ShortcutEntry>,
    /// Configured leader key display string (e.g. `"ctrl+space"`)
    leader_key: String,
    /// Stationary mouse hover tracker for help gutter expansion
    pub gutter_hover: HelpGutterHover,
    /// Whether `{command:...}` macro evaluation is allowed during menu rendering
    allow_command_macros: bool,
    /// Compiled HTML layout template governing geometry, margins, borders, and direction
    layout: LayoutTemplate,
    /// Screen-space hit-testing map populated on every `render()` call
    hit_map: HitMap,
    /// When true, records exact semantic theme-token hit regions during `render()`
    /// for ThemeEdit's `1:Menu` live preview click-to-token selection.
    record_token_regions: bool,
    /// Coarse-to-specific `(Rect, token_key)` regions recorded on the last `render()`.
    token_regions: Vec<(Rect, &'static str)>,
    /// Coarse-to-specific `(Rect, tint_id)` regions recorded on the last `render()`
    /// for ThemeEdit click-to-focus on tintable HTML sections (even when opacity is 0%).
    tint_hit_regions: Vec<(Rect, String)>,
    /// When true, skips applying tints inside `MenuView::render` so a caller
    /// that overlays a wallpaper afterwards (e.g. ThemeEdit preview) can apply
    /// `tint_regions()` directly onto the wallpaper grid.
    defer_tints: bool,
    /// Background tint regions recorded during the last `render()` (used both for
    /// wallpaper tinting and no-wallpaper shaded panels).
    tint_regions: Vec<TintRegion>,
    /// Cached MacroContext dev_dir/home_dir/version so `render()` avoids per-frame
    /// filesystem probing (`Cargo.toml`, `canonicalize`, `read_link`).
    cached_home_dir: std::path::PathBuf,
    cached_dev_dir: std::path::PathBuf,
    cached_version: String,
}

impl MenuView {
    /// Creates a new MenuView initialized with a root MenuSchema
    pub fn new(
        menu: MenuSchema,
        styles: ResolvedThemeStyles,
        use_nerd_fonts: bool,
        status_gutter: String,
    ) -> Self {
        let initial_level = MenuLevel {
            title: menu.title,
            items: menu.items,
            selected_idx: 0,
            scroll_offset: 0,
            is_notebook: false,
            is_notebooks_root: false,
            notebook_file: None,
            is_external_menu: false,
            source_file: None,
        };

        let mut config = BashMenuConfig::default();
        config.settings.use_nerd_fonts = Some(use_nerd_fonts);
        let base_ctx = MacroContext::new(&config);
        let cached_home_dir = base_ctx.home_dir;
        let cached_dev_dir = base_ctx.dev_dir;
        let cached_version = base_ctx.version;
        let hover_duration =
            std::time::Duration::from_secs_f64(config.help_gutter_delay().max(0.0));

        let mut view = Self {
            stack: vec![initial_level],
            styles,
            use_nerd_fonts,
            status_gutter,
            clock_badge: None,
            sync_badge: None,
            show_indicator: true,
            show_icon: true,
            show_shortcuts: true,
            show_dividers: true,
            plugin_rows: Vec::new(),
            plugin_outputs: std::collections::HashMap::new(),
            plugin_in_flight: std::collections::HashSet::new(),
            spinner_style: crate::spinner::SpinnerStyle::Braille,
            config,
            wallpaper: None,
            framebuffer_image_mode: false,
            marquee_tracker: MarqueeTracker::new(4),
            has_marquee_overflow: false,
            shortcuts: Vec::new(),
            leader_key: "ctrl+space".to_string(),
            gutter_hover: HelpGutterHover::with_duration(hover_duration),
            allow_command_macros: true,
            layout: load_default_menu_layout(),
            hit_map: HitMap::new(),
            record_token_regions: false,
            token_regions: Vec::new(),
            tint_hit_regions: Vec::new(),
            defer_tints: false,
            tint_regions: Vec::new(),
            cached_home_dir,
            cached_dev_dir,
            cached_version,
        };
        view.ensure_selectable();
        view
    }

    /// Replaces the active compiled HTML layout template.
    pub fn set_layout(&mut self, layout: LayoutTemplate) {
        self.layout = layout;
        self.hit_map.clear();
    }

    /// Enables recording semantic theme-token hit regions during `render()`
    /// (used by ThemeEdit's `1:Menu` live preview for exact click-to-token hit-testing).
    pub fn with_token_region_recording(mut self, enabled: bool) -> Self {
        self.record_token_regions = enabled;
        self
    }

    /// Returns the semantic `(Rect, token_key)` regions recorded during the last `render()`.
    /// Ordered coarse-to-specific so reverse iteration yields the topmost clicked token.
    pub fn token_regions(&self) -> &[(Rect, &'static str)] {
        &self.token_regions
    }

    /// Returns the tintable `(Rect, tint_id)` regions recorded during the last `render()`.
    /// Ordered coarse-to-specific so reverse iteration yields the innermost tintable ID.
    pub fn tint_hit_regions(&self) -> &[(Rect, String)] {
        &self.tint_hit_regions
    }

    /// Returns the background [`TintRegion`]s recorded during the last `render()`.
    pub fn tint_regions(&self) -> &[TintRegion] {
        &self.tint_regions
    }

    /// Defers tint application inside `render()` while still recording
    /// [`Self::tint_regions`] (used by ThemeEdit when compositing a wallpaper
    /// over the rendered preview buffer).
    pub fn with_defer_tints(mut self, defer: bool) -> Self {
        self.defer_tints = defer;
        self
    }

    /// Builder helper attaching a custom compiled HTML layout template.
    pub fn with_layout(mut self, layout: LayoutTemplate) -> Self {
        self.set_layout(layout);
        self
    }

    /// Returns a reference to the active compiled HTML layout template.
    pub fn layout(&self) -> &LayoutTemplate {
        &self.layout
    }

    /// Returns the most recently rendered screen-space [`HitMap`].
    pub fn hit_map(&self) -> &HitMap {
        &self.hit_map
    }

    fn solved_window_rect(&self, area: Rect) -> Rect {
        let dir = self
            .layout
            .effective_dir(bashmenu_core::active_locale_dir());
        solve_window_rect(area, &self.layout.body, dir)
    }

    fn gutter_max_rows(&self) -> usize {
        self.layout
            .section_by_id("help")
            .or_else(|| self.layout.section_by_id("gutter"))
            .and_then(|s| s.max_height)
            .and_then(|spec| match spec {
                SizeSpec::Fixed(n) if n > 0 => Some(n as usize),
                _ => None,
            })
            .unwrap_or(2)
    }

    fn gutter_expanded_max_rows(&self, win_h: usize, normal_rows: usize) -> usize {
        let hard_cap = win_h.saturating_sub(4).max(normal_rows);
        let spec_cap = self
            .layout
            .section_by_id("help")
            .or_else(|| self.layout.section_by_id("gutter"))
            .and_then(|s| s.expanded_max_height)
            .and_then(|spec| match spec {
                SizeSpec::Percent(p) if p > 0 => Some((win_h * p as usize) / 100),
                SizeSpec::Fixed(n) if n > 0 => Some(n as usize),
                _ => None,
            })
            .unwrap_or(win_h / 2);
        spec_cap.clamp(normal_rows, hard_cap)
    }

    fn effective_borders(&self) -> ResolvedWindowBorders {
        match self.layout.body.border {
            BorderSpec::Theme => self.styles.borders.clone(),
            BorderSpec::Single => ResolvedWindowBorders {
                border_top_left: "┌".to_string(),
                border_top_right: "┐".to_string(),
                border_bottom_left: "└".to_string(),
                border_bottom_right: "┘".to_string(),
                border_horizontal_top: "─".to_string(),
                border_horizontal_bottom: "─".to_string(),
                border_vertical_left: "│".to_string(),
                border_vertical_right: "│".to_string(),
                title_left_cap: "┤".to_string(),
                title_right_cap: "├".to_string(),
                left_tee: "├".to_string(),
                right_tee: "┤".to_string(),
                top_tee: "┬".to_string(),
                bottom_tee: "┴".to_string(),
                gutter_border: "─".to_string(),
                gutter_left_tee: "├".to_string(),
                gutter_right_tee: "┤".to_string(),
                gutter_top_tee: "┬".to_string(),
                gutter_bottom_tee: "┴".to_string(),
                gutter_separator: "│".to_string(),
                shadow_char: self.styles.borders.shadow_char.clone(),
            },
            BorderSpec::Double => ResolvedWindowBorders {
                border_top_left: "╔".to_string(),
                border_top_right: "╗".to_string(),
                border_bottom_left: "╚".to_string(),
                border_bottom_right: "╝".to_string(),
                border_horizontal_top: "═".to_string(),
                border_horizontal_bottom: "═".to_string(),
                border_vertical_left: "║".to_string(),
                border_vertical_right: "║".to_string(),
                title_left_cap: "╣".to_string(),
                title_right_cap: "╠".to_string(),
                left_tee: "╠".to_string(),
                right_tee: "╣".to_string(),
                top_tee: "╦".to_string(),
                bottom_tee: "╩".to_string(),
                gutter_border: "═".to_string(),
                gutter_left_tee: "╠".to_string(),
                gutter_right_tee: "╣".to_string(),
                gutter_top_tee: "╦".to_string(),
                gutter_bottom_tee: "╩".to_string(),
                gutter_separator: "║".to_string(),
                shadow_char: self.styles.borders.shadow_char.clone(),
            },
            BorderSpec::Rounded => ResolvedWindowBorders {
                border_top_left: "╭".to_string(),
                border_top_right: "╮".to_string(),
                border_bottom_left: "╰".to_string(),
                border_bottom_right: "╯".to_string(),
                border_horizontal_top: "─".to_string(),
                border_horizontal_bottom: "─".to_string(),
                border_vertical_left: "│".to_string(),
                border_vertical_right: "│".to_string(),
                title_left_cap: "┤".to_string(),
                title_right_cap: "├".to_string(),
                left_tee: "├".to_string(),
                right_tee: "┤".to_string(),
                top_tee: "┬".to_string(),
                bottom_tee: "┴".to_string(),
                gutter_border: "─".to_string(),
                gutter_left_tee: "├".to_string(),
                gutter_right_tee: "┤".to_string(),
                gutter_top_tee: "┬".to_string(),
                gutter_bottom_tee: "┴".to_string(),
                gutter_separator: "│".to_string(),
                shadow_char: self.styles.borders.shadow_char.clone(),
            },
            BorderSpec::None => ResolvedWindowBorders {
                border_top_left: " ".to_string(),
                border_top_right: " ".to_string(),
                border_bottom_left: " ".to_string(),
                border_bottom_right: " ".to_string(),
                border_horizontal_top: " ".to_string(),
                border_horizontal_bottom: " ".to_string(),
                border_vertical_left: " ".to_string(),
                border_vertical_right: " ".to_string(),
                title_left_cap: " ".to_string(),
                title_right_cap: " ".to_string(),
                left_tee: " ".to_string(),
                right_tee: " ".to_string(),
                top_tee: " ".to_string(),
                bottom_tee: " ".to_string(),
                gutter_border: "─".to_string(),
                gutter_left_tee: " ".to_string(),
                gutter_right_tee: " ".to_string(),
                gutter_top_tee: "┬".to_string(),
                gutter_bottom_tee: "┴".to_string(),
                gutter_separator: "│".to_string(),
                shadow_char: self.styles.borders.shadow_char.clone(),
            },
        }
    }

    /// Controls whether `{command:...}` macros are evaluated during menu rendering.
    pub fn with_allow_command_macros(mut self, allow: bool) -> Self {
        self.allow_command_macros = allow;
        self
    }

    /// Sets configured shortcuts from the shortcut manager
    pub fn with_shortcuts(mut self, shortcuts: Vec<ShortcutEntry>) -> Self {
        self.set_shortcuts(shortcuts);
        self
    }

    /// Sets configured shortcuts from the shortcut manager
    pub fn set_shortcuts(&mut self, shortcuts: Vec<ShortcutEntry>) {
        self.shortcuts = shortcuts;
    }

    /// Sets the configured leader key string displayed last in the help gutter.
    pub fn with_leader_key(mut self, leader_key: impl Into<String>) -> Self {
        self.leader_key = leader_key.into();
        self
    }

    /// Updates the configured leader key string displayed last in the help gutter.
    pub fn set_leader_key(&mut self, leader_key: impl Into<String>) {
        self.leader_key = leader_key.into();
    }

    /// Updates both shortcuts and leader key from a [`bashmenu_core::ShortcutsConfig`].
    pub fn set_shortcuts_config(&mut self, cfg: &bashmenu_core::ShortcutsConfig) {
        self.shortcuts = cfg.shortcuts.clone();
        self.leader_key = cfg.leader_key.clone();
    }

    /// Sets the application configuration
    pub fn with_config(mut self, config: BashMenuConfig) -> Self {
        self.set_config(config);
        self
    }

    /// Sets background wallpaper compositor configuration
    pub fn with_wallpaper(mut self, config: Option<WallpaperConfig>) -> Self {
        self.set_wallpaper(config);
        self
    }

    /// Updates background wallpaper compositor configuration, reusing cached image/grid if unchanged
    pub fn set_wallpaper(&mut self, config: Option<WallpaperConfig>) {
        match (&mut self.wallpaper, config) {
            (Some(comp), Some(cfg)) => comp.set_config(cfg),
            (None, Some(cfg)) => self.wallpaper = Some(WallpaperCompositor::new(cfg)),
            (_, None) => self.wallpaper = None,
        }
    }

    /// Forces a full reload of the background wallpaper image from disk
    pub fn reload_wallpaper(&mut self, config: Option<WallpaperConfig>) {
        self.wallpaper = config.map(WallpaperCompositor::new);
    }

    /// Enables or disables full-resolution framebuffer pixel wallpaper mode (`-i` / `--image`).
    pub fn set_framebuffer_image_mode(&mut self, enabled: bool) {
        self.framebuffer_image_mode = enabled;
    }

    /// Returns whether full-resolution framebuffer pixel wallpaper mode (`-i` / `--image`) is active.
    pub fn is_framebuffer_image_mode(&self) -> bool {
        self.framebuffer_image_mode
    }

    /// Updates configuration
    pub fn set_config(&mut self, config: BashMenuConfig) {
        let delay = config.help_gutter_delay();
        self.gutter_hover
            .set_duration(std::time::Duration::from_secs_f64(delay.max(0.0)));
        self.config = config;
    }

    /// Update theme styles
    pub fn set_styles(&mut self, styles: ResolvedThemeStyles) {
        self.styles = styles;
    }

    /// Update nerd fonts rendering mode (runtime glyph capability; does not
    /// overwrite `self.config.settings.use_nerd_fonts`).
    pub fn set_use_nerd_fonts(&mut self, use_nerd: bool) {
        self.use_nerd_fonts = use_nerd;
    }

    /// Update status gutter template or value
    pub fn set_status_gutter(&mut self, gutter: String) {
        self.status_gutter = gutter;
    }

    /// Updates the status gutter only when `gutter` differs from the current
    /// value. Returns `true` if changed and a redraw is needed.
    pub fn update_status_gutter(&mut self, gutter: String) -> bool {
        if self.status_gutter != gutter {
            self.status_gutter = gutter;
            true
        } else {
            false
        }
    }

    /// Returns `true` if the active HTML layout contains an `<object type="clock" />`.
    pub fn has_clock_widget(&self) -> bool {
        self.layout.has_clock_object()
    }

    /// Returns `true` if the active HTML layout contains an `<object type="spinner" />`
    /// or any visible menu title/item/gutter/plugin text contains inline `[spinner...]` / `<spinner...>`.
    pub fn has_spinner_widget(&self) -> bool {
        if self.layout.has_spinner_object() {
            return true;
        }
        if crate::bbcode::contains_spinner_markup(&self.status_gutter) {
            return true;
        }
        let level = self.current_level();
        if crate::bbcode::contains_spinner_markup(&level.title)
            || level
                .items
                .iter()
                .any(|item| crate::bbcode::contains_spinner_markup(&item.label))
        {
            return true;
        }
        self.plugin_outputs
            .values()
            .flatten()
            .any(|line| crate::bbcode::contains_spinner_markup(line))
    }

    /// Updates the live background clock/timer/stopwatch badge shown in the status
    /// gutter. Returns `true` if changed and a redraw is needed.
    pub fn set_clock_badge(&mut self, badge: Option<String>) -> bool {
        if self.clock_badge != badge {
            self.clock_badge = badge;
            true
        } else {
            false
        }
    }

    /// Updates the live background profile sync badge shown in the status
    /// gutter. Returns `true` if changed and a redraw is needed.
    pub fn set_sync_badge(&mut self, badge: Option<String>) -> bool {
        if self.sync_badge != badge {
            self.sync_badge = badge;
            true
        } else {
            false
        }
    }

    /// Returns the effective status-gutter tokens, including any active
    /// background clock and profile-sync badges. Shared across rendering and
    /// mouse hit-testing so gutter geometry always matches.
    fn effective_status_tokens(&self) -> Vec<&str> {
        let mut tokens: Vec<&str> = if self.status_gutter.is_empty() {
            Vec::new()
        } else {
            self.status_gutter
                .split('|')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .collect()
        };
        if let Some(ref badge) = self.clock_badge {
            tokens.push(badge.as_str());
        }
        if let Some(ref badge) = self.sync_badge {
            tokens.push(badge.as_str());
        }
        tokens
    }

    /// Sets whether selection indicators are displayed
    pub fn set_show_indicator(&mut self, show: bool) {
        self.show_indicator = show;
    }

    /// Whether selection indicators are currently enabled
    pub fn show_indicator(&self) -> bool {
        self.show_indicator
    }

    /// Sets whether menu item icons are displayed
    pub fn set_show_icon(&mut self, show: bool) {
        self.show_icon = show;
    }

    /// Whether menu item icons are currently enabled
    pub fn show_icon(&self) -> bool {
        self.show_icon
    }

    /// Sets whether shortcut numbers/letters are displayed
    pub fn set_show_shortcuts(&mut self, show: bool) {
        self.show_shortcuts = show;
    }

    /// Sets whether menu dividers are displayed
    pub fn set_show_dividers(&mut self, show: bool) {
        self.show_dividers = show;
    }

    /// Whether menu dividers are currently enabled
    pub fn show_dividers(&self) -> bool {
        self.show_dividers
    }

    /// Toggles shortcut display on/off
    pub fn toggle_shortcuts(&mut self) -> bool {
        self.show_shortcuts = !self.show_shortcuts;
        self.show_shortcuts
    }

    /// Whether shortcuts are currently visible
    pub fn show_shortcuts(&self) -> bool {
        self.show_shortcuts
    }

    /// Reload the menu with a new schema while preserving active submenu/notebook navigation state.
    pub fn reload_menu(&mut self, menu: MenuSchema) {
        let old_stack = std::mem::take(&mut self.stack);
        let root_sel = old_stack.first().map(|l| l.selected_idx).unwrap_or(0);
        let root_scroll = old_stack.first().map(|l| l.scroll_offset).unwrap_or(0);
        let root_source_file = old_stack.first().and_then(|l| l.source_file.clone());

        let mut new_stack = vec![MenuLevel {
            title: menu.title,
            items: menu.items,
            selected_idx: root_sel,
            scroll_offset: root_scroll,
            is_notebook: false,
            is_notebooks_root: false,
            notebook_file: None,
            is_external_menu: false,
            source_file: root_source_file,
        }];

        if let Some(root) = new_stack.first_mut() {
            if !root.items.is_empty() && root.selected_idx >= root.items.len() {
                root.selected_idx = root.items.len() - 1;
            }
        }

        for level_idx in 1..old_stack.len() {
            let prev_old = &old_stack[level_idx - 1];
            let curr_old = &old_stack[level_idx];

            if curr_old.is_notebook {
                if let Some(ref fp) = curr_old.notebook_file {
                    let rebuilt = if curr_old.is_notebooks_root {
                        bashmenu_core::build_notebooks_root_submenu(
                            std::path::Path::new(fp),
                            &curr_old.title,
                        )
                        .ok()
                    } else {
                        bashmenu_core::load_notebook(fp)
                            .ok()
                            .map(|nb| bashmenu_core::build_notebook_submenu(fp, &nb))
                    };
                    if let Some(sub) = rebuilt {
                        let mut sel = curr_old.selected_idx;
                        if !sub.items.is_empty() && sel >= sub.items.len() {
                            sel = sub.items.len() - 1;
                        }
                        new_stack.push(MenuLevel {
                            title: sub.title,
                            items: sub.items,
                            selected_idx: sel,
                            scroll_offset: curr_old.scroll_offset,
                            is_notebook: true,
                            is_notebooks_root: curr_old.is_notebooks_root,
                            notebook_file: Some(fp.clone()),
                            is_external_menu: false,
                            source_file: curr_old.source_file.clone(),
                        });
                        continue;
                    }
                }
                break;
            }

            if curr_old.is_external_menu {
                if let Some(ref fp) = curr_old.source_file {
                    if let Ok(ext_menu) = bashmenu_core::load_menu(fp) {
                        let mut sel = curr_old.selected_idx;
                        if !ext_menu.items.is_empty() && sel >= ext_menu.items.len() {
                            sel = ext_menu.items.len() - 1;
                        }
                        let title = if ext_menu.title.trim().is_empty() {
                            curr_old.title.clone()
                        } else {
                            ext_menu.title
                        };
                        new_stack.push(MenuLevel {
                            title,
                            items: ext_menu.items,
                            selected_idx: sel,
                            scroll_offset: curr_old.scroll_offset,
                            is_notebook: false,
                            is_notebooks_root: false,
                            notebook_file: None,
                            is_external_menu: true,
                            source_file: Some(fp.clone()),
                        });
                        continue;
                    }
                }
                break;
            }

            let Some(parent_level) = new_stack.last() else {
                break;
            };
            let parent_items = &parent_level.items;
            let matching_sub = parent_items
                .get(prev_old.selected_idx)
                .and_then(|it| it.submenu.as_ref())
                .or_else(|| {
                    parent_items
                        .iter()
                        .find(|it| {
                            it.submenu
                                .as_ref()
                                .map(|s| s.title == curr_old.title)
                                .unwrap_or(false)
                        })
                        .and_then(|it| it.submenu.as_ref())
                });

            if let Some(sub) = matching_sub {
                let mut sel = curr_old.selected_idx;
                if !sub.items.is_empty() && sel >= sub.items.len() {
                    sel = sub.items.len() - 1;
                }
                let inherited_source = new_stack.last().and_then(|l| l.source_file.clone());
                new_stack.push(MenuLevel {
                    title: sub.title.clone(),
                    items: sub.items.clone(),
                    selected_idx: sel,
                    scroll_offset: curr_old.scroll_offset,
                    is_notebook: false,
                    is_notebooks_root: false,
                    notebook_file: None,
                    is_external_menu: false,
                    source_file: inherited_source,
                });
            } else {
                break;
            }
        }

        self.stack = new_stack;
        self.ensure_selectable();
        self.marquee_tracker.reset();
    }

    /// Whether the currently displayed menu level is a notebook or notebooks-root view
    pub fn is_current_notebook(&self) -> bool {
        self.current_level().is_notebook
    }

    /// Whether the currently displayed menu level is the root notebooks directory
    pub fn is_current_notebooks_root(&self) -> bool {
        self.current_level().is_notebooks_root
    }

    /// Notebook or notebooks-root directory path if currently inside a notebook view
    pub fn current_notebook_file(&self) -> Option<&str> {
        self.current_level().notebook_file.as_deref()
    }

    /// Title of the currently displayed menu level
    pub fn current_level_title(&self) -> &str {
        &self.current_level().title
    }

    /// Sets the canonical source `.mnu` file path of the root menu level.
    pub fn set_root_source_file(&mut self, filepath: String) {
        if let Some(root) = self.stack.first_mut() {
            root.source_file = Some(filepath);
        }
    }

    /// Returns the source `.mnu` file path owning the currently displayed level.
    pub fn current_source_menu_file(&self) -> Option<&str> {
        self.current_level().source_file.as_deref()
    }

    /// Returns `true` if any active level on the stack already comes from `canonical_path`.
    pub fn contains_source_file(&self, canonical_path: &str) -> bool {
        self.stack
            .iter()
            .any(|l| l.source_file.as_deref() == Some(canonical_path))
    }

    /// Pushes a linked external `.mnu` file onto the stack verbatim (no auto-injected items).
    pub fn push_external_menu(&mut self, title: String, items: Vec<MenuItem>, filepath: String) {
        self.stack.push(MenuLevel {
            title,
            items,
            selected_idx: 0,
            scroll_offset: 0,
            is_notebook: false,
            is_notebooks_root: false,
            notebook_file: None,
            is_external_menu: true,
            source_file: Some(filepath),
        });
        self.ensure_selectable();
        self.marquee_tracker.reset();
    }

    /// Pushes a dynamic notebooks-root submenu onto the stack (subfolders only, no notes)
    pub fn push_notebooks_root(&mut self, title: String, items: Vec<MenuItem>, root_dir: String) {
        let inherited_source = self.current_level().source_file.clone();
        self.stack.push(MenuLevel {
            title,
            items,
            selected_idx: 0,
            scroll_offset: 0,
            is_notebook: true,
            is_notebooks_root: true,
            notebook_file: Some(root_dir),
            is_external_menu: false,
            source_file: inherited_source,
        });
        self.ensure_selectable();
    }

    /// Pushes a dynamic notebook notes submenu onto the stack
    pub fn push_notebook(&mut self, title: String, items: Vec<MenuItem>, filepath: String) {
        let inherited_source = self.current_level().source_file.clone();
        self.stack.push(MenuLevel {
            title,
            items,
            selected_idx: 0,
            scroll_offset: 0,
            is_notebook: true,
            is_notebooks_root: false,
            notebook_file: Some(filepath),
            is_external_menu: false,
            source_file: inherited_source,
        });
        self.ensure_selectable();
    }

    /// Reloads current notebook menu items and keeps or updates target selection
    pub fn reload_current_notebook(&mut self, items: Vec<MenuItem>, select_title: Option<&str>) {
        let level = self.current_level_mut();
        level.items = items;
        if let Some(target) = select_title {
            for (idx, it) in level.items.iter().enumerate() {
                if it.label == target {
                    level.selected_idx = idx;
                    break;
                }
            }
        }
        level.selected_idx = level.selected_idx.min(level.items.len().saturating_sub(1));
        self.ensure_selectable();
    }

    /// Update plugin rows rendered below menu items
    pub fn set_plugin_rows(&mut self, rows: Vec<PluginDisplayRow>) {
        self.plugin_rows = rows;
    }

    /// Update cached `{plugin:<script>}` outputs for HTML plugin fragments
    pub fn set_plugin_outputs(&mut self, outputs: std::collections::HashMap<String, Vec<String>>) {
        self.plugin_outputs = outputs;
    }

    /// Update the set of in-flight plugin command keys currently executing in background threads.
    pub fn set_plugin_in_flight(&mut self, in_flight: std::collections::HashSet<String>) {
        self.plugin_in_flight = in_flight;
    }

    /// Update the active spinner animation style used for loading placeholders and layout spinners.
    pub fn set_spinner_style(&mut self, style: crate::spinner::SpinnerStyle) {
        self.spinner_style = style;
    }

    /// Current active menu items
    pub fn current_items(&self) -> &[MenuItem] {
        &self.current_level().items
    }

    /// Current selected index
    pub fn selected_index(&self) -> usize {
        self.current_level().selected_idx
    }

    /// Calculates the expanded help gutter dimensions and layout.
    ///
    /// - Normal state: returns `(normal_rows, normal_layouts)` where `normal_rows` is clamped to 1..=2.
    /// - Expanded state: expands upward on the left side of `sep_x` to as many rows as needed
    ///   to display all help tokens and shortcuts, bounded so it never interferes with the visible menu items.
    ///   Plugins beneath the expansion area are allowed to be temporarily covered.
    fn calculate_help_layout(
        &self,
        area: Rect,
        left_gutter_w: usize,
        normal_rows: usize,
        help_token_refs: &[&str],
    ) -> (usize, Vec<crate::gutter::GutterLineLayout>) {
        let max_gutter_rows = self.gutter_max_rows();
        let status_on_top = self.layout.has_status_gutter()
            && self.layout.gutter_mode() == GutterLayoutMode::TopStatusBottomHelp;
        let top_header_rows: u16 = if status_on_top { 3 } else { 1 };
        let content_start_y = area.y + top_header_rows + self.layout.body.padding.top;
        let normal_gutter_border_y = area.y + area.height.saturating_sub(2 + normal_rows as u16);
        let content_avail_h = normal_gutter_border_y.saturating_sub(content_start_y) as usize;

        let level = self.current_level();
        let selected = level.selected_idx;
        let mut offset = level.scroll_offset;
        if selected < offset {
            offset = selected;
        } else if selected >= offset + content_avail_h {
            offset = selected.saturating_sub(content_avail_h.saturating_sub(1));
        }
        let menu_needed_h = level
            .items
            .len()
            .saturating_sub(offset)
            .min(content_avail_h);
        let menu_bottom_y = content_start_y + menu_needed_h as u16;

        let bot_y = area.y + area.height.saturating_sub(1);
        let free_below_menu = if bot_y > menu_bottom_y + 1 {
            ((bot_y - menu_bottom_y - 1) as usize).max(normal_rows)
        } else {
            normal_rows
        };
        let layout_cap = self.gutter_expanded_max_rows(area.height as usize, normal_rows);
        // Allow expanding into free/plugin rows below the menu, or up to the
        // layout's `expanded-max-height` (default 50%) when the menu fills the pane.
        let max_allowed = free_below_menu.max(layout_cap);

        let is_expanded = self.gutter_hover.is_expanded()
            && has_hidden_gutter_text(help_token_refs, left_gutter_w, max_gutter_rows)
            && area.height >= 7;

        if is_expanded && max_allowed > normal_rows {
            let layouts =
                wrap_spread_help_gutter_layout(help_token_refs, left_gutter_w, max_allowed);
            let help_rows = layouts.len().clamp(normal_rows, max_allowed);
            (help_rows, layouts)
        } else {
            let normal_layouts =
                wrap_spread_help_gutter_layout(help_token_refs, left_gutter_w, normal_rows);
            (normal_rows, normal_layouts)
        }
    }

    /// Returns the screen center coordinate of the currently selected menu item
    /// row, or viewport center if no items exist or area is invalid.
    pub fn selected_item_anchor(&self, area: Rect) -> (u16, u16) {
        if area.width < 10 || area.height < 5 {
            return (area.x + area.width / 2, area.y + area.height / 2);
        }
        let level = self.current_level();
        let selected = level.selected_idx;
        let offset = level.scroll_offset;

        let content_start_y = area.y + 2;
        let mut status_tokens: Vec<&str> = if self.status_gutter.is_empty() {
            Vec::new()
        } else {
            self.status_gutter
                .split('|')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .collect()
        };
        if let Some(ref badge) = self.clock_badge {
            status_tokens.push(badge.as_str());
        }
        if let Some(ref badge) = self.sync_badge {
            status_tokens.push(badge.as_str());
        }
        let (left_gutter_w, right_gutter_w, _) =
            calculate_gutter_dimensions(area.width as usize, &status_tokens);
        let help_tokens = self.get_help_tokens();
        let help_token_refs: Vec<&str> = help_tokens.iter().map(|s| s.as_str()).collect();
        let normal_lines = wrap_spread_help_gutter(&help_token_refs, left_gutter_w, 2);
        let status_lines = wrap_gutter_tokens(&status_tokens, right_gutter_w, 2);
        let normal_rows = (normal_lines.len().max(status_lines.len())).clamp(1, 2);
        let gutter_border_y = area.y + area.height.saturating_sub(2 + normal_rows as u16);

        let row_y = if self.layout.menu_scroll_mode().is_carousel() {
            let avail_h = gutter_border_y.saturating_sub(content_start_y);
            content_start_y + avail_h / 2
        } else {
            content_start_y + (selected.saturating_sub(offset)) as u16
        };
        let anchor_y = row_y
            .min(gutter_border_y.saturating_sub(1))
            .max(content_start_y);
        let anchor_x = area.x + area.width / 2;

        (anchor_x, anchor_y)
    }

    /// Returns the currently selected MenuItem in the active level
    pub fn selected_item(&self) -> Option<&MenuItem> {
        let level = self.current_level();
        level.items.get(level.selected_idx)
    }

    /// Returns the hierarchical index path to the currently selected item
    pub fn selected_path(&self) -> Vec<usize> {
        let mut path = Vec::new();
        for level in &self.stack {
            if level.is_notebook {
                break;
            }
            path.push(level.selected_idx);
        }
        path
    }

    /// Returns the active hierarchical title chain from root down to the selected item
    pub fn active_title_chain(&self) -> Vec<String> {
        let mut chain = Vec::new();
        for level in &self.stack {
            if level.is_notebook {
                break;
            }
            if let Some(item) = level.items.get(level.selected_idx) {
                let clean = crate::strip_bbcode(&item.label).trim().to_string();
                if !clean.is_empty() {
                    chain.push(clean);
                }
            }
        }
        chain
    }

    /// Returns the index path to the selected item relative to the active `.mnu` file root
    /// (starting at the nearest linked external menu level, or root `0`).
    pub fn selected_path_within_current_file(&self) -> Vec<usize> {
        let start = self
            .stack
            .iter()
            .rposition(|l| l.is_external_menu)
            .unwrap_or(0);
        let mut path = Vec::new();
        for level in &self.stack[start..] {
            if level.is_notebook {
                break;
            }
            path.push(level.selected_idx);
        }
        path
    }

    /// Returns the active title chain relative to the active `.mnu` file root.
    pub fn active_title_chain_within_current_file(&self) -> Vec<String> {
        let start = self
            .stack
            .iter()
            .rposition(|l| l.is_external_menu)
            .unwrap_or(0);
        let mut chain = Vec::new();
        for level in &self.stack[start..] {
            if level.is_notebook {
                break;
            }
            if let Some(item) = level.items.get(level.selected_idx) {
                let clean = crate::strip_bbcode(&item.label).trim().to_string();
                if !clean.is_empty() {
                    chain.push(clean);
                }
            }
        }
        chain
    }

    /// Returns the titles of all active menu tiers on the navigation stack.
    pub fn menu_level_titles(&self) -> Vec<String> {
        self.stack.iter().map(|l| l.title.clone()).collect()
    }

    /// Returns the number of levels currently on the navigation stack.
    pub fn stack_depth(&self) -> usize {
        self.stack.len()
    }

    /// Returns the vertical scroll row offset for the active menu level.
    pub fn current_scroll_offset(&self) -> usize {
        self.current_level().scroll_offset
    }

    /// Advances the item selection down by a page increment.
    pub fn page_down(&mut self, page_size: usize) {
        let level = self.current_level_mut();
        if level.items.is_empty() {
            return;
        }
        let target = (level.selected_idx + page_size).min(level.items.len() - 1);
        level.selected_idx = target;
        self.ensure_selectable();
        self.marquee_tracker.reset();
    }

    /// Moves the item selection up by a page increment.
    pub fn page_up(&mut self, page_size: usize) {
        let level = self.current_level_mut();
        if level.items.is_empty() {
            return;
        }
        let target = level.selected_idx.saturating_sub(page_size);
        level.selected_idx = target;
        self.ensure_selectable();
        self.marquee_tracker.reset();
    }

    /// Returns an immutable reference to the active top menu level on the navigation stack.
    fn current_level(&self) -> &MenuLevel {
        self.stack.last().expect("Menu stack must not be empty")
    }

    /// Returns a mutable reference to the active top menu level on the navigation stack.
    fn current_level_mut(&mut self) -> &mut MenuLevel {
        self.stack.last_mut().expect("Menu stack must not be empty")
    }

    /// Ensures selected index does not land on a divider or non-selectable item
    pub fn ensure_selectable(&mut self) {
        let level = self.current_level_mut();
        if level.items.is_empty() {
            return;
        }

        if level.items[level.selected_idx].is_divider() {
            // Find next non-divider
            for i in level.selected_idx..level.items.len() {
                if !level.items[i].is_divider() {
                    level.selected_idx = i;
                    return;
                }
            }
            // Or previous non-divider
            for i in (0..level.selected_idx).rev() {
                if !level.items[i].is_divider() {
                    level.selected_idx = i;
                    return;
                }
            }
        }
    }

    /// Advances the marquee ticker. Returns true if offset changed (redraw needed).
    pub fn tick_marquee(&mut self) -> bool {
        self.marquee_tracker.tick()
    }

    /// Returns `true` if the most recent render had any overflowing label,
    /// title, or plugin row that requires marquee scrolling.
    pub fn has_active_marquee(&self) -> bool {
        self.has_marquee_overflow
    }

    /// Returns the remaining duration until a stationary help-gutter hover
    /// expands, or `None` if no hover countdown is active.
    pub fn hover_timeout_remaining(&self) -> Option<std::time::Duration> {
        self.gutter_hover.remaining_timeout()
    }

    /// Resets the marquee ticker.
    pub fn reset_marquee(&mut self) {
        self.marquee_tracker.reset();
    }

    /// Move selection cursor down (wrapping around when enabled by layout)
    pub fn move_down(&mut self) {
        let wrap = self.layout.menu_wrap();
        let level = self.current_level_mut();
        if level.items.is_empty() {
            return;
        }

        let orig_idx = level.selected_idx;
        let len = level.items.len();
        let mut idx = level.selected_idx;
        let mut moved = false;
        while idx + 1 < len {
            idx += 1;
            if !level.items[idx].is_divider() {
                level.selected_idx = idx;
                moved = true;
                break;
            }
        }
        if !moved && wrap {
            for i in 0..orig_idx {
                if !level.items[i].is_divider() {
                    level.selected_idx = i;
                    break;
                }
            }
        }
        if level.selected_idx != orig_idx {
            self.marquee_tracker.reset();
        }
    }

    /// Move selection cursor up (wrapping around when enabled by layout)
    pub fn move_up(&mut self) {
        let wrap = self.layout.menu_wrap();
        let level = self.current_level_mut();
        if level.items.is_empty() {
            return;
        }

        let orig_idx = level.selected_idx;
        let mut idx = level.selected_idx;
        let mut moved = false;
        while idx > 0 {
            idx -= 1;
            if !level.items[idx].is_divider() {
                level.selected_idx = idx;
                moved = true;
                break;
            }
        }
        if !moved && wrap {
            for i in (orig_idx + 1..level.items.len()).rev() {
                if !level.items[i].is_divider() {
                    level.selected_idx = i;
                    break;
                }
            }
        }
        if level.selected_idx != orig_idx {
            self.marquee_tracker.reset();
        }
    }

    /// Handles keyboard event without modifier flags.
    pub fn handle_key(&mut self, code: KeyCode) -> MenuAction {
        self.handle_key_with_modifiers(code, KeyModifiers::NONE)
    }

    /// Handles keyboard event with explicit modifier flags (e.g. `Alt+N`, `Alt+M`, `Alt+D`).
    pub fn handle_key_with_modifiers(
        &mut self,
        code: KeyCode,
        modifiers: KeyModifiers,
    ) -> MenuAction {
        self.gutter_hover.handle_interaction();
        let has_alt = modifiers.contains(KeyModifiers::ALT);
        let has_ctrl = modifiers.contains(KeyModifiers::CONTROL);
        let is_horizontal_carousel = self.is_horizontal_carousel();
        let is_rtl = self.is_rtl();
        match code {
            KeyCode::Up if !has_alt && !has_ctrl => {
                if is_horizontal_carousel {
                    self.go_back_submenu_only()
                } else {
                    self.move_up();
                    MenuAction::None
                }
            }
            KeyCode::Down if !has_alt && !has_ctrl => {
                if is_horizontal_carousel {
                    self.enter_child_menu_only()
                } else {
                    self.move_down();
                    MenuAction::None
                }
            }
            KeyCode::Left if !has_alt && !has_ctrl => {
                if is_horizontal_carousel {
                    self.move_up();
                    MenuAction::None
                } else if is_rtl {
                    self.enter_child_menu_only()
                } else {
                    self.go_back_submenu_only()
                }
            }
            KeyCode::Right if !has_alt && !has_ctrl => {
                if is_horizontal_carousel {
                    self.move_down();
                    MenuAction::None
                } else if is_rtl {
                    self.go_back_submenu_only()
                } else {
                    self.enter_child_menu_only()
                }
            }
            KeyCode::Home => {
                let level = self.current_level_mut();
                level.selected_idx = 0;
                self.ensure_selectable();
                self.marquee_tracker.reset();
                MenuAction::None
            }
            KeyCode::End => {
                let level = self.current_level_mut();
                if !level.items.is_empty() {
                    level.selected_idx = level.items.len() - 1;
                    self.ensure_selectable();
                }
                self.marquee_tracker.reset();
                MenuAction::None
            }
            KeyCode::PageDown => {
                self.page_down(10);
                MenuAction::None
            }
            KeyCode::PageUp => {
                self.page_up(10);
                MenuAction::None
            }
            KeyCode::Char('g') | KeyCode::Char('G') if has_ctrl && !has_alt => {
                MenuAction::ToggleHelpGutter
            }
            KeyCode::Enter => self.activate_selected(),
            KeyCode::Esc | KeyCode::Backspace => self.go_back(),
            KeyCode::Char('q') if !has_alt && !has_ctrl => self.go_back(),
            KeyCode::Insert if self.is_current_notebook() => {
                if let Some(fp) = self.current_notebook_file() {
                    if self.is_current_notebooks_root() {
                        MenuAction::NewNotebookFolder(fp.to_string())
                    } else {
                        MenuAction::NewNote(fp.to_string())
                    }
                } else {
                    MenuAction::None
                }
            }
            KeyCode::Char('n') | KeyCode::Char('N') if has_alt && self.is_current_notebook() => {
                if let Some(fp) = self.current_notebook_file() {
                    if self.is_current_notebooks_root() {
                        MenuAction::NewNotebookFolder(fp.to_string())
                    } else {
                        MenuAction::NewNote(fp.to_string())
                    }
                } else {
                    MenuAction::None
                }
            }
            KeyCode::Char('f') | KeyCode::Char('F')
                if has_alt && self.is_current_notebook() && !self.is_current_notebooks_root() =>
            {
                if let Some(fp) = self.current_notebook_file() {
                    MenuAction::NewNotebookFolder(fp.to_string())
                } else {
                    MenuAction::None
                }
            }
            KeyCode::Char('m') | KeyCode::Char('M') if has_alt && self.is_current_notebook() => {
                let level = self.current_level();
                if level.selected_idx < level.items.len() {
                    let sel = &level.items[level.selected_idx];
                    if sel.r#type == MenuItemType::NotebookNote {
                        MenuAction::RenameNote(sel.label.clone())
                    } else if sel.r#type == MenuItemType::Notebook {
                        if let Some(fp) = sel.file.as_deref().or(sel.action.as_deref()) {
                            MenuAction::RenameNotebookFolder {
                                folder_path: fp.to_string(),
                                current_title: sel.label.clone(),
                            }
                        } else {
                            MenuAction::None
                        }
                    } else {
                        MenuAction::None
                    }
                } else {
                    MenuAction::None
                }
            }
            KeyCode::Delete if self.is_current_notebook() => {
                let level = self.current_level();
                if level.selected_idx < level.items.len() {
                    let sel = &level.items[level.selected_idx];
                    if sel.r#type == MenuItemType::NotebookNote {
                        MenuAction::DeleteNote(sel.label.clone())
                    } else if sel.r#type == MenuItemType::Notebook {
                        if let Some(fp) = sel.file.as_deref().or(sel.action.as_deref()) {
                            MenuAction::DeleteNotebookFolder {
                                folder_path: fp.to_string(),
                                title: sel.label.clone(),
                            }
                        } else {
                            MenuAction::None
                        }
                    } else {
                        MenuAction::None
                    }
                } else {
                    MenuAction::None
                }
            }
            KeyCode::Char('d') | KeyCode::Char('D') if has_alt && self.is_current_notebook() => {
                let level = self.current_level();
                if level.selected_idx < level.items.len() {
                    let sel = &level.items[level.selected_idx];
                    if sel.r#type == MenuItemType::NotebookNote {
                        MenuAction::DeleteNote(sel.label.clone())
                    } else if sel.r#type == MenuItemType::Notebook {
                        if let Some(fp) = sel.file.as_deref().or(sel.action.as_deref()) {
                            MenuAction::DeleteNotebookFolder {
                                folder_path: fp.to_string(),
                                title: sel.label.clone(),
                            }
                        } else {
                            MenuAction::None
                        }
                    } else {
                        MenuAction::None
                    }
                } else {
                    MenuAction::None
                }
            }
            KeyCode::Char(c) if !has_alt && !has_ctrl && c.is_ascii_digit() && c != '0' => {
                // Number shortcuts 1..9
                let target_num = (c as u8 - b'0') as usize;
                self.activate_shortcut_index(target_num)
            }
            KeyCode::Char(c)
                if !has_alt && !has_ctrl && self.show_shortcuts && c.is_ascii_lowercase() =>
            {
                // Letter shortcuts a..z
                let target_num = 10 + (c as u8 - b'a') as usize;
                self.activate_shortcut_index(target_num)
            }
            KeyCode::Char(c)
                if !has_alt && !has_ctrl && self.show_shortcuts && c.is_ascii_uppercase() =>
            {
                // Letter shortcuts A..Z
                let target_num = 36 + (c as u8 - b'A') as usize;
                self.activate_shortcut_index(target_num)
            }
            _ => MenuAction::None,
        }
    }

    /// Resolves a built-in action macro (e.g. `"{help}"`, `"{refresh}"`,
    /// `"{back}"`, `"{select}"`, `"{toggle_gutter}"`) into its [`MenuAction`].
    pub fn action_for_builtin_macro(&mut self, macro_str: &str) -> Option<MenuAction> {
        match macro_str.trim().to_ascii_lowercase().as_str() {
            "{help}" => Some(MenuAction::Help),
            "{theme_picker}" => Some(MenuAction::ThemeSelector),
            "{layout_picker}" => Some(MenuAction::LayoutPicker),
            "{note_layout_picker}" => Some(MenuAction::NoteLayoutPicker),
            "{mouse_settings}" => Some(MenuAction::MouseSettings),
            "{calculator}" | "{calc}" => Some(MenuAction::Calculator),
            "{clock}" => Some(MenuAction::Clock),
            "{sync}" => Some(MenuAction::Sync),
            "{export_config}" => Some(MenuAction::ExportConfig),
            "{import_config}" => Some(MenuAction::ImportConfig),
            "{text_editor}" => Some(MenuAction::LaunchEditor),
            "{menu_editor}" => Some(MenuAction::EditMenu),
            "{refresh}" => Some(MenuAction::Reload),
            "{keys_toggle}" => Some(MenuAction::ToggleShortcuts),
            "{user_gutter}" => Some(MenuAction::ConfigureGutter),
            "{theme_editor}" => Some(MenuAction::LaunchThemeEditor),
            "{shortcut_editor}" => Some(MenuAction::LaunchShortcutEditor),
            "{env}" | "{environment}" => Some(MenuAction::ShowEnv),
            "{back}" => Some(self.go_back()),
            "{select}" => Some(self.activate_selected()),
            "{toggle_gutter}" => Some(MenuAction::ToggleHelpGutter),
            _ => None,
        }
    }

    /// Formats a shortcut key string into a bracketed gutter badge
    /// (e.g. `[F1]`, `[CTRL+G]`, `[<L> C]`).
    fn format_gutter_key(key: &str) -> String {
        let trimmed = key.trim();
        let norm = bashmenu_core::normalize_key_spec(trimmed);
        if let Some(rest) = norm.strip_prefix("<leader> ") {
            return format!("[<L> {}]", rest.trim().to_uppercase());
        }
        if (trimmed.starts_with('<') && trimmed.ends_with('>'))
            || (trimmed.starts_with('[') && trimmed.ends_with(']'))
        {
            trimmed.to_uppercase()
        } else {
            format!("[{}]", trimmed.to_uppercase())
        }
    }

    /// Returns the contextual help tokens displayed in the help gutter.
    ///
    /// - In notebook view: displays only notebook-related actions.
    /// - In main menu view: renders enabled entries from `shortcuts.yml` with
    ///   `show_in_gutter: true` (including opt-in leader chords formatted as
    ///   `[<L> KEY]`) in their exact configured order, followed by the
    ///   configured `leader_key` hint last.
    pub fn get_help_tokens(&self) -> Vec<String> {
        if self.is_current_notebook() {
            let rename = t!("common.gutters.rename_note");
            let delete = t!("common.gutters.delete_note");
            let back = t!("common.gutters.back");
            if self.is_current_notebooks_root() {
                let new_nb = t!("common.gutters.new_notebook");
                let open = t!("common.gutters.open_notebook");
                return vec![
                    format!("[INS]: {new_nb}"),
                    format!("[ENTER]: {open}"),
                    format!("[ALT+M]: {rename}"),
                    format!("[DEL]: {delete}"),
                    format!("[ESC]: {back}"),
                ];
            }
            let new_note = t!("common.gutters.new_note");
            let new_folder = t!("common.gutters.new_folder");
            let read = t!("common.gutters.read_note");
            return vec![
                format!("[INS]: {new_note}"),
                format!("[ALT+F]: {new_folder}"),
                format!("[ENTER]: {read}"),
                format!("[ALT+M]: {rename}"),
                format!("[DEL]: {delete}"),
                format!("[ESC]: {back}"),
            ];
        }

        let mut tokens: Vec<String> = Vec::new();
        for sc in &self.shortcuts {
            if !sc.enabled || !sc.show_in_gutter {
                continue;
            }
            let key = sc.key.trim();
            if key.is_empty() {
                continue;
            }
            let key_display = Self::format_gutter_key(key);
            let desc = sc.resolved_description();
            let desc_trimmed = desc.trim();
            let token = if desc_trimmed.is_empty() {
                key_display
            } else {
                format!("{}: {}", key_display, desc_trimmed)
            };
            if !tokens.contains(&token) {
                tokens.push(token);
            }
        }

        // Append configured leader key reference last
        let leader = self.leader_key.trim();
        if !leader.is_empty() {
            let leader_tok = format!(
                "{}: {}",
                Self::format_gutter_key(leader),
                t!("common.gutters.leader")
            );
            if !tokens.contains(&leader_tok) {
                tokens.push(leader_tok);
            }
        }

        tokens
    }

    /// Maps a clicked help gutter token (e.g., `[F1]: Help`) to its corresponding [`MenuAction`].
    fn action_for_gutter_token(&mut self, tok: &str) -> MenuAction {
        let tok_upper = tok.trim().to_uppercase();

        // 0. Check leader key reference token
        let leader = self.leader_key.trim();
        if !leader.is_empty() {
            let leader_badge = Self::format_gutter_key(leader);
            if tok_upper.starts_with(&leader_badge) {
                return MenuAction::ActivateLeader;
            }
        }

        // 1. Check configured shortcuts in order (non-notebook view)
        if !self.is_current_notebook() {
            let matched_sc = self.shortcuts.iter().find(|sc| {
                if !sc.enabled {
                    return false;
                }
                let key_norm = sc.key.trim().to_uppercase();
                if key_norm.is_empty() {
                    return false;
                }
                let key_bracket = Self::format_gutter_key(&sc.key);
                tok_upper.starts_with(&key_bracket)
                    || tok_upper.starts_with(&format!("<{}>", key_norm))
                    || tok_upper.starts_with(&key_norm)
            });

            if let Some(sc) = matched_sc.cloned() {
                if let Some(m) = sc.builtin_macro() {
                    if let Some(act) = self.action_for_builtin_macro(m) {
                        return act;
                    }
                }
                let item = sc.to_menu_item();
                let is_ext_menu = item.r#type == MenuItemType::Menu
                    || item
                        .action
                        .as_deref()
                        .and_then(bashmenu_core::extract_menu_macro_path)
                        .is_some()
                    || item
                        .command
                        .as_deref()
                        .and_then(bashmenu_core::extract_menu_macro_path)
                        .is_some();
                return if item.r#type == MenuItemType::Notebook {
                    MenuAction::OpenNotebook(Box::new(item))
                } else if is_ext_menu {
                    MenuAction::OpenExternalMenu(Box::new(item))
                } else {
                    if let Some(ref cmd) = item.command {
                        if let Some(action) = self.action_for_builtin_macro(cmd) {
                            return action;
                        }
                    }
                    MenuAction::Execute(Box::new(item))
                };
            }
        }

        // 2. Notebook contextual gutter actions
        if !self.is_current_notebook() {
            return MenuAction::None;
        }
        if tok.contains("[ESC]")
            || tok.contains(": Back")
            || tok.ends_with(" Back")
            || tok.contains(&t!("common.gutters.back"))
        {
            self.go_back()
        } else if tok.contains("[ENTER]")
            || tok.contains("Select")
            || tok.contains("Read")
            || tok.contains("Open")
            || tok.contains(&t!("common.gutters.select"))
            || tok.contains(&t!("common.gutters.read_note"))
            || tok.contains(&t!("common.gutters.open_notebook"))
        {
            self.activate_selected()
        } else if tok.contains("[ALT+F]")
            || tok.contains("New Folder")
            || tok.contains(&t!("common.gutters.new_folder"))
        {
            if !self.is_current_notebooks_root() {
                self.current_notebook_file()
                    .map(|fp| MenuAction::NewNotebookFolder(fp.to_string()))
                    .unwrap_or(MenuAction::None)
            } else {
                MenuAction::None
            }
        } else if tok.contains("[INS]")
            || tok.contains("[ALT+N]")
            || tok.contains("New Note")
            || tok.contains("New Notebook")
            || tok.contains(&t!("common.gutters.new_note"))
            || tok.contains(&t!("common.gutters.new_notebook"))
        {
            let Some(fp) = self.current_notebook_file() else {
                return MenuAction::None;
            };
            if self.is_current_notebooks_root() {
                MenuAction::NewNotebookFolder(fp.to_string())
            } else {
                MenuAction::NewNote(fp.to_string())
            }
        } else if tok.contains("[ALT+M]")
            || tok.contains("Rename")
            || tok.contains(&t!("common.gutters.rename_note"))
        {
            if let Some(item) = self
                .current_level()
                .items
                .get(self.current_level().selected_idx)
            {
                if item.r#type == MenuItemType::NotebookNote {
                    MenuAction::RenameNote(item.label.clone())
                } else if item.r#type == MenuItemType::Notebook {
                    item.file
                        .as_deref()
                        .or(item.action.as_deref())
                        .map(|fp| MenuAction::RenameNotebookFolder {
                            folder_path: fp.to_string(),
                            current_title: item.label.clone(),
                        })
                        .unwrap_or(MenuAction::None)
                } else {
                    MenuAction::None
                }
            } else {
                MenuAction::None
            }
        } else if tok.contains("[DEL]")
            || tok.contains("[ALT+D]")
            || tok.contains("Delete")
            || tok.contains(&t!("common.gutters.delete_note"))
        {
            if let Some(item) = self
                .current_level()
                .items
                .get(self.current_level().selected_idx)
            {
                if item.r#type == MenuItemType::NotebookNote {
                    MenuAction::DeleteNote(item.label.clone())
                } else if item.r#type == MenuItemType::Notebook {
                    item.file
                        .as_deref()
                        .or(item.action.as_deref())
                        .map(|fp| MenuAction::DeleteNotebookFolder {
                            folder_path: fp.to_string(),
                            title: item.label.clone(),
                        })
                        .unwrap_or(MenuAction::None)
                } else {
                    MenuAction::None
                }
            } else {
                MenuAction::None
            }
        } else {
            MenuAction::None
        }
    }

    /// Handles immediate mouse event (invoking MouseDown immediately)
    pub fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) -> MenuAction {
        self.gutter_hover.handle_interaction();
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                let col = mouse.column;
                let row = mouse.row;
                let win = self.solved_window_rect(area);
                let max_gutter_rows = self.gutter_max_rows();

                // Check if inside solved layout window area
                if col >= win.x
                    && col < win.x + win.width
                    && row > win.y
                    && row < win.y + win.height.saturating_sub(1)
                {
                    let w = win.width as usize;
                    let has_help = self.layout.has_help_gutter();
                    let has_status = self.layout.has_status_gutter();
                    let status_on_top = has_status
                        && self.layout.gutter_mode() == GutterLayoutMode::TopStatusBottomHelp;
                    let has_bottom_status = has_status && !status_on_top;
                    let has_bottom_gutter = has_help || has_bottom_status;
                    let split_bottom = has_help && has_bottom_status;
                    let has_plugins = self.layout.has_plugins_section();
                    let status_tokens = self.effective_status_tokens();
                    let (left_gutter_w, right_gutter_w, sep_x) = if split_bottom {
                        calculate_gutter_dimensions(w, &status_tokens)
                    } else {
                        let full_w = w.saturating_sub(6);
                        (full_w, full_w, w.saturating_sub(1))
                    };

                    let help_tokens = self.get_help_tokens();
                    let help_token_refs: Vec<&str> =
                        help_tokens.iter().map(|s| s.as_str()).collect();
                    let normal_help = if has_help {
                        wrap_spread_help_gutter_layout(
                            &help_token_refs,
                            left_gutter_w,
                            max_gutter_rows,
                        )
                    } else {
                        Vec::new()
                    };

                    let status_lines = if has_bottom_status {
                        wrap_gutter_tokens(&status_tokens, right_gutter_w, max_gutter_rows)
                    } else {
                        Vec::new()
                    };
                    let normal_rows = if !has_bottom_gutter {
                        0
                    } else if split_bottom {
                        (normal_help.len().max(status_lines.len())).clamp(1, max_gutter_rows)
                    } else if has_help {
                        normal_help.len().clamp(1, max_gutter_rows)
                    } else {
                        status_lines.len().clamp(1, max_gutter_rows)
                    };

                    let (help_rows, help_layouts) = if has_help {
                        self.calculate_help_layout(
                            win,
                            left_gutter_w,
                            normal_rows,
                            &help_token_refs,
                        )
                    } else {
                        (0, Vec::new())
                    };
                    let bot_y = win.y + win.height.saturating_sub(1);
                    let help_border_y = if has_help {
                        bot_y.saturating_sub(help_rows as u16 + 1)
                    } else {
                        bot_y
                    };
                    let normal_gutter_border_y = if has_bottom_gutter {
                        win.y + win.height.saturating_sub(2 + normal_rows as u16)
                    } else {
                        bot_y
                    };

                    // 1. Check if click is on help gutter rows
                    if has_help
                        && row > help_border_y
                        && row < bot_y
                        && col >= win.x + 3
                        && col < win.x + sep_x as u16
                    {
                        let line_idx = (row - (help_border_y + 1)) as usize;
                        let rel_x = (col - (win.x + 3)) as usize;
                        if let Some((_, items)) = help_layouts.get(line_idx) {
                            for (i, (tok_str, start_c, _)) in items.iter().enumerate() {
                                let next_start = items
                                    .get(i + 1)
                                    .map(|(_, s, _)| *s)
                                    .unwrap_or(left_gutter_w);
                                if rel_x >= *start_c && rel_x < next_start {
                                    return self.action_for_gutter_token(tok_str);
                                }
                            }
                        }
                        return MenuAction::None;
                    }

                    // 2. Check if click is on status gutter rows
                    if status_on_top && row <= win.y + 2 {
                        return MenuAction::None;
                    }
                    if has_bottom_status
                        && row > normal_gutter_border_y
                        && row < bot_y
                        && (!split_bottom || col >= win.x + sep_x as u16)
                    {
                        return MenuAction::None;
                    }

                    // 3. Prefer HitMap recorded during render() for layout-independent hit-testing
                    match self.hit_map.hit_test(col, row) {
                        Some(HitTarget::ClockWidget(_)) => {
                            return MenuAction::Clock;
                        }
                        Some(HitTarget::MenuItem(item_idx)) => {
                            let idx = *item_idx;
                            let is_carousel = self.layout.menu_scroll_mode().is_carousel();
                            let level = self.current_level();
                            if idx < level.items.len() && !level.items[idx].is_divider() {
                                if is_carousel && idx != level.selected_idx {
                                    self.current_level_mut().selected_idx = idx;
                                    self.marquee_tracker.reset();
                                    return MenuAction::None;
                                }
                                self.current_level_mut().selected_idx = idx;
                                return self.activate_selected();
                            }
                        }
                        _ => {}
                    }

                    // 4. Fallback geometry calculation when handle_mouse is invoked prior to render()
                    // (only valid for linear vertical menus; carousels rely strictly on HitMap)
                    if self.layout.menu_scroll_mode().is_carousel() {
                        return MenuAction::None;
                    }
                    let top_header_rows = if status_on_top { 3 } else { 1 };
                    let item_start_y = win.y + top_header_rows + self.layout.body.padding.top;
                    let content_avail_h =
                        normal_gutter_border_y.saturating_sub(item_start_y) as usize;
                    let level = self.current_level();
                    let offset = level.scroll_offset;
                    let menu_needed_h = level
                        .items
                        .len()
                        .saturating_sub(offset)
                        .min(content_avail_h);
                    let remaining_h = content_avail_h.saturating_sub(menu_needed_h);
                    let active_plugin_rows =
                        if has_plugins && remaining_h > 0 && !self.plugin_rows.is_empty() {
                            remaining_h.min(self.plugin_rows.len())
                        } else {
                            0
                        };
                    let menu_display_h = content_avail_h.saturating_sub(active_plugin_rows);
                    let menu_bottom_y = item_start_y + menu_display_h as u16;

                    if row >= item_start_y && row < menu_bottom_y {
                        let row_idx = (row - item_start_y) as usize;
                        let item_idx = offset + row_idx;
                        if item_idx < level.items.len() && !level.items[item_idx].is_divider() {
                            self.current_level_mut().selected_idx = item_idx;
                            return self.activate_selected();
                        }
                    }
                }
                MenuAction::None
            }
            MouseEventKind::ScrollDown => {
                self.move_down();
                MenuAction::None
            }
            MouseEventKind::ScrollUp => {
                self.move_up();
                MenuAction::None
            }
            _ => MenuAction::None,
        }
    }

    /// Activates a menu item by 1-based selectable shortcut sequence number.
    fn activate_shortcut_index(&mut self, target_num: usize) -> MenuAction {
        let level = self.current_level();
        let mut selectable_count = 0;
        for (idx, item) in level.items.iter().enumerate() {
            if !item.is_divider() {
                selectable_count += 1;
                if selectable_count == target_num {
                    self.current_level_mut().selected_idx = idx;
                    return self.activate_selected();
                }
            }
        }
        MenuAction::None
    }

    /// Triggers action execution, submenu entrance, or modal display for the currently selected item.
    fn activate_selected(&mut self) -> MenuAction {
        let level = self.current_level();
        if level.items.is_empty() {
            return MenuAction::None;
        }

        let item = level.items[level.selected_idx].clone();
        if item.r#type == MenuItemType::Submenu || item.submenu.is_some() {
            if let Some(sub) = item.submenu {
                let effective_title = if sub.title.trim().is_empty()
                    || (sub.title == "New submenu"
                        && !item.label.trim().is_empty()
                        && item.label != "New submenu")
                {
                    item.label.clone()
                } else {
                    sub.title
                };
                let inherited_source = self.current_level().source_file.clone();
                self.stack.push(MenuLevel {
                    title: effective_title,
                    items: sub.items,
                    selected_idx: 0,
                    scroll_offset: 0,
                    is_notebook: false,
                    is_notebooks_root: false,
                    notebook_file: None,
                    is_external_menu: false,
                    source_file: inherited_source,
                });
                self.ensure_selectable();
            }
            return MenuAction::None;
        }

        match item.r#type {
            MenuItemType::Submenu => MenuAction::None,
            MenuItemType::Menu => MenuAction::OpenExternalMenu(Box::new(item)),
            MenuItemType::Notebook => MenuAction::OpenNotebook(Box::new(item)),
            MenuItemType::NotebookNote => {
                let filepath = item.file.unwrap_or_default();
                let note_title = item.action.unwrap_or(item.label);
                MenuAction::ViewNote {
                    filepath,
                    note_title,
                }
            }
            MenuItemType::NotebookEmpty => {
                let filepath = item.file.unwrap_or_default();
                if self.is_current_notebooks_root() {
                    MenuAction::NewNotebookFolder(filepath)
                } else {
                    MenuAction::NewNote(filepath)
                }
            }
            MenuItemType::Back => self.go_back(),
            MenuItemType::Exit => MenuAction::Exit,
            MenuItemType::ThemeSelector => MenuAction::ThemeSelector,
            MenuItemType::LayoutPicker => MenuAction::LayoutPicker,
            MenuItemType::NoteLayoutPicker => MenuAction::NoteLayoutPicker,
            MenuItemType::Builtin => {
                if let Some(ref act) = item.action {
                    if let Some(action) = self.action_for_builtin_macro(act) {
                        return action;
                    }
                }
                if let Some(ref cmd) = item.command {
                    if let Some(action) = self.action_for_builtin_macro(cmd) {
                        return action;
                    }
                }
                MenuAction::Execute(Box::new(item))
            }
            MenuItemType::Other(ref s) if s == "notebook" => {
                MenuAction::OpenNotebook(Box::new(item))
            }
            MenuItemType::Other(ref s) if s == "notebook_note" => {
                let filepath = item.file.unwrap_or_default();
                let note_title = item.action.unwrap_or(item.label);
                MenuAction::ViewNote {
                    filepath,
                    note_title,
                }
            }
            MenuItemType::Other(ref s) if s == "notebook_empty" => {
                let filepath = item.file.unwrap_or_default();
                if self.is_current_notebooks_root() {
                    MenuAction::NewNotebookFolder(filepath)
                } else {
                    MenuAction::NewNote(filepath)
                }
            }
            MenuItemType::Other(ref s) if s == "shortcuts_editor" || s == "shortcutedit" => {
                MenuAction::LaunchShortcutEditor
            }
            MenuItemType::Other(ref s) if s == "theme_selector" => MenuAction::ThemeSelector,
            MenuItemType::Other(ref s) if s == "menu" => {
                MenuAction::OpenExternalMenu(Box::new(item))
            }
            MenuItemType::Other(ref s) if s == "back" => self.go_back(),
            _ => {
                let has_menu_macro = item
                    .action
                    .as_deref()
                    .and_then(bashmenu_core::extract_menu_macro_path)
                    .is_some()
                    || item
                        .command
                        .as_deref()
                        .and_then(bashmenu_core::extract_menu_macro_path)
                        .is_some();
                if has_menu_macro {
                    return MenuAction::OpenExternalMenu(Box::new(item));
                }
                if let Some(ref act) = item.action {
                    if let Some(action) = self.action_for_builtin_macro(act) {
                        return action;
                    }
                    if act == "themeedit" || act == "action_theme_editor" {
                        return MenuAction::LaunchThemeEditor;
                    }
                    if act == "shortcutedit"
                        || act == "shortcuts_editor"
                        || act == "action_shortcuts"
                    {
                        return MenuAction::LaunchShortcutEditor;
                    }
                    if act == "menuedit" || act == "menuedit.py" {
                        return MenuAction::EditMenu;
                    }
                    if act == "reload"
                        || act == "action_reload"
                        || act == "refresh"
                        || act == "action_refresh"
                    {
                        return MenuAction::Reload;
                    }
                }
                if let Some(ref cmd) = item.command {
                    if let Some(action) = self.action_for_builtin_macro(cmd) {
                        return action;
                    }
                }
                MenuAction::Execute(Box::new(item))
            }
        }
    }

    /// Returns `true` when the active layout resolves to right-to-left direction.
    pub fn is_rtl(&self) -> bool {
        self.layout
            .effective_dir(bashmenu_core::active_locale_dir())
            == TextDir::Rtl
    }

    /// Returns `true` when the active layout uses horizontal carousel scrolling.
    pub fn is_horizontal_carousel(&self) -> bool {
        self.layout.menu_scroll_mode() == ScrollMode::HorizontalCarousel
    }

    /// Returns `true` if `item` descends into a child menu
    /// (inline submenu, linked external menu, or notebook).
    pub fn is_child_menu_item(item: &MenuItem) -> bool {
        if item.is_divider() {
            return false;
        }
        if item.r#type == MenuItemType::Submenu || item.submenu.is_some() {
            return true;
        }
        match item.r#type {
            MenuItemType::Menu | MenuItemType::Notebook => true,
            MenuItemType::Other(ref s) if s == "menu" || s == "notebook" => true,
            MenuItemType::Builtin
            | MenuItemType::NotebookNote
            | MenuItemType::NotebookEmpty
            | MenuItemType::Back
            | MenuItemType::Exit
            | MenuItemType::ThemeSelector
            | MenuItemType::LayoutPicker
            | MenuItemType::NoteLayoutPicker => false,
            MenuItemType::Other(ref s)
                if matches!(
                    s.as_str(),
                    "notebook_note"
                        | "notebook_empty"
                        | "shortcuts_editor"
                        | "shortcutedit"
                        | "theme_selector"
                        | "back"
                ) =>
            {
                false
            }
            _ => {
                item.action
                    .as_deref()
                    .and_then(bashmenu_core::extract_menu_macro_path)
                    .is_some()
                    || item
                        .command
                        .as_deref()
                        .and_then(bashmenu_core::extract_menu_macro_path)
                        .is_some()
            }
        }
    }

    /// Returns `true` if the currently selected item descends into a child menu
    /// (inline submenu, linked external menu, or notebook).
    pub fn selected_is_child_menu(&self) -> bool {
        self.selected_item().is_some_and(Self::is_child_menu_item)
    }

    /// Returns `true` when an unmodified arrow key will synchronously push or pop
    /// an inline submenu level (used to trigger the submenu exit transition beforehand).
    pub fn arrow_key_will_transition(&self, code: KeyCode, modifiers: KeyModifiers) -> bool {
        if modifiers.intersects(KeyModifiers::ALT | KeyModifiers::CONTROL) {
            return false;
        }
        let has_inline_submenu = self
            .selected_item()
            .is_some_and(|item| item.submenu.is_some());
        let can_pop = self.stack.len() > 1;
        if self.is_horizontal_carousel() {
            match code {
                KeyCode::Up => can_pop,
                KeyCode::Down => has_inline_submenu,
                _ => false,
            }
        } else if self.is_rtl() {
            match code {
                KeyCode::Right => can_pop,
                KeyCode::Left => has_inline_submenu,
                _ => false,
            }
        } else {
            match code {
                KeyCode::Left => can_pop,
                KeyCode::Right => has_inline_submenu,
                _ => false,
            }
        }
    }

    /// Pops the active submenu level if nested inside a submenu, or does nothing at the root menu.
    fn go_back_submenu_only(&mut self) -> MenuAction {
        if self.stack.len() > 1 {
            self.stack.pop();
            self.marquee_tracker.reset();
        }
        MenuAction::None
    }

    /// Activates the selected item only if it descends into a child menu
    /// (inline submenu, linked external menu, or notebook).
    fn enter_child_menu_only(&mut self) -> MenuAction {
        if self.selected_is_child_menu() {
            self.activate_selected()
        } else {
            MenuAction::None
        }
    }

    /// Pops the active submenu level to return to parent menu, or emits `MenuAction::Back` if at root.
    fn go_back(&mut self) -> MenuAction {
        if self.stack.len() > 1 {
            self.stack.pop();
            MenuAction::None
        } else {
            MenuAction::Back
        }
    }

    /// Renders the menu component into the terminal buffer using the active
    /// compiled HTML layout template.
    pub fn render(&mut self, area: Rect, buf: &mut Buffer) {
        if area.width < 10 || area.height < 5 {
            return;
        }

        // Clear full terminal background
        for y in area.y..area.y + area.height {
            for x in area.x..area.x + area.width {
                buf[(x, y)].reset();
                buf[(x, y)].set_style(ratatui::style::Style::default().bg(self.styles.background));
            }
        }

        self.hit_map.clear();
        let mut tok_regions: Option<Vec<(Rect, &'static str)>> =
            self.record_token_regions.then(Vec::new);
        let push_tok =
            |regs: &mut Option<Vec<(Rect, &'static str)>>, r: Rect, tok: &'static str| {
                if let Some(v) = regs.as_mut() {
                    if r.width > 0 && r.height > 0 {
                        v.push((r, tok));
                    }
                }
            };
        push_tok(&mut tok_regions, area, "background");
        let dir = self
            .layout
            .effective_dir(bashmenu_core::active_locale_dir());
        let win = self.solved_window_rect(area);
        if win.width < 10 || win.height < 5 {
            return;
        }
        let max_gutter_rows = self.gutter_max_rows();
        let pad_top = self.layout.body.padding.top;
        let pad_left = self.layout.body.padding.left;
        let pad_right = self.layout.body.padding.right;

        let w = win.width as usize;
        let has_help = self.layout.has_help_gutter();
        let has_status = self.layout.has_status_gutter();
        let status_on_top =
            has_status && self.layout.gutter_mode() == GutterLayoutMode::TopStatusBottomHelp;
        let has_bottom_status = has_status && !status_on_top;
        let has_bottom_gutter = has_help || has_bottom_status;
        let split_bottom = has_help && has_bottom_status;
        let has_plugins = self.layout.has_plugins_section();
        let show_indicator = self.show_indicator && self.layout.has_menu_slot("indicator");
        let show_icon = self.show_icon && self.layout.has_menu_slot("icon");
        let show_shortcut_slot = self.show_shortcuts && self.layout.has_menu_slot("shortcut");
        let show_label = self.layout.has_menu_slot("label");
        let show_tag = self.layout.has_menu_slot("tag");

        let b = self.effective_borders();
        let border_style = ratatui::style::Style::default().fg(self.styles.border);

        // 1. Calculate gutter dimensions and layout
        let mut status_tokens: Vec<&str> = if self.status_gutter.is_empty() {
            Vec::new()
        } else {
            self.status_gutter
                .split('|')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .collect()
        };
        if let Some(ref badge) = self.clock_badge {
            status_tokens.push(badge.as_str());
        }
        if let Some(ref badge) = self.sync_badge {
            status_tokens.push(badge.as_str());
        }
        let (left_gutter_w, right_gutter_w, sep_x) = if split_bottom {
            calculate_gutter_dimensions(w, &status_tokens)
        } else {
            let full_w = w.saturating_sub(6);
            (full_w, full_w, w.saturating_sub(1))
        };
        let left_seg_len = sep_x.saturating_sub(1);
        let right_seg_len = w.saturating_sub(2 + sep_x);

        let help_tokens = self.get_help_tokens();
        let help_token_refs: Vec<&str> = help_tokens.iter().map(|s| s.as_str()).collect();
        let normal_lines = if has_help {
            wrap_spread_help_gutter(&help_token_refs, left_gutter_w, max_gutter_rows)
        } else {
            Vec::new()
        };

        let status_lines = if has_bottom_status {
            wrap_gutter_tokens(&status_tokens, right_gutter_w, max_gutter_rows)
        } else {
            Vec::new()
        };

        let normal_rows = if !has_bottom_gutter {
            0
        } else if split_bottom {
            (normal_lines.len().max(status_lines.len())).clamp(1, max_gutter_rows)
        } else if has_help {
            normal_lines.len().clamp(1, max_gutter_rows)
        } else {
            status_lines.len().clamp(1, max_gutter_rows)
        };
        let bot_y = win.y + win.height.saturating_sub(1);
        let normal_gutter_border_y = if has_bottom_gutter {
            win.y + win.height.saturating_sub(2 + normal_rows as u16)
        } else {
            bot_y
        };
        let (help_rows, help_layouts) = if has_help {
            self.calculate_help_layout(win, left_gutter_w, normal_rows, &help_token_refs)
        } else {
            (0, Vec::new())
        };
        let help_lines: Vec<String> = help_layouts.into_iter().map(|(s, _)| s).collect();
        let help_border_y = if has_help {
            bot_y.saturating_sub(help_rows as u16 + 1)
        } else {
            bot_y
        };
        let gutter_border_y = normal_gutter_border_y;

        // 2. Render Header (Top Border) at win.y
        let cfg = self.config.clone();
        let (config_dir, dev_dir, repo_mode, local_mode) =
            match bashmenu_core::get_runtime_path_mode() {
                bashmenu_core::RuntimePathMode::Standard
                | bashmenu_core::RuntimePathMode::NoConfig { .. } => (
                    bashmenu_core::get_user_config_dir(),
                    self.cached_dev_dir.clone(),
                    false,
                    false,
                ),
                bashmenu_core::RuntimePathMode::Repo { dev_dir } => {
                    (dev_dir.join("defaults"), dev_dir, true, false)
                }
                bashmenu_core::RuntimePathMode::Local { config_dir } => {
                    (config_dir, self.cached_dev_dir.clone(), false, true)
                }
            };
        let macro_ctx = MacroContext {
            config: &cfg,
            config_dir,
            home_dir: self.cached_home_dir.clone(),
            dev_dir,
            config_path: None,
            menu_path: None,
            themes_path: None,
            shortcuts_path: None,
            cheat_path: None,
            color_mode: None,
            tty_mode: None,
            layout: Some(self.layout.name.clone()),
            note_layout: None,
            use_nerd_fonts: Some(self.use_nerd_fonts),
            version: self.cached_version.clone(),
            repo_mode,
            local_mode,
            allow_command_macros: self.allow_command_macros,
            window_width: w,
            window_height: win.height as usize,
            screen_width: area.width as usize,
            extra_vars: std::collections::HashMap::new(),
        };

        let mut marquee_overflow = false;

        let level = self.current_level();
        let title_raw = interpolate_placeholders(&level.title, &macro_ctx);
        let title_body = format!(" {} ", title_raw);
        let title_cap_len = b.title_left_cap.chars().count() + b.title_right_cap.chars().count();
        let max_body_w = w.saturating_sub(6 + title_cap_len);
        let title_vis = visible_text_len(&title_body);
        let title_base_style = self.styles.title.add_modifier(Modifier::BOLD);
        let (title_spans, title_body_vis) = if title_vis > max_body_w && max_body_w > 0 {
            marquee_overflow = true;
            let stripped = strip_bbcode(&title_body);
            let sliced = get_marquee_slice(
                &stripped,
                max_body_w,
                self.marquee_tracker.offset,
                &self.styles.marquee_char,
                self.styles.marquee_gap,
            );
            let vis = visible_text_len(&sliced);
            (vec![Span::styled(sliced, title_base_style)], vis)
        } else {
            let truncated = truncate_to_width(&title_body, max_body_w);
            let vis = visible_text_len(&truncated);
            (parse_bbcode_spans(&truncated, title_base_style), vis)
        };
        let title_len = title_cap_len + title_body_vis;

        let left_b = 2.max((w.saturating_sub(title_len)) / 2);
        let right_b = w.saturating_sub(left_b + title_len);

        let left_fill = left_b.saturating_sub(1);
        let right_fill = right_b.saturating_sub(1);
        let top_line = format!(
            "{}{}{}{}{}{}{}",
            b.border_top_left,
            b.border_horizontal_top.repeat(left_fill),
            b.title_left_cap,
            " ".repeat(title_body_vis),
            b.title_right_cap,
            b.border_horizontal_top.repeat(right_fill),
            b.border_top_right
        );
        buf.set_string(win.x, win.y, &top_line, border_style);
        let title_start_x = win.x + 1 + left_fill as u16 + b.title_left_cap.chars().count() as u16;
        buf.set_line(
            title_start_x,
            win.y,
            &Line::from(title_spans),
            title_body_vis as u16,
        );
        push_tok(
            &mut tok_regions,
            Rect::new(win.x + 1, win.y, win.width.saturating_sub(2), 1),
            "border_horizontal",
        );
        push_tok(
            &mut tok_regions,
            Rect::new(win.x + 1, bot_y, win.width.saturating_sub(2), 1),
            "border_horizontal",
        );
        push_tok(
            &mut tok_regions,
            Rect::new(win.x, win.y + 1, 1, win.height.saturating_sub(2)),
            "border_vertical",
        );
        push_tok(
            &mut tok_regions,
            Rect::new(
                win.x + win.width - 1,
                win.y + 1,
                1,
                win.height.saturating_sub(2),
            ),
            "border_vertical",
        );
        push_tok(
            &mut tok_regions,
            Rect::new(win.x, win.y, 1, 1),
            "border_top_left",
        );
        push_tok(
            &mut tok_regions,
            Rect::new(win.x + win.width - 1, win.y, 1, 1),
            "border_top_right",
        );
        push_tok(
            &mut tok_regions,
            Rect::new(win.x, bot_y, 1, 1),
            "border_bottom_left",
        );
        push_tok(
            &mut tok_regions,
            Rect::new(win.x + win.width - 1, bot_y, 1, 1),
            "border_bottom_right",
        );
        if title_body_vis > 0 {
            push_tok(
                &mut tok_regions,
                Rect::new(title_start_x, win.y, title_body_vis as u16, 1),
                "title",
            );
        }

        // 3. Optional Full-Width Top Status Gutter + Top Padding rows
        let mut content_origin_y = win.y + 1;
        if status_on_top && win.y + 2 < gutter_border_y {
            let status_y = win.y + 1;
            let status_div_y = win.y + 2;
            buf.set_string(win.x, status_y, &b.border_vertical_left, border_style);
            buf.set_string(
                win.x + win.width - 1,
                status_y,
                &b.border_vertical_right,
                border_style,
            );
            let s_joined = if status_tokens.is_empty() {
                String::new()
            } else {
                status_tokens.join(" | ")
            };
            let s_avail = w.saturating_sub(6);
            let s_text = truncate_to_width(&s_joined, s_avail);
            let s_vis = visible_text_len(&s_text);
            let s_align = self
                .layout
                .section_by_id("status")
                .and_then(|s| s.align)
                .unwrap_or(Align::Center);
            let s_pad_left = Self::compute_align_pad_left(s_align, dir, s_avail, s_vis);
            let mut s_spans = vec![Span::styled(" ".repeat(s_pad_left), self.styles.gutter)];
            s_spans.append(&mut parse_bbcode_spans(&s_text, self.styles.gutter));
            buf.set_line(win.x + 3, status_y, &Line::from(s_spans), s_avail as u16);

            let top_div_line = format!(
                "{}{}{}",
                b.gutter_left_tee,
                b.gutter_border.repeat(w.saturating_sub(2)),
                b.gutter_right_tee
            );
            buf.set_string(win.x, status_div_y, &top_div_line, border_style);
            push_tok(
                &mut tok_regions,
                Rect::new(win.x + 1, status_y, win.width.saturating_sub(2), 1),
                "gutter",
            );
            push_tok(
                &mut tok_regions,
                Rect::new(win.x + 1, status_div_y, win.width.saturating_sub(2), 1),
                "gutter_border",
            );
            push_tok(
                &mut tok_regions,
                Rect::new(win.x, status_div_y, 1, 1),
                "gutter_left_tee",
            );
            push_tok(
                &mut tok_regions,
                Rect::new(win.x + win.width - 1, status_div_y, 1, 1),
                "gutter_right_tee",
            );
            content_origin_y = win.y + 3;
        }

        for py_off in 0..pad_top {
            let margin_y = content_origin_y + py_off;
            if margin_y < gutter_border_y {
                buf.set_string(win.x, margin_y, &b.border_vertical_left, border_style);
                buf.set_string(
                    win.x + win.width - 1,
                    margin_y,
                    &b.border_vertical_right,
                    border_style,
                );
            }
        }

        // 4. Content Area: menu items and plugins
        let content_start_y = content_origin_y + pad_top;
        let content_avail_h = gutter_border_y.saturating_sub(content_start_y) as usize;

        // Render side borders for all rows in content area
        for cy in 0..content_avail_h {
            let row_y = content_start_y + cy as u16;
            buf.set_string(win.x, row_y, &b.border_vertical_left, border_style);
            buf.set_string(
                win.x + win.width - 1,
                row_y,
                &b.border_vertical_right,
                border_style,
            );
        }

        let inner_x = win.x + 1 + pad_left;
        let avail_w = w.saturating_sub((2 + pad_left + pad_right) as usize);
        let scroll_mode = self.layout.menu_scroll_mode();
        let slot_order = self.layout.menu_slot_order();

        let border_extra = |border: SectionBorder| -> usize {
            crate::layout::section_border_vertical_overhead(border) as usize
        };

        // Recursively normalize section heights so nested <td><table><tbody id="menu">...
        // containers automatically inherit flex="1" when their own height is Auto, and
        // #active_tag accounts for its border rows.
        fn parse_plugin_size_override(raw: &str) -> Option<crate::layout::SizeSpec> {
            let s = raw.trim().to_ascii_lowercase();
            if s.is_empty() {
                return None;
            }
            if s == "auto" {
                Some(crate::layout::SizeSpec::Auto)
            } else if let Some(rest) = s.strip_prefix("flex:") {
                rest.trim()
                    .parse::<u16>()
                    .ok()
                    .filter(|&v| v > 0)
                    .map(crate::layout::SizeSpec::Flex)
            } else if let Some(pct) = s.strip_suffix('%') {
                pct.trim()
                    .parse::<u16>()
                    .ok()
                    .map(|p| crate::layout::SizeSpec::Percent(p.min(100) as u8))
            } else {
                s.parse::<u16>().ok().map(crate::layout::SizeSpec::Fixed)
            }
        }

        fn normalize_section(
            sec: &crate::layout::SectionDef,
            border_extra: &impl Fn(SectionBorder) -> usize,
            styles: &ResolvedThemeStyles,
        ) -> crate::layout::SectionDef {
            let mut eff = sec.clone();
            if let Some(pid) = eff.plugin_widget_id.as_deref() {
                if let Some(h_raw) = styles.plugin_widget_attr(pid, "height") {
                    if let Some(sz) = parse_plugin_size_override(h_raw) {
                        eff.height = sz;
                    }
                }
                if let Some(mh_raw) = styles.plugin_widget_attr(pid, "min-height") {
                    if let Ok(mh) = mh_raw.trim().parse::<u16>() {
                        eff.min_height = Some(mh);
                    }
                }
                if let Some(mx_raw) = styles.plugin_widget_attr(pid, "max-height") {
                    if let Some(sz) = parse_plugin_size_override(mx_raw) {
                        eff.max_height = Some(sz);
                    }
                }
                if let Some(b_raw) = styles.plugin_widget_attr(pid, "border") {
                    eff.border = crate::layout::parser::parse_section_border(Some(b_raw));
                }
                if let Some(di_raw) = styles.plugin_widget_attr(pid, "data-if") {
                    let trimmed = di_raw.trim();
                    eff.data_if = (!trimmed.is_empty()).then(|| trimmed.to_string());
                }
            }
            if let crate::layout::SectionKind::TableBody(ref mut rows) = eff.kind {
                for row in rows.iter_mut() {
                    for cell in row.cells.iter_mut() {
                        if !cell.children.is_empty() {
                            cell.children = cell
                                .children
                                .iter()
                                .map(|c| normalize_section(c, border_extra, styles))
                                .collect();
                        }
                    }
                }
            }
            if let crate::layout::SizeSpec::Fixed(n) = eff.height {
                let extra = border_extra(eff.border) as u16;
                if extra > 0 {
                    eff.height = crate::layout::SizeSpec::Fixed(n.saturating_add(extra));
                }
            } else if eff.has_nested_children()
                && eff.height == crate::layout::SizeSpec::Auto
                && eff.find_by_id("menu").is_some()
            {
                eff.height = crate::layout::SizeSpec::Flex(1);
            }
            eff
        }

        let mut content_sections: Vec<crate::layout::SectionDef> = Vec::new();
        for sec in &self.layout.body.sections {
            let id_lower = sec
                .id
                .as_deref()
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            if matches!(id_lower.as_str(), "gutter" | "help" | "status") {
                continue;
            }
            content_sections.push(normalize_section(sec, &border_extra, &self.styles));
        }
        if !content_sections
            .iter()
            .any(|s| s.find_by_id("menu").is_some())
        {
            content_sections.push(crate::layout::SectionDef {
                id: Some("menu".to_string()),
                kind: crate::layout::SectionKind::TableBody(Vec::new()),
                height: crate::layout::SizeSpec::Flex(1),
                min_height: None,
                max_height: None,
                expanded_max_height: None,
                scroll: ScrollMode::Vertical,
                wrap: None,
                item_width: None,
                visible_siblings: None,
                border: SectionBorder::None,
                padding: crate::layout::Padding::default(),
                align: None,
                valign: None,
                data_if: None,
                token: None,
                tint: None,
                tint_color: None,
                tint_id: None,
                plugin_widget_id: None,
            });
        }

        let content_rect = Rect::new(
            inner_x,
            content_start_y,
            avail_w as u16,
            content_avail_h as u16,
        );

        let visible_menu_items = if self.show_dividers {
            level.items.len()
        } else {
            level.items.iter().filter(|it| !it.is_divider()).count()
        };
        let menu_intrinsic_rows: u16 = match scroll_mode {
            ScrollMode::HorizontalCarousel => 1,
            ScrollMode::VerticalCarousel => {
                if let Some(sibs) = self.layout.menu_visible_siblings() {
                    (sibs.saturating_mul(2).saturating_add(1))
                        .min(visible_menu_items.max(1))
                        .min(u16::MAX as usize) as u16
                } else {
                    visible_menu_items.max(1).min(u16::MAX as usize) as u16
                }
            }
            _ => visible_menu_items.max(1).min(u16::MAX as usize) as u16,
        };

        let styles_for_measure = self.styles.clone();
        let plugin_outputs_for_measure = self.plugin_outputs.clone();
        let plugin_in_flight_for_measure = self.plugin_in_flight.clone();
        let safe_macro_ctx_for_measure = macro_ctx.clone().with_allow_command_macros(false);
        let layout_text_ctx_for_measure = crate::layout::LayoutTextContext {
            macro_ctx: Some(&safe_macro_ctx_for_measure),
            plugin_outputs: Some(&plugin_outputs_for_measure),
            plugin_in_flight: Some(&plugin_in_flight_for_measure),
            spinner_style: self.spinner_style,
            ..crate::layout::LayoutTextContext::default()
        };
        let generic_content_h = |sec: &crate::layout::SectionDef, avail_w: u16| -> u16 {
            if let Some(pid) = sec.plugin_widget_id.as_deref() {
                if let Some(h_raw) = styles_for_measure.plugin_widget_attr(pid, "height") {
                    let norm = h_raw.trim().to_ascii_lowercase();
                    if let Ok(fixed) = norm.parse::<u16>() {
                        return fixed;
                    }
                }
            }
            crate::layout::natural_section_content_height_for_width(
                sec,
                Some(&styles_for_measure),
                Some(&layout_text_ctx_for_measure),
                Some(avail_w),
            )
        };

        // Pass 1: recursively solve the full nested HTML layout tree with #plugins
        // deferred so we measure #menu's available height first (preserving menu priority
        // over plugins while honoring EVERY nested <table>, <td>, and <tbody> in order).
        let eval_pass1 =
            |sec: &crate::layout::SectionDef, avail_w: u16| -> crate::layout::SectionEval {
                let id_lower = sec
                    .id
                    .as_deref()
                    .map(str::to_ascii_lowercase)
                    .unwrap_or_default();
                match id_lower.as_str() {
                    "plugins" if !sec.has_nested_children() && sec.plugin_widget_id.is_none() => {
                        crate::layout::SectionEval {
                            visible: false,
                            content_height: 0,
                            expanded: false,
                        }
                    }
                    "menu" => crate::layout::SectionEval {
                        visible: true,
                        content_height: menu_intrinsic_rows
                            .saturating_add(sec.padding.vertical_overhead()),
                        expanded: false,
                    },
                    "active_tag" => crate::layout::SectionEval {
                        visible: true,
                        content_height: 1u16.saturating_add(sec.padding.vertical_overhead()),
                        expanded: false,
                    },
                    _ => {
                        let ch = if sec.standalone_hr().is_some() {
                            1
                        } else {
                            generic_content_h(sec, avail_w)
                        };
                        crate::layout::SectionEval {
                            visible: true,
                            content_height: ch,
                            expanded: false,
                        }
                    }
                }
            };
        let solved_pass1 = crate::layout::solve_section_tree_with_width(
            content_rect,
            &content_sections,
            dir,
            Some(&styles_for_measure),
            &eval_pass1,
        );

        let menu_plus_plugins_h = solved_pass1
            .iter()
            .find_map(|node| match node {
                crate::layout::SolvedTreeNode::Section { section, rect }
                    if section
                        .id
                        .as_deref()
                        .is_some_and(|id| id.eq_ignore_ascii_case("menu")) =>
                {
                    Some(rect.height as usize)
                }
                _ => None,
            })
            .unwrap_or(0);
        let menu_border_extra = self.layout.section_by_id("menu").map_or(0, |s| {
            border_extra(s.border).saturating_add(s.padding.vertical_overhead() as usize)
        });
        let plugins_border_extra = self.layout.section_by_id("plugins").map_or(0, |s| {
            border_extra(s.border).saturating_add(s.padding.vertical_overhead() as usize)
        });

        // Calculate scroll offset (used in standard vertical scroll mode)
        let selected = level.selected_idx;
        let mut offset = level.scroll_offset;
        let scroll_view_h = menu_plus_plugins_h.saturating_sub(menu_border_extra);
        if !scroll_mode.is_carousel() {
            offset = Self::clamp_vertical_scroll_offset(
                &level.items,
                selected,
                offset,
                scroll_view_h,
                self.show_dividers,
            );
            self.current_level_mut().scroll_offset = offset;
        }

        let level = self.current_level();

        // Pass 2: reserve space for plugins if height permits (menu priority over plugins invariant)
        let menu_needed_inner = match scroll_mode {
            ScrollMode::HorizontalCarousel => 1.min(scroll_view_h),
            ScrollMode::VerticalCarousel => {
                if let Some(sibs) = self.layout.menu_visible_siblings() {
                    (sibs.saturating_mul(2).saturating_add(1))
                        .min(visible_menu_items.max(1))
                        .min(scroll_view_h)
                } else {
                    visible_menu_items.min(scroll_view_h)
                }
            }
            _ => {
                let tail_visible = if self.show_dividers {
                    level.items.len().saturating_sub(offset)
                } else {
                    level
                        .items
                        .iter()
                        .skip(offset)
                        .filter(|it| !it.is_divider())
                        .count()
                };
                tail_visible.min(scroll_view_h)
            }
        };
        let menu_needed_total = (menu_needed_inner + menu_border_extra).min(menu_plus_plugins_h);
        let menu_sec_opt = content_sections.iter().find_map(|s| s.find_by_id("menu"));
        let menu_is_flex =
            menu_sec_opt.is_some_and(|m| matches!(m.height, crate::layout::SizeSpec::Flex(_)));
        let menu_is_scrollable_auto = menu_sec_opt.is_some_and(|m| {
            matches!(m.height, crate::layout::SizeSpec::Auto)
                && !matches!(m.scroll, crate::layout::ScrollMode::None)
        });
        let used_pass1_h: usize =
            crate::layout::solve_vertical_sections(content_rect, &content_sections, |s| {
                eval_pass1(s, content_rect.width)
            })
            .into_iter()
            .filter_map(|(idx, rect)| {
                let sec = &content_sections[idx];
                if matches!(sec.height, crate::layout::SizeSpec::Flex(_))
                    && !sec
                        .id
                        .as_deref()
                        .is_some_and(|id| id.eq_ignore_ascii_case("menu"))
                    && sec.find_by_id("menu").is_none()
                {
                    None
                } else {
                    Some(rect.height as usize)
                }
            })
            .sum();
        let unallocated_h = content_avail_h.saturating_sub(used_pass1_h);
        let menu_spare_h = if menu_is_flex {
            menu_plus_plugins_h.saturating_sub(menu_needed_total)
        } else if menu_is_scrollable_auto {
            // Scrollable height="auto" menus yield space to rigid #plugins first,
            // while keeping a small floor (min-height or up to 3 rows) so #menu
            // remains usable even on tiny terminals.
            let floor_total = menu_sec_opt
                .and_then(|m| m.min_height)
                .map(|mh| mh as usize)
                .unwrap_or_else(|| menu_needed_inner.min(3) + menu_border_extra)
                .min(menu_plus_plugins_h);
            menu_plus_plugins_h.saturating_sub(floor_total)
        } else {
            0
        };
        let remaining_h = unallocated_h.saturating_add(menu_spare_h);
        let active_plugin_rows =
            if has_plugins && remaining_h > plugins_border_extra && !self.plugin_rows.is_empty() {
                (remaining_h - plugins_border_extra).min(self.plugin_rows.len())
            } else {
                0
            };
        let plugins_band_h = if active_plugin_rows > 0 {
            active_plugin_rows + plugins_border_extra
        } else {
            0
        };

        let eval_pass2 =
            |sec: &crate::layout::SectionDef, avail_w: u16| -> crate::layout::SectionEval {
                let id_lower = sec
                    .id
                    .as_deref()
                    .map(str::to_ascii_lowercase)
                    .unwrap_or_default();
                match id_lower.as_str() {
                    "plugins" if !sec.has_nested_children() && sec.plugin_widget_id.is_none() => {
                        crate::layout::SectionEval {
                            visible: plugins_band_h > 0,
                            content_height: (active_plugin_rows as u16)
                                .saturating_add(sec.padding.vertical_overhead()),
                            expanded: false,
                        }
                    }
                    "menu" => crate::layout::SectionEval {
                        visible: true,
                        content_height: menu_intrinsic_rows
                            .saturating_add(sec.padding.vertical_overhead()),
                        expanded: false,
                    },
                    "active_tag" => crate::layout::SectionEval {
                        visible: true,
                        content_height: 1u16.saturating_add(sec.padding.vertical_overhead()),
                        expanded: false,
                    },
                    _ => {
                        let ch = if sec.standalone_hr().is_some() {
                            1
                        } else {
                            generic_content_h(sec, avail_w)
                        };
                        crate::layout::SectionEval {
                            visible: true,
                            content_height: ch,
                            expanded: false,
                        }
                    }
                }
            };

        let solved_nodes = if plugins_band_h > 0 {
            crate::layout::solve_section_tree_with_width(
                content_rect,
                &content_sections,
                dir,
                Some(&self.styles),
                &eval_pass2,
            )
        } else {
            solved_pass1
        };

        // Re-clamp scroll offset against the final Pass 2 #menu height so scrolling
        // stays accurate when #plugins shares space with a scrollable #menu.
        if !scroll_mode.is_carousel() {
            if let Some(final_menu_h) = solved_nodes.iter().find_map(|node| match node {
                crate::layout::SolvedTreeNode::Section { section, rect }
                    if section
                        .id
                        .as_deref()
                        .is_some_and(|id| id.eq_ignore_ascii_case("menu")) =>
                {
                    Some(rect.height as usize)
                }
                _ => None,
            }) {
                let final_scroll_view_h = final_menu_h.saturating_sub(menu_border_extra);
                offset = Self::clamp_vertical_scroll_offset(
                    &level.items,
                    selected,
                    offset,
                    final_scroll_view_h,
                    self.show_dividers,
                );
                self.current_level_mut().scroll_offset = offset;
            }
        }
        let level = self.current_level();

        let _vert_span_guard = crate::layout::VerticalBorderSpanScope::begin();
        let selectable_nums = Self::compute_selectable_nums(&level.items);
        let mut item_hit_rects: Vec<(Rect, usize)> = Vec::new();
        let mut pending_hits: Vec<(Rect, HitTarget)> = Vec::new();
        let mut tint_regions: Vec<TintRegion> = Vec::new();
        let mut tint_hit_regions: Option<Vec<(Rect, String)>> =
            self.record_token_regions.then(Vec::new);
        let push_tint_region = |regions: &mut Vec<TintRegion>,
                                hit_regions: &mut Option<Vec<(Rect, String)>>,
                                rect: Rect,
                                border: SectionBorder,
                                tint_id: Option<&str>,
                                tint: Option<u8>,
                                tint_color: Option<&str>| {
            let (opacity, color, tint_borders) =
                self.styles.resolve_tint_for_id(tint_id, tint, tint_color);
            let tint_rect = if tint_borders || border == SectionBorder::None {
                rect
            } else {
                crate::layout::inset_by_section_border(rect, border)
            };
            if tint_rect.width == 0 || tint_rect.height == 0 {
                return;
            }
            if let (Some(hits), Some(id)) = (hit_regions.as_mut(), tint_id) {
                hits.push((tint_rect, id.to_string()));
            }
            if opacity > 0 {
                regions.push(TintRegion {
                    rect: tint_rect,
                    color,
                    opacity,
                });
            }
        };
        let body_border = if self.layout.body.border != crate::layout::BorderSpec::None {
            SectionBorder::Single
        } else {
            SectionBorder::None
        };
        push_tint_region(
            &mut tint_regions,
            &mut tint_hit_regions,
            win,
            body_border,
            self.layout.body.tint_id.as_deref(),
            self.layout.body.tint,
            self.layout.body.tint_color.as_deref(),
        );

        let layout_marquee_overflow = std::cell::Cell::new(false);
        let safe_macro_ctx = macro_ctx.clone().with_allow_command_macros(false);
        let sel_item_for_ctx = level
            .items
            .get(level.selected_idx)
            .filter(|it| !it.is_divider());
        let (ctx_menu_item, ctx_menu_data) = if let Some(it) = sel_item_for_ctx {
            let expanded = interpolate_placeholders(&it.label, &macro_ctx);
            let (left, right_bracket) = split_label_brackets(&expanded);
            let clean_item = crate::bbcode::strip_bbcode(left).trim().to_string();
            let clean_data = crate::bbcode::strip_bbcode(Self::strip_outer_brackets(right_bracket))
                .trim()
                .to_string();
            (clean_item, clean_data)
        } else {
            (String::new(), String::new())
        };
        let ctx_menu_title =
            crate::bbcode::strip_bbcode(&interpolate_placeholders(&level.title, &macro_ctx))
                .trim()
                .to_string();
        let ctx_menu_path = self
            .stack
            .iter()
            .map(|lvl| {
                crate::bbcode::strip_bbcode(&interpolate_placeholders(&lvl.title, &macro_ctx))
                    .trim()
                    .to_string()
            })
            .collect::<Vec<_>>()
            .join(" > ");
        let ctx_selectable_count = level.items.iter().filter(|it| !it.is_divider()).count();
        let ctx_selected_ordinal = if sel_item_for_ctx.is_some() {
            level
                .items
                .iter()
                .take(level.selected_idx + 1)
                .filter(|it| !it.is_divider())
                .count()
        } else {
            0
        };
        let ctx_menu_shortcut = if ctx_selected_ordinal > 0 {
            self.format_shortcut_key(Some(ctx_selected_ordinal), true)
                .unwrap_or_default()
        } else {
            String::new()
        };
        let layout_text_ctx = crate::layout::LayoutTextContext {
            menu_title: Some(ctx_menu_title),
            menu_item: Some(ctx_menu_item),
            menu_data: Some(ctx_menu_data),
            menu_path: Some(ctx_menu_path),
            menu_shortcut: Some(ctx_menu_shortcut),
            menu_index: Some(ctx_selected_ordinal),
            menu_count: Some(ctx_selectable_count),
            menu_depth: Some(self.stack.len().saturating_sub(1)),
            macro_ctx: Some(&safe_macro_ctx),
            plugin_outputs: Some(&self.plugin_outputs),
            plugin_in_flight: Some(&self.plugin_in_flight),
            spinner_style: self.spinner_style,
            marquee_offset: self.marquee_tracker.offset,
            marquee_char: Some(&self.styles.marquee_char),
            marquee_gap: Some(self.styles.marquee_gap),
            marquee_overflow: Some(&layout_marquee_overflow),
        };

        for node in solved_nodes {
            let (sec, node_rect) = match node {
                crate::layout::SolvedTreeNode::LeafCell {
                    cell,
                    row_token,
                    section_token,
                    rect,
                } => {
                    crate::layout::render_generic_leaf_cell_with_context(
                        rect,
                        cell,
                        row_token,
                        section_token,
                        dir,
                        &self.styles,
                        Some(&layout_text_ctx),
                        buf,
                    );
                    push_tint_region(
                        &mut tint_regions,
                        &mut tint_hit_regions,
                        rect,
                        cell.border,
                        cell.tint_id.as_deref(),
                        cell.tint,
                        cell.tint_color.as_deref(),
                    );
                    if rect.width > 0 && rect.height > 0 {
                        let is_clock = cell.slot.as_deref() == Some("clock");
                        let is_big_obj = is_clock || cell.slot.as_deref() == Some("banner");
                        let clock_id = cell
                            .clock_id
                            .as_deref()
                            .or(cell.id.as_deref())
                            .unwrap_or("clock");
                        let raw_tok = if is_clock {
                            self.styles
                                .widget_clock_for(Some(clock_id))
                                .and_then(|c| c.color_token.as_deref())
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                        } else {
                            None
                        }
                        .or_else(|| cell.token.as_deref().or(row_token).or(section_token));
                        let key = crate::layout::canonical_layout_token_key(raw_tok)
                            .unwrap_or(if is_big_obj { "accent" } else { "text" });
                        push_tok(&mut tok_regions, rect, key);
                        if is_clock {
                            pending_hits.push((rect, HitTarget::ClockWidget(clock_id.to_string())));
                        }
                    }
                    continue;
                }
                crate::layout::SolvedTreeNode::BorderBox {
                    border,
                    rect,
                    tint,
                    tint_color,
                    tint_id,
                } => {
                    if border != SectionBorder::None {
                        let _ = crate::layout::render_section_border_box(
                            rect,
                            border,
                            &self.styles,
                            buf,
                        );
                    }
                    push_tint_region(
                        &mut tint_regions,
                        &mut tint_hit_regions,
                        rect,
                        border,
                        tint_id,
                        tint,
                        tint_color,
                    );
                    continue;
                }
                crate::layout::SolvedTreeNode::Section { section, rect } => (section, rect),
            };
            if node_rect.height == 0 || node_rect.width == 0 || node_rect.y >= gutter_border_y {
                continue;
            }
            let cur_y = node_rect.y;
            let sec_inner_x = node_rect.x;
            let sec_avail_w = node_rect.width as usize;
            let clamped_h =
                (node_rect.height as usize).min(gutter_border_y.saturating_sub(cur_y) as usize);
            let sec_rect = Rect::new(sec_inner_x, cur_y, node_rect.width, clamped_h as u16);
            if let Some(pid) = sec.plugin_widget_id.as_deref() {
                let (opacity, color, tint_borders) = self.styles.resolve_plugin_tint_for_id(
                    pid,
                    sec.tint,
                    sec.tint_color.as_deref(),
                );
                let effective_border = self
                    .styles
                    .plugin_widget_attr(pid, "border")
                    .map(|raw| crate::layout::parser::parse_section_border(Some(raw)))
                    .unwrap_or(sec.border);
                let tint_rect = if tint_borders || effective_border == SectionBorder::None {
                    sec_rect
                } else {
                    crate::layout::inset_by_section_border(sec_rect, effective_border)
                };
                if opacity > 0 && tint_rect.width > 0 && tint_rect.height > 0 {
                    tint_regions.push(TintRegion {
                        rect: tint_rect,
                        color,
                        opacity,
                    });
                }
            } else {
                push_tint_region(
                    &mut tint_regions,
                    &mut tint_hit_regions,
                    sec_rect,
                    sec.border,
                    sec.tint_id.as_deref(),
                    sec.tint,
                    sec.tint_color.as_deref(),
                );
            }
            let id_lower = sec
                .id
                .as_deref()
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            match id_lower.as_str() {
                "menu" => {
                    let border = &sec.border;
                    let align = &sec.align;
                    let (sec_x, sec_y, sec_w, sec_h) = Self::draw_section_border(
                        *border,
                        cur_y,
                        clamped_h as u16,
                        win,
                        sec_inner_x,
                        sec_avail_w,
                        &b,
                        border_style,
                        buf,
                    );
                    let padded = crate::layout::inset_by_padding(
                        Rect::new(sec_x, sec_y, sec_w as u16, sec_h),
                        sec.padding,
                    );
                    let (sec_x, sec_y, sec_w, sec_h) =
                        (padded.x, padded.y, padded.width as usize, padded.height);
                    let menu_start_y = sec_y;
                    let menu_display_h = sec_h as usize;
                    let render_ctx = MenuRenderContext {
                        win,
                        inner_x: sec_x,
                        avail_w: sec_w,
                        dir,
                        align: *align,
                        slot_order: &slot_order,
                        show_indicator,
                        show_icon,
                        show_shortcut_slot,
                        show_label,
                        show_tag,
                        full_width_divider: self.styles.divider_is_screen_width
                            && sec_x == inner_x
                            && sec_w == avail_w,
                        borders: &b,
                        border_style,
                        macro_ctx: &macro_ctx,
                    };

                    match scroll_mode {
                        ScrollMode::VerticalCarousel => {
                            if !level.items.is_empty() && menu_display_h > 0 {
                                let n = level.items.len();
                                let sel = level.selected_idx.min(n - 1);
                                let wrap = self.layout.menu_wrap();
                                let max_siblings = self.layout.menu_visible_siblings();
                                let center_row = menu_display_h / 2;
                                let center_y = menu_start_y + center_row as u16;

                                let other_selectable = level
                                    .items
                                    .iter()
                                    .enumerate()
                                    .filter(|&(i, it)| i != sel && !it.is_divider())
                                    .count();
                                let up_budget = if wrap {
                                    max_siblings.unwrap_or(center_row).min(other_selectable / 2)
                                } else {
                                    max_siblings.unwrap_or(center_row)
                                };
                                let down_budget = if wrap {
                                    max_siblings
                                        .unwrap_or(menu_display_h)
                                        .min(other_selectable.saturating_sub(up_budget))
                                } else {
                                    max_siblings.unwrap_or(menu_display_h)
                                };

                                let center_item = &level.items[sel];
                                if !center_item.is_divider() {
                                    item_hit_rects
                                        .push((Rect::new(sec_x, center_y, sec_w as u16, 1), sel));
                                }
                                self.render_vertical_menu_row(
                                    &render_ctx,
                                    center_item,
                                    selectable_nums[sel],
                                    true,
                                    center_y,
                                    buf,
                                    &mut marquee_overflow,
                                    tok_regions.as_mut(),
                                );

                                let mut seen = std::collections::HashSet::new();
                                seen.insert(sel);

                                let mut cur = sel;
                                let mut row_off = 1usize;
                                let mut sibs_drawn = 0usize;
                                while row_off <= center_row && sibs_drawn < up_budget {
                                    let next = if cur > 0 {
                                        cur - 1
                                    } else if wrap {
                                        n - 1
                                    } else {
                                        break;
                                    };
                                    if !seen.insert(next) {
                                        break;
                                    }
                                    cur = next;
                                    let item = &level.items[cur];
                                    if item.is_divider() && !self.show_dividers {
                                        continue;
                                    }
                                    let row_y = center_y - row_off as u16;
                                    if !item.is_divider() {
                                        item_hit_rects
                                            .push((Rect::new(sec_x, row_y, sec_w as u16, 1), cur));
                                        sibs_drawn += 1;
                                    }
                                    self.render_vertical_menu_row(
                                        &render_ctx,
                                        item,
                                        selectable_nums[cur],
                                        false,
                                        row_y,
                                        buf,
                                        &mut marquee_overflow,
                                        tok_regions.as_mut(),
                                    );
                                    if !item.is_divider() {
                                        self.dim_carousel_sibling_rect(
                                            Rect::new(sec_x, row_y, sec_w as u16, 1),
                                            sibs_drawn,
                                            buf,
                                        );
                                    }
                                    row_off += 1;
                                }

                                let max_down_rows = menu_display_h.saturating_sub(1 + center_row);
                                let mut cur = sel;
                                let mut row_off = 1usize;
                                let mut sibs_drawn = 0usize;
                                while row_off <= max_down_rows && sibs_drawn < down_budget {
                                    let next = if cur + 1 < n {
                                        cur + 1
                                    } else if wrap {
                                        0
                                    } else {
                                        break;
                                    };
                                    if !seen.insert(next) {
                                        break;
                                    }
                                    cur = next;
                                    let item = &level.items[cur];
                                    if item.is_divider() && !self.show_dividers {
                                        continue;
                                    }
                                    let row_y = center_y + row_off as u16;
                                    if row_y >= menu_start_y + menu_display_h as u16 {
                                        break;
                                    }
                                    if !item.is_divider() {
                                        item_hit_rects
                                            .push((Rect::new(sec_x, row_y, sec_w as u16, 1), cur));
                                        sibs_drawn += 1;
                                    }
                                    self.render_vertical_menu_row(
                                        &render_ctx,
                                        item,
                                        selectable_nums[cur],
                                        false,
                                        row_y,
                                        buf,
                                        &mut marquee_overflow,
                                        tok_regions.as_mut(),
                                    );
                                    if !item.is_divider() {
                                        self.dim_carousel_sibling_rect(
                                            Rect::new(sec_x, row_y, sec_w as u16, 1),
                                            sibs_drawn,
                                            buf,
                                        );
                                    }
                                    row_off += 1;
                                }
                            }
                        }
                        ScrollMode::HorizontalCarousel => {
                            if !level.items.is_empty() && menu_display_h > 0 && sec_w >= 6 {
                                let n = level.items.len();
                                let sel = level.selected_idx.min(n - 1);
                                let wrap = self.layout.menu_wrap();
                                let max_siblings = self.layout.menu_visible_siblings();
                                let center_y = menu_start_y + (menu_display_h / 2) as u16;
                                let slot_w =
                                    (self.layout.menu_item_width() as usize).min(sec_w).max(6);
                                let center_x = sec_x + (sec_w.saturating_sub(slot_w) / 2) as u16;

                                let other_selectable = level
                                    .items
                                    .iter()
                                    .enumerate()
                                    .filter(|&(i, it)| i != sel && !it.is_divider())
                                    .count();
                                let left_budget = if wrap {
                                    max_siblings.unwrap_or(usize::MAX).min(other_selectable / 2)
                                } else {
                                    max_siblings.unwrap_or(usize::MAX)
                                };
                                let right_budget = if wrap {
                                    max_siblings
                                        .unwrap_or(usize::MAX)
                                        .min(other_selectable.saturating_sub(left_budget))
                                } else {
                                    max_siblings.unwrap_or(usize::MAX)
                                };

                                let center_item = &level.items[sel];
                                if !center_item.is_divider() {
                                    item_hit_rects.push((
                                        Rect::new(center_x, center_y, slot_w as u16, 1),
                                        sel,
                                    ));
                                }
                                self.render_horizontal_carousel_slot(
                                    &render_ctx,
                                    center_item,
                                    selectable_nums[sel],
                                    true,
                                    center_x,
                                    center_y,
                                    slot_w,
                                    buf,
                                    &mut marquee_overflow,
                                    tok_regions.as_mut(),
                                );

                                let mut seen = std::collections::HashSet::new();
                                seen.insert(sel);

                                let mut cursor_x = center_x;
                                let mut cur = sel;
                                let mut sibs_drawn = 0usize;
                                let mut saw_divider = false;
                                while sibs_drawn < left_budget {
                                    let next = if cur > 0 {
                                        cur - 1
                                    } else if wrap {
                                        n - 1
                                    } else {
                                        break;
                                    };
                                    if !seen.insert(next) {
                                        break;
                                    }
                                    cur = next;
                                    let item = &level.items[cur];
                                    if item.is_divider() {
                                        if self.show_dividers {
                                            saw_divider = true;
                                        }
                                        continue;
                                    }
                                    let sep_str = if saw_divider { " ┃ " } else { " │ " };
                                    saw_divider = false;
                                    let sep_w = 3usize;
                                    let rem = cursor_x.saturating_sub(sec_x) as usize;
                                    if rem < sep_w + 6 {
                                        break;
                                    }
                                    let sep_x = cursor_x - sep_w as u16;
                                    buf.set_string(sep_x, center_y, sep_str, self.styles.divider);
                                    push_tok(
                                        &mut tok_regions,
                                        Rect::new(sep_x, center_y, sep_w as u16, 1),
                                        "divider",
                                    );

                                    let sib_w = slot_w.min(rem - sep_w);
                                    let sib_x = sep_x - sib_w as u16;
                                    item_hit_rects
                                        .push((Rect::new(sib_x, center_y, sib_w as u16, 1), cur));
                                    self.render_horizontal_carousel_slot(
                                        &render_ctx,
                                        item,
                                        selectable_nums[cur],
                                        false,
                                        sib_x,
                                        center_y,
                                        sib_w,
                                        buf,
                                        &mut marquee_overflow,
                                        tok_regions.as_mut(),
                                    );
                                    cursor_x = sib_x;
                                    sibs_drawn += 1;
                                    self.dim_carousel_sibling_rect(
                                        Rect::new(sib_x, center_y, sib_w as u16, 1),
                                        sibs_drawn,
                                        buf,
                                    );
                                }

                                let right_bound = sec_x + sec_w as u16;
                                let mut cursor_x = center_x + slot_w as u16;
                                let mut cur = sel;
                                let mut sibs_drawn = 0usize;
                                let mut saw_divider = false;
                                while sibs_drawn < right_budget {
                                    let next = if cur + 1 < n {
                                        cur + 1
                                    } else if wrap {
                                        0
                                    } else {
                                        break;
                                    };
                                    if !seen.insert(next) {
                                        break;
                                    }
                                    cur = next;
                                    let item = &level.items[cur];
                                    if item.is_divider() {
                                        if self.show_dividers {
                                            saw_divider = true;
                                        }
                                        continue;
                                    }
                                    let sep_str = if saw_divider { " ┃ " } else { " │ " };
                                    saw_divider = false;
                                    let sep_w = 3usize;
                                    let rem = right_bound.saturating_sub(cursor_x) as usize;
                                    if rem < sep_w + 6 {
                                        break;
                                    }
                                    buf.set_string(
                                        cursor_x,
                                        center_y,
                                        sep_str,
                                        self.styles.divider,
                                    );
                                    push_tok(
                                        &mut tok_regions,
                                        Rect::new(cursor_x, center_y, sep_w as u16, 1),
                                        "divider",
                                    );

                                    let sib_w = slot_w.min(rem - sep_w);
                                    let sib_x = cursor_x + sep_w as u16;
                                    item_hit_rects
                                        .push((Rect::new(sib_x, center_y, sib_w as u16, 1), cur));
                                    self.render_horizontal_carousel_slot(
                                        &render_ctx,
                                        item,
                                        selectable_nums[cur],
                                        false,
                                        sib_x,
                                        center_y,
                                        sib_w,
                                        buf,
                                        &mut marquee_overflow,
                                        tok_regions.as_mut(),
                                    );
                                    cursor_x = sib_x + sib_w as u16;
                                    sibs_drawn += 1;
                                    self.dim_carousel_sibling_rect(
                                        Rect::new(sib_x, center_y, sib_w as u16, 1),
                                        sibs_drawn,
                                        buf,
                                    );
                                }
                            }
                        }
                        _ => {
                            let mut vis_row = 0usize;
                            for (idx, item) in level.items.iter().enumerate().skip(offset) {
                                if vis_row >= menu_display_h {
                                    break;
                                }
                                if item.is_divider() && !self.show_dividers {
                                    continue;
                                }
                                let row_y = menu_start_y + vis_row as u16;
                                if row_y >= menu_start_y + menu_display_h as u16 {
                                    break;
                                }
                                if !item.is_divider() {
                                    item_hit_rects
                                        .push((Rect::new(sec_x, row_y, sec_w as u16, 1), idx));
                                }
                                self.render_vertical_menu_row(
                                    &render_ctx,
                                    item,
                                    selectable_nums[idx],
                                    idx == level.selected_idx,
                                    row_y,
                                    buf,
                                    &mut marquee_overflow,
                                    tok_regions.as_mut(),
                                );
                                vis_row += 1;
                            }
                        }
                    }

                    pending_hits.push((
                        Rect::new(sec_x, menu_start_y, sec_w as u16, menu_display_h as u16),
                        HitTarget::MenuViewport,
                    ));
                }
                "active_tag" => {
                    let border = &sec.border;
                    let (sec_x, sec_y, sec_w, sec_h) = Self::draw_section_border(
                        *border,
                        cur_y,
                        clamped_h as u16,
                        win,
                        sec_inner_x,
                        sec_avail_w,
                        &b,
                        border_style,
                        buf,
                    );
                    if sec_h > 0 {
                        let padded = crate::layout::inset_by_padding(
                            Rect::new(sec_x, sec_y, sec_w as u16, sec_h),
                            sec.padding,
                        );
                        let (sec_x, sec_y, sec_w, sec_h) =
                            (padded.x, padded.y, padded.width as usize, padded.height);
                        if sec_h == 0 || sec_w == 0 {
                            continue;
                        }
                        let tag_ctx = MenuRenderContext {
                            win,
                            inner_x: sec_x,
                            avail_w: sec_w,
                            dir,
                            align: None,
                            slot_order: &slot_order,
                            show_indicator,
                            show_icon,
                            show_shortcut_slot,
                            show_label,
                            show_tag,
                            full_width_divider: false,
                            borders: &b,
                            border_style,
                            macro_ctx: &macro_ctx,
                        };
                        let sel_item = level.items.get(level.selected_idx);
                        self.render_active_tag_band(
                            &tag_ctx,
                            sel_item,
                            sec_y,
                            buf,
                            &mut marquee_overflow,
                        );
                        push_tok(
                            &mut tok_regions,
                            Rect::new(sec_x, sec_y, sec_w as u16, 1),
                            "accent",
                        );
                    }
                }
                "plugins" if !sec.has_nested_children() && sec.plugin_widget_id.is_none() => {
                    let border = &sec.border;
                    let align = &sec.align;
                    let (sec_x, sec_y, sec_w, sec_h) = Self::draw_section_border(
                        *border,
                        cur_y,
                        clamped_h as u16,
                        win,
                        sec_inner_x,
                        sec_avail_w,
                        &b,
                        border_style,
                        buf,
                    );
                    let padded = crate::layout::inset_by_padding(
                        Rect::new(sec_x, sec_y, sec_w as u16, sec_h),
                        sec.padding,
                    );
                    let (sec_x, sec_y, sec_w, sec_h) =
                        (padded.x, padded.y, padded.width as usize, padded.height);
                    let rows_to_draw = active_plugin_rows.min(sec_h as usize);
                    for (p_idx, prow) in self.plugin_rows.iter().take(rows_to_draw).enumerate() {
                        let py = sec_y + p_idx as u16;
                        pending_hits.push((
                            Rect::new(sec_x, py, sec_w as u16, 1),
                            HitTarget::PluginRow(p_idx),
                        ));
                        if prow.is_divider {
                            let div_char = &self.styles.divider_char;
                            if self.styles.divider_is_screen_width && *border == SectionBorder::None
                            {
                                let lt = ResolvedWindowBorders::resolve_left_tee(
                                    &b.border_vertical_left,
                                    div_char,
                                    &b.left_tee,
                                );
                                let rt = ResolvedWindowBorders::resolve_right_tee(
                                    &b.border_vertical_right,
                                    div_char,
                                    &b.right_tee,
                                );
                                buf.set_string(win.x, py, lt, border_style);
                                buf.set_string(win.x + win.width - 1, py, rt, border_style);
                                let div_w = win.width.saturating_sub(2) as usize;
                                let div_line = div_char.repeat(div_w);
                                buf.set_line(
                                    win.x + 1,
                                    py,
                                    &Line::from(vec![Span::styled(div_line, self.styles.divider)]),
                                    div_w as u16,
                                );
                                push_tok(
                                    &mut tok_regions,
                                    Rect::new(win.x + 1, py, div_w as u16, 1),
                                    "divider",
                                );
                                push_tok(&mut tok_regions, Rect::new(win.x, py, 1, 1), "left_tee");
                                push_tok(
                                    &mut tok_regions,
                                    Rect::new(win.x + win.width - 1, py, 1, 1),
                                    "right_tee",
                                );
                            } else {
                                let div_line = div_char.repeat(sec_w);
                                buf.set_line(
                                    sec_x,
                                    py,
                                    &Line::from(vec![Span::styled(div_line, self.styles.divider)]),
                                    sec_w as u16,
                                );
                                push_tok(
                                    &mut tok_regions,
                                    Rect::new(sec_x, py, sec_w as u16, 1),
                                    "divider",
                                );
                            }
                        } else {
                            let text_vis = visible_text_len(&prow.text);
                            let text_to_render = if text_vis > sec_w && sec_w > 0 {
                                marquee_overflow = true;
                                get_marquee_slice(
                                    &prow.text,
                                    sec_w,
                                    self.marquee_tracker.offset,
                                    &self.styles.marquee_char,
                                    self.styles.marquee_gap,
                                )
                            } else {
                                prow.text.clone()
                            };
                            let mut spans = parse_bbcode_spans(&text_to_render, self.styles.plugin);
                            let used_w: usize =
                                spans.iter().map(|s| visible_text_len(&s.content)).sum();
                            let eff_align = align.unwrap_or(if dir == TextDir::Rtl {
                                Align::Right
                            } else {
                                Align::Left
                            });
                            let pad_start =
                                Self::compute_align_pad_left(eff_align, dir, sec_w, used_w);
                            if pad_start > 0 {
                                spans.insert(
                                    0,
                                    Span::styled(" ".repeat(pad_start), self.styles.plugin),
                                );
                            }
                            buf.set_line(sec_x, py, &Line::from(spans), sec_w as u16);
                            push_tok(
                                &mut tok_regions,
                                Rect::new(sec_x, py, sec_w as u16, 1),
                                "plugin",
                            );
                        }
                    }
                }
                _ => {
                    if let Some(hr) = sec.standalone_hr() {
                        let hr_valign = match &sec.kind {
                            crate::layout::SectionKind::TableBody(rows) => rows
                                .first()
                                .and_then(|r| {
                                    r.cells
                                        .iter()
                                        .find(|c| c.hr.is_some())
                                        .and_then(|c| c.valign)
                                        .or(r.valign)
                                })
                                .or(sec.valign)
                                .unwrap_or(bashmenu_core::VAlign::Top),
                            crate::layout::SectionKind::Widget { .. } => {
                                sec.valign.unwrap_or(bashmenu_core::VAlign::Top)
                            }
                        };
                        let cur_y = cur_y.saturating_add(bashmenu_core::valign_offset(
                            hr_valign,
                            sec_rect.height,
                            1,
                        ));
                        let char_expr = &hr.char_expr;
                        let token = &sec.token;
                        let div_char = char_expr
                            .as_deref()
                            .map(|expr| interpolate_placeholders(expr, &macro_ctx))
                            .filter(|s| !s.is_empty() && !s.contains("{theme.divider.char}"))
                            .unwrap_or_else(|| self.styles.divider_char.clone());
                        let div_style = if token.is_some() {
                            resolve_layout_token(&self.styles, token.as_deref())
                        } else {
                            self.styles.divider
                        };
                        let is_full_width = sec_inner_x == inner_x && sec_avail_w == avail_w;
                        if is_full_width && self.styles.divider_is_screen_width {
                            let lt = ResolvedWindowBorders::resolve_left_tee(
                                &b.border_vertical_left,
                                &div_char,
                                &b.left_tee,
                            );
                            let rt = ResolvedWindowBorders::resolve_right_tee(
                                &b.border_vertical_right,
                                &div_char,
                                &b.right_tee,
                            );
                            buf.set_string(win.x, cur_y, lt, border_style);
                            buf.set_string(win.x + win.width - 1, cur_y, rt, border_style);
                            let div_w = win.width.saturating_sub(2) as usize;
                            let div_line = div_char.repeat(div_w);
                            buf.set_line(
                                win.x + 1,
                                cur_y,
                                &Line::from(vec![Span::styled(div_line, div_style)]),
                                div_w as u16,
                            );
                            push_tok(
                                &mut tok_regions,
                                Rect::new(win.x + 1, cur_y, div_w as u16, 1),
                                "divider",
                            );
                            push_tok(&mut tok_regions, Rect::new(win.x, cur_y, 1, 1), "left_tee");
                            push_tok(
                                &mut tok_regions,
                                Rect::new(win.x + win.width - 1, cur_y, 1, 1),
                                "right_tee",
                            );
                        } else {
                            let div_line = div_char.repeat(sec_avail_w);
                            buf.set_line(
                                sec_inner_x,
                                cur_y,
                                &Line::from(vec![Span::styled(div_line, div_style)]),
                                sec_avail_w as u16,
                            );
                            push_tok(
                                &mut tok_regions,
                                Rect::new(sec_inner_x, cur_y, sec_avail_w as u16, 1),
                                "divider",
                            );
                        }
                    } else {
                        let sec_rect =
                            Rect::new(sec_inner_x, cur_y, sec_avail_w as u16, clamped_h as u16);
                        let mut cell_hits = Vec::new();
                        crate::layout::render_generic_layout_section_with_hits(
                            sec_rect,
                            sec,
                            dir,
                            &self.styles,
                            Some(&layout_text_ctx),
                            &mut cell_hits,
                            buf,
                        );
                        if sec_rect.width > 0 && sec_rect.height > 0 {
                            let mut has_big_obj = false;
                            let mut first_tok: Option<&str> =
                                sec.plugin_widget_id.as_deref().and_then(|pid| {
                                    self.styles
                                        .plugin_widget_attr(pid, "token")
                                        .or_else(|| {
                                            self.styles.plugin_widget_attr(pid, "color-token")
                                        })
                                        .map(str::trim)
                                        .filter(|s| !s.is_empty())
                                });
                            if let crate::layout::SectionKind::TableBody(rows) = &sec.kind {
                                for row in rows {
                                    for cell in &row.cells {
                                        if matches!(
                                            cell.slot.as_deref(),
                                            Some("clock") | Some("banner")
                                        ) {
                                            has_big_obj = true;
                                        }
                                        if first_tok.is_none() {
                                            if cell.slot.as_deref() == Some("clock") {
                                                let cid =
                                                    cell.clock_id.as_deref().or(cell.id.as_deref());
                                                first_tok = self
                                                    .styles
                                                    .widget_clock_for(cid)
                                                    .and_then(|c| c.color_token.as_deref())
                                                    .map(str::trim)
                                                    .filter(|s| !s.is_empty());
                                            }
                                            if first_tok.is_none() {
                                                first_tok = cell
                                                    .token
                                                    .as_deref()
                                                    .or(row.token.as_deref())
                                                    .or(sec.token.as_deref());
                                            }
                                        }
                                    }
                                }
                            }
                            let key = crate::layout::canonical_layout_token_key(
                                first_tok.or(sec.token.as_deref()),
                            )
                            .unwrap_or(if has_big_obj {
                                "accent"
                            } else {
                                "text"
                            });
                            push_tok(&mut tok_regions, sec_rect, key);
                            if let Some(pid) = sec.plugin_widget_id.as_deref() {
                                pending_hits
                                    .push((sec_rect, HitTarget::PluginWidget(pid.to_string())));
                            }
                            for (c_rect, cid_opt, tok_key) in cell_hits {
                                push_tok(&mut tok_regions, c_rect, tok_key);
                                if let Some(cid) = cid_opt {
                                    pending_hits.push((c_rect, HitTarget::ClockWidget(cid)));
                                }
                            }
                        } else if let Some(pid) = sec.plugin_widget_id.as_deref() {
                            pending_hits.push((sec_rect, HitTarget::PluginWidget(pid.to_string())));
                        }
                    }
                }
            }
        }

        for (rect, target) in pending_hits {
            self.hit_map.push(rect, target);
        }
        for (rect, idx) in item_hit_rects {
            self.hit_map.push(rect, HitTarget::MenuItem(idx));
        }

        if layout_marquee_overflow.get() {
            marquee_overflow = true;
        }
        self.has_marquee_overflow = marquee_overflow;

        // Record gutter hit regions
        if status_on_top {
            self.hit_map.push(
                Rect::new(win.x + 1, win.y + 1, win.width.saturating_sub(2), 1),
                HitTarget::StatusGutter,
            );
        }
        if split_bottom {
            self.hit_map.push(
                Rect::new(
                    win.x + 1,
                    help_border_y + 1,
                    sep_x.saturating_sub(1) as u16,
                    help_rows as u16,
                ),
                HitTarget::HelpGutter,
            );
            self.hit_map.push(
                Rect::new(
                    win.x + sep_x as u16 + 1,
                    normal_gutter_border_y + 1,
                    right_seg_len as u16,
                    normal_rows as u16,
                ),
                HitTarget::StatusGutter,
            );
        } else if has_help {
            self.hit_map.push(
                Rect::new(
                    win.x + 1,
                    help_border_y + 1,
                    win.width.saturating_sub(2),
                    help_rows as u16,
                ),
                HitTarget::HelpGutter,
            );
        } else if has_bottom_status {
            self.hit_map.push(
                Rect::new(
                    win.x + 1,
                    normal_gutter_border_y + 1,
                    win.width.saturating_sub(2),
                    normal_rows as u16,
                ),
                HitTarget::StatusGutter,
            );
        }

        let gutter_lt = ResolvedWindowBorders::resolve_left_tee(
            &b.border_vertical_left,
            &b.gutter_border,
            &b.gutter_left_tee,
        );
        let gutter_rt = ResolvedWindowBorders::resolve_right_tee(
            &b.border_vertical_right,
            &b.gutter_border,
            &b.gutter_right_tee,
        );
        let gutter_tt = ResolvedWindowBorders::resolve_top_tee(
            &b.gutter_border,
            &b.gutter_separator,
            &b.gutter_top_tee,
        );
        let gutter_bt = ResolvedWindowBorders::resolve_bottom_tee(
            &b.border_horizontal_bottom,
            &b.gutter_separator,
            &b.gutter_bottom_tee,
        );
        let sep_lt = ResolvedWindowBorders::resolve_left_tee(
            &b.gutter_separator,
            &b.gutter_border,
            &b.left_tee,
        );

        // 5. Render Gutter Borders and Content
        if !has_bottom_gutter {
            // Template omits both bottom gutters; menu content extends down to bot_y
        } else if !split_bottom && has_help {
            // Full-width bottom help gutter (supports vertical expansion cleanly)
            let full_bar = format!(
                "{}{}{}",
                gutter_lt,
                b.gutter_border.repeat(w.saturating_sub(2)),
                gutter_rt
            );
            buf.set_string(win.x, help_border_y, &full_bar, border_style);

            let help_top_content_y = help_border_y + 1;
            for r in 0..help_rows {
                let gy = help_top_content_y + r as u16;
                if gy >= bot_y {
                    break;
                }
                buf.set_string(win.x, gy, &b.border_vertical_left, border_style);
                for x in (win.x + 1)..(win.x + win.width - 1) {
                    buf[(x, gy)].set_char(' ').set_style(self.styles.text);
                }
                let h_text = help_lines.get(r).map(|s| s.as_str()).unwrap_or("");
                let h_spans = parse_bbcode_spans(h_text, self.styles.help_text);
                buf.set_line(win.x + 3, gy, &Line::from(h_spans), left_gutter_w as u16);
                buf.set_string(
                    win.x + win.width - 1,
                    gy,
                    &b.border_vertical_right,
                    border_style,
                );
            }
        } else if !split_bottom && has_bottom_status {
            // Full-width bottom status gutter (no help gutter in template)
            let full_bar = format!(
                "{}{}{}",
                gutter_lt,
                b.gutter_border.repeat(w.saturating_sub(2)),
                gutter_rt
            );
            buf.set_string(win.x, normal_gutter_border_y, &full_bar, border_style);

            let status_offset = normal_rows.saturating_sub(status_lines.len());
            for r in 0..normal_rows {
                let gy = normal_gutter_border_y + 1 + r as u16;
                if gy >= bot_y {
                    break;
                }
                buf.set_string(win.x, gy, &b.border_vertical_left, border_style);
                let s_idx = r as isize - status_offset as isize;
                let s_text = if s_idx >= 0 {
                    status_lines
                        .get(s_idx as usize)
                        .map(|s| s.as_str())
                        .unwrap_or("")
                } else {
                    ""
                };
                let s_vis = visible_text_len(s_text);
                let s_pad = right_gutter_w.saturating_sub(s_vis);
                let mut s_spans = vec![Span::styled(" ".repeat(s_pad), self.styles.gutter)];
                s_spans.append(&mut parse_bbcode_spans(s_text, self.styles.gutter));
                buf.set_line(win.x + 3, gy, &Line::from(s_spans), right_gutter_w as u16);
                buf.set_string(
                    win.x + win.width - 1,
                    gy,
                    &b.border_vertical_right,
                    border_style,
                );
            }
        } else if help_rows > normal_rows {
            // 5a. Render help gutter top border at help_border_y
            buf.set_string(win.x, help_border_y, gutter_lt, border_style);
            buf.set_string(
                win.x + 1,
                help_border_y,
                b.gutter_border.repeat(left_seg_len),
                border_style,
            );
            buf.set_string(
                win.x + sep_x as u16,
                help_border_y,
                &b.border_top_right,
                border_style,
            );

            // 5b. Render expanded help rows above normal_gutter_border_y (covering plugins on left side)
            let help_top_content_y = help_border_y + 1;
            for gy in help_top_content_y..normal_gutter_border_y {
                let line_idx = (gy - help_top_content_y) as usize;
                buf.set_string(win.x, gy, &b.border_vertical_left, border_style);
                for x in (win.x + 1)..(win.x + sep_x as u16) {
                    buf[(x, gy)].set_char(' ').set_style(self.styles.text);
                }
                if let Some(h_text) = help_lines.get(line_idx) {
                    let h_spans = parse_bbcode_spans(h_text, self.styles.help_text);
                    buf.set_line(win.x + 3, gy, &Line::from(h_spans), left_gutter_w as u16);
                }
                buf.set_string(win.x + sep_x as u16, gy, &b.gutter_separator, border_style);
            }

            // 5c. Render normal_gutter_border_y row
            // Left side: help line continues through this row
            let border_line_idx = (normal_gutter_border_y - help_top_content_y) as usize;
            buf.set_string(
                win.x,
                normal_gutter_border_y,
                &b.border_vertical_left,
                border_style,
            );
            for x in (win.x + 1)..(win.x + sep_x as u16) {
                buf[(x, normal_gutter_border_y)]
                    .set_char(' ')
                    .set_style(self.styles.text);
            }
            if let Some(h_text) = help_lines.get(border_line_idx) {
                let h_spans = parse_bbcode_spans(h_text, self.styles.help_text);
                buf.set_line(
                    win.x + 3,
                    normal_gutter_border_y,
                    &Line::from(h_spans),
                    left_gutter_w as u16,
                );
            }
            // Connector at sep_x: left tee connecting vertical separator to status top border
            buf.set_string(
                win.x + sep_x as u16,
                normal_gutter_border_y,
                sep_lt,
                border_style,
            );
            // Right side: status gutter top border (completely untouched and in normal position!)
            buf.set_string(
                win.x + sep_x as u16 + 1,
                normal_gutter_border_y,
                b.gutter_border.repeat(right_seg_len),
                border_style,
            );
            buf.set_string(
                win.x + win.width - 1,
                normal_gutter_border_y,
                gutter_rt,
                border_style,
            );

            // 5d. Render gutter content rows below normal_gutter_border_y
            let status_offset = normal_rows - status_lines.len();
            for r in 0..normal_rows {
                let gy = normal_gutter_border_y + 1 + r as u16;
                let line_idx = (gy - help_top_content_y) as usize;
                buf.set_string(win.x, gy, &b.border_vertical_left, border_style);

                let h_text = help_lines.get(line_idx).map(|s| s.as_str()).unwrap_or("");
                let h_spans = parse_bbcode_spans(h_text, self.styles.help_text);
                buf.set_line(win.x + 3, gy, &Line::from(h_spans), left_gutter_w as u16);

                buf.set_string(win.x + sep_x as u16, gy, &b.gutter_separator, border_style);

                let s_idx = r as isize - status_offset as isize;
                let s_text = if s_idx >= 0 {
                    status_lines
                        .get(s_idx as usize)
                        .map(|s| s.as_str())
                        .unwrap_or("")
                } else {
                    ""
                };
                let s_vis = visible_text_len(s_text);
                let s_pad = right_gutter_w.saturating_sub(s_vis);
                let mut s_spans = vec![Span::styled(" ".repeat(s_pad), self.styles.gutter)];
                s_spans.append(&mut parse_bbcode_spans(s_text, self.styles.gutter));
                buf.set_line(
                    win.x + sep_x as u16 + 3,
                    gy,
                    &Line::from(s_spans),
                    right_gutter_w as u16,
                );

                buf.set_string(
                    win.x + win.width - 1,
                    gy,
                    &b.border_vertical_right,
                    border_style,
                );
            }
        } else {
            // Normal unexpanded gutter rendering
            let gt_line = format!(
                "{}{}{}{}{}",
                gutter_lt,
                b.gutter_border.repeat(left_seg_len),
                gutter_tt,
                b.gutter_border.repeat(right_seg_len),
                gutter_rt
            );
            buf.set_string(win.x, normal_gutter_border_y, &gt_line, border_style);

            let status_offset = normal_rows - status_lines.len();
            for r in 0..normal_rows {
                let gy = normal_gutter_border_y + 1 + r as u16;
                buf.set_string(win.x, gy, &b.border_vertical_left, border_style);

                let h_text = help_lines.get(r).map(|s| s.as_str()).unwrap_or("");
                let h_spans = parse_bbcode_spans(h_text, self.styles.help_text);
                buf.set_line(win.x + 3, gy, &Line::from(h_spans), left_gutter_w as u16);

                buf.set_string(win.x + sep_x as u16, gy, &b.gutter_separator, border_style);

                let s_idx = r as isize - status_offset as isize;
                let s_text = if s_idx >= 0 {
                    status_lines
                        .get(s_idx as usize)
                        .map(|s| s.as_str())
                        .unwrap_or("")
                } else {
                    ""
                };
                let s_vis = visible_text_len(s_text);
                let s_pad = right_gutter_w.saturating_sub(s_vis);
                let mut s_spans = vec![Span::styled(" ".repeat(s_pad), self.styles.gutter)];
                s_spans.append(&mut parse_bbcode_spans(s_text, self.styles.gutter));
                buf.set_line(
                    win.x + sep_x as u16 + 3,
                    gy,
                    &Line::from(s_spans),
                    right_gutter_w as u16,
                );

                buf.set_string(
                    win.x + win.width - 1,
                    gy,
                    &b.border_vertical_right,
                    border_style,
                );
            }
        }

        // 7. Render Window Bottom Border at win.y + win.height - 1
        let bot_y = win.y + win.height - 1;
        let bot_line = if split_bottom {
            format!(
                "{}{}{}{}{}",
                b.border_bottom_left,
                b.border_horizontal_bottom.repeat(left_seg_len),
                gutter_bt,
                b.border_horizontal_bottom.repeat(right_seg_len),
                b.border_bottom_right
            )
        } else {
            format!(
                "{}{}{}",
                b.border_bottom_left,
                b.border_horizontal_bottom.repeat(w.saturating_sub(2)),
                b.border_bottom_right
            )
        };
        buf.set_string(win.x, bot_y, &bot_line, border_style);

        if has_bottom_gutter {
            let gt_y = if !split_bottom && has_help {
                help_border_y
            } else {
                normal_gutter_border_y
            };
            push_tok(
                &mut tok_regions,
                Rect::new(win.x + 1, gt_y, win.width.saturating_sub(2), 1),
                "gutter_border",
            );
            push_tok(
                &mut tok_regions,
                Rect::new(win.x, gt_y, 1, 1),
                "gutter_left_tee",
            );
            push_tok(
                &mut tok_regions,
                Rect::new(win.x + win.width - 1, gt_y, 1, 1),
                "gutter_right_tee",
            );
            if split_bottom {
                push_tok(
                    &mut tok_regions,
                    Rect::new(win.x + sep_x as u16, gt_y, 1, 1),
                    "gutter_top_tee",
                );
                push_tok(
                    &mut tok_regions,
                    Rect::new(win.x + sep_x as u16, bot_y, 1, 1),
                    "gutter_bottom_tee",
                );
                push_tok(
                    &mut tok_regions,
                    Rect::new(win.x + sep_x as u16, gt_y + 1, 1, normal_rows as u16),
                    "gutter_separator",
                );
                push_tok(
                    &mut tok_regions,
                    Rect::new(
                        win.x + 1,
                        help_border_y + 1,
                        sep_x.saturating_sub(1) as u16,
                        help_rows as u16,
                    ),
                    "help_text",
                );
                push_tok(
                    &mut tok_regions,
                    Rect::new(
                        win.x + sep_x as u16 + 1,
                        gt_y + 1,
                        right_seg_len as u16,
                        normal_rows as u16,
                    ),
                    "gutter",
                );
            } else if has_help {
                push_tok(
                    &mut tok_regions,
                    Rect::new(
                        win.x + 1,
                        help_border_y + 1,
                        win.width.saturating_sub(2),
                        help_rows as u16,
                    ),
                    "help_text",
                );
            } else if has_bottom_status {
                push_tok(
                    &mut tok_regions,
                    Rect::new(
                        win.x + 1,
                        gt_y + 1,
                        win.width.saturating_sub(2),
                        normal_rows as u16,
                    ),
                    "gutter",
                );
            }
        }

        // Record background tint regions for `#gutter`, `#help`, and `#status`
        // (which are rendered outside `content_sections`).
        {
            let gutter_sec = self.layout.body.sections.iter().find(|s| {
                s.id.as_deref()
                    .is_some_and(|id| id.eq_ignore_ascii_case("gutter"))
            });
            let help_sec = self.layout.body.sections.iter().find(|s| {
                s.id.as_deref()
                    .is_some_and(|id| id.eq_ignore_ascii_case("help"))
            });
            let status_sec = self.layout.body.sections.iter().find(|s| {
                s.id.as_deref()
                    .is_some_and(|id| id.eq_ignore_ascii_case("status"))
            });

            let gutter_row = gutter_sec.and_then(|s| match &s.kind {
                crate::layout::SectionKind::TableBody(rows) => rows.first(),
                _ => None,
            });
            let help_cell = gutter_row.and_then(|r| {
                r.cells.iter().find(|c| {
                    c.slot
                        .as_deref()
                        .is_some_and(|sl| sl.eq_ignore_ascii_case("help"))
                        || c.id
                            .as_deref()
                            .is_some_and(|id| id.eq_ignore_ascii_case("gutter-help"))
                })
            });
            let status_cell = gutter_row.and_then(|r| {
                r.cells.iter().find(|c| {
                    c.slot
                        .as_deref()
                        .is_some_and(|sl| sl.eq_ignore_ascii_case("status"))
                        || c.id
                            .as_deref()
                            .is_some_and(|id| id.eq_ignore_ascii_case("gutter-status"))
                })
            });

            if has_bottom_gutter {
                let gt_y = if !split_bottom && has_help {
                    help_border_y
                } else {
                    normal_gutter_border_y
                };
                let gutter_rows = if !split_bottom && has_help {
                    help_rows as u16
                } else {
                    normal_rows as u16
                };
                let has_body_border = self.layout.body.border != crate::layout::BorderSpec::None;
                let bottom_edge = win.y.saturating_add(win.height);
                let full_gutter_with_border = if has_body_border {
                    let outer_h = gutter_rows
                        .saturating_add(2)
                        .min(bottom_edge.saturating_sub(gt_y));
                    Rect::new(win.x, gt_y, win.width, outer_h)
                } else {
                    Rect::new(
                        win.x + 1,
                        gt_y,
                        win.width.saturating_sub(2),
                        gutter_rows.saturating_add(1),
                    )
                };
                let full_gutter_border = if has_body_border {
                    crate::layout::SectionBorder::Theme
                } else {
                    crate::layout::SectionBorder::Top
                };
                let full_gutter_rect = Rect::new(
                    win.x + 1,
                    gt_y + 1,
                    win.width.saturating_sub(2),
                    gutter_rows,
                );
                if let Some(gs) = gutter_sec {
                    if gs.tint_id.is_some() {
                        push_tint_region(
                            &mut tint_regions,
                            &mut tint_hit_regions,
                            full_gutter_with_border,
                            full_gutter_border,
                            gs.tint_id.as_deref(),
                            gs.tint,
                            gs.tint_color.as_deref(),
                        );
                    }
                }
                if let Some(gr) = gutter_row {
                    if gr.tint_id.is_some() {
                        push_tint_region(
                            &mut tint_regions,
                            &mut tint_hit_regions,
                            full_gutter_rect,
                            crate::layout::SectionBorder::None,
                            gr.tint_id.as_deref(),
                            gr.tint,
                            gr.tint_color.as_deref(),
                        );
                    }
                }

                let help_rect = if split_bottom {
                    Some(Rect::new(
                        win.x + 1,
                        help_border_y + 1,
                        sep_x.saturating_sub(1) as u16,
                        help_rows as u16,
                    ))
                } else if has_help {
                    Some(Rect::new(
                        win.x + 1,
                        help_border_y + 1,
                        win.width.saturating_sub(2),
                        help_rows as u16,
                    ))
                } else {
                    None
                };
                if let Some(hr) = help_rect {
                    let (tid, tint_opt, color_opt) = if let Some(hc) = help_cell {
                        (hc.tint_id.as_deref(), hc.tint, hc.tint_color.as_deref())
                    } else if let Some(hs) = help_sec {
                        (hs.tint_id.as_deref(), hs.tint, hs.tint_color.as_deref())
                    } else {
                        (None, None, None)
                    };
                    if tid.is_some() {
                        let (_, _, tb) = self.styles.resolve_tint_for_id(tid, tint_opt, color_opt);
                        let eff_hr = if tb && has_body_border {
                            let y0 = help_border_y;
                            let h0 = help_rows
                                .saturating_add(2)
                                .min(bottom_edge.saturating_sub(y0) as usize)
                                as u16;
                            let w0 = if split_bottom {
                                sep_x as u16
                            } else {
                                win.width
                            };
                            Rect::new(win.x, y0, w0, h0)
                        } else {
                            hr
                        };
                        push_tint_region(
                            &mut tint_regions,
                            &mut tint_hit_regions,
                            eff_hr,
                            crate::layout::SectionBorder::None,
                            tid,
                            tint_opt,
                            color_opt,
                        );
                    }
                }

                let bottom_status_rect = if split_bottom {
                    Some(Rect::new(
                        win.x + sep_x as u16 + 1,
                        gt_y + 1,
                        right_seg_len as u16,
                        normal_rows as u16,
                    ))
                } else if has_bottom_status {
                    Some(Rect::new(
                        win.x + 1,
                        gt_y + 1,
                        win.width.saturating_sub(2),
                        normal_rows as u16,
                    ))
                } else {
                    None
                };
                if let Some(sr) = bottom_status_rect {
                    let (tid, tint_opt, color_opt) = if let Some(sc) = status_cell {
                        (sc.tint_id.as_deref(), sc.tint, sc.tint_color.as_deref())
                    } else if let Some(ss) = status_sec {
                        (ss.tint_id.as_deref(), ss.tint, ss.tint_color.as_deref())
                    } else {
                        (None, None, None)
                    };
                    if tid.is_some() {
                        let (_, _, tb) = self.styles.resolve_tint_for_id(tid, tint_opt, color_opt);
                        let eff_sr = if tb && has_body_border {
                            let y0 = gt_y;
                            let h0 = (normal_rows as u16)
                                .saturating_add(2)
                                .min(bottom_edge.saturating_sub(y0));
                            if split_bottom {
                                let x0 = win.x + sep_x as u16;
                                let w0 = win.x.saturating_add(win.width).saturating_sub(x0);
                                Rect::new(x0, y0, w0, h0)
                            } else {
                                Rect::new(win.x, y0, win.width, h0)
                            }
                        } else {
                            sr
                        };
                        push_tint_region(
                            &mut tint_regions,
                            &mut tint_hit_regions,
                            eff_sr,
                            crate::layout::SectionBorder::None,
                            tid,
                            tint_opt,
                            color_opt,
                        );
                    }
                }
            }

            if status_on_top {
                let top_status_rect =
                    Rect::new(win.x + 1, win.y + 1, win.width.saturating_sub(2), 1);
                if let Some(sc) = status_cell {
                    if sc.tint_id.is_some() {
                        push_tint_region(
                            &mut tint_regions,
                            &mut tint_hit_regions,
                            top_status_rect,
                            crate::layout::SectionBorder::None,
                            sc.tint_id.as_deref(),
                            sc.tint,
                            sc.tint_color.as_deref(),
                        );
                    }
                } else if let Some(ss) = status_sec {
                    if ss.tint_id.is_some() {
                        push_tint_region(
                            &mut tint_regions,
                            &mut tint_hit_regions,
                            top_status_rect,
                            crate::layout::SectionBorder::None,
                            ss.tint_id.as_deref(),
                            ss.tint,
                            ss.tint_color.as_deref(),
                        );
                    }
                }
            }
        }
        if let Some(regs) = tok_regions {
            self.token_regions = regs;
        }
        if let Some(hits) = tint_hit_regions {
            self.tint_hit_regions = hits;
        }
        self.tint_regions = tint_regions;

        // Draw optional drop shadow when layout window is inset inside terminal area
        if self.layout.body.shadow && (win.width < area.width || win.height < area.height) {
            draw_box_drop_shadow(win, area, &self.styles, buf);
        }

        _vert_span_guard.finish(buf, &b);

        // 8. Composite background wallpaper if active.
        // Themes locked to `renderer: ansi` bypass pixel-mode transparency
        // (`Color::Reset`) so `WallpaperCompositor` composites ANSI block cells
        // directly into the Ratatui buffer even on Kitty / `/dev/fb0 -i`.
        let use_pixel_wallpaper = self.framebuffer_image_mode
            && self
                .wallpaper
                .as_ref()
                .is_some_and(|w| !w.config.prefers_ansi_renderer());
        if use_pixel_wallpaper {
            let wp_active = self
                .wallpaper
                .as_ref()
                .map(|w| {
                    !matches!(
                        w.config.effective_pixel_mode_source(),
                        bashmenu_core::BackgroundSource::None
                    )
                })
                .unwrap_or(false);
            if wp_active {
                for y in area.top()..area.bottom() {
                    for x in area.left()..area.right() {
                        let cell = &mut buf[(x, y)];
                        if cell.bg == self.styles.background {
                            cell.bg = Color::Reset;
                        }
                    }
                }
                crate::wallpaper::publish_frame_tints(&self.tint_regions);
            } else if !self.defer_tints {
                apply_buffer_tints(
                    area,
                    buf,
                    &self.tint_regions,
                    self.styles.background,
                    self.styles.tier,
                );
                crate::wallpaper::publish_frame_tints(&[]);
            }
        } else if let Some(compositor) = &mut self.wallpaper {
            if self.framebuffer_image_mode {
                crate::wallpaper::publish_frame_tints(&[]);
            }
            compositor.color_tier = Some(self.styles.tier);
            if let Some(grid) = compositor.get_grid(
                area.width as usize,
                area.height as usize,
                self.styles.background,
            ) {
                composite_buffer_with_tints(
                    area,
                    buf,
                    grid,
                    self.styles.background,
                    &self.tint_regions,
                    self.styles.tier,
                );
            } else if !self.defer_tints {
                apply_buffer_tints(
                    area,
                    buf,
                    &self.tint_regions,
                    self.styles.background,
                    self.styles.tier,
                );
            }
        } else if !self.defer_tints {
            apply_buffer_tints(
                area,
                buf,
                &self.tint_regions,
                self.styles.background,
                self.styles.tier,
            );
        }
    }

    /// Draws an optional per-`<tbody>` border (`border="theme|single|double|rounded|top|bottom|left|right|none"`),
    /// connecting any touching horizontal borders with themed T-junctions,
    /// and returns the inset `(content_x, content_y, content_w, content_h)` for the section.
    #[allow(clippy::too_many_arguments)]
    fn draw_section_border(
        border: SectionBorder,
        sec_y: u16,
        sec_h: u16,
        win: Rect,
        inner_x: u16,
        avail_w: usize,
        borders: &ResolvedWindowBorders,
        border_style: ratatui::style::Style,
        buf: &mut Buffer,
    ) -> (u16, u16, usize, u16) {
        match border {
            SectionBorder::None => (inner_x, sec_y, avail_w, sec_h),
            SectionBorder::Top => {
                if sec_h < 2 {
                    return (inner_x, sec_y, avail_w, sec_h);
                }
                let lt = ResolvedWindowBorders::resolve_left_tee(
                    &borders.border_vertical_left,
                    &borders.gutter_border,
                    &borders.gutter_left_tee,
                );
                let rt = ResolvedWindowBorders::resolve_right_tee(
                    &borders.border_vertical_right,
                    &borders.gutter_border,
                    &borders.gutter_right_tee,
                );
                let line = format!(
                    "{}{}{}",
                    lt,
                    borders
                        .gutter_border
                        .repeat(win.width.saturating_sub(2) as usize),
                    rt
                );
                buf.set_string(win.x, sec_y, &line, border_style);
                (inner_x, sec_y + 1, avail_w, sec_h.saturating_sub(1))
            }
            SectionBorder::Bottom => {
                if sec_h < 2 {
                    return (inner_x, sec_y, avail_w, sec_h);
                }
                let bot_y = sec_y + sec_h - 1;
                let lt = ResolvedWindowBorders::resolve_left_tee(
                    &borders.border_vertical_left,
                    &borders.gutter_border,
                    &borders.gutter_left_tee,
                );
                let rt = ResolvedWindowBorders::resolve_right_tee(
                    &borders.border_vertical_right,
                    &borders.gutter_border,
                    &borders.gutter_right_tee,
                );
                let line = format!(
                    "{}{}{}",
                    lt,
                    borders
                        .gutter_border
                        .repeat(win.width.saturating_sub(2) as usize),
                    rt
                );
                buf.set_string(win.x, bot_y, &line, border_style);
                (inner_x, sec_y, avail_w, sec_h.saturating_sub(1))
            }
            SectionBorder::Left => {
                if avail_w < 2 {
                    return (inner_x, sec_y, avail_w, sec_h);
                }
                let vl = if borders.border_vertical_left.trim().is_empty() {
                    "│"
                } else {
                    borders.border_vertical_left.as_str()
                };
                for y in sec_y..sec_y.saturating_add(sec_h) {
                    buf.set_string(inner_x, y, vl, border_style);
                }
                crate::layout::record_and_connect_vertical_border_tees(
                    buf, inner_x, sec_y, sec_h, vl, borders,
                );
                // Leave a 1-column breathing-room gap inside the vertical border.
                (inner_x + 2, sec_y, avail_w.saturating_sub(2), sec_h)
            }
            SectionBorder::Right => {
                if avail_w < 2 {
                    return (inner_x, sec_y, avail_w, sec_h);
                }
                let vr = if borders.border_vertical_right.trim().is_empty() {
                    "│"
                } else {
                    borders.border_vertical_right.as_str()
                };
                let right_x = inner_x + avail_w as u16 - 1;
                for y in sec_y..sec_y.saturating_add(sec_h) {
                    buf.set_string(right_x, y, vr, border_style);
                }
                crate::layout::record_and_connect_vertical_border_tees(
                    buf, right_x, sec_y, sec_h, vr, borders,
                );
                (inner_x, sec_y, avail_w.saturating_sub(2), sec_h)
            }
            SectionBorder::Theme
            | SectionBorder::Single
            | SectionBorder::Double
            | SectionBorder::Rounded => {
                if sec_h < 3 || avail_w < 4 {
                    return (inner_x, sec_y, avail_w, sec_h);
                }
                let (tl, tr, bl, br, ht, hb, vl, vr) = match border {
                    SectionBorder::Single => ("┌", "┐", "└", "┘", "─", "─", "│", "│"),
                    SectionBorder::Double => ("╔", "╗", "╚", "╝", "═", "═", "║", "║"),
                    SectionBorder::Rounded => ("╭", "╮", "╰", "╯", "─", "─", "│", "│"),
                    _ => (
                        borders.border_top_left.as_str(),
                        borders.border_top_right.as_str(),
                        borders.border_bottom_left.as_str(),
                        borders.border_bottom_right.as_str(),
                        borders.border_horizontal_top.as_str(),
                        borders.border_horizontal_bottom.as_str(),
                        borders.border_vertical_left.as_str(),
                        borders.border_vertical_right.as_str(),
                    ),
                };
                let inner_span = avail_w.saturating_sub(2);
                let top_line = format!("{tl}{}{tr}", ht.repeat(inner_span));
                let bot_line = format!("{bl}{}{br}", hb.repeat(inner_span));
                let bot_y = sec_y + sec_h - 1;
                buf.set_string(inner_x, sec_y, &top_line, border_style);
                buf.set_string(inner_x, bot_y, &bot_line, border_style);
                for y in (sec_y + 1)..bot_y {
                    buf.set_string(inner_x, y, vl, border_style);
                    buf.set_string(inner_x + avail_w as u16 - 1, y, vr, border_style);
                }
                (
                    inner_x + 2,
                    sec_y + 1,
                    avail_w.saturating_sub(4),
                    sec_h.saturating_sub(2),
                )
            }
            SectionBorder::Edges {
                style,
                top,
                bottom,
                left,
                right,
            } => {
                let v_need = (top as u16) + (bottom as u16);
                let h_need = ((left as usize) + (right as usize)) * 2;
                if sec_h <= v_need || avail_w <= h_need {
                    return (inner_x, sec_y, avail_w, sec_h);
                }
                let (tl, tr, bl, br, ht, hb, vl, vr) = match style {
                    crate::layout::SectionBorderStyle::Single => {
                        ("┌", "┐", "└", "┘", "─", "─", "│", "│")
                    }
                    crate::layout::SectionBorderStyle::Double => {
                        ("╔", "╗", "╚", "╝", "═", "═", "║", "║")
                    }
                    crate::layout::SectionBorderStyle::Rounded => {
                        ("╭", "╮", "╰", "╯", "─", "─", "│", "│")
                    }
                    crate::layout::SectionBorderStyle::Theme => (
                        if borders.border_top_left.trim().is_empty() {
                            "┌"
                        } else {
                            borders.border_top_left.as_str()
                        },
                        if borders.border_top_right.trim().is_empty() {
                            "┐"
                        } else {
                            borders.border_top_right.as_str()
                        },
                        if borders.border_bottom_left.trim().is_empty() {
                            "└"
                        } else {
                            borders.border_bottom_left.as_str()
                        },
                        if borders.border_bottom_right.trim().is_empty() {
                            "┘"
                        } else {
                            borders.border_bottom_right.as_str()
                        },
                        if borders.border_horizontal_top.trim().is_empty() {
                            "─"
                        } else {
                            borders.border_horizontal_top.as_str()
                        },
                        if borders.border_horizontal_bottom.trim().is_empty() {
                            "─"
                        } else {
                            borders.border_horizontal_bottom.as_str()
                        },
                        if borders.border_vertical_left.trim().is_empty() {
                            "│"
                        } else {
                            borders.border_vertical_left.as_str()
                        },
                        if borders.border_vertical_right.trim().is_empty() {
                            "│"
                        } else {
                            borders.border_vertical_right.as_str()
                        },
                    ),
                };
                let right_x = inner_x + avail_w as u16 - 1;
                let bot_y = sec_y + sec_h - 1;
                if !left && !right {
                    // Horizontal-only edges on a top-level section span to the
                    // outer window frame with matching left/right tees (parity
                    // with SectionBorder::Top / SectionBorder::Bottom).
                    let top_g = if style == crate::layout::SectionBorderStyle::Theme {
                        borders.gutter_border.as_str()
                    } else {
                        ht
                    };
                    let bot_g = if style == crate::layout::SectionBorderStyle::Theme {
                        borders.gutter_border.as_str()
                    } else {
                        hb
                    };
                    if top {
                        let lt = ResolvedWindowBorders::resolve_left_tee(
                            &borders.border_vertical_left,
                            top_g,
                            &borders.gutter_left_tee,
                        );
                        let rt = ResolvedWindowBorders::resolve_right_tee(
                            &borders.border_vertical_right,
                            top_g,
                            &borders.gutter_right_tee,
                        );
                        let line = format!(
                            "{}{}{}",
                            lt,
                            top_g.repeat(win.width.saturating_sub(2) as usize),
                            rt
                        );
                        buf.set_string(win.x, sec_y, &line, border_style);
                    }
                    if bottom {
                        let lt = ResolvedWindowBorders::resolve_left_tee(
                            &borders.border_vertical_left,
                            bot_g,
                            &borders.gutter_left_tee,
                        );
                        let rt = ResolvedWindowBorders::resolve_right_tee(
                            &borders.border_vertical_right,
                            bot_g,
                            &borders.gutter_right_tee,
                        );
                        let line = format!(
                            "{}{}{}",
                            lt,
                            bot_g.repeat(win.width.saturating_sub(2) as usize),
                            rt
                        );
                        buf.set_string(win.x, bot_y, &line, border_style);
                    }
                } else {
                    if top {
                        buf.set_string(inner_x, sec_y, ht.repeat(avail_w), border_style);
                        crate::layout::record_and_connect_horizontal_border_tees_ends(
                            buf,
                            inner_x,
                            sec_y,
                            avail_w as u16,
                            ht,
                            borders,
                            !left,
                            !right,
                        );
                    }
                    if bottom {
                        buf.set_string(inner_x, bot_y, hb.repeat(avail_w), border_style);
                        crate::layout::record_and_connect_horizontal_border_tees_ends(
                            buf,
                            inner_x,
                            bot_y,
                            avail_w as u16,
                            hb,
                            borders,
                            !left,
                            !right,
                        );
                    }
                    if left {
                        for y in sec_y..sec_y.saturating_add(sec_h) {
                            buf.set_string(inner_x, y, vl, border_style);
                        }
                        crate::layout::record_and_connect_vertical_border_tees_ends(
                            buf, inner_x, sec_y, sec_h, vl, borders, !top, !bottom,
                        );
                    }
                    if right {
                        for y in sec_y..sec_y.saturating_add(sec_h) {
                            buf.set_string(right_x, y, vr, border_style);
                        }
                        crate::layout::record_and_connect_vertical_border_tees_ends(
                            buf, right_x, sec_y, sec_h, vr, borders, !top, !bottom,
                        );
                    }
                    if top && left {
                        buf.set_string(inner_x, sec_y, tl, border_style);
                    }
                    if top && right {
                        buf.set_string(right_x, sec_y, tr, border_style);
                    }
                    if bottom && left {
                        buf.set_string(inner_x, bot_y, bl, border_style);
                    }
                    if bottom && right {
                        buf.set_string(right_x, bot_y, br, border_style);
                    }
                }
                (
                    inner_x + if left { 2 } else { 0 },
                    sec_y + if top { 1 } else { 0 },
                    avail_w.saturating_sub(h_need),
                    sec_h.saturating_sub(v_need),
                )
            }
        }
    }

    /// Computes leading horizontal padding in columns for `align` within `avail_w`.
    fn compute_align_pad_left(align: Align, dir: TextDir, avail_w: usize, used_w: usize) -> usize {
        let rem = avail_w.saturating_sub(used_w);
        match align {
            Align::Center => rem / 2,
            Align::Right => rem,
            Align::Left => 0,
            Align::End => {
                if dir == TextDir::Rtl {
                    0
                } else {
                    rem
                }
            }
            Align::Start => {
                if dir == TextDir::Rtl {
                    rem
                } else {
                    0
                }
            }
        }
    }

    /// Strips a single outer pair of `[` ... `]` brackets from an item tag
    /// while preserving any inner BBCode formatting tags.
    fn strip_outer_brackets(tag: &str) -> &str {
        let trimmed = tag.trim();
        if let Some(inner) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            inner.trim()
        } else {
            trimmed
        }
    }

    /// Clamps `scroll_offset` so `selected` stays visible while also pulling
    /// leading dividers above the first selectable item and trailing dividers
    /// below the last selectable item into view.
    fn clamp_vertical_scroll_offset(
        items: &[MenuItem],
        selected: usize,
        mut offset: usize,
        view_h: usize,
        show_dividers: bool,
    ) -> usize {
        if items.is_empty() || view_h == 0 {
            return 0;
        }
        let effective_top = if show_dividers
            && selected > 0
            && items[..selected].iter().all(MenuItem::is_divider)
        {
            0
        } else {
            selected
        };
        let effective_bottom = if show_dividers
            && selected + 1 < items.len()
            && items[selected + 1..].iter().all(MenuItem::is_divider)
        {
            items.len() - 1
        } else {
            selected
        };
        if effective_top < offset {
            offset = effective_top;
        }
        if effective_bottom >= offset + view_h {
            // Pull trailing dividers into view without ever pushing `selected` off the top.
            offset = effective_bottom
                .saturating_sub(view_h.saturating_sub(1))
                .min(selected);
        }
        offset
    }

    /// Precomputes 1-based selectable shortcut numbers for all items in a level
    /// (skipping divider items).
    fn compute_selectable_nums(items: &[MenuItem]) -> Vec<Option<usize>> {
        let mut out = Vec::with_capacity(items.len());
        let mut num = 0usize;
        for item in items {
            if item.is_divider() {
                out.push(None);
            } else {
                num += 1;
                out.push(Some(num));
            }
        }
        out
    }

    /// Formats a 1-based selectable shortcut index (`1..9`, `a..z`, `A..Z`).
    fn format_shortcut_key(&self, shortcut_num: Option<usize>, show_slot: bool) -> Option<String> {
        if !self.show_shortcuts || !show_slot {
            return None;
        }
        let n = shortcut_num?;
        if n <= 9 {
            Some(n.to_string())
        } else if n <= 35 {
            let ch = (b'a' + (n - 10) as u8) as char;
            Some(ch.to_string())
        } else if n <= 61 {
            let ch = (b'A' + (n - 36) as u8) as char;
            Some(ch.to_string())
        } else {
            None
        }
    }

    /// Renders a single vertical menu item row (or horizontal divider row).
    #[allow(clippy::too_many_arguments)]
    fn render_vertical_menu_row(
        &self,
        ctx: &MenuRenderContext<'_>,
        item: &MenuItem,
        shortcut_num: Option<usize>,
        is_active: bool,
        row_y: u16,
        buf: &mut Buffer,
        marquee_overflow: &mut bool,
        token_regions: Option<&mut Vec<(Rect, &'static str)>>,
    ) {
        if item.is_divider() {
            let div_char = &self.styles.divider_char;
            if ctx.full_width_divider {
                let lt = ResolvedWindowBorders::resolve_left_tee(
                    &ctx.borders.border_vertical_left,
                    div_char,
                    &ctx.borders.left_tee,
                );
                let rt = ResolvedWindowBorders::resolve_right_tee(
                    &ctx.borders.border_vertical_right,
                    div_char,
                    &ctx.borders.right_tee,
                );
                buf.set_string(ctx.win.x, row_y, lt, ctx.border_style);
                buf.set_string(ctx.win.x + ctx.win.width - 1, row_y, rt, ctx.border_style);
                let div_w = ctx.win.width.saturating_sub(2) as usize;
                let div_line = div_char.repeat(div_w);
                buf.set_line(
                    ctx.win.x + 1,
                    row_y,
                    &Line::from(vec![Span::styled(div_line, self.styles.divider)]),
                    div_w as u16,
                );
                if let Some(regs) = token_regions {
                    regs.push((Rect::new(ctx.win.x + 1, row_y, div_w as u16, 1), "divider"));
                    regs.push((Rect::new(ctx.win.x, row_y, 1, 1), "left_tee"));
                    regs.push((
                        Rect::new(ctx.win.x + ctx.win.width - 1, row_y, 1, 1),
                        "right_tee",
                    ));
                }
            } else {
                let div_line = div_char.repeat(ctx.avail_w);
                buf.set_line(
                    ctx.inner_x,
                    row_y,
                    &Line::from(vec![Span::styled(div_line, self.styles.divider)]),
                    ctx.avail_w as u16,
                );
                if let Some(regs) = token_regions {
                    regs.push((
                        Rect::new(ctx.inner_x, row_y, ctx.avail_w as u16, 1),
                        "divider",
                    ));
                }
            }
            return;
        }

        let indicator_owned = if !ctx.show_indicator {
            String::new()
        } else if is_active {
            if ctx.dir == TextDir::Rtl {
                let sym = &self.styles.indicator_symbol;
                let trimmed = sym.trim_end();
                let pad = sym.len().saturating_sub(trimmed.len());
                format!("{}{}", " ".repeat(pad), trimmed)
            } else {
                self.styles.indicator_symbol.clone()
            }
        } else {
            "  ".to_string()
        };
        let indicator = indicator_owned.as_str();

        let icon_slot = if !ctx.show_icon {
            String::new()
        } else {
            let raw_icon = item
                .icon
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(self.styles.default_icon.as_str());
            let resolved_icon = Some(interpolate_placeholders(raw_icon, ctx.macro_ctx));
            let ltr_icon_slot = format_icon_slot(resolved_icon.as_deref(), self.use_nerd_fonts);
            if ctx.dir == TextDir::Rtl {
                let trimmed = ltr_icon_slot.trim_end();
                let pad = ltr_icon_slot.len().saturating_sub(trimmed.len());
                format!("{}{}", " ".repeat(pad), trimmed)
            } else {
                ltr_icon_slot
            }
        };

        let shortcut_key = self.format_shortcut_key(shortcut_num, ctx.show_shortcut_slot);
        let shortcut = match shortcut_key {
            Some(key) if ctx.dir == TextDir::Rtl => format!(" {}.", key),
            Some(key) => format!("{}. ", key),
            None => String::new(),
        };

        let item_style = if is_active {
            self.styles.highlight
        } else {
            self.styles.text
        };

        let indicator_span = if ctx.show_indicator {
            Some(Span::styled(
                indicator_owned.clone(),
                if is_active {
                    self.styles.highlight
                } else {
                    self.styles.text
                },
            ))
        } else {
            None
        };
        let icon_span = if ctx.show_icon {
            Some(Span::styled(icon_slot.clone(), item_style))
        } else {
            None
        };
        let shortcut_span = if !shortcut.is_empty() {
            let sc_style = if is_active {
                self.styles.highlight.add_modifier(Modifier::BOLD)
            } else {
                self.styles.shortcut_key
            };
            Some(Span::styled(shortcut.clone(), sc_style))
        } else {
            None
        };

        // Expand placeholders in item label
        let raw_label = interpolate_placeholders(&item.label, ctx.macro_ctx);
        let (raw_left_label, raw_right_bracket) = split_label_brackets(&raw_label);
        let left_label = if ctx.show_label { raw_left_label } else { "" };
        let right_bracket = if ctx.show_tag { raw_right_bracket } else { "" };
        let prefix_w = visible_text_len(indicator)
            + visible_text_len(&icon_slot)
            + visible_text_len(&shortcut);
        let is_submenu = Self::is_child_menu_item(item);
        let submenu_w = if is_submenu { 3 } else { 0 };
        let avail_for_content = ctx.avail_w.saturating_sub(prefix_w + submenu_w);

        let mq_char = &self.styles.marquee_char;
        let mq_gap = self.styles.marquee_gap;

        let mut content_spans: Vec<Span<'static>> = Vec::new();
        if right_bracket.is_empty() {
            let left_vis = visible_text_len(left_label);
            let text_to_parse = if is_active {
                if left_vis > avail_for_content {
                    *marquee_overflow = true;
                    get_marquee_slice(
                        left_label,
                        avail_for_content,
                        self.marquee_tracker.offset,
                        mq_char,
                        mq_gap,
                    )
                } else {
                    left_label.to_string()
                }
            } else if left_vis > avail_for_content {
                truncate_to_width(left_label, avail_for_content)
            } else {
                left_label.to_string()
            };
            let mut parsed_spans = parse_bbcode_spans(&text_to_parse, item_style);
            content_spans.append(&mut parsed_spans);
        } else {
            let left_vis = visible_text_len(left_label);
            let right_vis = visible_text_len(right_bracket);

            if left_vis + right_vis < avail_for_content {
                let spacer_len = avail_for_content.saturating_sub(left_vis + right_vis);
                let mut parsed_left = parse_bbcode_spans(left_label, item_style);
                let mut parsed_right = parse_bbcode_spans(right_bracket, item_style);
                if ctx.dir == TextDir::Rtl {
                    content_spans.append(&mut parsed_right);
                    content_spans.push(Span::styled(" ".repeat(spacer_len), item_style));
                    content_spans.append(&mut parsed_left);
                } else {
                    content_spans.append(&mut parsed_left);
                    content_spans.push(Span::styled(" ".repeat(spacer_len), item_style));
                    content_spans.append(&mut parsed_right);
                }
            } else {
                let half = avail_for_content / 2;
                let max_left = left_vis.min(half).max(1);
                let max_right = avail_for_content.saturating_sub(max_left + 1);

                let (left_str, right_str) = if is_active {
                    let l = if left_vis > max_left {
                        *marquee_overflow = true;
                        get_marquee_slice(
                            left_label,
                            max_left,
                            self.marquee_tracker.offset,
                            mq_char,
                            mq_gap,
                        )
                    } else {
                        left_label.to_string()
                    };
                    let r = if right_vis > max_right {
                        *marquee_overflow = true;
                        get_marquee_slice(
                            right_bracket,
                            max_right,
                            self.marquee_tracker.offset,
                            mq_char,
                            mq_gap,
                        )
                    } else {
                        right_bracket.to_string()
                    };
                    (l, r)
                } else {
                    (
                        truncate_to_width(left_label, max_left),
                        truncate_to_width(right_bracket, max_right),
                    )
                };

                let trunc_left_vis = visible_text_len(&left_str);
                let trunc_right_vis = visible_text_len(&right_str);
                let spacer_len = avail_for_content
                    .saturating_sub(trunc_left_vis + trunc_right_vis)
                    .max(1);

                let mut parsed_left = parse_bbcode_spans(&left_str, item_style);
                let mut parsed_right = parse_bbcode_spans(&right_str, item_style);
                if ctx.dir == TextDir::Rtl {
                    content_spans.append(&mut parsed_right);
                    content_spans.push(Span::styled(" ".repeat(spacer_len), item_style));
                    content_spans.append(&mut parsed_left);
                } else {
                    content_spans.append(&mut parsed_left);
                    content_spans.push(Span::styled(" ".repeat(spacer_len), item_style));
                    content_spans.append(&mut parsed_right);
                }
            }
        }

        let submenu_span = if is_submenu {
            let submenu_style = if is_active {
                item_style
            } else {
                self.styles.accent
            };
            let arrow = if ctx.dir == TextDir::Rtl {
                "«  "
            } else {
                "  »"
            };
            Some(Span::styled(arrow, submenu_style))
        } else {
            None
        };

        let submenu_w = submenu_span
            .as_ref()
            .map(|s| visible_text_len(&s.content))
            .unwrap_or(0);

        let mut spans: Vec<Span<'static>> = Vec::new();
        let mut indicator_opt = indicator_span;
        let mut icon_opt = icon_span;
        let mut shortcut_opt = shortcut_span;
        let mut submenu_opt = submenu_span;
        let mut content_emitted = false;

        let ordered_slots: Vec<MenuSlotKind> = if ctx.dir == TextDir::Rtl {
            ctx.slot_order.iter().rev().copied().collect()
        } else {
            ctx.slot_order.to_vec()
        };

        // Check if any fixed slot appears after the content (Label/Tag) in LTR so
        // we pad content_spans to avail_for_content and align trailing columns cleanly
        let last_content_pos = ordered_slots
            .iter()
            .rposition(|s| matches!(s, MenuSlotKind::Label | MenuSlotKind::Tag));
        let has_trailing_fixed_in_ltr = ctx.dir != TextDir::Rtl
            && last_content_pos.is_some_and(|pos| {
                ordered_slots[pos + 1..].iter().any(|s| {
                    matches!(
                        s,
                        MenuSlotKind::Indicator | MenuSlotKind::Icon | MenuSlotKind::Shortcut
                    )
                })
            });

        let uses_default_icon = item
            .icon
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .is_none();
        let mut slot_tags: Vec<(usize, Option<&'static str>)> = Vec::new();
        let record_slots = token_regions.is_some();

        if ctx.dir == TextDir::Rtl {
            if let Some(sub) = submenu_opt.take() {
                if record_slots {
                    slot_tags.push((visible_text_len(&sub.content), Some("accent")));
                }
                spans.push(sub);
            }
        }

        for slot in &ordered_slots {
            match slot {
                MenuSlotKind::Indicator => {
                    if let Some(ind) = indicator_opt.take() {
                        if record_slots {
                            let tok = if is_active { Some("indicator") } else { None };
                            slot_tags.push((visible_text_len(&ind.content), tok));
                        }
                        spans.push(ind);
                    }
                }
                MenuSlotKind::Icon => {
                    if let Some(ic) = icon_opt.take() {
                        if record_slots {
                            let tok = if uses_default_icon {
                                Some("default_icon")
                            } else {
                                None
                            };
                            slot_tags.push((visible_text_len(&ic.content), tok));
                        }
                        spans.push(ic);
                    }
                }
                MenuSlotKind::Shortcut => {
                    if let Some(sc) = shortcut_opt.take() {
                        if record_slots {
                            slot_tags.push((visible_text_len(&sc.content), Some("shortcut_key")));
                        }
                        spans.push(sc);
                    }
                }
                MenuSlotKind::Label | MenuSlotKind::Tag => {
                    if !content_emitted {
                        content_emitted = true;
                        let content_w: usize = content_spans
                            .iter()
                            .map(|s| visible_text_len(&s.content))
                            .sum();
                        if record_slots {
                            let tok = if is_active { "highlight_text" } else { "text" };
                            slot_tags.push((content_w, Some(tok)));
                        }
                        spans.append(&mut content_spans);
                        if has_trailing_fixed_in_ltr {
                            let pad = avail_for_content.saturating_sub(content_w);
                            if pad > 0 {
                                if record_slots {
                                    slot_tags.push((pad, None));
                                }
                                spans.push(Span::styled(" ".repeat(pad), item_style));
                            }
                        }
                    }
                }
            }
        }

        if ctx.dir != TextDir::Rtl {
            if let Some(sub) = submenu_opt.take() {
                if record_slots {
                    slot_tags.push((visible_text_len(&sub.content), Some("accent")));
                }
                spans.push(sub);
            }
        }

        let used_w: usize = spans.iter().map(|s| visible_text_len(&s.content)).sum();
        let eff_align = ctx.align.unwrap_or(if ctx.dir == TextDir::Rtl {
            Align::Right
        } else {
            Align::Left
        });
        let pad_start = if matches!(
            bashmenu_core::resolve_align(eff_align, ctx.dir),
            bashmenu_core::ResolvedAlign::Center
        ) && submenu_w > 0
        {
            let text_w = used_w.saturating_sub(submenu_w);
            let raw_pad = Self::compute_align_pad_left(eff_align, ctx.dir, ctx.avail_w, text_w);
            let max_pad = ctx.avail_w.saturating_sub(used_w);
            if ctx.dir == TextDir::Rtl {
                raw_pad.saturating_sub(submenu_w).min(max_pad)
            } else {
                raw_pad.min(max_pad)
            }
        } else {
            Self::compute_align_pad_left(eff_align, ctx.dir, ctx.avail_w, used_w)
        };
        if pad_start > 0 {
            spans.insert(0, Span::styled(" ".repeat(pad_start), item_style));
        }
        let pad_end = ctx.avail_w.saturating_sub(used_w + pad_start);
        if pad_end > 0 {
            spans.push(Span::styled(" ".repeat(pad_end), item_style));
        }

        buf.set_line(ctx.inner_x, row_y, &Line::from(spans), ctx.avail_w as u16);

        if let Some(regs) = token_regions {
            let row_tok = if is_active { "highlight" } else { "text" };
            regs.push((
                Rect::new(ctx.inner_x, row_y, ctx.avail_w as u16, 1),
                row_tok,
            ));
            let row_end = ctx.inner_x.saturating_add(ctx.avail_w as u16);
            let mut cur_x = ctx.inner_x.saturating_add(pad_start as u16);
            for (w, tok) in slot_tags {
                let clamped_w = (w as u16).min(row_end.saturating_sub(cur_x));
                if let Some(t) = tok {
                    if clamped_w > 0 {
                        regs.push((Rect::new(cur_x, row_y, clamped_w, 1), t));
                    }
                }
                cur_x = cur_x.saturating_add(w as u16);
            }
        }

        // Ensure unbroken highlight bar across all cells (including wide glyph continuation cells)
        if is_active {
            if let Some(bg) = item_style.bg {
                for x in ctx.inner_x..(ctx.inner_x + ctx.avail_w as u16) {
                    buf[(x, row_y)].bg = bg;
                }
            }
        }
    }

    /// Progressively dims a rendered carousel sibling's foreground colors toward
    /// the background based on its slot `distance` (`1, 2, 3, ...`) from the active item.
    fn dim_carousel_sibling_rect(&self, rect: Rect, distance: usize, buf: &mut Buffer) {
        if distance == 0 {
            return;
        }
        let factor: f32 = match distance {
            1 => 0.72,
            2 => 0.50,
            3 => 0.34,
            _ => 0.22,
        };
        let buf_area = buf.area;
        let x0 = rect.left().max(buf_area.left());
        let x1 = rect.right().min(buf_area.right());
        let y0 = rect.top().max(buf_area.top());
        let y1 = rect.bottom().min(buf_area.bottom());

        for y in y0..y1 {
            for x in x0..x1 {
                let cell = &mut buf[(x, y)];
                match self.styles.tier {
                    crate::ColorTier::Color16 | crate::ColorTier::Color8 => {
                        cell.modifier.insert(Modifier::DIM);
                    }
                    crate::ColorTier::TrueColor | crate::ColorTier::Color256 => {
                        if cell.fg == Color::Reset {
                            cell.modifier.insert(Modifier::DIM);
                            continue;
                        }
                        let (fr, fg, fb) = crate::wallpaper::color_to_rgb(cell.fg);
                        let bg_col = if cell.bg == Color::Reset {
                            self.styles.background
                        } else {
                            cell.bg
                        };
                        if bg_col == Color::Reset {
                            cell.modifier.insert(Modifier::DIM);
                            continue;
                        }
                        let (br, bg, bb) = crate::wallpaper::color_to_rgb(bg_col);
                        let mix = |f: u8, b: u8| -> u8 {
                            let v = b as f32 + (f as f32 - b as f32) * factor;
                            v.round().clamp(0.0, 255.0) as u8
                        };
                        let (r, g, b) = (mix(fr, br), mix(fg, bg), mix(fb, bb));
                        cell.fg = match self.styles.tier {
                            crate::ColorTier::TrueColor => Color::Rgb(r, g, b),
                            _ => Color::Indexed(crate::wallpaper::rgb_to_xterm256(r, g, b)),
                        };
                    }
                }
            }
        }
    }

    /// Renders a single compact item pill inside a horizontal carousel slot.
    #[allow(clippy::too_many_arguments)]
    fn render_horizontal_carousel_slot(
        &self,
        ctx: &MenuRenderContext<'_>,
        item: &MenuItem,
        shortcut_num: Option<usize>,
        is_active: bool,
        slot_x: u16,
        row_y: u16,
        slot_w: usize,
        buf: &mut Buffer,
        marquee_overflow: &mut bool,
        token_regions: Option<&mut Vec<(Rect, &'static str)>>,
    ) {
        if slot_w == 0 || item.is_divider() {
            return;
        }
        let item_style = if is_active {
            self.styles.highlight
        } else {
            self.styles.text
        };

        let icon_slot = if !ctx.show_icon {
            String::new()
        } else {
            let raw_icon = item
                .icon
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(self.styles.default_icon.as_str());
            let resolved_icon = Some(interpolate_placeholders(raw_icon, ctx.macro_ctx));
            let formatted = format_icon_slot(resolved_icon.as_deref(), self.use_nerd_fonts);
            let trimmed = formatted.trim();
            if trimmed.is_empty() {
                String::new()
            } else {
                format!("{trimmed} ")
            }
        };

        let shortcut_key = self.format_shortcut_key(shortcut_num, ctx.show_shortcut_slot);
        let shortcut = match shortcut_key {
            Some(key) => format!("{key}. "),
            None => String::new(),
        };

        let raw_label = interpolate_placeholders(&item.label, ctx.macro_ctx);
        let (raw_left_label, raw_right_bracket) = split_label_brackets(&raw_label);
        let combined_label = if ctx.show_label && ctx.show_tag && !raw_right_bracket.is_empty() {
            format!("{} {}", raw_left_label.trim(), raw_right_bracket.trim())
        } else if ctx.show_label {
            raw_left_label.trim().to_string()
        } else if ctx.show_tag {
            raw_right_bracket.trim().to_string()
        } else {
            String::new()
        };

        let is_submenu = Self::is_child_menu_item(item);
        let submenu_str = if is_submenu { " »" } else { "" };

        // Reserve 1-cell breathing room on left & right of each pill
        let inner_w = slot_w.saturating_sub(2);
        let prefix_w = visible_text_len(&icon_slot) + visible_text_len(&shortcut);
        let submenu_w = visible_text_len(submenu_str);
        let label_budget = inner_w.saturating_sub(prefix_w + submenu_w);

        let label_vis = visible_text_len(&combined_label);
        let label_text = if label_budget == 0 {
            String::new()
        } else if label_vis > label_budget {
            if is_active {
                *marquee_overflow = true;
                get_marquee_slice(
                    &combined_label,
                    label_budget,
                    self.marquee_tracker.offset,
                    &self.styles.marquee_char,
                    self.styles.marquee_gap,
                )
            } else {
                truncate_to_width(&combined_label, label_budget)
            }
        } else {
            combined_label
        };

        let uses_default_icon = item
            .icon
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .is_none();
        let record_slots = token_regions.is_some();
        let mut slot_tags: Vec<(usize, Option<&'static str>)> = Vec::new();

        let mut core_spans: Vec<Span<'static>> = Vec::new();
        let mut icon_opt = (!icon_slot.is_empty()).then_some(icon_slot);
        let mut shortcut_opt = (!shortcut.is_empty()).then_some(shortcut);
        let mut label_opt = (!label_text.is_empty()).then_some(label_text);
        let ordered_slots: Vec<MenuSlotKind> = if ctx.dir == TextDir::Rtl {
            ctx.slot_order.iter().rev().copied().collect()
        } else {
            ctx.slot_order.to_vec()
        };
        for slot in &ordered_slots {
            match slot {
                MenuSlotKind::Icon => {
                    if let Some(ic) = icon_opt.take() {
                        if record_slots {
                            let tok = if uses_default_icon {
                                Some("default_icon")
                            } else {
                                None
                            };
                            slot_tags.push((visible_text_len(&ic), tok));
                        }
                        core_spans.push(Span::styled(ic, item_style));
                    }
                }
                MenuSlotKind::Shortcut => {
                    if let Some(sc) = shortcut_opt.take() {
                        if record_slots {
                            slot_tags.push((visible_text_len(&sc), Some("shortcut_key")));
                        }
                        let sc_style = if is_active {
                            self.styles.highlight.add_modifier(Modifier::BOLD)
                        } else {
                            self.styles.shortcut_key
                        };
                        core_spans.push(Span::styled(sc, sc_style));
                    }
                }
                MenuSlotKind::Label | MenuSlotKind::Tag => {
                    if let Some(lbl) = label_opt.take() {
                        let parsed = parse_bbcode_spans(&lbl, item_style);
                        if record_slots {
                            let w: usize =
                                parsed.iter().map(|s| visible_text_len(&s.content)).sum();
                            let tok = if is_active { "highlight_text" } else { "text" };
                            slot_tags.push((w, Some(tok)));
                        }
                        core_spans.extend(parsed);
                    }
                }
                MenuSlotKind::Indicator => {}
            }
        }
        if !submenu_str.is_empty() {
            let sub_style = if is_active {
                item_style
            } else {
                self.styles.accent
            };
            if record_slots {
                slot_tags.push((visible_text_len(submenu_str), Some("accent")));
            }
            core_spans.push(Span::styled(submenu_str, sub_style));
        }

        let used_w: usize = core_spans
            .iter()
            .map(|s| visible_text_len(&s.content))
            .sum();
        let total_pad = slot_w.saturating_sub(used_w);
        let left_pad = total_pad / 2;
        let right_pad = total_pad.saturating_sub(left_pad);

        let mut spans: Vec<Span<'static>> = Vec::with_capacity(core_spans.len() + 2);
        if left_pad > 0 {
            spans.push(Span::styled(" ".repeat(left_pad), item_style));
        }
        spans.append(&mut core_spans);
        if right_pad > 0 {
            spans.push(Span::styled(" ".repeat(right_pad), item_style));
        }

        buf.set_line(slot_x, row_y, &Line::from(spans), slot_w as u16);

        if let Some(regs) = token_regions {
            let slot_tok = if is_active { "highlight" } else { "text" };
            regs.push((Rect::new(slot_x, row_y, slot_w as u16, 1), slot_tok));
            let slot_end = slot_x.saturating_add(slot_w as u16);
            let mut cur_x = slot_x.saturating_add(left_pad as u16);
            for (w, tok) in slot_tags {
                let clamped_w = (w as u16).min(slot_end.saturating_sub(cur_x));
                if let Some(t) = tok {
                    if clamped_w > 0 {
                        regs.push((Rect::new(cur_x, row_y, clamped_w, 1), t));
                    }
                }
                cur_x = cur_x.saturating_add(w as u16);
            }
        }

        if is_active {
            if let Some(bg) = item_style.bg {
                for x in slot_x..(slot_x + slot_w as u16) {
                    buf[(x, row_y)].bg = bg;
                }
            }
        }
    }

    /// Renders the decoupled `<tbody id="active_tag">` readout band for the
    /// currently selected item's `[...]` tag (with outer brackets stripped).
    fn render_active_tag_band(
        &self,
        ctx: &MenuRenderContext<'_>,
        item: Option<&MenuItem>,
        row_y: u16,
        buf: &mut Buffer,
        marquee_overflow: &mut bool,
    ) {
        if ctx.avail_w == 0 {
            return;
        }
        let Some(it) = item.filter(|it| !it.is_divider()) else {
            return;
        };
        let raw_label = interpolate_placeholders(&it.label, ctx.macro_ctx);
        let (_, raw_right_bracket) = split_label_brackets(&raw_label);
        let tag_text = Self::strip_outer_brackets(raw_right_bracket);
        if tag_text.is_empty() {
            return;
        }

        let (tok, align) = self.layout.active_tag_style_meta();
        let tag_style = resolve_layout_token(&self.styles, tok);
        let tag_vis = visible_text_len(tag_text);
        let rendered_text = if tag_vis > ctx.avail_w {
            *marquee_overflow = true;
            get_marquee_slice(
                tag_text,
                ctx.avail_w,
                self.marquee_tracker.offset,
                &self.styles.marquee_char,
                self.styles.marquee_gap,
            )
        } else {
            tag_text.to_string()
        };

        let mut parsed = parse_bbcode_spans(&rendered_text, tag_style);
        let used_w: usize = parsed.iter().map(|s| visible_text_len(&s.content)).sum();
        let rem = ctx.avail_w.saturating_sub(used_w);
        let pad_left = match align {
            Align::Center => rem / 2,
            Align::Right => rem,
            Align::Left => 0,
            Align::End => {
                if ctx.dir == TextDir::Rtl {
                    0
                } else {
                    rem
                }
            }
            Align::Start => {
                if ctx.dir == TextDir::Rtl {
                    rem
                } else {
                    0
                }
            }
        };

        let mut spans: Vec<Span<'static>> = Vec::with_capacity(parsed.len() + 1);
        if pad_left > 0 {
            spans.push(Span::styled(" ".repeat(pad_left), tag_style));
        }
        spans.append(&mut parsed);
        buf.set_line(ctx.inner_x, row_y, &Line::from(spans), ctx.avail_w as u16);
    }

    /// Returns whether the help gutter has hidden items due to width/height constraints.
    pub fn has_hidden_help_text(&self, area: Rect) -> bool {
        if !self.layout.has_help_gutter() {
            return false;
        }
        let win = self.solved_window_rect(area);
        let w = win.width as usize;
        let max_gutter_rows = self.gutter_max_rows();
        let mut status_tokens: Vec<&str> = if self.status_gutter.is_empty() {
            Vec::new()
        } else {
            self.status_gutter
                .split('|')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .collect()
        };
        if let Some(ref badge) = self.clock_badge {
            status_tokens.push(badge.as_str());
        }
        if let Some(ref badge) = self.sync_badge {
            status_tokens.push(badge.as_str());
        }
        let split_bottom = self.layout.has_status_gutter()
            && self.layout.gutter_mode() != GutterLayoutMode::TopStatusBottomHelp;
        let (left_gutter_w, _, _) = if split_bottom {
            calculate_gutter_dimensions(w, &status_tokens)
        } else {
            let full_w = w.saturating_sub(6);
            (full_w, full_w, w.saturating_sub(1))
        };
        let help_tokens = self.get_help_tokens();
        let help_token_refs: Vec<&str> = help_tokens.iter().map(|s| s.as_str()).collect();
        has_hidden_gutter_text(&help_token_refs, left_gutter_w, max_gutter_rows)
    }

    /// Checks if screen coordinates (col, row) fall inside the help gutter.
    pub fn is_over_help_gutter(&self, col: u16, row: u16, area: Rect) -> bool {
        if !self.layout.has_help_gutter() {
            return false;
        }
        if let Some(rect) = self.hit_map.help_gutter_rect() {
            return col >= rect.x
                && col < rect.x.saturating_add(rect.width)
                && row >= rect.y
                && row < rect.y.saturating_add(rect.height);
        }
        let win = self.solved_window_rect(area);
        let w = win.width as usize;
        let max_gutter_rows = self.gutter_max_rows();
        let mut status_tokens: Vec<&str> = if self.status_gutter.is_empty() {
            Vec::new()
        } else {
            self.status_gutter
                .split('|')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .collect()
        };
        if let Some(ref badge) = self.clock_badge {
            status_tokens.push(badge.as_str());
        }
        if let Some(ref badge) = self.sync_badge {
            status_tokens.push(badge.as_str());
        }
        let (left_gutter_w, right_gutter_w, sep_x) = calculate_gutter_dimensions(w, &status_tokens);
        let help_tokens = self.get_help_tokens();
        let help_token_refs: Vec<&str> = help_tokens.iter().map(|s| s.as_str()).collect();
        let normal_lines =
            wrap_spread_help_gutter(&help_token_refs, left_gutter_w, max_gutter_rows);
        let status_lines = wrap_gutter_tokens(&status_tokens, right_gutter_w, max_gutter_rows);
        let normal_rows = (normal_lines.len().max(status_lines.len())).clamp(1, max_gutter_rows);
        let (help_rows, _) =
            self.calculate_help_layout(win, left_gutter_w, normal_rows, &help_token_refs);
        let bot_y = win.y + win.height.saturating_sub(1);
        let help_border_y = bot_y.saturating_sub(help_rows as u16 + 1);

        row > help_border_y && row < bot_y && col > win.x && col < win.x + sep_x as u16
    }

    /// Handles mouse movement over the view area, updating hover state for tooltip expansion.
    /// Returns true if the visual state changed (e.g. collapsed) and needs redrawing.
    pub fn handle_mouse_move(&mut self, col: u16, row: u16, area: Rect) -> bool {
        let in_gutter = self.is_over_help_gutter(col, row, area);
        let has_hidden = self.has_hidden_help_text(area) && area.height >= 7;
        if !has_hidden && self.gutter_hover.is_expanded() {
            self.gutter_hover.reset();
            return true;
        }
        self.gutter_hover
            .handle_mouse_move(col, row, in_gutter && has_hidden)
    }

    /// Polls whether stationary mouse hover has reached the 4-second tooltip threshold.
    /// Returns true if newly expanded, requiring a redraw.
    pub fn check_hover_timeout(&mut self, area: Rect) -> bool {
        let has_hidden = self.has_hidden_help_text(area) && area.height >= 7;
        self.gutter_hover.check_hover_timeout(has_hidden)
    }

    /// Resets gutter hover tooltip expansion on user interaction (key press, click, scroll).
    pub fn handle_interaction(&mut self) -> bool {
        self.gutter_hover.handle_interaction()
    }

    /// Toggles the expanded help gutter overlay if hidden help items exist.
    pub fn toggle_help_gutter(&mut self, area: Rect) -> bool {
        let has_hidden = self.has_hidden_help_text(area) && area.height >= 7;
        if has_hidden {
            self.gutter_hover.toggle_expanded()
        } else if self.gutter_hover.is_expanded() {
            self.gutter_hover.reset();
            true
        } else {
            false
        }
    }
}

/// Calculates balanced gutter dimensions `(left_w, right_w, sep_x)`
/// given the full window width `w` and active status tokens.
///
/// Status gutter takes precedence over the help gutter to ensure that all
/// status tokens (user, battery, host, date/time) remain visible.
fn calculate_gutter_dimensions(w: usize, status_tokens: &[&str]) -> (usize, usize, usize) {
    let avail_both = (w.saturating_sub(11)).max(4);
    if status_tokens.is_empty() {
        let left_gutter_w = avail_both;
        let right_gutter_w = 0;
        let sep_x = (left_gutter_w + 5).min(w.saturating_sub(2));
        (left_gutter_w, right_gutter_w, sep_x)
    } else {
        let token_lens: Vec<usize> = status_tokens.iter().map(|s| visible_text_len(s)).collect();
        let total_tok_w: usize = token_lens.iter().sum();
        let sep_count = status_tokens.len().saturating_sub(1);
        let single_line_w = total_tok_w + sep_count * 3;

        // Calculate minimum width required to wrap tokens across 2 lines without dropping any
        let two_line_w = if status_tokens.len() > 1 {
            let mut best_split_w = usize::MAX;
            for split in 1..status_tokens.len() {
                let l1_w: usize = token_lens[..split].iter().sum::<usize>() + (split - 1) * 3;
                let l2_w: usize = token_lens[split..].iter().sum::<usize>()
                    + (status_tokens.len() - split - 1) * 3;
                let max_l = l1_w.max(l2_w);
                if max_l < best_split_w {
                    best_split_w = max_l;
                }
            }
            best_split_w
        } else {
            single_line_w
        };

        // Status gutter takes precedence: allocate enough space to comfortably display
        // all status tokens (either 2 lines or single line), while preserving a minimal
        // help gutter (e.g. at least 24 cols if available).
        let min_help_w = 24.min(avail_both / 3);
        let max_status_w = avail_both.saturating_sub(min_help_w);

        // Target status width: preferred 2-line width with padding (+2), bounded by max_status_w
        let status_needed = (two_line_w + 2).max(20);
        let right_gutter_w = if single_line_w <= avail_both / 2 {
            single_line_w.max(20).min(max_status_w)
        } else {
            status_needed.min(max_status_w)
        };

        let left_gutter_w = avail_both.saturating_sub(right_gutter_w);
        let sep_x = (left_gutter_w + 5).min(w.saturating_sub(2));
        (left_gutter_w, right_gutter_w, sep_x)
    }
}

/// Helper to wrap gutter tokens into at most `max_lines` within `max_w`
fn wrap_gutter_tokens(tokens: &[&str], max_w: usize, max_lines: usize) -> Vec<String> {
    if tokens.is_empty() || max_w == 0 {
        return Vec::new();
    }
    let cleaned: Vec<&str> = tokens
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    if cleaned.is_empty() {
        return Vec::new();
    }

    if max_lines == 2 && cleaned.len() > 1 {
        // Find best split minimizing max visible width of the two lines
        let mut best_split = 1;
        let mut best_w = usize::MAX;
        for split in 1..cleaned.len() {
            let l1 = cleaned[..split].join(" | ");
            let l2 = cleaned[split..].join(" | ");
            let max_len = visible_text_len(&l1).max(visible_text_len(&l2));
            if max_len < best_w {
                best_w = max_len;
                best_split = split;
            }
        }
        let l1 = cleaned[..best_split].join(" | ");
        let l2 = cleaned[best_split..].join(" | ");
        if visible_text_len(&l1) <= max_w && visible_text_len(&l2) <= max_w {
            return vec![l1, l2];
        }
    }

    let mut lines = Vec::new();
    let mut current_line = String::new();

    for token in &cleaned {
        if current_line.is_empty() {
            current_line.push_str(token);
        } else {
            let candidate_len = visible_text_len(&current_line) + 3 + visible_text_len(token);
            let remaining_lines = max_lines.saturating_sub(lines.len() + 1);

            // If on the last line, pack all remaining tokens without dropping any
            if remaining_lines == 0 || candidate_len <= max_w {
                current_line.push_str(" | ");
                current_line.push_str(token);
            } else {
                lines.push(std::mem::take(&mut current_line));
                current_line.push_str(token);
            }
        }
    }
    if !current_line.is_empty() && lines.len() < max_lines {
        lines.push(current_line);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::ActiveTagPosition;

    #[test]
    fn test_reload_menu_preserves_navigation_and_selection() {
        let sub_items = vec![
            MenuItem {
                label: "Sub Item 1".to_string(),
                r#type: MenuItemType::Command,
                ..Default::default()
            },
            MenuItem {
                label: "Sub Item 2".to_string(),
                r#type: MenuItemType::Command,
                ..Default::default()
            },
        ];
        let schema = MenuSchema {
            title: "Main Menu".to_string(),
            icon: None,
            items: vec![
                MenuItem {
                    label: "Top Item".to_string(),
                    r#type: MenuItemType::Command,
                    ..Default::default()
                },
                MenuItem {
                    label: "Tools".to_string(),
                    r#type: MenuItemType::Submenu,
                    submenu: Some(bashmenu_core::Submenu {
                        title: "Tools Submenu".to_string(),
                        items: sub_items.clone(),
                    }),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let mut view = MenuView::new(
            schema.clone(),
            ResolvedThemeStyles::default(),
            false,
            String::new(),
        );
        // Move down to "Tools" and enter submenu
        view.handle_key(KeyCode::Down);
        view.handle_key(KeyCode::Enter);
        assert_eq!(view.active_title_chain(), vec!["Tools", "Sub Item 1"]);

        // Move down to "Sub Item 2"
        view.handle_key(KeyCode::Down);
        assert_eq!(view.selected_path(), vec![1, 1]);

        // Reload with an updated schema
        let mut updated_schema = schema;
        updated_schema.items[1]
            .submenu
            .as_mut()
            .unwrap()
            .items
            .push(MenuItem {
                label: "Sub Item 3".to_string(),
                r#type: MenuItemType::Command,
                ..Default::default()
            });
        view.reload_menu(updated_schema);

        // Navigation stack and selection index are preserved
        assert_eq!(view.active_title_chain(), vec!["Tools", "Sub Item 2"]);
        assert_eq!(view.selected_path(), vec![1, 1]);
        assert_eq!(view.selected_item().unwrap().label, "Sub Item 2");
    }

    #[test]
    fn test_update_status_gutter_dedup_and_marquee_overflow_detection() {
        let schema = MenuSchema {
            title: "Main".to_string(),
            icon: None,
            items: vec![
                MenuItem {
                    label: "Short".to_string(),
                    r#type: MenuItemType::Command,
                    ..Default::default()
                },
                MenuItem {
                    label: "A very long selected menu item label that overflows narrow viewports"
                        .to_string(),
                    r#type: MenuItemType::Command,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let mut view = MenuView::new(schema, ResolvedThemeStyles::default(), true, String::new());

        // Status gutter deduplication
        assert!(view.update_status_gutter("12:00".to_string()));
        assert!(!view.update_status_gutter("12:00".to_string()));
        assert!(view.update_status_gutter("12:01".to_string()));

        // Short selected label fits in 40x12 -> no active marquee
        let area = Rect::new(0, 0, 40, 12);
        let mut buf = Buffer::empty(area);
        view.render(area, &mut buf);
        assert!(!view.has_active_marquee());

        // Move to overflowing label -> active marquee becomes true
        view.handle_key(KeyCode::Down);
        view.render(area, &mut buf);
        assert!(view.has_active_marquee());
    }

    #[test]
    fn test_menu_title_renders_bbcode_formatting_and_strips_raw_tags() {
        let schema = MenuSchema {
            title: "[b][color=cyan]Options & Settings[/color][/b]".to_string(),
            icon: None,
            items: vec![MenuItem {
                label: "Item 1".to_string(),
                r#type: MenuItemType::Command,
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut view = MenuView::new(schema, ResolvedThemeStyles::default(), true, String::new());
        let area = Rect::new(0, 0, 60, 12);
        let mut buf = Buffer::empty(area);
        view.render(area, &mut buf);

        let top_row: String = (0..area.width).map(|x| buf[(x, 0)].symbol()).collect();
        assert!(
            top_row.contains("Options & Settings"),
            "Expected clean title text, got: {top_row:?}"
        );
        assert!(
            !top_row.contains("[b]") && !top_row.contains("[/b]") && !top_row.contains("[color="),
            "Raw BBCode tags must not appear in menu title bar: {top_row:?}"
        );
        let byte_idx = top_row.find("Options & Settings").unwrap();
        let col = top_row[..byte_idx].chars().count() as u16;
        assert_eq!(buf[(col, 0)].fg, Color::Cyan);
        assert!(buf[(col, 0)].modifier.contains(Modifier::BOLD));

        // Narrow viewport marquee also strips raw BBCode tags
        let narrow = Rect::new(0, 0, 22, 10);
        let mut narrow_buf = Buffer::empty(narrow);
        view.render(narrow, &mut narrow_buf);
        let narrow_top: String = (0..narrow.width)
            .map(|x| narrow_buf[(x, 0)].symbol())
            .collect();
        assert!(
            !narrow_top.contains("[b]") && !narrow_top.contains("[color="),
            "Narrow marquee title must not leak raw BBCode tags: {narrow_top:?}"
        );
    }

    #[test]
    fn test_notebook_shortcuts_ins_del_alt_and_bare_hotkeys_no_conflict() {
        // Build a notebook submenu with 24 notes so hotkeys include `d` (13th), `m` (22nd), `n` (23rd)
        let mut note_items = Vec::new();
        for i in 1..=24 {
            note_items.push(MenuItem {
                label: format!("Note {i:02}"),
                r#type: MenuItemType::NotebookNote,
                file: Some("/tmp/notes.yml".to_string()),
                ..Default::default()
            });
        }
        let schema = MenuSchema {
            title: "Main".to_string(),
            icon: None,
            items: vec![MenuItem {
                label: "Notes".to_string(),
                r#type: MenuItemType::Notebook,
                file: Some("/tmp/notes.yml".to_string()),
                submenu: Some(bashmenu_core::Submenu {
                    title: "Notes".to_string(),
                    items: note_items,
                }),
                ..Default::default()
            }],
            ..Default::default()
        };

        let mut view = MenuView::new(schema, ResolvedThemeStyles::default(), true, String::new());
        // Enter the Notes notebook submenu
        view.push_notebook(
            "Notes".to_string(),
            view.current_level().items[0]
                .submenu
                .as_ref()
                .unwrap()
                .items
                .clone(),
            "/tmp/notes.yml".to_string(),
        );
        assert!(view.is_current_notebook());

        // Help gutter displays [INS], [ALT+M], [DEL]
        let tokens = view.get_help_tokens();
        assert!(tokens.iter().any(|t| t.starts_with("[INS]:")));
        assert!(tokens.iter().any(|t| t.starts_with("[ALT+M]:")));
        assert!(tokens.iter().any(|t| t.starts_with("[DEL]:")));

        // Insert & Alt+N => NewNote
        assert_eq!(
            view.handle_key_with_modifiers(KeyCode::Insert, KeyModifiers::NONE),
            MenuAction::NewNote("/tmp/notes.yml".to_string())
        );
        assert_eq!(
            view.handle_key_with_modifiers(KeyCode::Char('n'), KeyModifiers::ALT),
            MenuAction::NewNote("/tmp/notes.yml".to_string())
        );
        // Alt+F => NewNotebookFolder (subfolder inside notebook)
        assert_eq!(
            view.handle_key_with_modifiers(KeyCode::Char('f'), KeyModifiers::ALT),
            MenuAction::NewNotebookFolder("/tmp/notes.yml".to_string())
        );

        // Alt+M => RenameNote
        assert_eq!(
            view.handle_key_with_modifiers(KeyCode::Char('m'), KeyModifiers::ALT),
            MenuAction::RenameNote("Note 01".to_string())
        );

        // Delete & Alt+D => DeleteNote
        assert_eq!(
            view.handle_key_with_modifiers(KeyCode::Delete, KeyModifiers::NONE),
            MenuAction::DeleteNote("Note 01".to_string())
        );
        assert_eq!(
            view.handle_key_with_modifiers(KeyCode::Char('d'), KeyModifiers::ALT),
            MenuAction::DeleteNote("Note 01".to_string())
        );

        // Bare `d`, `m`, `n` must open the corresponding note hotkey rather than delete/rename/create
        assert!(matches!(
            view.handle_key_with_modifiers(KeyCode::Char('d'), KeyModifiers::NONE),
            MenuAction::ViewNote { note_title, .. } if note_title == "Note 13"
        ));
        assert!(matches!(
            view.handle_key_with_modifiers(KeyCode::Char('m'), KeyModifiers::NONE),
            MenuAction::ViewNote { note_title, .. } if note_title == "Note 22"
        ));
        assert!(matches!(
            view.handle_key_with_modifiers(KeyCode::Char('n'), KeyModifiers::NONE),
            MenuAction::ViewNote { note_title, .. } if note_title == "Note 23"
        ));
    }

    #[test]
    fn test_notebooks_root_and_subfolder_crud_shortcuts() {
        let schema = MenuSchema {
            title: "Main".to_string(),
            items: vec![MenuItem {
                label: "Notes".to_string(),
                r#type: MenuItemType::Notebook,
                file: Some("/tmp/notebooks".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut view = MenuView::new(schema, ResolvedThemeStyles::default(), true, String::new());
        let root_items = vec![
            MenuItem::divider(),
            MenuItem {
                label: "Work".to_string(),
                r#type: MenuItemType::Notebook,
                file: Some("/tmp/notebooks/Work".to_string()),
                action: Some("/tmp/notebooks/Work".to_string()),
                ..Default::default()
            },
        ];
        view.push_notebooks_root(
            "Notes".to_string(),
            root_items,
            "/tmp/notebooks".to_string(),
        );
        assert!(view.is_current_notebook());
        assert!(view.is_current_notebooks_root());

        // Root view: Insert / Alt+N create notebook folder, Alt+F does nothing, Alt+M & Del target folder
        assert_eq!(
            view.handle_key_with_modifiers(KeyCode::Insert, KeyModifiers::NONE),
            MenuAction::NewNotebookFolder("/tmp/notebooks".to_string())
        );
        assert_eq!(
            view.handle_key_with_modifiers(KeyCode::Char('n'), KeyModifiers::ALT),
            MenuAction::NewNotebookFolder("/tmp/notebooks".to_string())
        );
        assert_eq!(
            view.handle_key_with_modifiers(KeyCode::Char('f'), KeyModifiers::ALT),
            MenuAction::None
        );
        assert_eq!(
            view.handle_key_with_modifiers(KeyCode::Char('m'), KeyModifiers::ALT),
            MenuAction::RenameNotebookFolder {
                folder_path: "/tmp/notebooks/Work".to_string(),
                current_title: "Work".to_string(),
            }
        );
        assert_eq!(
            view.handle_key_with_modifiers(KeyCode::Delete, KeyModifiers::NONE),
            MenuAction::DeleteNotebookFolder {
                folder_path: "/tmp/notebooks/Work".to_string(),
                title: "Work".to_string(),
            }
        );

        // Inside notebook with subfolder pinned above note: Alt+M & Del target the selected subfolder
        let nb_items = vec![
            MenuItem::divider(),
            MenuItem {
                label: "Sub".to_string(),
                r#type: MenuItemType::Notebook,
                file: Some("/tmp/notebooks/Work/Sub".to_string()),
                action: Some("/tmp/notebooks/Work/Sub".to_string()),
                ..Default::default()
            },
            MenuItem {
                label: "Note A".to_string(),
                r#type: MenuItemType::NotebookNote,
                file: Some("/tmp/notebooks/Work".to_string()),
                action: Some("Note A".to_string()),
                ..Default::default()
            },
        ];
        view.push_notebook(
            "Work".to_string(),
            nb_items,
            "/tmp/notebooks/Work".to_string(),
        );
        assert!(!view.is_current_notebooks_root());
        assert_eq!(
            view.handle_key_with_modifiers(KeyCode::Char('m'), KeyModifiers::ALT),
            MenuAction::RenameNotebookFolder {
                folder_path: "/tmp/notebooks/Work/Sub".to_string(),
                current_title: "Sub".to_string(),
            }
        );
        assert_eq!(
            view.handle_key_with_modifiers(KeyCode::Delete, KeyModifiers::NONE),
            MenuAction::DeleteNotebookFolder {
                folder_path: "/tmp/notebooks/Work/Sub".to_string(),
                title: "Sub".to_string(),
            }
        );
    }

    #[test]
    fn test_rtl_plugin_rows_and_shortcut_spacing() {
        let schema = MenuSchema {
            title: "Main".to_string(),
            icon: None,
            items: vec![MenuItem {
                label: "Applications".to_string(),
                r#type: MenuItemType::Command,
                action: Some("echo hi".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        };

        let rtl_html = include_str!("../../../defaults/layouts/menu-rtl.html");
        let rtl_layout =
            crate::layout::parse_layout_template("menu-rtl", rtl_html).expect("valid menu-rtl");

        let mut view = MenuView::new(schema, ResolvedThemeStyles::default(), true, String::new());
        view.set_layout(rtl_layout);
        view.set_plugin_rows(vec![PluginDisplayRow {
            text: "OTD: 1969".to_string(),
            is_divider: false,
        }]);

        let area = Rect::new(0, 0, 60, 14);
        let mut buf = Buffer::empty(area);
        view.render(area, &mut buf);

        let mut item_line = None;
        let mut plugin_line = None;
        for y in 0..area.height {
            let row: String = (0..area.width)
                .map(|x| buf[(x, y)].symbol().to_string())
                .collect();
            if row.contains("Applications") {
                item_line = Some(row.clone());
            }
            if row.contains("OTD: 1969") {
                plugin_line = Some(row);
            }
        }
        let item_row = item_line.expect("menu item row must be rendered");
        assert!(
            item_row.contains("Applications 1."),
            "Expected at least a single space margin between menu text and shortcut in RTL, got: {:?}",
            item_row
        );

        let line = plugin_line.expect("plugin row must be rendered");
        let otd_pos = line.find("OTD: 1969").unwrap();
        assert!(
            otd_pos > (area.width as usize) / 2,
            "Expected RTL plugin row to be right-aligned, got: {:?}",
            line
        );
    }

    #[test]
    fn test_carousel_presets_parse_and_validate() {
        let v_html = include_str!("../../../defaults/layouts/menu-carousel-v-centered.html");
        let v_tpl = crate::layout::validate_menu_layout_html("menu-carousel-v-centered", v_html)
            .expect("menu-carousel-v-centered.html must validate");
        assert_eq!(v_tpl.menu_scroll_mode(), ScrollMode::VerticalCarousel);
        assert!(v_tpl.menu_wrap());
        assert_eq!(v_tpl.menu_visible_siblings(), Some(4));
        assert_eq!(v_tpl.active_tag_position(), ActiveTagPosition::BelowMenu);
        assert!(!v_tpl.has_menu_slot("tag"));

        let h_html = include_str!("../../../defaults/layouts/menu-carousel-h-centered.html");
        let h_tpl = crate::layout::validate_menu_layout_html("menu-carousel-h-centered", h_html)
            .expect("menu-carousel-h-centered.html must validate");
        assert_eq!(h_tpl.menu_scroll_mode(), ScrollMode::HorizontalCarousel);
        assert!(h_tpl.menu_wrap());
        assert!(h_tpl.menu_item_width() >= 6);
        assert_eq!(h_tpl.menu_visible_siblings(), Some(2));
        assert_eq!(h_tpl.active_tag_position(), ActiveTagPosition::BelowMenu);
        assert!(!h_tpl.has_menu_slot("tag"));
    }

    #[test]
    fn test_carousel_wrap_navigation_and_horizontal_keys() {
        let schema = MenuSchema {
            title: "Carousel".to_string(),
            items: vec![
                MenuItem {
                    label: "Alpha [First]".to_string(),
                    r#type: MenuItemType::Command,
                    action: Some("echo alpha".to_string()),
                    ..Default::default()
                },
                MenuItem {
                    label: "---".to_string(),
                    r#type: MenuItemType::Divider,
                    ..Default::default()
                },
                MenuItem {
                    label: "Beta [Second]".to_string(),
                    r#type: MenuItemType::Command,
                    action: Some("echo beta".to_string()),
                    ..Default::default()
                },
                MenuItem {
                    label: "Gamma [Third]".to_string(),
                    r#type: MenuItemType::Command,
                    action: Some("echo gamma".to_string()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let h_html = include_str!("../../../defaults/layouts/menu-carousel-h-centered.html");
        let h_tpl =
            crate::layout::validate_menu_layout_html("menu-carousel-h-centered", h_html).unwrap();

        let mut view = MenuView::new(schema, ResolvedThemeStyles::default(), false, String::new())
            .with_layout(h_tpl);

        assert_eq!(view.selected_item().unwrap().label, "Alpha [First]");
        // Left wraps from first item to last item
        view.handle_key(KeyCode::Left);
        assert_eq!(view.selected_item().unwrap().label, "Gamma [Third]");
        // Right wraps from last item back to first item
        view.handle_key(KeyCode::Right);
        assert_eq!(view.selected_item().unwrap().label, "Alpha [First]");
        // Right skips divider to Beta
        view.handle_key(KeyCode::Right);
        assert_eq!(view.selected_item().unwrap().label, "Beta [Second]");
    }

    #[test]
    fn test_vertical_carousel_visible_siblings_and_active_tag_above_and_below() {
        let schema = MenuSchema {
            title: "VCarousel".to_string(),
            items: vec![
                MenuItem {
                    label: "One [Tag One]".to_string(),
                    r#type: MenuItemType::Command,
                    action: Some("echo 1".to_string()),
                    ..Default::default()
                },
                MenuItem {
                    label: "Two [Tag Two]".to_string(),
                    r#type: MenuItemType::Command,
                    action: Some("echo 2".to_string()),
                    ..Default::default()
                },
                MenuItem {
                    label: "Three [Tag Three]".to_string(),
                    r#type: MenuItemType::Command,
                    action: Some("echo 3".to_string()),
                    ..Default::default()
                },
                MenuItem {
                    label: "Four [Tag Four]".to_string(),
                    r#type: MenuItemType::Command,
                    action: Some("echo 4".to_string()),
                    ..Default::default()
                },
                MenuItem {
                    label: "Five [Tag Five]".to_string(),
                    r#type: MenuItemType::Command,
                    action: Some("echo 5".to_string()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        // visible-siblings="1" => tight 3-element carousel, active_tag ABOVE menu
        let html_above = r#"<!DOCTYPE html><html><body border="single" padding="0 1 0 1">
          <table>
            <tbody id="active_tag" height="1"><tr><td data-slot="active_tag" align="center" token="accent"></td></tr></tbody>
            <tbody id="menu" flex="1" scroll="vertical-carousel" wrap="true" visible-siblings="1">
              <tr data-for="item" data-when="item"><td data-slot="label" flex="1"></td></tr>
            </tbody>
          </table>
        </body></html>"#;
        let tpl = crate::layout::validate_menu_layout_html("v-tight", html_above).unwrap();
        assert_eq!(tpl.active_tag_position(), ActiveTagPosition::AboveMenu);
        assert_eq!(tpl.menu_visible_siblings(), Some(1));

        let mut view = MenuView::new(schema, ResolvedThemeStyles::default(), false, String::new())
            .with_layout(tpl);
        // Select "Three [Tag Three]" (index 2)
        view.move_down();
        view.move_down();

        let area = Rect::new(0, 0, 50, 12);
        let mut buf = Buffer::empty(area);
        view.render(area, &mut buf);

        let rows: Vec<String> = (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect()
            })
            .collect();
        let full = rows.join("\n");

        // Tight 3-element carousel: Two (above), Three (center), Four (below); One & Five hidden
        assert!(full.contains("Two"), "expected upper sibling Two:\n{full}");
        assert!(
            full.contains("Three"),
            "expected centered item Three:\n{full}"
        );
        assert!(
            full.contains("Four"),
            "expected lower sibling Four:\n{full}"
        );
        assert!(
            !full.contains("One"),
            "expected One hidden with visible-siblings=1:\n{full}"
        );
        assert!(
            !full.contains("Five"),
            "expected Five hidden with visible-siblings=1:\n{full}"
        );

        // Decoupled active_tag appears ABOVE menu with outer brackets stripped
        let tag_row_idx = rows
            .iter()
            .position(|r| r.contains("Tag Three"))
            .expect("stripped active_tag 'Tag Three' must be rendered");
        let two_row_idx = rows.iter().position(|r| r.contains("Two")).unwrap();
        assert!(
            tag_row_idx < two_row_idx,
            "active_tag should render above menu items"
        );
        assert!(
            !rows[tag_row_idx].contains("[Tag Three]"),
            "outer brackets must be stripped in active_tag row: {:?}",
            rows[tag_row_idx]
        );
    }

    #[test]
    fn test_horizontal_carousel_render_dividers_and_click_to_center_then_activate() {
        let schema = MenuSchema {
            title: "HCarousel".to_string(),
            items: vec![
                MenuItem {
                    label: "Alpha [First Info]".to_string(),
                    r#type: MenuItemType::Command,
                    action: Some("echo alpha".to_string()),
                    ..Default::default()
                },
                MenuItem {
                    label: "---".to_string(),
                    r#type: MenuItemType::Divider,
                    ..Default::default()
                },
                MenuItem {
                    label: "Beta [Second Info]".to_string(),
                    r#type: MenuItemType::Command,
                    action: Some("echo beta".to_string()),
                    ..Default::default()
                },
                MenuItem {
                    label: "Gamma [Third Info]".to_string(),
                    r#type: MenuItemType::Command,
                    action: Some("echo gamma".to_string()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let h_html = include_str!("../../../defaults/layouts/menu-carousel-h-centered.html");
        let h_tpl =
            crate::layout::validate_menu_layout_html("menu-carousel-h-centered", h_html).unwrap();

        let mut view = MenuView::new(schema, ResolvedThemeStyles::default(), false, String::new())
            .with_layout(h_tpl);
        // Select Beta (index 2); Alpha is to the left across a divider, Gamma is to the right
        view.move_down();

        let area = Rect::new(0, 0, 120, 24);
        let mut buf = Buffer::empty(area);
        view.render(area, &mut buf);

        let rows: Vec<String> = (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect()
            })
            .collect();

        // Find the horizontal carousel row containing Beta
        let carousel_y = rows
            .iter()
            .position(|r| r.contains("Beta"))
            .expect("Beta must be rendered");
        let carousel_row = &rows[carousel_y];
        assert!(
            carousel_row.contains("Alpha") && carousel_row.contains("Gamma"),
            "Expected Alpha, Beta, Gamma on the same horizontal row, got: {carousel_row:?}"
        );
        assert!(
            carousel_row.contains('┃'),
            "Expected slim non-selectable divider separator '┃' between Alpha and Beta, got: {carousel_row:?}"
        );
        assert!(
            carousel_row.contains('│'),
            "Expected normal separator '│' between Beta and Gamma, got: {carousel_row:?}"
        );

        // Decoupled active_tag below carousel with stripped brackets
        let tag_y = rows
            .iter()
            .position(|r| r.contains("Second Info"))
            .expect("active_tag 'Second Info' must render below carousel");
        assert!(tag_y > carousel_y);
        assert!(!rows[tag_y].contains("[Second Info]"));

        // Click on right sibling Gamma -> should center Gamma (MenuAction::None), NOT execute yet
        let gamma_byte_idx = carousel_row.find("Gamma").unwrap();
        let gamma_col = carousel_row[..gamma_byte_idx].chars().count() as u16;
        let click_gamma = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: gamma_col,
            row: carousel_y as u16,
            modifiers: KeyModifiers::NONE,
        };
        let act1 = view.handle_mouse(click_gamma, area);
        assert_eq!(act1, MenuAction::None);
        assert_eq!(view.selected_item().unwrap().label, "Gamma [Third Info]");

        // Re-render so Gamma is centered, then click centered Gamma -> activates!
        view.render(area, &mut buf);
        let center_x = area.x + area.width / 2;
        let click_center = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: center_x,
            row: carousel_y as u16,
            modifiers: KeyModifiers::NONE,
        };
        let act2 = view.handle_mouse(click_center, area);
        assert!(
            matches!(act2, MenuAction::Execute(ref item) if item.label == "Gamma [Third Info]"),
            "Second click on centered carousel item should activate it, got: {act2:?}"
        );
    }

    #[test]
    fn test_section_order_driven_layout_borders_dividers_and_custom_slot_order() {
        let schema = MenuSchema {
            title: "CustomOrder".to_string(),
            items: vec![MenuItem {
                label: "Deploy [Prod Cluster]".to_string(),
                r#type: MenuItemType::Command,
                action: Some("echo deploy".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        };

        // Custom HTML order: plugins -> standalone <hr /> -> boxed active_tag -> menu (with label BEFORE shortcut)
        let custom_html = r#"<!DOCTYPE html><html><body border="single" padding="0 1 0 1">
          <table>
            <tbody id="plugins" height="auto" data-if="has_plugins">
              <tr data-for="plugin"><td data-slot="plugin_row"></td></tr>
            </tbody>
            <tbody id="sep" height="1">
              <tr><td><hr char="=" /></td></tr>
            </tbody>
            <tbody id="active_tag" height="1" border="single">
              <tr><td data-slot="active_tag" align="center" token="accent"></td></tr>
            </tbody>
            <tbody id="menu" flex="1" scroll="vertical">
              <tr data-for="item" data-when="item">
                <td data-slot="label" flex="1"></td>
                <td data-slot="shortcut" width="4"></td>
              </tr>
            </tbody>
          </table>
        </body></html>"#;

        let tpl = crate::layout::validate_menu_layout_html("custom-order", custom_html).unwrap();
        assert_eq!(
            tpl.menu_slot_order(),
            vec![MenuSlotKind::Label, MenuSlotKind::Shortcut]
        );
        assert_eq!(
            tpl.section_by_id("active_tag").unwrap().border,
            SectionBorder::Single
        );

        let mut view = MenuView::new(schema, ResolvedThemeStyles::default(), false, String::new())
            .with_layout(tpl);
        view.set_plugin_rows(vec![PluginDisplayRow {
            text: "TOP_PLUGIN_ROW".to_string(),
            is_divider: false,
        }]);

        let area = Rect::new(0, 0, 50, 14);
        let mut buf = Buffer::empty(area);
        view.render(area, &mut buf);

        let rows: Vec<String> = (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect()
            })
            .collect();

        let plugin_y = rows
            .iter()
            .position(|r| r.contains("TOP_PLUGIN_ROW"))
            .expect("plugins should render");
        let div_y = rows
            .iter()
            .position(|r| r.contains("===="))
            .expect("standalone <hr char=\"=\"> divider should render");
        let tag_y = rows
            .iter()
            .position(|r| r.contains("Prod Cluster"))
            .expect("boxed active_tag should render");
        let menu_y = rows
            .iter()
            .position(|r| r.contains("Deploy"))
            .expect("menu item should render");

        // Verify exact vertical document order: plugins < divider < active_tag < menu
        assert!(plugin_y < div_y, "plugins must appear above divider");
        assert!(div_y < tag_y, "divider must appear above active_tag");
        assert!(tag_y < menu_y, "active_tag must appear above menu");

        // Verify active_tag has a single-line box border above and below its text row
        assert!(
            rows[tag_y - 1].contains('┌') && rows[tag_y - 1].contains('┐'),
            "expected top box border above active_tag: {:?}",
            rows[tag_y - 1]
        );
        assert!(
            rows[tag_y + 1].contains('└') && rows[tag_y + 1].contains('┘'),
            "expected bottom box border below active_tag: {:?}",
            rows[tag_y + 1]
        );

        // Verify custom <td> slot order: `Deploy` appears BEFORE `1.`
        let menu_row = &rows[menu_y];
        let deploy_col = menu_row.find("Deploy").unwrap();
        let shortcut_col = menu_row.find("1.").unwrap();
        assert!(
            deploy_col < shortcut_col,
            "Expected label 'Deploy' before shortcut '1.' in custom slot order, got: {menu_row:?}"
        );
    }

    #[test]
    fn test_double_and_rounded_borders_and_smart_tee_junctions() {
        // 1. Direct unit check on all 4x4 Unicode single/double T-junction combinations
        assert_eq!(ResolvedWindowBorders::resolve_left_tee("│", "─", "?"), "├");
        assert_eq!(ResolvedWindowBorders::resolve_left_tee("║", "─", "?"), "╟");
        assert_eq!(ResolvedWindowBorders::resolve_left_tee("│", "═", "?"), "╞");
        assert_eq!(ResolvedWindowBorders::resolve_left_tee("║", "═", "?"), "╠");
        assert_eq!(ResolvedWindowBorders::resolve_left_tee("|", "-", "+"), "+");

        assert_eq!(ResolvedWindowBorders::resolve_right_tee("│", "─", "?"), "┤");
        assert_eq!(ResolvedWindowBorders::resolve_right_tee("║", "─", "?"), "╢");
        assert_eq!(ResolvedWindowBorders::resolve_right_tee("│", "═", "?"), "╡");
        assert_eq!(ResolvedWindowBorders::resolve_right_tee("║", "═", "?"), "╣");

        assert_eq!(ResolvedWindowBorders::resolve_top_tee("─", "│", "?"), "┬");
        assert_eq!(ResolvedWindowBorders::resolve_top_tee("═", "│", "?"), "╤");
        assert_eq!(ResolvedWindowBorders::resolve_top_tee("─", "║", "?"), "╥");
        assert_eq!(ResolvedWindowBorders::resolve_top_tee("═", "║", "?"), "╦");

        assert_eq!(
            ResolvedWindowBorders::resolve_bottom_tee("─", "│", "?"),
            "┴"
        );
        assert_eq!(
            ResolvedWindowBorders::resolve_bottom_tee("═", "│", "?"),
            "╧"
        );
        assert_eq!(
            ResolvedWindowBorders::resolve_bottom_tee("─", "║", "?"),
            "╨"
        );
        assert_eq!(
            ResolvedWindowBorders::resolve_bottom_tee("═", "║", "?"),
            "╩"
        );

        // 2. Live render: double outer border (║) meeting single <hr char="─" /> => ╟──╢
        //    plus double-bordered active_tag (╔══╗ / ╚══╝)
        let schema = MenuSchema {
            title: "DoubleBox".to_string(),
            items: vec![MenuItem {
                label: "Launch [Ready]".to_string(),
                r#type: MenuItemType::Command,
                action: Some("echo go".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let double_html = r#"<!DOCTYPE html><html><body border="double" padding="0 1 0 1">
          <table>
            <tbody id="menu" flex="1" scroll="vertical">
              <tr data-for="item" data-when="item"><td data-slot="label" flex="1"></td></tr>
            </tbody>
            <tbody id="sep" height="1"><tr><td><hr char="─" /></td></tr></tbody>
            <tbody id="active_tag" height="1" border="double">
              <tr><td data-slot="active_tag" align="center" token="accent"></td></tr>
            </tbody>
          </table>
        </body></html>"#;
        let tpl = crate::layout::validate_menu_layout_html("double-test", double_html).unwrap();
        assert_eq!(tpl.body.border, BorderSpec::Double);
        assert_eq!(
            tpl.section_by_id("active_tag").unwrap().border,
            SectionBorder::Double
        );

        let styles = ResolvedThemeStyles {
            divider_is_screen_width: true,
            ..Default::default()
        };
        let mut view =
            MenuView::new(schema.clone(), styles.clone(), false, String::new()).with_layout(tpl);
        let area = Rect::new(0, 0, 40, 10);
        let mut buf = Buffer::empty(area);
        view.render(area, &mut buf);

        let rows: Vec<String> = (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect()
            })
            .collect();
        // Outer top border uses double corners
        assert!(rows[0].starts_with('╔') && rows[0].ends_with('╗'));
        // Single <hr char="─" /> intersecting double outer border uses ╟ and ╢
        let sep_row = rows
            .iter()
            .find(|r| r.contains("────"))
            .expect("single divider row must render");
        assert!(
            sep_row.starts_with('╟') && sep_row.ends_with('╢'),
            "Expected ╟...╢ where single divider meets double outer border, got: {sep_row:?}"
        );
        // Double-bordered active_tag box
        let tag_y = rows.iter().position(|r| r.contains("Ready")).unwrap();
        assert!(rows[tag_y - 1].contains('╔') && rows[tag_y - 1].contains('╗'));
        assert!(rows[tag_y + 1].contains('╚') && rows[tag_y + 1].contains('╝'));

        // 3. Live render: single outer border (│) meeting double <hr char="═" /> => ╞══╡
        //    plus rounded active_tag box (╭──╮ / ╰──╯)
        let mixed_html = r#"<!DOCTYPE html><html><body border="single" padding="0 1 0 1">
          <table>
            <tbody id="menu" flex="1" scroll="vertical">
              <tr data-for="item" data-when="item"><td data-slot="label" flex="1"></td></tr>
            </tbody>
            <tbody id="sep" height="1"><tr><td><hr char="═" /></td></tr></tbody>
            <tbody id="active_tag" height="1" border="rounded">
              <tr><td data-slot="active_tag" align="center" token="accent"></td></tr>
            </tbody>
          </table>
        </body></html>"#;
        let tpl2 = crate::layout::validate_menu_layout_html("mixed-test", mixed_html).unwrap();
        let mut view2 = MenuView::new(schema, styles, false, String::new()).with_layout(tpl2);
        let mut buf2 = Buffer::empty(area);
        view2.render(area, &mut buf2);

        let rows2: Vec<String> = (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buf2[(x, y)].symbol().to_string())
                    .collect()
            })
            .collect();
        let sep_row2 = rows2
            .iter()
            .find(|r| r.contains("════"))
            .expect("double divider row must render");
        assert!(
            sep_row2.starts_with('╞') && sep_row2.ends_with('╡'),
            "Expected ╞...╡ where double divider meets single outer border, got: {sep_row2:?}"
        );
        let tag_y2 = rows2.iter().position(|r| r.contains("Ready")).unwrap();
        assert!(rows2[tag_y2 - 1].contains('╭') && rows2[tag_y2 - 1].contains('╮'));
        assert!(rows2[tag_y2 + 1].contains('╰') && rows2[tag_y2 + 1].contains('╯'));
    }

    #[test]
    fn test_tbody_align_left_center_right() {
        let schema = MenuSchema {
            title: "Aligned".to_string(),
            items: vec![MenuItem {
                label: "CenterMe [RightTag]".to_string(),
                r#type: MenuItemType::Command,
                action: Some("echo ok".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        };

        let html = r#"<!DOCTYPE html><html><body border="single" padding="0 1 0 1">
          <table>
            <tbody id="menu" flex="1" scroll="vertical" align="center">
              <tr data-for="item" data-when="item"><td data-slot="label" flex="1"></td></tr>
            </tbody>
            <tbody id="active_tag" height="1" align="right">
              <tr><td data-slot="active_tag" token="accent"></td></tr>
            </tbody>
            <tbody id="plugins" height="auto" align="center" data-if="has_plugins">
              <tr data-for="plugin"><td data-slot="plugin_row"></td></tr>
            </tbody>
          </table>
        </body></html>"#;

        let tpl = crate::layout::validate_menu_layout_html("align-test", html).unwrap();
        assert_eq!(
            tpl.section_by_id("menu").unwrap().align,
            Some(Align::Center)
        );
        assert_eq!(
            tpl.section_by_id("active_tag").unwrap().align,
            Some(Align::Right)
        );
        assert_eq!(
            tpl.section_by_id("plugins").unwrap().align,
            Some(Align::Center)
        );

        let mut view = MenuView::new(schema, ResolvedThemeStyles::default(), false, String::new())
            .with_layout(tpl);
        view.set_plugin_rows(vec![PluginDisplayRow {
            text: "PLUG".to_string(),
            is_divider: false,
        }]);

        let area = Rect::new(0, 0, 50, 10);
        let mut buf = Buffer::empty(area);
        view.render(area, &mut buf);

        let rows: Vec<String> = (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect()
            })
            .collect();

        let menu_row = rows.iter().find(|r| r.contains("CenterMe")).unwrap();
        let menu_col = menu_row[..menu_row.find("CenterMe").unwrap()]
            .chars()
            .count();
        assert!(
            (15..=27).contains(&menu_col),
            "Expected 'CenterMe' centered in 50-col window, got col {menu_col}: {menu_row:?}"
        );

        let tag_row = rows.iter().find(|r| r.contains("RightTag")).unwrap();
        let tag_col = tag_row[..tag_row.find("RightTag").unwrap()].chars().count();
        assert!(
            tag_col >= 35,
            "Expected 'RightTag' right-aligned in 50-col window, got col {tag_col}: {tag_row:?}"
        );

        let plug_row = rows.iter().find(|r| r.contains("PLUG")).unwrap();
        let plug_col = plug_row[..plug_row.find("PLUG").unwrap()].chars().count();
        assert!(
            (18..=28).contains(&plug_col),
            "Expected 'PLUG' centered in 50-col window, got col {plug_col}: {plug_row:?}"
        );
    }

    #[test]
    fn test_show_dividers_false_hides_only_user_menu_dividers() {
        let schema = MenuSchema {
            items: vec![
                MenuItem {
                    label: "Alpha".to_string(),
                    command: Some("echo a".to_string()),
                    ..Default::default()
                },
                MenuItem {
                    r#type: bashmenu_core::MenuItemType::Divider,
                    ..Default::default()
                },
                MenuItem {
                    label: "Beta".to_string(),
                    command: Some("echo b".to_string()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let html = r#"<!DOCTYPE html>
        <html lang="en"><body>
          <table>
            <tbody id="menu" height="1*">
              <tr data-for="item">
                <td data-slot="label"></td>
              </tr>
            </tbody>
            <tbody><tr><td><hr char="=" /></td></tr></tbody>
            <tbody id="plugins" height="auto" data-if="has_plugins">
              <tr data-for="plugin"><td data-slot="plugin_row"></td></tr>
            </tbody>
          </table>
        </body></html>"#;

        let tpl = crate::layout::validate_menu_layout_html("div-scope-test", html).unwrap();
        let styles = ResolvedThemeStyles {
            divider_char: "-".to_string(),
            ..Default::default()
        };

        let mut view = MenuView::new(schema, styles, false, String::new()).with_layout(tpl);
        view.set_plugin_rows(vec![
            PluginDisplayRow {
                text: String::new(),
                is_divider: true,
            },
            PluginDisplayRow {
                text: "PLUG".to_string(),
                is_divider: false,
            },
        ]);
        view.set_show_dividers(false);

        let area = Rect::new(0, 0, 30, 10);
        let mut buf = Buffer::empty(area);
        view.render(area, &mut buf);

        let rows: Vec<String> = (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect()
            })
            .collect();
        let joined = rows.join("\n");

        // User menu divider between Alpha and Beta must be hidden (adjacent rows)
        let alpha_y = rows.iter().position(|r| r.contains("Alpha")).unwrap();
        let beta_y = rows.iter().position(|r| r.contains("Beta")).unwrap();
        assert_eq!(
            beta_y,
            alpha_y + 1,
            "User menu divider must be hidden when show_dividers=false:\n{joined}"
        );

        // Standalone layout <hr char="=" /> divider must STILL be rendered
        assert!(
            rows.iter().any(|r| r.contains("=====")),
            "Layout <hr /> divider must stay visible when show_dividers=false:\n{joined}"
        );

        // Plugin divider row must STILL be rendered above PLUG
        let plug_y = rows.iter().position(|r| r.contains("PLUG")).unwrap();
        assert!(
            rows[plug_y - 1].contains("-----"),
            "Plugin divider row must stay visible when show_dividers=false:\n{joined}"
        );
    }

    #[test]
    fn test_custom_layout_banner_and_static_cells_expand_menu_and_safe_placeholders() {
        let html = r#"<!DOCTYPE html>
<html lang="en" dir="ltr">
<head><meta charset="UTF-8" /><title>{menu.title}</title></head>
<body border="none" shadow="false" padding="0">
  <table width="100%" height="100%">
    <tbody id="banner_hdr" height="3">
      <tr>
        <td colspan="2" align="center" token="title">
          <object type="banner" font="compact" text="{menu.title}" align="center" token="title" />
        </td>
      </tr>
    </tbody>
    <tbody id="meta_row" height="1">
      <tr>
        <td colspan="2" align="left">ITEM={menu.item}|DATA={menu.data}|KEY={menu.shortcut}|POS={menu.index}/{menu.count}|D={menu.depth}|P={menu.path}|CMD={command:echo PWNED}</td>
      </tr>
    </tbody>
    <tbody id="menu" flex="1">
      <tr data-for="item in items">
        <td data-slot="indicator" width="2"></td>
        <td data-slot="label" flex="1"></td>
      </tr>
    </tbody>
  </table>
</body>
</html>"#;

        let tpl = crate::layout::parse_layout_template("menu-custom-banner", html)
            .expect("custom banner layout must parse");
        let schema = MenuSchema {
            title: "HI".to_string(),
            items: vec![
                MenuItem {
                    label: "[b]First Item[/b] [Right Tag]".to_string(),
                    command: Some("echo 1".to_string()),
                    ..Default::default()
                },
                MenuItem {
                    r#type: bashmenu_core::MenuItemType::Divider,
                    ..Default::default()
                },
                MenuItem {
                    label: "Plain Second".to_string(),
                    command: Some("echo 2".to_string()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let mut view = MenuView::new(schema, ResolvedThemeStyles::default(), false, String::new())
            .with_layout(tpl);

        // Render with first item selected (has right-aligned tag)
        let area = Rect::new(0, 0, 120, 10);
        let mut buf = Buffer::empty(area);
        view.render(area, &mut buf);
        let rows: Vec<String> = (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect()
            })
            .collect();
        let joined = rows.join("\n");

        // Big-font banner for "HI" should render block glyphs in the buffer
        assert!(
            joined.chars().any(|c| "█▀▄▌▐▛▜▙▟─│┌┐└┘".contains(c)) || joined.contains("HI"),
            "Banner row must render big-font glyphs for {{menu.title}}:\n{joined}"
        );
        // Static metadata row must expand all {menu.*} tokens cleanly and block {command:...}
        assert!(
            joined.contains(
                "ITEM=First Item|DATA=Right Tag|KEY=1|POS=1/2|D=0|P=HI|CMD={command:echo PWNED}"
            ),
            "Expected expanded menu tokens in rendered buffer, got:\n{joined}"
        );

        // Move selection down to second selectable item (no [tag] -> {menu.data} is empty)
        view.move_down();
        let mut buf2 = Buffer::empty(area);
        view.render(area, &mut buf2);
        let joined2: String = (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buf2[(x, y)].symbol().to_string())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            joined2.contains("ITEM=Plain Second|DATA=|KEY=2|POS=2/2|D=0|P=HI|"),
            "Expected empty DATA and POS=2/2 on second item, got:\n{joined2}"
        );
    }

    #[test]
    fn test_auto_clock_and_fixed_menu_height_still_render_plugins() {
        let html = r#"<!DOCTYPE html>
<html lang="en" dir="ltr">
<head><meta charset="UTF-8" /><title>{menu.title}</title></head>
<body border="none" shadow="false" padding="0">
  <table width="100%" height="100%">
    <tbody id="clock" height="auto">
      <tr>
        <td colspan="2">
          <object type="clock" format="12h" seconds="true" font="led" date="true" align="center" token="title" />
        </td>
      </tr>
    </tbody>
    <tbody id="menu" height="6" scroll="vertical">
      <tr data-for="item" data-when="item" token="text" active-token="highlight">
        <td data-slot="indicator" width="2"></td>
        <td data-slot="label" flex="1"></td>
      </tr>
    </tbody>
    <tbody id="plugins" height="auto" data-if="has_plugins">
      <tr data-for="plugin" token="plugin">
        <td colspan="2" data-slot="plugin_row"></td>
      </tr>
    </tbody>
    <tbody id="gutter" height="auto" min-height="1" max-height="1">
      <tr>
        <td id="gutter-help" data-slot="help" flex="1"></td>
        <td id="gutter-status" data-slot="status" width="auto" align="end"></td>
      </tr>
    </tbody>
  </table>
</body>
</html>"#;

        let tpl = crate::layout::parse_layout_template("menu-split-test", html)
            .expect("split layout must parse");
        let items: Vec<MenuItem> = (1..=12)
            .map(|i| MenuItem {
                label: format!("Item {i:02}"),
                command: Some(format!("echo {i}")),
                ..Default::default()
            })
            .collect();
        let schema = MenuSchema {
            title: "Split Test".to_string(),
            items,
            ..Default::default()
        };
        let mut view = MenuView::new(schema, ResolvedThemeStyles::default(), false, String::new())
            .with_layout(tpl);
        view.set_plugin_rows(vec![
            PluginDisplayRow {
                text: "PLUGIN_LINE_ONE".to_string(),
                is_divider: false,
            },
            PluginDisplayRow {
                text: "PLUGIN_LINE_TWO".to_string(),
                is_divider: false,
            },
        ]);

        let area = Rect::new(0, 0, 80, 24);
        let mut buf = Buffer::empty(area);
        view.render(area, &mut buf);
        let rows: Vec<String> = (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect()
            })
            .collect();
        let joined = rows.join("\n");

        // 1. Clock with height="auto" + font="led" + date="true" gets 5 rows (4 LED + 1 date),
        //    so Item 01 starts at row >= 5 (after the 5-row clock band) rather than row 1.
        let item1_y = rows
            .iter()
            .position(|r| r.contains("Item 01"))
            .unwrap_or_else(|| panic!("Item 01 missing from buffer:\n{joined}"));
        assert!(
            item1_y >= 5,
            "Clock height='auto' (led+date) should reserve 5 rows before Item 01 (found at y={item1_y}):\n{joined}"
        );

        // 2. Fixed height="6" menu renders items 01..=06 and clips item 07.
        assert!(
            rows.iter().any(|r| r.contains("Item 06")),
            "Expected Item 06 inside height=6 menu:\n{joined}"
        );
        assert!(
            !rows.iter().any(|r| r.contains("Item 07")),
            "Item 07 should be clipped by height=6 menu:\n{joined}"
        );

        // 3. Plugins MUST render directly underneath the fixed-height menu instead of disappearing.
        let plug1_y = rows
            .iter()
            .position(|r| r.contains("PLUGIN_LINE_ONE"))
            .unwrap_or_else(|| panic!("PLUGIN_LINE_ONE missing from buffer:\n{joined}"));
        assert_eq!(
            plug1_y,
            item1_y + 6,
            "Plugins should start immediately after the 6-row menu (item1_y={item1_y}, plug1_y={plug1_y}):\n{joined}"
        );
        assert!(
            rows.iter().any(|r| r.contains("PLUGIN_LINE_TWO")),
            "PLUGIN_LINE_TWO missing from buffer:\n{joined}"
        );
    }

    #[test]
    fn test_auto_menu_height_shrinks_to_items_and_places_plugins_directly_below() {
        let html = r#"<!DOCTYPE html>
<html lang="en" dir="ltr">
<head><meta charset="UTF-8" /><title>{menu.title}</title></head>
<body border="none" shadow="false" padding="0">
  <table width="100%" height="100%">
    <tbody id="menu" height="auto" scroll="vertical">
      <tr data-for="item" data-when="item" token="text" active-token="highlight">
        <td data-slot="indicator" width="2"></td>
        <td data-slot="label" flex="1"></td>
      </tr>
    </tbody>
    <tbody id="plugins" height="auto" data-if="has_plugins">
      <tr data-for="plugin" token="plugin">
        <td colspan="2" data-slot="plugin_row"></td>
      </tr>
    </tbody>
    <tbody id="gutter" height="auto" min-height="1" max-height="1">
      <tr>
        <td id="gutter-help" data-slot="help" flex="1"></td>
        <td id="gutter-status" data-slot="status" width="auto" align="end"></td>
      </tr>
    </tbody>
  </table>
</body>
</html>"#;

        let tpl = crate::layout::parse_layout_template("menu-auto-shrink", html)
            .expect("auto-shrink layout must parse");
        let schema = MenuSchema {
            title: "Short Menu".to_string(),
            items: vec![
                MenuItem {
                    label: "Alpha".to_string(),
                    command: Some("echo a".to_string()),
                    ..Default::default()
                },
                MenuItem {
                    label: "Beta".to_string(),
                    command: Some("echo b".to_string()),
                    ..Default::default()
                },
                MenuItem {
                    label: "Gamma".to_string(),
                    command: Some("echo g".to_string()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let mut view = MenuView::new(schema, ResolvedThemeStyles::default(), false, String::new())
            .with_layout(tpl);
        view.set_plugin_rows(vec![PluginDisplayRow {
            text: "HUGGING_PLUGIN".to_string(),
            is_divider: false,
        }]);

        let area = Rect::new(0, 0, 80, 20);
        let mut buf = Buffer::empty(area);
        view.render(area, &mut buf);
        let rows: Vec<String> = (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect()
            })
            .collect();
        let joined = rows.join("\n");

        let alpha_y = rows
            .iter()
            .position(|r| r.contains("Alpha"))
            .unwrap_or_else(|| panic!("Alpha missing:\n{joined}"));
        let plug_y = rows
            .iter()
            .position(|r| r.contains("HUGGING_PLUGIN"))
            .unwrap_or_else(|| panic!("HUGGING_PLUGIN missing:\n{joined}"));

        // Menu has 3 items with height="auto", so plugin must sit right after Gamma (alpha_y + 3),
        // NOT pushed down to the bottom of the 20-row screen.
        assert_eq!(
            plug_y,
            alpha_y + 3,
            "With height='auto' on #menu (3 items), plugins should sit immediately below Gamma:\n{joined}"
        );
    }

    #[test]
    fn test_all_auto_vertical_sections_display_clock_scrolling_menu_and_plugins() {
        let html = r#"<!DOCTYPE html>
<html>
<body border="single" padding="1 2 0 2">
  <table width="100%" height="100%">
    <tbody id="clock" height="auto">
      <tr>
        <td colspan="4">
          <object type="clock" format="12h" seconds="true" font="led" date="true" align="center" token="title" />
        </td>
      </tr>
    </tbody>
    <tbody id="menu" height="auto" scroll="vertical">
      <tr data-for="item" data-when="item" token="text" active-token="highlight">
        <td data-slot="indicator" width="0"></td>
        <td data-slot="icon" width="4"></td>
        <td data-slot="shortcut" width="6"></td>
        <td data-slot="label" flex="1" overflow="marquee"></td>
      </tr>
    </tbody>
    <tbody id="plugins" height="auto" data-if="has_plugins">
      <tr data-for="plugin" token="plugin">
        <td colspan="4" data-slot="plugin_row" overflow="marquee"></td>
      </tr>
    </tbody>
    <tbody id="gutter" height="auto" min-height="1" max-height="2">
      <tr>
        <td data-slot="help" flex="1" max-width="50%"></td>
        <td data-slot="status" width="auto" max-width="50%" align="end" priority="high"></td>
      </tr>
    </tbody>
  </table>
</body>
</html>"#;

        let tpl = crate::layout::parse_layout_template("menu-all-auto", html)
            .expect("all-auto layout must parse");
        let items: Vec<MenuItem> = (1..=20)
            .map(|i| MenuItem {
                label: format!("Menu Entry {i:02}"),
                command: Some(format!("echo {i}")),
                ..Default::default()
            })
            .collect();
        let schema = MenuSchema {
            title: "All Auto".to_string(),
            items,
            ..Default::default()
        };
        let mut view = MenuView::new(schema, ResolvedThemeStyles::default(), false, String::new())
            .with_layout(tpl);
        view.set_plugin_rows(vec![
            PluginDisplayRow {
                text: "AUTO_PLUGIN_ONE".to_string(),
                is_divider: false,
            },
            PluginDisplayRow {
                text: "AUTO_PLUGIN_TWO".to_string(),
                is_divider: false,
            },
        ]);

        // 24-row terminal: clock (5 rows) + 20-item scrollable #menu + 2 plugin rows + gutter.
        let area = Rect::new(0, 0, 80, 24);
        let mut buf = Buffer::empty(area);
        view.render(area, &mut buf);
        let rows: Vec<String> = (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect()
            })
            .collect();
        let joined = rows.join("\n");

        // Clock date line must render (clock was not squashed).
        let date_line = bashmenu_core::current_local_clock().format_date_line();
        assert!(
            joined.contains(&date_line),
            "Clock date line '{date_line}' should render when all sections are height='auto':\n{joined}"
        );
        // Both plugin rows must render (not starved by the 20-item scrollable #menu).
        assert!(
            joined.contains("AUTO_PLUGIN_ONE") && joined.contains("AUTO_PLUGIN_TWO"),
            "Plugins must render when all sections are height='auto' and #menu scrolls:\n{joined}"
        );
        // Menu must display its top items and scroll (not all 20 fit in 24 rows).
        assert!(
            joined.contains("Menu Entry 01"),
            "Top menu items should render:\n{joined}"
        );
        assert!(
            !joined.contains("Menu Entry 20"),
            "20-item menu should scroll inside remaining space rather than overflowing:\n{joined}"
        );
    }

    #[test]
    fn test_all_auto_horizontal_split_gives_rigid_clock_natural_width_and_menu_rest() {
        let html = r#"<!DOCTYPE html>
<html>
<body border="none" padding="0">
  <table width="100%" height="100%">
    <tbody height="auto">
      <tr>
        <td width="auto">
          <table>
            <tbody id="clock" height="auto">
              <tr>
                <td>
                  <object type="clock" format="24h" seconds="false" font="led" date="false" align="left" token="title" />
                </td>
              </tr>
            </tbody>
          </table>
        </td>
        <td width="auto">
          <table>
            <tbody id="menu" height="auto" scroll="vertical">
              <tr data-for="item" data-when="item" token="text" active-token="highlight">
                <td data-slot="label" flex="1" overflow="marquee"></td>
              </tr>
            </tbody>
          </table>
        </td>
      </tr>
    </tbody>
  </table>
</body>
</html>"#;

        let tpl = crate::layout::parse_layout_template("menu-hsplit-auto", html)
            .expect("horizontal auto split layout must parse");
        let area = Rect::new(0, 0, 100, 10);
        let solved = crate::layout::solve_section_tree(
            area,
            &tpl.body.sections,
            bashmenu_core::TextDir::Ltr,
            &|sec| crate::layout::SectionEval {
                visible: true,
                content_height: crate::layout::natural_section_content_height(sec),
                expanded: false,
            },
        );

        let clock_rect = solved
            .iter()
            .find_map(|n| match n {
                crate::layout::SolvedTreeNode::Section { section, rect }
                    if section.id.as_deref() == Some("clock") =>
                {
                    Some(*rect)
                }
                _ => None,
            })
            .expect("clock section must be solved");
        let menu_rect = solved
            .iter()
            .find_map(|n| match n {
                crate::layout::SolvedTreeNode::Section { section, rect }
                    if section.id.as_deref() == Some("menu") =>
                {
                    Some(*rect)
                }
                _ => None,
            })
            .expect("menu section must be solved");

        // 24h no-seconds LED clock ("23:59") is much narrower than 50 columns;
        // rigid width="auto" must claim its natural width and hand the rest to #menu.
        assert!(
            clock_rect.width > 0 && clock_rect.width < 35,
            "Clock column should shrink to its natural LED width, got {}",
            clock_rect.width
        );
        assert_eq!(
            clock_rect.width + menu_rect.width,
            100,
            "Clock ({}) + Menu ({}) must fill the 100-col row",
            clock_rect.width,
            menu_rect.width
        );
        assert!(
            menu_rect.width > 65,
            "Menu column should receive all remaining width (>65 cols), got {}",
            menu_rect.width
        );
    }

    #[test]
    fn test_all_auto_tiny_terminal_keeps_menu_floor_and_hides_plugins() {
        let html = r#"<!DOCTYPE html>
<html>
<body border="none" padding="0">
  <table width="100%" height="100%">
    <tbody id="clock" height="auto">
      <tr>
        <td>
          <object type="clock" format="24h" seconds="false" font="led" date="true" align="center" token="title" />
        </td>
      </tr>
    </tbody>
    <tbody id="menu" height="auto" scroll="vertical">
      <tr data-for="item" data-when="item" token="text" active-token="highlight">
        <td data-slot="label" flex="1" overflow="marquee"></td>
      </tr>
    </tbody>
    <tbody id="plugins" height="auto" data-if="has_plugins">
      <tr data-for="plugin" token="plugin">
        <td data-slot="plugin_row" overflow="marquee"></td>
      </tr>
    </tbody>
  </table>
</body>
</html>"#;

        let tpl = crate::layout::parse_layout_template("menu-tiny-auto", html)
            .expect("tiny auto layout must parse");
        let items: Vec<MenuItem> = (1..=10)
            .map(|i| MenuItem {
                label: format!("Tiny Item {i:02}"),
                command: Some(format!("echo {i}")),
                ..Default::default()
            })
            .collect();
        let schema = MenuSchema {
            title: "Tiny".to_string(),
            items,
            ..Default::default()
        };
        let mut view = MenuView::new(schema, ResolvedThemeStyles::default(), false, String::new())
            .with_layout(tpl);
        view.set_plugin_rows(vec![PluginDisplayRow {
            text: "TINY_PLUGIN".to_string(),
            is_divider: false,
        }]);

        // 10-row terminal: title (1) + clock (5) + gutter (1) = 7 rows, leaving 3 rows ->
        // menu floor keeps all 3 rows, plugin gracefully hides.
        let area = Rect::new(0, 0, 80, 10);
        let mut buf = Buffer::empty(area);
        view.render(area, &mut buf);
        let joined: String = (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");

        assert!(
            joined.contains("Tiny Item 01") && joined.contains("Tiny Item 03"),
            "Menu must retain its 3-row minimum floor on a tiny terminal:\n{joined}"
        );
        assert!(
            !joined.contains("TINY_PLUGIN"),
            "Plugins should gracefully hide when only the menu floor remains:\n{joined}"
        );
    }

    #[test]
    fn test_leading_and_trailing_dividers_visible_when_scrolling_top_and_bottom() {
        let mut items = vec![MenuItem {
            label: "{divider}".to_string(),
            ..Default::default()
        }];
        for i in 1..=12 {
            items.push(MenuItem {
                label: format!("Row {i:02}"),
                command: Some(format!("echo {i}")),
                ..Default::default()
            });
        }
        items.push(MenuItem {
            label: "{divider}".to_string(),
            ..Default::default()
        });

        let schema = MenuSchema {
            title: "Dividers".to_string(),
            items,
            ..Default::default()
        };
        let styles = ResolvedThemeStyles {
            divider_char: "═".to_string(),
            ..Default::default()
        };
        let mut view = MenuView::new(schema, styles, false, String::new());

        let area = Rect::new(0, 0, 60, 10);
        let render_rows = |v: &mut MenuView| -> Vec<String> {
            let mut buf = Buffer::empty(area);
            v.render(area, &mut buf);
            (0..area.height)
                .map(|y| {
                    (0..area.width)
                        .map(|x| buf[(x, y)].symbol().to_string())
                        .collect()
                })
                .collect()
        };

        // 1. Scroll all the way down to the last selectable item (index 12, right above trailing divider at 13).
        for _ in 0..11 {
            view.move_down();
        }
        let bottom_rows = render_rows(&mut view);
        let bottom_joined = bottom_rows.join("\n");
        let row12_y = bottom_rows
            .iter()
            .position(|r| r.contains("Row 12"))
            .unwrap_or_else(|| panic!("Row 12 missing at bottom:\n{bottom_joined}"));
        assert!(
            bottom_rows
                .get(row12_y + 1)
                .is_some_and(|r| r.contains("════")),
            "Trailing divider below last selectable item must be visible when scrolled to bottom:\n{bottom_joined}"
        );

        // 2. Scroll all the way back up to the first selectable item (index 1, right below leading divider at 0).
        for _ in 0..11 {
            view.move_up();
        }
        let top_rows = render_rows(&mut view);
        let top_joined = top_rows.join("\n");
        let row01_y = top_rows
            .iter()
            .position(|r| r.contains("Row 01"))
            .unwrap_or_else(|| panic!("Row 01 missing at top:\n{top_joined}"));
        assert!(
            row01_y > 0 && top_rows[row01_y - 1].contains("════"),
            "Leading divider above first selectable item must be visible when scrolled back to top:\n{top_joined}"
        );
    }

    #[test]
    fn test_screen_width_divider_clipped_inside_asymmetric_25_75_split() {
        let html = r#"<!DOCTYPE html>
<html>
<body border="single" padding="0">
  <table width="100%" height="100%">
    <tbody flex="1">
      <tr>
        <td width="25%" border="single">
          <p>LEFT_PANE_KEEP</p>
        </td>
        <td width="75%" border="single">
          <table>
            <tbody id="menu" height="auto" scroll="vertical">
              <tr data-for="item" data-when="item" token="text" active-token="highlight">
                <td data-slot="label" flex="1" overflow="marquee"></td>
              </tr>
              <tr data-for="item" data-when="divider" token="divider">
                <td><hr char="═" length="screen" /></td>
              </tr>
            </tbody>
          </table>
        </td>
      </tr>
    </tbody>
  </table>
</body>
</html>"#;

        let tpl = crate::layout::parse_layout_template("menu-25-75", html)
            .expect("25/75 split layout must parse");
        let schema = MenuSchema {
            title: "Split".to_string(),
            items: vec![
                MenuItem {
                    label: "{divider}".to_string(),
                    ..Default::default()
                },
                MenuItem {
                    label: "Right Item".to_string(),
                    command: Some("echo r".to_string()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let styles = ResolvedThemeStyles {
            divider_char: "═".to_string(),
            divider_is_screen_width: true,
            ..Default::default()
        };

        let mut view = MenuView::new(schema, styles, false, String::new()).with_layout(tpl);
        let area = Rect::new(0, 0, 80, 10);
        let mut buf = Buffer::empty(area);
        view.render(area, &mut buf);

        let rows: Vec<String> = (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect()
            })
            .collect();
        let joined = rows.join("\n");

        // The left 25% pane text must remain intact, not overwritten by the right 75% menu's divider.
        assert!(
            joined.contains("LEFT_PANE_KEEP"),
            "Left 25% pane must not be overwritten by screen-width divider in right 75% #menu:\n{joined}"
        );
        // Find the divider row and verify '═' only appears inside the right 75% column (x >= 20).
        let div_row = rows
            .iter()
            .find(|r| r.contains('═'))
            .unwrap_or_else(|| panic!("Menu divider missing in right 75% pane:\n{joined}"));
        let left_slice: String = div_row.chars().take(20).collect();
        assert!(
            !left_slice.contains('═'),
            "Divider must not bleed into left 25% pane (first 20 cols = '{left_slice}'):\n{joined}"
        );
    }

    #[test]
    fn test_gutter_help_and_status_tint_regions_and_hits() {
        let html = r#"<!DOCTYPE html>
<html><body>
  <table>
    <tbody id="menu" flex="1" scroll="vertical">
      <tr data-for="item"><td data-slot="label" flex="1"></td></tr>
    </tbody>
    <tbody id="gutter" height="auto" min-height="1" max-height="2">
      <tr>
        <td id="gutter-help" data-slot="help" flex="1" max-width="50%" tint="0%"></td>
        <td id="gutter-status" data-slot="status" width="auto" max-width="50%" align="end" tint="0%"></td>
      </tr>
    </tbody>
  </table>
</body></html>"#;
        let layout = crate::layout::parse_layout_template("menu-gutter-tint", html)
            .expect("parse gutter tint layout");
        let mut theme = bashmenu_core::Theme::default();
        let mut tints = std::collections::HashMap::new();
        tints.insert(
            "gutter-help".to_string(),
            bashmenu_core::TintConfig {
                opacity: Some(25),
                color: None,
                tint_borders: None,
            },
        );
        tints.insert(
            "gutter-status".to_string(),
            bashmenu_core::TintConfig {
                opacity: Some(40),
                color: None,
                tint_borders: None,
            },
        );
        theme.tints = Some(tints);
        let styles = ResolvedThemeStyles::from_theme_with_tier(
            &theme,
            true,
            crate::style::ColorTier::TrueColor,
        );
        let schema = MenuSchema {
            title: "Root".to_string(),
            items: vec![MenuItem {
                label: "Item".to_string(),
                command: Some("echo 1".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut view =
            MenuView::new(schema, styles, false, "| Status |".to_string()).with_layout(layout);
        view.record_token_regions = true;

        let area = Rect::new(0, 0, 80, 12);
        let mut buf = Buffer::empty(area);
        view.render(area, &mut buf);

        assert!(
            view.tint_regions().iter().any(|r| r.opacity == 25),
            "Expected gutter-help TintRegion (opacity 25), got: {:?}",
            view.tint_regions()
        );
        assert!(
            view.tint_regions().iter().any(|r| r.opacity == 40),
            "Expected gutter-status TintRegion (opacity 40), got: {:?}",
            view.tint_regions()
        );
        assert!(
            view.tint_hit_regions()
                .iter()
                .any(|(_, id)| id == "gutter-help"),
            "Expected gutter-help in tint_hit_regions"
        );
        assert!(
            view.tint_hit_regions()
                .iter()
                .any(|(_, id)| id == "gutter-status"),
            "Expected gutter-status in tint_hit_regions"
        );
    }

    #[test]
    fn test_gutter_tint_borders_includes_or_excludes_top_separator() {
        let html = r#"<!DOCTYPE html>
<html><body>
  <table>
    <tbody id="menu" flex="1" scroll="vertical">
      <tr data-for="item"><td data-slot="label" flex="1"></td></tr>
    </tbody>
    <tbody id="gutter" height="auto" min-height="1" max-height="2" tint="0%">
      <tr>
        <td id="gutter-help" data-slot="help" flex="1" max-width="50%"></td>
        <td id="gutter-status" data-slot="status" width="auto" max-width="50%" align="end"></td>
      </tr>
    </tbody>
  </table>
</body></html>"#;
        let layout = crate::layout::parse_layout_template("menu-gutter-border-tint", html)
            .expect("parse gutter tint layout");
        let schema = MenuSchema {
            title: "Root".to_string(),
            items: vec![MenuItem {
                label: "Item".to_string(),
                command: Some("echo 1".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let area = Rect::new(0, 0, 80, 12);

        let render_with_tint_borders = |tb: bool| -> Rect {
            let mut theme = bashmenu_core::Theme::default();
            let mut tints = std::collections::HashMap::new();
            tints.insert(
                "gutter".to_string(),
                bashmenu_core::TintConfig {
                    opacity: Some(30),
                    color: None,
                    tint_borders: Some(tb),
                },
            );
            theme.tints = Some(tints);
            let styles = ResolvedThemeStyles::from_theme_with_tier(
                &theme,
                true,
                crate::style::ColorTier::TrueColor,
            );
            let mut view = MenuView::new(schema.clone(), styles, false, "| Status |".to_string())
                .with_layout(layout.clone());
            let mut buf = Buffer::empty(area);
            view.render(area, &mut buf);
            view.tint_regions()
                .iter()
                .find(|r| r.opacity == 30)
                .expect("Expected gutter TintRegion (opacity 30)")
                .rect
        };

        let rect_with_border = render_with_tint_borders(true);
        let rect_without_border = render_with_tint_borders(false);
        assert_eq!(
            rect_with_border.x + 1,
            rect_without_border.x,
            "tint_borders: true must include the left window border"
        );
        assert_eq!(
            rect_with_border.width,
            rect_without_border.width + 2,
            "tint_borders: true must include both left and right window borders"
        );
        assert_eq!(
            rect_with_border.y + 1,
            rect_without_border.y,
            "tint_borders: true must include the gutter top separator row"
        );
        assert_eq!(
            rect_with_border.height,
            rect_without_border.height + 2,
            "tint_borders: true must include both the top gutter separator and bottom window border"
        );
    }

    #[test]
    fn test_pixel_mode_gradient_and_solid_wallpaper_transparency() {
        let schema = MenuSchema {
            title: "Root".to_string(),
            items: vec![MenuItem {
                label: "Item".to_string(),
                command: Some("echo 1".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let styles = ResolvedThemeStyles {
            background: Color::Rgb(15, 20, 30),
            ..Default::default()
        };
        let area = Rect::new(0, 0, 60, 16);

        // 1. Primary Gradient (image: None) in pixel mode -> background cells become Color::Reset
        let grad_cfg = bashmenu_core::WallpaperConfig {
            enabled: true,
            background_type: Some("gradient".to_string()),
            gradient: Some(bashmenu_core::GradientConfig::default()),
            ..Default::default()
        };
        let mut view_grad = MenuView::new(schema.clone(), styles.clone(), false, String::new());
        view_grad.set_framebuffer_image_mode(true);
        view_grad.set_wallpaper(Some(grad_cfg));
        let mut buf_grad = Buffer::empty(area);
        view_grad.render(area, &mut buf_grad);
        assert_eq!(
            buf_grad[(0, 0)].bg,
            Color::Reset,
            "pixel-mode primary Gradient must expose wallpaper via Color::Reset"
        );

        // 2. Non-destructive Solid (type: solid with preserved image) in pixel mode -> stays opaque
        let solid_cfg = bashmenu_core::WallpaperConfig {
            enabled: true,
            background_type: Some("solid".to_string()),
            image: Some("assets/wallpapers/alaska-mountain.png".to_string()),
            ..Default::default()
        };
        let mut view_solid = MenuView::new(schema.clone(), styles.clone(), false, String::new());
        view_solid.set_framebuffer_image_mode(true);
        view_solid.set_wallpaper(Some(solid_cfg));
        let mut buf_solid = Buffer::empty(area);
        view_solid.render(area, &mut buf_solid);
        assert_eq!(
            buf_solid[(0, 0)].bg,
            styles.background,
            "pixel-mode Solid must NOT leave Color::Reset holes even when image is preserved"
        );

        // 3. Gradient locked to `renderer: ansi` in pixel mode -> composites ANSI cells instead of Color::Reset
        let ansi_grad_cfg = bashmenu_core::WallpaperConfig {
            enabled: true,
            background_type: Some("gradient".to_string()),
            gradient: Some(bashmenu_core::GradientConfig::default()),
            renderer: Some("ansi".to_string()),
            ..Default::default()
        };
        let mut view_ansi = MenuView::new(schema, styles.clone(), false, String::new());
        view_ansi.set_framebuffer_image_mode(true);
        view_ansi.set_wallpaper(Some(ansi_grad_cfg));
        let mut buf_ansi = Buffer::empty(area);
        view_ansi.render(area, &mut buf_ansi);
        assert_ne!(
            buf_ansi[(0, 0)].bg,
            Color::Reset,
            "renderer: ansi must bypass pixel-mode Color::Reset transparency and composite ANSI cells"
        );
        assert_ne!(
            buf_ansi[(0, 0)].bg,
            styles.background,
            "renderer: ansi must actually composite the gradient into the buffer"
        );
    }

    #[test]
    fn test_flex_spacer_does_not_starve_plugins() {
        let html = r#"<!DOCTYPE html>
<html>
<body border="none">
  <table width="100%" height="100%">
    <tbody id="clock" height="3">
      <tr><td>Header</td></tr>
    </tbody>
    <tbody id="menu" height="auto" scroll="horizontal-carousel" item-width="20" visible-siblings="1">
      <tr data-for="item" data-when="item" token="text" active-token="highlight">
        <td data-slot="label" flex="1"></td>
      </tr>
    </tbody>
    <tbody id="spacer" flex="1"></tbody>
    <tbody id="plugins" height="auto" data-if="has_plugins">
      <tr data-for="plugin" token="plugin">
        <td data-slot="plugin_row"></td>
      </tr>
    </tbody>
    <tbody id="gutter" height="auto" min-height="1" max-height="1">
      <tr>
        <td id="gutter-help" data-slot="help" flex="1" token="help_text"></td>
        <td id="gutter-status" data-slot="status" width="auto" token="gutter"></td>
      </tr>
    </tbody>
  </table>
</body>
</html>"#;
        let layout =
            crate::layout::parse_layout_template("menu-flex-spacer", html).expect("valid layout");
        let styles = ResolvedThemeStyles::builtin_default();
        let schema = MenuSchema {
            title: "Root".to_string(),
            items: vec![MenuItem {
                label: "Alpha".to_string(),
                command: Some("echo 1".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut view =
            MenuView::new(schema, styles, false, "Status".to_string()).with_layout(layout);
        view.set_plugin_rows(vec![PluginDisplayRow {
            text: "PLUGIN_BOTTOM_ROW".to_string(),
            is_divider: false,
        }]);

        let area = Rect::new(0, 0, 80, 20);
        let mut buf = Buffer::empty(area);
        view.render(area, &mut buf);

        let mut plugin_y = None;
        for y in 0..area.height {
            let line: String = (0..area.width)
                .map(|x| buf[(x, y)].symbol().chars().next().unwrap_or(' '))
                .collect();
            if line.contains("PLUGIN_BOTTOM_ROW") {
                plugin_y = Some(y);
                break;
            }
        }
        assert!(
            plugin_y.is_some_and(|y| y >= 15),
            "Expected #plugins to render near the bottom below #spacer, got y={:?}",
            plugin_y
        );
    }

    #[test]
    fn test_arrow_key_submenu_navigation_vertical_ltr_rtl_and_horizontal() {
        let make_schema = || MenuSchema {
            title: "Root".to_string(),
            items: vec![
                MenuItem {
                    label: "Run Cmd".to_string(),
                    r#type: MenuItemType::Command,
                    command: Some("echo hi".to_string()),
                    ..Default::default()
                },
                MenuItem {
                    label: "Child Submenu".to_string(),
                    r#type: MenuItemType::Submenu,
                    submenu: Some(bashmenu_core::Submenu {
                        title: "Child".to_string(),
                        items: vec![MenuItem {
                            label: "Leaf".to_string(),
                            r#type: MenuItemType::Command,
                            command: Some("echo leaf".to_string()),
                            ..Default::default()
                        }],
                    }),
                    ..Default::default()
                },
                MenuItem {
                    label: "Linked Menu".to_string(),
                    r#type: MenuItemType::Menu,
                    action: Some("other.mnu".to_string()),
                    ..Default::default()
                },
                MenuItem {
                    label: "Macro Linked".to_string(),
                    r#type: MenuItemType::Command,
                    action: Some("{menu:macro.mnu}".to_string()),
                    ..Default::default()
                },
                MenuItem {
                    label: "Notes".to_string(),
                    r#type: MenuItemType::Notebook,
                    file: Some("notes.yml".to_string()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        // 1. Vertical LTR
        let mut view = MenuView::new(
            make_schema(),
            ResolvedThemeStyles::default(),
            false,
            String::new(),
        );
        assert_eq!(view.stack_depth(), 1);
        // Left at root is a no-op (does not emit MenuAction::Back / quit)
        assert!(!view.arrow_key_will_transition(KeyCode::Left, KeyModifiers::NONE));
        assert!(matches!(view.handle_key(KeyCode::Left), MenuAction::None));
        assert_eq!(view.stack_depth(), 1);
        // Right on a plain command is a no-op
        assert!(!view.arrow_key_will_transition(KeyCode::Right, KeyModifiers::NONE));
        assert!(matches!(view.handle_key(KeyCode::Right), MenuAction::None));
        // Move to inline submenu and enter with Right
        view.handle_key(KeyCode::Down);
        assert!(view.arrow_key_will_transition(KeyCode::Right, KeyModifiers::NONE));
        assert!(matches!(view.handle_key(KeyCode::Right), MenuAction::None));
        assert_eq!(view.stack_depth(), 2);
        // Go back with Left
        assert!(view.arrow_key_will_transition(KeyCode::Left, KeyModifiers::NONE));
        assert!(matches!(view.handle_key(KeyCode::Left), MenuAction::None));
        assert_eq!(view.stack_depth(), 1);
        // Linked menu (MenuItemType::Menu) opens on Right without inline pre-transition
        view.handle_key(KeyCode::Down);
        assert!(!view.arrow_key_will_transition(KeyCode::Right, KeyModifiers::NONE));
        assert!(matches!(
            view.handle_key(KeyCode::Right),
            MenuAction::OpenExternalMenu(_)
        ));
        // Linked menu ({menu:...} macro) opens on Right
        view.handle_key(KeyCode::Down);
        assert!(matches!(
            view.handle_key(KeyCode::Right),
            MenuAction::OpenExternalMenu(_)
        ));
        // Notebook opens on Right
        view.handle_key(KeyCode::Down);
        assert!(matches!(
            view.handle_key(KeyCode::Right),
            MenuAction::OpenNotebook(_)
        ));

        // 2. Vertical RTL (Left enters, Right goes back)
        let rtl_html = include_str!("../../../defaults/layouts/menu-split.html")
            .replace("<body", "<body dir=\"rtl\"");
        let rtl_layout = crate::layout::validate_menu_layout_html("rtl-test", &rtl_html).unwrap();
        let mut rtl_view = MenuView::new(
            make_schema(),
            ResolvedThemeStyles::default(),
            false,
            String::new(),
        )
        .with_layout(rtl_layout);
        assert!(rtl_view.is_rtl());
        // Right at root is no-op; Left on command is no-op
        assert!(matches!(
            rtl_view.handle_key(KeyCode::Right),
            MenuAction::None
        ));
        assert!(matches!(
            rtl_view.handle_key(KeyCode::Left),
            MenuAction::None
        ));
        // Move to submenu -> Left enters, Right pops back
        rtl_view.handle_key(KeyCode::Down);
        assert!(rtl_view.arrow_key_will_transition(KeyCode::Left, KeyModifiers::NONE));
        assert!(matches!(
            rtl_view.handle_key(KeyCode::Left),
            MenuAction::None
        ));
        assert_eq!(rtl_view.stack_depth(), 2);
        assert!(rtl_view.arrow_key_will_transition(KeyCode::Right, KeyModifiers::NONE));
        assert!(matches!(
            rtl_view.handle_key(KeyCode::Right),
            MenuAction::None
        ));
        assert_eq!(rtl_view.stack_depth(), 1);

        // 3. Horizontal carousel (Left/Right move, Down enters, Up goes back)
        let h_html = include_str!("../../../defaults/layouts/menu-carousel-h-centered.html");
        let h_layout =
            crate::layout::validate_menu_layout_html("menu-carousel-h-centered", h_html).unwrap();
        let mut h_view = MenuView::new(
            make_schema(),
            ResolvedThemeStyles::default(),
            false,
            String::new(),
        )
        .with_layout(h_layout);
        // Up at root is no-op; Down on command is no-op
        assert!(!h_view.arrow_key_will_transition(KeyCode::Up, KeyModifiers::NONE));
        assert!(matches!(h_view.handle_key(KeyCode::Up), MenuAction::None));
        assert!(matches!(h_view.handle_key(KeyCode::Down), MenuAction::None));
        // Right moves to submenu -> Down enters, Up pops back
        h_view.handle_key(KeyCode::Right);
        assert!(h_view.arrow_key_will_transition(KeyCode::Down, KeyModifiers::NONE));
        assert!(matches!(h_view.handle_key(KeyCode::Down), MenuAction::None));
        assert_eq!(h_view.stack_depth(), 2);
        assert!(h_view.arrow_key_will_transition(KeyCode::Up, KeyModifiers::NONE));
        assert!(matches!(h_view.handle_key(KeyCode::Up), MenuAction::None));
        assert_eq!(h_view.stack_depth(), 1);
        // Right moves to linked menu -> Down opens external menu
        h_view.handle_key(KeyCode::Right);
        assert!(matches!(
            h_view.handle_key(KeyCode::Down),
            MenuAction::OpenExternalMenu(_)
        ));
    }

    #[test]
    fn test_child_menu_chevron_renders_for_submenus_linked_menus_and_notebooks() {
        let schema = MenuSchema {
            title: "Root".to_string(),
            items: vec![
                MenuItem {
                    label: "PlainCmd".to_string(),
                    r#type: MenuItemType::Command,
                    command: Some("echo hi".to_string()),
                    ..Default::default()
                },
                MenuItem {
                    label: "SubNode".to_string(),
                    r#type: MenuItemType::Submenu,
                    submenu: Some(bashmenu_core::Submenu {
                        title: "Sub".to_string(),
                        items: vec![],
                    }),
                    ..Default::default()
                },
                MenuItem {
                    label: "LinkedNode".to_string(),
                    r#type: MenuItemType::Menu,
                    action: Some("other.mnu".to_string()),
                    ..Default::default()
                },
                MenuItem {
                    label: "MacroLink".to_string(),
                    r#type: MenuItemType::Command,
                    action: Some("{menu:other.mnu}".to_string()),
                    ..Default::default()
                },
                MenuItem {
                    label: "NotesNode".to_string(),
                    r#type: MenuItemType::Notebook,
                    file: Some("notes.yml".to_string()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let mut view = MenuView::new(schema, ResolvedThemeStyles::default(), false, String::new());
        let area = Rect::new(0, 0, 80, 20);
        let mut buf = Buffer::empty(area);
        view.render(area, &mut buf);

        let lines: Vec<String> = (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buf[(x, y)].symbol().chars().next().unwrap_or(' '))
                    .collect()
            })
            .collect();

        let line_for = |label: &str| {
            lines
                .iter()
                .find(|l| l.contains(label))
                .unwrap_or_else(|| panic!("Expected rendered line containing {label}"))
        };

        assert!(!line_for("PlainCmd").contains('»'));
        assert!(line_for("SubNode").contains('»'));
        assert!(line_for("LinkedNode").contains('»'));
        assert!(line_for("MacroLink").contains('»'));
        assert!(line_for("NotesNode").contains('»'));
    }
}

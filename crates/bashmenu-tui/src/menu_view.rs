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
    load_default_menu_layout, solve_window_rect, BorderSpec, GutterLayoutMode, HitMap, HitTarget,
    LayoutTemplate, SizeSpec,
};
use crate::marquee::{get_marquee_slice, MarqueeTracker};
use crate::modals::draw_box_drop_shadow;
use crate::style::ResolvedThemeStyles;
use crate::wallpaper::{composite_buffer, WallpaperCompositor};
use bashmenu_core::{
    format_icon_slot, interpolate_placeholders, t, BashMenuConfig, MacroContext, MenuItem,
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
    /// Rename selected note inside current notebook
    RenameNote(String),
    /// Delete selected note inside current notebook
    DeleteNote(String),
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
    /// Whether this navigation level represents a notebook submenu
    is_notebook: bool,
    /// Notebook source file path if this level is a notebook view
    notebook_file: Option<String>,
    /// Whether this navigation level is the root of a linked external `.mnu` file
    is_external_menu: bool,
    /// Canonical source `.mnu` file path owning this level (inherited by inline submenus)
    source_file: Option<String>,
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
    /// Whether to show shortcut keys on the help gutter
    show_shortcuts: bool,
    /// Formatted plugin output rows displayed above the help gutter
    plugin_rows: Vec<PluginDisplayRow>,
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
            notebook_file: None,
            is_external_menu: false,
            source_file: None,
        };

        let mut config = BashMenuConfig::default();
        config.settings.use_nerd_fonts = Some(use_nerd_fonts);
        let hover_duration =
            std::time::Duration::from_secs_f64(config.help_gutter_delay().max(0.0));

        let mut view = Self {
            stack: vec![initial_level],
            styles,
            use_nerd_fonts,
            status_gutter,
            show_shortcuts: true,
            plugin_rows: Vec::new(),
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
        };
        view.ensure_selectable();
        view
    }

    /// Replaces the active compiled HTML layout template.
    pub fn set_layout(&mut self, layout: LayoutTemplate) {
        self.layout = layout;
        self.hit_map.clear();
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
        self.config.settings.use_nerd_fonts = Some(self.use_nerd_fonts);
    }

    /// Update theme styles
    pub fn set_styles(&mut self, styles: ResolvedThemeStyles) {
        self.styles = styles;
    }

    /// Update nerd fonts rendering mode
    pub fn set_use_nerd_fonts(&mut self, use_nerd: bool) {
        self.use_nerd_fonts = use_nerd;
        self.config.settings.use_nerd_fonts = Some(use_nerd);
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

    /// Sets whether shortcut numbers/letters are displayed
    pub fn set_show_shortcuts(&mut self, show: bool) {
        self.show_shortcuts = show;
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
                    if let Ok(nb) = bashmenu_core::load_notebook(fp) {
                        let sub = bashmenu_core::build_notebook_submenu(fp, &nb);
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
                            notebook_file: Some(fp.clone()),
                            is_external_menu: false,
                            source_file: curr_old.source_file.clone(),
                        });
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

    /// Whether the currently displayed menu level is a notebook notes collection
    pub fn is_current_notebook(&self) -> bool {
        self.current_level().is_notebook
    }

    /// Notebook file path if currently inside a notebook
    pub fn current_notebook_file(&self) -> Option<&str> {
        self.current_level().notebook_file.as_deref()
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
            notebook_file: None,
            is_external_menu: true,
            source_file: Some(filepath),
        });
        self.ensure_selectable();
        self.marquee_tracker.reset();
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
        self.ensure_selectable();
    }

    /// Update plugin rows rendered below menu items
    pub fn set_plugin_rows(&mut self, rows: Vec<PluginDisplayRow>) {
        self.plugin_rows = rows;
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
        let status_tokens: Vec<&str> = if self.status_gutter.is_empty() {
            Vec::new()
        } else {
            self.status_gutter
                .split('|')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .collect()
        };
        let (left_gutter_w, right_gutter_w, _) =
            calculate_gutter_dimensions(area.width as usize, &status_tokens);
        let help_tokens = self.get_help_tokens();
        let help_token_refs: Vec<&str> = help_tokens.iter().map(|s| s.as_str()).collect();
        let normal_lines = wrap_spread_help_gutter(&help_token_refs, left_gutter_w, 2);
        let status_lines = wrap_gutter_tokens(&status_tokens, right_gutter_w, 2);
        let normal_rows = (normal_lines.len().max(status_lines.len())).clamp(1, 2);
        let gutter_border_y = area.y + area.height.saturating_sub(2 + normal_rows as u16);

        let row_y = content_start_y + (selected.saturating_sub(offset)) as u16;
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

    /// Move selection cursor down
    pub fn move_down(&mut self) {
        let level = self.current_level_mut();
        if level.items.is_empty() {
            return;
        }

        let orig_idx = level.selected_idx;
        let mut idx = level.selected_idx;
        while idx + 1 < level.items.len() {
            idx += 1;
            if !level.items[idx].is_divider() {
                level.selected_idx = idx;
                break;
            }
        }
        if level.selected_idx != orig_idx {
            self.marquee_tracker.reset();
        }
    }

    /// Move selection cursor up
    pub fn move_up(&mut self) {
        let level = self.current_level_mut();
        if level.items.is_empty() {
            return;
        }

        let orig_idx = level.selected_idx;
        let mut idx = level.selected_idx;
        while idx > 0 {
            idx -= 1;
            if !level.items[idx].is_divider() {
                level.selected_idx = idx;
                break;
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
        match code {
            KeyCode::Up if !has_alt && !has_ctrl => {
                self.move_up();
                MenuAction::None
            }
            KeyCode::Down if !has_alt && !has_ctrl => {
                self.move_down();
                MenuAction::None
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
            KeyCode::Enter => self.activate_selected(),
            KeyCode::Esc | KeyCode::Backspace => self.go_back(),
            KeyCode::Char('q') if !has_alt && !has_ctrl => self.go_back(),
            KeyCode::Insert if self.is_current_notebook() => {
                if let Some(fp) = self.current_notebook_file() {
                    MenuAction::NewNote(fp.to_string())
                } else {
                    MenuAction::None
                }
            }
            KeyCode::Char('n') | KeyCode::Char('N') if has_alt && self.is_current_notebook() => {
                if let Some(fp) = self.current_notebook_file() {
                    MenuAction::NewNote(fp.to_string())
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

    /// Formats a shortcut key string into a bracketed gutter badge (e.g. `[F1]`, `[CTRL+G]`).
    fn format_gutter_key(key: &str) -> String {
        let trimmed = key.trim();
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
    /// - In main menu view: renders enabled, non-leader-chord entries from
    ///   `shortcuts.yml` with `show_in_gutter: true` in their exact configured
    ///   order, followed by the configured `leader_key` hint last.
    pub fn get_help_tokens(&self) -> Vec<String> {
        if self.is_current_notebook() {
            let new_note = t!("common.gutters.new_note");
            let read = t!("common.gutters.read_note");
            let rename = t!("common.gutters.rename_note");
            let delete = t!("common.gutters.delete_note");
            let back = t!("common.gutters.back");
            return vec![
                format!("[INS]: {new_note}"),
                format!("[ENTER]: {read}"),
                format!("[ALT+M]: {rename}"),
                format!("[DEL]: {delete}"),
                format!("[ESC]: {back}"),
            ];
        }

        let mut tokens: Vec<String> = Vec::new();
        for sc in &self.shortcuts {
            if !sc.enabled || !sc.show_in_gutter || sc.leader_chord_key().is_some() {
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
                if !sc.enabled || sc.leader_chord_key().is_some() {
                    return false;
                }
                let key_norm = sc.key.trim().to_uppercase();
                if key_norm.is_empty() {
                    return false;
                }
                let key_bracket = Self::format_gutter_key(&key_norm);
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
                    MenuAction::Execute(Box::new(item))
                };
            }
        }

        // 2. Notebook contextual gutter actions
        if tok.contains("[ESC]")
            || tok.contains(": Back")
            || tok.ends_with(" Back")
            || tok.contains(&t!("common.gutters.back"))
        {
            self.go_back()
        } else if tok.contains("[ENTER]")
            || tok.contains("Select")
            || tok.contains("Read")
            || tok.contains(&t!("common.gutters.select"))
            || tok.contains(&t!("common.gutters.read_note"))
        {
            self.activate_selected()
        } else if tok.contains("[INS]")
            || tok.contains("[ALT+N]")
            || tok.contains("New Note")
            || tok.contains(&t!("common.gutters.new_note"))
        {
            MenuAction::NewNote(String::new())
        } else if tok.contains("[ALT+M]")
            || tok.contains("Rename")
            || tok.contains(&t!("common.gutters.rename_note"))
        {
            if let Some(item) = self
                .current_level()
                .items
                .get(self.current_level().selected_idx)
            {
                MenuAction::RenameNote(item.label.clone())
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
                MenuAction::DeleteNote(item.label.clone())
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
                    let status_tokens: Vec<&str> = if self.status_gutter.is_empty() {
                        Vec::new()
                    } else {
                        self.status_gutter
                            .split('|')
                            .map(|s| s.trim())
                            .filter(|s| !s.is_empty())
                            .collect()
                    };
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
                    if let Some(HitTarget::MenuItem(item_idx)) = self.hit_map.hit_test(col, row) {
                        let idx = *item_idx;
                        let level = self.current_level();
                        if idx < level.items.len() && !level.items[idx].is_divider() {
                            self.current_level_mut().selected_idx = idx;
                            return self.activate_selected();
                        }
                    }

                    // 4. Fallback geometry calculation when handle_mouse is invoked prior to render()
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
                MenuAction::NewNote(filepath)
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
                MenuAction::NewNote(filepath)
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
                MenuAction::Execute(Box::new(item))
            }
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
        let show_indicator = self.layout.has_menu_slot("indicator");
        let show_icon = self.layout.has_menu_slot("icon");
        let show_shortcut_slot = self.layout.has_menu_slot("shortcut");
        let show_label = self.layout.has_menu_slot("label");
        let show_tag = self.layout.has_menu_slot("tag");

        let b = self.effective_borders();
        let border_style = ratatui::style::Style::default().fg(self.styles.border);

        // 1. Calculate gutter dimensions and layout
        let status_tokens: Vec<&str> = if self.status_gutter.is_empty() {
            Vec::new()
        } else {
            self.status_gutter
                .split('|')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .collect()
        };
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
        let mut macro_ctx = MacroContext::new(&cfg)
            .with_allow_command_macros(self.allow_command_macros)
            .with_layout(self.layout.name.clone());
        macro_ctx.window_width = w;
        macro_ctx.screen_width = area.width as usize;
        macro_ctx.window_height = win.height as usize;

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
            let s_pad_left = s_avail.saturating_sub(s_vis) / 2;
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

        // Calculate scroll offset
        let selected = level.selected_idx;
        let mut offset = level.scroll_offset;
        if selected < offset {
            offset = selected;
        } else if selected >= offset + content_avail_h {
            offset = selected.saturating_sub(content_avail_h.saturating_sub(1));
        }
        self.current_level_mut().scroll_offset = offset;

        let level = self.current_level();
        let mut selectable_num = 0;

        // Reserve space for plugins if height permits (menu priority over plugins invariant)
        let menu_needed_h = level
            .items
            .len()
            .saturating_sub(offset)
            .min(content_avail_h);
        let remaining_h = content_avail_h.saturating_sub(menu_needed_h);
        let active_plugin_rows = if has_plugins && remaining_h > 0 && !self.plugin_rows.is_empty() {
            remaining_h.min(self.plugin_rows.len())
        } else {
            0
        };
        let menu_display_h = content_avail_h.saturating_sub(active_plugin_rows);

        let mut item_hit_rects: Vec<(Rect, usize)> = Vec::new();
        for (idx, item) in level
            .items
            .iter()
            .enumerate()
            .skip(offset)
            .take(menu_display_h)
        {
            let row_y = content_start_y + (idx - offset) as u16;
            if row_y >= gutter_border_y {
                break;
            }

            if item.is_divider() {
                let div_char = &self.styles.divider_char;
                if self.styles.divider_is_screen_width {
                    buf.set_string(win.x, row_y, &b.left_tee, border_style);
                    buf.set_string(win.x + win.width - 1, row_y, &b.right_tee, border_style);
                    let div_w = win.width.saturating_sub(2) as usize;
                    let div_line = div_char.repeat(div_w);
                    buf.set_line(
                        win.x + 1,
                        row_y,
                        &Line::from(vec![Span::styled(div_line, self.styles.divider)]),
                        div_w as u16,
                    );
                } else {
                    let div_line = div_char.repeat(avail_w);
                    buf.set_line(
                        inner_x,
                        row_y,
                        &Line::from(vec![Span::styled(div_line, self.styles.divider)]),
                        avail_w as u16,
                    );
                }
                continue;
            }

            item_hit_rects.push((Rect::new(inner_x, row_y, avail_w as u16, 1), idx));

            selectable_num += 1;
            let is_active = idx == level.selected_idx;

            let indicator_owned = if !show_indicator {
                String::new()
            } else if is_active {
                if dir == TextDir::Rtl {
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

            let icon_slot = if !show_icon {
                String::new()
            } else {
                let raw_icon = item
                    .icon
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(self.styles.default_icon.as_str());
                let resolved_icon = Some(interpolate_placeholders(raw_icon, &macro_ctx));
                let ltr_icon_slot = format_icon_slot(resolved_icon.as_deref(), self.use_nerd_fonts);
                if dir == TextDir::Rtl {
                    let trimmed = ltr_icon_slot.trim_end();
                    let pad = ltr_icon_slot.len().saturating_sub(trimmed.len());
                    format!("{}{}", " ".repeat(pad), trimmed)
                } else {
                    ltr_icon_slot
                }
            };

            let shortcut_key = if self.show_shortcuts && show_shortcut_slot {
                if selectable_num <= 9 {
                    Some(selectable_num.to_string())
                } else if selectable_num <= 35 {
                    let ch = (b'a' + (selectable_num - 10) as u8) as char;
                    Some(ch.to_string())
                } else if selectable_num <= 61 {
                    let ch = (b'A' + (selectable_num - 36) as u8) as char;
                    Some(ch.to_string())
                } else {
                    None
                }
            } else {
                None
            };
            let shortcut = match shortcut_key {
                Some(key) if dir == TextDir::Rtl => format!(" {}.", key),
                Some(key) => format!("{}. ", key),
                None => String::new(),
            };

            let item_style = if is_active {
                self.styles.highlight
            } else {
                self.styles.text
            };

            let indicator_span = if show_indicator {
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
            let icon_span = if show_icon {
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
            let raw_label = interpolate_placeholders(&item.label, &macro_ctx);
            let (raw_left_label, raw_right_bracket) = split_label_brackets(&raw_label);
            let left_label = if show_label { raw_left_label } else { "" };
            let right_bracket = if show_tag { raw_right_bracket } else { "" };
            let prefix_w = visible_text_len(indicator)
                + visible_text_len(&icon_slot)
                + visible_text_len(&shortcut);
            let is_submenu = item.r#type == MenuItemType::Submenu || item.submenu.is_some();
            let submenu_w = if is_submenu { 3 } else { 0 };
            let avail_for_content = avail_w.saturating_sub(prefix_w + submenu_w);

            let mq_char = &self.styles.marquee_char;
            let mq_gap = self.styles.marquee_gap;

            let mut content_spans: Vec<Span<'static>> = Vec::new();
            if right_bracket.is_empty() {
                let left_vis = visible_text_len(left_label);
                let text_to_parse = if is_active {
                    if left_vis > avail_for_content {
                        marquee_overflow = true;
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
                    if dir == TextDir::Rtl {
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
                            marquee_overflow = true;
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
                            marquee_overflow = true;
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
                    if dir == TextDir::Rtl {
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
                let arrow = if dir == TextDir::Rtl { "«  " } else { "  »" };
                Some(Span::styled(arrow, submenu_style))
            } else {
                None
            };

            let mut spans: Vec<Span<'static>> = Vec::new();
            if dir == TextDir::Rtl {
                // Mirror slot order (submenu -> content -> shortcut -> icon -> indicator)
                // while keeping internal BBCode spans in reading order and aligned flush-right
                if let Some(sub) = submenu_span {
                    spans.push(sub);
                }
                spans.append(&mut content_spans);
                if let Some(sc) = shortcut_span {
                    spans.push(sc);
                }
                if let Some(ic) = icon_span {
                    spans.push(ic);
                }
                if let Some(ind) = indicator_span {
                    spans.push(ind);
                }
                let used_w: usize = spans.iter().map(|s| visible_text_len(&s.content)).sum();
                let pad_start = avail_w.saturating_sub(used_w);
                if pad_start > 0 {
                    spans.insert(0, Span::styled(" ".repeat(pad_start), item_style));
                }
            } else {
                if let Some(ind) = indicator_span {
                    spans.push(ind);
                }
                if let Some(ic) = icon_span {
                    spans.push(ic);
                }
                if let Some(sc) = shortcut_span {
                    spans.push(sc);
                }
                spans.append(&mut content_spans);
                if let Some(sub) = submenu_span {
                    spans.push(sub);
                }
                // Pad remaining row width with item_style spaces so highlight extends entirely across avail_w
                let used_w: usize = spans.iter().map(|s| visible_text_len(&s.content)).sum();
                let pad_end = avail_w.saturating_sub(used_w);
                if pad_end > 0 {
                    spans.push(Span::styled(" ".repeat(pad_end), item_style));
                }
            }

            buf.set_line(inner_x, row_y, &Line::from(spans), avail_w as u16);

            // Ensure unbroken highlight bar across all cells (including wide glyph continuation cells)
            if is_active {
                if let Some(bg) = item_style.bg {
                    for x in inner_x..(inner_x + avail_w as u16) {
                        buf[(x, row_y)].bg = bg;
                    }
                }
            }
        }

        self.hit_map.push(
            Rect::new(
                inner_x,
                content_start_y,
                avail_w as u16,
                menu_display_h as u16,
            ),
            HitTarget::MenuViewport,
        );
        for (rect, idx) in item_hit_rects {
            self.hit_map.push(rect, HitTarget::MenuItem(idx));
        }

        // Render plugins pinned at the bottom of the content area
        if active_plugin_rows > 0 {
            let plugin_start_y =
                (content_start_y + content_avail_h as u16) - active_plugin_rows as u16;
            for (p_idx, prow) in self.plugin_rows.iter().take(active_plugin_rows).enumerate() {
                let py = plugin_start_y + p_idx as u16;
                self.hit_map.push(
                    Rect::new(inner_x, py, avail_w as u16, 1),
                    HitTarget::PluginRow(p_idx),
                );
                if prow.is_divider {
                    let div_char = &self.styles.divider_char;
                    if self.styles.divider_is_screen_width {
                        buf.set_string(win.x, py, &b.left_tee, border_style);
                        buf.set_string(win.x + win.width - 1, py, &b.right_tee, border_style);
                        let div_w = win.width.saturating_sub(2) as usize;
                        let div_line = div_char.repeat(div_w);
                        buf.set_line(
                            win.x + 1,
                            py,
                            &Line::from(vec![Span::styled(div_line, self.styles.divider)]),
                            div_w as u16,
                        );
                    } else {
                        let div_line = div_char.repeat(avail_w);
                        buf.set_line(
                            inner_x,
                            py,
                            &Line::from(vec![Span::styled(div_line, self.styles.divider)]),
                            avail_w as u16,
                        );
                    }
                } else {
                    let text_vis = visible_text_len(&prow.text);
                    let text_to_render = if text_vis > avail_w && avail_w > 0 {
                        marquee_overflow = true;
                        get_marquee_slice(
                            &prow.text,
                            avail_w,
                            self.marquee_tracker.offset,
                            &self.styles.marquee_char,
                            self.styles.marquee_gap,
                        )
                    } else {
                        prow.text.clone()
                    };
                    let mut spans = parse_bbcode_spans(&text_to_render, self.styles.plugin);
                    if dir == TextDir::Rtl {
                        let used_w: usize =
                            spans.iter().map(|s| visible_text_len(&s.content)).sum();
                        let pad_start = avail_w.saturating_sub(used_w);
                        if pad_start > 0 {
                            spans
                                .insert(0, Span::styled(" ".repeat(pad_start), self.styles.plugin));
                        }
                    }
                    buf.set_line(inner_x, py, &Line::from(spans), avail_w as u16);
                }
            }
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

        // 5. Render Gutter Borders and Content
        if !has_bottom_gutter {
            // Template omits both bottom gutters; menu content extends down to bot_y
        } else if !split_bottom && has_help {
            // Full-width bottom help gutter (supports vertical expansion cleanly)
            let full_bar = format!(
                "{}{}{}",
                b.gutter_left_tee,
                b.gutter_border.repeat(w.saturating_sub(2)),
                b.gutter_right_tee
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
                b.gutter_left_tee,
                b.gutter_border.repeat(w.saturating_sub(2)),
                b.gutter_right_tee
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
            buf.set_string(win.x, help_border_y, &b.gutter_left_tee, border_style);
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
                &b.left_tee,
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
                &b.gutter_right_tee,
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
                b.gutter_left_tee,
                b.gutter_border.repeat(left_seg_len),
                b.gutter_top_tee,
                b.gutter_border.repeat(right_seg_len),
                b.gutter_right_tee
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
                b.gutter_bottom_tee,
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

        // Draw optional drop shadow when layout window is inset inside terminal area
        if self.layout.body.shadow && (win.width < area.width || win.height < area.height) {
            draw_box_drop_shadow(win, area, &self.styles, buf);
        }

        // 8. Composite background wallpaper if active
        if self.framebuffer_image_mode {
            if self
                .wallpaper
                .as_ref()
                .map(|w| w.config.enabled && w.config.image.is_some())
                .unwrap_or(false)
            {
                for y in area.top()..area.bottom() {
                    for x in area.left()..area.right() {
                        let cell = &mut buf[(x, y)];
                        if cell.bg == self.styles.background {
                            cell.bg = Color::Reset;
                        }
                    }
                }
            }
        } else if let Some(compositor) = &mut self.wallpaper {
            compositor.color_tier = Some(self.styles.tier);
            if let Some(grid) = compositor.get_grid(
                area.width as usize,
                area.height as usize,
                self.styles.background,
            ) {
                composite_buffer(area, buf, grid, self.styles.background);
            }
        }
    }

    /// Returns whether the help gutter has hidden items due to width/height constraints.
    pub fn has_hidden_help_text(&self, area: Rect) -> bool {
        if !self.layout.has_help_gutter() {
            return false;
        }
        let win = self.solved_window_rect(area);
        let w = win.width as usize;
        let max_gutter_rows = self.gutter_max_rows();
        let status_tokens: Vec<&str> = if self.status_gutter.is_empty() {
            Vec::new()
        } else {
            self.status_gutter
                .split('|')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .collect()
        };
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
        let status_tokens: Vec<&str> = if self.status_gutter.is_empty() {
            Vec::new()
        } else {
            self.status_gutter
                .split('|')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .collect()
        };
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
}

//! Live preview pane rendering for ThemeEdit.

use crate::PreviewMode;
use bashmenu_core::{Align, TextDir};
use bashmenu_tui::{
    apply_buffer_tints, composite_buffer, composite_buffer_with_tints, draw_box_drop_shadow,
    load_default_menu_layout, rgb_to_xterm256, GutterLayoutMode, LayoutTemplate,
    ResolvedThemeStyles, WallpaperCompositor,
};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Widget};
use unicode_width::UnicodeWidthStr;

/// Shared layout-driven geometry for the `1:Menu` faux preview pane, keeping
/// rendering, mouse click hit-testing, and sidebar flash spans 100% in sync
/// across any HTML layout (`menu`, `menu-rtl`, `menu-compact`,
/// `menu-centered`, or custom user layouts).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuPreviewGeometry {
    /// Outer faux menu window frame inside `right_area`.
    pub win: Rect,
    /// Whether `win` is an inset floating card inside `right_area`.
    pub is_inset_card: bool,
    /// Effective reading direction (`Ltr` or `Rtl`).
    pub dir: TextDir,
    /// Whether this layout uses a full-width top status gutter and full-width
    /// bottom help gutter (`menu-top-status.html`).
    pub top_status_mode: bool,
    /// Whether this layout declares a help gutter.
    pub has_help_gutter: bool,
    /// Whether this layout declares a status gutter.
    pub has_status_gutter: bool,
    /// Whether this layout declares a plugins section.
    pub has_plugins_section: bool,
    /// Whether the menu item row declares `data-slot="indicator"`.
    pub show_indicator: bool,
    /// Whether the menu item row declares `data-slot="icon"`.
    pub show_icon: bool,
    /// Whether the menu item row declares `data-slot="shortcut"`.
    pub show_shortcut: bool,
    /// Whether the menu item row declares `data-slot="label"`.
    pub show_label: bool,
    /// Y coordinate of the top status row when `top_status_mode` is true.
    pub top_status_y: Option<u16>,
    /// Y coordinate of the top status bottom divider when `top_status_mode` is true.
    pub top_status_div_y: Option<u16>,
    /// Left X of inner content rows.
    pub inner_x: u16,
    /// Starting Y of menu item rows (row 0 = active item).
    pub content_start_y: u16,
    /// Available horizontal width for inner content rows.
    pub avail_w: u16,
    /// Available vertical rows between `content_start_y` and `gt_y`.
    pub content_avail_h: usize,
    /// Gutter top border Y row.
    pub gt_y: u16,
    /// Gutter content Y row.
    pub gy: u16,
    /// Bottom border Y row.
    pub bot_y: u16,
    /// Horizontal offset from `win.x` to the gutter vertical separator.
    pub sep_x: usize,
    /// Starting Y of pseudo-plugin block (`gt_y - 3`).
    pub plugin_start_y: u16,
    /// X span `(start, end)` for `indicator` on active row 0.
    pub indicator_x: (u16, u16),
    /// X span `(start, end)` for `default_icon` on row 2.
    pub default_icon_x: (u16, u16),
    /// X span `(start, end)` for `shortcut_key` on rows 0, 1, 2, 4.
    pub shortcut_x: (u16, u16),
    /// X span `(start, end)` for `highlight_text` on row 0.
    pub highlight_text_x: (u16, u16),
    /// X span `(start, end)` for `accent` (`»` / `«`) on row 1.
    pub accent_x: (u16, u16),
}

impl MenuPreviewGeometry {
    /// Computes exact preview geometry from `right_area` and `layout`.
    pub fn compute(right_area: Rect, layout: &LayoutTemplate, indicator_w: u16) -> Self {
        let dir = layout.effective_dir(TextDir::Ltr);
        let ind_w = indicator_w.max(2);

        // If layout defines a centered/constrained card (e.g. menu-centered.html),
        // inset it visibly inside `right_area` so the card effect is clear even
        // on narrower split-screen terminals.
        let is_inset_card =
            layout.body.max_width.is_some() && right_area.width >= 26 && right_area.height >= 12;
        let win = if is_inset_card {
            let max_w = layout.body.max_width.unwrap_or(right_area.width);
            let card_w = max_w
                .min(right_area.width.saturating_sub(8))
                .max(20.min(right_area.width.saturating_sub(2)));
            let card_h = layout
                .body
                .max_height
                .unwrap_or(right_area.height.saturating_sub(3))
                .min(right_area.height.saturating_sub(3))
                .max(9.min(right_area.height.saturating_sub(2)));
            let card_x = match layout.body.align {
                Align::Center => right_area.x + right_area.width.saturating_sub(card_w) / 2,
                Align::Right => right_area.x + right_area.width.saturating_sub(card_w + 2),
                _ => right_area.x + 2,
            };
            let card_y = right_area.y + 1 + right_area.height.saturating_sub(card_h + 2) / 2;
            Rect::new(card_x, card_y, card_w, card_h)
        } else {
            right_area
        };

        let pad_left = if layout.body.padding.left <= 1 {
            1
        } else {
            layout.body.padding.left
        };
        let pad_right = if layout.body.padding.right <= 1 {
            1
        } else {
            layout.body.padding.right
        };
        let inner_x = win.x.saturating_add(pad_left);
        let has_help_gutter = layout.has_help_gutter();
        let has_status_gutter = layout.has_status_gutter();
        let has_plugins_section = layout.has_plugins_section();
        let show_indicator = layout.has_menu_slot("indicator");
        let show_icon = layout.has_menu_slot("icon");
        let show_shortcut = layout.has_menu_slot("shortcut");
        let show_label = layout.has_menu_slot("label");
        let top_status_mode =
            has_status_gutter && layout.gutter_mode() == GutterLayoutMode::TopStatusBottomHelp;
        let has_bottom_status = has_status_gutter && !top_status_mode;
        let has_bottom_gutter = has_help_gutter || has_bottom_status;
        let (top_status_y, top_status_div_y, content_start_y) = if top_status_mode {
            (
                Some(win.y.saturating_add(1)),
                Some(win.y.saturating_add(2)),
                win.y
                    .saturating_add(3)
                    .saturating_add(layout.body.padding.top),
            )
        } else {
            (
                None,
                None,
                win.y
                    .saturating_add(1)
                    .saturating_add(layout.body.padding.top),
            )
        };
        let avail_w = win.width.saturating_sub(pad_left.saturating_add(pad_right));

        let w = win.width as usize;
        let avail_both = (w.saturating_sub(6)).max(4);
        let left_gutter_w = avail_both / 2;
        let sep_x = (left_gutter_w + 2).min(w.saturating_sub(2));

        let bot_y = win.y + win.height.saturating_sub(1);
        let gy = if has_bottom_gutter {
            bot_y.saturating_sub(1)
        } else {
            bot_y
        };
        let gt_y = if has_bottom_gutter {
            gy.saturating_sub(1)
        } else {
            bot_y
        };
        let content_avail_h = gt_y.saturating_sub(content_start_y) as usize;
        let plugin_start_y = gt_y.saturating_sub(3);

        // Compute exact token X spans for LTR vs RTL.
        let right_edge = inner_x.saturating_add(avail_w);
        let (indicator_x, default_icon_x, shortcut_x, highlight_text_x, accent_x) = match dir {
            TextDir::Ltr => (
                (inner_x, inner_x + ind_w),
                (inner_x + 2, inner_x + 6),
                (inner_x + 6, inner_x + 9),
                (inner_x + 2, (inner_x + 28).min(right_edge)),
                (inner_x + 25, (inner_x + 29).min(right_edge)),
            ),
            TextDir::Rtl => {
                // Row 0: [pad][Launch Application (18)][1. (3)][icon (4)][ind (ind_w)]
                // Row 1: [pad][«  (3)][Browse Directory (16)][2. (3)][icon (4)][  (2)]
                // Row 2: [pad][System Configuration (20)][3. (3)][icon (4)][  (2)]
                let ind_start = right_edge.saturating_sub(ind_w);
                let icon_end = right_edge.saturating_sub(2);
                let icon_start = icon_end.saturating_sub(4);
                let sc_end = icon_start;
                let sc_start = sc_end.saturating_sub(3);
                let hl_start = right_edge.saturating_sub(28).max(inner_x);
                let hl_end = right_edge.saturating_sub(2).max(hl_start);
                // Row 1 accent "«  " sits immediately left of "Browse Directory" (16 chars)
                let acc_end = sc_start.saturating_sub(16);
                let acc_start = acc_end.saturating_sub(3);
                (
                    (ind_start, right_edge),
                    (icon_start, icon_end),
                    (sc_start, sc_end),
                    (hl_start, hl_end),
                    (acc_start, acc_end),
                )
            }
        };

        Self {
            win,
            is_inset_card,
            dir,
            top_status_mode,
            has_help_gutter,
            has_status_gutter,
            has_plugins_section,
            show_indicator,
            show_icon,
            show_shortcut,
            show_label,
            top_status_y,
            top_status_div_y,
            inner_x,
            content_start_y,
            avail_w,
            content_avail_h,
            gt_y,
            gy,
            bot_y,
            sep_x,
            plugin_start_y,
            indicator_x,
            default_icon_x,
            shortcut_x,
            highlight_text_x,
            accent_x,
        }
    }
}

/// Computes `(toast_x, toast_w, [(y, h); 3])` for the 3 stacked sample toasts.
pub fn toast_preview_boxes(
    right_area: Rect,
    style: bashmenu_core::ToastStyle,
) -> (u16, u16, [(u16, u16); 3]) {
    let p_avail_w = right_area.width.saturating_sub(4);
    let toast_w = (p_avail_w.saturating_sub(6)).clamp(28, 48);
    let toast_x = right_area.x + right_area.width.saturating_sub(toast_w + 3);
    let bot_y = right_area.y + right_area.height.saturating_sub(3);

    match style {
        bashmenu_core::ToastStyle::Bar => {
            let t3_y = bot_y.saturating_sub(3);
            let t2_y = t3_y.saturating_sub(3);
            let t1_y = t2_y.saturating_sub(3);
            (toast_x, toast_w, [(t1_y, 2), (t2_y, 2), (t3_y, 2)])
        }
        bashmenu_core::ToastStyle::Framed => {
            let th = 4_u16;
            let step = 5_u16;
            let t3_y = bot_y.saturating_sub(th);
            let t2_y = t3_y.saturating_sub(step);
            let t1_y = t2_y.saturating_sub(step);
            (toast_x, toast_w, [(t1_y, th), (t2_y, th), (t3_y, th)])
        }
    }
}

/// Screen coordinates `(x_start, x_end)` of a rendered tab in the preview header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewTabSpan {
    /// Preview tab variant represented by this header segment.
    pub mode: PreviewMode,
    /// Inclusive starting terminal column (`x`).
    pub x_start: u16,
    /// Exclusive ending terminal column (`x`).
    pub x_end: u16,
    /// Formatted label rendered for this tab.
    pub label: String,
}

/// Computes all eight preview tab labels and their clickable header X ranges,
/// choosing full, short, or compact numbered labels so every tab (including
/// `8:Syntax`) fits within `right_area.width`.
pub fn preview_tab_bar_layout(right_area: Rect, active: PreviewMode) -> Vec<PreviewTabSpan> {
    let measure_tier = |tier: u8| -> u16 {
        // 4 ("┌─[ ") + sum(tab widths) + 3*(n-1) (" | ") + 3 (" ]┐")
        let mut total: u16 = 4 + 3;
        for (idx, mode) in PreviewMode::ALL.iter().copied().enumerate() {
            if idx > 0 {
                total = total.saturating_add(3);
            }
            let base: &str = match tier {
                0 => mode.tab_label(),
                1 => mode.short_label(),
                _ => match mode {
                    PreviewMode::Menu => "1",
                    PreviewMode::TextEditor => "2",
                    PreviewMode::Modals => "3",
                    PreviewMode::MenuEditor => "4",
                    PreviewMode::Toast => "5",
                    PreviewMode::ThemeEditor => "6",
                    PreviewMode::ShortcutEditor => "7",
                    PreviewMode::Syntax => "8",
                },
            };
            let w = base.width() as u16 + if mode == active { 4 } else { 0 };
            total = total.saturating_add(w);
        }
        total
    };

    let tier = if measure_tier(0) <= right_area.width {
        0
    } else if measure_tier(1) <= right_area.width {
        1
    } else {
        2
    };

    let right_limit = right_area
        .x
        .saturating_add(right_area.width.saturating_sub(1));
    let mut cur_x = right_area.x.saturating_add(4); // After "┌─[ "
    let mut tabs = Vec::with_capacity(PreviewMode::ALL.len());
    for mode in PreviewMode::ALL {
        let base = match tier {
            0 => mode.tab_label(),
            1 => mode.short_label(),
            _ => match mode {
                PreviewMode::Menu => "1",
                PreviewMode::TextEditor => "2",
                PreviewMode::Modals => "3",
                PreviewMode::MenuEditor => "4",
                PreviewMode::Toast => "5",
                PreviewMode::ThemeEditor => "6",
                PreviewMode::ShortcutEditor => "7",
                PreviewMode::Syntax => "8",
            },
        };
        let label = if mode == active {
            format!("▶ {} ◀", base)
        } else {
            base.to_string()
        };
        let width = label.width() as u16;
        let x_start = cur_x.min(right_limit);
        let x_end = cur_x.saturating_add(width).min(right_limit);
        tabs.push(PreviewTabSpan {
            mode,
            x_start,
            x_end,
            label,
        });
        cur_x = cur_x.saturating_add(width + 3); // " | " separator
    }
    tabs
}

/// Renders the preview pane for ThemeEdit across `right_area` into `buf`.
pub fn render_preview_pane(
    right_area: Rect,
    buf: &mut Buffer,
    mode: PreviewMode,
    preview_styles: &ResolvedThemeStyles,
    wp_compositor: &mut Option<WallpaperCompositor>,
) {
    render_preview_pane_with_base(
        right_area,
        buf,
        mode,
        preview_styles,
        preview_styles,
        wp_compositor,
    );
}

/// Renders the preview pane using `base_styles` as the outer canvas backdrop.
pub fn render_preview_pane_with_base(
    right_area: Rect,
    buf: &mut Buffer,
    mode: PreviewMode,
    preview_styles: &ResolvedThemeStyles,
    base_styles: &ResolvedThemeStyles,
    wp_compositor: &mut Option<WallpaperCompositor>,
) {
    render_preview_pane_with_chrome(
        right_area,
        buf,
        mode,
        preview_styles,
        base_styles,
        preview_styles,
        wp_compositor,
    );
}

/// Renders the preview pane with `chrome_styles` styling the navigable tab bar
/// header while `preview_styles` / `base_styles` render the faux preview body
/// using the compiled-in default menu layout.
pub fn render_preview_pane_with_chrome(
    right_area: Rect,
    buf: &mut Buffer,
    mode: PreviewMode,
    preview_styles: &ResolvedThemeStyles,
    base_styles: &ResolvedThemeStyles,
    chrome_styles: &ResolvedThemeStyles,
    wp_compositor: &mut Option<WallpaperCompositor>,
) {
    let default_layout = load_default_menu_layout();
    render_preview_pane_with_layout(
        right_area,
        buf,
        mode,
        preview_styles,
        base_styles,
        chrome_styles,
        wp_compositor,
        &default_layout,
    );
}

/// Computes the canvas rectangle passed to [`bashmenu_tui::MenuView::render`]
/// for the `1:Menu` preview and whether the layout renders as a floating inset card.
pub fn menu_preview_canvas(right_area: Rect, menu_layout: &LayoutTemplate) -> (Rect, bool) {
    let is_inset_card =
        menu_layout.body.max_width.is_some() || menu_layout.body.max_height.is_some();
    let menu_canvas = if is_inset_card {
        Rect::new(
            right_area.x + 1,
            right_area.y + 1,
            right_area.width.saturating_sub(2),
            right_area.height.saturating_sub(2),
        )
    } else {
        right_area
    };
    (menu_canvas, is_inset_card)
}

/// Builds the live sample [`bashmenu_tui::MenuView`] used for both rendering
/// and click-to-token hit-testing of ThemeEdit's `1:Menu` preview pane.
pub fn build_menu_preview_view(
    preview_styles: &ResolvedThemeStyles,
    menu_layout: &LayoutTemplate,
) -> bashmenu_tui::MenuView {
    use bashmenu_core::{MenuItem, MenuItemType, MenuSchema, PluginDisplayRow, ShortcutEntry};
    use bashmenu_tui::MenuView;

    let sample_schema = MenuSchema {
        title: "Main Menu".to_string(),
        items: vec![
            MenuItem {
                label: "Launch Application [Active Tag]".to_string(),
                icon: Some("\u{f135}".to_string()),
                r#type: MenuItemType::Command,
                action: Some("echo launch".to_string()),
                ..Default::default()
            },
            MenuItem {
                label: "Browse Directory".to_string(),
                icon: Some("\u{f07b}".to_string()),
                r#type: MenuItemType::Submenu,
                ..Default::default()
            },
            MenuItem {
                label: "System Configuration".to_string(),
                icon: None,
                r#type: MenuItemType::Command,
                action: Some("echo config".to_string()),
                ..Default::default()
            },
            MenuItem {
                label: "---".to_string(),
                r#type: MenuItemType::Divider,
                ..Default::default()
            },
            MenuItem {
                label: "Exit to Terminal".to_string(),
                icon: Some("\u{f08b}".to_string()),
                r#type: MenuItemType::Exit,
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    let status_text = "16:56:00 | 49079 | Host: desktop".to_string();
    let mut preview_menu = MenuView::new(sample_schema, preview_styles.clone(), true, status_text)
        .with_allow_command_macros(false)
        .with_layout(menu_layout.clone());

    preview_menu.set_show_indicator(preview_styles.display_indicators);
    preview_menu.set_show_icon(preview_styles.display_icons);
    preview_menu.set_show_shortcuts(preview_styles.display_shortcuts);
    preview_menu.set_show_dividers(preview_styles.display_dividers);

    let sample_shortcuts: Vec<ShortcutEntry> = [
        ("ENTER", "Select"),
        ("F1", "Help"),
        ("F2", "Themes"),
        ("F3", "Editor"),
        ("F4", "Edit"),
        ("F5", "Refresh"),
        ("F6", "Keys"),
        ("F7", "Gutter"),
        ("F8", "ThemeEdit"),
        ("F9", "ShortcutEdit"),
    ]
    .into_iter()
    .map(|(k, desc)| ShortcutEntry {
        key: k.to_string(),
        description: desc.to_string(),
        enabled: true,
        show_in_gutter: true,
        ..Default::default()
    })
    .collect();
    preview_menu.set_shortcuts(sample_shortcuts);
    preview_menu.set_leader_key(String::new());

    preview_menu.set_plugin_rows(vec![
        PluginDisplayRow {
            text: String::new(),
            is_divider: true,
        },
        PluginDisplayRow {
            text: " \u{f0c2}  Weather: +59°F Overcast  │  Alienware: Online".to_string(),
            is_divider: false,
        },
        PluginDisplayRow {
            text: " \u{f108}  CPU: 12%  │  Mem: 3.8G/16G  │  Pi-3B: Online".to_string(),
            is_divider: false,
        },
    ]);

    if !menu_layout.plugin_widgets().is_empty() {
        let mut sample_outputs = std::collections::HashMap::new();
        for pw in menu_layout.plugin_widgets() {
            for script in &pw.scripts {
                sample_outputs
                    .entry(script.trim().to_string())
                    .or_insert_with(|| vec![format!("[plugin: {}]", pw.id)]);
            }
        }
        preview_menu.set_plugin_outputs(sample_outputs);
    }

    preview_menu
}

/// Result of hit-testing the `1:Menu` preview pane, distinguishing a regular
/// palette token from an empty-background click inside a tintable HTML region.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuPreviewHit {
    /// Regular palette or border token hit `(token_key, row, x_start, x_end)`.
    Token(&'static str, u16, u16, u16),
    /// Empty-background hit inside a tintable HTML section `(tint_id, row, x_start, x_end)`.
    Tint(String, u16, u16, u16),
    /// Click on a `<object type="clock" />` widget `(clock_id, token_key, row, x_start, x_end)`.
    ClockWidget(String, &'static str, u16, u16, u16),
    /// Click on a `<object type="plugin" />` widget `(plugin_id, row, x_start, x_end)`.
    PluginWidget(String, u16, u16, u16),
}

/// Resolves the exact clicked theme token `(token_key, row, x_start, x_end)`
/// in the `1:Menu` preview by querying the real [`bashmenu_tui::MenuView`]
/// render regions for any HTML layout and display-flag combination.
pub fn hit_test_menu_preview(
    col: u16,
    row: u16,
    right_area: Rect,
    preview_styles: &ResolvedThemeStyles,
    menu_layout: &LayoutTemplate,
) -> Option<(&'static str, u16, u16, u16)> {
    match hit_test_menu_preview_ex(col, row, right_area, preview_styles, menu_layout)? {
        MenuPreviewHit::Token(tok, y, x0, x1) => Some((tok, y, x0, x1)),
        MenuPreviewHit::Tint(_, y, x0, x1) => Some(("background", y, x0, x1)),
        MenuPreviewHit::ClockWidget(_, tok, y, x0, x1) => Some((tok, y, x0, x1)),
        MenuPreviewHit::PluginWidget(_, y, x0, x1) => Some(("text", y, x0, x1)),
    }
}

/// Extended hit-test for the `1:Menu` preview that also resolves empty-background
/// clicks inside tintable HTML sections (`Colors -> Tinted -> <id>`).
pub fn hit_test_menu_preview_ex(
    col: u16,
    row: u16,
    right_area: Rect,
    preview_styles: &ResolvedThemeStyles,
    menu_layout: &LayoutTemplate,
) -> Option<MenuPreviewHit> {
    let (menu_canvas, is_inset_card) = menu_preview_canvas(right_area, menu_layout);

    // Handle outer preview frame top row (corners / close button / horizontal border)
    // when not an inset card, because ThemeEdit's clickable preview tab bar sits on right_area.y.
    if !is_inset_card && row == right_area.y {
        let close_x = right_area.x + right_area.width.saturating_sub(4);
        if col >= close_x && col < close_x + 3 {
            return Some(MenuPreviewHit::Token(
                "window_close_button",
                row,
                close_x,
                close_x + 3,
            ));
        }
        if col == right_area.x {
            return Some(MenuPreviewHit::Token("border_top_left", row, col, col + 1));
        }
        if col == right_area.x + right_area.width.saturating_sub(1) {
            return Some(MenuPreviewHit::Token("border_top_right", row, col, col + 1));
        }
        return Some(MenuPreviewHit::Token(
            "border_horizontal",
            row,
            right_area.x + 1,
            right_area.x + right_area.width.saturating_sub(1),
        ));
    }

    if is_inset_card
        && (col < menu_canvas.x
            || col >= menu_canvas.x + menu_canvas.width
            || row < menu_canvas.y
            || row >= menu_canvas.y + menu_canvas.height)
    {
        return Some(MenuPreviewHit::Token(
            "background",
            row,
            right_area.x + 1,
            right_area.x + right_area.width.saturating_sub(1),
        ));
    }

    let mut preview_menu =
        build_menu_preview_view(preview_styles, menu_layout).with_token_region_recording(true);
    let mut scratch = Buffer::empty(menu_canvas);
    preview_menu.render(menu_canvas, &mut scratch);

    let tok_hit = preview_menu
        .token_regions()
        .iter()
        .rev()
        .find(|(r, _)| col >= r.x && col < r.x + r.width && row >= r.y && row < r.y + r.height)
        .map(|(r, tok)| (*tok, r.x, r.x + r.width));

    let cell_is_empty_bg = col >= menu_canvas.x
        && col < menu_canvas.x + menu_canvas.width
        && row >= menu_canvas.y
        && row < menu_canvas.y + menu_canvas.height
        && scratch[(col, row)].symbol().trim().is_empty();

    match tok_hit {
        Some((tok, x0, x1)) => {
            let is_non_bg_overlay = matches!(
                tok,
                "highlight"
                    | "highlight_text"
                    | "border_horizontal"
                    | "border_vertical"
                    | "border_top_left"
                    | "border_top_right"
                    | "border_bottom_left"
                    | "border_bottom_right"
                    | "left_tee"
                    | "right_tee"
                    | "window_close_button"
                    | "scrollbar"
                    | "divider"
                    | "title"
                    | "gutter"
                    | "help_text"
            );
            // Only treat whitespace inside `text` spans as empty background if it lies
            // outside the rendered non-space glyph bounds on that row, so spaces between
            // words in a menu label still select `text`.
            let inside_glyph_bounds = if cell_is_empty_bg && tok == "text" {
                let c_start = x0.max(menu_canvas.x);
                let c_end = x1.min(menu_canvas.x + menu_canvas.width);
                let has_left =
                    (c_start..col).any(|c| !scratch[(c, row)].symbol().trim().is_empty());
                let has_right = (col.saturating_add(1)..c_end)
                    .any(|c| !scratch[(c, row)].symbol().trim().is_empty());
                has_left && has_right
            } else {
                false
            };
            if tok == "background"
                || (cell_is_empty_bg && !is_non_bg_overlay && !inside_glyph_bounds)
            {
                if let Some((r, id)) =
                    preview_menu.tint_hit_regions().iter().rev().find(|(r, _)| {
                        col >= r.x && col < r.x + r.width && row >= r.y && row < r.y + r.height
                    })
                {
                    return Some(MenuPreviewHit::Tint(id.clone(), row, r.x, r.x + r.width));
                }
            }
            let is_frame_chrome = matches!(
                tok,
                "border_horizontal"
                    | "border_vertical"
                    | "border_top_left"
                    | "border_top_right"
                    | "border_bottom_left"
                    | "border_bottom_right"
                    | "left_tee"
                    | "right_tee"
                    | "window_close_button"
                    | "scrollbar"
            );
            if !is_frame_chrome {
                match preview_menu.hit_map().hit_test(col, row) {
                    Some(bashmenu_tui::HitTarget::ClockWidget(cid)) => {
                        return Some(MenuPreviewHit::ClockWidget(cid.clone(), tok, row, x0, x1));
                    }
                    Some(bashmenu_tui::HitTarget::PluginWidget(pid)) => {
                        return Some(MenuPreviewHit::PluginWidget(pid.clone(), row, x0, x1));
                    }
                    _ => {}
                }
            }
            Some(MenuPreviewHit::Token(tok, row, x0, x1))
        }
        None => None,
    }
}

/// Bundle of active HTML [`LayoutTemplate`]s used by `themeedit`'s live preview
/// tabs so each preview renders using that program's real HTML layout solver.
#[derive(Debug, Clone)]
pub struct PreviewLayouts {
    /// Active `bashmenu` main menu layout (`1:Menu` and `5:Toasts` backdrop).
    pub menu: LayoutTemplate,
    /// Active `bashedit` layout (`2:Editor`).
    pub bashedit: LayoutTemplate,
    /// Active `menuedit` shell layout (`4:MenuEdit`).
    pub menuedit: LayoutTemplate,
    /// Active `menuedit` inspector sub-layout (`4:MenuEdit` inspector pane).
    pub menuedit_inspector: LayoutTemplate,
    /// Active `themeedit` layout (`6:ThemeEdit`).
    pub themeedit: LayoutTemplate,
    /// Active `shortcutedit` layout (`7:Shortcuts`).
    pub shortcutedit: LayoutTemplate,
    /// Active universal modal layout (`3:Modals`).
    pub modal: LayoutTemplate,
}

impl Default for PreviewLayouts {
    fn default() -> Self {
        Self {
            menu: bashmenu_tui::load_default_menu_layout(),
            bashedit: bashmenu_tui::load_default_bashedit_layout(),
            menuedit: bashmenu_tui::load_default_menuedit_layout(),
            menuedit_inspector: bashmenu_tui::load_default_menuedit_inspector_layout(),
            themeedit: bashmenu_tui::load_default_themeedit_layout(),
            shortcutedit: bashmenu_tui::load_default_shortcutedit_layout(),
            modal: bashmenu_tui::load_default_modal_layout_kind(
                bashmenu_tui::ModalLayoutKind::Universal,
            ),
        }
    }
}

/// Renders the preview pane with an explicit compiled HTML [`LayoutTemplate`]
/// applied to `PreviewMode::Menu` and default layouts for the other tabs.
#[allow(clippy::too_many_arguments)]
pub fn render_preview_pane_with_layout(
    right_area: Rect,
    buf: &mut Buffer,
    mode: PreviewMode,
    preview_styles: &ResolvedThemeStyles,
    base_styles: &ResolvedThemeStyles,
    chrome_styles: &ResolvedThemeStyles,
    wp_compositor: &mut Option<WallpaperCompositor>,
    menu_layout: &LayoutTemplate,
) {
    let layouts = PreviewLayouts {
        menu: menu_layout.clone(),
        ..PreviewLayouts::default()
    };
    render_preview_pane_with_layouts(
        right_area,
        buf,
        mode,
        preview_styles,
        base_styles,
        chrome_styles,
        wp_compositor,
        &layouts,
    );
}

/// Renders the preview pane using the active HTML [`LayoutTemplate`] for each
/// program's live preview tab (`1:Menu`, `2:Editor`, `4:MenuEdit`, `5:Toasts`,
/// `6:ThemeEdit`, and `7:Shortcuts`).
#[allow(clippy::too_many_arguments)]
pub fn render_preview_pane_with_layouts(
    right_area: Rect,
    buf: &mut Buffer,
    mode: PreviewMode,
    preview_styles: &ResolvedThemeStyles,
    base_styles: &ResolvedThemeStyles,
    chrome_styles: &ResolvedThemeStyles,
    wp_compositor: &mut Option<WallpaperCompositor>,
    layouts: &PreviewLayouts,
) {
    let menu_layout = &layouts.menu;
    let locale_dir = bashmenu_core::active_locale_dir();
    if right_area.width < 10 || right_area.height < 6 {
        return;
    }

    let tabs = preview_tab_bar_layout(right_area, mode);
    let canvas_styles = if mode == PreviewMode::Toast {
        base_styles
    } else {
        preview_styles
    };

    let mut title_spans = Vec::with_capacity(tabs.len() * 2 + 3);
    title_spans.push(Span::styled("─", Style::default().fg(canvas_styles.border)));
    title_spans.push(Span::styled("[ ", chrome_styles.title));
    for (idx, tab) in tabs.iter().enumerate() {
        if idx > 0 {
            title_spans.push(Span::styled(" | ", chrome_styles.title));
        }
        let tab_style = if tab.mode == mode {
            chrome_styles.selected_tab.add_modifier(Modifier::BOLD)
        } else {
            chrome_styles.unselected_tab
        };
        title_spans.push(Span::styled(tab.label.clone(), tab_style));
    }
    title_spans.push(Span::styled(" ]", chrome_styles.title));

    let preview_block = Block::default()
        .borders(Borders::ALL)
        .title(Line::from(title_spans))
        .border_style(Style::default().fg(canvas_styles.border))
        .style(Style::default().bg(canvas_styles.background));
    preview_block.render(right_area, buf);

    let p_inner_x = right_area.x + 2;
    let p_inner_y = right_area.y + 2;
    let p_avail_w = right_area.width.saturating_sub(4);
    let p_avail_h = right_area.height.saturating_sub(4);

    match mode {
        PreviewMode::Menu => {
            let (menu_canvas, is_inset_card) = menu_preview_canvas(right_area, menu_layout);

            // Save the top tab-bar row (right_area.y) rendered by `preview_block` so
            // full-pane MenuView rendering never clobbers the clickable preview tabs.
            let saved_tab_row: Vec<ratatui::buffer::Cell> = (right_area.x
                ..right_area.x + right_area.width)
                .map(|x| buf[(x, right_area.y)].clone())
                .collect();

            let has_wp = wp_compositor.is_some();
            let mut preview_menu =
                build_menu_preview_view(preview_styles, menu_layout).with_defer_tints(has_wp);
            preview_menu.render(menu_canvas, buf);

            if !is_inset_card {
                // Restore the clickable tab bar on right_area.y while keeping the
                // layout's outer left/right top corners intact.
                for (i, cell) in saved_tab_row.into_iter().enumerate() {
                    if i > 0 && i + 1 < right_area.width as usize {
                        buf[(right_area.x + i as u16, right_area.y)] = cell;
                    }
                }
            }

            // Wallpaper overlay (with live section tint regions)
            let inner_bounds = Rect::new(
                right_area.x + 1,
                right_area.y + 1,
                right_area.width.saturating_sub(2),
                right_area.height.saturating_sub(2),
            );
            if let Some(comp) = wp_compositor {
                if let Some(grid) = comp.get_grid(
                    right_area.width as usize,
                    right_area.height as usize,
                    preview_styles.background,
                ) {
                    composite_buffer_with_tints(
                        inner_bounds,
                        buf,
                        grid,
                        preview_styles.background,
                        preview_menu.tint_regions(),
                        preview_styles.tier,
                    );
                } else {
                    apply_buffer_tints(
                        inner_bounds,
                        buf,
                        preview_menu.tint_regions(),
                        preview_styles.background,
                        preview_styles.tier,
                    );
                }
            }
        }
        PreviewMode::TextEditor => {
            let be_canvas = Rect::new(
                p_inner_x,
                right_area.y + 1,
                p_avail_w,
                right_area.height.saturating_sub(2),
            );
            let geom = bashmenu_tui::solve_bashedit_layout(
                be_canvas,
                &layouts.bashedit,
                locale_dir,
                true,
                true,
                18,
            );

            // Render any custom HTML sections / extra sibling <td> cells
            bashmenu_tui::render_extra_layout_items(
                &geom.extra_items,
                geom.dir,
                preview_styles,
                buf,
            );

            // 0. Optional Header Row
            if let Some(hdr) = geom.header_rect {
                let title = "BashEdit - bashmenu.yml";
                let hdr_w = hdr.width as usize;
                let clipped: String = title.chars().take(hdr_w).collect();
                let pad = hdr_w.saturating_sub(clipped.chars().count()) / 2;
                buf.set_string(
                    hdr.x + pad as u16,
                    hdr.y,
                    &clipped,
                    preview_styles.title.add_modifier(Modifier::BOLD),
                );
            }

            // 1. Tab Bar
            if let Some(tabs_r) = geom.tabs_rect {
                let tab_line = Line::from(vec![
                    Span::styled(
                        " [bashmenu.yml*] ",
                        preview_styles.selected_tab.add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(" [notes.yml] ", preview_styles.unselected_tab),
                    Span::styled(" [+] ", preview_styles.accent),
                ]);
                buf.set_line(tabs_r.x, tabs_r.y, &tab_line, tabs_r.width);
            }

            // 2. Editor Text Content with Line Numbers, Whitespace, Selection, and Ruler
            let sample_lines: [(&str, Vec<Span>); 7] = [
                (
                    " 1 │ ",
                    vec![Span::styled("theme: \"dracula\"", preview_styles.text)],
                ),
                (
                    " 2 │ ",
                    vec![Span::styled("terminal:", preview_styles.text)],
                ),
                (
                    " 3 │ ",
                    vec![
                        Span::styled("··", preview_styles.whitespace),
                        Span::styled("alt_buffer: true", preview_styles.highlight),
                    ],
                ),
                (
                    " 4 │ ",
                    vec![
                        Span::styled("··", preview_styles.whitespace),
                        Span::styled("show_whitespace: ", preview_styles.text),
                        Span::styled("true", preview_styles.selection),
                    ],
                ),
                (" 5 │ ", vec![Span::styled("menu:", preview_styles.text)]),
                (
                    " 6 │ ",
                    vec![
                        Span::styled("··", preview_styles.whitespace),
                        Span::styled(
                            "preferred_width_pct: 90  # 80-col ruler",
                            preview_styles.text,
                        ),
                    ],
                ),
                (" ~ │ ", vec![Span::styled("", preview_styles.text)]),
            ];

            let canvas_r = geom.canvas_rect;
            for (row, (ln_txt, spans)) in sample_lines.into_iter().enumerate() {
                let y = canvas_r.y + row as u16;
                if y >= canvas_r.y + canvas_r.height {
                    break;
                }
                if let Some(ln_r) = geom.line_numbers_rect {
                    if y >= ln_r.y && y < ln_r.y + ln_r.height {
                        let clipped_ln: String = ln_txt.chars().take(ln_r.width as usize).collect();
                        buf.set_string(ln_r.x, y, &clipped_ln, preview_styles.line_numbers);
                    }
                }
                if canvas_r.width > 0 {
                    buf.set_line(canvas_r.x, y, &Line::from(spans), canvas_r.width);
                }
            }

            // 2b. Vertical 80-Column Ruler preview behind text
            if canvas_r.width > 2 && canvas_r.height > 0 {
                let ruler_x = canvas_r.x + 35u16.min(canvas_r.width.saturating_sub(2));
                if ruler_x > canvas_r.x && ruler_x < canvas_r.x + canvas_r.width {
                    let ruler_style = preview_styles.column_ruler;
                    let ruler_bg = ruler_style
                        .bg
                        .filter(|&c| c != Color::Reset)
                        .or_else(|| ruler_style.fg.filter(|&c| c != Color::Reset));
                    for y in canvas_r.y..canvas_r.y + canvas_r.height {
                        let cell = &mut buf[(ruler_x, y)];
                        let sym = cell.symbol().trim();
                        if sym.is_empty() {
                            let mut st = ruler_style;
                            if st.bg.is_none() || st.bg == Some(Color::Reset) {
                                st = st.bg(preview_styles.background);
                            }
                            cell.set_symbol("│");
                            cell.set_style(st);
                        } else if let Some(bg) = ruler_bg {
                            cell.set_bg(bg);
                        }
                    }
                }
            }

            // 3. Bottom Divider above Help Gutter
            if let Some(div_r) = geom.divider_rect {
                let div_ch = geom
                    .divider_char
                    .as_deref()
                    .filter(|s| !s.is_empty() && !s.contains("{theme.divider.char}"))
                    .unwrap_or("─");
                buf.set_string(
                    div_r.x,
                    div_r.y,
                    div_ch.repeat(div_r.width as usize),
                    preview_styles.divider,
                );
            }

            // 4. Help Gutter / Legend
            if let Some(help_r) = geom.help_rect {
                let r1_items = [
                    "F1 Help",
                    "F2 WS",
                    "F5 Macros",
                    "F6 MD",
                    "F7 Num",
                    "F9 Wrap",
                    "F10 Spell",
                ];
                let r2_items = [
                    "F12 Fix",
                    "^N Tab",
                    "^O Open",
                    "^S Save",
                    "^F Find",
                    "Alt+| Ruler",
                    "^Q Exit",
                ];
                if help_r.height >= 1 {
                    let (line_r1, _) =
                        bashmenu_tui::spread_gutter_line_layout(&r1_items, help_r.width as usize);
                    buf.set_string(
                        help_r.x,
                        help_r.y,
                        " ".repeat(help_r.width as usize),
                        preview_styles.footer,
                    );
                    let clipped_r1: String = line_r1.chars().take(help_r.width as usize).collect();
                    buf.set_string(help_r.x, help_r.y, &clipped_r1, preview_styles.help_text);
                }
                if help_r.height >= 2 {
                    let (line_r2, _) =
                        bashmenu_tui::spread_gutter_line_layout(&r2_items, help_r.width as usize);
                    buf.set_string(
                        help_r.x,
                        help_r.y + 1,
                        " ".repeat(help_r.width as usize),
                        preview_styles.footer,
                    );
                    let clipped_r2: String = line_r2.chars().take(help_r.width as usize).collect();
                    buf.set_string(
                        help_r.x,
                        help_r.y + 1,
                        &clipped_r2,
                        preview_styles.help_text,
                    );
                }
            }

            // 5. Status Gutter (position + badges)
            if let Some(pos_r) = geom.position_rect {
                let pos_str = " Line 3/6, Col 12 ";
                let pos_clipped: String = pos_str.chars().take(pos_r.width as usize).collect();
                buf.set_string(pos_r.x, pos_r.y, &pos_clipped, preview_styles.text);
            }
            if let Some(bdg_r) = geom.badges_rect {
                let badges: [(&str, Style); 4] = [
                    ("SYN", preview_styles.accent.add_modifier(Modifier::BOLD)),
                    ("IND", preview_styles.accent.add_modifier(Modifier::BOLD)),
                    ("WS", preview_styles.gutter.add_modifier(Modifier::DIM)),
                    (
                        "MOD",
                        Style::default()
                            .fg(preview_styles.toast_warning)
                            .add_modifier(Modifier::BOLD),
                    ),
                ];
                let total_badges_w: u16 = 17; // "SYN  IND  WS  MOD"
                if bdg_r.width >= total_badges_w {
                    let mut bx = (bdg_r.x + bdg_r.width)
                        .saturating_sub(total_badges_w + 1)
                        .max(bdg_r.x);
                    for (idx, (label, style)) in badges.iter().enumerate() {
                        if idx > 0 {
                            bx = bx.saturating_add(2);
                        }
                        buf.set_string(bx, bdg_r.y, label, *style);
                        bx = bx.saturating_add(label.len() as u16);
                    }
                }
            }
        }
        PreviewMode::Modals => {
            // Wallpaper background overlay
            if let Some(comp) = wp_compositor {
                if let Some(grid) = comp.get_grid(
                    right_area.width as usize,
                    right_area.height as usize,
                    preview_styles.background,
                ) {
                    let inner_bounds = Rect::new(
                        right_area.x + 1,
                        right_area.y + 1,
                        right_area.width.saturating_sub(2),
                        right_area.height.saturating_sub(2),
                    );
                    composite_buffer(inner_bounds, buf, grid, preview_styles.background);
                }
            }

            // Modal dialog box centered within preview area, driven by active modal.html
            let mod_w = (p_avail_w.saturating_sub(4)).clamp(32, 50);
            let mod_h = 12_u16.min(p_avail_h);
            let mod_x = p_inner_x + (p_avail_w.saturating_sub(mod_w)) / 2;
            let mod_y = p_inner_y + (p_avail_h.saturating_sub(mod_h)) / 2;
            let mod_rect = Rect::new(mod_x, mod_y, mod_w, mod_h);

            let modal_flags = bashmenu_tui::ModalEvalFlags::default()
                .with_flag("has_buttons", true)
                .with_flag("has_divider", true)
                .with_flag("has_footer", true)
                .with_wrapped_text("footer", "[ENTER]: Confirm | [ESC]: Cancel");
            let m_geom = bashmenu_tui::solve_modal_layout_slots(
                mod_rect,
                &layouts.modal,
                locale_dir,
                &modal_flags,
            );
            let win_r = m_geom.window_rect;

            // Modal Drop Shadow clipped to inner preview area
            if m_geom.body_shadow {
                let inner_bounds = Rect::new(
                    right_area.x + 1,
                    right_area.y + 1,
                    right_area.width.saturating_sub(2),
                    right_area.height.saturating_sub(2),
                );
                draw_box_drop_shadow(inner_bounds, win_r, preview_styles, buf);
            }

            // Clear modal dialog area so wallpaper doesn't bleed through dialog interior
            for cy in win_r.y..(win_r.y + win_r.height) {
                for cx in win_r.x..(win_r.x + win_r.width) {
                    buf[(cx, cy)]
                        .set_char(' ')
                        .set_style(Style::default().bg(preview_styles.background));
                }
            }

            if !matches!(m_geom.body_border, bashmenu_tui::BorderSpec::None) {
                let modal_border_style = Style::default().fg(preview_styles.border);
                let modal_block = Block::default()
                    .borders(Borders::ALL)
                    .title(Line::from(vec![
                        Span::styled("─", modal_border_style),
                        Span::styled("[ Confirmation Dialog ]", preview_styles.title),
                    ]))
                    .border_style(modal_border_style)
                    .style(Style::default().bg(preview_styles.background));
                modal_block.render(win_r, buf);

                // Modal Close Button [X]
                let mut close_btn_style = preview_styles.window_close_button;
                if close_btn_style.bg.is_none() || close_btn_style.bg == Some(Color::Reset) {
                    close_btn_style = close_btn_style.bg(preview_styles.background);
                }
                if win_r.width >= 6 {
                    buf.set_string(win_r.x + win_r.width - 4, win_r.y, "[X]", close_btn_style);
                }
            }

            // Render any extra HTML sections / nested tables / sibling <td> cells in modal.html
            bashmenu_tui::render_extra_layout_items_in_window(
                &m_geom.extra_items,
                m_geom.dir,
                Some(win_r),
                m_geom.body_border,
                preview_styles,
                buf,
            );

            // Body slot: sample prompt text + focused & unfocused input widgets
            let body_r = m_geom.slot("modal-body").unwrap_or(m_geom.inner_rect);
            let b_w = body_r.width as usize;
            let top_off: u16 = if body_r.height >= 6 { 1 } else { 0 };
            if body_r.y + top_off < body_r.bottom() {
                let s: String = "Are you sure you want to proceed?"
                    .chars()
                    .take(b_w)
                    .collect();
                buf.set_string(body_r.x, body_r.y + top_off, &s, preview_styles.text);
            }
            if body_r.y + top_off + 1 < body_r.bottom() {
                let s: String = "All pending changes will be saved."
                    .chars()
                    .take(b_w)
                    .collect();
                buf.set_string(body_r.x, body_r.y + top_off + 1, &s, preview_styles.text);
            }

            // Focused faux text input box
            if body_r.y + top_off + 2 < body_r.bottom() && b_w >= 4 {
                let focused_demo = "Example text field";
                let padded_focused = format!(
                    " {:<width$}",
                    focused_demo
                        .chars()
                        .take(b_w.saturating_sub(1))
                        .collect::<String>(),
                    width = b_w.saturating_sub(1)
                );
                buf.set_string(
                    body_r.x,
                    body_r.y + top_off + 2,
                    &padded_focused,
                    preview_styles.input_box,
                );
            }

            // Unfocused faux text input box
            if body_r.y + top_off + 3 < body_r.bottom() && b_w >= 4 {
                let unfocused_demo = "Unfocused field";
                let padded_unfocused = if preview_styles.use_unfocused_input_brackets && b_w >= 2 {
                    let inner_w = b_w - 2;
                    format!(
                        "[{:<width$}]",
                        unfocused_demo.chars().take(inner_w).collect::<String>(),
                        width = inner_w
                    )
                } else {
                    format!(
                        " {:<width$}",
                        unfocused_demo
                            .chars()
                            .take(b_w.saturating_sub(1))
                            .collect::<String>(),
                        width = b_w.saturating_sub(1)
                    )
                };
                buf.set_string(
                    body_r.x,
                    body_r.y + top_off + 3,
                    &padded_unfocused,
                    preview_styles.input_box_unfocused,
                );
            }

            // Action Buttons: [ Yes ]  [ No ]  [ Cancel ] inside solved modal-buttons slot
            if let Some(btn_r) = m_geom.slot("modal-buttons") {
                let yes_btn = "[ Yes ]";
                let no_btn = "[ No ]";
                let cancel_btn = "[ Cancel ]";
                let bx = btn_r.x + 1;
                if bx + 7 <= btn_r.right() {
                    buf.set_string(
                        bx,
                        btn_r.y,
                        yes_btn,
                        preview_styles.modal_yes_button.add_modifier(Modifier::BOLD),
                    );
                }
                if bx + 9 + 6 <= btn_r.right() {
                    buf.set_string(bx + 9, btn_r.y, no_btn, preview_styles.modal_no_button);
                }
                if bx + 17 + 10 <= btn_r.right() {
                    buf.set_string(
                        bx + 17,
                        btn_r.y,
                        cancel_btn,
                        preview_styles.modal_cancel_button,
                    );
                }
            }

            // Modal Gutter Divider(s) from modal.html
            for (div_r, hr, tok) in &m_geom.dividers {
                bashmenu_tui::render_hr_divider(
                    *div_r,
                    hr,
                    Some(win_r),
                    m_geom.body_border,
                    tok.as_deref(),
                    preview_styles,
                    buf,
                );
            }

            // Modal Help Gutter Text inside solved modal-footer slot
            if let Some(f_r) = m_geom.slot("modal-footer") {
                let m_help = "[ENTER]: Confirm | [ESC]: Cancel";
                let clipped_h: String = m_help.chars().take(f_r.width as usize).collect();
                buf.set_string(f_r.x, f_r.y, &clipped_h, preview_styles.help_text);
                let m_stat = "[F1]: Help";
                if f_r.width >= 34 {
                    buf.set_string(
                        f_r.right().saturating_sub(m_stat.len() as u16),
                        f_r.y,
                        m_stat,
                        preview_styles.gutter,
                    );
                }
            }

            // Scrollbar indicator on right border
            if win_r.width >= 4 && win_r.height >= 7 {
                let sb_st = preview_styles.scrollbar;
                buf.set_string(win_r.x + win_r.width - 1, win_r.y + 3, "▲", sb_st);
                buf.set_string(win_r.x + win_r.width - 1, win_r.y + 4, "█", sb_st);
                buf.set_string(win_r.x + win_r.width - 1, win_r.y + 5, "▼", sb_st);
            }
        }
        PreviewMode::MenuEditor => {
            // Layout-driven Visual Menu Editor preview (uses active menuedit.html + inspector src)
            // Align menuedit.html's outer <body border="theme"> with right_area so its inner
            // panes and footer sit cleanly inside right_area without double-bordering.
            let geom = bashmenu_tui::solve_menuedit_layout(
                right_area,
                &layouts.menuedit,
                locale_dir,
                false,
            );
            let tree_rect = geom.tree_rect;
            let insp_rect = geom.inspector_rect;

            // Render any custom HTML sections / nested tables / extra sibling <td> cells
            let me_dir = layouts.menuedit.effective_dir(locale_dir);
            bashmenu_tui::render_extra_layout_items(&geom.extra_items, me_dir, preview_styles, buf);

            // Left Panel: Tree with interior borders in inner_border style
            let inner_border_style = Style::default().fg(preview_styles.inner_border);
            if tree_rect.width >= 3 && tree_rect.height >= 3 {
                let tree_block = Block::default()
                    .borders(Borders::ALL)
                    .title(Line::from(vec![
                        Span::styled("─", inner_border_style),
                        Span::styled("[ Menu Structure ]", preview_styles.title),
                    ]))
                    .border_style(inner_border_style);
                tree_block.render(tree_rect, buf);

                let t_x = tree_rect.x + 1;
                let mut t_y = tree_rect.y + 1;
                let max_y = tree_rect.y + tree_rect.height.saturating_sub(1);
                let inner_w = tree_rect.width.saturating_sub(2) as usize;

                if t_y < max_y {
                    let s: String = "▼ [MNU] Main Menu".chars().take(inner_w).collect();
                    buf.set_string(t_x, t_y, &s, preview_styles.title);
                    t_y += 1;
                }
                if t_y < max_y {
                    let s: String = "  ├─▶ [SUB] Applications".chars().take(inner_w).collect();
                    buf.set_string(t_x, t_y, &s, preview_styles.text);
                    t_y += 1;
                }
                if t_y < max_y {
                    let tree_text: String =
                        "  │ └─• [CMD] Terminal".chars().take(inner_w).collect();
                    let padded = format!("{:<width$}", tree_text, width = inner_w);
                    buf.set_string(t_x, t_y, &padded, preview_styles.highlight);
                    if let Some(bg) = preview_styles.highlight.bg {
                        for x in t_x..(t_x + inner_w as u16) {
                            buf[(x, t_y)].bg = bg;
                        }
                    }
                    t_y += 1;
                }
                if t_y < max_y {
                    let s: String = "  ├─• [CMD] File Manager".chars().take(inner_w).collect();
                    buf.set_string(t_x, t_y, &s, preview_styles.text);
                    t_y += 1;
                }
                if t_y < max_y {
                    let s: String = "  └─• [SUB] Settings".chars().take(inner_w).collect();
                    buf.set_string(t_x, t_y, &s, preview_styles.text);
                }
            }

            // Right Panel: Property Inspector driven by menuedit-inspector.html
            if insp_rect.width >= 3 && insp_rect.height >= 3 {
                let insp_block = Block::default()
                    .borders(Borders::ALL)
                    .title(Line::from(vec![
                        Span::styled("───", inner_border_style),
                        Span::styled("[ Property Inspector ]", preview_styles.title),
                    ]))
                    .border_style(inner_border_style);
                insp_block.render(insp_rect, buf);

                let insp_inner = Rect::new(
                    insp_rect.x + 1,
                    insp_rect.y + 1,
                    insp_rect.width.saturating_sub(2),
                    insp_rect.height.saturating_sub(2),
                );
                let insp_geom = bashmenu_tui::solve_menuedit_inspector_layout(
                    insp_inner,
                    &layouts.menuedit_inspector,
                    locale_dir,
                    true,
                    4,
                );
                bashmenu_tui::render_extra_layout_items(
                    &insp_geom.extra_items,
                    insp_geom.dir,
                    preview_styles,
                    buf,
                );

                if insp_rect.width > 4 && insp_rect.height > 2 {
                    let prop_r = insp_geom.properties_rect;
                    let r_x = prop_r
                        .x
                        .saturating_add(1)
                        .min(insp_rect.right().saturating_sub(1));
                    let r_w = prop_r.width.saturating_sub(1) as usize;
                    let mut r_y = prop_r.y;
                    let max_y =
                        (prop_r.y + prop_r.height).min(insp_rect.bottom().saturating_sub(1));

                    let props: [(&str, Style); 4] = [
                        ("Title:  [ Terminal ]", preview_styles.accent),
                        ("Icon:   [ \u{f120} ]", preview_styles.text),
                        ("Action: [ alacritty ]", preview_styles.shortcut_key),
                        ("Type:   [ command ]", preview_styles.accent),
                    ];
                    for (txt, st) in props {
                        if r_y >= max_y {
                            break;
                        }
                        let clipped: String = txt.chars().take(r_w).collect();
                        buf.set_string(r_x, r_y, &clipped, st);
                        r_y += 1;
                    }
                    r_y += 1;
                    if r_y < insp_rect.bottom().saturating_sub(1) && r_w > 12 {
                        let btn_save = " [ Save ] ";
                        let btn_del = " [ Delete ] ";
                        buf.set_string(
                            r_x,
                            r_y,
                            btn_save,
                            preview_styles.accent.add_modifier(Modifier::BOLD),
                        );
                        if r_x + btn_save.len() as u16 + 2 + btn_del.len() as u16
                            <= insp_rect.right().saturating_sub(1)
                        {
                            buf.set_string(
                                r_x + btn_save.len() as u16 + 2,
                                r_y,
                                btn_del,
                                preview_styles.window_close_button,
                            );
                        }
                    }
                }
            }

            // Footer help gutter
            if let Some(f_rect) = geom.footer_rect {
                let f_y = f_rect.y + f_rect.height.saturating_sub(1);
                let footer_line = Line::from(vec![
                    Span::styled("[F1] ", preview_styles.shortcut_key),
                    Span::styled("Help  ", preview_styles.help_text),
                    Span::styled("[s] ", preview_styles.shortcut_key),
                    Span::styled("Save  ", preview_styles.help_text),
                    Span::styled("[ESC] ", preview_styles.shortcut_key),
                    Span::styled("Exit", preview_styles.help_text),
                ]);
                buf.set_line(f_rect.x, f_y, &footer_line, f_rect.width);
            }
        }
        PreviewMode::Toast => {
            // Wallpaper background overlay
            if let Some(comp) = wp_compositor {
                if let Some(grid) = comp.get_grid(
                    right_area.width as usize,
                    right_area.height as usize,
                    canvas_styles.background,
                ) {
                    let inner_bounds = Rect::new(
                        right_area.x + 1,
                        right_area.y + 1,
                        right_area.width.saturating_sub(2),
                        right_area.height.saturating_sub(2),
                    );
                    composite_buffer(inner_bounds, buf, grid, canvas_styles.background);
                }
            }

            let bg_color = match preview_styles.background {
                Color::Reset => Color::Rgb(52, 63, 73),
                c => c,
            };

            // Title banner
            let title_bg = canvas_styles.background;
            buf.set_string(
                p_inner_x,
                p_inner_y,
                "▶ Toast Notification Stacking & Accent Styles",
                preview_styles.title.bg(title_bg),
            );
            buf.set_string(
                p_inner_x,
                p_inner_y + 1,
                "Click any toast accent bar or text to customize color and glyphs",
                preview_styles.help_text.bg(title_bg),
            );

            let bar_glyph = &preview_styles.toast_bar_char;
            let (toast_x, toast_w, boxes) =
                toast_preview_boxes(right_area, preview_styles.toast_style);
            let text_style = Style::default()
                .fg(preview_styles.text.fg.unwrap_or(Color::White))
                .bg(bg_color);
            let bg_only = Style::default().bg(bg_color);

            let samples = [
                (
                    boxes[0],
                    preview_styles.toast_info,
                    "Information",
                    "Saved configuration to disk",
                ),
                (
                    boxes[1],
                    preview_styles.toast_warning,
                    "Warning",
                    "High memory consumption (88%)",
                ),
                (
                    boxes[2],
                    preview_styles.toast_error,
                    "Error",
                    "Connection failed on port 8080",
                ),
            ];

            if preview_styles.toast_style == bashmenu_core::ToastStyle::Framed {
                let horiz = "─".repeat(toast_w.saturating_sub(2) as usize);
                let inner_blank = " ".repeat(toast_w.saturating_sub(2) as usize);
                let content_max = toast_w.saturating_sub(4) as usize;

                for ((ty, th), sev_color, title, msg) in samples {
                    let b_style = Style::default().fg(sev_color).bg(bg_color);
                    let t_style = b_style.add_modifier(Modifier::BOLD);
                    let right_x = toast_x + toast_w.saturating_sub(1);

                    // Top border
                    buf.set_string(toast_x, ty, format!("╓{}┐", horiz), b_style);
                    // Interior rows (blank padding + borders)
                    for row_y in (ty + 1)..(ty + th.saturating_sub(1)) {
                        buf.set_string(toast_x, row_y, "║", b_style);
                        buf.set_string(toast_x + 1, row_y, &inner_blank, bg_only);
                        buf.set_string(right_x, row_y, "│", b_style);
                    }
                    // Title & message rows directly inside top/bottom borders
                    let title_y = ty + 1;
                    let msg_y = ty + 2;
                    let clip_title: String = title.chars().take(content_max).collect();
                    let clip_msg: String = msg.chars().take(content_max).collect();
                    buf.set_string(toast_x + 2, title_y, clip_title, t_style);
                    buf.set_string(toast_x + 2, msg_y, clip_msg, text_style);
                    // Bottom border
                    buf.set_string(
                        toast_x,
                        ty + th.saturating_sub(1),
                        format!("╙{}┘", horiz),
                        b_style,
                    );
                }
            } else {
                for ((ty, _th), sev_color, title, msg) in samples {
                    let t_style = Style::default().fg(sev_color).bg(bg_color);
                    for dx in 0..toast_w {
                        buf[(toast_x + dx, ty)].set_char(' ').set_style(bg_only);
                        buf[(toast_x + dx, ty + 1)].set_char(' ').set_style(bg_only);
                    }
                    buf.set_string(toast_x, ty, bar_glyph, t_style);
                    buf.set_string(toast_x + 2, ty, title, t_style.add_modifier(Modifier::BOLD));
                    buf.set_string(toast_x, ty + 1, bar_glyph, t_style);
                    buf.set_string(toast_x + 2, ty + 1, msg, text_style);
                }
            }

            // Bottom configuration summary footer
            let summary_y = right_area.y + right_area.height - 2;
            let summary_txt = format!(
                "Style: '{}'  Bar: '{}'  [Enter: Toggle / Pick]",
                preview_styles.toast_style.display_label(),
                preview_styles.toast_bar_char
            );
            let summary_style = preview_styles.gutter.bg(title_bg);
            buf.set_string(p_inner_x, summary_y, summary_txt, summary_style);
        }
        PreviewMode::ThemeEditor => {
            render_theme_editor_preview(
                right_area,
                buf,
                preview_styles,
                wp_compositor,
                &layouts.themeedit,
            );
        }
        PreviewMode::ShortcutEditor => {
            render_shortcut_editor_preview(right_area, buf, preview_styles, &layouts.shortcutedit);
        }
        PreviewMode::Syntax => {
            render_syntax_preview(right_area, buf, preview_styles);
        }
    }
}

/// Canonical `(text, syntax_token_key)` segments for each row of the `8:Syntax` preview.
/// Shared by rendering, mouse click hit-testing, and sidebar token flash spans so they stay 100% aligned.
pub const SYNTAX_PREVIEW_ROWS: &[&[(&str, Option<&str>)]] = &[
    &[(
        "// Single-line comment: Rust & Markdown preview",
        Some("comment"),
    )],
    &[("/* Multi-line block comment", Some("comment"))],
    &[(" * demonstrating syntax token colors */", Some("comment"))],
    &[("#[derive(Debug)]", Some("attribute"))],
    &[
        ("pub", Some("keyword")),
        (" ", None),
        ("struct", Some("keyword")),
        (" ", None),
        ("Config", Some("type_name")),
        (" ", None),
        ("{", Some("punctuation")),
        (" ", None),
        ("retries", Some("variable")),
        (":", Some("punctuation")),
        (" ", None),
        ("usize", Some("type_name")),
        (" ", None),
        ("}", Some("punctuation")),
    ],
    &[
        ("fn", Some("keyword")),
        (" ", None),
        ("greet", Some("function")),
        ("(", Some("punctuation")),
        ("name", Some("variable")),
        (":", Some("punctuation")),
        (" ", None),
        ("&", Some("operator")),
        ("str", Some("type_name")),
        (")", Some("punctuation")),
        (" ", None),
        ("->", Some("operator")),
        (" ", None),
        ("bool", Some("type_name")),
        (" ", None),
        ("{", Some("punctuation")),
    ],
    &[
        ("    ", None),
        ("let", Some("keyword")),
        (" ", None),
        ("msg", Some("variable")),
        (" ", None),
        ("=", Some("operator")),
        (" ", None),
        ("\"Hello, BashMenu!\"", Some("string")),
        (";", Some("punctuation")),
    ],
    &[
        ("    ", None),
        ("let", Some("keyword")),
        (" ", None),
        ("count", Some("variable")),
        (" ", None),
        ("=", Some("operator")),
        (" ", None),
        ("42", Some("number")),
        (";", Some("punctuation")),
        (" ", None),
        ("return", Some("keyword")),
        (" ", None),
        ("true", Some("constant")),
        (";", Some("punctuation")),
    ],
    &[("}", Some("punctuation"))],
    &[],
    &[("# Markdown Heading 1", Some("heading"))],
    &[("## Heading 2", Some("heading_2"))],
    &[("### Heading 3", Some("heading_3"))],
    &[
        ("Plain text", Some("text")),
        (", ", Some("punctuation")),
        ("**Bold**", Some("emphasis")),
        (", ", Some("punctuation")),
        ("*Italic*", Some("emphasis")),
        (", ", Some("punctuation")),
        ("`inline_code()`", Some("code")),
    ],
    &[
        ("-", Some("keyword")),
        (" ", None),
        ("Bullet item", Some("text")),
        ("  ", None),
        ("1.", Some("keyword")),
        (" ", None),
        ("Ordered", Some("text")),
        ("  ", None),
        ("---", Some("punctuation")),
    ],
    &[
        ("> Quoted note", Some("quote")),
        ("  ", None),
        (
            "[BashMenu](https://github.com/HappyAmos/bashmenu-rs)",
            Some("link"),
        ),
    ],
    &[
        ("|", Some("punctuation")),
        (" Header A ", Some("heading")),
        ("|", Some("punctuation")),
        (" Header B ", Some("heading")),
        ("|", Some("punctuation")),
    ],
    &[("| :--- | :--- |", Some("punctuation"))],
    &[
        ("|", Some("punctuation")),
        (" ", None),
        ("plain", Some("text")),
        ("    ", None),
        ("|", Some("punctuation")),
        (" ", None),
        ("`code`", Some("code")),
        ("   ", None),
        ("|", Some("punctuation")),
    ],
    &[("```sh", Some("punctuation"))],
    &[
        ("echo", Some("function")),
        (" ", None),
        ("\"Hello from fenced code\"", Some("string")),
    ],
    &[("```", Some("punctuation"))],
    &[],
    &[("<!-- HTML layout preview -->", Some("comment"))],
    &[
        ("<", Some("punctuation")),
        ("tbody", Some("attribute")),
        (" ", None),
        ("id", Some("attribute")),
        ("=", Some("punctuation")),
        ("\"menu\"", Some("string")),
        (" ", None),
        ("scroll", Some("attribute")),
        ("=", Some("punctuation")),
        ("\"horizontal-carousel\"", Some("string")),
        (">", Some("punctuation")),
    ],
    &[
        ("  ", None),
        ("<", Some("punctuation")),
        ("td", Some("attribute")),
        (" ", None),
        ("data-slot", Some("attribute")),
        ("=", Some("punctuation")),
        ("\"label\"", Some("string")),
        (">", Some("punctuation")),
        ("BashMenu", Some("text")),
        ("</", Some("punctuation")),
        ("td", Some("attribute")),
        (">", Some("punctuation")),
    ],
    &[
        ("</", Some("punctuation")),
        ("tbody", Some("attribute")),
        (">", Some("punctuation")),
    ],
];

/// Hit-tests `(col, row)` against the exact token segment columns in `SYNTAX_PREVIEW_ROWS`.
pub fn hit_test_syntax_preview(
    col: u16,
    row: u16,
    p_inner_x: u16,
    p_inner_y: u16,
    p_avail_w: u16,
) -> Option<(&'static str, u16, u16, u16)> {
    if row < p_inner_y || col < p_inner_x {
        return None;
    }
    let rel_row = (row - p_inner_y) as usize;
    let segments = SYNTAX_PREVIEW_ROWS.get(rel_row)?;
    let max_x = p_inner_x + p_avail_w;
    let mut x = p_inner_x;
    for &(text, tok_opt) in *segments {
        if x >= max_x {
            break;
        }
        let rem = (max_x - x) as usize;
        let seg_w = text.chars().take(rem).count() as u16;
        let seg_end = x.saturating_add(seg_w);
        if col >= x && col < seg_end {
            return tok_opt.map(|tok| (tok, row, x, seg_end));
        }
        x = seg_end;
    }
    None
}

/// Returns every `(row, start_x, end_x)` span in `SYNTAX_PREVIEW_ROWS` matching `token_key`.
pub fn syntax_preview_token_spans(
    token_key: &str,
    p_inner_x: u16,
    p_inner_y: u16,
    p_avail_w: u16,
) -> Vec<(u16, u16, u16)> {
    let mut spans = Vec::new();
    let max_x = p_inner_x + p_avail_w;
    for (row_idx, segments) in SYNTAX_PREVIEW_ROWS.iter().enumerate() {
        let y = p_inner_y + row_idx as u16;
        let mut x = p_inner_x;
        for &(text, tok_opt) in *segments {
            if x >= max_x {
                break;
            }
            let rem = (max_x - x) as usize;
            let seg_w = text.chars().take(rem).count() as u16;
            let seg_end = x.saturating_add(seg_w);
            if tok_opt == Some(token_key) && seg_end > x {
                spans.push((y, x, seg_end));
            }
            x = seg_end;
        }
    }
    spans
}

/// Renders a live syntax-highlighting preview demonstrating both code and Markdown tokens.
fn render_syntax_preview(right_area: Rect, buf: &mut Buffer, preview_styles: &ResolvedThemeStyles) {
    let p_inner_x = right_area.x + 2;
    let p_inner_y = right_area.y + 2;
    let p_avail_w = right_area.width.saturating_sub(4) as usize;
    let p_avail_h = right_area.height.saturating_sub(4) as usize;
    let bg = preview_styles.background;
    let syn = &preview_styles.syntax;
    let with_bg = |st: Style| {
        if st.bg.is_none() || st.bg == Some(Color::Reset) {
            st.bg(bg)
        } else {
            st
        }
    };
    let style_for = |tok: Option<&str>| match tok {
        Some("text") => with_bg(syn.plain),
        Some("comment") => with_bg(syn.comment).add_modifier(Modifier::ITALIC | Modifier::DIM),
        Some("keyword") => with_bg(syn.keyword).add_modifier(Modifier::BOLD),
        Some("type_name") => with_bg(syn.type_name),
        Some("function") => with_bg(syn.function),
        Some("string") => with_bg(syn.string),
        Some("number") => with_bg(syn.number),
        Some("constant") => with_bg(syn.constant),
        Some("variable") => with_bg(syn.variable),
        Some("operator") => with_bg(syn.operator),
        Some("attribute") => with_bg(syn.attribute),
        Some("heading") => with_bg(syn.heading).add_modifier(Modifier::BOLD),
        Some("heading_2") => with_bg(syn.heading_2).add_modifier(Modifier::BOLD),
        Some("heading_3") => with_bg(syn.heading_3).add_modifier(Modifier::BOLD),
        Some("emphasis") => with_bg(syn.emphasis).add_modifier(Modifier::BOLD),
        Some("code") => with_bg(syn.code),
        Some("link") => with_bg(syn.link).add_modifier(Modifier::UNDERLINED),
        Some("quote") => with_bg(syn.quote).add_modifier(Modifier::ITALIC),
        Some("punctuation") => with_bg(syn.punctuation),
        _ => with_bg(preview_styles.text),
    };

    for (idx, segments) in SYNTAX_PREVIEW_ROWS.iter().enumerate() {
        if idx >= p_avail_h {
            break;
        }
        let y = p_inner_y + idx as u16;
        let mut x = p_inner_x;
        let max_x = p_inner_x + p_avail_w as u16;
        for &(text, tok_opt) in *segments {
            if x >= max_x {
                break;
            }
            let rem = (max_x - x) as usize;
            let truncated: String = text.chars().take(rem).collect();
            let w = truncated.chars().count() as u16;
            buf.set_string(x, y, &truncated, style_for(tok_opt));
            x = x.saturating_add(w);
        }
    }
}

/// Sample theme name rendered in the miniature `6:ThemeEdit` faux preview.
pub const THEME_EDITOR_SAMPLE_NAME: &str = "dayscape";

/// Screen coordinates `(x_start, x_end)` of a faux tab rendered inside the
/// `6:ThemeEdit` miniature preview pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FauxTabSpan {
    /// Tab label rendered in the faux tab bar (e.g. `"1:Menu"`).
    pub label: &'static str,
    /// Whether this faux tab is styled as the active/selected tab.
    pub is_selected: bool,
    /// Inclusive starting terminal column (`x`).
    pub x_start: u16,
    /// Exclusive ending terminal column (`x`).
    pub x_end: u16,
}

/// Shared geometry for the miniature `6:ThemeEdit` faux preview so rendering,
/// mouse click hit-testing, and sidebar token flash spans stay 100% aligned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeEditorPreviewLayout {
    /// Outer miniature ThemeEdit window frame (`┌─[ ThemeEdit: dayscape ]─...─[X]┐`).
    pub faux_win: Rect,
    /// Inclusive start X of `[ ThemeEdit: dayscape ]` on `faux_win.y`.
    pub faux_title_x: u16,
    /// Exclusive end X of `[ ThemeEdit: dayscape ]` on `faux_win.y`.
    pub faux_title_end: u16,
    /// Inclusive start X of `[X]` on `faux_win.y` (width 3), if space permits.
    pub close_x: Option<u16>,
    /// Whether there is enough space to render the split left/right panes.
    pub has_split: bool,
    /// Row containing `Theme: [ dayscape ... ]`.
    pub input_row_y: u16,
    /// Inclusive start X of `"Theme: "` label.
    pub theme_label_x: u16,
    /// Exclusive end X of `"Theme: "` label.
    pub theme_label_end: u16,
    /// Inclusive start X of `[ dayscape ... ]` input box.
    pub input_box_x: u16,
    /// Exclusive end X of `[ dayscape ... ]` input box.
    pub input_box_end: u16,
    /// Inclusive start X of `"dayscape"` text inside the input box.
    pub input_text_x: u16,
    /// Exclusive end X of `"dayscape"` text inside the input box.
    pub input_text_end: u16,
    /// Left `[ Tokens ]` box rectangle.
    pub tree_rect: Rect,
    /// Inclusive start X of `[ Tokens ]` on `tree_rect.y`.
    pub tree_title_x: u16,
    /// Exclusive end X of `[ Tokens ]` on `tree_rect.y`.
    pub tree_title_end: u16,
    /// Right faux preview container carrying the `[ 1:Menu | 2:Editor | 3:Modals ]` tab bar.
    pub tabs_rect: Rect,
    /// Rendered faux tabs on `tabs_rect.y`.
    pub faux_tabs: Vec<FauxTabSpan>,
    /// Inclusive start X of the `[ ... ]` faux tab bar bracket span on `tabs_rect.y`.
    pub tabs_bracket_x: u16,
    /// Exclusive end X of the `[ ... ]` faux tab bar bracket span on `tabs_rect.y`.
    pub tabs_bracket_end: u16,
    /// Whether there is enough space inside `tabs_rect` for the miniature `[ Main Menu ]` pane.
    pub has_sample: bool,
    /// Miniature `[ Main Menu ]` box nested inside `tabs_rect`.
    pub sample_rect: Rect,
    /// Inclusive start X of `[ Main Menu ]` on `sample_rect.y`.
    pub sample_title_x: u16,
    /// Exclusive end X of `[ Main Menu ]` on `sample_rect.y`.
    pub sample_title_end: u16,
    /// Whether the miniature Main Menu has room for its bottom help/status gutter.
    pub has_sample_gutter: bool,
    /// Row of the miniature Main Menu's bottom gutter (`F1 Help` | `12:00`).
    pub sample_gutter_y: u16,
    /// Row of the miniature Main Menu's gutter top divider.
    pub sample_div_y: u16,
    /// Exclusive bottom Y for miniature Main Menu item rows.
    pub sample_menu_max_y: u16,
    /// Column of the vertical gutter separator inside the miniature Main Menu.
    pub sample_sep_col: u16,
    /// Bottom divider row above the preview footer.
    pub div_y: u16,
    /// Bottom help footer row of the preview pane.
    pub footer_y: u16,
}

/// Computes the exact geometry for the `6:ThemeEdit` faux preview within
/// `right_area` using the default `themeedit.html` layout.
pub fn theme_editor_preview_layout(right_area: Rect) -> ThemeEditorPreviewLayout {
    let default_layout = bashmenu_tui::load_default_themeedit_layout();
    theme_editor_preview_layout_with_template(right_area, &default_layout)
}

/// Computes the exact geometry for the `6:ThemeEdit` faux preview within
/// `right_area` from an active HTML `themeedit` [`LayoutTemplate`].
pub fn theme_editor_preview_layout_with_template(
    right_area: Rect,
    themeedit_layout: &LayoutTemplate,
) -> ThemeEditorPreviewLayout {
    let p_inner_x = right_area.x + 2;
    let p_inner_y = right_area.y + 2;
    let p_avail_w = right_area.width.saturating_sub(4);

    let bot_y = right_area.y + right_area.height.saturating_sub(1);
    let footer_y = bot_y.saturating_sub(1);
    let div_y = footer_y.saturating_sub(1);
    let body_h = div_y.saturating_sub(p_inner_y);

    let te_canvas = Rect::new(p_inner_x, p_inner_y, p_avail_w, body_h);
    let geom = bashmenu_tui::solve_themeedit_layout(
        te_canvas,
        themeedit_layout,
        bashmenu_core::active_locale_dir(),
        false,
    );

    let faux_win = geom.window_rect;
    let close_x = if faux_win.width >= 8 {
        Some(faux_win.right().saturating_sub(4))
    } else {
        None
    };
    let faux_title_x = faux_win.x + 2;
    let title_limit = close_x
        .map(|cx| cx.saturating_sub(1))
        .unwrap_or_else(|| faux_win.right().saturating_sub(1));
    let faux_title_len = format!("[ ThemeEdit: {} ]", THEME_EDITOR_SAMPLE_NAME).width() as u16;
    let faux_title_end = (faux_title_x + faux_title_len).min(title_limit);

    let sidebar = geom.sidebar_rect;
    let preview = geom.preview_rect;
    let left_w = if sidebar.x + sidebar.width == preview.x && sidebar.width > 8 {
        sidebar.width.saturating_sub(1)
    } else {
        sidebar.width
    };
    let has_split =
        faux_win.height >= 6 && sidebar.height >= 4 && left_w >= 8 && preview.width >= 12;

    let input_row_y = sidebar.y;
    let theme_label_x = sidebar.x;
    let theme_label_end = (sidebar.x + 7).min(sidebar.x + left_w); // "Theme: "
    let input_box_x = theme_label_end;
    let input_box_w = left_w.saturating_sub(7);
    let input_box_end = input_box_x + input_box_w;
    let input_text_x = input_box_x.saturating_add(2).min(input_box_end);
    let input_text_limit = input_box_end.saturating_sub(2).max(input_text_x);
    let input_text_end =
        (input_text_x + THEME_EDITOR_SAMPLE_NAME.len() as u16).min(input_text_limit);

    let tree_rect = Rect::new(
        sidebar.x,
        sidebar.y + 1,
        left_w,
        sidebar.height.saturating_sub(1),
    );
    let tree_title_x = tree_rect.x + 2;
    let tree_title_end = (tree_title_x + 10).min(tree_rect.right().saturating_sub(1)); // "[ Tokens ]"

    let tabs_rect = preview;
    let tabs_bracket_x = tabs_rect.x + 2;
    let tab_defs: [(&'static str, bool); 3] = if tabs_rect.width >= 36 {
        [("1:Menu", true), ("2:Editor", false), ("3:Modals", false)]
    } else {
        [("1:Mnu", true), ("2:Edt", false), ("3:Mdl", false)]
    };
    let tab_max_x = tabs_rect.right().saturating_sub(3); // Leave room for " ]┐"
    let mut faux_tabs = Vec::with_capacity(tab_defs.len());
    let mut cur_x = tabs_rect.x + 4; // After "┌─[ "
    for (idx, &(label, is_selected)) in tab_defs.iter().enumerate() {
        let sep_w: u16 = if idx > 0 { 3 } else { 0 }; // " | "
        let lbl_w = label.width() as u16;
        let tab_start = cur_x.saturating_add(sep_w);
        let tab_end = tab_start.saturating_add(lbl_w);
        if tab_end > tab_max_x {
            break;
        }
        faux_tabs.push(FauxTabSpan {
            label,
            is_selected,
            x_start: tab_start,
            x_end: tab_end,
        });
        cur_x = tab_end;
    }
    let tabs_bracket_end = if faux_tabs.is_empty() {
        tabs_bracket_x
    } else {
        cur_x
            .saturating_add(2)
            .min(tabs_rect.right().saturating_sub(1))
    };

    let sample_rect = Rect::new(
        tabs_rect.x + 1,
        tabs_rect.y + 1,
        tabs_rect.width.saturating_sub(2),
        tabs_rect.height.saturating_sub(2),
    );
    let has_sample = has_split && sample_rect.width >= 8 && sample_rect.height >= 4;
    let sample_title_x = sample_rect.x + 2;
    let sample_title_end = (sample_title_x + 13).min(sample_rect.right().saturating_sub(1)); // "[ Main Menu ]"

    let sx = sample_rect.x + 1;
    let sw = sample_rect.width.saturating_sub(2);
    let sy = sample_rect.y + 1;
    let smax = sample_rect.bottom().saturating_sub(1);
    let has_sample_gutter = has_sample && smax >= sy + 3 && sw >= 6;
    let sample_gutter_y = smax.saturating_sub(1);
    let sample_div_y = sample_gutter_y.saturating_sub(1);
    let sample_menu_max_y = if has_sample_gutter {
        sample_div_y
    } else {
        smax
    };
    let sample_sep_col = sx + sw / 2;

    ThemeEditorPreviewLayout {
        faux_win,
        faux_title_x,
        faux_title_end,
        close_x,
        has_split,
        input_row_y,
        theme_label_x,
        theme_label_end,
        input_box_x,
        input_box_end,
        input_text_x,
        input_text_end,
        tree_rect,
        tree_title_x,
        tree_title_end,
        tabs_rect,
        faux_tabs,
        tabs_bracket_x,
        tabs_bracket_end,
        has_sample,
        sample_rect,
        sample_title_x,
        sample_title_end,
        has_sample_gutter,
        sample_gutter_y,
        sample_div_y,
        sample_menu_max_y,
        sample_sep_col,
        div_y,
        footer_y,
    }
}

/// Renders a miniature Theme Editor split-pane mockup showcasing ThemeEdit tokens
/// using the active HTML `themeedit` layout.
fn render_theme_editor_preview(
    right_area: Rect,
    buf: &mut Buffer,
    preview_styles: &ResolvedThemeStyles,
    wp_compositor: &mut Option<WallpaperCompositor>,
    themeedit_layout: &LayoutTemplate,
) {
    let p_inner_x = right_area.x + 2;
    let p_avail_w = right_area.width.saturating_sub(4);
    let b = &preview_styles.borders;
    let border_style = Style::default().fg(preview_styles.border);
    let layout = theme_editor_preview_layout_with_template(right_area, themeedit_layout);
    let te_geom = bashmenu_tui::solve_themeedit_layout(
        layout.faux_win,
        themeedit_layout,
        bashmenu_core::active_locale_dir(),
        false,
    );

    if layout.faux_win.width >= 8 && layout.faux_win.height >= 3 {
        let faux_title = format!("[ ThemeEdit: {} ]", THEME_EDITOR_SAMPLE_NAME);
        Block::default()
            .borders(Borders::ALL)
            .title(Line::from(vec![
                Span::styled("─", border_style),
                Span::styled(faux_title, preview_styles.title),
            ]))
            .border_style(border_style)
            .style(Style::default().bg(preview_styles.background))
            .render(layout.faux_win, buf);

        if let Some(close_x) = layout.close_x {
            let mut close_st = preview_styles.window_close_button;
            if close_st.bg.is_none() || close_st.bg == Some(Color::Reset) {
                close_st = close_st.bg(preview_styles.background);
            }
            buf.set_string(close_x, layout.faux_win.y, "[X]", close_st);
        }
    }

    // Render any custom HTML sections / nested tables / extra sibling <td> cells
    bashmenu_tui::render_extra_layout_items(&te_geom.extra_items, te_geom.dir, preview_styles, buf);

    if layout.has_split {
        // 1. Left panel top row: Theme name label + faux input box
        buf.set_string(
            layout.theme_label_x,
            layout.input_row_y,
            "Theme: ",
            preview_styles.title.add_modifier(Modifier::BOLD),
        );
        let input_box_w = layout.input_box_end.saturating_sub(layout.input_box_x);
        if input_box_w >= 4 {
            let inner_text_w = input_box_w.saturating_sub(4) as usize;
            let clipped_name: String = THEME_EDITOR_SAMPLE_NAME
                .chars()
                .take(inner_text_w)
                .collect();
            let padded = format!("[ {:<w$} ]", clipped_name, w = inner_text_w);
            buf.set_string(
                layout.input_box_x,
                layout.input_row_y,
                &padded,
                preview_styles.input_box,
            );
        }

        // 2. Left panel token tree box (inner border)
        let inner_border_style = Style::default().fg(preview_styles.inner_border);
        let tree_rect = layout.tree_rect;
        if tree_rect.height >= 3 {
            Block::default()
                .borders(Borders::ALL)
                .title(Line::from(vec![
                    Span::styled("─", inner_border_style),
                    Span::styled("[ Tokens ]", preview_styles.title),
                ]))
                .border_style(inner_border_style)
                .style(Style::default().bg(preview_styles.background))
                .render(tree_rect, buf);

            // Tree rows matching real ThemeEdit collapsible category dropdowns
            let cat_style = preview_styles.accent.add_modifier(Modifier::BOLD);
            let rows: [(&str, Style); 7] = [
                ("▾ Theme:", cat_style),
                ("▾ Colors:", cat_style),
                ("  Background    Color 234", preview_styles.text),
                ("▶ Text Color    Color 255", preview_styles.highlight),
                ("  Help Text     Inherit", preview_styles.text),
                ("  Divider       Color 81", preview_styles.text),
                ("▸ Borders:", cat_style),
            ];
            for (idx, (txt, st)) in rows.iter().enumerate() {
                let y = tree_rect.y + 1 + idx as u16;
                if y >= tree_rect.bottom().saturating_sub(1) {
                    break;
                }
                let inner_w = tree_rect.width.saturating_sub(2) as usize;
                let clipped = format!(
                    "{:<w$}",
                    txt.chars().take(inner_w).collect::<String>(),
                    w = inner_w
                );
                buf.set_string(tree_rect.x + 1, y, &clipped, *st);
            }

            // Scrollbar thumb inside tree right border
            if tree_rect.height > 4 {
                buf[(tree_rect.right() - 1, tree_rect.y + 2)]
                    .set_char('█')
                    .set_style(preview_styles.scrollbar);
            }
        }

        // 3. Right panel faux preview frame with miniature tab bar (inner border)
        let tabs_rect = layout.tabs_rect;
        let mut tab_title_spans = Vec::with_capacity(layout.faux_tabs.len() * 2 + 3);
        tab_title_spans.push(Span::styled("─", inner_border_style));
        if !layout.faux_tabs.is_empty() {
            tab_title_spans.push(Span::styled("[ ", preview_styles.title));
            for (idx, tab) in layout.faux_tabs.iter().enumerate() {
                if idx > 0 {
                    tab_title_spans.push(Span::styled(" | ", preview_styles.title));
                }
                let tab_style = if tab.is_selected {
                    preview_styles.selected_tab.add_modifier(Modifier::BOLD)
                } else {
                    preview_styles.unselected_tab
                };
                tab_title_spans.push(Span::styled(tab.label, tab_style));
            }
            tab_title_spans.push(Span::styled(" ]", preview_styles.title));
        }
        Block::default()
            .borders(Borders::ALL)
            .title(Line::from(tab_title_spans))
            .border_style(inner_border_style)
            .style(Style::default().bg(preview_styles.background))
            .render(tabs_rect, buf);

        // 4. Nested miniature Main Menu inside the faux preview pane (inner border)
        if layout.has_sample {
            let sample_rect = layout.sample_rect;
            Block::default()
                .borders(Borders::ALL)
                .title(Line::from(vec![
                    Span::styled("─", inner_border_style),
                    Span::styled("[ Main Menu ]", preview_styles.title),
                ]))
                .border_style(inner_border_style)
                .style(Style::default().bg(preview_styles.background))
                .render(sample_rect, buf);

            let sx = sample_rect.x + 1;
            let sw = sample_rect.width.saturating_sub(2) as usize;
            let sy = sample_rect.y + 1;
            let menu_max_y = layout.sample_menu_max_y;

            if sy < menu_max_y && sw > 0 {
                let active_row = format!(
                    "{:<w$}",
                    "► 1. Terminal".chars().take(sw).collect::<String>(),
                    w = sw
                );
                buf.set_string(sx, sy, &active_row, preview_styles.highlight);
            }
            if sy + 1 < menu_max_y && sw > 0 {
                let line = Line::from(vec![
                    Span::styled("  ", preview_styles.text),
                    Span::styled("2.", preview_styles.shortcut_key),
                    Span::styled(" Files ", preview_styles.text),
                    Span::styled("»", preview_styles.accent),
                ]);
                buf.set_line(sx, sy + 1, &line, sw as u16);
            }
            if sy + 2 < menu_max_y && sw > 0 {
                buf.set_string(sx, sy + 2, "─".repeat(sw), preview_styles.divider);
            }
            if sy + 3 < menu_max_y && sw > 0 {
                let line = Line::from(vec![
                    Span::styled("  ", preview_styles.text),
                    Span::styled("3.", preview_styles.shortcut_key),
                    Span::styled(" Settings", preview_styles.text),
                ]);
                buf.set_line(sx, sy + 3, &line, sw as u16);
            }
            if layout.has_sample_gutter {
                let s_div_y = layout.sample_div_y;
                let s_gutter_y = layout.sample_gutter_y;
                let sep_col = layout.sample_sep_col;
                let sep_offset = sep_col.saturating_sub(sx) as usize;
                buf.set_string(
                    sample_rect.x,
                    s_div_y,
                    &b.gutter_left_tee,
                    inner_border_style,
                );
                buf.set_string(
                    sample_rect.right() - 1,
                    s_div_y,
                    &b.gutter_right_tee,
                    inner_border_style,
                );
                buf.set_string(sx, s_div_y, "─".repeat(sw), inner_border_style);
                buf.set_string(sep_col, s_div_y, &b.gutter_top_tee, inner_border_style);
                buf.set_string(sep_col, s_gutter_y, &b.gutter_separator, inner_border_style);
                buf.set_string(
                    sep_col,
                    sample_rect.bottom() - 1,
                    &b.gutter_bottom_tee,
                    inner_border_style,
                );

                // Bottom-left help gutter
                let left_clip: String = "F1 Help".chars().take(sep_offset).collect();
                buf.set_string(sx, s_gutter_y, &left_clip, preview_styles.help_text);

                // Bottom-right status gutter (right-aligned)
                let right_w_avail = sw.saturating_sub(sep_offset + 1);
                if right_w_avail > 0 {
                    let status_str = "12:00";
                    let right_clip: String = status_str.chars().take(right_w_avail).collect();
                    let right_x =
                        sep_col + 1 + right_w_avail.saturating_sub(right_clip.len()) as u16;
                    buf.set_string(right_x, s_gutter_y, &right_clip, preview_styles.gutter);
                }
            }

            // Composite background wallpaper scaled to fit inside the miniature Main Menu pane
            if let Some(comp) = wp_compositor {
                let inner_sample = Rect::new(
                    sample_rect.x + 1,
                    sample_rect.y + 1,
                    sample_rect.width.saturating_sub(2),
                    sample_rect.height.saturating_sub(2),
                );
                if inner_sample.width > 0 && inner_sample.height > 0 {
                    if let Some(grid) = comp.get_grid(
                        inner_sample.width as usize,
                        inner_sample.height as usize,
                        preview_styles.background,
                    ) {
                        composite_buffer(inner_sample, buf, grid, preview_styles.background);
                    }
                }
            }
        }
    }

    // Divider & Footer bar
    buf.set_string(
        right_area.x,
        layout.div_y,
        &b.border_vertical_left,
        border_style,
    );
    buf.set_string(
        right_area.x + right_area.width - 1,
        layout.div_y,
        &b.border_vertical_right,
        border_style,
    );
    buf.set_string(
        p_inner_x,
        layout.div_y,
        "─".repeat(p_avail_w as usize),
        preview_styles.divider,
    );

    let footer_line = Line::from(vec![
        Span::styled("[1-7] ", preview_styles.shortcut_key),
        Span::styled("View  ", preview_styles.help_text),
        Span::styled("[Del] ", preview_styles.shortcut_key),
        Span::styled("Reset -1  ", preview_styles.help_text),
        Span::styled("[Ctrl+S] ", preview_styles.shortcut_key),
        Span::styled("Save", preview_styles.help_text),
    ]);
    buf.set_line(p_inner_x, layout.footer_y, &footer_line, p_avail_w);
}

/// Renders a miniature Shortcuts Editor mockup showcasing `shortcutedit` tokens
/// driven by the active HTML `shortcutedit` layout.
fn render_shortcut_editor_preview(
    right_area: Rect,
    buf: &mut Buffer,
    preview_styles: &ResolvedThemeStyles,
    shortcutedit_layout: &LayoutTemplate,
) {
    let p_inner_x = right_area.x + 2;
    let p_inner_y = right_area.y + 2;
    let p_avail_w = right_area.width.saturating_sub(4);
    let p_avail_h = right_area.height.saturating_sub(2);
    let border_style = Style::default().fg(preview_styles.border);

    let se_canvas = Rect::new(p_inner_x, p_inner_y, p_avail_w, p_avail_h);
    let geom = bashmenu_tui::solve_shortcutedit_layout(
        se_canvas,
        shortcutedit_layout,
        bashmenu_core::active_locale_dir(),
        2,
        false,
    );

    // Render any custom HTML sections / nested tables / extra sibling <td> cells
    bashmenu_tui::render_extra_layout_items(&geom.extra_items, geom.dir, preview_styles, buf);

    let list_rect = geom.shortcuts_rect;
    let insp_rect = geom.inspector_rect;

    if list_rect.width >= 4 && list_rect.height >= 3 {
        Block::default()
            .borders(Borders::ALL)
            .title(Line::from(vec![
                Span::styled("─", border_style),
                Span::styled("[ Keyboard Shortcuts ]", preview_styles.title),
            ]))
            .border_style(border_style)
            .style(Style::default().bg(preview_styles.background))
            .render(list_rect, buf);

        let items: [(&str, &str, bool); 4] = [
            ("[1]     ", "Launch Terminal (alacritty)", true),
            ("[2]     ", "Open File Manager (yazi)", false),
            ("[Ctrl+E]", "Edit Configuration File", false),
            ("[F2]    ", "Quick System Diagnostics", false),
        ];

        for (idx, (key, desc, is_sel)) in items.iter().enumerate() {
            let y = list_rect.y + 1 + idx as u16;
            if y >= list_rect.bottom().saturating_sub(1) {
                break;
            }
            let inner_w = list_rect.width.saturating_sub(2) as usize;
            if *is_sel {
                let text = format!(
                    "{:<w$}",
                    format!("{} {}", key, desc)
                        .chars()
                        .take(inner_w)
                        .collect::<String>(),
                    w = inner_w
                );
                buf.set_string(list_rect.x + 1, y, &text, preview_styles.highlight);
            } else {
                let line = Line::from(vec![
                    Span::styled(*key, preview_styles.key_color),
                    Span::styled(" ", preview_styles.text),
                    Span::styled(*desc, preview_styles.text),
                ]);
                buf.set_line(list_rect.x + 1, y, &line, inner_w as u16);
            }
        }

        if list_rect.height > 4 {
            buf[(list_rect.right() - 1, list_rect.y + 1)]
                .set_char('█')
                .set_style(preview_styles.scrollbar);
        }
    }

    // Right Pane: Shortcut Inspector matching real `shortcutedit` two-pane layout
    if insp_rect.width >= 6 && insp_rect.height >= 3 {
        Block::default()
            .borders(Borders::ALL)
            .title(Line::from(vec![
                Span::styled("─", border_style),
                Span::styled("[ Shortcut Inspector ]", preview_styles.title),
            ]))
            .border_style(border_style)
            .style(Style::default().bg(preview_styles.background))
            .render(insp_rect, buf);

        if insp_rect.width > 4 && insp_rect.height > 2 {
            let r_x = insp_rect.x + 2;
            let r_w = insp_rect.width.saturating_sub(4);
            let max_y = insp_rect.bottom().saturating_sub(1);
            let insp_rows: [(&str, Style); 5] = [
                (
                    "Shortcut Properties",
                    preview_styles.accent.add_modifier(Modifier::BOLD),
                ),
                ("Description: Launch Terminal", preview_styles.text),
                ("Key Chord:   [1]", preview_styles.accent),
                ("Action:      alacritty", preview_styles.text),
                ("Mode:        Console", preview_styles.help_text),
            ];
            for (idx, (txt, st)) in insp_rows.iter().enumerate() {
                let r_y = insp_rect.y + 1 + idx as u16;
                if r_y >= max_y {
                    break;
                }
                buf.set_line(r_x, r_y, &Line::from(Span::styled(*txt, *st)), r_w);
            }
        }
    }

    // Footer
    if let Some(f_rect) = geom.footer_rect {
        if f_rect.height >= 2 {
            buf.set_string(
                f_rect.x,
                f_rect.y,
                "─".repeat(f_rect.width as usize),
                preview_styles.divider,
            );
            let footer_line = Line::from(vec![
                Span::styled("[Ins] ", preview_styles.shortcut_key),
                Span::styled("Add  ", preview_styles.help_text),
                Span::styled("[Enter] ", preview_styles.shortcut_key),
                Span::styled("Edit  ", preview_styles.help_text),
                Span::styled("[Del] ", preview_styles.shortcut_key),
                Span::styled("Remove  ", preview_styles.help_text),
                Span::styled("[ESC] ", preview_styles.shortcut_key),
                Span::styled("Back", preview_styles.help_text),
            ]);
            buf.set_line(f_rect.x, f_rect.y + 1, &footer_line, f_rect.width);
        } else if f_rect.height == 1 {
            let footer_line = Line::from(vec![
                Span::styled("[Ins] ", preview_styles.shortcut_key),
                Span::styled("Add  ", preview_styles.help_text),
                Span::styled("[Enter] ", preview_styles.shortcut_key),
                Span::styled("Edit  ", preview_styles.help_text),
                Span::styled("[Del] ", preview_styles.shortcut_key),
                Span::styled("Remove  ", preview_styles.help_text),
                Span::styled("[ESC] ", preview_styles.shortcut_key),
                Span::styled("Back", preview_styles.help_text),
            ]);
            buf.set_line(f_rect.x, f_rect.y, &footer_line, f_rect.width);
        }
    }
}

/// Formats a Ratatui Color into a string color code (hex, index, or name) with 256 decimal code.
pub fn format_color_code(color: Color) -> String {
    match color {
        Color::Rgb(r, g, b) => {
            let idx = rgb_to_xterm256(r, g, b);
            format!("#{r:02x}{g:02x}{b:02x} (256: {idx})")
        }
        Color::Indexed(code) => format!("{code} (256: {code})"),
        Color::Reset => "default".to_string(),
        Color::Black => "black (256: 0)".to_string(),
        Color::Red => "red (256: 1)".to_string(),
        Color::Green => "green (256: 2)".to_string(),
        Color::Yellow => "yellow (256: 3)".to_string(),
        Color::Blue => "blue (256: 4)".to_string(),
        Color::Magenta => "magenta (256: 5)".to_string(),
        Color::Cyan => "cyan (256: 6)".to_string(),
        Color::Gray => "gray (256: 7)".to_string(),
        Color::DarkGray => "darkgray (256: 8)".to_string(),
        Color::LightRed => "lightred (256: 9)".to_string(),
        Color::LightGreen => "lightgreen (256: 10)".to_string(),
        Color::LightYellow => "lightyellow (256: 11)".to_string(),
        Color::LightBlue => "lightblue (256: 12)".to_string(),
        Color::LightMagenta => "lightmagenta (256: 13)".to_string(),
        Color::LightCyan => "lightcyan (256: 14)".to_string(),
        Color::White => "white (256: 15)".to_string(),
    }
}

/// Extracts the effective Ratatui Color of the rendered cell at (col, row).
pub fn extract_preview_cell_color(
    buf: &Buffer,
    col: u16,
    row: u16,
    fallback_styles: &ResolvedThemeStyles,
) -> Color {
    if let Some(cell) = buf.cell((col, row)) {
        let sym = cell.symbol();
        if sym == " " || sym.is_empty() {
            // Padding space: visible pixel color is the background
            if cell.bg != Color::Reset {
                cell.bg
            } else {
                fallback_styles.background
            }
        } else if sym == "▀" {
            // Wallpaper half-block: upper half is fg, lower half is bg
            if cell.fg != Color::Reset {
                cell.fg
            } else if cell.bg != Color::Reset {
                cell.bg
            } else {
                fallback_styles.background
            }
        } else {
            // Character glyph: visible pixel color is the foreground
            if cell.fg != Color::Reset {
                cell.fg
            } else {
                fallback_styles.text.fg.unwrap_or(Color::White)
            }
        }
    } else {
        fallback_styles.background
    }
}

/// Extracts the color code string of the rendered cell at (col, row).
pub fn extract_preview_color_at(
    buf: &Buffer,
    col: u16,
    row: u16,
    fallback_styles: &ResolvedThemeStyles,
) -> String {
    let color = extract_preview_cell_color(buf, col, row, fallback_styles);
    format_color_code(color)
}

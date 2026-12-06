//! Live preview pane rendering for ThemeEdit.

use crate::PreviewMode;
use bashmenu_core::{Align, TextDir};
use bashmenu_tui::{
    composite_buffer, draw_box_drop_shadow, format_spread_gutter_line, load_default_menu_layout,
    parse_bbcode_spans, rgb_to_xterm256, visible_text_len, BorderSpec, GutterLayoutMode,
    LayoutTemplate, ResolvedThemeStyles, ResolvedWindowBorders, WallpaperCompositor,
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
    /// bottom help gutter (`top-status.html`).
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

fn preview_effective_borders(
    styles: &ResolvedThemeStyles,
    spec: BorderSpec,
) -> ResolvedWindowBorders {
    match spec {
        BorderSpec::Theme => styles.borders.clone(),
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
            shadow_char: styles.borders.shadow_char.clone(),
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
            shadow_char: styles.borders.shadow_char.clone(),
        },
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

/// Computes all seven preview tab labels and their clickable header X ranges.
pub fn preview_tab_bar_layout(right_area: Rect, active: PreviewMode) -> Vec<PreviewTabSpan> {
    let use_short = right_area.width < 88;
    let mut cur_x = right_area.x.saturating_add(4); // After "┌─[ "
    let mut tabs = Vec::with_capacity(PreviewMode::ALL.len());
    for mode in PreviewMode::ALL {
        let base = if use_short {
            mode.short_label()
        } else {
            mode.tab_label()
        };
        let label = if mode == active {
            format!("▶ {} ◀", base)
        } else {
            base.to_string()
        };
        let width = label.width() as u16;
        tabs.push(PreviewTabSpan {
            mode,
            x_start: cur_x,
            x_end: cur_x.saturating_add(width),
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

/// Renders the preview pane with an explicit compiled HTML [`LayoutTemplate`]
/// applied to `PreviewMode::Menu`.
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
    let b = &preview_styles.borders;
    let border_style = Style::default().fg(canvas_styles.border);

    match mode {
        PreviewMode::Menu => {
            let ind_w = preview_styles.indicator_symbol.width().max(2) as u16;
            let geom = MenuPreviewGeometry::compute(right_area, menu_layout, ind_w);
            let win = geom.win;
            let w = win.width as usize;
            let b = preview_effective_borders(preview_styles, menu_layout.body.border);

            let left_seg_len = geom.sep_x.saturating_sub(1);
            let right_seg_len = w.saturating_sub(2 + geom.sep_x);
            let bot_y = geom.bot_y;
            let gy = geom.gy;
            let gt_y = geom.gt_y;

            // If rendering an inset floating card (e.g. menu-centered.html), draw
            // its own outer frame and optional drop shadow inside right_area.
            if geom.is_inset_card {
                let top_line = format!(
                    "{}{}{}",
                    b.border_top_left,
                    b.border_horizontal_top.repeat(w.saturating_sub(2)),
                    b.border_top_right
                );
                buf.set_string(win.x, win.y, &top_line, border_style);
                for y in (win.y + 1)..bot_y {
                    buf.set_string(win.x, y, &b.border_vertical_left, border_style);
                    buf.set_string(
                        win.x + win.width - 1,
                        y,
                        &b.border_vertical_right,
                        border_style,
                    );
                }
                if menu_layout.body.shadow {
                    draw_box_drop_shadow(win, right_area, preview_styles, buf);
                }
            } else if menu_layout.body.border != BorderSpec::Theme {
                // Override side borders when layout requests Single or None
                for y in (win.y + 1)..bot_y {
                    buf.set_string(win.x, y, &b.border_vertical_left, border_style);
                    buf.set_string(
                        win.x + win.width - 1,
                        y,
                        &b.border_vertical_right,
                        border_style,
                    );
                }
            }

            // 2. Window Bottom Border & Gutter Rendering
            let help_items = [
                "[ENTER]: Select",
                "[F1]: Help",
                "[F2]: Themes",
                "[F3]: Editor",
                "[F4]: Edit",
                "[F5]: Refresh",
                "[F6]: Keys",
                "[F7]: Gutter",
                "[F8]: ThemeEdit",
                "[F9]: ShortcutEdit",
            ];
            let status_text = "16:56:00 | 49079 | Host: desktop";

            let has_bottom_status = geom.has_status_gutter && !geom.top_status_mode;
            let has_bottom_gutter = geom.has_help_gutter || has_bottom_status;
            let split_bottom = geom.has_help_gutter && has_bottom_status;

            if geom.top_status_mode {
                // Top full-width status bar + divider
                if let (Some(sy), Some(sdiv_y)) = (geom.top_status_y, geom.top_status_div_y) {
                    buf.set_string(win.x, sy, &b.border_vertical_left, border_style);
                    buf.set_string(
                        win.x + win.width - 1,
                        sy,
                        &b.border_vertical_right,
                        border_style,
                    );
                    let s_avail = w.saturating_sub(4);
                    let s_vis = visible_text_len(status_text);
                    let s_pad = s_avail.saturating_sub(s_vis) / 2;
                    let mut s_spans = vec![Span::styled(" ".repeat(s_pad), preview_styles.gutter)];
                    s_spans.append(&mut parse_bbcode_spans(status_text, preview_styles.gutter));
                    buf.set_line(win.x + 2, sy, &Line::from(s_spans), s_avail as u16);

                    let top_div = format!(
                        "{}{}{}",
                        b.gutter_left_tee,
                        b.gutter_border.repeat(w.saturating_sub(2)),
                        b.gutter_right_tee,
                    );
                    buf.set_string(win.x, sdiv_y, &top_div, border_style);
                }
            }

            if !has_bottom_gutter {
                // Solid bottom window border only (no gutters declared in layout)
                let bot_line = format!(
                    "{}{}{}",
                    b.border_bottom_left,
                    b.border_horizontal_bottom.repeat(w.saturating_sub(2)),
                    b.border_bottom_right,
                );
                buf.set_string(win.x, bot_y, &bot_line, border_style);
            } else if !split_bottom && geom.has_help_gutter {
                // Solid bottom window border (no vertical gutter tee)
                let bot_line = format!(
                    "{}{}{}",
                    b.border_bottom_left,
                    b.border_horizontal_bottom.repeat(w.saturating_sub(2)),
                    b.border_bottom_right,
                );
                buf.set_string(win.x, bot_y, &bot_line, border_style);

                // Full-width bottom help divider & content row
                let gt_line = format!(
                    "{}{}{}",
                    b.gutter_left_tee,
                    b.gutter_border.repeat(w.saturating_sub(2)),
                    b.gutter_right_tee,
                );
                buf.set_string(win.x, gt_y, &gt_line, border_style);

                buf.set_string(win.x, gy, &b.border_vertical_left, border_style);
                buf.set_string(
                    win.x + win.width - 1,
                    gy,
                    &b.border_vertical_right,
                    border_style,
                );
                let full_help_w = w.saturating_sub(4);
                let help_spread = format_spread_gutter_line(&help_items, full_help_w);
                let help_spans = parse_bbcode_spans(&help_spread, preview_styles.help_text);
                buf.set_line(win.x + 2, gy, &Line::from(help_spans), full_help_w as u16);
            } else if !split_bottom && has_bottom_status {
                // Solid bottom window border + full-width status gutter
                let bot_line = format!(
                    "{}{}{}",
                    b.border_bottom_left,
                    b.border_horizontal_bottom.repeat(w.saturating_sub(2)),
                    b.border_bottom_right,
                );
                buf.set_string(win.x, bot_y, &bot_line, border_style);

                let gt_line = format!(
                    "{}{}{}",
                    b.gutter_left_tee,
                    b.gutter_border.repeat(w.saturating_sub(2)),
                    b.gutter_right_tee,
                );
                buf.set_string(win.x, gt_y, &gt_line, border_style);

                buf.set_string(win.x, gy, &b.border_vertical_left, border_style);
                buf.set_string(
                    win.x + win.width - 1,
                    gy,
                    &b.border_vertical_right,
                    border_style,
                );
                let s_avail = w.saturating_sub(4);
                let s_vis = visible_text_len(status_text);
                let s_pad = s_avail.saturating_sub(s_vis);
                let mut s_spans = vec![Span::styled(" ".repeat(s_pad), preview_styles.gutter)];
                s_spans.append(&mut parse_bbcode_spans(status_text, preview_styles.gutter));
                buf.set_line(win.x + 2, gy, &Line::from(s_spans), s_avail as u16);
            } else {
                let bot_line = format!(
                    "{}{}{}{}{}",
                    b.border_bottom_left,
                    b.border_horizontal_bottom.repeat(left_seg_len),
                    b.gutter_bottom_tee,
                    b.border_horizontal_bottom.repeat(right_seg_len),
                    b.border_bottom_right,
                );
                buf.set_string(win.x, bot_y, &bot_line, border_style);

                // 3. Gutter Content Row (LTR: Help left / Status right; RTL: mirrored)
                buf.set_string(win.x, gy, &b.border_vertical_left, border_style);
                buf.set_string(
                    win.x + geom.sep_x as u16,
                    gy,
                    &b.gutter_separator,
                    border_style,
                );
                buf.set_string(
                    win.x + win.width - 1,
                    gy,
                    &b.border_vertical_right,
                    border_style,
                );

                let left_cell_w = geom.sep_x.saturating_sub(3);
                let right_cell_w = right_seg_len.saturating_sub(2);

                if geom.dir == TextDir::Rtl {
                    // Status on left, Help on right
                    let status_spans = parse_bbcode_spans(status_text, preview_styles.gutter);
                    buf.set_line(win.x + 2, gy, &Line::from(status_spans), left_cell_w as u16);

                    let help_spread = format_spread_gutter_line(&help_items, right_cell_w);
                    let help_spans = parse_bbcode_spans(&help_spread, preview_styles.help_text);
                    buf.set_line(
                        win.x + geom.sep_x as u16 + 2,
                        gy,
                        &Line::from(help_spans),
                        right_cell_w as u16,
                    );
                } else {
                    let help_spread = format_spread_gutter_line(&help_items, left_cell_w);
                    let help_spans = parse_bbcode_spans(&help_spread, preview_styles.help_text);
                    buf.set_line(win.x + 2, gy, &Line::from(help_spans), left_cell_w as u16);

                    let status_vis = visible_text_len(status_text);
                    let status_pad = right_cell_w.saturating_sub(status_vis);
                    let mut s_spans =
                        vec![Span::styled(" ".repeat(status_pad), preview_styles.gutter)];
                    s_spans.append(&mut parse_bbcode_spans(status_text, preview_styles.gutter));
                    buf.set_line(
                        win.x + geom.sep_x as u16 + 2,
                        gy,
                        &Line::from(s_spans),
                        right_cell_w as u16,
                    );
                }

                // 4. Gutter Top Border
                let gt_line = format!(
                    "{}{}{}{}{}",
                    b.gutter_left_tee,
                    b.gutter_border.repeat(left_seg_len),
                    b.gutter_top_tee,
                    b.gutter_border.repeat(right_seg_len),
                    b.gutter_right_tee,
                );
                buf.set_string(win.x, gt_y, &gt_line, border_style);
            }

            // 5. Menu Items
            let content_start_y = geom.content_start_y;
            let content_avail_h = geom.content_avail_h;
            let row_x = geom.inner_x;
            let row_w = geom.avail_w;

            // Helper to format a row respecting LTR vs RTL direction
            fn align_preview_row<'a>(
                mut spans: Vec<Span<'a>>,
                pad_style: Style,
                dir: TextDir,
                row_w: u16,
            ) -> Line<'a> {
                if dir == TextDir::Rtl {
                    spans.reverse();
                    let vis: usize = spans.iter().map(|s| visible_text_len(&s.content)).sum();
                    let pad = (row_w as usize).saturating_sub(vis);
                    if pad > 0 {
                        spans.insert(0, Span::styled(" ".repeat(pad), pad_style));
                    }
                } else {
                    let vis: usize = spans.iter().map(|s| visible_text_len(&s.content)).sum();
                    let pad = (row_w as usize).saturating_sub(vis);
                    if pad > 0 {
                        spans.push(Span::styled(" ".repeat(pad), pad_style));
                    }
                }
                Line::from(spans)
            }

            // Active item: shortcut text adopts highlight text color matching bashmenu
            let ind = &preview_styles.indicator_symbol;
            let active_sc_style = preview_styles.highlight.add_modifier(Modifier::BOLD);
            let item1_icon = bashmenu_core::format_icon_slot(Some("\u{f135}"), true);
            let mut active_spans: Vec<Span<'_>> = Vec::new();
            if geom.show_indicator {
                active_spans.push(Span::styled(ind, preview_styles.highlight));
            }
            if geom.show_icon {
                active_spans.push(Span::styled(item1_icon, preview_styles.highlight));
            }
            if geom.show_shortcut {
                active_spans.push(Span::styled("1. ", active_sc_style));
            }
            if geom.show_label {
                active_spans.push(Span::styled("Launch Application", preview_styles.highlight));
            }
            let active_line =
                align_preview_row(active_spans, preview_styles.highlight, geom.dir, row_w);
            buf.set_line(row_x, content_start_y, &active_line, row_w);

            // Ensure unbroken margin-to-margin highlight bar across all cells
            if let Some(bg) = preview_styles.highlight.bg {
                for x in row_x..(row_x + row_w) {
                    buf[(x, content_start_y)].bg = bg;
                }
            }

            // Inactive item 2
            let item2_icon = bashmenu_core::format_icon_slot(Some("\u{f07b}"), true);
            let sub_arrow = if geom.dir == TextDir::Rtl {
                "«  "
            } else {
                "  »"
            };
            let mut normal_spans: Vec<Span<'_>> = Vec::new();
            if geom.show_indicator {
                normal_spans.push(Span::raw("  "));
            }
            if geom.show_icon {
                normal_spans.push(Span::styled(item2_icon, preview_styles.text));
            }
            if geom.show_shortcut {
                normal_spans.push(Span::styled("2. ", preview_styles.shortcut_key));
            }
            if geom.show_label {
                normal_spans.push(Span::styled("Browse Directory", preview_styles.text));
            }
            normal_spans.push(Span::styled(sub_arrow, preview_styles.accent));
            let normal_line = align_preview_row(normal_spans, preview_styles.text, geom.dir, row_w);
            buf.set_line(row_x, content_start_y + 1, &normal_line, row_w);

            // Inactive item 3: uses theme default icon for items without an explicit icon
            let item3_icon =
                bashmenu_core::format_icon_slot(Some(&preview_styles.default_icon), true);
            let mut normal_spans2: Vec<Span<'_>> = Vec::new();
            if geom.show_indicator {
                normal_spans2.push(Span::raw("  "));
            }
            if geom.show_icon {
                normal_spans2.push(Span::styled(item3_icon, preview_styles.text));
            }
            if geom.show_shortcut {
                normal_spans2.push(Span::styled("3. ", preview_styles.shortcut_key));
            }
            if geom.show_label {
                normal_spans2.push(Span::styled("System Configuration", preview_styles.text));
            }
            let normal_line2 =
                align_preview_row(normal_spans2, preview_styles.text, geom.dir, row_w);
            buf.set_line(row_x, content_start_y + 2, &normal_line2, row_w);

            // Divider row
            let div_char = &preview_styles.divider_char;
            if preview_styles.divider_is_screen_width {
                buf.set_string(win.x, content_start_y + 3, &b.left_tee, border_style);
                buf.set_string(
                    win.x + win.width - 1,
                    content_start_y + 3,
                    &b.right_tee,
                    border_style,
                );
                let div_w = win.width.saturating_sub(2) as usize;
                let div_str = div_char.repeat(div_w);
                buf.set_line(
                    win.x + 1,
                    content_start_y + 3,
                    &Line::from(vec![Span::styled(div_str, preview_styles.divider)]),
                    div_w as u16,
                );
            } else {
                let div_str = div_char.repeat(row_w as usize);
                buf.set_line(
                    row_x,
                    content_start_y + 3,
                    &Line::from(vec![Span::styled(div_str, preview_styles.divider)]),
                    row_w,
                );
            }

            // Exit item
            let exit_icon = bashmenu_core::format_icon_slot(Some("\u{f08b}"), true);
            let mut exit_spans: Vec<Span<'_>> = Vec::new();
            if geom.show_indicator {
                exit_spans.push(Span::raw("  "));
            }
            if geom.show_icon {
                exit_spans.push(Span::styled(exit_icon, preview_styles.text));
            }
            if geom.show_shortcut {
                exit_spans.push(Span::styled("4. ", preview_styles.shortcut_key));
            }
            if geom.show_label {
                exit_spans.push(Span::styled("Exit to Terminal", preview_styles.text));
            }
            let exit_line = align_preview_row(exit_spans, preview_styles.text, geom.dir, row_w);
            buf.set_line(row_x, content_start_y + 4, &exit_line, row_w);

            // 6. Pseudo Plugins pinned above gutter (only when layout includes plugins)
            if geom.has_plugins_section && content_avail_h >= 8 {
                let plugin_start_y = geom.plugin_start_y;
                if preview_styles.divider_is_screen_width {
                    buf.set_string(win.x, plugin_start_y, &b.left_tee, border_style);
                    buf.set_string(
                        win.x + win.width - 1,
                        plugin_start_y,
                        &b.right_tee,
                        border_style,
                    );
                    let div_w = win.width.saturating_sub(2) as usize;
                    let p_div = div_char.repeat(div_w);
                    buf.set_line(
                        win.x + 1,
                        plugin_start_y,
                        &Line::from(vec![Span::styled(p_div, preview_styles.divider)]),
                        div_w as u16,
                    );
                } else {
                    let p_div = div_char.repeat(row_w as usize);
                    buf.set_line(
                        row_x,
                        plugin_start_y,
                        &Line::from(vec![Span::styled(p_div, preview_styles.divider)]),
                        row_w,
                    );
                }

                let plugin_row1 = Line::from(vec![
                    Span::styled(" ☁️  Weather: ", preview_styles.plugin),
                    Span::styled("+59°F Overcast", preview_styles.plugin),
                    Span::styled("  │  Alienware: ", preview_styles.plugin),
                    Span::styled("Online", preview_styles.plugin),
                ]);
                buf.set_line(row_x, plugin_start_y + 1, &plugin_row1, row_w);

                let plugin_row2 = Line::from(vec![
                    Span::styled(" \u{f108}  CPU: ", preview_styles.plugin),
                    Span::styled("12%", preview_styles.plugin),
                    Span::styled("  │  Mem: ", preview_styles.plugin),
                    Span::styled("3.8G/16G", preview_styles.plugin),
                    Span::styled("  │  Pi-3B: ", preview_styles.plugin),
                    Span::styled("Online", preview_styles.plugin),
                ]);
                buf.set_line(row_x, plugin_start_y + 2, &plugin_row2, row_w);
            } else if geom.has_plugins_section && content_avail_h >= 6 {
                let plugin_y = gt_y.saturating_sub(1);
                let plugin_row = Line::from(vec![
                    Span::styled(" ☁️  Weather: ", preview_styles.plugin),
                    Span::styled("+59°F Overcast", preview_styles.plugin),
                    Span::styled("  │  Alienware: ", preview_styles.plugin),
                    Span::styled("Online", preview_styles.plugin),
                ]);
                buf.set_line(row_x, plugin_y, &plugin_row, row_w);
            }

            // 7. Wallpaper overlay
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
        }
        PreviewMode::TextEditor => {
            // 1. Tab Bar
            let tab_line = Line::from(vec![
                Span::styled(
                    " [bashmenu.yml*] ",
                    preview_styles.selected_tab.add_modifier(Modifier::BOLD),
                ),
                Span::styled(" [notes.yml] ", preview_styles.unselected_tab),
                Span::styled(" [+] ", preview_styles.accent),
            ]);
            buf.set_line(p_inner_x, p_inner_y, &tab_line, p_avail_w);

            let sep_str = "─".repeat(p_avail_w as usize);
            buf.set_string(p_inner_x, p_inner_y + 1, &sep_str, preview_styles.divider);

            // 2. Editor Text Content with Line Numbers, Whitespace, and Selection
            let bot_y = right_area.y + right_area.height.saturating_sub(1);
            let status_y = bot_y.saturating_sub(1);
            let help_r2_y = status_y.saturating_sub(1);
            let help_r1_y = help_r2_y.saturating_sub(1);
            let divider_y = help_r1_y.saturating_sub(1);
            let rows_area_end = divider_y;
            let lines: Vec<Line> = vec![
                Line::from(vec![
                    Span::styled(" 1 │ ", preview_styles.line_numbers),
                    Span::styled("theme: \"dracula\"", preview_styles.text),
                ]),
                Line::from(vec![
                    Span::styled(" 2 │ ", preview_styles.line_numbers),
                    Span::styled("terminal:", preview_styles.text),
                ]),
                Line::from(vec![
                    Span::styled(" 3 │ ", preview_styles.line_numbers),
                    Span::styled("··", preview_styles.whitespace),
                    Span::styled("alt_buffer: true", preview_styles.highlight),
                ]),
                Line::from(vec![
                    Span::styled(" 4 │ ", preview_styles.line_numbers),
                    Span::styled("··", preview_styles.whitespace),
                    Span::styled("show_whitespace: ", preview_styles.text),
                    Span::styled("true", preview_styles.selection),
                ]),
                Line::from(vec![
                    Span::styled(" 5 │ ", preview_styles.line_numbers),
                    Span::styled("menu:", preview_styles.text),
                ]),
                Line::from(vec![
                    Span::styled(" 6 │ ", preview_styles.line_numbers),
                    Span::styled("··", preview_styles.whitespace),
                    Span::styled(
                        "preferred_width_pct: 90  # 80-col ruler",
                        preview_styles.text,
                    ),
                ]),
                Line::from(vec![
                    Span::styled(" ~ │ ", preview_styles.line_numbers),
                    Span::styled("", preview_styles.text),
                ]),
            ];

            for (row, full_line) in lines.into_iter().enumerate() {
                let y = p_inner_y + 2 + row as u16;
                if y >= rows_area_end {
                    break;
                }
                buf.set_line(p_inner_x, y, &full_line, p_avail_w);
            }

            // 2b. Vertical 80-Column Ruler preview behind text (2:Editor tab)
            let ruler_x = p_inner_x + 40u16.min(p_avail_w.saturating_sub(2));
            if ruler_x > p_inner_x + 5 && ruler_x < p_inner_x + p_avail_w {
                let ruler_style = preview_styles.column_ruler;
                let ruler_bg = ruler_style
                    .bg
                    .filter(|&c| c != Color::Reset)
                    .or_else(|| ruler_style.fg.filter(|&c| c != Color::Reset));
                for y in (p_inner_y + 2)..rows_area_end {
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

            // 3. Bottom Divider above Help Gutter (matches real bashedit Row H - 4)
            if divider_y > p_inner_y + 1 {
                buf.set_string(p_inner_x, divider_y, &sep_str, preview_styles.divider);
            }

            // 4. Two-Row Help Gutter / Legend (matches real bashedit Row H - 3 & H - 2)
            if help_r1_y > p_inner_y + 1 {
                let r1_items = [
                    "F1 Help",
                    "F2 WS",
                    "F5 Macros",
                    "F6 MD",
                    "F7 Num",
                    "F9 Wrap",
                    "F10 Spell",
                ];
                let (line_r1, _) =
                    bashmenu_tui::spread_gutter_line_layout(&r1_items, p_avail_w as usize);
                buf.set_string(
                    p_inner_x,
                    help_r1_y,
                    " ".repeat(p_avail_w as usize),
                    preview_styles.footer,
                );
                let clipped_r1: String = line_r1.chars().take(p_avail_w as usize).collect();
                buf.set_string(p_inner_x, help_r1_y, &clipped_r1, preview_styles.help_text);
            }
            if help_r2_y > p_inner_y + 1 {
                let r2_items = [
                    "F12 Fix",
                    "^N Tab",
                    "^O Open",
                    "^S Save",
                    "^F Find",
                    "Alt+| Ruler",
                    "^Q Exit",
                ];
                let (line_r2, _) =
                    bashmenu_tui::spread_gutter_line_layout(&r2_items, p_avail_w as usize);
                buf.set_string(
                    p_inner_x,
                    help_r2_y,
                    " ".repeat(p_avail_w as usize),
                    preview_styles.footer,
                );
                let clipped_r2: String = line_r2.chars().take(p_avail_w as usize).collect();
                buf.set_string(p_inner_x, help_r2_y, &clipped_r2, preview_styles.help_text);
            }

            // 5. Permanent Option 2 Status Gutter (very bottom inner row, matches real bashedit Row H - 1)
            let pos_str = " Line 3/6, Col 12 ";
            let pos_clipped: String = pos_str.chars().take(p_avail_w as usize).collect();
            buf.set_string(p_inner_x, status_y, &pos_clipped, preview_styles.text);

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
            let total_badges_w: u16 = 3 + 2 + 3 + 2 + 2 + 2 + 3; // "SYN  IND  WS  MOD" = 17
            let max_bx = p_inner_x + p_avail_w;
            let min_bx = p_inner_x + pos_clipped.chars().count() as u16 + 1;
            if max_bx > min_bx + total_badges_w {
                let mut bx = max_bx.saturating_sub(total_badges_w + 1);
                for (idx, (label, style)) in badges.iter().enumerate() {
                    if idx > 0 {
                        bx = bx.saturating_add(2);
                    }
                    buf.set_string(bx, status_y, label, *style);
                    bx = bx.saturating_add(label.len() as u16);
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

            // Modal dialog box centered within preview area
            let mod_w = (p_avail_w.saturating_sub(4)).clamp(32, 50);
            let mod_h = 12_u16.min(p_avail_h);
            let mod_x = p_inner_x + (p_avail_w.saturating_sub(mod_w)) / 2;
            let mod_y = p_inner_y + (p_avail_h.saturating_sub(mod_h)) / 2;

            // Modal Drop Shadow clipped to inner preview area
            let inner_bounds = Rect::new(
                right_area.x + 1,
                right_area.y + 1,
                right_area.width.saturating_sub(2),
                right_area.height.saturating_sub(2),
            );
            draw_box_drop_shadow(
                inner_bounds,
                Rect::new(mod_x, mod_y, mod_w, mod_h),
                preview_styles,
                buf,
            );

            // Clear modal dialog area so wallpaper doesn't bleed through dialog interior
            for cy in mod_y..(mod_y + mod_h) {
                for cx in mod_x..(mod_x + mod_w) {
                    buf[(cx, cy)]
                        .set_char(' ')
                        .set_style(Style::default().bg(preview_styles.background));
                }
            }

            let modal_border_style = Style::default().fg(preview_styles.border);
            let modal_block = Block::default()
                .borders(Borders::ALL)
                .title(Line::from(vec![
                    Span::styled("─", modal_border_style),
                    Span::styled("[ Confirmation Dialog ]", preview_styles.title),
                ]))
                .border_style(modal_border_style)
                .style(Style::default().bg(preview_styles.background));
            modal_block.render(Rect::new(mod_x, mod_y, mod_w, mod_h), buf);

            // Modal Close Button [X]
            let mut close_btn_style = preview_styles.window_close_button;
            if close_btn_style.bg.is_none() || close_btn_style.bg == Some(Color::Reset) {
                close_btn_style = close_btn_style.bg(preview_styles.background);
            }
            buf.set_string(mod_x + mod_w - 4, mod_y, "[X]", close_btn_style);

            // Modal Text
            buf.set_string(
                mod_x + 2,
                mod_y + 2,
                "Are you sure you want to proceed?",
                preview_styles.text,
            );
            buf.set_string(
                mod_x + 2,
                mod_y + 3,
                "All pending changes will be saved.",
                preview_styles.text,
            );

            // Focused faux text input box ("Example text field" + trailing empty input background)
            let inp_x = mod_x + 2;
            let inp_w = mod_w.saturating_sub(4) as usize;
            let focused_demo = "Example text field";
            let padded_focused = format!(
                " {:<width$}",
                focused_demo
                    .chars()
                    .take(inp_w.saturating_sub(1))
                    .collect::<String>(),
                width = inp_w.saturating_sub(1)
            );
            buf.set_string(inp_x, mod_y + 4, &padded_focused, preview_styles.input_box);

            // Unfocused faux text input box ("Unfocused field" + trailing empty input background)
            let unfocused_demo = "Unfocused field";
            let padded_unfocused = if preview_styles.use_unfocused_input_brackets && inp_w >= 2 {
                let inner_w = inp_w - 2;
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
                        .take(inp_w.saturating_sub(1))
                        .collect::<String>(),
                    width = inp_w.saturating_sub(1)
                )
            };
            buf.set_string(
                inp_x,
                mod_y + 5,
                &padded_unfocused,
                preview_styles.input_box_unfocused,
            );

            // Action Buttons: [ Yes ]  [ No ]  [ Cancel ]
            let yes_btn = "[ Yes ]";
            let no_btn = "[ No ]";
            let cancel_btn = "[ Cancel ]";
            buf.set_string(
                mod_x + 3,
                mod_y + 7,
                yes_btn,
                preview_styles.modal_yes_button.add_modifier(Modifier::BOLD),
            );
            buf.set_string(
                mod_x + 12,
                mod_y + 7,
                no_btn,
                preview_styles.modal_no_button,
            );
            buf.set_string(
                mod_x + 20,
                mod_y + 7,
                cancel_btn,
                preview_styles.modal_cancel_button,
            );

            // Modal Gutter Divider
            let m_div_y = mod_y + mod_h.saturating_sub(3);
            buf.set_string(mod_x, m_div_y, &b.left_tee, border_style);
            buf.set_string(mod_x + mod_w - 1, m_div_y, &b.right_tee, border_style);
            let m_div_str = "─".repeat(mod_w.saturating_sub(2) as usize);
            let m_div_style = if preview_styles.divider.bg.is_none()
                || preview_styles.divider.bg == Some(Color::Reset)
            {
                preview_styles.divider.bg(preview_styles.background)
            } else {
                preview_styles.divider
            };
            buf.set_string(mod_x + 1, m_div_y, &m_div_str, m_div_style);

            // Modal Help Gutter Text
            let m_gutter_y = mod_y + mod_h.saturating_sub(2);
            let m_help = "[ENTER]: Confirm | [ESC]: Cancel";
            buf.set_string(mod_x + 2, m_gutter_y, m_help, preview_styles.help_text);
            let m_stat = "[F1]: Help";
            if mod_w >= 36 {
                buf.set_string(
                    mod_x + mod_w - 2 - m_stat.len() as u16,
                    m_gutter_y,
                    m_stat,
                    preview_styles.gutter,
                );
            }

            // Scrollbar indicator on right border
            let sb_st = preview_styles.scrollbar;
            buf.set_string(mod_x + mod_w - 1, mod_y + 3, "▲", sb_st);
            buf.set_string(mod_x + mod_w - 1, mod_y + 4, "█", sb_st);
            buf.set_string(mod_x + mod_w - 1, mod_y + 5, "▼", sb_st);
        }
        PreviewMode::MenuEditor => {
            // Visual Menu Editor Split View with interior boxed panels
            let bot_y = right_area.y + right_area.height.saturating_sub(1);
            let footer_y = bot_y.saturating_sub(1);
            let panels_y = p_inner_y;
            let panels_h = footer_y.saturating_sub(panels_y);
            let left_w = p_avail_w / 2;
            let right_w = p_avail_w.saturating_sub(left_w);

            let tree_rect = Rect::new(p_inner_x, panels_y, left_w, panels_h);
            let insp_rect = Rect::new(p_inner_x + left_w, panels_y, right_w, panels_h);

            // Left Panel: Tree with interior borders in inner_border style
            let inner_border_style = Style::default().fg(preview_styles.inner_border);
            let tree_block = Block::default()
                .borders(Borders::ALL)
                .title("─[ Menu Structure ]")
                .border_style(inner_border_style);
            tree_block.render(tree_rect, buf);

            // Right Panel: Property Inspector with interior borders in inner_border style
            let insp_block = Block::default()
                .borders(Borders::ALL)
                .title("───[ Property Inspector ]")
                .border_style(inner_border_style);
            insp_block.render(insp_rect, buf);

            // Left Pane: Tree Content
            if tree_rect.width > 2 && tree_rect.height > 2 {
                let t_x = tree_rect.x + 1;
                let mut t_y = tree_rect.y + 1;
                let max_y = tree_rect.y + tree_rect.height.saturating_sub(1);

                if t_y < max_y {
                    buf.set_string(t_x, t_y, "▼ [MNU] Main Menu", preview_styles.title);
                    t_y += 1;
                }
                if t_y < max_y {
                    buf.set_string(t_x, t_y, "  ├─▶ [SUB] Applications", preview_styles.text);
                    t_y += 1;
                }
                if t_y < max_y {
                    let tree_text = "  │ └─• [CMD] Terminal";
                    let w = (tree_rect.width.saturating_sub(2)) as usize;
                    let padded = format!("{:<width$}", tree_text, width = w);
                    buf.set_string(t_x, t_y, &padded, preview_styles.highlight);
                    if let Some(bg) = preview_styles.highlight.bg {
                        for x in t_x..(t_x + w as u16) {
                            buf[(x, t_y)].bg = bg;
                        }
                    }
                    t_y += 1;
                }
                if t_y < max_y {
                    buf.set_string(t_x, t_y, "  ├─• [CMD] File Manager", preview_styles.text);
                    t_y += 1;
                }
                if t_y < max_y {
                    buf.set_string(t_x, t_y, "  └─• [SUB] Settings", preview_styles.text);
                }
            }

            // Right Pane: Property Inspector Content
            if insp_rect.width > 4 && insp_rect.height > 2 {
                let r_x = insp_rect.x + 2;
                let mut r_y = insp_rect.y + 1;
                let max_y = insp_rect.y + insp_rect.height.saturating_sub(1);

                if r_y < max_y {
                    buf.set_string(r_x, r_y, "Title:  [ Terminal ]", preview_styles.accent);
                    r_y += 1;
                }
                if r_y < max_y {
                    buf.set_string(r_x, r_y, "Icon:   [ \u{f120} ]", preview_styles.text);
                    r_y += 1;
                }
                if r_y < max_y {
                    buf.set_string(
                        r_x,
                        r_y,
                        "Action: [ alacritty ]",
                        preview_styles.shortcut_key,
                    );
                    r_y += 1;
                }
                if r_y < max_y {
                    buf.set_string(r_x, r_y, "Type:   [ command ]", preview_styles.accent);
                    r_y += 2;
                }
                if r_y < max_y {
                    let btn_save = " [ Save ] ";
                    let btn_del = " [ Delete ] ";
                    buf.set_string(
                        r_x,
                        r_y,
                        btn_save,
                        preview_styles.accent.add_modifier(Modifier::BOLD),
                    );
                    buf.set_string(
                        r_x + btn_save.len() as u16 + 2,
                        r_y,
                        btn_del,
                        preview_styles.window_close_button,
                    );
                }
            }

            // Footer help gutter
            buf.set_string(
                right_area.x,
                footer_y,
                &b.border_vertical_left,
                border_style,
            );
            buf.set_string(
                right_area.x + right_area.width - 1,
                footer_y,
                &b.border_vertical_right,
                border_style,
            );
            let footer_line = Line::from(vec![
                Span::styled("[F1] ", preview_styles.shortcut_key),
                Span::styled("Help  ", preview_styles.help_text),
                Span::styled("[s] ", preview_styles.shortcut_key),
                Span::styled("Save  ", preview_styles.help_text),
                Span::styled("[ESC] ", preview_styles.shortcut_key),
                Span::styled("Exit", preview_styles.help_text),
            ]);
            buf.set_line(p_inner_x, footer_y, &footer_line, p_avail_w);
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
            render_theme_editor_preview(right_area, buf, preview_styles, wp_compositor);
        }
        PreviewMode::ShortcutEditor => {
            render_shortcut_editor_preview(right_area, buf, preview_styles);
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

/// Computes the exact geometry for the `6:ThemeEdit` faux preview within `right_area`.
pub fn theme_editor_preview_layout(right_area: Rect) -> ThemeEditorPreviewLayout {
    let p_inner_x = right_area.x + 2;
    let p_inner_y = right_area.y + 2;
    let p_avail_w = right_area.width.saturating_sub(4);

    let bot_y = right_area.y + right_area.height.saturating_sub(1);
    let footer_y = bot_y.saturating_sub(1);
    let div_y = footer_y.saturating_sub(1);
    let body_h = div_y.saturating_sub(p_inner_y);

    let faux_win = Rect::new(p_inner_x, p_inner_y, p_avail_w, body_h);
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

    let inner_x = faux_win.x + 1;
    let inner_y = faux_win.y + 1;
    let inner_w = faux_win.width.saturating_sub(2);
    let inner_h = faux_win.height.saturating_sub(2);

    let left_w = ((inner_w as usize * 48) / 100).max(16) as u16;
    let right_w = inner_w.saturating_sub(left_w + 1);
    let has_split = faux_win.height >= 6 && inner_h >= 4 && right_w >= 12;

    let input_row_y = inner_y;
    let theme_label_x = inner_x;
    let theme_label_end = (inner_x + 7).min(inner_x + left_w); // "Theme: "
    let input_box_x = theme_label_end;
    let input_box_w = left_w.saturating_sub(7);
    let input_box_end = input_box_x + input_box_w;
    let input_text_x = input_box_x.saturating_add(2).min(input_box_end);
    let input_text_limit = input_box_end.saturating_sub(2).max(input_text_x);
    let input_text_end =
        (input_text_x + THEME_EDITOR_SAMPLE_NAME.len() as u16).min(input_text_limit);

    let tree_rect = Rect::new(inner_x, inner_y + 1, left_w, inner_h.saturating_sub(1));
    let tree_title_x = tree_rect.x + 2;
    let tree_title_end = (tree_title_x + 10).min(tree_rect.right().saturating_sub(1)); // "[ Tokens ]"

    let tabs_rect = Rect::new(inner_x + left_w + 1, inner_y, right_w, inner_h);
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

/// Renders a miniature Theme Editor split-pane mockup showcasing ThemeEdit tokens.
fn render_theme_editor_preview(
    right_area: Rect,
    buf: &mut Buffer,
    preview_styles: &ResolvedThemeStyles,
    wp_compositor: &mut Option<WallpaperCompositor>,
) {
    let p_inner_x = right_area.x + 2;
    let p_avail_w = right_area.width.saturating_sub(4);
    let b = &preview_styles.borders;
    let border_style = Style::default().fg(preview_styles.border);
    let layout = theme_editor_preview_layout(right_area);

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

/// Renders a miniature Shortcuts Editor mockup showcasing `shortcutedit` tokens.
fn render_shortcut_editor_preview(
    right_area: Rect,
    buf: &mut Buffer,
    preview_styles: &ResolvedThemeStyles,
) {
    let p_inner_x = right_area.x + 2;
    let p_inner_y = right_area.y + 2;
    let p_avail_w = right_area.width.saturating_sub(4);
    let b = &preview_styles.borders;
    let border_style = Style::default().fg(preview_styles.border);

    let bot_y = right_area.y + right_area.height.saturating_sub(1);
    let footer_y = bot_y.saturating_sub(1);
    let div_y = footer_y.saturating_sub(1);

    let list_h = div_y.saturating_sub(p_inner_y).max(3);
    let left_w = p_avail_w / 2;
    let right_w = p_avail_w.saturating_sub(left_w);
    let list_rect = Rect::new(p_inner_x, p_inner_y, left_w, list_h);
    let insp_rect = Rect::new(p_inner_x + left_w, p_inner_y, right_w, list_h);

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

    // Right Pane: Shortcut Inspector matching real `shortcutedit` two-pane layout
    if insp_rect.width >= 6 {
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

    // Divider & Footer
    buf.set_string(right_area.x, div_y, &b.border_vertical_left, border_style);
    buf.set_string(
        right_area.x + right_area.width - 1,
        div_y,
        &b.border_vertical_right,
        border_style,
    );
    buf.set_string(
        p_inner_x,
        div_y,
        "─".repeat(p_avail_w as usize),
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
    buf.set_line(p_inner_x, footer_y, &footer_line, p_avail_w);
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

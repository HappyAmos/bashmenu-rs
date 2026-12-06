//! Interactive scrollable Markdown Help & Manual modal for bmpager.

use bashmenu_core::t;
use bashmenu_tui::ResolvedSyntaxPalette;
use crossterm::event::{self, Event, KeyCode, KeyModifiers, MouseEventKind};
use std::io::{stdout, Write};

/// Applies a mouse wheel scroll event to the help modal's `scroll_top` offset.
pub fn apply_help_mouse_scroll(
    scroll_top: usize,
    max_scroll: usize,
    kind: MouseEventKind,
) -> usize {
    const WHEEL_STEP: usize = 3;
    match kind {
        MouseEventKind::ScrollUp => scroll_top.saturating_sub(WHEEL_STEP),
        MouseEventKind::ScrollDown => (scroll_top.saturating_add(WHEEL_STEP)).min(max_scroll),
        _ => scroll_top,
    }
}

/// Computes `(box_w, box_h, inner_w, inner_h)` for the help modal given
/// terminal dimensions `(cols, rows)`.
///
/// Uses up to 86×28 cells on wide/tall terminals while shrinking gracefully to
/// fit smaller viewports without overflowing borders.
pub fn compute_help_box_size(cols: usize, rows: usize) -> (usize, usize, usize, usize) {
    let cols = cols.max(20);
    let rows = rows.max(8);

    let avail_w = cols.saturating_sub(4).max(cols.min(20));
    let box_w = avail_w.min(86);

    let avail_h = rows.saturating_sub(4).max(rows.min(8));
    let box_h = avail_h.min(28);

    let inner_w = box_w.saturating_sub(6).max(10);
    let inner_h = box_h.saturating_sub(2).max(2);
    (box_w, box_h, inner_w, inner_h)
}

/// Renders the localized `bmpager.help_markdown` manual wrapped to `inner_w`
/// columns using `bmpager`'s theme-aware Markdown renderer.
pub fn render_help_markdown_lines(
    inner_w: usize,
    strip_colors: bool,
    syntax_palette: &ResolvedSyntaxPalette,
) -> Vec<String> {
    let md_source = t!("bmpager.help_markdown");
    let rendered = crate::markdown::render_markdown_themed_with_gif_mode(
        &md_source,
        inner_w,
        None,
        !strip_colors,
        false,
        syntax_palette,
        !strip_colors,
        crate::markdown::GifDecodeMode::StaticFirstFrame,
    );
    rendered.text.lines().map(String::from).collect()
}

/// Displays the interactive scrollable Markdown help modal.
pub fn show_help_modal(
    strip_colors: bool,
    syntax_palette: &ResolvedSyntaxPalette,
) -> anyhow::Result<()> {
    let mut scroll_top: usize = 0;
    let mut cached_width: usize = 0;
    let mut help_lines: Vec<String> = Vec::new();

    loop {
        let (cols_u16, rows_u16) = crossterm::terminal::size().unwrap_or((80, 24));
        let cols = (cols_u16 as usize).max(20);
        let rows = (rows_u16 as usize).max(8);

        let (box_w, box_h, inner_w, inner_h) = compute_help_box_size(cols, rows);
        if cached_width != inner_w {
            help_lines = render_help_markdown_lines(inner_w, strip_colors, syntax_palette);
            cached_width = inner_w;
        }
        let total_lines = help_lines.len();

        let start_r = ((rows.saturating_sub(box_h)) / 2) + 1;
        let start_c = ((cols.saturating_sub(box_w)) / 2) + 1;

        let max_scroll = total_lines.saturating_sub(inner_h);
        if scroll_top > max_scroll {
            scroll_top = max_scroll;
        }

        let (b_style, t_style, r_style) = if strip_colors {
            (String::new(), String::new(), String::new())
        } else {
            let border_esc = syntax_palette.ansi_escape_for_token(
                bashmenu_core::SyntaxToken::Heading,
                true,
                false,
                false,
                false,
            );
            let title_esc = format!("{}\x1b[7m", border_esc);
            (border_esc, title_esc, "\x1b[0m".to_string())
        };

        let mut out = String::from("\x1b[2J");

        // Top border
        let raw_title = format!("[ {} ]", t!("bmpager.help_title"));
        let max_title_w = box_w.saturating_sub(4);
        let title = if crate::ansi::visual_width(&raw_title) > max_title_w {
            crate::ansi::clip_ansi_line(&raw_title, max_title_w, true)
        } else {
            raw_title
        };
        let t_len = crate::ansi::visual_width(&title);
        let r_len = box_w.saturating_sub(t_len + 3);
        let top_bar = "─".repeat(r_len);
        out.push_str(&format!(
            "\x1b[{};{}H{}┌─{}{}{}{}{}{}┐{}",
            start_r, start_c, b_style, t_style, title, r_style, b_style, top_bar, b_style, r_style
        ));

        // Content rows
        for r_idx in 0..inner_h {
            let line_idx = scroll_top + r_idx;
            let line_content = help_lines.get(line_idx).map(String::as_str).unwrap_or("");

            let vis = crate::ansi::visual_width(line_content);
            let clipped = if vis > inner_w {
                crate::ansi::clip_ansi_line(line_content, inner_w, strip_colors)
            } else if strip_colors {
                crate::ansi::strip_ansi(line_content)
            } else {
                line_content.to_string()
            };
            let clipped_vis = crate::ansi::visual_width(&clipped);
            let pad = inner_w.saturating_sub(clipped_vis);

            let cur_r = start_r + 1 + r_idx;
            out.push_str(&format!(
                "\x1b[{};{}H{}│  {}{}{}{}{}  │{}",
                cur_r,
                start_c,
                b_style,
                r_style,
                clipped,
                r_style,
                " ".repeat(pad),
                b_style,
                r_style
            ));
        }

        // Bottom border
        let pct_str = if max_scroll == 0 {
            t!("bmpager.status_all")
        } else if scroll_top == 0 {
            t!("bmpager.status_top_short")
        } else if scroll_top >= max_scroll {
            t!("bmpager.status_bot_short")
        } else {
            let pct = ((scroll_top + inner_h) * 100) / total_lines.max(1);
            format!("{}%", pct)
        };

        let raw_hint = format!(" [{}] ({}) ", t!("bmpager.help_footer"), pct_str);
        let max_hint_w = box_w.saturating_sub(4);
        let hint = if crate::ansi::visual_width(&raw_hint) > max_hint_w {
            crate::ansi::clip_ansi_line(&raw_hint, max_hint_w, true)
        } else {
            raw_hint
        };
        let h_len = crate::ansi::visual_width(&hint);
        let b_len = box_w.saturating_sub(h_len + 3);
        let bot_bar = "─".repeat(b_len);
        let bot_r = start_r + box_h - 1;

        out.push_str(&format!(
            "\x1b[{};{}H{}└─{}{}{}{}{}{}┘{}",
            bot_r, start_c, b_style, r_style, b_style, hint, b_style, bot_bar, b_style, r_style
        ));

        print!("{}", out);
        stdout().flush()?;

        // Wait for key or resize event
        match event::read()? {
            Event::Key(key) => match key.code {
                KeyCode::Char('j') | KeyCode::Down | KeyCode::Enter => {
                    if scroll_top < max_scroll {
                        scroll_top += 1;
                    }
                }
                KeyCode::Char('k') | KeyCode::Up => {
                    scroll_top = scroll_top.saturating_sub(1);
                }
                KeyCode::Char(' ') | KeyCode::Char('f') | KeyCode::PageDown => {
                    scroll_top = (scroll_top + inner_h).min(max_scroll);
                }
                KeyCode::Char('b') | KeyCode::PageUp => {
                    scroll_top = scroll_top.saturating_sub(inner_h);
                }
                KeyCode::Char('d') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    scroll_top = (scroll_top + (inner_h / 2)).min(max_scroll);
                }
                KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    scroll_top = scroll_top.saturating_sub(inner_h / 2);
                }
                KeyCode::Char('g') | KeyCode::Home => {
                    scroll_top = 0;
                }
                KeyCode::Char('G') | KeyCode::End => {
                    scroll_top = max_scroll;
                }
                KeyCode::Char('q')
                | KeyCode::Char('Q')
                | KeyCode::Esc
                | KeyCode::Char('h')
                | KeyCode::Char('?')
                | KeyCode::F(1) => {
                    break;
                }
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    break;
                }
                _ => {}
            },
            Event::Mouse(mouse) => {
                scroll_top = apply_help_mouse_scroll(scroll_top, max_scroll, mouse.kind);
            }
            Event::Resize(_, _) => {}
            _ => {}
        }
    }

    print!("\x1b[2J");
    stdout().flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compute_help_box_size_scales_and_clamps_safely() {
        // Wide terminal uses up to 86x28
        let (bw, bh, iw, ih) = compute_help_box_size(120, 40);
        assert_eq!(bw, 86);
        assert_eq!(bh, 28);
        assert_eq!(iw, 80);
        assert_eq!(ih, 26);

        // Standard 80x24 terminal fits with margins
        let (bw, bh, iw, ih) = compute_help_box_size(80, 24);
        assert_eq!(bw, 76);
        assert_eq!(bh, 20);
        assert_eq!(iw, 70);
        assert_eq!(ih, 18);

        // Very narrow terminal does not panic or exceed terminal bounds
        let (bw, bh, iw, ih) = compute_help_box_size(20, 8);
        assert!(bw <= 20);
        assert!(bh <= 8);
        assert!(iw >= 10);
        assert!(ih >= 2);
    }

    #[test]
    fn test_render_help_markdown_lines_fits_width_in_en_and_es() {
        let palette = ResolvedSyntaxPalette::default();
        for locale in ["en_US", "es_ES"] {
            bashmenu_core::init_locale_from_env(Some(locale), None);
            for width in [60usize, 70, 80] {
                let lines = render_help_markdown_lines(width, false, &palette);
                assert!(
                    lines.len() > 20,
                    "expected rendered Markdown manual for {locale} at width {width}"
                );
                // Should contain Markdown H1 heavy box borders and table borders
                assert!(lines.iter().any(|l| l.contains('┏') || l.contains('┌')));
                for line in &lines {
                    let vis = crate::ansi::visual_width(line);
                    assert!(
                        vis <= width,
                        "rendered help line exceeds width {width} (got {vis}) in {locale}: {line:?}"
                    );
                }
            }
        }
        bashmenu_core::init_locale_from_env(Some("en_US"), None);
    }

    #[test]
    fn test_apply_help_mouse_scroll_clamps_bounds() {
        assert_eq!(
            apply_help_mouse_scroll(0, 20, MouseEventKind::ScrollDown),
            3
        );
        assert_eq!(
            apply_help_mouse_scroll(19, 20, MouseEventKind::ScrollDown),
            20
        );
        assert_eq!(apply_help_mouse_scroll(5, 20, MouseEventKind::ScrollUp), 2);
        assert_eq!(apply_help_mouse_scroll(1, 20, MouseEventKind::ScrollUp), 0);
    }
}

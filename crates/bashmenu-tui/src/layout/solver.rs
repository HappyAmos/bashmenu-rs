//! Pure 2D geometry constraint solver for compiled HTML layout templates.

use super::ast::{BodyDef, BorderSpec, CellDef, SectionDef, SizeSpec};
use bashmenu_core::{resolve_align, ResolvedAlign, TextDir};
use ratatui::layout::Rect;

/// Per-frame dynamic evaluation inputs for a vertical [`SectionDef`].
#[derive(Debug, Clone, Copy, Default)]
pub struct SectionEval {
    /// Whether this section should participate in layout (`data-if`).
    pub visible: bool,
    /// Intrinsic content height in rows (used when `height == SizeSpec::Auto`).
    pub content_height: u16,
    /// Whether this section is currently expanded (uses `expanded_max_height`).
    pub expanded: bool,
}

/// Per-frame dynamic evaluation inputs for a horizontal [`CellDef`].
#[derive(Debug, Clone, Copy, Default)]
pub struct CellEval {
    /// Whether this cell should participate in layout (`data-if`).
    pub visible: bool,
    /// Intrinsic content width in columns (used when `width == SizeSpec::Auto`).
    pub content_width: u16,
}

/// Resolves a [`SizeSpec`] against an available extent and intrinsic content
/// size (excluding `Flex`, which is distributed in a second pass).
fn resolve_non_flex(spec: SizeSpec, available: u16, content: u16) -> u16 {
    match spec {
        SizeSpec::Fixed(n) => n.min(available),
        SizeSpec::Percent(pct) => ((u32::from(available) * u32::from(pct.min(100))) / 100) as u16,
        SizeSpec::Auto => content.min(available),
        SizeSpec::Flex(_) => 0,
    }
}

/// Solves the outer window frame [`Rect`] inside the terminal `outer` area.
pub fn solve_window_rect(outer: Rect, body: &BodyDef, dir: TextDir) -> Rect {
    if outer.width == 0 || outer.height == 0 {
        return Rect::new(outer.x, outer.y, 0, 0);
    }

    let w = body.max_width.map_or(outer.width, |mw| mw.min(outer.width));
    let h = body
        .max_height
        .map_or(outer.height, |mh| mh.min(outer.height));

    let x = match resolve_align(body.align, dir) {
        ResolvedAlign::Left => outer.x,
        ResolvedAlign::Center => outer.x.saturating_add(outer.width.saturating_sub(w) / 2),
        ResolvedAlign::Right => outer.x.saturating_add(outer.width.saturating_sub(w)),
    };
    let y = if body.max_height.is_some() {
        outer.y.saturating_add(outer.height.saturating_sub(h) / 2)
    } else {
        outer.y
    };

    Rect::new(x, y, w, h)
}

/// Solves the inner content [`Rect`] inside `window`, subtracting outer borders
/// and `body.padding`.
pub fn solve_inner_rect(window: Rect, body: &BodyDef) -> Rect {
    let border_inset: u16 = match body.border {
        BorderSpec::None => 0,
        BorderSpec::Theme | BorderSpec::Single | BorderSpec::Double | BorderSpec::Rounded => 1,
    };

    let inset_left = border_inset.saturating_add(body.padding.left);
    let inset_right = border_inset.saturating_add(body.padding.right);
    let inset_top = border_inset.saturating_add(body.padding.top);
    let inset_bottom = border_inset.saturating_add(body.padding.bottom);

    let w = window
        .width
        .saturating_sub(inset_left.saturating_add(inset_right));
    let h = window
        .height
        .saturating_sub(inset_top.saturating_add(inset_bottom));

    Rect::new(
        window.x.saturating_add(inset_left),
        window.y.saturating_add(inset_top),
        w,
        h,
    )
}

/// Solves vertical section [`Rect`]s inside `inner`.
///
/// Returns `(section_index, rect)` pairs for all visible sections in document
/// order.
pub fn solve_vertical_sections<F>(
    inner: Rect,
    sections: &[SectionDef],
    eval: F,
) -> Vec<(usize, Rect)>
where
    F: Fn(&SectionDef) -> SectionEval,
{
    if inner.width == 0 || inner.height == 0 || sections.is_empty() {
        return Vec::new();
    }

    let mut heights = vec![0u16; sections.len()];
    let mut visible_indices = Vec::with_capacity(sections.len());
    let mut flex_entries: Vec<(usize, u16)> = Vec::new();
    let mut remaining = inner.height;

    // Pass 1: allocate fixed, percent, and auto sections.
    for (idx, sec) in sections.iter().enumerate() {
        let ev = eval(sec);
        if !ev.visible {
            continue;
        }
        visible_indices.push(idx);

        if let SizeSpec::Flex(weight) = sec.height {
            flex_entries.push((idx, weight.max(1)));
            continue;
        }

        let mut h = resolve_non_flex(sec.height, inner.height, ev.content_height);
        if let Some(min_h) = sec.min_height {
            h = h.max(min_h);
        }
        let active_max = if ev.expanded {
            sec.expanded_max_height.or(sec.max_height)
        } else {
            sec.max_height
        };
        if let Some(max_spec) = active_max {
            let cap = resolve_non_flex(max_spec, inner.height, inner.height);
            h = h.min(cap);
        }
        h = h.min(remaining);
        heights[idx] = h;
        remaining = remaining.saturating_sub(h);
    }

    // Pass 2: distribute remaining height across flex sections.
    let total_weight: u32 = flex_entries.iter().map(|(_, w)| u32::from(*w)).sum();
    if total_weight > 0 && remaining > 0 {
        let mut leftover = remaining;
        let last_pos = flex_entries.len().saturating_sub(1);
        for (pos, &(idx, weight)) in flex_entries.iter().enumerate() {
            let share = if pos == last_pos {
                leftover
            } else {
                ((u32::from(remaining) * u32::from(weight)) / total_weight) as u16
            };
            let sec = &sections[idx];
            let mut h = share.min(leftover);
            if let Some(min_h) = sec.min_height {
                h = h.max(min_h.min(leftover));
            }
            if let Some(max_spec) = sec.max_height {
                let cap = resolve_non_flex(max_spec, inner.height, inner.height);
                h = h.min(cap);
            }
            heights[idx] = h;
            leftover = leftover.saturating_sub(h);
        }
    }

    // Emit stacked Rects in document order.
    let mut out = Vec::with_capacity(visible_indices.len());
    let mut cursor_y = inner.y;
    for idx in visible_indices {
        let h = heights[idx];
        out.push((idx, Rect::new(inner.x, cursor_y, inner.width, h)));
        cursor_y = cursor_y.saturating_add(h);
    }
    out
}

/// Solves horizontal cell [`Rect`]s inside `row_rect`, honoring `priority_high`,
/// `max_width`, `flex`, and `dir="rtl"` right-to-left column mirroring.
///
/// Returns `(cell_index, rect)` pairs for all visible cells.
pub fn solve_row_cells<F>(
    row_rect: Rect,
    cells: &[CellDef],
    dir: TextDir,
    eval: F,
) -> Vec<(usize, Rect)>
where
    F: Fn(&CellDef) -> CellEval,
{
    if row_rect.width == 0 || row_rect.height == 0 || cells.is_empty() {
        return Vec::new();
    }

    let mut widths = vec![0u16; cells.len()];
    let mut visible: Vec<(usize, CellEval)> = Vec::with_capacity(cells.len());
    for (idx, cell) in cells.iter().enumerate() {
        let ev = eval(cell);
        if ev.visible {
            visible.push((idx, ev));
        }
    }
    if visible.is_empty() {
        return Vec::new();
    }

    let mut remaining = row_rect.width;

    // Pass 1: fixed-width cells.
    for &(idx, _) in &visible {
        if let SizeSpec::Fixed(w) = cells[idx].width {
            let alloc = w.min(remaining);
            widths[idx] = alloc;
            remaining = remaining.saturating_sub(alloc);
        }
    }

    // Pass 2: high-priority auto/percent cells (e.g. status gutter).
    for &(idx, ev) in &visible {
        let cell = &cells[idx];
        if !cell.priority_high || matches!(cell.width, SizeSpec::Fixed(_) | SizeSpec::Flex(_)) {
            continue;
        }
        let mut w = resolve_non_flex(cell.width, row_rect.width, ev.content_width);
        if let Some(max_spec) = cell.max_width {
            let cap = resolve_non_flex(max_spec, row_rect.width, row_rect.width);
            w = w.min(cap);
        }
        let alloc = w.min(remaining);
        widths[idx] = alloc;
        remaining = remaining.saturating_sub(alloc);
    }

    // Pass 3: normal-priority auto/percent cells.
    for &(idx, ev) in &visible {
        let cell = &cells[idx];
        if cell.priority_high || matches!(cell.width, SizeSpec::Fixed(_) | SizeSpec::Flex(_)) {
            continue;
        }
        let mut w = resolve_non_flex(cell.width, row_rect.width, ev.content_width);
        if let Some(max_spec) = cell.max_width {
            let cap = resolve_non_flex(max_spec, row_rect.width, row_rect.width);
            w = w.min(cap);
        }
        let alloc = w.min(remaining);
        widths[idx] = alloc;
        remaining = remaining.saturating_sub(alloc);
    }

    // Pass 4: flex cells share remaining width proportionally.
    let flex_cells: Vec<(usize, u16)> = visible
        .iter()
        .filter_map(|&(idx, _)| match cells[idx].width {
            SizeSpec::Flex(weight) => Some((idx, weight.max(1))),
            _ => None,
        })
        .collect();
    let total_weight: u32 = flex_cells.iter().map(|(_, w)| u32::from(*w)).sum();
    if total_weight > 0 && remaining > 0 {
        let mut leftover = remaining;
        let last_pos = flex_cells.len().saturating_sub(1);
        for (pos, &(idx, weight)) in flex_cells.iter().enumerate() {
            let share = if pos == last_pos {
                leftover
            } else {
                ((u32::from(remaining) * u32::from(weight)) / total_weight) as u16
            };
            let mut alloc = share.min(leftover);
            if let Some(max_spec) = cells[idx].max_width {
                let cap = resolve_non_flex(max_spec, row_rect.width, row_rect.width);
                alloc = alloc.min(cap);
            }
            widths[idx] = alloc;
            leftover = leftover.saturating_sub(alloc);
        }
    }

    // Place cells left-to-right (LTR) or right-to-left (RTL).
    let mut out = Vec::with_capacity(visible.len());
    match dir {
        TextDir::Ltr => {
            let mut cursor_x = row_rect.x;
            for &(idx, _) in &visible {
                let w = widths[idx];
                out.push((idx, Rect::new(cursor_x, row_rect.y, w, row_rect.height)));
                cursor_x = cursor_x.saturating_add(w);
            }
        }
        TextDir::Rtl => {
            let mut cursor_right = row_rect.x.saturating_add(row_rect.width);
            for &(idx, _) in &visible {
                let w = widths[idx];
                cursor_right = cursor_right.saturating_sub(w);
                out.push((idx, Rect::new(cursor_right, row_rect.y, w, row_rect.height)));
            }
        }
    }

    out
}

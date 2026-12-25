//! Pure 2D geometry constraint solver for compiled HTML layout templates.

use super::ast::{
    BodyDef, BorderSpec, CellDef, Padding, ScrollMode, SectionBorder, SectionDef, SectionKind,
    SizeSpec,
};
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
    let mut rigid_entries: Vec<(usize, u16)> = Vec::new();
    let mut scrollable_auto_entries: Vec<(usize, u16, u16)> = Vec::new();
    let mut flex_entries: Vec<(usize, u16, Option<u16>)> = Vec::new();
    let mut flex_min_reserve: u16 = 0;

    // Collect visible sections and classify them as rigid, scrollable-auto, or flex.
    // Reserve declared `min-height` of visible flex sections up front so rigid
    // sections cannot starve a flex section's guaranteed floor on short terminals.
    for (idx, sec) in sections.iter().enumerate() {
        let ev = eval(sec);
        if !ev.visible {
            continue;
        }
        visible_indices.push(idx);

        if let SizeSpec::Flex(weight) = sec.height {
            let active_max = if ev.expanded {
                sec.expanded_max_height.or(sec.max_height)
            } else {
                sec.max_height
            };
            let max_cap = active_max
                .map(|max_spec| resolve_non_flex(max_spec, inner.height, inner.height));
            flex_entries.push((idx, weight.max(1), max_cap));
            if let Some(min_h) = sec.min_height {
                let effective_min = max_cap.map_or(min_h, |cap| min_h.min(cap));
                flex_min_reserve = flex_min_reserve.saturating_add(effective_min);
            }
            continue;
        }

        let effective_content = if matches!(sec.height, SizeSpec::Auto) && ev.content_height > 0 {
            ev.content_height
                .saturating_add(section_border_vertical_overhead(sec.border))
        } else {
            ev.content_height
        };
        let mut desired = resolve_non_flex(sec.height, inner.height, effective_content);
        if let Some(min_h) = sec.min_height {
            desired = desired.max(min_h);
        }
        let active_max = if ev.expanded {
            sec.expanded_max_height.or(sec.max_height)
        } else {
            sec.max_height
        };
        if let Some(max_spec) = active_max {
            let cap = resolve_non_flex(max_spec, inner.height, inner.height);
            desired = desired.min(cap);
        }

        if matches!(sec.height, SizeSpec::Auto) && !matches!(sec.scroll, ScrollMode::None) {
            scrollable_auto_entries.push((idx, desired, sec.min_height.unwrap_or(0)));
        } else {
            rigid_entries.push((idx, desired));
        }
    }

    flex_min_reserve = flex_min_reserve.min(inner.height);
    let mut remaining = inner.height.saturating_sub(flex_min_reserve);

    // Pass 1a: allocate rigid sections (fixed, percent, and non-scrollable auto)
    // first so clocks, banners, plugins, and static rows are never starved by a
    // scrollable height="auto" section (like #menu) that happens to appear earlier.
    for &(idx, desired) in &rigid_entries {
        let h = desired.min(remaining);
        heights[idx] = h;
        remaining = remaining.saturating_sub(h);
    }

    // Pass 1b: allocate scrollable height="auto" sections into remaining space,
    // capped at their natural content height (shrinking when short, scrolling when tall).
    if !scrollable_auto_entries.is_empty() && remaining > 0 {
        let total_desired: u32 = scrollable_auto_entries
            .iter()
            .map(|&(_, d, _)| u32::from(d))
            .sum();
        if total_desired <= u32::from(remaining) {
            for &(idx, desired, _) in &scrollable_auto_entries {
                let h = desired.min(remaining);
                heights[idx] = h;
                remaining = remaining.saturating_sub(h);
            }
        } else {
            let mut leftover = remaining;
            let last_pos = scrollable_auto_entries.len().saturating_sub(1);
            for (pos, &(idx, desired, min_h)) in scrollable_auto_entries.iter().enumerate() {
                let share = if pos == last_pos {
                    leftover.min(desired)
                } else {
                    (((u32::from(remaining) * u32::from(desired)) / total_desired.max(1)) as u16)
                        .max(min_h)
                        .min(desired)
                        .min(leftover)
                };
                heights[idx] = share;
                leftover = leftover.saturating_sub(share);
            }
            remaining = leftover;
        }
    }

    // Release reserved flex min-heights before Pass 2 distributes flex space.
    remaining = remaining.saturating_add(flex_min_reserve);

    // Pass 2: distribute remaining height across flex sections.
    let total_weight: u32 = flex_entries.iter().map(|(_, w, _)| u32::from(*w)).sum();
    if total_weight > 0 && remaining > 0 {
        let mut leftover = remaining;

        // Pass 2a: satisfy declared min_height floors first so sibling flex
        // sections without a floor cannot steal from a floored flex section.
        for &(idx, _, max_cap) in &flex_entries {
            if leftover == 0 {
                break;
            }
            let sec = &sections[idx];
            if let Some(min_h) = sec.min_height {
                let mut floor = min_h.min(leftover);
                if let Some(cap) = max_cap {
                    floor = floor.min(cap);
                }
                heights[idx] = floor;
                leftover = leftover.saturating_sub(floor);
            }
        }

        // Pass 2b: distribute any remaining height proportionally by flex weight.
        if leftover > 0 {
            let distributable = leftover;
            let last_pos = flex_entries.len().saturating_sub(1);
            for (pos, &(idx, weight, max_cap)) in flex_entries.iter().enumerate() {
                if leftover == 0 {
                    break;
                }
                let share = if pos == last_pos {
                    leftover
                } else {
                    ((u32::from(distributable) * u32::from(weight)) / total_weight) as u16
                };
                let mut add = share.min(leftover);
                if let Some(cap) = max_cap {
                    let headroom = cap.saturating_sub(heights[idx]);
                    add = add.min(headroom);
                }
                heights[idx] = heights[idx].saturating_add(add);
                leftover = leftover.saturating_sub(add);
            }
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

/// A flattened screen-space leaf emitted by [`solve_section_tree`].
#[derive(Debug, Clone)]
pub enum SolvedTreeNode<'a> {
    /// A leaf section (e.g. `#menu`, `#plugins`, `#active_tag`, `<hr>`, or
    /// generic `<tbody>`) solved to its exact screen-space `rect` (which may
    /// be constrained horizontally and vertically inside nested `<td>`s).
    Section {
        /// Reference to the leaf [`SectionDef`].
        section: &'a SectionDef,
        /// Solved screen-space rectangle.
        rect: Rect,
    },
    /// A leaf `<td>` cell inside a multi-column container row that does not
    /// contain nested child sections (e.g. a spacer `<td width="50%"></td>` or
    /// static text column alongside a nested `<table>`).
    LeafCell {
        /// Reference to the leaf [`CellDef`].
        cell: &'a CellDef,
        /// Optional parent row token fallback.
        row_token: Option<&'a str>,
        /// Optional parent section token fallback.
        section_token: Option<&'a str>,
        /// Solved screen-space rectangle.
        rect: Rect,
    },
    /// A border-only container box for a `<tbody>` with `border="..."` that
    /// wraps nested child sections (`<td><table>...</table></td>`).
    BorderBox {
        /// Border style to draw around `rect`.
        border: SectionBorder,
        /// Outer screen-space rectangle of the container.
        rect: Rect,
        /// Optional background tint strength percentage (`0..=100`).
        tint: Option<u8>,
        /// Optional background tint color token or literal.
        tint_color: Option<&'a str>,
        /// Resolved tint identifier (`id="..."` or fallback `"tint_N"`).
        tint_id: Option<&'a str>,
    },
}

/// Returns the vertical row overhead required by a [`SectionBorder`].
pub const fn section_border_vertical_overhead(border: SectionBorder) -> u16 {
    match border {
        SectionBorder::None | SectionBorder::Left | SectionBorder::Right => 0,
        SectionBorder::Top | SectionBorder::Bottom => 1,
        SectionBorder::Theme
        | SectionBorder::Single
        | SectionBorder::Double
        | SectionBorder::Rounded => 2,
    }
}

/// Returns the horizontal column overhead required by a [`SectionBorder`].
pub const fn section_border_horizontal_overhead(border: SectionBorder) -> u16 {
    match border {
        SectionBorder::None | SectionBorder::Top | SectionBorder::Bottom => 0,
        SectionBorder::Left | SectionBorder::Right => 1,
        SectionBorder::Theme
        | SectionBorder::Single
        | SectionBorder::Double
        | SectionBorder::Rounded => 2,
    }
}

/// Computes the inner content rectangle after subtracting a [`SectionBorder`].
pub fn inset_by_section_border(rect: Rect, border: SectionBorder) -> Rect {
    match border {
        SectionBorder::None => rect,
        SectionBorder::Top => Rect::new(
            rect.x,
            rect.y.saturating_add(1),
            rect.width,
            rect.height.saturating_sub(1),
        ),
        SectionBorder::Bottom => {
            Rect::new(rect.x, rect.y, rect.width, rect.height.saturating_sub(1))
        }
        SectionBorder::Left => Rect::new(
            rect.x.saturating_add(1),
            rect.y,
            rect.width.saturating_sub(1),
            rect.height,
        ),
        SectionBorder::Right => {
            Rect::new(rect.x, rect.y, rect.width.saturating_sub(1), rect.height)
        }
        SectionBorder::Theme
        | SectionBorder::Single
        | SectionBorder::Double
        | SectionBorder::Rounded => Rect::new(
            rect.x.saturating_add(1),
            rect.y.saturating_add(1),
            rect.width.saturating_sub(2),
            rect.height.saturating_sub(2),
        ),
    }
}

/// Computes the inner content rectangle after subtracting [`Padding`].
pub fn inset_by_padding(rect: Rect, padding: Padding) -> Rect {
    let x = rect.x.saturating_add(padding.left.min(rect.width));
    let y = rect.y.saturating_add(padding.top.min(rect.height));
    let w = rect.width.saturating_sub(padding.horizontal_overhead());
    let h = rect.height.saturating_sub(padding.vertical_overhead());
    Rect::new(x, y, w, h)
}

/// Recursively solves a tree of [`SectionDef`]s (including nested
/// `<td><table>...</table></td>` and block elements inside `<td>`) into
/// screen-space [`SolvedTreeNode`] leaves in exact document order.
pub fn solve_section_tree<'a, F>(
    area: Rect,
    sections: &'a [SectionDef],
    dir: TextDir,
    eval_sec: &F,
) -> Vec<SolvedTreeNode<'a>>
where
    F: Fn(&SectionDef) -> SectionEval,
{
    solve_section_tree_with_styles(area, sections, dir, None, eval_sec)
}

/// Like [`solve_section_tree`], but also applies per-theme `widget-clock:`
/// overrides from `styles` when sizing `width="auto"` clock cells.
pub fn solve_section_tree_with_styles<'a, F>(
    area: Rect,
    sections: &'a [SectionDef],
    dir: TextDir,
    styles: Option<&crate::ResolvedThemeStyles>,
    eval_sec: &F,
) -> Vec<SolvedTreeNode<'a>>
where
    F: Fn(&SectionDef) -> SectionEval,
{
    solve_section_tree_with_width(area, sections, dir, styles, &|sec, _| eval_sec(sec))
}

/// Like [`solve_section_tree_with_styles`], passing each section's available
/// column width (`area.width`) into `eval_sec` so `height="auto"` wrapped text
/// and plugin blocks can measure their wrapped row height.
pub fn solve_section_tree_with_width<'a, F>(
    area: Rect,
    sections: &'a [SectionDef],
    dir: TextDir,
    styles: Option<&crate::ResolvedThemeStyles>,
    eval_sec: &F,
) -> Vec<SolvedTreeNode<'a>>
where
    F: Fn(&SectionDef, u16) -> SectionEval,
{
    let mut out = Vec::new();
    solve_section_tree_into(area, sections, dir, styles, eval_sec, &mut out);
    out
}

fn solve_section_tree_into<'a, F>(
    area: Rect,
    sections: &'a [SectionDef],
    dir: TextDir,
    styles: Option<&crate::ResolvedThemeStyles>,
    eval_sec: &F,
    out: &mut Vec<SolvedTreeNode<'a>>,
) where
    F: Fn(&SectionDef, u16) -> SectionEval,
{
    if area.width == 0 || area.height == 0 || sections.is_empty() {
        return;
    }

    let solved = solve_vertical_sections(area, sections, |s| eval_sec(s, area.width));
    for (sec_idx, sec_rect) in solved {
        if sec_rect.width == 0 || sec_rect.height == 0 {
            continue;
        }
        let sec = &sections[sec_idx];
        if !sec.has_nested_children() {
            out.push(SolvedTreeNode::Section {
                section: sec,
                rect: sec_rect,
            });
            // Emit row/cell tint overlays for non-nested TableBody sections so
            // <tr tint="..."> and <td tint="..."> work in ordinary bands too.
            if let SectionKind::TableBody(rows) = &sec.kind {
                let has_inner_tints = rows.iter().any(|r| {
                    r.tint.is_some()
                        || r.tint_color.is_some()
                        || r.cells
                            .iter()
                            .any(|c| c.tint.is_some() || c.tint_color.is_some())
                });
                if has_inner_tints {
                    let inner = inset_by_padding(
                        inset_by_section_border(sec_rect, sec.border),
                        sec.padding,
                    );
                    if inner.width > 0 && inner.height > 0 && !rows.is_empty() {
                        let has_data_for = rows.iter().any(|r| r.data_for.is_some());
                        let row_count = rows.len() as u16;
                        let base_h = inner.height / row_count;
                        let rem_h = inner.height % row_count;
                        let mut cursor_y = inner.y;
                        for (r_idx, row) in rows.iter().enumerate() {
                            let row_rect = if has_data_for {
                                if row.data_when.as_deref() == Some("divider") {
                                    continue;
                                }
                                // `data-for` template rows describe repeated items over the
                                // full section body rather than fixed vertical fractions.
                                inner
                            } else {
                                let h = base_h + if (r_idx as u16) < rem_h { 1 } else { 0 };
                                if h == 0 {
                                    continue;
                                }
                                let r = Rect::new(inner.x, cursor_y, inner.width, h);
                                cursor_y = cursor_y.saturating_add(h);
                                r
                            };
                            if row.tint.is_some() || row.tint_color.is_some() {
                                out.push(SolvedTreeNode::BorderBox {
                                    border: SectionBorder::None,
                                    rect: row_rect,
                                    tint: row.tint,
                                    tint_color: row.tint_color.as_deref(),
                                    tint_id: row.tint_id.as_deref(),
                                });
                            }
                            if row
                                .cells
                                .iter()
                                .any(|c| c.tint.is_some() || c.tint_color.is_some())
                            {
                                let solved_cells_area = inset_by_padding(row_rect, row.padding);
                                for (c_idx, cell_rect) in
                                    solve_row_cells_2d(solved_cells_area, &row.cells, dir, styles)
                                {
                                    if cell_rect.width == 0 || cell_rect.height == 0 {
                                        continue;
                                    }
                                    let cell = &row.cells[c_idx];
                                    if cell.tint.is_some() || cell.tint_color.is_some() {
                                        out.push(SolvedTreeNode::BorderBox {
                                            border: SectionBorder::None,
                                            rect: cell_rect,
                                            tint: cell.tint,
                                            tint_color: cell.tint_color.as_deref(),
                                            tint_id: cell.tint_id.as_deref(),
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
            }
            continue;
        }

        if sec.border != SectionBorder::None || sec.tint.is_some() || sec.tint_color.is_some() {
            out.push(SolvedTreeNode::BorderBox {
                border: sec.border,
                rect: sec_rect,
                tint: sec.tint,
                tint_color: sec.tint_color.as_deref(),
                tint_id: sec.tint_id.as_deref(),
            });
        }
        let inner = inset_by_padding(inset_by_section_border(sec_rect, sec.border), sec.padding);
        if inner.width == 0 || inner.height == 0 {
            continue;
        }
        let SectionKind::TableBody(rows) = &sec.kind else {
            continue;
        };
        if rows.is_empty() {
            continue;
        }

        let row_count = rows.len() as u16;
        let total_pad_h: u16 = rows
            .iter()
            .map(|r| r.padding.vertical_overhead())
            .fold(0u16, u16::saturating_add);
        let leftover_h = inner.height.saturating_sub(total_pad_h);
        let base_h = leftover_h / row_count;
        let rem_h = leftover_h % row_count;
        let mut cursor_y = inner.y;
        let max_y = inner.y.saturating_add(inner.height);

        for (r_idx, row) in rows.iter().enumerate() {
            if cursor_y >= max_y {
                break;
            }
            let avail_h = max_y - cursor_y;
            let desired_h = row
                .padding
                .vertical_overhead()
                .saturating_add(base_h)
                .saturating_add(if (r_idx as u16) < rem_h { 1 } else { 0 });
            let h = desired_h.min(avail_h);
            if h == 0 {
                continue;
            }
            let row_rect = Rect::new(inner.x, cursor_y, inner.width, h);
            cursor_y = cursor_y.saturating_add(h);
            // Emit a borderless overlay node so row tints compose over section
            // tints without re-drawing any border.
            if row.tint.is_some() || row.tint_color.is_some() {
                out.push(SolvedTreeNode::BorderBox {
                    border: SectionBorder::None,
                    rect: row_rect,
                    tint: row.tint,
                    tint_color: row.tint_color.as_deref(),
                    tint_id: row.tint_id.as_deref(),
                });
            }

            let row_inner = inset_by_padding(row_rect, row.padding);
            if row_inner.width == 0 || row_inner.height == 0 {
                continue;
            }
            let solved_cells = solve_row_cells_2d(row_inner, &row.cells, dir, styles);

            for (c_idx, cell_rect) in solved_cells {
                if cell_rect.width == 0 || cell_rect.height == 0 {
                    continue;
                }
                let orig_cell = &row.cells[c_idx];
                if !orig_cell.children.is_empty() {
                    // Emit the parent cell before recursing so its border and
                    // optional tint render underneath child sections.
                    if orig_cell.border != SectionBorder::None
                        || orig_cell.tint.is_some()
                        || orig_cell.tint_color.is_some()
                    {
                        out.push(SolvedTreeNode::LeafCell {
                            cell: orig_cell,
                            row_token: row.token.as_deref(),
                            section_token: sec.token.as_deref(),
                            rect: cell_rect,
                        });
                    }
                    let child_area = inset_by_padding(
                        inset_by_section_border(cell_rect, orig_cell.border),
                        orig_cell.padding,
                    );
                    solve_section_tree_into(
                        child_area,
                        &orig_cell.children,
                        dir,
                        styles,
                        eval_sec,
                        out,
                    );
                } else {
                    out.push(SolvedTreeNode::LeafCell {
                        cell: orig_cell,
                        row_token: row.token.as_deref(),
                        section_token: sec.token.as_deref(),
                        rect: cell_rect,
                    });
                }
            }
        }
    }
}

/// Solves horizontal cell widths for a 2D table row, reserving natural width for
/// rigid `width="auto"` columns before distributing remaining space to flex cells.
fn solve_row_cells_2d(
    row_rect: Rect,
    cells: &[CellDef],
    dir: TextDir,
    styles: Option<&crate::ResolvedThemeStyles>,
) -> Vec<(usize, Rect)> {
    solve_row_cells_2d_with_ctx(row_rect, cells, dir, styles, None)
}

/// Like [`solve_row_cells_2d`], with optional [`LayoutTextContext`] so macro/plugin
/// cells measure their expanded natural width accurately.
pub(super) fn solve_row_cells_2d_with_ctx(
    row_rect: Rect,
    cells: &[CellDef],
    dir: TextDir,
    styles: Option<&crate::ResolvedThemeStyles>,
    text_ctx: Option<&super::LayoutTextContext<'_>>,
) -> Vec<(usize, Rect)> {
    let mut natural_widths: Vec<Option<u16>> = Vec::with_capacity(cells.len());
    let mut eff_cells: Vec<CellDef> = Vec::with_capacity(cells.len());
    let mut flex_count: u16 = 0;
    let mut rigid_auto_sum: u32 = 0;
    let mut fixed_or_pct_sum: u32 = 0;

    for c in cells {
        let mut cloned = c.clone();
        let nat_w = if cloned.width == SizeSpec::Auto {
            super::natural_cell_content_width_with_styles(c, text_ctx, styles)
        } else {
            None
        };
        match cloned.width {
            SizeSpec::Auto => {
                if let Some(w) = nat_w {
                    let capped = cloned.max_width.map_or(w, |mw| {
                        w.min(resolve_non_flex(mw, row_rect.width, row_rect.width))
                    });
                    rigid_auto_sum += u32::from(capped);
                    natural_widths.push(Some(capped));
                } else {
                    cloned.width = SizeSpec::Flex(cloned.colspan.max(1));
                    flex_count = flex_count.saturating_add(1);
                    natural_widths.push(None);
                }
            }
            SizeSpec::Flex(_) => {
                flex_count = flex_count.saturating_add(1);
                natural_widths.push(None);
            }
            SizeSpec::Fixed(w) => {
                fixed_or_pct_sum += u32::from(w.min(row_rect.width));
                natural_widths.push(None);
            }
            SizeSpec::Percent(p) => {
                fixed_or_pct_sum +=
                    u32::from(resolve_non_flex(SizeSpec::Percent(p), row_rect.width, 0));
                natural_widths.push(None);
            }
        }
        eff_cells.push(cloned);
    }

    let avail_after_fixed = u32::from(row_rect.width).saturating_sub(fixed_or_pct_sum);
    let flex_floor = if flex_count > 0 {
        (u32::from(flex_count) * 12).min(avail_after_fixed / 2)
    } else {
        0
    };
    let rigid_budget = avail_after_fixed.saturating_sub(flex_floor);
    if rigid_auto_sum > rigid_budget && rigid_auto_sum > 0 {
        for w in natural_widths.iter_mut().flatten() {
            *w = ((u32::from(*w) * rigid_budget) / rigid_auto_sum).max(1) as u16;
        }
    }

    solve_row_cells(row_rect, &eff_cells, dir, |cell| {
        let idx = eff_cells
            .iter()
            .position(|ec| std::ptr::eq(ec, cell))
            .unwrap_or(0);
        CellEval {
            visible: true,
            content_width: natural_widths
                .get(idx)
                .and_then(|w| *w)
                .unwrap_or(row_rect.width),
        }
    })
}

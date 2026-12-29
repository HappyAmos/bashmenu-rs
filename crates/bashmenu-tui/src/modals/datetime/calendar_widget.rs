//! Reusable interactive monthly calendar widget (`CalendarWidget`).
//!
//! Designed to be embedded in [`super::DatePickerModal`],
//! [`super::DateTimePickerModal`], or any future modal/panel needing a
//! self-contained date grid with full keyboard and mouse support.

use std::cell::RefCell;

use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;

use super::math::{days_in_month, first_day_offset, month_name, DateValue, FirstWeekday};
use crate::style::ResolvedThemeStyles;

/// High-level event returned by [`CalendarWidget`] input handlers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarEvent {
    /// Input was not handled or caused no state change.
    None,
    /// Selected date or display options changed.
    Changed,
    /// User pressed Enter to confirm the selected date.
    Confirmed,
}

/// Cached screen-space click regions populated during [`CalendarWidget::render`].
#[derive(Debug, Clone, Default)]
struct CalendarHitCache {
    /// Outer widget area from the most recent render pass.
    last_area: Rect,
    /// Click target for the `<` previous-month arrow.
    prev_month_rect: Option<Rect>,
    /// Click target for the `>` next-month arrow.
    next_month_rect: Option<Rect>,
    /// Click targets for each rendered day cell `(rect, date)`.
    day_rects: Vec<(Rect, DateValue)>,
}

/// Interactive monthly calendar grid widget.
#[derive(Debug, Clone)]
pub struct CalendarWidget {
    /// Currently selected date.
    pub selected: DateValue,
    /// Reference "today" date highlighted in the grid.
    pub today: DateValue,
    /// First day of the week (`Sunday` or `Monday`).
    pub first_weekday: FirstWeekday,
    /// Whether to display dimmed previous/next-month dates in leading/trailing empty slots.
    pub show_adjacent_days: bool,
    /// Whether this widget currently owns keyboard focus.
    pub focused: bool,
    /// Cached click regions from the most recent `render()` call.
    hit_cache: RefCell<CalendarHitCache>,
}

impl CalendarWidget {
    /// Creates a new calendar widget initialized to `initial` (with `today` highlighted).
    pub fn new(initial: DateValue) -> Self {
        Self {
            selected: initial,
            today: DateValue::today(),
            first_weekday: FirstWeekday::Sunday,
            show_adjacent_days: true,
            focused: true,
            hit_cache: RefCell::new(CalendarHitCache::default()),
        }
    }

    /// Creates a new calendar widget initialized to today's local date.
    pub fn today() -> Self {
        let today = DateValue::today();
        Self {
            selected: today,
            today,
            first_weekday: FirstWeekday::Sunday,
            show_adjacent_days: true,
            focused: true,
            hit_cache: RefCell::new(CalendarHitCache::default()),
        }
    }

    /// Sets the first day of the week (`Sunday` or `Monday`).
    pub fn with_first_weekday(mut self, first: FirstWeekday) -> Self {
        self.first_weekday = first;
        self
    }

    /// Sets whether dimmed previous/next-month dates fill leading/trailing empty grid slots.
    pub fn with_adjacent_days(mut self, show: bool) -> Self {
        self.show_adjacent_days = show;
        self
    }

    /// Sets whether this widget has active focus styling.
    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    /// Returns `true` if `(col, row)` falls inside this widget's last rendered area.
    pub fn contains_point(&self, col: u16, row: u16) -> bool {
        let a = self.hit_cache.borrow().last_area;
        a.width > 0
            && a.height > 0
            && col >= a.x
            && col < a.x.saturating_add(a.width)
            && row >= a.y
            && row < a.y.saturating_add(a.height)
    }

    /// Handles a keyboard event when this widget is focused.
    pub fn handle_key(&mut self, code: KeyCode, modifiers: KeyModifiers) -> CalendarEvent {
        if modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return CalendarEvent::None;
        }
        match code {
            KeyCode::Left | KeyCode::Char('h') => {
                self.selected = self.selected.add_days(-1);
                CalendarEvent::Changed
            }
            KeyCode::Right | KeyCode::Char('l') => {
                self.selected = self.selected.add_days(1);
                CalendarEvent::Changed
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.selected = self.selected.add_days(-7);
                CalendarEvent::Changed
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.selected = self.selected.add_days(7);
                CalendarEvent::Changed
            }
            KeyCode::PageUp | KeyCode::Char('[') => {
                self.selected = self.selected.add_months(-1);
                CalendarEvent::Changed
            }
            KeyCode::PageDown | KeyCode::Char(']') => {
                self.selected = self.selected.add_months(1);
                CalendarEvent::Changed
            }
            KeyCode::Char('{') => {
                self.selected = self.selected.add_years(-1);
                CalendarEvent::Changed
            }
            KeyCode::Char('}') => {
                self.selected = self.selected.add_years(1);
                CalendarEvent::Changed
            }
            KeyCode::Char('t') | KeyCode::Char('T') => {
                self.today = DateValue::today();
                self.selected = self.today;
                CalendarEvent::Changed
            }
            KeyCode::Char('w') | KeyCode::Char('W') => {
                self.first_weekday = self.first_weekday.toggle();
                CalendarEvent::Changed
            }
            KeyCode::Char('o') | KeyCode::Char('O') => {
                self.show_adjacent_days = !self.show_adjacent_days;
                CalendarEvent::Changed
            }
            KeyCode::Home => {
                self.selected = DateValue::new(self.selected.year, self.selected.month, 1);
                CalendarEvent::Changed
            }
            KeyCode::End => {
                let last = days_in_month(self.selected.year, self.selected.month);
                self.selected = DateValue::new(self.selected.year, self.selected.month, last);
                CalendarEvent::Changed
            }
            KeyCode::Enter => CalendarEvent::Confirmed,
            _ => CalendarEvent::None,
        }
    }

    /// Handles a mouse event using hit-regions recorded during the last `render()`.
    pub fn handle_mouse(&mut self, mouse: MouseEvent) -> CalendarEvent {
        let col = mouse.column;
        let row = mouse.row;
        if !self.contains_point(col, row) {
            return CalendarEvent::None;
        }
        let cache = self.hit_cache.borrow().clone();
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if let Some(r) = cache.prev_month_rect {
                    if rect_contains(r, col, row) {
                        self.selected = self.selected.add_months(-1);
                        return CalendarEvent::Changed;
                    }
                }
                if let Some(r) = cache.next_month_rect {
                    if rect_contains(r, col, row) {
                        self.selected = self.selected.add_months(1);
                        return CalendarEvent::Changed;
                    }
                }
                for &(r, date) in &cache.day_rects {
                    if rect_contains(r, col, row) {
                        self.selected = date;
                        return CalendarEvent::Changed;
                    }
                }
                CalendarEvent::None
            }
            MouseEventKind::ScrollUp => {
                self.selected = self.selected.add_months(-1);
                CalendarEvent::Changed
            }
            MouseEventKind::ScrollDown => {
                self.selected = self.selected.add_months(1);
                CalendarEvent::Changed
            }
            _ => CalendarEvent::None,
        }
    }

    /// Renders the monthly calendar grid centered within `area`.
    ///
    /// Minimum recommended dimensions: `20` columns wide by `8` rows tall
    /// (1 header row + 1 weekday row + 6 day rows).
    pub fn render(&self, area: Rect, buf: &mut Buffer, styles: &ResolvedThemeStyles) {
        self.render_aligned(
            area,
            buf,
            styles,
            bashmenu_core::Align::Center,
            bashmenu_core::VAlign::Middle,
            bashmenu_core::TextDir::Ltr,
        );
    }

    /// Renders the monthly calendar grid within `area` honoring explicit
    /// horizontal (`align`) and vertical (`valign`) placement.
    pub fn render_aligned(
        &self,
        area: Rect,
        buf: &mut Buffer,
        styles: &ResolvedThemeStyles,
        align: bashmenu_core::Align,
        valign: bashmenu_core::VAlign,
        dir: bashmenu_core::TextDir,
    ) {
        let mut cache = self.hit_cache.borrow_mut();
        cache.last_area = area;
        cache.prev_month_rect = None;
        cache.next_month_rect = None;
        cache.day_rects.clear();

        if area.width == 0 || area.height == 0 {
            return;
        }

        let resolved_h = bashmenu_core::resolve_align(align, dir);

        // Compact fallback on very small terminals so the widget never blanks out
        if area.width < 20 || area.height < 8 {
            let fallback: String = self
                .selected
                .format_iso()
                .chars()
                .take(area.width as usize)
                .collect();
            let fw = fallback.chars().count() as u16;
            let fx = match resolved_h {
                bashmenu_core::ResolvedAlign::Left => area.x,
                bashmenu_core::ResolvedAlign::Center => area.x + area.width.saturating_sub(fw) / 2,
                bashmenu_core::ResolvedAlign::Right => area.x + area.width.saturating_sub(fw),
            };
            let fy = area.y + bashmenu_core::valign_offset(valign, area.height, 1);
            let st = if self.focused {
                styles.highlight.add_modifier(Modifier::BOLD)
            } else {
                styles.text
            };
            buf.set_string(fx, fy, &fallback, st);
            return;
        }

        let offset = first_day_offset(self.selected.year, self.selected.month, self.first_weekday);
        let dim = days_in_month(self.selected.year, self.selected.month);
        let week_rows = (offset + dim).div_ceil(7) as u16;
        let content_h = (2 + week_rows).min(area.height);

        let grid_w: u16 = 20;
        let start_x = match resolved_h {
            bashmenu_core::ResolvedAlign::Left => area.x,
            bashmenu_core::ResolvedAlign::Center => area.x + area.width.saturating_sub(grid_w) / 2,
            bashmenu_core::ResolvedAlign::Right => area.x + area.width.saturating_sub(grid_w),
        };
        let mut y = area.y + bashmenu_core::valign_offset(valign, area.height, content_h);

        // Row 0: Month / Year navigation header: `<  December 2026  >`
        let arrow_style = if self.focused {
            styles.accent.add_modifier(Modifier::BOLD)
        } else {
            styles.help_text
        };
        let title_style = if self.focused {
            styles.title.add_modifier(Modifier::BOLD)
        } else {
            styles.text.add_modifier(Modifier::BOLD)
        };

        buf.set_string(start_x, y, "<", arrow_style);
        cache.prev_month_rect = Some(Rect::new(start_x, y, 2, 1));

        let right_x = start_x + grid_w - 1;
        buf.set_string(right_x, y, ">", arrow_style);
        cache.next_month_rect = Some(Rect::new(right_x.saturating_sub(1), y, 2, 1));

        let title = format!(
            "{} {:04}",
            month_name(self.selected.month),
            self.selected.year
        );
        let max_title_w = (grid_w.saturating_sub(4)) as usize;
        let title_clipped: String = title.chars().take(max_title_w).collect();
        let title_x = start_x + (grid_w.saturating_sub(title_clipped.chars().count() as u16)) / 2;
        buf.set_string(title_x, y, &title_clipped, title_style);
        y += 1;

        // Row 1: Weekday headers
        let headers = self.first_weekday.headers();
        for (i, &hdr) in headers.iter().enumerate() {
            let cx = start_x + (i as u16) * 3;
            buf.set_string(cx, y, hdr, styles.help_text);
        }
        y += 1;

        // Rows 2..8: 4..6-row day grid (optionally filling leading/trailing slots with dimmed adjacent-month days)
        let total_cells = (offset + dim).div_ceil(7) * 7;

        // Guard 0001-01 and 9999-12 so adjacent-month spillover never underflows/overflows DateValue bounds.
        let prev_ym = if self.selected.year == 1 && self.selected.month == 1 {
            None
        } else if self.selected.month == 1 {
            Some((self.selected.year - 1, 12u32))
        } else {
            Some((self.selected.year, self.selected.month - 1))
        };
        let next_ym = if self.selected.year == 9999 && self.selected.month == 12 {
            None
        } else if self.selected.month == 12 {
            Some((self.selected.year + 1, 1u32))
        } else {
            Some((self.selected.year, self.selected.month + 1))
        };

        fn draw_adjacent_day(
            buf: &mut Buffer,
            cache: &mut CalendarHitCache,
            styles: &ResolvedThemeStyles,
            today: DateValue,
            cx: u16,
            cy: u16,
            date: DateValue,
        ) {
            let adj_style = if date == today {
                styles
                    .help_text
                    .add_modifier(Modifier::DIM | Modifier::UNDERLINED)
            } else {
                styles.help_text.add_modifier(Modifier::DIM)
            };
            let label = format!("{:2}", date.day);
            buf.set_string(cx, cy, &label, adj_style);
            cache.day_rects.push((Rect::new(cx, cy, 2, 1), date));
        }

        for slot in 0..total_cells {
            let row_idx = (slot / 7) as u16;
            let col_idx = (slot % 7) as u16;
            let cy = y + row_idx;
            if cy >= area.y + area.height {
                break;
            }
            let cx = start_x + col_idx * 3;

            if slot < offset {
                if !self.show_adjacent_days {
                    continue;
                }
                if let Some((py, pm)) = prev_ym {
                    let prev_dim = days_in_month(py, pm);
                    // Map slot 0..offset onto the final `offset` days of the previous month.
                    let day = prev_dim - (offset - 1 - slot);
                    draw_adjacent_day(
                        buf,
                        &mut cache,
                        styles,
                        self.today,
                        cx,
                        cy,
                        DateValue {
                            year: py,
                            month: pm,
                            day,
                        },
                    );
                }
            } else if slot < offset + dim {
                let day = slot - offset + 1;
                let date = DateValue {
                    year: self.selected.year,
                    month: self.selected.month,
                    day,
                };
                let is_selected = day == self.selected.day;
                let is_today = date == self.today;

                let cell_style = if is_selected {
                    if self.focused {
                        styles.highlight.add_modifier(Modifier::BOLD)
                    } else {
                        styles
                            .accent
                            .add_modifier(Modifier::BOLD | Modifier::REVERSED)
                    }
                } else if is_today {
                    styles
                        .accent
                        .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
                } else {
                    styles.text
                };

                let label = format!("{:2}", day);
                buf.set_string(cx, cy, &label, cell_style);
                cache.day_rects.push((Rect::new(cx, cy, 2, 1), date));
            } else {
                if !self.show_adjacent_days {
                    continue;
                }
                if let Some((ny, nm)) = next_ym {
                    let day = slot - (offset + dim) + 1;
                    draw_adjacent_day(
                        buf,
                        &mut cache,
                        styles,
                        self.today,
                        cx,
                        cy,
                        DateValue {
                            year: ny,
                            month: nm,
                            day,
                        },
                    );
                }
            }
        }
    }
}

fn rect_contains(r: Rect, col: u16, row: u16) -> bool {
    col >= r.x
        && col < r.x.saturating_add(r.width)
        && row >= r.y
        && row < r.y.saturating_add(r.height)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_widget_keyboard_navigation() {
        let mut cal = CalendarWidget::new(DateValue::new(2026, 12, 28));
        assert_eq!(
            cal.handle_key(KeyCode::Right, KeyModifiers::NONE),
            CalendarEvent::Changed
        );
        assert_eq!(cal.selected, DateValue::new(2026, 12, 29));

        assert_eq!(
            cal.handle_key(KeyCode::Down, KeyModifiers::NONE),
            CalendarEvent::Changed
        );
        assert_eq!(cal.selected, DateValue::new(2027, 1, 5));

        assert_eq!(
            cal.handle_key(KeyCode::PageUp, KeyModifiers::NONE),
            CalendarEvent::Changed
        );
        assert_eq!(cal.selected, DateValue::new(2026, 12, 5));

        assert_eq!(
            cal.handle_key(KeyCode::Char('w'), KeyModifiers::NONE),
            CalendarEvent::Changed
        );
        assert_eq!(cal.first_weekday, FirstWeekday::Monday);

        assert_eq!(
            cal.handle_key(KeyCode::Enter, KeyModifiers::NONE),
            CalendarEvent::Confirmed
        );
    }

    #[test]
    fn calendar_widget_mouse_clicks() {
        let mut cal = CalendarWidget::new(DateValue::new(2026, 12, 28));
        let styles = ResolvedThemeStyles::default();
        let area = Rect::new(0, 0, 24, 9);
        let mut buf = Buffer::empty(area);
        cal.render(area, &mut buf, &styles);

        let next = cal
            .hit_cache
            .borrow()
            .next_month_rect
            .expect("next arrow rect");
        let ev = cal.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: next.x,
            row: next.y,
            modifiers: KeyModifiers::NONE,
        });
        assert_eq!(ev, CalendarEvent::Changed);
        assert_eq!(cal.selected.month, 1);
        assert_eq!(cal.selected.year, 2027);
    }

    #[test]
    fn calendar_widget_adjacent_days_render_click_and_toggle() {
        let mut cal = CalendarWidget::new(DateValue::new(2026, 12, 28));
        assert!(cal.show_adjacent_days);
        let styles = ResolvedThemeStyles::default();
        let area = Rect::new(0, 0, 24, 9);
        let mut buf = Buffer::empty(area);
        cal.render(area, &mut buf, &styles);

        // Dec 2026 (Sun-first) has Nov 29..30 leading and Jan 1..2 trailing (35 cells total).
        let rects = cal.hit_cache.borrow().day_rects.clone();
        assert_eq!(rects.len(), 35);
        assert_eq!(rects[0].1, DateValue::new(2026, 11, 29));
        assert_eq!(rects[1].1, DateValue::new(2026, 11, 30));
        assert_eq!(rects[2].1, DateValue::new(2026, 12, 1));
        assert_eq!(rects[33].1, DateValue::new(2027, 1, 1));
        assert_eq!(rects[34].1, DateValue::new(2027, 1, 2));

        // Clicking leading Nov 29, 2026 jumps directly to that date.
        let nov29_rect = rects[0].0;
        let ev_prev = cal.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: nov29_rect.x,
            row: nov29_rect.y,
            modifiers: KeyModifiers::NONE,
        });
        assert_eq!(ev_prev, CalendarEvent::Changed);
        assert_eq!(cal.selected, DateValue::new(2026, 11, 29));

        // Reset to Dec 2026 and click trailing Jan 2, 2027.
        cal.selected = DateValue::new(2026, 12, 28);
        cal.render(area, &mut buf, &styles);
        let jan2_rect = cal.hit_cache.borrow().day_rects[34].0;
        let ev = cal.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: jan2_rect.x,
            row: jan2_rect.y,
            modifiers: KeyModifiers::NONE,
        });
        assert_eq!(ev, CalendarEvent::Changed);
        assert_eq!(cal.selected, DateValue::new(2027, 1, 2));

        // Pressing 'o' / 'O' toggles adjacent days; Ctrl+O is ignored.
        assert_eq!(
            cal.handle_key(KeyCode::Char('o'), KeyModifiers::CONTROL),
            CalendarEvent::None
        );
        assert!(cal.show_adjacent_days);
        assert_eq!(
            cal.handle_key(KeyCode::Char('o'), KeyModifiers::NONE),
            CalendarEvent::Changed
        );
        assert!(!cal.show_adjacent_days);
        let mut buf2 = Buffer::empty(area);
        cal.render(area, &mut buf2, &styles);
        assert_eq!(cal.hit_cache.borrow().day_rects.len(), 31);
        assert_eq!(
            cal.handle_key(KeyCode::Char('O'), KeyModifiers::NONE),
            CalendarEvent::Changed
        );
        assert!(cal.show_adjacent_days);

        // Leap-year March 2024 (Sun-first) includes Feb 29, 2024 in leading row,
        // and when `today` falls on an adjacent day it renders with DIM | UNDERLINED.
        let mut leap_cal = CalendarWidget::new(DateValue::new(2024, 3, 15));
        leap_cal.today = DateValue::new(2024, 2, 29);
        let mut buf_leap = Buffer::empty(area);
        leap_cal.render(area, &mut buf_leap, &styles);
        let feb29_entry = leap_cal
            .hit_cache
            .borrow()
            .day_rects
            .iter()
            .copied()
            .find(|(_, d)| *d == DateValue::new(2024, 2, 29))
            .expect("March 2024 leading row should contain Feb 29, 2024");
        let feb29_mod = buf_leap[(feb29_entry.0.x, feb29_entry.0.y)].modifier;
        assert!(feb29_mod.contains(Modifier::DIM | Modifier::UNDERLINED));

        // Year boundaries 0001-01 and 9999-12 never emit out-of-range prev/next dates.
        let min_cal = CalendarWidget::new(DateValue::new(1, 1, 1));
        let mut buf_min = Buffer::empty(area);
        min_cal.render(area, &mut buf_min, &styles);
        let min_rects = min_cal.hit_cache.borrow().day_rects.clone();
        assert_eq!(min_rects.len(), 34);
        assert!(min_rects
            .iter()
            .all(|(_, d)| d.year == 1 && (d.month == 1 || d.month == 2)));

        let max_cal = CalendarWidget::new(DateValue::new(9999, 12, 31));
        let mut buf_max = Buffer::empty(area);
        max_cal.render(area, &mut buf_max, &styles);
        let max_rects = max_cal.hit_cache.borrow().day_rects.clone();
        assert_eq!(max_rects.len(), 34);
        assert!(max_rects
            .iter()
            .all(|(_, d)| d.year == 9999 && (d.month == 11 || d.month == 12)));
    }
}

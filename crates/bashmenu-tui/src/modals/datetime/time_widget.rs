//! Reusable interactive time spinner widget (`TimeWidget`).
//!
//! Supports 12-hour (AM/PM, default) and 24-hour modes, optional seconds,
//! direct digit entry, keyboard stepping, mouse click on `▲`/`▼` arrows, and
//! scroll wheel adjustment.

use std::cell::RefCell;

use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;

use super::math::TimeValue;
use crate::style::ResolvedThemeStyles;

/// Active column inside [`TimeWidget`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TimeField {
    /// Hour column (`01..=12` or `00..=23`).
    #[default]
    Hour,
    /// Minute column (`00..=59`).
    Minute,
    /// Optional second column (`00..=59`).
    Second,
    /// AM/PM meridiem toggle (12-hour mode only).
    Meridiem,
}

/// High-level event returned by [`TimeWidget`] input handlers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeEvent {
    /// Input was not handled or caused no state change.
    None,
    /// Time value, active column, or display mode changed.
    Changed,
    /// User pressed Enter to confirm the selected time.
    Confirmed,
}

/// Cached screen-space hit targets for one spinner column.
#[derive(Debug, Clone, Copy)]
struct FieldHit {
    /// Column represented by these rects.
    field: TimeField,
    /// Click target for the `▲` increment arrow.
    up_rect: Rect,
    /// Click target for the numeric/meridiem value cell.
    val_rect: Rect,
    /// Click target for the `▼` decrement arrow.
    down_rect: Rect,
}

/// Cached geometry recorded during [`TimeWidget::render`] for layout-independent mouse hits.
#[derive(Debug, Clone, Default)]
struct TimeHitCache {
    /// Outer widget area from the most recent render pass.
    last_area: Rect,
    /// Per-column hit targets in display order.
    field_hits: Vec<FieldHit>,
}

/// Interactive wall-clock time spinner widget.
#[derive(Debug, Clone)]
pub struct TimeWidget {
    /// Currently selected time of day.
    pub value: TimeValue,
    /// When `false` (default), displays 12-hour clock with AM/PM column.
    pub use_24h: bool,
    /// When `true`, displays a seconds (`:SS`) column.
    pub show_seconds: bool,
    /// Currently active spinner column.
    pub active_field: TimeField,
    /// Whether this widget currently owns keyboard focus.
    pub focused: bool,
    /// Optional first digit buffered during direct numeric entry.
    digit_buf: Option<u32>,
    /// Cached geometry from the most recent `render()` call.
    hit_cache: RefCell<TimeHitCache>,
}

impl TimeWidget {
    /// Creates a new time widget initialized to `initial` (12-hour, `HH:MM` default).
    pub fn new(initial: TimeValue) -> Self {
        Self {
            value: initial,
            use_24h: false,
            show_seconds: false,
            active_field: TimeField::Hour,
            focused: true,
            digit_buf: None,
            hit_cache: RefCell::new(TimeHitCache::default()),
        }
    }

    /// Creates a new time widget initialized to the current local wall-clock time.
    pub fn now() -> Self {
        Self::new(TimeValue::now())
    }

    /// Enables or disables 24-hour mode (`false` = 12h AM/PM default).
    pub fn with_24h(mut self, use_24h: bool) -> Self {
        self.use_24h = use_24h;
        self.normalize_active_field();
        self
    }

    /// Enables or disables the seconds column (`false` = `HH:MM` default).
    pub fn with_seconds(mut self, show_seconds: bool) -> Self {
        self.show_seconds = show_seconds;
        self.normalize_active_field();
        self
    }

    /// Sets whether this widget has active focus styling.
    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
        if !focused {
            self.digit_buf = None;
        }
    }

    /// Returns the formatted string for the current value and display mode.
    pub fn formatted(&self) -> String {
        self.value.format(self.use_24h, self.show_seconds)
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

    fn visible_fields(&self) -> Vec<TimeField> {
        let mut fields = vec![TimeField::Hour, TimeField::Minute];
        if self.show_seconds {
            fields.push(TimeField::Second);
        }
        if !self.use_24h {
            fields.push(TimeField::Meridiem);
        }
        fields
    }

    fn normalize_active_field(&mut self) {
        let fields = self.visible_fields();
        if !fields.contains(&self.active_field) {
            self.active_field = *fields.last().unwrap_or(&TimeField::Hour);
        }
    }

    fn step_field(&mut self, field: TimeField, delta: i32) {
        self.digit_buf = None;
        match field {
            TimeField::Hour => {
                if self.use_24h {
                    let next = (self.value.hour as i32 + delta).rem_euclid(24) as u32;
                    self.value.hour = next;
                } else {
                    let (h12, is_pm) = self.value.to_12h();
                    let next_h12 = ((h12 as i32 - 1 + delta).rem_euclid(12) + 1) as u32;
                    self.value.set_12h(next_h12, is_pm);
                }
            }
            TimeField::Minute => {
                self.value.minute = (self.value.minute as i32 + delta).rem_euclid(60) as u32;
            }
            TimeField::Second => {
                self.value.second = (self.value.second as i32 + delta).rem_euclid(60) as u32;
            }
            TimeField::Meridiem => {
                self.value.hour = (self.value.hour + 12) % 24;
            }
        }
    }

    fn push_digit(&mut self, d: u32) -> bool {
        match self.active_field {
            TimeField::Hour => {
                let (max_val, min_val) = if self.use_24h { (23, 0) } else { (12, 1) };
                if let Some(first) = self.digit_buf.take() {
                    let combined = first * 10 + d;
                    if combined >= min_val && combined <= max_val {
                        if self.use_24h {
                            self.value.hour = combined;
                        } else {
                            let (_, is_pm) = self.value.to_12h();
                            self.value.set_12h(combined, is_pm);
                        }
                        return true;
                    }
                }
                if self.use_24h {
                    self.value.hour = d.min(23);
                    if d <= 2 {
                        self.digit_buf = Some(d);
                    }
                } else {
                    let (_, is_pm) = self.value.to_12h();
                    if d == 0 {
                        self.digit_buf = Some(0);
                    } else {
                        self.value.set_12h(d, is_pm);
                        if d == 1 {
                            self.digit_buf = Some(1);
                        }
                    }
                }
                true
            }
            TimeField::Minute => {
                if let Some(first) = self.digit_buf.take() {
                    let combined = first * 10 + d;
                    if combined <= 59 {
                        self.value.minute = combined;
                        return true;
                    }
                }
                self.value.minute = d;
                if d <= 5 {
                    self.digit_buf = Some(d);
                }
                true
            }
            TimeField::Second => {
                if let Some(first) = self.digit_buf.take() {
                    let combined = first * 10 + d;
                    if combined <= 59 {
                        self.value.second = combined;
                        return true;
                    }
                }
                self.value.second = d;
                if d <= 5 {
                    self.digit_buf = Some(d);
                }
                true
            }
            TimeField::Meridiem => false,
        }
    }

    /// Handles a keyboard event when this widget is focused.
    pub fn handle_key(&mut self, code: KeyCode, modifiers: KeyModifiers) -> TimeEvent {
        if modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return TimeEvent::None;
        }
        match code {
            KeyCode::Left | KeyCode::Char('h') => {
                self.digit_buf = None;
                let fields = self.visible_fields();
                if let Some(idx) = fields.iter().position(|&f| f == self.active_field) {
                    let prev = if idx == 0 { fields.len() - 1 } else { idx - 1 };
                    self.active_field = fields[prev];
                }
                TimeEvent::Changed
            }
            KeyCode::Right | KeyCode::Char('l') => {
                self.digit_buf = None;
                let fields = self.visible_fields();
                if let Some(idx) = fields.iter().position(|&f| f == self.active_field) {
                    self.active_field = fields[(idx + 1) % fields.len()];
                }
                TimeEvent::Changed
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.step_field(self.active_field, 1);
                TimeEvent::Changed
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.step_field(self.active_field, -1);
                TimeEvent::Changed
            }
            KeyCode::Char('a') | KeyCode::Char('A') if !self.use_24h => {
                self.digit_buf = None;
                let (h12, _) = self.value.to_12h();
                self.value.set_12h(h12, false);
                TimeEvent::Changed
            }
            KeyCode::Char('p') | KeyCode::Char('P') if !self.use_24h => {
                self.digit_buf = None;
                let (h12, _) = self.value.to_12h();
                self.value.set_12h(h12, true);
                TimeEvent::Changed
            }
            KeyCode::Char(' ') if self.active_field == TimeField::Meridiem => {
                self.step_field(TimeField::Meridiem, 1);
                TimeEvent::Changed
            }
            KeyCode::Char('f') | KeyCode::Char('F') => {
                self.digit_buf = None;
                self.use_24h = !self.use_24h;
                self.normalize_active_field();
                TimeEvent::Changed
            }
            KeyCode::Char('s') | KeyCode::Char('S') => {
                self.digit_buf = None;
                self.show_seconds = !self.show_seconds;
                self.normalize_active_field();
                TimeEvent::Changed
            }
            KeyCode::Char('n') | KeyCode::Char('N') => {
                self.digit_buf = None;
                self.value = TimeValue::now();
                TimeEvent::Changed
            }
            KeyCode::Char(c) if c.is_ascii_digit() => {
                if let Some(d) = c.to_digit(10) {
                    if self.push_digit(d) {
                        return TimeEvent::Changed;
                    }
                }
                TimeEvent::None
            }
            KeyCode::Enter => TimeEvent::Confirmed,
            _ => TimeEvent::None,
        }
    }

    /// Handles a mouse event using hit-regions recorded during the last `render()`.
    pub fn handle_mouse(&mut self, mouse: MouseEvent) -> TimeEvent {
        let col = mouse.column;
        let row = mouse.row;
        if !self.contains_point(col, row) {
            return TimeEvent::None;
        }
        let hits = self.hit_cache.borrow().field_hits.clone();
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                for hit in hits {
                    if rect_contains(hit.up_rect, col, row) {
                        self.active_field = hit.field;
                        self.step_field(hit.field, 1);
                        return TimeEvent::Changed;
                    }
                    if rect_contains(hit.down_rect, col, row) {
                        self.active_field = hit.field;
                        self.step_field(hit.field, -1);
                        return TimeEvent::Changed;
                    }
                    if rect_contains(hit.val_rect, col, row) {
                        self.digit_buf = None;
                        self.active_field = hit.field;
                        if hit.field == TimeField::Meridiem {
                            self.step_field(TimeField::Meridiem, 1);
                        }
                        return TimeEvent::Changed;
                    }
                }
                TimeEvent::None
            }
            MouseEventKind::ScrollUp => {
                let target = hits
                    .iter()
                    .find(|h| {
                        col >= h.val_rect.x && col < h.val_rect.x.saturating_add(h.val_rect.width)
                    })
                    .map(|h| h.field)
                    .unwrap_or(self.active_field);
                self.active_field = target;
                self.step_field(target, 1);
                TimeEvent::Changed
            }
            MouseEventKind::ScrollDown => {
                let target = hits
                    .iter()
                    .find(|h| {
                        col >= h.val_rect.x && col < h.val_rect.x.saturating_add(h.val_rect.width)
                    })
                    .map(|h| h.field)
                    .unwrap_or(self.active_field);
                self.active_field = target;
                self.step_field(target, -1);
                TimeEvent::Changed
            }
            _ => TimeEvent::None,
        }
    }

    /// Renders the interactive time spinner centered within `area`.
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

    /// Renders the interactive time spinner within `area` honoring explicit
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
        cache.field_hits.clear();

        if area.width == 0 || area.height == 0 {
            return;
        }

        let resolved_h = bashmenu_core::resolve_align(align, dir);
        let fields = self.visible_fields();
        let (h12, is_pm) = self.value.to_12h();

        let mut total_w: u16 = 0;
        for (i, &f) in fields.iter().enumerate() {
            if i > 0 {
                total_w += if f == TimeField::Meridiem { 2 } else { 3 };
            }
            total_w += 4;
        }

        // Compact clipped fallback when the slot is too narrow/short for full spinner columns
        if area.width < total_w || area.height < 3 {
            let fallback: String = self.formatted().chars().take(area.width as usize).collect();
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

        let start_x = match resolved_h {
            bashmenu_core::ResolvedAlign::Left => area.x,
            bashmenu_core::ResolvedAlign::Center => area.x + area.width.saturating_sub(total_w) / 2,
            bashmenu_core::ResolvedAlign::Right => area.x + area.width.saturating_sub(total_w),
        };
        let show_labels = area.height >= 5;
        let block_h: u16 = if show_labels { 5 } else { 3 };
        let start_y = area.y + bashmenu_core::valign_offset(valign, area.height, block_h);

        let label_y = start_y;
        let up_y = if show_labels { start_y + 1 } else { start_y };
        let val_y = up_y + 1;
        let down_y = val_y + 1;
        let mode_y = down_y + 1;

        let mut x = start_x;
        for (i, &field) in fields.iter().enumerate() {
            if i > 0 {
                if field == TimeField::Meridiem {
                    x += 2;
                } else {
                    buf.set_string(x + 1, val_y, ":", styles.text.add_modifier(Modifier::BOLD));
                    x += 3;
                }
            }

            let is_active = self.focused && self.active_field == field;
            let (col_label, val_text) = match field {
                TimeField::Hour => {
                    let h = if self.use_24h { self.value.hour } else { h12 };
                    ("HR", format!(" {:02} ", h))
                }
                TimeField::Minute => ("MIN", format!(" {:02} ", self.value.minute)),
                TimeField::Second => ("SEC", format!(" {:02} ", self.value.second)),
                TimeField::Meridiem => ("", if is_pm { " PM ".into() } else { " AM ".into() }),
            };

            if show_labels && !col_label.is_empty() {
                let lx = x + (4u16.saturating_sub(col_label.len() as u16)) / 2;
                buf.set_string(lx, label_y, col_label, styles.help_text);
            }

            let arrow_style = if is_active {
                styles.accent.add_modifier(Modifier::BOLD)
            } else {
                styles.help_text
            };
            let val_style = if is_active {
                styles.highlight.add_modifier(Modifier::BOLD)
            } else if self.focused {
                styles.text.add_modifier(Modifier::BOLD)
            } else {
                styles.text
            };

            buf.set_string(x + 1, up_y, "▲", arrow_style);
            buf.set_string(x, val_y, &val_text, val_style);
            buf.set_string(x + 1, down_y, "▼", arrow_style);

            cache.field_hits.push(FieldHit {
                field,
                up_rect: Rect::new(x, up_y, 4, 1),
                val_rect: Rect::new(x, val_y, 4, 1),
                down_rect: Rect::new(x, down_y, 4, 1),
            });

            x += 4;
        }

        if show_labels && mode_y < area.y + area.height {
            let mode_str = match (self.use_24h, self.show_seconds) {
                (true, true) => "[24h:s] f:12h s:sec",
                (true, false) => "[24h] f:12h s:sec",
                (false, true) => "[12h:s] f:24h s:sec",
                (false, false) => "[12h] f:24h s:sec",
            };
            let clipped: String = mode_str.chars().take(area.width as usize).collect();
            let cw = clipped.chars().count() as u16;
            let mx = match resolved_h {
                bashmenu_core::ResolvedAlign::Left => area.x,
                bashmenu_core::ResolvedAlign::Center => area.x + area.width.saturating_sub(cw) / 2,
                bashmenu_core::ResolvedAlign::Right => area.x + area.width.saturating_sub(cw),
            };
            buf.set_string(mx, mode_y, &clipped, styles.help_text);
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
    fn time_widget_defaults_to_12h_and_steps() {
        let mut tw = TimeWidget::new(TimeValue::new(13, 5, 0));
        assert!(!tw.use_24h);
        assert!(!tw.show_seconds);
        assert_eq!(tw.formatted(), "01:05 PM");

        assert_eq!(
            tw.handle_key(KeyCode::Up, KeyModifiers::NONE),
            TimeEvent::Changed
        );
        assert_eq!(tw.formatted(), "02:05 PM");

        assert_eq!(
            tw.handle_key(KeyCode::Char('f'), KeyModifiers::NONE),
            TimeEvent::Changed
        );
        assert!(tw.use_24h);
        assert_eq!(tw.formatted(), "14:05");

        assert_eq!(
            tw.handle_key(KeyCode::Char('s'), KeyModifiers::NONE),
            TimeEvent::Changed
        );
        assert!(tw.show_seconds);
        assert_eq!(tw.formatted(), "14:05:00");
    }

    #[test]
    fn time_widget_direct_digit_entry() {
        let mut tw = TimeWidget::new(TimeValue::new(9, 0, 0));
        tw.handle_key(KeyCode::Right, KeyModifiers::NONE);
        tw.handle_key(KeyCode::Char('4'), KeyModifiers::NONE);
        tw.handle_key(KeyCode::Char('5'), KeyModifiers::NONE);
        assert_eq!(tw.value.minute, 45);
    }

    #[test]
    fn time_widget_mouse_up_arrow() {
        let mut tw = TimeWidget::new(TimeValue::new(10, 30, 0));
        let styles = ResolvedThemeStyles::default();
        let area = Rect::new(0, 0, 26, 6);
        let mut buf = Buffer::empty(area);
        tw.render(area, &mut buf, &styles);

        let hr_up = tw.hit_cache.borrow().field_hits[0].up_rect;
        let ev = tw.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: hr_up.x + 1,
            row: hr_up.y,
            modifiers: KeyModifiers::NONE,
        });
        assert_eq!(ev, TimeEvent::Changed);
        assert_eq!(tw.value.hour, 11);
    }

    #[test]
    fn time_widget_narrow_area_never_overflows() {
        let tw = TimeWidget::new(TimeValue::new(13, 45, 59)).with_seconds(true);
        let styles = ResolvedThemeStyles::default();
        let full = Rect::new(0, 0, 30, 6);
        let slot = Rect::new(2, 1, 14, 5); // narrower than 12h+sec (24 cols)
        let mut buf = Buffer::empty(full);
        tw.render(slot, &mut buf, &styles);
        // Ensure nothing was painted to the right of `slot`
        for y in 0..full.height {
            for x in (slot.x + slot.width)..full.width {
                assert_eq!(buf[(x, y)].symbol(), " ");
            }
        }
    }
}

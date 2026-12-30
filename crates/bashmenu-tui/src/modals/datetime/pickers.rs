//! Modular Date, Time, and Date-Time picker modals composed from the reusable
//! [`CalendarWidget`] and [`TimeWidget`] building blocks.

use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;

use super::calendar_widget::{CalendarEvent, CalendarWidget};
use super::math::{DateValue, FirstWeekday, TimeValue};
use super::time_widget::{TimeEvent, TimeWidget};
use crate::style::ResolvedThemeStyles;

const DATE_PICKER_W: u16 = 50;
const DATE_PICKER_H: u16 = 16;
const TIME_PICKER_W: u16 = 40;
const TIME_PICKER_H: u16 = 13;
const DATETIME_PICKER_W: u16 = 64;
const DATETIME_PICKER_H: u16 = 17;

/// Shared result action for [`DatePickerModal`], [`TimePickerModal`], and [`DateTimePickerModal`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DateTimePickerAction {
    /// Keep the modal open.
    None,
    /// User confirmed the formatted selection string.
    Confirmed(String),
    /// User cancelled the picker (`Esc` / `q` / close button).
    Cancelled,
}

/// Active focus panel inside [`DateTimePickerModal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DateTimeFocus {
    /// Calendar grid on the left/top.
    #[default]
    Date,
    /// Time spinner on the right/bottom.
    Time,
}

impl DateTimeFocus {
    /// Toggles between Date and Time panels.
    pub const fn toggle(self) -> Self {
        match self {
            Self::Date => Self::Time,
            Self::Time => Self::Date,
        }
    }
}

/// Helper to draw an aligned single-line text into `slot`.
fn draw_aligned_line(
    buf: &mut Buffer,
    slot: Rect,
    text: &str,
    style: ratatui::style::Style,
    align: bashmenu_core::Align,
    valign: bashmenu_core::VAlign,
    dir: bashmenu_core::TextDir,
) {
    if slot.width == 0 || slot.height == 0 {
        return;
    }
    let mut clipped = String::new();
    let mut cw: u16 = 0;
    for ch in text.chars() {
        let w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0) as u16;
        if cw.saturating_add(w) > slot.width {
            break;
        }
        clipped.push(ch);
        cw = cw.saturating_add(w);
    }
    let x = match bashmenu_core::resolve_align(align, dir) {
        bashmenu_core::ResolvedAlign::Left => slot.x,
        bashmenu_core::ResolvedAlign::Center => slot.x + slot.width.saturating_sub(cw) / 2,
        bashmenu_core::ResolvedAlign::Right => slot.x + slot.width.saturating_sub(cw),
    };
    let y = slot.y + bashmenu_core::valign_offset(valign, slot.height, 1);
    buf.set_string(x, y, &clipped, style);
}

/// Helper to draw an aligned wrapped 1–2 line footer inside `slot`.
fn draw_footer(
    buf: &mut Buffer,
    slot: Rect,
    footer: &str,
    style: ratatui::style::Style,
    align: bashmenu_core::Align,
    valign: bashmenu_core::VAlign,
    dir: bashmenu_core::TextDir,
) {
    if slot.width == 0 || slot.height == 0 {
        return;
    }
    let tokens: Vec<&str> = footer
        .split("  ")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let lines = crate::modals::note_viewer::wrap_footer_tokens(&tokens, slot.width as usize);
    let count = lines.len().min(slot.height as usize);
    let start_y = slot.y + bashmenu_core::valign_offset(valign, slot.height, count as u16);
    let resolved_h = bashmenu_core::resolve_align(align, dir);
    for (i, line) in lines.iter().take(count).enumerate() {
        let lw = unicode_width::UnicodeWidthStr::width(line.as_str()) as u16;
        let x = match resolved_h {
            bashmenu_core::ResolvedAlign::Left => slot.x,
            bashmenu_core::ResolvedAlign::Center => slot.x + slot.width.saturating_sub(lw) / 2,
            bashmenu_core::ResolvedAlign::Right => slot.x + slot.width.saturating_sub(lw),
        };
        buf.set_string(x, start_y + i as u16, line, style);
    }
}

// =============================================================================
// 1. DatePickerModal
// =============================================================================

/// Popup Date Picker modal built on [`CalendarWidget`] (`modal-datepicker.html`).
#[derive(Debug, Clone)]
pub struct DatePickerModal {
    /// Modal window title.
    pub title: String,
    /// Reusable interactive calendar grid.
    pub calendar: CalendarWidget,
    /// Footer keybind hint string.
    pub footer: String,
}

impl DatePickerModal {
    /// Creates a new Date Picker initialized to today's local date.
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            calendar: CalendarWidget::today(),
            footer:
                "Arrows:Day  [/]:Month  {/}:Year  t:Today  w:Mon/Sun  o:Adj  Enter:OK  Esc:Cancel"
                    .to_string(),
        }
    }

    /// Initializes the picker to a specific starting [`DateValue`].
    pub fn with_initial_date(mut self, date: DateValue) -> Self {
        self.calendar.selected = date;
        self
    }

    /// Configures the first weekday (`Sunday` or `Monday`).
    pub fn with_first_weekday(mut self, first: FirstWeekday) -> Self {
        self.calendar = self.calendar.with_first_weekday(first);
        self
    }

    /// Configures whether dimmed previous/next-month dates fill leading/trailing grid slots.
    pub fn with_adjacent_days(mut self, show: bool) -> Self {
        self.calendar = self.calendar.with_adjacent_days(show);
        self
    }

    /// Overrides the footer hint line.
    pub fn with_footer(mut self, footer: impl Into<String>) -> Self {
        self.footer = footer.into();
        self
    }

    /// Returns the currently selected date formatted as `YYYY-MM-DD`.
    pub fn formatted_value(&self) -> String {
        self.calendar.selected.format_iso()
    }

    /// Returns the outer dialog rectangle for a given terminal `area`.
    pub fn dialog_rect(&self, area: Rect) -> Rect {
        let layout = crate::active_modal_layout(crate::ModalLayoutKind::DatePicker);
        let flags = crate::ModalEvalFlags::default();
        super::super::frame::solve_modal_in_area(
            area,
            DATE_PICKER_W,
            DATE_PICKER_H,
            &layout,
            &flags,
        )
        .window_rect
    }

    /// Handles keyboard input.
    pub fn handle_key(&mut self, code: KeyCode, modifiers: KeyModifiers) -> DateTimePickerAction {
        if modifiers.contains(KeyModifiers::CONTROL)
            && matches!(code, KeyCode::Char('c') | KeyCode::Char('q'))
        {
            return DateTimePickerAction::Cancelled;
        }
        match code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') => {
                DateTimePickerAction::Cancelled
            }
            _ => match self.calendar.handle_key(code, modifiers) {
                CalendarEvent::Confirmed => DateTimePickerAction::Confirmed(self.formatted_value()),
                CalendarEvent::Changed | CalendarEvent::None => DateTimePickerAction::None,
            },
        }
    }

    /// Handles mouse input.
    pub fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) -> DateTimePickerAction {
        let win = self.dialog_rect(area);
        if matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left))
            && super::super::frame::is_window_close_button_clicked(win, mouse.row, mouse.column)
        {
            return DateTimePickerAction::Cancelled;
        }
        let _ = self.calendar.handle_mouse(mouse);
        DateTimePickerAction::None
    }

    /// Renders the Date Picker modal using `modal-datepicker.html`.
    pub fn render(&self, area: Rect, styles: &ResolvedThemeStyles, buf: &mut Buffer) {
        let layout = crate::active_modal_layout(crate::ModalLayoutKind::DatePicker);
        let flags = crate::ModalEvalFlags::default();
        let geom = super::super::frame::render_modal_with_layout(
            area,
            DATE_PICKER_W,
            DATE_PICKER_H,
            &self.title,
            styles,
            buf,
            &layout,
            &flags,
        );

        if let Some(r) = geom.slot("datepicker-preview") {
            let preview = format!(
                "{}  ({})",
                self.calendar.selected.format_human(),
                self.calendar.selected.format_iso()
            );
            draw_aligned_line(
                buf,
                r,
                &preview,
                styles.accent.add_modifier(Modifier::BOLD),
                geom.slot_align("datepicker-preview")
                    .unwrap_or(bashmenu_core::Align::Center),
                geom.slot_valign("datepicker-preview")
                    .unwrap_or(bashmenu_core::VAlign::Top),
                geom.dir,
            );
        }

        if let Some(r) = geom.slot("datepicker-calendar") {
            self.calendar.render_aligned(
                r,
                buf,
                styles,
                geom.slot_align("datepicker-calendar")
                    .unwrap_or(bashmenu_core::Align::Center),
                geom.slot_valign("datepicker-calendar")
                    .unwrap_or(bashmenu_core::VAlign::Middle),
                geom.dir,
            );
        }

        if let Some(r) = geom.slot("modal-footer") {
            draw_footer(
                buf,
                r,
                &self.footer,
                styles.help_text,
                geom.slot_align("modal-footer")
                    .unwrap_or(bashmenu_core::Align::Center),
                geom.slot_valign("modal-footer")
                    .unwrap_or(bashmenu_core::VAlign::Top),
                geom.dir,
            );
        }
    }
}

// =============================================================================
// 2. TimePickerModal
// =============================================================================

/// Popup Time Picker modal built on [`TimeWidget`] (`modal-timepicker.html`).
#[derive(Debug, Clone)]
pub struct TimePickerModal {
    /// Modal window title.
    pub title: String,
    /// Reusable interactive time spinner.
    pub time: TimeWidget,
    /// Footer keybind hint string.
    pub footer: String,
}

impl TimePickerModal {
    /// Creates a new Time Picker initialized to the current local time (12h default).
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            time: TimeWidget::now(),
            footer: "Arrows/0-9:Set  f:12h/24h  s:Sec  n:Now  Enter:OK  Esc:Cancel".to_string(),
        }
    }

    /// Initializes the picker to a specific starting [`TimeValue`].
    pub fn with_initial_time(mut self, time: TimeValue) -> Self {
        self.time.value = time;
        self
    }

    /// Configures 24-hour mode (`false` = 12h AM/PM default).
    pub fn with_24h(mut self, use_24h: bool) -> Self {
        self.time = self.time.with_24h(use_24h);
        self
    }

    /// Configures whether the seconds column is visible (`false` default).
    pub fn with_seconds(mut self, show_seconds: bool) -> Self {
        self.time = self.time.with_seconds(show_seconds);
        self
    }

    /// Overrides the footer hint line.
    pub fn with_footer(mut self, footer: impl Into<String>) -> Self {
        self.footer = footer.into();
        self
    }

    /// Returns the currently selected time formatted according to the active mode.
    pub fn formatted_value(&self) -> String {
        self.time.formatted()
    }

    /// Returns the outer dialog rectangle for a given terminal `area`.
    pub fn dialog_rect(&self, area: Rect) -> Rect {
        let layout = crate::active_modal_layout(crate::ModalLayoutKind::TimePicker);
        let flags = crate::ModalEvalFlags::default();
        super::super::frame::solve_modal_in_area(
            area,
            TIME_PICKER_W,
            TIME_PICKER_H,
            &layout,
            &flags,
        )
        .window_rect
    }

    /// Handles keyboard input.
    pub fn handle_key(&mut self, code: KeyCode, modifiers: KeyModifiers) -> DateTimePickerAction {
        if modifiers.contains(KeyModifiers::CONTROL)
            && matches!(code, KeyCode::Char('c') | KeyCode::Char('q'))
        {
            return DateTimePickerAction::Cancelled;
        }
        match code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') => {
                DateTimePickerAction::Cancelled
            }
            _ => match self.time.handle_key(code, modifiers) {
                TimeEvent::Confirmed => DateTimePickerAction::Confirmed(self.formatted_value()),
                TimeEvent::Changed | TimeEvent::None => DateTimePickerAction::None,
            },
        }
    }

    /// Handles mouse input.
    pub fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) -> DateTimePickerAction {
        let win = self.dialog_rect(area);
        if matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left))
            && super::super::frame::is_window_close_button_clicked(win, mouse.row, mouse.column)
        {
            return DateTimePickerAction::Cancelled;
        }
        let _ = self.time.handle_mouse(mouse);
        DateTimePickerAction::None
    }

    /// Renders the Time Picker modal using `modal-timepicker.html`.
    pub fn render(&self, area: Rect, styles: &ResolvedThemeStyles, buf: &mut Buffer) {
        let layout = crate::active_modal_layout(crate::ModalLayoutKind::TimePicker);
        let flags = crate::ModalEvalFlags::default();
        let geom = super::super::frame::render_modal_with_layout(
            area,
            TIME_PICKER_W,
            TIME_PICKER_H,
            &self.title,
            styles,
            buf,
            &layout,
            &flags,
        );

        if let Some(r) = geom.slot("timepicker-preview") {
            let preview = self.formatted_value();
            draw_aligned_line(
                buf,
                r,
                &preview,
                styles.accent.add_modifier(Modifier::BOLD),
                geom.slot_align("timepicker-preview")
                    .unwrap_or(bashmenu_core::Align::Center),
                geom.slot_valign("timepicker-preview")
                    .unwrap_or(bashmenu_core::VAlign::Top),
                geom.dir,
            );
        }

        if let Some(r) = geom.slot("timepicker-spinner") {
            self.time.render_aligned(
                r,
                buf,
                styles,
                geom.slot_align("timepicker-spinner")
                    .unwrap_or(bashmenu_core::Align::Center),
                geom.slot_valign("timepicker-spinner")
                    .unwrap_or(bashmenu_core::VAlign::Middle),
                geom.dir,
            );
        }

        if let Some(r) = geom.slot("modal-footer") {
            draw_footer(
                buf,
                r,
                &self.footer,
                styles.help_text,
                geom.slot_align("modal-footer")
                    .unwrap_or(bashmenu_core::Align::Center),
                geom.slot_valign("modal-footer")
                    .unwrap_or(bashmenu_core::VAlign::Top),
                geom.dir,
            );
        }
    }
}

// =============================================================================
// 3. DateTimePickerModal
// =============================================================================

/// Popup Date & Time Picker modal composing [`CalendarWidget`] + [`TimeWidget`]
/// (`modal-datetimepicker.html`).
#[derive(Debug, Clone)]
pub struct DateTimePickerModal {
    /// Modal window title.
    pub title: String,
    /// Reusable interactive calendar grid.
    pub calendar: CalendarWidget,
    /// Reusable interactive time spinner.
    pub time: TimeWidget,
    /// Which child widget currently owns keyboard focus.
    pub focus: DateTimeFocus,
    /// Footer keybind hint string.
    pub footer: String,
}

impl DateTimePickerModal {
    /// Creates a new Date-Time Picker initialized to today & now (12h default).
    pub fn new(title: impl Into<String>) -> Self {
        let mut cal = CalendarWidget::today();
        let mut time = TimeWidget::now();
        cal.set_focused(true);
        time.set_focused(false);
        Self {
            title: title.into(),
            calendar: cal,
            time,
            focus: DateTimeFocus::Date,
            footer:
                "Tab:Switch  Arrows:Adjust  t:Today  n:Now  f:12h/24h  s:Sec  w:Mon/Sun  o:Adj  Enter:OK  Esc:Cancel"
                    .to_string(),
        }
    }

    /// Initializes the date portion.
    pub fn with_initial_date(mut self, date: DateValue) -> Self {
        self.calendar.selected = date;
        self
    }

    /// Initializes the time portion.
    pub fn with_initial_time(mut self, time: TimeValue) -> Self {
        self.time.value = time;
        self
    }

    /// Configures 24-hour mode (`false` = 12h AM/PM default).
    pub fn with_24h(mut self, use_24h: bool) -> Self {
        self.time = self.time.with_24h(use_24h);
        self
    }

    /// Configures whether the seconds column is visible (`false` default).
    pub fn with_seconds(mut self, show_seconds: bool) -> Self {
        self.time = self.time.with_seconds(show_seconds);
        self
    }

    /// Configures the first weekday (`Sunday` or `Monday`).
    pub fn with_first_weekday(mut self, first: FirstWeekday) -> Self {
        self.calendar = self.calendar.with_first_weekday(first);
        self
    }

    /// Configures whether dimmed previous/next-month dates fill leading/trailing grid slots.
    pub fn with_adjacent_days(mut self, show: bool) -> Self {
        self.calendar = self.calendar.with_adjacent_days(show);
        self
    }

    /// Overrides the footer hint line.
    pub fn with_footer(mut self, footer: impl Into<String>) -> Self {
        self.footer = footer.into();
        self
    }

    /// Updates focus across both child widgets.
    pub fn set_focus(&mut self, focus: DateTimeFocus) {
        self.focus = focus;
        self.calendar.set_focused(focus == DateTimeFocus::Date);
        self.time.set_focused(focus == DateTimeFocus::Time);
    }

    /// Returns the combined formatted date & time string.
    pub fn formatted_value(&self) -> String {
        format!(
            "{} {}",
            self.calendar.selected.format_iso(),
            self.time.formatted()
        )
    }

    /// Returns the outer dialog rectangle for a given terminal `area`.
    pub fn dialog_rect(&self, area: Rect) -> Rect {
        let layout = crate::active_modal_layout(crate::ModalLayoutKind::DateTimePicker);
        let flags = crate::ModalEvalFlags::default();
        super::super::frame::solve_modal_in_area(
            area,
            DATETIME_PICKER_W,
            DATETIME_PICKER_H,
            &layout,
            &flags,
        )
        .window_rect
    }

    /// Handles keyboard input, routing to the focused child widget.
    pub fn handle_key(&mut self, code: KeyCode, modifiers: KeyModifiers) -> DateTimePickerAction {
        if modifiers.contains(KeyModifiers::CONTROL)
            && matches!(code, KeyCode::Char('c') | KeyCode::Char('q'))
        {
            return DateTimePickerAction::Cancelled;
        }
        match code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') => {
                return DateTimePickerAction::Cancelled;
            }
            KeyCode::Tab | KeyCode::BackTab => {
                self.set_focus(self.focus.toggle());
                return DateTimePickerAction::None;
            }
            // Global shortcuts that work regardless of which panel is focused
            KeyCode::Char('f') | KeyCode::Char('F') => {
                let _ = self.time.handle_key(code, modifiers);
                return DateTimePickerAction::None;
            }
            KeyCode::Char('s') | KeyCode::Char('S') => {
                let _ = self.time.handle_key(code, modifiers);
                return DateTimePickerAction::None;
            }
            KeyCode::Char('w') | KeyCode::Char('W') => {
                let _ = self.calendar.handle_key(code, modifiers);
                return DateTimePickerAction::None;
            }
            KeyCode::Char('o') | KeyCode::Char('O') => {
                let _ = self.calendar.handle_key(code, modifiers);
                return DateTimePickerAction::None;
            }
            _ => {}
        }

        match self.focus {
            DateTimeFocus::Date => match self.calendar.handle_key(code, modifiers) {
                CalendarEvent::Confirmed => DateTimePickerAction::Confirmed(self.formatted_value()),
                CalendarEvent::Changed | CalendarEvent::None => DateTimePickerAction::None,
            },
            DateTimeFocus::Time => match self.time.handle_key(code, modifiers) {
                TimeEvent::Confirmed => DateTimePickerAction::Confirmed(self.formatted_value()),
                TimeEvent::Changed | TimeEvent::None => DateTimePickerAction::None,
            },
        }
    }

    /// Handles mouse input, auto-switching focus to whichever child widget was clicked/scrolled.
    pub fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) -> DateTimePickerAction {
        let win = self.dialog_rect(area);
        if matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left))
            && super::super::frame::is_window_close_button_clicked(win, mouse.row, mouse.column)
        {
            return DateTimePickerAction::Cancelled;
        }
        if self.calendar.contains_point(mouse.column, mouse.row) {
            self.set_focus(DateTimeFocus::Date);
            let _ = self.calendar.handle_mouse(mouse);
        } else if self.time.contains_point(mouse.column, mouse.row) {
            self.set_focus(DateTimeFocus::Time);
            let _ = self.time.handle_mouse(mouse);
        }
        DateTimePickerAction::None
    }

    /// Renders the Date-Time Picker modal using `modal-datetimepicker.html`.
    pub fn render(&self, area: Rect, styles: &ResolvedThemeStyles, buf: &mut Buffer) {
        let layout = crate::active_modal_layout(crate::ModalLayoutKind::DateTimePicker);
        let flags = crate::ModalEvalFlags::default();
        let geom = super::super::frame::render_modal_with_layout(
            area,
            DATETIME_PICKER_W,
            DATETIME_PICKER_H,
            &self.title,
            styles,
            buf,
            &layout,
            &flags,
        );

        if let Some(r) = geom.slot("datetimepicker-preview") {
            let preview = format!(
                "{}  •  {}",
                self.calendar.selected.format_human(),
                self.time.formatted()
            );
            draw_aligned_line(
                buf,
                r,
                &preview,
                styles.accent.add_modifier(Modifier::BOLD),
                geom.slot_align("datetimepicker-preview")
                    .unwrap_or(bashmenu_core::Align::Center),
                geom.slot_valign("datetimepicker-preview")
                    .unwrap_or(bashmenu_core::VAlign::Top),
                geom.dir,
            );
        }

        if let Some(r) = geom.slot("datetimepicker-calendar") {
            self.calendar.render_aligned(
                r,
                buf,
                styles,
                geom.slot_align("datetimepicker-calendar")
                    .unwrap_or(bashmenu_core::Align::Center),
                geom.slot_valign("datetimepicker-calendar")
                    .unwrap_or(bashmenu_core::VAlign::Middle),
                geom.dir,
            );
        }

        if let Some(r) = geom.slot("datetimepicker-time") {
            self.time.render_aligned(
                r,
                buf,
                styles,
                geom.slot_align("datetimepicker-time")
                    .unwrap_or(bashmenu_core::Align::Center),
                geom.slot_valign("datetimepicker-time")
                    .unwrap_or(bashmenu_core::VAlign::Middle),
                geom.dir,
            );
        }

        if let Some(r) = geom.slot("modal-footer") {
            draw_footer(
                buf,
                r,
                &self.footer,
                styles.help_text,
                geom.slot_align("modal-footer")
                    .unwrap_or(bashmenu_core::Align::Center),
                geom.slot_valign("modal-footer")
                    .unwrap_or(bashmenu_core::VAlign::Top),
                geom.dir,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date_picker_modal_confirm_and_cancel() {
        let mut modal =
            DatePickerModal::new("Pick Date").with_initial_date(DateValue::new(2026, 12, 28));
        assert_eq!(
            modal.handle_key(KeyCode::Right, KeyModifiers::NONE),
            DateTimePickerAction::None
        );
        assert_eq!(
            modal.handle_key(KeyCode::Enter, KeyModifiers::NONE),
            DateTimePickerAction::Confirmed("2026-12-29".to_string())
        );
        assert_eq!(
            modal.handle_key(KeyCode::Esc, KeyModifiers::NONE),
            DateTimePickerAction::Cancelled
        );
    }

    #[test]
    fn time_picker_modal_12h_default_and_24h_toggle() {
        let mut modal =
            TimePickerModal::new("Pick Time").with_initial_time(TimeValue::new(15, 45, 10));
        assert_eq!(modal.formatted_value(), "03:45 PM");
        modal.handle_key(KeyCode::Char('f'), KeyModifiers::NONE);
        assert_eq!(modal.formatted_value(), "15:45");
        modal.handle_key(KeyCode::Char('s'), KeyModifiers::NONE);
        assert_eq!(
            modal.handle_key(KeyCode::Enter, KeyModifiers::NONE),
            DateTimePickerAction::Confirmed("15:45:10".to_string())
        );
    }

    #[test]
    fn datetime_picker_modal_switches_focus_with_tab() {
        let mut modal = DateTimePickerModal::new("Pick Date & Time")
            .with_initial_date(DateValue::new(2026, 12, 28))
            .with_initial_time(TimeValue::new(13, 30, 0));
        assert_eq!(modal.focus, DateTimeFocus::Date);
        modal.handle_key(KeyCode::Right, KeyModifiers::NONE); // Dec 29
        modal.handle_key(KeyCode::Tab, KeyModifiers::NONE);
        assert_eq!(modal.focus, DateTimeFocus::Time);
        modal.handle_key(KeyCode::Up, KeyModifiers::NONE); // 02:30 PM
        assert_eq!(
            modal.handle_key(KeyCode::Enter, KeyModifiers::NONE),
            DateTimePickerAction::Confirmed("2026-12-29 02:30 PM".to_string())
        );
    }

    #[test]
    fn datetime_picker_modal_mouse_click_switches_focus() {
        let mut modal = DateTimePickerModal::new("Pick Date & Time")
            .with_initial_date(DateValue::new(2026, 12, 28))
            .with_initial_time(TimeValue::new(13, 30, 0));
        let styles = ResolvedThemeStyles::default();
        let area = Rect::new(0, 0, 80, 24);
        let mut buf = Buffer::empty(area);
        modal.render(area, &styles, &mut buf);
        assert_eq!(modal.focus, DateTimeFocus::Date);

        // Click on the right side (time panel) inside the centered 60x17 modal
        let win = modal.dialog_rect(area);
        let click_time = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: win.x + win.width * 3 / 4,
            row: win.y + win.height / 2,
            modifiers: KeyModifiers::NONE,
        };
        modal.handle_mouse(click_time, area);
        assert_eq!(modal.focus, DateTimeFocus::Time);

        // 'o' toggles adjacent days globally even while focus is on the Time panel
        assert!(modal.calendar.show_adjacent_days);
        modal.handle_key(KeyCode::Char('o'), KeyModifiers::NONE);
        assert!(!modal.calendar.show_adjacent_days);
    }

    #[test]
    fn date_and_datetime_picker_footers_render_without_dropping_tokens() {
        let styles = ResolvedThemeStyles::default();
        let area = Rect::new(0, 0, 80, 24);

        let dp = DatePickerModal::new("Pick Date");
        let mut buf_dp = Buffer::empty(area);
        dp.render(area, &styles, &mut buf_dp);
        let dp_text: String = (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buf_dp[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        for tok in [
            "Arrows:Day",
            "t:Today",
            "w:Mon/Sun",
            "o:Adj",
            "Enter:OK",
            "Esc:Cancel",
        ] {
            assert!(
                dp_text.contains(tok),
                "DatePickerModal footer dropped token '{tok}':\n{dp_text}"
            );
        }

        let dtp = DateTimePickerModal::new("Pick Date & Time");
        let mut buf_dtp = Buffer::empty(area);
        dtp.render(area, &styles, &mut buf_dtp);
        let dtp_text: String = (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buf_dtp[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        for tok in [
            "Tab:Switch",
            "t:Today",
            "n:Now",
            "f:12h/24h",
            "s:Sec",
            "w:Mon/Sun",
            "o:Adj",
            "Enter:OK",
            "Esc:Cancel",
        ] {
            assert!(
                dtp_text.contains(tok),
                "DateTimePickerModal footer dropped token '{tok}':\n{dtp_text}"
            );
        }
    }

    #[test]
    fn modal_slot_align_and_valign_control_calendar_and_time_widgets() {
        let html = r#"<!DOCTYPE html><html><body border="theme" width="64" height="17" padding="1 2 0 2">
          <table width="100%" height="100%">
            <tbody id="preview" height="1"><tr><td><object type="datetimepicker-preview" flex="1" /></td></tr></tbody>
            <tbody id="widgets" flex="1">
              <tr align="right" valign="bottom">
                <td width="50%" align="left" valign="top"><object type="datetimepicker-calendar" flex="1" /></td>
                <td width="50%"><object type="datetimepicker-time" flex="1" /></td>
              </tr>
            </tbody>
          </table>
        </body></html>"#;
        let layout = crate::validate_modal_layout_kind(
            crate::ModalLayoutKind::DateTimePicker,
            "test-dtp-align",
            html,
        )
        .expect("valid datetimepicker layout");
        let geom = crate::solve_modal_layout_slots(
            Rect::new(0, 0, 64, 17),
            &layout,
            bashmenu_core::TextDir::Ltr,
            &crate::ModalEvalFlags::default(),
        );
        assert_eq!(
            geom.slot_align("datetimepicker-calendar"),
            Some(bashmenu_core::Align::Left)
        );
        assert_eq!(
            geom.slot_valign("datetimepicker-calendar"),
            Some(bashmenu_core::VAlign::Top)
        );
        assert_eq!(
            geom.slot_align("datetimepicker-time"),
            Some(bashmenu_core::Align::Right)
        );
        assert_eq!(
            geom.slot_valign("datetimepicker-time"),
            Some(bashmenu_core::VAlign::Bottom)
        );

        // Verify CalendarWidget::render_aligned honors Top vs Bottom and Left vs Right
        let styles = ResolvedThemeStyles::default();
        let cal = CalendarWidget::new(DateValue::new(2026, 12, 29));
        let slot = Rect::new(0, 0, 30, 11);
        let mut buf_tl = Buffer::empty(slot);
        cal.render_aligned(
            slot,
            &mut buf_tl,
            &styles,
            bashmenu_core::Align::Left,
            bashmenu_core::VAlign::Top,
            bashmenu_core::TextDir::Ltr,
        );
        assert_eq!(buf_tl[(0, 0)].symbol(), "<");

        let mut buf_br = Buffer::empty(slot);
        cal.render_aligned(
            slot,
            &mut buf_br,
            &styles,
            bashmenu_core::Align::Right,
            bashmenu_core::VAlign::Bottom,
            bashmenu_core::TextDir::Ltr,
        );
        // Dec 2026 has 5 week rows => 7 rows total; Bottom in height 11 starts at y = 4, Right in width 30 starts at x = 10
        assert_eq!(buf_br[(10, 4)].symbol(), "<");

        // Verify TimeWidget::render_aligned honors Bottom + Right
        let tw = TimeWidget::new(TimeValue::new(13, 30, 0));
        let mut buf_t = Buffer::empty(slot);
        tw.render_aligned(
            slot,
            &mut buf_t,
            &styles,
            bashmenu_core::Align::Right,
            bashmenu_core::VAlign::Bottom,
            bashmenu_core::TextDir::Ltr,
        );
        // 5 rows tall in height 11 => starts at y = 6; row 10 has mode line right-aligned
        let mode_row: String = (0..30).map(|x| buf_t[(x, 10)].symbol()).collect();
        assert!(
            mode_row.trim_start().starts_with("[12h]"),
            "expected right-aligned mode line on bottom row 10, got {mode_row:?}"
        );
        assert!(
            mode_row.ends_with("s:sec"),
            "expected right-aligned mode line flush right, got {mode_row:?}"
        );
    }
}

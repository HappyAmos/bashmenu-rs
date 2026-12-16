//! Built-in popup Clock, Stopwatch, and Countdown Timer modal (`{clock}` / `bm --clock`).
//!
//! Layout-driven via `defaults/layouts/modal-clock.html`
//! ([`crate::ModalLayoutKind::Clock`]) with background persistence via
//! [`ClockRuntimeState`] so an active stopwatch or countdown timer keeps
//! running even after the modal is closed.

use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;

use crate::big_font::{render_big_text_fit_with_blink, BigFontStyle};
use crate::style::ResolvedThemeStyles;

/// Active tab inside [`ClockModal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClockTab {
    /// Live big-digit digital clock + date.
    #[default]
    Clock,
    /// Centisecond stopwatch with lap splits.
    Stopwatch,
    /// Countdown timer with quick presets and custom entry.
    Timer,
}

/// Resulting user action from [`ClockModal`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClockAction {
    /// Keep the modal open.
    None,
    /// Copy formatted time string to the system clipboard.
    Copy(String),
    /// Close the modal (background stopwatch/timer state is preserved).
    Close,
}

/// Recorded lap entry for the stopwatch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StopwatchLap {
    /// 1-based lap index.
    pub number: usize,
    /// Cumulative elapsed time at lap mark.
    pub total: Duration,
    /// Split delta since previous lap.
    pub split: Duration,
}

/// Persistent clock/stopwatch/timer state kept alive by the host CLI even
/// when [`ClockModal`] is closed.
#[derive(Debug, Clone)]
pub struct ClockRuntimeState {
    /// Last active tab.
    pub tab: ClockTab,
    /// 12-hour vs 24-hour clock format.
    pub use_12h: bool,
    /// Whether seconds are shown in Clock mode.
    pub show_seconds: bool,
    /// Active big-digit font style.
    pub font: BigFontStyle,

    // Stopwatch state
    sw_accumulated: Duration,
    sw_started_at: Option<Instant>,
    /// Recorded lap splits (oldest first).
    pub sw_laps: Vec<StopwatchLap>,

    // Countdown timer state
    /// Configured initial duration (default 5 minutes).
    pub timer_initial: Duration,
    timer_remaining_paused: Duration,
    timer_deadline: Option<Instant>,
    timer_finished_alerted: bool,
}

impl Default for ClockRuntimeState {
    fn default() -> Self {
        let initial = Duration::from_secs(5 * 60);
        Self {
            tab: ClockTab::Clock,
            use_12h: true,
            show_seconds: true,
            font: BigFontStyle::Led,
            sw_accumulated: Duration::ZERO,
            sw_started_at: None,
            sw_laps: Vec::new(),
            timer_initial: initial,
            timer_remaining_paused: initial,
            timer_deadline: None,
            timer_finished_alerted: false,
        }
    }
}

impl ClockRuntimeState {
    /// Returns `true` if the stopwatch is currently ticking.
    pub fn is_stopwatch_running(&self) -> bool {
        self.sw_started_at.is_some()
    }

    /// Returns `true` if the countdown timer is currently ticking.
    pub fn is_timer_running(&self) -> bool {
        self.timer_deadline.is_some()
    }

    /// Returns `true` if either stopwatch or timer is actively running.
    pub fn has_active_background_task(&self) -> bool {
        self.is_stopwatch_running() || self.is_timer_running()
    }

    /// Current stopwatch elapsed duration.
    pub fn stopwatch_elapsed(&self) -> Duration {
        match self.sw_started_at {
            Some(start) => self.sw_accumulated + start.elapsed(),
            None => self.sw_accumulated,
        }
    }

    /// Starts or pauses the stopwatch.
    pub fn toggle_stopwatch(&mut self) {
        if let Some(start) = self.sw_started_at.take() {
            self.sw_accumulated += start.elapsed();
        } else {
            self.sw_started_at = Some(Instant::now());
        }
    }

    /// Records a lap split on the stopwatch.
    pub fn record_lap(&mut self) {
        let total = self.stopwatch_elapsed();
        if total.is_zero() {
            return;
        }
        let prev_total = self
            .sw_laps
            .last()
            .map(|l| l.total)
            .unwrap_or(Duration::ZERO);
        let split = total.saturating_sub(prev_total);
        let number = self.sw_laps.len() + 1;
        self.sw_laps.push(StopwatchLap {
            number,
            total,
            split,
        });
    }

    /// Resets the stopwatch and clears all laps.
    pub fn reset_stopwatch(&mut self) {
        self.sw_accumulated = Duration::ZERO;
        self.sw_started_at = None;
        self.sw_laps.clear();
    }

    /// Current remaining time on the countdown timer.
    pub fn timer_remaining(&self) -> Duration {
        match self.timer_deadline {
            Some(deadline) => deadline.saturating_duration_since(Instant::now()),
            None => self.timer_remaining_paused,
        }
    }

    /// Sets the timer to `dur` and stops it (ready to start).
    pub fn set_timer_duration(&mut self, dur: Duration) {
        self.timer_initial = dur;
        self.timer_remaining_paused = dur;
        self.timer_deadline = None;
        self.timer_finished_alerted = false;
    }

    /// Adjusts the timer by `delta_secs` (clamped to `0..=99:59:59`).
    pub fn adjust_timer_secs(&mut self, delta_secs: i64) {
        let current = self.timer_remaining().as_secs() as i64;
        let next = (current + delta_secs).clamp(0, 99 * 3600 + 59 * 60 + 59) as u64;
        let dur = Duration::from_secs(next);
        if self.timer_deadline.is_some() {
            self.timer_deadline = Some(Instant::now() + dur);
            self.timer_finished_alerted = false;
        } else {
            self.timer_remaining_paused = dur;
            self.timer_initial = dur;
            self.timer_finished_alerted = false;
        }
    }

    /// Starts or pauses the countdown timer.
    pub fn toggle_timer(&mut self) {
        if let Some(deadline) = self.timer_deadline.take() {
            self.timer_remaining_paused = deadline.saturating_duration_since(Instant::now());
        } else {
            let rem = if self.timer_remaining_paused.is_zero() {
                self.timer_initial
            } else {
                self.timer_remaining_paused
            };
            if !rem.is_zero() {
                self.timer_remaining_paused = rem;
                self.timer_deadline = Some(Instant::now() + rem);
                self.timer_finished_alerted = false;
            }
        }
    }

    /// Resets the countdown timer back to `timer_initial`.
    pub fn reset_timer(&mut self) {
        self.timer_deadline = None;
        self.timer_remaining_paused = self.timer_initial;
        self.timer_finished_alerted = false;
    }

    /// Checks whether a running countdown timer just reached zero.
    /// Returns `true` once per completion so the host can ring the bell & show a toast.
    pub fn poll_timer_finished(&mut self) -> bool {
        if let Some(deadline) = self.timer_deadline {
            if Instant::now() >= deadline {
                self.timer_deadline = None;
                self.timer_remaining_paused = Duration::ZERO;
                if !self.timer_finished_alerted {
                    self.timer_finished_alerted = true;
                    return true;
                }
            }
        }
        false
    }

    /// Compact badge for the main menu status gutter when a timer or stopwatch
    /// is actively running in the background.
    pub fn status_badge(&self) -> Option<String> {
        if self.is_timer_running() {
            let rem = self.timer_remaining();
            return Some(format!("TMR {}", format_hms(rem)));
        }
        if self.is_stopwatch_running() {
            let el = self.stopwatch_elapsed();
            return Some(format!("SW {}", format_stopwatch_short(el)));
        }
        None
    }
}

/// Formats a duration as `MM:SS.cc` (or `H:MM:SS.cc` if >= 1 hour).
pub fn format_stopwatch(d: Duration) -> String {
    let total_cs = d.as_millis() / 10;
    let cs = total_cs % 100;
    let total_secs = total_cs / 100;
    let secs = total_secs % 60;
    let mins = (total_secs / 60) % 60;
    let hours = total_secs / 3600;
    if hours > 0 {
        format!("{}:{:02}:{:02}.{:02}", hours, mins, secs, cs)
    } else {
        format!("{:02}:{:02}.{:02}", mins, secs, cs)
    }
}

fn format_stopwatch_short(d: Duration) -> String {
    let total_secs = d.as_secs();
    let secs = total_secs % 60;
    let mins = (total_secs / 60) % 60;
    let hours = total_secs / 3600;
    if hours > 0 {
        format!("{}:{:02}:{:02}", hours, mins, secs)
    } else {
        format!("{:02}:{:02}", mins, secs)
    }
}

/// Formats a duration as `HH:MM:SS` (or `MM:SS` if < 1 hour).
pub fn format_hms(d: Duration) -> String {
    let total_secs = d.as_secs();
    let secs = total_secs % 60;
    let mins = (total_secs / 60) % 60;
    let hours = total_secs / 3600;
    if hours > 0 {
        format!("{:02}:{:02}:{:02}", hours, mins, secs)
    } else {
        format!("{:02}:{:02}", mins, secs)
    }
}

/// Timer preset durations in minutes.
const TIMER_PRESETS_MIN: [u64; 6] = [1, 5, 10, 15, 25, 30];

/// Built-in Clock / Stopwatch / Countdown Timer popup modal.
#[derive(Debug, Clone)]
pub struct ClockModal {
    /// Dialog window title.
    pub title: String,
    /// Footer help line.
    pub footer: String,
    /// Shared runtime state (preserved across modal opens/closes).
    pub state: ClockRuntimeState,
    /// Typed digit buffer for custom timer entry (e.g. `"0530"` -> `05:30`).
    timer_digits: String,
    /// Scroll offset for stopwatch lap list.
    lap_scroll: usize,
}

impl ClockModal {
    /// Creates a new modal initialized from `state`.
    pub fn new(title: impl Into<String>, state: ClockRuntimeState) -> Self {
        Self {
            title: title.into(),
            footer: "Tab:Mode Space:Start/Stop L:Lap R:Reset Esc:Close".to_string(),
            state,
            timer_digits: String::new(),
            lap_scroll: 0,
        }
    }

    /// Sets a custom localized footer string.
    pub fn with_footer(mut self, footer: impl Into<String>) -> Self {
        self.footer = footer.into();
        self
    }

    /// Consumes the modal and returns the persistent [`ClockRuntimeState`].
    pub fn into_state(self) -> ClockRuntimeState {
        self.state
    }

    /// Returns the outer dialog rectangle for a given terminal `area`.
    pub fn dialog_rect(&self, area: Rect) -> Rect {
        let layout = crate::active_modal_layout(crate::ModalLayoutKind::Clock);
        let flags = crate::ModalEvalFlags::default();
        super::frame::solve_modal_in_area(area, 58, 21, &layout, &flags).window_rect
    }

    /// Recommended poll timeout so Stopwatch ticks smoothly (50ms) and
    /// Clock/Timer tick cleanly every second.
    pub fn poll_interval(&self) -> Duration {
        if self.state.tab == ClockTab::Stopwatch && self.state.is_stopwatch_running() {
            Duration::from_millis(50)
        } else {
            Duration::from_millis(250)
        }
    }

    /// Handles keyboard input inside the Clock modal.
    pub fn handle_key(&mut self, code: KeyCode, modifiers: KeyModifiers) -> ClockAction {
        if modifiers.contains(KeyModifiers::CONTROL) {
            match code {
                KeyCode::Char('c') | KeyCode::Char('C') => return self.trigger_copy(),
                KeyCode::Char('q') | KeyCode::Char('Q') => return ClockAction::Close,
                _ => {}
            }
        }

        match code {
            KeyCode::Esc => return ClockAction::Close,
            KeyCode::Tab => {
                self.timer_digits.clear();
                self.state.tab = match self.state.tab {
                    ClockTab::Clock => ClockTab::Stopwatch,
                    ClockTab::Stopwatch => ClockTab::Timer,
                    ClockTab::Timer => ClockTab::Clock,
                };
                return ClockAction::None;
            }
            KeyCode::BackTab => {
                self.timer_digits.clear();
                self.state.tab = match self.state.tab {
                    ClockTab::Clock => ClockTab::Timer,
                    ClockTab::Stopwatch => ClockTab::Clock,
                    ClockTab::Timer => ClockTab::Stopwatch,
                };
                return ClockAction::None;
            }
            KeyCode::Char('q') | KeyCode::Char('Q') => return ClockAction::Close,
            KeyCode::Char('b') | KeyCode::Char('B') => {
                self.state.font = self.state.font.next();
                return ClockAction::None;
            }
            _ => {}
        }

        match self.state.tab {
            ClockTab::Clock => match code {
                KeyCode::Char('t') | KeyCode::Char('T') => {
                    self.state.use_12h = !self.state.use_12h;
                }
                KeyCode::Char('s') | KeyCode::Char('S') => {
                    self.state.show_seconds = !self.state.show_seconds;
                }
                KeyCode::Char('c') | KeyCode::Char('C') => return self.trigger_copy(),
                _ => {}
            },
            ClockTab::Stopwatch => match code {
                KeyCode::Char(' ') | KeyCode::Enter => {
                    self.state.toggle_stopwatch();
                }
                KeyCode::Char('l') | KeyCode::Char('L') => {
                    self.state.record_lap();
                    self.lap_scroll = self.state.sw_laps.len().saturating_sub(1);
                }
                KeyCode::Char('r') | KeyCode::Char('R') | KeyCode::Delete => {
                    self.state.reset_stopwatch();
                    self.lap_scroll = 0;
                }
                KeyCode::Up => {
                    self.lap_scroll = self.lap_scroll.saturating_sub(1);
                }
                KeyCode::Down => {
                    if self.lap_scroll + 1 < self.state.sw_laps.len() {
                        self.lap_scroll += 1;
                    }
                }
                KeyCode::Char('c') | KeyCode::Char('C') => return self.trigger_copy(),
                _ => {}
            },
            ClockTab::Timer => match code {
                KeyCode::Char(' ') | KeyCode::Enter => {
                    self.apply_timer_digits_if_any();
                    self.state.toggle_timer();
                }
                KeyCode::Char('r') | KeyCode::Char('R') | KeyCode::Delete => {
                    self.timer_digits.clear();
                    self.state.reset_timer();
                }
                KeyCode::Up | KeyCode::Char('+') | KeyCode::Char('=') => {
                    self.timer_digits.clear();
                    self.state.adjust_timer_secs(60);
                }
                KeyCode::Down | KeyCode::Char('-') => {
                    self.timer_digits.clear();
                    self.state.adjust_timer_secs(-60);
                }
                KeyCode::Right => {
                    self.timer_digits.clear();
                    self.state.adjust_timer_secs(10);
                }
                KeyCode::Left => {
                    self.timer_digits.clear();
                    self.state.adjust_timer_secs(-10);
                }
                KeyCode::Backspace => {
                    self.timer_digits.pop();
                    self.preview_timer_digits();
                }
                KeyCode::Char(ch) if ch.is_ascii_digit() => {
                    if !self.state.is_timer_running() && self.timer_digits.len() < 6 {
                        self.timer_digits.push(ch);
                        self.preview_timer_digits();
                    }
                }
                KeyCode::Char('c') | KeyCode::Char('C') => return self.trigger_copy(),
                _ => {}
            },
        }

        ClockAction::None
    }

    fn preview_timer_digits(&mut self) {
        if self.timer_digits.is_empty() {
            return;
        }
        let secs = parse_timer_digit_buffer(&self.timer_digits);
        self.state.set_timer_duration(Duration::from_secs(secs));
    }

    fn apply_timer_digits_if_any(&mut self) {
        if !self.timer_digits.is_empty() {
            self.preview_timer_digits();
            self.timer_digits.clear();
        }
    }

    fn trigger_copy(&self) -> ClockAction {
        let text = match self.state.tab {
            ClockTab::Clock => {
                let now = bashmenu_core::current_local_clock();
                now.format_time(self.state.use_12h, self.state.show_seconds, false)
            }
            ClockTab::Stopwatch => format_stopwatch(self.state.stopwatch_elapsed()),
            ClockTab::Timer => format_hms(self.state.timer_remaining()),
        };
        ClockAction::Copy(text)
    }

    /// Handles mouse clicks on `[X]`, mode tabs, control buttons, and timer presets.
    pub fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) -> ClockAction {
        match mouse.kind {
            MouseEventKind::ScrollUp if self.state.tab == ClockTab::Stopwatch => {
                self.lap_scroll = self.lap_scroll.saturating_sub(1);
                return ClockAction::None;
            }
            MouseEventKind::ScrollDown if self.state.tab == ClockTab::Stopwatch => {
                if self.lap_scroll + 1 < self.state.sw_laps.len() {
                    self.lap_scroll += 1;
                }
                return ClockAction::None;
            }
            MouseEventKind::Down(MouseButton::Left) => {}
            _ => return ClockAction::None,
        }

        let layout = crate::active_modal_layout(crate::ModalLayoutKind::Clock);
        let flags = crate::ModalEvalFlags::default();
        let geom = super::frame::solve_modal_in_area(area, 58, 21, &layout, &flags);
        let (mx, my) = (mouse.column, mouse.row);

        if super::frame::is_window_close_button_clicked(geom.window_rect, my, mx) {
            return ClockAction::Close;
        }

        // Mode bar tabs: `[ Clock ]` `[ Stopwatch ]` `[ Timer ]`
        if let Some(r) = geom.slot("clock-mode") {
            if my == r.y && mx >= r.x && mx < r.x + r.width {
                let rel_x = mx - r.x;
                if rel_x < 10 {
                    self.state.tab = ClockTab::Clock;
                    self.timer_digits.clear();
                    return ClockAction::None;
                } else if rel_x < 24 {
                    self.state.tab = ClockTab::Stopwatch;
                    self.timer_digits.clear();
                    return ClockAction::None;
                } else if rel_x < 35 {
                    self.state.tab = ClockTab::Timer;
                    self.timer_digits.clear();
                    return ClockAction::None;
                }
            }
        }

        // Interactive controls slot
        if let Some(r) = geom.slot("clock-controls") {
            if my >= r.y && my < r.y + r.height && mx >= r.x && mx < r.x + r.width {
                let row_idx = my - r.y;
                let rel_x = (mx - r.x) as usize;
                match self.state.tab {
                    ClockTab::Clock if row_idx == 1 => {
                        let w = r.width.max(1) as usize;
                        let col = (rel_x * 3) / w;
                        match col {
                            0 => self.state.use_12h = !self.state.use_12h,
                            1 => self.state.show_seconds = !self.state.show_seconds,
                            _ => self.state.font = self.state.font.next(),
                        }
                        return ClockAction::None;
                    }
                    ClockTab::Stopwatch if row_idx == 1 => {
                        let w = r.width.max(1) as usize;
                        let col = (rel_x * 4) / w;
                        match col {
                            0 => self.state.toggle_stopwatch(),
                            1 => {
                                self.state.record_lap();
                                self.lap_scroll = self.state.sw_laps.len().saturating_sub(1);
                            }
                            2 => {
                                self.state.reset_stopwatch();
                                self.lap_scroll = 0;
                            }
                            _ => return self.trigger_copy(),
                        }
                        return ClockAction::None;
                    }
                    ClockTab::Timer => {
                        let w = r.width.max(1) as usize;
                        if row_idx == 0 {
                            // 6 quick presets: 1m, 5m, 10m, 15m, 25m, 30m
                            let idx = ((rel_x * TIMER_PRESETS_MIN.len()) / w)
                                .min(TIMER_PRESETS_MIN.len() - 1);
                            self.timer_digits.clear();
                            self.state.set_timer_duration(Duration::from_secs(
                                TIMER_PRESETS_MIN[idx] * 60,
                            ));
                            return ClockAction::None;
                        } else if row_idx == 2 {
                            // 4 action buttons: Start/Pause | -1m | +1m | Reset
                            let col = (rel_x * 4) / w;
                            match col {
                                0 => {
                                    self.apply_timer_digits_if_any();
                                    self.state.toggle_timer();
                                }
                                1 => {
                                    self.timer_digits.clear();
                                    self.state.adjust_timer_secs(-60);
                                }
                                2 => {
                                    self.timer_digits.clear();
                                    self.state.adjust_timer_secs(60);
                                }
                                _ => {
                                    self.timer_digits.clear();
                                    self.state.reset_timer();
                                }
                            }
                            return ClockAction::None;
                        }
                    }
                    _ => {}
                }
            }
        }

        ClockAction::None
    }

    /// Renders the Clock modal into `buf` using `modal-clock.html`.
    pub fn render(&self, area: Rect, styles: &ResolvedThemeStyles, buf: &mut Buffer) {
        let layout = crate::active_modal_layout(crate::ModalLayoutKind::Clock);
        let flags = crate::ModalEvalFlags::default();
        let geom = super::frame::render_modal_with_layout(
            area,
            58,
            21,
            &self.title,
            styles,
            buf,
            &layout,
            &flags,
        );

        // 1. Mode bar
        if let Some(r) = geom.slot("clock-mode") {
            let w = r.width as usize;
            if w > 0 && r.height > 0 {
                let tab_style = |t: ClockTab| {
                    if self.state.tab == t {
                        styles.highlight.add_modifier(Modifier::BOLD)
                    } else {
                        styles.help_text
                    }
                };
                buf.set_stringn(r.x, r.y, "[ Clock ]", w, tab_style(ClockTab::Clock));
                if w > 11 {
                    buf.set_stringn(
                        r.x + 10,
                        r.y,
                        "[ Stopwatch ]",
                        w - 10,
                        tab_style(ClockTab::Stopwatch),
                    );
                }
                if w > 25 {
                    buf.set_stringn(
                        r.x + 24,
                        r.y,
                        "[ Timer ]",
                        w - 24,
                        tab_style(ClockTab::Timer),
                    );
                }
                let badge = format!("Font:{}", self.state.font.name());
                if w > badge.len() + 35 {
                    let bx = r.x + r.width.saturating_sub(badge.len() as u16);
                    buf.set_stringn(bx, r.y, &badge, badge.len(), styles.accent);
                }
            }
        }

        // 2. Big-digit display + subtitle
        if let Some(r) = geom.slot("clock-display") {
            let w = r.width as usize;
            if w > 0 && r.height > 0 {
                let (big_text, subtitle, main_style, hide_colons) = match self.state.tab {
                    ClockTab::Clock => {
                        let now = bashmenu_core::current_local_clock();
                        let t = now.format_time(self.state.use_12h, self.state.show_seconds, false);
                        let d = now.format_date_line();
                        (
                            t,
                            d,
                            styles.accent.add_modifier(Modifier::BOLD),
                            now.second % 2 == 1,
                        )
                    }
                    ClockTab::Stopwatch => {
                        let el = self.state.stopwatch_elapsed();
                        let t = format_stopwatch(el);
                        let sub = if self.state.is_stopwatch_running() {
                            "RUNNING".to_string()
                        } else if el.is_zero() {
                            "READY — Space to start".to_string()
                        } else {
                            "PAUSED — Space to resume".to_string()
                        };
                        (t, sub, styles.title.add_modifier(Modifier::BOLD), false)
                    }
                    ClockTab::Timer => {
                        let rem = self.state.timer_remaining();
                        let t = format_hms(rem);
                        let sub = if self.state.is_timer_running() {
                            "COUNTING DOWN (runs in background)".to_string()
                        } else if rem.is_zero() {
                            "TIME'S UP! — R to reset".to_string()
                        } else if !self.timer_digits.is_empty() {
                            format!("Typing: {} — Space to start", self.timer_digits)
                        } else {
                            "PAUSED — Type digits or click preset".to_string()
                        };
                        let st = if rem.is_zero() && !self.state.is_timer_running() {
                            styles.highlight.add_modifier(Modifier::BOLD)
                        } else {
                            styles.accent.add_modifier(Modifier::BOLD)
                        };
                        (t, sub, st, false)
                    }
                };

                let digit_h = r.height.saturating_sub(1).max(1);
                let lines = render_big_text_fit_with_blink(
                    &big_text,
                    self.state.font,
                    r.width,
                    digit_h,
                    hide_colons,
                );
                let start_y =
                    r.y.saturating_add(digit_h.saturating_sub(lines.len() as u16) / 2);
                for (i, line) in lines.iter().enumerate() {
                    let y = start_y + i as u16;
                    if y >= r.y + digit_h {
                        break;
                    }
                    let lw = line.chars().count().min(w) as u16;
                    let x = r.x + r.width.saturating_sub(lw) / 2;
                    buf.set_stringn(x, y, line, w, main_style);
                }

                if r.height >= 2 {
                    let sub_y = r.y + r.height - 1;
                    let sw = subtitle.chars().count().min(w) as u16;
                    let sx = r.x + r.width.saturating_sub(sw) / 2;
                    buf.set_stringn(sx, sub_y, &subtitle, w, styles.help_text);
                }
            }
        }

        // 3. Controls bar
        if let Some(r) = geom.slot("clock-controls") {
            let w = r.width as usize;
            if w > 0 && r.height > 0 {
                match self.state.tab {
                    ClockTab::Clock => {
                        if r.height >= 2 {
                            let fmt_lbl = if self.state.use_12h {
                                "[ T: 12h ]"
                            } else {
                                "[ T: 24h ]"
                            };
                            let sec_lbl = if self.state.show_seconds {
                                "[ S: Sec ON ]"
                            } else {
                                "[ S: Sec OFF ]"
                            };
                            let fnt_lbl = format!("[ B: {} ]", self.state.font.name());
                            draw_button_row(
                                buf,
                                r.x,
                                r.y + 1,
                                r.width,
                                &[fmt_lbl, sec_lbl, &fnt_lbl],
                                styles.text,
                            );
                        }
                    }
                    ClockTab::Stopwatch => {
                        if r.height >= 2 {
                            let sp_lbl = if self.state.is_stopwatch_running() {
                                "[ Pause ]"
                            } else {
                                "[ Start ]"
                            };
                            draw_button_row(
                                buf,
                                r.x,
                                r.y + 1,
                                r.width,
                                &[sp_lbl, "[ L: Lap ]", "[ R: Reset ]", "[ C: Copy ]"],
                                styles.text,
                            );
                        }
                    }
                    ClockTab::Timer => {
                        let preset_labels = [
                            "[ 1m ]", "[ 5m ]", "[ 10m ]", "[ 15m ]", "[ 25m ]", "[ 30m ]",
                        ];
                        draw_button_row(buf, r.x, r.y, r.width, &preset_labels, styles.accent);
                        if r.height >= 3 {
                            let sp_lbl = if self.state.is_timer_running() {
                                "[ Pause ]"
                            } else {
                                "[ Start ]"
                            };
                            draw_button_row(
                                buf,
                                r.x,
                                r.y + 2,
                                r.width,
                                &[sp_lbl, "[ -1m ]", "[ +1m ]", "[ R: Reset ]"],
                                styles.text,
                            );
                        }
                    }
                }
            }
        }

        // 4. Details / Laps / Hints area
        if let Some(r) = geom.slot("clock-list") {
            let w = r.width as usize;
            if w > 0 && r.height > 0 {
                match self.state.tab {
                    ClockTab::Clock => {
                        let info = "Fonts: led | led-bold | block | compact | tall";
                        let iw = info.len().min(w) as u16;
                        let ix = r.x + r.width.saturating_sub(iw) / 2;
                        buf.set_stringn(ix, r.y, info, w, styles.help_text);
                    }
                    ClockTab::Stopwatch => {
                        if self.state.sw_laps.is_empty() {
                            let msg = "No laps recorded yet — press L while running";
                            let mw = msg.len().min(w) as u16;
                            let mx = r.x + r.width.saturating_sub(mw) / 2;
                            buf.set_stringn(mx, r.y, msg, w, styles.help_text);
                        } else {
                            let visible = r.height as usize;
                            let total = self.state.sw_laps.len();
                            let start = self
                                .lap_scroll
                                .min(total.saturating_sub(1))
                                .saturating_sub(visible.saturating_sub(1));
                            for (i, lap) in
                                self.state.sw_laps[start..].iter().take(visible).enumerate()
                            {
                                let line = format!(
                                    "Lap {:>2}   {}   (+{})",
                                    lap.number,
                                    format_stopwatch(lap.total),
                                    format_stopwatch(lap.split)
                                );
                                buf.set_stringn(r.x, r.y + i as u16, &line, w, styles.text);
                            }
                        }
                    }
                    ClockTab::Timer => {
                        let hint = "Up/Down: +/-1m | Left/Right: +/-10s | 0-9: Type MMSS";
                        let hw = hint.len().min(w) as u16;
                        let hx = r.x + r.width.saturating_sub(hw) / 2;
                        buf.set_stringn(hx, r.y, hint, w, styles.help_text);
                    }
                }
            }
        }

        // 5. Footer
        if let Some(r) = geom.slot("modal-footer") {
            let w = r.width as usize;
            if w > 0 && r.height > 0 {
                let fw = self.footer.chars().count().min(w) as u16;
                let fx = r.x + r.width.saturating_sub(fw) / 2;
                buf.set_stringn(fx, r.y, &self.footer, w, styles.help_text);
            }
        }
    }
}

fn draw_button_row(
    buf: &mut Buffer,
    x: u16,
    y: u16,
    width: u16,
    labels: &[&str],
    style: ratatui::style::Style,
) {
    if labels.is_empty() || width == 0 {
        return;
    }
    let cols = labels.len() as u16;
    let cell_w = (width / cols).max(1);
    for (i, lbl) in labels.iter().enumerate() {
        let cx = x + (i as u16) * cell_w;
        let max_w = if i + 1 == labels.len() {
            (x + width).saturating_sub(cx)
        } else {
            cell_w
        };
        let lw = lbl.chars().count().min(max_w as usize) as u16;
        let tx = cx + max_w.saturating_sub(lw) / 2;
        buf.set_stringn(tx, y, lbl, max_w as usize, style);
    }
}

/// Parses a right-aligned digit buffer like `"5"` -> 5s, `"500"` -> 5m 00s,
/// `"10530"` -> 1h 05m 30s.
fn parse_timer_digit_buffer(digits: &str) -> u64 {
    let padded = format!("{:0>6}", digits);
    let hours: u64 = padded[0..2].parse().unwrap_or(0);
    let mins: u64 = padded[2..4].parse().unwrap_or(0);
    let secs: u64 = padded[4..6].parse().unwrap_or(0);
    hours * 3600 + mins * 60 + secs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clock_modal_tabs_and_font_cycle() {
        let mut modal = ClockModal::new("Clock", ClockRuntimeState::default());
        assert_eq!(modal.state.tab, ClockTab::Clock);
        assert_eq!(modal.state.font, BigFontStyle::Led);

        modal.handle_key(KeyCode::Char('b'), KeyModifiers::NONE);
        assert_eq!(modal.state.font, BigFontStyle::LedBold);

        modal.handle_key(KeyCode::Tab, KeyModifiers::NONE);
        assert_eq!(modal.state.tab, ClockTab::Stopwatch);
        modal.handle_key(KeyCode::Tab, KeyModifiers::NONE);
        assert_eq!(modal.state.tab, ClockTab::Timer);
        modal.handle_key(KeyCode::Tab, KeyModifiers::NONE);
        assert_eq!(modal.state.tab, ClockTab::Clock);
    }

    #[test]
    fn test_timer_digit_parsing_and_presets() {
        assert_eq!(parse_timer_digit_buffer("30"), 30);
        assert_eq!(parse_timer_digit_buffer("500"), 300);
        assert_eq!(parse_timer_digit_buffer("10530"), 3600 + 300 + 30);

        let mut modal = ClockModal::new("Clock", ClockRuntimeState::default());
        modal.state.tab = ClockTab::Timer;
        for ch in "230".chars() {
            modal.handle_key(KeyCode::Char(ch), KeyModifiers::NONE);
        }
        assert_eq!(modal.state.timer_remaining(), Duration::from_secs(150));
    }

    #[test]
    fn test_stopwatch_toggle_and_reset() {
        let mut state = ClockRuntimeState::default();
        assert!(!state.is_stopwatch_running());
        state.toggle_stopwatch();
        assert!(state.is_stopwatch_running());
        assert!(state.status_badge().unwrap().starts_with("SW "));
        state.toggle_stopwatch();
        assert!(!state.is_stopwatch_running());
        state.reset_stopwatch();
        assert_eq!(state.stopwatch_elapsed(), Duration::ZERO);
    }

    #[test]
    fn test_clock_modal_close_button_click_matches_window_border() {
        let mut modal = ClockModal::new("Clock", ClockRuntimeState::default());
        let area = Rect::new(0, 0, 100, 40);
        let win = modal.dialog_rect(area);
        let close_x = win.x + win.width - 4;
        for col in close_x..=close_x + 2 {
            let ev = MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: col,
                row: win.y,
                modifiers: KeyModifiers::NONE,
            };
            assert_eq!(modal.handle_mouse(ev, area), ClockAction::Close);
        }
        // Padding row below [X] does not close
        let miss = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: close_x + 1,
            row: win.y + 1,
            modifiers: KeyModifiers::NONE,
        };
        assert_eq!(modal.handle_mouse(miss, area), ClockAction::None);
    }
}

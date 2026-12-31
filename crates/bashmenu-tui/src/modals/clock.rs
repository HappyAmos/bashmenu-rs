//! Built-in popup Clock, Stopwatch, and Countdown Timer modal (`{clock}` / `bm --clock`).
//!
//! Layout-driven via `defaults/layouts/modal-clock.html`
//! ([`crate::ModalLayoutKind::Clock`]) with background persistence via
//! [`ClockRuntimeState`] so an active stopwatch or countdown timer keeps
//! running even after the modal is closed.

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Condvar, Mutex,
};
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use unicode_width::UnicodeWidthStr;

use crate::big_font::{render_big_text_fit_with_blink, BigFontStyle};
use crate::style::ResolvedThemeStyles;
use crate::unicode_font::unicode_fonts_enabled;

/// Default outer modal dimensions (kept in lockstep with `defaults/layouts/modal-clock.html`).
/// Width 74 (68 inner cols) fits `"12:34:56 PM"` (66 cols) in `led`/`led-bold`/`block`/`tall`,
/// and height 23 (`display` height 8 = 7 digit rows + 1 subtitle row) fits `tall` natively.
const CLOCK_MODAL_W: u16 = 74;
const CLOCK_MODAL_H: u16 = 23;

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
    /// Set when [`BackgroundTimerAlarmGuard`] already fired the local audio
    /// chime (and optional desktop notification) while a child process owned
    /// the terminal, so returning to the main loop avoids double-chiming.
    timer_background_audio_fired: bool,
    /// Stays `true` after a timer hits zero until the user dismisses/resets it.
    timer_alarm_active: bool,
    /// Whether audio chime / terminal bell / SSH OSC alerts are muted.
    pub sound_muted: bool,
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
            timer_background_audio_fired: false,
            timer_alarm_active: false,
            sound_muted: false,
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

    /// Returns `true` if a finished countdown alarm is still awaiting dismissal.
    pub fn is_timer_alarm_active(&self) -> bool {
        self.timer_alarm_active
    }

    /// Clears the flashing finished-timer alarm state.
    pub fn dismiss_timer_alarm(&mut self) {
        self.timer_alarm_active = false;
    }

    /// Toggles audio / bell / SSH notification mute for countdown alerts.
    pub fn toggle_sound_muted(&mut self) {
        self.sound_muted = !self.sound_muted;
    }

    /// Returns `true` if stopwatch, timer, or a flashing timer-done alarm is active.
    pub fn has_active_background_task(&self) -> bool {
        self.is_stopwatch_running() || self.is_timer_running() || self.timer_alarm_active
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
        self.timer_background_audio_fired = false;
        self.timer_alarm_active = false;
    }

    /// Adjusts the timer by `delta_secs` (clamped to `0..=99:59:59`).
    pub fn adjust_timer_secs(&mut self, delta_secs: i64) {
        let current = self.timer_remaining().as_secs() as i64;
        let next = (current + delta_secs).clamp(0, 99 * 3600 + 59 * 60 + 59) as u64;
        let dur = Duration::from_secs(next);
        if self.timer_deadline.is_some() {
            self.timer_deadline = Some(Instant::now() + dur);
            self.timer_finished_alerted = false;
            self.timer_background_audio_fired = false;
            self.timer_alarm_active = false;
        } else {
            self.timer_remaining_paused = dur;
            self.timer_initial = dur;
            self.timer_finished_alerted = false;
            self.timer_background_audio_fired = false;
            self.timer_alarm_active = false;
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
                self.timer_background_audio_fired = false;
                self.timer_alarm_active = false;
            }
        }
    }

    /// Resets the countdown timer back to `timer_initial`.
    pub fn reset_timer(&mut self) {
        self.timer_deadline = None;
        self.timer_remaining_paused = self.timer_initial;
        self.timer_finished_alerted = false;
        self.timer_background_audio_fired = false;
        self.timer_alarm_active = false;
    }

    /// Consumes and returns whether a [`BackgroundTimerAlarmGuard`] already
    /// played the local audio chime while a child process owned the terminal.
    pub fn take_background_audio_fired(&mut self) -> bool {
        std::mem::replace(&mut self.timer_background_audio_fired, false)
    }

    /// Arms a scoped background sleeper thread for the duration of a blocking
    /// child process or framebuffer console so local audio chimes (and
    /// optional non-TTY desktop notifications) still fire right on time
    /// without writing escape sequences to the child's TTY or `/dev/fb0`.
    pub fn arm_background_alarm(
        &mut self,
        title: impl Into<String>,
        message: impl Into<String>,
    ) -> BackgroundTimerAlarmGuard<'_> {
        if is_ssh_session() {
            return BackgroundTimerAlarmGuard::inactive(self);
        }
        self.arm_background_alarm_with(title.into(), message.into(), |t, m| {
            fire_background_local_alert(&t, &m);
        })
    }

    fn arm_background_alarm_with<F>(
        &mut self,
        title: String,
        message: String,
        on_fire: F,
    ) -> BackgroundTimerAlarmGuard<'_>
    where
        F: FnOnce(String, String) + Send + 'static,
    {
        if self.sound_muted || self.timer_finished_alerted || self.timer_background_audio_fired {
            return BackgroundTimerAlarmGuard::inactive(self);
        }
        let Some(deadline) = self.timer_deadline else {
            return BackgroundTimerAlarmGuard::inactive(self);
        };

        let cancel = Arc::new((Mutex::new(false), Condvar::new()));
        let fired = Arc::new(AtomicBool::new(false));
        let cancel_clone = Arc::clone(&cancel);
        let fired_clone = Arc::clone(&fired);

        let spawned = std::thread::Builder::new()
            .name("bm-timer-bg-watch".into())
            .spawn(move || {
                let (lock, cvar) = &*cancel_clone;
                let mut cancelled = lock.lock().unwrap_or_else(|e| e.into_inner());
                let should_fire = loop {
                    if *cancelled {
                        break false;
                    }
                    let now = Instant::now();
                    if now >= deadline {
                        fired_clone.store(true, Ordering::SeqCst);
                        break true;
                    }
                    let remaining = deadline.saturating_duration_since(now);
                    let (guard, _) = cvar
                        .wait_timeout(cancelled, remaining)
                        .unwrap_or_else(|e| e.into_inner());
                    cancelled = guard;
                };
                drop(cancelled);
                if should_fire {
                    on_fire(title, message);
                }
            });

        if spawned.is_ok() {
            BackgroundTimerAlarmGuard {
                state: self,
                cancel: Some(cancel),
                fired,
            }
        } else {
            BackgroundTimerAlarmGuard::inactive(self)
        }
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
                    self.timer_alarm_active = true;
                    return true;
                }
            }
        }
        false
    }

    /// Compact badge for the main menu status gutter when a timer or stopwatch
    /// is actively running (or a completed timer alarm is pulsing) in the background.
    pub fn status_badge(&self) -> Option<String> {
        if self.timer_alarm_active {
            let blink_on = bashmenu_core::current_local_clock()
                .second
                .is_multiple_of(2);
            return Some(if blink_on {
                "TMR DONE!".to_string()
            } else {
                "TMR 00:00".to_string()
            });
        }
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
        super::frame::solve_modal_in_area(area, CLOCK_MODAL_W, CLOCK_MODAL_H, &layout, &flags)
            .window_rect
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
            KeyCode::Char('b') => {
                self.state.font = self.state.font.next();
                return ClockAction::None;
            }
            KeyCode::Char('B') => {
                self.state.font = self.state.font.prev();
                return ClockAction::None;
            }
            KeyCode::Char('m') | KeyCode::Char('M') => {
                self.state.toggle_sound_muted();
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
                    if self.state.is_timer_alarm_active() && self.timer_digits.is_empty() {
                        self.state.reset_timer();
                    } else {
                        self.apply_timer_digits_if_any();
                        self.state.toggle_timer();
                    }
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
        let geom =
            super::frame::solve_modal_in_area(area, CLOCK_MODAL_W, CLOCK_MODAL_H, &layout, &flags);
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
                            // 5 action buttons: Start/Pause | -1m | +1m | Reset | Mute
                            let col = (rel_x * 5) / w;
                            match col {
                                0 => {
                                    if self.state.is_timer_alarm_active()
                                        && self.timer_digits.is_empty()
                                    {
                                        self.state.reset_timer();
                                    } else {
                                        self.apply_timer_digits_if_any();
                                        self.state.toggle_timer();
                                    }
                                }
                                1 => {
                                    self.timer_digits.clear();
                                    self.state.adjust_timer_secs(-60);
                                }
                                2 => {
                                    self.timer_digits.clear();
                                    self.state.adjust_timer_secs(60);
                                }
                                3 => {
                                    self.timer_digits.clear();
                                    self.state.reset_timer();
                                }
                                _ => {
                                    self.state.toggle_sound_muted();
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
            CLOCK_MODAL_W,
            CLOCK_MODAL_H,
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
                        let raw_date = now.format_date_line();
                        let d = match self.state.font {
                            BigFontStyle::Unicode(uf) if unicode_fonts_enabled() => {
                                let styled = crate::big_font::format_clock_date_with_unicode_font(
                                    &raw_date, uf,
                                );
                                if UnicodeWidthStr::width(styled.as_str()) <= w {
                                    styled
                                } else {
                                    raw_date
                                }
                            }
                            _ => raw_date,
                        };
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
                        let alarm_blink = self.state.is_timer_alarm_active()
                            && bashmenu_core::current_local_clock()
                                .second
                                .is_multiple_of(2);
                        let sub = if self.state.is_timer_running() {
                            "COUNTING DOWN (runs in background)".to_string()
                        } else if self.state.is_timer_alarm_active() {
                            "TIME'S UP! — Space or R to dismiss".to_string()
                        } else if rem.is_zero() {
                            "TIME'S UP! — R to reset".to_string()
                        } else if !self.timer_digits.is_empty() {
                            format!("Typing: {} — Space to start", self.timer_digits)
                        } else {
                            "PAUSED — Type digits or click preset".to_string()
                        };
                        let st = if self.state.is_timer_alarm_active() {
                            if alarm_blink {
                                styles.highlight.add_modifier(Modifier::BOLD)
                            } else {
                                styles.accent.add_modifier(Modifier::BOLD)
                            }
                        } else if rem.is_zero() && !self.state.is_timer_running() {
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
                    let lw = UnicodeWidthStr::width(line.as_str()).min(w) as u16;
                    let x = r.x + r.width.saturating_sub(lw) / 2;
                    buf.set_stringn(x, y, line, w, main_style);
                }

                if r.height >= 2 {
                    let sub_y = r.y + r.height - 1;
                    let sw = UnicodeWidthStr::width(subtitle.as_str()).min(w) as u16;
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
                            } else if self.state.is_timer_alarm_active() {
                                "[ Dismiss ]"
                            } else {
                                "[ Start ]"
                            };
                            let snd_lbl = if self.state.sound_muted {
                                "[ M:Mute ]"
                            } else {
                                "[ M:Snd ]"
                            };
                            draw_button_row(
                                buf,
                                r.x,
                                r.y + 2,
                                r.width,
                                &[sp_lbl, "[ -1m ]", "[ +1m ]", "[ Reset ]", snd_lbl],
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
                        let info = "b/B: 9 big (retro..) + 11 Unicode (outlined, segmented..)";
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
                        let hint = "Up/Down:±1m | Left/Right:±10s | 0-9:MMSS | M:Mute";
                        let hw = hint.chars().count().min(w) as u16;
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

/// Returns `true` when running inside an SSH session (`SSH_CONNECTION`,
/// `SSH_CLIENT`, or `SSH_TTY` is set and non-empty).
pub fn is_ssh_session() -> bool {
    ["SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY"]
        .iter()
        .any(|var| std::env::var(var).map(|v| !v.is_empty()).unwrap_or(false))
}

fn sanitize_osc_text(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .map(|c| if c == ';' { ',' } else { c })
        .collect()
}

/// Builds a terminal desktop-notification escape sequence appropriate for the
/// remote/local terminal emulator, or `None` when OSC notifications should be
/// skipped (e.g. raw Linux VT, `dumb`, or inside `tmux`).
pub fn osc_notification_sequence(
    term: &str,
    term_program: &str,
    wt_session: bool,
    in_tmux: bool,
    title: &str,
    body: &str,
) -> Option<String> {
    if in_tmux {
        return None;
    }
    let term_lower = term.trim().to_ascii_lowercase();
    let tp_lower = term_program.trim().to_ascii_lowercase();
    let clean_title = sanitize_osc_text(title);
    let clean_body = sanitize_osc_text(body);

    if term_lower.contains("kitty") || tp_lower == "kitty" {
        return Some(format!(
            "\x1b]99;i=1:d=0:p=title;{}\x1b\\\x1b]99;i=1:d=1:p=body;{}\x1b\\",
            clean_title, clean_body
        ));
    }
    if term_lower.is_empty() || term_lower == "linux" || term_lower == "dumb" {
        return None;
    }
    if wt_session || tp_lower == "iterm.app" || tp_lower == "apple_terminal" {
        return Some(format!("\x1b]9;{}: {}\x07", clean_title, clean_body));
    }
    Some(format!(
        "\x1b]777;notify;{};{}\x07",
        clean_title, clean_body
    ))
}

/// Synthesizes a compact 8 kHz 8-bit mono WAV double-chime in memory so Linux
/// `aplay` can play an alert even if freedesktop sound files are absent.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn build_beep_wav() -> Vec<u8> {
    const SAMPLE_RATE: u32 = 8_000;
    const SEG1_LEN: usize = 1_120; // 140 ms @ 880 Hz
    const GAP_LEN: usize = 560; // 70 ms silence
    const SEG2_LEN: usize = 1_600; // 200 ms @ 1175 Hz
    let num_samples = SEG1_LEN + GAP_LEN + SEG2_LEN;
    let data_size = num_samples as u32;
    let file_size = 36 + data_size;

    let mut wav = Vec::with_capacity(44 + num_samples);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&file_size.to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes()); // byte rate
    wav.extend_from_slice(&1u16.to_le_bytes()); // block align
    wav.extend_from_slice(&8u16.to_le_bytes()); // bits per sample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_size.to_le_bytes());

    let push_tone = |buf: &mut Vec<u8>, len: usize, freq_hz: f32| {
        for i in 0..len {
            let t = i as f32 / SAMPLE_RATE as f32;
            // Gentle fade-out envelope on the last 15% to avoid click artifacts
            let env = if i > (len * 85) / 100 {
                (len - i) as f32 / ((len * 15) / 100).max(1) as f32
            } else {
                1.0
            };
            let sample = (std::f32::consts::TAU * freq_hz * t).sin() * env * 90.0 + 128.0;
            buf.push(sample.clamp(0.0, 255.0) as u8);
        }
    };

    push_tone(&mut wav, SEG1_LEN, 880.0);
    wav.resize(wav.len() + GAP_LEN, 128);
    push_tone(&mut wav, SEG2_LEN, 1175.0);
    wav
}

/// Plays a short audible chime on the local machine's speakers (never called
/// over SSH). Runs inside a background thread so it cannot block the TUI.
fn play_local_timer_chime() {
    #[cfg(target_os = "linux")]
    {
        use std::io::Write;
        use std::path::Path;
        use std::process::{Command, Stdio};

        let sound_files = [
            "/usr/share/sounds/freedesktop/stereo/alarm-clock-elapsed.oga",
            "/usr/share/sounds/freedesktop/stereo/complete.oga",
            "/usr/share/sounds/freedesktop/stereo/bell.oga",
        ];
        for path in sound_files {
            if Path::new(path).exists() {
                for player in ["pw-play", "paplay"] {
                    if let Ok(status) = Command::new(player)
                        .arg(path)
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status()
                    {
                        if status.success() {
                            return;
                        }
                    }
                }
            }
        }

        for event_id in ["alarm-clock-elapsed", "bell"] {
            if let Ok(status) = Command::new("canberra-gtk-play")
                .args(["-i", event_id])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
            {
                if status.success() {
                    return;
                }
            }
        }

        if let Ok(mut child) = Command::new("aplay")
            .args(["-q", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(&build_beep_wav());
            }
            let _ = child.wait();
        }
    }

    #[cfg(target_os = "macos")]
    {
        use std::path::Path;
        use std::process::{Command, Stdio};

        for path in [
            "/System/Library/Sounds/Glass.aiff",
            "/System/Library/Sounds/Ping.aiff",
        ] {
            if Path::new(path).exists() {
                if let Ok(status) = Command::new("afplay")
                    .arg(path)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                {
                    if status.success() {
                        return;
                    }
                }
            }
        }
    }

    #[cfg(windows)]
    {
        use std::process::{Command, Stdio};

        let _ = Command::new("powershell")
            .args([
                "-NoProfile",
                "-WindowStyle",
                "Hidden",
                "-Command",
                "[console]::beep(880, 350)",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

/// Scoped RAII guard returned by [`ClockRuntimeState::arm_background_alarm`].
///
/// Cancels the background sleeper immediately on drop (without blocking on
/// audio playback) and records whether the background chime already fired so
/// the host TUI does not double-chime upon resuming.
pub struct BackgroundTimerAlarmGuard<'a> {
    state: &'a mut ClockRuntimeState,
    cancel: Option<Arc<(Mutex<bool>, Condvar)>>,
    fired: Arc<AtomicBool>,
}

impl<'a> BackgroundTimerAlarmGuard<'a> {
    fn inactive(state: &'a mut ClockRuntimeState) -> Self {
        Self {
            state,
            cancel: None,
            fired: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl Drop for BackgroundTimerAlarmGuard<'_> {
    fn drop(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            let (lock, cvar) = &*cancel;
            let mut cancelled = lock.lock().unwrap_or_else(|e| e.into_inner());
            *cancelled = true;
            cvar.notify_one();
            if self.fired.load(Ordering::SeqCst) {
                self.state.timer_background_audio_fired = true;
            }
        }
    }
}

/// Fires a non-TTY local alert (optional desktop notification + local speaker
/// chime) from the background sleeper thread while a child process owns the
/// terminal. Never writes anything to stdout/TTY.
fn fire_background_local_alert(title: &str, message: &str) {
    #[cfg(target_os = "linux")]
    let mut notify_child = {
        use std::process::{Command, Stdio};

        let has_gui = std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty())
            || std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
        if has_gui {
            Command::new("notify-send")
                .args(["-a", "BashMenu", "-u", "normal", "--", title, message])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .ok()
        } else {
            None
        }
    };

    #[cfg(not(target_os = "linux"))]
    let _ = (title, message);

    play_local_timer_chime();

    #[cfg(target_os = "linux")]
    if let Some(ref mut child) = notify_child {
        let _ = child.wait();
    }
}

/// Fires the countdown-completion alert:
/// - No-op when `muted` is `true` (visual toast & flashing badge still appear).
/// - Always sends ASCII BEL (`\x07`) to the terminal.
/// - Over SSH: skips remote speaker playback and emits an OSC desktop
///   notification (`OSC 99` / `OSC 777` / `OSC 9`) to the user's local terminal.
/// - Locally: plays an audible chime on the system speakers in a background thread.
pub fn trigger_timer_alert(title: &str, message: &str, muted: bool) {
    trigger_timer_alert_ex(title, message, muted, false);
}

/// Extended countdown-completion alert that skips local BEL/chime playback
/// when `background_audio_already_fired` is `true` (for example, after
/// [`BackgroundTimerAlarmGuard`] already chimed while a child process was running).
pub fn trigger_timer_alert_ex(
    title: &str,
    message: &str,
    muted: bool,
    background_audio_already_fired: bool,
) {
    if muted {
        return;
    }

    let ssh = is_ssh_session();
    if background_audio_already_fired && !ssh {
        return;
    }

    use std::io::Write;
    let mut stdout = std::io::stdout();
    let _ = stdout.write_all(b"\x07");

    if ssh {
        let term = std::env::var("TERM").unwrap_or_default();
        let term_program = std::env::var("TERM_PROGRAM").unwrap_or_default();
        let wt_session = std::env::var("WT_SESSION")
            .map(|v| !v.is_empty())
            .unwrap_or(false);
        let in_tmux = std::env::var("TMUX")
            .map(|v| !v.is_empty())
            .unwrap_or(false);
        if let Some(seq) =
            osc_notification_sequence(&term, &term_program, wt_session, in_tmux, title, message)
        {
            let _ = stdout.write_all(seq.as_bytes());
        }
        let _ = stdout.flush();
    } else {
        let _ = stdout.flush();
        let _ = std::thread::Builder::new()
            .name("bm-timer-chime".into())
            .spawn(play_local_timer_chime);
    }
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

    #[test]
    fn test_timer_alarm_active_badge_and_dismiss() {
        let mut state = ClockRuntimeState::default();
        state.set_timer_duration(Duration::from_secs(1));
        state.timer_deadline = Some(Instant::now() - Duration::from_millis(10));
        assert!(state.poll_timer_finished());
        assert!(!state.poll_timer_finished());
        assert!(state.is_timer_alarm_active());
        assert!(state.has_active_background_task());
        let badge = state.status_badge().expect("flashing done badge");
        assert!(badge == "TMR DONE!" || badge == "TMR 00:00");

        let mut modal = ClockModal::new("Clock", state);
        modal.state.tab = ClockTab::Timer;
        modal.handle_key(KeyCode::Char(' '), KeyModifiers::NONE);
        assert!(!modal.state.is_timer_alarm_active());
        assert_eq!(modal.state.timer_remaining(), Duration::from_secs(1));
    }

    #[test]
    fn test_sound_mute_toggle_key() {
        let mut modal = ClockModal::new("Clock", ClockRuntimeState::default());
        assert!(!modal.state.sound_muted);
        modal.handle_key(KeyCode::Char('m'), KeyModifiers::NONE);
        assert!(modal.state.sound_muted);
        modal.handle_key(KeyCode::Char('M'), KeyModifiers::NONE);
        assert!(!modal.state.sound_muted);
    }

    #[test]
    fn test_osc_notification_sequences() {
        // Kitty -> OSC 99
        let kitty = osc_notification_sequence(
            "xterm-kitty",
            "kitty",
            false,
            false,
            "Clock;Timer",
            "Done!\nNow",
        )
        .unwrap();
        assert!(kitty.starts_with("\x1b]99;"));
        assert!(kitty.contains("Clock,Timer"));
        assert!(kitty.contains("Done!Now"));

        // WezTerm / xterm-256color -> OSC 777
        let wez = osc_notification_sequence(
            "xterm-256color",
            "WezTerm",
            false,
            false,
            "Clock",
            "Time's up!",
        )
        .unwrap();
        assert_eq!(wez, "\x1b]777;notify;Clock;Time's up!\x07");

        // Windows Terminal / iTerm2 -> OSC 9
        let wt =
            osc_notification_sequence("xterm-256color", "", true, false, "Clock", "Time's up!")
                .unwrap();
        assert_eq!(wt, "\x1b]9;Clock: Time's up!\x07");

        // Raw Linux VT, dumb, and tmux -> None
        assert!(osc_notification_sequence("linux", "", false, false, "Clock", "Done").is_none());
        assert!(osc_notification_sequence("dumb", "", false, false, "Clock", "Done").is_none());
        assert!(
            osc_notification_sequence("xterm-kitty", "kitty", false, true, "Clock", "Done")
                .is_none()
        );
    }

    #[test]
    fn test_build_beep_wav_header() {
        let wav = build_beep_wav();
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[36..40], b"data");
        assert!(wav.len() > 3_000);
    }

    #[test]
    fn test_background_alarm_cancels_cleanly_before_deadline() {
        let mut state = ClockRuntimeState::default();
        state.set_timer_duration(Duration::from_secs(60));
        state.toggle_timer();

        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let calls_clone = Arc::clone(&calls);
        {
            let _guard = state.arm_background_alarm_with(
                "Clock".to_string(),
                "Done".to_string(),
                move |_, _| {
                    calls_clone.fetch_add(1, Ordering::SeqCst);
                },
            );
            std::thread::sleep(Duration::from_millis(15));
        }

        assert!(!state.take_background_audio_fired());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn test_background_alarm_fires_at_deadline_and_sets_flag() {
        let mut state = ClockRuntimeState::default();
        state.set_timer_duration(Duration::from_secs(1));
        state.timer_deadline = Some(Instant::now() + Duration::from_millis(25));

        let done_notify = Arc::new((Mutex::new(false), Condvar::new()));
        let done_clone = Arc::clone(&done_notify);
        {
            let _guard = state.arm_background_alarm_with(
                "Clock".to_string(),
                "Done".to_string(),
                move |_, _| {
                    let (lock, cvar) = &*done_clone;
                    let mut fired = lock.lock().unwrap();
                    *fired = true;
                    cvar.notify_one();
                },
            );
            let (lock, cvar) = &*done_notify;
            let guard = lock.lock().unwrap();
            let (fired, _) = cvar
                .wait_timeout_while(guard, Duration::from_secs(2), |f| !*f)
                .unwrap();
            assert!(*fired, "background alarm callback should have fired");
        }

        assert!(state.take_background_audio_fired());
        // Consumed once so subsequent checks return false
        assert!(!state.take_background_audio_fired());
        assert!(state.poll_timer_finished());
        assert!(state.is_timer_alarm_active());
    }

    #[test]
    fn test_background_alarm_skipped_when_muted_or_already_fired() {
        let mut state = ClockRuntimeState::default();
        state.set_timer_duration(Duration::from_secs(1));
        state.timer_deadline = Some(Instant::now() + Duration::from_millis(10));
        state.sound_muted = true;

        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let calls_clone = Arc::clone(&calls);
        {
            let _guard = state.arm_background_alarm_with(
                "Clock".to_string(),
                "Done".to_string(),
                move |_, _| {
                    calls_clone.fetch_add(1, Ordering::SeqCst);
                },
            );
            std::thread::sleep(Duration::from_millis(30));
        }

        assert!(!state.take_background_audio_fired());
        assert_eq!(calls.load(Ordering::SeqCst), 0);

        // Resetting clears any previous background-fired flag
        state.sound_muted = false;
        state.timer_background_audio_fired = true;
        state.reset_timer();
        assert!(!state.take_background_audio_fired());
    }
}

//! Hybrid Linux virtual-console (true TTY) mouse and multi-touch touchpad support.
//!
//! Graphical terminal emulators (`gnome-terminal`, `alacritty`, etc.) translate
//! mouse input into ANSI escape sequences that `crossterm::event` reads from
//! `stdin`. Bare Linux virtual consoles (`/dev/tty1`–`/dev/tty6`) do not emit
//! those sequences.
//!
//! When running on a real Linux console, this module automatically attaches to:
//! 1. **Linux `evdev`** (`/dev/input/event*`) when touchpad support is enabled
//!    and the user has read permission (e.g. `input` group) — provides
//!    pixel-smooth `/dev/fb0` pointer gliding, calibrated touchpad sensitivity,
//!    tap-to-click, and **2-finger vertical scrolling**, plus simultaneous USB
//!    mouse support.
//! 2. **GPM** (`/dev/gpmctl`) if the `gpm` daemon is running (zero extra groups).
//! 3. **Raw `/dev/input/mice`** (ImPS/2 4-byte wheel protocol with 3-byte PS/2
//!    fallback) if `evdev` is disabled or unavailable.
//!
//! Incoming events are converted into standard [`crossterm::event::Event::Mouse`]
//! values and multiplexed transparently with keyboard events via [`poll_event`]
//! and [`read_event`]. Outside a Linux console (desktop terminals, SSH, macOS,
//! Windows), [`poll_event`] and [`read_event`] delegate straight to `crossterm`
//! with zero overhead.

use crossterm::event::{self, Event, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use std::collections::VecDeque;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
use std::thread::JoinHandle;

/// Sentinel value in [`CURSOR_PACKED`] / [`CURSOR_NORM_PACKED`] meaning hidden/unset.
const CURSOR_HIDDEN: u32 = u32::MAX;

/// Active TTY mouse backend mode.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TtyMouseBackend {
    /// Inactive (desktop terminal, non-Linux OS, disabled, or no mouse source available).
    None = 0,
    /// Connected to the Linux `gpm` daemon over `/dev/gpmctl`.
    Gpm = 1,
    /// Reading raw packets from `/dev/input/mice`.
    RawMice = 2,
    /// Reading Linux `evdev` (`/dev/input/event*`) multi-touch touchpad and/or mouse.
    Evdev = 3,
}

impl TtyMouseBackend {
    fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Gpm,
            2 => Self::RawMice,
            3 => Self::Evdev,
            _ => Self::None,
        }
    }
}

/// Runtime configuration for Linux TTY mouse & touchpad support.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TtyMouseConfig {
    /// Master enable/disable switch for Linux TTY mouse support.
    pub enabled: bool,
    /// Enable Linux `evdev` multi-touch touchpad backend (pixel-smooth pointer
    /// + 2-finger vertical scrolling). When `false`, prefers GPM / `/dev/input/mice`.
    pub touchpad_enabled: bool,
    /// Pointer speed multiplier (`0.25`..=`3.0`, default `1.0`).
    pub speed: f32,
    /// Invert 2-finger touchpad scroll direction ("natural" scrolling).
    pub natural_scroll: bool,
}

impl Default for TtyMouseConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            touchpad_enabled: true,
            speed: 1.0,
            natural_scroll: false,
        }
    }
}

/// Active backend flag for fast lock-free checks in `poll_event`/`read_event`.
static ACTIVE_BACKEND: AtomicU8 = AtomicU8::new(TtyMouseBackend::None as u8);

/// Packed `(col << 16) | row` cursor cell position, or [`CURSOR_HIDDEN`].
static CURSOR_PACKED: AtomicU32 = AtomicU32::new(CURSOR_HIDDEN);

/// Packed `(norm_x << 16) | norm_y` normalized pointer position in `[0..=65535]`
/// for pixel-smooth `/dev/fb0` software cursor rendering, or [`CURSOR_HIDDEN`]
/// when only cell-snapped coordinates (e.g. GPM) are available.
static CURSOR_NORM_PACKED: AtomicU32 = AtomicU32::new(CURSOR_HIDDEN);

/// Whether the active terminal is currently rendering directly to `/dev/fb0`.
static FRAMEBUFFER_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Live runtime config atomics.
static CFG_ENABLED: AtomicBool = AtomicBool::new(true);
static CFG_TOUCHPAD_ENABLED: AtomicBool = AtomicBool::new(true);
/// Pointer speed stored as percent (`25`..=`300`, default `100`).
static CFG_SPEED_PCT: AtomicU16 = AtomicU16::new(100);
static CFG_NATURAL_SCROLL: AtomicBool = AtomicBool::new(false);

/// Shared pending mouse event queue fed by the Linux background reader thread.
static EVENT_QUEUE: OnceLock<Mutex<VecDeque<Event>>> = OnceLock::new();

fn event_queue() -> &'static Mutex<VecDeque<Event>> {
    EVENT_QUEUE.get_or_init(|| Mutex::new(VecDeque::new()))
}

/// Returns the currently active TTY mouse backend.
pub fn active_backend() -> TtyMouseBackend {
    TtyMouseBackend::from_u8(ACTIVE_BACKEND.load(Ordering::Relaxed))
}

/// Returns `true` if a Linux TTY mouse backend is currently active.
pub fn is_active() -> bool {
    active_backend() != TtyMouseBackend::None
}

/// Returns the current runtime [`TtyMouseConfig`].
pub fn current_config() -> TtyMouseConfig {
    TtyMouseConfig {
        enabled: CFG_ENABLED.load(Ordering::Relaxed),
        touchpad_enabled: CFG_TOUCHPAD_ENABLED.load(Ordering::Relaxed),
        speed: (CFG_SPEED_PCT.load(Ordering::Relaxed) as f32 / 100.0).clamp(0.25, 3.0),
        natural_scroll: CFG_NATURAL_SCROLL.load(Ordering::Relaxed),
    }
}

/// Applies a new runtime [`TtyMouseConfig`], restarting the Linux TTY mouse
/// backend if `enabled` or `touchpad_enabled` changed.
pub fn apply_config(cfg: TtyMouseConfig) {
    let prev_enabled = CFG_ENABLED.swap(cfg.enabled, Ordering::Relaxed);
    let prev_touchpad = CFG_TOUCHPAD_ENABLED.swap(cfg.touchpad_enabled, Ordering::Relaxed);
    let pct = (cfg.speed.clamp(0.25, 3.0) * 100.0).round() as u16;
    CFG_SPEED_PCT.store(pct.clamp(25, 300), Ordering::Relaxed);
    CFG_NATURAL_SCROLL.store(cfg.natural_scroll, Ordering::Relaxed);

    if prev_enabled != cfg.enabled || prev_touchpad != cfg.touchpad_enabled {
        platform::restart_if_running();
    }
}

/// Notifies the TTY mouse subsystem whether direct `/dev/fb0` framebuffer
/// rendering is currently active.
pub fn set_framebuffer_active(active: bool) {
    FRAMEBUFFER_ACTIVE.store(active, Ordering::Relaxed);
}

/// Returns the current software mouse cursor cell `(col, row)`, or `None` if
/// no TTY mouse cursor is active/positioned yet.
pub fn cursor_cell() -> Option<(u16, u16)> {
    let packed = CURSOR_PACKED.load(Ordering::Relaxed);
    if packed == CURSOR_HIDDEN {
        None
    } else {
        Some(((packed >> 16) as u16, (packed & 0xFFFF) as u16))
    }
}

/// Returns the normalized `[0..=65535]` sub-cell pointer position `(nx, ny)`
/// for pixel-smooth `/dev/fb0` arrow rendering, or `None` when only cell
/// coordinates are available (e.g. GPM).
pub fn cursor_normalized() -> Option<(u16, u16)> {
    let packed = CURSOR_NORM_PACKED.load(Ordering::Relaxed);
    if packed == CURSOR_HIDDEN {
        None
    } else {
        Some(((packed >> 16) as u16, (packed & 0xFFFF) as u16))
    }
}

/// Returns `true` when running on a plain text TTY (no `/dev/fb0`) with raw
/// `/dev/input/mice` or `evdev` (no GPM), so `TerminalGuard::draw` should
/// invert the cell under the cursor as a lightweight pointer indicator.
pub fn needs_software_cell_cursor() -> bool {
    matches!(
        active_backend(),
        TtyMouseBackend::RawMice | TtyMouseBackend::Evdev
    ) && !FRAMEBUFFER_ACTIVE.load(Ordering::Relaxed)
}

/// Updates the shared cursor cell position (clearing normalized sub-cell pos).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn set_cursor_cell(col: u16, row: u16) {
    let packed = ((col as u32) << 16) | (row as u32);
    CURSOR_PACKED.store(packed, Ordering::Relaxed);
    CURSOR_NORM_PACKED.store(CURSOR_HIDDEN, Ordering::Relaxed);
}

/// Updates both the shared cursor cell position and sub-cell normalized
/// position in `[0.0..=1.0]` for pixel-smooth `/dev/fb0` rendering.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn set_cursor_normalized(col: u16, row: u16, norm_x: f32, norm_y: f32) {
    let packed = ((col as u32) << 16) | (row as u32);
    CURSOR_PACKED.store(packed, Ordering::Relaxed);
    let nx = (norm_x.clamp(0.0, 1.0) * 65535.0).round() as u16;
    let ny = (norm_y.clamp(0.0, 1.0) * 65535.0).round() as u16;
    let norm_packed = ((nx as u32) << 16) | (ny as u32);
    CURSOR_NORM_PACKED.store(norm_packed, Ordering::Relaxed);
}

/// Hides the shared software cursor position.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn clear_cursor_cell() {
    CURSOR_PACKED.store(CURSOR_HIDDEN, Ordering::Relaxed);
    CURSOR_NORM_PACKED.store(CURSOR_HIDDEN, Ordering::Relaxed);
}

/// Pushes a mouse event into the shared queue, coalescing consecutive
/// `MouseEventKind::Moved` events so rapid pointer sweeps never lag the UI.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn push_mouse_event_raw(ev: MouseEvent) {
    if let Ok(mut q) = event_queue().lock() {
        if matches!(ev.kind, MouseEventKind::Moved) {
            if let Some(Event::Mouse(last)) = q.back_mut() {
                if matches!(last.kind, MouseEventKind::Moved) {
                    *last = ev;
                    return;
                }
            }
        }
        if q.len() >= 256 {
            q.pop_front();
        }
        q.push_back(Event::Mouse(ev));
    }
}

/// Pushes a cell-snapped mouse event (used by GPM).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn push_mouse_event(ev: MouseEvent) {
    set_cursor_cell(ev.column, ev.row);
    push_mouse_event_raw(ev);
}

/// Pushes a mouse event with normalized sub-cell pointer coordinates.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn push_mouse_event_normalized(ev: MouseEvent, norm_x: f32, norm_y: f32) {
    set_cursor_normalized(ev.column, ev.row, norm_x, norm_y);
    push_mouse_event_raw(ev);
}

/// Returns `true` if there is at least one queued TTY mouse event.
fn has_pending_tty_event() -> bool {
    if !is_active() {
        return false;
    }
    event_queue().lock().map(|q| !q.is_empty()).unwrap_or(false)
}

/// Pops the next queued TTY mouse event, if any.
fn pop_tty_event() -> Option<Event> {
    if !is_active() {
        return None;
    }
    event_queue().lock().ok()?.pop_front()
}

/// Clears any queued TTY mouse events (used on terminal suspend/resume).
pub fn drain_queued_events() {
    if let Ok(mut q) = event_queue().lock() {
        q.clear();
    }
}

/// Clears all buffered terminal keyboard events (from either the bare Linux
/// TTY raw reader or `crossterm`) as well as any queued TTY mouse events.
pub fn drain_all_events() {
    if crate::linux_tty_input::is_enabled() {
        crate::linux_tty_input::drain();
    } else {
        while event::poll(Duration::ZERO).unwrap_or(false) {
            let _ = event::read();
        }
    }
    drain_queued_events();
}

fn poll_backend_event(timeout: Duration) -> io::Result<bool> {
    if crate::linux_tty_input::is_enabled() {
        crate::linux_tty_input::poll(timeout)
    } else {
        event::poll(timeout)
    }
}

fn read_backend_event() -> io::Result<Event> {
    if crate::linux_tty_input::is_enabled() {
        crate::linux_tty_input::read()
    } else {
        event::read().map(augment_event_with_linux_tty_modifiers)
    }
}

/// Polls for an available terminal or Linux TTY mouse event up to `timeout`.
///
/// Outside a Linux virtual console (or when no TTY mouse backend is active),
/// this delegates directly to [`crossterm::event::poll`] with zero overhead.
pub fn poll_event(timeout: Duration) -> io::Result<bool> {
    if !is_active() {
        return poll_backend_event(timeout);
    }
    if has_pending_tty_event() {
        return Ok(true);
    }
    if timeout.is_zero() {
        return poll_backend_event(Duration::ZERO);
    }

    let deadline = Instant::now() + timeout;
    const SLICE: Duration = Duration::from_millis(15);
    loop {
        if has_pending_tty_event() {
            return Ok(true);
        }
        let now = Instant::now();
        if now >= deadline {
            return Ok(false);
        }
        let step = (deadline - now).min(SLICE);
        if poll_backend_event(step)? {
            return Ok(true);
        }
    }
}

/// Reads the next terminal or Linux TTY mouse event, blocking until one arrives.
///
/// Outside a Linux virtual console (or when no TTY mouse backend is active),
/// this delegates directly to [`crossterm::event::read`]. On a bare Linux
/// virtual console, keyboard events are decoded via [`crate::linux_tty_input`]
/// with the live kernel shift-state bitmask (`TIOCLINUX` `GETSHIFTSTATE`) so
/// `Shift+Arrow`, `Ctrl+Arrow`, `Shift+Home/End`, and `Shift+F1`..`Shift+F10`
/// arrive accurately without `crossterm`'s CSI tilde collisions.
pub fn read_event() -> io::Result<Event> {
    if !is_active() {
        return read_backend_event();
    }
    loop {
        if let Some(ev) = pop_tty_event() {
            return Ok(ev);
        }
        if poll_backend_event(Duration::from_millis(15))? {
            return read_backend_event();
        }
    }
}

/// Pure helper that applies Linux console `TIOCL_GETSHIFTSTATE` modifier bits
/// (Shift = bit 0, Ctrl = bit 2, Alt = bit 3) onto navigation and function keys
/// whose modifiers are stripped by the Linux virtual console driver.
pub fn augment_linux_tty_key_modifiers(event: Event, shift_state: u8) -> Event {
    match event {
        Event::Key(mut k) => {
            let is_nav_or_fn = matches!(
                k.code,
                crossterm::event::KeyCode::Left
                    | crossterm::event::KeyCode::Right
                    | crossterm::event::KeyCode::Up
                    | crossterm::event::KeyCode::Down
                    | crossterm::event::KeyCode::Home
                    | crossterm::event::KeyCode::End
                    | crossterm::event::KeyCode::PageUp
                    | crossterm::event::KeyCode::PageDown
                    | crossterm::event::KeyCode::Insert
                    | crossterm::event::KeyCode::Delete
                    | crossterm::event::KeyCode::Tab
                    | crossterm::event::KeyCode::BackTab
                    | crossterm::event::KeyCode::F(_)
            );
            if is_nav_or_fn {
                if (shift_state & GPM_MOD_SHIFT) != 0 {
                    k.modifiers |= KeyModifiers::SHIFT;
                }
                if (shift_state & GPM_MOD_CTRL) != 0 {
                    k.modifiers |= KeyModifiers::CONTROL;
                }
                if (shift_state & GPM_MOD_ALT) != 0 {
                    k.modifiers |= KeyModifiers::ALT;
                }
            }
            Event::Key(k)
        }
        other => other,
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn is_true_linux_console() -> bool {
    platform::is_true_linux_console()
}

#[cfg(target_os = "linux")]
pub(crate) fn query_console_shift_state_raw() -> Option<u8> {
    platform::query_console_shift_state()
}

#[cfg(target_os = "linux")]
fn augment_event_with_linux_tty_modifiers(event: Event) -> Event {
    let needs_query = matches!(
        &event,
        Event::Key(k)
            if matches!(
                k.code,
                crossterm::event::KeyCode::Left
                    | crossterm::event::KeyCode::Right
                    | crossterm::event::KeyCode::Up
                    | crossterm::event::KeyCode::Down
                    | crossterm::event::KeyCode::Home
                    | crossterm::event::KeyCode::End
                    | crossterm::event::KeyCode::PageUp
                    | crossterm::event::KeyCode::PageDown
                    | crossterm::event::KeyCode::Insert
                    | crossterm::event::KeyCode::Delete
                    | crossterm::event::KeyCode::Tab
                    | crossterm::event::KeyCode::BackTab
                    | crossterm::event::KeyCode::F(_)
            )
    );
    if !needs_query {
        return event;
    }
    if let Some(shift_state) = platform::query_console_shift_state() {
        return augment_linux_tty_key_modifiers(event, shift_state);
    }
    event
}

#[cfg(not(target_os = "linux"))]
fn augment_event_with_linux_tty_modifiers(event: Event) -> Event {
    event
}

// ============================================================================
// Pure protocol decoders (compiled & unit-tested on all platforms)
// ============================================================================

/// GPM button bitmask constants (from Linux `gpm.h`).
pub const GPM_B_RIGHT: u8 = 1 << 0;
pub const GPM_B_MIDDLE: u8 = 1 << 1;
pub const GPM_B_LEFT: u8 = 1 << 2;
pub const GPM_B_DOWN: u8 = 1 << 4;
pub const GPM_B_UP: u8 = 1 << 5;

/// GPM event type bitmask constants (from Linux `gpm.h`).
pub const GPM_MOVE: i32 = 1;
pub const GPM_DRAG: i32 = 2;
pub const GPM_DOWN: i32 = 4;
pub const GPM_UP: i32 = 8;

/// GPM modifier bitmask constants (from Linux `gpm.h` / `linux/keyboard.h`).
pub const GPM_MOD_SHIFT: u8 = 1 << 0;
pub const GPM_MOD_CTRL: u8 = 1 << 2;
pub const GPM_MOD_ALT: u8 = 1 << 3;

/// Wire-format `Gpm_Connect` handshake struct sent to `/dev/gpmctl` (16 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpmConnect {
    pub event_mask: u16,
    pub default_mask: u16,
    pub min_mod: u16,
    pub max_mod: u16,
    pub pid: i32,
    pub vc: i32,
}

impl GpmConnect {
    /// Serializes this handshake into native-endian bytes for `/dev/gpmctl`.
    pub fn to_ne_bytes(self) -> [u8; 16] {
        let mut out = [0u8; 16];
        out[0..2].copy_from_slice(&self.event_mask.to_ne_bytes());
        out[2..4].copy_from_slice(&self.default_mask.to_ne_bytes());
        out[4..6].copy_from_slice(&self.min_mod.to_ne_bytes());
        out[6..8].copy_from_slice(&self.max_mod.to_ne_bytes());
        out[8..12].copy_from_slice(&self.pid.to_ne_bytes());
        out[12..16].copy_from_slice(&self.vc.to_ne_bytes());
        out
    }
}

/// Wire-format `Gpm_Event` packet received from `/dev/gpmctl` (28 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpmEvent {
    pub buttons: u8,
    pub modifiers: u8,
    pub vc: u16,
    pub dx: i16,
    pub dy: i16,
    pub x: i16,
    pub y: i16,
    pub etype: i32,
    pub clicks: i32,
    pub margin: i32,
    pub wdx: i16,
    pub wdy: i16,
}

impl GpmEvent {
    /// Deserializes a 28-byte native-endian packet from `/dev/gpmctl`.
    pub fn from_ne_bytes(bytes: &[u8; 28]) -> Self {
        Self {
            buttons: bytes[0],
            modifiers: bytes[1],
            vc: u16::from_ne_bytes([bytes[2], bytes[3]]),
            dx: i16::from_ne_bytes([bytes[4], bytes[5]]),
            dy: i16::from_ne_bytes([bytes[6], bytes[7]]),
            x: i16::from_ne_bytes([bytes[8], bytes[9]]),
            y: i16::from_ne_bytes([bytes[10], bytes[11]]),
            etype: i32::from_ne_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]),
            clicks: i32::from_ne_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]),
            margin: i32::from_ne_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]),
            wdx: i16::from_ne_bytes([bytes[24], bytes[25]]),
            wdy: i16::from_ne_bytes([bytes[26], bytes[27]]),
        }
    }
}

fn gpm_modifiers(mods: u8) -> KeyModifiers {
    let mut km = KeyModifiers::NONE;
    if (mods & GPM_MOD_SHIFT) != 0 {
        km |= KeyModifiers::SHIFT;
    }
    if (mods & GPM_MOD_CTRL) != 0 {
        km |= KeyModifiers::CONTROL;
    }
    if (mods & GPM_MOD_ALT) != 0 {
        km |= KeyModifiers::ALT;
    }
    km
}

fn gpm_primary_button(buttons: u8) -> MouseButton {
    if (buttons & GPM_B_LEFT) != 0 {
        MouseButton::Left
    } else if (buttons & GPM_B_RIGHT) != 0 {
        MouseButton::Right
    } else if (buttons & GPM_B_MIDDLE) != 0 {
        MouseButton::Middle
    } else {
        MouseButton::Left
    }
}

/// Converts a decoded [`GpmEvent`] into a [`crossterm::event::MouseEvent`],
/// clamping 1-based GPM coordinates into the 0-based `[0..cols, 0..rows]` grid.
pub fn decode_gpm_event(ev: &GpmEvent, cols: u16, rows: u16) -> Option<MouseEvent> {
    let max_col = cols.saturating_sub(1);
    let max_row = rows.saturating_sub(1);
    let column = ev.x.saturating_sub(1).clamp(0, max_col as i16) as u16;
    let row = ev.y.saturating_sub(1).clamp(0, max_row as i16) as u16;
    let modifiers = gpm_modifiers(ev.modifiers);

    if ev.wdy > 0 || (ev.buttons & GPM_B_UP) != 0 {
        return Some(MouseEvent {
            kind: MouseEventKind::ScrollUp,
            column,
            row,
            modifiers,
        });
    }
    if ev.wdy < 0 || (ev.buttons & GPM_B_DOWN) != 0 {
        return Some(MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column,
            row,
            modifiers,
        });
    }

    let kind = if (ev.etype & GPM_DOWN) != 0 {
        MouseEventKind::Down(gpm_primary_button(ev.buttons))
    } else if (ev.etype & GPM_UP) != 0 {
        MouseEventKind::Up(gpm_primary_button(ev.buttons))
    } else if (ev.etype & GPM_DRAG) != 0 {
        MouseEventKind::Drag(gpm_primary_button(ev.buttons))
    } else if (ev.etype & GPM_MOVE) != 0 {
        MouseEventKind::Moved
    } else {
        return None;
    };

    Some(MouseEvent {
        kind,
        column,
        row,
        modifiers,
    })
}

/// Stateful decoder for standard 3-byte PS/2 and 4-byte ImPS/2 packets read
/// from `/dev/input/mice`.
#[derive(Debug, Clone)]
pub struct Ps2MouseDecoder {
    /// Fractional column coordinate in `[0.0, cols - 1]`.
    pub pos_x: f32,
    /// Fractional row coordinate in `[0.0, rows - 1]`.
    pub pos_y: f32,
    /// Previous button bitmask (`bit 0 = Left`, `bit 1 = Right`, `bit 2 = Middle`).
    pub prev_buttons: u8,
}

impl Ps2MouseDecoder {
    /// Creates a new decoder centered in a `(cols, rows)` terminal grid.
    pub fn new(cols: u16, rows: u16) -> Self {
        Self {
            pos_x: (cols / 2) as f32,
            pos_y: (rows / 2) as f32,
            prev_buttons: 0,
        }
    }

    /// Returns the current integer `(col, row)` cell clamped to `(cols, rows)`.
    pub fn current_cell(&self, cols: u16, rows: u16) -> (u16, u16) {
        let max_x = cols.saturating_sub(1);
        let max_y = rows.saturating_sub(1);
        (
            (self.pos_x.round() as i32).clamp(0, max_x as i32) as u16,
            (self.pos_y.round() as i32).clamp(0, max_y as i32) as u16,
        )
    }

    /// Returns the normalized `[0.0..=1.0]` position for pixel-smooth `/dev/fb0` rendering.
    pub fn current_normalized(&self, cols: u16, rows: u16) -> (f32, f32) {
        let max_x = cols.saturating_sub(1).max(1) as f32;
        let max_y = rows.saturating_sub(1).max(1) as f32;
        (
            (self.pos_x / max_x).clamp(0.0, 1.0),
            (self.pos_y / max_y).clamp(0.0, 1.0),
        )
    }

    /// Decodes a single 3-byte PS/2 or 4-byte ImPS/2 packet into zero or more
    /// [`MouseEvent`]s using the given `speed` multiplier.
    pub fn decode_packet_with_speed(
        &mut self,
        pkt: &[u8],
        cols: u16,
        rows: u16,
        speed: f32,
    ) -> Vec<MouseEvent> {
        let mut out = Vec::new();
        if pkt.len() < 3 || (pkt[0] & 0x08) == 0 {
            return out;
        }

        let speed = speed.clamp(0.25, 3.0);
        let flags = pkt[0];
        let buttons = flags & 0x07;
        let dx = pkt[1] as i8 as f32;
        // PS/2 Y axis is positive-up; terminal rows are positive-down.
        let dy = -(pkt[2] as i8 as f32);
        let dz = if pkt.len() >= 4 { pkt[3] as i8 } else { 0 };

        let max_x = cols.saturating_sub(1) as f32;
        let max_y = rows.saturating_sub(1) as f32;
        let prev_pos = (self.pos_x, self.pos_y);

        // Scale movement to cell dimensions (~8x16 px per cell).
        self.pos_x = (self.pos_x + (dx * speed) / 8.0).clamp(0.0, max_x);
        self.pos_y = (self.pos_y + (dy * speed) / 16.0).clamp(0.0, max_y);
        let (col, row) = self.current_cell(cols, rows);

        let changed = buttons ^ self.prev_buttons;
        for (bit, btn) in [
            (0x01u8, MouseButton::Left),
            (0x02u8, MouseButton::Right),
            (0x04u8, MouseButton::Middle),
        ] {
            if (changed & bit) != 0 {
                let kind = if (buttons & bit) != 0 {
                    MouseEventKind::Down(btn)
                } else {
                    MouseEventKind::Up(btn)
                };
                out.push(MouseEvent {
                    kind,
                    column: col,
                    row,
                    modifiers: KeyModifiers::NONE,
                });
            }
        }
        self.prev_buttons = buttons;

        if dz < 0 {
            out.push(MouseEvent {
                kind: MouseEventKind::ScrollUp,
                column: col,
                row,
                modifiers: KeyModifiers::NONE,
            });
        } else if dz > 0 {
            out.push(MouseEvent {
                kind: MouseEventKind::ScrollDown,
                column: col,
                row,
                modifiers: KeyModifiers::NONE,
            });
        }

        let moved =
            (self.pos_x - prev_pos.0).abs() > 0.01 || (self.pos_y - prev_pos.1).abs() > 0.01;
        if moved && out.is_empty() {
            let kind = if (buttons & 0x01) != 0 {
                MouseEventKind::Drag(MouseButton::Left)
            } else if (buttons & 0x02) != 0 {
                MouseEventKind::Drag(MouseButton::Right)
            } else if (buttons & 0x04) != 0 {
                MouseEventKind::Drag(MouseButton::Middle)
            } else {
                MouseEventKind::Moved
            };
            out.push(MouseEvent {
                kind,
                column: col,
                row,
                modifiers: KeyModifiers::NONE,
            });
        }

        out
    }

    /// Decodes a packet at default speed `1.0`.
    pub fn decode_packet(&mut self, pkt: &[u8], cols: u16, rows: u16) -> Vec<MouseEvent> {
        self.decode_packet_with_speed(pkt, cols, rows, 1.0)
    }
}

// Linux `evdev` event type & code constants (from `linux/input-event-codes.h`).
pub const EV_SYN: u16 = 0x00;
pub const EV_KEY: u16 = 0x01;
pub const EV_REL: u16 = 0x02;
pub const EV_ABS: u16 = 0x03;

pub const SYN_REPORT: u16 = 0x00;

pub const BTN_LEFT: u16 = 0x110;
pub const BTN_RIGHT: u16 = 0x111;
pub const BTN_MIDDLE: u16 = 0x112;
pub const BTN_TOOL_FINGER: u16 = 0x145;
pub const BTN_TOUCH: u16 = 0x14a;
pub const BTN_TOOL_DOUBLETAP: u16 = 0x14d;
pub const BTN_TOOL_TRIPLETAP: u16 = 0x14e;

pub const REL_X: u16 = 0x00;
pub const REL_Y: u16 = 0x01;
pub const REL_WHEEL: u16 = 0x08;

pub const ABS_X: u16 = 0x00;
pub const ABS_Y: u16 = 0x01;
pub const ABS_MT_SLOT: u16 = 0x2f;
pub const ABS_MT_POSITION_X: u16 = 0x35;
pub const ABS_MT_POSITION_Y: u16 = 0x36;
pub const ABS_MT_TRACKING_ID: u16 = 0x39;

/// Hardware axis range reported by a Linux `evdev` touchpad via `EVIOCGABS`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TouchpadAxisRange {
    pub x_min: i32,
    pub x_max: i32,
    pub y_min: i32,
    pub y_max: i32,
}

impl TouchpadAxisRange {
    pub fn width(self) -> f32 {
        (self.x_max - self.x_min).max(1) as f32
    }

    pub fn height(self) -> f32 {
        (self.y_max - self.y_min).max(1) as f32
    }
}

/// Pure-Rust stateful decoder for Linux `evdev` touchpads and mice.
///
/// Handles:
/// - Smooth normalized pointer coordinates `[0.0..=1.0]` (so `/dev/fb0` moves
///   pixel-by-pixel instead of snapping a full text row at a time).
/// - Calibrated 1-finger touchpad gliding with configurable speed.
/// - 2-finger vertical touchpad scrolling (`ScrollUp` / `ScrollDown`) with
///   optional natural scrolling.
/// - Single-finger tap-to-click (`< 220ms`, minimal drift).
/// - Physical mouse/touchpad buttons and relative USB mouse movement + wheel.
#[derive(Debug, Clone)]
pub struct EvdevPointerDecoder {
    /// Normalized pointer position in `[0.0..=1.0]`.
    pub norm_x: f32,
    pub norm_y: f32,
    /// Currently pressed buttons (`bit 0 = Left`, `bit 1 = Right`, `bit 2 = Middle`).
    pub buttons: u8,
    /// Touchpad hardware range (for normalizing touchpad deltas across devices).
    pub pad_range: TouchpadAxisRange,
    /// Active multi-touch slot index.
    mt_slot: usize,
    /// Per-slot active flag (up to 4 slots).
    mt_active: [bool; 4],
    /// Tool flags reported by kernel (`BTN_TOOL_FINGER`, `DOUBLETAP`, `TRIPLETAP`).
    tool_finger: bool,
    tool_double: bool,
    tool_triple: bool,
    btn_touch: bool,
    /// Last primary finger position on the touchpad (`None` until finger touches).
    last_abs_x: Option<i32>,
    last_abs_y: Option<i32>,
    pending_abs_x: Option<i32>,
    pending_abs_y: Option<i32>,
    /// Accumulated 2-finger vertical scroll delta (in normalized touchpad units).
    scroll_acc_y: f32,
    /// Tap-to-click tracking.
    tap_start: Option<Instant>,
    tap_moved: f32,
    tap_was_multitouch: bool,
    /// Pending relative mouse deltas accumulated until `SYN_REPORT`.
    rel_dx: i32,
    rel_dy: i32,
    rel_wheel: i32,
}

impl EvdevPointerDecoder {
    /// Creates a new decoder centered at `(0.5, 0.5)`.
    pub fn new(pad_range: TouchpadAxisRange) -> Self {
        Self {
            norm_x: 0.5,
            norm_y: 0.5,
            buttons: 0,
            pad_range,
            mt_slot: 0,
            mt_active: [false; 4],
            tool_finger: false,
            tool_double: false,
            tool_triple: false,
            btn_touch: false,
            last_abs_x: None,
            last_abs_y: None,
            pending_abs_x: None,
            pending_abs_y: None,
            scroll_acc_y: 0.0,
            tap_start: None,
            tap_moved: 0.0,
            tap_was_multitouch: false,
            rel_dx: 0,
            rel_dy: 0,
            rel_wheel: 0,
        }
    }

    /// Maps the current normalized pointer position to a `(col, row)` cell.
    pub fn current_cell(&self, cols: u16, rows: u16) -> (u16, u16) {
        let max_c = cols.saturating_sub(1);
        let max_r = rows.saturating_sub(1);
        let col = ((self.norm_x * (cols as f32)).floor() as i32).clamp(0, max_c as i32) as u16;
        let row = ((self.norm_y * (rows as f32)).floor() as i32).clamp(0, max_r as i32) as u16;
        (col, row)
    }

    fn effective_finger_count(&self) -> u8 {
        if self.tool_triple {
            return 3;
        }
        if self.tool_double {
            return 2;
        }
        let mt_count = self.mt_active.iter().filter(|&&a| a).count() as u8;
        if mt_count >= 2 {
            return mt_count;
        }
        if self.tool_finger || self.btn_touch || mt_count == 1 {
            1
        } else {
            0
        }
    }

    /// Feeds one `evdev` `(type_, code, value)` event and returns any resulting
    /// [`MouseEvent`]s when a button changes or `SYN_REPORT` completes a frame.
    #[allow(clippy::too_many_arguments)]
    pub fn feed_event(
        &mut self,
        type_: u16,
        code: u16,
        value: i32,
        now: Instant,
        cols: u16,
        rows: u16,
        cfg: TtyMouseConfig,
    ) -> Vec<MouseEvent> {
        let mut out = Vec::new();
        let speed = cfg.speed.clamp(0.25, 3.0);

        match type_ {
            EV_KEY => match code {
                BTN_LEFT | BTN_RIGHT | BTN_MIDDLE => {
                    let (bit, btn) = match code {
                        BTN_LEFT => (0x01u8, MouseButton::Left),
                        BTN_RIGHT => (0x02u8, MouseButton::Right),
                        _ => (0x04u8, MouseButton::Middle),
                    };
                    let pressed = value != 0;
                    let was_pressed = (self.buttons & bit) != 0;
                    if pressed != was_pressed {
                        if pressed {
                            self.buttons |= bit;
                        } else {
                            self.buttons &= !bit;
                        }
                        let (column, row) = self.current_cell(cols, rows);
                        out.push(MouseEvent {
                            kind: if pressed {
                                MouseEventKind::Down(btn)
                            } else {
                                MouseEventKind::Up(btn)
                            },
                            column,
                            row,
                            modifiers: KeyModifiers::NONE,
                        });
                    }
                }
                BTN_TOUCH => {
                    let down = value != 0;
                    if down && !self.btn_touch {
                        self.tap_start = Some(now);
                        self.tap_moved = 0.0;
                        self.tap_was_multitouch = false;
                        self.last_abs_x = None;
                        self.last_abs_y = None;
                        self.scroll_acc_y = 0.0;
                    } else if !down && self.btn_touch {
                        if let Some(t0) = self.tap_start.take() {
                            if !self.tap_was_multitouch
                                && self.buttons == 0
                                && now.saturating_duration_since(t0) <= Duration::from_millis(220)
                                && self.tap_moved < 0.03
                            {
                                let (column, row) = self.current_cell(cols, rows);
                                out.push(MouseEvent {
                                    kind: MouseEventKind::Down(MouseButton::Left),
                                    column,
                                    row,
                                    modifiers: KeyModifiers::NONE,
                                });
                                out.push(MouseEvent {
                                    kind: MouseEventKind::Up(MouseButton::Left),
                                    column,
                                    row,
                                    modifiers: KeyModifiers::NONE,
                                });
                            }
                        }
                        self.last_abs_x = None;
                        self.last_abs_y = None;
                        self.pending_abs_x = None;
                        self.pending_abs_y = None;
                        self.scroll_acc_y = 0.0;
                    }
                    self.btn_touch = down;
                }
                BTN_TOOL_FINGER => {
                    self.tool_finger = value != 0;
                    if !self.tool_finger && !self.tool_double && !self.btn_touch {
                        self.last_abs_x = None;
                        self.last_abs_y = None;
                    }
                }
                BTN_TOOL_DOUBLETAP => {
                    let prev = self.tool_double;
                    self.tool_double = value != 0;
                    if self.tool_double {
                        self.tap_was_multitouch = true;
                    }
                    if prev != self.tool_double {
                        // Reset anchor when switching between 1-finger and 2-finger modes
                        // so the pointer never jumps on finger lift/placement.
                        self.last_abs_x = None;
                        self.last_abs_y = None;
                        self.scroll_acc_y = 0.0;
                    }
                }
                BTN_TOOL_TRIPLETAP => {
                    self.tool_triple = value != 0;
                    if self.tool_triple {
                        self.tap_was_multitouch = true;
                    }
                }
                _ => {}
            },
            EV_ABS => match code {
                ABS_MT_SLOT => {
                    self.mt_slot = (value.max(0) as usize).min(self.mt_active.len() - 1);
                }
                ABS_MT_TRACKING_ID => {
                    let active = value >= 0;
                    let prev_count = self.mt_active.iter().filter(|&&a| a).count();
                    self.mt_active[self.mt_slot] = active;
                    let new_count = self.mt_active.iter().filter(|&&a| a).count();
                    if new_count >= 2 {
                        self.tap_was_multitouch = true;
                    }
                    if prev_count != new_count {
                        self.last_abs_x = None;
                        self.last_abs_y = None;
                        self.scroll_acc_y = 0.0;
                    }
                }
                ABS_MT_POSITION_X if self.mt_slot == 0 => {
                    self.pending_abs_x = Some(value);
                }
                ABS_MT_POSITION_Y if self.mt_slot == 0 => {
                    self.pending_abs_y = Some(value);
                }
                ABS_X if self.pending_abs_x.is_none() => {
                    self.pending_abs_x = Some(value);
                }
                ABS_Y if self.pending_abs_y.is_none() => {
                    self.pending_abs_y = Some(value);
                }
                _ => {}
            },
            EV_REL => match code {
                REL_X => self.rel_dx += value,
                REL_Y => self.rel_dy += value,
                REL_WHEEL => self.rel_wheel += value,
                _ => {}
            },
            EV_SYN if code == SYN_REPORT => {
                // 1. Handle relative USB mouse deltas.
                if self.rel_dx != 0 || self.rel_dy != 0 {
                    // ~1000 counts across screen width at speed=1.0
                    let dx_norm = (self.rel_dx as f32 * speed) / 1000.0;
                    let dy_norm = (self.rel_dy as f32 * speed) / 700.0;
                    self.rel_dx = 0;
                    self.rel_dy = 0;
                    self.norm_x = (self.norm_x + dx_norm).clamp(0.0, 1.0);
                    self.norm_y = (self.norm_y + dy_norm).clamp(0.0, 1.0);
                    let (column, row) = self.current_cell(cols, rows);
                    out.push(MouseEvent {
                        kind: self.move_or_drag_kind(),
                        column,
                        row,
                        modifiers: KeyModifiers::NONE,
                    });
                }
                if self.rel_wheel != 0 {
                    let wheel = self.rel_wheel;
                    self.rel_wheel = 0;
                    let (column, row) = self.current_cell(cols, rows);
                    let steps = wheel.abs().min(8);
                    let kind = if wheel > 0 {
                        MouseEventKind::ScrollUp
                    } else {
                        MouseEventKind::ScrollDown
                    };
                    for _ in 0..steps {
                        out.push(MouseEvent {
                            kind,
                            column,
                            row,
                            modifiers: KeyModifiers::NONE,
                        });
                    }
                }

                // 2. Handle touchpad absolute coordinates (1-finger glide vs 2-finger scroll).
                let fingers = self.effective_finger_count();
                if fingers > 0 && (self.pending_abs_x.is_some() || self.pending_abs_y.is_some()) {
                    let cur_x = self.pending_abs_x.or(self.last_abs_x);
                    let cur_y = self.pending_abs_y.or(self.last_abs_y);
                    self.pending_abs_x = None;
                    self.pending_abs_y = None;

                    if let (Some(cx), Some(cy)) = (cur_x, cur_y) {
                        if let (Some(lx), Some(ly)) = (self.last_abs_x, self.last_abs_y) {
                            let dx_norm = (cx - lx) as f32 / self.pad_range.width();
                            let dy_norm = (cy - ly) as f32 / self.pad_range.height();
                            self.tap_moved += dx_norm.abs() + dy_norm.abs();

                            if fingers == 2 {
                                // 2-finger vertical scroll!
                                self.scroll_acc_y += dy_norm;
                                let threshold = (0.045 / speed.clamp(0.5, 2.0)).max(0.015);
                                let (column, row) = self.current_cell(cols, rows);
                                while self.scroll_acc_y >= threshold {
                                    self.scroll_acc_y -= threshold;
                                    let kind = if cfg.natural_scroll {
                                        MouseEventKind::ScrollUp
                                    } else {
                                        MouseEventKind::ScrollDown
                                    };
                                    out.push(MouseEvent {
                                        kind,
                                        column,
                                        row,
                                        modifiers: KeyModifiers::NONE,
                                    });
                                }
                                while self.scroll_acc_y <= -threshold {
                                    self.scroll_acc_y += threshold;
                                    let kind = if cfg.natural_scroll {
                                        MouseEventKind::ScrollDown
                                    } else {
                                        MouseEventKind::ScrollUp
                                    };
                                    out.push(MouseEvent {
                                        kind,
                                        column,
                                        row,
                                        modifiers: KeyModifiers::NONE,
                                    });
                                }
                            } else if fingers == 1 && (dx_norm != 0.0 || dy_norm != 0.0) {
                                // 1-finger smooth pointer glide (gentle vertical gain for
                                // precise row targeting on netbook touchpads).
                                let gain_x = 1.15 * speed;
                                let gain_y = 0.85 * speed;
                                self.norm_x = (self.norm_x + dx_norm * gain_x).clamp(0.0, 1.0);
                                self.norm_y = (self.norm_y + dy_norm * gain_y).clamp(0.0, 1.0);
                                let (column, row) = self.current_cell(cols, rows);
                                out.push(MouseEvent {
                                    kind: self.move_or_drag_kind(),
                                    column,
                                    row,
                                    modifiers: KeyModifiers::NONE,
                                });
                            }
                        }
                        self.last_abs_x = Some(cx);
                        self.last_abs_y = Some(cy);
                    }
                }
            }
            _ => {}
        }

        out
    }

    fn move_or_drag_kind(&self) -> MouseEventKind {
        if (self.buttons & 0x01) != 0 {
            MouseEventKind::Drag(MouseButton::Left)
        } else if (self.buttons & 0x02) != 0 {
            MouseEventKind::Drag(MouseButton::Right)
        } else if (self.buttons & 0x04) != 0 {
            MouseEventKind::Drag(MouseButton::Middle)
        } else {
            MouseEventKind::Moved
        }
    }
}

/// Parses a virtual console number (e.g. `1` from `/dev/tty1`) from a device path.
pub fn parse_tty_vc_number(path: &str) -> Option<i32> {
    let suffix = path.strip_prefix("/dev/tty")?;
    if suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let vc: i32 = suffix.parse().ok()?;
    if vc > 0 {
        Some(vc)
    } else {
        None
    }
}

// ============================================================================
// Linux runtime manager (background thread for evdev / GPM / /dev/input/mice)
// ============================================================================

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use std::fs::{File, OpenOptions};
    use std::io::{Read, Write};
    use std::os::unix::fs::OpenOptionsExt;
    use std::os::unix::io::AsRawFd;
    use std::os::unix::net::UnixStream;
    use std::sync::Arc;

    struct ActiveReader {
        stop: Arc<AtomicBool>,
        handle: Option<JoinHandle<()>>,
    }

    impl ActiveReader {
        fn stop_and_join(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
            ACTIVE_BACKEND.store(TtyMouseBackend::None as u8, Ordering::Relaxed);
            clear_cursor_cell();
            drain_queued_events();
        }
    }

    struct ManagerState {
        ref_count: usize,
        paused: bool,
        reader: Option<ActiveReader>,
    }

    static MANAGER: OnceLock<Mutex<ManagerState>> = OnceLock::new();

    fn manager() -> &'static Mutex<ManagerState> {
        MANAGER.get_or_init(|| {
            Mutex::new(ManagerState {
                ref_count: 0,
                paused: false,
                reader: None,
            })
        })
    }

    /// Detects the active Linux virtual console number (1..=63) for stdin.
    fn detect_current_vc() -> Option<i32> {
        if let Ok(link) = std::fs::read_link("/proc/self/fd/0") {
            if let Some(vc) = parse_tty_vc_number(&link.to_string_lossy()) {
                return Some(vc);
            }
        }
        #[repr(C)]
        struct VtStat {
            v_active: u16,
            v_signal: u16,
            v_state: u16,
        }
        const VT_GETSTATE: libc::c_ulong = 0x5603;
        let mut st = VtStat {
            v_active: 0,
            v_signal: 0,
            v_state: 0,
        };
        let rc = unsafe { libc::ioctl(libc::STDIN_FILENO, VT_GETSTATE as _, &mut st) };
        if rc == 0 && st.v_active > 0 {
            Some(st.v_active as i32)
        } else {
            None
        }
    }

    /// Checks if `my_vc` is currently the foreground Linux virtual console.
    fn is_vc_foreground(my_vc: Option<i32>) -> bool {
        let Some(target) = my_vc else {
            return true;
        };
        #[repr(C)]
        struct VtStat {
            v_active: u16,
            v_signal: u16,
            v_state: u16,
        }
        const VT_GETSTATE: libc::c_ulong = 0x5603;
        let mut st = VtStat {
            v_active: 0,
            v_signal: 0,
            v_state: 0,
        };
        let rc = unsafe { libc::ioctl(libc::STDIN_FILENO, VT_GETSTATE as _, &mut st) };
        if rc == 0 && st.v_active > 0 {
            st.v_active as i32 == target
        } else {
            true
        }
    }

    /// Polls a raw file descriptor for readability with a short timeout.
    fn wait_fd_readable(fd: i32, timeout_ms: i32) -> bool {
        let mut pfd = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let rc = unsafe { libc::poll(&mut pfd, 1, timeout_ms) };
        rc > 0 && (pfd.revents & libc::POLLIN) != 0
    }

    // ---- Linux evdev ioctl helpers ----

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct RawInputEvent {
        tv_sec: libc::time_t,
        tv_usec: libc::suseconds_t,
        type_: u16,
        code: u16,
        value: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct InputAbsInfo {
        value: i32,
        minimum: i32,
        maximum: i32,
        fuzz: i32,
        flat: i32,
        resolution: i32,
    }

    const fn ior(ty: u32, nr: u32, size: u32) -> libc::c_ulong {
        ((2u32 << 30) | (size << 16) | (ty << 8) | nr) as libc::c_ulong
    }

    fn test_bit(bits: &[u8], bit: u16) -> bool {
        let idx = (bit as usize) / 8;
        let mask = 1u8 << ((bit as usize) % 8);
        bits.get(idx).is_some_and(|b| (b & mask) != 0)
    }

    struct EvdevDevice {
        file: File,
        pad_range: Option<TouchpadAxisRange>,
    }

    fn query_evdev_device(path: &str) -> Option<EvdevDevice> {
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(path)
            .ok()?;
        let fd = file.as_raw_fd();

        // EVIOCGBIT(0, 4) -> supported event types
        let mut ev_bits = [0u8; 4];
        if unsafe { libc::ioctl(fd, ior(b'E' as u32, 0x20, 4) as _, ev_bits.as_mut_ptr()) } < 0 {
            return None;
        }

        let has_key = test_bit(&ev_bits, EV_KEY);
        let has_rel = test_bit(&ev_bits, EV_REL);
        let has_abs = test_bit(&ev_bits, EV_ABS);
        if !has_key {
            return None;
        }

        // EVIOCGBIT(EV_KEY, 96) -> covers up to code 767 (BTN_LEFT=0x110, BTN_TOUCH=0x14a)
        let mut key_bits = [0u8; 96];
        if unsafe {
            libc::ioctl(
                fd,
                ior(b'E' as u32, 0x20 + EV_KEY as u32, 96) as _,
                key_bits.as_mut_ptr(),
            )
        } < 0
        {
            return None;
        }

        // Check if touchpad (EV_ABS + BTN_TOUCH or BTN_TOOL_FINGER)
        if has_abs && (test_bit(&key_bits, BTN_TOUCH) || test_bit(&key_bits, BTN_TOOL_FINGER)) {
            let mut abs_bits = [0u8; 8];
            if unsafe {
                libc::ioctl(
                    fd,
                    ior(b'E' as u32, 0x20 + EV_ABS as u32, 8) as _,
                    abs_bits.as_mut_ptr(),
                )
            } >= 0
            {
                let (x_code, y_code) = if test_bit(&abs_bits, ABS_MT_POSITION_X)
                    && test_bit(&abs_bits, ABS_MT_POSITION_Y)
                {
                    (ABS_MT_POSITION_X, ABS_MT_POSITION_Y)
                } else if test_bit(&abs_bits, ABS_X) && test_bit(&abs_bits, ABS_Y) {
                    (ABS_X, ABS_Y)
                } else {
                    (u16::MAX, u16::MAX)
                };

                if x_code != u16::MAX {
                    let mut x_info = InputAbsInfo::default();
                    let mut y_info = InputAbsInfo::default();
                    let abs_sz = std::mem::size_of::<InputAbsInfo>() as u32;
                    let ok_x = unsafe {
                        libc::ioctl(
                            fd,
                            ior(b'E' as u32, 0x40 + x_code as u32, abs_sz) as _,
                            &mut x_info,
                        )
                    } >= 0;
                    let ok_y = unsafe {
                        libc::ioctl(
                            fd,
                            ior(b'E' as u32, 0x40 + y_code as u32, abs_sz) as _,
                            &mut y_info,
                        )
                    } >= 0;
                    let range = if ok_x && ok_y && x_info.maximum > x_info.minimum {
                        TouchpadAxisRange {
                            x_min: x_info.minimum,
                            x_max: x_info.maximum,
                            y_min: y_info.minimum,
                            y_max: y_info.maximum,
                        }
                    } else {
                        TouchpadAxisRange {
                            x_min: 0,
                            x_max: 2000,
                            y_min: 0,
                            y_max: 1200,
                        }
                    };
                    return Some(EvdevDevice {
                        file,
                        pad_range: Some(range),
                    });
                }
            }
        }

        // Check if relative mouse (EV_REL + REL_X + REL_Y + BTN_LEFT)
        if has_rel && test_bit(&key_bits, BTN_LEFT) {
            let mut rel_bits = [0u8; 4];
            if unsafe {
                libc::ioctl(
                    fd,
                    ior(b'E' as u32, 0x20 + EV_REL as u32, 4) as _,
                    rel_bits.as_mut_ptr(),
                )
            } >= 0
                && test_bit(&rel_bits, REL_X)
                && test_bit(&rel_bits, REL_Y)
            {
                return Some(EvdevDevice {
                    file,
                    pad_range: None,
                });
            }
        }

        None
    }

    /// Opens a silent non-blocking connection to `/dev/gpmctl` with
    /// `default_mask = 0` so a running `gpm` daemon suppresses its own text
    /// block cursor on `vc` while our `evdev` or `/dev/input/mice` backend
    /// owns the screen. Dropping the returned [`UnixStream`] automatically
    /// restores GPM's cursor for the user's shell.
    fn try_suppress_gpm_cursor(vc: Option<i32>) -> Option<UnixStream> {
        let vc_num = vc?;
        let mut stream = UnixStream::connect("/dev/gpmctl").ok()?;
        let _ = stream.set_write_timeout(Some(Duration::from_millis(100)));
        let connect = GpmConnect {
            event_mask: (GPM_MOVE | GPM_DRAG | GPM_DOWN | GPM_UP) as u16,
            default_mask: 0,
            min_mod: 0,
            max_mod: u16::MAX,
            pid: std::process::id() as i32,
            vc: vc_num,
        };
        stream.write_all(&connect.to_ne_bytes()).ok()?;
        let _ = stream.set_nonblocking(true);
        Some(stream)
    }

    /// Attempts to discover Linux `evdev` touchpads and mice under
    /// `/dev/input/event*` and spawn a unified reader thread.
    fn try_start_evdev(my_vc: Option<i32>, stop: Arc<AtomicBool>) -> Option<ActiveReader> {
        let mut devices = Vec::new();
        for idx in 0..32 {
            let path = format!("/dev/input/event{}", idx);
            if let Some(dev) = query_evdev_device(&path) {
                devices.push(dev);
            }
        }
        if devices.is_empty() {
            return None;
        }

        // Suppress GPM's text-block cursor on this VT if gpm is also running.
        let mut gpm_suppress = try_suppress_gpm_cursor(my_vc);

        let default_range = devices
            .iter()
            .find_map(|d| d.pad_range)
            .unwrap_or(TouchpadAxisRange {
                x_min: 0,
                x_max: 2000,
                y_min: 0,
                y_max: 1200,
            });
        let (init_cols, init_rows) = crossterm::terminal::size().unwrap_or((80, 24));
        let mut decoder = EvdevPointerDecoder::new(default_range);
        let (c0, r0) = decoder.current_cell(init_cols, init_rows);
        set_cursor_normalized(c0, r0, decoder.norm_x, decoder.norm_y);

        ACTIVE_BACKEND.store(TtyMouseBackend::Evdev as u8, Ordering::Relaxed);
        let stop_clone = stop.clone();
        let handle = std::thread::Builder::new()
            .name("bashmenu-evdev-mouse".to_string())
            .spawn(move || {
                let ev_size = std::mem::size_of::<RawInputEvent>();
                let mut raw_buf = [0u8; 256];
                let mut pollfds: Vec<libc::pollfd> = devices
                    .iter()
                    .map(|d| libc::pollfd {
                        fd: d.file.as_raw_fd(),
                        events: libc::POLLIN,
                        revents: 0,
                    })
                    .collect();

                while !stop_clone.load(Ordering::Relaxed) {
                    if let Some(ref mut gpm_sock) = gpm_suppress {
                        let mut discard = [0u8; 256];
                        while gpm_sock.read(&mut discard).is_ok_and(|n| n > 0) {}
                    }
                    for p in &mut pollfds {
                        p.revents = 0;
                    }
                    let rc = unsafe {
                        libc::poll(pollfds.as_mut_ptr(), pollfds.len() as libc::nfds_t, 50)
                    };
                    if rc <= 0 {
                        continue;
                    }
                    let fg = is_vc_foreground(my_vc);
                    let cfg = current_config();
                    let (cols, rows) = crossterm::terminal::size().unwrap_or((80, 24));
                    let now = Instant::now();

                    for (idx, pfd) in pollfds.iter().enumerate() {
                        if (pfd.revents & libc::POLLIN) == 0 {
                            continue;
                        }
                        if let Some(range) = devices[idx].pad_range {
                            decoder.pad_range = range;
                        }
                        loop {
                            match devices[idx].file.read(&mut raw_buf) {
                                Ok(n) if n >= ev_size => {
                                    if !fg {
                                        continue;
                                    }
                                    let count = n / ev_size;
                                    for i in 0..count {
                                        let offset = i * ev_size;
                                        let raw: RawInputEvent = unsafe {
                                            std::ptr::read_unaligned(raw_buf.as_ptr().add(offset)
                                                as *const RawInputEvent)
                                        };
                                        for ev in decoder.feed_event(
                                            raw.type_, raw.code, raw.value, now, cols, rows, cfg,
                                        ) {
                                            push_mouse_event_normalized(
                                                ev,
                                                decoder.norm_x,
                                                decoder.norm_y,
                                            );
                                        }
                                    }
                                }
                                Ok(_) => break,
                                Err(e)
                                    if e.kind() == io::ErrorKind::WouldBlock
                                        || e.kind() == io::ErrorKind::Interrupted =>
                                {
                                    break;
                                }
                                Err(_) => break,
                            }
                        }
                    }
                }
                ACTIVE_BACKEND.store(TtyMouseBackend::None as u8, Ordering::Relaxed);
                clear_cursor_cell();
            })
            .ok()?;

        Some(ActiveReader {
            stop,
            handle: Some(handle),
        })
    }

    /// Attempts to connect to the GPM daemon at `/dev/gpmctl` and spawn its
    /// background reader thread.
    fn try_start_gpm(vc: i32, stop: Arc<AtomicBool>) -> Option<ActiveReader> {
        let mut stream = UnixStream::connect("/dev/gpmctl").ok()?;
        let _ = stream.set_read_timeout(Some(Duration::from_millis(50)));
        let _ = stream.set_write_timeout(Some(Duration::from_millis(100)));

        let default_mask = if FRAMEBUFFER_ACTIVE.load(Ordering::Relaxed) {
            0
        } else {
            GPM_MOVE as u16
        };
        let connect = GpmConnect {
            event_mask: (GPM_MOVE | GPM_DRAG | GPM_DOWN | GPM_UP) as u16,
            default_mask,
            min_mod: 0,
            max_mod: u16::MAX,
            pid: std::process::id() as i32,
            vc,
        };
        stream.write_all(&connect.to_ne_bytes()).ok()?;

        ACTIVE_BACKEND.store(TtyMouseBackend::Gpm as u8, Ordering::Relaxed);
        let stop_clone = stop.clone();
        let handle = std::thread::Builder::new()
            .name("bashmenu-gpm-mouse".to_string())
            .spawn(move || {
                let fd = stream.as_raw_fd();
                let mut buf = [0u8; 28];
                let mut filled = 0usize;
                while !stop_clone.load(Ordering::Relaxed) {
                    if !wait_fd_readable(fd, 50) {
                        continue;
                    }
                    match stream.read(&mut buf[filled..]) {
                        Ok(0) => break,
                        Ok(n) => {
                            filled += n;
                            if filled == 28 {
                                filled = 0;
                                let gpm_ev = GpmEvent::from_ne_bytes(&buf);
                                let (cols, rows) = crossterm::terminal::size().unwrap_or((80, 24));
                                if let Some(mouse_ev) = decode_gpm_event(&gpm_ev, cols, rows) {
                                    push_mouse_event(mouse_ev);
                                }
                            }
                        }
                        Err(e)
                            if e.kind() == io::ErrorKind::WouldBlock
                                || e.kind() == io::ErrorKind::TimedOut
                                || e.kind() == io::ErrorKind::Interrupted =>
                        {
                            continue;
                        }
                        Err(_) => break,
                    }
                }
                ACTIVE_BACKEND.store(TtyMouseBackend::None as u8, Ordering::Relaxed);
                clear_cursor_cell();
            })
            .ok()?;

        Some(ActiveReader {
            stop,
            handle: Some(handle),
        })
    }

    /// Attempts to open `/dev/input/mice` and spawn a raw PS/2 / ImPS/2 reader
    /// thread.
    fn try_start_raw_mice(my_vc: Option<i32>, stop: Arc<AtomicBool>) -> Option<ActiveReader> {
        let (mut file, packet_len) = match OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/input/mice")
        {
            Ok(mut f) => {
                let mut pkt_len = 3usize;
                if f.write_all(&[0xF3, 200, 0xF3, 100, 0xF3, 80, 0xF2]).is_ok() {
                    let fd = f.as_raw_fd();
                    let mut resp = [0u8; 8];
                    let mut got = 0usize;
                    let deadline = Instant::now() + Duration::from_millis(60);
                    while Instant::now() < deadline && got < resp.len() {
                        if !wait_fd_readable(fd, 15) {
                            break;
                        }
                        match f.read(&mut resp[got..]) {
                            Ok(0) => break,
                            Ok(n) => {
                                got += n;
                                if resp[..got].contains(&0x03) || resp[..got].contains(&0x04) {
                                    pkt_len = 4;
                                    break;
                                }
                            }
                            Err(_) => break,
                        }
                    }
                }
                (f, pkt_len)
            }
            Err(_) => {
                let f = OpenOptions::new().read(true).open("/dev/input/mice").ok()?;
                (f, 3usize)
            }
        };

        let (init_cols, init_rows) = crossterm::terminal::size().unwrap_or((80, 24));
        let mut decoder = Ps2MouseDecoder::new(init_cols, init_rows);
        let (c0, r0) = decoder.current_cell(init_cols, init_rows);
        let (nx0, ny0) = decoder.current_normalized(init_cols, init_rows);
        set_cursor_normalized(c0, r0, nx0, ny0);

        ACTIVE_BACKEND.store(TtyMouseBackend::RawMice as u8, Ordering::Relaxed);
        let stop_clone = stop.clone();
        let handle = std::thread::Builder::new()
            .name("bashmenu-raw-mice".to_string())
            .spawn(move || {
                let fd = file.as_raw_fd();
                let mut buf = [0u8; 4];
                let mut filled = 0usize;
                while !stop_clone.load(Ordering::Relaxed) {
                    if !wait_fd_readable(fd, 50) {
                        continue;
                    }
                    match file.read(&mut buf[filled..packet_len]) {
                        Ok(0) => break,
                        Ok(n) => {
                            filled += n;
                            while filled > 0 && (buf[0] & 0x08) == 0 {
                                buf.copy_within(1..filled, 0);
                                filled -= 1;
                            }
                            if filled == packet_len {
                                filled = 0;
                                if !is_vc_foreground(my_vc) {
                                    continue;
                                }
                                let (cols, rows) = crossterm::terminal::size().unwrap_or((80, 24));
                                let speed = current_config().speed;
                                for ev in decoder.decode_packet_with_speed(
                                    &buf[..packet_len],
                                    cols,
                                    rows,
                                    speed,
                                ) {
                                    let (nx, ny) = decoder.current_normalized(cols, rows);
                                    push_mouse_event_normalized(ev, nx, ny);
                                }
                            }
                        }
                        Err(e)
                            if e.kind() == io::ErrorKind::WouldBlock
                                || e.kind() == io::ErrorKind::Interrupted =>
                        {
                            continue;
                        }
                        Err(_) => break,
                    }
                }
                ACTIVE_BACKEND.store(TtyMouseBackend::None as u8, Ordering::Relaxed);
                clear_cursor_cell();
            })
            .ok()?;

        Some(ActiveReader {
            stop,
            handle: Some(handle),
        })
    }

    pub(crate) fn is_true_linux_console() -> bool {
        let term = std::env::var("TERM").ok();
        let xdg = std::env::var("XDG_SESSION_TYPE").ok();
        let display = std::env::var("DISPLAY").ok();
        let wayland = std::env::var("WAYLAND_DISPLAY").ok();
        // Evaluate with fb_disable=false so BASHMENU_FB_DISABLE=1 does not kill TTY mouse.
        let (_, is_console) = crate::framebuffer::evaluate_console_env(
            term.as_deref(),
            xdg.as_deref(),
            display.as_deref(),
            wayland.as_deref(),
            false,
            false,
        );
        is_console
    }

    /// Queries the live Linux virtual console modifier bitmask via
    /// `TIOCLINUX` subcode 6 (`TIOCL_GETSHIFTSTATE`).
    pub(super) fn query_console_shift_state() -> Option<u8> {
        if !is_true_linux_console() {
            return None;
        }
        // TIOCL_GETSHIFTSTATE = 6
        let mut subcode: u8 = 6;
        let rc = unsafe {
            libc::ioctl(
                libc::STDIN_FILENO,
                libc::TIOCLINUX as _,
                &mut subcode as *mut u8,
            )
        };
        if rc == 0 {
            Some(subcode)
        } else {
            None
        }
    }

    fn should_enable_tty_mouse() -> bool {
        if !CFG_ENABLED.load(Ordering::Relaxed) {
            return false;
        }
        if std::env::var("BASHMENU_TTY_MOUSE_DISABLE").as_deref() == Ok("1") {
            return false;
        }
        if !is_true_linux_console() {
            return false;
        }
        unsafe { libc::isatty(libc::STDIN_FILENO) == 1 }
    }

    fn start_reader_locked(state: &mut ManagerState) {
        if state.reader.is_some() || state.paused || state.ref_count == 0 {
            return;
        }
        if !should_enable_tty_mouse() {
            return;
        }
        let vc = detect_current_vc();
        let stop = Arc::new(AtomicBool::new(false));
        if CFG_TOUCHPAD_ENABLED.load(Ordering::Relaxed) {
            if let Some(reader) = try_start_evdev(vc, stop.clone()) {
                state.reader = Some(reader);
                return;
            }
        }
        if let Some(vc_num) = vc {
            if let Some(reader) = try_start_gpm(vc_num, stop.clone()) {
                state.reader = Some(reader);
                return;
            }
        }
        if let Some(reader) = try_start_raw_mice(vc, stop) {
            state.reader = Some(reader);
        }
    }

    pub fn acquire() {
        if let Ok(mut state) = manager().lock() {
            state.ref_count += 1;
            start_reader_locked(&mut state);
        }
    }

    pub fn release() {
        if let Ok(mut state) = manager().lock() {
            state.ref_count = state.ref_count.saturating_sub(1);
            if state.ref_count == 0 {
                if let Some(mut reader) = state.reader.take() {
                    reader.stop_and_join();
                }
            }
        }
    }

    pub fn pause() {
        if let Ok(mut state) = manager().lock() {
            state.paused = true;
            if let Some(mut reader) = state.reader.take() {
                reader.stop_and_join();
            }
        }
    }

    pub fn resume() {
        if let Ok(mut state) = manager().lock() {
            state.paused = false;
            start_reader_locked(&mut state);
        }
    }

    pub fn restart_if_running() {
        if let Ok(mut state) = manager().lock() {
            if let Some(mut reader) = state.reader.take() {
                reader.stop_and_join();
            }
            start_reader_locked(&mut state);
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod platform {
    pub fn acquire() {}
    pub fn release() {}
    pub fn pause() {}
    pub fn resume() {}
    pub fn restart_if_running() {}
}

/// Acquires a reference to the Linux TTY mouse reader (starting `evdev`, GPM,
/// or `/dev/input/mice` if running on a Linux virtual console).
pub fn acquire() {
    platform::acquire();
}

/// Releases a reference to the Linux TTY mouse reader, stopping the background
/// thread when the last holder drops.
pub fn release() {
    platform::release();
}

/// Temporarily pauses the Linux TTY mouse reader while an external subprocess
/// or child TUI owns the console.
pub fn pause() {
    platform::pause();
}

/// Resumes the Linux TTY mouse reader after a suspended subprocess exits.
pub fn resume() {
    platform::resume();
}

/// RAII guard that acquires Linux TTY mouse support on creation and releases it
/// on drop. Used by tools that manage their own terminal guard (e.g. `bmpager`).
pub struct TtyMouseGuard;

impl TtyMouseGuard {
    /// Starts TTY mouse support (if running on a Linux virtual console).
    pub fn start() -> Self {
        acquire();
        Self
    }
}

impl Drop for TtyMouseGuard {
    fn drop(&mut self) {
        release();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_gpm_connect_and_event_wire_sizes() {
        assert_eq!(std::mem::size_of::<GpmConnect>(), 16);
        assert_eq!(std::mem::size_of::<GpmEvent>(), 28);
    }

    #[test]
    fn test_decode_gpm_event_clicks_scroll_and_clamping() {
        let ev = GpmEvent {
            buttons: GPM_B_LEFT,
            modifiers: GPM_MOD_CTRL | GPM_MOD_SHIFT,
            vc: 1,
            dx: 0,
            dy: 0,
            x: 10,
            y: 5,
            etype: GPM_DOWN,
            clicks: 1,
            margin: 0,
            wdx: 0,
            wdy: 0,
        };
        let decoded = decode_gpm_event(&ev, 80, 24).expect("left down");
        assert_eq!(decoded.kind, MouseEventKind::Down(MouseButton::Left));
        assert_eq!(decoded.column, 9);
        assert_eq!(decoded.row, 4);
        assert_eq!(
            decoded.modifiers,
            KeyModifiers::CONTROL | KeyModifiers::SHIFT
        );

        let scroll_up = GpmEvent {
            wdy: 1,
            etype: GPM_MOVE,
            buttons: 0,
            ..ev
        };
        assert_eq!(
            decode_gpm_event(&scroll_up, 80, 24).map(|e| e.kind),
            Some(MouseEventKind::ScrollUp)
        );

        let scroll_down = GpmEvent {
            wdy: -1,
            x: 500,
            y: 500,
            etype: GPM_MOVE,
            buttons: 0,
            ..ev
        };
        let clamped = decode_gpm_event(&scroll_down, 80, 24).expect("scroll down");
        assert_eq!(clamped.kind, MouseEventKind::ScrollDown);
        assert_eq!(clamped.column, 79);
        assert_eq!(clamped.row, 23);
    }

    #[test]
    fn test_ps2_mouse_decoder_movement_clicks_drag_and_wheel() {
        let mut dec = Ps2MouseDecoder::new(80, 24);
        assert_eq!(dec.current_cell(80, 24), (40, 12));

        let move_ev = dec.decode_packet(&[0x08, 16, (-16i8) as u8, 0], 80, 24);
        assert_eq!(move_ev.len(), 1);
        assert_eq!(move_ev[0].kind, MouseEventKind::Moved);
        assert_eq!((move_ev[0].column, move_ev[0].row), (42, 13));

        let down_ev = dec.decode_packet(&[0x08 | 0x01, 0, 0, 0], 80, 24);
        assert_eq!(down_ev.len(), 1);
        assert_eq!(down_ev[0].kind, MouseEventKind::Down(MouseButton::Left));

        let drag_ev = dec.decode_packet(&[0x08 | 0x01, 8, 0, 0], 80, 24);
        assert_eq!(drag_ev.len(), 1);
        assert_eq!(drag_ev[0].kind, MouseEventKind::Drag(MouseButton::Left));
        assert_eq!(drag_ev[0].column, 43);

        let up_ev = dec.decode_packet(&[0x08, 0, 0, 0], 80, 24);
        assert_eq!(up_ev.len(), 1);
        assert_eq!(up_ev[0].kind, MouseEventKind::Up(MouseButton::Left));

        let up_wheel = dec.decode_packet(&[0x08, 0, 0, (-1i8) as u8], 80, 24);
        assert_eq!(up_wheel[0].kind, MouseEventKind::ScrollUp);
        let down_wheel = dec.decode_packet(&[0x08, 0, 0, 1], 80, 24);
        assert_eq!(down_wheel[0].kind, MouseEventKind::ScrollDown);

        assert!(dec.decode_packet(&[0x00, 10, 10, 0], 80, 24).is_empty());
    }

    #[test]
    fn test_evdev_touchpad_one_finger_glide_and_two_finger_scroll() {
        let range = TouchpadAxisRange {
            x_min: 0,
            x_max: 1000,
            y_min: 0,
            y_max: 1000,
        };
        let mut dec = EvdevPointerDecoder::new(range);
        let cfg = TtyMouseConfig::default();
        let t0 = Instant::now();

        // 1-finger touch down at (500, 500) -> anchor only, no jump
        dec.feed_event(EV_KEY, BTN_TOUCH, 1, t0, 80, 24, cfg);
        dec.feed_event(EV_KEY, BTN_TOOL_FINGER, 1, t0, 80, 24, cfg);
        dec.feed_event(EV_ABS, ABS_MT_POSITION_X, 500, t0, 80, 24, cfg);
        dec.feed_event(EV_ABS, ABS_MT_POSITION_Y, 500, t0, 80, 24, cfg);
        assert!(dec
            .feed_event(EV_SYN, SYN_REPORT, 0, t0, 80, 24, cfg)
            .is_empty());

        // Glide right (+100) and down (+100) -> smooth normalized movement
        let start_y = dec.norm_y;
        dec.feed_event(EV_ABS, ABS_MT_POSITION_X, 600, t0, 80, 24, cfg);
        dec.feed_event(EV_ABS, ABS_MT_POSITION_Y, 600, t0, 80, 24, cfg);
        let moved = dec.feed_event(EV_SYN, SYN_REPORT, 0, t0, 80, 24, cfg);
        assert_eq!(moved.len(), 1);
        assert_eq!(moved[0].kind, MouseEventKind::Moved);
        assert!(dec.norm_y > start_y && dec.norm_y < start_y + 0.15);

        // Switch to 2-finger scroll down (+100 in Y) -> emits ScrollDown without moving pointer
        let locked_y = dec.norm_y;
        dec.feed_event(EV_KEY, BTN_TOOL_DOUBLETAP, 1, t0, 80, 24, cfg);
        dec.feed_event(EV_ABS, ABS_MT_POSITION_X, 600, t0, 80, 24, cfg);
        dec.feed_event(EV_ABS, ABS_MT_POSITION_Y, 600, t0, 80, 24, cfg);
        assert!(dec
            .feed_event(EV_SYN, SYN_REPORT, 0, t0, 80, 24, cfg)
            .is_empty());

        dec.feed_event(EV_ABS, ABS_MT_POSITION_Y, 700, t0, 80, 24, cfg);
        let scrolled = dec.feed_event(EV_SYN, SYN_REPORT, 0, t0, 80, 24, cfg);
        assert!(!scrolled.is_empty());
        assert!(scrolled
            .iter()
            .all(|e| e.kind == MouseEventKind::ScrollDown));
        assert_eq!(dec.norm_y, locked_y);

        // Natural scroll inverts direction
        let nat_cfg = TtyMouseConfig {
            natural_scroll: true,
            ..cfg
        };
        dec.feed_event(EV_ABS, ABS_MT_POSITION_Y, 800, t0, 80, 24, nat_cfg);
        let nat_scrolled = dec.feed_event(EV_SYN, SYN_REPORT, 0, t0, 80, 24, nat_cfg);
        assert!(!nat_scrolled.is_empty());
        assert!(nat_scrolled
            .iter()
            .all(|e| e.kind == MouseEventKind::ScrollUp));
    }

    #[test]
    fn test_evdev_touchpad_tap_to_click() {
        let range = TouchpadAxisRange {
            x_min: 0,
            x_max: 1000,
            y_min: 0,
            y_max: 1000,
        };
        let mut dec = EvdevPointerDecoder::new(range);
        let cfg = TtyMouseConfig::default();
        let t0 = Instant::now();

        dec.feed_event(EV_KEY, BTN_TOUCH, 1, t0, 80, 24, cfg);
        dec.feed_event(EV_KEY, BTN_TOOL_FINGER, 1, t0, 80, 24, cfg);
        let t1 = t0 + Duration::from_millis(80);
        let tap = dec.feed_event(EV_KEY, BTN_TOUCH, 0, t1, 80, 24, cfg);
        assert_eq!(tap.len(), 2);
        assert_eq!(tap[0].kind, MouseEventKind::Down(MouseButton::Left));
        assert_eq!(tap[1].kind, MouseEventKind::Up(MouseButton::Left));
    }

    #[test]
    fn test_parse_tty_vc_number() {
        assert_eq!(parse_tty_vc_number("/dev/tty1"), Some(1));
        assert_eq!(parse_tty_vc_number("/dev/tty12"), Some(12));
        assert_eq!(parse_tty_vc_number("/dev/tty0"), None);
        assert_eq!(parse_tty_vc_number("/dev/pts/0"), None);
        assert_eq!(parse_tty_vc_number("/dev/ttyS0"), None);
    }

    #[test]
    fn test_augment_linux_tty_key_modifiers() {
        use crossterm::event::{KeyCode, KeyEvent};

        let ev = Event::Key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
        let augmented = augment_linux_tty_key_modifiers(ev, GPM_MOD_SHIFT);
        match augmented {
            Event::Key(k) => {
                assert_eq!(k.code, KeyCode::Up);
                assert!(k.modifiers.contains(KeyModifiers::SHIFT));
                assert!(!k.modifiers.contains(KeyModifiers::CONTROL));
            }
            other => panic!("expected key event, got {other:?}"),
        }

        let ev_ctrl = Event::Key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
        let augmented_ctrl = augment_linux_tty_key_modifiers(ev_ctrl, GPM_MOD_CTRL);
        match augmented_ctrl {
            Event::Key(k) => {
                assert_eq!(k.code, KeyCode::Right);
                assert!(k.modifiers.contains(KeyModifiers::CONTROL));
            }
            other => panic!("expected key event, got {other:?}"),
        }

        // Plain character keys must not be altered
        let ev_char = Event::Key(KeyEvent::new(KeyCode::Char('A'), KeyModifiers::NONE));
        let untouched = augment_linux_tty_key_modifiers(ev_char, GPM_MOD_SHIFT);
        match untouched {
            Event::Key(k) => {
                assert_eq!(k.code, KeyCode::Char('A'));
                assert_eq!(k.modifiers, KeyModifiers::NONE);
            }
            other => panic!("expected key event, got {other:?}"),
        }
    }
}

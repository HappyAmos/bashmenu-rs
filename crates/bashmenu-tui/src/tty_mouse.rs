//! Hybrid Linux virtual-console (true TTY) mouse support.
//!
//! Graphical terminal emulators (`gnome-terminal`, `alacritty`, etc.) translate
//! mouse input into ANSI escape sequences that `crossterm::event` reads from
//! `stdin`. Bare Linux virtual consoles (`/dev/tty1`–`/dev/tty6`) do not emit
//! those sequences.
//!
//! When running on a real Linux console (`is_linux_console()`), this module
//! automatically attaches to:
//! 1. **GPM** (`/dev/gpmctl`) if the `gpm` daemon is running, or
//! 2. **Raw `/dev/input/mice`** (ImPS/2 4-byte wheel protocol with 3-byte PS/2
//!    fallback) if the user has read permission (e.g., `input` group).
//!
//! Incoming events are converted into standard [`crossterm::event::Event::Mouse`]
//! values and multiplexed transparently with keyboard events via [`poll_event`]
//! and [`read_event`]. Outside a Linux console (desktop terminals, SSH, macOS,
//! Windows), [`poll_event`] and [`read_event`] delegate straight to `crossterm`
//! with zero overhead.

use crossterm::event::{self, Event, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use std::collections::VecDeque;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
use std::thread::JoinHandle;

/// Sentinel value in [`CURSOR_PACKED`] meaning no software cursor should be drawn.
const CURSOR_HIDDEN: u32 = u32::MAX;

/// Active TTY mouse backend mode.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TtyMouseBackend {
    /// Inactive (desktop terminal, non-Linux OS, or no mouse source available).
    None = 0,
    /// Connected to the Linux `gpm` daemon over `/dev/gpmctl`.
    Gpm = 1,
    /// Reading raw packets from `/dev/input/mice`.
    RawMice = 2,
}

impl TtyMouseBackend {
    fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Gpm,
            2 => Self::RawMice,
            _ => Self::None,
        }
    }
}

/// Active backend flag for fast lock-free checks in `poll_event`/`read_event`.
static ACTIVE_BACKEND: AtomicU8 = AtomicU8::new(TtyMouseBackend::None as u8);

/// Packed `(col << 16) | row` cursor cell position, or [`CURSOR_HIDDEN`].
static CURSOR_PACKED: AtomicU32 = AtomicU32::new(CURSOR_HIDDEN);

/// Whether the active terminal is currently rendering directly to `/dev/fb0`.
static FRAMEBUFFER_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Shared pending mouse event queue fed by the Linux background reader thread.
static EVENT_QUEUE: OnceLock<Mutex<VecDeque<Event>>> = OnceLock::new();

fn event_queue() -> &'static Mutex<VecDeque<Event>> {
    EVENT_QUEUE.get_or_init(|| Mutex::new(VecDeque::new()))
}

/// Returns the currently active TTY mouse backend.
pub fn active_backend() -> TtyMouseBackend {
    TtyMouseBackend::from_u8(ACTIVE_BACKEND.load(Ordering::Relaxed))
}

/// Returns `true` if a Linux TTY mouse backend (GPM or `/dev/input/mice`) is
/// currently active.
pub fn is_active() -> bool {
    active_backend() != TtyMouseBackend::None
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

/// Returns `true` when running on a plain text TTY (no `/dev/fb0`) with raw
/// `/dev/input/mice` (no GPM), so `TerminalGuard::draw` should invert the cell
/// under the cursor as a lightweight pointer indicator.
pub fn needs_software_cell_cursor() -> bool {
    active_backend() == TtyMouseBackend::RawMice && !FRAMEBUFFER_ACTIVE.load(Ordering::Relaxed)
}

/// Updates the shared cursor cell position.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn set_cursor_cell(col: u16, row: u16) {
    let packed = ((col as u32) << 16) | (row as u32);
    CURSOR_PACKED.store(packed, Ordering::Relaxed);
}

/// Hides the shared software cursor position.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn clear_cursor_cell() {
    CURSOR_PACKED.store(CURSOR_HIDDEN, Ordering::Relaxed);
}

/// Pushes a mouse event into the shared queue, coalescing consecutive
/// `MouseEventKind::Moved` events so rapid pointer sweeps never lag the UI.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn push_mouse_event(ev: MouseEvent) {
    set_cursor_cell(ev.column, ev.row);
    if let Ok(mut q) = event_queue().lock() {
        if matches!(ev.kind, MouseEventKind::Moved) {
            if let Some(Event::Mouse(last)) = q.back_mut() {
                if matches!(last.kind, MouseEventKind::Moved) {
                    *last = ev;
                    return;
                }
            }
        }
        // Cap queue size defensively so an unread burst cannot grow unboundedly.
        if q.len() >= 256 {
            q.pop_front();
        }
        q.push_back(Event::Mouse(ev));
    }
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

/// Polls for an available terminal or Linux TTY mouse event up to `timeout`.
///
/// Outside a Linux virtual console (or when no TTY mouse backend is active),
/// this delegates directly to [`crossterm::event::poll`] with zero overhead.
pub fn poll_event(timeout: Duration) -> io::Result<bool> {
    if !is_active() {
        return event::poll(timeout);
    }
    if has_pending_tty_event() {
        return Ok(true);
    }
    if timeout.is_zero() {
        return event::poll(Duration::ZERO);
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
        if event::poll(step)? {
            return Ok(true);
        }
    }
}

/// Reads the next terminal or Linux TTY mouse event, blocking until one arrives.
///
/// Outside a Linux virtual console (or when no TTY mouse backend is active),
/// this delegates directly to [`crossterm::event::read`].
pub fn read_event() -> io::Result<Event> {
    if !is_active() {
        return event::read();
    }
    loop {
        if let Some(ev) = pop_tty_event() {
            return Ok(ev);
        }
        if event::poll(Duration::from_millis(15))? {
            return event::read();
        }
    }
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

/// Converts a GPM modifier bitmask into [`KeyModifiers`].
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

/// Extracts the primary [`MouseButton`] from a GPM button mask.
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

    // Check scroll wheel first (modern GPM reports wdy; legacy GPM uses GPM_B_UP/DOWN).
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

    /// Decodes a single 3-byte PS/2 or 4-byte ImPS/2 packet into zero or more
    /// [`MouseEvent`]s.
    pub fn decode_packet(&mut self, pkt: &[u8], cols: u16, rows: u16) -> Vec<MouseEvent> {
        let mut out = Vec::new();
        if pkt.len() < 3 || (pkt[0] & 0x08) == 0 {
            return out;
        }

        let flags = pkt[0];
        let buttons = flags & 0x07;
        let dx = pkt[1] as i8 as f32;
        // PS/2 Y axis is positive-up; terminal rows are positive-down.
        let dy = -(pkt[2] as i8 as f32);
        let dz = if pkt.len() >= 4 { pkt[3] as i8 } else { 0 };

        let max_x = cols.saturating_sub(1) as f32;
        let max_y = rows.saturating_sub(1) as f32;
        let prev_cell = self.current_cell(cols, rows);

        // Scale movement to cell dimensions (~8x16 px per cell).
        self.pos_x = (self.pos_x + dx / 8.0).clamp(0.0, max_x);
        self.pos_y = (self.pos_y + dy / 16.0).clamp(0.0, max_y);
        let (col, row) = self.current_cell(cols, rows);

        // Button transitions (Left=0x01, Right=0x02, Middle=0x04).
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

        // Scroll wheel (ImPS/2: negative dz = wheel up, positive dz = wheel down).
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

        // Pointer movement / drag when cell changed and no button click already emitted.
        if (col, row) != prev_cell && out.is_empty() {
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
// Linux runtime manager (background thread for GPM / /dev/input/mice)
// ============================================================================

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use std::fs::OpenOptions;
    use std::io::{Read, Write};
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
        // Fallback: VT_GETSTATE ioctl on stdin.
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

    /// Attempts to connect to the GPM daemon at `/dev/gpmctl` and spawn its
    /// background reader thread.
    fn try_start_gpm(vc: i32, stop: Arc<AtomicBool>) -> Option<ActiveReader> {
        let mut stream = UnixStream::connect("/dev/gpmctl").ok()?;
        let _ = stream.set_read_timeout(Some(Duration::from_millis(50)));
        let _ = stream.set_write_timeout(Some(Duration::from_millis(100)));

        // When plain text TTY is active (no /dev/fb0), let GPM draw its native
        // text-mode cursor on move; when /dev/fb0 is active, we draw our own
        // pixel pointer so GPM doesn't fight the framebuffer.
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
                        Ok(0) => break, // GPM closed connection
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
                // Enable 4-byte ImPS/2 scroll wheel mode via the standard knock
                // sequence (set sample rate 200, 100, 80) + Get Device ID (0xF2).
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
                // Fall back to read-only 3-byte PS/2 packets if write is denied.
                let f = OpenOptions::new().read(true).open("/dev/input/mice").ok()?;
                (f, 3usize)
            }
        };

        let (init_cols, init_rows) = crossterm::terminal::size().unwrap_or((80, 24));
        let mut decoder = Ps2MouseDecoder::new(init_cols, init_rows);
        let (c0, r0) = decoder.current_cell(init_cols, init_rows);
        set_cursor_cell(c0, r0);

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
                            // Resync if byte 0 does not have the PS/2 sync bit (0x08).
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
                                for ev in decoder.decode_packet(&buf[..packet_len], cols, rows) {
                                    push_mouse_event(ev);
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

    fn should_enable_tty_mouse() -> bool {
        if std::env::var("BASHMENU_TTY_MOUSE_DISABLE").as_deref() == Ok("1") {
            return false;
        }
        if !crate::framebuffer::is_linux_console() {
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
}

#[cfg(not(target_os = "linux"))]
mod platform {
    pub fn acquire() {}
    pub fn release() {}
    pub fn pause() {}
    pub fn resume() {}
}

/// Acquires a reference to the Linux TTY mouse reader (starting GPM or
/// `/dev/input/mice` if running on a Linux virtual console).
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
        // 1-based (10, 5) -> 0-based (9, 4)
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

        // Scroll up via wdy > 0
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

        // Scroll down via wdy < 0 and out-of-bounds clamping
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

        // Move right by 16 counts (+2 cols) and down by 16 counts (PS/2 dy = -16 -> +1 row)
        let move_ev = dec.decode_packet(&[0x08, 16, (-16i8) as u8, 0], 80, 24);
        assert_eq!(move_ev.len(), 1);
        assert_eq!(move_ev[0].kind, MouseEventKind::Moved);
        assert_eq!((move_ev[0].column, move_ev[0].row), (42, 13));

        // Left press
        let down_ev = dec.decode_packet(&[0x08 | 0x01, 0, 0, 0], 80, 24);
        assert_eq!(down_ev.len(), 1);
        assert_eq!(down_ev[0].kind, MouseEventKind::Down(MouseButton::Left));

        // Drag while left held
        let drag_ev = dec.decode_packet(&[0x08 | 0x01, 8, 0, 0], 80, 24);
        assert_eq!(drag_ev.len(), 1);
        assert_eq!(drag_ev[0].kind, MouseEventKind::Drag(MouseButton::Left));
        assert_eq!(drag_ev[0].column, 43);

        // Left release
        let up_ev = dec.decode_packet(&[0x08, 0, 0, 0], 80, 24);
        assert_eq!(up_ev.len(), 1);
        assert_eq!(up_ev[0].kind, MouseEventKind::Up(MouseButton::Left));

        // Scroll up (ImPS/2 dz = -1) and scroll down (dz = +1)
        let up_wheel = dec.decode_packet(&[0x08, 0, 0, (-1i8) as u8], 80, 24);
        assert_eq!(up_wheel[0].kind, MouseEventKind::ScrollUp);
        let down_wheel = dec.decode_packet(&[0x08, 0, 0, 1], 80, 24);
        assert_eq!(down_wheel[0].kind, MouseEventKind::ScrollDown);

        // Invalid packet without sync bit (0x08) is ignored
        assert!(dec.decode_packet(&[0x00, 10, 10, 0], 80, 24).is_empty());
    }

    #[test]
    fn test_parse_tty_vc_number() {
        assert_eq!(parse_tty_vc_number("/dev/tty1"), Some(1));
        assert_eq!(parse_tty_vc_number("/dev/tty12"), Some(12));
        assert_eq!(parse_tty_vc_number("/dev/tty0"), None);
        assert_eq!(parse_tty_vc_number("/dev/pts/0"), None);
        assert_eq!(parse_tty_vc_number("/dev/ttyS0"), None);
    }
}

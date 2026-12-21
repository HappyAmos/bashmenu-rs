//! Dedicated raw keyboard reader and VT escape-sequence parser for bare Linux
//! virtual consoles (`tty1`–`tty6`, `TERM=linux`).
//!
//! ## Why this exists
//! On a bare Linux virtual console, the kernel's default keymap maps
//! `Shift+F1`..`Shift+F10` to `F11`..`F20` (`\x1b[23~`..`\x1b[34~`).
//! `crossterm 0.29`'s `parse_csi_special_key_code` has two arithmetic bugs in
//! its CSI `~` table (`28..=29 => F(v - 15)` and `31..=34 => F(v - 17)`), which
//! smash `Shift+F4` (`\x1b[26~`), `Shift+F6` (`\x1b[29~`), and `Shift+F7`
//! (`\x1b[31~`) into the exact same `KeyCode::F(14)`—and `Shift+F3` / `Shift+F5`
//! into `KeyCode::F(13)`—making those keys indistinguishable downstream.
//!
//! By reading `/dev/tty` (`STDIN_FILENO`) directly **only** on a bare Linux
//! virtual console (never on Kitty, Ghostty, xfce4-terminal, SSH, macOS, or
//! Windows), we decode the exact Linux VT sequences before `crossterm` can
//! mangle them, combine them with the kernel's live `TIOCL_GETSHIFTSTATE`
//! modifier bitmask, and normalize `Shift+F1`..`Shift+F10` into standard
//! `KeyCode::F(1)..=KeyCode::F(10)` + `KeyModifiers::SHIFT` across every tool
//! in the workspace.

use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyEventState, KeyModifiers};

/// Linux console `TIOCL_GETSHIFTSTATE` bitmask constants (matching `tty_mouse.rs`).
pub const LINUX_MOD_SHIFT: u8 = 1 << 0;
pub const LINUX_MOD_CTRL: u8 = 1 << 2;
pub const LINUX_MOD_ALT: u8 = 1 << 3;

/// Result of attempting to parse one terminal input event from a raw byte buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseOutcome {
    /// Successfully parsed an event, consuming `usize` bytes from the front.
    Complete(Event, usize),
    /// Buffer starts a valid multi-byte escape or UTF-8 sequence that needs more bytes.
    Incomplete,
    /// Unrecognized sequence of `usize` bytes that should be discarded.
    Skip(usize),
}

/// Default `Shift+F` offset on modern 12-F-key Linux console keymaps
/// (`console-setup` / `kbd` on Debian, Ubuntu, Fedora, Arch: `Shift+F1 = F13`,
/// `Shift+F6 = F18`). Legacy 10-F-key kernel `defkeymap` uses `10`
/// (`Shift+F1 = F11`, `Shift+F6 = F16`), which is auto-detected via `KDGKBENT`.
pub const DEFAULT_SHIFT_F_OFFSET: u8 = 12;

/// Normalizes a parsed key event on a bare Linux virtual console using the live
/// kernel `TIOCL_GETSHIFTSTATE` bitmask and the active console keymap's
/// `shift_f_offset` (`12` on modern 12-F-key distros, `10` on legacy 10-F-key
/// kernel defaults):
///
/// - When `shift_f_offset == 12`: `F(13)..=F(24)` normalize to `F(n - 12)` +
///   `SHIFT` (`Shift+F1`..`Shift+F12`), while `F(11)` / `F(12)` stay `F(11)` /
///   `F(12)` (inheriting any `SHIFT`/`CTRL`/`ALT` from `shift_state`).
/// - When `shift_f_offset == 10`: `F(13)..=F(20)` always normalize to
///   `F(n - 10)` + `SHIFT`, and `F(11)` / `F(12)` normalize to `F(1)` / `F(2)`
///   with `SHIFT` when `SHIFT` is held (remaining plain `F(11)` / `F(12)` when
///   unshifted).
/// - Navigation and other function keys inherit `SHIFT`, `CONTROL`, and `ALT`
///   from `shift_state`.
pub fn normalize_linux_console_key_event(
    mut k: KeyEvent,
    shift_state: u8,
    shift_f_offset: u8,
) -> KeyEvent {
    let has_shift = (shift_state & LINUX_MOD_SHIFT) != 0;
    let has_ctrl = (shift_state & LINUX_MOD_CTRL) != 0;
    let has_alt = (shift_state & LINUX_MOD_ALT) != 0;

    match k.code {
        KeyCode::F(n @ 13..=24) if shift_f_offset == 12 => {
            k.code = KeyCode::F(n - 12);
            k.modifiers |= KeyModifiers::SHIFT;
            if has_ctrl {
                k.modifiers |= KeyModifiers::CONTROL;
            }
            if has_alt {
                k.modifiers |= KeyModifiers::ALT;
            }
        }
        KeyCode::F(n @ 13..=20) if shift_f_offset == 10 => {
            k.code = KeyCode::F(n - 10);
            k.modifiers |= KeyModifiers::SHIFT;
            if has_ctrl {
                k.modifiers |= KeyModifiers::CONTROL;
            }
            if has_alt {
                k.modifiers |= KeyModifiers::ALT;
            }
        }
        KeyCode::F(n @ 11..=12) if shift_f_offset == 10 => {
            if has_shift {
                k.code = KeyCode::F(n - 10);
                k.modifiers |= KeyModifiers::SHIFT;
            }
            if has_ctrl {
                k.modifiers |= KeyModifiers::CONTROL;
            }
            if has_alt {
                k.modifiers |= KeyModifiers::ALT;
            }
        }
        KeyCode::Left
        | KeyCode::Right
        | KeyCode::Up
        | KeyCode::Down
        | KeyCode::Home
        | KeyCode::End
        | KeyCode::PageUp
        | KeyCode::PageDown
        | KeyCode::Insert
        | KeyCode::Delete
        | KeyCode::Tab
        | KeyCode::BackTab
        | KeyCode::F(_) => {
            if has_shift {
                k.modifiers |= KeyModifiers::SHIFT;
            }
            if has_ctrl {
                k.modifiers |= KeyModifiers::CONTROL;
            }
            if has_alt {
                k.modifiers |= KeyModifiers::ALT;
            }
        }
        _ => {}
    }

    k
}

/// Pure parser for raw bytes read from a bare Linux virtual console.
///
/// `shift_f_offset` is the active console keymap's Shift+F offset (`12` on
/// modern Debian/Ubuntu/Fedora/Arch keymaps, `10` on legacy kernel defaults).
/// `input_available` indicates whether more bytes may still arrive shortly for
/// an ambiguous prefix (such as a lone `0x1B` byte). When `false`, a lone
/// `0x1B` is emitted immediately as [`KeyCode::Esc`].
pub fn parse_linux_tty_bytes(
    buf: &[u8],
    shift_state: u8,
    shift_f_offset: u8,
    input_available: bool,
) -> ParseOutcome {
    if buf.is_empty() {
        return ParseOutcome::Incomplete;
    }

    match parse_raw_key(buf, input_available) {
        RawParse::Complete(k, consumed) => ParseOutcome::Complete(
            Event::Key(normalize_linux_console_key_event(
                k,
                shift_state,
                shift_f_offset,
            )),
            consumed,
        ),
        RawParse::Incomplete => ParseOutcome::Incomplete,
        RawParse::Skip(consumed) => ParseOutcome::Skip(consumed),
    }
}

enum RawParse {
    Complete(KeyEvent, usize),
    Incomplete,
    Skip(usize),
}

fn make_key(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
    KeyEvent {
        code,
        modifiers,
        kind: KeyEventKind::Press,
        state: KeyEventState::NONE,
    }
}

fn parse_raw_key(buf: &[u8], input_available: bool) -> RawParse {
    match buf[0] {
        0x1B => {
            if buf.len() == 1 {
                if input_available {
                    return RawParse::Incomplete;
                }
                return RawParse::Complete(make_key(KeyCode::Esc, KeyModifiers::NONE), 1);
            }
            match buf[1] {
                b'[' => parse_csi(buf),
                b'O' => parse_ss3(buf),
                0x1B => RawParse::Complete(make_key(KeyCode::Esc, KeyModifiers::NONE), 1),
                _ => match parse_raw_key(&buf[1..], input_available) {
                    RawParse::Complete(mut k, consumed) => {
                        k.modifiers |= KeyModifiers::ALT;
                        RawParse::Complete(k, 1 + consumed)
                    }
                    RawParse::Incomplete => RawParse::Incomplete,
                    RawParse::Skip(consumed) => RawParse::Skip(1 + consumed),
                },
            }
        }
        b'\r' => RawParse::Complete(make_key(KeyCode::Enter, KeyModifiers::NONE), 1),
        b'\t' => RawParse::Complete(make_key(KeyCode::Tab, KeyModifiers::NONE), 1),
        0x7F => RawParse::Complete(make_key(KeyCode::Backspace, KeyModifiers::NONE), 1),
        0x00 => RawParse::Complete(make_key(KeyCode::Char(' '), KeyModifiers::CONTROL), 1),
        c @ 0x01..=0x1A => {
            let ch = (c - 1 + b'a') as char;
            RawParse::Complete(make_key(KeyCode::Char(ch), KeyModifiers::CONTROL), 1)
        }
        c @ 0x1C..=0x1F => {
            let ch = (c - 0x1C + b'4') as char;
            RawParse::Complete(make_key(KeyCode::Char(ch), KeyModifiers::CONTROL), 1)
        }
        _ => parse_utf8_char(buf),
    }
}

fn parse_ss3(buf: &[u8]) -> RawParse {
    // buf starts with ESC O
    if buf.len() < 3 {
        return RawParse::Incomplete;
    }
    let code = match buf[2] {
        b'A' => KeyCode::Up,
        b'B' => KeyCode::Down,
        b'C' => KeyCode::Right,
        b'D' => KeyCode::Left,
        b'H' => KeyCode::Home,
        b'F' => KeyCode::End,
        v @ b'P'..=b'S' => KeyCode::F(1 + (v - b'P')),
        _ => return RawParse::Skip(3),
    };
    RawParse::Complete(make_key(code, KeyModifiers::NONE), 3)
}

fn parse_csi(buf: &[u8]) -> RawParse {
    // buf starts with ESC [
    if buf.len() < 3 {
        return RawParse::Incomplete;
    }

    // Linux virtual console F1–F5: ESC [ [ A .. ESC [ [ E
    if buf[2] == b'[' {
        if buf.len() < 4 {
            return RawParse::Incomplete;
        }
        return match buf[3] {
            v @ b'A'..=b'E' => {
                RawParse::Complete(make_key(KeyCode::F(1 + (v - b'A')), KeyModifiers::NONE), 4)
            }
            _ => RawParse::Skip(4),
        };
    }

    // Locate the CSI final byte (0x40..=0x7E)
    let mut final_idx = None;
    for (i, &b) in buf.iter().enumerate().skip(2) {
        if (0x40..=0x7E).contains(&b) {
            final_idx = Some(i);
            break;
        }
        // Guard against runaway invalid sequences
        if i > 16 {
            return RawParse::Skip(i);
        }
    }
    let Some(end) = final_idx else {
        return RawParse::Incomplete;
    };

    let consumed = end + 1;
    let params = &buf[2..end];
    let final_byte = buf[end];

    if params.is_empty() {
        let key = match final_byte {
            b'A' => make_key(KeyCode::Up, KeyModifiers::NONE),
            b'B' => make_key(KeyCode::Down, KeyModifiers::NONE),
            b'C' => make_key(KeyCode::Right, KeyModifiers::NONE),
            b'D' => make_key(KeyCode::Left, KeyModifiers::NONE),
            b'H' => make_key(KeyCode::Home, KeyModifiers::NONE),
            b'F' => make_key(KeyCode::End, KeyModifiers::NONE),
            b'Z' => make_key(KeyCode::BackTab, KeyModifiers::SHIFT),
            b'P' => make_key(KeyCode::F(1), KeyModifiers::NONE),
            b'Q' => make_key(KeyCode::F(2), KeyModifiers::NONE),
            b'S' => make_key(KeyCode::F(4), KeyModifiers::NONE),
            _ => return RawParse::Skip(consumed),
        };
        return RawParse::Complete(key, consumed);
    }

    let Ok(param_str) = std::str::from_utf8(params) else {
        return RawParse::Skip(consumed);
    };
    let mut parts = param_str.split(';');
    let first: u8 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(1);
    let mod_mask: u8 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(1);
    let modifiers = parse_csi_modifiers(mod_mask);

    if final_byte == b'~' {
        let code = match first {
            1 | 7 => KeyCode::Home,
            2 => KeyCode::Insert,
            3 => KeyCode::Delete,
            4 | 8 => KeyCode::End,
            5 => KeyCode::PageUp,
            6 => KeyCode::PageDown,
            v @ 11..=15 => KeyCode::F(v - 10), // F1..=F5
            v @ 17..=21 => KeyCode::F(v - 11), // F6..=F10
            v @ 23..=26 => KeyCode::F(v - 12), // F11..=F14
            v @ 28..=29 => KeyCode::F(v - 13), // F15..=F16 (exact Linux/VT220)
            v @ 31..=34 => KeyCode::F(v - 14), // F17..=F20 (exact Linux/VT220)
            _ => return RawParse::Skip(consumed),
        };
        return RawParse::Complete(make_key(code, modifiers), consumed);
    }

    let code = match final_byte {
        b'A' => KeyCode::Up,
        b'B' => KeyCode::Down,
        b'C' => KeyCode::Right,
        b'D' => KeyCode::Left,
        b'H' => KeyCode::Home,
        b'F' => KeyCode::End,
        b'P' => KeyCode::F(1),
        b'Q' => KeyCode::F(2),
        b'R' => KeyCode::F(3),
        b'S' => KeyCode::F(4),
        _ => return RawParse::Skip(consumed),
    };
    RawParse::Complete(make_key(code, modifiers), consumed)
}

fn parse_csi_modifiers(mask: u8) -> KeyModifiers {
    let bits = mask.saturating_sub(1);
    let mut mods = KeyModifiers::NONE;
    if (bits & 1) != 0 {
        mods |= KeyModifiers::SHIFT;
    }
    if (bits & 2) != 0 {
        mods |= KeyModifiers::ALT;
    }
    if (bits & 4) != 0 {
        mods |= KeyModifiers::CONTROL;
    }
    mods
}

fn parse_utf8_char(buf: &[u8]) -> RawParse {
    let first = buf[0];
    let needed = if first < 0x80 {
        1
    } else if (first & 0xE0) == 0xC0 {
        2
    } else if (first & 0xF0) == 0xE0 {
        3
    } else if (first & 0xF8) == 0xF0 {
        4
    } else {
        return RawParse::Skip(1);
    };

    if buf.len() < needed {
        return RawParse::Incomplete;
    }

    match std::str::from_utf8(&buf[..needed]) {
        Ok(s) => {
            if let Some(ch) = s.chars().next() {
                let mods = if ch.is_uppercase() {
                    KeyModifiers::SHIFT
                } else {
                    KeyModifiers::NONE
                };
                RawParse::Complete(make_key(KeyCode::Char(ch), mods), needed)
            } else {
                RawParse::Skip(needed)
            }
        }
        Err(_) => RawParse::Skip(1),
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use std::collections::VecDeque;
    use std::io;
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};

    struct ReaderState {
        buf: Vec<u8>,
        pending: VecDeque<Event>,
        last_size: Option<(u16, u16)>,
    }

    impl ReaderState {
        fn new() -> Self {
            Self {
                buf: Vec::with_capacity(64),
                pending: VecDeque::new(),
                last_size: crossterm::terminal::size().ok(),
            }
        }

        fn check_resize(&mut self) {
            if let Ok(cur) = crossterm::terminal::size() {
                if self.last_size.is_some_and(|prev| prev != cur) {
                    self.pending.push_back(Event::Resize(cur.0, cur.1));
                }
                self.last_size = Some(cur);
            }
        }
    }

    static ENABLED: OnceLock<bool> = OnceLock::new();
    static SHIFT_F_OFFSET: OnceLock<u8> = OnceLock::new();
    static STATE: OnceLock<Mutex<ReaderState>> = OnceLock::new();

    #[repr(C)]
    struct KbEntry {
        kb_table: u8,
        kb_index: u8,
        kb_value: u16,
    }

    /// Queries the live Linux console keymap via `KDGKBENT` for `Shift+F1`
    /// (keycode 59, `K_SHIFTTAB = 1`) to determine whether the active keymap
    /// uses `+12` (`F13`, modern 12-F-key distros) or `+10` (`F11`, legacy
    /// 10-F-key kernel default).
    fn detect_shift_f_offset() -> u8 {
        *SHIFT_F_OFFSET.get_or_init(|| {
            const KDGKBENT: libc::c_ulong = 0x4B46;
            const K_SHIFTTAB: u8 = 0x01;
            const KEYCODE_F1: u8 = 59;
            const KT_FN: u16 = 1;

            let mut entry = KbEntry {
                kb_table: K_SHIFTTAB,
                kb_index: KEYCODE_F1,
                kb_value: 0,
            };
            let rc = unsafe {
                libc::ioctl(
                    libc::STDIN_FILENO,
                    KDGKBENT as _,
                    &mut entry as *mut KbEntry,
                )
            };
            if rc == 0 && (entry.kb_value >> 8) == KT_FN {
                // K_F1 = (KT_FN << 8) | 0, K_F11 = | 10, K_F13 = | 12
                let offset = (entry.kb_value & 0xFF) as u8;
                if offset == 10 || offset == 12 {
                    return offset;
                }
            }
            DEFAULT_SHIFT_F_OFFSET
        })
    }

    fn state() -> &'static Mutex<ReaderState> {
        STATE.get_or_init(|| Mutex::new(ReaderState::new()))
    }

    pub(crate) fn is_enabled() -> bool {
        *ENABLED.get_or_init(|| {
            let is_tty = unsafe { libc::isatty(libc::STDIN_FILENO) == 1 };
            is_tty && crate::tty_mouse::is_true_linux_console()
        })
    }

    fn poll_stdin(timeout_ms: i32) -> io::Result<bool> {
        let mut pfd = libc::pollfd {
            fd: libc::STDIN_FILENO,
            events: libc::POLLIN,
            revents: 0,
        };
        let rc = unsafe { libc::poll(&mut pfd, 1, timeout_ms) };
        if rc < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                return Ok(false);
            }
            return Err(err);
        }
        Ok(rc > 0 && (pfd.revents & libc::POLLIN) != 0)
    }

    fn read_stdin_into(buf: &mut Vec<u8>) -> io::Result<usize> {
        let mut tmp = [0u8; 64];
        loop {
            let n = unsafe {
                libc::read(
                    libc::STDIN_FILENO,
                    tmp.as_mut_ptr() as *mut libc::c_void,
                    tmp.len(),
                )
            };
            if n < 0 {
                let err = io::Error::last_os_error();
                if err.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(err);
            }
            let count = n as usize;
            if count > 0 {
                buf.extend_from_slice(&tmp[..count]);
            }
            return Ok(count);
        }
    }

    pub(crate) fn poll(timeout: Duration) -> io::Result<bool> {
        let mut guard = state()
            .lock()
            .map_err(|_| io::Error::other("linux_tty_input mutex poisoned"))?;
        guard.check_resize();
        if !guard.pending.is_empty() || !guard.buf.is_empty() {
            return Ok(true);
        }
        let ms = timeout.as_millis().min(i32::MAX as u128) as i32;
        drop(guard);
        let ready = poll_stdin(ms)?;
        if ready {
            return Ok(true);
        }
        if let Ok(mut g) = state().lock() {
            g.check_resize();
            if !g.pending.is_empty() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(crate) fn read() -> io::Result<Event> {
        let mut guard = state()
            .lock()
            .map_err(|_| io::Error::other("linux_tty_input mutex poisoned"))?;

        loop {
            guard.check_resize();
            if let Some(ev) = guard.pending.pop_front() {
                return Ok(ev);
            }

            if guard.buf.is_empty() {
                // Wait for stdin bytes (or a resize signal interrupting poll)
                if !poll_stdin(100)? {
                    continue;
                }
                let n = read_stdin_into(&mut guard.buf)?;
                if n == 0 {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "stdin closed on Linux TTY",
                    ));
                }
            }

            // Capture live kernel shift state and keymap Shift+F offset.
            let shift_state = crate::tty_mouse::query_console_shift_state_raw().unwrap_or(0);
            let shift_f_offset = detect_shift_f_offset();

            // If we have an ambiguous escape prefix (e.g., lone 0x1B or partial CSI),
            // wait briefly (up to 25ms) for the rest of the escape sequence.
            let mut input_available = true;
            if matches!(
                parse_linux_tty_bytes(&guard.buf, shift_state, shift_f_offset, true),
                ParseOutcome::Incomplete
            ) {
                let deadline = Instant::now() + Duration::from_millis(25);
                loop {
                    let rem = deadline.saturating_duration_since(Instant::now());
                    if rem.is_zero() {
                        input_available = false;
                        break;
                    }
                    let ms = rem.as_millis().clamp(1, 25) as i32;
                    if poll_stdin(ms)? {
                        let _ = read_stdin_into(&mut guard.buf)?;
                        if !matches!(
                            parse_linux_tty_bytes(&guard.buf, shift_state, shift_f_offset, true),
                            ParseOutcome::Incomplete
                        ) {
                            break;
                        }
                    } else {
                        input_available = false;
                        break;
                    }
                }
            }

            match parse_linux_tty_bytes(&guard.buf, shift_state, shift_f_offset, input_available) {
                ParseOutcome::Complete(ev, consumed) => {
                    guard.buf.drain(..consumed);
                    return Ok(ev);
                }
                ParseOutcome::Skip(consumed) => {
                    guard.buf.drain(..consumed);
                }
                ParseOutcome::Incomplete => {
                    // Timed out on an incomplete sequence: discard lead byte so we never wedge.
                    guard.buf.drain(..1);
                }
            }
        }
    }

    pub(crate) fn drain() {
        if let Ok(mut guard) = state().lock() {
            guard.pending.clear();
            guard.buf.clear();
            while poll_stdin(0).unwrap_or(false) {
                let mut tmp = [0u8; 64];
                let n = unsafe {
                    libc::read(
                        libc::STDIN_FILENO,
                        tmp.as_mut_ptr() as *mut libc::c_void,
                        tmp.len(),
                    )
                };
                if n <= 0 {
                    break;
                }
            }
        }
    }
}

#[cfg(target_os = "linux")]
pub(crate) use platform::{drain, is_enabled, poll, read};

#[cfg(not(target_os = "linux"))]
pub(crate) fn is_enabled() -> bool {
    false
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn poll(_timeout: std::time::Duration) -> std::io::Result<bool> {
    Ok(false)
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn read() -> std::io::Result<Event> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "linux_tty_input is only supported on Linux",
    ))
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn drain() {}

#[cfg(test)]
mod tests {
    use super::*;

    fn expect_key(
        buf: &[u8],
        shift_state: u8,
        shift_f_offset: u8,
        code: KeyCode,
        modifiers: KeyModifiers,
    ) {
        match parse_linux_tty_bytes(buf, shift_state, shift_f_offset, false) {
            ParseOutcome::Complete(Event::Key(k), consumed) => {
                assert_eq!(consumed, buf.len(), "consumed mismatch for {:?}", buf);
                assert_eq!(k.code, code, "keycode mismatch for {:?}", buf);
                assert_eq!(k.modifiers, modifiers, "modifiers mismatch for {:?}", buf);
            }
            other => panic!("expected Complete key for {:?}, got {:?}", buf, other),
        }
    }

    #[test]
    fn test_linux_tty_modern_offset_12_shift_f1_through_f8() {
        // Modern Debian/Ubuntu/Fedora/Arch console-setup keymaps map
        // Shift+F1..Shift+F8 -> F13..F20 (\x1b[25~..\x1b[34~).
        let cases: &[(&[u8], u8)] = &[
            (b"\x1b[25~", 1), // Shift+F1 (F13)
            (b"\x1b[26~", 2), // Shift+F2 (F14)
            (b"\x1b[28~", 3), // Shift+F3 (F15)
            (b"\x1b[29~", 4), // Shift+F4 (F16)
            (b"\x1b[31~", 5), // Shift+F5 (F17)
            (b"\x1b[32~", 6), // Shift+F6 (F18)
            (b"\x1b[33~", 7), // Shift+F7 (F19)
            (b"\x1b[34~", 8), // Shift+F8 (F20)
        ];
        for &(seq, expected_f) in cases {
            expect_key(
                seq,
                LINUX_MOD_SHIFT,
                12,
                KeyCode::F(expected_f),
                KeyModifiers::SHIFT,
            );
            // Also works if Shift was released a millisecond early (shift_state == 0).
            expect_key(seq, 0, 12, KeyCode::F(expected_f), KeyModifiers::SHIFT);
        }
        // F11 and F12 remain F11 / F12 under offset 12
        expect_key(b"\x1b[23~", 0, 12, KeyCode::F(11), KeyModifiers::NONE);
        expect_key(b"\x1b[24~", 0, 12, KeyCode::F(12), KeyModifiers::NONE);
    }

    #[test]
    fn test_linux_tty_legacy_offset_10_shift_f1_through_f10() {
        // Legacy 10-F-key kernel defkeymap maps Shift+F1..Shift+F10 -> F11..F20
        // (\x1b[23~..\x1b[34~). Every single one must normalize cleanly to
        // F(1)..F(10) + SHIFT with zero collisions.
        let cases: &[(&[u8], u8)] = &[
            (b"\x1b[23~", 1),  // Shift+F1 (F11)
            (b"\x1b[24~", 2),  // Shift+F2 (F12)
            (b"\x1b[25~", 3),  // Shift+F3 (F13)
            (b"\x1b[26~", 4),  // Shift+F4 (F14)
            (b"\x1b[28~", 5),  // Shift+F5 (F15)
            (b"\x1b[29~", 6),  // Shift+F6 (F16)
            (b"\x1b[31~", 7),  // Shift+F7 (F17)
            (b"\x1b[32~", 8),  // Shift+F8 (F18)
            (b"\x1b[33~", 9),  // Shift+F9 (F19)
            (b"\x1b[34~", 10), // Shift+F10 (F20)
        ];
        for &(seq, expected_f) in cases {
            expect_key(
                seq,
                LINUX_MOD_SHIFT,
                10,
                KeyCode::F(expected_f),
                KeyModifiers::SHIFT,
            );
        }
        // Even if shift_state == 0, F13..F20 still normalize to Shift+F3..F10
        expect_key(b"\x1b[29~", 0, 10, KeyCode::F(6), KeyModifiers::SHIFT);
        expect_key(b"\x1b[31~", 0, 10, KeyCode::F(7), KeyModifiers::SHIFT);
    }

    #[test]
    fn test_linux_tty_unshifted_f1_through_f12() {
        // Linux console F1..F5 use \x1b[[A..\x1b[[E
        expect_key(b"\x1b[[A", 0, 12, KeyCode::F(1), KeyModifiers::NONE);
        expect_key(b"\x1b[[B", 0, 12, KeyCode::F(2), KeyModifiers::NONE);
        expect_key(b"\x1b[[C", 0, 12, KeyCode::F(3), KeyModifiers::NONE);
        expect_key(b"\x1b[[D", 0, 12, KeyCode::F(4), KeyModifiers::NONE);
        expect_key(b"\x1b[[E", 0, 12, KeyCode::F(5), KeyModifiers::NONE);
        // F6..F12 use CSI tilde codes
        expect_key(b"\x1b[17~", 0, 12, KeyCode::F(6), KeyModifiers::NONE);
        expect_key(b"\x1b[18~", 0, 12, KeyCode::F(7), KeyModifiers::NONE);
        expect_key(b"\x1b[19~", 0, 12, KeyCode::F(8), KeyModifiers::NONE);
        expect_key(b"\x1b[20~", 0, 12, KeyCode::F(9), KeyModifiers::NONE);
        expect_key(b"\x1b[21~", 0, 12, KeyCode::F(10), KeyModifiers::NONE);
        expect_key(b"\x1b[23~", 0, 12, KeyCode::F(11), KeyModifiers::NONE);
        expect_key(b"\x1b[24~", 0, 12, KeyCode::F(12), KeyModifiers::NONE);
    }

    #[test]
    fn test_linux_tty_navigation_arrows_and_modifiers() {
        expect_key(b"\x1b[D", 0, 12, KeyCode::Left, KeyModifiers::NONE);
        expect_key(
            b"\x1b[C",
            LINUX_MOD_SHIFT,
            12,
            KeyCode::Right,
            KeyModifiers::SHIFT,
        );
        expect_key(
            b"\x1b[A",
            LINUX_MOD_CTRL,
            12,
            KeyCode::Up,
            KeyModifiers::CONTROL,
        );
        expect_key(
            b"\x1b[B",
            LINUX_MOD_SHIFT | LINUX_MOD_CTRL,
            12,
            KeyCode::Down,
            KeyModifiers::SHIFT | KeyModifiers::CONTROL,
        );
        expect_key(
            b"\x1b[1~",
            LINUX_MOD_SHIFT,
            12,
            KeyCode::Home,
            KeyModifiers::SHIFT,
        );
        expect_key(
            b"\x1b[4~",
            LINUX_MOD_SHIFT,
            12,
            KeyCode::End,
            KeyModifiers::SHIFT,
        );
        expect_key(b"\x1b[5~", 0, 12, KeyCode::PageUp, KeyModifiers::NONE);
        expect_key(b"\x1b[6~", 0, 12, KeyCode::PageDown, KeyModifiers::NONE);
        expect_key(b"\x1b[2~", 0, 12, KeyCode::Insert, KeyModifiers::NONE);
        expect_key(b"\x1b[3~", 0, 12, KeyCode::Delete, KeyModifiers::NONE);
    }

    #[test]
    fn test_linux_tty_common_keys_ctrl_alt_utf8_and_esc() {
        expect_key(b"\x1b", 0, 12, KeyCode::Esc, KeyModifiers::NONE);
        assert_eq!(
            parse_linux_tty_bytes(b"\x1b", 0, 12, true),
            ParseOutcome::Incomplete
        );
        expect_key(b"\x1bs", 0, 12, KeyCode::Char('s'), KeyModifiers::ALT);
        expect_key(b"\x00", 0, 12, KeyCode::Char(' '), KeyModifiers::CONTROL);
        expect_key(b"\x07", 0, 12, KeyCode::Char('g'), KeyModifiers::CONTROL);
        expect_key(b"\r", 0, 12, KeyCode::Enter, KeyModifiers::NONE);
        expect_key(b"\t", 0, 12, KeyCode::Tab, KeyModifiers::NONE);
        expect_key(b"\x7f", 0, 12, KeyCode::Backspace, KeyModifiers::NONE);
        expect_key(b"a", 0, 12, KeyCode::Char('a'), KeyModifiers::NONE);
        expect_key(
            b"A",
            LINUX_MOD_SHIFT,
            12,
            KeyCode::Char('A'),
            KeyModifiers::SHIFT,
        );
        expect_key(
            "é".as_bytes(),
            0,
            12,
            KeyCode::Char('é'),
            KeyModifiers::NONE,
        );
    }
}

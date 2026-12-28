//! Terminal lifecycle management, raw mode setup, and subprocess suspension.

use crossterm::cursor::{Hide, Show};
use crossterm::event::{
    DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen, SetTitle,
};
use ratatui::backend::{CrosstermBackend, TestBackend};
use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier};
use ratatui::{Frame, Terminal};
use std::io::{self, BufWriter, Stdout, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use crate::framebuffer::FramebufferDevice;
use crate::modals::render_animated_modal_frame;
use crate::style::{ColorTier, ResolvedThemeStyles};
use crate::transition::{
    dim_color_for_tier, interpolate_zoom_rect, TransitionEffect, TransitionPacer, TransitionSpeed,
    BAYER_4X4,
};

/// Capacity (64 KiB) for buffered stdout writes so full TrueColor frames flush
/// inside DEC Mode 2026 synchronized output in minimal `write()` syscalls.
const STDOUT_BUF_CAPACITY: usize = 64 * 1024;

/// Returns the terminal window title to display for the active
/// [`bashmenu_core::RuntimePathMode`]:
/// - `--repo`: `REPO: <dev_dir>/defaults`
/// - `--local`: `Local: <config_dir>`
/// - `--no-config`: `UNCONFIGURED - <cwd>`
/// - Standard (normal): `User: <user_config_dir>`
pub fn runtime_window_title() -> String {
    match bashmenu_core::get_runtime_path_mode() {
        bashmenu_core::RuntimePathMode::Repo { dev_dir } => {
            format!("REPO: {}", dev_dir.join("defaults").display())
        }
        bashmenu_core::RuntimePathMode::Local { config_dir } => {
            format!("Local: {}", config_dir.display())
        }
        bashmenu_core::RuntimePathMode::NoConfig { cwd } => {
            format!("UNCONFIGURED - {}", cwd.display())
        }
        bashmenu_core::RuntimePathMode::Standard => {
            format!("User: {}", bashmenu_core::get_user_config_dir().display())
        }
    }
}

/// Saves the current terminal window title on the xterm/VTE title stack
/// (`CSI 22 ; 0 t`) and sets the window title via OSC 0/2 (`SetTitle`).
pub fn push_window_title<W: Write>(out: &mut W, title: &str) {
    let _ = out.write_all(b"\x1b[22;0t");
    let _ = execute!(out, SetTitle(title));
}

/// Sets the terminal window title via OSC 0/2 (`SetTitle`) without pushing
/// onto the title stack (used when re-applying after suspend/resume or in
/// child TUIs that share the parent's alternate screen).
pub fn set_window_title<W: Write>(out: &mut W, title: &str) {
    let _ = execute!(out, SetTitle(title));
}

/// Restores the previously saved terminal window title from the xterm/VTE
/// title stack (`CSI 23 ; 0 t`).
pub fn pop_window_title<W: Write>(out: &mut W) {
    let _ = out.write_all(b"\x1b[23;0t");
}

/// Enables modern terminal keyboard reporting (Kitty
/// `DISAMBIGUATE_ESCAPE_CODES` plus xterm `modifyOtherKeys=1` on Unix) so
/// modified chords like `Ctrl+Shift+S` and `Ctrl+Tab` are reported distinctly
/// from their unmodified counterparts.
///
/// Returns `true` if `PushKeyboardEnhancementFlags` succeeded and should later
/// be popped via [`disable_keyboard_enhancement`].
pub(crate) fn enable_keyboard_enhancement<W: Write>(writer: &mut W) -> bool {
    let kitty_pushed = execute!(
        writer,
        PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
    )
    .is_ok();
    #[cfg(unix)]
    let _ = writer.write_all(b"\x1b[>4;1m");
    kitty_pushed
}

/// Disables modern terminal keyboard reporting previously enabled by
/// [`enable_keyboard_enhancement`].
pub(crate) fn disable_keyboard_enhancement<W: Write>(writer: &mut W, kitty_pushed: bool) {
    if kitty_pushed {
        let _ = execute!(writer, PopKeyboardEnhancementFlags);
    }
    #[cfg(unix)]
    let _ = writer.write_all(b"\x1b[>4;0m");
}

/// Underlying output sink for [`TerminalOutput`].
enum TerminalSink {
    /// Standard output (default interactive TUI stream).
    Stdout(BufWriter<Stdout>),
    /// Controlling TTY (`/dev/tty`) so `stdout` stays clean for piped CLI pickers.
    Tty(BufWriter<std::fs::File>),
    /// Fallback `stderr` when `/dev/tty` cannot be opened.
    Stderr(BufWriter<io::Stderr>),
}

impl Write for TerminalSink {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Stdout(w) => w.write(buf),
            Self::Tty(w) => w.write(buf),
            Self::Stderr(w) => w.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Stdout(w) => w.flush(),
            Self::Tty(w) => w.flush(),
            Self::Stderr(w) => w.flush(),
        }
    }
}

/// Buffered terminal output wrapper that can suppress ANSI cell writes when
/// direct Linux framebuffer (`/dev/fb0`) rendering is active.
pub struct TerminalOutput {
    sink: TerminalSink,
    suppress_stdout: Arc<AtomicBool>,
}

impl TerminalOutput {
    /// Creates a new `TerminalOutput` wrapping standard output.
    pub fn new(stdout: BufWriter<Stdout>, suppress_stdout: Arc<AtomicBool>) -> Self {
        Self {
            sink: TerminalSink::Stdout(stdout),
            suppress_stdout,
        }
    }

    /// Creates a new `TerminalOutput` wrapping an explicit [`TerminalSink`].
    fn from_sink(sink: TerminalSink, suppress_stdout: Arc<AtomicBool>) -> Self {
        Self {
            sink,
            suppress_stdout,
        }
    }
}

impl Write for TerminalOutput {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.suppress_stdout.load(Ordering::Relaxed) {
            Ok(buf.len())
        } else {
            self.sink.write(buf)
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.suppress_stdout.load(Ordering::Relaxed) {
            Ok(())
        } else {
            self.sink.flush()
        }
    }
}

/// RAII guard managing terminal state (raw mode, alternate screen, mouse).
pub struct TerminalGuard {
    /// Underlying ratatui terminal instance wrapping buffered stdout
    terminal: Terminal<CrosstermBackend<TerminalOutput>>,
    /// Atomic flag suppressing stdout writes while framebuffer rendering is active
    suppress_stdout: Arc<AtomicBool>,
    /// Optional direct Linux framebuffer (`/dev/fb0`) renderer
    fb_device: Option<FramebufferDevice>,
    /// Optional Kitty Graphics Protocol (`z=-1`) full-resolution wallpaper manager
    kitty_wallpaper: Option<crate::kitty_graphics::KittyWallpaperState>,
    /// Default theme background color used by framebuffer compositor
    default_bg: Color,
    /// When true, drop keeps alternate screen buffer (used for child TUIs)
    keep_alt_on_drop: bool,
    /// Whether Kitty keyboard enhancement flags were pushed and must be popped
    keyboard_enhanced: bool,
    /// Runtime window title (`User: ...`, `Local: ...`, or `REPO: ...`) to maintain and restore on drop
    window_title: String,
    /// Snapshot of the most recently drawn ratatui buffer (since `Terminal::draw` resets `current_buffer_mut` on swap)
    last_drawn_buffer: Option<Buffer>,
}

impl TerminalGuard {
    /// Initializes terminal in raw mode, on alternate screen with mouse,
    /// automatically attaching `/dev/fb0` when running on a Linux virtual console.
    pub fn init() -> io::Result<Self> {
        let fb = if std::env::var("BASHMENU_FB_DISABLE").as_deref() != Ok("1")
            && crate::framebuffer::is_linux_console()
            && crate::framebuffer::is_framebuffer_available()
        {
            let opened = FramebufferDevice::open();
            if opened.is_some() && std::env::var("BASHMENU_COLOR_TIER").is_err() {
                std::env::set_var("BASHMENU_COLOR_TIER", "truecolor");
            }
            opened
        } else {
            None
        };
        Self::init_with_framebuffer(fb)
    }

    /// Initializes terminal in raw mode with an explicitly provided optional
    /// [`FramebufferDevice`].
    pub fn init_with_framebuffer(fb_device: Option<FramebufferDevice>) -> io::Result<Self> {
        let sink =
            TerminalSink::Stdout(BufWriter::with_capacity(STDOUT_BUF_CAPACITY, io::stdout()));
        Self::init_with_sink(sink, fb_device)
    }

    /// Initializes terminal in raw mode rendering to `/dev/tty` (falling back to `stderr`)
    /// so `stdout` remains completely clean for command substitution (`val=$(bm --date-picker)`).
    pub fn init_on_tty_with_framebuffer(fb_device: Option<FramebufferDevice>) -> io::Result<Self> {
        let sink = match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/tty")
        {
            Ok(tty) => TerminalSink::Tty(BufWriter::with_capacity(STDOUT_BUF_CAPACITY, tty)),
            Err(_) => {
                TerminalSink::Stderr(BufWriter::with_capacity(STDOUT_BUF_CAPACITY, io::stderr()))
            }
        };
        Self::init_with_sink(sink, fb_device)
    }

    fn init_with_sink(
        mut sink: TerminalSink,
        fb_device: Option<FramebufferDevice>,
    ) -> io::Result<Self> {
        let keep_alt_on_drop = std::env::var("BASHMENU_CHILD_ALT").as_deref() == Ok("1");
        let window_title = runtime_window_title();
        enable_raw_mode()?;
        if keep_alt_on_drop {
            execute!(sink, EnableBracketedPaste, EnableMouseCapture, Hide)?;
            set_window_title(&mut sink, &window_title);
        } else {
            execute!(
                sink,
                EnterAlternateScreen,
                EnableBracketedPaste,
                EnableMouseCapture,
                Hide
            )?;
            push_window_title(&mut sink, &window_title);
        }
        let keyboard_enhanced = enable_keyboard_enhancement(&mut sink);
        let _ = sink.flush();
        let suppress_stdout = Arc::new(AtomicBool::new(false));
        let backend =
            CrosstermBackend::new(TerminalOutput::from_sink(sink, suppress_stdout.clone()));
        let terminal = Terminal::new(backend)?;
        let kitty_wallpaper =
            if fb_device.is_none() && crate::kitty_graphics::supports_kitty_graphics() {
                Some(crate::kitty_graphics::KittyWallpaperState::new())
            } else {
                None
            };
        let mut guard = Self {
            terminal,
            suppress_stdout,
            fb_device: None,
            kitty_wallpaper,
            default_bg: Color::Black,
            keep_alt_on_drop,
            keyboard_enhanced,
            window_title,
            last_drawn_buffer: None,
        };
        if keep_alt_on_drop {
            guard.request_clear();
        }
        if fb_device.is_some() {
            guard.set_framebuffer(fb_device);
        }
        crate::tty_mouse::acquire();
        Ok(guard)
    }

    /// Attaches or detaches a direct Linux framebuffer (`/dev/fb0`) device.
    ///
    /// When attached, ANSI cell writes to `stdout` are suppressed so the
    /// kernel's 8-color `fbcon` driver does not overwrite TrueColor `/dev/fb0`
    /// output.
    pub fn set_framebuffer(&mut self, fb: Option<FramebufferDevice>) {
        let active = fb.is_some();
        self.suppress_stdout.store(false, Ordering::Relaxed);
        if active {
            let _ = self
                .terminal
                .backend_mut()
                .write_all(b"\x1b[?25l\x1b[?1c\x1b[0m\x1b[2J\x1b[H");
        } else if self.fb_device.is_some() {
            let _ = self.terminal.backend_mut().write_all(b"\x1b[?0c");
        }
        let _ = self.terminal.backend_mut().flush();
        self.fb_device = fb;
        self.suppress_stdout.store(active, Ordering::Relaxed);
        crate::tty_mouse::set_framebuffer_active(active);
    }

    /// Returns a mutable reference to the attached framebuffer device, if any.
    pub fn framebuffer_mut(&mut self) -> Option<&mut FramebufferDevice> {
        self.fb_device.as_mut()
    }

    /// Returns whether a direct Linux framebuffer device is currently active.
    pub fn has_framebuffer(&self) -> bool {
        self.fb_device.is_some()
    }

    /// Returns whether Kitty Graphics Protocol full-resolution wallpaper
    /// rendering is active (Kitty, Ghostty, WezTerm; inactive when `/dev/fb0`
    /// is attached).
    pub fn supports_kitty_wallpaper(&self) -> bool {
        self.kitty_wallpaper.is_some() && self.fb_device.is_none()
    }

    /// Updates the Kitty Graphics Protocol background wallpaper configuration.
    /// Has no effect on terminals that do not support the Kitty Graphics Protocol.
    pub fn set_kitty_wallpaper(
        &mut self,
        config: Option<&bashmenu_core::WallpaperConfig>,
        theme_bg: Color,
    ) {
        if let Some(ref mut kw) = self.kitty_wallpaper {
            kw.set_config(config.cloned(), theme_bg);
            if !kw.is_enabled() {
                kw.clear(self.terminal.backend_mut());
                let _ = self.terminal.backend_mut().flush();
            }
        }
    }

    /// Returns whether the active Linux framebuffer device has a loaded
    /// TrueType/OpenType Nerd Font capable of rendering Nerd Font glyphs.
    pub fn has_framebuffer_nerd_font(&self) -> bool {
        self.fb_device.as_ref().is_some_and(|fb| fb.has_nerd_font())
    }

    /// Updates the default theme background color used by framebuffer rendering.
    pub fn set_default_bg(&mut self, bg: Color) {
        self.default_bg = bg;
    }

    /// Access mutable reference to underlying Ratatui terminal
    pub fn terminal_mut(&mut self) -> &mut Terminal<CrosstermBackend<TerminalOutput>> {
        &mut self.terminal
    }

    /// Invalidates previous frame buffer without `\x1b[2J` so the next
    /// `draw()` overwrites every cell without a blank flash.
    pub fn request_clear(&mut self) {
        let _ = self.terminal.autoresize();
        for cell in self.terminal.current_buffer_mut().content.iter_mut() {
            cell.set_symbol("\u{ffff}");
        }
        self.terminal.swap_buffers();
        if let Some(ref mut fb) = self.fb_device {
            fb.invalidate_cache();
        }
    }

    /// Checks whether a `/dev/fb0` Linux VT switch returned to this terminal's
    /// VT (e.g. `tty1` -> `tty7` -> `tty1`) or the display/host woke from lid
    /// close, DPMS/console blanking, or suspend. When `true`, clears cached
    /// buffers so the caller's next `draw()` repaints the full screen.
    pub fn poll_vt_switch_returned(&mut self) -> bool {
        let returned = self
            .fb_device
            .as_mut()
            .is_some_and(|fb| fb.poll_vt_switch_returned());
        if returned {
            self.request_clear();
        }
        returned
    }

    /// Renders a frame wrapped in DEC Mode 2026 Synchronized Output
    /// (`\x1b[?2026h` ... `\x1b[?2026l`) to prevent tearing or flicker.
    /// When a Linux framebuffer device is attached, composites the Ratatui
    /// buffer directly into `/dev/fb0` in 24-bit TrueColor.
    pub fn draw<F>(&mut self, render_callback: F) -> io::Result<()>
    where
        F: FnOnce(&mut Frame<'_>),
    {
        self.draw_with_fb_overlays(&[], render_callback)
    }

    /// Renders a frame and composites any pre-converted `/dev/fb0` inline pixel
    /// overlays in one single backbuffer pass and one `/dev/fb0` flush.
    pub fn draw_with_fb_overlays<F>(
        &mut self,
        overlays: &[crate::framebuffer::FbInlineOverlay<'_>],
        render_callback: F,
    ) -> io::Result<()>
    where
        F: FnOnce(&mut Frame<'_>),
    {
        self.draw_with_fb_overlays_and_tint_policy(overlays, true, true, render_callback)
    }

    /// Renders a frame with optional `/dev/fb0` overlays, tint-clearing policy,
    /// and `last_drawn_buffer` snapshot capture.
    ///
    /// Animation and transition loops pass `capture_last_buffer = false` so
    /// intermediate frames and fade-to-black frames never overwrite the last
    /// real UI snapshot used by modal-close effects.
    fn draw_with_fb_overlays_and_tint_policy<F>(
        &mut self,
        overlays: &[crate::framebuffer::FbInlineOverlay<'_>],
        clear_missing_tints: bool,
        capture_last_buffer: bool,
        render_callback: F,
    ) -> io::Result<()>
    where
        F: FnOnce(&mut Frame<'_>),
    {
        self.draw_with_fb_overlays_inner(
            overlays,
            clear_missing_tints,
            capture_last_buffer,
            true,
            render_callback,
        )
    }

    /// Renders a frame without syncing Kitty/Ghostty wallpaper, used inside
    /// transition/animation loops after pre-loop wallpaper sync.
    fn draw_with_fb_overlays_no_wp_sync<F>(
        &mut self,
        overlays: &[crate::framebuffer::FbInlineOverlay<'_>],
        clear_missing_tints: bool,
        capture_last_buffer: bool,
        render_callback: F,
    ) -> io::Result<()>
    where
        F: FnOnce(&mut Frame<'_>),
    {
        self.draw_with_fb_overlays_inner(
            overlays,
            clear_missing_tints,
            capture_last_buffer,
            false,
            render_callback,
        )
    }

    /// Returns `Color::Reset` when a wallpaper is active so transitions clear
    /// to transparent cells instead of flashing opaque `Color::Black`.
    fn transition_clear_bg(&self) -> Color {
        let has_wp = self
            .fb_device
            .as_ref()
            .is_some_and(|fb| fb.has_active_wallpaper())
            || self
                .kitty_wallpaper
                .as_ref()
                .is_some_and(|kw| kw.has_active_wallpaper());
        if has_wp {
            Color::Reset
        } else {
            Color::Black
        }
    }

    /// Shared implementation for [`Self::draw_with_fb_overlays_and_tint_policy`]
    /// and [`Self::draw_with_fb_overlays_no_wp_sync`].
    fn draw_with_fb_overlays_inner<F>(
        &mut self,
        overlays: &[crate::framebuffer::FbInlineOverlay<'_>],
        clear_missing_tints: bool,
        capture_last_buffer: bool,
        sync_wallpaper: bool,
        render_callback: F,
    ) -> io::Result<()>
    where
        F: FnOnce(&mut Frame<'_>),
    {
        let has_fb = self.fb_device.is_some();
        if !has_fb {
            let _ = self.terminal.backend_mut().write_all(b"\x1b[?2026h\x1b[0m");
        }
        let fb_opt = self.fb_device.as_mut();
        let kw_opt = self.kitty_wallpaper.as_mut();
        let default_bg = self.default_bg;
        let mut drawn_size: Option<(u16, u16)> = None;
        let mut captured_buffer: Option<Buffer> = None;
        let res = self
            .terminal
            .draw(|f| {
                let area = f.area();
                drawn_size = Some((area.width, area.height));
                render_callback(f);
                // Capture before applying software mouse cursor (`Modifier::REVERSED`)
                // so cursor highlights are never baked into modal-close particles.
                if capture_last_buffer {
                    captured_buffer = Some(f.buffer_mut().clone());
                }
                let frame_tints = crate::wallpaper::take_frame_tints();
                if let Some(fb) = fb_opt {
                    if let Some(ref tints) = frame_tints {
                        fb.set_wallpaper_tints(tints);
                    } else if clear_missing_tints {
                        fb.set_wallpaper_tints(&[]);
                    }
                    fb.render_buffer_with_overlays(f.buffer_mut(), default_bg, overlays);
                } else {
                    if let Some(kw) = kw_opt {
                        if let Some(ref tints) = frame_tints {
                            kw.set_tints(tints);
                        } else if clear_missing_tints {
                            kw.set_tints(&[]);
                        }
                    }
                    if crate::tty_mouse::needs_software_cell_cursor() {
                        if let Some((cx, cy)) = crate::tty_mouse::cursor_cell() {
                            if cx < area.width && cy < area.height {
                                let cell = &mut f.buffer_mut()[(cx, cy)];
                                cell.set_style(cell.style().add_modifier(Modifier::REVERSED));
                            }
                        }
                    }
                }
            })
            .map(|_| ());
        if let Some(buf) = captured_buffer {
            self.last_drawn_buffer = Some(buf);
        }
        if !has_fb {
            // Sync Kitty/Ghostty wallpaper AFTER `terminal.draw()` so any
            // `\x1b[2J` emitted by Ratatui's `autoresize()` on window resize
            // or maximize happens before the `z=-1` wallpaper is placed.
            if sync_wallpaper {
                if let Some(ref mut kw) = self.kitty_wallpaper {
                    if let Some((w, h)) = drawn_size {
                        kw.sync_to_writer(self.terminal.backend_mut(), w, h);
                    }
                }
            }
            let _ = self.terminal.backend_mut().write_all(b"\x1b[?2026l");
            let _ = self.terminal.backend_mut().flush();
        }
        res
    }

    /// Executes a screen transition effect when restoring the menu after an
    /// external command.
    ///
    /// Renders `render_callback` once into an offscreen snapshot buffer and
    /// paces intermediate frames against wall-clock deadlines with an adaptive
    /// circuit-breaker that snaps to the final frame under heavy system load.
    pub fn draw_with_transition<F>(
        &mut self,
        effect: TransitionEffect,
        speed: TransitionSpeed,
        mut render_callback: F,
    ) -> io::Result<()>
    where
        F: FnMut(&mut Frame<'_>),
    {
        if effect == TransitionEffect::None || effect == TransitionEffect::Instant {
            return self.draw(|f| render_callback(f));
        }
        let size = self.terminal.size()?;
        if size.width == 0 || size.height == 0 {
            return self.draw(|f| render_callback(f));
        }

        let snapshot = capture_snapshot(size.width, size.height, |f| render_callback(f));
        // Sync wallpaper and frame tints BEFORE starting TransitionPacer so
        // initial PNG decode/encode/upload (or cached resume re-upload) never
        // consumes Frame 0's adaptive frame budget and trips the circuit-breaker.
        let frame_tints = crate::wallpaper::take_frame_tints();
        if let Some(ref mut fb) = self.fb_device {
            if let Some(ref tints) = frame_tints {
                fb.set_wallpaper_tints(tints);
            }
            fb.prepare_wallpaper_tints(size.width, size.height);
        } else if let Some(ref mut kw) = self.kitty_wallpaper {
            if let Some(ref tints) = frame_tints {
                kw.set_tints(tints);
            }
            kw.sync_to_writer(self.terminal.backend_mut(), size.width, size.height);
            let _ = self.terminal.backend_mut().flush();
        }

        let tier = if self.fb_device.is_some() {
            ColorTier::TrueColor
        } else {
            ColorTier::detect()
        };
        let steps = if (effect == TransitionEffect::Fade
            && tier != ColorTier::Color8
            && tier != ColorTier::Color16)
            || matches!(effect, TransitionEffect::Shatter | TransitionEffect::Vortex)
        {
            7
        } else {
            8
        };

        let clear_bg = self.transition_clear_bg();
        let vp = Rect::new(0, 0, size.width, size.height);
        let black_bg = matches!(
            effect,
            TransitionEffect::Shatter
                | TransitionEffect::Vortex
                | TransitionEffect::Crt
                | TransitionEffect::Glitch
        )
        .then(|| build_cleared_buffer_with_bg(vp, clear_bg));
        let particles = matches!(effect, TransitionEffect::Shatter | TransitionEffect::Vortex)
            .then(|| extract_modal_particles(&snapshot, vp, vp));

        let mut pacer = TransitionPacer::new(speed.total_duration_in(), steps);
        while let Some((fraction, frame_idx, is_final)) = pacer.next_frame(Instant::now()) {
            let draw_start = Instant::now();
            let _ = self.draw_with_fb_overlays_no_wp_sync(&[], false, false, |f| {
                apply_transition_in_frame_with_bg(
                    effect,
                    tier,
                    &snapshot,
                    f.buffer_mut(),
                    fraction,
                    frame_idx,
                    is_final,
                    clear_bg,
                    black_bg.as_ref(),
                    particles.as_deref(),
                );
            });
            if is_final {
                break;
            }
            let sleep_dur = pacer.sleep_after_frame(draw_start.elapsed(), Instant::now());
            if !sleep_dur.is_zero() {
                std::thread::sleep(sleep_dur);
            }
        }
        self.last_drawn_buffer = Some(snapshot);
        Ok(())
    }

    /// Returns a clone of the last rendered UI buffer, if available.
    pub fn last_drawn_buffer_clone(&self) -> Option<Buffer> {
        self.last_drawn_buffer.clone()
    }

    /// Draws a transition-out sequence (ramp-down/curtain close) before
    /// switching to an external application or process.
    ///
    /// Renders `render_callback` once into an offscreen snapshot buffer and
    /// paces intermediate frames against wall-clock deadlines with an adaptive
    /// circuit-breaker.
    pub fn draw_with_transition_out<F>(
        &mut self,
        effect: TransitionEffect,
        speed: TransitionSpeed,
        mut render_callback: F,
    ) -> io::Result<()>
    where
        F: FnMut(&mut Frame<'_>),
    {
        if effect == TransitionEffect::None || effect == TransitionEffect::Instant {
            return Ok(());
        }
        let size = self.terminal.size()?;
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }

        let snapshot = capture_snapshot(size.width, size.height, |f| render_callback(f));
        // `draw_with_transition_out` renders into an offscreen snapshot;
        // drain any pending tints so they don't leak if the loop exits early.
        let _ = crate::wallpaper::take_frame_tints();
        self.draw_snapshot_with_transition_out(effect, speed, snapshot)
    }

    /// Draws a transition-out sequence using an already-captured `snapshot` buffer.
    pub fn draw_snapshot_with_transition_out(
        &mut self,
        effect: TransitionEffect,
        speed: TransitionSpeed,
        snapshot: Buffer,
    ) -> io::Result<()> {
        if effect == TransitionEffect::None || effect == TransitionEffect::Instant {
            return Ok(());
        }
        let size = self.terminal.size()?;
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        let tier = if self.fb_device.is_some() {
            ColorTier::TrueColor
        } else {
            ColorTier::detect()
        };
        let steps = if (effect == TransitionEffect::Fade
            && tier != ColorTier::Color8
            && tier != ColorTier::Color16)
            || matches!(effect, TransitionEffect::Shatter | TransitionEffect::Vortex)
        {
            7
        } else {
            8
        };

        let clear_bg = self.transition_clear_bg();
        let vp = Rect::new(0, 0, size.width, size.height);
        let black_bg = matches!(
            effect,
            TransitionEffect::Shatter
                | TransitionEffect::Vortex
                | TransitionEffect::Crt
                | TransitionEffect::Glitch
        )
        .then(|| build_cleared_buffer_with_bg(vp, clear_bg));
        let particles = matches!(effect, TransitionEffect::Shatter | TransitionEffect::Vortex)
            .then(|| extract_modal_particles(&snapshot, vp, vp));

        let mut pacer = TransitionPacer::new(speed.total_duration_out(), steps);
        while let Some((progress, frame_idx, is_final)) = pacer.next_frame(Instant::now()) {
            let visible_fraction = (1.0 - progress).clamp(0.0, 1.0);
            let draw_start = Instant::now();
            let _ = self.draw_with_fb_overlays_no_wp_sync(&[], false, false, |f| {
                apply_transition_out_frame_with_bg(
                    effect,
                    tier,
                    &snapshot,
                    f.buffer_mut(),
                    visible_fraction,
                    frame_idx,
                    is_final,
                    clear_bg,
                    black_bg.as_ref(),
                    particles.as_deref(),
                );
            });
            if is_final {
                break;
            }
            let sleep_dur = pacer.sleep_after_frame(draw_start.elapsed(), Instant::now());
            if !sleep_dur.is_zero() {
                std::thread::sleep(sleep_dur);
            }
        }
        self.last_drawn_buffer = Some(snapshot);
        Ok(())
    }

    /// Discards any buffered or stale terminal input events from queue.
    ///
    /// This prevents pending keystrokes or mouse events accumulated during
    /// long operations from unexpectedly triggering actions upon resumption.
    fn drain_stale_events() {
        crate::tty_mouse::drain_all_events();
    }

    /// Suspends terminal raw mode while remaining on alternate screen.
    /// Used when launching child TUIs (`bashedit`, `menuedit`, `themeedit`)
    /// so the terminal never flashes the normal shell screen.
    pub fn suspend_keep_alt<F, R>(&mut self, action: F) -> io::Result<R>
    where
        F: FnOnce() -> io::Result<R>,
    {
        let had_fb = self.fb_device.is_some();
        if let Some(ref mut kw) = self.kitty_wallpaper {
            kw.clear(self.terminal.backend_mut());
        }
        if let Some(ref mut fb) = self.fb_device {
            fb.clear(0, 0, 0);
        }
        self.suppress_stdout.store(false, Ordering::Relaxed);
        if had_fb {
            let _ = self.terminal.backend_mut().write_all(b"\x1b[?0c");
        }

        disable_raw_mode()?;
        disable_keyboard_enhancement(self.terminal.backend_mut(), self.keyboard_enhanced);
        self.keyboard_enhanced = false;
        execute!(
            self.terminal.backend_mut(),
            DisableBracketedPaste,
            DisableMouseCapture,
            Show
        )?;
        let _ = self.terminal.backend_mut().flush();

        let prev_env = std::env::var("BASHMENU_CHILD_ALT").ok();
        std::env::set_var("BASHMENU_CHILD_ALT", "1");

        crate::tty_mouse::pause();
        let result = action();
        crate::tty_mouse::resume();

        match prev_env {
            Some(v) => std::env::set_var("BASHMENU_CHILD_ALT", v),
            None => std::env::remove_var("BASHMENU_CHILD_ALT"),
        }

        ensure_terminal_sane();
        enable_raw_mode()?;
        execute!(
            self.terminal.backend_mut(),
            EnterAlternateScreen,
            EnableBracketedPaste,
            EnableMouseCapture,
            Hide
        )?;
        self.keyboard_enhanced = enable_keyboard_enhancement(self.terminal.backend_mut());
        set_window_title(self.terminal.backend_mut(), &self.window_title);
        if had_fb {
            let _ = self
                .terminal
                .backend_mut()
                .write_all(b"\x1b[?25l\x1b[?1c\x1b[0m\x1b[2J\x1b[H");
        }
        let _ = self.terminal.backend_mut().flush();
        self.suppress_stdout.store(had_fb, Ordering::Relaxed);
        Self::drain_stale_events();
        self.request_clear();

        result
    }

    /// Suspends terminal raw mode and alternate screen, executes closure
    /// (e.g. running interactive shell command), and restores terminal.
    pub fn suspend<F, R>(&mut self, action: F) -> io::Result<R>
    where
        F: FnOnce() -> io::Result<R>,
    {
        let had_fb = self.fb_device.is_some();
        if let Some(ref mut kw) = self.kitty_wallpaper {
            kw.clear(self.terminal.backend_mut());
        }
        if let Some(ref mut fb) = self.fb_device {
            fb.clear(0, 0, 0);
        }
        self.suppress_stdout.store(false, Ordering::Relaxed);
        if had_fb {
            let _ = self.terminal.backend_mut().write_all(b"\x1b[?0c");
        }

        // 1. Leave alternate screen and restore normal terminal state
        disable_raw_mode()?;
        disable_keyboard_enhancement(self.terminal.backend_mut(), self.keyboard_enhanced);
        self.keyboard_enhanced = false;
        execute!(
            self.terminal.backend_mut(),
            LeaveAlternateScreen,
            DisableBracketedPaste,
            DisableMouseCapture,
            Show
        )?;
        let _ = self.terminal.backend_mut().flush();

        // 2. Execute closure
        crate::tty_mouse::pause();
        let result = action();
        crate::tty_mouse::resume();

        // 3. Re-enter alternate screen and raw mode
        ensure_terminal_sane();
        enable_raw_mode()?;
        execute!(
            self.terminal.backend_mut(),
            EnterAlternateScreen,
            EnableBracketedPaste,
            EnableMouseCapture,
            Hide
        )?;
        self.keyboard_enhanced = enable_keyboard_enhancement(self.terminal.backend_mut());
        set_window_title(self.terminal.backend_mut(), &self.window_title);
        if had_fb {
            let _ = self
                .terminal
                .backend_mut()
                .write_all(b"\x1b[?25l\x1b[?1c\x1b[0m\x1b[2J\x1b[H");
        }
        let _ = self.terminal.backend_mut().flush();
        self.suppress_stdout.store(had_fb, Ordering::Relaxed);
        Self::drain_stale_events();
        self.request_clear();

        result
    }

    /// Executes a snappy modal zoom grow animation expanding from `anchor`
    /// to `target_rect` over the provided background.
    ///
    /// Snapshots `render_background` once and paces frames via [`TransitionPacer`].
    pub fn animate_modal_grow<F>(
        &mut self,
        anchor: (u16, u16),
        target_rect: Rect,
        styles: &ResolvedThemeStyles,
        speed: TransitionSpeed,
        mut render_background: F,
    ) -> io::Result<()>
    where
        F: FnMut(&mut Frame<'_>),
    {
        let size = self.terminal.size()?;
        if size.width == 0 || size.height == 0 || target_rect.width == 0 || target_rect.height == 0
        {
            return Ok(());
        }

        let viewport = Rect::new(0, 0, size.width, size.height);
        let bg_snapshot = capture_snapshot(size.width, size.height, |f| render_background(f));
        let _ = crate::wallpaper::take_frame_tints();
        let mut pacer = TransitionPacer::new(speed.total_duration_out(), 4);

        while let Some((factor, _idx, is_final)) = pacer.next_frame(Instant::now()) {
            if is_final {
                break;
            }
            let intermediate_rect = interpolate_zoom_rect(anchor, target_rect, factor, viewport);
            let draw_start = Instant::now();
            let _ = self.draw_with_fb_overlays_and_tint_policy(&[], false, false, |f| {
                copy_snapshot_to_buffer(&bg_snapshot, f.buffer_mut());
                render_animated_modal_frame(viewport, intermediate_rect, styles, f.buffer_mut());
            });
            let sleep_dur = pacer.sleep_after_frame(draw_start.elapsed(), Instant::now());
            if pacer.circuit_breaker_tripped() {
                break;
            }
            if !sleep_dur.is_zero() {
                std::thread::sleep(sleep_dur);
            }
        }

        Ok(())
    }

    /// Executes a snappy modal zoom shrink animation collapsing from
    /// `source_rect` back to `anchor` over the provided background.
    ///
    /// Snapshots `render_background` once and paces frames via [`TransitionPacer`].
    pub fn animate_modal_shrink<F>(
        &mut self,
        anchor: (u16, u16),
        source_rect: Rect,
        styles: &ResolvedThemeStyles,
        speed: TransitionSpeed,
        mut render_background: F,
    ) -> io::Result<()>
    where
        F: FnMut(&mut Frame<'_>),
    {
        let size = self.terminal.size()?;
        if size.width == 0 || size.height == 0 || source_rect.width == 0 || source_rect.height == 0
        {
            return Ok(());
        }

        let viewport = Rect::new(0, 0, size.width, size.height);
        let bg_snapshot = capture_snapshot(size.width, size.height, |f| render_background(f));
        let _ = crate::wallpaper::take_frame_tints();
        let mut pacer = TransitionPacer::new(speed.total_duration_out(), 4);

        while let Some((progress, _idx, is_final)) = pacer.next_frame(Instant::now()) {
            if is_final {
                break;
            }
            let factor = (1.0 - progress).clamp(0.0, 1.0);
            let intermediate_rect = interpolate_zoom_rect(anchor, source_rect, factor, viewport);
            let draw_start = Instant::now();
            let _ = self.draw_with_fb_overlays_and_tint_policy(&[], false, false, |f| {
                copy_snapshot_to_buffer(&bg_snapshot, f.buffer_mut());
                render_animated_modal_frame(viewport, intermediate_rect, styles, f.buffer_mut());
            });
            let sleep_dur = pacer.sleep_after_frame(draw_start.elapsed(), Instant::now());
            if pacer.circuit_breaker_tripped() {
                break;
            }
            if !sleep_dur.is_zero() {
                std::thread::sleep(sleep_dur);
            }
        }

        Ok(())
    }

    /// Executes the configured [`crate::ModalAnimation`] when opening a modal.
    #[allow(clippy::too_many_arguments)]
    pub fn animate_modal_open<FBg, FModal>(
        &mut self,
        anim: crate::ModalAnimation,
        anchor: (u16, u16),
        target_rect: Rect,
        styles: &ResolvedThemeStyles,
        speed: TransitionSpeed,
        render_background: FBg,
        render_modal: FModal,
    ) -> io::Result<()>
    where
        FBg: FnMut(&mut Frame<'_>),
        FModal: FnOnce(&mut Frame<'_>),
    {
        match anim {
            crate::ModalAnimation::None => Ok(()),
            crate::ModalAnimation::Zoom => {
                self.animate_modal_grow(anchor, target_rect, styles, speed, render_background)
            }
            crate::ModalAnimation::Explode => {
                self.animate_modal_explode_in(target_rect, speed, render_background, render_modal)
            }
            crate::ModalAnimation::Crt
            | crate::ModalAnimation::Drop
            | crate::ModalAnimation::Vortex
            | crate::ModalAnimation::Glitch => self.animate_modal_effect_in(
                anim,
                target_rect,
                speed,
                render_background,
                render_modal,
            ),
        }
    }

    /// Executes the configured [`crate::ModalAnimation`] when closing a modal.
    pub fn animate_modal_close<FBg>(
        &mut self,
        anim: crate::ModalAnimation,
        anchor: (u16, u16),
        source_rect: Rect,
        styles: &ResolvedThemeStyles,
        speed: TransitionSpeed,
        render_background: FBg,
    ) -> io::Result<()>
    where
        FBg: FnMut(&mut Frame<'_>),
    {
        match anim {
            crate::ModalAnimation::None => Ok(()),
            crate::ModalAnimation::Zoom => {
                self.animate_modal_shrink(anchor, source_rect, styles, speed, render_background)
            }
            crate::ModalAnimation::Explode => {
                self.animate_modal_explode_out(source_rect, speed, render_background)
            }
            crate::ModalAnimation::Crt
            | crate::ModalAnimation::Drop
            | crate::ModalAnimation::Vortex
            | crate::ModalAnimation::Glitch => {
                self.animate_modal_effect_out(anim, source_rect, speed, render_background)
            }
        }
    }

    /// Executes a non-shatter modal-open effect (`Crt`, `Drop`, `Vortex`, or
    /// `Glitch`) from an offscreen background and modal snapshot.
    fn animate_modal_effect_in<FBg, FModal>(
        &mut self,
        anim: crate::ModalAnimation,
        target_rect: Rect,
        speed: TransitionSpeed,
        mut render_background: FBg,
        render_modal: FModal,
    ) -> io::Result<()>
    where
        FBg: FnMut(&mut Frame<'_>),
        FModal: FnOnce(&mut Frame<'_>),
    {
        let size = self.terminal.size()?;
        if size.width == 0 || size.height == 0 || target_rect.width == 0 || target_rect.height == 0
        {
            return Ok(());
        }

        let viewport = Rect::new(0, 0, size.width, size.height);
        let bg_snapshot = capture_snapshot(size.width, size.height, |f| render_background(f));
        let modal_snapshot = capture_snapshot(size.width, size.height, render_modal);
        let _ = crate::wallpaper::take_frame_tints();
        let particles = if anim == crate::ModalAnimation::Vortex {
            let p = extract_modal_particles(&modal_snapshot, target_rect, viewport);
            if p.is_empty() {
                return Ok(());
            }
            p
        } else {
            Vec::new()
        };
        let mut pacer = TransitionPacer::new(speed.total_duration_in(), 8);

        while let Some((progress, frame_idx, is_final)) = pacer.next_frame(Instant::now()) {
            if is_final {
                break;
            }
            let draw_start = Instant::now();
            let _ = self.draw_with_fb_overlays_and_tint_policy(&[], false, false, |f| match anim {
                crate::ModalAnimation::Crt => render_modal_crt_frame(
                    &modal_snapshot,
                    target_rect,
                    viewport,
                    progress,
                    &bg_snapshot,
                    f.buffer_mut(),
                ),
                crate::ModalAnimation::Drop => render_modal_drop_frame(
                    &modal_snapshot,
                    target_rect,
                    viewport,
                    progress,
                    true,
                    &bg_snapshot,
                    f.buffer_mut(),
                ),
                crate::ModalAnimation::Vortex => {
                    let inv = (1.0 - progress).clamp(0.0, 1.0);
                    render_modal_vortex_frame(
                        &particles,
                        &modal_snapshot,
                        target_rect,
                        viewport,
                        inv * inv,
                        &bg_snapshot,
                        f.buffer_mut(),
                    );
                }
                crate::ModalAnimation::Glitch => render_modal_glitch_frame(
                    &modal_snapshot,
                    target_rect,
                    viewport,
                    1.0 - progress,
                    frame_idx,
                    &bg_snapshot,
                    f.buffer_mut(),
                ),
                _ => {}
            });
            let sleep_dur = pacer.sleep_after_frame(draw_start.elapsed(), Instant::now());
            if pacer.circuit_breaker_tripped() {
                break;
            }
            if !sleep_dur.is_zero() {
                std::thread::sleep(sleep_dur);
            }
        }

        Ok(())
    }

    /// Executes a non-shatter modal-close effect (`Crt`, `Drop`, `Vortex`, or
    /// `Glitch`) using the cached `last_drawn_buffer` modal snapshot.
    fn animate_modal_effect_out<FBg>(
        &mut self,
        anim: crate::ModalAnimation,
        source_rect: Rect,
        speed: TransitionSpeed,
        mut render_background: FBg,
    ) -> io::Result<()>
    where
        FBg: FnMut(&mut Frame<'_>),
    {
        let size = self.terminal.size()?;
        if size.width == 0 || size.height == 0 || source_rect.width == 0 || source_rect.height == 0
        {
            return Ok(());
        }

        let viewport = Rect::new(0, 0, size.width, size.height);
        let Some(modal_snapshot) = self.last_drawn_buffer.take() else {
            return Ok(());
        };
        let particles = if anim == crate::ModalAnimation::Vortex {
            let p = extract_modal_particles(&modal_snapshot, source_rect, viewport);
            if p.is_empty() {
                return Ok(());
            }
            p
        } else {
            Vec::new()
        };
        let bg_snapshot = capture_snapshot(size.width, size.height, |f| render_background(f));
        let _ = crate::wallpaper::take_frame_tints();
        let mut pacer = TransitionPacer::new(speed.total_duration_out(), 8);

        while let Some((progress, frame_idx, is_final)) = pacer.next_frame(Instant::now()) {
            if is_final {
                break;
            }
            let draw_start = Instant::now();
            let _ = self.draw_with_fb_overlays_and_tint_policy(&[], false, false, |f| match anim {
                crate::ModalAnimation::Crt => render_modal_crt_frame(
                    &modal_snapshot,
                    source_rect,
                    viewport,
                    1.0 - progress,
                    &bg_snapshot,
                    f.buffer_mut(),
                ),
                crate::ModalAnimation::Drop => render_modal_drop_frame(
                    &modal_snapshot,
                    source_rect,
                    viewport,
                    progress,
                    false,
                    &bg_snapshot,
                    f.buffer_mut(),
                ),
                crate::ModalAnimation::Vortex => {
                    let inv = (1.0 - progress).clamp(0.0, 1.0);
                    render_modal_vortex_frame(
                        &particles,
                        &modal_snapshot,
                        source_rect,
                        viewport,
                        1.0 - inv * inv,
                        &bg_snapshot,
                        f.buffer_mut(),
                    );
                }
                crate::ModalAnimation::Glitch => render_modal_glitch_frame(
                    &modal_snapshot,
                    source_rect,
                    viewport,
                    progress,
                    frame_idx,
                    &bg_snapshot,
                    f.buffer_mut(),
                ),
                _ => {}
            });
            let sleep_dur = pacer.sleep_after_frame(draw_start.elapsed(), Instant::now());
            if pacer.circuit_breaker_tripped() {
                break;
            }
            if !sleep_dur.is_zero() {
                std::thread::sleep(sleep_dur);
            }
        }

        Ok(())
    }

    /// Executes a real-content implosion animation on modal open: captures the
    /// rendered modal inside `target_rect` and flies its real characters inward
    /// from the outer edges of the terminal to assemble into `target_rect`.
    pub fn animate_modal_explode_in<FBg, FModal>(
        &mut self,
        target_rect: Rect,
        speed: TransitionSpeed,
        mut render_background: FBg,
        render_modal: FModal,
    ) -> io::Result<()>
    where
        FBg: FnMut(&mut Frame<'_>),
        FModal: FnOnce(&mut Frame<'_>),
    {
        let size = self.terminal.size()?;
        if size.width == 0 || size.height == 0 || target_rect.width == 0 || target_rect.height == 0
        {
            return Ok(());
        }

        let viewport = Rect::new(0, 0, size.width, size.height);
        let bg_snapshot = capture_snapshot(size.width, size.height, |f| render_background(f));
        let modal_snapshot = capture_snapshot(size.width, size.height, render_modal);
        let _ = crate::wallpaper::take_frame_tints();
        let particles = extract_modal_particles(&modal_snapshot, target_rect, viewport);
        if particles.is_empty() {
            return Ok(());
        }

        let mut pacer = TransitionPacer::new(speed.total_duration_in(), 8);

        while let Some((progress, _idx, is_final)) = pacer.next_frame(Instant::now()) {
            if is_final {
                break;
            }
            // Ease-in implosion: starts scattered at viewport edges (spread=1.0),
            // snaps crisply into place (spread->0.0).
            let inv = (1.0 - progress).clamp(0.0, 1.0);
            let spread = inv * inv;
            let draw_start = Instant::now();
            let _ = self.draw_with_fb_overlays_and_tint_policy(&[], false, false, |f| {
                render_modal_shatter_frame(
                    &particles,
                    &modal_snapshot,
                    viewport,
                    spread,
                    &bg_snapshot,
                    f.buffer_mut(),
                );
            });
            let sleep_dur = pacer.sleep_after_frame(draw_start.elapsed(), Instant::now());
            if pacer.circuit_breaker_tripped() {
                break;
            }
            if !sleep_dur.is_zero() {
                std::thread::sleep(sleep_dur);
            }
        }

        Ok(())
    }

    /// Executes a real-content explosion animation on modal close: snapshots the
    /// currently displayed modal cells from `source_rect` and blasts them
    /// radially outward to the edges of the terminal over `render_background`.
    pub fn animate_modal_explode_out<FBg>(
        &mut self,
        source_rect: Rect,
        speed: TransitionSpeed,
        mut render_background: FBg,
    ) -> io::Result<()>
    where
        FBg: FnMut(&mut Frame<'_>),
    {
        let size = self.terminal.size()?;
        if size.width == 0 || size.height == 0 || source_rect.width == 0 || source_rect.height == 0
        {
            return Ok(());
        }

        let viewport = Rect::new(0, 0, size.width, size.height);
        // Grab the last drawn modal frame before redrawing the background
        let Some(modal_snapshot) = self.last_drawn_buffer.take() else {
            return Ok(());
        };
        let particles = extract_modal_particles(&modal_snapshot, source_rect, viewport);
        if particles.is_empty() {
            return Ok(());
        }

        let bg_snapshot = capture_snapshot(size.width, size.height, |f| render_background(f));
        let _ = crate::wallpaper::take_frame_tints();
        let mut pacer = TransitionPacer::new(speed.total_duration_out(), 8);

        while let Some((progress, _idx, is_final)) = pacer.next_frame(Instant::now()) {
            if is_final {
                break;
            }
            // Ease-out explosion: bursts violently outward from the modal center
            // toward the viewport edges (spread: 0.0 -> 1.0).
            let inv = (1.0 - progress).clamp(0.0, 1.0);
            let spread = 1.0 - inv * inv;
            let draw_start = Instant::now();
            let _ = self.draw_with_fb_overlays_and_tint_policy(&[], false, false, |f| {
                render_modal_shatter_frame(
                    &particles,
                    &modal_snapshot,
                    viewport,
                    spread,
                    &bg_snapshot,
                    f.buffer_mut(),
                );
            });
            let sleep_dur = pacer.sleep_after_frame(draw_start.elapsed(), Instant::now());
            if pacer.circuit_breaker_tripped() {
                break;
            }
            if !sleep_dur.is_zero() {
                std::thread::sleep(sleep_dur);
            }
        }

        Ok(())
    }
}

/// A single shattered terminal cell used by [`TerminalGuard::animate_modal_explode_in`]
/// and [`TerminalGuard::animate_modal_explode_out`].
#[derive(Debug, Clone)]
pub(crate) struct ModalParticle {
    home_x: f32,
    home_y: f32,
    edge_x: f32,
    edge_y: f32,
    src_x: u16,
    src_y: u16,
    style: ratatui::style::Style,
    speed_bias: f32,
    is_fill: bool,
}

/// Deterministic fast hash for per-cell explosion scatter.
#[inline]
fn shatter_cell_hash(x: u16, y: u16) -> u32 {
    let mut h = (u32::from(x).wrapping_mul(374_761_393)) ^ (u32::from(y).wrapping_mul(668_265_263));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^ (h >> 16)
}

/// Extracts real-content [`ModalParticle`]s from `modal_snapshot` inside
/// `modal_rect`, computing each particle's outward ray to the edge of `viewport`.
pub(crate) fn extract_modal_particles(
    modal_snapshot: &Buffer,
    modal_rect: Rect,
    viewport: Rect,
) -> Vec<ModalParticle> {
    let x0 = modal_rect.x.max(viewport.x).max(modal_snapshot.area.x);
    let y0 = modal_rect.y.max(viewport.y).max(modal_snapshot.area.y);
    let x1 = modal_rect
        .right()
        .min(viewport.right())
        .min(modal_snapshot.area.right());
    let y1 = modal_rect
        .bottom()
        .min(viewport.bottom())
        .min(modal_snapshot.area.bottom());

    if x1 <= x0 || y1 <= y0 || viewport.width == 0 || viewport.height == 0 {
        return Vec::new();
    }

    let cx = (x0 as f32 + (x1 - 1) as f32) * 0.5;
    let cy = (y0 as f32 + (y1 - 1) as f32) * 0.5;
    let min_x = viewport.x as f32;
    let max_x = viewport.right().saturating_sub(1) as f32;
    let min_y = viewport.y as f32;
    let max_y = viewport.bottom().saturating_sub(1) as f32;

    let mut particles = Vec::with_capacity(((x1 - x0) as usize * (y1 - y0) as usize) / 2);

    for y in y0..y1 {
        for x in x0..x1 {
            let cell = &modal_snapshot[(x, y)];
            let sym = cell.symbol();
            let is_blank = sym.is_empty() || sym == " ";
            let hash = shatter_cell_hash(x, y);
            // Always shatter real visible characters; sparsely sample interior
            // background fill cells for subtle explosive debris.
            if is_blank && !hash.is_multiple_of(8) {
                continue;
            }

            let mut dx = x as f32 - cx;
            // Compensate for ~2:1 terminal cell height/width aspect ratio
            let mut dy = (y as f32 - cy) * 2.0;
            if dx.abs() < 0.01 && dy.abs() < 0.01 {
                let angle = ((hash & 0xFF) as f32 / 255.0) * std::f32::consts::TAU;
                dx = angle.cos();
                dy = angle.sin();
            }

            // Deterministic angular jitter (±0.24 rad) so shards scatter organically
            let jitter_norm = (((hash >> 8) & 0xFF) as f32 / 255.0) * 2.0 - 1.0;
            let jitter = jitter_norm * 0.24;
            let (sin_j, cos_j) = jitter.sin_cos();
            let vx = dx * cos_j - dy * sin_j;
            let vy = (dx * sin_j + dy * cos_j) * 0.5;

            // Find exact ray distance from (x, y) to the outer edge of `viewport`
            let tx = if vx > 1e-4 {
                (max_x - x as f32) / vx
            } else if vx < -1e-4 {
                (min_x - x as f32) / vx
            } else {
                f32::INFINITY
            };
            let ty = if vy > 1e-4 {
                (max_y - y as f32) / vy
            } else if vy < -1e-4 {
                (min_y - y as f32) / vy
            } else {
                f32::INFINITY
            };
            let t_edge = tx.min(ty).clamp(0.0, 200.0);
            let edge_x = (x as f32 + vx * t_edge).clamp(min_x, max_x);
            let edge_y = (y as f32 + vy * t_edge).clamp(min_y, max_y);

            // Slight per-particle velocity spread (0.88..=1.18)
            let speed_bias = 0.88 + (((hash >> 16) & 0xFF) as f32 / 255.0) * 0.30;

            particles.push(ModalParticle {
                home_x: x as f32,
                home_y: y as f32,
                edge_x,
                edge_y,
                src_x: x,
                src_y: y,
                style: cell.style(),
                speed_bias,
                is_fill: is_blank,
            });
        }
    }

    particles
}

/// Renders one frame of the real-content modal explosion/implosion into `dst`.
///
/// `spread == 0.0` places every particle at its home position inside the modal;
/// `spread == 1.0` blasts every particle out to the edges of `viewport`.
pub(crate) fn render_modal_shatter_frame(
    particles: &[ModalParticle],
    modal_snapshot: &Buffer,
    viewport: Rect,
    spread: f32,
    bg_snapshot: &Buffer,
    dst: &mut Buffer,
) {
    copy_snapshot_to_buffer(bg_snapshot, dst);

    let base_spread = spread.clamp(0.0, 1.0);
    for p in particles {
        let eff = (base_spread * p.speed_bias).clamp(0.0, 1.05);
        if p.is_fill && eff > 0.78 {
            continue;
        }
        let px = (p.home_x + (p.edge_x - p.home_x) * eff).round() as i32;
        let py = (p.home_y + (p.edge_y - p.home_y) * eff).round() as i32;
        if px < viewport.x as i32
            || py < viewport.y as i32
            || px >= viewport.right() as i32
            || py >= viewport.bottom() as i32
        {
            continue;
        }
        let ux = px as u16;
        let uy = py as u16;
        if ux >= dst.area.right() || uy >= dst.area.bottom() {
            continue;
        }
        let draw_sym: &str = if p.is_fill {
            if eff < 0.45 {
                "░"
            } else {
                "·"
            }
        } else if eff > 0.88 {
            "·"
        } else if eff > 0.76 {
            "*"
        } else {
            modal_snapshot[(p.src_x, p.src_y)].symbol()
        };
        let mut st = p.style;
        if eff > 0.65 {
            st = st.add_modifier(ratatui::style::Modifier::DIM);
        }
        dst[(ux, uy)].set_symbol(draw_sym).set_style(st);
    }
}

/// Renders one frame of a retro CRT power-on/off effect for `region`.
///
/// `openness == 1.0` renders the full region; `0.45..1.0` squashes vertically
/// toward the center scanline; `0.0..0.45` collapses that bright horizontal
/// scanline inward to a single glowing center dot.
pub(crate) fn render_modal_crt_frame(
    modal_snapshot: &Buffer,
    region: Rect,
    viewport: Rect,
    openness: f32,
    bg_snapshot: &Buffer,
    dst: &mut Buffer,
) {
    copy_snapshot_to_buffer(bg_snapshot, dst);
    let f = openness.clamp(0.0, 1.0);
    if region.width == 0 || region.height == 0 || f <= 0.02 {
        return;
    }

    let cy = region.y + region.height / 2;
    let cx = region.x + region.width / 2;
    let beam_style = ratatui::style::Style::default()
        .fg(Color::White)
        .bg(Color::Black)
        .add_modifier(Modifier::BOLD);

    if f <= 0.45 {
        // Phase 1 (dot <-> horizontal scanline beam)
        let beam_frac = (f / 0.45).clamp(0.0, 1.0);
        let half_w = ((region.width as f32 * 0.5) * beam_frac).round() as u16;
        let x0 = cx.saturating_sub(half_w).max(viewport.x);
        let x1 = cx
            .saturating_add(half_w)
            .min(viewport.right().saturating_sub(1));
        if cy < viewport.bottom() && cy < dst.area.bottom() {
            if half_w == 0 {
                if cx < dst.area.right() {
                    dst[(cx, cy)].set_symbol("●").set_style(beam_style);
                }
            } else {
                for x in x0..=x1 {
                    if x < dst.area.right() {
                        let ch = if x == x0 || x == x1 { "─" } else { "═" };
                        dst[(x, cy)].set_symbol(ch).set_style(beam_style);
                    }
                }
            }
        }
    } else {
        // Phase 2 (horizontal beam <-> full vertical height)
        let v_frac = ((f - 0.45) / 0.55).clamp(0.0, 1.0);
        let half_h = ((region.height as f32 * 0.5) * v_frac).round() as u16;
        let y0 = cy.saturating_sub(half_h).max(region.y).max(viewport.y);
        let y1 = cy
            .saturating_add(half_h)
            .min(region.bottom().saturating_sub(1))
            .min(viewport.bottom().saturating_sub(1));
        let x0 = region.x.max(viewport.x);
        let x1 = region.right().min(viewport.right()).min(dst.area.right());
        if modal_snapshot.area.height == 0 || y1 < y0 {
            return;
        }
        let src_h = region.height.max(1) as f32;
        let cur_h = (y1.saturating_sub(y0) + 1).max(1) as f32;
        for y in y0..=y1 {
            if y >= dst.area.bottom() {
                continue;
            }
            let norm = (y - y0) as f32 / cur_h;
            let src_y = (region.y + (norm * src_h) as u16)
                .min(region.bottom().saturating_sub(1))
                .min(modal_snapshot.area.bottom().saturating_sub(1));
            for x in x0..x1 {
                if x < modal_snapshot.area.right() {
                    dst[(x, y)] = modal_snapshot[(x, src_y)].clone();
                }
            }
        }
        // Subtle bright top/bottom scanline edges during vertical unfurl
        if v_frac < 0.85 && y0 < dst.area.bottom() && y1 < dst.area.bottom() {
            for x in x0..x1 {
                dst[(x, y0)].set_fg(Color::White);
                dst[(x, y1)].set_fg(Color::White);
            }
        }
    }
}

/// Renders one frame of a gravity drop/bounce modal animation.
///
/// When `entering` is `true`, the modal drops from above the top edge with a
/// quick bounce settle into `target_rect`. When `false`, it falls out the
/// bottom edge of `viewport`.
pub(crate) fn render_modal_drop_frame(
    modal_snapshot: &Buffer,
    target_rect: Rect,
    viewport: Rect,
    progress: f32,
    entering: bool,
    bg_snapshot: &Buffer,
    dst: &mut Buffer,
) {
    copy_snapshot_to_buffer(bg_snapshot, dst);
    let t = progress.clamp(0.0, 1.0);
    let dy: i32 = if entering {
        // Drop from above top edge with small overshoot bounce around t = 0.78
        let start_y = -(target_rect.height as f32);
        let end_y = target_rect.y as f32;
        let cur_y = if t < 0.72 {
            let p = t / 0.72;
            start_y + (end_y - start_y) * (p * p)
        } else {
            let p = (t - 0.72) / 0.28;
            let bounce = (p * std::f32::consts::PI).sin() * 2.0 * (1.0 - p);
            end_y - bounce
        };
        cur_y.round() as i32 - target_rect.y as i32
    } else {
        // Brief 1-row upward pop then gravity accelerate off the bottom edge
        let end_y = viewport.bottom() as f32 + 1.0;
        let start_y = target_rect.y as f32;
        let cur_y = if t < 0.18 {
            start_y - (t / 0.18) * 1.2
        } else {
            let p = (t - 0.18) / 0.82;
            start_y - 1.2 + (end_y - start_y + 1.2) * (p * p)
        };
        cur_y.round() as i32 - target_rect.y as i32
    };

    let x0 = target_rect.x.max(viewport.x);
    let x1 = target_rect
        .right()
        .min(viewport.right())
        .min(dst.area.right())
        .min(modal_snapshot.area.right());
    for src_y in target_rect.y..target_rect.bottom().min(modal_snapshot.area.bottom()) {
        let dst_y = src_y as i32 + dy;
        if dst_y < viewport.y as i32 || dst_y >= viewport.bottom().min(dst.area.bottom()) as i32 {
            continue;
        }
        let uy = dst_y as u16;
        for x in x0..x1 {
            dst[(x, uy)] = modal_snapshot[(x, src_y)].clone();
        }
    }
}

/// Renders one frame of a swirling whirlpool vortex animation using real-content
/// [`ModalParticle`]s.
pub(crate) fn render_modal_vortex_frame(
    particles: &[ModalParticle],
    modal_snapshot: &Buffer,
    region: Rect,
    viewport: Rect,
    spread: f32,
    bg_snapshot: &Buffer,
    dst: &mut Buffer,
) {
    copy_snapshot_to_buffer(bg_snapshot, dst);
    let base_spread = spread.clamp(0.0, 1.0);
    let cx = region.x as f32 + region.width as f32 * 0.5;
    let cy = region.y as f32 + region.height as f32 * 0.5;

    for p in particles {
        let eff = (base_spread * p.speed_bias).clamp(0.0, 1.0);
        if p.is_fill && eff > 0.72 {
            continue;
        }
        let lin_x = p.home_x + (p.edge_x - p.home_x) * eff;
        let lin_y = p.home_y + (p.edge_y - p.home_y) * eff;
        // Swirl around region center (aspect-ratio compensated ~2:1)
        let rx = lin_x - cx;
        let ry = (lin_y - cy) * 2.0;
        let twist = eff * 3.8;
        let (sin_t, cos_t) = twist.sin_cos();
        let px = (cx + rx * cos_t - ry * sin_t).round() as i32;
        let py = (cy + (rx * sin_t + ry * cos_t) * 0.5).round() as i32;

        if px < viewport.x as i32
            || py < viewport.y as i32
            || px >= viewport.right().min(dst.area.right()) as i32
            || py >= viewport.bottom().min(dst.area.bottom()) as i32
        {
            continue;
        }
        let draw_sym: &str = if p.is_fill || eff > 0.84 {
            "·"
        } else if eff > 0.72 {
            "*"
        } else {
            modal_snapshot[(p.src_x, p.src_y)].symbol()
        };
        let mut st = p.style;
        if eff > 0.65 {
            st = st.add_modifier(Modifier::DIM);
        }
        dst[(px as u16, py as u16)]
            .set_symbol(draw_sym)
            .set_style(st);
    }
}

/// Renders one frame of a horizontal scanline-slice glitch & static burst effect.
///
/// `intensity == 0.0` draws `region` cleanly; `intensity == 1.0` maximally
/// shifts horizontal slices and injects static block noise.
pub(crate) fn render_modal_glitch_frame(
    modal_snapshot: &Buffer,
    region: Rect,
    viewport: Rect,
    intensity: f32,
    frame_idx: usize,
    bg_snapshot: &Buffer,
    dst: &mut Buffer,
) {
    copy_snapshot_to_buffer(bg_snapshot, dst);
    let amt = intensity.clamp(0.0, 1.0);
    let x0 = region.x.max(viewport.x);
    let x1 = region.right().min(viewport.right());
    let y0 = region.y.max(viewport.y);
    let y1 = region
        .bottom()
        .min(viewport.bottom())
        .min(modal_snapshot.area.bottom());
    let max_shift = (region.width as f32 * 0.45 * amt).round() as i32;
    let seed_frame = (frame_idx as u32).wrapping_add(1);
    const STATIC_GLYPHS: &[&str] = &["▓", "▒", "░", "#", "%", "/", "\\", "═"];

    for y in y0..y1 {
        if y >= dst.area.bottom() {
            continue;
        }
        let band = y / 2;
        let band_hash = shatter_cell_hash(band, seed_frame as u16);
        let sign = if band_hash & 1 == 0 { 1 } else { -1 };
        let mag = if max_shift > 0 {
            ((band_hash >> 3) % (max_shift as u32 + 1)) as i32
        } else {
            0
        };
        let shift = sign * mag;

        for x in x0..x1.min(modal_snapshot.area.right()) {
            let cell_hash = shatter_cell_hash(x.wrapping_add(seed_frame as u16 * 17), y);
            // At high intensity, randomly drop out some cells
            if amt > 0.55 && ((cell_hash & 0xFF) as f32 / 255.0) < (amt - 0.50) * 1.4 {
                continue;
            }
            let dst_x = x as i32 + shift;
            if dst_x < viewport.x as i32 || dst_x >= viewport.right().min(dst.area.right()) as i32 {
                continue;
            }
            let ux = dst_x as u16;
            if amt > 0.25 && ((cell_hash >> 8) & 0x1F) < (amt * 10.0) as u32 {
                let g = STATIC_GLYPHS[(cell_hash as usize) % STATIC_GLYPHS.len()];
                let st = ratatui::style::Style::default()
                    .fg(if cell_hash & 2 == 0 {
                        Color::Cyan
                    } else {
                        Color::Magenta
                    })
                    .bg(Color::Black)
                    .add_modifier(Modifier::BOLD);
                dst[(ux, y)].set_symbol(g).set_style(st);
            } else {
                dst[(ux, y)] = modal_snapshot[(x, y)].clone();
            }
        }
    }
}

/// Captures a single offscreen frame into a [`Buffer`] via [`TestBackend`].
pub(crate) fn capture_snapshot<F>(width: u16, height: u16, render_callback: F) -> Buffer
where
    F: FnOnce(&mut Frame<'_>),
{
    let backend = TestBackend::new(width, height);
    let Ok(mut scratch) = Terminal::new(backend);
    let Ok(_) = scratch.draw(render_callback);
    scratch.backend().buffer().clone()
}

/// Copies a snapshot buffer into `dst`, handling rare mid-transition resizes
/// safely without panicking.
fn copy_snapshot_to_buffer(snapshot: &Buffer, dst: &mut Buffer) {
    if dst.area == snapshot.area {
        dst.content.clone_from_slice(&snapshot.content);
    } else {
        let max_w = dst.area.width.min(snapshot.area.width);
        let max_h = dst.area.height.min(snapshot.area.height);
        for y in 0..max_h {
            for x in 0..max_w {
                dst[(x, y)] = snapshot[(x, y)].clone();
            }
        }
    }
}

/// Blanks a single terminal cell to a cleared space with explicit background.
#[inline]
fn clear_cell_with_bg(cell: &mut Cell, bg: Color) {
    cell.set_char(' ');
    cell.set_fg(Color::Black);
    cell.set_bg(bg);
    cell.modifier = Modifier::empty();
}

/// Allocates a buffer of size `vp` filled with cleared cells using `bg`.
fn build_cleared_buffer_with_bg(vp: Rect, bg: Color) -> Buffer {
    let mut buf = Buffer::empty(vp);
    for cell in buf.content.iter_mut() {
        clear_cell_with_bg(cell, bg);
    }
    buf
}

/// Applies one transition-in frame from `snapshot` into `dst`.
#[cfg(test)]
pub(crate) fn apply_transition_in_frame(
    effect: TransitionEffect,
    tier: ColorTier,
    snapshot: &Buffer,
    dst: &mut Buffer,
    fraction: f32,
    frame_idx: usize,
    is_final: bool,
) {
    apply_transition_in_frame_cached(
        effect, tier, snapshot, dst, fraction, frame_idx, is_final, None, None,
    );
}

/// Applies one transition-in frame using precomputed background/particles and
/// `Color::Black` as the cleared-cell background.
#[cfg_attr(not(test), allow(dead_code))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_transition_in_frame_cached(
    effect: TransitionEffect,
    tier: ColorTier,
    snapshot: &Buffer,
    dst: &mut Buffer,
    fraction: f32,
    frame_idx: usize,
    is_final: bool,
    cached_black_bg: Option<&Buffer>,
    cached_particles: Option<&[ModalParticle]>,
) {
    apply_transition_in_frame_with_bg(
        effect,
        tier,
        snapshot,
        dst,
        fraction,
        frame_idx,
        is_final,
        Color::Black,
        cached_black_bg,
        cached_particles,
    );
}

/// Applies one transition-in frame using an explicit `clear_bg` (`Color::Reset`
/// when wallpaper is active, `Color::Black` otherwise).
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_transition_in_frame_with_bg(
    effect: TransitionEffect,
    tier: ColorTier,
    snapshot: &Buffer,
    dst: &mut Buffer,
    fraction: f32,
    frame_idx: usize,
    is_final: bool,
    clear_bg: Color,
    cached_black_bg: Option<&Buffer>,
    cached_particles: Option<&[ModalParticle]>,
) {
    if is_final || effect == TransitionEffect::None || effect == TransitionEffect::Instant {
        copy_snapshot_to_buffer(snapshot, dst);
        return;
    }

    if !matches!(
        effect,
        TransitionEffect::Shatter
            | TransitionEffect::Vortex
            | TransitionEffect::Crt
            | TransitionEffect::Glitch
    ) {
        copy_snapshot_to_buffer(snapshot, dst);
    }

    let w = dst.area.width;
    let h = dst.area.height;
    match effect {
        TransitionEffect::None | TransitionEffect::Instant => {}
        TransitionEffect::Fade => {
            if tier == ColorTier::Color8 || tier == ColorTier::Color16 {
                let threshold = (fraction * 16.0).round() as u8;
                for y in 0..h {
                    for x in 0..w {
                        let dither = BAYER_4X4[(y % 4) as usize][(x % 4) as usize];
                        if dither >= threshold {
                            clear_cell_with_bg(&mut dst[(x, y)], clear_bg);
                        }
                    }
                }
            } else {
                for cell in dst.content.iter_mut() {
                    cell.fg = dim_color_for_tier(cell.fg, fraction, tier);
                    if cell.bg != Color::Reset {
                        cell.bg = dim_color_for_tier(cell.bg, fraction, tier);
                    }
                }
            }
        }
        TransitionEffect::Curtain => {
            let visible_width = ((w as f32) * fraction).round() as u16;
            let left_bound = (w.saturating_sub(visible_width)) / 2;
            let right_bound = left_bound + visible_width;
            for y in 0..h {
                for x in 0..w {
                    if x < left_bound || x >= right_bound {
                        clear_cell_with_bg(&mut dst[(x, y)], clear_bg);
                    }
                }
            }
        }
        TransitionEffect::Dissolve => {
            let threshold = (fraction * 16.0).round() as u8;
            for y in 0..h {
                for x in 0..w {
                    let dither = BAYER_4X4[(y % 4) as usize][(x % 4) as usize];
                    if dither >= threshold {
                        clear_cell_with_bg(&mut dst[(x, y)], clear_bg);
                    }
                }
            }
        }
        TransitionEffect::Matrix => {
            let step_seed = (frame_idx + 1) as u32;
            for x in 0..w {
                let col_offset = ((x as u32).wrapping_mul(37).wrapping_add(11) % 5) as i32;
                let lead_y = ((h as f32 + 4.0) * fraction) as i32 - col_offset;
                for y in 0..h {
                    let yi = y as i32;
                    if yi > lead_y {
                        clear_cell_with_bg(&mut dst[(x, y)], clear_bg);
                    } else if yi == lead_y || yi == lead_y - 1 {
                        let cell = &mut dst[(x, y)];
                        let seed = (x as u32)
                            .wrapping_mul(1103515245)
                            .wrapping_add((y as u32).wrapping_mul(12345))
                            .wrapping_add(step_seed);
                        let glyph = b"0123456789ABCDEF@#$%&*"[(seed % 22) as usize] as char;
                        cell.set_char(glyph);
                        cell.set_fg(if yi == lead_y {
                            Color::LightGreen
                        } else {
                            Color::Green
                        });
                        cell.set_bg(Color::Black);
                        cell.modifier = Modifier::BOLD;
                    }
                }
            }
        }
        TransitionEffect::SlideLeft => {
            let offset = ((1.0 - fraction) * w as f32).round() as u16;
            if offset > 0 {
                let snap_w = snapshot.area.width;
                let snap_h = snapshot.area.height;
                for y in 0..h {
                    for x in 0..w {
                        if x >= offset && (x - offset) < snap_w && y < snap_h {
                            dst[(x, y)] = snapshot[(x - offset, y)].clone();
                        } else {
                            clear_cell_with_bg(&mut dst[(x, y)], clear_bg);
                        }
                    }
                }
            }
        }
        TransitionEffect::SlideRight => {
            let offset = ((1.0 - fraction) * w as f32).round() as u16;
            if offset > 0 {
                let snap_w = snapshot.area.width;
                let snap_h = snapshot.area.height;
                for y in 0..h {
                    for x in 0..w {
                        if x + offset < snap_w && y < snap_h {
                            dst[(x, y)] = snapshot[(x + offset, y)].clone();
                        } else {
                            clear_cell_with_bg(&mut dst[(x, y)], clear_bg);
                        }
                    }
                }
            }
        }
        TransitionEffect::Blinds => {
            let slat_size = 4u16;
            let visible_per_slat = (slat_size as f32 * fraction).ceil() as u16;
            for y in 0..h {
                if (y % slat_size) >= visible_per_slat {
                    for x in 0..w {
                        clear_cell_with_bg(&mut dst[(x, y)], clear_bg);
                    }
                }
            }
        }
        TransitionEffect::Iris => {
            let cx = w / 2;
            let cy = h / 2;
            let rx = ((w as f32 / 2.0) * fraction).round() as u16;
            let ry = ((h as f32 / 2.0) * fraction).round() as u16;
            for y in 0..h {
                let dy = y.abs_diff(cy);
                for x in 0..w {
                    let dx = x.abs_diff(cx);
                    if dx > rx || dy > ry {
                        clear_cell_with_bg(&mut dst[(x, y)], clear_bg);
                    }
                }
            }
        }
        TransitionEffect::WipeDown => {
            let visible_height = ((h as f32) * fraction).round() as u16;
            for y in visible_height..h {
                for x in 0..w {
                    clear_cell_with_bg(&mut dst[(x, y)], clear_bg);
                }
            }
        }
        TransitionEffect::Shatter => {
            let vp = Rect::new(0, 0, w, h);
            let owned_bg;
            let black_bg = match cached_black_bg.filter(|b| b.area == vp) {
                Some(b) => b,
                None => {
                    owned_bg = build_cleared_buffer_with_bg(vp, clear_bg);
                    &owned_bg
                }
            };
            let owned_particles;
            let particles = match cached_particles {
                Some(p) => p,
                None => {
                    owned_particles = extract_modal_particles(snapshot, vp, vp);
                    &owned_particles
                }
            };
            let inv = (1.0 - fraction).clamp(0.0, 1.0);
            render_modal_shatter_frame(
                particles,
                snapshot,
                vp,
                0.75 * inv.powf(1.35),
                black_bg,
                dst,
            );
        }
        TransitionEffect::Vortex => {
            let vp = Rect::new(0, 0, w, h);
            let owned_bg;
            let black_bg = match cached_black_bg.filter(|b| b.area == vp) {
                Some(b) => b,
                None => {
                    owned_bg = build_cleared_buffer_with_bg(vp, clear_bg);
                    &owned_bg
                }
            };
            let owned_particles;
            let particles = match cached_particles {
                Some(p) => p,
                None => {
                    owned_particles = extract_modal_particles(snapshot, vp, vp);
                    &owned_particles
                }
            };
            let inv = (1.0 - fraction).clamp(0.0, 1.0);
            render_modal_vortex_frame(
                particles,
                snapshot,
                vp,
                vp,
                0.75 * inv.powf(1.35),
                black_bg,
                dst,
            );
        }
        TransitionEffect::Crt => {
            let vp = Rect::new(0, 0, w, h);
            let owned_bg;
            let black_bg = match cached_black_bg.filter(|b| b.area == vp) {
                Some(b) => b,
                None => {
                    owned_bg = build_cleared_buffer_with_bg(vp, clear_bg);
                    &owned_bg
                }
            };
            render_modal_crt_frame(snapshot, vp, vp, fraction, black_bg, dst);
        }
        TransitionEffect::Glitch => {
            let vp = Rect::new(0, 0, w, h);
            let owned_bg;
            let black_bg = match cached_black_bg.filter(|b| b.area == vp) {
                Some(b) => b,
                None => {
                    owned_bg = build_cleared_buffer_with_bg(vp, clear_bg);
                    &owned_bg
                }
            };
            render_modal_glitch_frame(snapshot, vp, vp, 1.0 - fraction, frame_idx, black_bg, dst);
        }
    }
}

/// Applies one transition-out frame from `snapshot` into `dst`.
#[cfg(test)]
pub(crate) fn apply_transition_out_frame(
    effect: TransitionEffect,
    tier: ColorTier,
    snapshot: &Buffer,
    dst: &mut Buffer,
    visible_fraction: f32,
    frame_idx: usize,
    is_final: bool,
) {
    apply_transition_out_frame_cached(
        effect,
        tier,
        snapshot,
        dst,
        visible_fraction,
        frame_idx,
        is_final,
        None,
        None,
    );
}

/// Applies one transition-out frame using precomputed background/particles and
/// `Color::Black` as the cleared-cell background.
#[cfg_attr(not(test), allow(dead_code))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_transition_out_frame_cached(
    effect: TransitionEffect,
    tier: ColorTier,
    snapshot: &Buffer,
    dst: &mut Buffer,
    visible_fraction: f32,
    frame_idx: usize,
    is_final: bool,
    cached_black_bg: Option<&Buffer>,
    cached_particles: Option<&[ModalParticle]>,
) {
    apply_transition_out_frame_with_bg(
        effect,
        tier,
        snapshot,
        dst,
        visible_fraction,
        frame_idx,
        is_final,
        Color::Black,
        cached_black_bg,
        cached_particles,
    );
}

/// Applies one transition-out frame using an explicit `clear_bg` (`Color::Reset`
/// when wallpaper is active, `Color::Black` otherwise).
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_transition_out_frame_with_bg(
    effect: TransitionEffect,
    tier: ColorTier,
    snapshot: &Buffer,
    dst: &mut Buffer,
    visible_fraction: f32,
    frame_idx: usize,
    is_final: bool,
    clear_bg: Color,
    cached_black_bg: Option<&Buffer>,
    cached_particles: Option<&[ModalParticle]>,
) {
    if is_final {
        for cell in dst.content.iter_mut() {
            clear_cell_with_bg(cell, clear_bg);
        }
        return;
    }

    if !matches!(
        effect,
        TransitionEffect::Shatter
            | TransitionEffect::Vortex
            | TransitionEffect::Crt
            | TransitionEffect::Glitch
    ) {
        copy_snapshot_to_buffer(snapshot, dst);
    }
    let w = dst.area.width;
    let h = dst.area.height;
    match effect {
        TransitionEffect::None | TransitionEffect::Instant => {}
        TransitionEffect::Fade => {
            if tier == ColorTier::Color8 || tier == ColorTier::Color16 {
                let threshold = (visible_fraction * 16.0).round() as u8;
                for y in 0..h {
                    for x in 0..w {
                        let dither = BAYER_4X4[(y % 4) as usize][(x % 4) as usize];
                        if dither >= threshold {
                            clear_cell_with_bg(&mut dst[(x, y)], clear_bg);
                        }
                    }
                }
            } else {
                for cell in dst.content.iter_mut() {
                    cell.fg = dim_color_for_tier(cell.fg, visible_fraction, tier);
                    if cell.bg != Color::Reset {
                        cell.bg = dim_color_for_tier(cell.bg, visible_fraction, tier);
                    }
                }
            }
        }
        TransitionEffect::Curtain => {
            let visible_width = ((w as f32) * visible_fraction).round() as u16;
            let left_bound = (w.saturating_sub(visible_width)) / 2;
            let right_bound = left_bound + visible_width;
            for y in 0..h {
                for x in 0..w {
                    if x < left_bound || x >= right_bound {
                        clear_cell_with_bg(&mut dst[(x, y)], clear_bg);
                    }
                }
            }
        }
        TransitionEffect::Dissolve => {
            let threshold = (visible_fraction * 16.0).round() as u8;
            for y in 0..h {
                for x in 0..w {
                    let dither = BAYER_4X4[(y % 4) as usize][(x % 4) as usize];
                    if dither >= threshold {
                        clear_cell_with_bg(&mut dst[(x, y)], clear_bg);
                    }
                }
            }
        }
        TransitionEffect::Matrix => {
            let progress = 1.0 - visible_fraction;
            let step_seed = (frame_idx + 1) as u32;
            for x in 0..w {
                let col_offset = ((x as u32).wrapping_mul(37).wrapping_add(11) % 5) as i32;
                let lead_y = ((h as f32 + 4.0) * progress) as i32 - col_offset;
                for y in 0..h {
                    let yi = y as i32;
                    if yi < lead_y - 1 {
                        clear_cell_with_bg(&mut dst[(x, y)], clear_bg);
                    } else if yi == lead_y || yi == lead_y - 1 {
                        let cell = &mut dst[(x, y)];
                        let seed = (x as u32)
                            .wrapping_mul(1103515245)
                            .wrapping_add((y as u32).wrapping_mul(12345))
                            .wrapping_add(step_seed);
                        let glyph = b"0123456789ABCDEF@#$%&*"[(seed % 22) as usize] as char;
                        cell.set_char(glyph);
                        cell.set_fg(Color::LightGreen);
                        cell.set_bg(Color::Black);
                        cell.modifier = Modifier::BOLD;
                    }
                }
            }
        }
        TransitionEffect::SlideLeft => {
            let shift = ((1.0 - visible_fraction) * w as f32).round() as u16;
            let snap_w = snapshot.area.width;
            let snap_h = snapshot.area.height;
            for y in 0..h {
                for x in 0..w {
                    if x + shift < snap_w && y < snap_h {
                        dst[(x, y)] = snapshot[(x + shift, y)].clone();
                    } else {
                        clear_cell_with_bg(&mut dst[(x, y)], clear_bg);
                    }
                }
            }
        }
        TransitionEffect::SlideRight => {
            let shift = ((1.0 - visible_fraction) * w as f32).round() as u16;
            let snap_w = snapshot.area.width;
            let snap_h = snapshot.area.height;
            for y in 0..h {
                for x in 0..w {
                    if x >= shift && (x - shift) < snap_w && y < snap_h {
                        dst[(x, y)] = snapshot[(x - shift, y)].clone();
                    } else {
                        clear_cell_with_bg(&mut dst[(x, y)], clear_bg);
                    }
                }
            }
        }
        TransitionEffect::Blinds => {
            let slat_size = 4u16;
            let visible_per_slat = (slat_size as f32 * visible_fraction).floor() as u16;
            for y in 0..h {
                if (y % slat_size) >= visible_per_slat {
                    for x in 0..w {
                        clear_cell_with_bg(&mut dst[(x, y)], clear_bg);
                    }
                }
            }
        }
        TransitionEffect::Iris => {
            let cx = w / 2;
            let cy = h / 2;
            let rx = ((w as f32 / 2.0) * visible_fraction).round() as u16;
            let ry = ((h as f32 / 2.0) * visible_fraction).round() as u16;
            for y in 0..h {
                let dy = y.abs_diff(cy);
                for x in 0..w {
                    let dx = x.abs_diff(cx);
                    if dx > rx || dy > ry {
                        clear_cell_with_bg(&mut dst[(x, y)], clear_bg);
                    }
                }
            }
        }
        TransitionEffect::WipeDown => {
            let visible_height = ((h as f32) * visible_fraction).round() as u16;
            for y in visible_height..h {
                for x in 0..w {
                    clear_cell_with_bg(&mut dst[(x, y)], clear_bg);
                }
            }
        }
        TransitionEffect::Shatter => {
            let vp = Rect::new(0, 0, w, h);
            let owned_bg;
            let black_bg = match cached_black_bg.filter(|b| b.area == vp) {
                Some(b) => b,
                None => {
                    owned_bg = build_cleared_buffer_with_bg(vp, clear_bg);
                    &owned_bg
                }
            };
            let owned_particles;
            let particles = match cached_particles {
                Some(p) => p,
                None => {
                    owned_particles = extract_modal_particles(snapshot, vp, vp);
                    &owned_particles
                }
            };
            let progress = (1.0 - visible_fraction).clamp(0.0, 1.0);
            render_modal_shatter_frame(particles, snapshot, vp, progress, black_bg, dst);
        }
        TransitionEffect::Vortex => {
            let vp = Rect::new(0, 0, w, h);
            let owned_bg;
            let black_bg = match cached_black_bg.filter(|b| b.area == vp) {
                Some(b) => b,
                None => {
                    owned_bg = build_cleared_buffer_with_bg(vp, clear_bg);
                    &owned_bg
                }
            };
            let owned_particles;
            let particles = match cached_particles {
                Some(p) => p,
                None => {
                    owned_particles = extract_modal_particles(snapshot, vp, vp);
                    &owned_particles
                }
            };
            let progress = (1.0 - visible_fraction).clamp(0.0, 1.0);
            render_modal_vortex_frame(particles, snapshot, vp, vp, progress, black_bg, dst);
        }
        TransitionEffect::Crt => {
            let vp = Rect::new(0, 0, w, h);
            let owned_bg;
            let black_bg = match cached_black_bg.filter(|b| b.area == vp) {
                Some(b) => b,
                None => {
                    owned_bg = build_cleared_buffer_with_bg(vp, clear_bg);
                    &owned_bg
                }
            };
            render_modal_crt_frame(snapshot, vp, vp, visible_fraction, black_bg, dst);
        }
        TransitionEffect::Glitch => {
            let vp = Rect::new(0, 0, w, h);
            let owned_bg;
            let black_bg = match cached_black_bg.filter(|b| b.area == vp) {
                Some(b) => b,
                None => {
                    owned_bg = build_cleared_buffer_with_bg(vp, clear_bg);
                    &owned_bg
                }
            };
            render_modal_glitch_frame(
                snapshot,
                vp,
                vp,
                1.0 - visible_fraction,
                frame_idx,
                black_bg,
                dst,
            );
        }
    }
}

impl Drop for TerminalGuard {
    /// Restores terminal raw mode, cursor visibility, and alternate screen.
    fn drop(&mut self) {
        crate::tty_mouse::release();
        crate::tty_mouse::set_framebuffer_active(false);
        if let Some(ref mut kw) = self.kitty_wallpaper {
            kw.clear(self.terminal.backend_mut());
        }
        let had_fb = self.fb_device.is_some();
        if let Some(ref mut fb) = self.fb_device {
            fb.clear(0, 0, 0);
        }
        self.suppress_stdout.store(false, Ordering::Relaxed);
        if had_fb {
            let _ = self.terminal.backend_mut().write_all(b"\x1b[?0c");
        }

        disable_keyboard_enhancement(self.terminal.backend_mut(), self.keyboard_enhanced);
        self.keyboard_enhanced = false;

        if self.keep_alt_on_drop {
            let _ = execute!(
                self.terminal.backend_mut(),
                DisableBracketedPaste,
                DisableMouseCapture
            );
        } else {
            pop_window_title(self.terminal.backend_mut());
            let _ = execute!(
                self.terminal.backend_mut(),
                LeaveAlternateScreen,
                DisableBracketedPaste,
                DisableMouseCapture,
                Show
            );
        }
        let _ = self.terminal.backend_mut().flush();
        let _ = disable_raw_mode();

        if !self.keep_alt_on_drop {
            ensure_terminal_sane();
        }
    }
}

/// Restores canonical cooked mode, ensuring character echo, line-buffering,
/// signal processing, and newline translations are enabled.
#[cfg(unix)]
pub fn ensure_terminal_sane() {
    let fds = [libc::STDIN_FILENO, libc::STDOUT_FILENO, libc::STDERR_FILENO];
    for &fd in &fds {
        if unsafe { libc::isatty(fd) } == 1 {
            unsafe {
                let mut termios = std::mem::zeroed::<libc::termios>();
                if libc::tcgetattr(fd, &mut termios) == 0 {
                    termios.c_lflag |=
                        libc::ECHO | libc::ICANON | libc::ISIG | libc::ECHOE | libc::ECHOK;
                    termios.c_iflag |= libc::ICRNL;
                    termios.c_iflag &= !(libc::IGNCR | libc::INLCR);
                    termios.c_oflag |= libc::OPOST | libc::ONLCR;
                    let _ = libc::tcsetattr(fd, libc::TCSADRAIN, &termios);
                }
            }
        }
    }
    let mut reset_written = false;
    if let Ok(mut dev_tty) = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/tty")
    {
        use std::os::unix::io::AsRawFd;
        let fd = dev_tty.as_raw_fd();
        unsafe {
            let mut termios = std::mem::zeroed::<libc::termios>();
            if libc::tcgetattr(fd, &mut termios) == 0 {
                termios.c_lflag |=
                    libc::ECHO | libc::ICANON | libc::ISIG | libc::ECHOE | libc::ECHOK;
                termios.c_iflag |= libc::ICRNL;
                termios.c_iflag &= !(libc::IGNCR | libc::INLCR);
                termios.c_oflag |= libc::OPOST | libc::ONLCR;
                let _ = libc::tcsetattr(fd, libc::TCSADRAIN, &termios);
            }
        }
        let _ = dev_tty.write_all(b"\x1b[?2004l\x1b[<1u\x1b[>4;0m");
        let _ = dev_tty.flush();
        reset_written = true;
    }
    if !reset_written && unsafe { libc::isatty(libc::STDOUT_FILENO) } == 1 {
        let _ = io::stdout().write_all(b"\x1b[?2004l\x1b[<1u\x1b[>4;0m");
        let _ = io::stdout().flush();
    }
}

/// No-op fallback for non-unix targets.
#[cfg(not(unix))]
pub fn ensure_terminal_sane() {}

/// Opens a tool's Markdown manual (`assets/docs/<doc_filename>`) in `bmpager`
/// with `--markdown` and `--remote-images` enabled, suspending and resuming the
/// parent TUI cleanly via [`TerminalGuard::suspend_keep_alt`].
///
/// - When the documentation file exists on disk for the active runtime path mode
///   (`--repo`, `--local`, or standard), passes its real path directly so relative
///   Markdown links and images resolve natively.
/// - When no on-disk file is present (e.g. `--no-config`), writes the compile-time
///   embedded Markdown manual to a temporary file (`0600` on Unix), passes
///   `--no-file`, and removes the temp file after `bmpager` exits.
///
/// Returns `true` if `bmpager` launched and exited cleanly, or `false` if launching
/// `bmpager` failed (allowing callers to fall back to an inline modal).
pub fn open_tool_doc_in_bmpager(
    guard: &mut TerminalGuard,
    doc_filename: &str,
    active_theme: Option<&str>,
) -> bool {
    let pager_bin = bashmenu_core::locate_companion_tool("bmpager");
    let theme_arg = active_theme.map(str::trim).filter(|s| !s.is_empty());
    if let Some(doc_path) = bashmenu_core::resolve_tool_doc_path(doc_filename) {
        return guard
            .suspend_keep_alt(|| {
                let mut cmd = std::process::Command::new(&pager_bin);
                bashmenu_core::apply_runtime_mode_args(&mut cmd);
                cmd.arg("--markdown").arg("--remote-images");
                if let Some(theme) = theme_arg {
                    cmd.arg("--theme").arg(theme);
                }
                cmd.arg(&doc_path);
                let ok = cmd.status().is_ok();
                Ok(ok)
            })
            .unwrap_or(false);
    }

    // Fallback (e.g. --no-config): materialize embedded doc into a temporary file
    let content = bashmenu_core::load_tool_doc_markdown(doc_filename);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let safe_name = doc_filename.replace(['/', '\\'], "_");
    let temp_path = std::env::temp_dir().join(format!(
        "bashmenu_doc_{}_{}_{}",
        std::process::id(),
        stamp,
        safe_name
    ));
    let write_ok = {
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&temp_path)
                .and_then(|mut f| f.write_all(content.as_bytes()))
                .is_ok()
        }
        #[cfg(not(unix))]
        {
            std::fs::write(&temp_path, content.as_bytes()).is_ok()
        }
    };
    if !write_ok {
        return false;
    }

    let launched = guard
        .suspend_keep_alt(|| {
            let mut cmd = std::process::Command::new(&pager_bin);
            bashmenu_core::apply_runtime_mode_args(&mut cmd);
            cmd.arg("--markdown")
                .arg("--remote-images")
                .arg("--no-file");
            if let Some(theme) = theme_arg {
                cmd.arg("--theme").arg(theme);
            }
            cmd.arg(&temp_path);
            let ok = cmd.status().is_ok();
            Ok(ok)
        })
        .unwrap_or(false);
    let _ = std::fs::remove_file(&temp_path);
    launched
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_capture_snapshot_invokes_callback_once_and_preserves_cells() {
        let mut calls = 0usize;
        let snapshot = capture_snapshot(20, 6, |f| {
            calls += 1;
            let buf = f.buffer_mut();
            buf[(2, 1)].set_char('X').set_fg(Color::Rgb(120, 180, 240));
        });

        assert_eq!(calls, 1);
        assert_eq!(snapshot.area, Rect::new(0, 0, 20, 6));
        assert_eq!(snapshot[(2, 1)].symbol(), "X");
        assert_eq!(snapshot[(2, 1)].fg, Color::Rgb(120, 180, 240));
    }

    #[test]
    fn test_keyboard_enhancement_push_and_pop_sequences() {
        let mut buf: Vec<u8> = Vec::new();
        let pushed = enable_keyboard_enhancement(&mut buf);
        let enabled = String::from_utf8_lossy(&buf).into_owned();
        if pushed {
            assert!(
                enabled.contains("\x1b[>1u"),
                "expected Kitty DISAMBIGUATE_ESCAPE_CODES sequence, got {enabled:?}"
            );
        }
        #[cfg(unix)]
        assert!(
            enabled.contains("\x1b[>4;1m"),
            "expected xterm modifyOtherKeys=1 sequence, got {enabled:?}"
        );

        buf.clear();
        disable_keyboard_enhancement(&mut buf, pushed);
        let disabled = String::from_utf8_lossy(&buf).into_owned();
        if pushed {
            assert!(
                disabled.contains("\x1b[<1u"),
                "expected Kitty PopKeyboardEnhancementFlags sequence, got {disabled:?}"
            );
        }
        #[cfg(unix)]
        assert!(
            disabled.contains("\x1b[>4;0m"),
            "expected xterm modifyOtherKeys=0 reset sequence, got {disabled:?}"
        );
    }

    #[test]
    fn test_apply_transition_in_and_out_frames_all_effects() {
        let snapshot = capture_snapshot(16, 8, |f| {
            let buf = f.buffer_mut();
            for y in 0..8 {
                for x in 0..16 {
                    buf[(x, y)]
                        .set_char('#')
                        .set_fg(Color::Rgb(200, 100, 50))
                        .set_bg(Color::Rgb(20, 30, 40));
                }
            }
        });

        let effects = [
            TransitionEffect::Fade,
            TransitionEffect::Curtain,
            TransitionEffect::Dissolve,
            TransitionEffect::Matrix,
            TransitionEffect::SlideLeft,
            TransitionEffect::SlideRight,
            TransitionEffect::Blinds,
            TransitionEffect::Iris,
            TransitionEffect::WipeDown,
            TransitionEffect::Shatter,
            TransitionEffect::Vortex,
            TransitionEffect::Crt,
            TransitionEffect::Glitch,
        ];

        for effect in effects {
            let mut dst = Buffer::empty(snapshot.area);
            // Mid-frame transition-in
            apply_transition_in_frame(
                effect,
                ColorTier::TrueColor,
                &snapshot,
                &mut dst,
                0.5,
                2,
                false,
            );
            // Final transition-in must match snapshot identically
            apply_transition_in_frame(
                effect,
                ColorTier::TrueColor,
                &snapshot,
                &mut dst,
                1.0,
                5,
                true,
            );
            assert_eq!(
                dst.content, snapshot.content,
                "final in-frame mismatch for {effect:?}"
            );

            // Mid-frame transition-out
            apply_transition_out_frame(
                effect,
                ColorTier::TrueColor,
                &snapshot,
                &mut dst,
                0.5,
                2,
                false,
            );
            // Final transition-out must blank all cells to black space
            apply_transition_out_frame(
                effect,
                ColorTier::TrueColor,
                &snapshot,
                &mut dst,
                0.0,
                5,
                true,
            );
            assert!(
                dst.content
                    .iter()
                    .all(|c| c.symbol() == " " && c.fg == Color::Black && c.bg == Color::Black),
                "final out-frame must be black for {effect:?}"
            );
        }

        // Mid-transition resize safety (different destination dimensions must not panic)
        let mut resized = Buffer::empty(Rect::new(0, 0, 10, 4));
        apply_transition_in_frame(
            TransitionEffect::SlideLeft,
            ColorTier::TrueColor,
            &snapshot,
            &mut resized,
            0.5,
            1,
            false,
        );
        assert_eq!(resized.area, Rect::new(0, 0, 10, 4));
    }

    #[test]
    fn test_runtime_window_title_and_escape_sequences() {
        let prev = bashmenu_core::get_runtime_path_mode();

        bashmenu_core::set_runtime_path_mode(bashmenu_core::RuntimePathMode::Standard);
        assert_eq!(
            runtime_window_title(),
            format!("User: {}", bashmenu_core::get_user_config_dir().display())
        );

        bashmenu_core::set_runtime_path_mode(bashmenu_core::RuntimePathMode::Local {
            config_dir: std::path::PathBuf::from("/tmp/local-cfg"),
        });
        assert_eq!(runtime_window_title(), "Local: /tmp/local-cfg");

        bashmenu_core::set_runtime_path_mode(bashmenu_core::RuntimePathMode::Repo {
            dev_dir: std::path::PathBuf::from("/home/user/bashmenu-rs"),
        });
        assert_eq!(
            runtime_window_title(),
            "REPO: /home/user/bashmenu-rs/defaults"
        );

        bashmenu_core::set_runtime_path_mode(bashmenu_core::RuntimePathMode::NoConfig {
            cwd: std::path::PathBuf::from("/tmp/scratch"),
        });
        assert_eq!(runtime_window_title(), "UNCONFIGURED - /tmp/scratch");

        bashmenu_core::set_runtime_path_mode(prev);

        let mut buf = Vec::new();
        push_window_title(&mut buf, "REPO: /home/user/bashmenu-rs/defaults");
        let pushed = String::from_utf8_lossy(&buf);
        assert!(pushed.starts_with("\x1b[22;0t"));
        assert!(pushed.contains("REPO: /home/user/bashmenu-rs/defaults"));

        let mut pop_buf = Vec::new();
        pop_window_title(&mut pop_buf);
        assert_eq!(pop_buf, b"\x1b[23;0t");
    }

    #[test]
    fn test_modal_shatter_explode_and_implode_particles() {
        let viewport = Rect::new(0, 0, 80, 24);
        let modal_rect = Rect::new(25, 8, 30, 8);
        let mut bg = Buffer::empty(viewport);
        for y in 0..viewport.height {
            for x in 0..viewport.width {
                bg[(x, y)].set_char('.');
            }
        }
        let mut modal_snap = bg.clone();
        modal_snap.set_string(
            modal_rect.x,
            modal_rect.y,
            "┌────────────────────────────┐",
            ratatui::style::Style::default(),
        );
        modal_snap.set_string(
            modal_rect.x + 2,
            modal_rect.y + 3,
            "KABOOM MODAL",
            ratatui::style::Style::default(),
        );
        modal_snap.set_string(
            modal_rect.x,
            modal_rect.y + modal_rect.height - 1,
            "└────────────────────────────┘",
            ratatui::style::Style::default(),
        );

        let particles = extract_modal_particles(&modal_snap, modal_rect, viewport);
        assert!(!particles.is_empty());

        // At spread = 0.0 (assembled), real modal characters land at their exact home cells
        let mut frame0 = Buffer::empty(viewport);
        render_modal_shatter_frame(&particles, &modal_snap, viewport, 0.0, &bg, &mut frame0);
        assert_eq!(frame0[(modal_rect.x, modal_rect.y)].symbol(), "┌");
        assert_eq!(frame0[(modal_rect.x + 2, modal_rect.y + 3)].symbol(), "K");

        // At spread = 1.0 (exploded to edges), particles have left the modal interior
        // and reached the outer viewport borders
        let mut frame_end = Buffer::empty(viewport);
        render_modal_shatter_frame(&particles, &modal_snap, viewport, 1.0, &bg, &mut frame_end);
        assert_eq!(
            frame_end[(modal_rect.x + 2, modal_rect.y + 3)].symbol(),
            "."
        );
        let edge_hits = (0..viewport.width)
            .filter(|&x| {
                frame_end[(x, 0)].symbol() != "."
                    || frame_end[(x, viewport.height - 1)].symbol() != "."
            })
            .count()
            + (0..viewport.height)
                .filter(|&y| {
                    frame_end[(0, y)].symbol() != "."
                        || frame_end[(viewport.width - 1, y)].symbol() != "."
                })
                .count();
        assert!(
            edge_hits > 0,
            "Exploded particles should reach the outer edges of the viewport"
        );

        // Verify CRT, Drop, Vortex, and Glitch modal frame renderers run cleanly
        let mut crt_beam = Buffer::empty(viewport);
        render_modal_crt_frame(&modal_snap, modal_rect, viewport, 0.25, &bg, &mut crt_beam);
        let cy = modal_rect.y + modal_rect.height / 2;
        let beam_row: String = (modal_rect.x..modal_rect.right())
            .map(|x| crt_beam[(x, cy)].symbol())
            .collect();
        assert!(
            beam_row.contains('═') || beam_row.contains('●'),
            "CRT beam phase should draw glowing scanline/dot: {beam_row:?}"
        );

        let mut drop_mid = Buffer::empty(viewport);
        render_modal_drop_frame(
            &modal_snap,
            modal_rect,
            viewport,
            0.5,
            true,
            &bg,
            &mut drop_mid,
        );
        render_modal_drop_frame(
            &modal_snap,
            modal_rect,
            viewport,
            0.5,
            false,
            &bg,
            &mut drop_mid,
        );

        let mut vortex_mid = Buffer::empty(viewport);
        render_modal_vortex_frame(
            &particles,
            &modal_snap,
            modal_rect,
            viewport,
            0.5,
            &bg,
            &mut vortex_mid,
        );

        let mut glitch_mid = Buffer::empty(viewport);
        render_modal_glitch_frame(
            &modal_snap,
            modal_rect,
            viewport,
            0.6,
            2,
            &bg,
            &mut glitch_mid,
        );
    }
}

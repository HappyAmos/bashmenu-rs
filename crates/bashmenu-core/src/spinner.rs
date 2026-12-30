//! Reusable animated loading spinner styles and frame timing engine.
//!
//! All built-in styles use monochrome Unicode or pure ASCII glyphs (no color
//! emojis) so they render cleanly across Kitty, Ghostty, SSH, and `/dev/fb0`
//! framebuffer terminals. On bare Linux virtual consoles without `/dev/fb0`
//! pixel rendering, Unicode styles automatically fall back to [`SpinnerStyle::Ascii`].

use std::sync::OnceLock;
use std::time::{Duration, Instant};
use unicode_width::UnicodeWidthStr;

/// Process-wide monotonic epoch so synchronized spinners share one timeline.
static SPINNER_EPOCH: OnceLock<Instant> = OnceLock::new();

/// Optional runtime Unicode capability detector registered by `bashmenu-tui`
/// (which tracks `/dev/fb0` framebuffer TTF state and explicit overrides).
static UNICODE_DETECTOR: OnceLock<fn() -> bool> = OnceLock::new();

/// Registers a custom runtime Unicode capability detector (used by `bashmenu-tui`
/// to account for `/dev/fb0` framebuffer TTF rendering and test overrides).
///
/// Subsequent calls after the first registration are harmless no-ops.
pub fn register_unicode_detector(detector: fn() -> bool) {
    let _ = UNICODE_DETECTOR.set(detector);
}

/// Returns whether Unicode spinner glyphs are currently enabled for this terminal.
pub fn spinner_unicode_enabled() -> bool {
    if let Some(detector) = UNICODE_DETECTOR.get() {
        return detector();
    }
    #[cfg(target_os = "linux")]
    {
        if std::env::var("TERM")
            .map(|t| t.eq_ignore_ascii_case("linux"))
            .unwrap_or(false)
        {
            return false;
        }
    }
    true
}

/// Returns the shared process-wide monotonic spinner epoch.
fn spinner_epoch() -> Instant {
    *SPINNER_EPOCH.get_or_init(Instant::now)
}

/// Supported loading spinner animation styles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SpinnerStyle {
    /// Classic 10-frame Braille dot ring (`⠋ ⠙ ⠹ ⠸ ⠼ ⠴ ⠦ ⠧ ⠇ ⠏`).
    #[default]
    Braille,
    /// Three-dot ping-pong pulse (`●○○`, `○●○`, `○○●`, `○●○`).
    Dots,
    /// Smooth 6-frame quarter-circle arc (`◜ ◠ ◝ ◞ ◡ ◟`).
    Arc,
    /// Rotating half-filled circle (`◐ ◓ ◑ ◒`).
    Quarter,
    /// Pure-ASCII bouncing bar (`[=   ]` .. `[   =]`).
    Bounce,
    /// Rotating quadrant block (`▖ ▘ ▝ ▗`).
    Blocks,
    /// Monochrome rotating quarter-dial clock (`◴ ◷ ◶ ◵`).
    Clock,
    /// Waxing and waning monochrome moon phases (`○ ◔ ◑ ◕ ● ◕ ◑ ◔`).
    Moon,
    /// Classic 4-frame ASCII spinner (`| / - \`).
    Ascii,
}

const BRAILLE_FRAMES: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
const DOTS_FRAMES: &[&str] = &["●○○", "○●○", "○○●", "○●○"];
const ARC_FRAMES: &[&str] = &["◜", "◠", "◝", "◞", "◡", "◟"];
const QUARTER_FRAMES: &[&str] = &["◐", "◓", "◑", "◒"];
const BOUNCE_FRAMES: &[&str] = &["[=   ]", "[ =  ]", "[  = ]", "[   =]", "[  = ]", "[ =  ]"];
const BLOCKS_FRAMES: &[&str] = &["▖", "▘", "▝", "▗"];
const CLOCK_FRAMES: &[&str] = &["◴", "◷", "◶", "◵"];
const MOON_FRAMES: &[&str] = &["○", "◔", "◑", "◕", "●", "◕", "◑", "◔"];
const ASCII_FRAMES: &[&str] = &["|", "/", "-", "\\"];

impl SpinnerStyle {
    /// All supported spinner styles in canonical display order.
    pub const ALL: &'static [SpinnerStyle] = &[
        SpinnerStyle::Braille,
        SpinnerStyle::Dots,
        SpinnerStyle::Arc,
        SpinnerStyle::Quarter,
        SpinnerStyle::Bounce,
        SpinnerStyle::Blocks,
        SpinnerStyle::Clock,
        SpinnerStyle::Moon,
        SpinnerStyle::Ascii,
    ];

    /// Canonical lowercase configuration names for all supported spinner styles.
    pub const VALID_NAMES: &'static [&'static str] = &[
        "braille", "dots", "arc", "quarter", "bounce", "blocks", "clock", "moon", "ascii",
    ];

    /// Parses a spinner style name (case-insensitive, trimmed) without heap allocation.
    pub fn parse(name: &str) -> Option<Self> {
        let s = name.trim();
        if s.eq_ignore_ascii_case("braille") {
            Some(Self::Braille)
        } else if s.eq_ignore_ascii_case("dots") {
            Some(Self::Dots)
        } else if s.eq_ignore_ascii_case("arc") {
            Some(Self::Arc)
        } else if s.eq_ignore_ascii_case("quarter") {
            Some(Self::Quarter)
        } else if s.eq_ignore_ascii_case("bounce") {
            Some(Self::Bounce)
        } else if s.eq_ignore_ascii_case("blocks") {
            Some(Self::Blocks)
        } else if s.eq_ignore_ascii_case("clock") {
            Some(Self::Clock)
        } else if s.eq_ignore_ascii_case("moon") {
            Some(Self::Moon)
        } else if s.eq_ignore_ascii_case("ascii") {
            Some(Self::Ascii)
        } else {
            None
        }
    }

    /// Parses an optional style name, falling back to [`SpinnerStyle::Braille`].
    pub fn parse_or_default(name: Option<&str>) -> Self {
        name.and_then(Self::parse).unwrap_or_default()
    }

    /// Returns the canonical lowercase name of this spinner style.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Braille => "braille",
            Self::Dots => "dots",
            Self::Arc => "arc",
            Self::Quarter => "quarter",
            Self::Bounce => "bounce",
            Self::Blocks => "blocks",
            Self::Clock => "clock",
            Self::Moon => "moon",
            Self::Ascii => "ascii",
        }
    }

    /// Returns `true` if all frames of this style are pure 7-bit ASCII.
    pub const fn is_ascii(self) -> bool {
        matches!(self, Self::Ascii | Self::Bounce)
    }

    /// Resolves the effective style for the current terminal's Unicode capability.
    ///
    /// Non-ASCII styles automatically downgrade to [`SpinnerStyle::Ascii`] when
    /// `unicode_ok` is `false`.
    pub const fn effective(self, unicode_ok: bool) -> Self {
        if !unicode_ok && !self.is_ascii() {
            Self::Ascii
        } else {
            self
        }
    }

    /// Returns the static frame slice for this style.
    pub const fn frames(self) -> &'static [&'static str] {
        match self {
            Self::Braille => BRAILLE_FRAMES,
            Self::Dots => DOTS_FRAMES,
            Self::Arc => ARC_FRAMES,
            Self::Quarter => QUARTER_FRAMES,
            Self::Bounce => BOUNCE_FRAMES,
            Self::Blocks => BLOCKS_FRAMES,
            Self::Clock => CLOCK_FRAMES,
            Self::Moon => MOON_FRAMES,
            Self::Ascii => ASCII_FRAMES,
        }
    }

    /// Returns the recommended frame interval in milliseconds.
    pub const fn interval_ms(self) -> u64 {
        match self {
            Self::Braille => 80,
            Self::Dots => 140,
            Self::Arc => 100,
            Self::Quarter => 120,
            Self::Bounce => 100,
            Self::Blocks => 120,
            Self::Clock => 120,
            Self::Moon => 130,
            Self::Ascii => 100,
        }
    }

    /// Returns the recommended tick [`Duration`] for this style.
    pub const fn tick_interval(self) -> Duration {
        Duration::from_millis(self.interval_ms())
    }

    /// Returns the animation frame for `elapsed_ms`, applying ASCII fallback
    /// when `unicode_ok` is `false`.
    pub fn frame_at_millis(self, elapsed_ms: u128, unicode_ok: bool) -> &'static str {
        let eff = self.effective(unicode_ok);
        let frames = eff.frames();
        let interval = eff.interval_ms().max(1) as u128;
        let idx = ((elapsed_ms / interval) % (frames.len() as u128)) as usize;
        frames[idx]
    }

    /// Returns the current synchronized frame using an explicit Unicode flag.
    pub fn current_frame_with_unicode(self, unicode_ok: bool) -> &'static str {
        let elapsed = spinner_epoch().elapsed().as_millis();
        self.frame_at_millis(elapsed, unicode_ok)
    }

    /// Returns the current synchronized frame, auto-detecting Unicode support.
    pub fn current_frame(self) -> &'static str {
        self.current_frame_with_unicode(spinner_unicode_enabled())
    }

    /// Returns the maximum display column width of this style's effective frames.
    pub fn max_display_width(self, unicode_ok: bool) -> usize {
        self.effective(unicode_ok)
            .frames()
            .iter()
            .map(|f| UnicodeWidthStr::width(*f))
            .max()
            .unwrap_or(1)
    }
}

/// Stateful animated loading spinner with an optional status label.
#[derive(Debug, Clone)]
pub struct Spinner {
    style: SpinnerStyle,
    label: String,
    started_at: Instant,
}

impl Spinner {
    /// Creates a new spinner starting at the current monotonic instant.
    pub fn new(style: SpinnerStyle, label: impl Into<String>) -> Self {
        Self {
            style,
            label: label.into(),
            started_at: Instant::now(),
        }
    }

    /// Returns the configured [`SpinnerStyle`].
    pub const fn style(&self) -> SpinnerStyle {
        self.style
    }

    /// Updates the spinner style.
    pub fn set_style(&mut self, style: SpinnerStyle) {
        self.style = style;
    }

    /// Returns the current status label.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// Updates the status label.
    pub fn set_label(&mut self, label: impl Into<String>) {
        self.label = label.into();
    }

    /// Returns the recommended tick interval for this spinner's style.
    pub const fn tick_interval(&self) -> Duration {
        self.style.tick_interval()
    }

    /// Returns the current frame using an explicit Unicode capability flag.
    pub fn frame_with_unicode(&self, unicode_ok: bool) -> &'static str {
        self.style
            .frame_at_millis(self.started_at.elapsed().as_millis(), unicode_ok)
    }

    /// Returns the current frame, auto-detecting Unicode capability.
    pub fn frame(&self) -> &'static str {
        self.frame_with_unicode(spinner_unicode_enabled())
    }

    /// Formats `"{frame} {label}"` (or `"{frame}"` if the label is empty).
    pub fn render_plain_with_unicode(&self, unicode_ok: bool) -> String {
        let frame = self.frame_with_unicode(unicode_ok);
        if self.label.is_empty() {
            frame.to_string()
        } else {
            format!("{} {}", frame, self.label)
        }
    }

    /// Formats `"{frame} {label}"` using auto-detected Unicode capability.
    pub fn render_plain(&self) -> String {
        self.render_plain_with_unicode(spinner_unicode_enabled())
    }
}

/// Sanitizes a single-line CLI spinner label by stripping control characters
/// and collapsing newlines so terminal stderr redraws never smear scrollback.
pub fn sanitize_spinner_label(raw: &str) -> String {
    raw.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(unix)]
static SPINNER_SIGNAL_RECEIVED: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

#[cfg(unix)]
extern "C" fn spinner_signal_handler(sig: libc::c_int) {
    SPINNER_SIGNAL_RECEIVED.store(sig, std::sync::atomic::Ordering::SeqCst);
}

/// POSIX RAII signal guard for headless CLI spinners (`SIGINT`, `SIGTERM`, `SIGHUP`).
///
/// Uses a process-global `AtomicI32` signal slot (intended for one active CLI
/// spinner guard per process), preserves `SIG_IGN` dispositions, and restores
/// original `sigaction` handlers on drop.
#[cfg(unix)]
pub struct SpinnerSignalGuard {
    saved: Vec<(libc::c_int, libc::sigaction)>,
}

#[cfg(unix)]
impl SpinnerSignalGuard {
    /// Installs async-signal-safe handlers for `SIGINT`, `SIGTERM`, and `SIGHUP`.
    pub fn install() -> Self {
        SPINNER_SIGNAL_RECEIVED.store(0, std::sync::atomic::Ordering::SeqCst);
        let mut saved = Vec::with_capacity(3);
        for sig in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            unsafe {
                let mut old: libc::sigaction = std::mem::zeroed();
                if libc::sigaction(sig, std::ptr::null(), &mut old) == 0
                    && old.sa_sigaction != libc::SIG_IGN
                {
                    let mut new_act: libc::sigaction = std::mem::zeroed();
                    new_act.sa_sigaction = spinner_signal_handler as *const () as usize;
                    libc::sigemptyset(&mut new_act.sa_mask);
                    new_act.sa_flags = 0;
                    if libc::sigaction(sig, &new_act, std::ptr::null_mut()) == 0 {
                        saved.push((sig, old));
                    }
                }
            }
        }
        Self { saved }
    }

    /// Returns the received signal number, or `0` if none has arrived.
    pub fn received_signal(&self) -> i32 {
        SPINNER_SIGNAL_RECEIVED.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Forwards `sig` to `pid` and polls `child.try_wait()` for up to 1 second
    /// before escalating to `SIGKILL`.
    pub fn terminate_child(child: &mut std::process::Child, sig: i32) {
        let pid = child.id() as libc::pid_t;
        if pid > 0 {
            unsafe {
                libc::kill(pid, sig);
            }
        }
        let deadline = Instant::now() + Duration::from_secs(1);
        while Instant::now() < deadline {
            if matches!(child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[cfg(unix)]
impl Drop for SpinnerSignalGuard {
    fn drop(&mut self) {
        for (sig, old) in self.saved.drain(..) {
            unsafe {
                libc::sigaction(sig, &old, std::ptr::null_mut());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_all_styles_and_roundtrip() {
        assert_eq!(SpinnerStyle::ALL.len(), SpinnerStyle::VALID_NAMES.len());
        for (&style, &name) in SpinnerStyle::ALL
            .iter()
            .zip(SpinnerStyle::VALID_NAMES.iter())
        {
            assert_eq!(style.as_str(), name);
            assert_eq!(SpinnerStyle::parse(name), Some(style));
            assert_eq!(SpinnerStyle::parse(&name.to_uppercase()), Some(style));
            assert_eq!(SpinnerStyle::parse(&format!("  {}  ", name)), Some(style));
            assert!(!style.frames().is_empty());
            assert!(style.interval_ms() >= 50);
        }
        assert_eq!(SpinnerStyle::parse("nonexistent"), None);
        assert_eq!(SpinnerStyle::parse_or_default(None), SpinnerStyle::Braille);
        assert_eq!(
            SpinnerStyle::parse_or_default(Some("invalid")),
            SpinnerStyle::Braille
        );
    }

    #[test]
    fn ascii_fallback_preserves_ascii_styles_and_downgrades_unicode() {
        for &style in SpinnerStyle::ALL {
            let eff_unicode = style.effective(true);
            assert_eq!(eff_unicode, style);

            let eff_ascii = style.effective(false);
            if style.is_ascii() {
                assert_eq!(eff_ascii, style);
            } else {
                assert_eq!(eff_ascii, SpinnerStyle::Ascii);
            }
            for frame in eff_ascii.frames() {
                assert!(frame.is_ascii(), "expected ASCII frame, got {:?}", frame);
            }
        }
    }

    #[test]
    fn frame_advances_deterministically_with_elapsed_time() {
        let style = SpinnerStyle::Clock;
        assert_eq!(style.frame_at_millis(0, true), "◴");
        assert_eq!(style.frame_at_millis(120, true), "◷");
        assert_eq!(style.frame_at_millis(240, true), "◶");
        assert_eq!(style.frame_at_millis(360, true), "◵");
        assert_eq!(style.frame_at_millis(480, true), "◴");

        // Bare TTY fallback
        assert_eq!(style.frame_at_millis(0, false), "|");
        assert_eq!(style.frame_at_millis(100, false), "/");
        assert_eq!(style.frame_at_millis(200, false), "-");
        assert_eq!(style.frame_at_millis(300, false), "\\");
    }

    #[test]
    fn spinner_render_plain_formats_with_and_without_label() {
        let mut sp = Spinner::new(SpinnerStyle::Moon, "Loading");
        let rendered = sp.render_plain_with_unicode(true);
        assert!(rendered.ends_with(" Loading"));
        assert!(SpinnerStyle::Moon
            .frames()
            .iter()
            .any(|f| rendered.starts_with(f)));

        sp.set_label("");
        let no_label = sp.render_plain_with_unicode(false);
        assert!(SpinnerStyle::Ascii.frames().contains(&no_label.as_str()));
    }

    #[test]
    fn display_width_and_synchronized_current_frame() {
        assert_eq!(SpinnerStyle::Braille.max_display_width(true), 1);
        assert_eq!(SpinnerStyle::Dots.max_display_width(true), 3);
        assert_eq!(SpinnerStyle::Bounce.max_display_width(true), 6);
        assert_eq!(SpinnerStyle::Bounce.max_display_width(false), 6);
        assert_eq!(SpinnerStyle::Dots.max_display_width(false), 1);

        let f_uni = SpinnerStyle::Arc.current_frame_with_unicode(true);
        assert!(SpinnerStyle::Arc.frames().contains(&f_uni));
        let f_asc = SpinnerStyle::Arc.current_frame_with_unicode(false);
        assert!(SpinnerStyle::Ascii.frames().contains(&f_asc));
    }
}

//! Core pager implementation, rendering loop, and interactive controller.

use crate::ansi::clip_ansi_line;
use crate::args::PagerArgs;
use crate::editor::open_editor;
use crate::help::show_help_modal;
use crate::links::{
    extract_links, find_link_at_column, open_external_url, resolve_anchor_with_map, DocumentLink,
};
use bashmenu_core::t;
use crossterm::cursor::{Hide, Show};
use crossterm::event::{
    DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyModifiers, MouseButton, MouseEvent,
    MouseEventKind,
};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use std::borrow::Cow;
use std::collections::VecDeque;
use std::io::{stdout, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// Maximum total heap memory (in bytes) retained by the navigation history
/// stack (32 MiB).
pub const MAX_HISTORY_BYTES: usize = 32 * 1024 * 1024;

/// Maximum number of entries retained in the navigation history stack.
pub const MAX_HISTORY_ENTRIES: usize = 512;

/// Snapshot stored on the in-process navigation history stack for `Backspace`.
#[derive(Debug, Clone)]
pub enum HistoryEntry {
    /// Previous scroll position within the currently open document (e.g. before
    /// an in-document `#anchor` jump).
    Anchor {
        /// 1-based top line index to restore.
        top_line: usize,
    },
    /// Lightweight reference to a file-backed document re-read from disk on
    /// `Backspace`, keeping memory usage O(1) with respect to file size.
    File {
        /// Path to the previously viewed file.
        path: PathBuf,
        /// 1-based top line index to restore.
        top_line: usize,
        /// Whether Markdown rendering was active for this document.
        markdown: bool,
        /// Whether raw-source toggle (`r`) was active.
        raw_mode: bool,
        /// Whether soft line wrapping (`w`) was active.
        wrap_text: bool,
        /// Explicit `--syntax` override active for this document, if any.
        syntax: Option<String>,
    },
    /// In-memory snapshot for non-file inputs (such as piped `<stdin>` or
    /// multi-file concatenations) that cannot be re-read from a single path.
    InMemory {
        /// Original raw document text.
        raw_content: String,
        /// Associated file path (`--file` / `--edit-target`), if any.
        associated_file: Option<PathBuf>,
        /// Original file list for status bar badge restoration.
        files: Vec<PathBuf>,
        /// Reload command (`--reload-cmd`), if any.
        reload_cmd: Option<String>,
        /// 1-based top line index to restore.
        top_line: usize,
        /// Whether Markdown rendering was active for this document.
        markdown: bool,
        /// Whether raw-source toggle (`r`) was active.
        raw_mode: bool,
        /// Whether soft line wrapping (`w`) was active.
        wrap_text: bool,
        /// Explicit `--syntax` override active for this document, if any.
        syntax: Option<String>,
    },
}

impl HistoryEntry {
    /// Returns an approximate heap memory footprint in bytes for budgeting.
    pub fn estimated_bytes(&self) -> usize {
        match self {
            Self::Anchor { .. } => std::mem::size_of::<Self>(),
            Self::File { path, syntax, .. } => {
                std::mem::size_of::<Self>()
                    + path.as_os_str().len()
                    + syntax.as_ref().map_or(0, String::len)
            }
            Self::InMemory {
                raw_content,
                associated_file,
                files,
                reload_cmd,
                syntax,
                ..
            } => {
                std::mem::size_of::<Self>()
                    + raw_content.len()
                    + associated_file.as_ref().map_or(0, |p| p.as_os_str().len())
                    + files.iter().map(|p| p.as_os_str().len()).sum::<usize>()
                    + reload_cmd.as_ref().map_or(0, String::len)
                    + syntax.as_ref().map_or(0, String::len)
            }
        }
    }
}

/// Incremental viewport-driven syntax highlighter backed by
/// `bashmenu_core::DocumentHighlighter`. Only parses up to the bottom visible
/// row so opening large source files is instantaneous.
pub struct LazySyntaxHighlighter {
    /// Active `syntect` language grammar.
    syntax: &'static bashmenu_core::syntax::SyntaxReference,
    /// Stateful incremental highlighter with checkpoint caching.
    highlighter: bashmenu_core::DocumentHighlighter,
    /// Unwrapped logical lines when `wrap_text` is enabled (`None` when
    /// `Pager::lines` itself holds the unwrapped logical lines).
    logical_lines: Option<Vec<String>>,
    /// Mapping from each wrapped display row to `(logical_row, sub_row)` when
    /// `wrap_text` is enabled.
    wrap_map: Option<Vec<(usize, usize)>>,
}

impl LazySyntaxHighlighter {
    /// Creates an unwrapped lazy highlighter operating directly on `Pager::lines`.
    pub fn new(syntax: &'static bashmenu_core::syntax::SyntaxReference) -> Self {
        Self {
            syntax,
            highlighter: bashmenu_core::DocumentHighlighter::new(syntax),
            logical_lines: None,
            wrap_map: None,
        }
    }

    /// Creates a wrapped lazy highlighter operating on `logical_lines` with a
    /// display-row-to-`(logical_row, sub_row)` map.
    pub fn new_wrapped(
        syntax: &'static bashmenu_core::syntax::SyntaxReference,
        logical_lines: Vec<String>,
        wrap_map: Vec<(usize, usize)>,
    ) -> Self {
        Self {
            syntax,
            highlighter: bashmenu_core::DocumentHighlighter::new(syntax),
            logical_lines: Some(logical_lines),
            wrap_map: Some(wrap_map),
        }
    }
}

/// Applies `syntect` `SyntaxSpan` colors from `palette` onto a single source line.
pub fn format_highlighted_line(
    line: &str,
    spans: &[bashmenu_core::SyntaxSpan],
    palette: &bashmenu_tui::ResolvedSyntaxPalette,
) -> String {
    if spans.is_empty() {
        return line.to_string();
    }
    let mut out = String::with_capacity(line.len() + spans.len() * 16);
    for sp in spans {
        let seg = &line[sp.start.min(line.len())..sp.end.min(line.len())];
        let esc = palette.ansi_escape_for_span(sp);
        if esc.is_empty() {
            out.push_str(seg);
        } else {
            out.push_str(&esc);
            out.push_str(seg);
            out.push_str("\x1b[0m");
        }
    }
    out
}

/// Soft-wraps `logical_lines` to `max_width` columns while recording the
/// `(logical_row, sub_row)` mapping for each emitted display line.
pub fn wrap_lines_with_map(
    logical_lines: &[String],
    max_width: usize,
) -> (Vec<String>, Vec<(usize, usize)>) {
    let mut display = Vec::with_capacity(logical_lines.len());
    let mut map = Vec::with_capacity(logical_lines.len());
    for (l_idx, line) in logical_lines.iter().enumerate() {
        let wrapped = crate::ansi::wrap_text_line(line, max_width);
        for (sub_idx, wline) in wrapped.into_iter().enumerate() {
            display.push(wline);
            map.push((l_idx, sub_idx));
        }
    }
    if display.is_empty() {
        display.push(String::new());
        map.push((0, 0));
    }
    (display, map)
}

/// Interactive terminal pager state machine.
pub struct Pager {
    /// Document lines with formatting codes intact (or plain lines when `lazy_syntax` is active)
    pub lines: Vec<String>,
    /// Original raw text content retained for lossless wrap toggling and resize reflow
    pub raw_content: String,
    /// Multi-frame animated GIFs anchored to line offsets in `lines`
    pub animations: Vec<crate::markdown::AnimatedImage>,
    /// Full-resolution inline PNG images rendered via Kitty Graphics Protocol
    pub kitty_images: Vec<crate::markdown::InlineKittyImage>,
    /// Set of Kitty image IDs already transmitted into Kitty's image cache
    uploaded_kitty_ids: std::collections::HashSet<u32>,
    /// Optional `TerminalGuard` active when running on a bare Linux TTY (`/dev/fb0`)
    fb_guard: Option<bashmenu_tui::TerminalGuard>,
    /// Cached pre-converted `/dev/fb0` native-format inline images `(dst_w, total_h, image)`
    fb_prepared_images:
        std::collections::HashMap<u32, (u32, u32, bashmenu_tui::PreconvertedFbImage)>,
    /// Tracks whether the previous `/dev/fb0` frame blitted an inline PNG
    fb_had_inline_image: bool,
    /// When `true`, pauses playback of all animated GIFs in the document (`p` key)
    pub animations_paused: bool,
    /// Exact anchor map (lowercased anchor ID -> 1-indexed rendered line)
    pub anchors: std::collections::HashMap<String, usize>,
    /// Active theme styles used for viewport solid background, base text, status bar, and modals
    pub theme_styles: bashmenu_tui::ResolvedThemeStyles,
    /// Active theme syntax palette used when rendering syntax-highlighted lines or Markdown
    pub syntax_palette: bashmenu_tui::ResolvedSyntaxPalette,
    /// Optional viewport-lazy syntax highlighter for non-Markdown / raw-mode documents
    pub lazy_syntax: Option<LazySyntaxHighlighter>,
    /// When `true`, bypasses active content renderers (e.g. Markdown) to show raw source text
    pub raw_mode: bool,
    /// 1-based index of the line currently at the top of the viewport
    pub top_line: usize,
    /// Total count of document lines
    pub total: usize,
    /// Command-line configuration and runtime flags
    pub args: PagerArgs,
    /// Target file path being paged, if backed by disk
    pub target_file: Option<PathBuf>,
    /// Last search query string
    pub last_search: String,
    /// Status bar notification message
    pub message: String,
    /// Terminal column width
    pub cols: usize,
    /// Terminal row height
    pub rows: usize,
    /// Number of document lines visible in a single screen page
    pub page_rows: usize,
    /// Navigation history stack for in-place `Backspace` back navigation
    pub history: VecDeque<HistoryEntry>,
    /// Running sum of `estimated_bytes()` across entries in `history`
    history_bytes: usize,
    /// Maximum heap memory budget in bytes for `history`
    history_byte_limit: usize,
}

/// RAII guard ensuring terminal raw mode and alternate screen are restored
/// on drop.
struct PagerTerminalGuard {
    keep_alt: bool,
    restore_title: bool,
}

impl Drop for PagerTerminalGuard {
    fn drop(&mut self) {
        let mut out = stdout();
        if bashmenu_tui::supports_kitty_graphics() {
            let _ = out.write_all(bashmenu_tui::kitty_free_all_images_sequence());
        }
        let _ = execute!(out, DisableMouseCapture);
        if self.restore_title {
            bashmenu_tui::pop_window_title(&mut out);
        }
        if !self.keep_alt {
            let _ = execute!(out, Show, LeaveAlternateScreen);
        }
        let _ = disable_raw_mode();
        let _ = out.flush();
        #[cfg(unix)]
        bashmenu_tui::ensure_terminal_sane();
    }
}

impl Drop for Pager {
    fn drop(&mut self) {
        for anim in &self.animations {
            anim.cancel_pending();
        }
    }
}

impl Pager {
    /// Initializes a new interactive pager with document lines and configuration arguments.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn new(lines: Vec<String>, args: PagerArgs) -> Self {
        let raw_content = lines.join("\n");
        Self::new_with_raw(lines, raw_content, args)
    }

    /// Initializes a new interactive pager with pre-split display lines and the
    /// original raw document string, avoiding a redundant `lines.join("\n")` copy.
    pub fn new_with_raw(lines: Vec<String>, raw_content: String, args: PagerArgs) -> Self {
        let total = lines.len();
        let target_file = if !args.files.is_empty() {
            Some(args.files[0].clone())
        } else {
            args.associated_file.clone()
        };

        let mut pager = Self {
            lines,
            raw_content,
            animations: Vec::new(),
            kitty_images: Vec::new(),
            uploaded_kitty_ids: std::collections::HashSet::new(),
            fb_guard: None,
            fb_prepared_images: std::collections::HashMap::new(),
            fb_had_inline_image: false,
            animations_paused: false,
            anchors: std::collections::HashMap::new(),
            theme_styles: bashmenu_tui::ResolvedThemeStyles::builtin_default(),
            syntax_palette: bashmenu_tui::ResolvedSyntaxPalette::default(),
            lazy_syntax: None,
            raw_mode: false,
            top_line: 1,
            total,
            args,
            target_file,
            last_search: String::new(),
            message: String::new(),
            cols: 80,
            rows: 24,
            page_rows: 23,
            history: VecDeque::new(),
            history_bytes: 0,
            history_byte_limit: MAX_HISTORY_BYTES,
        };

        pager.resolve_start();
        pager.clamp_top();
        pager
    }

    /// Attaches the original unformatted raw content so toggling wrap (`w`) or
    /// resizing the terminal reflows text losslessly.
    #[allow(dead_code)]
    pub fn with_raw_content(mut self, raw_content: String) -> Self {
        self.raw_content = raw_content;
        self
    }

    /// Attaches the active theme styles used for viewport solid background,
    /// base text foreground, status bar, search prompt, and modals.
    pub fn with_theme_styles(mut self, styles: bashmenu_tui::ResolvedThemeStyles) -> Self {
        self.theme_styles = styles;
        self
    }

    /// Attaches the active theme syntax palette so resize/raw-toggle reflows
    /// preserve themed Markdown code highlighting.
    pub fn with_syntax_palette(mut self, palette: bashmenu_tui::ResolvedSyntaxPalette) -> Self {
        self.syntax_palette = palette;
        self
    }

    /// Attaches a viewport-lazy `DocumentHighlighter` for incremental syntax
    /// highlighting on visible lines.
    pub fn with_lazy_syntax(mut self, lazy: Option<LazySyntaxHighlighter>) -> Self {
        self.lazy_syntax = lazy;
        self
    }

    /// Sets the initial terminal column width used when pre-wrapping `lines`
    /// in `main`, so `run()` can detect and reflow if actual TTY size differs.
    pub fn with_initial_cols(mut self, cols: usize) -> Self {
        self.cols = cols.clamp(20, 500);
        self
    }

    /// Attaches decoded animated GIF metadata for viewport-aware playback.
    pub fn with_animations(mut self, animations: Vec<crate::markdown::AnimatedImage>) -> Self {
        self.animations = animations;
        self
    }

    /// Attaches full-resolution Kitty Graphics Protocol inline PNG images to this pager.
    pub fn with_kitty_images(
        mut self,
        kitty_images: Vec<crate::markdown::InlineKittyImage>,
    ) -> Self {
        self.kitty_images = kitty_images;
        self
    }

    /// Attaches exact rendered anchor targets (`<a id>`, `{#short-id}`, slugs).
    pub fn with_anchors(mut self, anchors: std::collections::HashMap<String, usize>) -> Self {
        self.anchors = anchors;
        self
    }

    /// Toggles pause/play for all animated GIFs in the current document (`p`).
    pub fn toggle_animations_paused(&mut self) {
        if self.animations.is_empty() {
            self.message = "No animations in document".to_string();
            return;
        }
        self.animations_paused = !self.animations_paused;
        if self.animations_paused {
            self.message = "Animations paused (press 'p' to resume)".to_string();
        } else {
            let now = Instant::now();
            for anim in &mut self.animations {
                anim.next_tick = now;
            }
            self.message = "Animations resumed".to_string();
        }
    }

    /// Returns the shortest wait duration until the next visible animated GIF
    /// frame should advance (or pending background frames should be polled), or
    /// `None` if no animations are currently visible or playback is paused.
    fn next_animation_timeout(&self) -> Option<Duration> {
        if self.animations.is_empty() || self.animations_paused {
            return None;
        }
        let view_start = self.top_line.saturating_sub(1);
        let view_end = view_start + self.page_rows;
        let now = Instant::now();
        let mut earliest: Option<Duration> = None;
        for anim in &self.animations {
            let h = anim.frames.first().map(|(l, _)| l.len()).unwrap_or(0);
            if h == 0 {
                continue;
            }
            let anim_end = anim.start_line + h;
            if anim.start_line < view_end && anim_end > view_start {
                let wait = if anim.pending.is_some() {
                    Duration::from_millis(50)
                } else if anim.frames.len() > 1 {
                    anim.next_tick.saturating_duration_since(now)
                } else {
                    continue;
                };
                earliest = Some(match earliest {
                    Some(cur) => cur.min(wait),
                    None => wait,
                });
            }
        }
        earliest
    }

    /// Advances any visible animated GIF whose frame deadline has elapsed,
    /// swapping its pre-rendered lines in place. Returns `true` if any frame changed.
    pub fn tick_animations(&mut self) -> bool {
        if self.animations.is_empty() || self.animations_paused {
            return false;
        }
        let view_start = self.top_line.saturating_sub(1);
        let view_end = view_start + self.page_rows;
        let now = Instant::now();
        let mut changed = false;

        for anim in &mut self.animations {
            let arrived = anim.poll_pending();
            if arrived {
                anim.next_tick = now;
            }
            if anim.frames.len() <= 1 {
                continue;
            }
            let h = anim.frames[0].0.len();
            let anim_end = anim.start_line + h;
            if anim.start_line < view_end && anim_end > view_start && now >= anim.next_tick {
                anim.current_frame = (anim.current_frame + 1) % anim.frames.len();
                let (ref frame_lines, delay) = anim.frames[anim.current_frame];
                for (offset, line) in frame_lines.iter().enumerate() {
                    if let Some(slot) = self.lines.get_mut(anim.start_line + offset) {
                        *slot = line.clone();
                    }
                }
                anim.next_tick = now + delay;
                changed = true;
            }
        }
        changed
    }

    /// Rebuilds display `lines` from `raw_content` using the current wrap/markdown
    /// mode and terminal width, clamping `top_line` safely.
    pub fn rebuild_lines(&mut self) {
        for anim in &self.animations {
            anim.cancel_pending();
        }
        let width = self.cols.clamp(20, 500);
        let source_path = self
            .args
            .associated_file
            .as_deref()
            .or_else(|| self.args.files.first().map(PathBuf::as_path));
        let md_base_dir = self.args.base_dir.clone().or_else(|| {
            source_path
                .and_then(|p| p.parent())
                .filter(|p| !p.as_os_str().is_empty())
                .map(Path::to_path_buf)
        });

        if !self.uploaded_kitty_ids.is_empty() {
            let _ = stdout().write_all(bashmenu_tui::kitty_free_all_images_sequence());
            let _ = stdout().flush();
            self.uploaded_kitty_ids.clear();
        }
        self.fb_prepared_images.clear();
        if self.args.markdown && !self.raw_mode {
            self.lazy_syntax = None;
            let rendered = crate::markdown::render_markdown_themed_with_gif_mode(
                &self.raw_content,
                width,
                md_base_dir.as_deref(),
                !self.args.strip_colors,
                self.args.remote_images,
                &self.syntax_palette,
                !self.args.no_syntax && !self.args.strip_colors,
                crate::markdown::GifDecodeMode::BackgroundStream,
            );
            self.animations = rendered.animations;
            self.kitty_images = rendered.kitty_images;
            self.anchors = rendered.anchors;
            let mut rebuilt: Vec<String> = rendered.text.lines().map(|s| s.to_string()).collect();
            if rebuilt.len() > self.args.max_lines {
                rebuilt.truncate(self.args.max_lines);
            }
            self.lines = rebuilt;
        } else {
            self.animations.clear();
            self.kitty_images.clear();
            self.fb_prepared_images.clear();
            self.anchors.clear();
            let can_highlight = !self.args.no_syntax
                && !self.args.strip_colors
                && (self.args.syntax.is_some() || !self.raw_content.contains('\x1b'));
            let detected_syntax = if can_highlight {
                self.lazy_syntax
                    .as_ref()
                    .map(|l| l.syntax)
                    .or_else(|| {
                        bashmenu_core::detect_syntax(
                            source_path,
                            self.raw_content.lines().next(),
                            self.args.syntax.as_deref(),
                        )
                    })
                    // Never auto-format Markdown files unless `--markdown` (or explicit `--syntax`) was passed
                    .filter(|syn| {
                        self.args.syntax.is_some() || !syn.name.eq_ignore_ascii_case("markdown")
                    })
            } else {
                None
            };

            if self.args.wrap_text {
                if let Some(syn) = detected_syntax {
                    let logical_lines: Vec<String> =
                        self.raw_content.lines().map(|s| s.to_string()).collect();
                    let (mut display, mut wrap_map) = wrap_lines_with_map(&logical_lines, width);
                    if display.len() > self.args.max_lines {
                        display.truncate(self.args.max_lines);
                        wrap_map.truncate(self.args.max_lines);
                    }
                    self.lines = display;
                    self.lazy_syntax = Some(LazySyntaxHighlighter::new_wrapped(
                        syn,
                        logical_lines,
                        wrap_map,
                    ));
                } else {
                    self.lazy_syntax = None;
                    let mut rebuilt = crate::ansi::wrap_text_content(&self.raw_content, width);
                    if rebuilt.len() > self.args.max_lines {
                        rebuilt.truncate(self.args.max_lines);
                    }
                    self.lines = rebuilt;
                }
            } else {
                let mut rebuilt: Vec<String> =
                    self.raw_content.lines().map(|s| s.to_string()).collect();
                if rebuilt.len() > self.args.max_lines {
                    rebuilt.truncate(self.args.max_lines);
                }
                self.lines = rebuilt;
                self.lazy_syntax = detected_syntax.map(LazySyntaxHighlighter::new);
            }
        }
        self.total = self.lines.len();
        self.clamp_top();
    }

    /// Returns `true` if a content renderer (such as Markdown) is configured.
    pub fn has_renderer(&self) -> bool {
        self.args.markdown
    }

    /// Toggles between rendered view and raw source text (`r` / `R`).
    pub fn toggle_raw(&mut self) {
        if !self.has_renderer() {
            self.message = t!("bmpager.raw_already");
            return;
        }
        self.raw_mode = !self.raw_mode;
        self.rebuild_lines();
        self.message = if self.raw_mode {
            t!("bmpager.raw_on")
        } else {
            t!("bmpager.raw_off")
        };
    }

    /// Toggles soft line wrapping (`w` / `W`) for plain and ANSI text documents.
    pub fn toggle_wrap(&mut self) {
        if self.has_renderer() && !self.raw_mode {
            self.message = t!("bmpager.wrap_markdown_always");
            return;
        }
        self.args.wrap_text = !self.args.wrap_text;
        self.rebuild_lines();
        self.message = if self.args.wrap_text {
            t!("bmpager.wrap_on")
        } else {
            t!("bmpager.wrap_off")
        };
    }

    /// Resolves starting line position from CLI arguments (`+N` or `+/PATTERN`).
    fn resolve_start(&mut self) {
        if let Some(line) = self.args.start_line {
            self.top_line = line.max(1);
        } else if let Some(ref pat) = self.args.start_pattern {
            let pat_lower = pat.to_lowercase();
            let mut found = None;
            for (idx, line) in self.lines.iter().enumerate() {
                if crate::ansi::strip_ansi(line)
                    .to_lowercase()
                    .contains(&pat_lower)
                {
                    found = Some(idx + 1);
                    break;
                }
            }
            if let Some(line) = found {
                self.top_line = line;
            } else {
                self.message = t!("bmpager.pattern_not_found", pattern => pat);
            }
        }
    }

    /// Clamps top visible line index within valid document bounds (1..=total).
    pub fn clamp_top(&mut self) {
        let max = self.total.max(1);
        if self.top_line < 1 {
            self.top_line = 1;
        }
        if self.top_line > max {
            self.top_line = max;
        }
    }

    /// Queries terminal column and row dimensions via crossterm.
    fn query_size(&mut self) {
        let (w, h) = crossterm::terminal::size().unwrap_or((80, 24));
        self.cols = (w as usize).max(20);
        self.rows = (h as usize).max(3);
        self.page_rows = self.rows.saturating_sub(1).max(1);
    }

    /// Reads the next terminal event, retrying transparently on `EINTR`.
    fn read_event_retry() -> std::io::Result<Event> {
        loop {
            match bashmenu_tui::read_event() {
                Ok(ev) => return Ok(ev),
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(err) => return Err(err),
            }
        }
    }

    /// Polls for a pending terminal event, retrying transparently on `EINTR`.
    fn poll_event_retry(timeout: Duration) -> std::io::Result<bool> {
        loop {
            match bashmenu_tui::poll_event(timeout) {
                Ok(ready) => return Ok(ready),
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(err) => return Err(err),
            }
        }
    }

    /// Handles mouse wheel scrolling and left-clicking hyperlinks.
    /// Returns `true` if the viewport or status message changed.
    pub fn handle_mouse(&mut self, mouse: MouseEvent) -> bool {
        const WHEEL_STEP: usize = 3;
        match mouse.kind {
            MouseEventKind::ScrollUp => {
                let before = self.top_line;
                self.top_line = self.top_line.saturating_sub(WHEEL_STEP);
                self.clamp_top();
                self.top_line != before
            }
            MouseEventKind::ScrollDown => {
                let before = self.top_line;
                let max_wheel = self
                    .total
                    .saturating_sub(self.page_rows)
                    .saturating_add(1)
                    .max(1);
                if self.top_line < max_wheel {
                    self.top_line = self.top_line.saturating_add(WHEEL_STEP).min(max_wheel);
                }
                self.clamp_top();
                self.top_line != before
            }
            MouseEventKind::Down(MouseButton::Left) => {
                let row = mouse.row as usize;
                if row >= self.page_rows {
                    return false;
                }
                let line_no = self.top_line.saturating_add(row);
                if line_no == 0 || line_no > self.total {
                    return false;
                }
                let clicked_link = self
                    .lines
                    .get(line_no - 1)
                    .and_then(|line| find_link_at_column(line, line_no, mouse.column as usize));
                if let Some(link) = clicked_link {
                    self.follow_link(&link);
                    return true;
                }
                false
            }
            MouseEventKind::Moved => self.fb_guard.is_some(),
            _ => false,
        }
    }

    /// Handles a terminal resize, skipping expensive Markdown/wrap reflows when
    /// the column width did not actually change. Returns `true` if `rebuild_lines`
    /// was triggered.
    pub fn handle_resize_to(&mut self, new_cols: usize, new_rows: usize) -> bool {
        let old_cols = self.cols;
        self.cols = new_cols.max(20);
        self.rows = new_rows.max(3);
        self.page_rows = self.rows.saturating_sub(1).max(1);
        let width_changed = self.cols != old_cols;
        if width_changed && (self.args.wrap_text || self.args.markdown) {
            self.rebuild_lines();
            true
        } else {
            self.clamp_top();
            false
        }
    }

    /// Runs the interactive pager event loop until the user exits.
    pub fn run(&mut self) -> anyhow::Result<()> {
        let unicode_before = bashmenu_tui::unicode_fonts_enabled();
        let use_fb = std::env::var("BASHMENU_FB_DISABLE").as_deref() != Ok("1")
            && bashmenu_tui::is_linux_console()
            && bashmenu_tui::is_framebuffer_available();

        let _legacy_guards = if use_fb {
            let mut tg = bashmenu_tui::TerminalGuard::init()?;
            tg.set_default_bg(self.theme_styles.background);
            if let Some(fb) = tg.framebuffer_mut() {
                let cfg_path = bashmenu_core::get_user_config_dir().join("bashmenu.yml");
                if let Ok(cfg) = bashmenu_core::load_config(&cfg_path) {
                    fb.set_font(cfg.settings.framebuffer_font.as_deref());
                }
            }
            self.fb_guard = Some(tg);
            None
        } else {
            let keep_alt = std::env::var("BASHMENU_CHILD_ALT").as_deref() == Ok("1");
            let window_title = bashmenu_tui::runtime_window_title();
            enable_raw_mode()?;
            let mut out = stdout();
            if keep_alt {
                execute!(out, EnableMouseCapture, Hide)?;
                bashmenu_tui::set_window_title(&mut out, &window_title);
            } else {
                execute!(out, EnterAlternateScreen, EnableMouseCapture, Hide)?;
                bashmenu_tui::push_window_title(&mut out, &window_title);
            }
            out.flush()?;
            Some((
                PagerTerminalGuard {
                    keep_alt,
                    restore_title: !keep_alt,
                },
                bashmenu_tui::TtyMouseGuard::start(),
            ))
        };

        let prev_cols = self.cols;
        self.query_size();
        // `/dev/fb0` TTF initialization flips `unicode_fonts_enabled()` on bare
        // `TERM=linux` consoles, so re-render Markdown if that state changed.
        let unicode_changed = bashmenu_tui::unicode_fonts_enabled() != unicode_before;
        if (self.cols != prev_cols && (self.args.wrap_text || self.args.markdown))
            || (unicode_changed && self.args.markdown)
        {
            self.rebuild_lines();
        }
        self.clamp_top();

        let mut done = false;
        let mut needs_render = true;
        while !done {
            if needs_render {
                self.clamp_top();
                self.render()?;
                needs_render = false;
            }

            if let Some(wait) = self.next_animation_timeout() {
                if !Self::poll_event_retry(wait)? {
                    if self.tick_animations() {
                        needs_render = true;
                    }
                    continue;
                }
            }

            match Self::read_event_retry()? {
                Event::Key(key) => {
                    done = self.handle_key(key)?;
                    needs_render = true;
                    // Coalesce burst key repeats / scroll events before repainting so
                    // holding arrow keys on slower hardware never lags behind.
                    let mut coalesced = 0usize;
                    while !done && coalesced < 8 && Self::poll_event_retry(Duration::ZERO)? {
                        match Self::read_event_retry()? {
                            Event::Key(next_key) => {
                                done = self.handle_key(next_key)?;
                                coalesced += 1;
                            }
                            Event::Mouse(m) => {
                                self.handle_mouse(m);
                                coalesced += 1;
                            }
                            Event::Resize(w, h) => {
                                self.handle_resize_to(w as usize, h as usize);
                                break;
                            }
                            _ => break,
                        }
                    }
                }
                Event::Mouse(mouse) => {
                    if self.handle_mouse(mouse) {
                        needs_render = true;
                    }
                    let mut coalesced = 0usize;
                    while coalesced < 8 && Self::poll_event_retry(Duration::ZERO)? {
                        match Self::read_event_retry()? {
                            Event::Mouse(m) => {
                                if self.handle_mouse(m) {
                                    needs_render = true;
                                }
                                coalesced += 1;
                            }
                            Event::Key(next_key) => {
                                done = self.handle_key(next_key)?;
                                needs_render = true;
                                break;
                            }
                            Event::Resize(w, h) => {
                                self.handle_resize_to(w as usize, h as usize);
                                needs_render = true;
                                break;
                            }
                            _ => break,
                        }
                    }
                }
                Event::Resize(mut w, mut h) => {
                    // Coalesce burst SIGWINCH / Resize events (e.g. DPMS sleep/wake)
                    while Self::poll_event_retry(Duration::ZERO)? {
                        match Self::read_event_retry()? {
                            Event::Resize(nw, nh) => {
                                w = nw;
                                h = nh;
                            }
                            Event::Key(key) => {
                                done = self.handle_key(key)?;
                                break;
                            }
                            Event::Mouse(mouse) => {
                                self.handle_mouse(mouse);
                            }
                            _ => {}
                        }
                    }
                    if !done {
                        self.handle_resize_to(w as usize, h as usize);
                        needs_render = true;
                    }
                }
                Event::FocusGained => {
                    needs_render = true;
                }
                _ => {}
            }
        }

        self.fb_guard = None;
        Ok(())
    }

    /// Processes keyboard shortcuts, cursor navigation, and search queries. Returns `true` to exit.
    fn handle_key(&mut self, key: crossterm::event::KeyEvent) -> anyhow::Result<bool> {
        let mut clear_message = true;

        match key.code {
            KeyCode::Char('q') | KeyCode::Char('Q') | KeyCode::Esc => return Ok(true),
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                return Ok(true);
            }
            KeyCode::Char('j') | KeyCode::Down | KeyCode::Enter => {
                self.top_line += 1;
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.top_line = self.top_line.saturating_sub(1);
            }
            KeyCode::Char(' ') | KeyCode::Char('f') | KeyCode::PageDown => {
                self.top_line += self.page_rows;
            }
            KeyCode::Char('b') | KeyCode::PageUp => {
                self.top_line = self.top_line.saturating_sub(self.page_rows);
            }
            KeyCode::Char('d') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.top_line += (self.page_rows / 2).max(1);
            }
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.top_line = self.top_line.saturating_sub((self.page_rows / 2).max(1));
            }
            KeyCode::Char('g') | KeyCode::Home => {
                self.top_line = 1;
            }
            KeyCode::Char('G') | KeyCode::End => {
                self.top_line = self.total;
            }
            KeyCode::Char('/') => {
                self.prompt_search()?;
                clear_message = false;
            }
            KeyCode::Char('n') => {
                self.search_next(1);
                clear_message = false;
            }
            KeyCode::Char('N') => {
                self.search_next(-1);
                clear_message = false;
            }
            KeyCode::Char('l') | KeyCode::Char('o') => {
                if !self.kitty_images.is_empty() {
                    let _ = stdout().write_all(bashmenu_tui::kitty_free_all_images_sequence());
                    let _ = stdout().flush();
                    self.uploaded_kitty_ids.clear();
                }
                self.choose_link()?;
                clear_message = false;
            }
            KeyCode::Backspace => {
                self.go_back();
                clear_message = false;
            }
            KeyCode::Char('e') | KeyCode::Char('E') => {
                if !self.kitty_images.is_empty() {
                    let _ = stdout().write_all(bashmenu_tui::kitty_free_all_images_sequence());
                    let _ = stdout().flush();
                    self.uploaded_kitty_ids.clear();
                }
                self.open_in_editor()?;
                clear_message = false;
            }
            KeyCode::Char('w') | KeyCode::Char('W') => {
                self.toggle_wrap();
                clear_message = false;
            }
            KeyCode::Char('r') | KeyCode::Char('R') => {
                self.toggle_raw();
                clear_message = false;
            }
            KeyCode::Char('p') | KeyCode::Char('P') => {
                self.toggle_animations_paused();
                clear_message = false;
            }
            KeyCode::Char('h') | KeyCode::Char('?') | KeyCode::F(1) => {
                if self.fb_guard.is_some() {
                    self.show_help_modal_fb()?;
                } else {
                    if !self.kitty_images.is_empty() {
                        let _ = stdout().write_all(bashmenu_tui::kitty_free_all_images_sequence());
                        let _ = stdout().flush();
                        self.uploaded_kitty_ids.clear();
                    }
                    show_help_modal(
                        self.args.strip_colors,
                        &self.theme_styles,
                        &self.syntax_palette,
                    )?;
                }
            }
            _ => {
                let key_str = format!("{:?}", key.code);
                self.message = t!("bmpager.unbound_key", key => &key_str);
                clear_message = false;
            }
        }

        if clear_message {
            self.message.clear();
        }

        self.clamp_top();
        Ok(false)
    }

    /// Formats the bottom command and status bar string.
    fn build_bar(&self, last_shown: usize) -> String {
        let label = if self.total == 0 {
            t!("bmpager.status_empty")
        } else if self.top_line <= 1 {
            t!("bmpager.status_top")
        } else if last_shown >= self.total || self.top_line >= self.total {
            t!("bmpager.status_bot")
        } else {
            let pct = ((self.top_line * 100 + self.total / 2) / self.total).min(100);
            format!("{:>3}%", pct)
        };

        let left = if self.total > 0 {
            format!("{}  {}-{}/{}", label, self.top_line, last_shown, self.total)
        } else {
            label
        };

        let badge = if self.args.allow_file {
            let fname = if !self.args.files.is_empty() {
                let name = self.args.files[0]
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("");
                let extra = if self.args.files.len() > 1 {
                    format!(" (+{})", self.args.files.len() - 1)
                } else {
                    String::new()
                };
                format!("{}{}", name, extra)
            } else if let Some(ref orig) = self.args.associated_file {
                orig.file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_string()
            } else {
                String::new()
            };

            if !fname.is_empty() {
                let max_fname = if self.cols < 40 {
                    8
                } else if self.cols < 60 {
                    14
                } else if self.cols < 80 {
                    20
                } else {
                    28
                };

                let display_fname = if fname.len() > max_fname {
                    format!("{}...", &fname[..max_fname.saturating_sub(3)])
                } else {
                    fname
                };
                format!("[ {} ]", display_fname)
            } else {
                t!("bmpager.badge_stdin")
            }
        } else {
            String::new()
        };

        let badge = if self.raw_mode {
            if badge.is_empty() {
                t!("bmpager.badge_raw")
            } else {
                format!("{badge} {}", t!("bmpager.badge_raw_suffix"))
            }
        } else {
            badge
        };

        let center_start = if !badge.is_empty() {
            (self.cols.saturating_sub(badge.len())) / 2
        } else {
            0
        };
        let center_end = center_start + badge.len();
        let avail_right = if !badge.is_empty() {
            self.cols.saturating_sub(center_end + 1)
        } else {
            self.cols.saturating_sub(left.len() + 2)
        };

        let mut right = String::new();
        if !self.message.is_empty() {
            right = if self.message.len() > avail_right && avail_right > 4 {
                format!("{}...", &self.message[..avail_right - 3])
            } else {
                self.message.clone()
            };
        } else if self.args.show_help_hints {
            let full_hints = if self.args.allow_file {
                t!("bmpager.hints_full_edit")
            } else {
                t!("bmpager.hints_full_view")
            };
            let candidates = [
                full_hints,
                t!("bmpager.hints_medium"),
                t!("bmpager.hints_compact"),
                t!("bmpager.hints_tiny"),
                t!("bmpager.hints_minimal"),
            ];
            for cand in candidates {
                if crate::ansi::visual_width(&cand) <= avail_right {
                    right = cand;
                    break;
                }
            }
        }

        let mut bar = if !badge.is_empty() {
            if center_start > left.len() {
                let pad_left = center_start - left.len();
                let pad_right = self.cols.saturating_sub(center_end + right.len());
                format!(
                    "{}{}{}{}{}",
                    left,
                    " ".repeat(pad_left),
                    badge,
                    " ".repeat(pad_right),
                    right
                )
            } else {
                let prefix = format!("{} {}", left, badge);
                if prefix.len() < self.cols {
                    if !right.is_empty() && prefix.len() + 1 + right.len() <= self.cols {
                        let pad = self.cols - prefix.len() - right.len();
                        format!("{}{}{}", prefix, " ".repeat(pad), right)
                    } else {
                        let pad = self.cols - prefix.len();
                        format!("{}{}", prefix, " ".repeat(pad))
                    }
                } else {
                    prefix.chars().take(self.cols).collect()
                }
            }
        } else if !right.is_empty() && left.len() + 1 + right.len() <= self.cols {
            let pad = self.cols - left.len() - right.len();
            format!("{}{}{}", left, " ".repeat(pad), right)
        } else {
            left.chars().take(self.cols).collect()
        };

        if bar.len() < self.cols {
            let pad = self.cols - bar.len();
            bar.push_str(&" ".repeat(pad));
        } else if bar.len() > self.cols {
            bar = bar.chars().take(self.cols).collect();
        }

        bar
    }

    /// Advances the incremental `DocumentHighlighter` frontier only up to the
    /// bottom visible row `last_shown` (1-based inclusive).
    pub fn ensure_visible_highlighted(&mut self, last_shown: usize) {
        let Some(ref mut lazy) = self.lazy_syntax else {
            return;
        };
        if last_shown == 0 {
            return;
        }
        if let (Some(ref logical_lines), Some(ref wrap_map)) = (&lazy.logical_lines, &lazy.wrap_map)
        {
            let start_idx = self.top_line.saturating_sub(1);
            let end_idx = last_shown.min(wrap_map.len());
            if let Some(max_logical) = wrap_map
                .get(start_idx..end_idx)
                .and_then(|slice| slice.iter().map(|&(l, _)| l).max())
            {
                lazy.highlighter
                    .ensure_highlighted(logical_lines, max_logical + 1);
            }
        } else {
            lazy.highlighter.ensure_highlighted(&self.lines, last_shown);
        }
    }

    /// Returns the ANSI-formatted display line at 0-based `idx`, applying cached
    /// lazy syntax spans when `lazy_syntax` is active.
    pub fn display_line_for_render(
        &self,
        idx: usize,
        wrap_cache: &mut Option<(usize, Vec<String>)>,
    ) -> Cow<'_, str> {
        let fallback = self.lines.get(idx).map(|s| s.as_str()).unwrap_or("");
        if self.args.strip_colors {
            return Cow::Borrowed(fallback);
        }
        let Some(ref lazy) = self.lazy_syntax else {
            return Cow::Borrowed(fallback);
        };
        if let (Some(ref logical_lines), Some(ref wrap_map)) = (&lazy.logical_lines, &lazy.wrap_map)
        {
            let Some(&(l_idx, sub_idx)) = wrap_map.get(idx) else {
                return Cow::Borrowed(fallback);
            };
            let need_compute = wrap_cache
                .as_ref()
                .map(|(cached_l, _)| *cached_l != l_idx)
                .unwrap_or(true);
            if need_compute {
                let raw_line = logical_lines.get(l_idx).map(|s| s.as_str()).unwrap_or("");
                let highlighted = if let Some(spans) = lazy.highlighter.cached_line(l_idx) {
                    format_highlighted_line(raw_line, spans, &self.syntax_palette)
                } else {
                    raw_line.to_string()
                };
                let width = self.cols.clamp(20, 500);
                let wrapped = crate::ansi::wrap_text_line(&highlighted, width);
                *wrap_cache = Some((l_idx, wrapped));
            }
            if let Some((_, ref wrapped)) = wrap_cache {
                if let Some(line) = wrapped.get(sub_idx) {
                    return Cow::Owned(line.clone());
                }
            }
            return Cow::Borrowed(fallback);
        }

        if let Some(spans) = lazy.highlighter.cached_line(idx) {
            if !spans.is_empty() {
                return Cow::Owned(format_highlighted_line(
                    fallback,
                    spans,
                    &self.syntax_palette,
                ));
            }
        }
        Cow::Borrowed(fallback)
    }

    /// Builds the base ANSI SGR prefix (`text.fg` + solid `background`, never loading
    /// wallpaper images) for viewport lines. Returns empty under `--no-color`.
    pub fn viewport_base_sgr(&self) -> String {
        if self.args.strip_colors {
            return String::new();
        }
        let mut parts: Vec<String> = Vec::new();
        if let Some(fg) = self
            .theme_styles
            .text
            .fg
            .and_then(bashmenu_tui::color_to_ansi_fg_param)
        {
            parts.push(fg);
        }
        if let Some(bg) = bashmenu_tui::color_to_ansi_bg_param(self.theme_styles.background) {
            parts.push(bg);
        }
        if parts.is_empty() {
            String::new()
        } else {
            format!("\x1b[{}m", parts.join(";"))
        }
    }

    /// Builds the ANSI SGR prefix for EOF `~` markers (`gutter.fg` on solid `background`).
    fn tilde_sgr(&self) -> String {
        if self.args.strip_colors {
            return String::new();
        }
        let mut parts: Vec<String> = Vec::new();
        if let Some(fg) = self
            .theme_styles
            .gutter
            .fg
            .or(self.theme_styles.text.fg)
            .and_then(bashmenu_tui::color_to_ansi_fg_param)
        {
            parts.push(fg);
        }
        if let Some(bg) = bashmenu_tui::color_to_ansi_bg_param(self.theme_styles.background) {
            parts.push(bg);
        }
        if parts.is_empty() {
            String::new()
        } else {
            format!("\x1b[{}m", parts.join(";"))
        }
    }

    /// Builds the ANSI SGR prefix for the bottom status bar and `/` search prompt
    /// (`highlight` fg/bg, falling back to `\x1b[7m` under `--no-color` or unset colors).
    pub fn status_bar_sgr(&self) -> String {
        if self.args.strip_colors {
            return "\x1b[7m".to_string();
        }
        let mut parts: Vec<String> = Vec::new();
        if let Some(fg) = self
            .theme_styles
            .highlight
            .fg
            .and_then(bashmenu_tui::color_to_ansi_fg_param)
        {
            parts.push(fg);
        }
        if let Some(bg) = self
            .theme_styles
            .highlight
            .bg
            .and_then(bashmenu_tui::color_to_ansi_bg_param)
        {
            parts.push(bg);
        }
        if parts.is_empty() {
            "\x1b[7m".to_string()
        } else {
            format!("\x1b[{}m", parts.join(";"))
        }
    }

    /// Re-applies `base_sgr` immediately after any interior `\x1b[0m` / `\x1b[m` reset
    /// so themed text and solid background colors remain unbroken across Markdown/syntax spans.
    pub fn reapply_viewport_sgr<'a>(line: &'a str, base_sgr: &str) -> Cow<'a, str> {
        if base_sgr.is_empty() || (!line.contains("\x1b[0m") && !line.contains("\x1b[m")) {
            return Cow::Borrowed(line);
        }
        let replacement = format!("\x1b[0m{}", base_sgr);
        Cow::Owned(
            line.replace("\x1b[0m", &replacement)
                .replace("\x1b[m", &replacement),
        )
    }

    /// Renders the Help modal through `TerminalGuard` when `/dev/fb0` is active.
    fn show_help_modal_fb(&mut self) -> anyhow::Result<()> {
        let help_md = include_str!("../../../assets/docs/bmpager.md");
        let mut modal = bashmenu_tui::HelpModal::new("bmpager Help", help_md);
        let styles = self.theme_styles.clone();
        if let Some(ref mut tg) = self.fb_guard {
            if self.fb_had_inline_image {
                if let Some(fb) = tg.framebuffer_mut() {
                    fb.invalidate_cache();
                }
                self.fb_had_inline_image = false;
            }
            loop {
                tg.draw(|f| {
                    let area = f.area();
                    modal.render(area, &styles, f.buffer_mut());
                })?;
                match Self::read_event_retry()? {
                    Event::Key(k) => {
                        if matches!(
                            k.code,
                            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('h') | KeyCode::F(1)
                        ) || modal.handle_key(k.code)
                        {
                            break;
                        }
                    }
                    Event::Mouse(m) => {
                        let sz = tg.terminal_mut().size()?;
                        let area = ratatui::layout::Rect::new(0, 0, sz.width, sz.height);
                        if modal.handle_mouse(m, area) {
                            break;
                        }
                    }
                    _ => {}
                }
            }
            if let Some(fb) = tg.framebuffer_mut() {
                fb.invalidate_cache();
            }
        }
        Ok(())
    }

    /// Renders visible lines, status bar, and inline pixel PNGs directly onto `/dev/fb0`
    /// via `TerminalGuard` when running on a bare Linux TTY.
    fn render_framebuffer(&mut self, last_shown: usize, bar_line: &str) -> anyhow::Result<()> {
        let mut rendered_lines: Vec<String> = Vec::with_capacity(self.page_rows);
        let mut wrap_cache: Option<(usize, Vec<String>)> = None;
        for line_idx in self.top_line..=last_shown {
            let raw_line = self.display_line_for_render(line_idx - 1, &mut wrap_cache);
            let clipped = clip_ansi_line(&raw_line, self.cols, self.args.strip_colors);
            rendered_lines.push(clipped);
        }

        // Pre-convert any visible inline PNGs into native /dev/fb0 byte format once.
        let view_start = self.top_line.saturating_sub(1);
        let view_end = last_shown;
        let mut cell_h = 16u32;
        if let Some(ref mut tg) = self.fb_guard {
            if let Ok(sz) = tg.terminal_mut().size() {
                if let Some(fb) = tg.framebuffer_mut() {
                    let cell_w = (fb.width / (sz.width.max(1) as u32)).max(1);
                    cell_h = (fb.height / (sz.height.max(1) as u32)).max(1);
                    for img in &self.kitty_images {
                        let img_end = img.start_line.saturating_add(img.rows);
                        if img_end <= view_start || img.start_line >= view_end || img.rows == 0 {
                            continue;
                        }
                        let dst_w = (img.cols.min(self.cols).max(1) as u32) * cell_w;
                        let total_h = (img.rows as u32) * cell_h;
                        let needs_prep = self
                            .fb_prepared_images
                            .get(&img.id)
                            .is_none_or(|(w, h, _)| *w != dst_w || *h != total_h);
                        if needs_prep {
                            if let Ok(dyn_img) = image::load_from_memory(&img.png_bytes) {
                                let prep =
                                    fb.prepare_inline_image(&dyn_img.to_rgb8(), dst_w, total_h);
                                self.fb_prepared_images
                                    .insert(img.id, (dst_w, total_h, prep));
                            }
                        }
                    }
                }
            }
        }

        // Build zero-copy overlay descriptors for the single-pass composite.
        let mut overlays: Vec<bashmenu_tui::FbInlineOverlay<'_>> = Vec::new();
        for img in &self.kitty_images {
            let img_start = img.start_line;
            let img_end = img.start_line.saturating_add(img.rows);
            if img_end <= view_start || img_start >= view_end || img.rows == 0 {
                continue;
            }
            let Some((_, _, prep)) = self.fb_prepared_images.get(&img.id) else {
                continue;
            };
            let vis_start = img_start.max(view_start);
            let vis_end = img_end.min(view_end);
            let skip_rows = vis_start - img_start;
            let vis_rows = vis_end - vis_start;
            if vis_rows == 0 {
                continue;
            }
            overlays.push(bashmenu_tui::FbInlineOverlay {
                image: prep,
                dst_x: 0,
                dst_y: ((vis_start - view_start) as u32) * cell_h,
                src_y: (skip_rows as u32) * cell_h,
                draw_h: (vis_rows as u32) * cell_h,
            });
        }

        let theme_styles = self.theme_styles.clone();
        let page_rows = self.page_rows;
        let strip_colors = self.args.strip_colors;
        let had_inline = self.fb_had_inline_image;
        let drew_inline = !overlays.is_empty();

        if let Some(ref mut tg) = self.fb_guard {
            if had_inline {
                if let Some(fb) = tg.framebuffer_mut() {
                    fb.invalidate_cache();
                }
            }
            tg.draw_with_fb_overlays(&overlays, |f| {
                let area = f.area();
                let buf = f.buffer_mut();
                let base_style = ratatui::style::Style::default()
                    .fg(theme_styles.text.fg.unwrap_or(ratatui::style::Color::White))
                    .bg(theme_styles.background);
                for y in area.top()..area.bottom() {
                    for x in area.left()..area.right() {
                        buf[(x, y)].reset();
                        buf[(x, y)].set_style(base_style);
                    }
                }
                for (row_idx, line_str) in rendered_lines.iter().enumerate() {
                    if row_idx >= area.height.saturating_sub(1) as usize {
                        break;
                    }
                    let rat_line = if strip_colors {
                        ratatui::text::Line::styled(line_str.as_str(), base_style)
                    } else {
                        bashmenu_tui::ansi_to_line(line_str, base_style)
                    };
                    buf.set_line(0, row_idx as u16, &rat_line, area.width);
                }
                let tilde_style = ratatui::style::Style::default()
                    .fg(theme_styles
                        .gutter
                        .fg
                        .unwrap_or(ratatui::style::Color::DarkGray))
                    .bg(theme_styles.background);
                for r in rendered_lines.len()..page_rows.min(area.height.saturating_sub(1) as usize)
                {
                    buf.set_string(0, r as u16, "~", tilde_style);
                }
                if area.height > 0 {
                    let bar_y = area.height - 1;
                    let padded = format!("{:<width$}", bar_line, width = area.width as usize);
                    buf.set_stringn(
                        0,
                        bar_y,
                        &padded,
                        area.width as usize,
                        theme_styles.highlight,
                    );
                }
            })?;
        }
        self.fb_had_inline_image = drew_inline;
        Ok(())
    }

    /// Redraws visible document lines, trailing tildes, and status bar into stdout.
    fn render(&mut self) -> anyhow::Result<()> {
        let last_shown = (self.top_line + self.page_rows - 1).min(self.total);
        self.ensure_visible_highlighted(last_shown);
        let bar_line = self.build_bar(last_shown);
        if self.fb_guard.is_some() {
            return self.render_framebuffer(last_shown, &bar_line);
        }
        let base_sgr = self.viewport_base_sgr();
        let tilde_sgr = self.tilde_sgr();
        let bar_sgr = self.status_bar_sgr();

        let mut frame = String::with_capacity(self.rows * (self.cols + 24));
        let mut row = 1;
        let mut wrap_cache: Option<(usize, Vec<String>)> = None;

        for line_idx in self.top_line..=last_shown {
            let raw_line = self.display_line_for_render(line_idx - 1, &mut wrap_cache);
            let clipped = clip_ansi_line(&raw_line, self.cols, self.args.strip_colors);
            let themed = Self::reapply_viewport_sgr(&clipped, &base_sgr);
            frame.push_str(&format!(
                "\x1b[{};1H{}{}{}\x1b[K\x1b[0m",
                row, base_sgr, themed, base_sgr
            ));
            row += 1;
        }

        // Tilde markers past EOF
        while row <= self.page_rows {
            frame.push_str(&format!(
                "\x1b[{};1H{}~{}\x1b[K\x1b[0m",
                row, tilde_sgr, base_sgr
            ));
            row += 1;
        }

        // Status command bar on the last terminal row
        frame.push_str(&format!(
            "\x1b[{};1H{}{}\x1b[K\x1b[0m",
            self.rows, bar_sgr, bar_line
        ));

        let mut out = stdout();
        if !self.kitty_images.is_empty() {
            let _ = out.write_all(bashmenu_tui::kitty_clear_placements_sequence());
        }
        print!("{}", frame);
        if !self.kitty_images.is_empty() {
            let view_start = self.top_line.saturating_sub(1);
            let view_end = last_shown; // exclusive 0-based end index
            for img in &self.kitty_images {
                let img_start = img.start_line;
                let img_end = img.start_line.saturating_add(img.rows);
                if img_end <= view_start || img_start >= view_end || img.rows == 0 {
                    continue;
                }
                if self.uploaded_kitty_ids.insert(img.id) {
                    let tx = bashmenu_tui::encode_kitty_transmit_png(img.id, &img.png_bytes);
                    let _ = out.write_all(&tx);
                }
                let vis_start = img_start.max(view_start);
                let vis_end = img_end.min(view_end);
                let skip_rows = vis_start - img_start;
                let vis_rows = vis_end - vis_start;
                if vis_rows == 0 {
                    continue;
                }
                let screen_row = (vis_start - view_start + 1) as u16;
                let crop_y = ((skip_rows as u64 * img.pixel_h as u64) / (img.rows as u64)) as u32;
                let crop_h = (((vis_rows as u64 * img.pixel_h as u64) / (img.rows as u64)) as u32)
                    .max(1)
                    .min(img.pixel_h.saturating_sub(crop_y).max(1));
                let disp_cols = img.cols.min(self.cols).max(1) as u16;
                let place = bashmenu_tui::encode_kitty_place_cropped(
                    img.id,
                    screen_row,
                    1,
                    crop_y,
                    crop_h,
                    img.pixel_w,
                    disp_cols,
                    vis_rows as u16,
                );
                let _ = out.write_all(&place);
            }
        }
        out.flush()?;
        Ok(())
    }

    /// Displays interactive forward search query input prompt on the command line.
    fn prompt_search(&mut self) -> anyhow::Result<()> {
        let mut query = String::new();
        let mut out = stdout();
        let bar_sgr = self.status_bar_sgr();

        loop {
            print!("\x1b[{};1H{}/{}\x1b[K\x1b[0m", self.rows, bar_sgr, query);
            out.flush()?;

            match Self::read_event_retry()? {
                Event::Key(key) => match key.code {
                    KeyCode::Enter => break,
                    KeyCode::Esc => return Ok(()),
                    KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        return Ok(());
                    }
                    KeyCode::Backspace => {
                        query.pop();
                    }
                    KeyCode::Char(c) => {
                        query.push(c);
                    }
                    _ => {}
                },
                Event::Resize(w, h) => {
                    self.handle_resize_to(w as usize, h as usize);
                    self.render()?;
                }
                _ => {}
            }
        }

        if !query.is_empty() {
            self.last_search = query.clone();
            self.search_forward(&query, self.top_line + 1);
        }

        Ok(())
    }

    /// Searches forward from `start_line` for the given text pattern, updating top line on match.
    fn search_forward(&mut self, pat: &str, start_line: usize) {
        let pat_lower = pat.to_lowercase();
        let mut hit = None;

        for (idx, line) in self
            .lines
            .iter()
            .enumerate()
            .skip(start_line.saturating_sub(1))
        {
            let clean = crate::ansi::strip_ansi(line).to_lowercase();
            if clean.contains(&pat_lower) {
                hit = Some(idx + 1);
                break;
            }
        }

        if hit.is_none() && start_line > 1 {
            for (idx, line) in self.lines.iter().enumerate().take(start_line - 1) {
                let clean = crate::ansi::strip_ansi(line).to_lowercase();
                if clean.contains(&pat_lower) {
                    hit = Some(idx + 1);
                    break;
                }
            }
        }

        if let Some(target) = hit {
            self.top_line = target;
            self.message = format!("/{}", pat);
        } else {
            self.message = t!("bmpager.pattern_not_found", pattern => pat);
        }
    }

    /// Repeats the active search query forward (`dir >= 0`) or backward (`dir < 0`),
    /// wrapping around the document boundaries if necessary.
    fn search_next(&mut self, dir: i32) {
        if self.last_search.is_empty() {
            self.message = t!("bmpager.no_previous_search");
            return;
        }

        if dir >= 0 {
            let pat = self.last_search.clone();
            self.search_forward(&pat, self.top_line + 1);
        } else {
            let pat_lower = self.last_search.to_lowercase();
            let mut hit = None;

            if self.top_line > 1 {
                for (idx, line) in self.lines.iter().enumerate().take(self.top_line - 1).rev() {
                    let clean = crate::ansi::strip_ansi(line).to_lowercase();
                    if clean.contains(&pat_lower) {
                        hit = Some(idx + 1);
                        break;
                    }
                }
            }

            if hit.is_none() {
                for (idx, line) in self.lines.iter().enumerate().rev() {
                    let clean = crate::ansi::strip_ansi(line).to_lowercase();
                    if clean.contains(&pat_lower) {
                        hit = Some(idx + 1);
                        break;
                    }
                }
            }

            if let Some(target) = hit {
                self.top_line = target;
                self.message = format!("?{}", self.last_search);
            } else {
                self.message = t!("bmpager.pattern_not_found", pattern => &self.last_search);
            }
        }
    }

    /// Displays an interactive link picker dialog and navigates to or opens the chosen target.
    fn choose_link(&mut self) -> anyhow::Result<()> {
        let links = extract_links(&self.lines);
        if links.is_empty() {
            self.message = t!("bmpager.no_links");
            return Ok(());
        }

        let count = links.len();
        let mut sel = 0;
        for (i, link) in links.iter().enumerate() {
            if link.line_no >= self.top_line {
                sel = i;
                break;
            }
        }

        let mut offset = 0;
        let mut out = stdout();

        loop {
            self.query_size();
            let max_display = (self.rows.saturating_sub(4)).max(3);

            if sel < offset {
                offset = sel;
            } else if sel >= offset + max_display {
                offset = sel - max_display + 1;
            }

            let base_sgr = self.viewport_base_sgr();
            let bar_sgr = self.status_bar_sgr();
            let mut modal_frame = String::new();
            let header = t!("bmpager.follow_link_header", count => count);
            modal_frame.push_str(&format!(
                "{}\x1b[2J\x1b[1;1H{}{}\x1b[K\x1b[0m\n",
                base_sgr, bar_sgr, header
            ));

            let mut row = 2;
            for (d_idx, link) in links.iter().enumerate().skip(offset).take(max_display) {
                let num = d_idx + 1;
                let mut display_str = format!(" [{}] {} ({})", num, link.text, link.url);
                let max_w = self.cols.saturating_sub(2);
                let char_count = display_str.chars().count();
                if char_count > max_w {
                    let mut clipped: String =
                        display_str.chars().take(max_w.saturating_sub(3)).collect();
                    clipped.push_str("...");
                    display_str = clipped;
                }

                if d_idx == sel {
                    modal_frame.push_str(&format!(
                        "\x1b[{};1H{}>{}\x1b[K\x1b[0m\n",
                        row, bar_sgr, display_str
                    ));
                } else {
                    modal_frame.push_str(&format!(
                        "\x1b[{};1H{}  {}\x1b[K\x1b[0m\n",
                        row, base_sgr, display_str
                    ));
                }
                row += 1;
            }

            while row < self.rows {
                modal_frame.push_str(&format!("\x1b[{};1H{}\x1b[K\x1b[0m\n", row, base_sgr));
                row += 1;
            }

            let prompt = t!("bmpager.follow_link_prompt", count => count);
            modal_frame.push_str(&format!(
                "\x1b[{};1H{}{}\x1b[K\x1b[0m",
                self.rows, bar_sgr, prompt
            ));

            print!("{}", modal_frame);
            out.flush()?;

            if let Event::Key(key) = bashmenu_tui::read_event()? {
                match key.code {
                    KeyCode::Up | KeyCode::Char('k') => {
                        sel = sel.saturating_sub(1);
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        if sel + 1 < count {
                            sel += 1;
                        }
                    }
                    KeyCode::Enter => break,
                    KeyCode::Char(c) if c.is_ascii_digit() && c != '0' => {
                        let num = (c as u8 - b'0') as usize;
                        if num <= count {
                            sel = num - 1;
                            break;
                        }
                    }
                    KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') => {
                        print!("\x1b[2J");
                        out.flush()?;
                        return Ok(());
                    }
                    KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        print!("\x1b[2J");
                        out.flush()?;
                        return Ok(());
                    }
                    _ => {}
                }
            }
        }

        print!("\x1b[2J");
        out.flush()?;

        let chosen = &links[sel];
        self.follow_link(chosen);

        Ok(())
    }

    /// Follows a resolved hyperlink (internal `#anchor`, external `http(s)://`
    /// URL, or local file path with optional `#fragment`).
    pub fn follow_link(&mut self, chosen: &DocumentLink) {
        if chosen.url.starts_with('#') {
            self.follow_anchor(&chosen.url, &chosen.text, chosen.line_no);
        } else if chosen.url.starts_with("http://") || chosen.url.starts_with("https://") {
            let _ = open_external_url(&chosen.url);
            self.message = t!("bmpager.opened", target => &chosen.url);
        } else {
            let base_dir = self.current_base_dir();
            if let Some((full_file, anchor)) =
                crate::links::resolve_local_file(&chosen.url, base_dir.as_deref())
            {
                self.open_local_file(full_file, anchor.as_deref(), &chosen.text);
            } else {
                self.message = t!("bmpager.file_not_found", target => &chosen.url);
            }
        }
    }

    /// Returns `true` if `path` has a Markdown file extension (`.md` or
    /// `.markdown`, case-insensitive).
    fn is_markdown_path(path: &Path) -> bool {
        path.extension()
            .and_then(|e| e.to_str())
            .map(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown"))
            .unwrap_or(false)
    }

    /// Returns the base directory for resolving relative links/images in the
    /// currently displayed document.
    fn current_base_dir(&self) -> Option<PathBuf> {
        if let Some(ref base) = self.args.base_dir {
            if self.history.is_empty() {
                return Some(base.clone());
            }
        }
        self.target_file
            .as_deref()
            .or(self.args.associated_file.as_deref())
            .or_else(|| self.args.files.first().map(PathBuf::as_path))
            .and_then(|p| p.parent())
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
    }

    /// Pushes `entry` onto the navigation history stack while enforcing the
    /// configured memory (`history_byte_limit`) and entry count budgets.
    fn push_history(&mut self, entry: HistoryEntry) {
        let entry_bytes = entry.estimated_bytes();
        if entry_bytes > self.history_byte_limit {
            return;
        }
        while !self.history.is_empty()
            && (self.history_bytes + entry_bytes > self.history_byte_limit
                || self.history.len() >= MAX_HISTORY_ENTRIES)
        {
            if let Some(evicted) = self.history.pop_front() {
                self.history_bytes = self.history_bytes.saturating_sub(evicted.estimated_bytes());
            }
        }
        self.history_bytes += entry_bytes;
        self.history.push_back(entry);
    }

    /// Captures a snapshot of the currently displayed document for history.
    ///
    /// File-backed documents store only lightweight metadata; piped/multi-file
    /// inputs store `raw_content` only when it fits within `history_byte_limit`.
    fn snapshot_current_document(&self) -> Option<HistoryEntry> {
        if self.args.files.len() == 1 && self.args.reload_cmd.is_none() {
            Some(HistoryEntry::File {
                path: self.args.files[0].clone(),
                top_line: self.top_line,
                markdown: self.args.markdown,
                raw_mode: self.raw_mode,
                wrap_text: self.args.wrap_text,
                syntax: self.args.syntax.clone(),
            })
        } else {
            let projected = self.raw_content.len() + std::mem::size_of::<HistoryEntry>();
            if projected > self.history_byte_limit {
                return None;
            }
            Some(HistoryEntry::InMemory {
                raw_content: self.raw_content.clone(),
                associated_file: self.args.associated_file.clone(),
                files: self.args.files.clone(),
                reload_cmd: self.args.reload_cmd.clone(),
                top_line: self.top_line,
                markdown: self.args.markdown,
                raw_mode: self.raw_mode,
                wrap_text: self.args.wrap_text,
                syntax: self.args.syntax.clone(),
            })
        }
    }

    /// Cancels active animations and releases current document buffers so peak
    /// RAM stays bounded to a single document during in-place navigation.
    fn release_document_buffers(&mut self) {
        for anim in &self.animations {
            anim.cancel_pending();
        }
        self.animations.clear();
        if !self.uploaded_kitty_ids.is_empty() {
            let _ = stdout().write_all(bashmenu_tui::kitty_free_all_images_sequence());
            let _ = stdout().flush();
            self.uploaded_kitty_ids.clear();
        }
        self.fb_prepared_images.clear();
        self.kitty_images.clear();
        self.fb_prepared_images.clear();
        self.anchors.clear();
        self.lazy_syntax = None;
        self.lines.clear();
        self.lines.shrink_to_fit();
        self.raw_content.clear();
        self.raw_content.shrink_to_fit();
    }

    /// Restores a previously snapshotted document entry in-place.
    fn restore_history_entry(&mut self, entry: HistoryEntry) -> bool {
        match entry {
            HistoryEntry::Anchor { top_line } => {
                self.top_line = top_line;
                self.clamp_top();
                self.message = t!("bmpager.back_line", line => self.top_line);
                true
            }
            HistoryEntry::File {
                path,
                top_line,
                markdown,
                raw_mode,
                wrap_text,
                syntax,
            } => {
                let mut file = match std::fs::File::open(&path) {
                    Ok(f) => f,
                    Err(err) => {
                        let p = path.display().to_string();
                        let e = err.to_string();
                        self.message = t!("bmpager.cannot_read", path => &p, err => &e);
                        return false;
                    }
                };
                self.release_document_buffers();
                if let Err(err) = file.read_to_string(&mut self.raw_content) {
                    let p = path.display().to_string();
                    let e = err.to_string();
                    self.message = t!("bmpager.cannot_read", path => &p, err => &e);
                    self.total = 0;
                    self.top_line = 1;
                    return false;
                }
                self.args.files = vec![path.clone()];
                self.target_file = Some(path.clone());
                self.args.associated_file = None;
                self.args.reload_cmd = None;
                self.args.markdown = markdown;
                self.raw_mode = raw_mode;
                self.args.wrap_text = wrap_text;
                self.args.syntax = syntax;
                self.rebuild_lines();
                self.top_line = top_line;
                self.clamp_top();
                let label = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("previous");
                self.message = t!("bmpager.back_to", target => label);
                true
            }
            HistoryEntry::InMemory {
                raw_content,
                associated_file,
                files,
                reload_cmd,
                top_line,
                markdown,
                raw_mode,
                wrap_text,
                syntax,
            } => {
                self.release_document_buffers();
                self.raw_content = raw_content;
                self.target_file = if !files.is_empty() {
                    Some(files[0].clone())
                } else {
                    associated_file.clone()
                };
                self.args.files = files;
                self.args.associated_file = associated_file;
                self.args.reload_cmd = reload_cmd;
                self.args.markdown = markdown;
                self.raw_mode = raw_mode;
                self.args.wrap_text = wrap_text;
                self.args.syntax = syntax;
                self.rebuild_lines();
                self.top_line = top_line;
                self.clamp_top();
                let label = self
                    .target_file
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .and_then(|s| s.to_str())
                    .unwrap_or("<stdin>");
                self.message = t!("bmpager.back_to", target => label);
                true
            }
        }
    }

    /// Jumps to an internal `#anchor` heading in the current document, pushing
    /// the prior `top_line` onto the navigation history stack.
    pub fn follow_anchor(&mut self, anchor: &str, label: &str, source_line: usize) -> bool {
        if let Some(target_line) =
            resolve_anchor_with_map(&self.lines, &self.anchors, anchor, label, source_line)
        {
            if target_line != self.top_line {
                self.push_history(HistoryEntry::Anchor {
                    top_line: self.top_line,
                });
            }
            self.top_line = target_line;
            self.clamp_top();
            self.message = t!("bmpager.jumped_to", target => anchor);
            true
        } else {
            self.message = t!("bmpager.anchor_not_found", target => anchor);
            false
        }
    }

    /// Replaces the currently displayed document in-place with `path`, pushing
    /// the previous document onto the history stack and preserving all active
    /// session flags (such as `--remote-images`, `--no-color`, `--no-syntax`,
    /// `--wrap`, `--max-lines`, `--no-file`, and theme palette).
    ///
    /// Markdown rendering is enabled automatically for `.md`/`.markdown` files
    /// and disabled for non-Markdown files so code/text links render as plain
    /// (optionally syntax-highlighted) text.
    pub fn open_local_file(
        &mut self,
        path: PathBuf,
        anchor: Option<&str>,
        anchor_label: &str,
    ) -> bool {
        let mut file = match std::fs::File::open(&path) {
            Ok(f) => f,
            Err(err) => {
                let p = path.display().to_string();
                let e = err.to_string();
                self.message = t!("bmpager.cannot_read", path => &p, err => &e);
                return false;
            }
        };

        let prev = self.snapshot_current_document();
        self.release_document_buffers();

        if let Err(err) = file.read_to_string(&mut self.raw_content) {
            let p = path.display().to_string();
            let e = err.to_string();
            if let Some(prev_entry) = prev {
                self.restore_history_entry(prev_entry);
            } else {
                self.total = 0;
                self.top_line = 1;
            }
            self.message = t!("bmpager.cannot_read", path => &p, err => &e);
            return false;
        }

        if let Some(prev_entry) = prev {
            self.push_history(prev_entry);
        }

        self.args.files = vec![path.clone()];
        self.target_file = Some(path.clone());
        self.args.associated_file = None;
        self.args.reload_cmd = None;
        self.args.markdown = Self::is_markdown_path(&path);
        self.args.syntax = None;
        self.raw_mode = false;
        self.top_line = 1;
        self.rebuild_lines();

        if let Some(frag) = anchor {
            if let Some(target_line) =
                resolve_anchor_with_map(&self.lines, &self.anchors, frag, anchor_label, 0)
            {
                self.top_line = target_line;
                self.clamp_top();
            }
        }

        let label = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("document");
        self.message = t!("bmpager.opened", target => label);
        true
    }

    /// Pops the most recent entry from the navigation history stack (`Backspace`)
    /// and restores the previous document or anchor scroll position in-place.
    pub fn go_back(&mut self) -> bool {
        let Some(entry) = self.history.pop_back() else {
            self.message = t!("bmpager.no_history");
            return false;
        };
        self.history_bytes = self.history_bytes.saturating_sub(entry.estimated_bytes());
        self.restore_history_entry(entry)
    }

    /// Spawns the configured text editor on the currently displayed file, suspending raw mode.
    fn open_in_editor(&mut self) -> anyhow::Result<()> {
        if !self.args.allow_file {
            self.message = t!("bmpager.editing_disabled");
            return Ok(());
        }

        let target_file = match self.target_file {
            Some(ref p) => p.clone(),
            None => {
                self.message = t!("bmpager.cannot_edit_piped");
                return Ok(());
            }
        };

        let err_msg = if let Some(ref mut tg) = self.fb_guard {
            let tf = target_file.clone();
            let top = self.top_line;
            let em = self.args.editor_mode.clone();
            tg.suspend(|| {
                open_editor(&tf, top, em.as_deref())
                    .map_err(|e| std::io::Error::other(e.to_string()))
            })?
        } else {
            // Temporarily leave raw mode, mouse capture, and alternate screen
            execute!(stdout(), DisableMouseCapture, Show, LeaveAlternateScreen)?;
            disable_raw_mode()?;
            #[cfg(unix)]
            bashmenu_tui::ensure_terminal_sane();

            let res = open_editor(
                &target_file,
                self.top_line,
                self.args.editor_mode.as_deref(),
            )?;

            // Re-enter raw mode, mouse capture, and alternate screen
            #[cfg(unix)]
            bashmenu_tui::ensure_terminal_sane();
            enable_raw_mode()?;
            execute!(stdout(), EnterAlternateScreen, EnableMouseCapture, Hide)?;
            let window_title = bashmenu_tui::runtime_window_title();
            bashmenu_tui::set_window_title(&mut stdout(), &window_title);
            stdout().flush()?;
            res
        };

        if let Some(err) = err_msg {
            self.message = err;
        } else {
            // Reload file content
            self.reload_spool(&target_file);
        }

        let prev_cols = self.cols;
        self.query_size();
        if self.cols != prev_cols && (self.args.wrap_text || self.args.markdown) {
            self.rebuild_lines();
        }
        self.clamp_top();
        Ok(())
    }

    /// Reloads the document lines from the file on disk or re-runs the reload command.
    fn reload_spool(&mut self, target_file: &Path) {
        if let Some(ref cmd) = self.args.reload_cmd {
            if let Ok(output) = Command::new("sh").arg("-c").arg(cmd).output() {
                if output.status.success() {
                    self.raw_content = String::from_utf8_lossy(&output.stdout).into_owned();
                    self.rebuild_lines();
                    self.message = t!("bmpager.reloaded");
                    return;
                }
            }
        }

        if let Ok(content) = std::fs::read_to_string(target_file) {
            self.raw_content = content;
            self.rebuild_lines();
            self.message = t!("bmpager.reloaded");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pager_toggle_wrap_key_reflows_and_restores_lines() {
        let raw = "one two three four five six seven eight nine ten eleven twelve".to_string();
        let mut pager = Pager::new(vec![raw.clone()], PagerArgs::default()).with_raw_content(raw);
        pager.cols = 20;
        assert!(!pager.args.wrap_text);
        assert_eq!(pager.total, 1);

        // Press 'w' -> enables soft wrapping and splits long line
        let exit = pager
            .handle_key(crossterm::event::KeyEvent::new(
                KeyCode::Char('w'),
                KeyModifiers::NONE,
            ))
            .unwrap();
        assert!(!exit);
        assert!(pager.args.wrap_text);
        assert!(
            pager.total > 1,
            "Enabling wrap must split 62-col line at width 20 (got {} lines)",
            pager.total
        );
        assert!(!pager.message.is_empty());

        // Press 'w' again -> disables soft wrapping and restores single line
        pager
            .handle_key(crossterm::event::KeyEvent::new(
                KeyCode::Char('w'),
                KeyModifiers::NONE,
            ))
            .unwrap();
        assert!(!pager.args.wrap_text);
        assert_eq!(pager.total, 1);
    }

    #[test]
    fn test_pager_animated_gif_frame_tick() {
        let dir = std::env::temp_dir().join(format!("bmpager_anim_gif_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let gif_path = dir.join("pulse.gif");

        // Build a 2-frame 4x4 animated GIF (frame 0 red, frame 1 blue)
        {
            let file = std::fs::File::create(&gif_path).expect("create gif");
            let mut enc = image::codecs::gif::GifEncoder::new(file);
            let mut f0_img = image::RgbaImage::new(4, 4);
            for px in f0_img.pixels_mut() {
                *px = image::Rgba([255, 0, 0, 255]);
            }
            let mut f1_img = image::RgbaImage::new(4, 4);
            for px in f1_img.pixels_mut() {
                *px = image::Rgba([0, 0, 255, 255]);
            }
            let delay = image::Delay::from_numer_denom_ms(100, 1);
            enc.encode_frame(image::Frame::from_parts(f0_img, 0, 0, delay))
                .expect("encode f0");
            enc.encode_frame(image::Frame::from_parts(f1_img, 0, 0, delay))
                .expect("encode f1");
        }

        let rendered = crate::markdown::render_markdown_full(
            "# Anim\n\n![Pulse](pulse.gif)\n",
            80,
            Some(&dir),
            true,
            false,
        );
        assert_eq!(rendered.animations.len(), 1);
        assert_eq!(rendered.animations[0].frames.len(), 2);

        let lines: Vec<String> = rendered.text.lines().map(String::from).collect();
        let mut pager =
            Pager::new(lines, PagerArgs::default()).with_animations(rendered.animations);
        let start = pager.animations[0].start_line;
        assert!(
            pager.lines[start].contains("38;2;255;0;0"),
            "frame 0 should be red: {}",
            pager.lines[start]
        );

        // Force deadline to now and tick -> frame 1 (blue) swaps in place
        pager.animations[0].next_tick = Instant::now();
        assert!(pager.tick_animations());
        assert_eq!(pager.animations[0].current_frame, 1);
        assert!(
            pager.lines[start].contains("38;2;0;0;255"),
            "frame 1 should be blue: {}",
            pager.lines[start]
        );

        // Pressing 'p' pauses animation playback and freezes ticks
        let exit = pager
            .handle_key(crossterm::event::KeyEvent::new(
                KeyCode::Char('p'),
                KeyModifiers::NONE,
            ))
            .expect("handle 'p'");
        assert!(!exit);
        assert!(pager.animations_paused);
        assert!(pager.next_animation_timeout().is_none());
        pager.animations[0].next_tick = Instant::now() - Duration::from_secs(1);
        assert!(
            !pager.tick_animations(),
            "tick_animations must not advance frames while paused"
        );

        // Pressing 'p' again resumes playback
        let _ = pager
            .handle_key(crossterm::event::KeyEvent::new(
                KeyCode::Char('p'),
                KeyModifiers::NONE,
            ))
            .expect("handle 'p' resume");
        assert!(!pager.animations_paused);
        assert!(pager.next_animation_timeout().is_some());
        assert!(pager.tick_animations(), "resumed animation should tick");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_pager_toggle_raw_key_switches_between_rendered_and_raw() {
        let raw_md = "# Hello Heading\n\nSome **bold** text.\n".to_string();
        let args = PagerArgs {
            markdown: true,
            ..Default::default()
        };
        let rendered = crate::markdown::render_markdown_full(&raw_md, 80, None, true, false);
        let init_lines: Vec<String> = rendered.text.lines().map(String::from).collect();
        let mut pager = Pager::new(init_lines, args).with_raw_content(raw_md);
        pager.cols = 80;

        assert!(!pager.raw_mode);
        assert!(pager.lines.iter().any(|l| l.contains("Hello Heading")));
        assert!(!pager.lines.iter().any(|l| l.starts_with("# Hello Heading")));

        // Press 'r' -> switches to raw source text
        let exit = pager
            .handle_key(crossterm::event::KeyEvent::new(
                KeyCode::Char('r'),
                KeyModifiers::NONE,
            ))
            .unwrap();
        assert!(!exit);
        assert!(pager.raw_mode);
        assert_eq!(pager.lines[0], "# Hello Heading");
        assert!(pager.lines.iter().any(|l| l.contains("**bold**")));

        // Press 'r' again -> restores rendered Markdown view
        pager
            .handle_key(crossterm::event::KeyEvent::new(
                KeyCode::Char('r'),
                KeyModifiers::NONE,
            ))
            .unwrap();
        assert!(!pager.raw_mode);
        assert!(!pager.lines.iter().any(|l| l.starts_with("# Hello Heading")));
    }

    #[test]
    fn test_pager_animated_gif_background_stream_and_static_first_frame() {
        let dir = std::env::temp_dir().join(format!("bmpager_bg_gif_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let gif_path = dir.join("stream.gif");

        {
            let file = std::fs::File::create(&gif_path).expect("create gif");
            let mut enc = image::codecs::gif::GifEncoder::new(file);
            let mut f0 = image::RgbaImage::new(4, 4);
            for px in f0.pixels_mut() {
                *px = image::Rgba([255, 0, 0, 255]);
            }
            let mut f1 = image::RgbaImage::new(4, 4);
            for px in f1.pixels_mut() {
                *px = image::Rgba([0, 255, 0, 255]);
            }
            let delay = image::Delay::from_numer_denom_ms(100, 1);
            enc.encode_frame(image::Frame::from_parts(f0, 0, 0, delay))
                .expect("encode f0");
            enc.encode_frame(image::Frame::from_parts(f1, 0, 0, delay))
                .expect("encode f1");
        }

        let palette = bashmenu_tui::ResolvedSyntaxPalette::default();

        // 1. StaticFirstFrame decodes only frame 0 and produces no animations
        let static_md = crate::markdown::render_markdown_themed_with_gif_mode(
            "![Stream](stream.gif)\n",
            80,
            Some(&dir),
            true,
            false,
            &palette,
            false,
            crate::markdown::GifDecodeMode::StaticFirstFrame,
        );
        assert!(static_md.animations.is_empty());
        assert!(static_md.text.contains("38;2;255;0;0"));

        // 2. BackgroundStream returns frame 0 immediately and streams frame 1 in background
        let bg_md = crate::markdown::render_markdown_themed_with_gif_mode(
            "![Stream](stream.gif)\n",
            80,
            Some(&dir),
            true,
            false,
            &palette,
            false,
            crate::markdown::GifDecodeMode::BackgroundStream,
        );
        assert_eq!(bg_md.animations.len(), 1);
        assert_eq!(bg_md.animations[0].frames.len(), 1);

        let lines: Vec<String> = bg_md.text.lines().map(String::from).collect();
        let mut pager = Pager::new(lines, PagerArgs::default()).with_animations(bg_md.animations);
        let start = pager.animations[0].start_line;
        assert!(pager.lines[start].contains("38;2;255;0;0"));

        // Wait briefly for the background worker to deliver frame 1
        let deadline = Instant::now() + Duration::from_secs(2);
        while pager.animations[0].frames.len() < 2 && Instant::now() < deadline {
            pager.tick_animations();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(pager.animations[0].frames.len(), 2);
        assert!(pager.lines[start].contains("38;2;0;255;0"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_pager_lazy_syntax_highlighter_unwrapped_and_wrapped() {
        let rust = bashmenu_core::detect_syntax(None, None, Some("rust")).expect("Rust syntax");
        let lines: Vec<String> = (0..500)
            .map(|i| {
                format!(
                    "fn func_{i}() {{ let value_{i} = {i}; // long comment for wrapping test }}"
                )
            })
            .collect();
        let raw = lines.join("\n");
        let args = PagerArgs {
            syntax: Some("rust".to_string()),
            ..Default::default()
        };

        let mut pager = Pager::new_with_raw(lines, raw, args)
            .with_lazy_syntax(Some(LazySyntaxHighlighter::new(rust)));
        pager.cols = 40;
        pager.page_rows = 20;

        // Only highlight the first visible viewport (lines 1..=20)
        pager.ensure_visible_highlighted(20);
        {
            let lazy = pager.lazy_syntax.as_ref().expect("lazy syntax active");
            assert!(
                lazy.highlighter.cached_line(0).is_some(),
                "line 0 should be highlighted"
            );
            assert!(
                lazy.highlighter.cached_line(19).is_some(),
                "line 19 should be highlighted"
            );
            assert!(
                lazy.highlighter.cached_line(499).is_none(),
                "off-screen line 499 must remain unparsed until scrolled into view"
            );
        }

        let mut wrap_cache = None;
        let rendered_line0 = pager.display_line_for_render(0, &mut wrap_cache);
        assert!(
            rendered_line0.contains("\x1b["),
            "expected ANSI syntax highlighting on visible line 0: {rendered_line0}"
        );
        assert!(rendered_line0.contains("func_0"));

        // Toggle wrap ('w') -> switches to wrapped lazy syntax mode and still highlights visible lines
        pager.toggle_wrap();
        assert!(pager.args.wrap_text);
        pager.ensure_visible_highlighted(20);
        let mut wrap_cache2 = None;
        let wrapped_line0 = pager.display_line_for_render(0, &mut wrap_cache2);
        assert!(
            wrapped_line0.contains("\x1b["),
            "expected ANSI syntax highlighting on wrapped line 0: {wrapped_line0}"
        );
        assert!(
            pager
                .lazy_syntax
                .as_ref()
                .expect("lazy syntax active")
                .highlighter
                .cached_line(499)
                .is_none(),
            "off-screen line 499 must remain unparsed in wrapped mode too"
        );
    }

    #[test]
    fn test_pager_in_place_link_navigation_backspace_and_esc_exit() {
        let dir = std::env::temp_dir().join(format!("bmpager_nav_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let file1 = dir.join("test1.md");
        let file2 = dir.join("test2.md");
        std::fs::write(
            &file1,
            "# Test 1\n\nLine A\nLine B\nLine C\nTry going to [test 2](test2.md)\n",
        )
        .unwrap();
        std::fs::write(&file2, "# Test 2\n\nTry going back to [test 1](test1.md)\n").unwrap();

        let raw1 = std::fs::read_to_string(&file1).unwrap();
        let args = PagerArgs {
            files: vec![file1.clone()],
            markdown: true,
            remote_images: true,
            allow_file: false,
            ..Default::default()
        };
        let rendered1 = crate::markdown::render_markdown_full(&raw1, 80, Some(&dir), true, false);
        let lines1: Vec<String> = rendered1.text.lines().map(String::from).collect();
        let mut pager = Pager::new_with_raw(lines1, raw1, args);
        pager.cols = 80;
        pager.top_line = 3;

        // Navigate test1.md -> test2.md in-place
        assert!(pager.open_local_file(file2.clone(), None, "test 2"));
        assert_eq!(pager.target_file.as_deref(), Some(file2.as_path()));
        assert!(pager.args.markdown);
        assert!(pager.args.remote_images);
        assert!(!pager.args.allow_file);
        assert_eq!(pager.top_line, 1);
        assert_eq!(pager.history.len(), 1);
        assert!(pager.lines.iter().any(|l| l.contains("Test 2")));

        // Navigate test2.md -> test1.md in-place
        assert!(pager.open_local_file(file1.clone(), None, "test 1"));
        assert_eq!(pager.target_file.as_deref(), Some(file1.as_path()));
        assert_eq!(pager.history.len(), 2);

        // Press Backspace -> returns to test2.md
        let exit = pager
            .handle_key(crossterm::event::KeyEvent::new(
                KeyCode::Backspace,
                KeyModifiers::NONE,
            ))
            .unwrap();
        assert!(!exit);
        assert_eq!(pager.target_file.as_deref(), Some(file2.as_path()));
        assert_eq!(pager.history.len(), 1);

        // Press Backspace again -> returns to test1.md at original top_line = 3
        let exit = pager
            .handle_key(crossterm::event::KeyEvent::new(
                KeyCode::Backspace,
                KeyModifiers::NONE,
            ))
            .unwrap();
        assert!(!exit);
        assert_eq!(pager.target_file.as_deref(), Some(file1.as_path()));
        assert_eq!(pager.top_line, 3);
        assert!(pager.history.is_empty());

        // Backspace on empty history does not exit
        let exit = pager
            .handle_key(crossterm::event::KeyEvent::new(
                KeyCode::Backspace,
                KeyModifiers::NONE,
            ))
            .unwrap();
        assert!(!exit);
        assert!(!pager.message.is_empty());

        // Navigate forward again, then press Esc -> exits immediately
        assert!(pager.open_local_file(file2.clone(), None, "test 2"));
        assert_eq!(pager.history.len(), 1);
        let exit = pager
            .handle_key(crossterm::event::KeyEvent::new(
                KeyCode::Esc,
                KeyModifiers::NONE,
            ))
            .unwrap();
        assert!(
            exit,
            "Esc must exit immediately regardless of history depth"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_pager_non_markdown_link_renders_as_plain_text() {
        let dir = std::env::temp_dir().join(format!("bmpager_plain_link_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let md_file = dir.join("doc.md");
        let txt_file = dir.join("notes.txt");
        std::fs::write(&md_file, "# Doc\n\nSee [notes](notes.txt)\n").unwrap();
        std::fs::write(&txt_file, "# Not a markdown heading\n**literal stars**\n").unwrap();

        let raw_md = std::fs::read_to_string(&md_file).unwrap();
        let args = PagerArgs {
            files: vec![md_file.clone()],
            markdown: true,
            ..Default::default()
        };
        let rendered = crate::markdown::render_markdown_full(&raw_md, 80, Some(&dir), true, false);
        let mut pager = Pager::new_with_raw(
            rendered.text.lines().map(String::from).collect(),
            raw_md,
            args,
        );
        pager.cols = 80;

        // Open non-Markdown file -> markdown mode turns off and raw text shows verbatim
        assert!(pager.open_local_file(txt_file.clone(), None, "notes"));
        assert!(!pager.args.markdown);
        assert_eq!(pager.lines[0], "# Not a markdown heading");
        assert_eq!(pager.lines[1], "**literal stars**");

        // Backspace restores Markdown mode on doc.md
        assert!(pager.go_back());
        assert!(pager.args.markdown);
        assert_eq!(pager.target_file.as_deref(), Some(md_file.as_path()));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_pager_anchor_jump_history_and_backspace() {
        let lines = vec![
            "# Top".to_string(),
            "Intro".to_string(),
            "Spacer".to_string(),
            "## Target Section".to_string(),
            "Body".to_string(),
        ];
        let mut pager = Pager::new(lines, PagerArgs::default());
        pager.top_line = 1;

        assert!(pager.follow_anchor("#target-section", "Target Section", 1));
        assert_eq!(pager.top_line, 4);
        assert_eq!(pager.history.len(), 1);

        // Backspace returns to line 1
        assert!(pager.go_back());
        assert_eq!(pager.top_line, 1);
        assert!(pager.history.is_empty());
    }

    #[test]
    fn test_pager_history_memory_budget_and_piped_stdin() {
        let dir = std::env::temp_dir().join(format!("bmpager_mem_hist_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let target = dir.join("target.txt");
        std::fs::write(&target, "target file body\n").unwrap();

        // 1. Small piped stdin fits in history and restores on Backspace
        let piped = "piped line 1\npiped line 2\n".to_string();
        let mut pager = Pager::new_with_raw(
            piped.lines().map(String::from).collect(),
            piped.clone(),
            PagerArgs::default(),
        );
        pager.top_line = 2;
        assert!(pager.open_local_file(target.clone(), None, "target"));
        assert_eq!(pager.history.len(), 1);
        assert!(pager.go_back());
        assert_eq!(pager.raw_content, piped);
        assert_eq!(pager.top_line, 2);
        assert!(pager.target_file.is_none());

        // 2. Oversized piped stdin exceeding history_byte_limit is not pinned in RAM
        let big_piped = "x".repeat(4096);
        let mut big_pager =
            Pager::new_with_raw(vec![big_piped.clone()], big_piped, PagerArgs::default());
        big_pager.history_byte_limit = 512;
        assert!(big_pager.open_local_file(target.clone(), None, "target"));
        assert!(
            big_pager.history.is_empty(),
            "oversized piped stdin must not be retained past memory budget"
        );
        assert_eq!(big_pager.history_bytes, 0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_pager_mouse_scroll_and_noop_resize_guard() {
        let raw_md = (1..=30)
            .map(|i| format!("- Line item {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let args = PagerArgs {
            markdown: true,
            ..Default::default()
        };
        let rendered = crate::markdown::render_markdown_full(&raw_md, 80, None, true, false);
        let mut pager = Pager::new_with_raw(
            rendered.text.lines().map(String::from).collect(),
            raw_md,
            args,
        );
        pager.cols = 80;
        pager.rows = 24;
        pager.page_rows = 23;
        pager.top_line = 1;

        let scroll_down = MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: 10,
            row: 5,
            modifiers: KeyModifiers::NONE,
        };
        assert!(pager.handle_mouse(scroll_down));
        assert_eq!(pager.top_line, 4);

        let scroll_up = MouseEvent {
            kind: MouseEventKind::ScrollUp,
            column: 10,
            row: 5,
            modifiers: KeyModifiers::NONE,
        };
        assert!(pager.handle_mouse(scroll_up));
        assert_eq!(pager.top_line, 1);
        // Scrolling up at line 1 is a no-op
        assert!(!pager.handle_mouse(scroll_up));

        // Scrolling down repeatedly past the bottom clamps at max_wheel so a single
        // ScrollUp immediately moves back up without unwinding overshoot.
        let max_wheel = pager
            .total
            .saturating_sub(pager.page_rows)
            .saturating_add(1)
            .max(1);
        for _ in 0..50 {
            pager.handle_mouse(scroll_down);
        }
        assert_eq!(pager.top_line, max_wheel);
        assert!(!pager.handle_mouse(scroll_down));
        assert!(pager.handle_mouse(scroll_up));
        assert_eq!(pager.top_line, max_wheel.saturating_sub(3).max(1));

        // Same-width resize (e.g. duplicate SIGWINCH or height-only change) skips rebuild_lines
        assert!(!pager.handle_resize_to(80, 30));
        assert_eq!(pager.rows, 30);
        assert_eq!(pager.page_rows, 29);

        // Actual column-width change triggers rebuild_lines
        assert!(pager.handle_resize_to(60, 30));
        assert_eq!(pager.cols, 60);
    }

    #[test]
    fn test_pager_exact_anchor_and_cross_file_short_id_jump() {
        let dir =
            std::env::temp_dir().join(format!("bmpager_exact_anchors_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let target_md = dir.join("setup.md");
        let mut content = String::from("# Setup\n\n");
        for i in 1..=25 {
            content.push_str(&format!("Filler line {i}.\n\n"));
        }
        content.push_str("<a id=\"custom-target\"></a>\nReached custom target!\n\n");
        content.push_str("## Deep Section Title {#short-id}\n\nDetails here.\n");
        std::fs::write(&target_md, &content).unwrap();

        let args = PagerArgs {
            markdown: true,
            ..PagerArgs::default()
        };
        let mut pager = Pager::new_with_raw(vec!["# Home".to_string()], "# Home".to_string(), args);
        pager.cols = 80;
        pager.rows = 12;
        pager.page_rows = 11;

        assert!(pager.open_local_file(target_md, Some("#short-id"), "Text For Link"));
        let expected_short = *pager.anchors.get("short-id").expect("short-id anchor");
        assert!(
            pager.top_line == expected_short
                || pager.top_line == pager.total.saturating_sub(pager.page_rows) + 1,
            "expected jump to short-id line {}, got top_line={}",
            expected_short,
            pager.top_line
        );

        assert!(pager.follow_anchor("#custom-target", "Jump", 1));
        let expected_custom = *pager
            .anchors
            .get("custom-target")
            .expect("custom-target anchor");
        assert_eq!(pager.top_line, expected_custom);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_left_click_follows_anchor_and_local_file_links() {
        let dir = std::env::temp_dir().join(format!("bmpager_click_link_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let other_md = dir.join("other.md");
        let mut other_content = String::from("# Other\n\n");
        for i in 1..=20 {
            other_content.push_str(&format!("Other filler {i}.\n\n"));
        }
        other_content.push_str("<a id=\"target\"></a>\n## Target Section\n\nArrived!\n");
        std::fs::write(&other_md, &other_content).unwrap();

        let index_md = dir.join("index.md");
        let mut index_content =
            String::from("# Index\n\n- [Jump Down](#bottom)\n- [Open Other](other.md#target)\n\n");
        for i in 1..=25 {
            index_content.push_str(&format!("Padding line {i}.\n\n"));
        }
        index_content.push_str("<a id=\"bottom\"></a>\n## Bottom\n\nEnd of file.\n");
        std::fs::write(&index_md, &index_content).unwrap();

        let args = PagerArgs {
            files: vec![index_md.clone()],
            markdown: true,
            ..PagerArgs::default()
        };
        let mut pager = Pager::new_with_raw(Vec::new(), index_content, args);
        pager.cols = 80;
        pager.rows = 15;
        pager.page_rows = 14;
        pager.rebuild_lines();

        // Find the rendered row containing the #bottom OSC 8 link
        let jump_row = pager
            .lines
            .iter()
            .position(|l| l.contains("#bottom"))
            .expect("rendered #bottom link");
        let jump_col = crate::ansi::strip_ansi(&pager.lines[jump_row])
            .find("Jump Down")
            .expect("Jump Down text");

        // Clicking empty space on status bar does nothing
        assert!(!pager.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 5,
            row: 14,
            modifiers: KeyModifiers::NONE,
        }));

        // Left-clicking "Jump Down" jumps to #bottom anchor
        assert!(pager.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: jump_col as u16 + 1,
            row: jump_row as u16,
            modifiers: KeyModifiers::NONE,
        }));
        let expected_bottom = *pager.anchors.get("bottom").expect("bottom anchor");
        assert_eq!(pager.top_line, expected_bottom);

        // Backspace returns to top_line = 1
        pager.go_back();
        assert_eq!(pager.top_line, 1);

        // Left-clicking "Open Other" opens other.md and jumps to #target
        let other_row = pager
            .lines
            .iter()
            .position(|l| l.contains("other.md#target"))
            .expect("rendered other.md#target link");
        let other_col = crate::ansi::strip_ansi(&pager.lines[other_row])
            .find("Open Other")
            .expect("Open Other text");
        assert!(pager.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: other_col as u16 + 1,
            row: other_row as u16,
            modifiers: KeyModifiers::NONE,
        }));
        assert_eq!(pager.target_file.as_deref(), Some(other_md.as_path()));
        let expected_target = *pager.anchors.get("target").expect("target anchor");
        assert_eq!(pager.top_line, expected_target);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_viewport_and_status_bar_theme_sgr_and_reset_reapplication() {
        let themes_path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../defaults/bashmenu.themes");
        let themes = bashmenu_core::load_themes(&themes_path).expect("load default themes");
        let qbasic = themes.get("qbasic").expect("qbasic theme must exist");
        let styles = bashmenu_tui::ResolvedThemeStyles::from_theme(qbasic, true);

        let pager = Pager::new(vec!["hello".to_string()], PagerArgs::default())
            .with_theme_styles(styles.clone());
        let base_sgr = pager.viewport_base_sgr();
        assert!(
            base_sgr.starts_with("\x1b[") && base_sgr.ends_with('m'),
            "Expected non-empty viewport SGR for qbasic theme, got {base_sgr:?}"
        );
        let bar_sgr = pager.status_bar_sgr();
        assert!(
            bar_sgr.starts_with("\x1b[") && bar_sgr.ends_with('m') && bar_sgr != "\x1b[7m",
            "Expected themed status bar SGR for qbasic theme, got {bar_sgr:?}"
        );

        let line = "\x1b[1mTitle\x1b[0m plain";
        let reapplied = Pager::reapply_viewport_sgr(line, &base_sgr);
        assert_eq!(
            reapplied.as_ref(),
            format!("\x1b[1mTitle\x1b[0m{} plain", base_sgr)
        );

        // --no-color strips viewport SGR and falls back to monochrome reverse-video bar
        let mono_args = PagerArgs {
            strip_colors: true,
            ..Default::default()
        };
        let mono_pager = Pager::new(vec!["hello".to_string()], mono_args).with_theme_styles(styles);
        assert!(mono_pager.viewport_base_sgr().is_empty());
        assert_eq!(mono_pager.status_bar_sgr(), "\x1b[7m");
    }
}

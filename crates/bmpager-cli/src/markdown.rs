//! Markdown renderer using `pulldown-cmark` producing styled ANSI terminal output.

use bashmenu_core::{detect_syntax, highlight_text_lines, SyntaxToken};
use bashmenu_tui::ResolvedSyntaxPalette;
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use unicode_width::UnicodeWidthStr;

/// Maximum bytes downloaded for a single remote Markdown image (10 MiB).
const MAX_REMOTE_IMAGE_BYTES: u64 = 10 * 1024 * 1024;
/// Global HTTP timeout for fetching a single remote Markdown image.
const REMOTE_IMAGE_TIMEOUT_SECS: u64 = 5;
/// Maximum decoded frames retained for a single animated GIF (longer GIFs are
/// evenly stride-sampled across their full duration rather than truncated).
const MAX_GIF_FRAMES: usize = 1000;

/// Controls how multi-frame animated GIFs are decoded during Markdown rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GifDecodeMode {
    /// Decode only frame 0 as a static image (ideal for non-TTY passthrough).
    StaticFirstFrame,
    /// Decode frame 0 immediately and decode remaining frames on a background
    /// thread so interactive startup is instantaneous.
    BackgroundStream,
    /// Decode all frames synchronously (used by deterministic tests and
    /// backwards-compatible callers).
    SyncAll,
}

/// A single pre-rendered half-block ANSI GIF frame paired with its display delay.
pub type GifFrame = (Vec<String>, Duration);

/// Thread-safe slot holding remaining GIF frames once decoded in the background.
type GifFrameSlot = Arc<Mutex<Option<Vec<GifFrame>>>>;

/// Shared handle receiving remaining animated GIF frames decoded on a background
/// worker thread.
#[derive(Debug, Clone)]
pub struct PendingGifFrames {
    /// Completed frames (`1..N`) once background decoding finishes.
    slot: GifFrameSlot,
    /// Set to `true` when the background worker has finished (with or without
    /// extra frames).
    done: Arc<AtomicBool>,
    /// Set to `true` to cooperatively cancel background decoding (e.g. on exit
    /// or resize).
    cancel: Arc<AtomicBool>,
}

impl PendingGifFrames {
    /// Signals the background GIF decoder thread to stop early.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Returns `true` if the background GIF decoder thread has finished.
    pub fn is_done(&self) -> bool {
        self.done.load(Ordering::Acquire)
    }

    /// Takes the decoded frames if the background worker has finished.
    pub fn take_ready(&self) -> Option<Vec<(Vec<String>, Duration)>> {
        if !self.is_done() {
            return None;
        }
        self.slot.lock().ok().and_then(|mut guard| guard.take())
    }
}

/// Pre-rendered multi-frame GIF animation anchored at a line index in the document.
#[derive(Debug, Clone)]
pub struct AnimatedImage {
    /// 0-based starting line index in the rendered document.
    pub start_line: usize,
    /// Pre-rendered half-block ANSI frames paired with per-frame display durations.
    pub frames: Vec<(Vec<String>, Duration)>,
    /// Active frame index (`0..frames.len()`).
    pub current_frame: usize,
    /// Next scheduled frame advance time.
    pub next_tick: Instant,
    /// Optional background decoder delivering frames `1..N` asynchronously.
    pub pending: Option<PendingGifFrames>,
}

impl AnimatedImage {
    /// Polls any attached background GIF decoder and appends newly decoded
    /// frames. Returns `true` if new frames were integrated.
    pub fn poll_pending(&mut self) -> bool {
        let Some(ref pending) = self.pending else {
            return false;
        };
        if !pending.is_done() {
            return false;
        }
        let extra = pending.take_ready();
        self.pending = None;
        if let Some(frames) = extra {
            if !frames.is_empty() {
                self.frames.extend(frames);
                return true;
            }
        }
        false
    }

    /// Signals any in-flight background GIF decoder thread to stop.
    pub fn cancel_pending(&self) {
        if let Some(ref pending) = self.pending {
            pending.cancel();
        }
    }
}

/// Inline full-resolution PNG image placed via the Kitty Graphics Protocol
/// (Kitty, Ghostty, WezTerm) inside reserved blank lines of a Markdown document.
#[derive(Debug, Clone)]
pub struct InlineKittyImage {
    /// Unique Kitty image ID (`>= 100`, separate from wallpaper ID `1`).
    pub id: u32,
    /// 0-based line index in [`RenderedMarkdown::text`] where this image starts.
    pub start_line: usize,
    /// Number of terminal rows reserved for this image.
    pub rows: usize,
    /// Number of terminal columns wide this image spans.
    pub cols: usize,
    /// Pixel width of `png_bytes`.
    pub pixel_w: u32,
    /// Pixel height of `png_bytes`.
    pub pixel_h: u32,
    /// Encoded PNG bytes transmitted once to Kitty's image cache.
    pub png_bytes: Vec<u8>,
}

/// Rendered Markdown output paired with any embedded animated GIFs, Kitty
/// inline PNG images, and exact anchor targets (`<a id="...">`, `{#short-id}`, heading slugs).
#[derive(Debug, Clone)]
pub struct RenderedMarkdown {
    /// Full ANSI-formatted Markdown document (with frame 0 embedded for GIFs).
    pub text: String,
    /// Multi-frame animated GIFs present in the document.
    pub animations: Vec<AnimatedImage>,
    /// Full-resolution inline PNG images rendered via Kitty Graphics Protocol.
    pub kitty_images: Vec<InlineKittyImage>,
    /// Exact anchor ID (lowercased, without leading `#`) → 1-indexed rendered line.
    pub anchors: HashMap<String, usize>,
}

/// Render Markdown string into terminal ANSI text wrapped to `terminal_width`.
#[allow(dead_code)]
pub fn render_markdown(source: &str, terminal_width: usize) -> String {
    render_markdown_with_options(source, terminal_width, None, true, false)
}

/// Render Markdown string into terminal ANSI text wrapped to `terminal_width`,
/// resolving relative `![alt](path)` image tags against `base_dir` and rendering
/// them via Unicode half-block TrueColor ANSI when `allow_images` is `true`.
/// Remote `http(s)://` images are only fetched when `allow_remote_images` is `true`.
#[allow(dead_code)]
pub fn render_markdown_with_options(
    source: &str,
    terminal_width: usize,
    base_dir: Option<&Path>,
    allow_images: bool,
    allow_remote_images: bool,
) -> String {
    render_markdown_full(
        source,
        terminal_width,
        base_dir,
        allow_images,
        allow_remote_images,
    )
    .text
}

/// Render Markdown string into ANSI text plus any decoded multi-frame GIF animations
/// using the default syntax palette.
#[allow(dead_code)]
pub fn render_markdown_full(
    source: &str,
    terminal_width: usize,
    base_dir: Option<&Path>,
    allow_images: bool,
    allow_remote_images: bool,
) -> RenderedMarkdown {
    render_markdown_themed(
        source,
        terminal_width,
        base_dir,
        allow_images,
        allow_remote_images,
        &ResolvedSyntaxPalette::default(),
        true,
    )
}

/// Render Markdown string into ANSI text using the active `ResolvedSyntaxPalette`
/// and optional `syntect` fenced code-block syntax highlighting.
pub fn render_markdown_themed(
    source: &str,
    terminal_width: usize,
    base_dir: Option<&Path>,
    allow_images: bool,
    allow_remote_images: bool,
    palette: &ResolvedSyntaxPalette,
    highlight_code_blocks: bool,
) -> RenderedMarkdown {
    render_markdown_themed_with_gif_mode(
        source,
        terminal_width,
        base_dir,
        allow_images,
        allow_remote_images,
        palette,
        highlight_code_blocks,
        GifDecodeMode::SyncAll,
    )
}

/// Render Markdown string into ANSI text using the active `ResolvedSyntaxPalette`,
/// optional `syntect` fenced code-block syntax highlighting, and explicit
/// animated GIF decoding strategy.
#[allow(clippy::too_many_arguments)]
pub fn render_markdown_themed_with_gif_mode(
    source: &str,
    terminal_width: usize,
    base_dir: Option<&Path>,
    allow_images: bool,
    allow_remote_images: bool,
    palette: &ResolvedSyntaxPalette,
    highlight_code_blocks: bool,
    gif_mode: GifDecodeMode,
) -> RenderedMarkdown {
    let width = terminal_width.clamp(40, 160);
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);
    options.insert(Options::ENABLE_HEADING_ATTRIBUTES);

    // CommonMark §2.3 (Insecure characters): replace U+0000 (and our internal
    // PREFORMATTED_CELL_ROW sentinel U+0001) with U+FFFD (zero-copy when absent).
    let sanitized: std::borrow::Cow<'_, str> = if source.contains(['\0', PREFORMATTED_CELL_ROW]) {
        std::borrow::Cow::Owned(source.replace(['\0', PREFORMATTED_CELL_ROW], "\u{FFFD}"))
    } else {
        std::borrow::Cow::Borrowed(source)
    };
    let source = sanitized.as_ref();

    let predecoded_images = if allow_images {
        predecode_markdown_images(
            source,
            options,
            width,
            base_dir,
            allow_remote_images,
            gif_mode,
        )
    } else {
        HashMap::new()
    };

    let parser = Parser::new_ext(source, options);
    let mut renderer = MarkdownRenderer::new(
        width,
        base_dir.map(Path::to_path_buf),
        allow_images,
        allow_remote_images,
        palette.clone(),
        highlight_code_blocks,
        predecoded_images,
    );
    renderer.run(parser);
    renderer.finish_full()
}

/// Pre-decoded result for a Markdown image destination computed ahead of time
/// (in parallel when a document references multiple images).
#[derive(Clone)]
enum PredecodedImage {
    /// Crisp 3-row Option B SVG badge (`([top, mid, bot], visual_width)`).
    SvgBadge([String; 3], usize),
    /// Static half-block ANSI image lines.
    HalfBlocks(Vec<String>),
    /// Full-resolution PNG image for Kitty Graphics Protocol inline placement.
    KittyPng {
        png_bytes: Vec<u8>,
        pixel_w: u32,
        pixel_h: u32,
        cols: usize,
        rows: usize,
    },
    /// Animated GIF with immediate initial frames and optional background stream.
    AnimatedGif {
        frames: Vec<(Vec<String>, Duration)>,
        pending: Option<PendingGifFrames>,
    },
    /// Image could not be fetched or decoded; emit text fallback.
    Fallback,
}

/// Stateful Markdown stream renderer converting Pulldown-Cmark events to ANSI-styled terminal text.
struct MarkdownRenderer {
    /// Terminal viewport column width for word wrapping
    width: usize,
    /// Accumulated ANSI output buffer
    output: String,
    /// Current pending visual line buffer
    current_line: String,
    /// Cached visual display width of `current_line` in terminal cells
    current_line_vis: usize,
    /// Active heading level being processed
    heading_level: Option<HeadingLevel>,
    /// Optional explicit heading ID from `{#short-id}` or `<h2 id="...">`
    heading_id: Option<String>,
    /// Accumulated heading text
    heading_text: String,
    /// Pre-Unicode-font raw heading text used for stable `#anchor` slugification
    heading_raw_text: String,
    /// Exact anchor map: lowercased anchor ID -> 1-indexed rendered line number
    anchors: HashMap<String, usize>,
    /// Whether parser is currently inside a fenced code block
    in_code_block: bool,
    /// Accumulated code block text
    code_block_text: String,
    /// Optional language info string on the active fenced code block (e.g. `"rust"`, `"bash"`)
    code_block_lang: Option<String>,
    /// Active theme syntax palette for headings, links, inline code, quotes, and fenced code
    palette: ResolvedSyntaxPalette,
    /// Whether to apply `syntect` syntax highlighting to fenced code blocks
    highlight_code_blocks: bool,
    /// Active list nesting stack (unordered vs ordered with item index)
    list_stack: Vec<ListState>,
    /// Whether the next emitted token in a list item should print the item marker
    pending_list_marker: bool,
    /// Pending GFM task list checkbox state (`Some(true)` = `[x]`, `Some(false)` = `[ ]`)
    pending_task_marker: Option<bool>,
    /// Whether a space should be inserted before the next inline token on the current line
    pending_space: bool,
    /// Target URL for markdown links being rendered
    link_url: Option<String>,
    /// Whether at least one token of the active `link_url` has already been
    /// emitted on `current_line` (so intra-link spaces stay underlined and clickable)
    link_emitted_in_span: bool,
    /// Target path/URL for a markdown image tag currently being parsed
    image_dest: Option<String>,
    /// Accumulated alt text for the active markdown image tag
    image_alt: String,
    /// Optional base directory for resolving relative image paths
    #[allow(dead_code)]
    base_dir: Option<PathBuf>,
    /// Whether ANSI half-block image rendering is enabled (false under `--no-color`)
    allow_images: bool,
    /// Whether remote `http(s)://` image fetching into `{cache_dir}/images` is enabled
    allow_remote_images: bool,
    /// Pre-decoded images keyed by trimmed Markdown destination string
    predecoded_images: HashMap<String, PredecodedImage>,
    /// Pending 3-row crisp SVG badges (`([top, mid, bot], visual_width)`) to render side-by-side
    pending_badges: Vec<([String; 3], usize)>,
    /// Multi-frame animated GIFs collected during rendering
    animations: Vec<AnimatedImage>,
    /// Full-resolution inline Kitty PNG images collected during rendering
    kitty_images: Vec<InlineKittyImage>,
    /// Whether parser is inside a markdown table
    in_table: bool,
    /// Whether parser is currently in the table header row
    table_head: bool,
    /// Column alignments for the active GFM table
    table_alignments: Vec<pulldown_cmark::Alignment>,
    /// Collected table row cells
    table_rows: Vec<Vec<String>>,
    /// Current table row cells accumulator
    current_row: Vec<String>,
    /// Current cell text accumulator
    current_cell: String,
    /// Bold text modifier state
    bold: bool,
    /// Italic text modifier state
    italic: bool,
    /// Underline text modifier state (e.g. `<u>`)
    underline: bool,
    /// Strikethrough text modifier state
    strikethrough: bool,
    /// Inline HTML `<code>` / `<kbd>` state
    in_html_code: bool,
    /// Whether parser is currently inside an HTML `<pre>` block
    in_html_pre: bool,
    /// Accumulated HTML `<pre>` block text
    html_pre_text: String,
    /// Active HTML horizontal alignment stack
    align_stack: Vec<bashmenu_core::Align>,
    /// Active HTML reading direction stack (`ltr` / `rtl`)
    dir_stack: Vec<bashmenu_core::TextDir>,
    /// Active HTML `<font face="...">` / `font="..."` / `unicode-font="..."` stack
    html_font_stack: Vec<(String, Option<ActiveFont>)>,
    /// Active BBCode `[font=...]` / `[ufont=...]` stack
    bbcode_font_stack: Vec<ActiveFont>,
    /// Buffered styled text chunks accumulated while `UnicodeFont::Flip` is active
    /// so styled spans like `[font=flip]Hello **World**![/font]` reverse as a whole.
    flip_chunks: Vec<FlipChunk>,
    /// Blockquote nesting depth (`0` = outside blockquote)
    blockquote_depth: usize,
}

/// Active list context state in markdown rendering.
#[derive(Clone, Copy)]
enum ListState {
    /// Unordered bulleted list (`*` or `-`)
    Unordered,
    /// Ordered numbered list with current integer item number
    Ordered(u64),
}

/// Sentinel prefix for preformatted multi-row table cell lines (e.g. `BigFont`
/// block art) so `flush_table` and `wrap_cell_text` preserve leading spaces and
/// clip instead of word-wrapping across glyph columns.
const PREFORMATTED_CELL_ROW: char = '\x01';

/// Active inline or block font resolved from `[font=...]` / `[ufont=...]` or
/// HTML `<font face="...">` / `font="..."` / `unicode-font="..."`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActiveFont {
    /// Single-row Unicode character transform (27 styles).
    Unicode(bashmenu_tui::UnicodeFont),
    /// Multi-row (or plain `system`) block-glyph big font (9 styles).
    Big(bashmenu_tui::big_font::BigFontStyle),
}

impl ActiveFont {
    /// Resolves a font name: checks the 27 single-row `UnicodeFont` styles first
    /// (preserving `7seg` -> `UnicodeFont::Segmented`), then falls back to the 9
    /// `BigFontStyle` styles (`system`, `mini`, `thin`, `retro`, `led`, `led-bold`,
    /// `block`, `compact`, `tall`).
    fn parse(name: &str) -> Option<Self> {
        if let Some(uf) = bashmenu_tui::UnicodeFont::parse(name) {
            Some(Self::Unicode(uf))
        } else {
            let norm = name.trim().trim_matches('"').trim_matches('\'');
            match bashmenu_tui::big_font::BigFontStyle::parse(norm)? {
                bashmenu_tui::big_font::BigFontStyle::Unicode(uf) => Some(Self::Unicode(uf)),
                big => Some(Self::Big(big)),
            }
        }
    }

    fn is_flip(self) -> bool {
        matches!(self, Self::Unicode(bashmenu_tui::UnicodeFont::Flip))
    }
}

/// A styled text fragment buffered while `UnicodeFont::Flip` is active.
struct FlipChunk {
    text: String,
    bold: bool,
    italic: bool,
    underline: bool,
    strikethrough: bool,
    link_url: Option<String>,
}

impl MarkdownRenderer {
    /// Initializes a new MarkdownRenderer with the given viewport column width.
    fn new(
        width: usize,
        base_dir: Option<PathBuf>,
        allow_images: bool,
        allow_remote_images: bool,
        palette: ResolvedSyntaxPalette,
        highlight_code_blocks: bool,
        predecoded_images: HashMap<String, PredecodedImage>,
    ) -> Self {
        Self {
            width,
            output: String::new(),
            current_line: String::new(),
            current_line_vis: 0,
            heading_level: None,
            heading_id: None,
            heading_text: String::new(),
            heading_raw_text: String::new(),
            anchors: HashMap::new(),
            in_code_block: false,
            code_block_text: String::new(),
            code_block_lang: None,
            palette,
            highlight_code_blocks,
            list_stack: Vec::new(),
            pending_list_marker: false,
            pending_task_marker: None,
            pending_space: false,
            link_url: None,
            link_emitted_in_span: false,
            image_dest: None,
            image_alt: String::new(),
            base_dir,
            allow_images,
            allow_remote_images,
            predecoded_images,
            pending_badges: Vec::new(),
            animations: Vec::new(),
            kitty_images: Vec::new(),
            in_table: false,
            table_head: false,
            table_alignments: Vec::new(),
            table_rows: Vec::new(),
            current_row: Vec::new(),
            current_cell: String::new(),
            bold: false,
            italic: false,
            underline: false,
            strikethrough: false,
            in_html_code: false,
            in_html_pre: false,
            html_pre_text: String::new(),
            align_stack: Vec::new(),
            dir_stack: Vec::new(),
            html_font_stack: Vec::new(),
            bbcode_font_stack: Vec::new(),
            flip_chunks: Vec::new(),
            blockquote_depth: 0,
        }
    }

    /// Returns the currently active font (BBCode `[font=...]` takes precedence
    /// over enclosing HTML `<font face="...">` / `font="..."` / `unicode-font="..."`).
    fn active_font(&self) -> Option<ActiveFont> {
        self.bbcode_font_stack
            .last()
            .copied()
            .or_else(|| self.html_font_stack.iter().rev().find_map(|(_, f)| *f))
    }

    /// Parses inline `[font=<name>]` / `[ufont=<name>]` / `[/font]` / `[/ufont]`
    /// BBCode tags and applies the active [`ActiveFont`] (from BBCode or
    /// enclosing HTML `<font>`).
    ///
    /// When `allow_big_multiline` is true (table cells), multi-row `BigFontStyle`
    /// segments expand into [`PREFORMATTED_CELL_ROW`]-prefixed lines joined by
    /// `'\n'`. When false (single-line headings), `BigFontStyle` tags are stripped
    /// cleanly to plain text.
    fn apply_fonts(&mut self, text: &str, allow_big_multiline: bool) -> String {
        if self.active_font().is_none() && !text.contains('[') {
            return text.to_string();
        }
        let enabled = bashmenu_tui::unicode_fonts_enabled();
        let mut out = String::with_capacity(text.len());
        let bytes = text.as_bytes();
        let mut seg_start = 0usize;
        let mut i = 0usize;

        let flush_segment = |out: &mut String, seg: &str, font: Option<ActiveFont>| {
            if seg.is_empty() {
                return;
            }
            let is_multiline_big = matches!(
                font,
                Some(ActiveFont::Big(style))
                    if allow_big_multiline
                        && style != bashmenu_tui::big_font::BigFontStyle::System
            );
            if !is_multiline_big {
                let prev_is_preformatted = out
                    .rsplit('\n')
                    .next()
                    .is_some_and(|l| l.starts_with(PREFORMATTED_CELL_ROW));
                if prev_is_preformatted {
                    if seg.trim().is_empty() {
                        return;
                    }
                    out.push('\n');
                }
            }
            match font {
                Some(ActiveFont::Unicode(uf)) if enabled => {
                    out.push_str(&uf.transform(seg));
                }
                Some(ActiveFont::Big(style))
                    if allow_big_multiline
                        && style != bashmenu_tui::big_font::BigFontStyle::System =>
                {
                    for raw_line in seg.split('\n') {
                        let trimmed = raw_line.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        if !out.is_empty() && !out.ends_with('\n') {
                            out.push('\n');
                        }
                        let rows = bashmenu_tui::big_font::render_big_text(trimmed, style);
                        for (idx, row) in rows.into_iter().enumerate() {
                            if idx > 0 {
                                out.push('\n');
                            }
                            out.push(PREFORMATTED_CELL_ROW);
                            out.push_str(&row);
                        }
                    }
                }
                _ => out.push_str(seg),
            }
        };

        while i < bytes.len() {
            if bytes[i] == b'[' {
                if let Some(rel_end) = text[i + 1..].find(']') {
                    let close_idx = i + 1 + rel_end;
                    let inner = text[i + 1..close_idx].trim();
                    let lower = inner.to_ascii_lowercase();
                    if lower == "/font" || lower == "/ufont" {
                        flush_segment(&mut out, &text[seg_start..i], self.active_font());
                        self.bbcode_font_stack.pop();
                        i = close_idx + 1;
                        seg_start = i;
                        continue;
                    } else if let Some(font_name) = lower
                        .strip_prefix("font=")
                        .or_else(|| lower.strip_prefix("ufont="))
                    {
                        if let Some(af) = ActiveFont::parse(font_name.trim()) {
                            flush_segment(&mut out, &text[seg_start..i], self.active_font());
                            self.bbcode_font_stack.push(af);
                            i = close_idx + 1;
                            seg_start = i;
                            continue;
                        }
                    }
                }
            }
            let ch_len = text[i..].chars().next().map_or(1, char::len_utf8);
            i += ch_len;
        }
        flush_segment(&mut out, &text[seg_start..], self.active_font());
        out
    }

    /// Appends `text` into `self.current_cell` with `[font=...]` / `<font>`
    /// handling and optional inline ANSI styles (applied inside each
    /// [`PREFORMATTED_CELL_ROW`]-prefixed line so table wrapping preserves them).
    fn push_table_cell_text(&mut self, text: &str, apply_inline_styles: bool) {
        let transformed = self.apply_fonts(text, true);
        if transformed.is_empty() {
            return;
        }
        let has_preformatted = transformed.contains(PREFORMATTED_CELL_ROW);
        let style_line = |line: &str| -> String {
            if !apply_inline_styles {
                return line.to_string();
            }
            let mut formatted = String::new();
            if self.bold {
                formatted.push_str("\x1b[1m");
            }
            if self.italic {
                formatted.push_str("\x1b[3m");
            }
            if self.strikethrough {
                formatted.push_str("\x1b[9m");
            }
            if let Some(ref url) = self.link_url {
                let link_esc = self.palette.ansi_escape_for_token(
                    SyntaxToken::Link,
                    self.bold,
                    self.italic,
                    true,
                    false,
                );
                formatted.push_str(&format!(
                    "\x1b]8;;{}\x1b\\{}{}\x1b[0m\x1b]8;;\x1b\\",
                    url, link_esc, line
                ));
            } else {
                formatted.push_str(line);
            }
            if (self.bold || self.italic || self.strikethrough) && self.link_url.is_none() {
                formatted.push_str("\x1b[0m");
            }
            formatted
        };

        if !has_preformatted {
            let prev_is_preformatted = self
                .current_cell
                .rsplit('\n')
                .next()
                .is_some_and(|l| l.starts_with(PREFORMATTED_CELL_ROW));
            if prev_is_preformatted && !transformed.trim().is_empty() {
                self.current_cell.push('\n');
            }
            self.current_cell.push_str(&style_line(&transformed));
            return;
        }

        for (idx, line) in transformed.split('\n').enumerate() {
            if idx > 0 {
                self.current_cell.push('\n');
            }
            if let Some(raw) = line.strip_prefix(PREFORMATTED_CELL_ROW) {
                if !self.current_cell.is_empty() && !self.current_cell.ends_with('\n') {
                    self.current_cell.push('\n');
                }
                self.current_cell.push(PREFORMATTED_CELL_ROW);
                self.current_cell.push_str(&style_line(raw));
            } else {
                self.current_cell.push_str(&style_line(line));
            }
        }
    }

    /// Emits a multi-row `BigFontStyle` text block in body context as unwrapped
    /// lines, respecting active blockquote/list prefixes, alignment, and inline
    /// ANSI styles.
    fn emit_big_font_block(&mut self, seg: &str, style: bashmenu_tui::big_font::BigFontStyle) {
        for raw_line in seg.split('\n') {
            let trimmed = raw_line.trim();
            if trimmed.is_empty() {
                continue;
            }
            self.flush_line();
            let rows = bashmenu_tui::big_font::render_big_text(trimmed, style);
            for (row_idx, row) in rows.into_iter().enumerate() {
                let is_continuation = row_idx > 0 || !self.pending_list_marker;
                let prefix_vis = self.write_line_prefix(is_continuation);
                let row_vis = crate::ansi::visual_width(&row);

                let mut styled = String::new();
                if self.bold {
                    styled.push_str("\x1b[1m");
                }
                if self.italic {
                    styled.push_str("\x1b[3m");
                }
                if self.underline {
                    styled.push_str("\x1b[4m");
                }
                if self.strikethrough {
                    styled.push_str("\x1b[9m");
                }
                if let Some(ref url) = self.link_url {
                    let link_esc = self.palette.ansi_escape_for_token(
                        SyntaxToken::Link,
                        self.bold,
                        self.italic,
                        true,
                        false,
                    );
                    styled.push_str(&format!(
                        "\x1b]8;;{}\x1b\\{}{}\x1b[0m\x1b]8;;\x1b\\",
                        url, link_esc, row
                    ));
                } else {
                    styled.push_str(&row);
                    if self.bold || self.italic || self.underline || self.strikethrough {
                        styled.push_str("\x1b[0m");
                    }
                }

                self.current_line.push_str(&styled);
                self.current_line_vis = prefix_vis + row_vis;
                self.flush_line();
            }
        }
    }

    /// Flushes any buffered `UnicodeFont::Flip` styled chunks in reverse order
    /// so `[font=flip]Hello **World**![/font]` reverses across style boundaries.
    fn flush_flip_chunks(&mut self) {
        if self.flip_chunks.is_empty() {
            return;
        }
        let chunks = std::mem::take(&mut self.flip_chunks);
        let saved = (
            self.bold,
            self.italic,
            self.underline,
            self.strikethrough,
            self.link_url.take(),
        );
        for chunk in chunks.into_iter().rev() {
            self.bold = chunk.bold;
            self.italic = chunk.italic;
            self.underline = chunk.underline;
            self.strikethrough = chunk.strikethrough;
            self.link_url = chunk.link_url;
            self.emit_styled_text_direct(&chunk.text);
        }
        self.bold = saved.0;
        self.italic = saved.1;
        self.underline = saved.2;
        self.strikethrough = saved.3;
        self.link_url = saved.4;
    }

    /// Emits body text with inline `[font=...]` / `<font>` handling, buffering
    /// styled runs when `UnicodeFont::Flip` is active so phrase reversal spans
    /// across bold/italic/link boundaries, and expanding multi-row `BigFontStyle`
    /// segments as unwrapped block lines.
    fn emit_body_text_with_fonts(&mut self, text: &str) {
        if self.active_font().is_none() && self.flip_chunks.is_empty() && !text.contains('[') {
            self.emit_styled_text_direct(text);
            return;
        }
        let enabled = bashmenu_tui::unicode_fonts_enabled();
        let bytes = text.as_bytes();
        let mut seg_start = 0usize;
        let mut i = 0usize;

        let emit_seg = |this: &mut Self, seg: &str| {
            if seg.is_empty() {
                return;
            }
            let font = this.active_font();
            if enabled && font.is_some_and(ActiveFont::is_flip) {
                this.flip_chunks.push(FlipChunk {
                    text: bashmenu_tui::UnicodeFont::Flip.transform(seg),
                    bold: this.bold,
                    italic: this.italic,
                    underline: this.underline,
                    strikethrough: this.strikethrough,
                    link_url: this.link_url.clone(),
                });
            } else {
                this.flush_flip_chunks();
                match font {
                    Some(ActiveFont::Unicode(uf)) if enabled => {
                        let transformed = uf.transform(seg);
                        this.emit_styled_text_direct(&transformed);
                    }
                    Some(ActiveFont::Big(style))
                        if style != bashmenu_tui::big_font::BigFontStyle::System =>
                    {
                        this.emit_big_font_block(seg, style);
                    }
                    _ => this.emit_styled_text_direct(seg),
                }
            }
        };

        while i < bytes.len() {
            if bytes[i] == b'[' {
                if let Some(rel_end) = text[i + 1..].find(']') {
                    let close_idx = i + 1 + rel_end;
                    let inner = text[i + 1..close_idx].trim();
                    let lower = inner.to_ascii_lowercase();
                    if lower == "/font" || lower == "/ufont" {
                        emit_seg(self, &text[seg_start..i]);
                        let was_flip = self.active_font().is_some_and(ActiveFont::is_flip);
                        self.bbcode_font_stack.pop();
                        if was_flip && !self.active_font().is_some_and(ActiveFont::is_flip) {
                            self.flush_flip_chunks();
                        }
                        i = close_idx + 1;
                        seg_start = i;
                        continue;
                    } else if let Some(font_name) = lower
                        .strip_prefix("font=")
                        .or_else(|| lower.strip_prefix("ufont="))
                    {
                        if let Some(af) = ActiveFont::parse(font_name.trim()) {
                            emit_seg(self, &text[seg_start..i]);
                            let was_flip = self.active_font().is_some_and(ActiveFont::is_flip);
                            self.bbcode_font_stack.push(af);
                            if was_flip && !af.is_flip() {
                                self.flush_flip_chunks();
                            }
                            i = close_idx + 1;
                            seg_start = i;
                            continue;
                        }
                    }
                }
            }
            let ch_len = text[i..].chars().next().map_or(1, char::len_utf8);
            i += ch_len;
        }
        emit_seg(self, &text[seg_start..]);
    }

    /// Strips valid `[font=...]`/`[ufont=...]`/`[/font]`/`[/ufont]` tags without
    /// applying Unicode substitution (used for stable heading anchor slugs).
    fn strip_font_bbcode_tags(text: &str) -> String {
        if !text.contains('[') {
            return text.to_string();
        }
        let mut out = String::with_capacity(text.len());
        let bytes = text.as_bytes();
        let mut seg_start = 0usize;
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i] == b'[' {
                if let Some(rel_end) = text[i + 1..].find(']') {
                    let close_idx = i + 1 + rel_end;
                    let lower = text[i + 1..close_idx].trim().to_ascii_lowercase();
                    let is_font_tag = lower == "/font"
                        || lower == "/ufont"
                        || lower
                            .strip_prefix("font=")
                            .or_else(|| lower.strip_prefix("ufont="))
                            .is_some_and(|n| ActiveFont::parse(n.trim()).is_some());
                    if is_font_tag {
                        out.push_str(&text[seg_start..i]);
                        i = close_idx + 1;
                        seg_start = i;
                        continue;
                    }
                }
            }
            let ch_len = text[i..].chars().next().map_or(1, char::len_utf8);
            i += ch_len;
        }
        out.push_str(&text[seg_start..]);
        out
    }

    /// Returns the 1-indexed line number where the next emitted output line will land.
    fn current_output_line_no(&self) -> usize {
        self.output.bytes().filter(|&b| b == b'\n').count() + 1
    }

    /// Records an exact anchor identifier (first occurrence wins).
    fn record_anchor(&mut self, raw_id: &str) {
        let norm = raw_id.trim().trim_start_matches('#').to_ascii_lowercase();
        if !norm.is_empty() {
            let line_no = self.current_output_line_no();
            self.anchors.entry(norm).or_insert(line_no);
        }
    }

    /// Returns the active resolved physical alignment from the HTML align/dir stacks.
    fn active_resolved_align(&self) -> bashmenu_core::ResolvedAlign {
        let align = self
            .align_stack
            .last()
            .copied()
            .unwrap_or(bashmenu_core::Align::Start);
        let dir = self
            .dir_stack
            .last()
            .copied()
            .unwrap_or(bashmenu_core::TextDir::Ltr);
        bashmenu_core::resolve_align(align, dir)
    }

    /// Flushes any accumulated 3-row Option B SVG badges horizontally side-by-side,
    /// wrapping to a new 3-row strip if the row exceeds `self.width`.
    fn flush_badges(&mut self) {
        if self.pending_badges.is_empty() {
            return;
        }
        let badges = std::mem::take(&mut self.pending_badges);
        if !self.output.is_empty() && !self.output.ends_with("\n\n") {
            if !self.output.ends_with('\n') {
                self.output.push('\n');
            }
            self.output.push('\n');
        }

        let mut row0 = String::new();
        let mut row1 = String::new();
        let mut row2 = String::new();
        let mut cur_w = 0usize;

        for (rows, bw) in badges {
            let sep_w = if cur_w > 0 { 1 } else { 0 };
            if cur_w > 0 && cur_w + sep_w + bw > self.width {
                let _ = write!(self.output, "{row0}\x1b[0m\n{row1}\x1b[0m\n{row2}\x1b[0m\n");
                row0.clear();
                row1.clear();
                row2.clear();
                cur_w = 0;
            }
            if cur_w > 0 {
                row0.push_str("\x1b[0m ");
                row1.push_str("\x1b[0m ");
                row2.push_str("\x1b[0m ");
                cur_w += 1;
            }
            row0.push_str(&rows[0]);
            row1.push_str(&rows[1]);
            row2.push_str(&rows[2]);
            cur_w += bw;
        }
        if cur_w > 0 {
            let _ = write!(self.output, "{row0}\x1b[0m\n{row1}\x1b[0m\n{row2}\x1b[0m\n");
        }
    }

    /// Appends the current accumulated line to the formatted output and clears the buffer.
    fn flush_line(&mut self) {
        if !self.current_line.is_empty() {
            self.flush_badges();
            let pad_left = match self.active_resolved_align() {
                bashmenu_core::ResolvedAlign::Left => 0,
                bashmenu_core::ResolvedAlign::Center => {
                    self.width.saturating_sub(self.current_line_vis) / 2
                }
                bashmenu_core::ResolvedAlign::Right => {
                    self.width.saturating_sub(self.current_line_vis)
                }
            };
            if pad_left > 0 {
                for _ in 0..pad_left {
                    self.output.push(' ');
                }
            }
            self.output.push_str(&self.current_line);
            self.output.push('\n');
            self.current_line.clear();
            self.current_line_vis = 0;
        } else {
            self.flush_badges();
        }
        self.pending_space = false;
    }

    /// Ensures the output stream ends with an empty paragraph separator line.
    fn ensure_blank_line(&mut self) {
        self.flush_line();
        if !self.output.is_empty() && !self.output.ends_with("\n\n") {
            self.output.push('\n');
        }
    }

    /// Writes the active blockquote and list prefixes into `self.current_line`
    /// and returns their visual column width.
    fn write_line_prefix(&mut self, is_continuation: bool) -> usize {
        let mut vis = 0usize;
        let quote_esc =
            self.palette
                .ansi_escape_for_token(SyntaxToken::Quote, false, false, false, false);
        for _ in 0..self.blockquote_depth {
            self.current_line
                .push_str(&format!("{}│ \x1b[0m", quote_esc));
            vis += 2;
        }
        if let Some(&state) = self.list_stack.last() {
            let nest_spaces = self.list_stack.len().saturating_sub(1) * 2;
            if nest_spaces > 0 {
                self.current_line.push_str(&" ".repeat(nest_spaces));
                vis += nest_spaces;
            }
            if !is_continuation && self.pending_list_marker {
                self.pending_list_marker = false;
                match state {
                    ListState::Unordered => {
                        self.current_line.push_str("  • ");
                        vis += 4;
                    }
                    ListState::Ordered(n) => {
                        let marker = format!(" {}. ", n);
                        vis += marker.len();
                        self.current_line.push_str(&marker);
                    }
                }
                if let Some(checked) = self.pending_task_marker.take() {
                    if checked {
                        let chk_esc = self.palette.ansi_escape_for_token(
                            SyntaxToken::String,
                            true,
                            false,
                            false,
                            false,
                        );
                        self.current_line
                            .push_str(&format!("{}[x]\x1b[0m ", chk_esc));
                    } else {
                        self.current_line.push_str("\x1b[2m[ ]\x1b[0m ");
                    }
                    vis += 4;
                }
            } else {
                self.current_line.push_str("    ");
                vis += 4;
            }
        }
        vis
    }

    /// Emits a styled token to the active line, inserting a space only when
    /// `self.pending_space` is set and wrapping cleanly when `self.width` is exceeded.
    fn emit_word(&mut self, word: &str) {
        self.flush_badges();
        let word_vis = crate::ansi::visual_width(word);

        if self.current_line.is_empty() {
            let prefix_vis = self.write_line_prefix(false);
            self.current_line.push_str(word);
            self.current_line_vis = prefix_vis + word_vis;
            self.pending_space = false;
            self.link_emitted_in_span = self.link_url.is_some();
        } else {
            let sep_w = usize::from(self.pending_space);
            if self.current_line_vis + sep_w + word_vis <= self.width {
                let mut merged_into_link = false;
                if self.pending_space && self.link_emitted_in_span {
                    if let Some(ref url) = self.link_url {
                        let open_osc = format!("\x1b]8;;{}\x1b\\", url);
                        let close_osc = "\x1b]8;;\x1b\\";
                        if self.current_line.ends_with(close_osc) && word.starts_with(&open_osc) {
                            let link_esc = self.palette.ansi_escape_for_token(
                                SyntaxToken::Link,
                                false,
                                false,
                                true,
                                false,
                            );
                            let after_open = &word[open_osc.len()..];
                            let reset_close = "\x1b[0m\x1b]8;;\x1b\\";
                            if self.current_line.ends_with(reset_close)
                                && after_open.starts_with(&link_esc)
                            {
                                let keep = self.current_line.len() - reset_close.len();
                                self.current_line.truncate(keep);
                                self.current_line.push(' ');
                                self.current_line.push_str(&after_open[link_esc.len()..]);
                            } else {
                                let keep = self.current_line.len() - close_osc.len();
                                self.current_line.truncate(keep);
                                self.current_line.push_str(&link_esc);
                                self.current_line.push(' ');
                                self.current_line.push_str("\x1b[0m");
                                self.current_line.push_str(after_open);
                            }
                            merged_into_link = true;
                        }
                    }
                }
                if !merged_into_link {
                    if self.pending_space {
                        self.current_line.push(' ');
                    }
                    self.current_line.push_str(word);
                }
                self.current_line_vis += sep_w + word_vis;
                self.pending_space = false;
                self.link_emitted_in_span = self.link_url.is_some();
            } else {
                self.flush_line();
                let indent_vis = self.write_line_prefix(true);
                self.current_line.push_str(word);
                self.current_line_vis = indent_vis + word_vis;
                self.pending_space = false;
                self.link_emitted_in_span = self.link_url.is_some();
            }
        }
    }

    /// Iterates over parser events and translates markdown elements into ANSI formatted terminal text.
    fn run<'a>(&mut self, parser: impl Iterator<Item = Event<'a>>) {
        let mut iter = parser.peekable();
        while let Some(raw_event) = iter.next() {
            // Coalesce consecutive `Event::Text` fragments that `pulldown_cmark`
            // splits around `[` / `]` / punctuation so inline `[font=...]...[/font]`
            // BBCode tags and `flip` spans stay intact.
            let event = match raw_event {
                Event::Text(first) => {
                    if matches!(iter.peek(), Some(Event::Text(_))) {
                        let mut combined = first.into_string();
                        while let Some(Event::Text(next)) =
                            iter.next_if(|e| matches!(e, Event::Text(_)))
                        {
                            combined.push_str(&next);
                        }
                        Event::Text(combined.into())
                    } else {
                        Event::Text(first)
                    }
                }
                other => other,
            };
            match event {
                Event::Start(Tag::Heading { level, id, .. }) => {
                    self.ensure_blank_line();
                    self.heading_level = Some(level);
                    self.heading_id = id.map(|s| s.to_string());
                    self.heading_text.clear();
                    self.heading_raw_text.clear();
                }
                Event::End(TagEnd::Heading(_)) => {
                    self.bbcode_font_stack.clear();
                    if let Some(level) = self.heading_level.take() {
                        self.render_heading(level);
                    }
                }
                Event::Start(Tag::Paragraph) => {
                    if self.list_stack.is_empty() || !self.pending_list_marker {
                        self.ensure_blank_line();
                    }
                }
                Event::End(TagEnd::Paragraph) => {
                    self.flush_flip_chunks();
                    self.bbcode_font_stack.clear();
                    self.flush_line();
                }
                Event::Start(Tag::BlockQuote(_)) => {
                    if self.blockquote_depth == 0 {
                        self.ensure_blank_line();
                    } else {
                        self.flush_line();
                    }
                    self.blockquote_depth += 1;
                }
                Event::End(TagEnd::BlockQuote(_)) => {
                    self.flush_flip_chunks();
                    self.bbcode_font_stack.clear();
                    self.flush_line();
                    self.blockquote_depth = self.blockquote_depth.saturating_sub(1);
                }
                Event::Start(Tag::CodeBlock(kind)) => {
                    self.ensure_blank_line();
                    self.in_code_block = true;
                    self.code_block_text.clear();
                    self.code_block_lang = match kind {
                        CodeBlockKind::Fenced(info) => {
                            let lang = info
                                .split(|c: char| c.is_whitespace() || c == ':')
                                .next()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(ToOwned::to_owned);
                            lang
                        }
                        CodeBlockKind::Indented => None,
                    };
                }
                Event::End(TagEnd::CodeBlock) => {
                    self.in_code_block = false;
                    self.render_code_block();
                    self.code_block_lang = None;
                }
                Event::Start(Tag::List(start)) => {
                    if self.list_stack.is_empty() {
                        self.ensure_blank_line();
                    } else {
                        self.flush_line();
                    }
                    if let Some(start_num) = start {
                        self.list_stack.push(ListState::Ordered(start_num));
                    } else {
                        self.list_stack.push(ListState::Unordered);
                    }
                }
                Event::End(TagEnd::List(_)) => {
                    self.flush_flip_chunks();
                    self.bbcode_font_stack.clear();
                    self.flush_line();
                    self.list_stack.pop();
                    self.pending_list_marker = false;
                    self.pending_task_marker = None;
                }
                Event::Start(Tag::Item) => {
                    self.flush_line();
                    self.pending_list_marker = true;
                    self.pending_task_marker = None;
                }
                Event::End(TagEnd::Item) => {
                    self.flush_flip_chunks();
                    self.bbcode_font_stack.clear();
                    self.flush_line();
                    self.pending_list_marker = false;
                    self.pending_task_marker = None;
                    if let Some(ListState::Ordered(ref mut n)) = self.list_stack.last_mut() {
                        *n += 1;
                    }
                }
                Event::TaskListMarker(checked) => {
                    self.pending_task_marker = Some(checked);
                }
                Event::Start(Tag::Table(alignments)) => {
                    self.ensure_blank_line();
                    self.in_table = true;
                    self.table_alignments = alignments;
                    self.table_rows.clear();
                }
                Event::End(TagEnd::Table) => {
                    self.in_table = false;
                    self.render_table();
                }
                Event::Start(Tag::TableHead) => {
                    self.table_head = true;
                    self.current_row.clear();
                }
                Event::End(TagEnd::TableHead) => {
                    self.table_head = false;
                    self.table_rows.push(std::mem::take(&mut self.current_row));
                }
                Event::Start(Tag::TableRow) => {
                    self.current_row.clear();
                }
                Event::End(TagEnd::TableRow) => {
                    self.table_rows.push(std::mem::take(&mut self.current_row));
                }
                Event::Start(Tag::TableCell) => {
                    self.current_cell.clear();
                }
                Event::End(TagEnd::TableCell) => {
                    self.bbcode_font_stack.clear();
                    self.html_font_stack.clear();
                    self.current_row
                        .push(std::mem::take(&mut self.current_cell));
                }
                Event::Start(Tag::Emphasis) => {
                    self.italic = true;
                }
                Event::End(TagEnd::Emphasis) => {
                    self.italic = false;
                }
                Event::Start(Tag::Strong) => {
                    self.bold = true;
                }
                Event::End(TagEnd::Strong) => {
                    self.bold = false;
                }
                Event::Start(Tag::Strikethrough) => {
                    self.strikethrough = true;
                }
                Event::End(TagEnd::Strikethrough) => {
                    self.strikethrough = false;
                }
                Event::Start(Tag::Link { dest_url, .. }) => {
                    self.link_url = Some(dest_url.to_string());
                    self.link_emitted_in_span = false;
                }
                Event::End(TagEnd::Link) => {
                    self.link_url = None;
                    self.link_emitted_in_span = false;
                }
                Event::Start(Tag::Image { dest_url, .. }) => {
                    self.image_dest = Some(dest_url.to_string());
                    self.image_alt.clear();
                }
                Event::End(TagEnd::Image) => {
                    if let Some(dest) = self.image_dest.take() {
                        let alt = std::mem::take(&mut self.image_alt);
                        self.emit_image(&dest, &alt);
                    }
                }
                Event::Text(text) => {
                    if self.image_dest.is_some() {
                        self.image_alt.push_str(&text);
                    } else if self.heading_level.is_some() {
                        self.heading_raw_text
                            .push_str(&Self::strip_font_bbcode_tags(&text));
                        let transformed = self.apply_fonts(&text, false);
                        if let Some(ref url) = self.link_url {
                            self.heading_text.push_str(&format!(
                                "\x1b]8;;{}\x1b\\{}\x1b]8;;\x1b\\",
                                url, transformed
                            ));
                        } else {
                            self.heading_text.push_str(&transformed);
                        }
                    } else if self.in_code_block {
                        self.code_block_text.push_str(&text);
                    } else if self.in_table {
                        self.push_table_cell_text(&text, true);
                    } else if self.in_html_code {
                        self.flush_flip_chunks();
                        let code_esc = self.palette.ansi_escape_for_token(
                            SyntaxToken::Code,
                            false,
                            false,
                            false,
                            false,
                        );
                        let trimmed = text.trim();
                        if !trimmed.is_empty() {
                            let styled = format!("{code_esc}`{trimmed}`\x1b[0m");
                            self.emit_word(&styled);
                        }
                    } else {
                        self.emit_body_text_with_fonts(&text);
                    }
                }
                Event::Code(code) => {
                    if self.image_dest.is_some() {
                        self.image_alt.push_str(&code);
                    } else if self.heading_level.is_some() {
                        self.heading_raw_text.push_str(&code);
                        self.heading_text.push_str(&code);
                    } else if self.in_table {
                        self.current_cell.push_str(&format!("`{}`", code));
                    } else {
                        self.flush_flip_chunks();
                        // Inline code styled from active theme syntax palette
                        let code_esc = self.palette.ansi_escape_for_token(
                            SyntaxToken::Code,
                            false,
                            false,
                            false,
                            false,
                        );
                        let styled = if let Some(ref url) = self.link_url {
                            format!(
                                "\x1b]8;;{}\x1b\\{}`{}`\x1b[0m\x1b]8;;\x1b\\",
                                url, code_esc, code
                            )
                        } else {
                            format!("{}{}\x1b[0m", code_esc, code)
                        };
                        self.emit_word(&styled);
                    }
                }
                Event::Rule => {
                    self.flush_flip_chunks();
                    self.ensure_blank_line();
                    let rule = "─".repeat(self.width);
                    let rule_esc = self.palette.ansi_escape_for_token(
                        SyntaxToken::Punctuation,
                        false,
                        false,
                        false,
                        true,
                    );
                    self.output
                        .push_str(&format!("{}{}\x1b[0m\n", rule_esc, rule));
                }
                Event::SoftBreak => {
                    if self.image_dest.is_some() {
                        self.image_alt.push(' ');
                    } else if self.heading_level.is_some() {
                        self.heading_raw_text.push(' ');
                        self.heading_text.push(' ');
                    } else if self.in_table {
                        let prev_is_preformatted = self
                            .current_cell
                            .rsplit('\n')
                            .next()
                            .is_some_and(|l| l.starts_with(PREFORMATTED_CELL_ROW));
                        if !prev_is_preformatted {
                            self.current_cell.push(' ');
                        }
                    } else if bashmenu_tui::unicode_fonts_enabled()
                        && self.active_font().is_some_and(ActiveFont::is_flip)
                        && !self.flip_chunks.is_empty()
                    {
                        self.flip_chunks.push(FlipChunk {
                            text: " ".to_string(),
                            bold: self.bold,
                            italic: self.italic,
                            underline: self.underline,
                            strikethrough: self.strikethrough,
                            link_url: self.link_url.clone(),
                        });
                    } else if !self.current_line.is_empty() {
                        self.pending_space = true;
                    }
                }
                Event::HardBreak => {
                    if self.in_table {
                        self.current_cell.push('\n');
                    } else {
                        self.flush_flip_chunks();
                        self.flush_line();
                    }
                }
                Event::InlineHtml(html) | Event::Html(html) => {
                    self.handle_html(&html);
                }
                _ => {}
            }
        }
    }

    /// Handles raw inline/block HTML using `bashmenu_core::tokenize_html`:
    /// records anchor IDs (`id="..."`, `name="..."`), converts semantic tags
    /// (`<b>`, `<i>`, `<u>`, `<s>`, `<code>`, `<kbd>`, `<br>`, `<hr>`, `<p>`,
    /// `<div>`, `<center>`, `<h1>`..`<h6>`, `<ul>`/`<ol>`/`<li>`, `<table>`,
    /// `<a href>`, `<img src>`, `<blockquote>`, `<pre>`, `<details>`/`<summary>`)
    /// into terminal ANSI output, and ignores HTML comments.
    fn handle_html(&mut self, html: &str) {
        use bashmenu_core::{
            extract_html_align, extract_html_dir, extract_html_id, html_attr, tokenize_html, Align,
            HtmlToken,
        };

        for token in tokenize_html(html) {
            match token {
                HtmlToken::Comment(_) => {}
                HtmlToken::Text(text) => {
                    if self.in_html_pre {
                        self.html_pre_text.push_str(&text);
                    } else if self.in_table {
                        self.push_table_cell_text(&text, false);
                    } else if self.heading_level.is_some() {
                        self.heading_raw_text
                            .push_str(&Self::strip_font_bbcode_tags(&text));
                        let transformed = self.apply_fonts(&text, false);
                        self.heading_text.push_str(&transformed);
                    } else if self.in_html_code {
                        self.flush_flip_chunks();
                        let code_esc = self.palette.ansi_escape_for_token(
                            SyntaxToken::Code,
                            false,
                            false,
                            false,
                            false,
                        );
                        let trimmed = text.trim();
                        if !trimmed.is_empty() {
                            let styled = format!("{code_esc}`{trimmed}`\x1b[0m");
                            self.emit_word(&styled);
                        }
                    } else {
                        self.emit_body_text_with_fonts(&text);
                    }
                }
                HtmlToken::StartTag {
                    name,
                    attrs,
                    self_closing,
                } => {
                    if let Some(id) = extract_html_id(&attrs) {
                        self.record_anchor(id);
                    }
                    if !self_closing {
                        if name == "font" {
                            let parsed = html_attr(&attrs, "face")
                                .or_else(|| html_attr(&attrs, "name"))
                                .or_else(|| html_attr(&attrs, "font"))
                                .and_then(ActiveFont::parse);
                            self.html_font_stack.push((name.clone(), parsed));
                        } else if let Some(af) = html_attr(&attrs, "font")
                            .or_else(|| html_attr(&attrs, "unicode-font"))
                            .and_then(ActiveFont::parse)
                        {
                            self.html_font_stack.push((name.clone(), Some(af)));
                        }
                    }
                    match name.as_str() {
                        "br" => {
                            if self.in_table {
                                self.current_cell.push('\n');
                            } else if self.heading_level.is_some() {
                                self.heading_raw_text.push(' ');
                                self.heading_text.push(' ');
                            } else {
                                self.flush_flip_chunks();
                                self.flush_line();
                            }
                        }
                        "hr" => {
                            self.flush_flip_chunks();
                            self.ensure_blank_line();
                            let rule_color = self.palette.ansi_escape_for_token(
                                SyntaxToken::Punctuation,
                                false,
                                false,
                                false,
                                true,
                            );
                            let rule = "─".repeat(self.width);
                            self.output
                                .push_str(&format!("{rule_color}{rule}\x1b[0m\n"));
                        }
                        "b" | "strong" => self.bold = true,
                        "i" | "em" => self.italic = true,
                        "u" => self.underline = true,
                        "s" | "del" | "strike" => self.strikethrough = true,
                        "code" | "kbd" => {
                            if !self_closing {
                                self.in_html_code = true;
                            }
                        }
                        "a" => {
                            if let Some(href) = html_attr(&attrs, "href") {
                                if !self_closing {
                                    self.link_url = Some(href.to_string());
                                }
                            }
                        }
                        "img" => {
                            if let Some(src) = html_attr(&attrs, "src") {
                                let alt = html_attr(&attrs, "alt").unwrap_or("");
                                self.emit_image(src, alt);
                            }
                        }
                        "p" | "div" | "section" => {
                            if self.list_stack.is_empty() || !self.pending_list_marker {
                                self.ensure_blank_line();
                            } else {
                                self.flush_line();
                            }
                            if let Some(a) = extract_html_align(&attrs) {
                                self.align_stack.push(a);
                            }
                            if let Some(d) = extract_html_dir(&attrs) {
                                self.dir_stack.push(d);
                            }
                        }
                        "center" => {
                            self.ensure_blank_line();
                            self.align_stack.push(Align::Center);
                        }
                        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                            self.ensure_blank_line();
                            self.heading_level = Some(match name.as_str() {
                                "h1" => HeadingLevel::H1,
                                "h2" => HeadingLevel::H2,
                                "h3" => HeadingLevel::H3,
                                "h4" => HeadingLevel::H4,
                                "h5" => HeadingLevel::H5,
                                _ => HeadingLevel::H6,
                            });
                            self.heading_id = extract_html_id(&attrs).map(ToOwned::to_owned);
                            self.heading_text.clear();
                            self.heading_raw_text.clear();
                        }
                        "blockquote" => {
                            if self.blockquote_depth == 0 {
                                self.ensure_blank_line();
                            } else {
                                self.flush_line();
                            }
                            self.blockquote_depth += 1;
                        }
                        "pre" => {
                            self.ensure_blank_line();
                            self.in_html_pre = true;
                            self.html_pre_text.clear();
                        }
                        "ul" => {
                            if self.list_stack.is_empty() {
                                self.ensure_blank_line();
                            } else {
                                self.flush_line();
                            }
                            self.list_stack.push(ListState::Unordered);
                        }
                        "ol" => {
                            if self.list_stack.is_empty() {
                                self.ensure_blank_line();
                            } else {
                                self.flush_line();
                            }
                            let start = html_attr(&attrs, "start")
                                .and_then(|s| s.parse::<u64>().ok())
                                .unwrap_or(1);
                            self.list_stack.push(ListState::Ordered(start));
                        }
                        "li" => {
                            self.flush_line();
                            self.pending_list_marker = true;
                            self.pending_task_marker = None;
                        }
                        "table" => {
                            self.ensure_blank_line();
                            self.in_table = true;
                            self.table_head = false;
                            self.table_alignments.clear();
                            self.table_rows.clear();
                            self.current_row.clear();
                            self.current_cell.clear();
                        }
                        "tr" => {
                            self.current_row.clear();
                        }
                        "th" | "td" => {
                            self.current_cell.clear();
                            if name == "th" {
                                self.table_head = true;
                            }
                            let col_idx = self.current_row.len();
                            if let Some(a) = extract_html_align(&attrs) {
                                while self.table_alignments.len() <= col_idx {
                                    self.table_alignments.push(pulldown_cmark::Alignment::None);
                                }
                                self.table_alignments[col_idx] = match a {
                                    Align::Left | Align::Start => pulldown_cmark::Alignment::Left,
                                    Align::Center => pulldown_cmark::Alignment::Center,
                                    Align::Right | Align::End => pulldown_cmark::Alignment::Right,
                                };
                            }
                        }
                        "details" => {
                            self.ensure_blank_line();
                        }
                        "fieldset" => {
                            self.ensure_blank_line();
                            let rule_color = self.palette.ansi_escape_for_token(
                                SyntaxToken::Punctuation,
                                false,
                                false,
                                false,
                                true,
                            );
                            let inner_w = self.width.saturating_sub(2);
                            self.output.push_str(&format!(
                                "{rule_color}┌{}┐\x1b[0m\n",
                                "─".repeat(inner_w)
                            ));
                            self.blockquote_depth += 1;
                        }
                        "legend" => {
                            self.flush_line();
                            self.bold = true;
                        }
                        "summary" => {
                            self.flush_line();
                            self.bold = true;
                            self.handle_styled_text("▸ ");
                        }
                        _ => {}
                    }
                }
                HtmlToken::EndTag { name } => {
                    let was_flip = self.active_font().is_some_and(ActiveFont::is_flip);
                    if let Some(pos) = self
                        .html_font_stack
                        .iter()
                        .rposition(|(tag, _)| tag == &name)
                    {
                        self.html_font_stack.truncate(pos);
                    }
                    if was_flip && !self.active_font().is_some_and(ActiveFont::is_flip) {
                        self.flush_flip_chunks();
                    }
                    match name.as_str() {
                        "b" | "strong" => self.bold = false,
                        "i" | "em" => self.italic = false,
                        "u" => self.underline = false,
                        "s" | "del" | "strike" => self.strikethrough = false,
                        "code" | "kbd" => self.in_html_code = false,
                        "a" => self.link_url = None,
                        "p" | "div" | "section" => {
                            self.flush_flip_chunks();
                            self.bbcode_font_stack.clear();
                            self.flush_line();
                            self.align_stack.pop();
                            self.dir_stack.pop();
                        }
                        "center" => {
                            self.flush_flip_chunks();
                            self.bbcode_font_stack.clear();
                            self.flush_line();
                            self.align_stack.pop();
                        }
                        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                            self.bbcode_font_stack.clear();
                            if let Some(level) = self.heading_level.take() {
                                self.render_heading(level);
                            }
                        }
                        "blockquote" => {
                            self.flush_flip_chunks();
                            self.bbcode_font_stack.clear();
                            self.flush_line();
                            self.blockquote_depth = self.blockquote_depth.saturating_sub(1);
                        }
                        "pre" => {
                            if self.in_html_pre {
                                self.in_html_pre = false;
                                self.code_block_text = std::mem::take(&mut self.html_pre_text);
                                self.code_block_lang = None;
                                self.render_code_block();
                            }
                        }
                        "ul" | "ol" => {
                            self.flush_flip_chunks();
                            self.bbcode_font_stack.clear();
                            self.flush_line();
                            self.list_stack.pop();
                            self.pending_list_marker = false;
                        }
                        "li" => {
                            self.flush_flip_chunks();
                            self.bbcode_font_stack.clear();
                            self.flush_line();
                            self.pending_list_marker = false;
                        }
                        "th" | "td" => {
                            self.bbcode_font_stack.clear();
                            self.html_font_stack.clear();
                            let cell = std::mem::take(&mut self.current_cell);
                            let finalized = if cell.contains(PREFORMATTED_CELL_ROW) {
                                cell.trim_matches('\n').to_string()
                            } else {
                                cell.trim().to_string()
                            };
                            self.current_row.push(finalized);
                        }
                        "tr" => {
                            if !self.current_row.is_empty() {
                                let row = std::mem::take(&mut self.current_row);
                                self.table_rows.push(row);
                            }
                        }
                        "table" => {
                            if self.in_table {
                                self.in_table = false;
                                self.render_table();
                            }
                        }
                        "fieldset" => {
                            self.flush_line();
                            self.blockquote_depth = self.blockquote_depth.saturating_sub(1);
                            let rule_color = self.palette.ansi_escape_for_token(
                                SyntaxToken::Punctuation,
                                false,
                                false,
                                false,
                                true,
                            );
                            let inner_w = self.width.saturating_sub(2);
                            self.output.push_str(&format!(
                                "{rule_color}└{}┘\x1b[0m\n",
                                "─".repeat(inner_w)
                            ));
                        }
                        "legend" => {
                            self.bold = false;
                            self.flush_line();
                        }
                        "summary" => {
                            self.bold = false;
                            self.flush_line();
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    /// Applies active inline ANSI styles (bold, italic, strikethrough, OSC 8 links)
    /// while preserving exact whitespace boundaries around inline formatting.
    fn handle_styled_text(&mut self, text: &str) {
        self.emit_styled_text_direct(text);
    }

    fn emit_styled_text_direct(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let starts_ws = text.chars().next().is_some_and(char::is_whitespace);
        let ends_ws = text.chars().next_back().is_some_and(char::is_whitespace);
        if starts_ws && !self.current_line.is_empty() {
            self.pending_space = true;
        }

        let mut emitted_any = false;
        for (idx, raw_word) in text.split_whitespace().enumerate() {
            if idx > 0 {
                self.pending_space = true;
            }
            let mut word = String::new();
            if self.bold {
                word.push_str("\x1b[1m");
            }
            if self.italic {
                word.push_str("\x1b[3m");
            }
            if self.underline {
                word.push_str("\x1b[4m");
            }
            if self.strikethrough {
                word.push_str("\x1b[9m");
            }

            if let Some(ref url) = self.link_url {
                // Emit OSC 8 hyperlink with themed underline styling
                let link_esc = self.palette.ansi_escape_for_token(
                    SyntaxToken::Link,
                    false,
                    false,
                    true,
                    false,
                );
                word.push_str(&format!(
                    "\x1b]8;;{}\x1b\\{}{}\x1b[0m\x1b]8;;\x1b\\",
                    url, link_esc, raw_word
                ));
            } else {
                word.push_str(raw_word);
                if self.bold || self.italic || self.underline || self.strikethrough {
                    word.push_str("\x1b[0m");
                }
            }

            self.emit_word(&word);
            emitted_any = true;
        }

        if ends_ws && (emitted_any || !self.current_line.is_empty()) {
            self.pending_space = true;
        }
    }

    /// Renders heading levels H1..H6 with rich box borders and colored markers.
    fn render_heading(&mut self, level: HeadingLevel) {
        self.flush_badges();
        let explicit_id = self.heading_id.take();
        let text = self.heading_text.trim().to_string();
        if text.is_empty() {
            return;
        }
        if matches!(level, HeadingLevel::H2 | HeadingLevel::H3) {
            self.output.push('\n');
        }
        if let Some(ref id) = explicit_id {
            self.record_anchor(id);
        }
        let raw_slug_src = self.heading_raw_text.trim().to_string();
        let slug_input = if raw_slug_src.is_empty() {
            text.as_str()
        } else {
            raw_slug_src.as_str()
        };
        let slug = bashmenu_core::slugify_heading(slug_input);
        if !slug.is_empty() {
            self.record_anchor(&slug);
        }
        let text = text.as_str();
        let h1_esc =
            self.palette
                .ansi_escape_for_token(SyntaxToken::Heading, true, false, false, false);
        let h2_esc =
            self.palette
                .ansi_escape_for_token(SyntaxToken::Heading2, true, false, false, false);
        let h3_esc =
            self.palette
                .ansi_escape_for_token(SyntaxToken::Heading3, true, false, false, false);
        match level {
            HeadingLevel::H1 => {
                // Match rich.sh heavy box panel, wrapping long H1 titles cleanly inside the box
                let box_inner_w = self.width.saturating_sub(4).max(1);
                let top_border = format!("┏{}┓", "━".repeat(box_inner_w + 2));
                let bot_border = format!("┗{}┛", "━".repeat(box_inner_w + 2));

                self.output
                    .push_str(&format!("{}{}\x1b[0m\n", h1_esc, top_border));
                for hline in crate::ansi::wrap_text_line(text, box_inner_w) {
                    let vis = crate::ansi::visual_width(&hline);
                    let pad = box_inner_w.saturating_sub(vis);
                    let mid_content = format!(
                        "┃ {}{}\x1b[0m{}{}┃",
                        h1_esc,
                        hline,
                        h1_esc,
                        " ".repeat(pad + 1),
                    );
                    self.output
                        .push_str(&format!("{}{}\x1b[0m\n", h1_esc, mid_content));
                }
                self.output
                    .push_str(&format!("{}{}\x1b[0m\n", h1_esc, bot_border));
            }
            HeadingLevel::H2 => {
                self.output
                    .push_str(&format!("{}## {}\x1b[0m\n", h2_esc, text));
            }
            HeadingLevel::H3 => {
                self.output
                    .push_str(&format!("{}### {}\x1b[0m\n", h3_esc, text));
            }
            HeadingLevel::H4 => {
                self.output
                    .push_str(&format!("{}#### {}\x1b[0m\n", h3_esc, text));
            }
            HeadingLevel::H5 => {
                self.output
                    .push_str(&format!("{}##### {}\x1b[0m\n", h3_esc, text));
            }
            HeadingLevel::H6 => {
                self.output
                    .push_str(&format!("{}###### {}\x1b[0m\n", h3_esc, text));
            }
        }
    }

    /// Renders a syntax-highlighted code block enclosed in a box frame.
    fn render_code_block(&mut self) {
        let border_color =
            self.palette
                .ansi_escape_for_token(SyntaxToken::Punctuation, false, false, false, true);
        let fallback_text_color =
            self.palette
                .ansi_escape_for_token(SyntaxToken::Code, false, false, false, false);
        let reset = "\x1b[0m";

        let expanded_block = self.code_block_text.replace('\t', "    ");
        let lines: Vec<&str> = expanded_block.lines().collect();
        let highlighted_spans = if self.highlight_code_blocks {
            self.code_block_lang
                .as_deref()
                .and_then(|lang| detect_syntax(None, None, Some(lang)))
                .map(|syn| highlight_text_lines(&expanded_block, syn))
        } else {
            None
        };

        let box_w = self.width.saturating_sub(2);
        let max_code_w = box_w.saturating_sub(4).max(1);

        self.output.push_str(&format!(
            "{}┌{}┐{}\n",
            border_color,
            "─".repeat(box_w),
            reset
        ));
        for (idx, line) in lines.iter().enumerate() {
            if line.is_empty() {
                self.output.push_str(&format!(
                    "{}│{}  {}  {}│{}\n",
                    border_color,
                    reset,
                    " ".repeat(max_code_w),
                    border_color,
                    reset
                ));
                continue;
            }

            let mut full_styled = String::new();
            if let Some(ref all_spans) = highlighted_spans {
                if let Some(line_spans) = all_spans.get(idx) {
                    if !line_spans.is_empty() {
                        for sp in line_spans {
                            let seg = &line[sp.start.min(line.len())..sp.end.min(line.len())];
                            if seg.is_empty() {
                                continue;
                            }
                            let esc = self.palette.ansi_escape_for_span(sp);
                            if esc.is_empty() {
                                full_styled.push_str(seg);
                            } else {
                                full_styled.push_str(&esc);
                                full_styled.push_str(seg);
                                full_styled.push_str(reset);
                            }
                        }
                    }
                }
            }
            if full_styled.is_empty() {
                full_styled.push_str(&fallback_text_color);
                full_styled.push_str(line);
                full_styled.push_str(reset);
            }

            let wrapped_rows = crate::ansi::wrap_text_line(&full_styled, max_code_w);
            for wrow in wrapped_rows {
                let clipped = if crate::ansi::visual_width(&wrow) > max_code_w {
                    crate::ansi::clip_ansi_line(&wrow, max_code_w, false)
                } else {
                    wrow
                };
                let vis = crate::ansi::visual_width(&clipped);
                let pad = max_code_w.saturating_sub(vis);
                self.output.push_str(&format!(
                    "{}│{}  {}{}{}  {}│{}\n",
                    border_color,
                    reset,
                    clipped,
                    reset,
                    " ".repeat(pad),
                    border_color,
                    reset
                ));
            }
        }
        self.output.push_str(&format!(
            "{}└{}┘{}\n",
            border_color,
            "─".repeat(box_w),
            reset
        ));
    }

    /// Computes column widths and renders a multi-column markdown table with word wrapping and borders.
    fn render_table(&mut self) {
        if self.table_rows.is_empty() {
            return;
        }

        let num_cols = self.table_rows.iter().map(|r| r.len()).max().unwrap_or(0);
        if num_cols == 0 {
            return;
        }

        // 1. Calculate natural width and minimum word width per column
        let mut nat_w = vec![0usize; num_cols];
        let mut min_w = vec![3usize; num_cols];

        for row in &self.table_rows {
            for (c, cell) in row.iter().enumerate() {
                if c >= num_cols {
                    break;
                }
                let vis = cell
                    .split('\n')
                    .map(|line| {
                        if let Some(raw) = line.strip_prefix(PREFORMATTED_CELL_ROW) {
                            crate::ansi::visual_width(raw)
                        } else {
                            crate::ansi::visual_width(line.trim())
                        }
                    })
                    .max()
                    .unwrap_or(0);
                nat_w[c] = nat_w[c].max(vis);
                for line in cell.split('\n') {
                    if line.starts_with(PREFORMATTED_CELL_ROW) {
                        continue;
                    }
                    for word in line.split_whitespace() {
                        let w_vis = crate::ansi::visual_width(word);
                        min_w[c] = min_w[c].max(w_vis);
                    }
                }
            }
        }

        for w in &mut min_w {
            *w = (*w).clamp(3, 25);
        }

        let overhead = num_cols * 3 + 1;
        let avail_text_w = self.width.saturating_sub(overhead);

        let mut col_widths = nat_w.clone();
        if col_widths.iter().sum::<usize>() > avail_text_w && avail_text_w > 0 {
            // Shrink columns that exceed min_w down to avail_text_w
            while col_widths.iter().sum::<usize>() > avail_text_w {
                let widest_idx = col_widths
                    .iter()
                    .enumerate()
                    .filter(|(c, &w)| w > min_w[*c])
                    .max_by_key(|(_, &w)| w)
                    .map(|(c, _)| c);

                if let Some(c) = widest_idx {
                    col_widths[c] -= 1;
                } else {
                    let Some(widest) = col_widths
                        .iter()
                        .enumerate()
                        .max_by_key(|(_, &w)| w)
                        .map(|(c, _)| c)
                    else {
                        break;
                    };
                    if col_widths[widest] <= 3 {
                        break;
                    }
                    col_widths[widest] -= 1;
                }
            }
        }

        let border_color =
            self.palette
                .ansi_escape_for_token(SyntaxToken::Punctuation, false, false, false, true);
        let header_color =
            self.palette
                .ansi_escape_for_token(SyntaxToken::Heading, true, false, false, false);
        let first_col_color =
            self.palette
                .ansi_escape_for_token(SyntaxToken::Attribute, true, false, false, false);
        let reset = "\x1b[0m";

        // Top border: ┌───┬───┐
        let mut top_line = format!("{}┌", border_color);
        for (i, w) in col_widths.iter().enumerate() {
            top_line.push_str(&"─".repeat(w + 2));
            if i + 1 < num_cols {
                top_line.push('┬');
            } else {
                top_line.push('┐');
            }
        }
        top_line.push_str(reset);
        self.output.push_str(&top_line);
        self.output.push('\n');

        // Rows
        for (r_idx, row) in self.table_rows.iter().enumerate() {
            let wrapped_cells: Vec<Vec<String>> = (0..num_cols)
                .map(|c| {
                    let cell_text = row.get(c).map(|s| s.as_str()).unwrap_or("");
                    wrap_cell_text(cell_text, col_widths[c])
                })
                .collect();

            let row_h = wrapped_cells.iter().map(|l| l.len()).max().unwrap_or(1);

            for h in 0..row_h {
                let mut row_line = format!("{}│{}", border_color, reset);
                for c in 0..num_cols {
                    let cell_line = wrapped_cells[c].get(h).map(|s| s.as_str()).unwrap_or("");
                    let cell_vis = crate::ansi::visual_width(cell_line);
                    let pad = col_widths[c].saturating_sub(cell_vis);
                    let align = self
                        .table_alignments
                        .get(c)
                        .copied()
                        .unwrap_or(pulldown_cmark::Alignment::None);
                    let (left_pad, right_pad) = match align {
                        pulldown_cmark::Alignment::Right => (pad, 0),
                        pulldown_cmark::Alignment::Center => (pad / 2, pad - pad / 2),
                        pulldown_cmark::Alignment::Left | pulldown_cmark::Alignment::None => {
                            (0, pad)
                        }
                    };

                    if r_idx == 0 {
                        row_line.push_str(&format!(
                            " {}{}{}{}{} {}│{}",
                            " ".repeat(left_pad),
                            header_color,
                            cell_line,
                            reset,
                            " ".repeat(right_pad),
                            border_color,
                            reset
                        ));
                    } else if c == 0 {
                        row_line.push_str(&format!(
                            " {}{}{}{}{} {}│{}",
                            " ".repeat(left_pad),
                            first_col_color,
                            cell_line,
                            reset,
                            " ".repeat(right_pad),
                            border_color,
                            reset
                        ));
                    } else {
                        row_line.push_str(&format!(
                            " {}{}{} {}│{}",
                            " ".repeat(left_pad),
                            cell_line,
                            " ".repeat(right_pad),
                            border_color,
                            reset
                        ));
                    }
                }
                self.output.push_str(&row_line);
                self.output.push('\n');
            }

            // Separator line between rows (header and each data entry): ├───┼───┤
            if r_idx + 1 < self.table_rows.len() {
                let mut sep_line = format!("{}├", border_color);
                for (i, w) in col_widths.iter().enumerate() {
                    sep_line.push_str(&"─".repeat(w + 2));
                    if i + 1 < num_cols {
                        sep_line.push('┼');
                    } else {
                        sep_line.push('┤');
                    }
                }
                sep_line.push_str(reset);
                self.output.push_str(&sep_line);
                self.output.push('\n');
            }
        }

        // Bottom border: └───┴───┘
        let mut bot_line = format!("{}└", border_color);
        for (i, w) in col_widths.iter().enumerate() {
            bot_line.push_str(&"─".repeat(w + 2));
            if i + 1 < num_cols {
                bot_line.push('┴');
            } else {
                bot_line.push('┘');
            }
        }
        bot_line.push_str(reset);
        self.output.push_str(&bot_line);
        self.output.push('\n');
    }

    /// Renders a Markdown `![alt](dest)` image using Unicode half-block TrueColor
    /// ANSI cells (`▀`/`▄`) when a local image file can be decoded, or falls back
    /// cleanly to a compact `[Image: ...]` badge.
    fn emit_image(&mut self, dest: &str, alt: &str) {
        let dest_trimmed = dest.trim();
        let alt_trimmed = alt.trim();
        let fallback_label = if alt_trimmed.is_empty() {
            dest_trimmed.to_string()
        } else {
            format!("{alt_trimmed} ({dest_trimmed})")
        };

        let fallback_badge = bashmenu_core::t!("bmpager.image_badge", label => &fallback_label);

        if self.in_table {
            self.current_cell.push_str(&fallback_badge);
            return;
        }

        let is_http = dest_trimmed.starts_with("http://") || dest_trimmed.starts_with("https://");
        let is_data = dest_trimmed.starts_with("data:");

        let link_dim_esc =
            self.palette
                .ansi_escape_for_token(SyntaxToken::Link, false, false, false, true);
        let comment_dim_esc =
            self.palette
                .ansi_escape_for_token(SyntaxToken::Comment, false, false, false, true);
        let emit_fallback = |out: &mut String| {
            if is_http {
                let _ = writeln!(
                    out,
                    "\x1b]8;;{dest_trimmed}\x1b\\{link_dim_esc}{fallback_badge}\x1b[0m\x1b]8;;\x1b\\"
                );
            } else {
                let _ = writeln!(out, "{comment_dim_esc}{fallback_badge}\x1b[0m");
            }
        };

        if !self.allow_images
            || is_data
            || dest_trimmed.is_empty()
            || (is_http && !self.allow_remote_images)
        {
            self.flush_line();
            self.ensure_blank_line();
            emit_fallback(&mut self.output);
            return;
        }

        let predecoded = self.predecoded_images.get(dest_trimmed).cloned();
        match predecoded {
            Some(PredecodedImage::SvgBadge(mut badge_rows, badge_w)) => {
                if let Some(ref url) = self.link_url {
                    for row in &mut badge_rows {
                        *row = format!("\x1b]8;;{url}\x1b\\{row}\x1b]8;;\x1b\\");
                    }
                }
                if !self.current_line.is_empty() {
                    self.flush_line();
                }
                self.pending_badges.push((badge_rows, badge_w));
            }
            Some(PredecodedImage::AnimatedGif { frames, pending }) => {
                self.flush_line();
                self.ensure_blank_line();
                let start_line = self.output.bytes().filter(|&b| b == b'\n').count();
                if let Some((first_lines, first_delay)) = frames.first() {
                    for line in first_lines {
                        self.output.push_str(line);
                        self.output.push('\n');
                    }
                    let next_tick = Instant::now() + *first_delay;
                    self.animations.push(AnimatedImage {
                        start_line,
                        frames,
                        current_frame: 0,
                        next_tick,
                        pending,
                    });
                }
            }
            Some(PredecodedImage::KittyPng {
                png_bytes,
                pixel_w,
                pixel_h,
                cols,
                rows,
            }) => {
                self.flush_line();
                self.ensure_blank_line();
                let start_line = self.output.bytes().filter(|&b| b == b'\n').count();
                for _ in 0..rows {
                    self.output.push('\n');
                }
                let id = 100 + self.kitty_images.len() as u32;
                self.kitty_images.push(InlineKittyImage {
                    id,
                    start_line,
                    rows,
                    cols,
                    pixel_w,
                    pixel_h,
                    png_bytes,
                });
            }
            Some(PredecodedImage::HalfBlocks(rows)) => {
                self.flush_line();
                self.ensure_blank_line();
                for row in rows {
                    self.output.push_str(&row);
                    self.output.push('\n');
                }
            }
            Some(PredecodedImage::Fallback) | None => {
                self.flush_line();
                self.ensure_blank_line();
                emit_fallback(&mut self.output);
            }
        }
    }

    /// Finalizes rendering, flushing any trailing text line, and returns formatted ANSI text
    /// alongside any decoded animated GIFs and exact anchor map.
    fn finish_full(mut self) -> RenderedMarkdown {
        self.flush_line();
        RenderedMarkdown {
            text: self.output,
            animations: self.animations,
            kitty_images: self.kitty_images,
            anchors: self.anchors,
        }
    }
}

/// Fast magic-byte pre-check returning `true` only when `bytes` plausibly
/// contains an SVG or gzipped SVGZ document. Prevents raster formats (PNG,
/// JPEG, GIF, WebP) from triggering expensive `svg_resolvers()` system font scans.
fn looks_like_svg(bytes: &[u8]) -> bool {
    if bytes.len() < 4 {
        return false;
    }
    // Reject known raster magic headers immediately.
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(&[0xff, 0xd8, 0xff])
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
        || (bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP")
    {
        return false;
    }
    // Gzipped SVGZ
    if bytes[0] == 0x1f && bytes[1] == 0x8b {
        return true;
    }
    // Skip optional UTF-8 BOM and leading ASCII whitespace, then require `<`
    let mut slice = bytes;
    if slice.starts_with(&[0xef, 0xbb, 0xbf]) {
        slice = &slice[3..];
    }
    let trimmed = slice
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .map(|pos| &slice[pos..])
        .unwrap_or(&[]);
    trimmed.starts_with(b"<")
}

/// Pre-scans Markdown source for unique renderable image destinations and
/// fetches, decodes, resizes, and converts them to ANSI in parallel.
fn predecode_markdown_images(
    source: &str,
    options: Options,
    width: usize,
    base_dir: Option<&Path>,
    allow_remote_images: bool,
    gif_mode: GifDecodeMode,
) -> HashMap<String, PredecodedImage> {
    let mut seen = HashSet::new();
    let mut targets: Vec<String> = Vec::new();
    let mut in_table = false;

    for event in Parser::new_ext(source, options) {
        match event {
            Event::Start(Tag::Table(_)) => in_table = true,
            Event::End(TagEnd::Table) => in_table = false,
            Event::Start(Tag::Image { dest_url, .. }) if !in_table => {
                let dest = dest_url.trim();
                if dest.is_empty() || dest.starts_with("data:") {
                    continue;
                }
                let is_http = dest.starts_with("http://") || dest.starts_with("https://");
                if is_http && !allow_remote_images {
                    continue;
                }
                if seen.insert(dest.to_string()) {
                    targets.push(dest.to_string());
                }
            }
            Event::Html(html) | Event::InlineHtml(html) if !in_table => {
                for tok in bashmenu_core::tokenize_html(&html) {
                    if let bashmenu_core::HtmlToken::StartTag { name, attrs, .. } = tok {
                        if name == "img" {
                            if let Some(src) = bashmenu_core::html_attr(&attrs, "src") {
                                let dest = src.trim();
                                if dest.is_empty() || dest.starts_with("data:") {
                                    continue;
                                }
                                let is_http =
                                    dest.starts_with("http://") || dest.starts_with("https://");
                                if is_http && !allow_remote_images {
                                    continue;
                                }
                                if seen.insert(dest.to_string()) {
                                    targets.push(dest.to_string());
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    if targets.is_empty() {
        return HashMap::new();
    }

    let max_cols = width.saturating_sub(2).clamp(8, 120);
    let max_rows = 28usize;
    let has_remote = targets
        .iter()
        .any(|d| d.starts_with("http://") || d.starts_with("https://"));
    let cache_dir = if has_remote {
        Some(resolve_image_cache_dir())
    } else {
        None
    };
    let agent = if has_remote {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(REMOTE_IMAGE_TIMEOUT_SECS)))
            .max_redirects(5)
            .build();
        Some(ureq::Agent::new_with_config(config))
    } else {
        None
    };

    if targets.len() == 1 {
        let dest = targets.into_iter().next().unwrap_or_default();
        let decoded = decode_single_image_target(
            &dest,
            base_dir,
            cache_dir.as_deref(),
            agent.as_ref(),
            max_cols,
            max_rows,
            gif_mode,
        );
        let mut map = HashMap::with_capacity(1);
        map.insert(dest, decoded);
        return map;
    }

    let worker_count = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2)
        .clamp(2, 8)
        .min(targets.len());
    let work_queue = Mutex::new(targets.into_iter());
    let results: Mutex<HashMap<String, PredecodedImage>> = Mutex::new(HashMap::new());

    std::thread::scope(|s| {
        for _ in 0..worker_count {
            let work_queue = &work_queue;
            let results = &results;
            let cache_dir = cache_dir.as_deref();
            let agent = agent.as_ref();
            s.spawn(move || loop {
                let next_dest = {
                    let Ok(mut guard) = work_queue.lock() else {
                        break;
                    };
                    guard.next()
                };
                let Some(dest) = next_dest else {
                    break;
                };
                let decoded = decode_single_image_target(
                    &dest, base_dir, cache_dir, agent, max_cols, max_rows, gif_mode,
                );
                if let Ok(mut out) = results.lock() {
                    out.insert(dest, decoded);
                }
            });
        }
    });

    results.into_inner().unwrap_or_default()
}

/// Fetches (if remote) and decodes a single Markdown image destination into a
/// `PredecodedImage`, writing newly downloaded valid remote images to cache.
fn decode_single_image_target(
    dest_trimmed: &str,
    base_dir: Option<&Path>,
    cache_dir: Option<&Path>,
    agent: Option<&ureq::Agent>,
    max_cols: usize,
    max_rows: usize,
    gif_mode: GifDecodeMode,
) -> PredecodedImage {
    let is_http = dest_trimmed.starts_with("http://") || dest_trimmed.starts_with("https://");
    let (raw_bytes, cache_write_target) = if is_http {
        let Some(cdir) = cache_dir else {
            return PredecodedImage::Fallback;
        };
        let Some(ag) = agent else {
            return PredecodedImage::Fallback;
        };
        match fetch_remote_image_bytes(dest_trimmed, cdir, ag) {
            Some(pair) => pair,
            None => return PredecodedImage::Fallback,
        }
    } else {
        let resolved = resolve_markdown_image_path(dest_trimmed, base_dir);
        match std::fs::read(&resolved) {
            Ok(bytes) => (bytes, None),
            Err(_) => return PredecodedImage::Fallback,
        }
    };

    let decoded = decode_image_bytes(raw_bytes, max_cols, max_rows, gif_mode);
    if !matches!(decoded, PredecodedImage::Fallback) {
        if let Some((cdir, hash_hex, cache_path, bytes_to_cache)) = cache_write_target {
            write_remote_image_cache(&cdir, &hash_hex, &cache_path, &bytes_to_cache);
        }
    }
    decoded
}

/// Decodes raw image or SVG bytes into a `PredecodedImage` (SVG badge, animated
/// GIF, static half-block bitmap, or fallback).
fn decode_image_bytes(
    raw_bytes: Vec<u8>,
    max_cols: usize,
    max_rows: usize,
    gif_mode: GifDecodeMode,
) -> PredecodedImage {
    if looks_like_svg(&raw_bytes) {
        if let Some((badge_rows, badge_w)) = try_render_svg_badge(&raw_bytes) {
            return PredecodedImage::SvgBadge(badge_rows, badge_w);
        }
    }

    if raw_bytes.starts_with(b"GIF87a") || raw_bytes.starts_with(b"GIF89a") {
        if let Some(gif_res) = try_decode_gif(raw_bytes.clone(), max_cols, max_rows, gif_mode) {
            return gif_res;
        }
    }

    let wants_pixel_images = gif_mode != GifDecodeMode::StaticFirstFrame
        && (bashmenu_tui::supports_kitty_graphics()
            || (std::env::var("BASHMENU_FB_DISABLE").as_deref() != Ok("1")
                && bashmenu_tui::is_linux_console()
                && bashmenu_tui::is_framebuffer_available()));
    if wants_pixel_images {
        if let Some((png_bytes, pixel_w, pixel_h, cols, rows)) =
            decode_image_or_svg_for_kitty(&raw_bytes, max_cols, max_rows)
        {
            return PredecodedImage::KittyPng {
                png_bytes,
                pixel_w,
                pixel_h,
                cols,
                rows,
            };
        }
    }

    match decode_image_or_svg(&raw_bytes, max_cols, max_rows) {
        Some(rgba) => PredecodedImage::HalfBlocks(render_rgba_to_halfblocks(&rgba)),
        None => PredecodedImage::Fallback,
    }
}

/// Converts an RGBA bitmap into TrueColor Unicode half-block (`▀`/`▄`) ANSI lines,
/// deduplicating consecutive identical color escape sequences for fast rendering
/// and low memory usage on animated GIFs.
fn render_rgba_to_halfblocks(rgba: &image::RgbaImage) -> Vec<String> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum CellStyle {
        Reset,
        FgOnly(u8, u8, u8),
        FgBg(u8, u8, u8, u8, u8, u8),
    }

    let target_w = rgba.width();
    let target_h = rgba.height();
    let mut rows = Vec::with_capacity((target_h as usize).div_ceil(2));
    let mut y = 0u32;
    while y < target_h {
        let mut row = String::with_capacity(target_w as usize * 12);
        let mut last_style: Option<CellStyle> = None;
        for x in 0..target_w {
            let top = rgba.get_pixel(x, y).0;
            let bot = if y + 1 < target_h {
                rgba.get_pixel(x, y + 1).0
            } else {
                [0, 0, 0, 0]
            };
            let top_vis = top[3] >= 128;
            let bot_vis = bot[3] >= 128;
            let (style, ch) = match (top_vis, bot_vis) {
                (false, false) => (CellStyle::Reset, ' '),
                (true, false) => (CellStyle::FgOnly(top[0], top[1], top[2]), '▀'),
                (false, true) => (CellStyle::FgOnly(bot[0], bot[1], bot[2]), '▄'),
                (true, true) => (
                    CellStyle::FgBg(top[0], top[1], top[2], bot[0], bot[1], bot[2]),
                    '▀',
                ),
            };
            if last_style != Some(style) {
                match style {
                    CellStyle::Reset => row.push_str("\x1b[0m"),
                    CellStyle::FgOnly(r, g, b) => {
                        let _ = write!(row, "\x1b[0m\x1b[38;2;{r};{g};{b}m");
                    }
                    CellStyle::FgBg(tr, tg, tb, br, bg, bb) => {
                        let _ = write!(row, "\x1b[38;2;{tr};{tg};{tb};48;2;{br};{bg};{bb}m");
                    }
                }
                last_style = Some(style);
            }
            row.push(ch);
        }
        row.push_str("\x1b[0m");
        rows.push(row);
        y += 2;
    }
    rows
}

/// Computes the clamped frame delay in milliseconds from a decoded GIF frame.
#[inline]
fn gif_frame_delay_ms(frame: &image::Frame) -> u64 {
    let (numer, denom) = frame.delay().numer_denom_ms();
    if denom == 0 {
        100u64
    } else {
        (numer as u64 / denom as u64).clamp(20, 5000)
    }
}

/// Decodes a GIF according to `gif_mode`:
/// - `StaticFirstFrame`: decodes only frame 0 for instant non-TTY output.
/// - `BackgroundStream`: decodes frame 0 immediately and decodes frames `1..N`
///   on a background worker thread so interactive startup does not stall.
/// - `SyncAll`: decodes all frames synchronously.
fn try_decode_gif(
    bytes: Vec<u8>,
    max_cols: usize,
    max_rows: usize,
    gif_mode: GifDecodeMode,
) -> Option<PredecodedImage> {
    use image::AnimationDecoder;
    let decoder = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(&bytes)).ok()?;
    let mut frames_iter = decoder.into_frames();
    let first_frame = frames_iter.next()?.ok()?;

    let first_buf = first_frame.buffer();
    let (target_w, target_h) = compute_target_dimensions(
        first_buf.width() as f64,
        first_buf.height() as f64,
        max_cols,
        max_rows,
        false,
    );
    let first_resized = image::imageops::resize(
        first_buf,
        target_w,
        target_h,
        image::imageops::FilterType::Triangle,
    );
    let first_lines = render_rgba_to_halfblocks(&first_resized);
    let first_delay = Duration::from_millis(gif_frame_delay_ms(&first_frame).clamp(50, 5000));

    if gif_mode == GifDecodeMode::StaticFirstFrame {
        return Some(PredecodedImage::HalfBlocks(first_lines));
    }

    // Peek at frame 1 to detect whether the GIF is actually multi-frame.
    let second_frame = frames_iter.next().and_then(Result::ok);
    let Some(second_frame) = second_frame else {
        return Some(PredecodedImage::HalfBlocks(first_lines));
    };

    if gif_mode == GifDecodeMode::BackgroundStream {
        drop(frames_iter);
        drop(first_frame);
        drop(second_frame);

        let slot: GifFrameSlot = Arc::new(Mutex::new(None));
        let done = Arc::new(AtomicBool::new(false));
        let cancel = Arc::new(AtomicBool::new(false));

        let pending = PendingGifFrames {
            slot: Arc::clone(&slot),
            done: Arc::clone(&done),
            cancel: Arc::clone(&cancel),
        };

        std::thread::spawn(move || {
            let decoded = decode_remaining_gif_frames(&bytes, target_w, target_h, Some(&cancel));
            if let Some(extra) = decoded {
                if let Ok(mut guard) = slot.lock() {
                    *guard = Some(extra);
                }
            }
            done.store(true, Ordering::Release);
        });

        return Some(PredecodedImage::AnimatedGif {
            frames: vec![(first_lines, first_delay)],
            pending: Some(pending),
        });
    }

    // GifDecodeMode::SyncAll
    let mut raw_frames = Vec::new();
    raw_frames.push(first_frame);
    raw_frames.push(second_frame);
    raw_frames.extend(frames_iter.filter_map(Result::ok));

    let stride = raw_frames.len().div_ceil(MAX_GIF_FRAMES).max(1);
    let mut out = Vec::with_capacity(raw_frames.len().min(MAX_GIF_FRAMES));
    // Reuse already-rendered frame 0 when stride == 1
    let mut i = if stride == 1 {
        out.push((first_lines, first_delay));
        1usize
    } else {
        0usize
    };
    while i < raw_frames.len() {
        let mut total_ms = 0u64;
        let end = (i + stride).min(raw_frames.len());
        for f in &raw_frames[i..end] {
            total_ms = total_ms.saturating_add(gif_frame_delay_ms(f));
        }
        let resized = image::imageops::resize(
            raw_frames[i].buffer(),
            target_w,
            target_h,
            image::imageops::FilterType::Triangle,
        );
        out.push((
            render_rgba_to_halfblocks(&resized),
            Duration::from_millis(total_ms.clamp(50, 5000)),
        ));
        i = end;
    }
    Some(PredecodedImage::AnimatedGif {
        frames: out,
        pending: None,
    })
}

/// Decodes frames `1..N` of an animated GIF (with stride-sampling if over
/// `MAX_GIF_FRAMES`), stopping early if `cancel` is signaled.
fn decode_remaining_gif_frames(
    bytes: &[u8],
    target_w: u32,
    target_h: u32,
    cancel: Option<&AtomicBool>,
) -> Option<Vec<(Vec<String>, Duration)>> {
    use image::AnimationDecoder;
    let decoder = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    let mut raw_frames = Vec::new();
    for frame in decoder.into_frames() {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            return None;
        }
        if let Ok(f) = frame {
            raw_frames.push(f);
        }
    }
    if raw_frames.len() <= 1 {
        return None;
    }

    let stride = raw_frames.len().div_ceil(MAX_GIF_FRAMES).max(1);
    let mut out = Vec::with_capacity(raw_frames.len().min(MAX_GIF_FRAMES));
    let mut i = stride.min(raw_frames.len());
    while i < raw_frames.len() {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            return None;
        }
        let mut total_ms = 0u64;
        let end = (i + stride).min(raw_frames.len());
        for f in &raw_frames[i..end] {
            total_ms = total_ms.saturating_add(gif_frame_delay_ms(f));
        }
        let resized = image::imageops::resize(
            raw_frames[i].buffer(),
            target_w,
            target_h,
            image::imageops::FilterType::Triangle,
        );
        out.push((
            render_rgba_to_halfblocks(&resized),
            Duration::from_millis(total_ms.clamp(50, 5000)),
        ));
        i = end;
    }
    Some(out)
}

/// Resolves a Markdown image path against `base_dir` (expanding leading `~/`).
fn resolve_markdown_image_path(raw: &str, base_dir: Option<&Path>) -> PathBuf {
    let expanded = if let Some(rest) = raw.strip_prefix("~/") {
        if let Ok(home) = std::env::var("HOME") {
            PathBuf::from(home).join(rest)
        } else {
            PathBuf::from(raw)
        }
    } else {
        PathBuf::from(raw)
    };
    if expanded.is_absolute() {
        expanded
    } else if let Some(dir) = base_dir {
        dir.join(expanded)
    } else {
        expanded
    }
}

/// Resolves the `{cache_dir}/images` directory used to cache downloaded web images.
fn resolve_image_cache_dir() -> PathBuf {
    let cfg_path = bashmenu_core::resolve_app_path("bashmenu.yml");
    let cfg_dir = cfg_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(bashmenu_core::get_user_config_dir);
    let base_cache = bashmenu_core::load_config(&cfg_path)
        .ok()
        .and_then(|cfg| {
            let raw = cfg.settings.cache_dir.clone()?;
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return None;
            }
            let ctx = bashmenu_core::MacroContext::new(&cfg).with_allow_command_macros(false);
            let interpolated = bashmenu_core::interpolate_placeholders(trimmed, &ctx);
            let expanded = if let Some(rest) = interpolated.strip_prefix("~/") {
                if let Ok(home) = std::env::var("HOME") {
                    PathBuf::from(home).join(rest)
                } else {
                    PathBuf::from(&interpolated)
                }
            } else {
                PathBuf::from(&interpolated)
            };
            Some(if expanded.is_absolute() {
                expanded
            } else {
                cfg_dir.join(expanded)
            })
        })
        .unwrap_or_else(|| cfg_dir.join("cache"));
    base_cache.join("images")
}

/// Pending cache write metadata `(cache_dir, hash_hex, cache_path, bytes)` for
/// a newly downloaded remote image.
type RemoteCacheWrite = (PathBuf, String, PathBuf, Vec<u8>);

/// Loads a remote `http(s)://` image from `cache_dir/<sha256>.img` if cached,
/// or downloads it via the shared `ureq::Agent`. Returns the raw bytes plus
/// optional deferred cache-write metadata (written only after successful decode).
fn fetch_remote_image_bytes(
    url: &str,
    cache_dir: &Path,
    agent: &ureq::Agent,
) -> Option<(Vec<u8>, Option<RemoteCacheWrite>)> {
    let mut hasher = Sha256::new();
    hasher.update(url.as_bytes());
    let digest = hasher.finalize();
    let hash_hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    let cache_path = cache_dir.join(format!("{hash_hex}.img"));
    if cache_path.is_file() {
        let bytes = std::fs::read(&cache_path).ok()?;
        return Some((bytes, None));
    }

    let mut resp = agent
        .get(url)
        .header("User-Agent", concat!("bmpager/", env!("CARGO_PKG_VERSION")))
        .call()
        .ok()?;
    let bytes = resp
        .body_mut()
        .with_config()
        .limit(MAX_REMOTE_IMAGE_BYTES)
        .read_to_vec()
        .ok()?;

    let cache_write = (cache_dir.to_path_buf(), hash_hex, cache_path, bytes.clone());
    Some((bytes, Some(cache_write)))
}

/// Atomically writes validated remote image bytes into `cache_dir/<hash>.img`.
fn write_remote_image_cache(cache_dir: &Path, hash_hex: &str, cache_path: &Path, bytes: &[u8]) {
    if std::fs::create_dir_all(cache_dir).is_err() {
        return;
    }
    let tmp_path = cache_dir.join(format!("{hash_hex}.tmp.{}", std::process::id()));
    if std::fs::write(&tmp_path, bytes).is_err() {
        let _ = std::fs::remove_file(&tmp_path);
        return;
    }
    if std::fs::rename(&tmp_path, cache_path).is_err() {
        let _ = std::fs::remove_file(&tmp_path);
    }
}

/// Shared lazily-loaded system font resolver for SVG `<text>` rendering.
fn svg_resolvers() -> resvg::usvg::Resolvers<'static> {
    static RESOLVER: std::sync::OnceLock<resvg::usvg::FontdbResolver> = std::sync::OnceLock::new();
    let font = RESOLVER.get_or_init(|| {
        resvg::usvg::FontdbResolver::new(|| {
            let mut db = resvg::usvg::fontdb::Database::new();
            db.load_system_fonts();
            // Ensure generic CSS font families (e.g. `sans-serif` used by shields.io)
            // always resolve even on minimal Linux systems.
            let first_family = db
                .faces()
                .find_map(|f| f.families.first().map(|(name, _)| name.clone()));
            if let Some(first_family) = first_family {
                let preferred_sans = ["DejaVu Sans", "Liberation Sans", "Noto Sans", "Arial"]
                    .into_iter()
                    .find(|cand| {
                        db.faces()
                            .any(|f| f.families.iter().any(|(n, _)| n == cand))
                    })
                    .map(String::from)
                    .unwrap_or_else(|| first_family.clone());
                db.set_sans_serif_family(&preferred_sans);
                db.set_serif_family(&preferred_sans);
                db.set_monospace_family(&first_family);
            }
            db
        })
    });
    resvg::usvg::Resolvers {
        font,
        ..Default::default()
    }
}

/// Extracted text segment from a badge-like SVG (`shields.io`, GitHub Actions, etc.).
struct SvgBadgeSegment {
    text: String,
    center_x: f32,
    fg_rgb: Option<(u8, u8, u8)>,
    opacity: f32,
}

fn collect_svg_text_segments(group: &resvg::usvg::Group, out: &mut Vec<SvgBadgeSegment>) {
    for node in group.children() {
        match node {
            resvg::usvg::Node::Group(g) => collect_svg_text_segments(g, out),
            resvg::usvg::Node::Text(text) => {
                let mut label = String::new();
                let mut fg_rgb: Option<(u8, u8, u8)> = None;
                let mut best_opacity = 0.0f32;
                for chunk in text.chunks() {
                    let s = chunk.text().trim();
                    if !s.is_empty() {
                        if !label.is_empty() {
                            label.push(' ');
                        }
                        label.push_str(s);
                    }
                    for span in chunk.spans() {
                        if let Some(fill) = span.fill() {
                            let op = fill.opacity().get();
                            if op > best_opacity {
                                best_opacity = op;
                                if let resvg::usvg::Paint::Color(c) = fill.paint() {
                                    fg_rgb = Some((c.red, c.green, c.blue));
                                }
                            }
                        }
                    }
                }
                if !label.is_empty() && best_opacity >= 0.5 {
                    let bbox = text.abs_bounding_box();
                    let center_x = bbox.x() + bbox.width() * 0.5;
                    out.push(SvgBadgeSegment {
                        text: label,
                        center_x,
                        fg_rgb,
                        opacity: best_opacity,
                    });
                }
            }
            _ => {}
        }
    }
}

/// Detects badge-like SVGs (`height <= 48px`, wide aspect ratio, containing
/// legible `<text>` elements) and renders them as a crisp 3-row Option B badge
/// (`▄` top cap, bold TrueColor terminal text middle row, `▀` bottom cap) using
/// the exact background and foreground colors sampled from the SVG.
fn try_render_svg_badge(bytes: &[u8]) -> Option<([String; 3], usize)> {
    let opt = resvg::usvg::Options::default();
    let resolvers = svg_resolvers();
    let tree = resvg::usvg::Tree::from_data(bytes, &opt, &resolvers).ok()?;
    let size = tree.size();
    let w = size.width();
    let h = size.height();
    if h > 48.0 || h < 8.0 || w < h * 1.5 {
        return None;
    }

    let mut raw_segs = Vec::new();
    collect_svg_text_segments(tree.root(), &mut raw_segs);
    if raw_segs.is_empty() {
        return None;
    }

    raw_segs.sort_by(|a, b| {
        a.center_x
            .partial_cmp(&b.center_x)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    // Deduplicate identical text at nearly the same x (e.g., shadow/duplicate layers)
    let mut segs: Vec<SvgBadgeSegment> = Vec::new();
    for seg in raw_segs {
        if let Some(prev) = segs.last_mut() {
            if prev.text == seg.text && (prev.center_x - seg.center_x).abs() < 6.0 {
                if seg.opacity >= prev.opacity {
                    *prev = seg;
                }
                continue;
            }
        }
        segs.push(seg);
    }
    if segs.is_empty() || segs.len() > 6 {
        return None;
    }

    // Rasterize at native CSS resolution to sample exact segment background colors
    let pw = (w.round() as u32).max(4);
    let ph = (h.round() as u32).max(4);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(pw, ph)?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );
    let data = pixmap.data();
    let sample_rgb = |x: u32, y: u32| -> Option<(u8, u8, u8)> {
        let sx = x.min(pw - 1);
        let sy = y.min(ph - 1);
        let idx = ((sy * pw + sx) * 4) as usize;
        let a = data[idx + 3];
        if a < 128 {
            return None;
        }
        let af = a as f32 / 255.0;
        Some((
            (data[idx] as f32 / af).round().min(255.0) as u8,
            (data[idx + 1] as f32 / af).round().min(255.0) as u8,
            (data[idx + 2] as f32 / af).round().min(255.0) as u8,
        ))
    };

    let mut row0 = String::new();
    let mut row1 = String::new();
    let mut row2 = String::new();
    let mut total_w = 0usize;

    for seg in segs {
        let sx = (seg.center_x.round().max(2.0) as u32).min(pw.saturating_sub(2));
        // Sample near top/bottom edge (2px inset) where pure background rect sits
        let (br, bg, bb) = sample_rgb(sx, 2.min(ph - 1))
            .or_else(|| sample_rgb(sx, ph.saturating_sub(3)))
            .unwrap_or((85, 85, 85));
        let (fr, fg, fb) = seg.fg_rgb.unwrap_or_else(|| {
            let luma = 0.299 * br as f32 + 0.587 * bg as f32 + 0.114 * bb as f32;
            if luma > 160.0 {
                (20, 20, 20)
            } else {
                (255, 255, 255)
            }
        });

        let padded = format!(" {} ", seg.text);
        let seg_w = UnicodeWidthStr::width(padded.as_str());
        row0.push_str(&format!(
            "\x1b[0m\x1b[38;2;{br};{bg};{bb}m{}",
            "▄".repeat(seg_w)
        ));
        row1.push_str(&format!(
            "\x1b[38;2;{fr};{fg};{fb};48;2;{br};{bg};{bb};1m{padded}\x1b[0m"
        ));
        row2.push_str(&format!(
            "\x1b[0m\x1b[38;2;{br};{bg};{bb}m{}",
            "▀".repeat(seg_w)
        ));
        total_w += seg_w;
    }

    Some(([row0, row1, row2], total_w))
}

/// Computes natural half-block pixel dimensions `(target_w, target_h)` for an
/// image of intrinsic size `(src_w, src_h)` within `(max_cols, max_rows * 2)`.
///
/// Uses ~3 CSS pixels per half-block cell (`~2.5x` typical browser display size
/// so badges and icons stay compact yet legible, while large photos/diagrams
/// still scale cleanly up to the viewport bounds).
fn compute_target_dimensions(
    src_w: f64,
    src_h: f64,
    max_cols: usize,
    max_rows: usize,
    is_svg: bool,
) -> (u32, u32) {
    let w = src_w.max(1.0);
    let h = src_h.max(1.0);
    let max_px_w = max_cols.max(1) as f64;
    let max_px_h = (max_rows.max(1) * 2) as f64;

    // For SVGs and small raster badges/icons (<= 64px tall), map ~3 source px
    // to 1 half-block pixel so shields.io badges (e.g. 110x20) render at ~37x3
    // terminal cells instead of 110x10. Tiny swatches (<= 24px) keep 1:1 scale.
    let natural_scale: f64 = if (is_svg || h <= 64.0) && (w > 24.0 || h > 24.0) {
        1.0 / 3.0
    } else {
        1.0
    };

    let fit_scale = (max_px_w / w).min(max_px_h / h);
    let scale = natural_scale.min(fit_scale);

    let target_w = ((w * scale).round() as u32).max(1);
    let target_h = ((h * scale).round() as u32).max(2);
    (target_w, target_h)
}

/// Decodes a raster image (PNG/JPEG/WebP) or rasterizes an SVG at full
/// terminal pixel resolution for Kitty Graphics Protocol inline placement.
///
/// Returns `(png_bytes, pixel_w, pixel_h, cell_cols, cell_rows)`.
fn decode_image_or_svg_for_kitty(
    bytes: &[u8],
    max_cols: usize,
    max_rows: usize,
) -> Option<(Vec<u8>, u32, u32, usize, usize)> {
    let (cell_w, cell_h) = bashmenu_tui::query_terminal_cell_pixel_size();
    let max_px_w = ((max_cols.max(1) as u32) * cell_w).min(1200);
    let max_px_h = ((max_rows.max(1) as u32) * cell_h).min(800);

    let fit_dims = |src_w: f64, src_h: f64| -> (u32, u32) {
        let w = src_w.max(1.0);
        let h = src_h.max(1.0);
        let scale = (max_px_w as f64 / w).min(max_px_h as f64 / h).min(1.0);
        (
            ((w * scale).round() as u32).max(1),
            ((h * scale).round() as u32).max(1),
        )
    };

    let (png_bytes, pixel_w, pixel_h) = if !looks_like_svg(bytes) {
        let img = image::load_from_memory(bytes).ok()?;
        let (target_w, target_h) = fit_dims(img.width() as f64, img.height() as f64);
        let is_png = bytes.starts_with(b"\x89PNG\r\n\x1a\n");
        if is_png && img.width() == target_w && img.height() == target_h {
            (bytes.to_vec(), target_w, target_h)
        } else {
            let resized = if img.width() == target_w && img.height() == target_h {
                img
            } else {
                img.resize_exact(target_w, target_h, image::imageops::FilterType::Triangle)
            };
            let mut out = Vec::new();
            resized
                .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
                .ok()?;
            (out, target_w, target_h)
        }
    } else {
        let opt = resvg::usvg::Options::default();
        let resolvers = svg_resolvers();
        let tree = resvg::usvg::Tree::from_data(bytes, &opt, &resolvers).ok()?;
        let size = tree.size();
        let (target_w, target_h) = fit_dims(size.width() as f64, size.height() as f64);
        let mut pixmap = resvg::tiny_skia::Pixmap::new(target_w, target_h)?;
        let sx = target_w as f32 / size.width().max(1.0);
        let sy = target_h as f32 / size.height().max(1.0);
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::from_scale(sx, sy),
            &mut pixmap.as_mut(),
        );
        let mut rgba = image::RgbaImage::new(target_w, target_h);
        let src = pixmap.data();
        for y in 0..target_h {
            for x in 0..target_w {
                let idx = ((y * target_w + x) * 4) as usize;
                let a = src[idx + 3];
                let (r, g, b) = if a == 0 {
                    (0, 0, 0)
                } else if a == 255 {
                    (src[idx], src[idx + 1], src[idx + 2])
                } else {
                    let af = a as f32 / 255.0;
                    (
                        ((src[idx] as f32 / af).round().clamp(0.0, 255.0)) as u8,
                        ((src[idx + 1] as f32 / af).round().clamp(0.0, 255.0)) as u8,
                        ((src[idx + 2] as f32 / af).round().clamp(0.0, 255.0)) as u8,
                    )
                };
                rgba.put_pixel(x, y, image::Rgba([r, g, b, a]));
            }
        }
        let mut out = Vec::new();
        image::DynamicImage::ImageRgba8(rgba)
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .ok()?;
        (out, target_w, target_h)
    };

    let cols = ((pixel_w as f64) / (cell_w as f64))
        .ceil()
        .clamp(1.0, max_cols.max(1) as f64) as usize;
    let rows = ((pixel_h as f64) / (cell_h as f64))
        .ceil()
        .clamp(1.0, max_rows.max(1) as f64) as usize;
    Some((png_bytes, pixel_w, pixel_h, cols, rows))
}

/// Decodes raster image bytes (PNG/JPEG/WebP/GIF) or rasterizes an SVG/SVGZ
/// into an RGBA buffer sized to fit `(max_cols, max_rows * 2)` pixels.
fn decode_image_or_svg(bytes: &[u8], max_cols: usize, max_rows: usize) -> Option<image::RgbaImage> {
    if !looks_like_svg(bytes) {
        let img = image::load_from_memory(bytes).ok()?;
        let (target_w, target_h) = compute_target_dimensions(
            img.width() as f64,
            img.height() as f64,
            max_cols,
            max_rows,
            false,
        );
        let resized = if img.width() > target_w.saturating_mul(2)
            && img.height() > target_h.saturating_mul(2)
        {
            img.thumbnail_exact(target_w, target_h)
        } else {
            img.resize_exact(target_w, target_h, image::imageops::FilterType::Triangle)
        };
        return Some(resized.to_rgba8());
    }

    let opt = resvg::usvg::Options::default();
    let resolvers = svg_resolvers();
    let tree = resvg::usvg::Tree::from_data(bytes, &opt, &resolvers).ok()?;
    let size = tree.size();
    let (target_w, target_h) = compute_target_dimensions(
        size.width() as f64,
        size.height() as f64,
        max_cols,
        max_rows,
        true,
    );

    let mut pixmap = resvg::tiny_skia::Pixmap::new(target_w, target_h)?;
    let sx = target_w as f32 / size.width().max(1.0);
    let sy = target_h as f32 / size.height().max(1.0);
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(sx, sy),
        &mut pixmap.as_mut(),
    );

    // Un-premultiply tiny-skia's premultiplied RGBA pixels into straight RGBA.
    let mut out = image::RgbaImage::new(target_w, target_h);
    let src = pixmap.data();
    for y in 0..target_h {
        for x in 0..target_w {
            let idx = ((y * target_w + x) * 4) as usize;
            let a = src[idx + 3];
            let (r, g, b) = if a == 0 {
                (0, 0, 0)
            } else if a == 255 {
                (src[idx], src[idx + 1], src[idx + 2])
            } else {
                let af = a as f32 / 255.0;
                (
                    (src[idx] as f32 / af).round().min(255.0) as u8,
                    (src[idx + 1] as f32 / af).round().min(255.0) as u8,
                    (src[idx + 2] as f32 / af).round().min(255.0) as u8,
                )
            };
            out.put_pixel(x, y, image::Rgba([r, g, b, a]));
        }
    }
    Some(out)
}

/// Word-wraps a table cell string to fit within `max_width` visual terminal cells,
/// preserving ANSI formatting sequences and hard-breaking words that exceed `max_width`.
fn wrap_cell_text(text: &str, max_width: usize) -> Vec<String> {
    if max_width == 0 {
        return vec![String::new()];
    }
    if text.contains('\n') {
        let mut all_lines = Vec::new();
        for segment in text.split('\n') {
            all_lines.extend(wrap_cell_single_line(segment, max_width));
        }
        if all_lines.is_empty() {
            all_lines.push(String::new());
        }
        return all_lines;
    }
    wrap_cell_single_line(text, max_width)
}

/// Returns `true` if `s` contains an OSC 8 hyperlink opener (`\x1b]8;...;<uri>`)
/// that has not been closed by a subsequent `\x1b]8;;` terminator.
fn has_unclosed_osc8(s: &str) -> bool {
    let mut open = false;
    let mut rest = s;
    while let Some(pos) = rest.find("\x1b]8;") {
        let after = &rest[pos + 4..];
        let term = after
            .find("\x1b\\")
            .map(|p| (p, 2))
            .into_iter()
            .chain(after.find('\x07').map(|p| (p, 1)))
            .min_by_key(|&(p, _)| p);
        let Some((end, term_len)) = term else {
            break;
        };
        let payload = &after[..end];
        let uri = payload.split_once(';').map_or("", |(_, u)| u);
        open = !uri.is_empty();
        rest = &after[end + term_len..];
    }
    open
}

fn wrap_cell_single_line(text: &str, max_width: usize) -> Vec<String> {
    if let Some(raw) = text.strip_prefix(PREFORMATTED_CELL_ROW) {
        if crate::ansi::visual_width(raw) <= max_width {
            return vec![raw.to_string()];
        }
        let (mut clipped, _) = crate::ansi::split_ansi_line(raw, max_width);
        if has_unclosed_osc8(&clipped) {
            clipped.push_str("\x1b]8;;\x1b\\");
        }
        return vec![clipped];
    }
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return vec![String::new()];
    }

    if crate::ansi::visual_width(trimmed) <= max_width {
        return vec![trimmed.to_string()];
    }

    let mut lines = Vec::new();
    let mut cur_line = String::new();
    let mut cur_vis = 0;

    for word in trimmed.split_whitespace() {
        let word_vis = crate::ansi::visual_width(word);
        if cur_line.is_empty() {
            if word_vis <= max_width {
                cur_line.push_str(word);
                cur_vis = word_vis;
            } else {
                let mut rem = word.to_string();
                while !rem.is_empty() {
                    let (chunk, tail) = crate::ansi::split_ansi_line(&rem, max_width);
                    if chunk.is_empty() {
                        let mut chars = rem.chars();
                        if let Some(ch) = chars.next() {
                            lines.push(ch.to_string());
                            rem = chars.as_str().to_string();
                        } else {
                            break;
                        }
                    } else {
                        lines.push(chunk);
                        rem = tail;
                    }
                }
            }
        } else if cur_vis + 1 + word_vis <= max_width {
            cur_line.push(' ');
            cur_line.push_str(word);
            cur_vis += 1 + word_vis;
        } else {
            lines.push(cur_line);
            cur_line = String::new();
            cur_vis = 0;
            if word_vis <= max_width {
                cur_line.push_str(word);
                cur_vis = word_vis;
            } else {
                let mut rem = word.to_string();
                while !rem.is_empty() {
                    let (chunk, tail) = crate::ansi::split_ansi_line(&rem, max_width);
                    if chunk.is_empty() {
                        let mut chars = rem.chars();
                        if let Some(ch) = chars.next() {
                            lines.push(ch.to_string());
                            rem = chars.as_str().to_string();
                        } else {
                            break;
                        }
                    } else {
                        lines.push(chunk);
                        rem = tail;
                    }
                }
            }
        }
    }

    if !cur_line.is_empty() {
        lines.push(cur_line);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_commonmark_nul_replaced_with_fffd() {
        let rendered = render_markdown_full("hello\0world\n", 80, None, false, false);
        let plain = crate::ansi::strip_ansi(&rendered.text);
        assert!(
            !plain.contains('\0'),
            "CommonMark §2.3: NUL byte must not remain in rendered output"
        );
        assert!(
            plain.contains("hello\u{FFFD}world"),
            "CommonMark §2.3: U+0000 must be replaced with U+FFFD, got: {plain:?}"
        );
    }

    #[test]
    fn test_commonmark_task_lists_inline_punctuation_and_nested_blocks() {
        let md = "\
- [x] Done task
- [ ] Open task
  - Nested item

Check **bold**, *italic*! See ([link](https://example.com)).

> Outer quote
> > Inner quote
>
> Back to outer
";
        let rendered = render_markdown_full(md, 80, None, false, false);
        let plain = crate::ansi::strip_ansi(&rendered.text);

        // Task list markers rendered
        assert!(plain.contains("[x] Done task"), "got:\n{plain}");
        assert!(plain.contains("[ ] Open task"), "got:\n{plain}");
        // Nested list indents deeper than top-level
        let open_line = plain.lines().find(|l| l.contains("Open task")).unwrap();
        let nested_line = plain.lines().find(|l| l.contains("Nested item")).unwrap();
        let open_indent = open_line.len() - open_line.trim_start().len();
        let nested_indent = nested_line.len() - nested_line.trim_start().len();
        assert!(
            nested_indent > open_indent,
            "nested list must indent deeper: {open_line:?} vs {nested_line:?}"
        );

        // Inline punctuation has no bogus spaces
        assert!(
            plain.contains("Check bold, italic! See (link)."),
            "inline punctuation spacing broken:\n{plain}"
        );

        // Nested blockquotes stack bars and preserve outer bar after closing inner
        assert!(plain.contains("│ │ Inner quote"), "got:\n{plain}");
        assert!(plain.contains("│ Back to outer"), "got:\n{plain}");
    }

    #[test]
    fn test_commonmark_table_alignment_strikethrough_html_and_headings() {
        let md = "\
# A Very Long H1 Heading Title That Must Wrap Cleanly Inside Its Box Frame Without Overflowing

###### Level Six Heading

| Left | Center | Right |
| :--- | :---: | ---: |
| a | b | ~~99~~ |

Line one<br>Line two

<!-- hidden comment -->
<details><summary>Visible Summary</summary></details>

![Alt `code`](missing.png)
";
        let rendered = render_markdown_full(md, 50, None, false, false);
        let plain = crate::ansi::strip_ansi(&rendered.text);

        // H1 box rows all match top border width
        let h1_rows: Vec<&str> = plain
            .lines()
            .filter(|l| l.starts_with('┏') || l.starts_with('┃') || l.starts_with('┗'))
            .collect();
        assert!(
            h1_rows.len() >= 4,
            "long H1 should wrap into multiple lines:\n{plain}"
        );
        let h1_w = crate::ansi::visual_width(h1_rows[0]);
        for row in &h1_rows {
            assert_eq!(
                crate::ansi::visual_width(row),
                h1_w,
                "H1 box row width mismatch: {row:?}"
            );
        }

        // H6 renders 6 hashes
        assert!(plain.contains("###### Level Six Heading"), "got:\n{plain}");

        // Table alignment: Right column value "99" is right-aligned (leading spaces before 99)
        let data_row = plain.lines().find(|l| l.contains("99")).unwrap();
        assert!(
            data_row.contains("    99 │"),
            "expected right-aligned cell for '99', got: {data_row:?}"
        );
        // Strikethrough ANSI escape (\x1b[9m) present inside table cell
        assert!(
            rendered.text.contains("\x1b[9m99"),
            "expected strikethrough in table cell"
        );

        // HTML handling: <br> splits lines, comment omitted, <summary> text preserved
        assert!(plain.contains("Line one\nLine two"), "got:\n{plain}");
        assert!(!plain.contains("hidden comment"));
        assert!(plain.contains("Visible Summary"), "got:\n{plain}");

        // Code inside image alt text preserved
        assert!(
            plain.contains("[Image: Alt code (missing.png)]"),
            "got:\n{plain}"
        );
    }

    #[test]
    fn test_exact_anchors_and_semantic_html_rendering() {
        let doc = r#"# Guide

Intro text.

<a id="custom-target"></a>
Custom target paragraph with <b>bold</b>, <i>italic</i>, <u>under</u>, and <kbd>Ctrl+S</kbd>.

## Setup Instructions {#short-id}

<ul>
  <li>First bullet</li>
  <li>Second bullet</li>
</ul>

<table>
  <tr><th align="left">Key</th><th align="right">Val</th></tr>
  <tr><td>Alpha</td><td>42</td></tr>
</table>

<p align="right">Right aligned</p>
<div dir="rtl">RTL line</div>
"#;
        let rendered = render_markdown_full(doc, 60, None, false, false);
        let plain = crate::ansi::strip_ansi(&rendered.text);
        let lines: Vec<&str> = plain.lines().collect();

        // Exact anchors recorded for <a id>, {#short-id}, and slugified heading
        let custom_line = *rendered
            .anchors
            .get("custom-target")
            .expect("custom-target anchor must be recorded");
        assert!(custom_line >= 1 && custom_line <= lines.len());

        let short_line = *rendered
            .anchors
            .get("short-id")
            .expect("{#short-id} heading attribute anchor must be recorded");
        assert!(
            lines[short_line - 1].contains("## Setup Instructions"),
            "short-id should point to Setup Instructions heading, got line {}: {:?}",
            short_line,
            lines[short_line - 1]
        );
        assert_eq!(
            rendered.anchors.get("setup-instructions"),
            Some(&short_line)
        );

        // Semantic HTML formatting present
        assert!(rendered.text.contains("\x1b[1mbold\x1b[0m"), "bold HTML");
        assert!(
            rendered.text.contains("\x1b[3mitalic\x1b[0m"),
            "italic HTML"
        );
        assert!(
            rendered.text.contains("\x1b[4munder\x1b[0m"),
            "underline HTML"
        );
        assert!(plain.contains("`Ctrl+S`"), "kbd HTML:\n{plain}");

        // HTML list and table rendered structurally
        assert!(plain.contains("• First bullet"), "HTML ul/li:\n{plain}");
        assert!(plain.contains("• Second bullet"), "HTML ul/li:\n{plain}");
        assert!(plain.contains("┌"), "HTML table top border:\n{plain}");
        assert!(plain.contains("Alpha"), "HTML table cell:\n{plain}");
        assert!(plain.contains("42"), "HTML table cell:\n{plain}");

        // Right alignment & dir="rtl" pad on the left
        let right_line = lines.iter().find(|l| l.contains("Right aligned")).unwrap();
        assert!(
            right_line.starts_with("   "),
            "expected right-aligned padding, got: {right_line:?}"
        );
        let rtl_line = lines.iter().find(|l| l.contains("RTL line")).unwrap();
        assert!(
            rtl_line.starts_with("   "),
            "expected RTL right-aligned padding, got: {rtl_line:?}"
        );
    }

    #[test]
    fn test_multi_word_link_keeps_spaces_underlined_and_clickable_as_single_osc8_span() {
        let md = "See [Click Here Now](https://example.com) today.\n";
        let rendered = render_markdown_full(md, 80, None, true, false);
        let line = rendered
            .text
            .lines()
            .find(|l| l.contains("Click Here Now"))
            .expect("rendered line should contain continuous 'Click Here Now'");

        // Exactly ONE OSC 8 open sequence for the whole multi-word link
        let osc_open = "\x1b]8;;https://example.com\x1b\\";
        assert_eq!(
            line.matches(osc_open).count(),
            1,
            "Multi-word link must be a single continuous OSC 8 span: {line:?}"
        );

        // Clicking on the space between "Click" and "Here" (visual col 9: "See Click Here")
        // must still hit the link, while the space before "Click" (col 3) must NOT.
        assert!(crate::links::find_link_at_column(line, 1, 3).is_none());
        assert_eq!(
            crate::links::find_link_at_column(line, 1, 9).map(|l| l.url),
            Some("https://example.com".to_string())
        );
    }

    static UNICODE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct OverrideResetGuard;
    impl Drop for OverrideResetGuard {
        fn drop(&mut self) {
            bashmenu_tui::set_unicode_fonts_override(None);
        }
    }

    #[test]
    fn test_unicode_font_tags_bbcode_and_html() {
        let _lock = UNICODE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        bashmenu_tui::set_unicode_fonts_override(Some(true));
        let _reset = OverrideResetGuard;

        let md = concat!(
            "# [font=fraktur]Hello[/font]\n\n",
            "Inline [font=script]Magic[/font] and [ufont=flip]Hello **World**![/ufont].\n\n",
            "[font=flip]hello\nworld[/font]\n\n",
            "<font face=\"wide\">AB</font> and <span font=\"runic\">hi</span>\n\n",
            "- [font=script]Unclosed item\n",
            "- Plain next item\n\n",
            "| Col |\n",
            "| --- |\n",
            "| [font=double-struck]Z[/font] |\n",
        );
        let rendered = render_markdown_full(md, 80, None, true, false);
        let plain = crate::ansi::strip_ansi(&rendered.text);

        assert!(
            plain.contains(&bashmenu_tui::UnicodeFont::Fraktur.transform("Hello")),
            "expected fraktur heading in:\n{plain}"
        );
        assert!(
            rendered.anchors.contains_key("hello"),
            "expected stable #hello anchor for font-styled heading, got: {:?}",
            rendered.anchors
        );
        assert!(
            plain.contains(&bashmenu_tui::UnicodeFont::Script.transform("Magic")),
            "expected script body text in:\n{plain}"
        );
        assert!(
            plain.contains(&bashmenu_tui::UnicodeFont::Flip.transform("Hello World!")),
            "expected styled flip phrase reversed as a whole in:\n{plain}"
        );
        assert!(
            plain.contains(&bashmenu_tui::UnicodeFont::Flip.transform("hello world")),
            "expected wrapped flip paragraph to preserve space across SoftBreak in:\n{plain}"
        );
        assert!(
            plain.contains(&bashmenu_tui::UnicodeFont::Wide.transform("AB")),
            "expected HTML <font face=\"wide\"> in:\n{plain}"
        );
        assert!(
            plain.contains(&bashmenu_tui::UnicodeFont::Runic.transform("hi")),
            "expected HTML <span font=\"runic\"> in:\n{plain}"
        );
        assert!(
            plain.contains("Plain next item"),
            "unclosed [font=...] in tight list item must not leak into next item:\n{plain}"
        );
        assert!(
            plain.contains(&bashmenu_tui::UnicodeFont::DoubleStruck.transform("Z")),
            "expected table cell Unicode font in:\n{plain}"
        );
        assert!(
            !plain.contains("[font=") && !plain.contains("[/font]"),
            "raw font BBCode tags should be stripped:\n{plain}"
        );
    }

    #[test]
    fn test_table_cell_br_splits_rows_and_preserves_unicode_font() {
        let _lock = UNICODE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _guard = OverrideResetGuard;
        bashmenu_tui::set_unicode_fonts_override(Some(true));

        let md = "\
| Canonical Name | Example |
| :--- | :--- |
| `serif-bold` | [font=\"serif-bold\"]serif-bold <br/> The quick brown fox[/font] |
";
        let rendered = render_markdown_full(md, 90, None, true, false);
        let plain = crate::ansi::strip_ansi(&rendered.text);

        let line1_expected = bashmenu_tui::UnicodeFont::SerifBold.transform("serif-bold");
        let line2_expected = bashmenu_tui::UnicodeFont::SerifBold.transform("The quick brown fox");

        let matching_line1 = plain.lines().find(|l| l.contains(&line1_expected));
        let matching_line2 = plain.lines().find(|l| l.contains(&line2_expected));
        assert!(
            matching_line1.is_some(),
            "expected serif-bold first line in table cell:\n{plain}"
        );
        assert!(
            matching_line2.is_some(),
            "expected serif-bold second line after <br/> in table cell:\n{plain}"
        );
        assert_ne!(
            matching_line1, matching_line2,
            "expected <br/> to split table cell onto separate rows:\n{plain}"
        );
        assert!(
            !plain.contains("<br"),
            "raw <br/> tag must not appear in rendered table:\n{plain}"
        );
    }

    #[test]
    fn test_big_fonts_in_body_and_table_cells() {
        let _lock = UNICODE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _guard = OverrideResetGuard;
        bashmenu_tui::set_unicode_fonts_override(Some(true));

        let md = "\
[font=\"mini\"]HI[/font]

<font face=\"retro\">A1</font>

[font=\"system\"]plain-ok[/font]

[font=\"7seg\"]12[/font]

[font=\"led\"]12[/font]

<span unicode-font=\"outlined\">AB</span>

| Font | Example |
| :--- | :--- |
| `outlined` | [font=\"outlined\"]outlined <br/> 0123[/font] |
| `segmented` | [font=\"segmented\"]segmented <br/> 0123[/font] |
| `mini` | [font=\"mini\"]mini <br/> ABC 123 [/font] |
";
        let rendered = render_markdown_full(md, 100, None, true, false);
        let plain = crate::ansi::strip_ansi(&rendered.text);

        // No raw [font=...] / [/font] or sentinel chars leaked
        assert!(
            !plain.contains("[font=") && !plain.contains("[/font]") && !plain.contains('\x01'),
            "raw font tags or sentinels leaked:\n{plain}"
        );

        // Body BigFont::Mini renders all 3 rows
        for row in bashmenu_tui::big_font::render_big_text(
            "HI",
            bashmenu_tui::big_font::BigFontStyle::Mini,
        ) {
            assert!(
                plain.contains(&row),
                "expected mini body row {row:?} in:\n{plain}"
            );
        }

        // Body HTML <font face="retro"> renders all 3 rows
        for row in bashmenu_tui::big_font::render_big_text(
            "A1",
            bashmenu_tui::big_font::BigFontStyle::Retro,
        ) {
            assert!(
                plain.contains(&row),
                "expected retro body row {row:?} in:\n{plain}"
            );
        }

        // BigFont::System passes through cleanly
        assert!(
            plain.contains("plain-ok"),
            "expected system passthrough:\n{plain}"
        );

        // 7seg precedence stays 1-row UnicodeFont::Segmented, while led renders 4-row Led
        assert!(
            plain.contains(&bashmenu_tui::UnicodeFont::Segmented.transform("12")),
            "expected [font=7seg] to stay 1-row segmented:\n{plain}"
        );
        for row in
            bashmenu_tui::big_font::render_big_text("12", bashmenu_tui::big_font::BigFontStyle::Led)
        {
            assert!(
                plain.contains(&row),
                "expected [font=led] row {row:?} in:\n{plain}"
            );
        }

        // Generic HTML unicode-font="..." works
        assert!(
            plain.contains(&bashmenu_tui::UnicodeFont::Outlined.transform("AB")),
            "expected <span unicode-font=\"outlined\"> in:\n{plain}"
        );

        // Table cell outlined & segmented
        assert!(
            plain.contains(&bashmenu_tui::UnicodeFont::Outlined.transform("outlined")),
            "expected outlined text in table:\n{plain}"
        );
        assert!(
            plain.contains(&bashmenu_tui::UnicodeFont::Segmented.transform("0123")),
            "expected segmented digits in table:\n{plain}"
        );

        // Table cell BigFont::Mini across <br/> expands both lines to 3-row blocks
        for row in bashmenu_tui::big_font::render_big_text(
            "mini",
            bashmenu_tui::big_font::BigFontStyle::Mini,
        ) {
            assert!(
                plain.contains(&row),
                "expected mini table row {row:?} in:\n{plain}"
            );
        }
        for row in bashmenu_tui::big_font::render_big_text(
            "ABC 123",
            bashmenu_tui::big_font::BigFontStyle::Mini,
        ) {
            assert!(
                plain.contains(&row),
                "expected ABC 123 table row {row:?} in:\n{plain}"
            );
        }
    }

    #[test]
    fn test_big_font_edge_cases_sentinel_trailing_osc8_html_cell_and_heading() {
        let _lock = UNICODE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _guard = OverrideResetGuard;
        bashmenu_tui::set_unicode_fonts_override(Some(true));

        // 1. Heading strips [font="mini"] cleanly without leaking \x01 sentinel
        // 2. Literal \x01 in untrusted table cell is sanitized to U+FFFD
        // 3. Trailing text after [/font] in same table cell moves to next line
        // 4. HTML <td> preserves BigFont trailing spaces and clears unclosed <font>
        let md = "# [font=\"mini\"]Title[/font]\n\n\
| Col | Value |\n\
| :--- | :--- |\n\
| raw | \x01sneaky |\n\
| mix | [font=\"mini\"]HI[/font] world |\n\n\
<table><tr><th>K</th><th align=\"right\">V</th></tr>\
<tr><td>unclosed</td><td align=\"right\"><font face=\"retro\">T</td></tr>\
<tr><td>next</td><td>plain-after</td></tr></table>\n";
        let rendered = render_markdown_full(md, 100, None, true, false);
        let plain = crate::ansi::strip_ansi(&rendered.text);

        assert!(!plain.contains('\x01'), "sentinel leaked:\n{plain}");
        assert!(
            rendered.anchors.contains_key("title"),
            "heading anchor slug should be 'title': {:?}",
            rendered.anchors
        );
        assert!(
            plain.contains("\u{FFFD}sneaky"),
            "literal U+0001 should be sanitized to U+FFFD:\n{plain}"
        );

        let hi_rows = bashmenu_tui::big_font::render_big_text(
            "HI",
            bashmenu_tui::big_font::BigFontStyle::Mini,
        );
        let hi_last_line = plain
            .lines()
            .find(|l| l.contains(hi_rows.last().unwrap()))
            .expect("expected final HI row");
        assert!(
            !hi_last_line.contains("world"),
            "trailing 'world' must not glue onto BigFont bottom row:\n{hi_last_line}"
        );
        assert!(
            plain.contains("world"),
            "expected 'world' on subsequent row:\n{plain}"
        );
        assert!(
            plain.contains("plain-after"),
            "unclosed <font face=\"retro\"> must not leak into next <td>:\n{plain}"
        );

        // 5. Narrow table clipping a linked BigFont row must close its OSC 8 hyperlink
        let narrow_md = "\
| A | Link |\n\
| :--- | :--- |\n\
| 1 | [[font=\"tall\"]HELLOWORLD[/font]](https://example.com) |\n";
        let narrow = render_markdown_full(narrow_md, 40, None, true, false);
        assert!(
            !has_unclosed_osc8(&narrow.text),
            "clipped linked BigFont table row left OSC 8 hyperlink unclosed"
        );
    }
}

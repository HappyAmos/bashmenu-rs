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

/// Rendered Markdown output paired with any embedded animated GIFs.
#[derive(Debug, Clone)]
pub struct RenderedMarkdown {
    /// Full ANSI-formatted Markdown document (with frame 0 embedded for GIFs).
    pub text: String,
    /// Multi-frame animated GIFs present in the document.
    pub animations: Vec<AnimatedImage>,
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

    // CommonMark §2.3 (Insecure characters): replace U+0000 with U+FFFD (zero-copy when absent)
    let sanitized: std::borrow::Cow<'_, str> = if source.contains('\0') {
        std::borrow::Cow::Owned(source.replace('\0', "\u{FFFD}"))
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
    /// Accumulated heading text
    heading_text: String,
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
    /// Strikethrough text modifier state
    strikethrough: bool,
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
            heading_text: String::new(),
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
            image_dest: None,
            image_alt: String::new(),
            base_dir,
            allow_images,
            allow_remote_images,
            predecoded_images,
            pending_badges: Vec::new(),
            animations: Vec::new(),
            in_table: false,
            table_head: false,
            table_alignments: Vec::new(),
            table_rows: Vec::new(),
            current_row: Vec::new(),
            current_cell: String::new(),
            bold: false,
            italic: false,
            strikethrough: false,
            blockquote_depth: 0,
        }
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
        for _ in 0..self.blockquote_depth {
            self.current_line.push_str("\x1b[38;5;244m│ \x1b[0m");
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
                        self.current_line.push_str("\x1b[1;32m[x]\x1b[0m ");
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
        } else {
            let sep_w = usize::from(self.pending_space);
            if self.current_line_vis + sep_w + word_vis <= self.width {
                if self.pending_space {
                    self.current_line.push(' ');
                }
                self.current_line.push_str(word);
                self.current_line_vis += sep_w + word_vis;
                self.pending_space = false;
            } else {
                self.flush_line();
                let indent_vis = self.write_line_prefix(true);
                self.current_line.push_str(word);
                self.current_line_vis = indent_vis + word_vis;
                self.pending_space = false;
            }
        }
    }

    /// Iterates over parser events and translates markdown elements into ANSI formatted terminal text.
    fn run<'a>(&mut self, parser: impl Iterator<Item = Event<'a>>) {
        for event in parser {
            match event {
                Event::Start(Tag::Heading { level, .. }) => {
                    self.ensure_blank_line();
                    self.heading_level = Some(level);
                    self.heading_text.clear();
                }
                Event::End(TagEnd::Heading(_)) => {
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
                }
                Event::End(TagEnd::Link) => {
                    self.link_url = None;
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
                        if let Some(ref url) = self.link_url {
                            self.heading_text
                                .push_str(&format!("\x1b]8;;{}\x1b\\{}\x1b]8;;\x1b\\", url, text));
                        } else {
                            self.heading_text.push_str(&text);
                        }
                    } else if self.in_code_block {
                        self.code_block_text.push_str(&text);
                    } else if self.in_table {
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
                            formatted.push_str(&format!(
                                "\x1b]8;;{}\x1b\\\x1b[4;36m{}\x1b[0m\x1b]8;;\x1b\\",
                                url, text
                            ));
                        } else {
                            formatted.push_str(&text);
                        }
                        if (self.bold || self.italic || self.strikethrough)
                            && self.link_url.is_none()
                        {
                            formatted.push_str("\x1b[0m");
                        }
                        self.current_cell.push_str(&formatted);
                    } else {
                        self.handle_styled_text(&text);
                    }
                }
                Event::Code(code) => {
                    if self.image_dest.is_some() {
                        self.image_alt.push_str(&code);
                    } else if self.heading_level.is_some() {
                        self.heading_text.push_str(&code);
                    } else if self.in_table {
                        self.current_cell.push_str(&format!("`{}`", code));
                    } else {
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
                        self.heading_text.push(' ');
                    } else if self.in_table {
                        self.current_cell.push(' ');
                    } else if !self.current_line.is_empty() {
                        self.pending_space = true;
                    }
                }
                Event::HardBreak => {
                    if self.in_table {
                        self.current_cell.push(' ');
                    } else {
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

    /// Handles raw inline/block HTML gracefully in terminal output:
    /// converts `<br>` tags to line breaks, ignores HTML comments, and strips
    /// markup tags while preserving any visible inner text.
    fn handle_html(&mut self, html: &str) {
        let trimmed = html.trim();
        if trimmed.is_empty() || (trimmed.starts_with("<!--") && trimmed.ends_with("-->")) {
            return;
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower == "<br>" || lower == "<br/>" || lower == "<br />" {
            if self.in_table {
                self.current_cell.push(' ');
            } else if self.heading_level.is_some() {
                self.heading_text.push(' ');
            } else {
                self.flush_line();
            }
            return;
        }
        // Strip `<...>` tags; if plain text remains (e.g. `<summary>Details</summary>`),
        // emit it so block HTML content is not silently lost.
        let mut stripped = String::with_capacity(trimmed.len());
        let mut in_tag = false;
        for ch in trimmed.chars() {
            match ch {
                '<' => in_tag = true,
                '>' => in_tag = false,
                _ if !in_tag => stripped.push(ch),
                _ => {}
            }
        }
        let clean = stripped.trim();
        if !clean.is_empty() {
            if self.in_table {
                self.current_cell.push_str(clean);
            } else if self.heading_level.is_some() {
                self.heading_text.push_str(clean);
            } else {
                self.handle_styled_text(clean);
            }
        }
    }

    /// Applies active inline ANSI styles (bold, italic, strikethrough, OSC 8 links)
    /// while preserving exact whitespace boundaries around inline formatting.
    fn handle_styled_text(&mut self, text: &str) {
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
                if self.bold || self.italic || self.strikethrough {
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
        let text = self.heading_text.trim();
        if text.is_empty() {
            return;
        }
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
                        "┃ \x1b[1;37m{}\x1b[0m{}{}{}┃",
                        hline,
                        h1_esc,
                        " ".repeat(pad + 1),
                        ""
                    );
                    self.output
                        .push_str(&format!("{}{}\x1b[0m\n", h1_esc, mid_content));
                }
                self.output
                    .push_str(&format!("{}{}\x1b[0m\n", h1_esc, bot_border));
            }
            HeadingLevel::H2 => {
                self.output.push('\n');
                self.output
                    .push_str(&format!("{}## {}\x1b[0m\n", h2_esc, text));
            }
            HeadingLevel::H3 => {
                self.output.push('\n');
                self.output
                    .push_str(&format!("{}### {}\x1b[0m\n", h3_esc, text));
            }
            HeadingLevel::H4 => {
                self.output
                    .push_str(&format!("\x1b[1;37m#### {}\x1b[0m\n", text));
            }
            HeadingLevel::H5 => {
                self.output
                    .push_str(&format!("\x1b[1;37m##### {}\x1b[0m\n", text));
            }
            HeadingLevel::H6 => {
                self.output
                    .push_str(&format!("\x1b[1;37m###### {}\x1b[0m\n", text));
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
                let vis = crate::ansi::visual_width(cell);
                nat_w[c] = nat_w[c].max(vis);
                for word in cell.split_whitespace() {
                    let w_vis = crate::ansi::visual_width(word);
                    min_w[c] = min_w[c].max(w_vis);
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

        let emit_fallback = |out: &mut String| {
            if is_http {
                let _ = writeln!(
                    out,
                    "\x1b]8;;{dest_trimmed}\x1b\\\x1b[2;36m{fallback_badge}\x1b[0m\x1b]8;;\x1b\\"
                );
            } else {
                let _ = writeln!(out, "\x1b[2;33m{fallback_badge}\x1b[0m");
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
    /// alongside any decoded animated GIFs.
    fn finish_full(mut self) -> RenderedMarkdown {
        self.flush_line();
        RenderedMarkdown {
            text: self.output,
            animations: self.animations,
        }
    }
}

/// Fast magic-byte pre-check returning `true` only when `bytes` plausibly
/// contains an SVG or gzipped SVGZ document. Prevents raster formats (PNG,
/// JPEG, GIF, WebP) from triggering expensive `svg_fontdb()` system font scans.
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
    let cfg_dir = bashmenu_core::get_user_config_dir();
    let cfg_path = cfg_dir.join("bashmenu.yml");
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

/// Shared lazily-loaded system font database for SVG `<text>` rendering.
fn svg_fontdb() -> std::sync::Arc<resvg::usvg::fontdb::Database> {
    static DB: std::sync::OnceLock<std::sync::Arc<resvg::usvg::fontdb::Database>> =
        std::sync::OnceLock::new();
    std::sync::Arc::clone(DB.get_or_init(|| {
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
        std::sync::Arc::new(db)
    }))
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
    let opt = resvg::usvg::Options {
        fontdb: svg_fontdb(),
        ..Default::default()
    };
    let tree = resvg::usvg::Tree::from_data(bytes, &opt).ok()?;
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

    let opt = resvg::usvg::Options {
        fontdb: svg_fontdb(),
        ..Default::default()
    };
    let tree = resvg::usvg::Tree::from_data(bytes, &opt).ok()?;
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
}

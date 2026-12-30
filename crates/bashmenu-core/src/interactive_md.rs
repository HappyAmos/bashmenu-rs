//! Interactive Markdown (`interactive: true`) block parsing and UI-RPC protocol.

use crate::macro_engine::{expand_concat_macros, scan_balanced_macro_end};
use serde::{Deserialize, Serialize};

/// Environment variable carrying the Unix domain socket path for live UI-RPC.
pub const UI_RPC_SOCKET_ENV: &str = "BASHMENU_IPC_SOCK";

/// Environment variable carrying the path to the running `bashmenu` executable
/// so any `bashmenu-<lang>` script can invoke `--ui-rpc-*` commands.
pub const UI_RPC_BIN_ENV: &str = "BASHMENU_BIN";

/// Environment variable carrying a JSON object of all current `[IMH]` form
/// field values (`{"field_id": "value", ...}`) for polyglot script handlers.
pub const UI_RPC_FORM_JSON_ENV: &str = "BASHMENU_FORM_JSON";

/// Environment variable carrying a JSON object of all resolved read-only
/// `[IMH]` document parameters (`{"param": "value", ...}`) for polyglot script handlers.
pub const UI_RPC_VARS_JSON_ENV: &str = "BASHMENU_VARS_JSON";

/// Specification for an embedded `{input:...}` form widget inside an
/// interactive Markdown document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputFieldSpec {
    /// Bash variable name assigned the field value on form submission (`id=...`).
    pub id: String,
    /// Pre-populated default text (`default="..."`, default `""`).
    pub default_value: String,
    /// Optional fixed column width (`width=XX`); `None` fills between margins.
    pub width: Option<u16>,
    /// Multi-line text area (`multiline=true`) vs single-line (`false`, default).
    pub multiline: bool,
    /// Show scrollbar when `multiline` is true (`scrollbar=true` by default;
    /// ignored when `multiline` is false).
    pub scrollbar: bool,
    /// Visible row height when `multiline` is true (`height=N`, default `5`).
    pub height: u16,
    /// Mask typed characters with `*` (`masked=true`, default `false`).
    pub masked: bool,
}

impl Default for InputFieldSpec {
    fn default() -> Self {
        Self {
            id: String::new(),
            default_value: String::new(),
            width: None,
            multiline: false,
            scrollbar: true,
            height: 5,
            masked: false,
        }
    }
}

/// Button role for an interactive Markdown `{button:...}` control.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonType {
    /// Submits/continues (`type="submit"`, default label `"Submit"`).
    #[default]
    Submit,
    /// Pauses/continues (`type="ok"`, default label `"OK"`).
    Ok,
    /// Runs an action in-place without closing or advancing (`type="action"` / `"button"`, default label `"Run"`).
    Action,
    /// Navigates to the previous page (`type="back"`, default label `"Back"`).
    Back,
    /// Navigates to the next page (`type="forward"` / `"next"`, default label `"Next"`).
    Forward,
    /// Copies `data="..."` to the system clipboard (`type="clipboard-copy"`, default label `"Copy"`).
    ClipboardCopy,
    /// Exits/cancels the interactive document (`type="cancel"`, default label `"Cancel"`).
    Cancel,
}

/// Specification for an interactive `{button:...}` control in Markdown.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ButtonSpec {
    /// Button role (`submit`, `ok`, `action`, `back`, `forward`, `clipboard-copy`, `cancel`).
    pub button_type: ButtonType,
    /// Optional reserved code block ID (`action="exampleCodeBlock"`).
    pub action: Option<String>,
    /// Optional raw argument string (`args="--flag 'my value'"`) passed as `$1`, `$2`, ...
    pub args: Option<String>,
    /// Optional generic data payload (`data="..."`, e.g. text for `type="clipboard-copy"`).
    pub data: Option<String>,
    /// Optional target page ID (`page="page1"`) to navigate to.
    pub page: Option<String>,
    /// Optional custom label override (`text="..."` / `label="..."`).
    pub label: Option<String>,
}

impl ButtonSpec {
    /// Returns the visible label text for this button.
    pub fn display_label(&self) -> &str {
        if let Some(ref custom) = self.label {
            if !custom.is_empty() {
                return custom.as_str();
            }
        }
        match self.button_type {
            ButtonType::Submit => "Submit",
            ButtonType::Ok => "OK",
            ButtonType::Action => "Run",
            ButtonType::Back => "Back",
            ButtonType::Forward => "Next",
            ButtonType::ClipboardCopy => "Copy",
            ButtonType::Cancel => "Cancel",
        }
    }
}

/// A named executable code block held in reserve (`bashmenu-bash:id="..."`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptBlock {
    /// Language identifier after `bashmenu-` (lowercase, e.g. `"bash"`).
    pub language: String,
    /// Block identifier referenced by `{button: action="..."}`.
    pub id: String,
    /// Raw script source code inside the fence.
    pub code: String,
}

/// Layout orientation for a `{radio:...}` option group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RadioLayout {
    /// Stacked vertically, one option per row (default).
    #[default]
    Vertical,
    /// Rendered inline horizontally on a single row.
    Horizontal,
}

/// Specification for an embedded `{radio:...}` single-choice widget.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RadioSpec {
    /// Bash variable identifier exported on submit and via `{id:<name>}`.
    pub id: String,
    /// Ordered selectable option labels/values.
    pub options: Vec<String>,
    /// Index of the initially selected option (`0..options.len()`).
    pub default_index: usize,
    /// Visual layout (`Vertical` or `Horizontal`).
    pub layout: RadioLayout,
}

impl RadioSpec {
    /// Returns the option text for `idx` (or `""` if out of bounds).
    pub fn value_at(&self, idx: usize) -> &str {
        self.options.get(idx).map(|s| s.as_str()).unwrap_or("")
    }
}

/// Specification for an embedded `{checkbox:...}` boolean toggle widget.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CheckboxSpec {
    /// Bash variable identifier exported as `"true"` or `"false"`.
    pub id: String,
    /// Visible label displayed beside `[x]` / `[ ]`.
    pub label: String,
    /// Initial checked state (default `false`).
    pub default_checked: bool,
}

/// Optional metadata for a page in an interactive Markdown/HTML document
/// (`{page:...}` or `<section id="..." title="..." dir="...">`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PageMeta {
    /// Optional page identifier (`{page: id="step2"}` or `<section id="step2">`).
    pub id: Option<String>,
    /// Optional per-page modal title override (`{page: title="Summary"}`).
    pub title: Option<String>,
    /// Optional reading direction (`dir="ltr"` / `dir="rtl"`).
    pub dir: Option<crate::html::TextDir>,
}

/// Column width specification for a `<col width="...">` inside a `<row>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColumnWidth {
    /// Shares remaining horizontal space equally among `Auto` sibling columns.
    #[default]
    Auto,
    /// Proportional share (`1..=100`) of available row width (excluding gaps).
    Percent(u8),
    /// Fixed terminal column count.
    Fixed(u16),
}

/// A single column inside a responsive `<row>` layout container.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ColumnBlock {
    /// Requested column width (`auto`, `50%`, or fixed columns).
    pub width: ColumnWidth,
    /// Optional horizontal alignment for direct children inside this column.
    pub align: Option<crate::html::Align>,
    /// Optional vertical alignment for this column within its `<row>`.
    pub valign: Option<crate::html::VAlign>,
    /// Child blocks rendered inside this column.
    pub children: Vec<MarkdownFormBlock>,
}

/// A rendered element inside an interactive Markdown/HTML form document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkdownFormBlock {
    /// Standard static Markdown text (may contain live `{id:<name>}` placeholders).
    Text(String),
    /// Explicitly aligned or directional text block (`<p align="...">`, `<center>`, `<div dir="rtl">`).
    AlignedText {
        /// Markdown/text body (may contain live `{id:<name>}` placeholders).
        text: String,
        /// Requested horizontal alignment.
        align: crate::html::Align,
        /// Optional reading direction override (`ltr` / `rtl`).
        dir: Option<crate::html::TextDir>,
    },
    /// Multi-line aligned/directional container (`<div align="...">...</div>`, `<center>...</center>`, `<p align="...">...</p>`).
    AlignedGroup {
        /// Optional horizontal alignment inherited by child blocks (`None` preserves outer alignment).
        align: Option<crate::html::Align>,
        /// Optional reading direction override (`ltr` / `rtl`).
        dir: Option<crate::html::TextDir>,
        /// Nested child blocks rendered with this alignment.
        children: Vec<MarkdownFormBlock>,
    },
    /// Embedded interactive `{input:...}` widget with optional same-line label prefix.
    Input {
        /// Preceding text on the same line for single-line inline inputs
        /// (e.g. `"What is your name: "`). `None` for standalone or multi-line inputs.
        prefix: Option<String>,
        /// Parsed input widget specification.
        spec: InputFieldSpec,
    },
    /// Embedded `{radio:...}` single-choice option group.
    Radio(RadioSpec),
    /// Embedded `{checkbox:...}` boolean toggle widget.
    Checkbox(CheckboxSpec),
    /// One or more `{button:...}` controls rendered side-by-side on a single row.
    Buttons(Vec<ButtonSpec>),
    /// Non-visual `{run:<block_id>}` directive executed once before the page loads.
    Run {
        /// Reserved `bashmenu-bash:id="..."` block identifier.
        id: String,
        /// Optional raw argument string (`args="..."`) passed as `$1`, `$2`, ...
        args: Option<String>,
    },
    /// Bordered group box (`<fieldset><legend>...</legend>...</fieldset>`).
    Fieldset {
        /// Optional `<legend>` title rendered on the top border.
        legend: Option<String>,
        /// Alignment for the legend and default inner text.
        align: crate::html::Align,
        /// Optional reading direction override (`ltr` / `rtl`).
        dir: Option<crate::html::TextDir>,
        /// Nested child blocks rendered inside the box.
        children: Vec<MarkdownFormBlock>,
    },
    /// Responsive multi-column grid (`<row gap="2" stack-below="70"><col>...</col></row>`).
    Row {
        /// Column gap in terminal cells (default `2`).
        gap: u16,
        /// Terminal width threshold below which columns stack vertically (default `60`).
        stack_below: u16,
        /// Optional default horizontal alignment for columns in this row.
        align: Option<crate::html::Align>,
        /// Optional default vertical alignment for columns in this row.
        valign: Option<crate::html::VAlign>,
        /// Optional reading direction override (`ltr` / `rtl`, mirrors column order).
        dir: Option<crate::html::TextDir>,
        /// Ordered columns.
        cols: Vec<ColumnBlock>,
    },
}

/// A parsed multi-page interactive Markdown document with reserved named
/// `bashmenu-<lang>:id="..."` script blocks and `{page}`/`{clear}`-delimited pages.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InteractiveMarkdownDoc {
    /// Named code blocks held in reserve (never rendered into visible Markdown).
    pub reserved_scripts: std::collections::HashMap<String, ScriptBlock>,
    /// Ordered pages separated by `{page}` / `{clear}` (always at least 1 page if non-empty).
    pub pages: Vec<Vec<MarkdownFormBlock>>,
    /// Per-page metadata (`id`, `title`) parallel to [`Self::pages`].
    pub page_meta: Vec<PageMeta>,
    /// Read-only default parameters declared on `<body data-*="...">` wrapper tags.
    pub body_vars: std::collections::BTreeMap<String, String>,
}

/// A segment of an interactive Markdown document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkdownSegment {
    /// Standard static Markdown text rendered after script execution.
    Markdown(String),
    /// An executable fenced code block (`bashmenu-<lang>`, e.g. `bashmenu-bash`).
    Script {
        /// Language identifier after `bashmenu-` (lowercase, e.g. `"bash"`).
        language: String,
        /// Raw script source code inside the fence.
        code: String,
    },
}

/// Request sent from an executing `bashmenu-<lang>` script to the BashMenu TUI.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum UiRpcRequest {
    /// Opens an interactive single-line text input modal (`{param:...}`).
    Param {
        /// Optional modal title (empty string omits the title badge).
        #[serde(default)]
        title: String,
        /// Prompt message displayed above the input box.
        #[serde(default)]
        text: String,
        /// Initial default value pre-populated in the input box.
        #[serde(default)]
        default_value: String,
        /// Whether input characters are masked (password mode).
        #[serde(default)]
        masked: bool,
    },
    /// Opens a centered popup message modal with OK and `[X]` (`{message:...}`).
    Message {
        /// Optional modal title (empty string omits the title badge).
        #[serde(default)]
        title: String,
        /// Message body text.
        #[serde(default)]
        text: String,
    },
    /// Displays a non-blocking toast notification (`{toast:...}`).
    Toast {
        /// Toast body message.
        #[serde(default)]
        text: String,
        /// Optional duration in seconds.
        #[serde(default)]
        duration_secs: Option<f64>,
    },
    /// Expands static BashMenu placeholders using the host's `MacroContext`.
    Placeholder {
        /// Raw template string containing `{user}`, `{home}`, etc.
        text: String,
    },
    /// Writes a variable value back to the interactive Markdown document's
    /// `{id:<name>}` map (`{id:var="value"}` / `bm_set`).
    SetVar {
        /// Target variable identifier (`^[a-zA-Z_][a-zA-Z0-9_]*$`).
        #[serde(default)]
        id: String,
        /// Value to store for `{id:<name>}` and subsequent script runs.
        #[serde(default)]
        value: String,
    },
    /// Copies text to the system clipboard and displays a confirmation toast
    /// (`{clipboard:"..."}` / `bm_clipboard`).
    ClipboardCopy {
        /// Text payload to copy to the system clipboard.
        #[serde(default)]
        text: String,
    },
    /// Navigates the active `[IMH]` modal to a named `<section id="...">` /
    /// `{page: id="..."}` page (`--ui-rpc-goto <page_id>`).
    GotoPage {
        /// Target page identifier (or 1-based page index).
        #[serde(default)]
        page: String,
    },
    /// Updates a named dynamic output region (`{id:<target>}`) with new
    /// Markdown/HTML content live in the TUI (`--ui-rpc-set-content <id> <content>`).
    SetContent {
        /// Target region identifier (`^[a-zA-Z_][a-zA-Z0-9_]*$`).
        #[serde(default)]
        id: String,
        /// Replacement Markdown/text content rendered in place of `{id:<id>}`.
        #[serde(default)]
        content: String,
    },
}

/// Response returned from the BashMenu TUI back to the blocked script.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UiRpcResponse {
    /// True if the request succeeded (false on error or cancellation).
    pub ok: bool,
    /// Returned string value (e.g. user input from `Param` or expanded placeholder).
    #[serde(default)]
    pub value: String,
    /// True if the user dismissed the modal via Esc or `[X]` cancellation.
    #[serde(default)]
    pub cancelled: bool,
}

/// Splits a Markdown body into static [`MarkdownSegment::Markdown`] chunks and
/// executable [`MarkdownSegment::Script`] blocks (`bashmenu-<lang>` fences).
///
/// Standard code blocks (e.g. ```` ```bash ````) are kept intact inside
/// [`MarkdownSegment::Markdown`].
pub fn parse_interactive_markdown(body: &str) -> Vec<MarkdownSegment> {
    let mut segments: Vec<MarkdownSegment> = Vec::new();
    let mut md_buf = String::new();
    let mut lines = body.split_inclusive('\n');

    while let Some(line) = lines.next() {
        let trimmed_start = line.trim_start_matches(' ');
        let tick_count = trimmed_start.bytes().take_while(|&b| b == b'`').count();
        if tick_count >= 3 {
            let after_ticks = trimmed_start[tick_count..].trim();
            let info_token = after_ticks.split_whitespace().next().unwrap_or("");
            let info_lower = info_token.to_ascii_lowercase();
            if let Some(lang) = info_lower.strip_prefix("bashmenu-") {
                if !lang.is_empty() {
                    if !md_buf.is_empty() {
                        segments.push(MarkdownSegment::Markdown(std::mem::take(&mut md_buf)));
                    }
                    let mut code_buf = String::new();
                    for inner_line in lines.by_ref() {
                        let inner_trim = inner_line.trim();
                        if inner_trim.len() >= tick_count && inner_trim.bytes().all(|b| b == b'`') {
                            break;
                        }
                        code_buf.push_str(inner_line);
                    }
                    segments.push(MarkdownSegment::Script {
                        language: lang.to_string(),
                        code: code_buf,
                    });
                    continue;
                }
            }
        }
        md_buf.push_str(line);
    }

    if !md_buf.is_empty() {
        segments.push(MarkdownSegment::Markdown(md_buf));
    }

    segments
}

/// Returns true if `name` is a valid POSIX/Bash variable identifier
/// (`^[a-zA-Z_][a-zA-Z0-9_]*$`).
pub fn is_valid_bash_identifier(name: &str) -> bool {
    let mut bytes = name.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == b'_') {
        return false;
    }
    bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Parses a single quoted (`"`, `'`, `` ` ``) value from the start of `s`.
fn parse_input_quoted_value(s: &str) -> Option<(String, &str)> {
    let mut chars = s.char_indices();
    let (_, delim) = chars.next()?;
    if !matches!(delim, '"' | '\'' | '`') {
        return None;
    }
    let mut out = String::new();
    while let Some((off, ch)) = chars.next() {
        if ch == '\\' {
            if let Some((_, next_ch)) = chars.next() {
                match next_ch {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    '\\' => out.push('\\'),
                    c if c == delim => out.push(c),
                    other => {
                        out.push('\\');
                        out.push(other);
                    }
                }
            } else {
                out.push('\\');
            }
            continue;
        }
        if ch == delim {
            return Some((out, &s[off + ch.len_utf8()..]));
        }
        out.push(ch);
    }
    None
}

/// Parses colon-separated `key = value` pairs inside `{input:...}`.
fn parse_input_macro_fields(inner: &str) -> InputFieldSpec {
    let mut spec = InputFieldSpec::default();
    let mut rest = inner.trim();

    while !rest.is_empty() {
        rest = rest.trim_start();
        if let Some(stripped) = rest.strip_prefix(':') {
            rest = stripped.trim_start();
            continue;
        }
        if rest.is_empty() {
            break;
        }

        let mut matched_key: Option<(&str, &str)> = None;
        for key in [
            "default",
            "id",
            "width",
            "multiline",
            "scrollbar",
            "height",
            "masked",
        ] {
            if let Some(after) = rest.strip_prefix(key) {
                let after_ws = after.trim_start();
                if after_ws.is_empty() || after_ws.starts_with('=') || after_ws.starts_with(':') {
                    matched_key = Some((key, after_ws));
                    break;
                }
            }
        }

        let Some((key, after_key)) = matched_key else {
            // Skip unknown token up to next `:`
            if let Some(colon) = rest.find(':') {
                rest = &rest[colon + 1..];
            } else {
                break;
            }
            continue;
        };

        if let Some(after_eq) = after_key.strip_prefix('=') {
            let val_start = after_eq.trim_start();
            let (val, next_rest) = if let Some((qval, rem)) = parse_input_quoted_value(val_start) {
                (qval, rem)
            } else {
                let mut depth = 0usize;
                let mut end_off = val_start.len();
                for (off, ch) in val_start.char_indices() {
                    match ch {
                        '{' => depth += 1,
                        '}' => depth = depth.saturating_sub(1),
                        ':' if depth == 0 => {
                            end_off = off;
                            break;
                        }
                        _ => {}
                    }
                }
                (
                    val_start[..end_off].trim().replace("\\n", "\n"),
                    &val_start[end_off..],
                )
            };

            match key {
                "default" => spec.default_value = val,
                "id" => spec.id = val.trim().to_string(),
                "width" => {
                    if let Ok(w) = val.trim().parse::<u16>() {
                        if w > 0 {
                            spec.width = Some(w);
                        }
                    }
                }
                "multiline" => {
                    spec.multiline = val.eq_ignore_ascii_case("true") || val == "1";
                }
                "scrollbar" => {
                    spec.scrollbar = !val.eq_ignore_ascii_case("false") && val != "0";
                }
                "height" => {
                    if let Ok(h) = val.trim().parse::<u16>() {
                        if h > 0 {
                            spec.height = h.clamp(1, 50);
                        }
                    }
                }
                "masked" => {
                    spec.masked = val.eq_ignore_ascii_case("true") || val == "1";
                }
                _ => {}
            }

            rest = next_rest.trim_start();
            if let Some(stripped) = rest.strip_prefix(':') {
                rest = stripped;
            }
        } else {
            match key {
                "multiline" => spec.multiline = true,
                "scrollbar" => spec.scrollbar = true,
                "masked" => spec.masked = true,
                _ => {}
            }
            rest = after_key.trim_start();
            if let Some(stripped) = rest.strip_prefix(':') {
                rest = stripped;
            }
        }
    }

    spec
}

/// Finds the byte bounds and parsed [`InputFieldSpec`] of the first `{input:...}`
/// (or `{input}`) macro in `text`, skipping double-brace escaped `{{input...}}`.
pub fn find_input_macro_span(text: &str) -> Option<(usize, usize, InputFieldSpec)> {
    const PREFIX: &str = "{input";
    let bytes = text.as_bytes();
    let mut search_from = 0usize;

    while let Some(rel) = text[search_from..].find(PREFIX) {
        let start = search_from + rel;
        if start > 0 && bytes[start - 1] == b'{' {
            search_from = start + PREFIX.len();
            continue;
        }
        let after = &text[start + PREFIX.len()..];
        if let Some(first_ch) = after.chars().next() {
            if first_ch == '}' || first_ch == ':' {
                if let Some(end) = scan_balanced_macro_end(text, start) {
                    let inner = if first_ch == ':' {
                        &text[start + PREFIX.len() + 1..end - 1]
                    } else {
                        ""
                    };
                    return Some((start, end, parse_input_macro_fields(inner)));
                }
            }
        }
        search_from = start + PREFIX.len();
    }

    None
}

/// Parses a Markdown document body (ignoring `bashmenu-<lang>` script blocks)
/// into ordered [`MarkdownFormBlock`]s of static text and `{input:...}` widgets.
///
/// Single-line `{input:...}` widgets following text on the same line preserve
/// that text as `prefix` so label and input render inline. `{input:...}` inside
/// standard non-`bashmenu-*` code fences stays literal Markdown text.
pub fn parse_markdown_form_blocks(body: &str) -> Vec<MarkdownFormBlock> {
    let mut blocks: Vec<MarkdownFormBlock> = Vec::new();
    for seg in parse_interactive_markdown(body) {
        if let MarkdownSegment::Markdown(md_chunk) = seg {
            let mut text_buf = String::new();
            let mut in_code_fence: Option<usize> = None;

            for raw_line in md_chunk.split_inclusive('\n') {
                let line = raw_line.trim_end_matches(['\r', '\n']);
                let trimmed_start = line.trim_start_matches(' ');
                let tick_count = trimmed_start.bytes().take_while(|&b| b == b'`').count();

                if let Some(open_ticks) = in_code_fence {
                    text_buf.push_str(raw_line);
                    let trimmed = line.trim();
                    if trimmed.len() >= open_ticks && trimmed.bytes().all(|b| b == b'`') {
                        in_code_fence = None;
                    }
                    continue;
                } else if tick_count >= 3 {
                    in_code_fence = Some(tick_count);
                    text_buf.push_str(raw_line);
                    continue;
                }

                if let Some((start, end, spec)) = find_input_macro_span(line) {
                    if !text_buf.is_empty() {
                        let flushed = text_buf.trim_matches(['\r', '\n']);
                        if !flushed.trim().is_empty() {
                            blocks.push(MarkdownFormBlock::Text(flushed.to_string()));
                        }
                        text_buf.clear();
                    }

                    let before = &line[..start];
                    let after = &line[end..];
                    if !spec.multiline && !before.trim().is_empty() {
                        blocks.push(MarkdownFormBlock::Input {
                            prefix: Some(before.to_string()),
                            spec,
                        });
                    } else {
                        if !before.trim().is_empty() {
                            blocks.push(MarkdownFormBlock::Text(before.trim_end().to_string()));
                        }
                        blocks.push(MarkdownFormBlock::Input { prefix: None, spec });
                    }
                    if !after.trim().is_empty() {
                        text_buf.push_str(after.trim_start());
                        text_buf.push('\n');
                    }
                } else {
                    text_buf.push_str(raw_line);
                }
            }

            if !text_buf.is_empty() {
                let flushed = text_buf.trim_matches(['\r', '\n']);
                if !flushed.trim().is_empty() {
                    blocks.push(MarkdownFormBlock::Text(flushed.to_string()));
                }
            }
        }
    }
    blocks
}

/// Replaces `{id:<name>}` placeholders (and any `{concat:...}` string macros)
/// in `text` using `vars` (resolving unknown IDs to `""`), while skipping
/// double-brace escaped `{{id:...}}` / `{{concat:...}}` and lines inside fenced
/// code blocks.
pub fn substitute_id_placeholders(
    text: &str,
    vars: &std::collections::HashMap<String, String>,
) -> String {
    if !text.contains("{id:") && !text.contains("{concat:") {
        return text.to_string();
    }

    let mut out = String::with_capacity(text.len());
    let mut in_code_fence: Option<usize> = None;

    for raw_line in text.split_inclusive('\n') {
        let line = raw_line.trim_end_matches(['\r', '\n']);
        let trimmed_start = line.trim_start_matches(' ');
        let tick_count = trimmed_start.bytes().take_while(|&b| b == b'`').count();

        if let Some(open_ticks) = in_code_fence {
            out.push_str(raw_line);
            let trimmed = line.trim();
            if trimmed.len() >= open_ticks && trimmed.bytes().all(|b| b == b'`') {
                in_code_fence = None;
            }
            continue;
        } else if tick_count >= 3 {
            in_code_fence = Some(tick_count);
            out.push_str(raw_line);
            continue;
        }

        let work_owned;
        let work_line: &str = if raw_line.contains("{concat:") {
            work_owned = expand_concat_macros(raw_line);
            work_owned.as_str()
        } else {
            raw_line
        };

        let mut cursor = 0usize;
        let bytes = work_line.as_bytes();
        while let Some(rel) = work_line[cursor..].find("{id:") {
            let start = cursor + rel;
            if start > 0 && bytes[start - 1] == b'{' {
                out.push_str(&work_line[cursor..start + 4]);
                cursor = start + 4;
                continue;
            }
            if let Some(end_rel) = work_line[start + 4..].find('}') {
                let end = start + 4 + end_rel + 1;
                let var_name = work_line[start + 4..start + 4 + end_rel].trim();
                out.push_str(&work_line[cursor..start]);
                if let Some(val) = vars.get(var_name) {
                    out.push_str(val);
                }
                cursor = end;
            } else {
                break;
            }
        }
        out.push_str(&work_line[cursor..]);
    }

    out
}

/// Splits a shell-style argument string (`--flag "hello world" 'a b'`) into
/// individual argument tokens without invoking a shell.
pub fn split_shell_args(raw: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut in_token = false;
    let mut quote: Option<char> = None;
    let mut chars = raw.chars().peekable();

    while let Some(ch) = chars.next() {
        match quote {
            Some('\'') => {
                if ch == '\'' {
                    quote = None;
                } else {
                    cur.push(ch);
                }
            }
            Some('"') => {
                if ch == '\\' {
                    if let Some(&next) = chars.peek() {
                        if matches!(next, '"' | '\\' | '$' | '`') {
                            cur.push(next);
                            chars.next();
                        } else {
                            cur.push('\\');
                        }
                    } else {
                        cur.push('\\');
                    }
                } else if ch == '"' {
                    quote = None;
                } else {
                    cur.push(ch);
                }
            }
            Some(_) => unreachable!(),
            None => match ch {
                c if c.is_whitespace() => {
                    if in_token {
                        args.push(std::mem::take(&mut cur));
                        in_token = false;
                    }
                }
                '\'' | '"' => {
                    quote = Some(ch);
                    in_token = true;
                }
                '\\' => {
                    in_token = true;
                    if let Some(next) = chars.next() {
                        cur.push(next);
                    }
                }
                _ => {
                    in_token = true;
                    cur.push(ch);
                }
            },
        }
    }

    if in_token {
        args.push(cur);
    }
    args
}

/// Normalizes an `[IMH]` `{var:<name>}` parameter key to canonical lowercase
/// underscore form (`proc-limit` and `PROC_LIMIT` both become `proc_limit`).
pub fn normalize_var_key(name: &str) -> String {
    name.trim().to_ascii_lowercase().replace('-', "_")
}

/// Detects a CommonMark §4.5 fenced code block opening line (3+ backticks with
/// no backtick in the info string, or 3+ tildes), returning `(fence_byte, count)`.
fn detect_fence_open(line: &str) -> Option<(u8, usize)> {
    let trimmed = line.trim_start_matches(' ');
    let first = *trimmed.as_bytes().first()?;
    if first != b'`' && first != b'~' {
        return None;
    }
    let count = trimmed.bytes().take_while(|&b| b == first).count();
    if count < 3 {
        return None;
    }
    let info = &trimmed[count..];
    if first == b'`' && info.contains('`') {
        return None;
    }
    Some((first, count))
}

/// Returns true if `line` closes an open CommonMark §4.5 code fence `(fence_byte, open_count)`.
fn is_fence_close(line: &str, fence_byte: u8, open_count: usize) -> bool {
    let trimmed = line.trim();
    trimmed.len() >= open_count && trimmed.bytes().all(|b| b == fence_byte)
}

/// Looks up a normalized `{var:<name>}` key in `doc_vars`, falling back to
/// normalizing map keys on the fly if a caller built an unnormalized `BTreeMap`.
fn lookup_doc_var<'a>(
    doc_vars: &'a std::collections::BTreeMap<String, String>,
    raw_name: &str,
) -> Option<&'a str> {
    let norm = normalize_var_key(raw_name);
    if norm.is_empty() {
        return None;
    }
    if let Some(val) = doc_vars.get(&norm) {
        return Some(val.as_str());
    }
    doc_vars
        .iter()
        .find(|(k, _)| normalize_var_key(k) == norm)
        .map(|(_, v)| v.as_str())
}

/// Replaces `{var:<name>}` read-only parameter placeholders in `text` using
/// `doc_vars` (case- and hyphen/underscore-insensitive lookup, resolving unknown
/// keys to `""`), while skipping double-brace escaped `{{var:...}}`, CommonMark
/// fenced code blocks (` ``` ` / `~~~`), and `<script>...</script>` blocks.
pub fn substitute_var_placeholders(
    text: &str,
    doc_vars: &std::collections::BTreeMap<String, String>,
) -> String {
    if !text.contains("{var:") {
        return text.to_string();
    }

    let mut out = String::with_capacity(text.len());
    let mut in_code_fence: Option<(u8, usize)> = None;
    let mut in_script = false;

    for raw_line in text.split_inclusive('\n') {
        let line = raw_line.trim_end_matches(['\r', '\n']);

        if let Some((fch, open_count)) = in_code_fence {
            out.push_str(raw_line);
            if is_fence_close(line, fch, open_count) {
                in_code_fence = None;
            }
            continue;
        }
        if let Some(fence) = detect_fence_open(line) {
            in_code_fence = Some(fence);
            out.push_str(raw_line);
            continue;
        }
        if in_script {
            out.push_str(raw_line);
            if find_ascii_case_insensitive(line, "</script>").is_some() {
                in_script = false;
            }
            continue;
        }
        if let Some((_, _, _, closed_same_line)) = parse_html_script_open(line) {
            out.push_str(raw_line);
            if !closed_same_line {
                in_script = true;
            }
            continue;
        }

        let mut cursor = 0usize;
        let bytes = raw_line.as_bytes();
        while let Some(rel) = raw_line[cursor..].find("{var:") {
            let start = cursor + rel;
            if start > 0 && bytes[start - 1] == b'{' {
                out.push_str(&raw_line[cursor..start + 5]);
                cursor = start + 5;
                continue;
            }
            if let Some(end_rel) = raw_line[start + 5..].find('}') {
                let end = start + 5 + end_rel + 1;
                let var_name = &raw_line[start + 5..start + 5 + end_rel];
                out.push_str(&raw_line[cursor..start]);
                if let Some(val) = lookup_doc_var(doc_vars, var_name) {
                    out.push_str(val);
                }
                cursor = end;
            } else {
                break;
            }
        }
        out.push_str(&raw_line[cursor..]);
    }

    out
}

/// Single-pass expansion of `{var:<name>}`, `{id:<name>}`, and `{concat:...}`
/// placeholders without re-scanning substituted values (preventing a `{var:...}`
/// value containing `{id:...}` or `{var:...}` from being re-expanded).
///
/// Respects double-brace escapes (`{{var:...}}`, `{{id:...}}`), CommonMark fenced
/// code blocks, and `<script>...</script>` blocks.
pub fn substitute_var_and_id_placeholders(
    text: &str,
    doc_vars: &std::collections::BTreeMap<String, String>,
    id_vars: &std::collections::HashMap<String, String>,
) -> String {
    if !text.contains("{var:") && !text.contains("{id:") && !text.contains("{concat:") {
        return text.to_string();
    }

    let mut out = String::with_capacity(text.len());
    let mut in_code_fence: Option<(u8, usize)> = None;
    let mut in_script = false;

    for raw_line in text.split_inclusive('\n') {
        let line = raw_line.trim_end_matches(['\r', '\n']);

        if let Some((fch, open_count)) = in_code_fence {
            out.push_str(raw_line);
            if is_fence_close(line, fch, open_count) {
                in_code_fence = None;
            }
            continue;
        }
        if let Some(fence) = detect_fence_open(line) {
            in_code_fence = Some(fence);
            out.push_str(raw_line);
            continue;
        }
        if in_script {
            out.push_str(raw_line);
            if find_ascii_case_insensitive(line, "</script>").is_some() {
                in_script = false;
            }
            continue;
        }
        if let Some((_, _, _, closed_same_line)) = parse_html_script_open(line) {
            out.push_str(raw_line);
            if !closed_same_line {
                in_script = true;
            }
            continue;
        }

        let work_owned;
        let work_line: &str = if raw_line.contains("{concat:") {
            work_owned = expand_concat_macros(raw_line);
            work_owned.as_str()
        } else {
            raw_line
        };

        let mut cursor = 0usize;
        let bytes = work_line.as_bytes();
        while cursor < work_line.len() {
            let next_var = work_line[cursor..]
                .find("{var:")
                .map(|r| (cursor + r, true));
            let next_id = work_line[cursor..]
                .find("{id:")
                .map(|r| (cursor + r, false));
            let chosen = match (next_var, next_id) {
                (Some(a), Some(b)) => Some(if a.0 <= b.0 { a } else { b }),
                (Some(a), None) => Some(a),
                (None, Some(b)) => Some(b),
                (None, None) => None,
            };
            let Some((start, is_var)) = chosen else {
                break;
            };
            let prefix_len = if is_var { 5 } else { 4 };
            if start > 0 && bytes[start - 1] == b'{' {
                out.push_str(&work_line[cursor..start + prefix_len]);
                cursor = start + prefix_len;
                continue;
            }
            if let Some(end_rel) = work_line[start + prefix_len..].find('}') {
                let end = start + prefix_len + end_rel + 1;
                let key = &work_line[start + prefix_len..start + prefix_len + end_rel];
                out.push_str(&work_line[cursor..start]);
                if is_var {
                    if let Some(val) = lookup_doc_var(doc_vars, key) {
                        out.push_str(val);
                    }
                } else if let Some(val) = id_vars.get(key.trim()) {
                    out.push_str(val);
                }
                cursor = end;
            } else {
                break;
            }
        }
        out.push_str(&work_line[cursor..]);
    }

    out
}

/// Resolves effective read-only `[IMH]` document parameters by merging
/// frontmatter `vars:` < `<body data-*>` < caller overrides (menu `vars:` / CLI `--var`),
/// normalizing all keys via [`normalize_var_key`].
pub fn resolve_imh_vars(
    frontmatter_vars: &std::collections::BTreeMap<String, String>,
    body_vars: &std::collections::BTreeMap<String, String>,
    caller_vars: &std::collections::BTreeMap<String, String>,
) -> std::collections::BTreeMap<String, String> {
    let mut merged = std::collections::BTreeMap::new();
    for layer in [frontmatter_vars, body_vars, caller_vars] {
        for (k, v) in layer {
            let norm = normalize_var_key(k);
            if !norm.is_empty() {
                merged.insert(norm, v.clone());
            }
        }
    }
    merged
}

/// Converts a `[IMH]` `{var:<name>}` key (e.g. `proc_limit` or `proc-limit`)
/// into its safe POSIX environment variable name (`BASHMENU_VAR_PROC_LIMIT`).
pub fn var_name_to_env_key(name: &str) -> Option<String> {
    let suffix: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    if suffix.is_empty() || !suffix.chars().any(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    Some(format!("BASHMENU_VAR_{suffix}"))
}

/// Parses a standalone `<body ...>` opening line and extracts `data-*` attributes
/// (skipping `data-*-valid` validation hints) as canonical normalized key-value pairs.
fn parse_html_body_open(line: &str) -> Option<std::collections::BTreeMap<String, String>> {
    let trimmed = line.trim();
    if !trimmed.to_ascii_lowercase().starts_with("<body") || !trimmed.ends_with('>') {
        return None;
    }
    let tokens = crate::html::tokenize_html(trimmed);
    if tokens.len() != 1 {
        return None;
    }
    let crate::html::HtmlToken::StartTag { name, attrs, .. } = &tokens[0] else {
        return None;
    };
    if name != "body" {
        return None;
    }
    let mut vars = std::collections::BTreeMap::new();
    for (k, v) in attrs {
        let lower = k.trim().to_ascii_lowercase();
        if let Some(var_name) = lower.strip_prefix("data-") {
            if !var_name.is_empty() && !var_name.ends_with("-valid") {
                let norm = normalize_var_key(var_name);
                if !norm.is_empty() {
                    vars.insert(norm, v.clone());
                }
            }
        }
    }
    Some(vars)
}

/// Scans an `[IMH]` document body (skipping CommonMark fenced code blocks and
/// `<script>` blocks) for `<body data-*="...">` wrapper tags and extracts their
/// declared default parameters.
pub fn extract_imh_body_vars(body: &str) -> std::collections::BTreeMap<String, String> {
    let mut vars = std::collections::BTreeMap::new();
    let mut in_fence: Option<(u8, usize)> = None;
    let mut in_script = false;

    for raw_line in body.split_inclusive('\n') {
        let line = raw_line.trim_end_matches(['\r', '\n']);

        if let Some((fch, open_count)) = in_fence {
            if is_fence_close(line, fch, open_count) {
                in_fence = None;
            }
            continue;
        }
        if let Some(fence) = detect_fence_open(line) {
            in_fence = Some(fence);
            continue;
        }
        if in_script {
            if find_ascii_case_insensitive(line, "</script>").is_some() {
                in_script = false;
            }
            continue;
        }
        if let Some((_, _, _, closed_same_line)) = parse_html_script_open(line) {
            if !closed_same_line {
                in_script = true;
            }
            continue;
        }
        if let Some(body_attrs) = parse_html_body_open(line) {
            vars.extend(body_attrs);
        }
    }

    vars
}

/// Strips standalone `<body ...>` and `</body>` wrapper lines from a static
/// Markdown/HTML document body (skipping CommonMark code fences and `<script>`
/// blocks) so wrapper tags do not leak into rendered text.
pub fn strip_imh_body_wrapper_tags(body: &str) -> String {
    if !body.contains("<body")
        && !body.contains("<BODY")
        && !body.contains("</body")
        && !body.contains("</BODY")
    {
        return body.to_string();
    }
    let mut out = String::with_capacity(body.len());
    let mut in_fence: Option<(u8, usize)> = None;
    let mut in_script = false;

    for raw_line in body.split_inclusive('\n') {
        let line = raw_line.trim_end_matches(['\r', '\n']);

        if let Some((fch, open_count)) = in_fence {
            out.push_str(raw_line);
            if is_fence_close(line, fch, open_count) {
                in_fence = None;
            }
            continue;
        }
        if let Some(fence) = detect_fence_open(line) {
            in_fence = Some(fence);
            out.push_str(raw_line);
            continue;
        }
        if in_script {
            out.push_str(raw_line);
            if find_ascii_case_insensitive(line, "</script>").is_some() {
                in_script = false;
            }
            continue;
        }
        if let Some((_, _, _, closed_same_line)) = parse_html_script_open(line) {
            out.push_str(raw_line);
            if !closed_same_line {
                in_script = true;
            }
            continue;
        }
        if parse_html_body_open(line).is_some() || line.trim().eq_ignore_ascii_case("</body>") {
            continue;
        }
        out.push_str(raw_line);
    }

    out
}

/// Tokenizes an optional `args="..."` string via [`split_shell_args`] and expands
/// `{id:...}` / `{concat:...}` placeholders per token so spaces inside `{id:...}`
/// values stay intact as single positional arguments.
pub fn expand_script_args(
    raw: Option<&str>,
    vars: &std::collections::HashMap<String, String>,
) -> Vec<String> {
    expand_script_args_with_doc_vars(raw, vars, &std::collections::BTreeMap::new())
}

/// Tokenizes an optional `args="..."` string via [`split_shell_args`] and expands
/// `{var:...}`, `{id:...}`, and `{concat:...}` placeholders in a single pass per
/// token so spaces inside variable values stay intact as single positional
/// arguments and `{var:...}` values containing `{id:...}` remain literal.
pub fn expand_script_args_with_doc_vars(
    raw: Option<&str>,
    id_vars: &std::collections::HashMap<String, String>,
    doc_vars: &std::collections::BTreeMap<String, String>,
) -> Vec<String> {
    let Some(s) = raw else {
        return Vec::new();
    };
    split_shell_args(s)
        .into_iter()
        .map(|tok| substitute_var_and_id_placeholders(&tok, doc_vars, id_vars))
        .collect()
}

/// Parses a `{button:...}` macro inner payload into a [`ButtonSpec`].
fn parse_button_macro_fields(inner: &str) -> ButtonSpec {
    let mut spec = ButtonSpec::default();
    let mut rest = inner.trim();

    while !rest.is_empty() {
        rest = rest.trim_start();
        if let Some(stripped) = rest.strip_prefix(':') {
            rest = stripped.trim_start();
            continue;
        }
        if rest.is_empty() {
            break;
        }

        let mut matched_key: Option<(&str, &str)> = None;
        for key in ["type", "action", "args", "data", "page", "text", "label"] {
            if let Some(after) = rest.strip_prefix(key) {
                let after_ws = after.trim_start();
                if after_ws.is_empty() || after_ws.starts_with('=') || after_ws.starts_with(':') {
                    matched_key = Some((key, after_ws));
                    break;
                }
            }
        }

        let Some((key, after_key)) = matched_key else {
            if let Some(colon) = rest.find(':') {
                rest = &rest[colon + 1..];
            } else {
                break;
            }
            continue;
        };

        if let Some(after_eq) = after_key.strip_prefix('=') {
            let val_start = after_eq.trim_start();
            let (val, next_rest) = if let Some((qval, rem)) = parse_input_quoted_value(val_start) {
                (qval, rem)
            } else {
                let mut depth = 0usize;
                let mut end_off = val_start.len();
                for (off, ch) in val_start.char_indices() {
                    match ch {
                        '{' => depth += 1,
                        '}' => depth = depth.saturating_sub(1),
                        ':' if depth == 0 => {
                            end_off = off;
                            break;
                        }
                        _ => {}
                    }
                }
                (
                    val_start[..end_off].trim().to_string(),
                    &val_start[end_off..],
                )
            };

            match key {
                "type" => {
                    let lower = val.trim().to_ascii_lowercase();
                    spec.button_type = match lower.as_str() {
                        "ok" => ButtonType::Ok,
                        "action" | "button" | "run" => ButtonType::Action,
                        "back" => ButtonType::Back,
                        "forward" | "next" => ButtonType::Forward,
                        "clipboard-copy" => ButtonType::ClipboardCopy,
                        "cancel" => ButtonType::Cancel,
                        _ => ButtonType::Submit,
                    };
                }
                "action" => {
                    let trimmed = val.trim();
                    if trimmed.eq_ignore_ascii_case("{back}") {
                        spec.button_type = ButtonType::Back;
                        spec.action = None;
                    } else if trimmed.eq_ignore_ascii_case("{forward}")
                        || trimmed.eq_ignore_ascii_case("{next}")
                    {
                        spec.button_type = ButtonType::Forward;
                        spec.action = None;
                    } else if !trimmed.is_empty() {
                        spec.action = Some(trimmed.to_string());
                    }
                }
                "args" => {
                    let trimmed = val.trim();
                    if !trimmed.is_empty() {
                        spec.args = Some(trimmed.to_string());
                    }
                }
                "data" => {
                    spec.data = Some(val);
                }
                "page" => {
                    let trimmed = val.trim();
                    if !trimmed.is_empty() {
                        spec.page = Some(trimmed.to_string());
                    }
                }
                "text" | "label" => {
                    let trimmed = val.trim();
                    if !trimmed.is_empty() {
                        spec.label = Some(trimmed.to_string());
                    }
                }
                _ => {}
            }

            rest = next_rest.trim_start();
            if let Some(stripped) = rest.strip_prefix(':') {
                rest = stripped;
            }
        } else {
            rest = after_key.trim_start();
            if let Some(stripped) = rest.strip_prefix(':') {
                rest = stripped;
            }
        }
    }

    spec
}

/// Finds the byte bounds and parsed [`ButtonSpec`] of the first `{button:...}`
/// (or `{button}`) macro in `text`, skipping double-brace escaped `{{button...}}`.
pub fn find_button_macro_span(text: &str) -> Option<(usize, usize, ButtonSpec)> {
    const PREFIX: &str = "{button";
    let bytes = text.as_bytes();
    let mut search_from = 0usize;

    while let Some(rel) = text[search_from..].find(PREFIX) {
        let start = search_from + rel;
        if start > 0 && bytes[start - 1] == b'{' {
            search_from = start + PREFIX.len();
            continue;
        }
        let after = &text[start + PREFIX.len()..];
        if let Some(first_ch) = after.chars().next() {
            if first_ch == '}' || first_ch == ':' {
                if let Some(end) = scan_balanced_macro_end(text, start) {
                    let inner = if first_ch == ':' {
                        &text[start + PREFIX.len() + 1..end - 1]
                    } else {
                        ""
                    };
                    return Some((start, end, parse_button_macro_fields(inner)));
                }
            }
        }
        search_from = start + PREFIX.len();
    }

    None
}

/// Parses a `bashmenu-<lang>:id="..."` (or `bashmenu-<lang>:<id>`) fence header.
/// Returns `Some((language, optional_id))` for any `bashmenu-<lang>` fence.
fn parse_bashmenu_fence_header(after_ticks: &str) -> Option<(String, Option<String>)> {
    let trimmed = after_ticks.trim();
    let lower_prefix = trimmed.get(..9)?.to_ascii_lowercase();
    if lower_prefix != "bashmenu-" {
        return None;
    }
    let rest = &trimmed[9..];
    // Language ends at `:`, whitespace, or end of string
    let lang_end = rest
        .find(|c: char| c == ':' || c.is_ascii_whitespace())
        .unwrap_or(rest.len());
    let lang = rest[..lang_end].to_ascii_lowercase();
    if lang.is_empty() {
        return None;
    }
    let after_lang = &rest[lang_end..];
    if let Some(after_colon) = after_lang.strip_prefix(':') {
        let spec_str = after_colon.trim();
        let id = if let Some(after_id) = spec_str.strip_prefix("id") {
            let after_ws = after_id.trim_start();
            if let Some(after_eq) = after_ws.strip_prefix('=') {
                let val_start = after_eq.trim_start();
                if let Some((qval, _)) = parse_input_quoted_value(val_start) {
                    qval.trim().to_string()
                } else {
                    val_start
                        .split_whitespace()
                        .next()
                        .unwrap_or("")
                        .trim_matches(|c| matches!(c, '"' | '\'' | '`'))
                        .to_string()
                }
            } else {
                String::new()
            }
        } else {
            spec_str
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_matches(|c| matches!(c, '"' | '\'' | '`'))
                .to_string()
        };
        let id_opt = if id.is_empty() { None } else { Some(id) };
        return Some((lang, id_opt));
    }
    Some((lang, None))
}

/// Parses a standalone `{page}` or `{page: ...}` line into [`PageMeta`].
///
/// Supports `{page}`, `{page: step2}`, `{page: id="step2"}`, and
/// `{page: id="step2": title="Step 2"}`. Ignores escaped `{{page...}}`.
pub fn parse_page_directive(line: &str) -> Option<PageMeta> {
    let trimmed = line.trim();
    if trimmed.starts_with("{{") || !trimmed.starts_with("{page") || !trimmed.ends_with('}') {
        return None;
    }
    let after = &trimmed[5..trimmed.len() - 1];
    if after.is_empty() {
        return Some(PageMeta::default());
    }
    let inner = after.strip_prefix(':')?;
    let mut meta = PageMeta::default();
    for (seg, quoted) in split_colon_macro_args(inner) {
        if !quoted {
            if let Some((k, v)) = parse_kv_arg(&seg, &["id", "title"]) {
                let v_trim = v.trim().to_string();
                if !v_trim.is_empty() {
                    match k.as_str() {
                        "id" => meta.id = Some(v_trim),
                        "title" => meta.title = Some(v_trim),
                        _ => {}
                    }
                }
                continue;
            }
        }
        if meta.id.is_none() && !seg.trim().is_empty() {
            meta.id = Some(seg.trim().to_string());
        }
    }
    Some(meta)
}

/// Finds the first unescaped `{run:...}` macro span in `s` and returns its
/// `(start, end, block_id, optional_args)`.
///
/// Supports `{run: myBlock}`, `{run: "myBlock"}`, `{run: id="myBlock"}`,
/// `{run: action="myBlock"}`, and optional `: args="--flag val"`. Skips
/// double-brace escaped `{{run:...}}`.
pub fn find_run_macro_span(s: &str) -> Option<(usize, usize, String, Option<String>)> {
    const PREFIX: &str = "{run:";
    let bytes = s.as_bytes();
    let mut search_from = 0usize;

    while let Some(rel) = s[search_from..].find(PREFIX) {
        let start = search_from + rel;
        if start > 0 && bytes[start - 1] == b'{' {
            search_from = start + PREFIX.len();
            continue;
        }
        if let Some(end) = scan_balanced_macro_end(s, start) {
            let inner = s[start + PREFIX.len()..end - 1].trim();
            let mut block_id = String::new();
            let mut args: Option<String> = None;
            for (seg, quoted) in split_colon_macro_args(inner) {
                if !quoted {
                    if let Some((k, v)) = parse_kv_arg(&seg, &["id", "action", "block", "args"]) {
                        let vt = v.trim();
                        if !vt.is_empty() {
                            if k == "args" {
                                args = Some(vt.to_string());
                            } else if block_id.is_empty() {
                                block_id = vt.to_string();
                            }
                        }
                        continue;
                    }
                }
                if block_id.is_empty() && !seg.trim().is_empty() {
                    block_id = seg.trim().to_string();
                }
            }
            if !block_id.is_empty() {
                return Some((start, end, block_id, args));
            }
            search_from = end;
            continue;
        }
        search_from = start + PREFIX.len();
    }
    None
}

/// Parses an interactive Markdown document into reserved named
/// `bashmenu-<lang>:id="..."` code blocks and `{page}`/`{clear}`-delimited pages of
/// [`MarkdownFormBlock`]s (`Text`, `Input`, `Radio`, `Checkbox`, `Buttons`, `Run`).
pub fn parse_interactive_markdown_doc(body: &str) -> InteractiveMarkdownDoc {
    parse_interactive_markdown_doc_with_vars(body, &std::collections::BTreeMap::new())
}

/// Parses an interactive Markdown/HTML document while resolving `{var:<name>}`
/// inside widget default attributes (such as `{radio: default="{var:...}"}` and
/// `{checkbox: checked="{var:...}"}`) against `doc_vars`.
pub fn parse_interactive_markdown_doc_with_vars(
    body: &str,
    doc_vars: &std::collections::BTreeMap<String, String>,
) -> InteractiveMarkdownDoc {
    parse_interactive_markdown_doc_inner(body, doc_vars, None)
}

fn parse_interactive_markdown_doc_inner(
    body: &str,
    doc_vars: &std::collections::BTreeMap<String, String>,
    initial_form_action: Option<&str>,
) -> InteractiveMarkdownDoc {
    let mut reserved_scripts = std::collections::HashMap::new();
    let mut pages: Vec<Vec<MarkdownFormBlock>> = Vec::new();
    let mut page_meta: Vec<PageMeta> = Vec::new();
    let mut body_vars = std::collections::BTreeMap::new();
    let mut current_page: Vec<MarkdownFormBlock> = Vec::new();
    let mut current_meta = PageMeta::default();
    let mut text_buf = String::new();
    let mut in_std_fence: Option<usize> = None;
    let mut active_form_action: Option<String> = initial_form_action.map(ToOwned::to_owned);

    let flush_text = |text_buf: &mut String, page: &mut Vec<MarkdownFormBlock>| {
        if !text_buf.is_empty() {
            let flushed = text_buf.trim_matches(['\r', '\n']);
            if !flushed.trim().is_empty() {
                page.push(MarkdownFormBlock::Text(flushed.to_string()));
            }
            text_buf.clear();
        }
    };

    let mut lines = body.split_inclusive('\n');
    while let Some(raw_line) = lines.next() {
        let line = raw_line.trim_end_matches(['\r', '\n']);
        let trimmed_start = line.trim_start_matches(' ');
        let tick_count = trimmed_start.bytes().take_while(|&b| b == b'`').count();

        if let Some(open_ticks) = in_std_fence {
            text_buf.push_str(raw_line);
            let trimmed = line.trim();
            if trimmed.len() >= open_ticks && trimmed.bytes().all(|b| b == b'`') {
                in_std_fence = None;
            }
            continue;
        }

        if tick_count >= 3 {
            let after_ticks = &trimmed_start[tick_count..];
            if let Some((lang, id_opt)) = parse_bashmenu_fence_header(after_ticks) {
                let mut code_buf = String::new();
                for inner_line in lines.by_ref() {
                    let inner_trim = inner_line.trim();
                    if inner_trim.len() >= tick_count && inner_trim.bytes().all(|b| b == b'`') {
                        break;
                    }
                    code_buf.push_str(inner_line);
                }
                if let Some(id) = id_opt {
                    reserved_scripts.insert(
                        id.clone(),
                        ScriptBlock {
                            language: lang,
                            id,
                            code: code_buf,
                        },
                    );
                }
                continue;
            } else if !after_ticks.contains('`') {
                in_std_fence = Some(tick_count);
                text_buf.push_str(raw_line);
                continue;
            }
        }

        // Check for standalone `{page}` / `{page: ...}` page break (not `{{page...}}`)
        if let Some(meta) = parse_page_directive(line) {
            flush_text(&mut text_buf, &mut current_page);
            if pages.is_empty()
                && current_page.is_empty()
                && current_meta.id.is_none()
                && current_meta.title.is_none()
            {
                current_meta = meta;
            } else {
                pages.push(std::mem::take(&mut current_page));
                page_meta.push(std::mem::take(&mut current_meta));
                current_meta = meta;
            }
            continue;
        }

        // Check for standalone `{clear}` page break (backwards compatibility; not `{{clear}}`)
        if line.trim() == "{clear}" {
            flush_text(&mut text_buf, &mut current_page);
            pages.push(std::mem::take(&mut current_page));
            page_meta.push(std::mem::take(&mut current_meta));
            continue;
        }

        // Check for HTML `<script id="..." lang="...">...</script>` callable block
        if let Some((script_id, script_lang, inline_code, closed_on_same_line)) =
            parse_html_script_open(line)
        {
            let mut code_buf = inline_code;
            if !closed_on_same_line {
                for inner_line in lines.by_ref() {
                    if let Some(end_idx) = find_ascii_case_insensitive(inner_line, "</script>") {
                        code_buf.push_str(&inner_line[..end_idx]);
                        break;
                    }
                    code_buf.push_str(inner_line);
                }
            }
            if !script_id.is_empty() {
                reserved_scripts.insert(
                    script_id.clone(),
                    ScriptBlock {
                        language: script_lang,
                        id: script_id,
                        code: code_buf,
                    },
                );
            }
            continue;
        }

        // Check for HTML `<body data-*="...">` / `</body>` wrapper tags
        if let Some(parsed_body_vars) = parse_html_body_open(line) {
            flush_text(&mut text_buf, &mut current_page);
            body_vars.extend(parsed_body_vars);
            continue;
        }
        if line.trim().eq_ignore_ascii_case("</body>") {
            flush_text(&mut text_buf, &mut current_page);
            continue;
        }

        // Check for HTML `<section ...>` page break or `</section>` close
        if let Some(sec_meta) = parse_html_section_open(line) {
            flush_text(&mut text_buf, &mut current_page);
            if pages.is_empty()
                && current_page.is_empty()
                && current_meta.id.is_none()
                && current_meta.title.is_none()
            {
                current_meta = sec_meta;
            } else {
                pages.push(std::mem::take(&mut current_page));
                page_meta.push(std::mem::take(&mut current_meta));
                current_meta = sec_meta;
            }
            continue;
        }
        if line.trim().eq_ignore_ascii_case("</section>") {
            flush_text(&mut text_buf, &mut current_page);
            continue;
        }

        // Check for HTML `<fieldset ...>` / `</fieldset>` bordered group box
        if let Some((fs_align, fs_dir)) = parse_html_fieldset_open(line) {
            flush_text(&mut text_buf, &mut current_page);
            let mut inner_lines = String::new();
            let mut depth = 1usize;
            let mut legend: Option<String> = None;
            for inner_line in lines.by_ref() {
                let t = inner_line.trim();
                let tl = t.to_ascii_lowercase();
                if tl.starts_with("<fieldset") && t.ends_with('>') {
                    depth += 1;
                } else if tl == "</fieldset>" {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                } else if depth == 1 && legend.is_none() {
                    if let Some(leg) = parse_html_legend_line(t) {
                        legend = Some(leg);
                        continue;
                    }
                }
                inner_lines.push_str(inner_line);
            }
            let sub_doc = parse_interactive_markdown_doc_inner(
                &inner_lines,
                doc_vars,
                active_form_action.as_deref(),
            );
            reserved_scripts.extend(sub_doc.reserved_scripts);
            body_vars.extend(sub_doc.body_vars);
            let children: Vec<MarkdownFormBlock> = sub_doc.pages.into_iter().flatten().collect();
            current_page.push(MarkdownFormBlock::Fieldset {
                legend,
                align: fs_align,
                dir: fs_dir,
                children,
            });
            continue;
        }

        // Check for HTML `<row gap="2" stack-below="70">` multi-column grid
        if let Some((gap, stack_below, row_align, row_valign, row_dir)) = parse_html_row_open(line)
        {
            flush_text(&mut text_buf, &mut current_page);
            let mut cols: Vec<ColumnBlock> = Vec::new();
            let mut active_col: Option<(
                ColumnWidth,
                Option<crate::html::Align>,
                Option<crate::html::VAlign>,
            )> = None;
            let mut col_buf = String::new();
            let mut row_depth = 1usize;
            for inner_line in lines.by_ref() {
                let t = inner_line.trim();
                let tl = t.to_ascii_lowercase();
                if tl.starts_with("<row") && t.ends_with('>') {
                    row_depth += 1;
                } else if tl == "</row>" {
                    row_depth -= 1;
                    if row_depth == 0 {
                        if let Some((w, c_align, c_valign)) = active_col.take() {
                            let sub = parse_interactive_markdown_doc_inner(
                                &col_buf,
                                doc_vars,
                                active_form_action.as_deref(),
                            );
                            reserved_scripts.extend(sub.reserved_scripts);
                            body_vars.extend(sub.body_vars);
                            cols.push(ColumnBlock {
                                width: w,
                                align: c_align,
                                valign: c_valign,
                                children: sub.pages.into_iter().flatten().collect(),
                            });
                            col_buf.clear();
                        }
                        break;
                    }
                } else if row_depth == 1 {
                    if let Some(parsed_col) = parse_html_col_open(t) {
                        if let Some((prev_w, prev_align, prev_valign)) = active_col.take() {
                            let sub = parse_interactive_markdown_doc_inner(
                                &col_buf,
                                doc_vars,
                                active_form_action.as_deref(),
                            );
                            reserved_scripts.extend(sub.reserved_scripts);
                            body_vars.extend(sub.body_vars);
                            cols.push(ColumnBlock {
                                width: prev_w,
                                align: prev_align,
                                valign: prev_valign,
                                children: sub.pages.into_iter().flatten().collect(),
                            });
                            col_buf.clear();
                        }
                        active_col = Some(parsed_col);
                        continue;
                    } else if tl == "</col>" {
                        if let Some((w, c_align, c_valign)) = active_col.take() {
                            let sub = parse_interactive_markdown_doc_inner(
                                &col_buf,
                                doc_vars,
                                active_form_action.as_deref(),
                            );
                            reserved_scripts.extend(sub.reserved_scripts);
                            body_vars.extend(sub.body_vars);
                            cols.push(ColumnBlock {
                                width: w,
                                align: c_align,
                                valign: c_valign,
                                children: sub.pages.into_iter().flatten().collect(),
                            });
                            col_buf.clear();
                        }
                        continue;
                    }
                }
                if active_col.is_some() {
                    col_buf.push_str(inner_line);
                }
            }
            if !cols.is_empty() {
                current_page.push(MarkdownFormBlock::Row {
                    gap,
                    stack_below,
                    align: row_align,
                    valign: row_valign,
                    dir: row_dir,
                    cols,
                });
            }
            continue;
        }

        // Check for single-line aligned / directional HTML text (`<center>`, `<p align="...">`, `<div dir="rtl">`)
        if let Some((aligned_text, align, dir)) = parse_html_aligned_text_line(line) {
            flush_text(&mut text_buf, &mut current_page);
            current_page.push(MarkdownFormBlock::AlignedText {
                text: aligned_text,
                align,
                dir,
            });
            continue;
        }

        // Check for single-line aligned / directional HTML container holding controls (e.g. `<div align="center"><button ...>Go</button></div>`)
        if let Some((inner_body, grp_align, grp_dir)) = parse_html_aligned_single_line_group(line) {
            flush_text(&mut text_buf, &mut current_page);
            let sub_doc = parse_interactive_markdown_doc_inner(
                &inner_body,
                doc_vars,
                active_form_action.as_deref(),
            );
            reserved_scripts.extend(sub_doc.reserved_scripts);
            body_vars.extend(sub_doc.body_vars);
            let children: Vec<MarkdownFormBlock> = sub_doc.pages.into_iter().flatten().collect();
            current_page.push(MarkdownFormBlock::AlignedGroup {
                align: grp_align,
                dir: grp_dir,
                children,
            });
            continue;
        }

        // Check for multi-line aligned / directional container (`<div align="...">`, `<center>`, `<p align="...">`)
        if let Some((tag_name, grp_align, grp_dir)) = parse_html_aligned_container_open(line) {
            flush_text(&mut text_buf, &mut current_page);
            let close_prefix = format!("</{tag_name}");
            let mut inner_lines = String::new();
            let mut depth = 1usize;
            let mut in_fence: Option<(char, usize)> = None;
            for inner_line in lines.by_ref() {
                let t = inner_line.trim();
                // Track fenced code blocks so HTML tags inside ``` or ~~~ don't skew depth
                if let Some((fch, flen)) = in_fence {
                    let count = t.chars().take_while(|&c| c == fch).count();
                    if count >= flen && t[count * fch.len_utf8()..].trim().is_empty() {
                        in_fence = None;
                    }
                    inner_lines.push_str(inner_line);
                    continue;
                } else if t.starts_with("```") || t.starts_with("~~~") {
                    let fch = t.chars().next().unwrap();
                    let flen = t.chars().take_while(|&c| c == fch).count();
                    in_fence = Some((fch, flen));
                    inner_lines.push_str(inner_line);
                    continue;
                }

                let mut closed_outer = false;
                for tok in crate::html::tokenize_html(t) {
                    match tok {
                        crate::html::HtmlToken::StartTag {
                            name,
                            self_closing: false,
                            ..
                        } if name == tag_name => {
                            depth += 1;
                        }
                        crate::html::HtmlToken::EndTag { name } if name == tag_name => {
                            depth = depth.saturating_sub(1);
                            if depth == 0 {
                                closed_outer = true;
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                if closed_outer {
                    let tl = t.to_ascii_lowercase();
                    if let Some(close_pos) = find_closing_tag_pos(&tl, &close_prefix) {
                        let before_close = &t[..close_pos];
                        if !before_close.trim().is_empty() {
                            inner_lines.push_str(before_close);
                            inner_lines.push('\n');
                        }
                    }
                    break;
                }
                inner_lines.push_str(inner_line);
            }
            let sub_doc = parse_interactive_markdown_doc_inner(
                &inner_lines,
                doc_vars,
                active_form_action.as_deref(),
            );
            reserved_scripts.extend(sub_doc.reserved_scripts);
            body_vars.extend(sub_doc.body_vars);
            let children: Vec<MarkdownFormBlock> = sub_doc.pages.into_iter().flatten().collect();
            current_page.push(MarkdownFormBlock::AlignedGroup {
                align: grp_align,
                dir: grp_dir,
                children,
            });
            continue;
        }

        // Check for single-line `<form action="#handler" align="..."><button ...>Go</button></form>`
        if let Some((inner_body, action_opt, form_align, form_dir)) =
            parse_html_form_single_line(line)
        {
            flush_text(&mut text_buf, &mut current_page);
            let eff_action = action_opt.as_deref().or(active_form_action.as_deref());
            let sub_doc = parse_interactive_markdown_doc_inner(&inner_body, doc_vars, eff_action);
            reserved_scripts.extend(sub_doc.reserved_scripts);
            body_vars.extend(sub_doc.body_vars);
            let children: Vec<MarkdownFormBlock> = sub_doc.pages.into_iter().flatten().collect();
            if form_align.is_some() || form_dir.is_some() {
                current_page.push(MarkdownFormBlock::AlignedGroup {
                    align: form_align,
                    dir: form_dir,
                    children,
                });
            } else {
                current_page.extend(children);
            }
            continue;
        }

        // Check for HTML `<form action="#handler">` / `</form>`
        if let Some((action_opt, form_align, form_dir)) = parse_html_form_open(line) {
            flush_text(&mut text_buf, &mut current_page);
            if form_align.is_some() || form_dir.is_some() {
                let mut inner_lines = String::new();
                let mut depth = 1usize;
                let mut in_fence: Option<(char, usize)> = None;
                for inner_line in lines.by_ref() {
                    let t = inner_line.trim();
                    if let Some((fch, flen)) = in_fence {
                        let count = t.chars().take_while(|&c| c == fch).count();
                        if count >= flen && t[count * fch.len_utf8()..].trim().is_empty() {
                            in_fence = None;
                        }
                        inner_lines.push_str(inner_line);
                        continue;
                    } else if t.starts_with("```") || t.starts_with("~~~") {
                        let fch = t.chars().next().unwrap();
                        let flen = t.chars().take_while(|&c| c == fch).count();
                        let rest = &t[flen * fch.len_utf8()..];
                        // Only enter a fenced code block if the opening fence isn't closed inline on the same line
                        if !rest.contains(&fch.to_string().repeat(flen)) {
                            in_fence = Some((fch, flen));
                        }
                        inner_lines.push_str(inner_line);
                        continue;
                    }
                    let mut closed_at_zero = false;
                    for tok in crate::html::tokenize_html(t) {
                        match tok {
                            crate::html::HtmlToken::StartTag {
                                name, self_closing, ..
                            } if !self_closing && name == "form" => {
                                depth += 1;
                            }
                            crate::html::HtmlToken::EndTag { name } if name == "form" => {
                                depth = depth.saturating_sub(1);
                                if depth == 0 {
                                    closed_at_zero = true;
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                    if closed_at_zero {
                        let tl = t.to_ascii_lowercase();
                        if let Some(pos) = find_closing_tag_pos(&tl, "</form") {
                            let before = &t[..pos];
                            if !before.trim().is_empty() {
                                inner_lines.push_str(before);
                                inner_lines.push('\n');
                            }
                        }
                        break;
                    }
                    inner_lines.push_str(inner_line);
                }
                let eff_action = action_opt.as_deref().or(active_form_action.as_deref());
                let sub_doc =
                    parse_interactive_markdown_doc_inner(&inner_lines, doc_vars, eff_action);
                reserved_scripts.extend(sub_doc.reserved_scripts);
                body_vars.extend(sub_doc.body_vars);
                let children: Vec<MarkdownFormBlock> =
                    sub_doc.pages.into_iter().flatten().collect();
                current_page.push(MarkdownFormBlock::AlignedGroup {
                    align: form_align,
                    dir: form_dir,
                    children,
                });
            } else {
                active_form_action = action_opt;
            }
            continue;
        }
        if line.trim().eq_ignore_ascii_case("</form>") {
            flush_text(&mut text_buf, &mut current_page);
            active_form_action = None;
            continue;
        }

        // Check for HTML `<textarea ...>...</textarea>`
        if let Some((mut spec, closed_on_same_line)) = parse_html_textarea_open(line) {
            flush_text(&mut text_buf, &mut current_page);
            if !closed_on_same_line {
                for inner_line in lines.by_ref() {
                    if let Some(end_idx) = find_ascii_case_insensitive(inner_line, "</textarea>") {
                        spec.default_value.push_str(&inner_line[..end_idx]);
                        break;
                    }
                    spec.default_value.push_str(inner_line);
                }
            }
            spec.default_value = spec.default_value.trim_matches(['\r', '\n']).to_string();
            current_page.push(MarkdownFormBlock::Input { prefix: None, spec });
            continue;
        }

        // Check for HTML `<input ...>` / `<button ...>` / `<a href="#...">` form line
        if try_parse_html_form_line(
            line,
            active_form_action.as_deref(),
            doc_vars,
            &mut text_buf,
            &mut current_page,
        ) {
            continue;
        }

        // Check for `{run:...}` auto-run directive
        if let Some((start, end, block_id, args)) = find_run_macro_span(line) {
            flush_text(&mut text_buf, &mut current_page);
            let before = &line[..start];
            let after = &line[end..];
            if !before.trim().is_empty() {
                current_page.push(MarkdownFormBlock::Text(before.trim_end().to_string()));
            }
            current_page.push(MarkdownFormBlock::Run { id: block_id, args });
            if !after.trim().is_empty() {
                text_buf.push_str(after.trim_start());
                text_buf.push('\n');
            }
            continue;
        }

        // Check for `{button:...}` row
        if find_button_macro_span(line).is_some() {
            flush_text(&mut text_buf, &mut current_page);
            let mut buttons = Vec::new();
            let mut cursor = 0usize;
            let mut leftover = String::new();
            while cursor < line.len() {
                if let Some((rel_s, rel_e, bspec)) = find_button_macro_span(&line[cursor..]) {
                    let before = &line[cursor..cursor + rel_s];
                    if !before.trim().is_empty() {
                        leftover.push_str(before);
                    }
                    buttons.push(bspec);
                    cursor += rel_e;
                } else {
                    let tail = &line[cursor..];
                    if !tail.trim().is_empty() {
                        leftover.push_str(tail);
                    }
                    break;
                }
            }
            if !leftover.trim().is_empty() {
                current_page.push(MarkdownFormBlock::Text(leftover.trim().to_string()));
            }
            if !buttons.is_empty() {
                current_page.push(MarkdownFormBlock::Buttons(buttons));
            }
            continue;
        }

        // Check for `{radio:...}` widget
        if let Some((start, end, spec)) = find_radio_macro_span_with_vars(line, doc_vars) {
            flush_text(&mut text_buf, &mut current_page);
            let before = &line[..start];
            let after = &line[end..];
            if !before.trim().is_empty() {
                current_page.push(MarkdownFormBlock::Text(before.trim_end().to_string()));
            }
            current_page.push(MarkdownFormBlock::Radio(spec));
            if !after.trim().is_empty() {
                text_buf.push_str(after.trim_start());
                text_buf.push('\n');
            }
            continue;
        }

        // Check for `{checkbox:...}` widget
        if let Some((start, end, spec)) = find_checkbox_macro_span_with_vars(line, doc_vars) {
            flush_text(&mut text_buf, &mut current_page);
            let before = &line[..start];
            let after = &line[end..];
            if !before.trim().is_empty() {
                current_page.push(MarkdownFormBlock::Text(before.trim_end().to_string()));
            }
            current_page.push(MarkdownFormBlock::Checkbox(spec));
            if !after.trim().is_empty() {
                text_buf.push_str(after.trim_start());
                text_buf.push('\n');
            }
            continue;
        }

        // Check for `{input:...}` widget
        if let Some((start, end, spec)) = find_input_macro_span(line) {
            flush_text(&mut text_buf, &mut current_page);
            let before = &line[..start];
            let after = &line[end..];
            if !spec.multiline && !before.trim().is_empty() {
                current_page.push(MarkdownFormBlock::Input {
                    prefix: Some(before.to_string()),
                    spec,
                });
            } else {
                if !before.trim().is_empty() {
                    current_page.push(MarkdownFormBlock::Text(before.trim_end().to_string()));
                }
                current_page.push(MarkdownFormBlock::Input { prefix: None, spec });
            }
            if !after.trim().is_empty() {
                text_buf.push_str(after.trim_start());
                text_buf.push('\n');
            }
            continue;
        }

        text_buf.push_str(raw_line);
    }

    flush_text(&mut text_buf, &mut current_page);
    if !current_page.is_empty()
        || pages.is_empty()
        || current_meta.id.is_some()
        || current_meta.title.is_some()
    {
        pages.push(current_page);
        page_meta.push(current_meta);
    }

    InteractiveMarkdownDoc {
        reserved_scripts,
        pages,
        page_meta,
        body_vars,
    }
}

/// Finds the byte offset of `needle` inside `haystack` ASCII case-insensitively.
fn find_ascii_case_insensitive(haystack: &str, needle: &str) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    let h_bytes = haystack.as_bytes();
    let n_bytes = needle.as_bytes();
    h_bytes
        .windows(n_bytes.len())
        .position(|w| w.eq_ignore_ascii_case(n_bytes))
}

/// Parses an opening `<script id="..." lang="...">` line.
/// Returns `(id, language, inline_code_before_close, closed_on_same_line)`.
fn parse_html_script_open(line: &str) -> Option<(String, String, String, bool)> {
    let trimmed = line.trim();
    if !trimmed.to_ascii_lowercase().starts_with("<script") {
        return None;
    }
    let tokens = crate::html::tokenize_html(trimmed);
    let crate::html::HtmlToken::StartTag { name, attrs, .. } = tokens.first()? else {
        return None;
    };
    if name != "script" {
        return None;
    }
    let id = crate::html::extract_html_id(attrs)
        .unwrap_or("")
        .to_string();
    let raw_lang = crate::html::html_attr(attrs, "lang")
        .or_else(|| crate::html::html_attr(attrs, "type"))
        .unwrap_or("bash");
    let lang = normalize_script_language(raw_lang);

    let after_open = trimmed.find('>').map(|i| &trimmed[i + 1..]).unwrap_or("");
    if let Some(end_idx) = find_ascii_case_insensitive(after_open, "</script>") {
        Some((id, lang, after_open[..end_idx].to_string(), true))
    } else {
        let mut init = after_open.to_string();
        if !init.is_empty() {
            init.push('\n');
        }
        Some((id, lang, init, false))
    }
}

/// Normalizes `<script lang="...">` / `type="text/x-python"` into an interpreter name.
fn normalize_script_language(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    let stripped = lower
        .strip_prefix("text/x-")
        .or_else(|| lower.strip_prefix("application/x-"))
        .or_else(|| lower.strip_prefix("text/"))
        .unwrap_or(&lower);
    match stripped {
        "" | "sh" => "sh".to_string(),
        "shell" | "bash" => "bash".to_string(),
        "py" | "python" => "python3".to_string(),
        "js" | "javascript" => "node".to_string(),
        other => other.to_string(),
    }
}

/// Parses a standalone `<section id="..." title="..." dir="ltr|rtl">` line.
fn parse_html_section_open(line: &str) -> Option<PageMeta> {
    let trimmed = line.trim();
    if !trimmed.to_ascii_lowercase().starts_with("<section") || !trimmed.ends_with('>') {
        return None;
    }
    let tokens = crate::html::tokenize_html(trimmed);
    if tokens.len() != 1 {
        return None;
    }
    let crate::html::HtmlToken::StartTag { name, attrs, .. } = &tokens[0] else {
        return None;
    };
    if name != "section" {
        return None;
    }
    Some(PageMeta {
        id: crate::html::extract_html_id(attrs).map(ToOwned::to_owned),
        title: crate::html::html_attr(attrs, "title")
            .or_else(|| crate::html::html_attr(attrs, "data-title"))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned),
        dir: crate::html::extract_html_dir(attrs),
    })
}

/// Parses a single-line `<form action="#handler" align="..."><button ...>Go</button></form>`.
#[allow(clippy::type_complexity)]
fn parse_html_form_single_line(
    line: &str,
) -> Option<(
    String,
    Option<String>,
    Option<crate::html::Align>,
    Option<crate::html::TextDir>,
)> {
    let trimmed = line.trim();
    if !trimmed.to_ascii_lowercase().starts_with("<form") || !trimmed.ends_with('>') {
        return None;
    }
    let open_end = find_opening_tag_end(trimmed)?;
    let open_tag = &trimmed[..=open_end];
    let (action, align, dir) = parse_html_form_open(open_tag)?;
    let rest = &trimmed[open_end + 1..];
    let rest_lower = rest.to_ascii_lowercase();
    let close_pos = find_closing_tag_pos(&rest_lower, "</form")?;
    let inner = rest[..close_pos].trim();
    if inner.is_empty() {
        return None;
    }
    Some((inner.to_string(), action, align, dir))
}

/// Parses a standalone `<form action="#handler" align="..." dir="...">` line.
fn parse_html_form_open(
    line: &str,
) -> Option<(
    Option<String>,
    Option<crate::html::Align>,
    Option<crate::html::TextDir>,
)> {
    let trimmed = line.trim();
    if !trimmed.to_ascii_lowercase().starts_with("<form") || !trimmed.ends_with('>') {
        return None;
    }
    let tokens = crate::html::tokenize_html(trimmed);
    if tokens.len() != 1 {
        return None;
    }
    let crate::html::HtmlToken::StartTag { name, attrs, .. } = &tokens[0] else {
        return None;
    };
    if name != "form" {
        return None;
    }
    let action = crate::html::html_attr(attrs, "action")
        .map(|s| s.trim().trim_start_matches('#'))
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let align = crate::html::extract_html_align(attrs);
    let dir = crate::html::extract_html_dir(attrs);
    Some((action, align, dir))
}

/// Parses a `<textarea name="..." rows="5" width="40">` opening line.
fn parse_html_textarea_open(line: &str) -> Option<(InputFieldSpec, bool)> {
    let trimmed = line.trim();
    if !trimmed.to_ascii_lowercase().starts_with("<textarea") {
        return None;
    }
    let tokens = crate::html::tokenize_html(trimmed);
    let crate::html::HtmlToken::StartTag { name, attrs, .. } = tokens.first()? else {
        return None;
    };
    if name != "textarea" {
        return None;
    }
    let id = crate::html::extract_html_id(attrs)
        .unwrap_or("")
        .to_string();
    let height = crate::html::html_attr(attrs, "rows")
        .or_else(|| crate::html::html_attr(attrs, "height"))
        .and_then(|s| s.trim().parse::<u16>().ok())
        .map(|h| h.clamp(2, 40))
        .unwrap_or(5);
    let width = crate::html::html_attr(attrs, "cols")
        .or_else(|| crate::html::html_attr(attrs, "width"))
        .and_then(|s| s.trim().parse::<u16>().ok())
        .filter(|&w| w > 0);
    let after_open = trimmed.find('>').map(|i| &trimmed[i + 1..]).unwrap_or("");
    let (default_value, closed) =
        if let Some(end_idx) = find_ascii_case_insensitive(after_open, "</textarea>") {
            (after_open[..end_idx].to_string(), true)
        } else {
            let mut init = after_open.to_string();
            if !init.is_empty() {
                init.push('\n');
            }
            (init, false)
        };
    Some((
        InputFieldSpec {
            id,
            default_value,
            width,
            multiline: true,
            scrollbar: true,
            height,
            masked: false,
        },
        closed,
    ))
}

/// Attempts to parse a single line containing HTML form controls (`<input>`,
/// `<button>`, or `<a href="#page">`) into [`MarkdownFormBlock`]s.
fn try_parse_html_form_line(
    line: &str,
    active_form_action: Option<&str>,
    doc_vars: &std::collections::BTreeMap<String, String>,
    text_buf: &mut String,
    current_page: &mut Vec<MarkdownFormBlock>,
) -> bool {
    let lower = line.to_ascii_lowercase();
    let has_control =
        lower.contains("<input") || lower.contains("<button") || lower.contains("<a ");
    if !has_control {
        return false;
    }

    let tokens = crate::html::tokenize_html(line);
    let has_form_tag = tokens.iter().any(|t| match t {
        crate::html::HtmlToken::StartTag { name, attrs, .. } => {
            name == "input"
                || name == "button"
                || (name == "a"
                    && crate::html::html_attr(attrs, "href")
                        .is_some_and(|h| h.trim().starts_with('#')))
        }
        _ => false,
    });
    if !has_form_tag {
        return false;
    }

    // Flush any preceding text buffer
    if !text_buf.is_empty() {
        let flushed = text_buf.trim_matches(['\r', '\n']);
        if !flushed.trim().is_empty() {
            current_page.push(MarkdownFormBlock::Text(flushed.to_string()));
        }
        text_buf.clear();
    }

    let mut prefix_buf = String::new();
    let mut buttons_row: Vec<ButtonSpec> = Vec::new();
    let mut i = 0;

    while i < tokens.len() {
        match &tokens[i] {
            crate::html::HtmlToken::Text(t) => {
                prefix_buf.push_str(t);
            }
            crate::html::HtmlToken::StartTag { name, attrs, .. } if name == "input" => {
                let input_type = crate::html::html_attr(attrs, "type")
                    .unwrap_or("text")
                    .trim()
                    .to_ascii_lowercase();
                let id = crate::html::extract_html_id(attrs)
                    .unwrap_or("")
                    .to_string();
                let value = crate::html::html_attr(attrs, "value")
                    .unwrap_or("")
                    .to_string();
                let checked = attrs
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("checked"))
                    .map(|(_, v)| {
                        let raw_v = v.trim();
                        if raw_v.is_empty() {
                            true
                        } else {
                            let expanded = substitute_var_placeholders(raw_v, doc_vars);
                            let lower = expanded.trim().to_ascii_lowercase();
                            !matches!(lower.as_str(), "" | "false" | "0" | "no" | "off")
                        }
                    })
                    .unwrap_or(false);

                match input_type.as_str() {
                    "checkbox" => {
                        let mut label = crate::html::html_attr(attrs, "label")
                            .unwrap_or("")
                            .to_string();
                        if label.is_empty() {
                            // Consume immediately following plain text as checkbox label
                            if let Some(crate::html::HtmlToken::Text(next_t)) = tokens.get(i + 1) {
                                label = next_t.trim().to_string();
                                i += 1;
                            }
                        }
                        if !prefix_buf.trim().is_empty() {
                            current_page
                                .push(MarkdownFormBlock::Text(prefix_buf.trim().to_string()));
                            prefix_buf.clear();
                        }
                        current_page.push(MarkdownFormBlock::Checkbox(CheckboxSpec {
                            id,
                            label,
                            default_checked: checked,
                        }));
                    }
                    "radio" => {
                        let mut opt_label = if !value.is_empty() {
                            value
                        } else {
                            String::new()
                        };
                        if let Some(crate::html::HtmlToken::Text(next_t)) = tokens.get(i + 1) {
                            let trimmed = next_t.trim();
                            if !trimmed.is_empty() && opt_label.is_empty() {
                                opt_label = trimmed.to_string();
                            }
                            i += 1;
                        }
                        if !prefix_buf.trim().is_empty() {
                            current_page
                                .push(MarkdownFormBlock::Text(prefix_buf.trim().to_string()));
                            prefix_buf.clear();
                        }
                        // Coalesce consecutive radio buttons sharing the same `name`
                        let coalesced =
                            if let Some(MarkdownFormBlock::Radio(prev)) = current_page.last_mut() {
                                if prev.id == id && !id.is_empty() {
                                    let new_idx = prev.options.len();
                                    prev.options.push(opt_label.clone());
                                    if checked {
                                        prev.default_index = new_idx;
                                    }
                                    true
                                } else {
                                    false
                                }
                            } else {
                                false
                            };
                        if !coalesced {
                            current_page.push(MarkdownFormBlock::Radio(RadioSpec {
                                id,
                                options: vec![opt_label],
                                default_index: 0,
                                layout: RadioLayout::Vertical,
                            }));
                        }
                    }
                    _ => {
                        let width = crate::html::html_attr(attrs, "width")
                            .or_else(|| crate::html::html_attr(attrs, "size"))
                            .and_then(|s| s.trim().parse::<u16>().ok())
                            .filter(|&w| w > 0);
                        let masked = input_type == "password"
                            || attrs.iter().any(|(k, _)| k.eq_ignore_ascii_case("masked"));
                        let prefix = if !prefix_buf.trim().is_empty() {
                            let mut p = std::mem::take(&mut prefix_buf);
                            if !p.ends_with(' ') {
                                p.push(' ');
                            }
                            Some(p.trim_start().to_string())
                        } else {
                            prefix_buf.clear();
                            None
                        };
                        current_page.push(MarkdownFormBlock::Input {
                            prefix,
                            spec: InputFieldSpec {
                                id,
                                default_value: value,
                                width,
                                multiline: false,
                                scrollbar: true,
                                height: 5,
                                masked,
                            },
                        });
                    }
                }
            }
            crate::html::HtmlToken::StartTag { name, attrs, .. } if name == "button" => {
                let raw_type = crate::html::html_attr(attrs, "type")
                    .unwrap_or("submit")
                    .trim()
                    .to_ascii_lowercase();
                let button_type = match raw_type.as_str() {
                    "ok" => ButtonType::Ok,
                    "action" | "button" => ButtonType::Action,
                    "back" => ButtonType::Back,
                    "forward" | "next" => ButtonType::Forward,
                    "clipboard-copy" | "copy" => ButtonType::ClipboardCopy,
                    "cancel" | "reset" => ButtonType::Cancel,
                    _ => ButtonType::Submit,
                };
                let explicit_action = crate::html::html_attr(attrs, "action")
                    .or_else(|| crate::html::html_attr(attrs, "onclick"))
                    .map(|s| s.trim().trim_start_matches('#'))
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                let action = explicit_action.or_else(|| {
                    if button_type == ButtonType::Submit {
                        active_form_action.map(ToOwned::to_owned)
                    } else {
                        None
                    }
                });
                let page = crate::html::html_attr(attrs, "page")
                    .map(|s| s.trim().trim_start_matches('#'))
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                let args = crate::html::html_attr(attrs, "args").map(ToOwned::to_owned);
                let data = crate::html::html_attr(attrs, "data").map(ToOwned::to_owned);

                // Collect inner label text until </button>
                let mut label = String::new();
                while i + 1 < tokens.len() {
                    i += 1;
                    match &tokens[i] {
                        crate::html::HtmlToken::EndTag { name: end_n } if end_n == "button" => {
                            break;
                        }
                        crate::html::HtmlToken::Text(t) => label.push_str(t),
                        _ => {}
                    }
                }
                let label_opt = Some(label.trim().to_string()).filter(|s| !s.is_empty());
                buttons_row.push(ButtonSpec {
                    button_type,
                    action,
                    args,
                    data,
                    page,
                    label: label_opt,
                });
            }
            crate::html::HtmlToken::StartTag { name, attrs, .. } if name == "a" => {
                if let Some(href) = crate::html::html_attr(attrs, "href") {
                    let target = href.trim().trim_start_matches('#').to_string();
                    let mut label = String::new();
                    while i + 1 < tokens.len() {
                        i += 1;
                        match &tokens[i] {
                            crate::html::HtmlToken::EndTag { name: end_n } if end_n == "a" => {
                                break;
                            }
                            crate::html::HtmlToken::Text(t) => label.push_str(t),
                            _ => {}
                        }
                    }
                    if !target.is_empty() {
                        buttons_row.push(ButtonSpec {
                            button_type: ButtonType::Action,
                            action: None,
                            args: None,
                            data: None,
                            page: Some(target),
                            label: Some(label.trim().to_string()).filter(|s| !s.is_empty()),
                        });
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }

    if !prefix_buf.trim().is_empty() {
        current_page.push(MarkdownFormBlock::Text(prefix_buf.trim().to_string()));
    }
    if !buttons_row.is_empty() {
        current_page.push(MarkdownFormBlock::Buttons(buttons_row));
    }
    true
}

/// Parses an opening `<fieldset align="..." dir="...">` tag line.
fn parse_html_fieldset_open(
    line: &str,
) -> Option<(crate::html::Align, Option<crate::html::TextDir>)> {
    let trimmed = line.trim();
    if !trimmed.to_ascii_lowercase().starts_with("<fieldset") || !trimmed.ends_with('>') {
        return None;
    }
    let tokens = crate::html::tokenize_html(trimmed);
    if tokens.len() != 1 {
        return None;
    }
    let crate::html::HtmlToken::StartTag { name, attrs, .. } = &tokens[0] else {
        return None;
    };
    if name != "fieldset" {
        return None;
    }
    let align = crate::html::extract_html_align(attrs).unwrap_or(crate::html::Align::Start);
    let dir = crate::html::extract_html_dir(attrs);
    Some((align, dir))
}

/// Parses a `<legend>Title</legend>` line inside a `<fieldset>`.
fn parse_html_legend_line(trimmed: &str) -> Option<String> {
    if !trimmed.to_ascii_lowercase().starts_with("<legend") {
        return None;
    }
    let tokens = crate::html::tokenize_html(trimmed);
    let mut in_legend = false;
    let mut text = String::new();
    for tok in tokens {
        match tok {
            crate::html::HtmlToken::StartTag { name, .. } if name == "legend" => {
                in_legend = true;
            }
            crate::html::HtmlToken::EndTag { name } if name == "legend" => {
                return Some(text.trim().to_string());
            }
            crate::html::HtmlToken::Text(t) if in_legend => text.push_str(&t),
            _ => {}
        }
    }
    if in_legend && !text.trim().is_empty() {
        Some(text.trim().to_string())
    } else {
        None
    }
}

/// Parses an opening `<row gap="2" stack-below="70" align="..." valign="..." dir="ltr|rtl">` tag line.
#[allow(clippy::type_complexity)]
fn parse_html_row_open(
    line: &str,
) -> Option<(
    u16,
    u16,
    Option<crate::html::Align>,
    Option<crate::html::VAlign>,
    Option<crate::html::TextDir>,
)> {
    let trimmed = line.trim();
    if !trimmed.to_ascii_lowercase().starts_with("<row") || !trimmed.ends_with('>') {
        return None;
    }
    let tokens = crate::html::tokenize_html(trimmed);
    if tokens.len() != 1 {
        return None;
    }
    let crate::html::HtmlToken::StartTag { name, attrs, .. } = &tokens[0] else {
        return None;
    };
    if name != "row" {
        return None;
    }
    let gap = crate::html::html_attr(attrs, "gap")
        .and_then(|s| s.trim().parse::<u16>().ok())
        .unwrap_or(2);
    let stack_below = crate::html::html_attr(attrs, "stack-below")
        .or_else(|| crate::html::html_attr(attrs, "stack_below"))
        .and_then(|s| s.trim().parse::<u16>().ok())
        .unwrap_or(60);
    let align = crate::html::extract_html_align(attrs);
    let valign = crate::html::extract_html_valign(attrs);
    let dir = crate::html::extract_html_dir(attrs);
    Some((gap, stack_below, align, valign, dir))
}

/// Parses an opening `<col width="50%" align="..." valign="...">` tag line.
fn parse_html_col_open(
    trimmed: &str,
) -> Option<(
    ColumnWidth,
    Option<crate::html::Align>,
    Option<crate::html::VAlign>,
)> {
    if !trimmed.to_ascii_lowercase().starts_with("<col") || !trimmed.ends_with('>') {
        return None;
    }
    let tokens = crate::html::tokenize_html(trimmed);
    if tokens.len() != 1 {
        return None;
    }
    let crate::html::HtmlToken::StartTag { name, attrs, .. } = &tokens[0] else {
        return None;
    };
    if name != "col" {
        return None;
    }
    let width = match crate::html::html_attr(attrs, "width").map(str::trim) {
        None | Some("") | Some("auto") => ColumnWidth::Auto,
        Some(s) if s.ends_with('%') => s
            .trim_end_matches('%')
            .trim()
            .parse::<u8>()
            .ok()
            .map(|p| ColumnWidth::Percent(p.clamp(1, 100)))
            .unwrap_or(ColumnWidth::Auto),
        Some(s) => s
            .parse::<u16>()
            .ok()
            .filter(|&n| n > 0)
            .map(ColumnWidth::Fixed)
            .unwrap_or(ColumnWidth::Auto),
    };
    let align = crate::html::extract_html_align(attrs);
    let valign = crate::html::extract_html_valign(attrs);
    Some((width, align, valign))
}

/// Parses a single-line aligned or directional HTML text element such as
/// `<center>Title</center>`, `<p align="right">Text</p>`, or `<div dir="rtl">Text</div>`.
fn parse_html_aligned_text_line(
    line: &str,
) -> Option<(String, crate::html::Align, Option<crate::html::TextDir>)> {
    let trimmed = line.trim();
    if !trimmed.starts_with('<') || !trimmed.ends_with('>') {
        return None;
    }
    let tokens = crate::html::tokenize_html(trimmed);
    if tokens.len() < 3 {
        return None;
    }
    let crate::html::HtmlToken::StartTag { name, attrs, .. } = tokens.first()? else {
        return None;
    };
    let crate::html::HtmlToken::EndTag { name: end_name } = tokens.last()? else {
        return None;
    };
    if name != end_name {
        return None;
    }
    let align = if name == "center" {
        Some(crate::html::extract_html_align(attrs).unwrap_or(crate::html::Align::Center))
    } else if matches!(
        name.as_str(),
        "p" | "div"
            | "blockquote"
            | "header"
            | "footer"
            | "aside"
            | "nav"
            | "main"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
    ) {
        crate::html::extract_html_align(attrs)
    } else {
        return None;
    };
    let dir = crate::html::extract_html_dir(attrs);
    if align.is_none() && dir.is_none() {
        return None;
    }
    // Reject lines containing interactive form controls (handled by AlignedGroup)
    for tok in &tokens[1..tokens.len() - 1] {
        if let crate::html::HtmlToken::StartTag { name: tn, .. } = tok {
            if matches!(tn.as_str(), "input" | "button" | "textarea" | "select") {
                return None;
            }
        }
    }
    // Preserve raw inner markup (e.g. inline `<spinner>`, `<b>`, `<i>`, `<font>`)
    // between the opening tag's `>` and the matching closing `</tag>`.
    let open_end = find_opening_tag_end(trimmed)?;
    let close_prefix = format!("</{name}");
    let rest = &trimmed[open_end + 1..];
    let rest_lower = rest.to_ascii_lowercase();
    let close_pos = find_closing_tag_pos(&rest_lower, &close_prefix)?;
    let clean = rest[..close_pos].trim();
    if clean.is_empty() {
        return None;
    }
    Some((
        clean.to_string(),
        align.unwrap_or(crate::html::Align::Start),
        dir,
    ))
}

/// Finds the closing `>` byte offset of an opening HTML tag at the start of `s`,
/// respecting single- and double-quoted attribute values.
fn find_opening_tag_end(s: &str) -> Option<usize> {
    let mut quote: Option<u8> = None;
    for (idx, b) in s.bytes().enumerate() {
        match quote {
            Some(q) => {
                if b == q {
                    quote = None;
                }
            }
            None => match b {
                b'"' | b'\'' => quote = Some(b),
                b'>' => return Some(idx),
                _ => {}
            },
        }
    }
    None
}

/// Finds a closing HTML tag `</tag>` (allowing whitespace before `>`) at the end of `lower_line`
/// and returns its byte offset within `lower_line`.
fn find_closing_tag_pos(lower_line: &str, close_prefix: &str) -> Option<usize> {
    let pos = lower_line.rfind(close_prefix)?;
    let after = &lower_line[pos + close_prefix.len()..];
    let after_ws = after.trim_start();
    if after_ws == ">" {
        Some(pos)
    } else {
        None
    }
}

/// Parses a single-line aligned/directional container wrapping interactive controls
/// (e.g. `<div align="center"><button type="ok">Go</button></div>`).
fn parse_html_aligned_single_line_group(
    line: &str,
) -> Option<(
    String,
    Option<crate::html::Align>,
    Option<crate::html::TextDir>,
)> {
    let trimmed = line.trim();
    if !trimmed.starts_with('<') || !trimmed.ends_with('>') {
        return None;
    }
    let open_end = find_opening_tag_end(trimmed)?;
    let open_tag = &trimmed[..=open_end];
    let (tag_name, align, dir) = parse_html_aligned_container_open(open_tag)?;
    let close_prefix = format!("</{tag_name}");
    let rest = &trimmed[open_end + 1..];
    let rest_lower = rest.to_ascii_lowercase();
    let close_pos = find_closing_tag_pos(&rest_lower, &close_prefix)?;
    let inner = rest[..close_pos].trim();
    if inner.is_empty() {
        return None;
    }
    Some((inner.to_string(), align, dir))
}

/// Parses a multi-line opening container tag with alignment or direction:
/// `<center>`, `<div align="center">`, `<p align="right">`, `<div dir="rtl">`.
fn parse_html_aligned_container_open(
    line: &str,
) -> Option<(
    String,
    Option<crate::html::Align>,
    Option<crate::html::TextDir>,
)> {
    let trimmed = line.trim();
    if !trimmed.starts_with('<') || !trimmed.ends_with('>') || trimmed.ends_with("/>") {
        return None;
    }
    let tokens = crate::html::tokenize_html(trimmed);
    if tokens.len() != 1 {
        return None;
    }
    let crate::html::HtmlToken::StartTag {
        name,
        attrs,
        self_closing,
    } = tokens.first()?
    else {
        return None;
    };
    if *self_closing {
        return None;
    }
    let align = if name == "center" {
        Some(crate::html::extract_html_align(attrs).unwrap_or(crate::html::Align::Center))
    } else if matches!(
        name.as_str(),
        "div" | "p" | "blockquote" | "header" | "footer" | "aside" | "nav" | "main"
    ) {
        crate::html::extract_html_align(attrs)
    } else {
        return None;
    };
    let dir = crate::html::extract_html_dir(attrs);
    if align.is_none() && dir.is_none() {
        return None;
    }
    Some((name.clone(), align, dir))
}

/// Computes concrete terminal column widths for a `<row>` given `avail_w` and `gap`.
/// Returns `None` if `avail_w < stack_below` or any column would shrink below 16 cells
/// (indicating the row should stack vertically).
pub fn compute_row_column_widths(
    cols: &[ColumnBlock],
    avail_w: usize,
    gap: u16,
    stack_below: u16,
) -> Option<Vec<usize>> {
    if cols.is_empty() || avail_w < stack_below as usize {
        return None;
    }
    let n = cols.len();
    if n == 1 {
        return Some(vec![avail_w]);
    }
    let total_gap = (gap as usize).saturating_mul(n - 1);
    if avail_w <= total_gap {
        return None;
    }
    let usable = avail_w - total_gap;
    let mut widths = vec![0usize; n];
    let mut used = 0usize;
    let mut auto_indices = Vec::new();

    for (idx, col) in cols.iter().enumerate() {
        match col.width {
            ColumnWidth::Fixed(w) => {
                let cw = (w as usize).min(usable.saturating_sub(used));
                widths[idx] = cw;
                used += cw;
            }
            ColumnWidth::Percent(pct) => {
                let cw = (usable * pct as usize) / 100;
                widths[idx] = cw;
                used += cw;
            }
            ColumnWidth::Auto => {
                auto_indices.push(idx);
            }
        }
    }

    if !auto_indices.is_empty() {
        let rem = usable.saturating_sub(used);
        let each = rem / auto_indices.len();
        let mut extra = rem % auto_indices.len();
        for idx in auto_indices {
            widths[idx] = each
                + if extra > 0 {
                    extra -= 1;
                    1
                } else {
                    0
                };
        }
    }

    // Auto-stack if any column would become too narrow to be readable
    if widths.iter().any(|&w| w < 16) {
        return None;
    }
    Some(widths)
}

/// Splits colon-separated arguments inside `{radio:...}` or `{checkbox:...}`,
/// preserving quoted strings (`"`, `'`, `` ` ``) that may contain colons.
/// Returns `(raw_segment, was_quoted)` pairs.
fn split_colon_macro_args(inner: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let mut rest = inner.trim();

    while !rest.is_empty() {
        rest = rest.trim_start();
        if let Some(stripped) = rest.strip_prefix(':') {
            rest = stripped.trim_start();
            continue;
        }
        if rest.is_empty() {
            break;
        }

        if matches!(rest.as_bytes().first(), Some(b'"' | b'\'' | b'`')) {
            if let Some((val, tail)) = parse_input_quoted_value(rest) {
                out.push((val, true));
                rest = tail;
                continue;
            }
        }

        // Scan until next unquoted `:`
        let mut quote: Option<char> = None;
        let mut escaped = false;
        let mut split_at = rest.len();
        for (idx, ch) in rest.char_indices() {
            if escaped {
                escaped = false;
                continue;
            }
            if ch == '\\' && quote.is_some() {
                escaped = true;
                continue;
            }
            if let Some(q) = quote {
                if ch == q {
                    quote = None;
                }
            } else if matches!(ch, '"' | '\'' | '`') {
                quote = Some(ch);
            } else if ch == ':' {
                split_at = idx;
                break;
            }
        }
        let seg = rest[..split_at].trim();
        if !seg.is_empty() {
            out.push((seg.to_string(), false));
        }
        rest = if split_at < rest.len() {
            &rest[split_at + 1..]
        } else {
            ""
        };
    }

    out
}

/// Parses an optional `key = value` segment (unquoting `value` if quoted).
fn parse_kv_arg(seg: &str, allowed_keys: &[&str]) -> Option<(String, String)> {
    for &key in allowed_keys {
        if let Some(after) = seg.strip_prefix(key) {
            let after_ws = after.trim_start();
            if let Some(val_part) = after_ws.strip_prefix('=') {
                let val_trim = val_part.trim();
                let val = if matches!(val_trim.as_bytes().first(), Some(b'"' | b'\'' | b'`')) {
                    parse_input_quoted_value(val_trim)
                        .map(|(v, _)| v)
                        .unwrap_or_else(|| val_trim.to_string())
                } else {
                    val_trim.to_string()
                };
                return Some((key.to_string(), val));
            }
        }
    }
    None
}

/// Parses `{radio:...}` inner fields supporting both positional shorthand
/// (`{radio: rdoValue: "Example 1": "Example 2"}`) and key-value attributes
/// (`id="..."`, `default="..."`, `layout="vertical"|"horizontal"`).
fn parse_radio_macro_fields(
    inner: &str,
    doc_vars: &std::collections::BTreeMap<String, String>,
) -> RadioSpec {
    let mut spec = RadioSpec::default();
    let mut default_val: Option<String> = None;

    for (seg, quoted) in split_colon_macro_args(inner) {
        if !quoted {
            if let Some((k, v)) = parse_kv_arg(&seg, &["id", "default", "layout"]) {
                match k.as_str() {
                    "id" => spec.id = v,
                    "default" => {
                        let resolved = if v.contains("{var:") {
                            substitute_var_placeholders(&v, doc_vars)
                        } else {
                            v
                        };
                        default_val = Some(resolved);
                    }
                    "layout" => {
                        let resolved = if v.contains("{var:") {
                            substitute_var_placeholders(&v, doc_vars)
                        } else {
                            v
                        };
                        spec.layout = match resolved.to_ascii_lowercase().as_str() {
                            "horizontal" | "inline" | "row" => RadioLayout::Horizontal,
                            _ => RadioLayout::Vertical,
                        };
                    }
                    _ => {}
                }
                continue;
            }
            if spec.id.is_empty() && spec.options.is_empty() && is_valid_bash_identifier(&seg) {
                spec.id = seg;
                continue;
            }
        }
        spec.options.push(seg);
    }

    if let Some(dv) = default_val {
        if let Some(idx) = spec.options.iter().position(|o| {
            let opt_resolved = if o.contains("{var:") {
                substitute_var_placeholders(o, doc_vars)
            } else {
                o.clone()
            };
            opt_resolved == dv
        }) {
            spec.default_index = idx;
        }
    }

    spec
}

/// Finds the first unescaped `{radio:...}` macro span in `s` with at least one option.
pub fn find_radio_macro_span(s: &str) -> Option<(usize, usize, RadioSpec)> {
    find_radio_macro_span_with_vars(s, &std::collections::BTreeMap::new())
}

fn find_radio_macro_span_with_vars(
    s: &str,
    doc_vars: &std::collections::BTreeMap<String, String>,
) -> Option<(usize, usize, RadioSpec)> {
    let mut search_from = 0usize;
    while let Some(rel) = s[search_from..].find("{radio:") {
        let start = search_from + rel;
        if start > 0 && s.as_bytes()[start - 1] == b'{' {
            search_from = start + 7;
            continue;
        }
        if let Some(end) = scan_balanced_macro_end(s, start) {
            let inner = &s[start + 7..end - 1];
            let spec = parse_radio_macro_fields(inner, doc_vars);
            if !spec.options.is_empty() {
                return Some((start, end, spec));
            }
            search_from = end;
            continue;
        }
        search_from = start + 7;
    }
    None
}

/// Parses `{checkbox:...}` inner fields supporting both positional shorthand
/// (`{checkbox: enableLogs: "Enable verbose logging": true}`) and key-value
/// attributes (`id="..."`, `label="..."`/`text="..."`, `default=true`/`checked=true`).
fn parse_checkbox_macro_fields(
    inner: &str,
    doc_vars: &std::collections::BTreeMap<String, String>,
) -> CheckboxSpec {
    let mut spec = CheckboxSpec::default();

    for (seg, quoted) in split_colon_macro_args(inner) {
        if !quoted {
            if let Some((k, v)) = parse_kv_arg(&seg, &["id", "label", "text", "default", "checked"])
            {
                match k.as_str() {
                    "id" => spec.id = v,
                    "label" | "text" => spec.label = v,
                    "default" | "checked" => {
                        let resolved = if v.contains("{var:") {
                            substitute_var_placeholders(&v, doc_vars)
                        } else {
                            v
                        };
                        spec.default_checked = matches!(
                            resolved.trim().to_ascii_lowercase().as_str(),
                            "true" | "1" | "yes" | "on"
                        );
                    }
                    _ => {}
                }
                continue;
            }
            if spec.id.is_empty() && spec.label.is_empty() && is_valid_bash_identifier(&seg) {
                spec.id = seg;
                continue;
            }
            if !spec.label.is_empty() {
                let resolved = if seg.contains("{var:") {
                    substitute_var_placeholders(&seg, doc_vars)
                } else {
                    seg.clone()
                };
                let lower = resolved.trim().to_ascii_lowercase();
                if matches!(lower.as_str(), "true" | "1" | "yes" | "on") {
                    spec.default_checked = true;
                    continue;
                } else if matches!(lower.as_str(), "false" | "0" | "no" | "off") {
                    spec.default_checked = false;
                    continue;
                }
            }
        }
        if spec.label.is_empty() {
            spec.label = seg;
        }
    }

    spec
}

/// Finds the first unescaped `{checkbox:...}` macro span in `s`.
pub fn find_checkbox_macro_span(s: &str) -> Option<(usize, usize, CheckboxSpec)> {
    find_checkbox_macro_span_with_vars(s, &std::collections::BTreeMap::new())
}

fn find_checkbox_macro_span_with_vars(
    s: &str,
    doc_vars: &std::collections::BTreeMap<String, String>,
) -> Option<(usize, usize, CheckboxSpec)> {
    let mut search_from = 0usize;
    while let Some(rel) = s[search_from..].find("{checkbox:") {
        let start = search_from + rel;
        if start > 0 && s.as_bytes()[start - 1] == b'{' {
            search_from = start + 10;
            continue;
        }
        if let Some(end) = scan_balanced_macro_end(s, start) {
            let inner = &s[start + 10..end - 1];
            let spec = parse_checkbox_macro_fields(inner, doc_vars);
            if !spec.id.is_empty() || !spec.label.is_empty() {
                return Some((start, end, spec));
            }
            search_from = end;
            continue;
        }
        search_from = start + 10;
    }
    None
}

/// Returns `true` if `body` contains any unnamed inline `bashmenu-<lang>`
/// fenced script blocks (i.e. without `id="..."`) that require the sequential
/// top-to-bottom `spawn_interactive_markdown` runner.
///
/// Respects CommonMark §4.5 fenced code blocks (`` ``` `` / `~~~`, ignoring
/// inline triple-backtick spans) and skips HTML `<script>...</script>` blocks.
pub fn has_unnamed_inline_scripts(body: &str) -> bool {
    let mut in_std_fence: Option<(u8, usize)> = None;
    let mut lines = body.split_inclusive('\n');
    while let Some(raw_line) = lines.next() {
        let line = raw_line.trim_end_matches(['\r', '\n']);

        if let Some((fch, open_count)) = in_std_fence {
            if is_fence_close(line, fch, open_count) {
                in_std_fence = None;
            }
            continue;
        }

        // Skip HTML `<script ...>...</script>` blocks
        if let Some((_, _, _, closed_on_same_line)) = parse_html_script_open(line) {
            if !closed_on_same_line {
                for inner_line in lines.by_ref() {
                    if find_ascii_case_insensitive(inner_line, "</script>").is_some() {
                        break;
                    }
                }
            }
            continue;
        }

        if let Some((fch, count)) = detect_fence_open(line) {
            if fch == b'`' {
                let lead_spaces = line.bytes().take_while(|&b| b == b' ').count();
                let after_ticks = &line[lead_spaces + count..];
                if let Some((_lang, id_opt)) = parse_bashmenu_fence_header(after_ticks) {
                    if id_opt.is_none() {
                        return true;
                    }
                    for inner_line in lines.by_ref() {
                        if is_fence_close(inner_line.trim_end_matches(['\r', '\n']), fch, count) {
                            break;
                        }
                    }
                    continue;
                }
            }
            in_std_fence = Some((fch, count));
        }
    }
    false
}

/// Returns `true` if the Markdown body contains any embedded interactive form
/// controls (`{input:...}`, `{radio:...}`, `{checkbox:...}`, `{button:...}`),
/// `{run:...}` directives, reserved `bashmenu-<lang>:id="..."` script blocks,
/// IMH layout containers (`<fieldset>`, `<row>`, `<center>`/`<p align="...">`),
/// or multi-page `{page}`/`{clear}` directives.
pub fn has_interactive_markdown_form(body: &str) -> bool {
    let doc = parse_interactive_markdown_doc(body);
    !doc.reserved_scripts.is_empty()
        || doc.pages.len() > 1
        || doc
            .page_meta
            .iter()
            .any(|m| m.id.is_some() || m.title.is_some())
        || doc.pages.iter().flatten().any(|b| {
            matches!(
                b,
                MarkdownFormBlock::Input { .. }
                    | MarkdownFormBlock::Radio(_)
                    | MarkdownFormBlock::Checkbox(_)
                    | MarkdownFormBlock::Buttons(_)
                    | MarkdownFormBlock::Run { .. }
                    | MarkdownFormBlock::Fieldset { .. }
                    | MarkdownFormBlock::Row { .. }
                    | MarkdownFormBlock::AlignedText { .. }
                    | MarkdownFormBlock::AlignedGroup { .. }
            )
        })
}

/// Returns true if the Markdown body contains at least one embedded `{input...}` widget.
pub fn has_markdown_form_inputs(body: &str) -> bool {
    parse_markdown_form_blocks(body)
        .iter()
        .any(|b| matches!(b, MarkdownFormBlock::Input { .. }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_interactive_markdown_splits_bashmenu_bash_only() {
        let md = r#"Intro text

````bashmenu-bash  <-- special fence
while true; do
    GUESS="{param:'Guess a number (q to quit):'}"
    {message:"You entered $GUESS"}
done
````

```bash
echo "standard code block stays markdown"
```

# Footer
You are user: {user}
"#;
        let segments = parse_interactive_markdown(md);
        assert_eq!(segments.len(), 3);
        assert!(matches!(&segments[0], MarkdownSegment::Markdown(s) if s.contains("Intro text")));
        match &segments[1] {
            MarkdownSegment::Script { language, code } => {
                assert_eq!(language, "bash");
                assert!(code.contains("while true; do"));
                assert!(code.contains("{message:\"You entered $GUESS\"}"));
            }
            other => panic!("expected Script segment, got {other:?}"),
        }
        match &segments[2] {
            MarkdownSegment::Markdown(s) => {
                assert!(s.contains("```bash"));
                assert!(s.contains("You are user: {user}"));
            }
            other => panic!("expected Markdown segment, got {other:?}"),
        }
    }

    #[test]
    fn test_parse_input_macro_defaults_and_options() {
        let (_, _, full) = find_input_macro_span(
            r#"{input: default="hello" : id = bashVariableName : width=40 : multiline=true : scrollbar=false : height=8}"#,
        )
        .expect("parse full input");
        assert_eq!(full.default_value, "hello");
        assert_eq!(full.id, "bashVariableName");
        assert_eq!(full.width, Some(40));
        assert!(full.multiline);
        assert!(!full.scrollbar);
        assert_eq!(full.height, 8);

        // Verify defaults: default="", width=None, multiline=false, scrollbar=true, height=5
        let (_, _, minimal) =
            find_input_macro_span("{input: id = myVar }").expect("parse minimal input");
        assert_eq!(minimal.id, "myVar");
        assert_eq!(minimal.default_value, "");
        assert_eq!(minimal.width, None);
        assert!(!minimal.multiline);
        assert!(minimal.scrollbar);
        assert_eq!(minimal.height, 5);
        assert!(!minimal.masked);

        let (_, _, masked_kv) =
            find_input_macro_span(r#"{input: id="apiKey": masked=true}"#).expect("masked=true");
        assert_eq!(masked_kv.id, "apiKey");
        assert!(masked_kv.masked);

        let (_, _, masked_flag) =
            find_input_macro_span(r#"{input: id="pin": masked}"#).expect("bare masked");
        assert_eq!(masked_flag.id, "pin");
        assert!(masked_flag.masked);

        // Identifier validation
        assert!(is_valid_bash_identifier("bashVariableName"));
        assert!(is_valid_bash_identifier("_var_2"));
        assert!(!is_valid_bash_identifier("1bad"));
        assert!(!is_valid_bash_identifier("bad-name"));
        assert!(!is_valid_bash_identifier(""));

        // Inline label prefix & {id:...} live placeholder substitution
        let md = "\
What is your name: {input: default=\"andrew\": id=\"guestName\"}
According to my records, your name is \"{id:guestName}\" and age is \"{id: guestAge}\".
```bash
# Literal in code fence: {id:guestName} {input: id=\"ignored\"}
```
Escaped: {{id:guestName}}
";
        let blocks = parse_markdown_form_blocks(md);
        assert!(matches!(
            &blocks[0],
            MarkdownFormBlock::Input { prefix: Some(p), spec }
                if p == "What is your name: " && spec.id == "guestName"
        ));
        let mut vars = std::collections::HashMap::new();
        vars.insert("guestName".to_string(), "Bob".to_string());
        let rendered = substitute_id_placeholders(
            match &blocks[1] {
                MarkdownFormBlock::Text(t) => t,
                _ => panic!("expected text block"),
            },
            &vars,
        );
        assert!(rendered.contains("your name is \"Bob\" and age is \"\"."));
        assert!(rendered.contains("# Literal in code fence: {id:guestName}"));
        assert!(rendered.contains("Escaped: {{id:guestName}}"));
    }

    #[test]
    fn test_parse_button_macro_and_reserved_scripts_with_clear() {
        let (_, _, b_sub) =
            find_button_macro_span(r#"{button: type="submit" : action="saveUser"}"#)
                .expect("parse submit button");
        assert_eq!(b_sub.button_type, ButtonType::Submit);
        assert_eq!(b_sub.display_label(), "Submit");
        assert_eq!(b_sub.action.as_deref(), Some("saveUser"));

        let (_, _, b_ok) =
            find_button_macro_span("{button: type='ok': text='Continue'}").expect("parse ok");
        assert_eq!(b_ok.button_type, ButtonType::Ok);
        assert_eq!(b_ok.display_label(), "Continue");
        assert_eq!(b_ok.action, None);

        let (_, _, b_cancel) = find_button_macro_span("{button: type=`cancel`: action=`onAbort`}")
            .expect("parse cancel");
        assert_eq!(b_cancel.button_type, ButtonType::Cancel);
        assert_eq!(b_cancel.display_label(), "Cancel");
        assert_eq!(b_cancel.action.as_deref(), Some("onAbort"));

        // Fence header parsing
        assert_eq!(
            parse_bashmenu_fence_header(r#"bashmenu-bash:id="exampleCodeBlock""#),
            Some(("bash".to_string(), Some("exampleCodeBlock".to_string())))
        );
        assert_eq!(
            parse_bashmenu_fence_header("bashmenu-bash"),
            Some(("bash".to_string(), None))
        );
        assert_eq!(
            parse_bashmenu_fence_header("xbashmenu-bash:id=\"no\""),
            None
        );
        assert_eq!(parse_bashmenu_fence_header("bash"), None);

        // Full multi-page document with reserved script, horizontal buttons, and {clear}
        let md = "\
```bashmenu-bash:id=\"exampleCodeBlock\"
{message: \"Hello $userName\"}
```
# Page 1
Name: {input: default=\"World\": id=\"userName\"}
{button: type=\"submit\": action=\"exampleCodeBlock\"} {button: type=\"cancel\"}
{clear}
# Page 2
Welcome, {id:userName}!
```xbashmenu-bash:id=\"visibleSample\"
echo \"shown literally\"
```
{button: type=\"ok\"}
";
        assert!(has_interactive_markdown_form(md));
        let doc = parse_interactive_markdown_doc(md);
        assert_eq!(doc.reserved_scripts.len(), 1);
        let script = doc
            .reserved_scripts
            .get("exampleCodeBlock")
            .expect("reserved script stored");
        assert_eq!(script.language, "bash");
        assert!(script.code.contains("{message: \"Hello $userName\"}"));

        assert_eq!(doc.pages.len(), 2);
        // Reserved bashmenu-bash block must not leak into page 1 text
        assert!(!doc.pages[0].iter().any(|b| matches!(
            b,
            MarkdownFormBlock::Text(t) if t.contains("exampleCodeBlock")
        )));
        // Page 1 has inline button pair
        assert!(doc.pages[0].iter().any(|b| matches!(
            b,
            MarkdownFormBlock::Buttons(btns)
                if btns.len() == 2
                    && btns[0].button_type == ButtonType::Submit
                    && btns[0].action.as_deref() == Some("exampleCodeBlock")
                    && btns[1].button_type == ButtonType::Cancel
        )));
        // Page 2 keeps xbashmenu-bash visible as normal Markdown
        assert!(doc.pages[1].iter().any(|b| matches!(
            b,
            MarkdownFormBlock::Text(t) if t.contains("xbashmenu-bash") && t.contains("shown literally")
        )));
    }

    #[test]
    fn test_parse_radio_and_checkbox_macros() {
        // Shorthand positional radio
        let (_, _, r1) = find_radio_macro_span(r#"{radio: rdoValue: "Example 1": "Example 2"}"#)
            .expect("parse shorthand radio");
        assert_eq!(r1.id, "rdoValue");
        assert_eq!(r1.options, vec!["Example 1", "Example 2"]);
        assert_eq!(r1.default_index, 0);
        assert_eq!(r1.layout, RadioLayout::Vertical);

        // Key-value radio with default and horizontal layout
        let (_, _, r2) = find_radio_macro_span(
            r#"{radio: id="env": default="Prod": layout="horizontal": "Dev": "Staging": "Prod"}"#,
        )
        .expect("parse kv radio");
        assert_eq!(r2.id, "env");
        assert_eq!(r2.options, vec!["Dev", "Staging", "Prod"]);
        assert_eq!(r2.default_index, 2);
        assert_eq!(r2.layout, RadioLayout::Horizontal);

        // Shorthand positional checkbox
        let (_, _, c1) =
            find_checkbox_macro_span(r#"{checkbox: enableLogs: "Enable verbose logging": true}"#)
                .expect("parse shorthand checkbox");
        assert_eq!(c1.id, "enableLogs");
        assert_eq!(c1.label, "Enable verbose logging");
        assert!(c1.default_checked);

        // Key-value checkbox
        let (_, _, c2) =
            find_checkbox_macro_span("{checkbox: id='dryRun': label='Dry run': default=false}")
                .expect("parse kv checkbox");
        assert_eq!(c2.id, "dryRun");
        assert_eq!(c2.label, "Dry run");
        assert!(!c2.default_checked);

        // Escaped macros are ignored
        assert!(find_radio_macro_span(r#"{{radio: rdoValue: "A": "B"}}"#).is_none());
        assert!(find_checkbox_macro_span(r#"{{checkbox: flag: "Label"}}"#).is_none());
    }

    #[test]
    fn test_parse_run_page_and_navigation_buttons() {
        let md = r#"
```bashmenu-bash: id="init"
{id:greeting="hi"}
```

{page: id="page1": title="Step 1"}
{run: init}
Welcome! Escaped: {{run: init}} and {{page}}
{button: type="forward"} {button: text="Skip": action="{forward}"}

{page: id="page2": title="Step 2"}
{run: action="init"}
{button: type="back"} {button: type="action": text="Go to page 1": page="page1"}

{clear}
Legacy page 3
{button: text="Back Shorthand": action="{back}"}
"#;
        assert!(has_interactive_markdown_form(md));
        let doc = parse_interactive_markdown_doc(md);
        assert_eq!(doc.pages.len(), 3);
        assert_eq!(doc.page_meta.len(), 3);
        assert_eq!(doc.page_meta[0].id.as_deref(), Some("page1"));
        assert_eq!(doc.page_meta[0].title.as_deref(), Some("Step 1"));
        assert_eq!(doc.page_meta[1].id.as_deref(), Some("page2"));
        assert_eq!(doc.page_meta[1].title.as_deref(), Some("Step 2"));
        assert_eq!(doc.page_meta[2].id, None);
        assert_eq!(doc.page_meta[2].title, None);

        assert!(doc.pages[0]
            .iter()
            .any(|b| matches!(b, MarkdownFormBlock::Run { id, args: None } if id == "init")));
        assert!(doc.pages[1]
            .iter()
            .any(|b| matches!(b, MarkdownFormBlock::Run { id, args: None } if id == "init")));

        // Page 0 buttons: Forward + action="{forward}" shorthand
        assert!(doc.pages[0].iter().any(|b| matches!(
            b,
            MarkdownFormBlock::Buttons(btns)
                if btns.len() == 2
                    && btns[0].button_type == ButtonType::Forward
                    && btns[1].button_type == ButtonType::Forward
                    && btns[1].action.is_none()
        )));

        // Page 1 buttons: Back + page="page1"
        assert!(doc.pages[1].iter().any(|b| matches!(
            b,
            MarkdownFormBlock::Buttons(btns)
                if btns.len() == 2
                    && btns[0].button_type == ButtonType::Back
                    && btns[1].button_type == ButtonType::Action
                    && btns[1].page.as_deref() == Some("page1")
                    && btns[1].label.as_deref() == Some("Go to page 1")
        )));

        // Page 2 button: action="{back}" shorthand
        assert!(doc.pages[2].iter().any(|b| matches!(
            b,
            MarkdownFormBlock::Buttons(btns)
                if btns.len() == 1
                    && btns[0].button_type == ButtonType::Back
                    && btns[0].action.is_none()
        )));

        // Escaped directives remain untouched
        assert!(find_run_macro_span("{{run: init}}").is_none());
        assert!(parse_page_directive("{{page: id=\"x\"}}").is_none());
    }

    #[test]
    fn test_button_and_run_args_splitting_and_per_token_id_expansion() {
        // Shell-style word splitting preserves quoted spaces and colons
        assert_eq!(
            split_shell_args("--markdown -test --url 'https://example.com' --msg \"hello world\""),
            vec![
                "--markdown",
                "-test",
                "--url",
                "https://example.com",
                "--msg",
                "hello world"
            ]
        );

        // Per-token {id:...} expansion keeps spaces inside a variable value as a single token
        let vars = std::collections::HashMap::from([("guest".to_string(), "Jane Doe".to_string())]);
        assert_eq!(
            expand_script_args(Some("--user {id:guest} --verbose"), &vars),
            vec!["--user", "Jane Doe", "--verbose"]
        );

        // Parsing `{button: ...: args="..."}` and `{run: ...: args="..."}`
        let (_, _, btn) = find_button_macro_span(
            r#"{button: type="action": text="Deploy": action="deploy": args="update 'dry run' --user {id:guest}"}"#,
        )
        .expect("parse button with args");
        assert_eq!(btn.action.as_deref(), Some("deploy"));
        assert_eq!(
            btn.args.as_deref(),
            Some("update 'dry run' --user {id:guest}")
        );

        let (_, _, run_id, run_args) =
            find_run_macro_span(r#"{run: init: args="--fast --env staging"}"#)
                .expect("parse run with args");
        assert_eq!(run_id, "init");
        assert_eq!(run_args.as_deref(), Some("--fast --env staging"));
    }

    #[test]
    fn test_clipboard_copy_button_parsing() {
        let (_, _, btn) = find_button_macro_span(
            r#"{button: type="clipboard-copy": text="Copy Report": data="OS: {id:guestOS}\nUser: {user}"}"#,
        )
        .expect("parse clipboard-copy button");
        assert_eq!(btn.button_type, ButtonType::ClipboardCopy);
        assert_eq!(btn.display_label(), "Copy Report");
        assert_eq!(btn.data.as_deref(), Some("OS: {id:guestOS}\nUser: {user}"));

        // Default label is "Copy"
        let (_, _, def_btn) =
            find_button_macro_span(r#"{button: type="clipboard-copy": data="hello"}"#)
                .expect("parse default clipboard-copy button");
        assert_eq!(def_btn.display_label(), "Copy");
    }

    #[test]
    fn test_parse_html_spa_sections_forms_and_polyglot_scripts() {
        let doc_src = r##"<section id="setup" title="Server Setup" dir="rtl">
# Welcome

<form action="#save_cfg">
<label>Host:</label> <input type="text" name="host" value="localhost" width="24" />
<label>Token:</label> <input type="password" name="token" width="20" />
<input type="checkbox" name="tls" checked /> Enable TLS
<input type="radio" name="env" value="dev" /> Dev
<input type="radio" name="env" value="prod" checked /> Prod
<textarea name="notes" rows="4">
Line A
Line B
</textarea>
<button type="submit">Save</button> <button type="button" action="#ping">Ping</button> <a href="#logs">Logs</a>
</form>
</section>

<section id="logs" title="Logs">
All good!
</section>

<script id="save_cfg" lang="python">
import os
print(os.environ.get("BASHMENU_FORM_JSON"))
</script>
<script id="ping" lang="bash">
echo "pong"
</script>
"##;
        let doc = parse_interactive_markdown_doc(doc_src);

        // Two SPA pages parsed from <section>
        assert_eq!(doc.pages.len(), 2);
        assert_eq!(doc.page_meta[0].id.as_deref(), Some("setup"));
        assert_eq!(doc.page_meta[0].title.as_deref(), Some("Server Setup"));
        assert_eq!(doc.page_meta[0].dir, Some(crate::html::TextDir::Rtl));
        assert_eq!(doc.page_meta[1].id.as_deref(), Some("logs"));
        assert_eq!(doc.page_meta[1].title.as_deref(), Some("Logs"));

        // Polyglot <script> blocks held in reserve
        let save_script = doc
            .reserved_scripts
            .get("save_cfg")
            .expect("save_cfg python script");
        assert_eq!(save_script.language, "python3");
        assert!(save_script.code.contains("BASHMENU_FORM_JSON"));
        let ping_script = doc.reserved_scripts.get("ping").expect("ping bash script");
        assert_eq!(ping_script.language, "bash");

        // Form controls lowered to MarkdownFormBlock
        let p0 = &doc.pages[0];
        assert!(p0.iter().any(|b| matches!(
            b,
            MarkdownFormBlock::Input { prefix: Some(p), spec }
                if p.contains("Host:") && spec.id == "host" && spec.default_value == "localhost" && spec.width == Some(24) && !spec.masked
        )));
        assert!(p0.iter().any(|b| matches!(
            b,
            MarkdownFormBlock::Input { spec, .. } if spec.id == "token" && spec.masked
        )));
        assert!(p0.iter().any(|b| matches!(
            b,
            MarkdownFormBlock::Checkbox(c) if c.id == "tls" && c.default_checked && c.label == "Enable TLS"
        )));
        assert!(p0.iter().any(|b| matches!(
            b,
            MarkdownFormBlock::Radio(r) if r.id == "env" && r.options == vec!["dev", "prod"] && r.default_index == 1
        )));
        assert!(p0.iter().any(|b| matches!(
            b,
            MarkdownFormBlock::Input { spec, .. } if spec.id == "notes" && spec.multiline && spec.height == 4 && spec.default_value == "Line A\nLine B"
        )));
        // Buttons row inherits form action "#save_cfg" for submit, explicit "#ping" for button, page="logs" for <a>
        let btns = p0
            .iter()
            .find_map(|b| match b {
                MarkdownFormBlock::Buttons(v) => Some(v),
                _ => None,
            })
            .expect("buttons row");
        assert_eq!(btns.len(), 3);
        assert_eq!(btns[0].button_type, ButtonType::Submit);
        assert_eq!(btns[0].action.as_deref(), Some("save_cfg"));
        assert_eq!(btns[0].display_label(), "Save");
        assert_eq!(btns[1].button_type, ButtonType::Action);
        assert_eq!(btns[1].action.as_deref(), Some("ping"));
        assert_eq!(btns[2].page.as_deref(), Some("logs"));
        assert_eq!(btns[2].display_label(), "Logs");
    }

    #[test]
    fn test_imh_var_frontmatter_body_precedence_and_expansion() {
        let raw = r#"#!/usr/bin/env -S bashmenu --imh
---
title: "Top {var:proc_limit} ({var:proc_sort})"
interactive: true
vars:
  proc_limit: 8
  proc_sort: cpu
  label: "Default Label"
---
<body data-proc-limit="12" data-extra="from-body" data-proc-limit-valid="1..30">
<section id="main">
Count: {var:proc_limit} | Sort: {var:PROC_SORT} | Extra: {var:extra} | Missing: "{var:unknown}"
Escaped: {{var:proc_limit}}
```bash
echo "{var:proc_limit}"
```
{radio: id="proc_sort": default="{var:proc_sort}": layout="horizontal": "cpu": "mem"}
{checkbox: id="verbose": label="Verbose": checked="{var:verbose}"}
<input type="checkbox" name="tls" checked="{var:tls}" /> TLS
</section>
</body>
"#;
        let (fm, body) = crate::parse_markdown_frontmatter_full(raw);
        assert_eq!(fm.vars.get("proc_limit").map(String::as_str), Some("8"));
        assert_eq!(fm.vars.get("proc_sort").map(String::as_str), Some("cpu"));
        assert_eq!(
            fm.vars.get("label").map(String::as_str),
            Some("Default Label")
        );

        let body_vars = extract_imh_body_vars(body);
        assert_eq!(body_vars.get("proc_limit").map(String::as_str), Some("12"));
        assert_eq!(
            body_vars.get("extra").map(String::as_str),
            Some("from-body")
        );
        // `data-*-valid` hints are excluded from runtime vars
        assert!(!body_vars.contains_key("proc_limit_valid"));

        // Precedence: frontmatter (proc_limit=8) < body (data-proc-limit=12) < caller
        let mut caller = std::collections::BTreeMap::new();
        caller.insert("proc-sort".to_string(), "mem".to_string());
        caller.insert("verbose".to_string(), "true".to_string());
        caller.insert("tls".to_string(), "false".to_string());
        let resolved = resolve_imh_vars(&fm.vars, &body_vars, &caller);
        // Body `data-proc-limit="12"` overrides frontmatter `proc_limit: 8` via canonical key
        assert_eq!(resolved.get("proc_limit").map(String::as_str), Some("12"));
        assert_eq!(resolved.get("proc_sort").map(String::as_str), Some("mem"));
        assert_eq!(resolved.get("extra").map(String::as_str), Some("from-body"));

        // Caller `--var proc-limit=20` overrides both frontmatter and body into the single canonical key
        let mut caller_override = caller.clone();
        caller_override.insert("proc-limit".to_string(), "20".to_string());
        let resolved_override = resolve_imh_vars(&fm.vars, &body_vars, &caller_override);
        assert_eq!(
            resolved_override.get("proc_limit").map(String::as_str),
            Some("20")
        );
        assert!(!resolved_override.contains_key("proc-limit"));

        // Parse with resolved vars: <body> tags stripped, radio & checkbox defaults resolved
        let doc = parse_interactive_markdown_doc_with_vars(body, &resolved);
        assert_eq!(doc.pages.len(), 1);
        let p0 = &doc.pages[0];
        assert!(p0.iter().all(|b| match b {
            MarkdownFormBlock::Text(t) => !t.contains("<body") && !t.contains("</body>"),
            _ => true,
        }));
        assert!(p0.iter().any(|b| matches!(
            b,
            MarkdownFormBlock::Radio(r) if r.id == "proc_sort" && r.default_index == 1
        )));
        assert!(p0.iter().any(|b| matches!(
            b,
            MarkdownFormBlock::Checkbox(c) if c.id == "verbose" && c.default_checked
        )));
        assert!(p0.iter().any(|b| matches!(
            b,
            MarkdownFormBlock::Checkbox(c) if c.id == "tls" && !c.default_checked
        )));

        // Substitution skips backtick/tilde fences, <script> blocks, & {{var:...}} escapes,
        // and does NOT latch on inline triple-backtick code spans.
        let expanded = substitute_var_placeholders(
            "A={var:proc-sort} B={{var:proc_sort}} C={var:missing}\n```inline``` {var:proc_limit}\n```bash\n{var:proc_sort}\n```\n~~~\n{var:proc_sort}\n~~~\n<script id=\"s\" lang=\"bash\">\n{var:proc_sort}\n</script>\n",
            &resolved,
        );
        assert_eq!(
            expanded,
            "A=mem B={{var:proc_sort}} C=\n```inline``` 12\n```bash\n{var:proc_sort}\n```\n~~~\n{var:proc_sort}\n~~~\n<script id=\"s\" lang=\"bash\">\n{var:proc_sort}\n</script>\n"
        );

        // Env key normalization
        assert_eq!(
            var_name_to_env_key("proc-limit").as_deref(),
            Some("BASHMENU_VAR_PROC_LIMIT")
        );
        assert_eq!(
            var_name_to_env_key("proc_sort").as_deref(),
            Some("BASHMENU_VAR_PROC_SORT")
        );
        assert_eq!(var_name_to_env_key("---"), None);

        // Single-pass per-token arg expansion preserves spaces AND keeps `{id:...}` inside a `{var:...}` value literal
        let mut id_vars = std::collections::HashMap::new();
        id_vars.insert("user".to_string(), "Alice Smith".to_string());
        let mut literal_vars = resolved.clone();
        literal_vars.insert("msg".to_string(), "literal {id:user}".to_string());
        let args = expand_script_args_with_doc_vars(
            Some("--label {var:label} --user {id:user} --msg {var:msg} --sort {var:proc-sort}"),
            &id_vars,
            &literal_vars,
        );
        assert_eq!(
            args,
            vec![
                "--label",
                "Default Label",
                "--user",
                "Alice Smith",
                "--msg",
                "literal {id:user}",
                "--sort",
                "mem"
            ]
        );
    }

    #[test]
    fn test_has_unnamed_inline_scripts_respects_fences_and_scripts() {
        // Inline triple-backtick span must NOT swallow a following real inline script.
        let with_inline_ticks = "\
```inline``` text

```bashmenu-bash
echo hi
```
";
        assert!(has_unnamed_inline_scripts(with_inline_ticks));

        // Tilde-fenced example must NOT be treated as a real inline script.
        let inside_tilde = "\
~~~markdown
```bashmenu-bash
echo example
```
~~~
";
        assert!(!has_unnamed_inline_scripts(inside_tilde));

        // HTML `<script>` block containing a literal bashmenu-bash fence must be ignored.
        let inside_script = "\
<script id=\"run\" lang=\"bash\">
cat <<'EOF'
```bashmenu-bash
echo literal
```
EOF
</script>
";
        assert!(!has_unnamed_inline_scripts(inside_script));

        // Named reserved fence (`id="..."`) is handled by InteractiveMarkdownModal, not inline runner.
        let named_only = "\
```bashmenu-bash:id=\"refresh\"
echo ok
```
";
        assert!(!has_unnamed_inline_scripts(named_only));
    }

    #[test]
    fn test_multiline_aligned_container_parses_aligned_group() {
        let md = "\
<div align=\"center\">
Line one
<div dir=\"rtl\">Single-line nested RTL</div>
Still centered
<div dir=\"rtl\">
Nested RTL
</div>
{button:label=\"Go\":type=\"ok\"}
Hello</div>
";
        let doc = parse_interactive_markdown_doc(md);
        assert_eq!(doc.pages.len(), 1);
        assert_eq!(doc.pages[0].len(), 1);
        match &doc.pages[0][0] {
            MarkdownFormBlock::AlignedGroup {
                align,
                dir,
                children,
            } => {
                assert_eq!(*align, Some(crate::html::Align::Center));
                assert_eq!(*dir, None);
                // Single-line nested `<div dir="rtl">...</div>` must NOT prematurely close outer group
                assert!(children.iter().any(|b| matches!(
                    b,
                    MarkdownFormBlock::Text(t) if t.contains("Still centered")
                )));
                // Nested `<div dir="rtl">` must preserve `align: None` so it inherits Center
                assert!(children.iter().any(|b| matches!(
                    b,
                    MarkdownFormBlock::AlignedGroup {
                        align: None,
                        dir: Some(crate::html::TextDir::Rtl),
                        ..
                    }
                )));
                // Button must parse with ButtonType::Ok
                assert!(children.iter().any(|b| matches!(
                    b,
                    MarkdownFormBlock::Buttons(btns)
                        if btns.len() == 1 && btns[0].button_type == ButtonType::Ok
                )));
            }
            other => panic!("expected AlignedGroup, got {other:?}"),
        }
    }

    #[test]
    fn test_imh_blockquote_form_and_row_col_align_valign() {
        let md = "\
<blockquote align=\"center\">
Quoted text
</blockquote>
<form action=\"#save\" align=\"right\">
<button type=\"submit\">Save</button>
</form>
<row align=\"center\" valign=\"middle\">
<col width=\"50%\" align=\"left\" valign=\"top\">
Left col
</col>
<col width=\"50%\">
Inherited col
</col>
</row>
";
        let doc = parse_interactive_markdown_doc(md);
        assert_eq!(doc.pages.len(), 1);
        let page = &doc.pages[0];
        assert!(matches!(
            &page[0],
            MarkdownFormBlock::AlignedGroup {
                align: Some(crate::html::Align::Center),
                ..
            }
        ));
        match &page[1] {
            MarkdownFormBlock::AlignedGroup {
                align: Some(crate::html::Align::Right),
                children,
                ..
            } => {
                assert!(children.iter().any(|b| matches!(
                    b,
                    MarkdownFormBlock::Buttons(btns)
                        if btns.len() == 1 && btns[0].action.as_deref() == Some("save")
                )));
            }
            other => panic!("expected right-aligned form group, got {other:?}"),
        }
        match &page[2] {
            MarkdownFormBlock::Row {
                align: Some(crate::html::Align::Center),
                valign: Some(crate::html::VAlign::Middle),
                cols,
                ..
            } => {
                assert_eq!(cols.len(), 2);
                assert_eq!(cols[0].align, Some(crate::html::Align::Left));
                assert_eq!(cols[0].valign, Some(crate::html::VAlign::Top));
                assert_eq!(cols[1].align, None);
                assert_eq!(cols[1].valign, None);
            }
            other => panic!("expected Row with align/valign, got {other:?}"),
        }

        // Single-line aligned <form>, closing-line content, and nested <div align> inside unaligned <form>
        let md2 = "\
<form action=\"#one\" align=\"center\"><button type=\"submit\">One</button></form>
<form action=\"#two\" align=\"right\">
```inline```
<button type=\"submit\">Two</button></form>
<form action=\"#three\">
<div align=\"center\">
<button type=\"submit\">Three</button>
</div>
</form>
";
        let doc2 = parse_interactive_markdown_doc(md2);
        let page2 = &doc2.pages[0];
        assert_eq!(page2.len(), 3);
        match &page2[0] {
            MarkdownFormBlock::AlignedGroup {
                align: Some(crate::html::Align::Center),
                children,
                ..
            } => assert!(children.iter().any(|b| matches!(
                b,
                MarkdownFormBlock::Buttons(btns) if btns[0].action.as_deref() == Some("one")
            ))),
            other => panic!("expected single-line aligned form, got {other:?}"),
        }
        match &page2[1] {
            MarkdownFormBlock::AlignedGroup {
                align: Some(crate::html::Align::Right),
                children,
                ..
            } => assert!(children.iter().any(|b| matches!(
                b,
                MarkdownFormBlock::Buttons(btns) if btns[0].action.as_deref() == Some("two")
            ))),
            other => panic!("expected closing-line form button preserved, got {other:?}"),
        }
        match &page2[2] {
            MarkdownFormBlock::AlignedGroup {
                align: Some(crate::html::Align::Center),
                children,
                ..
            } => assert!(children.iter().any(|b| matches!(
                b,
                MarkdownFormBlock::Buttons(btns) if btns[0].action.as_deref() == Some("three")
            ))),
            other => panic!("expected form action preserved inside aligned div, got {other:?}"),
        }

        // Single-line <center><spinner ...>...</spinner></center> must preserve inline HTML tags
        let md3 = "<center><spinner style=\"moon\">Centered Moon Spinner</spinner></center>\n";
        let doc3 = parse_interactive_markdown_doc(md3);
        assert_eq!(doc3.pages[0].len(), 1);
        match &doc3.pages[0][0] {
            MarkdownFormBlock::AlignedText { text, align, .. } => {
                assert_eq!(*align, crate::html::Align::Center);
                assert_eq!(
                    text,
                    "<spinner style=\"moon\">Centered Moon Spinner</spinner>"
                );
            }
            other => panic!("expected AlignedText preserving <spinner>, got {other:?}"),
        }
    }
}

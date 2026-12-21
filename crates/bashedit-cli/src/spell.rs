//! Pure-Rust spell checker, smart Markdown/code tokenizer, and interactive
//! fix/suggestions modal for `bashedit`.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use bashmenu_core::t;
use bashmenu_tui::{ResolvedThemeStyles, TextInput};
use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

/// Front-coded embedded English + technical wordlist (`~73k` words).
const EMBEDDED_EN_US_DICT: &str = include_str!("../assets/en_us.dict");

/// Maximum word length bucketed for edit-distance suggestion search.
const MAX_SUGGEST_LEN: usize = 32;

/// A located misspelling inside an editor buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Misspelling {
    /// 0-based document line index.
    pub row: usize,
    /// 0-based inclusive start character column.
    pub start_col: usize,
    /// 0-based exclusive end character column.
    pub end_col: usize,
    /// Exact misspelled word text from the buffer.
    pub word: String,
}

/// Pure-Rust dictionary and suggestion engine.
#[derive(Debug, Clone)]
pub struct SpellChecker {
    /// Lowercase valid words (built-in + personal dictionary).
    words: HashSet<String>,
    /// Words bucketed by character length for fast bounded Damerau-Levenshtein
    /// suggestion searches.
    by_len: Vec<Vec<String>>,
    /// Session-only ignored lowercase words (`Ignore All`).
    session_ignored: HashSet<String>,
    /// Optional personal dictionary path (`<config_dir>/dictionary.txt`).
    user_dict_path: Option<PathBuf>,
}

impl SpellChecker {
    /// Loads the embedded English wordlist plus the user's personal
    /// `dictionary.txt` (respecting active `--repo`/`--local` isolation).
    pub fn load_default() -> Self {
        let user_path = resolve_user_dictionary_path();
        Self::load_with_user_dict(user_path)
    }

    /// Loads the embedded wordlist plus an explicit optional personal
    /// dictionary file path (useful for deterministic isolated tests).
    pub fn load_with_user_dict(user_dict_path: Option<PathBuf>) -> Self {
        let mut words = HashSet::with_capacity(80_000);
        let mut by_len: Vec<Vec<String>> = vec![Vec::new(); MAX_SUGGEST_LEN + 1];

        let mut prev = String::new();
        for line in EMBEDDED_EN_US_DICT.lines() {
            let mut chars = line.chars();
            let Some(prefix_ch) = chars.next() else {
                continue;
            };
            let Some(prefix_len) = decode_prefix_len(prefix_ch) else {
                continue;
            };
            if prefix_len > prev.len() {
                continue;
            }
            let suffix = chars.as_str();
            let mut word = String::with_capacity(prefix_len + suffix.len());
            word.push_str(&prev[..prefix_len]);
            word.push_str(suffix);
            prev.clone_from(&word);

            let char_len = word.chars().count();
            if char_len <= MAX_SUGGEST_LEN {
                by_len[char_len].push(word.clone());
            }
            words.insert(word);
        }

        let mut checker = Self {
            words,
            by_len,
            session_ignored: HashSet::new(),
            user_dict_path,
        };
        checker.load_user_dict_file();
        checker
    }

    /// Loads persisted personal words from `user_dict_path`, if it exists.
    fn load_user_dict_file(&mut self) {
        let Some(ref path) = self.user_dict_path else {
            return;
        };
        let Ok(content) = fs::read_to_string(path) else {
            return;
        };
        for line in content.lines() {
            let trimmed = line.trim().to_ascii_lowercase();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            self.insert_word(&trimmed);
        }
    }

    /// Inserts a lowercase word into both the lookup set and length bucket.
    fn insert_word(&mut self, lower: &str) {
        if self.words.insert(lower.to_string()) {
            let char_len = lower.chars().count();
            if char_len <= MAX_SUGGEST_LEN {
                self.by_len[char_len].push(lower.to_string());
            }
        }
    }

    /// Returns `true` when `word` is present in the dictionary or ignored for
    /// the current session.
    pub fn is_correct(&self, word: &str) -> bool {
        let trimmed = word.trim_matches(|c: char| !c.is_alphabetic());
        if trimmed.len() <= 1 {
            return true;
        }
        let lower = trimmed.to_ascii_lowercase();
        if self.words.contains(&lower) || self.session_ignored.contains(&lower) {
            return true;
        }
        // Possessive forms (`user's`, `users'`, `user’s`)
        for suffix in ["'s", "\u{2019}s", "'", "\u{2019}"] {
            if let Some(stem) = lower.strip_suffix(suffix) {
                if !stem.is_empty()
                    && (self.words.contains(stem) || self.session_ignored.contains(stem))
                {
                    return true;
                }
            }
        }
        // Hyphenated compounds (`cross-platform`, `pure-rust`)
        if lower.contains('-') {
            let parts: Vec<&str> = lower.split('-').filter(|p| !p.is_empty()).collect();
            if !parts.is_empty()
                && parts.iter().all(|p| {
                    p.len() <= 1 || self.words.contains(*p) || self.session_ignored.contains(*p)
                })
            {
                return true;
            }
        }
        false
    }

    /// Adds `word` to the session-only ignore list.
    pub fn ignore_all(&mut self, word: &str) {
        let lower = word.trim().to_ascii_lowercase();
        if !lower.is_empty() {
            self.session_ignored.insert(lower);
        }
    }

    /// Adds `word` to the active dictionary and persists it to
    /// `dictionary.txt` (when a user dictionary path is configured).
    pub fn add_to_user_dict(&mut self, word: &str) -> std::io::Result<()> {
        let lower = word.trim().to_ascii_lowercase();
        if lower.is_empty() {
            return Ok(());
        }
        self.insert_word(&lower);

        let Some(ref path) = self.user_dict_path else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut persisted: std::collections::BTreeSet<String> = fs::read_to_string(path)
            .unwrap_or_default()
            .lines()
            .map(|l| l.trim().to_ascii_lowercase())
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .collect();
        persisted.insert(lower);
        let mut out = String::new();
        for w in persisted {
            out.push_str(&w);
            out.push('\n');
        }
        if bashmenu_core::is_no_save_mode() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                bashmenu_core::NO_SAVE_ERROR_MSG,
            ));
        }
        fs::write(path, out)
    }

    /// Returns up to `max_results` ranked spelling suggestions for `word`,
    /// preserving the original capitalization style (`Teh` -> `The`, `THE` -> `THE`).
    pub fn suggest(&self, word: &str, max_results: usize) -> Vec<String> {
        let trimmed = word.trim();
        if trimmed.is_empty() || max_results == 0 {
            return Vec::new();
        }
        let lower = trimmed.to_ascii_lowercase();
        let target: Vec<char> = lower.chars().collect();
        let tlen = target.len();
        if tlen == 0 || tlen > MAX_SUGGEST_LEN {
            return Vec::new();
        }

        let max_dist = if tlen <= 3 { 1 } else { 2 };
        let min_l = tlen.saturating_sub(max_dist).max(1);
        let max_l = (tlen + max_dist).min(MAX_SUGGEST_LEN);

        // (distance, transposition_penalty, same_first_char_penalty, len_diff, candidate)
        let mut target_sorted = target.clone();
        target_sorted.sort_unstable();
        let mut scored: Vec<(usize, u8, u8, usize, &str)> = Vec::new();
        let first_char = target[0];

        for (l, bucket) in self.by_len.iter().enumerate().take(max_l + 1).skip(min_l) {
            for cand in bucket {
                if cand == &lower {
                    continue;
                }
                if let Some(dist) = bounded_damerau_levenshtein(&target, cand, max_dist) {
                    let is_anagram = if l == tlen {
                        let mut cs: Vec<char> = cand.chars().collect();
                        cs.sort_unstable();
                        cs == target_sorted
                    } else {
                        false
                    };
                    let trans_pen = u8::from(!is_anagram);
                    let first_pen = u8::from(!cand.starts_with(first_char));
                    let len_diff = l.abs_diff(tlen);
                    scored.push((dist, trans_pen, first_pen, len_diff, cand.as_str()));
                }
            }
        }

        scored.sort_unstable_by(|a, b| {
            a.0.cmp(&b.0)
                .then(a.1.cmp(&b.1))
                .then(a.2.cmp(&b.2))
                .then(a.3.cmp(&b.3))
                .then(a.4.cmp(b.4))
        });
        scored.truncate(max_results);

        scored
            .into_iter()
            .map(|(_, _, _, _, cand)| match_casing(trimmed, cand))
            .collect()
    }

    /// Returns sorted `(start_char_col, end_char_col)` spans of misspelled
    /// words in `line`, skipping code/Markdown/macro/URL/path constructs.
    pub fn find_misspelled_spans_in_line(
        &self,
        line: &str,
        in_fenced_code: bool,
    ) -> Vec<(usize, usize)> {
        if in_fenced_code || is_fence_delimiter(line) {
            return Vec::new();
        }
        let mut spans = Vec::new();
        for (start, end, token) in tokenize_prose_words(line) {
            if !self.is_correct(&token) {
                spans.push((start, end));
            }
        }
        spans
    }

    /// Finds the misspelled word at `(start_row, start_col)` if the cursor is
    /// currently inside one, or the next misspelled word scanning forward and
    /// wrapping around the document.
    pub fn find_next_misspelling(
        &self,
        lines: &[String],
        start_row: usize,
        start_col: usize,
        skipped: &HashSet<(usize, usize)>,
    ) -> Option<Misspelling> {
        if lines.is_empty() {
            return None;
        }
        let fenced = compute_fenced_code_flags(lines);
        let row_count = lines.len();
        let clamped_row = start_row.min(row_count - 1);

        // Pass 1: current row from start_col (including a word containing start_col)
        if let Some(m) = self.find_in_line_after(
            &lines[clamped_row],
            clamped_row,
            fenced[clamped_row],
            start_col,
            true,
            skipped,
        ) {
            return Some(m);
        }

        // Pass 2: remaining rows after clamped_row
        for r in (clamped_row + 1)..row_count {
            if let Some(m) = self.find_in_line_after(&lines[r], r, fenced[r], 0, false, skipped) {
                return Some(m);
            }
        }

        // Pass 3: wrap around from row 0 up to clamped_row
        for r in 0..=clamped_row {
            if let Some(m) = self.find_in_line_after(&lines[r], r, fenced[r], 0, false, skipped) {
                if r < clamped_row || m.start_col < start_col {
                    return Some(m);
                }
            }
        }

        None
    }

    fn find_in_line_after(
        &self,
        line: &str,
        row: usize,
        in_fenced_code: bool,
        min_col: usize,
        allow_containing: bool,
        skipped: &HashSet<(usize, usize)>,
    ) -> Option<Misspelling> {
        if in_fenced_code || is_fence_delimiter(line) {
            return None;
        }
        for (start, end, word) in tokenize_prose_words(line) {
            let eligible = if allow_containing {
                end > min_col
            } else {
                start >= min_col
            };
            if eligible && !skipped.contains(&(row, start)) && !self.is_correct(&word) {
                return Some(Misspelling {
                    row,
                    start_col: start,
                    end_col: end,
                    word,
                });
            }
        }
        None
    }
}

/// Resolves `<config_dir>/dictionary.txt` honoring `--repo` / `--local`
/// isolation modes.
pub fn resolve_user_dictionary_path() -> Option<PathBuf> {
    let dir = match bashmenu_core::get_runtime_path_mode() {
        bashmenu_core::RuntimePathMode::Repo { dev_dir } => dev_dir.join("defaults"),
        bashmenu_core::RuntimePathMode::Local { config_dir } => config_dir,
        bashmenu_core::RuntimePathMode::NoConfig { .. } => return None,
        bashmenu_core::RuntimePathMode::Standard => bashmenu_core::get_user_config_dir(),
    };
    Some(dir.join("dictionary.txt"))
}

/// Computes per-line `in_fenced_code` flags for Markdown code fences
/// (```` ``` ```` and `~~~`).
pub fn compute_fenced_code_flags(lines: &[String]) -> Vec<bool> {
    let mut flags = Vec::with_capacity(lines.len());
    let mut in_fence = false;
    for line in lines {
        if is_fence_delimiter(line) {
            flags.push(true);
            in_fence = !in_fence;
        } else {
            flags.push(in_fence);
        }
    }
    flags
}

fn is_fence_delimiter(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with("```") || trimmed.starts_with("~~~")
}

/// Extracts prose word spans `(start_char_idx, end_char_idx, word)` from a
/// line, skipping inline code, URLs, file paths, `{macros}`, BBCode tags,
/// numbers/hex, ALL-CAPS acronyms, `snake_case`, and `camelCase` identifiers.
pub fn tokenize_prose_words(line: &str) -> Vec<(usize, usize, String)> {
    let chars: Vec<char> = line.chars().collect();
    let n = chars.len();
    let mut out = Vec::new();
    let mut i = 0;
    let mut in_backticks = false;
    let mut brace_depth: usize = 0;

    while i < n {
        let ch = chars[i];
        if ch == '`' {
            in_backticks = !in_backticks;
            i += 1;
            continue;
        }
        if in_backticks {
            i += 1;
            continue;
        }
        if ch == '{' {
            brace_depth += 1;
            i += 1;
            continue;
        }
        if ch == '}' {
            brace_depth = brace_depth.saturating_sub(1);
            i += 1;
            continue;
        }
        if brace_depth > 0 {
            i += 1;
            continue;
        }
        // Skip BBCode tags like [b], [/b], [#rrggbb], [color=red]
        if ch == '[' {
            if let Some(close) = chars[i + 1..].iter().position(|&c| c == ']') {
                let inside: String = chars[i + 1..i + 1 + close].iter().collect();
                if is_bbcode_like(&inside) {
                    i += close + 2;
                    continue;
                }
            }
        }

        // Capture a full whitespace-delimited chunk to detect URLs/paths/emails
        if !ch.is_whitespace() {
            let chunk_start = i;
            while i < n
                && !chars[i].is_whitespace()
                && chars[i] != '`'
                && chars[i] != '{'
                && chars[i] != '}'
            {
                i += 1;
            }
            let chunk: String = chars[chunk_start..i].iter().collect();
            if is_url_or_path_or_email(&chunk) {
                continue;
            }

            // Extract word sub-tokens inside the chunk
            let mut j = chunk_start;
            while j < i {
                if chars[j].is_ascii_alphabetic() {
                    let w_start = j;
                    while j < i
                        && (chars[j].is_ascii_alphanumeric()
                            || chars[j] == '\''
                            || chars[j] == '\u{2019}'
                            || chars[j] == '_'
                            || chars[j] == '-')
                    {
                        j += 1;
                    }
                    let mut w_end = j;
                    while w_end > w_start
                        && (chars[w_end - 1] == '\''
                            || chars[w_end - 1] == '\u{2019}'
                            || chars[w_end - 1] == '-')
                    {
                        w_end -= 1;
                    }
                    if w_end > w_start {
                        let word: String = chars[w_start..w_end].iter().collect();
                        if !should_skip_word(&word) {
                            out.push((w_start, w_end, word));
                        }
                    }
                } else {
                    j += 1;
                }
            }
        } else {
            i += 1;
        }
    }

    out
}

fn is_bbcode_like(inside: &str) -> bool {
    let t = inside.trim();
    if t.is_empty() || t.contains(' ') {
        return false;
    }
    t.starts_with('/')
        || t.starts_with('#')
        || t.contains('=')
        || matches!(
            t.to_ascii_lowercase().as_str(),
            "b" | "i" | "u" | "s" | "dim" | "bold" | "italic" | "reset" | "reverse"
        )
}

fn is_url_or_path_or_email(chunk: &str) -> bool {
    let stripped =
        chunk.trim_matches(|c: char| matches!(c, '(' | ')' | '<' | '>' | '"' | '\'' | ',' | ';'));
    let lower = stripped.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("file://")
        || lower.starts_with("mailto:")
        || lower.starts_with("www.")
    {
        return true;
    }
    // Markdown link destination `](path/to/file)` or plain path `/foo/bar`, `./foo`
    if stripped.contains('/') || stripped.contains('\\') || stripped.contains('@') {
        return true;
    }
    false
}

fn should_skip_word(word: &str) -> bool {
    // Skip single-letter tokens, snake_case, digits/hex
    if word.len() <= 1 || word.contains('_') || word.chars().any(|c| c.is_ascii_digit()) {
        return true;
    }
    // Skip ALL-CAPS acronyms (e.g. TUI, ANSI, PTY, YAML, UTF)
    if word
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .all(|c| c.is_ascii_uppercase())
    {
        return true;
    }
    // Skip camelCase / PascalCase identifiers (internal uppercase after lowercase)
    let mut saw_lower = false;
    for ch in word.chars() {
        if ch.is_ascii_lowercase() {
            saw_lower = true;
        } else if ch.is_ascii_uppercase() && saw_lower {
            return true;
        }
    }
    false
}

fn decode_prefix_len(ch: char) -> Option<usize> {
    match ch {
        '0'..='9' => Some((ch as u8 - b'0') as usize),
        'a'..='z' => Some((ch as u8 - b'a') as usize + 10),
        _ => None,
    }
}

/// Optimal String Alignment (Damerau-Levenshtein) distance bounded by `max_dist`.
/// Returns `None` early when the distance exceeds `max_dist`.
fn bounded_damerau_levenshtein(a: &[char], b_str: &str, max_dist: usize) -> Option<usize> {
    let b: Vec<char> = b_str.chars().collect();
    let la = a.len();
    let lb = b.len();
    if la.abs_diff(lb) > max_dist {
        return None;
    }
    let mut prev2 = vec![0usize; lb + 1];
    let mut prev1: Vec<usize> = (0..=lb).collect();
    let mut curr = vec![0usize; lb + 1];

    for i in 1..=la {
        curr[0] = i;
        let mut row_min = curr[0];
        for j in 1..=lb {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut val = (prev1[j] + 1).min(curr[j - 1] + 1).min(prev1[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                val = val.min(prev2[j - 2] + 1);
            }
            curr[j] = val;
            if val < row_min {
                row_min = val;
            }
        }
        if row_min > max_dist {
            return None;
        }
        std::mem::swap(&mut prev2, &mut prev1);
        std::mem::swap(&mut prev1, &mut curr);
    }

    if prev1[lb] <= max_dist {
        Some(prev1[lb])
    } else {
        None
    }
}

fn match_casing(original: &str, suggestion: &str) -> String {
    let mut orig_chars = original.chars();
    let Some(first) = orig_chars.next() else {
        return suggestion.to_string();
    };
    if original
        .chars()
        .filter(|c| c.is_alphabetic())
        .all(|c| c.is_uppercase())
    {
        suggestion.to_uppercase()
    } else if first.is_uppercase() {
        let mut out = String::with_capacity(suggestion.len());
        let mut s_chars = suggestion.chars();
        if let Some(sf) = s_chars.next() {
            for uc in sf.to_uppercase() {
                out.push(uc);
            }
            out.push_str(s_chars.as_str());
        }
        out
    } else {
        suggestion.to_string()
    }
}

/// User action emitted by [`SpellCheckModal`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpellModalAction {
    /// Replace the current misspelled occurrence with the chosen suggestion.
    Replace(String),
    /// Replace all occurrences of the misspelled word in the active buffer.
    ReplaceAll(String),
    /// Ignore only this occurrence and advance to the next misspelling.
    IgnoreOnce,
    /// Ignore this word for the remainder of the session and advance.
    IgnoreAll,
    /// Add this word to `dictionary.txt` and advance.
    AddToDict,
    /// Close the spellcheck dialog.
    Close,
}

/// Interactive Spell Check modal showing ranked suggestions, inline custom edit
/// mode, and action buttons.
#[derive(Debug, Clone)]
pub struct SpellCheckModal {
    /// Current misspelling being inspected.
    pub misspelling: Misspelling,
    /// Snippet of the surrounding document line for context.
    pub context_line: String,
    /// Ranked replacement suggestions (up to 8).
    pub suggestions: Vec<String>,
    /// Currently highlighted suggestion index.
    pub selected_idx: usize,
    /// Active button focus (`None` = suggestions list, `Some(0..7)` = action buttons).
    pub focused_btn: Option<usize>,
    /// Whether inline custom word editing (`[E]dit`) is currently active.
    pub editing_custom: bool,
    /// Editable text input used when `editing_custom` is `true`.
    pub custom_input: TextInput,
}

impl SpellCheckModal {
    /// Creates a new interactive spellcheck modal for `misspelling`.
    pub fn new(misspelling: Misspelling, context_line: String, suggestions: Vec<String>) -> Self {
        let focused_btn = if suggestions.is_empty() {
            Some(2) // Default to [E]dit when no suggestions exist
        } else {
            None
        };
        let custom_input = TextInput::new(&misspelling.word);
        Self {
            misspelling,
            context_line,
            suggestions,
            selected_idx: 0,
            focused_btn,
            editing_custom: false,
            custom_input,
        }
    }

    /// Computes outer `(width, height)` for the modal frame.
    pub fn dialog_dimensions(&self, area: Rect) -> (u16, u16) {
        let max_w = area.width.clamp(54, 76);
        let list_rows = self.suggestions.len().clamp(1, 8) as u16;
        // top border + header + context + blank + list + blank + buttons + blank + footer + bottom border
        let h = (list_rows + 11).min(area.height.min(24)).max(12);
        (max_w, h)
    }

    fn selected_suggestion(&self) -> Option<String> {
        self.suggestions.get(self.selected_idx).cloned()
    }

    /// Handles keyboard input with modifiers and returns `Some(action)` when
    /// the user commits an action or closes the dialog.
    pub fn handle_key_with_modifiers(
        &mut self,
        code: KeyCode,
        modifiers: KeyModifiers,
    ) -> Option<SpellModalAction> {
        if self.editing_custom {
            match code {
                KeyCode::Esc => {
                    self.editing_custom = false;
                    return None;
                }
                KeyCode::Enter => {
                    let val = self.custom_input.as_string();
                    let trimmed = val.trim();
                    if !trimmed.is_empty() {
                        self.editing_custom = false;
                        return Some(SpellModalAction::Replace(trimmed.to_string()));
                    }
                    return None;
                }
                _ => {
                    self.custom_input.handle_key_with_modifiers(code, modifiers);
                    return None;
                }
            }
        }

        const BTN_COUNT: usize = 7;
        match code {
            KeyCode::Esc | KeyCode::Char('q') => Some(SpellModalAction::Close),
            KeyCode::Up | KeyCode::Char('k') => {
                if self.focused_btn.is_some() {
                    if !self.suggestions.is_empty() {
                        self.focused_btn = None;
                        self.selected_idx = self.suggestions.len().saturating_sub(1);
                    }
                } else if self.selected_idx > 0 {
                    self.selected_idx -= 1;
                }
                None
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if self.focused_btn.is_none() {
                    if self.selected_idx + 1 < self.suggestions.len() {
                        self.selected_idx += 1;
                    } else {
                        self.focused_btn = Some(0);
                    }
                }
                None
            }
            KeyCode::Tab => {
                self.focused_btn = match self.focused_btn {
                    None => Some(0),
                    Some(b) if b + 1 < BTN_COUNT => Some(b + 1),
                    _ => {
                        if self.suggestions.is_empty() {
                            Some(0)
                        } else {
                            None
                        }
                    }
                };
                None
            }
            KeyCode::BackTab => {
                self.focused_btn = match self.focused_btn {
                    None => Some(BTN_COUNT - 1),
                    Some(0) => {
                        if self.suggestions.is_empty() {
                            Some(BTN_COUNT - 1)
                        } else {
                            None
                        }
                    }
                    Some(b) => Some(b - 1),
                };
                None
            }
            KeyCode::Left => {
                if let Some(b) = self.focused_btn {
                    self.focused_btn = Some(if b == 0 { BTN_COUNT - 1 } else { b - 1 });
                }
                None
            }
            KeyCode::Right => {
                if let Some(b) = self.focused_btn {
                    self.focused_btn = Some((b + 1) % BTN_COUNT);
                }
                None
            }
            KeyCode::Char(c @ '1'..='8') => {
                let idx = (c as u8 - b'1') as usize;
                if let Some(s) = self.suggestions.get(idx).cloned() {
                    self.selected_idx = idx;
                    return Some(SpellModalAction::Replace(s));
                }
                None
            }
            KeyCode::Char('r') | KeyCode::Char('R') => {
                self.selected_suggestion().map(SpellModalAction::Replace)
            }
            KeyCode::Char('a') | KeyCode::Char('A') => {
                self.selected_suggestion().map(SpellModalAction::ReplaceAll)
            }
            KeyCode::Char('e') | KeyCode::Char('E') => {
                self.custom_input = TextInput::new(&self.misspelling.word);
                self.editing_custom = true;
                None
            }
            KeyCode::Char('i') | KeyCode::Char('I') => Some(SpellModalAction::IgnoreOnce),
            KeyCode::Char('g') | KeyCode::Char('G') => Some(SpellModalAction::IgnoreAll),
            KeyCode::Char('d') | KeyCode::Char('D') => Some(SpellModalAction::AddToDict),
            KeyCode::Enter => match self.focused_btn {
                None | Some(0) => self.selected_suggestion().map(SpellModalAction::Replace),
                Some(1) => self.selected_suggestion().map(SpellModalAction::ReplaceAll),
                Some(2) => {
                    self.custom_input = TextInput::new(&self.misspelling.word);
                    self.editing_custom = true;
                    None
                }
                Some(3) => Some(SpellModalAction::IgnoreOnce),
                Some(4) => Some(SpellModalAction::IgnoreAll),
                Some(5) => Some(SpellModalAction::AddToDict),
                Some(6) => Some(SpellModalAction::Close),
                _ => None,
            },
            _ => None,
        }
    }

    /// Handles keyboard input without modifiers.
    pub fn handle_key(&mut self, code: KeyCode) -> Option<SpellModalAction> {
        self.handle_key_with_modifiers(code, KeyModifiers::NONE)
    }

    /// Handles mouse clicks inside the modal (close `[X]`, suggestions, buttons).
    pub fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) -> Option<SpellModalAction> {
        if mouse.kind != MouseEventKind::Down(MouseButton::Left) {
            return None;
        }
        let (w, h) = self.dialog_dimensions(area);
        let layout = bashmenu_tui::active_modal_layout(bashmenu_tui::ModalLayoutKind::SpellCheck);
        let flags = bashmenu_tui::ModalEvalFlags::default();
        let geom = bashmenu_tui::solve_modal_in_area(area, w, h, &layout, &flags);
        if bashmenu_tui::is_window_close_button_clicked(geom.window_rect, mouse.row, mouse.column) {
            return Some(SpellModalAction::Close);
        }
        let inner = geom.inner_rect;
        let list_rect = geom.slot("spell-suggestions").unwrap_or_else(|| {
            Rect::new(
                inner.x,
                inner.y + 3,
                inner.width,
                inner.height.saturating_sub(6),
            )
        });
        let max_rows = (list_rect.height as usize).min(8);
        let list_h = self.suggestions.len().min(max_rows) as u16;
        if !self.editing_custom
            && mouse.row >= list_rect.y
            && mouse.row < list_rect.y + list_h
            && mouse.column >= list_rect.x
            && mouse.column < list_rect.x + list_rect.width
        {
            let idx = (mouse.row - list_rect.y) as usize;
            if let Some(s) = self.suggestions.get(idx).cloned() {
                self.selected_idx = idx;
                self.focused_btn = None;
                return Some(SpellModalAction::Replace(s));
            }
        }
        if let Some(btn_rect) = geom.slot("modal-buttons") {
            if mouse.row == btn_rect.y
                && mouse.column >= btn_rect.x
                && mouse.column < btn_rect.x + btn_rect.width
            {
                let rel_x = (mouse.column - btn_rect.x) as usize;
                let labels = button_labels();
                let mut cur_x = 0usize;
                for (idx, lbl) in labels.iter().enumerate() {
                    let lbl_w = lbl.chars().count();
                    let end_x = cur_x + lbl_w;
                    if end_x > btn_rect.width as usize {
                        break;
                    }
                    if rel_x >= cur_x && rel_x < end_x {
                        self.focused_btn = Some(idx);
                        return match idx {
                            0 => self.selected_suggestion().map(SpellModalAction::Replace),
                            1 => self.selected_suggestion().map(SpellModalAction::ReplaceAll),
                            2 => {
                                self.custom_input = TextInput::new(&self.misspelling.word);
                                self.editing_custom = true;
                                None
                            }
                            3 => Some(SpellModalAction::IgnoreOnce),
                            4 => Some(SpellModalAction::IgnoreAll),
                            5 => Some(SpellModalAction::AddToDict),
                            _ => Some(SpellModalAction::Close),
                        };
                    }
                    cur_x = end_x + 1;
                }
            }
        }
        None
    }

    /// Renders the modal frame, quoted context excerpt, suggestion list (or
    /// custom edit box), and action buttons with at least a 1-column horizontal
    /// margin on both sides.
    pub fn render(&self, area: Rect, styles: &ResolvedThemeStyles, buf: &mut Buffer) {
        let (w, h) = self.dialog_dimensions(area);
        let title = t!("bashedit.spell_modal_title");
        let layout = bashmenu_tui::active_modal_layout(bashmenu_tui::ModalLayoutKind::SpellCheck);
        let flags = bashmenu_tui::ModalEvalFlags::default();
        let geom = bashmenu_tui::render_modal_with_layout(
            area, w, h, &title, styles, buf, &layout, &flags,
        );
        let inner = geom.inner_rect;
        if inner.width < 12 || inner.height < 6 {
            return;
        }
        let word_rect = geom
            .slot("spell-word")
            .unwrap_or_else(|| Rect::new(inner.x, inner.y, inner.width, 1));
        let ctx_rect = geom
            .slot("spell-context")
            .unwrap_or_else(|| Rect::new(inner.x, inner.y + 1, inner.width, 2));
        let list_rect = geom.slot("spell-suggestions").unwrap_or_else(|| {
            Rect::new(
                inner.x,
                inner.y + 3,
                inner.width,
                inner.height.saturating_sub(6),
            )
        });
        let content_x = word_rect.x;
        let content_w = word_rect.width;

        // Row 0: Misspelled word + Line/Col
        let loc = format!(
            "Line {}, Col {}",
            self.misspelling.row + 1,
            self.misspelling.start_col + 1
        );
        let header_line = Line::from(vec![
            Span::styled("Word: ", styles.text),
            Span::styled(
                self.misspelling.word.clone(),
                if styles.toast_error != Color::Reset {
                    Style::default()
                        .fg(styles.toast_error)
                        .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
                } else {
                    styles
                        .text
                        .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
                },
            ),
            Span::styled(format!("  ({loc})"), styles.help_text),
        ]);
        buf.set_line(content_x, word_rect.y, &header_line, content_w);

        // Context excerpt with leading/trailing "..." ellipses
        let excerpt = format_context_excerpt(
            &self.context_line,
            self.misspelling.start_col,
            self.misspelling.end_col,
            ctx_rect.width as usize,
        );
        buf.set_string(ctx_rect.x, ctx_rect.y, &excerpt, styles.help_text);

        // Inline custom edit box OR suggestions list inside solved spell-suggestions slot
        let list_y = list_rect.y;
        let list_x = list_rect.x;
        let list_w = list_rect.width;
        if self.editing_custom {
            let prompt = "Edit word:";
            buf.set_string(list_x, list_y, prompt, styles.text);
            let field_w = list_w.saturating_sub(2) as usize;
            let scroll = self.custom_input.scroll_for_width(field_w.max(1));
            let text = self.custom_input.as_string();
            let chars: Vec<char> = text.chars().collect();
            let input_y = list_y + 1;
            let input_style = styles.input_box;
            buf.set_string(
                list_x,
                input_y,
                format!("[{:<width$}]", "", width = field_w),
                input_style,
            );
            for col in 0..field_w {
                let idx = scroll + col;
                let ch = chars.get(idx).copied().unwrap_or(' ');
                let is_cur = idx == self.custom_input.cursor;
                let cell_style = if is_cur {
                    ResolvedThemeStyles::cursor_style_for(input_style)
                } else {
                    input_style
                };
                buf[(list_x + 1 + col as u16, input_y)]
                    .set_char(ch)
                    .set_style(cell_style);
            }
            if list_rect.height >= 4 {
                buf.set_string(
                    list_x,
                    list_y + 3,
                    "Enter: Apply replacement | Esc: Back to suggestions",
                    styles.help_text,
                );
            }
        } else if self.suggestions.is_empty() {
            let none_msg = t!("bashedit.spell_no_suggestions");
            buf.set_string(list_x, list_y, &none_msg, styles.help_text);
        } else {
            let max_rows = (list_rect.height as usize).min(8);
            for (idx, sug) in self.suggestions.iter().take(max_rows).enumerate() {
                let y = list_y + idx as u16;
                let is_sel = self.focused_btn.is_none() && idx == self.selected_idx;
                let style = if is_sel {
                    styles.highlight.add_modifier(Modifier::BOLD)
                } else {
                    styles.text
                };
                let prefix = if is_sel { "> " } else { "  " };
                let row_txt = format!("{prefix}{}. {sug}", idx + 1);
                let truncated: String = row_txt.chars().take(list_w as usize).collect();
                let padded = format!("{truncated:<width$}", width = list_w as usize);
                buf.set_string(list_x, y, &padded, style);
            }
        }

        // Action button row inside solved modal-buttons slot
        if let Some(btn_rect) = geom.slot("modal-buttons") {
            let labels = button_labels();
            let mut bx = btn_rect.x;
            let max_bx = btn_rect.x + btn_rect.width;
            for (idx, lbl) in labels.iter().enumerate() {
                let lbl_w = lbl.chars().count() as u16;
                if bx + lbl_w > max_bx {
                    break;
                }
                let bstyle = if !self.editing_custom && self.focused_btn == Some(idx) {
                    styles.highlight.add_modifier(Modifier::BOLD)
                } else {
                    styles.text
                };
                buf.set_string(bx, btn_rect.y, lbl, bstyle);
                bx += lbl_w + 1;
            }
        }

        // Footer hint inside solved modal-footer slot
        if let Some(foot_rect) = geom.slot("modal-footer") {
            let hint: String = t!("bashedit.spell_modal_hint")
                .chars()
                .take(foot_rect.width as usize)
                .collect();
            buf.set_string(foot_rect.x, foot_rect.y, &hint, styles.help_text);
        }
    }
}

fn button_labels() -> [&'static str; 7] {
    [
        "[R]eplace",
        "[A]ll",
        "[E]dit",
        "[I]gnore",
        "I[g]nore All",
        "[D]ict+",
        "[Esc]",
    ]
}

/// Formats a quoted context excerpt centered around `start_col..end_col`,
/// prepending `...` when text precedes the window and appending `...` when
/// text continues past the window.
pub fn format_context_excerpt(
    line: &str,
    start_col: usize,
    end_col: usize,
    max_w: usize,
) -> String {
    if max_w < 4 {
        return "\"\"".to_string();
    }
    let chars: Vec<char> = line.chars().collect();
    // Trim leading/trailing whitespace while tracking offset so word columns stay accurate
    let lead_ws = chars.iter().take_while(|c| c.is_whitespace()).count();
    let trail_ws = chars.iter().rev().take_while(|c| c.is_whitespace()).count();
    let trimmed_end = chars.len().saturating_sub(trail_ws);
    if lead_ws >= trimmed_end {
        return "\"\"".to_string();
    }
    let slice = &chars[lead_ws..trimmed_end];
    let n = slice.len();
    let inner_budget = max_w.saturating_sub(2); // reserve 2 chars for surrounding quotes

    if n <= inner_budget {
        let s: String = slice.iter().collect();
        return format!("\"{s}\"");
    }

    let rel_start = start_col.saturating_sub(lead_ws).min(n);
    let rel_end = end_col.saturating_sub(lead_ws).min(n).max(rel_start);
    let mid = (rel_start + rel_end) / 2;

    // Initial centered window
    let mut win_start = mid.saturating_sub(inner_budget / 2);
    let win_end = (win_start + inner_budget).min(n);
    if win_end - win_start < inner_budget {
        win_start = win_end.saturating_sub(inner_budget);
    }

    // Reserve space for leading/trailing "..." ellipses when text extends beyond the window
    let has_left = win_start > 0;
    let has_right = win_end < n;
    let left_ell = if has_left { 3 } else { 0 };
    let right_ell = if has_right { 3 } else { 0 };
    let text_budget = inner_budget.saturating_sub(left_ell + right_ell);

    if text_budget == 0 {
        return "\"...\"".to_string();
    }

    // Re-center the tighter text window around the misspelled word
    let mut t_start = if !has_left {
        0
    } else if !has_right {
        n.saturating_sub(text_budget)
    } else {
        mid.saturating_sub(text_budget / 2)
    };
    let mut t_end = (t_start + text_budget).min(n);
    if t_end - t_start < text_budget {
        t_start = t_end.saturating_sub(text_budget);
    }
    // Ensure the misspelled word start is visible whenever possible
    if rel_start < t_start {
        t_start = rel_start;
        t_end = (t_start + text_budget).min(n);
    }

    let body: String = slice[t_start..t_end].iter().collect();
    let prefix = if t_start > 0 { "..." } else { "" };
    let suffix = if t_end < n { "..." } else { "" };
    format!("\"{prefix}{body}{suffix}\"")
}

/// Checks whether `char_col` falls within any sorted `(start, end)` span.
pub fn is_col_in_spans(spans: &[(usize, usize)], char_col: usize) -> bool {
    spans.iter().any(|&(s, e)| char_col >= s && char_col < e)
}

/// Replaces a single `(row, start_col..end_col)` word range on `lines[row]`.
pub fn replace_span_in_line(
    line: &str,
    start_col: usize,
    end_col: usize,
    replacement: &str,
) -> String {
    let chars: Vec<char> = line.chars().collect();
    let s = start_col.min(chars.len());
    let e = end_col.min(chars.len()).max(s);
    let mut out = String::with_capacity(line.len() + replacement.len());
    for &c in &chars[..s] {
        out.push(c);
    }
    out.push_str(replacement);
    for &c in &chars[e..] {
        out.push(c);
    }
    out
}

/// Replaces all prose occurrences of `target_word` (case-insensitive) across
/// `lines`, preserving each occurrence's capitalization style. Returns count.
pub fn replace_all_prose_occurrences(
    lines: &mut [String],
    target_word: &str,
    replacement: &str,
) -> usize {
    let fenced = compute_fenced_code_flags(lines);
    let target_lower = target_word.to_ascii_lowercase();
    let mut replaced = 0usize;
    for (idx, line) in lines.iter_mut().enumerate() {
        if fenced[idx] || is_fence_delimiter(line) {
            continue;
        }
        let matches: Vec<(usize, usize, String)> = tokenize_prose_words(line)
            .into_iter()
            .filter(|(_, _, w)| w.to_ascii_lowercase() == target_lower)
            .collect();
        if matches.is_empty() {
            continue;
        }
        // Apply right-to-left so earlier indices stay valid
        let mut updated = line.clone();
        for (s, e, orig) in matches.into_iter().rev() {
            let cased = match_casing(&orig, replacement);
            updated = replace_span_in_line(&updated, s, e, &cased);
            replaced += 1;
        }
        *line = updated;
    }
    replaced
}

/// Returns a human-readable relative or full path label for `dictionary.txt`.
pub fn format_dict_path(path: Option<&Path>) -> String {
    path.map(|p| p.display().to_string())
        .unwrap_or_else(|| "dictionary.txt".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_spell_checker_loads_bundled_dict_and_suggests_with_casing() {
        let sc = SpellChecker::load_with_user_dict(None);
        assert!(sc.is_correct("hello"));
        assert!(sc.is_correct("bashedit"));
        assert!(sc.is_correct("don't"));
        assert!(sc.is_correct("user's"));
        assert!(sc.is_correct("well-known"));
        assert!(!sc.is_correct("helooo"));
        assert!(!sc.is_correct("teh"));

        let sugs_lower = sc.suggest("teh", 5);
        assert!(
            sugs_lower.iter().any(|s| s == "the"),
            "expected 'the' in suggestions for 'teh': {sugs_lower:?}"
        );

        let sugs_title = sc.suggest("Teh", 5);
        assert!(
            sugs_title.iter().any(|s| s == "The"),
            "expected title-cased 'The' in suggestions for 'Teh': {sugs_title:?}"
        );

        let sugs_upper = sc.suggest("TEH", 5);
        assert!(
            sugs_upper.iter().any(|s| s == "THE"),
            "expected UPPER-CASED 'THE' in suggestions for 'TEH': {sugs_upper:?}"
        );
    }

    #[test]
    fn test_tokenizer_skips_code_urls_macros_bbcode_and_identifiers() {
        let sc = SpellChecker::load_with_user_dict(None);
        let line = "Check https://exampel.com/foo `badword` {layout_file} [b]good[/b] snake_bad camelBad TUI 0xFF assets/badimg.png teh";
        let spans = sc.find_misspelled_spans_in_line(line, false);
        assert_eq!(spans.len(), 1, "only 'teh' should be flagged: {spans:?}");
        let chars: Vec<char> = line.chars().collect();
        let flagged: String = chars[spans[0].0..spans[0].1].iter().collect();
        assert_eq!(flagged, "teh");

        // Fenced code blocks are skipped completely
        let doc = vec![
            "```rust".to_string(),
            "let teh = mispelled;".to_string(),
            "```".to_string(),
            "Normal teh prose.".to_string(),
        ];
        let fenced = compute_fenced_code_flags(&doc);
        assert_eq!(fenced, vec![true, true, true, false]);
        assert!(sc
            .find_misspelled_spans_in_line(&doc[1], fenced[1])
            .is_empty());
        assert_eq!(
            sc.find_misspelled_spans_in_line(&doc[3], fenced[3]).len(),
            1
        );
    }

    #[test]
    fn test_personal_dictionary_persistence_and_replace_all() {
        let tmp_dir = std::env::temp_dir().join(format!("bashedit_spell_{}", std::process::id()));
        let _ = fs::create_dir_all(&tmp_dir);
        let dict_path = tmp_dir.join("dictionary.txt");

        let mut sc = SpellChecker::load_with_user_dict(Some(dict_path.clone()));
        assert!(!sc.is_correct("flurbnax"));
        sc.add_to_user_dict("Flurbnax").expect("persist word");
        assert!(sc.is_correct("flurbnax"));

        // Reload in a fresh SpellChecker to confirm persistence
        let sc2 = SpellChecker::load_with_user_dict(Some(dict_path));
        assert!(sc2.is_correct("flurbnax"));

        // Replace all preserves casing and skips fenced code blocks
        let mut lines = vec![
            "Teh quick teh fox".to_string(),
            "```".to_string(),
            "teh inside code".to_string(),
            "```".to_string(),
        ];
        let count = replace_all_prose_occurrences(&mut lines, "teh", "the");
        assert_eq!(count, 2);
        assert_eq!(lines[0], "The quick the fox");
        assert_eq!(lines[2], "teh inside code");

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_spell_check_modal_key_actions() {
        let m = Misspelling {
            row: 0,
            start_col: 0,
            end_col: 3,
            word: "teh".to_string(),
        };
        let mut modal = SpellCheckModal::new(
            m,
            "teh quick brown fox".to_string(),
            vec!["the".to_string(), "ten".to_string()],
        );
        assert_eq!(
            modal.handle_key(KeyCode::Char('1')),
            Some(SpellModalAction::Replace("the".to_string()))
        );
        assert_eq!(
            modal.handle_key(KeyCode::Char('2')),
            Some(SpellModalAction::Replace("ten".to_string()))
        );
        assert_eq!(
            modal.handle_key(KeyCode::Char('a')),
            Some(SpellModalAction::ReplaceAll("ten".to_string()))
        );
        assert_eq!(
            modal.handle_key(KeyCode::Char('i')),
            Some(SpellModalAction::IgnoreOnce)
        );
        assert_eq!(
            modal.handle_key(KeyCode::Char('g')),
            Some(SpellModalAction::IgnoreAll)
        );
        assert_eq!(
            modal.handle_key(KeyCode::Char('d')),
            Some(SpellModalAction::AddToDict)
        );
        assert_eq!(
            modal.handle_key(KeyCode::Esc),
            Some(SpellModalAction::Close)
        );

        // [E]dit mode lets user type a custom replacement word
        assert_eq!(modal.handle_key(KeyCode::Char('e')), None);
        assert!(modal.editing_custom);
        modal.handle_key(KeyCode::Backspace);
        modal.handle_key(KeyCode::Backspace);
        modal.handle_key(KeyCode::Backspace);
        for ch in "that".chars() {
            modal.handle_key(KeyCode::Char(ch));
        }
        assert_eq!(
            modal.handle_key(KeyCode::Enter),
            Some(SpellModalAction::Replace("that".to_string()))
        );
        assert!(!modal.editing_custom);
    }

    #[test]
    fn test_format_context_excerpt_quotes_and_ellipses() {
        // 1. Short line fits completely -> quotes only, no ellipses
        let short = format_context_excerpt("The quick teh fox", 10, 13, 40);
        assert_eq!(short, "\"The quick teh fox\"");

        // 2. Long line, word near start -> trailing "..." on right only
        let long_line = "teh quick brown fox jumps over the lazy sleeping dog in the meadow";
        let near_start = format_context_excerpt(long_line, 0, 3, 25);
        assert!(near_start.starts_with("\"teh"), "got: {near_start}");
        assert!(near_start.ends_with("...\""), "got: {near_start}");
        assert!(!near_start.starts_with("\"..."), "got: {near_start}");

        // 3. Long line, word in middle -> "..." on BOTH left and right
        let mid_idx = long_line.find("jumps").unwrap();
        let in_mid = format_context_excerpt(long_line, mid_idx, mid_idx + 5, 25);
        assert!(in_mid.starts_with("\"..."), "got: {in_mid}");
        assert!(in_mid.ends_with("...\""), "got: {in_mid}");
        assert!(in_mid.contains("jumps"), "got: {in_mid}");

        // 4. Long line, word at end -> leading "..." on left only
        let end_idx = long_line.find("meadow").unwrap();
        let at_end = format_context_excerpt(long_line, end_idx, end_idx + 6, 25);
        assert!(at_end.starts_with("\"..."), "got: {at_end}");
        assert!(at_end.ends_with("meadow\""), "got: {at_end}");
        assert!(!at_end.ends_with("...\""), "got: {at_end}");
    }

    #[test]
    fn test_spell_check_modal_mouse_clicks_match_html_layout_slots() {
        let m = Misspelling {
            row: 0,
            start_col: 0,
            end_col: 3,
            word: "teh".to_string(),
        };
        let mut modal = SpellCheckModal::new(
            m,
            "teh quick brown fox".to_string(),
            vec!["the".to_string(), "ten".to_string()],
        );
        let area = Rect::new(0, 0, 100, 30);
        let (w, h) = modal.dialog_dimensions(area);
        let layout = bashmenu_tui::active_modal_layout(bashmenu_tui::ModalLayoutKind::SpellCheck);
        let flags = bashmenu_tui::ModalEvalFlags::default();
        let geom = bashmenu_tui::solve_modal_in_area(area, w, h, &layout, &flags);

        let click = |col: u16, row: u16| MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: col,
            row,
            modifiers: KeyModifiers::NONE,
        };

        // Clicking suggestion row 1 selects "ten"
        let list_rect = geom.slot("spell-suggestions").expect("spell-suggestions");
        assert_eq!(
            modal.handle_mouse(click(list_rect.x + 2, list_rect.y + 1), area),
            Some(SpellModalAction::Replace("ten".to_string()))
        );

        // Clicking [R]eplace on solved modal-buttons slot replaces with selected suggestion
        let btn_rect = geom.slot("modal-buttons").expect("modal-buttons");
        assert_eq!(
            modal.handle_mouse(click(btn_rect.x + 1, btn_rect.y), area),
            Some(SpellModalAction::Replace("ten".to_string()))
        );

        // Clicking [I]gnore button on solved modal-buttons slot triggers IgnoreOnce
        let labels = button_labels();
        let ignore_offset: usize = labels[..3].iter().map(|l| l.chars().count() + 1).sum();
        assert_eq!(
            modal.handle_mouse(
                click(btn_rect.x + ignore_offset as u16 + 1, btn_rect.y),
                area
            ),
            Some(SpellModalAction::IgnoreOnce)
        );

        // Clicking outside horizontal bounds on button row is ignored
        assert_eq!(modal.handle_mouse(click(0, btn_rect.y), area), None);
    }
}

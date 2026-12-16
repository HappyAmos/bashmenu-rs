//! Built-in popup modal calculator (`{calculator}` / `bm --calc`).
//!
//! Supports **Standard** (order-of-operations floating-point math, parentheses,
//! memory `MC`/`MR`/`M+`/`M-`, and a 4-line paper tape) and **Programmer**
//! (64-bit integer math with live simultaneous `HEX`/`DEC`/`OCT`/`BIN`
//! readouts and bitwise operators `&`, `|`, `^`, `~`, `<<`, `>>`) modes.
//!
//! Layout-driven via `defaults/layouts/modal-calculator.html`
//! ([`crate::ModalLayoutKind::Calculator`]) and operable 100% via a dedicated
//! numpad, standard keyboard, or mouse/touchpad.

use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;

use super::converter::{
    convert_unit, decode_text, encode_text_all, simplify_ratio, solve_ratio, ConvertCategory,
    TextEncodingMode,
};
use crate::style::ResolvedThemeStyles;

/// Operating mode of [`CalculatorModal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalcMode {
    /// Standard floating-point desk calculator with order of operations.
    Standard,
    /// 64-bit integer programmer calculator with live base conversions.
    Programmer,
    /// Unit & text-encoding converter (Text/Hex/Bin/Oct/Dec/Base64 + units).
    Convert,
}

/// Active selector row in [`CalcMode::Convert`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConvertFocus {
    Category,
    FromOrTextMode,
    ToUnit,
}

/// Active numeric input base in [`CalcMode::Programmer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalcBase {
    /// Base 16 (`0-9`, `A-F`).
    Hex,
    /// Base 10 (`0-9`).
    Dec,
    /// Base 8 (`0-7`).
    Oct,
    /// Base 2 (`0-1`).
    Bin,
}

impl CalcBase {
    /// Radix value for this base.
    pub const fn radix(self) -> u32 {
        match self {
            Self::Hex => 16,
            Self::Dec => 10,
            Self::Oct => 8,
            Self::Bin => 2,
        }
    }

    /// Short uppercase label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Hex => "HEX",
            Self::Dec => "DEC",
            Self::Oct => "OCT",
            Self::Bin => "BIN",
        }
    }

    /// Returns `true` if `ch` is a valid digit in this base.
    pub fn accepts_digit(self, ch: char) -> bool {
        ch.is_digit(self.radix())
    }

    /// Returns the next base in cycle order (`Hex -> Dec -> Oct -> Bin -> Hex`).
    pub const fn next(self) -> Self {
        match self {
            Self::Hex => Self::Dec,
            Self::Dec => Self::Oct,
            Self::Oct => Self::Bin,
            Self::Bin => Self::Hex,
        }
    }

    /// Returns the previous base in cycle order (`Hex -> Bin -> Oct -> Dec -> Hex`).
    pub const fn prev(self) -> Self {
        match self {
            Self::Hex => Self::Bin,
            Self::Dec => Self::Hex,
            Self::Oct => Self::Dec,
            Self::Bin => Self::Oct,
        }
    }
}

/// Logical key on the calculator keypad.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CalcKey {
    Digit(char),
    Dot,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    LParen,
    RParen,
    Negate,
    Equals,
    Backspace,
    AllClear,
    MemClear,
    MemRecall,
    MemAdd,
    MemSub,
    Copy,
    ToggleFraction,
    BitAnd,
    BitOr,
    BitXor,
    BitNot,
    Shl,
    Shr,
    SetBase(CalcBase),
}

impl CalcKey {
    fn label(self) -> &'static str {
        match self {
            Self::Digit('0') => "0",
            Self::Digit('1') => "1",
            Self::Digit('2') => "2",
            Self::Digit('3') => "3",
            Self::Digit('4') => "4",
            Self::Digit('5') => "5",
            Self::Digit('6') => "6",
            Self::Digit('7') => "7",
            Self::Digit('8') => "8",
            Self::Digit('9') => "9",
            Self::Digit('A') => "A",
            Self::Digit('B') => "B",
            Self::Digit('C') => "C",
            Self::Digit('D') => "D",
            Self::Digit('E') => "E",
            Self::Digit('F') => "F",
            Self::Digit(_) => "?",
            Self::Dot => ".",
            Self::Add => "+",
            Self::Sub => "-",
            Self::Mul => "*",
            Self::Div => "/",
            Self::Mod => "%",
            Self::LParen => "(",
            Self::RParen => ")",
            Self::Negate => "+/-",
            Self::Equals => "=",
            Self::Backspace => "BS",
            Self::AllClear => "AC",
            Self::MemClear => "MC",
            Self::MemRecall => "MR",
            Self::MemAdd => "M+",
            Self::MemSub => "M-",
            Self::Copy => "CP",
            Self::ToggleFraction => "X/Y",
            Self::BitAnd => "&",
            Self::BitOr => "|",
            Self::BitXor => "^",
            Self::BitNot => "~",
            Self::Shl => "<<",
            Self::Shr => ">>",
            Self::SetBase(b) => b.label(),
        }
    }
}

/// Resulting user action from [`CalculatorModal`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CalculatorAction {
    /// Keep the modal open.
    None,
    /// Copy the formatted result string to the system clipboard.
    Copy(String),
    /// Close the calculator modal.
    Close,
}

/// One entry in the Standard-mode paper tape.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TapeEntry {
    expr: String,
    result: String,
}

/// Standard mode keypad grid (7 rows x 4 columns).
const STD_GRID: [[CalcKey; 4]; 7] = [
    [
        CalcKey::MemClear,
        CalcKey::MemRecall,
        CalcKey::MemAdd,
        CalcKey::MemSub,
    ],
    [
        CalcKey::AllClear,
        CalcKey::Backspace,
        CalcKey::LParen,
        CalcKey::RParen,
    ],
    [
        CalcKey::Digit('7'),
        CalcKey::Digit('8'),
        CalcKey::Digit('9'),
        CalcKey::Div,
    ],
    [
        CalcKey::Digit('4'),
        CalcKey::Digit('5'),
        CalcKey::Digit('6'),
        CalcKey::Mul,
    ],
    [
        CalcKey::Digit('1'),
        CalcKey::Digit('2'),
        CalcKey::Digit('3'),
        CalcKey::Sub,
    ],
    [
        CalcKey::Negate,
        CalcKey::Digit('0'),
        CalcKey::Dot,
        CalcKey::Add,
    ],
    [
        CalcKey::Mod,
        CalcKey::ToggleFraction,
        CalcKey::Copy,
        CalcKey::Equals,
    ],
];

/// Programmer mode keypad grid (7 rows x 5 columns).
const PROG_GRID: [[CalcKey; 5]; 7] = [
    [
        CalcKey::SetBase(CalcBase::Hex),
        CalcKey::SetBase(CalcBase::Dec),
        CalcKey::SetBase(CalcBase::Oct),
        CalcKey::SetBase(CalcBase::Bin),
        CalcKey::AllClear,
    ],
    [
        CalcKey::Digit('A'),
        CalcKey::Digit('B'),
        CalcKey::Digit('C'),
        CalcKey::Digit('D'),
        CalcKey::Backspace,
    ],
    [
        CalcKey::Digit('E'),
        CalcKey::Digit('F'),
        CalcKey::LParen,
        CalcKey::RParen,
        CalcKey::Div,
    ],
    [
        CalcKey::Digit('7'),
        CalcKey::Digit('8'),
        CalcKey::Digit('9'),
        CalcKey::Shl,
        CalcKey::Mul,
    ],
    [
        CalcKey::Digit('4'),
        CalcKey::Digit('5'),
        CalcKey::Digit('6'),
        CalcKey::Shr,
        CalcKey::Sub,
    ],
    [
        CalcKey::Digit('1'),
        CalcKey::Digit('2'),
        CalcKey::Digit('3'),
        CalcKey::BitAnd,
        CalcKey::Add,
    ],
    [
        CalcKey::BitNot,
        CalcKey::Digit('0'),
        CalcKey::BitXor,
        CalcKey::BitOr,
        CalcKey::Equals,
    ],
];

/// Converter mode compact numpad grid (4 rows x 4 columns) for unit & ratio categories.
const CONV_GRID: [[CalcKey; 4]; 4] = [
    [
        CalcKey::Digit('7'),
        CalcKey::Digit('8'),
        CalcKey::Digit('9'),
        CalcKey::Backspace,
    ],
    [
        CalcKey::Digit('4'),
        CalcKey::Digit('5'),
        CalcKey::Digit('6'),
        CalcKey::AllClear,
    ],
    [
        CalcKey::Digit('1'),
        CalcKey::Digit('2'),
        CalcKey::Digit('3'),
        CalcKey::Div,
    ],
    [
        CalcKey::Digit('0'),
        CalcKey::Dot,
        CalcKey::Copy,
        CalcKey::Equals,
    ],
];

/// Duration of the brief visual highlight flash when a keypad button is pressed.
const KEY_FLASH_DURATION: Duration = Duration::from_millis(50);

/// Built-in popup modal calculator supporting Standard, Programmer, and Convert modes.
#[derive(Debug, Clone)]
pub struct CalculatorModal {
    /// Dialog title shown in the border.
    pub title: String,
    /// Current calculator mode (`Standard`, `Programmer`, or `Convert`).
    pub mode: CalcMode,
    /// Active numeric input base when in `Programmer` mode.
    pub base: CalcBase,
    /// Current expression string being edited.
    pub expr: String,
    /// Last evaluated result (floating point) in Standard mode.
    pub std_value: f64,
    /// Last evaluated result (64-bit integer) in Programmer mode.
    pub prog_value: i64,
    /// Stored memory register (Standard mode).
    pub memory: f64,
    /// Whether `memory` holds a non-zero stored value.
    pub has_memory: bool,
    /// Whether the display currently shows a freshly evaluated result.
    just_evaluated: bool,
    /// Optional error message shown on the expression line.
    pub error: Option<String>,
    /// Optional transient status message (e.g., `"Copied to clipboard"`).
    pub status: Option<String>,
    /// Most recent calculations for Standard mode paper tape.
    tape: Vec<TapeEntry>,
    /// Last pressed button + timestamp for brief tactile visual highlight flash.
    last_key: Option<(CalcKey, Instant)>,
    /// Arrow-key keypad focus cursor `(row, col)` when navigating with arrows.
    focus: Option<(usize, usize)>,
    /// Last binary `(operator, rhs)` pair for repeated `Enter`/`=` evaluation.
    last_repeat: Option<(String, String)>,
    /// Whether the Standard-mode result is currently displayed as a mixed fraction (`X/Y`).
    pub show_fraction: bool,
    /// Active category in [`CalcMode::Convert`].
    pub conv_category: ConvertCategory,
    /// Active text encoding direction when `conv_category == ConvertCategory::Text`.
    pub conv_text_mode: TextEncodingMode,
    /// Selected "From" unit index for numeric converter categories.
    pub conv_from_idx: usize,
    /// Selected "To" unit index for numeric converter categories.
    pub conv_to_idx: usize,
    /// User input string in [`CalcMode::Convert`].
    pub conv_input: String,
    /// Active row focus in [`CalcMode::Convert`] (`Up`/`Down` moves, `Left`/`Right` cycles).
    conv_focus: ConvertFocus,
    /// Which Text-to-Enc output row (0=HEX..4=B64) is selected for `Ctrl+C`.
    conv_text_copy_idx: usize,
    /// Four proportion fields `[A, B, C, D]` for `ConvertCategory::Ratio` (`A : B = C : D`).
    pub ratio_fields: [String; 4],
    /// Active ratio field index (`0=A, 1=B, 2=C, 3=D`) when editing in `Ratio` mode.
    pub ratio_active_idx: usize,
    /// Footer help string.
    footer_hint: String,
}

impl CalculatorModal {
    /// Creates a new calculator modal in [`CalcMode::Standard`].
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            mode: CalcMode::Standard,
            base: CalcBase::Dec,
            expr: String::new(),
            std_value: 0.0,
            prog_value: 0,
            memory: 0.0,
            has_memory: false,
            just_evaluated: false,
            error: None,
            status: None,
            tape: Vec::new(),
            last_key: None,
            focus: None,
            last_repeat: None,
            show_fraction: false,
            conv_category: ConvertCategory::Text,
            conv_text_mode: TextEncodingMode::TextToEnc,
            conv_from_idx: 0,
            conv_to_idx: 0,
            conv_input: String::new(),
            conv_focus: ConvertFocus::Category,
            conv_text_copy_idx: 0,
            ratio_fields: [String::new(), String::new(), String::new(), String::new()],
            ratio_active_idx: 0,
            footer_hint: "Tab:Mode  Space:Key  Del:Clr  ^C:Copy  Esc:Exit".to_string(),
        }
    }

    /// Returns `true` if a pressed-key flash highlight is currently active.
    pub fn has_active_flash(&self) -> bool {
        self.last_key.is_some()
    }

    /// Expires the pressed-key highlight flash once `KEY_FLASH_DURATION` has
    /// elapsed. Returns `true` when the flash just expired (caller should redraw).
    pub fn tick_flash(&mut self) -> bool {
        if let Some((_, at)) = self.last_key {
            if at.elapsed() >= KEY_FLASH_DURATION {
                self.last_key = None;
                return true;
            }
        }
        false
    }

    /// Overrides the footer hint line (e.g., with a localized string).
    pub fn with_footer(mut self, footer: impl Into<String>) -> Self {
        self.footer_hint = footer.into();
        self
    }

    /// Returns the centered dialog rectangle inside `area`.
    pub fn dialog_rect(&self, area: Rect) -> Rect {
        let layout = crate::active_modal_layout(crate::ModalLayoutKind::Calculator);
        let flags = crate::ModalEvalFlags::default();
        super::frame::solve_modal_in_area(area, 56, 25, &layout, &flags).window_rect
    }

    /// Returns the formatted display string for the current result.
    pub fn formatted_result(&self) -> String {
        match self.mode {
            CalcMode::Standard => {
                if self.show_fraction {
                    format_as_mixed_fraction(self.std_value)
                        .unwrap_or_else(|| format_f64(self.std_value))
                } else {
                    format_f64(self.std_value)
                }
            }
            CalcMode::Programmer => format_int_in_base(self.prog_value, self.base),
            CalcMode::Convert => self.convert_primary_output().unwrap_or_default(),
        }
    }

    /// Sets the active calculator mode directly.
    pub fn set_mode(&mut self, target: CalcMode) {
        if self.mode == target {
            return;
        }
        self.error = None;
        self.status = None;
        self.last_key = None;
        self.focus = None;
        self.last_repeat = None;
        match (self.mode, target) {
            (CalcMode::Standard, CalcMode::Programmer) => {
                self.prog_value = self.std_value.trunc() as i64;
                self.expr.clear();
                self.just_evaluated = true;
            }
            (CalcMode::Programmer, CalcMode::Standard) => {
                self.std_value = self.prog_value as f64;
                self.expr.clear();
                self.just_evaluated = true;
            }
            _ => {}
        }
        self.mode = target;
    }

    /// Cycles calculator mode forward (`Standard -> Programmer -> Convert -> Standard`).
    pub fn toggle_mode(&mut self) {
        let next = match self.mode {
            CalcMode::Standard => CalcMode::Programmer,
            CalcMode::Programmer => CalcMode::Convert,
            CalcMode::Convert => CalcMode::Standard,
        };
        self.set_mode(next);
    }

    /// Cycles calculator mode backward (`Standard -> Convert -> Programmer -> Standard`).
    pub fn toggle_mode_prev(&mut self) {
        let prev = match self.mode {
            CalcMode::Standard => CalcMode::Convert,
            CalcMode::Programmer => CalcMode::Standard,
            CalcMode::Convert => CalcMode::Programmer,
        };
        self.set_mode(prev);
    }

    /// Switches the active converter category and loads its default unit pair.
    pub fn set_convert_category(&mut self, cat: ConvertCategory) {
        self.conv_category = cat;
        let (f, t) = cat.default_unit_pair();
        self.conv_from_idx = f;
        self.conv_to_idx = t;
        self.conv_focus = ConvertFocus::Category;
        self.error = None;
        self.status = None;
        if cat != ConvertCategory::Text && eval_standard(self.conv_input.trim()).is_err() {
            self.conv_input.clear();
        }
    }

    /// Swaps `From` and `To` units in numeric converter categories.
    pub fn swap_convert_units(&mut self) {
        if self.conv_category != ConvertCategory::Text {
            std::mem::swap(&mut self.conv_from_idx, &mut self.conv_to_idx);
            self.error = None;
            self.status = None;
        }
    }

    /// Computes the primary converted output string for the active converter state.
    pub fn convert_primary_output(&self) -> Result<String, &'static str> {
        if self.conv_category == ConvertCategory::Text {
            return match self.conv_text_mode {
                TextEncodingMode::TextToEnc => {
                    let enc = encode_text_all(&self.conv_input);
                    Ok(match self.conv_text_copy_idx {
                        0 => enc.hex,
                        1 => enc.bin,
                        2 => enc.oct,
                        3 => enc.dec,
                        _ => enc.base64,
                    })
                }
                mode => decode_text(mode, &self.conv_input),
            };
        }
        if self.conv_category == ConvertCategory::Ratio {
            let parsed = self.parse_ratio_fields()?;
            let sol = solve_ratio(parsed[0], parsed[1], parsed[2], parsed[3])?;
            return Ok(format_f64(sol.value));
        }
        let trimmed = self.conv_input.trim();
        if trimmed.is_empty() {
            return Ok("0".to_string());
        }
        let val = eval_standard(trimmed)?;
        let out = convert_unit(
            self.conv_category,
            val,
            self.conv_from_idx,
            self.conv_to_idx,
        )
        .ok_or("Invalid unit")?;
        Ok(format_f64(out))
    }

    fn parse_ratio_fields(&self) -> Result<[Option<f64>; 4], &'static str> {
        let mut out = [None; 4];
        for (i, s) in self.ratio_fields.iter().enumerate() {
            let t = s.trim();
            if !t.is_empty() {
                out[i] = Some(eval_standard(t)?);
            }
        }
        Ok(out)
    }

    fn grid_dims(&self) -> (usize, usize) {
        match self.mode {
            CalcMode::Standard => (STD_GRID.len(), 4),
            CalcMode::Programmer => (PROG_GRID.len(), 5),
            CalcMode::Convert => (CONV_GRID.len(), 4),
        }
    }

    fn key_at(&self, row: usize, col: usize) -> Option<CalcKey> {
        match self.mode {
            CalcMode::Standard => STD_GRID.get(row).and_then(|r| r.get(col)).copied(),
            CalcMode::Programmer => PROG_GRID.get(row).and_then(|r| r.get(col)).copied(),
            CalcMode::Convert => CONV_GRID.get(row).and_then(|r| r.get(col)).copied(),
        }
    }

    fn move_focus(&mut self, dr: isize, dc: isize) {
        let (rows, cols) = self.grid_dims();
        let (r, c) = match self.focus {
            Some((r, c)) => (r, c),
            None => match self.mode {
                // Start near '7' (row 2, col 0) in Standard or 'HEX' (row 0, col 0) in Programmer
                CalcMode::Standard => {
                    self.focus = Some((2, 0));
                    return;
                }
                CalcMode::Programmer | CalcMode::Convert => {
                    self.focus = Some((0, 0));
                    return;
                }
            },
        };
        let nr = ((r as isize + dr).rem_euclid(rows as isize)) as usize;
        let nc = ((c as isize + dc).rem_euclid(cols as isize)) as usize;
        self.focus = Some((nr, nc));
    }

    /// Handles a keyboard event (numpad, top-row digits, arrows, operators, shortcuts).
    pub fn handle_key(&mut self, code: KeyCode, modifiers: KeyModifiers) -> CalculatorAction {
        if modifiers.contains(KeyModifiers::CONTROL) {
            match code {
                KeyCode::Char('c') | KeyCode::Char('C') => {
                    return self.trigger_copy();
                }
                KeyCode::Char('q') | KeyCode::Char('Q') => return CalculatorAction::Close,
                _ => {}
            }
        }

        if code == KeyCode::Esc {
            return CalculatorAction::Close;
        }
        if code == KeyCode::Tab {
            self.toggle_mode();
            return CalculatorAction::None;
        }
        if code == KeyCode::BackTab {
            self.toggle_mode_prev();
            return CalculatorAction::None;
        }

        if self.mode == CalcMode::Convert {
            return self.handle_convert_key(code, modifiers);
        }

        if modifiers.contains(KeyModifiers::ALT) && self.mode == CalcMode::Programmer {
            match code {
                KeyCode::Char('h') | KeyCode::Char('H') => {
                    return self.press_key(CalcKey::SetBase(CalcBase::Hex));
                }
                KeyCode::Char('d') | KeyCode::Char('D') => {
                    return self.press_key(CalcKey::SetBase(CalcBase::Dec));
                }
                KeyCode::Char('o') | KeyCode::Char('O') => {
                    return self.press_key(CalcKey::SetBase(CalcBase::Oct));
                }
                KeyCode::Char('b') | KeyCode::Char('B') => {
                    return self.press_key(CalcKey::SetBase(CalcBase::Bin));
                }
                _ => {}
            }
        }

        match code {
            KeyCode::Esc => CalculatorAction::Close,
            KeyCode::Tab | KeyCode::BackTab => {
                self.toggle_mode();
                CalculatorAction::None
            }
            KeyCode::Up => {
                self.move_focus(-1, 0);
                CalculatorAction::None
            }
            KeyCode::Down => {
                self.move_focus(1, 0);
                CalculatorAction::None
            }
            KeyCode::Left => {
                self.move_focus(0, -1);
                CalculatorAction::None
            }
            KeyCode::Right => {
                self.move_focus(0, 1);
                CalculatorAction::None
            }
            KeyCode::Char(' ') => {
                if let Some((r, c)) = self.focus {
                    if let Some(k) = self.key_at(r, c) {
                        return self.press_key(k);
                    }
                } else if self.mode == CalcMode::Standard
                    && !self.just_evaluated
                    && !self.expr.is_empty()
                    && !self.expr.ends_with(' ')
                {
                    self.expr.push(' ');
                }
                CalculatorAction::None
            }
            KeyCode::Enter => {
                if let Some((r, c)) = self.focus {
                    if let Some(k) = self.key_at(r, c) {
                        return self.press_key(k);
                    }
                }
                self.press_key(CalcKey::Equals)
            }
            KeyCode::Backspace => {
                self.focus = None;
                self.press_key(CalcKey::Backspace)
            }
            KeyCode::Delete => {
                self.focus = None;
                self.press_key(CalcKey::AllClear)
            }
            KeyCode::Char(ch) => {
                self.focus = None;
                self.handle_char(ch)
            }
            _ => CalculatorAction::None,
        }
    }

    fn handle_char(&mut self, ch: char) -> CalculatorAction {
        let key = match ch {
            '0'..='9' => CalcKey::Digit(ch),
            'a'..='f' | 'A'..='F' if self.mode == CalcMode::Programmer => {
                CalcKey::Digit(ch.to_ascii_uppercase())
            }
            '.' if self.mode == CalcMode::Standard => CalcKey::Dot,
            '+' => CalcKey::Add,
            '-' => CalcKey::Sub,
            '*' | 'x' | 'X' => CalcKey::Mul,
            '/' => CalcKey::Div,
            '%' => CalcKey::Mod,
            '(' => CalcKey::LParen,
            ')' => CalcKey::RParen,
            '=' => CalcKey::Equals,
            '&' if self.mode == CalcMode::Programmer => CalcKey::BitAnd,
            '|' if self.mode == CalcMode::Programmer => CalcKey::BitOr,
            '^' if self.mode == CalcMode::Programmer => CalcKey::BitXor,
            '~' if self.mode == CalcMode::Programmer => CalcKey::BitNot,
            '<' if self.mode == CalcMode::Programmer => CalcKey::Shl,
            '>' if self.mode == CalcMode::Programmer => CalcKey::Shr,
            '[' if self.mode == CalcMode::Programmer => CalcKey::SetBase(self.base.prev()),
            ']' if self.mode == CalcMode::Programmer => CalcKey::SetBase(self.base.next()),
            'h' | 'H' if self.mode == CalcMode::Programmer => CalcKey::SetBase(CalcBase::Hex),
            'o' | 'O' if self.mode == CalcMode::Programmer => CalcKey::SetBase(CalcBase::Oct),
            'n' | 'N' if self.mode == CalcMode::Standard => CalcKey::Negate,
            'f' | 'F' if self.mode == CalcMode::Standard => CalcKey::ToggleFraction,
            'c' | 'C' if self.mode == CalcMode::Standard => CalcKey::AllClear,
            'q' | 'Q' => return CalculatorAction::Close,
            _ => return CalculatorAction::None,
        };
        self.press_key(key)
    }

    fn trigger_copy(&mut self) -> CalculatorAction {
        self.last_key = Some((CalcKey::Copy, Instant::now()));
        let text = if self.mode == CalcMode::Convert {
            self.convert_primary_output().unwrap_or_default()
        } else if !self.expr.is_empty() && !self.just_evaluated {
            self.expr.trim().to_string()
        } else {
            self.formatted_result()
        };
        self.status = Some(format!("Copied: {}", text));
        CalculatorAction::Copy(text)
    }

    fn handle_convert_key(&mut self, code: KeyCode, modifiers: KeyModifiers) -> CalculatorAction {
        self.error = None;
        self.status = None;

        if modifiers.contains(KeyModifiers::ALT) {
            if let KeyCode::Char('s') | KeyCode::Char('S') = code {
                self.swap_convert_units();
                return CalculatorAction::None;
            }
        }

        match code {
            KeyCode::Up => {
                self.conv_focus = match (self.conv_category, self.conv_focus) {
                    (ConvertCategory::Text, ConvertFocus::Category) => ConvertFocus::FromOrTextMode,
                    (ConvertCategory::Text, _) => ConvertFocus::Category,
                    (ConvertCategory::Ratio, ConvertFocus::Category) => {
                        self.ratio_active_idx = if self.ratio_active_idx < 2 {
                            self.ratio_active_idx + 2
                        } else {
                            self.ratio_active_idx
                        };
                        ConvertFocus::ToUnit
                    }
                    (ConvertCategory::Ratio, ConvertFocus::FromOrTextMode) => {
                        ConvertFocus::Category
                    }
                    (ConvertCategory::Ratio, ConvertFocus::ToUnit) => {
                        self.ratio_active_idx %= 2;
                        ConvertFocus::FromOrTextMode
                    }
                    (_, ConvertFocus::Category) => ConvertFocus::ToUnit,
                    (_, ConvertFocus::FromOrTextMode) => ConvertFocus::Category,
                    (_, ConvertFocus::ToUnit) => ConvertFocus::FromOrTextMode,
                };
            }
            KeyCode::Down => {
                self.conv_focus = match (self.conv_category, self.conv_focus) {
                    (ConvertCategory::Text, ConvertFocus::Category) => ConvertFocus::FromOrTextMode,
                    (ConvertCategory::Text, _) => ConvertFocus::Category,
                    (ConvertCategory::Ratio, ConvertFocus::Category) => {
                        self.ratio_active_idx %= 2;
                        ConvertFocus::FromOrTextMode
                    }
                    (ConvertCategory::Ratio, ConvertFocus::FromOrTextMode) => {
                        self.ratio_active_idx = (self.ratio_active_idx % 2) + 2;
                        ConvertFocus::ToUnit
                    }
                    (ConvertCategory::Ratio, ConvertFocus::ToUnit) => ConvertFocus::Category,
                    (_, ConvertFocus::Category) => ConvertFocus::FromOrTextMode,
                    (_, ConvertFocus::FromOrTextMode) => ConvertFocus::ToUnit,
                    (_, ConvertFocus::ToUnit) => ConvertFocus::Category,
                };
            }
            KeyCode::Left => self.step_convert_focus(-1),
            KeyCode::Right => self.step_convert_focus(1),
            KeyCode::Backspace => {
                if self.conv_category == ConvertCategory::Ratio {
                    self.ratio_fields[self.ratio_active_idx].pop();
                } else {
                    self.conv_input.pop();
                }
            }
            KeyCode::Delete => {
                if self.conv_category == ConvertCategory::Ratio {
                    if self.ratio_fields[self.ratio_active_idx].is_empty() {
                        for f in &mut self.ratio_fields {
                            f.clear();
                        }
                    } else {
                        self.ratio_fields[self.ratio_active_idx].clear();
                    }
                } else {
                    self.conv_input.clear();
                }
            }
            KeyCode::Enter => {
                if self.conv_category == ConvertCategory::Ratio {
                    self.ratio_active_idx = (self.ratio_active_idx + 1) % 4;
                    self.conv_focus = if self.ratio_active_idx < 2 {
                        ConvertFocus::FromOrTextMode
                    } else {
                        ConvertFocus::ToUnit
                    };
                } else if self.conv_category == ConvertCategory::Text
                    && self.conv_text_mode == TextEncodingMode::TextToEnc
                {
                    self.conv_text_copy_idx = (self.conv_text_copy_idx + 1) % 5;
                } else {
                    return self.trigger_copy();
                }
            }
            KeyCode::Char(ch) => {
                if self.conv_category == ConvertCategory::Text {
                    self.conv_input.push(ch);
                } else if self.conv_category == ConvertCategory::Ratio {
                    match ch {
                        '[' => self.set_convert_category(self.conv_category.prev()),
                        ']' => self.set_convert_category(self.conv_category.next()),
                        ':' | ',' | ' ' => {
                            self.ratio_active_idx = (self.ratio_active_idx + 1) % 4;
                            self.conv_focus = if self.ratio_active_idx < 2 {
                                ConvertFocus::FromOrTextMode
                            } else {
                                ConvertFocus::ToUnit
                            };
                        }
                        'c' | 'C' => {
                            for f in &mut self.ratio_fields {
                                f.clear();
                            }
                        }
                        'q' | 'Q' => return CalculatorAction::Close,
                        '0'..='9' | '.' | '/' | '-' | '+' | '*' | '(' | ')' => {
                            if self.conv_focus == ConvertFocus::Category {
                                self.conv_focus = if self.ratio_active_idx < 2 {
                                    ConvertFocus::FromOrTextMode
                                } else {
                                    ConvertFocus::ToUnit
                                };
                            }
                            self.ratio_fields[self.ratio_active_idx].push(ch);
                        }
                        _ => {}
                    }
                } else {
                    match ch {
                        '[' => self.set_convert_category(self.conv_category.prev()),
                        ']' => self.set_convert_category(self.conv_category.next()),
                        's' | 'S' => self.swap_convert_units(),
                        'c' | 'C' => self.conv_input.clear(),
                        'q' | 'Q' => return CalculatorAction::Close,
                        '0'..='9' | '.' | '-' | '+' | '*' | '/' | '(' | ')' => {
                            self.conv_input.push(ch);
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }

        if self.conv_category != ConvertCategory::Ratio {
            if let Err(err) = self.convert_primary_output() {
                self.error = Some(err.to_string());
            }
        }
        CalculatorAction::None
    }

    fn step_convert_focus(&mut self, delta: isize) {
        match self.conv_focus {
            ConvertFocus::Category => {
                let next = if delta >= 0 {
                    self.conv_category.next()
                } else {
                    self.conv_category.prev()
                };
                self.set_convert_category(next);
            }
            ConvertFocus::FromOrTextMode => {
                if self.conv_category == ConvertCategory::Text {
                    self.conv_text_mode = if delta >= 0 {
                        self.conv_text_mode.next()
                    } else {
                        self.conv_text_mode.prev()
                    };
                } else if self.conv_category == ConvertCategory::Ratio {
                    self.ratio_active_idx = if self.ratio_active_idx == 0 { 1 } else { 0 };
                } else {
                    let len = self.conv_category.units().len();
                    if len > 0 {
                        self.conv_from_idx = ((self.conv_from_idx as isize + delta)
                            .rem_euclid(len as isize))
                            as usize;
                    }
                }
            }
            ConvertFocus::ToUnit => {
                if self.conv_category == ConvertCategory::Ratio {
                    self.ratio_active_idx = if self.ratio_active_idx == 2 { 3 } else { 2 };
                } else {
                    let len = self.conv_category.units().len();
                    if len > 0 {
                        self.conv_to_idx =
                            ((self.conv_to_idx as isize + delta).rem_euclid(len as isize)) as usize;
                    }
                }
            }
        }
    }

    fn press_key(&mut self, key: CalcKey) -> CalculatorAction {
        self.last_key = Some((key, Instant::now()));
        self.error = None;
        self.status = None;

        match key {
            CalcKey::Copy => return self.trigger_copy(),
            CalcKey::ToggleFraction => {
                if self.mode == CalcMode::Standard {
                    if !self.expr.is_empty() && !self.just_evaluated {
                        self.evaluate_now();
                    }
                    if self.show_fraction {
                        self.show_fraction = false;
                    } else if format_as_mixed_fraction(self.std_value).is_some() {
                        self.show_fraction = true;
                    } else {
                        self.show_fraction = false;
                        self.status = Some("No exact fraction".to_string());
                    }
                }
            }
            CalcKey::AllClear => {
                if self.expr.is_empty() && self.std_value == 0.0 && self.prog_value == 0 {
                    if !self.tape.is_empty() {
                        self.tape.clear();
                        self.status = Some("History cleared".to_string());
                    }
                } else {
                    self.expr.clear();
                    self.std_value = 0.0;
                    self.prog_value = 0;
                    self.just_evaluated = false;
                    self.show_fraction = false;
                    self.last_repeat = None;
                }
            }
            CalcKey::Backspace => {
                if self.just_evaluated {
                    self.expr.clear();
                    self.std_value = 0.0;
                    self.prog_value = 0;
                    self.just_evaluated = false;
                } else if self.expr.ends_with("<<") || self.expr.ends_with(">>") {
                    self.expr.pop();
                    self.expr.pop();
                } else {
                    self.expr.pop();
                }
                if self.expr.is_empty() {
                    self.std_value = 0.0;
                    self.prog_value = 0;
                } else {
                    self.update_live_preview();
                }
            }
            CalcKey::SetBase(b) => {
                if self.mode == CalcMode::Programmer {
                    self.base = b;
                    if !self.expr.is_empty() && !self.just_evaluated {
                        // Re-evaluate current expression if valid before switching base
                        if let Ok(v) = eval_programmer(&self.expr, self.base) {
                            self.prog_value = v;
                        }
                    }
                    self.expr.clear();
                    self.just_evaluated = true;
                }
            }
            CalcKey::Digit(d) => {
                if self.mode == CalcMode::Programmer && !self.base.accepts_digit(d) {
                    return CalculatorAction::None;
                }
                if self.just_evaluated {
                    self.expr.clear();
                    self.just_evaluated = false;
                }
                self.expr.push(d);
                self.update_live_preview();
            }
            CalcKey::Dot => {
                if self.mode != CalcMode::Standard {
                    return CalculatorAction::None;
                }
                if self.just_evaluated {
                    self.expr = "0.".to_string();
                    self.just_evaluated = false;
                    return CalculatorAction::None;
                }
                // Avoid double dot in the same numeric token
                let tail_has_dot = self
                    .expr
                    .chars()
                    .rev()
                    .take_while(|c| c.is_ascii_digit() || *c == '.')
                    .any(|c| c == '.');
                if !tail_has_dot {
                    if self.expr.is_empty()
                        || !self.expr.chars().last().is_some_and(|c| c.is_ascii_digit())
                    {
                        self.expr.push('0');
                    }
                    self.expr.push('.');
                }
            }
            CalcKey::Add
            | CalcKey::Sub
            | CalcKey::Mul
            | CalcKey::Div
            | CalcKey::Mod
            | CalcKey::BitAnd
            | CalcKey::BitOr
            | CalcKey::BitXor
            | CalcKey::Shl
            | CalcKey::Shr => {
                let op = key.label();
                if self.just_evaluated {
                    self.expr = self.formatted_result();
                    self.just_evaluated = false;
                } else if self.expr.is_empty() {
                    if key == CalcKey::Sub {
                        self.expr.push('-');
                        return CalculatorAction::None;
                    }
                    self.expr = self.formatted_result();
                }
                self.expr.push_str(op);
            }
            CalcKey::BitNot => {
                if self.just_evaluated {
                    self.prog_value = !self.prog_value;
                    self.expr.clear();
                } else {
                    self.expr.push('~');
                }
            }
            CalcKey::LParen => {
                if self.just_evaluated {
                    self.expr.clear();
                    self.just_evaluated = false;
                }
                self.expr.push('(');
            }
            CalcKey::RParen => {
                if !self.just_evaluated {
                    self.expr.push(')');
                    self.update_live_preview();
                }
            }
            CalcKey::Negate => {
                if self.mode == CalcMode::Standard {
                    if self.just_evaluated || self.expr.is_empty() {
                        self.std_value = -self.std_value;
                        if self.std_value == 0.0 {
                            self.std_value = 0.0;
                        }
                        self.expr = format_f64(self.std_value);
                        self.just_evaluated = true;
                    } else if self.expr.starts_with('-') {
                        self.expr.remove(0);
                        self.update_live_preview();
                    } else {
                        self.expr.insert(0, '-');
                        self.update_live_preview();
                    }
                }
            }
            CalcKey::MemClear => {
                self.memory = 0.0;
                self.has_memory = false;
                self.status = Some("Memory cleared".to_string());
            }
            CalcKey::MemRecall => {
                if self.has_memory {
                    let s = format_f64(self.memory);
                    if self.just_evaluated {
                        self.expr = s;
                        self.just_evaluated = false;
                    } else {
                        self.expr.push_str(&s);
                    }
                    self.update_live_preview();
                }
            }
            CalcKey::MemAdd => {
                let v = self.current_standard_value();
                self.memory += v;
                self.has_memory = true;
                self.status = Some(format!("M = {}", format_f64(self.memory)));
            }
            CalcKey::MemSub => {
                let v = self.current_standard_value();
                self.memory -= v;
                self.has_memory = true;
                self.status = Some(format!("M = {}", format_f64(self.memory)));
            }
            CalcKey::Equals => {
                self.evaluate_now();
            }
        }

        CalculatorAction::None
    }

    fn current_standard_value(&self) -> f64 {
        if !self.expr.is_empty() {
            eval_standard(&self.expr).unwrap_or(self.std_value)
        } else {
            self.std_value
        }
    }

    fn update_live_preview(&mut self) {
        if self.expr.is_empty() {
            return;
        }
        match self.mode {
            CalcMode::Standard => {
                if let Ok(v) = eval_standard(&self.expr) {
                    self.std_value = v;
                }
            }
            CalcMode::Programmer => {
                if let Ok(v) = eval_programmer(&self.expr, self.base) {
                    self.prog_value = v;
                }
            }
            CalcMode::Convert => {}
        }
    }

    fn evaluate_now(&mut self) {
        let candidate = if self.just_evaluated {
            let Some((op, rhs)) = self.last_repeat.clone() else {
                return;
            };
            format!("{}{}{}", self.formatted_result(), op, rhs)
        } else {
            let trimmed = self.expr.trim();
            if trimmed.is_empty() {
                return;
            }
            trimmed.to_string()
        };

        let is_repeat = self.just_evaluated;
        match self.mode {
            CalcMode::Standard => match eval_standard(&candidate) {
                Ok(v) => {
                    if !is_repeat {
                        self.show_fraction = expr_uses_fractions(&candidate)
                            && format_as_mixed_fraction(v).is_some();
                        self.last_repeat = extract_trailing_op_rhs(&candidate);
                    } else if self.show_fraction && format_as_mixed_fraction(v).is_none() {
                        self.show_fraction = false;
                    }
                    let res = if self.show_fraction {
                        format_as_mixed_fraction(v).unwrap_or_else(|| format_f64(v))
                    } else {
                        format_f64(v)
                    };
                    self.tape.push(TapeEntry {
                        expr: candidate.clone(),
                        result: res,
                    });
                    if self.tape.len() > 20 {
                        self.tape.remove(0);
                    }
                    self.std_value = v;
                    self.expr = candidate;
                    self.just_evaluated = true;
                }
                Err(msg) => {
                    self.error = Some(msg.to_string());
                }
            },
            CalcMode::Programmer => match eval_programmer(&candidate, self.base) {
                Ok(v) => {
                    if !is_repeat {
                        self.last_repeat = extract_trailing_op_rhs(&candidate);
                    }
                    self.prog_value = v;
                    self.expr = candidate;
                    self.just_evaluated = true;
                }
                Err(msg) => {
                    self.error = Some(msg.to_string());
                }
            },
            CalcMode::Convert => {}
        }
    }

    /// Handles mouse clicks on the close button, mode tabs, tape/base rows, and keypad.
    pub fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) -> CalculatorAction {
        if !matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
            return CalculatorAction::None;
        }

        let layout = crate::active_modal_layout(crate::ModalLayoutKind::Calculator);
        let flags = crate::ModalEvalFlags::default();
        let geom = super::frame::solve_modal_in_area(area, 56, 25, &layout, &flags);
        let (mx, my) = (mouse.column, mouse.row);

        if super::frame::is_window_close_button_clicked(geom.window_rect, my, mx) {
            return CalculatorAction::Close;
        }

        // Click on mode bar tabs (`Standard` | `Programmer` | `Convert`)
        if let Some(r) = geom.slot("calc-mode") {
            if my == r.y && mx >= r.x && mx < r.x + r.width {
                let rel_x = mx - r.x;
                if rel_x < 12 {
                    self.set_mode(CalcMode::Standard);
                    return CalculatorAction::None;
                } else if rel_x < 27 {
                    self.set_mode(CalcMode::Programmer);
                    return CalculatorAction::None;
                } else if rel_x < 40 {
                    self.set_mode(CalcMode::Convert);
                    return CalculatorAction::None;
                }
            }
        }

        // Click on tape / base conversion / converter selector rows
        if let Some(r) = geom.slot("calc-tape") {
            if my >= r.y && my < r.y + r.height && mx >= r.x && mx < r.x + r.width {
                let row_idx = (my - r.y) as usize;
                let rel_x = (mx - r.x) as usize;
                let w = r.width.max(1) as usize;
                match self.mode {
                    CalcMode::Programmer => {
                        let base = match row_idx {
                            0 => Some(CalcBase::Hex),
                            1 => Some(CalcBase::Dec),
                            2 => Some(CalcBase::Oct),
                            3 => Some(CalcBase::Bin),
                            _ => None,
                        };
                        if let Some(b) = base {
                            return self.press_key(CalcKey::SetBase(b));
                        }
                    }
                    CalcMode::Standard => {
                        let visible = r.height as usize;
                        let start = self.tape.len().saturating_sub(visible);
                        let pad_top = visible.saturating_sub(self.tape.len().min(visible));
                        if row_idx >= pad_top {
                            let idx = start + (row_idx - pad_top);
                            if let Some(entry) = self.tape.get(idx) {
                                self.expr = entry.result.clone();
                                self.just_evaluated = false;
                                self.update_live_preview();
                            }
                        }
                    }
                    CalcMode::Convert => {
                        let delta = if rel_x < w / 2 { -1 } else { 1 };
                        if row_idx == 0 {
                            self.conv_focus = ConvertFocus::Category;
                            self.step_convert_focus(delta);
                        } else if self.conv_category == ConvertCategory::Text && row_idx == 1 {
                            let idx = (rel_x * 4 / w).min(3);
                            self.conv_text_mode = TextEncodingMode::ALL[idx];
                            self.conv_focus = ConvertFocus::FromOrTextMode;
                        } else if self.conv_category == ConvertCategory::Ratio {
                            if row_idx == 1 {
                                self.conv_focus = ConvertFocus::FromOrTextMode;
                                self.ratio_active_idx = if rel_x < w / 2 { 0 } else { 1 };
                            } else if row_idx == 2 {
                                self.conv_focus = ConvertFocus::ToUnit;
                                self.ratio_active_idx = if rel_x < w / 2 { 2 } else { 3 };
                            }
                        } else if self.conv_category != ConvertCategory::Text {
                            if row_idx == 1 {
                                self.conv_focus = ConvertFocus::FromOrTextMode;
                                self.step_convert_focus(delta);
                            } else if row_idx == 2 {
                                if rel_x >= w.saturating_sub(9) {
                                    self.swap_convert_units();
                                } else {
                                    self.conv_focus = ConvertFocus::ToUnit;
                                    self.step_convert_focus(delta);
                                }
                            }
                        }
                    }
                }
                return CalculatorAction::None;
            }
        }

        // Click on keypad grid / converter output area
        if let Some(r) = geom.slot("calc-keypad") {
            if my >= r.y && my < r.y + r.height && mx >= r.x && mx < r.x + r.width {
                let row_idx = (my - r.y) as usize;
                let rel_x = (mx - r.x) as usize;
                let w = r.width.max(1) as usize;
                match self.mode {
                    CalcMode::Standard => {
                        if row_idx < STD_GRID.len() {
                            let col_idx = (rel_x * 4 / w).min(3);
                            return self.press_key(STD_GRID[row_idx][col_idx]);
                        }
                    }
                    CalcMode::Programmer => {
                        if row_idx < PROG_GRID.len() {
                            let col_idx = (rel_x * 5 / w).min(4);
                            return self.press_key(PROG_GRID[row_idx][col_idx]);
                        }
                    }
                    CalcMode::Convert => {
                        if self.conv_category == ConvertCategory::Text {
                            if self.conv_text_mode == TextEncodingMode::TextToEnc && row_idx < 5 {
                                self.conv_text_copy_idx = row_idx;
                                return self.trigger_copy();
                            } else if row_idx == 6 {
                                if rel_x < w / 2 {
                                    self.conv_input.clear();
                                    self.error = None;
                                    self.status = None;
                                } else {
                                    return self.trigger_copy();
                                }
                            }
                        } else if row_idx < CONV_GRID.len() {
                            let col_idx = (rel_x * 4 / w).min(3);
                            let key = CONV_GRID[row_idx][col_idx];
                            self.last_key = Some((key, Instant::now()));
                            let target = if self.conv_category == ConvertCategory::Ratio {
                                &mut self.ratio_fields[self.ratio_active_idx]
                            } else {
                                &mut self.conv_input
                            };
                            match key {
                                CalcKey::Digit(d) => target.push(d),
                                CalcKey::Div => target.push('/'),
                                CalcKey::Dot => {
                                    if !target.ends_with('.') {
                                        if target.is_empty() {
                                            target.push('0');
                                        }
                                        target.push('.');
                                    }
                                }
                                CalcKey::Backspace => {
                                    target.pop();
                                }
                                CalcKey::AllClear => {
                                    if self.conv_category == ConvertCategory::Ratio {
                                        if self.ratio_fields[self.ratio_active_idx].is_empty() {
                                            for f in &mut self.ratio_fields {
                                                f.clear();
                                            }
                                        } else {
                                            self.ratio_fields[self.ratio_active_idx].clear();
                                        }
                                    } else {
                                        self.conv_input.clear();
                                    }
                                    self.error = None;
                                }
                                CalcKey::Copy | CalcKey::Equals => return self.trigger_copy(),
                                _ => {}
                            }
                        }
                    }
                }
            }
        }

        CalculatorAction::None
    }

    /// Renders the calculator modal into `buf` using `modal-calculator.html`.
    pub fn render(&self, area: Rect, styles: &ResolvedThemeStyles, buf: &mut Buffer) {
        let layout = crate::active_modal_layout(crate::ModalLayoutKind::Calculator);
        let flags = crate::ModalEvalFlags::default();
        let geom = super::frame::render_modal_with_layout(
            area,
            56,
            25,
            &self.title,
            styles,
            buf,
            &layout,
            &flags,
        );

        // 1. Mode bar
        if let Some(r) = geom.slot("calc-mode") {
            let w = r.width as usize;
            if w > 0 && r.height > 0 {
                let std_style = if self.mode == CalcMode::Standard {
                    styles.highlight.add_modifier(Modifier::BOLD)
                } else {
                    styles.help_text
                };
                let prog_style = if self.mode == CalcMode::Programmer {
                    styles.highlight.add_modifier(Modifier::BOLD)
                } else {
                    styles.help_text
                };
                let conv_style = if self.mode == CalcMode::Convert {
                    styles.highlight.add_modifier(Modifier::BOLD)
                } else {
                    styles.help_text
                };
                buf.set_stringn(r.x, r.y, "[ Standard ]", w, std_style);
                if w > 14 {
                    buf.set_stringn(r.x + 13, r.y, "[ Programmer ]", w - 13, prog_style);
                }
                if w > 29 {
                    buf.set_stringn(r.x + 28, r.y, "[ Convert ]", w - 28, conv_style);
                }
                let badge = if self.mode == CalcMode::Standard && self.has_memory {
                    format!("M:{}", format_f64(self.memory))
                } else if self.mode == CalcMode::Programmer {
                    format!("64b {}", self.base.label())
                } else {
                    String::new()
                };
                if !badge.is_empty() && w > badge.len() + 40 {
                    let bx = r.x + r.width.saturating_sub(badge.len() as u16);
                    buf.set_stringn(bx, r.y, &badge, badge.len(), styles.accent);
                }
            }
        }

        // 2. Paper tape (Standard) or live base readouts (Programmer)
        if let Some(r) = geom.slot("calc-tape") {
            let w = r.width as usize;
            if w > 0 && r.height > 0 {
                match self.mode {
                    CalcMode::Standard => {
                        let visible = r.height as usize;
                        let start = self.tape.len().saturating_sub(visible);
                        let slice = &self.tape[start..];
                        let pad_top = visible.saturating_sub(slice.len());
                        for (i, entry) in slice.iter().enumerate() {
                            let y = r.y + (pad_top + i) as u16;
                            let line = format!("{} = {}", entry.expr, entry.result);
                            let formatted = format!("{:>width$}", line, width = w);
                            buf.set_stringn(r.x, y, &formatted, w, styles.help_text);
                        }
                    }
                    CalcMode::Programmer => {
                        let bases = [
                            (
                                CalcBase::Hex,
                                format_int_grouped(self.prog_value, CalcBase::Hex),
                            ),
                            (
                                CalcBase::Dec,
                                format_int_grouped(self.prog_value, CalcBase::Dec),
                            ),
                            (
                                CalcBase::Oct,
                                format_int_grouped(self.prog_value, CalcBase::Oct),
                            ),
                            (
                                CalcBase::Bin,
                                format_int_grouped(self.prog_value, CalcBase::Bin),
                            ),
                        ];
                        for (i, (b, val)) in bases.iter().enumerate() {
                            if i >= r.height as usize {
                                break;
                            }
                            let y = r.y + i as u16;
                            let is_active = self.base == *b;
                            let marker = if is_active { ">" } else { " " };
                            let prefix = format!("{} {} ", marker, b.label());
                            let avail = w.saturating_sub(prefix.len());
                            let trimmed_val = if val.len() > avail {
                                &val[val.len() - avail..]
                            } else {
                                val.as_str()
                            };
                            let line = format!("{}{:>width$}", prefix, trimmed_val, width = avail);
                            let st = if is_active {
                                styles.accent.add_modifier(Modifier::BOLD)
                            } else {
                                styles.help_text
                            };
                            buf.set_stringn(r.x, y, &line, w, st);
                        }
                    }
                    CalcMode::Convert => {
                        // Row 0: Category selector
                        let cat_style = if self.conv_focus == ConvertFocus::Category {
                            styles.highlight.add_modifier(Modifier::BOLD)
                        } else {
                            styles.accent.add_modifier(Modifier::BOLD)
                        };
                        let cat_line = format!(
                            "Category: < {} >  (Up/Dn:Row  Lt/Rt:Pick)",
                            self.conv_category.label()
                        );
                        buf.set_stringn(r.x, r.y, &cat_line, w, cat_style);

                        if r.height >= 2 {
                            if self.conv_category == ConvertCategory::Text {
                                for (idx, m) in TextEncodingMode::ALL.iter().enumerate() {
                                    let x0 = r.x + ((idx * w) / 4) as u16;
                                    let x1 = r.x + (((idx + 1) * w) / 4) as u16;
                                    let cw = x1.saturating_sub(x0) as usize;
                                    let st = if self.conv_text_mode == *m {
                                        styles.highlight.add_modifier(Modifier::BOLD)
                                    } else {
                                        styles.input_box_unfocused
                                    };
                                    let tag = format!(
                                        "[{:^width$}]",
                                        m.label(),
                                        width = cw.saturating_sub(3)
                                    );
                                    buf.set_stringn(x0, r.y + 1, &tag, cw.saturating_sub(1), st);
                                }
                                if r.height >= 3 {
                                    let hint = format!(
                                        "Type {} below ({} byte(s))  Enter:Cycle Copy",
                                        self.conv_text_mode.input_hint(),
                                        self.conv_input.len()
                                    );
                                    buf.set_stringn(r.x, r.y + 2, &hint, w, styles.help_text);
                                }
                            } else if self.conv_category == ConvertCategory::Ratio {
                                let half = w / 2;
                                let box_w = half.saturating_sub(1);
                                let names = ["A", "B", "C", "D"];
                                for (idx, name) in names.iter().enumerate() {
                                    let ry = r.y + 1 + (idx / 2) as u16;
                                    if ry >= r.y + r.height {
                                        break;
                                    }
                                    let rx = r.x + if idx % 2 == 0 { 0 } else { half as u16 };
                                    let val = if self.ratio_fields[idx].is_empty() {
                                        "?"
                                    } else {
                                        self.ratio_fields[idx].as_str()
                                    };
                                    let active = self.conv_focus != ConvertFocus::Category
                                        && self.ratio_active_idx == idx;
                                    let st = if active {
                                        styles.highlight.add_modifier(Modifier::BOLD)
                                    } else {
                                        styles.input_box_unfocused
                                    };
                                    let line = format!(
                                        " {}: {:<width$}",
                                        name,
                                        val,
                                        width = box_w.saturating_sub(4)
                                    );
                                    buf.set_stringn(rx, ry, &line, box_w, st);
                                }
                                if r.height >= 4 {
                                    let simp = match self.parse_ratio_fields() {
                                        Ok([Some(a), Some(b), _, _]) => {
                                            if let Some((sa, sb)) = simplify_ratio(a, b) {
                                                format!(
                                                    "A:B = {}:{}  (Enter:Next  Fractions ok: 1/4)",
                                                    sa, sb
                                                )
                                            } else {
                                                "A : B = C : D  (leave 1 blank to solve)"
                                                    .to_string()
                                            }
                                        }
                                        _ => "A : B = C : D  (leave 1 blank; fractions ok: 1/4)"
                                            .to_string(),
                                    };
                                    buf.set_stringn(r.x, r.y + 3, &simp, w, styles.help_text);
                                }
                            } else {
                                let units = self.conv_category.units();
                                if let (Some(fu), Some(tu)) =
                                    (units.get(self.conv_from_idx), units.get(self.conv_to_idx))
                                {
                                    let from_st = if self.conv_focus == ConvertFocus::FromOrTextMode
                                    {
                                        styles.highlight.add_modifier(Modifier::BOLD)
                                    } else {
                                        styles.input_box_unfocused
                                    };
                                    let from_line =
                                        format!("From: < {} ({}) >", fu.symbol, fu.name);
                                    buf.set_stringn(r.x, r.y + 1, &from_line, w, from_st);

                                    if r.height >= 3 {
                                        let to_st = if self.conv_focus == ConvertFocus::ToUnit {
                                            styles.highlight.add_modifier(Modifier::BOLD)
                                        } else {
                                            styles.input_box_unfocused
                                        };
                                        let to_line =
                                            format!("  To: < {} ({}) >", tu.symbol, tu.name);
                                        buf.set_stringn(
                                            r.x,
                                            r.y + 2,
                                            &to_line,
                                            w.saturating_sub(9),
                                            to_st,
                                        );
                                        if w >= 10 {
                                            buf.set_stringn(
                                                r.x + r.width.saturating_sub(8),
                                                r.y + 2,
                                                "[ Swap ]",
                                                8,
                                                styles.accent.add_modifier(Modifier::BOLD),
                                            );
                                        }
                                    }
                                    if r.height >= 4 {
                                        let rate = convert_unit(
                                            self.conv_category,
                                            1.0,
                                            self.conv_from_idx,
                                            self.conv_to_idx,
                                        )
                                        .map(format_f64)
                                        .unwrap_or_default();
                                        let ref_line = format!(
                                            "1 {} = {} {}   (s:Swap  [ / ]:Category)",
                                            fu.symbol, rate, tu.symbol
                                        );
                                        buf.set_stringn(
                                            r.x,
                                            r.y + 3,
                                            &ref_line,
                                            w,
                                            styles.help_text,
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // 3. Main LCD Display
        if let Some(r) = geom.slot("calc-display") {
            let w = r.width as usize;
            if w > 0 && r.height > 0 {
                let top_line = if let Some(err) = &self.error {
                    format!("ERR: {}", err)
                } else if let Some(st) = &self.status {
                    st.clone()
                } else if self.mode == CalcMode::Convert {
                    if self.conv_category == ConvertCategory::Text {
                        format!("Input ({}):", self.conv_text_mode.input_hint())
                    } else if self.conv_category == ConvertCategory::Ratio {
                        let d = |i: usize| {
                            if self.ratio_fields[i].is_empty() {
                                "?"
                            } else {
                                self.ratio_fields[i].as_str()
                            }
                        };
                        format!("{} : {} = {} : {}", d(0), d(1), d(2), d(3))
                    } else {
                        let units = self.conv_category.units();
                        let fsym = units
                            .get(self.conv_from_idx)
                            .map(|u| u.symbol)
                            .unwrap_or("");
                        let tsym = units.get(self.conv_to_idx).map(|u| u.symbol).unwrap_or("");
                        format!(
                            "{} {} -> {}",
                            if self.conv_input.is_empty() {
                                "0"
                            } else {
                                &self.conv_input
                            },
                            fsym,
                            tsym
                        )
                    }
                } else if self.just_evaluated && !self.expr.is_empty() {
                    format!("{} =", self.expr)
                } else {
                    String::new()
                };
                let top_style = if self.error.is_some() {
                    styles.accent.add_modifier(Modifier::BOLD)
                } else {
                    styles.help_text
                };
                let padded_top = format!("{:>width$}", top_line, width = w);
                buf.set_stringn(r.x, r.y, &padded_top, w, top_style);

                if r.height >= 2 {
                    let main_text = if self.mode == CalcMode::Convert {
                        if self.conv_category == ConvertCategory::Text {
                            self.conv_input.clone()
                        } else if self.conv_category == ConvertCategory::Ratio {
                            let names = ["A", "B", "C", "D"];
                            match self
                                .parse_ratio_fields()
                                .and_then(|p| solve_ratio(p[0], p[1], p[2], p[3]))
                            {
                                Ok(sol) => {
                                    format!("{} = {}", names[sol.solved_idx], format_f64(sol.value))
                                }
                                Err(msg) => msg.to_string(),
                            }
                        } else {
                            let units = self.conv_category.units();
                            let tsym = units.get(self.conv_to_idx).map(|u| u.symbol).unwrap_or("");
                            match self.convert_primary_output() {
                                Ok(out) => format!("{} {}", out, tsym),
                                Err(_) => self.conv_input.clone(),
                            }
                        }
                    } else if !self.expr.is_empty() && !self.just_evaluated {
                        self.expr.clone()
                    } else {
                        self.formatted_result()
                    };
                    let inner_w = w.saturating_sub(2);
                    let clipped = if main_text.len() > inner_w {
                        &main_text[main_text.len() - inner_w..]
                    } else {
                        main_text.as_str()
                    };
                    let lcd = format!(" {:>width$} ", clipped, width = inner_w);
                    buf.set_stringn(
                        r.x,
                        r.y + 1,
                        &lcd,
                        w,
                        styles.input_box.add_modifier(Modifier::BOLD),
                    );
                }
            }
        }

        // 4. Tactile Keypad Grid
        if let Some(r) = geom.slot("calc-keypad") {
            let w = r.width as usize;
            if w > 0 && r.height > 0 {
                match self.mode {
                    CalcMode::Standard => {
                        for (row_idx, row) in STD_GRID.iter().enumerate() {
                            if row_idx >= r.height as usize {
                                break;
                            }
                            let y = r.y + row_idx as u16;
                            for (col_idx, &key) in row.iter().enumerate() {
                                let x0 = r.x + ((col_idx * w) / 4) as u16;
                                let x1 = r.x + (((col_idx + 1) * w) / 4) as u16;
                                let cell_w = x1.saturating_sub(x0) as usize;
                                let focused = self.focus == Some((row_idx, col_idx));
                                self.render_key_cell(
                                    buf, x0, y, cell_w, key, true, focused, styles,
                                );
                            }
                        }
                    }
                    CalcMode::Programmer => {
                        for (row_idx, row) in PROG_GRID.iter().enumerate() {
                            if row_idx >= r.height as usize {
                                break;
                            }
                            let y = r.y + row_idx as u16;
                            for (col_idx, &key) in row.iter().enumerate() {
                                let x0 = r.x + ((col_idx * w) / 5) as u16;
                                let x1 = r.x + (((col_idx + 1) * w) / 5) as u16;
                                let cell_w = x1.saturating_sub(x0) as usize;
                                let enabled = match key {
                                    CalcKey::Digit(d) => self.base.accepts_digit(d),
                                    _ => true,
                                };
                                let focused = self.focus == Some((row_idx, col_idx));
                                self.render_key_cell(
                                    buf, x0, y, cell_w, key, enabled, focused, styles,
                                );
                            }
                        }
                    }
                    CalcMode::Convert => {
                        if self.conv_category == ConvertCategory::Text {
                            if self.conv_text_mode == TextEncodingMode::TextToEnc {
                                let enc = encode_text_all(&self.conv_input);
                                let rows_data = [
                                    ("HEX", enc.hex),
                                    ("BIN", enc.bin),
                                    ("OCT", enc.oct),
                                    ("DEC", enc.dec),
                                    ("B64", enc.base64),
                                ];
                                for (i, (lbl, val)) in rows_data.iter().enumerate() {
                                    if i >= r.height as usize {
                                        break;
                                    }
                                    let sel = self.conv_text_copy_idx == i;
                                    let mark = if sel { ">" } else { " " };
                                    let line = format!("{} {}: {}", mark, lbl, val);
                                    let st = if sel {
                                        styles.highlight.add_modifier(Modifier::BOLD)
                                    } else {
                                        styles.input_box_unfocused
                                    };
                                    buf.set_stringn(r.x, r.y + i as u16, &line, w, st);
                                }
                            } else {
                                let decoded = decode_text(self.conv_text_mode, &self.conv_input);
                                let (lbl, body, st) = match decoded {
                                    Ok(txt) => ("Decoded UTF-8:", txt, styles.input_box),
                                    Err(e) => ("Decode error:", e.to_string(), styles.accent),
                                };
                                buf.set_stringn(r.x, r.y, lbl, w, styles.help_text);
                                if r.height >= 2 {
                                    buf.set_stringn(r.x, r.y + 1, &body, w, st);
                                }
                            }
                            if r.height >= 7 {
                                let half = w / 2;
                                let clr = format!(
                                    "[{:^width$}]",
                                    "Clear",
                                    width = half.saturating_sub(3)
                                );
                                let cpy =
                                    format!("[{:^width$}]", "Copy", width = half.saturating_sub(3));
                                buf.set_stringn(
                                    r.x,
                                    r.y + 6,
                                    &clr,
                                    half.saturating_sub(1),
                                    styles.input_box_unfocused,
                                );
                                buf.set_stringn(
                                    r.x + half as u16,
                                    r.y + 6,
                                    &cpy,
                                    half.saturating_sub(1),
                                    styles.input_box_unfocused,
                                );
                            }
                        } else {
                            for (row_idx, row) in CONV_GRID.iter().enumerate() {
                                if row_idx >= r.height as usize {
                                    break;
                                }
                                let y = r.y + row_idx as u16;
                                for (col_idx, &key) in row.iter().enumerate() {
                                    let x0 = r.x + ((col_idx * w) / 4) as u16;
                                    let x1 = r.x + (((col_idx + 1) * w) / 4) as u16;
                                    let cell_w = x1.saturating_sub(x0) as usize;
                                    self.render_key_cell(
                                        buf, x0, y, cell_w, key, true, false, styles,
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }

        // 5. Footer
        if let Some(r) = geom.slot("modal-footer") {
            let w = r.width as usize;
            if w > 0 && r.height > 0 {
                let pad = w.saturating_sub(self.footer_hint.len()) / 2;
                buf.set_stringn(
                    r.x + pad as u16,
                    r.y,
                    &self.footer_hint,
                    w.saturating_sub(pad),
                    styles.help_text,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_key_cell(
        &self,
        buf: &mut Buffer,
        x: u16,
        y: u16,
        cell_w: usize,
        key: CalcKey,
        enabled: bool,
        focused: bool,
        styles: &ResolvedThemeStyles,
    ) {
        if cell_w < 3 {
            return;
        }
        let inner_w = cell_w.saturating_sub(1); // 1-col gap between buttons
        let label = key.label();
        let bracketed = if focused {
            format!("<{:^width$}>", label, width = inner_w.saturating_sub(2))
        } else {
            format!("[{:^width$}]", label, width = inner_w.saturating_sub(2))
        };
        let is_active_base = matches!(key, CalcKey::SetBase(b) if b == self.base)
            || (key == CalcKey::ToggleFraction && self.show_fraction);
        let is_flashing = matches!(
            self.last_key,
            Some((k, at)) if k == key && at.elapsed() < KEY_FLASH_DURATION
        );
        let style = if !enabled {
            if focused {
                styles.help_text.add_modifier(Modifier::REVERSED)
            } else {
                styles.help_text
            }
        } else if is_flashing || focused || is_active_base {
            styles.highlight.add_modifier(Modifier::BOLD)
        } else {
            styles.input_box_unfocused
        };
        buf.set_stringn(x, y, &bracketed, inner_w, style);
    }
}

// ============================================================================
// Pure-Rust Standard (f64) Expression Evaluator (Order of Operations)
// ============================================================================

/// Evaluates a standard floating-point arithmetic expression with full
/// operator precedence (`*`, `/`, `%` before `+`, `-`), unary `-`/`+`, and
/// nested parentheses `(...)`.
pub fn eval_standard(input: &str) -> Result<f64, &'static str> {
    let mut p = StdParser::new(input);
    let val = p.parse_add_sub()?;
    p.skip_ws();
    if p.pos < p.bytes.len() {
        return Err("Syntax error");
    }
    if !val.is_finite() {
        return Err("Overflow");
    }
    Ok(val)
}

struct StdParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> StdParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_add_sub(&mut self) -> Result<f64, &'static str> {
        let mut lhs = self.parse_mul_div()?;
        while let Some(op) = self.peek() {
            if op == b'+' || op == b'-' {
                self.pos += 1;
                let rhs = self.parse_mul_div()?;
                lhs = if op == b'+' { lhs + rhs } else { lhs - rhs };
            } else {
                break;
            }
        }
        Ok(lhs)
    }

    fn parse_mul_div(&mut self) -> Result<f64, &'static str> {
        let mut lhs = self.parse_unary()?;
        while let Some(op) = self.peek() {
            if op == b'*' || op == b'/' || op == b'%' {
                self.pos += 1;
                let rhs = self.parse_unary()?;
                lhs = match op {
                    b'*' => lhs * rhs,
                    b'/' => {
                        if rhs == 0.0 {
                            return Err("Divide by zero");
                        }
                        lhs / rhs
                    }
                    _ => {
                        if rhs == 0.0 {
                            return Err("Modulo by zero");
                        }
                        lhs % rhs
                    }
                };
            } else {
                break;
            }
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<f64, &'static str> {
        match self.peek() {
            Some(b'-') => {
                self.pos += 1;
                Ok(-self.parse_unary()?)
            }
            Some(b'+') => {
                self.pos += 1;
                self.parse_unary()
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Result<f64, &'static str> {
        match self.peek() {
            Some(b'(') => {
                self.pos += 1;
                let val = self.parse_add_sub()?;
                if self.peek() != Some(b')') {
                    return Err("Missing ')'");
                }
                self.pos += 1;
                Ok(val)
            }
            Some(b) if b.is_ascii_digit() || b == b'.' => {
                let start = self.pos;
                let mut seen_dot = false;
                while self.pos < self.bytes.len() {
                    let c = self.bytes[self.pos];
                    if c.is_ascii_digit() {
                        self.pos += 1;
                    } else if c == b'.' && !seen_dot {
                        seen_dot = true;
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                // Optional scientific-notation exponent: e[+-]?digits (e.g., 1.22e14, 3.5e-6)
                if self.pos < self.bytes.len()
                    && (self.bytes[self.pos] == b'e' || self.bytes[self.pos] == b'E')
                {
                    let save = self.pos;
                    self.pos += 1;
                    if self.pos < self.bytes.len()
                        && (self.bytes[self.pos] == b'+' || self.bytes[self.pos] == b'-')
                    {
                        self.pos += 1;
                    }
                    let exp_start = self.pos;
                    while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                        self.pos += 1;
                    }
                    if self.pos == exp_start {
                        self.pos = save;
                    }
                }
                let s = std::str::from_utf8(&self.bytes[start..self.pos])
                    .map_err(|_| "Syntax error")?;
                let base_val = s.parse::<f64>().map_err(|_| "Syntax error")?;
                // Support mixed fractions like `1 2/3` or `5 5/16`:
                // integer followed by whitespace, integer numerator, `/`, integer denominator.
                if !seen_dot && self.pos < self.bytes.len() && self.bytes[self.pos] == b' ' {
                    let save = self.pos;
                    self.skip_ws();
                    let num_start = self.pos;
                    while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                        self.pos += 1;
                    }
                    if self.pos > num_start
                        && self.pos < self.bytes.len()
                        && self.bytes[self.pos] == b'/'
                    {
                        let num_end = self.pos;
                        self.pos += 1; // consume '/'
                        let den_start = self.pos;
                        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                            self.pos += 1;
                        }
                        if self.pos > den_start {
                            let num: f64 = std::str::from_utf8(&self.bytes[num_start..num_end])
                                .map_err(|_| "Syntax error")?
                                .parse()
                                .map_err(|_| "Syntax error")?;
                            let den: f64 = std::str::from_utf8(&self.bytes[den_start..self.pos])
                                .map_err(|_| "Syntax error")?
                                .parse()
                                .map_err(|_| "Syntax error")?;
                            if den == 0.0 {
                                return Err("Divide by zero");
                            }
                            return Ok(base_val + num / den);
                        }
                    }
                    self.pos = save;
                }
                Ok(base_val)
            }
            _ => Err("Syntax error"),
        }
    }
}

// ============================================================================
// Pure-Rust Programmer (i64) Expression Evaluator (Bitwise + Order of Ops)
// ============================================================================

/// Evaluates a 64-bit integer expression in `default_base` with full C-style
/// operator precedence (`*`/`/`/`%`, `+`/`-`, `<<`/`>>`, `&`, `^`, `|`),
/// unary `-`/`~`, and parentheses.
pub fn eval_programmer(input: &str, default_base: CalcBase) -> Result<i64, &'static str> {
    let mut p = ProgParser {
        bytes: input.as_bytes(),
        pos: 0,
        default_base,
    };
    let val = p.parse_bit_or()?;
    p.skip_ws();
    if p.pos < p.bytes.len() {
        return Err("Syntax error");
    }
    Ok(val)
}

struct ProgParser<'a> {
    bytes: &'a [u8],
    pos: usize,
    default_base: CalcBase,
}

impl<'a> ProgParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn peek_two(&mut self) -> Option<(u8, u8)> {
        self.skip_ws();
        if self.pos + 1 < self.bytes.len() {
            Some((self.bytes[self.pos], self.bytes[self.pos + 1]))
        } else {
            None
        }
    }

    fn parse_bit_or(&mut self) -> Result<i64, &'static str> {
        let mut lhs = self.parse_bit_xor()?;
        while self.peek() == Some(b'|') {
            self.pos += 1;
            lhs |= self.parse_bit_xor()?;
        }
        Ok(lhs)
    }

    fn parse_bit_xor(&mut self) -> Result<i64, &'static str> {
        let mut lhs = self.parse_bit_and()?;
        while self.peek() == Some(b'^') {
            self.pos += 1;
            lhs ^= self.parse_bit_and()?;
        }
        Ok(lhs)
    }

    fn parse_bit_and(&mut self) -> Result<i64, &'static str> {
        let mut lhs = self.parse_shift()?;
        while self.peek() == Some(b'&') {
            self.pos += 1;
            lhs &= self.parse_shift()?;
        }
        Ok(lhs)
    }

    fn parse_shift(&mut self) -> Result<i64, &'static str> {
        let mut lhs = self.parse_add_sub()?;
        loop {
            match self.peek_two() {
                Some((b'<', b'<')) => {
                    self.pos += 2;
                    let rhs = self.parse_add_sub()?;
                    lhs = lhs.wrapping_shl((rhs & 63) as u32);
                }
                Some((b'>', b'>')) => {
                    self.pos += 2;
                    let rhs = self.parse_add_sub()?;
                    lhs = lhs.wrapping_shr((rhs & 63) as u32);
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_add_sub(&mut self) -> Result<i64, &'static str> {
        let mut lhs = self.parse_mul_div()?;
        while let Some(op) = self.peek() {
            if op == b'+' || op == b'-' {
                self.pos += 1;
                let rhs = self.parse_mul_div()?;
                lhs = if op == b'+' {
                    lhs.wrapping_add(rhs)
                } else {
                    lhs.wrapping_sub(rhs)
                };
            } else {
                break;
            }
        }
        Ok(lhs)
    }

    fn parse_mul_div(&mut self) -> Result<i64, &'static str> {
        let mut lhs = self.parse_unary()?;
        while let Some(op) = self.peek() {
            if op == b'*' || op == b'/' || op == b'%' {
                self.pos += 1;
                let rhs = self.parse_unary()?;
                lhs = match op {
                    b'*' => lhs.wrapping_mul(rhs),
                    b'/' => {
                        if rhs == 0 {
                            return Err("Division by zero");
                        }
                        lhs.wrapping_div(rhs)
                    }
                    _ => {
                        if rhs == 0 {
                            return Err("Modulo by zero");
                        }
                        lhs.wrapping_rem(rhs)
                    }
                };
            } else {
                break;
            }
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<i64, &'static str> {
        match self.peek() {
            Some(b'-') => {
                self.pos += 1;
                Ok(self.parse_unary()?.wrapping_neg())
            }
            Some(b'~') => {
                self.pos += 1;
                Ok(!self.parse_unary()?)
            }
            Some(b'+') => {
                self.pos += 1;
                self.parse_unary()
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Result<i64, &'static str> {
        match self.peek() {
            Some(b'(') => {
                self.pos += 1;
                let val = self.parse_bit_or()?;
                if self.peek() != Some(b')') {
                    return Err("Missing ')'");
                }
                self.pos += 1;
                Ok(val)
            }
            Some(b) if (b as char).is_ascii_hexdigit() => {
                let start = self.pos;
                let mut radix = self.default_base.radix();
                if self.pos + 2 <= self.bytes.len() && self.bytes[self.pos] == b'0' {
                    match self.bytes[self.pos + 1] {
                        b'x' | b'X' => {
                            radix = 16;
                            self.pos += 2;
                        }
                        b'b' | b'B' if self.default_base != CalcBase::Hex => {
                            radix = 2;
                            self.pos += 2;
                        }
                        b'o' | b'O' => {
                            radix = 8;
                            self.pos += 2;
                        }
                        _ => {}
                    }
                }
                let digits_start = self.pos;
                while self.pos < self.bytes.len() {
                    let c = self.bytes[self.pos] as char;
                    if c.is_digit(radix) {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                if self.pos == digits_start {
                    let _ = start;
                    return Err("Invalid integer literal");
                }
                let s = std::str::from_utf8(&self.bytes[digits_start..self.pos])
                    .map_err(|_| "Invalid integer literal")?;
                // Parse via u64 so 64-bit hex literals like 0xFFFFFFFFFFFFFFFF work cleanly
                u64::from_str_radix(s, radix)
                    .map(|u| u as i64)
                    .map_err(|_| "Integer overflow")
            }
            _ => Err("Expected integer"),
        }
    }
}

/// Returns `true` when `expr` contains a fraction (`/`) — either a simple
/// fraction (`3/8`) or a mixed number (`1 2/3`) — so Standard mode can
/// automatically present the result as a reduced mixed fraction when viable.
fn expr_uses_fractions(expr: &str) -> bool {
    expr.contains('/')
}

/// Converts a finite floating-point number into a reduced mixed fraction string
/// (e.g. `6.9791666667 -> Some("6 47/48")`, `0.625 -> Some("5/8")`,
/// `-0.75 -> Some("-3/4")`, `5.0 -> Some("5")`) via continued-fraction
/// approximation (`max_den = 10_000`, tolerance `1e-9`). Returns `None` when
/// no clean fraction fits (e.g. irrational or very large values).
pub fn format_as_mixed_fraction(val: f64) -> Option<String> {
    if !val.is_finite() || val.abs() > 1e12 {
        return None;
    }
    if val == 0.0 {
        return Some("0".to_string());
    }
    let neg = val < 0.0;
    let abs_v = val.abs();
    let whole = abs_v.floor() as u64;
    let frac = abs_v - (whole as f64);
    if frac < 1e-9 {
        return Some(if neg {
            format!("-{}", whole)
        } else {
            format!("{}", whole)
        });
    }
    if 1.0 - frac < 1e-9 {
        let w = whole + 1;
        return Some(if neg {
            format!("-{}", w)
        } else {
            format!("{}", w)
        });
    }

    // Continued-fraction convergent search up to max_den = 10_000
    const MAX_DEN: u64 = 10_000;
    let mut x = frac;
    let mut p0: u64 = 0;
    let mut q0: u64 = 1;
    let mut p1: u64 = 1;
    let mut q1: u64 = 0;
    let mut best_p = 0u64;
    let mut best_q = 1u64;

    for _ in 0..32 {
        let a = x.floor() as u64;
        let p2 = a.saturating_mul(p1).saturating_add(p0);
        let q2 = a.saturating_mul(q1).saturating_add(q0);
        if q2 > MAX_DEN || q2 == 0 {
            break;
        }
        best_p = p2;
        best_q = q2;
        let approx = (p2 as f64) / (q2 as f64);
        if (approx - frac).abs() < 1e-9 {
            break;
        }
        let rem = x - (a as f64);
        if rem < 1e-12 {
            break;
        }
        p0 = p1;
        q0 = q1;
        p1 = p2;
        q1 = q2;
        x = 1.0 / rem;
    }

    if best_q == 0 || ((best_p as f64) / (best_q as f64) - frac).abs() > 1e-6 {
        return None;
    }

    let sign = if neg { "-" } else { "" };
    if best_p == 0 {
        Some(format!("{}{}", sign, whole))
    } else if best_p == best_q {
        Some(format!("{}{}", sign, whole + 1))
    } else if whole == 0 {
        Some(format!("{}{}/{}", sign, best_p, best_q))
    } else {
        Some(format!("{}{} {}/{}", sign, whole, best_p, best_q))
    }
}

/// Formats an `f64` cleanly without floating-point noise (`0.1 + 0.2 -> "0.3"`).
pub fn format_f64(val: f64) -> String {
    if val == 0.0 {
        return "0".to_string();
    }
    if val.abs() >= 1e14 || (val.abs() < 1e-9 && val != 0.0) {
        return format!("{:.6e}", val);
    }
    let rounded = (val * 1e10).round() / 1e10;
    if (rounded - rounded.trunc()).abs() < 1e-10 {
        return format!("{}", rounded.trunc() as i64);
    }
    let s = format!("{:.10}", rounded);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Formats a 64-bit integer in `base` without grouping (for expressions/copy).
pub fn format_int_in_base(val: i64, base: CalcBase) -> String {
    match base {
        CalcBase::Dec => format!("{}", val),
        CalcBase::Hex => format!("{:X}", val as u64),
        CalcBase::Oct => format!("{:o}", val as u64),
        CalcBase::Bin => format!("{:b}", val as u64),
    }
}

/// Formats a 64-bit integer in `base` with readable digit grouping for the
/// Programmer-mode live conversion panel.
fn format_int_grouped(val: i64, base: CalcBase) -> String {
    let raw = format_int_in_base(val, base);
    match base {
        CalcBase::Dec => raw,
        CalcBase::Hex | CalcBase::Bin => group_from_right(&raw, 4, ' '),
        CalcBase::Oct => group_from_right(&raw, 3, ' '),
    }
}

fn group_from_right(s: &str, step: usize, sep: char) -> String {
    let mut out = String::with_capacity(s.len() + s.len() / step);
    let len = s.len();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (len - i).is_multiple_of(step) {
            out.push(sep);
        }
        out.push(ch);
    }
    out
}

/// Extracts the trailing top-level binary `(operator, rhs)` from an expression
/// so repeated `Enter`/`=` presses reapply the last operation (e.g. `6*6` ->
/// `("*", "6")`, `1<<1` -> `("<<", "1")`).
fn extract_trailing_op_rhs(expr: &str) -> Option<(String, String)> {
    let bytes = expr.as_bytes();
    let mut depth = 0usize;
    let mut last: Option<(usize, usize)> = None; // (op_start, op_end)
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b'<' if depth == 0 && i + 1 < bytes.len() && bytes[i + 1] == b'<' => {
                last = Some((i, i + 2));
                i += 1;
            }
            b'>' if depth == 0 && i + 1 < bytes.len() && bytes[i + 1] == b'>' => {
                last = Some((i, i + 2));
                i += 1;
            }
            b'+' | b'-' | b'*' | b'/' | b'%' | b'&' | b'|' | b'^' if depth == 0 => {
                // Skip unary +/- at start or directly after another operator / '('
                let prev = expr[..i].trim_end().as_bytes().last().copied();
                let is_unary = matches!(
                    prev,
                    None | Some(
                        b'(' | b'+'
                            | b'-'
                            | b'*'
                            | b'/'
                            | b'%'
                            | b'&'
                            | b'|'
                            | b'^'
                            | b'<'
                            | b'>'
                            | b'e'
                            | b'E'
                    )
                );
                if !is_unary {
                    last = Some((i, i + 1));
                }
            }
            _ => {}
        }
        i += 1;
    }
    let (op_start, op_end) = last?;
    let op = expr[op_start..op_end].to_string();
    let rhs = expr[op_end..].trim().to_string();
    if rhs.is_empty() {
        None
    } else {
        Some((op, rhs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_standard_order_of_operations() {
        assert_eq!(eval_standard("2 + 3 * 4"), Ok(14.0));
        assert_eq!(eval_standard("(2 + 3) * 4"), Ok(20.0));
        assert_eq!(eval_standard("10 - 2 * 3 + 4 / 2"), Ok(6.0));
        assert_eq!(eval_standard("-5 + 3 * -2"), Ok(-11.0));
        assert_eq!(format_f64(eval_standard("0.1 + 0.2").unwrap()), "0.3");
        assert!(eval_standard("10 / 0").is_err());
    }

    #[test]
    fn test_programmer_bitwise_and_bases() {
        assert_eq!(eval_programmer("FF & 0F", CalcBase::Hex), Ok(0x0F));
        assert_eq!(eval_programmer("1 << 8", CalcBase::Dec), Ok(256));
        assert_eq!(eval_programmer("1010 | 0101", CalcBase::Bin), Ok(0b1111));
        assert_eq!(eval_programmer("2 + 3 * 4", CalcBase::Dec), Ok(14));
        assert_eq!(eval_programmer("~0 & FF", CalcBase::Hex), Ok(0xFF));
        assert!(eval_programmer("5 / 0", CalcBase::Dec).is_err());
    }

    #[test]
    fn test_modal_keyboard_flow_and_mode_switch() {
        let mut calc = CalculatorModal::new("Calculator");
        for ch in ['2', '+', '3', '*', '4'] {
            assert_eq!(
                calc.handle_key(KeyCode::Char(ch), KeyModifiers::NONE),
                CalculatorAction::None
            );
        }
        assert_eq!(
            calc.handle_key(KeyCode::Enter, KeyModifiers::NONE),
            CalculatorAction::None
        );
        assert_eq!(calc.formatted_result(), "14");

        // Switch to Programmer mode -> value carries over as 14 (0xE)
        calc.handle_key(KeyCode::Tab, KeyModifiers::NONE);
        assert_eq!(calc.mode, CalcMode::Programmer);
        assert_eq!(calc.prog_value, 14);
        calc.handle_key(KeyCode::Char('h'), KeyModifiers::NONE);
        assert_eq!(calc.formatted_result(), "E");

        // Ctrl+C returns Copy action
        assert_eq!(
            calc.handle_key(KeyCode::Char('c'), KeyModifiers::CONTROL),
            CalculatorAction::Copy("E".to_string())
        );

        // Esc closes
        assert_eq!(
            calc.handle_key(KeyCode::Esc, KeyModifiers::NONE),
            CalculatorAction::Close
        );
    }

    #[test]
    fn test_backspace_to_empty_resets_to_zero() {
        let mut calc = CalculatorModal::new("Calculator");
        for ch in ['1', '2', '3', '4', '5'] {
            calc.handle_key(KeyCode::Char(ch), KeyModifiers::NONE);
        }
        assert_eq!(calc.formatted_result(), "12345");
        for _ in 0..5 {
            calc.handle_key(KeyCode::Backspace, KeyModifiers::NONE);
        }
        assert!(calc.expr.is_empty());
        assert_eq!(calc.formatted_result(), "0");

        // Double-AC clears paper-tape history on the second press
        for ch in ['2', '+', '2'] {
            calc.handle_key(KeyCode::Char(ch), KeyModifiers::NONE);
        }
        calc.handle_key(KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(calc.tape.len(), 1);
        calc.handle_key(KeyCode::Delete, KeyModifiers::NONE);
        assert_eq!(calc.tape.len(), 1);
        assert_eq!(calc.formatted_result(), "0");
        calc.handle_key(KeyCode::Delete, KeyModifiers::NONE);
        assert!(calc.tape.is_empty());
    }

    #[test]
    fn test_arrow_navigation_and_programmer_base_shortcuts() {
        let mut calc = CalculatorModal::new("Calculator");
        // First arrow initializes focus to (2, 0) = '7' in Standard mode
        calc.handle_key(KeyCode::Down, KeyModifiers::NONE);
        calc.handle_key(KeyCode::Char(' '), KeyModifiers::NONE);
        assert_eq!(calc.expr, "7");
        // Move right to '8' and press Enter to activate focused key
        calc.handle_key(KeyCode::Right, KeyModifiers::NONE);
        calc.handle_key(KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(calc.expr, "78");

        // Switch to Programmer mode and cycle bases via '[' / ']' and Alt+B/D/O/H
        calc.handle_key(KeyCode::Tab, KeyModifiers::NONE);
        assert_eq!(calc.base, CalcBase::Dec);
        calc.handle_key(KeyCode::Char('['), KeyModifiers::NONE);
        assert_eq!(calc.base, CalcBase::Hex);
        calc.handle_key(KeyCode::Char(']'), KeyModifiers::NONE);
        assert_eq!(calc.base, CalcBase::Dec);
        calc.handle_key(KeyCode::Char('b'), KeyModifiers::ALT);
        assert_eq!(calc.base, CalcBase::Bin);
        calc.handle_key(KeyCode::Char('d'), KeyModifiers::ALT);
        assert_eq!(calc.base, CalcBase::Dec);
    }

    #[test]
    fn test_repeated_enter_reapplies_last_operation() {
        let mut calc = CalculatorModal::new("Calculator");
        for ch in ['6', '*', '6'] {
            calc.handle_key(KeyCode::Char(ch), KeyModifiers::NONE);
        }
        calc.handle_key(KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(calc.formatted_result(), "36");
        calc.handle_key(KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(calc.formatted_result(), "216");
        calc.handle_key(KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(calc.formatted_result(), "1296");

        // Programmer mode: 1 << 1 -> 2 -> 4 -> 8
        calc.handle_key(KeyCode::Tab, KeyModifiers::NONE);
        calc.handle_key(KeyCode::Delete, KeyModifiers::NONE);
        calc.handle_key(KeyCode::Char('1'), KeyModifiers::NONE);
        calc.handle_key(KeyCode::Char('<'), KeyModifiers::NONE);
        calc.handle_key(KeyCode::Char('1'), KeyModifiers::NONE);
        calc.handle_key(KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(calc.formatted_result(), "2");
        calc.handle_key(KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(calc.formatted_result(), "4");
        calc.handle_key(KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(calc.formatted_result(), "8");
    }

    #[test]
    fn test_scientific_notation_and_overflow_message() {
        assert_eq!(eval_standard("1.220703e14 * 5"), Ok(6.103515e14));
        assert!((eval_standard("1e-5 + 2e-5").unwrap() - 3e-5).abs() < 1e-18);
        // Repeated Enter crosses 1e14 into scientific notation without error
        let mut calc = CalculatorModal::new("Calculator");
        for ch in [
            '1', '0', '0', '0', '0', '0', '*', '1', '0', '0', '0', '0', '0',
        ] {
            calc.handle_key(KeyCode::Char(ch), KeyModifiers::NONE);
        }
        calc.handle_key(KeyCode::Enter, KeyModifiers::NONE); // 1e10
        calc.handle_key(KeyCode::Enter, KeyModifiers::NONE); // 1e15 -> scientific notation
        assert!(calc.error.is_none());
        assert!(calc.formatted_result().contains('e'));
        calc.handle_key(KeyCode::Enter, KeyModifiers::NONE); // 1e20 -> parses scientific notation!
        assert!(calc.error.is_none());
        assert_eq!(eval_standard("1e308 * 10"), Err("Overflow"));
    }

    #[test]
    fn test_convert_mode_text_and_units() {
        let mut calc = CalculatorModal::new("Calculator");
        // Tab twice: Standard -> Programmer -> Convert
        calc.handle_key(KeyCode::Tab, KeyModifiers::NONE);
        assert_eq!(calc.mode, CalcMode::Programmer);
        calc.handle_key(KeyCode::Tab, KeyModifiers::NONE);
        assert_eq!(calc.mode, CalcMode::Convert);

        // Text -> Hex
        for ch in ['A', 'B'] {
            calc.handle_key(KeyCode::Char(ch), KeyModifiers::NONE);
        }
        assert_eq!(calc.formatted_result(), "41 42");

        // Switch to Length (default mi -> km) and convert 1 mi
        calc.set_convert_category(ConvertCategory::Length);
        calc.handle_key(KeyCode::Char('1'), KeyModifiers::NONE);
        assert_eq!(calc.formatted_result(), "1.609344");

        // Swap units (km -> mi)
        calc.handle_key(KeyCode::Char('s'), KeyModifiers::NONE);
        assert_eq!(calc.conv_from_idx, 3);
        assert_eq!(calc.conv_to_idx, 7);

        // Ratio mode: 1/4 : 1 = ? : 2.5 -> C = 0.625
        calc.set_convert_category(ConvertCategory::Ratio);
        calc.ratio_fields = [
            "1/4".to_string(),
            "1".to_string(),
            String::new(),
            "2.5".to_string(),
        ];
        assert_eq!(calc.formatted_result(), "0.625");

        // Tab wraps back to Standard
        calc.handle_key(KeyCode::Tab, KeyModifiers::NONE);
        assert_eq!(calc.mode, CalcMode::Standard);
    }

    #[test]
    fn test_standard_mixed_fractions_and_xy_toggle() {
        let mut calc = CalculatorModal::new("Calculator");
        // Mixed-number addition: 1 2/3 + 5 5/16 = 6 47/48 (auto-displays as fraction!)
        for ch in "1 2/3+5 5/16".chars() {
            calc.handle_key(KeyCode::Char(ch), KeyModifiers::NONE);
        }
        calc.handle_key(KeyCode::Enter, KeyModifiers::NONE);
        assert!(calc.show_fraction);
        assert_eq!(calc.formatted_result(), "6 47/48");

        // Pressing 'f' ([X/Y]) toggles to decimal and back
        calc.handle_key(KeyCode::Char('f'), KeyModifiers::NONE);
        assert!(!calc.show_fraction);
        assert!(calc.formatted_result().starts_with("6.97916"));
        calc.handle_key(KeyCode::Char('f'), KeyModifiers::NONE);
        assert!(calc.show_fraction);
        assert_eq!(calc.formatted_result(), "6 47/48");

        // Decimal input stays decimal until [X/Y] is toggled
        calc.handle_key(KeyCode::Delete, KeyModifiers::NONE);
        for ch in "2.5+3.75".chars() {
            calc.handle_key(KeyCode::Char(ch), KeyModifiers::NONE);
        }
        calc.handle_key(KeyCode::Enter, KeyModifiers::NONE);
        assert!(!calc.show_fraction);
        assert_eq!(calc.formatted_result(), "6.25");
        calc.handle_key(KeyCode::Char('f'), KeyModifiers::NONE);
        assert_eq!(calc.formatted_result(), "6 1/4");

        // Negative mixed number: -1 1/2 + 3/4 = -3/4
        calc.handle_key(KeyCode::Delete, KeyModifiers::NONE);
        for ch in "-1 1/2+3/4".chars() {
            calc.handle_key(KeyCode::Char(ch), KeyModifiers::NONE);
        }
        calc.handle_key(KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(calc.formatted_result(), "-3/4");
    }

    #[test]
    fn test_close_button_click_matches_outer_window_border() {
        let mut calc = CalculatorModal::new("Calculator");
        let area = Rect::new(0, 0, 100, 40);
        let win = calc.dialog_rect(area);
        let close_x = win.x + win.width - 4;

        // Clicking `[`, `X`, and `]` on the top border all close the modal
        for col in close_x..=close_x + 2 {
            let ev = MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: col,
                row: win.y,
                modifiers: KeyModifiers::NONE,
            };
            assert_eq!(calc.handle_mouse(ev, area), CalculatorAction::Close);
        }

        // Clicking inside the top padding row below [X] must NOT close the modal
        let miss = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: close_x + 1,
            row: win.y + 1,
            modifiers: KeyModifiers::NONE,
        };
        assert_eq!(calc.handle_mouse(miss, area), CalculatorAction::None);
    }
}

//! Modal dialog framework and visual pickers.

pub mod background_config;
pub mod calculator;
pub mod clock;
pub mod color_picker;
pub mod confirm;
pub mod converter;
pub mod datetime;
pub mod file_picker;
pub mod frame;
pub mod grid_picker;
pub mod help;
pub mod input;
pub mod interactive_md;
pub mod message;
pub mod mouse_config;
pub mod note_conflict;
pub mod note_editor;
pub mod note_viewer;
pub mod radio;
pub mod stream_output;
pub mod theme_picker;
pub mod toggle;

pub use background_config::{
    BackgroundConfigAction, BackgroundConfigModal, BackgroundFocus, FALLBACK_MODE_OPTIONS,
    MODE_OPTIONS, SCALING_OPTIONS,
};
pub use calculator::{
    eval_programmer, eval_standard, format_f64, format_int_in_base, CalcBase, CalcMode,
    CalculatorAction, CalculatorModal,
};
pub use clock::{
    format_hms, format_stopwatch, is_ssh_session, osc_notification_sequence, trigger_timer_alert,
    trigger_timer_alert_ex, BackgroundTimerAlarmGuard, ClockAction, ClockModal, ClockRuntimeState,
    ClockTab, StopwatchLap,
};
pub use color_picker::{
    collect_theme_colors, format_picker_color_code, ColorPickerModal, ColorPickerTab,
};
pub use confirm::{ConfirmChoice, ConfirmModal};
pub use converter::{
    convert_unit, decode_text, encode_text_all, simplify_ratio, solve_ratio, ConvertCategory,
    RatioSolution, TextEncodedView, TextEncodingMode, UnitDef,
};
pub use datetime::{
    CalendarEvent, CalendarWidget, DatePickerModal, DateTimeFocus, DateTimePickerAction,
    DateTimePickerModal, DateValue, FirstWeekday, TimeEvent, TimeField, TimePickerModal, TimeValue,
    TimeWidget,
};
pub use file_picker::{FilePickerFocus, FilePickerModal};
pub use frame::{
    compute_modal_inner, compute_modal_rect, draw_box_drop_shadow, is_close_button_clicked,
    is_window_close_button_clicked, render_animated_modal_frame, render_modal_frame,
    render_modal_scrollbar, render_modal_with_layout, solve_modal_in_area,
};
pub use grid_picker::{AsciiGridModal, ColorGridModal};
pub use help::HelpModal;
pub use input::{wrap_prompt_text, InputFocus, InputModal};
pub use interactive_md::{
    FormFocus, InputFieldState, InteractiveFormAction, InteractiveMarkdownModal,
};
pub use message::MessageModal;
pub use mouse_config::{MouseConfigAction, MouseConfigModal, MouseFocus, MOUSE_SPEED_PRESETS};
pub use note_conflict::{NoteConflictChoice, NoteConflictModal};
pub use note_editor::{NoteEditorAction, NoteEditorModal};
pub use note_viewer::{wrap_footer_tokens, NoteViewerAction, NoteViewerModal};
pub use radio::RadioModal;
pub use stream_output::{StreamOutputAction, StreamOutputModal, StreamOutputMsg};
pub use theme_picker::ThemePickerModal;
pub use toggle::{ToggleChoice, ToggleModal};

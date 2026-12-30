//! Modular Date, Time, and Date-Time pickers built from reusable widgets.
//!
//! - [`math`]: Zero-dependency Gregorian calendar & wall-clock math (`DateValue`, `TimeValue`, `FirstWeekday`).
//! - [`calendar_widget`]: Reusable interactive monthly grid (`CalendarWidget`).
//! - [`time_widget`]: Reusable interactive time spinner (`TimeWidget`).
//! - [`pickers`]: Thin, layout-driven modals (`DatePickerModal`, `TimePickerModal`, `DateTimePickerModal`).

pub mod calendar_widget;
pub mod math;
pub mod pickers;
pub mod time_widget;

pub use calendar_widget::{CalendarEvent, CalendarWidget};
pub use math::{DateValue, FirstWeekday, TimeValue};
pub use pickers::{
    DatePickerModal, DateTimeFocus, DateTimePickerAction, DateTimePickerModal, TimePickerModal,
};
pub use time_widget::{TimeEvent, TimeField, TimeWidget};

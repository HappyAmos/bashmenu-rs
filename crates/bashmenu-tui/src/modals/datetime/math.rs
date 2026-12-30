//! Zero-dependency Gregorian calendar and wall-clock math helpers shared by
//! [`super::CalendarWidget`], [`super::TimeWidget`], and the Date/Time pickers.

use bashmenu_core::current_local_clock;

/// First day of the week displayed in a calendar grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FirstWeekday {
    /// Weeks start on Sunday (`Su Mo Tu We Th Fr Sa`).
    #[default]
    Sunday,
    /// Weeks start on Monday (`Mo Tu We Th Fr Sa Su`).
    Monday,
}

impl FirstWeekday {
    /// Toggles between Sunday-first and Monday-first.
    pub const fn toggle(self) -> Self {
        match self {
            Self::Sunday => Self::Monday,
            Self::Monday => Self::Sunday,
        }
    }

    /// Two-letter weekday column headers in display order.
    pub const fn headers(self) -> [&'static str; 7] {
        match self {
            Self::Sunday => ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"],
            Self::Monday => ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"],
        }
    }
}

/// Calendar date (`YYYY-MM-DD`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct DateValue {
    /// Full Gregorian year (e.g. `2026`).
    pub year: i32,
    /// Month `1..=12`.
    pub month: u32,
    /// Day of month `1..=31`.
    pub day: u32,
}

impl DateValue {
    /// Constructs a clamped, valid calendar date (`year` in `1..=9999`).
    pub fn new(year: i32, month: u32, day: u32) -> Self {
        let y = year.clamp(1, 9999);
        let m = month.clamp(1, 12);
        let d = day.clamp(1, days_in_month(y, m));
        Self {
            year: y,
            month: m,
            day: d,
        }
    }

    /// Returns today's local date from the system clock.
    pub fn today() -> Self {
        let now = current_local_clock();
        Self::new(now.year, now.month, now.day)
    }

    /// Parses an ISO date string (`YYYY-MM-DD`).
    pub fn parse_iso(s: &str) -> Option<Self> {
        let mut parts = s.trim().split('-');
        let ys = parts.next()?;
        let ms = parts.next()?;
        let ds = parts.next()?;
        if parts.next().is_some()
            || ys.is_empty()
            || ms.is_empty()
            || ds.is_empty()
            || !ys.bytes().all(|b| b.is_ascii_digit())
            || !ms.bytes().all(|b| b.is_ascii_digit())
            || !ds.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let y: i32 = ys.parse().ok()?;
        let m: u32 = ms.parse().ok()?;
        let d: u32 = ds.parse().ok()?;
        if !(1..=9999).contains(&y) || !(1..=12).contains(&m) {
            return None;
        }
        if d == 0 || d > days_in_month(y, m) {
            return None;
        }
        Some(Self {
            year: y,
            month: m,
            day: d,
        })
    }

    /// Formats as `YYYY-MM-DD`.
    pub fn format_iso(self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    /// Formats as a readable preview label (e.g. `Mon, Dec 28, 2026`).
    pub fn format_human(self) -> String {
        let wd = weekday_short_name(weekday_sun0(self.year, self.month, self.day));
        let mon = month_short_name(self.month);
        format!("{}, {} {}, {:04}", wd, mon, self.day, self.year)
    }

    /// Shifts this date by `delta` days (positive or negative), clamped to `0001-01-01..=9999-12-31`.
    pub fn add_days(self, delta: i64) -> Self {
        let jdn = civil_to_days(self.year, self.month, self.day).saturating_add(delta);
        let min_jdn = civil_to_days(1, 1, 1);
        let max_jdn = civil_to_days(9999, 12, 31);
        let (y, m, d) = days_to_civil(jdn.clamp(min_jdn, max_jdn));
        Self {
            year: y,
            month: m,
            day: d,
        }
    }

    /// Shifts this date by `delta_months`, clamping the day to the target month's length.
    pub fn add_months(self, delta_months: i32) -> Self {
        let total = (self.year as i64) * 12 + (self.month as i64 - 1) + (delta_months as i64);
        let min_total = 12i64; // 0001-01
        let max_total = 9999i64 * 12 + 11; // 9999-12
        let clamped = total.clamp(min_total, max_total);
        let y = clamped.div_euclid(12) as i32;
        let m = (clamped.rem_euclid(12) + 1) as u32;
        Self::new(y, m, self.day)
    }

    /// Shifts this date by `delta_years`, clamping Feb 29 to Feb 28 on non-leap years.
    pub fn add_years(self, delta_years: i32) -> Self {
        let y = self.year.saturating_add(delta_years).clamp(1, 9999);
        Self::new(y, self.month, self.day)
    }
}

/// Wall-clock time of day (`00:00:00..=23:59:59`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct TimeValue {
    /// 24-hour clock hour `0..=23`.
    pub hour: u32,
    /// Minute `0..=59`.
    pub minute: u32,
    /// Second `0..=59`.
    pub second: u32,
}

impl TimeValue {
    /// Constructs a clamped valid time.
    pub fn new(hour: u32, minute: u32, second: u32) -> Self {
        Self {
            hour: hour.min(23),
            minute: minute.min(59),
            second: second.min(59),
        }
    }

    /// Returns the current local wall-clock time.
    pub fn now() -> Self {
        let now = current_local_clock();
        Self::new(now.hour, now.minute, now.second)
    }

    /// Parses `HH:MM`, `HH:MM:SS`, or `hh:mm AM/PM` / `hh:mm:ss AM/PM`.
    pub fn parse_str(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        let upper = trimmed.to_ascii_uppercase();
        let (time_part, ampm) = if let Some(rest) = upper.strip_suffix("AM") {
            (rest.trim(), Some(false))
        } else if let Some(rest) = upper.strip_suffix("PM") {
            (rest.trim(), Some(true))
        } else {
            (upper.as_str(), None)
        };

        let mut parts = time_part.split(':');
        let hs = parts.next()?.trim();
        let ms = parts.next()?.trim();
        let ss = parts.next().map(str::trim);
        if parts.next().is_some()
            || hs.is_empty()
            || ms.is_empty()
            || !hs.bytes().all(|b| b.is_ascii_digit())
            || !ms.bytes().all(|b| b.is_ascii_digit())
            || ss.is_some_and(|x| x.is_empty() || !x.bytes().all(|b| b.is_ascii_digit()))
        {
            return None;
        }
        let h_raw: u32 = hs.parse().ok()?;
        let m: u32 = ms.parse().ok()?;
        let s: u32 = match ss {
            Some(sec) => sec.parse().ok()?,
            None => 0,
        };
        if m > 59 || s > 59 {
            return None;
        }

        let h24 = match ampm {
            Some(is_pm) => {
                if !(1..=12).contains(&h_raw) {
                    return None;
                }
                match (h_raw, is_pm) {
                    (12, false) => 0,
                    (12, true) => 12,
                    (h, false) => h,
                    (h, true) => h + 12,
                }
            }
            None => {
                if h_raw > 23 {
                    return None;
                }
                h_raw
            }
        };

        Some(Self {
            hour: h24,
            minute: m,
            second: s,
        })
    }

    /// Returns `(hour_12, is_pm)` where `hour_12` is `1..=12`.
    pub const fn to_12h(self) -> (u32, bool) {
        let is_pm = self.hour >= 12;
        let h12 = match self.hour % 12 {
            0 => 12,
            h => h,
        };
        (h12, is_pm)
    }

    /// Updates `self.hour` from a 12-hour value (`1..=12`) and `is_pm` flag.
    pub fn set_12h(&mut self, hour_12: u32, is_pm: bool) {
        let h = hour_12.clamp(1, 12);
        self.hour = match (h, is_pm) {
            (12, false) => 0,
            (12, true) => 12,
            (x, false) => x,
            (x, true) => x + 12,
        };
    }

    /// Formats the time using either 24-hour (`HH:MM` / `HH:MM:SS`) or 12-hour (`hh:mm AM/PM`).
    pub fn format(self, use_24h: bool, show_seconds: bool) -> String {
        if use_24h {
            if show_seconds {
                format!("{:02}:{:02}:{:02}", self.hour, self.minute, self.second)
            } else {
                format!("{:02}:{:02}", self.hour, self.minute)
            }
        } else {
            let (h12, is_pm) = self.to_12h();
            let suffix = if is_pm { "PM" } else { "AM" };
            if show_seconds {
                format!(
                    "{:02}:{:02}:{:02} {}",
                    h12, self.minute, self.second, suffix
                )
            } else {
                format!("{:02}:{:02} {}", h12, self.minute, suffix)
            }
        }
    }
}

/// Returns `true` if `year` is a Gregorian leap year.
pub const fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

/// Number of days in `(year, month)` (`month` in `1..=12`).
pub const fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Returns the day of week (`0 = Sunday ..= 6 = Saturday`) for a Gregorian date.
pub const fn weekday_sun0(year: i32, month: u32, day: u32) -> u32 {
    // 1970-01-01 was a Thursday (4).
    let days = civil_to_days(year, month, day);
    (days + 4).rem_euclid(7) as u32
}

/// Returns the 0-based column index (`0..=6`) for the 1st of `(year, month)`
/// given `first_weekday`.
pub const fn first_day_offset(year: i32, month: u32, first_weekday: FirstWeekday) -> u32 {
    let sun0 = weekday_sun0(year, month, 1);
    match first_weekday {
        FirstWeekday::Sunday => sun0,
        FirstWeekday::Monday => (sun0 + 6) % 7,
    }
}

/// Full English month name (`1..=12`).
pub const fn month_name(month: u32) -> &'static str {
    match month {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "Unknown",
    }
}

/// Short 3-letter month name (`1..=12`).
pub const fn month_short_name(month: u32) -> &'static str {
    match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        12 => "Dec",
        _ => "???",
    }
}

/// Short 3-letter weekday name (`0 = Sun ..= 6 = Sat`).
pub const fn weekday_short_name(sun0: u32) -> &'static str {
    match sun0 % 7 {
        0 => "Sun",
        1 => "Mon",
        2 => "Tue",
        3 => "Wed",
        4 => "Thu",
        5 => "Fri",
        6 => "Sat",
        _ => "???",
    }
}

/// Howard Hinnant's civil-to-days algorithm (days since 1970-01-01).
const fn civil_to_days(year: i32, month: u32, day: u32) -> i64 {
    let y = year as i64 - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = month as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + (day as u64) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + (doe as i64) - 719_468
}

/// Howard Hinnant's days-to-civil inverse algorithm (days since 1970-01-01).
const fn days_to_civil(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + if m <= 2 { 1 } else { 0 }) as i32;
    (year, m as u32, d as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leap_year_and_month_lengths() {
        assert!(is_leap_year(2024));
        assert!(!is_leap_year(2026));
        assert!(!is_leap_year(1900));
        assert!(is_leap_year(2000));
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2026, 2), 28);
        assert_eq!(days_in_month(2026, 12), 31);
    }

    #[test]
    fn weekday_and_roundtrip() {
        // 2026-12-28 is a Monday (1)
        assert_eq!(weekday_sun0(2026, 12, 28), 1);
        assert_eq!(first_day_offset(2026, 12, FirstWeekday::Sunday), 2); // Dec 1 2026 is Tue
        assert_eq!(first_day_offset(2026, 12, FirstWeekday::Monday), 1);

        let d = DateValue::new(2026, 12, 28);
        assert_eq!(d.add_days(4), DateValue::new(2027, 1, 1));
        assert_eq!(d.add_days(-28), DateValue::new(2026, 11, 30));
        assert_eq!(
            DateValue::new(2024, 2, 29).add_years(1),
            DateValue::new(2025, 2, 28)
        );
        assert_eq!(
            DateValue::new(2026, 1, 31).add_months(1),
            DateValue::new(2026, 2, 28)
        );
    }

    #[test]
    fn time_parsing_and_formatting() {
        let t = TimeValue::new(0, 5, 9);
        assert_eq!(t.format(false, false), "12:05 AM");
        assert_eq!(t.format(false, true), "12:05:09 AM");
        assert_eq!(t.format(true, false), "00:05");
        assert_eq!(t.format(true, true), "00:05:09");

        assert_eq!(
            TimeValue::parse_str("12:30 AM"),
            Some(TimeValue::new(0, 30, 0))
        );
        assert_eq!(
            TimeValue::parse_str("12:30 PM"),
            Some(TimeValue::new(12, 30, 0))
        );
        assert_eq!(
            TimeValue::parse_str("1:05 PM"),
            Some(TimeValue::new(13, 5, 0))
        );
        assert_eq!(
            TimeValue::parse_str("23:59:58"),
            Some(TimeValue::new(23, 59, 58))
        );
        assert_eq!(TimeValue::parse_str("25:00"), None);
        assert_eq!(TimeValue::parse_str("0:00 AM"), None);
        assert_eq!(TimeValue::parse_str("13:00 PM"), None);
        assert_eq!(TimeValue::parse_str("+1:05"), None);
    }

    #[test]
    fn date_parse_human_and_boundary_clamping() {
        assert_eq!(
            DateValue::parse_iso("2026-12-28"),
            Some(DateValue::new(2026, 12, 28))
        );
        assert_eq!(DateValue::parse_iso("+2026-12-28"), None);
        assert_eq!(DateValue::parse_iso("2026-02-29"), None);
        assert_eq!(
            DateValue::new(2026, 12, 28).format_human(),
            "Mon, Dec 28, 2026"
        );

        // Saturating clamping at Gregorian limits
        assert_eq!(
            DateValue::new(2026, 12, 28).add_days(i64::MAX),
            DateValue::new(9999, 12, 31)
        );
        assert_eq!(
            DateValue::new(2026, 12, 28).add_days(i64::MIN),
            DateValue::new(1, 1, 1)
        );

        // 12-hour midnight / noon round-trip
        let mut t = TimeValue::new(0, 0, 0);
        assert_eq!(t.to_12h(), (12, false));
        t.set_12h(12, true);
        assert_eq!(t.hour, 12);
        assert_eq!(t.to_12h(), (12, true));
        t.set_12h(12, false);
        assert_eq!(t.hour, 0);
    }
}

//! Time helpers with the PHP twin's shapes: ISO 8601 in UTC (`toIso8601String`), epoch seconds
//! and milliseconds, and Carbon's lenient parse.

use laravel::time::{Timestamp, ToSpan, civil};

/// The application's clock, as a timestamp.
pub(crate) fn now() -> Timestamp {
    laravel::now().timestamp()
}

/// `at` as `2026-11-15T09:46:40+00:00` (Carbon's `toIso8601String()` in UTC).
#[must_use]
pub fn iso(at: Timestamp) -> String {
    at.strftime("%Y-%m-%dT%H:%M:%S+00:00").to_string()
}

/// Epoch seconds, as a timestamp.
pub(crate) fn from_epoch(seconds: i64) -> Option<Timestamp> {
    Timestamp::from_second(seconds).ok()
}

/// Epoch milliseconds, as a timestamp (`Carbon::createFromTimestampMs`).
pub(crate) fn from_epoch_ms(milliseconds: i64) -> Option<Timestamp> {
    Timestamp::from_millisecond(milliseconds).ok()
}

/// `at` truncated to its second (`startOfSecond()`).
pub(crate) fn second(at: Timestamp) -> Timestamp {
    Timestamp::from_second(at.as_second()).unwrap_or(at)
}

/// Whole days from `from` to `to` (negative when `to` is earlier), as Carbon's
/// `diffInDays(absolute: false)` truncates.
pub(crate) fn days_between(from: Timestamp, to: Timestamp) -> i64 {
    (to.as_second() - from.as_second()) / 86_400
}

/// `at` plus `days` days.
pub(crate) fn plus_days(at: Timestamp, days: i64) -> Timestamp {
    at.checked_add(days.saturating_mul(24).hours()).unwrap_or(at)
}

/// Carbon's lenient `parse` of a provider or snapshot date: RFC 3339 with any offset, or a
/// date and time without one (read as UTC, the application's time zone).
pub(crate) fn parse_loose(text: &str) -> Option<Timestamp> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if let Ok(at) = text.parse::<Timestamp>() {
        return Some(at);
    }
    if let Ok(at) = text.replace(' ', "T").parse::<Timestamp>() {
        return Some(at);
    }
    if let Ok(at) = text.parse::<civil::DateTime>() {
        return at
            .to_zoned_datetime(laravel::time::tz::TimeZone::UTC)
            .ok()
            .map(|zoned| zoned.timestamp());
    }
    text.parse::<civil::Date>()
        .ok()
        .and_then(|date| date.to_zoned_datetime(laravel::time::tz::TimeZone::UTC).ok())
        .map(|zoned| zoned.timestamp())
}

/// `at` plus one calendar month in UTC (Carbon's `addMonth()`, which overflows: Jan 31 → Mar 3).
pub(crate) fn plus_month(at: Timestamp) -> Timestamp {
    let utc = at.to_zoned_datetime(laravel::time::tz::TimeZone::UTC);
    let date = utc.date();
    let (year, month) = if date.month() == 12 {
        (date.year() + 1, 1)
    } else {
        (date.year(), date.month() + 1)
    };
    let first = civil::date(year, month, 1);
    let Ok(target) = first.checked_add(i64::from(date.day() - 1).days()) else {
        return at;
    };
    target
        .to_datetime(utc.time())
        .to_zoned_datetime(laravel::time::tz::TimeZone::UTC)
        .map_or(at, |zoned| zoned.timestamp())
}

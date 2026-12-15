//! Time helpers with the PHP twin's shapes: ISO 8601 in UTC (`toIso8601String`), epoch seconds
//! and milliseconds, and Carbon's lenient parse.

use laravel::time::{Span, Timestamp, ToSpan, civil};

/// The application's clock, as a timestamp; the system clock outside an application, so the
/// model helpers and test builders that read it never panic there.
pub(crate) fn now() -> Timestamp {
    if package_toolkit_for_rust_laravel::app::is_running() {
        laravel::now().timestamp()
    } else {
        Timestamp::now()
    }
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

/// jiff's largest span in seconds and in hours (about 20,000 years); its `ToSpan` panics past them.
const MAX_SPAN_SECONDS: i64 = 631_107_417_600;
const MAX_SPAN_HOURS: i64 = 175_307_616;

/// `seconds` as a span, clamped to jiff's range: a config value past it (PHP takes any int)
/// reads as the longest span, never a panic.
pub(crate) fn seconds(seconds: i64) -> Span {
    seconds.clamp(-MAX_SPAN_SECONDS, MAX_SPAN_SECONDS).seconds()
}

/// `at` plus `days` days, for a query window. Past the range the latest timestamp (Carbon's
/// far-future date); a window reaching before 1970 ends there, inside every database's range,
/// since nothing in the app's past is older.
pub(crate) fn plus_days(at: Timestamp, days: i64) -> Timestamp {
    let hours = days.saturating_mul(24).clamp(-MAX_SPAN_HOURS, MAX_SPAN_HOURS);
    at.checked_add(hours.hours())
        .unwrap_or(if days < 0 {
            Timestamp::UNIX_EPOCH
        } else {
            Timestamp::MAX
        })
        .max(Timestamp::UNIX_EPOCH)
}

/// `at` minus `seconds`, or `None` when that reaches before 1970: nothing stored is that old,
/// and PostgreSQL refuses a timestamp before 4713 BC.
pub(crate) fn minus_seconds(at: Timestamp, seconds: i64) -> Option<Timestamp> {
    at.checked_sub(self::seconds(seconds))
        .ok()
        .filter(|earlier| *earlier >= Timestamp::UNIX_EPOCH)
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

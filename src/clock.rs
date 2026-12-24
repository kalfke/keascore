//! Times are Unix ms everywhere, as in the API. Dates are only for the addresses of the sources.

use jiff::{Timestamp, civil::Date, tz::TimeZone};

pub const MINUTE: i64 = 60_000;
pub const HOUR: i64 = 60 * MINUTE;
pub const DAY: i64 = 24 * HOUR;

pub fn now() -> i64 {
    Timestamp::now().as_millisecond()
}

/// The date in UTC.
pub fn date(ms: i64) -> Date {
    Timestamp::from_millisecond(ms)
        .unwrap_or_default()
        .to_zoned_datetime(TimeZone::UTC)
        .date()
}

pub fn today() -> Date {
    date(now())
}

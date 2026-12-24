//! One module for each source: where to ask, and how to read the answer. No module sends a
//! request itself; see `fetch.rs`.

pub mod calendar;
pub mod details;
pub mod espn;
pub mod motogp;
pub mod sportsdb;

use chrono::{DateTime, NaiveDateTime};
use serde_json::Value;

/// The text or number at a JSON pointer, or "".
pub fn text(v: &Value, pointer: &str) -> String {
    match v.pointer(pointer) {
        Some(Value::String(s)) => s.trim().to_owned(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

pub fn list<'a>(v: &'a Value, pointer: &str) -> &'a [Value] {
    v.pointer(pointer).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

pub fn flag(v: &Value, pointer: &str) -> bool {
    v.pointer(pointer).and_then(Value::as_bool).unwrap_or(false)
}

/// The time formats of all sources, to Unix ms. Without a zone it is UTC.
pub fn time(s: &str) -> Option<i64> {
    if let Ok(t) = DateTime::parse_from_rfc3339(s) {
        return Some(t.timestamp_millis());
    }
    if let Ok(t) = DateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%z") {
        return Some(t.timestamp_millis());
    }
    ["%Y-%m-%dT%H:%MZ", "%Y-%m-%dT%H:%M:%S"]
        .iter()
        .find_map(|f| NaiveDateTime::parse_from_str(s, f).ok())
        .map(|t| t.and_utc().timestamp_millis())
}

/// `GRAND PRIX OF THAILAND` -> `Grand Prix of Thailand`
pub fn title_case(s: &str) -> String {
    let word = |w: &str| {
        let lower = w.to_lowercase();
        if matches!(lower.as_str(), "of" | "the" | "de") {
            return lower;
        }
        let mut c = lower.chars();
        c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
    };
    s.split_whitespace().map(word).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        let t = 1_798_288_200_000;
        assert_eq!(time("2026-12-26T12:30Z"), Some(t));
        assert_eq!(time("2026-12-26T12:30:00Z"), Some(t));
        assert_eq!(time("2026-12-26T12:30:00"), Some(t));
        assert_eq!(time("2026-12-26T19:30:00+0700"), Some(t));
        assert_eq!(time("TBD"), None);
    }

    #[test]
    fn titles() {
        assert_eq!(title_case("GRAND PRIX OF THAILAND "), "Grand Prix of Thailand");
    }
}

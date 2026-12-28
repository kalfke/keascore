//! The open calendar files of github.com/sportstimes/f1 (MIT licence): F2, F3 and
//! F1 Academy, and a second source for F1, IndyCar, MotoGP and Formula E.

use serde_json::Value;

use super::{list, text, time};
use crate::{catalog::League, model::Event};

pub fn url(folder: &str, year: i16) -> String {
    format!("https://raw.githubusercontent.com/sportstimes/f1/main/_db/{folder}/{year}.json")
}

pub fn events(league: &League, folder: &str, year: i16, root: &Value) -> Vec<Event> {
    let mut out = Vec::new();
    for race in list(root, "/races") {
        let slug = text(race, "/slug");
        let Some(sessions) = race["sessions"].as_object() else {
            continue;
        };
        let cancelled = super::flag(race, "/canceled");
        let tbd = super::flag(race, "/tbc");
        for (key, at) in sessions {
            let Some(start) = at.as_str().and_then(time) else {
                continue;
            };
            let (kind, name) = session(key);
            out.push(Event {
                id: format!("cal:{folder}-{year}-{slug}-{key}"),
                league: league.id.into(),
                sport: "motorsport".into(),
                name,
                start,
                tbd: tbd.then(|| super::espn::day(start).to_string()),
                kind: kind.into(),
                group: text(race, "/name"),
                venue: text(race, "/location"),
                status: if cancelled {
                    crate::model::Status::Cancelled
                } else {
                    Default::default()
                },
                ..Default::default()
            });
        }
    }
    out
}

/// `sprintQualifying` -> (qualifying, Sprint Qualifying)
fn session(key: &str) -> (&'static str, String) {
    let lower = key.to_lowercase();
    let mut name = String::new();
    for c in key.chars() {
        if name.is_empty() {
            name.extend(c.to_uppercase());
        } else {
            if c.is_uppercase()
                || (c.is_ascii_digit() && !name.ends_with(|p: char| p.is_ascii_digit()))
            {
                name.push(' ');
            }
            name.push(c);
        }
    }
    let kind = if lower.contains("quali") {
        "qualifying"
    } else if lower.contains("sprint") {
        "sprint"
    } else if lower.contains("practice")
        || lower.starts_with("fp")
        || lower.contains("test")
        || lower == "warmup"
    {
        "practice"
    } else {
        "race"
    };
    match lower.as_str() {
        "gp" | "race" => name = "Race".into(),
        "feature" => name = "Feature Race".into(),
        _ if lower.starts_with("fp") => name = format!("Practice {}", &lower[2..]),
        _ => {}
    }
    (kind, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_names() {
        let s = |k| session(k);
        assert_eq!(s("gp"), ("race", "Race".into()));
        assert_eq!(s("fp1"), ("practice", "Practice 1".into()));
        assert_eq!(
            s("sprintQualifying"),
            ("qualifying", "Sprint Qualifying".into())
        );
        assert_eq!(s("feature"), ("race", "Feature Race".into()));
        assert_eq!(s("race1"), ("race", "Race 1".into()));
        assert_eq!(s("sprint"), ("sprint", "Sprint".into()));
    }

    #[test]
    fn a_race_without_sessions_or_that_is_cancelled() {
        let l = crate::catalog::leagues()
            .find(|l| matches!(l.source, crate::catalog::Source::Calendar(_)));
        let root = serde_json::json!({"races": [
            {"slug": "a"},
            {"slug": "b", "name": "B", "canceled": true, "sessions": {"gp": "2027-05-01T12:00:00Z", "fp1": "soon"}}]});
        let all = events(&l.unwrap(), "f2", 2027, &root);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].id, "cal:f2-2027-b-gp");
        assert_eq!(all[0].status, crate::model::Status::Cancelled);
    }
}

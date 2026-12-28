//! Compares events with a second source. The first source wins, except when it does not know
//! the time of day; all differences are kept for the "Sources" page.

use std::sync::Arc;

use anyhow::Result;
use serde::Serialize;
use sqlx::SqlitePool;

use crate::{
    clock::HOUR,
    model::{Event, Status},
};

#[derive(Debug, PartialEq)]
pub struct Check {
    pub event: String,
    pub ok: bool,
    pub note: String,
    /// The first source has only the day, and this is the time of the second one.
    pub start: Option<i64>,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Row {
    pub event_id: String,
    pub source: String,
    pub at: i64,
    pub ok: bool,
    pub note: String,
}

/// Finds each event of the second source in ours, and compares the two.
pub fn compare(ours: &[Arc<Event>], theirs: &[Event]) -> Vec<Check> {
    let mut out: Vec<Check> = Vec::new();
    for t in theirs {
        let best = ours
            .iter()
            .filter(|o| o.league == t.league && (o.start - t.start).abs() < 48 * HOUR)
            .filter(|o| same(o, t))
            .min_by_key(|o| (o.start - t.start).abs());
        if let Some(o) = best
            && !out.iter().any(|c| c.event == o.id)
        {
            out.push(check(o, t));
        }
    }
    out
}

fn same(a: &Event, b: &Event) -> bool {
    match (&a.home, &a.away, &b.home, &b.away) {
        (Some(ah), Some(aa), Some(bh), Some(ba)) => {
            same_name(&ah.name, &bh.name) && same_name(&aa.name, &ba.name)
        }
        (None, _, None, _) => a.kind == b.kind && same_session(&a.name, &b.name),
        _ => false,
    }
}

/// `Practice 1` and `Practice 2` are not the same, but `Race` and `Grand Prix` are: their
/// kind is equal, and they have no number.
fn same_session(a: &str, b: &str) -> bool {
    let number = |s: &str| s.chars().rev().find(char::is_ascii_digit);
    number(a) == number(b)
        && a.to_lowercase().contains("sprint") == b.to_lowercase().contains("sprint")
}

/// `FC Barcelona` and `Barcelona`, `Inter Milan` and `Internazionale`
fn same_name(a: &str, b: &str) -> bool {
    let words = |s: &str| -> Vec<String> {
        s.to_lowercase()
            .replace('&', "and")
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| {
                w.len() > 2 && !matches!(*w, "the" | "and" | "afc" | "city" | "united" | "state")
            })
            .map(str::to_owned)
            .collect()
    };
    let (a, b) = (words(a), words(b));
    a.iter().any(|x| {
        b.iter()
            .any(|y| x.starts_with(y.as_str()) || y.starts_with(x.as_str()))
    })
}

fn check(ours: &Event, theirs: &Event) -> Check {
    let mut notes = Vec::new();
    let mut start = None;
    if theirs.tbd.is_none() {
        let minutes = (theirs.start - ours.start) / 60_000;
        if ours.tbd.is_some() {
            start = Some(theirs.start);
            notes.push("start time taken from the second source".to_owned());
        } else if minutes.abs() >= 5 {
            notes.push(format!("start differs by {minutes} min"));
        }
    }
    let ended = |e: &Event| e.status == Status::Finished;
    if let (Some(oh), Some(oa), Some(th), Some(ta)) =
        (&ours.home, &ours.away, &theirs.home, &theirs.away)
        && ended(ours)
        && ended(theirs)
        && !th.score.is_empty()
        && (&oh.score, &oa.score) != (&th.score, &ta.score)
    {
        notes.push(format!(
            "score {}-{}, second source {}-{}",
            oh.score, oa.score, th.score, ta.score
        ));
    }
    Check {
        event: ours.id.clone(),
        ok: notes.is_empty() || start.is_some() && notes.len() == 1,
        note: notes.join("; "),
        start,
    }
}

pub async fn save(db: &SqlitePool, source: &str, checks: &[Check], now: i64) -> Result<()> {
    let mut tx = db.begin().await?;
    for c in checks {
        sqlx::query(
            "INSERT INTO checks (event_id, source, at, ok, note) VALUES (?, ?, ?, ?, ?)
             ON CONFLICT(event_id, source) DO UPDATE SET at = excluded.at, ok = excluded.ok, note = excluded.note",
        )
        .bind(&c.event)
        .bind(source)
        .bind(now)
        .bind(c.ok)
        .bind(&c.note)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn rows(db: &SqlitePool) -> Result<Vec<Row>> {
    let sql = "SELECT event_id, source, at, ok, note FROM checks ORDER BY ok, at DESC LIMIT 500";
    Ok(sqlx::query_as(sql).fetch_all(db).await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Side;

    fn game(id: &str, home: &str, away: &str, start: i64) -> Event {
        let side = |n: &str| {
            Some(Side {
                name: n.into(),
                ..Default::default()
            })
        };
        Event {
            id: id.into(),
            league: "soccer/esp.1".into(),
            kind: "match".into(),
            home: side(home),
            away: side(away),
            start,
            ..Default::default()
        }
    }

    #[test]
    fn finds_the_same_match_and_reports_a_difference() {
        let ours = [
            Arc::new(game("a", "Barcelona", "Real Madrid", 0)),
            Arc::new(game("b", "Internazionale", "Milan", 0)),
        ];
        let c = compare(
            &ours,
            &[game("x", "FC Barcelona", "Real Madrid CF", 30 * 60_000)],
        );
        assert_eq!(c.len(), 1);
        assert_eq!((c[0].event.as_str(), c[0].ok), ("a", false));
        assert_eq!(c[0].note, "start differs by 30 min");
        assert!(compare(&ours, &[game("x", "Sevilla", "Betis", 0)]).is_empty());
        assert!(compare(&ours, &[game("x", "Inter Milan", "AC Milan", 0)])[0].ok);
    }

    #[test]
    fn takes_the_time_that_the_first_source_does_not_have() {
        let mut o = game("a", "Barcelona", "Real Madrid", 0);
        o.tbd = Some("1970-01-01".into());
        let c = compare(
            &[Arc::new(o)],
            &[game("x", "Barcelona", "Real Madrid", 7 * HOUR)],
        );
        assert_eq!((c[0].ok, c[0].start), (true, Some(7 * HOUR)));
    }

    #[test]
    fn sessions_match_by_kind_and_number() {
        assert!(same_session("Race", "Grand Prix"));
        assert!(!same_session("Practice 1", "Practice 2"));
        assert!(!same_session("Qualifying", "Sprint Qualifying"));
    }

    #[test]
    fn a_match_is_not_a_session() {
        let race = |name: &str| Event {
            home: None,
            away: None,
            kind: "race".into(),
            name: name.into(),
            ..game("r", "", "", 0)
        };
        assert!(compare(&[Arc::new(race("Race"))], &[race("Grand Prix")])[0].ok);
        assert!(compare(&[Arc::new(race("Race"))], &[game("x", "Race", "Race", 0)]).is_empty());
    }
}

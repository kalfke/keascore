//! TheSportsDB, a documented API: the leagues that ESPN does not have, and a second source
//! for the others. The free key gives 15 events of a season and 3 of a day, but whole rounds.

use jiff::civil::Date;
use serde_json::Value;

use super::{list, text, time};
use crate::{
    catalog::{self, League},
    model::{Event, Side, Status},
};

/// The answers of all these calls have the same shape.
pub enum Call<'a> {
    /// The next event of the league (free key: only 1), which has the number of the round.
    Next(u32),
    Round(u32, i64, &'a str),
    Season(u32, &'a str),
    Day(u32, Date),
    TeamNext(&'a str),
    TeamLast(&'a str),
}

pub fn url(key: &str, call: &Call) -> String {
    let path = match call {
        Call::Next(l) => format!("eventsnextleague.php?id={l}"),
        Call::Round(l, r, s) => format!("eventsround.php?id={l}&r={r}&s={s}"),
        Call::Season(l, s) => format!("eventsseason.php?id={l}&s={s}"),
        Call::Day(l, d) => format!("eventsday.php?d={d}&l={l}"),
        Call::TeamNext(t) => format!("eventsnext.php?id={t}"),
        Call::TeamLast(t) => format!("eventslast.php?id={t}"),
    };
    format!("https://www.thesportsdb.com/api/v1/json/{key}/{path}")
}

fn rows(root: &Value) -> &[Value] {
    let e = list(root, "/events");
    if e.is_empty() {
        list(root, "/results")
    } else {
        e
    }
}

/// The season and round of the first event.
pub fn round(root: &Value) -> Option<(String, i64)> {
    let e = rows(root).first()?;
    let round = text(e, "/intRound").parse().ok()?;
    Some((text(e, "/strSeason"), round)).filter(|r| r.1 > 0)
}

pub fn season(league: &League, today: Date) -> String {
    let y = today.year();
    // Formula E starts in winter, like the league in Bulgaria.
    if league.country != "Bulgaria" && league.sportsdb != 4371 {
        // In December, the calendar of the next year is the interesting one.
        return (if today.month() == 12 { y + 1 } else { y }).to_string();
    }
    let first = if today.month() >= 7 { y } else { y - 1 };
    format!("{first}-{}", first + 1)
}

pub fn events(league: &League, root: &Value) -> Vec<Event> {
    let number = league.sportsdb.to_string();
    rows(root)
        .iter()
        .filter(|e| text(e, "/idLeague") == number)
        .filter_map(|e| event(league, e))
        .collect()
}

fn event(league: &League, e: &Value) -> Option<Event> {
    let day = text(e, "/dateEvent");
    let start = time(&text(e, "/strTimestamp")).or_else(|| time(&format!("{day}T00:00:00")))?;
    let local = text(e, "/strTimeLocal");
    let no_time = matches!(text(e, "/strTime").as_str(), "" | "00:00:00")
        && (league.sport == "motorsport" || matches!(local.as_str(), "" | "00:00:00"));
    let status = match text(e, "/strStatus").as_str() {
        "FT" | "AET" | "PEN" | "AP" | "Match Finished" => Status::Finished,
        "PST" | "Postponed" => Status::Postponed,
        "CANC" | "ABD" | "Cancelled" => Status::Cancelled,
        _ if text(e, "/strPostponed") == "yes" => Status::Postponed,
        _ => Status::Scheduled,
    };
    let mut out = Event {
        id: format!("sdb:{}", text(e, "/idEvent")),
        league: league.id.into(),
        sport: league.sport.into(),
        name: text(e, "/strEvent"),
        start,
        tbd: no_time.then_some(day),
        status,
        venue: text(e, "/strVenue"),
        clock: match status {
            Status::Finished => "FT".into(),
            Status::Postponed => "Postponed".into(),
            Status::Cancelled => "Cancelled".into(),
            _ => String::new(),
        },
        ..Default::default()
    };
    if league.sport == "motorsport" {
        let lower = out.name.to_lowercase();
        let has = |words: &[&str]| words.iter().any(|w| lower.contains(w));
        out.kind = if has(&["practice", "prologue", "warm", "roar before", "test"]) {
            "practice"
        } else if has(&["qualifying", "hyperpole", "shootout"]) {
            "qualifying"
        } else if has(&["sprint"]) {
            "sprint"
        } else {
            "race"
        }
        .into();
        out.clock.clear();
        return Some(out);
    }
    out.kind = "match".into();
    let round = text(e, "/intRound");
    if round != "0" && !round.is_empty() {
        out.round = format!("Round {round}");
    }
    let side = |which: &str| Side {
        id: catalog::sportsdb_team(&text(e, &format!("/id{which}Team"))),
        name: text(e, &format!("/str{which}Team")),
        short: String::new(),
        logo: text(e, &format!("/str{which}TeamBadge")),
        score: text(e, &format!("/int{which}Score")),
        ..Default::default()
    };
    out.name = format!("{} - {}", text(e, "/strHomeTeam"), text(e, "/strAwayTeam"));
    (out.home, out.away) = (Some(side("Home")), Some(side("Away")));
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_match_and_a_race() {
        let root = serde_json::json!({"events": [{
            "idEvent": "1", "idLeague": "4626", "strEvent": "Botev Vratsa vs CSKA Sofia", "strSeason": "2026-2027",
            "strTimestamp": "2027-02-13T16:00:00", "strTime": "16:00:00", "dateEvent": "2027-02-13", "intRound": "18",
            "idHomeTeam": "5", "strHomeTeam": "Botev Vratsa", "idAwayTeam": "134088", "strAwayTeam": "CSKA Sofia",
            "intHomeScore": null, "strStatus": "NS"}]});
        let l = catalog::league("sdb/4626").unwrap();
        let e = &events(&l, &root)[0];
        // The same id as in ESPN's European competitions
        assert_eq!(e.away.as_ref().unwrap().id, "soccer:10834");
        assert_eq!((e.round.as_str(), e.tbd.as_deref()), ("Round 18", None));
        assert_eq!(round(&root), Some(("2026-2027".into(), 18)));

        let root = serde_json::json!({"events": [{"idEvent": "2", "idLeague": "4413", "strEvent": "24 Hours of Le Mans",
            "strTimestamp": "2027-06-13T00:00:00", "strTime": "00:00:00", "dateEvent": "2027-06-13"}]});
        let e = &events(&catalog::league("sdb/4413").unwrap(), &root)[0];
        assert_eq!(
            (e.kind.as_str(), e.tbd.as_deref()),
            ("race", Some("2027-06-13"))
        );
    }

    #[test]
    fn seasons() {
        let d = |y, m| jiff::civil::date(y, m, 24);
        let bg = catalog::league("sdb/4626").unwrap();
        assert_eq!(season(&bg, d(2026, 12)), "2026-2027");
        assert_eq!(season(&bg, d(2027, 3)), "2026-2027");
        assert_eq!(
            season(&catalog::league("sdb/4371").unwrap(), d(2026, 12)),
            "2026-2027"
        );
        assert_eq!(
            season(&catalog::league("sdb/4413").unwrap(), d(2026, 12)),
            "2027"
        );
    }

    #[test]
    fn states_and_sessions() {
        let read = |league: &str, name: &str, status: &str| {
            let l = catalog::league(league).unwrap();
            let root = serde_json::json!({"events": [{"idEvent": "1", "idLeague": l.sportsdb.to_string(), "strEvent": name,
                "strTimestamp": "2027-02-13T16:00:00", "strTime": "16:00:00", "dateEvent": "2027-02-13", "strStatus": status}]});
            events(&l, &root).remove(0)
        };
        let state = |s| {
            let e = read("sdb/4626", "A vs B", s);
            (e.status, e.clock)
        };
        assert_eq!(state("AET"), (Status::Finished, "FT".into()));
        assert_eq!(state("PST"), (Status::Postponed, "Postponed".into()));
        assert_eq!(state("ABD"), (Status::Cancelled, "Cancelled".into()));
        let kind = |name| read("sdb/4413", name, "NS").kind;
        assert_eq!(kind("Le Mans Hyperpole"), "qualifying");
        assert_eq!(kind("Sprint 1"), "sprint");
        assert_eq!(kind("Le Mans Test Day"), "practice");
    }
}

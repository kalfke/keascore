//! ESPN's scoreboard, for most sports. ESPN does not document it, so the reader accepts
//! missing fields, and the requests are few.

use std::sync::LazyLock;

use jiff::{Timestamp, ToSpan, civil::Date, tz::TimeZone};
use serde_json::Value;

use super::{flag, list, text, time};
use crate::{
    catalog::League,
    model::{Entry, Event, Incident, Side, Status, Team},
};

/// ESPN's maximum: with a larger number, it answers with only 25 events. It cuts a longer
/// list without a warning (college basketball has 1500 games in a month).
pub const LIMIT: usize = 1000;

const BASE: &str = "https://site.api.espn.com/apis/site/v2/sports";

/// ESPN ignores the month for college football, and sends the week of today. So this league is read
/// by week: the `dates` from last week to 2 months from now. The season has 15 weeks, or 16
/// after an early Labor Day. The second one starts on the day after Labor Day.
pub fn college_weeks(today: Date) -> Vec<String> {
    let year = if today.month() <= 5 {
        today.year() - 1
    } else {
        today.year()
    };
    let (from, to) = (today - 7_i32.days(), today + 60_i32.days());
    let first = jiff::civil::date(year, 9, 1);
    let to_monday = (8 - first.weekday().to_monday_one_offset()) % 7;
    let labor_day = first + i32::from(to_monday).days();
    let mut out = Vec::new();
    for week in 1..=16_i32 {
        let end = labor_day + (7 * week - 6).days();
        let start = end - (if week == 1 { 17 } else { 7_i32 }).days();
        if end > from && start < to {
            out.push(format!("{year}&seasontype=2&week={week}"));
        }
    }
    let (start, end) = (
        jiff::civil::date(year, 12, 12),
        jiff::civil::date(year + 1, 2, 1),
    );
    if end > from && start < to {
        out.push(college_bowls(year));
    }
    out
}

/// The `dates` of all games after the regular season
pub fn college_bowls(year: i16) -> String {
    format!("{year}&seasontype=3")
}

/// `dates`: YYYYMMDD, YYYYMM, or YYYYMMDD-YYYYMMDD (calendar sports only). College football: a day,
/// or see `college_weeks`.
pub fn scoreboard_url(path: &str, dates: &str) -> String {
    // Without a group, the college sports have only the teams of the ranking.
    let group = match path {
        "football/college-football" => "&groups=80",
        "basketball/mens-college-basketball" => "&groups=50",
        _ => "",
    };
    // For this one, the maximum is lower. It has about 100 games in a week.
    let limit = if path == "football/college-football" {
        500
    } else {
        LIMIT
    };
    format!("{BASE}/{path}/scoreboard?dates={dates}&limit={limit}{group}")
}

/// Golf: tee times and positions, much smaller than the scoreboard with each hole.
pub fn leaderboard_url(league: &str, event: &str) -> String {
    let tour = league.trim_start_matches("golf/");
    format!(
        "https://site.web.api.espn.com/apis/site/v2/sports/golf/leaderboard?league={tour}&event={event}"
    )
}

pub fn teams_url(league: &str) -> String {
    format!("{BASE}/{league}/teams?limit=1000")
}

pub fn summary_url(league: &str, event: &str) -> String {
    format!("{BASE}/{league}/summary?event={event}")
}

pub fn standings_url(league: &str) -> String {
    // The level with the divisions. The conferences and the full league come from these.
    let level = if super::details::has_views(league) {
        "?level=3"
    } else {
        ""
    };
    format!("https://site.api.espn.com/apis/v2/sports/{league}/standings{level}")
}

/// The best players of the season. The other address of the American sports sends 13 MB.
pub fn leaders_url(league: &League) -> String {
    if league.sport == "soccer" {
        return format!("{BASE}/{}/statistics", league.id);
    }
    let base = BASE.replace("/v2/", "/v3/");
    format!("{base}/{}/leaders?limit=10", league.id)
}

/// ESPN's day starts at midnight in New York.
pub fn day(ms: i64) -> Date {
    static NEW_YORK: LazyLock<TimeZone> =
        LazyLock::new(|| TimeZone::get("America/New_York").expect("it is in the binary"));
    Timestamp::from_millisecond(ms)
        .unwrap_or_default()
        .to_zoned_datetime(NEW_YORK.clone())
        .date()
}

/// Soccer teams have one id in all competitions. In the other sports, the same number can be
/// two teams (the Giants and a college), so the league is a part of the id.
pub fn team_id(league: &League, id: &str) -> String {
    match league.sport {
        "soccer" | "tennis" | "golf" | "mma" => format!("{}:{id}", league.sport),
        _ => format!("{}:{id}", league.id),
    }
}

/// The id of a team in a match. A team that is not known yet has a negative number or a name like
/// "TBD Away". It is not a team, so it gets no id: no page, no star, and not in the search.
fn side_id(league: &League, id: &str, name: &str) -> String {
    if id.starts_with('-') || name == "TBD" || name.starts_with("TBD ") {
        return String::new();
    }
    team_id(league, id)
}

pub fn events(league: &League, root: &Value) -> Vec<Event> {
    list(root, "/events")
        .iter()
        .flat_map(|e| event(league, e))
        .collect()
}

/// One entry of the scoreboard. A race weekend gives one event for each session.
pub fn event(league: &League, e: &Value) -> Vec<Event> {
    match league.sport {
        "golf" => golf(league, e).into_iter().collect(),
        "motorsport" => sessions(league, e),
        "tennis" => tennis(league, e),
        "mma" => card(league, e).into_iter().collect(),
        _ => game(league, e, &e["competitions"][0]).into_iter().collect(),
    }
}

/// The fields that all sports share.
fn base(league: &League, id: &str, e: &Value, c: &Value) -> Option<Event> {
    let date = Some(text(c, "/date")).filter(|d| !d.is_empty());
    let start = time(&date.unwrap_or_else(|| text(e, "/date")))?;
    let mut out = Event {
        id: format!("espn:{id}"),
        league: league.id.into(),
        sport: league.sport.into(),
        name: text(e, "/name"),
        start,
        // False: the time is midnight in New York, and only the day is right.
        tbd: (c["timeValid"] == false).then(|| day(start).to_string()),
        venue: [text(c, "/venue/fullName"), text(e, "/circuit/fullName")]
            .into_iter()
            .find(|s| !s.is_empty())
            .unwrap_or_default(),
        tv: text(c, "/broadcast").replace('/', ", "),
        has_live: true,
        ..Default::default()
    };
    let status = if c["status"].is_object() {
        &c["status"]
    } else {
        &e["status"]
    };
    set_status(&mut out, status);
    Some(out)
}

fn set_status(e: &mut Event, s: &Value) {
    let name = text(s, "/type/name");
    let has = |part: &str| name.contains(part);
    // Golf between two rounds: `post`, but not completed.
    let between = has("PLAY_COMPLETE");
    e.status = if has("POSTPONED") {
        Status::Postponed
    } else if has("CANCEL") || has("ABANDONED") || has("FORFEIT") {
        Status::Cancelled
    } else if between && !flag(s, "/type/completed") {
        Status::Live
    } else {
        match text(s, "/type/state").as_str() {
            "in" => Status::Live,
            "post" => Status::Finished,
            _ => Status::Scheduled,
        }
    };
    e.period = s["period"].as_i64().unwrap_or(0);
    e.paused = e.status == Status::Live
        && (between
            || ["HALFTIME", "END_PERIOD", "END_OF", "SUSPENDED"]
                .iter()
                .any(|p| has(p)));
    let short = text(s, "/type/shortDetail");
    e.clock = match e.status {
        Status::Scheduled | Status::Removed => String::new(),
        Status::Postponed => "Postponed".into(),
        Status::Cancelled => "Cancelled".into(),
        Status::Live if e.is_golf() && between => format!("End of round {}", e.period),
        Status::Live if e.is_golf() => format!("Round {}", e.period.max(1)),
        Status::Live if e.sport == "soccer" && !e.paused => text(s, "/displayClock"),
        Status::Live | Status::Finished => short,
    };
}

fn game(league: &League, e: &Value, c: &Value) -> Option<Event> {
    let mut out = base(league, &text(e, "/id"), e, c)?;
    out.kind = "match".into();
    out.round = list(c, "/notes")
        .iter()
        .map(|n| text(n, "/headline"))
        .next()
        .unwrap_or_default();
    let side = |which: &str| {
        let t = list(c, "/competitors")
            .iter()
            .find(|t| t["homeAway"] == which)?;
        Some(Side {
            id: side_id(league, &text(t, "/team/id"), &text(t, "/team/displayName")),
            name: text(t, "/team/displayName"),
            short: text(t, "/team/abbreviation"),
            logo: text(t, "/team/logo"),
            score: if out.status == Status::Scheduled {
                String::new()
            } else {
                text(t, "/score")
            },
            periods: list(t, "/linescores")
                .iter()
                .map(|l| {
                    let shown = text(l, "/displayValue");
                    if shown.is_empty() {
                        whole(&text(l, "/value"))
                    } else {
                        shown
                    }
                })
                .collect(),
            winner: flag(t, "/winner"),
            record: text(t, "/records/0/summary"),
        })
    };
    let (home, away) = (side("home")?, side("away")?);
    out.incidents = list(c, "/details")
        .iter()
        .filter_map(|d| incident(d, t_id(c, "home")))
        .collect();
    out.name = format!("{} - {}", home.name, away.name);
    (out.home, out.away) = (Some(home), Some(away));
    Some(out)
}

fn t_id(c: &Value, which: &str) -> String {
    let t = list(c, "/competitors")
        .iter()
        .find(|t| t["homeAway"] == which);
    t.map_or(String::new(), |t| text(t, "/team/id"))
}

fn whole(s: &str) -> String {
    s.strip_suffix(".0").unwrap_or(s).to_owned()
}

/// A goal or a card in a soccer match.
fn incident(d: &Value, home_id: String) -> Option<Incident> {
    let kind = if flag(d, "/shootout") {
        return None;
    } else if flag(d, "/redCard") {
        "red"
    } else if flag(d, "/yellowCard") {
        "yellow"
    } else if flag(d, "/ownGoal") {
        "own_goal"
    } else if flag(d, "/scoringPlay") && flag(d, "/penaltyKick") {
        "penalty"
    } else if flag(d, "/scoringPlay") {
        "goal"
    } else if flag(d, "/penaltyKick") {
        "missed_penalty"
    } else {
        return None;
    };
    Some(Incident {
        clock: text(d, "/clock/displayValue"),
        kind: kind.into(),
        home: text(d, "/team/id") == home_id,
        player: text(d, "/athletesInvolved/0/displayName"),
    })
}

fn athlete(league: &League, c: &Value) -> Entry {
    Entry {
        id: team_id(league, &text(c, "/id")),
        pos: text(c, "/order"),
        name: text(c, "/athlete/displayName"),
        flag: text(c, "/athlete/flag/href"),
        ..Default::default()
    }
}

fn golf(league: &League, e: &Value) -> Option<Event> {
    let c = &e["competitions"][0];
    let mut out = base(league, &text(e, "/id"), e, c)?;
    out.kind = "tournament".into();
    // The scoreboard has the first day only, at midnight in New York.
    out.tbd = Some(day(out.start).to_string());
    out.end = time(&text(e, "/endDate"));
    out.last_day = out.end.map(|t| day(t).to_string());
    out.venue = text(e, "/courses/0/name");
    if let Some(purse) = e["displayPurse"].as_str() {
        out.round = format!("Purse {purse}");
    }
    let mut tee_times = Vec::new();
    for p in list(c, "/competitors") {
        let mut x = athlete(league, p);
        x.pos = text(p, "/status/position/displayName");
        x.score = match &p["score"] {
            Value::Object(_) => text(p, "/score/displayValue"),
            _ => text(p, "/score"),
        };
        let thru = text(p, "/status/displayThru");
        let tee = text(p, "/status/teeTime");
        x.detail = match text(p, "/status/type/state").as_str() {
            "in" if !thru.is_empty() => format!("Thru {thru}"),
            "post" => text(p, "/status/type/shortDetail"),
            // The client shows this time in its own time zone.
            _ if !tee.is_empty() => tee.clone(),
            _ => String::new(),
        };
        if text(p, "/status/type/state") == "pre"
            && let Some(t) = time(&tee)
        {
            tee_times.push(t);
        }
        out.field.push(x);
    }
    let ranked = out.field.iter().any(|x| !x.pos.is_empty());
    if ranked {
        let order = |x: &Entry| x.pos.trim_start_matches('T').parse().unwrap_or(i64::MAX);
        out.field.sort_by_key(order);
    } else {
        rank_by_score(&mut out.field);
    }
    // While somebody plays, the players who wait are the later groups of the same round. Their
    // tee time is not the start of a round.
    let playing = list(c, "/competitors")
        .iter()
        .any(|p| text(p, "/status/type/state") == "in");
    out.session_start = tee_times.into_iter().min().filter(|_| !playing);
    if out.status == Status::Scheduled {
        // The list has the players before the start, in no useful order.
        out.field.iter_mut().for_each(|x| x.pos.clear());
        if let Some(t) = out.session_start {
            out.start = t;
            out.tbd = None;
        }
    }
    Some(out)
}

/// The scoreboard has the order, but no shared places (T3).
fn rank_by_score(field: &mut [Entry]) {
    let scores: Vec<String> = field.iter().map(|x| x.score.clone()).collect();
    for (i, x) in field.iter_mut().enumerate() {
        if x.score.is_empty() {
            x.pos.clear();
            continue;
        }
        let first = scores.iter().position(|s| *s == x.score).unwrap_or(i);
        let tied = scores.iter().filter(|s| **s == x.score).count() > 1;
        x.pos = format!("{}{}", if tied { "T" } else { "" }, first + 1);
    }
}

fn sessions(league: &League, e: &Value) -> Vec<Event> {
    let all = list(e, "/competitions");
    all.iter()
        .filter_map(|c| {
            let mut out = base(league, &text(c, "/id"), e, c)?;
            let (kind, name) = match text(c, "/type/abbreviation").as_str() {
                "" | "Race" => ("race", "Race".to_owned()),
                "Qual" => ("qualifying", "Qualifying".into()),
                "SS" => ("qualifying", "Sprint Qualifying".into()),
                "SR" => ("sprint", "Sprint".into()),
                p if p.starts_with("FP") => ("practice", p.replace("FP", "Practice ")),
                p => ("practice", p.to_owned()),
            };
            out.group = text(e, "/name");
            out.kind = kind.into();
            // NASCAR and IndyCar: only the race, so the name of the event is enough.
            out.name = if all.len() == 1 {
                out.group.clone()
            } else {
                name
            };
            out.field = list(c, "/competitors")
                .iter()
                .map(|p| athlete(league, p))
                .collect();
            if out.status == Status::Scheduled {
                out.field.clear();
            }
            // `period` counts laps here.
            if out.status == Status::Live && kind != "practice" && kind != "qualifying" {
                if out.period > 0 {
                    out.clock = format!("Lap {}", out.period);
                }
                out.paused = false;
            }
            Some(out)
        })
        .collect()
}

/// The singles matches of a tournament.
fn tennis(league: &League, e: &Value) -> Vec<Event> {
    let mut out = Vec::new();
    for g in list(e, "/groupings") {
        let slug = text(g, "/grouping/slug");
        let ours = if league.id == "tennis/atp" {
            "mens-singles"
        } else {
            "womens-singles"
        };
        if slug != ours {
            continue;
        }
        for c in list(g, "/competitions") {
            let Some(mut m) = base(league, &text(c, "/id"), e, c) else {
                continue;
            };
            let side = |which: &str| {
                let t = list(c, "/competitors")
                    .iter()
                    .find(|t| t["homeAway"] == which)?;
                let sets = list(t, "/linescores");
                Some(Side {
                    id: side_id(league, &text(t, "/id"), &text(t, "/athlete/displayName")),
                    name: text(t, "/athlete/displayName"),
                    short: text(t, "/athlete/shortName"),
                    logo: text(t, "/athlete/flag/href"),
                    score: match m.status {
                        Status::Live | Status::Finished => sets
                            .iter()
                            .filter(|s| flag(s, "/winner"))
                            .count()
                            .to_string(),
                        _ => String::new(),
                    },
                    periods: sets.iter().map(|s| whole(&text(s, "/value"))).collect(),
                    winner: flag(t, "/winner"),
                    record: String::new(),
                })
            };
            let (Some(home), Some(away)) = (side("home"), side("away")) else {
                continue;
            };
            // A place in the draw without any player yet
            if home.name.is_empty()
                || away.name.is_empty()
                || (home.name == "TBD" && away.name == "TBD")
            {
                continue;
            }
            m.kind = "match".into();
            m.group = text(e, "/name");
            m.round = text(c, "/round/displayName");
            m.venue = text(c, "/venue/court");
            m.name = format!("{} - {}", home.name, away.name);
            (m.home, m.away) = (Some(home), Some(away));
            out.push(m);
        }
    }
    out
}

fn card(league: &League, e: &Value) -> Option<Event> {
    // The main fight is last.
    let fights = list(e, "/competitions");
    let main = fights.last()?;
    let mut out = base(league, &text(e, "/id"), e, main)?;
    set_status(&mut out, &e["status"]);
    out.start = time(&text(e, "/date"))?;
    out.kind = "card".into();
    out.venue = text(e, "/venues/0/fullName");
    out.field = fights
        .iter()
        .rev()
        .map(|f| {
            let names: Vec<_> = list(f, "/competitors")
                .iter()
                .map(|c| text(c, "/athlete/displayName"))
                .collect();
            let winner = list(f, "/competitors").iter().find(|c| flag(c, "/winner"));
            Entry {
                name: names.join(" vs "),
                detail: text(f, "/type/abbreviation"),
                score: winner.map_or(String::new(), |w| text(w, "/athlete/shortName")),
                ..Default::default()
            }
        })
        .collect();
    Some(out)
}

pub fn teams(league: &League, root: &Value) -> Vec<Team> {
    list(root, "/sports/0/leagues/0/teams")
        .iter()
        .map(|t| Team {
            id: team_id(league, &text(t, "/team/id")),
            name: text(t, "/team/displayName"),
            short: text(t, "/team/abbreviation"),
            logo: text(t, "/team/logos/0/href"),
            sport: league.sport.into(),
            league: league.id.into(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::catalog;

    fn load(league: &str, file: &str) -> Vec<Event> {
        let path = format!("{}/tests/data/{file}", env!("CARGO_MANIFEST_DIR"));
        let root = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        events(&catalog::league(league).unwrap(), &root)
    }

    #[test]
    fn soccer() {
        let all = load("soccer/eng.1", "espn_soccer.json");
        let e = &all[0];
        assert_eq!(e.status, Status::Finished);
        assert_eq!(e.clock, "FT");
        assert!(e.home.as_ref().unwrap().id.starts_with("soccer:"));
        assert!(
            e.incidents
                .iter()
                .any(|i| i.kind == "yellow" && i.player == "Jacob Greaves")
        );
        let goals = |home| {
            let is_goal =
                |i: &&Incident| ["goal", "own_goal", "penalty"].contains(&i.kind.as_str());
            e.incidents
                .iter()
                .filter(is_goal)
                .filter(|i| i.home == home)
                .count()
                .to_string()
        };
        assert_eq!(goals(true), e.home.as_ref().unwrap().score);
        assert_eq!(goals(false), e.away.as_ref().unwrap().score);
    }

    #[test]
    fn a_tennis_player_can_wait_for_the_other_one() {
        let side = |which: &str, name: &str| json!({"homeAway": which, "id": "1", "athlete": {"displayName": name}});
        let game = |id: &str, home: &str, away: &str| {
            json!({"id": id, "date": "2026-12-28T12:00Z", "status": {"type": {"state": "pre"}},
                "competitors": [side("home", home), side("away", away)]})
        };
        let root = json!({"events": [{"name": "Open", "groupings": [{"grouping": {"slug": "mens-singles"}, "competitions": [
            game("1", "TBD", "Ann"), game("2", "Ann", "TBD"), game("3", "TBD", "TBD"), game("4", "", "Ann")]}]}]});
        let all = events(&catalog::league("tennis/atp").unwrap(), &root);
        let names: Vec<_> = all.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["TBD - Ann", "Ann - TBD"]);
    }

    #[test]
    fn f1_weekend() {
        let all = load("racing/f1", "espn_f1.json");
        let names: Vec<_> = all.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Practice 1",
                "Practice 2",
                "Practice 3",
                "Qualifying",
                "Race"
            ]
        );
        assert_eq!(all[4].kind, "race");
        assert_eq!(all[4].field[0].name, "Max Verstappen");
        assert_eq!(all[4].group, "Etihad Airways Abu Dhabi Grand Prix");
    }

    #[test]
    fn golf_scoreboard_and_leaderboard() {
        let e = &load("golf/pga", "espn_golf_future.json")[0];
        assert_eq!(e.status, Status::Scheduled);
        assert_eq!(e.tbd.as_deref(), Some("2027-01-21"));
        assert_eq!(e.last_day.as_deref(), Some("2027-01-24"));
        let e = &load("golf/eur", "espn_golf_leaderboard.json")[0];
        assert_eq!(e.status, Status::Finished);
        assert_eq!(e.venue, "The Lakes GC");
        assert!(
            e.field[0].pos == "1" || e.field[0].pos == "T1",
            "{:?}",
            e.field[0]
        );
        assert!(
            e.field
                .windows(2)
                .all(|w| w[0].pos.len() < 5 || !w[1].pos.is_empty())
        );
    }

    #[test]
    fn a_later_group_is_not_the_start_of_a_round() {
        let path = format!(
            "{}/tests/data/espn_golf_leaderboard.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let mut root: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let eur = catalog::league("golf/eur").unwrap();
        let mut set = |i: usize, state: &str, tee: &str| {
            let s = &mut root["events"][0]["competitions"][0]["competitors"][i]["status"];
            s["type"]["state"] = state.into();
            s["teeTime"] = tee.into();
            events(&eur, &root)[0].session_start
        };
        set(0, "pre", "2026-11-28T20:00Z");
        assert_eq!(
            set(1, "pre", "2026-11-29T01:00Z"),
            time("2026-11-28T20:00Z")
        );
        assert_eq!(set(0, "in", "2026-11-28T20:00Z"), None);
    }

    #[test]
    fn tennis_and_fights() {
        let all = load("tennis/atp", "espn_tennis.json");
        assert_eq!(all.len(), 15);
        let m = &all[0];
        assert_eq!(
            (
                m.home.as_ref().unwrap().score.as_str(),
                m.away.as_ref().unwrap().score.as_str()
            ),
            ("3", "2")
        );
        assert_eq!(m.away.as_ref().unwrap().periods, ["4", "4", "1", "3", "3"]);
        let all = load("mma/ufc", "espn_mma.json");
        assert!(all[0].field[0].name.contains(" vs "));
    }

    #[test]
    fn golf_between_two_rounds_is_live_and_paused() {
        let mut e = Event {
            sport: "golf".into(),
            ..Default::default()
        };
        let s = json!({"period": 2, "type": {"name": "STATUS_PLAY_COMPLETE", "state": "post", "completed": false}});
        set_status(&mut e, &s);
        assert_eq!(
            (e.status, e.paused, e.clock.as_str()),
            (Status::Live, true, "End of round 2")
        );
    }

    #[test]
    fn each_kind_of_incident() {
        let kind = |d: Value| incident(&d, "1".into()).map(|i| i.kind).unwrap_or_default();
        assert_eq!(kind(json!({"redCard": true})), "red");
        assert_eq!(kind(json!({"yellowCard": true})), "yellow");
        assert_eq!(
            kind(json!({"scoringPlay": true, "ownGoal": true})),
            "own_goal"
        );
        assert_eq!(
            kind(json!({"scoringPlay": true, "penaltyKick": true})),
            "penalty"
        );
        assert_eq!(kind(json!({"scoringPlay": true})), "goal");
        assert_eq!(kind(json!({"penaltyKick": true})), "missed_penalty");
        assert_eq!(kind(json!({"scoringPlay": true, "shootout": true})), "");
        assert_eq!(kind(json!({})), "");
        let home = |id: &str| {
            incident(
                &json!({"scoringPlay": true, "team": {"id": id}}),
                "1".into(),
            )
            .unwrap()
            .home
        };
        assert!(home("1") && !home("2"));
    }

    #[test]
    fn a_shared_place_in_golf() {
        let mut field: Vec<_> = ["-9", "-7", "-7", "-5", ""]
            .map(|s| Entry {
                score: s.into(),
                pos: "x".into(),
                ..Default::default()
            })
            .into();
        rank_by_score(&mut field);
        let places: Vec<_> = field.iter().map(|x| x.pos.as_str()).collect();
        assert_eq!(places, ["1", "T2", "T2", "4", ""]);
    }

    #[test]
    fn golf_starts_with_the_first_tee_time() {
        let player = |tee: &str| json!({"id": "1", "status": {"teeTime": tee, "type": {"state": "pre"}, "position": {"displayName": "1"}}});
        let e = json!({"id": "1", "date": "2026-07-02T04:00Z", "status": {"type": {"state": "pre"}}, "competitions": [
            {"competitors": [player("2026-07-02T12:30Z"), player("2026-07-02T11:15Z")]}]});
        let e = golf(&catalog::league("golf/pga").unwrap(), &e).unwrap();
        assert_eq!((Some(e.start), e.tbd), (time("2026-07-02T11:15Z"), None));
        assert_eq!(e.field[0].pos, "", "no places before the start");
    }

    #[test]
    fn the_periods_and_a_cancelled_game() {
        let game = |status: &str| {
            let side = |which: &str| json!({"homeAway": which, "team": {"id": "1"}, "score": "7", "linescores": [{"value": "7.0"}, {"displayValue": "3"}]});
            let e = json!({"id": "1", "date": "2026-12-26T18:00Z", "status": {"type": {"name": status}}, "competitions": [{"competitors": [side("home"), side("away")]}]});
            event(&catalog::league("football/nfl").unwrap(), &e).remove(0)
        };
        let e = game("STATUS_CANCELED");
        assert_eq!(
            (e.status, e.clock.as_str()),
            (Status::Cancelled, "Cancelled")
        );
        assert_eq!(e.home.unwrap().periods, ["7", "3"]);
        assert_eq!(game("STATUS_POSTPONED").clock, "Postponed");
    }

    #[test]
    fn the_sessions_of_a_race_weekend() {
        let session = |kind: &str, state: &str, lap: i64| {
            json!({"id": kind, "date": "2026-12-26T18:00Z", "type": {"abbreviation": kind},
            "status": {"period": lap, "type": {"name": "STATUS_END_PERIOD", "state": state}}, "competitors": [{"id": "1", "athlete": {"displayName": "Driver"}}]})
        };
        let f1 = |all: &[Value]| {
            event(
                &catalog::league("racing/f1").unwrap(),
                &json!({"name": "Grand Prix", "competitions": all}),
            )
        };
        let all = f1(&[
            session("SS", "post", 0),
            session("SR", "in", 12),
            session("Race", "pre", 0),
            session("Test", "post", 0),
        ]);
        let names: Vec<_> = all
            .iter()
            .map(|e| (e.kind.as_str(), e.name.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                ("qualifying", "Sprint Qualifying"),
                ("sprint", "Sprint"),
                ("race", "Race"),
                ("practice", "Test")
            ]
        );
        assert_eq!((all[1].clock.as_str(), all[1].paused), ("Lap 12", false));
        assert_eq!(
            (all[1].field.len(), all[2].field.len()),
            (1, 0),
            "no order before the start"
        );
        assert_eq!(f1(&[session("Race", "pre", 0)])[0].name, "Grand Prix");
    }

    #[test]
    fn tennis_without_the_other_lists_and_open_places() {
        let m = |id: &str, home: &str, state: &str| {
            json!({"id": id, "date": "2026-12-26T18:00Z", "status": {"type": {"state": state}}, "competitors": [
            {"homeAway": "home", "id": "1", "athlete": {"displayName": home}}, {"homeAway": "away", "id": "2", "athlete": {"displayName": "B"}}]})
        };
        let e = json!({"groupings": [
            {"grouping": {"slug": "mens-singles"}, "competitions": [m("1", "A", "pre")]},
            {"grouping": {"slug": "womens-singles"}, "competitions": [m("2", "C", "pre"), m("3", "TBD", "pre"), m("4", "", "pre"), {"id": "5"}, {"id": "6", "date": "2026-12-26T18:00Z"}]}]});
        let names = |l: &str| -> Vec<String> {
            let all = event(&catalog::league(l).unwrap(), &e);
            all.into_iter().map(|e| e.name).collect()
        };
        assert_eq!(names("tennis/atp"), ["A - B"]);
        assert_eq!(names("tennis/wta"), ["C - B", "TBD - B"]);
    }

    #[test]
    fn the_weeks_of_college_football() {
        let weeks = |y, m, d| college_weeks(jiff::civil::date(y, m, d));
        let (first, last) = ("2026&seasontype=2&week=1", "2026&seasontype=2&week=15");
        // In 2026, Labor Day is September 7, and week 6 has its games from October 7 to 11.
        let october = weeks(2026, 10, 19);
        assert_eq!(october[0], "2026&seasontype=2&week=6");
        assert_eq!(october.last().unwrap(), "2026&seasontype=3");
        assert_eq!(october.len(), 12);
        assert_eq!(weeks(2026, 7, 1), [first]);
        assert_eq!(weeks(2026, 9, 14)[0], first);
        assert_eq!(
            weeks(2026, 12, 20),
            [last, "2026&seasontype=2&week=16", "2026&seasontype=3"]
        );
        // The game of the Army and the Navy on December 13
        assert!(weeks(2025, 12, 10).contains(&"2025&seasontype=2&week=16".to_owned()));
        assert_eq!(weeks(2027, 1, 26), ["2026&seasontype=3"]);
        assert!(weeks(2027, 3, 1).is_empty() && weeks(2027, 5, 31).is_empty());
        // September 1 is a Monday.
        assert_eq!(weeks(2025, 9, 9)[0], "2025&seasontype=2&week=2");
    }

    #[test]
    fn the_list_of_teams() {
        let root = json!({"sports": [{"leagues": [{"teams": [{"team": {"id": "124292", "displayName": "Seattle Kraken", "abbreviation": "SEA", "logos": [{"href": "l"}]}}]}]}]});
        let t = teams(&catalog::league("hockey/nhl").unwrap(), &root).remove(0);
        assert_eq!(
            (
                t.name.as_str(),
                t.short.as_str(),
                t.logo.as_str(),
                t.league.as_str()
            ),
            ("Seattle Kraken", "SEA", "l", "hockey/nhl")
        );
    }

    #[test]
    fn a_team_that_is_not_known_yet_has_no_id() {
        let l = crate::catalog::league("football/nfl").unwrap();
        let team = |home: &str, id: &str, name: &str| json!({"homeAway": home, "team": {"id": id, "displayName": name}});
        let root = json!({"events": [{"id": "1", "date": "2027-01-16T21:00Z", "competitions": [{"id": "1",
            "date": "2027-01-16T21:00Z", "competitors": [team("home", "-1", "TBD"), team("away", "26", "Seattle Seahawks")]}]}]});
        let e = events(&l, &root).remove(0);
        assert_eq!(
            (e.home.unwrap().id, e.away.unwrap().id),
            (String::new(), "football/nfl:26".into())
        );
        assert_eq!(side_id(&l, "131554", "TBD Away"), "");
    }
}

//! Other public sources, for the time when the first one does not answer. Each one allows this
//! use without a key. SportScore wants a visible link next to its data; see `credit` in the clients.
//!
//! The names of the teams differ between the sources, so the functions here also find the same
//! match and the same team. When that is not certain, there is no answer: old data is better than
//! the score of another match.

use jiff::civil::Date;
use serde_json::Value;

use super::{
    details::{Leader, Leaders, Row, Table},
    list, sportsdb, text, time,
};
use crate::{
    catalog::League,
    clock::{HOUR, MINUTE},
    model::{Event, Side, Status},
};

/// One backup: what to ask, and how to read all the answers together.
pub struct Backup<T> {
    pub name: &'static str,
    pub urls: Vec<String>,
    pub read: fn(&League, &[Value]) -> Vec<T>,
}

const SPORTSCORE: &str = "https://sportscore.com/api";
const NHL: &str = "https://api-web.nhle.com/v1";
const MLB: &str = "https://statsapi.mlb.com/api/v1";
const OPENLIGA: &str = "https://api.openligadb.de";

/// The sport and the name of a competition at SportScore.
fn sportscore(l: &League) -> Option<(&'static str, &'static str)> {
    let soccer = |name| Some(("football", name));
    match l.id {
        "soccer/uefa.champions" => soccer("uefa-champions-league"),
        "soccer/uefa.europa" => soccer("uefa-europa-league"),
        "soccer/uefa.europa.conf" => soccer("uefa-europa-conference-league"),
        "soccer/eng.1" => soccer("english-premier-league"),
        "soccer/eng.2" => soccer("english-football-league-championship"),
        "soccer/eng.3" => soccer("english-football-league-one"),
        "soccer/esp.1" => soccer("spanish-la-liga"),
        "soccer/ger.1" => soccer("bundesliga"),
        "soccer/ita.1" => soccer("italian-serie-a"),
        "soccer/fra.1" => soccer("french-ligue-1"),
        "soccer/usa.1" => soccer("united-states-major-league-soccer"),
        "soccer/sco.1" => soccer("scottish-premiership"),
        "soccer/mex.1" => soccer("mexico-liga-mx"),
        "basketball/nba" => Some(("basketball", "nba")),
        "basketball/wnba" => Some(("basketball", "wnba")),
        _ => None,
    }
}

/// The scores of the matches that start at `start`. The league's own source comes first.
/// `key`: for TheSportsDB, which has only results and few requests, so it is the last one.
pub fn scores(l: &League, start: i64, key: &str) -> Vec<Backup<Event>> {
    let mut out: Vec<Backup<Event>> = Vec::new();
    let mut add = |name, url: String, read| {
        out.push(Backup {
            name,
            urls: vec![url],
            read,
        });
    };
    let new_york = super::espn::day(start);
    let utc = crate::clock::date(start);
    match l.id {
        "hockey/nhl" => add("NHL", format!("{NHL}/score/{new_york}"), nhl_scores),
        "baseball/mlb" => add(
            "MLB",
            format!("{MLB}/schedule?sportId=1&date={new_york}&hydrate=linescore"),
            mlb_scores,
        ),
        _ => {}
    }
    if let Some((sport, name)) = sportscore(l) {
        let name = match name {
            "nba" => "national-basketball-association",
            "wnba" => "womens-national-basketball-association",
            n => n,
        };
        add(
            "SportScore",
            format!(
                "{SPORTSCORE}/v1/fixtures/?sport={sport}&date={utc}&competition={name}&limit=200"
            ),
            sportscore_scores,
        );
    } else if l.sport == "soccer" {
        // Cups and national teams: all that runs now
        add(
            "SportScore",
            format!("{SPORTSCORE}/v1/fixtures/?sport=football&status=live&limit=200"),
            sportscore_scores,
        );
    }
    if l.id == "soccer/ger.1" {
        add(
            "OpenLigaDB",
            format!("{OPENLIGA}/getmatchdata/bl1"),
            openliga_scores,
        );
    }
    if l.sportsdb > 0 {
        add(
            "TheSportsDB",
            sportsdb::url(key, &sportsdb::Call::Day(l.sportsdb, utc)),
            |l, v| v.iter().flat_map(|v| sportsdb::events(l, v)).collect(),
        );
    }
    out
}

pub fn tables(l: &League, today: Date) -> Vec<Backup<Table>> {
    let mut out: Vec<Backup<Table>> = Vec::new();
    let mut add = |name, urls, read| out.push(Backup { name, urls, read });
    match l.id {
        "hockey/nhl" => add("NHL", vec![format!("{NHL}/standings/{today}")], nhl_tables),
        "baseball/mlb" => add(
            "MLB",
            vec![format!(
                "{MLB}/standings?leagueId=103,104&season={}&standingsTypes=regularSeason&hydrate=team(division)",
                mlb_season(today)
            )],
            mlb_tables,
        ),
        "racing/f1" => add(
            "Jolpica",
            ["driver", "constructor"]
                .map(|k| format!("https://api.jolpi.ca/ergast/f1/current/{k}standings/"))
                .into(),
            f1_tables,
        ),
        _ => {}
    }
    if let Some((sport, name)) = sportscore(l) {
        add(
            "SportScore",
            vec![format!(
                "{SPORTSCORE}/widget/standings/?sport={sport}&slug={name}"
            )],
            sportscore_tables,
        );
    }
    if l.id == "soccer/ger.1" {
        let season = autumn_season(today);
        add(
            "OpenLigaDB",
            vec![format!("{OPENLIGA}/getbltable/bl1/{season}")],
            openliga_tables,
        );
    }
    out
}

pub fn leaders(l: &League, today: Date) -> Vec<Backup<Leaders>> {
    let mut out: Vec<Backup<Leaders>> = Vec::new();
    let mut add = |name, urls, read| out.push(Backup { name, urls, read });
    match l.id {
        "hockey/nhl" => {
            let y = autumn_season(today);
            add(
                "NHL",
                vec![format!(
                    "{NHL}/skater-stats-leaders/{y}{}/2?categories=goals,assists,points&limit=10",
                    y + 1
                )],
                nhl_leaders,
            );
        }
        "baseball/mlb" => add(
            "MLB",
            vec![format!(
                "{MLB}/stats/leaders?leaderCategories=homeRuns,battingAverage,runsBattedIn,wins,strikeouts,earnedRunAverage&season={}&sportId=1&limit=10",
                mlb_season(today)
            )],
            mlb_leaders,
        ),
        _ => {}
    }
    match sportscore(l) {
        Some(("basketball", name)) => add(
            "SportScore",
            vec![format!(
                "{SPORTSCORE}/widget/leaders/?sport=basketball&slug={name}&limit=10"
            )],
            sportscore_leaders,
        ),
        Some((sport, name)) => add(
            "SportScore",
            ["goals", "assists"]
                .map(|s| {
                    format!("{SPORTSCORE}/widget/topscorers/?sport={sport}&slug={name}&limit=10&stat={s}")
                })
                .into(),
            sportscore_scorers,
        ),
        None => {}
    }
    if l.id == "soccer/ger.1" {
        let season = autumn_season(today);
        add(
            "OpenLigaDB",
            vec![format!("{OPENLIGA}/getgoalgetters/bl1/{season}")],
            openliga_leaders,
        );
    }
    out
}

/// The year in which a season from autumn to spring started.
fn autumn_season(today: Date) -> i16 {
    today.year() - i16::from(today.month() < 8)
}

/// Before March, the last season is the interesting one.
fn mlb_season(today: Date) -> i16 {
    today.year() - i16::from(today.month() < 3)
}

// ----- The readers -----

fn side(name: String, score: String) -> Option<Side> {
    Some(Side {
        name,
        score,
        ..Default::default()
    })
}

fn sportscore_scores(l: &League, v: &[Value]) -> Vec<Event> {
    let all = v.iter().flat_map(|v| list(v, "/matches"));
    all.filter_map(|m| {
        let shown = text(m, "/status_text");
        let lower = shown.to_lowercase();
        let has = |w: &str| lower.contains(w);
        let status = match text(m, "/status").as_str() {
            _ if has("postpone") => Status::Postponed,
            _ if has("cancel") || has("abandon") => Status::Cancelled,
            "live" => Status::Live,
            "finished" => Status::Finished,
            "upcoming" => Status::Scheduled,
            _ => return None,
        };
        let minute = text(m, "/live_minute");
        let minute = minute.trim_end_matches('\'');
        let paused = has("half-time") || has("halftime") || has("half time") || has("break");
        let number: i64 = minute
            .split('+')
            .next()
            .and_then(|n| n.trim().parse().ok())
            .unwrap_or(0);
        let soccer = l.sport == "soccer";
        let period = if !soccer {
            lower
                .chars()
                .next()
                .and_then(|c| c.to_digit(10))
                .map_or(0, i64::from)
        } else if has("first half")
            || has("1st half")
            || has("half-time")
            || (1..=45).contains(&number)
        {
            1
        } else if has("second half") || has("2nd half") || number > 45 {
            2
        } else {
            0
        };
        Some(Event {
            start: time(&text(m, "/time"))?,
            status,
            period,
            paused: status == Status::Live && paused,
            clock: match status {
                Status::Finished => "FT".into(),
                Status::Live if soccer && paused => "HT".into(),
                Status::Live if soccer && !minute.is_empty() => format!("{minute}'"),
                Status::Scheduled => String::new(),
                _ => shown,
            },
            home: side(text(m, "/home"), text(m, "/home_score")),
            away: side(text(m, "/away"), text(m, "/away_score")),
            ..Default::default()
        })
    })
    .collect()
}

fn ordinal(n: i64) -> String {
    let end = match n {
        1 => "st",
        2 => "nd",
        3 => "rd",
        _ => "th",
    };
    format!("{n}{end}")
}

fn nhl_scores(_: &League, v: &[Value]) -> Vec<Event> {
    let all = v.iter().flat_map(|v| list(v, "/games"));
    all.filter_map(|g| {
        let status = match (
            text(g, "/gameScheduleState").as_str(),
            text(g, "/gameState").as_str(),
        ) {
            ("PPD", _) => Status::Postponed,
            ("CNCL", _) => Status::Cancelled,
            (_, "LIVE" | "CRIT") => Status::Live,
            (_, "FINAL" | "OFF" | "OVER") => Status::Finished,
            _ => Status::Scheduled,
        };
        let period = g["periodDescriptor"]["number"].as_i64().unwrap_or(0);
        let paused = status == Status::Live && super::flag(g, "/clock/inIntermission");
        let team = |which: &str| {
            side(
                text(g, &format!("/{which}/name/default")),
                text(g, &format!("/{which}/score")),
            )
        };
        Some(Event {
            start: time(&text(g, "/startTimeUTC"))?,
            status,
            period,
            paused,
            clock: match status {
                Status::Live if paused => format!("End of {}", ordinal(period)),
                Status::Live => {
                    format!("{} - {}", text(g, "/clock/timeRemaining"), ordinal(period))
                }
                Status::Finished => match text(g, "/gameOutcome/lastPeriodType").as_str() {
                    "" | "REG" => "Final".into(),
                    last => format!("Final/{last}"),
                },
                _ => String::new(),
            },
            home: team("homeTeam"),
            away: team("awayTeam"),
            ..Default::default()
        })
    })
    .collect()
}

fn mlb_scores(_: &League, v: &[Value]) -> Vec<Event> {
    let days = v.iter().flat_map(|v| list(v, "/dates"));
    days.flat_map(|d| list(d, "/games"))
        .filter_map(|g| {
            let detail = text(g, "/status/detailedState");
            let status = match text(g, "/status/abstractGameState").as_str() {
                _ if detail.starts_with("Postponed") => Status::Postponed,
                _ if detail.starts_with("Cancelled") => Status::Cancelled,
                // It has the state "Live", but nobody plays.
                _ if detail == "Warmup" => Status::Scheduled,
                "Live" => Status::Live,
                "Final" => Status::Finished,
                _ => Status::Scheduled,
            };
            let team = |which: &str| {
                side(
                    text(g, &format!("/teams/{which}/team/name")),
                    text(g, &format!("/teams/{which}/score")),
                )
            };
            Some(Event {
                start: time(&text(g, "/gameDate"))?,
                status,
                period: g["linescore"]["currentInning"].as_i64().unwrap_or(0),
                clock: match status {
                    Status::Live => format!(
                        "{} {}",
                        text(g, "/linescore/inningHalf"),
                        text(g, "/linescore/currentInningOrdinal")
                    )
                    .trim()
                    .to_owned(),
                    Status::Finished => "Final".into(),
                    _ => String::new(),
                },
                home: team("home"),
                away: team("away"),
                ..Default::default()
            })
        })
        .collect()
}

/// This source does not say that a match runs. A goal says it, and the end is known.
fn openliga_scores(_: &League, v: &[Value]) -> Vec<Event> {
    let all = v.iter().flat_map(|v| v.as_array().into_iter().flatten());
    all.filter_map(|m| {
        let end = list(m, "/matchResults")
            .iter()
            .find(|r| r["resultTypeID"] == 2);
        let goal = list(m, "/goals").last();
        let (status, score) = if super::flag(m, "/matchIsFinished") {
            let end = end?;
            (
                Status::Finished,
                [text(end, "/pointsTeam1"), text(end, "/pointsTeam2")],
            )
        } else if let Some(g) = goal {
            (
                Status::Live,
                [text(g, "/scoreTeam1"), text(g, "/scoreTeam2")],
            )
        } else {
            (Status::Scheduled, Default::default())
        };
        let [home, away] = score;
        Some(Event {
            start: time(&text(m, "/matchDateTimeUTC"))?,
            status,
            clock: if status == Status::Finished {
                "FT".into()
            } else {
                String::new()
            },
            home: side(text(m, "/team1/teamName"), home),
            away: side(text(m, "/team2/teamName"), away),
            ..Default::default()
        })
    })
    .collect()
}

fn row(name: String, values: Vec<String>) -> Row {
    Row {
        id: String::new(),
        name,
        logo: String::new(),
        values,
        color: String::new(),
        zone: String::new(),
    }
}

fn table(name: String, columns: &[&str], rows: Vec<Row>) -> Table {
    Table {
        name,
        view: String::new(),
        columns: columns.iter().map(ToString::to_string).collect(),
        rows,
    }
}

const SOCCER: [&str; 6] = ["GP", "W", "D", "L", "GD", "P"];

/// ESPN writes +14.
fn signed(n: &str) -> String {
    if n.parse::<i64>().is_ok_and(|n| n > 0) && !n.starts_with('+') {
        format!("+{n}")
    } else {
        n.to_owned()
    }
}

fn sportscore_tables(l: &League, v: &[Value]) -> Vec<Table> {
    let groups = v.iter().flat_map(|v| list(v, "/tables"));
    let mut out: Vec<Table> = groups
        // Basketball also has the tables of cups and of the games before the season.
        .filter(|t| {
            let g = text(t, "/group").to_lowercase();
            !g.contains("cup") && !g.contains("pre-season")
        })
        .map(|t| {
            let soccer = l.sport == "soccer";
            let rows = list(t, "/rows").iter().map(|r| {
                let of = |k: &str| text(r, &format!("/{k}"));
                let values = if soccer {
                    vec![
                        of("p"),
                        of("w"),
                        of("d"),
                        of("l"),
                        signed(&of("gd")),
                        of("pts"),
                    ]
                } else {
                    vec![of("w"), of("l"), of("win_pct"), of("games_back")]
                };
                Row {
                    // "Upgrade Play-offs：Semi-finals"
                    zone: of("promo_name")
                        .replace("Upgrade Team", "Promotion")
                        .replace("Upgrade", "Promotion")
                        .split('：')
                        .next()
                        .unwrap_or_default()
                        .into(),
                    ..row(of("team"), values)
                }
            });
            let name = text(t, "/group");
            table(
                if name.is_empty() { l.name.into() } else { name },
                if soccer {
                    &SOCCER
                } else {
                    &["W", "L", "PCT", "GB"]
                },
                rows.collect(),
            )
        })
        .filter(|t| !t.rows.is_empty())
        .collect();
    super::details::colors_by_name(&mut out);
    out
}

/// Rows in the order of the answer, in one table for each group.
fn grouped(rows: Vec<(String, Row)>, columns: &[&str]) -> Vec<Table> {
    let mut out: Vec<Table> = Vec::new();
    for (group, row) in rows {
        match out.iter_mut().find(|t| t.name == group) {
            Some(t) => t.rows.push(row),
            None => out.push(table(group, columns, vec![row])),
        }
    }
    out
}

fn nhl_tables(_: &League, v: &[Value]) -> Vec<Table> {
    // The answer has the order of the full league, so each division is in its order too.
    let all = v.iter().flat_map(|v| list(v, "/standings"));
    let rows = all.map(|t| {
        let columns = ["gamesPlayed", "wins", "losses", "otLosses", "points"];
        let values = columns.map(|k| text(t, &format!("/{k}"))).into();
        (
            text(t, "/divisionName"),
            row(text(t, "/teamName/default"), values),
        )
    });
    grouped(rows.collect(), &["GP", "W", "L", "OTL", "PTS"])
}

fn mlb_tables(_: &League, v: &[Value]) -> Vec<Table> {
    let all = v.iter().flat_map(|v| list(v, "/records"));
    let rows = all.flat_map(|d| list(d, "/teamRecords")).map(|t| {
        let columns = [
            "wins",
            "losses",
            "winningPercentage",
            "gamesBack",
            "streak/streakCode",
        ];
        let values = columns.map(|k| text(t, &format!("/{k}"))).into();
        (
            text(t, "/team/division/name"),
            row(text(t, "/team/name"), values),
        )
    });
    grouped(rows.collect(), &["W", "L", "PCT", "GB", "STRK"])
}

fn f1_tables(_: &League, v: &[Value]) -> Vec<Table> {
    let lists = v
        .iter()
        .flat_map(|v| list(v, "/MRData/StandingsTable/StandingsLists"));
    lists
        .map(|s| {
            let drivers = list(s, "/DriverStandings").iter().map(|d| {
                let name = format!(
                    "{} {}",
                    text(d, "/Driver/givenName"),
                    text(d, "/Driver/familyName")
                );
                row(name, vec![text(d, "/points")])
            });
            let teams = list(s, "/ConstructorStandings")
                .iter()
                .map(|c| row(text(c, "/Constructor/name"), vec![text(c, "/points")]));
            let rows: Vec<Row> = drivers.chain(teams).collect();
            let name = if s["DriverStandings"].is_array() {
                "Drivers"
            } else {
                "Constructors"
            };
            table(name.into(), &["PTS"], rows)
        })
        .filter(|t| !t.rows.is_empty())
        .collect()
}

fn openliga_tables(l: &League, v: &[Value]) -> Vec<Table> {
    let all = v.iter().flat_map(|v| v.as_array().into_iter().flatten());
    let rows: Vec<Row> = all
        .map(|t| {
            let columns = ["matches", "won", "draw", "lost", "goalDiff", "points"];
            let mut values: Vec<String> = columns.map(|k| text(t, &format!("/{k}"))).into();
            values[4] = signed(&values[4]);
            row(text(t, "/teamName"), values)
        })
        .collect();
    if rows.is_empty() {
        return vec![];
    }
    vec![table(l.name.into(), &SOCCER, rows)]
}

fn leader(name: String, team: String, value: String) -> Leader {
    Leader {
        id: String::new(),
        name,
        team,
        logo: String::new(),
        value,
    }
}

fn leader_list(name: &str, rows: Vec<Leader>) -> Option<Leaders> {
    let rows: Vec<Leader> = rows
        .into_iter()
        .filter(|r| !r.name.is_empty() && !r.value.is_empty())
        .take(10)
        .collect();
    (!rows.is_empty()).then(|| Leaders {
        name: name.into(),
        rows,
    })
}

fn sportscore_leaders(_: &League, v: &[Value]) -> Vec<Leaders> {
    let all = v.iter().flat_map(|v| list(v, "/categories"));
    all.filter_map(|c| {
        let rows = list(c, "/leaders")
            .iter()
            .map(|p| leader(text(p, "/player"), text(p, "/team"), text(p, "/display")));
        leader_list(&text(c, "/label"), rows.collect())
    })
    .collect()
}

fn sportscore_scorers(_: &League, v: &[Value]) -> Vec<Leaders> {
    v.iter()
        .filter_map(|v| {
            let (name, key) = match text(v, "/stat_type").as_str() {
                "goals" => ("Goals", "/goals"),
                "assists" => ("Assists", "/assists"),
                _ => return None,
            };
            let rows = list(v, "/scorers")
                .iter()
                .map(|p| leader(text(p, "/player"), text(p, "/team"), text(p, key)));
            leader_list(name, rows.collect())
        })
        .collect()
}

fn nhl_leaders(_: &League, v: &[Value]) -> Vec<Leaders> {
    let Some(v) = v.first() else { return vec![] };
    [
        ("Goals", "/goals"),
        ("Assists", "/assists"),
        ("Points", "/points"),
    ]
    .into_iter()
    .filter_map(|(name, key)| {
        let rows = list(v, key).iter().map(|p| {
            let who = format!(
                "{} {}",
                text(p, "/firstName/default"),
                text(p, "/lastName/default")
            );
            leader(who, text(p, "/teamName/default"), text(p, "/value"))
        });
        leader_list(name, rows.collect())
    })
    .collect()
}

fn mlb_leaders(_: &League, v: &[Value]) -> Vec<Leaders> {
    let wanted = [
        ("Batting Average", "battingAverage", "hitting"),
        ("Home Runs", "homeRuns", "hitting"),
        ("Runs Batted In", "runsBattedIn", "hitting"),
        ("Earned Run Average", "earnedRunAverage", "pitching"),
        ("Wins", "wins", "pitching"),
        ("Strikeouts", "strikeouts", "pitching"),
    ];
    let all: Vec<&Value> = v.iter().flat_map(|v| list(v, "/leagueLeaders")).collect();
    wanted
        .into_iter()
        .filter_map(|(name, category, group)| {
            let found = all
                .iter()
                .find(|c| c["leaderCategory"] == category && c["statGroup"] == group)?;
            let rows = list(found, "/leaders").iter().map(|p| {
                leader(
                    text(p, "/person/fullName"),
                    text(p, "/team/name"),
                    text(p, "/value"),
                )
            });
            leader_list(name, rows.collect())
        })
        .collect()
}

fn openliga_leaders(_: &League, v: &[Value]) -> Vec<Leaders> {
    let all = v.iter().flat_map(|v| v.as_array().into_iter().flatten());
    let mut rows: Vec<(i64, Leader)> = all
        .map(|g| {
            let n = g["goalCount"].as_i64().unwrap_or(0);
            let who = text(g, "/goalGetterName");
            (n, leader(who, String::new(), n.to_string()))
        })
        .collect();
    rows.sort_by_key(|r| -r.0);
    leader_list("Goals", rows.into_iter().map(|r| r.1).collect())
        .into_iter()
        .collect()
}

// ----- The same team, and the same match -----

/// The words of a name without accents, and without the ones that say nothing.
fn words(name: &str) -> Vec<String> {
    let plain: String = name
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'ø' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            '\'' | '’' | '.' => '\0',
            c => c,
        })
        .filter(|c| *c != '\0')
        .collect();
    plain
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| {
            !matches!(
                *w,
                "" | "fc" | "afc" | "cf" | "sc" | "ac" | "as" | "the" | "and" | "club" | "de"
            )
        })
        // The German names of OpenLigaDB
        .map(|w| match w {
            "koln" => "cologne",
            "munchen" => "munich",
            w => w,
        })
        .map(str::to_owned)
        .collect()
}

/// Many teams have these words, so they alone say nothing.
const COMMON: &[&str] = &[
    "city", "united", "state", "town", "county", "real", "sporting", "athletic", "new", "los",
    "san", "st", "saint", "la", "women", "w",
];

/// How well two names fit. 0: another team.
fn likeness(a: &str, b: &str) -> usize {
    let (a, b) = (words(a), words(b));
    if a.is_empty() || b.is_empty() {
        return 0;
    }
    if a == b {
        return 100;
    }
    let women = |w: &[String]| w.iter().any(|w| w == "women" || w == "w");
    if women(&a) != women(&b) {
        return 0;
    }
    let same = |x: &str, y: &str| {
        x == y || x.len().min(y.len()) >= 5 && (x.starts_with(y) || y.starts_with(x))
    };
    let mut strong = 0;
    let mut weak = 0;
    for x in &a {
        if b.iter().any(|y| same(x, y)) {
            if COMMON.contains(&x.as_str()) {
                weak += 1;
            } else {
                strong += 1;
            }
        }
    }
    if strong == 0 { 0 } else { 2 * strong + weak }
}

/// The best one, if only one is the best.
fn only_best<T>(all: impl Iterator<Item = (T, usize)>) -> Option<T> {
    let mut best: Option<(T, usize)> = None;
    let mut tie = false;
    for (t, n) in all.filter(|x| x.1 > 0) {
        match &best {
            Some((_, m)) if n < *m => {}
            Some((_, m)) if n == *m => tie = true,
            _ => {
                best = Some((t, n));
                tie = false;
            }
        }
    }
    best.filter(|_| !tie).map(|b| b.0)
}

/// A team of the first source, for the page and the logo of a row.
#[derive(Clone, Debug, PartialEq)]
pub struct Known {
    pub id: String,
    pub name: String,
    pub logo: String,
}

pub fn find_team<'a>(known: &'a [Known], name: &str) -> Option<&'a Known> {
    only_best(known.iter().map(|k| (k, likeness(&k.name, name))))
}

/// False if most teams are unknown: then the answer is about another competition.
fn is_plausible(known: &[Known], found: usize, all: usize) -> bool {
    known.len() < 4 || found * 2 >= all
}

/// Puts the ids and logos of the first source on the rows. None: this is not our competition.
pub fn link_tables(known: &[Known], mut tables: Vec<Table>) -> Option<Vec<Table>> {
    let (mut found, mut all) = (0, 0);
    // The second table of Formula 1 has the constructors, which have no page.
    for r in tables
        .iter_mut()
        .filter(|t| t.name != "Constructors")
        .flat_map(|t| &mut t.rows)
    {
        all += 1;
        if let Some(k) = find_team(known, &r.name) {
            found += 1;
            r.id.clone_from(&k.id);
            r.name.clone_from(&k.name);
            r.logo.clone_from(&k.logo);
        }
    }
    (all > 0 && is_plausible(known, found, all)).then_some(tables)
}

pub fn link_leaders(known: &[Known], mut lists: Vec<Leaders>) -> Option<Vec<Leaders>> {
    let (mut found, mut all) = (0, 0);
    for r in lists.iter_mut().flat_map(|l| &mut l.rows) {
        if r.team.is_empty() {
            continue;
        }
        all += 1;
        if let Some(k) = find_team(known, &r.team) {
            found += 1;
            r.id.clone_from(&k.id);
            r.team.clone_from(&k.name);
            r.logo.clone_from(&k.logo);
        }
    }
    (!lists.is_empty() && is_plausible(known, found, all)).then_some(lists)
}

/// The match of a backup that is `ours`, with its sides in our order.
/// None: no match fits, or two fit equally well.
pub fn find_match(ours: &Event, theirs: &[Event]) -> Option<Event> {
    let (home, away) = (ours.home.as_ref()?, ours.away.as_ref()?);
    let fit = |h: &Side, a: &Side| {
        let (h, a) = (likeness(&home.name, &h.name), likeness(&away.name, &a.name));
        if h > 0 && a > 0 { h + a } else { 0 }
    };
    let mut all: Vec<(usize, i64, Event)> = Vec::new();
    for t in theirs {
        let away_from = (t.start - ours.start).abs();
        let (Some(h), Some(a)) = (&t.home, &t.away) else {
            continue;
        };
        if away_from >= 3 * HOUR {
            continue;
        }
        // On neutral ground, a source can have the sides in the other order.
        let (same, turned) = (fit(h, a), fit(a, h));
        let mut t = t.clone();
        if turned > same {
            std::mem::swap(&mut t.home, &mut t.away);
        }
        if same.max(turned) > 0 {
            all.push((same.max(turned), away_from, t));
        }
    }
    // The best names, and then the nearest start: a baseball team can play two times a day.
    all.sort_by_key(|x| (std::cmp::Reverse(x.0), x.1));
    if let [a, b, ..] = all.as_slice()
        && (a.0, a.1) == (b.0, b.1)
    {
        return None;
    }
    all.into_iter().next().map(|x| x.2)
}

/// Our event with the news of a backup. None: it says nothing new that can be true.
pub fn update(ours: &Event, theirs: &Event, source: &str, now: i64) -> Option<Event> {
    let mut out = ours.clone();
    match theirs.status {
        Status::Scheduled | Status::Removed => return None,
        Status::Postponed | Status::Cancelled => {
            // One source alone does not stop a match that runs.
            if ours.status != Status::Scheduled {
                return None;
            }
        }
        Status::Live if now < ours.start - 10 * MINUTE => return None,
        // No game is over so soon: this is another one.
        Status::Finished if now < ours.start + 45 * MINUTE => return None,
        Status::Live | Status::Finished => {
            let (h, a) = (points(theirs.home.as_ref())?, points(theirs.away.as_ref())?);
            let ended = theirs.status == Status::Finished;
            for (side, n, other) in [(&mut out.home, h, a), (&mut out.away, a, h)] {
                let side = side.as_mut()?;
                side.score = n.to_string();
                side.winner = ended && n > other;
            }
        }
    }
    out.status = theirs.status;
    out.paused = theirs.paused;
    // A text without the minute is better than the wrong minute.
    out.clock.clone_from(&theirs.clock);
    if theirs.period > 0 {
        out.period = theirs.period;
    }
    source.clone_into(&mut out.source);
    Some(out)
}

pub fn points(s: Option<&Side>) -> Option<u32> {
    s?.score.parse().ok()
}

/// One side has fewer points than before.
pub fn is_lower(old: &Event, new: &Event) -> bool {
    [(&old.home, &new.home), (&old.away, &new.away)]
        .into_iter()
        .any(|(o, n)| points(n.as_ref()) < points(o.as_ref()))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::catalog;

    const T: i64 = 1_798_288_200_000; // 2026-12-26 12:30 UTC

    fn l(id: &str) -> League {
        catalog::league(id).unwrap()
    }

    fn game(home: &str, away: &str, start: i64, status: Status, score: (&str, &str)) -> Event {
        Event {
            id: "espn:1".into(),
            sport: "soccer".into(),
            start,
            status,
            has_live: true,
            home: side(home.into(), score.0.into()),
            away: side(away.into(), score.1.into()),
            ..Default::default()
        }
    }

    fn open(home: &str, away: &str) -> Event {
        game(home, away, T, Status::Scheduled, ("", ""))
    }

    fn score(e: &Event) -> (&str, &str) {
        (
            &e.home.as_ref().unwrap().score,
            &e.away.as_ref().unwrap().score,
        )
    }

    #[test]
    fn names_of_the_same_team() {
        for (a, b) in [
            ("Barcelona", "FC Barcelona"),
            ("Bayern Munich", "FC Bayern München"),
            ("FC Cologne", "1. FC Köln"),
            ("Hamburg SV", "Hamburger SV"),
            ("Bayer Leverkusen", "Bayer 04 Leverkusen"),
            ("Internazionale", "Inter Milan"),
            ("Paris Saint-Germain", "Paris Saint Germain"),
            ("Atlético Madrid", "Atletico Madrid"),
            ("Tampa Bay Lightning", "Lightning"),
            ("Nott'm Forest", "Nottm Forest"),
            ("Heart of Midlothian", "Heart of Midlothian F.C."),
        ] {
            assert!(likeness(a, b) > 0 && likeness(b, a) > 0, "{a} = {b}");
        }
        for (a, b) in [
            ("Manchester City", "Leicester City"),
            ("Real Madrid", "Real Sociedad"),
            ("New York Rangers", "New Jersey Devils"),
            ("San Antonio Spurs", "San Diego Padres"),
            ("Chelsea", "Chelsea Women"),
            ("", "Chelsea"),
            ("FC", "FC"),
        ] {
            assert_eq!(likeness(a, b), 0, "{a} is not {b}");
        }
    }

    #[test]
    fn a_team_is_found_only_when_it_is_certain() {
        let known = [
            "Manchester City",
            "Manchester United",
            "AC Milan",
            "Internazionale",
        ]
        .map(|n| Known {
            id: n.into(),
            name: n.into(),
            logo: String::new(),
        });
        let find = |n| find_team(&known, n).map(|k| k.id.as_str());
        assert_eq!(find("Manchester United FC"), Some("Manchester United"));
        assert_eq!(find("Manchester"), None, "two teams fit");
        assert_eq!(find("Inter Milan"), None, "two teams fit");
        assert_eq!(find("Arsenal"), None);
    }

    #[test]
    fn the_same_match_needs_both_teams_and_the_time() {
        let ours = open("Chelsea", "Arsenal");
        let live = |h, a, t, s| game(h, a, t, Status::Live, s);
        let find = |all: &[Event]| find_match(&ours, all).map(|e| score(&e).0.to_owned());
        assert_eq!(find(&[]), None);
        assert_eq!(find(&[live("Chelsea FC", "Fulham", T, ("1", "0"))]), None);
        let late = live("Chelsea", "Arsenal", T + 3 * HOUR, ("1", "0"));
        assert_eq!(find(&[late]), None);
        // The exact name is better, also when it is not the first one.
        let women = live("Chelsea Women", "Arsenal Women", T, ("5", "0"));
        let men = live("Chelsea FC", "Arsenal FC", T + MINUTE, ("2", "1"));
        assert_eq!(find(&[women.clone(), men.clone()]), Some("2".into()));
        assert_eq!(find(&[women]), None);
        // Two that fit equally well: nobody knows.
        assert_eq!(find(&[men.clone(), men.clone()]), None);
        let mut other = men.clone();
        other.start += 30 * MINUTE;
        assert_eq!(find(&[other, men]), Some("2".into()), "the nearest start");
        // The sides in the other order
        let turned = live("Arsenal", "Chelsea", T, ("0", "3"));
        let e = find_match(&ours, &[turned]).unwrap();
        assert_eq!(score(&e), ("3", "0"));
        // An event without teams, for example a race
        let race = Event::default();
        assert_eq!(find_match(&race, std::slice::from_ref(&ours)), None);
        assert_eq!(find_match(&ours, &[race]), None);
    }

    #[test]
    fn two_games_on_one_day_do_not_mix() {
        let first = game("Cubs", "Reds", T, Status::Finished, ("4", "3"));
        let second = game("Cubs", "Reds", T + 2 * HOUR, Status::Live, ("1", "0"));
        let all = [first, second];
        let mut ours = open("Chicago Cubs", "Cincinnati Reds");
        let of = |e: &Event| score(&find_match(e, &all).unwrap()).0.to_owned();
        assert_eq!(of(&ours), "4");
        ours.start += 2 * HOUR;
        assert_eq!(of(&ours), "1");
    }

    #[test]
    fn a_backup_changes_only_what_can_be_true() {
        let ours = open("Chelsea", "Arsenal");
        let their = |status, s| game("a", "b", T, status, s);
        let at = |t, status, s| update(&ours, &their(status, s), "X", t);
        let e = at(T + 20 * MINUTE, Status::Live, ("1", "0")).unwrap();
        assert_eq!((e.status, score(&e)), (Status::Live, ("1", "0")));
        assert_eq!((e.source.as_str(), e.id.as_str()), ("X", "espn:1"));
        assert_eq!(e.home.as_ref().unwrap().name, "Chelsea", "our names stay");
        assert!(!e.home.as_ref().unwrap().winner);

        let late = T + 2 * HOUR;
        let e = at(late, Status::Finished, ("1", "2")).unwrap();
        assert!(e.away.as_ref().unwrap().winner && !e.home.as_ref().unwrap().winner);

        assert!(at(late, Status::Scheduled, ("", "")).is_none());
        assert!(at(late, Status::Live, ("", "")).is_none(), "no score");
        assert!(at(late, Status::Live, ("1", "x")).is_none());
        assert!(
            at(T - HOUR, Status::Live, ("1", "0")).is_none(),
            "too early"
        );
        let soon = at(T + 30 * MINUTE, Status::Finished, ("1", "0"));
        assert!(soon.is_none(), "no match is so short");
        let off = at(T, Status::Postponed, ("", "")).unwrap();
        assert_eq!(off.status, Status::Postponed);
        let runs = their(Status::Live, ("1", "0"));
        let off = their(Status::Cancelled, ("", ""));
        assert!(update(&runs, &off, "X", late).is_none(), "it runs already");
    }

    #[test]
    fn a_lower_score() {
        let of = |s| game("a", "b", T, Status::Live, s);
        assert!(is_lower(&of(("2", "1")), &of(("1", "1"))));
        assert!(is_lower(&of(("1", "0")), &of(("0", "3"))));
        assert!(is_lower(&of(("1", "0")), &of(("", ""))));
        assert!(!is_lower(&of(("1", "0")), &of(("1", "1"))));
        assert!(!is_lower(&of(("", "")), &of(("0", "0"))));
    }

    #[test]
    fn sportscore_matches() {
        let m = |status: &str, shown: &str, minute: Value| {
            json!({"home": "Chelsea", "away": "Arsenal", "home_score": "1",
            "away_score": "0", "status": status, "status_text": shown, "live_minute": minute, "time": "2026-12-26T12:30:00+00:00"})
        };
        let root = json!({"matches": [
            m("live", "First half", json!("23")), m("live", "Half-time", json!(null)), m("live", "Second half", json!("90+2")),
            m("finished", "Finished", json!(null)), m("upcoming", "Not started", json!(null)), m("upcoming", "Postponed", json!(null)),
            m("strange", "", json!(null)), {"status": "live"}]});
        let all = sportscore_scores(&l("soccer/eng.1"), std::slice::from_ref(&root));
        let short: Vec<_> = all
            .iter()
            .map(|e| (e.status, e.clock.as_str(), e.period, e.paused))
            .collect();
        assert_eq!(
            short,
            [
                (Status::Live, "23'", 1, false),
                (Status::Live, "HT", 1, true),
                (Status::Live, "90+2'", 2, false),
                (Status::Finished, "FT", 0, false),
                (Status::Scheduled, "", 0, false),
                (Status::Postponed, "Postponed", 0, false),
            ]
        );
        assert_eq!((all[0].start, score(&all[0])), (T, ("1", "0")));
        let nba = json!({"matches": [m("live", "3rd quarter", json!(null))]});
        let e = &sportscore_scores(&l("basketball/nba"), &[nba])[0];
        assert_eq!((e.clock.as_str(), e.period), ("3rd quarter", 3));
    }

    #[test]
    fn nhl_and_mlb_games() {
        let nhl = |state: &str, plan: &str, pause: bool, last: &str| {
            json!({"startTimeUTC": "2026-12-26T12:30:00Z", "gameState": state,
            "gameScheduleState": plan, "homeTeam": {"name": {"default": "Lightning"}, "score": 1}, "awayTeam": {"name": {"default": "Blues"}, "score": 2},
            "clock": {"timeRemaining": "12:34", "inIntermission": pause}, "periodDescriptor": {"number": 2}, "gameOutcome": {"lastPeriodType": last}})
        };
        let root = json!({"games": [nhl("LIVE", "OK", false, ""), nhl("CRIT", "OK", true, ""), nhl("OFF", "OK", false, "SO"),
            nhl("FINAL", "OK", false, "REG"), nhl("FUT", "OK", false, ""), nhl("FUT", "PPD", false, ""), nhl("FUT", "CNCL", false, "")]});
        let all = nhl_scores(&l("hockey/nhl"), &[root]);
        let short: Vec<_> = all.iter().map(|e| (e.status, e.clock.as_str())).collect();
        assert_eq!(
            short,
            [
                (Status::Live, "12:34 - 2nd"),
                (Status::Live, "End of 2nd"),
                (Status::Finished, "Final/SO"),
                (Status::Finished, "Final"),
                (Status::Scheduled, ""),
                (Status::Postponed, ""),
                (Status::Cancelled, ""),
            ]
        );
        assert!(all[1].paused);
        assert_eq!(score(&all[0]), ("1", "2"));

        let mlb = |state: &str, detail: &str| {
            json!({"gameDate": "2026-12-26T12:30:00Z", "status": {"abstractGameState": state, "detailedState": detail},
            "teams": {"home": {"team": {"name": "Tigers"}, "score": 3}, "away": {"team": {"name": "Rays"}, "score": 4}},
            "linescore": {"currentInning": 5, "currentInningOrdinal": "5th", "inningHalf": "Top"}})
        };
        let root = json!({"dates": [{"games": [mlb("Live", "In Progress"), mlb("Live", "Warmup"), mlb("Final", "Final"),
            mlb("Final", "Postponed"), mlb("Final", "Cancelled"), mlb("Preview", "Scheduled")]}]});
        let all = mlb_scores(&l("baseball/mlb"), &[root]);
        let short: Vec<_> = all.iter().map(|e| (e.status, e.clock.as_str())).collect();
        assert_eq!(short[0], (Status::Live, "Top 5th"));
        assert_eq!(short[2], (Status::Finished, "Final"));
        let rest: Vec<_> = [1, 3, 4, 5].map(|i| short[i].0).into();
        let (s, p, c) = (Status::Scheduled, Status::Postponed, Status::Cancelled);
        assert_eq!(rest, [s, p, c, s]);
    }

    #[test]
    fn openliga_says_only_what_it_knows() {
        let m = |end: bool, goals: Value, results: Value| {
            json!({"matchDateTimeUTC": "2026-12-26T12:30:00Z", "matchIsFinished": end,
            "team1": {"teamName": "FC Augsburg"}, "team2": {"teamName": "SC Paderborn 07"}, "goals": goals, "matchResults": results})
        };
        let goal = json!([{"scoreTeam1": 0, "scoreTeam2": 1}, {"scoreTeam1": 1, "scoreTeam2": 1}]);
        let end = json!([{"resultTypeID": 2, "pointsTeam1": 2, "pointsTeam2": 1}, {"resultTypeID": 1, "pointsTeam1": 0, "pointsTeam2": 1}]);
        let root = json!([
            m(false, json!([]), json!([])),
            m(false, goal.clone(), json!([])),
            m(true, goal, end),
            m(true, json!([]), json!([]))
        ]);
        let all = openliga_scores(&l("soccer/ger.1"), &[root]);
        let short: Vec<_> = all.iter().map(|e| (e.status, score(e))).collect();
        assert_eq!(
            short,
            [
                (Status::Scheduled, ("", "")),
                (Status::Live, ("1", "1")),
                (Status::Finished, ("2", "1")),
            ]
        );
    }

    #[test]
    fn the_zones_of_a_backup_have_our_colours() {
        let zones = |names: &[&str]| -> Vec<(String, String)> {
            let rows: Vec<_> = names
                .iter()
                .map(|n| json!({"team": "T", "promo_name": n, "promo_color": "#fa8072"}))
                .collect();
            let v = [json!({"tables": [{"group": "", "rows": rows}]})];
            let t = sportscore_tables(&l("soccer/ger.1"), &v).remove(0);
            t.rows.into_iter().map(|r| (r.zone, r.color)).collect()
        };
        let is = |z: &str, c: &str| (z.to_owned(), c.to_owned());
        assert_eq!(
            zones(&[
                "Champions League league stage",
                "Europa League league stage",
                "UEFA ECL Qualification",
                "",
                "Relegation Playoffs",
                "Relegation"
            ]),
            [
                is("Champions League league stage", "#1FA463"),
                is("Europa League league stage", "#2F7DF6"),
                is("UEFA ECL Qualification", "#9B5DE5"),
                is("", ""),
                is("Relegation Playoffs", "#F59E0B"),
                is("Relegation", "#D9303E"),
            ]
        );
        assert_eq!(
            zones(&[
                "Upgrade Team",
                "Upgrade Play-offs：Simi-finals",
                "Upgrade Play-offs：Quarter-finals"
            ]),
            [
                is("Promotion", "#1FA463"),
                is("Promotion Play-offs", "#2F7DF6"),
                is("Promotion Play-offs", "#2F7DF6")
            ]
        );
    }

    #[test]
    fn tables_of_all_sources() {
        let one = |t: &Table| {
            let r = &t.rows[0];
            (t.name.clone(), r.name.clone(), r.values.join(" "))
        };
        let is = |t: &Table, name: &str, team: &str, values: &str| {
            assert_eq!(one(t), (name.into(), team.into(), values.into()));
            assert_eq!(t.columns.len(), t.rows[0].values.len());
        };
        let rows = json!([{"team": "Arsenal", "p": 16, "w": 11, "d": 4, "l": 1, "gd": 14, "pts": 37, "win_pct": ".700", "games_back": "-"}]);
        let root = json!({"tables": [{"group": "", "rows": rows}, {"group": "Commissioner's Cup East", "rows": rows},
            {"group": "Pre-Season Standings", "rows": rows}, {"group": "Empty", "rows": []}]});
        let v = [root];
        let soccer = sportscore_tables(&l("soccer/eng.1"), &v);
        assert_eq!(soccer.len(), 1);
        is(&soccer[0], "Premier League", "Arsenal", "16 11 4 1 +14 37");
        let nba = sportscore_tables(&l("basketball/nba"), &v);
        is(&nba[0], "NBA", "Arsenal", "11 1 .700 -");

        let team = |d: &str, n: &str| json!({"divisionName": d, "teamName": {"default": n}, "gamesPlayed": 39, "wins": 27, "losses": 8, "otLosses": 4, "points": 58});
        let root = json!({"standings": [team("Pacific", "A"), team("Central", "B"), team("Pacific", "C")]});
        let nhl = nhl_tables(&l("hockey/nhl"), &[root]);
        assert_eq!((nhl.len(), nhl[0].rows.len()), (2, 2));
        is(&nhl[0], "Pacific", "A", "39 27 8 4 58");

        let root = json!({"records": [{"teamRecords": [{"team": {"name": "Rays", "division": {"name": "AL East"}}, "wins": 98, "losses": 64,
            "winningPercentage": ".605", "gamesBack": "-", "streak": {"streakCode": "L1"}}]}]});
        let mlb = mlb_tables(&l("baseball/mlb"), &[root]);
        is(&mlb[0], "AL East", "Rays", "98 64 .605 - L1");

        let list = |key: &str, row: Value| json!({"MRData": {"StandingsTable": {"StandingsLists": [{key: [row]}]}}});
        let drivers = list(
            "DriverStandings",
            json!({"points": "442", "Driver": {"givenName": "Andrea Kimi", "familyName": "Antonelli"}}),
        );
        let teams = list(
            "ConstructorStandings",
            json!({"points": "736", "Constructor": {"name": "Mercedes"}}),
        );
        let f1 = f1_tables(&l("racing/f1"), &[drivers, teams]);
        is(&f1[0], "Drivers", "Andrea Kimi Antonelli", "442");
        is(&f1[1], "Constructors", "Mercedes", "736");
        // The constructors do not count as unknown drivers.
        let known = [Known {
            id: "racing/f1:1".into(),
            name: "Kimi Antonelli".into(),
            logo: String::new(),
        }];
        assert_eq!(
            link_tables(&known, f1).unwrap()[0].rows[0].id,
            "racing/f1:1"
        );

        let root = json!([{"teamName": "Bayer 04 Leverkusen", "matches": 14, "won": 10, "draw": 1, "lost": 3, "goalDiff": -16, "points": 31}]);
        let bl = openliga_tables(&l("soccer/ger.1"), &[root]);
        is(
            &bl[0],
            "Bundesliga",
            "Bayer 04 Leverkusen",
            "14 10 1 3 -16 31",
        );
    }

    #[test]
    fn leaders_of_all_sources() {
        let is = |all: &[Leaders], i: usize, name: &str, who: &str, value: &str| {
            let r = &all[i].rows[0];
            assert_eq!(
                (all[i].name.as_str(), r.name.as_str(), r.value.as_str()),
                (name, who, value)
            );
        };
        let p = json!({"player": "Haaland", "team": "Manchester City", "goals": 15, "assists": 2, "display": "36.0"});
        let v = [
            json!({"stat_type": "goals", "scorers": [p]}),
            json!({"stat_type": "assists", "scorers": [p]}),
            json!({"stat_type": "?"}),
        ];
        let all = sportscore_scorers(&l("soccer/eng.1"), &v);
        is(&all, 0, "Goals", "Haaland", "15");
        is(&all, 1, "Assists", "Haaland", "2");
        let v = [
            json!({"categories": [{"label": "Points per game", "leaders": [p]}, {"label": "Empty", "leaders": []}]}),
        ];
        let all = sportscore_leaders(&l("basketball/nba"), &v);
        assert_eq!(all.len(), 1);
        is(&all, 0, "Points per game", "Haaland", "36.0");
        let v = [
            json!({"goals": [{"firstName": {"default": "Leon"}, "lastName": {"default": "Draisaitl"}, "teamName": {"default": "Oilers"}, "value": 32}]}),
        ];
        is(
            &nhl_leaders(&l("hockey/nhl"), &v),
            0,
            "Goals",
            "Leon Draisaitl",
            "32",
        );
        let list = |group: &str, value: &str| {
            json!({"leaderCategory": "homeRuns", "statGroup": group,
            "leaders": [{"value": value, "person": {"fullName": "Schwarber"}, "team": {"name": "Phillies"}}]})
        };
        let v = [json!({"leagueLeaders": [list("catching", "140"), list("hitting", "45")]})];
        is(
            &mlb_leaders(&l("baseball/mlb"), &v),
            0,
            "Home Runs",
            "Schwarber",
            "45",
        );
        let v = [
            json!([{"goalGetterName": "B", "goalCount": 3}, {"goalGetterName": "A", "goalCount": 14}]),
        ];
        is(
            &openliga_leaders(&l("soccer/ger.1"), &v),
            0,
            "Goals",
            "A",
            "14",
        );
    }

    /// A refusal, a page in HTML that is JSON, or a new format: no list, and no panic.
    #[test]
    fn strange_answers_give_nothing() {
        let today = jiff::civil::date(2026, 12, 25);
        for v in [
            json!(null),
            json!({}),
            json!([]),
            json!({"matches": 5, "tables": {}}),
            json!([1, "x"]),
        ] {
            for league in catalog::leagues() {
                for b in scores(&league, T, "123") {
                    let v: Vec<Value> = b.urls.iter().map(|_| v.clone()).collect();
                    let found = (b.read)(&league, &v);
                    assert!(
                        found.iter().all(|e| e.status == Status::Scheduled),
                        "{}",
                        b.name
                    );
                }
                for b in tables(&league, today) {
                    let found = (b.read)(&league, std::slice::from_ref(&v));
                    let known = ["A", "B", "C", "D"].map(|n| Known {
                        id: n.into(),
                        name: n.into(),
                        logo: String::new(),
                    });
                    assert!(link_tables(&known, found).is_none(), "{} {v}", b.name);
                }
                for b in leaders(&league, today) {
                    assert!(
                        (b.read)(&league, std::slice::from_ref(&v)).is_empty(),
                        "{}",
                        b.name
                    );
                }
            }
        }
    }

    #[test]
    fn a_table_of_another_competition_is_refused() {
        let known: Vec<Known> = ["Arsenal", "Chelsea", "Everton", "Fulham"]
            .iter()
            .map(|n| Known {
                id: format!("id:{n}"),
                name: (*n).into(),
                logo: "x.png".into(),
            })
            .collect();
        let t = |names: &[&str]| {
            vec![table(
                "T".into(),
                &["P"],
                names
                    .iter()
                    .map(|n| row((*n).into(), vec!["1".into()]))
                    .collect(),
            )]
        };
        let ok = link_tables(&known, t(&["Arsenal FC", "Chelsea FC", "Unknown"])).unwrap();
        let r = &ok[0].rows;
        assert_eq!(
            (r[0].id.as_str(), r[0].name.as_str(), r[0].logo.as_str()),
            ("id:Arsenal", "Arsenal", "x.png")
        );
        assert_eq!((r[2].id.as_str(), r[2].name.as_str()), ("", "Unknown"));
        assert!(link_tables(&known, t(&["Ajax", "PSV", "Arsenal"])).is_none());
        assert!(link_tables(&known, vec![]).is_none());
        // With no known teams yet, nobody can check it.
        assert!(link_tables(&[], t(&["Ajax"])).is_some());

        let list = |team: &str| {
            vec![Leaders {
                name: "Goals".into(),
                rows: vec![leader("P".into(), team.into(), "1".into())],
            }]
        };
        assert_eq!(
            link_leaders(&known, list("Fulham")).unwrap()[0].rows[0].id,
            "id:Fulham"
        );
        assert!(link_leaders(&known, list("Ajax")).is_none());
        assert!(
            link_leaders(&known, list("")).is_some(),
            "this source has no teams"
        );
        assert!(link_leaders(&known, vec![]).is_none());
    }

    #[test]
    fn addresses() {
        let night = time("2026-12-27T01:00Z").unwrap(); // the evening before in New York
        let of = |id: &str| -> Vec<String> {
            scores(&l(id), night, "123")
                .into_iter()
                .flat_map(|b| b.urls)
                .collect()
        };
        assert!(of("hockey/nhl")[0].ends_with("/score/2026-12-26"));
        assert!(
            of("soccer/eng.1")[0].contains("date=2026-12-27&competition=english-premier-league")
        );
        assert!(of("soccer/eng.fa")[0].contains("status=live"));
        assert!(of("basketball/nba")[0].contains("competition=national-basketball-association"));
        assert_eq!(of("soccer/ger.1").len(), 3);
        assert!(of("tennis/atp").iter().all(|u| !u.contains("sportscore")));
        let d = jiff::civil::date;
        assert_eq!(
            (autumn_season(d(2027, 5, 1)), autumn_season(d(2026, 9, 1))),
            (2026, 2026)
        );
        assert_eq!(
            (mlb_season(d(2027, 2, 1)), mlb_season(d(2027, 4, 1))),
            (2026, 2027)
        );
    }
}

//! The parts of ESPN's match page and tables that the clients show.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{flag, list, text};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Details {
    pub stats: Vec<Stat>,
    pub lineups: Vec<Lineup>,
    /// Goals, scoring plays, cards and substitutions, first one first
    pub plays: Vec<Play>,
    pub attendance: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Stat {
    pub name: String,
    pub home: String,
    pub away: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Lineup {
    pub home: bool,
    pub formation: String,
    pub starters: Vec<Player>,
    pub bench: Vec<Player>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Player {
    pub name: String,
    pub number: String,
    pub position: String,
    /// Went off, or came on
    pub changed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Play {
    pub clock: String,
    /// `goal`, `yellow`, `red`, `sub`, `score`
    pub kind: String,
    pub home: bool,
    pub text: String,
    pub score: String,
}

pub fn details(root: &Value) -> Details {
    let competitors = list(root, "/header/competitions/0/competitors");
    let home_id = competitors
        .iter()
        .find(|c| c["homeAway"] == "home")
        .map(|c| text(c, "/team/id"))
        .unwrap_or_default();
    let is_home = |v: &Value| text(v, "/team/id") == home_id;

    let teams = list(root, "/boxscore/teams");
    let mut out = Details {
        attendance: text(root, "/gameInfo/attendance"),
        ..Default::default()
    };
    if let (Some(h), Some(a)) =
        (teams.iter().find(|t| is_home(t)), teams.iter().find(|t| !is_home(t)))
    {
        for s in list(h, "/statistics") {
            let name = text(s, "/name");
            let other = list(a, "/statistics").iter().find(|x| text(x, "/name") == name);
            let label = Some(text(s, "/label")).filter(|l| !l.is_empty()).unwrap_or(name);
            let (home, away) =
                (text(s, "/displayValue"), other.map_or(String::new(), |o| text(o, "/displayValue")));
            if !home.is_empty() {
                out.stats.push(Stat { name: label, home, away });
            }
        }
    }

    for r in list(root, "/rosters") {
        let players = |starter: bool| {
            let list = list(r, "/roster").iter().filter(move |p| flag(p, "/starter") == starter);
            list.map(|p| Player {
                name: text(p, "/athlete/displayName"),
                number: text(p, "/jersey"),
                position: text(p, "/position/abbreviation"),
                changed: flag(p, "/subbedOut") || flag(p, "/subbedIn"),
            })
            .collect::<Vec<_>>()
        };
        let starters = players(true);
        if !starters.is_empty() {
            out.lineups.push(Lineup {
                home: r["homeAway"] == "home",
                formation: text(r, "/formation"),
                starters,
                bench: players(false),
            });
        }
    }
    out.lineups.sort_by_key(|l| !l.home);

    for k in list(root, "/keyEvents") {
        let t = text(k, "/type/type");
        let kind = if flag(k, "/scoringPlay") {
            "goal"
        } else if t.contains("yellow") {
            "yellow"
        } else if t.contains("red") {
            "red"
        } else if t.contains("substitution") {
            "sub"
        } else {
            continue;
        };
        let names: Vec<_> =
            list(k, "/participants").iter().map(|p| text(p, "/athlete/displayName")).collect();
        let line = match (kind, names.as_slice()) {
            ("sub", [on, off, ..]) => format!("{on} for {off}"),
            ("goal", [by, help, ..]) => format!("{by} (assist: {help})"),
            (_, [who, ..]) => who.clone(),
            _ => text(k, "/shortText"),
        };
        out.plays.push(Play {
            clock: text(k, "/clock/displayValue"),
            kind: kind.into(),
            home: is_home(k),
            text: line,
            score: String::new(),
        });
    }
    for p in list(root, "/scoringPlays") {
        let period = text(p, "/period/number");
        out.plays.push(Play {
            clock: format!("P{period} {}", text(p, "/clock/displayValue")),
            kind: "score".into(),
            home: is_home(p),
            text: text(p, "/text"),
            score: format!("{} - {}", text(p, "/homeScore"), text(p, "/awayScore")),
        });
    }
    out
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Table {
    pub name: String,
    pub columns: Vec<String>,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Row {
    pub id: String,
    pub name: String,
    pub logo: String,
    pub values: Vec<String>,
    /// The colour of a place, for example for the Champions League
    pub color: String,
}

pub fn standings(league: &crate::catalog::League, root: &Value) -> Vec<Table> {
    let wanted: &[&str] = match league.sport {
        "soccer" | "rugby" | "aussie" => &["GP", "W", "D", "L", "GD", "P"],
        "motorsport" => &["PTS"],
        "hockey" => &["GP", "W", "L", "OTL", "PTS"],
        "football" => &["W", "L", "T", "PCT", "DIFF"],
        _ => &["W", "L", "PCT", "GB", "STRK"],
    };
    let mut out = Vec::new();
    tables(league, root, wanted, &mut out);
    out
}

fn tables(league: &crate::catalog::League, v: &Value, wanted: &[&str], out: &mut Vec<Table>) {
    for child in list(v, "/children") {
        tables(league, child, wanted, out);
    }
    let entries = list(v, "/standings/entries");
    let Some(first) = entries.first() else { return };
    let has = |c: &&&str| list(first, "/stats").iter().any(|s| s["abbreviation"] == **c);
    let columns: Vec<&str> = wanted.iter().filter(has).copied().collect();
    let mut rows: Vec<(i64, Row)> = entries
        .iter()
        .map(|e| {
            let stat = |name: &str| {
                let s = list(e, "/stats").iter().find(|s| s["abbreviation"] == name || s["name"] == name);
                s.map_or(String::new(), |s| text(s, "/displayValue"))
            };
            let who = if e["team"].is_object() { &e["team"] } else { &e["athlete"] };
            let logo = [text(who, "/logos/0/href"), text(who, "/flag/href")];
            let place = ["rank", "playoffSeed"].iter().find_map(|n| stat(n).parse().ok());
            let row = Row {
                id: super::espn::team_id(league, &text(who, "/id")),
                name: text(who, "/displayName"),
                logo: logo.into_iter().find(|l| !l.is_empty()).unwrap_or_default(),
                values: columns.iter().map(|c| stat(c)).collect(),
                color: text(e, "/note/color"),
            };
            (place.unwrap_or(i64::MAX), row)
        })
        .collect();
    rows.sort_by_key(|r| r.0);
    out.push(Table {
        name: text(v, "/name"),
        columns: columns.into_iter().map(str::to_owned).collect(),
        rows: rows.into_iter().map(|r| r.1).collect(),
    });
}

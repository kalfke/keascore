//! The parts of ESPN's match page and tables that the clients show.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{flag, list, text};
use crate::{diff::minute, model::Incident};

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
    /// The kinds of an `Incident`, `sub`, `score`
    pub kind: String,
    pub home: bool,
    pub text: String,
    pub score: String,
}

fn cancelled_goal(clock: String, home: bool, who: &str) -> Play {
    let text = format!("Goal cancelled: {who}");
    Play {
        clock,
        kind: "cancelled_goal".into(),
        home,
        text: text.trim_end_matches([':', ' ']).into(),
        score: String::new(),
    }
}

/// The cancelled goals that only the live scores showed. They go below the events before them.
pub fn add_cancelled(d: &mut Details, incidents: &[Incident]) {
    if d.plays.is_empty() {
        return; // the page shows the incidents
    }
    for home in [true, false] {
        let known = d
            .plays
            .iter()
            .filter(|p| p.kind == "cancelled_goal" && p.home == home);
        let known = known.count();
        let ours = incidents
            .iter()
            .filter(|i| i.kind == "cancelled_goal" && i.home == home);
        for i in ours.skip(known) {
            let time = minute(&i.clock);
            let later = d.plays.iter().position(|p| minute(&p.clock) > time);
            let at = later.unwrap_or(d.plays.len());
            d.plays
                .insert(at, cancelled_goal(i.clock.clone(), home, &i.player));
        }
    }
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
    if let (Some(h), Some(a)) = (
        teams.iter().find(|t| is_home(t)),
        teams.iter().find(|t| !is_home(t)),
    ) {
        for s in list(h, "/statistics") {
            let name = text(s, "/name");
            let other = list(a, "/statistics")
                .iter()
                .find(|x| text(x, "/name") == name);
            let label = Some(text(s, "/label"))
                .filter(|l| !l.is_empty())
                .unwrap_or(name);
            let (home, away) = (
                text(s, "/displayValue"),
                other.map_or(String::new(), |o| text(o, "/displayValue")),
            );
            if !home.is_empty() {
                out.stats.push(Stat {
                    name: label,
                    home,
                    away,
                });
            }
        }
    }

    for r in list(root, "/rosters") {
        let players = |starter: bool| {
            let list = list(r, "/roster")
                .iter()
                .filter(move |p| flag(p, "/starter") == starter);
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

    let mut times = Vec::new();
    let time = |v: &Value| {
        let value = v["clock"]["value"].as_f64().unwrap_or(0.0);
        (v["period"]["number"].as_i64().unwrap_or(0), value)
    };
    for k in list(root, "/keyEvents") {
        let t = text(k, "/type/type");
        if flag(k, "/shootout") {
            continue;
        }
        let kind = if flag(k, "/scoringPlay") {
            match t.as_str() {
                "own-goal" => "own_goal",
                t if t.starts_with("penalty") => "penalty",
                _ => "goal",
            }
        } else if t.starts_with("penalty") {
            "missed_penalty"
        } else if t.contains("yellow") {
            "yellow"
        } else if t.contains("red") {
            "red"
        } else if t.contains("substitution") {
            "sub"
        } else {
            continue;
        };
        let names: Vec<_> = list(k, "/participants")
            .iter()
            .map(|p| text(p, "/athlete/displayName"))
            .collect();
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
        times.push(time(k));
    }
    // A goal that the video referee cancelled is only in the commentary, and its team has no id.
    let home_name = competitors.iter().find(|c| c["homeAway"] == "home");
    let home_name = home_name.map_or(String::new(), |c| text(c, "/team/displayName"));
    let deleted = list(root, "/commentary").iter().map(|c| &c["play"]);
    for p in deleted.filter(|p| {
        p["type"]["type"] == "deleted-after-review"
            && text(p, "/text").to_uppercase().starts_with("GOAL")
    }) {
        let later = times.iter().position(|t| *t > time(p));
        let at = later.unwrap_or(times.len());
        times.insert(at, time(p));
        let who = text(p, "/participants/0/athlete/displayName");
        out.plays.insert(
            at,
            cancelled_goal(
                text(p, "/clock/displayValue"),
                text(p, "/team/displayName") == home_name,
                &who,
            ),
        );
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
    /// The view that shows it: `Conference`, `Division` or `Overall`. Empty: always
    #[serde(default)]
    pub view: String,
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
    /// What the colour says: `Champions League`, `Relegation`
    #[serde(default)]
    pub zone: String,
}

pub fn standings(league: &crate::catalog::League, root: &Value) -> Vec<Table> {
    let wanted: &[&str] = match league.sport {
        "soccer" | "rugby" | "aussie" => &["GP", "W", "D", "L", "GD", "P"],
        "motorsport" => &["PTS"],
        "hockey" => &["GP", "W", "L", "OTL", "PTS"],
        "football" => &["W", "L", "T", "PCT", "DIFF"],
        _ => &["W", "L", "PCT", "GB", "STRK"],
    };
    // One list for all tables: at the start of a season, a team can have fewer values.
    let columns: Vec<&str> = wanted
        .iter()
        .filter(|c| has_column(root, c))
        .copied()
        .collect();
    if has_views(league.id) {
        let mut out = views(league, root, &columns);
        clear_colors(&mut out);
        return out;
    }
    let mut out = Vec::new();
    tables(league, root, &columns, &mut out);
    let mut out: Vec<Table> = out.into_iter().map(|t| t.0).collect();
    clear_colors(&mut out);
    out
}

// ESPN's colours for the best places, and for the next ones
const FIRST: &str = "#81D6AC";
const SECOND: &str = "#B5E7CE";

/// For a source with other colours: the name says what a zone is.
pub fn colors_by_name(tables: &mut [Table]) {
    for t in &mut *tables {
        let is_down = |r: &Row| r.zone.to_lowercase().contains("relegation");
        let best = t.rows.iter().find(|r| !r.zone.is_empty() && !is_down(r));
        let best = best.map(|r| r.zone.clone());
        for r in t.rows.iter_mut().filter(|r| !r.zone.is_empty()) {
            r.color = if is_down(r) {
                let is_playoff = r.zone.to_lowercase().contains("play");
                if is_playoff { "#FEB4B5" } else { "#FF7F84" }
            } else if best.as_ref() == Some(&r.zone) {
                FIRST
            } else {
                SECOND
            }
            .into();
        }
    }
    clear_colors(tables);
}

/// ESPN's two greens look the same, and the Europa League and the Conference League can share one
/// grey. Here, each zone has its own colour, the same one in all tables of the league.
fn clear_colors(tables: &mut [Table]) {
    const OTHERS: [&str; 4] = ["#2F7DF6", "#9B5DE5", "#12B5C9", "#8A6D4B"];
    let mut names: Vec<String> = Vec::new();
    for r in tables.iter_mut().flat_map(|t| &mut t.rows) {
        if r.color.is_empty() || r.zone.is_empty() {
            continue;
        }
        r.color = match r.color.to_uppercase().as_str() {
            FIRST => "#178A4C",
            "#FF7F84" => "#D9303E",
            "#FEB4B5" => "#F59E0B",
            _ => {
                // "Promotion playoffs" and "Promotion Playoffs" are the same.
                let at = names.iter().position(|n| n.eq_ignore_ascii_case(&r.zone));
                let at = at.unwrap_or_else(|| {
                    names.push(r.zone.clone());
                    names.len() - 1
                });
                r.zone.clone_from(&names[at]);
                let name = r.zone.to_lowercase();
                if name.contains("promotion") && name.contains("play") {
                    "#8EE05F" // next to the dark green of the promotion
                } else {
                    OTHERS[at % OTHERS.len()]
                }
            }
        }
        .into();
    }
}

/// These leagues have conferences, and most of them have divisions. The conferences of college
/// football are more like leagues of their own.
pub fn has_views(league: &str) -> bool {
    matches!(
        league,
        "football/nfl"
            | "basketball/nba"
            | "basketball/wnba"
            | "hockey/nhl"
            | "baseball/mlb"
            | "soccer/usa.1"
    )
}

/// The conferences, the divisions and the full league, all from the smallest tables.
fn views(league: &crate::catalog::League, root: &Value, columns: &[&str]) -> Vec<Table> {
    let names: Vec<String> = columns.iter().map(ToString::to_string).collect();
    let conference = if league.sport == "baseball" {
        "League"
    } else {
        "Conference"
    };
    let (mut conferences, mut divisions) = (Vec::new(), Vec::new());
    for c in list(root, "/children") {
        let mut parts = Vec::new();
        tables(league, c, columns, &mut parts);
        if parts.is_empty() {
            continue;
        }
        let mut rows: Vec<(i64, Row)> = parts
            .iter()
            .flat_map(|(t, places)| places.iter().copied().zip(t.rows.iter().cloned()))
            .collect();
        rows.sort_by_key(|r| r.0);
        let mut rows: Vec<Row> = rows.into_iter().map(|r| r.1).collect();
        let has_divisions = !list(c, "/children").is_empty();
        if league.id == "hockey/nhl" && has_divisions {
            nhl_places(&parts, &mut rows);
        } else {
            playoff_places(league.id, &mut rows);
        }
        if has_divisions {
            for (mut t, _) in parts {
                // A place in the playoffs is that of the conference.
                for r in &mut t.rows {
                    if let Some(same) = rows.iter().find(|x| x.id == r.id) {
                        r.clone_from(same);
                    }
                }
                t.view = "Division".into();
                divisions.push(t);
            }
        }
        conferences.push(Table {
            name: text(c, "/name"),
            view: conference.into(),
            columns: names.clone(),
            rows,
        });
    }
    if conferences.is_empty() {
        return vec![];
    }
    let mut rows: Vec<Row> = conferences.iter().flat_map(|t| t.rows.clone()).collect();
    rows.sort_by_cached_key(|r| {
        let n = |name: &str| number(&names, r, name);
        let games = if league.sport == "hockey" { n("GP") } else { 0 };
        (
            -(n("PTS") + n("P") + n("PCT")),
            games,
            -n("W"),
            -(n("GD") + n("DIFF")),
        )
    });
    if league.id == "basketball/wnba" {
        // The best 8 of the full league
        mark(&mut rows, 8, 0);
    }
    let overall = Table {
        name: league.name.into(),
        view: "Overall".into(),
        columns: names,
        rows,
    };
    let mut out = conferences;
    out.append(&mut divisions);
    out.push(overall);
    out.iter_mut().for_each(games_behind);
    out
}

/// The first 3 of each division, and the best 2 of the others in the conference
fn nhl_places(divisions: &[(Table, Vec<i64>)], conference: &mut [Row]) {
    let direct: Vec<&str> = divisions
        .iter()
        .flat_map(|d| d.0.rows.iter().take(3))
        .map(|r| r.id.as_str())
        .collect();
    let mut wild_cards = 2;
    for r in conference {
        let (color, zone) = if direct.contains(&r.id.as_str()) {
            (FIRST, "Playoffs")
        } else if wild_cards > 0 {
            wild_cards -= 1;
            (SECOND, "Wild Card")
        } else {
            continue;
        };
        r.color = color.into();
        r.zone = zone.into();
    }
}

/// A value of a row, in thousandths; 0 if it is not there.
fn number(columns: &[String], r: &Row, name: &str) -> i64 {
    let at = columns.iter().position(|c| c == name);
    let value = at.and_then(|i| r.values.get(i)?.parse::<f64>().ok());
    (value.unwrap_or(0.0) * 1000.0).round() as i64
}

/// ESPN's number is for the conference only. Each table has its own first team.
fn games_behind(t: &mut Table) {
    let Some(at) = t.columns.iter().position(|c| c == "GB") else {
        return;
    };
    let ahead = |r: &Row| number(&t.columns, r, "W") - number(&t.columns, r, "L");
    let best = t.rows.iter().map(ahead).max().unwrap_or(0);
    let all: Vec<i64> = t.rows.iter().map(|r| best - ahead(r)).collect();
    for (r, n) in t.rows.iter_mut().zip(all) {
        r.values[at] = match n {
            0 => "-".into(),
            n => (n as f64 / 2000.0).to_string(),
        };
    }
}

/// `##B5E7CE` is also in ESPN's data.
fn color(c: &str) -> String {
    let c = c.trim_start_matches('#');
    if c.len() == 6 && c.bytes().all(|b| b.is_ascii_hexdigit()) {
        format!("#{c}")
    } else {
        String::new()
    }
}

/// ESPN has no colours for these leagues. The tables are in the order of the playoffs, one for
/// each conference.
fn playoff_places(league: &str, rows: &mut [Row]) {
    let (direct, play_in) = match league {
        "football/nfl" => (7, 0),
        "basketball/nba" => (6, 4),
        "hockey/nhl" => (8, 0),
        "baseball/mlb" => (6, 0),
        _ => return,
    };
    // A table of a division has fewer teams, and then the place says nothing.
    if rows.len() < 12 || rows.iter().any(|r| !r.zone.is_empty()) {
        return;
    }
    mark(rows, direct, play_in);
}

fn mark(rows: &mut [Row], direct: usize, play_in: usize) {
    for (i, r) in rows.iter_mut().enumerate().take(direct + play_in) {
        let (color, zone) = if i < direct {
            (FIRST, "Playoffs")
        } else {
            (SECOND, "Play-In")
        };
        r.color = color.into();
        r.zone = zone.into();
    }
}

/// A team of one of the tables has this value.
fn has_column(v: &Value, name: &str) -> bool {
    let of_team = |e: &Value| list(e, "/stats").iter().any(|s| s["abbreviation"] == name);
    list(v, "/standings/entries").iter().any(of_team)
        || list(v, "/children").iter().any(|c| has_column(c, name))
}

/// All tables, with the place of each row.
fn tables(
    league: &crate::catalog::League,
    v: &Value,
    columns: &[&str],
    out: &mut Vec<(Table, Vec<i64>)>,
) {
    for child in list(v, "/children") {
        tables(league, child, columns, out);
    }
    let entries = list(v, "/standings/entries");
    if entries.is_empty() {
        return;
    }
    let mut rows: Vec<(i64, Row)> = entries
        .iter()
        .map(|e| {
            let stat = |name: &str| {
                let s = list(e, "/stats")
                    .iter()
                    .find(|s| s["abbreviation"] == name || s["name"] == name);
                s.map_or(String::new(), |s| text(s, "/displayValue"))
            };
            let who = if e["team"].is_object() {
                &e["team"]
            } else {
                &e["athlete"]
            };
            let logo = [text(who, "/logos/0/href"), text(who, "/flag/href")];
            let place = ["rank", "playoffSeed"]
                .iter()
                .find_map(|n| stat(n).parse().ok());
            let row = Row {
                id: super::espn::team_id(league, &text(who, "/id")),
                name: text(who, "/displayName"),
                logo: logo.into_iter().find(|l| !l.is_empty()).unwrap_or_default(),
                values: columns.iter().map(|c| stat(c)).collect(),
                color: color(&text(e, "/note/color")),
                zone: text(e, "/note/description"),
            };
            (place.unwrap_or(i64::MAX), row)
        })
        .collect();
    rows.sort_by_key(|r| r.0);
    let (places, rows) = rows.into_iter().unzip();
    let table = Table {
        name: text(v, "/name"),
        view: String::new(),
        columns: columns.iter().map(ToString::to_string).collect(),
        rows,
    };
    out.push((table, places));
}

/// One list of the best players, for example "Goals"
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Leaders {
    pub name: String,
    pub rows: Vec<Leader>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Leader {
    /// The page to open: the team, or the golf player
    pub id: String,
    pub name: String,
    pub team: String,
    pub logo: String,
    pub value: String,
}

pub fn leaders(league: &crate::catalog::League, root: &Value) -> Vec<Leaders> {
    let mut all = list(root, "/leaders/categories");
    if all.is_empty() {
        all = list(root, "/stats");
    }
    all.iter()
        // In baseball, one pitch is enough to lead this list.
        .filter(|c| c["name"] != "opponentAvg")
        .map(|c| Leaders {
            name: text(c, "/displayName"),
            rows: list(c, "/leaders")
                .iter()
                .take(10)
                .map(|l| leader(league, &text(c, "/name"), l))
                .filter(|l| !l.name.is_empty())
                .collect(),
        })
        .filter(|c| !c.rows.is_empty())
        .collect()
}

fn leader(league: &crate::catalog::League, category: &str, l: &Value) -> Leader {
    let who = &l["athlete"];
    let team = [&l["team"], &who["team"]]
        .into_iter()
        .find(|t| t.is_object())
        .unwrap_or(&Value::Null);
    let page = if league.sport == "golf" { who } else { team };
    let page = text(page, "/id");
    let logo = [text(team, "/logos/0/href"), text(who, "/flag/href")];
    Leader {
        id: if page.is_empty() {
            page
        } else {
            super::espn::team_id(league, &page)
        },
        name: text(who, "/displayName"),
        team: text(team, "/displayName"),
        logo: logo.into_iter().find(|l| !l.is_empty()).unwrap_or_default(),
        value: leader_value(league.sport, category, l),
    }
}

/// The text of the source can be a full line of numbers ("Matches: 16, Goals: 15"), or be rounded
/// too much: 13.5 sacks are "14".
fn leader_value(sport: &str, category: &str, l: &Value) -> String {
    let shown = text(l, "/displayValue");
    let number = shown.replace(['$', '%', ','], "");
    if sport != "football" && number.parse::<f64>().is_ok() {
        return shown;
    }
    let Some(n) = l["value"].as_f64() else {
        return shown;
    };
    if matches!(category, "avg" | "OPS" | "onBasePct" | "slugAvg") {
        // Baseball writes .316
        let s = format!("{n:.3}");
        return s.strip_prefix('0').map_or(s.clone(), str::to_owned);
    }
    if n.fract() == 0.0 {
        format!("{n:.0}")
    } else if sport == "football" {
        format!("{n:.1}")
    } else {
        format!("{n:.2}")
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::catalog;

    fn load(file: &str) -> Value {
        let path = format!("{}/tests/data/{file}", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    }

    #[test]
    fn a_soccer_match() {
        let d = details(&load("espn_summary_soccer.json"));
        assert_eq!(
            (d.stats[0].name.as_str(), d.stats[0].home.as_str()),
            ("Fouls", "4")
        );
        assert_eq!(d.lineups.len(), 2);
        assert!(d.lineups[0].home && !d.lineups[1].home);
        assert!(
            d.lineups
                .iter()
                .all(|l| l.starters.len() == 11 && !l.formation.is_empty())
        );
        assert!(d.lineups[0].bench.iter().any(|p| p.changed));
        let line = |kind: &str| {
            let p = d.plays.iter().find(|p| p.kind == kind).unwrap();
            (p.clock.as_str(), p.home, p.text.as_str())
        };
        assert_eq!(line("yellow"), ("7'", false, "Jacob Greaves"));
        assert_eq!(line("goal"), ("36'", true, "Diego Gómez"));
        assert_eq!(
            line("sub"),
            ("20'", false, "Fatawu Issahaku for Leif Davis")
        );
        // The kick-off and the breaks are not in the list.
        assert!(d.plays.iter().all(|p| !p.text.is_empty()));
    }

    #[test]
    fn scoring_plays_have_the_score() {
        let root = serde_json::json!({
            "header": {"competitions": [{"competitors": [{"homeAway": "home", "team": {"id": "1"}}]}]},
            "scoringPlays": [{
                "team": {"id": "2"}, "text": "Field Goal", "period": {"number": 2},
                "clock": {"displayValue": "2:24"}, "homeScore": 0, "awayScore": 3
            }]
        });
        let p = &details(&root).plays[0];
        assert_eq!(
            (p.clock.as_str(), p.score.as_str(), p.home),
            ("P2 2:24", "0 - 3", false)
        );
    }

    #[test]
    fn an_empty_answer_is_not_an_error() {
        let d = details(&Value::Null);
        assert!(d.stats.is_empty() && d.lineups.is_empty() && d.plays.is_empty());
    }

    #[test]
    fn the_best_players_have_short_values() {
        let one = |id: &str, category: &str, value: f64, shown: &str| {
            let l = catalog::league(id).unwrap();
            let team =
                serde_json::json!({"id": "7", "displayName": "Team", "logos": [{"href": "t.png"}]});
            let list = serde_json::json!([{"name": category, "displayName": "Name", "leaders": [
                {"value": value, "displayValue": shown, "athlete": {"id": "9", "displayName": "Player", "team": team}},
                {"value": 1.0, "displayValue": "1", "athlete": {}}]}]);
            // Soccer has another form.
            let root = if l.sport == "soccer" {
                serde_json::json!({ "stats": list })
            } else {
                serde_json::json!({"leaders": {"categories": list}})
            };
            let all = leaders(&l, &root);
            assert_eq!(
                (all.len(), all[0].rows.len()),
                (1, 1),
                "without a name: no row"
            );
            all[0].rows[0].clone()
        };
        let goals = one(
            "soccer/eng.1",
            "goalsLeaders",
            15.0,
            "Matches: 16, Goals: 15",
        );
        assert_eq!(
            (goals.value.as_str(), goals.id.as_str()),
            ("15", "soccer:7")
        );
        assert_eq!(
            (goals.team.as_str(), goals.logo.as_str()),
            ("Team", "t.png")
        );
        let value = |id, category, v, shown| one(id, category, v, shown).value;
        assert_eq!(
            value("baseball/mlb", "avg", 0.315_69, "179-567, 42 HR"),
            ".316"
        );
        assert_eq!(value("baseball/mlb", "OPS", 1.033_49, "179-567"), "1.033");
        assert_eq!(
            value("baseball/mlb", "ERA", 1.803_4, "174.2 IP, 35 ER"),
            "1.80"
        );
        assert_eq!(value("football/nfl", "sacks", 13.5, "14"), "13.5");
        assert_eq!(
            value("basketball/nba", "pointsPerGame", 36.033, "36.0"),
            "36.0"
        );
        assert_eq!(one("golf/pga", "wins", 5.0, "5").id, "golf:9");
        assert!(leaders(&catalog::league("golf/pga").unwrap(), &Value::Null).is_empty());
    }

    #[test]
    fn a_table_is_in_the_order_of_the_places() {
        // The sample has the last team first.
        let t = &standings(
            &catalog::league("soccer/eng.1").unwrap(),
            &load("espn_table.json"),
        )[0];
        assert_eq!(t.columns, ["GP", "W", "D", "L", "GD", "P"]);
        assert_eq!(
            (t.rows[0].name.as_str(), t.rows[0].id.as_str()),
            ("Arsenal", "soccer:359")
        );
        assert_eq!(
            (t.rows[0].values[0].as_str(), t.rows[0].values[5].as_str()),
            ("16", "37")
        );
        assert_eq!(t.rows[2].name, "Brighton & Hove Albion");
    }

    #[test]
    fn the_views_of_an_american_league() {
        // (team, seed, wins, losses)
        type Team = (&'static str, u32, u32, u32);
        let division = |name: &str, teams: &[Team]| {
            let entries: Vec<_> = teams
                .iter()
                .map(|(id, seed, w, l)| {
                    let pct = f64::from(*w) / f64::from(w + l);
                    let stat = |name: &str, v: String| json!({"abbreviation": name, "displayValue": v});
                    json!({"team": {"id": id, "displayName": id}, "stats": [
                        {"name": "playoffSeed", "displayValue": seed.to_string()},
                        stat("W", w.to_string()), stat("L", l.to_string()), stat("PCT", format!("{pct:.3}")), stat("GB", "99".into())]})
                })
                .collect();
            json!({"name": name, "standings": {"entries": entries}})
        };
        let root = json!({"name": "National Basketball Association", "children": [
            {"name": "East", "children": [
                division("Atlantic", &[("a", 3, 8, 4), ("b", 1, 10, 2)]),
                division("Central", &[("c", 2, 9, 4)])]},
            {"name": "West", "children": [division("Pacific", &[("d", 2, 5, 5), ("e", 1, 11, 1)])]}]});
        let show = |l: &str, root: &Value| -> Vec<String> {
            let l = crate::catalog::league(l).unwrap();
            standings(&l, root)
                .iter()
                .map(|t| {
                    let gb = t.columns.iter().position(|c| c == "GB");
                    let row = |r: &Row| format!("{} {}", r.name, gb.map_or("", |i| &r.values[i]));
                    let rows: Vec<_> = t.rows.iter().map(row).collect();
                    format!("{}/{}: {}", t.view, t.name, rows.join(", "))
                })
                .collect()
        };
        assert_eq!(
            show("basketball/nba", &root),
            [
                "Conference/East: b -, c 1.5, a 2",
                "Conference/West: e -, d 5",
                "Division/Atlantic: b -, a 2",
                "Division/Central: c -",
                "Division/Pacific: e -, d 5",
                "Overall/NBA: e -, b 1, c 2.5, a 3, d 5",
            ]
        );
        assert!(show("baseball/mlb", &root)[0].starts_with("League/East"));
        // Without divisions
        let flat = json!({"children": [division("East", &[("a", 1, 3, 1)]), division("West", &[("b", 1, 4, 0)])]});
        assert_eq!(
            show("basketball/wnba", &flat),
            [
                "Conference/East: a -",
                "Conference/West: b -",
                "Overall/WNBA: b -, a 1"
            ]
        );
        assert!(show("hockey/nhl", &json!({})).is_empty());
    }

    /// (team, seed), each with the same values
    fn division(name: &str, teams: &[(&str, u32)], stats: &[&str]) -> Value {
        let entry = |(id, seed): &(&str, u32)| {
            let mut all = vec![json!({"name": "playoffSeed", "displayValue": seed.to_string()})];
            all.extend(
                stats
                    .iter()
                    .map(|s| json!({"abbreviation": s, "displayValue": "1"})),
            );
            json!({"team": {"id": id, "displayName": id}, "stats": all})
        };
        json!({"name": name, "standings": {"entries": teams.iter().map(entry).collect::<Vec<_>>()}})
    }

    #[test]
    fn each_zone_has_its_own_colour() {
        // The colours of ESPN for Ligue 1 and the Championship
        let zones = [
            ("Champions League", "#81D6AC"),
            ("Champions League qualifying", "#B5E7CE"),
            ("Europa League", "#B2BFD0"),
            ("Conference League qualifying", "#B2BFD0"),
            ("Europa league", "#c6d1e0"),
            ("", ""),
            ("Relegation playoff", "#FEB4B5"),
            ("Relegation", "#FF7F84"),
        ];
        let entries: Vec<_> = zones
            .iter()
            .map(|(zone, color)| json!({"team": {"id": "1", "displayName": "T"}, "note": {"color": color, "description": zone}}))
            .collect();
        let root = json!({"standings": {"entries": entries}});
        let t = standings(&crate::catalog::league("soccer/fra.1").unwrap(), &root).remove(0);
        let colors: Vec<_> = t.rows.iter().map(|r| r.color.as_str()).collect();
        assert_eq!(
            colors,
            [
                "#178A4C", "#2F7DF6", "#9B5DE5", "#12B5C9", "#9B5DE5", "", "#F59E0B", "#D9303E"
            ]
        );
        assert_eq!(
            t.rows[4].zone, "Europa League",
            "one name in the list below the table"
        );

        let mut t = [t];
        let names = ["Promotion", "Promotion playoffs", "Promotion Playoffs"];
        for (r, zone) in t[0].rows.iter_mut().zip(names) {
            r.zone = zone.into();
            r.color = if zone == "Promotion" { FIRST } else { SECOND }.into();
        }
        clear_colors(&mut t);
        let first = t[0].rows[..3]
            .iter()
            .map(|r| (r.zone.as_str(), r.color.as_str()));
        let playoffs = ("Promotion playoffs", "#8EE05F");
        assert_eq!(
            first.collect::<Vec<_>>(),
            [("Promotion", "#178A4C"), playoffs, playoffs]
        );
    }

    #[test]
    fn the_playoff_places_of_the_nhl_come_from_the_divisions() {
        // The third of the Pacific has a place, although 9 teams are better.
        let central = [("a", 1), ("b", 2), ("c", 3), ("d", 5), ("e", 6), ("f", 7)];
        let pacific = [("t", 4), ("u", 8), ("v", 10), ("w", 11)];
        let root = json!({"children": [
            {"name": "Empty"},
            {"name": "West", "children": [division("Central", &central, &["PTS"]), division("Pacific", &pacific, &["PTS"])]}]});
        let all = standings(&crate::catalog::league("hockey/nhl").unwrap(), &root);
        for (view, want) in [
            ("Conference", "a+ b+ c+ t+ d? e? f u+ v+ w"),
            ("Division", "a+ b+ c+ d? e? f t+ u+ v+ w"),
        ] {
            let rows = all.iter().filter(|t| t.view == view).flat_map(|t| &t.rows);
            let mark = |r: &Row| match r.zone.as_str() {
                "Playoffs" => "+",
                "Wild Card" => "?",
                _ => "",
            };
            let shown: Vec<_> = rows.map(|r| format!("{}{}", r.name, mark(r))).collect();
            assert_eq!(shown.join(" "), want, "{view}");
        }
    }

    #[test]
    fn a_missing_value_does_not_move_the_others() {
        let root = json!({"children": [{"name": "East", "children": [
            division("One", &[("a", 1)], &["W", "L", "PCT", "GB", "STRK"]),
            division("Two", &[("b", 2)], &["W"])]}]});
        for t in standings(&crate::catalog::league("basketball/nba").unwrap(), &root) {
            assert_eq!(t.columns, ["W", "L", "PCT", "GB", "STRK"]);
            assert!(t.rows.iter().all(|r| r.values.len() == 5));
            if let Some(b) = t.rows.iter().find(|r| r.id.ends_with('b')) {
                assert_eq!(
                    (&b.values[0], &b.values[2], &b.values[4]),
                    (&"1".into(), &String::new(), &String::new())
                );
            }
        }
    }

    #[test]
    fn the_colours_of_the_places() {
        assert_eq!(color("##B5E7CE"), "#B5E7CE");
        assert_eq!(color("#81D6AC"), "#81D6AC");
        for bad in ["", "red", "#12", "#12345g", "url(x)"] {
            assert_eq!(color(bad), "", "{bad}");
        }
        let root = |n: usize, note: bool| {
            let team = |i: usize| {
                let note = if note {
                    json!({"color": "#FF7F84", "description": "Relegation"})
                } else {
                    json!(null)
                };
                json!({"team": {"id": i.to_string(), "displayName": "T"}, "note": note, "stats": [{"name": "playoffSeed", "displayValue": (n - i).to_string()}]})
            };
            json!({"children": [{"name": "East", "standings": {"entries": (0..n).map(team).collect::<Vec<_>>()}}]})
        };
        let zones = |league: &str, root: Value| {
            let l = crate::catalog::league(league).unwrap();
            let t = standings(&l, &root).remove(0);
            t.rows
                .into_iter()
                .map(|r| r.zone)
                .filter(|z| !z.is_empty())
                .collect::<Vec<_>>()
        };
        assert_eq!(zones("football/nfl", root(16, false)).len(), 7);
        let nba = zones("basketball/nba", root(15, false));
        assert_eq!(
            (nba.len(), nba[5].as_str(), nba[6].as_str()),
            (10, "Playoffs", "Play-In")
        );
        assert!(zones("hockey/nhl", root(8, false)).is_empty(), "too small");
        assert!(zones("basketball/wnba", root(15, false)).is_empty());
        assert_eq!(zones("soccer/eng.1", root(3, true)), ["Relegation"; 3]);
    }

    #[test]
    fn each_kind_of_goal_has_its_sign() {
        let key = |kind: &str, scored: bool, shootout: bool| json!({"type": {"type": kind}, "scoringPlay": scored, "shootout": shootout});
        let root = json!({"keyEvents": [
            key("goal", true, false),
            key("goal---header", true, false),
            key("own-goal", true, false),
            key("penalty---scored", true, false),
            key("penalty---saved", false, false),
            key("penalty---scored", true, true),
            key("penalty---missed", false, true),
            key("red-card", false, false),
        ]});
        let kinds: Vec<String> = details(&root).plays.into_iter().map(|p| p.kind).collect();
        assert_eq!(
            kinds,
            [
                "goal",
                "goal",
                "own_goal",
                "penalty",
                "missed_penalty",
                "red"
            ]
        );
    }

    #[test]
    fn a_cancelled_goal_is_in_the_timeline() {
        let key = |minute: i64, kind: &str| {
            json!({"type": {"type": kind}, "scoringPlay": kind == "goal", "period": {"number": 1},
                "clock": {"value": minute * 60, "displayValue": format!("{minute}'")}, "team": {"id": "239"},
                "participants": [{"athlete": {"displayName": "A"}}]})
        };
        let deleted = |text: &str| {
            json!({"play": {"type": {"type": "deleted-after-review"}, "text": text, "period": {"number": 1},
                "clock": {"value": 1800, "displayValue": "30'"}, "team": {"displayName": "Torino"},
                "participants": [{"athlete": {"displayName": "Giovanni Simeone"}}, {"athlete": {"displayName": "B"}}]}})
        };
        let root = json!({
            "header": {"competitions": [{"competitors": [{"homeAway": "home", "team": {"id": "239", "displayName": "Torino"}}]}]},
            "keyEvents": [key(10, "goal"), key(40, "yellow-card")],
            "commentary": [{"text": "Kick-off"}, deleted("GOAL OVERTURNED BY VAR: ..."), deleted("Card overturned")]});
        let mut d = details(&root);
        let list = |d: &Details| -> Vec<String> {
            d.plays
                .iter()
                .map(|p| format!("{} {} {}", p.clock, p.home, p.text))
                .collect()
        };
        let simeone = "30' true Goal cancelled: Giovanni Simeone";
        assert_eq!(list(&d), ["10' true A", simeone, "40' true A"]);

        // The live scores saw the same one, and one of the other team.
        let seen = |home, clock: &str| Incident {
            clock: clock.into(),
            kind: "cancelled_goal".into(),
            home,
            player: String::new(),
        };
        add_cancelled(&mut d, &[seen(true, "31'"), seen(false, "35'")]);
        assert_eq!(
            list(&d),
            [
                "10' true A",
                simeone,
                "35' false Goal cancelled",
                "40' true A"
            ]
        );
        let mut none = Details::default();
        add_cancelled(&mut none, &[seen(true, "31'")]);
        assert!(none.plays.is_empty());
    }
}

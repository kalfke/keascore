//! The playoffs of a league and the season of one team, from ESPN.

use jiff::{ToSpan, civil::Date};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    details::{Leader, Leaders},
    espn, list, text,
};
use crate::{
    catalog::League,
    clock::{HOUR, MINUTE},
    model::{Event, Side, Status},
};

// ----- Playoffs -----

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Round {
    pub name: String,
    pub series: Vec<Series>,
}

/// One or more games of the same 2 teams.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Series {
    pub home: Side,
    pub away: Side,
    /// Games won by `home` and by `away`
    pub wins: [u32; 2],
    /// `MIL wins series 4-1`
    pub note: String,
    pub games: Vec<Event>,
}

/// The first month of the playoffs, and how many months they take.
fn months(league: &str) -> Option<(i8, i32)> {
    Some(match league {
        "football/nfl" => (1, 2),
        "football/college-football" => (12, 2),
        "basketball/mens-college-basketball" => (3, 2),
        "basketball/nba" | "hockey/nhl" => (4, 3),
        "basketball/wnba" => (9, 2),
        "baseball/mlb" => (9, 3),
        "soccer/usa.1" => (10, 3),
        _ => return None,
    })
}

pub fn has_playoffs(league: &str) -> bool {
    months(league).is_some()
}

/// The addresses of the playoffs that run or start in the next month, and then of the last ones.
pub fn playoff_urls(league: &str, today: Date) -> Vec<Vec<String>> {
    let Some((month, count)) = months(league) else {
        return vec![];
    };
    let soon = today + 31.days();
    let starts = [1, 0, -1, -2].map(|y| jiff::civil::date(today.year() + y, month, 1));
    let urls = |first: Date| {
        if league == "football/college-football" {
            let dates = espn::college_bowls(first.year());
            return vec![espn::scoreboard_url(league, &dates)];
        }
        let month = |i: i32| (first + i.months()).strftime("%Y%m").to_string();
        (0..count)
            .map(|i| match league {
                // This group has only the tournament. With all games, the answer is too long.
                "basketball/mens-college-basketball" => {
                    espn::scoreboard_url(league, &month(i)).replace("groups=50", "groups=100")
                }
                _ => espn::scoreboard_url(league, &month(i)),
            })
            .collect()
    };
    let known = starts.into_iter().filter(|s| *s <= soon);
    known.take(2).map(urls).collect()
}

/// The name of the round, or None for a game that is not in the playoffs.
fn round_name(league: &League, e: &Value) -> Option<String> {
    let slug = text(e, "/season/slug");
    if league.sport == "soccer" {
        let words = slug.replace("---", " · ").replace("-playoffs", "");
        let is_playoff = slug.contains("playoffs") || slug == "mls-cup";
        return is_playoff.then(|| {
            words
                .split([' ', '-'])
                .map(|w| match w {
                    "mls" => "MLS".into(),
                    w => {
                        let mut c = w.chars();
                        c.next()
                            .map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
                    }
                })
                .collect::<Vec<String>>()
                .join(" ")
        });
    }
    if slug == "play-in-season" {
        return Some("Play-In".into());
    }
    if slug != "post-season" {
        return None;
    }
    let note = text(e, "/competitions/0/notes/0/headline");
    let name = note.split(" - Game ").next().unwrap_or_default().trim();
    if name.contains("Pro Bowl") || name.contains("All-Star") {
        return None;
    }
    if league.id == "football/college-football" {
        // The other bowls are single games, not a competition.
        let name = name.strip_prefix("College Football Playoff ")?;
        let name = name
            .split(" at the ")
            .next()?
            .split(" Presented by")
            .next()?;
        return Some(name.trim_end_matches(" Game").into());
    }
    let name = name
        .trim_start_matches("NCAA Men's Basketball Championship - ")
        .trim_end_matches(" Playoffs");
    Some(match name {
        "" => "Playoffs".into(),
        "ALWC" => "AL Wild Card Series".into(),
        "NLWC" => "NL Wild Card Series".into(),
        "ALDS" => "AL Division Series".into(),
        "NLDS" => "NL Division Series".into(),
        "ALCS" => "AL Championship Series".into(),
        "NLCS" => "NL Championship Series".into(),
        n => n.into(),
    })
}

/// The game does not take place, or has a new date in another event.
fn is_off(e: &Event) -> bool {
    matches!(
        e.status,
        Status::Postponed | Status::Cancelled | Status::Removed
    )
}

/// The last round comes first. Rounds with no known team are at the end.
pub fn playoffs(league: &League, roots: &[Value]) -> Vec<Round> {
    let mut rounds: Vec<Round> = Vec::new();
    // A game can be in the answers for 2 months.
    let mut seen = std::collections::HashSet::new();
    for raw in roots.iter().flat_map(|r| list(r, "/events")) {
        let Some(name) = round_name(league, raw) else {
            continue;
        };
        if !seen.insert(text(raw, "/id")) {
            continue;
        }
        let Some(mut e) = espn::event(league, raw).into_iter().next() else {
            continue;
        };
        if is_off(&e) {
            continue;
        }
        e.incidents.clear();
        for s in [&mut e.home, &mut e.away].into_iter().flatten() {
            // A team that is not known yet has a negative number, and no page.
            if s.name == "TBD" || s.id.contains(":-") {
                s.id.clear();
            }
        }
        let (Some(home), Some(away)) = (e.home.clone(), e.away.clone()) else {
            continue;
        };
        let at = rounds.iter().position(|r| r.name == name);
        let round = match at {
            Some(i) => &mut rounds[i],
            None => {
                rounds.push(Round {
                    name,
                    series: vec![],
                });
                rounds.last_mut().expect("it was added")
            }
        };
        let note = [
            text(raw, "/competitions/0/series/summary"),
            // Soccer: `CLB win series 2-0`
            text(raw, "/competitions/0/notes/0/headline"),
        ]
        .into_iter()
        .enumerate()
        .find(|(i, n)| !n.is_empty() && (*i == 0 || league.sport == "soccer"))
        .map_or(String::new(), |n| n.1);
        let numbered = text(raw, "/competitions/0/notes/0/headline").contains(" - Game ");
        let same = |s: &&mut Series| {
            let (a, b) = (&s.home.id, &s.away.id);
            if home.id.is_empty() && away.id.is_empty() {
                // All open teams look the same. A second "Game 1" is that of another series.
                let is_new = s.games.iter().all(|g| g.round != e.round);
                return numbered && a.is_empty() && b.is_empty() && is_new;
            }
            (a, b) == (&home.id, &away.id) || (a, b) == (&away.id, &home.id)
        };
        match round.series.iter_mut().find(same) {
            Some(s) => {
                if !note.is_empty() {
                    s.note = note;
                }
                s.games.push(e);
            }
            None => round.series.push(Series {
                home,
                away,
                note,
                games: vec![e],
                ..Default::default()
            }),
        }
    }
    for r in &mut rounds {
        for s in &mut r.series {
            s.games.sort_by_key(|g| g.start);
            s.count();
        }
        r.series.sort_by_key(|s| s.games[0].start);
    }
    rounds.sort_by_key(|r| {
        let known = r
            .series
            .iter()
            .any(|s| !s.home.id.is_empty() || !s.away.id.is_empty());
        let start = r.series[0].games[0].start;
        (!known, if known { -start } else { start })
    });
    rounds
}

impl Series {
    pub fn count(&mut self) {
        self.wins = [&self.home.id, &self.away.id].map(|id| {
            let won = |g: &&Event| {
                let mut sides = [&g.home, &g.away].into_iter().flatten();
                g.status == Status::Finished
                    && !id.is_empty()
                    && sides.any(|s| s.winner && s.id == *id)
            };
            u32::try_from(self.games.iter().filter(won).count()).unwrap_or(0)
        });
    }

    /// Puts the newest scores on the games. A game that is not in the calendar any more has no page,
    /// so it loses its id. The series can have no games after this.
    pub fn refresh<'a>(&mut self, find: impl Fn(&str) -> Option<&'a Event>) {
        let before = self.wins;
        for g in &mut self.games {
            match find(&g.id) {
                Some(e) => {
                    g.clone_from(e);
                    g.incidents.clear();
                }
                None => g.id.clear(),
            }
        }
        self.games.retain(|g| !is_off(g));
        self.count();
        if self.wins != before {
            self.note.clear(); // it is from before the last result
        }
    }
}

/// How long an answer is good: near a game, the next opponent can become known.
pub fn playoffs_ttl(rounds: &[Round], now: i64) -> i64 {
    let near = |g: &Event| (g.start - now).abs() < 12 * HOUR;
    let mut games = rounds.iter().flat_map(|r| &r.series).flat_map(|s| &s.games);
    if games.any(near) {
        20 * MINUTE
    } else {
        6 * HOUR
    }
}

// ----- One team -----

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TeamStats {
    pub groups: Vec<Group>,
    /// The best players of the team
    pub leaders: Vec<Leaders>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub name: String,
    pub rows: Vec<Fact>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Fact {
    pub name: String,
    pub value: String,
}

fn number(team: &str) -> &str {
    team.rsplit(':').next().unwrap_or_default()
}

const BASE: &str = "https://site.api.espn.com/apis/site/v2/sports";

/// Type 2 is the regular season. Without it, a team in the playoffs has only some games.
pub fn stats_url(league: &str, team: &str) -> String {
    format!(
        "{BASE}/{league}/teams/{}/statistics?seasontype=2",
        number(team)
    )
}

/// Soccer: the players with their goals
pub fn roster_url(league: &str, team: &str) -> String {
    format!("{BASE}/{league}/teams/{}/roster", number(team))
}

/// The name of the group, ESPN's category and value, and our text. ESPN has more than 100 values.
type Wanted = (&'static str, &'static str, &'static str, &'static str);

const FOOTBALL: &[Wanted] = &[
    (
        "Offense",
        "scoring",
        "totalPointsPerGame",
        "Points per game",
    ),
    ("Offense", "passing", "yardsPerGame", "Yards per game"),
    (
        "Offense",
        "passing",
        "netPassingYardsPerGame",
        "Passing yards per game",
    ),
    (
        "Offense",
        "rushing",
        "rushingYardsPerGame",
        "Rushing yards per game",
    ),
    (
        "Offense",
        "passing",
        "passingTouchdowns",
        "Passing touchdowns",
    ),
    (
        "Offense",
        "rushing",
        "rushingTouchdowns",
        "Rushing touchdowns",
    ),
    ("Offense", "passing", "completionPct", "Completion %"),
    (
        "Offense",
        "passing",
        "interceptions",
        "Interceptions thrown",
    ),
    (
        "Offense",
        "miscellaneous",
        "thirdDownConvPct",
        "Third down %",
    ),
    (
        "Offense",
        "miscellaneous",
        "redzoneScoringPct",
        "Red zone scoring %",
    ),
    ("Defense", "defensive", "sacks", "Sacks"),
    (
        "Defense",
        "defensiveInterceptions",
        "interceptions",
        "Interceptions",
    ),
    ("Defense", "defensive", "totalTackles", "Tackles"),
    ("Defense", "miscellaneous", "totalTakeaways", "Takeaways"),
    (
        "Other",
        "miscellaneous",
        "turnOverDifferential",
        "Turnover difference",
    ),
    ("Other", "miscellaneous", "totalPenalties", "Penalties"),
    ("Other", "kicking", "fieldGoalPct", "Field goal %"),
];
const BASKETBALL: &[Wanted] = &[
    ("Offense", "offensive", "avgPoints", "Points per game"),
    ("Offense", "offensive", "avgAssists", "Assists per game"),
    ("Offense", "offensive", "fieldGoalPct", "Field goal %"),
    ("Offense", "offensive", "threePointPct", "3-point %"),
    ("Offense", "offensive", "freeThrowPct", "Free throw %"),
    ("Offense", "offensive", "avgTurnovers", "Turnovers per game"),
    ("Defense", "general", "avgRebounds", "Rebounds per game"),
    ("Defense", "defensive", "avgSteals", "Steals per game"),
    ("Defense", "defensive", "avgBlocks", "Blocks per game"),
    ("Defense", "general", "avgFouls", "Fouls per game"),
];
const BASEBALL: &[Wanted] = &[
    ("Batting", "batting", "avg", "Batting average"),
    ("Batting", "batting", "runs", "Runs"),
    ("Batting", "batting", "hits", "Hits"),
    ("Batting", "batting", "homeRuns", "Home runs"),
    ("Batting", "batting", "OPS", "OPS"),
    ("Batting", "batting", "stolenBases", "Stolen bases"),
    ("Pitching", "pitching", "ERA", "Earned run average"),
    ("Pitching", "pitching", "WHIP", "WHIP"),
    ("Pitching", "pitching", "strikeouts", "Strikeouts"),
    ("Pitching", "pitching", "saves", "Saves"),
    ("Fielding", "fielding", "errors", "Errors"),
    ("Fielding", "fielding", "fieldingPct", "Fielding %"),
];
const HOCKEY: &[Wanted] = &[
    ("Offense", "offensive", "goals", "Goals"),
    ("Offense", "offensive", "shotsTotal", "Shots"),
    ("Offense", "offensive", "shootingPct", "Shooting %"),
    ("Offense", "offensive", "powerPlayGoals", "Power play goals"),
    ("Offense", "offensive", "faceoffPercent", "Faceoffs won %"),
    ("Defense", "defensive", "goalsAgainst", "Goals against"),
    (
        "Defense",
        "defensive",
        "avgGoalsAgainst",
        "Goals against average",
    ),
    ("Defense", "defensive", "savePct", "Save %"),
    (
        "Defense",
        "offensive",
        "shortHandedGoals",
        "Short-handed goals",
    ),
    ("Defense", "penalties", "penaltyMinutes", "Penalty minutes"),
];

fn add(groups: &mut Vec<Group>, group: &str, name: &str, value: String) {
    if value.is_empty() {
        return;
    }
    let row = Fact {
        name: name.into(),
        value,
    };
    match groups.iter_mut().find(|g| g.name == group) {
        Some(g) => g.rows.push(row),
        None => groups.push(Group {
            name: group.into(),
            rows: vec![row],
        }),
    }
}

pub fn team_stats(league: &League, root: &Value) -> TeamStats {
    let wanted = match league.sport {
        "football" => FOOTBALL,
        "basketball" => BASKETBALL,
        "baseball" => BASEBALL,
        "hockey" => HOCKEY,
        _ => return TeamStats::default(),
    };
    let categories = list(root, "/results/stats/categories");
    let mut groups = Vec::new();
    for (group, category, stat, name) in wanted {
        let found = categories
            .iter()
            .find(|c| c["name"] == *category)
            .and_then(|c| list(c, "/stats").iter().find(|s| s["name"] == *stat));
        if let Some(s) = found {
            add(&mut groups, group, name, text(s, "/displayValue"));
        }
    }
    TeamStats {
        groups,
        leaders: vec![],
    }
}

/// ESPN has no statistics for a soccer team. The table and the players have the important ones.
pub fn soccer_stats(team: &str, table: Option<&Value>, roster: Option<&Value>) -> TeamStats {
    let mut out = TeamStats::default();
    let direct = table.into_iter();
    let children = table.into_iter().flat_map(|t| list(t, "/children"));
    let entry = direct
        .chain(children)
        .flat_map(|t| list(t, "/standings/entries"))
        .find(|e| text(e, "/team/id") == number(team));
    if let Some(e) = entry {
        for (key, name) in [
            ("rank", "Place"),
            ("points", "Points"),
            ("gamesPlayed", "Games"),
            ("wins", "Won"),
            ("ties", "Drawn"),
            ("losses", "Lost"),
            ("pointsFor", "Goals"),
            ("pointsAgainst", "Goals against"),
            ("pointDifferential", "Goal difference"),
        ] {
            if let Some(s) = list(e, "/stats").iter().find(|s| s["name"] == key) {
                add(&mut out.groups, "Season", name, text(s, "/displayValue"));
            }
        }
    }
    let players = roster.map_or(&[][..], |r| list(r, "/athletes"));
    for (key, name) in [
        ("totalGoals", "Goals"),
        ("goalAssists", "Assists"),
        ("totalShots", "Shots"),
        ("yellowCards", "Yellow cards"),
        ("redCards", "Red cards"),
    ] {
        let value = |p: &Value| -> i64 {
            list(p, "/statistics/splits/categories")
                .iter()
                .flat_map(|c| list(c, "/stats"))
                .find(|s| s["name"] == key)
                .and_then(|s| text(s, "/displayValue").parse().ok())
                .unwrap_or(0)
        };
        let mut best: Vec<(i64, &Value)> = players
            .iter()
            .map(|p| (value(p), p))
            .filter(|p| p.0 > 0)
            .collect();
        best.sort_by_key(|p| -p.0);
        if best.is_empty() {
            continue;
        }
        out.leaders.push(Leaders {
            name: name.into(),
            rows: best
                .into_iter()
                .take(5)
                .map(|(n, p)| Leader {
                    id: String::new(),
                    name: text(p, "/displayName"),
                    team: text(p, "/position/displayName"),
                    logo: String::new(),
                    value: n.to_string(),
                })
                .collect(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::catalog;

    fn l(id: &str) -> League {
        catalog::league(id).unwrap()
    }

    /// `home` and `away`: the number of the team and its score. The higher one wins.
    fn game(
        id: u32,
        day: u32,
        home: (i32, u32),
        away: (i32, u32),
        state: &str,
        note: &str,
    ) -> Value {
        let side = |which: &str, (team, score): (i32, u32), other: u32| {
            let name = if team < 0 {
                "TBD".into()
            } else {
                format!("Team {team}")
            };
            json!({"homeAway": which, "winner": state == "FINAL" && score > other, "score": score.to_string(),
                "team": {"id": team.to_string(), "displayName": name}})
        };
        let date = format!("2026-10-{day:02}T20:00Z");
        let kind = if state == "FINAL" { "post" } else { "pre" };
        json!({"id": id.to_string(), "date": date, "name": "x", "season": {"slug": "post-season"}, "competitions": [{"date": date,
            "competitors": [side("home", home, away.1), side("away", away, home.1)], "notes": [{"headline": note}],
            "status": {"type": {"name": format!("STATUS_{state}"), "state": kind, "completed": state == "FINAL"}}}]})
    }

    fn mlb(events: &[Value]) -> Vec<Round> {
        playoffs(&l("baseball/mlb"), &[json!({"events": events})])
    }

    #[test]
    fn games_of_the_same_teams_are_one_series() {
        let mut last = game(3, 5, (1, 2), (2, 1), "FINAL", "ALDS - Game 3");
        last["competitions"][0]["series"] = json!({"summary": "ONE leads series 2-1"});
        let rounds = mlb(&[
            last,
            game(1, 1, (1, 5), (2, 1), "FINAL", "ALDS - Game 1"),
            game(2, 3, (2, 4), (1, 0), "FINAL", "ALDS - Game 2"),
            game(2, 3, (2, 4), (1, 0), "FINAL", "ALDS - Game 2"),
            game(4, 1, (3, 4), (4, 0), "FINAL", "ALDS - Game 1"),
            game(5, 2, (3, 4), (4, 0), "POSTPONED", "ALDS - Game 2"),
            game(6, 9, (-1, 0), (-2, 0), "SCHEDULED", "World Series - Game 1"),
            game(
                7,
                10,
                (-1, 0),
                (-2, 0),
                "SCHEDULED",
                "World Series - Game 2",
            ),
            game(8, 7, (1, 0), (-2, 0), "SCHEDULED", "ALCS - Game 1"),
        ]);
        let names: Vec<_> = rounds.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "AL Championship Series",
                "AL Division Series",
                "World Series"
            ]
        );
        let s = &rounds[1].series[0];
        assert_eq!((s.games.len(), s.wins), (3, [2, 1]));
        assert_eq!(s.note, "ONE leads series 2-1");
        assert!(s.games.is_sorted_by_key(|g| g.start));
        assert_eq!(rounds[1].series.len(), 2);
        assert_eq!(rounds[1].series[1].games.len(), 1, "the postponed one");
        // Both teams are open: one series, with no page for a team
        assert_eq!(
            (rounds[2].series.len(), rounds[2].series[0].games.len()),
            (1, 2)
        );
        assert_eq!(rounds[2].series[0].home.id, "");
        assert_eq!(rounds[2].series[0].wins, [0, 0]);

        // 2 series with open teams
        let open = |id, day, n| {
            game(
                id,
                day,
                (-1, 0),
                (-2, 0),
                "SCHEDULED",
                &format!("ALDS - Game {n}"),
            )
        };
        let rounds = mlb(&[open(1, 1, 1), open(2, 1, 1), open(3, 2, 2), open(4, 3, 2)]);
        let sizes: Vec<_> = rounds[0].series.iter().map(|s| s.games.len()).collect();
        assert_eq!(sizes, [2, 2]);
    }

    #[test]
    fn a_new_result_changes_the_series() {
        let mut open = game(2, 3, (2, 0), (1, 0), "SCHEDULED", "ALDS - Game 2");
        open["competitions"][0]["series"] = json!({"summary": "ONE leads series 1-0"});
        let rounds = mlb(&[game(1, 1, (1, 5), (2, 1), "FINAL", "ALDS - Game 1"), open]);
        let mut s = rounds[0].series[0].clone();
        let mut now = s.games[1].clone();
        s.refresh(|id| (id == now.id).then_some(&now));
        assert_eq!((s.wins, s.note.as_str()), ([1, 0], "ONE leads series 1-0"));
        assert_eq!(s.games[0].id, "", "it is not in the calendar any more");
        now.status = Status::Finished;
        now.home.as_mut().unwrap().winner = true;
        let mut s = rounds[0].series[0].clone();
        s.refresh(|id| (id == now.id).then_some(&now));
        assert_eq!((s.wins, s.note.as_str()), ([1, 1], ""));
        // The source took the game away.
        now.status = Status::Removed;
        let mut s = rounds[0].series[0].clone();
        s.refresh(|id| (id == now.id).then_some(&now));
        assert_eq!((s.games.len(), s.wins), (1, [1, 0]));
    }

    #[test]
    fn the_names_of_the_rounds() {
        let name = |league: &str, slug: &str, note: &str| {
            let e = json!({"season": {"slug": slug}, "competitions": [{"notes": [{"headline": note}]}]});
            round_name(&l(league), &e).unwrap_or_default()
        };
        let post = "post-season";
        for (league, slug, note, want) in [
            (
                "football/nfl",
                post,
                "NFC Wild Card Playoffs",
                "NFC Wild Card",
            ),
            ("football/nfl", post, "Super Bowl LXI", "Super Bowl LXI"),
            ("football/nfl", post, "Pro Bowl Games", ""),
            ("football/nfl", "regular-season", "Flex Game", ""),
            (
                "basketball/nba",
                post,
                "East 1st Round - Game 6",
                "East 1st Round",
            ),
            (
                "basketball/nba",
                "play-in-season",
                "NBA Play-In - East - 8th Seed Game",
                "Play-In",
            ),
            (
                "baseball/mlb",
                post,
                "ALCS - Game 4 Rain - Makeup on Oct 18",
                "AL Championship Series",
            ),
            ("baseball/mlb", post, "ALWC - Game 1", "AL Wild Card Series"),
            ("baseball/mlb", post, "NLWC - Game 1", "NL Wild Card Series"),
            ("baseball/mlb", post, "NLDS - Game 1", "NL Division Series"),
            (
                "baseball/mlb",
                post,
                "NLCS - Game 1",
                "NL Championship Series",
            ),
            ("hockey/nhl", post, "", "Playoffs"),
            ("football/college-football", post, "Pop-Tarts Bowl", ""),
            (
                "football/college-football",
                post,
                "College Football Playoff First Round Game",
                "First Round",
            ),
            (
                "football/college-football",
                post,
                "College Football Playoff Quarterfinal at the Vrbo Fiesta Bowl",
                "Quarterfinal",
            ),
            (
                "football/college-football",
                post,
                "College Football Playoff National Championship Presented by AT&T",
                "National Championship",
            ),
            (
                "basketball/mens-college-basketball",
                post,
                "NCAA Men's Basketball Championship - Final Four",
                "Final Four",
            ),
            (
                "soccer/usa.1",
                "eastern-conference-playoffs---round-one",
                "x",
                "Eastern Conference · Round One",
            ),
            ("soccer/usa.1", "mls-cup", "", "MLS Cup"),
            ("soccer/usa.1", "regular-season", "", ""),
        ] {
            assert_eq!(name(league, slug, note), want, "{league} {note}");
        }
    }

    #[test]
    fn the_playoffs_that_come_next_and_the_last_ones() {
        let first = |league: &str, y, m, d| {
            let all = playoff_urls(league, jiff::civil::date(y, m, d));
            assert_eq!(all.len(), 2);
            let month = all[0][0].split("dates=").nth(1).unwrap();
            month[..6].to_owned()
        };
        assert_eq!(first("football/nfl", 2026, 12, 26), "202701");
        assert_eq!(first("football/nfl", 2026, 11, 1), "202601");
        assert_eq!(first("football/nfl", 2027, 2, 10), "202701");
        assert_eq!(first("basketball/nba", 2026, 12, 26), "202604");
        assert_eq!(first("basketball/nba", 2027, 3, 5), "202704");
        let college =
            |y, m, d| playoff_urls("football/college-football", jiff::civil::date(y, m, d));
        assert!(college(2027, 1, 10)[0][0].contains("dates=2026&seasontype=3&"));
        assert!(college(2026, 10, 10)[0][0].contains("dates=2025&seasontype=3&"));
        let college = playoff_urls(
            "basketball/mens-college-basketball",
            jiff::civil::date(2026, 12, 1),
        );
        assert!(college[0][0].contains("groups=100"));
        assert!(playoff_urls("soccer/eng.1", jiff::civil::date(2026, 12, 1)).is_empty());
        // Each league of the list is in the catalog.
        let n = catalog::leagues().filter(|l| has_playoffs(l.id)).count();
        assert_eq!(n, 8);
    }

    #[test]
    fn an_answer_is_short_near_a_game() {
        let rounds = mlb(&[game(1, 1, (1, 5), (2, 1), "FINAL", "ALDS - Game 1")]);
        let t = rounds[0].series[0].games[0].start;
        assert_eq!(playoffs_ttl(&rounds, t + HOUR), 20 * MINUTE);
        assert_eq!(playoffs_ttl(&rounds, t + 13 * HOUR), 6 * HOUR);
        assert_eq!(playoffs_ttl(&[], t), 6 * HOUR);
    }

    #[test]
    fn each_sport_has_its_own_statistics() {
        for (league, category, stat, group, name) in [
            ("football/nfl", "defensive", "sacks", "Defense", "Sacks"),
            (
                "baseball/mlb",
                "pitching",
                "ERA",
                "Pitching",
                "Earned run average",
            ),
            ("hockey/nhl", "defensive", "savePct", "Defense", "Save %"),
        ] {
            let root = json!({"results": {"stats": {"categories": [
                {"name": category, "stats": [{"name": stat, "displayValue": "7"}]}]}}});
            let s = team_stats(&l(league), &root);
            assert_eq!(s.groups.len(), 1, "{league}");
            assert_eq!(
                (s.groups[0].name.as_str(), s.groups[0].rows[0].name.as_str()),
                (group, name)
            );
        }
        assert!(team_stats(&l("golf/pga"), &json!({})).groups.is_empty());
    }

    #[test]
    fn events_without_two_sides_are_left_out() {
        let mut one = game(1, 1, (1, 5), (2, 1), "FINAL", "ALDS - Game 1");
        one["competitions"][0]["competitors"]
            .as_array_mut()
            .unwrap()
            .pop();
        let mut none = game(2, 1, (1, 5), (2, 1), "FINAL", "ALDS - Game 1");
        none["competitions"] = json!([]);
        assert!(mlb(&[one, none]).is_empty());
    }

    #[test]
    fn the_season_of_a_team() {
        let root = json!({"results": {"stats": {"categories": [
            {"name": "offensive", "stats": [{"name": "avgPoints", "displayValue": "116.7"}, {"name": "other", "displayValue": "1"}]},
            {"name": "defensive", "stats": [{"name": "avgBlocks", "displayValue": "5.8"}, {"name": "avgSteals", "displayValue": ""}]}]}}});
        let s = team_stats(&l("basketball/nba"), &root);
        let all: Vec<_> = s
            .groups
            .iter()
            .map(|g| (g.name.as_str(), g.rows.len(), g.rows[0].value.as_str()))
            .collect();
        assert_eq!(all, [("Offense", 1, "116.7"), ("Defense", 1, "5.8")]);
        assert!(
            team_stats(&l("basketball/nba"), &json!({}))
                .groups
                .is_empty()
        );
        assert!(
            stats_url("basketball/nba", "basketball/nba:13").contains("/basketball/nba/teams/13/")
        );

        let player = |name: &str, goals: &str| {
            json!({"displayName": name, "position": {"displayName": "Forward"},
            "statistics": {"splits": {"categories": [{"stats": [{"name": "totalGoals", "displayValue": goals}]}]}}})
        };
        let roster = json!({"athletes": [player("A", "2"), player("B", "9"), player("C", "0"), {"displayName": "D"}]});
        let table = json!({"children": [{"standings": {"entries": [
            {"team": {"id": "9"}, "stats": [{"name": "points", "displayValue": "1"}]},
            {"team": {"id": "363"}, "stats": [{"name": "points", "displayValue": "23"}]}]}}]});
        let s = soccer_stats("soccer:363", Some(&table), Some(&roster));
        assert_eq!(
            s.groups[0].rows,
            [Fact {
                name: "Points".into(),
                value: "23".into()
            }]
        );
        let goals: Vec<_> = s.leaders[0]
            .rows
            .iter()
            .map(|r| (r.name.as_str(), r.value.as_str()))
            .collect();
        assert_eq!((s.leaders.len(), goals), (1, vec![("B", "9"), ("A", "2")]));
        let none = soccer_stats("soccer:363", None, None);
        assert!(none.groups.is_empty() && none.leaders.is_empty());
    }
}

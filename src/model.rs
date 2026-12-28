use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Scheduled,
    Live,
    Finished,
    Postponed,
    Cancelled,
    /// The source does not list the event any more.
    Removed,
}

/// One match, one race session, one golf tournament or one fight card.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Event {
    /// `<source>:<id in the source>`
    pub id: String,
    pub league: String,
    pub sport: String,
    pub name: String,
    /// Unix time in ms.
    pub start: i64,
    /// Tournaments: the start of the last day.
    pub end: Option<i64>,
    /// Tournaments: the last day (YYYY-MM-DD).
    pub last_day: Option<String>,
    /// The day (YYYY-MM-DD), if the time of day is not known yet. Then `start` is not exact.
    pub tbd: Option<String>,
    /// Golf: the first tee time of the current or next round.
    pub session_start: Option<i64>,
    pub status: Status,
    /// What the list shows below the time: `45'`, `HT`, `FT`, `Q3 4:12`.
    pub clock: String,
    /// The half, quarter, inning, set or round.
    pub period: i64,
    /// Live, but between two periods or rounds.
    pub paused: bool,
    pub home: Option<Side>,
    pub away: Option<Side>,
    /// `match`, `race`, `sprint`, `qualifying`, `practice`, `tournament`, `card`
    pub kind: String,
    /// The race weekend or the tennis tournament.
    pub group: String,
    pub round: String,
    pub venue: String,
    pub tv: String,
    /// The leaderboard or the result, best first.
    pub field: Vec<Entry>,
    /// The last sole leader that was announced.
    pub leader: String,
    pub incidents: Vec<Incident>,
    /// The source reports the state. If false, the state comes from the clock.
    pub has_live: bool,
    /// An id that a source needs for its live data.
    pub live_key: String,
    /// The backup that gave the score, while the first source did not answer. See `sources/backup.rs`.
    pub source: String,
    /// When the event last changed; see `Store`.
    pub seq: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Side {
    pub id: String,
    pub name: String,
    pub short: String,
    pub logo: String,
    pub score: String,
    /// The score of each period or set.
    pub periods: Vec<String>,
    pub winner: bool,
    pub record: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Entry {
    pub id: String,
    pub pos: String,
    pub name: String,
    pub flag: String,
    pub score: String,
    /// Golf: holes played or tee time. Races: gap.
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Incident {
    pub clock: String,
    /// `goal`, `cancelled_goal`, `own_goal`, `penalty`, `missed_penalty`, `yellow`, `red`
    pub kind: String,
    pub home: bool,
    pub player: String,
}

/// Something that happened, for a notification.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Moment {
    #[serde(default)]
    pub seq: i64,
    pub event: String,
    /// `start`, `score`, `period`, `red_card`, `leader`, `end`, `change`: the names of the settings.
    pub kind: String,
    pub title: String,
    pub text: String,
    pub at: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Team {
    pub id: String,
    pub name: String,
    pub short: String,
    pub logo: String,
    pub sport: String,
    /// The league where the team was first found.
    pub league: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Follow {
    /// `team` (also a player), `league`, or `event`: only the bell of one event, in place of the
    /// bells of its teams and league
    pub kind: String,
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub logo: String,
    #[serde(default)]
    pub sport: String,
    /// False: in the list, but without notifications.
    #[serde(default = "yes")]
    pub notify: bool,
}

fn yes() -> bool {
    true
}

/// The switches for each type of notification.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Before the start.
    pub reminder: bool,
    pub reminder_minutes: u32,
    pub start: bool,
    pub score: bool,
    pub period: bool,
    pub red_card: bool,
    pub leader: bool,
    pub end: bool,
    pub change: bool,
    /// Race sessions that are not races.
    pub practice: bool,
    pub qualifying: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            reminder: true,
            reminder_minutes: 30,
            start: true,
            score: true,
            period: true,
            red_card: true,
            leader: true,
            end: true,
            change: true,
            practice: false,
            qualifying: true,
        }
    }
}

impl Event {
    pub fn has_team(&self, id: &str) -> bool {
        let sides = [&self.home, &self.away].into_iter().flatten();
        // Teams that are not known yet have no id.
        !id.is_empty()
            && (sides.into_iter().any(|s| s.id == id) || self.field.iter().any(|e| e.id == id))
    }

    pub fn followed(&self, follows: &[Follow]) -> bool {
        follows.iter().any(|f| match f.kind.as_str() {
            "league" => f.id == self.league,
            "team" => self.has_team(&f.id),
            _ => false,
        })
    }

    pub fn is_golf(&self) -> bool {
        self.sport == "golf"
    }

    /// How long an event of this type takes, at most. For sources without a live state, and
    /// for the time that a phone waits for news.
    pub fn usual_length_ms(&self) -> i64 {
        let minutes = match (self.sport.as_str(), self.kind.as_str()) {
            ("motorsport", "practice" | "qualifying") => 75,
            ("motorsport", "sprint") => 60,
            ("motorsport", _) => endurance_hours(&self.name).unwrap_or(3) * 60,
            ("soccer", _) => 120,
            ("mma", _) => 360,
            _ => 210,
        };
        minutes * 60_000
    }

    /// The event without the bottom of its leaderboard.
    pub fn lite(&self, follows: &[Follow]) -> Event {
        let mut e = self.clone();
        let mut n = 0;
        e.field.retain(|x| {
            n += 1;
            n <= 10 || follows.iter().any(|f| f.id == x.id)
        });
        e
    }
}

/// `24 Hours of Le Mans` -> 24
fn endurance_hours(name: &str) -> Option<i64> {
    let words: Vec<&str> = name.split_whitespace().collect();
    if let Some(n) = words
        .windows(2)
        .find(|w| w[1].to_lowercase().starts_with("hour"))
        .and_then(|w| match w[0].to_lowercase().as_str() {
            "six" => Some(6),
            "twelve" => Some(12),
            n => n.parse().ok(),
        })
        .filter(|n| (1..=24).contains(n))
    {
        return Some(n);
    }
    let lower = name.to_lowercase();
    if lower.contains("rolex 24") {
        Some(24)
    } else if lower.contains("petit le mans") || lower.contains("1812") {
        Some(10)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endurance_races_are_long() {
        assert_eq!(endurance_hours("24 Hours of Le Mans"), Some(24));
        assert_eq!(endurance_hours("Mobil 1 Twelve Hours of Sebring"), Some(12));
        assert_eq!(endurance_hours("Rolex 24 At DAYTONA"), Some(24));
        assert_eq!(endurance_hours("Monaco Grand Prix"), None);
    }

    #[test]
    fn the_usual_length_of_each_type() {
        let hours = |sport: &str, kind: &str, name: &str| {
            let (sport, kind, name) = (sport.into(), kind.into(), name.into());
            let e = Event {
                sport,
                kind,
                name,
                ..Default::default()
            };
            e.usual_length_ms() as f64 / 3_600_000.0
        };
        assert_eq!(hours("motorsport", "practice", ""), 1.25);
        assert_eq!(hours("motorsport", "sprint", ""), 1.0);
        assert_eq!(hours("motorsport", "race", "Six Hours of Spa"), 6.0);
        assert_eq!(hours("motorsport", "race", "Petit Le Mans"), 10.0);
        assert_eq!(hours("motorsport", "race", "Race"), 3.0);
        assert_eq!(hours("soccer", "match", ""), 2.0);
        assert_eq!(hours("mma", "card", ""), 6.0);
        assert_eq!(hours("hockey", "match", ""), 3.5);
    }

    #[test]
    fn a_long_leaderboard_keeps_its_top_and_the_favorites() {
        let entry = |n: usize| Entry {
            id: format!("golf:{n}"),
            ..Default::default()
        };
        let e = Event {
            field: (1..=30).map(entry).collect(),
            ..Default::default()
        };
        let follow = serde_json::from_str(r#"{"kind": "team", "id": "golf:25"}"#).unwrap();
        let ids: Vec<_> = e.lite(&[follow]).field.into_iter().map(|x| x.id).collect();
        assert_eq!(
            (ids.len(), ids[9].as_str(), ids[10].as_str()),
            (11, "golf:10", "golf:25")
        );
    }

    #[test]
    fn an_empty_id_is_no_team() {
        let e = Event {
            home: Some(Side::default()),
            ..Default::default()
        };
        assert!(!e.has_team(""));
    }
}

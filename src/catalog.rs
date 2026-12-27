//! The leagues that KeaScore knows, and where their data comes from.

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// site.api.espn.com; the league id is the path (`soccer/eng.1`).
    Espn,
    /// api.motogp.pulselive.com; the category (`MGP`).
    MotoGp(&'static str),
    /// github.com/sportstimes/f1, open calendar files; the folder.
    Calendar(&'static str),
    /// thesportsdb.com; the league number is in `sportsdb`.
    SportsDb,
}

#[derive(Clone, Copy, Debug)]
pub struct League {
    pub id: &'static str,
    pub sport: &'static str,
    pub name: &'static str,
    pub country: &'static str,
    pub source: Source,
    /// The number in TheSportsDB. For ESPN leagues, it is the second source.
    pub sportsdb: u32,
    /// The folder of the open calendar, as a second source.
    pub calendar: &'static str,
    /// The order in the list; the small ones come first.
    pub rank: u16,
}

pub const SPORTS: &[(&str, &str)] = &[
    ("soccer", "Soccer"),
    ("golf", "Golf"),
    ("motorsport", "Motorsport"),
    ("football", "Football"),
    ("basketball", "Basketball"),
    ("baseball", "Baseball"),
    ("hockey", "Hockey"),
    ("tennis", "Tennis"),
    ("mma", "MMA"),
    ("rugby", "Rugby"),
    ("aussie", "Aussie rules"),
];

const fn espn(
    id: &'static str,
    sport: &'static str,
    name: &'static str,
    country: &'static str,
    sportsdb: u32,
) -> League {
    League {
        id,
        sport,
        name,
        country,
        source: Source::Espn,
        sportsdb,
        calendar: "",
        rank: 0,
    }
}
const fn race(
    id: &'static str,
    name: &'static str,
    source: Source,
    sportsdb: u32,
    calendar: &'static str,
) -> League {
    League {
        id,
        sport: "motorsport",
        name,
        country: "",
        source,
        sportsdb,
        calendar,
        rank: 0,
    }
}

const LIST: &[League] = &[
    // Soccer
    espn(
        "soccer/uefa.champions",
        "soccer",
        "Champions League",
        "Europe",
        4480,
    ),
    espn(
        "soccer/uefa.europa",
        "soccer",
        "Europa League",
        "Europe",
        4481,
    ),
    espn(
        "soccer/uefa.europa.conf",
        "soccer",
        "Conference League",
        "Europe",
        5071,
    ),
    espn("soccer/eng.1", "soccer", "Premier League", "England", 4328),
    espn("soccer/esp.1", "soccer", "LaLiga", "Spain", 4335),
    espn("soccer/ger.1", "soccer", "Bundesliga", "Germany", 4331),
    espn("soccer/ita.1", "soccer", "Serie A", "Italy", 4332),
    espn("soccer/fra.1", "soccer", "Ligue 1", "France", 4334),
    espn("soccer/usa.1", "soccer", "MLS", "USA", 4346),
    espn(
        "soccer/sco.1",
        "soccer",
        "Scottish Premiership",
        "Scotland",
        4330,
    ),
    espn("soccer/eng.2", "soccer", "Championship", "England", 4329),
    espn("soccer/eng.3", "soccer", "League One", "England", 4396),
    espn("soccer/eng.4", "soccer", "League Two", "England", 4397),
    espn("soccer/eng.fa", "soccer", "FA Cup", "England", 0),
    espn("soccer/eng.league_cup", "soccer", "EFL Cup", "England", 0),
    espn("soccer/eng.trophy", "soccer", "EFL Trophy", "England", 0),
    espn(
        "soccer/esp.copa_del_rey",
        "soccer",
        "Copa del Rey",
        "Spain",
        0,
    ),
    espn(
        "soccer/esp.super_cup",
        "soccer",
        "Supercopa de España",
        "Spain",
        0,
    ),
    espn("soccer/ger.dfb_pokal", "soccer", "DFB-Pokal", "Germany", 0),
    espn(
        "soccer/ita.coppa_italia",
        "soccer",
        "Coppa Italia",
        "Italy",
        0,
    ),
    espn(
        "soccer/sco.tennents",
        "soccer",
        "Scottish Cup",
        "Scotland",
        0,
    ),
    espn(
        "soccer/sco.cis",
        "soccer",
        "Scottish League Cup",
        "Scotland",
        0,
    ),
    espn("soccer/mex.1", "soccer", "Liga MX", "Mexico", 4350),
    espn("soccer/usa.open", "soccer", "U.S. Open Cup", "USA", 0),
    espn(
        "soccer/concacaf.leagues.cup",
        "soccer",
        "Leagues Cup",
        "North America",
        0,
    ),
    espn(
        "soccer/concacaf.champions",
        "soccer",
        "Concacaf Champions Cup",
        "North America",
        0,
    ),
    espn("soccer/usa.nwsl", "soccer", "NWSL", "USA", 4521),
    League {
        id: "sdb/4626",
        sport: "soccer",
        name: "Parva Liga",
        country: "Bulgaria",
        source: Source::SportsDb,
        sportsdb: 4626,
        calendar: "",
        rank: 0,
    },
    League {
        id: "sdb/5077",
        sport: "soccer",
        name: "USL League Two",
        country: "USA",
        source: Source::SportsDb,
        sportsdb: 5077,
        calendar: "",
        rank: 0,
    },
    espn("soccer/fifa.world", "soccer", "World Cup", "World", 4429),
    espn("soccer/uefa.euro", "soccer", "Euro", "Europe", 4502),
    espn(
        "soccer/uefa.nations",
        "soccer",
        "UEFA Nations League",
        "Europe",
        4490,
    ),
    espn(
        "soccer/uefa.euroq",
        "soccer",
        "Euro Qualifying",
        "Europe",
        0,
    ),
    espn(
        "soccer/concacaf.nations.league",
        "soccer",
        "Concacaf Nations League",
        "North America",
        0,
    ),
    espn(
        "soccer/concacaf.gold",
        "soccer",
        "Gold Cup",
        "North America",
        0,
    ),
    espn(
        "soccer/fifa.friendly",
        "soccer",
        "International Friendlies",
        "World",
        0,
    ),
    // Golf
    espn("golf/pga", "golf", "PGA Tour", "USA", 4425),
    espn("golf/eur", "golf", "DP World Tour", "Europe", 4426),
    espn("golf/liv", "golf", "LIV Golf", "World", 0),
    espn("golf/lpga", "golf", "LPGA Tour", "USA", 0),
    espn(
        "golf/champions-tour",
        "golf",
        "PGA Tour Champions",
        "USA",
        0,
    ),
    espn("golf/ntw", "golf", "Korn Ferry Tour", "USA", 0),
    // Motorsport
    race("racing/f1", "Formula 1", Source::Espn, 4370, "f1"),
    race("racing/irl", "IndyCar", Source::Espn, 4373, "indycar"),
    race(
        "racing/nascar-premier",
        "NASCAR Cup Series",
        Source::Espn,
        4393,
        "",
    ),
    race(
        "racing/nascar-secondary",
        "NASCAR O'Reilly Series",
        Source::Espn,
        0,
        "",
    ),
    race(
        "racing/nascar-truck",
        "NASCAR Truck Series",
        Source::Espn,
        0,
        "",
    ),
    race(
        "motogp/mgp",
        "MotoGP",
        Source::MotoGp("MGP"),
        4407,
        "motogp",
    ),
    race("motogp/mt2", "Moto2", Source::MotoGp("MT2"), 0, ""),
    race("motogp/mt3", "Moto3", Source::MotoGp("MT3"), 0, ""),
    race(
        "sdb/4413",
        "World Endurance Championship",
        Source::SportsDb,
        4413,
        "",
    ),
    race("sdb/4488", "IMSA SportsCar", Source::SportsDb, 4488, ""),
    race(
        "sdb/4409",
        "World Rally Championship",
        Source::SportsDb,
        4409,
        "",
    ),
    race("sdb/4371", "Formula E", Source::SportsDb, 4371, "fe"),
    race("cal/f2", "Formula 2", Source::Calendar("f2"), 0, ""),
    race("cal/f3", "Formula 3", Source::Calendar("f3"), 0, ""),
    race(
        "cal/f1-academy",
        "F1 Academy",
        Source::Calendar("f1-academy"),
        0,
        "",
    ),
    race("sdb/4454", "WorldSBK", Source::SportsDb, 4454, ""),
    race("sdb/4438", "DTM", Source::SportsDb, 4438, ""),
    race("sdb/4447", "Dakar Rally", Source::SportsDb, 4447, ""),
    race(
        "sdb/4489",
        "Supercars Championship",
        Source::SportsDb,
        4489,
        "",
    ),
    race("sdb/4372", "BTCC", Source::SportsDb, 4372, ""),
    race("sdb/4730", "World Rallycross", Source::SportsDb, 4730, ""),
    // American sports
    espn("football/nfl", "football", "NFL", "USA", 4391),
    espn(
        "football/college-football",
        "football",
        "College Football",
        "USA",
        4479,
    ),
    espn("basketball/nba", "basketball", "NBA", "USA", 4387),
    espn(
        "basketball/mens-college-basketball",
        "basketball",
        "Men's College Basketball",
        "USA",
        4607,
    ),
    espn("basketball/wnba", "basketball", "WNBA", "USA", 4516),
    espn("baseball/mlb", "baseball", "MLB", "USA", 4424),
    espn("hockey/nhl", "hockey", "NHL", "USA", 4380),
    // Other
    espn("tennis/atp", "tennis", "ATP Tour", "World", 0),
    espn("tennis/wta", "tennis", "WTA Tour", "World", 0),
    espn("mma/ufc", "mma", "UFC", "World", 0),
    espn("rugby/180659", "rugby", "Six Nations", "Europe", 0),
    espn(
        "australian-football/afl",
        "aussie",
        "AFL",
        "Australia",
        4456,
    ),
];

pub fn leagues() -> impl Iterator<Item = League> {
    LIST.iter().enumerate().map(|(i, l)| League {
        rank: i as u16,
        ..*l
    })
}

pub fn league(id: &str) -> Option<League> {
    leagues().find(|l| l.id == id)
}

/// Clubs with another id in TheSportsDB than in ESPN: a follow works in all their competitions.
pub fn sportsdb_team(id: &str) -> String {
    match id {
        "134088" => "soccer:10834".into(), // CSKA Sofia
        _ => format!("sdb:{id}"),
    }
}

/// The address of the logo of a league, or an empty text. The clients then show the icon of the sport.
fn logo(id: &str) -> String {
    let soccer = match id.strip_prefix("soccer/").unwrap_or_default() {
        "uefa.champions" => 2,
        "uefa.europa" => 2310,
        "uefa.europa.conf" => 20296,
        "eng.1" => 23,
        "esp.1" => 15,
        "ger.1" => 10,
        "ita.1" => 12,
        "fra.1" => 9,
        "usa.1" => 19,
        "sco.1" => 45,
        "eng.2" => 24,
        "eng.3" => 25,
        "eng.4" => 26,
        "eng.fa" => 40,
        "eng.league_cup" => 41,
        "eng.trophy" => 42,
        "esp.copa_del_rey" => 80,
        "esp.super_cup" => 431,
        "ger.dfb_pokal" => 2061,
        "ita.coppa_italia" => 2192,
        "mex.1" => 22,
        "usa.open" => 69,
        "concacaf.leagues.cup" => 2410,
        "concacaf.champions" => 2298,
        "usa.nwsl" => 2323,
        "fifa.world" => 4,
        "uefa.euro" => 74,
        "uefa.nations" => 2395,
        "uefa.euroq" => 56,
        "concacaf.nations.league" => 2406,
        "concacaf.gold" => 59,
        "fifa.friendly" => 53,
        _ => 0,
    };
    let path = match id {
        _ if soccer > 0 => &format!("i/leaguelogos/soccer/500/{soccer}.png"),
        "golf/pga" => "i/teamlogos/leagues/500/pgatour.png",
        "golf/eur" => "i/espn/teamlogos/500/european_tour.png",
        "golf/liv" => "i/teamlogos/leagues/500/livgolf.png",
        "golf/lpga" => "i/teamlogos/leagues/500/lpga.png",
        "golf/champions-tour" => "i/espn/teamlogos/500/pga_champions_tour.png",
        "racing/f1" => "i/teamlogos/leagues/500/f1.png",
        "racing/irl" => "i/espn/teamlogos/500/indycar_series.png",
        "football/nfl" => "i/teamlogos/leagues/500/nfl.png",
        "football/college-football" => "redesign/assets/img/icons/NCAASports_Football.png",
        "basketball/nba" => "i/teamlogos/leagues/500/nba.png",
        "basketball/mens-college-basketball" => {
            "redesign/assets/img/icons/NCAASports_MensBasketball.png"
        }
        "basketball/wnba" => "i/teamlogos/leagues/500/wnba.png",
        "baseball/mlb" => "i/teamlogos/leagues/500/mlb.png",
        "hockey/nhl" => "i/teamlogos/leagues/500/nhl.png",
        "mma/ufc" => "i/teamlogos/leagues/500/ufc.png",
        "australian-football/afl" => "i/teamlogos/leagues/500/afl.png",
        _ => return String::new(),
    };
    format!("https://a.espncdn.com/{path}")
}

/// What the clients get.
#[derive(Serialize)]
pub struct LeagueInfo {
    pub id: &'static str,
    pub sport: &'static str,
    pub name: &'static str,
    pub country: &'static str,
    pub logo: String,
    pub rank: u16,
    pub source: &'static str,
    pub standings: bool,
    /// The best players of the season
    pub stats: bool,
    pub playoffs: bool,
}

impl League {
    /// Cups without groups, and friendly matches: they never have a table.
    fn is_knockout(&self) -> bool {
        matches!(
            self.id,
            "soccer/eng.fa"
                | "soccer/eng.league_cup"
                | "soccer/esp.copa_del_rey"
                | "soccer/esp.super_cup"
                | "soccer/ger.dfb_pokal"
                | "soccer/ita.coppa_italia"
                | "soccer/sco.tennents"
                | "soccer/usa.open"
                | "soccer/concacaf.champions"
                | "soccer/fifa.friendly"
        )
    }

    pub fn info(&self) -> LeagueInfo {
        LeagueInfo {
            id: self.id,
            sport: self.sport,
            name: self.name,
            country: self.country,
            logo: logo(self.id),
            rank: self.rank,
            source: match self.source {
                Source::Espn => "ESPN",
                Source::MotoGp(_) => "MotoGP",
                Source::Calendar(_) => "sportstimes/f1",
                Source::SportsDb => "TheSportsDB",
            },
            standings: self.source == Source::Espn
                && !matches!(self.sport, "golf" | "tennis" | "mma")
                && !self.is_knockout(),
            playoffs: crate::sources::season::has_playoffs(self.id),
            stats: self.source == Source::Espn
                && (self.id == "golf/pga"
                    || matches!(
                        self.sport,
                        "soccer" | "football" | "basketball" | "baseball" | "hockey"
                    )),
        }
    }

    /// Tournaments and race weekends: a request can cover many months. For the other sports,
    /// ESPN answers for one day or one month.
    pub fn is_calendar_sport(&self) -> bool {
        matches!(self.sport, "golf" | "motorsport" | "mma")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_sports_are_known() {
        let mut seen = std::collections::HashSet::new();
        for l in leagues() {
            assert!(seen.insert(l.id), "{} is in the list 2 times", l.id);
            assert!(SPORTS.iter().any(|s| s.0 == l.sport), "{}", l.sport);
            assert!(l.source != Source::SportsDb || l.sportsdb > 0);
        }
    }
}

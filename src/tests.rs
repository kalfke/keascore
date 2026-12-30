//! The API against a real store, with no requests to the sources.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::{
    AppState,
    config::Config,
    model::{Event, Side, Status},
    router,
};

struct Server {
    state: AppState,
    _dir: tempfile::TempDir,
}

impl Server {
    async fn new() -> Self {
        Self::start(false).await
    }

    /// With the scheduler's requests answered by `fake`.
    async fn with_sources(fake: impl Fn(&str) -> (u16, Vec<u8>) + Send + Sync + 'static) -> Self {
        let s = Self::start(true).await;
        assert!(s.state.fetch.fake.set(Box::new(fake)).is_ok());
        s
    }

    async fn start(fetch: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().display().to_string();
        let config = Config::from_lookup(|n| match n {
            "KEASCORE_DATA_DIR" => Some(data.clone()),
            "KEASCORE_FETCH" => Some(fetch.to_string()),
            _ => None,
        });
        Self {
            state: AppState::new(config.unwrap()).await.unwrap(),
            _dir: dir,
        }
    }

    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        let req = Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/json");
        let body = body.map_or(Body::empty(), |b| Body::from(b.to_string()));
        let res = router(self.state.clone())
            .oneshot(req.body(body).unwrap())
            .await
            .unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn get(&self, path: &str) -> Value {
        let (status, v) = self.call("GET", path, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {v}");
        v
    }

    async fn put(&self, e: Event) {
        self.state.store.upsert(vec![e], now()).await.unwrap();
    }
}

fn now() -> i64 {
    crate::clock::now()
}

fn game(id: &str, home: (&str, &str), away: (&str, &str), status: Status) -> Event {
    let side = |(id, score): (&str, &str)| {
        Some(Side {
            id: id.into(),
            name: id.into(),
            score: score.into(),
            ..Default::default()
        })
    };
    Event {
        id: id.into(),
        league: "soccer/eng.1".into(),
        sport: "soccer".into(),
        kind: "match".into(),
        start: now() - 60_000,
        status,
        home: side(home),
        away: side(away),
        has_live: true,
        ..Default::default()
    }
}

const CHELSEA: &str = "soccer:363";

#[tokio::test]
async fn sync_sends_only_followed_events_and_only_news() {
    let s = Server::new().await;
    s.put(game(
        "espn:1",
        (CHELSEA, ""),
        ("soccer:1", ""),
        Status::Scheduled,
    ))
    .await;
    s.put(game(
        "espn:2",
        ("soccer:2", ""),
        ("soccer:1", ""),
        Status::Scheduled,
    ))
    .await;

    let first = s.get("/api/v1/sync").await;
    assert_eq!(first["full"], true);
    assert_eq!(first["events"].as_array().unwrap().len(), 1);
    assert_eq!(first["settings"]["reminder_minutes"], 30);

    let next = format!("/api/v1/sync?since={}&rev={}", first["seq"], first["rev"]);
    let nothing = s.get(&next).await;
    assert_eq!(
        (
            nothing["full"].as_bool(),
            nothing["events"].as_array().unwrap().len()
        ),
        (Some(false), 0)
    );

    s.put(game(
        "espn:1",
        (CHELSEA, "0"),
        ("soccer:1", "0"),
        Status::Live,
    ))
    .await;
    s.put(game(
        "espn:1",
        (CHELSEA, "1"),
        ("soccer:1", "0"),
        Status::Live,
    ))
    .await;
    s.put(game(
        "espn:2",
        ("soccer:2", "1"),
        ("soccer:1", "0"),
        Status::Live,
    ))
    .await;
    let news = s.get(&next).await;
    let kinds: Vec<_> = news["moments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["kind"].clone())
        .collect();
    assert_eq!(kinds, ["start", "score"]);
    assert_eq!(news["events"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_change_of_the_settings_does_not_lose_a_goal() {
    let s = Server::new().await;
    s.put(game(
        "espn:1",
        (CHELSEA, "0"),
        ("soccer:1", "0"),
        Status::Live,
    ))
    .await;
    let first = s.get("/api/v1/sync").await;
    s.put(game(
        "espn:1",
        (CHELSEA, "1"),
        ("soccer:1", "0"),
        Status::Live,
    ))
    .await;
    assert_eq!(s.get("/api/v1/sync").await["moments"], json!([]));
    s.call("PUT", "/api/v1/settings", Some(json!({"end": false})))
        .await;
    let news = s
        .get(&format!(
            "/api/v1/sync?since={}&rev={}",
            first["seq"], first["rev"]
        ))
        .await;
    assert_eq!(
        (&news["full"], &news["moments"][0]["kind"]),
        (&json!(true), &json!("score"))
    );
}

#[tokio::test]
async fn a_phone_gets_far_events_too() {
    let s = Server::new().await;
    let far = game("espn:1", (CHELSEA, ""), ("soccer:1", ""), Status::Scheduled);
    s.put(Event {
        start: now() + 200 * 86_400_000,
        ..far
    })
    .await;
    assert_eq!(
        s.get("/api/v1/sync").await["events"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn a_game_that_runs_past_midnight_is_on_the_new_day() {
    let s = Server::new().await;
    s.put(game(
        "espn:1",
        (CHELSEA, "0"),
        ("soccer:1", "0"),
        Status::Live,
    ))
    .await;
    s.put(game(
        "espn:2",
        (CHELSEA, "0"),
        ("soccer:1", "0"),
        Status::Finished,
    ))
    .await;
    let from = now() - 1000; // midnight; both started before it
    let v = s
        .get(&format!(
            "/api/v1/day?from={from}&to={}&date=x",
            from + 86_400_000
        ))
        .await;
    assert_eq!(v["events"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_followed_player_has_a_sport() {
    let s = Server::new().await;
    let mut e = game(
        "espn:1",
        ("tennis:7", ""),
        ("tennis:8", ""),
        Status::Scheduled,
    );
    (e.sport, e.league) = ("tennis".into(), "tennis/atp".into());
    s.put(e).await;
    let body = json!({"on": true, "kind": "team", "id": "tennis:7", "name": "x"});
    let (_, me) = s.call("PUT", "/api/v1/follow", Some(body)).await;
    let f = me["follows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == "tennis:7")
        .unwrap()
        .clone();
    assert_eq!(f["sport"], "tennis");
}

#[tokio::test]
async fn a_motogp_session_does_not_run_forever() {
    let s = Server::new().await;
    let e = Event {
        id: "motogp:x".into(),
        league: "motogp/mgp".into(),
        sport: "motorsport".into(),
        kind: "practice".into(),
        start: now(),
        status: Status::Live,
        has_live: true,
        ..Default::default()
    };
    s.put(e).await;
    s.state.store.tick(now() + 2 * 3_600_000).await.unwrap();
    assert_eq!(
        s.state.store.event("motogp:x").await.unwrap().status,
        Status::Live
    );
    s.state.store.tick(now() + 4 * 3_600_000).await.unwrap();
    assert_eq!(
        s.state.store.event("motogp:x").await.unwrap().status,
        Status::Finished
    );
}

#[tokio::test]
async fn a_waiting_phone_gets_a_goal_at_once() {
    let s = Server::new().await;
    s.put(game(
        "espn:1",
        (CHELSEA, "0"),
        ("soccer:1", "0"),
        Status::Live,
    ))
    .await;
    let first = s.get("/api/v1/sync").await;
    let path = format!(
        "/api/v1/sync?since={}&rev={}&wait=20",
        first["seq"], first["rev"]
    );
    let goal = async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        s.put(game(
            "espn:1",
            (CHELSEA, "1"),
            ("soccer:1", "0"),
            Status::Live,
        ))
        .await;
    };
    let started = std::time::Instant::now();
    let (news, ()) = tokio::join!(s.get(&path), goal);
    assert_eq!(news["moments"][0]["title"], format!("Goal! {CHELSEA}"));
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn follow_unfollow_and_settings() {
    let s = Server::new().await;
    let rev = s.get("/api/v1/sync").await["rev"].as_i64().unwrap();
    let body = json!({"on": true, "kind": "league", "id": "golf/liv"});
    let (status, me) = s.call("PUT", "/api/v1/follow", Some(body)).await;
    assert_eq!(status, StatusCode::OK);
    let has = |me: &Value, id: &str| {
        me["follows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["id"] == id)
    };
    assert!(has(&me, "golf/liv") && has(&me, CHELSEA));
    let (_, me) = s
        .call(
            "PUT",
            "/api/v1/follow",
            Some(json!({"on": false, "kind": "team", "id": CHELSEA})),
        )
        .await;
    assert!(!has(&me, CHELSEA));
    assert!(s.get("/api/v1/sync").await["rev"].as_i64().unwrap() > rev);

    let (status, _) = s
        .call(
            "PUT",
            "/api/v1/follow",
            Some(json!({"on": true, "kind": "league", "id": "no"})),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, me) = s
        .call("PUT", "/api/v1/settings", Some(json!({"score": false})))
        .await;
    assert_eq!(
        (
            me["settings"]["score"].as_bool(),
            me["settings"]["end"].as_bool()
        ),
        (Some(false), Some(true))
    );
    let (status, _) = s
        .call(
            "PUT",
            "/api/v1/settings",
            Some(json!({"reminder_minutes": 0})),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn all_is_there_after_a_restart() {
    let s = Server::new().await;
    s.put(game(
        "espn:1",
        (CHELSEA, "0"),
        ("soccer:1", "0"),
        Status::Live,
    ))
    .await;
    s.put(game(
        "espn:1",
        (CHELSEA, "1"),
        ("soccer:1", "0"),
        Status::Live,
    ))
    .await;
    let before = s.get("/api/v1/sync").await;
    let state = AppState::new((*s.state.config).clone()).await.unwrap();
    let again = Server {
        state,
        _dir: s._dir,
    };
    let after = again.get("/api/v1/sync").await;
    assert_eq!(
        (&before["seq"], &before["rev"], &before["events"]),
        (&after["seq"], &after["rev"], &after["events"])
    );
    let news = again
        .get(&format!("/api/v1/sync?since=1&rev={}", before["rev"]))
        .await;
    assert_eq!(news["moments"][0]["kind"], "score");
}

#[tokio::test]
async fn a_golf_tournament_is_on_each_of_its_days() {
    let s = Server::new().await;
    let start = crate::sources::time("2027-01-21T05:00Z").unwrap();
    s.put(Event {
        id: "espn:9".into(),
        league: "golf/eur".into(),
        sport: "golf".into(),
        kind: "tournament".into(),
        name: "Hero Dubai Desert Classic".into(),
        start,
        end: crate::sources::time("2027-01-24T05:00Z"),
        tbd: Some("2027-01-21".into()),
        ..Default::default()
    })
    .await;
    for (date, n) in [
        ("2027-01-20", 0),
        ("2027-01-21", 1),
        ("2027-01-24", 1),
        ("2027-01-25", 0),
    ] {
        let v = s
            .get(&format!("/api/v1/day?from=0&to=1&date={date}&sport=golf"))
            .await;
        assert_eq!(v["events"].as_array().unwrap().len(), n, "{date}");
    }
}

#[tokio::test]
async fn events_without_live_data_follow_the_clock() {
    let s = Server::new().await;
    let race = |start| Event {
        id: "cal:x".into(),
        league: "cal/f2".into(),
        sport: "motorsport".into(),
        kind: "race".into(),
        name: "Race".into(),
        start,
        ..Default::default()
    };
    s.put(race(now() - 1000)).await;
    s.state.store.tick(now()).await.unwrap();
    assert_eq!(
        s.state.store.event("cal:x").await.unwrap().status,
        Status::Live
    );
    s.state.store.tick(now() + 4 * 3_600_000).await.unwrap();
    assert_eq!(
        s.state.store.event("cal:x").await.unwrap().status,
        Status::Finished
    );
}

#[tokio::test]
async fn search_shows_the_large_leagues_and_full_words_first() {
    let s = Server::new().await;
    let team = |id: &str, name: &str, league: &str| crate::model::Team {
        id: id.into(),
        name: name.into(),
        league: league.into(),
        ..Default::default()
    };
    let teams = vec![
        team("1", "Troy Vikings", "football/college-football"),
        team("2", "Sacramento Kings", "basketball/nba"),
        team("3", "My Kings", "football/college-football"),
        team("4", "Kings", "football/college-football"),
        team("5", "Minnesota Vikings", "football/nfl"),
        team("6", "Old Kings", "no/league"),
    ];
    s.state.store.add_teams(teams).await.unwrap();
    let v = s.get("/api/v1/search?q=kings").await;
    let ids: Vec<_> = v["teams"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["4", "2", "6", "3", "5", "1"]);
    let (status, _) = s.call("GET", "/api/v1/search?q=k", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

/// The answer of one week must not remove the games of the others.
#[tokio::test]
async fn college_football_is_read_by_week() {
    let day = 86_400_000;
    let start = now() + 10 * day;
    let s = Server::with_sources(move |url| {
        let g = |id: &str, at: i64| {
            let at = jiff::Timestamp::from_millisecond(at).unwrap().to_string();
            let side = |which: &str| json!({"homeAway": which, "team": {"id": which, "displayName": which}});
            json!({"id": id, "date": at, "status": {"type": {"state": "pre"}}, "competitions": [{"date": at, "competitors": [side("home"), side("away")]}]})
        };
        let events = match url {
            u if u.contains("week=6&") => vec![g("1", start), g("2", start + 2 * day)],
            u if u.contains("week=7&") => vec![],
            // The bowls start before the last game of the season.
            u if u.contains("seasontype=3&") => vec![g("3", start + day), g("4", start + 30 * day)],
            _ => return (404, vec![]),
        };
        (200, json!({"events": events}).to_string().into_bytes())
    })
    .await;
    for (id, days) in [("espn:gone", 1), ("espn:next", 40)] {
        let mut e = game(
            id,
            ("football/college-football:5", ""),
            ("football/college-football:6", ""),
            Status::Scheduled,
        );
        e.league = "football/college-football".into();
        e.start = start + days * day;
        s.put(e).await;
    }
    let l = crate::catalog::league("football/college-football").unwrap();
    let weeks = ["2&week=6", "2&week=7", "3"].map(|n| format!("2026&seasontype={n}"));
    s.state.sched.load_weeks(&l, &weeks).await.unwrap();
    for (id, want) in [
        ("espn:1", Status::Scheduled),
        ("espn:2", Status::Scheduled),
        ("espn:gone", Status::Removed),
        ("espn:next", Status::Scheduled),
    ] {
        assert_eq!(s.state.store.event(id).await.unwrap().status, want, "{id}");
    }
}

#[tokio::test]
async fn only_a_cup_with_groups_has_standings() {
    let s = Server::new().await;
    let v = s.get("/api/v1/leagues").await;
    let has = |id: &str| {
        v["leagues"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["id"] == id)
            .unwrap()["standings"]
            .clone()
    };
    assert_eq!(
        (
            has("soccer/eng.fa"),
            has("soccer/eng.trophy"),
            has("soccer/eng.1")
        ),
        (json!(false), json!(true), json!(true))
    );
}

#[tokio::test]
async fn search_finds_teams_players_and_leagues() {
    let s = Server::new().await;
    s.put(game(
        "espn:1",
        (CHELSEA, ""),
        ("soccer:1", ""),
        Status::Scheduled,
    ))
    .await;
    let v = s.get("/api/v1/search?q=soccer:3").await;
    assert_eq!(v["teams"][0]["id"], CHELSEA);
    let v = s.get("/api/v1/search?q=dp%20world").await;
    assert_eq!(v["leagues"][0]["id"], "golf/eur");
}

// ----- The scheduler with invented answers of the sources -----

fn sample(file: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/data/{file}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

type Log = Arc<Mutex<Vec<String>>>;

/// A soccer scoreboard with one match: its state, status name, clock and score.
fn scoreboard(start: i64, state: &str, name: &str, clock: &str, score: (&str, &str)) -> Vec<u8> {
    let date = jiff::Timestamp::from_millisecond(start)
        .unwrap()
        .to_string();
    let team = |which: &str, id: &str, name: &str, score: &str| json!({"homeAway": which, "score": score, "team": {"id": id, "displayName": name}});
    let status = json!({
        "displayClock": clock, "period": 1,
        "type": {"name": name, "state": state, "shortDetail": clock, "completed": state == "post"}
    });
    json!({"events": [{"id": "77", "date": date, "name": "x", "competitions": [{
        "date": date, "timeValid": true, "status": status,
        "competitors": [team("home", "363", "Chelsea", score.0), team("away", "359", "Arsenal", score.1)]
    }]}]})
    .to_string()
    .into_bytes()
}

#[tokio::test]
async fn a_live_match_from_the_source_to_the_phone() {
    let answer = Arc::new(Mutex::new(Vec::new()));
    let log = Log::default();
    let (a, l) = (answer.clone(), log.clone());
    let s = Server::with_sources(move |url| {
        l.lock().unwrap().push(url.to_owned());
        (200, a.lock().unwrap().clone())
    })
    .await;
    let start = now();
    let e = Event {
        start,
        ..game(
            "espn:77",
            (CHELSEA, ""),
            ("soccer:359", ""),
            Status::Scheduled,
        )
    };
    s.put(e).await;
    let first = s.get("/api/v1/sync").await;

    let states = [
        ("in", "STATUS_FIRST_HALF", "2'", ("0", "0")),
        ("in", "STATUS_FIRST_HALF", "23'", ("1", "0")),
        ("in", "STATUS_HALFTIME", "HT", ("1", "0")),
        ("post", "STATUS_FULL_TIME", "FT", ("1", "1")),
    ];
    for (i, (state, name, clock, score)) in (1..).zip(states) {
        *answer.lock().unwrap() = scoreboard(start, state, name, clock, score);
        let at = start + i * 61_000;
        s.state.sched.live(at).await.unwrap();
        // Too early: no request
        s.state.sched.live(at + 5_000).await.unwrap();
    }
    // The match ended, so nobody asks any more.
    s.state.sched.live(start + 3_600_000).await.unwrap();
    let log = log.lock().unwrap().clone();
    assert_eq!(log.len(), 4, "{log:?}");
    assert!(log[0].contains("soccer/all/scoreboard?dates="));

    let path = format!("/api/v1/sync?since={}&rev={}", first["seq"], first["rev"]);
    let news = s.get(&path).await;
    let titles: Vec<_> = news["moments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["title"].as_str().unwrap())
        .collect();
    assert_eq!(
        titles,
        [
            "Game started: Chelsea - Arsenal",
            "Goal! Chelsea",
            "Half-time",
            "Goal! Arsenal",
            "Finished: Chelsea - Arsenal"
        ]
    );
    assert_eq!(news["events"][0]["status"], "finished");
}

#[tokio::test]
async fn each_type_of_live_event_has_its_own_request() {
    let log = Log::default();
    let l = log.clone();
    let t = now();
    let s = Server::with_sources(move |url| {
        l.lock().unwrap().push(url.to_owned());
        let body = match url {
            u if u.contains("golf/leaderboard") => sample("espn_golf_leaderboard.json"),
            u if u.contains("motogp") => sample("motogp_live.json"),
            u if u.contains("football/nfl") => {
                scoreboard(t, "in", "STATUS_IN_PROGRESS", "9:12", ("7", "3"))
            }
            _ => panic!("nobody looks at this: {url}"),
        };
        (200, body)
    })
    .await;
    let event = |id: &str, league: &str, sport: &str, kind: &str| Event {
        id: id.into(),
        league: league.into(),
        sport: sport.into(),
        kind: kind.into(),
        start: t,
        has_live: true,
        ..Default::default()
    };
    let all = vec![
        Event {
            live_key: "600/MGP/FP2".into(),
            ..event("motogp:1", "motogp/mgp", "motorsport", "race")
        },
        event("espn:401921631", "golf/eur", "golf", "tournament"),
        event("espn:77", "football/nfl", "football", "match"),
        event("espn:78", "basketball/nba", "basketball", "match"),
    ];
    s.state.store.upsert(all, t).await.unwrap();
    // The page of a day shows these leagues, but not the last one.
    let seen = ["motogp/mgp", "golf/eur", "football/nfl"];
    s.state.sched.view(seen.iter().map(ToString::to_string));
    s.state.sched.live(t).await.unwrap();
    assert_eq!(log.lock().unwrap().len(), 3);

    let nfl = s.state.store.event("espn:77").await.unwrap();
    assert_eq!(nfl.status, Status::Live);
    assert_eq!(nfl.home.as_ref().unwrap().score, "7");
    let golf = s.state.store.event("espn:401921631").await.unwrap();
    assert_eq!(golf.status, Status::Finished);
    assert!(golf.field.iter().any(|p| p.pos.starts_with('T')), "a tie");
    let motogp = s.state.store.event("motogp:1").await.unwrap();
    assert_eq!(motogp.field[0].name, "Fabio Quartararo");

    // Only the football game still runs, and nobody follows it: each 3 minutes.
    s.state.sched.live(t + 100_000).await.unwrap();
    assert_eq!(log.lock().unwrap().len(), 3);
    s.state.sched.live(t + 181_000).await.unwrap();
    let log = log.lock().unwrap().clone();
    assert_eq!(log.len(), 4);
    assert!(log[3].contains("football/nfl/scoreboard?dates="));
}

#[tokio::test]
async fn the_second_source_reports_a_wrong_score_and_gives_a_missing_time() {
    let t = now();
    let iso = |ms| jiff::Timestamp::from_millisecond(ms).unwrap().to_string();
    let (played, open) = (t - 3 * 3_600_000, t + 20 * 3_600_000);
    let row = move |id: &str, home: &str, away: &str, start: i64, score: Value, status: &str| {
        let at = iso(start);
        json!({"idEvent": id, "idLeague": "4328", "strTimestamp": at, "strTime": &at[11..19], "dateEvent": &at[..10],
            "idHomeTeam": "1", "idAwayTeam": "2", "strHomeTeam": home, "strAwayTeam": away,
            "intHomeScore": score, "intAwayScore": "0", "strStatus": status})
    };
    let s = Server::with_sources(move |url| {
        if url.contains("eventsday.php") && url.ends_with("l=4328") {
            let rows = [
                row("1", "Chelsea FC", "Arsenal", played, json!("2"), "FT"),
                row("2", "Everton", "Chelsea FC", open, Value::Null, "NS"),
            ];
            return (200, json!({ "events": rows }).to_string().into_bytes());
        }
        (200, b"{}".to_vec())
    })
    .await;
    let named = |mut e: Event, home: &str, away: &str| {
        e.home.as_mut().unwrap().name = home.into();
        e.away.as_mut().unwrap().name = away.into();
        e
    };
    let mut a = game(
        "espn:1",
        (CHELSEA, "1"),
        ("soccer:359", "0"),
        Status::Finished,
    );
    a.start = played;
    let mut b = game(
        "espn:2",
        ("soccer:368", ""),
        (CHELSEA, ""),
        Status::Scheduled,
    );
    (b.start, b.tbd) = (open + 3_600_000, Some(iso(open)[..10].to_owned()));
    s.put(named(a, "Chelsea", "Arsenal")).await;
    s.put(named(b, "Everton", "Chelsea")).await;
    run_all(&s, t).await;

    let checks = s.get("/api/v1/sources").await["checks"].clone();
    let of = |id: &str| {
        let all = checks.as_array().unwrap().iter();
        all.clone().find(|c| c["event_id"] == id).unwrap().clone()
    };
    let wrong = of("espn:1");
    assert_eq!(wrong["ok"], false);
    assert_eq!(wrong["note"], "score 1-0, second source 2-0");
    assert_eq!(wrong["title"], "Chelsea - Arsenal");
    assert_eq!(of("espn:2")["ok"], true);
    let fixed = s.state.store.event("espn:2").await.unwrap();
    assert_eq!((fixed.tbd.clone(), fixed.start / 1000), (None, open / 1000));
}

#[tokio::test]
async fn the_other_source_gives_the_rounds_and_a_late_result() {
    let log = Log::default();
    let l = log.clone();
    let s = Server::with_sources(move |url| {
        l.lock().unwrap().push(url.to_owned());
        if url.contains("eventsnextleague.php?id=4626") {
            let next = json!({"events": [{"idLeague": "4626", "strSeason": "2026-2027", "intRound": "5"}]});
            return (200, next.to_string().into_bytes());
        }
        sources(url)
    })
    .await;
    let t = now();
    let team = "sdb:134088";
    let body = json!({ "on": true, "kind": "team", "id": team, "name": "CSKA" });
    s.call("PUT", "/api/v1/follow", Some(body)).await;
    s.put(Event {
        league: "sdb/4626".into(),
        start: t - 3 * 3_600_000,
        has_live: false,
        ..game("sdb:1", (team, ""), ("sdb:5", ""), Status::Finished)
    })
    .await;
    run_all(&s, t).await;
    let count = |text: &str| {
        let log = log.lock().unwrap();
        log.iter().filter(|u| u.contains(text)).count()
    };
    let rounds: Vec<_> = (3..10)
        .filter(|r| count(&format!("eventsround.php?id=4626&r={r}&")) > 0)
        .collect();
    assert_eq!(rounds, [4, 5, 6, 7, 8]);
    assert_eq!(count("eventslast.php?id=134088"), 1);
    // The score is not there yet: its league is asked again in 1 hour, and the others are not.
    run_all(&s, t + 3_700_000).await;
    assert_eq!(count("eventsnextleague.php?id=4626"), 2);
    assert_eq!(count("eventsnextleague.php?id=4413"), 1);
}

#[tokio::test]
async fn the_scheduler_starts_with_scores_and_calendars() {
    let log = Log::default();
    let l = log.clone();
    let s = Server::with_sources(move |url| {
        l.lock().unwrap().push(url.to_owned());
        (200, b"{}".to_vec())
    })
    .await;
    s.put(game(
        "espn:1",
        (CHELSEA, "0"),
        ("soccer:1", "0"),
        Status::Live,
    ))
    .await;
    let worker = tokio::spawn(s.state.sched.clone().run());
    let both = async {
        while log.lock().unwrap().len() < 2 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let done = tokio::time::timeout(Duration::from_secs(10), both).await;
    worker.abort();
    assert!(done.is_ok());
    let log = log.lock().unwrap().clone();
    assert!(log.iter().any(|u| u.contains("soccer/all/")), "{log:?}");
    assert!(log.iter().any(|u| !u.contains("soccer/all/")), "{log:?}");
}

#[tokio::test]
async fn the_server_answers_and_stops_while_a_phone_waits() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().display().to_string();
    let config = Config::from_lookup(|n| match n {
        "KEASCORE_DATA_DIR" => Some(data.clone()),
        "KEASCORE_FETCH" => Some("false".into()),
        _ => None,
    });
    let config = config.unwrap();
    // With an empty database, each answer is a full one, and nobody waits.
    let before = AppState::new(config.clone()).await.unwrap();
    let live = game("espn:1", (CHELSEA, "0"), ("soccer:1", "0"), Status::Live);
    before.store.upsert(vec![live], now()).await.unwrap();
    before.store.db.close().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(crate::serve(listener, config, async {
        let _ = stopped.await;
    }));
    let get = |path: &str| reqwest::get(format!("{base}{path}"));
    let ok = get("/healthz").await.unwrap().text().await.unwrap();
    assert_eq!(ok, "ok");
    let first = get("/api/v1/sync").await.unwrap().bytes().await.unwrap();
    let first: Value = serde_json::from_slice(&first).unwrap();
    let path = format!(
        "/api/v1/sync?since={}&rev={}&wait=50",
        first["seq"], first["rev"]
    );
    let phone = tokio::spawn(get(&path));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!phone.is_finished());
    stop.send(()).unwrap();
    let end = tokio::time::timeout(Duration::from_secs(5), server).await;
    assert!(end.expect("it stops at once").unwrap().is_ok());
    phone.abort();
}

/// The first source and SportScore, whose answers can change.
struct Two {
    server: Server,
    espn: Arc<Mutex<(u16, Vec<u8>)>>,
    other: Arc<Mutex<(u16, Vec<u8>)>>,
    log: Log,
    start: i64,
}

impl Two {
    async fn new() -> Self {
        let (espn, other) = (
            Arc::new(Mutex::new((500, vec![]))),
            Arc::new(Mutex::new((500, vec![]))),
        );
        let log = Log::default();
        let (e, o, l) = (espn.clone(), other.clone(), log.clone());
        let server = Server::with_sources(move |url| {
            l.lock().unwrap().push(url.to_owned());
            let from = if url.contains("espn.com") { &e } else { &o };
            from.lock().unwrap().clone()
        })
        .await;
        let start = now() - 2 * 3_600_000;
        let mut e = Event {
            start,
            ..game(
                "espn:77",
                (CHELSEA, ""),
                ("soccer:359", ""),
                Status::Scheduled,
            )
        };
        e.home.as_mut().unwrap().name = "Chelsea".into();
        e.away.as_mut().unwrap().name = "Arsenal".into();
        server.put(e).await;
        Self {
            server,
            espn,
            other,
            log,
            start,
        }
    }

    fn espn(&self, state: &str, name: &str, clock: &str, score: (&str, &str)) {
        *self.espn.lock().unwrap() = (200, scoreboard(self.start, state, name, clock, score));
    }

    fn espn_fails(&self) {
        *self.espn.lock().unwrap() = (500, vec![]);
    }

    fn other(&self, status: &str, text: &str, score: (&str, &str)) {
        let time = jiff::Timestamp::from_millisecond(self.start)
            .unwrap()
            .to_string();
        let m = json!({"home": "Chelsea FC", "away": "Arsenal", "home_score": score.0, "away_score": score.1,
            "status": status, "status_text": text, "live_minute": "50", "time": time});
        *self.other.lock().unwrap() = (200, json!({"matches": [m]}).to_string().into_bytes());
    }

    /// The next turn. The pause of the hosts after an error is over.
    async fn turn(&self, n: i64) -> Event {
        self.server.state.fetch.no_pause().await;
        let sched = &self.server.state.sched;
        sched.live(self.start + n * 61_000).await.unwrap();
        (*self.server.state.store.event("espn:77").await.unwrap()).clone()
    }

    async fn titles(&self) -> Vec<String> {
        let news = self.server.get("/api/v1/sync?since=1&rev=0").await;
        let all = news["moments"].as_array().unwrap().iter();
        all.map(|m| m["title"].as_str().unwrap().to_owned())
            .collect()
    }
}

fn score(e: &Event) -> String {
    let of = |s: &Option<Side>| s.as_ref().unwrap().score.clone();
    format!("{}-{}", of(&e.home), of(&e.away))
}

#[tokio::test]
async fn a_backup_gives_the_goals_while_the_first_source_fails() {
    let t = Two::new().await;
    t.other("live", "First half", ("0", "0"));
    let e = t.turn(20).await;
    assert_eq!((e.status, score(&e)), (Status::Live, "0-0".into()));
    assert_eq!(e.source, "SportScore");
    t.other("live", "Second half", ("1", "0"));
    assert_eq!(score(&t.turn(60).await), "1-0");
    t.other("finished", "Finished", ("1", "0"));
    assert_eq!(t.turn(120).await.status, Status::Finished);
    let titles = [
        "Game started: Chelsea - Arsenal",
        "Goal! Chelsea",
        "Finished: Chelsea - Arsenal",
    ];
    assert_eq!(t.titles().await, titles);
    // The source is named in each notification.
    let news = t.server.get("/api/v1/sync?since=1&rev=0").await;
    let text = news["moments"][1]["text"].as_str().unwrap();
    assert!(text.ends_with("Source: SportScore"), "{text}");

    // The first source is back and confirms it, and then nobody asks any more.
    t.espn("post", "STATUS_FULL_TIME", "FT", ("1", "0"));
    let e = t.turn(125).await;
    assert_eq!((e.status, e.source.as_str()), (Status::Finished, ""));
    assert_eq!(t.titles().await.len(), 3, "no second end");
    let before = t.log.lock().unwrap().len();
    t.turn(130).await;
    assert_eq!(t.log.lock().unwrap().len(), before);
}

#[tokio::test]
async fn a_good_first_source_needs_no_backup() {
    let t = Two::new().await;
    t.espn("in", "STATUS_FIRST_HALF", "23'", ("1", "0"));
    let e = t.turn(23).await;
    assert_eq!((score(&e), e.source.as_str()), ("1-0".into(), ""));
    assert_eq!(t.log.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_change_of_the_source_takes_no_goal_back() {
    let t = Two::new().await;
    t.espn("in", "STATUS_FIRST_HALF", "23'", ("1", "0"));
    t.turn(23).await;
    // The backup is some minutes late.
    t.espn_fails();
    t.other("live", "First half", ("0", "0"));
    assert_eq!(score(&t.turn(24).await), "1-0");
    t.other("live", "First half", ("2", "0"));
    assert_eq!(score(&t.turn(25).await), "2-0");
    // Now the first source is late.
    t.espn("in", "STATUS_FIRST_HALF", "24'", ("1", "0"));
    assert_eq!(score(&t.turn(26).await), "2-0");
    t.espn("in", "STATUS_FIRST_HALF", "27'", ("2", "0"));
    let e = t.turn(27).await;
    assert_eq!((score(&e), e.source.as_str()), ("2-0".into(), ""));
    let titles = t.titles().await;
    assert!(
        titles.iter().all(|t| !t.starts_with("Goal cancelled")),
        "{titles:?}"
    );
    assert_eq!(
        titles.iter().filter(|t| t.starts_with("Goal!")).count(),
        2,
        "{titles:?}"
    );
}

#[tokio::test]
async fn a_goal_that_does_not_count_goes_after_two_equal_answers() {
    let t = Two::new().await;
    t.other("live", "First half", ("1", "0"));
    t.turn(20).await;
    t.other("live", "First half", ("0", "0"));
    assert_eq!(score(&t.turn(21).await), "1-0");
    assert_eq!(score(&t.turn(22).await), "0-0");
    assert_eq!(t.titles().await.last().unwrap(), "Goal cancelled: Chelsea");
    // The first source alone needs no second answer.
    t.espn("in", "STATUS_FIRST_HALF", "30'", ("1", "0"));
    t.turn(30).await;
    t.espn("in", "STATUS_FIRST_HALF", "31'", ("0", "0"));
    assert_eq!(score(&t.turn(31).await), "0-0");
}

#[tokio::test]
async fn when_all_sources_fail_the_last_score_stays() {
    let t = Two::new().await;
    t.espn("in", "STATUS_FIRST_HALF", "23'", ("1", "0"));
    let before = t.turn(23).await;
    t.espn_fails();
    let bad = [
        (503, b"<html>busy".to_vec()),
        (200, b"<html>busy".to_vec()),
        (200, b"{}".to_vec()),
        (429, vec![]),
    ];
    for (n, answer) in (24..).zip(bad) {
        *t.other.lock().unwrap() = answer;
        assert_eq!(t.turn(n).await, before);
    }
    // And the first one is used at once when it is back.
    t.espn("in", "STATUS_FIRST_HALF", "44'", ("2", "0"));
    assert_eq!(score(&t.turn(60).await), "2-0");
}

#[tokio::test]
async fn an_early_end_of_a_backup_is_repaired_by_the_first_source() {
    let t = Two::new().await;
    t.other("finished", "Finished", ("1", "1"));
    assert_eq!(t.turn(95).await.status, Status::Finished);
    t.espn("in", "STATUS_SECOND_HALF", "90'+4'", ("1", "1"));
    let e = t.turn(96).await;
    assert_eq!((e.status, e.source.as_str()), (Status::Live, ""));
    t.espn("post", "STATUS_FULL_TIME", "FT", ("2", "1"));
    let e = t.turn(98).await;
    assert_eq!((e.status, score(&e)), (Status::Finished, "2-1".into()));
}

#[tokio::test]
async fn the_last_backup_gives_only_results_and_is_asked_rarely() {
    let log = Log::default();
    let l = log.clone();
    let start = now() - 3 * 3_600_000;
    let at = jiff::Timestamp::from_millisecond(start)
        .unwrap()
        .to_string();
    let s = Server::with_sources(move |url| {
        l.lock().unwrap().push(url.to_owned());
        if !url.contains("eventsday.php") {
            return (500, vec![]);
        }
        let row = json!({"idEvent": "5", "idLeague": "4391", "strTimestamp": at, "strTime": "12:00:00", "dateEvent": &at[..10],
            "strHomeTeam": "Denver Broncos", "strAwayTeam": "Kansas City Chiefs", "intHomeScore": "20", "intAwayScore": "17", "strStatus": "FT"});
        (200, json!({"events": [row]}).to_string().into_bytes())
    })
    .await;
    let mut e = Event {
        league: "football/nfl".into(),
        sport: "football".into(),
        start,
        ..game(
            "espn:5",
            ("football/nfl:7", "10"),
            ("football/nfl:12", "10"),
            Status::Live,
        )
    };
    e.home.as_mut().unwrap().name = "Denver Broncos".into();
    e.away.as_mut().unwrap().name = "Kansas City Chiefs".into();
    s.put(e).await;
    let turn = async |t: i64| {
        s.state.fetch.no_pause().await;
        s.state.pages.clear();
        s.state
            .sched
            .view(std::iter::once("football/nfl".to_owned()));
        s.state.sched.live(t).await.unwrap();
        s.state.store.event("espn:5").await.unwrap()
    };
    let asked = || {
        log.lock()
            .unwrap()
            .iter()
            .filter(|u| u.contains("eventsday"))
            .count()
    };
    assert_eq!(turn(start + 3_600_000).await.status, Status::Live);
    assert_eq!(asked(), 0, "it cannot be over");
    let e = turn(start + 3 * 3_600_000).await;
    assert_eq!(
        (e.status, score(&e), e.source.as_str()),
        (Status::Finished, "20-17".into(), "TheSportsDB")
    );
    turn(start + 3 * 3_600_000 + 200_000).await;
    assert_eq!(asked(), 1);
}

#[tokio::test]
async fn tables_and_statistics_have_a_backup() {
    let mode = Arc::new(Mutex::new("down"));
    let m = mode.clone();
    let log = Log::default();
    let l = log.clone();
    let s = Server::with_sources(move |url| {
        l.lock().unwrap().push(url.to_owned());
        let mode = *m.lock().unwrap();
        let teams: &[&str] = if mode == "other league" { &["Ajax", "PSV", "Feyenoord", "Twente"] } else { &["Chelsea FC", "Arsenal", "Everton", "Fulham"] };
        let json = match url {
            u if u.contains("espn.com") => return (500, vec![]),
            _ if mode == "all down" => return (503, vec![]),
            u if u.contains("/standings/") => {
                let rows: Vec<_> = teams.iter().map(|t| json!({"team": t, "p": 1, "w": 1, "d": 0, "l": 0, "gd": 2, "pts": 3})).collect();
                json!({"tables": [{"group": "", "rows": rows}]})
            }
            u if u.contains("stat=goals") => json!({"stat_type": "goals", "scorers": [{"player": "P", "team": teams[0], "goals": 9}]}),
            _ => json!({"stat_type": "assists", "scorers": []}),
        };
        (200, json.to_string().into_bytes())
    })
    .await;
    for (i, (a, b)) in [("Chelsea", "Arsenal"), ("Everton", "Fulham")]
        .iter()
        .enumerate()
    {
        let mut e = game(
            &format!("espn:{i}"),
            (&format!("soccer:{a}"), ""),
            (&format!("soccer:{b}"), ""),
            Status::Scheduled,
        );
        e.start += 86_400_000;
        e.home.as_mut().unwrap().name = (*a).into();
        e.away.as_mut().unwrap().name = (*b).into();
        s.put(e).await;
    }
    let (table, stats) = (
        "/api/v1/league?id=soccer/eng.1",
        "/api/v1/leaders?id=soccer/eng.1",
    );

    // All fail: the page has its matches, and the statistics say it.
    *mode.lock().unwrap() = "all down";
    let v = s.get(table).await;
    assert_eq!(
        (&v["tables"], v["events"].as_array().unwrap().len()),
        (&json!([]), 2)
    );
    assert_eq!(s.call("GET", stats, None).await.0, StatusCode::BAD_GATEWAY);

    // An answer about other teams is not used.
    *mode.lock().unwrap() = "other league";
    s.state.fetch.no_pause().await;
    s.state.pages.clear();
    assert_eq!(s.get(table).await["tables"], json!([]));

    *mode.lock().unwrap() = "down";
    s.state.fetch.no_pause().await;
    s.state.pages.clear();
    let v = s.get(table).await;
    assert_eq!(v["source"], "SportScore");
    let row = &v["tables"][0]["rows"][0];
    assert_eq!(
        (&row["id"], &row["name"]),
        (&json!("soccer:Chelsea"), &json!("Chelsea"))
    );
    let v = s.get(stats).await;
    assert_eq!(
        (&v["source"], v["leaders"].as_array().unwrap().len()),
        (&json!("SportScore"), 1)
    );
    assert_eq!(v["leaders"][0]["rows"][0]["id"], "soccer:Chelsea");

    // And they are kept, but not for long: the first source has more.
    let before = log.lock().unwrap().len();
    s.get(table).await;
    s.get(stats).await;
    assert_eq!(log.lock().unwrap().len(), before);
    let db = &s.state.store.db;
    let key = "cache:table6:soccer/eng.1";
    let mut kept: serde_json::Value = crate::db::get(db, key).await.unwrap().unwrap();
    kept["at"] = json!(now() - 21 * 60_000);
    crate::db::set(db, key, &kept).await.unwrap();
    s.get(table).await;
    assert!(log.lock().unwrap().len() > before);
    kept["value"]["source"] = json!("");
    crate::db::set(db, key, &kept).await.unwrap();
    let before = log.lock().unwrap().len();
    s.get(table).await;
    assert_eq!(log.lock().unwrap().len(), before, "the first source: 6 h");
    // All are down, and the old table stays.
    kept["at"] = json!(0);
    crate::db::set(db, key, &kept).await.unwrap();
    *mode.lock().unwrap() = "all down";
    assert_eq!(s.get(table).await["tables"], kept["value"]["list"]);
}

/// The bug: a page showed the old score, and the new one only at its next request.
#[tokio::test]
async fn a_page_opens_with_new_scores() {
    let t = Two::new().await;
    let n = || t.log.lock().unwrap().len();
    let home = |v: &Value| v["home"]["score"].as_str().unwrap().to_owned();
    t.espn("in", "STATUS_SECOND_HALF", "70'", ("1", "0"));
    let v = t.server.get("/api/v1/event?id=espn:77").await;
    assert_eq!(
        (home(&v["event"]), &v["event"]["status"]),
        ("1".into(), &json!("live"))
    );
    assert_eq!(n(), 1);
    // The next page some seconds later uses the same answer.
    t.espn("in", "STATUS_SECOND_HALF", "72'", ("2", "0"));
    let v = t.server.get("/api/v1/event?id=espn:77").await;
    assert_eq!((home(&v["event"]), n()), ("1".into(), 1));
    // Later, each page asks again.
    let paths = [
        "/api/v1/event?id=espn:77".to_owned(),
        format!("/api/v1/team?id={CHELSEA}"),
        "/api/v1/league?id=soccer/eng.1".to_owned(),
        format!(
            "/api/v1/day?from={}&to={}&date=x",
            now() - 43_200_000,
            now() + 43_200_000
        ),
    ];
    for (i, path) in paths.iter().enumerate() {
        let score = (3 + i).to_string();
        t.espn("in", "STATUS_SECOND_HALF", "75'", (&score, "0"));
        let last = now() - 95_000;
        sqlx::query("UPDATE kv SET value = ? WHERE key LIKE 'at:live:%'")
            .bind(last.to_string())
            .execute(&t.server.state.store.db)
            .await
            .unwrap();
        let v = t.server.get(path).await;
        let e = if v["event"].is_object() {
            &v["event"]
        } else {
            &v["events"][0]
        };
        assert_eq!(home(e), score, "{path}");
    }
}

#[tokio::test]
async fn two_pages_at_the_same_time_make_one_request() {
    let t = Two::new().await;
    t.espn("in", "STATUS_SECOND_HALF", "70'", ("1", "0"));
    let path = "/api/v1/event?id=espn:77";
    let (a, b, c) = tokio::join!(t.server.get(path), t.server.get(path), t.server.get(path));
    for v in [a, b, c] {
        assert_eq!(v["event"]["home"]["score"], "1");
    }
    assert_eq!(t.log.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_page_without_a_live_match_asks_nobody() {
    let t = Two::new().await;
    let mut e = (*t.server.state.store.event("espn:77").await.unwrap()).clone();
    e.id = "espn:78".into();
    e.start = now() + 86_400_000;
    t.server.put(e).await;
    t.server.get("/api/v1/event?id=espn:78").await;
    assert_eq!(t.log.lock().unwrap().len(), 0);
    // All sources fail: the page still comes, with what the server has.
    let v = t.server.get("/api/v1/event?id=espn:77").await;
    assert_eq!(v["event"]["status"], "scheduled");
}

/// A slow source must not hold the page, and its answer must still arrive.
#[tokio::test]
async fn a_request_goes_on_after_the_page_stops_its_wait() {
    let t = Two::new().await;
    t.espn("in", "STATUS_SECOND_HALF", "70'", ("1", "0"));
    let (age, wait) = (Duration::from_secs(20), Duration::ZERO);
    t.server.state.sched.refresh(age, wait, |_| true).await;
    for _ in 0..200 {
        let e = t.server.state.store.event("espn:77").await.unwrap();
        if e.status == Status::Live {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the score did not arrive");
}

/// A result that is late for hours: an open page must not ask for it each time.
#[tokio::test]
async fn a_very_late_result_is_asked_for_less_often() {
    let t = Two::new().await;
    let mut e = (*t.server.state.store.event("espn:77").await.unwrap()).clone();
    e.start = now() - 8 * 3_600_000;
    t.server.put(e).await;
    t.espn("in", "STATUS_SECOND_HALF", "70'", ("1", "0"));
    for (ago, requests) in [(60_000, 0), (6 * 60_000, 1)] {
        for day in [now(), now() - 86_400_000] {
            // The day of a match is that of New York.
            let day = crate::sources::espn::day(day)
                .strftime("%Y%m%d")
                .to_string();
            let key = format!("at:live:Soccer(\"{day}\")");
            crate::db::set(&t.server.state.store.db, &key, &(now() - ago))
                .await
                .unwrap();
        }
        t.server.get("/api/v1/event?id=espn:77").await;
        let asked = t
            .log
            .lock()
            .unwrap()
            .iter()
            .filter(|u| u.contains("scoreboard"))
            .count();
        assert_eq!(asked, requests, "{ago}");
    }
}

/// The host of golf has a small limit, and an open page asks each 30 s.
#[tokio::test]
async fn an_open_golf_page_does_not_use_up_the_limit() {
    let t = Two::new().await;
    let mut e = (*t.server.state.store.event("espn:77").await.unwrap()).clone();
    e.id = "espn:401".into();
    e.league = "golf/pga".into();
    e.sport = "golf".into();
    e.status = Status::Live;
    (e.home, e.away) = (None, None);
    t.server.put(e).await;
    let key = "at:live:Golf(\"golf/pga\", \"401\")";
    for (ago, requests) in [(100_000, 0), (200_000, 1)] {
        crate::db::set(&t.server.state.store.db, key, &(now() - ago))
            .await
            .unwrap();
        t.server.get("/api/v1/event?id=espn:401").await;
        assert_eq!(t.log.lock().unwrap().len(), requests, "{ago}");
    }
}

/// One request is for all soccer of a day. The page of one match must not take the backup from another.
#[tokio::test]
async fn an_open_page_also_gets_the_backup_for_the_other_favorites() {
    let t = Two::new().await;
    let mut e = (*t.server.state.store.event("espn:77").await.unwrap()).clone();
    e.id = "espn:78".into();
    e.league = "soccer/esp.1".into();
    e.home.as_mut().unwrap().id = "soccer:83".into();
    e.away.as_mut().unwrap().id = "soccer:86".into();
    t.server.put(e).await;
    let body =
        json!({"kind": "team", "id": CHELSEA, "name": "Chelsea", "sport": "soccer", "on": true});
    t.server.call("PUT", "/api/v1/follow", Some(body)).await;
    t.other("live", "Second half", ("2", "1"));
    t.server.get("/api/v1/event?id=espn:78").await;
    let e = t.server.state.store.event("espn:77").await.unwrap();
    assert_eq!(
        (e.status, e.home.as_ref().unwrap().score.as_str()),
        (Status::Live, "2")
    );
}

/// Changes the time of all kept answers.
async fn make_old(s: &Server, hours: i64) {
    let sql = "UPDATE kv SET value = json_set(value, '$.at', json_extract(value, '$.at') - ?) WHERE key LIKE 'cache:%'";
    let q = sqlx::query(sql).bind(hours * 3_600_000);
    q.execute(&s.state.store.db).await.unwrap();
}

#[tokio::test]
async fn a_source_error_does_not_replace_a_good_answer() {
    let bad = Arc::new(Mutex::new(String::new()));
    let b = bad.clone();
    let s = Server::with_sources(move |url| {
        let bad = b.lock().unwrap().clone();
        if !bad.is_empty() && url.contains(&bad) {
            return (500, vec![]);
        }
        let v = match url {
            u if u.contains("/standings") => json!({"standings": {"entries": [{"team": {"id": "363"}, "stats": [{"name": "points", "displayValue": "23"}]}]}}),
            u if u.contains("/roster") => json!({"athletes": [{"displayName": "Palmer", "statistics": {"splits": {"categories": [{"stats": [{"name": "totalGoals", "displayValue": "6"}]}]}}}]}),
            u if u.contains("/summary") => json!({"gameInfo": {"attendance": 12345}}),
            _ => return (404, vec![]),
        };
        (200, v.to_string().into_bytes())
    })
    .await;
    let mut e = game(
        "espn:1",
        (CHELSEA, "1"),
        ("soccer:359", "0"),
        Status::Finished,
    );
    e.start = now() - 5 * 3_600_000;
    s.put(e.clone()).await;
    let stats = format!("/api/v1/team/stats?id={CHELSEA}");
    // Without a kept answer, one half is better than nothing.
    *bad.lock().unwrap() = "/roster".into();
    let v = s.get(&stats).await;
    assert_eq!(
        (v["groups"].as_array().unwrap().len(), &v["leaders"]),
        (1, &json!([]))
    );
    *bad.lock().unwrap() = String::new();
    s.state.fetch.no_pause().await;
    s.state.pages.clear();
    make_old(&s, 4).await;
    assert_eq!(s.get(&stats).await["leaders"].as_array().unwrap().len(), 1);
    *bad.lock().unwrap() = "/roster".into();
    make_old(&s, 4).await;
    assert_eq!(s.get(&stats).await["leaders"].as_array().unwrap().len(), 1);

    // The statistics of a match that was read soon after its end stay on the next day.
    *bad.lock().unwrap() = String::new();
    s.state.fetch.no_pause().await;
    s.state.pages.clear();
    let first = s.get("/api/v1/details?id=espn:1").await;
    assert!(first["details"].is_object());
    e.start -= 2 * 86_400_000;
    s.put(e).await;
    make_old(&s, 48).await;
    *bad.lock().unwrap() = "/summary".into();
    assert_eq!(s.get("/api/v1/details?id=espn:1").await, first);
}

/// One season has an error: the page shows the last one, but only for a short time.
#[tokio::test]
async fn the_playoffs_with_an_error() {
    let bad = Arc::new(Mutex::new(1));
    let b = bad.clone();
    let s = Server::with_sources(move |_| {
        let mut n = b.lock().unwrap();
        if *n > 0 {
            *n -= 1;
            return (404, vec![]);
        }
        let side = |which: &str, id: &str| json!({"homeAway": which, "score": "0", "team": {"id": id, "displayName": id}});
        let v = json!({"events": [{"id": "9", "date": "2025-04-20T18:00Z", "season": {"slug": "post-season"}, "competitions": [{"date": "2025-04-20T18:00Z",
            "competitors": [side("home", "1"), side("away", "2")], "status": {"type": {"name": "STATUS_FINAL", "state": "post", "completed": true}}}]}]});
        (200, v.to_string().into_bytes())
    })
    .await;
    let path = "/api/v1/playoffs?id=hockey/nhl";
    let v = s.get(path).await;
    assert_eq!(v["year"], 2025);
    // Later, all fails: the kept answer stays.
    *bad.lock().unwrap() = 99;
    make_old(&s, 1).await;
    assert_eq!(s.get(path).await, v);
    assert!(*bad.lock().unwrap() < 99, "it was old after 1 hour");
    assert_eq!(
        s.call("GET", "/api/v1/playoffs?id=basketball/nba", None)
            .await
            .0,
        StatusCode::BAD_GATEWAY
    );
}

#[tokio::test]
async fn an_american_team_and_a_golf_player() {
    let s = Server::with_sources(|url| {
        if !url.contains("/basketball/nba/teams/13/statistics?seasontype=2") {
            return (404, vec![]);
        }
        let v = json!({"results": {"stats": {"categories": [{"name": "offensive", "stats": [{"name": "avgPoints", "displayValue": "116.7"}]}]}}});
        (200, v.to_string().into_bytes())
    })
    .await;
    // The team is only in the list of teams: it has no match in the calendar.
    let team = crate::model::Team {
        id: "basketball/nba:13".into(),
        name: "Lakers".into(),
        sport: "basketball".into(),
        league: "basketball/nba".into(),
        ..Default::default()
    };
    s.state.store.add_teams(vec![team]).await.unwrap();
    let v = s.get("/api/v1/team?id=basketball/nba:13").await;
    assert_eq!(
        (&v["leagues"], &v["stats"]),
        (&json!(["basketball/nba"]), &json!(true))
    );
    let v = s.get("/api/v1/team/stats?id=basketball/nba:13").await;
    assert_eq!(
        v["groups"][0]["rows"][0],
        json!({"name": "Points per game", "value": "116.7"})
    );
    assert_eq!(v["leaders"], json!([]));

    // A favorite that is not in the calendar still has its page.
    let body =
        json!({"kind": "team", "id": "golf:1", "name": "Player", "sport": "golf", "on": true});
    s.call("PUT", "/api/v1/follow", Some(body)).await;
    let v = s.get("/api/v1/team?id=golf:1").await;
    assert_eq!(
        (&v["team"]["name"], &v["leagues"], &v["stats"]),
        (&json!("Player"), &json!([]), &json!(false))
    );

    // Golf has statistics for all players together, not for one.
    let mut e = game("espn:5", ("golf:1", ""), ("golf:2", ""), Status::Scheduled);
    e.league = "golf/pga".into();
    e.start += 86_400_000;
    s.put(e).await;
    let v = s.get("/api/v1/team?id=golf:1").await;
    assert_eq!(
        (&v["leagues"], &v["stats"]),
        (&json!(["golf/pga"]), &json!(false))
    );
}

/// The page of the Kraken had only the Western Conference.
#[tokio::test]
async fn an_american_team_has_all_tables_of_its_league() {
    let s = Server::with_sources(|url| {
        if !url.ends_with("hockey/nhl/standings?level=3") {
            return (404, vec![]);
        }
        let table = |name: &str, id: &str| json!({"name": name, "standings": {"entries": [{"team": {"id": id, "displayName": id}, "stats": [{"abbreviation": "PTS", "displayValue": id}]}]}});
        let v = json!({"children": [{"name": "East", "children": [table("Atlantic", "50")]}, {"name": "West", "children": [table("Central", "40"), table("Pacific", "30")]}]});
        (200, v.to_string().into_bytes())
    })
    .await;
    let mut e = game(
        "espn:1",
        ("hockey/nhl:30", ""),
        ("hockey/nhl:50", ""),
        Status::Scheduled,
    );
    e.league = "hockey/nhl".into();
    e.start += 86_400_000;
    s.put(e).await;
    let v = s.get("/api/v1/team/tables?id=hockey/nhl:30").await;
    let names = |view: &str| -> Vec<String> {
        let all = v["leagues"][0]["tables"].as_array().unwrap().iter();
        all.filter(|t| t["view"] == view)
            .map(|t| t["name"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(names("Conference"), ["West", "East"]);
    assert_eq!(names("Division"), ["Pacific", "Atlantic", "Central"]);
    assert_eq!(names("Overall"), ["NHL"]);
}

#[tokio::test]
async fn a_match_has_the_tables_of_its_two_teams() {
    let s = Server::with_sources(|url| {
        if !url.contains("standings") {
            return (404, vec![]);
        }
        let table = |name: &str, ids: [&str; 2]| json!({"name": name, "standings": {"entries": ids.map(|id| json!({"team": {"id": id, "displayName": id}, "stats": [{"abbreviation": "PTS", "displayValue": "1"}, {"abbreviation": "P", "displayValue": "1"}]}))}});
        let v = if url.contains("hockey") {
            json!({"children": [{"name": "East", "children": [table("Atlantic", ["1", "2"])]}, {"name": "West", "children": [table("Central", ["3", "4"]), table("Pacific", ["5", "6"])]}]})
        } else {
            json!({"children": [table("Group A", ["1", "2"]), table("Group B", ["3", "4"])]})
        };
        (200, v.to_string().into_bytes())
    })
    .await;
    for (id, league, home, away) in [
        ("espn:1", "soccer/uefa.champions", "soccer:3", "soccer:4"),
        ("espn:2", "hockey/nhl", "hockey/nhl:1", "hockey/nhl:5"),
        ("espn:3", "soccer/eng.fa", "soccer:3", "soccer:4"),
    ] {
        let mut e = game(id, (home, ""), (away, ""), Status::Scheduled);
        e.league = league.into();
        e.start += 86_400_000;
        s.put(e).await;
    }
    let names = async |id: &str| -> Vec<String> {
        let v = s.get(&format!("/api/v1/event/tables?id={id}")).await;
        let all = v["tables"].as_array().unwrap().iter();
        all.map(|t| t["name"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(names("espn:1").await, ["Group B"]);
    assert_eq!(
        names("espn:2").await,
        ["East", "West", "Atlantic", "Pacific", "NHL"]
    );
    assert!(names("espn:3").await.is_empty(), "a cup without groups");
    let (status, _) = s.call("GET", "/api/v1/event/tables?id=no", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_backup_shows_only_the_table_of_the_team() {
    let s = Server::with_sources(|url| {
        if !url.contains("api-web.nhle.com") {
            return (500, vec![]);
        }
        let team = |d: &str, n: &str| json!({"divisionName": d, "teamName": {"default": n}, "points": 9});
        let v = json!({"standings": [team("Pacific", "Seattle Kraken"), team("Atlantic", "Boston Bruins")]});
        (200, v.to_string().into_bytes())
    })
    .await;
    let mut e = game(
        "espn:1",
        ("hockey/nhl:30", ""),
        ("hockey/nhl:50", ""),
        Status::Scheduled,
    );
    e.league = "hockey/nhl".into();
    e.start += 86_400_000;
    e.home.as_mut().unwrap().name = "Seattle Kraken".into();
    e.away.as_mut().unwrap().name = "Boston Bruins".into();
    s.put(e).await;
    let v = s.get("/api/v1/team/tables?id=hockey/nhl:30").await;
    let tables = v["leagues"][0]["tables"].as_array().unwrap();
    assert_eq!(v["leagues"][0]["source"], "NHL");
    assert_eq!((tables.len(), &tables[0]["name"]), (1, &json!("Pacific")));
}

/// The new season has no games yet, so the page shows the last one.
#[tokio::test]
async fn the_playoffs_before_the_calendar_is_ready() {
    let log = Log::default();
    let l = log.clone();
    let s = Server::with_sources(move |url| {
        l.lock().unwrap().push(url.to_owned());
        // The first season is empty, with 3 months.
        if l.lock().unwrap().len() <= 3 {
            return (200, b"{\"events\": []}".to_vec());
        }
        let side = |which: &str, id: &str| json!({"homeAway": which, "score": "0", "team": {"id": id, "displayName": id}});
        let v = json!({"events": [{"id": "9", "date": "2025-04-20T18:00Z", "season": {"slug": "post-season"}, "competitions": [{"date": "2025-04-20T18:00Z",
            "competitors": [side("home", "1"), side("away", "2")], "status": {"type": {"name": "STATUS_FINAL", "state": "post", "completed": true}}}]}]});
        (200, v.to_string().into_bytes())
    })
    .await;
    let v = s.get("/api/v1/playoffs?id=hockey/nhl").await;
    assert_eq!(
        (&v["year"], &v["rounds"][0]["name"]),
        (&json!(2025), &json!("Playoffs"))
    );
    assert_eq!(v["rounds"][0]["series"].as_array().unwrap().len(), 1);
    // The second page uses the kept answer.
    let n = log.lock().unwrap().len();
    s.get("/api/v1/playoffs?id=hockey/nhl").await;
    assert_eq!(log.lock().unwrap().len(), n);
}

#[tokio::test]
async fn the_page_of_a_team_has_its_competitions_tables_and_statistics() {
    let down = Arc::new(Mutex::new(false));
    let d = down.clone();
    let s = Server::with_sources(move |url| {
        if *d.lock().unwrap() {
            return (500, vec![]);
        }
        let entry = |id: &str| json!({"team": {"id": id, "displayName": "T"}, "stats": [{"name": "points", "abbreviation": "P", "displayValue": "23"}]});
        let table = |name: &str, ids: [&str; 2]| json!({"name": name, "standings": {"entries": ids.map(entry)}});
        let v = match url {
            u if u.contains("eng.1/standings") => table("League", ["363", "359"]),
            u if u.contains("uefa.champions/standings") => json!({"children": [table("Group A", ["1", "2"]), table("Group B", ["363", "3"])]}),
            u if u.contains("/roster") => json!({"athletes": [{"displayName": "Palmer", "statistics": {"splits": {"categories": [{"stats": [{"name": "totalGoals", "displayValue": "6"}]}]}}}]}),
            _ => return (404, vec![]),
        };
        (200, v.to_string().into_bytes())
    })
    .await;
    for (i, league) in [
        "soccer/uefa.champions",
        "soccer/eng.1",
        "soccer/eng.1",
        "soccer/eng.fa",
    ]
    .iter()
    .enumerate()
    {
        let mut e = game(
            &format!("espn:{i}"),
            (CHELSEA, ""),
            ("soccer:359", ""),
            Status::Scheduled,
        );
        e.league = (*league).into();
        e.start += 86_400_000;
        s.put(e).await;
    }
    let v = s.get(&format!("/api/v1/team?id={CHELSEA}")).await;
    assert_eq!(
        v["leagues"][0], "soccer/eng.1",
        "the one with the most matches"
    );
    assert_eq!(v["leagues"].as_array().unwrap().len(), 3);
    assert_eq!((&v["standings"], &v["stats"]), (&json!(true), &json!(true)));

    let tables = format!("/api/v1/team/tables?id={CHELSEA}");
    let stats = format!("/api/v1/team/stats?id={CHELSEA}");
    *down.lock().unwrap() = true;
    assert_eq!(
        s.call("GET", &tables, None).await.0,
        StatusCode::BAD_GATEWAY
    );
    assert_eq!(s.call("GET", &stats, None).await.0, StatusCode::BAD_GATEWAY);
    *down.lock().unwrap() = false;
    s.state.fetch.no_pause().await;
    s.state.pages.clear();

    let v = s.get(&tables).await;
    let found: Vec<_> = v["leagues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| {
            (
                &l["league"],
                l["tables"].as_array().unwrap().len(),
                &l["tables"][0]["name"],
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            (&json!("soccer/eng.1"), 1, &json!("League")),
            (&json!("soccer/uefa.champions"), 1, &json!("Group B"))
        ]
    );
    let v = s.get(&stats).await;
    assert_eq!(
        (&v["league"], &v["groups"][0]["rows"][0]["value"]),
        (&json!("soccer/eng.1"), &json!("23"))
    );
    assert_eq!(v["leaders"][0]["rows"][0]["name"], "Palmer");
    // A team that nobody knows
    assert_eq!(
        s.get("/api/v1/team/tables?id=x").await["leagues"],
        json!([])
    );
    assert_eq!(s.get("/api/v1/team/stats?id=x").await["groups"], json!([]));
}

#[tokio::test]
async fn the_playoffs_have_the_scores_of_the_calendar() {
    let s = Server::with_sources(|url| {
        if !url.contains("football/nfl/scoreboard") {
            return (404, vec![]);
        }
        let side = |which: &str, id: &str| json!({"homeAway": which, "score": "0", "team": {"id": id, "displayName": id}});
        let at = "2027-01-10T18:00Z";
        let g = |id: &str| json!({"id": id, "date": at, "season": {"slug": "post-season"}, "competitions": [{"date": at,
            "competitors": [side("home", "1"), side("away", "2")], "notes": [{"headline": format!("Round {id}")}],
            "status": {"type": {"name": "STATUS_SCHEDULED", "state": "pre"}}}]});
        (200, json!({"events": [g("7"), g("8")]}).to_string().into_bytes())
    })
    .await;
    let mut e = game(
        "espn:7",
        ("football/nfl:1", "21"),
        ("football/nfl:2", "3"),
        Status::Finished,
    );
    e.league = "football/nfl".into();
    e.home.as_mut().unwrap().winner = true;
    s.put(e).await;
    let v = s.get("/api/v1/playoffs?id=football/nfl").await;
    let all = v["rounds"].as_array().unwrap();
    let series = |id: &str| {
        all.iter()
            .find(|r| r["name"] == format!("Round {id}"))
            .unwrap()["series"][0]
            .clone()
    };
    assert_eq!(
        (
            &series("7")["wins"],
            &series("7")["games"][0]["home"]["score"]
        ),
        (&json!([1, 0]), &json!("21"))
    );
    assert_eq!(series("8")["games"][0]["id"], "", "no page");
    assert_eq!(
        s.get("/api/v1/playoffs?id=soccer/eng.1").await["rounds"],
        json!([])
    );
    assert_eq!(
        s.call("GET", "/api/v1/playoffs?id=no", None).await.0,
        StatusCode::NOT_FOUND
    );
}

/// Real samples for the calendars, and an empty answer for the rest.
fn sources(url: &str) -> (u16, Vec<u8>) {
    let file = match url {
        u if u.contains("soccer/eng.1/scoreboard") => "espn_soccer.json",
        u if u.contains("racing/f1/scoreboard") => "espn_f1.json",
        u if u.contains("golf/pga/scoreboard") => "espn_golf_future.json",
        u if u.contains("events?seasonYear=") => "motogp_events.json",
        u if u.contains("_db/f2/") => "calendar_fe.json",
        u if u.contains("eventsseason.php?id=4413") => "sportsdb_wec.json",
        u if u.contains("sportstimes") => return (404, vec![]),
        _ => return (200, b"{}".to_vec()),
    };
    (200, sample(file))
}

/// Runs the calendar jobs until there is none. Returns their number.
async fn run_all(s: &Server, now: i64) -> usize {
    for n in 0..1000 {
        if !s.state.sched.calendar(now).await.unwrap() {
            return n;
        }
    }
    panic!("the calendar jobs never end");
}

#[tokio::test]
async fn each_calendar_is_read_once_and_then_there_is_no_work() {
    let log = Log::default();
    let l = log.clone();
    let s = Server::with_sources(move |url| {
        l.lock().unwrap().push(url.to_owned());
        sources(url)
    })
    .await;
    let t = now();
    assert!(run_all(&s, t).await > 60);
    let first = log.lock().unwrap().len();
    assert!(first < 400, "{first} requests for the first load");
    let all = s.get("/api/v1/sources").await;
    assert!(all["events"].as_i64().unwrap() > 20);
    for h in all["hosts"].as_array().unwrap() {
        assert!(h["today"].as_i64() < h["per_day"].as_i64(), "{h}");
    }

    // One hour later, only files that are missing are asked again.
    log.lock().unwrap().clear();
    run_all(&s, t + 3_700_000).await;
    let again = log.lock().unwrap().clone();
    assert!(again.iter().all(|u| u.contains("sportstimes")), "{again:?}");
}

#[tokio::test]
async fn a_source_that_fails_gets_a_pause_and_loses_no_calendar() {
    let espn = Arc::new(Mutex::new(0));
    let n = espn.clone();
    let s = Server::with_sources(move |url| {
        if url.contains("site.api.espn.com") {
            *n.lock().unwrap() += 1;
            return (429, vec![]);
        }
        sources(url)
    })
    .await;
    run_all(&s, now()).await;
    assert_eq!(
        *espn.lock().unwrap(),
        1,
        "no second request after a refusal"
    );
    let sql =
        "SELECT count(*) FROM kv WHERE key LIKE 'at:cal:soccer/%' OR key LIKE 'at:cal:football/%'";
    let done: i64 = sqlx::query_scalar(sql)
        .fetch_one(&s.state.store.db)
        .await
        .unwrap();
    assert!(done <= 1, "{done} calendars lost their turn");
}

#[tokio::test]
async fn details_and_tables_come_from_the_cache_the_second_time() {
    let log = Log::default();
    let l = log.clone();
    let s = Server::with_sources(move |url| {
        l.lock().unwrap().push(url.to_owned());
        let file = if url.contains("/summary") {
            "espn_summary_soccer.json"
        } else {
            "espn_table.json"
        };
        (200, sample(file))
    })
    .await;
    s.put(game(
        "espn:1",
        (CHELSEA, "1"),
        ("soccer:1", "0"),
        Status::Finished,
    ))
    .await;
    for _ in 0..2 {
        let d = s.get("/api/v1/details?id=espn:1").await;
        assert_eq!(
            d["details"]["lineups"][0]["starters"]
                .as_array()
                .unwrap()
                .len(),
            11
        );
        let t = s.get("/api/v1/league?id=soccer/eng.1").await;
        assert_eq!(t["tables"][0]["rows"][0]["name"], "Arsenal");
        assert_eq!(t["events"][0]["id"], "espn:1");
    }
    assert_eq!(log.lock().unwrap().len(), 2);
    assert_eq!(
        s.call("GET", "/api/v1/details?id=no", None).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        s.call("GET", "/api/v1/league?id=no", None).await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn the_statistics_of_a_league_are_read_once() {
    let log = Log::default();
    let l = log.clone();
    let s = Server::with_sources(move |url| {
        l.lock().unwrap().push(url.to_owned());
        let list = json!([{"name": "goals", "displayName": "Goals", "leaders": [
            {"value": 32.0, "displayValue": "32", "athlete": {"displayName": "Player"}, "team": {"id": "6", "displayName": "Team"}}]}]);
        (200, json!({"leaders": {"categories": list}}).to_string().into_bytes())
    })
    .await;
    for _ in 0..2 {
        let v = s.get("/api/v1/leaders?id=hockey/nhl").await;
        assert_eq!(v["leaders"][0]["rows"][0]["value"], "32");
        assert_eq!(v["leaders"][0]["rows"][0]["id"], "hockey/nhl:6");
    }
    // These have no statistics, so nobody asks.
    let none = s.get("/api/v1/leaders?id=tennis/atp").await;
    assert_eq!(none["leaders"], json!([]));
    let log = log.lock().unwrap().clone();
    assert_eq!(log.len(), 1);
    assert!(log[0].ends_with("/v3/sports/hockey/nhl/leaders?limit=10"));
    let unknown = s.call("GET", "/api/v1/leaders?id=no", None).await.0;
    assert_eq!(unknown, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_page_without_details_when_the_source_fails() {
    let s = Server::with_sources(|_| (500, vec![])).await;
    s.put(game(
        "espn:1",
        (CHELSEA, "1"),
        ("soccer:1", "0"),
        Status::Finished,
    ))
    .await;
    assert_eq!(
        s.call("GET", "/api/v1/details?id=espn:1", None).await.0,
        StatusCode::BAD_GATEWAY
    );
    // The table is only a part of its page.
    assert_eq!(
        s.get("/api/v1/league?id=soccer/eng.1").await["tables"],
        json!([])
    );
}

#[tokio::test]
async fn a_logo_is_read_once_and_a_missing_one_also() {
    let n = Arc::new(Mutex::new(0));
    let count = n.clone();
    let s = Server::with_sources(move |url| {
        *count.lock().unwrap() += 1;
        if url.contains("363") && !url.contains("dark") {
            (200, b"\x89PNG....".to_vec())
        } else {
            (404, vec![])
        }
    })
    .await;
    let logo =
        |id: &str| format!("/logo?dark=1&u=https://a.espncdn.com/i/teamlogos/soccer/500/{id}.png");
    for _ in 0..2 {
        // No dark version, so the normal one
        assert_eq!(s.call("GET", &logo("363"), None).await.0, StatusCode::OK);
        assert_eq!(
            s.call("GET", &logo("1"), None).await.0,
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(*n.lock().unwrap(), 4);
    let other = "/logo?u=http://127.0.0.1/x.png";
    assert_eq!(s.call("GET", other, None).await.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_short_error_does_not_give_the_wrong_logo() {
    let s = Server::with_sources(|url| {
        if url.contains("dark") {
            (500, vec![])
        } else {
            (200, b"\x89PNG....".to_vec())
        }
    })
    .await;
    let url = "/logo?dark=1&u=https://a.espncdn.com/i/leaguelogos/soccer/500/23.png";
    assert_eq!(s.call("GET", url, None).await.0, StatusCode::BAD_GATEWAY);
}

#[tokio::test]
async fn a_damaged_file_is_asked_for_again_in_full() {
    let good = Arc::new(Mutex::new(false));
    let state = good.clone();
    let s = Server::with_sources(move |_| {
        let ok = *state.lock().unwrap();
        (
            200,
            if ok {
                b"{}".to_vec()
            } else {
                b"<html>".to_vec()
            },
        )
    })
    .await;
    let url = "https://raw.githubusercontent.com/x.json";
    let tags = async || {
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM kv WHERE key LIKE 'etag:%'")
            .fetch_one(&s.state.store.db)
            .await
            .unwrap()
    };
    assert!(s.state.fetch.json_if_new(url).await.is_err());
    assert_eq!(tags().await, 0);
    *good.lock().unwrap() = true;
    assert!(s.state.fetch.json_if_new(url).await.is_err(), "a pause");
    s.state.fetch.no_pause().await;
    s.state.pages.clear();
    assert!(s.state.fetch.json_if_new(url).await.unwrap().is_some());
    assert_eq!(tags().await, 1);
}

#[tokio::test]
async fn a_known_team_keeps_its_logo_and_is_found() {
    let s = Server::new().await;
    let team = |logo: &str| crate::model::Team {
        id: CHELSEA.into(),
        name: "Chelsea".into(),
        logo: logo.into(),
        sport: "soccer".into(),
        league: "soccer/eng.1".into(),
        ..Default::default()
    };
    for logo in ["x.png", ""] {
        s.state.store.add_teams(vec![team(logo)]).await.unwrap();
    }
    let found = s.get("/api/v1/search?q=chel").await;
    assert_eq!(found["teams"][0]["logo"], "x.png");
    let body = json!({ "on": true, "kind": "team", "id": CHELSEA, "name": "?" });
    let me = s.call("PUT", "/api/v1/follow", Some(body)).await.1;
    let follows = me["follows"].as_array().unwrap();
    let f = follows.iter().find(|f| f["id"] == CHELSEA).unwrap();
    assert_eq!(
        (&f["name"], &f["logo"]),
        (&json!("Chelsea"), &json!("x.png"))
    );
}

#[tokio::test]
async fn many_requests_for_one_logo_ask_the_source_once() {
    let n = Arc::new(Mutex::new(0));
    let count = n.clone();
    let s = Server::with_sources(move |_| {
        *count.lock().unwrap() += 1;
        (200, b"\x89PNG....".to_vec())
    })
    .await;
    let url = "/logo?u=https://a.espncdn.com/i/leaguelogos/soccer/500/23.png";
    let (a, b, c) = tokio::join!(
        s.call("GET", url, None),
        s.call("GET", url, None),
        s.call("GET", url, None)
    );
    assert!([a.0, b.0, c.0].iter().all(|s| *s == StatusCode::OK));
    assert_eq!(*n.lock().unwrap(), 1);
}

#[tokio::test]
async fn the_web_app_is_served_with_safe_headers() {
    let s = Server::new().await;
    for path in [
        "/",
        "/app.js",
        "/view.js",
        "/style.css",
        "/icon.svg",
        "/healthz",
    ] {
        let req = Request::get(path).body(Body::empty()).unwrap();
        let res = router(s.state.clone()).oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK, "{path}");
        assert!(
            res.headers()["content-security-policy"]
                .to_str()
                .unwrap()
                .contains("'self'")
        );
        assert_eq!(res.headers()["x-content-type-options"], "nosniff");
    }
}

#[tokio::test]
async fn the_android_app_is_offered_with_its_build_information() {
    let s = Server::new().await;
    let apk = || async {
        let req = Request::get("/keascore.apk").header("accept-encoding", "gzip");
        router(s.state.clone())
            .oneshot(req.body(Body::empty()).unwrap())
            .await
            .unwrap()
    };
    assert_eq!(
        s.call("GET", "/api/v1/android", None).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(apk().await.status(), StatusCode::NOT_FOUND);

    // Put there while the server runs
    let dir = &s.state.config.apk_dir;
    std::fs::create_dir(dir).unwrap();
    std::fs::write(dir.join("keascore.apk"), vec![b'a'; 5000]).unwrap();
    let release = json!({
        "version_code": 32, "version_name": "0.1.32", "commit": "abc1234",
        "built_at": "2026-12-24T10:00:00+00:00", "size": 5000, "sha256": "00ff",
    });
    std::fs::write(dir.join("keascore.json"), release.to_string()).unwrap();
    assert_eq!(s.get("/api/v1/android").await, release);
    let res = apk().await;
    let h = res.headers();
    assert_eq!(h["content-type"], "application/vnd.android.package-archive");
    assert_eq!(
        (&h["content-length"], &h["cache-control"]),
        (&"5000".parse().unwrap(), &"no-cache".parse().unwrap())
    );
    assert!(!h.contains_key("content-encoding"), "not compressed again");

    std::fs::write(dir.join("keascore.json"), "{").unwrap();
    assert_eq!(
        s.call("GET", "/api/v1/android", None).await.0,
        StatusCode::INTERNAL_SERVER_ERROR
    );
}

#[tokio::test]
async fn old_events_go_without_a_restart() {
    let s = Server::new().await;
    s.put(game(
        "espn:1",
        (CHELSEA, "1"),
        ("soccer:1", "0"),
        Status::Finished,
    ))
    .await;
    s.state.sched.clean(now()).await.unwrap();
    assert!(s.state.store.event("espn:1").await.is_some());
    s.state.sched.clean(now() + 121 * 86_400_000).await.unwrap();
    assert!(s.state.store.event("espn:1").await.is_none());
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM events")
        .fetch_one(&s.state.store.db)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[tokio::test]
async fn one_setting_does_not_change_the_others() {
    let s = Server::new().await;
    s.call(
        "PUT",
        "/api/v1/settings",
        Some(json!({"reminder_minutes": 60})),
    )
    .await;
    let (_, me) = s
        .call("PUT", "/api/v1/settings", Some(json!({"score": false})))
        .await;
    assert_eq!(
        (
            &me["settings"]["reminder_minutes"],
            &me["settings"]["score"]
        ),
        (&json!(60), &json!(false))
    );
    let (status, _) = s
        .call("PUT", "/api/v1/settings", Some(json!({"score": "x"})))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn team_and_event_pages() {
    let s = Server::new().await;
    s.put(game(
        "espn:1",
        (CHELSEA, "1"),
        ("soccer:1", "0"),
        Status::Live,
    ))
    .await;
    let race = |id: &str, name: &str| Event {
        id: id.into(),
        league: "racing/f1".into(),
        sport: "motorsport".into(),
        group: "Monaco".into(),
        name: name.into(),
        start: now(),
        ..Default::default()
    };
    s.put(race("espn:2", "Qualifying")).await;
    s.put(race("espn:3", "Race")).await;
    let t = s.get(&format!("/api/v1/team?id={CHELSEA}")).await;
    assert_eq!(
        (&t["team"]["sport"], &t["events"][0]["id"]),
        (&json!("soccer"), &json!("espn:1"))
    );
    assert_eq!(
        s.call("GET", "/api/v1/team?id=soccer:0", None).await.0,
        StatusCode::NOT_FOUND
    );
    let e = s.get("/api/v1/event?id=espn:3").await;
    assert_eq!(e["weekend"].as_array().unwrap().len(), 2);
    assert!(
        s.get("/api/v1/leagues").await["leagues"]
            .as_array()
            .unwrap()
            .len()
            > 60
    );
}

#[tokio::test]
async fn a_favorite_without_the_bell_stays_in_the_list() {
    let s = Server::new().await;
    s.put(game(
        "espn:1",
        (CHELSEA, "1"),
        ("soccer:1", "0"),
        Status::Live,
    ))
    .await;
    for (kind, id) in [("team", CHELSEA), ("league", "golf/eur")] {
        let body = json!({"on": true, "kind": kind, "id": id, "notify": false});
        let (status, me) = s.call("PUT", "/api/v1/follow", Some(body)).await;
        assert_eq!(status, StatusCode::OK);
        let f = me["follows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["id"] == id)
            .unwrap();
        assert_eq!(f["notify"], false);
    }
    // The phone still gets its events, and knows that the bell is off.
    let sync = s.get("/api/v1/sync").await;
    assert_eq!(sync["events"][0]["id"], "espn:1");
    let f = sync["follows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == CHELSEA)
        .unwrap();
    assert_eq!(f["notify"], false);
}

#[tokio::test]
async fn the_bell_of_one_match_is_no_favorite() {
    let s = Server::new().await;
    s.put(game(
        "espn:1",
        ("soccer:2", "1"),
        ("soccer:1", "0"),
        Status::Live,
    ))
    .await;
    let body =
        |id: &str, on: bool| Some(json!({"on": on, "kind": "event", "id": id, "notify": true}));
    let (_, me) = s.call("PUT", "/api/v1/follow", body("espn:1", true)).await;
    let bell = |me: &Value| {
        me["follows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["kind"] == "event")
    };
    assert!(bell(&me));
    let sync = s.get("/api/v1/sync").await;
    let is_there = |v: &Value| {
        v["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["id"] == "espn:1")
    };
    let league = s
        .state
        .store
        .read()
        .await
        .follows
        .iter()
        .any(|f| f.id == "soccer/eng.1");
    assert_eq!(is_there(&sync), league);
    assert_eq!(
        s.call("PUT", "/api/v1/follow", body("no", true)).await.0,
        StatusCode::NOT_FOUND
    );
    let (_, me) = s.call("PUT", "/api/v1/follow", body("espn:1", false)).await;
    assert!(!bell(&me));

    // It goes with its event.
    s.call("PUT", "/api/v1/follow", body("espn:1", true)).await;
    s.state.sched.clean(now() + 121 * 86_400_000).await.unwrap();
    assert!(!bell(&s.get("/api/v1/me").await));
    let sql = "SELECT count(*) FROM follows WHERE data LIKE '%event%'";
    let n: i64 = sqlx::query_scalar(sql)
        .fetch_one(&s.state.store.db)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[tokio::test]
async fn the_bell_of_a_match_goes_with_its_last_favorite() {
    let s = Server::new().await;
    s.put(game(
        "espn:1",
        ("soccer:901", "1"),
        ("soccer:902", "0"),
        Status::Live,
    ))
    .await;
    let follow = |on: bool, kind: &str, id: &str| {
        s.call(
            "PUT",
            "/api/v1/follow",
            Some(json!({"on": on, "kind": kind, "id": id, "notify": false})),
        )
    };
    let bells = |me: Value| {
        me["follows"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["kind"] == "event")
            .count()
    };
    follow(false, "league", "soccer/eng.1").await;
    follow(true, "team", "soccer:901").await;
    follow(true, "team", "soccer:902").await;
    assert_eq!(bells(follow(true, "event", "espn:1").await.1), 1);
    assert_eq!(
        bells(follow(false, "team", "soccer:901").await.1),
        1,
        "the other team is a favorite"
    );
    assert_eq!(bells(follow(false, "team", "soccer:902").await.1), 0);
    let sql = "SELECT count(*) FROM follows WHERE id = 'espn:1'";
    let n: i64 = sqlx::query_scalar(sql)
        .fetch_one(&s.state.store.db)
        .await
        .unwrap();
    assert_eq!(n, 0);
    let (status, _) = s
        .call(
            "PUT",
            "/api/v1/follow",
            Some(json!({"on": true, "kind": "x", "id": "1"})),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_failed_page_is_not_asked_for_each_time() {
    let log = Log::default();
    let l = log.clone();
    let s = Server::with_sources(move |url| {
        l.lock().unwrap().push(url.to_owned());
        (404, vec![])
    })
    .await;
    s.put(game(
        "espn:1",
        (CHELSEA, "1"),
        ("soccer:1", "0"),
        Status::Finished,
    ))
    .await;
    for _ in 0..5 {
        s.call("GET", "/api/v1/details?id=espn:1", None).await;
    }
    assert_eq!(log.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn two_clients_make_one_request() {
    let log = Log::default();
    let l = log.clone();
    let s = Server::with_sources(move |url| {
        l.lock().unwrap().push(url.to_owned());
        (200, sample("espn_summary_soccer.json"))
    })
    .await;
    s.put(game(
        "espn:1",
        (CHELSEA, "1"),
        ("soccer:1", "0"),
        Status::Finished,
    ))
    .await;
    let get = || s.call("GET", "/api/v1/details?id=espn:1", None);
    tokio::join!(get(), get(), get());
    assert_eq!(log.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_logo_that_is_missing_or_unreadable_is_asked_for_again_later() {
    let answer = Arc::new(Mutex::new((200, b"<html>busy</html>".to_vec())));
    let now = answer.clone();
    let s = Server::with_sources(move |_| now.lock().unwrap().clone()).await;
    let url = "/logo?u=https://a.espncdn.com/i/teamlogos/soccer/500/363.png";
    let status = async || s.call("GET", url, None).await.0;
    let age = |hours: u64| {
        let dir = s.state.config.data_dir.join("logos");
        let path = std::fs::read_dir(dir).unwrap().next().unwrap().unwrap();
        let file = std::fs::File::options().write(true).open(path.path());
        let then = std::time::SystemTime::now() - Duration::from_secs(hours * 3600);
        file.unwrap().set_modified(then).unwrap();
    };
    assert_eq!(status().await, StatusCode::NOT_FOUND);
    *answer.lock().unwrap() = (404, vec![]);
    age(2);
    assert_eq!(status().await, StatusCode::NOT_FOUND);
    *answer.lock().unwrap() = (200, b"\x89PNG....".to_vec());
    age(6 * 24);
    assert_eq!(status().await, StatusCode::NOT_FOUND, "not each time");
    age(8 * 24);
    assert_eq!(status().await, StatusCode::OK);
    *answer.lock().unwrap() = (404, vec![]);
    age(1000);
    assert_eq!(status().await, StatusCode::OK, "a picture stays");
}

#[tokio::test]
async fn an_event_two_times_in_one_answer_is_news_once() {
    let s = Server::new().await;
    let g = |score| game("espn:1", (CHELSEA, score), ("soccer:1", "0"), Status::Live);
    s.put(g("0")).await;
    let twice = |a, b| s.state.store.upsert(vec![g(a), g(b)], now());
    assert_eq!(twice("1", "1").await.unwrap(), 1);
    let goals = async || {
        let inner = s.state.store.read().await;
        inner.moments.iter().filter(|m| m.kind == "score").count()
    };
    assert_eq!(goals().await, 1);
    // The second one has more: both goals are news, and the last state stays.
    assert_eq!(twice("2", "3").await.unwrap(), 1);
    assert_eq!(goals().await, 3);
    let e = s.state.store.event("espn:1").await.unwrap();
    assert_eq!(e.home.as_ref().unwrap().score, "3");
}

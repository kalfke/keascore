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

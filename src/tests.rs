//! The API against a real store, with no requests to the sources.

use std::time::Duration;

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
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().display().to_string();
        let config = Config::from_lookup(|n| match n {
            "KEASCORE_DATA_DIR" => Some(data.clone()),
            "KEASCORE_FETCH" => Some("false".into()),
            _ => None,
        });
        Self { state: AppState::new(config.unwrap()).await.unwrap(), _dir: dir }
    }

    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        let req = Request::builder().method(method).uri(path).header("content-type", "application/json");
        let body = body.map_or(Body::empty(), |b| Body::from(b.to_string()));
        let res = router(self.state.clone()).oneshot(req.body(body).unwrap()).await.unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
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
    chrono::Utc::now().timestamp_millis()
}

fn game(id: &str, home: (&str, &str), away: (&str, &str), status: Status) -> Event {
    let side = |(id, score): (&str, &str)| {
        Some(Side { id: id.into(), name: id.into(), score: score.into(), ..Default::default() })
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
    s.put(game("espn:1", (CHELSEA, ""), ("soccer:1", ""), Status::Scheduled)).await;
    s.put(game("espn:2", ("soccer:2", ""), ("soccer:1", ""), Status::Scheduled)).await;

    let first = s.get("/api/v1/sync").await;
    assert_eq!(first["full"], true);
    assert_eq!(first["events"].as_array().unwrap().len(), 1);
    assert_eq!(first["settings"]["reminder_minutes"], 30);

    let next = format!("/api/v1/sync?since={}&rev={}", first["seq"], first["rev"]);
    let nothing = s.get(&next).await;
    assert_eq!((nothing["full"].as_bool(), nothing["events"].as_array().unwrap().len()), (Some(false), 0));

    s.put(game("espn:1", (CHELSEA, "0"), ("soccer:1", "0"), Status::Live)).await;
    s.put(game("espn:1", (CHELSEA, "1"), ("soccer:1", "0"), Status::Live)).await;
    s.put(game("espn:2", ("soccer:2", "1"), ("soccer:1", "0"), Status::Live)).await;
    let news = s.get(&next).await;
    let kinds: Vec<_> = news["moments"].as_array().unwrap().iter().map(|m| m["kind"].clone()).collect();
    assert_eq!(kinds, ["start", "score"]);
    assert_eq!(news["events"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_change_of_the_settings_does_not_lose_a_goal() {
    let s = Server::new().await;
    s.put(game("espn:1", (CHELSEA, "0"), ("soccer:1", "0"), Status::Live)).await;
    let first = s.get("/api/v1/sync").await;
    s.put(game("espn:1", (CHELSEA, "1"), ("soccer:1", "0"), Status::Live)).await;
    assert_eq!(s.get("/api/v1/sync").await["moments"], json!([]));
    s.call("PUT", "/api/v1/settings", Some(json!({"end": false}))).await;
    let news = s.get(&format!("/api/v1/sync?since={}&rev={}", first["seq"], first["rev"])).await;
    assert_eq!((&news["full"], &news["moments"][0]["kind"]), (&json!(true), &json!("score")));
}

#[tokio::test]
async fn a_phone_gets_far_events_too() {
    let s = Server::new().await;
    let far = game("espn:1", (CHELSEA, ""), ("soccer:1", ""), Status::Scheduled);
    s.put(Event { start: now() + 200 * 86_400_000, ..far }).await;
    assert_eq!(s.get("/api/v1/sync").await["events"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_game_that_runs_past_midnight_is_on_the_new_day() {
    let s = Server::new().await;
    s.put(game("espn:1", (CHELSEA, "0"), ("soccer:1", "0"), Status::Live)).await;
    s.put(game("espn:2", (CHELSEA, "0"), ("soccer:1", "0"), Status::Finished)).await;
    let from = now() - 1000; // midnight; both started before it
    let v = s.get(&format!("/api/v1/day?from={from}&to={}&date=x", from + 86_400_000)).await;
    assert_eq!(v["events"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_followed_player_has_a_sport() {
    let s = Server::new().await;
    let mut e = game("espn:1", ("tennis:7", ""), ("tennis:8", ""), Status::Scheduled);
    (e.sport, e.league) = ("tennis".into(), "tennis/atp".into());
    s.put(e).await;
    let body = json!({"on": true, "kind": "team", "id": "tennis:7", "name": "x"});
    let (_, me) = s.call("PUT", "/api/v1/follow", Some(body)).await;
    let f = me["follows"].as_array().unwrap().iter().find(|f| f["id"] == "tennis:7").unwrap().clone();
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
    assert_eq!(s.state.store.event("motogp:x").await.unwrap().status, Status::Live);
    s.state.store.tick(now() + 4 * 3_600_000).await.unwrap();
    assert_eq!(s.state.store.event("motogp:x").await.unwrap().status, Status::Finished);
}

#[tokio::test]
async fn a_waiting_phone_gets_a_goal_at_once() {
    let s = Server::new().await;
    s.put(game("espn:1", (CHELSEA, "0"), ("soccer:1", "0"), Status::Live)).await;
    let first = s.get("/api/v1/sync").await;
    let path = format!("/api/v1/sync?since={}&rev={}&wait=20", first["seq"], first["rev"]);
    let goal = async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        s.put(game("espn:1", (CHELSEA, "1"), ("soccer:1", "0"), Status::Live)).await;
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
    let has = |me: &Value, id: &str| me["follows"].as_array().unwrap().iter().any(|f| f["id"] == id);
    assert!(has(&me, "golf/liv") && has(&me, CHELSEA));
    let (_, me) = s.call("PUT", "/api/v1/follow", Some(json!({"on": false, "kind": "team", "id": CHELSEA}))).await;
    assert!(!has(&me, CHELSEA));
    assert!(s.get("/api/v1/sync").await["rev"].as_i64().unwrap() > rev);

    let (status, _) = s.call("PUT", "/api/v1/follow", Some(json!({"on": true, "kind": "league", "id": "no"}))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, me) = s.call("PUT", "/api/v1/settings", Some(json!({"score": false}))).await;
    assert_eq!((me["settings"]["score"].as_bool(), me["settings"]["end"].as_bool()), (Some(false), Some(true)));
    let (status, _) = s.call("PUT", "/api/v1/settings", Some(json!({"reminder_minutes": 0}))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn all_is_there_after_a_restart() {
    let s = Server::new().await;
    s.put(game("espn:1", (CHELSEA, "0"), ("soccer:1", "0"), Status::Live)).await;
    s.put(game("espn:1", (CHELSEA, "1"), ("soccer:1", "0"), Status::Live)).await;
    let before = s.get("/api/v1/sync").await;
    let state = AppState::new((*s.state.config).clone()).await.unwrap();
    let again = Server { state, _dir: s._dir };
    let after = again.get("/api/v1/sync").await;
    assert_eq!((&before["seq"], &before["rev"], &before["events"]), (&after["seq"], &after["rev"], &after["events"]));
    let news = again.get(&format!("/api/v1/sync?since=1&rev={}", before["rev"])).await;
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
    for (date, n) in [("2027-01-20", 0), ("2027-01-21", 1), ("2027-01-24", 1), ("2027-01-25", 0)] {
        let v = s.get(&format!("/api/v1/day?from=0&to=1&date={date}&sport=golf")).await;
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
    assert_eq!(s.state.store.event("cal:x").await.unwrap().status, Status::Live);
    s.state.store.tick(now() + 4 * 3_600_000).await.unwrap();
    assert_eq!(s.state.store.event("cal:x").await.unwrap().status, Status::Finished);
}

#[tokio::test]
async fn search_finds_teams_players_and_leagues() {
    let s = Server::new().await;
    s.put(game("espn:1", (CHELSEA, ""), ("soccer:1", ""), Status::Scheduled)).await;
    let v = s.get("/api/v1/search?q=soccer:3").await;
    assert_eq!(v["teams"][0]["id"], CHELSEA);
    let v = s.get("/api/v1/search?q=dp%20world").await;
    assert_eq!(v["leagues"][0]["id"], "golf/eur");
}

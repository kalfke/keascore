use std::time::Duration;

use axum::{
    Json, Router,
    extract::{Query, State},
    routing::{get, put},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::{
    AppState, audit,
    catalog::{self, League},
    clock::{self, DAY, MINUTE},
    db,
    error::{ApiError, ApiResult},
    model::{Event, Follow, Settings, Status, Team},
    sources::{
        backup::{self, Backup, Known},
        details as espn_details, espn,
    },
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/day", get(day))
        .route("/event", get(event))
        .route("/details", get(details))
        .route("/leagues", get(leagues))
        .route("/league", get(league))
        .route("/leaders", get(leaders))
        .route("/team", get(team))
        .route("/search", get(search))
        .route("/me", get(me))
        .route("/follow", put(follow))
        .route("/settings", put(settings))
        .route("/sync", get(sync))
        .route("/sources", get(sources))
}

#[derive(Deserialize)]
struct DayQuery {
    /// The day of the client: its start and end in Unix ms, and its date for events with no time.
    from: i64,
    to: i64,
    date: String,
    sport: Option<String>,
}

fn on_day(e: &Event, q: &DayQuery) -> bool {
    if e.kind == "tournament" {
        let first = espn::day(e.start).to_string();
        let last = espn::day(e.end.unwrap_or(e.start)).to_string();
        return first <= q.date && q.date <= last;
    }
    match &e.tbd {
        Some(day) => *day == q.date,
        None => (q.from..q.to).contains(&e.start),
    }
}

async fn day(State(st): State<AppState>, Query(q): Query<DayQuery>) -> ApiResult<Json<Value>> {
    let now = clock::now();
    let inner = st.store.read().await;
    let today = (q.from..q.to).contains(&now);
    // A game of last night can still run after midnight.
    let runs = |e: &Event| today && e.status == Status::Live && (now - DAY..now).contains(&e.start);
    // The number of live events, for the sports tabs
    let mut live: std::collections::HashMap<&str, usize> = Default::default();
    let mut out = Vec::new();
    for e in inner.events.values() {
        if e.status == Status::Removed {
            continue;
        }
        if e.status == Status::Live && !(e.is_golf() && e.paused) {
            *live.entry(e.sport.as_str()).or_default() += 1;
        }
        if q.sport.as_ref().is_none_or(|s| *s == e.sport) && (on_day(e, &q) || runs(e)) {
            out.push(e.lite(&inner.follows));
        }
    }
    out.sort_by(|a, b| (a.start, &a.id).cmp(&(b.start, &b.id)));
    // Somebody looks at today or yesterday, so the scores of these leagues are read for a while.
    if q.from <= now && q.to > now - DAY {
        st.sched.view(out.iter().map(|e| e.league.clone()));
    }
    Ok(Json(json!({ "events": out, "live": live })))
}

#[derive(Deserialize)]
struct Id {
    id: String,
}

async fn event(State(st): State<AppState>, Query(q): Query<Id>) -> ApiResult<Json<Value>> {
    let e = st.store.event(&q.id).await.ok_or(ApiError::NotFound)?;
    if e.status != Status::Finished {
        st.sched.view(std::iter::once(e.league.clone()));
    }
    // The other sessions of the same race weekend
    let inner = st.store.read().await;
    let mut weekend: Vec<&Event> = inner
        .events
        .values()
        .filter(|x| !e.group.is_empty() && x.sport == "motorsport")
        .filter(|x| {
            x.league == e.league && x.group == e.group && (x.start - e.start).abs() < 8 * DAY
        })
        .map(|x| &**x)
        .collect();
    weekend.sort_by_key(|x| x.start);
    let weekend: Vec<Event> = weekend
        .into_iter()
        .map(|x| Event {
            field: vec![],
            ..x.clone()
        })
        .collect();
    Ok(Json(json!({ "event": *e, "weekend": weekend })))
}

/// Statistics and lineups. They can take some seconds, so the page does not wait for them.
async fn details(State(st): State<AppState>, Query(q): Query<Id>) -> ApiResult<Json<Value>> {
    let e = st.store.event(&q.id).await.ok_or(ApiError::NotFound)?;
    let team_game = e.kind == "match" && e.sport != "tennis";
    let mut found: Option<espn_details::Details> = None;
    if let (true, Some(id)) = (team_game, e.id.strip_prefix("espn:")) {
        let ttl = match e.status {
            Status::Live => 2 * MINUTE,
            Status::Finished => 30 * DAY,
            // The lineups come about 1 hour before the start.
            _ if e.start - clock::now() < 90 * MINUTE => 5 * MINUTE,
            _ => 60 * MINUTE,
        };
        let key = format!("details:{}:{:?}", e.id, e.status);
        let id = id.to_owned();
        let league = e.league.clone();
        let fetch = st.fetch.clone();
        let read = || async move {
            let root = fetch.json(&espn::summary_url(&league, &id)).await?;
            Ok(espn_details::details(&root))
        };
        found = Some(cached(&st, &key, |_| ttl, read).await?);
    }
    Ok(Json(json!({ "details": found })))
}

/// Runs `read` only when the last answer is older than its `ttl`. An older answer is better than no answer.
async fn cached<T, F, Fut>(
    st: &AppState,
    key: &str,
    ttl: impl Fn(&T) -> i64,
    read: F,
) -> ApiResult<T>
where
    T: Serialize + DeserializeOwned,
    F: FnOnce() -> Fut,
    Fut: Future<Output = anyhow::Result<T>>,
{
    #[derive(Serialize, Deserialize)]
    struct Kept<T> {
        at: i64,
        value: T,
    }
    let key = format!("cache:{key}");
    let now = clock::now();
    let kept: Option<Kept<T>> = db::get(&st.store.db, &key).await?;
    match kept {
        Some(k) if now - k.at < ttl(&k.value) => Ok(k.value),
        old => match read().await {
            Ok(value) => {
                let kept = Kept { at: now, value };
                db::set(&st.store.db, &key, &kept).await?;
                Ok(kept.value)
            }
            Err(e) => old
                .map(|k| k.value)
                .ok_or_else(|| ApiError::Source(format!("{e:#}"))),
        },
    }
}

async fn leagues() -> Json<Value> {
    let sports: Vec<_> = catalog::SPORTS
        .iter()
        .map(|(id, name)| json!({ "id": id, "name": name }))
        .collect();
    let leagues: Vec<_> = catalog::leagues().map(|l| l.info()).collect();
    Json(json!({ "sports": sports, "leagues": leagues }))
}

async fn league(State(st): State<AppState>, Query(q): Query<Id>) -> ApiResult<Json<Value>> {
    let l = catalog::league(&q.id).ok_or(ApiError::NotFound)?;
    let mut tables = Sourced::default();
    if l.info().standings {
        let main = Main {
            url: espn::standings_url(l.id),
            read: espn_details::standings,
            link: backup::link_tables,
        };
        let others = backup::tables(&l, clock::today());
        let key = format!("table2:{}", l.id);
        tables = match sourced(&st, &l, &key, 6 * 60 * MINUTE, main, others).await {
            Ok(t) => t,
            Err(e) => {
                tracing::warn!("table of {}: {e}", l.id);
                Sourced::default()
            }
        };
    }
    let events = select(&st, |e| e.league == l.id).await;
    Ok(Json(
        json!({ "league": l.info(), "events": events, "tables": tables.list, "source": tables.source }),
    ))
}

/// The best players of the season. Only for its own tab: the answer of the source is large.
async fn leaders(State(st): State<AppState>, Query(q): Query<Id>) -> ApiResult<Json<Value>> {
    let l = catalog::league(&q.id).ok_or(ApiError::NotFound)?;
    let mut found = Sourced::default();
    if l.info().stats {
        let main = Main {
            url: espn::leaders_url(&l),
            read: espn_details::leaders,
            link: backup::link_leaders,
        };
        let others = backup::leaders(&l, clock::today());
        let key = format!("leaders:{}", l.id);
        found = sourced(&st, &l, &key, 12 * 60 * MINUTE, main, others).await?;
    }
    Ok(Json(
        json!({ "leaders": found.list, "source": found.source }),
    ))
}

/// A list, and the backup that gave it, or "".
#[derive(Serialize, Deserialize)]
struct Sourced<T> {
    source: String,
    list: Vec<T>,
}

impl<T> Default for Sourced<T> {
    fn default() -> Self {
        Self {
            source: String::new(),
            list: vec![],
        }
    }
}

/// The first source, and how to put its ids on the answer of a backup.
struct Main<T> {
    url: String,
    read: fn(&League, &Value) -> Vec<T>,
    link: fn(&[Known], Vec<T>) -> Option<Vec<T>>,
}

/// The first source, or else the first backup with a good answer. An empty list is kept only if
/// no source has more.
async fn sourced<T: Serialize + DeserializeOwned>(
    st: &AppState,
    l: &League,
    key: &str,
    ttl: i64,
    main: Main<T>,
    others: Vec<Backup<T>>,
) -> ApiResult<Sourced<T>> {
    let read = || async {
        let first = st.fetch.json(&main.url).await;
        let first = first.map(|root| (main.read)(l, &root));
        if let Ok(list) = &first
            && !list.is_empty()
        {
            return Ok(Sourced {
                source: String::new(),
                list: first?,
            });
        }
        let known = known_teams(st, l).await;
        for b in others {
            let list = match st.fetch.all(&b.urls).await {
                Ok(answers) => (b.read)(l, &answers),
                Err(e) => {
                    tracing::warn!("backup {} for {}: {e:#}", b.name, l.id);
                    continue;
                }
            };
            if let Some(list) = (main.link)(&known, list) {
                return Ok(Sourced {
                    source: b.name.into(),
                    list,
                });
            }
        }
        Ok(Sourced {
            source: String::new(),
            list: first?,
        })
    };
    // The first source has more, so it gets a new chance soon.
    let ttl = |s: &Sourced<T>| match s.source.is_empty() && !s.list.is_empty() {
        true => ttl,
        false => 20 * MINUTE,
    };
    cached(st, key, ttl, read).await
}

/// The teams or drivers of a league, from its events and from the list of teams.
async fn known_teams(st: &AppState, l: &League) -> Vec<Known> {
    let inner = st.store.read().await;
    let mut out: std::collections::BTreeMap<String, Known> = Default::default();
    let mut add = |id: &str, name: &str, logo: &str| {
        if !id.is_empty() && !name.is_empty() {
            out.entry(id.to_owned()).or_insert_with(|| Known {
                id: id.into(),
                name: name.into(),
                logo: logo.into(),
            });
        }
    };
    for t in inner.teams.values().filter(|t| t.league == l.id) {
        add(&t.id, &t.name, &t.logo);
    }
    for e in inner.events.values().filter(|e| e.league == l.id) {
        for s in [&e.home, &e.away].into_iter().flatten() {
            add(&s.id, &s.name, &s.logo);
        }
        for x in &e.field {
            add(&x.id, &x.name, &x.flag);
        }
    }
    out.into_values().collect()
}

async fn team(State(st): State<AppState>, Query(q): Query<Id>) -> ApiResult<Json<Value>> {
    let events = select(&st, |e| e.has_team(&q.id)).await;
    let inner = st.store.read().await;
    let known = inner.teams.get(&q.id).cloned();
    let team = known.or_else(|| from_events(&q.id, &events)).or_else(|| {
        let f = inner.follows.iter().find(|f| f.id == q.id)?;
        Some(Team {
            id: f.id.clone(),
            name: f.name.clone(),
            logo: f.logo.clone(),
            sport: f.sport.clone(),
            ..Default::default()
        })
    });
    let team = team.ok_or(ApiError::NotFound)?;
    Ok(Json(json!({ "team": team, "events": events })))
}

fn from_events(id: &str, events: &[Event]) -> Option<Team> {
    events.iter().find_map(|e| {
        let sides = [&e.home, &e.away].into_iter().flatten();
        let side = sides.filter(|s| s.id == id).map(|s| (&s.name, &s.logo));
        let entry = e
            .field
            .iter()
            .filter(|x| x.id == id)
            .map(|x| (&x.name, &x.flag));
        let (name, logo) = side.chain(entry).next()?;
        Some(Team {
            id: id.into(),
            name: name.clone(),
            logo: logo.clone(),
            sport: e.sport.clone(),
            league: e.league.clone(),
            ..Default::default()
        })
    })
}

/// Events in time order, without the bottom of the leaderboards.
async fn select(st: &AppState, want: impl Fn(&Event) -> bool) -> Vec<Event> {
    let inner = st.store.read().await;
    let found = inner
        .events
        .values()
        .filter(|e| e.status != Status::Removed && want(e));
    let mut out: Vec<Event> = found.map(|e| e.lite(&inner.follows)).collect();
    out.sort_by(|a, b| (a.start, &a.id).cmp(&(b.start, &b.id)));
    out
}

#[derive(Deserialize)]
struct SearchQuery {
    q: String,
}

async fn search(
    State(st): State<AppState>,
    Query(q): Query<SearchQuery>,
) -> ApiResult<Json<Value>> {
    let want = q.q.trim().to_lowercase();
    if want.chars().count() < 2 {
        return Err(ApiError::BadRequest("write 2 letters or more".into()));
    }
    let inner = st.store.read().await;
    let leagues: Vec<_> = catalog::leagues()
        .filter(|l| l.name.to_lowercase().contains(&want) || l.country.to_lowercase() == want)
        .map(|l| l.info())
        .collect();
    // Teams from the lists, and players and other teams from the events
    let mut teams: std::collections::HashMap<String, Team> = inner
        .teams
        .values()
        .filter(|t| t.name.to_lowercase().contains(&want))
        .map(|t| (t.id.clone(), t.clone()))
        .collect();
    for e in inner.events.values() {
        let sides = [&e.home, &e.away]
            .into_iter()
            .flatten()
            .map(|s| (&s.id, &s.name, &s.logo));
        for (id, name, logo) in sides.chain(e.field.iter().map(|x| (&x.id, &x.name, &x.flag))) {
            if id.is_empty() || teams.contains_key(id) || !name.to_lowercase().contains(&want) {
                continue;
            }
            teams.insert(
                id.clone(),
                Team {
                    id: id.clone(),
                    name: name.clone(),
                    logo: logo.clone(),
                    sport: e.sport.clone(),
                    league: e.league.clone(),
                    ..Default::default()
                },
            );
        }
    }
    let mut teams: Vec<Team> = teams.into_values().collect();
    teams.sort_by_key(|t| {
        (
            !t.name.to_lowercase().starts_with(&want),
            t.name.len(),
            t.id.clone(),
        )
    });
    teams.truncate(50);
    Ok(Json(json!({ "leagues": leagues, "teams": teams })))
}

async fn me(State(st): State<AppState>) -> Json<Value> {
    let inner = st.store.read().await;
    Json(json!({ "follows": inner.follows, "settings": inner.settings }))
}

#[derive(Deserialize)]
struct FollowBody {
    on: bool,
    #[serde(flatten)]
    follow: Follow,
}

async fn follow(State(st): State<AppState>, Json(b): Json<FollowBody>) -> ApiResult<Json<Value>> {
    let mut f = b.follow;
    if f.id.is_empty() || !matches!(f.kind.as_str(), "team" | "league" | "event") {
        return Err(ApiError::BadRequest(
            "kind must be team, league or event".into(),
        ));
    }
    if !b.on {
        st.store.unfollow(&f.id).await?;
        return Ok(me(State(st)).await);
    }
    if f.kind == "league" {
        let l = catalog::league(&f.id).ok_or(ApiError::NotFound)?;
        f.name = l.name.into();
        f.sport = l.sport.into();
    } else if f.kind == "event" {
        let e = st.store.event(&f.id).await.ok_or(ApiError::NotFound)?;
        (f.name, f.logo, f.sport) = (e.name.clone(), String::new(), e.sport.clone());
    } else if let Some(t) = st.store.read().await.teams.get(&f.id) {
        f.name.clone_from(&t.name);
        f.logo.clone_from(&t.logo);
        f.sport.clone_from(&t.sport);
    } else {
        // A golf or tennis player is in no team list.
        let events = select(&st, |e| e.has_team(&f.id)).await;
        if let Some(t) = from_events(&f.id, &events) {
            (f.name, f.logo, f.sport) = (t.name, t.logo, t.sport);
        }
    }
    st.store.follow(f).await?;
    Ok(me(State(st)).await)
}

/// Changes only the fields in the body. A client with old data must not undo the change of
/// another client.
async fn settings(
    State(st): State<AppState>,
    Json(change): Json<serde_json::Map<String, Value>>,
) -> ApiResult<Json<Value>> {
    let bad = |e: serde_json::Error| ApiError::BadRequest(format!("settings: {e}"));
    st.store
        .change_settings(|old| {
            let mut all = serde_json::to_value(old).map_err(anyhow::Error::from)?;
            for (k, v) in change {
                all[k] = v;
            }
            let new: Settings = serde_json::from_value(all).map_err(bad)?;
            if !(5..=24 * 60).contains(&new.reminder_minutes) {
                return Err(ApiError::BadRequest(
                    "reminder_minutes: expected 5 to 1440".into(),
                ));
            }
            Ok(new)
        })
        .await?;
    Ok(me(State(st)).await)
}

#[derive(Deserialize)]
struct SyncQuery {
    #[serde(default)]
    since: i64,
    #[serde(default)]
    rev: i64,
    /// Seconds to wait for news, for a phone that follows a live event.
    #[serde(default)]
    wait: u64,
}

/// What changed for the followed events. `full` means: replace all that you have.
async fn sync(State(st): State<AppState>, Query(q): Query<SyncQuery>) -> Json<Value> {
    let mut news = st.store.changed.subscribe();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(q.wait.min(50));
    loop {
        let answer = changes(&st, &q).await;
        let empty = answer["full"] == false
            && ["events", "moments"]
                .iter()
                .all(|k| answer[k].as_array().is_none_or(Vec::is_empty));
        if !empty
            || tokio::time::timeout_at(deadline, news.changed())
                .await
                .is_err()
        {
            return Json(answer);
        }
    }
}

async fn changes(st: &AppState, q: &SyncQuery) -> Value {
    let now = clock::now();
    let inner = st.store.read().await;
    // A number from another database: start again.
    let full = q.rev != inner.rev || q.since > inner.seq || q.since == 0;
    let since = if full { 0 } else { q.since };
    // All future events: the phone must know each one before it comes near, and an event that
    // does not change is not sent again.
    let near = |e: &Event| e.end.unwrap_or(e.start) > now - 3 * DAY;
    let events: Vec<Event> = inner
        .events
        .values()
        .filter(|e| e.seq > since && (!full || near(e) && e.status != Status::Removed))
        .filter(|e| e.followed(&inner.follows))
        .map(|e| e.lite(&inner.follows))
        .collect();
    // A change of the settings or follows must not lose a goal. A new client gets no old news.
    let known = q.since > 0 && q.since <= inner.seq;
    let first = inner.moments.partition_point(|m| m.seq <= q.since);
    let moments: Vec<_> = inner.moments[first..]
        .iter()
        .filter(|_| known)
        .filter(|m| {
            inner
                .events
                .get(&m.event)
                .is_some_and(|e| e.followed(&inner.follows))
        })
        .collect();
    json!({
        "seq": inner.seq,
        "rev": inner.rev,
        "full": full,
        "events": events,
        "moments": moments,
        "follows": inner.follows,
        "settings": inner.settings,
    })
}

async fn sources(State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let rows = audit::rows(&st.store.db).await?;
    let inner = st.store.read().await;
    let checks: Vec<_> = rows
        .iter()
        .filter_map(|r| {
            let e = inner.events.get(&r.event_id)?;
            let mut v = serde_json::to_value(r).ok()?;
            v["title"] = crate::diff::title(e).into();
            v["league"] = e.league.clone().into();
            v["start"] = e.start.into();
            Some(v)
        })
        .collect();
    Ok(Json(json!({
        "hosts": st.fetch.report(),
        "checks": checks,
        "events": inner.events.len(),
        "teams": inner.teams.len(),
    })))
}

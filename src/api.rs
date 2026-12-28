use std::{sync::Arc, time::Duration};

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
    clock::{self, DAY, HOUR, MINUTE},
    db,
    error::{ApiError, ApiResult},
    model::{Event, Follow, Settings, Status, Team},
    sources::{
        backup::{self, Backup, Known},
        details::{self as espn_details, Table},
        espn, season,
    },
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/day", get(day))
        .route("/event", get(event))
        .route("/event/tables", get(event_tables))
        .route("/details", get(details))
        .route("/leagues", get(leagues))
        .route("/league", get(league))
        .route("/leaders", get(leaders))
        .route("/playoffs", get(playoffs))
        .route("/team", get(team))
        .route("/team/tables", get(team_tables))
        .route("/team/stats", get(team_stats))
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
    let today = (q.from..q.to).contains(&now);
    // A game of last night can still run after midnight.
    let runs = |e: &Event| today && e.status == Status::Live && (now - DAY..now).contains(&e.start);
    if q.from <= now && q.to > now - DAY {
        // A full day needs many requests, and an open page asks each 30 s.
        fresh(&st, 90, |e| {
            q.sport.as_ref().is_none_or(|s| *s == e.sport) && (on_day(e, &q) || runs(e))
        })
        .await;
    }
    let inner = st.store.read().await;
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
    fresh(&st, 20, |e| e.id == q.id).await;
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

/// The tables of the competition that have one of the two teams, for the page of a match.
async fn event_tables(State(st): State<AppState>, Query(q): Query<Id>) -> ApiResult<Json<Value>> {
    let e = st.store.event(&q.id).await.ok_or(ApiError::NotFound)?;
    let l = catalog::league(&e.league).ok_or(ApiError::NotFound)?;
    let teams: Vec<&str> = [&e.home, &e.away]
        .into_iter()
        .flatten()
        .map(|s| s.id.as_str())
        .filter(|id| !id.is_empty())
        .collect();
    let mut found = Sourced::default();
    if !teams.is_empty() {
        found = table(&st, &l).await?;
        let has_team = |t: &Table| t.rows.iter().any(|r| teams.contains(&r.id.as_str()));
        found.list.retain(has_team);
    }
    Ok(Json(
        json!({ "league": l.id, "tables": found.list, "source": found.source }),
    ))
}

/// Before a page shows events: new scores for the ones that run, if they are older than `age` s.
/// A slow source must not hold the page, so this waits 4 s at most.
async fn fresh(st: &AppState, age: u64, want: impl Fn(&Event) -> bool) {
    let (age, wait) = (Duration::from_secs(age), Duration::from_secs(4));
    st.sched.refresh(age, wait, want).await;
}

/// Statistics and lineups. They can take some seconds, so the page does not wait for them.
async fn details(State(st): State<AppState>, Query(q): Query<Id>) -> ApiResult<Json<Value>> {
    let e = st.store.event(&q.id).await.ok_or(ApiError::NotFound)?;
    let team_game = e.kind == "match" && e.sport != "tennis";
    let mut found: Option<espn_details::Details> = None;
    if let (true, Some(id)) = (team_game, e.id.strip_prefix("espn:")) {
        let ttl = match e.status {
            Status::Live => MINUTE,
            Status::Finished => 30 * DAY,
            // The lineups come about 1 hour before the start.
            _ if e.start - clock::now() < 90 * MINUTE => 5 * MINUTE,
            _ => 60 * MINUTE,
        };
        // The source corrects a match page in the hours after the end.
        let end = e.start + DAY;
        let ttl = |(at, _): &(i64, espn_details::Details)| match e.status {
            Status::Finished if *at < end => 15 * MINUTE,
            _ => ttl,
        };
        let key = format!("details3:{}:{:?}", e.id, e.status);
        let id = id.to_owned();
        let league = e.league.clone();
        let fetch = st.fetch.clone();
        let read = || async move {
            let root = fetch.json(&espn::summary_url(&league, &id)).await?;
            Ok((clock::now(), espn_details::details(&root)))
        };
        let mut d = cached(&st, &key, ttl, read).await?.1;
        espn_details::add_cancelled(&mut d, &e.incidents);
        found = Some(d);
    }
    Ok(Json(json!({ "details": found })))
}

/// The answers of the sources that are read for a page: one turn for each key, and its last error.
#[derive(Default)]
pub struct Pages(std::sync::Mutex<std::collections::HashMap<String, Arc<Turn>>>);

type Turn = tokio::sync::Mutex<Option<(i64, String)>>;

impl Pages {
    fn turn(&self, key: &str) -> Arc<Turn> {
        let mut all = self.0.lock().unwrap();
        // The old ones have no use, except those that somebody waits for.
        if all.len() > 1000 {
            all.retain(|_, t| Arc::strong_count(t) > 1);
        }
        all.entry(key.to_owned()).or_default().clone()
    }

    /// Tests: forgets the errors.
    #[cfg(test)]
    pub fn clear(&self) {
        self.0.lock().unwrap().clear();
    }
}

/// After an error, an open page must not ask the source again each 30 s.
const RETRY: i64 = 5 * MINUTE;

/// Runs `read` only when the last answer is older than its `ttl`. An older answer is better than no answer.
/// 2 clients with the same page make one request.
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
    let turn = st.pages.turn(&key);
    let mut failed = turn.lock().await;
    let now = clock::now();
    let kept: Option<Kept<T>> = db::get(&st.store.db, &key).await?;
    match (kept, &*failed) {
        (Some(k), _) if now - k.at < ttl(&k.value) => Ok(k.value),
        (old, Some((at, error))) if now - at < RETRY => old
            .map(|k| k.value)
            .ok_or_else(|| ApiError::Source(error.clone())),
        (old, _) => match read().await {
            Ok(value) => {
                *failed = None;
                let kept = Kept { at: now, value };
                db::set(&st.store.db, &key, &kept).await?;
                Ok(kept.value)
            }
            Err(e) => {
                let error = format!("{e:#}");
                *failed = Some((now, error.clone()));
                old.map(|k| k.value).ok_or(ApiError::Source(error))
            }
        },
    }
}

/// `cached` has an answer for this key, and shows it after an error.
async fn is_kept(st: &AppState, key: &str) -> anyhow::Result<bool> {
    let kept: Option<Value> = db::get(&st.store.db, &format!("cache:{key}")).await?;
    Ok(kept.is_some())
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
    st.sched.view(std::iter::once(q.id.clone()));
    fresh(&st, 45, |e| e.league == l.id).await;
    let tables = table(&st, &l).await.unwrap_or_else(|e| {
        tracing::warn!("table of {}: {e}", l.id);
        Sourced::default()
    });
    let events = select(&st, |e| e.league == l.id).await;
    Ok(Json(
        json!({ "league": l.info(), "events": events, "tables": tables.list, "source": tables.source }),
    ))
}

/// The table of a league, or an empty list if it has none.
async fn table(st: &AppState, l: &League) -> ApiResult<Sourced<Table>> {
    if !l.info().standings {
        return Ok(Sourced::default());
    }
    let main = Main {
        url: espn::standings_url(l.id),
        read: espn_details::standings,
        link: backup::link_tables,
    };
    // On a day with matches, the table changes after each end.
    let now = clock::now();
    let inner = st.store.read().await;
    let mut events = inner.events.values();
    let match_day = events.any(|e| e.league == l.id && (now - 10 * HOUR..now).contains(&e.start));
    drop(inner);
    let ttl = if match_day { 10 * MINUTE } else { 6 * HOUR };
    let others = backup::tables(l, clock::today());
    sourced(st, l, &format!("table6:{}", l.id), ttl, main, others).await
}

/// The playoffs that run or start soon, or else the last ones.
async fn playoffs(State(st): State<AppState>, Query(q): Query<Id>) -> ApiResult<Json<Value>> {
    let l = catalog::league(&q.id).ok_or(ApiError::NotFound)?;
    if !season::has_playoffs(l.id) {
        return Ok(Json(json!({ "year": 0, "rounds": [] })));
    }
    st.sched.view(std::iter::once(q.id.clone()));
    fresh(&st, 45, |e| e.league == l.id).await;
    let now = clock::now();
    let key = format!("playoffs:{}", l.id);
    // The rounds, and if a newer season had an error
    let read = || async {
        let mut error = None;
        for urls in season::playoff_urls(l.id, clock::today()) {
            match st.fetch.all(&urls).await {
                Ok(roots) => {
                    let rounds = season::playoffs(&l, &roots);
                    if !rounds.is_empty() {
                        return Ok((rounds, error.is_some()));
                    }
                }
                // The kept answer can have the newer season.
                Err(e) if is_kept(&st, &key).await? => return Err(e),
                Err(e) => error = Some(e),
            }
        }
        error.map_or(Ok((vec![], false)), Err)
    };
    let ttl = |(rounds, failed): &(Vec<season::Round>, bool)| match failed {
        true => 20 * MINUTE,
        false => season::playoffs_ttl(rounds, now),
    };
    let (mut rounds, _) = cached(&st, &key, ttl, read).await?;
    let inner = st.store.read().await;
    let mut year = 0;
    for s in rounds.iter_mut().flat_map(|r| &mut r.series) {
        s.refresh(|id| inner.events.get(id).map(|e| &**e));
        year = s
            .games
            .iter()
            .fold(year, |y, g| y.max(clock::date(g.start).year()));
    }
    for r in &mut rounds {
        r.series.retain(|s| !s.games.is_empty());
    }
    rounds.retain(|r| !r.series.is_empty());
    Ok(Json(json!({ "year": year, "rounds": rounds })))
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
    fresh(&st, 45, |e| e.has_team(&q.id)).await;
    let events = select(&st, |e| e.has_team(&q.id)).await;
    let leagues = team_leagues(&st, &q.id).await;
    st.sched.view(events.iter().map(|e| e.league.clone()));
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
    let ids: Vec<_> = leagues.iter().map(|l| l.id).collect();
    Ok(Json(json!({
        "team": team, "events": events, "leagues": ids,
        "standings": leagues.iter().any(|l| l.info().standings),
        "stats": stats_league(&leagues).is_some(),
    })))
}

/// The competitions of a team in the calendar, the one with the most matches first.
async fn team_leagues(st: &AppState, id: &str) -> Vec<League> {
    let inner = st.store.read().await;
    let mut count: std::collections::BTreeMap<&str, i32> = Default::default();
    let mine = |e: &&std::sync::Arc<Event>| e.status != Status::Removed && e.has_team(id);
    for e in inner.events.values().filter(mine) {
        *count.entry(&e.league).or_default() += 1;
    }
    if let Some(t) = inner.teams.get(id) {
        count.entry(&t.league).or_default();
    }
    let mut out: Vec<_> = count
        .into_iter()
        .filter_map(|(l, n)| Some((n, catalog::league(l)?)))
        .collect();
    out.sort_by_key(|(n, l)| (std::cmp::Reverse(*n), l.rank));
    out.into_iter().map(|x| x.1).collect()
}

/// The league for the statistics of a team. Golf has them for players only.
fn stats_league(leagues: &[League]) -> Option<&League> {
    let of_teams = |l: &&League| l.info().stats && l.sport != "golf";
    // Before the season, a club can have more friendly matches than others.
    leagues
        .iter()
        .find(|l| of_teams(l) && !l.id.contains("friendly"))
        .or_else(|| leagues.iter().find(of_teams))
}

/// The tables of the leagues of this team. A league with conferences has all its tables, with the
/// ones of the team first. A cup has only the group of the team.
async fn team_tables(State(st): State<AppState>, Query(q): Query<Id>) -> ApiResult<Json<Value>> {
    let mut out = Vec::new();
    let mut error = None;
    let leagues = team_leagues(&st, &q.id).await;
    for l in leagues.iter().filter(|l| l.info().standings).take(5) {
        match table(&st, l).await {
            Ok(mut t) => {
                let has_team = |t: &Table| t.rows.iter().any(|r| r.id == q.id);
                let found = t.list.iter().any(has_team);
                // The tables of a backup have no views, and all of them together are too long.
                if t.list.iter().any(|t| !t.view.is_empty()) {
                    t.list.sort_by_key(|t| !has_team(t));
                } else {
                    t.list.retain(has_team);
                }
                if found {
                    out.push(json!({ "league": l.id, "tables": t.list, "source": t.source }));
                }
            }
            Err(e) => error = Some(e),
        }
    }
    match error {
        Some(e) if out.is_empty() => Err(e),
        _ => Ok(Json(json!({ "leagues": out }))),
    }
}

/// The season of one team in its league.
async fn team_stats(State(st): State<AppState>, Query(q): Query<Id>) -> ApiResult<Json<Value>> {
    let leagues = team_leagues(&st, &q.id).await;
    let Some(l) = stats_league(&leagues) else {
        return Ok(Json(json!({ "league": "", "groups": [], "leaders": [] })));
    };
    let key = format!("team:{}:{}", l.id, q.id);
    let read = || async {
        if l.sport != "soccer" {
            let root = st.fetch.json(&season::stats_url(l.id, &q.id)).await?;
            return Ok(season::team_stats(l, &root));
        }
        let table = st.fetch.json(&espn::standings_url(l.id)).await;
        let roster = st.fetch.json(&season::roster_url(l.id, &q.id)).await;
        let found = season::soccer_stats(&q.id, table.as_ref().ok(), roster.as_ref().ok());
        match (table, roster) {
            (Err(e), Err(_)) => Err(e),
            // Half an answer is better than none, but not better than the kept one.
            (Err(e), _) | (_, Err(e)) if is_kept(&st, &key).await? => Err(e),
            _ => Ok(found),
        }
    };
    // One of the two answers can be missing.
    let full = |s: &season::TeamStats| {
        !s.groups.is_empty() && (l.sport != "soccer" || !s.leaders.is_empty())
    };
    let ttl = |s: &season::TeamStats| if full(s) { 3 * HOUR } else { 20 * MINUTE };
    let s = cached(&st, &key, ttl, read).await?;
    Ok(Json(
        json!({ "league": l.id, "groups": s.groups, "leaders": s.leaders }),
    ))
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
    teams.sort_by_cached_key(|t| {
        let name = t.name.to_lowercase();
        // "kings": first the Kings, and then the Vikings
        let part = if name == want {
            0
        } else if name.starts_with(&want) || name.contains(&format!(" {want}")) {
            1
        } else {
            2
        };
        // There are hundreds of college teams, so they come after all others.
        let college = t.league.contains("college");
        let rank = catalog::league(&t.league).map_or(u16::MAX, |l| l.rank);
        (part, college, rank, name.len(), t.id.clone())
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
    let history = st.fetch.history().await?;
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
        "history": history,
        "checks": checks,
        "events": inner.events.len(),
        "teams": inner.teams.len(),
    })))
}

//! Decides when to ask which source. The plan keeps the number of requests small:
//!
//! * calendars: once a day for each league (2 months, or a year for races and golf);
//! * scores: only while a *followed* event runs, or while somebody looks at the page of today;
//! * all soccer matches of a day are one request, for all leagues together;
//! * a second source: once a day, for followed leagues.
//!
//! The times of the last requests are in the database, so a restart does not ask again.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::Result;

use jiff::{ToSpan, civil::Date};

use crate::{
    audit,
    catalog::{self, League, Source},
    clock::{self, DAY, HOUR, MINUTE},
    config::Config,
    db,
    fetch::Fetcher,
    model::{Event, Follow, Status},
    sources::{backup, calendar, espn, motogp, sportsdb, sportsdb::Call},
    store::{Inner, Store, status_by_clock},
};

pub struct Scheduler {
    pub store: Arc<Store>,
    pub fetch: Arc<Fetcher>,
    pub config: Arc<Config>,
    /// When a client last looked at the live events of a league.
    viewed: Mutex<HashMap<String, Instant>>,
    /// A score that went down after a change of the source: it must come two times. See `steady`.
    doubts: Mutex<HashMap<String, [Option<u32>; 2]>>,
    /// One lock for each live request, so that the same one does not run two times.
    turns: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

/// One live request, and the events that it is for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Live {
    /// All soccer matches of one day in New York
    Soccer(String),
    /// A league of ESPN and its `dates`
    Espn(&'static str, String),
    Golf(&'static str, String),
    MotoGp,
}

impl Live {
    fn host(&self) -> &'static str {
        match self {
            Live::Golf(..) => "site.web.api.espn.com",
            Live::MotoGp => "api.motogp.pulselive.com",
            _ => "site.api.espn.com",
        }
    }
}

impl Scheduler {
    pub fn new(store: Arc<Store>, fetch: Arc<Fetcher>, config: Arc<Config>) -> Self {
        Self {
            store,
            fetch,
            config,
            viewed: Mutex::default(),
            doubts: Mutex::default(),
            turns: Mutex::default(),
        }
    }

    pub fn view(&self, leagues: impl Iterator<Item = String>) {
        let mut v = self.viewed.lock().unwrap();
        for l in leagues {
            v.insert(l, Instant::now());
        }
    }

    /// Scores and calendars at the same time: one calendar can need a minute, and a goal must not
    /// wait for it. The fetcher still sends one request at a time to each host.
    pub async fn run(self: Arc<Self>) {
        tokio::join!(self.run_scores(), self.run_calendars());
    }

    async fn run_scores(&self) {
        loop {
            let now = clock::now();
            if let Err(e) = self.store.tick(now).await {
                tracing::error!("tick: {e:#}");
            }
            if self.config.fetch
                && let Err(e) = self.live(now).await
            {
                tracing::warn!("live: {e:#}");
            }
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    }

    async fn run_calendars(&self) {
        loop {
            let now = clock::now();
            if let Err(e) = self.clean(now).await {
                tracing::error!("clean: {e:#}");
            }
            let mut worked = false;
            if self.config.fetch {
                match self.calendar(now).await {
                    Ok(w) => worked = w,
                    Err(e) => tracing::warn!("calendar: {e:#}"),
                }
            }
            tokio::time::sleep(Duration::from_secs(if worked { 1 } else { 5 })).await;
        }
    }

    /// Once a day: a server can run for a year without a restart.
    pub(crate) async fn clean(&self, now: i64) -> Result<()> {
        if self.due("clean", DAY, now).await? {
            self.store.clean(now).await?;
            // Each day has new requests.
            let mut turns = self.turns.lock().unwrap();
            turns.retain(|_, t| Arc::strong_count(t) > 1);
        }
        Ok(())
    }

    // ----- Scores -----

    pub(crate) async fn live(&self, now: i64) -> Result<()> {
        let jobs = self.plan(&*self.store.read().await, now, |_| false);
        for (job, (every, events)) in jobs {
            self.turn(&job, every, &events, now).await?;
        }
        Ok(())
    }

    /// The requests that are needed now: how often, and for which events. These are the events that
    /// somebody follows or saw some minutes ago, and those of `want`.
    fn plan(
        &self,
        inner: &Inner,
        now: i64,
        want: impl Fn(&Event) -> bool,
    ) -> HashMap<Live, (i64, Vec<String>)> {
        let mut jobs: HashMap<Live, (i64, Vec<String>)> = HashMap::new();
        let viewed = self.viewed.lock().unwrap();
        let seen = |e: &Event| {
            let t = viewed.get(&e.league);
            t.is_some_and(|t| t.elapsed().as_secs() < 180)
        };
        let needed = |e: &Event| e.followed(&inner.follows) || seen(e) || want(e);
        for e in inner
            .events
            .values()
            .filter(|e| is_hot(e, now) && needed(e))
        {
            let Some(league) = catalog::league(&e.league) else {
                continue;
            };
            let Some(job) = live_job(&league, e) else {
                continue;
            };
            let base = self.config.live_interval.as_millis() as i64;
            // Long after the start, only the result is missing.
            let late = match e.status {
                Status::Live => 12 * HOUR,
                _ => 5 * HOUR,
            };
            let every = match &job {
                // One leaderboard changes slowly.
                Live::Golf(..) if in_play(e, now) => 5 * base,
                Live::Golf(..) => HOUR,
                _ if now > e.start + late => HOUR,
                _ if e.kind == "practice" => 5 * base,
                _ if !e.followed(&inner.follows) || e.sport == "tennis" => 3 * base,
                _ => base,
            };
            let old = jobs.entry(job).or_insert((every, vec![]));
            old.0 = every.min(old.0);
            old.1.push(e.id.clone());
        }
        jobs
    }

    /// One request, if its last one is `every` ms ago.
    async fn turn(&self, job: &Live, mut every: i64, events: &[String], now: i64) -> Result<()> {
        let host = job.host();
        // While it has a pause, only the backups are asked.
        if self.fetch.is_busy(host) && self.fetch.is_ready(host) {
            every *= 3;
        }
        let key = format!("live:{job:?}");
        // The second one waits for the answer of the first one, and then it has nothing to do.
        let turn = self
            .turns
            .lock()
            .unwrap()
            .entry(key.clone())
            .or_default()
            .clone();
        let _mine = turn.lock().await;
        if !self.due(&key, every, now).await? {
            return Ok(());
        }
        if let Err(e) = self.run_live(job).await {
            tracing::warn!("{job:?}: {e:#}");
            self.backup(events, now).await?;
        }
        Ok(())
    }

    /// Somebody opens a page with these events: asks for scores that are older than `age`, and waits
    /// for them, but not longer than `wait`. After that time, the requests still go on.
    pub async fn refresh(
        self: &Arc<Self>,
        age: Duration,
        wait: Duration,
        want: impl Fn(&Event) -> bool,
    ) {
        if !self.config.fetch {
            return;
        }
        let now = clock::now();
        let jobs = {
            let inner = self.store.read().await;
            let wanted = inner.events.values().filter(|e| is_hot(e, now) && want(e));
            let wanted: HashSet<_> = wanted
                .filter_map(|e| live_job(&catalog::league(&e.league)?, e))
                .collect();
            // Each request also has the other events that need it. If the source fails, the
            // backups must get all of them: this request counts for the scheduler too.
            let mut jobs = self.plan(&inner, now, &want);
            jobs.retain(|job, _| wanted.contains(job));
            jobs
        };
        let age = age.as_millis() as i64;
        let base = self.config.live_interval.as_millis() as i64;
        let me = self.clone();
        // One at a time: a match that somebody opens now must not wait for a full day of requests.
        let all = tokio::spawn(async move {
            for (job, (every, events)) in jobs {
                let every = match every {
                    // A result that is late for hours does not come in the next seconds.
                    HOUR.. => 5 * MINUTE,
                    // Golf and practice change slowly, and golf has a small limit for each day.
                    n if n > 3 * base => n / 2,
                    // The backups have small limits too.
                    _ if !me.fetch.is_ready(job.host()) => age.max(base),
                    _ => age,
                };
                if let Err(e) = me.turn(&job, every, &events, now).await {
                    tracing::warn!("refresh: {e:#}");
                }
            }
        });
        let _ = tokio::time::timeout(wait, all).await;
    }

    /// The first source did not answer: asks the others, until each match has news.
    async fn backup(&self, ids: &[String], now: i64) -> Result<()> {
        // One request covers a day of one league. For some sources, the day is that of New York.
        let mut groups: HashMap<(String, Date, Date), Vec<Arc<Event>>> = HashMap::new();
        {
            let inner = self.store.read().await;
            for e in ids.iter().filter_map(|id| inner.events.get(id)) {
                if e.home.is_some() && matches!(e.status, Status::Scheduled | Status::Live) {
                    let key = (e.league.clone(), clock::date(e.start), espn::day(e.start));
                    groups.entry(key).or_default().push(e.clone());
                }
            }
        }
        for ((id, ..), mut open) in groups {
            let Some(l) = catalog::league(&id) else {
                continue;
            };
            for b in backup::scores(&l, open[0].start, &self.config.sportsdb_key) {
                if open.is_empty() {
                    break;
                }
                // Only results, and few requests a day
                if b.name == "TheSportsDB" {
                    open.retain(|e| now > e.start + 100 * MINUTE);
                    let key = format!("backup:{}", l.id);
                    if open.is_empty() || !self.due(&key, 15 * MINUTE, now).await? {
                        continue;
                    }
                }
                let theirs = match self.fetch.all(&b.urls).await {
                    Ok(answers) => (b.read)(&l, &answers),
                    Err(e) => {
                        tracing::warn!("backup {}: {e:#}", b.name);
                        continue;
                    }
                };
                let mut news = Vec::new();
                // A calendar can have changed them during the request.
                let inner = self.store.read().await;
                open.retain(|old| {
                    let old = inner.events.get(&old.id).unwrap_or(old);
                    let found = backup::find_match(old, &theirs);
                    let new = found.and_then(|t| backup::update(old, &t, b.name, now));
                    let Some(new) = new else { return true };
                    if self.steady(old, &new) {
                        news.push(new);
                    }
                    false
                });
                drop(inner);
                self.save(news).await?;
            }
        }
        Ok(())
    }

    /// False if the score goes down for the first time. A source can be some minutes late, and then
    /// each change of the source would take a goal back and give it again.
    fn steady(&self, old: &Event, new: &Event) -> bool {
        let mut doubts = self.doubts.lock().unwrap();
        let of_backup = !(old.source.is_empty() && new.source.is_empty());
        if !(of_backup && old.status == Status::Live && backup::is_lower(old, new)) {
            doubts.remove(&old.id);
            return true;
        }
        let score = [&new.home, &new.away].map(|s| backup::points(s.as_ref()));
        if doubts.get(&old.id) == Some(&score) {
            doubts.remove(&old.id);
            return true;
        }
        doubts.insert(old.id.clone(), score);
        false
    }

    async fn run_live(&self, job: &Live) -> Result<()> {
        let mut out = Vec::new();
        match job {
            Live::Soccer(day) => {
                let root = self
                    .fetch
                    .json(&espn::scoreboard_url("soccer/all", day))
                    .await?;
                let inner = self.store.read().await;
                for e in crate::sources::list(&root, "/events") {
                    let id = format!("espn:{}", crate::sources::text(e, "/id"));
                    // This answer does not name the league, but the event is known.
                    if let Some(l) = inner
                        .events
                        .get(&id)
                        .and_then(|e| catalog::league(&e.league))
                    {
                        out.extend(espn::event(&l, e));
                    }
                }
            }
            Live::Espn(id, dates) => {
                let league = catalog::league(id).expect("from the catalog");
                let root = self.fetch.json(&espn::scoreboard_url(id, dates)).await?;
                out = espn::events(&league, &root);
            }
            Live::Golf(id, event) => {
                let league = catalog::league(id).expect("from the catalog");
                let root = self.fetch.json(&espn::leaderboard_url(id, event)).await?;
                out = espn::events(&league, &root);
            }
            Live::MotoGp => {
                let root = self.fetch.json(motogp::LIVE_URL).await?;
                let inner = self.store.read().await;
                out.extend(inner.events.values().filter_map(|e| motogp::live(e, &root)));
            }
        }
        {
            let inner = self.store.read().await;
            out.retain(|e| {
                let old = inner.events.get(&e.id);
                old.is_none_or(|old| self.steady(old, e))
            });
        }
        self.save(out).await
    }

    // ----- Calendars -----

    /// Runs the first calendar job that is due. False if there is none.
    pub(crate) async fn calendar(&self, now: i64) -> Result<bool> {
        let follows = self.store.read().await.follows.clone();
        let mut leagues: Vec<League> = catalog::leagues().collect();
        // On the first start, the followed leagues come first.
        leagues.sort_by_key(|l| (!is_followed(l, &follows), l.rank));

        // A job whose host has a pause stays due. The others go on.
        let ready = |l: &League| self.fetch.is_ready(host(l));

        // Each file of a class covers all three.
        for l in leagues.iter().filter(|l| ready(l)) {
            let every = if is_followed(l, &follows) {
                12 * HOUR
            } else {
                DAY
            };
            let key = match l.source {
                Source::MotoGp(_) => "cal:motogp".to_owned(),
                _ => format!("cal:{}", l.id),
            };
            let every = if self.needs_result(l, &follows, now).await {
                HOUR
            } else {
                every
            };
            if self.begin(&key, every, now).await? {
                self.finish(&key, now, self.load(l).await).await?;
                return Ok(true);
            }
        }
        let sportsdb = self.fetch.is_ready(SPORTSDB);
        for f in follows
            .iter()
            .filter(|f| f.kind == "team")
            .filter_map(|f| f.id.strip_prefix("sdb:"))
            .filter(|_| sportsdb)
        {
            let key = format!("team:{f}");
            if self.begin(&key, DAY, now).await? {
                self.finish(&key, now, self.load_team(f).await).await?;
                return Ok(true);
            }
        }
        for l in leagues
            .iter()
            .filter(|l| l.source == Source::Espn && has_teams(l) && ready(l))
        {
            let key = format!("teams:{}", l.id);
            if self.begin(&key, 14 * DAY, now).await? {
                let done = async {
                    let root = self.fetch.json(&espn::teams_url(l.id)).await?;
                    self.store.add_teams(espn::teams(l, &root)).await
                };
                self.finish(&key, now, done.await).await?;
                return Ok(true);
            }
        }
        // The second source, when all calendars are there
        for l in leagues.iter().filter(|l| is_followed(l, &follows)) {
            let key = format!("audit:{}", l.id);
            let open = (!has_second_scores(l) || sportsdb)
                && (l.calendar.is_empty() || self.fetch.is_ready(GITHUB));
            if (has_second_scores(l) || !l.calendar.is_empty())
                && open
                && l.source != Source::SportsDb
                && self.begin(&key, DAY, now).await?
            {
                self.finish(&key, now, self.cross_check(l, &follows, now).await)
                    .await?;
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Like `due`, for a job that can fail or that a restart can stop: until `finish`, it comes again in 1 hour.
    async fn begin(&self, key: &str, every: i64, now: i64) -> Result<bool> {
        self.take(key, every, now, HOUR.min(every)).await
    }

    /// The job of `begin` ended. After an error, it stays as it is.
    async fn finish(&self, key: &str, now: i64, result: Result<()>) -> Result<()> {
        match result {
            Ok(()) => {
                tracing::debug!("{key}: done");
                db::set(&self.store.db, &format!("at:{key}"), &now).await?;
            }
            Err(e) => tracing::warn!("{key}: {e:#}"),
        }
        Ok(())
    }

    /// True if `every` ms passed since the last time. Then the time starts again.
    async fn due(&self, key: &str, every: i64, now: i64) -> Result<bool> {
        self.take(key, every, now, every).await
    }

    /// True if `every` ms passed since the last time. The next time is then in `next` ms.
    async fn take(&self, key: &str, every: i64, now: i64, next: i64) -> Result<bool> {
        let key = format!("at:{key}");
        let last: i64 = db::get(&self.store.db, &key).await?.unwrap_or(0);
        if now - last < every {
            return Ok(false);
        }
        db::set(&self.store.db, &key, &(now - every + next)).await?;
        Ok(true)
    }

    async fn load(&self, l: &League) -> Result<()> {
        let today = clock::today();
        match l.source {
            Source::Espn if l.is_calendar_sport() => {
                // The results of last week, and the next 11 months
                let from = today - 7.days();
                let to = today + 11.months();
                let dates = format!("{}-{}", from.strftime("%Y%m%d"), to.strftime("%Y%m%d"));
                let root = self.fetch.json(&espn::scoreboard_url(l.id, &dates)).await?;
                self.save_calendar(espn::events(l, &root)).await?;
            }
            Source::Espn if l.id == "football/college-football" => {
                self.load_weeks(l, &espn::college_weeks(today)).await?;
            }
            Source::Espn => {
                let first = today.first_of_month();
                let mut months = vec![first, first + 1.month()];
                // The last results of the month before
                if today.day() <= 2 {
                    months.insert(0, first - 1.month());
                }
                self.load_months(l, &months, today).await?;
            }
            Source::MotoGp(_) => {
                let mut years = vec![today.year()];
                if today.month() >= 11 {
                    years.push(today.year() + 1);
                }
                for y in years {
                    let url = motogp::events_url(y);
                    if let Some(root) = self.fetch.json_if_new(&url).await? {
                        self.save_file(&url, motogp::events(&root)).await?;
                    }
                }
            }
            Source::Calendar(folder) => {
                for y in calendar_years(today) {
                    let url = calendar::url(folder, y);
                    match self.fetch.json_if_new(&url).await {
                        Ok(Some(root)) => {
                            self.save_file(&url, calendar::events(l, folder, y, &root))
                                .await?;
                        }
                        Ok(None) => {}
                        // The file of the next year is made in winter.
                        Err(e) if y > today.year() => tracing::debug!("{e:#}"),
                        Err(e) => return Err(e),
                    }
                }
            }
            Source::SportsDb => self.load_sportsdb(l).await?,
        }
        Ok(())
    }

    async fn sportsdb(&self, call: Call<'_>) -> Result<serde_json::Value> {
        self.fetch
            .json(&sportsdb::url(&self.config.sportsdb_key, &call))
            .await
    }

    async fn load_sportsdb(&self, l: &League) -> Result<()> {
        let now = clock::now();
        let n = l.sportsdb;
        let key = format!("season:{}", l.id);
        if self.begin(&key, 7 * DAY, now).await? {
            let done = async {
                let season = sportsdb::season(l, clock::today());
                let root = self.sportsdb(Call::Season(n, &season)).await?;
                self.save_calendar(sportsdb::events(l, &root)).await
            };
            self.finish(&key, now, done.await).await?;
        }
        let next = self.sportsdb(Call::Next(n)).await?;
        self.save_calendar(sportsdb::events(l, &next)).await?;
        // The round before has the last results, and the next ones have the calendar.
        if let Some((season, round)) = sportsdb::round(&next) {
            let ahead = if l.sport == "soccer" { 3 } else { 1 };
            for r in (round - 1).max(1)..=round + ahead {
                let root = self.sportsdb(Call::Round(n, r, &season)).await?;
                self.save_calendar(sportsdb::events(l, &root)).await?;
            }
        }
        Ok(())
    }

    /// Some leagues have no round numbers, so the team is asked for its next and last match.
    async fn load_team(&self, team: &str) -> Result<()> {
        for call in [Call::TeamNext(team), Call::TeamLast(team)] {
            let root = self.sportsdb(call).await?;
            for l in catalog::leagues().filter(|l| l.source == Source::SportsDb) {
                self.save_calendar(sportsdb::events(&l, &root)).await?;
            }
        }
        Ok(())
    }

    /// A followed match without a live source ended, and its score is not there yet.
    async fn needs_result(&self, l: &League, follows: &[Follow], now: i64) -> bool {
        l.source == Source::SportsDb
            && l.sport != "motorsport"
            && self.store.read().await.events.values().any(|e| {
                e.league == l.id
                    && e.tbd.is_none()
                    && (e.start + 2 * HOUR..e.start + 12 * HOUR).contains(&now)
                    && e.home.as_ref().is_some_and(|h| h.score.is_empty())
                    && e.followed(follows)
            })
    }

    async fn load_months(&self, l: &League, months: &[Date], today: Date) -> Result<()> {
        let mut all = Vec::new();
        let mut complete = Vec::new();
        for m in months {
            let month = m.strftime("%Y%m").to_string();
            let root = self.fetch.json(&espn::scoreboard_url(l.id, &month)).await?;
            let mut events = espn::events(l, &root);
            let days = missing_days(&events, *m, today);
            // An empty or a cut answer does not say that a match is gone.
            if !events.is_empty() && !is_cut(&events) {
                complete.push(month);
            }
            for d in days {
                let url = espn::scoreboard_url(l.id, &d.strftime("%Y%m%d").to_string());
                let root = self.fetch.json(&url).await?;
                events.extend(espn::events(l, &root));
            }
            self.save_calendar(events.clone()).await?;
            all.extend(events);
        }
        // Only now: a match can have moved to the next month, and that is news.
        let same = |e: &Event| {
            let month = espn::day(e.start).strftime("%Y%m").to_string();
            complete.contains(&month)
        };
        self.remove_missing(l, same, &all).await
    }

    /// The answer of a week has all games from its first one to its last one.
    pub(crate) async fn load_weeks(&self, l: &League, weeks: &[String]) -> Result<()> {
        let mut all = Vec::new();
        let mut times = Vec::new();
        for dates in weeks {
            let root = self.fetch.json(&espn::scoreboard_url(l.id, dates)).await?;
            let events = espn::events(l, &root);
            let starts = || events.iter().map(|e| e.start);
            // A cut answer does not say that a match is gone.
            if !is_cut(&events) {
                times.extend(starts().min().zip(starts().max()));
            }
            self.save_calendar(events.clone()).await?;
            all.extend(events);
        }
        // Only now: the last game of the season can be after the first one of the next list.
        let same = |e: &Event| times.iter().any(|(a, b)| (*a..=*b).contains(&e.start));
        self.remove_missing(l, same, &all).await?;
        Ok(())
    }

    /// A match that is no longer in the answers. `same`: its time is in a complete answer.
    async fn remove_missing(
        &self,
        l: &League,
        same: impl Fn(&Event) -> bool,
        new: &[Event],
    ) -> Result<()> {
        if new.is_empty() {
            return Ok(());
        }
        let ids: std::collections::HashSet<&str> = new.iter().map(|e| e.id.as_str()).collect();
        let now = clock::now();
        let gone: Vec<Event> = {
            let inner = self.store.read().await;
            let gone = inner.events.values().filter(|e| {
                e.league == l.id
                    && e.start > now
                    && e.status == Status::Scheduled
                    && same(e)
                    && !ids.contains(e.id.as_str())
            });
            gone.map(|e| Event {
                status: Status::Removed,
                ..(**e).clone()
            })
            .collect()
        };
        self.store.upsert(gone, now).await?;
        Ok(())
    }

    /// For a file that is sent again only after a change.
    async fn save_file(&self, url: &str, events: Vec<Event>) -> Result<()> {
        let saved = self.save_calendar(events).await;
        if saved.is_err() {
            self.fetch.forget(url).await?;
        }
        saved
    }

    /// A calendar can have old data for an event that runs: the live scores are better.
    async fn save_calendar(&self, mut events: Vec<Event>) -> Result<()> {
        let now = clock::now();
        {
            let inner = self.store.read().await;
            events.retain_mut(|e| {
                let Some(old) = inner.events.get(&e.id) else {
                    return true;
                };
                // The time of the second source or of the leaderboard stays.
                if e.tbd.is_some() && old.tbd.is_none() && (e.start - old.start).abs() < 30 * HOUR {
                    e.tbd = None;
                    e.start = old.start;
                }
                // The live timing ended this session; the calendar does not know that.
                if old.has_live && !e.has_live {
                    return false;
                }
                let runs = old.has_live && old.status == Status::Live;
                // A game that stopped can get a new day.
                let stale =
                    e.status == Status::Live || e.status == Status::Scheduled && e.start <= now;
                // When nobody looks at the event, there are no live scores.
                let unseen = !e.is_golf() && now > old.start + 12 * HOUR;
                !(runs && stale) || unseen
            });
        }
        self.save(events).await
    }

    async fn save(&self, mut events: Vec<Event>) -> Result<()> {
        let now = clock::now();
        for e in events
            .iter_mut()
            .filter(|e| !e.has_live && e.status == Status::Scheduled)
        {
            if e.tbd.is_none() {
                e.status = status_by_clock(e, now);
            } else if now > e.start + 2 * DAY {
                e.status = Status::Finished;
            }
        }
        let n = self.store.upsert(events, now).await?;
        tracing::debug!("{n} events changed");
        Ok(())
    }

    // ----- Second source -----

    async fn cross_check(&self, l: &League, follows: &[Follow], now: i64) -> Result<()> {
        let ours: Vec<Arc<Event>> = {
            let inner = self.store.read().await;
            inner
                .events
                .values()
                .filter(|e| e.league == l.id)
                .cloned()
                .collect()
        };
        if !l.calendar.is_empty() {
            let mut theirs = Vec::new();
            for y in calendar_years(clock::today()) {
                match self.fetch.json(&calendar::url(l.calendar, y)).await {
                    Ok(root) => theirs.extend(calendar::events(l, l.calendar, y, &root)),
                    Err(e) => tracing::debug!("{e:#}"),
                }
            }
            self.apply(&ours, &theirs, "sportstimes/f1", now).await?;
        }
        if has_second_scores(l) {
            // The followed events from yesterday to the day after tomorrow
            let mut days: Vec<_> = ours
                .iter()
                .filter(|e| (now - 36 * HOUR..now + 60 * HOUR).contains(&e.start))
                .filter(|e| e.followed(follows))
                .map(|e| clock::date(e.start))
                .collect();
            days.sort();
            days.dedup();
            let mut theirs = Vec::new();
            for d in days.into_iter().take(4) {
                let root = self.sportsdb(Call::Day(l.sportsdb, d)).await?;
                theirs.extend(sportsdb::events(l, &root));
            }
            self.apply(&ours, &theirs, "TheSportsDB", now).await?;
        }
        Ok(())
    }

    async fn apply(
        &self,
        ours: &[Arc<Event>],
        theirs: &[Event],
        source: &str,
        now: i64,
    ) -> Result<()> {
        let checks = audit::compare(ours, theirs);
        // The requests took some time: `ours` can be old, and the scores go on.
        let better: Vec<Event> = {
            let inner = self.store.read().await;
            let better = checks.iter().filter_map(|c| {
                let e = inner.events.get(&c.event).filter(|e| e.tbd.is_some())?;
                Some(Event {
                    start: c.start?,
                    tbd: None,
                    ..(**e).clone()
                })
            });
            better.collect()
        };
        self.store.upsert(better, now).await?;
        audit::save(&self.store.db, source, &checks, now).await
    }
}

/// ESPN did not send all events of the month.
fn is_cut(events: &[Event]) -> bool {
    // Some entries can be unreadable, so the number can be a little lower.
    events.len() + 20 > espn::LIMIT
}

/// The days after the cut, but only of the next 2 weeks: the later ones have time.
fn missing_days(events: &[Event], month: Date, today: Date) -> Vec<Date> {
    let Some(last) = events
        .iter()
        .map(|e| espn::day(e.start))
        .max()
        .filter(|_| is_cut(events))
    else {
        return vec![];
    };
    let end = (month + 1.month()).min(today + 14.days());
    last.max(today)
        .series(1.day())
        .take_while(|d| *d < end)
        .collect()
}

fn calendar_years(today: Date) -> Vec<i16> {
    // The season of Formula E starts in December.
    let y = today.year();
    if today.month() >= 11 {
        vec![y, y + 1]
    } else {
        vec![y]
    }
}

const SPORTSDB: &str = "www.thesportsdb.com";
const GITHUB: &str = "raw.githubusercontent.com";

/// The host of the calendar of a league.
fn host(l: &League) -> &'static str {
    match l.source {
        Source::Espn => "site.api.espn.com",
        Source::MotoGp(_) => "api.motogp.pulselive.com",
        Source::Calendar(_) => GITHUB,
        Source::SportsDb => SPORTSDB,
    }
}

/// TheSportsDB has no tournaments of golf that can be compared.
fn has_second_scores(l: &League) -> bool {
    l.sportsdb > 0 && l.sport != "golf"
}

fn has_teams(l: &League) -> bool {
    !matches!(l.sport, "golf" | "motorsport" | "tennis" | "mma")
}

/// A league that the user follows, or that has a team that the user follows.
fn is_followed(l: &League, follows: &[Follow]) -> bool {
    follows.iter().any(|f| match f.kind.as_str() {
        "league" => f.id == l.id,
        "event" => false,
        _ => {
            f.id.starts_with(&format!("{}:", l.id))
                || (f.id.starts_with("soccer:") && l.sport == "soccer" && l.source == Source::Espn)
        }
    })
}

/// The event can have news now.
fn is_hot(e: &Event, now: i64) -> bool {
    match e.status {
        _ if !e.has_live && !e.league.starts_with("motogp/") => false,
        // A backup said so. The first source must confirm it, when it answers again.
        Status::Finished | Status::Postponed | Status::Cancelled if !e.source.is_empty() => {
            now < e.start + 12 * HOUR
        }
        Status::Finished | Status::Postponed | Status::Cancelled | Status::Removed => false,
        _ if e.is_golf() => {
            let last_day = e.end.unwrap_or(e.start);
            // From the day before, for the tee times, to a playoff on the day after
            (e.start - 30 * HOUR..last_day + 36 * HOUR).contains(&now)
        }
        _ if e.tbd.is_some() => false,
        // After some hours, this is only for the result; see `live`.
        Status::Live => now < e.start + 36 * HOUR,
        Status::Scheduled => (e.start - 2 * MINUTE..e.start + 36 * HOUR).contains(&now),
    }
}

/// Golf: players are on the course.
fn in_play(e: &Event, now: i64) -> bool {
    let started = e.session_start.is_none_or(|t| now > t - 10 * MINUTE);
    if e.status == Status::Live {
        !e.paused || started && e.session_start.is_some()
    } else {
        started && e.tbd.is_none()
    }
}

fn live_job(l: &League, e: &Event) -> Option<Live> {
    let day = espn::day(e.start);
    let id = e.id.strip_prefix("espn:");
    match (l.source, l.sport) {
        (Source::MotoGp("MGP" | "MT2" | "MT3"), _) => Some(Live::MotoGp),
        (Source::Espn, "golf") => Some(Live::Golf(l.id, id?.to_owned())),
        (Source::Espn, "soccer") => Some(Live::Soccer(day.strftime("%Y%m%d").to_string())),
        // The date of the weekend or tournament can be some days before the session.
        (Source::Espn, "motorsport" | "tennis" | "mma") => {
            let from = day - 4.days();
            let dates = format!("{}-{}", from.strftime("%Y%m%d"), day.strftime("%Y%m%d"));
            Some(Live::Espn(l.id, dates))
        }
        (Source::Espn, _) => Some(Live::Espn(l.id, day.strftime("%Y%m%d").to_string())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn soccer(id: &str, league: &str, start: i64) -> Event {
        Event {
            id: id.into(),
            league: league.into(),
            sport: "soccer".into(),
            start,
            has_live: true,
            ..Default::default()
        }
    }

    #[test]
    fn soccer_leagues_share_one_request() {
        let t = 1_798_288_200_000;
        let a = live_job(
            &catalog::league("soccer/eng.1").unwrap(),
            &soccer("espn:1", "soccer/eng.1", t),
        );
        let b = live_job(
            &catalog::league("soccer/ita.1").unwrap(),
            &soccer("espn:2", "soccer/ita.1", t + HOUR),
        );
        assert_eq!(a, b);
        assert_eq!(a, Some(Live::Soccer("20261226".into())));
    }

    #[test]
    fn a_cut_month_is_completed_by_days() {
        let d = |m, d| jiff::civil::date(2027, m, d);
        let at = |s: &str| soccer("espn:1", "x", crate::sources::time(s).unwrap());
        let full = vec![at("2027-01-21T23:30Z"); espn::LIMIT];
        // The cut is far away: later
        assert!(missing_days(&full, d(1, 1), d(1, 2)).is_empty());
        assert_eq!(
            missing_days(&full, d(1, 1), d(1, 10)),
            [d(1, 21), d(1, 22), d(1, 23)]
        );
        assert_eq!(
            missing_days(&full, d(1, 1), d(1, 29)),
            [d(1, 29), d(1, 30), d(1, 31)]
        );
        assert!(missing_days(&full[..500], d(1, 1), d(1, 20)).is_empty());
    }

    async fn scheduler(dir: &std::path::Path) -> Scheduler {
        let data = dir.display().to_string();
        let config = Config::from_lookup(|n| match n {
            "KEASCORE_DATA_DIR" => Some(data.clone()),
            "KEASCORE_FETCH" => Some("false".into()),
            _ => None,
        });
        let db = db::connect(dir).await.unwrap();
        let store = Arc::new(Store::open(db.clone(), clock::now()).await.unwrap());
        let fetch = Arc::new(Fetcher::new(db, false).await.unwrap());
        Scheduler::new(store, fetch, Arc::new(config.unwrap()))
    }

    #[tokio::test]
    async fn a_file_that_was_not_saved_is_asked_for_again_in_full() {
        let dir = tempfile::tempdir().unwrap();
        let s = scheduler(dir.path()).await;
        let url = "https://raw.githubusercontent.com/x.json";
        let key = format!("etag:{url}");
        let race = || vec![soccer("cal:1", "cal/f2", clock::now() + DAY)];
        db::set(&s.store.db, &key, &"tag").await.unwrap();
        s.save_file(url, race()).await.unwrap();
        let tag = async || db::get::<String>(&s.store.db, &key).await.unwrap();
        assert!(tag().await.is_some());
        sqlx::query("DROP TABLE events")
            .execute(&s.store.db)
            .await
            .unwrap();
        let mut changed = race();
        changed[0].venue = "new".into();
        assert!(s.save_file(url, changed).await.is_err());
        assert!(tag().await.is_none());
    }

    #[tokio::test]
    async fn a_failed_calendar_comes_again_in_an_hour() {
        let dir = tempfile::tempdir().unwrap();
        let s = scheduler(dir.path()).await;
        let now = clock::now();
        // All requests fail here. The first job is a followed league: 12 hours if it works.
        assert!(s.calendar(now).await.unwrap());
        let sql = "SELECT key FROM kv WHERE key LIKE 'at:cal:%'";
        let key: String = sqlx::query_scalar(sql)
            .fetch_one(&s.store.db)
            .await
            .unwrap();
        let key = key.trim_start_matches("at:");
        assert!(!s.due(key, 12 * HOUR, now + 50 * MINUTE).await.unwrap());
        assert!(s.due(key, 12 * HOUR, now + 61 * MINUTE).await.unwrap());
    }

    #[tokio::test]
    async fn an_old_calendar_does_not_stop_a_running_game() {
        let dir = tempfile::tempdir().unwrap();
        let s = scheduler(dir.path()).await;
        let now = clock::now();
        let game = |status, start| Event {
            status,
            ..soccer("espn:1", "soccer/eng.1", start)
        };
        s.save(vec![game(Status::Live, now - HOUR)]).await.unwrap();
        s.save_calendar(vec![game(Status::Scheduled, now - HOUR)])
            .await
            .unwrap();
        assert_eq!(s.store.event("espn:1").await.unwrap().status, Status::Live);
        // Stopped, and moved to tomorrow
        s.save_calendar(vec![game(Status::Scheduled, now + DAY)])
            .await
            .unwrap();
        assert_eq!(
            s.store.event("espn:1").await.unwrap().status,
            Status::Scheduled
        );
    }

    #[test]
    fn only_running_events_are_hot() {
        let t = 1_798_288_200_000;
        let mut e = soccer("espn:1", "soccer/eng.1", t);
        assert!(!is_hot(&e, t - HOUR));
        assert!(is_hot(&e, t + MINUTE));
        // Somebody can want the result of last night.
        assert!(is_hot(&e, t + 20 * HOUR));
        assert!(!is_hot(&e, t + 40 * HOUR));
        e.status = Status::Live;
        assert!(is_hot(&e, t + 6 * HOUR));
        e.status = Status::Finished;
        assert!(!is_hot(&e, t + MINUTE));
    }

    #[test]
    fn golf_is_read_often_only_while_somebody_plays() {
        let t = 1_798_288_200_000;
        let mut e = Event {
            sport: "golf".into(),
            league: "golf/pga".into(),
            end: Some(t + 3 * DAY),
            status: Status::Live,
            ..soccer("espn:9", "golf/pga", t)
        };
        assert!(
            is_hot(&e, t - 29 * HOUR),
            "the tee times come the day before"
        );
        assert!(is_hot(&e, t + 4 * DAY), "a playoff");
        assert!(!is_hot(&e, t + 5 * DAY));
        assert!(in_play(&e, t));
        e.paused = true;
        assert!(!in_play(&e, t), "between two rounds");
        e.session_start = Some(t + HOUR);
        assert!(!in_play(&e, t));
        assert!(in_play(&e, t + 55 * MINUTE));
        let job = live_job(&catalog::league("golf/pga").unwrap(), &e);
        assert_eq!(job, Some(Live::Golf("golf/pga", "9".into())));
    }

    #[tokio::test]
    async fn a_match_that_is_no_longer_in_its_month_goes() {
        let dir = tempfile::tempdir().unwrap();
        let s = scheduler(dir.path()).await;
        let l = catalog::league("soccer/eng.1").unwrap();
        let start = clock::now() + DAY;
        let month = espn::day(start).strftime("%Y%m").to_string();
        let (a, b) = (soccer("espn:1", l.id, start), soccer("espn:2", l.id, start));
        s.save(vec![a.clone(), b]).await.unwrap();
        let status = async |id| s.store.event(id).await.unwrap().status;
        s.remove_missing(&l, |_| true, &[]).await.unwrap();
        assert_eq!(status("espn:2").await, Status::Scheduled, "an empty answer");
        s.remove_missing(
            &l,
            |e| espn::day(e.start).strftime("%Y%m").to_string() == month,
            &[a],
        )
        .await
        .unwrap();
        assert_eq!(status("espn:1").await, Status::Scheduled);
        assert_eq!(status("espn:2").await, Status::Removed);
    }

    #[test]
    fn a_followed_team_makes_its_league_followed() {
        let f = |kind: &str, id: &str| {
            vec![Follow {
                kind: kind.into(),
                id: id.into(),
                name: String::new(),
                logo: String::new(),
                sport: String::new(),
                notify: true,
            }]
        };
        let l = |id| catalog::league(id).unwrap();
        assert!(is_followed(
            &l("football/nfl"),
            &f("team", "football/nfl:19")
        ));
        assert!(!is_followed(
            &l("football/college-football"),
            &f("team", "football/nfl:19")
        ));
        assert!(is_followed(&l("soccer/eng.fa"), &f("team", "soccer:363")));
        assert!(is_followed(&l("golf/eur"), &f("league", "golf/eur")));
    }

    #[tokio::test]
    async fn a_job_that_a_restart_stops_comes_again_in_an_hour() {
        let dir = tempfile::tempdir().unwrap();
        let s = scheduler(dir.path()).await;
        let now = clock::now();
        assert!(s.begin("teams:x", 14 * DAY, now).await.unwrap());
        drop(s);
        let s = scheduler(dir.path()).await;
        let begin = async |at| s.begin("teams:x", 14 * DAY, at).await.unwrap();
        assert!(!begin(now + 59 * MINUTE).await);
        let later = now + 61 * MINUTE;
        assert!(begin(later).await);
        s.finish("teams:x", later, Ok(())).await.unwrap();
        assert!(!begin(later + 13 * DAY).await);
        assert!(begin(later + 14 * DAY).await);
    }

    #[tokio::test]
    async fn a_match_that_moves_to_the_next_month_has_a_new_time() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = scheduler(dir.path()).await;
        let l = catalog::league("soccer/eng.1").unwrap();
        let today = clock::today();
        let first = today.first_of_month() + 1.month();
        let months = [first, first + 1.month()];
        let at = |m: Date| format!("{}T15:00Z", m + 9.days());
        let game = |id: &str, at: &str| {
            let side = |which: &str| serde_json::json!({"homeAway": which, "team": {"id": "1", "displayName": which}});
            serde_json::json!({"id": id, "date": at, "status": {"type": {"state": "pre"}}, "competitions": [{"date": at, "competitors": [side("home"), side("away")]}]})
        };
        let start = |m| crate::sources::time(&at(m)).unwrap();
        s.save(
            ["moved", "gone", "stays"]
                .map(|id| soccer(&format!("espn:{id}"), l.id, start(months[0])))
                .into(),
        )
        .await
        .unwrap();
        let this = months[0].strftime("dates=%Y%m&").to_string();
        let (a, b) = (at(months[0]), at(months[1]));
        let fetch = Fetcher::new(s.store.db.clone(), true).await.unwrap();
        let fake = move |url: &str| {
            let events = if url.contains(&this) {
                [game("stays", &a)]
            } else {
                [game("moved", &b)]
            };
            (
                200,
                serde_json::json!({"events": events})
                    .to_string()
                    .into_bytes(),
            )
        };
        assert!(fetch.fake.set(Box::new(fake)).is_ok());
        s.fetch = Arc::new(fetch);
        s.load_months(&l, &months, today).await.unwrap();

        let event = async |id| s.store.event(id).await.unwrap();
        let moved = event("espn:moved").await;
        assert_eq!(
            (moved.status, moved.start),
            (Status::Scheduled, start(months[1]))
        );
        assert_eq!(event("espn:gone").await.status, Status::Removed);
        assert_eq!(event("espn:stays").await.status, Status::Scheduled);
        let news = s.store.read().await.moments.clone();
        let news: Vec<_> = news
            .iter()
            .map(|m| (m.event.as_str(), m.kind.as_str()))
            .collect();
        assert_eq!(news, [("espn:moved", "change")]);
    }
}

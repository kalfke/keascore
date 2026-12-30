//! All events in memory, with SQLite behind them. Each change gets a sequence number, so a
//! client can ask for what changed after the last number that it saw.

use std::{collections::HashMap, sync::Arc};

use anyhow::Result;
use sqlx::SqlitePool;
use tokio::sync::{RwLock, watch};

use crate::{
    clock::DAY,
    db, diff,
    model::{Event, Follow, Moment, Settings, Status, Team},
};

/// How long the server keeps an event after its start.
const KEEP: i64 = 120 * DAY;
/// The follows of a new installation.
const DEFAULT_FOLLOWS: &str = include_str!("../follows.default.json");

pub struct Store {
    pub db: SqlitePool,
    inner: RwLock<Inner>,
    /// Wakes the clients that wait for news.
    pub changed: watch::Sender<i64>,
}

#[derive(Default)]
pub struct Inner {
    pub events: HashMap<String, Arc<Event>>,
    /// Of the last 2 days, oldest first.
    pub moments: Vec<Moment>,
    pub teams: HashMap<String, Team>,
    pub follows: Vec<Follow>,
    pub settings: Settings,
    pub seq: i64,
    /// Goes up when the follows or the settings change: then a client starts again from 0.
    pub rev: i64,
}

impl Store {
    pub async fn open(db: SqlitePool, now: i64) -> Result<Self> {
        clean_db(&db, now).await?;
        let mut inner = Inner {
            settings: db::get(&db, "settings").await?.unwrap_or_default(),
            seq: db::get(&db, "seq").await?.unwrap_or(0),
            rev: db::get(&db, "rev").await?.unwrap_or(1),
            ..Default::default()
        };
        let rows: Vec<String> = sqlx::query_scalar("SELECT data FROM events")
            .fetch_all(&db)
            .await?;
        for e in rows
            .iter()
            .filter_map(|r| serde_json::from_str::<Event>(r).ok())
        {
            inner.events.insert(e.id.clone(), Arc::new(e));
        }
        let rows: Vec<String> = sqlx::query_scalar("SELECT data FROM moments ORDER BY seq")
            .fetch_all(&db)
            .await?;
        inner.moments = rows
            .iter()
            .filter_map(|r| serde_json::from_str(r).ok())
            .collect();
        let rows: Vec<String> = sqlx::query_scalar("SELECT data FROM teams")
            .fetch_all(&db)
            .await?;
        for t in rows
            .iter()
            .filter_map(|r| serde_json::from_str::<Team>(r).ok())
        {
            inner.teams.insert(t.id.clone(), t);
        }
        if db::get::<bool>(&db, "seeded").await?.is_none() {
            for f in serde_json::from_str::<Vec<Follow>>(DEFAULT_FOLLOWS)? {
                save_follow(&db, &f).await?;
            }
            db::set(&db, "seeded", &true).await?;
        }
        let rows: Vec<String> = sqlx::query_scalar("SELECT data FROM follows")
            .fetch_all(&db)
            .await?;
        inner.follows = rows
            .iter()
            .filter_map(|r| serde_json::from_str(r).ok())
            .collect();

        Ok(Self {
            db,
            changed: watch::Sender::new(inner.seq),
            inner: RwLock::new(inner),
        })
    }

    pub async fn read(&self) -> tokio::sync::RwLockReadGuard<'_, Inner> {
        self.inner.read().await
    }

    pub async fn event(&self, id: &str) -> Option<Arc<Event>> {
        self.inner.read().await.events.get(id).cloned()
    }

    /// Stores what a source sent. Returns the number of events that changed.
    pub async fn upsert(&self, events: Vec<Event>, now: i64) -> Result<usize> {
        let mut inner = self.inner.write().await;
        let mut seq = inner.seq;
        let mut changed: Vec<Event> = Vec::new();
        // An answer can have an event two times: the second one must not be news again.
        let mut places: HashMap<String, usize> = HashMap::new();
        let mut news = Vec::new();
        for new in events {
            let place = places.get(&new.id).copied();
            let old = match place {
                Some(i) => Some(&changed[i]),
                None => inner.events.get(&new.id).map(|e| &**e),
            };
            let mut e = match old {
                None => new,
                Some(old) => {
                    let e = diff::merge(old, new);
                    if e == *old {
                        continue;
                    }
                    for mut m in diff::moments(old, &e, now) {
                        seq += 1;
                        m.seq = seq;
                        if !e.source.is_empty() {
                            m.text = [m.text.as_str(), &format!("Source: {}", e.source)]
                                .into_iter()
                                .filter(|t| !t.is_empty())
                                .collect::<Vec<_>>()
                                .join(" · ");
                        }
                        tracing::info!("{}: {} | {}", m.kind, m.title, m.text);
                        news.push(m);
                    }
                    e
                }
            };
            seq += 1;
            e.seq = seq;
            match place {
                Some(i) => changed[i] = e,
                None => {
                    places.insert(e.id.clone(), changed.len());
                    changed.push(e);
                }
            }
        }
        if changed.is_empty() {
            return Ok(0);
        }

        // The database first: a failed write must not leave a number in memory that comes again.
        let mut tx = self.db.begin().await?;
        for e in &changed {
            sqlx::query(
                "INSERT INTO events (id, start, data) VALUES (?, ?, ?)
                 ON CONFLICT(id) DO UPDATE SET start = excluded.start, data = excluded.data",
            )
            .bind(&e.id)
            .bind(e.start)
            .bind(serde_json::to_string(e)?)
            .execute(&mut *tx)
            .await?;
        }
        for m in &news {
            sqlx::query("INSERT INTO moments (seq, event_id, at, data) VALUES (?, ?, ?, ?)")
                .bind(m.seq)
                .bind(&m.event)
                .bind(m.at)
                .bind(serde_json::to_string(m)?)
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query("INSERT INTO kv (key, value) VALUES ('seq', ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
            .bind(seq.to_string())
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;

        let n = changed.len();
        for e in changed {
            inner.events.insert(e.id.clone(), Arc::new(e));
        }
        inner.moments.retain(|m| m.at > now - 2 * DAY);
        inner.moments.extend(news);
        inner.seq = seq;
        drop(inner);
        self.changed.send_replace(seq);
        Ok(n)
    }

    /// Forgets what nobody needs any more.
    pub async fn clean(&self, now: i64) -> Result<()> {
        let mut inner = self.inner.write().await;
        clean_db(&self.db, now).await?;
        inner.events.retain(|_, e| e.start >= now - KEEP);
        inner.moments.retain(|m| m.at >= now - 2 * DAY);
        let Inner {
            events, follows, ..
        } = &mut *inner;
        follows.retain(|f| f.kind != "event" || events.contains_key(&f.id));
        Ok(())
    }

    /// Events with no live source: the clock says if they run. MotoGP has live timing for the
    /// current session only. If the next session starts before its end was read, nobody sends the end.
    pub async fn tick(&self, now: i64) -> Result<()> {
        let due: Vec<Event> = {
            let inner = self.inner.read().await;
            let by_clock = inner.events.values().filter(|e| {
                !e.has_live
                    && e.tbd.is_none()
                    && matches!(e.status, Status::Scheduled | Status::Live)
            });
            let forgotten = inner.events.values().filter(|e| {
                e.has_live
                    && e.status == Status::Live
                    && e.league.starts_with("motogp/")
                    && now > e.start + e.usual_length_ms() + DAY / 12
            });
            by_clock
                .chain(forgotten)
                .filter_map(|e| {
                    let status = status_by_clock(e, now);
                    (status != e.status).then(|| Event {
                        status,
                        ..(**e).clone()
                    })
                })
                .collect()
        };
        self.upsert(due, now).await?;
        Ok(())
    }

    pub async fn add_teams(&self, teams: Vec<Team>) -> Result<()> {
        let mut inner = self.inner.write().await;
        let mut tx = self.db.begin().await?;
        let mut changed = Vec::new();
        for mut t in teams {
            if let Some(old) = inner.teams.get(&t.id) {
                t.league.clone_from(&old.league);
                if t.logo.is_empty() {
                    t.logo.clone_from(&old.logo);
                }
                if *old == t {
                    continue;
                }
            }
            sqlx::query("INSERT INTO teams (id, data) VALUES (?, ?) ON CONFLICT(id) DO UPDATE SET data = excluded.data")
                .bind(&t.id)
                .bind(serde_json::to_string(&t)?)
                .execute(&mut *tx)
                .await?;
            changed.push((t.id.clone(), t));
        }
        // The database first: a failed write must come again the next time.
        tx.commit().await?;
        inner.teams.extend(changed);
        Ok(())
    }

    pub async fn follow(&self, f: Follow) -> Result<()> {
        let mut inner = self.inner.write().await;
        save_follow(&self.db, &f).await?;
        match inner.follows.iter_mut().find(|x| x.id == f.id) {
            Some(x) => *x = f,
            None => inner.follows.push(f),
        }
        self.new_rev(&mut inner).await
    }

    /// The bells of single events go with their last favorite: an old one must not silence a
    /// match when the favorite comes back.
    pub async fn unfollow(&self, id: &str) -> Result<()> {
        let mut inner = self.inner.write().await;
        let kept: Vec<Follow> = inner
            .follows
            .iter()
            .filter(|f| f.id != id)
            .cloned()
            .collect();
        let has_use = |f: &Follow| {
            f.kind != "event" || inner.events.get(&f.id).is_some_and(|e| e.followed(&kept))
        };
        let (kept, gone): (Vec<_>, Vec<_>) = inner
            .follows
            .iter()
            .cloned()
            .partition(|f| f.id != id && has_use(f));
        let mut tx = self.db.begin().await?;
        for f in &gone {
            sqlx::query("DELETE FROM follows WHERE id = ?")
                .bind(&f.id)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        inner.follows = kept;
        self.new_rev(&mut inner).await
    }

    /// `change` gets the current settings, and nobody else can change them at the same time.
    pub async fn change_settings<E: From<anyhow::Error>>(
        &self,
        change: impl FnOnce(&Settings) -> Result<Settings, E>,
    ) -> Result<(), E> {
        let mut inner = self.inner.write().await;
        let s = change(&inner.settings)?;
        db::set(&self.db, "settings", &s).await?;
        inner.settings = s;
        Ok(self.new_rev(&mut inner).await?)
    }

    async fn new_rev(&self, inner: &mut Inner) -> Result<()> {
        inner.rev += 1;
        db::set(&self.db, "rev", &inner.rev).await?;
        self.changed.send_replace(inner.seq);
        Ok(())
    }
}

async fn clean_db(db: &SqlitePool, now: i64) -> Result<()> {
    let old = now - KEEP;
    sqlx::query("DELETE FROM events WHERE start < ?")
        .bind(old)
        .execute(db)
        .await?;
    sqlx::query("DELETE FROM moments WHERE at < ?")
        .bind(now - 2 * DAY)
        .execute(db)
        .await?;
    sqlx::query("DELETE FROM checks WHERE event_id NOT IN (SELECT id FROM events)")
        .execute(db)
        .await?;
    sqlx::query("DELETE FROM source_days WHERE day < ?")
        .bind(crate::clock::date(now - 90 * DAY).to_string())
        .execute(db)
        .await?;
    // The bells of old events
    sqlx::query(
        "DELETE FROM follows WHERE data ->> 'kind' = 'event' AND id NOT IN (SELECT id FROM events)",
    )
    .execute(db)
    .await?;
    // The times of old score requests, and match pages of the last season
    sqlx::query(
        "DELETE FROM kv WHERE (key LIKE 'at:live:%' AND CAST(value AS INTEGER) < ?1 - 86400000)
         OR (key LIKE 'cache:%' AND CAST(value ->> 'at' AS INTEGER) < ?1 - 60 * 86400000)",
    )
    .bind(now)
    .execute(db)
    .await?;
    Ok(())
}

async fn save_follow(db: &SqlitePool, f: &Follow) -> Result<()> {
    sqlx::query("INSERT INTO follows (id, data) VALUES (?, ?) ON CONFLICT(id) DO UPDATE SET data = excluded.data")
        .bind(&f.id)
        .bind(serde_json::to_string(f)?)
        .execute(db)
        .await?;
    Ok(())
}

pub fn status_by_clock(e: &Event, now: i64) -> Status {
    if now < e.start {
        Status::Scheduled
    } else if now < e.end.unwrap_or(e.start).max(e.start + e.usual_length_ms()) {
        Status::Live
    } else {
        Status::Finished
    }
}

//! All requests to public sources go through here. The rules keep KeaScore a good guest:
//!
//! * one request at a time for each host, with a pause between two requests;
//! * a limit for each host and day, which a restart does not reset;
//! * ETag and Last-Modified, so an unchanged file is not sent again;
//! * after a 429 or 403, and after repeated errors, no request to that host for a while. The
//!   wait gets longer each time, and `Retry-After` is obeyed;
//! * a refusal of one address of ESPN's API stops the requests to the other one too;
//! * a redirect or a page that is not JSON counts as an error: it can be a hidden block.
//!
//! The table `source_days` keeps the numbers of each day.

use std::{collections::HashMap, sync::Arc, time::Duration};

use anyhow::{Context, Result, anyhow, bail};
use reqwest::{StatusCode, header};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use tokio::sync::Mutex;

use crate::{clock, db};

struct Limits {
    host: &'static str,
    gap_ms: i64,
    per_day: u32,
}

/// Only these hosts are ever asked.
const HOSTS: &[Limits] = &[
    Limits {
        host: "site.api.espn.com",
        gap_ms: 2_000,
        per_day: 3_000,
    },
    Limits {
        host: "site.web.api.espn.com",
        gap_ms: 2_000,
        per_day: 500,
    },
    Limits {
        host: "api.motogp.pulselive.com",
        gap_ms: 5_000,
        per_day: 500,
    },
    // The free key allows 30 a minute. This is 8 a minute.
    Limits {
        host: "www.thesportsdb.com",
        gap_ms: 7_500,
        per_day: 300,
    },
    Limits {
        host: "raw.githubusercontent.com",
        gap_ms: 5_000,
        per_day: 60,
    },
    // The backups: used only while the first source does not answer.
    // SportScore allows about 10 000 a day.
    Limits {
        host: "sportscore.com",
        gap_ms: 2_000,
        per_day: 3_000,
    },
    Limits {
        host: "api-web.nhle.com",
        gap_ms: 2_000,
        per_day: 1_000,
    },
    Limits {
        host: "statsapi.mlb.com",
        gap_ms: 2_000,
        per_day: 1_000,
    },
    Limits {
        host: "api.openligadb.de",
        gap_ms: 2_000,
        per_day: 1_000,
    },
    // It allows 500 an hour.
    Limits {
        host: "api.jolpi.ca",
        gap_ms: 3_000,
        per_day: 100,
    },
    // Logos: each is asked for once, and then kept.
    Limits {
        host: "a.espncdn.com",
        gap_ms: 150,
        per_day: 2_000,
    },
    Limits {
        host: "r2.thesportsdb.com",
        gap_ms: 500,
        per_day: 500,
    },
];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HostState {
    pub day: String,
    pub today: u32,
    pub failures: u32,
    pub blocked_until: i64,
    pub last: i64,
    pub last_error: String,
    /// How many answers in a row were not JSON
    pub unreadable: u32,
}

#[derive(Serialize)]
pub struct HostReport {
    pub host: &'static str,
    pub per_day: u32,
    #[serde(flatten)]
    pub state: HostState,
}

/// The requests to one source on one day. `errors` are without the refused ones (429 and 403).
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct SourceDay {
    pub host: String,
    pub day: String,
    pub requests: i64,
    pub errors: i64,
    pub refused: i64,
    /// The last error of the day
    pub error: String,
    pub error_at: i64,
}

pub struct Fetcher {
    client: reqwest::Client,
    db: SqlitePool,
    enabled: bool,
    hosts: HashMap<&'static str, Arc<Mutex<HostState>>>,
    /// The last state of each host, to read while a request holds the lock.
    seen: std::sync::Mutex<HashMap<&'static str, HostState>>,
    #[cfg(test)]
    pub fake: std::sync::OnceLock<Fake>,
}

/// Tests: gives the status and the body for an address, and no request leaves the computer.
#[cfg(test)]
pub type Fake = Box<dyn Fn(&str) -> (u16, Vec<u8>) + Send + Sync>;

/// The status, the tag, `Retry-After` and the body.
type Received = (StatusCode, Tag, Option<String>, Vec<u8>);

/// The answer of a source that is not an error.
pub enum Answer {
    New(Vec<u8>),
    /// 304: the same as the last time.
    Unchanged,
}

impl Fetcher {
    pub async fn new(db: SqlitePool, enabled: bool) -> Result<Self> {
        let mut hosts = HashMap::new();
        let mut seen = HashMap::new();
        for l in HOSTS {
            let state: HostState = db::get(&db, &format!("host:{}", l.host))
                .await?
                .unwrap_or_default();
            // The first start with the history: the requests of today are known.
            if state.today > 0 {
                sqlx::query(
                    "INSERT OR IGNORE INTO source_days (host, day, requests) VALUES (?, ?, ?)",
                )
                .bind(l.host)
                .bind(&state.day)
                .bind(state.today)
                .execute(&db)
                .await?;
            }
            seen.insert(l.host, state.clone());
            hosts.insert(l.host, Arc::new(Mutex::new(state)));
        }
        Ok(Self {
            client: reqwest::Client::builder()
                .user_agent("KeaScore/0.1 (personal score tracker)")
                .timeout(Duration::from_secs(30))
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
            db,
            enabled,
            hosts,
            seen: seen.into(),
            #[cfg(test)]
            fake: std::sync::OnceLock::new(),
        })
    }

    pub fn report(&self) -> Vec<HostReport> {
        let seen = self.seen.lock().unwrap();
        HOSTS
            .iter()
            .map(|l| {
                let mut state = seen[l.host].clone();
                if state.day != today() {
                    state.today = 0;
                }
                HostReport {
                    host: l.host,
                    per_day: l.per_day,
                    state,
                }
            })
            .collect()
    }

    /// More than 60 % of the day's limit is used: the caller must slow down.
    pub fn is_busy(&self, host: &str) -> bool {
        self.report()
            .iter()
            .any(|r| r.host == host && r.state.today * 10 > r.per_day * 6)
    }

    /// False while the host has a pause after an error, or when its limit of the day is used.
    /// The caller then keeps its job for later.
    pub fn is_ready(&self, host: &str) -> bool {
        let now = clock::now();
        if self.refused_until(host, now).is_some() {
            return false;
        }
        let blocked = |r: &HostReport| now < r.state.blocked_until || r.state.today >= r.per_day;
        !self.report().iter().any(|r| r.host == host && blocked(r))
    }

    /// The end of the pause, if this source or another address of the same owner refused a request.
    fn refused_until(&self, host: &str, now: i64) -> Option<i64> {
        let same = |h: &str| h == host || is_espn_api(h) && is_espn_api(host);
        let seen = self.seen.lock().unwrap();
        seen.iter()
            .filter(|(h, s)| same(h) && s.is_refused() && now < s.blocked_until)
            .map(|(_, s)| s.blocked_until)
            .max()
    }

    /// The days of the last month, the newest first.
    pub async fn history(&self) -> Result<Vec<SourceDay>> {
        let from = clock::today() - jiff::Span::new().days(30);
        let sql = "SELECT * FROM source_days WHERE day > ? ORDER BY day DESC, host";
        let rows = sqlx::query_as(sql).bind(from.to_string());
        Ok(rows.fetch_all(&self.db).await?)
    }

    /// Adds to the numbers of the day. `failed`: the request ended with an error.
    async fn count(
        &self,
        host: &str,
        state: &HostState,
        requests: u32,
        failed: bool,
    ) -> Result<()> {
        let refused = failed && state.is_refused();
        sqlx::query(
            "INSERT INTO source_days (host, day, requests, errors, refused, error, error_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(host, day) DO UPDATE SET requests = requests + ?3, errors = errors + ?4, refused = refused + ?5,
                error = CASE WHEN ?7 > 0 THEN ?6 ELSE error END, error_at = max(error_at, ?7)",
        )
        .bind(host)
        .bind(&state.day)
        .bind(requests)
        .bind(failed && !refused)
        .bind(refused)
        .bind(if failed { state.last_error.as_str() } else { "" })
        .bind(if failed { clock::now() } else { 0 })
        .execute(&self.db)
        .await?;
        Ok(())
    }

    /// The JSON of an answer. Something else can be a hidden block, so the host gets a pause.
    /// An empty answer is none: some sources have nothing to say at times.
    async fn read(&self, url: &str, body: &[u8]) -> Result<serde_json::Value> {
        let value = parse(url, body);
        let host = reqwest::Url::parse(url)?;
        let host = host.host_str().unwrap_or_default();
        let Some((host, state)) = self.hosts.get_key_value(host) else {
            return value;
        };
        let mut state = state.lock().await;
        if value.is_ok() {
            state.unreadable = 0;
        } else if !body.is_empty() {
            // The status was good, so `failures` starts at 0 each time.
            state.failures = state.unreadable;
            state.unreadable += 1;
            state.failed(None, "the answer is not JSON".into());
            self.keep(host, &state).await?;
            self.count(host, &state, 0, true).await?;
        }
        value
    }

    async fn keep(&self, host: &'static str, state: &HostState) -> Result<()> {
        self.seen.lock().unwrap().insert(host, state.clone());
        db::set(&self.db, &format!("host:{host}"), state).await
    }

    pub async fn json(&self, url: &str) -> Result<serde_json::Value> {
        match self.get(url, false).await? {
            Answer::New(b) => self.read(url, &b).await,
            Answer::Unchanged => bail!("{url}: unexpected 304"),
        }
    }

    /// The answers for all addresses, or the first error.
    pub async fn all(&self, urls: &[String]) -> Result<Vec<serde_json::Value>> {
        let mut out = Vec::new();
        for url in urls {
            out.push(self.json(url).await?);
        }
        Ok(out)
    }

    /// None if the source says that the document did not change.
    pub async fn json_if_new(&self, url: &str) -> Result<Option<serde_json::Value>> {
        match self.get(url, true).await? {
            Answer::New(b) => {
                let value = self.read(url, &b).await;
                if value.is_err() {
                    self.forget(url).await?;
                }
                value.map(Some)
            }
            Answer::Unchanged => Ok(None),
        }
    }

    /// The content was not stored: without this, the next answer is "not changed", and it stays missing.
    pub async fn forget(&self, url: &str) -> Result<()> {
        sqlx::query("DELETE FROM kv WHERE key = ?")
            .bind(format!("etag:{url}"))
            .execute(&self.db)
            .await?;
        Ok(())
    }

    /// Tests: ends the pause of all hosts after an error.
    #[cfg(test)]
    pub async fn no_pause(&self) {
        for (host, state) in &self.hosts {
            let mut state = state.lock().await;
            state.blocked_until = 0;
            self.seen.lock().unwrap().insert(host, state.clone());
        }
    }

    #[cfg(test)]
    fn fake(&self, url: &str) -> Option<Received> {
        let (status, body) = (self.fake.get().expect("a test sends no real request"))(url);
        Some((
            StatusCode::from_u16(status).unwrap(),
            Tag {
                etag: Some("test".into()),
                modified: None,
            },
            None,
            body,
        ))
    }

    #[cfg(not(test))]
    #[allow(clippy::unused_self)]
    fn fake(&self, _: &str) -> Option<Received> {
        None
    }

    pub async fn get(&self, url: &str, conditional: bool) -> Result<Answer> {
        if !self.enabled {
            bail!("requests to sources are off (KEASCORE_FETCH)");
        }
        let parsed = reqwest::Url::parse(url)?;
        let host = parsed.host_str().unwrap_or_default();
        let limits = HOSTS
            .iter()
            .find(|l| l.host == host && parsed.scheme() == "https")
            .ok_or_else(|| anyhow!("{host} is not a known source"))?;

        // The lock is held during the request: one at a time for each host.
        let mut state = self.hosts[limits.host].lock().await;
        let now = clock::now();
        if state.day != today() {
            state.day = today();
            state.today = 0;
        }
        if let Some(until) = self
            .refused_until(limits.host, now)
            .filter(|_| now >= state.blocked_until)
        {
            let s = (until - now) / 1000;
            bail!(
                "{host}: waiting {s} s, because another address of this source refused a request"
            );
        }
        if now < state.blocked_until {
            let s = (state.blocked_until - now) / 1000;
            bail!(
                "{host}: waiting {s} s after an error ({})",
                state.last_error
            );
        }
        if state.today >= limits.per_day {
            bail!(
                "{host}: the limit of {} requests a day is reached",
                limits.per_day
            );
        }
        let wait = state.last + limits.gap_ms - now;
        let fake = self.fake(url);
        if wait > 0 && fake.is_none() {
            tokio::time::sleep(Duration::from_millis(wait.min(limits.gap_ms) as u64)).await;
        }

        let tag_key = format!("etag:{url}");
        let known: Option<Tag> = if conditional {
            db::get(&self.db, &tag_key).await?
        } else {
            None
        };
        state.today += 1;
        let failures = state.failures;
        let sent = match fake {
            Some(answer) => Ok(answer),
            None => send(&self.client, parsed.clone(), known).await,
        };
        state.last = clock::now();

        // The error text of reqwest has the URL; the key of TheSportsDB can be in it.
        let result = match sent {
            Err(e) => {
                state.failed(None, e.without_url().to_string());
                Err(anyhow!("{host}: {}", state.last_error))
            }
            Ok((s, tag, _, body)) if s.is_success() => {
                state.failures = 0;
                state.last_error.clear();
                if conditional && (tag.etag.is_some() || tag.modified.is_some()) {
                    db::set(&self.db, &tag_key, &tag).await?;
                }
                Ok(Answer::New(body))
            }
            Ok((StatusCode::NOT_MODIFIED, ..)) => {
                state.failures = 0;
                Ok(Answer::Unchanged)
            }
            Ok((s, _, retry, _)) => {
                // Other 4xx: this one address is wrong, and the host is well.
                // A redirect can lead to a page for a block. A logo can have a new address.
                let moved = s.is_redirection() && !parsed.path().ends_with(".png");
                if s.is_server_error()
                    || moved
                    || matches!(s, StatusCode::TOO_MANY_REQUESTS | StatusCode::FORBIDDEN)
                {
                    let secs = retry.and_then(|r| retry_after(&r, clock::now()));
                    state.failed(Some((s, secs)), format!("HTTP {s}"));
                }
                Err(anyhow!("{host}{}: HTTP {s}", clean_path(parsed.path())))
            }
        };
        self.keep(limits.host, &state).await?;
        let failed = state.failures > failures;
        self.count(limits.host, &state, 1, failed).await?;
        result
    }
}

/// `known`: the tag of the copy that is here already.
async fn send(
    client: &reqwest::Client,
    url: reqwest::Url,
    known: Option<Tag>,
) -> reqwest::Result<Received> {
    let mut req = client.get(url);
    if let Some(tag) = known {
        if let Some(v) = tag.etag {
            req = req.header(header::IF_NONE_MATCH, v);
        }
        if let Some(v) = tag.modified {
            req = req.header(header::IF_MODIFIED_SINCE, v);
        }
    }
    let res = req.send().await?;
    let status = res.status();
    let head = |n: header::HeaderName| {
        let v = res.headers().get(n)?;
        Some(v.to_str().ok()?.to_owned())
    };
    let tag = Tag {
        etag: head(header::ETAG),
        modified: head(header::LAST_MODIFIED),
    };
    let retry = head(header::RETRY_AFTER);
    let body = res.bytes().await?;
    Ok((status, tag, retry, body.to_vec()))
}

/// `Retry-After` in seconds: it is a number, or a date like `Wed, 21 Oct 2026 07:28:00 GMT`.
fn retry_after(text: &str, now: i64) -> Option<i64> {
    let text = text.trim();
    text.parse().ok().or_else(|| {
        let until = jiff::fmt::rfc2822::parse(text).ok()?;
        let ms = until.timestamp().as_millisecond() - now;
        Some((ms / 1000).max(0))
    })
}

/// ESPN has one address for the scores, and one for golf.
fn is_espn_api(host: &str) -> bool {
    host.ends_with(".api.espn.com")
}

impl HostState {
    /// The last error is a 429 or a 403.
    fn is_refused(&self) -> bool {
        self.last_error.starts_with("HTTP 429") || self.last_error.starts_with("HTTP 403")
    }

    fn failed(&mut self, http: Option<(StatusCode, Option<i64>)>, error: String) {
        self.failures += 1;
        self.last_error = error;
        let refused = matches!(
            http,
            Some((StatusCode::TOO_MANY_REQUESTS | StatusCode::FORBIDDEN, _))
        );
        // Refused: 15 min, 30 min, 1 h ... 24 h. Other errors: 1 min, 2 min ... 1 h.
        let (base, max) = if refused { (900, 86_400) } else { (60, 3_600) };
        let mut secs = (base << (self.failures - 1).min(10)).min(max);
        if let Some((_, Some(retry))) = http {
            secs = secs.max(retry.clamp(0, 86_400));
        }
        self.blocked_until = clock::now() + secs * 1000;
        tracing::warn!("{}; next request in {secs} s", self.last_error);
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Tag {
    etag: Option<String>,
    modified: Option<String>,
}

fn today() -> String {
    clock::today().to_string()
}

/// Without the key of TheSportsDB.
fn clean_path(path: &str) -> String {
    match path.strip_prefix("/api/v1/json/") {
        Some(rest) => format!("/{}", rest.split_once('/').map_or("", |r| r.1)),
        None => path.to_owned(),
    }
}

fn parse(url: &str, bytes: &[u8]) -> Result<serde_json::Value> {
    let path = reqwest::Url::parse(url)?;
    serde_json::from_slice(bytes)
        .with_context(|| format!("{}: not valid JSON", clean_path(path.path())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_waits_longer_each_time_and_obeys_retry_after() {
        let wait = |s: &HostState| (s.blocked_until - clock::now()) / 1000;
        let mut s = HostState::default();
        s.failed(Some((StatusCode::TOO_MANY_REQUESTS, None)), "429".into());
        assert!((890..=900).contains(&wait(&s)));
        s.failed(
            Some((StatusCode::TOO_MANY_REQUESTS, Some(7200))),
            "429".into(),
        );
        assert!((7190..=7200).contains(&wait(&s)));
        for _ in 0..40 {
            s.failed(Some((StatusCode::FORBIDDEN, None)), "403".into());
        }
        assert!((86_390..=86_400).contains(&wait(&s)));
    }

    #[test]
    fn retry_after_is_a_number_or_a_date() {
        let now = crate::sources::time("2026-10-21T07:00:00Z").unwrap();
        let wait = |s: &str| retry_after(s, now);
        assert_eq!(wait("120"), Some(120));
        assert_eq!(wait("Wed, 21 Oct 2026 07:28:00 GMT"), Some(28 * 60));
        assert_eq!(wait("Wed, 21 Oct 2026 06:00:00 GMT"), Some(0));
        assert_eq!(wait("soon"), None);
    }

    #[tokio::test]
    async fn a_real_request_sends_the_tag_and_reads_the_headers() {
        use axum::{http::HeaderMap, routing::get};
        let same = |h: HeaderMap| async move {
            let sent = |n| h.get(n).and_then(|v| v.to_str().ok()).unwrap_or("-");
            if sent(header::IF_NONE_MATCH) == "\"1\"" && sent(header::IF_MODIFIED_SINCE) == "then" {
                return (StatusCode::NOT_MODIFIED, HeaderMap::new(), "");
            }
            let mut out = HeaderMap::new();
            out.insert(header::ETAG, "\"1\"".parse().unwrap());
            out.insert(header::LAST_MODIFIED, "then".parse().unwrap());
            (StatusCode::OK, out, "body")
        };
        let app = axum::Router::new().route("/file", get(same)).route(
            "/busy",
            get(|| async { (StatusCode::TOO_MANY_REQUESTS, [(header::RETRY_AFTER, "70")]) }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await });
        let url = |p: &str| reqwest::Url::parse(&format!("{base}{p}")).unwrap();
        let client = reqwest::Client::new();

        let (status, tag, retry, body) = send(&client, url("/file"), None).await.unwrap();
        assert_eq!((status, retry), (StatusCode::OK, None));
        assert_eq!(body, b"body");
        assert_eq!(tag.etag.as_deref(), Some("\"1\""));
        let again = send(&client, url("/file"), Some(tag)).await.unwrap();
        assert_eq!(again.0, StatusCode::NOT_MODIFIED);
        let busy = send(&client, url("/busy"), None).await.unwrap();
        assert_eq!(
            (busy.0, busy.2.as_deref()),
            (StatusCode::TOO_MANY_REQUESTS, Some("70"))
        );
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
        assert!(send(&client, url("/file"), None).await.is_err());
    }

    #[tokio::test]
    async fn an_unchanged_file_is_not_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let db = db::connect(dir.path()).await.unwrap();
        let f = Fetcher::new(db, true).await.unwrap();
        assert!(f.fake.set(Box::new(|_| (304, vec![]))).is_ok());
        let url = "https://raw.githubusercontent.com/x.json";
        assert!(f.json_if_new(url).await.unwrap().is_none());
        assert!(f.json(url).await.is_err(), "nobody asked for the tag");
        assert!(f.is_ready("raw.githubusercontent.com"));
    }

    #[tokio::test]
    async fn unknown_hosts_and_plain_http_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let db = db::connect(dir.path()).await.unwrap();
        let f = Fetcher::new(db, true).await.unwrap();
        assert!(f.get("https://127.0.0.1/x", false).await.is_err());
        assert!(f.get("http://site.api.espn.com/x", false).await.is_err());
    }

    #[tokio::test]
    async fn the_day_limit_and_a_block_send_no_request() {
        let dir = tempfile::tempdir().unwrap();
        let db = db::connect(dir.path()).await.unwrap();
        let full = HostState {
            day: today(),
            today: 60,
            ..Default::default()
        };
        db::set(&db, "host:raw.githubusercontent.com", &full)
            .await
            .unwrap();
        let blocked = HostState {
            blocked_until: i64::MAX,
            ..Default::default()
        };
        db::set(&db, "host:www.thesportsdb.com", &blocked)
            .await
            .unwrap();
        let f = Fetcher::new(db, true).await.unwrap();
        let err = |r: Result<Answer>| r.err().unwrap().to_string();
        assert!(err(f.get("https://raw.githubusercontent.com/x", false).await).contains("limit"));
        assert!(err(f.get("https://www.thesportsdb.com/x", false).await).contains("waiting"));
        assert!(!f.is_ready("raw.githubusercontent.com") && !f.is_ready("www.thesportsdb.com"));
        assert!(f.is_ready("site.api.espn.com"));
    }

    async fn fetcher(dir: &tempfile::TempDir, answer: fn(&str) -> (u16, Vec<u8>)) -> Fetcher {
        let db = db::connect(dir.path()).await.unwrap();
        let f = Fetcher::new(db, true).await.unwrap();
        assert!(f.fake.set(Box::new(answer)).is_ok());
        f
    }

    #[tokio::test]
    async fn the_history_stays_after_a_new_start() {
        let dir = tempfile::tempdir().unwrap();
        let answer = |url: &str| match url {
            u if u.ends_with("/ok") => (200, b"{}".to_vec()),
            u if u.ends_with("/none") => (404, vec![]),
            u if u.ends_with("/empty") => (200, vec![]),
            u if u.ends_with("/page") => (200, b"<html>".to_vec()),
            u if u.ends_with("/moved") => (302, vec![]),
            _ => (429, vec![]),
        };
        let f = fetcher(&dir, answer).await;
        let base = "https://statsapi.mlb.com";
        for path in ["ok", "none", "empty", "page", "moved", "busy"] {
            let _ = f.json(&format!("{base}/{path}")).await;
            assert_eq!(
                f.is_ready("statsapi.mlb.com"),
                matches!(path, "ok" | "none" | "empty"),
                "{path}"
            );
            f.no_pause().await;
        }
        assert!(f.json(&format!("{base}/ok")).await.is_ok());
        let f = fetcher(&dir, answer).await;
        let days = f.history().await.unwrap();
        assert_eq!(days.len(), 1);
        let d = &days[0];
        assert_eq!((d.requests, d.errors, d.refused), (7, 2, 1));
        assert!(d.error.starts_with("HTTP 429") && d.error_at > 0, "{d:?}");
        assert_eq!(d.day, today());
    }

    #[tokio::test]
    async fn the_pause_after_a_page_gets_longer() {
        let dir = tempfile::tempdir().unwrap();
        let answer = |url: &str| {
            (
                200,
                if url.ends_with("/ok") { "{}" } else { "<html>" }.into(),
            )
        };
        let f = fetcher(&dir, answer).await;
        let wait = async |path: &str| {
            let _ = f.json(&format!("https://statsapi.mlb.com/{path}")).await;
            let until = f
                .report()
                .iter()
                .find(|r| r.host == "statsapi.mlb.com")
                .unwrap()
                .state
                .blocked_until;
            f.no_pause().await;
            (until - clock::now() + 500) / 1000
        };
        assert_eq!(
            (wait("a").await, wait("a").await, wait("a").await),
            (60, 120, 240)
        );
        assert!(wait("ok").await < 0);
        assert_eq!(wait("a").await, 60);
    }

    #[tokio::test]
    async fn the_first_start_knows_the_requests_of_today() {
        let dir = tempfile::tempdir().unwrap();
        let db = db::connect(dir.path()).await.unwrap();
        let state = HostState {
            day: today(),
            today: 428,
            ..Default::default()
        };
        db::set(&db, "host:site.api.espn.com", &state)
            .await
            .unwrap();
        for _ in 0..2 {
            let f = Fetcher::new(db.clone(), true).await.unwrap();
            assert_eq!(f.history().await.unwrap()[0].requests, 428);
        }
    }

    #[tokio::test]
    async fn a_refusal_of_espn_stops_both_addresses() {
        let dir = tempfile::tempdir().unwrap();
        let answer = |url: &str| {
            if url.contains("site.api") {
                (403, vec![])
            } else {
                (200, b"{}".to_vec())
            }
        };
        let f = fetcher(&dir, answer).await;
        let golf = "https://site.web.api.espn.com/golf";
        assert!(f.json(golf).await.is_ok());
        assert!(f.json("https://site.api.espn.com/x").await.is_err());
        let e = f.json(golf).await.unwrap_err().to_string();
        assert!(e.contains("another address"), "{e}");
        assert!(!f.is_ready("site.web.api.espn.com") && !f.is_ready("site.api.espn.com"));
        assert!(f.is_ready("statsapi.mlb.com") && f.is_ready("a.espncdn.com"));
        f.no_pause().await;
        assert!(f.json(golf).await.is_ok());
    }
}

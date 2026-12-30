//! The browser client: static files compiled into the binary. Also the logos of the teams:
//! the server asks for each one once and keeps it, so a browser never asks a source.

use std::{path::Path, time::Duration};

use axum::{
    Router,
    extract::{Query, State},
    http::{HeaderValue, header},
    response::IntoResponse,
    routing::get,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::{
    AppState,
    error::{ApiError, ApiResult},
    fetch::Answer,
};

macro_rules! asset {
    ($file:literal, $mime:literal) => {
        get(|| async {
            (
                [
                    (header::CONTENT_TYPE, HeaderValue::from_static($mime)),
                    (header::CACHE_CONTROL, HeaderValue::from_static("no-cache")),
                ],
                include_str!(concat!("../static/", $file)),
            )
                .into_response()
        })
    };
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/", asset!("index.html", "text/html; charset=utf-8"))
        .route(
            "/app.js",
            asset!("app.js", "text/javascript; charset=utf-8"),
        )
        .route(
            "/view.js",
            asset!("view.js", "text/javascript; charset=utf-8"),
        )
        .route("/style.css", asset!("style.css", "text/css; charset=utf-8"))
        .route("/icon.svg", asset!("icon.svg", "image/svg+xml"))
        .route("/logo", get(logo))
}

#[derive(Deserialize)]
struct LogoQuery {
    u: String,
    /// `1`: the version for a dark page, if there is one.
    dark: Option<u8>,
}

/// The address of a small version of the picture, if it is on a known host.
fn small(url: &str) -> Option<String> {
    let plain = |s: &str| {
        s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-".contains(c))
    };
    if let Some(path) = url
        .strip_prefix("https://a.espncdn.com/")
        .filter(|p| plain(p))
    {
        return Some(format!(
            "https://a.espncdn.com/combiner/i?img=/{path}&w=128&h=128"
        ));
    }
    let path = url
        .strip_prefix("https://r2.thesportsdb.com/images/")
        .filter(|p| plain(p))?;
    Some(format!("https://r2.thesportsdb.com/images/{path}/tiny"))
}

async fn logo(
    State(st): State<AppState>,
    Query(q): Query<LogoQuery>,
) -> ApiResult<impl IntoResponse> {
    // ESPN has light versions of dark logos in another folder.
    let has_dark = ["teamlogos", "leaguelogos"]
        .iter()
        .any(|d| q.u.starts_with(&format!("https://a.espncdn.com/i/{d}/")));
    if q.dark == Some(1) && has_dark {
        let dark = q.u.replace("/500/", "/500-dark/");
        if dark != q.u && !q.u.contains("/countries/") {
            match picture(&st, &dark).await {
                Err(ApiError::NotFound) => {}
                // Not the light one after a short error: the phone would keep it for a long time.
                found => return found,
            }
        }
    }
    picture(&st, &q.u).await
}

async fn picture(st: &AppState, url: &str) -> ApiResult<impl IntoResponse + use<>> {
    let url = small(url).ok_or_else(|| ApiError::BadRequest("not a known picture host".into()))?;
    let digest = Sha256::digest(url.as_bytes());
    let name: String = digest.iter().take(16).map(|b| format!("{b:02x}")).collect();
    let dir = st.config.data_dir.join("logos");
    let path = dir.join(name);
    let bytes = match kept(&path).await {
        Some(b) => b,
        None => download(st, &url, &dir, &path).await?,
    };
    if !is_png(&bytes) {
        return Err(ApiError::NotFound);
    }
    Ok((
        [
            (header::CONTENT_TYPE, HeaderValue::from_static("image/png")),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=2592000, immutable"),
            ),
        ],
        bytes,
    ))
}

fn is_png(b: &[u8]) -> bool {
    b.starts_with(b"\x89PNG")
}

/// What to keep when the source does not have a picture, and when it sent something else.
const MISSING: &[u8] = b"";
const UNREADABLE: &[u8] = b"?";

/// The file, if it is still good. A picture stays. A source can get a missing one later, and
/// a page for an error goes away soon.
async fn kept(path: &Path) -> Option<Vec<u8>> {
    let b = tokio::fs::read(path).await.ok()?;
    if is_png(&b) {
        return Some(b);
    }
    let changed = tokio::fs::metadata(path).await.ok()?.modified().ok()?;
    let hours = if b == MISSING { 7 * 24 } else { 1 };
    let age = changed.elapsed().unwrap_or_default();
    (age < Duration::from_secs(hours * 3600)).then_some(b)
}

/// Reads a picture from its source and keeps it. A page asks for the same logo many times at
/// once: only the first one makes a request.
async fn download(st: &AppState, url: &str, dir: &Path, path: &Path) -> ApiResult<Vec<u8>> {
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one = ONE.lock().await;
    if let Some(b) = kept(path).await {
        return Ok(b);
    }
    let b = match st.fetch.get(url, false).await {
        Ok(Answer::New(b)) if is_png(&b) => b,
        Ok(_) => UNREADABLE.into(),
        Err(e) if e.to_string().ends_with("404 Not Found") => MISSING.into(),
        Err(e) => return Err(ApiError::Source(format!("{e:#}"))),
    };
    // With a new name first: a file that is half written would look like a missing picture.
    let part = path.with_extension("part");
    let write = async {
        tokio::fs::create_dir_all(dir).await?;
        tokio::fs::write(&part, &b).await?;
        tokio::fs::rename(&part, path).await
    };
    write.await.map_err(anyhow::Error::from)?;
    Ok(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_hosts() {
        assert!(small("https://a.espncdn.com/i/teamlogos/soccer/500/363.png").is_some());
        assert!(small("https://r2.thesportsdb.com/images/media/team/badge/x.png").is_some());
        assert!(small("https://a.espncdn.com.example.org/x.png").is_none());
        assert!(small("https://a.espncdn.com/x.png&img=http://127.0.0.1").is_none());
        assert!(small("http://127.0.0.1/x.png").is_none());
    }

    #[test]
    fn the_logos_of_the_leagues_are_on_a_known_host() {
        let logos: Vec<_> = crate::catalog::leagues()
            .map(|l| l.info().logo)
            .filter(|l| !l.is_empty())
            .collect();
        assert!(logos.len() > 40);
        assert!(logos.iter().all(|l| small(l).is_some()));
    }
}

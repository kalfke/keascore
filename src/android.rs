//! The Android app for download, so that the app can update itself. The folder
//! `KEASCORE_APK_DIR` holds `keascore.apk` and `keascore.json` (its build information),
//! as `./gradlew :app:publishApk` makes them. Both are read for each request: a
//! new app needs no restart. No sign-in is needed, as for the web client's files.

use std::path::Path;

use anyhow::Context;
use axum::{
    Json, Router,
    extract::State,
    http::{HeaderValue, header},
    routing::{get, get_service},
};
use serde::{Deserialize, Serialize};
use tower_http::{services::ServeFile, set_header::SetResponseHeaderLayer};

use crate::{
    AppState,
    error::{ApiError, ApiResult},
};

#[derive(Serialize, Deserialize)]
pub struct Release {
    /// Android's version number: a higher one is a newer app.
    version_code: u32,
    version_name: String,
    /// The git commit of the last change to the app, and its time (ISO 8601).
    commit: String,
    built_at: String,
    size: u64,
    /// Of the APK, in lowercase hex.
    sha256: String,
}

/// `GET /api/v1/android`: the build information of the APK, or 404 if there is none.
pub async fn latest(State(st): State<AppState>) -> ApiResult<Json<Release>> {
    let path = st.config.apk_dir.join("keascore.json");
    let text = match tokio::fs::read(&path).await {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(ApiError::NotFound),
        read => read.with_context(|| format!("cannot read {}", path.display()))?,
    };
    let release = serde_json::from_slice(&text)
        .with_context(|| format!("{} is not valid", path.display()))?;
    Ok(Json(release))
}

/// `GET /keascore.apk`
pub fn download(apk_dir: &Path) -> Router<AppState> {
    let file = get_service(ServeFile::new(apk_dir.join("keascore.apk"))).layer(
        SetResponseHeaderLayer::overriding(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-cache"),
        ),
    );
    Router::new().route("/keascore.apk", file)
}

pub fn api() -> Router<AppState> {
    Router::new().route("/android", get(latest))
}

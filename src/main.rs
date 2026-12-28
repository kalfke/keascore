mod android;
mod api;
mod audit;
mod catalog;
mod clock;
mod config;
mod db;
mod diff;
mod error;
mod fetch;
mod model;
mod sched;
mod sources;
mod store;
mod web;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use anyhow::{Context, Result};
use axum::{
    Router,
    extract::DefaultBodyLimit,
    http::{HeaderName, HeaderValue, header},
    routing::get,
};
use tower_http::{
    compression::CompressionLayer, set_header::SetResponseHeaderLayer, trace::TraceLayer,
};

use crate::{config::Config, fetch::Fetcher, sched::Scheduler, store::Store};

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub store: Arc<Store>,
    pub fetch: Arc<Fetcher>,
    pub sched: Arc<Scheduler>,
    pub pages: Arc<api::Pages>,
}

impl AppState {
    pub async fn new(config: Config) -> Result<Self> {
        let config = Arc::new(config);
        let db = db::connect(&config.data_dir).await?;
        let now = clock::now();
        let store = Arc::new(Store::open(db.clone(), now).await?);
        let fetch = Arc::new(Fetcher::new(db, config.fetch).await?);
        let sched = Arc::new(Scheduler::new(store.clone(), fetch.clone(), config.clone()));
        Ok(Self {
            config,
            store,
            fetch,
            sched,
            pages: Arc::default(),
        })
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "keascore=info,tower_http=warn".into()),
        )
        .init();

    let config = Config::from_env()?;
    let listener = tokio::net::TcpListener::bind(config.bind)
        .await
        .with_context(|| format!("cannot listen on {}", config.bind))?;
    serve(listener, config, shutdown_signal()).await
}

async fn serve(
    listener: tokio::net::TcpListener,
    config: Config,
    stop: impl Future<Output = ()>,
) -> Result<()> {
    let state = AppState::new(config).await?;
    let worker = tokio::spawn(state.sched.clone().run());
    tracing::info!("listening on http://{}", listener.local_addr()?);
    // A phone can wait 50 s for news; the shutdown does not wait for it.
    tokio::select! {
        served = axum::serve(listener, router(state)) => served?,
        () = stop => tracing::info!("shutting down"),
    }
    worker.abort();
    Ok(())
}

fn router(state: AppState) -> Router {
    let api = Router::new()
        .merge(api::routes())
        .merge(android::api())
        .layer(DefaultBodyLimit::max(16 * 1024));

    Router::new()
        .nest("/api/v1", api)
        .route("/healthz", get(|| async { "ok" }))
        .merge(web::routes())
        .layer(CompressionLayer::new())
        // After the compression: an APK is compressed already, and the size is sent.
        .merge(android::download(&state.config.apk_dir))
        .layer(SetResponseHeaderLayer::overriding(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(
                "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; \
                 connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'",
            ),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            HeaderName::from_static("referrer-policy"),
            HeaderValue::from_static("no-referrer"),
        ))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! { _ = ctrl_c => {}, _ = term => {} }
}

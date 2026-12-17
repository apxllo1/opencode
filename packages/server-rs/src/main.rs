use std::{error::Error, net::SocketAddr, sync::Arc, time::Instant};

use axum::{extract::State, routing::get, Json, Router};
use serde::Serialize;
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

#[derive(Clone)]
struct AppState {
    started_at: Instant,
}

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
}

#[derive(Serialize)]
struct MetadataResponse {
    name: &'static str,
    version: &'static str,
    implementation: &'static str,
    uptime_seconds: u64,
}

async fn health() -> Json<HealthResponse> {
    Json(HealthResponse { status: "ok" })
}

async fn metadata(State(state): State<Arc<AppState>>) -> Json<MetadataResponse> {
    Json(MetadataResponse {
        name: "OpenCode",
        version: env!("CARGO_PKG_VERSION"),
        implementation: "rust-migration-prototype",
        uptime_seconds: state.started_at.elapsed().as_secs(),
    })
}

async fn shutdown_signal() {
    if let Err(error) = tokio::signal::ctrl_c().await {
        tracing::warn!(%error, "failed to listen for shutdown signal");
    }
    tracing::info!("shutdown signal received");
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();

    let address = std::env::var("OPENCODE_SERVER_RS_ADDR")
        .unwrap_or_else(|_| "127.0.0.1:4097".to_owned())
        .parse::<SocketAddr>()?;

    let state = Arc::new(AppState {
        started_at: Instant::now(),
    });

    let app = Router::new()
        .route("/health", get(health))
        .route("/meta", get(metadata))
        .with_state(state);

    let listener = TcpListener::bind(address).await?;
    tracing::info!(%address, "OpenCode Rust migration server listening");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    Ok(())
}

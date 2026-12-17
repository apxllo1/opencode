mod cursor;
mod session_store;

use std::{collections::HashMap, error::Error, net::SocketAddr, path::PathBuf, sync::Arc, time::Instant};

use axum::{
    extract::{Query, State},
    http::StatusCode,
    routing::get,
    Json, Router,
};
use serde::Serialize;
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

#[derive(Clone)]
struct AppState {
    started_at: Instant,
    database_path: Option<PathBuf>,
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

fn error_response(status: StatusCode, code: &'static str, message: &'static str) -> (StatusCode, Json<Value>) {
    (status, Json(json!({"error": {"code": code, "message": message}})))
}

async fn list_sessions(
    State(state): State<Arc<AppState>>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let database_path = state.database_path.clone().ok_or_else(|| {
        error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "database_not_configured",
            "Set OPENCODE_SERVER_RS_DATABASE to an existing OpenCode database file.",
        )
    })?;

    let limit = match query.get("limit") {
        Some(value) => value.parse::<u32>().ok().filter(|value| (1..=200).contains(value)),
        None => Some(50),
    }
    .ok_or_else(|| {
        error_response(
            StatusCode::BAD_REQUEST,
            "invalid_limit",
            "limit must be an integer between 1 and 200.",
        )
    })?;

    let cursor = query
        .get("cursor")
        .map(|value| cursor::decode(value))
        .transpose()
        .map_err(|_| {
            error_response(
                StatusCode::BAD_REQUEST,
                "invalid_cursor",
                "The supplied session cursor is invalid.",
            )
        })?;

    let filters = cursor.as_ref().map(|value| value.filters.clone()).unwrap_or_else(|| {
        cursor::Filters {
            order: query.get("order").cloned(),
            search: query.get("search").cloned(),
            parent_id: query.get("parentID").cloned(),
            archived: query.get("archived").cloned(),
            directory: query.get("directory").cloned(),
            project: query.get("project").cloned(),
            subpath: query.get("subpath").cloned(),
        }
    });

    if filters.order.as_deref().is_some_and(|value| value != "asc" && value != "desc") {
        return Err(error_response(
            StatusCode::BAD_REQUEST,
            "invalid_order",
            "order must be either asc or desc.",
        ));
    }
    if filters.archived.as_deref().is_some_and(|value| value != "true" && value != "false") {
        return Err(error_response(
            StatusCode::BAD_REQUEST,
            "invalid_archived",
            "archived must be true or false.",
        ));
    }
    if filters.directory.is_some() && filters.project.is_some() {
        return Err(error_response(
            StatusCode::BAD_REQUEST,
            "invalid_filters",
            "directory and project cannot be combined.",
        ));
    }
    if filters.subpath.is_some() && filters.project.is_none() {
        return Err(error_response(
            StatusCode::BAD_REQUEST,
            "invalid_filters",
            "subpath requires a project filter.",
        ));
    }

    let anchor = cursor.map(|value| value.anchor);

    let result = tokio::task::spawn_blocking(move || {
        session_store::list_sessions(&database_path, &filters, anchor.as_ref(), limit)
    })
    .await
    .map_err(|_| {
        error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "database_worker_failed",
            "The read-only session query worker failed.",
        )
    })?
    .map_err(|error| {
        tracing::error!(%error, "read-only session query failed");
        error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "session_store_unavailable",
            "The configured database could not serve a read-only session query.",
        )
    })?;

    Ok(Json(result))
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

    let database_path = std::env::var_os("OPENCODE_SERVER_RS_DATABASE").map(PathBuf::from);
    let state = Arc::new(AppState {
        started_at: Instant::now(),
        database_path,
    });

    let app = Router::new()
        .route("/health", get(health))
        .route("/meta", get(metadata))
        // Deliberately namespaced until the remaining API schema and error behavior are fixture-verified.
        .route("/__rust/session", get(list_sessions))
        .with_state(state);

    let listener = TcpListener::bind(address).await?;
    tracing::info!(%address, "OpenCode Rust migration server listening");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    Ok(())
}

use crate::AppState;
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;

/// "I'm alive" (design S3).
pub async fn alive(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::json!({ "status": "alive", "server": state.config.server_name }))
}

/// "I can reach the database" (design S3). The host only sends traffic when this passes.
pub async fn ready(State(state): State<AppState>) -> (StatusCode, Json<serde_json::Value>) {
    let write = sqlx::query_scalar!(r#"SELECT 1 AS "one!""#)
        .fetch_one(&state.pools.write)
        .await;
    let read = sqlx::query_scalar!(r#"SELECT 1 AS "one!""#)
        .fetch_one(&state.pools.read)
        .await;
    if write.is_ok() && read.is_ok() {
        (
            StatusCode::OK,
            Json(serde_json::json!({ "status": "ready", "server": state.config.server_name })),
        )
    } else {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({ "status": "not ready" })),
        )
    }
}

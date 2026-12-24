use axum::{Json, extract::State};
use serde_json::{Value, json};

use crate::{AppState, error::AppResult};

pub async fn global_overview(State(state): State<AppState>) -> AppResult<Json<Value>> {
    let visuals = state.orchestrator.build_global_overview().await?;
    Ok(Json(json!({
        "title": "Global Forced Displacement — 360° Live Snapshot",
        "visuals": visuals,
    })))
}

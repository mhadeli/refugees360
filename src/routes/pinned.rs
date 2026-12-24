use axum::{
    Json,
    extract::{Path, State},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    AppState,
    error::AppResult,
    models::{PinnedVisualRecord, VisualBlock},
};

#[derive(Debug, Deserialize)]
pub struct PinRequest {
    pub title: String,
    pub visual: VisualBlock,
}

pub async fn list_pinned(State(state): State<AppState>) -> AppResult<Json<Vec<PinnedVisualRecord>>> {
    let items = state.db.list_pinned().await?;
    Ok(Json(items))
}

pub async fn create_pinned(
    State(state): State<AppState>,
    Json(req): Json<PinRequest>,
) -> AppResult<Json<PinnedVisualRecord>> {
    let record = state.db.pin_visual(&req.title, &req.visual).await?;
    Ok(Json(record))
}

pub async fn delete_pinned(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    state.db.delete_pinned(&id).await?;
    Ok(Json(json!({ "deleted": id })))
}

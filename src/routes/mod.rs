pub mod chat;
pub mod overview;
pub mod pinned;

use axum::{Json, extract::State};
use serde_json::{Value, json};

use crate::AppState;

pub async fn health(State(state): State<AppState>) -> Json<Value> {
    Json(json!({
        "status": "ok",
        "service": "refugee360",
        "gemini_configured": state.config.gemini_api_key.is_some(),
        "gemini_model": state.config.gemini_model,
        "reliefweb_v2_configured": state.config.reliefweb_appname.is_some(),
    }))
}

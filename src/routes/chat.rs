use std::convert::Infallible;

use axum::{
    Json,
    extract::{Path, State},
    response::sse::{Event, KeepAlive, Sse},
};
use serde::Deserialize;
use tokio::sync::mpsc;
use tokio_stream::{StreamExt, wrappers::ReceiverStream};
use tracing::error;

use crate::{
    AppState,
    error::{AppError, AppResult},
    models::{ChatStreamEvent, ConversationSummary, StoredMessage},
};

#[derive(Debug, Deserialize)]
pub struct ChatRequest {
    pub conversation_id: Option<String>,
    pub message: String,
}

pub async fn chat_stream(
    State(state): State<AppState>,
    Json(req): Json<ChatRequest>,
) -> AppResult<Sse<impl futures::Stream<Item = Result<Event, Infallible>>>> {
    let prompt = req.message.trim().to_string();
    if prompt.is_empty() {
        return Err(AppError::BadRequest("Message cannot be empty".into()));
    }

    let (tx, rx) = mpsc::channel::<ChatStreamEvent>(32);
    let orchestrator = state.orchestrator.clone();
    let conv_id = req.conversation_id;

    tokio::spawn(async move {
        if let Err(err) = orchestrator.run_chat(conv_id, prompt, tx.clone()).await {
            error!(error = %err, "Chat orchestration failed");
            let _ = tx
                .send(ChatStreamEvent::Error {
                    message: err.to_string(),
                })
                .await;
        }
    });

    let stream = ReceiverStream::new(rx).map(|ev| {
        let payload = serde_json::to_string(&ev).unwrap_or_else(|_| {
            r#"{"event":"error","message":"Serialization failed"}"#.to_string()
        });
        Ok(Event::default().data(payload))
    });

    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

pub async fn list_conversations(
    State(state): State<AppState>,
) -> AppResult<Json<Vec<ConversationSummary>>> {
    let list = state.db.list_conversations().await?;
    Ok(Json(list))
}

pub async fn get_conversation_messages(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<Vec<StoredMessage>>> {
    let msgs = state.db.get_messages(&id).await?;
    Ok(Json(msgs))
}

pub async fn delete_conversation(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    state.db.delete_conversation(&id).await?;
    Ok(Json(serde_json::json!({ "deleted": id })))
}

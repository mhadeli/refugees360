pub mod countries;

use chrono::Utc;
use sqlx::{Row, SqlitePool, sqlite::SqlitePoolOptions};
use uuid::Uuid;

use crate::{
    error::AppResult,
    models::{ConversationSummary, PinnedVisualRecord, StoredMessage, VisualBlock},
};

#[derive(Clone)]
pub struct Database {
    pub pool: SqlitePool,
}

impl Database {
    pub async fn connect(database_url: &str) -> AppResult<Self> {
        let pool = SqlitePoolOptions::new()
            .max_connections(8)
            .connect(database_url)
            .await?;

        sqlx::query("PRAGMA journal_mode=WAL;").execute(&pool).await?;
        sqlx::query("PRAGMA foreign_keys=ON;").execute(&pool).await?;

        // Run embedded migration idempotently
        let init_sql = include_str!("../../migrations/0001_init.sql");
        for stmt in init_sql.split(';') {
            let trimmed = stmt.trim();
            if !trimmed.is_empty() {
                sqlx::query(trimmed).execute(&pool).await?;
            }
        }

        sqlx::query("DELETE FROM api_cache WHERE expires_at <= ?1")
            .bind(Utc::now().timestamp())
            .execute(&pool)
            .await?;

        let db = Self { pool };
        db.seed_builtin_countries().await?;
        Ok(db)
    }

    pub async fn get_cached(&self, key: &str) -> AppResult<Option<String>> {
        let now = Utc::now().timestamp();
        let row = sqlx::query(
            "SELECT payload FROM api_cache WHERE cache_key = ?1 AND expires_at > ?2",
        )
        .bind(key)
        .bind(now)
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.map(|r| r.get::<String, _>("payload")))
    }

    pub async fn set_cached(
        &self,
        key: &str,
        source: &str,
        payload: &str,
        ttl_seconds: i64,
    ) -> AppResult<()> {
        let now = Utc::now().timestamp();
        let expires = now + ttl_seconds;
        sqlx::query(
            "INSERT INTO api_cache (cache_key, source, payload, fetched_at, expires_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(cache_key) DO UPDATE SET
                payload = excluded.payload,
                fetched_at = excluded.fetched_at,
                expires_at = excluded.expires_at",
        )
        .bind(key)
        .bind(source)
        .bind(payload)
        .bind(now)
        .bind(expires)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn ensure_conversation(&self, id: Option<&str>, first_prompt: &str) -> AppResult<String> {
        let now = Utc::now().timestamp();
        if let Some(existing_id) = id {
            let exists = sqlx::query("SELECT id FROM conversations WHERE id = ?1")
                .bind(existing_id)
                .fetch_optional(&self.pool)
                .await?;
            if exists.is_some() {
                sqlx::query("UPDATE conversations SET updated_at = ?1 WHERE id = ?2")
                    .bind(now)
                    .bind(existing_id)
                    .execute(&self.pool)
                    .await?;
                return Ok(existing_id.to_string());
            }
        }

        let new_id = id
            .map(ToString::to_string)
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let title = make_title(first_prompt);
        sqlx::query(
            "INSERT INTO conversations (id, title, created_at, updated_at) VALUES (?1, ?2, ?3, ?4)",
        )
        .bind(&new_id)
        .bind(&title)
        .bind(now)
        .bind(now)
        .execute(&self.pool)
        .await?;

        Ok(new_id)
    }

    pub async fn append_message(
        &self,
        conversation_id: &str,
        role: &str,
        content: &str,
        visuals: &[VisualBlock],
        tools_used: &[String],
    ) -> AppResult<String> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().timestamp();
        let visuals_json = if visuals.is_empty() {
            None
        } else {
            Some(serde_json::to_string(visuals)?)
        };
        let tools_json = if tools_used.is_empty() {
            None
        } else {
            Some(serde_json::to_string(tools_used)?)
        };

        sqlx::query(
            "INSERT INTO messages (id, conversation_id, role, content, visuals_json, tools_used_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )
        .bind(&id)
        .bind(conversation_id)
        .bind(role)
        .bind(content)
        .bind(visuals_json)
        .bind(tools_json)
        .bind(now)
        .execute(&self.pool)
        .await?;

        sqlx::query("UPDATE conversations SET updated_at = ?1 WHERE id = ?2")
            .bind(now)
            .bind(conversation_id)
            .execute(&self.pool)
            .await?;

        Ok(id)
    }

    pub async fn list_conversations(&self) -> AppResult<Vec<ConversationSummary>> {
        let rows = sqlx::query(
            "SELECT id, title, created_at, updated_at FROM conversations ORDER BY updated_at DESC LIMIT 40",
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| ConversationSummary {
                id: r.get("id"),
                title: r.get("title"),
                created_at: r.get("created_at"),
                updated_at: r.get("updated_at"),
            })
            .collect())
    }

    pub async fn get_messages(&self, conversation_id: &str) -> AppResult<Vec<StoredMessage>> {
        let rows = sqlx::query(
            "SELECT id, conversation_id, role, content, visuals_json, tools_used_json, created_at
             FROM messages WHERE conversation_id = ?1 ORDER BY created_at ASC",
        )
        .bind(conversation_id)
        .fetch_all(&self.pool)
        .await?;

        let mut messages = Vec::with_capacity(rows.len());
        for r in rows {
            let visuals_json: Option<String> = r.get("visuals_json");
            let tools_json: Option<String> = r.get("tools_used_json");
            let visuals = visuals_json
                .and_then(|s| serde_json::from_str::<Vec<VisualBlock>>(&s).ok())
                .unwrap_or_default();
            let tools_used = tools_json
                .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
                .unwrap_or_default();
            messages.push(StoredMessage {
                id: r.get("id"),
                conversation_id: r.get("conversation_id"),
                role: r.get("role"),
                content: r.get("content"),
                visuals,
                tools_used,
                created_at: r.get("created_at"),
            });
        }
        Ok(messages)
    }

    pub async fn delete_conversation(&self, conversation_id: &str) -> AppResult<()> {
        sqlx::query("DELETE FROM conversations WHERE id = ?1")
            .bind(conversation_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn pin_visual(&self, title: &str, visual: &VisualBlock) -> AppResult<PinnedVisualRecord> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().timestamp();
        let visual_json = serde_json::to_string(visual)?;
        sqlx::query(
            "INSERT INTO pinned_visuals (id, title, visual_json, created_at) VALUES (?1, ?2, ?3, ?4)",
        )
        .bind(&id)
        .bind(title)
        .bind(&visual_json)
        .bind(now)
        .execute(&self.pool)
        .await?;

        Ok(PinnedVisualRecord {
            id,
            title: title.to_string(),
            visual: visual.clone(),
            created_at: now,
        })
    }

    pub async fn list_pinned(&self) -> AppResult<Vec<PinnedVisualRecord>> {
        let rows = sqlx::query(
            "SELECT id, title, visual_json, created_at FROM pinned_visuals ORDER BY created_at DESC",
        )
        .fetch_all(&self.pool)
        .await?;

        let mut out = Vec::new();
        for r in rows {
            let vj: String = r.get("visual_json");
            if let Ok(visual) = serde_json::from_str::<VisualBlock>(&vj) {
                out.push(PinnedVisualRecord {
                    id: r.get("id"),
                    title: r.get("title"),
                    visual,
                    created_at: r.get("created_at"),
                });
            }
        }
        Ok(out)
    }

    pub async fn delete_pinned(&self, id: &str) -> AppResult<()> {
        sqlx::query("DELETE FROM pinned_visuals WHERE id = ?1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}

fn make_title(prompt: &str) -> String {
    let trimmed = prompt.trim();
    if trimmed.chars().count() <= 58 {
        trimmed.to_string()
    } else {
        let short: String = trimmed.chars().take(55).collect();
        format!("{short}...")
    }
}

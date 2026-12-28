use reqwest::Client;
use serde_json::Value;
use tracing::{info, warn};

use crate::{
    db::Database,
    error::AppResult,
    models::ContextBrief,
};

const GDELT_DOC_BASE: &str = "https://api.gdeltproject.org/api/v2/doc/doc";
const CACHE_TTL_GDELT: i64 = 60 * 30; // 30 minutes

#[derive(Clone)]
pub struct GdeltClient {
    http: Client,
    db: Database,
}

impl GdeltClient {
    pub fn new(http: Client, db: Database) -> Self {
        Self { http, db }
    }

    /// Search real-time global media coverage via GDELT 2.0 DOC API (cached, gracefully handles rate limits).
    pub async fn search_articles(
        &self,
        query: &str,
        limit: usize,
    ) -> AppResult<(Vec<ContextBrief>, String)> {
        let cap = limit.clamp(1, 15);
        let q = if query.trim().is_empty() {
            "refugees OR displacement OR UNHCR".to_string()
        } else {
            format!("({}) (refugee OR refugees OR asylum OR displaced)", query.trim())
        };

        let url = format!(
            "{GDELT_DOC_BASE}?query={}&mode=artlist&maxrecords={}&format=json&sort=DateDesc",
            urlencoding::encode(&q),
            cap
        );
        let cache_key = format!("gdelt:{url}");

        let body = if let Some(cached) = self.db.get_cached(&cache_key).await? {
            cached
        } else {
            info!(%url, "Fetching GDELT 2.0 DOC API");
            let resp = self.http.get(&url).send().await?;
            let text = resp.text().await?;
            // GDELT returns plain text when rate-limited (1 req / 5s shared IP limit)
            if !text.trim_start().starts_with('{') {
                warn!("GDELT rate-limited or returned non-JSON: {}", text.chars().take(120).collect::<String>());
                return Ok((vec![], url));
            }
            self.db
                .set_cached(&cache_key, "gdelt", &text, CACHE_TTL_GDELT)
                .await?;
            text
        };

        let parsed: Value = match serde_json::from_str(&body) {
            Ok(v) => v,
            Err(_) => return Ok((vec![], url)),
        };

        let articles = parsed
            .get("articles")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        let items: Vec<ContextBrief> = articles
            .into_iter()
            .filter_map(|a| {
                let title = a.get("title").and_then(Value::as_str)?.trim().to_string();
                let link = a.get("url").and_then(Value::as_str)?.trim().to_string();
                let domain = a
                    .get("domain")
                    .and_then(Value::as_str)
                    .unwrap_or("Global Media")
                    .to_string();
                let seen = a
                    .get("seendate")
                    .and_then(Value::as_str)
                    .map(format_gdelt_date)
                    .unwrap_or_default();
                let lang = a
                    .get("language")
                    .and_then(Value::as_str)
                    .unwrap_or("Global");
                let country = a
                    .get("sourcecountry")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let summary = if country.is_empty() {
                    format!("Reported via {domain} ({lang})")
                } else {
                    format!("Reported via {domain} ({country} · {lang})")
                };
                Some(ContextBrief {
                    title,
                    source: domain,
                    published: seen,
                    summary,
                    url: link,
                })
            })
            .take(cap)
            .collect();

        Ok((items, url))
    }
}

fn format_gdelt_date(raw: &str) -> String {
    // GDELT seendate format: "20261224T183000Z" -> "2026-12-24"
    if raw.len() >= 8 {
        format!("{}-{}-{}", &raw[0..4], &raw[4..6], &raw[6..8])
    } else {
        raw.to_string()
    }
}

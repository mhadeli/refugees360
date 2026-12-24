use quick_xml::{Reader, events::Event};
use reqwest::Client;
use serde_json::Value;
use tracing::{info, warn};

use crate::{
    db::Database,
    error::AppResult,
    models::ContextBrief,
};

const CACHE_TTL_CONTEXT: i64 = 60 * 30; // 30 minutes

#[derive(Clone)]
pub struct ContextClient {
    http: Client,
    db: Database,
    reliefweb_appname: Option<String>,
}

impl ContextClient {
    pub fn new(http: Client, db: Database, reliefweb_appname: Option<String>) -> Self {
        Self {
            http,
            db,
            reliefweb_appname,
        }
    }

    pub async fn fetch_updates(
        &self,
        query: &str,
        limit: usize,
    ) -> AppResult<(Vec<ContextBrief>, String, String)> {
        let cap = limit.clamp(1, 15);
        let q_clean = query.trim();

        // 1. Prefer ReliefWeb API v2 if the user configured a pre-approved appname
        if let Some(appname) = &self.reliefweb_appname {
            match self.fetch_reliefweb_v2(appname, q_clean, cap).await {
                Ok((items, url)) if !items.is_empty() => {
                    return Ok((items, "OCHA ReliefWeb API v2".to_string(), url));
                }
                Ok(_) => {}
                Err(e) => warn!("ReliefWeb v2 query failed, falling back to RSS: {e}"),
            }
        }

        // 2. Zero-key default: Official UN News RSS (Migrants & Refugees + Humanitarian Aid)
        let un_refugees_rss =
            "https://news.un.org/feed/subscribe/en/news/topic/migrants-and-refugees/feed/rss.xml"
                .to_string();
        let un_humanitarian_rss =
            "https://news.un.org/feed/subscribe/en/news/topic/humanitarian-aid/feed/rss.xml"
                .to_string();

        let mut pool = self
            .fetch_rss(&un_refugees_rss, "UN News", 30)
            .await
            .unwrap_or_default();
        if let Ok(mut hum_items) = self.fetch_rss(&un_humanitarian_rss, "UN News", 20).await {
            pool.append(&mut hum_items);
        }

        // Deduplicate by title while preserving recency order
        let mut seen = std::collections::HashSet::new();
        pool.retain(|item| seen.insert(item.title.clone()));

        let filtered: Vec<ContextBrief> = if q_clean.is_empty()
            || q_clean.eq_ignore_ascii_case("refugees")
            || q_clean.eq_ignore_ascii_case("global")
        {
            pool.into_iter().take(cap).collect()
        } else {
            let needle = q_clean.to_lowercase();
            let matched: Vec<ContextBrief> = pool
                .iter()
                .filter(|b| {
                    b.title.to_lowercase().contains(&needle)
                        || b.summary.to_lowercase().contains(&needle)
                })
                .cloned()
                .take(cap)
                .collect();
            if matched.is_empty() {
                pool.into_iter().take(cap).collect()
            } else {
                matched
            }
        };

        Ok((filtered, "UN News — Refugees & Humanitarian".to_string(), un_refugees_rss))
    }

    async fn fetch_reliefweb_v2(
        &self,
        appname: &str,
        query: &str,
        limit: usize,
    ) -> AppResult<(Vec<ContextBrief>, String)> {
        let mut url = format!(
            "https://api.reliefweb.int/v2/reports?appname={}&limit={}&preset=latest&fields[include][]=title&fields[include][]=url&fields[include][]=date.created&fields[include][]=source.shortname&fields[include][]=body",
            urlencoding::encode(appname),
            limit
        );
        if !query.is_empty() {
            url.push_str(&format!("&query[value]={}", urlencoding::encode(query)));
        }

        let cache_key = format!("rw2:{url}");
        let body = if let Some(cached) = self.db.get_cached(&cache_key).await? {
            cached
        } else {
            info!(%url, "Fetching ReliefWeb v2 API");
            let resp = self.http.get(&url).send().await?;
            let text = resp.error_for_status()?.text().await?;
            self.db
                .set_cached(&cache_key, "reliefweb_v2", &text, CACHE_TTL_CONTEXT)
                .await?;
            text
        };

        let root: Value = serde_json::from_str(&body)?;
        let mut items = Vec::new();
        if let Some(arr) = root.get("data").and_then(Value::as_array) {
            for entry in arr {
                let fields = entry.get("fields").unwrap_or(&Value::Null);
                let title = fields
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("Situation Report")
                    .to_string();
                let link = fields
                    .get("url")
                    .and_then(Value::as_str)
                    .unwrap_or("https://reliefweb.int")
                    .to_string();
                let published = fields
                    .get("date")
                    .and_then(|d| d.get("created"))
                    .and_then(Value::as_str)
                    .map(|s| s.chars().take(10).collect::<String>())
                    .unwrap_or_default();
                let source = fields
                    .get("source")
                    .and_then(Value::as_array)
                    .and_then(|s| s.first())
                    .and_then(|o| o.get("shortname"))
                    .and_then(Value::as_str)
                    .unwrap_or("ReliefWeb")
                    .to_string();
                let summary = fields
                    .get("body")
                    .and_then(Value::as_str)
                    .map(|s| truncate_plain(s, 220))
                    .unwrap_or_default();

                items.push(ContextBrief {
                    title,
                    source,
                    published,
                    summary,
                    url: link,
                });
            }
        }
        Ok((items, url))
    }

    async fn fetch_rss(
        &self,
        url: &str,
        default_source: &str,
        limit: usize,
    ) -> AppResult<Vec<ContextBrief>> {
        let cache_key = format!("rss:{url}");
        let xml = if let Some(cached) = self.db.get_cached(&cache_key).await? {
            cached
        } else {
            info!(%url, "Fetching humanitarian RSS feed");
            let resp = self
                .http
                .get(url)
                .header("User-Agent", "Refugee360/0.1 (+humanitarian-analytics)")
                .send()
                .await?;
            let text = resp.error_for_status()?.text().await?;
            self.db
                .set_cached(&cache_key, "rss", &text, CACHE_TTL_CONTEXT)
                .await?;
            text
        };

        Ok(parse_rss_items(&xml, default_source, limit))
    }
}

fn parse_rss_items(xml: &str, default_source: &str, limit: usize) -> Vec<ContextBrief> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut items = Vec::new();
    let mut in_item = false;
    let mut current_tag = String::new();
    let mut title = String::new();
    let mut link = String::new();
    let mut pub_date = String::new();
    let mut description = String::new();
    let mut source = String::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_lowercase();
                if name == "item" {
                    in_item = true;
                    title.clear();
                    link.clear();
                    pub_date.clear();
                    description.clear();
                    source.clear();
                } else if in_item {
                    current_tag = name;
                }
            }
            Ok(Event::Text(e)) if in_item => {
                let text = e.unescape().map(|c| c.into_owned()).unwrap_or_default();
                match current_tag.as_str() {
                    "title" => title.push_str(&text),
                    "link" => link.push_str(&text),
                    "pubdate" | "dc:date" => pub_date.push_str(&text),
                    "description" => description.push_str(&text),
                    "source" | "dc:creator" => source.push_str(&text),
                    _ => {}
                }
            }
            Ok(Event::CData(e)) if in_item => {
                let text = String::from_utf8_lossy(e.as_ref()).into_owned();
                match current_tag.as_str() {
                    "title" => title.push_str(&text),
                    "description" => description.push_str(&text),
                    _ => {}
                }
            }
            Ok(Event::End(e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_lowercase();
                if name == "item" && in_item {
                    in_item = false;
                    if !title.is_empty() {
                        items.push(ContextBrief {
                            title: title.trim().to_string(),
                            source: if source.trim().is_empty() {
                                default_source.to_string()
                            } else {
                                source.trim().to_string()
                            },
                            published: pub_date.trim().to_string(),
                            summary: truncate_plain(&strip_html(&description), 220),
                            url: link.trim().to_string(),
                        });
                        if items.len() >= limit {
                            break;
                        }
                    }
                }
                current_tag.clear();
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    items
}

fn strip_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_plain(s: &str, max_chars: usize) -> String {
    let clean = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.chars().count() <= max_chars {
        clean
    } else {
        let cut: String = clean.chars().take(max_chars).collect();
        format!("{cut}...")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rss_xml_cleanly() {
        let xml = r#"<rss><channel>
            <item>
                <title>Sudan Emergency Update</title>
                <link>https://reliefweb.int/report/sudan/1</link>
                <pubDate>Mon, 12 May 2025 10:00:00 +0000</pubDate>
                <description><![CDATA[<p>Over <b>2 million</b> refugees crossed into neighboring states.</p>]]></description>
            </item>
        </channel></rss>"#;
        let items = parse_rss_items(xml, "ReliefWeb", 5);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Sudan Emergency Update");
        assert!(items[0].summary.contains("2 million"));
    }
}

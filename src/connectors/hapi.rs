use std::collections::HashMap;

use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tracing::info;

use crate::{
    db::Database,
    error::{AppError, AppResult},
};

const HAPI_BASE: &str = "https://hapi.humdata.org/api/v2";
const CACHE_TTL_HAPI: i64 = 60 * 60 * 6; // 6 hours

#[derive(Clone)]
pub struct HapiClient {
    http: Client,
    db: Database,
    app_identifier: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrgPresenceSummary {
    pub org_name: String,
    pub org_type: String,
    pub sectors: Vec<String>,
    pub admin_areas: usize,
}

impl HapiClient {
    pub fn new(http: Client, db: Database, email: Option<String>) -> Self {
        let app_identifier = email.map(|e| encode_base64(format!("refugee360:{}", e.trim()).as_bytes()));
        Self {
            http,
            db,
            app_identifier,
        }
    }

    pub fn is_configured(&self) -> bool {
        self.app_identifier.is_some()
    }

    /// Fetch 3W Operational Presence (Who does What, Where) from OCHA HDX HAPI v2.
    pub async fn fetch_operational_presence(
        &self,
        country_iso3: &str,
    ) -> AppResult<(Vec<OrgPresenceSummary>, String)> {
        let Some(app_id) = &self.app_identifier else {
            return Err(AppError::Config(
                "HDX_HAPI_EMAIL is not configured in .env. Add any email to HDX_HAPI_EMAIL to enable OCHA HDX HAPI 3W Operational Presence.".into(),
            ));
        };

        let iso = country_iso3.trim().to_uppercase();
        let url = format!(
            "{HAPI_BASE}/coordination-context/operational-presence?location_code={}&limit=500",
            urlencoding::encode(&iso)
        );
        let cache_key = format!("hapi:{url}");

        let body = if let Some(cached) = self.db.get_cached(&cache_key).await? {
            cached
        } else {
            info!(%url, "Fetching OCHA HDX HAPI 3W Operational Presence");
            let resp = self
                .http
                .get(&url)
                .header("X-HDX-HAPI-APP-IDENTIFIER", app_id)
                .send()
                .await?;
            let status = resp.status();
            let text = resp.text().await?;
            if !status.is_success() {
                return Err(AppError::Upstream(format!(
                    "HDX HAPI returned HTTP {}: {}",
                    status,
                    text.chars().take(300).collect::<String>()
                )));
            }
            self.db
                .set_cached(&cache_key, "hapi", &text, CACHE_TTL_HAPI)
                .await?;
            text
        };

        let parsed: Value = serde_json::from_str(&body)?;
        let rows = parsed
            .get("data")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        let mut orgs: HashMap<String, (String, std::collections::HashSet<String>, std::collections::HashSet<String>)> =
            HashMap::new();

        for row in rows {
            let name = row
                .get("org_name")
                .and_then(Value::as_str)
                .or_else(|| row.get("org_acronym").and_then(Value::as_str))
                .unwrap_or("Unknown Organization")
                .to_string();
            let org_type = row
                .get("org_type_description")
                .and_then(Value::as_str)
                .unwrap_or("Humanitarian Partner")
                .to_string();
            let sector = row
                .get("sector_name")
                .and_then(Value::as_str)
                .unwrap_or("Multi-Sector")
                .to_string();
            let admin = row
                .get("admin1_name")
                .and_then(Value::as_str)
                .or_else(|| row.get("admin2_name").and_then(Value::as_str))
                .unwrap_or("National")
                .to_string();

            let entry = orgs.entry(name).or_insert_with(|| {
                (
                    org_type,
                    std::collections::HashSet::new(),
                    std::collections::HashSet::new(),
                )
            });
            entry.1.insert(sector);
            entry.2.insert(admin);
        }

        let mut list: Vec<OrgPresenceSummary> = orgs
            .into_iter()
            .map(|(org_name, (org_type, sectors, admins))| {
                let mut sec_vec: Vec<String> = sectors.into_iter().collect();
                sec_vec.sort();
                OrgPresenceSummary {
                    org_name,
                    org_type,
                    sectors: sec_vec,
                    admin_areas: admins.len(),
                }
            })
            .collect();

        list.sort_by(|a, b| {
            b.admin_areas
                .cmp(&a.admin_areas)
                .then_with(|| b.sectors.len().cmp(&a.sectors.len()))
        });
        list.truncate(20);

        Ok((list, url))
    }
}

/// Minimal dependency-free standard Base64 encoder for HDX HAPI app_identifier.
fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_hapi_identifier_base64() {
        assert_eq!(encode_base64(b"refugee360:a@b.com"), "cmVmdWdlZTM2MDphQGIuY29t");
    }
}

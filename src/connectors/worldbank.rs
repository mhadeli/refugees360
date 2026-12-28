use std::collections::HashMap;

use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tracing::info;

use crate::{
    db::Database,
    error::{AppError, AppResult},
};

const WB_BASE: &str = "https://api.worldbank.org/v2";
const CACHE_TTL_WB: i64 = 60 * 60 * 24; // 24 hours

#[derive(Clone)]
pub struct WorldBankClient {
    http: Client,
    db: Database,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CountryMacro {
    pub iso3: String,
    pub name: String,
    pub population: Option<f64>,
    pub population_year: Option<String>,
    pub gdp_per_capita_usd: Option<f64>,
    pub gdp_year: Option<String>,
}

impl WorldBankClient {
    pub fn new(http: Client, db: Database) -> Self {
        Self { http, db }
    }

    async fn fetch_indicator_batch(
        &self,
        iso3_list: &[String],
        indicator: &str,
    ) -> AppResult<(HashMap<String, (String, f64, String)>, String)> {
        let mut clean: Vec<String> = iso3_list
            .iter()
            .map(|s| s.trim().to_uppercase())
            .filter(|s| s.len() == 3)
            .collect();
        clean.sort();
        clean.dedup();
        if clean.is_empty() {
            return Ok((HashMap::new(), String::new()));
        }

        let joined = clean.join(";");
        let url = format!(
            "{WB_BASE}/country/{joined}/indicator/{indicator}?format=json&mrv=3&per_page=300"
        );
        let cache_key = format!("wb:{url}");

        let body = if let Some(cached) = self.db.get_cached(&cache_key).await? {
            cached
        } else {
            info!(%url, "Fetching World Bank API");
            let resp = self.http.get(&url).send().await?;
            let status = resp.status();
            let text = resp.text().await?;
            if !status.is_success() {
                return Err(AppError::Upstream(format!(
                    "World Bank API returned HTTP {}: {}",
                    status,
                    text.chars().take(300).collect::<String>()
                )));
            }
            self.db
                .set_cached(&cache_key, "worldbank", &text, CACHE_TTL_WB)
                .await?;
            text
        };

        let parsed: Value = serde_json::from_str(&body)?;
        let rows = parsed
            .as_array()
            .and_then(|arr| arr.get(1))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        // Keep most recent non-null observation per ISO3
        let mut out: HashMap<String, (String, f64, String)> = HashMap::new();
        for item in rows {
            let Some(val) = item.get("value").and_then(Value::as_f64) else {
                continue;
            };
            let iso3 = item
                .get("countryiso3code")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_uppercase();
            if iso3.len() != 3 {
                continue;
            }
            let date = item
                .get("date")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let name = item
                .get("country")
                .and_then(|c| c.get("value"))
                .and_then(Value::as_str)
                .unwrap_or(&iso3)
                .to_string();

            match out.get(&iso3) {
                Some((_, _, existing_date)) if existing_date >= &date => {}
                _ => {
                    out.insert(iso3, (name, val, date));
                }
            }
        }

        Ok((out, url))
    }

    /// Fetch latest Population (`SP.POP.TOTL`) and GDP per capita (`NY.GDP.PCAP.CD`) for a batch of countries.
    pub async fn fetch_macro_for_countries(
        &self,
        iso3_list: &[String],
    ) -> AppResult<(HashMap<String, CountryMacro>, String)> {
        let (pop_res, gdp_res) = tokio::join!(
            self.fetch_indicator_batch(iso3_list, "SP.POP.TOTL"),
            self.fetch_indicator_batch(iso3_list, "NY.GDP.PCAP.CD"),
        );

        let (pop_map, pop_url) = pop_res?;
        let (gdp_map, _) = gdp_res.unwrap_or_else(|_| (HashMap::new(), String::new()));

        let mut combined: HashMap<String, CountryMacro> = HashMap::new();
        for iso in iso3_list {
            let key = iso.trim().to_uppercase();
            let pop = pop_map.get(&key);
            let gdp = gdp_map.get(&key);
            if pop.is_none() && gdp.is_none() {
                continue;
            }
            let name = pop
                .map(|p| p.0.clone())
                .or_else(|| gdp.map(|g| g.0.clone()))
                .unwrap_or_else(|| key.clone());
            combined.insert(
                key.clone(),
                CountryMacro {
                    iso3: key,
                    name,
                    population: pop.map(|p| p.1),
                    population_year: pop.map(|p| p.2.clone()),
                    gdp_per_capita_usd: gdp.map(|g| g.1),
                    gdp_year: gdp.map(|g| g.2.clone()),
                },
            );
        }

        Ok((combined, pop_url))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_world_bank_array_shape() {
        let sample = r#"[
            {"page":1,"total":1},
            [{"country":{"id":"LB","value":"Lebanon"},"countryiso3code":"LBN","date":"2025","value":5849421}]
        ]"#;
        let parsed: Value = serde_json::from_str(sample).unwrap();
        let rows = parsed.as_array().unwrap()[1].as_array().unwrap();
        assert_eq!(rows[0]["countryiso3code"], "LBN");
        assert_eq!(rows[0]["value"].as_f64().unwrap(), 5849421.0);
    }
}

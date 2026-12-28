use std::collections::BTreeMap;

use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tracing::info;

use crate::{
    db::{Database, countries::name_for_iso3},
    error::{AppError, AppResult},
};

const EUROSTAT_BASE: &str = "https://ec.europa.eu/eurostat/api/dissemination/statistics/1.0/data";
const CACHE_TTL_EUROSTAT: i64 = 60 * 60 * 6; // 6 hours

#[derive(Clone)]
pub struct EurostatClient {
    http: Client,
    db: Database,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonthlyAsylumPoint {
    pub month: String, // e.g. "2025-01"
    pub applicants: i64,
}

impl EurostatClient {
    pub fn new(http: Client, db: Database) -> Self {
        Self { http, db }
    }

    /// Fetch monthly first-time asylum applicants from Eurostat (`migr_asyappctzm`).
    /// Accepts a European ISO3 code (e.g. "DEU", "FRA", "MLT") or None for the EU-27 total.
    /// Returns no points for a country Eurostat does not cover.
    pub async fn fetch_monthly_asylum(
        &self,
        country_iso3: Option<&str>,
        since_period: &str,
    ) -> AppResult<(String, Vec<MonthlyAsylumPoint>, String)> {
        let (geo_code, geo_label) = match country_iso3 {
            Some(iso) if !iso.trim().is_empty() => match iso3_to_eurostat_geo(iso) {
                Some(geo) => geo,
                None => {
                    let name = name_for_iso3(iso).unwrap_or(iso).to_string();
                    return Ok((name, vec![], String::new()));
                }
            },
            _ => ("EU27_2020", "European Union (EU-27)"),
        };

        let url = format!(
            "{EUROSTAT_BASE}/migr_asyappctzm?format=JSON&lang=EN&applicant=FRST&sex=T&age=TOTAL&citizen=TOTAL&geo={geo_code}&sinceTimePeriod={}",
            urlencoding::encode(since_period)
        );
        let cache_key = format!("eurostat:{url}");

        let body = if let Some(cached) = self.db.get_cached(&cache_key).await? {
            cached
        } else {
            info!(%url, "Fetching Eurostat monthly asylum API");
            let resp = self.http.get(&url).send().await?;
            let status = resp.status();
            let text = resp.text().await?;
            if !status.is_success() {
                return Err(AppError::Upstream(format!(
                    "Eurostat API returned HTTP {}: {}",
                    status,
                    text.chars().take(300).collect::<String>()
                )));
            }
            self.db
                .set_cached(&cache_key, "eurostat", &text, CACHE_TTL_EUROSTAT)
                .await?;
            text
        };

        let points = parse_eurostat_time_series(&body)?;
        Ok((geo_label.to_string(), points, url))
    }
}

fn parse_eurostat_time_series(body: &str) -> AppResult<Vec<MonthlyAsylumPoint>> {
    let root: Value = serde_json::from_str(body)?;
    let time_index = root
        .get("dimension")
        .and_then(|d| d.get("time"))
        .and_then(|t| t.get("category"))
        .and_then(|c| c.get("index"))
        .and_then(Value::as_object);

    let values = root.get("value").and_then(Value::as_object);

    let (Some(idx_map), Some(val_map)) = (time_index, values) else {
        return Ok(vec![]);
    };

    let mut ordered: BTreeMap<String, i64> = BTreeMap::new();
    for (month, pos_val) in idx_map {
        let Some(pos) = pos_val.as_i64() else {
            continue;
        };
        let key = pos.to_string();
        if let Some(n) = val_map.get(&key).and_then(Value::as_f64) {
            ordered.insert(month.clone(), n.round() as i64);
        }
    }

    Ok(ordered
        .into_iter()
        .map(|(month, applicants)| MonthlyAsylumPoint { month, applicants })
        .collect())
}

pub fn iso3_to_eurostat_geo(iso3: &str) -> Option<(&'static str, &'static str)> {
    let geo = match iso3.trim().to_uppercase().as_str() {
        "DEU" => ("DE", "Germany"),
        "FRA" => ("FR", "France"),
        "ESP" => ("ES", "Spain"),
        "ITA" => ("IT", "Italy"),
        "GRC" => ("EL", "Greece"),
        "POL" => ("PL", "Poland"),
        "NLD" => ("NL", "Netherlands"),
        "BEL" => ("BE", "Belgium"),
        "AUT" => ("AT", "Austria"),
        "SWE" => ("SE", "Sweden"),
        "DNK" => ("DK", "Denmark"),
        "FIN" => ("FI", "Finland"),
        "IRL" => ("IE", "Ireland"),
        "PRT" => ("PT", "Portugal"),
        "CZE" => ("CZ", "Czechia"),
        "ROU" => ("RO", "Romania"),
        "BGR" => ("BG", "Bulgaria"),
        "HUN" => ("HU", "Hungary"),
        "HRV" => ("HR", "Croatia"),
        "SVK" => ("SK", "Slovakia"),
        "SVN" => ("SI", "Slovenia"),
        "CYP" => ("CY", "Cyprus"),
        "LTU" => ("LT", "Lithuania"),
        "LVA" => ("LV", "Latvia"),
        "EST" => ("EE", "Estonia"),
        "CHE" => ("CH", "Switzerland"),
        "NOR" => ("NO", "Norway"),
        "LUX" => ("LU", "Luxembourg"),
        "MLT" => ("MT", "Malta"),
        "ISL" => ("IS", "Iceland"),
        "LIE" => ("LI", "Liechtenstein"),
        "GBR" => ("UK", "United Kingdom"),
        "EUU" => ("EU27_2020", "European Union (EU-27)"),
        _ => return None,
    };
    Some(geo)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_jsonstat2_monthly_series() {
        let sample = r#"{
            "value": {"0": 66860, "1": 59150},
            "dimension": {
                "time": {
                    "category": {
                        "index": {"2025-01": 0, "2025-02": 1}
                    }
                }
            }
        }"#;
        let pts = parse_eurostat_time_series(sample).unwrap();
        assert_eq!(pts.len(), 2);
        assert_eq!(pts[0].month, "2025-01");
        assert_eq!(pts[0].applicants, 66860);
        assert_eq!(pts[1].applicants, 59150);
    }

    #[test]
    fn never_swaps_in_the_eu_total_for_a_country() {
        assert_eq!(iso3_to_eurostat_geo("MLT"), Some(("MT", "Malta")));
        assert_eq!(iso3_to_eurostat_geo("SDN"), None);
    }
}

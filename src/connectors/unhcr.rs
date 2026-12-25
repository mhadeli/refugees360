use reqwest::Client;
use serde::{Deserialize, Serialize};
use tracing::info;

use crate::{
    db::Database,
    error::{AppError, AppResult},
    models::de_flexible_i64,
};

const UNHCR_BASE: &str = "https://api.unhcr.org/population/v1";
const CACHE_TTL_HISTORICAL: i64 = 60 * 60 * 24; // 24 hours
const CACHE_TTL_RECENT: i64 = 60 * 60 * 6; // 6 hours

#[derive(Clone)]
pub struct UnhcrClient {
    http: Client,
    db: Database,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct UnhcrListResponse<T> {
    #[serde(default = "Vec::new")]
    pub items: Vec<T>,
    #[serde(default)]
    pub page: Option<i64>,
    #[serde(default, rename = "maxPages")]
    pub max_pages: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PopulationRecord {
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub year: i64,
    #[serde(default)]
    pub coo_iso: Option<String>,
    #[serde(default)]
    pub coo_name: Option<String>,
    #[serde(default)]
    pub coa_iso: Option<String>,
    #[serde(default)]
    pub coa_name: Option<String>,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub refugees: i64,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub asylum_seekers: i64,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub idps: i64,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub stateless: i64,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub oip: i64,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub ooc: i64,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub returned_refugees: i64,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub returned_idps: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TotalOnlyRecord {
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub year: i64,
    #[serde(default)]
    pub coo_iso: Option<String>,
    #[serde(default)]
    pub coo_name: Option<String>,
    #[serde(default)]
    pub coa_iso: Option<String>,
    #[serde(default)]
    pub coa_name: Option<String>,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub total: i64,
}

impl PopulationRecord {
    pub fn total_forcibly_displaced(&self) -> i64 {
        self.refugees + self.asylum_seekers + self.idps + self.oip
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DemographicsRecord {
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub year: i64,
    #[serde(default)]
    pub coo_iso: Option<String>,
    #[serde(default)]
    pub coo_name: Option<String>,
    #[serde(default)]
    pub coa_iso: Option<String>,
    #[serde(default)]
    pub coa_name: Option<String>,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub f_0_4: i64,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub f_5_11: i64,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub f_12_17: i64,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub f_18_59: i64,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub f_60: i64,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub f_total: i64,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub m_0_4: i64,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub m_5_11: i64,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub m_12_17: i64,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub m_18_59: i64,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub m_60: i64,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub m_total: i64,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub total: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AsylumApplicationRecord {
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub year: i64,
    #[serde(default)]
    pub coo_iso: Option<String>,
    #[serde(default)]
    pub coo_name: Option<String>,
    #[serde(default)]
    pub coa_iso: Option<String>,
    #[serde(default)]
    pub coa_name: Option<String>,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub applied: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AsylumDecisionRecord {
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub year: i64,
    #[serde(default)]
    pub coo_iso: Option<String>,
    #[serde(default)]
    pub coo_name: Option<String>,
    #[serde(default)]
    pub coa_iso: Option<String>,
    #[serde(default)]
    pub coa_name: Option<String>,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub dec_recognized: i64,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub dec_other: i64,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub dec_rejected: i64,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub dec_closed: i64,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub dec_total: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SolutionRecord {
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub year: i64,
    #[serde(default)]
    pub coo_iso: Option<String>,
    #[serde(default)]
    pub coo_name: Option<String>,
    #[serde(default)]
    pub coa_iso: Option<String>,
    #[serde(default)]
    pub coa_name: Option<String>,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub returned_refugees: i64,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub resettlement: i64,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub naturalisation: i64,
    #[serde(default, deserialize_with = "de_flexible_i64")]
    pub returned_idps: i64,
}

#[derive(Debug, Clone, Default)]
pub struct UnhcrQuery {
    pub coo: Option<String>,
    pub coa: Option<String>,
    pub coo_all: bool,
    pub coa_all: bool,
    pub year: Option<i64>,
    pub year_from: Option<i64>,
    pub year_to: Option<i64>,
    pub limit: usize,
}

impl UnhcrClient {
    pub fn new(http: Client, db: Database) -> Self {
        Self { http, db }
    }

    async fn fetch_json_cached(&self, url: &str, ttl_seconds: i64) -> AppResult<String> {
        let cache_key = format!("unhcr:{url}");
        if let Some(cached) = self.db.get_cached(&cache_key).await? {
            return Ok(cached);
        }

        info!(%url, "Fetching UNHCR API");
        let resp = self.http.get(url).send().await?;
        let status = resp.status();
        let body = resp.text().await?;
        if !status.is_success() {
            return Err(AppError::Upstream(format!(
                "UNHCR API returned HTTP {}: {}",
                status,
                &body[..body.len().min(300)]
            )));
        }

        self.db
            .set_cached(&cache_key, "unhcr", &body, ttl_seconds)
            .await?;
        Ok(body)
    }

    fn build_url(&self, endpoint: &str, q: &UnhcrQuery) -> String {
        let mut params: Vec<(String, String)> = Vec::new();
        let limit = if q.limit == 0 { 1000 } else { q.limit.min(10000) };
        params.push(("limit".into(), limit.to_string()));
        params.push(("page".into(), "1".into()));

        if let Some(y) = q.year {
            params.push(("year".into(), y.to_string()));
        } else {
            if let Some(yf) = q.year_from {
                params.push(("yearFrom".into(), yf.to_string()));
            }
            if let Some(yt) = q.year_to {
                params.push(("yearTo".into(), yt.to_string()));
            }
        }

        if let Some(coo) = &q.coo {
            if !coo.trim().is_empty() {
                params.push(("coo".into(), iso3_to_unhcr_code(coo)));
            }
        } else if q.coo_all {
            params.push(("coo_all".into(), "true".into()));
        }

        if let Some(coa) = &q.coa {
            if !coa.trim().is_empty() {
                params.push(("coa".into(), iso3_to_unhcr_code(coa)));
            }
        } else if q.coa_all {
            params.push(("coa_all".into(), "true".into()));
        }

        let query_str = params
            .into_iter()
            .map(|(k, v)| format!("{k}={}", urlencoding::encode(&v)))
            .collect::<Vec<_>>()
            .join("&");

        format!("{UNHCR_BASE}/{endpoint}/?{query_str}")
    }

    pub async fn fetch_latest_year(&self) -> i64 {
        let url = format!("{UNHCR_BASE}/years/");
        if let Ok(body) = self.fetch_json_cached(&url, CACHE_TTL_RECENT).await {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&body) {
                let mut best = 2024i64;
                if let Some(arr) = val.as_array().or_else(|| val.get("items").and_then(|v| v.as_array())) {
                    for item in arr {
                        let y = item
                            .as_i64()
                            .or_else(|| item.get("year").and_then(|v| v.as_i64()))
                            .or_else(|| {
                                item.get("year")
                                    .and_then(|v| v.as_str())
                                    .and_then(|s| s.parse::<i64>().ok())
                            });
                        if let Some(year) = y {
                            if year > best && year <= 2026 {
                                best = year;
                            }
                        }
                    }
                }
                return best;
            }
        }
        2024
    }

    pub async fn fetch_population(&self, q: &UnhcrQuery) -> AppResult<(Vec<PopulationRecord>, String)> {
        let url = self.build_url("population", q);
        let ttl = if q.year.unwrap_or(2025) >= 2024 || q.year_to.unwrap_or(2025) >= 2024 {
            CACHE_TTL_RECENT
        } else {
            CACHE_TTL_HISTORICAL
        };
        let body = self.fetch_json_cached(&url, ttl).await?;
        let parsed: UnhcrListResponse<PopulationRecord> = serde_json::from_str(&body)?;
        Ok((parsed.items, url))
    }

    pub async fn fetch_demographics(
        &self,
        q: &UnhcrQuery,
    ) -> AppResult<(Vec<DemographicsRecord>, String)> {
        let url = self.build_url("demographics", q);
        let body = self.fetch_json_cached(&url, CACHE_TTL_RECENT).await?;
        let parsed: UnhcrListResponse<DemographicsRecord> = serde_json::from_str(&body)?;
        Ok((parsed.items, url))
    }

    pub async fn fetch_asylum_applications(
        &self,
        q: &UnhcrQuery,
    ) -> AppResult<(Vec<AsylumApplicationRecord>, String)> {
        let url = self.build_url("asylum-applications", q);
        let body = self.fetch_json_cached(&url, CACHE_TTL_RECENT).await?;
        let parsed: UnhcrListResponse<AsylumApplicationRecord> = serde_json::from_str(&body)?;
        Ok((parsed.items, url))
    }

    pub async fn fetch_asylum_decisions(
        &self,
        q: &UnhcrQuery,
    ) -> AppResult<(Vec<AsylumDecisionRecord>, String)> {
        let url = self.build_url("asylum-decisions", q);
        let body = self.fetch_json_cached(&url, CACHE_TTL_RECENT).await?;
        let parsed: UnhcrListResponse<AsylumDecisionRecord> = serde_json::from_str(&body)?;
        Ok((parsed.items, url))
    }

    pub async fn fetch_solutions(&self, q: &UnhcrQuery) -> AppResult<(Vec<SolutionRecord>, String)> {
        let url = self.build_url("solutions", q);
        let body = self.fetch_json_cached(&url, CACHE_TTL_RECENT).await?;
        let parsed: UnhcrListResponse<SolutionRecord> = serde_json::from_str(&body)?;
        Ok((parsed.items, url))
    }

    pub async fn fetch_unrwa(&self, q: &UnhcrQuery) -> AppResult<(Vec<TotalOnlyRecord>, String)> {
        let url = self.build_url("unrwa", q);
        let body = self.fetch_json_cached(&url, CACHE_TTL_RECENT).await?;
        let parsed: UnhcrListResponse<TotalOnlyRecord> = serde_json::from_str(&body)?;
        Ok((parsed.items, url))
    }

    pub async fn fetch_idmc(&self, q: &UnhcrQuery) -> AppResult<(Vec<TotalOnlyRecord>, String)> {
        let url = self.build_url("idmc", q);
        let body = self.fetch_json_cached(&url, CACHE_TTL_RECENT).await?;
        let parsed: UnhcrListResponse<TotalOnlyRecord> = serde_json::from_str(&body)?;
        Ok((parsed.items, url))
    }
}

/// Translates standard ISO3 codes into UNHCR API's internal 3-letter country codes
/// for the 96 countries/territories where UNHCR's `coo`/`coa` query parameter differs from ISO3.
pub fn iso3_to_unhcr_code(iso3: &str) -> String {
    let upper = iso3.trim().to_uppercase();
    let mapped = match upper.as_str() {
        "AGO" => "ANG",
        "ARE" => "UAE",
        "ATG" => "ANT",
        "AUS" => "AUL",
        "AUT" => "AUS",
        "BFA" => "BKF",
        "BGR" => "BUL",
        "BHR" => "BAH",
        "BIH" => "BSN",
        "BLZ" => "BZE",
        "BMU" => "BER",
        "BRB" => "BAR",
        "BRN" => "BRU",
        "BTN" => "BHU",
        "BWA" => "BOT",
        "CAF" => "CAR",
        "CHE" => "SWI",
        "CHN" => "CHI",
        "CIV" => "ICO",
        "COG" => "COB",
        "COM" => "COI",
        "CPV" => "CVI",
        "CRI" => "COS",
        "CYM" => "CAY",
        "DEU" => "GFR",
        "DJI" => "DJB",
        "DNK" => "DEN",
        "DZA" => "ALG",
        "EGY" => "ARE",
        "ERI" => "ERT",
        "ESH" => "WSH",
        "ESP" => "SPA",
        "FJI" => "FIJ",
        "GIN" => "GUI",
        "GMB" => "GAM",
        "GNQ" => "EGU",
        "GRC" => "GRE",
        "GRD" => "GRN",
        "GTM" => "GUA",
        "GUF" => "FGU",
        "HND" => "HON",
        "HTI" => "HAI",
        "IDN" => "INS",
        "IRL" => "IRE",
        "ISL" => "ICE",
        "KHM" => "CAM",
        "KNA" => "STK",
        "KWT" => "KUW",
        "LBN" => "LEB",
        "LSO" => "LES",
        "MAR" => "MOR",
        "MDG" => "MAD",
        "MKD" => "MCD",
        "MLT" => "MTA",
        "MMR" => "MYA",
        "MRT" => "MAU",
        "MTQ" => "MAR",
        "MUS" => "MTS",
        "MWI" => "MLW",
        "MYS" => "MLS",
        "NCL" => "FNC",
        "NER" => "NGR",
        "NGA" => "NIG",
        "NLD" => "NET",
        "NPL" => "NEP",
        "PHL" => "PHI",
        "PRI" => "PUE",
        "PRK" => "KRN",
        "PRT" => "POR",
        "PRY" => "PAR",
        "PSE" => "GAZ",
        "PYF" => "FPO",
        "ROU" => "ROM",
        "SDN" => "SUD",
        "SGP" => "SIN",
        "SLB" => "SOL",
        "SLV" => "SAL",
        "SMR" => "SMA",
        "SWZ" => "SWA",
        "SYC" => "SEY",
        "TCA" => "TCI",
        "TCD" => "CHD",
        "TGO" => "TOG",
        "TLS" => "TMP",
        "TTO" => "TRT",
        "TZA" => "TAN",
        "UNK" => "UKN",
        "URY" => "URU",
        "VGB" => "BVI",
        "VNM" => "SRV",
        "VUT" => "VAN",
        "WSM" => "WES",
        "XXA" => "STA",
        "ZAF" => "RSA",
        "ZMB" => "ZAM",
        "ZWE" => "ZIM",
        _ => return upper,
    };
    mapped.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_iso3_to_unhcr_internal_codes() {
        assert_eq!(iso3_to_unhcr_code("SDN"), "SUD");
        assert_eq!(iso3_to_unhcr_code("TCD"), "CHD");
        assert_eq!(iso3_to_unhcr_code("DEU"), "GFR");
        assert_eq!(iso3_to_unhcr_code("LBN"), "LEB");
        assert_eq!(iso3_to_unhcr_code("EGY"), "ARE");
        assert_eq!(iso3_to_unhcr_code("ARE"), "UAE");
        assert_eq!(iso3_to_unhcr_code("UKR"), "UKR");
    }

    #[test]
    fn parses_mixed_string_and_number_unhcr_payload() {
        let sample = r#"{
            "items": [
                {
                    "year": 2024,
                    "coo_iso": "SDN",
                    "coo_name": "Sudan",
                    "coa_iso": "TCD",
                    "coa_name": "Chad",
                    "refugees": "720450",
                    "asylum_seekers": 1200,
                    "idps": "-",
                    "stateless": null,
                    "oip": 0
                }
            ]
        }"#;
        let parsed: UnhcrListResponse<PopulationRecord> = serde_json::from_str(sample).unwrap();
        assert_eq!(parsed.items.len(), 1);
        assert_eq!(parsed.items[0].refugees, 720450);
        assert_eq!(parsed.items[0].asylum_seekers, 1200);
        assert_eq!(parsed.items[0].idps, 0);
        assert_eq!(parsed.items[0].stateless, 0);
    }
}

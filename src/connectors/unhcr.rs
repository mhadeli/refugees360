use chrono::{Datelike, Utc};
use reqwest::Client;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tracing::info;

use crate::{
    db::{
        Database,
        countries::{coords_for_iso3, name_for_iso3},
    },
    error::{AppError, AppResult},
    models::{FlowArc, de_flexible_i64},
};

const UNHCR_BASE: &str = "https://api.unhcr.org/population/v1";
const CACHE_TTL: i64 = 60 * 60 * 6; // 6 hours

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
    #[serde(default)]
    pub pop_type: Option<String>,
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
    #[serde(default)]
    pub app_type: Option<String>,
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

/// People from one country living in another: refugees, asylum-seekers and others in need of protection.
#[derive(Debug, Clone)]
pub struct Corridor {
    pub from_iso3: String,
    pub from_name: String,
    pub to_iso3: String,
    pub to_name: String,
    pub people: i64,
}

impl Corridor {
    /// None when either country has no coordinates, so it cannot be drawn on the map.
    pub fn to_arc(&self) -> Option<FlowArc> {
        Some(FlowArc {
            from_name: self.from_name.clone(),
            from_iso3: self.from_iso3.clone(),
            from_coords: coords_for_iso3(&self.from_iso3)?,
            to_name: self.to_name.clone(),
            to_iso3: self.to_iso3.clone(),
            to_coords: coords_for_iso3(&self.to_iso3)?,
            value: self.people,
            metric: "Refugees, Asylum-Seekers & OIP".into(),
        })
    }
}

impl UnhcrClient {
    pub fn new(http: Client, db: Database) -> Self {
        Self { http, db }
    }

    async fn fetch_json_cached(&self, url: &str) -> AppResult<String> {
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
                body.chars().take(300).collect::<String>()
            )));
        }

        self.db
            .set_cached(&cache_key, "unhcr", &body, CACHE_TTL)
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

    async fn fetch<T: DeserializeOwned>(&self, url: String) -> AppResult<(Vec<T>, String)> {
        let body = self.fetch_json_cached(&url).await?;
        let parsed: UnhcrListResponse<T> = serde_json::from_str(&body)?;
        Ok((parsed.items, url))
    }

    /// Newest year with published figures. The API's own year list also includes years that are still empty.
    pub async fn fetch_latest_year(&self) -> i64 {
        let this_year = i64::from(Utc::now().year());
        let q = UnhcrQuery {
            year_from: Some(this_year - 3),
            year_to: Some(this_year),
            ..Default::default()
        };
        let newest = match self.fetch_population(&q).await {
            Ok((rows, _)) => rows.iter().filter(|r| r.refugees > 0).map(|r| r.year).max(),
            Err(_) => None,
        };
        newest.unwrap_or(this_year - 1)
    }

    pub async fn fetch_population(&self, q: &UnhcrQuery) -> AppResult<(Vec<PopulationRecord>, String)> {
        self.fetch(self.build_url("population", q)).await
    }

    /// All origin-to-host corridors for one year, largest first.
    pub async fn fetch_corridors(
        &self,
        coo: Option<String>,
        coa: Option<String>,
        year: i64,
    ) -> AppResult<(Vec<Corridor>, String)> {
        let q = UnhcrQuery {
            coo_all: coo.is_none(),
            coa_all: coa.is_none(),
            coo,
            coa,
            year: Some(year),
            limit: 10000,
            ..Default::default()
        };
        let (records, url) = self.fetch_population(&q).await?;

        let mut corridors: Vec<Corridor> = records
            .into_iter()
            .filter_map(|r| {
                let people = r.refugees + r.asylum_seekers + r.oip;
                let from_iso3 = r.coo_iso.filter(|iso| !iso.is_empty() && iso != "UNK")?;
                let to_iso3 = r.coa_iso.filter(|iso| !iso.is_empty() && iso != "UNK")?;
                if from_iso3 == to_iso3 || people <= 0 {
                    return None;
                }
                let name = |given: Option<String>, iso: &str| {
                    given.unwrap_or_else(|| name_for_iso3(iso).unwrap_or(iso).to_string())
                };
                Some(Corridor {
                    from_name: name(r.coo_name, &from_iso3),
                    to_name: name(r.coa_name, &to_iso3),
                    from_iso3,
                    to_iso3,
                    people,
                })
            })
            .collect();
        corridors.sort_by(|a, b| b.people.cmp(&a.people));
        Ok((corridors, url))
    }

    /// Age and sex data for refugees only. Without the filter, UNHCR adds in internally displaced
    /// people, returnees and host communities.
    pub async fn fetch_demographics(
        &self,
        q: &UnhcrQuery,
    ) -> AppResult<(Vec<DemographicsRecord>, String)> {
        let url = format!("{}&ptype_show=true", self.build_url("demographics", q));
        let (mut records, url) = self.fetch::<DemographicsRecord>(url).await?;
        records.retain(|r| r.pop_type.as_deref() == Some("REF"));
        Ok((records, url))
    }

    /// New asylum claims only. The API also returns appeals and repeat claims by the same people.
    pub async fn fetch_asylum_applications(
        &self,
        q: &UnhcrQuery,
    ) -> AppResult<(Vec<AsylumApplicationRecord>, String)> {
        let url = self.build_url("asylum-applications", q);
        let (mut records, url) = self.fetch::<AsylumApplicationRecord>(url).await?;
        records.retain(|r| r.app_type.as_deref() == Some("N"));
        Ok((records, url))
    }

    pub async fn fetch_asylum_decisions(
        &self,
        q: &UnhcrQuery,
    ) -> AppResult<(Vec<AsylumDecisionRecord>, String)> {
        self.fetch(self.build_url("asylum-decisions", q)).await
    }

    pub async fn fetch_solutions(&self, q: &UnhcrQuery) -> AppResult<(Vec<SolutionRecord>, String)> {
        self.fetch(self.build_url("solutions", q)).await
    }

    pub async fn fetch_unrwa(&self, q: &UnhcrQuery) -> AppResult<(Vec<TotalOnlyRecord>, String)> {
        self.fetch(self.build_url("unrwa", q)).await
    }

    pub async fn fetch_idmc(&self, q: &UnhcrQuery) -> AppResult<(Vec<TotalOnlyRecord>, String)> {
        self.fetch(self.build_url("idmc", q)).await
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

    /// Client whose cache already holds `body` for `url`, so the test needs no network.
    async fn client_with(url: &str, body: &str) -> UnhcrClient {
        let db = Database::connect("sqlite::memory:").await.unwrap();
        db.set_cached(&format!("unhcr:{url}"), "unhcr", body, 60).await.unwrap();
        UnhcrClient::new(Client::new(), db)
    }

    #[tokio::test]
    async fn counts_only_new_asylum_claims() {
        let c = client_with(
            "https://api.unhcr.org/population/v1/asylum-applications/?limit=1000&page=1&year=2025&coa=GFR",
            r#"{"items": [
                {"year": 2025, "app_type": "N", "applied": 113216},
                {"year": 2025, "app_type": "A", "applied": 180000},
                {"year": 2025, "app_type": "R", "applied": "45017"}
            ]}"#,
        )
        .await;
        let q = UnhcrQuery { coa: Some("DEU".into()), year: Some(2025), ..Default::default() };
        let (rows, _) = c.fetch_asylum_applications(&q).await.unwrap();
        assert_eq!(rows.iter().map(|r| r.applied).sum::<i64>(), 113216);
    }

    #[tokio::test]
    async fn age_data_covers_refugees_only() {
        let c = client_with(
            "https://api.unhcr.org/population/v1/demographics/?limit=1000&page=1&year=2025&coo=SUD&ptype_show=true",
            r#"{"items": [
                {"year": 2025, "pop_type": "REF", "f_0_4": 116589, "total": 2820737},
                {"year": 2025, "pop_type": "IDP", "f_0_4": 571845, "total": 9139309},
                {"year": 2025, "pop_type": "RDP", "f_0_4": "0", "total": 2913113}
            ]}"#,
        )
        .await;
        let q = UnhcrQuery { coo: Some("SDN".into()), year: Some(2025), ..Default::default() };
        let (rows, _) = c.fetch_demographics(&q).await.unwrap();
        assert_eq!(rows.iter().map(|r| r.total).sum::<i64>(), 2820737);
    }
}

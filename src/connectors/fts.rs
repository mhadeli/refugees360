use std::collections::HashMap;

use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tracing::info;

use crate::{
    db::Database,
    error::{AppError, AppResult},
};

const FTS_BASE: &str = "https://api.hpc.tools/v1/public";
const CACHE_TTL_FTS: i64 = 60 * 60 * 6; // 6 hours

#[derive(Clone)]
pub struct FtsClient {
    http: Client,
    db: Database,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrgFunding {
    pub name: String,
    pub amount_usd: f64,
    pub flow_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FundingPair {
    pub donor: String,
    pub recipient: String,
    pub amount_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanSummary {
    pub id: String,
    pub name: String,
    pub year: i64,
    pub requirements_usd: f64,
    pub funding_usd: f64,
    pub coverage_pct: f64,
    pub countries: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CountryFundingSummary {
    pub country_iso3: String,
    pub year: i64,
    pub total_incoming_usd: f64,
    pub total_pledges_usd: f64,
    pub flow_count: usize,
    pub top_donors: Vec<OrgFunding>,
    pub top_recipients: Vec<OrgFunding>,
    pub donor_to_recipient_flows: Vec<FundingPair>,
    pub related_plans: Vec<PlanSummary>,
    pub source_url: String,
}

impl FtsClient {
    pub fn new(http: Client, db: Database) -> Self {
        Self { http, db }
    }

    async fn fetch_json_cached(&self, url: &str) -> AppResult<String> {
        let cache_key = format!("fts:{url}");
        if let Some(cached) = self.db.get_cached(&cache_key).await? {
            return Ok(cached);
        }

        info!(%url, "Fetching OCHA FTS API");
        let resp = self
            .http
            .get(url)
            .header("Accept", "application/json")
            .send()
            .await?;
        let status = resp.status();
        let body = resp.text().await?;
        if !status.is_success() {
            return Err(AppError::Upstream(format!(
                "OCHA FTS API returned HTTP {}: {}",
                status,
                &body[..body.len().min(300)]
            )));
        }

        self.db
            .set_cached(&cache_key, "fts", &body, CACHE_TTL_FTS)
            .await?;
        Ok(body)
    }

    /// Fetch humanitarian funding flows, top donors, and active implementing organizations ("players")
    /// for a country and year from OCHA FTS Public API v1.
    pub async fn fetch_country_funding(
        &self,
        country_iso3: &str,
        year: i64,
    ) -> AppResult<CountryFundingSummary> {
        let iso = country_iso3.trim().to_uppercase();
        let flow_url = format!(
            "{FTS_BASE}/fts/flow?countryISO3={}&year={}&limit=250",
            urlencoding::encode(&iso),
            year
        );

        let body = self.fetch_json_cached(&flow_url).await?;
        let root: Value = serde_json::from_str(&body)?;
        let data = root.get("data").unwrap_or(&root);

        let incoming = data.get("incoming");
        let mut total_incoming_usd = incoming
            .and_then(|v| v.get("fundingTotal"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let total_pledges_usd = incoming
            .and_then(|v| v.get("pledgeTotal"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let mut flow_count = incoming
            .and_then(|v| v.get("flowCount"))
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize;

        let mut donor_totals: HashMap<String, (f64, usize)> = HashMap::new();
        let mut recipient_totals: HashMap<String, (f64, usize)> = HashMap::new();
        let mut pair_totals: HashMap<(String, String), f64> = HashMap::new();
        let mut summed_flows = 0.0;

        if let Some(flows) = data.get("flows").and_then(Value::as_array) {
            if flow_count == 0 {
                flow_count = flows.len();
            }
            for flow in flows {
                let amount = flow.get("amountUSD").and_then(Value::as_f64).unwrap_or(0.0);
                if amount <= 0.0 {
                    continue;
                }
                summed_flows += amount;

                let donors = extract_objects(flow.get("sourceObjects"), "Organization");
                let recipients = extract_objects(flow.get("destinationObjects"), "Organization");

                let donor_name = donors
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "Unspecified Donor".to_string());
                let recipient_name = recipients
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "Unspecified Implementing Partner".to_string());

                let d_entry = donor_totals.entry(donor_name.clone()).or_insert((0.0, 0));
                d_entry.0 += amount;
                d_entry.1 += 1;

                let r_entry = recipient_totals
                    .entry(recipient_name.clone())
                    .or_insert((0.0, 0));
                r_entry.0 += amount;
                r_entry.1 += 1;

                if donor_name != recipient_name {
                    *pair_totals.entry((donor_name, recipient_name)).or_insert(0.0) += amount;
                }
            }
        }

        if total_incoming_usd <= 0.0 && summed_flows > 0.0 {
            total_incoming_usd = summed_flows;
        }

        let mut top_donors: Vec<OrgFunding> = donor_totals
            .into_iter()
            .map(|(name, (amount_usd, flow_count))| OrgFunding {
                name,
                amount_usd,
                flow_count,
            })
            .collect();
        top_donors.sort_by(|a, b| b.amount_usd.total_cmp(&a.amount_usd));
        top_donors.truncate(12);

        let mut top_recipients: Vec<OrgFunding> = recipient_totals
            .into_iter()
            .map(|(name, (amount_usd, flow_count))| OrgFunding {
                name,
                amount_usd,
                flow_count,
            })
            .collect();
        top_recipients.sort_by(|a, b| b.amount_usd.total_cmp(&a.amount_usd));
        top_recipients.truncate(12);

        let mut donor_to_recipient_flows: Vec<FundingPair> = pair_totals
            .into_iter()
            .map(|((donor, recipient), amount_usd)| FundingPair {
                donor,
                recipient,
                amount_usd,
            })
            .collect();
        donor_to_recipient_flows.sort_by(|a, b| b.amount_usd.total_cmp(&a.amount_usd));
        donor_to_recipient_flows.truncate(18);

        // Best-effort match against annual Humanitarian Response Plans
        let related_plans = self
            .fetch_plans_for_year(year)
            .await
            .unwrap_or_default()
            .into_iter()
            .filter(|p| {
                p.countries
                    .iter()
                    .any(|c| c.eq_ignore_ascii_case(&iso))
            })
            .collect();

        Ok(CountryFundingSummary {
            country_iso3: iso,
            year,
            total_incoming_usd,
            total_pledges_usd,
            flow_count,
            top_donors,
            top_recipients,
            donor_to_recipient_flows,
            related_plans,
            source_url: flow_url,
        })
    }

    pub async fn fetch_plans_for_year(&self, year: i64) -> AppResult<Vec<PlanSummary>> {
        let plans_url = format!("{FTS_BASE}/plan/year/{year}");
        let flows_url = format!("{FTS_BASE}/fts/flow?year={year}&groupby=plan");

        let (plans_body, flows_res) = tokio::join!(
            self.fetch_json_cached(&plans_url),
            self.fetch_json_cached(&flows_url),
        );
        let body = plans_body?;

        // Build actual received funding map by planId from OCHA FTS groupby=plan report3
        let mut funding_by_plan: HashMap<String, f64> = HashMap::new();
        if let Ok(flows_body) = flows_res {
            if let Ok(flows_root) = serde_json::from_str::<Value>(&flows_body) {
                if let Some(objects) = flows_root
                    .get("data")
                    .and_then(|d| d.get("report3"))
                    .and_then(|r| r.get("fundingTotals"))
                    .and_then(|ft| ft.get("objects"))
                    .and_then(Value::as_array)
                {
                    for obj in objects {
                        if let Some(breakdown) =
                            obj.get("objectsBreakdown").and_then(Value::as_array)
                        {
                            for entry in breakdown {
                                if let Some(pid) = entry.get("id").and_then(|v| {
                                    v.as_str()
                                        .map(ToString::to_string)
                                        .or_else(|| v.as_i64().map(|n| n.to_string()))
                                }) {
                                    let amt = entry
                                        .get("totalFunding")
                                        .and_then(Value::as_f64)
                                        .unwrap_or(0.0);
                                    if amt > 0.0 {
                                        *funding_by_plan.entry(pid).or_insert(0.0) += amt;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        let root: Value = serde_json::from_str(&body)?;
        let arr = root
            .get("data")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        let mut plans = Vec::new();
        for item in arr {
            let id = item
                .get("id")
                .map(|v| v.to_string().trim_matches('"').to_string())
                .unwrap_or_default();
            let name = item
                .get("planVersion")
                .and_then(|v| v.get("name"))
                .and_then(Value::as_str)
                .or_else(|| item.get("name").and_then(Value::as_str))
                .unwrap_or("Humanitarian Response Plan")
                .to_string();

            let requirements_usd = item
                .get("revisedRequirements")
                .and_then(Value::as_f64)
                .or_else(|| item.get("origRequirements").and_then(Value::as_f64))
                .unwrap_or(0.0);

            let funding_usd = funding_by_plan
                .get(&id)
                .copied()
                .or_else(|| {
                    item.get("funding")
                        .and_then(|f| f.get("totalFunding"))
                        .and_then(Value::as_f64)
                })
                .unwrap_or(0.0);

            let coverage_pct = if requirements_usd > 0.0 {
                (funding_usd / requirements_usd) * 100.0
            } else {
                0.0
            };

            let mut countries = Vec::new();
            if let Some(locs) = item.get("locations").and_then(Value::as_array) {
                for loc in locs {
                    if let Some(iso3) = loc.get("iso3").and_then(Value::as_str) {
                        countries.push(iso3.to_uppercase());
                    }
                }
            }

            if requirements_usd > 0.0 || funding_usd > 0.0 {
                plans.push(PlanSummary {
                    id,
                    name,
                    year,
                    requirements_usd,
                    funding_usd,
                    coverage_pct,
                    countries,
                });
            }
        }

        plans.sort_by(|a, b| b.requirements_usd.total_cmp(&a.requirements_usd));
        Ok(plans)
    }
}

fn extract_objects(val: Option<&Value>, target_type: &str) -> Vec<String> {
    let Some(arr) = val.and_then(Value::as_array) else {
        return vec![];
    };
    arr.iter()
        .filter(|obj| {
            obj.get("type")
                .and_then(Value::as_str)
                .map(|t| t.eq_ignore_ascii_case(target_type))
                .unwrap_or(false)
        })
        .filter_map(|obj| obj.get("name").and_then(Value::as_str).map(ToString::to_string))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_source_and_dest_orgs() {
        let flow: Value = serde_json::from_str(
            r#"{
                "sourceObjects": [
                    {"type": "Organization", "name": "Germany, Government of"},
                    {"type": "Location", "name": "Germany"}
                ],
                "destinationObjects": [
                    {"type": "Organization", "name": "UNHCR"}
                ]
            }"#,
        )
        .unwrap();
        assert_eq!(
            extract_objects(flow.get("sourceObjects"), "Organization"),
            vec!["Germany, Government of"]
        );
        assert_eq!(
            extract_objects(flow.get("destinationObjects"), "Organization"),
            vec!["UNHCR"]
        );
    }
}

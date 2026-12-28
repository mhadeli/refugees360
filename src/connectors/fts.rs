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
                body.chars().take(300).collect::<String>()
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
            "{FTS_BASE}/fts/flow?countryISO3={}&year={}&limit=1000",
            urlencoding::encode(&iso),
            year
        );

        // FTS returns at most 1,000 flows per page, so follow its links to the last page.
        let mut flows: Vec<Value> = Vec::new();
        let mut incoming = Value::Null;
        let mut next_page = Some(flow_url.clone());
        while let Some(page_url) = next_page {
            let mut root: Value = serde_json::from_str(&self.fetch_json_cached(&page_url).await?)?;
            next_page = root
                .pointer("/meta/nextLink")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            if let Some(totals) = root.pointer_mut("/data/incoming") {
                incoming = totals.take();
            }
            match root.pointer_mut("/data/flows").map(Value::take) {
                Some(Value::Array(page)) if !page.is_empty() => flows.extend(page),
                _ => break,
            }
        }

        let mut total_incoming_usd = incoming
            .get("fundingTotal")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let total_pledges_usd = incoming
            .get("pledgeTotal")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let mut flow_count = incoming
            .get("flowCount")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize;

        let mut donor_totals: HashMap<String, (f64, usize)> = HashMap::new();
        let mut recipient_totals: HashMap<String, (f64, usize)> = HashMap::new();
        let mut pair_totals: HashMap<(String, String), f64> = HashMap::new();
        let mut summed_flows = 0.0;

        if flow_count == 0 {
            flow_count = flows.len();
        }
        for flow in &flows {
            let amount = flow.get("amountUSD").and_then(Value::as_f64).unwrap_or(0.0);
            // Leave out money moving inside or out of the country, and pledges not yet committed.
            let received = flow["boundary"] == "incoming" && flow["status"] != "pledge";
            if !received || amount <= 0.0 {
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

        // Both must succeed: without the funding totals, every plan would look 0% funded.
        let (body, flows_body) = tokio::try_join!(
            self.fetch_json_cached(&plans_url),
            self.fetch_json_cached(&flows_url),
        )?;

        // Build actual received funding map by planId from OCHA FTS groupby=plan report3
        let mut funding_by_plan: HashMap<String, f64> = HashMap::new();
        let flows_root: Value = serde_json::from_str(&flows_body)?;
        let objects = flows_root
            .pointer("/data/report3/fundingTotals/objects")
            .and_then(Value::as_array);
        for entry in objects
            .into_iter()
            .flatten()
            .filter_map(|obj| obj.get("objectsBreakdown").and_then(Value::as_array))
            .flatten()
        {
            let Some(pid) = entry.get("id").and_then(|v| {
                v.as_str()
                    .map(ToString::to_string)
                    .or_else(|| v.as_i64().map(|n| n.to_string()))
            }) else {
                continue;
            };
            let amt = entry
                .get("totalFunding")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            if amt > 0.0 {
                *funding_by_plan.entry(pid).or_insert(0.0) += amt;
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

            let funding_usd = funding_by_plan.get(&id).copied().unwrap_or(0.0);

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
    use serde_json::json;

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

    #[tokio::test]
    async fn adds_up_every_page_of_received_money() {
        let base = "https://api.hpc.tools/v1/public";
        let first = format!("{base}/fts/flow?countryISO3=SDN&year=2025&limit=1000");
        let flow = |usd: i64, boundary: &str, status: &str| {
            json!({
                "amountUSD": usd, "boundary": boundary, "status": status,
                "sourceObjects": [{"type": "Organization", "name": "Donor"}],
                "destinationObjects": [{"type": "Organization", "name": "Agency"}]
            })
        };
        let pages = [
            (first.clone(), json!({
                "meta": {"nextLink": format!("{first}&page=2")},
                "data": {"incoming": {"fundingTotal": 300}, "flows": [
                    flow(100, "incoming", "paid"),
                    flow(70, "internal", "paid"),
                    flow(50, "incoming", "pledge")
                ]}
            }).to_string()),
            (format!("{first}&page=2"), json!({
                "meta": {},
                "data": {"incoming": {"fundingTotal": 300}, "flows": [flow(200, "incoming", "commitment")]}
            }).to_string()),
            (format!("{base}/plan/year/2025"), json!({"data": [{"id": 1, "revisedRequirements": 900}]}).to_string()),
            (format!("{base}/fts/flow?year=2025&groupby=plan"), "<html>down</html>".to_string()),
        ];
        let db = Database::connect("sqlite::memory:").await.unwrap();
        for (url, body) in &pages {
            db.set_cached(&format!("fts:{url}"), "fts", body, 60).await.unwrap();
        }
        let fts = FtsClient::new(Client::new(), db);

        let summary = fts.fetch_country_funding("SDN", 2025).await.unwrap();
        assert_eq!(summary.top_donors[0].amount_usd, 300.0);
        assert_eq!(summary.top_recipients[0].amount_usd, 300.0);

        // Missing funding totals must be an error, not "0% funded".
        assert!(fts.fetch_plans_for_year(2025).await.is_err());
    }
}

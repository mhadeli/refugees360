use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tracing::info;

use crate::error::{AppError, AppResult};

const GEMINI_BASE: &str = "https://generativelanguage.googleapis.com/v1beta/models";

#[derive(Clone)]
pub struct GeminiClient {
    http: Client,
    api_key: String,
    model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Content {
    pub role: String,
    pub parts: Vec<Part>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Part {
    FunctionCall {
        #[serde(rename = "functionCall")]
        function_call: FunctionCall,
        #[serde(rename = "thoughtSignature", skip_serializing_if = "Option::is_none")]
        thought_signature: Option<String>,
    },
    FunctionResponse {
        #[serde(rename = "functionResponse")]
        function_response: FunctionResponse,
    },
    Text {
        text: String,
    },
    Raw(Value),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionCall {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub args: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    pub response: Value,
}

#[derive(Debug, Clone)]
pub struct GeminiTurnResult {
    pub model_content: Content,
    pub text: String,
    pub function_calls: Vec<FunctionCall>,
}

impl GeminiClient {
    pub fn new(http: Client, api_key: String, model: String) -> Self {
        Self {
            http,
            api_key,
            model,
        }
    }

    pub async fn generate_with_tools(
        &self,
        system_prompt: &str,
        contents: &[Content],
        tool_declarations: &Value,
        allow_tools: bool,
    ) -> AppResult<GeminiTurnResult> {
        let url = format!("{GEMINI_BASE}/{}:generateContent", self.model);
        let payload = json!({
            "systemInstruction": {
                "parts": [{ "text": system_prompt }]
            },
            "contents": contents,
            "tools": [{
                "functionDeclarations": tool_declarations
            }],
            "toolConfig": {
                "functionCallingConfig": {
                    "mode": if allow_tools { "AUTO" } else { "NONE" }
                }
            },
            "generationConfig": {
                "temperature": 0.2
            }
        });

        info!(model = %self.model, turns = contents.len(), "Calling Gemini API");
        let resp = self
            .http
            .post(&url)
            .header("x-goog-api-key", &self.api_key)
            .header("Content-Type", "application/json")
            .json(&payload)
            .send()
            .await?;

        let status = resp.status();
        let body = resp.text().await?;
        if !status.is_success() {
            return Err(AppError::Upstream(format!(
                "Gemini API error (HTTP {}): {}",
                status,
                body.chars().take(500).collect::<String>()
            )));
        }

        let parsed: Value = serde_json::from_str(&body)?;
        let candidate = parsed
            .get("candidates")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .ok_or_else(|| {
                AppError::Upstream(format!(
                    "Gemini returned no candidates: {}",
                    body.chars().take(400).collect::<String>()
                ))
            })?;

        let raw_parts = candidate
            .get("content")
            .and_then(|c| c.get("parts"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        let mut parts: Vec<Part> = Vec::new();
        let mut text_chunks: Vec<String> = Vec::new();
        let mut function_calls: Vec<FunctionCall> = Vec::new();

        for p in raw_parts {
            if let Some(fc) = p.get("functionCall") {
                let id = fc
                    .get("id")
                    .and_then(Value::as_str)
                    .map(ToString::to_string);
                let name = fc
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let args = fc.get("args").cloned().unwrap_or_else(|| json!({}));
                let thought_signature = p
                    .get("thoughtSignature")
                    .and_then(Value::as_str)
                    .map(ToString::to_string);
                let call = FunctionCall { id, name, args };
                function_calls.push(call.clone());
                parts.push(Part::FunctionCall {
                    function_call: call,
                    thought_signature,
                });
            } else if let Some(t) = p.get("text").and_then(Value::as_str) {
                let is_thought = p.get("thought").and_then(Value::as_bool).unwrap_or(false);
                if !is_thought {
                    text_chunks.push(t.to_string());
                    parts.push(Part::Text {
                        text: t.to_string(),
                    });
                } else {
                    // Preserve thought parts (and any attached thoughtSignature) for Gemini 3.x tool turns
                    parts.push(Part::Raw(p));
                }
            }
        }

        Ok(GeminiTurnResult {
            model_content: Content {
                role: "model".to_string(),
                parts,
            },
            text: text_chunks.join("\n"),
            function_calls,
        })
    }
}

pub fn tool_declarations() -> Value {
    json!([
        {
            "name": "resolve_locations",
            "description": "Resolve a country or region name (e.g. 'Sudan', 'DRC', 'Syria', 'Turkey') into official ISO3 codes and coordinates.",
            "parameters": {
                "type": "OBJECT",
                "properties": {
                    "query": {
                        "type": "STRING",
                        "description": "Country name, alias, or region to search."
                    }
                },
                "required": ["query"]
            }
        },
        {
            "name": "get_population_stats",
            "description": "Fetch official UNHCR forced displacement statistics (refugees, asylum-seekers, IDPs, stateless persons, OIP). Use mode='trend' for multi-year trends, mode='top_origins' to rank origin countries, or mode='top_hosts' to rank host/asylum countries.",
            "parameters": {
                "type": "OBJECT",
                "properties": {
                    "mode": {
                        "type": "STRING",
                        "enum": ["trend", "top_origins", "top_hosts"],
                        "description": "Whether to return a multi-year time-series trend, top countries of origin, or top host/asylum countries."
                    },
                    "coo_iso3": {
                        "type": "STRING",
                        "description": "Optional ISO3 Country of Origin filter (e.g. 'SYR', 'SDN', 'UKR', 'AFG')."
                    },
                    "coa_iso3": {
                        "type": "STRING",
                        "description": "Optional ISO3 Country of Asylum/Host filter (e.g. 'DEU', 'TUR', 'TCD', 'UGA')."
                    },
                    "year_from": {
                        "type": "INTEGER",
                        "description": "Start year for trend mode (e.g. 2015). Defaults to 2015."
                    },
                    "year_to": {
                        "type": "INTEGER",
                        "description": "End year for trend mode or target year for rankings. Defaults to latest available UNHCR year."
                    },
                    "limit": {
                        "type": "INTEGER",
                        "description": "Max rows for rankings (default 12; use up to 40 for choropleth maps)."
                    },
                    "viz_type": {
                        "type": "STRING",
                        "enum": ["auto", "bar", "treemap", "choropleth", "line", "area", "table", "kpi"],
                        "description": "Exact visual format requested by the user. Returns ONLY this single visual."
                    }
                },
                "required": ["mode"]
            }
        },
        {
            "name": "compare_countries",
            "description": "Compare multi-year displacement trends of 2 to 6 countries side-by-side on ONE unified directly-labeled line chart (e.g. comparing Syria, Ukraine, Sudan, and Afghanistan from 2015 to 2026).",
            "parameters": {
                "type": "OBJECT",
                "properties": {
                    "countries_iso3": {
                        "type": "ARRAY",
                        "items": { "type": "STRING" },
                        "description": "List of 2 to 6 ISO3 country codes to compare (e.g. ['SYR', 'UKR', 'SDN', 'AFG'])."
                    },
                    "role": {
                        "type": "STRING",
                        "enum": ["origin", "host"],
                        "description": "'origin' to compare countries people fled from, or 'host' to compare asylum/hosting countries (default 'origin')."
                    },
                    "metric": {
                        "type": "STRING",
                        "enum": ["cross_border", "refugees", "asylum_seekers", "idps", "total"],
                        "description": "Which metric to plot (default 'cross_border' = refugees + asylum_seekers + OIP)."
                    },
                    "year_from": {
                        "type": "INTEGER",
                        "description": "Start year (default 2015)."
                    },
                    "year_to": {
                        "type": "INTEGER",
                        "description": "End year (defaults to latest available UNHCR year)."
                    }
                },
                "required": ["countries_iso3"]
            }
        },
        {
            "name": "get_movement_corridors",
            "description": "Fetch origin-to-asylum refugee movement corridors for a specific year to render an interactive World Flow Map, Sankey diagram, and corridor table.",
            "parameters": {
                "type": "OBJECT",
                "properties": {
                    "coo_iso3": {
                        "type": "STRING",
                        "description": "Optional ISO3 Country of Origin to map outbound flows (e.g. 'SDN', 'UKR', 'SYR')."
                    },
                    "coa_iso3": {
                        "type": "STRING",
                        "description": "Optional ISO3 Country of Asylum to map inbound flows (e.g. 'DEU', 'UGA', 'TCD')."
                    },
                    "year": {
                        "type": "INTEGER",
                        "description": "Target year (defaults to latest available UNHCR year)."
                    },
                    "limit": {
                        "type": "INTEGER",
                        "description": "Number of top corridors to return (default 15)."
                    },
                    "viz_type": {
                        "type": "STRING",
                        "enum": ["flow_map", "sankey", "table"],
                        "description": "Exact visual to render: 'flow_map' (default world arc map), 'sankey' (flow diagram), or 'table'. Returns ONLY this single visual."
                    }
                }
            }
        },
        {
            "name": "get_demographics",
            "description": "Fetch UNHCR demographic breakdown by age cohorts (0-4, 5-11, 12-17, 18-59, 60+) and gender (Female vs Male). Covers refugees only, not asylum-seekers or internally displaced people. Renders a true mirrored Population Pyramid by default, or grouped bar / gender donut when requested.",
            "parameters": {
                "type": "OBJECT",
                "properties": {
                    "coo_iso3": {
                        "type": "STRING",
                        "description": "Optional ISO3 Country of Origin."
                    },
                    "coa_iso3": {
                        "type": "STRING",
                        "description": "Optional ISO3 Country of Asylum."
                    },
                    "year": {
                        "type": "INTEGER",
                        "description": "Target year (defaults to latest available year)."
                    },
                    "viz_type": {
                        "type": "STRING",
                        "enum": ["pyramid", "bar", "gender_split"],
                        "description": "Preferred visualization: 'pyramid' (default mirrored Female/Male Population Pyramid), 'bar' (grouped bars), or 'gender_split' (gender & youth donut)."
                    }
                }
            }
        },
        {
            "name": "get_asylum_and_solutions",
            "description": "Fetch UNHCR new asylum applications (first-time claims, without appeals or repeat claims), asylum decisions (recognized vs rejected), or durable solutions (resettlement, voluntary repatriation, naturalization).",
            "parameters": {
                "type": "OBJECT",
                "properties": {
                    "dataset": {
                        "type": "STRING",
                        "enum": ["asylum_applications", "asylum_decisions", "solutions"],
                        "description": "Which dataset to query."
                    },
                    "coo_iso3": {
                        "type": "STRING",
                        "description": "Optional ISO3 Country of Origin."
                    },
                    "coa_iso3": {
                        "type": "STRING",
                        "description": "Optional ISO3 Country of Asylum."
                    },
                    "year_from": {
                        "type": "INTEGER",
                        "description": "Start year (default 2018)."
                    },
                    "year_to": {
                        "type": "INTEGER",
                        "description": "End year (default latest year)."
                    }
                },
                "required": ["dataset"]
            }
        },
        {
            "name": "get_funding_and_players",
            "description": "Fetch humanitarian funding flows, top donor governments, top implementing organizations/NGOs/UN agencies ('players'), and Humanitarian Response Plan funding gaps from UN OCHA FTS.",
            "parameters": {
                "type": "OBJECT",
                "properties": {
                    "country_iso3": {
                        "type": "STRING",
                        "description": "Optional ISO3 country code (e.g. 'SDN', 'UKR', 'SYR', 'TCD', 'AFG'). Omit to get top global Humanitarian Response Plans and funding gaps."
                    },
                    "year": {
                        "type": "INTEGER",
                        "description": "Funding year (e.g. 2024 or 2025). Defaults to the current year."
                    },
                    "viz_type": {
                        "type": "STRING",
                        "enum": ["sankey", "treemap", "players", "kpi", "gap_bars"],
                        "description": "Exact visual to render for country funding ('sankey' for donor->agency flows, 'treemap' for agency share, 'players' for donor/NGO cards, 'kpi' for funding summary) or global plans ('gap_bars'). Returns ONLY this single visual."
                    }
                }
            }
        },
        {
            "name": "get_context_updates",
            "description": "Fetch latest humanitarian situation reports and news briefs from UN News / ReliefWeb to explain recent events and crisis drivers.",
            "parameters": {
                "type": "OBJECT",
                "properties": {
                    "query": {
                        "type": "STRING",
                        "description": "Country or crisis keyword (e.g. 'Sudan', 'Lebanon', 'Rohingya', 'Ukraine')."
                    },
                    "limit": {
                        "type": "INTEGER",
                        "description": "Number of updates to return (default 6)."
                    }
                },
                "required": ["query"]
            }
        },
        {
            "name": "get_host_burden_metrics",
            "description": "Combine UNHCR refugee hosting counts with World Bank Population & GDP per capita to rank host countries by refugees per 1,000 inhabitants and economic capacity.",
            "parameters": {
                "type": "OBJECT",
                "properties": {
                    "year": {
                        "type": "INTEGER",
                        "description": "Target UNHCR year (defaults to latest available year)."
                    },
                    "countries_iso3": {
                        "type": "ARRAY",
                        "items": { "type": "STRING" },
                        "description": "Optional list of ISO3 host countries to compare (e.g. ['LBN', 'JOR', 'TUR', 'TCD', 'UGA', 'DEU']). If omitted, evaluates the top 15 refugee-hosting countries globally."
                    },
                    "viz_type": {
                        "type": "STRING",
                        "enum": ["scatter", "bar", "table"],
                        "description": "Exact visual to render: 'scatter' (default GDP vs per-capita quadrant), 'bar' (per 1,000 residents bars), or 'table'. Returns ONLY this single visual."
                    }
                }
            }
        },
        {
            "name": "get_unrwa_and_idmc",
            "description": "Fetch official UNRWA Palestine refugee statistics (/unrwa/) or IDMC conflict internal displacement statistics (/idmc/) via the UNHCR Data Finder API.",
            "parameters": {
                "type": "OBJECT",
                "properties": {
                    "dataset": {
                        "type": "STRING",
                        "enum": ["unrwa", "idmc"],
                        "description": "'unrwa' for Palestine refugees under UNRWA mandate, or 'idmc' for conflict-induced internally displaced persons."
                    },
                    "mode": {
                        "type": "STRING",
                        "enum": ["trend", "by_country"],
                        "description": "'trend' for multi-year totals or 'by_country' to rank countries for a given year."
                    },
                    "country_iso3": {
                        "type": "STRING",
                        "description": "Optional ISO3 country filter (e.g. 'JOR', 'LBN', 'SYR', 'PSE', 'SDN', 'COD', 'UKR')."
                    },
                    "year_from": {
                        "type": "INTEGER",
                        "description": "Start year for trend mode (default 2015)."
                    },
                    "year_to": {
                        "type": "INTEGER",
                        "description": "Target/end year (defaults to latest available year)."
                    }
                },
                "required": ["dataset"]
            }
        },
        {
            "name": "get_eu_asylum_monthly",
            "description": "Fetch high-frequency MONTHLY first-time asylum applications in Europe from Eurostat (migr_asyappctzm) for EU-27 overall or a specific European country.",
            "parameters": {
                "type": "OBJECT",
                "properties": {
                    "country_iso3": {
                        "type": "STRING",
                        "description": "Optional European ISO3 country code (e.g. 'DEU', 'FRA', 'ESP', 'ITA', 'GRC', 'POL', 'NLD'). Omit for EU-27 total."
                    },
                    "since_month": {
                        "type": "STRING",
                        "description": "Start month in YYYY-MM format (default '2024-01')."
                    }
                }
            }
        },
        {
            "name": "search_global_media",
            "description": "Search real-time global media coverage about refugee crises, border policies, and displacement events using the GDELT 2.0 DOC API (with automatic UN News fallback).",
            "parameters": {
                "type": "OBJECT",
                "properties": {
                    "query": {
                        "type": "STRING",
                        "description": "Topic, country, or border corridor (e.g. 'Sudan Chad border', 'Mediterranean rescues', 'EU asylum pact')."
                    },
                    "limit": {
                        "type": "INTEGER",
                        "description": "Number of articles to return (default 8)."
                    }
                },
                "required": ["query"]
            }
        },
        {
            "name": "get_field_presence_3w",
            "description": "Fetch 3W Operational Presence (Who does What, Where — active NGOs & UN agencies by sector and province) from OCHA HDX HAPI v2 (requires HDX_HAPI_EMAIL in .env; automatically falls back to OCHA FTS implementing partners if unconfigured).",
            "parameters": {
                "type": "OBJECT",
                "properties": {
                    "country_iso3": {
                        "type": "STRING",
                        "description": "ISO3 country code (e.g. 'SDN', 'TCD', 'SYR', 'UKR', 'COD', 'ETH')."
                    }
                },
                "required": ["country_iso3"]
            }
        }
    ])
}

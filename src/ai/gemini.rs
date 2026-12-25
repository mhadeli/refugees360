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
                    "mode": "AUTO"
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
                &body[..body.len().min(500)]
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
                    &body[..body.len().min(400)]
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
                        "description": "Max rows for rankings (default 12)."
                    }
                },
                "required": ["mode"]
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
                    }
                }
            }
        },
        {
            "name": "get_demographics",
            "description": "Fetch UNHCR demographic breakdown by age cohorts (0-4, 5-11, 12-17, 18-59, 60+) and gender (Female vs Male).",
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
                    }
                }
            }
        },
        {
            "name": "get_asylum_and_solutions",
            "description": "Fetch UNHCR asylum applications, asylum decisions (recognized vs rejected), or durable solutions (resettlement, voluntary repatriation, naturalization).",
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
                        "description": "Funding year (e.g. 2024 or 2025). Defaults to 2025."
                    }
                }
            }
        },
        {
            "name": "get_context_updates",
            "description": "Fetch latest humanitarian situation reports and news briefs from ReliefWeb / UNHCR to explain recent events and crisis drivers.",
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
        }
    ])
}

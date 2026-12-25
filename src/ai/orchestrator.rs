use std::collections::{BTreeMap, HashMap, HashSet};

use futures::future::join_all;
use serde_json::{Map, Value, json};
use tokio::sync::mpsc;
use tracing::warn;
use uuid::Uuid;

use crate::{
    ai::{
        gemini::{Content, FunctionCall, FunctionResponse, GeminiClient, Part, tool_declarations},
        prompts::SYSTEM_PROMPT,
    },
    connectors::{
        context::ContextClient,
        eurostat::EurostatClient,
        fts::FtsClient,
        gdelt::GdeltClient,
        hapi::HapiClient,
        unhcr::{UnhcrClient, UnhcrQuery},
        worldbank::WorldBankClient,
    },
    db::{
        Database,
        countries::{coords_for_iso3, name_for_iso3},
    },
    error::{AppError, AppResult},
    models::{
        ChartSeries, ChatStreamEvent, EntityCard, FlowArc, KpiItem, SankeyLink, SankeyNode,
        SourceCitation, TableColumn, VisualBlock,
    },
};

#[derive(Clone)]
pub struct Orchestrator {
    pub db: Database,
    pub unhcr: UnhcrClient,
    pub fts: FtsClient,
    pub context: ContextClient,
    pub worldbank: WorldBankClient,
    pub eurostat: EurostatClient,
    pub gdelt: GdeltClient,
    pub hapi: HapiClient,
    pub gemini: Option<GeminiClient>,
}

struct ToolOutcome {
    id: Option<String>,
    name: String,
    response_json: Value,
    visuals: Vec<VisualBlock>,
    citations: Vec<SourceCitation>,
}

impl Orchestrator {
    pub async fn run_chat(
        &self,
        conversation_id: Option<String>,
        user_message: String,
        tx: mpsc::Sender<ChatStreamEvent>,
    ) -> AppResult<()> {
        let Some(gemini) = &self.gemini else {
            let _ = tx
                .send(ChatStreamEvent::Error {
                    message: "GEMINI_API_KEY is not configured. Copy .env.example to .env, add your Gemini API key, and restart the Rust server.".to_string(),
                })
                .await;
            return Ok(());
        };

        let conv_id = self
            .db
            .ensure_conversation(conversation_id.as_deref(), &user_message)
            .await?;

        // Load prior turns for conversational continuity (last 10 messages)
        let history = self.db.get_messages(&conv_id).await?;
        let mut contents: Vec<Content> = history
            .iter()
            .rev()
            .take(10)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|m| Content {
                role: if m.role == "assistant" {
                    "model".to_string()
                } else {
                    "user".to_string()
                },
                parts: vec![Part::Text {
                    text: m.content.clone(),
                }],
            })
            .collect();

        // Persist user message
        self.db
            .append_message(&conv_id, "user", &user_message, &[], &[])
            .await?;

        contents.push(Content {
            role: "user".to_string(),
            parts: vec![Part::Text {
                text: user_message.clone(),
            }],
        });

        let _ = tx
            .send(ChatStreamEvent::Status {
                message: "Planning humanitarian data queries...".to_string(),
            })
            .await;

        let decls = tool_declarations();
        let mut all_visuals: Vec<VisualBlock> = Vec::new();
        let mut all_citations: Vec<SourceCitation> = Vec::new();
        let mut tools_used: Vec<String> = Vec::new();
        let mut final_text = String::new();

        for round in 0..5 {
            let turn = gemini
                .generate_with_tools(SYSTEM_PROMPT, &contents, &decls)
                .await?;

            contents.push(turn.model_content.clone());

            if turn.function_calls.is_empty() {
                final_text = turn.text;
                break;
            }

            // Notify UI of all tool calls in this round
            for fc in &turn.function_calls {
                tools_used.push(fc.name.clone());
                let _ = tx
                    .send(ChatStreamEvent::ToolCall {
                        name: fc.name.clone(),
                        label: human_tool_label(fc),
                    })
                    .await;
            }

            // Execute all requested tool calls concurrently
            let futures = turn
                .function_calls
                .iter()
                .map(|fc| self.execute_tool(fc.clone()));
            let outcomes = join_all(futures).await;

            let mut response_parts: Vec<Part> = Vec::new();
            for outcome in outcomes {
                for v in outcome.visuals {
                    let _ = tx.send(ChatStreamEvent::Visual { block: v.clone() }).await;
                    all_visuals.push(v);
                }
                all_citations.extend(outcome.citations);
                response_parts.push(Part::FunctionResponse {
                    function_response: FunctionResponse {
                        id: outcome.id,
                        name: outcome.name,
                        response: outcome.response_json,
                    },
                });
            }

            contents.push(Content {
                role: "user".to_string(),
                parts: response_parts,
            });

            if round == 4 {
                final_text = "I gathered the verified humanitarian data shown in the visual canvas above. Ask a follow-up question to drill deeper into any corridor, country, or funding flow.".to_string();
            } else {
                let _ = tx
                    .send(ChatStreamEvent::Status {
                        message: "Synthesizing 360° intelligence briefing...".to_string(),
                    })
                    .await;
            }
        }

        let (markdown, follow_ups) = extract_follow_ups(&final_text);
        let deduped_citations = dedupe_citations(all_citations);

        let msg_id = self
            .db
            .append_message(&conv_id, "assistant", &markdown, &all_visuals, &tools_used)
            .await?;

        let _ = tx
            .send(ChatStreamEvent::Answer {
                markdown,
                follow_ups,
                citations: deduped_citations,
            })
            .await;

        let _ = tx
            .send(ChatStreamEvent::Done {
                conversation_id: conv_id,
                message_id: msg_id,
            })
            .await;

        Ok(())
    }

    /// Generates the default live Global 360° Overview dashboard (works even before GEMINI_API_KEY is set).
    pub async fn build_global_overview(&self) -> AppResult<Vec<VisualBlock>> {
        let latest = self.unhcr.fetch_latest_year().await;
        let trend_call = FunctionCall {
            id: None,
            name: "get_population_stats".into(),
            args: json!({ "mode": "trend", "year_from": latest - 9, "year_to": latest }),
        };
        let corridors_call = FunctionCall {
            id: None,
            name: "get_movement_corridors".into(),
            args: json!({ "year": latest, "limit": 80 }),
        };
        let origins_call = FunctionCall {
            id: None,
            name: "get_population_stats".into(),
            args: json!({ "mode": "top_origins", "year_to": latest, "limit": 10 }),
        };
        let plans_call = FunctionCall {
            id: None,
            name: "get_funding_and_players".into(),
            args: json!({ "year": latest }),
        };
        let news_call = FunctionCall {
            id: None,
            name: "get_context_updates".into(),
            args: json!({ "query": "refugees", "limit": 6 }),
        };
        let burden_call = FunctionCall {
            id: None,
            name: "get_host_burden_metrics".into(),
            args: json!({ "year": latest }),
        };

        let (trend, corridors, origins, burden, plans, news) = tokio::join!(
            self.execute_tool(trend_call),
            self.execute_tool(corridors_call),
            self.execute_tool(origins_call),
            self.execute_tool(burden_call),
            self.execute_tool(plans_call),
            self.execute_tool(news_call),
        );

        let mut visuals = Vec::new();
        // Order: KPI strip -> World Flow Map -> Global Trend -> Top Origins -> Host Burden (World Bank) -> Funding Plans -> Live Briefs
        for v in &trend.visuals {
            if matches!(v, VisualBlock::KpiStrip { .. }) {
                visuals.push(v.clone());
            }
        }
        for v in corridors.visuals {
            if matches!(v, VisualBlock::FlowMap { .. }) {
                visuals.push(v);
            }
        }
        for v in trend.visuals {
            if matches!(v, VisualBlock::Chart { .. }) {
                visuals.push(v);
            }
        }
        for v in origins.visuals {
            if matches!(v, VisualBlock::Chart { .. } | VisualBlock::Table { .. }) {
                visuals.push(v);
            }
        }
        for v in burden.visuals {
            if matches!(v, VisualBlock::Chart { .. }) {
                visuals.push(v);
            }
        }
        for v in plans.visuals {
            if matches!(v, VisualBlock::Chart { .. } | VisualBlock::Table { .. }) {
                visuals.push(v);
            }
        }
        visuals.extend(news.visuals);
        Ok(visuals)
    }

    async fn execute_tool(&self, fc: FunctionCall) -> ToolOutcome {
        let call_id = fc.id.clone();
        let name = fc.name.clone();
        let res = match name.as_str() {
            "resolve_locations" => self.tool_resolve_locations(&fc.args).await,
            "get_population_stats" => self.tool_population_stats(&fc.args).await,
            "get_movement_corridors" => self.tool_movement_corridors(&fc.args).await,
            "get_demographics" => self.tool_demographics(&fc.args).await,
            "get_asylum_and_solutions" => self.tool_asylum_and_solutions(&fc.args).await,
            "get_funding_and_players" => self.tool_funding_and_players(&fc.args).await,
            "get_context_updates" => self.tool_context_updates(&fc.args).await,
            "get_host_burden_metrics" => self.tool_host_burden_metrics(&fc.args).await,
            "get_unrwa_and_idmc" => self.tool_unrwa_and_idmc(&fc.args).await,
            "get_eu_asylum_monthly" => self.tool_eu_asylum_monthly(&fc.args).await,
            "search_global_media" => self.tool_search_global_media(&fc.args).await,
            "get_field_presence_3w" => self.tool_field_presence_3w(&fc.args).await,
            other => Err(AppError::BadRequest(format!("Unknown tool: {other}"))),
        };

        match res {
            Ok(mut outcome) => {
                outcome.id = call_id;
                outcome
            }
            Err(err) => {
                warn!(tool = %name, error = %err, "Tool execution failed");
                ToolOutcome {
                    id: call_id,
                    name,
                    response_json: json!({ "error": err.to_string() }),
                    visuals: vec![],
                    citations: vec![],
                }
            }
        }
    }

    async fn tool_resolve_locations(&self, args: &Value) -> AppResult<ToolOutcome> {
        let query = args.get("query").and_then(Value::as_str).unwrap_or("");
        let matches = self.db.resolve_country(query).await?;
        Ok(ToolOutcome {
            id: None,
            name: "resolve_locations".into(),
            response_json: json!({ "query": query, "matches": matches }),
            visuals: vec![],
            citations: vec![],
        })
    }

    async fn tool_population_stats(&self, args: &Value) -> AppResult<ToolOutcome> {
        let latest = self.unhcr.fetch_latest_year().await;
        let mode = args.get("mode").and_then(Value::as_str).unwrap_or("trend");
        let coo = clean_iso(args.get("coo_iso3"));
        let coa = clean_iso(args.get("coa_iso3"));
        let year_to = args.get("year_to").and_then(Value::as_i64).unwrap_or(latest);
        let year_from = args
            .get("year_from")
            .and_then(Value::as_i64)
            .unwrap_or((year_to - 9).max(1951));
        let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(12) as usize;

        match mode {
            "top_origins" | "top_hosts" => {
                let by_origin = mode == "top_origins";
                let q = UnhcrQuery {
                    coo: if by_origin { None } else { coo.clone() },
                    coa: if by_origin { coa.clone() } else { None },
                    coo_all: by_origin,
                    coa_all: !by_origin,
                    year: Some(year_to),
                    limit: 5000,
                    ..Default::default()
                };
                let (records, url) = self.unhcr.fetch_population(&q).await?;

                let mut agg: HashMap<String, (String, i64, i64, i64, i64)> = HashMap::new();
                for r in records {
                    let (iso, cname) = if by_origin {
                        (
                            r.coo_iso.unwrap_or_else(|| "UNK".into()),
                            r.coo_name.unwrap_or_else(|| "Unknown".into()),
                        )
                    } else {
                        (
                            r.coa_iso.unwrap_or_else(|| "UNK".into()),
                            r.coa_name.unwrap_or_else(|| "Unknown".into()),
                        )
                    };
                    if iso == "UNK" || iso == "-" || iso.is_empty() {
                        continue;
                    }
                    let entry = agg.entry(iso).or_insert((cname, 0, 0, 0, 0));
                    entry.1 += r.refugees;
                    entry.2 += r.asylum_seekers;
                    entry.3 += r.oip;
                    entry.4 += r.idps;
                }

                let mut ranked: Vec<(String, String, i64, i64, i64, i64, i64)> = agg
                    .into_iter()
                    .map(|(iso, (name, refg, asy, oip, idp))| {
                        let cross_border = refg + asy + oip;
                        (iso, name, refg, asy, oip, idp, cross_border)
                    })
                    .filter(|x| x.6 > 0)
                    .collect();
                ranked.sort_by(|a, b| b.6.cmp(&a.6));
                ranked.truncate(limit.clamp(3, 25));

                let scope_label = match (&coo, &coa) {
                    (Some(o), _) if !by_origin => format!("Host Countries for {}", label_iso(o)),
                    (_, Some(a)) if by_origin => format!("Origin Countries in {}", label_iso(a)),
                    _ if by_origin => "Top Countries of Origin (Refugees & OIP)".to_string(),
                    _ => "Top Refugee-Hosting Countries".to_string(),
                };

                let citation = SourceCitation {
                    source: "UNHCR".into(),
                    dataset: "Refugee Population Statistics API v1".into(),
                    period: year_to.to_string(),
                    url,
                };

                let categories: Vec<String> = ranked.iter().map(|r| r.1.clone()).collect();
                let chart = VisualBlock::Chart {
                    id: Uuid::new_v4().to_string(),
                    title: format!("{scope_label} ({year_to})"),
                    subtitle: Some("Stacked breakdown: Refugees, Asylum-Seekers, and Other People in Need of International Protection".into()),
                    chart_type: "horizontal_bar".into(),
                    categories,
                    series: vec![
                        ChartSeries {
                            name: "Refugees".into(),
                            data: ranked.iter().map(|r| r.2 as f64).collect(),
                            stack: Some("total".into()),
                            color: Some("#0ea5e9".into()),
                        },
                        ChartSeries {
                            name: "Asylum-Seekers".into(),
                            data: ranked.iter().map(|r| r.3 as f64).collect(),
                            stack: Some("total".into()),
                            color: Some("#f59e0b".into()),
                        },
                        ChartSeries {
                            name: "Other in Need (OIP)".into(),
                            data: ranked.iter().map(|r| r.4 as f64).collect(),
                            stack: Some("total".into()),
                            color: Some("#8b5cf6".into()),
                        },
                    ],
                    unit: "people".into(),
                    citation: citation.clone(),
                };

                let rows: Vec<Map<String, Value>> = ranked
                    .iter()
                    .enumerate()
                    .map(|(idx, r)| {
                        let mut m = Map::new();
                        m.insert("rank".into(), json!(idx + 1));
                        m.insert("country".into(), json!(r.1));
                        m.insert("iso3".into(), json!(r.0));
                        m.insert("refugees".into(), json!(r.2));
                        m.insert("asylum_seekers".into(), json!(r.3));
                        m.insert("oip".into(), json!(r.4));
                        m.insert("total".into(), json!(r.6));
                        m
                    })
                    .collect();

                let table = VisualBlock::Table {
                    id: Uuid::new_v4().to_string(),
                    title: format!("{scope_label} — Data Table ({year_to})"),
                    subtitle: Some("Sorted by total cross-border displaced population".into()),
                    columns: vec![
                        TableColumn { key: "rank".into(), label: "#".into(), align: "right".into(), format: "number".into() },
                        TableColumn { key: "country".into(), label: "Country".into(), align: "left".into(), format: "text".into() },
                        TableColumn { key: "iso3".into(), label: "ISO3".into(), align: "left".into(), format: "text".into() },
                        TableColumn { key: "refugees".into(), label: "Refugees".into(), align: "right".into(), format: "number".into() },
                        TableColumn { key: "asylum_seekers".into(), label: "Asylum-Seekers".into(), align: "right".into(), format: "number".into() },
                        TableColumn { key: "oip".into(), label: "OIP".into(), align: "right".into(), format: "number".into() },
                        TableColumn { key: "total".into(), label: "Total".into(), align: "right".into(), format: "number".into() },
                    ],
                    rows: rows.clone(),
                    citation: citation.clone(),
                };

                Ok(ToolOutcome {
            id: None,
                    name: "get_population_stats".into(),
                    response_json: json!({
                        "mode": mode,
                        "year": year_to,
                        "rankings": rows
                    }),
                    visuals: vec![chart, table],
                    citations: vec![citation],
                })
            }
            _ => {
                // Multi-year trend
                let q = UnhcrQuery {
                    coo: coo.clone(),
                    coa: coa.clone(),
                    year_from: Some(year_from),
                    year_to: Some(year_to),
                    limit: 2000,
                    ..Default::default()
                };
                let (records, url) = self.unhcr.fetch_population(&q).await?;

                let mut by_year: BTreeMap<i64, (i64, i64, i64, i64, i64)> = BTreeMap::new();
                for r in records {
                    let e = by_year.entry(r.year).or_insert((0, 0, 0, 0, 0));
                    e.0 += r.refugees;
                    e.1 += r.asylum_seekers;
                    e.2 += r.idps;
                    e.3 += r.oip;
                    e.4 += r.stateless;
                }

                let scope_title = match (&coo, &coa) {
                    (Some(o), Some(a)) => format!("{} → {}", label_iso(o), label_iso(a)),
                    (Some(o), None) => format!("Displaced from {}", label_iso(o)),
                    (None, Some(a)) => format!("Hosted in {}", label_iso(a)),
                    (None, None) => "Global Forced Displacement".to_string(),
                };

                let citation = SourceCitation {
                    source: "UNHCR".into(),
                    dataset: "Refugee Population Statistics API v1".into(),
                    period: format!("{year_from}–{year_to}"),
                    url,
                };

                let years: Vec<String> = by_year.keys().map(|y| y.to_string()).collect();
                let latest_entry = by_year.iter().next_back();
                let prev_entry = by_year.iter().rev().nth(1);

                let mut visuals = Vec::new();
                if let Some((&ly, &(refg, asy, idp, oip, stateless))) = latest_entry {
                    let total = refg + asy + idp + oip;
                    let delta = prev_entry.map(|(_, &(pr, pa, pi, po, _))| {
                        let prev_tot = pr + pa + pi + po;
                        format_pct_delta(total, prev_tot)
                    });

                    visuals.push(VisualBlock::KpiStrip {
                        id: Uuid::new_v4().to_string(),
                        title: format!("{scope_title} — Snapshot ({ly})"),
                        items: vec![
                            KpiItem {
                                label: "Refugees (UNHCR)".into(),
                                value: format_compact(refg),
                                delta: prev_entry.map(|(_, p)| format_pct_delta(refg, p.0)),
                                sublabel: Some(format!("{ly} stock")),
                                tone: Some("sky".into()),
                            },
                            KpiItem {
                                label: "Asylum-Seekers".into(),
                                value: format_compact(asy),
                                delta: prev_entry.map(|(_, p)| format_pct_delta(asy, p.1)),
                                sublabel: Some("Pending claims".into()),
                                tone: Some("amber".into()),
                            },
                            KpiItem {
                                label: "Internally Displaced (IDPs)".into(),
                                value: format_compact(idp),
                                delta: prev_entry.map(|(_, p)| format_pct_delta(idp, p.2)),
                                sublabel: Some("Within borders".into()),
                                tone: Some("rose".into()),
                            },
                            KpiItem {
                                label: "Combined Total".into(),
                                value: format_compact(total),
                                delta,
                                sublabel: Some(format!("Incl. {} OIP · {} stateless", format_compact(oip), format_compact(stateless))),
                                tone: Some("emerald".into()),
                            },
                        ],
                        citation: citation.clone(),
                    });
                }

                let has_idp = by_year.values().any(|v| v.2 > 0);
                let mut series = vec![
                    ChartSeries {
                        name: "Refugees".into(),
                        data: by_year.values().map(|v| v.0 as f64).collect(),
                        stack: Some("disp".into()),
                        color: Some("#0ea5e9".into()),
                    },
                    ChartSeries {
                        name: "Asylum-Seekers".into(),
                        data: by_year.values().map(|v| v.1 as f64).collect(),
                        stack: Some("disp".into()),
                        color: Some("#f59e0b".into()),
                    },
                ];
                if has_idp {
                    series.push(ChartSeries {
                        name: "IDPs".into(),
                        data: by_year.values().map(|v| v.2 as f64).collect(),
                        stack: Some("disp".into()),
                        color: Some("#f43f5e".into()),
                    });
                }
                if by_year.values().any(|v| v.3 > 0) {
                    series.push(ChartSeries {
                        name: "Other in Need (OIP)".into(),
                        data: by_year.values().map(|v| v.3 as f64).collect(),
                        stack: Some("disp".into()),
                        color: Some("#8b5cf6".into()),
                    });
                }

                visuals.push(VisualBlock::Chart {
                    id: Uuid::new_v4().to_string(),
                    title: format!("{scope_title} Trend ({year_from}–{year_to})"),
                    subtitle: Some("Annual end-of-year population figures (stacked)".into()),
                    chart_type: "area".into(),
                    categories: years.clone(),
                    series,
                    unit: "people".into(),
                    citation: citation.clone(),
                });

                let table_rows: Vec<Map<String, Value>> = by_year
                    .iter()
                    .rev()
                    .map(|(y, (refg, asy, idp, oip, stateless))| {
                        let mut m = Map::new();
                        m.insert("year".into(), json!(y));
                        m.insert("refugees".into(), json!(refg));
                        m.insert("asylum_seekers".into(), json!(asy));
                        m.insert("idps".into(), json!(idp));
                        m.insert("oip".into(), json!(oip));
                        m.insert("stateless".into(), json!(stateless));
                        m
                    })
                    .collect();

                visuals.push(VisualBlock::Table {
                    id: Uuid::new_v4().to_string(),
                    title: format!("{scope_title} — Annual Breakdown"),
                    subtitle: None,
                    columns: vec![
                        TableColumn { key: "year".into(), label: "Year".into(), align: "left".into(), format: "text".into() },
                        TableColumn { key: "refugees".into(), label: "Refugees".into(), align: "right".into(), format: "number".into() },
                        TableColumn { key: "asylum_seekers".into(), label: "Asylum-Seekers".into(), align: "right".into(), format: "number".into() },
                        TableColumn { key: "idps".into(), label: "IDPs".into(), align: "right".into(), format: "number".into() },
                        TableColumn { key: "oip".into(), label: "OIP".into(), align: "right".into(), format: "number".into() },
                        TableColumn { key: "stateless".into(), label: "Stateless".into(), align: "right".into(), format: "number".into() },
                    ],
                    rows: table_rows.clone(),
                    citation: citation.clone(),
                });

                Ok(ToolOutcome {
            id: None,
                    name: "get_population_stats".into(),
                    response_json: json!({
                        "scope": scope_title,
                        "years": table_rows
                    }),
                    visuals,
                    citations: vec![citation],
                })
            }
        }
    }

    async fn tool_movement_corridors(&self, args: &Value) -> AppResult<ToolOutcome> {
        let latest = self.unhcr.fetch_latest_year().await;
        let coo = clean_iso(args.get("coo_iso3"));
        let coa = clean_iso(args.get("coa_iso3"));
        let year = args.get("year").and_then(Value::as_i64).unwrap_or(latest);
        let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(15) as usize;

        let q = UnhcrQuery {
            coo: coo.clone(),
            coa: coa.clone(),
            coo_all: coo.is_none(),
            coa_all: coa.is_none(),
            year: Some(year),
            limit: 10000,
            ..Default::default()
        };

        let (records, url) = self.unhcr.fetch_population(&q).await?;

        let mut pair_totals: HashMap<(String, String), (String, String, i64)> = HashMap::new();
        for r in records {
            let from_iso = r.coo_iso.unwrap_or_default();
            let to_iso = r.coa_iso.unwrap_or_default();
            if from_iso.is_empty()
                || to_iso.is_empty()
                || from_iso == "UNK"
                || to_iso == "UNK"
                || from_iso == to_iso
            {
                continue;
            }
            let total = r.refugees + r.asylum_seekers + r.oip;
            if total <= 0 {
                continue;
            }
            let from_name = r
                .coo_name
                .unwrap_or_else(|| label_iso(&from_iso));
            let to_name = r
                .coa_name
                .unwrap_or_else(|| label_iso(&to_iso));
            let entry = pair_totals
                .entry((from_iso, to_iso))
                .or_insert((from_name, to_name, 0));
            entry.2 += total;
        }

        let mut ranked: Vec<(String, String, String, String, i64)> = pair_totals
            .into_iter()
            .map(|((fi, ti), (fnm, tnm, val))| (fi, fnm, ti, tnm, val))
            .collect();
        ranked.sort_by(|a, b| b.4.cmp(&a.4));
        ranked.truncate(limit.clamp(5, 120));

        let scope = match (&coo, &coa) {
            (Some(o), _) => format!("Outbound Refugee Corridors from {}", label_iso(o)),
            (_, Some(a)) => format!("Inbound Refugee Corridors into {}", label_iso(a)),
            _ => "Global Refugee Movement Map".to_string(),
        };

        let citation = SourceCitation {
            source: "UNHCR".into(),
            dataset: "Origin-to-Asylum Corridor Matrix".into(),
            period: year.to_string(),
            url,
        };

        let mut arcs: Vec<FlowArc> = Vec::new();
        let mut sankey_nodes_set: HashSet<String> = HashSet::new();
        let mut sankey_links: Vec<SankeyLink> = Vec::new();
        let mut table_rows: Vec<Map<String, Value>> = Vec::new();

        for (idx, (fi, fnm, ti, tnm, val)) in ranked.iter().enumerate() {
            if let (Some(fc), Some(tc)) = (coords_for_iso3(fi), coords_for_iso3(ti)) {
                arcs.push(FlowArc {
                    from_name: fnm.clone(),
                    from_iso3: fi.clone(),
                    from_coords: fc,
                    to_name: tnm.clone(),
                    to_iso3: ti.clone(),
                    to_coords: tc,
                    value: *val,
                    metric: "Refugees, Asylum-Seekers & OIP".into(),
                });
            }

            if idx < 16 {
                // Prefix nodes so origin and host with same name never form a cycle in Sankey
                let src_label = format!("Origin: {fnm}");
                let dst_label = format!("Host: {tnm}");
                sankey_nodes_set.insert(src_label.clone());
                sankey_nodes_set.insert(dst_label.clone());
                sankey_links.push(SankeyLink {
                    source: src_label,
                    target: dst_label,
                    value: *val as f64,
                });
            }

            if idx < 25 {
                let mut m = Map::new();
                m.insert("origin".into(), json!(fnm));
                m.insert("origin_iso3".into(), json!(fi));
                m.insert("host".into(), json!(tnm));
                m.insert("host_iso3".into(), json!(ti));
                m.insert("displaced".into(), json!(val));
                table_rows.push(m);
            }
        }

        let sankey_nodes: Vec<SankeyNode> = sankey_nodes_set
            .into_iter()
            .map(|name| SankeyNode { name })
            .collect();

        let mut visuals = Vec::new();
        if !arcs.is_empty() {
            visuals.push(VisualBlock::FlowMap {
                id: Uuid::new_v4().to_string(),
                title: format!("{scope} ({year})"),
                subtitle: Some("Click any country ring to illuminate its origin → asylum paths · Toggle Origin (Red) / Asylum (Blue)".into()),
                flows: arcs,
                citation: citation.clone(),
            });
        }
        if !sankey_links.is_empty() {
            visuals.push(VisualBlock::Sankey {
                id: Uuid::new_v4().to_string(),
                title: format!("{scope} — Flow Breakdown ({year})"),
                subtitle: Some("Origin → Host displacement volume".into()),
                nodes: sankey_nodes,
                links: sankey_links,
                unit: "people".into(),
                citation: citation.clone(),
            });
        }
        visuals.push(VisualBlock::Table {
            id: Uuid::new_v4().to_string(),
            title: format!("{scope} — Corridor Table ({year})"),
            subtitle: None,
            columns: vec![
                TableColumn { key: "origin".into(), label: "Origin Country".into(), align: "left".into(), format: "text".into() },
                TableColumn { key: "host".into(), label: "Host Country".into(), align: "left".into(), format: "text".into() },
                TableColumn { key: "displaced".into(), label: "Displaced Population".into(), align: "right".into(), format: "number".into() },
            ],
            rows: table_rows.clone(),
            citation: citation.clone(),
        });

        Ok(ToolOutcome {
            id: None,
            name: "get_movement_corridors".into(),
            response_json: json!({
                "year": year,
                "corridors": table_rows
            }),
            visuals,
            citations: vec![citation],
        })
    }

    async fn tool_demographics(&self, args: &Value) -> AppResult<ToolOutcome> {
        let latest = self.unhcr.fetch_latest_year().await;
        let coo = clean_iso(args.get("coo_iso3"));
        let coa = clean_iso(args.get("coa_iso3"));
        let year = args.get("year").and_then(Value::as_i64).unwrap_or(latest);

        let q = UnhcrQuery {
            coo: coo.clone(),
            coa: coa.clone(),
            year: Some(year),
            limit: 2000,
            ..Default::default()
        };
        let (records, url) = self.unhcr.fetch_demographics(&q).await?;

        let (mut f0, mut f5, mut f12, mut f18, mut f60, mut f_tot) = (0i64, 0, 0, 0, 0, 0);
        let (mut m0, mut m5, mut m12, mut m18, mut m60, mut m_tot) = (0i64, 0, 0, 0, 0, 0);

        for r in records {
            f0 += r.f_0_4;
            f5 += r.f_5_11;
            f12 += r.f_12_17;
            f18 += r.f_18_59;
            f60 += r.f_60;
            f_tot += r.f_total;
            m0 += r.m_0_4;
            m5 += r.m_5_11;
            m12 += r.m_12_17;
            m18 += r.m_18_59;
            m60 += r.m_60;
            m_tot += r.m_total;
        }

        let children = f0 + f5 + f12 + m0 + m5 + m12;
        let total = (f_tot + m_tot).max(children + f18 + m18 + f60 + m60);
        let pct_female = if total > 0 { (f_tot as f64 / total as f64) * 100.0 } else { 0.0 };
        let pct_children = if total > 0 { (children as f64 / total as f64) * 100.0 } else { 0.0 };

        let scope = match (&coo, &coa) {
            (Some(o), Some(a)) => format!("{} → {}", label_iso(o), label_iso(a)),
            (Some(o), None) => format!("Displaced from {}", label_iso(o)),
            (None, Some(a)) => format!("Hosted in {}", label_iso(a)),
            (None, None) => "Global Displaced Population".to_string(),
        };

        let citation = SourceCitation {
            source: "UNHCR".into(),
            dataset: "Demographics API v1".into(),
            period: year.to_string(),
            url,
        };

        let kpis = VisualBlock::KpiStrip {
            id: Uuid::new_v4().to_string(),
            title: format!("Demographic Profile: {scope} ({year})"),
            items: vec![
                KpiItem {
                    label: "Demographic Sample".into(),
                    value: format_compact(total),
                    delta: None,
                    sublabel: Some("Age/sex disaggregated".into()),
                    tone: Some("sky".into()),
                },
                KpiItem {
                    label: "Children (Under 18)".into(),
                    value: format!("{pct_children:.1}%"),
                    delta: None,
                    sublabel: Some(format_compact(children)),
                    tone: Some("amber".into()),
                },
                KpiItem {
                    label: "Female Share".into(),
                    value: format!("{pct_female:.1}%"),
                    delta: None,
                    sublabel: Some(format_compact(f_tot)),
                    tone: Some("rose".into()),
                },
                KpiItem {
                    label: "Male Share".into(),
                    value: format!("{:.1}%", (100.0 - pct_female).max(0.0)),
                    delta: None,
                    sublabel: Some(format_compact(m_tot)),
                    tone: Some("emerald".into()),
                },
            ],
            citation: citation.clone(),
        };

        let chart = VisualBlock::Chart {
            id: Uuid::new_v4().to_string(),
            title: format!("Age & Gender Distribution — {scope} ({year})"),
            subtitle: Some("UNHCR standardized demographic cohorts".into()),
            chart_type: "bar".into(),
            categories: vec![
                "0–4".into(),
                "5–11".into(),
                "12–17".into(),
                "18–59".into(),
                "60+".into(),
            ],
            series: vec![
                ChartSeries {
                    name: "Female".into(),
                    data: vec![f0 as f64, f5 as f64, f12 as f64, f18 as f64, f60 as f64],
                    stack: None,
                    color: Some("#f43f5e".into()),
                },
                ChartSeries {
                    name: "Male".into(),
                    data: vec![m0 as f64, m5 as f64, m12 as f64, m18 as f64, m60 as f64],
                    stack: None,
                    color: Some("#0ea5e9".into()),
                },
            ],
            unit: "people".into(),
            citation: citation.clone(),
        };

        Ok(ToolOutcome {
            id: None,
            name: "get_demographics".into(),
            response_json: json!({
                "year": year,
                "scope": scope,
                "total_disaggregated": total,
                "female_total": f_tot,
                "male_total": m_tot,
                "children_under_18": children,
                "pct_children": pct_children,
                "pct_female": pct_female
            }),
            visuals: vec![kpis, chart],
            citations: vec![citation],
        })
    }

    async fn tool_asylum_and_solutions(&self, args: &Value) -> AppResult<ToolOutcome> {
        let latest = self.unhcr.fetch_latest_year().await;
        let dataset = args
            .get("dataset")
            .and_then(Value::as_str)
            .unwrap_or("asylum_applications");
        let coo = clean_iso(args.get("coo_iso3"));
        let coa = clean_iso(args.get("coa_iso3"));
        let year_to = args.get("year_to").and_then(Value::as_i64).unwrap_or(latest);
        let year_from = args
            .get("year_from")
            .and_then(Value::as_i64)
            .unwrap_or((year_to - 6).max(2000));

        let q = UnhcrQuery {
            coo: coo.clone(),
            coa: coa.clone(),
            year_from: Some(year_from),
            year_to: Some(year_to),
            limit: 3000,
            ..Default::default()
        };

        let scope = match (&coo, &coa) {
            (Some(o), Some(a)) => format!("{} → {}", label_iso(o), label_iso(a)),
            (Some(o), None) => format!("Origin: {}", label_iso(o)),
            (None, Some(a)) => format!("Host: {}", label_iso(a)),
            (None, None) => "Global".to_string(),
        };

        match dataset {
            "asylum_decisions" => {
                let (records, url) = self.unhcr.fetch_asylum_decisions(&q).await?;
                let mut by_year: BTreeMap<i64, (i64, i64, i64, i64)> = BTreeMap::new();
                for r in records {
                    let e = by_year.entry(r.year).or_insert((0, 0, 0, 0));
                    e.0 += r.dec_recognized;
                    e.1 += r.dec_other;
                    e.2 += r.dec_rejected;
                    e.3 += r.dec_closed;
                }
                let citation = SourceCitation {
                    source: "UNHCR".into(),
                    dataset: "Asylum Decisions API v1".into(),
                    period: format!("{year_from}–{year_to}"),
                    url,
                };
                let chart = VisualBlock::Chart {
                    id: Uuid::new_v4().to_string(),
                    title: format!("Asylum Decisions — {scope} ({year_from}–{year_to})"),
                    subtitle: Some("Substantive recognition vs. rejection & administrative closures".into()),
                    chart_type: "stacked_bar".into(),
                    categories: by_year.keys().map(|y| y.to_string()).collect(),
                    series: vec![
                        ChartSeries {
                            name: "Recognized".into(),
                            data: by_year.values().map(|v| v.0 as f64).collect(),
                            stack: Some("dec".into()),
                            color: Some("#10b981".into()),
                        },
                        ChartSeries {
                            name: "Complementary Protection".into(),
                            data: by_year.values().map(|v| v.1 as f64).collect(),
                            stack: Some("dec".into()),
                            color: Some("#0ea5e9".into()),
                        },
                        ChartSeries {
                            name: "Rejected".into(),
                            data: by_year.values().map(|v| v.2 as f64).collect(),
                            stack: Some("dec".into()),
                            color: Some("#f43f5e".into()),
                        },
                        ChartSeries {
                            name: "Otherwise Closed".into(),
                            data: by_year.values().map(|v| v.3 as f64).collect(),
                            stack: Some("dec".into()),
                            color: Some("#64748b".into()),
                        },
                    ],
                    unit: "claims".into(),
                    citation: citation.clone(),
                };
                Ok(ToolOutcome {
            id: None,
                    name: "get_asylum_and_solutions".into(),
                    response_json: json!({ "dataset": dataset, "by_year": by_year }),
                    visuals: vec![chart],
                    citations: vec![citation],
                })
            }
            "solutions" => {
                let (records, url) = self.unhcr.fetch_solutions(&q).await?;
                let mut by_year: BTreeMap<i64, (i64, i64, i64)> = BTreeMap::new();
                for r in records {
                    let e = by_year.entry(r.year).or_insert((0, 0, 0));
                    e.0 += r.returned_refugees;
                    e.1 += r.resettlement;
                    e.2 += r.naturalisation;
                }
                let citation = SourceCitation {
                    source: "UNHCR".into(),
                    dataset: "Durable Solutions API v1".into(),
                    period: format!("{year_from}–{year_to}"),
                    url,
                };
                let chart = VisualBlock::Chart {
                    id: Uuid::new_v4().to_string(),
                    title: format!("Durable Solutions — {scope} ({year_from}–{year_to})"),
                    subtitle: Some("Voluntary returns, third-country resettlement, and naturalization".into()),
                    chart_type: "bar".into(),
                    categories: by_year.keys().map(|y| y.to_string()).collect(),
                    series: vec![
                        ChartSeries {
                            name: "Voluntary Returns".into(),
                            data: by_year.values().map(|v| v.0 as f64).collect(),
                            stack: None,
                            color: Some("#10b981".into()),
                        },
                        ChartSeries {
                            name: "Resettlement".into(),
                            data: by_year.values().map(|v| v.1 as f64).collect(),
                            stack: None,
                            color: Some("#0ea5e9".into()),
                        },
                        ChartSeries {
                            name: "Naturalization".into(),
                            data: by_year.values().map(|v| v.2 as f64).collect(),
                            stack: None,
                            color: Some("#8b5cf6".into()),
                        },
                    ],
                    unit: "people".into(),
                    citation: citation.clone(),
                };
                Ok(ToolOutcome {
            id: None,
                    name: "get_asylum_and_solutions".into(),
                    response_json: json!({ "dataset": dataset, "by_year": by_year }),
                    visuals: vec![chart],
                    citations: vec![citation],
                })
            }
            _ => {
                let (records, url) = self.unhcr.fetch_asylum_applications(&q).await?;
                let mut by_year: BTreeMap<i64, i64> = BTreeMap::new();
                for r in records {
                    *by_year.entry(r.year).or_insert(0) += r.applied;
                }
                let citation = SourceCitation {
                    source: "UNHCR".into(),
                    dataset: "Asylum Applications API v1".into(),
                    period: format!("{year_from}–{year_to}"),
                    url,
                };
                let chart = VisualBlock::Chart {
                    id: Uuid::new_v4().to_string(),
                    title: format!("New Asylum Applications — {scope} ({year_from}–{year_to})"),
                    subtitle: Some("Annual new claims lodged".into()),
                    chart_type: "line".into(),
                    categories: by_year.keys().map(|y| y.to_string()).collect(),
                    series: vec![ChartSeries {
                        name: "Applications".into(),
                        data: by_year.values().map(|&v| v as f64).collect(),
                        stack: None,
                        color: Some("#f59e0b".into()),
                    }],
                    unit: "claims".into(),
                    citation: citation.clone(),
                };
                Ok(ToolOutcome {
            id: None,
                    name: "get_asylum_and_solutions".into(),
                    response_json: json!({ "dataset": dataset, "by_year": by_year }),
                    visuals: vec![chart],
                    citations: vec![citation],
                })
            }
        }
    }

    async fn tool_funding_and_players(&self, args: &Value) -> AppResult<ToolOutcome> {
        let year = args.get("year").and_then(Value::as_i64).unwrap_or(2025);
        let iso = clean_iso(args.get("country_iso3"));

        if let Some(country_iso) = iso {
            let summary = self.fts.fetch_country_funding(&country_iso, year).await?;
            let cname = label_iso(&country_iso);
            let citation = SourceCitation {
                source: "UN OCHA FTS".into(),
                dataset: "Financial Tracking Service Public API v1".into(),
                period: year.to_string(),
                url: summary.source_url.clone(),
            };

            let mut visuals = Vec::new();
            let top_plan = summary.related_plans.first();
            visuals.push(VisualBlock::KpiStrip {
                id: Uuid::new_v4().to_string(),
                title: format!("Humanitarian Funding & Players — {cname} ({year})"),
                items: vec![
                    KpiItem {
                        label: "Total Incoming Funding".into(),
                        value: format_usd(summary.total_incoming_usd),
                        delta: None,
                        sublabel: Some(format!("{} reported flows", summary.flow_count)),
                        tone: Some("emerald".into()),
                    },
                    KpiItem {
                        label: "Unpaid Pledges".into(),
                        value: format_usd(summary.total_pledges_usd),
                        delta: None,
                        sublabel: Some("Committed / pending".into()),
                        tone: Some("amber".into()),
                    },
                    KpiItem {
                        label: "Appeal Requirement".into(),
                        value: top_plan
                            .map(|p| format_usd(p.requirements_usd))
                            .unwrap_or_else(|| "N/A".into()),
                        delta: None,
                        sublabel: top_plan.map(|p| p.name.clone()),
                        tone: Some("sky".into()),
                    },
                    KpiItem {
                        label: "Appeal Coverage".into(),
                        value: top_plan
                            .map(|p| format!("{:.1}%", p.coverage_pct))
                            .unwrap_or_else(|| "N/A".into()),
                        delta: None,
                        sublabel: top_plan.map(|p| format!("Funded: {}", format_usd(p.funding_usd))),
                        tone: Some("rose".into()),
                    },
                ],
                citation: citation.clone(),
            });

            // Donor -> Implementing Agency Sankey
            if !summary.donor_to_recipient_flows.is_empty() {
                let mut nodes_set: HashSet<String> = HashSet::new();
                let mut links: Vec<SankeyLink> = Vec::new();
                for pair in summary.donor_to_recipient_flows.iter().take(15) {
                    let s = format!("Donor: {}", shorten_org(&pair.donor));
                    let t = format!("Agency: {}", shorten_org(&pair.recipient));
                    nodes_set.insert(s.clone());
                    nodes_set.insert(t.clone());
                    links.push(SankeyLink {
                        source: s,
                        target: t,
                        value: pair.amount_usd,
                    });
                }
                visuals.push(VisualBlock::Sankey {
                    id: Uuid::new_v4().to_string(),
                    title: format!("Donor → Implementing Player Flows in {cname} ({year})"),
                    subtitle: Some("USD funding flows tracked by UN OCHA FTS".into()),
                    nodes: nodes_set.into_iter().map(|name| SankeyNode { name }).collect(),
                    links,
                    unit: "usd".into(),
                    citation: citation.clone(),
                });
            }

            // Player Cards (Active Implementing Agencies + Top Donors)
            let mut entities: Vec<EntityCard> = Vec::new();
            for rec in summary.top_recipients.iter().take(6) {
                entities.push(EntityCard {
                    name: rec.name.clone(),
                    role: "Implementing Agency / Partner".into(),
                    primary_metric: format_usd(rec.amount_usd),
                    secondary_metric: Some(format!("{} funding flows", rec.flow_count)),
                    tags: vec![cname.clone(), year.to_string()],
                    url: Some("https://fts.unocha.org/".into()),
                });
            }
            for don in summary.top_donors.iter().take(6) {
                entities.push(EntityCard {
                    name: don.name.clone(),
                    role: "Major Donor".into(),
                    primary_metric: format_usd(don.amount_usd),
                    secondary_metric: Some(format!("{} contributions", don.flow_count)),
                    tags: vec!["Donor".into(), year.to_string()],
                    url: Some("https://fts.unocha.org/".into()),
                });
            }

            if !entities.is_empty() {
                visuals.push(VisualBlock::EntityList {
                    id: Uuid::new_v4().to_string(),
                    title: format!("Key Humanitarian Players & Donors — {cname} ({year})"),
                    subtitle: Some("Top funded UN agencies, NGOs, and government donors".into()),
                    entities,
                    citation: citation.clone(),
                });
            }

            return Ok(ToolOutcome {
            id: None,
                name: "get_funding_and_players".into(),
                response_json: serde_json::to_value(&summary)?,
                visuals,
                citations: vec![citation],
            });
        }

        // Global Humanitarian Response Plans overview
        let mut plans = self.fts.fetch_plans_for_year(year).await?;
        plans.truncate(12);
        let citation = SourceCitation {
            source: "UN OCHA FTS".into(),
            dataset: "Humanitarian Response Plans API v1".into(),
            period: year.to_string(),
            url: format!("https://api.hpc.tools/v1/public/plan/year/{year}"),
        };

        let chart = VisualBlock::Chart {
            id: Uuid::new_v4().to_string(),
            title: format!("Top Humanitarian Response Plans: Funded vs. Gap ({year})"),
            subtitle: Some("USD funding received vs. unmet appeal requirements".into()),
            chart_type: "horizontal_bar".into(),
            categories: plans.iter().map(|p| shorten_org(&p.name)).collect(),
            series: vec![
                ChartSeries {
                    name: "Funded (USD)".into(),
                    data: plans.iter().map(|p| p.funding_usd).collect(),
                    stack: Some("plan".into()),
                    color: Some("#10b981".into()),
                },
                ChartSeries {
                    name: "Funding Gap (USD)".into(),
                    data: plans
                        .iter()
                        .map(|p| (p.requirements_usd - p.funding_usd).max(0.0))
                        .collect(),
                    stack: Some("plan".into()),
                    color: Some("#f43f5e".into()),
                },
            ],
            unit: "usd".into(),
            citation: citation.clone(),
        };

        let rows: Vec<Map<String, Value>> = plans
            .iter()
            .map(|p| {
                let mut m = Map::new();
                m.insert("plan".into(), json!(p.name));
                m.insert("requirements".into(), json!(p.requirements_usd));
                m.insert("funded".into(), json!(p.funding_usd));
                m.insert("coverage".into(), json!((p.coverage_pct * 10.0).round() / 10.0));
                m
            })
            .collect();

        let table = VisualBlock::Table {
            id: Uuid::new_v4().to_string(),
            title: format!("Global Humanitarian Appeals & Funding Coverage ({year})"),
            subtitle: None,
            columns: vec![
                TableColumn { key: "plan".into(), label: "Response Plan".into(), align: "left".into(), format: "text".into() },
                TableColumn { key: "requirements".into(), label: "Required (USD)".into(), align: "right".into(), format: "currency".into() },
                TableColumn { key: "funded".into(), label: "Funded (USD)".into(), align: "right".into(), format: "currency".into() },
                TableColumn { key: "coverage".into(), label: "Coverage %".into(), align: "right".into(), format: "percent".into() },
            ],
            rows,
            citation: citation.clone(),
        };

        Ok(ToolOutcome {
            id: None,
            name: "get_funding_and_players".into(),
            response_json: json!({ "year": year, "plans": plans }),
            visuals: vec![chart, table],
            citations: vec![citation],
        })
    }

    async fn tool_context_updates(&self, args: &Value) -> AppResult<ToolOutcome> {
        let query = args.get("query").and_then(Value::as_str).unwrap_or("refugees");
        let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(6) as usize;

        let (items, source_name, url) = self.context.fetch_updates(query, limit).await?;
        let citation = SourceCitation {
            source: source_name,
            dataset: "Live Situation Reports & News".into(),
            period: "Latest".into(),
            url,
        };

        let feed = VisualBlock::ContextFeed {
            id: Uuid::new_v4().to_string(),
            title: format!("Live Field Briefs & Context: {query}"),
            items: items.clone(),
            citation: citation.clone(),
        };

        Ok(ToolOutcome {
            id: None,
            name: "get_context_updates".into(),
            response_json: json!({ "query": query, "updates": items }),
            visuals: vec![feed],
            citations: vec![citation],
        })
    }

    /// Combines UNHCR refugee hosting totals with World Bank population & GDP per capita.
    async fn tool_host_burden_metrics(&self, args: &Value) -> AppResult<ToolOutcome> {
        let latest = self.unhcr.fetch_latest_year().await;
        let year = args.get("year").and_then(Value::as_i64).unwrap_or(latest);
        let requested_isos: Vec<String> = args
            .get("countries_iso3")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(|s| s.trim().to_uppercase())
                    .filter(|s| s.len() == 3)
                    .collect()
            })
            .unwrap_or_default();

        let q = UnhcrQuery {
            coa_all: true,
            year: Some(year),
            limit: 5000,
            ..Default::default()
        };
        let (records, unhcr_url) = self.unhcr.fetch_population(&q).await?;

        let mut host_totals: HashMap<String, (String, i64)> = HashMap::new();
        for r in records {
            let iso = r.coa_iso.unwrap_or_default();
            if iso.len() != 3 || iso == "UNK" {
                continue;
            }
            let total = r.refugees + r.asylum_seekers + r.oip;
            if total <= 0 {
                continue;
            }
            let name = r.coa_name.unwrap_or_else(|| label_iso(&iso));
            let entry = host_totals.entry(iso).or_insert((name, 0));
            entry.1 += total;
        }

        // Select either requested countries or top 20 hosts by volume so per-capita leaders shine
        let mut candidates: Vec<(String, String, i64)> = if !requested_isos.is_empty() {
            requested_isos
                .iter()
                .filter_map(|iso| {
                    host_totals
                        .get(iso)
                        .map(|(nm, tot)| (iso.clone(), nm.clone(), *tot))
                })
                .collect()
        } else {
            let mut all: Vec<(String, String, i64)> = host_totals
                .into_iter()
                .map(|(iso, (nm, tot))| (iso, nm, tot))
                .collect();
            all.sort_by(|a, b| b.2.cmp(&a.2));
            all.truncate(22);
            all
        };

        let iso_list: Vec<String> = candidates.iter().map(|c| c.0.clone()).collect();
        let (macro_map, wb_url) = self.worldbank.fetch_macro_for_countries(&iso_list).await?;

        let mut enriched: Vec<(String, String, i64, f64, f64, f64)> = Vec::new();
        for (iso, name, displaced) in candidates.drain(..) {
            let Some(m) = macro_map.get(&iso) else {
                continue;
            };
            let Some(pop) = m.population.filter(|&p| p > 0.0) else {
                continue;
            };
            let per_1000 = (displaced as f64 / pop) * 1000.0;
            let gdp_pc = m.gdp_per_capita_usd.unwrap_or(0.0);
            enriched.push((iso, name, displaced, pop, per_1000, gdp_pc));
        }

        enriched.sort_by(|a, b| b.4.total_cmp(&a.4));
        enriched.truncate(12);

        let citation = SourceCitation {
            source: "UNHCR + World Bank".into(),
            dataset: "Host Burden (Population SP.POP.TOTL & GDP NY.GDP.PCAP.CD)".into(),
            period: year.to_string(),
            url: if wb_url.is_empty() { unhcr_url } else { wb_url },
        };

        let chart = VisualBlock::Chart {
            id: Uuid::new_v4().to_string(),
            title: format!("Refugee Host Burden: Displaced per 1,000 Residents ({year})"),
            subtitle: Some(
                "Cross-border displaced hosted per 1,000 host-country inhabitants (UNHCR × World Bank)"
                    .into(),
            ),
            chart_type: "horizontal_bar".into(),
            categories: enriched.iter().map(|r| r.1.clone()).collect(),
            series: vec![ChartSeries {
                name: "Displaced per 1,000 residents".into(),
                data: enriched
                    .iter()
                    .map(|r| (r.4 * 10.0).round() / 10.0)
                    .collect(),
                stack: None,
                color: Some("#f59e0b".into()),
            }],
            unit: "people".into(),
            citation: citation.clone(),
        };

        let rows: Vec<Map<String, Value>> = enriched
            .iter()
            .map(|(iso, name, disp, pop, per_1000, gdp)| {
                let mut m = Map::new();
                m.insert("country".into(), json!(name));
                m.insert("iso3".into(), json!(iso));
                m.insert("displaced_hosted".into(), json!(disp));
                m.insert("host_population".into(), json!(pop.round() as i64));
                m.insert("per_1000_residents".into(), json!((per_1000 * 10.0).round() / 10.0));
                m.insert("gdp_per_capita".into(), json!(gdp.round()));
                m
            })
            .collect();

        let table = VisualBlock::Table {
            id: Uuid::new_v4().to_string(),
            title: format!("Host Country Capacity & Per-Capita Burden ({year})"),
            subtitle: Some("Sorted by displaced people hosted per 1,000 host inhabitants".into()),
            columns: vec![
                TableColumn { key: "country".into(), label: "Host Country".into(), align: "left".into(), format: "text".into() },
                TableColumn { key: "displaced_hosted".into(), label: "Displaced Hosted".into(), align: "right".into(), format: "number".into() },
                TableColumn { key: "host_population".into(), label: "Host Population".into(), align: "right".into(), format: "number".into() },
                TableColumn { key: "per_1000_residents".into(), label: "Per 1,000 Residents".into(), align: "right".into(), format: "number".into() },
                TableColumn { key: "gdp_per_capita".into(), label: "GDP / Capita".into(), align: "right".into(), format: "currency".into() },
            ],
            rows: rows.clone(),
            citation: citation.clone(),
        };

        Ok(ToolOutcome {
            id: None,
            name: "get_host_burden_metrics".into(),
            response_json: json!({ "year": year, "host_burden": rows }),
            visuals: vec![chart, table],
            citations: vec![citation],
        })
    }

    /// Queries UNHCR /unrwa/ (Palestine refugees) or /idmc/ (conflict internal displacement).
    async fn tool_unrwa_and_idmc(&self, args: &Value) -> AppResult<ToolOutcome> {
        let latest = self.unhcr.fetch_latest_year().await;
        let dataset = args.get("dataset").and_then(Value::as_str).unwrap_or("unrwa");
        let mode = args.get("mode").and_then(Value::as_str).unwrap_or("trend");
        let iso = clean_iso(args.get("country_iso3"));
        let year_to = args.get("year_to").and_then(Value::as_i64).unwrap_or(latest);
        let year_from = args
            .get("year_from")
            .and_then(Value::as_i64)
            .unwrap_or((year_to - 9).max(1951));

        let is_unrwa = dataset.eq_ignore_ascii_case("unrwa");
        let source_label = if is_unrwa { "UNRWA (via UNHCR API)" } else { "IDMC (via UNHCR API)" };
        let metric_title = if is_unrwa {
            "Palestine Refugees under UNRWA Mandate"
        } else {
            "Conflict-Induced Internally Displaced Persons (IDMC)"
        };

        if mode == "by_country" {
            let q = UnhcrQuery {
                coa_all: true,
                year: Some(year_to),
                limit: 2000,
                ..Default::default()
            };
            let (records, url) = if is_unrwa {
                self.unhcr.fetch_unrwa(&q).await?
            } else {
                self.unhcr.fetch_idmc(&q).await?
            };

            let mut by_country: HashMap<String, (String, i64)> = HashMap::new();
            for r in records {
                let code = r.coa_iso.or(r.coo_iso).unwrap_or_default();
                if code.len() != 3 || code == "UNK" {
                    continue;
                }
                if r.total <= 0 {
                    continue;
                }
                let name = r
                    .coa_name
                    .or(r.coo_name)
                    .unwrap_or_else(|| label_iso(&code));
                by_country.entry(code).or_insert((name, 0)).1 += r.total;
            }
            let mut ranked: Vec<(String, String, i64)> = by_country
                .into_iter()
                .map(|(iso, (name, tot))| (iso, name, tot))
                .collect();
            ranked.sort_by(|a, b| b.2.cmp(&a.2));
            ranked.truncate(12);

            let citation = SourceCitation {
                source: source_label.into(),
                dataset: metric_title.into(),
                period: year_to.to_string(),
                url,
            };

            let chart = VisualBlock::Chart {
                id: Uuid::new_v4().to_string(),
                title: format!("{metric_title} by Country ({year_to})"),
                subtitle: None,
                chart_type: "horizontal_bar".into(),
                categories: ranked.iter().map(|r| r.1.clone()).collect(),
                series: vec![ChartSeries {
                    name: if is_unrwa { "UNRWA Refugees".into() } else { "Conflict IDPs".into() },
                    data: ranked.iter().map(|r| r.2 as f64).collect(),
                    stack: None,
                    color: Some(if is_unrwa { "#0ea5e9".into() } else { "#f43f5e".into() }),
                }],
                unit: "people".into(),
                citation: citation.clone(),
            };

            let rows: Vec<Map<String, Value>> = ranked
                .iter()
                .map(|(iso, nm, tot)| {
                    let mut m = Map::new();
                    m.insert("country".into(), json!(nm));
                    m.insert("iso3".into(), json!(iso));
                    m.insert("total".into(), json!(tot));
                    m
                })
                .collect();

            let table = VisualBlock::Table {
                id: Uuid::new_v4().to_string(),
                title: format!("{metric_title} — Country Table ({year_to})"),
                subtitle: None,
                columns: vec![
                    TableColumn { key: "country".into(), label: "Country / Territory".into(), align: "left".into(), format: "text".into() },
                    TableColumn { key: "iso3".into(), label: "ISO3".into(), align: "left".into(), format: "text".into() },
                    TableColumn { key: "total".into(), label: "Total Displaced".into(), align: "right".into(), format: "number".into() },
                ],
                rows: rows.clone(),
                citation: citation.clone(),
            };

            return Ok(ToolOutcome {
                id: None,
                name: "get_unrwa_and_idmc".into(),
                response_json: json!({ "dataset": dataset, "year": year_to, "countries": rows }),
                visuals: vec![chart, table],
                citations: vec![citation],
            });
        }

        // Trend mode
        let q = UnhcrQuery {
            coa: iso.clone(),
            year_from: Some(year_from),
            year_to: Some(year_to),
            limit: 1000,
            ..Default::default()
        };
        let (records, url) = if is_unrwa {
            self.unhcr.fetch_unrwa(&q).await?
        } else {
            self.unhcr.fetch_idmc(&q).await?
        };

        let mut by_year: BTreeMap<i64, i64> = BTreeMap::new();
        for r in records {
            *by_year.entry(r.year).or_insert(0) += r.total;
        }

        let scope = iso
            .as_deref()
            .map(label_iso)
            .unwrap_or_else(|| "Global".to_string());
        let citation = SourceCitation {
            source: source_label.into(),
            dataset: metric_title.into(),
            period: format!("{year_from}–{year_to}"),
            url,
        };

        let chart = VisualBlock::Chart {
            id: Uuid::new_v4().to_string(),
            title: format!("{metric_title} — {scope} ({year_from}–{year_to})"),
            subtitle: None,
            chart_type: "area".into(),
            categories: by_year.keys().map(|y| y.to_string()).collect(),
            series: vec![ChartSeries {
                name: if is_unrwa { "UNRWA Refugees".into() } else { "Conflict IDPs (IDMC)".into() },
                data: by_year.values().map(|&v| v as f64).collect(),
                stack: None,
                color: Some(if is_unrwa { "#0ea5e9".into() } else { "#f43f5e".into() }),
            }],
            unit: "people".into(),
            citation: citation.clone(),
        };

        Ok(ToolOutcome {
            id: None,
            name: "get_unrwa_and_idmc".into(),
            response_json: json!({ "dataset": dataset, "scope": scope, "by_year": by_year }),
            visuals: vec![chart],
            citations: vec![citation],
        })
    }

    /// Queries Eurostat monthly first-time asylum applicants (`migr_asyappctzm`).
    async fn tool_eu_asylum_monthly(&self, args: &Value) -> AppResult<ToolOutcome> {
        let iso = clean_iso(args.get("country_iso3"));
        let since = args
            .get("since_month")
            .and_then(Value::as_str)
            .unwrap_or("2024-01");

        let (geo_label, points, url) = self
            .eurostat
            .fetch_monthly_asylum(iso.as_deref(), since)
            .await?;

        let period_str = match (points.first(), points.last()) {
            (Some(f), Some(l)) => format!("{} – {}", f.month, l.month),
            _ => since.to_string(),
        };

        let citation = SourceCitation {
            source: "Eurostat".into(),
            dataset: "Monthly First-Time Asylum Applicants (migr_asyappctzm)".into(),
            period: period_str.clone(),
            url,
        };

        let total_window: i64 = points.iter().map(|p| p.applicants).sum();
        let latest_pt = points.last();
        let prev_pt = if points.len() >= 2 {
            points.get(points.len() - 2)
        } else {
            None
        };
        let peak_pt = points.iter().max_by_key(|p| p.applicants);

        let mut visuals = Vec::new();
        if let Some(lp) = latest_pt {
            visuals.push(VisualBlock::KpiStrip {
                id: Uuid::new_v4().to_string(),
                title: format!("Monthly EU Asylum Pulse — {geo_label}"),
                items: vec![
                    KpiItem {
                        label: format!("Latest Month ({})", lp.month),
                        value: format_compact(lp.applicants),
                        delta: prev_pt.map(|pp| format_pct_delta(lp.applicants, pp.applicants)),
                        sublabel: Some("First-time applicants".into()),
                        tone: Some("sky".into()),
                    },
                    KpiItem {
                        label: "Period Total".into(),
                        value: format_compact(total_window),
                        delta: None,
                        sublabel: Some(format!("Across {} months", points.len())),
                        tone: Some("amber".into()),
                    },
                    KpiItem {
                        label: "Monthly Average".into(),
                        value: format_compact(if points.is_empty() { 0 } else { total_window / points.len() as i64 }),
                        delta: None,
                        sublabel: Some("Claims per month".into()),
                        tone: Some("emerald".into()),
                    },
                    KpiItem {
                        label: "Peak Month".into(),
                        value: peak_pt.map(|p| format_compact(p.applicants)).unwrap_or_else(|| "—".into()),
                        delta: None,
                        sublabel: peak_pt.map(|p| p.month.clone()),
                        tone: Some("rose".into()),
                    },
                ],
                citation: citation.clone(),
            });
        }

        visuals.push(VisualBlock::Chart {
            id: Uuid::new_v4().to_string(),
            title: format!("Monthly First-Time Asylum Applications — {geo_label}"),
            subtitle: Some(format!("High-frequency Eurostat monthly tracking ({period_str})")),
            chart_type: "area".into(),
            categories: points.iter().map(|p| p.month.clone()).collect(),
            series: vec![ChartSeries {
                name: "First-Time Applicants".into(),
                data: points.iter().map(|p| p.applicants as f64).collect(),
                stack: None,
                color: Some("#0ea5e9".into()),
            }],
            unit: "claims".into(),
            citation: citation.clone(),
        });

        Ok(ToolOutcome {
            id: None,
            name: "get_eu_asylum_monthly".into(),
            response_json: json!({
                "geo": geo_label,
                "period": period_str,
                "total": total_window,
                "monthly": points
            }),
            visuals,
            citations: vec![citation],
        })
    }

    /// Searches real-time global media via GDELT 2.0 DOC API (with automatic UN News fallback).
    async fn tool_search_global_media(&self, args: &Value) -> AppResult<ToolOutcome> {
        let query = args.get("query").and_then(Value::as_str).unwrap_or("refugees");
        let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(8) as usize;

        let (mut items, mut url) = self.gdelt.search_articles(query, limit).await?;
        let mut source = "GDELT 2.0 Global Media".to_string();

        // If GDELT rate-limits or returns empty, seamlessly fall back to UN News / ReliefWeb
        if items.is_empty() {
            let (fallback, fb_src, fb_url) = self.context.fetch_updates(query, limit).await?;
            items = fallback;
            source = fb_src;
            url = fb_url;
        }

        let citation = SourceCitation {
            source,
            dataset: "Real-Time Global Media & Policy Monitor".into(),
            period: "Latest".into(),
            url,
        };

        let feed = VisualBlock::ContextFeed {
            id: Uuid::new_v4().to_string(),
            title: format!("Global Media & Border Policy Coverage: {query}"),
            items: items.clone(),
            citation: citation.clone(),
        };

        Ok(ToolOutcome {
            id: None,
            name: "search_global_media".into(),
            response_json: json!({ "query": query, "articles": items }),
            visuals: vec![feed],
            citations: vec![citation],
        })
    }

    /// Queries OCHA HDX HAPI v2 3W Operational Presence (or falls back gracefully to OCHA FTS players).
    async fn tool_field_presence_3w(&self, args: &Value) -> AppResult<ToolOutcome> {
        let iso = clean_iso(args.get("country_iso3"))
            .ok_or_else(|| AppError::BadRequest("country_iso3 is required".into()))?;
        let cname = label_iso(&iso);

        if !self.hapi.is_configured() {
            // Gracefully fall back to OCHA FTS implementing partners so the user still gets real players
            return self
                .tool_funding_and_players(&json!({ "country_iso3": iso, "year": 2025 }))
                .await;
        }

        let (orgs, url) = self.hapi.fetch_operational_presence(&iso).await?;
        let citation = SourceCitation {
            source: "UN OCHA HDX HAPI v2".into(),
            dataset: "3W Operational Presence (Who does What, Where)".into(),
            period: "Latest".into(),
            url,
        };

        let entities: Vec<EntityCard> = orgs
            .iter()
            .take(12)
            .map(|o| EntityCard {
                name: o.org_name.clone(),
                role: o.org_type.clone(),
                primary_metric: format!("{} admin areas", o.admin_areas),
                secondary_metric: Some(format!("{} sectors", o.sectors.len())),
                tags: o.sectors.iter().take(4).cloned().collect(),
                url: Some("https://data.humdata.org/".into()),
            })
            .collect();

        let visual = VisualBlock::EntityList {
            id: Uuid::new_v4().to_string(),
            title: format!("3W Field Presence (Active NGOs & UN Agencies) — {cname}"),
            subtitle: Some("Organizations mapped by operational sectors and administrative areas".into()),
            entities,
            citation: citation.clone(),
        };

        Ok(ToolOutcome {
            id: None,
            name: "get_field_presence_3w".into(),
            response_json: json!({ "country": cname, "organizations": orgs }),
            visuals: vec![visual],
            citations: vec![citation],
        })
    }
}

fn clean_iso(val: Option<&Value>) -> Option<String> {
    val.and_then(Value::as_str)
        .map(|s| s.trim().to_uppercase())
        .filter(|s| s.len() == 3)
}

fn label_iso(iso3: &str) -> String {
    name_for_iso3(iso3)
        .map(ToString::to_string)
        .unwrap_or_else(|| iso3.to_string())
}

fn format_compact(n: i64) -> String {
    let abs = n.abs() as f64;
    if abs >= 1_000_000_000.0 {
        format!("{:.2}B", n as f64 / 1_000_000_000.0)
    } else if abs >= 1_000_000.0 {
        format!("{:.2}M", n as f64 / 1_000_000.0)
    } else if abs >= 1_000.0 {
        format!("{:.1}K", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

fn format_usd(n: f64) -> String {
    if n >= 1_000_000_000.0 {
        format!("${:.2}B", n / 1_000_000_000.0)
    } else if n >= 1_000_000.0 {
        format!("${:.1}M", n / 1_000_000.0)
    } else if n >= 1_000.0 {
        format!("${:.0}K", n / 1_000.0)
    } else {
        format!("${n:.0}")
    }
}

fn format_pct_delta(curr: i64, prev: i64) -> String {
    if prev <= 0 {
        return "—".into();
    }
    let pct = ((curr - prev) as f64 / prev as f64) * 100.0;
    if pct >= 0.0 {
        format!("+{pct:.1}% YoY")
    } else {
        format!("{pct:.1}% YoY")
    }
}

fn shorten_org(name: &str) -> String {
    if name.chars().count() <= 36 {
        name.to_string()
    } else {
        let s: String = name.chars().take(34).collect();
        format!("{s}…")
    }
}

fn human_tool_label(fc: &FunctionCall) -> String {
    match fc.name.as_str() {
        "resolve_locations" => format!(
            "Resolving location '{}'",
            fc.args.get("query").and_then(Value::as_str).unwrap_or("")
        ),
        "get_population_stats" => "Querying UNHCR population statistics".into(),
        "get_movement_corridors" => "Mapping UNHCR origin-to-host corridors".into(),
        "get_demographics" => "Fetching UNHCR age & gender demographics".into(),
        "get_asylum_and_solutions" => "Querying UNHCR asylum & durable solutions".into(),
        "get_funding_and_players" => "Querying UN OCHA FTS funding & humanitarian players".into(),
        "get_context_updates" => "Fetching latest humanitarian field briefs".into(),
        "get_host_burden_metrics" => "Computing per-capita host burden (UNHCR × World Bank)".into(),
        "get_unrwa_and_idmc" => "Querying UNRWA & IDMC displacement statistics".into(),
        "get_eu_asylum_monthly" => "Fetching Eurostat monthly EU asylum applications".into(),
        "search_global_media" => "Searching GDELT 2.0 real-time global media".into(),
        "get_field_presence_3w" => "Querying OCHA HDX HAPI 3W field presence".into(),
        _ => format!("Running {}", fc.name),
    }
}

fn extract_follow_ups(text: &str) -> (String, Vec<String>) {
    if let Some(idx) = text.rfind("FOLLOW_UPS:") {
        let body = text[..idx].trim().to_string();
        let tail = text[idx + "FOLLOW_UPS:".len()..].trim();
        let parsed = serde_json::from_str::<Vec<String>>(tail).unwrap_or_default();
        return (body, parsed);
    }
    (text.trim().to_string(), vec![])
}

fn dedupe_citations(list: Vec<SourceCitation>) -> Vec<SourceCitation> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for c in list {
        let key = format!("{}|{}|{}", c.source, c.dataset, c.period);
        if seen.insert(key) {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_follow_up_prompts() {
        let raw = "Sudan displacement rose sharply.\n\nFOLLOW_UPS: [\"Map corridors\", \"Check donors\"]";
        let (md, fu) = extract_follow_ups(raw);
        assert_eq!(md, "Sudan displacement rose sharply.");
        assert_eq!(fu, vec!["Map corridors", "Check donors"]);
    }

    #[test]
    fn formats_compact_and_usd() {
        assert_eq!(format_compact(12_340_000), "12.34M");
        assert_eq!(format_usd(2_450_000_000.0), "$2.45B");
        assert_eq!(format_pct_delta(110, 100), "+10.0% YoY");
    }
}
